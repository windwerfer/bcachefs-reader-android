// SPDX-License-Identifier: GPL-2.0-only
//! What the journal has that the open did not take: a block that is lost can hide the ones after it
//! (docs/gaps.md G38). Only a flush that is whole counts: it is what
//! was saved. A plain pull leaves entries after the newest flush that are torn or were never flushed.

use bcachefs_kernel::c::req_op_REQ_OP_READ;
use bcachefs_kernel::errcode::BchError;
use bcachefs_kernel::format::Jset;
use bcachefs_kernel::fs::{Fs, FsFlag};
use bcachefs_kernel::os::bio::{Bio, BioBox, BioSubmit, Buffer, IoBuf, io_buf};
use bcachefs_kernel::sb::members::{DevIoRef, DevReadRefKind};
use bcachefs_kernel::util::alloc::Flags;
use bcachefs_kernel::util::vstructs::{Head, Unvalidated, cast_plain};

use crate::{SECTOR_BYTES, Volume};

type Reading = DevIoRef<DevReadRefKind>;

/// With more buckets than that in a device's journal, and without `read_entire_journal`, an open does not say of each
/// what it begins with.
const SEARCHED_BUCKETS: usize = 32;
/// So many buckets in a row that do not begin with a newer entry end the look for one: what a stick lost
/// may lie between. Each is one read of a block.
const LOOK_ON: usize = 32;

impl Volume {
    /// Whether the journal has a flush that is newer than the end of what was replayed; None if a part of the
    /// look could not be read. It takes the rest of the bucket with that end, and those of the @LOOK_ON
    /// buckets after it that begin with a newer entry. What each bucket begins with is known from the open, but not of all
    /// in a journal that was not read whole: there the first block is read.
    pub(crate) fn journal_goes_on(&self) -> Option<bool> {
        let fs = self.engine();
        let end = fs.journal_replay_seq_end.get();
        if end == 0 || fs.flags.get(FsFlag::clean_recovery) {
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
                0 if searched => first_seq(fs, &dev, buckets[i]),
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

/// The number of the entry that the journal bucket @bucket of @dev begins with, 0 if there is none.
fn first_seq(fs: &Fs, dev: &Reading, bucket: u64) -> Option<u64> {
    let bio = read(dev, bucket, 0, fs.block_bytes())?;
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
    let bytes = bio.buf();
    let newer = |at: usize| {
        let Ok(entry) = Jset::<Unvalidated>::from_bytes(&bytes[at..]) else {
            return false;
        };
        let seq = entry.seq.get();
        entry.magic.get() == fs.jset_magic()
            && seq > end
            && !entry.no_flush()
            && entry.csum_type().valid(fs)
            && entry.checksum(fs) == entry.csum
    };
    let mut blocks = (0..bytes.len()).step_by(fs.block_bytes() as usize);
    Some(blocks.any(newer))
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

#[cfg(test)]
mod tests {
    use super::*;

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
