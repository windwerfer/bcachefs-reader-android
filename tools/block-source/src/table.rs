// SPDX-License-Identifier: GPL-2.0-only
//! The partition table of a disk, an MBR or a GPT (docs/agents/plan-partitions.md, section 1; the
//! sources of the formats: docs/agents/plan-goal6.md, 4.2). Every number in it is the disk's word
//! only: the table says what is wrong with it and with each partition, and a partition of which
//! something is wrong is not one to open.

use std::iter;

use bcachefs_kernel::os::block_source::{BlockSource, SourceError};

/// The first sector, where an MBR is, is of 512 bytes whatever the disk's blocks are.
const MBR_BYTES: usize = 512;
const MBR_ENTRIES_AT: usize = 446;
const MBR_ENTRY_BYTES: usize = 16;
/// The least unit in which an MBR's entries count: a disk of larger blocks counts in those.
const SECTOR_BYTES: u64 = 512;
/// The type of the MBR entry that covers a disk with a GPT.
pub const PROTECTIVE: u8 = 0xee;
/// The types of the MBR entries that hold no data but lead to other partitions.
pub const EXTENDED: [u8; 3] = [0x05, 0x0f, 0x85];

const GPT_MARK: &[u8] = b"EFI PART";
/// The sectors with which a GPT is made: its numbers count in those, whatever blocks the disk has.
const GPT_SECTORS: [usize; 2] = [512, 4096];
/// The fields of a GPT's header, up to here, and so the least size that it states of itself.
const GPT_HEADER_BYTES: usize = 92;
/// Of a GPT's entry: more are allowed, and nobody makes them.
const GPT_ENTRY_BYTES: usize = 128;
/// The most entries of a GPT that are read.
const GPT_ENTRIES_MAX: usize = 128;

/// The most partitions of a disk that are looked into.
pub const LOOKED_INTO_MAX: usize = 16;

/// A partition's type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Mbr(u8),
    /// The GUID as its bytes are on the disk.
    Gpt([u8; 16]),
}

/// An entry in use of an MBR, in the disk's logical blocks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MbrEntry {
    pub number: u32,
    pub kind: u8,
    pub first: u32,
    pub blocks: u32,
}

/// An entry in use, in bytes, unchecked: a number too large for that is the largest there is, and an
/// entry that ends before it starts has no bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    /// Its place in the table, from 1 on.
    pub number: u32,
    pub kind: Kind,
    pub start: u64,
    pub bytes: u64,
}

impl Entry {
    fn end(&self) -> Option<u64> {
        self.start.checked_add(self.bytes)
    }

    fn overlaps(&self, other: &Entry) -> bool {
        let is_before = |a: &Entry, b: &Entry| a.end().is_some_and(|end| end <= b.start);
        !is_before(self, other) && !is_before(other, self)
    }
}

/// Why a partition is not to be opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wrong {
    /// It starts or ends past the end of the disk.
    PastTheDisk,
    /// It does not start or end with a logical block of the disk, as [`crate::Window`] asks for: the table
    /// was made with smaller blocks.
    NotWholeBlocks,
    /// It has bytes in common with another one: the table contradicts itself.
    Overlaps,
    /// An extended one, which only leads to others: those are not looked for.
    Extended,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Partition {
    pub entry: Entry,
    /// All that speaks against opening it: only if there is nothing is it all on the disk.
    pub wrong: Vec<Wrong>,
}

/// Why a copy of a GPT is not used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Damage {
    /// There is none.
    NoHeader,
    /// The size that the header states of itself.
    HeaderSize(u32),
    HeaderChecksum,
    /// The header is of another place on the disk.
    HeaderPlace(u64),
    /// Entries of another size than all tools make: not supported.
    EntrySize(u32),
    /// More than are read: not supported.
    TooManyEntries(u32),
    /// The entries are not on the disk.
    EntriesPlace,
    EntriesChecksum,
    /// It is of another table than the first copy, whose header is right: an old one.
    AnotherTable,
    /// It could not be read.
    Unread(SourceError),
}

/// What a table is, and how far it can be trusted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scheme {
    /// It has no checksum.
    Mbr,
    /// A GPT, by its first copy.
    Gpt,
    /// A GPT, by the copy at the end of the disk, and why not by the first, whose header is right and
    /// of the same table.
    GptLastCopy(Damage),
    /// A GPT, by the copy at the end of the disk alone, and what is wrong with the header of the first:
    /// it may be from an earlier use of the disk.
    GptMaybeOld(Damage),
    /// A GPT that is right as far as is known, but of a kind that is not read: it has no partitions.
    GptUnsupported(Damage),
    /// A GPT of which neither copy is right: it has no partitions.
    GptDamaged { first: Damage, last: Damage },
}

/// Whether the partitions of a table are those of the disk's present use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Age {
    Present,
    /// They may be from an earlier use: whoever opens one has to say so.
    MaybeOld,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    pub scheme: Scheme,
    partitions: Vec<Partition>,
    /// How many more there are.
    pub left_out: usize,
}

impl Table {
    fn of(scheme: Scheme, mut entries: Vec<Entry>, disk: &dyn BlockSource) -> Table {
        let block = u64::from(disk.logical_block_size());
        entries.retain(|entry| entry.bytes != 0 && entry.start != 0);
        let wrong = |at: usize, entry: &Entry| {
            let is_on_disk = entry.end().is_some_and(|end| end <= disk.size());
            let is_whole = entry.start.is_multiple_of(block) && entry.bytes.is_multiple_of(block);
            let mut others = entries.iter().enumerate().filter(|(i, _)| *i != at);
            let overlaps = others.any(|(_, other)| entry.overlaps(other));
            let is_extended = matches!(entry.kind, Kind::Mbr(kind) if EXTENDED.contains(&kind));
            [
                (!is_on_disk, Wrong::PastTheDisk),
                (is_on_disk && !is_whole, Wrong::NotWholeBlocks),
                (overlaps, Wrong::Overlaps),
                (is_extended, Wrong::Extended),
            ]
            .into_iter()
            .filter_map(|(is, wrong)| is.then_some(wrong))
            .collect()
        };
        let looked_into = entries.iter().enumerate().take(LOOKED_INTO_MAX);
        Table {
            scheme,
            partitions: looked_into
                .map(|(at, entry)| Partition {
                    entry: *entry,
                    wrong: wrong(at, entry),
                })
                .collect(),
            left_out: entries.len().saturating_sub(LOOKED_INTO_MAX),
        }
    }

    /// The partitions in the order of the table, at most [`LOOKED_INTO_MAX`], and whether they may be from an
    /// earlier use of the disk. Entries without a length and those that start with the disk are not among them.
    pub fn partitions(&self) -> (Age, &[Partition]) {
        let age = match self.scheme {
            Scheme::GptMaybeOld(_) => Age::MaybeOld,
            _ => Age::Present,
        };
        (age, &self.partitions)
    }

    /// The table of @disk, if its first sector has one. That sector may as well be a filesystem's boot
    /// sector that looks like an MBR: this does not tell them apart. A read that failed is an error,
    /// unless the other copy of a GPT is right.
    pub fn read(disk: &dyn BlockSource) -> Result<Option<Table>, SourceError> {
        if disk.size() < MBR_BYTES as u64 {
            return Ok(None);
        }
        let mut sector = vec![0; MBR_BYTES];
        disk.read_at(0, &mut sector)?;
        let entries = mbr_entries(&sector);
        if entries.is_empty() {
            return Ok(None);
        }
        let is_protective = |entry: &MbrEntry| {
            entry.kind == PROTECTIVE && u64::from(entry.first) * SECTOR_BYTES < disk.size()
        };
        if !entries.iter().any(is_protective) {
            let block = u64::from(disk.logical_block_size());
            let entries = entries.iter().map(|entry| Entry {
                number: entry.number,
                kind: Kind::Mbr(entry.kind),
                start: u64::from(entry.first).saturating_mul(block),
                bytes: u64::from(entry.blocks).saturating_mul(block),
            });
            return Ok(Some(Table::of(Scheme::Mbr, entries.collect(), disk)));
        }
        let (scheme, entries) = read_gpt(disk)?;
        Ok(Some(Table::of(scheme, entries, disk)))
    }
}

/// The entries in use of the MBR in a disk's first sector, which @start begins with; none if it is not one.
pub fn mbr_entries(start: &[u8]) -> Vec<MbrEntry> {
    let Some((sector, _)) = start.split_first_chunk::<MBR_BYTES>() else {
        return Vec::new();
    };
    let (table, mark) = sector[MBR_ENTRIES_AT..].split_at(4 * MBR_ENTRY_BYTES);
    let (entries, _) = table.as_chunks::<MBR_ENTRY_BYTES>();
    let is_mbr = mark == [0x55, 0xaa] && entries.iter().all(|entry| matches!(entry[0], 0 | 0x80));
    if !is_mbr {
        return Vec::new();
    }
    let entries = iter::zip(1.., entries).map(|(number, entry)| MbrEntry {
        number,
        kind: entry[4],
        first: le32(entry, 8),
        blocks: le32(entry, 12),
    });
    entries
        .filter(|entry| entry.kind != 0 && entry.blocks != 0)
        .collect()
}

/// The sector size of the GPT whose first copy has its header in @start, the start of a disk: where the
/// header is, as that is in the second sector.
pub fn gpt_sector(start: &[u8]) -> Option<usize> {
    let has_mark = |sector: &usize| {
        let header = start.get(*sector..);
        header.is_some_and(|header| header.starts_with(GPT_MARK))
    };
    GPT_SECTORS.into_iter().find(has_mark)
}

/// The entries in use of the first copy of the GPT of @disk, which begins with @start, as far as they can be
/// found, whatever its checksums say: only to name what may be there, never to open it.
pub fn gpt_entries_unchecked(
    disk: &dyn BlockSource,
    start: &[u8],
) -> Result<Vec<Entry>, SourceError> {
    let Some(sector) = gpt_sector(start) else {
        return Ok(Vec::new());
    };
    let Some(header) = GptHeader::parse(&start[sector..]) else {
        return Ok(Vec::new());
    };
    let entries = header.entries.min(GPT_ENTRIES_MAX as u32);
    match (GptHeader { entries, ..header }).read_entries(disk, sector) {
        Ok(table) => Ok(gpt_entries(&table, sector)),
        Err(Damage::Unread(e)) => Err(e),
        Err(_) => Ok(Vec::new()),
    }
}

#[derive(Clone, Copy)]
enum Copy {
    First,
    Last,
}

/// A copy of a GPT whose header is right.
struct GptCopy {
    sector: usize,
    header: GptHeader,
    /// Those in use, if they are right too.
    entries: Result<Vec<Entry>, Damage>,
}

/// The entries in use of the GPT of @disk, by the copy that counts, and which that is.
fn read_gpt(disk: &dyn BlockSource) -> Result<(Scheme, Vec<Entry>), SourceError> {
    let mut sectors = GPT_SECTORS;
    // A disk made anew may have an old header where the other size has it.
    sectors.sort_by_key(|sector| *sector as u64 != u64::from(disk.logical_block_size()));
    let (damage, known) = match gpt_copy(disk, Copy::First, &sectors) {
        Ok(first) => match first.entries {
            Ok(entries) => return Ok((Scheme::Gpt, entries)),
            Err(damage) => (damage, Some((first.header, first.sector))),
        },
        Err(damage) => (damage, None),
    };
    match damage {
        Damage::Unread(SourceError::Gone) => return Err(SourceError::Gone),
        // The last copy of the same table is no better.
        Damage::EntrySize(_) | Damage::TooManyEntries(_) => {
            return Ok((Scheme::GptUnsupported(damage), Vec::new()));
        }
        _ => {}
    }
    let last = match &known {
        None => gpt_copy(disk, Copy::Last, &sectors).and_then(|last| last.entries),
        Some((first, sector)) => gpt_copy(disk, Copy::Last, &[*sector]).and_then(|last| {
            if last.header.is_of_table(first) {
                last.entries
            } else {
                Err(Damage::AnotherTable)
            }
        }),
    };
    match (damage, last) {
        (_, Err(Damage::Unread(SourceError::Gone))) => Err(SourceError::Gone),
        (first, Ok(entries)) if known.is_some() => Ok((Scheme::GptLastCopy(first), entries)),
        (first, Ok(entries)) => Ok((Scheme::GptMaybeOld(first), entries)),
        (Damage::Unread(e), Err(_)) | (_, Err(Damage::Unread(e))) => Err(e),
        (first, Err(last)) => Ok((Scheme::GptDamaged { first, last }, Vec::new())),
    }
}

/// One copy of the GPT of @disk, made in sectors of the first of the sizes @sectors with which there is a
/// header at all.
fn gpt_copy(disk: &dyn BlockSource, copy: Copy, sectors: &[usize]) -> Result<GptCopy, Damage> {
    let copies = sectors
        .iter()
        .map(|sector| gpt_copy_of(disk, copy, *sector));
    let mut there = copies.filter(|copy| !matches!(copy, Err(Damage::NoHeader)));
    there.next().unwrap_or(Err(Damage::NoHeader))
}

fn gpt_copy_of(disk: &dyn BlockSource, copy: Copy, sector: usize) -> Result<GptCopy, Damage> {
    let sectors = disk.size() / sector as u64;
    // The MBR, a header and its entries, at the least.
    if sectors < 3 {
        return Err(Damage::NoHeader);
    }
    let place = match copy {
        Copy::First => 1,
        Copy::Last => sectors - 1,
    };
    let mut bytes = vec![0; sector];
    disk.read_at(place * sector as u64, &mut bytes)
        .map_err(Damage::Unread)?;
    if !bytes.starts_with(GPT_MARK) {
        return Err(Damage::NoHeader);
    }
    let header = GptHeader::parse(&bytes).ok_or(Damage::NoHeader)?;
    header.check(&bytes, place)?;
    let entries = header.read_entries(disk, sector).and_then(|table| {
        if crc32(&table) != header.entries_checksum {
            return Err(Damage::EntriesChecksum);
        }
        Ok(gpt_entries(&table, sector))
    });
    Ok(GptCopy {
        sector,
        header,
        entries,
    })
}

/// The fields of a GPT's header that matter here, places in its sectors.
struct GptHeader {
    header_bytes: u32,
    checksum: u32,
    place: u64,
    disk_guid: [u8; 16],
    entries_place: u64,
    entries: u32,
    entry_bytes: u32,
    entries_checksum: u32,
}

impl GptHeader {
    fn parse(sector: &[u8]) -> Option<GptHeader> {
        let header = sector.first_chunk::<GPT_HEADER_BYTES>()?;
        Some(GptHeader {
            header_bytes: le32(header, 12),
            checksum: le32(header, 16),
            place: le64(header, 24),
            disk_guid: *header[56..].first_chunk()?,
            entries_place: le64(header, 72),
            entries: le32(header, 80),
            entry_bytes: le32(header, 84),
            entries_checksum: le32(header, 88),
        })
    }

    /// Whether it is right as the header in @sector, the sector @place of the disk.
    fn check(&self, sector: &[u8], place: u64) -> Result<(), Damage> {
        let stated = usize::try_from(self.header_bytes).ok();
        let header = stated.and_then(|bytes| sector.get(..bytes));
        let Some(header) = header.filter(|header| header.len() >= GPT_HEADER_BYTES) else {
            return Err(Damage::HeaderSize(self.header_bytes));
        };
        let mut header = header.to_vec();
        // Its own checksum counts as zero in it.
        header[16..20].fill(0);
        if crc32(&header) != self.checksum {
            return Err(Damage::HeaderChecksum);
        }
        if self.place != place {
            return Err(Damage::HeaderPlace(self.place));
        }
        Ok(())
    }

    /// Whether it is of the same table as the header @other: the other copy's.
    fn is_of_table(&self, other: &GptHeader) -> bool {
        let table = |header: &GptHeader| {
            (
                header.disk_guid,
                header.entries,
                header.entry_bytes,
                header.entries_checksum,
            )
        };
        table(self) == table(other)
    }

    /// The bytes of its entries, on a disk with a GPT made in sectors of @sector bytes.
    fn read_entries(&self, disk: &dyn BlockSource, sector: usize) -> Result<Vec<u8>, Damage> {
        if self.entry_bytes != GPT_ENTRY_BYTES as u32 {
            return Err(Damage::EntrySize(self.entry_bytes));
        }
        if self.entries > GPT_ENTRIES_MAX as u32 {
            return Err(Damage::TooManyEntries(self.entries));
        }
        let mut table = vec![0; self.entries as usize * GPT_ENTRY_BYTES];
        let at = self.entries_place.checked_mul(sector as u64);
        let is_on_disk = |at: &u64| {
            let end = at.checked_add(table.len() as u64);
            end.is_some_and(|end| end <= disk.size())
        };
        let at = at.filter(is_on_disk).ok_or(Damage::EntriesPlace)?;
        if !table.is_empty() {
            disk.read_at(at, &mut table).map_err(Damage::Unread)?;
        }
        Ok(table)
    }
}

/// The entries in use among those of @table, the entries of a GPT made in sectors of @sector bytes.
fn gpt_entries(table: &[u8], sector: usize) -> Vec<Entry> {
    let (table, _) = table.as_chunks::<GPT_ENTRY_BYTES>();
    let sector = sector as u64;
    let entry = |(number, entry): (u32, &[u8; GPT_ENTRY_BYTES])| {
        let (kind, _) = entry.split_first_chunk::<16>()?;
        let (first, last) = (le64(entry, 32), le64(entry, 40));
        let sectors = last
            .checked_sub(first)
            .map_or(0, |more| more.saturating_add(1));
        (*kind != [0; 16]).then_some(Entry {
            number,
            kind: Kind::Gpt(*kind),
            start: first.saturating_mul(sector),
            bytes: sectors.saturating_mul(sector),
        })
    };
    iter::zip(1.., table).filter_map(entry).collect()
}

/// The checksum of a GPT, CRC-32 as in zlib: not the engine's CRC-32C.
pub fn crc32(bytes: &[u8]) -> u32 {
    /// The polynomial 04C11DB7, its bits in reverse.
    const POLYNOMIAL: u32 = 0xedb8_8320;
    let step = |crc: u32, _| crc >> 1 ^ if crc & 1 != 0 { POLYNOMIAL } else { 0 };
    !bytes
        .iter()
        .fold(!0, |crc, byte| (0..8).fold(crc ^ u32::from(*byte), step))
}

/// The number of 4 bytes, little-endian, at @at, which is inside @bytes.
fn le32<const N: usize>(bytes: &[u8; N], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

/// The number of 8 bytes, as [`le32`].
fn le64<const N: usize>(bytes: &[u8; N], at: usize) -> u64 {
    u64::from(le32(bytes, at)) | u64::from(le32(bytes, at + 4)) << 32
}

#[cfg(test)]
mod tests;
