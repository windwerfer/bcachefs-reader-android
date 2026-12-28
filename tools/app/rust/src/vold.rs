// SPDX-License-Identifier: GPL-2.0-only
//! Whether Android has a use for a USB disk, so that none is taken from it while it checks or writes. vold,
//! Android's part for disks, makes a volume of each partition that it takes, and says of each what it does with it.
//! How that is asked: [`crate::jni`] (`storage`); if it cannot be, the app's own table of mounts must do. Where this
//! is written down in Android's source: choices.md, 2026-12-28.

use std::time::{Duration, Instant};

use abfs_android_glue::{Priority, log};

/// `VolumeInfo.STATE_*`, the same in Android 10 to 16.
const UNMOUNTED: i32 = 0;
const CHECKING: i32 = 1;
const UNMOUNTABLE: i32 = 6;
const REMOVED: i32 = 7;
const BAD_REMOVAL: i32 = 8;

/// A USB disk as Android lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Disk {
    /// vold's name for it, with its device numbers.
    pub id: String,
    /// Where it is plugged in, as [`Watch::port`](abfs_block_source::usb::usbfs::Watch::port) says it; None: not known.
    pub port: Option<String>,
    /// The states of its volumes.
    pub volumes: Vec<i32>,
}

/// What Android says of all USB disks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Word {
    Disks(Vec<Disk>),
    /// Only whether it has one mounted, whichever it is.
    Mounted(bool),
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
    /// From our start on, if the list cannot be read, until no mount seen means that there is none. On the owner's tablet a stick with NTFS was mounted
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

/// How long a disk that was seen to come into the list may be without its volumes: the program that reads the
/// partitions took 0.03 s on the owner's tablet.
const SCANNED: Duration = Duration::from_millis(500);

/// What was seen of one disk, for the log and the report: nothing that names it but the number that Android gave it.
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
    began: Instant,
    /// Since when Android can have found it, as far as is known: the plug-in, or that we gave it back.
    there: Instant,
    /// Since when we look.
    from: Instant,
    limits: Limits,
    /// The names it has in Android's list, and since when if it was seen to come; None: it was not in it.
    listed: Option<(String, Option<Instant>)>,
    was_looked_for: bool,
    is_closed: bool,
    /// What was seen last.
    last: String,
    lines: Vec<String>,
}

impl History {
    /// The most lines: a disk may come and go for hours.
    const LINES_MAX: usize = 24;

    /// Of a disk plugged in @age ago, if that is known.
    pub fn new(age: Option<Duration>) -> History {
        let now = Instant::now();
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
            began: now,
            there: there.unwrap_or(now),
            from: now,
            limits: Limits::NEW,
            listed: None,
            was_looked_for: false,
            is_closed: false,
            last: String::new(),
            lines: vec![since],
        }
    }

    /// From now on it is Android's to find again, within @limits.
    pub fn given_back(&mut self, limits: Limits) {
        let now = Instant::now();
        (self.there, self.from) = (now, now);
        self.limits = limits;
        self.listed = None;
    }

    /// The user has opened the app again.
    pub fn again(&mut self) {
        self.from = Instant::now();
        self.is_closed = false;
        self.note("asked to open it again");
    }

    /// It is decided: not asked about any more.
    pub fn close(&mut self) {
        self.is_closed = true;
    }

    pub fn is_closed(&self) -> bool {
        self.is_closed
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
        let ms = self.began.elapsed().as_millis();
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
        let is_silent = now.saturating_duration_since(self.from) >= self.limits.silent;
        let disks = match word {
            Word::Mounted(has_one) => {
                let what = if *has_one { "a" } else { "no" };
                self.saw(format!(
                    "Android's list of disks cannot be read; {what} USB disk is among the mounts"
                ));
                return match has_one {
                    true => Verdict::Androids { sure: false },
                    false if is_silent => Verdict::Free { sure: false },
                    false => Verdict::Busy,
                };
            }
            Word::Disks(disks) => disks,
        };
        // Those that may be this one: a card reader has several. If the place of one is not known, it may be.
        let is_other =
            |disk: &Disk| port.is_some() && disk.port.is_some() && disk.port.as_deref() != port;
        let mine: Vec<&Disk> = disks.iter().filter(|disk| !is_other(disk)).collect();
        let sure = port.is_some() && mine.iter().all(|disk| disk.port.is_some());
        let ids: Vec<&str> = mine.iter().map(|disk| disk.id.as_str()).collect();
        let ids = ids.join(" and ");
        let volumes: Vec<i32> = mine.iter().flat_map(|disk| disk.volumes.clone()).collect();
        let is_over = now.saturating_duration_since(self.there) >= self.limits.found;
        if mine.is_empty() {
            (self.listed, self.was_looked_for) = (None, true);
            self.saw("Android's list does not have it".into());
            // Not looked at yet, as a hard disk that starts slowly, which is not the same as nothing found.
            return if is_over {
                Verdict::Busy
            } else {
                Verdict::Soon
            };
        }
        let states: Vec<String> = volumes.iter().map(|state| in_words(*state)).collect();
        let states = match states.is_empty() {
            true => "no volume".to_string(),
            false => format!("volumes: {}", states.join(", ")),
        };
        let perhaps = if sure { "" } else { ", if that is this one" };
        self.saw(format!("Android's list has {ids}{perhaps}; {states}"));
        // Volumes that go are found again soon, as when it is formatted: it is new then.
        let ids = format!(
            "{ids}{}",
            if volumes.is_empty() {
                ""
            } else {
                " with volumes"
            }
        );
        let since = match &self.listed {
            Some((as_before, since)) if *as_before == ids => *since,
            _ => self.was_looked_for.then_some(now),
        };
        (self.listed, self.was_looked_for) = (Some((ids, since)), true);
        let is_scanned = since.is_none_or(|since| now.saturating_duration_since(since) >= SCANNED);
        let is_pending =
            |state: &i32| matches!(*state, UNMOUNTED | CHECKING | REMOVED | BAD_REMOVAL);
        // Any other state, one of a later Android too, is one of use.
        let is_used = |state: &i32| *state != UNMOUNTABLE && !is_pending(state);
        if volumes.iter().any(is_used) {
            Verdict::Androids { sure }
        } else if volumes.iter().any(is_pending) {
            Verdict::Busy
        } else if is_over && is_scanned {
            Verdict::Free { sure: true }
        } else {
            Verdict::Soon
        }
    }
}

/// What a volume in the state @state is, as Android's `VolumeInfo` has it.
fn in_words(state: i32) -> String {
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

/// The port in @text, what Android's `DiskInfo` says of itself: the last part of the path of the disk in the
/// kernel's /sys that names one (`/sys//devices/.../usb1/1-1/1-1:1.0/host0/.../block/sda`).
pub(crate) fn port_in(text: &str) -> Option<String> {
    let (_, path) = text.split_once("sysPath=")?;
    let path = path.split_whitespace().next()?;
    let is_number = |s: &str| !s.is_empty() && s.bytes().all(|byte| byte.is_ascii_digit());
    let is_port = |part: &&str| {
        part.split_once('-')
            .is_some_and(|(bus, ports)| is_number(bus) && ports.split('.').all(is_number))
    };
    path.split('/').rev().find(is_port).map(str::to_string)
}

/// What the app's own table of mounts says, for an Android that does not tell more.
pub fn mounted() -> Word {
    Word::Mounted(match std::fs::read("/proc/self/mountinfo") {
        Ok(table) => has_usb_disk(&String::from_utf8_lossy(&table)),
        Err(e) => {
            log(Priority::Warn, &format!("the table of mounts: {e}"));
            false
        }
    })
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
            volumes: volumes.to_vec(),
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
            let mut history = History::new(None);
            let word = Word::Disks(vec![disk(Some("1-1"), volumes)]);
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
    fn a_disk_has_time_from_the_plug_in_on_to_come_and_to_get_its_volumes() {
        let (port, free) = (Some("1-1"), Verdict::Free { sure: true });
        let none = Word::Disks(Vec::new());
        let without = Word::Disks(vec![disk(port, &[])]);
        let limit = Limits::NEW.found;
        let age = Duration::from_millis(1800);
        for (age, rest) in [
            (None, limit),
            (Some(age), limit - age),
            (Some(LONG), MOMENT),
        ] {
            let mut history = History::new(age);
            let end = history.began + rest;
            if age != Some(LONG) {
                assert_eq!(history.judge(&without, port, end - MOMENT), Verdict::Soon);
            }
            assert_eq!(history.judge(&without, port, end), free, "{age:?}");
        }
        // One that is not in the list was not looked at: that is waited for much longer, from our start on.
        for age in [None, Some(age), Some(LONG)] {
            let mut history = History::new(age);
            let begin = history.began;
            if age != Some(LONG) {
                let last = history.there + limit - MOMENT;
                assert_eq!(history.judge(&none, port, last), Verdict::Soon);
            }
            for now in [begin + limit, begin + LONG] {
                assert_eq!(history.judge(&none, port, now), Verdict::Busy, "{age:?}");
            }
            // A disk that started slowly: not taken as long as it may get its volumes.
            let came = begin + LONG;
            assert_eq!(history.judge(&without, port, came), Verdict::Soon);
            assert_eq!(history.judge(&without, port, came + SCANNED), free);
            // Its volumes go, as when Android formats it.
            let formatted = came + LONG;
            let open = Word::Disks(vec![disk(port, &[2])]);
            assert_eq!(
                history.judge(&open, port, formatted),
                Verdict::Androids { sure: true }
            );
            assert_eq!(history.judge(&without, port, formatted), Verdict::Soon);
        }
        // Seen to come late, it may be without its volumes for a moment.
        let mut history = History::new(None);
        let late = history.began + limit - MOMENT;
        assert_eq!(history.judge(&none, port, late), Verdict::Soon);
        assert_eq!(history.judge(&without, port, late), Verdict::Soon);
        assert_eq!(
            history.judge(&without, port, late + SCANNED - MOMENT),
            Verdict::Soon
        );
        assert_eq!(history.judge(&without, port, late + SCANNED), free);
        // Given back, it has all its time again, whatever is still in the list.
        history.given_back(Limits::GIVEN_BACK);
        let from = history.from;
        assert_eq!(history.judge(&without, port, from), Verdict::Soon);
        let end = from + Limits::GIVEN_BACK.found;
        assert_eq!(history.judge(&without, port, end - MOMENT), Verdict::Soon);
        assert_eq!(history.judge(&without, port, end), free);
    }

    #[test]
    fn another_disk_counts_only_if_it_may_be_this_one() {
        let judge = |port, disks| {
            let mut history = History::new(None);
            let word = Word::Disks(disks);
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
    fn mounts_alone_take_their_time() {
        let mut history = History::new(None);
        let end = history.began + Limits::NEW.silent;
        let (none, one) = (Word::Mounted(false), Word::Mounted(true));
        let before = end - Duration::from_millis(1);
        assert_eq!(history.judge(&none, Some("1-1"), before), Verdict::Busy);
        assert_eq!(
            history.judge(&none, None, end),
            Verdict::Free { sure: false }
        );
        assert_eq!(
            history.judge(&one, None, end),
            Verdict::Androids { sure: false }
        );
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
            let word = Word::Disks(vec![
                disk(readers, &[]),
                disk(ours, &[]),
                disk(readers, reader_has),
            ]);
            let mut history = History::new(None);
            let then = history.began + LONG;
            assert_eq!(history.judge(&word, ours, then), is, "{word:?}");
        }
    }

    #[test]
    fn the_timetable_has_each_change_once_and_an_end() {
        let mut history = History::new(Some(Duration::from_millis(1800)));
        let port = Some("1-1");
        for state in [1, 1, 2, 2] {
            history.judge(
                &Word::Disks(vec![disk(port, &[state])]),
                port,
                history.began,
            );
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
                Word::Disks(vec![disk(None, &[])]),
                "if that is this one; no volume",
            ),
            (Word::Disks(Vec::new()), "does not have it"),
            (Word::Mounted(false), "no USB disk is among the mounts"),
        ] {
            let mut history = History::new(None);
            history.judge(&word, port, history.began);
            assert!(history.lines[0].ends_with("is not known"));
            assert!(history.lines[1].ends_with(says), "{:?}", history.lines);
        }
        assert_eq!(in_words(12), "in the state 12");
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
    }
}
