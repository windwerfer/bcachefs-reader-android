// SPDX-License-Identifier: GPL-2.0-only
//! What the journal has that the open did not take: a block that is lost can hide the ones after it
//! (docs/gaps.md G38). Only a flush that is whole counts: it is what
//! was saved. A plain pull leaves entries after the newest flush that are torn or were never flushed.

use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, OnceLock};

use bcachefs_kernel::c::req_op_REQ_OP_READ;
use bcachefs_kernel::errcode::BchError;
use bcachefs_kernel::format::{Jset, Sb, SbFieldClean};
use bcachefs_kernel::fs::{Fs, FsFlag};
use bcachefs_kernel::journal::seq_blacklist_format::SbFieldJournalSeqBlacklist;
use bcachefs_kernel::os::bio::{Bio, BioBox, BioSubmit, Buffer, IoBuf, io_buf};
use bcachefs_kernel::os::block_source::{BlockSource, NamedSource, SourceError};
use bcachefs_kernel::sb::members::{DevIoRef, DevReadRefKind, sb_member};
use bcachefs_kernel::util::alloc::Flags;
use bcachefs_kernel::util::vstructs::{
    Head, Unvalidated, cast_plain, cast_plain_mut, plain_bytes_mut,
};

use crate::{SECTOR_BYTES, Volume, journal_ranges};

type Reading = DevIoRef<DevReadRefKind>;

/// With more buckets than that in a device's journal, and without `read_entire_journal`, an open does not say of each
/// what it begins with.
const SEARCHED_BUCKETS: usize = 32;
/// So many buckets in a row that do not begin with a newer entry end the look for one: what a stick lost
/// may lie between. Each is one read of a block.
const LOOK_ON: usize = 32;

impl Volume {
    /// Whether the journal has a flush that is newer than the end of what was replayed, or than the mark of a clean
    /// shutdown ([`Volume::used_since_the_mark`]); None if a part of the
    /// look could not be read. It takes the rest of the bucket with that end, and those of the @LOOK_ON
    /// buckets after it that begin with a newer entry. What each bucket begins with is known from the open, but not of all
    /// in a journal that was not read whole: there the first block is read.
    pub(crate) fn journal_goes_on(&self) -> Option<bool> {
        let fs = self.engine();
        if fs.flags.get(FsFlag::clean_recovery) {
            return self.used_since_the_mark();
        }
        let end = fs.journal_replay_seq_end.get();
        if end == 0 {
            return Some(false);
        }
        // Where the entry at the end is: a device, its bucket in the ring, and the byte after it there.
        let ends: Vec<(u8, usize, u64)> = fs.journal_keys_get().map_or_else(Vec::new, |journal| {
            let mut replays = journal.value().replays();
            let last = replays.find(|(replay, _)| replay.j.seq.get() == end);
            last.map_or_else(Vec::new, |(replay, _)| {
                let len = (size_of_val(&replay.j) as u64).next_multiple_of(fs.block_bytes());
                let after = |offset: u32| u64::from(offset) * SECTOR_BYTES + len;
                let ptrs = replay.ptrs.iter();
                ptrs.map(|p| (p.dev, p.bucket as usize, after(p.bucket_offset)))
                    .collect()
            })
        });
        for dev in fs.online_members() {
            let (buckets, seqs) =
                dev.with_journal_ring(|r| (r.buckets().to_vec(), r.seqs().to_vec()));
            let searched = seqs.len() > SEARCHED_BUCKETS && !fs.opts.read_entire_journal.get();
            let newer_from = |i: usize, from| newer_flush(fs, &dev, buckets[i], from, end);
            let here = ends.iter().find(|(number, ..)| *number == dev.dev_idx);
            if let Some((_, bucket, after)) = here
                && newer_from(*bucket, *after)?
            {
                return Some(true);
            }
            let first = |i: usize| match seqs[i] {
                0 if searched => first_seq(fs, &dev, buckets[i], 0),
                seq => Some(seq),
            };
            for i in after_the_end(&seqs, end, here.map(|(_, bucket, _)| *bucket)) {
                if first(i)? > end && newer_from(i, 0)? {
                    return Some(true);
                }
            }
        }
        Some(false)
    }

    /// Whether the journal of a disk marked as shut down cleanly has a flush of later: a stick lost the write
    /// that takes the mark away, and what was saved since is not shown. The first entry after the mark says nothing:
    /// a stick pulled out right at the start of a use has it too. The superblock has the place where each device's
    /// journal went on; one block is read there, and one of the bucket after it.
    fn used_since_the_mark(&self) -> Option<bool> {
        let fs = self.engine();
        let (mark, places) = {
            let sb = fs.sb_lock();
            let sb = sb.sb();
            let place = |dev| {
                let member = sb_member(sb, dev)?;
                let offset = u64::from(member.last_journal_bucket_offset.get()) * SECTOR_BYTES;
                Some((member.last_journal_bucket.get() as usize, offset))
            };
            let places: Vec<_> = (0..sb.nr_devices.into()).map(place).collect();
            let clean = sb.field::<SbFieldClean>();
            (clean.map(|clean| clean.journal_seq.get()), places)
        };
        let Some(mark) = mark else {
            return Some(false);
        };
        for dev in fs.online_members() {
            let buckets = dev.with_journal_ring(|r| r.buckets().to_vec());
            let place = places.get(usize::from(dev.dev_idx)).copied().flatten();
            let Some((last, offset)) = place.filter(|(last, _)| *last < buckets.len()) else {
                continue;
            };
            let next = (last + 1) % buckets.len();
            for (bucket, from) in [(buckets[last], offset), (buckets[next], 0)] {
                if first_seq(fs, &dev, bucket, from)? > mark
                    && newer_flush(fs, &dev, bucket, from, mark + 1)?
                {
                    return Some(true);
                }
            }
        }
        Some(false)
    }
}

/// The buckets to look at, in the order of the ring, in which they are written: those after @bucket, which has the
/// entry @end; or, on a device without it, after the one with the newest entry before it. @seqs has the newest
/// entry the engine found in each, 0 for none.
fn after_the_end(seqs: &[u64], end: u64, bucket: Option<usize>) -> impl Iterator<Item = usize> {
    let nr = seqs.len();
    let before = || (0..nr).filter(|i| (1..=end).contains(&seqs[*i]));
    let last = bucket.or_else(|| before().max_by_key(|i| seqs[*i]));
    let last = last.unwrap_or(nr.saturating_sub(1));
    (1..nr).take(LOOK_ON).map(move |n| (last + n) % nr)
}

/// The number of the entry at the byte @from of the journal bucket @bucket of @dev, 0 if there is none.
fn first_seq(fs: &Fs, dev: &Reading, bucket: u64, from: u64) -> Option<u64> {
    if from >= dev.bucket_bytes() {
        return Some(0);
    }
    let bio = read(dev, bucket, from, fs.block_bytes())?;
    let entry = cast_plain::<Head<Jset>>(bio.buf()).filter(|e| e.magic.get() == fs.jset_magic());
    Some(entry.map_or(0, |e| e.seq.get()))
}

/// Whether the journal bucket @bucket of @dev has a whole flush newer than @end, from its byte @from on.
fn newer_flush(fs: &Fs, dev: &Reading, bucket: u64, from: u64, end: u64) -> Option<bool> {
    let size = dev.bucket_bytes();
    if from >= size {
        return Some(false);
    }
    let bio = read(dev, bucket, from, size - from)?;
    let sound = |entry: &Jset<Unvalidated>| {
        entry.magic.get() == fs.jset_magic()
            && entry.csum_type().valid(fs)
            && entry.checksum(fs) == entry.csum
    };
    Some(has_newer_flush(
        bio.buf(),
        fs.block_bytes() as usize,
        end,
        sound,
    ))
}

/// Whether an entry that begins at a block of @bytes is a flush, newer than @end and @sound.
fn has_newer_flush(
    bytes: &[u8],
    block: usize,
    end: u64,
    sound: impl Fn(&Jset<Unvalidated>) -> bool,
) -> bool {
    let mut entries = (0..bytes.len())
        .step_by(block)
        .filter_map(|at| Jset::<Unvalidated>::from_bytes(&bytes[at..]).ok());
    entries.any(|entry| entry.seq.get() > end && !entry.no_flush() && sound(entry))
}

/// @len bytes of the journal bucket @bucket of @dev, from its byte @from on; None if they cannot be had.
fn read(dev: &Reading, bucket: u64, from: u64, len: u64) -> Option<BioBox<Bio<Buffer<IoBuf>>>> {
    let buf = io_buf(len as usize, Flags::empty()).ok()?;
    let vecs = Buffer::nr_vecs(&buf);
    let mut bio = BioBox::<Bio<Buffer<_>>>::new::<BchError, _>(vecs, req_op_REQ_OP_READ, |b| {
        b.init_from(|bio| Ok(Buffer::fill(bio, buf)))
    })
    .ok()?;
    let sector = dev.bucket_to_sector(bucket) + from / SECTOR_BYTES;
    bio.submit_wait(dev.bdev(), sector).ok()?;
    Some(bio)
}

/// The entries of the journal that an earlier recovery gave up, by the superblock's list. A disk
/// pulled out twice may not open at the first try; for a second one they can be left out: in what is read here they
/// say that they are no flushes. Nothing is written.
pub(crate) struct GivenUp {
    magic: u64,
    block: usize,
    seqs: Vec<Range<u64>>,
    /// Of each device, in bytes.
    journals: Vec<Vec<Range<u64>>>,
    met: AtomicBool,
    /// Whether they are made no flushes.
    leave_out: AtomicBool,
}

impl GivenUp {
    /// By the newest of @supers, one of each device in their order.
    pub(crate) fn of<'a>(supers: impl Iterator<Item = &'a Sb> + Clone, leave_out: bool) -> GivenUp {
        let newest = supers.clone().max_by_key(|sb| sb.seq.get());
        let list = newest.and_then(|sb| sb.field::<SbFieldJournalSeqBlacklist>());
        GivenUp {
            magic: newest.map_or(0, |sb| sb.jset_magic()),
            block: newest.map_or(0, |sb| usize::from(sb.block_size.get())) * SECTOR_BYTES as usize,
            seqs: list.map_or_else(Vec::new, |list| {
                let ranges = list.start.iter();
                ranges.map(|r| r.start.get()..r.end.get()).collect()
            }),
            journals: supers.map(journal_ranges).collect(),
            met: AtomicBool::new(false),
            leave_out: AtomicBool::new(leave_out),
        }
    }

    /// Whether one was read.
    pub(crate) fn met(&self) -> bool {
        self.met.load(Relaxed)
    }

    /// From now on they are read as they are.
    pub(crate) fn leave_in(&self) {
        self.leave_out.store(false, Relaxed);
    }

    /// Looks for them in @buf, read from the byte @offset of the device @number; made no flushes there if they are
    /// to be left out, their checksum left as it is.
    fn look(&self, number: usize, offset: u64, buf: &mut [u8]) {
        const HEAD: usize = size_of::<Head<Jset>>();
        let Some(first) = offset.checked_next_multiple_of(self.block as u64) else {
            return;
        };
        for at in (first..offset + buf.len() as u64).step_by(self.block.max(1)) {
            if self.seqs.is_empty() || !self.journals[number].iter().any(|r| r.contains(&at)) {
                continue;
            }
            let Some(bytes) = buf[(at - offset) as usize..].first_chunk_mut::<HEAD>() else {
                return;
            };
            let mut room = [0u64; HEAD.div_ceil(size_of::<u64>())];
            let copy = &mut plain_bytes_mut(&mut room[..])[..HEAD];
            copy.copy_from_slice(bytes);
            let Some(entry) = cast_plain_mut::<Head<Jset>>(copy) else {
                return;
            };
            let named = self.seqs.iter().any(|r| r.contains(&entry.seq.get()));
            if entry.magic.get() == self.magic && named && !entry.no_flush() {
                self.met.store(true, Relaxed);
                if self.leave_out.load(Relaxed) {
                    entry.set_no_flush(true);
                    bytes.copy_from_slice(copy);
                }
            }
        }
    }
}

struct Watched {
    source: Arc<dyn BlockSource>,
    number: usize,
    given_up: Arc<OnceLock<GivenUp>>,
}

/// @devs, in whose journals @given_up looks once it is set ([`GivenUp::look`]).
pub(crate) fn watched(devs: &[NamedSource], given_up: &Arc<OnceLock<GivenUp>>) -> Vec<NamedSource> {
    let watched = devs.iter().enumerate().map(|(number, dev)| NamedSource {
        name: dev.name.clone(),
        source: Arc::new(Watched {
            source: Arc::clone(&dev.source),
            number,
            given_up: Arc::clone(given_up),
        }),
    });
    watched.collect()
}

impl BlockSource for Watched {
    fn size(&self) -> u64 {
        self.source.size()
    }

    fn logical_block_size(&self) -> u32 {
        self.source.logical_block_size()
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), SourceError> {
        self.source.read_at(offset, buf)?;
        if let Some(given_up) = self.given_up.get() {
            given_up.look(self.number, offset, buf);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_whole_flush_after_the_end_was_saved_and_is_not_shown() {
        const BLOCK: usize = 512;
        const MAGIC: u64 = 7;
        // An entry without keys, alone in its block; a torn one has not the magic that stands for a right checksum.
        let block = |(seq, flush, whole): (u64, bool, bool)| {
            let mut bytes = vec![0; BLOCK];
            let mut room = [0u64; size_of::<Head<Jset>>().div_ceil(size_of::<u64>())];
            let head = &mut plain_bytes_mut(&mut room[..])[..size_of::<Head<Jset>>()];
            let entry = cast_plain_mut::<Head<Jset>>(head).unwrap();
            entry.magic = (if whole { MAGIC } else { 0 }).into();
            entry.seq = seq.into();
            entry.set_no_flush(!flush);
            bytes[..head.len()].copy_from_slice(head);
            bytes
        };
        let end = 5;
        for (what, entries, is) in [
            ("nothing", vec![], false),
            (
                "replayed whole",
                vec![(4, true, true), (5, true, true)],
                false,
            ),
            (
                "the last never complete",
                vec![(5, true, true), (6, true, false)],
                false,
            ),
            (
                "the last never flushed",
                vec![(5, true, true), (6, false, true)],
                false,
            ),
            (
                "some missing before the end",
                vec![(2, true, true), (5, true, true)],
                false,
            ),
            ("a newer one", vec![(5, true, true), (6, true, true)], true),
            (
                "a newer one after a torn one",
                vec![(6, true, false), (7, true, true)],
                true,
            ),
        ] {
            let bytes: Vec<u8> = entries.into_iter().flat_map(block).collect();
            let sound = |entry: &Jset<Unvalidated>| entry.magic.get() == MAGIC;
            assert_eq!(has_newer_flush(&bytes, BLOCK, end, sound), is, "{what}");
        }
        let hole = [vec![0; BLOCK], block((7, true, true))].concat();
        assert!(has_newer_flush(&hole, BLOCK, end, |e| e.magic.get() == MAGIC));
    }

    #[test]
    fn the_buckets_after_the_end_are_looked_at_in_the_order_of_the_ring() {
        let of = |seqs: &[u64], end, bucket| after_the_end(seqs, end, bucket).collect::<Vec<_>>();
        // 64 buckets, written once round and on to bucket 20; bucket 21 is the oldest.
        let seq = |i: u64| if i <= 20 { 1000 + 10 * i } else { 360 + 10 * i };
        let mut seqs: Vec<u64> = (0..64).map(seq).collect();
        let ring: Vec<usize> = (21..21 + LOOK_ON).collect();
        assert_eq!(of(&seqs, 1205, Some(20)), ring);
        assert_eq!(of(&seqs, 1205, None), ring);
        // A bucket with a number that is too high, and a device whose newest entries are after the end.
        seqs[40] = 1 << 40;
        assert_eq!(of(&seqs, 1205, None), ring);
        assert_eq!(of(&seqs, 1195, None)[..2], [20, 21]);
        // Round the end of the ring, and a journal with nothing in it before the end.
        assert_eq!(of(&seqs, 1205, Some(62))[..3], [63, 0, 1]);
        assert_eq!(of(&[0; 8], 5, None), [0, 1, 2, 3, 4, 5, 6]);
        assert!(of(&[], 5, None).is_empty());
    }
}
