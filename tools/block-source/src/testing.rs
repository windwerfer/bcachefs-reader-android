// SPDX-License-Identifier: GPL-2.0-only
//! A disk in memory for the tests, which notes what is read of it.

use std::ops::Range;
use std::sync::Mutex;

use bcachefs_kernel::os::block_source::{BlockSource, SourceError, check_range};

/// A disk of @size bytes: @bytes, and zeroes after them.
pub(crate) struct Disk {
    pub(crate) bytes: Vec<u8>,
    pub(crate) size: u64,
    pub(crate) block: u32,
    /// A read that touches one of these fails so.
    pub(crate) bad: Vec<(Range<u64>, SourceError)>,
    reads: Mutex<Vec<Range<u64>>>,
}

impl Disk {
    pub(crate) fn new(bytes: Vec<u8>, block: u32) -> Disk {
        Disk {
            size: bytes.len() as u64,
            bytes,
            block,
            bad: Vec::new(),
            reads: Mutex::default(),
        }
    }

    /// The reads since the last call.
    pub(crate) fn take_reads(&self) -> Vec<Range<u64>> {
        std::mem::take(&mut *self.reads.lock().expect("the reads"))
    }
}

impl BlockSource for Disk {
    fn size(&self) -> u64 {
        self.size
    }

    fn logical_block_size(&self) -> u32 {
        self.block
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), SourceError> {
        check_range(self.size, offset, buf.len())?;
        let read = offset..offset + buf.len() as u64;
        self.reads.lock().expect("the reads").push(read.clone());
        let is_hit = |bad: &Range<u64>| bad.start < read.end && read.start < bad.end;
        if let Some((_, e)) = self.bad.iter().find(|(bad, _)| is_hit(bad)) {
            return Err(e.clone());
        }
        buf.fill(0);
        let there = usize::try_from(offset)
            .ok()
            .and_then(|at| self.bytes.get(at..))
            .unwrap_or_default();
        let n = there.len().min(buf.len());
        buf[..n].copy_from_slice(&there[..n]);
        Ok(())
    }
}
