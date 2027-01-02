// SPDX-License-Identifier: GPL-2.0-only
//! The library's calls, without JNI: each runs on the engine thread (tools/android-glue's
//! `run`), where the one [`Registry`] lives; the JNI exports (`jni`) wrap them.

use std::cell::RefCell;
use std::ffi::CString;
#[cfg(any(target_os = "android", target_os = "linux"))]
use std::os::fd::BorrowedFd;
use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use abfs_android_glue::{Failure as Stopped, Priority, kept, log, poisoned};
use abfs_block_source::usb::Transport;
use abfs_block_source::{FileSource, OpenError as FileOpenError};
use abfs_fs_read::{Damage, Doubt, NamedSource};
use abfs_ui::egui::ThemePreference;
use abfs_ui::texts;
use bcachefs_kernel::os::block_source::{BlockSource, SourceError};

use crate::always;
use crate::error::{AppError, Kind, Result};
use crate::losses::{Lists, Losses, Part, locked};
use crate::news::News;
use crate::notices::{Next, Notice, Notices};
use crate::partitions::{Chosen, Layout, Looked, Place, Remark};
use crate::plugged::Plugged;
pub use crate::registry::Opened;
use crate::registry::{Holds, PROBE_BYTES, Refused, Registry};
use crate::report::{self, Form};
use crate::rescue::{Rescue, Switches, locked as switches_of};
use crate::rows::{Table, doc_table, root_table};
use crate::settings::{self, Asked, Settings};
use crate::state::{Disk, Failure, Refusals, Snapshot};
use crate::stick::{Clock, Device, Known, Reader, Stick};
use crate::vold::{self, Ask, History, Timetable, Verdict, Word};

/// The lists of losses: held only to add to them or to copy one, never over an engine call.
static LISTS: LazyLock<Arc<Mutex<Lists>>> = LazyLock::new(Arc::default);

/// The rescue places that are on. Kept nowhere: none is on after a restart.
static RESCUES: LazyLock<Arc<Switches>> = LazyLock::new(Arc::default);

/// That a disk is known to be worse than was told, or that a rescue place came, went or shows other files.
static WORSE: News = News::new();

/// What Android shows of the disks while other apps are in front, and that it may have to be another now.
static NOTICES: Mutex<Notices> = Mutex::new(Notices::NONE);
static NOTICES_NEWS: News = News::new();

thread_local! {
    /// The open volumes: used on the engine thread only.
    static REGISTRY: RefCell<Registry> =
        RefCell::new(Registry::new(Arc::clone(&LISTS), Arc::clone(&RESCUES)));
}

/// What the screen shows: held only to copy it or to put a new part in, never over an engine call.
static SNAPSHOT: Mutex<Snapshot> = Mutex::new(Snapshot {
    opening: Vec::new(),
    disks: Vec::new(),
    closed: Vec::new(),
    failures: Vec::new(),
    sticks: Vec::new(),
    stopped: None,
    settings: Settings::DEFAULT,
    unsaved: false,
    refused: Refusals::NONE,
    rescues: Vec::new(),
    timetables: Vec::new(),
    tables: Vec::new(),
    give_back: Vec::new(),
});

fn notices() -> MutexGuard<'static, Notices> {
    NOTICES.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether @e is a refusal that there is a warning about: counted for that, and for the notification that
/// leads to it.
fn refused(e: &AppError) -> bool {
    let counts = shown().refused.count(e);
    if counts {
        NOTICES_NEWS.tell();
    }
    counts
}

fn shown() -> MutexGuard<'static, Snapshot> {
    SNAPSHOT.lock().unwrap_or_else(PoisonError::into_inner)
}

/// @f on the registry, on the engine thread, and the disks as they are after it put in the snapshot,
/// before the caller has its answer, and told if one is worse; a panic there is `Internal` and poisons
/// the engine.
fn on_engine<T: Send + 'static, E: From<AppError> + Send + 'static>(
    f: impl FnOnce(&mut Registry) -> std::result::Result<T, E> + Send + 'static,
) -> std::result::Result<T, E> {
    let done = abfs_android_glue::run(move || {
        REGISTRY.with_borrow_mut(|r| {
            let answer = f(r);
            let ((disks, worse), closed) = (r.look(), r.closed());
            let offers = r.offers();
            let others = {
                let mut shown = shown();
                let others = shown.disks != disks || shown.rescues != offers;
                (shown.disks, shown.closed, shown.rescues) = (disks, closed, offers);
                others
            };
            if worse {
                WORSE.tell();
            }
            if others {
                NOTICES_NEWS.tell();
            }
            answer
        })
    });
    if done.is_err() {
        // Nothing may be read any more.
        NOTICES_NEWS.tell();
    }
    done.map_err(AppError::from)?
}

/// @result of a step of an open of @device, its outcome remembered for the screen: a step that succeeds clears an
/// earlier open's failure ([`Snapshot::opened`]), and the open's last step leaves its own outcome.
fn remembered<T>(device: &str, result: std::result::Result<T, Refused>) -> Result<T> {
    let failure = result.as_ref().err().map(|e| failure(e, device, None));
    shown().opened(device, failure.into_iter().collect());
    result.map_err(|refused| refused.error)
}

/// @refused for the screen, of @device or of its partition @partition.
fn failure(refused: &Refused, device: &str, partition: Option<u32>) -> Failure {
    match &refused.disk {
        Some(disk) => Failure::Disk(Disk::clone(disk)),
        None => Failure::other(refused.error.unnamed(), device, partition),
    }
}

/// What became of the filesystems of one disk.
#[derive(Default)]
struct Roots {
    /// Of those that are open, in the order of the disk's partitions.
    open: Vec<String>,
    /// Of the others the numbers of their partitions, and why.
    refused: Vec<(u32, Refused)>,
    /// The partitions behind the last of [`Self::refused`], at which the stick timed out.
    not_tried: Vec<u32>,
    /// What is said of the stick.
    remarks: Vec<Remark>,
}

/// The first root of the disk @device, by which all of it is closed, or the first failure if none opened: the
/// outcome of its open, remembered for the screen.
fn first_of(device: &str, roots: Roots) -> Result<String> {
    let first = roots.open.into_iter().next();
    let mut failures = Vec::new();
    let mut error = None;
    let mut is_said = first.is_some();
    for (number, mut refused) in roots.refused {
        if let Some(disk) = &mut refused.disk {
            if is_said {
                disk.remarks.retain(|remark| remark.is_warning);
            }
            is_said = true;
        }
        failures.push(failure(&refused, device, Some(number)));
        if first.is_none() && error.is_none() {
            // Whoever gets it logs it.
            error = Some(refused.error);
        } else {
            refused.error.log();
        }
    }
    if !is_said && let Some(failure) = failures.first_mut() {
        failure.remarks().extend(roots.remarks);
    }
    if let Some(text) = texts::partitions_not_tried(&roots.not_tried)
        && let Some(failure) = failures.last_mut()
    {
        failure.remarks().push(Remark::new(text));
    }
    shown().opened(device, failures);
    let nothing = || AppError::new(Kind::Internal, format!("{device}: nothing to open"));
    first.ok_or_else(|| error.unwrap_or_else(nothing))
}

/// A device in the snapshot as being opened, as long as this lives.
struct Opening(String);

impl Opening {
    fn new(device: &str) -> Opening {
        shown().opening.push(device.to_string());
        Opening(device.to_string())
    }
}

impl Drop for Opening {
    fn drop(&mut self) {
        let mut shown = shown();
        if let Some(at) = shown.opening.iter().position(|d| *d == self.0) {
            shown.opening.remove(at);
        }
    }
}

/// The filesystem on @dev, or those in its partitions, opened read-only and registered, named @device in the summary
/// of each root; the root id of the first that opened, with which [`close`] closes all of them; logged, as the one sign
/// of an open over adb. Only if none opened it is an error; why others did not is in the [`snapshot`].
pub fn open_source(dev: NamedSource, device: String) -> Result<String> {
    let _opening = Opening::new(&device);
    let opened = look(dev, &device, true).and_then(register);
    first_of(&device, remembered(&device, opened)?)
}

/// What is to be opened of the disk @dev, named @device; its table is kept for the report. @is_free: see
/// [`Looked::choose`].
fn look(dev: NamedSource, device: &str, is_free: bool) -> std::result::Result<Chosen, Refused> {
    let looked = Looked::at(&*dev.source, device)?;
    shown().keep_table(Timetable {
        device: device.into(),
        lines: looked.lines(),
    });
    looked.choose(dev, device, is_free)
}

/// As [`open_source`], of what was chosen by [`look`], in an open already shown and with its outcome not remembered.
/// One that does not open keeps no other from it, unless the device is gone: then none stays open. A stick that timed
/// out is not asked for further ones, as each would wait as long again.
fn register(chosen: Chosen) -> std::result::Result<Roots, Refused> {
    let parts = match chosen {
        Chosen::Whole(dev, place, layout) => {
            let open = vec![register_one(dev, place, layout)?];
            return Ok(Roots {
                open,
                ..Roots::default()
            });
        }
        Chosen::Partitions(parts) => parts,
    };
    let mut roots = Roots::default();
    if let Some((_, place)) = parts.first() {
        roots.remarks = place.remarks.clone();
    }
    let numbers: Vec<u32> = parts.iter().filter_map(|(_, at)| at.partition).collect();
    let last = parts.len().saturating_sub(1);
    for (at, (dev, mut place)) in parts.into_iter().enumerate() {
        let source = Arc::clone(&dev.source);
        let number = place.partition.unwrap_or_default();
        if !roots.open.is_empty() {
            // What is said of the stick is said once.
            place.remarks.retain(|remark| remark.is_warning);
        }
        match register_one(dev, place, None) {
            Ok(root) => {
                roots.open.push(root);
                if at < last {
                    // Java tells other apps of the roots only at the end of the open: this one can be used now.
                    WORSE.tell();
                }
            }
            Err(refused) => {
                // Its mark was seen, whatever failed since.
                let holds = Holds::Bcachefs;
                let refused = Refused { holds, ..refused };
                if is_gone(&refused.error, &*source) {
                    if let Some(root) = roots.open.first() {
                        close(root.clone())?;
                        WORSE.tell();
                    }
                    return Err(Refused {
                        error: refused.error.gone(),
                        ..refused
                    });
                }
                let is_late = refused.error.kind == Kind::Timeout;
                roots.refused.push((number, refused));
                if is_late {
                    roots.not_tried = numbers[at + 1..].to_vec();
                    break;
                }
            }
        }
    }
    Ok(roots)
}

/// Whether the open of @source failed with @e as its device is gone: asked again, as that is so for good, and an error
/// does not always say it.
fn is_gone(e: &AppError, source: &dyn BlockSource) -> bool {
    let may_be = matches!(e.kind, Kind::Gone | Kind::Io | Kind::Unread);
    may_be && source.read_at(0, &mut [0; PROBE_BYTES]) == Err(SourceError::Gone)
}

/// The filesystem on @dev, which is at @place, opened and registered; its root id. Each has its own call of the
/// engine, so that others can read between two of them.
fn register_one(
    dev: NamedSource,
    place: Place,
    layout: Option<Layout>,
) -> std::result::Result<String, Refused> {
    let name = place.text();
    let root = on_engine(move |r| r.open(dev, place, layout))?;
    log(Priority::Info, &format!("{name}: opened, root {root}"));
    Ok(root)
}

/// The USB mass-storage device open on @fd (the caller's, neither kept nor closed: `Usbfs`
/// duplicates it), named by Android's @device: its interface and endpoints found in its
/// descriptors, LUN 0 read as a disk, its filesystem opened and registered; its root id. Not if Android has a use
/// for the disk, which @ask tells, or another app has it: then it is not touched, and if Android is done with it
/// soon and does not want it, [`wait_for_next`] says so. One that nobody can be using, as it has no driver, is
/// taken without asking. One on which no bcachefs was seen, also as it could
/// not be read, is given back, and as long as it is plugged in it is not taken again.
#[cfg(any(target_os = "android", target_os = "linux"))]
pub fn open_usb(fd: BorrowedFd<'_>, device: &str, ask: Ask<'_>) -> Result<String> {
    use abfs_block_source::usb::usbfs::Watch;

    let watch = Watch::new(fd).map_err(|e| {
        let kind = usbfs_kind(&e);
        Refused::from(AppError::new(kind, format!("usb:{device}: {e}")))
    });
    let watch = remembered(&format!("usb:{device}"), watch)?;
    open_usb_beside(ask, watch, device)
}

#[cfg(any(target_os = "android", target_os = "linux"))]
fn open_usb_beside(ask: Ask<'_>, usb: impl Device, device: &str) -> Result<String> {
    use abfs_block_source::usb::usbfs::OpenError;

    let name = format!("usb:{device}");
    let at = |kind, e: &dyn std::fmt::Display| AppError::new(kind, format!("{name}: {e}"));
    let known = shown().sticks.iter().find(|s| s.device == name).cloned();
    if let Some(stick) = known.filter(|stick| stick.known != Known::NotTouched) {
        return Err(at(Kind::Unsupported, &stick.text()));
    }
    let _opening = Opening::new(&name);
    is_no_longer_ours(device);
    // What was seen before, if it was left to Android.
    let before = {
        let mut followed = followed();
        let before = followed.iter_mut().find(|f| f.device == name);
        before.and_then(|before| before.history.take())
    };
    // Or while the user was not asked, or had not answered.
    let waited = plugged().take(device).map(|mut history| {
        history.allowed();
        history
    });
    let before = before.or(waited);
    let mut history = match before {
        Some(mut before) => {
            before.again();
            before
        }
        None => History::new(usb.age(), usb.clock()),
    };
    let port = usb.port();
    let taken = loop {
        let had = match for_whom(ask, &usb, port.as_deref(), &mut history) {
            Ok(had) => had,
            Err(left) => break Err(left),
        };
        let (had, is_free) = had;
        match usb.take(&name, had) {
            Err(OpenError::Changed { .. }) => history.note("it has a driver now"),
            taken => break Ok((taken, is_free)),
        }
    };
    let (taken, is_free) = match taken {
        Ok(taken) => taken,
        Err(Left::Unplugged) => {
            decided(&name, &mut history, "unplugged");
            forget(&name);
            return Err(at(Kind::Gone, &"unplugged"));
        }
        Err(Left::To(reader)) => {
            decided(&name, &mut history, not_touched(reader));
            if matches!(reader, Reader::Android | Reader::App) {
                history.close();
            }
            let stick = Stick::left(&name, reader);
            let e = at(Kind::Refused, &stick.text());
            follow(usb, stick, port, history);
            return Err(e);
        }
        Err(Left::Later) => {
            decided(&name, &mut history, "not taken yet");
            plugged().put_back(device, history);
            return Err(at(Kind::Refused, &"Android is not done with the stick"));
        }
        Err(Left::Replug) => {
            decided(&name, &mut history, "not taken");
            let mut stick = Stick::left(&name, Reader::Android);
            stick.card = crate::stick::Card::Replug;
            let e = at(Kind::Refused, &stick.text());
            follow(usb, stick, port, history);
            return Err(e);
        }
    };
    forget(&name);
    if taken.is_ok() {
        history.note("taken");
        ours().push(device.to_string());
    }
    let is_untouched = taken.as_ref().is_err_and(|e| !e.is_unbound());
    let opened = taken
        .map_err(|e| Refused::from(at(usbfs_kind(&e), &e)))
        .and_then(|disk| open_taken(disk, &name, is_free));
    let refused = match opened {
        Err(refused)
            if refused.holds != Holds::Bcachefs
                && !is_untouched
                && !usb.is_gone_within(Duration::ZERO) =>
        {
            refused
        }
        opened => {
            let opened = remembered(&name, opened).and_then(|roots| first_of(&name, roots));
            let what = if opened.is_ok() {
                "opened"
            } else {
                "not opened"
            };
            decided(&name, &mut history, what);
            if opened.is_err() && usb.is_gone_within(Duration::ZERO) {
                is_no_longer_ours(device);
            }
            if history.is_check() && opened.is_ok() {
                remember(device, usb);
            }
            return opened;
        }
    };
    // Dropped with the refusal, the disk is claimed no more.
    is_no_longer_ours(device);
    let (priority, back, driver) = match usb.give_back() {
        Ok(true) => (Priority::Info, "given back to the system".to_string(), true),
        Ok(false) => (
            Priority::Warn,
            "given back, but no driver took it".into(),
            false,
        ),
        Err(e) => (Priority::Warn, e.to_string(), false),
    };
    decided(&name, &mut history, &format!("no bcachefs seen: {back}"));
    history.given_back();
    let error = refused.error;
    let known = match refused.holds {
        Holds::Other(found) => Known::Found(*found),
        Holds::Nothing => Known::Empty,
        Holds::NotKnown | Holds::Bcachefs => Known::Unread(error.unnamed().to_string()),
    };
    let mut stick = Stick::looked_at(&name, known);
    if history.is_check() {
        stick.card = crate::stick::Card::Returned { driver };
    }
    log(priority, &format!("{name}: {}; {back}", stick.text()));
    follow(usb, stick, port, history);
    Err(error)
}

/// @what became of the stick @device, whose @history goes to the log and to the report.
fn decided(device: &str, history: &mut History, what: &str) {
    history.note(what);
    history.log(device);
    shown().keep(history.timetable(device));
}

/// That a stick is not touched, as @reader has it.
pub(crate) fn not_touched(reader: Reader) -> &'static str {
    match reader {
        Reader::Android => "not touched: Android has it open",
        Reader::Perhaps => "not touched: Android has a USB disk open that may be this one",
        Reader::OneOfSeveral => {
            "not touched: Android has a USB disk open, and which of several is known only once the user allows this one"
        }
        Reader::NotKnown => "not touched: Android is not done with it",
        Reader::Unfinished => {
            "not touched, and not asked about any more: Android is still not done with it"
        }
        Reader::App => "not touched: another app has claimed it",
        Reader::Offered => "not touched: Android asks the user about it itself",
        Reader::Nobody => "Android does not open it either",
    }
}

/// The USB devices with a disk that we have taken from the kernel's driver and not given back, by Android's names:
/// Android does not have them in its list.
fn ours() -> MutexGuard<'static, Vec<String>> {
    static OURS: Mutex<Vec<String>> = Mutex::new(Vec::new());
    OURS.lock().unwrap_or_else(PoisonError::into_inner)
}

fn is_no_longer_ours(device: &str) {
    ours().retain(|name| name != device);
    // A mixed stick that was unplugged: the driver is not bound again, the device is gone.
    take_held(device);
}

/// A device kept so a check that found bcachefs can be given back.
trait HandBack: Send {
    fn give_back(&self) -> std::result::Result<bool, abfs_block_source::usb::usbfs::OpenError>;
}

struct Held<T>(T);

impl<T: Device> HandBack for Held<T> {
    fn give_back(&self) -> std::result::Result<bool, abfs_block_source::usb::usbfs::OpenError> {
        Device::give_back(&self.0)
    }
}

fn held() -> MutexGuard<'static, Vec<(String, Box<dyn HandBack>)>> {
    static HELD: Mutex<Vec<(String, Box<dyn HandBack>)>> = Mutex::new(Vec::new());
    HELD.lock().unwrap_or_else(PoisonError::into_inner)
}

fn mixed() -> MutexGuard<'static, Vec<String>> {
    static MIXED: Mutex<Vec<String>> = Mutex::new(Vec::new());
    MIXED.lock().unwrap_or_else(PoisonError::into_inner)
}

fn remember(device: &str, usb: impl Device) {
    held().push((device.to_string(), Box::new(Held(usb))));
    let mut mixed = mixed();
    if !mixed.iter().any(|name| name == device) {
        mixed.push(device.to_string());
    }
}

fn take_held(device: &str) -> Option<Box<dyn HandBack>> {
    mixed().retain(|name| name != device);
    let mut held = held();
    let at = held.iter().position(|(name, _)| name == device)?;
    Some(held.remove(at).1)
}

fn queued_back() -> MutexGuard<'static, Vec<String>> {
    static BACK: Mutex<Vec<String>> = Mutex::new(Vec::new());
    BACK.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Closes what was opened of @device, releases the interface and binds the kernel's driver again.
fn finish_give_back(device: &str) {
    let usb = take_held(device);
    let name = format!("usb:{device}");
    let roots: Vec<String> = snapshot()
        .disks
        .iter()
        .filter(|disk| disk.device == name || disk.device == device)
        .map(|disk| disk.root_id.clone())
        .collect();
    for root in roots {
        if let Err(e) = close(root) {
            log(Priority::Warn, &format!("{name}: {e}"));
        }
    }
    if let Some(usb) = usb {
        match usb.give_back() {
            Ok(true) => log(Priority::Info, &format!("{name}: given back to Android")),
            Ok(false) => log(Priority::Warn, &format!("{name}: no driver took it")),
            Err(e) => log(Priority::Warn, &format!("{name}: {e}")),
        }
    }
}

/// The device of the one of @disks with the root @root_id is closed, as Java does when it was unplugged.
fn let_go(disks: &[Disk], root_id: &str) {
    let closed = disks.iter().find(|disk| disk.root_id == root_id);
    if let Some(device) = closed.and_then(|disk| disk.device.strip_prefix("usb:")) {
        is_no_longer_ours(device);
    }
}

/// What @ask says of the disks that are not ours.
fn asked(ask: Ask<'_>) -> Word {
    let mut word = ask();
    if let Word::Disks {
        attached: Some(attached),
        ..
    } = &mut word
    {
        let mut ours = ours();
        // One that was unplugged: another device can get its name.
        ours.retain(|name| attached.contains(name));
        attached.retain(|name| !ours.contains(name));
    }
    word
}

/// Why a stick is not taken.
enum Left {
    To(Reader),
    Unplugged,
    /// A check is waiting: Android is not done, or the driver does not have it yet.
    Later,
    /// A check saw the stick unmounted without ever seeing it open, or with no driver.
    Replug,
}

/// A check takes the disk only when the kernel's driver still has it and Android has released every volume.
#[cfg(any(target_os = "android", target_os = "linux"))]
fn check_bound(
    ask: Ask<'_>,
    bound: abfs_block_source::usb::usbfs::Bound,
    port: Option<&str>,
    history: &mut History,
) -> std::result::Result<(abfs_block_source::usb::usbfs::Bound, bool), Left> {
    use crate::vold::{self, Moment};
    use abfs_block_source::usb::usbfs::Bound;

    match bound {
        Bound::Program => Err(Left::To(Reader::App)),
        Bound::Nobody => {
            history.note("not taken: the kernel's driver does not have it");
            Err(Left::Replug)
        }
        Bound::Kernel => match vold::moment(&asked(ask), port) {
            Moment::Quiet { cannot_open, .. } if history.saw_open() || cannot_open => {
                history.note("Android has released it");
                Ok((bound, true))
            }
            _ => {
                history.note("not taken: Android is not done with it");
                Err(Left::Later)
            }
        },
    }
}

/// Whether the disk of @usb is free to be taken; if so, who has had it until now, the kernel's driver or nobody, and
/// whether Android is known to have no use for it (else it was only not seen to have one). Waits for what is known soon
/// ([`Verdict::Soon`]), and not for Android's check of a disk.
#[cfg(any(target_os = "android", target_os = "linux"))]
fn for_whom(
    ask: Ask<'_>,
    usb: &impl Device,
    port: Option<&str>,
    history: &mut History,
) -> std::result::Result<(abfs_block_source::usb::usbfs::Bound, bool), Left> {
    use abfs_block_source::usb::usbfs::Bound;

    loop {
        // An error is told by the open.
        let bound = usb.bound().unwrap_or(Bound::Kernel);
        if history.is_check() {
            return check_bound(ask, bound, port, history);
        }
        match bound {
            Bound::Program => return Err(Left::To(Reader::App)),
            // Android reads a disk through the kernel's driver, and another app through usbfs. Our app leaves a disk
            // without either when it is ended.
            Bound::Nobody if history.is_settled(history.now()) => {
                history.note("it has no driver, so nobody uses it");
                return Ok((bound, true));
            }
            // The kernel may still be about to find it.
            Bound::Nobody => {}
            Bound::Kernel => match history.judge(&asked(ask), port, history.now()) {
                Verdict::Androids { sure: true } => return Err(Left::To(Reader::Android)),
                Verdict::Androids { sure: false } => return Err(Left::To(Reader::Perhaps)),
                Verdict::Busy => return Err(Left::To(Reader::NotKnown)),
                Verdict::Free { sure } => {
                    history.note("Android has no use for it");
                    return Ok((bound, sure));
                }
                Verdict::Soon => {}
            },
        }
        if usb.is_gone_within(LOOK_SOON) {
            return Err(Left::Unplugged);
        }
    }
}

/// The filesystems on @disk, a USB disk that is ours to read now, opened and registered as @name. @is_free: see
/// [`Looked::choose`].
#[cfg(any(target_os = "android", target_os = "linux"))]
fn open_taken(
    disk: impl Transport + 'static,
    name: &str,
    is_free: bool,
) -> std::result::Result<Roots, Refused> {
    use abfs_block_source::usb::disk::{InitError, UsbDisk};
    use bcachefs_kernel::os::block_source::Aligned;

    use crate::error::source_kind;

    let at = |kind, e: &dyn std::fmt::Display| AppError::new(kind, format!("{name}: {e}"));
    let disk = UsbDisk::open(disk, name).map_err(|e| Refused {
        holds: match e {
            InitError::Empty => Holds::Nothing,
            _ => Holds::NotKnown,
        },
        ..Refused::from(at(init_kind(&e), &e))
    })?;
    let disk = Aligned::new(disk).map_err(|e| at(source_kind(&e), &e))?;
    let source: Arc<dyn BlockSource> = Arc::new(disk);
    let dev = NamedSource {
        name: CString::new(name)
            .map_err(|_| AppError::new(Kind::Unsupported, "the USB device's name has a NUL"))?,
        source: Arc::clone(&source),
    };
    // Refused by the look at its table, it is given back, whatever is on the whole disk.
    let chosen = look(dev, name, is_free)?;
    register(chosen).map_err(|refused| {
        // A stopped engine, or an error further on, says nothing of what the disk is. One that no longer
        // answers is not asked again.
        let answers = !matches!(refused.error.kind, Kind::Gone | Kind::Timeout);
        if refused.holds == Holds::NotKnown && answers && crate::foreign::is_bcachefs(&*source) {
            let holds = Holds::Bcachefs;
            return Refused { holds, ..refused };
        }
        refused
    })
}

/// How often Android is asked while an open waits for the answer.
const LOOK_SOON: Duration = Duration::from_millis(100);
/// The same for a stick of which it is not known who reads it.
pub(crate) const LOOK_OFTEN: Duration = Duration::from_secs(2);
/// And for one that was looked at and that Android reads, or nobody.
pub(crate) const LOOK_SLOWLY: Duration = Duration::from_secs(5);
/// How long it is asked about a stick that is not touched (owner decision of 2026-12-28).
pub(crate) const LOOK_AT_MOST: Duration = Duration::from_secs(120);
/// How long Java may take to open a stick when it was told to: Android may give no connection to it, and Java opens
/// one after the other.
const HANDED_AT_MOST: Duration = Duration::from_secs(30);

/// A stick that is not ours, with a thread that sees its unplug.
struct Followed {
    device: String,
    port: Option<String>,
    /// None: it is being opened.
    history: Option<History>,
}

impl Followed {
    fn is_asked_for(&self) -> bool {
        self.history.as_ref().is_some_and(|h| !h.is_closed())
    }
}

/// Locked before the [`SNAPSHOT`] where both are.
fn followed() -> MutexGuard<'static, Vec<Followed>> {
    static FOLLOWED: Mutex<Vec<Followed>> = Mutex::new(Vec::new());
    FOLLOWED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// @stick, at @port and with @history, shown until its device, which @usb is, is unplugged. A thread sees that:
/// the one that the device has already, if it was left to Android before.
#[cfg(any(target_os = "android", target_os = "linux"))]
fn follow(usb: impl Device, stick: Stick, port: Option<String>, history: History) {
    let device = stick.device.clone();
    let mut followed = followed();
    {
        let mut shown = shown();
        shown.opened(&device, Vec::new());
        shown.sticks.retain(|other| other.device != device);
        shown.sticks.push(stick);
    }
    let history = Some(history);
    if let Some(before) = followed.iter_mut().find(|f| f.device == device) {
        before.history = history;
        NOTICES_NEWS.tell();
        return;
    }
    let name = device.clone();
    let follows = std::thread::Builder::new().name("abfs-stick".into());
    match follows.spawn(move || until_forgotten(&usb, &name)) {
        Ok(_) => {
            followed.push(Followed {
                device,
                port,
                history,
            });
            NOTICES_NEWS.tell();
        }
        Err(e) => {
            // Without it a notification would stay after the unplug.
            log(Priority::Warn, &format!("{device}: not followed: {e}"));
            forget(&device);
        }
    }
}

/// Waits until the stick @device, which @usb is, is unplugged, or no longer one that is not ours.
#[cfg(any(target_os = "android", target_os = "linux"))]
fn until_forgotten(usb: &impl Device, device: &str) {
    loop {
        if usb.is_gone_within(LOOK_SLOWLY) {
            forget(device);
        }
        let mut followed = followed();
        if !shown().sticks.iter().any(|s| s.device == device) {
            followed.retain(|f| f.device != device);
            return;
        }
    }
}

/// What Android does with the sticks that are not ours at the time @now, which @ask tells, put on the screen. How
/// long until it is to be asked again (None: there is none to ask for), and, by Android's name, one that was left to
/// Android and is to be opened: once for each, further ones only when the user asks for it.
fn look_at_sticks(ask: Ask<'_>, now: Instant) -> (Option<Duration>, Option<String>) {
    if !followed().iter().any(Followed::is_asked_for) {
        return (None, None);
    }
    let word = asked(ask);
    let (mut again, mut to_open) = (None, None);
    let mut is_due_in =
        |next: Duration| again = Some(again.map_or(next, |due: Duration| due.min(next)));
    let mut followed = followed();
    let mut shown = shown();
    let shown = &mut *shown;
    for one in followed.iter_mut().filter(|f| f.is_asked_for()) {
        let stick = shown.sticks.iter_mut().find(|s| s.device == one.device);
        let (Some(stick), Some(history)) = (stick, &mut one.history) else {
            continue;
        };
        if let Some(since) = history.handed() {
            if now.saturating_duration_since(since) < HANDED_AT_MOST {
                is_due_in(LOOK_OFTEN);
                continue;
            }
            history.close();
            history.note("it was not opened");
            history.log(&one.device);
            stick.reader = Reader::Unfinished;
            shown.keep(history.timetable(&one.device));
            continue;
        }
        let verdict = history.judge(&word, one.port.as_deref(), now);
        let is_untouched = stick.known == Known::NotTouched;
        let is_late = history.is_users() || history.age(now) >= LOOK_AT_MOST;
        if let Verdict::Free { .. } = verdict
            && is_untouched
            && !is_late
        {
            stick.reader = Reader::NotKnown;
            is_due_in(LOOK_OFTEN);
            // One at a time: another one has its turn at the next look.
            if to_open.is_none() {
                history.hand_over(now);
                shown.keep(history.timetable(&one.device));
                to_open = one.device.strip_prefix("usb:").map(String::from);
            }
            continue;
        }
        let reader = match who_reads(stick, verdict) {
            Reader::Android if is_untouched => {
                history.close();
                Reader::Android
            }
            reader if is_untouched && is_late => {
                history.close();
                if reader == Reader::Perhaps {
                    // Its text says what to do.
                    history.note("not asked about any more");
                    history.log(&one.device);
                    reader
                } else {
                    Reader::Unfinished
                }
            }
            reader => reader,
        };
        if reader != stick.reader {
            stick.reader = reader;
            let is_held =
                matches!(&stick.known, Known::Found(found) if found.is_held_for_android());
            history.note(if is_held && reader == Reader::Perhaps {
                "left alone: Android may be using it"
            } else {
                not_touched(reader)
            });
            history.log(&one.device);
        }
        shown.keep(history.timetable(&one.device));
        if history.is_closed() {
            continue;
        }
        let is_open_question = is_untouched || matches!(verdict, Verdict::Busy | Verdict::Soon);
        is_due_in(if is_open_question && !is_late {
            LOOK_OFTEN
        } else {
            LOOK_SLOWLY
        });
    }
    (again, to_open)
}

/// What time it is for the sticks that the user has not allowed.
#[cfg(not(test))]
const CLOCK: Clock = Instant::now;
/// The time of each test.
#[cfg(test)]
const CLOCK: Clock = tests::now;

/// The sticks that the user has not allowed. Locked before the [`SNAPSHOT`] where both are.
fn plugged() -> MutexGuard<'static, Plugged> {
    static PLUGGED: Mutex<Plugged> = Mutex::new(Plugged::NONE);
    PLUGGED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The USB devices with a disk that are there and that the user has not allowed are @devices, by Android's names;
/// not those that he refused. @opened: he has come to the app; else one was plugged in or out. [`wait_for_next`] says
/// when he is to be asked about one. Waits for no engine call.
pub fn waiting(devices: &[String], opened: bool) {
    let offered = settings::now().0.every_stick;
    plugged().tell(devices, opened, offered, CLOCK);
    NOTICES_NEWS.tell();
}

/// The user pressed the button of @stick, one of the [`snapshot`] that has it: [`wait_for_next`] says that he is to be
/// asked for the permission. Waits for no engine call.
pub fn ask_for(stick: &str) {
    if let Some(device) = stick.strip_prefix("usb:") {
        plugged().press(device);
        NOTICES_NEWS.tell();
    }
}

/// The user pressed "Check this stick". @always is the checkbox. The eject card follows.
pub fn check_stick(stick: &str, always: bool) {
    if let Some(device) = stick.strip_prefix("usb:") {
        plugged().check(device, always);
        NOTICES_NEWS.tell();
    }
}

/// The checkbox, without starting the check.
pub fn always_for(stick: &str, on: bool) {
    if let Some(device) = stick.strip_prefix("usb:") {
        plugged().always_for(device, on);
    }
}

/// "Not now" on the eject card.
pub fn not_now(stick: &str) {
    if let Some(device) = stick.strip_prefix("usb:") {
        plugged().not_now(device);
        NOTICES_NEWS.tell();
    }
}

/// "Give back to Android". The notices thread closes the filesystems and binds the driver; the screen does not.
pub fn give_back(stick: &str) {
    let device = stick.strip_prefix("usb:").unwrap_or(stick);
    queued_back().push(device.to_string());
    NOTICES_NEWS.tell();
}

/// As [`look_at_sticks`], for those that the user has not allowed: by Android's name, one that he is to be asked about.
fn look_at_plugged(ask: Ask<'_>, now: Instant) -> (Option<Duration>, Option<String>) {
    // The lock is not held across asked(). A pause set in that gap must outlive this look.
    let paused_before = {
        let plugged = plugged();
        if !plugged.is_asked_for() {
            return (None, None);
        }
        plugged.paused_devices()
    };
    let word = asked(ask);
    let mut plugged = plugged();
    let answer = plugged.look_keeping(&word, now, Some(&paused_before));
    let mut shown = shown();
    plugged
        .timetables()
        .for_each(|timetable| shown.keep(timetable));
    answer
}

/// Who reads @stick, by Android's @verdict on it.
fn who_reads(stick: &Stick, verdict: Verdict) -> Reader {
    match verdict {
        Verdict::Androids { sure: true } => Reader::Android,
        Verdict::Androids { sure: false } => Reader::Perhaps,
        Verdict::Busy => Reader::NotKnown,
        Verdict::Soon => stick.reader,
        // Not seen, and yet what every Android opens: our word would be wrong with each such stick.
        Verdict::Free { sure: false } if matches!(&stick.known, Known::Found(found) if found.is_androids()) => {
            Reader::Android
        }
        // Not seen either, but something on it may be Android's.
        Verdict::Free { sure: false } if matches!(&stick.known, Known::Found(found) if found.is_held_for_android()) => {
            Reader::Perhaps
        }
        // A card reader without a card is not one that cannot be read.
        Verdict::Free { .. } if stick.known == Known::Empty => Reader::NotKnown,
        Verdict::Free { .. } => Reader::Nobody,
    }
}

/// The stick @device is no longer one that is not ours: unplugged, or to be looked at.
fn forget(device: &str) {
    shown().sticks.retain(|stick| stick.device != device);
    NOTICES_NEWS.tell();
}

/// The USB device that Android calls @device is there and was not opened: the user did not allow it, or,
/// if it was @allowed, Android gave no connection to it. Logged, and shown as the last failure, but not that he
/// refused one whose button he had pressed. Waits for no
/// engine call.
pub fn not_opened(device: &str, allowed: bool) {
    // One that he refused is gone from the list that Java gave at once. This call can come late, when he is to be asked
    // again.
    if allowed {
        plugged().take(device);
    }
    let name = format!("usb:{device}");
    let e = AppError::new(Kind::Refused, not_opened_text(&name, allowed));
    e.log();
    if !allowed && (plugged().is_by_button(device) || plugged().stop_if_check(device)) {
        // Its card is still there, with the button.
        return;
    }
    let failure = Failure::other(e.unnamed(), &name, None);
    shown().opened(&name, vec![failure]);
}

fn not_opened_text(name: &str, allowed: bool) -> String {
    let why = if allowed {
        "Android gave no connection to the device"
    } else {
        "access to the device was not allowed"
    };
    format!("{name}: {why}")
}

/// The kind of a failure to open a USB connection as a mass-storage transport.
#[cfg(any(target_os = "android", target_os = "linux"))]
fn usbfs_kind(e: &abfs_block_source::usb::usbfs::OpenError) -> Kind {
    use abfs_block_source::usb::usbfs::OpenError;
    match e {
        OpenError::Dup(_) | OpenError::Descriptors(_) => Kind::Io,
        OpenError::Interface(_) | OpenError::AltSetting { .. } => Kind::Unsupported,
        OpenError::InUse { .. }
        | OpenError::Changed { .. }
        | OpenError::Disconnect { .. }
        | OpenError::Claim { .. }
        | OpenError::Connect { .. } => Kind::Refused,
    }
}

/// The kind of a failure to open a mass-storage transport as a disk.
#[cfg(any(target_os = "android", target_os = "linux"))]
fn init_kind(e: &abfs_block_source::usb::disk::InitError) -> Kind {
    use abfs_block_source::usb::disk::InitError;
    match e {
        InitError::Command { error, .. } => crate::error::source_kind(error),
        InitError::Answer { .. } => Kind::Unsupported,
        InitError::Empty => Kind::Io,
    }
}

/// The image file @name in the directory @dir (the app's files directory) opened read-only and its
/// filesystem registered, named `image:NAME`; its root id. @name is a plain file name: no `/`,
/// not `.` or `..`, not empty. For the debug build's image root only (decision E11; its JNI call
/// is built with the feature `debug-image`).
pub fn open_image(dir: &Path, name: &str) -> Result<String> {
    check_image_name(name)?;
    let device = format!("image:{name}");
    let source = FileSource::open(&dir.join(name)).map_err(|e| {
        let kind = match &e {
            FileOpenError::Io(..) => Kind::NotFound,
            FileOpenError::NotRegularFile(_) => Kind::Unsupported,
            FileOpenError::Geometry(..) => Kind::Geometry,
        };
        AppError::new(kind, format!("{device}: {e}"))
    });
    let dev = NamedSource {
        name: CString::new(device.clone())
            .map_err(|_| AppError::new(Kind::Unsupported, "the image's name has a NUL"))?,
        source: Arc::new(remembered(&device, source.map_err(Refused::from))?),
    };
    open_source(dev, device)
}

/// Ok if @name names a file in the files directory itself.
fn check_image_name(name: &str) -> Result<()> {
    if name.is_empty() || name == "." || name == ".." || name.contains('/') || name.contains('\0') {
        return Err(AppError::new(
            Kind::Unsupported,
            format!("image {name:?}: a plain file name in the app's files directory only"),
        ));
    }
    Ok(())
}

/// The volume @root_id closed and its root removed, and all others that were opened of the same device, which is free
/// after the last of them; logged, as the one sign of it over adb. Why others of that device did not open is no longer
/// shown.
pub fn close(root_id: String) -> Result<()> {
    let first = root_id.clone();
    let disks = snapshot().disks;
    let closed = on_engine(move |r| r.close(&root_id))?;
    if let Some(disk) = disks.iter().find(|disk| disk.root_id == first) {
        shown().no_failures_of(&disk.device);
    }
    let_go(&disks, &first);
    for root in closed {
        log(Priority::Info, &format!("root {root}: closed"));
    }
    Ok(())
}

/// What is known of the damage of the volume @root_id, up to now; asked after a call, its `state()`
/// says whether the answer can be trusted. For Rust only: no JNI call has it. The screen has it as the
/// disk's state ([`snapshot`]), other apps as words in the [`roots`] and above the [`children`].
pub fn damage(root_id: String) -> Result<Damage> {
    on_engine(move |r| r.damage(&root_id))
}

/// What speaks against the document @id, a file or a folder, without opening it: None if it can be
/// trusted as far as is known without reading its data. A file with a doubt does not [`open`], unless it can
/// only not be verified; a folder still lists. For Rust only, as [`damage`].
pub fn doubt(id: String) -> Result<Option<Doubt>> {
    on_engine(move |r| r.doubt(&id))
}

/// Waits until a disk is known to be damaged or unread where that was not told before, or more so: the
/// words in the [`roots`] and above the [`children`] of its folders are then others. Also until
/// [`set_rescue`] changed something. What comes before the next wait counts once, and a disk at most a few
/// times, as its state only gets worse. False: nothing
/// within @limit; without one it waits on. Waits for no engine call; for one thread.
pub fn wait_for_worse(limit: Option<Duration>) -> bool {
    WORSE.wait(limit)
}

/// The next notification, as [`wait_for_next`] has it, of an Android that tells only what is mounted.
pub fn wait_for_notice(limit: Option<Duration>) -> Option<Notice> {
    loop {
        match wait_for_next(limit, &vold::mounted)? {
            Next::Notice(notice) => return Some(notice),
            Next::Open(_) | Next::Ask(_) | Next::Offer(_) | Next::Back(_) => {}
        }
    }
}

/// The next notification that is to be shown, changed or removed: waits until there is one, at most for @limit
/// without news if there is a limit; None: none within it. For one thread, which has each shown before it asks again; two of
/// them come at least [`PACE`](crate::notices::PACE) apart. Meanwhile it asks Android, by @ask, what it does with the
/// sticks that are not ours; once one that was left to it is free, the answer is that, or that the user is to be asked
/// about it. The first answer is whether Android is to offer the app at each plug-in, as is each change of that. Waits
/// for no engine call.
pub fn wait_for_next(limit: Option<Duration>, ask: Ask<'_>) -> Option<Next> {
    let news = |limit| NOTICES_NEWS.wait(limit);
    next_by(Instant::now, std::thread::sleep, news, limit, ask)
}

/// [`wait_for_next`] by @clock, by which @sleep and the wait for @news take their time.
fn next_by(
    clock: Clock,
    sleep: impl Fn(Duration),
    news: impl Fn(Option<Duration>) -> bool,
    limit: Option<Duration>,
    ask: Ask<'_>,
) -> Option<Next> {
    let rest = notices().rest(clock());
    sleep(rest);
    let mut quiet = clock();
    loop {
        if let Some(device) = queued_back().pop() {
            finish_give_back(&device);
            return Some(Next::Back(device));
        }
        let offer = plugged().offer(settings::now().0.every_stick);
        if let Some(offer) = offer {
            return Some(Next::Offer(offer));
        }
        let (again, to_open) = look_at_sticks(ask, clock());
        if let Some(device) = to_open {
            return Some(Next::Open(device));
        }
        let (again_plugged, to_ask) = look_at_plugged(ask, clock());
        if let Some(device) = to_ask {
            return Some(Next::Ask(device));
        }
        let shown = snapshot();
        let (notice, held) = {
            let (mut notices, now) = (notices(), clock());
            (notices.next(&shown, now), notices.held(now))
        };
        if notice.is_some() {
            return notice.map(Next::Notice);
        }
        // One that is held back, or a stick, is due without any news.
        let due = held.into_iter().chain(again).chain(again_plugged).min();
        let left = limit.map(|limit| limit.saturating_sub(clock() - quiet));
        let is_last = left.is_some_and(|left| due.is_none_or(|due| left < due));
        if news(if is_last { left } else { due }) {
            quiet = clock();
        } else if is_last {
            return None;
        }
    }
}

/// Whether the app's own screen is @in_front: a refused file has its warning there, and no notification. Once
/// it is, the notification of the disks is given again, as Android may have refused it before. Only then the user is
/// asked about a stick. Waits
/// for no engine call.
pub fn front(in_front: bool) {
    let refused = shown().refused;
    notices().front(in_front, refused);
    plugged().front(in_front);
    NOTICES_NEWS.tell();
}

/// The user is asked whether the app may show notifications: once more at most, if there is no answer.
pub fn notices_asked() {
    settings::change(|settings| settings.notices_asked = settings.notices_asked.once_more());
}

/// The user has answered that, whatever the answer: never again.
pub fn notices_answered() {
    settings::change(|settings| settings.notices_asked = Asked::Done);
    notices().answered();
    NOTICES_NEWS.tell();
}

/// A row per open volume, in @projection (null: the default columns). Its summary begins with the damage
/// known of the disk, that in the data of files among it.
pub fn roots(projection: Option<Vec<String>>) -> Result<Table> {
    on_engine(move |r| Ok(root_table(&r.roots(), projection.as_deref())))
}

/// The document @id's row, in @projection.
pub fn document(id: String, projection: Option<Vec<String>>) -> Result<Table> {
    on_engine(move |r| Ok(doc_table(&[r.document(&id)?], projection.as_deref())))
}

/// The rows of the directory @id's entries that are shown, in @projection, with a warning if some may be
/// missing or wrong: entries of it were left out, or the disk's index is damaged or could not be read whole.
pub fn children(id: String, projection: Option<Vec<String>>) -> Result<Table> {
    on_engine(move |r| {
        let rows = r.children(&id)?;
        Ok(Table {
            warning: r.warning(&id),
            ..doc_table(&rows, projection.as_deref())
        })
    })
}

/// Whether the document @id is the document @parent or below it (`Provider.isChildDocument`,
/// documents-provider.md, *Trees*): false for any id that is not of the same open volume, or
/// not listed since it opened. Never reads the disk.
pub fn is_child(parent: String, id: String) -> Result<bool> {
    on_engine(move |r| Ok(r.is_child(&parent, &id)))
}

/// `"r"`, the one mode a document opens in (documents-provider.md, *Read-only behaviour*).
pub fn check_mode(mode: &str) -> Result<()> {
    match mode {
        "r" => Ok(()),
        _ => Err(AppError::new(
            Kind::Unsupported,
            format!("mode {mode:?}: documents open read-only, mode \"r\" only"),
        )),
    }
}

/// The app's files directory is @dir: the settings kept there hold from now on. Called once, before the
/// first file is opened. Waits for no engine call.
pub fn start(dir: &Path) {
    settings::start(dir);
    always::start(dir);
}

/// The appearance of the screens, kept with the settings.
pub fn set_appearance(appearance: ThemePreference) {
    settings::change(|settings| settings.appearance = appearance);
}

/// Whether Android is to offer the app for every USB stick that is plugged in, kept with the settings;
/// [`wait_for_next`] gives it to Java.
pub fn set_every_stick(on: bool) {
    settings::change(|settings| settings.every_stick = on);
    NOTICES_NEWS.tell();
}

/// The rescue place of the disk open as @open, an [`Offer`](crate::rescue::Offer) of the [`snapshot`]: as
/// @rescue has it, or None: off. While it is on, other apps have a second root for the disk ([`roots`]), with
/// ids that the disk's own root does not take, and the other way round. There a damaged file is given out with
/// zeroes for what cannot be had, and [`losses`] say how much that is; the normal place refuses it as before.
/// It goes off when the disk is closed and is never kept. A file already open there reads on until its
/// release or the close. False: no such disk is open, or it is not one that can have it. Waits for no engine
/// call; any thread may call it. For Rust only, as [`damage`].
pub fn set_rescue(open: u64, rescue: Option<Rescue>) -> bool {
    if !shown().rescues.iter().any(|offer| offer.open == open) {
        return false;
    }
    let before = match rescue {
        Some(rescue) => switches_of(&RESCUES).insert(open, rescue),
        None => switches_of(&RESCUES).remove(&open),
    };
    if before != rescue {
        let is = match rescue {
            Some(Rescue { all: true, .. }) => "on, with all files",
            Some(_) => "on",
            None => "off",
        };
        log(
            Priority::Info,
            &format!("the rescue of damaged files: {is}"),
        );
        WORSE.tell();
    }
    true
}

/// The regular file @id opened in @mode: a handle bound to this open of its volume, for [`read`]
/// and [`release`], and its size. One that cannot be trusted ([`doubt`]) is refused as `Damaged`
/// or `Unread`: no handle, no byte. One that can only not be verified opens, and is in the [`losses`]. If there
/// is a warning about a refusal on the app's screen, the error's message, which the other app may show, names the app.
/// One of the rescue place ([`set_rescue`]) is given out as its name there says.
pub fn open(id: String, mode: &str) -> Result<Opened> {
    check_mode(mode)?;
    let opened = on_engine(move |r| r.open_document(&id));
    opened.map_err(|e| {
        if refused(&e) {
            e.and(texts::APP_TELLS_MORE)
        } else {
            e
        }
    })
}

/// Up to @len bytes from @offset of the document open as @handle; fewer only at its end. `Gone`
/// once the volume it was opened on has closed, also after the same filesystem opens again.
pub fn read(handle: u64, offset: u64, len: usize) -> Result<Vec<u8>> {
    let read = on_engine(move |r| r.read(handle, offset, len));
    read.inspect_err(|e| {
        refused(e);
    })
}

/// The handle @handle freed; `NotFound` if it is not open.
pub fn release(handle: u64) -> Result<()> {
    on_engine(move |r| r.release(handle))
}

/// What the app knows of its disks, as of the last call that ended. Does not wait for the engine, so
/// not for a disk being opened either.
pub fn snapshot() -> Snapshot {
    let stopped = poisoned().map(|first| Stopped::Poisoned(first.clone()).unnamed());
    let (settings, unsaved) = settings::now();
    let mut now = shown().clone();
    let on = switches_of(&RESCUES);
    for offer in &mut now.rescues {
        offer.on = on.get(&offer.open).copied();
    }
    drop(on);
    now.sticks.extend(plugged().sticks());
    now.give_back = mixed().iter().map(|name| format!("usb:{name}")).collect();
    Snapshot {
        stopped,
        settings,
        unsaved,
        ..now
    }
}

/// The files and folders refused, not completely read or not verified so far, of the disk whose
/// [`Listed`](crate::losses::Listed) in the [`snapshot`] names @list: open, gone or closed. None if that
/// list is no longer kept. Waits for no engine call, as [`snapshot`].
pub fn losses(list: u64) -> Option<Losses> {
    locked(&LISTS).losses(list)
}

/// At most @most entries of it from @first on, for a screen that shows a page: see [`losses`].
pub fn losses_part(list: u64, first: usize, most: usize) -> Option<Part> {
    locked(&LISTS).part(list, first, most)
}

/// The text for the app's screen: every disk and its state, and the last failure to open one.
pub fn status() -> String {
    snapshot().text()
}

/// The report: what the app and the system are, every disk and its state, and the log. Waits for no
/// engine call, as [`snapshot`].
pub fn report(form: Form) -> String {
    report::text(form, &snapshot(), &kept())
}

/// As [`report`], but short enough to be handed to another app.
pub fn report_to_share(form: Form) -> String {
    report::to_share(form, &snapshot(), &kept())
}

/// The name of the file [`write_report`] makes.
pub const REPORT: &str = "report.txt";

/// The full [`report`] as the file [`REPORT`] in @dir, the app's files directory, whole or not at all: if
/// it fails, there is no older one either that could be taken for it. For tests over adb (decision of
/// 2026-12-22, Q4), so of the debug build only, as [`open_image`].
pub fn write_report(dir: &Path) -> Result<()> {
    let at = |e: std::io::Error| AppError::new(Kind::Io, format!("{REPORT}: {e}"));
    let (path, new) = (dir.join(REPORT), dir.join(format!("{REPORT}.new")));
    if let Err(e) = std::fs::remove_file(&path)
        && e.kind() != std::io::ErrorKind::NotFound
    {
        return Err(at(e));
    }
    std::fs::write(&new, report(Form::Full)).map_err(at)?;
    std::fs::rename(&new, path).map_err(at)
}

#[cfg(test)]
mod tests {
    #[cfg(any(target_os = "android", target_os = "linux"))]
    use abfs_block_source::usb::usbfs::{Bound, OpenError};

    #[cfg(any(target_os = "android", target_os = "linux"))]
    use super::*;
    use crate::state::{Access, Disk, DiskState};

    #[test]
    fn image_names_stay_in_the_files_directory() {
        for bad in ["", ".", "..", "../smoke.img", "a/b", "/smoke.img", "a\0b"] {
            assert_eq!(
                check_image_name(bad).unwrap_err().kind,
                Kind::Unsupported,
                "{bad:?}"
            );
        }
        for good in ["smoke.img", "..img", "a b.img"] {
            check_image_name(good).unwrap();
        }
    }

    /// @f wakes the thread that waits for the next notification, each time. Another test may tell news at the
    /// same moment, but not at that of every round; only here is it taken, by one test at a time.
    fn assert_wakes_the_notices(f: impl Fn()) {
        const ROUNDS: usize = 50;
        static ONE: Mutex<()> = Mutex::new(());
        let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
        for round in 0..ROUNDS {
            NOTICES_NEWS.wait(Some(Duration::ZERO));
            f();
            assert!(NOTICES_NEWS.wait(Some(Duration::ZERO)), "round {round}");
        }
    }

    fn open_disk(device: &str) -> Disk {
        Disk {
            root_id: "id".into(),
            title: "Stick".into(),
            device: device.into(),
            size: 4096,
            access: Access::Open,
            state: DiskState::NoDamageRecorded,
            recorded: false,
            unread: Default::default(),
            cut_off: false,
            partition: None,
            remarks: Vec::new(),
            listed: None,
        }
    }

    #[test]
    fn another_list_of_disks_wakes_the_notices() {
        let disk = open_disk("usb:1");
        // In the snapshot, but no longer in the registry: as after a close.
        assert_wakes_the_notices(|| {
            shown().disks = vec![disk.clone()];
            on_engine(|_| Ok::<_, AppError>(())).expect("the engine");
            assert_eq!(shown().disks, []);
        });
    }

    #[test]
    fn a_refusal_wakes_the_notices() {
        let e = AppError::new(Kind::Damaged, "why").with_place(Some(1));
        assert_wakes_the_notices(|| assert!(refused(&e)));
    }

    #[test]
    fn of_several_failures_each_is_told_and_what_is_said_of_the_stick_once() {
        let _one = one_at_a_time();
        let refused = |number: u32, has_disk: bool| {
            let mut disk = open_disk("usb:told");
            disk.access = Access::CannotOpen("why".into());
            disk.partition = Some(number);
            disk.remarks = vec![
                Remark {
                    text: "of the stick".into(),
                    is_warning: false,
                },
                Remark {
                    text: "of each".into(),
                    is_warning: true,
                },
            ];
            let msg = format!("usb:told, partition {number}: why");
            let refused = Refused {
                disk: has_disk.then(|| Box::new(disk)),
                ..AppError::new(Kind::Io, msg).into()
            };
            (number, refused)
        };
        let told = |open: &[&str]| {
            let roots = Roots {
                open: open.iter().map(|root| root.to_string()).collect(),
                refused: vec![refused(1, false), refused(2, true), refused(3, true)],
                ..Roots::default()
            };
            let first = first_of("usb:told", roots);
            let failures = std::mem::take(&mut shown().failures);
            assert_eq!(failures[0], Failure::other("why", "usb:told", Some(1)));
            let remarks = failures[1..].iter().map(|failure| match failure {
                Failure::Disk(disk) => disk.remarks.len(),
                other => panic!("{other:?}"),
            });
            (first, remarks.collect::<Vec<_>>())
        };
        let (first, remarks) = told(&[]);
        assert_eq!(first.unwrap_err().msg, "usb:told, partition 1: why");
        assert_eq!(remarks, [2, 1]);
        let is_logged = || {
            let report = report(Form::Full);
            [1, 2, 3].map(|n| report.contains(&format!("usb:told, partition {n}: why")))
        };
        // The one that is given back is logged by who gets it.
        assert_eq!(is_logged(), [false, true, true]);
        let (first, remarks) = told(&["a", "b"]);
        assert_eq!(first.as_deref(), Ok("a"));
        assert_eq!(remarks, [1, 1]);
        assert_eq!(is_logged(), [true; 3]);
    }

    #[test]
    fn what_is_said_of_the_stick_is_shown_if_no_disk_can_say_it() {
        let _one = one_at_a_time();
        let failed = |numbers: &[u32], open: &[&str]| {
            let refused = |number: &u32| {
                let error = AppError::new(Kind::Timeout, "late");
                (*number, error.into())
            };
            let roots = Roots {
                open: open.iter().map(|root| root.to_string()).collect(),
                refused: numbers.iter().map(refused).collect(),
                not_tried: vec![3, 4],
                remarks: vec![Remark::new("of the stick")],
            };
            let _ = first_of("usb:said", roots);
            let mut failures = std::mem::take(&mut shown().failures);
            let texts = failures.iter_mut().map(|failure| {
                let remarks = failure.remarks().iter();
                remarks.map(|remark| remark.text.clone()).collect()
            });
            texts.collect::<Vec<Vec<_>>>()
        };
        let late = "Partitions 3 and 4 were not tried, because the stick did not answer in time.";
        assert_eq!(failed(&[1], &[]), [["of the stick", late]]);
        assert_eq!(failed(&[1, 2], &[]), [["of the stick"], [late]]);
        assert_eq!(failed(&[2], &["a"]), [[late]]);
    }

    #[test]
    fn a_failure_is_kept_until_a_success() {
        let _one = one_at_a_time();
        let first = Refused::from(AppError::new(Kind::Io, "usb:kept: first"));
        let e = remembered::<()>("usb:kept", Err(first)).unwrap_err();
        assert_eq!(e.kind, Kind::Io);
        let first = Failure::other("first", "usb:kept", None);
        assert_eq!(shown().failures, [first]);
        assert_eq!(remembered("usb:kept", Ok(3)).unwrap(), 3);
        assert_eq!(shown().failures, []);
    }

    #[test]
    fn a_device_that_was_not_opened_is_told_with_the_reason() {
        for (allowed, why) in [
            (false, "access to the device was not allowed"),
            (true, "Android gave no connection to the device"),
        ] {
            let device = "usb:/dev/bus/usb/001/002";
            let is = Failure::other(&not_opened_text(device, allowed), device, None);
            assert_eq!(is, Failure::other(why, device, None));
        }
    }

    #[test]
    fn a_device_is_shown_as_opening_until_its_open_ends() {
        let count = |device: &str| {
            let opening = snapshot().opening;
            opening.iter().filter(|d| *d == device).count()
        };
        let first = Opening::new("usb:test-1");
        let second = Opening::new("usb:test-2");
        assert_eq!((count("usb:test-1"), count("usb:test-2")), (1, 1));
        assert!(status().contains("Opening usb:test-1 ..."));
        drop(first);
        assert_eq!((count("usb:test-1"), count("usb:test-2")), (0, 1));
        drop(second);
        assert_eq!(count("usb:test-2"), 0);
    }

    /// A scratch file of @bytes, removed on drop.
    #[cfg(any(target_os = "android", target_os = "linux"))]
    struct Scratch(std::path::PathBuf);

    #[cfg(any(target_os = "android", target_os = "linux"))]
    impl Scratch {
        fn new(test: &str, bytes: &[u8]) -> Scratch {
            let path = std::env::temp_dir().join(format!("abfs-app-{}-{test}", std::process::id()));
            std::fs::write(&path, bytes).expect("writing a scratch file");
            Scratch(path)
        }
    }

    #[cfg(any(target_os = "android", target_os = "linux"))]
    impl Drop for Scratch {
        fn drop(&mut self) {
            if let Err(e) = std::fs::remove_file(&self.0) {
                eprintln!("removing {}: {e}", self.0.display());
            }
        }
    }

    fn disks(list: Vec<vold::Disk>) -> Word {
        let attached = Some(Vec::new());
        Word::Disks {
            list,
            attached,
            marks: Vec::new(),
        }
    }

    /// A USB disk, where the [`Fake`] is, with volumes in the states @volumes.
    fn disk(volumes: &[i32]) -> vold::Disk {
        vold::Disk {
            id: "disk:8,0".into(),
            port: Some("1-1".into()),
            size: None,
            volumes: volumes.to_vec(),
        }
    }

    fn listed(volumes: &[i32]) -> Word {
        disks(vec![disk(volumes)])
    }

    /// Android has looked at the disk and has no use for it.
    fn free() -> Word {
        listed(&[])
    }

    /// The same of one with a volume, which can have been checked before.
    fn unmountable() -> Word {
        listed(&[6])
    }

    /// The tests with sticks, one at a time: a look at them is one at all.
    fn one_at_a_time() -> MutexGuard<'static, ()> {
        static ONE: Mutex<()> = Mutex::new(());
        ONE.lock().unwrap_or_else(PoisonError::into_inner)
    }

    std::thread_local! {
        /// The time of a test, which goes on only by what is waited for.
        static TIME: std::cell::Cell<Instant> = std::cell::Cell::new(Instant::now());
    }

    pub(super) fn now() -> Instant {
        TIME.get()
    }

    fn pass(time: Duration) {
        TIME.set(now() + time);
    }

    fn later() -> Instant {
        now() + LOOK_AT_MOST / 2
    }

    /// Two looks, as a disk that is new in the list, or whose volumes went, is given a moment.
    fn look(ask: Ask<'_>, at: Instant) -> (Option<Duration>, Option<String>) {
        let first = look_at_sticks(ask, at);
        if first.1.is_some() {
            return first;
        }
        look_at_sticks(ask, at + Duration::from_secs(1))
    }

    /// Whether @name is to be opened within a minute, by the clock, as the open that follows goes by it too.
    fn comes_free(ask: Ask<'_>, name: &str) -> bool {
        let end = now() + Duration::from_secs(60);
        while now() < end {
            if look_at_sticks(ask, now()).1.as_deref() == Some(name) {
                return true;
            }
            pass(Duration::from_millis(5));
        }
        false
    }

    fn late() -> Instant {
        now() + LOOK_AT_MOST
    }

    #[cfg(any(target_os = "android", target_os = "linux"))]
    fn watch(device: &impl std::os::fd::AsFd) -> Timed {
        Timed(abfs_block_source::usb::usbfs::Watch::new(device.as_fd()).expect("a watch"))
    }

    /// A device that waits by the clock of the test.
    #[cfg(any(target_os = "android", target_os = "linux"))]
    struct Timed(abfs_block_source::usb::usbfs::Watch);

    #[cfg(any(target_os = "android", target_os = "linux"))]
    impl Device for Timed {
        type Disk = <abfs_block_source::usb::usbfs::Watch as Device>::Disk;

        fn clock(&self) -> Clock {
            now
        }

        fn is_gone_within(&self, limit: Duration) -> bool {
            pass(limit);
            Device::is_gone_within(&self.0, Duration::ZERO)
        }

        fn age(&self) -> Option<Duration> {
            Device::age(&self.0)
        }

        fn bound(&self) -> std::result::Result<Bound, OpenError> {
            Device::bound(&self.0)
        }

        fn port(&self) -> Option<String> {
            Device::port(&self.0)
        }

        fn take(&self, name: &str, had: Bound) -> std::result::Result<Self::Disk, OpenError> {
            Device::take(&self.0, name, had)
        }

        fn give_back(&self) -> std::result::Result<bool, OpenError> {
            Device::give_back(&self.0)
        }
    }

    /// `open_usb` on a regular file of @bytes: its error.
    #[cfg(any(target_os = "android", target_os = "linux"))]
    fn open_usb_file(test: &str, bytes: &[u8]) -> AppError {
        let scratch = Scratch::new(test, bytes);
        let file = std::fs::File::open(&scratch.0).expect("the scratch file");
        open_usb_beside(&free, watch(&file), "/dev/bus/usb/001/002").unwrap_err()
    }

    #[cfg(any(target_os = "android", target_os = "linux"))]
    #[test]
    fn open_usb_on_what_is_not_usbfs_fails_with_its_kind() {
        let _one = one_at_a_time();
        let usb = "usb:/dev/bus/usb/001/002: ";
        // No descriptors at all: no mass-storage interface.
        let e = open_usb_file("empty", &[]);
        assert_eq!(e.kind, Kind::Unsupported, "{e}");
        assert!(e.msg.starts_with(usb), "{e}");
        // A stick's descriptors, its interface as alternate setting 1 only.
        let mut alt = abfs_usb_sim::descriptors();
        alt[18 + 9 + 3] = 1;
        let e = open_usb_file("alt", &alt);
        assert_eq!(e.kind, Kind::Unsupported, "{e}");
        assert!(e.msg.contains("alternate setting 1"), "{e}");
        // A stick's descriptors: found, but a regular file takes no usbfs ioctl.
        let e = open_usb_file("stick", &abfs_usb_sim::descriptors());
        assert_eq!(e.kind, Kind::Refused, "{e}");
        assert!(e.msg.starts_with(usb), "{e}");
        // A directory cannot be read.
        let dir = std::fs::File::open(std::env::temp_dir()).expect("the temporary directory");
        let e = open_usb_beside(&free, watch(&dir), "dir").unwrap_err();
        assert_eq!(e.kind, Kind::Io, "{e}");
        assert!(e.msg.starts_with("usb:dir: "), "{e}");
    }

    /// Whether @is comes true within a minute.
    #[cfg(any(target_os = "android", target_os = "linux"))]
    fn comes_true(is: impl Fn() -> bool) -> bool {
        let end = Instant::now() + Duration::from_secs(60);
        loop {
            if is() {
                return true;
            }
            if Instant::now() >= end {
                return false;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[cfg(any(target_os = "android", target_os = "linux"))]
    fn stick(device: &str) -> Option<Stick> {
        shown().sticks.iter().find(|s| s.device == device).cloned()
    }

    /// What a [`Fake`] was asked for.
    #[cfg(any(target_os = "android", target_os = "linux"))]
    struct Asked {
        /// Who has the interface, as the kernel would say.
        bound: Bound,
        /// A driver comes right after the next answer that there is none.
        driver_comes: bool,
        /// It is pulled out when it is taken next.
        is_pulled: bool,
        takes: usize,
        given_back: usize,
        /// The threads that waited for the unplug.
        waited: std::collections::HashSet<std::thread::ThreadId>,
        is_unplugged: bool,
    }

    /// A simulated stick with the bytes of a disk.
    #[cfg(any(target_os = "android", target_os = "linux"))]
    #[derive(Clone)]
    struct Fake {
        image: Vec<u8>,
        faults: Vec<(abfs_usb_sim::When, abfs_usb_sim::Fault)>,
        age: Option<Duration>,
        port: Option<&'static str>,
        /// With which [`Device::take`] fails.
        refuses: Option<fn() -> OpenError>,
        asked: Arc<Mutex<Asked>>,
    }

    #[cfg(any(target_os = "android", target_os = "linux"))]
    impl Fake {
        /// A disk of 1 MiB with @marks, each at its place.
        fn new(marks: &[(usize, &[u8])]) -> Fake {
            let mut image = vec![0; 1 << 20];
            for (at, mark) in marks {
                image[*at..at + mark.len()].copy_from_slice(mark);
            }
            Fake {
                image,
                faults: Vec::new(),
                age: Some(Duration::from_secs(3600)),
                port: Some("1-1"),
                refuses: None,
                asked: Arc::new(Mutex::new(Asked {
                    bound: Bound::Kernel,
                    driver_comes: false,
                    is_pulled: false,
                    takes: 0,
                    given_back: 0,
                    waited: std::collections::HashSet::new(),
                    is_unplugged: false,
                })),
            }
        }

        /// It with @mark at @at.
        fn with(mut self, at: usize, mark: &[u8]) -> Fake {
            self.image[at..at + mark.len()].copy_from_slice(mark);
            self
        }

        fn exfat() -> Fake {
            Fake::new(&[(3, b"EXFAT   "), (510, &[0x55, 0xaa])])
        }

        fn apfs() -> Fake {
            Fake::new(&[(32, b"NXSB"), (36, &4096u32.to_le_bytes())])
        }

        /// It, while @bound has it.
        fn of(self, bound: Bound) -> Fake {
            self.asked().bound = bound;
            self
        }

        fn unplug(&self, name: &str) {
            self.asked().is_unplugged = true;
            let is_gone = || stick(&format!("usb:{name}")).is_none();
            assert!(comes_true(is_gone), "{name}: unplugged");
        }

        fn asked(&self) -> MutexGuard<'_, Asked> {
            self.asked.lock().expect("no panic")
        }

        fn counts(&self) -> (usize, usize) {
            let asked = self.asked();
            (asked.takes, asked.given_back)
        }
    }

    #[cfg(any(target_os = "android", target_os = "linux"))]
    impl Device for Fake {
        type Disk = Claimed;

        fn clock(&self) -> Clock {
            now
        }

        fn age(&self) -> Option<Duration> {
            self.age
        }

        fn bound(&self) -> std::result::Result<Bound, OpenError> {
            let mut asked = self.asked();
            let bound = asked.bound;
            if asked.driver_comes && bound == Bound::Nobody {
                (asked.driver_comes, asked.bound) = (false, Bound::Kernel);
            }
            Ok(bound)
        }

        fn port(&self) -> Option<String> {
            self.port.map(String::from)
        }

        fn is_gone_within(&self, limit: Duration) -> bool {
            self.asked().waited.insert(std::thread::current().id());
            pass(limit);
            // The thread that waits for the unplug has nothing else to do.
            if limit == LOOK_SLOWLY {
                std::thread::sleep(Duration::from_millis(2));
            }
            self.asked().is_unplugged
        }

        fn take(&self, _: &str, had: Bound) -> std::result::Result<Claimed, OpenError> {
            let interface = 0;
            let mut asked = self.asked();
            match (had, asked.bound) {
                (Bound::Nobody, Bound::Kernel | Bound::Program) => {
                    return Err(OpenError::Changed { interface });
                }
                (_, Bound::Program) => return Err(OpenError::InUse { interface }),
                _ => {}
            }
            asked.takes += 1;
            asked.is_unplugged |= asked.is_pulled;
            if let Some(refuses) = self.refuses {
                let e = refuses();
                if e.is_unbound() {
                    asked.bound = Bound::Nobody;
                }
                return Err(e);
            }
            asked.bound = Bound::Program;
            drop(asked);
            let sim = abfs_usb_sim::UsbSim::new(self.image.clone(), 512).expect("a stick");
            for (when, fault) in &self.faults {
                sim.handle().schedule(*when, fault.clone());
            }
            Ok(Claimed(sim, Arc::clone(&self.asked)))
        }

        fn give_back(&self) -> std::result::Result<bool, OpenError> {
            let mut asked = self.asked();
            assert_eq!(asked.bound, Bound::Nobody, "the kernel says EBUSY");
            asked.bound = Bound::Kernel;
            asked.given_back += 1;
            Ok(true)
        }
    }

    /// A check that found bcachefs keeps the device, and "Give back" is the notice an unplug is.
    #[cfg(any(target_os = "android", target_os = "linux"))]
    #[test]
    fn a_check_that_found_bcachefs_is_given_back_when_asked() {
        let _one = one_at_a_time();
        let usb = Fake::exfat().of(Bound::Nobody);
        remember("found", usb.clone());
        let listed = |name| snapshot().give_back.iter().any(|one| one == name);
        assert!(listed("usb:found"));
        give_back("usb:found");
        let back = next_by(now, pass, |_| false, Some(Duration::ZERO), &free);
        assert_eq!(back.expect("given back").to_java(), ["back", "found"]);
        assert_eq!(usb.counts(), (0, 1));
        assert!(!listed("usb:found"));
    }

    /// The simulated stick while we have it.
    #[cfg(any(target_os = "android", target_os = "linux"))]
    struct Claimed(abfs_usb_sim::UsbSim, Arc<Mutex<Asked>>);

    #[cfg(any(target_os = "android", target_os = "linux"))]
    impl Drop for Claimed {
        fn drop(&mut self) {
            // The kernel binds no driver again by itself.
            self.1.lock().expect("no panic").bound = Bound::Nobody;
        }
    }

    #[cfg(any(target_os = "android", target_os = "linux"))]
    mod claimed {
        use super::{Claimed, Duration};
        use abfs_block_source::usb::{Pipe, TransferError, Transport};

        type Result<T> = std::result::Result<T, TransferError>;

        impl Transport for Claimed {
            fn bulk_in(&mut self, buf: &mut [u8], timeout: Duration) -> Result<usize> {
                self.0.bulk_in(buf, timeout)
            }
            fn bulk_out(&mut self, data: &[u8], timeout: Duration) -> Result<usize> {
                self.0.bulk_out(data, timeout)
            }
            fn clear_halt(&mut self, pipe: Pipe) -> Result<()> {
                self.0.clear_halt(pipe)
            }
            fn reset(&mut self, timeout: Duration) -> Result<()> {
                self.0.reset(timeout)
            }
            fn get_max_lun(&mut self, timeout: Duration) -> Result<Option<u8>> {
                self.0.get_max_lun(timeout)
            }
        }
    }

    /// Every read of the stick fails for good.
    #[cfg(any(target_os = "android", target_os = "linux"))]
    fn unreadable() -> Vec<(abfs_usb_sim::When, abfs_usb_sim::Fault)> {
        use abfs_block_source::usb::scsi::OP_READ_10;
        use abfs_usb_sim::{Fault, Sense, When};
        let medium_error = Sense {
            key: 3,
            asc: 0x11,
            ascq: 0,
        };
        let fails = |n| (When::Op(OP_READ_10, n), Fault::Sense(medium_error));
        (0..100).map(fails).collect()
    }

    #[cfg(any(target_os = "android", target_os = "linux"))]
    #[test]
    fn a_stick_without_a_sign_of_bcachefs_is_given_back_whatever_failed() {
        let _one = one_at_a_time();
        use abfs_block_source::usb::scsi::OP_TEST_UNIT_READY;
        use abfs_usb_sim::{Fault, Sense, When};
        let no_medium = Sense {
            key: 2,
            asc: 0x3a,
            ascq: 0,
        };
        let claimed_by_another = || OpenError::Claim {
            interface: 0,
            errno: 16,
        };
        let cases = [
            ("other", Fake::exfat(), "exFAT"),
            (
                "claim",
                Fake {
                    refuses: Some(claimed_by_another),
                    ..Fake::exfat()
                },
                "another app",
            ),
            (
                "no-card",
                Fake {
                    faults: (0..100)
                        .map(|n| (When::Op(OP_TEST_UNIT_READY, n), Fault::Sense(no_medium)))
                        .collect(),
                    ..Fake::exfat()
                },
                texts::STICK_PUT_IN,
            ),
            (
                "unreadable",
                Fake {
                    faults: unreadable(),
                    ..Fake::exfat()
                },
                "It could not be looked at",
            ),
        ];
        for (name, usb, says) in cases {
            open_usb_beside(&free, usb.clone(), name).unwrap_err();
            assert_eq!(usb.counts(), (1, 1), "{name}: taken, given back");
            let is = stick(&format!("usb:{name}")).expect(name);
            assert!(is.text().contains(says), "{name}: {}", is.text());
            // Not taken away again before the next plug-in.
            let e = open_usb_beside(&free, usb.clone(), name).unwrap_err();
            assert!(e.msg.contains(says), "{e}");
            assert_eq!(usb.counts(), (1, 1), "{name}: left alone");
            assert_eq!(is.reader, Reader::NotKnown);
            look(&free, later());
            let is = stick(&format!("usb:{name}")).expect(name);
            let is_empty = name == "no-card";
            if is_empty {
                assert_eq!(is.reader, Reader::NotKnown, "no notification");
                assert_eq!(is.title(), texts::STICK_EMPTY);
            } else {
                assert_eq!(is.reader, Reader::Nobody, "whatever it has");
            }
            let tables = &snapshot().timetables;
            let lines = tables[0].text().join("\n");
            assert!(lines.contains("no bcachefs seen: given back"), "{lines}");
            let ends = lines.ends_with("Android does not open it either");
            assert_eq!(ends, !is_empty, "{lines}");
            usb.unplug(name);
        }
    }

    #[cfg(any(target_os = "android", target_os = "linux"))]
    #[test]
    fn a_stick_that_is_ours_or_was_not_taken_is_not_given_back() {
        let _one = one_at_a_time();
        use bcachefs_kernel::sb::io::BCHFS_MAGIC;
        // The mark of a superblock and nothing else of one.
        let ours = Fake::new(&[(4096 + 24, &BCHFS_MAGIC)]);
        let still_androids = || OpenError::Disconnect {
            interface: 0,
            errno: 13,
        };
        let untouched = Fake {
            refuses: Some(still_androids),
            ..Fake::exfat()
        };
        for (name, usb) in [("ours", ours), ("untouched", untouched)] {
            for takes in 1..3 {
                open_usb_beside(&free, usb.clone(), name).unwrap_err();
                assert_eq!(usb.counts(), (takes, 0), "{name}");
                assert_eq!(stick(&format!("usb:{name}")), None, "{name}");
            }
        }
    }

    /// An MBR's entries: the type, the first sector and the number of sectors of each.
    fn mbr(entries: &[(u8, u16, u16)]) -> Vec<(usize, Vec<u8>)> {
        let mut marks = vec![(510, vec![0x55, 0xaa])];
        for (i, (kind, first, sectors)) in entries.iter().enumerate() {
            let at = 446 + 16 * i;
            marks.push((at + 4, vec![*kind]));
            marks.push((at + 8, first.to_le_bytes().to_vec()));
            marks.push((at + 12, sectors.to_le_bytes().to_vec()));
        }
        marks
    }

    #[cfg(any(target_os = "android", target_os = "linux"))]
    impl Fake {
        /// It with the partitions @entries of an [`mbr`], the first with the mark of a superblock of bcachefs, the
        /// second with exFAT.
        fn with_partitions(entries: &[(u8, u16, u16)]) -> Fake {
            use bcachefs_kernel::sb::io::BCHFS_MAGIC;
            let at = |i: usize| entries.get(i).map(|entry| usize::from(entry.1) * 512);
            let mut marks = mbr(entries);
            marks.extend(at(0).map(|at| (at + 4096 + 24, BCHFS_MAGIC.to_vec())));
            marks.extend(at(1).map(|at| (at + 3, b"EXFAT   ".to_vec())));
            marks.extend(at(1).map(|at| (at + 510, vec![0x55, 0xaa])));
            let marks: Vec<_> = marks.iter().map(|(at, mark)| (*at, &mark[..])).collect();
            Fake::new(&marks)
        }
    }

    #[cfg(any(target_os = "android", target_os = "linux"))]
    #[test]
    fn a_stick_with_bcachefs_in_a_partition_is_kept_and_one_that_opens_none_is_given_back() {
        let _one = one_at_a_time();
        // The mark of a superblock and nothing else of one: the open fails, as it does with one that is damaged.
        let ours = Fake::with_partitions(&[(0x83, 64, 256)]);
        let e = open_usb_beside(&free, ours.clone(), "part").unwrap_err();
        assert!(e.msg.contains("usb:part, partition 1"), "{e}");
        assert_eq!((ours.counts(), stick("usb:part")), ((1, 0), None));
        let table = snapshot().tables[0].clone();
        assert_eq!(table.device, "usb:part");
        let line = "partition 1: type 0x83, start 32768, 131072 bytes, in it: bcachefs";
        assert_eq!(table.lines, ["MBR", line]);

        // Of two each says its own; what is said of the stick is not said by both.
        let both = Fake::with_partitions(&[(0x83, 64, 256), (0x83, 512, 256)]);
        let both = both
            .with(512 * 512, &[0; 512])
            .with(512 * 512 + 4096 + 24, &bcachefs_kernel::sb::io::BCHFS_MAGIC);
        let e = open_usb_beside(&free, both.clone(), "both").unwrap_err();
        assert!(e.msg.contains("usb:both, partition 1"), "{e}");
        assert_eq!((both.counts(), stick("usb:both")), ((1, 0), None));
        let failures = shown().failures.clone();
        let numbers = failures.iter().map(|failure| match failure {
            Failure::Other {
                device, partition, ..
            } => (device.as_str(), *partition),
            Failure::Disk(disk) => panic!("{disk:?}"),
        });
        let numbers: Vec<_> = numbers.collect();
        assert_eq!(numbers, [("usb:both", Some(1)), ("usb:both", Some(2))]);

        let past = Fake::with_partitions(&[(0x83, 64, 4096)]);
        open_usb_beside(&free, past.clone(), "past").unwrap_err();
        assert_eq!(past.counts(), (1, 1), "given back");
        let text = stick("usb:past").expect("shown").text();
        let why = "Partition 1 is not completely on this stick.";
        assert_eq!(text, format!("{} {why}", texts::BCACHEFS_NOT_OPENED));
        past.unplug("past");
        // Plugged in again without a table: the report has none of it.
        open_usb_beside(&free, Fake::apfs(), "past").unwrap_err();
        assert!(snapshot().tables.iter().all(|t| t.device != "usb:past"));
        forget("usb:past");
    }

    #[cfg(any(target_os = "android", target_os = "linux"))]
    #[test]
    fn a_stick_refused_for_its_table_is_given_back_whatever_is_on_the_whole_disk() {
        use abfs_block_source::usb::scsi::OP_READ_10;
        use abfs_usb_sim::{Fault, Sense, When};
        use bcachefs_kernel::sb::io::BCHFS_MAGIC;

        let _one = one_at_a_time();
        let mut marks = mbr(&[(0x83, 64, 256)]);
        marks.push((4096 + 24, BCHFS_MAGIC.to_vec()));
        let marks: Vec<_> = marks.iter().map(|(at, mark)| (*at, &mark[..])).collect();
        // The fourth read, that of the partition's start, fails; the whole disk's start could be read again.
        let bad = Sense {
            key: 3,
            asc: 0x11,
            ascq: 0,
        };
        let fault = (When::Op(OP_READ_10, 3), Fault::Sense(bad));
        let usb = Fake {
            faults: vec![fault],
            ..Fake::new(&marks)
        };
        let e = open_usb_beside(&free, usb.clone(), "table").unwrap_err();
        let why = "the start of partition 1 could not be read";
        assert!(e.msg.contains(why), "{e}");
        assert_eq!(usb.counts(), (1, 1), "given back");
        assert!(stick("usb:table").expect("shown").text().contains(why));
        usb.unplug("table");
    }

    #[cfg(any(target_os = "android", target_os = "linux"))]
    #[test]
    fn a_stick_beside_androids_partition_is_opened_only_on_androids_word() {
        let _one = one_at_a_time();
        let mixed = || Fake::with_partitions(&[(0x83, 64, 256), (0x07, 512, 256)]);
        let unmounted = || Word::Mounted(false);
        // What is in an extended partition is not looked at.
        let maybe = Fake::with_partitions(&[(0x83, 64, 256), (0x0f, 512, 256)]);
        for (name, usb, ask, counts) in [
            ("said", mixed(), &unmountable as Ask<'_>, (1, 0)),
            ("no-driver", mixed().of(Bound::Nobody), &unmounted, (1, 0)),
            ("not-seen", mixed(), &unmounted, (1, 1)),
            ("maybe", maybe, &unmounted, (1, 1)),
        ] {
            // By the mounts alone a stick is free 15 s after the first look.
            while usb.counts().0 == 0 {
                open_usb_beside(ask, usb.clone(), name).unwrap_err();
                pass(LOOK_OFTEN);
            }
            assert_eq!(usb.counts(), counts, "{name}");
            let Some(is) = stick(&format!("usb:{name}")) else {
                assert_eq!(counts.1, 0, "{name}");
                continue;
            };
            assert!(is.text().contains(texts::HELD_FOR_ANDROID), "{}", is.text());
            // The time without a mount counts from the first look after it was given back.
            look(&unmounted, now());
            look(&unmounted, later());
            let reader = stick(&format!("usb:{name}")).expect("shown").reader;
            let want = if name == "maybe" {
                Reader::Perhaps
            } else {
                Reader::Android
            };
            assert_eq!(reader, want, "{name}: no notification");
            usb.unplug(name);
        }
    }

    #[cfg(any(target_os = "android", target_os = "linux"))]
    #[test]
    fn a_stick_that_android_opens_later_is_not_called_unreadable_any_more() {
        let _one = one_at_a_time();
        let usb = Fake::apfs();
        open_usb_beside(&free, usb.clone(), "later").unwrap_err();
        let reader = || stick("usb:later").expect("shown").reader;
        for (volumes, reads, again) in [
            (&[][..], Reader::Nobody, LOOK_SLOWLY),
            // The user lets Android format it.
            (&[4], Reader::Android, LOOK_SLOWLY),
            (&[1], Reader::NotKnown, LOOK_OFTEN),
            (&[2], Reader::Android, LOOK_SLOWLY),
            (&[6], Reader::Nobody, LOOK_SLOWLY),
        ] {
            let looked = look(&|| listed(volumes), later());
            assert_eq!(looked, (Some(again), None), "{volumes:?}");
            assert_eq!(reader(), reads, "{volumes:?}");
        }
        usb.unplug("later");
        assert_eq!(usb.counts(), (1, 1));
        assert!(comes_true(|| look(&free, later()) == (None, None)));
    }

    #[cfg(any(target_os = "android", target_os = "linux"))]
    #[test]
    fn a_stick_waits_for_android_and_is_opened_once_that_found_nothing() {
        let _one = one_at_a_time();
        let (absent, unmounted) = (|| disks(Vec::new()), || Word::Mounted(false));
        let checking = || listed(&[1]);
        let cases: [(&str, Ask<'_>, Ask<'_>); 3] = [
            ("checking", &checking, &unmountable),
            ("absent", &absent, &free),
            ("mounts", &unmounted, &unmounted),
        ];
        for (name, at_first, at_last) in cases {
            let usb = Fake::apfs();
            let device = format!("usb:{name}");
            let e = open_usb_beside(at_first, usb.clone(), name).unwrap_err();
            assert_eq!(e.kind, Kind::Refused, "{name}: {e}");
            let is = stick(&device).expect(name);
            assert_eq!(is, Stick::left(&device, Reader::NotKnown), "{name}");
            let looked = look(at_first, now());
            assert_eq!(looked, (Some(LOOK_OFTEN), None), "{name}");
            let opens = if name == "mounts" {
                let first = (Some(LOOK_OFTEN), None);
                assert_eq!(look(at_last, now()), first, "{name}");
                let (again, device) = (Some(LOOK_OFTEN), Some(name.to_string()));
                assert_eq!(look(at_last, later()), (again, device), "{name}");
                &free
            } else {
                assert!(comes_free(at_last, name), "{name}");
                at_last
            };
            let waits = (Some(LOOK_OFTEN), None);
            assert_eq!(look(at_last, now()), waits, "{name}: once");
            assert_eq!(usb.counts(), (0, 0), "{name}: not touched");
            // Java opens it.
            open_usb_beside(opens, usb.clone(), name).unwrap_err();
            assert_eq!(usb.counts(), (1, 1), "{name}: looked at");
            let table = snapshot().timetables[0].clone();
            assert_eq!(table.device, device);
            let steps = [
                "Android is not done with it",
                "to be opened",
                "taken",
                "given back",
            ];
            let mut lines = table.lines.iter();
            for step in steps {
                assert!(lines.any(|l| l.contains(step)), "{name}: {step}: {table:?}");
            }
            usb.unplug(name);
        }
    }

    #[cfg(any(target_os = "android", target_os = "linux"))]
    #[test]
    fn after_two_minutes_a_stick_in_doubt_is_not_touched_until_the_app_is_opened_again() {
        let _one = one_at_a_time();
        let two = |port: Option<String>| {
            let mut list = Vec::new();
            for volumes in [&[2][..], &[]] {
                list.push(vold::Disk {
                    port: port.clone(),
                    ..disk(volumes)
                });
            }
            disks(list)
        };
        let checked = || listed(&[1]);
        let absent = || disks(Vec::new());
        let unmatched = || two(None);
        let cases: [(&str, Ask<'_>, Reader, Reader); 3] = [
            ("checked", &checked, Reader::NotKnown, Reader::Unfinished),
            ("absent", &absent, Reader::NotKnown, Reader::Unfinished),
            // Another USB disk that Android has open, or this one.
            ("two", &unmatched, Reader::Perhaps, Reader::Perhaps),
        ];
        for (name, ask, before, after) in cases {
            let usb = Fake::apfs();
            let device = format!("usb:{name}");
            open_usb_beside(ask, usb.clone(), name).unwrap_err();
            let looked = look(ask, later());
            assert_eq!(looked, (Some(LOOK_OFTEN), None), "{name}");
            assert_eq!(stick(&device).expect(name).reader, before);
            assert_eq!(look(ask, late()), (None, None), "{name}");
            assert_eq!(stick(&device).expect(name).reader, after);
            // Free too late: it is not opened by itself.
            assert_eq!(look(&free, late()), (None, None), "{name}");
            assert_eq!(usb.counts(), (0, 0), "{name}: not touched");
            // The user opens the app.
            open_usb_beside(ask, usb.clone(), name).unwrap_err();
            assert_eq!(stick(&device).expect(name).reader, before);
            assert!(comes_free(&unmountable, name), "{name}");
            open_usb_beside(&unmountable, usb.clone(), name).unwrap_err();
            assert_eq!(usb.counts(), (1, 1), "{name}: looked at");
            usb.unplug(name);
        }
    }

    #[cfg(any(target_os = "android", target_os = "linux"))]
    #[test]
    fn a_stick_that_comes_free_too_late_is_not_opened() {
        let _one = one_at_a_time();
        let usb = Fake::apfs();
        open_usb_beside(&|| listed(&[1]), usb.clone(), "late").unwrap_err();
        assert_eq!(look(&|| listed(&[6]), late()), (None, None));
        let is = stick("usb:late").expect("shown");
        assert_eq!(is.reader, Reader::Unfinished);
        assert_eq!(usb.counts(), (0, 0));
        usb.unplug("late");
    }

    #[cfg(any(target_os = "android", target_os = "linux"))]
    #[test]
    fn a_stick_that_android_or_another_app_has_is_not_touched() {
        let _one = one_at_a_time();
        let open: Ask<'_> = &|| listed(&[2]);
        let cases: [(&str, Fake, Ask<'_>, Reader); 4] = [
            ("open", Fake::exfat(), open, Reader::Android),
            (
                "perhaps",
                Fake {
                    port: None,
                    ..Fake::exfat()
                },
                open,
                Reader::Perhaps,
            ),
            (
                "mounted",
                Fake::exfat(),
                &|| Word::Mounted(true),
                Reader::Perhaps,
            ),
            ("app", Fake::exfat().of(Bound::Program), &free, Reader::App),
        ];
        for (name, usb, ask, reader) in cases {
            let device = format!("usb:{name}");
            let left = Stick::left(&device, reader);
            for _ in 0..2 {
                let e = open_usb_beside(ask, usb.clone(), name).unwrap_err();
                assert_eq!(e.msg, format!("{device}: {}", left.text()));
                look(ask, later());
                assert_eq!(stick(&device).as_ref(), Some(&left));
            }
            assert_eq!(usb.counts(), (0, 0), "{name}");
            assert!(status().contains(left.title()));
            usb.unplug(name);
        }
    }

    /// A check that has seen the stick open must not take it while any volume is still open.
    #[cfg(any(target_os = "android", target_os = "linux"))]
    #[test]
    fn a_check_does_not_take_a_stick_while_a_volume_is_open() {
        let _one = one_at_a_time();
        let name = "still-open";
        let device = format!("usb:{name}");
        plugged_in(name);
        let asks = |next: &Next| matches!(next, Next::Ask(_));
        // The device has to be the only one named, or the open volume is only "perhaps" this stick and there is no button.
        let word = |volumes: &[i32]| Word::Disks {
            list: vec![disk(volumes)],
            attached: Some(vec![name.to_string()]),
            marks: Vec::new(),
        };
        let open = || word(&[2]);
        assert_eq!(next_that(asks, &open), None, "not asked while open");
        let card = || {
            snapshot()
                .sticks
                .into_iter()
                .find(|stick| stick.device == device)
                .map(|stick| stick.card)
        };
        assert!(
            matches!(card(), Some(crate::stick::Card::Button { .. })),
            "the check can start"
        );
        check_stick(&device, false);
        assert_eq!(next_that(asks, &open), None, "seen open, not taken");
        assert!(
            matches!(card(), Some(crate::stick::Card::Eject { .. })),
            "the check is waiting"
        );
        // The open is recorded only once a quiet moment follows it. Until then a quiet
        // reading of an open volume is still refused, and the assertions below would pass.
        let unmounted = || word(&[0]);
        assert!(
            next_that(asks, &unmounted).is_some(),
            "the open is recorded before the take"
        );
        let usb = Fake::exfat();
        let still: [(&str, &[i32]); 3] = [
            ("open", &[2]),
            ("one still open", &[0, 2]),
            ("open to read", &[3]),
        ];
        for (what, volumes) in still {
            let ask = || word(volumes);
            let e = open_usb_beside(&ask, usb.clone(), name).unwrap_err();
            assert_eq!(usb.counts(), (0, 0), "{what}: {e}");
            assert!(
                e.msg.contains("Android is not done with the stick"),
                "{what}: {e}"
            );
            assert!(
                matches!(card(), Some(crate::stick::Card::Eject { .. })),
                "{what}: the check goes on"
            );
        }
        waiting(&[], false);
    }

    /// Stop during a look, stay away longer than the time left, come back while a volume is open.
    #[cfg(any(target_os = "android", target_os = "linux"))]
    #[test]
    fn a_pause_set_during_a_look_still_asks_after_the_volume_unmounts() {
        let _one = one_at_a_time();
        let name = "during-look";
        let device = format!("usb:{name}");
        plugged_in(name);
        let word = |volumes: &[i32]| Word::Disks {
            list: vec![disk(volumes)],
            attached: Some(vec![name.to_string()]),
            marks: Vec::new(),
        };
        let open = || word(&[2]);
        let card = || {
            snapshot()
                .sticks
                .into_iter()
                .find(|stick| stick.device == device)
                .map(|stick| stick.card)
        };
        assert_eq!(
            look_at_plugged(&open, now()),
            (None, None),
            "android has it"
        );
        assert!(
            matches!(card(), Some(crate::stick::Card::Button { .. })),
            "the check can start"
        );
        check_stick(&device, false);
        assert!(
            matches!(card(), Some(crate::stick::Card::Eject { .. })),
            "waiting for the eject"
        );
        let stopped = std::cell::Cell::new(false);
        let stop_during = || {
            assert!(!stopped.get(), "one ask in this look");
            stopped.set(true);
            front(false);
            word(&[2])
        };
        let (again, asked) = look_at_plugged(&stop_during, now());
        assert!(stopped.get(), "the activity stopped during the look");
        assert_eq!(asked, None, "a volume is still open");
        assert!(again.is_some(), "the check goes on");
        assert!(
            matches!(card(), Some(crate::stick::Card::Eject { .. })),
            "the same look did not stop the check"
        );
        pass(LOOK_AT_MOST + Duration::from_secs(1));
        front(true);
        let (_again, asked) = look_at_plugged(&open, now());
        assert_eq!(asked, None, "still open on return");
        assert!(
            matches!(card(), Some(crate::stick::Card::Eject { .. })),
            "coming back did not stop the check"
        );
        let unmounted = || word(&[0]);
        let (_again, asked) = look_at_plugged(&unmounted, now());
        assert_eq!(asked, None, "quiet has not lasted");
        pass(Duration::from_secs(2));
        let (_again, asked) = look_at_plugged(&unmounted, now());
        assert_eq!(asked.as_deref(), Some(name), "the unmount is still asked");
        waiting(&[], false);
    }

    /// Leave during a look, come back while a volume is open, leave during the next look.
    #[cfg(any(target_os = "android", target_os = "linux"))]
    #[test]
    fn a_second_leave_during_a_look_still_asks_after_the_volume_unmounts() {
        let _one = one_at_a_time();
        let name = "second-leave";
        let device = format!("usb:{name}");
        plugged_in(name);
        let word = |volumes: &[i32]| Word::Disks {
            list: vec![disk(volumes)],
            attached: Some(vec![name.to_string()]),
            marks: Vec::new(),
        };
        let open = || word(&[2]);
        let card = || {
            snapshot()
                .sticks
                .into_iter()
                .find(|stick| stick.device == device)
                .map(|stick| stick.card)
        };
        assert_eq!(
            look_at_plugged(&open, now()),
            (None, None),
            "android has it"
        );
        assert!(
            matches!(card(), Some(crate::stick::Card::Button { .. })),
            "the check can start"
        );
        check_stick(&device, false);
        assert!(
            matches!(card(), Some(crate::stick::Card::Eject { .. })),
            "waiting for the eject"
        );
        let stopped = std::cell::Cell::new(false);
        let stop_during = || {
            assert!(!stopped.get(), "one ask in this look");
            stopped.set(true);
            front(false);
            word(&[2])
        };
        let (again, asked) = look_at_plugged(&stop_during, now());
        assert!(stopped.get(), "the activity stopped during the look");
        assert_eq!(asked, None, "a volume is still open");
        assert!(again.is_some(), "the check goes on");
        assert!(
            matches!(card(), Some(crate::stick::Card::Eject { .. })),
            "the same look did not stop the check"
        );
        front(true);
        assert!(
            matches!(card(), Some(crate::stick::Card::Eject { .. })),
            "coming back keeps the eject card"
        );
        let stopped = std::cell::Cell::new(false);
        let stop_again = || {
            assert!(!stopped.get(), "one ask in this look");
            stopped.set(true);
            front(false);
            word(&[2])
        };
        let (again, asked) = look_at_plugged(&stop_again, now());
        assert!(stopped.get(), "the activity stopped during the next look");
        assert_eq!(asked, None, "a volume is still open");
        assert!(again.is_some(), "the check goes on");
        assert!(
            matches!(card(), Some(crate::stick::Card::Eject { .. })),
            "the next look did not stop the check"
        );
        pass(LOOK_AT_MOST + Duration::from_secs(1));
        front(true);
        let (_again, asked) = look_at_plugged(&open, now());
        assert_eq!(asked, None, "still open on the second return");
        assert!(
            matches!(card(), Some(crate::stick::Card::Eject { .. })),
            "the absence was added"
        );
        let unmounted = || word(&[0]);
        let (_again, asked) = look_at_plugged(&unmounted, now());
        assert_eq!(asked, None, "quiet has not lasted");
        pass(Duration::from_secs(2));
        let (_again, asked) = look_at_plugged(&unmounted, now());
        assert_eq!(asked.as_deref(), Some(name), "the unmount is still asked");
        waiting(&[], false);
    }

    /// A look that sees Android waiting sets the pause. The next look sees the volume open and stops.
    #[cfg(any(target_os = "android", target_os = "linux"))]
    #[test]
    fn a_pause_while_android_waits_still_asks_after_the_volume_unmounts() {
        let _one = one_at_a_time();
        let name = "already-paused";
        let device = format!("usb:{name}");
        plugged_in(name);
        let word = |volumes: &[i32]| Word::Disks {
            list: vec![disk(volumes)],
            attached: Some(vec![name.to_string()]),
            marks: Vec::new(),
        };
        let open = || word(&[2]);
        let card = || {
            snapshot()
                .sticks
                .into_iter()
                .find(|stick| stick.device == device)
                .map(|stick| stick.card)
        };
        assert_eq!(
            look_at_plugged(&open, now()),
            (None, None),
            "android has it"
        );
        assert!(
            matches!(card(), Some(crate::stick::Card::Button { .. })),
            "the check can start"
        );
        check_stick(&device, false);
        const CHECKING: i32 = 1;
        let checking = || word(&[CHECKING]);
        let (again, asked) = look_at_plugged(&checking, now());
        assert_eq!(asked, None, "android is checking");
        assert!(again.is_some(), "the check goes on");
        assert!(
            matches!(card(), Some(crate::stick::Card::Eject { checking: true })),
            "the two minutes are held while android checks"
        );
        let stopped = std::cell::Cell::new(false);
        let stop_during = || {
            assert!(!stopped.get(), "one ask in this look");
            stopped.set(true);
            front(false);
            word(&[2])
        };
        let (again, asked) = look_at_plugged(&stop_during, now());
        assert!(stopped.get(), "the activity stopped during the look");
        assert_eq!(asked, None, "a volume is still open");
        assert!(again.is_some(), "the check goes on");
        assert!(
            matches!(card(), Some(crate::stick::Card::Eject { .. })),
            "the same look did not stop the check"
        );
        pass(LOOK_AT_MOST + Duration::from_secs(1));
        front(true);
        let (_again, asked) = look_at_plugged(&open, now());
        assert_eq!(asked, None, "still open on return");
        assert!(
            matches!(card(), Some(crate::stick::Card::Eject { .. })),
            "the absence was added"
        );
        let unmounted = || word(&[0]);
        let (_again, asked) = look_at_plugged(&unmounted, now());
        assert_eq!(asked, None, "quiet has not lasted");
        pass(Duration::from_secs(2));
        let (_again, asked) = look_at_plugged(&unmounted, now());
        assert_eq!(asked.as_deref(), Some(name), "the unmount is still asked");
        waiting(&[], false);
    }

    #[cfg(any(target_os = "android", target_os = "linux"))]
    #[test]
    fn without_androids_list_what_every_android_opens_is_not_called_unreadable() {
        let _one = one_at_a_time();
        for (name, usb, reader) in [
            ("exfat", Fake::exfat(), Reader::Android),
            ("apfs", Fake::apfs(), Reader::Nobody),
        ] {
            open_usb_beside(&free, usb.clone(), name).unwrap_err();
            // The time without a mount counts from the first look on.
            look(&|| Word::Mounted(false), now());
            let looked = look(&|| Word::Mounted(false), later());
            assert_eq!(looked, (Some(LOOK_SLOWLY), None));
            let is = stick(&format!("usb:{name}")).expect(name);
            assert_eq!(is.reader, reader, "{name}");
            usb.unplug(name);
        }
    }

    #[cfg(any(target_os = "android", target_os = "linux"))]
    #[test]
    fn a_stick_has_one_thread_however_often_the_app_is_started() {
        let _one = one_at_a_time();
        let has_it = || listed(&[2]);
        let usb = Fake::exfat();
        for _ in 0..5 {
            open_usb_beside(&has_it, usb.clone(), "often").unwrap_err();
            std::thread::sleep(Duration::from_millis(20));
        }
        // This thread asks for no unplug: it is known at the first look that Android has the disk.
        assert_eq!(usb.asked().waited.len(), 1);
        assert_eq!(usb.counts(), (0, 0));
        // It ends when the stick is ours to look at, and a later one can have its own.
        forget("usb:often");
        let is_followed = || followed().iter().any(|f| f.device == "usb:often");
        assert!(comes_true(|| !is_followed()));
        open_usb_beside(&has_it, usb.clone(), "often").unwrap_err();
        assert!(is_followed());
        usb.unplug("often");
        assert!(comes_true(|| !is_followed()));
    }

    #[cfg(any(target_os = "android", target_os = "linux"))]
    #[test]
    fn java_is_told_to_open_a_stick_that_became_free() {
        let _one = one_at_a_time();
        let usb = Fake::exfat();
        open_usb_beside(&|| listed(&[1]), usb.clone(), "told").unwrap_err();
        // It looks again after LOOK_OFTEN, without any news. Notices may come first.
        let limit = Some(LOOK_OFTEN * 5);
        let news = |limit: Option<Duration>| {
            let is_new = NOTICES_NEWS.wait(Some(Duration::ZERO));
            if !is_new {
                pass(limit.expect("a time to look again"));
            }
            is_new
        };
        let mut all = std::iter::from_fn(|| next_by(now, pass, news, limit, &unmountable));
        let open = all.find(|next| matches!(next, Next::Open(_)));
        assert_eq!(open.expect("told").to_java(), ["open", "told"]);
        usb.unplug("told");
    }

    /// The next word to Java that @is, with sticks looked at by the clock of the test, within a minute of it.
    fn next_that(is: impl Fn(&Next) -> bool, ask: Ask<'_>) -> Option<Next> {
        let limit = Some(Duration::from_secs(60));
        // The news itself is for another test (`assert_wakes_the_notices`).
        let news = |limit: Option<Duration>| {
            pass(limit.expect("a time to look again"));
            false
        };
        std::iter::from_fn(|| next_by(now, pass, news, limit, ask)).find(is)
    }

    /// The user is in the app, with the stick @name plugged in and not allowed.
    fn plugged_in(name: &str) {
        waiting(&[name.to_string()], true);
        front(false);
        front(true);
    }

    fn on_the_screen(device: &str) -> Option<Reader> {
        let sticks = snapshot().sticks;
        let stick = sticks.iter().find(|s| s.device == device);
        stick.map(|stick| stick.reader)
    }

    #[cfg(any(target_os = "android", target_os = "linux"))]
    #[test]
    fn a_stick_that_the_user_allows_does_not_wait_again() {
        let _one = one_at_a_time();
        plugged_in("allowed");
        assert_eq!(on_the_screen("usb:allowed"), Some(Reader::NotKnown));
        let asks = |next: &Next| matches!(next, Next::Ask(_));
        let ask = next_that(asks, &unmountable).expect("asked");
        assert_eq!(ask.to_java(), ["ask", "allowed"]);
        assert_eq!(on_the_screen("usb:allowed"), None);
        let begun = now();
        let usb = Fake::apfs();
        open_usb_beside(&unmountable, usb.clone(), "allowed").unwrap_err();
        assert_eq!(usb.counts(), (1, 1));
        assert!(now() - begun < Duration::from_secs(1));
        assert!(!plugged().is_asked_for(), "it is an allowed one now");
        assert!(plugged().take("allowed").is_none());
        usb.unplug("allowed");
    }

    const PRESSED: &str = "/dev/bus/usb/001/002";
    const BESIDE: &str = "/dev/bus/usb/001/003";

    /// Android's list of two sticks on one bus with these @volumes; @attached are plugged in.
    fn two_sticks(volumes: [&[i32]; 2], attached: &[&str]) -> Word {
        let ports = [("1-1", "disk:8,0"), ("1-2", "disk:8,16")];
        let disks = ports.iter().zip(volumes);
        Word::Disks {
            list: disks
                .map(|((port, id), volumes)| vold::Disk {
                    id: id.to_string(),
                    port: Some(port.to_string()),
                    size: None,
                    volumes: volumes.to_vec(),
                })
                .collect(),
            attached: Some(attached.iter().map(|name| name.to_string()).collect()),
            marks: Vec::new(),
        }
    }

    /// The user is in the app with both and has pressed the button of the first, after it was there for a while: he
    /// is asked once.
    fn button_pressed(ask: Ask<'_>) {
        let asks = |next: &Next| matches!(next, Next::Ask(_));
        waiting(&[PRESSED, BESIDE].map(String::from), true);
        front(false);
        front(true);
        assert_eq!(next_that(asks, ask), None, "not by itself");
        let both = [PRESSED, BESIDE].map(|name| on_the_screen(&format!("usb:{name}")));
        assert_eq!(both, [Some(Reader::OneOfSeveral); 2]);
        ask_for(&format!("usb:{PRESSED}"));
        let next = next_that(asks, ask).expect("asked");
        assert_eq!(next.to_java(), ["ask", PRESSED]);
        assert_eq!(next_that(asks, ask), None, "once");
    }

    #[cfg(any(target_os = "android", target_os = "linux"))]
    #[test]
    fn one_of_several_that_is_allowed_is_opened_only_if_android_does_not_use_it() {
        let _one = one_at_a_time();
        let name = format!("usb:{PRESSED}");
        let attached = [PRESSED, BESIDE];
        let other_open = || two_sticks([&[], &[2]], &attached);
        button_pressed(&other_open);
        let begun = now();
        let usb = Fake::apfs();
        open_usb_beside(&other_open, usb.clone(), PRESSED).unwrap_err();
        assert_eq!(usb.counts(), (1, 1), "taken");
        // The volumes of the other one are not some that this one had, which would be 30 s.
        assert!(now() - begun < Duration::from_secs(3));
        usb.unplug(PRESSED);

        let this_open = || two_sticks([&[2], &[]], &attached);
        button_pressed(&this_open);
        let usb = Fake::exfat();
        open_usb_beside(&this_open, usb.clone(), PRESSED).unwrap_err();
        assert_eq!(usb.counts(), (0, 0));
        let left = stick(&name).expect("on the screen");
        assert_eq!(left, Stick::left(&name, Reader::Android));
        assert_eq!(left.text(), texts::STICK_ANDROIDS);
        usb.unplug(PRESSED);

        // Android checks it: that is waited for, and nothing is taken meanwhile.
        button_pressed(&other_open);
        let usb = Fake::apfs();
        let checked = || two_sticks([&[1], &[2]], &attached);
        open_usb_beside(&checked, usb.clone(), PRESSED).unwrap_err();
        assert_eq!(usb.counts(), (0, 0));
        assert_eq!(on_the_screen(&name), Some(Reader::NotKnown));
        usb.unplug(PRESSED);

        // The other one is pulled out before the answer.
        button_pressed(&other_open);
        let alone = || Word::Disks {
            list: vec![disk(&[])],
            attached: Some(vec![PRESSED.into()]),
            marks: Vec::new(),
        };
        waiting(&[PRESSED.into()], false);
        let asks = |next: &Next| matches!(next, Next::Ask(_));
        assert_eq!(next_that(asks, &alone), None, "no second question");
        let usb = Fake::apfs();
        open_usb_beside(&alone, usb.clone(), PRESSED).unwrap_err();
        assert_eq!(usb.counts(), (1, 1));
        usb.unplug(PRESSED);
        waiting(&[], false);
    }

    #[test]
    fn one_of_several_that_is_refused_keeps_its_card_and_an_unplugged_one_does_not() {
        let _one = one_at_a_time();
        let name = format!("usb:{PRESSED}");
        let asks = |next: &Next| matches!(next, Next::Ask(_));
        let both = || two_sticks([&[], &[2]], &[PRESSED, BESIDE]);
        button_pressed(&both);
        // The two words of Java for that, which can come in either order.
        for list_first in [true, false] {
            let list = || waiting(&[BESIDE.into()], false);
            if list_first {
                list();
            }
            not_opened(PRESSED, false);
            list();
            assert_eq!(next_that(asks, &both), None, "no other question");
            assert_eq!(on_the_screen(&name), Some(Reader::OneOfSeveral));
            assert!(shown().failures.is_empty(), "nothing else is said");
            ask_for(&name);
            assert!(
                next_that(asks, &both).is_some(),
                "asked again by the button"
            );
        }
        // Pulled out while the question is open.
        waiting(&[BESIDE.into()], false);
        assert_eq!(
            next_that(asks, &|| two_sticks([&[], &[2]], &[BESIDE])),
            None
        );
        assert_eq!(on_the_screen(&name), None);
        waiting(&[], false);
    }

    #[cfg(any(target_os = "android", target_os = "linux"))]
    #[test]
    fn an_allowed_stick_that_android_begins_to_use_is_not_taken() {
        let _one = one_at_a_time();
        plugged_in("late");
        let asks = |next: &Next| matches!(next, Next::Ask(_));
        assert!(next_that(asks, &unmountable).is_some());
        let usb = Fake::exfat();
        open_usb_beside(&|| listed(&[2]), usb.clone(), "late").unwrap_err();
        assert_eq!(usb.counts(), (0, 0));
        assert_eq!(on_the_screen("usb:late"), Some(Reader::Android));
        usb.unplug("late");
    }

    #[test]
    fn nobody_is_asked_while_the_app_is_not_on_the_screen() {
        let _one = one_at_a_time();
        let asks = |next: &Next| matches!(next, Next::Ask(_));
        front(false);
        waiting(&["behind".into()], true);
        assert_eq!(next_that(asks, &unmountable), None);
        front(true);
        assert!(next_that(asks, &unmountable).is_some());
        // Allowed, and Android gives no connection to it.
        not_opened("behind", true);
        assert!(plugged().take("behind").is_none());
        shown().failures.clear();
    }

    #[test]
    fn the_user_is_not_asked_about_androids_stick_nor_again_about_a_refused_one() {
        let _one = one_at_a_time();
        let asks = |next: &Next| matches!(next, Next::Ask(_));
        plugged_in("androids");
        assert_eq!(next_that(asks, &|| listed(&[2])), None);
        let reader = on_the_screen("usb:androids");
        assert!(matches!(reader, Some(Reader::Android | Reader::Perhaps)));
        plugged_in("refused");
        assert!(next_that(asks, &unmountable).is_some());
        waiting(&[], false);
        front(false);
        front(true);
        assert_eq!(on_the_screen("usb:refused"), None);
        assert_eq!(next_that(asks, &unmountable), None);
        // The word of the refusal waited behind another stick, and the user has opened the app again since.
        plugged_in("refused");
        not_opened("refused", false);
        assert!(next_that(asks, &unmountable).is_some());
        waiting(&[], false);
        shown().failures.clear();
    }

    #[cfg(any(target_os = "android", target_os = "linux"))]
    #[test]
    fn each_stick_that_comes_free_is_opened_alone_and_once_without_the_user() {
        let _one = one_at_a_time();
        let checked = || listed(&[1]);
        let [first, second, given_up] = ["first", "second", "given-up"];
        let usbs = [first, second, given_up].map(|name| (name, Fake::apfs()));
        let open = |at: usize, ask: Ask<'_>| {
            let (name, usb) = &usbs[at];
            open_usb_beside(ask, usb.clone(), name).unwrap_err()
        };
        open(2, &checked);
        assert_eq!(look(&checked, late()), (None, None));
        open(0, &checked);
        open(1, &checked);
        assert!(comes_free(&unmountable, first));
        assert!(comes_free(&unmountable, second));
        let waits = (Some(LOOK_OFTEN), None);
        assert_eq!(look(&unmountable, now()), waits, "both are");
        let reader = |name| stick(&format!("usb:{name}")).expect(name).reader;
        assert_eq!(reader(given_up), Reader::Unfinished, "and only they");
        // Java opens the first, and Android has begun with it again: that was its one try.
        open(0, &checked);
        assert_eq!(look(&unmountable, now()), waits, "the second");
        assert_eq!(reader(first), Reader::Unfinished);
        assert_eq!(look(&unmountable, later()), (None, None));
        // The user opens the app.
        open(0, &checked);
        assert_eq!(reader(first), Reader::NotKnown);
        assert!(comes_free(&unmountable, first));
        for (name, usb) in &usbs {
            assert_eq!(usb.counts(), (0, 0), "{name}");
            usb.unplug(name);
        }
    }

    #[cfg(any(target_os = "android", target_os = "linux"))]
    #[test]
    fn a_stick_that_java_does_not_open_does_not_wait_for_ever() {
        let _one = one_at_a_time();
        let usb = Fake::apfs();
        open_usb_beside(&|| listed(&[1]), usb.clone(), "no-connection").unwrap_err();
        assert!(comes_free(&unmountable, "no-connection"));
        let end = now() + HANDED_AT_MOST;
        assert_eq!(look_at_sticks(&unmountable, end), (None, None));
        let is = stick("usb:no-connection").expect("shown");
        assert_eq!(is.reader, Reader::Unfinished);
        // The user opens the app, and Android gives a connection now.
        open_usb_beside(&unmountable, usb.clone(), "no-connection").unwrap_err();
        assert_eq!(usb.counts(), (1, 1));
        usb.unplug("no-connection");
    }

    #[cfg(any(target_os = "android", target_os = "linux"))]
    #[test]
    fn a_disk_without_a_driver_is_free_after_two_seconds_whatever_android_says() {
        use bcachefs_kernel::sb::io::BCHFS_MAGIC;
        let _one = one_at_a_time();
        let not_asked = || panic!("Android is not asked");
        // As our app leaves one when it is ended.
        let ours = Fake::new(&[(4096 + 24, &BCHFS_MAGIC)]).of(Bound::Nobody);
        for _ in 0..2 {
            open_usb_beside(&not_asked, ours.clone(), "driverless").unwrap_err();
            assert_eq!(ours.counts().1, 0, "Android is not made to look at it");
            assert_eq!(stick("usb:driverless"), None);
        }
        assert_eq!(ours.counts(), (2, 0));
        // Just plugged in: the kernel may still find it.
        let others = Fake {
            age: None,
            ..Fake::apfs().of(Bound::Nobody)
        };
        let begin = now();
        open_usb_beside(&not_asked, others.clone(), "not-ours").unwrap_err();
        assert!(now() - begin >= Duration::from_secs(2));
        assert_eq!(others.counts(), (1, 1), "taken, given back");
        assert_eq!(others.asked().bound, Bound::Kernel);
        others.unplug("not-ours");
    }

    #[cfg(any(target_os = "android", target_os = "linux"))]
    #[test]
    fn a_stick_just_plugged_in_is_taken_without_the_two_seconds_of_the_first_look() {
        use bcachefs_kernel::sb::io::BCHFS_MAGIC;
        let _one = one_at_a_time();
        let before = Duration::from_millis(1800);
        let ours = Fake {
            age: Some(before),
            ..Fake::new(&[(4096 + 24, &BCHFS_MAGIC)])
        };
        open_usb_beside(&free, ours.clone(), "fresh").unwrap_err();
        assert_eq!(ours.counts(), (1, 0));
        let table = snapshot().timetables[0].clone();
        let taken = table
            .lines
            .iter()
            .find_map(|l| l.strip_suffix(" ms: taken"));
        let after: u64 = taken.expect("a time").parse().expect("a number");
        let after = before + Duration::from_millis(after);
        println!("taken {} ms after the plug-in", after.as_millis());
        let two = Duration::from_secs(2);
        let same = Duration::from_millis(500);
        assert!(after >= before + same && after < before + two, "{table:?}");
    }

    #[cfg(any(target_os = "android", target_os = "linux"))]
    #[test]
    fn a_disk_that_gets_a_driver_before_it_is_taken_is_androids_to_judge() {
        let _one = one_at_a_time();
        for state in [0, 1] {
            let ask = || listed(&[state]);
            let usb = Fake::exfat().of(Bound::Nobody);
            usb.asked().driver_comes = true;
            open_usb_beside(&ask, usb.clone(), "comes").unwrap_err();
            assert_eq!(usb.counts(), (0, 0));
            assert_eq!(usb.asked().bound, Bound::Kernel);
            let is = stick("usb:comes").expect("shown");
            assert_eq!(is, Stick::left("usb:comes", Reader::NotKnown));
            usb.unplug("comes");
        }
    }

    #[cfg(any(target_os = "android", target_os = "linux"))]
    #[test]
    fn the_disks_that_we_have_are_not_missed_in_androids_list() {
        use bcachefs_kernel::sb::io::BCHFS_MAGIC;
        let _one = one_at_a_time();
        let two = || {
            let attached = Some(["we-have", "unmatched"].map(String::from).to_vec());
            let list = vec![disk(&[])];
            Word::Disks {
                list,
                attached,
                marks: Vec::new(),
            }
        };
        let unmatched = Fake {
            port: None,
            ..Fake::apfs()
        };
        open_usb_beside(&two, unmatched.clone(), "unmatched").unwrap_err();
        assert_eq!(unmatched.counts(), (0, 0), "the disk may be the other one");
        let have = Fake::new(&[(4096 + 24, &BCHFS_MAGIC)]);
        open_usb_beside(&free, have.clone(), "we-have").unwrap_err();
        open_usb_beside(&two, unmatched.clone(), "unmatched").unwrap_err();
        assert_eq!(unmatched.counts(), (1, 1));
        unmatched.unplug("unmatched");
        // Unplugged, which is seen at the next question: the name can be another device's then.
        let is_ours = || ours().iter().any(|name| name == "we-have");
        assert!(is_ours());
        asked(&free);
        assert!(!is_ours());
        // Closed.
        open_usb_beside(&free, have.clone(), "we-have").unwrap_err();
        assert!(is_ours());
        let_go(&[open_disk("usb:we-have")], "another");
        assert!(is_ours());
        let_go(&[open_disk("usb:we-have")], "id");
        assert!(!is_ours());
        // Pulled out while it is opened.
        let pulled = Fake::new(&[(4096 + 24, &BCHFS_MAGIC)]);
        pulled.asked().is_pulled = true;
        open_usb_beside(&free, pulled.clone(), "we-have").unwrap_err();
        assert_eq!(pulled.counts(), (1, 0));
        assert!(!is_ours());
    }

    /// Runs itself in a process of its own, as the engine stops for all.
    #[cfg(any(target_os = "android", target_os = "linux"))]
    #[test]
    fn a_stopped_engine_keeps_only_what_is_bcachefs() {
        use bcachefs_kernel::sb::io::BCHFS_MAGIC;
        const CHILD: &str = "ABFS_TEST_STOPPED";
        if std::env::var_os(CHILD).is_some() {
            abfs_android_glue::run(|| panic!("the engine stops")).expect_err("a panic");
            let ours = Fake::new(&[(4096 + 24, &BCHFS_MAGIC)]);
            let part = Fake::with_partitions(&[(0x83, 64, 256)]);
            let cases = [
                ("other", Fake::exfat(), 1),
                ("ours", ours, 0),
                ("part", part, 0),
            ];
            for (name, usb, back) in cases {
                open_usb_beside(&free, usb.clone(), name).unwrap_err();
                assert_eq!(usb.counts(), (1, back), "{name}");
            }
            return;
        }
        let name = "api::tests::a_stopped_engine_keeps_only_what_is_bcachefs";
        let child = std::process::Command::new(std::env::current_exe().expect("this test"))
            .args(["--exact", name, "--nocapture"])
            .env(CHILD, "1")
            .output()
            .expect("a child");
        let said = String::from_utf8_lossy(&child.stderr);
        assert!(child.status.success(), "{said}");
    }

    #[cfg(any(target_os = "android", target_os = "linux"))]
    #[test]
    fn usb_open_errors_have_their_kinds() {
        use abfs_block_source::usb::CodecError;
        use abfs_block_source::usb::descriptors::DescriptorError;
        use abfs_block_source::usb::disk::InitError;
        use bcachefs_kernel::os::block_source::SourceError;

        let opens = [
            (OpenError::Dup(24), Kind::Io),
            (OpenError::Descriptors(5), Kind::Io),
            (
                OpenError::Interface(DescriptorError::Truncated {
                    at: 0,
                    needed: 18,
                    got: 0,
                }),
                Kind::Unsupported,
            ),
            (
                OpenError::AltSetting {
                    interface: 0,
                    alt: 1,
                },
                Kind::Unsupported,
            ),
            (
                OpenError::Disconnect {
                    interface: 0,
                    errno: 25,
                },
                Kind::Refused,
            ),
            (
                OpenError::Claim {
                    interface: 0,
                    errno: 16,
                },
                Kind::Refused,
            ),
        ];
        for (e, kind) in opens {
            assert_eq!(usbfs_kind(&e), kind, "{e}");
        }
        let inits = [
            (
                InitError::Command {
                    command: "INQUIRY",
                    error: SourceError::Gone,
                },
                Kind::Gone,
            ),
            (
                InitError::Command {
                    command: "INQUIRY",
                    error: SourceError::Timeout,
                },
                Kind::Timeout,
            ),
            (
                InitError::Answer {
                    command: "INQUIRY",
                    error: CodecError::Short {
                        what: "INQUIRY data",
                        needed: 36,
                        got: 5,
                    },
                },
                Kind::Unsupported,
            ),
        ];
        for (e, kind) in inits {
            assert_eq!(init_kind(&e), kind, "{e}");
        }
    }

    #[test]
    fn the_report_is_written_whole_or_not_at_all() {
        let dir = std::env::temp_dir().join(format!("abfs-app-{}-report", std::process::id()));
        std::fs::create_dir(&dir).expect("a scratch directory");
        log(Priority::Info, "the line of this test");
        write_report(&dir).expect("written");
        let written = std::fs::read_to_string(dir.join(REPORT)).expect("the report");
        assert!(written.contains("Z I the line of this test\n"), "{written}");
        let files = std::fs::read_dir(&dir).expect("the directory").count();
        assert_eq!(files, 1, "nothing beside it");
        // The next one cannot be written: the old one is gone too.
        std::fs::create_dir(dir.join("report.txt.new")).expect("in the way");
        let e = write_report(&dir).expect_err("no file can be made there");
        assert_eq!(e.kind, Kind::Io, "{e}");
        assert!(!dir.join(REPORT).exists(), "an old report left");
        std::fs::remove_dir_all(&dir).expect("removing the scratch directory");
        let e = write_report(&dir).expect_err("no directory");
        assert_eq!(e.kind, Kind::Io, "{e}");
        assert!(e.msg.starts_with("report.txt: "), "{e}");
    }

    #[test]
    fn a_missing_image_is_not_found() {
        let e = open_image(Path::new("/nonexistent-abfs-dir"), "smoke.img").unwrap_err();
        assert_eq!(e.kind, Kind::NotFound);
        assert!(e.msg.starts_with("image:smoke.img: "), "{e}");
    }
}
