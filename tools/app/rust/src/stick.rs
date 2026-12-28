// SPDX-License-Identifier: GPL-2.0-only
//! A USB disk that is not ours (owner decision of 2026-12-28): one that Android has open is not touched; one that was
//! looked at and has no bcachefs goes back to Android; and one that Android does not open either is told to the
//! user. Here is what is known of such a disk and how it is seen that Android has one. An app cannot ask for that:
//! `StorageManager` leaves out USB disks. The app's own table of mounts has them (choices.md, 2026-12-28).

use std::time::{Duration, Instant};

use abfs_android_glue::{Priority, log};
use abfs_block_source::usb::Transport;
use abfs_block_source::usb::usbfs::{OpenError, Usbfs, Watch};
use abfs_ui::texts;

use crate::foreign::Found;

/// How long Android has to open a disk before we take it. The kernel waits one second before it looks at a new
/// disk (usb-storage's `delay_use`), then Android checks the filesystem. Not measured.
pub(crate) const PATIENCE: Duration = Duration::from_secs(5);
/// The same after we gave a disk back, before the user is told that nobody can read it. Nobody waits for it.
pub(crate) const GRACE: Duration = Duration::from_secs(10);
const LOOK_EVERY: Duration = Duration::from_millis(250);

/// How it is seen whether Android has a USB disk open, and how long it is waited for.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Android {
    pub has_one: fn() -> bool,
    pub patience: Duration,
    pub grace: Duration,
}

impl Android {
    pub const REAL: Android = Android {
        has_one: android_has_one,
        patience: PATIENCE,
        grace: GRACE,
    };
}

/// Who reads the disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reader {
    Android,
    /// We do not, and Android has it again since a moment.
    NotKnown,
    Nobody,
}

/// A USB device as Android gave it to us.
pub(crate) trait Device: Send + 'static {
    type Disk: Transport + Send + 'static;
    /// As [`Watch::is_gone_within`].
    fn is_gone_within(&self, limit: Duration) -> bool;
    /// As [`Watch::take`].
    fn take(&self, name: &str) -> Result<Self::Disk, OpenError>;
    /// As [`Watch::give_back`].
    fn give_back(&self) -> Result<bool, OpenError>;
}

impl Device for Watch {
    type Disk = Usbfs;

    fn is_gone_within(&self, limit: Duration) -> bool {
        Watch::is_gone_within(self, limit)
    }

    fn take(&self, name: &str) -> Result<Usbfs, OpenError> {
        Watch::take(self, name)
    }

    fn give_back(&self) -> Result<bool, OpenError> {
        Watch::give_back(self)
    }
}

/// What we know of a disk that is not ours.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Known {
    /// It was not looked at, so it can be tried again.
    NotTouched,
    /// The error that ended the look.
    Unread(String),
    Found(Found),
}

/// A USB disk that is not ours, as long as it is plugged in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stick {
    pub device: String,
    pub known: Known,
    pub reader: Reader,
}

impl Stick {
    /// One that is left as it is, as Android has a disk open.
    pub(crate) fn left(device: &str) -> Stick {
        Stick {
            device: device.into(),
            known: Known::NotTouched,
            reader: Reader::Android,
        }
    }

    /// One that was looked at. What Android opens on every device is its business, also if we do not see it do
    /// so: a word of ours beside Android's own would be wrong with every such stick.
    pub(crate) fn looked_at(device: &str, known: Known) -> Stick {
        let reader = match &known {
            Known::Found(found) if found.is_androids() => Reader::Android,
            _ => Reader::NotKnown,
        };
        Stick {
            device: device.into(),
            known,
            reader,
        }
    }

    pub fn title(&self) -> &'static str {
        match self.reader {
            Reader::Android => texts::STICK_LEFT,
            Reader::NotKnown | Reader::Nobody => texts::STICK_UNREAD,
        }
    }

    pub fn text(&self) -> String {
        let what = match &self.known {
            Known::NotTouched => return texts::STICK_NOT_TOUCHED.into(),
            Known::Unread(e) => texts::stick_failed(e),
            Known::Found(found) => found.text(),
        };
        match self.reader {
            Reader::Android => format!("{what} {}", texts::IN_THE_FILES_APP),
            Reader::NotKnown | Reader::Nobody => what,
        }
    }
}

/// What became of a disk that Android could open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Seen {
    Opened,
    NotOpened,
    Unplugged,
}

/// Waits at most for @limit until Android has a disk open, as @has_one says; @is_gone_within waits for the unplug.
pub(crate) fn wait(
    limit: Duration,
    is_gone_within: impl Fn(Duration) -> bool,
    has_one: impl Fn() -> bool,
) -> Seen {
    let begin = Instant::now();
    loop {
        if has_one() {
            return Seen::Opened;
        }
        let left = limit.saturating_sub(begin.elapsed());
        if left.is_zero() {
            return Seen::NotOpened;
        }
        if is_gone_within(left.min(LOOK_EVERY)) {
            return Seen::Unplugged;
        }
    }
}

/// Whether Android has a USB disk open, whichever it is: a mount does not say which device it is on. If that
/// cannot be told, no.
fn android_has_one() -> bool {
    match std::fs::read("/proc/self/mountinfo") {
        Ok(table) => has_usb_disk(&String::from_utf8_lossy(&table)),
        Err(e) => {
            log(Priority::Warn, &format!("the table of mounts: {e}"));
            false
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
    use std::cell::Cell;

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

    #[test]
    fn android_has_its_time_and_no_more_and_an_unplug_ends_it() {
        let long = Duration::from_secs(3600);
        assert_eq!(wait(long, |_| panic!("no need"), || true), Seen::Opened);
        assert_eq!(wait(long, |_| true, || false), Seen::Unplugged);
        assert_eq!(wait(Duration::ZERO, |_| true, || false), Seen::NotOpened);
        // It opens the disk only after a while.
        let looks = Cell::new(0);
        let has_one = || looks.replace(looks.get() + 1) == 3;
        assert_eq!(wait(long, |_| false, has_one), Seen::Opened);
        let begin = Instant::now();
        let limit = Duration::from_millis(30);
        let sleeps = |time| {
            std::thread::sleep(time);
            false
        };
        assert_eq!(wait(limit, sleeps, || false), Seen::NotOpened);
        assert!(begin.elapsed() >= limit);
    }
}
