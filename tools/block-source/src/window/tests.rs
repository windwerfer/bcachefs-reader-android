// SPDX-License-Identifier: GPL-2.0-only

use super::*;
use crate::testing::Disk;

const BLOCK: u64 = 512;
const START: u64 = 4 * BLOCK;
const BYTES: u64 = 8 * BLOCK;

fn pattern(len: usize) -> Vec<u8> {
    (0..len).map(|i| (i % 251) as u8).collect()
}

/// A disk of 16 blocks and the window over 8 of them from the fourth on.
fn window() -> (Arc<Disk>, Window) {
    let disk = Arc::new(Disk::new(pattern(16 * BLOCK as usize), BLOCK as u32));
    let window = Window::new(disk.clone(), START, BYTES).expect("a window");
    (disk, window)
}

#[test]
fn reads_its_part_and_nothing_else() {
    let (disk, window) = window();
    assert_eq!(window.size(), BYTES);
    assert_eq!(window.logical_block_size(), disk.logical_block_size());
    for (offset, len) in [(0, 1), (BYTES - 1, 1), (0, BYTES), (3, 1001), (BYTES, 0)] {
        let mut buf = vec![0; len as usize];
        window.read_at(offset, &mut buf).expect("inside");
        let at = (START + offset) as usize;
        assert_eq!(buf, disk.bytes[at..at + len as usize], "{len} at {offset}");
        assert_eq!(
            disk.take_reads(),
            std::slice::from_ref(&(START + offset..START + offset + len))
        );
    }
}

#[test]
fn a_read_past_its_end_does_not_reach_the_disk() {
    let (disk, window) = window();
    for (offset, len) in [
        (BYTES, 1),
        (BYTES - 1, 2),
        (0, BYTES + 1),
        (BYTES + 1, 0),
        (u64::MAX - START, 1),
        (u64::MAX - START + 1, 1),
        (u64::MAX, 1),
        (u64::MAX, 0),
    ] {
        let mut buf = vec![0; len as usize];
        let size = BYTES;
        assert_eq!(
            window.read_at(offset, &mut buf),
            Err(SourceError::OutOfRange { offset, len, size })
        );
    }
    assert_eq!(disk.take_reads(), []);
}

#[test]
fn no_read_of_any_place_or_length_leaves_it() {
    let (disk, window) = window();
    for offset in 0..BYTES + 3 {
        for len in [0, 1, 511, 512, 513, 4095, 4096, 4097] {
            let is_inside = offset + len <= BYTES;
            let read = window.read_at(offset, &mut vec![0; len as usize]);
            assert_eq!(read.is_ok(), is_inside, "{len} at {offset}");
        }
    }
    let reads = disk.take_reads();
    assert!(!reads.is_empty());
    for read in reads {
        assert!(
            read.start >= START && read.end <= START + BYTES,
            "{read:?} is outside"
        );
    }
}

#[test]
fn what_is_no_part_of_the_disk_is_refused() {
    let disk = Arc::new(Disk::new(vec![0; 16 * BLOCK as usize], BLOCK as u32));
    let last_block = u64::MAX - (BLOCK - 1);
    for (start, bytes) in [
        (START, 0),
        (15 * BLOCK, 2 * BLOCK),
        (16 * BLOCK, BLOCK),
        (0, 17 * BLOCK),
        (last_block, BLOCK),
        (BLOCK, last_block),
        (last_block, last_block),
        (u64::MAX, u64::MAX),
        (START + 1, BLOCK),
        (START, BLOCK + 1),
    ] {
        let refused = Window::new(disk.clone(), start, bytes).err();
        let expected = SourceError::Geometry {
            size: bytes,
            block_size: BLOCK as u32,
        };
        assert_eq!(refused, Some(expected), "{bytes} at {start}");
    }
    Window::new(disk.clone(), 0, 16 * BLOCK).expect("all of the disk");
    Window::new(disk.clone(), 15 * BLOCK, BLOCK).expect("its last block");
    assert_eq!(disk.take_reads(), []);

    let large = Arc::new(Disk::new(vec![0; 1 << 16], 4096));
    assert!(Window::new(large.clone(), 512, 4096).is_err());
    assert!(Window::new(large.clone(), 4096, 512).is_err());
    let window = Window::new(large, 4096, 4096).expect("whole blocks of 4096");
    assert_eq!(window.logical_block_size(), 4096);
}

#[test]
fn the_end_of_the_largest_disk() {
    let mut disk = Disk::new(Vec::new(), BLOCK as u32);
    disk.size = u64::MAX;
    let disk = Arc::new(disk);
    // The last whole block that ends before the largest number.
    let start = u64::MAX - (2 * BLOCK - 1);
    let window = Window::new(disk.clone(), start, BLOCK).expect("on the disk");
    window.read_at(BLOCK - 1, &mut [0]).expect("its last byte");
    assert!(window.read_at(BLOCK, &mut [0]).is_err());
    assert!(window.read_at(u64::MAX - start, &mut [0]).is_err());
    let last = start + BLOCK - 1;
    assert_eq!(disk.take_reads(), std::slice::from_ref(&(last..last + 1)));
}

#[test]
fn the_disks_errors_pass_as_they_are() {
    for e in [SourceError::Gone, SourceError::Timeout] {
        let mut disk = Disk::new(vec![0; 16 * BLOCK as usize], BLOCK as u32);
        disk.bad = vec![(0..u64::MAX, e.clone())];
        let window = Window::new(Arc::new(disk), START, BYTES).expect("a window");
        assert_eq!(window.read_at(0, &mut [0; 8]), Err(e));
    }
}
