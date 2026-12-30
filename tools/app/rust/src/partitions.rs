// SPDX-License-Identifier: GPL-2.0-only
//! A disk with a partition table: what is in its partitions, which of them are opened, and what is said of the others
//! (docs/agents/plan-partitions.md, sections 1 to 3). A partition is known as bcachefs's by the marks in it, whatever
//! type the table gives it; the type says who else may have the disk.

use std::ffi::CString;
use std::sync::Arc;

use abfs_block_source::Window;
use abfs_block_source::table::{
    self, Age, Damage, EXTENDED, Entry, Kind as Type, LOOKED_INTO_MAX, Scheme, Table, Wrong,
};
use abfs_fs_read::NamedSource;
use abfs_ui::texts;
use bcachefs_kernel::os::block_source::{BlockSource, SourceError};

use crate::error::{AppError, Kind, source_kind};
use crate::foreign::{self, Foreign, Start};
use crate::id::uuid_text;
use crate::registry::Refused;

/// MBR entries of the types that Android opens (vold's `Disk::readPartitions`), whatever is in them.
const ANDROIDS_MBR: [u8; 5] = [0x06, 0x07, 0x0b, 0x0c, 0x0e];
/// The only type of a GPT that it opens on a USB disk: basic data, ebd0a0a2-b9e5-4433-87c0-68b6b72699c7.
pub(crate) const BASIC_DATA: [u8; 16] = [
    0xa2, 0xa0, 0xd0, 0xeb, 0xe5, 0xb9, 0x33, 0x44, 0x87, 0xc0, 0x68, 0xb6, 0xb7, 0x26, 0x99, 0xc7,
];
/// The types of EFI's system partition, in an MBR and in a GPT, there c12a7328-f81f-11d2-ba4b-00a0c93ec93b: macOS puts
/// one, with FAT, on every disk, and Android does not open it.
const EFI_MBR: u8 = 0xef;
pub(crate) const EFI_SYSTEM: [u8; 16] = [
    0x28, 0x73, 0x2a, 0xc1, 0x1f, 0xf8, 0xd2, 0x11, 0xba, 0x4b, 0x00, 0xa0, 0xc9, 0x3e, 0xc9, 0x3b,
];

/// The most filesystems of one disk that are opened: each may keep up to 64 MiB of its journal in memory
/// (`WHOLE_JOURNAL_MAX` in tools/fs-read), beside what the engine keeps of its index.
pub(crate) const OPENED_MAX: usize = 4;

/// What a partition holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Content {
    Bcachefs,
    Foreign(Foreign),
    /// It has no mark that is known.
    NotKnown,
    /// Its start could not be read.
    Unread,
    /// It is an extended one, or does not start on the disk.
    NotLookedAt,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Part {
    entry: Entry,
    wrong: Vec<Wrong>,
    content: Content,
}

impl Part {
    /// @entry of @disk, of which @wrong is known. An error is one of the whole disk.
    fn look(disk: &dyn BlockSource, entry: Entry, wrong: Vec<Wrong>) -> Result<Part, SourceError> {
        let is_extended = matches!(entry.kind, Type::Mbr(kind) if EXTENDED.contains(&kind));
        let left = disk.size().checked_sub(entry.start);
        let content = match left.filter(|left| *left > 0 && !is_extended) {
            None => Content::NotLookedAt,
            Some(left) => match foreign::content(disk, entry.start, left.min(entry.bytes)) {
                Err(SourceError::Io(_)) => Content::Unread,
                content => content?,
            },
        };
        Ok(Part {
            entry,
            wrong,
            content,
        })
    }

    /// Whether Android takes a partition of its type.
    fn has_androids_type(&self) -> bool {
        match self.entry.kind {
            Type::Mbr(kind) => ANDROIDS_MBR.contains(&kind),
            Type::Gpt(kind) => kind == BASIC_DATA,
        }
    }

    fn is_efis(&self) -> bool {
        matches!(self.entry.kind, Type::Mbr(EFI_MBR) | Type::Gpt(EFI_SYSTEM))
    }

    /// Whether every Android opens it.
    fn is_androids(&self) -> bool {
        self.has_androids_type()
            && matches!(self.content, Content::Foreign(foreign) if foreign.is_androids())
    }

    /// Whether some Androids open it, or what is in it could not be read.
    fn may_be_androids(&self) -> bool {
        let may_be = matches!(
            self.content,
            Content::Foreign(Foreign::Ntfs) | Content::Unread
        );
        self.is_androids() || self.has_androids_type() && may_be
    }

    fn has_bcachefs(&self) -> bool {
        self.content == Content::Bcachefs
    }

    /// Its line in the report: no name of it, and no identifier of its own.
    fn line(&self) -> String {
        let kind = match self.entry.kind {
            Type::Mbr(kind) => format!("{kind:#04x}"),
            Type::Gpt(kind) => guid_text(kind),
        };
        let content = match self.content {
            Content::Bcachefs => "bcachefs",
            Content::Foreign(foreign) => foreign.name(),
            Content::NotKnown => "not known",
            Content::Unread => "could not be read",
            Content::NotLookedAt => "not looked at",
        };
        let wrong = self.wrong.iter().map(|wrong| match wrong {
            Wrong::PastTheDisk => "; not all on the disk",
            Wrong::NotWholeBlocks => "; not whole blocks",
            Wrong::Overlaps => "; overlaps another one",
            Wrong::Extended => "; extended",
        });
        format!(
            "partition {}: type {kind}, start {}, {} bytes, in it: {content}{}",
            self.entry.number,
            self.entry.start,
            self.entry.bytes,
            wrong.collect::<String>()
        )
    }
}

/// The GUID that is @bytes in a GPT as it is usually written: its first three numbers are little-endian there.
fn guid_text(mut bytes: [u8; 16]) -> String {
    for number in [0..4, 4..6, 6..8] {
        bytes[number].reverse();
    }
    uuid_text(&bytes)
}

/// Why no partition is opened, though there is one with bcachefs of which nothing is wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Held {
    /// Android may be using something else on the disk: its own list of disks could not be asked. @is_older: what would
    /// be opened is a bcachefs on the whole disk, not a partition.
    ForAndroid { is_older: bool },
    /// The table may be older than the bcachefs on the whole disk.
    ByTheWholeDisk,
}

/// What of a disk with a table is opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Opened {
    /// The first [`OPENED_MAX`] of [`Layout::usable`].
    Partitions,
    /// A bcachefs on the whole disk, from before it got the table.
    Whole,
}

/// Something about a disk's partitions that the user is told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Remark {
    pub text: String,
    /// Whether it is about what was opened, not only about what was not.
    pub is_warning: bool,
}

impl Remark {
    pub(crate) fn new(text: impl Into<String>) -> Remark {
        Remark {
            text: text.into(),
            is_warning: false,
        }
    }

    fn warning(text: impl Into<String>) -> Remark {
        Remark {
            is_warning: true,
            ..Remark::new(text)
        }
    }
}

/// The partitions of a disk, as far as they were looked at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Layout {
    scheme: Scheme,
    age: Age,
    parts: Vec<Part>,
    left_out: usize,
    held: Option<Held>,
}

impl Layout {
    /// The partitions in the table of @disk, which begins with @start. An error is one of the whole disk.
    fn read(disk: &dyn BlockSource, start: &Start) -> Result<Option<Layout>, SourceError> {
        let Some(table) = Table::read(disk)? else {
            return Ok(None);
        };
        let (age, partitions) = table.partitions();
        let mut entries: Vec<(Entry, Vec<Wrong>)> = partitions
            .iter()
            .map(|partition| (partition.entry, partition.wrong.clone()))
            .collect();
        if !is_trusted(&table.scheme) {
            let unchecked = table::gpt_entries_unchecked(disk, start.bytes())?;
            let is_partition = |entry: &Entry| entry.start != 0 && entry.bytes != 0;
            let unchecked = unchecked.into_iter().filter(is_partition);
            entries.extend(unchecked.take(LOOKED_INTO_MAX).map(|e| (e, Vec::new())));
        }
        let parts = entries.into_iter();
        let parts = parts.map(|(entry, wrong)| Part::look(disk, entry, wrong));
        Ok(Some(Layout {
            age,
            parts: parts.collect::<Result<_, _>>()?,
            left_out: table.left_out,
            scheme: table.scheme,
            held: None,
        }))
    }

    /// Those that may be opened: with bcachefs, and with nothing wrong with them or the table.
    fn usable(&self) -> impl Iterator<Item = &Part> {
        let is_trusted = is_trusted(&self.scheme);
        let is_usable = move |part: &&Part| is_trusted && part.wrong.is_empty();
        self.parts
            .iter()
            .filter(is_usable)
            .filter(|p| p.has_bcachefs())
    }

    /// The filesystems in it, each once, without that of EFI's partition: it holds no files of the user's.
    pub(crate) fn filesystems(&self) -> Vec<Foreign> {
        let mut all = Vec::new();
        for part in self.parts.iter().filter(|part| !part.is_efis()) {
            if let Content::Foreign(foreign) = part.content
                && !all.contains(&foreign)
            {
                all.push(foreign);
            }
        }
        all
    }

    /// Whether every Android opens such a disk itself.
    pub(crate) fn is_androids(&self) -> bool {
        self.parts.iter().any(Part::is_androids)
    }

    /// Whether some Android may open it, or not all is known that it may open.
    fn may_be_androids(&self) -> bool {
        self.left_out > 0
            || !is_trusted(&self.scheme)
            || self
                .parts
                .iter()
                .any(|part| part.may_be_androids() || part.wrong.contains(&Wrong::Extended))
    }

    pub(crate) fn is_held(&self) -> bool {
        self.held.is_some()
    }

    pub(crate) fn is_held_for_android(&self) -> bool {
        matches!(self.held, Some(Held::ForAndroid { .. }))
    }

    pub(crate) fn has_bcachefs(&self) -> bool {
        self.parts.iter().any(Part::has_bcachefs)
    }

    /// The numbers of the partitions of which @is.
    fn numbers(&self, is: impl Fn(&Part) -> bool) -> Vec<u32> {
        let parts = self.parts.iter().filter(|part| is(part));
        parts.map(|part| part.entry.number).collect()
    }

    /// What the user is told of the table and of the partitions that were not opened. @opened: what was, if anything.
    pub(crate) fn remarks(&self, opened: Option<Opened>) -> Vec<Remark> {
        let mut all = Vec::new();
        if opened == Some(Opened::Whole) {
            all.push(Remark::warning(texts::TABLE_IS_NEWER));
        }
        match &self.scheme {
            Scheme::Mbr | Scheme::Gpt | Scheme::GptLastCopy(_) => {}
            Scheme::GptMaybeOld(_) if opened == Some(Opened::Whole) => {
                all.push(Remark::new(texts::TABLE_START_DAMAGED));
            }
            Scheme::GptMaybeOld(_) => all.push(Remark::warning(texts::TABLE_MAYBE_OLD)),
            Scheme::GptUnsupported(_) => all.push(Remark::new(texts::TABLE_NOT_SUPPORTED)),
            Scheme::GptDamaged { .. } => all.push(Remark::new(texts::TABLE_DAMAGED)),
        }
        let held: &[&str] = match self.held {
            None => &[],
            Some(Held::ForAndroid { is_older: false }) => &[texts::HELD_FOR_ANDROID],
            Some(Held::ForAndroid { is_older: true }) => {
                &[texts::OLDER_NOT_OPENED, texts::HELD_FOR_ANDROID]
            }
            Some(Held::ByTheWholeDisk) => &[texts::HELD_BY_THE_WHOLE_DISK],
        };
        all.extend(held.iter().map(|text| Remark::new(*text)));
        if opened == Some(Opened::Partitions) {
            let others = self.usable().skip(OPENED_MAX);
            let others: Vec<u32> = others.map(|part| part.entry.number).collect();
            all.extend(texts::others_with_bcachefs(&others, OPENED_MAX).map(Remark::new));
        }
        let wrong = |wrong| self.numbers(|part| part.wrong.contains(&wrong));
        let texts = [
            texts::partitions_past_the_stick(&wrong(Wrong::PastTheDisk)),
            texts::partitions_not_whole_blocks(&wrong(Wrong::NotWholeBlocks)),
            texts::partitions_overlap(&wrong(Wrong::Overlaps)),
            texts::partitions_unread(&self.numbers(|part| part.content == Content::Unread)),
            (!wrong(Wrong::Extended).is_empty()).then(|| texts::PARTITION_EXTENDED.to_string()),
            (self.left_out > 0).then(|| texts::too_many_partitions(LOOKED_INTO_MAX)),
        ];
        all.extend(texts.into_iter().flatten().map(Remark::new));
        all
    }

    /// Its lines in the report.
    pub(crate) fn lines(&self) -> Vec<String> {
        let table = match &self.scheme {
            Scheme::Mbr => "MBR".to_string(),
            Scheme::Gpt => "GPT, its first copy used".to_string(),
            Scheme::GptLastCopy(first) => format!(
                "GPT, the copy at the end of the disk used; the first: {}",
                damage_text(first)
            ),
            Scheme::GptMaybeOld(first) => format!(
                "GPT, the copy at the end of the disk used, which may be old; the first: {}",
                damage_text(first)
            ),
            Scheme::GptUnsupported(why) => format!("GPT, not supported: {}", damage_text(why)),
            Scheme::GptDamaged { first, last } => format!(
                "GPT, damaged; the first copy: {}; the one at the end of the disk: {}",
                damage_text(first),
                damage_text(last)
            ),
        };
        let mut lines = vec![table];
        lines.extend(self.parts.iter().map(Part::line));
        if self.left_out > 0 {
            lines.push(format!("{} more partitions, not looked at", self.left_out));
        }
        lines
    }
}

/// Whether partitions are opened from a table of @scheme.
fn is_trusted(scheme: &Scheme) -> bool {
    !matches!(
        scheme,
        Scheme::GptDamaged { .. } | Scheme::GptUnsupported(_)
    )
}

fn damage_text(damage: &Damage) -> String {
    match damage {
        Damage::NoHeader => "no header".into(),
        Damage::HeaderSize(size) => format!("a header of {size} bytes"),
        Damage::HeaderChecksum => "the header's checksum is wrong".into(),
        Damage::HeaderPlace(place) => format!("a header of the sector {place}"),
        Damage::EntrySize(size) => format!("entries of {size} bytes"),
        Damage::TooManyEntries(entries) => format!("{entries} entries"),
        Damage::EntriesPlace => "its entries are not on the disk".into(),
        Damage::EntriesChecksum => "the checksum of its entries is wrong".into(),
        Damage::AnotherTable => "of another table".into(),
        Damage::Unread(e) => format!("could not be read: {e}"),
    }
}

/// Where a filesystem is, as it is shown.
#[derive(Debug, Clone, Default)]
pub struct Place {
    /// The disk.
    pub device: String,
    /// The number of the partition; None: the whole disk.
    pub partition: Option<u32>,
    pub remarks: Vec<Remark>,
}

impl Place {
    /// @device, and the partition @partition if it is not all of it.
    pub(crate) fn text_of(device: &str, partition: Option<u32>) -> String {
        partition.map_or_else(
            || device.to_string(),
            |number| texts::on_partition(device, number),
        )
    }

    pub(crate) fn text(&self) -> String {
        Place::text_of(&self.device, self.partition)
    }
}

/// What of a disk is to be opened.
pub(crate) enum Chosen {
    /// All of it, and its partitions if it has a table.
    Whole(NamedSource, Place, Option<Layout>),
    /// Of each of these partitions its own source, which knows nothing of the others. Each place has all remarks.
    Partitions(Vec<(NamedSource, Place)>),
}

/// A disk whose partition table was looked at, before anything on it is opened.
pub(crate) struct Looked {
    /// The start of the disk and its partitions, if it has a table.
    table: Option<(Start, Layout)>,
    is_start_unread: bool,
}

impl Looked {
    /// The disk @source, named @device: at most a read of its start, those of the table and two of each partition.
    pub(crate) fn at(source: &dyn BlockSource, device: &str) -> Result<Looked, Refused> {
        let (start, is_start_unread) = match Start::read_with_table(source) {
            Ok(start) => (start, false),
            // It may be bcachefs all the same, which has nothing in the first sector.
            Err(SourceError::Io(_)) => (None, true),
            Err(e) => return Err(foreign::unread(device, "the start of the disk", &e)),
        };
        let table = match start {
            None => None,
            Some(start) => Layout::read(source, &start)
                .map_err(|e| foreign::unread(device, "the partition table", &e))?
                .map(|layout| (start, layout)),
        };
        Ok(Looked {
            table,
            is_start_unread,
        })
    }

    /// The lines of its table in the report; none if it has no table.
    pub(crate) fn lines(&self) -> Vec<String> {
        let layout = self.table.as_ref().map(|(_, layout)| layout.lines());
        layout.unwrap_or_default()
    }

    /// What of the disk @dev, named @device, is to be opened: the partitions that have bcachefs, at most [`OPENED_MAX`],
    /// or else all of it. A partition with bcachefs that cannot be opened is newer than a bcachefs on the whole disk, as
    /// making that empties the first sector, where the table is: so that is not opened instead. @is_free: Android has said that
    /// it has no use for the disk; else anything on it that Android may be using speaks against opening it.
    pub(crate) fn choose(
        self,
        dev: NamedSource,
        device: &str,
        is_free: bool,
    ) -> Result<Chosen, Refused> {
        let Some((start, mut layout)) = self.table else {
            let unread = self.is_start_unread;
            let remark = unread.then(|| Remark::warning(texts::START_UNREAD));
            let place = Place {
                device: device.to_string(),
                partition: None,
                remarks: remark.into_iter().collect(),
            };
            return Ok(Chosen::Whole(dev, place, None));
        };
        let source = &dev.source;
        let entries: Vec<Entry> = layout.usable().map(|part| part.entry).collect();
        let is_older = entries.is_empty() && !layout.has_bcachefs() && start.has_mark();
        if (!entries.is_empty() || is_older)
            && !is_free
            && (layout.may_be_androids() || start.is_androids_or_ntfs())
        {
            layout.held = Some(Held::ForAndroid { is_older });
        } else if !entries.is_empty() && layout.age == Age::MaybeOld && start.has_superblock() {
            layout.held = Some(Held::ByTheWholeDisk);
        }
        if layout.held.is_some() || entries.is_empty() && layout.has_bcachefs() {
            let layout = Some(layout);
            return Err(foreign::what_is_there(&**source, device, start, layout));
        }
        if entries.is_empty() {
            let is_unread = |part: &Part| part.wrong.is_empty() && part.content == Content::Unread;
            if let Some(number) = layout.numbers(is_unread).first() {
                let error = format!("{device}: the start of partition {number} could not be read");
                return Err(AppError::new(Kind::Io, error).into());
            }
            if !is_free && start.is_cut() {
                let error = format!("{device}: the start of the disk could not be read");
                return Err(AppError::new(Kind::Io, error).into());
            }
            let place = Place {
                device: device.to_string(),
                partition: None,
                remarks: layout.remarks(Some(Opened::Whole)),
            };
            return Ok(Chosen::Whole(dev, place, Some(layout)));
        }
        let remarks = layout.remarks(Some(Opened::Partitions));
        let chosen = entries.iter().take(OPENED_MAX).map(|entry| {
            let place = Place {
                device: device.to_string(),
                partition: Some(entry.number),
                remarks: remarks.clone(),
            };
            Ok((window(source, entry, &place)?, place))
        });
        let chosen = chosen.collect::<Result<_, AppError>>()?;
        Ok(Chosen::Partitions(chosen))
    }
}

/// The partition @entry of @disk, which is shown as @place, as a source of its own.
fn window(
    disk: &Arc<dyn BlockSource>,
    entry: &Entry,
    place: &Place,
) -> Result<NamedSource, AppError> {
    let name = place.text();
    let error = |e: &dyn std::fmt::Display, kind| AppError::new(kind, format!("{name}: {e}"));
    let window = Window::new(Arc::clone(disk), entry.start, entry.bytes)
        .map_err(|e| error(&e, source_kind(&e)))?;
    Ok(NamedSource {
        name: CString::new(name.as_str()).map_err(|e| error(&e, Kind::Unsupported))?,
        source: Arc::new(window),
    })
}

#[cfg(test)]
mod tests;
