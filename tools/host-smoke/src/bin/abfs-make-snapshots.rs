// SPDX-License-Identifier: GPL-2.0-only
//! Fill a new image file with subvolumes and snapshots, by the engine's own code: no mount, no loop device.
//! Only for scripts/make-test-image.sh `--kind snapshots`, which says what is in the image; its tree has the
//! smoke tree and the empty folders [`SNAPSHOTS`] and [`SUBVOLUMES`]. IMAGE must be a regular file.

use std::error::Error;
use std::ffi::{CString, OsStr, OsString};
use std::os::unix::ffi::OsStrExt;
use std::process::ExitCode;

use bcachefs_kernel::btree::iter::CommitFlags;
use bcachefs_kernel::data::reflink;
use bcachefs_kernel::errcode::BchError;
use bcachefs_kernel::fs::{Fs, OpenFs};
use bcachefs_kernel::opts::OptsGiven;
use bcachefs_kernel::posix::dev::dev_t;
use bcachefs_kernel::posix::inode::{self, InodeUnpacked, Owner};
use bcachefs_kernel::posix::mode::umode_t;
use bcachefs_kernel::posix::namei::{self, CreateFlags};
use bcachefs_kernel::posix::{dirent, str_hash};
use bcachefs_kernel::snapshots::format::Subvolume;
use bcachefs_kernel::snapshots::subvolume::SubvolInum;

const USAGE: &str = "usage: abfs-make-snapshots IMAGE COUNT";

/// The subvolume that the snapshots are of, in the root folder.
const WORK: &str = "work";
const SNAPSHOTS: &str = "snapshots";
const SUBVOLUMES: &str = "subvolumes";
/// The file of the smoke tree whose data the files in [`WORK`] share.
const DATA: &str = "random-1m.bin";
/// What is shared at a time, and the size of a new file, which is that of two.
const BLOCK: u64 = 4096;
const SECTOR: u64 = 512;

const DIR: umode_t = umode_t(0o040755);
const FILE: umode_t = umode_t(0o100644);

type Result<T> = std::result::Result<T, BchError>;

fn find(fs: &Fs, dir: SubvolInum, name: &str) -> Result<SubvolInum> {
    let bi = inode::find_by_inum(fs, dir)?;
    let hash = str_hash::hash_info_init(fs, &bi)?;
    dirent::lookup(fs, dir, &hash, OsStr::new(name))
}

/// @name made in the folder @dir: a file or folder by @mode, or as @flags say; @of is what a snapshot is of.
fn make(
    fs: &Fs,
    dir: SubvolInum,
    name: &str,
    mode: umode_t,
    of: SubvolInum,
    flags: CreateFlags,
) -> Result<SubvolInum> {
    let mut dir_inode = InodeUnpacked::default();
    let mut made = InodeUnpacked::default();
    let mut subvol = Subvolume::default();
    inode::init_early(fs, &mut made);
    let (owner, name) = (Owner::stored(0, 0), Some(OsStr::new(name)));
    fs.trans_commit_do(None, CommitFlags::empty(), |t| {
        namei::create_trans(
            t,
            dir,
            &mut dir_inode,
            &mut made,
            &mut subvol,
            name,
            owner,
            mode,
            dev_t::NONE,
            None,
            None,
            of,
            flags,
        )
    })?;
    let subvol = match made.bi_subvol {
        0 => dir.subvol,
        new => new,
    };
    let inum = made.bi_inum;
    Ok(SubvolInum { subvol, inum })
}

/// The blocks of [`DATA`] from @from on as those of @file from @to on, @blocks of them.
fn share(fs: &Fs, file: SubvolInum, to: u64, from: u64, blocks: u64) -> Result<()> {
    let data = find(fs, SubvolInum::ROOT, DATA)?;
    let sectors = |blocks: u64| blocks * BLOCK / SECTOR;
    let (at, of, len) = (sectors(to), sectors(from), sectors(blocks));
    let (size, mut delta) = ((to + blocks) * BLOCK, 0);
    reflink::remap_range(fs, file, at, data, of, len, size, &mut delta, false).map(|_| ())
}

fn new_file(fs: &Fs, dir: SubvolInum, name: &str, from: u64) -> Result<()> {
    let none = SubvolInum::default();
    let file = make(fs, dir, name, FILE, none, CreateFlags::empty())?;
    share(fs, file, 0, from, 2)
}

fn remove(fs: &Fs, dir: SubvolInum, name: &str) -> Result<()> {
    let file = find(fs, dir, name)?;
    let (mut dir_inode, mut gone) = <(InodeUnpacked, InodeUnpacked)>::default();
    let (none, name) = (SubvolInum::default(), OsStr::new(name));
    fs.trans_commit_do(None, CommitFlags::NO_ENOSPC, |t| {
        namei::unlink_trans(t, dir, &mut dir_inode, none, &mut gone, name, false)
    })?;
    inode::rm(fs, file)
}

/// @count snapshots of [`WORK`], the first half of them of its older state; and @count empty subvolumes.
fn fill(fs: &Fs, count: usize) -> Result<()> {
    let none = SubvolInum::default();
    let work = make(fs, SubvolInum::ROOT, WORK, DIR, none, CreateFlags::SUBVOL)?;
    for (name, from) in [("same.bin", 0), ("changed.bin", 2), ("gone.bin", 4)] {
        new_file(fs, work, name, from)?;
    }
    let snapshots = find(fs, SubvolInum::ROOT, SNAPSHOTS)?;
    for nr in 0..count {
        if nr == count / 2 {
            // Its second block alone, so that it has extents of two snapshots.
            share(fs, find(fs, work, "changed.bin")?, 1, 6, 1)?;
            remove(fs, work, "gone.bin")?;
            new_file(fs, work, "new.bin", 7)?;
        }
        let of = SubvolInum { inum: 0, ..work };
        let name = format!("{nr:04}");
        make(fs, snapshots, &name, DIR, of, CreateFlags::SNAPSHOT)?;
    }
    let subvolumes = find(fs, SubvolInum::ROOT, SUBVOLUMES)?;
    for nr in 0..count {
        let name = format!("{nr:04}");
        make(fs, subvolumes, &name, DIR, none, CreateFlags::SUBVOL)?;
    }
    Ok(())
}

fn run(image: &OsStr, count: usize) -> std::result::Result<(), Box<dyn Error>> {
    if !std::fs::symlink_metadata(image)?.is_file() {
        return Err("not a regular file".into());
    }
    let path = CString::new(image.as_bytes())?;
    abfs_smoke_walk::init();
    let mut opts = OptsGiven::default();
    let fs = OpenFs::open([path.as_c_str()].into_iter(), &mut opts, None)?;
    let filled = fill(&fs, count);
    let closed = fs.exit();
    filled?;
    Ok(closed?)
}

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let count = args.get(1).and_then(|n| n.to_str()?.parse().ok());
    let (2, Some(count)) = (args.len(), count) else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    match run(&args[0], count) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("abfs-make-snapshots: {}: {e}", args[0].display());
            ExitCode::FAILURE
        }
    }
}
