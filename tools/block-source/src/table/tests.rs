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
            assert_eq!(seen(&table), seen_two(sector as u64));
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
fn a_gpt_without_its_sign_in_the_mbr_is_a_leftover() {
    let mut disk = two(512);
    disk.bytes[..512].fill(0);
    assert_eq!(Table::read(&disk), Ok(None));
    put_mbr_entry(&mut disk.bytes, 1, 0x83, 100, 10);
    let table = table(&disk);
    assert_eq!(table.scheme, Scheme::Mbr);
    assert_eq!(seen(&table), [(1, 100 * 512, 10 * 512, &[][..])]);
}

/// A change of a header's field, where it is and what it becomes, and what is said of it.
fn header_damages() -> Vec<(usize, Vec<u8>, Damage)> {
    let le32 = |n: u32| n.to_le_bytes().to_vec();
    let le64 = |n: u64| n.to_le_bytes().to_vec();
    vec![
        (0, b"EFI PARS".to_vec(), Damage::NoHeader),
        (12, le32(91), Damage::HeaderSize(91)),
        (12, le32(4097), Damage::HeaderSize(4097)),
        (12, le32(u32::MAX), Damage::HeaderSize(u32::MAX)),
        (24, le64(7), Damage::HeaderPlace(7)),
        (72, le64(u64::MAX), Damage::EntriesPlace),
        (72, le64(u64::MAX / 512), Damage::EntriesPlace),
        (72, le64(DISK_BYTES as u64), Damage::EntriesPlace),
        (80, le32(129), Damage::TooManyEntries(129)),
        (80, le32(u32::MAX), Damage::TooManyEntries(u32::MAX)),
        (80, le32(127), Damage::EntriesChecksum),
        (84, le32(256), Damage::EntrySize(256)),
        (84, le32(0), Damage::EntrySize(0)),
    ]
}

#[test]
fn the_last_copy_counts_if_the_first_is_wrong_and_none_if_both_are() {
    for sector in [512, 4096] {
        let places = places(sector);
        let spoil = |disk: &mut Disk, last: bool, at: usize, field: &[u8]| {
            put(&mut disk.bytes, places.header_at(last) + at, field);
            // The number itself is what is wrong, not the checksum.
            places.sign_header(&mut disk.bytes, last);
        };
        for (at, field, damage) in header_damages() {
            let mut disk = two(sector);
            spoil(&mut disk, true, at, &field);
            let is = table(&disk);
            assert_eq!(is.scheme, Scheme::Gpt, "the last copy is not needed");

            let mut disk = two(sector);
            spoil(&mut disk, false, at, &field);
            let is = table(&disk);
            assert_eq!(is.scheme, Scheme::GptLastCopy(damage.clone()));
            assert_eq!(seen(&is), seen_two(sector as u64));

            spoil(&mut disk, true, at, &field);
            let is = table(&disk);
            let (first, last) = (damage.clone(), damage);
            assert_eq!(is.scheme, Scheme::GptDamaged { first, last });
            assert_eq!(seen(&is), []);
        }
    }
}

#[test]
fn a_byte_that_a_checksum_covers() {
    let places = places(512);
    for (at, damage) in [
        (places.header_at(false) + 40, Damage::HeaderChecksum),
        (places.header_at(false) + 16, Damage::HeaderChecksum),
        (places.entries_at(false), Damage::EntriesChecksum),
        (places.entries_at(false) + 32, Damage::EntriesChecksum),
        (
            places.entries_at(false) + 128 * 128 - 1,
            Damage::EntriesChecksum,
        ),
    ] {
        let mut disk = two(512);
        disk.bytes[at] ^= 1;
        assert_eq!(table(&disk).scheme, Scheme::GptLastCopy(damage), "{at}");
    }
}

#[test]
fn a_copy_that_cannot_be_read() {
    let e = SourceError::Timeout;
    for sector in [512, 4096] {
        let places = places(sector);
        for part in [Places::header_at, Places::entries_at] {
            let bad = |last| {
                let at = part(&places, last) as u64;
                (at..at + 1, e.clone())
            };
            let mut disk = two(sector);
            disk.bad = vec![bad(true)];
            assert_eq!(table(&disk).scheme, Scheme::Gpt);
            disk.bad = vec![bad(false)];
            let is = table(&disk);
            assert_eq!(is.scheme, Scheme::GptLastCopy(Damage::Unread(e.clone())));
            assert_eq!(seen(&is), seen_two(sector as u64));
            // Neither: that is a failed read, whatever is wrong with the other copy.
            disk.bad = vec![bad(false), bad(true)];
            assert_eq!(Table::read(&disk), Err(e.clone()));
            for last in [false, true] {
                let mut disk = two(sector);
                disk.bytes[places.header_at(!last)] = 0;
                disk.bad = vec![bad(last)];
                assert_eq!(Table::read(&disk), Err(e.clone()));
            }
        }
    }
    // A wrong header, and where one of the other size would be nothing can be read.
    let mut disk = two(512);
    for last in [false, true] {
        disk.bytes[places(512).header_at(last) + 40] ^= 1;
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

/// The first sector, and of each copy of a GPT the header and the entries: two reads for each sector size.
const READS_MAX: usize = 1 + 2 * 2 * 2;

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
        let block = u64::from(disk.logical_block_size());
        let is_whole = entry.start.is_multiple_of(block) && entry.bytes.is_multiple_of(block);
        let window = Window::new(disk.clone(), entry.start, entry.bytes);
        assert_eq!(window.is_ok(), is_whole, "{what}: {entry:?}");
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
            Scheme::GptDamaged { .. } => damaged += 1,
        }
        wrong += usize::from(table.partitions.iter().any(|part| !part.wrong.is_empty()));
    }
    // The changes reach every way through the reader.
    for (what, count) in [
        ("MBR", mbrs),
        ("GPT", firsts),
        ("last copy", lasts),
        ("damaged", damaged),
        ("a wrong partition", wrong),
    ] {
        assert!(count > ROUNDS / 50, "{what}: only {count} of {ROUNDS}");
    }
}
