// SPDX-License-Identifier: GPL-2.0-only
//! The files and folders of each disk that were refused or not completely read (docs/agents/plan-damage.md,
//! section 6), or opened though they cannot be verified (decision of 2026-12-29), kept until the process ends. Never the
//! whole truth: what no app asked for is not in it.
//! What it holds is bounded, as the names and their number are the disk's; the bounds and what is
//! counted beyond them: docs/agents/choices.md, 2026-12-24 (damage-d4).

use std::cmp::Reverse;
use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use abfs_android_glue::{Priority, log};
use abfs_fs_read::{Cause, Doubt, DoubtKind, SubvolInum, Super};
use abfs_ui::texts;

use crate::error::{AppError, Kind};
use crate::id::uuid_text;
use crate::state::{Access, Disk, DiskState};

/// The most files and folders a list holds, and how many of these places only what is
/// [`Entry::serious`] gets.
const ENTRIES_MAX: usize = 100_000;
const ENTRIES_RESERVED: usize = 25_000;
/// The same for the bytes of all paths of a list: an entry beyond them has none.
const PATHS_MAX: usize = 4 << 20;
const PATHS_RESERVED: usize = 1 << 20;
/// The most lists kept of disks that are closed.
const CLOSED_MAX: usize = 8;

/// What an entry is of, in the order of the list: what was lost, then what was only skipped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum What {
    /// Listed without some of its entries, or not at all.
    Folder,
    /// Not opened, or a read of it failed, or opened though it cannot be verified.
    File,
}

/// A file or folder that was refused, not completely read or not verified.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub inum: SubvolInum,
    pub what: What,
    /// From the root on if it begins with `/`; else what is above it is not known. As the disk has
    /// it, so it may hold any character. None: not known, or no room for it.
    pub path: Option<String>,
    /// Why, the worst met: of it [`Entry::doubt`] says what it is counted as.
    pub kind: Kind,
    pub cause: Cause,
    /// What is known of its disk by it: files may be missing ([`AppError::names`]).
    pub names: bool,
    /// What a rescue read did not get of it; None: not known.
    pub missing: Option<Missing>,
}

/// How much of a file is missing: given as zeroes, or gone without a trace of where.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Missing {
    pub bytes: u64,
    /// At least so many: the file was not read to its end, or not all could be told.
    pub more: bool,
    /// It was read to its end. Then @bytes can be 0 also with @more: nothing is known of them.
    pub whole: bool,
}

impl Missing {
    /// What is known after @new, @old being known before: the larger number, also after a read with fewer gaps, as
    /// the copy that somebody kept may be the earlier one. Of equal ones that of a whole read,
    /// and of two such the one that says less.
    fn known(old: Option<Missing>, new: Option<Missing>) -> Option<Missing> {
        old.into_iter()
            .chain(new)
            .max_by_key(|missing| (missing.bytes, missing.whole, missing.more))
    }
}

impl Entry {
    /// @inum at @path, for the failure @e.
    pub(crate) fn new(what: What, inum: SubvolInum, path: Option<String>, e: &AppError) -> Entry {
        Entry {
            inum,
            what,
            path,
            kind: e.kind,
            cause: e.cause,
            names: e.names,
            missing: None,
        }
    }

    /// Any failure that says nothing of the disk's content is [`DoubtKind::Unread`]: not damage.
    pub fn doubt(&self) -> DoubtKind {
        match self.kind {
            Kind::Damaged => DoubtKind::Damaged,
            Kind::Unverified => DoubtKind::Unverified,
            _ => DoubtKind::Unread,
        }
    }

    /// Whether a folder's list or the list of files is damaged, as far as this one says.
    fn says_names(&self) -> bool {
        self.names || self.what == What::Folder && self.doubt() != DoubtKind::Unread
    }

    fn serious(&self) -> bool {
        self.what == What::Folder || self.doubt() != DoubtKind::Unverified
    }

    fn path_len(&self) -> usize {
        self.path.as_ref().map_or(0, String::len)
    }
}

/// How many were met so far.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Count {
    pub met: u64,
    /// There were others, not counted: see [`Count::least`].
    pub more: bool,
}

impl Count {
    pub(crate) fn any(self) -> bool {
        self.met != 0 || self.more
    }

    /// How many there were at least: never none if some were not counted.
    pub fn least(self) -> u64 {
        self.met.max(self.more.into())
    }

    /// It with what it is @of.
    fn text(self, of: texts::Counted) -> Option<String> {
        self.any()
            .then(|| texts::count(self.least(), self.more, of))
    }
}

/// How many of each kind, each file and folder in one of them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    pub damaged: Count,
    /// Files that were opened though they cannot be verified.
    pub unverified: Count,
    /// Files that could not be read for a reason that is no damage.
    pub unread: Count,
    pub folders: Count,
    /// A folder's list or the list of files is damaged, so files may be missing.
    pub names: bool,
    /// The same of a folder's list that could not be read.
    pub names_unread: bool,
}

impl Counts {
    pub fn any(&self) -> bool {
        [self.damaged, self.unverified, self.unread, self.folders]
            .into_iter()
            .any(Count::any)
    }

    /// Whether files are damaged or were not read, so that there is something to rescue.
    pub(crate) fn has_rescuable(&self) -> bool {
        self.damaged.any() || self.unread.any()
    }

    /// Whether there were others, not counted and not in the list.
    pub fn more(&self) -> bool {
        [self.damaged, self.unverified, self.unread, self.folders]
            .into_iter()
            .any(|count| count.more)
    }

    fn of(&mut self, entry: &Entry) -> &mut Count {
        match (entry.what, entry.doubt()) {
            (What::Folder, _) => &mut self.folders,
            (What::File, DoubtKind::Damaged) => &mut self.damaged,
            (What::File, DoubtKind::Unverified) => &mut self.unverified,
            (What::File, DoubtKind::Unread) => &mut self.unread,
        }
    }

    /// Those met, each kind for itself, in the order of the list.
    pub fn parts(&self) -> Vec<String> {
        let mut parts = self.lost();
        parts.extend(self.unverified.text(texts::UNVERIFIED));
        parts
    }

    /// The same without the files that were opened, of which [`Self::opened`] tells.
    pub fn lost(&self) -> Vec<String> {
        [
            self.damaged.text(texts::DAMAGED),
            self.unread.text(texts::NOT_READ),
            self.folders.text(texts::FOLDERS),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    /// That files were opened that could not be checked, if some were; @was: of a disk that is not there any more.
    pub fn opened(&self, was: bool) -> Option<String> {
        let Count { more, .. } = self.unverified;
        let opened = || texts::opened_unchecked(was, self.unverified.least(), more, self.names);
        self.unverified.any().then(opened)
    }

    /// [`Self::lost`] in one line; None if there is nothing, which says nothing of the disk.
    pub fn line(&self) -> Option<String> {
        let parts = self.lost();
        (!parts.is_empty()).then(|| texts::counted(&parts))
    }
}

/// What a disk's list says, beside the disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Listed {
    /// Names the list in this process, for [`crate::api::losses`].
    pub list: u64,
    pub counts: Counts,
    /// Another number whenever anything in the list is another, its counts or an entry.
    pub changed: u64,
    /// The damage known of the same disk when it was closed before.
    pub earlier: Option<DiskState>,
}

/// A part of a list, in the order of [`Losses::entries`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Part {
    pub counts: Counts,
    /// How many entries the whole list has.
    pub total: usize,
    /// The place of the first of these in it.
    pub first: usize,
    pub entries: Vec<Entry>,
}

/// A copy of a list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Losses {
    pub counts: Counts,
    /// What was lost, folders and then rescued files with gaps; then what was skipped, the worst first, then as
    /// it was met. Fewer than the counts say if one has [`Count::more`].
    pub entries: Vec<Entry>,
}

/// A disk as one writer left it. A copy of its bytes has the same, until one of them is written to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Key {
    internal_uuid: [u8; 16],
    uuid: [u8; 16],
    seq: u64,
}

impl Key {
    pub(crate) fn of(said: &Super) -> Key {
        Key {
            internal_uuid: said.internal_uuid,
            uuid: said.uuid,
            seq: said.seq,
        }
    }

    /// Whether @self is the disk of @newer before that was written.
    fn is_before(&self, newer: &Key) -> bool {
        let seq = newer.seq;
        self.seq < seq && Key { seq, ..*self } == *newer
    }
}

/// The list of one disk as one writer left it: a disk written since has another @key, so another list.
struct List {
    id: u64,
    key: Key,
    /// The same disk was seen as it was left by a later writer.
    superseded: bool,
    /// As it was when it was closed last; None while it is open.
    closed: Option<Disk>,
    earlier: Option<DiskState>,
    /// Each with its number in the order they were met.
    entries: HashMap<SubvolInum, (u64, Entry)>,
    counts: Counts,
    /// How often it changed.
    changed: u64,
    path_bytes: usize,
}

impl List {
    /// Whether it is that of the disk @key, closed.
    fn is_closed(&self, key: &Key) -> bool {
        self.key == *key && self.closed.is_some()
    }

    /// Whether @more fits beside @used in @max, of which only what is @serious gets the last @reserved.
    fn fits(used: usize, more: usize, max: usize, reserved: usize, serious: bool) -> bool {
        used + more <= if serious { max } else { max - reserved }
    }

    /// A folder's list or the list of files is known to be damaged, by what is no loss itself.
    fn files_may_be_missing(&mut self) {
        self.changed += u64::from(!self.counts.names);
        self.counts.names = true;
    }

    /// @found noted: once for each file and folder, by the worst that was met.
    fn add(&mut self, mut found: Entry) {
        let names = (self.counts.names, self.counts.names_unread);
        self.counts.names |= found.says_names();
        self.counts.names_unread |=
            found.what == What::Folder && found.doubt() == DoubtKind::Unread;
        self.changed += u64::from(names != (self.counts.names, self.counts.names_unread));
        let old = self.entries.get(&found.inum);
        let mut old_path = None;
        if old.is_none()
            && !Self::fits(
                self.entries.len(),
                1,
                ENTRIES_MAX,
                ENTRIES_RESERVED,
                found.serious(),
            )
        {
            let more = &mut self.counts.of(&found).more;
            self.changed += u64::from(!*more);
            *more = true;
            return;
        }
        let mut met = self.entries.len() as u64;
        if let Some((nr, old)) = old {
            met = *nr;
            self.counts.of(old).met -= 1;
            self.path_bytes -= old.path_len();
            old_path = old.path.clone();
            found.missing = Missing::known(old.missing, found.missing);
            found.names |= old.names;
            if old.doubt() >= found.doubt() {
                (found.kind, found.cause) = (old.kind, old.cause);
            }
        }
        // The one it had has its room already.
        found.path = match old_path {
            Some(path) if path.starts_with('/') => Some(path),
            old_path => {
                let (used, serious) = (self.path_bytes, found.serious());
                let new = found.path.take().filter(|path| {
                    Self::fits(used, path.len(), PATHS_MAX, PATHS_RESERVED, serious)
                });
                new.or(old_path)
            }
        };
        self.path_bytes += found.path_len();
        self.counts.of(&found).met += 1;
        let old = self.entries.get(&found.inum);
        let same = old.is_some_and(|(_, old)| *old == found);
        self.changed += u64::from(!same);
        self.entries.insert(found.inum, (met, found));
    }

    fn listed(&self) -> Listed {
        Listed {
            list: self.id,
            counts: self.counts,
            changed: self.changed,
            earlier: self.earlier,
        }
    }

    /// What the entries are ordered by.
    fn place((met, entry): &&(u64, Entry)) -> (What, Reverse<bool>, Reverse<DoubtKind>, u64) {
        let has_gaps = entry.missing.is_some_and(|missing| missing.bytes > 0);
        (entry.what, Reverse(has_gaps), Reverse(entry.doubt()), *met)
    }

    /// At most @most entries from @first on, or from the start if there is none at @first. Only these are
    /// sorted and copied.
    fn part(&self, first: usize, most: usize) -> Part {
        let mut entries: Vec<&(u64, Entry)> = self.entries.values().collect();
        let total = entries.len();
        let first = if first < total { first } else { 0 };
        if first > 0 {
            entries.select_nth_unstable_by_key(first, Self::place);
        }
        let mut entries = entries.split_off(first);
        if most < entries.len() {
            entries.select_nth_unstable_by_key(most, Self::place);
            entries.truncate(most);
        }
        entries.sort_unstable_by_key(Self::place);
        Part {
            counts: self.counts,
            total,
            first,
            entries: entries.into_iter().map(|(_, e)| e.clone()).collect(),
        }
    }

    fn copy(&self) -> Losses {
        let mut entries: Vec<&(u64, Entry)> = self.entries.values().collect();
        entries.sort_unstable_by_key(Self::place);
        Losses {
            counts: self.counts,
            entries: entries.into_iter().map(|(_, e)| e.clone()).collect(),
        }
    }
}

/// The list of every disk opened since the process began, as far as [`CLOSED_MAX`] allows.
#[derive(Default)]
pub(crate) struct Lists {
    /// Those closed in the order they were closed.
    lists: Vec<List>,
    last_id: u64,
}

/// @lists for a moment: never over a call of the engine.
pub(crate) fn locked(lists: &Mutex<Lists>) -> MutexGuard<'_, Lists> {
    lists.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Lists {
    /// The list of the disk @key, now open: the one it had before if nobody wrote to it since, else a
    /// new one. One that is open is another disk's, a copy.
    pub(crate) fn begin(&mut self, key: Key) -> u64 {
        self.supersede(&key);
        if let Some(list) = self.lists.iter_mut().find(|l| l.is_closed(&key)) {
            list.closed = None;
            return list.id;
        }
        self.last_id += 1;
        self.lists.push(List {
            id: self.last_id,
            key,
            superseded: self.lists.iter().any(|l| key.is_before(&l.key)),
            closed: None,
            earlier: None,
            entries: HashMap::new(),
            counts: Counts::default(),
            changed: 0,
            path_bytes: 0,
        });
        self.last_id
    }

    /// The disk @key seen: the lists it had before it was written are those of an earlier state.
    fn supersede(&mut self, key: &Key) {
        for list in self.lists.iter_mut().filter(|l| l.key.is_before(key)) {
            list.superseded = true;
        }
    }

    /// The disk @key seen but not opened: what the list says that it had when it was closed.
    pub(crate) fn refused(&mut self, key: Key) -> Option<Listed> {
        self.supersede(&key);
        let list = self.lists.iter().find(|l| l.is_closed(&key));
        list.map(List::listed)
    }

    fn get(&self, id: u64) -> Option<&List> {
        self.lists.iter().find(|l| l.id == id)
    }

    /// @found in the list @id, also after its disk was closed. A list no longer kept takes nothing.
    pub(crate) fn add(&mut self, id: u64, found: Entry) {
        if let Some(list) = self.lists.iter_mut().find(|l| l.id == id) {
            list.add(found);
        }
    }

    /// [`List::files_may_be_missing`] of the list @id.
    pub(crate) fn files_may_be_missing(&mut self, id: u64) {
        if let Some(list) = self.lists.iter_mut().find(|l| l.id == id) {
            list.files_may_be_missing();
        }
    }

    /// What the list @id says of the file @inum; None if nothing, or only that its disk was gone.
    pub(crate) fn met(&self, id: u64, inum: SubvolInum) -> Option<Doubt> {
        let (_, entry) = self.get(id)?.entries.get(&inum)?;
        let of_file = entry.what == What::File && entry.kind != Kind::Gone;
        of_file.then(|| Doubt::new(entry.doubt(), "it is in the list"))
    }

    pub(crate) fn listed(&self, id: u64) -> Option<Listed> {
        self.get(id).map(List::listed)
    }

    pub(crate) fn losses(&self, id: u64) -> Option<Losses> {
        self.get(id).map(List::copy)
    }

    pub(crate) fn part(&self, id: u64, first: usize, most: usize) -> Option<Part> {
        self.get(id).map(|list| list.part(first, most))
    }

    /// The disk of the list @id closed, @disk being the last known of it.
    pub(crate) fn close(&mut self, id: u64, disk: Disk) {
        let Some(at) = self.lists.iter().position(|l| l.id == id) else {
            return;
        };
        let mut list = self.lists.remove(at);
        let damage = Some(disk.state).filter(|s| s.is_damage());
        list.earlier = list.earlier.max(damage);
        list.closed = Some(disk);
        self.lists.push(list);
        self.trim();
    }

    /// The lists of closed disks over [`CLOSED_MAX`] dropped: first one that says nothing, then the
    /// one closed first.
    fn trim(&mut self) {
        let closed = |l: &List| l.closed.is_some();
        while self.lists.iter().filter(|l| closed(l)).count() > CLOSED_MAX {
            let empty = |l: &List| closed(l) && !l.counts.any() && l.earlier.is_none();
            let at = self.lists.iter().position(empty);
            let Some(at) = at.or_else(|| self.lists.iter().position(closed)) else {
                return;
            };
            let dropped = self.lists.remove(at);
            if dropped.counts.any() {
                let root = uuid_text(&dropped.key.uuid);
                log(
                    Priority::Warn,
                    &format!("{root}: its list of losses is no longer kept"),
                );
            }
        }
    }

    /// The disks that were closed and not opened again, each as it was then, with its list as it is now;
    /// [`Access::Superseded`] if the disk was seen since as a later writer left it.
    pub(crate) fn closed(&self) -> Vec<Disk> {
        let closed = self.lists.iter().filter_map(|list| {
            let mut disk = list.closed.clone()?;
            disk.listed = Some(list.listed());
            if list.superseded {
                disk.access = Access::Superseded;
            }
            Some(disk)
        });
        closed.collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(inum: u64, kind: Kind) -> Entry {
        let e = AppError::new(kind, "failed");
        let path = Some(format!("/f{inum}"));
        Entry::new(What::File, SubvolInum { subvol: 1, inum }, path, &e)
    }

    fn folder(inum: u64, kind: Kind) -> Entry {
        Entry {
            what: What::Folder,
            ..entry(inum, kind)
        }
    }

    fn disk(state: DiskState) -> Disk {
        Disk {
            root_id: "id".into(),
            title: "t".into(),
            device: "d".into(),
            size: 0,
            access: Access::Closed,
            state,
            recorded: false,
            unread: Default::default(),
            cut_off: false,
            partition: None,
            remarks: Vec::new(),
            listed: None,
        }
    }

    /// The disk @n written @seq times. All have one UUID for the user, as test images do.
    fn key(n: u8, seq: u64) -> Key {
        Key {
            internal_uuid: [n; 16],
            uuid: [7; 16],
            seq,
        }
    }

    /// Lists with one of the disk 1, open, and its number.
    fn one() -> (Lists, u64) {
        let mut lists = Lists::default();
        let id = lists.begin(key(1, 5));
        (lists, id)
    }

    fn met(counts: &Counts) -> [u64; 4] {
        [
            counts.damaged,
            counts.unverified,
            counts.unread,
            counts.folders,
        ]
        .map(|c| c.met)
    }

    #[test]
    fn each_kind_is_counted_apart_and_only_damage_as_damaged() {
        let (mut lists, id) = one();
        assert_eq!(lists.listed(id).unwrap().counts.line(), None);
        for (inum, kind, counts) in [
            (1, Kind::Unverified, [0, 1, 0, 0]),
            (2, Kind::Damaged, [1, 1, 0, 0]),
            (3, Kind::Gone, [1, 1, 1, 0]),
            (4, Kind::Timeout, [1, 1, 2, 0]),
            (5, Kind::Io, [1, 1, 3, 0]),
            (6, Kind::Unread, [1, 1, 4, 0]),
            (7, Kind::Refused, [1, 1, 5, 0]),
            (8, Kind::Internal, [1, 1, 6, 0]),
        ] {
            lists.add(id, entry(inum, kind));
            let is = lists.listed(id).unwrap().counts;
            assert_eq!(met(&is), counts, "{kind:?}");
        }
        lists.add(id, folder(9, Kind::Damaged));
        let losses = lists.losses(id).unwrap();
        assert_eq!(met(&losses.counts), [1, 1, 6, 1], "a folder is no file");
        assert_eq!(
            losses.counts.line().unwrap(),
            "1 file damaged, 6 files not completely read, 1 folder not completely read."
        );
        // The list has the files that opened too, after what was lost.
        let parts = losses.counts.parts();
        assert_eq!(parts[..3], losses.counts.lost());
        assert_eq!(parts[3..], ["1 file could not be checked"]);
        assert!(losses.entries.iter().all(|e| e.missing.is_none()));
    }

    #[test]
    fn what_was_lost_comes_first_then_the_worst() {
        let (mut lists, id) = one();
        for e in [
            entry(1, Kind::Io),
            entry(2, Kind::Unverified),
            entry(3, Kind::Damaged),
            folder(4, Kind::Unread),
            entry(5, Kind::Damaged),
            folder(6, Kind::Damaged),
        ] {
            lists.add(id, e);
        }
        let entries = lists.losses(id).unwrap().entries;
        let order: Vec<u64> = entries.iter().map(|e| e.inum.inum).collect();
        assert_eq!(order, [6, 4, 3, 5, 1, 2]);
    }

    #[test]
    fn a_rescued_file_with_gaps_comes_before_what_was_skipped_and_keeps_its_number() {
        let (mut lists, id) = one();
        let missing = |bytes, more: bool| {
            let whole = !more;
            Some(Missing { bytes, more, whole })
        };
        // Read to its end, and still not all could be told.
        let not_told = |bytes| {
            Some(Missing {
                bytes,
                more: true,
                whole: true,
            })
        };
        lists.add(id, entry(1, Kind::Damaged));
        lists.add(id, entry(2, Kind::Unverified));
        for (found, is) in [
            (missing(0, false), missing(0, false)),
            (not_told(0), not_told(0)),
            (missing(0, false), not_told(0)),
            (missing(5, true), missing(5, true)),
            (missing(3, true), missing(5, true)),
            (None, missing(5, true)),
            (missing(4, false), missing(5, true)),
            (missing(5, false), missing(5, false)),
            (missing(5, true), missing(5, false)),
            (missing(9, true), missing(9, true)),
            (missing(0, false), missing(9, true)),
            (missing(12, false), missing(12, false)),
            (not_told(12), not_told(12)),
            (missing(12, false), not_told(12)),
        ] {
            let rescued = Entry {
                missing: found,
                ..entry(2, Kind::Unverified)
            };
            lists.add(id, rescued);
            let entries = lists.losses(id).unwrap().entries;
            let of = entries.iter().find(|e| e.inum.inum == 2).unwrap();
            assert_eq!(of.missing, is, "{found:?}");
        }
        lists.add(id, folder(3, Kind::Unread));
        let order: Vec<u64> = lists
            .losses(id)
            .unwrap()
            .entries
            .iter()
            .map(|e| e.inum.inum)
            .collect();
        assert_eq!(order, [3, 2, 1]);
    }

    #[test]
    fn what_a_list_says_of_a_file_is_not_that_its_disk_was_gone() {
        let (mut lists, id) = one();
        for (inum, kind, is) in [
            (1, Kind::Damaged, Some(DoubtKind::Damaged)),
            (2, Kind::Unverified, Some(DoubtKind::Unverified)),
            (3, Kind::Io, Some(DoubtKind::Unread)),
            (4, Kind::Gone, None),
        ] {
            lists.add(id, entry(inum, kind));
            let of = |list, inum| lists.met(list, SubvolInum { subvol: 1, inum });
            assert_eq!(of(id, inum).map(|d| d.kind), is, "{kind:?}");
            assert_eq!(of(id, 9), None, "not in it");
            assert_eq!(of(id + 1, inum), None, "no such list");
        }
        lists.add(id, folder(5, Kind::Damaged));
        assert_eq!(lists.met(id, SubvolInum { subvol: 1, inum: 5 }), None);
    }

    #[test]
    fn a_part_is_the_same_piece_of_the_whole_list() {
        let (mut lists, id) = one();
        let empty = lists.part(id, 7, 10).unwrap();
        assert_eq!((empty.total, empty.first, empty.entries.len()), (0, 0, 0));
        for inum in 1..=100 {
            let kind = [Kind::Io, Kind::Unverified, Kind::Damaged][inum as usize % 3];
            lists.add(id, entry(inum, kind));
            lists.add(id, folder(1000 + inum, kind));
        }
        let whole = lists.losses(id).unwrap();
        for (first, most) in [(0, 10), (10, 10), (195, 10), (0, 500), (199, 1), (50, 150)] {
            let part = lists.part(id, first, most).unwrap();
            assert_eq!((part.counts, part.total), (whole.counts, 200));
            assert_eq!(part.first, first);
            let end = (first + most).min(200);
            assert_eq!(part.entries, whole.entries[first..end], "{first}, {most}");
        }
        let beyond = lists.part(id, 200, 10).unwrap();
        assert_eq!(
            (beyond.first, &beyond.entries[..]),
            (0, &whole.entries[..10])
        );
        assert_eq!(lists.part(id + 1, 0, 10), None);
    }

    #[test]
    fn the_number_of_changes_grows_with_every_change_and_with_nothing_else() {
        let (mut lists, id) = one();
        let without_path = Entry {
            path: None,
            ..entry(1, Kind::Unverified)
        };
        for (found, changes) in [
            (without_path.clone(), true),
            (without_path.clone(), false),
            // The counts stay as they are: its path becomes known.
            (entry(1, Kind::Unverified), true),
            (without_path, false),
            (entry(1, Kind::Damaged), true),
            (entry(1, Kind::Damaged), false),
            (entry(2, Kind::Damaged), true),
        ] {
            let before = lists.listed(id).unwrap().changed;
            let what = format!("{found:?}");
            lists.add(id, found);
            let after = lists.listed(id).unwrap().changed;
            assert_eq!(after, before + u64::from(changes), "{what}");
        }
    }

    #[test]
    fn a_file_met_again_is_one_entry_and_the_worse_stays() {
        let (mut lists, id) = one();
        for (kind, stays, counts) in [
            (Kind::Unverified, Kind::Unverified, [0, 1, 0, 0]),
            (Kind::Unverified, Kind::Unverified, [0, 1, 0, 0]),
            (Kind::Timeout, Kind::Timeout, [0, 0, 1, 0]),
            (Kind::Io, Kind::Timeout, [0, 0, 1, 0]),
            (Kind::Unverified, Kind::Timeout, [0, 0, 1, 0]),
            (Kind::Damaged, Kind::Damaged, [1, 0, 0, 0]),
            (Kind::Unverified, Kind::Damaged, [1, 0, 0, 0]),
            (Kind::Gone, Kind::Damaged, [1, 0, 0, 0]),
        ] {
            lists.add(id, entry(1, kind));
            let losses = lists.losses(id).unwrap();
            assert_eq!(losses.entries.len(), 1, "{kind:?}");
            assert_eq!(losses.entries[0].kind, stays, "{kind:?}");
            assert_eq!(met(&losses.counts), counts, "{kind:?}");
        }
        assert_eq!(
            lists.losses(id).unwrap().entries[0].cause,
            Cause::Damaged,
            "the cause goes with the kind"
        );
    }

    #[test]
    fn only_a_folder_that_was_not_read_lets_files_be_missing_for_that() {
        for (found, names) in [
            (entry(2, Kind::Unread), (false, false)),
            (entry(2, Kind::Damaged), (false, false)),
            (folder(2, Kind::Unread), (false, true)),
            (folder(2, Kind::Damaged), (true, false)),
            (folder(2, Kind::Unverified), (true, false)),
        ] {
            let what = format!("{found:?}");
            let (mut lists, id) = one();
            lists.add(id, found);
            // Whatever else is found does not take it back.
            lists.add(id, entry(3, Kind::Unread));
            let is = lists.listed(id).unwrap().counts;
            assert_eq!((is.names, is.names_unread), names, "{what}");
        }
    }

    #[test]
    fn there_is_something_to_rescue_once_a_file_is_damaged_or_was_not_read() {
        for (found, is) in [
            (entry(1, Kind::Damaged), true),
            (entry(1, Kind::Unread), true),
            (entry(1, Kind::Unverified), false),
            (folder(9, Kind::Damaged), false),
            (folder(9, Kind::Unread), false),
        ] {
            let what = format!("{found:?}");
            let (mut lists, id) = one();
            assert!(!lists.listed(id).unwrap().counts.has_rescuable());
            lists.add(id, found);
            assert_eq!(
                lists.listed(id).unwrap().counts.has_rescuable(),
                is,
                "{what}"
            );
            // What was found stays.
            lists.add(id, entry(1, Kind::Unverified));
            assert_eq!(
                lists.listed(id).unwrap().counts.has_rescuable(),
                is,
                "{what}"
            );
        }
    }

    #[test]
    fn files_may_be_missing_once_a_list_of_names_or_files_is_known_to_be_damaged() {
        const OPENED: &str =
            "Part of the disk's index is damaged. 1 file was opened that could not be checked";
        let of_names = |inum, kind| Entry {
            names: true,
            ..entry(inum, kind)
        };
        for (found, may_be) in [
            (entry(2, Kind::Damaged), false),
            (folder(2, Kind::Unread), false),
            (folder(2, Kind::Timeout), false),
            (folder(2, Kind::Damaged), true),
            (folder(2, Kind::Unverified), true),
            (of_names(2, Kind::Damaged), true),
            // The one that was opened itself, by another way.
            (of_names(1, Kind::Unverified), true),
        ] {
            let what = format!("{found:?}");
            let (mut lists, id) = one();
            let opened = |lists: &Lists| lists.listed(id).unwrap().counts.opened(false);
            assert_eq!(opened(&lists), None);
            lists.add(id, entry(1, Kind::Unverified));
            assert_eq!(opened(&lists), Some(format!("{OPENED}.")));
            let before = lists.listed(id).unwrap().changed;
            lists.add(id, found);
            assert_ne!(lists.listed(id).unwrap().changed, before, "{what}");
            let end = if may_be {
                ", and files may be missing."
            } else {
                "."
            };
            assert_eq!(opened(&lists), Some(format!("{OPENED}{end}")), "{what}");
            // Known from then on, and another file of the same kind is one more.
            lists.add(id, entry(3, Kind::Unverified));
            lists.add(id, entry(3, Kind::Unverified));
            let two = OPENED.replace("1 file was", "2 files were");
            assert_eq!(opened(&lists), Some(format!("{two}{end}")), "{what}");
        }
        let doubt = Doubt {
            names: true,
            ..Doubt::new(DoubtKind::Unverified, "failed")
        };
        let e = AppError::of_doubt(&doubt, "failed");
        let of = Entry::new(What::File, SubvolInum { subvol: 1, inum: 2 }, None, &e);
        assert!(of.names);
    }

    #[test]
    fn the_first_whole_path_stays() {
        let (mut lists, id) = one();
        for (path, stays) in [
            (None, None),
            (Some("a/f"), Some("a/f")),
            (None, Some("a/f")),
            (Some("/x/a/f"), Some("/x/a/f")),
            (Some("/other"), Some("/x/a/f")),
        ] {
            let path = path.map(String::from);
            lists.add(
                id,
                Entry {
                    path,
                    ..entry(1, Kind::Damaged)
                },
            );
            let is = lists.losses(id).unwrap().entries.remove(0).path;
            assert_eq!(is.as_deref(), stays);
        }
        let list = lists.get(id).unwrap();
        assert_eq!(list.path_bytes, "/x/a/f".len());
    }

    #[test]
    fn beyond_the_bound_the_counts_say_at_least_and_damage_still_has_room() {
        let (mut lists, id) = one();
        let common = (ENTRIES_MAX - ENTRIES_RESERVED) as u64;
        for inum in 0..common {
            lists.add(id, entry(inum, Kind::Unverified));
        }
        let counts = |lists: &Lists| lists.listed(id).unwrap().counts;
        assert!(!counts(&lists).unverified.more, "all counted");
        lists.add(id, entry(common, Kind::Unverified));
        let is = counts(&lists);
        assert_eq!((is.unverified.met, is.unverified.more), (common, true));
        assert_eq!(
            is.opened(false).unwrap(),
            format!(
                "Part of the disk's index is damaged. At least {common} files were opened that could not be checked."
            )
        );
        assert_eq!(is.line(), None, "nothing else");
        // One that is in it already is still told when it turns out worse.
        lists.add(id, entry(0, Kind::Damaged));
        for inum in 0..ENTRIES_RESERVED as u64 {
            lists.add(id, entry(common + 1 + inum, Kind::Damaged));
        }
        let is = counts(&lists);
        assert_eq!(is.damaged.met, 1 + ENTRIES_RESERVED as u64);
        assert!(!is.damaged.more);
        assert_eq!(is.unverified.met, common - 1);
        lists.add(id, entry(u64::MAX, Kind::Damaged));
        assert!(counts(&lists).damaged.more);
        assert_eq!(lists.losses(id).unwrap().entries.len(), ENTRIES_MAX);
    }

    #[test]
    fn an_unread_file_has_room_in_a_list_full_of_unverified_ones() {
        let (mut lists, id) = one();
        let common = (ENTRIES_MAX - ENTRIES_RESERVED) as u64;
        for inum in 0..common {
            lists.add(id, entry(inum, Kind::Unverified));
        }
        for (nr, found) in [
            entry(common, Kind::Unread),
            entry(common + 1, Kind::Io),
            folder(common + 2, Kind::Unread),
        ]
        .into_iter()
        .enumerate()
        {
            lists.add(id, found);
            let entries = lists.losses(id).unwrap().entries;
            assert_eq!(entries.len() as u64, common + 1 + nr as u64);
        }
        lists.add(id, entry(common + 3, Kind::Unverified));
        let counts = lists.listed(id).unwrap().counts;
        assert_eq!((counts.unread.met, counts.unread.more), (2, false));
        assert_eq!(
            (counts.unverified.met, counts.unverified.more),
            (common, true)
        );
    }

    #[test]
    fn that_files_may_be_missing_is_known_without_an_entry() {
        let (mut lists, id) = one();
        let before = lists.listed(id).unwrap();
        lists.files_may_be_missing(id);
        let is = lists.listed(id).unwrap();
        assert!(is.counts.names && !is.counts.any());
        assert_ne!(is.changed, before.changed);
        lists.files_may_be_missing(id);
        assert_eq!(lists.listed(id).unwrap().changed, is.changed);
    }

    #[test]
    fn some_that_were_not_counted_are_never_none() {
        let (mut lists, id) = one();
        for inum in 0..ENTRIES_MAX as u64 {
            lists.add(id, folder(inum, Kind::Io));
        }
        lists.add(id, entry(u64::MAX, Kind::Damaged));
        let line = lists.listed(id).unwrap().counts.line().unwrap();
        let folders = format!("{ENTRIES_MAX} folders not completely read");
        assert_eq!(line, format!("At least 1 file damaged, {folders}."));
    }

    #[test]
    fn an_entry_keeps_the_path_it_had_when_there_is_no_room_left() {
        let (mut lists, id) = one();
        let long = |inum, kind, path: &str| Entry {
            path: Some(path.into()),
            ..entry(inum, kind)
        };
        lists.add(id, long(1, Kind::Unverified, "/a/f"));
        lists.add(id, long(2, Kind::Unverified, "a/g"));
        // Room only for what is serious, then none.
        for (inum, bytes) in [(3, PATHS_MAX - PATHS_RESERVED), (4, PATHS_RESERVED - 7)] {
            lists.add(id, long(inum, Kind::Damaged, &"/".repeat(bytes)));
            for (inum, path) in [(1, "/a/f"), (2, "/x/a/g")] {
                lists.add(id, long(inum, Kind::Unverified, path));
            }
            let entries = lists.losses(id).unwrap().entries;
            let path = |inum| {
                let e = entries.iter().find(|e| e.inum.inum == inum).unwrap();
                e.path.clone().unwrap()
            };
            assert_eq!([path(1), path(2)], ["/a/f", "a/g"]);
            let used: usize = entries.iter().map(Entry::path_len).sum();
            assert_eq!(lists.get(id).unwrap().path_bytes, used);
        }
    }

    #[test]
    fn beyond_the_room_for_paths_an_entry_is_counted_without_one() {
        let (mut lists, id) = one();
        let long = |inum, kind| Entry {
            path: Some("/".repeat(1 << 20)),
            ..entry(inum, kind)
        };
        for inum in 0..4 {
            lists.add(id, long(inum, Kind::Unverified));
        }
        lists.add(id, long(4, Kind::Damaged));
        lists.add(id, long(5, Kind::Damaged));
        let losses = lists.losses(id).unwrap();
        assert_eq!(met(&losses.counts), [2, 4, 0, 0]);
        let named = |inum| {
            let e = losses.entries.iter().find(|e| e.inum.inum == inum);
            e.unwrap().path.is_some()
        };
        assert_eq!(
            [0, 1, 2, 3, 4, 5].map(named),
            [true, true, true, false, true, false]
        );
    }

    #[test]
    fn the_same_disk_again_goes_on_with_its_list_unless_it_was_written() {
        let (mut lists, id) = one();
        lists.add(id, entry(1, Kind::Damaged));
        lists.close(id, disk(DiskState::DamageFound));
        assert_eq!(lists.begin(key(1, 5)), id);
        assert!(lists.closed().is_empty(), "open again");
        let listed = lists.listed(id).unwrap();
        assert_eq!(listed.counts.damaged.met, 1);
        assert_eq!(listed.earlier, Some(DiskState::DamageFound));
        // The damage stays known when it was not met again.
        lists.close(id, disk(DiskState::Unread));
        let earlier = lists.listed(id).unwrap().earlier;
        assert_eq!(earlier, Some(DiskState::DamageFound));

        let another = Key {
            uuid: [8; 16],
            ..key(1, 5)
        };
        for other in [key(1, 6), key(2, 5), another] {
            let other = lists.begin(other);
            assert_ne!(other, id);
            let listed = lists.listed(other).unwrap();
            assert_eq!((listed.counts.any(), listed.earlier), (false, None));
        }
        assert_eq!(lists.losses(id).unwrap().entries.len(), 1, "still there");
    }

    #[test]
    fn a_disk_written_since_leaves_its_list_as_that_of_an_earlier_state() {
        let (mut lists, id) = one();
        lists.add(id, entry(1, Kind::Damaged));
        lists.close(id, disk(DiskState::DamageFound));
        let access = |lists: &Lists| -> Vec<Access> {
            let closed = lists.closed().into_iter();
            closed.map(|disk| disk.access).collect()
        };
        // Neither another disk nor an older copy of this one says that it was written.
        for other in [key(2, 6), key(1, 4)] {
            assert_eq!(lists.refused(other), None);
            assert_eq!(access(&lists), [Access::Closed]);
        }
        assert_eq!(lists.refused(key(1, 5)), lists.listed(id));
        let newer = lists.begin(key(1, 6));
        assert_eq!(access(&lists), [Access::Superseded]);
        assert_eq!(lists.losses(id).unwrap().entries.len(), 1, "still there");
        lists.close(newer, disk(DiskState::NoDamageRecorded));
        assert_eq!(access(&lists), [Access::Superseded, Access::Closed]);
        // One that did not open was seen too, and an older copy is the earlier state from the start.
        assert_eq!(lists.refused(key(1, 7)), None);
        assert_eq!(access(&lists), [Access::Superseded, Access::Superseded]);
        let older = lists.begin(key(1, 3));
        lists.close(older, disk(DiskState::NoDamageRecorded));
        assert_eq!(access(&lists), vec![Access::Superseded; 3]);
    }

    #[test]
    fn two_copies_open_at_once_have_a_list_each() {
        let (mut lists, id) = one();
        let copy = lists.begin(key(1, 5));
        assert_ne!(copy, id);
        lists.add(copy, entry(1, Kind::Damaged));
        assert!(!lists.listed(id).unwrap().counts.any());
    }

    #[test]
    fn damage_seen_only_at_the_close_stays_and_a_late_failure_is_added() {
        let (mut lists, id) = one();
        lists.close(id, disk(DiskState::DamageFound));
        let closed = lists.closed().remove(0);
        assert_eq!(closed.state, DiskState::DamageFound);
        assert_eq!(closed.listed.unwrap().list, id);
        lists.add(id, entry(1, Kind::Gone));
        let counts = lists.closed().remove(0).listed.unwrap().counts;
        assert_eq!(met(&counts), [0, 0, 1, 0]);
    }

    #[test]
    fn of_the_closed_disks_the_empty_lists_go_first() {
        let mut lists = Lists::default();
        let ids: Vec<u64> = (0..=CLOSED_MAX as u8)
            .map(|n| lists.begin(key(n, 1)))
            .collect();
        for (n, id) in ids.iter().enumerate() {
            if n != 2 {
                lists.add(*id, entry(1, Kind::Damaged));
            }
            lists.close(*id, disk(DiskState::NoDamageRecorded));
        }
        assert_eq!(lists.closed().len(), CLOSED_MAX);
        assert_eq!(lists.losses(ids[2]), None, "it said nothing");
        let next = lists.begin(key(99, 1));
        lists.add(next, entry(1, Kind::Damaged));
        lists.close(next, disk(DiskState::NoDamageRecorded));
        assert_eq!(lists.losses(ids[0]), None, "closed first");
        lists.add(ids[0], entry(2, Kind::Damaged));
        assert!(lists.losses(ids[1]).is_some() && lists.losses(next).is_some());
    }
}
