// SPDX-License-Identifier: GPL-2.0-only
//! Whether Android has a use for a USB disk, so that none is taken from it while it checks or writes. vold,
//! Android's part for disks, makes a volume of each partition that it takes, and says of each what it does with it.
//! How that is asked: [`crate::jni`] (`storage`); if it cannot be, the app's own table of mounts must do. Where this
//! is written down in Android's source: choices.md, 2026-12-28.

use std::time::{Duration, Instant};

use abfs_android_glue::{Priority, log};

use crate::stick::Clock;

/// `VolumeInfo.STATE_*`, the same in Android 10 to 16.
const UNMOUNTED: i32 = 0;
const CHECKING: i32 = 1;
const MOUNTED: i32 = 2;
const MOUNTED_READ_ONLY: i32 = 3;
const FORMATTING: i32 = 4;
const EJECTING: i32 = 5;
const UNMOUNTABLE: i32 = 6;
const REMOVED: i32 = 7;
const BAD_REMOVAL: i32 = 8;

/// `DiskInfo.size` when the slot has no medium. Seen on the owner's tablet (choices.md, 2026-12-31). A volume
/// state of -1 is a different number and means Android has the disk.
const NO_MEDIUM: i64 = -1;

/// A USB disk as Android lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Disk {
    /// vold's name for it, with its device numbers.
    pub id: String,
    /// Where it is plugged in, as [`Watch::port`](abfs_block_source::usb::usbfs::Watch::port) says it; None: not known.
    pub port: Option<String>,
    /// `DiskInfo.size`, in bytes; None: the list did not say. [`NO_MEDIUM`]: nothing in the slot.
    pub size: Option<i64>,
    /// The states of its volumes.
    pub volumes: Vec<i32>,
}

/// A USB device as `UsbManager` lists it, before any permission: its name, vendor and product.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsbName {
    pub name: String,
    pub vendor: u16,
    pub product: u16,
}

/// What Android says of all USB disks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Word {
    /// Those in its list, and the names of the USB devices with a disk that are plugged in; None: not known.
    /// @marks: vendor and product of those devices, when the list gave them.
    Disks {
        list: Vec<Disk>,
        attached: Option<Vec<String>>,
        marks: Vec<UsbName>,
    },
    /// Only whether it has one mounted, whichever it is.
    Mounted(bool),
    /// Neither can be read.
    Nothing,
}

/// Asks Android.
pub type Ask<'a> = &'a dyn Fn() -> Word;

/// What may be done with a disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Verdict {
    /// Android has it open; not @sure: it has a USB disk open that may be this one.
    Androids { sure: bool },
    /// Android is not done with it. There is no limit to that.
    Busy,
    /// Not known yet, but soon.
    Soon,
    /// Android has no use for it; not @sure: we only did not see one.
    Free { sure: bool },
}

/// How long what is not seen may still come (owner decision of 2026-12-28, "a stick is opened only when Android has
/// looked and found nothing").
#[derive(Debug, Clone, Copy)]
pub(crate) struct Limits {
    /// From the plug-in on, until a disk without a volume is one in which Android found nothing: no app can see that it has
    /// read the partitions. The kernel waits one second before it looks at a new disk (usb-storage's `delay_use`); on the
    /// owner's tablet the volumes were there after 1.22 s.
    pub found: Duration,
    /// If the list cannot be read, from the first time in a row on, until no mount seen means that there is none. On the owner's tablet a stick with NTFS was mounted
    /// 12.7 s after the plug-in.
    pub silent: Duration,
}

impl Limits {
    /// For a disk that we were just started for.
    pub const NEW: Limits = Limits {
        found: Duration::from_secs(2),
        silent: Duration::from_secs(15),
    };
    /// For one just given back, which Android finds anew, as at a plug-in. Its old entry may still be there for a
    /// moment; and nobody waits for the answer.
    pub const GIVEN_BACK: Limits = Limits {
        found: Duration::from_secs(5),
        silent: Duration::from_secs(15),
    };
}

/// How long Android must have said the same of a disk until it is free. The first time that we ask, a disk without a
/// volume may be one that the user has formatted just now.
const FIRST: Duration = Duration::from_secs(2);
/// For one plugged in at most so long before we were started for it [`LATER`] is enough: nobody can have it formatted by then.
const FRESH: Duration = Duration::from_secs(10);
/// Later, as when we saw it come into the list, or it may have come just now: the program that reads the partitions took 0.03 s on the owner's tablet.
const LATER: Duration = Duration::from_millis(500);
/// When its volumes went, as they do while it is formatted.
const VOLUMES_GONE: Duration = Duration::from_secs(30);

/// What was seen of one disk, when or in which partition, for the log and the report: nothing that names it but the number that Android gave it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Timetable {
    pub device: String,
    pub lines: Vec<String>,
}

impl Timetable {
    pub(crate) fn text(&self) -> Vec<String> {
        let lines = self.lines.iter().map(|line| format!("- {line}"));
        std::iter::once(self.device.clone()).chain(lines).collect()
    }
}

/// What was seen of one disk since we were started for it, and what that means.
#[derive(Debug)]
pub(crate) struct History {
    clock: Clock,
    began: Instant,
    /// Since when Android can have found it, as far as is known: the plug-in, or that we gave it back.
    there: Instant,
    /// Since when we look.
    from: Instant,
    limits: Limits,
    /// What Android's list says of it, and since when; None: it was not in it.
    listed: Option<(String, Instant)>,
    /// How long it must say that until the disk is free.
    needs: Duration,
    /// The ports of the disks that had volumes; None: one whose port is not known.
    had_volumes: Vec<Option<String>>,
    /// Android was seen to have a use for it, since it was plugged in or given back.
    was_in_use: bool,
    /// Since when the list cannot be read and no mount is seen.
    silent: Option<Instant>,
    is_closed: bool,
    /// When Java was told to open it, which it has not done yet.
    handed: Option<Instant>,
    /// It is opened, or was, without the user having asked for it: that is done once.
    is_own_try: bool,
    /// What was seen last.
    last: String,
    lines: Vec<String>,
    /// Every slot of it that the list has is empty, and nothing that may be it is missing from the list.
    no_medium: bool,
    /// The user asked to check this stick: it is taken only by the eject rule, and only until then.
    check_until: Option<Instant>,
    /// A volume was seen open, or being ejected, during that check.
    saw_open: bool,
}

impl History {
    /// The most lines: a disk may come and go for hours.
    const LINES_MAX: usize = 24;

    /// Of a disk plugged in @age ago, if that is known, by @clock.
    pub fn new(age: Option<Duration>, clock: Clock) -> History {
        let now = clock();
        let there = age.and_then(|age| now.checked_sub(age));
        let since = match there {
            Some(_) => format!(
                "times are since the app was asked to open it; it was plugged in {} ms before, or earlier",
                age.unwrap_or_default().as_millis()
            ),
            None => {
                "times are since the app was asked to open it; when it was plugged in is not known"
                    .into()
            }
        };
        History {
            clock,
            began: now,
            there: there.unwrap_or(now),
            from: now,
            limits: Limits::NEW,
            listed: None,
            needs: match age {
                Some(age) if age <= FRESH => LATER,
                _ => FIRST,
            },
            had_volumes: Vec::new(),
            was_in_use: false,
            silent: None,
            is_closed: false,
            handed: None,
            is_own_try: false,
            last: String::new(),
            lines: vec![since],
            no_medium: false,
            check_until: None,
            saw_open: false,
        }
    }

    /// Whether the last [`History::judge`] saw an empty reader: every slot in the list has no medium, and the list
    /// is complete. Not in the list is not empty.
    pub(crate) fn no_medium(&self) -> bool {
        self.no_medium
    }

    /// All waits begin anew, for a disk that may be the same one: that Android had a use for it, and in which places
    /// there were volumes, still counts, as it may be being formatted.
    pub fn begin_anew(&mut self) {
        *self = History {
            had_volumes: std::mem::take(&mut self.had_volumes),
            was_in_use: self.was_in_use,
            ..History::new(None, self.clock)
        };
    }

    pub fn now(&self) -> Instant {
        (self.clock)()
    }

    /// From now on it is Android's to find again.
    pub fn given_back(&mut self) {
        let now = self.now();
        (self.there, self.from) = (now, now);
        self.limits = Limits::GIVEN_BACK;
        (self.listed, self.needs, self.silent) = (None, LATER, None);
        (self.had_volumes, self.was_in_use) = (Vec::new(), false);
        self.no_medium = false;
    }

    /// It is asked to be opened, which was not done before: by Java, which was told to, or by the user.
    pub fn again(&mut self) {
        self.is_own_try = self.handed.take().is_some();
        if self.is_closed && !self.is_own_try {
            self.from = self.now();
            (self.listed, self.needs, self.silent) = (None, FIRST, None);
            self.note("asked to open it again");
        }
        self.is_closed = false;
    }

    /// The user has allowed it. What was seen while he was asked still counts.
    pub fn allowed(&mut self) {
        self.from = self.now();
        self.note("allowed by the user");
    }

    /// Java is told to open it at the time @now.
    pub fn hand_over(&mut self, now: Instant) {
        self.handed = Some(now);
        self.note("Android has no use for it: to be opened");
    }

    pub fn handed(&self) -> Option<Instant> {
        self.handed
    }

    /// Whether it is opened only if the user asks for it.
    pub fn is_users(&self) -> bool {
        self.is_own_try
    }

    /// It is decided: not asked about any more.
    pub fn close(&mut self) {
        (self.is_closed, self.handed) = (true, None);
    }

    pub fn is_closed(&self) -> bool {
        self.is_closed
    }

    /// The user asked to check the stick. The wait for the eject ends at @until.
    pub(crate) fn begin_check(&mut self, until: Instant) {
        self.check_until = Some(until);
        self.saw_open = false;
        self.is_closed = false;
    }

    pub(crate) fn end_check(&mut self) {
        (self.check_until, self.saw_open) = (None, false);
    }

    pub(crate) fn is_check(&self) -> bool {
        self.check_until.is_some()
    }

    pub(crate) fn check_until(&self) -> Option<Instant> {
        self.check_until
    }

    /// @away is not part of the two minutes. The card and this deadline stay one instant.
    pub(crate) fn defer_check(&mut self, away: Duration) {
        if let Some(until) = self.check_until {
            self.check_until = Some(until.checked_add(away).unwrap_or(until));
        }
    }

    pub(crate) fn saw_open(&self) -> bool {
        self.saw_open
    }

    pub(crate) fn see_open(&mut self) {
        self.saw_open = true;
    }

    pub(crate) fn clock(&self) -> Clock {
        self.clock
    }

    /// Whether it is plugged in, or given back, long enough for the kernel and Android to have found it.
    pub fn is_settled(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.there) >= self.limits.found
    }

    /// How long we have been looking at the time @now.
    pub fn age(&self, now: Instant) -> Duration {
        now.saturating_duration_since(self.from)
    }

    /// @what, which happens now.
    pub fn note(&mut self, what: &str) {
        if self.lines.len() == Self::LINES_MAX {
            // The first ones and the last ones tell the most.
            self.lines.remove(Self::LINES_MAX / 2);
        }
        let ms = self.now().saturating_duration_since(self.began).as_millis();
        self.lines.push(format!("{ms} ms: {what}"));
    }

    /// All of it in one line of the log, for the disk @device.
    pub fn log(&self, device: &str) {
        log(
            Priority::Info,
            &format!("{device}: {}", self.lines.join("; ")),
        );
    }

    pub fn timetable(&self, device: &str) -> Timetable {
        Timetable {
            device: device.into(),
            lines: self.lines.clone(),
        }
    }

    fn saw(&mut self, what: String) {
        if what != self.last {
            self.note(&what);
            self.last = what;
        }
    }

    /// What Android's @word means for this disk, which is plugged in at @port, at the time @now.
    pub fn judge(&mut self, word: &Word, port: Option<&str>, now: Instant) -> Verdict {
        self.no_medium = false;
        let (list, attached) = match word {
            Word::Disks { list, attached, .. } => (list, attached),
            Word::Mounted(has_one) => return self.judge_by_mounts(*has_one, now),
            Word::Nothing => {
                self.silent = None;
                self.saw("Android's list of disks cannot be read, nor its mounts".into());
                return Verdict::Busy;
            }
        };
        self.silent = None;
        let is_settled = self.is_settled(now);
        // Those that may be this one: a card reader has several. If the place of one is not known, it may be.
        let is_other =
            |disk: &Disk| port.is_some() && disk.port.is_some() && disk.port.as_deref() != port;
        let mine: Vec<&Disk> = list.iter().filter(|disk| !is_other(disk)).collect();
        if mine.is_empty() {
            (self.listed, self.needs) = (None, LATER);
            self.saw("Android's list does not have it".into());
            // Not looked at yet, as a hard disk that starts slowly, which is not the same as nothing found.
            return if is_settled {
                Verdict::Busy
            } else {
                Verdict::Soon
            };
        }
        let sure = port.is_some() && mine.iter().all(|disk| disk.port.is_some());
        // If that is so, this one may be among those that are not in the list yet.
        let missing = match attached {
            _ if sure => None,
            Some(attached) if places(list) >= attached.len() => None,
            Some(_) => Some("not all that are plugged in are in it"),
            None => Some("how many are plugged in is not known"),
        };
        let volumes: Vec<i32> = mine.iter().flat_map(|disk| disk.volumes.clone()).collect();
        self.no_medium =
            missing.is_none() && !mine.is_empty() && mine.iter().all(|disk| is_empty_slot(disk));
        let says = in_words(&mine, &volumes, sure, missing);
        let since = match self.listed.take() {
            Some((before, since)) if before == says => since,
            before => {
                if before.is_some() {
                    self.needs = LATER;
                }
                now
            }
        };
        self.listed = Some((says.clone(), since));
        self.saw(says);
        for disk in mine.iter().filter(|disk| !disk.volumes.is_empty()) {
            if !self.had_volumes.contains(&disk.port) {
                self.had_volumes.push(disk.port.clone());
            }
        }
        // Not if only another stick had some, from which this one was not told apart then.
        let had_some = |disk: &&Disk| {
            let mut ports = self.had_volumes.iter();
            ports.any(|port| port.is_none() || disk.port.is_none() || *port == disk.port)
        };
        let is_formatted = volumes.is_empty() && mine.iter().any(had_some);
        let needs = if is_formatted {
            VOLUMES_GONE
        } else {
            self.needs
        };
        let is_same = now.saturating_duration_since(since) >= needs;
        let is_pending =
            |state: &i32| matches!(*state, UNMOUNTED | CHECKING | REMOVED | BAD_REMOVAL);
        // Any other state, one of a later Android too, is one of use.
        let is_used = |state: &i32| *state != UNMOUNTABLE && !is_pending(state);
        self.was_in_use |= volumes.iter().any(|state| *state != UNMOUNTABLE);
        if volumes.iter().any(is_used) {
            Verdict::Androids { sure }
        } else if volumes.iter().any(is_pending) || missing.is_some() {
            Verdict::Busy
        } else if is_settled && is_same {
            Verdict::Free { sure: true }
        } else if is_formatted {
            Verdict::Busy
        } else {
            Verdict::Soon
        }
    }

    /// As [`History::judge`], without Android's list: whether it @has_one mounted.
    fn judge_by_mounts(&mut self, has_one: bool, now: Instant) -> Verdict {
        let what = if has_one { "a" } else { "no" };
        self.saw(format!(
            "Android's list of disks cannot be read; {what} USB disk is among the mounts"
        ));
        if has_one {
            self.silent = None;
            return Verdict::Androids { sure: false };
        }
        let since = *self.silent.get_or_insert(now);
        // A check has no mount. One that was seen may still run.
        if !self.was_in_use && now.saturating_duration_since(since) >= self.limits.silent {
            Verdict::Free { sure: false }
        } else {
            Verdict::Busy
        }
    }
}

/// What Android is doing with the disk at @port, for a check the user asked for. Not a [`Verdict`]: a check waits
/// through states that a free stick would already have left behind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Moment {
    /// A volume is mounted, or in a state this version does not know, which is treated as in use.
    Open,
    /// Being checked, formatted or ejected. Never a time to take it.
    Wait { checking: bool, ejecting: bool },
    /// Every volume is unmounted or cannot be opened. @cannot_open: each one cannot be opened.
    /// @sign is the same for as long as the list says the same.
    Quiet { cannot_open: bool, sign: String },
    /// The disk is gone from the list, its volumes are, or one was removed: Android starts anew.
    Restart,
    /// The list cannot be read, so an eject cannot be seen.
    Unsure,
}

/// As [`History::judge`] chooses the disks, what they say for a check.
pub(crate) fn moment(word: &Word, port: Option<&str>) -> Moment {
    let Word::Disks { list, .. } = word else {
        return Moment::Unsure;
    };
    let is_other =
        |disk: &Disk| port.is_some() && disk.port.is_some() && disk.port.as_deref() != port;
    let mine: Vec<&Disk> = list.iter().filter(|disk| !is_other(disk)).collect();
    if mine.is_empty() {
        return Moment::Restart;
    }
    let volumes: Vec<i32> = mine
        .iter()
        .flat_map(|disk| disk.volumes.iter().copied())
        .collect();
    if volumes.is_empty()
        || volumes
            .iter()
            .any(|state| matches!(*state, REMOVED | BAD_REMOVAL))
    {
        return Moment::Restart;
    }
    let checking = volumes.contains(&CHECKING);
    let ejecting = volumes.contains(&EJECTING);
    if checking || ejecting || volumes.contains(&FORMATTING) {
        return Moment::Wait { checking, ejecting };
    }
    let in_use = |state: i32| {
        matches!(state, MOUNTED | MOUNTED_READ_ONLY) || !matches!(state, UNMOUNTED | UNMOUNTABLE)
    };
    if volumes.iter().any(|state| in_use(*state)) {
        return Moment::Open;
    }
    let cannot_open = volumes.iter().all(|state| *state == UNMOUNTABLE);
    let sign = volumes
        .iter()
        .map(i32::to_string)
        .collect::<Vec<_>>()
        .join(",");
    Moment::Quiet { cannot_open, sign }
}

/// How many devices the disks of @list are at least: the slots of a card reader have the same port. One whose port is
/// not known counts for itself.
fn places(list: &[Disk]) -> usize {
    let is_first = |(at, disk): &(usize, &Disk)| {
        disk.port.is_none() || list[..*at].iter().all(|before| before.port != disk.port)
    };
    list.iter().enumerate().filter(is_first).count()
}

/// What Android's list says of the disks @mine, with volumes in the states @volumes: not @sure, if this one may be
/// another; @missing, why it may be one that is not in the list.
fn in_words(mine: &[&Disk], volumes: &[i32], sure: bool, missing: Option<&str>) -> String {
    let ids: Vec<&str> = mine.iter().map(|disk| disk.id.as_str()).collect();
    let states: Vec<String> = volumes.iter().map(|state| state_in_words(*state)).collect();
    let states = match states.is_empty() {
        true => "no volume".to_string(),
        false => format!("volumes: {}", states.join(", ")),
    };
    let perhaps = if sure { "" } else { ", if that is this one" };
    let size = size_words(mine);
    let missing = missing.map_or(String::new(), |why| format!("; {why}"));
    format!(
        "Android's list has {}{perhaps}; {states}{size}{missing}",
        ids.join(" and ")
    )
}

/// The sizes of @mine, when the list gave any. A change of size is a change of what Android said.
fn size_words(mine: &[&Disk]) -> String {
    if mine.iter().all(|disk| disk.size.is_none()) {
        return String::new();
    }
    let text = mine
        .iter()
        .map(|disk| match disk.size {
            Some(size) => size.to_string(),
            None => "not known".to_string(),
        })
        .collect::<Vec<_>>()
        .join(", ");
    format!("; size {text}")
}

/// Whether @disk is a slot with nothing in it: Android's size is [`NO_MEDIUM`] and it has no volume.
fn is_empty_slot(disk: &Disk) -> bool {
    disk.size == Some(NO_MEDIUM) && disk.volumes.is_empty()
}

/// What a volume in the state @state is, as Android's `VolumeInfo` has it.
fn state_in_words(state: i32) -> String {
    let is = match state {
        UNMOUNTED => "not open",
        CHECKING => "being checked",
        2 => "open",
        3 => "open to read",
        4 => "being formatted",
        5 => "being ejected",
        UNMOUNTABLE => "Android cannot open it",
        REMOVED | BAD_REMOVAL => "removed",
        _ => return format!("in the state {state}"),
    };
    is.into()
}

/// The size in @text, what Android's `DiskInfo` says of itself (`size=-1`). None: it does not say.
pub(crate) fn size_in(text: &str) -> Option<i64> {
    text.split_whitespace()
        .find_map(|word| word.strip_prefix("size=")?.parse().ok())
}

/// The port in @text, what Android's `DiskInfo` says of itself: the last part of the path of the disk in the
/// kernel's /sys that names one (`/sys//devices/.../usb1/1-1/1-1:1.0/host0/.../block/sda`). Android ends a line after 80
/// characters, in the middle of the path, which is the last that it says.
pub(crate) fn port_in(text: &str) -> Option<String> {
    let (_, path) = text.split_once("sysPath=")?;
    let path: String = path.split_whitespace().collect();
    let is_number = |s: &str| !s.is_empty() && s.bytes().all(|byte| byte.is_ascii_digit());
    let is_port = |part: &&str| {
        part.split_once('-')
            .is_some_and(|(bus, ports)| is_number(bus) && ports.split('.').all(is_number))
    };
    path.split('/').rev().find(is_port).map(str::to_string)
}

/// What the app's own table of mounts says, for an Android that does not tell more.
pub fn mounted() -> Word {
    said_by(std::fs::read("/proc/self/mountinfo"))
}

fn said_by(table: std::io::Result<Vec<u8>>) -> Word {
    match table {
        Ok(table) => Word::Mounted(has_usb_disk(&String::from_utf8_lossy(&table))),
        Err(e) => {
            log(Priority::Warn, &format!("the table of mounts: {e}"));
            Word::Nothing
        }
    }
}

/// Whether @table, a `/proc/PID/mountinfo`, has a mount of a disk that vold, Android's part for disks, calls
/// public and takes for a USB one: all but those of the major number of SD card slots (`VolumeManager.cpp`).
fn has_usb_disk(table: &str) -> bool {
    const PUBLIC: &str = "/dev/block/vold/public:";
    const SD_CARD: u32 = 179;
    let major = |line: &str| {
        let (_, mounted) = line.split_once(" - ")?;
        let number = mounted.split(' ').nth(1)?.strip_prefix(PUBLIC)?;
        number.split_once(',')?.0.parse::<u32>().ok()
    };
    table
        .lines()
        .filter_map(major)
        .any(|major| major != SD_CARD)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As the kernel writes it (proc(5)); the names are vold's.
    const INTERNAL: &str = "\
        25 1 253:5 / / ro,relatime master:1 - ext4 /dev/block/dm-5 ro,seclabel\n\
        90 25 8:50 / /data rw master:9 shared:3 - f2fs /dev/block/sda50 rw\n\
        95 25 0:80 / /storage/emulated rw - fuse /dev/fuse rw\n";
    const CARD: &str = "99 41 179:1 / /mnt/media_rw/FFF3-D806 rw master:30 - vfat /dev/block/vold/public:179,1 rw\n";
    const STICK: &str = "99 41 8:49 / /mnt/media_rw/1234-5678 rw master:31 - exfat /dev/block/vold/public:8,49 rw\n";

    #[test]
    fn a_mounted_stick_is_seen_and_the_card_and_the_tablets_own_are_none() {
        for (table, is) in [
            (String::new(), false),
            (INTERNAL.into(), false),
            (format!("{INTERNAL}{CARD}"), false),
            (format!("{INTERNAL}{STICK}"), true),
            (format!("{INTERNAL}{CARD}{STICK}"), true),
            (
                " - x\n - vfat\n - vfat /dev/block/vold/public:\n".into(),
                false,
            ),
            (STICK.replace("8,49", "8"), false),
            (STICK.replace("8,49", "x,49"), false),
        ] {
            assert_eq!(has_usb_disk(&table), is, "{table}");
        }
    }

    fn disk(port: Option<&str>, volumes: &[i32]) -> Disk {
        Disk {
            id: format!("disk:{}", port.unwrap_or("?")),
            port: port.map(str::to_string),
            size: None,
            volumes: volumes.to_vec(),
        }
    }

    fn disks(list: Vec<Disk>) -> Word {
        let attached = Some(Vec::new());
        Word::Disks {
            list,
            attached,
            marks: Vec::new(),
        }
    }

    const LONG: Duration = Duration::from_secs(3600);
    const MOMENT: Duration = Duration::from_millis(1);

    #[test]
    fn a_disk_is_free_only_if_android_has_no_use_for_it() {
        use Verdict::{Androids, Busy, Free, Soon};
        let sure = true;
        // The states of its volumes, what that means at once, and an hour later.
        for (volumes, at_once, later) in [
            (&[][..], Soon, Free { sure }),
            (&[0], Busy, Busy),
            (&[1], Busy, Busy),
            (&[2], Androids { sure }, Androids { sure }),
            (&[3], Androids { sure }, Androids { sure }),
            (&[4], Androids { sure }, Androids { sure }),
            (&[5], Androids { sure }, Androids { sure }),
            (&[6], Soon, Free { sure }),
            (&[7], Busy, Busy),
            (&[8], Busy, Busy),
            // Of no Android that we know.
            (&[9], Androids { sure }, Androids { sure }),
            (&[-1], Androids { sure }, Androids { sure }),
            // The first is open while the second is still checked.
            (&[2, 1], Androids { sure }, Androids { sure }),
            (&[6, 1], Busy, Busy),
            (&[6, 0], Busy, Busy),
            (&[6, 2], Androids { sure }, Androids { sure }),
            (&[6, 6], Soon, Free { sure }),
        ] {
            let mut history = History::new(None, Instant::now);
            let word = disks(vec![disk(Some("1-1"), volumes)]);
            let now = history.began;
            assert_eq!(
                history.judge(&word, Some("1-1"), now),
                at_once,
                "{volumes:?}"
            );
            let then = now + LONG;
            assert_eq!(
                history.judge(&word, Some("1-1"), then),
                later,
                "{volumes:?}"
            );
        }
    }

    #[test]
    fn a_disk_without_a_volume_is_free_only_after_some_time() {
        use Verdict::{Androids, Busy, Soon};
        let (port, free) = (Some("1-1"), Verdict::Free { sure: true });
        let none = disks(Vec::new());
        let has = |volumes| disks(vec![disk(port, volumes)]);
        let without = has(&[]);
        let limit = Limits::NEW.found;
        let just_now = Duration::from_millis(1800);
        for (age, rest) in [
            // Just plugged in: the rest of the two seconds since then, and never at once, as it may have come just now.
            (Some(Duration::from_millis(500)), limit - LATER),
            (Some(just_now), LATER),
            (Some(limit), LATER),
            (Some(FRESH), LATER),
            // Perhaps it is being formatted.
            (Some(FRESH + MOMENT), FIRST),
            (Some(LONG), FIRST),
            (None, FIRST),
        ] {
            for word in [&without, &has(&[6])] {
                let mut history = History::new(age, Instant::now);
                let end = history.began + rest;
                assert_eq!(history.judge(word, port, history.began), Soon, "{age:?}");
                assert_eq!(history.judge(word, port, end - MOMENT), Soon, "{age:?}");
                assert_eq!(history.judge(word, port, end), free, "{age:?}");
            }
            // One that is not in the list was not looked at, which has no end.
            let mut history = History::new(age, Instant::now);
            for now in [history.began + limit, history.began + LONG] {
                assert_eq!(history.judge(&none, port, now), Busy, "{age:?}");
            }
            // It comes, as a disk that starts slowly.
            let came = history.began + LONG;
            assert_eq!(history.judge(&without, port, came), Soon);
            assert_eq!(history.judge(&without, port, came + LATER - MOMENT), Soon);
            assert_eq!(history.judge(&without, port, came + LATER), free);
            // Its volumes go, as when Android formats it, also if the disk itself was gone for a moment.
            for (volumes, is) in [(&[2][..], Androids { sure: true }), (&[6], Soon)] {
                let went = came + LONG;
                assert_eq!(history.judge(&has(volumes), port, went), is);
                history.judge(&none, port, went);
                assert_eq!(history.judge(&without, port, went), Busy);
                let end = went + VOLUMES_GONE;
                assert_eq!(history.judge(&without, port, end - MOMENT), Busy);
                assert_eq!(history.judge(&without, port, end), free);
                // Or one comes that Android cannot open.
                assert_eq!(history.judge(&has(&[6]), port, end), Soon);
                assert_eq!(history.judge(&has(&[6]), port, end + LATER), free);
            }
        }
        // Nor before the kernel has looked at it.
        let mut history = History::new(None, Instant::now);
        assert_eq!(history.judge(&none, port, history.began), Soon);
        let there = history.began + limit;
        history.judge(&without, port, history.began);
        assert_eq!(history.judge(&without, port, there - MOMENT), Soon);
        assert_eq!(history.judge(&without, port, there), free);
        // Given back, it has all its time again, whatever is still in the list.
        history.judge(&has(&[2]), port, there);
        history.given_back();
        let end = history.from + Limits::GIVEN_BACK.found;
        assert_eq!(history.judge(&without, port, history.from), Soon);
        assert_eq!(history.judge(&without, port, end - MOMENT), Soon);
        assert_eq!(history.judge(&without, port, end), free);
    }

    #[test]
    fn a_disk_not_to_be_told_apart_waits_until_all_are_in_the_list() {
        let judge = |port, list: Vec<Disk>, attached: Option<Vec<String>>| {
            let mut history = History::new(None, Instant::now);
            let word = Word::Disks {
                list,
                attached,
                marks: Vec::new(),
            };
            history.judge(&word, port, history.began);
            history.judge(&word, port, history.began + LONG)
        };
        let some = |n| Some(vec!["one".to_string(); n]);
        let free = Verdict::Free { sure: true };
        let known = || disk(Some("1-1"), &[]);
        let unknown = || disk(None, &[]);
        assert_eq!(judge(None, vec![known()], some(2)), Verdict::Busy);
        assert_eq!(judge(None, vec![known()], some(1)), free);
        assert_eq!(judge(None, vec![known(), unknown()], some(2)), free);
        assert_eq!(judge(None, vec![unknown(), unknown()], some(2)), free);
        // Two slots of one card reader.
        assert_eq!(judge(None, vec![known(), known()], some(2)), Verdict::Busy);
        // How many there are cannot be told.
        assert_eq!(judge(None, vec![known(), unknown()], None), Verdict::Busy);
        assert_eq!(judge(Some("1-1"), vec![known()], None), free);
        // This one's place is known, and the only disk there is may be it.
        assert_eq!(judge(Some("1-1"), vec![unknown()], some(2)), Verdict::Busy);
        assert_eq!(judge(Some("1-1"), vec![unknown()], some(1)), free);
        assert_eq!(judge(Some("1-1"), vec![known()], some(2)), free);
        // Another one that Android has open holds it up in any case.
        let used = || disk(None, &[2]);
        assert_eq!(
            judge(None, vec![used()], some(2)),
            Verdict::Androids { sure: false }
        );
    }

    #[test]
    fn another_disk_counts_only_if_it_may_be_this_one() {
        let judge = |port, list| {
            let mut history = History::new(None, Instant::now);
            let word = disks(list);
            history.judge(&word, port, history.began);
            history.judge(&word, port, history.began + LONG)
        };
        let (mine, other) = (Some("1-1.4"), Some("1-1"));
        let used = |port| disk(port, &[2]);
        assert_eq!(
            judge(mine, vec![used(other), disk(mine, &[])]),
            Verdict::Free { sure: true }
        );
        // The slots of a card reader.
        assert_eq!(
            judge(mine, vec![disk(mine, &[]), used(mine)]),
            Verdict::Androids { sure: true }
        );
        for (port, disks) in [
            (mine, vec![disk(mine, &[]), used(None)]),
            (None, vec![disk(mine, &[]), used(other)]),
        ] {
            assert_eq!(judge(port, disks), Verdict::Androids { sure: false });
        }
        assert_eq!(judge(None, vec![disk(mine, &[1])]), Verdict::Busy);
    }

    #[test]
    fn mounts_alone_take_their_time_from_the_first_failure_on() {
        use Verdict::{Androids, Busy, Free};
        let (none, one) = (Word::Mounted(false), Word::Mounted(true));
        let absent = disks(Vec::new());
        let silent = Limits::NEW.silent;
        let (sure, port) = (false, Some("1-1"));
        let mut history = History::new(None, Instant::now);
        assert_eq!(history.judge(&absent, port, history.began), Verdict::Soon);
        // The list fails late, and again after it could be read, after a mount, and after nothing could be read.
        let mut now = history.began + LONG;
        for (between, is) in [
            (&absent, Busy),
            (&absent, Busy),
            (&one, Androids { sure }),
            (&Word::Nothing, Busy),
        ] {
            assert_eq!(history.judge(between, port, now), is);
            assert_eq!(history.judge(&none, port, now), Busy);
            assert_eq!(history.judge(&none, port, now + silent - MOMENT), Busy);
            now += silent;
        }
        assert_eq!(history.judge(&none, port, now - MOMENT), Busy);
        assert_eq!(history.judge(&none, port, now), Free { sure });
        // Neither: that is no answer, however long.
        assert_eq!(history.judge(&Word::Nothing, port, now + LONG), Busy);
    }

    #[test]
    fn a_disk_that_android_had_a_use_for_is_never_free_by_the_mounts() {
        for state in [0, 1, 2, 3, 4, 5, 7, 8, 9] {
            let mut history = History::new(None, Instant::now);
            let (begin, port) = (history.began, Some("1-1"));
            history.judge(&disks(vec![disk(port, &[state])]), port, begin);
            for at in [begin, begin + LONG, begin + 2 * LONG] {
                let is = history.judge(&Word::Mounted(false), port, at);
                assert_eq!(is, Verdict::Busy, "{state}");
            }
        }
    }

    #[test]
    fn mounts_that_cannot_be_read_are_no_answer() {
        let e = std::io::Error::from(std::io::ErrorKind::PermissionDenied);
        assert_eq!(said_by(Err(e)), Word::Nothing);
        assert_eq!(said_by(Ok(STICK.into())), Word::Mounted(true));
        assert_eq!(said_by(Ok(INTERNAL.into())), Word::Mounted(false));
        assert!(matches!(mounted(), Word::Mounted(_)));
    }

    #[test]
    fn empty_slots_of_a_card_reader_hold_up_no_stick() {
        let sure = true;
        for (ours, readers, reader_has, is) in [
            (
                Some("1-1.1"),
                Some("1-1.2"),
                &[][..],
                Verdict::Free { sure },
            ),
            (Some("1-1.1"), Some("1-1.2"), &[2], Verdict::Free { sure }),
            // Not to be told apart: a card that is open holds it up, an empty slot does not.
            (None, Some("1-1.2"), &[], Verdict::Free { sure }),
            (None, Some("1-1.2"), &[2], Verdict::Androids { sure: false }),
            (Some("1-1.1"), None, &[2], Verdict::Androids { sure: false }),
        ] {
            let word = disks(vec![
                disk(readers, &[]),
                disk(ours, &[]),
                disk(readers, reader_has),
            ]);
            let mut history = History::new(None, Instant::now);
            history.judge(&word, ours, history.began);
            let then = history.began + LONG;
            assert_eq!(history.judge(&word, ours, then), is, "{word:?}");
        }
    }

    #[test]
    fn the_timetable_has_each_change_once_and_an_end() {
        let mut history = History::new(Some(Duration::from_millis(1800)), Instant::now);
        let port = Some("1-1");
        for state in [1, 1, 2, 2] {
            history.judge(&disks(vec![disk(port, &[state])]), port, history.began);
        }
        let table = history.timetable("usb:1");
        let [since, first, second] = &table.lines[..] else {
            panic!("{table:?}");
        };
        assert!(
            since.ends_with("plugged in 1800 ms before, or earlier"),
            "{since}"
        );
        assert!(
            first.ends_with(" ms: Android's list has disk:1-1; volumes: being checked"),
            "{first}"
        );
        assert!(second.ends_with("volumes: open"), "{second}");
        for _ in 0..100 {
            history.note("again");
        }
        assert_eq!(history.timetable("usb:1").lines.len(), History::LINES_MAX);
        for (word, says) in [
            (
                disks(vec![disk(None, &[])]),
                "if that is this one; no volume",
            ),
            (disks(Vec::new()), "does not have it"),
            (Word::Mounted(false), "no USB disk is among the mounts"),
        ] {
            let mut history = History::new(None, Instant::now);
            history.judge(&word, port, history.began);
            assert!(history.lines[0].ends_with("is not known"));
            assert!(history.lines[1].ends_with(says), "{:?}", history.lines);
        }
        assert_eq!(state_in_words(12), "in the state 12");
    }

    #[test]
    fn an_empty_slot_is_the_disks_size_and_a_volume_state_of_minus_one_stays_androids() {
        use Verdict::{Androids, Free, Soon};
        let slot = |size| {
            let mut disk = disk(Some("1-1.3"), &[]);
            disk.size = size;
            disk
        };
        let empty = disks(vec![slot(Some(NO_MEDIUM)), slot(Some(NO_MEDIUM))]);
        let mut history = History::new(None, Instant::now);
        let now = history.began;
        assert_eq!(history.judge(&empty, Some("1-1.3"), now), Soon);
        assert!(history.no_medium(), "both slots are empty");
        // Still free, so a reader the user has already allowed is opened, as before.
        assert_eq!(
            history.judge(&empty, Some("1-1.3"), now + LONG),
            Free { sure: true }
        );
        assert!(history.no_medium());
        let state = disks(vec![disk(Some("1-1"), &[-1])]);
        let mut history = History::new(None, Instant::now);
        assert_eq!(
            history.judge(&state, Some("1-1"), history.began),
            Androids { sure: true }
        );
        assert!(
            !history.no_medium(),
            "a volume state of -1 is not an empty slot"
        );
    }

    #[test]
    fn the_port_is_in_what_android_says_of_a_disk() {
        let says = |path: &str| {
            format!(
                "DiskInfo{{disk:8,48}}:\n    flags=USB size=1000 label=1-2 \n    sysPath={path} \n"
            )
        };
        for (path, port) in [
            (
                "/sys//devices/platform/soc/a600000.dwc3/xhci-hcd.0.auto/usb1/1-1/1-1:1.0/host0/target0:0:0/0:0:0:0/block/sdd",
                Some("1-1"),
            ),
            (
                "/sys//devices/x/usb2/2-1/2-1.4/2-1.4:1.0/host1/target1:0:0/1:0:0:1/block/sde",
                Some("2-1.4"),
            ),
            ("/sys//devices/virtual/block/zram0", None),
            ("null", None),
            ("", None),
        ] {
            assert_eq!(port_in(&says(path)).as_deref(), port, "{path}");
        }
        assert_eq!(port_in("DiskInfo{disk:8,48}:"), None);
        assert_eq!(size_in(&says("/sys/block/sdd")), Some(1000));
        assert_eq!(size_in("DiskInfo{disk:8,48}:"), None);
        assert_eq!(size_in("flags=USB size=-1 label="), Some(NO_MEDIUM));
        // Behind a hub on the owner's tablet, as `DiskInfo.toString` breaks it.
        let broken = "DiskInfo{disk:8,80}:\n    flags=USB size=62914560000 label=Generic \n    \
                      sysPath=/sys//devices/platform/soc/11201000.usb0/11200000.xhci0/usb1/1-1/1-1\n    \
                      .2/1-1.2:1.0/host2/target2:0:0/2:0:0:0/block/sdf \n";
        assert_eq!(port_in(broken).as_deref(), Some("1-1.2"));
        assert_eq!(size_in(broken), Some(62_914_560_000));
    }
}
