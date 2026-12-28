// SPDX-License-Identifier: GPL-2.0-only
//! What is on a disk that holds no bcachefs filesystem, by a few marks at its start (plan-goal6 4.2):
//! named for the user, never read further. By the same marks [`crate::partitions`] tells what is in a partition.
//! Where each mark is, where that is written down and what counts if there are several: that section.

use abfs_block_source::table::{self, PROTECTIVE};
use abfs_fs_read::Error;
use abfs_ui::texts;
use bcachefs_kernel::os::block_source::{BlockSource, SourceError};
use bcachefs_kernel::sb::io::{BCACHE_MAGIC, BCHFS_MAGIC};

use crate::error::{AppError, Kind, source_kind};
use crate::partitions::{Content, Layout};
use crate::registry::{Holds, Refused};

/// The start of the disk that is looked at: all marks but btrfs's are in it.
const START_BYTES: usize = 8192;
/// Where btrfs has its superblock, and how much of it is looked at.
const BTRFS_AT: u64 = 64 << 10;
const BTRFS_BYTES: usize = 512;

/// The first sector, where an MBR is; the unit of an MBR entry's start, at least: a disk of larger sectors counts in
/// those.
const SECTOR_BYTES: usize = 512;
/// What a failed read was of.
const THE_START: &str = "the start of the disk";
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
    pub(crate) fn name(self) -> &'static str {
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
    pub(crate) fn is_androids(self) -> bool {
        matches!(self, Foreign::Fat | Foreign::ExFat)
    }
}

/// What was found on a disk that was not opened, or that has no bcachefs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Found {
    /// Of the disk as a whole.
    marks: Vec<Foreign>,
    /// Its partitions, if it has a table.
    layout: Option<Layout>,
}

impl Found {
    #[cfg(test)]
    pub(crate) fn of(whole: Foreign) -> Found {
        Found {
            marks: vec![whole],
            layout: None,
        }
    }

    /// The filesystems on it: those in its partitions, if it has any.
    fn filesystems(&self) -> Vec<Foreign> {
        let layout = self.layout.as_ref();
        layout.map_or_else(|| self.marks.clone(), Layout::filesystems)
    }

    /// Whether Android opens such a disk itself.
    pub(crate) fn is_androids(&self) -> bool {
        match &self.layout {
            Some(layout) => layout.is_androids(),
            None => self.marks.iter().any(|is| is.is_androids()),
        }
    }

    /// Whether it was not opened only because Android may be using it.
    pub(crate) fn is_held_for_android(&self) -> bool {
        self.layout
            .as_ref()
            .is_some_and(Layout::is_held_for_android)
    }

    pub(crate) fn has_bcachefs(&self) -> bool {
        self.layout.as_ref().is_some_and(Layout::has_bcachefs)
    }

    /// What is to be said of its partitions ([`Layout::remarks`]).
    fn remarks(&self) -> Vec<String> {
        let layout = self.layout.as_ref();
        let remarks = layout.map(|layout| layout.remarks(None));
        let texts = remarks.into_iter().flatten().map(|remark| remark.text);
        texts.collect()
    }

    /// What it is, for the user, and why this app does not open it.
    pub(crate) fn text(&self) -> String {
        let is = match self.filesystems().as_slice() {
            _ if self.has_bcachefs() => texts::BCACHEFS_NOT_OPENED.to_string(),
            [] if self.layout.is_some() => texts::NOTHING_KNOWN_IN_PARTITIONS.to_string(),
            [] => texts::NOT_KNOWN.to_string(),
            [Foreign::BitLocker] => texts::encrypted_with("BitLocker"),
            [Foreign::Luks] => texts::encrypted_with("LUKS"),
            [one] => texts::formatted_with(one.name()),
            several => {
                let names: Vec<&str> = several.iter().map(|one| one.name()).collect();
                texts::has_several(&names)
            }
        };
        let mut all = vec![is];
        all.extend(self.remarks());
        if !self.has_bcachefs() {
            all.push(texts::ONLY_BCACHEFS.into());
        }
        all.join(" ")
    }
}

/// The first bytes of a disk of @size bytes; what a shorter disk does not have is zero, which is part
/// of no mark. The bytes are on the heap: the threads that open disks have small stacks.
pub(crate) struct Start {
    size: u64,
    /// [`START_BYTES`] and [`BTRFS_BYTES`] long, whatever the disk's size.
    bytes: Vec<u8>,
    btrfs: Vec<u8>,
    is_cut: bool,
}

impl Start {
    /// A disk of @size bytes, all of them zero.
    fn blank(size: u64) -> Start {
        Start {
            size,
            bytes: vec![0; START_BYTES],
            btrfs: vec![0; BTRFS_BYTES],
            is_cut: false,
        }
    }

    /// Of the @size bytes of the disk from the byte @at on, all of them on it. Without [`Self::read_btrfs`],
    /// which is for one that is not bcachefs's.
    fn read(source: &dyn BlockSource, at: u64, size: u64) -> Result<Start, SourceError> {
        Start::read_only(START_BYTES, source, at, size)
    }

    /// The same of its first @most bytes alone, as if the others were zero.
    fn read_only(
        most: usize,
        source: &dyn BlockSource,
        at: u64,
        size: u64,
    ) -> Result<Start, SourceError> {
        let mut start = Start::blank(size);
        let there = usize::try_from(size).map_or(most, |n| n.min(most));
        source.read_at(at, &mut start.bytes[..there])?;
        Ok(start)
    }

    /// Of the disk @source, if its first sector has a partition table. If more than that sector cannot be read,
    /// that sector alone.
    pub(crate) fn read_with_table(source: &dyn BlockSource) -> Result<Option<Start>, SourceError> {
        let first = Start::read_only(SECTOR_BYTES, source, 0, source.size())?;
        if first.partitions().is_empty() {
            return Ok(None);
        }
        let start = match Start::read(source, 0, source.size()) {
            Err(SourceError::Io(_)) => Start {
                is_cut: true,
                ..first
            },
            read => read?,
        };
        Ok(start.table().is_some().then_some(start))
    }

    pub(crate) fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    #[cfg(test)]
    pub(crate) fn btrfs(&self) -> &[u8] {
        &self.btrfs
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

    /// Whether a superblock of bcachefs has its mark where the first one is.
    pub(crate) fn has_superblock(&self) -> bool {
        const SUPER_MAGIC_AT: usize = 4096 + 24;
        self.has_bcachefs_magic(SUPER_MAGIC_AT)
    }

    /// Whether it has any mark of a bcachefs on the whole disk.
    pub(crate) fn has_mark(&self) -> bool {
        self.has_superblock() || self.has_layout()
    }

    /// Whether only the first sector could be read, by [`Self::read_with_table`].
    pub(crate) fn is_cut(&self) -> bool {
        self.is_cut
    }

    /// Whether it is the boot sector of a filesystem that some Androids open, whatever table is beside it.
    pub(crate) fn is_androids_or_ntfs(&self) -> bool {
        let boot = self.boot_sector_of();
        boot.is_some_and(|is| is.is_androids() || is == Foreign::Ntfs)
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
        self.has_superblock() || self.has_layout() && self.table().is_none()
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
        let in_boot_sector = self.boot_sector_of().is_some();
        let is_partition = |entry: &table::MbrEntry| {
            let begin = u64::from(entry.first) * SECTOR_BYTES as u64;
            let of_boot_sector = entry.first == 0 && in_boot_sector;
            !of_boot_sector && begin < self.size
        };
        let entries = table::mbr_entries(&self.bytes).into_iter();
        let there = entries.filter(is_partition);
        there.map(|entry| (entry.kind, entry.first)).collect()
    }

    fn has_gpt_header(&self) -> bool {
        table::gpt_sector(&self.bytes).is_some()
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

/// What a program that opened a disk with what was @found is told, and @earlier, that it has a mark of a bcachefs that
/// it had.
fn text(found: &Found, earlier: bool) -> String {
    let names: Vec<&str> = found.marks.iter().map(|f| f.name()).collect();
    let is = match names.as_slice() {
        [] => "What is on this disk is not known to this app.".to_string(),
        [name] => format!("This disk looks like it has {name}."),
        [names @ .., last] => format!(
            "This disk has the marks of {} and {last}; some may be left from an earlier use.",
            names.join(", ")
        ),
    };
    let mut all = vec![is];
    if earlier {
        all.push("A mark of an earlier bcachefs is still there.".into());
    }
    if found.has_bcachefs() {
        all.push(texts::BCACHEFS_NOT_OPENED.into());
    }
    all.extend(found.remarks());
    all.push("This app reads only bcachefs.".into());
    all.join(" ")
}

/// What the @size bytes from the byte @at on, a partition of the disk @source, hold. Making a bcachefs empties what
/// comes before its layout, where all marks but btrfs's are: one of them beside a bcachefs's is newer, and counts.
pub(crate) fn content(
    source: &dyn BlockSource,
    at: u64,
    size: u64,
) -> Result<Content, SourceError> {
    let mut start = Start::read(source, at, size)?;
    let filesystem = |start: &Start| start.marks().into_iter().find(|mark| !mark.is_table());
    if start.is_bcachefs() && filesystem(&start).is_none() {
        return Ok(Content::Bcachefs);
    }
    start.read_btrfs(source, at)?;
    Ok(filesystem(&start).map_or(Content::NotKnown, Content::Foreign))
}

/// Whether the disk @source can be read as far as a mark of a bcachefs on all of it.
pub fn is_bcachefs(source: &dyn BlockSource) -> bool {
    Start::read(source, 0, source.size()).is_ok_and(|start| start.is_bcachefs())
}

/// The error of a read of the disk @device, of @what, that failed with @e.
pub(crate) fn unread(device: &str, what: &str, e: &SourceError) -> Refused {
    AppError::new(source_kind(e), format!("{device}: reading {what}: {e}")).into()
}

/// The error for the disk @source, named @device and with the partitions @layout, whose bcachefs superblock could
/// not be read for @e: what else is there, unless a read failed or there is a superblock of bcachefs after all.
pub(crate) fn refusal(
    source: &dyn BlockSource,
    device: &str,
    layout: Option<Layout>,
    e: &Error,
) -> Refused {
    let superblock = Refused::from(AppError::fs(e, Kind::Io));
    if e.device_error().is_some() {
        return superblock;
    }
    let start = match Start::read(source, 0, source.size()) {
        Ok(start) => start,
        Err(e) => return unread(device, THE_START, &e),
    };
    if start.is_bcachefs() {
        return Refused {
            holds: Holds::Bcachefs,
            ..superblock
        };
    }
    what_is_there(source, device, start, layout)
}

/// The error for the disk @source, which begins with @start: what is there, @layout being its partitions.
pub(crate) fn what_is_there(
    source: &dyn BlockSource,
    device: &str,
    mut start: Start,
    layout: Option<Layout>,
) -> Refused {
    if let Err(e) = start.read_btrfs(source, 0) {
        return unread(device, THE_START, &e);
    }
    // Why it is held says what is known of a bcachefs on the whole disk.
    let is_held = layout.as_ref().is_some_and(Layout::is_held);
    let marks = start.marks();
    let found = Found { marks, layout };
    let text = text(&found, start.has_layout() && !is_held);
    let error = AppError::new(Kind::Unsupported, format!("{device}: {text}"));
    Refused {
        holds: Holds::Other(Box::new(found)),
        ..error.into()
    }
}

#[cfg(test)]
pub(crate) mod tests;
