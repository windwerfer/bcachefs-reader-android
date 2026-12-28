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

use crate::error::{AppError, Kind, Result};
use crate::losses::{Lists, Losses, Part, locked};
use crate::news::News;
use crate::notices::{Id, Notice, Notices};
pub use crate::registry::Opened;
use crate::registry::{Holds, Refused, Registry};
use crate::report::{self, Form};
use crate::rescue::{Rescue, Switches, locked as switches_of};
use crate::rows::{Table, doc_table, root_table};
use crate::settings::{self, Asked, Settings};
use crate::state::{Failure, Refusals, Snapshot};
use crate::stick::{Device, Known, Reader, Stick};
use crate::vold::{self, Ask, History, Limits, Verdict};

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
    failure: None,
    sticks: Vec::new(),
    stopped: None,
    settings: Settings::DEFAULT,
    unsaved: false,
    refused: Refusals::NONE,
    rescues: Vec::new(),
    timetables: Vec::new(),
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

/// @result of a step of an open of @device, its outcome remembered for the screen: see [`noted`].
fn remembered<T>(device: &str, result: std::result::Result<T, Refused>) -> Result<T> {
    noted(&mut shown().failure, device, result)
}

/// @result, its failure kept in @slot, or @slot emptied if it is Ok: a step that succeeds clears
/// an earlier open's failure, and the open's last step leaves its own outcome.
fn noted<T>(
    slot: &mut Option<Failure>,
    device: &str,
    result: std::result::Result<T, Refused>,
) -> Result<T> {
    *slot = None;
    result.map_err(|refused| {
        *slot = Some(match refused.disk {
            Some(disk) => Failure::Disk(*disk),
            None => Failure::other(refused.error.unnamed(), device),
        });
        refused.error
    })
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

/// The filesystem on @dev opened read-only and registered, named @device in its root's summary;
/// its root id; logged, as the one sign of an open over adb.
pub fn open_source(dev: NamedSource, device: String) -> Result<String> {
    let _opening = Opening::new(&device);
    remembered(&device, register(dev, &device))
}

/// As [`open_source`], in an open already shown and with its outcome not remembered.
fn register(dev: NamedSource, device: &str) -> std::result::Result<String, Refused> {
    let name = device.to_string();
    let root = on_engine(move |r| r.open(dev, &name))?;
    log(Priority::Info, &format!("{device}: opened, root {root}"));
    Ok(root)
}

/// The USB mass-storage device open on @fd (the caller's, neither kept nor closed: `Usbfs`
/// duplicates it), named by Android's @device: its interface and endpoints found in its
/// descriptors, LUN 0 read as a disk, its filesystem opened and registered; its root id. Not if Android has a use
/// for the disk, which @ask tells, or another app has it: then it is not touched, and if Android is done with it
/// soon and does not want it, [`wait_for_notice_or_stick`] says so. One on which no bcachefs was seen, also as it could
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
    let name = format!("usb:{device}");
    let at = |kind, e: &dyn std::fmt::Display| AppError::new(kind, format!("{name}: {e}"));
    let known = shown().sticks.iter().find(|s| s.device == name).cloned();
    if let Some(stick) = known.filter(|stick| stick.known != Known::NotTouched) {
        return Err(at(Kind::Unsupported, &stick.text()));
    }
    let _opening = Opening::new(&name);
    // What was seen before, if it was left to Android.
    let before = {
        let mut followed = followed();
        let before = followed.iter_mut().find(|f| f.device == name);
        before.and_then(|before| before.history.take())
    };
    let mut history = match before {
        Some(mut before) => {
            if before.is_closed() {
                before.again();
            }
            before
        }
        None => History::new(usb.age()),
    };
    let port = usb.port();
    let left_to = match for_whom(ask, &usb, port.as_deref(), &mut history) {
        Ok(left_to) => left_to,
        Err(Unplugged) => {
            decided(&name, &mut history, "unplugged");
            forget(&name);
            return Err(at(Kind::Gone, &"unplugged"));
        }
    };
    if let Some(reader) = left_to {
        decided(&name, &mut history, not_touched(reader));
        if matches!(reader, Reader::Android | Reader::App) {
            history.close();
        }
        let stick = Stick::left(&name, reader);
        let e = at(Kind::Refused, &stick.text());
        follow(usb, stick, port, history);
        return Err(e);
    }
    forget(&name);
    history.note("nobody else uses it: taken");
    let taken = usb.take(&name);
    let is_untouched = taken.as_ref().is_err_and(|e| !e.is_unbound());
    let opened = taken
        .map_err(|e| Refused::from(at(usbfs_kind(&e), &e)))
        .and_then(|disk| open_taken(disk, &name));
    let refused = match opened {
        Err(refused)
            if refused.holds != Holds::Bcachefs
                && !is_untouched
                && !usb.is_gone_within(Duration::ZERO) =>
        {
            refused
        }
        opened => {
            let what = if opened.is_ok() {
                "opened"
            } else {
                "not opened"
            };
            decided(&name, &mut history, what);
            return remembered(&name, opened);
        }
    };
    // Dropped with the refusal, the disk is claimed no more.
    let (priority, back) = match usb.give_back() {
        Ok(true) => (Priority::Info, "given back to the system".to_string()),
        Ok(false) => (Priority::Warn, "given back, but no driver took it".into()),
        Err(e) => (Priority::Warn, e.to_string()),
    };
    decided(&name, &mut history, &format!("no bcachefs seen: {back}"));
    history.given_back(Limits::GIVEN_BACK);
    let error = refused.error;
    let known = match refused.holds {
        Holds::Other(found) => Known::Found(*found),
        Holds::Nothing => Known::Empty,
        Holds::NotKnown | Holds::Bcachefs => Known::Unread(error.unnamed().to_string()),
    };
    let stick = Stick::looked_at(&name, known);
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
fn not_touched(reader: Reader) -> &'static str {
    match reader {
        Reader::Android => "not touched: Android has it open",
        Reader::Perhaps => "not touched: Android has a USB disk open that may be this one",
        Reader::NotKnown => "not touched: Android is not done with it",
        Reader::Unfinished => {
            "not touched, and not asked about any more: Android is still not done with it"
        }
        Reader::App => "not touched: another app has claimed it",
        Reader::Nobody => "Android does not open it either",
    }
}

/// The stick was unplugged meanwhile.
struct Unplugged;

/// For whom the disk of @usb is to be left as it is; None: for nobody. Waits for what is known soon
/// ([`Verdict::Soon`]), and not for Android's check of a disk.
#[cfg(any(target_os = "android", target_os = "linux"))]
fn for_whom(
    ask: Ask<'_>,
    usb: &impl Device,
    port: Option<&str>,
    history: &mut History,
) -> std::result::Result<Option<Reader>, Unplugged> {
    use abfs_block_source::usb::usbfs::Bound;

    loop {
        // An error is told by the open.
        if let Ok(Bound::Program) = usb.bound() {
            return Ok(Some(Reader::App));
        }
        match history.judge(&ask(), port, Instant::now()) {
            Verdict::Androids { sure: true } => return Ok(Some(Reader::Android)),
            Verdict::Androids { sure: false } => return Ok(Some(Reader::Perhaps)),
            Verdict::Busy => return Ok(Some(Reader::NotKnown)),
            Verdict::Free { .. } => return Ok(None),
            Verdict::Soon => {}
        }
        if usb.is_gone_within(LOOK_SOON) {
            return Err(Unplugged);
        }
    }
}

/// The filesystem on @disk, a USB disk that is ours to read now, opened and registered as @name.
#[cfg(any(target_os = "android", target_os = "linux"))]
fn open_taken(disk: impl Transport + 'static, name: &str) -> std::result::Result<String, Refused> {
    use abfs_block_source::usb::disk::{InitError, UsbDisk};
    use bcachefs_kernel::os::block_source::{Aligned, BlockSource};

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
    register(dev, name).map_err(|refused| {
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
const LOOK_OFTEN: Duration = Duration::from_secs(2);
/// And for one that was looked at and that Android reads, or nobody.
const LOOK_SLOWLY: Duration = Duration::from_secs(5);
/// How long it is asked about a stick that is not touched (owner decision of 2026-12-28).
const LOOK_AT_MOST: Duration = Duration::from_secs(120);

/// A stick that is not ours, with a thread that sees its unplug.
struct Followed {
    device: String,
    port: Option<String>,
    /// None: it is being opened.
    history: Option<History>,
    /// Java was told to open it: nothing more is asked until it does.
    is_handed_over: bool,
}

impl Followed {
    fn is_asked_for(&self) -> bool {
        self.history.as_ref().is_some_and(|h| !h.is_closed()) && !self.is_handed_over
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
        shown.failure = None;
        shown.sticks.retain(|other| other.device != device);
        shown.sticks.push(stick);
    }
    let history = Some(history);
    if let Some(before) = followed.iter_mut().find(|f| f.device == device) {
        before.history = history;
        before.is_handed_over = false;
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
                is_handed_over: false,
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
/// long until it is to be asked again (None: there is none to ask for), and whether one that was left to Android is to be opened.
fn look_at_sticks(ask: Ask<'_>, now: Instant) -> (Option<Duration>, bool) {
    if !followed().iter().any(Followed::is_asked_for) {
        return (None, false);
    }
    let word = ask();
    let (mut again, mut is_to_open) = (None, false);
    let mut followed = followed();
    let mut shown = shown();
    let shown = &mut *shown;
    for one in followed.iter_mut().filter(|f| f.is_asked_for()) {
        let stick = shown.sticks.iter_mut().find(|s| s.device == one.device);
        let (Some(stick), Some(history)) = (stick, &mut one.history) else {
            continue;
        };
        let verdict = history.judge(&word, one.port.as_deref(), now);
        let is_untouched = stick.known == Known::NotTouched;
        let is_late = history.age(now) >= LOOK_AT_MOST;
        if let Verdict::Free { .. } = verdict
            && is_untouched
            && !is_late
        {
            stick.reader = Reader::NotKnown;
            history.note("Android has no use for it: to be opened");
            shown.keep(history.timetable(&one.device));
            one.is_handed_over = true;
            is_to_open = true;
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
            history.note(not_touched(reader));
            history.log(&one.device);
        }
        shown.keep(history.timetable(&one.device));
        if history.is_closed() {
            continue;
        }
        let is_open_question = is_untouched || matches!(verdict, Verdict::Busy | Verdict::Soon);
        let next = if is_open_question && !is_late {
            LOOK_OFTEN
        } else {
            LOOK_SLOWLY
        };
        again = Some(again.map_or(next, |again: Duration| again.min(next)));
    }
    (again, is_to_open)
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
/// if it was @allowed, Android gave no connection to it. Logged, and shown as the last failure. Waits for no
/// engine call.
pub fn not_opened(device: &str, allowed: bool) {
    let name = format!("usb:{device}");
    let e = AppError::new(Kind::Refused, not_opened_text(&name, allowed));
    e.log();
    shown().failure = Some(Failure::other(e.unnamed(), &name));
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

/// The volume @root_id closed and its root removed; logged, as the one sign of it over adb.
pub fn close(root_id: String) -> Result<()> {
    let shown = root_id.clone();
    on_engine(move |r| r.close(&root_id))?;
    log(Priority::Info, &format!("root {shown}: closed"));
    Ok(())
}

/// What is known of the damage of the volume @root_id, up to now; asked after a call, its `state()`
/// says whether the answer can be trusted. For Rust only: no JNI call has it. The screen has it as the
/// disk's state ([`snapshot`]), other apps as words in the [`roots`] and above the [`children`].
pub fn damage(root_id: String) -> Result<Damage> {
    on_engine(move |r| r.damage(&root_id))
}

/// What speaks against the document @id, a file or a folder, without opening it: None if it can be
/// trusted as far as is known without reading its data. A file with a doubt does not [`open`], unless
/// [`set_unverified_too`] lets it; a folder still lists. For Rust only, as [`damage`].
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

/// As [`wait_for_notice_or_stick`], of an Android that tells only what is mounted.
pub fn wait_for_notice(limit: Option<Duration>) -> Option<Notice> {
    wait_for_notice_or_stick(limit, &vold::mounted)
}

/// The next notification that is to be shown, changed or removed: waits until there is one, at most for @limit
/// without news if there is a limit; None: none within it. For one thread, which has each shown before it asks again; two of
/// them come at least [`PACE`](crate::notices::PACE) apart. Meanwhile it asks Android, by @ask, what it does with the
/// sticks that are not ours; once one that was left to it is free, the answer is [`Id::Open`]. Waits for no engine call.
pub fn wait_for_notice_or_stick(limit: Option<Duration>, ask: Ask<'_>) -> Option<Notice> {
    let rest = notices().rest(Instant::now());
    std::thread::sleep(rest);
    let mut quiet = Instant::now();
    loop {
        let (again, is_to_open) = look_at_sticks(ask, Instant::now());
        if is_to_open {
            return Some(Notice {
                id: Id::Open,
                note: None,
            });
        }
        let shown = snapshot();
        let (notice, held) = {
            let (mut notices, now) = (notices(), Instant::now());
            (notices.next(&shown, now), notices.held(now))
        };
        if notice.is_some() {
            return notice;
        }
        // One that is held back, or a stick, is due without any news.
        let due = held.into_iter().chain(again).min();
        let left = limit.map(|limit| limit.saturating_sub(quiet.elapsed()));
        let is_last = left.is_some_and(|left| due.is_none_or(|due| left < due));
        if NOTICES_NEWS.wait(if is_last { left } else { due }) {
            quiet = Instant::now();
        } else if is_last {
            return None;
        }
    }
}

/// Whether the app's own screen is @in_front: a refused file has its warning there, and no notification. Once
/// it is, the notification of the disks is given again, as Android may have refused it before. Waits
/// for no engine call.
pub fn front(in_front: bool) {
    let refused = shown().refused;
    notices().front(in_front, refused);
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
}

/// The appearance of the screens, kept with the settings.
pub fn set_appearance(appearance: ThemePreference) {
    settings::change(|settings| settings.appearance = appearance);
}

/// The option "Open unverified files too" (plan-damage D12), off unless the kept settings have it on. While it is @on,
/// a file that would be refused as `Unverified` opens under its own name, unless not all of the way to it
/// could be checked ([`Doubt::unchecked`]); one that is `Damaged` or `Unread` never does. [`doubt`],
/// the counts and [`losses`] are the same with it. An [`open`] goes by what it is when the open begins on
/// the engine thread, and its handle stays with that until its release, also if its file becomes doubtful only
/// after the option was switched off. Waits for no engine call; any thread may call it. For Rust only, as
/// [`damage`]; its text is
/// [`ABOUT_UNVERIFIED_TOO`](abfs_ui::texts::ABOUT_UNVERIFIED_TOO).
pub fn set_unverified_too(on: bool) {
    if settings::change(|settings| settings.unverified_too = on) {
        NOTICES_NEWS.tell();
        let is = if on { "on" } else { "off" };
        log(
            Priority::Info,
            &format!("the option to open unverified files too: {is}"),
        );
    }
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
/// and [`release`], and its size. One that cannot be trusted ([`doubt`]) is refused as `Damaged`,
/// `Unverified` or `Unread`: no handle, no byte. [`set_unverified_too`] changes that for `Unverified`. If there
/// is a warning about it on the app's screen, the error's message, which the other app may show, names the app.
/// One of the rescue place ([`set_rescue`]) is given out as its name there says.
pub fn open(id: String, mode: &str) -> Result<Opened> {
    check_mode(mode)?;
    let opened = on_engine(move |r| r.open_document(&id, settings::now().0.unverified_too));
    opened.map_err(|e| {
        if refused(&e) {
            e.and(texts::APP_TELLS_MORE)
        } else {
            e
        }
    })
}

/// The refusal @e of a read. A handle stays with the option it was opened with: the file must be opened
/// again, and if the option is @on by now, that is all it takes.
fn of_open_file(e: AppError, on: bool) -> AppError {
    if !e.liftable {
        return e;
    }
    e.and(texts::OPEN_AGAIN).with_liftable(!on)
}

/// Up to @len bytes from @offset of the document open as @handle; fewer only at its end. `Gone`
/// once the volume it was opened on has closed, also after the same filesystem opens again.
pub fn read(handle: u64, offset: u64, len: usize) -> Result<Vec<u8>> {
    let read = on_engine(move |r| r.read(handle, offset, len));
    read.map_err(|e| {
        let e = of_open_file(e, settings::now().0.unverified_too);
        refused(&e);
        e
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
    use std::sync::atomic::{AtomicUsize, Ordering};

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

    #[test]
    fn the_option_is_off_until_it_is_set_and_shown_as_it_is() {
        assert!(
            !snapshot().settings.unverified_too,
            "off when the process starts"
        );
        for on in [true, true, false] {
            std::thread::spawn(move || set_unverified_too(on))
                .join()
                .expect("set by another thread");
            assert_eq!(snapshot().settings.unverified_too, on);
            assert!(snapshot().unsaved, "no directory was given");
        }
    }

    #[test]
    fn a_file_open_from_before_the_option_is_to_be_opened_again() {
        let refused = AppError::new(Kind::Unverified, "why").with_liftable(true);
        let mut counted = Refusals::default();
        for (on, warns) in [(false, true), (true, false)] {
            let e = of_open_file(refused.clone(), on);
            assert_eq!(e.msg, format!("why. {}", texts::OPEN_AGAIN));
            assert_eq!(counted.count(&e), warns, "on: {on}");
        }
        assert_eq!((counted.unverified, counted.unchecked), (1, 0));
        // Opening it again would not help.
        let other = AppError::new(Kind::Unverified, "why");
        assert_eq!(of_open_file(other.clone(), true), other);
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

    #[test]
    fn another_list_of_disks_wakes_the_notices() {
        let disk = Disk {
            root_id: "id".into(),
            title: "Stick".into(),
            device: "usb:1".into(),
            size: 4096,
            access: Access::Open,
            state: DiskState::NoDamageRecorded,
            not_removed_safely: false,
            listed: None,
        };
        // In the snapshot, but no longer in the registry: as after a close.
        assert_wakes_the_notices(|| {
            shown().disks = vec![disk.clone()];
            on_engine(|_| Ok::<_, AppError>(())).expect("the engine");
            assert_eq!(shown().disks, []);
        });
    }

    #[test]
    fn a_refusal_wakes_the_notices() {
        let e = AppError::new(Kind::Unverified, "why").with_liftable(true);
        assert_wakes_the_notices(|| assert!(refused(&e)));
    }

    #[test]
    fn a_failure_is_kept_until_a_success() {
        let mut slot = None;
        let first = Refused::from(AppError::new(Kind::Io, "usb:1: first"));
        let e = noted::<()>(&mut slot, "usb:1", Err(first)).unwrap_err();
        assert_eq!(e.kind, Kind::Io);
        assert_eq!(slot, Some(Failure::other("first", "usb:1")));
        assert_eq!(noted(&mut slot, "usb:1", Ok(3)).unwrap(), 3);
        assert_eq!(slot, None);
    }

    #[test]
    fn a_device_that_was_not_opened_is_told_with_the_reason() {
        for (allowed, why) in [
            (false, "access to the device was not allowed"),
            (true, "Android gave no connection to the device"),
        ] {
            let mut slot = None;
            let device = "usb:/dev/bus/usb/001/002";
            let e = AppError::new(Kind::Refused, not_opened_text(device, allowed));
            noted::<()>(&mut slot, device, Err(e.into())).unwrap_err();
            assert_eq!(slot, Some(Failure::other(why, device)));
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

    /// One USB disk, where the [`Fake`] is, with volumes in the states @volumes.
    fn listed(volumes: &[i32]) -> vold::Word {
        vold::Word::Disks(vec![vold::Disk {
            id: "disk:8,0".into(),
            port: Some("1-1".into()),
            volumes: volumes.to_vec(),
        }])
    }

    /// Android has looked at the disk and has no use for it.
    fn free() -> vold::Word {
        listed(&[])
    }

    /// The tests with sticks, one at a time: a look at them is one at all.
    fn one_at_a_time() -> MutexGuard<'static, ()> {
        static ONE: Mutex<()> = Mutex::new(());
        ONE.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn later() -> Instant {
        Instant::now() + LOOK_AT_MOST / 2
    }

    /// Two looks, as a disk that is new in the list, or whose volumes went, is given a moment.
    fn look(ask: Ask<'_>, at: Instant) -> (Option<Duration>, bool) {
        let first = look_at_sticks(ask, at);
        if first.1 {
            return first;
        }
        look_at_sticks(ask, at + Duration::from_secs(1))
    }

    /// By the clock, as the open that follows goes by it too.
    fn comes_free(ask: Ask<'_>) -> bool {
        comes_true(|| look_at_sticks(ask, Instant::now()).1)
    }

    fn late() -> Instant {
        Instant::now() + LOOK_AT_MOST
    }

    #[cfg(any(target_os = "android", target_os = "linux"))]
    fn watch(device: &impl std::os::fd::AsFd) -> abfs_block_source::usb::usbfs::Watch {
        abfs_block_source::usb::usbfs::Watch::new(device.as_fd()).expect("a watch")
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
    #[derive(Default)]
    struct Asked {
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
        bound: abfs_block_source::usb::usbfs::Bound,
        /// With which [`Device::take`] fails.
        refuses: Option<fn() -> abfs_block_source::usb::usbfs::OpenError>,
        asked: Arc<Mutex<Asked>>,
        /// Counts the disks that are claimed.
        claims: Arc<AtomicUsize>,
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
                bound: abfs_block_source::usb::usbfs::Bound::Kernel,
                refuses: None,
                asked: Arc::default(),
                claims: Arc::default(),
            }
        }

        fn exfat() -> Fake {
            Fake::new(&[(3, b"EXFAT   "), (510, &[0x55, 0xaa])])
        }

        fn apfs() -> Fake {
            Fake::new(&[(32, b"NXSB"), (36, &4096u32.to_le_bytes())])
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

        fn age(&self) -> Option<Duration> {
            self.age
        }

        fn bound(
            &self,
        ) -> std::result::Result<
            abfs_block_source::usb::usbfs::Bound,
            abfs_block_source::usb::usbfs::OpenError,
        > {
            Ok(self.bound)
        }

        fn port(&self) -> Option<String> {
            self.port.map(String::from)
        }

        fn is_gone_within(&self, limit: Duration) -> bool {
            self.asked().waited.insert(std::thread::current().id());
            std::thread::sleep(limit.min(Duration::from_millis(2)));
            self.asked().is_unplugged
        }

        fn take(
            &self,
            _: &str,
        ) -> std::result::Result<Claimed, abfs_block_source::usb::usbfs::OpenError> {
            self.asked().takes += 1;
            if let Some(refuses) = self.refuses {
                return Err(refuses());
            }
            let sim = abfs_usb_sim::UsbSim::new(self.image.clone(), 512).expect("a stick");
            for (when, fault) in &self.faults {
                sim.handle().schedule(*when, fault.clone());
            }
            self.claims.fetch_add(1, Ordering::SeqCst);
            Ok(Claimed(sim, Arc::clone(&self.claims)))
        }

        fn give_back(&self) -> std::result::Result<bool, abfs_block_source::usb::usbfs::OpenError> {
            assert_eq!(self.claims.load(Ordering::SeqCst), 0, "still claimed");
            self.asked().given_back += 1;
            Ok(true)
        }
    }

    /// The simulated stick while we have it.
    #[cfg(any(target_os = "android", target_os = "linux"))]
    struct Claimed(abfs_usb_sim::UsbSim, Arc<AtomicUsize>);

    #[cfg(any(target_os = "android", target_os = "linux"))]
    impl Drop for Claimed {
        fn drop(&mut self) {
            self.1.fetch_sub(1, Ordering::SeqCst);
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
        use abfs_block_source::usb::usbfs::OpenError;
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
        use abfs_block_source::usb::usbfs::OpenError;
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
            assert_eq!(looked, (Some(again), false), "{volumes:?}");
            assert_eq!(reader(), reads, "{volumes:?}");
        }
        usb.unplug("later");
        assert_eq!(usb.counts(), (1, 1));
        assert!(comes_true(|| look(&free, later()) == (None, false)));
    }

    #[cfg(any(target_os = "android", target_os = "linux"))]
    #[test]
    fn a_stick_waits_for_android_and_is_opened_once_that_found_nothing() {
        let _one = one_at_a_time();
        let (absent, unmounted) = (
            || vold::Word::Disks(Vec::new()),
            || vold::Word::Mounted(false),
        );
        let checking = || listed(&[1]);
        let cases: [(&str, Ask<'_>, Ask<'_>); 4] = [
            ("checking", &checking, &free),
            ("unmountable", &checking, &|| listed(&[6])),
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
            let looked = look(at_first, Instant::now());
            assert_eq!(looked, (Some(LOOK_OFTEN), false), "{name}");
            if name == "mounts" {
                assert_eq!(look(at_last, later()), (None, true), "{name}");
            } else {
                assert!(comes_free(at_last), "{name}");
            }
            assert_eq!(look(at_last, later()), (None, false), "{name}: once");
            assert_eq!(usb.counts(), (0, 0), "{name}: not touched");
            // Java opens it.
            open_usb_beside(&free, usb.clone(), name).unwrap_err();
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
            let mut disks = Vec::new();
            for volumes in [&[2][..], &[]] {
                let vold::Word::Disks(one) = listed(volumes) else {
                    unreachable!();
                };
                disks.extend(one.into_iter().map(|disk| vold::Disk {
                    port: port.clone(),
                    ..disk
                }));
            }
            vold::Word::Disks(disks)
        };
        let checked = || listed(&[1]);
        let absent = || vold::Word::Disks(Vec::new());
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
            assert_eq!(looked, (Some(LOOK_OFTEN), false), "{name}");
            assert_eq!(stick(&device).expect(name).reader, before);
            assert_eq!(look(ask, late()), (None, false), "{name}");
            assert_eq!(stick(&device).expect(name).reader, after);
            // Free too late: it is not opened by itself.
            assert_eq!(look(&free, late()), (None, false), "{name}");
            assert_eq!(usb.counts(), (0, 0), "{name}: not touched");
            // The user opens the app.
            open_usb_beside(ask, usb.clone(), name).unwrap_err();
            assert_eq!(stick(&device).expect(name).reader, before);
            assert!(comes_free(&free), "{name}");
            open_usb_beside(&free, usb.clone(), name).unwrap_err();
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
        assert_eq!(look(&|| listed(&[6]), late()), (None, false));
        let is = stick("usb:late").expect("shown");
        assert_eq!(is.reader, Reader::Unfinished);
        assert_eq!(usb.counts(), (0, 0));
        usb.unplug("late");
    }

    #[cfg(any(target_os = "android", target_os = "linux"))]
    #[test]
    fn a_stick_that_android_or_another_app_has_is_not_touched() {
        use abfs_block_source::usb::usbfs::Bound;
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
                &|| vold::Word::Mounted(true),
                Reader::Perhaps,
            ),
            (
                "app",
                Fake {
                    bound: Bound::Program,
                    ..Fake::exfat()
                },
                &free,
                Reader::App,
            ),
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

    #[cfg(any(target_os = "android", target_os = "linux"))]
    #[test]
    fn without_androids_list_what_every_android_opens_is_not_called_unreadable() {
        let _one = one_at_a_time();
        for (name, usb, reader) in [
            ("exfat", Fake::exfat(), Reader::Android),
            ("apfs", Fake::apfs(), Reader::Nobody),
        ] {
            open_usb_beside(&free, usb.clone(), name).unwrap_err();
            let looked = look(&|| vold::Word::Mounted(false), later());
            assert_eq!(looked, (Some(LOOK_SLOWLY), false));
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
        // It looks again after LOOK_OFTEN, without any news. Other notices may come first.
        let limit = Some(LOOK_OFTEN * 5);
        let mut notices = std::iter::from_fn(|| wait_for_notice_or_stick(limit, &free));
        let open = notices.find(|notice| notice.id == Id::Open);
        assert_eq!(open.expect("told").to_java(), ["open"]);
        usb.unplug("told");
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
            for (name, usb, back) in [("other", Fake::exfat(), 1), ("ours", ours, 0)] {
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
        use abfs_block_source::usb::usbfs::OpenError;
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
