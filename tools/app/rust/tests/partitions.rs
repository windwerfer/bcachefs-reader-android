// SPDX-License-Identifier: GPL-2.0-only
//! bcachefs in a partition (plan-partitions, P2 and P3): the disks that scripts/make-partitioned-image.py made of the
//! smoke image, as USB sticks of 512- and 4096-byte blocks. Each opens by itself with the right tree, which is that of
//! the smoke image opened as a whole disk; the engine reads nothing outside the partition; and a stick pulled out is
//! gone. Of a stick with several filesystems each is a disk of its own, and all end together. Ignored unless run with `--ignored`, as it needs the images: scripts/host-smoke.sh makes them and runs this
//! with `ABFS_APP_IMAGES` set to their directory.

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use abfs_app::api;
use abfs_app::error::Kind;
use abfs_app::report::Form;
use abfs_app::rows::Value;
use abfs_app::state::{Access, Disk, Failure, Snapshot};
use abfs_block_source::FileSource;
use abfs_block_source::usb::disk::UsbDisk;
use abfs_block_source::usb::scsi::{Command, OP_READ_10};
use abfs_usb_sim::{Event, Fault, SimHandle, UsbSim, When};
use bcachefs_kernel::os::block_source::{Aligned, BlockSource, IoCause, SourceError};

mod disks;

use disks::{images, named};

const TITLE: &str = "abfs-smoke";
const MIB: u64 = 1 << 20;
/// Of a partition what is read before the engine starts.
const LOOKED_AT: u64 = 8192;
/// The most reads before the engine starts: the start, a GPT's two copies, and two of each of 16 partitions.
const LOOKS_MAX: usize = 42;

/// A source that notes what is read of the one below it.
struct Recording {
    below: Arc<dyn BlockSource>,
    reads: Mutex<Vec<Range<u64>>>,
    /// After so many reads each one fails with [`Self::fails_with`].
    gone_after: AtomicUsize,
    fails_with: SourceError,
    /// Whether there was news for Java at the first read after that; it is taken then.
    news_before: OnceLock<bool>,
    /// A read of these fails: bad places on the disk.
    bad: Vec<Range<u64>>,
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
        let number = {
            let mut reads = self.reads.lock().unwrap();
            reads.push(read.clone());
            reads.len()
        };
        if number > self.gone_after.load(Ordering::Relaxed) {
            let take = || api::wait_for_worse(Some(Duration::ZERO));
            self.news_before.get_or_init(take);
            return Err(self.fails_with.clone());
        }
        let is_hit = |bad: &Range<u64>| bad.start < read.end && read.start < bad.end;
        if self.bad.iter().any(is_hit) {
            return Err(SourceError::Io(IoCause::Os(5)));
        }
        self.below.read_at(offset, buf)
    }
}

fn recording(below: Arc<dyn BlockSource>) -> Arc<Recording> {
    failing(below, Vec::new())
}

fn failing(below: Arc<dyn BlockSource>, bad: Vec<Range<u64>>) -> Arc<Recording> {
    Arc::new(Recording {
        fails_with: SourceError::Gone,
        below,
        reads: Mutex::default(),
        gone_after: AtomicUsize::new(usize::MAX),
        news_before: OnceLock::new(),
        bad,
    })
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

/// The image @name below the images.
fn file(name: &str) -> Arc<FileSource> {
    Arc::new(FileSource::open(&images().join(name)).unwrap())
}

/// The tree of the image @name, opened as a whole disk; its size.
fn whole(name: &str) -> (Tree, u64) {
    let image = file(name);
    let size = image.size();
    let root = api::open_source(named(image), "whole".into()).unwrap();
    assert_eq!(api::snapshot().disks[0].partition, None);
    let tree = tree(&root);
    api::close(root).unwrap();
    (tree, size)
}

/// The partitions that did not open, and why.
fn failures(snapshot: &Snapshot) -> Vec<(Option<u32>, String)> {
    let failures = snapshot.failures.iter().map(|failure| match failure {
        Failure::Disk(Disk {
            partition,
            access: Access::CannotOpen(why),
            ..
        }) => (*partition, why.clone()),
        Failure::Other { why, partition, .. } => (*partition, why.clone()),
        Failure::Disk(disk) => panic!("{disk:?}"),
    });
    failures.collect()
}

fn numbers(snapshot: &Snapshot) -> Vec<Option<u32>> {
    snapshot.disks.iter().map(|disk| disk.partition).collect()
}

/// A file of the disk @root, opened.
fn a_file(root: &str) -> api::Opened {
    let rows = api::children(format!("{root}:1:4096"), Some(columns())).unwrap();
    let mut files = rows
        .rows
        .iter()
        .filter(|row| text(&row[1]) == "large-5m.bin");
    api::open(text(&files.next().unwrap()[0]), "r").unwrap()
}

/// Nothing is left of the stick @source, which is free.
fn check_free(source: &Arc<Recording>, what: &str) {
    assert_eq!(api::snapshot().disks, [], "{what}");
    assert_eq!(api::roots(None).unwrap().rows.len(), 0, "{what}");
    assert_eq!(Arc::strong_count(source), 1, "{what}: still held");
}

/// The stick gpt-two: the smoke image, another one, and a copy of the smoke image.
fn check_two(block: u32, wants: [&Tree; 2], size: u64) {
    let what = format!("gpt-two-{block}");
    let (source, handle) = stick("gpt-two", block);
    let first = api::open_source(named(source.clone()), "usb:sim".into()).unwrap();
    let snapshot = api::snapshot();
    assert_eq!(numbers(&snapshot), [Some(1), Some(2)], "{what}");
    assert_eq!(snapshot.disks[0].root_id, first, "{what}");
    let roots: Vec<String> = snapshot.disks.iter().map(|d| d.root_id.clone()).collect();
    for disk in &snapshot.disks {
        assert_eq!((&disk.access, disk.size), (&Access::Open, size), "{what}");
        assert_eq!(disk.remarks, [], "{what}");
    }
    let copy = format!("{first}: a filesystem of this UUID is open already");
    assert_eq!(failures(&snapshot), [(Some(3), copy)], "{what}");
    let summaries = api::roots(Some(vec!["root_id".into(), "summary".into()])).unwrap();
    let place = |number| Value::Str(format!("usb:sim, partition {number}"));
    let rows = [1, 2].map(|n| vec![Value::Str(roots[n - 1].clone()), place(n)]);
    assert_eq!(summaries.rows, rows, "{what}");

    // Each reads its own partition only, also while the other one is read.
    source.reads.lock().unwrap().clear();
    for (at, want) in wants.into_iter().enumerate() {
        assert!(tree(&roots[at]) == *want, "{what}: another tree in {at}");
        let reads = std::mem::take(&mut *source.reads.lock().unwrap());
        let start = MIB + at as u64 * size;
        let is_inside = |read: &Range<u64>| read.start >= start && read.end <= start + size;
        assert!(!reads.is_empty() && reads.iter().all(is_inside), "{what}");
    }
    let files = [0, 1].map(|at| a_file(&roots[at]));
    let mut data = [Vec::new(), Vec::new()];
    while data[0].len() < 1 << 20 {
        for (file, data) in std::iter::zip(&files, &mut data) {
            data.extend(api::read(file.handle, data.len() as u64, 64 << 10).unwrap());
        }
    }
    for (data, want) in std::iter::zip(&data, wants) {
        let whole = want["/large-5m.bin"].as_ref().unwrap();
        assert!(whole.starts_with(data), "{what}: other bytes");
    }

    // One close, by either of them, ends both; what is open of them ends with it.
    api::close(roots[usize::from(block == 4096)].clone()).unwrap();
    check_free(&source, &what);
    // Nor is anything said of the copy that was refused.
    let closed = api::snapshot();
    assert_eq!(closed.failures, [], "{what}");
    assert!(!closed.text().contains("Last failure"), "{what}");
    for file in &files {
        let e = api::read(file.handle, 0, 1).unwrap_err();
        assert_eq!(e.kind, Kind::Gone, "{what}: {e}");
    }
    assert_eq!(api::close(first).unwrap_err().kind, Kind::NotFound);

    // Pulled out while a file of the first one is read: both are gone, and the other one is not read for it.
    let first = api::open_source(named(source.clone()), "usb:sim".into()).unwrap();
    let files = [0, 1].map(|at| a_file(&roots[at]));
    let is_read_10 = |c: &&Command| matches!(c, Command::Read10 { .. });
    let next = handle.commands().iter().filter(is_read_10).count();
    handle.schedule(When::Op(OP_READ_10, next as u64), Fault::Gone);
    api::read(files[0].handle, 0, 4096).expect_err("pulled out");
    let commands = handle.commands().len();
    let disks = api::snapshot().disks;
    assert_eq!(disks.len(), 2, "{what}");
    let is_gone = |disk: &Disk| matches!(disk.access, Access::Gone(_));
    assert!(disks.iter().all(is_gone), "{what}: {disks:?}");
    assert_eq!(api::roots(None).unwrap().rows.len(), 0, "{what}");
    let e = api::read(files[1].handle, 0, 4096).expect_err("pulled out");
    assert_eq!(e.kind, Kind::Gone, "{what}: {e}");
    assert_eq!(handle.commands().len(), commands, "{what}: asked again");
    api::close(first).unwrap();
    check_free(&source, &what);
    let is_wrong = |e: &Event| matches!(e, Event::Refused(_) | Event::OutOfStep);
    assert!(!handle.events().iter().any(is_wrong), "{what}");
    println!("partitions: {what}: ok: two disks and a copy");
}

/// Pulled out at each read of the open of the second filesystem and of the third: none stays open.
fn check_pulled_in_the_open(block: u32) {
    let below: Arc<dyn BlockSource> = file(&format!("partitions/gpt-two-{block}.img"));
    let open = |source: &Arc<Recording>| {
        let dev = named(source.clone());
        api::open_source(dev, "usb:pulled".into())
    };
    let source = recording(below.clone());
    let root = open(&source).unwrap();
    let reads = source.reads.lock().unwrap().clone();
    api::close(root).unwrap();
    let size = (below.size() - 2 * MIB) / 3;
    let is_in =
        |n: u64| move |r: &Range<u64>| (MIB + n * size..MIB + (n + 1) * size).contains(&r.start);
    let last_of_first = reads.iter().rposition(is_in(0)).unwrap();
    let last = reads.iter().rposition(is_in(2)).unwrap();
    assert!(last > last_of_first + 2, "{reads:?}");
    for after in last_of_first + 1..=last {
        let source = recording(below.clone());
        source.gone_after.store(after, Ordering::Relaxed);
        let what = format!("gone after {after} reads");
        let e = open(&source).expect_err(&what);
        assert_eq!(e.kind, Kind::Gone, "{what}: {e}");
        check_free(&source, &what);
        let failures = failures(&api::snapshot());
        assert_eq!(failures.len(), 1, "{what}: {failures:?}");
        // The first root was told, and then that it goes.
        assert_eq!(source.news_before.get(), Some(&true), "{what}");
        assert!(api::wait_for_worse(Some(Duration::ZERO)), "{what}");
    }
    println!(
        "partitions: pulled-{block}: ok: {} places in the open of the second and the third",
        last - last_of_first
    );
}

/// The stick times out at the reads of the open of the second filesystem: the first one stays open, the copy behind
/// it is not tried.
fn check_late_in_the_open(block: u32) {
    let below: Arc<dyn BlockSource> = file(&format!("partitions/gpt-two-{block}.img"));
    let open = |source: &Arc<Recording>| {
        let dev = named(source.clone());
        api::open_source(dev, "usb:late".into())
    };
    let source = recording(below.clone());
    let root = open(&source).unwrap();
    let reads = source.reads.lock().unwrap().clone();
    api::close(root).unwrap();
    let size = (below.size() - 2 * MIB) / 3;
    let third = MIB + 2 * size;
    let last_of = |end: u64| reads.iter().rposition(|r| r.start < end && r.start >= MIB);
    let first = reads
        .iter()
        .rposition(|r| (MIB..MIB + size).contains(&r.start))
        .unwrap();
    let second = last_of(third).unwrap();
    assert!(second > first + 2, "{reads:?}");
    // The first of its reads and one in the middle; without the very last one it opens.
    for after in [first + 1, (first + second) / 2] {
        let mut source = recording(below.clone());
        let late = Arc::get_mut(&mut source).unwrap();
        late.fails_with = SourceError::Timeout;
        late.gone_after.store(after, Ordering::Relaxed);
        let what = format!("late after {after} reads");
        let root = open(&source).expect(&what);
        let snapshot = api::snapshot();
        assert_eq!(numbers(&snapshot), [Some(1)], "{what}");
        assert_eq!(snapshot.disks[0].access, Access::Open, "{what}");
        let failures = failures(&snapshot);
        assert_eq!(failures.len(), 1, "{what}: {failures:?}");
        assert_eq!(failures[0].0, Some(2), "{what}: {failures:?}");
        let says = "Partition 3 was not tried, because the stick did not answer in time.";
        let text = snapshot.text();
        assert_eq!(text.matches(says).count(), 1, "{what}: {text}");
        let is_behind = |read: &Range<u64>| (third..third + size).contains(&read.start);
        assert!(
            !source.reads.lock().unwrap()[after..].iter().any(is_behind),
            "{what}"
        );
        // It answers again.
        source.gone_after.store(usize::MAX, Ordering::Relaxed);
        api::read(a_file(&root).handle, 0, 4096).expect(&what);
        api::close(root).unwrap();
        check_free(&source, &what);
    }
    println!("partitions: late-{block}: ok: the first stays open, the third is not tried");
}

/// Five filesystems on one stick, of which four are tried: that there is a fifth is said once, also if none opens.
fn check_five(block: u32) {
    let below: Arc<dyn BlockSource> = file(&format!("partitions/gpt-five-{block}.img"));
    let size = (below.size() - 2 * MIB) / 5;
    let says = "Partition 5 has bcachefs too. This version opens only the first 4 on a stick.";
    let source = recording(below.clone());
    let root = api::open_source(named(source.clone()), "usb:five".into()).unwrap();
    let snapshot = api::snapshot();
    assert_eq!(numbers(&snapshot), [Some(1), Some(2)]);
    let copies: Vec<_> = failures(&snapshot)
        .into_iter()
        .map(|(number, _)| number)
        .collect();
    assert_eq!(copies, [Some(3), Some(4)]);
    let said = snapshot.disks.iter().map(|disk| disk.remarks.len());
    assert_eq!(said.collect::<Vec<_>>(), [1, 0]);
    assert_eq!(snapshot.text().matches(says).count(), 1);
    api::close(root).unwrap();
    check_free(&source, "five");
    // With and without a superblock that can be read.
    for from in [LOOKED_AT, MIB] {
        let start = |number: u64| MIB + number * size;
        let bad = (0..4).map(|number| start(number) + from..start(number + 1));
        let source = failing(below.clone(), bad.collect());
        api::open_source(named(source.clone()), "usb:five".into()).expect_err("four are bad");
        let snapshot = api::snapshot();
        assert_eq!(failures(&snapshot).len(), 4, "{from}");
        let text = snapshot.text();
        assert_eq!(text.matches(says).count(), 1, "{from}: {text}");
        check_free(&source, "four of five");
    }
    println!("partitions: gpt-five-{block}: ok: the fifth is named, also if none opens");
}

/// A bad place in the first filesystem, at its superblocks or behind them, keeps the second one from nothing.
fn check_damaged_first(block: u32, want: &Tree, size: u64) {
    let below: Arc<dyn BlockSource> = file(&format!("partitions/gpt-two-{block}.img"));
    for from in [LOOKED_AT, MIB] {
        let bad = std::iter::once(MIB + from..MIB + size);
        let source = failing(below.clone(), bad.collect());
        let root = api::open_source(named(source.clone()), "usb:damaged".into()).unwrap();
        let snapshot = api::snapshot();
        // The copy of the first one is open now.
        assert_eq!(numbers(&snapshot), [Some(2), Some(3)], "{from}");
        let failures = failures(&snapshot);
        assert_eq!(failures.len(), 1, "{from}: {failures:?}");
        assert_eq!(failures[0].0, Some(1), "{from}: {failures:?}");
        assert!(tree(&root) == *want, "{from}: another tree");
        // Its failure is told as long as the others are open, whatever another stick does.
        let other = named(file("smoke/smoke.img"));
        api::open_source(other, "usb:other".into()).expect_err("open already");
        assert_eq!(api::snapshot().failures.len(), 2, "{from}");
        api::close(root).unwrap();
        check_free(&source, "damaged");
    }
    println!("partitions: damaged-{block}: ok: the first does not open, the others do");
}

/// The second one is encrypted: it is there, locked, and the first one opens.
fn check_locked(block: u32, want: &Tree) {
    let (source, _) = stick("gpt-locked", block);
    let root = api::open_source(named(source.clone()), "usb:locked".into()).unwrap();
    let snapshot = api::snapshot();
    let access: Vec<_> = snapshot.disks.iter().map(|d| d.access.clone()).collect();
    assert_eq!(access, [Access::Open, Access::Locked]);
    assert_eq!(failures(&snapshot).len(), 1, "the copy");
    assert!(tree(&root) == *want, "another tree");
    api::close(root).unwrap();
    check_free(&source, "locked");
    println!("partitions: gpt-locked-{block}: ok: the first is open, the second locked");
}

#[test]
#[ignore = "needs the images of scripts/make-partitioned-image.py; scripts/host-smoke.sh runs it"]
fn a_bcachefs_in_a_partition_opens_as_on_a_whole_disk() {
    let (want, size) = whole("smoke/smoke.img");
    assert!(want.len() > 10, "{:?}", want.keys());

    check("gpt-one", (2, 2 * MIB, size), &want);
    check("mbr-one", (1, MIB, size), &want);
    check("mbr-old-super", (1, MIB, size), &want);

    let (second, second_size) = whole("partitions/compressed/compressed.img");
    assert!(second != want && second_size == size);
    assert!(second == whole("compressed/compressed.img").0);
    for block in [512, 4096] {
        check_two(block, [&want, &second], size);
        check_pulled_in_the_open(block);
        check_late_in_the_open(block);
        check_five(block);
        check_damaged_first(block, &second, size);
        check_locked(block, &want);
    }
    println!("partitions: passed");
}
