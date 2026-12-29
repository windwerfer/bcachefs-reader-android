// SPDX-License-Identifier: GPL-2.0-only
//! Disks of 1 MiB made here, with a table and only the marks of what is in the partitions.

use std::ops::Range;
use std::sync::Mutex;

use bcachefs_kernel::os::block_source::{IoCause, check_range};
use bcachefs_kernel::sb::io::BCHFS_MAGIC;

use super::*;
use crate::foreign::Found;
use crate::foreign::tests::{EXT, F2FS, HFS_PLUS, disk as start_of, put as put_marks};
use crate::foreign::tests::{apfs, btrfs, exfat, fat, luks, ntfs, xfs};
use crate::registry::Holds;
use crate::stick::{Known, Reader, Stick};

const DISK_BYTES: usize = 1 << 20;
/// How far apart the partitions of [`with_gpt`] and [`with_mbr`] begin, and how long each is.
const APART: usize = 128 << 10;
const LINUX: [u8; 16] = [7; 16];
/// Where the superblock's mark is, on a disk or in a partition.
const SUPERBLOCK: usize = 4096 + 24;
const MIXED: &str = "It has bcachefs in a partition that this app does not open.";

/// A disk in memory, of blocks of @block bytes; a read that touches one of @bad fails so.
struct Memory {
    bytes: Vec<u8>,
    block: u32,
    bad: Vec<(Range<u64>, SourceError)>,
    reads: Mutex<Vec<Range<u64>>>,
}

impl Memory {
    fn new(bytes: Vec<u8>, block: u32) -> Memory {
        Memory {
            bytes,
            block,
            bad: Vec::new(),
            reads: Mutex::default(),
        }
    }

    fn with(mut self, at: usize, bytes: &[u8]) -> Memory {
        put(&mut self.bytes, at, bytes);
        self
    }

    fn failing(mut self, at: usize, e: SourceError) -> Memory {
        let at = at as u64;
        self.bad.push((at..at + 1, e));
        self
    }
}

impl BlockSource for Memory {
    fn size(&self) -> u64 {
        self.bytes.len() as u64
    }

    fn logical_block_size(&self) -> u32 {
        self.block
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), SourceError> {
        check_range(self.size(), offset, buf.len())?;
        let read = offset..offset + buf.len() as u64;
        self.reads.lock().expect("the reads").push(read.clone());
        let is_hit = |bad: &Range<u64>| bad.start < read.end && read.start < bad.end;
        if let Some((_, e)) = self.bad.iter().find(|(bad, _)| is_hit(bad)) {
            return Err(e.clone());
        }
        buf.copy_from_slice(&self.bytes[read.start as usize..read.end as usize]);
        Ok(())
    }
}

fn put(bytes: &mut [u8], at: usize, field: &[u8]) {
    bytes[at..at + field.len()].copy_from_slice(field);
}

/// The start of a partition with @start, at @at.
fn put_start(bytes: &mut [u8], at: usize, start: &Start) {
    put(bytes, at, start.bytes());
    put(bytes, at + (64 << 10), start.btrfs());
}

fn put_mbr_entry(bytes: &mut [u8], number: usize, kind: u8, first: usize, blocks: usize) {
    let at = 446 + 16 * (number - 1);
    bytes[at + 4] = kind;
    put(bytes, at + 8, &(first as u32).to_le_bytes());
    put(bytes, at + 12, &(blocks as u32).to_le_bytes());
    put(bytes, 510, &[0x55, 0xaa]);
}

/// A disk with an MBR and the partitions @parts, each with its type.
fn with_mbr(block: usize, parts: &[(u8, Start)]) -> Memory {
    let mut bytes = vec![0; DISK_BYTES];
    for (number, (kind, start)) in std::iter::zip(1.., parts) {
        put_mbr_entry(
            &mut bytes,
            number,
            *kind,
            number * APART / block,
            APART / block,
        );
        put_start(&mut bytes, number * APART, start);
    }
    Memory::new(bytes, block as u32)
}

/// Where a copy of a GPT, the @last or the first, has its header and its entries, in sectors of @sector bytes.
fn gpt_places(sector: usize, last: bool) -> (usize, usize) {
    let end = DISK_BYTES / sector - 1;
    if last {
        (end, end - 128 * 128 / sector)
    } else {
        (1, 2)
    }
}

/// Makes both copies' checksums those of what is there.
fn sign(bytes: &mut [u8], sector: usize) {
    for last in [false, true] {
        let (header, entries) = gpt_places(sector, last);
        let (header, entries) = (header * sector, entries * sector);
        let checksum = table::crc32(&bytes[entries..entries + 128 * 128]);
        put(bytes, header + 88, &checksum.to_le_bytes());
        put(bytes, header + 16, &[0; 4]);
        let checksum = table::crc32(&bytes[header..header + 92]);
        put(bytes, header + 16, &checksum.to_le_bytes());
    }
}

/// A disk with a GPT, both copies right, and the partitions @parts, each with its type.
fn with_gpt(sector: usize, parts: &[([u8; 16], Start)]) -> Memory {
    let mut bytes = vec![0; DISK_BYTES];
    put_mbr_entry(&mut bytes, 1, table::PROTECTIVE, 1, DISK_BYTES / sector - 1);
    for last in [false, true] {
        let (header, entries) = gpt_places(sector, last);
        let at = header * sector;
        put(&mut bytes, at, b"EFI PART");
        put(&mut bytes, at + 12, &92u32.to_le_bytes());
        put(&mut bytes, at + 24, &(header as u64).to_le_bytes());
        put(&mut bytes, at + 56, &[5; 16]);
        put(&mut bytes, at + 72, &(entries as u64).to_le_bytes());
        put(&mut bytes, at + 80, &128u32.to_le_bytes());
        put(&mut bytes, at + 84, &128u32.to_le_bytes());
        for (i, (kind, _)) in parts.iter().enumerate() {
            let at = entries * sector + i * 128;
            let first = ((i + 1) * APART / sector) as u64;
            let end = first + (APART / sector) as u64 - 1;
            put(&mut bytes, at, kind);
            put(&mut bytes, at + 16, &[0xab; 16]);
            put(&mut bytes, at + 32, &first.to_le_bytes());
            put(&mut bytes, at + 40, &end.to_le_bytes());
            put(&mut bytes, at + 56, b"N\0a\0m\0e\0");
        }
    }
    for (i, (_, start)) in parts.iter().enumerate() {
        put_start(&mut bytes, (i + 1) * APART, start);
    }
    sign(&mut bytes, sector);
    Memory::new(bytes, sector as u32)
}

fn bcachefs() -> Start {
    start_of(&[(3584, &BCHFS_MAGIC), (SUPERBLOCK, &BCHFS_MAGIC)])
}

fn medium() -> SourceError {
    SourceError::Io(IoCause::Os(5))
}

struct Chosen {
    dev: NamedSource,
    place: Place,
    /// The further ones.
    others: Vec<(NamedSource, Place)>,
}

/// What is chosen of @disk; @is_free as [`Looked::choose`] has it.
fn choose_if(disk: &Arc<Memory>, is_free: bool) -> Result<Chosen, Refused> {
    let source: Arc<dyn BlockSource> = Arc::clone(disk) as _;
    let name = c"usb:1".into();
    let looked = Looked::at(&**disk, "usb:1")?;
    let chosen = looked.choose(NamedSource { name, source }, "usb:1", is_free)?;
    let (dev, place, others) = match chosen {
        super::Chosen::Whole(dev, place, _) => (dev, place, Vec::new()),
        super::Chosen::Partitions(mut all) => {
            let (dev, place) = all.remove(0);
            (dev, place, all)
        }
    };
    Ok(Chosen { dev, place, others })
}

fn choose(disk: Memory) -> Result<Chosen, Refused> {
    choose_if(&Arc::new(disk), true)
}

/// The number of the partition that is chosen, and what is said beside it.
fn chosen(disk: Memory) -> (Option<u32>, Vec<Remark>) {
    let is = choose(disk).unwrap_or_else(|e| panic!("{e:?}"));
    (is.place.partition, is.place.remarks)
}

fn found_in(refused: Refused) -> Found {
    match refused.holds {
        Holds::Other(found) => *found,
        holds => panic!("{holds:?}: {}", refused.error),
    }
}

/// What a disk is told as from which no partition is opened, though one has bcachefs.
fn refused(disk: Memory) -> String {
    let Err(refused) = choose(disk) else {
        panic!("opened");
    };
    let text = refused.error.msg.clone();
    let found = found_in(refused);
    assert!(found.has_bcachefs(), "{found:?}");
    let is = found.text();
    let why = is.strip_prefix(MIXED).expect("bcachefs first").trim();
    assert!(
        !why.is_empty() && text.contains(MIXED) && text.contains(why),
        "{text}"
    );
    why.to_string()
}

/// What a disk without bcachefs is told as.
fn named(disk: &Memory) -> Found {
    let looked = Looked::at(disk, "usb:1").unwrap_or_else(|e| panic!("{e:?}"));
    let (start, layout) = looked.table.expect("a table");
    let refused = foreign::what_is_there(disk, "usb:1", start, Some(layout));
    found_in(refused)
}

#[test]
fn a_disk_is_told_by_what_is_in_its_partitions() {
    for sector in [512, 4096] {
        // As macOS makes it: EFI's partition with FAT, which Android does not open, then the user's.
        let mac = named(&with_gpt(sector, &[(EFI_SYSTEM, fat()), (LINUX, apfs())]));
        assert!(!mac.is_androids(), "nobody would tell of it");
        assert_eq!(
            mac.text(),
            "It is formatted with APFS (Apple). bcachefs reader only opens bcachefs disks."
        );
        for (start, name) in [(exfat(), "exFAT"), (fat(), "FAT")] {
            let is = named(&with_gpt(sector, &[(BASIC_DATA, start)]));
            assert!(is.is_androids() && is.text().contains(name), "{is:?}");
        }
        // Android takes no partition of another type, whatever is in it.
        let others = named(&with_gpt(sector, &[(LINUX, exfat())]));
        assert!(!others.is_androids(), "{others:?}");
        assert!(others.text().starts_with("It is formatted with exFAT."));
        let both = named(&with_gpt(sector, &[(LINUX, fat()), (BASIC_DATA, fat())]));
        assert!(both.is_androids(), "{both:?}");
        assert!(both.text().starts_with("It is formatted with FAT."));
        for (kind, androids) in [
            (0x06, true),
            (0x07, true),
            (0x0b, true),
            (0x0c, true),
            (0x0e, true),
            (0x01, false),
            (0x83, false),
        ] {
            let stick = named(&with_mbr(sector, &[(kind, fat())]));
            assert_eq!(stick.is_androids(), androids, "{kind:#x} {stick:?}");
        }
        let ntfs = named(&with_mbr(sector, &[(7, ntfs())]));
        assert!(!ntfs.is_androids(), "{ntfs:?}");
        assert!(ntfs.text().starts_with("It is formatted with NTFS."));
        let efi = named(&with_mbr(sector, &[(EFI_MBR, fat())]));
        assert!(!efi.is_androids(), "{efi:?}");
        assert!(efi.text().starts_with(texts::NOTHING_KNOWN_IN_PARTITIONS));
    }
}

#[test]
fn a_partition_with_bcachefs_is_opened_whatever_its_type() {
    for sector in [512, 4096] {
        let gpt = |kind| with_gpt(sector, &[(LINUX, start_of(&EXT)), (kind, bcachefs())]);
        let mbr = |kind| with_mbr(sector, &[(0x83, start_of(&EXT)), (kind, bcachefs())]);
        // A bcachefs that was on the whole disk before; in sectors of 4096 the GPT's header is where its superblock was.
        let old = gpt(LINUX);
        let old = if sector == 512 {
            old.with(SUPERBLOCK, &BCHFS_MAGIC)
        } else {
            old
        };
        for disk in [
            old,
            gpt(LINUX),
            gpt(BASIC_DATA),
            gpt(EFI_SYSTEM),
            mbr(0x83),
            mbr(0x07),
            mbr(EFI_MBR),
            mbr(0x83).with(SUPERBLOCK, &BCHFS_MAGIC),
        ] {
            let is = choose(disk).unwrap_or_else(|e| panic!("{e:?}"));
            assert_eq!(is.place.text(), "usb:1, partition 2");
            assert_eq!(is.dev.name.to_str(), Ok("usb:1, partition 2"));
            assert_eq!((is.place.remarks, is.others.len()), (vec![], 0));
            // The partition alone is what the engine gets.
            let part = &is.dev.source;
            assert_eq!(part.size(), APART as u64);
            assert_eq!(part.logical_block_size(), sector as u32);
            let mut mark = [0; 16];
            part.read_at(SUPERBLOCK as u64, &mut mark).expect("a read");
            assert_eq!(mark, BCHFS_MAGIC);
            let past = part.read_at(APART as u64, &mut mark);
            assert!(
                matches!(past, Err(SourceError::OutOfRange { .. })),
                "{past:?}"
            );
        }
    }
}

#[test]
fn each_partition_with_bcachefs_is_a_source_of_its_own_up_to_a_limit() {
    let all = |last: &[[u8; 16]]| {
        let mut parts = vec![(LINUX, xfs()), (LINUX, bcachefs())];
        parts.extend(last.iter().map(|kind| (*kind, bcachefs())));
        choose(with_gpt(512, &parts)).unwrap_or_else(|e| panic!("{e:?}"))
    };
    for (last, opened, says) in [
        (&[BASIC_DATA][..], 2, None),
        (&[LINUX; 3], 4, None),
        (
            &[LINUX; 4],
            4,
            Some("Partition 6 has bcachefs too. This version opens only the first 4 on a stick."),
        ),
        (
            &[LINUX; 5],
            4,
            Some(
                "Partitions 6 and 7 have bcachefs too. This version opens only the first 4 on a stick.",
            ),
        ),
    ] {
        let is = all(last);
        let remarks = Vec::from_iter(says.map(Remark::new));
        let mut parts = vec![(is.dev, is.place)];
        parts.extend(is.others);
        assert_eq!(parts.len(), opened);
        for (number, (dev, place)) in std::iter::zip(2.., parts) {
            let name = format!("usb:1, partition {number}");
            assert_eq!((place.text(), &place.remarks), (name.clone(), &remarks));
            assert_eq!(dev.name.to_str(), Ok(name.as_str()));
            assert_eq!(dev.source.size(), APART as u64);
            let mut mark = [0; 16];
            let read = dev.source.read_at(SUPERBLOCK as u64, &mut mark);
            assert_eq!((read, mark), (Ok(()), BCHFS_MAGIC));
        }
    }
}

#[test]
fn a_partition_that_is_not_opened_keeps_no_other_from_it() {
    // One that is not all on the disk, one whose start cannot be read, and two that are right.
    let kinds = || [(0x83, bcachefs()), (0x83, bcachefs()), (0x83, bcachefs())];
    let mut disk = with_mbr(512, &kinds());
    put_mbr_entry(
        &mut disk.bytes,
        1,
        0x83,
        6 * APART / 512,
        2 * DISK_BYTES / 512,
    );
    let is = choose(disk).unwrap_or_else(|e| panic!("{e:?}"));
    let past = Remark::new("Partition 1 is not completely on this stick.");
    assert_eq!((is.place.partition, is.others.len()), (Some(2), 1));
    assert_eq!(is.others[0].1.remarks, [past]);
    let disk = with_mbr(512, &kinds()).failing(2 * APART, medium());
    let is = choose(disk).unwrap_or_else(|e| panic!("{e:?}"));
    let numbers = (is.place.partition, is.others[0].1.partition);
    assert_eq!(numbers, (Some(1), Some(3)));
    let unread = Remark::new("The start of partition 2 could not be read.");
    assert_eq!(is.place.remarks, [unread]);
}

#[test]
fn without_a_table_one_sector_is_read_and_the_whole_disk_is_opened() {
    let start = |start: &Start| {
        let mut bytes = vec![0; DISK_BYTES];
        put_start(&mut bytes, 0, start);
        Memory::new(bytes, 512)
    };
    let mut fake_entry = fat();
    // `mkfs.fat --mbr`: an entry from sector 0 on.
    put_marks(
        &mut fake_entry,
        &[(450, &[0x0c, 0, 0, 0, 0, 0, 0, 0, 0, 8])],
    );
    // A GPT's copy at the end of the disk that is left from before.
    let mut old = with_gpt(512, &[(LINUX, bcachefs())]);
    old.bytes[..8192].fill(0);
    let old = old.with(SUPERBLOCK, &BCHFS_MAGIC);
    for (disk, reads) in [
        (start(&bcachefs()), 1),
        (start(&start_of(&[])), 1),
        (start(&fake_entry), 1),
        (old, 1),
        (Memory::new(vec![0; 512], 512), 1),
    ] {
        let disk = Arc::new(disk);
        let is = choose_if(&disk, true).unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!((is.place.partition, is.place.remarks), (None, vec![]));
        assert_eq!(is.dev.source.size(), disk.size());
        let read = disk.reads.lock().expect("the reads").clone();
        assert_eq!(read.len(), reads, "{read:?}");
        assert_eq!(read[0], 0..512);
    }
}

#[test]
fn above_an_older_bcachefs_on_the_whole_disk_a_table_is_told() {
    for disk in [
        with_gpt(512, &[(LINUX, fat())]),
        with_mbr(4096, &[(0x83, start_of(&EXT))]),
        with_mbr(512, &[]).with(446, &[0; 64]),
    ] {
        let has_table = disk.bytes[446..510] != [0; 64];
        let disk = Arc::new(disk.with(SUPERBLOCK, &BCHFS_MAGIC));
        for is_free in [true, false] {
            let is = choose_if(&disk, is_free).unwrap_or_else(|e| panic!("{e:?}"));
            let remark = has_table.then(|| Remark::warning(texts::TABLE_IS_NEWER));
            assert_eq!(is.place.partition, None);
            assert_eq!(is.place.remarks, Vec::from_iter(remark));
        }
    }
}

#[test]
fn a_partition_of_which_something_is_wrong_is_not_opened_nor_the_whole_disk_instead() {
    let sector = 512;
    let last_of_first = |bytes: &mut Memory, last: u64| {
        for copy in [false, true] {
            let at = gpt_places(sector, copy).1 * sector + 40;
            put(&mut bytes.bytes, at, &last.to_le_bytes());
        }
        sign(&mut bytes.bytes, sector);
    };
    let one = || with_gpt(sector, &[(LINUX, bcachefs())]);
    let two = || with_gpt(sector, &[(LINUX, bcachefs()), (LINUX, fat())]);
    let mut past = one();
    last_of_first(&mut past, DISK_BYTES as u64);
    let mut overlaps = two();
    last_of_first(&mut overlaps, (2 * APART / sector) as u64);
    let mut not_whole = one();
    not_whole.block = 4096;
    last_of_first(&mut not_whole, (2 * APART / sector) as u64);
    for (disk, why) in [
        (past, "Partition 1 is not completely on this stick."),
        (overlaps, "Partitions 1 and 2 overlap with others."),
        (
            not_whole,
            "Partition 1 does not begin and end where a block of this stick does.",
        ),
    ] {
        // An older one on the whole disk is no way out.
        assert_eq!(refused(disk.with(SUPERBLOCK, &BCHFS_MAGIC)), why);
    }
    // Another one, of which nothing is wrong, is opened.
    let mut third = with_gpt(
        sector,
        &[(LINUX, bcachefs()), (LINUX, fat()), (LINUX, bcachefs())],
    );
    last_of_first(&mut third, (2 * APART / sector) as u64);
    let overlap = Remark::new("Partitions 1 and 2 overlap with others.");
    assert_eq!(chosen(third), (Some(3), vec![overlap]));
}

#[test]
fn an_extended_partition_is_told_and_not_looked_into() {
    let extended = Remark::new(texts::PARTITION_EXTENDED);
    for kind in EXTENDED {
        let disk = with_mbr(512, &[(kind, bcachefs()), (0x83, bcachefs())]);
        assert_eq!(chosen(disk), (Some(2), vec![extended.clone()]));
        let alone = with_mbr(512, &[(kind, bcachefs())]);
        let is = named(&alone).text();
        let said = [
            texts::NOTHING_KNOWN_IN_PARTITIONS,
            texts::PARTITION_EXTENDED,
            texts::ONLY_BCACHEFS,
        ];
        assert_eq!(is, said.join(" "));
    }
}

#[test]
fn from_a_damaged_table_nothing_is_opened() {
    for sector in [512, 4096] {
        // Both copies' entries, or both headers.
        for at in [24, sector + 40] {
            let broken = |start| {
                let mut disk = with_gpt(sector, &[(LINUX, start)]);
                for last in [false, true] {
                    let (header, entries) = gpt_places(sector, last);
                    let at = if at == 24 { header } else { entries } * sector + 60;
                    disk.bytes[at] ^= 1;
                }
                disk
            };
            assert_eq!(refused(broken(bcachefs())), texts::TABLE_DAMAGED);
            let said = named(&broken(apfs())).text();
            assert_eq!(
                said,
                "It is formatted with APFS (Apple). The partition table of this stick is damaged. \
                 bcachefs reader only opens bcachefs disks."
            );
            // Nothing in it is bcachefs, as far as it can be read: the whole disk, as before.
            let whole = broken(apfs()).with(SUPERBLOCK, &BCHFS_MAGIC);
            let remarks = vec![
                Remark::warning(texts::TABLE_IS_NEWER),
                Remark::new(texts::TABLE_DAMAGED),
            ];
            assert_eq!(chosen(whole), (None, remarks));
        }
    }
}

#[test]
fn a_table_that_is_not_supported_is_not_called_damaged() {
    let mut disk = with_gpt(512, &[(LINUX, bcachefs())]);
    put(&mut disk.bytes, 512 + 80, &256u32.to_le_bytes());
    sign(&mut disk.bytes, 512);
    assert_eq!(refused(disk), texts::TABLE_NOT_SUPPORTED);
}

#[test]
fn the_copy_at_the_end_is_used_and_said_if_it_may_be_old() {
    for sector in [512, 4096] {
        let disk = || with_gpt(sector, &[(LINUX, bcachefs())]);
        // The entries alone: the header says that the last copy is of the same table.
        let mut same = disk();
        same.bytes[2 * sector + 60] ^= 1;
        assert_eq!(chosen(same), (Some(1), vec![]));
        let mut old = disk();
        old.bytes[sector + 60] ^= 1;
        let warning = Remark::warning(texts::TABLE_MAYBE_OLD);
        assert_eq!(chosen(old), (Some(1), vec![warning]));
        // Which of the two is newer is not known.
        let mut both = disk().with(SUPERBLOCK, &BCHFS_MAGIC);
        both.bytes[sector + 60] ^= 1;
        let why = [texts::TABLE_MAYBE_OLD, texts::HELD_BY_THE_WHOLE_DISK];
        // Also with the mark of the layout, of which nothing else is said then.
        let both = both.with(3584, &BCHFS_MAGIC);
        let e = choose(Memory::new(both.bytes.clone(), both.block)).err();
        let text = e.expect("refused").error.msg;
        assert!(!text.contains("earlier bcachefs"), "{text}");
        assert_eq!(refused(both), why.join(" "));
        // Of the whole disk nothing of the last copy is used.
        let mut whole = with_gpt(sector, &[(LINUX, xfs())]);
        whole.bytes[sector + 60] ^= 1;
        let remarks = vec![
            Remark::warning(texts::TABLE_IS_NEWER),
            Remark::new(texts::TABLE_START_DAMAGED),
        ];
        assert_eq!(
            chosen(whole.with(SUPERBLOCK, &BCHFS_MAGIC)),
            (None, remarks)
        );
    }
}

#[test]
fn without_androids_word_a_partition_that_it_may_use_holds_back_the_stick() {
    let beside = |kind, start| {
        let disk = with_mbr(512, &[(0x83, bcachefs()), (kind, start)]);
        Arc::new(disk)
    };
    let ntfs_beside = found_in(choose_if(&beside(0x07, ntfs()), false).err().expect("held"));
    let perhaps = Stick {
        reader: Reader::Perhaps,
        ..Stick::looked_at("usb:1", Known::Found(ntfs_beside.clone()))
    };
    assert!(perhaps.text().ends_with(texts::IF_ANDROID_OPENS_IT));
    for (kind, start, holds_back) in [
        (0x07, exfat(), true),
        (0x07, ntfs(), true),
        (0x0c, fat(), true),
        (0x83, fat(), false),
        (EFI_MBR, fat(), false),
        (0x07, start_of(&EXT), false),
    ] {
        let disk = beside(kind, start);
        let free = choose_if(&disk, true).unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(
            free.place.partition,
            Some(1),
            "Android said that it is free"
        );
        match choose_if(&disk, false) {
            Ok(is) => assert!(!holds_back && is.place.partition == Some(1), "{kind:#x}"),
            Err(refused) => {
                let found = found_in(refused);
                assert!(holds_back && found.is_held_for_android(), "{kind:#x}");
                assert_eq!(found.is_androids(), found != ntfs_beside, "{kind:#x}");
                assert_eq!(found.text(), format!("{MIXED} {}", texts::HELD_FOR_ANDROID));
                let stick = Stick {
                    reader: Reader::Android,
                    ..Stick::looked_at("usb:1", Known::Found(found.clone()))
                };
                let more = texts::OTHERS_IN_THE_FILES_APP;
                assert_eq!(stick.text(), format!("{} {more}", found.text()));
            }
        }
    }
    let unread = with_mbr(512, &[(0x83, bcachefs()), (0x07, exfat())]).failing(2 * APART, medium());
    assert!(
        choose_if(&Arc::new(unread), false).is_err(),
        "it may be exFAT"
    );
}

#[test]
fn a_mark_that_is_newer_than_a_bcachefs_in_the_same_partition_counts() {
    let over = |marks: &[(usize, &[u8])]| {
        let mut start = bcachefs();
        put_marks(&mut start, marks);
        with_mbr(512, &[(0x83, start)])
    };
    let boot: (usize, &[u8]) = (510, &[0x55, 0xaa]);
    let fat: &[(usize, &[u8])] = &[(11, &[0, 2, 8, 32, 0, 2]), (21, &[0xf8]), boot];
    for (marks, name) in [
        (fat, "FAT"),
        (&EXT[..], "ext2/ext3/ext4"),
        (&[HFS_PLUS], "HFS+ (Apple)"),
        (&[F2FS], "F2FS"),
        (&[(0, b"XFSB")], "XFS"),
    ] {
        let disk = over(marks);
        let is = named(&disk);
        assert!(!is.has_bcachefs(), "{name}");
        assert!(is.text().contains(name), "{}", is.text());
        assert_eq!(chosen(disk).0, None, "{name}");
    }
    // Making a bcachefs does not empty the place of btrfs's.
    let mut start = btrfs();
    put_marks(&mut start, &[(SUPERBLOCK, &BCHFS_MAGIC)]);
    assert_eq!(chosen(with_mbr(512, &[(0x83, start)])).0, Some(1));
    // Of a superblock whose own mark is gone the layout's is left.
    let layout = start_of(&[(3584, &BCHFS_MAGIC)]);
    assert_eq!(chosen(with_mbr(512, &[(0x83, layout)])).0, Some(1));
    assert!(!named(&with_mbr(512, &[(0x83, luks(2))])).has_bcachefs());
}

#[test]
fn what_could_not_be_read_is_told_as_that() {
    let two = |a, b| with_mbr(512, &[(0x83, a), (0x83, b)]);
    // One that has bcachefs is opened all the same.
    let disk = two(xfs(), bcachefs()).failing(APART, medium());
    let unread = Remark::new("The start of partition 1 could not be read.");
    assert_eq!(chosen(disk), (Some(2), vec![unread]));
    // Without one it is not known whether there is one.
    let disk = two(xfs(), bcachefs()).failing(2 * APART, medium());
    let e = choose(disk.with(SUPERBLOCK, &BCHFS_MAGIC))
        .err()
        .expect("an error");
    assert_eq!((e.error.kind, e.holds), (Kind::Io, Holds::NotKnown));
    assert_eq!(
        e.error.msg,
        "usb:1: the start of partition 2 could not be read"
    );

    // The first sector: a bcachefs on the whole disk does not need it.
    let whole = Memory::new(vec![0; DISK_BYTES], 512).failing(0, medium());
    let remark = Remark::warning(texts::START_UNREAD);
    assert_eq!(chosen(whole), (None, vec![remark]));
    // What is behind it: an MBR does not need it either.
    let disk = two(xfs(), bcachefs()).failing(5000, medium());
    assert_eq!(chosen(disk), (Some(2), vec![]));
    // The entries of a GPT: whether there is a partition is not known.
    let mut gpt = with_gpt(512, &[(LINUX, bcachefs())]);
    for last in [false, true] {
        let entries = gpt_places(512, last).1 * 512;
        gpt = gpt.failing(entries + 16000, medium());
    }
    let e = choose(gpt).err().expect("an error");
    assert!(
        e.error.msg.contains("reading the partition table"),
        "{:?}",
        e.error
    );
    assert_eq!((e.error.kind, e.holds), (Kind::Io, Holds::NotKnown));

    // A device that is gone or does not answer is not asked on.
    for (e, kind) in [
        (SourceError::Gone, Kind::Gone),
        (SourceError::Timeout, Kind::Timeout),
    ] {
        for at in [0, APART] {
            let disk = Arc::new(two(bcachefs(), bcachefs()).failing(at, e.clone()));
            let refused = choose_if(&disk, true).err().expect("an error");
            assert_eq!(refused.error.kind, kind);
            let last = disk.reads.lock().expect("the reads").last().cloned();
            assert!(last.expect("a read").contains(&(at as u64)));
        }
    }
}

#[test]
fn without_androids_word_all_that_may_be_androids_holds_back_the_stick() {
    // The boot sector of a filesystem before the table; more partitions than are looked at; an extended one.
    let below = |boot: Start| {
        let mut disk = with_mbr(512, &[(0x83, bcachefs())]);
        put(&mut disk.bytes, 0, &boot.bytes()[..446]);
        disk
    };
    let mut many = many(&start_of(&[]));
    put(&mut many.bytes, (64 << 10) + SUPERBLOCK, &BCHFS_MAGIC);
    let extended = with_mbr(512, &[(0x83, bcachefs()), (0x0f, start_of(&[]))]);
    for disk in [below(fat()), below(exfat()), below(ntfs()), many, extended] {
        let disk = Arc::new(disk);
        let e = choose_if(&disk, false).err().expect("held back");
        assert!(found_in(e).is_held_for_android());
        let is = choose_if(&disk, true).unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(is.place.partition, Some(1));
    }
    // The same for a bcachefs on the whole disk, by either of its marks.
    for at in [SUPERBLOCK, 3584] {
        let older = || with_mbr(512, &[(0x07, exfat())]).with(at, &BCHFS_MAGIC);
        let e = choose_if(&Arc::new(older()), false)
            .err()
            .expect("held back");
        let found = found_in(e);
        assert!(found.is_held_for_android() && found.is_androids());
        let said = [
            "It is formatted with exFAT.",
            texts::OLDER_NOT_OPENED,
            texts::HELD_FOR_ANDROID,
            texts::ONLY_BCACHEFS,
        ];
        assert_eq!(found.text(), said.join(" "));
        // Whether it has one is not known if more than the first sector cannot be read.
        let cut = Arc::new(older().failing(5000, medium()));
        let e = choose_if(&cut, false).err().expect("not known");
        assert_eq!(e.error.kind, Kind::Io);
    }
    let mut damaged = with_gpt(512, &[(LINUX, xfs())]).with(SUPERBLOCK, &BCHFS_MAGIC);
    for last in [false, true] {
        damaged.bytes[gpt_places(512, last).0 * 512 + 60] ^= 1;
    }
    assert!(
        choose_if(&Arc::new(damaged), false).is_err(),
        "what is in it is not certain"
    );
}

/// 20 partitions of 32 KiB, from 64 KiB on.
fn many(start: &Start) -> Memory {
    let sector = 512;
    let kinds: Vec<_> = (0..20).map(|_| (LINUX, start_of(&[]))).take(7).collect();
    let mut disk = with_gpt(sector, &kinds);
    for i in 0..20 {
        let (first, end) = ((2 + i) * 64, (3 + i) * 64 - 1);
        for last in [false, true] {
            let at = gpt_places(sector, last).1 * sector + i * 128;
            put(&mut disk.bytes, at, &LINUX);
            put(&mut disk.bytes, at + 32, &(first as u64).to_le_bytes());
            put(&mut disk.bytes, at + 40, &(end as u64).to_le_bytes());
        }
        put(&mut disk.bytes, first * sector, start.bytes());
    }
    sign(&mut disk.bytes, sector);
    disk
}

#[test]
fn the_reads_before_the_engine_starts_are_limited() {
    let disk = Arc::new(many(&fat()));
    let is = choose_if(&disk, true).unwrap_or_else(|e| panic!("{e:?}"));
    let said = "This stick has more than 16 partitions. This version looks only at the first 16.";
    assert_eq!(is.place.partition, None);
    let newer = Remark::warning(texts::TABLE_IS_NEWER);
    assert_eq!(is.place.remarks, [newer, Remark::new(said)]);
    let reads = disk.reads.lock().expect("the reads").clone();
    // The first sector twice and the start, a GPT's header and entries, and each partition.
    assert_eq!(reads.len(), 5 + 16, "{reads:?}");
    let most = reads.iter().map(|read| read.end - read.start).max();
    assert_eq!(most, Some(16 << 10));
    // With every copy damaged, the most there are.
    let mut damaged = many(&fat());
    for last in [false, true] {
        damaged.bytes[gpt_places(512, last).0 * 512 + 60] ^= 1;
    }
    let damaged = Arc::new(damaged);
    assert!(choose_if(&damaged, true).is_ok());
    let reads = damaged.reads.lock().expect("the reads").clone();
    let is_in_one = |read: &&Range<u64>| (64 << 10..704 << 10).contains(&read.start);
    assert_eq!(reads.iter().filter(is_in_one).count(), 16, "{reads:?}");
    assert!(reads.len() <= 10 + 16, "{reads:?}");
}

#[test]
fn the_report_has_the_table_and_no_name_of_a_partition() {
    let lines = |disk: &Memory| {
        let looked = Looked::at(disk, "usb:1").unwrap_or_else(|e| panic!("{e:?}"));
        looked.lines()
    };
    let gpt = with_gpt(512, &[(EFI_SYSTEM, fat()), (BASIC_DATA, bcachefs())]);
    let parts = [
        "partition 1: type c12a7328-f81f-11d2-ba4b-00a0c93ec93b, start 131072, 131072 bytes, in it: FAT",
        "partition 2: type ebd0a0a2-b9e5-4433-87c0-68b6b72699c7, start 262144, 131072 bytes, in it: bcachefs",
    ];
    let with = |first: &str| [first, parts[0], parts[1]].map(String::from);
    assert_eq!(lines(&gpt), with("GPT, its first copy used"));
    let mut same = gpt;
    same.bytes[1024 + 60] ^= 1;
    assert_eq!(
        lines(&same),
        with(
            "GPT, the copy at the end of the disk used; the first: the checksum of its entries is wrong"
        )
    );
    same.bytes[512 + 60] ^= 1;
    assert_eq!(
        lines(&same),
        with(
            "GPT, the copy at the end of the disk used, which may be old; the first: the header's \
             checksum is wrong"
        )
    );
    same.bytes[DISK_BYTES - 512..].fill(0);
    assert_eq!(
        lines(&same)[0],
        "GPT, damaged; the first copy: the header's checksum is wrong; the one at the end of the \
         disk: no header"
    );
    let mut mbr = with_mbr(4096, &[(0x05, fat()), (0x83, xfs()), (0x83, start_of(&[]))]);
    put_mbr_entry(&mut mbr.bytes, 4, 0x07, 5 * APART / 4096, 1 << 20);
    let mbr = mbr.failing(3 * APART, medium());
    assert_eq!(
        lines(&mbr),
        [
            "MBR",
            "partition 1: type 0x05, start 131072, 131072 bytes, in it: not looked at; extended",
            "partition 2: type 0x83, start 262144, 131072 bytes, in it: XFS",
            "partition 3: type 0x83, start 393216, 131072 bytes, in it: could not be read",
            "partition 4: type 0x07, start 655360, 4294967296 bytes, in it: not known; not all on the \
             disk",
        ]
    );
    assert_eq!(
        lines(&many(&fat())).last().expect("a line"),
        "4 more partitions, not looked at"
    );
    assert_eq!(lines(&Memory::new(vec![0; DISK_BYTES], 512)), [""; 0]);
}
