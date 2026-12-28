// SPDX-License-Identifier: GPL-2.0-only
//! Our block sources (docs/contracts/block-source.md): what the engine reads through instead of
//! opening a path itself. The trait, its errors and the bio layer are the engine's
//! (`bcachefs_kernel::os::block_source`, patches 0006 to 0008); the sources are ours: `FileSource`,
//! a regular file, and `usb`'s `UsbDisk`, LUN 0 of a USB mass-storage device over Bulk-Only
//! Transport (plan-goal5 section 2). `Window` is a part of another source, and `table` finds the
//! partitions of a disk (plan-partitions section 1).

mod file;
pub mod table;
#[cfg(test)]
mod testing;
pub mod usb;
mod window;

pub use file::{FileSource, OpenError};
pub use window::Window;
