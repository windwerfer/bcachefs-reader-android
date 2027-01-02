// SPDX-License-Identifier: GPL-2.0-only
//! Every text the app itself writes on its screens, English only, so that other languages have one
//! place to follow. Not here: why something failed, which comes with the error, and the words
//! inside a report. No text says that a disk is sound, as the app does not check it whole.

/// The app's name wherever a user sees it (decision of 2026-12-28); the one under its icon is `app_name` in its
/// strings.xml.
pub const APP: &str = "bcachefs reader";

pub const NO_DISK: &str = "No bcachefs disk is open. Plug in the stick, then open this app. When Android asks, allow \
    access.";
/// The switch on the first screen (decision of 2026-12-28), and what it means.
pub const EVERY_STICK: &str = "Check every USB stick for bcachefs when it's plugged in";
pub const ABOUT_EVERY_STICK: &str = "Android then asks at every stick whether to open this app.";
pub const LAST_FAILURE: &str = "Last failure";

pub fn opening(device: &str) -> String {
    format!("Opening {device} ...")
}

/// What is known of a disk's damage; if nothing is, nothing is said. The owner's words (decision of 2026-12-29)
/// but for the data of single files. Of the data of files:
pub const UNREAD: &str =
    "Something could not be read. Check the cable, then plug the disk in again.";
pub const DAMAGE_FOUND: &str = "At least one file is damaged.";
/// The same of a disk that is not there any more.
pub const DAMAGE_WAS_FOUND: &str = "At least one file was damaged.";
pub const DAMAGE_RECORDED: &str = "Damage was recorded on this disk earlier.";
/// After it, as long as that is so.
pub const NOTHING_FOUND: &str = "It is reading normally.";
/// Of an earlier state of a disk, unless its index was damaged.
pub const DAMAGE_THEN: &str = "It was known to be damaged then.";
/// Of a disk of which something that was saved is not shown.
pub const CUT_OFF: &str = "The last changes were cut off and are lost.";

/// The end of what is said of a part of a disk; @names: files may be missing.
fn part_ends(names: bool) -> &'static str {
    if names {
        ", and files may be missing."
    } else {
        "."
    }
}

/// Of a disk whose index is damaged, or @was when it was last there; @names as in [`part_ends`].
pub fn index_damaged(was: bool, names: bool) -> String {
    let is = if was { "was" } else { "is" };
    let ends = part_ends(names);
    format!("Part of the disk's index {is} damaged{ends}")
}

/// Of a disk of which a part was not read; @names as in [`part_ends`].
pub fn part_unread(names: bool) -> String {
    format!("Part of this disk could not be read{}", part_ends(names))
}

/// Whether a disk's files can be reached.
pub const OPEN: &str = "open, read-only";
/// Of an open disk once the engine stopped.
pub const STOPPED: &str = "cannot be read until the app starts again";
pub const LOCKED: &str = "locked: encrypted, this version takes no key";
pub const CLOSED: &str = "closed";
pub const SUPERSEDED: &str = "an earlier state of this disk, it was written to since";

pub fn gone(why: &str) -> String {
    format!("gone: {why}")
}

pub fn cannot_be_opened(why: &str) -> String {
    format!("cannot be opened: {why}")
}

/// Where the disk @id is.
pub fn place(id: &str, device: &str) -> String {
    format!("{id} on {device}")
}

/// What is counted, for one and for many.
pub type Counted = (&'static str, &'static str);
pub const DAMAGED: Counted = ("file damaged", "files damaged");
/// Of files that were opened, in the list; beside the disk [`opened_unchecked`] says it.
pub const UNVERIFIED: Counted = ("file could not be checked", "files could not be checked");
pub const NOT_READ: Counted = ("file not completely read", "files not completely read");
pub const FOLDERS: Counted = ("folder not completely read", "folders not completely read");

/// @number of @of; @more: there were others, not counted.
pub fn count(number: u64, more: bool, of: Counted) -> String {
    let least = if more { "at least " } else { "" };
    let of = if number == 1 { of.0 } else { of.1 };
    format!("{least}{number} {of}")
}

/// [`index_damaged`] of a disk of which @number files were opened that could not be checked, @more: at least so many.
pub fn opened_unchecked(was: bool, number: u64, more: bool, names: bool) -> String {
    let least = if more { "At least " } else { "" };
    let files = if number == 1 {
        "1 file was".to_string()
    } else {
        format!("{number} files were")
    };
    let (index, ends) = (index_damaged(was, false), part_ends(names));
    format!("{index} {least}{files} opened that could not be checked{ends}")
}

/// @counts, each from [`count`], as a sentence.
pub fn counted(counts: &[String]) -> String {
    format!("{}.", as_a_line(&counts.join(", ")))
}

/// @count at the begin of a line.
pub fn as_a_line(count: &str) -> String {
    match count.strip_prefix("at least ") {
        Some(rest) => format!("At least {rest}"),
        None => count.to_string(),
    }
}

/// Before the device in the line under a disk's name, in the side menu of Android's Files app and in
/// other apps: what is known of its damage, that in the data of files among it.
pub const ROOT_DAMAGED: &str = "Damaged";
pub const ROOT_UNREAD: &str = "Not everything could be read";

/// Above the entries of a folder there of which some are left out, before what is said of the disk: how many, or None
/// if nobody knows; for @damage, or else because they could not be read.
pub fn left_out(entries: Option<u64>, damage: bool) -> String {
    let (left_out, unread) = match entries {
        None if damage => {
            return "Part of this folder's list is damaged, and files may be missing.".into();
        }
        None => return "Part of this folder could not be read, and files may be missing.".into(),
        Some(1) => ("1 entry of this folder is not shown".to_string(), "it"),
        Some(n) => (format!("{n} entries of this folder are not shown"), "they"),
    };
    if damage {
        format!("{left_out} because of damage.")
    } else {
        format!("{left_out}: {unread} could not be read.")
    }
}

/// The rescue place of the disk @name in other apps, beside the disk itself.
pub fn rescue_of(name: &str) -> String {
    format!("Rescue: {name}")
}

/// Before the device in the line under that name.
pub const ROOT_RESCUE: &str = "Damaged files, gaps filled with zeroes";
/// Above the entries of its folders, the first one unless it shows all files.
pub const RESCUE_ONLY: &str =
    "Only files known to be damaged or not completely read are shown here.";
pub const RESCUE_CHECK: &str = "Parts of a file named incomplete may be missing, replaced by zeroes or old: \
    check each file.";
/// After them, if the device or the time did not allow it: such a file is called incomplete.
pub const RESCUE_NOT_ALL: &str = "Not all files could be checked in time.";

/// The button to the rescue of a disk's damaged files.
pub const RESCUE: &str = "Rescue damaged files";
/// The warning before it, under [`rescue_of`] the disk's name.
pub const RESCUE_IS: &str = "You get what can still be read. Parts of a file may be missing, old or replaced by \
    zeroes: check each file. The files on the disk stay as they are. The rescue ends when the disk is closed or \
    unplugged.";
/// In its place if the disk went meanwhile.
pub const RESCUE_GONE: &str = "The disk is gone or can no longer be read, so nothing can be rescued from it now. \
    Plug it in again to try once more.";
pub const SHOW_RESCUED: &str = "Show rescued files";
pub const ALL_FILES: &str = "Show all files";
pub const END_RESCUE: &str = "End the rescue";

/// Beside the disk @name while its rescue is on: where the files are, also if no app opened them; and
/// unless @all are shown, which.
pub fn rescue_is_on(name: &str, all: bool) -> String {
    let of = rescue_of(name);
    let on = format!("The rescue is on: in the Files app, choose \"{of}\" in the side menu.");
    if all {
        on
    } else {
        format!("{on} It has the files known to be damaged or not completely read.")
    }
}

/// The disk @name where another one has the same name.
pub fn with_place(name: &str, place: &str) -> String {
    format!("{name} ({place})")
}

/// The button that @does something with the disk @name, where there are several.
pub fn of_disk(does: &str, name: &str) -> String {
    format!("{does}: {name}")
}

pub const OPEN_FILES: &str = "Open in the file browser";
pub const SHOW_LIST: &str = "Show these files and folders";

pub const LIST: &str = "Files and folders";
pub const LIST_IS: &str = "What was found damaged, could not be checked or was not completely read. What no app asked for is not in it.";
pub const LIST_FULL: &str = "Some are missing here: there were more than this list can hold.";
pub const LIST_GONE: &str = "This list is no longer kept.";
pub const LIST_EMPTY: &str = "This list is empty.";
pub const NAME_NOT_KNOWN: &str = "Name not known";
pub const EARLIER: &str = "Earlier entries";
pub const LATER: &str = "More entries";

pub fn part_of(first: usize, last: usize, total: usize) -> String {
    format!("{first} to {last} of {total}")
}

pub fn in_folder(folder: &str) -> String {
    format!("in {folder}")
}

/// Of a folder whose way from the root is not known whole.
pub fn below_unknown(folder: &str) -> String {
    format!("in {folder}, what is above it is not known")
}

pub fn unnamed(kind: &str, inode: u64) -> String {
    format!("{NAME_NOT_KNOWN} ({kind}, inode {inode})")
}

pub const FILE: &str = "file";
pub const FOLDER: &str = "folder";

/// What is wrong with one file or folder.
pub const IS_DAMAGED: &str = "damaged";
pub const IS_UNVERIFIED: &str = "could not be checked";
pub const IS_NOT_READ: &str = "not completely read";
pub const MAY_MISS_ENTRIES: &str = "not completely read";

/// Of a file that was rescued; @more: at least so many bytes, so with none nothing is known of them.
pub fn missing(what: &str, bytes: u64, more: bool) -> String {
    let least = if more { "at least " } else { "" };
    match bytes {
        0 if more => format!("{what}, copied: how much of it is missing cannot be told"),
        0 => format!("{what}, no missing part was found"),
        1 => format!("{what}, {least}1 byte missing"),
        _ => format!("{what}, {least}{bytes} bytes missing"),
    }
}

/// If no app opens the disk @name.
pub fn open_yourself(name: &str) -> String {
    format!("Open the Files app and choose {name} in its side menu.")
}

/// If no app is there for a report.
pub const NOT_SHARED: &str = "No app took the report.";

pub const NOT_SAVED: &str = "The settings could not be saved. They last until the app ends; look at them again \
    after that.";

/// On the first screen once the user has closed the warning about a file that is damaged or could not be read, and
/// the button to that warning.
pub const REFUSED_NOT_WHOLE: &str =
    "A file that is damaged or could not be read was not opened, or not read to its end.";
pub const ABOUT_REFUSED: &str = "What this means";

/// After why a file was refused, if this app has a warning about it, for the app that asked for it. The name is
/// [`APP`].
pub const APP_TELLS_MORE: &str = "The app \"bcachefs reader\" tells more.";

/// Of a USB disk that is not ours, on the first screen, and in a notification if nobody can read it. First of one
/// that Android has.
pub const STICK_LEFT: &str = "This stick is left to Android";
/// It was not looked at: Android has a USB disk open, and it cannot be told whether it is this one.
pub const STICK_NOT_TOUCHED: &str = "Android has opened a USB disk, so this app does not touch this stick. Look for \
    its files in the Files app. If this stick has bcachefs, unplug the other USB disks, then open this app again by \
    its icon.";
/// The same with several on one USB bus, and the button for it. The owner's words (decision of 2026-12-30).
pub const STICK_ONE_OF_SEVERAL: &str = "Android is using one of the plugged-in sticks. To find out whether it is \
    this one, the app needs your permission. If it is, the stick stays with Android.";
pub const OPEN_STICK: &str = "Open this stick";
pub const STICK_ANDROIDS: &str =
    "Android has opened this stick. Look for its files in the Files app.";
/// The button on that card (owner, 2026-12-28). The warning is the line under it.
pub const CHECK_STICK: &str = "Check this stick for bcachefs partitions";
pub const CHECK_WARNING: &str = "Android can't use the stick during the check, so you eject it from Android first. \
    Make sure that nothing is being written to it.";
pub const ALWAYS_THIS_STICK: &str = "Always do this with this stick";
/// The eject card. The way named is Android's notification: the shade opens over the app (owner, 2026-12-28).
pub const EJECT_FIRST: &str = "Eject the stick in Android first";
pub const EJECT_HOW: &str = "This app can't do that for you. Eject it from Android's notification, but leave it \
    plugged in. This app then goes on by itself.";
pub const OPEN_SETTINGS: &str = "Open Android's settings";
pub const NOT_NOW: &str = "Not now";
pub const WAITING_FOR_EJECT: &str = "Waiting until the stick is ejected. Leave it plugged in.";
pub const STILL_CHECKING: &str = "Android is still checking this stick. Please wait.";
pub const RECHECK: &str = "Unplug it, plug it in again with this app open, then eject it.";
pub const NO_BCACHEFS: &str = "No bcachefs partition found. The stick is given back to Android; its files are in the \
    Files app again in a moment.";
pub const NO_BCACHEFS_UNPLUG: &str = "Unplug the stick and plug it in again to use it in Android.";
pub const GIVE_BACK: &str = "Give back to Android";
pub const GIVE_BACK_WARNING: &str =
    "Files that other apps still have open on this stick will fail.";
pub const UNTIL_GIVEN_BACK: &str = "Android can't use the stick until you give it back.";
pub const SETTINGS_CLOSED: &str = "Android's storage settings did not open.";
pub const STICK_WAITS: &str = "Waiting until Android has finished with this stick";
/// Also of one that was ejected in Android's settings: Android says the same of it.
pub const STICK_CHECKED: &str = "Android is still looking at it or checks it, which can take a while. Leave it plugged in. If you have \
    ejected it, you can unplug it.";
/// The end of the two minutes for that.
pub const STICK_UNFINISHED: &str = "Android has not finished with this stick";
pub const STICK_TRY_AGAIN: &str = "This app does not touch it now. To try again, open this app again by its icon. If you \
    have ejected it, unplug it and plug it in again.";
pub const STICK_EMPTY: &str = "No card in the card reader";
pub const STICK_PUT_IN: &str = "Unplug the card reader, put the card in, then plug it in again. If it has several \
    slots, this app reads only the first one.";
pub const STICK_IN_USE: &str = "Another app is using this stick";
pub const STICK_APPS: &str = "This app does not touch it. To open it here, close the other app, then open this app \
    again by its icon.";
/// Of one that Android asked the user about, as he set it, and that he did not open then. The card has the button
/// [`OPEN_STICK`] (decision of 2026-12-30).
pub const STICK_NOT_OPEN: &str = "This stick is not open";
pub const IN_THE_FILES_APP: &str = "Look for its files in the Files app.";
/// Of a stick that has nothing of Android's as far as we saw: it was formatted since, or the disk is another one.
pub const MAYBE_IN_THE_FILES_APP: &str = "Android has opened a USB disk since this app looked: if it is this one, look \
    for its files in the Files app.";
/// Of a stick with bcachefs in one partition and a filesystem of Android's in another.
pub const OTHERS_IN_THE_FILES_APP: &str = "The Files app shows only what is in its other partitions, not the files on \
    bcachefs.";
/// Of a stick that was given back as Android may be using it.
pub const IF_ANDROID_OPENS_IT: &str =
    "If Android opens this stick, look for its other files in the Files app.";
/// As long as it is not known whether Android opens it.
pub const STICK_GIVEN_BACK: &str = "This stick is given back to Android";
pub const STICK_UNREAD: &str = "This stick can't be read";
pub const ONLY_BCACHEFS: &str = "bcachefs reader only opens bcachefs disks.";
pub const NOT_KNOWN: &str = "What is on it is not known to this app.";
pub const NOTHING_KNOWN_IN_PARTITIONS: &str =
    "It has partitions, and what is in them is not known to this app.";
/// Of a disk with bcachefs in a partition, none of which is opened; why comes after it, from the next ones.
pub const BCACHEFS_NOT_OPENED: &str = "It has bcachefs in a partition that this app does not open.";
pub const TABLE_DAMAGED: &str = "The partition table of this stick is damaged.";
pub const TABLE_NOT_SUPPORTED: &str =
    "The partition table of this stick is of a kind that this version does not support.";
/// Also of a disk of which a partition is opened.
pub const TABLE_MAYBE_OLD: &str = "The start of this stick's partition table is damaged. This app used the copy at \
    the end of the stick, which may be from an earlier use.";
/// Of a disk that is opened as one without partitions, the table of [`TABLE_MAYBE_OLD`] not being used.
pub const TABLE_START_DAMAGED: &str = "The start of this stick's partition table is damaged.";
/// Of a disk on all of which there is a bcachefs that is opened, though there is a table: making one empties the table's
/// place.
pub const TABLE_IS_NEWER: &str = "This stick was partitioned after this bcachefs was made. Parts of it may have been \
    overwritten.";
/// The same of one that is not opened.
pub const OLDER_NOT_OPENED: &str =
    "It also has the mark of a bcachefs that is older than its partition table.";
pub const HELD_FOR_ANDROID: &str = "Android may be using something else on this stick. Only Android or this app can \
    use it at a time, and this app could not find out whether Android does. To try again, unplug it and plug it in again.";
pub const HELD_BY_THE_WHOLE_DISK: &str = "It also has the mark of a bcachefs on the whole stick, and this app can't \
    tell which of the two is newer.";
/// Of a disk that is opened as one without partitions.
pub const START_UNREAD: &str = "The first sector of this stick could not be read, so this app can't tell whether it \
    has partitions.";
pub const PARTITION_EXTENDED: &str =
    "This stick has an extended partition. This version does not look for partitions in it.";

/// Of the partitions @numbers, @one for one and @many for several, each with `#` for the numbers; None if there are
/// none.
fn of_partitions(numbers: &[u32], one: &str, many: &str) -> Option<String> {
    let (last, others) = numbers.split_last()?;
    if others.is_empty() {
        return Some(one.replace('#', &last.to_string()));
    }
    let others: Vec<String> = others.iter().map(u32::to_string).collect();
    Some(many.replace('#', &format!("{} and {last}", others.join(", "))))
}

/// Of a disk of which the first @opened partitions with bcachefs are opened, of the others.
pub fn others_with_bcachefs(numbers: &[u32], opened: usize) -> Option<String> {
    let others = of_partitions(
        numbers,
        "Partition # has bcachefs too.",
        "Partitions # have bcachefs too.",
    )?;
    Some(format!(
        "{others} This version opens only the first {opened} on a stick."
    ))
}

/// Of the partitions with bcachefs behind the one at which the stick timed out.
pub fn partitions_not_tried(numbers: &[u32]) -> Option<String> {
    of_partitions(
        numbers,
        "Partition # was not tried, because the stick did not answer in time.",
        "Partitions # were not tried, because the stick did not answer in time.",
    )
}

pub fn partitions_past_the_stick(numbers: &[u32]) -> Option<String> {
    of_partitions(
        numbers,
        "Partition # is not completely on this stick.",
        "Partitions # are not completely on this stick.",
    )
}

pub fn partitions_not_whole_blocks(numbers: &[u32]) -> Option<String> {
    of_partitions(
        numbers,
        "Partition # does not begin and end where a block of this stick does.",
        "Partitions # do not begin and end where a block of this stick does.",
    )
}

pub fn partitions_overlap(numbers: &[u32]) -> Option<String> {
    of_partitions(
        numbers,
        "Partition # overlaps with another one.",
        "Partitions # overlap with others.",
    )
}

pub fn partitions_unread(numbers: &[u32]) -> Option<String> {
    of_partitions(
        numbers,
        "The start of partition # could not be read.",
        "The starts of partitions # could not be read.",
    )
}

pub fn too_many_partitions(looked_into: usize) -> String {
    format!(
        "This stick has more than {looked_into} partitions. This version looks only at the first {looked_into}."
    )
}

/// Where a filesystem is that is not on all of the disk @device.
pub fn on_partition(device: &str, number: u32) -> String {
    format!("{device}, partition {number}")
}

/// Of a stick at which looking ended with the error @e.
pub fn stick_failed(e: &str) -> String {
    format!("It could not be looked at: {e}. To try again, unplug it and plug it in again.")
}

pub fn formatted_with(name: &str) -> String {
    format!("It is formatted with {name}.")
}

pub fn encrypted_with(name: &str) -> String {
    format!("It is encrypted with {name}.")
}

/// Of a disk with several partitions, or with what is left from an earlier use.
pub fn has_several(names: &[&str]) -> String {
    format!("It has the marks of {}.", names.join(", "))
}

/// The notifications, which other people may see on a locked device: no names of files. First how Android's settings
/// call the two kinds.
pub const NOTICE_DISKS: &str = "Connected disks";
pub const NOTICE_REFUSED: &str = "Files and sticks that did not open";

/// Of a disk: its file system, its size and whether its files can be reached.
pub fn basics(bytes: u64, access: &str) -> String {
    format!("bcachefs, {}, {access}", size(bytes))
}

/// @bytes as Android and the makers of disks count them.
pub fn size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["kB", "MB", "GB", "TB", "PB"];
    let (mut tenths, mut unit) = (bytes / 100, 0);
    while tenths >= 10_000 && unit + 1 < UNITS.len() {
        tenths /= 1000;
        unit += 1;
    }
    format!("{}.{} {}", tenths / 10, tenths % 10, UNITS[unit])
}

/// Over several disks, @number of them.
pub fn disks(number: usize) -> String {
    format!("{number} disks")
}

/// One of them, with what is said of it.
pub fn one_of_disks(name: &str, is: &str) -> String {
    format!("{name}: {is}")
}

/// The button that opens the disk in the file browser.
pub const NOTICE_OPEN: &str = "Open";

/// Of a refused file; a tap opens this app with the warning.
pub const NOTICE_NOT_WHOLE: &str = "A file is damaged or could not be read";
pub const NOTICE_NOT_WHOLE_IS: &str = "It was not opened, or not read to its end. If an app kept a part of it, do not use that copy. Tap for more.";

pub const SETTINGS: &str = "Settings";
pub const BACK: &str = "Back";

pub const APPEARANCE: &str = "Appearance";
pub const AS_THE_SYSTEM: &str = "As the system";
pub const LIGHT: &str = "Light";
pub const DARK: &str = "Dark";

pub const REPORT: &str = "Report";
pub const ABOUT_REPORT: &str = "A text about the app, the system, your disks and what the app did, for whoever \
    helps you. You choose the app it goes to.";
pub const REPORT_DEFAULT: &str = "Without the engine's messages";
pub const ABOUT_DEFAULT: &str = "It can hold the names and UUIDs of your disks, but no names of files and \
    nothing of what is in them.";
pub const REPORT_FULL: &str = "Full, with the engine's messages";
pub const ABOUT_FULL: &str = "Warning: it can hold the names of your files and folders and small pieces of \
    what is in them. Read it before you give it to anybody.";
pub const READ: &str = "Read the report";
pub const SHARE: &str = "Share the report";

pub const ABOUT: &str = "About";
pub const ONLY_READS: &str = "This app only reads. It never writes to your disk.";
pub const LICENCE: &str = "This app is free software under the GNU General Public License, version 2 only \
    (GPL-2.0-only).";
pub const PARTS: &str = "It contains:";
/// The parts and their licences; docs/licences.md has each one.
pub const LICENCES: [&str; 6] = [
    "bcachefs-tools, the engine: GPL-2.0-only",
    "liburcu: LGPL-2.1-or-later",
    "lz4: BSD-2-Clause",
    "zstd: BSD-3-Clause or GPL-2.0-only",
    "egui, which draws this screen: MIT or Apache-2.0, used under MIT",
    "other Rust libraries: MIT, Zlib, Unicode-3.0, GPL-2.0-only, or Apache-2.0 with the LLVM exception",
];

/// The buttons that close a warning: one that has something to decide, and any other.
pub const CANCEL: &str = "Cancel";
pub const CLOSE: &str = "Close";

/// The warning about a file that is damaged or could not be read, with [`CLOSE`].
pub const NOT_WHOLE: &str = "This file is damaged or could not be read.";
pub const NOT_WHOLE_IS: &str = "The app that opened it got an error. It may have kept a part of the file: do not \
    use that copy.";
/// The same if its disk can have the rescue.
pub const NOT_WHOLE_RESCUE: &str = "The app that opened it got an error. It may have kept a part of the file: do \
    not use that copy. You may still get a part of it.";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_app_has_one_name() {
        let label = include_str!("../../app/src/main/res/values/strings.xml");
        assert!(label.contains(&format!("<string name=\"app_name\">{APP}</string>")));
        assert!(APP_TELLS_MORE.contains(&format!("\"{APP}\"")));
    }

    #[test]
    fn partitions_are_named_one_or_several() {
        assert_eq!(partitions_overlap(&[]), None);
        let is = |text: Option<String>| text.expect("a sentence");
        for (text, one, several) in [
            (
                (|numbers| others_with_bcachefs(numbers, 4)) as fn(&[u32]) -> Option<String>,
                "Partition 2 has bcachefs too. This version opens only the first 4 on a stick.",
                "Partitions 2, 3 and 5 have bcachefs too. This version opens only the first 4 on a stick.",
            ),
            (
                partitions_not_tried,
                "Partition 2 was not tried, because the stick did not answer in time.",
                "Partitions 2, 3 and 5 were not tried, because the stick did not answer in time.",
            ),
            (
                partitions_past_the_stick,
                "Partition 2 is not completely on this stick.",
                "Partitions 2, 3 and 5 are not completely on this stick.",
            ),
            (
                partitions_not_whole_blocks,
                "Partition 2 does not begin and end where a block of this stick does.",
                "Partitions 2, 3 and 5 do not begin and end where a block of this stick does.",
            ),
            (
                partitions_overlap,
                "Partition 2 overlaps with another one.",
                "Partitions 2, 3 and 5 overlap with others.",
            ),
            (
                partitions_unread,
                "The start of partition 2 could not be read.",
                "The starts of partitions 2, 3 and 5 could not be read.",
            ),
        ] {
            assert_eq!(is(text(&[2])), one);
            assert_eq!(is(text(&[2, 3, 5])), several);
        }
        assert_eq!(
            too_many_partitions(16),
            "This stick has more than 16 partitions. This version looks only at the first 16."
        );
        assert_eq!(on_partition("usb:1", 2), "usb:1, partition 2");
    }

    #[test]
    fn what_is_missing_is_said_with_at_least_if_there_may_be_more() {
        for (bytes, more, is) in [
            (0, false, "damaged, no missing part was found"),
            (
                0,
                true,
                "damaged, copied: how much of it is missing cannot be told",
            ),
            (1, false, "damaged, 1 byte missing"),
            (1, true, "damaged, at least 1 byte missing"),
            (512, false, "damaged, 512 bytes missing"),
            (512, true, "damaged, at least 512 bytes missing"),
        ] {
            assert_eq!(missing(IS_DAMAGED, bytes, more), is);
        }
    }

    #[test]
    fn files_that_could_not_be_checked_are_told_in_one_sentence() {
        for (number, more, names, is) in [
            (
                312,
                false,
                false,
                "Part of the disk's index is damaged. 312 files were opened that could not be checked.",
            ),
            (
                1,
                false,
                false,
                "Part of the disk's index is damaged. 1 file was opened that could not be checked.",
            ),
            (
                312,
                false,
                true,
                "Part of the disk's index is damaged. 312 files were opened that could not be checked, and files may \
                 be missing.",
            ),
            (
                312,
                true,
                false,
                "Part of the disk's index is damaged. At least 312 files were opened that could not be checked.",
            ),
        ] {
            assert_eq!(opened_unchecked(false, number, more, names), is);
            let was = is.replacen(" is ", " was ", 1);
            assert_eq!(opened_unchecked(true, number, more, names), was);
        }
    }

    #[test]
    fn what_is_said_of_a_disk_tells_when_files_may_be_missing() {
        for (names, ends) in [(false, "."), (true, ", and files may be missing.")] {
            let is = index_damaged(false, names);
            assert_eq!(is, format!("Part of the disk's index is damaged{ends}"));
            let was = index_damaged(true, names);
            assert_eq!(was, format!("Part of the disk's index was damaged{ends}"));
            let unread = format!("Part of this disk could not be read{ends}");
            assert_eq!(part_unread(names), unread);
        }
    }

    #[test]
    fn a_size_has_one_decimal_and_the_largest_unit_that_fits() {
        for (bytes, is) in [
            (0, "0.0 kB"),
            (999, "0.9 kB"),
            (999_999, "999.9 kB"),
            (1_000_000, "1.0 MB"),
            (15_376_318_464, "15.3 GB"),
            (2_000_398_934_016, "2.0 TB"),
            (u64::MAX, "18446.7 PB"),
        ] {
            assert_eq!(size(bytes), is, "{bytes}");
        }
    }

    #[test]
    fn counts_are_a_sentence_of_their_own() {
        let [one, least] = [(1, false), (3, true)].map(|(n, more)| count(n, more, DAMAGED));
        let folder = count(1, false, FOLDERS);
        assert_eq!(counted(&[one]), "1 file damaged.");
        let want = "At least 3 files damaged, 1 folder not completely read.";
        assert_eq!(counted(&[least, folder]), want);
    }

    #[test]
    fn what_a_folder_left_out_is_called_damage_only_if_it_is() {
        for (entries, damage, want) in [
            (
                Some(1),
                true,
                "1 entry of this folder is not shown because of damage.",
            ),
            (
                Some(2),
                true,
                "2 entries of this folder are not shown because of damage.",
            ),
            (
                None,
                true,
                "Part of this folder's list is damaged, and files may be missing.",
            ),
            (
                Some(1),
                false,
                "1 entry of this folder is not shown: it could not be read.",
            ),
            (
                Some(2),
                false,
                "2 entries of this folder are not shown: they could not be read.",
            ),
            (
                None,
                false,
                "Part of this folder could not be read, and files may be missing.",
            ),
        ] {
            assert_eq!(left_out(entries, damage), want);
        }
    }
}
