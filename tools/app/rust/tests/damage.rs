// SPDX-License-Identifier: GPL-2.0-only
//! Damaged btree nodes and failed reads, and whether the app's calls say so (`api::damage`,
//! docs/gaps.md G38). The undamaged images of scripts/make-test-image.sh, one that was never shut
//! down among them, show nothing; one that says it has errors shows damage recorded; one unplugged
//! mid-walk says that reads failed.
//!
//! Then cases, each a walk whose every answer, a listing or a piece of a file, is compared with the
//! undamaged image's, and if it differs the state is asked at once:
//! - one bit flipped in a node of the dirents, inodes and extents btrees, on a disk whose superblock
//!   says every kind of error happened before (its history, no damage), the nodes found by their
//!   magic among the reads of an undamaged walk: in the smoke image, and in the nodes the walk of
//!   the many image reads last. A wrong answer needs the damage known by then;
//! - the same after a read of file data failed, the flip in a node's last bset, which is then
//!   missing. As above: the failed read does not explain it;
//! - each such node of the unclean image unreadable, for good and the first time only. A wrong
//!   answer needs the failed read known by then, and the sound disk is never called damaged;
//! - the same with the place of the newest flush in its journal, without which an older state is read;
//! - a journal too long to be read whole, with one of its buckets empty or misnumbered (`check_long_journal`);
//! - pulled out twice, each time with a flush half written (`check_pulled_twice`): all right;
//! - used again after a clean shutdown, and the mark of it still there (`check_marked_clean`): unread;
//! - a block of the newest bucket lost, in a journal that is read whole (`check_journal_hole`).
//!
//! A file that is damaged or could not be read is not opened (plan-damage D2), and one that opens has the bytes
//! of the undamaged image, unless it cannot be verified: such a file opens (decision of 2026-12-29), each is in the
//! disk's list and counted there, and those that differ are named and counted here. What a second child reads of the same case
//! below the app, where nobody asks, tells how many files held back were wrong, failing or right.
//! Each reason to hold back is also made by itself: the checksum alone of a node wrong, for each btree
//! on the way to a file and its inner nodes (cannot be verified, and each such file is right); an extent of a file gone under a right
//! checksum (damaged); an unreadable node (unread). On every undamaged image each file and folder is
//! trusted, asked without opening it. A btree root recorded as another's is noticed.
//!
//! The unclean image is also read with that newest flush half written, as an unplugged stick has it:
//! no damage, and every answer as if it had never been written.
//!
//! Each file held back is in the disk's list (plan-damage D4), at least as bad as it was said to be, a
//! symlink as its target or itself; the list of an undamaged image is empty, after the close too. All
//! images have one UUID for the user, so each compared walk has a list of its own by its superblock's
//! sequence number, and a sound image opened after a damaged one shows none of its damage. What the disk
//! refers to and is not there is in the list, an id that nothing refers to is not.
//!
//! The state of the disk, which the screen shows, follows each such refusal, and what a locked disk
//! says of itself is its state too. The option `errors` that a disk has stored changes no answer.
//!
//! A file that only cannot be verified is given out as it was written, and counted once however often it is opened;
//! the disk says so in one sentence, and that files may be missing if a folder's list or the list of files is
//! damaged. A damaged file, and one with a node on its way that cannot be read, is refused, while a bad sector
//! elsewhere holds back nothing. One that lost an extent under a wrong checksum, its sum not kept up, opens too:
//! nothing tells it from the others.
//!
//! One leaf of a btree unreadable or zeroes holds back what has or could have a key in it, and no neighbour.
//!
//! What other apps are told (plan-damage D5): above every folder's entries that the disk is damaged, or that a
//! part of it could not be read, if that is known of the index; in the line under its name also if only a file's
//! data is concerned; and nothing of a sound disk. A listing that is wrong without such words counts as
//! silent. Each time more is to be told there is news of it, once.
//!
//! An entry whose row cannot be made does not hide the others: its folder says that it misses one. Nor does a
//! node of a folder that cannot be read: the entries in the others are listed. A
//! device gone during a listing gives no list. A symlink to a folder is a way to it: a bad one holds
//! back the files below. A size change that its writer did not finish is made by the engine on copies
//! of the image: the file is given out only whole.
//!
//! With the rescue place on (plan-damage D8), a second root has the files held back under names that say so: a
//! damaged one with zeroes for what is lost and nothing else changed, the number of those bytes in the list. An
//! id of one place does nothing in the other, a sound disk cannot have the place, and it goes with the close.
//!
//! That another call failed, or that it is known later, does not count. A wrong answer before a
//! time limit is judged like any other.
//! Flips whose node checksum was made again may give silent wrong answers: such a node is what the
//! disk says, and only keys that make no sense are refused. Each is printed with the limit it falls
//! under (`LIMITS`); one that falls under none fails the test.
//!
//! The test is made of named parts ([`parts`]), each in a process of its own, four at a time (`--jobs N`). Names of
//! parts after `--ignored` run only those, `--short` a set of them that takes seconds. A part that fails is named at
//! the end; one that did not run to its end counts as failed, and how many ran is compared with how many were asked.
//!
//! Each case runs in a child process, with a time limit. A case that reaches it is
//! counted apart, never as passed.
//! The flips are pseudo-random from a fixed seed: the same for the same image.
//!
//! Ignored unless run with `--ignored`, as it needs the images: scripts/host-smoke.sh makes them
//! and runs this with `ABFS_APP_IMAGES` set to their directory. `ABFS_SOUND_IMAGES` may name
//! more undamaged images, of other writers.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ffi::{CString, OsStr};
use std::fmt::Write as _;
use std::io::{BufRead, BufReader, Write};
use std::mem::offset_of;
use std::ops::Range;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, ExitCode, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use abfs_app::api;
use abfs_app::error::{AppError, Kind};
use abfs_app::id::DocId;
use abfs_app::losses::{self, Listed, Missing, What};
use abfs_app::mime;
use abfs_app::rescue::Rescue;
use abfs_app::rows::Value;
use abfs_app::screen::Screen;
use abfs_app::state::{Access, DiskState, Failure, Refusals, Snapshot};
use abfs_block_source::FileSource;
use abfs_fs_read::{
    Damage, DirEntry, DoubtKind, Kind as Ino, NamedSource, Origin, Sign, Stat, State, SubvolInum,
    Volume, open_engine,
};
use abfs_ui::egui::{Context, RawInput, Theme, vec2};
use abfs_ui::{Action, texts};
use abfs_ui_sim::Device;
use bcachefs_kernel::btree::bkey::prelude::*;
use bcachefs_kernel::btree::bkey::{BkeyI, spos};
use bcachefs_kernel::btree::iter::{BtreeIter, BtreeIterFlags, CommitFlags, UpdateTriggerFlags};
use bcachefs_kernel::btree_trans;
use bcachefs_kernel::data::checksum::csum_vstruct;
use bcachefs_kernel::data::extents_format::ExtentFlag;
use bcachefs_kernel::data::io_misc;
use bcachefs_kernel::data::ptrs::PtrsMut;
use bcachefs_kernel::data_structures::enum_array::ArrayEnum;
use bcachefs_kernel::format::{
    Bkey, BkeyType, Bpos, Btree, Csum, ErrorAction, Jset, JsetEntryType, MetadataVersion, Sb,
    SbFeatures, SbFieldClean, SbFieldType, SbHead,
};
use bcachefs_kernel::fs::OpenFs;
use bcachefs_kernel::opts::OptsGiven;
use bcachefs_kernel::os::block_source::{BlockSource, IoCause, SourceError};
use bcachefs_kernel::os::shrinker::run_shrinkers;
use bcachefs_kernel::posix::inode::Owner;
use bcachefs_kernel::posix::inode_format::InodeV3;
use bcachefs_kernel::posix::logged_ops_format::LoggedOpTruncate;
use bcachefs_kernel::posix::mode::umode_t;
use bcachefs_kernel::posix::{dirent, inode, logged_ops, namei, str_hash};
use bcachefs_kernel::sb::errors_format::SbErrorId;
use bcachefs_kernel::sb::members::sb_member;
use bcachefs_kernel::snapshots::format::Subvolume;
use bcachefs_kernel::util::alloc::Flags;
use bcachefs_kernel::util::vstructs::{Head, Unvalidated, cast_plain, plain_bytes_mut};

mod nodes;

use nodes::{
    NO_SNAPSHOT, Node, Patch, SB_AT, SECTOR, block_of, extent_gone, extents_lost, keys, leaves,
    moved, name, nodes, range_of, retyped, summed,
};

/// Set for a child process: the image it runs cases on.
const CHILD_ENV: &str = "ABFS_DAMAGE_CHILD";
/// The same, for the child that reads below the app.
const RAW_ENV: &str = "ABFS_DAMAGE_RAW_CHILD";
/// Set for the child that writes: the image, a copy made for it, and the place in [`CUTS`].
const WRITER_ENV: &str = "ABFS_DAMAGE_WRITER";
const CUT_ENV: &str = "ABFS_DAMAGE_CUT";
const STEPS_ENV: &str = "ABFS_DAMAGE_STEPS";
/// Set for the child that runs one part: its name, and the directory of the run ([`Dir`]).
const PART_ENV: &str = "ABFS_DAMAGE_PART";
const DIR_ENV: &str = "ABFS_DAMAGE_DIR";
/// Directories of further undamaged images, separated by colons: NAME/NAME.img, made from NAME/tree.
const SOUND_ENV: &str = "ABFS_SOUND_IMAGES";
/// What a child's lines for the parent start with; the engine writes to stdout too.
const TO_PARENT: &str = "damage-child:";

/// The longest a case may take. A walk of the many image, the largest, takes a small part of it.
const CASE_LIMIT: Duration = Duration::from_secs(30);
/// The longest a child may take to start and walk the undamaged image.
const START_LIMIT: Duration = Duration::from_secs(120);

/// The btrees whose damage changes what a listing or a file says.
const BTREES: [Btree; 3] = [Btree::dirents, Btree::inodes, Btree::extents];
/// Flips in the smoke image's nodes of each btree, and those with the checksum made again.
const SMOKE_FLIPS: usize = 40;
const SMOKE_REMADE: usize = 20;
/// The nodes of each btree the walk of the many image reads last, and the flips in each.
const LATE_NODES: usize = 2;
const LATE_FLIPS: usize = 2;
/// The nodes of the many image's dirents whose last bset is lost.
const LOST_BSETS: usize = 2;
/// The errno a failed read gives: EIO.
const READ_ERROR: i32 = 5;

/// Where a superblock has its length, a private field.
const SB_U64S: usize = 124;
/// When the errors of a history happened: in 2023.
const HISTORY_TIME: u128 = 1_700_000_000;
const READ_SIZE: usize = 128 * 1024;
/// Longer than any file of the images whose cases are compared.
const RAW_FILE_MAX: u64 = 16 << 20;
/// What is wrong with an image as a source gives it.
#[derive(Debug, Clone, Default)]
struct Faults {
    patches: Vec<Patch>,
    /// Offsets that cannot be read: a read over one fails.
    bad: Vec<u64>,
    /// The same, but only the first such read fails.
    bad_once: Vec<u64>,
}

/// An image file with @faults, its reads kept, gone from read @gone_after on. The file is never
/// changed.
struct Overlay {
    image: FileSource,
    faults: Faults,
    /// The offsets of `bad_once` that have failed.
    failed: Mutex<BTreeSet<u64>>,
    reads: Arc<Mutex<Vec<u64>>>,
    gone_after: Option<usize>,
    gone: AtomicBool,
    /// What each read fails with, as long as it is there.
    failing: Arc<Mutex<Option<SourceError>>>,
}

impl BlockSource for Overlay {
    fn size(&self) -> u64 {
        self.image.size()
    }

    fn logical_block_size(&self) -> u32 {
        self.image.logical_block_size()
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), SourceError> {
        let n = {
            let mut reads = self.reads.lock().unwrap();
            reads.push(offset);
            reads.len()
        };
        if self.gone_after.is_some_and(|after| n > after) {
            self.gone.store(true, Ordering::Relaxed);
        }
        if self.gone.load(Ordering::Relaxed) {
            return Err(SourceError::Gone);
        }
        if let Some(e) = &*self.failing.lock().unwrap() {
            return Err(e.clone());
        }
        let range = offset..offset + buf.len() as u64;
        let bad = self.faults.bad.iter().any(|at| range.contains(at));
        let mut failed = self.failed.lock().unwrap();
        let mut once = self.faults.bad_once.iter();
        if bad || once.any(|at| range.contains(at) && failed.insert(*at)) {
            return Err(SourceError::Io(IoCause::Os(READ_ERROR)));
        }
        drop(failed);
        self.image.read_at(offset, buf)?;
        for (at, bytes) in &self.faults.patches {
            let from = (*at).max(offset);
            let to = (at + bytes.len() as u64).min(offset + buf.len() as u64);
            if from < to {
                buf[(from - offset) as usize..(to - offset) as usize]
                    .copy_from_slice(&bytes[(from - at) as usize..(to - at) as usize]);
            }
        }
        Ok(())
    }
}

/// What a walk saw: each directory's rows and each file's bytes, by path.
#[derive(Default, PartialEq)]
struct Tree {
    dirs: BTreeMap<String, Vec<String>>,
    files: BTreeMap<String, Vec<u8>>,
}

struct Walk<'a> {
    root: String,
    base: Option<&'a Tree>,
    tree: Tree,
    /// The directories above, by id: a symlink, or damage, may lead back into one.
    above: Vec<String>,
    /// The lowest state a wrong answer was given at.
    lowest: Option<State>,
    errors: Vec<String>,
    /// The files not opened because they cannot be trusted, and the kind of the refusal.
    held: Vec<(String, Kind)>,
    /// The id of each file met, by its path.
    ids: BTreeMap<String, String>,
    /// The files opened though they cannot be verified, and how each was read.
    given: Vec<(String, Given)>,
    /// Another file whose wrong bytes were given out, or that the undamaged image does not have.
    wrong_file: Option<String>,
    /// The folders listed with a warning.
    warned: Vec<String>,
}

/// The kinds a file that is not opened is refused with.
const HELD: [Kind; 2] = [Kind::Damaged, Kind::Unread];

/// What a file that cannot be verified had when it was read.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Given {
    Right,
    /// A read failed.
    Failing,
    /// Not what the undamaged image has there.
    Wrong(String),
}

impl Walk<'_> {
    /// @what, an answer of a folder (@how [`WRONG_FOLDER`]) or a file ([`WRONG`]), is wrong and
    /// @state is known: the parent is told each that could be silent, and the first.
    fn wrong(&mut self, how: &str, state: State, what: &str) {
        if state < State::Damaged || self.lowest.is_none() {
            tell(how, state, what);
        }
        self.lowest = Some(self.lowest.map_or(state, |lowest| lowest.min(state)));
    }

    /// What is known of the listing of the folder @id just made: of the disk, or of the folder.
    fn known_of_folder(&self, id: &str) -> State {
        let state = damage(&self.root).state();
        let of_folder = match api::doubt(id.to_string()) {
            Ok(Some(doubt)) if doubt.kind == DoubtKind::Unread => State::Unread,
            Ok(Some(_)) => State::Damaged,
            Ok(None) | Err(_) => State::NothingMet,
        };
        state.max(of_folder)
    }

    fn dir(&mut self, id: String, path: &str) {
        if self.above.contains(&id) {
            return;
        }
        let table = match api::children(id.clone(), None) {
            Ok(table) => table,
            Err(e) => return self.errors.push(format!("{path}/: {e}")),
        };
        // After the listing, which may say that it is not whole.
        self.sound(&id, path);
        let column = |name: &str| table.columns.iter().position(|c| c == name).unwrap();
        let (doc, name, kind) = (
            column("document_id"),
            column("_display_name"),
            column("mime_type"),
        );
        let text = |v: &Value| match v {
            Value::Str(s) => s.clone(),
            v => panic!("{path}: {v:?}"),
        };
        if table.warning.is_some() {
            self.warned.push(format!("{path}/"));
        }
        let rows: Vec<String> = table.rows.iter().map(|r| format!("{r:?}")).collect();
        if let Some(base) = self.base.and_then(|b| b.dirs.get(path))
            && *base != rows
        {
            let missing = base.iter().filter(|r| !rows.contains(r)).count();
            let what = format!(
                "{path}/: {missing} of {} rows missing or changed, {} rows",
                base.len(),
                rows.len()
            );
            let known = match table.warning {
                Some(_) => self.known_of_folder(&id),
                None => State::NothingMet,
            };
            self.wrong(WRONG_FOLDER, known, &what);
        }
        self.tree.dirs.insert(path.to_string(), rows);
        self.above.push(id);
        for row in &table.rows {
            let below = format!("{path}/{}", text(&row[name]));
            if text(&row[kind]) == mime::DIR {
                self.dir(text(&row[doc]), &below);
            } else {
                self.file(text(&row[doc]), &below);
            }
        }
        self.above.pop();
    }

    /// On an undamaged image the document @id at @path can be trusted, asked without opening it.
    fn sound(&mut self, id: &str, path: &str) {
        if self.base.is_none()
            && let doubt @ (Ok(Some(_)) | Err(_)) = api::doubt(id.to_string())
        {
            self.errors.push(format!("{path}: {doubt:?}"));
        }
    }

    /// The file read to its end, or to the first piece that is wrong.
    fn file(&mut self, id: String, path: &str) {
        self.sound(&id, path);
        self.ids.insert(path.to_string(), id.clone());
        let base = self.base.and_then(|b| b.files.get(path));
        let mut data = Vec::new();
        let opened = match api::open(id.clone(), "r") {
            Ok(opened) => opened,
            Err(e) if self.base.is_some() && HELD.contains(&e.kind) => {
                if e.kind == Kind::Damaged {
                    // A panic is a crash of the case, for the parent.
                    let known = damage(&self.root);
                    assert_eq!(known.state(), State::Damaged, "{path}: {e}: {known:?}");
                }
                return self.held.push((path.to_string(), e.kind));
            }
            Err(e) if e.kind == Kind::Unverified => panic!("{path}: held back: {e}"),
            Err(e) => return self.errors.push(format!("{path}: {e}")),
        };
        let mut unverified = self.is_unverified(&id, path);
        let mut given = Given::Right;
        if self.base.is_some() && base.is_none() {
            given = Given::Wrong(format!("{path}: not in the undamaged image"));
        }
        loop {
            let at = data.len();
            let piece = match api::read(opened.handle, at as u64, READ_SIZE) {
                Ok(piece) => piece,
                Err(e) => {
                    self.errors.push(format!("{path}: {e}"));
                    if given == Given::Right {
                        given = Given::Failing;
                    }
                    break;
                }
            };
            if let Some(base) = base {
                let want = &base[at..base.len().min(at + READ_SIZE)];
                if piece != want {
                    let zeroes = piece.iter().filter(|b| **b == 0).count();
                    let what = format!(
                        "{path}: {} bytes at {at}, {zeroes} of them zero, not the {} there",
                        piece.len(),
                        want.len()
                    );
                    self.wrong(WRONG, damage(&self.root).state(), &what);
                    given = Given::Wrong(what);
                    break;
                }
            }
            if piece.is_empty() {
                break;
            }
            data.extend_from_slice(&piece);
        }
        // A closed handle is the registry's own affair; its failure is a bug here.
        api::release(opened.handle).unwrap();
        // It may have become so while it was read.
        unverified = unverified || given == Given::Right && self.is_unverified(&id, path);
        if unverified {
            self.given.push((path.to_string(), given));
        } else if let Given::Wrong(what) = given {
            self.wrong_file.get_or_insert(what);
        }
        self.tree.files.insert(path.to_string(), data);
    }
}

/// The symlink to a file that the trees of the damaged images have, and the file.
const LINK: &str = "/link-to-hello";
const LINKED: &str = "/hello.txt";

impl Walk<'_> {
    /// Whether the file @id, which is open, cannot be verified; any other doubt is a failure.
    fn is_unverified(&self, id: &str, path: &str) -> bool {
        if self.base.is_none() {
            return false;
        }
        match api::doubt(id.to_string()) {
            Ok(Some(doubt)) => {
                let is = doubt.kind == DoubtKind::Unverified;
                assert!(is, "{path}: open, though {doubt:?}");
                is
            }
            Ok(None) | Err(_) => false,
        }
    }

    /// Each file held back is in the list, a symlink as itself or as its target; so is each that was opened
    /// though it cannot be verified, those that were read are counted, and no other.
    fn check_list(&self) {
        let listed = api::snapshot().disks[0].listed.expect("a list");
        let losses = api::losses(listed.list).expect("a list that is kept");
        let inum = |path: &str| {
            let id = self.ids.get(path).and_then(|id| DocId::parse(id));
            id.map(|id| id.inum)
        };
        // The worst that the list says of an inode, and of a path.
        let (mut by_inum, mut by_path) = (HashMap::new(), HashMap::new());
        for e in losses.entries.iter().filter(|e| e.what == What::File) {
            by_inum.insert(e.inum, e.doubt());
            if let Some(path) = &e.path {
                by_path.insert(path.as_str(), e.doubt());
            }
        }
        let has = |path: &str, kind: Kind| {
            let of_inum = inum(path).and_then(|inum| by_inum.get(&inum));
            of_inum.max(by_path.get(path)).copied() >= held_doubt(kind)
        };
        for (path, kind) in &self.held {
            let listed = has(path, *kind) || (path == LINK && has(LINKED, *kind));
            assert!(listed, "{path}: held back as {kind:?}, not in the list");
        }
        let mut given = HashSet::new();
        for (path, how) in &self.given {
            let kind = Kind::Unverified;
            let listed = has(path, kind) || (path == LINK && has(LINKED, kind));
            assert!(listed, "{path}: opened ({how:?}), not in the list");
            given.extend(inum(path));
            if path == LINK {
                given.extend(inum(LINKED));
            }
        }
        let entries = losses.entries.iter();
        let opened = entries.filter(|e| e.what == What::File && e.kind == Kind::Unverified);
        let opened: Vec<_> = opened.collect();
        for e in &opened {
            let was = given.contains(&e.inum);
            assert!(was, "in the list as opened, and was not: {e:?}");
        }
        // No image has as many files as a list has room for.
        let counted = listed.counts.unverified;
        assert_eq!((counted.met, counted.more), (opened.len() as u64, false));
        let told = listed.counts.opened(false);
        assert_eq!(told.is_some(), !opened.is_empty(), "{told:?}");
    }
}

/// @faults of @image with a sequence number in its superblock that no open in this process had, so with
/// a list of its own.
fn with_own_list(image: &Path, mut faults: Faults) -> Faults {
    static SEQ: AtomicU64 = AtomicU64::new(1 << 20);
    let mut bytes = std::fs::read(image).unwrap();
    for (at, patch) in &faults.patches {
        bytes[*at as usize..][..patch.len()].copy_from_slice(patch);
    }
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let own = superblocks(&bytes, |sb| sb.seq = seq.into());
    faults.patches.extend(own);
    faults
}

fn held_doubt(kind: Kind) -> Option<DoubtKind> {
    match kind {
        Kind::Damaged => Some(DoubtKind::Damaged),
        // Of one that was opened.
        Kind::Unverified => Some(DoubtKind::Unverified),
        Kind::Unread => Some(DoubtKind::Unread),
        _ => None,
    }
}

fn damage(root: &str) -> Damage {
    api::damage(root.to_string()).unwrap_or_else(|e| panic!("{e}"))
}

/// A walk's outcome and what was known of the damage before the close.
struct Seen {
    tree: Tree,
    errors: Vec<String>,
    held: Vec<(String, Kind)>,
    given: Vec<(String, Given)>,
    wrong_file: Option<String>,
    damage: Damage,
    warned: Vec<String>,
    /// The line under the disk's name in other apps.
    summary: String,
}

/// @image with @faults, as a device.
fn overlay(
    image: &Path,
    faults: Faults,
    gone_after: Option<usize>,
    reads: &Arc<Mutex<Vec<u64>>>,
) -> NamedSource {
    failing_overlay(image, faults, gone_after, reads, &Arc::default())
}

/// As [`overlay`], and each read fails with what is in @failing.
fn failing_overlay(
    image: &Path,
    faults: Faults,
    gone_after: Option<usize>,
    reads: &Arc<Mutex<Vec<u64>>>,
    failing: &Arc<Mutex<Option<SourceError>>>,
) -> NamedSource {
    let source = Overlay {
        image: FileSource::open(image).unwrap(),
        faults,
        failed: Mutex::default(),
        reads: Arc::clone(reads),
        gone_after,
        gone: AtomicBool::new(false),
        failing: Arc::clone(failing),
    };
    NamedSource {
        name: CString::new("damage.img").unwrap(),
        source: Arc::new(source),
    }
}

/// The image opened with @faults and walked, compared with @base. Err: it does not open.
fn walk(
    image: &Path,
    faults: Faults,
    gone_after: Option<usize>,
    reads: &Arc<Mutex<Vec<u64>>>,
    base: Option<&Tree>,
) -> Result<Seen, String> {
    let faults = match base {
        Some(_) => with_own_list(image, faults),
        None => faults,
    };
    let dev = overlay(image, faults, gone_after, reads);
    let root = api::open_source(dev, "damage".into()).map_err(|e| e.to_string())?;
    let mut walk = Walk {
        root: root.clone(),
        base,
        tree: Tree::default(),
        above: Vec::new(),
        lowest: None,
        errors: Vec::new(),
        held: Vec::new(),
        given: Vec::new(),
        ids: BTreeMap::new(),
        wrong_file: None,
        warned: Vec::new(),
    };
    walk.dir(format!("{root}:1:4096"), "");
    walk.check_list();
    let damage = damage(&root);
    let summary = summary().unwrap_or_default();
    api::close(root).unwrap_or_else(|e| panic!("{e}"));
    Ok(Seen {
        tree: walk.tree,
        errors: walk.errors,
        held: walk.held,
        given: walk.given,
        wrong_file: walk.wrong_file,
        damage,
        warned: walk.warned,
        summary,
    })
}

/// The line under the name of the one disk open; None if it is gone.
fn summary() -> Option<String> {
    let rows = api::roots(Some(vec!["summary".into()])).unwrap().rows;
    assert!(rows.len() <= 1, "{rows:?}");
    let row = rows.into_iter().next()?;
    match &row[0] {
        Value::Str(s) => Some(s.clone()),
        v => panic!("{v:?}"),
    }
}

/// Whether there is news of a disk that is worse, since this was asked last.
fn news() -> bool {
    api::wait_for_worse(Some(Duration::ZERO))
}

/// Every directory and regular file of @dir on this computer is in @tree with its bytes.
fn check_tree(name: &str, tree: &Tree, dir: &Path, path: &str) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let below = format!("{path}/{}", entry.file_name().to_str().unwrap());
        let kind = entry.file_type().unwrap();
        if kind.is_dir() {
            assert!(tree.dirs.contains_key(&below), "{name}: {below}/ not read");
            check_tree(name, tree, &entry.path(), &below);
        } else if kind.is_file() {
            let want = std::fs::read(entry.path()).unwrap();
            assert!(tree.files.get(&below) == Some(&want), "{name}: {below}");
        }
    }
}

/// A walk with nothing damaged, @patches among it: no error, the tree of @source, no sign of
/// damage. Its tree, and the offsets of the reads.
fn undamaged(name: &str, image: &Path, patches: Vec<Patch>, source: &Path) -> (Tree, Vec<u64>) {
    let reads = Arc::default();
    let faults = Faults {
        patches,
        ..Faults::default()
    };
    let seen = walk(image, faults, None, &reads, None).unwrap_or_else(|e| panic!("{name}: {e}"));
    assert!(seen.errors.is_empty(), "{name}: {:?}", seen.errors);
    check_tree(name, &seen.tree, source, "");
    assert_eq!(seen.damage, Damage::default(), "{name}: undamaged");
    assert_eq!(seen.warned, Vec::<String>::new(), "{name}: undamaged");
    assert_eq!(seen.summary, "damage", "{name}: the device alone");
    assert!(!news(), "{name}: undamaged");
    let closed = api::snapshot().closed.pop().expect("the disk just closed");
    let counts = closed.listed.expect("a list").counts;
    assert_eq!(counts, losses::Counts::default(), "{name}: undamaged");
    assert!(!closed.state.is_damage(), "{name}: {:?}", closed.state);
    println!(
        "damage: {name}: ok: undamaged, {} files, no damage shown",
        seen.tree.files.len()
    );
    let reads = std::mem::take(&mut *reads.lock().unwrap());
    (seen.tree, reads)
}

/// The unclean image, a filesystem whose writer was killed: not damaged. What is in it is in
/// @source. A file is as its writer left it at some commit (bcachefs-tools/src/copy_fs.rs): it
/// writes whole blocks, the last one filled up with zeroes, each write extends the size to its own
/// end, and the file's real size comes last. So it has its real size, or ends with a block.
/// Returns the offsets of the walk's reads.
fn check_unclean(image: &Path, source: &Path) -> Vec<u64> {
    let bytes = std::fs::read(image).unwrap();
    let sb = cast_plain::<SbHead>(&bytes[SB_AT..]).unwrap();
    assert!(!sb.clean(), "unclean: its superblock says clean");
    let block = usize::from(sb.block_size.get()) * SECTOR;
    let reads = Arc::default();
    let seen = walk(image, Faults::default(), None, &reads, None)
        .unwrap_or_else(|e| panic!("unclean: {e}"));
    assert!(seen.errors.is_empty(), "unclean: {:?}", seen.errors);
    assert_eq!(seen.damage, Damage::default(), "unclean: undamaged");
    assert_eq!(seen.warned, Vec::<String>::new(), "unclean: undamaged");
    assert!(!seen.tree.files.is_empty(), "unclean: no file in it");
    let mut unfinished = 0;
    for (path, data) in &seen.tree.files {
        let mut want =
            std::fs::read(source.join(&path[1..])).unwrap_or_else(|e| panic!("{path}: {e}"));
        if data.len() != want.len() {
            unfinished += 1;
            want.resize(want.len().next_multiple_of(block), 0);
            assert!(
                data.len().is_multiple_of(block),
                "unclean: {path}: {} bytes, no size its writer gave it",
                data.len()
            );
            want.truncate(data.len());
        }
        assert!(want == *data, "unclean: {path}");
    }
    println!(
        "damage: unclean: ok: undamaged, {} files, {unfinished} of them unfinished, no damage shown",
        seen.tree.files.len()
    );
    std::mem::take(&mut *reads.lock().unwrap())
}

/// An entry of the journal: where, and how long.
#[derive(Debug)]
struct Entry {
    seq: u64,
    flush: bool,
    at: usize,
    len: usize,
}

/// The entries of @image's journal by their number, found by the filesystem's journal magic.
fn journal(image: &[u8]) -> Vec<Entry> {
    let magic = cast_plain::<SbHead>(&image[SB_AT..]).unwrap().jset_magic();
    let mut entries: Vec<Entry> = (0..image.len())
        .step_by(SECTOR)
        .filter_map(|at| {
            let jset = Jset::<Unvalidated>::from_bytes(&image[at..]).ok()?;
            (jset.magic.get() == magic).then(|| Entry {
                seq: jset.seq.get(),
                flush: !jset.no_flush(),
                at,
                len: size_of_val(jset),
            })
        })
        .collect();
    entries.sort_by_key(|e| e.seq);
    entries
}

/// The unclean @image with the newest flush of its journal half written, and nothing after it: the
/// answers are those of the image without that entry, and nothing says damage.
fn check_torn(image: &Path, journal: &[Entry]) {
    let newest = journal.iter().rposition(|e| e.flush).unwrap();
    let gone = |e: &Entry| (e.at as u64, vec![0; e.len]);
    let read = |what: &str, last: Patch| {
        let mut patches: Vec<Patch> = journal[newest + 1..].iter().map(gone).collect();
        patches.push(last);
        let faults = Faults {
            patches,
            ..Faults::default()
        };
        let seen = walk(image, faults, None, &Arc::default(), None)
            .unwrap_or_else(|e| panic!("unclean, newest flush {what}: {e}"));
        assert!(seen.errors.is_empty(), "{what}: {:?}", seen.errors);
        assert_eq!(seen.damage, Damage::default(), "newest flush {what}");
        seen.tree
    };
    let newest = &journal[newest];
    let never = read("never written", gone(newest));
    // From a sector on: a device writes whole ones.
    let half = (newest.len / 2).next_multiple_of(SECTOR);
    assert!(half < newest.len, "an entry of {} bytes", newest.len);
    let rest = ((newest.at + half) as u64, vec![0; newest.len - half]);
    assert!(
        read("half written", rest) == never,
        "unclean: the newest flush half written: not the answers without it"
    );
    println!(
        "damage: unclean, newest flush half written: ok: {} files as without it, no damage shown",
        never.files.len()
    );
}

/// A superblock that says each kind of error happened once: the errors_v2 section, which a new
/// filesystem has empty, filled.
fn with_history(sb: &mut Vec<u8>) {
    let word = |b: &[u8], at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap());
    let put = |b: &mut [u8], at: usize, n: u32| b[at..at + 4].copy_from_slice(&n.to_le_bytes());
    // A section begins with its length in u64s, then its type.
    let mut at = size_of::<SbHead>();
    while word(sb, at + 4) != SbFieldType::errors_v2.0 {
        at += word(sb, at) as usize * size_of::<u64>();
    }
    assert_eq!(word(sb, at), 1, "it has a history");
    // An entry: 16 bits the kind, 32 the count, 40 the last time, 40 the first.
    let entries: Vec<u8> = (0..SbErrorId::ALL.len() as u128)
        .flat_map(|id| (id | 1 << 16 | HISTORY_TIME << 48 | HISTORY_TIME << 88).to_le_bytes())
        .collect();
    let more = (entries.len() / size_of::<u64>()) as u32;
    put(sb, at, 1 + more);
    // The superblock's own length, `u64s`.
    let u64s = word(sb, SB_U64S);
    put(sb, SB_U64S, u64s + more);
    let after = at + size_of::<u64>();
    sb.splice(after..after, entries);
}

/// @image's superblocks with @change made and their checksums made again, as patches; of an image of which
/// @image is the beginning only, those in it.
fn superblocks(image: &[u8], change: impl Fn(&mut Sb<Unvalidated>)) -> Vec<Patch> {
    superblocks_with(image, |_| (), change)
}

/// The same, with @grow first, which may insert whole sections' bytes.
fn superblocks_with(
    image: &[u8],
    grow: impl Fn(&mut Vec<u8>),
    change: impl Fn(&mut Sb<Unvalidated>),
) -> Vec<Patch> {
    let layout = &cast_plain::<SbHead>(&image[SB_AT..]).unwrap().layout;
    layout.sb_offset[..layout.nr_superblocks.into()]
        .iter()
        .filter(|at| (at.get() as usize) < image.len() / SECTOR)
        .map(|at| {
            let at = at.get() as usize * SECTOR;
            let len = size_of_val(Sb::<Unvalidated>::from_bytes(&image[at..]).unwrap());
            let mut grown = image[at..at + len].to_vec();
            grow(&mut grown);
            let len = grown.len();
            // The engine's types want their alignment, which a Vec<u8> does not promise.
            let mut room = vec![0u64; len.div_ceil(size_of::<u64>())];
            let bytes = bcachefs_kernel::util::vstructs::plain_bytes_mut(&mut room[..]);
            bytes[..len].copy_from_slice(&grown);
            let sb = Sb::<Unvalidated>::from_bytes_mut(bytes).unwrap();
            change(sb);
            sb.csum = sb.checksum();
            (at as u64, bytes[..len].to_vec())
        })
        .collect()
}

/// Pseudo-random numbers from a fixed seed (splitmix64).
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) % n as u64) as usize
    }
}

struct Case {
    what: String,
    faults: Faults,
}

impl Case {
    fn patched(what: String, patches: Vec<Patch>) -> Case {
        Case {
            what,
            faults: Faults {
                patches,
                ..Faults::default()
            },
        }
    }
}

/// One bit of @node of @image flipped.
fn flip(rng: &mut Rng, image: &[u8], node: &Node) -> Case {
    let (from, to) = node.bsets[rng.below(node.bsets.len())];
    let at = from + rng.below(to - from);
    let bit = rng.below(8);
    Case::patched(
        format!(
            "{} node at {}, byte {}, bit {bit}",
            name(node),
            node.at,
            at - node.at
        ),
        vec![(at as u64, vec![image[at] ^ 1 << bit])],
    )
}

/// The last bset of @node of @image gone for the engine, a bit of its sequence number flipped, and
/// before the node is met a read of file data that fails: the last of @reads before it that is
/// read once and is none of @nodes. None if the node has one bset.
fn bset_lost(image: &[u8], reads: &[u64], nodes: &[Node], node: &Node) -> Option<Case> {
    let [_, .., (last, _)] = node.bsets[..] else {
        return None;
    };
    let data = reads[..node.read].iter().rev().find(|&at| {
        !nodes.iter().any(|n| n.at as u64 == *at) && reads.iter().filter(|r| *r == at).count() == 1
    })?;
    // A bset begins with its sequence number, after the checksum.
    let at = last + size_of::<Csum>();
    let mut case = Case::patched(
        format!(
            "read at {data} fails, {} node at {}, byte {}, bit 0",
            name(node),
            node.at,
            at - node.at
        ),
        vec![(at as u64, vec![image[at] ^ 1])],
    );
    case.faults.bad.push(*data);
    Some(case)
}

/// [`unreadable`], for @node.
fn unreadable_node(node: &Node) -> [Case; 2] {
    let what = format!("{} node at {}, level {}", name(node), node.at, node.level);
    unreadable(&what, node.at)
}

/// @what, at @at, cannot be read: at all, or the first time.
fn unreadable(what: &str, at: usize) -> [Case; 2] {
    let at = at as u64;
    [(vec![at], vec![], "ever"), (vec![], vec![at], "once")].map(|(bad, bad_once, when)| Case {
        what: format!("{what}, unreadable {when}"),
        faults: Faults {
            bad,
            bad_once,
            ..Faults::default()
        },
    })
}

/// [`flip`] past the checksum, and the checksum of its bset made again.
fn remade(rng: &mut Rng, image: &[u8], node: &Node) -> Case {
    loop {
        let (from, to) = node.bsets[rng.below(node.bsets.len())];
        let at = from + size_of::<Csum>() + rng.below(to - from - size_of::<Csum>());
        let bit = rng.below(8);
        let mut bytes = image[from..to].to_vec();
        bytes[at - from] ^= 1 << bit;
        // A flip in the bset's length leaves nothing to sum, one to an encryption type no key:
        // another is drawn.
        let made = summed(&bytes, from == node.at, from - node.at);
        let Some(made) = made.filter(|made| made.len() == bytes.len()) else {
            continue;
        };
        return Case::patched(
            format!(
                "{} node at {}, byte {}, bit {bit}, checksum made again",
                name(node),
                node.at,
                at - node.at
            ),
            vec![(from as u64, made)],
        );
    }
}

/// Where the section @of of the superblock @sb is in it; None if it has none.
fn section(sb: &[u8], of: SbFieldType) -> Option<Range<usize>> {
    let word = |at: usize| u32::from_le_bytes(sb[at..at + 4].try_into().unwrap());
    let mut at = size_of::<SbHead>();
    while at < sb.len() && word(at + 4) != of.0 {
        at += word(at) as usize * size_of::<u64>();
    }
    (at < sb.len()).then(|| at..at + word(at) as usize * size_of::<u64>())
}

/// Where the root of @btree is noted in the superblock @sb, by its entry's place; None if the disk was not
/// closed.
fn root_entry(sb: &[u8], btree: Btree) -> Option<usize> {
    let Range { start: mut at, end } = section(sb, SbFieldType::clean)?;
    // The section's own header, its length and its type, then its fields. Entries as in the journal: 16
    // bits the length in u64s, 8 the btree, 8 the level, 8 the type.
    at += size_of::<u64>() + size_of::<SbFieldClean>();
    while at < end {
        let len = u16::from_le_bytes(sb[at..at + 2].try_into().unwrap());
        if u32::from(sb[at + 4]) == JsetEntryType::btree_root.0 && u32::from(sb[at + 2]) == btree.0
        {
            return Some(at);
        }
        at += (1 + usize::from(len)) * size_of::<u64>();
    }
    None
}

/// The nodes among @nodes of @btree, one at least. In an encrypted image a node's own header does not tell
/// its btree without the key; the superblock does, which has the place of the root.
fn of_btree<'a>(image: &[u8], nodes: &'a [Node], btree: Btree) -> Vec<&'a Node> {
    // An entry's header, the key, and what a pointer to a node has before its place on the disk.
    const PLACE: usize = 8 + 40 + 40;
    let len = size_of_val(Sb::<Unvalidated>::from_bytes(&image[SB_AT..]).unwrap());
    let sb = &image[SB_AT..][..len];
    let root = root_entry(sb, btree).map(|at| {
        let place = &sb[at + PLACE..][..size_of::<u64>()];
        // 4 bits of flags, then 44 of the sector.
        let sector = (u64::from_le_bytes(place.try_into().unwrap()) >> 4) & ((1 << 44) - 1);
        sector as usize * SECTOR
    });
    let of = |n: &&Node| n.btree == btree || Some(n.at) == root;
    let found: Vec<&Node> = nodes.iter().filter(of).collect();
    assert!(!found.is_empty(), "no node of {:?} read", btree.name());
    found
}

/// Nodes of a btree that the engine must find wrong by their checksum, or none.
#[derive(Clone)]
struct Marks {
    btree: &'static str,
    at: Vec<u64>,
    patches: Vec<Patch>,
}

impl Marks {
    fn none() -> Marks {
        Marks::by(Btree::extents, Vec::new())
    }

    /// Those that @patches make wrong, each in a bset whose checksum is not made again.
    fn by(btree: Btree, patches: Vec<Patch>) -> Marks {
        Marks {
            btree: btree.name().unwrap_or("?"),
            at: patches.iter().map(|(at, _)| *at).collect(),
            patches,
        }
    }

    /// The checksum alone wrong of each of @nodes, which are of @btree.
    fn on(image: &[u8], btree: Btree, nodes: &[&Node]) -> Marks {
        let of = nodes.iter();
        let patches = of.flat_map(|node| csum_only(image, node).faults.patches);
        Marks::by(btree, patches.collect())
    }

    /// [`Marks::on`] all of @btree's nodes.
    fn all(image: &[u8], nodes: &[Node], btree: Btree) -> Marks {
        Marks::on(image, btree, &of_btree(image, nodes, btree))
    }

    fn print(&self, image: &Path) {
        let image = image.file_name().unwrap().to_str().unwrap();
        if self.at.is_empty() {
            println!("damage: {image}: marked: none");
            return;
        }
        println!(
            "damage: {image}: marked: {}: {} nodes, at {:?}",
            self.btree,
            self.at.len(),
            self.at
        );
    }

    /// [`open_own`] with these marks and @more, the marks printed.
    fn open(&self, image: &Path, more: Vec<Patch>, bad: Vec<u64>) -> Shown {
        self.print(image);
        open_own(image, [more, self.patches.clone()].concat(), bad)
    }

    /// The engine has counted a wrong checksum of a node on @shown, which was opened with these marks;
    /// without any mark, none.
    fn assert_met(&self, shown: &Shown) {
        let known = damage(&shown.root);
        let met = known
            .signs(Origin::Found)
            .any(|sign| *sign == Sign::Error("bset_bad_csum"));
        let (btree, at) = (self.btree, &self.at);
        assert_eq!(met, !at.is_empty(), "{btree} at {at:?}: {known:?}");
    }
}

/// The checksum of @node's first bset wrong and nothing else: every key is what was written, and
/// nobody can know.
fn csum_only(image: &[u8], node: &Node) -> Case {
    Case::patched(
        format!(
            "{} node at {}, level {}, its checksum alone wrong",
            name(node),
            node.at,
            node.level
        ),
        vec![(node.at as u64, vec![image[node.at] ^ 1])],
    )
}

/// The inode @inum gone, its key made a deleted one in its place, the checksum right.
fn inode_gone(image: &[u8], nodes: &[Node], inum: u64) -> Vec<Patch> {
    let of = |key: &Bkey| key.p.offset == inum;
    let patches = retyped(image, nodes, Btree::inodes, of, BkeyType::deleted);
    assert!(!patches.is_empty(), "no key of inode {inum}");
    patches
}

/// @image's superblocks with the root of @from recorded as that of @to, checksums right.
fn relabelled(image: &[u8], from: Btree, to: Btree) -> Vec<Patch> {
    let relabel = |sb: &mut Vec<u8>| {
        let Some(at) = root_entry(sb, from) else {
            panic!("no root of {:?} in the superblock", from.name());
        };
        sb[at + 2] = to.0 as u8;
    };
    superblocks_with(image, relabel, |_| ())
}

/// What a case's faults are to its answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rule {
    /// The disk is damaged: a wrong answer needs that known when it is given.
    Damaged,
    /// The disk is sound and a read fails: a wrong answer needs that known when it is given, and
    /// nothing says damage.
    Sound,
}

impl Rule {
    /// The least a wrong answer must come with.
    fn needs(self) -> State {
        match self {
            Rule::Damaged => State::Damaged,
            Rule::Sound => State::Unread,
        }
    }
}

/// Every [`End`].
const ENDS: [End; 10] = [
    End::Right,
    End::RightKnown,
    End::Failed,
    End::Refused,
    End::WrongKnown,
    End::WrongSilent,
    End::WrongFile,
    End::FalseAlarm,
    End::Timeout,
    End::Crash,
];

/// How a case ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum End {
    Right,
    /// The undamaged image's answers, damage or a failed read shown.
    RightKnown,
    /// No wrong answer, but calls that failed.
    Failed,
    /// It did not open.
    Refused,
    /// Wrong answers, each with what the rule needs known.
    WrongKnown,
    /// A wrong answer, and nothing said so when it was given.
    WrongSilent,
    /// A file that nothing was said of opened and gave wrong bytes.
    WrongFile,
    /// A sound disk called damaged.
    FalseAlarm,
    /// The time limit, no answer before it wrong without being known.
    Timeout,
    /// The process died, or the engine panicked.
    Crash,
}

fn end_text(end: End) -> &'static str {
    match end {
        End::Right => "right",
        End::RightKnown => "right, but known",
        End::Failed => "a call failed",
        End::Refused => "not opened",
        End::WrongKnown => "wrong, known",
        End::WrongSilent => "WRONG AND SILENT",
        End::WrongFile => "WRONG FILE GIVEN",
        End::FalseAlarm => "SOUND, CALLED DAMAGED",
        End::Timeout => "TIMEOUT",
        End::Crash => "CRASH",
    }
}

/// What a child tells its parent, each with a state and a note: a wrong answer, then one of the
/// others as the case ends.
const WRONG: &str = "wrong";
/// The same, of a folder's listing.
const WRONG_FOLDER: &str = "wrong folder";
const WALKED: &str = "walked";
const CALL_FAILED: &str = "call failed";
const REFUSED: &str = "refused";
const CRASHED: &str = "crashed";
/// A file held back, its note the kind and the path; and one given out with wrong bytes.
const HELD_BACK: &str = "held";
const WRONG_FILE: &str = "wrong file";
/// A file opened though it cannot be verified: right, or a read of it failed, its note the path; or not what the
/// undamaged image has.
const GIVEN_RIGHT: &str = "given right";
const GIVEN_FAILING: &str = "given failing";
const GIVEN_WRONG: &str = "given wrong";
/// What the child that asks nobody tells of a file of the undamaged image: other bytes or none of
/// that name, or a read that fails. The last line has the case's end.
const RAW_WRONG: &str = "raw wrong";
const RAW_FAILED: &str = "raw failed";
const RAW_DONE: &str = "raw done";

fn tell(what: &str, state: State, note: &str) {
    let note = note.replace(['\n', '\t'], " ");
    println!("\n{TO_PARENT}{what}\t{state:?}\t{note}");
}

/// A line of [`tell`]'s.
fn told(line: &str) -> (&str, State, &str) {
    let mut words = line.splitn(3, '\t');
    let mut word = || words.next().unwrap_or_else(|| panic!("{line}"));
    let (what, state) = (word(), word());
    let state = [State::NothingMet, State::Unread, State::Damaged]
        .into_iter()
        .find(|s| format!("{s:?}") == state)
        .unwrap_or_else(|| panic!("{line}"));
    (what, state, word())
}

/// The child: walks the image undamaged, then a case for each line on stdin, its faults as
/// [`faults_text`] writes them.
fn child(image: &Path) {
    let reads = Arc::default();
    let base = walk(image, Faults::default(), None, &reads, None)
        .unwrap_or_else(|e| panic!("{e}"))
        .tree;
    println!("\n{TO_PARENT}ready");
    for line in std::io::stdin().lines() {
        let faults = parse_faults(&line.unwrap());
        reads.lock().unwrap().clear();
        match walk(image, faults, None, &reads, Some(&base)) {
            // A panic in the open; one in a later call ends the walk's own next call.
            Err(e) if e.contains("poisoned") => {
                tell(CRASHED, State::NothingMet, &e);
                return;
            }
            Err(e) => tell(REFUSED, State::NothingMet, &e),
            Ok(seen) => {
                let what = if seen.errors.is_empty() {
                    WALKED
                } else {
                    CALL_FAILED
                };
                for (path, kind) in &seen.held {
                    tell(HELD_BACK, State::NothingMet, &format!("{kind:?} {path}"));
                }
                for (path, given) in &seen.given {
                    let (what, note) = match given {
                        Given::Right => (GIVEN_RIGHT, path),
                        Given::Failing => (GIVEN_FAILING, path),
                        Given::Wrong(what) => (GIVEN_WRONG, what),
                    };
                    tell(what, seen.damage.state(), note);
                }
                if let Some(what) = &seen.wrong_file {
                    tell(WRONG_FILE, seen.damage.state(), what);
                }
                tell(what, seen.damage.state(), &note(&seen));
            }
        }
    }
}

/// The regular files of @vol by path, symlinks left out: their bytes, or none if a read failed.
fn raw_files(
    vol: &mut Volume,
    dir: SubvolInum,
    path: &str,
    above: &mut Vec<SubvolInum>,
    files: &mut BTreeMap<String, Option<Vec<u8>>>,
) {
    if above.contains(&dir) {
        return;
    }
    // A folder that does not list: its files are missing from @files.
    let Ok(entries) = vol.read_dir(dir) else {
        return;
    };
    above.push(dir);
    for entry in entries {
        let below = format!("{path}/{}", entry.name.to_string_lossy());
        match vol.stat(entry.inum).map(|st| (st.kind, st.size)) {
            Ok((Ino::Dir, _)) => raw_files(vol, entry.inum, &below, above, files),
            Ok((Ino::File, size)) => {
                // A damaged size is no reason to ask for that much memory.
                let mut data = vec![0; size.min(RAW_FILE_MAX) as usize];
                let read = vol.read_at(entry.inum, 0, &mut data).ok();
                files.insert(below, read.map(|_| data));
            }
            Ok(_) => {}
            Err(_) => {
                files.insert(below, None);
            }
        }
    }
    above.pop();
}

/// The files of @image with @faults, read below the app, which nobody asks whether they can be
/// trusted.
fn raw_walk(image: &Path, faults: Faults) -> Result<BTreeMap<String, Option<Vec<u8>>>, String> {
    let dev = overlay(image, faults, None, &Arc::default());
    let engine = abfs_fs_read::open_engine(&[dev], None).map_err(|e| e.to_string())?;
    let mut vol = Volume::new(engine).map_err(|e| e.to_string())?;
    let mut files = BTreeMap::new();
    let root = vol.root();
    raw_files(&mut vol, root, "", &mut Vec::new(), &mut files);
    if let Err(e) = vol.close().result {
        println!("damage: {e}");
    }
    Ok(files)
}

/// The other child: for each case, what each file would have given had it been opened.
fn raw_child(image: &Path) {
    abfs_fs_read::init();
    let base = raw_walk(image, Faults::default()).unwrap_or_else(|e| panic!("{e}"));
    println!("\n{TO_PARENT}ready");
    for line in std::io::stdin().lines() {
        if let Ok(files) = raw_walk(image, parse_faults(&line.unwrap())) {
            for (path, want) in &base {
                match files.get(path) {
                    Some(got) if got == want => {}
                    Some(None) => tell(RAW_FAILED, State::NothingMet, path),
                    _ => tell(RAW_WRONG, State::NothingMet, path),
                }
            }
        }
        tell(RAW_DONE, State::NothingMet, "");
    }
}

/// What failed and what was known at the end of a walk, on one line.
fn note(seen: &Seen) -> String {
    let mut note = String::new();
    if let Some(e) = seen.errors.first() {
        write!(note, "{} failed: {e}; ", seen.errors.len()).unwrap();
    }
    for origin in [Origin::Recorded, Origin::Found, Origin::Unread] {
        if seen.damage.has(origin) {
            write!(note, "{}; ", seen.damage.line(origin)).unwrap();
        }
    }
    note
}

/// @faults as words: `offset=hex` a patch, `!offset` a place never read, `?offset` one that fails
/// once.
fn faults_text(faults: &Faults) -> String {
    let patches = faults.patches.iter().map(|(at, bytes)| {
        let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        format!("{at}={hex}")
    });
    let bad = faults.bad.iter().map(|at| format!("!{at}"));
    let once = faults.bad_once.iter().map(|at| format!("?{at}"));
    patches.chain(bad).chain(once).collect::<Vec<_>>().join(" ")
}

fn parse_faults(line: &str) -> Faults {
    let mut faults = Faults::default();
    for word in line.split(' ') {
        if let Some(at) = word.strip_prefix('!') {
            faults.bad.push(at.parse().unwrap());
        } else if let Some(at) = word.strip_prefix('?') {
            faults.bad_once.push(at.parse().unwrap());
        } else {
            let (at, hex) = word.split_once('=').unwrap();
            let bytes = (0..hex.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
                .collect();
            faults.patches.push((at.parse().unwrap(), bytes));
        }
    }
    faults
}

/// A child process for cases on an image, and its answers.
struct Runner {
    child: Child,
    stdin: ChildStdin,
    lines: Receiver<String>,
    /// After a timeout or a crash: of no more use.
    spent: bool,
}

impl Runner {
    /// The child @kind, [`CHILD_ENV`] or [`RAW_ENV`], on @image.
    fn start(image: &Path, kind: &str) -> Runner {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .env(kind, image)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let (stdin, stdout) = (child.stdin.take().unwrap(), child.stdout.take().unwrap());
        let (send, lines) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).split(b'\n') {
                let line = String::from_utf8_lossy(&line.unwrap()).into_owned();
                if let Some(text) = line.strip_prefix(TO_PARENT)
                    && send.send(text.to_string()).is_err()
                {
                    return;
                }
            }
        });
        let runner = Runner {
            child,
            stdin,
            lines,
            spent: false,
        };
        let ready = runner.lines.recv_timeout(START_LIMIT);
        assert_eq!(
            ready.as_deref(),
            Ok("ready"),
            "{}: the child",
            image.display()
        );
        runner
    }

    /// What each file would have given in @case: the paths of those with other bytes or none, and of
    /// those whose reads fail. None if that is not known: a timeout or a crash.
    fn raw(&mut self, case: &Case) -> Option<Raw> {
        writeln!(self.stdin, "{}", faults_text(&case.faults)).unwrap();
        let limit = Instant::now() + CASE_LIMIT;
        let mut raw = Raw::default();
        loop {
            let left = limit.saturating_duration_since(Instant::now());
            let Ok(line) = self.lines.recv_timeout(left) else {
                self.spent = true;
                return None;
            };
            let (what, _, path) = told(&line);
            match what {
                RAW_WRONG => raw.wrong.insert(path.to_string()),
                RAW_FAILED => raw.failed.insert(path.to_string()),
                RAW_DONE => return Some(raw),
                _ => panic!("{line}"),
            };
        }
    }

    /// @case judged by @rule.
    fn run(&mut self, case: &Case, rule: Rule) -> Ran {
        writeln!(self.stdin, "{}", faults_text(&case.faults)).unwrap();
        let limit = Instant::now() + CASE_LIMIT;
        let mut lowest = State::Damaged;
        let mut wrong = None;
        let mut wrong_file = None;
        let mut held = Held::new();
        let (mut given, mut wrong_given) = (Tally::default(), Vec::new());
        let mut silent = Vec::new();
        let (end, state, note) = loop {
            let left = limit.saturating_duration_since(Instant::now());
            let line = match self.lines.recv_timeout(left) {
                Ok(line) => line,
                Err(RecvTimeoutError::Timeout) => {
                    break (
                        End::Timeout,
                        State::NothingMet,
                        format!("over {CASE_LIMIT:?}"),
                    );
                }
                Err(RecvTimeoutError::Disconnected) => {
                    break (End::Crash, State::NothingMet, "the process died".into());
                }
            };
            let (what, state, note) = told(&line);
            let end = match what {
                WRONG | WRONG_FOLDER => {
                    if state < rule.needs() {
                        silent.push((what == WRONG_FOLDER, note.to_string()));
                    }
                    if wrong.is_none() || state < lowest {
                        lowest = state;
                        wrong = Some(format!("wrong when {state:?}: {note}; "));
                    }
                    continue;
                }
                HELD_BACK => {
                    let (kind, path) = note.split_once(' ').unwrap();
                    let kind = HELD.iter().position(|k| format!("{k:?}") == kind);
                    held.push((kind.unwrap(), path.to_string()));
                    continue;
                }
                GIVEN_RIGHT | GIVEN_FAILING | GIVEN_WRONG => {
                    match what {
                        GIVEN_RIGHT => given.right += 1,
                        GIVEN_FAILING => given.failed += 1,
                        _ => {
                            given.wrong += 1;
                            wrong_given.push(note.to_string());
                        }
                    }
                    continue;
                }
                WRONG_FILE => {
                    silent.push((false, note.to_string()));
                    wrong_file = Some(format!("given: {note}; "));
                    continue;
                }
                WALKED if state == State::NothingMet && held.is_empty() => End::Right,
                WALKED => End::RightKnown,
                CALL_FAILED => End::Failed,
                REFUSED => End::Refused,
                CRASHED => End::Crash,
                _ => panic!("{line}"),
            };
            break (end, state, note.to_string());
        };
        self.spent = matches!(end, End::Timeout | End::Crash);
        let not_unread = |(kind, _): &(usize, String)| HELD[*kind] != Kind::Unread;
        let damaged = state == State::Damaged
            || (wrong.is_some() && lowest == State::Damaged)
            || held.iter().any(not_unread)
            || given != Tally::default();
        let end = match end {
            End::Crash => End::Crash,
            _ if wrong_file.is_some() => End::WrongFile,
            _ if wrong.is_some() && lowest < rule.needs() => End::WrongSilent,
            _ if rule == Rule::Sound && damaged => End::FalseAlarm,
            End::Timeout => End::Timeout,
            _ if wrong.is_some() => End::WrongKnown,
            end => end,
        };
        let note = wrong_file.unwrap_or_default() + &wrong.unwrap_or_default() + &note;
        Ran {
            end,
            note,
            held,
            given,
            wrong_given,
            silent,
        }
    }
}

impl Drop for Runner {
    fn drop(&mut self) {
        // It may have ended by itself; waiting for it says so either way.
        if let Err(e) = self.child.kill() {
            eprintln!("damage: ending a child: {e}");
        }
        self.child.wait().unwrap();
    }
}

/// What a case came to.
struct Ran {
    end: End,
    note: String,
    held: Held,
    /// The files opened though they cannot be verified, and of those not right what was wrong.
    given: Tally,
    wrong_given: Vec<String>,
    /// The wrong answers that were silent: of a folder or not, and what.
    silent: Vec<(bool, String)>,
}

type Counts = BTreeMap<End, usize>;

/// The files held back in a case: the place of the kind in [`HELD`], and the path.
type Held = Vec<(usize, String)>;

/// See [`Runner::raw`].
#[derive(Default)]
struct Raw {
    wrong: BTreeSet<String>,
    failed: BTreeSet<String>,
}

/// Of the files held back with one kind, how many would have been wrong, would have failed, or
/// were right, and of those opened though they cannot be verified how many were; symlinks held back and the files of cases with nothing to compare apart.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Tally {
    wrong: usize,
    failed: usize,
    right: usize,
    unknown: usize,
}

impl Tally {
    fn add(&mut self, more: &Tally) {
        self.wrong += more.wrong;
        self.failed += more.failed;
        self.right += more.right;
        self.unknown += more.unknown;
    }

    fn given_text(&self) -> String {
        format!(
            "opened unverified: {} wrong, {} failing, {} right",
            self.wrong, self.failed, self.right
        )
    }
}

/// For each kind of [`HELD`].
type Tallies = [Tally; HELD.len()];

fn tally(held: &Held, raw: Option<&Raw>, links: &BTreeSet<String>, into: &mut Tallies) {
    for (kind, path) in held {
        let into = &mut into[*kind];
        *match raw {
            _ if links.contains(path) => &mut into.unknown,
            None => &mut into.unknown,
            Some(raw) if raw.wrong.contains(path) => &mut into.wrong,
            Some(raw) if raw.failed.contains(path) => &mut into.failed,
            Some(_) => &mut into.right,
        } += 1;
    }
}

fn tallies_text(tallies: &Tallies) -> String {
    let texts = HELD.iter().zip(tallies).map(|(kind, t)| {
        format!(
            "{kind:?}: {} wrong, {} failing, {} right, {} not compared",
            t.wrong, t.failed, t.right, t.unknown
        )
    });
    texts.collect::<Vec<_>>().join("; ")
}

/// What the cases of a kind came to.
#[derive(Default)]
struct Total {
    ends: Counts,
    held: Tallies,
    /// The files opened though they cannot be verified.
    given: Tally,
}

/// What the cases of one [`run`] came to.
struct Cases {
    held: Tallies,
    given: Tally,
    silent: Vec<Silent>,
}

/// The symlinks below @dir, by path as a walk has them: no undamaged bytes to compare with.
fn symlinks(dir: &Path, path: &str, into: &mut BTreeSet<String>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let entry = entry.unwrap();
        let below = format!("{path}/{}", entry.file_name().to_str().unwrap());
        let kind = entry.file_type().unwrap();
        if kind.is_dir() {
            symlinks(&entry.path(), &below, into);
        } else if kind.is_symlink() {
            into.insert(below);
        }
    }
}

/// A wrong answer that nothing said is wrong.
struct Silent {
    case: String,
    folder: bool,
    note: String,
}

/// What wrong answers may be silent, by the btree damaged and whether a folder's listing or a file is
/// wrong: only under a checksum that fits, which is what the disk says (docs/gaps.md G38).
const LIMITS: [(Btree, bool, &str); 4] = [
    (Btree::dirents, true, "a name lost or changed"),
    (Btree::inodes, true, "a size or date changed"),
    (
        Btree::inodes,
        false,
        "a size longer, or shorter within the last block",
    ),
    (Btree::extents, false, "a key that leads to other data"),
];

/// Every one of @silent, met with nodes of @btree damaged under a checksum that fits, printed with
/// the limit it falls under. Whether each has one.
fn within_limits(btree: Btree, silent: &[Silent]) -> bool {
    let mut within = true;
    for Silent { case, folder, note } in silent {
        let limit = LIMITS.iter().find(|l| (l.0, l.1) == (btree, *folder));
        match limit {
            Some((_, _, limit)) => println!("damage: limit, {limit}: counted: {case}: {note}"),
            None => {
                println!("damage: FAIL: WRONG AND SILENT, and no limit named: {case}: {note}");
                within = false;
            }
        }
    }
    within
}

/// @cases run on @image, judged by @rule, printed and counted in @total too. Each file that opened though it
/// cannot be verified and was not right is named.
fn run(name: &str, image: &Path, rule: Rule, cases: &[Case], total: &mut Total) -> Cases {
    let start = Instant::now();
    let mut counts = Counts::new();
    let mut tallies = Tallies::default();
    let mut all_given = Tally::default();
    let mut all_silent = Vec::new();
    let mut links = BTreeSet::new();
    symlinks(&image.with_file_name("tree"), "", &mut links);
    let mut runner: Option<Runner> = None;
    let mut below: Option<Runner> = None;
    for case in cases {
        let Ran {
            end,
            note,
            held,
            given,
            wrong_given,
            silent,
        } = runner
            .get_or_insert_with(|| Runner::start(image, CHILD_ENV))
            .run(case, rule);
        all_silent.extend(silent.into_iter().map(|(folder, note)| Silent {
            case: format!("{name}: {}", case.what),
            folder,
            note,
        }));
        let raw = below
            .get_or_insert_with(|| Runner::start(image, RAW_ENV))
            .raw(case);
        runner = runner.filter(|r| !r.spent);
        below = below.filter(|r| !r.spent);
        let mut of_case = Tallies::default();
        tally(&held, raw.as_ref(), &links, &mut of_case);
        tally(&held, raw.as_ref(), &links, &mut tallies);
        tally(&held, raw.as_ref(), &links, &mut total.held);
        all_given.add(&given);
        total.given.add(&given);
        for what in wrong_given {
            println!(
                "damage: unverified: a wrong file: {name}: {}: {what}",
                case.what
            );
        }
        *counts.entry(end).or_default() += 1;
        *total.ends.entry(end).or_default() += 1;
        let mut told = String::new();
        if !held.is_empty() {
            write!(told, "held back: {}; ", tallies_text(&of_case)).unwrap();
        }
        if given != Tally::default() {
            write!(told, "{}; ", given.given_text()).unwrap();
        }
        println!(
            "damage: case: {name}: {}: {}: {told}{note}",
            case.what,
            end_text(end)
        );
    }
    let ends: Vec<String> = counts
        .iter()
        .map(|(end, n)| format!("{n} {}", end_text(*end)))
        .collect();
    println!(
        "damage: {name}: counted: {} cases: {}; files held back: {}; {} ({:.1} s)",
        cases.len(),
        ends.join("; "),
        tallies_text(&tallies),
        all_given.given_text(),
        start.elapsed().as_secs_f32()
    );
    Cases {
        held: tallies,
        given: all_given,
        silent: all_silent,
    }
}

/// The nodes of the btrees on the way to a file: all are in the smoke image, inner ones only in the many image.
const ON_THE_WAY: [Btree; 5] = [
    Btree::dirents,
    Btree::inodes,
    Btree::extents,
    Btree::subvolumes,
    Btree::snapshots,
];

/// The checksum alone wrong, of each node of @btree of the image @kind; of the many image the inner nodes only: what
/// is on the way of cannot be verified, opens and is right. How many cases.
fn check_kind(kind: &str, btree: Btree) -> usize {
    let image = Image::of(kind);
    let is_asked = |n: &&Node| n.btree == btree && (n.level > 0 || kind != "many");
    let nodes = image.nodes.iter().filter(is_asked);
    let cases: Vec<Case> = nodes.map(|n| csum_only(&image.bytes, n)).collect();
    let name = format!("{kind} {}, a checksum alone wrong", btree.name().unwrap());
    let nr = cases.len();
    let mut total = Total::default();
    for case in cases {
        let what = case.what.clone();
        let ran = run(&name, &image.path, Rule::Damaged, &[case], &mut total);
        let Tally {
            wrong,
            failed,
            right,
            ..
        } = ran.given;
        assert!(
            wrong == 0 && failed == 0 && right > 0,
            "{name}: {what}: {:?}",
            ran.given
        );
        assert_eq!(ran.held, Tallies::default(), "{name}: {what}");
    }
    kinds_ended(&name, &total);
    nr
}

/// A key of a file's extents gone from the image @kind, the checksum right: the file is held back as damaged. How the
/// image is laid out decides of which file a key can be taken out.
fn check_kind_gone(kind: &str) {
    let [damaged, unread] = [0, 1];
    let image = Image::of(kind);
    let shown = Shown::open(&image.path, Faults::default());
    let gone: Vec<Case> = ["random-1m.bin", "large-5m.bin"]
        .into_iter()
        .filter_map(|file| {
            let patches = extent_gone(&image.bytes, &image.nodes, shown.inum(file))?;
            let what = format!("an extent of {file} gone, checksum right");
            Some(Case::patched(what, patches))
        })
        .collect();
    shown.close();
    let file = image.path.file_name().unwrap().to_str().unwrap();
    let name = format!("{file} extents, a key gone and the checksum right");
    assert!(!gone.is_empty(), "{name}: of no file");
    let mut total = Total::default();
    let Cases { held, given, .. } = run(&name, &image.path, Rule::Damaged, &gone, &mut total);
    let one_each = Tally {
        wrong: gone.len(),
        ..Tally::default()
    };
    assert_eq!(held[damaged], one_each, "{name}");
    assert_eq!(held[unread], Tally::default(), "{name}");
    assert_eq!(given, Tally::default(), "{name}");
    kinds_ended(&name, &total);
}

fn kinds_ended(name: &str, total: &Total) {
    for end in [End::WrongFile, End::WrongSilent, End::Crash] {
        assert_eq!(total.of(end), 0, "{name}: {}", end_text(end));
    }
    println!(
        "damage: kinds: ok: {name}: files held back: {}; {}",
        tallies_text(&total.held),
        total.given.given_text()
    );
}

/// The unclean image as it was after a flush with room after it in its bucket, then a block lost and one more entry.
/// The journal is read whole. If that entry was flushed, something that was saved is not shown: unread. If it is
/// torn or was never flushed, a plain pull left it: all right.
fn check_journal_hole(image: &Path, journal: &[Entry]) {
    let bytes = std::fs::read(image).unwrap();
    let sb = Sb::<Unvalidated>::from_bytes(&bytes[SB_AT..]).unwrap();
    let bucket = usize::from(sb_member(sb, 0).unwrap().bucket_size.get()) * SECTOR;
    let block = usize::from(sb.block_size.get()) * SECTOR;
    let after = |e: &Entry| (e.at + e.len).next_multiple_of(block);
    let room = |e: &Entry| after(e) + 2 * block <= e.at - e.at % bucket + bucket;
    let last = journal.iter().rposition(|e| e.flush && room(e)).unwrap();
    // One without keys, in one block.
    let mut entry = bytes[journal[last].at..][..size_of::<Head<Jset>>()].to_vec();
    // Its u64s: after the number, the version and the flags.
    entry[offset_of!(Head<Jset>, seq) + 16..][..4].fill(0);
    let gone = journal[last + 1..]
        .iter()
        .map(|e| (e.at as u64, vec![0; e.len]));
    let after = after(&journal[last]) as u64;
    for (flush, torn) in [(true, false), (true, true), (false, false)] {
        let more = [
            (after, vec![0; block]),
            (after + block as u64, entry_after(&entry, 2, flush, torn)),
        ];
        let shown = open_own(image, gone.clone().chain(more).collect(), Vec::new());
        let saved = flush && !torn;
        // Nothing failed to be read.
        let state = DiskState::NoDamageRecorded;
        assert_eq!(shown.state(), state, "flushed {flush}, torn {torn}");
        assert_eq!(shown.cut_off(), saved, "flushed {flush}, torn {torn}");
        shown.close();
    }
    println!("damage: unclean, a hole in the newest bucket: ok: unread if a flush is after it");
}

/// The unclean image with the newest flush of its journal saying that the entries before it are to be replayed too, as
/// a writer in the middle of its work leaves them. All right: nothing is damaged. One of them with a wrong checksum: damage
/// is found from the open on, and any file may be concerned, so each that is opened is listed as not verified.
fn check_journal_wrong(image: &Path, journal: &[Entry]) {
    const BEFORE: usize = 2;
    let bytes = std::fs::read(image).unwrap();
    let newest = journal.iter().rposition(|e| e.flush).unwrap();
    let (first, wrong) = (journal[newest - BEFORE].seq, &journal[newest - 1]);
    let newest = &journal[newest];
    let mut room = vec![0u64; newest.len.div_ceil(size_of::<u64>())];
    let made = plain_bytes_mut(&mut room[..]);
    made[..newest.len].copy_from_slice(&bytes[newest.at..][..newest.len]);
    let jset = Jset::<Unvalidated>::from_bytes_mut(made).unwrap();
    jset.last_seq = first.into();
    jset.csum = csum_vstruct(None, jset.csum_type(), jset.nonce(), jset);
    let more = (newest.at as u64, made[..newest.len].to_vec());
    // Its checksum, with which it begins: a key that makes no sense could keep the disk from opening.
    let flipped = (wrong.at as u64, vec![bytes[wrong.at] ^ 1]);
    for (patches, kind) in [
        (vec![more.clone()], None),
        (vec![more, flipped], Some(DoubtKind::Unverified)),
    ] {
        let shown = open_own(image, patches, Vec::new());
        let state = kind.map_or(DiskState::NoDamageRecorded, |_| DiskState::IndexDamaged);
        assert_eq!(shown.state(), state, "at the open");
        let top = shown.top();
        let rows = shown.list(&top).unwrap();
        let (_, folder, _) = rows
            .iter()
            .find(|row| row.0 != "lost+found")
            .expect("a folder");
        let files = shown.list(folder).unwrap();
        let (name, file, _) = files.iter().find(|row| !row.2).expect("a file");
        assert_eq!(shown.doubt(file), kind, "{name}");
        let read = shown.read(file).map(|_| ()).map_err(|e| e.kind);
        assert_eq!(read, Ok(()), "{name}");
        let list = listed_of(api::snapshot().disks[0].listed);
        let is = list.iter().map(|(what, kind, _)| (*what, *kind));
        let want = kind.map(|_| (What::File, Kind::Unverified));
        assert_eq!(Vec::from_iter(is), Vec::from_iter(want), "{name}");
        assert_eq!(shown.state(), state, "after a read");
        shown.close();
    }
    println!(
        "damage: unclean, an entry to be replayed wrong: ok: damage found, a file not verified"
    );
}

/// The entry of a file of the smoke image leads to the symlink to another, whose nodes are marked: that the
/// name leads to the wrong one is told of the symlink, not of the file at its end, which is only not verified.
fn check_whose_loss(image: &Path, bytes: &[u8], nodes: &[Node]) {
    const NAME: &str = "large-5m.bin";
    const DT_LNK: u8 = 10;
    let shown = Shown::open(image, Faults::default());
    let link = shown.inum(&LINK[1..]);
    shown.close();
    let entries = entries_of(bytes, nodes, ROOT);
    let of = entries.values().find(|at| entry_name(bytes, **at) == NAME);
    let &(node, (from, to), value) = of.expect("its entry");
    let mut bset = bytes[from..to].to_vec();
    let value = value - from;
    bset[value..value + TARGET].copy_from_slice(&link.to_le_bytes());
    bset[value + TARGET] = DT_LNK;
    let made = summed(&bset, from == node.at, from - node.at).unwrap();
    let marks = Marks::all(bytes, nodes, Btree::extents);
    let shown = marks.open(image, vec![(from as u64, made)], Vec::new());
    let id = shown.id(NAME);
    assert_eq!(id, shown.id(&LINK[1..]), "one inode");
    let e = shown.read(&id).unwrap_err();
    assert_eq!(e.kind, Kind::Damaged, "{e}");
    let list = || listed_of(api::snapshot().disks[0].listed);
    let of_link = (What::File, Kind::Damaged, Some(LINK.to_string()));
    let listed = list();
    assert_eq!(listed, std::slice::from_ref(&of_link));
    shown.read(&shown.id(&LINKED[1..])).unwrap();
    let of_file = (What::File, Kind::Unverified, Some(LINKED.to_string()));
    let listed = list();
    assert_eq!(listed, [of_link, of_file]);
    shown.close();
    println!("damage: a symlink's loss and its file's: ok: each told of its own");
}

/// Symlinks of a folder lead through an entry that is gone from a node with a wrong checksum, which is on the way to
/// nothing else: they are left out. Nothing failed for them and nothing is said of their folder, but the disk's
/// sentence says that files may be missing.
fn check_link_ends_in_a_marked_folder(image: &Path, bytes: &[u8], nodes: &[Node]) {
    const FOLDER: &str = "many";
    let shown = Shown::open(image, Faults::default());
    let nested = shown.inum("nested");
    let (folder, folder_inum) = (shown.id(FOLDER), shown.inum(FOLDER));
    shown.close();
    let entries = entries_of(bytes, nodes, nested);
    let of = entries
        .iter()
        .find(|(_, at)| entry_name(bytes, **at) == "level1");
    let (&place, &(node, ..)) = of.expect("the entry nested/level1");
    let of_root = entries_of(bytes, nodes, ROOT);
    assert!(
        of_root.values().all(|(of, ..)| of.at != node.at),
        "on the way to the symlinks"
    );
    let in_folder = entries_of(bytes, nodes, folder_inum);
    let number = |at: &EntryAt<'_>| {
        let name = entry_name(bytes, *at);
        name.strip_prefix("to-folder-")?.parse::<u32>().ok()
    };
    // Odd ones lead to /nested/level1.
    let links: Vec<u64> = in_folder
        .values()
        .filter(|at| at.0.at != node.at && number(at).is_some_and(|n| n % 2 == 1))
        .map(|(.., value)| u64::from_le_bytes(bytes[*value..][..TARGET].try_into().unwrap()))
        .collect();
    assert!(
        !links.is_empty(),
        "each symlink is in the node of its target"
    );
    // Even ones lead to /nested, which is judged by their entries too: those of the node are gone as well.
    let beside: BTreeSet<u64> = in_folder
        .iter()
        .filter(|(_, at)| at.0.at == node.at && number(at).is_some())
        .map(|(&place, _)| place)
        .collect();
    let of = |key: &Bkey| {
        let (dir, at) = (key.p.inode, key.p.offset);
        (dir, at) == (nested, place) || dir == folder_inum && beside.contains(&at)
    };
    let mut patches = retyped(bytes, nodes, Btree::dirents, of, BkeyType::deleted);
    patches.iter_mut().for_each(|(_, made)| made[0] ^= 1);
    let shown = open_own(image, patches, Vec::new());
    shown.list(&folder).unwrap();
    for link in &links {
        let id = format!("{}:1:{link}", shown.root);
        assert_eq!(shown.doubt(&id), Some(DoubtKind::Unverified), "{id}");
    }
    let warning = shown.warning(&folder);
    assert_eq!(warning, Some(texts::index_damaged(false, true)));
    shown.close();
    println!(
        "damage: symlinks that end in a folder with a marked node: ok: {} of {FOLDER} not verified",
        links.len()
    );
}

/// A file of a copy of @image is open when the node with its extents gets a wrong checksum, which the engine meets
/// when it reads the node again, having freed the memory: it is read on, and from then on it is in the list.
fn check_open_and_read_again(image: &Path, bytes: &[u8], nodes: &[Node], copy: &Path) {
    const FILE: &str = "large-5m.bin";
    const PIECE: usize = 4096;
    // A round frees an eighth of the nodes, and none read since the one before.
    const ROUNDS: usize = 100;
    std::fs::copy(image, copy).unwrap();
    let shown = Shown::open(copy, Faults::default());
    let (id, inum) = (shown.id(FILE), shown.inum(FILE));
    let has = |node: &&Node| {
        let mut keys = node.bsets.iter().flat_map(|bset| keys(bytes, node, *bset));
        keys.any(|(_, key)| key.p.inode == inum)
    };
    let of_file = leaves(nodes, Btree::extents).find(has);
    let at = of_file.expect("a node with its extents").at;
    let opened = api::open(id, "r").unwrap();
    let first = api::read(opened.handle, 0, PIECE).unwrap();
    let file = std::fs::File::options().write(true).open(copy).unwrap();
    file.write_all_at(&[bytes[at] ^ 1], at as u64).unwrap();
    let before = shown.reads.lock().unwrap().len();
    for _ in 0..ROUNDS {
        run_shrinkers(Flags::empty(), true);
    }
    let read = api::read(opened.handle, 0, PIECE);
    let again = shown.reads.lock().unwrap()[before..].contains(&(at as u64));
    assert!(again, "the node was not read again");
    assert!(read.unwrap() == first, "read on after the node failed");
    let list = listed_of(api::snapshot().disks[0].listed);
    let is = (What::File, Kind::Unverified, Some(format!("/{FILE}")));
    assert_eq!(list, [is]);
    api::release(opened.handle).unwrap();
    shown.close();
    std::fs::remove_file(copy).unwrap();
    println!(
        "damage: a node wrong when it is read again: ok: the open file is read on, and listed"
    );
}

/// An image with faults opened here, not in a child, and asked call by call.
struct Shown {
    root: String,
    /// The offsets read so far.
    reads: Arc<Mutex<Vec<u64>>>,
}

/// A row: the name, the document's id, whether it is a folder.
type Row = (String, String, bool);

impl Shown {
    fn open(image: &Path, faults: Faults) -> Shown {
        let reads = Arc::default();
        let dev = overlay(image, faults, None, &reads);
        let root = api::open_source(dev, "shown".into()).unwrap_or_else(|e| panic!("{e}"));
        Shown { root, reads }
    }

    fn close(self) {
        api::close(self.root).unwrap();
    }

    /// The state the screen shows of the one disk open.
    fn state(&self) -> DiskState {
        let disks = api::snapshot().disks;
        assert_eq!(disks.len(), 1, "{disks:?}");
        disks[0].state
    }

    fn top(&self) -> String {
        format!("{}:1:4096", self.root)
    }

    fn list(&self, id: &str) -> Result<Vec<Row>, AppError> {
        let table = api::children(id.to_string(), None)?;
        let column = |name: &str| table.columns.iter().position(|c| c == name).unwrap();
        let (doc, name, kind) = (
            column("document_id"),
            column("_display_name"),
            column("mime_type"),
        );
        let text = |v: &Value| match v {
            Value::Str(s) => s.clone(),
            v => panic!("{v:?}"),
        };
        let rows = table.rows.iter();
        Ok(rows
            .map(|r| (text(&r[name]), text(&r[doc]), text(&r[kind]) == mime::DIR))
            .collect())
    }

    /// Whether it is said that the last changes are lost, in the text too.
    fn cut_off(&self) -> bool {
        let is = api::snapshot().disks[0].cut_off;
        let status = api::status();
        let said = status.contains("The last changes were cut off and are lost.");
        assert_eq!(said, is, "{status}");
        is
    }

    /// What is told above the entries of the folder @id, listed for it.
    fn warning(&self, id: &str) -> Option<String> {
        let table = api::children(id.to_string(), None);
        table.unwrap_or_else(|e| panic!("{id}: {e}")).warning
    }

    /// The id of the document at @path from the root, each folder on the way listed.
    fn id(&self, path: &str) -> String {
        path.split('/').fold(self.top(), |dir, name| {
            let rows = self.list(&dir).unwrap_or_else(|e| panic!("{path}: {e}"));
            let row = rows.into_iter().find(|r| r.0 == name);
            row.unwrap_or_else(|| panic!("{path}: not listed")).1
        })
    }

    /// The inode's number of the document at @path, the last part of its id.
    fn inum(&self, path: &str) -> u64 {
        let id = self.id(path);
        id.rsplit(':').next().unwrap().parse().unwrap()
    }

    fn doubt(&self, id: &str) -> Option<DoubtKind> {
        api::doubt(id.to_string())
            .unwrap_or_else(|e| panic!("{id}: {e}"))
            .map(|d| d.kind)
    }

    /// The whole file @id, or why it is not given.
    fn read(&self, id: &str) -> Result<Vec<u8>, AppError> {
        let opened = api::open(id.to_string(), "r")?;
        let mut data = Vec::new();
        let read = loop {
            match api::read(opened.handle, data.len() as u64, READ_SIZE) {
                Ok(piece) if piece.is_empty() => break Ok(data),
                Ok(piece) => data.extend(piece),
                Err(e) => break Err(e),
            }
        };
        api::release(opened.handle).unwrap();
        read
    }
}

/// The offsets of @image's sectors that hold @text and then nothing.
fn sectors_with(image: &[u8], text: &[u8]) -> Vec<usize> {
    let is = |sector: &[u8; SECTOR]| {
        sector.starts_with(text) && sector[text.len()..].iter().all(|b| *b == 0)
    };
    let sectors = image.as_chunks::<SECTOR>().0.iter().enumerate();
    sectors
        .filter(|(_, sector)| is(sector))
        .map(|(i, _)| i * SECTOR)
        .collect()
}

/// An entry of the root folder of the smoke image whose row cannot be made: the others are listed,
/// the folder says that it misses one, and its other files open.
fn check_left_out(image: &Path, bytes: &[u8], nodes: &[Node]) {
    const LINK: &str = "link-to-hello";
    let shown = Shown::open(image, Faults::default());
    let opened_after = shown.reads.lock().unwrap().len();
    let base = shown.list(&shown.top()).unwrap();
    let listed_after = shown.reads.lock().unwrap().len();
    let link = shown.inum(LINK);
    let hello = shown.read(&shown.id("hello.txt")).unwrap();
    const NO_INODE: &str = "random-1m.bin";
    let no_inode = inode_gone(bytes, nodes, shown.inum(NO_INODE));
    let no_text = extent_gone(bytes, nodes, link);
    shown.close();

    let texts = sectors_with(bytes, b"hello.txt");
    assert!(!texts.is_empty(), "the target of {LINK} not found");
    let texts: Vec<u64> = texts.iter().map(|at| *at as u64).collect();
    let patched = |patches: Vec<Patch>| Faults {
        patches,
        ..Faults::default()
    };
    let flipped = texts.iter().map(|&at| (at, vec![bytes[at as usize] ^ 1]));
    let mut cases = vec![
        (
            "the data checksum of a symlink's target wrong",
            LINK,
            patched(flipped.collect()),
            DoubtKind::Damaged,
            None,
        ),
        (
            "a symlink's target unreadable",
            LINK,
            Faults {
                bad: texts.clone(),
                ..Faults::default()
            },
            DoubtKind::Unread,
            None,
        ),
    ];
    // The index is what is wrong in these, so every folder of the disk may be.
    let whole = texts::index_damaged(false, true);
    let whole = Some(whole.as_str());
    let what = "an entry whose inode is gone, checksum right";
    cases.push((what, NO_INODE, patched(no_inode), DoubtKind::Damaged, whole));
    // Its bset may end with a block's end: the damage of one key is then no single damage.
    match no_text {
        Some(patches) => cases.push((
            "the extent of a symlink's target gone, checksum right",
            LINK,
            patched(patches),
            DoubtKind::Damaged,
            whole,
        )),
        None => println!("damage: left out, the extent of {LINK}: counted: 0, it ends a block"),
    }
    for (what, lost, faults, kind, disk) in cases {
        news();
        let shown = Shown::open(image, with_own_list(image, faults));
        assert!(!news(), "{what}: an open is told by who asked for it");
        let top = shown.top();
        let rows = shown.list(&top).unwrap_or_else(|e| panic!("{what}: {e}"));
        assert!(news(), "{what}");
        let damaged = kind == DoubtKind::Damaged;
        let of_folder = texts::left_out(Some(1), damaged);
        let want = [Some(of_folder.as_str()), disk];
        let want: Vec<&str> = want.into_iter().flatten().collect();
        assert_eq!(shown.warning(&top), Some(want.join(" ")), "{what}");
        let other = shown.warning(&shown.id("nested"));
        assert_eq!(other.as_deref(), disk, "{what}: another folder");
        let of_disk = if damaged {
            texts::ROOT_DAMAGED
        } else {
            texts::ROOT_UNREAD
        };
        assert_eq!(summary(), Some(format!("{of_disk}; shown")), "{what}");
        assert!(!news(), "{what}: listed again, and nothing is worse");
        let left = |rows: &[Row]| -> Vec<String> { rows.iter().map(|r| r.0.clone()).collect() };
        let mut want = left(&base);
        want.retain(|name| name != lost);
        assert_eq!(left(&rows), want, "{what}");
        assert_eq!(shown.doubt(&top), Some(kind), "{what}: the folder");
        let id = shown.id("hello.txt");
        assert_eq!(shown.doubt(&id), None, "{what}: hello.txt");
        assert_eq!(shown.read(&id).unwrap(), hello, "{what}: hello.txt");
        shown.close();
        println!("damage: left out, {what}: ok: {lost} not listed, the folder {kind:?}");
    }

    // Wrong data is damage also when another file's could not be read before.
    let shown = Shown::open(image, Faults::default());
    let id = shown.id(NO_INODE);
    let before = shown.reads.lock().unwrap().len();
    shown.read(&id).unwrap();
    let data = shown.reads.lock().unwrap()[before];
    shown.close();
    let flipped = texts.iter().map(|&at| (at, vec![bytes[at as usize] ^ 1]));
    let faults = Faults {
        bad: vec![data],
        ..patched(flipped.collect())
    };
    let shown = Shown::open(image, faults);
    let top = shown.top();
    shown.read(&shown.id(NO_INODE)).expect_err("a failed read");
    shown.list(&top).unwrap();
    assert_eq!(
        shown.doubt(&top),
        Some(DoubtKind::Damaged),
        "after a failure"
    );
    assert_eq!(shown.state(), DiskState::DamageFound);
    shown.close();
    println!("damage: left out, after a read of another file failed: ok: the folder Damaged");

    // Read again, it is there, and the folder misses nothing.
    let once = Faults {
        bad_once: texts,
        ..Faults::default()
    };
    let shown = Shown::open(image, once);
    let top = shown.top();
    assert!(shown.list(&top).unwrap().len() < base.len());
    assert_eq!(shown.doubt(&top), Some(DoubtKind::Unread));
    assert_eq!(shown.list(&top).unwrap().len(), base.len());
    assert_eq!(shown.doubt(&top), None);
    shown.close();

    // A stick gone during the listing: no list, not a short one.
    assert!(listed_after > opened_after, "the listing reads nothing");
    for after in opened_after..listed_after {
        let dev = overlay(image, Faults::default(), Some(after), &Arc::default());
        let root = api::open_source(dev, "gone".into()).unwrap_or_else(|e| panic!("{e}"));
        let e = api::children(format!("{root}:1:4096"), None).unwrap_err();
        assert_eq!(e.kind, Kind::Gone, "{e}");
        api::close(root).unwrap();
    }
    println!(
        "damage: gone during a listing: ok: no list at any of {} reads",
        listed_after - opened_after
    );
}

/// A folder of the links image with symlinks that are not shown anyway, the nodes of the inodes marked: nothing is
/// wrong with the folder for these, and only the disk's sentence says that files may be missing. With the nodes of
/// the extents marked not that either.
fn check_never_shown(image: &Path, reads: &[u64]) {
    let bytes = std::fs::read(image).unwrap();
    for (btree, names) in [(Btree::inodes, true), (Btree::extents, false)] {
        let marks = Marks::all(&bytes, &nodes(&bytes, reads), btree);
        let shown = marks.open(image, Vec::new(), Vec::new());
        let warning = shown.warning(&shown.id("links"));
        assert_eq!(warning, Some(texts::index_damaged(false, names)));
        let counts = api::snapshot().disks[0].listed.expect("a list").counts;
        assert_eq!(counts.folders.met, 0, "{}", marks.btree);
        marks.assert_met(&shown);
        shown.close();
    }
    println!(
        "damage: left out, symlinks never shown, inodes or extents marked: ok: no loss of the folder"
    );
}

/// What is wrong only in the data of a file: said beside the disk's name and above no folder, and once
/// however often it is read. What the disk itself says of its index: above each folder from the open on.
fn check_data_alone(image: &Path, bytes: &[u8], nodes: &[Node]) {
    const FILE: &str = "random-1m.bin";
    let shown = Shown::open(image, Faults::default());
    let id = shown.id(FILE);
    let before = shown.reads.lock().unwrap().len();
    shown.read(&id).unwrap();
    let is_node = |at: u64| nodes.iter().any(|node| node.at as u64 == at);
    let data = shown.reads.lock().unwrap()[before..].to_vec();
    let data = data.into_iter().find(|at| !is_node(*at)).expect("a read");
    shown.close();
    let wrong = vec![(data, vec![bytes[data as usize] ^ 1])];
    for (patches, bad, said) in [
        (wrong, vec![], texts::ROOT_DAMAGED),
        (vec![], vec![data], texts::ROOT_UNREAD),
    ] {
        let shown = open_own(image, patches, bad);
        let id = shown.id(FILE);
        assert_eq!(summary().as_deref(), Some("shown"), "{said}: not met yet");
        news();
        shown.read(&id).expect_err("its data");
        assert!(news(), "{said}");
        for _ in 0..3 {
            shown.read(&id).expect_err("its data");
        }
        assert!(!news(), "{said}: once");
        assert_eq!(summary(), Some(format!("{said}; shown")));
        for folder in [shown.top(), shown.id("nested")] {
            assert_eq!(shown.warning(&folder), None, "{said}: {folder}");
        }
        shown.close();
        println!("damage: a file's data alone: ok: {said:?} beside the name, no folder warns");
    }

    let recorded = superblocks(bytes, |sb| sb.set_has_errors(true));
    let mut disks = vec![("recorded", recorded)];
    for btree in BTREES {
        let marks = Marks::all(bytes, nodes, btree);
        disks.push((marks.btree, marks.patches));
    }
    for (what, patches) in disks {
        let shown = open_own(image, patches, Vec::new());
        for folder in [shown.top(), shown.id("nested")] {
            let warning = shown.warning(&folder).expect("a warning");
            let want = if what == "recorded" {
                "Damage was recorded on this disk earlier. It is reading normally."
            } else {
                "Part of the disk's index is damaged"
            };
            assert!(warning.contains(want), "{what}: {warning}");
        }
        assert_eq!(summary(), Some(format!("{}; shown", texts::ROOT_DAMAGED)));
        shown.close();
        println!("damage: above each folder, {what}: ok: the disk is called damaged");
    }
}

/// The number of the root folder's inode.
const ROOT: u64 = 4096;

/// An entry of a folder in an image: its node, the bset, and where the value is.
type EntryAt<'a> = (&'a Node, (usize, usize), usize);

/// The entries of the folder @dir by their place; that of the newest bset counts.
fn entries_of<'a>(bytes: &[u8], nodes: &'a [Node], dir: u64) -> BTreeMap<u64, EntryAt<'a>> {
    const TYPE: usize = 2;
    let mut entries = BTreeMap::new();
    for node in leaves(nodes, Btree::dirents) {
        for bset in &node.bsets {
            for (at, key) in keys(bytes, node, *bset) {
                let value = usize::from(key.u64s) * size_of::<u64>() - size_of::<Bkey>();
                if key.p.inode == dir && bytes[at.start + TYPE] == BkeyType::dirent.0 as u8 {
                    entries.insert({ key.p.offset }, (node, *bset, at.end - value));
                }
            }
        }
    }
    entries
}

/// How an entry is made bad.
#[derive(Debug, Clone, Copy)]
enum Bad {
    NameAnother,
    SubvolumeNotThere,
}

/// An entry's value: the target, the type, the name, zeroes.
const TARGET: usize = size_of::<u64>();
const NAME: usize = TARGET + 1;

fn entry_name<'a>(bytes: &'a [u8], (_, (_, to), value): EntryAt<'_>) -> &'a str {
    let name = bytes[value + NAME..to].split(|b| *b == 0).next().unwrap();
    std::str::from_utf8(name).unwrap()
}

/// The entry made @bad, the checksum of its bset right.
fn bad_entry(bytes: &[u8], (node, (from, to), value): EntryAt<'_>, bad: Bad) -> Patch {
    const DT_SUBVOL: u8 = 16;
    const NO_SUBVOLUME: u32 = 77;
    const PARENT: u32 = 1;
    let mut bset = bytes[from..to].to_vec();
    let value = value - from;
    match bad {
        Bad::NameAnother => bset[value + NAME] ^= 1,
        Bad::SubvolumeNotThere => {
            let none = [NO_SUBVOLUME.to_le_bytes(), PARENT.to_le_bytes()].concat();
            bset[value..value + TARGET].copy_from_slice(&none);
            bset[value + TARGET] = DT_SUBVOL;
        }
    }
    let made = summed(&bset, from == node.at, from - node.at).unwrap();
    (from as u64, made)
}

/// Each entry of the smoke image's root folder in turn made one that the engine's readdir fails at, the
/// checksum right: its name another, so that it is not at the place of its hash, or its target a subvolume
/// that is not there. The others are listed, wherever it is in the order of the hashes, the first among them.
fn check_bad_entry(image: &Path, bytes: &[u8], nodes: &[Node]) {
    let shown = Shown::open(image, Faults::default());
    let base = shown.list(&shown.top()).unwrap();
    shown.close();
    let entries = entries_of(bytes, nodes, ROOT);
    assert!(entries.len() >= base.len(), "{} entries", entries.len());
    let (link, target) = (&LINK[1..], &LINKED[1..]);
    let of_disk = texts::index_damaged(false, true);
    for (nr, entry) in entries.values().enumerate() {
        let name = entry_name(bytes, *entry);
        for bad in [Bad::NameAnother, Bad::SubvolumeNotThere] {
            let what = format!("entry {nr}, {name}, {bad:?}");
            let shown = open_own(image, vec![bad_entry(bytes, *entry, bad)], Vec::new());
            let top = shown.top();
            let rows = shown.list(&top).unwrap_or_else(|e| panic!("{what}: {e}"));
            // Without its target the symlink leads nowhere.
            let gone = |row: &&Row| row.0 == name || (name == target && row.0 == link);
            let want: Vec<&Row> = base.iter().filter(|row| !gone(row)).collect();
            assert_eq!(rows.iter().collect::<Vec<_>>(), want, "{what}");
            let warning = shown.warning(&top).expect("a warning");
            if name == target {
                assert!(warning.ends_with(&of_disk), "{what}: {warning}");
            } else {
                let of_folder = texts::left_out(Some(1), true);
                assert_eq!(warning, format!("{of_folder} {of_disk}"));
            }
            assert_eq!(shown.doubt(&top), Some(DoubtKind::Damaged), "{what}");
            shown.close();
        }
    }
    println!(
        "damage: one bad entry: ok: each of {} in two ways, the others listed",
        entries.len()
    );
}

/// The folder with many files of the many image, listed first by an id that was kept, as after a replug: the
/// symlinks in it lead up through a folder that no listing named, whose entry is found from its inode. With
/// that entry bad they are left out, and that is told.
fn check_kept_id(image: &Path, bytes: &[u8], nodes: &[Node]) {
    const FOLDER: &str = "many";
    let shown = Shown::open(image, Faults::default());
    let id = shown.id(FOLDER);
    let all = shown.list(&id).unwrap();
    shown.close();
    let is_link = |row: &&Row| row.0.starts_with("to-folder-");
    let links = all.iter().filter(is_link).count();
    assert_eq!((all.len(), links), (10_016, 16));

    let shown = open_own(image, Vec::new(), Vec::new());
    assert_eq!(shown.list(&id).unwrap(), all);
    assert_eq!(shown.warning(&id), None);
    assert_eq!(shown.doubt(&id), None);
    assert_eq!(shown.state(), DiskState::NoDamageRecorded);
    shown.close();

    let entries = entries_of(bytes, nodes, ROOT);
    let mut entries = entries.values();
    let entry = entries.find(|entry| entry_name(bytes, **entry) == FOLDER);
    let entry = *entry.expect("the folder's entry");
    let files: Vec<&Row> = all.iter().filter(|row| !is_link(row)).collect();
    for bad in [Bad::NameAnother, Bad::SubvolumeNotThere] {
        let shown = open_own(image, vec![bad_entry(bytes, entry, bad)], Vec::new());
        let rows = shown.list(&id).unwrap_or_else(|e| panic!("{bad:?}: {e}"));
        assert_eq!(rows.iter().collect::<Vec<_>>(), files, "{bad:?}");
        let left_out = texts::left_out(Some(links as u64), true);
        let want = format!("{left_out} {}", texts::index_damaged(false, true));
        assert_eq!(shown.warning(&id), Some(want), "{bad:?}");
        assert_eq!(shown.doubt(&id), Some(DoubtKind::Damaged), "{bad:?}");
        assert_eq!(shown.state(), DiskState::IndexDamaged, "{bad:?}");
        shown.close();
    }
    println!(
        "damage: a folder listed first by its id: ok: {} rows, and {links} left out if its entry is bad",
        all.len()
    );
}

/// The folder with many files of the many image, one node of its entries unreadable, or two with a sound one
/// between them: the entries in its other nodes are listed, also those behind, and the words are of what
/// could not be read, never of damage. And a node that it shares with other folders.
fn check_gap(image: &Path, bytes: &[u8], nodes: &[Node]) {
    let shown = Shown::open(image, Faults::default());
    let folder = shown.inum("many");
    let ids = ["many", "nested", "nested/level1"].map(|path| shown.id(path));
    let folders: Vec<(u64, String, Vec<Row>)> = [shown.top()]
        .into_iter()
        .chain(ids)
        .map(|id| {
            let inum = id.rsplit(':').next().unwrap().parse().unwrap();
            let rows = shown.list(&id).unwrap();
            (inum, id, rows)
        })
        .collect();
    shown.close();
    // Where the leaf begins, and how many keys each folder has in it.
    type Leaf<'a> = ((u64, u64), &'a Node, BTreeMap<u64, usize>);
    let mut in_leaf: Vec<Leaf> = Vec::new();
    for node in leaves(nodes, Btree::dirents) {
        let mut of = BTreeMap::new();
        let mut first = (u64::MAX, u64::MAX);
        for (_, key) in node.bsets.iter().flat_map(|bset| keys(bytes, node, *bset)) {
            *of.entry({ key.p.inode }).or_insert(0) += 1;
            first = first.min((key.p.inode, key.p.offset));
        }
        in_leaf.push((first, node, of));
    }
    in_leaf.sort_by_key(|(first, ..)| *first);
    let is_shared = |of: &BTreeMap<u64, usize>| of.contains_key(&folder) && of.len() > 1;
    let own: Vec<_> = in_leaf
        .iter()
        .filter(|(_, _, of)| of.contains_key(&folder) && of.len() == 1)
        .collect();
    let shared: Vec<_> = in_leaf.iter().filter(|(_, _, of)| is_shared(of)).collect();
    assert!(own.len() >= 3, "{} nodes of /many alone", own.len());
    assert!(!shared.is_empty(), "no node of /many and another folder");

    let (_, id, all) = &folders[1];
    let known: BTreeSet<&Row> = all.iter().collect();
    let mut cases: Vec<Vec<_>> = own.iter().map(|leaf| vec![*leaf]).collect();
    cases.push(vec![own[0], own[2]]);
    for case in &cases {
        let bad: Vec<u64> = case.iter().map(|(_, node, _)| node.at as u64).collect();
        let has: usize = case.iter().map(|(_, _, of)| of[&folder]).sum();
        let shown = open_own(image, Vec::new(), bad.clone());
        let rows = shown.list(id).unwrap_or_else(|e| panic!("{bad:?}: {e}"));
        assert!(rows.len() < all.len(), "{bad:?}: nothing missing");
        assert!(rows.iter().all(|row| known.contains(row)), "{bad:?}");
        // One more may have its place at each node's end.
        assert!(
            rows.len() + has + bad.len() >= all.len(),
            "{bad:?}: {} of {} entries, {has} keys in the nodes",
            rows.len(),
            all.len()
        );
        let want = format!(
            "{} {}",
            texts::left_out(None, false),
            texts::part_unread(false)
        );
        assert_eq!(shown.warning(id), Some(want), "{bad:?}");
        assert_eq!(shown.doubt(id), Some(DoubtKind::Unread), "{bad:?}");
        assert_eq!(shown.state(), DiskState::Unread, "{bad:?}");
        shown.close();
    }

    for (_, node, of) in &shared {
        let shown = open_own(image, Vec::new(), vec![node.at as u64]);
        for (inum, id, all) in folders.iter().filter(|(inum, ..)| of.contains_key(inum)) {
            let what = format!("{} shared, folder {inum}", node.at);
            let elsewhere = in_leaf
                .iter()
                .any(|(_, other, of)| other.at != node.at && of.contains_key(inum));
            match shown.list(id) {
                Ok(rows) => {
                    assert!(elsewhere, "{what}: listed, and every entry was in it");
                    assert!(rows.len() < all.len(), "{what}: nothing missing");
                    let warning = shown.warning(id).expect("a warning");
                    assert!(warning.starts_with(&texts::left_out(None, false)), "{what}");
                }
                Err(e) => {
                    assert!(!elsewhere, "{what}: {e}");
                    assert_ne!(e.kind, Kind::Damaged, "{what}: {e}");
                }
            }
        }
        assert_eq!(shown.state(), DiskState::Unread, "{}", node.at);
        shown.close();
    }
    println!(
        "damage: a folder with unreadable nodes: ok: {} of its own, two at once, {} shared",
        own.len(),
        shared.len()
    );
}

/// The unclean image without the newest flush of its journal, at @flush: an older state, which is said.
fn check_older_state(image: &Path, flush: usize) {
    let shown = open_own(image, Vec::new(), vec![flush as u64]);
    let warning = shown.warning(&shown.top()).expect("a warning");
    assert!(warning.contains(PART_UNREAD), "{warning}");
    assert!(!warning.contains("damage"), "{warning}");
    assert!(!shown.cut_off(), "not known, as a read failed");
    assert_eq!(summary(), Some(format!("{}; shown", texts::ROOT_UNREAD)));
    shown.close();
    println!("damage: the journal not read whole: ok: above the folder: {warning}");
}

/// The newest of the keys of @btree that are @which, now of a snapshot that there is not ([`moved`]).
fn strayed(
    image: &[u8],
    nodes: &[Node],
    btree: Btree,
    which: impl Fn(&Bkey) -> bool,
) -> Option<Vec<Patch>> {
    moved(image, nodes, btree, which, |place| {
        place.snapshot = NO_SNAPSHOT
    })
}

/// Keys of a snapshot that there is not, the checksums right, in each of @small: an entry of the root folder,
/// the newest version of a folder's inode, and one beside a file's inode. The folder that misses an entry, that
/// of a row with an older date, and the file say so; the files listed beside the entry can be trusted.
fn check_strays(small: &[(PathBuf, Vec<u64>)]) {
    let (mut folders, mut files) = (0, 0);
    for (image, reads) in small {
        let bytes = std::fs::read(image).unwrap();
        let nodes = nodes(&bytes, reads);
        let what = image.file_name().unwrap().to_str().unwrap();
        let shown = Shown::open(image, Faults::default());
        let top = shown.top();
        let base = shown.list(&top).unwrap();
        let (file, inum) = (shown.id("random-1m.bin"), shown.inum("random-1m.bin"));
        let nested = shown.inum("nested");
        shown.close();

        let of_top = |key: &Bkey| key.p.inode == ROOT;
        let patches = strayed(&bytes, &nodes, Btree::dirents, of_top).expect("an entry");
        let shown = open_own(image, patches, Vec::new());
        let rows = shown.list(&top).unwrap();
        assert!(rows.len() < base.len(), "{what}: {rows:?}");
        let warning = format!(
            "{} {}",
            texts::left_out(None, true),
            texts::index_damaged(false, false)
        );
        assert_eq!(shown.warning(&top), Some(warning), "{what}");
        assert_eq!(shown.doubt(&top), Some(DoubtKind::Damaged), "{what}");
        for (name, id, is_folder) in &rows {
            assert!(*is_folder || shown.doubt(id).is_none(), "{what}: {name}");
        }
        shown.close();

        for (name, inum) in [("the root", ROOT), ("nested", nested)] {
            let of = |key: &Bkey| key.p.offset == inum;
            let Some(patches) = strayed(&bytes, &nodes, Btree::inodes, of) else {
                println!(
                    "damage: {what}: {name}: its node cannot store the key of another snapshot"
                );
                continue;
            };
            let shown = open_own(image, patches, Vec::new());
            // Without an older version there is no inode: that is damage in any case.
            if shown.list(&top).is_ok_and(|rows| rows.len() == base.len()) {
                let warning = shown.warning(&top);
                assert_eq!(
                    warning,
                    Some(texts::index_damaged(false, false)),
                    "{what}: {name}"
                );
                folders += 1;
            }
            shown.close();
        }

        // The key before it in the newest bset with one, whatever inode it is of, is lost for that.
        let before = |key: &Bkey| (ROOT + 1..inum).contains(&{ key.p.offset });
        let to = |place: &mut Bpos| (place.offset, place.snapshot) = (inum, NO_SNAPSHOT);
        let Some(patches) = moved(&bytes, &nodes, Btree::inodes, before, to) else {
            println!(
                "damage: {what}: no key before the file's that can be one of another snapshot"
            );
            continue;
        };
        let shown = open_own(image, patches, Vec::new());
        shown.list(&top).unwrap();
        assert_eq!(shown.doubt(&file), Some(DoubtKind::Unverified), "{what}");
        shown.close();
        files += 1;
    }
    assert!(folders > 0, "no older version of a folder's inode");
    assert!(files > 0, "no key beside a file's inode");
    println!(
        "damage: keys of no snapshot: ok: an entry in each of {} images, {files} files with a second inode, \
         {folders} folders with an older one",
        small.len()
    );
}

/// An entry of a snapshot that there is not in the links image, met by a lookup alone: symlinks of a folder lead
/// through it, and are left out. The disk is damaged from then on, and the folder says so.
fn check_stray_looked_up(image: &Path, reads: &[u64]) {
    let bytes = std::fs::read(image).unwrap();
    let nodes = nodes(&bytes, reads);
    let shown = Shown::open(image, Faults::default());
    let nested = shown.inum("nested");
    let links = shown.list(&shown.id("links")).unwrap();
    shown.close();
    let entries = entries_of(&bytes, &nodes, nested);
    let of = entries
        .iter()
        .find(|(_, at)| entry_name(&bytes, **at) == "level1");
    let place = *of.expect("the entry nested/level1").0;
    let of = |key: &Bkey| (key.p.inode, key.p.offset) == (nested, place);
    let patches = strayed(&bytes, &nodes, Btree::dirents, of).expect("the entry's key");
    let shown = open_own(image, patches, Vec::new());
    let folder = shown.id("links");
    assert_eq!(shown.state(), DiskState::NoDamageRecorded, "not met yet");
    let rows = shown.list(&folder).unwrap();
    assert!(rows.len() < links.len(), "{rows:?}");
    assert_eq!(shown.state(), DiskState::IndexDamaged);
    let want = texts::index_damaged(false, false);
    assert_eq!(shown.warning(&folder), Some(want));
    shown.close();
    println!(
        "damage: an entry of no snapshot, looked up: ok: {} symlinks left out, the disk damaged",
        links.len() - rows.len()
    );
}

/// A key of a snapshot that there is not in the last leaf of those with keys of a folder of the many image that has
/// several: found there too. None of its files has extents in several leaves.
fn check_stray_in_a_later_leaf(image: &Path, bytes: &[u8], nodes: &[Node]) {
    let vol = volume(image, Faults::default());
    let base = asked_of(&vol);
    vol.close();
    // Of each folder the last key, and in how many leaves it has one.
    let mut last: BTreeMap<u64, (Bpos, usize)> = BTreeMap::new();
    for node in leaves(nodes, Btree::dirents) {
        let bsets = node.bsets.iter().flat_map(|bset| keys(bytes, node, *bset));
        let mut of: BTreeMap<u64, Bpos> = BTreeMap::new();
        for (_, key) in bsets {
            let at = of.entry({ key.p.inode }).or_insert(key.p);
            *at = key.p.max(*at);
        }
        for (inum, at) in of {
            let (found, leaves) = last.entry(inum).or_insert((at, 0));
            (*found, *leaves) = (at.max(*found), *leaves + 1);
        }
    }
    let mut found = 0;
    for folder in base.iter().filter(|asked| asked.stat.kind == Ino::Dir) {
        let inum = folder.inum;
        let Some((at, 2..)) = last.get(&inum.inum) else {
            continue;
        };
        let Some(patches) = strayed(bytes, nodes, Btree::dirents, |key| key.p == *at) else {
            continue;
        };
        let faults = Faults {
            patches,
            ..Faults::default()
        };
        let vol = volume(image, faults);
        assert_eq!(vol.list_dir(inum).unwrap().gaps.len(), 1, "{inum:?}");
        let damage = vol.damage();
        let mut signs = damage.signs(Origin::Found);
        assert!(signs.any(|sign| *sign == Sign::Stray), "{damage:?}");
        vol.close();
        found += 1;
    }
    assert!(found > 0, "no folder over several leaves");
    println!("damage: keys of no snapshot in a later leaf: ok: {found} folders");
}

/// An extent of a file of the smoke image of a snapshot that there is not, the checksum right, and the sum of
/// the file's sectors not kept up: nothing tells the hole from one that was always there. The file opens as one that
/// cannot be verified, and is counted. The one beside it can be trusted.
fn check_stray_extent(image: &Path, bytes: &[u8], nodes: &[Node]) {
    const FILE: &str = "random-1m.bin";
    let shown = Shown::open(image, Faults::default());
    let [file, hello] = [FILE, &LINKED[1..]].map(|path| shown.id(path));
    let inum = shown.inum(FILE);
    let size = shown.read(&file).unwrap().len() as u64;
    shown.close();
    let of = |key: &Bkey| key.p.inode == inum && key.size > 0;
    let mut patches = strayed(bytes, nodes, Btree::extents, of).expect("an extent");
    patches.extend(sum_not_kept(bytes, nodes, inum, size));
    let shown = open_own(image, patches, Vec::new());
    shown.list(&shown.top()).unwrap();
    assert_eq!(
        assert_unchecked(&shown, &file, "an extent of no snapshot").len() as u64,
        size
    );
    assert_eq!(shown.state(), DiskState::IndexDamaged);
    assert_eq!(shown.doubt(&hello), None);
    shown.read(&hello).unwrap();
    shown.close();
    println!("damage: an extent of no snapshot: ok: its file opens, and is counted");
}

/// The unclean image without the newest flush of its journal, at @flush, and with an entry of a snapshot that
/// there is not: in an older state the snapshot may be a newer one, so that says no damage.
fn check_stray_in_an_older_state(image: &Path, reads: &[u64], flush: usize) {
    let bytes = std::fs::read(image).unwrap();
    let nodes = nodes(&bytes, reads);
    let root = strayed(&bytes, &nodes, Btree::dirents, |key| key.p.inode == ROOT);
    let patches = root.expect("an entry of the root folder in a node");
    for (bad, state) in [
        (Vec::new(), DiskState::IndexDamaged),
        (vec![flush as u64], DiskState::Unread),
    ] {
        let shown = open_own(image, patches.clone(), bad);
        shown.list(&shown.top()).unwrap();
        assert_eq!(shown.state(), state);
        shown.close();
    }
    println!("damage: a key of no snapshot, the journal not read whole: ok: not called damage");
}

/// What a [`Volume`] says of one inode of an image.
struct Asked {
    inum: SubvolInum,
    stat: Stat,
    /// The entries of a folder.
    entries: Option<Vec<DirEntry>>,
}

/// @image with @faults, opened below the app.
fn volume(image: &Path, faults: Faults) -> Volume {
    abfs_fs_read::init();
    let dev = overlay(image, faults, None, &Arc::default());
    let engine = open_engine(&[dev], None).unwrap_or_else(|e| panic!("{e}"));
    Volume::new(engine).unwrap_or_else(|e| panic!("{e}"))
}

/// Each inode that the folders of @vol lead to, the root first; nothing speaks against any.
fn asked_of(vol: &Volume) -> Vec<Asked> {
    let mut found = Vec::new();
    let mut next = vec![vol.root()];
    let mut seen = BTreeSet::from([vol.root().inum]);
    while let Some(inum) = next.pop() {
        let stat = vol.stat(inum).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(vol.doubt(inum).unwrap(), None, "{inum:?}");
        let entries = (stat.kind == Ino::Dir).then(|| vol.read_dir(inum).unwrap());
        let of = entries.iter().flatten().map(|e| e.inum);
        next.extend(of.filter(|at| seen.insert(at.inum)));
        found.push(Asked {
            inum,
            stat,
            entries,
        });
    }
    found
}

/// The last inode of each leaf of @nodes that is a file's made a folder's, an empty one, the checksums right.
fn last_ones_folders(image: &[u8], nodes: &[Node]) -> Vec<Patch> {
    /// Where the mode is among the flags of an inode (`InodeV3BiFlags`).
    const MODE: u32 = 36;
    const FOLDER: u64 = 0o040_755;
    let mut patches = Vec::new();
    for node in leaves(nodes, Btree::inodes) {
        let (_, last) = range_of(image, node);
        let bsets = node.bsets.iter().rev();
        let mut keys =
            bsets.flat_map(|&bset| keys(image, node, bset).into_iter().map(move |k| (bset, k)));
        let Some(((from, to), (at, key))) = keys.find(|(_, (_, key))| key.p == last) else {
            continue;
        };
        if key.key_type() != BkeyType::inode_v3 {
            continue;
        }
        let value = usize::from(key.u64s) * size_of::<u64>() - size_of::<Bkey>();
        let flags = at.end - value + offset_of!(Head<InodeV3>, bi_flags) - from;
        let mut bytes = image[from..to].to_vec();
        let flags = &mut bytes[flags..][..size_of::<u64>()];
        let old = u64::from_le_bytes(flags.try_into().unwrap());
        let made = old & !(u64::from(u16::MAX) << MODE) | FOLDER << MODE;
        flags.copy_from_slice(&made.to_le_bytes());
        let made = summed(&bytes, from == node.at, from - node.at).unwrap();
        patches.push((from as u64, made));
    }
    patches
}

/// One leaf of the inodes, the dirents or the extents unreadable, or zeroes: held back is what has a key in it, or
/// could have one by the keys between which the leaf is, and nothing else. Of an inode that is the same. The entries
/// of a folder and the extents of a file have no last place, so the one before the leaf's first key is held back too,
/// as is one that has none anywhere and would have them there. This holds for an image without snapshots only: with
/// them an inode has keys of several, and one leaf may end and the next begin within the same place.
///
/// @image with @patches; inodes of @kind are the last ones of its leaves, some at least. Three leaves of each btree,
/// chosen by the inodes in them: the second, a middle one and the last.
fn check_neighbours(image: &Path, kind: Ino, patches: &[Patch], bytes: &[u8], nodes: &[Node]) {
    let what = format!("one leaf bad, a {kind:?} before it");
    let begin = Instant::now();
    let patched = |more: Option<Patch>, bad: Vec<u64>| Faults {
        patches: patches.iter().cloned().chain(more).collect(),
        bad,
        ..Faults::default()
    };
    let vol = volume(image, patched(None, Vec::new()));
    let base = asked_of(&vol);
    assert_eq!(vol.close().damage, Damage::default(), "{what}");
    let zeroes = vec![0; block_of(bytes)];
    let mut wrong = Vec::new();
    for btree in BTREES {
        let mut of: Vec<&Node> = leaves(nodes, btree).collect();
        of.sort_by_key(|node| range_of(bytes, node).0);
        let inode_of = |p: Bpos| {
            if btree == Btree::inodes {
                p.offset
            } else {
                p.inode
            }
        };
        let inodes_in = |node: &Node| -> BTreeSet<u64> {
            let keys = node.bsets.iter().flat_map(|bset| keys(bytes, node, *bset));
            keys.map(|(_, key)| inode_of(key.p)).collect()
        };
        let anywhere: BTreeSet<u64> = of.iter().flat_map(|node| inodes_in(node)).collect();
        let (mut held, mut before, mut neighbours) = (0, 0, 0);
        let chosen = [1, of.len() / 2, of.len() - 1].into_iter();
        let chosen: BTreeSet<usize> = chosen.filter(|at| (1..of.len()).contains(at)).collect();
        for &at in &chosen {
            let node = of[at];
            let (_, last_before) = range_of(bytes, of[at - 1]);
            let (first, last) = range_of(bytes, node);
            let has = inodes_in(node);
            let touches = |asked: &Asked| {
                let is_folder = asked.stat.kind == Ino::Dir;
                let holds = btree == Btree::inodes || (btree == Btree::dirents) == is_folder;
                holds && (inode_of(first)..=inode_of(last)).contains(&asked.inum.inum)
            };
            for (how, faults) in [
                (
                    "zeroes",
                    patched(Some((node.at as u64, zeroes.clone())), Vec::new()),
                ),
                ("unreadable", patched(None, vec![node.at as u64])),
            ] {
                let vol = volume(image, faults);
                for asked in &base {
                    let inum = asked.inum;
                    let touched = touches(asked);
                    let lost = touched && btree == Btree::inodes;
                    let stat = vol.stat(inum);
                    let doubt = vol.doubt(inum);
                    let mut right = stat.is_err() == lost
                        && stat.is_ok_and(|stat| stat == asked.stat) != lost
                        && !matches!(doubt, Ok(None)) == touched;
                    if let Some(entries) = &asked.entries {
                        let whole = vol.read_dir(inum).is_ok_and(|now| now == *entries);
                        right &= whole != touched;
                    }
                    if !right {
                        let name = btree.name().unwrap();
                        wrong.push(format!(
                            "{name}, {how}: {inum:?}, {:?}, in it: {touched}",
                            asked.stat.kind
                        ));
                    }
                    held += usize::from(touched);
                    if touched && !has.contains(&inum.inum) {
                        let is_before = btree != Btree::inodes && inum.inum == first.inode;
                        let has_none = !anywhere.contains(&inum.inum);
                        assert!(is_before || has_none, "{what}: {inum:?}");
                        before += 1;
                    }
                    let is_last = inum.inum == inode_of(last_before) && asked.stat.kind == kind;
                    neighbours += usize::from(is_last);
                }
                vol.close();
            }
        }
        println!(
            "damage: {what}: {}: {} of {} leaves, {held} held back, {before} of them by their place alone",
            btree.name().unwrap(),
            chosen.len(),
            of.len(),
        );
        assert!(btree != Btree::inodes || neighbours > 0, "{what}: none");
    }
    assert!(
        wrong.is_empty(),
        "{what}: {} wrong: {wrong:#?}",
        wrong.len()
    );
    println!(
        "damage: {what}: ok: held back only what has or could have a key in it, {:.1} s",
        begin.elapsed().as_secs_f32()
    );
}

/// The entry of a symlink to a folder in the many image leads to another such symlink, so it is
/// listed as the other folder. The files of that folder are not given out by any name, or are listed as not
/// verified if only the node's checksum is wrong; one whose way does not go through the entry's node is given.
fn check_folder_link(image: &Path, bytes: &[u8], nodes: &[Node]) {
    const DT_LNK: u8 = 10;
    const INUM: usize = size_of::<u64>();
    // An entry's value: the inode's number, the type, the name, zeroes.
    let entry = |link: usize| [&[DT_LNK], format!("to-folder-{link:02}").as_bytes(), &[0]].concat();
    let find = |link: usize| {
        let entry = entry(link);
        leaves(nodes, Btree::dirents).find_map(|node| {
            let (_, end) = *node.bsets.last().unwrap();
            let found = |at: &usize| bytes[*at..].starts_with(&entry);
            let at = (node.at..end - entry.len()).find(found)?;
            Some((node, at - INUM))
        })
    };
    let shown = Shown::open(image, Faults::default());
    let hello = shown.read(&shown.id("hello.txt")).unwrap();
    // The nodes with the entries of the root folder and of those above the files asked.
    let inums = ["nested", "nested/level1"].map(|dir| shown.inum(dir));
    let on_the_way = |node: &Node| {
        let mut keys = node.bsets.iter().flat_map(|bset| keys(bytes, node, *bset));
        keys.any(|(_, k)| [4096, inums[0], inums[1]].contains(&{ k.p.inode }))
    };
    shown.close();
    // Even ones lead to /nested, odd ones to /nested/level1.
    let (link, (node, at)) = (0..16)
        .step_by(2)
        .filter_map(|link| Some((link, find(link)?)))
        .find(|(_, (node, _))| !on_the_way(node))
        .expect("a symlink's entry in a node of its own");
    let (_, other) = find(1).expect("the entry of to-folder-01");
    let changed = (at as u64, bytes[other..other + INUM].to_vec());
    let bset = node
        .bsets
        .iter()
        .find(|(from, to)| (*from..*to).contains(&at));
    let (from, to) = *bset.unwrap();
    let mut made = bytes[from..to].to_vec();
    made[at - from..at - from + INUM].copy_from_slice(&changed.1);
    let made = summed(&made, from == node.at, from - node.at).unwrap();

    let name = format!("to-folder-{link:02}");
    for (what, patch, leads_to, kind) in [
        (
            "its node's checksum alone wrong",
            (node.at as u64, vec![bytes[node.at] ^ 1]),
            "nested",
            Kind::Unverified,
        ),
        ("leads to another", changed, "nested/level1", Kind::Damaged),
        (
            "leads to another, checksum right",
            (from as u64, made),
            "nested/level1",
            Kind::Damaged,
        ),
    ] {
        let faults = Faults {
            patches: vec![patch],
            ..Faults::default()
        };
        let shown = Shown::open(image, faults);
        let file = shown.id("nested/level1/mid.txt");
        assert_eq!(shown.doubt(&file), None, "not through the symlink yet");
        let folder = shown.id(&format!("many/{name}"));
        assert_eq!(folder, shown.id(leads_to), "{what}");
        // The file in it, by its own path: the same document as through the symlink.
        let read = shown.read(&file).map(|_| ()).map_err(|e| e.kind);
        let is = (kind != Kind::Unverified).then_some(kind);
        assert_eq!(read, is.map_or(Ok(()), Err), "{what}");
        assert_eq!(
            shown.doubt(&file).map(|k| format!("{k:?}")),
            Some(format!("{kind:?}"))
        );
        let folder = shown.doubt(&folder).map(|k| format!("{k:?}"));
        assert_eq!(folder, Some(format!("{kind:?}")), "{what}");
        assert_eq!(shown.read(&shown.id("hello.txt")).unwrap(), hello, "{what}");
        shown.close();
        println!("damage: a folder's symlink, {what}: ok: {name}: files below {kind:?}");
    }
}

/// A file refused for what its keys say, every checksum right: from then on the disk is one with damage
/// found, and stays so. One opened though a node failed its checksum: so it is before, and the sentence beside the
/// disk says that files may be missing if the node is of the names or of the inodes.
fn check_state_follows(small: &[(PathBuf, Vec<u64>)]) {
    const FILES: [&str; 2] = ["random-1m.bin", "hello.txt"];
    let (mut nr_gone, mut nr_lost) = (0, 0);
    for (image, reads) in small {
        let bytes = std::fs::read(image).unwrap();
        let nodes = nodes(&bytes, reads);
        let shown = Shown::open(image, Faults::default());
        let inum = shown.inum(FILES[0]);
        shown.close();
        let gone = extent_gone(&bytes, &nodes, inum);
        nr_gone += usize::from(gone.is_some());
        let lost = extents_lost(&bytes, &nodes, inum);
        let lost = (!lost.is_empty()).then_some(lost);
        nr_lost += usize::from(lost.is_some());
        // An extent that is not there speaks against the index, one marked as lost only against the file.
        let index = texts::index_damaged(false, false);
        let gone = gone.map(|patches| (patches, Some(index.as_str())));
        for (patches, disk) in gone.into_iter().chain(lost.map(|patches| (patches, None))) {
            let shown = open_own(image, patches, Vec::new());
            let [id, other] = FILES.map(|file| shown.id(file));
            shown.read(&other).unwrap();
            assert_eq!(shown.state(), DiskState::NoDamageRecorded, "not met yet");
            assert_eq!(shown.warning(&shown.top()), None, "not met yet");
            news();
            let e = shown.read(&id).unwrap_err();
            assert_eq!(e.kind, Kind::Damaged, "{e}");
            // A folder that is open is listed again for it, and then says so.
            assert!(news(), "{e}");
            let warning = shown.warning(&shown.top());
            assert_eq!(warning.as_deref(), disk, "{e}");
            assert_eq!(summary(), Some(format!("{}; shown", texts::ROOT_DAMAGED)));
            shown.read(&id).unwrap_err();
            assert!(!news(), "refused again: {e}");
            let (state, says) = match disk {
                Some(index) => (DiskState::IndexDamaged, texts::copy_first(index)),
                None => (DiskState::DamageFound, "1 file damaged.".to_string()),
            };
            assert_eq!(shown.state(), state, "{e}");
            let text = api::status();
            assert!(text.lines().any(|line| line == says), "{text}");
            shown.read(&other).unwrap();
            assert_eq!(shown.state(), state, "it stays");
            shown.close();
        }
        for btree in BTREES {
            for node in of_btree(&bytes, &nodes, btree) {
                let marks = Marks::on(&bytes, btree, &[node]);
                let shown = marks.open(image, Vec::new(), Vec::new());
                shown.read(&shown.id(FILES[0])).unwrap();
                let missing = if btree == Btree::extents {
                    "."
                } else {
                    ", and files may be missing."
                };
                assert_eq!(told_of_opened(), Some(format!("{ONE_OPENED}{missing}")));
                assert_eq!(shown.state(), DiskState::IndexDamaged, "{}", marks.btree);
                marks.assert_met(&shown);
                shown.close();
            }
        }
    }
    assert!(nr_gone > 0 && nr_lost > 0, "{nr_gone} {nr_lost}");
    println!(
        "damage: the state follows: ok: {} images, {nr_gone} with an extent gone, {nr_lost} with one lost",
        small.len()
    );
}

/// The begin of what is said of a disk of which a part was not read.
const PART_UNREAD: &str = "Part of this disk could not be read";

/// What is said beside the one disk open of a file that was opened though it could not be checked, before its end.
const ONE_OPENED: &str =
    "Part of the disk's index is damaged. 1 file was opened that could not be checked";

/// What is said beside the one disk open of the files that were opened though they could not be checked: once, and
/// as in the state's text.
fn told_of_opened() -> Option<String> {
    let counts = api::snapshot().disks[0].listed.expect("a list").counts;
    let told = counts.opened(false);
    let status = api::status();
    // Those that were open before have their own.
    let mut lines = status.lines();
    let first = lines.next().into_iter();
    let now = first.chain(lines.take_while(|line| !line.contains(") on ")));
    let now = now.collect::<Vec<_>>().join("\n");
    let times = told.as_ref().map(|told| now.matches(told).count());
    assert_eq!(times, told.as_ref().map(|_| 1), "{status}");
    let index = now.matches("Part of the disk's index").count();
    assert!(index <= 1, "{status}");
    told
}

/// What a disk's list has, as (what, kind, path).
fn listed_of(listed: Option<Listed>) -> Vec<(What, Kind, Option<String>)> {
    let losses = api::losses(listed.expect("a list").list).expect("a list that is kept");
    let entries = losses.entries.into_iter();
    entries.map(|e| (e.what, e.kind, e.path)).collect()
}

/// @image with @patches, the places @bad unreadable, and a list of its own ([`with_own_list`]).
fn open_own(image: &Path, patches: Vec<Patch>, bad: Vec<u64>) -> Shown {
    let faults = Faults {
        patches,
        bad,
        ..Faults::default()
    };
    Shown::open(image, with_own_list(image, faults))
}

/// Whose list is whose, by the superblock: a damaged disk closed, then a sound one of the same UUID for the
/// user; the first one opened again, not opened again, and as it is after somebody wrote to it.
fn check_whose_list(smoke: &Path, bytes: &[u8], other: &Path) {
    const FILE: &str = "random-1m.bin";
    let seq = |image: &[u8]| {
        let sb = cast_plain::<SbHead>(&image[SB_AT..]).unwrap();
        (sb.uuid.b, sb.user_uuid.b, sb.seq.get())
    };
    // No list of an earlier check is of this state of the disk.
    let own = with_own_list(smoke, Faults::default()).patches;
    let mut image = bytes.to_vec();
    for (at, patch) in &own {
        image[*at as usize..][..patch.len()].copy_from_slice(patch);
    }
    let (internal, user, nr) = seq(&image);
    let patched = |patches: Vec<Patch>| Faults {
        patches,
        ..Faults::default()
    };
    let shown = Shown::open(smoke, patched(own.clone()));
    let id = shown.id(FILE);
    let before = shown.reads.lock().unwrap().len();
    shown.read(&id).unwrap();
    let at = shown.reads.lock().unwrap()[before];
    shown.close();
    let mut wrong = own.clone();
    wrong.push((at, vec![bytes[at as usize] ^ 1]));
    let shown = Shown::open(smoke, patched(wrong));
    let e = shown.read(&shown.id(FILE)).unwrap_err();
    assert_eq!(e.kind, Kind::Damaged, "{e}");
    let list = api::snapshot().disks[0].listed.map(|l| l.list);
    shown.close();
    let damaged = (What::File, Kind::Damaged, Some(format!("/{FILE}")));
    let damaged = std::slice::from_ref(&damaged);

    let bytes = std::fs::read(other).unwrap();
    let same_seq = superblocks(&bytes, |sb| sb.seq = nr.into());
    let (other_internal, other_user, _) = seq(&bytes);
    assert_eq!(user, other_user, "the images have one UUID for the user");
    assert_ne!(internal, other_internal);
    let shown = Shown::open(other, patched(same_seq));
    let disk = api::snapshot().disks.remove(0);
    assert_eq!(listed_of(disk.listed), [], "another disk's");
    assert_eq!(disk.known(), DiskState::NoDamageRecorded);
    shown.close();

    // The same disk is refused: the stick goes in the open. It is told once, with what it had.
    let failed = |faults: Faults| {
        (1..)
            .find_map(|after| {
                let dev = overlay(smoke, faults.clone(), Some(after), &Arc::default());
                api::open_source(dev, "refused".into()).expect_err("gone");
                match api::snapshot().failures.pop() {
                    Some(Failure::Disk(disk)) => Some(disk),
                    _ => None,
                }
            })
            .unwrap()
    };
    let disk = failed(patched(own.clone()));
    assert_eq!(listed_of(disk.listed), damaged);
    let of_smoke = || -> Vec<String> {
        let text = api::status();
        let lines = text.lines().filter(|l| l.starts_with("abfs-smoke ("));
        lines
            .map(|l| l.split_once(": ").unwrap().1.to_string())
            .collect()
    };
    let is = |line: &String| line.starts_with("cannot be opened: ");
    let lines = of_smoke();
    assert_eq!(lines.iter().filter(|l| is(l)).count(), 1, "{lines:?}");
    assert!(!lines.contains(&"closed".to_string()), "{lines:?}");

    // Opened again it goes on.
    let shown = Shown::open(smoke, patched(own));
    assert_eq!(listed_of(api::snapshot().disks[0].listed), damaged);
    shown.close();
    let closed = || -> Vec<Access> {
        let closed = api::snapshot().closed.into_iter();
        closed
            .filter(|d| d.listed.map(|l| l.list) == list)
            .map(|d| d.access)
            .collect()
    };
    assert_eq!(closed(), [Access::Closed]);

    // Written to since: a new list, and the old one is of an earlier state, whether it opens or not.
    let written = with_own_list(smoke, Faults::default()).patches;
    let disk = failed(patched(written.clone()));
    assert_eq!(disk.listed, None);
    assert_eq!(closed(), [Access::Superseded]);
    let lines = of_smoke();
    assert!(!lines.contains(&"closed".to_string()), "{lines:?}");
    let shown = Shown::open(smoke, patched(written));
    let disk = api::snapshot().disks.remove(0);
    assert_eq!(listed_of(disk.listed), []);
    assert_eq!(disk.known(), DiskState::NoDamageRecorded);
    assert_eq!(closed(), [Access::Superseded]);
    let lines = of_smoke();
    assert!(!lines.contains(&"closed".to_string()), "{lines:?}");
    let earlier = |l: &String| l.starts_with("an earlier state of this disk");
    assert!(lines.iter().any(earlier), "{lines:?}");
    let at = api::snapshot().closed;
    let at = at.iter().find(|d| d.listed.map(|l| l.list) == list);
    assert_eq!(listed_of(at.unwrap().listed), damaged, "still readable");
    shown.close();
    println!("damage: lists: ok: each disk its own, and an earlier state is told as one");
}

/// What the disk refers to is not there: in the list, and the state follows. What only an id asks for
/// that nothing refers to is not.
fn check_missing(image: &Path, bytes: &[u8], nodes: &[Node]) {
    const FOLDER: &str = "nested";
    const FILE: &str = "random-1m.bin";
    /// No image has as many inodes.
    const MADE_UP: u64 = 1 << 40;
    let shown = Shown::open(image, Faults::default());
    let (folder, file) = (shown.inum(FOLDER), shown.inum(FILE));
    let id = |inum: u64| format!("{}:1:{inum}", shown.root);
    let ids = [ROOT, folder, file, MADE_UP].map(id);
    let before = shown.reads.lock().unwrap().len();
    shown.read(&ids[2]).unwrap();
    let data = shown.reads.lock().unwrap()[before];
    shown.close();
    let [root_id, folder_id, file_id, made_up] = ids;
    let list = || listed_of(api::snapshot().disks[0].listed);
    // The inode gone, the checksum right, or wrong too: the first byte of each patch is the checksum's.
    let gone = |inum, csum_right: bool| {
        let mut patches = inode_gone(bytes, nodes, inum);
        if !csum_right {
            patches.iter_mut().for_each(|(_, made)| made[0] ^= 1);
        }
        patches
    };
    let at = |path: &str| Some(path.to_string());
    let made_up_is_nothing = |shown: &Shown, what: &str| {
        let before = list();
        for id in [&made_up, &made_up.replace(":1:", ":77:")] {
            let e = shown.list(id).unwrap_err();
            assert_eq!(e.kind, Kind::NotFound, "{what}: {e}");
            let e = api::open(id.clone(), "r").unwrap_err();
            assert_eq!(e.kind, Kind::NotFound, "{what}: {e}");
        }
        assert_eq!(list(), before, "{what}: a made-up id");
    };

    for csum_right in [true, false] {
        let what = format!("the root's inode gone, checksum right: {csum_right}");
        let shown = open_own(image, gone(ROOT, csum_right), Vec::new());
        let e = shown.list(&root_id).unwrap_err();
        assert_eq!(e.kind, Kind::Damaged, "{what}: {e}");
        assert!(e.msg.starts_with("inode 1:4096: "), "{what}: {e}");
        assert_eq!(list(), [(What::Folder, Kind::Damaged, at("/"))], "{what}");
        assert_eq!(shown.state(), DiskState::IndexDamaged, "{what}");
        made_up_is_nothing(&shown, &what);
        shown.close();

        let what = format!("a folder's inode gone, checksum right: {csum_right}");
        let shown = open_own(image, gone(folder, csum_right), Vec::new());
        // Nothing read yet refers to it: it cannot be told from a made-up one.
        let e = shown.list(&folder_id).unwrap_err();
        assert_eq!(e.kind, Kind::NotFound, "{what}: {e}");
        assert_eq!(list(), [], "{what}");
        shown.list(&root_id).unwrap();
        let e = shown.list(&folder_id).unwrap_err();
        assert_eq!(e.kind, Kind::Damaged, "{what}: {e}");
        let want = ["/", "/nested"].map(|path| (What::Folder, Kind::Damaged, at(path)));
        assert_eq!(list(), want, "{what}");
        assert_eq!(shown.state(), DiskState::IndexDamaged, "{what}");
        shown.close();

        let what = format!("a file's inode gone, checksum right: {csum_right}");
        let shown = open_own(image, gone(file, csum_right), Vec::new());
        shown.list(&root_id).unwrap();
        let e = api::open(file_id.clone(), "r").unwrap_err();
        assert_eq!(e.kind, Kind::Damaged, "{what}: {e}");
        let offers = e.rescuable() || e.msg.ends_with(texts::APP_TELLS_MORE);
        assert!(!offers, "{what}: the rescue place does not have it: {e}");
        let lost = (What::File, Kind::Damaged, at("/random-1m.bin"));
        assert!(list().contains(&lost), "{what}: {:?}", list());
        shown.close();
        println!("damage: missing, checksum right: {csum_right}: ok: root, folder and file listed");
    }

    // Once a read failed it is perhaps only that.
    let shown = open_own(image, gone(ROOT, true), vec![data]);
    shown.read(&file_id).unwrap_err();
    let e = shown.list(&root_id).unwrap_err();
    assert_eq!(e.kind, Kind::Unread, "{e}");
    assert!(list().contains(&(What::Folder, Kind::Unread, at("/"))));
    assert_eq!(shown.state(), DiskState::Unread);
    shown.close();

    // A subvolume that an entry names and that is not there: the folder lists without that entry.
    let shown = open_own(image, subvolume_gone(bytes, nodes, FOLDER), Vec::new());
    let rows = shown.list(&root_id).unwrap_or_else(|e| panic!("{e}"));
    let has = |name: &str| rows.iter().any(|row| row.0 == name);
    assert!(!has(FOLDER) && has(FILE), "{rows:?}");
    assert_eq!(list(), [(What::Folder, Kind::Damaged, at("/"))]);
    assert_eq!(shown.state(), DiskState::IndexDamaged);
    let want = format!(
        "{} {}",
        texts::left_out(Some(1), true),
        texts::index_damaged(false, true)
    );
    assert_eq!(shown.warning(&root_id), Some(want));
    // It goes to the log, which gets no names.
    let why = api::doubt(root_id.clone()).unwrap().expect("a doubt").why;
    assert!(!why.contains(FOLDER), "{why}");
    shown.close();
    println!("damage: missing: ok: after a failed read unread; a subvolume: {why}");

    // Sound, and with the node on the way marked: no loss.
    // A subvolume that is not there is no damage either, by whichever call it is asked for: an id may be
    // kept from before it was deleted.
    let shown = open_own(image, Vec::new(), Vec::new());
    news();
    made_up_is_nothing(&shown, "sound");
    // Something is known by then, and it is nothing of that.
    shown.list(&root_id).unwrap();
    made_up_is_nothing(&shown, "sound, after a listing");
    let deleted = made_up.replace(":1:", ":77:");
    let e = api::doubt(deleted.clone()).unwrap_err();
    assert_eq!(e.kind, Kind::NotFound, "{e}");
    let e = api::document(deleted, None).unwrap_err();
    assert_eq!(e.kind, Kind::NotFound, "{e}");
    assert_eq!(list(), []);
    assert_eq!(shown.state(), DiskState::NoDamageRecorded);
    assert_eq!(damage(&shown.root), Damage::default());
    assert!(!news(), "made-up ids");
    assert_eq!(shown.warning(&root_id), None);
    assert_eq!(summary().as_deref(), Some("shown"));
    shown.close();
    let marks = Marks::all(bytes, nodes, Btree::inodes);
    let shown = marks.open(image, Vec::new(), Vec::new());
    made_up_is_nothing(&shown, "a marked node");
    shown.list(&root_id).unwrap();
    made_up_is_nothing(&shown, "a marked node, after a listing");
    assert_eq!(list(), []);
    marks.assert_met(&shown);
    shown.close();
    println!("damage: missing: ok: made-up ids are not listed");
}

/// The entry @name of a folder, its target a subvolume that is not there, the checksum right.
fn subvolume_gone(image: &[u8], nodes: &[Node], name: &str) -> Vec<Patch> {
    const DT_DIR: u8 = 4;
    const DT_SUBVOL: u8 = 16;
    const NONE: u32 = 77;
    const PARENT: u32 = 1;
    const TARGET: usize = size_of::<u64>();
    // An entry's value: the target, the type, the name, zeroes.
    let entry = [&[DT_DIR], name.as_bytes(), &[0]].concat();
    let patches: Vec<Patch> = leaves(nodes, Btree::dirents)
        .flat_map(|node| node.bsets.iter().map(move |bset| (node, *bset)))
        .filter_map(|(node, (from, to))| {
            let at = (from..to - entry.len()).find(|at| image[*at..].starts_with(&entry))?;
            let at = at - from;
            let mut bytes = image[from..to].to_vec();
            bytes[at - TARGET..at]
                .copy_from_slice(&[NONE.to_le_bytes(), PARENT.to_le_bytes()].concat());
            bytes[at] = DT_SUBVOL;
            let made = summed(&bytes, from == node.at, from - node.at).unwrap();
            Some((from as u64, made))
        })
        .collect();
    assert!(!patches.is_empty(), "no entry {name}");
    patches
}

/// A file opened by its id before any folder was listed, which cannot be verified: in the list, with no path. A
/// folder is no file, and a symlink's file is not known before the symlink is listed: neither is in it.
fn check_by_id(image: &Path, bytes: &[u8], nodes: &[Node]) {
    let shown = Shown::open(image, Faults::default());
    let [link, file, folder] = [&LINK[1..], &LINKED[1..], "nested"].map(|path| shown.id(path));
    shown.close();
    let marks = Marks::all(bytes, nodes, Btree::inodes);
    for (id, opens) in [(&link, false), (&file, true), (&folder, false)] {
        let shown = marks.open(image, Vec::new(), Vec::new());
        let read = shown.read(id).map(|_| ()).map_err(|e| e.kind);
        assert_eq!(read.is_ok(), opens, "{id}: {read:?}");
        assert_ne!(read, Err(Kind::Unverified), "{id}");
        let want = opens.then_some((What::File, Kind::Unverified, None));
        let list = listed_of(api::snapshot().disks[0].listed);
        assert_eq!(list, Vec::from_iter(want), "{id}: {read:?}");
        marks.assert_met(&shown);
        shown.close();
    }
    // Listed before, the symlink is in the list as the file it leads to, though that was not asked for.
    let shown = marks.open(image, Vec::new(), Vec::new());
    shown.list(&shown.top()).unwrap();
    shown.read(&link).unwrap();
    let list = listed_of(api::snapshot().disks[0].listed);
    let want = (What::File, Kind::Unverified, Some(LINKED.to_string()));
    assert_eq!(list, [want]);
    shown.close();
    println!("damage: by id: ok: only a file that opened is in the list");
}

/// Files that cannot be verified on each of the images @small: what is given out, and what not.
fn check_unverified(small: &[(PathBuf, Vec<u64>)]) {
    const FILE: &str = "random-1m.bin";
    const HELLO: &str = "hello.txt";
    let mut nr_damaged = 0;
    for (image, reads) in small {
        let bytes = std::fs::read(image).unwrap();
        let nodes = nodes(&bytes, reads);
        let tree = image.parent().unwrap().join("tree");
        let [want, hello_want] = [FILE, HELLO].map(|f| std::fs::read(tree.join(f)).unwrap());
        let shown = Shown::open(image, Faults::default());
        let [file, hello, link, folder] =
            [FILE, HELLO, &LINK[1..], "nested"].map(|path| shown.id(path));
        let inum = shown.inum(FILE);
        let before = shown.reads.lock().unwrap().len();
        assert!(shown.read(&file).unwrap() == want);
        let is_node = |at: &u64| nodes.iter().any(|n| n.at as u64 == *at);
        let read = shown.reads.lock().unwrap()[before..].to_vec();
        let data = read.into_iter().find(|at| !is_node(at)).expect("its data");
        shown.close();

        for btree in BTREES {
            check_given(
                image,
                btree,
                &Marks::all(&bytes, &nodes, btree),
                &folder,
                &[(&file, &want), (&link, &hello_want)],
            );
        }
        let marks = Marks::all(&bytes, &nodes, Btree::inodes);
        check_told_once(image, &marks, &file, &want);

        // Damaged, by itself and with the node on the way marked too.
        let gone = extent_gone(&bytes, &nodes, inum);
        let lost = Some(extents_lost(&bytes, &nodes, inum)).filter(|lost| !lost.is_empty());
        let cases: Vec<_> = gone.into_iter().chain(lost).collect();
        nr_damaged += cases.len();
        let name = image.file_name().unwrap().to_str().unwrap();
        let nr = cases.len();
        println!("damage: unverified: {name}, an extent gone or lost: counted: {nr} cases");
        assert!(nr > 0, "{name}: no extent gone or lost");
        for patches in cases {
            for marks in [Marks::none(), marks.clone()] {
                let shown = marks.open(image, patches.clone(), Vec::new());
                let e = shown.read(&file).unwrap_err();
                assert_eq!(e.kind, Kind::Damaged, "{e}");
                marks.assert_met(&shown);
                assert!(shown.read(&hello).unwrap() == hello_want);
                shown.close();
            }
        }

        let list = || listed_of(api::snapshot().disks[0].listed);
        let is = |kind| [(What::File, kind, Some(format!("/{FILE}")))];
        // Its data wrong too: no wrong byte, and from then on it is a damaged file.
        let wrong = (data, vec![bytes[data as usize] ^ 1]);
        let shown = marks.open(image, vec![wrong], Vec::new());
        shown.list(&shown.top()).unwrap();
        let opened = api::open(file.clone(), "r").unwrap();
        assert_eq!(list(), is(Kind::Unverified));
        assert!(told_of_opened().is_some());
        let e = shown.read(&file).unwrap_err();
        assert_eq!(e.kind, Kind::Damaged, "{e}");
        assert_eq!(list(), is(Kind::Damaged));
        assert_eq!(told_of_opened(), None);
        marks.assert_met(&shown);
        api::release(opened.handle).unwrap();
        shown.close();

        // A bad sector in the one file: its read fails, and the other opens and reads as before.
        let shown = marks.open(image, Vec::new(), vec![data]);
        let opened = api::open(hello.clone(), "r").unwrap();
        assert!(api::read(opened.handle, 0, READ_SIZE).unwrap() == hello_want);
        let e = shown.read(&file).unwrap_err();
        assert_eq!(e.kind, Kind::Io, "{e}");
        assert!(damage(&shown.root).has(Origin::Unread));
        marks.assert_met(&shown);
        assert!(api::read(opened.handle, 0, READ_SIZE).unwrap() == hello_want);
        assert!(shown.read(&hello).unwrap() == hello_want);
        api::release(opened.handle).unwrap();
        shown.close();

        // The root of the extents cannot be read, if the disk opens at all: no file without its data.
        for node in of_btree(&bytes, &nodes, Btree::extents) {
            marks.print(image);
            let faults = Faults {
                patches: marks.patches.clone(),
                bad: vec![node.at as u64],
                ..Faults::default()
            };
            let dev = overlay(image, faults, None, &Arc::default());
            match api::open_source(dev, "unread".into()) {
                Ok(root) => {
                    let e = api::open(file.clone(), "r").unwrap_err();
                    assert_eq!(e.kind, Kind::Unread, "{e}");
                    println!("damage: unverified: an extents node unreadable: {e}");
                    api::close(root).unwrap();
                }
                Err(e) => println!("damage: unverified: not opened: {e}"),
            }
        }
    }
    println!(
        "damage: unverified files: ok: {} images, {nr_damaged} with a damaged file",
        small.len()
    );
}

impl Shown {
    /// The rescue place of the one disk open, which can have it, as @rescue; other apps are told.
    fn set_rescue(&self, rescue: Option<Rescue>) {
        let rescues = api::snapshot().rescues;
        let [offer] = &rescues[..] else {
            panic!("{rescues:?}");
        };
        assert_eq!(offer.root_id, self.root);
        let changes = offer.on != rescue;
        news();
        assert!(api::set_rescue(offer.open, rescue));
        assert_eq!(news(), changes);
        assert_eq!(api::snapshot().rescues[0].on, rescue);
    }

    /// The root folder of the rescue place.
    fn rescue_top(&self) -> String {
        format!("{}:zeroes:folder:1:4096", self.root)
    }

    /// The names and ids of the files in the root folder of the rescue place.
    fn rescue_files(&self) -> BTreeMap<String, String> {
        let rows = self.list(&self.rescue_top()).unwrap();
        let files = rows.into_iter().filter(|(.., folder)| !folder);
        files.map(|(name, id, _)| (name, id)).collect()
    }

    /// What the list says is missing of the file at @path.
    fn missing(&self, path: &str) -> Option<Missing> {
        let list = api::snapshot().disks[0].listed.expect("a list").list;
        let entries = api::losses(list).expect("a list that is kept").entries;
        let of = entries.iter().find(|e| e.path.as_deref() == Some(path));
        of.unwrap_or_else(|| panic!("{path}: {entries:?}")).missing
    }
}

/// The app's screen from when this was made on: it knows nothing of what was refused before.
struct ByHand {
    screen: Screen,
    device: Device,
    before: Refusals,
}

impl ByHand {
    fn new() -> ByHand {
        let font = epaint_default_fonts::UBUNTU_LIGHT;
        ByHand {
            screen: Screen::default(),
            device: Device::new(font, vec2(400.0, 20_000.0), 1.0, Theme::Light),
            before: api::snapshot().refused,
        }
    }

    /// The texts on it.
    fn text(&mut self) -> String {
        self.press(&[]).1
    }

    /// Each of @names pressed, after it was there for more than a second: what the last one asked for, and
    /// the texts then.
    fn press(&mut self, names: &[&str]) -> (Vec<Action>, String) {
        let (screen, before) = (&mut self.screen, self.before);
        let mut draw = |ctx: &Context, input: RawInput| {
            let snapshot = Snapshot {
                refused: refused_since(before),
                ..api::snapshot()
            };
            screen.frame(ctx, input, 1.0, &snapshot, |_, _, _| None)
        };
        let mut asked = Vec::new();
        for name in names {
            self.device.wait(1.1, &mut draw);
            asked = self.device.press(name, &mut draw);
        }
        (asked, self.device.settle(&mut draw).text())
    }
}

/// The user's way to the rescue of @image, damaged by @patches, from the refusal of its file @file.
fn check_rescue_by_hand(image: &Path, patches: Vec<Patch>, file: &str) {
    let shown = open_own(image, patches, Vec::new());
    shown.list(&shown.top()).unwrap();
    let mut app = ByHand::new();
    assert!(!app.text().contains(texts::NOT_WHOLE_IS));
    let e = shown.read(file).unwrap_err();
    // Of a read, whose message no other app gets: it does not name ours.
    assert!(e.rescuable(), "{e}");
    let text = app.text();
    assert!(text.contains(texts::NOT_WHOLE_RESCUE), "{text}");
    let on = || api::snapshot().rescues[0].on;
    let (_, text) = app.press(&[texts::RESCUE]);
    assert!(text.contains(texts::RESCUE_IS) && on().is_none(), "{text}");
    let root = format!("{}:zeroes", shown.root);
    let files = [Action::OpenFiles(root.clone())];
    assert_eq!(app.press(&[texts::SHOW_RESCUED]).0, files);
    assert_eq!(on(), Some(Rescue::default()));
    assert!(roots().contains(&root));
    // The choice stays when the rescue is ended and begun again.
    let all = Some(Rescue {
        all: true,
        ..Rescue::default()
    });
    app.press(&[texts::ALL_FILES]);
    assert_eq!(on(), all);
    app.press(&[texts::END_RESCUE]);
    assert_eq!(on(), None);
    let again = [texts::RESCUE, texts::SHOW_RESCUED];
    assert_eq!(app.press(&again).0, files);
    assert_eq!(on(), all);
    shown.close();
}

/// The ids of all roots.
fn roots() -> Vec<String> {
    let rows = api::roots(Some(vec!["root_id".into()])).unwrap().rows;
    let text = |row: Vec<Value>| match &row[..] {
        [Value::Str(s)] => s.clone(),
        row => panic!("{row:?}"),
    };
    rows.into_iter().map(text).collect()
}

/// A damaged file, one that cannot be verified and a sound one in the rescue place of each of @small.
fn check_rescue(small: &[(PathBuf, Vec<u64>)]) {
    const FILE: &str = "random-1m.bin";
    const HELLO: &str = "hello.txt";
    const ON: Option<Rescue> = Some(Rescue {
        choice: abfs_app::rescue::Choice::Zeroes,
        all: false,
    });
    for (image, reads) in small {
        let bytes = std::fs::read(image).unwrap();
        let nodes = nodes(&bytes, reads);
        let tree = image.parent().unwrap().join("tree");
        let [want, hello_want] = [FILE, HELLO].map(|f| std::fs::read(tree.join(f)).unwrap());
        // A list of its own: that of an earlier open of the image may have damage, which offers a rescue.
        let shown = Shown::open(image, with_own_list(image, Faults::default()));
        let [file, hello] = [FILE, HELLO].map(|path| shown.id(path));
        let inum = shown.inum(FILE);
        let before = shown.reads.lock().unwrap().len();
        assert!(shown.read(&file).unwrap() == want);
        let is_node = |at: &u64| nodes.iter().any(|n| n.at as u64 == *at);
        let read = shown.reads.lock().unwrap()[before..].to_vec();
        let data = read.into_iter().find(|at| !is_node(at)).expect("its data");
        assert_eq!(api::snapshot().rescues, [], "a sound disk");
        assert!((0..100).all(|open| !api::set_rescue(open, ON)));
        shown.close();

        let wrong = vec![(data, vec![bytes[data as usize] ^ 1])];
        let lost = Some(extents_lost(&bytes, &nodes, inum)).filter(|lost| !lost.is_empty());
        let gone = extent_gone(&bytes, &nodes, inum);
        let gone = gone.map(|patches| (patches, true));
        let lost = lost.map(|patches| (patches, false));
        for (patches, no_trace) in [(wrong.clone(), false)].into_iter().chain(gone).chain(lost) {
            let hello = (&*hello, &*hello_want);
            check_rescued(image, patches, no_trace, (&file, &want), hello, ON);
        }

        // Only not verified: nothing to rescue.
        let marks = Marks::all(&bytes, &nodes, Btree::inodes);
        let shown = marks.open(image, Vec::new(), Vec::new());
        shown.id(FILE);
        shown.read(&file).unwrap();
        assert_eq!(api::snapshot().rescues, []);
        shown.close();
        // Beside a damaged one: not there by itself, and under its own name with all files.
        let shown = marks.open(image, wrong.clone(), Vec::new());
        shown.id(FILE);
        shown.read(&hello).unwrap();
        assert_eq!(api::snapshot().rescues, [], "the damaged one not met yet");
        shown.read(&file).unwrap_err();
        shown.set_rescue(ON);
        let damaged = incomplete_name(image, inum);
        assert!(shown.rescue_files().keys().eq([&damaged]));
        shown.set_rescue(ON.map(|rescue| Rescue {
            all: true,
            ..rescue
        }));
        let files = shown.rescue_files();
        let names: BTreeSet<String> = shown
            .list(&shown.top())
            .unwrap()
            .into_iter()
            .filter(|row| !row.2)
            .map(|row| {
                if row.0 == FILE {
                    damaged.clone()
                } else {
                    row.0
                }
            })
            .collect();
        assert_eq!(files.keys().cloned().collect::<BTreeSet<_>>(), names);
        for (name, want) in [(HELLO, &hello_want), (&LINK[1..], &hello_want)] {
            assert!(shown.read(&files[name]).unwrap() == *want, "{name}");
        }
        marks.assert_met(&shown);
        shown.close();

        check_rescue_by_hand(image, wrong.clone(), &file);
        check_rescue_unplugged(image, wrong, &file, ON);
    }
    println!("damage: rescue: ok: {} images", small.len());
}

/// What random-1m.bin, the inode @inum, is called in the rescue place of @image: with its number if the image has
/// a file with the name that it would get.
fn incomplete_name(image: &Path, inum: u64) -> String {
    const NAME: &str = "random-1m.bin.incomplete";
    if image.parent().unwrap().join("tree").join(NAME).exists() {
        format!("random-1m.bin.{inum}.incomplete")
    } else {
        NAME.into()
    }
}

/// The file @file of @image, damaged by @patches, in the rescue place, and the sound one @hello. With @no_trace
/// nothing says where the missing bytes are, else the read that comes to them.
fn check_rescued(
    image: &Path,
    patches: Vec<Patch>,
    no_trace: bool,
    (file, want): (&str, &[u8]),
    (hello, hello_want): (&str, &[u8]),
    on: Option<Rescue>,
) {
    const PATH: &str = "/random-1m.bin";
    let shown = open_own(image, patches, Vec::new());
    let name_there = incomplete_name(image, shown.inum("random-1m.bin"));
    let name_there = name_there.as_str();
    shown.list(&shown.top()).unwrap();
    assert_eq!(shown.read(file).unwrap_err().kind, Kind::Damaged);
    assert_eq!(shown.missing(PATH), None);
    if no_trace {
        // The inode's sum tells it, so it does not open.
        let e = api::open(file.into(), "r").unwrap_err();
        let tells = e.msg.ends_with(texts::APP_TELLS_MORE);
        assert!(e.rescuable() && tells, "{e}");
    }
    let top = shown.rescue_top();
    let not_there = |id: &str| {
        assert_eq!(shown.list(id).unwrap_err().kind, Kind::NotFound);
        assert_eq!(shown.read(id).unwrap_err().kind, Kind::NotFound);
        assert!(!api::is_child(id.into(), id.into()).unwrap());
    };
    not_there(&top);
    assert_eq!(roots(), std::slice::from_ref(&shown.root));

    shown.set_rescue(on);
    assert_eq!(
        roots(),
        [shown.root.clone(), format!("{}:zeroes", shown.root)]
    );
    let warning = shown.warning(&top).expect("a warning");
    assert!(warning.contains(texts::RESCUE_ONLY), "{warning}");
    let files = shown.rescue_files();
    assert!(!files.contains_key("hello.txt"), "{files:?}");
    assert!(files.keys().all(|name| name == name_there), "{files:?}");
    let there = &files[name_there];
    let is_child = |parent: &str, id: &str| api::is_child(parent.into(), id.into()).unwrap();
    assert!(is_child(&top, there) && is_child(&shown.top(), file));
    assert!(!is_child(&top, file) && !is_child(&shown.top(), there));

    // Closed before its end, then read whole.
    let half = api::open(there.clone(), "r").unwrap();
    assert_eq!(half.size, want.len() as u64);
    api::read(half.handle, 0, READ_SIZE).unwrap();
    api::release(half.handle).unwrap();
    let after_half = shown.missing(PATH);
    let got = shown.read(there).unwrap();
    assert_eq!(got.len(), want.len());
    let differ = || (0..want.len()).filter(|at| got[*at] != want[*at]);
    assert!(
        differ().all(|at| got[at] == 0),
        "only zeroes are not its own"
    );
    let missing = shown.missing(PATH).expect("a number");
    let (first, last) = (differ().next().unwrap(), differ().next_back().unwrap());
    // What is lost is lost by the sector, and no sector of the file is zeroes.
    let lost_until = |end: usize| {
        let sectors: BTreeSet<usize> = differ().map(|at| at / SECTOR).collect();
        (sectors.range(..end / SECTOR).count() * SECTOR) as u64
    };
    let bytes = lost_until(want.len());
    let whole = Missing {
        bytes,
        more: false,
        whole: true,
    };
    assert_eq!(missing, whole);
    let half = lost_until(if no_trace { want.len() } else { READ_SIZE });
    let at_least = (half > 0).then_some(Missing {
        bytes: half,
        more: true,
        whole: false,
    });
    assert_eq!(after_half, at_least, "read to {READ_SIZE}");
    println!("damage: rescue: {missing:?}, from {first} to {last}, after a part {after_half:?}");
    let name = |id: &str| api::document(id.into(), Some(vec!["_display_name".into()]));
    assert!(matches!(&name(there).unwrap().rows[0][0], Value::Str(s) if s == name_there));

    // The normal place refuses it as before, and an id says how a file is given out.
    assert_eq!(shown.read(file).unwrap_err().kind, Kind::Damaged);
    for (named, kind) in [
        ("whole", Kind::Damaged),
        ("unverified", Kind::NotFound),
        ("folder", Kind::NotFound),
    ] {
        let id = there.replace(":incomplete:", &format!(":{named}:"));
        assert_eq!(shown.read(&id).unwrap_err().kind, kind, "{named}");
    }

    shown.set_rescue(on.map(|rescue| Rescue {
        all: true,
        ..rescue
    }));
    let files = shown.rescue_files();
    assert!(files.contains_key(name_there) && !files.contains_key("random-1m.bin"));
    if let Some(other) = files
        .get("random-1m.bin.incomplete")
        .filter(|id| *id != there)
    {
        assert_eq!(shown.read(other).unwrap(), b"a file of its own\n");
    }
    assert!(shown.read(&files["hello.txt"]).unwrap() == hello_want);
    assert!(shown.read(hello).unwrap() == hello_want);

    shown.set_rescue(None);
    not_there(&top);
    not_there(there);
    shown.set_rescue(on);
    let kept = api::open(there.clone(), "r").unwrap();
    let open = api::snapshot().rescues[0].open;
    shown.close();
    assert!(!api::set_rescue(open, on), "closed");
    let e = api::read(kept.handle, 0, READ_SIZE).unwrap_err();
    assert_eq!(e.kind, Kind::Gone);
    api::release(kept.handle).unwrap();
    let again = Shown::open(image, Faults::default());
    assert_eq!(
        roots(),
        std::slice::from_ref(&again.root),
        "off after a close"
    );
    assert_eq!(again.list(&top).unwrap_err().kind, Kind::NotFound);
    again.close();
}

/// The device does not answer, refuses, and is pulled, while the file @file, whose data @wrong makes wrong, is
/// read in the rescue place: an error, not zeroes, and nothing more is missing.
fn check_rescue_unplugged(image: &Path, wrong: Vec<Patch>, file: &str, on: Option<Rescue>) {
    // More reads than there are; the test adds the rest when it pulls the device.
    const LAST_READ: usize = 1 << 16;
    let faults = Faults {
        patches: wrong,
        ..Faults::default()
    };
    let (reads, failing) = (Arc::default(), Arc::default());
    let faults = with_own_list(image, faults);
    let dev = failing_overlay(image, faults, Some(LAST_READ), &reads, &failing);
    let root = api::open_source(dev, "shown".into()).unwrap();
    let shown = Shown { root, reads };
    let name = incomplete_name(image, shown.inum("random-1m.bin"));
    assert_eq!(shown.read(file).unwrap_err().kind, Kind::Damaged);
    shown.set_rescue(on);
    let there = &shown.rescue_files()[&name];
    let opened = api::open(there.clone(), "r").unwrap();
    api::read(opened.handle, 0, READ_SIZE).unwrap();
    let before = shown.missing("/random-1m.bin");
    assert!(before.is_some_and(|missing| missing.more), "{before:?}");
    // Nothing is known to be lost of what the device does not give now, and it can be read afterwards.
    for (e, kind) in [
        (SourceError::Timeout, Kind::Timeout),
        (SourceError::Refused, Kind::Refused),
    ] {
        *failing.lock().unwrap() = Some(e);
        let e = api::read(opened.handle, 4 * READ_SIZE as u64, READ_SIZE).unwrap_err();
        assert_eq!(e.kind, kind, "{e}");
        *failing.lock().unwrap() = None;
        assert_eq!(shown.missing("/random-1m.bin"), before, "{kind:?}");
    }
    let again = api::read(opened.handle, 4 * READ_SIZE as u64, READ_SIZE).unwrap();
    assert_eq!(again.len(), READ_SIZE);
    let before = shown.missing("/random-1m.bin");
    let mut done = shown.reads.lock().unwrap();
    assert!(done.len() < LAST_READ);
    done.resize(LAST_READ, 0);
    drop(done);
    let e = api::read(opened.handle, 4 * READ_SIZE as u64, READ_SIZE).unwrap_err();
    assert_eq!(e.kind, Kind::Gone, "{e}");
    assert_eq!(shown.missing("/random-1m.bin"), before);
    assert_eq!(roots(), [""; 0]);
    assert_eq!(api::snapshot().rescues, []);
    api::release(opened.handle).unwrap();
    shown.close();
}

/// In the many image @image, whose files are in @tree: a leaf of the extents that cannot be read, and a mark on
/// what is on the way to every file. A file of that leaf is refused as not read, one of another leaf opens.
fn check_marked_and_unread(image: &Path, bytes: &[u8], nodes: &[Node], tree: &Path) {
    const FOLDER: &str = "many";
    let shown = Shown::open(image, Faults::default());
    let rows = shown.list(&shown.id(FOLDER)).unwrap();
    shown.close();
    let by_inum: BTreeMap<u64, (String, String)> = rows
        .into_iter()
        .filter(|(name, ..)| name.starts_with("file-"))
        .map(|(name, id, _)| (id.rsplit(':').next().unwrap().parse().unwrap(), (name, id)))
        .collect();
    // A file from the middle of each leaf, so all its keys are there.
    let of_leaves: Vec<_> = leaves(nodes, Btree::extents)
        .filter_map(|node| {
            let of = node.bsets.iter().flat_map(|bset| keys(bytes, node, *bset));
            let inums: BTreeSet<u64> = of.map(|(_, key)| key.p.inode).collect();
            let files: Vec<_> = inums.iter().filter_map(|inum| by_inum.get(inum)).collect();
            Some((node, *files.get(files.len() / 2)?))
        })
        .collect();
    let [(unread, (_, refused)), .., (_, (name, opens))] = &of_leaves[..] else {
        panic!("the small files have less than two leaves of extents");
    };
    let want = std::fs::read(tree.join(FOLDER).join(name)).unwrap();
    // It is on every file's way.
    let marks = Marks::all(bytes, nodes, Btree::subvolumes);
    let shown = marks.open(image, Vec::new(), vec![unread.at as u64]);
    let doubt = api::doubt(refused.clone()).unwrap().expect("a doubt");
    assert!(
        doubt.kind == DoubtKind::Unread && doubt.unchecked,
        "{doubt:?}"
    );
    let e = shown.read(refused).unwrap_err();
    assert_eq!(e.kind, Kind::Unread, "{e}");
    let doubt = api::doubt(opens.clone()).unwrap().expect("a doubt");
    assert!(
        doubt.kind == DoubtKind::Unverified && !doubt.unchecked,
        "{doubt:?}"
    );
    assert!(shown.read(opens).unwrap() == want);
    marks.assert_met(&shown);
    shown.close();
    println!("damage: marked and unread: ok: only the file with both on its way is refused: {e}");
}

/// The inode @inum of a file of @size bytes, all of them in extents, saying that its sector sum is not kept
/// up, the checksum right.
fn sum_not_kept(image: &[u8], nodes: &[Node], inum: u64, size: u64) -> Vec<Patch> {
    /// `i_sectors_dirty`, in the first byte of the flags, which are the word before the two numbers.
    const DIRTY: u8 = 1 << 6;
    const FLAGS: usize = size_of::<u64>();
    let numbers = [(size / SECTOR as u64).to_le_bytes(), size.to_le_bytes()].concat();
    let mut patches = Vec::new();
    for node in leaves(nodes, Btree::inodes) {
        for &(from, to) in &node.bsets {
            let keys = keys(image, node, (from, to)).into_iter();
            let of = keys.filter(|(_, key)| key.p.offset == inum);
            let found: Vec<usize> = of
                .filter_map(|(at, _)| {
                    let mut words = at.step_by(size_of::<u64>());
                    words.find(|word| image[*word..to].starts_with(&numbers))
                })
                .collect();
            if found.is_empty() {
                continue;
            }
            let mut bytes = image[from..to].to_vec();
            for at in found {
                bytes[at - FLAGS - from] |= DIRTY;
            }
            let made = summed(&bytes, from == node.at, from - node.at).unwrap();
            patches.push((from as u64, made));
        }
    }
    assert!(!patches.is_empty(), "no inode {inum} of {size} bytes");
    patches
}

/// The file @id opens, though not all of it could be checked, and is the only one in the list so far: what it gives.
fn assert_unchecked(shown: &Shown, id: &str, what: &str) -> Vec<u8> {
    let doubt = api::doubt(id.to_string()).unwrap().expect("a doubt");
    let is = doubt.kind == DoubtKind::Unverified && doubt.unchecked;
    assert!(is, "{what}: {doubt:?}");
    let read = shown.read(id).unwrap_or_else(|e| panic!("{what}: {e}"));
    let list = listed_of(api::snapshot().disks[0].listed);
    let is: Vec<_> = list.iter().map(|(of, kind, _)| (*of, *kind)).collect();
    assert_eq!(is, [(What::File, Kind::Unverified)], "{what}");
    read
}

/// The first extent of the inode @inum says that it is not written yet, the checksum not made again.
fn unwritten(image: &[u8], nodes: &[Node], inum: u64) -> Patch {
    /// The place of the type in a key, after its length and its format.
    const TYPE: usize = 2;
    /// In the first byte of a pointer.
    const UNWRITTEN: u8 = 1 << 3;
    const WORD: usize = size_of::<u64>();
    for node in leaves(nodes, Btree::extents) {
        for &bset in &node.bsets {
            for (at, key) in keys(image, node, bset) {
                let is_extent = u32::from(image[at.start + TYPE]) == BkeyType::extent.0;
                if key.p.inode != inum || key.size == 0 || !is_extent {
                    continue;
                }
                let value = usize::from(key.u64s) * WORD - size_of::<Bkey>();
                let mut entry = at.end - value;
                while entry < at.end {
                    // An entry's type is its lowest bit set: a pointer, then the three kinds of checksum.
                    entry += match image[entry].trailing_zeros() {
                        0 => return (entry as u64, vec![image[entry] | UNWRITTEN]),
                        words @ 1..=3 => words as usize * WORD,
                        other => panic!("an extent's entry of type {other}"),
                    };
                }
            }
        }
    }
    panic!("no extent of inode {inum}");
}

/// A file of the smoke image of which one flipped bit says that an extent is not written yet, so that it would
/// read as zeroes, while the sum of its sectors still fits: it opens as one that could not be checked, and is
/// counted, without a warning. The other file below the same node opens too.
fn check_unwritten(image: &Path, bytes: &[u8], nodes: &[Node], tree: &Path) {
    const FILE: &str = "random-1m.bin";
    const HELLO: &str = "hello.txt";
    let hello_want = std::fs::read(tree.join(HELLO)).unwrap();
    let shown = Shown::open(image, Faults::default());
    let [file, hello] = [FILE, HELLO].map(|path| shown.id(path));
    let inum = shown.inum(FILE);
    shown.close();
    let marks = Marks::by(Btree::extents, vec![unwritten(bytes, nodes, inum)]);
    let want = std::fs::read(tree.join(FILE)).unwrap();
    let shown = marks.open(image, Vec::new(), Vec::new());
    let mut got = Vec::new();
    let read = || got = assert_unchecked(&shown, &file, "an extent not written");
    assert_eq!(
        warned(read),
        [texts::SETTINGS, texts::EVERY_STICK],
        "no warning"
    );
    let wrong = (0..want.len()).filter(|at| got[*at] != want[*at]).count();
    assert!(got.len() == want.len() && wrong > 0, "{wrong}");
    assert_eq!(told_of_opened(), Some(format!("{ONE_OPENED}.")));
    assert!(shown.read(&hello).unwrap() == hello_want);
    marks.assert_met(&shown);
    assert_eq!(api::snapshot().rescues, [], "nothing to rescue");
    shown.close();
    println!(
        "damage: an extent flipped to not written: ok: opened and counted, {wrong} bytes wrong"
    );
}

/// In the many image @image a file with two names in two folders, which cannot be verified, in the rescue place with
/// all files;
/// and how long the listing of the folder with all the others takes there.
fn check_rescue_many(image: &Path, bytes: &[u8], nodes: &[Node]) {
    const FILE: &str = "file-00000";
    const FOLDERS: [&str; 2] = ["nested", "many"];
    let shown = Shown::open(image, Faults::default());
    let large = shown.id(CUT_FILE);
    let before = shown.reads.lock().unwrap().len();
    shown.read(&large).unwrap();
    let is_node = |at: &u64| nodes.iter().any(|node| node.at as u64 == *at);
    let read = shown.reads.lock().unwrap()[before..].to_vec();
    let data = read.into_iter().find(|at| !is_node(at)).expect("its data");
    shown.close();
    let marks = Marks::all(bytes, nodes, Btree::inodes);
    let shown = marks.open(image, Vec::new(), vec![data]);
    shown.list(&shown.top()).unwrap();
    shown.read(&large).expect_err("a bad sector");
    let [one, other] = FOLDERS.map(|folder| shown.id(&format!("{folder}/{FILE}")));
    assert_eq!(one, other, "one file");
    assert_eq!(shown.read(&one).unwrap(), b"file 0\n");
    shown.set_rescue(Some(Rescue {
        all: true,
        ..Rescue::default()
    }));
    let top = shown.list(&shown.rescue_top()).unwrap();
    for folder in FOLDERS {
        let (_, id, _) = top.iter().find(|row| row.0 == folder).expect("a folder");
        let begin = Instant::now();
        let rows = shown.list(id).unwrap();
        let took = begin.elapsed();
        let careful = rows.iter().filter(|row| row.0.ends_with(".incomplete"));
        let (all, careful) = (rows.len(), careful.count());
        println!("damage: rescue: {folder}: {all} rows in {took:?}, {careful} not judged in time");
        // The first names are judged, however slow the computer is.
        let judged = |row: &&Row| row.0 == FILE;
        if folder == "nested" {
            let (_, id, _) = rows.iter().find(judged).expect("the file");
            assert_eq!(shown.read(id).unwrap(), b"file 0\n");
        }
    }
    marks.assert_met(&shown);
    shown.close();
    check_rescue_list_unplugged(image, &marks, nodes);
}

/// The device is pulled between the normal listing of the folder with all the files, which @marks makes doubtful,
/// and the one in the rescue place: that finds the names in memory, but not what is to be known of the files. No
/// list of files that are all called incomplete.
fn check_rescue_list_unplugged(image: &Path, marks: &Marks, nodes: &[Node]) {
    let faults = Faults {
        patches: marks.patches.clone(),
        ..Faults::default()
    };
    let (reads, failing) = (Arc::default(), Arc::default());
    let faults = with_own_list(image, faults);
    let dev = failing_overlay(image, faults, None, &reads, &failing);
    let root = api::open_source(dev, "shown".into()).unwrap();
    let shown = Shown { root, reads };
    let many = shown.inum("many");
    shown.list(&shown.id("many")).unwrap();
    let large = shown.id(CUT_FILE);
    *failing.lock().unwrap() = Some(SourceError::Timeout);
    shown.read(&large).expect_err("no answer");
    *failing.lock().unwrap() = None;
    shown.set_rescue(Some(Rescue::default()));
    let there = format!("{}:zeroes:folder:1:{many}", shown.root);
    let done = shown.reads.lock().unwrap().clone();
    let mut extents = leaves(nodes, Btree::extents);
    let is_left = extents.any(|node| !done.contains(&(node.at as u64)));
    assert!(is_left, "nothing left to read, so nothing is tested");
    *failing.lock().unwrap() = Some(SourceError::Gone);
    let e = shown.list(&there).unwrap_err();
    assert_eq!(e.kind, Kind::Gone, "{e}");
    assert_eq!(roots(), [""; 0]);
    shown.close();
    println!("damage: rescue: ok: a device pulled before a listing: {e}");
}

/// A file of the smoke image whose inode says that its sector sum is not kept up: sound, or with only the names on
/// its way marked, all of it was checked; with the extents marked it was not, as an extent could be gone with
/// nothing to tell it by. It opens all the same, and is counted, also with one gone.
fn check_sum_not_kept(image: &Path, bytes: &[u8], nodes: &[Node], tree: &Path) {
    const FILE: &str = "random-1m.bin";
    const HELLO: &str = "hello.txt";
    let [want, hello_want] = [FILE, HELLO].map(|f| std::fs::read(tree.join(f)).unwrap());
    let shown = Shown::open(image, Faults::default());
    let [file, hello] = [FILE, HELLO].map(|path| shown.id(path));
    let inum = shown.inum(FILE);
    shown.close();
    let gone = extent_gone(bytes, nodes, inum).map(|mut patches| {
        // The first byte of each is the checksum's.
        patches.iter_mut().for_each(|(_, made)| made[0] ^= 1);
        let marks = Marks::by(Btree::extents, patches);
        ("an extent gone with a marked node", marks, false, false)
    });
    let has_gone = gone.is_some();
    let flagged = sum_not_kept(bytes, nodes, inum, want.len() as u64);
    let all = |btree| Marks::all(bytes, nodes, btree);
    let cases = [
        ("nothing marked", Marks::none(), true, true),
        ("the names marked", all(Btree::dirents), true, true),
        ("the extents marked", all(Btree::extents), false, true),
    ];
    for (what, marks, checked, right) in cases.into_iter().chain(gone) {
        let shown = marks.open(image, flagged.clone(), Vec::new());
        shown.list(&shown.top()).unwrap();
        let read = shown.read(&file).unwrap_or_else(|e| panic!("{what}: {e}"));
        assert_eq!(read == want, right, "{what}");
        let doubt = api::doubt(file.clone()).unwrap();
        assert_eq!(doubt.is_some_and(|d| d.unchecked), !checked, "{what}");
        if !checked {
            assert_unchecked(&shown, &file, what);
            let list = listed_of(api::snapshot().disks[0].listed);
            let is = (What::File, Kind::Unverified, Some(format!("/{FILE}")));
            assert_eq!(list, [is], "{what}");
        }
        assert!(shown.read(&hello).unwrap() == hello_want, "{what}");
        marks.assert_met(&shown);
        shown.close();
    }
    println!(
        "damage: a sum not kept up: ok: opened and counted with its extents marked; one gone: {has_gone}"
    );
}

/// @image with @marks, nodes of @btree whose checksum alone is wrong: each of @files, an id and what it holds, opens
/// under its own name and is right, without a warning; it is counted once, however often it is opened. The folder
/// @folder asked for as a file is not.
fn check_given(
    image: &Path,
    btree: Btree,
    marks: &Marks,
    folder: &str,
    files: &[(&String, &Vec<u8>)],
) {
    let shown = marks.open(image, Vec::new(), Vec::new());
    let rows = shown.list(&shown.top()).unwrap();
    assert_eq!(roots(), std::slice::from_ref(&shown.root), "no other place");
    let listed = || api::snapshot().disks[0].listed.expect("a list");
    assert_eq!(told_of_opened(), None, "nothing opened yet");
    let read = || {
        for _ in 0..3 {
            for (id, want) in files {
                assert!(rows.iter().any(|row| row.1 == **id), "{id}: listed");
                assert!(shown.read(id).unwrap() == **want, "{id}");
                assert_eq!(shown.doubt(id), Some(DoubtKind::Unverified), "{id}");
            }
        }
        api::open(folder.to_string(), "r").expect_err("a folder is no file");
    };
    assert_eq!(
        warned(read),
        [texts::SETTINGS, texts::EVERY_STICK],
        "no warning"
    );
    let counts = listed().counts;
    assert_eq!(counts.unverified.met, files.len() as u64, "each once");
    assert_eq!((counts.damaged.met, counts.unread.met), (0, 0));
    let mut told = format!(
        "Part of the disk's index is damaged. {} files were opened that could not be checked",
        files.len()
    );
    if btree != Btree::extents {
        told += ", and files may be missing";
    }
    assert_eq!(told_of_opened(), Some(told + "."), "{}", marks.btree);
    let list = listed_of(Some(listed()));
    let is = |(what, kind, path): &(What, Kind, Option<String>)| {
        (*what, *kind) == (What::File, Kind::Unverified) && path.is_some()
    };
    assert!(list.len() == files.len() && list.iter().all(is), "{list:?}");
    assert_eq!(shown.state(), DiskState::IndexDamaged);
    marks.assert_met(&shown);
    shown.close();
}

/// What was refused since @before.
fn refused_since(before: Refusals) -> Refusals {
    let after = api::snapshot().refused;
    Refusals {
        damaged: after.damaged - before.damaged,
        ..after
    }
}

/// The buttons on the app's screen after what @refused has made it refuse: those of its warning.
fn warned(refused: impl FnOnce()) -> Vec<String> {
    let before = api::snapshot().refused;
    refused();
    let snapshot = Snapshot {
        refused: refused_since(before),
        ..Snapshot::default()
    };
    let font = epaint_default_fonts::UBUNTU_LIGHT;
    let mut device = Device::new(font, vec2(400.0, 800.0), 1.0, Theme::Light);
    let mut screen = Screen::default();
    let frame = device.settle(&mut |ctx: &Context, input: RawInput| {
        screen.frame(ctx, input, 1.0, &snapshot, |_, _, _| None)
    });
    frame.controls.into_iter().map(|c| c.name).collect()
}

/// All that the notifications that are due say, as Java gets it.
fn notified() -> Vec<String> {
    let due = std::iter::from_fn(|| api::wait_for_notice(Some(Duration::ZERO)));
    due.flat_map(|notice| notice.to_java()).collect()
}

/// The file @id of @image, which holds @want and cannot be verified, opened again and again, by several threads too:
/// no notification of it, one entry in the list, and no name in what a locked device may show.
fn check_told_once(image: &Path, marks: &Marks, id: &str, want: &[u8]) {
    const OPENS: usize = 20;
    const THREADS: usize = 4;
    let shown = marks.open(image, Vec::new(), Vec::new());
    // So that the file's path is known.
    shown.list(&shown.top()).unwrap();
    // The disk's own notification.
    let before = notified();
    assert!(shown.read(id).unwrap() == want);
    let told = told_of_opened();
    std::thread::scope(|s| {
        for _ in 0..THREADS {
            s.spawn(|| (0..OPENS).for_each(|_| assert!(shown.read(id).unwrap() == want)));
        }
    });
    assert_eq!(told_of_opened(), told, "once");
    // At most the disk's own once more, as the first open told that files may be missing.
    let after = notified();
    let ids = after
        .iter()
        .filter(|text| ["disks", "refused"].contains(&text.as_str()));
    let ids = Vec::from_iter(ids);
    assert!(
        ids.is_empty() || ids == ["disks"],
        "{after:?} after {before:?}"
    );
    let list = listed_of(api::snapshot().disks[0].listed);
    let [(What::File, Kind::Unverified, Some(path))] = &list[..] else {
        panic!("{list:?}");
    };
    let name = path.rsplit('/').next().unwrap();
    assert!(!before.iter().any(|text| text.contains(name)), "{before:?}");
    marks.assert_met(&shown);
    shown.close();
}

/// The encrypted image, locked, with the superblock saying that it has errors.
fn check_locked(image: &Path) {
    let bytes = std::fs::read(image).unwrap();
    let faults = Faults {
        patches: superblocks(&bytes, |sb| sb.set_has_errors(true)),
        ..Faults::default()
    };
    let shown = Shown::open(image, faults);
    assert_eq!(api::snapshot().disks[0].access, Access::Locked);
    assert_eq!(shown.state(), DiskState::DamageRecorded);
    shown.close();
    println!("damage: locked: ok: damage recorded is its state");
}

/// The smoke image with each value of the option `errors` stored, and a node of each of [`BTREES`] with
/// a wrong header: the open sets the option, so the answers and the damage known are the same.
fn check_errors_option(image: &Path, bytes: &[u8], nodes: &[Node], base: &Tree) {
    let mut cases = vec![("undamaged".to_string(), Vec::new())];
    for node in nodes.iter().filter(|n| BTREES.contains(&n.btree)) {
        // The btree's id and the level, after the checksum and the magic.
        let at = node.at + size_of::<Csum>() + size_of::<u64>();
        let what = format!("the header of a {} node wrong", name(node));
        cases.push((what, vec![(at as u64, vec![bytes[at] ^ 0x80])]));
    }
    for (what, patches) in cases {
        let mut first = None;
        for action in [
            ErrorAction::fix_safe,
            ErrorAction::continue_,
            ErrorAction::ro,
            ErrorAction::panic,
        ] {
            let mut patches = patches.clone();
            patches.extend(superblocks(bytes, |sb| sb.set_error_action(action)));
            let faults = Faults {
                patches,
                ..Faults::default()
            };
            let seen = walk(image, faults, None, &Arc::default(), Some(base))
                .unwrap_or_else(|e| panic!("{what}, errors={}: {e}", action.0));
            let dirs: Vec<_> = seen.tree.dirs.into_iter().collect();
            let files: Vec<_> = seen.tree.files.into_keys().collect();
            let said = (dirs, files, seen.held, seen.given, seen.errors, seen.damage);
            let first = first.get_or_insert_with(|| said.clone());
            assert!(*first == said, "{what}, errors={}: {said:?}", action.0);
        }
        println!("damage: the option errors, {what}: ok: the same with each stored value");
    }
}

/// What the writer does to the file [`CUT_FILE`] of an image, and is stopped in the middle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cut {
    /// Stopped before the first step: only the operation is noted.
    Insert,
    /// Stopped with a part of the extents moved.
    Collapse,
    /// Stopped with the size changed and nothing removed.
    Truncate,
    /// As `Truncate`, and nothing notes the operation: damage.
    Shorten,
    /// As `Truncate`, then a snapshot, and the writer gone without a shutdown: the size is in the
    /// journal only, of the snapshot above the one the file is read in.
    Unplug,
    /// Not cut: the file's first extent is marked as bad, as a writer does that read wrong data there.
    Mark,
}

const CUTS: [Cut; 6] = [
    Cut::Insert,
    Cut::Collapse,
    Cut::Truncate,
    Cut::Shorten,
    Cut::Unplug,
    Cut::Mark,
];
const CUT_FILE: &str = "large-5m.bin";
/// Where a range of [`CUT_FILE`] is inserted or collapsed, and its length.
const CUT_AT: u64 = 1 << 20;
/// The size it is cut to, not the end of a block.
const CUT_SIZE: u64 = (1 << 20) + 100;
/// How often a collapse is tried: the second failure is set beside the running operation.
const CUT_TRIES: usize = 20;

/// The child that writes: @cut on the image file @image, stopped by the engine's own test knob, and
/// the filesystem closed. Fails if the operation was not stopped.
fn writer(image: &Path, cut: Cut) -> ExitCode {
    abfs_fs_read::init();
    let dev = CString::new(image.to_str().unwrap()).unwrap();
    let mut opts = OptsGiven::default();
    let fs = OpenFs::open([dev.as_c_str()].into_iter(), &mut opts, None).unwrap();
    let root = inode::find_by_inum(&fs, SubvolInum::ROOT).unwrap();
    let hash = str_hash::hash_info_init(&fs, &root).unwrap();
    let inum = dirent::lookup(&fs, SubvolInum::ROOT, &hash, OsStr::new(CUT_FILE)).unwrap();
    let sectors = CUT_AT / SECTOR as u64;
    let shift = |insert| {
        let mut delta = 0;
        io_misc::fcollapse_finsert(&fs, inum, sectors, sectors, insert, &mut delta)
    };
    let knob = &fs.logged_ops.fail_next;
    let arm = || knob.store(BkeyType::logged_op_finsert.0, Ordering::SeqCst);
    let stopped = match cut {
        Cut::Insert => {
            arm();
            shift(true).is_err()
        }
        Cut::Collapse => {
            // The first failure is ignored by the engine; the next one is met by a move.
            let done = AtomicBool::new(false);
            arm();
            std::thread::scope(|s| {
                s.spawn(|| {
                    while knob.load(Ordering::SeqCst) != 0 && !done.load(Ordering::SeqCst) {
                        std::hint::spin_loop();
                    }
                    arm();
                });
                let stopped = shift(false).is_err();
                done.store(true, Ordering::SeqCst);
                stopped
            })
        }
        Cut::Mark => {
            fs.request_incompat_feature(MetadataVersion::extent_flags)
                .unwrap();
            let trans = btree_trans!(&fs);
            trans
                .commit_do(None, CommitFlags::NO_ENOSPC, |t| {
                    let start = spos(inum.inum, 0, u32::MAX);
                    let mut iter = BtreeIter::new(t, Btree::extents, start, BtreeIterFlags::INTENT);
                    let k = iter.peek_slot(t)?.expect("the file's first extent");
                    let room = (usize::from(k.k.u64s) + 1) * size_of::<u64>();
                    let mut new = t.bkey_reassemble_room(k, room)?;
                    let mut ptrs = new.reborrow().arm::<PtrsMut>().expect("pointers");
                    ptrs.extent_flags_set(&fs, ExtentFlag::poisoned.into())
                        .expect("room for the flags");
                    t.update(&iter, new, UpdateTriggerFlags::empty())
                })
                .unwrap();
            true
        }
        Cut::Truncate | Cut::Shorten | Cut::Unplug => {
            let trans = btree_trans!(&fs);
            if cut != Cut::Shorten {
                let mut op = BkeyI::<LoggedOpTruncate>::new();
                op.v.subvol = inum.subvol.into();
                op.v.inum = inum.inum.into();
                op.v.new_i_size = CUT_SIZE.into();
                trans
                    .commit_do(None, CommitFlags::NO_ENOSPC, |t| {
                        logged_ops::start(t, op.as_mut())
                    })
                    .unwrap();
            }
            trans
                .commit_do(None, CommitFlags::NO_ENOSPC, |t| {
                    let mut iter = BtreeIter::uninit(t.trans());
                    let mut bi = inode::peek(t, &mut iter, inum, BtreeIterFlags::INTENT)?;
                    bi.bi_size = CUT_SIZE;
                    inode::write(t, &mut iter, &mut bi)
                })
                .unwrap();
            if cut == Cut::Unplug {
                trans
                    .commit_do(None, CommitFlags::NO_ENOSPC, |t| {
                        let (mut dir, mut top) = Default::default();
                        let root = SubvolInum::ROOT;
                        namei::create_trans(
                            t,
                            root,
                            &mut dir,
                            &mut top,
                            &mut Subvolume::default(),
                            Some(OsStr::new("snapshot")),
                            Owner::ROOT,
                            umode_t(0o40755),
                            Default::default(),
                            None,
                            None,
                            root,
                            namei::CreateFlags::SNAPSHOT,
                        )
                    })
                    .unwrap();
                fs.journal_flush().unwrap();
                std::process::exit(0);
            }
            true
        }
    };
    knob.store(0, Ordering::SeqCst);
    fs.exit().unwrap();
    if stopped {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// The file that [`steps_writer`] makes, and how often it writes it.
const STEPS_FILE: &str = "steps";
const STEPS: u64 = 2700;

/// The child that writes the empty file @name into the image file @image and gives it the sizes 1 to @steps, each one
/// saved before the next. It ends there without a shutdown, as an unplugged stick: what it saved is in the
/// journal only.
fn steps_writer(image: &Path, name: &str, steps: u64, close: bool) -> ! {
    abfs_fs_read::init();
    let dev = CString::new(image.to_str().unwrap()).unwrap();
    let fs = OpenFs::open(
        [dev.as_c_str()].into_iter(),
        &mut OptsGiven::default(),
        None,
    )
    .unwrap();
    let trans = btree_trans!(&fs);
    let mut made = 0;
    trans
        .commit_do(None, CommitFlags::NO_ENOSPC, |t| {
            let (mut dir, mut file) = Default::default();
            inode::init_early(&fs, &mut file);
            namei::create_trans(
                t,
                SubvolInum::ROOT,
                &mut dir,
                &mut file,
                &mut Subvolume::default(),
                Some(OsStr::new(name)),
                Owner::ROOT,
                umode_t(0o100644),
                Default::default(),
                None,
                None,
                SubvolInum::default(),
                namei::CreateFlags::empty(),
            )?;
            made = file.bi_inum;
            Ok(())
        })
        .unwrap();
    let inum = SubvolInum {
        subvol: 1,
        inum: made,
    };
    for size in 1..=steps {
        trans
            .commit_do(None, CommitFlags::NO_ENOSPC, |t| {
                let mut iter = BtreeIter::uninit(t.trans());
                let mut bi = inode::peek(t, &mut iter, inum, BtreeIterFlags::INTENT)?;
                bi.bi_size = size;
                inode::write(t, &mut iter, &mut bi)
            })
            .unwrap();
        fs.journal_flush().unwrap();
    }
    drop(trans);
    if close {
        fs.exit().unwrap();
    }
    std::process::exit(0);
}

/// Where the buckets of the journal of the filesystem in @image begin, in the order they are written in, and the
/// number of the entry each begins with, 0 for none. @head is the image's beginning.
fn journal_buckets(image: &Path, head: &[u8]) -> Vec<(u64, u64)> {
    let sb = Sb::<Unvalidated>::from_bytes(&head[SB_AT..]).unwrap();
    let magic = sb.jset_magic();
    let file = std::fs::File::open(image).unwrap();
    let first = |at| {
        let mut block = [0u64; 512];
        let bytes = plain_bytes_mut(&mut block[..]);
        file.read_exact_at(bytes, at).unwrap();
        let entry = cast_plain::<Head<Jset>>(bytes).unwrap();
        let seq = entry.seq.get();
        if entry.magic.get() == magic { seq } else { 0 }
    };
    let size = u64::from(sb_member(sb, 0).unwrap().bucket_size.get()) * SECTOR as u64;
    let sb = &head[SB_AT..][..size_of_val(sb)];
    let runs = &sb[section(sb, SbFieldType::journal_v2).unwrap()][size_of::<u64>()..];
    let word = |at: &[u8]| u64::from_le_bytes(at.try_into().unwrap());
    let buckets = runs.as_chunks::<16>().0.iter().flat_map(|run| {
        let (start, nr) = run.split_at(8);
        word(start)..word(start) + word(nr)
    });
    buckets
        .map(|bucket| (bucket * size, first(bucket * size)))
        .collect()
}

/// [`steps_writer`] in a process of its own, which closes the filesystem at the end only if @close.
fn write_steps(image: &Path, name: &str, steps: u64, close: bool) {
    let wrote = Command::new(std::env::current_exe().unwrap())
        .env(
            STEPS_ENV,
            format!("{name} {steps} {close} {}", image.to_str().unwrap()),
        )
        .stdout(Stdio::null())
        .status();
    assert!(wrote.unwrap().success());
}

/// A disk pulled out twice, each time with a flush half written: the first one is in the superblock's list of what a
/// recovery gave up. Nothing that was saved is missing, and nothing is said. It is opened once more
/// without the first one, and only then: another failure of that kind is told as it is. If that one is whole, unread.
fn check_pulled_twice(image: &Path, copy: &Path) {
    const SAVED: u64 = 20;
    std::fs::copy(image, copy).unwrap();
    write_steps(copy, STEPS_FILE, SAVED + 1, false);
    let size = |shown: &Shown| shown.read(&shown.id(STEPS_FILE)).unwrap().len() as u64;
    // The newest flush of @bytes after the entry @after torn, the entries after that one gone.
    let tear = |bytes: &mut Vec<u8>, after: u64, first: bool| {
        let entries = journal(bytes);
        let mut flushes = entries.iter().filter(|e| e.flush && e.seq > after);
        let torn = if first {
            flushes.next()
        } else {
            flushes.next_back()
        };
        let torn = torn.expect("a flush").seq;
        for e in entries.iter().filter(|e| e.seq >= torn) {
            match e.seq == torn {
                true => bytes[e.at] ^= 1,
                false => bytes[e.at..][..e.len].fill(0),
            }
        }
        torn
    };
    let mut bytes = std::fs::read(copy).unwrap();
    let first = tear(&mut bytes, 0, false);
    std::fs::write(copy, &bytes).unwrap();
    let shown = open_own(copy, Vec::new(), Vec::new());
    let saved = size(&shown);
    assert!((SAVED..=SAVED + 1).contains(&saved), "{saved}");
    shown.close();

    write_steps(copy, "again", 1, false);
    let mut bytes = std::fs::read(copy).unwrap();
    let second = tear(&mut bytes, first, true);
    std::fs::write(copy, &bytes).unwrap();
    assert!(journal(&bytes).iter().any(|e| e.seq == first && e.flush));
    let shown = open_own(copy, Vec::new(), Vec::new());
    let (warning, state) = (shown.warning(&shown.top()), shown.state());
    assert_eq!((warning, state), (None, DiskState::NoDamageRecorded));
    assert_eq!(size(&shown), saved);
    let opened = superblock_reads(&shown.reads);
    shown.close();
    assert_eq!(std::fs::read(copy).unwrap(), bytes, "written to");

    // The first one whole after all, and nothing of the second use: a recovery did not find what was saved there. An
    // older state is shown, with a word.
    let entries = journal(&bytes);
    let whole = entries.iter().find(|e| e.seq == first).unwrap().at;
    let mut patches = vec![(whole as u64, vec![bytes[whole] ^ 1])];
    let later = entries.iter().filter(|e| e.seq > first);
    patches.extend(later.map(|e| (e.at as u64, vec![0; e.len])));
    let shown = open_own(copy, patches, Vec::new());
    let (state, cut_off) = (shown.state(), shown.cut_off());
    let want = (DiskState::NoDamageRecorded, true);
    assert_eq!((state, cut_off), want, "a whole flush that was given up");
    shown.close();

    // The stick pulled out at the first read of the second try: that is told.
    let reads = Arc::default();
    let engine = open_engine(&[overlay(copy, Faults::default(), None, &reads)], None);
    let vol = engine
        .and_then(Volume::new)
        .unwrap_or_else(|e| panic!("{e}"));
    vol.close().result.unwrap();
    let before = {
        let reads = reads.lock().unwrap();
        let starts = reads
            .iter()
            .enumerate()
            .filter(|(_, at)| **at == SB_AT as u64);
        starts.map(|(nr, _)| nr).nth(opened / 2).unwrap()
    };
    let gone = overlay(copy, Faults::default(), Some(before), &Arc::default());
    let failed = open_engine(&[gone], None)
        .err()
        .expect("opened without the stick");
    assert_eq!(failed.cause(), abfs_fs_read::Cause::Gone, "{failed}");

    // An entry twice is an error of the same kind. It fails again: the first error, and no third open.
    let entries = journal(&bytes);
    let twice = entries.iter().rfind(|e| e.flush && e.seq < first).unwrap();
    let empty = journal_buckets(copy, &bytes)
        .into_iter()
        .find(|b| b.1 == 0)
        .unwrap();
    let twice = (empty.0, bytes[twice.at..][..twice.len].to_vec());
    let torn = journal(&bytes)
        .into_iter()
        .find(|e| e.seq == first)
        .unwrap();
    let gone = (torn.at as u64, vec![0; torn.len]);
    // With the first torn flush, and without it, when there is no reason for a second open.
    for (patches, most) in [
        (vec![twice.clone()], opened),
        (vec![twice, gone], opened / 2),
    ] {
        let reads = Arc::default();
        let faults = Faults {
            patches,
            ..Faults::default()
        };
        let dev = overlay(copy, with_own_list(copy, faults), None, &reads);
        let failed = open_engine(&[dev], None)
            .err()
            .expect("an entry twice opens")
            .to_string();
        assert!(failed.contains("fsck_errors_not_fixed"), "{failed}");
        let tried = superblock_reads(&reads);
        assert!(tried <= most, "{tried} reads of the superblock, not {most}");
    }
    println!(
        "damage: pulled out twice: ok: entries {first} and {second} torn, {saved} steps shown, no word"
    );
}

/// A disk used and closed properly, more often than its journal has buckets: never a word. Then used once more and
/// pulled out, and the superblock's writes of that use lost, though the stick said they were done: it is marked as
/// shut down cleanly, and what was saved is not shown. Unread; but not for the first entry after the mark, which a
/// stick pulled out right at the start of a use has too, nor for one that is torn. Unread too if one of the places looked at
/// cannot be read.
fn check_marked_clean(image: &Path, copy: &Path) {
    const USES: u64 = 20;
    std::fs::copy(image, copy).unwrap();
    for nr in 1..=USES {
        write_steps(copy, &format!("use{nr}"), 7 * nr, true);
        let shown = open_own(copy, Vec::new(), Vec::new());
        let (warning, state) = (shown.warning(&shown.top()), shown.state());
        assert_eq!(
            (warning, state),
            (None, DiskState::NoDamageRecorded),
            "use {nr}"
        );
        let size = shown.read(&shown.id(&format!("use{nr}"))).unwrap().len() as u64;
        assert_eq!(size, 7 * nr);
        shown.close();
    }
    let before = std::fs::read(copy).unwrap();
    // The section's own header, then its fields: the entry's number is the last of them, after 8 bytes.
    let clean = section(&before[SB_AT..], SbFieldType::clean).unwrap().start + size_of::<u64>();
    let mark = SB_AT + clean + 8;
    let mark = u64::from_le_bytes(before[mark..][..8].try_into().unwrap());
    write_steps(copy, "pulled", 5, false);
    let mut lost = std::fs::read(copy).unwrap();
    for (at, sb) in superblocks(&before, |_| ()) {
        lost[at as usize..][..sb.len()].copy_from_slice(&sb);
    }
    std::fs::write(copy, &lost).unwrap();
    let later = journal(&lost);
    let later: Vec<&Entry> = later.iter().filter(|e| e.seq > mark).collect();
    assert!(
        later.iter().filter(|e| e.flush).count() > 2,
        "{mark}: {later:?}"
    );
    let gone = |from: usize| later[from..].iter().map(|e| (e.at as u64, vec![0; e.len]));
    let torn = (later[1].at as u64, vec![lost[later[1].at] ^ 1]);
    for (what, patches, cut_off) in [
        ("what was saved after the mark", Vec::new(), true),
        ("the first entry after it", gone(1).collect(), false),
        ("a torn one", gone(2).chain([torn]).collect(), false),
    ] {
        let shown = open_own(copy, patches, Vec::new());
        // Nothing failed to be read, and beside its name nothing is said.
        assert_eq!(shown.state(), DiskState::NoDamageRecorded, "{what}");
        let warning = shown.warning(&shown.top());
        let want = cut_off.then(|| texts::CUT_OFF.to_string());
        assert_eq!(warning, want, "{what}");
        assert!(!api::status().contains(PART_UNREAD), "{what}");
        let beside = summary().expect("a root");
        assert!(!beside.contains(texts::ROOT_UNREAD), "{what}: {beside}");
        assert_eq!(shown.cut_off(), cut_off, "{what}");
        shown.close();
    }
    // Closed properly, and a block that cannot be read: at a place looked at, or at the one after these.
    std::fs::write(copy, &before).unwrap();
    let at = later[0].at as u64;
    let buckets = journal_buckets(copy, &before);
    let here = buckets.iter().rposition(|(first, _)| *first <= at).unwrap();
    let next = |n: usize| buckets[(here + n) % buckets.len()].0;
    for (bad, state) in [
        (at, DiskState::Unread),
        (next(1), DiskState::Unread),
        (next(2), DiskState::NoDamageRecorded),
    ] {
        let shown = open_own(copy, Vec::new(), vec![bad]);
        assert_eq!(shown.state(), state, "closed properly, {bad} unreadable");
        assert!(!shown.cut_off(), "closed properly, {bad} unreadable");
        shown.close();
    }
    println!(
        "damage: marked clean: ok: no word after {USES} uses closed properly; unread if the mark stayed"
    );
}

/// The links image as above: marked as shut down cleanly, what was saved after that not shown. In a folder below the
/// first are symlinks that lead nowhere. Every read worked, so nothing is said of that folder, only of the disk.
fn check_cut_off_links(image: &Path, copy: &Path) {
    std::fs::copy(image, copy).unwrap();
    write_steps(copy, "use", 7, true);
    let before = std::fs::read(copy).unwrap();
    let shown = open_own(copy, Vec::new(), Vec::new());
    let rows = shown.list(&shown.id("links")).unwrap();
    assert_eq!(shown.warning(&shown.id("links")), None);
    shown.close();
    write_steps(copy, "pulled", 5, false);
    let mut lost = std::fs::read(copy).unwrap();
    for (at, sb) in superblocks(&before, |_| ()) {
        lost[at as usize..][..sb.len()].copy_from_slice(&sb);
    }
    std::fs::write(copy, &lost).unwrap();
    let shown = open_own(copy, Vec::new(), Vec::new());
    let folder = shown.id("links");
    assert_eq!(shown.list(&folder).unwrap().len(), rows.len());
    assert!(shown.cut_off());
    assert_eq!(shown.warning(&folder).as_deref(), Some(texts::CUT_OFF));
    let counts = api::snapshot().disks[0].listed.expect("a list").counts;
    assert_eq!(counts.folders.met, 0);
    shown.close();
    println!("damage: cut off, symlinks that lead nowhere: ok: only that changes are lost");
}

fn superblock_reads(reads: &Mutex<Vec<u64>>) -> usize {
    let reads = reads.lock().unwrap();
    reads.iter().filter(|at| **at == SB_AT as u64).count()
}

/// The bytes of the entry with the highest number in the journal bucket of 1 MiB that begins at @at in @image.
fn last_entry(image: &Path, magic: u64, at: u64) -> Vec<u8> {
    let mut bucket = vec![0u64; (1 << 20) / size_of::<u64>()];
    let bytes = plain_bytes_mut(&mut bucket[..]);
    let file = std::fs::File::open(image).unwrap();
    file.read_exact_at(bytes, at).unwrap();
    let last = bytes
        .chunks(4096)
        .enumerate()
        .filter(|(_, block)| cast_plain::<Head<Jset>>(block).unwrap().magic.get() == magic)
        .max_by_key(|(_, block)| cast_plain::<Head<Jset>>(block).unwrap().seq.get())
        .unwrap()
        .0;
    let entry = Jset::<Unvalidated>::from_bytes(&bytes[last * 4096..]).unwrap();
    let len = size_of_val(entry);
    bytes[last * 4096..][..len].to_vec()
}

/// @entry as one written @more entries later, @flush or not; @torn: with a wrong checksum.
fn entry_after(entry: &[u8], more: u64, flush: bool, torn: bool) -> Vec<u8> {
    let mut room = vec![0u64; entry.len().div_ceil(size_of::<u64>())];
    let made = plain_bytes_mut(&mut room[..]);
    made[..entry.len()].copy_from_slice(entry);
    let jset = Jset::<Unvalidated>::from_bytes_mut(made).unwrap();
    jset.seq = (jset.seq.get() + more).into();
    jset.set_no_flush(!flush);
    jset.csum = csum_vstruct(None, jset.csum_type(), jset.nonce(), jset);
    made[0] ^= u8::from(torn);
    made[..entry.len()].to_vec()
}

/// A journal too long to be read whole, and one of its buckets begins with
/// nothing: an older state may open. Wherever that bucket is, the newest state is shown
/// or there is a word; and for one of them it is the look at the buckets that follow (`journal_goes_on`), which says no damage.
/// With nothing gone there is no word, though that look finds older entries and buckets never written.
fn check_long_journal(image: &Path, copy: &Path) {
    let copied = Command::new("cp")
        .arg("--sparse=always")
        .args([image, copy])
        .status();
    assert!(copied.unwrap().success());
    write_steps(copy, STEPS_FILE, STEPS, false);
    let mut head = vec![0; 1 << 20];
    std::fs::File::open(copy)
        .unwrap()
        .read_exact_at(&mut head, 0)
        .unwrap();
    let buckets = journal_buckets(copy, &head);
    let newest = (0..buckets.len()).max_by_key(|i| buckets[*i].1).unwrap();
    let used: Vec<usize> = (0..buckets.len()).filter(|i| buckets[*i].1 != 0).collect();
    assert!(buckets.len() > 64 && used.len() > 4, "{buckets:?}");
    // What is shown, and why the file is not given out if it is not.
    let open = |patches: Vec<Patch>, bad: Vec<u64>| {
        static SEQ: AtomicU64 = AtomicU64::new(1 << 20);
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);
        let own = superblocks(&head, |sb| sb.seq = seq.into());
        let faults = Faults {
            patches: [patches, own].concat(),
            bad,
            ..Faults::default()
        };
        let shown = Shown::open(copy, faults);
        let (warning, state) = (shown.warning(&shown.top()), shown.state());
        let listed = shown.list(&shown.top()).unwrap();
        let file = listed.into_iter().find(|row| row.0 == STEPS_FILE);
        let size = file.map(|row| shown.read(&row.1).map(|data| data.len() as u64));
        shown.close();
        (warning, state, size)
    };
    // An older state: as a read failed, or @cut_off, which is known only if none did.
    let older = |cut_off: bool,
                 (warning, state, size): (
        Option<String>,
        DiskState,
        Option<Result<u64, AppError>>,
    )| {
        let warning = warning.expect("a warning");
        assert_eq!(warning.contains(PART_UNREAD), !cut_off, "{warning}");
        assert_eq!(warning.contains(texts::CUT_OFF), cut_off, "{warning}");
        let states = [DiskState::Unread, DiskState::NoDamageRecorded];
        assert_eq!(state, states[usize::from(cut_off)]);
        let refused = size.is_none_or(|size| size.is_err_and(|e| e.kind == Kind::Unread));
        assert!(refused, "the file of an older state is given out");
    };

    let (warning, state, size) = open(Vec::new(), Vec::new());
    assert_eq!((warning, state), (None, DiskState::NoDamageRecorded));
    assert_eq!(size.unwrap().unwrap(), STEPS);

    // Old entries with empty buckets between them, where the newest ones are not: nothing is missing.
    let mut old = vec![0; 4096];
    let first = std::fs::File::open(copy).unwrap();
    first.read_exact_at(&mut old, buckets[used[0]].0).unwrap();
    let free = buckets.iter().skip(newest + 1).step_by(2);
    let (warning, state, size) = open(free.map(|b| (b.0, old.clone())).collect(), Vec::new());
    assert_eq!((warning, state), (None, DiskState::NoDamageRecorded));
    assert_eq!(size.unwrap().unwrap(), STEPS);

    // What a plain pull leaves of the writes that were under way: nothing that was saved is missing.
    let magic = cast_plain::<SbHead>(&head[SB_AT..]).unwrap().jset_magic();
    let entry = last_entry(copy, magic, buckets[newest].0);
    let at = |n: usize| buckets[newest + n].0;
    let torn = |n| (at(n), entry_after(&entry, n as u64, true, true));
    let unsaved = |n| (at(n), entry_after(&entry, n as u64, false, false));
    let left = [
        ("the first entry of the next bucket torn", vec![torn(1)]),
        (
            "an empty bucket, then one that was not flushed",
            vec![unsaved(2)],
        ),
        ("an empty bucket, then a torn one", vec![torn(2)]),
        (
            "a torn one, an empty bucket, then two not flushed",
            vec![torn(1), unsaved(3), unsaved(4)],
        ),
    ];
    let wrong: Vec<_> = left
        .into_iter()
        .filter_map(|(what, patches)| {
            let (warning, state, size) = open(patches, Vec::new());
            let right = warning.is_none() && state == DiskState::NoDamageRecorded;
            let right = right && matches!(&size, Some(Ok(STEPS)));
            (!right).then_some(what)
        })
        .collect();
    assert!(wrong.is_empty(), "not shown as they are: {wrong:?}");
    // The same place, but flushed: then what the empty bucket had was saved too.
    older(
        true,
        open(
            vec![(at(2), entry_after(&entry, 2, true, false))],
            Vec::new(),
        ),
    );

    let mut told = 0;
    let holes: Vec<usize> = used.into_iter().filter(|i| *i != newest).collect();
    for &hole in &holes {
        let mut high = [0; 4096];
        first.read_exact_at(&mut high, buckets[hole].0).unwrap();
        // Its number, too high by 65536.
        high[offset_of!(Head<Jset>, seq) + 2] ^= 1;
        for block in [vec![0; 4096], high.to_vec()] {
            let shown = open(vec![(buckets[hole].0, block)], Vec::new());
            match &shown {
                (None, state, size) => {
                    assert_eq!(*state, DiskState::NoDamageRecorded, "bucket {hole}");
                    assert_eq!(
                        size.as_ref().unwrap().as_ref().unwrap(),
                        &STEPS,
                        "bucket {hole}"
                    );
                }
                (Some(warning), ..) if warning.contains(texts::CUT_OFF) => {
                    older(true, shown);
                    told += 1;
                }
                (Some(_), state, _) => assert_eq!(*state, DiskState::IndexDamaged, "bucket {hole}"),
            }
        }
    }
    assert!(told > 0, "no hole of {buckets:?} led to an older state");
    // The newest entries may be in a bucket that cannot be read, also in one that the engine does not try.
    for next in (newest + 1..=newest + 32).step_by(3) {
        older(
            false,
            open(Vec::new(), vec![buckets[next % buckets.len()].0]),
        );
    }
    // A block gone in the middle of the newest bucket.
    older(
        true,
        open(
            vec![(buckets[newest].0 + 8 * 4096, vec![0; 4096])],
            Vec::new(),
        ),
    );
    std::fs::remove_file(copy).unwrap();
    println!(
        "damage: a long journal: ok: {} buckets, the newest state shown; with one of the {} before the newest gone \
         never an older one without a word, {told} times by the entries after it",
        buckets.len(),
        holes.len()
    );
}

/// A size change that its writer did not finish: the file is given out only if it is whole, as it was
/// or as it was to be. The images are copies of @image in the directory @dir, written by the engine.
fn check_cut_off(image: &Path, tree: &Path, dir: &Path) {
    let old = std::fs::read(tree.join(CUT_FILE)).unwrap();
    std::fs::create_dir_all(dir).unwrap();
    for (n, cut) in CUTS.into_iter().enumerate() {
        let copy = dir.join(format!("{cut:?}.img"));
        let made = (0..CUT_TRIES).any(|_| {
            std::fs::copy(image, &copy).unwrap();
            let status = Command::new(std::env::current_exe().unwrap())
                .env(WRITER_ENV, &copy)
                .env(CUT_ENV, n.to_string())
                .stdout(Stdio::null())
                .status()
                .unwrap();
            // Killed or a panic is no "not stopped": 1 says that.
            assert!(matches!(status.code(), Some(0 | 1)), "{cut:?}: {status}");
            status.success()
        });
        assert!(made, "{cut:?}: not stopped in {CUT_TRIES} tries");
        let shown = Shown::open(&copy, Faults::default());
        let id = shown.id(CUT_FILE);
        let read = shown.read(&id);
        match cut {
            Cut::Insert => assert!(read.unwrap() == old, "{cut:?}: not the old file"),
            Cut::Truncate | Cut::Unplug => {
                let want = &old[..CUT_SIZE as usize];
                assert!(read.unwrap() == want, "{cut:?}: not the new file");
            }
            Cut::Collapse | Cut::Shorten | Cut::Mark => {
                assert_eq!(read.unwrap_err().kind, Kind::Damaged, "{cut:?}");
                // The mark is on the file's data; what a writer left half done is in the index.
                let state = match cut {
                    Cut::Mark => DiskState::DamageFound,
                    _ => DiskState::IndexDamaged,
                };
                assert_eq!(shown.state(), state, "{cut:?}");
            }
        }
        let other = shown.id("random-1m.bin");
        assert_eq!(shown.doubt(&other), None, "{cut:?}: another file");
        let said = shown.doubt(&id);
        let reads = shown.reads.lock().unwrap().clone();
        shown.close();
        if cut == Cut::Collapse {
            check_marked_ops(&copy, &reads, &id);
        }
        std::fs::remove_file(&copy).unwrap();
        println!("damage: a size change cut off, {cut:?}: ok: the file {said:?}, others trusted");
    }
    std::fs::remove_dir(dir).unwrap();
}

/// The file @id of @image, half moved, and the checksum alone wrong of the nodes among @reads that note it: it is
/// damaged as before.
fn check_marked_ops(image: &Path, reads: &[u64], id: &str) {
    let bytes = std::fs::read(image).unwrap();
    let nodes = nodes(&bytes, reads);
    let marks = Marks::all(&bytes, &nodes, Btree::logged_ops);
    let shown = marks.open(image, Vec::new(), Vec::new());
    let e = shown.read(id).unwrap_err();
    assert_eq!(e.kind, Kind::Damaged, "{e}");
    marks.assert_met(&shown);
    shown.close();
}

/// The root of a btree that is never empty, recorded as another's: the disk
/// does not open, or says which btree lost data, and the root folder is damaged.
fn check_relabelled(image: &Path, bytes: &[u8]) {
    let mut said = Vec::new();
    for btree in [
        Btree::dirents,
        Btree::inodes,
        Btree::subvolumes,
        Btree::snapshots,
    ] {
        let name = btree.name().unwrap();
        let faults = Faults {
            patches: relabelled(bytes, btree, Btree::quotas),
            ..Faults::default()
        };
        let root =
            match api::open_source(overlay(image, faults, None, &Arc::default()), name.into()) {
                Ok(root) => root,
                Err(e) => {
                    said.push(format!("{name}: not opened: {e}"));
                    continue;
                }
            };
        let lost = Sign::LostBtree(name);
        let known = damage(&root);
        assert!(
            known.signs(Origin::Found).any(|s| *s == lost),
            "{name}: {known:?}"
        );
        let doubt = api::doubt(format!("{root}:1:4096")).unwrap();
        let kind = doubt.as_ref().map(|d| d.kind);
        assert_eq!(kind, Some(DoubtKind::Damaged), "{name}: {doubt:?}");
        said.push(format!("{name}: damaged"));
        api::close(root).unwrap();
    }
    assert!(said.iter().any(|s| s == "dirents: damaged"), "{said:?}");
    println!("damage: a root relabelled: ok: {}", said.join("; "));
}

fn images() -> PathBuf {
    if let Some(dir) = std::env::var_os("ABFS_APP_IMAGES") {
        return dir.into();
    }
    let abfs = std::env::var_os("ABFS").unwrap_or_else(|| "/var/tmp/abfs".into());
    Path::new(&abfs).join("images")
}

/// The images: the name of each, which is that of its directory, and its file.
const IMAGES: [(&str, &str); 6] = [
    ("smoke", "smoke.img"),
    ("compressed", "compressed.img"),
    ("links", "links.img"),
    ("encrypted", "clear-key.img"),
    ("many", "many.img"),
    ("unclean", "unclean.img"),
];
/// The small ones of them, each of the same files.
const SMALL: [&str; 4] = ["smoke", "compressed", "links", "encrypted"];
/// Into how many parts the unreadable nodes of the unclean image go.
const UNREAD_PARTS: usize = 8;
/// How many parts there are, without those of [`SOUND_ENV`]: one that gets lost is noticed.
const NR_PARTS: usize = 83;
/// How many parts run at a time unless `--jobs` says otherwise.
const JOBS: usize = 4;

/// The directory of a run, where its parts leave what others need: where an undamaged walk read each image
/// ("reads-IMAGE"), and of each part its output ("NAME.log") and, once it is through, its numbers ("NAME.done").
struct Dir(PathBuf);

impl Dir {
    fn of_run() -> Dir {
        Dir(std::env::var_os(DIR_ENV)
            .expect("the run's directory")
            .into())
    }

    fn keep_reads(&self, kind: &str, reads: &[u64]) {
        let lines: Vec<String> = reads.iter().map(u64::to_string).collect();
        std::fs::write(self.0.join(format!("reads-{kind}")), lines.join("\n")).unwrap();
    }

    fn reads(&self, kind: &str) -> Vec<u64> {
        let text = std::fs::read_to_string(self.0.join(format!("reads-{kind}"))).unwrap();
        text.lines().map(|at| at.parse().unwrap()).collect()
    }

    fn log(&self, part: &str) -> PathBuf {
        self.0.join(format!("{part}.log"))
    }

    fn done(&self, part: &str) -> PathBuf {
        self.0.join(format!("{part}.done"))
    }
}

/// Where the image @kind is, and the files it was made of.
fn place(kind: &str) -> (PathBuf, PathBuf) {
    let (_, file) = IMAGES.iter().find(|(of, _)| *of == kind).expect("an image");
    let dir = images().join(kind);
    (dir.join(file), dir.join("tree"))
}

/// An image, and what the undamaged walk of it read.
struct Image {
    path: PathBuf,
    tree: PathBuf,
    bytes: Vec<u8>,
    reads: Vec<u64>,
    nodes: Vec<Node>,
}

impl Image {
    fn of(kind: &str) -> Image {
        let (path, tree) = place(kind);
        let bytes = std::fs::read(&path).unwrap();
        let reads = Dir::of_run().reads(kind);
        let nodes = nodes(&bytes, &reads);
        Image {
            path,
            tree,
            bytes,
            reads,
            nodes,
        }
    }
}

impl Total {
    fn of(&self, end: End) -> usize {
        self.ends.get(&end).copied().unwrap_or(0)
    }

    fn add(&mut self, other: &Total) {
        for (&end, n) in &other.ends {
            *self.ends.entry(end).or_default() += n;
        }
        for (sum, more) in self.held.iter_mut().zip(&other.held) {
            sum.add(more);
        }
        self.given.add(&other.given);
    }

    /// The files held back as @kind.
    fn held_back(&self, kind: Kind) -> usize {
        let t = self.held[HELD.iter().position(|k| *k == kind).unwrap()];
        t.wrong + t.failed + t.right + t.unknown
    }
}

/// What the cases of the parts came to, those of each rule apart.
#[derive(Default)]
struct Totals {
    /// In the smoke image.
    flips: Total,
    /// In the many image.
    late: Total,
    unread: Total,
    sums: Total,
}

impl Totals {
    /// Each with its name, and how a case of it must not end.
    fn all(&mut self) -> [(&'static str, &mut Total, &'static [End]); 4] {
        const NEVER: &[End] = &[
            End::WrongFile,
            End::WrongSilent,
            End::FalseAlarm,
            End::Crash,
        ];
        [
            ("damaged", &mut self.flips, NEVER),
            ("damaged, many", &mut self.late, NEVER),
            ("sound, a read failed", &mut self.unread, NEVER),
            ("checksum made again", &mut self.sums, &[End::Crash]),
        ]
    }

    /// The numbers as lines, "NAME, tab, end, held or given, tab, numbers"; [`Totals::add_lines`] reads them.
    fn lines(&mut self) -> String {
        let mut text = String::new();
        for (name, total, _) in self.all() {
            for (end, n) in &total.ends {
                writeln!(text, "{name}\tend\t{}\t{n}", end_text(*end)).unwrap();
            }
            let held = HELD.iter().zip(&total.held);
            let held = held.map(|(kind, t)| ("held", format!("{kind:?}"), t));
            let given = ("given", "Unverified".to_string(), &total.given);
            for (what, kind, t) in held.chain([given]) {
                let Tally {
                    wrong,
                    failed,
                    right,
                    unknown,
                } = t;
                writeln!(
                    text,
                    "{name}\t{what}\t{kind}\t{wrong}\t{failed}\t{right}\t{unknown}"
                )
                .unwrap();
            }
        }
        text
    }

    fn add_lines(&mut self, text: &str) {
        for line in text.lines() {
            let fields: Vec<&str> = line.split('\t').collect();
            let mut more = Total::default();
            let n = |at: usize| fields[at].parse::<usize>().unwrap();
            if fields[1] == "end" {
                let of = ENDS.iter().find(|end| end_text(**end) == fields[2]);
                more.ends.insert(*of.expect("an end"), n(3));
            } else {
                let tally = Tally {
                    wrong: n(3),
                    failed: n(4),
                    right: n(5),
                    unknown: n(6),
                };
                let of = HELD.iter().position(|k| format!("{k:?}") == fields[2]);
                match fields[1] {
                    "given" => more.given = tally,
                    _ => more.held[of.expect("a kind")] = tally,
                }
            }
            let mut all = self.all();
            let (_, total, _) = all
                .iter_mut()
                .find(|of| of.0 == fields[0])
                .expect("a total");
            total.add(&more);
        }
    }

    /// Whether no case ended as none of its rule may; each that did is printed.
    fn allowed(&mut self) -> bool {
        let mut good = true;
        for (what, total, never) in self.all() {
            for &end in never.iter().filter(|end| total.of(**end) > 0) {
                println!(
                    "damage: FAIL: {what}: {} times {}",
                    total.of(end),
                    end_text(end)
                );
                good = false;
            }
        }
        good
    }
}

/// A part of the test: @run in a process of its own, after the undamaged walks of the images in @needs.
struct Part {
    name: String,
    /// Whether it is of the short set.
    short: bool,
    needs: Vec<&'static str>,
    run: Box<dyn Fn(&mut Totals) + Sync>,
}

/// Every part, in the order in which they are started: first the walks others need, then the long ones.
fn parts() -> Vec<Part> {
    const SHORT: bool = true;
    const LONG: bool = false;
    fn part(
        name: impl Into<String>,
        short: bool,
        needs: &[&'static str],
        run: impl Fn(&mut Totals) + Sync + 'static,
    ) -> Part {
        Part {
            name: name.into(),
            short,
            needs: needs.to_vec(),
            run: Box::new(run),
        }
    }
    // A check of one image.
    let on = |name: &str, short, kind: &'static str, check: fn(&Path, &[u8], &[Node])| {
        part(name, short, &[kind], move |_| {
            let image = Image::of(kind);
            check(&image.path, &image.bytes, &image.nodes);
        })
    };
    // One of the small images, which each may find something else.
    let each = |name: &str, short: &'static [&str], check: fn(&[(PathBuf, Vec<u64>)])| {
        let of = |&kind: &&'static str| {
            let name = format!("{name}-{kind}");
            part(name, short.contains(&kind), &[kind], move |_| {
                check(&[(place(kind).0, Dir::of_run().reads(kind))]);
            })
        };
        SMALL.iter().map(of).collect::<Vec<_>>()
    };
    let of_btree = |btree: Btree| btree.name().unwrap();

    let mut parts = Vec::new();
    for (kind, file) in IMAGES {
        parts.push(part(whole(kind), SHORT, &[], move |_| {
            let (image, tree) = place(kind);
            let reads = match kind {
                "unclean" => check_unclean(&image, &tree),
                "smoke" | "many" => undamaged(kind, &image, Vec::new(), &tree).1,
                _ => undamaged(file, &image, Vec::new(), &tree).1,
            };
            Dir::of_run().keep_reads(kind, &reads);
        }));
    }
    for piece in 0..UNREAD_PARTS {
        parts.push(part(
            format!("unread-{piece}"),
            LONG,
            &["unclean"],
            move |totals| {
                check_unread(piece, &mut totals.unread);
            },
        ));
    }
    for (at, btree) in BTREES.into_iter().enumerate() {
        let name = of_btree(btree);
        parts.push(part(
            format!("late-{name}"),
            LONG,
            &["smoke", "many"],
            move |totals| {
                check_late(btree, &mut totals.late);
            },
        ));
        parts.push(part(
            format!("flips-{name}"),
            LONG,
            &["smoke"],
            move |totals| {
                let (path, flips) = (place("smoke").0, &smoke_flips(&mut Rng(0))[at]);
                run(
                    &flips.name,
                    &path,
                    Rule::Damaged,
                    &flips.flips,
                    &mut totals.flips,
                );
            },
        ));
        parts.push(part(
            format!("remade-{name}"),
            LONG,
            &["smoke"],
            move |totals| {
                let (path, flips) = (place("smoke").0, &smoke_flips(&mut Rng(0))[at]);
                let name = format!("{}, checksum made again", flips.name);
                let sums = &mut totals.sums;
                let silent = run(&name, &path, Rule::Damaged, &flips.remade, sums).silent;
                assert!(within_limits(btree, &silent), "{name}: no limit named");
            },
        ));
    }
    parts.push(part("lost-bsets", LONG, &["many"], |totals| {
        check_lost_bsets(&mut totals.late);
    }));
    for btree in ON_THE_WAY {
        let name = of_btree(btree);
        parts.push(part(
            format!("kinds-smoke-{name}"),
            SHORT,
            &["smoke"],
            move |_| {
                assert!(check_kind("smoke", btree) > 0, "no node of {name} read");
            },
        ));
    }
    for btree in BTREES {
        let name = of_btree(btree);
        let short = btree == Btree::dirents;
        parts.push(part(
            format!("kinds-many-{name}"),
            short,
            &["many"],
            move |_| {
                assert!(
                    check_kind("many", btree) > 0,
                    "no node above the leaves of {name}"
                );
                // The others on the way are one node each there: a part each if that changes.
                let nodes = Image::of("many").nodes;
                let mut inner = nodes.iter().filter(|n| n.level > 0);
                assert!(inner.all(|n| BTREES.contains(&n.btree) || !ON_THE_WAY.contains(&n.btree)));
            },
        ));
    }
    for kind in SMALL {
        let short = kind == "smoke";
        parts.push(part(
            format!("kinds-gone-{kind}"),
            short,
            &[kind],
            move |_| {
                check_kind_gone(kind);
            },
        ));
    }
    parts.extend(each("unverified", &["smoke"], check_unverified));
    parts.extend(each("rescue", &["smoke", "links"], check_rescue));
    // These two want something that not each of the small images has, only one of them.
    for (name, check) in [
        (
            "state-follows",
            check_state_follows as fn(&[(PathBuf, Vec<u64>)]),
        ),
        ("strays", check_strays),
    ] {
        parts.push(part(name, SHORT, &SMALL, move |_| {
            let reads = |kind: &str| (place(kind).0, Dir::of_run().reads(kind));
            check(&SMALL.map(reads));
        }));
    }
    parts.push(part("neighbours-many", LONG, &["many"], |_| {
        let many = Image::of("many");
        let folders = last_ones_folders(&many.bytes, &many.nodes);
        check_neighbours(&many.path, Ino::Dir, &folders, &many.bytes, &many.nodes);
    }));
    parts.push(on(
        "neighbours-unclean",
        LONG,
        "unclean",
        |image, bytes, nodes| {
            check_neighbours(image, Ino::File, &[], bytes, nodes);
        },
    ));

    parts.push(part("zstd-not-named", SHORT, &[], |_| {
        check_zstd_not_named()
    }));
    parts.push(part("history", SHORT, &[], |_| {
        // Errors of long ago are no damage, and do not hide a new one of the same kind: the flips in the
        // smoke image are made on this too.
        let (image, tree) = place("smoke");
        let with = "smoke, with a history of every kind of error";
        undamaged(
            with,
            &image,
            history(&std::fs::read(&image).unwrap()),
            &tree,
        );
    }));
    parts.push(part("recorded", SHORT, &[], |_| check_recorded()));
    parts.push(part("unplugged", SHORT, &["smoke"], |_| check_unplugged()));
    parts.push(part("never-shown", SHORT, &["links"], |_| {
        check_never_shown(&place("links").0, &Dir::of_run().reads("links"));
    }));
    parts.push(part("locked", SHORT, &[], |_| {
        check_locked(&images().join("encrypted/encrypted.img"));
    }));
    parts.push(part("errors-option", SHORT, &["smoke"], |_| {
        let smoke = Image::of("smoke");
        let (base, _) = undamaged("smoke", &smoke.path, Vec::new(), &smoke.tree);
        check_errors_option(&smoke.path, &smoke.bytes, &smoke.nodes, &base);
    }));
    parts.push(on("relabelled", SHORT, "smoke", |image, bytes, _| {
        check_relabelled(image, bytes);
    }));
    parts.push(on("left-out", SHORT, "smoke", check_left_out));
    parts.push(on("data-alone", SHORT, "smoke", check_data_alone));
    parts.push(on("bad-entry", SHORT, "smoke", check_bad_entry));
    parts.push(on("whose-list", SHORT, "smoke", |image, bytes, _| {
        check_whose_list(image, bytes, &place("links").0);
    }));
    parts.push(on("missing", SHORT, "smoke", check_missing));
    parts.push(on("whose-loss", SHORT, "smoke", check_whose_loss));
    parts.push(on("by-id", SHORT, "smoke", check_by_id));
    parts.push(on("sum-not-kept", SHORT, "smoke", |image, bytes, nodes| {
        check_sum_not_kept(image, bytes, nodes, &place("smoke").1);
    }));
    parts.push(on("unwritten", SHORT, "smoke", |image, bytes, nodes| {
        check_unwritten(image, bytes, nodes, &place("smoke").1);
    }));
    parts.push(on("stray-extent", SHORT, "smoke", check_stray_extent));
    parts.push(part("stray-looked-up", SHORT, &["links"], |_| {
        check_stray_looked_up(&place("links").0, &Dir::of_run().reads("links"));
    }));
    parts.push(on("folder-link", SHORT, "many", check_folder_link));
    parts.push(on(
        "link-ends",
        SHORT,
        "many",
        check_link_ends_in_a_marked_folder,
    ));
    parts.push(on("kept-id", SHORT, "many", check_kept_id));
    parts.push(on("gap", SHORT, "many", check_gap));
    parts.push(on(
        "stray-later",
        SHORT,
        "many",
        check_stray_in_a_later_leaf,
    ));
    parts.push(on(
        "marked-and-unread",
        SHORT,
        "many",
        |image, bytes, nodes| {
            check_marked_and_unread(image, bytes, nodes, &place("many").1);
        },
    ));
    parts.push(on("read-again", SHORT, "many", |image, bytes, nodes| {
        check_open_and_read_again(image, bytes, nodes, &Dir::of_run().0.join("again.img"));
    }));
    parts.push(on("rescue-many", SHORT, "many", check_rescue_many));
    parts.push(part("cut-off", SHORT, &[], |_| {
        let (image, tree) = place("smoke");
        check_cut_off(&image, &tree, &images().join("cut-off"));
    }));
    parts.push(part("long-journal", SHORT, &[], |_| {
        let image = images().join("long-journal/long-journal.img");
        check_long_journal(&image, &Dir::of_run().0.join("long-journal.img"));
    }));
    parts.push(part("pulled-twice", SHORT, &[], |_| {
        check_pulled_twice(&place("smoke").0, &Dir::of_run().0.join("pulled-twice.img"));
    }));
    parts.push(part("marked-clean", SHORT, &[], |_| {
        check_marked_clean(&place("smoke").0, &Dir::of_run().0.join("marked-clean.img"));
        check_cut_off_links(
            &place("links").0,
            &Dir::of_run().0.join("cut-off-links.img"),
        );
    }));
    parts.push(on("torn", SHORT, "unclean", |image, bytes, _| {
        check_torn(image, &journal(bytes));
    }));
    parts.push(on("journal-wrong", SHORT, "unclean", |image, bytes, _| {
        check_journal_wrong(image, &journal(bytes));
        check_journal_hole(image, &journal(bytes));
    }));
    parts.push(on("older-state", SHORT, "unclean", |image, bytes, _| {
        check_older_state(image, newest_flush(bytes));
    }));
    parts.push(part("stray-older", SHORT, &["unclean"], |_| {
        let Image {
            path, bytes, reads, ..
        } = Image::of("unclean");
        check_stray_in_an_older_state(&path, &reads, newest_flush(&bytes));
    }));
    assert_eq!(parts.len(), NR_PARTS, "how many parts there are");

    let sound = std::env::var_os(SOUND_ENV).unwrap_or_default();
    for dir in std::env::split_paths(&sound).filter(|d| !d.as_os_str().is_empty()) {
        let name = dir.file_name().unwrap().to_str().unwrap().to_string();
        parts.push(part(format!("sound-{name}"), LONG, &[], move |_| {
            let image = dir.join(format!("{name}.img"));
            undamaged(&name, &image, Vec::new(), &dir.join("tree"));
        }));
    }
    let names: BTreeSet<&str> = parts.iter().map(|part| part.name.as_str()).collect();
    assert_eq!(names.len(), parts.len(), "two parts of one name");
    parts
}

/// The name of the part with the undamaged walk of the image @kind.
fn whole(kind: &str) -> String {
    format!("whole-{kind}")
}

fn newest_flush(bytes: &[u8]) -> usize {
    let entries = journal(bytes);
    entries.iter().rfind(|e| e.flush).unwrap().at
}

fn history(bytes: &[u8]) -> Vec<Patch> {
    superblocks_with(bytes, with_history, |_| ())
}

/// Compressed extents of a type the superblock does not name: nothing is damaged.
fn check_zstd_not_named() {
    let (image, tree) = place("compressed");
    let unnamed = superblocks(&std::fs::read(&image).unwrap(), |sb| {
        sb.features -= SbFeatures::zstd;
        sb.set_compression_type_lo(0);
        sb.set_compression_type_hi(0);
    });
    let name = "compressed.img, zstd not named in the superblock";
    undamaged(name, &image, unnamed, &tree);
}

fn check_recorded() {
    let (smoke, _) = place("smoke");
    let bytes = std::fs::read(&smoke).unwrap();
    let recorded = Faults {
        patches: superblocks(&bytes, |sb| sb.set_has_errors(true)),
        ..Faults::default()
    };
    let seen = walk(&smoke, recorded, None, &Arc::default(), None).unwrap();
    assert!(seen.errors.is_empty(), "{:?}", seen.errors);
    assert!(
        seen.damage.has(Origin::Recorded) && !seen.damage.has(Origin::Found),
        "{:?}",
        seen.damage
    );
    println!(
        "damage: recorded: ok: {}",
        seen.damage.line(Origin::Recorded)
    );
}

fn check_unplugged() {
    let half = Dir::of_run().reads("smoke").len() / 2;
    let (smoke, _) = place("smoke");
    let seen = walk(&smoke, Faults::default(), Some(half), &Arc::default(), None).unwrap();
    assert!(!seen.errors.is_empty(), "unplugged and nothing failed");
    assert_eq!(seen.damage.state(), State::Unread, "{:?}", seen.damage);
    println!("damage: unplugged at read {half}: ok: reads failed, no damage shown");
}

/// The cases in the smoke image's nodes of a btree: bits flipped, and the same with the checksum made again.
struct Flips {
    name: String,
    flips: Vec<Case>,
    remade: Vec<Case>,
}

/// Those of each of [`BTREES`]. All are made by whoever needs some, so that each is the same in every part.
fn smoke_flips(rng: &mut Rng) -> Vec<Flips> {
    let smoke = Image::of("smoke");
    let history = history(&smoke.bytes);
    let of_btree = |btree| {
        let of: Vec<&Node> = smoke.nodes.iter().filter(|n| n.btree == btree).collect();
        assert!(!of.is_empty(), "no node of {:?} read", btree.name());
        let mut pick = |n: usize, make: fn(&mut Rng, &[u8], &Node) -> Case| -> Vec<Case> {
            (0..n)
                .map(|i| make(rng, &smoke.bytes, of[i % of.len()]))
                .collect()
        };
        let mut flips = pick(SMOKE_FLIPS, flip);
        for case in &mut flips {
            case.faults.patches.extend(history.iter().cloned());
        }
        Flips {
            name: format!("smoke {}", name(of[0])),
            flips,
            remade: pick(SMOKE_REMADE, remade),
        }
    };
    BTREES.into_iter().map(of_btree).collect()
}

/// Flips in the leaves of @wanted that the walk of the many image reads last.
fn check_late(wanted: Btree, total: &mut Total) {
    let mut rng = Rng(0);
    smoke_flips(&mut rng);
    let many = Image::of("many");
    for btree in BTREES {
        let is_leaf = |n: &&Node| n.btree == btree && n.level == 0;
        let mut of: Vec<&Node> = many.nodes.iter().filter(is_leaf).collect();
        of.sort_by_key(|n| std::cmp::Reverse(n.read));
        of.truncate(LATE_NODES);
        let at: Vec<String> = of.iter().map(|n| n.read.to_string()).collect();
        let name = format!(
            "many {}, nodes met at read {} of {}",
            name(of[0]),
            at.join(", "),
            many.reads.len()
        );
        let cases: Vec<Case> = (0..of.len() * LATE_FLIPS)
            .map(|i| flip(&mut rng, &many.bytes, of[i % of.len()]))
            .collect();
        if btree == wanted {
            run(&name, &many.path, Rule::Damaged, &cases, total);
        }
    }
}

fn check_lost_bsets(total: &mut Total) {
    let many = Image::of("many");
    let leaves = leaves(&many.nodes, Btree::dirents);
    let cases: Vec<Case> = leaves
        .filter_map(|n| bset_lost(&many.bytes, &many.reads, &many.nodes, n))
        .take(LOST_BSETS)
        .collect();
    let name = "many dirents, a read of data failed before";
    run(name, &many.path, Rule::Damaged, &cases, total);
}

/// The @piece of [`UNREAD_PARTS`] of the unreadable nodes of the unclean image.
fn check_unread(piece: usize, total: &mut Total) {
    let unclean = Image::of("unclean");
    let newest = newest_flush(&unclean.bytes);
    let flush = format!("newest flush of the journal at {newest}");
    let cases: Vec<Case> = unclean
        .nodes
        .iter()
        .filter(|n| BTREES.contains(&n.btree))
        .flat_map(unreadable_node)
        .chain(unreadable(&flush, newest))
        .skip(piece)
        .step_by(UNREAD_PARTS)
        .collect();
    let name = "unclean, nodes or the newest flush unreadable";
    run(name, &unclean.path, Rule::Sound, &cases, total);
}

/// Of the @parts those that @names names, with what they need; all or the short set if it names none. Err for a name
/// that there is not.
fn chosen<'a>(parts: &'a [Part], names: &[String], short: bool) -> Result<Vec<&'a Part>, String> {
    if let Some(name) = names
        .iter()
        .find(|name| !parts.iter().any(|p| p.name == **name))
    {
        let all: Vec<&str> = parts.iter().map(|p| p.name.as_str()).collect();
        return Err(format!("no part {name}, only {}", all.join(", ")));
    }
    let asked = |part: &&Part| match names {
        [] => !short || part.short,
        names => names.contains(&part.name),
    };
    let needed: BTreeSet<String> = parts
        .iter()
        .filter(asked)
        .flat_map(|p| &p.needs)
        .map(|kind| whole(kind))
        .collect();
    let is_chosen = |part: &&Part| asked(part) || needed.contains(&part.name);
    Ok(parts.iter().filter(is_chosen).collect())
}

/// Runs @part in a process of its own and prints what that wrote: whether it is through and all was right.
fn run_part(part: &Part, dir: &Dir) -> bool {
    let start = Instant::now();
    let missing = part
        .needs
        .iter()
        .map(|kind| whole(kind))
        .find(|name| !dir.done(name).exists());
    let ended = match missing {
        Some(needed) => Err(format!("not run, as {needed} failed")),
        None => {
            let log = std::fs::File::create(dir.log(&part.name)).unwrap();
            let status = Command::new(std::env::current_exe().unwrap())
                .env(PART_ENV, &part.name)
                .env(DIR_ENV, &dir.0)
                .stdin(Stdio::null())
                .stdout(log.try_clone().unwrap())
                .stderr(log)
                .status()
                .unwrap();
            match (status.success(), dir.done(&part.name).exists()) {
                (true, true) => Ok(()),
                (true, false) => Err("ended before it was through".to_string()),
                (false, _) => Err(status.to_string()),
            }
        }
    };
    // Whole, not mixed with that of another.
    let mut out = std::io::stdout().lock();
    if let Ok(log) = std::fs::read(dir.log(&part.name)) {
        out.write_all(&log).unwrap();
        if !log.ends_with(b"\n") {
            writeln!(out).unwrap();
        }
    }
    let (name, took) = (&part.name, start.elapsed().as_secs_f32());
    match &ended {
        Ok(()) => writeln!(out, "damage: part {name}: through, {took:.1} s").unwrap(),
        Err(why) => writeln!(out, "damage: part {name}: FAILED: {why}").unwrap(),
    }
    ended.is_ok()
}

/// Runs @chosen, @jobs at a time, those that others need first: the names of the ones that failed.
fn run_parts(chosen: &[&Part], jobs: usize, dir: &Dir) -> Vec<String> {
    let failed = Mutex::new(Vec::new());
    let (first, then): (Vec<&Part>, Vec<&Part>) = chosen
        .iter()
        .partition(|part| IMAGES.iter().any(|(kind, _)| part.name == whole(kind)));
    for round in [first, then] {
        let next = Mutex::new(round.into_iter());
        let work = || {
            loop {
                let Some(part) = next.lock().unwrap().next() else {
                    return;
                };
                if !run_part(part, dir) {
                    failed.lock().unwrap().push(part.name.clone());
                }
            }
        };
        std::thread::scope(|scope| {
            for _ in 0..jobs {
                scope.spawn(work);
            }
        });
    }
    failed.into_inner().unwrap()
}

/// What only all parts together can say, once each ran: that the cases tested something.
fn check_together(totals: &mut Totals) -> bool {
    let Totals {
        flips,
        late,
        unread,
        sums,
    } = totals;
    let mut good = true;
    let mut fail = |what: String| {
        println!("damage: FAIL: {what}");
        good = false;
    };
    flips.add(late);
    if flips.given.right == 0 {
        fail("no file that cannot be verified was opened and right".to_string());
    }
    if unread.held_back(Kind::Unread) == 0 {
        fail("no file held back as unread".to_string());
    }
    for (what, total) in [("damaged", &*flips), ("sound, a read failed", &*unread)] {
        if total.of(End::WrongKnown) == 0 {
            fail(format!("{what}: no answer was wrong: nothing tested"));
        }
    }
    let held_wrong = |total: &Total| total.held.iter().any(|t| t.wrong > 0);
    if !held_wrong(flips) && !held_wrong(unread) {
        fail("no file held back was wrong: nothing tested".to_string());
    }
    if !good {
        return false;
    }
    for (what, total) in [
        ("damaged", &*flips),
        ("sound, a read failed", &*unread),
        ("checksum made again, not judged", &*sums),
    ] {
        println!(
            "damage: files held back, {what}: ok: {}; {}; wrong ones that nothing was said of in {} cases",
            tallies_text(&total.held),
            total.given.given_text(),
            total.of(End::WrongFile)
        );
    }
    println!(
        "damage: rule: ok: {} cases of damage, {} with wrong answers, the damage known at each; \
         {} of a sound disk with failed reads, {} with wrong answers, the failure known at each, \
         none called damaged; {} timeouts; checksum made again (not judged): {} cases, {} wrong \
         and silent, {} with a wrong file, {} timeouts",
        flips.ends.values().sum::<usize>(),
        flips.of(End::WrongKnown),
        unread.ends.values().sum::<usize>(),
        unread.of(End::WrongKnown),
        flips.of(End::Timeout) + unread.of(End::Timeout),
        sums.ends.values().sum::<usize>(),
        sums.of(End::WrongSilent),
        sums.of(End::WrongFile),
        sums.of(End::Timeout)
    );
    true
}

/// What follows `--ignored`: names of parts, whether the short set is asked, and how many run at a time.
fn arguments() -> Result<(Vec<String>, bool, usize), String> {
    let (mut names, mut short, mut jobs) = (Vec::new(), false, JOBS);
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--short" => short = true,
            "--jobs" => {
                let n = args.next().and_then(|n| n.parse().ok());
                jobs = n.filter(|n| *n > 0).ok_or("--jobs needs a number")?;
            }
            "--ignored" | "--include-ignored" | "--nocapture" => (),
            arg if arg.starts_with('-') => return Err(format!("unknown: {arg}")),
            name => names.push(name.to_string()),
        }
    }
    if short && !names.is_empty() {
        return Err("either --short or names of parts".to_string());
    }
    Ok((names, short, jobs))
}

/// The part @name, in the process made for it.
fn child_part(name: &str) -> ExitCode {
    let parts = parts();
    let part = parts.iter().find(|part| part.name == name).expect("a part");
    let mut totals = Totals::default();
    (part.run)(&mut totals);
    if !totals.allowed() {
        return ExitCode::FAILURE;
    }
    std::fs::write(Dir::of_run().done(name), totals.lines()).unwrap();
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    if let Some(image) = std::env::var_os(WRITER_ENV) {
        let cut: usize = std::env::var(CUT_ENV).unwrap().parse().unwrap();
        return writer(Path::new(&image), CUTS[cut]);
    }
    if let Ok(steps) = std::env::var(STEPS_ENV) {
        let parts: Vec<&str> = steps.splitn(4, ' ').collect();
        let (steps, close) = (parts[1].parse().unwrap(), parts[2] == "true");
        steps_writer(Path::new(parts[3]), parts[0], steps, close);
    }
    if let Some(image) = std::env::var_os(RAW_ENV) {
        raw_child(Path::new(&image));
        return ExitCode::SUCCESS;
    }
    if let Some(image) = std::env::var_os(CHILD_ENV) {
        child(Path::new(&image));
        return ExitCode::SUCCESS;
    }
    if let Ok(name) = std::env::var(PART_ENV) {
        return child_part(&name);
    }
    if !std::env::args().any(|a| a == "--ignored" || a == "--include-ignored") {
        println!(
            "damage: ignored: needs the images of scripts/make-test-image.sh \
             (scripts/host-smoke.sh runs it with --ignored)"
        );
        return ExitCode::SUCCESS;
    }
    let parts = parts();
    let asked = arguments().and_then(|(names, short, jobs)| {
        let chosen = chosen(&parts, &names, short)?;
        Ok((chosen, jobs))
    });
    let (chosen, jobs) = match asked {
        Ok(asked) => asked,
        Err(why) => {
            println!("damage: {why}");
            return ExitCode::FAILURE;
        }
    };
    let dir = Dir(images().join(format!("damage-parts.{}", std::process::id())));
    std::fs::create_dir(&dir.0).unwrap();
    let mut failed = run_parts(&chosen, jobs, &dir);

    // Counted by what each left at its end, not by what was started.
    let mut totals = Totals::default();
    let mut through = 0;
    for part in &chosen {
        if let Ok(numbers) = std::fs::read_to_string(dir.done(&part.name)) {
            totals.add_lines(&numbers);
            through += 1;
        } else if !failed.contains(&part.name) {
            failed.push(part.name.clone());
        }
    }
    std::fs::remove_dir_all(&dir.0).unwrap();
    let (asked, all) = (chosen.len(), parts.len());
    println!(
        "damage: parts: {through} of {asked} asked are through, of {all} in all, {jobs} at a time"
    );
    if asked == all && failed.is_empty() && !check_together(&mut totals) {
        failed.push("all together".to_string());
    }
    if !failed.is_empty() || through != asked {
        println!("damage: FAILED: {}", failed.join(", "));
        return ExitCode::FAILURE;
    }
    if asked == all {
        println!("damage: passed");
    } else {
        println!("damage: passed, but only {asked} of {all} parts");
    }
    ExitCode::SUCCESS
}
