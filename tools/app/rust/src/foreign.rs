// SPDX-License-Identifier: GPL-2.0-only
//! What is on a disk that holds no bcachefs filesystem, by a few marks at its start (plan-goal6 4.2):
//! named for the user, never read further. Of a partition only its start is looked at, to name what is in it: none is
//! opened (docs/gaps.md G27).
//! Where each mark is, where that is written down and what counts if there are several: that section.

use abfs_fs_read::Error;
use abfs_ui::texts;
use bcachefs_kernel::os::block_source::{BlockSource, SourceError};
use bcachefs_kernel::sb::io::{BCACHE_MAGIC, BCHFS_MAGIC};

use crate::error::{AppError, Kind, source_kind};
use crate::registry::{Holds, Refused};

/// The start of the disk that is looked at: all marks but btrfs's are in it.
const START_BYTES: usize = 8192;
/// Where btrfs has its superblock, and how much of it is looked at.
const BTRFS_AT: u64 = 64 << 10;
const BTRFS_BYTES: usize = 512;

/// The unit of an MBR entry's start, at least: a disk of larger sectors counts in those.
const SECTOR_BYTES: u64 = 512;
const TABLE_AT: usize = 446;
const ENTRY_BYTES: usize = 16;
/// The type of the MBR entry that covers a disk with a GPT.
const PROTECTIVE: u8 = 0xee;
/// MBR entries that hold no filesystem of the user's: extended ones, which only lead to others, and EFI's.
const NOT_LOOKED_AT: [u8; 4] = [0x05, 0x0f, 0x85, 0xef];
/// MBR entries of the types that Android opens (vold's `Disk::readPartitions`), whatever is in them.
const ANDROIDS_MBR: [u8; 5] = [0x06, 0x07, 0x0b, 0x0c, 0x0e];
/// The only type of a GPT that it opens on a USB disk: basic data, ebd0a0a2-b9e5-4433-87c0-68b6b72699c7.
const BASIC_DATA: [u8; 16] = [
    0xa2, 0xa0, 0xd0, 0xeb, 0xe5, 0xb9, 0x33, 0x44, 0x87, 0xc0, 0x68, 0xb6, 0xb7, 0x26, 0x99, 0xc7,
];
/// The type of EFI's system partition in a GPT, c12a7328-f81f-11d2-ba4b-00a0c93ec93b: macOS puts one, with
/// FAT, on every disk, and Android does not open it.
const EFI_SYSTEM: [u8; 16] = [
    0x28, 0x73, 0x2a, 0xc1, 0x1f, 0xf8, 0xd2, 0x11, 0xba, 0x4b, 0x00, 0xa0, 0xc9, 0x3e, 0xc9, 0x3b,
];
/// The bytes of a GPT's entry: more are allowed, and nobody makes them.
const GPT_ENTRY_BYTES: usize = 128;
/// The most entries of a GPT, and of those in use the most that are looked into.
const GPT_ENTRIES_MAX: usize = 128;
const LOOKED_INTO_MAX: usize = 16;

/// BitLocker's identifiers as on the disk: the usual one, and that of "used disk space only".
const BITLOCKER_IDS: [[u8; 16]; 2] = [
    [
        0x3b, 0xd6, 0x67, 0x49, 0x29, 0x2e, 0xd8, 0x4a, 0x83, 0x99, 0xf6, 0xa3, 0x39, 0xe3, 0xd0,
        0x01,
    ],
    [
        0x3b, 0x4d, 0xa8, 0x92, 0x80, 0xdd, 0x0e, 0x4d, 0x9e, 0x4e, 0xb1, 0xe3, 0x28, 0x4e, 0xae,
        0xd8,
    ],
];

/// What a disk has the marks of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Foreign {
    Gpt,
    Mbr,
    BitLocker,
    Ntfs,
    ExFat,
    Fat,
    Luks,
    Xfs,
    Apfs,
    HfsPlus,
    Ext,
    F2fs,
    Btrfs,
}

impl Foreign {
    fn name(self) -> &'static str {
        match self {
            Foreign::Gpt => "a partition table (GPT)",
            Foreign::Mbr => "a partition table (MBR)",
            Foreign::BitLocker => "BitLocker encryption",
            Foreign::Ntfs => "NTFS",
            Foreign::ExFat => "exFAT",
            Foreign::Fat => "FAT",
            Foreign::Luks => "LUKS encryption",
            Foreign::Xfs => "XFS",
            Foreign::Apfs => "APFS (Apple)",
            Foreign::HfsPlus => "HFS+ (Apple)",
            Foreign::Ext => "ext2/ext3/ext4",
            Foreign::F2fs => "F2FS",
            Foreign::Btrfs => "btrfs",
        }
    }

    fn is_table(self) -> bool {
        matches!(self, Foreign::Gpt | Foreign::Mbr)
    }

    /// Whether stock Android opens a disk with it (vold's `PublicVolume::doMount`; exFAT if its kernel can).
    fn is_androids(self) -> bool {
        matches!(self, Foreign::Fat | Foreign::ExFat)
    }
}

/// What a partition holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Part {
    Bcachefs,
    /// A filesystem that Android opens, in a partition of a type that it takes.
    Androids(Foreign),
    Other(Foreign),
}

/// Where a partition begins, in bytes, and whether Android takes one of its type.
struct Place {
    begin: u64,
    is_androids: bool,
}

/// What was found on a disk that has no bcachefs of its own.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    /// Of the disk as a whole.
    marks: Vec<Foreign>,
    /// Of its partitions, what is known, each once.
    parts: Vec<Part>,
}

impl Found {
    #[cfg(test)]
    pub(crate) fn of(whole: Foreign) -> Found {
        Found {
            marks: vec![whole],
            parts: Vec::new(),
        }
    }

    fn has_table(&self) -> bool {
        self.marks.iter().any(|mark| mark.is_table())
    }

    /// The filesystems on it: those in its partitions, if it has any.
    fn filesystems(&self) -> Vec<Foreign> {
        if !self.has_table() {
            return self.marks.clone();
        }
        let mut all = Vec::new();
        for part in &self.parts {
            if let Part::Androids(foreign) | Part::Other(foreign) = part
                && !all.contains(foreign)
            {
                all.push(*foreign);
            }
        }
        all
    }

    /// Whether Android opens such a disk itself.
    pub(crate) fn is_androids(&self) -> bool {
        if self.has_table() {
            let is_androids = |part: &Part| matches!(part, Part::Androids(_));
            return self.parts.iter().any(is_androids);
        }
        self.marks.iter().any(|is| is.is_androids())
    }

    pub(crate) fn has_bcachefs(&self) -> bool {
        self.parts.contains(&Part::Bcachefs)
    }

    /// What it is, for the user, and why this app does not open it.
    pub(crate) fn text(&self) -> String {
        if self.has_bcachefs() {
            return texts::BCACHEFS_IN_A_PARTITION.into();
        }
        let is = match self.filesystems().as_slice() {
            [] if self.has_table() => texts::NOTHING_KNOWN_IN_PARTITIONS.to_string(),
            [] => texts::NOT_KNOWN.to_string(),
            [Foreign::BitLocker] => texts::encrypted_with("BitLocker"),
            [Foreign::Luks] => texts::encrypted_with("LUKS"),
            [one] => texts::formatted_with(one.name()),
            several => {
                let names: Vec<&str> = several.iter().map(|one| one.name()).collect();
                texts::has_several(&names)
            }
        };
        format!("{is} {}", texts::ONLY_BCACHEFS)
    }
}

/// The first bytes of a disk of @size bytes; what a shorter disk does not have is zero, which is part
/// of no mark. The bytes are on the heap: the threads that open disks have small stacks.
struct Start {
    size: u64,
    /// [`START_BYTES`] and [`BTRFS_BYTES`] long, whatever the disk's size.
    bytes: Vec<u8>,
    btrfs: Vec<u8>,
}

impl Start {
    /// A disk of @size bytes, all of them zero.
    fn blank(size: u64) -> Start {
        Start {
            size,
            bytes: vec![0; START_BYTES],
            btrfs: vec![0; BTRFS_BYTES],
        }
    }

    /// The disk's from the byte @at on, which is on it. Without [`Self::read_btrfs`], which is for one that is
    /// not bcachefs's.
    fn read(source: &dyn BlockSource, at: u64) -> Result<Start, SourceError> {
        let mut start = Start::blank(source.size() - at);
        let there = usize::try_from(start.size).map_or(START_BYTES, |n| n.min(START_BYTES));
        source.read_at(at, &mut start.bytes[..there])?;
        Ok(start)
    }

    fn read_btrfs(&mut self, source: &dyn BlockSource, at: u64) -> Result<(), SourceError> {
        if self.size >= BTRFS_AT + BTRFS_BYTES as u64 {
            source.read_at(at + BTRFS_AT, &mut self.btrfs)?;
        }
        Ok(())
    }

    fn has(&self, at: usize, mark: &[u8]) -> bool {
        self.bytes[at..].starts_with(mark)
    }

    fn le16(&self, at: usize) -> u16 {
        u16::from_le_bytes([self.bytes[at], self.bytes[at + 1]])
    }

    fn be16(&self, at: usize) -> u16 {
        self.le16(at).swap_bytes()
    }

    fn le32(&self, at: usize) -> u32 {
        u32::from(self.le16(at)) | u32::from(self.le16(at + 2)) << 16
    }

    fn has_bcachefs_magic(&self, at: usize) -> bool {
        self.has(at, &BCHFS_MAGIC) || self.has(at, &BCACHE_MAGIC)
    }

    /// The mark in the sector of the superblock's layout, which stays when only the superblock's is wiped.
    fn has_layout(&self) -> bool {
        self.has_bcachefs_magic(3584)
    }

    /// Whether the disk is bcachefs's by its marks, whatever else is wrong with it. Making a bcachefs
    /// empties the first sector, so a partition table beside the layout alone is newer than it.
    fn is_bcachefs(&self) -> bool {
        const SUPER_MAGIC_AT: usize = 4096 + 24;
        self.has_bcachefs_magic(SUPER_MAGIC_AT) || self.has_layout() && self.table().is_none()
    }

    /// The mark at the end of a boot sector, an MBR's among them.
    fn is_boot_sector(&self) -> bool {
        self.has(510, &[0x55, 0xaa])
    }

    /// The bytes per sector that a boot sector states.
    fn has_sector_size(&self) -> bool {
        matches!(self.le16(11), 512 | 1024 | 2048 | 4096)
    }

    /// BitLocker for removable disks, which begins as FAT does.
    fn is_bitlocker_to_go(&self) -> bool {
        self.has(3, b"MSWIN4.1") && BITLOCKER_IDS.iter().any(|id| self.has(424, id))
    }

    fn is_bitlocker(&self) -> bool {
        self.has(3, b"-FVE-FS-") || self.is_bitlocker_to_go()
    }

    fn is_ntfs(&self) -> bool {
        self.has(3, b"NTFS    ") && self.has_sector_size()
    }

    fn is_exfat(&self) -> bool {
        self.has(3, b"EXFAT   ") && self.has(11, &[0; 53]) && self.is_boot_sector()
    }

    /// FAT has no mark of its own: its name need not be there, so the numbers that go before count.
    fn is_fat(&self) -> bool {
        let (cluster, reserved, tables, media) = (
            self.bytes[13],
            self.le16(14),
            self.bytes[16],
            self.bytes[21],
        );
        let named = self.has(54, b"FAT") || self.has(82, b"FAT32   ");
        let other = self.has(54, b"JFS     ") || self.has(54, b"HPFS    ");
        self.has_sector_size()
            && cluster.is_power_of_two()
            && reserved != 0
            && tables != 0
            && (media == 0xf0 || media >= 0xf8)
            && (named || self.is_boot_sector() && !other)
    }

    /// The filesystem whose boot sector the disk begins with.
    fn boot_sector_of(&self) -> Option<Foreign> {
        [
            (self.is_bitlocker(), Foreign::BitLocker),
            (self.is_ntfs(), Foreign::Ntfs),
            (self.is_exfat(), Foreign::ExFat),
            (self.is_fat(), Foreign::Fat),
        ]
        .into_iter()
        .find_map(|(is, foreign)| is.then_some(foreign))
    }

    /// The types of the partitions in the MBR and their first sectors, if the disk's first sector is one: none if
    /// it cannot be. An entry that begins with the disk counts (`isohybrid` writes it for an installer's image),
    /// but not in the boot sector of a filesystem, where FAT's formatter writes one for Windows
    /// (`mkfs.fat --mbr`).
    fn partitions(&self) -> Vec<(u8, u32)> {
        let entries = [0, 1, 2, 3].map(|i| TABLE_AT + i * ENTRY_BYTES);
        let is_table = |at: &usize| matches!(self.bytes[*at], 0 | 0x80);
        if !self.is_boot_sector() || !entries.iter().all(is_table) {
            return Vec::new();
        }
        let in_boot_sector = self.boot_sector_of().is_some();
        let is_partition = |at: &usize| {
            let (kind, first, sectors) =
                (self.bytes[at + 4], self.le32(at + 8), self.le32(at + 12));
            let begin = u64::from(first) * SECTOR_BYTES;
            let of_boot_sector = first == 0 && in_boot_sector;
            kind != 0 && sectors != 0 && !of_boot_sector && begin < self.size
        };
        let there = entries.into_iter().filter(is_partition);
        there
            .map(|at| (self.bytes[at + 4], self.le32(at + 8)))
            .collect()
    }

    /// Where a GPT's header is: in the second sector, of 512 or 4096 bytes.
    fn gpt_header(&self) -> Option<usize> {
        [512, 4096]
            .into_iter()
            .find(|at| self.has(*at, b"EFI PART"))
    }

    fn has_gpt_header(&self) -> bool {
        self.gpt_header().is_some()
    }

    fn le64(&self, at: usize) -> u64 {
        u64::from(self.le32(at)) | u64::from(self.le32(at + 4)) << 32
    }

    /// The partitions that may hold the user's files; those that are on the disk.
    fn places(&self, source: &dyn BlockSource) -> Result<Vec<Place>, SourceError> {
        let mut places = match self.table() {
            Some(Foreign::Gpt) => self.gpt_places(source)?,
            Some(_) => {
                let sector = u64::from(source.logical_block_size());
                let looked = self.partitions().into_iter();
                let looked = looked.filter(|(kind, _)| !NOT_LOOKED_AT.contains(kind));
                let place = |(kind, first)| Place {
                    begin: u64::from(first) * sector,
                    is_androids: ANDROIDS_MBR.contains(&kind),
                };
                looked.map(place).collect()
            }
            None => Vec::new(),
        };
        // One that begins with the disk is the disk itself.
        places.retain(|place| place.begin != 0 && place.begin < self.size);
        places.truncate(LOOKED_INTO_MAX);
        Ok(places)
    }

    fn gpt_places(&self, source: &dyn BlockSource) -> Result<Vec<Place>, SourceError> {
        // A sector of the size with which the table was made.
        let Some(sector) = self.gpt_header() else {
            return Ok(Vec::new());
        };
        let entries = (self.le32(sector + 80) as usize).min(GPT_ENTRIES_MAX);
        let mut table = vec![0; entries * GPT_ENTRY_BYTES];
        let at = self.le64(sector + 72).checked_mul(sector as u64);
        let end = at.and_then(|at| at.checked_add(table.len() as u64));
        let is_there = end.is_some_and(|end| end <= self.size);
        let (Some(at), true) = (at, is_there) else {
            return Ok(Vec::new());
        };
        if self.le32(sector + 84) as usize != GPT_ENTRY_BYTES || table.is_empty() {
            return Ok(Vec::new());
        }
        source.read_at(at, &mut table)?;
        let is_used =
            |entry: &&[u8; GPT_ENTRY_BYTES]| entry[..16] != [0; 16] && entry[..16] != EFI_SYSTEM;
        let place = |entry: &[u8; GPT_ENTRY_BYTES]| {
            let first = entry[32..40].iter().rev();
            let first = first.fold(0, |all, byte| all << 8 | u64::from(*byte));
            Some(Place {
                begin: first.checked_mul(sector as u64)?,
                is_androids: entry[..16] == BASIC_DATA,
            })
        };
        let (table, _) = table.as_chunks::<GPT_ENTRY_BYTES>();
        Ok(table.iter().filter(is_used).filter_map(place).collect())
    }

    /// What a partition with this start holds, if it is known; @androids for whether Android takes its type.
    fn part(&self, androids: bool) -> Option<Part> {
        if self.is_bcachefs() {
            return Some(Part::Bcachefs);
        }
        let is = self.marks().into_iter().find(|mark| !mark.is_table())?;
        Some(if androids && is.is_androids() {
            Part::Androids(is)
        } else {
            Part::Other(is)
        })
    }

    /// The partition table in the first sector. BitLocker To Go has numbers of its own where an MBR's entries
    /// are: beside it only a GPT with its header counts.
    fn table(&self) -> Option<Foreign> {
        let partitions = self.partitions();
        let protective = partitions.iter().any(|(kind, _)| *kind == PROTECTIVE);
        if partitions.is_empty()
            || self.is_bitlocker_to_go() && !(protective && self.has_gpt_header())
        {
            return None;
        }
        Some(if protective {
            Foreign::Gpt
        } else {
            Foreign::Mbr
        })
    }

    fn is_luks(&self) -> bool {
        self.has(0, b"LUKS\xba\xbe") && matches!(self.be16(6), 1 | 2)
    }

    fn is_apfs(&self) -> bool {
        self.has(32, b"NXSB") && matches!(self.le32(36), 4096..=65536)
    }

    fn is_hfs_plus(&self) -> bool {
        (self.has(1024, b"H+") || self.has(1024, b"HX")) && matches!(self.be16(1026), 4 | 5)
    }

    /// Its mark has only two bytes, so three numbers that go with it count too.
    fn is_ext(&self) -> bool {
        const AT: usize = 1024;
        const LOG_BLOCK_MAX: u32 = 6;
        self.has(AT + 56, &[0x53, 0xef])
            && self.le32(AT + 24) <= LOG_BLOCK_MAX
            && self.le32(AT + 32) != 0
            && self.le32(AT + 40) != 0
    }

    /// All that the disk has the marks of, but what is known to be older than the partition table.
    fn marks(&self) -> Vec<Foreign> {
        let table = self.table();
        let mut found = Vec::new();
        if table != Some(Foreign::Gpt) || !self.has_gpt_header() {
            found.extend(self.boot_sector_of());
        }
        found.extend(table);
        // These write the whole first sector: with a table in it, the table came later.
        let first = table.is_none();
        let others = [
            (first && self.is_luks(), Foreign::Luks),
            (first && self.has(0, b"XFSB"), Foreign::Xfs),
            (first && self.is_apfs(), Foreign::Apfs),
            (self.is_hfs_plus(), Foreign::HfsPlus),
            (self.is_ext(), Foreign::Ext),
            (self.has(1024, &[0x10, 0x20, 0xf5, 0xf2]), Foreign::F2fs),
            (self.btrfs[64..].starts_with(b"_BHRfS_M"), Foreign::Btrfs),
        ];
        found.extend(
            others
                .iter()
                .filter(|(is, _)| *is)
                .map(|(_, foreign)| *foreign),
        );
        found
    }
}

/// What the user is told of a disk without bcachefs that has the marks @found, and @earlier, a mark of a
/// bcachefs it had.
fn text(found: &[Foreign], earlier: bool) -> String {
    let names: Vec<&str> = found.iter().map(|f| f.name()).collect();
    let is = match names.as_slice() {
        [] => "What is on this disk is not known to this app.".to_string(),
        [name] => format!("This disk looks like it has {name}."),
        [names @ .., last] => format!(
            "This disk has the marks of {} and {last}; some may be left from an earlier use.",
            names.join(", ")
        ),
    };
    let reads = if found.contains(&Foreign::Gpt) || found.contains(&Foreign::Mbr) {
        "This version reads only bcachefs, and only on a disk without partitions."
    } else {
        "This app reads only bcachefs."
    };
    let earlier = if earlier {
        " A mark of an earlier bcachefs is still there."
    } else {
        ""
    };
    format!("{is}{earlier} {reads}")
}

/// What is in the partitions of the disk @source, which begins with @start.
fn parts(source: &dyn BlockSource, start: &Start) -> Result<Vec<Part>, SourceError> {
    let mut parts = Vec::new();
    for place in start.places(source)? {
        let mut start = Start::read(source, place.begin)?;
        start.read_btrfs(source, place.begin)?;
        let part = start.part(place.is_androids);
        parts.extend(part.filter(|part| !parts.contains(part)));
    }
    Ok(parts)
}

/// Whether the disk @source can be read as far as a mark of a bcachefs on all of it.
pub fn is_bcachefs(source: &dyn BlockSource) -> bool {
    Start::read(source, 0).is_ok_and(|start| start.is_bcachefs())
}

/// The error for the disk @source, named @device, whose bcachefs superblock could not be read for @e:
/// what else is there, unless a read failed or there is a superblock of bcachefs after all.
pub fn refusal(source: &dyn BlockSource, device: &str, e: &Error) -> Refused {
    let superblock = Refused::from(AppError::fs(e, Kind::Io));
    if e.device_error().is_some() {
        return superblock;
    }
    let failed = |e: SourceError| {
        Refused::from(AppError::new(
            source_kind(&e),
            format!("{device}: reading the start of the disk: {e}"),
        ))
    };
    let mut start = match Start::read(source, 0) {
        Ok(start) => start,
        Err(e) => return failed(e),
    };
    if start.is_bcachefs() {
        return Refused {
            holds: Holds::Bcachefs,
            ..superblock
        };
    }
    if let Err(e) = start.read_btrfs(source, 0) {
        return failed(e);
    }
    let parts = match parts(source, &start) {
        Ok(parts) => parts,
        Err(e) => return failed(e),
    };
    let marks = start.marks();
    let text = text(&marks, start.has_layout());
    let error = AppError::new(Kind::Unsupported, format!("{device}: {text}"));
    Refused {
        holds: Holds::Other(Box::new(Found { marks, parts })),
        ..error.into()
    }
}

#[cfg(test)]
mod tests;
