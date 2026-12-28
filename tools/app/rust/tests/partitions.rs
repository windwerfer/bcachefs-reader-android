// SPDX-License-Identifier: GPL-2.0-only
//! bcachefs in a partition (plan-partitions, P2): the disks that scripts/make-partitioned-image.py made of the smoke
//! image, as USB sticks of 512- and 4096-byte blocks. Each opens by itself with the right tree, which is that of the
//! smoke image opened as a whole disk; the engine reads nothing outside the partition; and a stick pulled out is
//! gone. Ignored unless run with `--ignored`, as it needs the images: scripts/host-smoke.sh makes them and runs this
//! with `ABFS_APP_IMAGES` set to their directory.

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::{Arc, Mutex};

use abfs_app::api;
use abfs_app::error::Kind;
use abfs_app::report::Form;
use abfs_app::rows::Value;
use abfs_app::state::Access;
use abfs_block_source::FileSource;
use abfs_block_source::usb::disk::UsbDisk;
use abfs_block_source::usb::scsi::{Command, OP_READ_10};
use abfs_usb_sim::{Event, Fault, SimHandle, UsbSim, When};
use bcachefs_kernel::os::block_source::{Aligned, BlockSource, SourceError};

mod disks;

use disks::{images, named};

const TITLE: &str = "abfs-smoke";
const MIB: u64 = 1 << 20;
/// The most reads before the engine starts: the start, a GPT's two copies, and two of each of 16 partitions.
const LOOKS_MAX: usize = 42;

/// A source that notes what is read of the one below it.
struct Recording {
    below: Arc<dyn BlockSource>,
    reads: Mutex<Vec<Range<u64>>>,
}

impl BlockSource for Recording {
    fn size(&self) -> u64 {
        self.below.size()
    }

    fn logical_block_size(&self) -> u32 {
        self.below.logical_block_size()
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), SourceError> {
        let read = offset..offset + buf.len() as u64;
        self.reads.lock().unwrap().push(read);
        self.below.read_at(offset, buf)
    }
}

fn recording(below: Arc<dyn BlockSource>) -> Arc<Recording> {
    let reads = Mutex::default();
    Arc::new(Recording { below, reads })
}

fn stick(kind: &str, block: u32) -> (Arc<Recording>, SimHandle) {
    let image = images().join(format!("partitions/{kind}-{block}.img"));
    let sim = UsbSim::open(&image, block).unwrap();
    let handle = sim.handle();
    let disk = Aligned::new(UsbDisk::open(sim, "usb:sim").unwrap()).unwrap();
    (recording(Arc::new(disk)), handle)
}

fn columns() -> Vec<String> {
    ["document_id", "_display_name", "mime_type"]
        .map(String::from)
        .to_vec()
}

fn text(value: &Value) -> String {
    match value {
        Value::Str(text) => text.clone(),
        other => panic!("{other:?}"),
    }
}

/// What a folder or file is: None for a folder, else its bytes; by its path.
type Tree = BTreeMap<String, Option<Vec<u8>>>;

/// Each document below the root @root.
fn tree(root: &str) -> Tree {
    let mut all = BTreeMap::new();
    let mut todo = vec![(format!("{root}:1:4096"), String::new())];
    while let Some((dir, path)) = todo.pop() {
        let children = api::children(dir, Some(columns())).unwrap();
        for row in &children.rows {
            let (id, path) = (text(&row[0]), format!("{path}/{}", text(&row[1])));
            if text(&row[2]) == abfs_app::mime::DIR {
                todo.push((id, path.clone()));
                assert_eq!(all.insert(path, None), None);
                continue;
            }
            let file = api::open(id, "r").unwrap();
            let mut data = Vec::new();
            while (data.len() as u64) < file.size {
                let piece = api::read(file.handle, data.len() as u64, 128 << 10).unwrap();
                assert!(!piece.is_empty(), "{path}");
                data.extend(piece);
            }
            api::release(file.handle).unwrap();
            assert_eq!(all.insert(path, Some(data)), None);
        }
    }
    all
}

/// The disk of @kind opens with @want in the partition @number, which begins at @start and has @size bytes.
fn check(kind: &str, (number, start, size): (u32, u64, u64), want: &Tree) {
    for block in [512, 4096] {
        let (source, handle) = stick(kind, block);
        let root = api::open_source(named(source.clone()), "usb:sim".into()).unwrap();
        let snapshot = api::snapshot();
        let [disk] = snapshot.disks.as_slice() else {
            panic!("{kind}: {:?}", snapshot.disks);
        };
        assert_eq!((disk.title.as_str(), disk.size), (TITLE, size), "{kind}");
        assert_eq!(
            (disk.device.as_str(), disk.partition),
            ("usb:sim", Some(number))
        );
        assert_eq!(disk.remarks, [], "{kind}");
        let summary = api::roots(Some(vec!["summary".into()])).unwrap();
        let place = Value::Str(format!("usb:sim, partition {number}"));
        assert_eq!(summary.rows, [[place]], "{kind}");
        let line = format!(", start {start}, {size} bytes, in it: bcachefs");
        let report = api::report(Form::Default);
        assert!(report.contains(&line), "{kind}: {report}");

        assert!(
            tree(&root) == *want,
            "{kind}, blocks of {block}: another tree"
        );
        let reads = source.reads.lock().unwrap().clone();
        let is_inside = |read: &Range<u64>| read.start >= start && read.end <= start + size;
        // Only the look at the table is outside, and that is over before the engine begins.
        let looks = reads.iter().rposition(|read| !is_inside(read)).unwrap() + 1;
        assert!(
            looks <= LOOKS_MAX,
            "{kind}: {looks} of {}: {reads:?}",
            reads.len()
        );
        assert!(reads.len() > 2 * LOOKS_MAX, "{kind}: the tree was read");

        let listed = api::children(format!("{root}:1:4096"), Some(columns())).unwrap();
        let large = Value::Str("large-5m.bin".into());
        let row = listed.rows.iter().find(|row| row[1] == large).unwrap();
        let file = api::open(text(&row[0]), "r").unwrap();
        let is_read_10 = |c: &&Command| matches!(c, Command::Read10 { .. });
        let next = handle.commands().iter().filter(is_read_10).count();
        handle.schedule(When::Op(OP_READ_10, next as u64), Fault::Gone);
        let e = api::read(file.handle, 0, 4096).expect_err("pulled out");
        assert_eq!(e.kind, Kind::Gone, "{kind}: {e}");
        let snapshot = api::snapshot();
        assert!(
            matches!(snapshot.disks[0].access, Access::Gone(_)),
            "{kind}"
        );
        assert_eq!(api::roots(None).unwrap().rows.len(), 0, "{kind}");
        api::close(root).unwrap();
        assert!(
            !handle
                .events()
                .iter()
                .any(|e| matches!(e, Event::Refused(_) | Event::OutOfStep))
        );
        println!(
            "partitions: {kind}-{block}: ok: {} documents, {looks} reads up to the last look",
            want.len()
        );
    }
}

#[test]
#[ignore = "needs the images of scripts/make-partitioned-image.py; scripts/host-smoke.sh runs it"]
fn a_bcachefs_in_a_partition_opens_as_on_a_whole_disk() {
    let image = Arc::new(FileSource::open(&images().join("smoke/smoke.img")).unwrap());
    let size = image.size();
    let root = api::open_source(named(image), "whole".into()).unwrap();
    assert_eq!(api::snapshot().disks[0].partition, None);
    let want = tree(&root);
    api::close(root).unwrap();
    assert!(want.len() > 10, "{:?}", want.keys());

    check("gpt-one", (2, 2 * MIB, size), &want);
    check("mbr-one", (1, MIB, size), &want);
    check("mbr-old-super", (1, MIB, size), &want);
    println!("partitions: passed");
}
