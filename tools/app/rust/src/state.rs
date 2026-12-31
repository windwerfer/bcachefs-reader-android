// SPDX-License-Identifier: GPL-2.0-only
//! What the app says of each disk (plan-goal6 4.1): what the disk says of itself, what the reads met,
//! and the text of both. Never that a disk is sound: the app does not check it whole. A [`Snapshot`]
//! is a copy that the screen takes without waiting for the engine.

use abfs_fs_read::{Damage, Origin, State as Known};
use abfs_ui::texts;

use crate::error::AppError;
use crate::losses::{Counts, Listed};
use crate::partitions::{Place, Remark};
use crate::rescue::Offer;
use crate::settings::Settings;
use crate::stick::Stick;
use crate::vold::Timetable;

/// What is known of a disk's damage, by itself or in the data of files. The later one wins if several are true.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DiskState {
    /// None of the others.
    NoDamageRecorded,
    /// A read of the device failed: a cable, an unplugged disk or a bad place on it. Never damage.
    Unread,
    /// The disk said so before it was opened.
    DamageRecorded,
    /// Met since it was opened, or by the open, in the data of files or where is not known.
    DamageFound,
    /// Met since it was opened, in the disk's index.
    IndexDamaged,
}

/// What could not be read of a disk since it was opened, beside any damage.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Unread {
    #[default]
    Nothing,
    /// The data of files.
    Data,
    /// A part of the disk's index.
    Index,
}

impl Unread {
    pub fn of(damage: &Damage) -> Unread {
        if damage.has_in_index(Origin::Unread) {
            Unread::Index
        } else if damage.has(Origin::Unread) {
            Unread::Data
        } else {
            Unread::Nothing
        }
    }
}

impl DiskState {
    pub fn of(damage: &Damage) -> DiskState {
        if damage.has_in_index(Origin::Found) {
            DiskState::IndexDamaged
        } else if damage.has(Origin::Found) {
            DiskState::DamageFound
        } else if damage.has(Origin::Recorded) {
            DiskState::DamageRecorded
        } else if damage.has(Origin::Unread) {
            DiskState::Unread
        } else {
            DiskState::NoDamageRecorded
        }
    }

    pub fn is_damage(self) -> bool {
        self >= DiskState::DamageRecorded
    }

    /// The same without what is no news of damage, and whether it was recorded or found.
    pub(crate) fn met(self) -> Known {
        match self {
            DiskState::NoDamageRecorded => Known::NothingMet,
            DiskState::Unread => Known::Unread,
            _ => Known::Damaged,
        }
    }
}

/// Whether the disk's files can be reached.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Access {
    Open,
    /// Encrypted, and no key: its state is what its superblock says.
    Locked,
    /// Why it is gone.
    Gone(String),
    /// The app closed it.
    Closed,
    /// The app closed it, and the disk was seen since as somebody left it who wrote to it: what is said
    /// here is of an earlier state of it.
    Superseded,
    /// Its superblock was read, and why the open failed.
    CannotOpen(String),
}

/// A disk with a bcachefs filesystem.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Disk {
    pub root_id: String,
    pub title: String,
    pub device: String,
    /// The number of the partition that it is in; None: it is on the whole device.
    pub partition: Option<u32>,
    /// The bytes of the device or the partition.
    pub size: u64,
    pub access: Access,
    pub state: DiskState,
    /// The disk said before it was opened that it is damaged.
    pub recorded: bool,
    pub unread: Unread,
    /// Something that was saved last is not shown ([`Damage::is_cut_off`]).
    pub cut_off: bool,
    /// What is said of the device's other partitions and of its partition table.
    pub remarks: Vec<Remark>,
    /// What its list says; None of a disk that was never open.
    pub listed: Option<Listed>,
}

impl Disk {
    /// Its state, or the damage known of it when it was open before.
    pub fn known(&self) -> DiskState {
        let earlier = self.listed.and_then(|l| l.earlier);
        earlier.map_or(self.state, |earlier| self.state.max(earlier))
    }

    /// Whether something was met that is still to be told once it is closed.
    fn has_losses(&self) -> bool {
        self.known().is_damage() || self.listed.is_some_and(|l| l.counts.any())
    }

    /// Whether it is there and held open by the app, also if its files need a key.
    pub(crate) fn is_reached(&self) -> bool {
        matches!(self.access, Access::Open | Access::Locked)
    }

    /// @stopped: the engine makes no call any more ([`Snapshot::stopped`]).
    pub(crate) fn access_text(&self, stopped: bool) -> String {
        match &self.access {
            Access::Open if stopped => texts::STOPPED.to_string(),
            Access::Open => texts::OPEN.to_string(),
            Access::Locked => texts::LOCKED.to_string(),
            Access::Gone(why) => texts::gone(why),
            Access::Closed => texts::CLOSED.to_string(),
            Access::Superseded => texts::SUPERSEDED.to_string(),
            Access::CannotOpen(why) => texts::cannot_be_opened(why),
        }
    }

    fn counts(&self) -> Counts {
        self.listed.map(|l| l.counts).unwrap_or_default()
    }

    /// Whether its index is known to be damaged, by @state or as files were opened that could not be checked.
    fn has_damaged_index(&self, state: DiskState) -> bool {
        state == DiskState::IndexDamaged || self.counts().unverified.any()
    }

    /// The weight of what [`Self::state_text`] says.
    pub(crate) fn weight(&self) -> DiskState {
        let known = self.known();
        if self.has_damaged_index(known) {
            DiskState::IndexDamaged
        } else {
            known
        }
    }

    /// That damage was recorded on it earlier; more only of an open disk, as long as nothing was met since
    /// and the engine has not @stopped.
    fn recorded_text(&self, stopped: bool) -> String {
        let nothing = self.known() <= DiskState::DamageRecorded
            && self.unread == Unread::Nothing
            && !self.cut_off
            && !self.counts().any();
        if self.access == Access::Open && nothing && !stopped {
            format!("{} {}", texts::DAMAGE_RECORDED, texts::NOTHING_FOUND)
        } else {
            texts::DAMAGE_RECORDED.to_string()
        }
    }

    /// What is said of its index above the entries of each folder in other apps, by what was met since it was
    /// opened; None if there is nothing. @names: also that files may be missing, if they may.
    pub(crate) fn index_text(&self, names: bool) -> Option<String> {
        let counts = self.counts();
        let unread = || texts::part_unread(names && counts.names_unread);
        let recorded = || self.recorded_text(false);
        let is = match self.index() {
            Known::NothingMet => None,
            Known::Unread => Some(unread()),
            Known::Damaged if self.has_damaged_index(self.state) => {
                let is = texts::index_damaged(self.is_past(), names && counts.names);
                Some(self.with_unread(is, names))
            }
            Known::Damaged if self.unread == Unread::Index => {
                Some(format!("{} {}", recorded(), unread()))
            }
            Known::Damaged => Some(recorded()),
        };
        let parts: Vec<String> = is
            .into_iter()
            .chain(self.note().map(String::from))
            .collect();
        (!parts.is_empty()).then(|| parts.join(" "))
    }

    /// @damage of its index, and that a part of it was not read, if so and the disk is there. @names as in
    /// [`Self::index_text`]: said once, of the damage if of both.
    fn with_unread(&self, damage: String, names: bool) -> String {
        let counts = self.counts();
        if self.unread == Unread::Index && self.is_reached() {
            let names = names && counts.names_unread && !counts.names;
            format!("{damage} {}", texts::part_unread(names))
        } else {
            damage
        }
    }

    /// What is known of its index since it was opened, what the disk says of itself among it: that is not said to
    /// be of the data of files.
    pub(crate) fn index(&self) -> Known {
        if self.recorded || self.state == DiskState::IndexDamaged {
            Known::Damaged
        } else if self.unread == Unread::Index {
            Known::Unread
        } else {
            Known::NothingMet
        }
    }

    /// What is said of its state; None if there is nothing. @opened: also how many files were opened that could not
    /// be checked. That reads failed is said only of a disk that is there; what to do about damage not of
    /// an earlier state of a disk, nor of one that does not open, of which no file can be copied. @stopped as in
    /// [`Self::access_text`].
    pub(crate) fn state_text(&self, opened: bool, stopped: bool) -> Option<String> {
        let (state, counts, was) = (self.known(), self.counts(), self.is_past());
        if self.has_damaged_index(state) {
            let is = counts.opened(was).filter(|_| opened);
            let is = is.unwrap_or_else(|| texts::index_damaged(was, counts.names));
            let is = self.with_unread(is, true);
            let to_copy = !matches!(self.access, Access::CannotOpen(_) | Access::Superseded);
            return Some(if to_copy { texts::copy_first(&is) } else { is });
        }
        let damage = match state {
            _ if !state.is_damage() => None,
            _ if self.access == Access::Superseded => Some(texts::DAMAGE_THEN.to_string()),
            DiskState::DamageRecorded => Some(self.recorded_text(stopped)),
            // No file of it was looked at. Why it does not open is said before.
            _ if matches!(self.access, Access::CannotOpen(_)) => {
                self.recorded.then(|| self.recorded_text(stopped))
            }
            // Their number is said beside it.
            _ if counts.damaged.any() => None,
            _ if was => Some(texts::DAMAGE_WAS_FOUND.to_string()),
            _ => Some(texts::DAMAGE_FOUND.to_string()),
        };
        let unread = match self.unread {
            _ if !self.is_reached() => None,
            Unread::Index => Some(texts::part_unread(counts.names_unread)),
            Unread::Data if state <= DiskState::DamageRecorded => Some(texts::UNREAD.to_string()),
            Unread::Data | Unread::Nothing => None,
        };
        let parts: Vec<String> = damage.into_iter().chain(unread).collect();
        (!parts.is_empty()).then(|| parts.join(" "))
    }

    fn is_past(&self) -> bool {
        matches!(
            self.access,
            Access::Gone(_) | Access::Closed | Access::Superseded
        )
    }

    /// That the last changes are lost, of a disk that is there.
    pub(crate) fn note(&self) -> Option<&'static str> {
        (self.cut_off && !self.is_past()).then_some(texts::CUT_OFF)
    }

    /// [`Self::remarks`], of a disk that is there.
    pub(crate) fn shown_remarks(&self) -> &[Remark] {
        if self.is_past() { &[] } else { &self.remarks }
    }

    /// The device, and the partition if it is in one.
    pub(crate) fn place(&self) -> String {
        Place::text_of(&self.device, self.partition)
    }

    /// Its lines in a text.
    fn lines(&self, stopped: bool) -> Vec<String> {
        let mut lines = vec![format!(
            "{} ({}) on {}: {}",
            self.title,
            self.root_id,
            self.place(),
            self.access_text(stopped)
        )];
        lines.extend(self.state_text(true, stopped));
        lines.extend(self.listed.and_then(|l| l.counts.line()));
        lines.extend(self.note().map(String::from));
        lines.extend(self.shown_remarks().iter().map(|r| r.text.clone()));
        lines
    }
}

/// Why the last open failed, or that of one of the partitions of a disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// Of a disk whose superblock was read: [`Access::CannotOpen`].
    Disk(Disk),
    /// Any other: no such device, no bcachefs, open already.
    Other {
        why: String,
        device: String,
        partition: Option<u32>,
        /// What else is said of the stick, if no disk says it.
        remarks: Vec<Remark>,
    },
}

impl Failure {
    /// @error of the open of @device, or of its partition @partition; the place stands by itself, not also before
    /// the reason.
    pub(crate) fn other(error: &str, device: &str, partition: Option<u32>) -> Failure {
        let why = error.strip_prefix(Place::text_of(device, partition).as_str());
        let why = why.and_then(|rest| rest.strip_prefix(": "));
        Failure::Other {
            why: why.unwrap_or(error).to_string(),
            device: device.to_string(),
            partition,
            remarks: Vec::new(),
        }
    }

    /// What is said of the stick beside it.
    pub(crate) fn remarks(&mut self) -> &mut Vec<Remark> {
        match self {
            Failure::Disk(disk) => &mut disk.remarks,
            Failure::Other { remarks, .. } => remarks,
        }
    }

    fn device(&self) -> &str {
        match self {
            Failure::Disk(disk) => &disk.device,
            Failure::Other { device, .. } => device,
        }
    }
}

/// How many opens and reads were refused since the process began for what is wrong with a file: there is a
/// warning about it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Refusals {
    /// Of files that are damaged or could not be read ([`AppError::rescuable`]).
    pub damaged: u64,
    /// The [`AppError::place`] of the last one of them.
    pub damaged_on: Option<u64>,
}

impl Refusals {
    pub const NONE: Refusals = Refusals {
        damaged: 0,
        damaged_on: None,
    };

    /// @e counted, if it is such a refusal; whether it is.
    pub fn count(&mut self, e: &AppError) -> bool {
        let counts = e.rescuable();
        if counts {
            self.damaged += 1;
            self.damaged_on = e.place;
        }
        counts
    }
}

/// What the app knows, as of the last call that ended.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Snapshot {
    /// The devices being opened.
    pub opening: Vec<String>,
    /// The open volumes, and those gone and not closed yet.
    pub disks: Vec<Disk>,
    /// Those closed since the process began and not opened again, as they were then.
    pub closed: Vec<Disk>,
    /// Of the last open, and of each device that has an open disk beside.
    pub failures: Vec<Failure>,
    /// The USB disks that are plugged in and not ours.
    pub sticks: Vec<Stick>,
    /// Why no call runs any more, until the app starts again.
    pub stopped: Option<String>,
    /// In the text, but not in the report.
    pub refused: Refusals,
    /// Not in the text, as what follows.
    pub settings: Settings,
    /// Whether the last change of the settings could not be saved.
    pub unsaved: bool,
    /// Of the open disks those that can have the rescue place, and whether it is on.
    pub rescues: Vec<Offer>,
    /// In the report only: of the last sticks, the newest first.
    pub timetables: Vec<Timetable>,
    /// The same with their partition tables, of those that have one.
    pub tables: Vec<Timetable>,
}

/// The most of [`Snapshot::timetables`] and of [`Snapshot::tables`].
const TIMETABLES_MAX: usize = 4;

fn keep(all: &mut Vec<Timetable>, new: Timetable) {
    all.retain(|old| old.device != new.device);
    all.insert(0, new);
    all.truncate(TIMETABLES_MAX);
}

impl Snapshot {
    /// The text for the app's screen. A refused file is in it too: where no screen can be drawn there is no
    /// warning, and the notification leads here.
    pub fn text(&self) -> String {
        let mut lines = self.lines();
        if self.refused.damaged > 0 {
            lines.push(texts::REFUSED_NOT_WHOLE.into());
        }
        lines.join("\n")
    }

    /// Whether no disk is connected or being opened, and one could be.
    pub(crate) fn is_idle(&self) -> bool {
        self.stopped.is_none() && self.opening.is_empty() && self.disks.is_empty()
    }

    /// The disks of which something is to be told though they are not open: those closed, then the
    /// one that could not be opened.
    pub(crate) fn others(&self) -> Vec<Disk> {
        let failed = self.failures.iter().filter_map(|failure| match failure {
            Failure::Disk(disk) => Some(disk),
            Failure::Other { .. } => None,
        });
        let list = |disk: &Disk| disk.listed.map(|l| l.list);
        // A disk that could not be opened again is not also one that was closed: once, with its list.
        let lists: Vec<u64> = failed.clone().filter_map(list).collect();
        let is_failed = |disk: &Disk| list(disk).is_some_and(|list| lists.contains(&list));
        let closed = self.closed.iter().filter(|disk| disk.has_losses());
        let closed = closed.filter(|disk| !is_failed(disk)).cloned();
        let failed = failed.map(|disk| {
            // The list may have grown since.
            let is_it = |closed: &&Disk| disk.listed.is_some() && list(closed) == list(disk);
            let now = self.closed.iter().find(is_it);
            Disk {
                listed: now.map_or(disk.listed, |now| now.listed),
                ..disk.clone()
            }
        });
        closed.chain(failed).collect()
    }

    /// The failures that are not of a disk with a superblock: each with its reason, its place and its remarks.
    pub(crate) fn other_failures(&self) -> impl Iterator<Item = (&str, String, &[Remark])> {
        self.failures.iter().filter_map(|failure| match failure {
            Failure::Other {
                why,
                device,
                partition,
                remarks,
            } => Some((
                why.as_str(),
                Place::text_of(device, *partition),
                remarks.as_slice(),
            )),
            Failure::Disk(_) => None,
        })
    }

    /// An open of @device has ended, or a step of it, with @failures. Those of before go, but for those of another
    /// device that is still there with a disk that is open.
    pub(crate) fn opened(&mut self, device: &str, failures: Vec<Failure>) {
        let is_of = |of: &str, disk: &Disk| disk.device == of && disk.is_reached();
        let is_open = |of: &str| self.disks.iter().any(|disk| is_of(of, disk));
        self.failures
            .retain(|old| old.device() != device && is_open(old.device()));
        self.failures.extend(failures);
    }

    /// The device @device was closed: nothing is said any more of what did not open on it.
    pub(crate) fn no_failures_of(&mut self, device: &str) {
        self.failures.retain(|old| old.device() != device);
    }

    /// @table kept, in place of the one that its device had.
    pub(crate) fn keep(&mut self, table: Timetable) {
        keep(&mut self.timetables, table);
    }

    /// The same of its partition table; without lines it has none.
    pub(crate) fn keep_table(&mut self, table: Timetable) {
        keep(&mut self.tables, table);
        self.tables.retain(|table| !table.lines.is_empty());
    }

    pub(crate) fn lines(&self) -> Vec<String> {
        let stopped = self.stopped.is_some();
        let mut lines: Vec<String> = self.stopped.iter().cloned().collect();
        lines.extend(self.opening.iter().map(|device| texts::opening(device)));
        lines.extend(self.disks.iter().flat_map(|d| d.lines(stopped)));
        if self.is_idle() {
            lines.push(texts::NO_DISK.to_string());
        }
        lines.extend(self.others().iter().flat_map(|d| d.lines(stopped)));
        let stick = |s: &Stick| {
            let body = s.text();
            if body.is_empty() {
                format!("{} ({})", s.title(), s.device)
            } else {
                format!("{}: {body} ({})", s.title(), s.device)
            }
        };
        lines.extend(self.sticks.iter().map(stick));
        for (why, on, remarks) in self.other_failures() {
            lines.push(format!("{}: {why} ({on})", texts::LAST_FAILURE));
            lines.extend(remarks.iter().map(|remark| remark.text.clone()));
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::losses::{Count, Counts};

    #[test]
    fn refused_files_are_in_the_text_as_a_screen_may_be_missing() {
        let text = |damaged| {
            let mut snapshot = Snapshot::default();
            snapshot.refused.damaged = damaged;
            assert_eq!(snapshot.lines(), [texts::NO_DISK], "not in the report");
            snapshot.text()
        };
        let with = |lines: &[&str]| {
            let mut all = vec![texts::NO_DISK];
            all.extend(lines);
            all.join("\n")
        };
        assert_eq!(text(0), with(&[]));
        assert_eq!(text(3), with(&[texts::REFUSED_NOT_WHOLE]));
    }

    #[test]
    fn a_refused_stick_is_named_without_the_old_sentence() {
        use crate::stick::Reader;
        let mut snapshot = Snapshot::default();
        snapshot.sticks.push(Stick::left("usb:1", Reader::Offered));
        let line = format!("{} (usb:1)", texts::STICK_NOT_OPEN);
        assert!(snapshot.text().contains(&line), "{}", snapshot.text());
        let old = "To open it, open this app again by its icon.";
        assert!(!snapshot.text().contains(old));
        assert!(!snapshot.text().contains("open this app again"));
    }

    const NOTHING: &str = "It is reading normally.";
    const RECORDED: &str = "Damage was recorded on this disk earlier.";
    const FOUND: &str = "At least one file is damaged.";
    const WAS_FOUND: &str = "At least one file was damaged.";
    const INDEX: &str = "Part of the disk's index is damaged.";
    const INDEX_WAS: &str = "Part of the disk's index was damaged.";
    const DATA_UNREAD: &str =
        "Something could not be read. Check the cable, then plug the disk in again.";
    const PART_UNREAD: &str = "Part of this disk could not be read.";
    const CUT_OFF: &str = "The last changes were cut off and are lost.";
    const ADVICE: &str = "Copy your files to another disk before you try to repair this one.";

    const STATES: [DiskState; 5] = [
        DiskState::NoDamageRecorded,
        DiskState::Unread,
        DiskState::DamageRecorded,
        DiskState::DamageFound,
        DiskState::IndexDamaged,
    ];

    fn disk(access: Access, state: DiskState, cut_off: bool) -> Disk {
        Disk {
            root_id: "id".into(),
            title: "t".into(),
            device: "d".into(),
            partition: None,
            size: 0,
            access,
            state,
            recorded: state == DiskState::DamageRecorded,
            unread: match state {
                DiskState::Unread => Unread::Data,
                _ => Unread::Nothing,
            },
            cut_off,
            remarks: Vec::new(),
            listed: None,
        }
    }

    #[test]
    fn only_from_recorded_damage_on_a_state_is_called_damage() {
        for state in STATES {
            let met = match state {
                DiskState::NoDamageRecorded => Known::NothingMet,
                DiskState::Unread => Known::Unread,
                _ => Known::Damaged,
            };
            assert_eq!(state.met(), met, "{state:?}");
            assert_eq!(state.is_damage(), met == Known::Damaged, "{state:?}");
        }
        assert!(STATES.is_sorted());
    }

    /// What is said of an open disk in @state of which nothing else is known.
    fn said(state: DiskState, cut_off: bool) -> Option<String> {
        match state {
            DiskState::NoDamageRecorded => None,
            DiskState::Unread => Some(DATA_UNREAD.into()),
            DiskState::DamageRecorded if cut_off => Some(RECORDED.into()),
            DiskState::DamageRecorded => Some(format!("{RECORDED} {NOTHING}")),
            DiskState::DamageFound => Some(FOUND.into()),
            DiskState::IndexDamaged => Some(format!("{INDEX} {ADVICE}")),
        }
    }

    /// The lines of @disk without the first.
    fn after_the_first(disk: &Disk) -> Vec<String> {
        disk.lines(false).split_off(1)
    }

    #[test]
    fn a_disks_lines_are_its_access_its_state_if_there_is_something_to_say_and_what_is_lost() {
        for state in STATES {
            let is = after_the_first(&disk(Access::Open, state, false));
            assert_eq!(is, Vec::from_iter(said(state, false)), "{state:?}");
            let is = after_the_first(&disk(Access::Open, state, true));
            let want = said(state, true).into_iter().chain([CUT_OFF.to_string()]);
            assert_eq!(is, Vec::from_iter(want), "{state:?}");
        }
    }

    #[test]
    fn what_is_said_of_a_disk_that_is_not_open_is_what_is_known_there() {
        use DiskState as S;
        let gone = || Access::Gone("why".into());
        let refused = || Access::CannotOpen("why".into());
        let then = "It was known to be damaged then.";
        let [now, was] = [INDEX, INDEX_WAS].map(|index| format!("{index} {ADVICE}"));
        for (access, state, want) in [
            (Access::Locked, S::NoDamageRecorded, None),
            (Access::Locked, S::Unread, Some(DATA_UNREAD)),
            (Access::Locked, S::DamageRecorded, Some(RECORDED)),
            (Access::Locked, S::IndexDamaged, Some(now.as_str())),
            (gone(), S::Unread, None),
            (gone(), S::DamageRecorded, Some(RECORDED)),
            (gone(), S::DamageFound, Some(WAS_FOUND)),
            (gone(), S::IndexDamaged, Some(&was)),
            (Access::Closed, S::NoDamageRecorded, None),
            (Access::Closed, S::IndexDamaged, Some(&was)),
            (Access::Superseded, S::Unread, None),
            (Access::Superseded, S::DamageRecorded, Some(then)),
            (Access::Superseded, S::DamageFound, Some(then)),
            (Access::Superseded, S::IndexDamaged, Some(INDEX_WAS)),
            // None of its files can be copied.
            (refused(), S::NoDamageRecorded, None),
            (refused(), S::Unread, None),
            (refused(), S::DamageRecorded, Some(RECORDED)),
            (refused(), S::DamageFound, None),
            (refused(), S::IndexDamaged, Some(INDEX)),
        ] {
            let is = disk(access, state, false).state_text(true, false);
            assert_eq!(is.as_deref(), want, "{state:?}");
        }
        let mut both = disk(refused(), S::DamageFound, false);
        both.recorded = true;
        assert_eq!(both.state_text(true, false).as_deref(), Some(RECORDED));
        for (access, is) in [
            (Access::Locked, true),
            (refused(), true),
            (gone(), false),
            (Access::Closed, false),
            (Access::Superseded, false),
        ] {
            let of = disk(access, S::NoDamageRecorded, true);
            assert_eq!(of.note(), is.then_some(CUT_OFF), "{:?}", of.access);
        }
    }

    #[test]
    fn that_nothing_was_found_is_said_only_while_that_is_so() {
        let recorded = disk(Access::Open, DiskState::DamageRecorded, false);
        let text = |change: &dyn Fn(&mut Disk)| {
            let mut disk = recorded.clone();
            change(&mut disk);
            (
                disk.state_text(true, false).unwrap(),
                disk.index_text(true).unwrap(),
            )
        };
        let nothing = format!("{RECORDED} {NOTHING}");
        assert_eq!(text(&|_| ()), (nothing.clone(), nothing.clone()));
        // Nor once the engine stopped, as nothing is read any more.
        let stopped = recorded.lines(true);
        assert_eq!(stopped[1..], [RECORDED], "{stopped:?}");
        assert_eq!(recorded.lines(false)[1..], [nothing.as_str()]);
        let cut = format!("{RECORDED} {CUT_OFF}");
        assert_eq!(text(&|disk| disk.cut_off = true), (RECORDED.into(), cut));
        let of = |edit: fn(&mut Counts)| {
            move |disk: &mut Disk| {
                let mut counts = Counts::default();
                edit(&mut counts);
                disk.listed = listed(0, 0, None).map(|listed| Listed { counts, ..listed });
            }
        };
        assert_eq!(text(&of(|_| ())), (nothing.clone(), nothing));
        const ONE: Count = Count {
            met: 1,
            more: false,
        };
        for edit in [
            of(|counts| counts.damaged = ONE),
            of(|counts| counts.unread = ONE),
            of(|counts| counts.folders = ONE),
        ] {
            assert_eq!(text(&edit), (RECORDED.into(), RECORDED.into()));
        }
        let unread = text(&|disk| disk.unread = Unread::Data);
        assert_eq!(
            unread,
            (format!("{RECORDED} {DATA_UNREAD}"), RECORDED.into())
        );
        let both = format!("{RECORDED} {PART_UNREAD}");
        assert_eq!(
            text(&|disk| disk.unread = Unread::Index),
            (both.clone(), both)
        );
        // What was found takes its place, but above the folders only what is of the index.
        let found = text(&|disk| disk.state = DiskState::DamageFound);
        assert_eq!(found, (FOUND.into(), RECORDED.into()));
        let index = text(&|disk| disk.state = DiskState::IndexDamaged);
        assert_eq!(index, (format!("{INDEX} {ADVICE}"), INDEX.into()));
        // A file opened that could not be checked: the damage is in the index.
        let (state, folders) = text(&|disk| disk.listed = listed(0, 1, None));
        assert!(
            state.starts_with(INDEX) && !state.contains(RECORDED),
            "{state}"
        );
        assert_eq!(folders, INDEX);
    }

    #[test]
    fn above_a_folder_only_what_is_known_of_the_index_since_the_open_is_said() {
        for state in STATES {
            let is = disk(Access::Open, state, true).index_text(true);
            let want = match state {
                DiskState::DamageRecorded => format!("{RECORDED} {CUT_OFF}"),
                DiskState::IndexDamaged => format!("{INDEX} {CUT_OFF}"),
                _ => CUT_OFF.into(),
            };
            assert_eq!(is, Some(want), "{state:?}");
            let is = disk(Access::Open, state, false).index_text(true);
            let want = match state {
                DiskState::DamageRecorded => Some(format!("{RECORDED} {NOTHING}")),
                DiskState::IndexDamaged => Some(INDEX.into()),
                _ => None,
            };
            assert_eq!(is, want, "{state:?}");
        }
        let mut before = disk(Access::Open, DiskState::NoDamageRecorded, false);
        before.listed = listed(0, 1, Some(DiskState::IndexDamaged));
        assert_eq!(before.index_text(true), None, "nothing met since a replug");
    }

    #[test]
    fn files_may_be_missing_if_a_list_of_names_or_files_is_concerned() {
        let names = |damaged, unread| {
            listed(0, 0, None).map(|mut listed| {
                (listed.counts.names, listed.counts.names_unread) = (damaged, unread);
                listed
            })
        };
        let missing = |text: &str| text.replace("ed.", "ed, and files may be missing.");
        let mut damaged = disk(Access::Open, DiskState::IndexDamaged, false);
        let mut unread = disk(Access::Open, DiskState::Unread, false);
        unread.unread = Unread::Index;
        let part = "Part of this disk could not be read";
        for (of_damage, of_unread) in [(false, false), (true, false), (false, true)] {
            damaged.listed = names(of_damage, of_unread);
            let is = damaged.index_text(true).unwrap();
            let want = if of_damage {
                missing(INDEX)
            } else {
                INDEX.into()
            };
            assert_eq!(is, want);
            assert_eq!(
                damaged.state_text(true, false),
                Some(format!("{want} {ADVICE}"))
            );
            unread.listed = names(of_damage, of_unread);
            let ends = if of_unread {
                ", and files may be missing."
            } else {
                "."
            };
            let want = Some(format!("{part}{ends}"));
            assert_eq!(unread.index_text(true), want);
            assert_eq!(unread.state_text(true, false), want);
        }
        // A failed read beside damage of the index: both, and once that files may be missing.
        let unread_part = format!("{part}.");
        for (of_damage, of_unread) in [(false, false), (true, false), (false, true), (true, true)] {
            let mut is = damaged.clone();
            is.unread = Unread::Index;
            is.listed = names(of_damage, of_unread);
            let of_index = if of_damage {
                missing(INDEX)
            } else {
                INDEX.into()
            };
            let of_part = if of_unread && !of_damage {
                format!("{part}, and files may be missing.")
            } else {
                unread_part.clone()
            };
            let both = format!("{of_index} {of_part}");
            assert_eq!(is.index_text(true), Some(both.clone()));
            assert_eq!(is.state_text(true, false), Some(format!("{both} {ADVICE}")));
            let once = format!("{INDEX} {unread_part}");
            assert_eq!(is.index_text(false), Some(once), "said of the folder");
            // Not of a disk that is not there, nor of the data of files.
            is.access = Access::Closed;
            let gone = is.state_text(true, false).unwrap();
            assert!(!gone.contains(part), "{gone}");
            is.access = Access::Open;
            is.unread = Unread::Data;
            assert_eq!(is.index_text(true), Some(of_index));
        }
        // A failed read beside changes that are lost: both.
        unread.cut_off = true;
        let both = format!("{PART_UNREAD} {CUT_OFF}");
        unread.listed = None;
        assert_eq!(unread.index_text(true), Some(both));
        unread.cut_off = false;
        // Damage only in the data of files, and a part of the index not read.
        unread.state = DiskState::DamageFound;
        unread.listed = None;
        assert_eq!(
            unread.state_text(true, false),
            Some(format!("{FOUND} {PART_UNREAD}"))
        );
        unread.unread = Unread::Data;
        assert_eq!(unread.state_text(true, false).as_deref(), Some(FOUND));
    }

    fn listed(damaged: u64, unverified: u64, earlier: Option<DiskState>) -> Option<Listed> {
        let count = |met| Count { met, more: false };
        let counts = Counts {
            damaged: count(damaged),
            unverified: count(unverified),
            ..Counts::default()
        };
        Some(Listed {
            list: 1,
            counts,
            changed: 0,
            earlier,
        })
    }

    #[test]
    fn a_disk_with_a_list_says_what_opened_and_what_was_lost_each_on_a_line() {
        // Its index is damaged, also if the disk was not asked yet.
        for state in [DiskState::NoDamageRecorded, DiskState::IndexDamaged] {
            let mut is = disk(Access::Open, state, false);
            is.listed = listed(2, 30_000, None);
            let opened =
                format!("{INDEX} 30000 files were opened that could not be checked. {ADVICE}");
            assert_eq!(after_the_first(&is), [opened, "2 files damaged.".into()]);
            assert_eq!(
                is.state_text(false, false),
                Some(format!("{INDEX} {ADVICE}"))
            );
            assert_eq!(is.weight(), DiskState::IndexDamaged);
        }
        let mut is = disk(Access::Open, DiskState::DamageFound, false);
        is.listed = listed(0, 0, None);
        assert_eq!(is.lines(false).len(), 2, "an empty list says nothing");
    }

    #[test]
    fn damage_met_before_a_replug_is_still_said() {
        let mut is = disk(Access::Open, DiskState::NoDamageRecorded, false);
        for state in [DiskState::DamageFound, DiskState::IndexDamaged] {
            is.listed = listed(1, 0, Some(state));
            assert_eq!(is.known(), state);
            let mut want = vec!["1 file damaged.".to_string()];
            // With their number it is not said once more that files are damaged.
            if state == DiskState::IndexDamaged {
                want.insert(0, said(state, false).unwrap());
            }
            assert_eq!(after_the_first(&is), want);
        }
    }

    const NO_DISK: &str = "No bcachefs disk is open. Plug in the stick, then open this app. When Android asks, allow \
        access.";

    #[test]
    fn a_closed_disk_is_shown_only_if_something_was_met() {
        let closed = |state, listed| Disk {
            listed,
            ..disk(Access::Closed, state, true)
        };
        let none = NO_DISK;
        let text = |disk| {
            let snapshot = Snapshot {
                closed: vec![disk],
                ..Snapshot::default()
            };
            snapshot.text()
        };
        for state in [DiskState::NoDamageRecorded, DiskState::Unread] {
            assert_eq!(text(closed(state, listed(0, 0, None))), none);
        }
        assert_eq!(
            text(closed(DiskState::Unread, listed(0, 3, None))),
            format!(
                "{none}\nt (id) on d: closed\n{INDEX_WAS} 3 files were opened that could not be checked. {ADVICE}"
            )
        );
        assert_eq!(
            text(closed(DiskState::DamageFound, listed(0, 0, None))),
            format!("{none}\nt (id) on d: closed\n{WAS_FOUND}")
        );
    }

    #[test]
    fn a_disk_in_a_partition_has_its_place_and_what_is_said_of_the_others_while_it_is_there() {
        let mut is = disk(Access::Open, DiskState::NoDamageRecorded, false);
        is.partition = Some(2);
        is.remarks = vec![
            Remark {
                text: texts::TABLE_MAYBE_OLD.into(),
                is_warning: true,
            },
            Remark {
                text: "Partition 3 has bcachefs too.".into(),
                is_warning: false,
            },
        ];
        let lines = is.lines(false);
        assert_eq!(lines[0], "t (id) on d, partition 2: open, read-only");
        assert_eq!(
            lines[1..],
            [texts::TABLE_MAYBE_OLD, "Partition 3 has bcachefs too."]
        );
        is.access = Access::Closed;
        assert_eq!(is.lines(false).len(), 1);
    }

    #[test]
    fn an_earlier_state_is_told_as_one() {
        for state in STATES {
            let mut was = disk(Access::Superseded, state, true);
            was.listed = listed(1, 0, None);
            let mut want = vec![format!("t (id) on d: {}", texts::SUPERSEDED)];
            want.extend(match state {
                DiskState::NoDamageRecorded | DiskState::Unread => None,
                DiskState::IndexDamaged => Some(INDEX_WAS.into()),
                _ => Some("It was known to be damaged then.".into()),
            });
            want.push("1 file damaged.".into());
            assert_eq!(was.lines(false), want, "{state:?}");
        }
    }

    #[test]
    fn a_disk_that_does_not_open_again_is_told_once() {
        let mut closed = disk(Access::Closed, DiskState::DamageFound, false);
        closed.listed = listed(2, 0, Some(DiskState::DamageFound));
        let refused = Access::CannotOpen("why".into());
        let mut failed = disk(refused, DiskState::NoDamageRecorded, false);
        // As it was when the open failed: one more was met since.
        failed.listed = listed(1, 0, Some(DiskState::DamageFound));
        let text = |failed: &Disk| {
            let snapshot = Snapshot {
                closed: vec![closed.clone()],
                failures: vec![Failure::Disk(failed.clone())],
                ..Snapshot::default()
            };
            let text = snapshot.text();
            text.lines().skip(1).map(String::from).collect::<Vec<_>>()
        };
        let refused = "t (id) on d: cannot be opened: why";
        let counted = "2 files damaged.";
        assert_eq!(text(&failed), [refused, counted]);
        // Another disk, with a list of its own or none.
        failed.listed = None;
        let closed = "t (id) on d: closed";
        assert_eq!(text(&failed), [closed, counted, refused]);
    }

    #[test]
    fn a_failure_stays_as_long_as_a_disk_of_its_device_is_open() {
        let failed = |device: &str, partition| Failure::other("e", device, partition);
        let mut open = disk(Access::Open, DiskState::NoDamageRecorded, false);
        open.device = "usb:1".into();
        let mut snapshot = Snapshot {
            disks: vec![open],
            ..Snapshot::default()
        };
        let two = [failed("usb:1", Some(2)), failed("usb:1", Some(3))];
        snapshot.opened("usb:1", two.to_vec());
        assert_eq!(snapshot.failures, two);
        let others: Vec<_> = snapshot.other_failures().collect();
        let place = |number| format!("usb:1, partition {number}");
        assert_eq!(others, [("e", place(2), &[][..]), ("e", place(3), &[])]);
        // Another stick that does not open, then one that does.
        let [first, second] = two;
        let other = failed("usb:2", None);
        snapshot.opened("usb:2", vec![other.clone()]);
        assert_eq!(snapshot.failures, [first.clone(), second.clone(), other]);
        snapshot.opened("usb:3", Vec::new());
        assert_eq!(snapshot.failures, [first.clone(), second.clone()]);
        // A close ends those of its own device only.
        snapshot.no_failures_of("usb:3");
        assert_eq!(snapshot.failures, [first, second]);
        let mut closed = snapshot.clone();
        closed.no_failures_of("usb:1");
        assert_eq!(closed.failures, []);
        snapshot.disks[0].access = Access::Gone("why".into());
        snapshot.opened("usb:3", Vec::new());
        assert_eq!(snapshot.failures, []);
    }

    #[test]
    fn a_reason_does_not_begin_with_its_place() {
        for (error, partition, is) in [
            ("usb:1: e", None, "e"),
            ("usb:1, partition 2: e", Some(2), "e"),
            ("usb:1, partition 3: e", Some(2), "usb:1, partition 3: e"),
            ("e", Some(2), "e"),
        ] {
            let Failure::Other { why, .. } = Failure::other(error, "usb:1", partition) else {
                panic!("{error}");
            };
            assert_eq!(why, is);
        }
    }

    #[test]
    fn the_text_has_every_part() {
        let mut snapshot = Snapshot::default();
        let none = NO_DISK;
        assert_eq!(snapshot.text(), none);
        snapshot.failures = vec![Failure::other("usb:1: e", "usb:1", None)];
        assert_eq!(snapshot.text(), format!("{none}\nLast failure: e (usb:1)"));
        snapshot.opening.push("usb:1".into());
        assert_eq!(
            snapshot.text(),
            "Opening usb:1 ...\nLast failure: e (usb:1)"
        );
        snapshot.failures = vec![Failure::Disk(disk(
            Access::CannotOpen("why".into()),
            DiskState::DamageRecorded,
            false,
        ))];
        snapshot
            .disks
            .push(disk(Access::Open, DiskState::NoDamageRecorded, false));
        snapshot.stopped = Some("restart the app".into());
        let text = snapshot.text();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 5, "{text}");
        assert_eq!(lines[0], "restart the app");
        assert_eq!(
            lines[2],
            "t (id) on d: cannot be read until the app starts again"
        );
        assert_eq!(lines[3], "t (id) on d: cannot be opened: why");
    }
}
