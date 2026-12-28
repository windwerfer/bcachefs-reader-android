// SPDX-License-Identifier: GPL-2.0-only
//! `Window`: a part of another source, such as a partition of a disk, as a source of its own
//! (docs/agents/plan-partitions.md, section 1).

use std::sync::Arc;

use bcachefs_kernel::os::block_source::{BlockSource, SourceError, check_geometry, check_range};

/// The bytes of a disk from one place on, so many of them; nothing outside is read.
pub struct Window {
    disk: Arc<dyn BlockSource>,
    start: u64,
    bytes: u64,
}

impl Window {
    /// The @bytes bytes of @disk from @start on: not none, all of them on the disk, and whole
    /// logical blocks of it.
    pub fn new(disk: Arc<dyn BlockSource>, start: u64, bytes: u64) -> Result<Window, SourceError> {
        let block_size = disk.logical_block_size();
        check_geometry(bytes, block_size)?;
        let block = u64::from(block_size);
        let is_on_disk = start
            .checked_add(bytes)
            .is_some_and(|end| end <= disk.size());
        if !is_on_disk || !start.is_multiple_of(block) || !bytes.is_multiple_of(block) {
            return Err(SourceError::Geometry {
                size: bytes,
                block_size,
            });
        }
        Ok(Window { disk, start, bytes })
    }
}

impl BlockSource for Window {
    fn size(&self) -> u64 {
        self.bytes
    }

    fn logical_block_size(&self) -> u32 {
        self.disk.logical_block_size()
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), SourceError> {
        check_range(self.bytes, offset, buf.len())?;
        // cannot overflow: the window's end, checked in new(), fits in a u64
        self.disk.read_at(self.start + offset, buf)
    }
}

#[cfg(test)]
mod tests;
