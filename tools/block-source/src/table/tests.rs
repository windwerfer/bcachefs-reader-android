// SPDX-License-Identifier: GPL-2.0-only
//! Tables made here field by field. The disks are of 1 MiB; nothing but the table is on them.

use super::*;
use crate::Window;
use crate::testing::Disk;
use std::sync::Arc;

const DISK_BYTES: usize = 1 << 20;
const LINUX: [u8; 16] = [7; 16];

fn put(bytes: &mut [u8], at: usize, field: &[u8]) {
    bytes[at..at + field.len()].copy_from_slice(field);
}

/// An MBR's entry number @number: of type @kind, from the block @first on, @blocks long.
fn put_mbr_entry(bytes: &mut [u8], number: usize, kind: u8, first: u32, blocks: u32) {
    let at = 446 + 16 * (number - 1);
    bytes[at + 4] = kind;
    put(bytes, at + 8, &first.to_le_bytes());
    put(bytes, at + 12, &blocks.to_le_bytes());
    put(bytes, 510, &[0x55, 0xaa]);
}

/// A disk with an MBR: the type, the first block and the number of blocks of each entry.
fn mbr(block: u32, entries: &[(u8, u32, u32)]) -> Disk {
    let mut bytes = vec![0; DISK_BYTES];
    for (number, (kind, first, blocks)) in iter::zip(1.., entries) {
        put_mbr_entry(&mut bytes, number, *kind, *first, *blocks);
    }
    Disk::new(bytes, block)
}

/// Where the two copies of a GPT have their headers and their entries, in sectors.
struct Places {
    sector: usize,
    entries: usize,
}

impl Places {
    fn entry_sectors(&self) -> usize {
        (self.entries * 128).div_ceil(self.sector)
    }

    fn last(&self) -> usize {
        DISK_BYTES / self.sector - 1
    }

    /// The sectors of the header and of the first entry, of the copies @last or not.
    fn of(&self, last: bool) -> (usize, usize) {
        match last {
            false => (1, 2),
            true => (self.last(), self.last() - self.entry_sectors()),
        }
    }

    fn header_at(&self, last: bool) -> usize {
        self.of(last).0 * self.sector
    }

    fn entries_at(&self, last: bool) -> usize {
        self.of(last).1 * self.sector
    }

    /// Makes both checksums of a copy those of what is there.
    fn sign(&self, bytes: &mut [u8], last: bool) {
        let (header, table) = (self.header_at(last), self.entries_at(last));
        let entries = crc32(&bytes[table..table + self.entries * 128]);
        put(bytes, header + 88, &entries.to_le_bytes());
        self.sign_header(bytes, last);
    }

    fn sign_header(&self, bytes: &mut [u8], last: bool) {
        let header = self.header_at(last);
        put(bytes, header + 16, &[0; 4]);
        let checksum = crc32(&bytes[header..header + 92]);
        put(bytes, header + 16, &checksum.to_le_bytes());
    }
}

/// A disk with a GPT of @places, both copies: the type, the first and the last sector of each entry.
fn gpt_of(places: &Places, entries: &[([u8; 16], u64, u64)]) -> Disk {
    let mut bytes = vec![0; DISK_BYTES];
    put_mbr_entry(&mut bytes, 1, PROTECTIVE, 1, u32::MAX);
    for last in [false, true] {
        let (header, table) = places.of(last);
        let (other, _) = places.of(!last);
        let at = places.header_at(last);
        put(&mut bytes, at, b"EFI PART");
        put(&mut bytes, at + 8, &0x0001_0000u32.to_le_bytes()); // revision 1.0
        put(&mut bytes, at + 12, &92u32.to_le_bytes());
        put(&mut bytes, at + 24, &(header as u64).to_le_bytes());
        put(&mut bytes, at + 32, &(other as u64).to_le_bytes());
        put(&mut bytes, at + 56, &[5; 16]);
        put(&mut bytes, at + 72, &(table as u64).to_le_bytes());
        put(&mut bytes, at + 80, &(places.entries as u32).to_le_bytes());
        put(&mut bytes, at + 84, &128u32.to_le_bytes());
        for (i, (kind, first, end)) in entries.iter().enumerate() {
            let at = places.entries_at(last) + i * 128;
            put(&mut bytes, at, kind);
            put(&mut bytes, at + 32, &first.to_le_bytes());
            put(&mut bytes, at + 40, &end.to_le_bytes());
        }
        places.sign(&mut bytes, last);
    }
    Disk::new(bytes, places.sector as u32)
}

fn places(sector: usize) -> Places {
    let entries = 128;
    Places { sector, entries }
}

/// Two partitions, the sectors 40 to 49 and 50 to 59.
const TWO: [([u8; 16], u64, u64); 2] = [(LINUX, 40, 49), ([9; 16], 50, 59)];

fn two(sector: usize) -> Disk {
    gpt_of(&places(sector), &TWO)
}

fn table(disk: &Disk) -> Table {
    let table = Table::read(disk).expect("no read fails");
    table.expect("a table")
}

/// The number, the start and the length of each partition, and what is wrong with it.
fn seen(table: &Table) -> Vec<(u32, u64, u64, &[Wrong])> {
    let seen = |part: &Partition| (part.entry.number, part.entry.start, part.entry.bytes);
    let all = table.partitions.iter();
    all.map(|part| {
        let (number, start, bytes) = seen(part);
        (number, start, bytes, &part.wrong[..])
    })
    .collect()
}

fn seen_two(sector: u64) -> Vec<(u32, u64, u64, &'static [Wrong])> {
    vec![
        (1, 40 * sector, 10 * sector, &[]),
        (2, 50 * sector, 10 * sector, &[]),
    ]
}

#[test]
fn crc32_of_known_values() {
    assert_eq!(crc32(b""), 0);
    // The check value of CRC-32 in the catalogues; CRC-32C has E3069283.
    assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
    let fox = b"The quick brown fox jumps over the lazy dog";
    assert_eq!(crc32(fox), 0x414f_a339);
    assert_eq!(crc32(&[0; 32]), 0x190a_55ad);
}

#[test]
fn a_gpt_with_right_checksums_is_trusted() {
    for sector in [512, 4096] {
        // An adapter may show other blocks than the table was made with.
        for block in [512, 4096] {
            let mut disk = two(sector);
            disk.block = block;
            let table = table(&disk);
            assert_eq!(table.scheme, Scheme::Gpt);
            if sector >= block as usize {
                assert_eq!(seen(&table), seen_two(sector as u64));
            } else {
                let wrong = table.partitions.iter().map(|part| &part.wrong[..]);
                let wrong: Vec<_> = wrong.collect();
                assert_eq!(wrong, [[Wrong::NotWholeBlocks]; 2]);
            }
            assert_eq!(table.partitions[0].entry.kind, Kind::Gpt(LINUX));
            assert_eq!(table.left_out, 0);
            let end = (2 * sector + 128 * 128) as u64;
            let reads = disk.take_reads();
            assert!(reads.iter().all(|read| read.end <= end), "{reads:?}");
        }
    }
}

#[test]
fn an_old_header_of_the_other_size_does_not_win() {
    let mut disk = two(4096);
    let old = gpt_of(
        &Places {
            sector: 512,
            entries: 8,
        },
        &[(LINUX, 90, 99)],
    );
    // Between the MBR and the header at 4096: the old header and its entries.
    disk.bytes[512..2048].copy_from_slice(&old.bytes[512..2048]);
    assert_eq!(seen(&table(&disk)), seen_two(4096));
}

#[test]
fn of_a_hybrid_mbr_only_the_sign_of_a_gpt_counts() {
    let mut disk = two(512);
    put_mbr_entry(&mut disk.bytes, 2, 0x83, 100, 10);
    let table = table(&disk);
    assert_eq!(table.scheme, Scheme::Gpt);
    assert_eq!(seen(&table), seen_two(512));
}

#[test]
fn the_sign_of_a_gpt_is_an_entry_that_starts_on_the_disk() {
    let blocks = (DISK_BYTES / 512) as u32;
    for number in 1..=4 {
        let mut disk = two(512);
        disk.bytes[446..510].fill(0);
        put_mbr_entry(&mut disk.bytes, number % 4 + 1, 0x83, 100, 10);
        for (first, scheme) in [
            (0, Scheme::Gpt),
            (1, Scheme::Gpt),
            (blocks - 1, Scheme::Gpt),
            (blocks, Scheme::Mbr),
            (u32::MAX, Scheme::Mbr),
        ] {
            put_mbr_entry(&mut disk.bytes, number, PROTECTIVE, first, 1);
            assert_eq!(table(&disk).scheme, scheme, "{first} in {number}");
        }
    }
}

#[test]
fn a_gpt_without_its_sign_in_the_mbr_is_a_leftover() {
    let mut disk = two(512);
    disk.bytes[..512].fill(0);
    assert_eq!(Table::read(&disk), Ok(None));
    put_mbr_entry(&mut disk.bytes, 1, 0x83, 100, 10);
    let table = table(&disk);
    assert_eq!(table.scheme, Scheme::Mbr);
    assert_eq!(seen(&table), [(1, 100 * 512, 10 * 512, &[][..])]);
}

/// What becomes of the table if a field of the first header is changed.
enum Then {
    /// The header is not right: the last copy alone counts.
    MaybeOld(Damage),
    /// It is, and the last copy is of the same table.
    LastCopy(Damage),
    /// It is, and is of another table than the last copy.
    Damaged(Damage),
    Unsupported(Damage),
}

/// A change of a header's field: where it is, what it becomes, and what follows.
fn header_changes(sector: usize) -> Vec<(usize, Vec<u8>, Then)> {
    let le32 = |n: u32| n.to_le_bytes().to_vec();
    let le64 = |n: u64| n.to_le_bytes().to_vec();
    let size = |n: u32| (12, le32(n), Then::MaybeOld(Damage::HeaderSize(n)));
    vec![
        (0, b"EFI PARS".to_vec(), Then::MaybeOld(Damage::NoHeader)),
        size(0),
        size(91),
        size(sector as u32 + 1),
        size(u32::MAX),
        (24, le64(7), Then::MaybeOld(Damage::HeaderPlace(7))),
        (72, le64(u64::MAX), Then::LastCopy(Damage::EntriesPlace)),
        (
            72,
            le64(u64::MAX / 512),
            Then::LastCopy(Damage::EntriesPlace),
        ),
        (
            72,
            le64(DISK_BYTES as u64),
            Then::LastCopy(Damage::EntriesPlace),
        ),
        (72, le64(9), Then::LastCopy(Damage::EntriesChecksum)),
        (80, le32(127), Then::Damaged(Damage::EntriesChecksum)),
        (88, le32(1), Then::Damaged(Damage::EntriesChecksum)),
        (
            80,
            le32(129),
            Then::Unsupported(Damage::TooManyEntries(129)),
        ),
        (
            80,
            le32(u32::MAX),
            Then::Unsupported(Damage::TooManyEntries(u32::MAX)),
        ),
        (84, le32(256), Then::Unsupported(Damage::EntrySize(256))),
        (84, le32(0), Then::Unsupported(Damage::EntrySize(0))),
    ]
}

#[test]
fn which_copy_counts() {
    for sector in [512, 4096] {
        let places = places(sector);
        let change = |disk: &mut Disk, last: bool, at: usize, field: &[u8]| {
            put(&mut disk.bytes, places.header_at(last) + at, field);
            // The number itself is what is wrong, not the checksum.
            places.sign_header(&mut disk.bytes, last);
        };
        for (at, field, then) in header_changes(sector) {
            let mut disk = two(sector);
            change(&mut disk, true, at, &field);
            let is = table(&disk);
            assert_eq!(is.scheme, Scheme::Gpt, "the last copy is not needed");

            let mut disk = two(sector);
            change(&mut disk, false, at, &field);
            let is = table(&disk);
            let (scheme, age) = match &then {
                Then::MaybeOld(first) => (Scheme::GptMaybeOld(first.clone()), Age::MaybeOld),
                Then::LastCopy(first) => (Scheme::GptLastCopy(first.clone()), Age::Present),
                Then::Damaged(first) => {
                    let (first, last) = (first.clone(), Damage::AnotherTable);
                    (Scheme::GptDamaged { first, last }, Age::Present)
                }
                Then::Unsupported(first) => (Scheme::GptUnsupported(first.clone()), Age::Present),
            };
            assert_eq!(is.scheme, scheme);
            assert_eq!(is.partitions(), (age, &is.partitions[..]));
            let counts = matches!(then, Then::MaybeOld(_) | Then::LastCopy(_));
            let expected = if counts {
                seen_two(sector as u64)
            } else {
                Vec::new()
            };
            assert_eq!(seen(&is), expected);

            change(&mut disk, true, at, &field);
            let is = table(&disk);
            let scheme = match then {
                Then::MaybeOld(damage) | Then::LastCopy(damage) | Then::Damaged(damage) => {
                    let (first, last) = (damage.clone(), damage);
                    Scheme::GptDamaged { first, last }
                }
                Then::Unsupported(damage) => Scheme::GptUnsupported(damage),
            };
            assert_eq!(is.scheme, scheme);
            assert_eq!(seen(&is), []);
        }
    }
}

#[test]
fn a_last_copy_of_another_table_does_not_stand_in_for_a_right_header() {
    let places = places(512);
    let entries = places.entries_at(false);
    // Another disk GUID, or other entries, each right in itself.
    for at in [places.header_at(true) + 56, places.entries_at(true) + 32] {
        let mut disk = two(512);
        disk.bytes[at] ^= 1;
        places.sign(&mut disk.bytes, true);
        disk.bytes[entries] ^= 1;
        let is = table(&disk);
        let (first, last) = (Damage::EntriesChecksum, Damage::AnotherTable);
        assert_eq!(is.scheme, Scheme::GptDamaged { first, last });
        assert_eq!(seen(&is), []);
        // Without the first header nobody can tell.
        disk.bytes[places.header_at(false)] = 0;
        assert_eq!(table(&disk).partitions().0, Age::MaybeOld);
    }
}

#[test]
fn a_byte_that_a_checksum_covers() {
    let places = places(512);
    let (header, entries) = (places.header_at(false), places.entries_at(false));
    let of_header = Scheme::GptMaybeOld(Damage::HeaderChecksum);
    let of_entries = Scheme::GptLastCopy(Damage::EntriesChecksum);
    for (at, scheme) in [
        (header + 40, &of_header),
        (header + 16, &of_header),
        (entries, &of_entries),
        (entries + 32, &of_entries),
        (entries + 128 * 128 - 1, &of_entries),
    ] {
        let mut disk = two(512);
        disk.bytes[at] ^= 1;
        assert_eq!(table(&disk).scheme, *scheme, "{at}");
    }
}

#[test]
fn a_header_larger_than_usual_has_its_checksum_over_all_of_it() {
    for sector in [512, 4096] {
        for size in [93, 200, sector] {
            let mut disk = two(sector);
            put(&mut disk.bytes, sector + 12, &(size as u32).to_le_bytes());
            disk.bytes[sector + size - 1] = 1;
            put(&mut disk.bytes, sector + 16, &[0; 4]);
            let checksum = crc32(&disk.bytes[sector..sector + size]);
            put(&mut disk.bytes, sector + 16, &checksum.to_le_bytes());
            assert_eq!(table(&disk).scheme, Scheme::Gpt, "{size} of {sector}");
            disk.bytes[sector + size - 1] = 2;
            let is = Scheme::GptMaybeOld(Damage::HeaderChecksum);
            assert_eq!(table(&disk).scheme, is, "{size} of {sector}");
        }
    }
}

#[test]
fn the_other_size_counts_only_without_any_header_at_the_disks_own() {
    let old = Places {
        sector: 512,
        entries: 8,
    };
    let old_disk = gpt_of(&old, &[(LINUX, 80, 87)]);
    // The first copy: the old one has the header at 512, the disk's own at 4096 is damaged.
    let mut disk = two(4096);
    disk.bytes[512..2048].copy_from_slice(&old_disk.bytes[512..2048]);
    disk.bytes[4096 + 40] ^= 1;
    let is = table(&disk);
    assert_eq!(is.scheme, Scheme::GptMaybeOld(Damage::HeaderChecksum));
    assert_eq!(seen(&is), seen_two(4096));
    disk.bytes[4096] = 0;
    assert_eq!(table(&disk).scheme, Scheme::Gpt, "the old one");
    assert_eq!(seen(&table(&disk)), [(1, 80 * 512, 8 * 512, &[][..])]);

    // The last copy: both are there, then the disk's own is damaged, then it is gone.
    let mut disk = two(4096);
    disk.bytes[4096] = 0;
    let from = old.entries_at(true);
    disk.bytes[from..].copy_from_slice(&old_disk.bytes[from..]);
    assert_eq!(seen(&table(&disk)), seen_two(4096));
    let own = places(4096).header_at(true);
    disk.bytes[own + 40] ^= 1;
    let (first, last) = (Damage::NoHeader, Damage::HeaderChecksum);
    assert_eq!(table(&disk).scheme, Scheme::GptDamaged { first, last });
    disk.bytes[own] = 0;
    assert_eq!(seen(&table(&disk)), [(1, 80 * 512, 8 * 512, &[][..])]);
}

#[test]
fn a_copy_that_cannot_be_read() {
    let e = SourceError::Timeout;
    for sector in [512, 4096] {
        let places = places(sector);
        for part in [Places::header_at, Places::entries_at] {
            let is_header = part(&places, false) == places.header_at(false);
            let bad = |last, e: &SourceError| {
                let at = part(&places, last) as u64;
                (at..at + 1, e.clone())
            };
            let mut disk = two(sector);
            disk.bad = vec![bad(true, &e)];
            assert_eq!(table(&disk).scheme, Scheme::Gpt);
            disk.bad = vec![bad(false, &e)];
            let is = table(&disk);
            let unread = Damage::Unread(e.clone());
            let scheme = if is_header {
                Scheme::GptMaybeOld(unread)
            } else {
                Scheme::GptLastCopy(unread)
            };
            assert_eq!(is.scheme, scheme);
            assert_eq!(seen(&is), seen_two(sector as u64));
            // Neither: the first one's error, but a disk that is gone before all.
            let (gone, refused) = (SourceError::Gone, SourceError::Refused);
            for (first, last, is) in [
                (&e, &refused, &e),
                (&refused, &e, &refused),
                (&e, &gone, &gone),
                (&gone, &e, &gone),
            ] {
                disk.bad = vec![bad(false, first), bad(true, last)];
                assert_eq!(Table::read(&disk), Err(is.clone()));
            }
            // That is a failed read, whatever is wrong with the other copy.
            for e in [&e, &gone] {
                for last in [false, true] {
                    let mut disk = two(sector);
                    disk.bytes[places.header_at(!last)] = 0;
                    disk.bad = vec![bad(last, e)];
                    assert_eq!(Table::read(&disk), Err(e.clone()));
                }
            }
            disk.bad = vec![bad(false, &gone)];
            assert_eq!(Table::read(&disk), Err(gone), "the last copy is right");
        }
    }
    // No header at the disk's own size, and where the other size has it nothing can be read.
    let mut disk = two(512);
    for last in [false, true] {
        disk.bytes[places(512).header_at(last)] = 0;
    }
    assert!(matches!(table(&disk).scheme, Scheme::GptDamaged { .. }));
    disk.bad = vec![(5000..5001, e.clone())];
    assert_eq!(Table::read(&disk), Err(e));
    let mut disk = two(512);
    disk.bad = vec![(0..1, SourceError::Gone)];
    assert_eq!(Table::read(&disk), Err(SourceError::Gone), "the MBR");
}

#[test]
fn an_mbr_counts_in_the_disks_blocks() {
    for block in [512, 4096] {
        let disk = mbr(block, &[(0x07, 100, 10), (0, 0, 0), (0x83, 110, 5)]);
        let table = table(&disk);
        assert_eq!(table.scheme, Scheme::Mbr);
        let block = u64::from(block);
        assert_eq!(
            seen(&table),
            [
                (1, 100 * block, 10 * block, &[][..]),
                (3, 110 * block, 5 * block, &[])
            ]
        );
        assert_eq!(table.partitions[1].entry.kind, Kind::Mbr(0x83));
        assert_eq!(
            disk.take_reads(),
            std::slice::from_ref(&(0..512)),
            "nothing but the first sector"
        );
    }
}

#[test]
fn what_is_no_mbr() {
    let made = || mbr(512, &[(0x83, 100, 10)]);
    for (at, byte) in [(510, 0), (511, 0), (446, 1), (446 + 48, 0x7f), (450, 0)] {
        let mut disk = made();
        disk.bytes[at] = byte;
        assert_eq!(Table::read(&disk), Ok(None), "{at}");
    }
    let mut disk = made();
    disk.bytes[446] = 0x80;
    assert!(Table::read(&disk).expect("read").is_some(), "one to boot");
    assert_eq!(mbr_entries(&made().bytes[..511]), []);
    let mut short = Disk::new(vec![0; 511], 512);
    assert_eq!(Table::read(&short), Ok(None));
    // A GPT's sign on disks with no room for one.
    for blocks in 1..4 {
        short = Disk::new(two(512).bytes[..blocks * 512].to_vec(), 512);
        put_mbr_entry(&mut short.bytes, 1, PROTECTIVE, 0, 1);
        let is = table(&short);
        assert!(
            matches!(is.scheme, Scheme::GptDamaged { .. }),
            "{blocks} {is:?}"
        );
    }
}

#[test]
fn a_partition_that_is_not_all_on_the_disk() {
    const PAST: &[Wrong] = &[Wrong::PastTheDisk];
    let blocks = (DISK_BYTES / 512) as u32;
    for (first, count, wrong) in [
        (blocks - 1, 1, &[][..]),
        (blocks - 1, 2, PAST),
        (blocks, 1, PAST),
        (u32::MAX, u32::MAX, PAST),
    ] {
        let is = table(&mbr(512, &[(0x83, 1, 9), (0x83, first, count)]));
        let (start, bytes) = (u64::from(first) * 512, u64::from(count) * 512);
        assert_eq!(seen(&is)[1], (2, start, bytes, wrong));
        assert_eq!(is.partitions[0].wrong, []);
    }
    let end = u64::from(blocks);
    for (first, last, wrong) in [
        (100, end - 1, &[][..]),
        (100, end, PAST),
        (end, end, PAST),
        (100, u64::MAX, PAST),
        (u64::MAX, u64::MAX, PAST),
        // Bytes that would be few again if they wrapped.
        (100, (1 << 55) + 100, PAST),
        ((1 << 55) + 100, (1 << 55) + 109, PAST),
    ] {
        let is = table(&gpt_of(&places(512), &[(LINUX, first, last)]));
        assert_eq!(is.scheme, Scheme::Gpt);
        assert_eq!(is.partitions[0].wrong, wrong, "{first} to {last}");
    }
}

#[test]
fn a_disk_that_lacks_the_last_byte_of_a_partition() {
    let mut disk = two(512);
    for (size, wrong) in [(60 * 512, &[][..]), (60 * 512 - 1, &[Wrong::PastTheDisk])] {
        disk.size = size;
        assert_eq!(table(&disk).partitions[1].wrong, wrong, "{size}");
    }
}

#[test]
fn the_end_of_the_largest_disk_is_not_passed_by_a_number_that_is_too_large() {
    let mut disk = gpt_of(&places(512), &[(LINUX, 100, u64::MAX)]);
    disk.size = u64::MAX;
    assert_eq!(table(&disk).partitions[0].wrong, [Wrong::PastTheDisk]);
}

#[test]
fn a_partition_that_is_not_whole_blocks_of_the_disk() {
    const PART: &[Wrong] = &[Wrong::NotWholeBlocks];
    for (first, last, wrong) in [
        (80, 87, &[][..]),
        (80, 88, PART),
        (81, 88, PART),
        (81, 87, PART),
    ] {
        let mut disk = gpt_of(&places(512), &[(LINUX, first, last)]);
        assert_eq!(table(&disk).partitions[0].wrong, []);
        disk.block = 4096;
        assert_eq!(table(&disk).partitions[0].wrong, wrong, "{first} to {last}");
    }
}

#[test]
fn partitions_that_overlap_are_all_told() {
    const OVERLAPS: &[Wrong] = &[Wrong::Overlaps];
    let wrong = |table: &Table| -> Vec<Vec<Wrong>> {
        let all = table.partitions.iter();
        all.map(|part| part.wrong.clone()).collect()
    };
    for (second, is_wrong) in [
        ((110, 119), false),
        ((90, 99), false),
        ((109, 119), true),
        ((90, 100), true),
        ((103, 104), true),
        ((90, 200), true),
        ((100, 109), true),
    ] {
        let entries = [
            (LINUX, 100, 109),
            (LINUX, second.0, second.1),
            (LINUX, 300, 309),
        ];
        let is = table(&gpt_of(&places(512), &entries));
        let expected = if is_wrong { OVERLAPS } else { &[] };
        assert_eq!(wrong(&is), [expected, expected, &[]], "{second:?}");
        let blocks = |(_, first, last): ([u8; 16], u64, u64)| {
            (0x83, first as u32, (last - first + 1) as u32)
        };
        let is = table(&mbr(512, &entries.map(blocks)));
        assert_eq!(wrong(&is), [expected, expected, &[]], "{second:?}");
    }
    // With one that ends past the disk, too, and with one that is not looked into.
    let is = table(&mbr(512, &[(0x83, 100, 10), (0x83, 105, u32::MAX)]));
    let both = [Wrong::PastTheDisk, Wrong::Overlaps];
    assert_eq!(wrong(&is), [OVERLAPS, &both]);
    let mut many: Vec<_> = (0..17).map(|i| (LINUX, 100 + i, 100 + i)).collect();
    many[16] = (LINUX, 100, 100);
    let is = table(&gpt_of(&places(512), &many));
    assert_eq!(is.partitions[0].wrong, OVERLAPS);
    assert_eq!(is.partitions[1].wrong, []);
}

#[test]
fn entries_that_are_no_partitions_are_skipped() {
    let entries = [
        (LINUX, 0, 1000),
        (LINUX, 100, 99),
        (LINUX, 100, 7),
        ([0; 16], 100, 200),
        (LINUX, 100, 100),
    ];
    let is = table(&gpt_of(&places(512), &entries));
    assert_eq!(seen(&is), [(5, 100 * 512, 512, &[][..])]);
    // As `isohybrid` makes it: an entry for the whole image, and one in it.
    let is = table(&mbr(512, &[(0x17, 0, 1000), (0xef, 100, 10), (7, 100, 0)]));
    assert_eq!(seen(&is), [(2, 100 * 512, 10 * 512, &[][..])]);
}

#[test]
fn an_extended_partition_is_told_and_not_followed() {
    for kind in EXTENDED {
        let disk = mbr(512, &[(0x83, 100, 10), (kind, 200, 100)]);
        let is = table(&disk);
        assert_eq!(is.partitions[0].wrong, []);
        assert_eq!(is.partitions[1].wrong, [Wrong::Extended]);
        assert_eq!(disk.take_reads().len(), 1);
    }
}

#[test]
fn only_so_many_are_looked_into() {
    for (used, left_out) in [(16, 0), (17, 1), (128, 112)] {
        let entries: Vec<_> = (0..used).map(|i| (LINUX, 100 + i, 100 + i)).collect();
        let is = table(&gpt_of(&places(512), &entries));
        assert_eq!((is.partitions.len(), is.left_out), (16, left_out));
    }
}

#[test]
fn unchecked_entries_are_found_in_a_damaged_gpt() {
    for sector in [512, 4096] {
        let places = places(sector);
        let mut disk = two(sector);
        let whole = gpt_entries_unchecked(&disk, &disk.bytes[..8192]).expect("read");
        assert_eq!(whole.len(), 2);
        put(&mut disk.bytes, places.header_at(false) + 16, &[1; 4]);
        put(&mut disk.bytes, places.header_at(false) + 88, &[1; 4]);
        put(
            &mut disk.bytes,
            places.header_at(false) + 80,
            &999u32.to_le_bytes(),
        );
        let is = gpt_entries_unchecked(&disk, &disk.bytes[..8192]);
        assert_eq!(is.expect("read"), whole);
        let at = places.entries_at(false) as u64;
        disk.bad = vec![(at..at + 1, SourceError::Gone)];
        let is = gpt_entries_unchecked(&disk, &disk.bytes[..8192]);
        assert_eq!(is, Err(SourceError::Gone));
    }
    assert_eq!(gpt_entries_unchecked(&two(512), b""), Ok(Vec::new()));
}

/// Pseudo-random numbers from a fixed seed (xorshift64).
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

/// The first sector, and of each copy of a GPT a header of each size and the entries of one.
const READS_MAX: usize = 1 + 2 * (2 + 1);

/// What holds for every disk, whatever is on it.
fn check_any(disk: Disk, what: &str) -> Option<Table> {
    let table = Table::read(&disk).expect("no read fails");
    let reads = disk.take_reads();
    assert!(reads.len() <= READS_MAX, "{what}: {reads:?}");
    let is_short = |read: &std::ops::Range<u64>| read.end - read.start <= 128 * 128;
    assert!(reads.iter().all(is_short), "{what}: {reads:?}");
    let table = table?;
    assert!(table.partitions.len() <= LOOKED_INTO_MAX, "{what}");
    let disk: Arc<dyn BlockSource> = Arc::new(disk);
    let sound = table.partitions.iter().filter(|part| part.wrong.is_empty());
    let sound: Vec<Entry> = sound.map(|part| part.entry).collect();
    for (i, entry) in sound.iter().enumerate() {
        let end = entry.start.checked_add(entry.bytes).expect("an end");
        assert!(entry.start > 0 && entry.bytes > 0, "{what}: {entry:?}");
        assert!(end <= disk.size(), "{what}: {entry:?}");
        for other in &sound[..i] {
            let apart = end <= other.start || other.start + other.bytes <= entry.start;
            assert!(apart, "{what}: {entry:?} {other:?}");
        }
        let window = Window::new(disk.clone(), entry.start, entry.bytes);
        assert!(window.is_ok(), "{what}: {entry:?}");
    }
    Some(table)
}

#[test]
fn no_changed_bytes_lead_out_of_the_disk() {
    const ROUNDS: usize = 6000;
    // Fewer entries than usual: the checksum of 128 takes the most time of all.
    let places = [512, 4096].map(|sector| Places { sector, entries: 8 });
    let entries = [
        (LINUX, 40, 49),
        (LINUX, 50, 59),
        (LINUX, 60, 99),
        (LINUX, 120, 130),
    ];
    let good = [
        gpt_of(&places[0], &entries).bytes,
        gpt_of(&places[1], &entries).bytes,
        mbr(
            512,
            &[(7, 40, 10), (0x83, 50, 10), (5, 60, 40), (0xc, 120, 9)],
        )
        .bytes,
    ];
    let mut random = Random(0x9e37_79b9_7f4a_7c15);
    let (mut firsts, mut lasts, mut damaged, mut mbrs, mut wrong) = (0, 0, 0, 0, 0);
    let (mut old, mut unsupported) = (0, 0);
    for round in 0..ROUNDS {
        let made = round % good.len();
        let mut bytes = good[made].clone();
        let gpt = places.get(made);
        for _ in 0..1 + random.below(6) {
            // Mostly in the fields of one kind: the MBR's entries, a header or the entries of a copy.
            let last = random.below(2) == 1;
            let (from, len) = match (random.below(8), gpt) {
                (0, _) | (_, None) => (446, 66),
                (1..4, Some(gpt)) => (gpt.header_at(last), 92),
                (_, Some(gpt)) => (gpt.entries_at(last), 4 * 128),
            };
            let at = from + random.below(len);
            bytes[at] = match random.below(4) {
                0 => 0xff,
                1 => 0,
                2 => bytes[at] ^ 1 << random.below(8),
                _ => random.next() as u8,
            };
        }
        // Half of them with the right checksums, as somebody who means harm makes them.
        if let (Some(gpt), 0) = (gpt, random.below(2)) {
            gpt.sign(&mut bytes, false);
            gpt.sign(&mut bytes, true);
        }
        let mut disk = Disk::new(bytes, [512, 4096][random.below(2)]);
        if random.below(4) == 0 {
            disk.size = random.next() >> random.below(64);
        }
        let Some(table) = check_any(disk, &format!("round {round}")) else {
            continue;
        };
        match table.scheme {
            Scheme::Mbr => mbrs += 1,
            Scheme::Gpt => firsts += 1,
            Scheme::GptLastCopy(_) => lasts += 1,
            Scheme::GptMaybeOld(_) => old += 1,
            Scheme::GptUnsupported(_) => unsupported += 1,
            Scheme::GptDamaged { .. } => damaged += 1,
        }
        wrong += usize::from(table.partitions.iter().any(|part| !part.wrong.is_empty()));
    }
    // The changes reach every way through the reader.
    for (what, count, least) in [
        ("MBR", mbrs, ROUNDS / 50),
        ("GPT", firsts, ROUNDS / 50),
        ("last copy", lasts, ROUNDS / 50),
        ("maybe an old one", old, ROUNDS / 50),
        ("not supported", unsupported, ROUNDS / 200),
        ("damaged", damaged, ROUNDS / 50),
        ("a wrong partition", wrong, ROUNDS / 50),
    ] {
        assert!(count > least, "{what}: only {count} of {ROUNDS}");
    }
}
