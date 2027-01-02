// SPDX-License-Identifier: GPL-2.0-only
//! From a snapshot to the screen (`screen`), drawn and pressed without a graphics chip
//! (tools/ui-sim). No engine runs.

use abfs_app::api;
use abfs_app::error::{AppError, Kind};
use abfs_app::losses::{Count, Counts, Entry, Listed, Missing, Part, What};
use abfs_app::partitions::Remark;
use abfs_app::rescue::{Offer, Rescue};
use abfs_app::screen::Screen;
use abfs_app::state::{Access, Disk, DiskState, Failure, Snapshot};
use abfs_app::stick::{Card, Known, Reader, Stick};
use abfs_fs_read::{Cause, Doubt, DoubtKind, SubvolInum};
use abfs_ui::egui::{Context, RawInput, Theme, vec2};
use abfs_ui::{Action, PAGE, Warning, texts};
use abfs_ui_sim::{Device, Draw, Frame};

struct Test {
    device: Device,
    screen: Screen,
    snapshot: Snapshot,
    /// The whole list.
    losses: Option<Part>,
    /// How often the list was copied.
    copies: usize,
}

/// One whose clock begins at 0.
fn device() -> Device {
    let font = epaint_default_fonts::UBUNTU_LIGHT;
    Device::new(font, vec2(400.0, 20_000.0), 1.0, Theme::Light)
}

impl Test {
    fn new(snapshot: Snapshot) -> Test {
        Test {
            device: device(),
            screen: Screen::default(),
            snapshot,
            losses: None,
            copies: 0,
        }
    }

    /// @f on the device and what draws on it.
    fn with<T>(&mut self, f: impl FnOnce(&mut Device, &mut Draw<'_>) -> T) -> T {
        let (screen, snapshot) = (&mut self.screen, &self.snapshot);
        let (losses, copies) = (&self.losses, &mut self.copies);
        let mut draw = |ctx: &Context, input: RawInput| {
            screen.frame(ctx, input, 1.0, snapshot, |list, first, most| {
                assert_eq!((list, most), (5, PAGE));
                *copies += 1;
                losses.as_ref().map(|whole| {
                    let first = if first < whole.total { first } else { 0 };
                    let entries = whole.entries.iter().skip(first).take(most);
                    Part {
                        first,
                        entries: entries.cloned().collect(),
                        ..whole.clone()
                    }
                })
            })
        };
        f(&mut self.device, &mut draw)
    }

    fn settle(&mut self) -> Frame {
        self.with(|device, draw| device.settle(draw))
    }

    fn wait(&mut self, seconds: f64) -> Frame {
        self.with(|device, draw| device.wait(seconds, draw))
    }

    fn press(&mut self, name: &str) -> Vec<Action> {
        self.with(|device, draw| device.press(name, draw))
    }
}

fn disk(access: Access, state: DiskState) -> Disk {
    Disk {
        root_id: "id".into(),
        title: "Backup".into(),
        device: "usb:1".into(),
        size: 0,
        access,
        state,
        recorded: false,
        unread: Default::default(),
        cut_off: false,
        partition: None,
        remarks: Vec::new(),
        listed: None,
    }
}

fn counts(damaged: u64, unverified: u64) -> Counts {
    let count = |met| Count { met, more: false };
    Counts {
        damaged: count(damaged),
        unverified: count(unverified),
        ..Counts::default()
    }
}

fn listed(counts: Counts) -> Option<Listed> {
    Some(Listed {
        list: 5,
        counts,
        // As good as a number of changes for lists that only these tests make.
        changed: counts.damaged.met,
        earlier: None,
    })
}

fn entry(inum: u64, what: What, kind: Kind, path: Option<&str>) -> Entry {
    Entry {
        inum: SubvolInum { subvol: 1, inum },
        what,
        path: path.map(String::from),
        kind,
        cause: Cause::Other,
        names: false,
        missing: None,
    }
}

fn whole(counts: Counts, entries: Vec<Entry>) -> Option<Part> {
    Some(Part {
        counts,
        total: entries.len(),
        first: 0,
        entries,
    })
}

fn open_with(counts: Counts) -> Snapshot {
    let mut disk = disk(Access::Open, DiskState::DamageFound);
    disk.listed = listed(counts);
    Snapshot {
        disks: vec![disk],
        ..Snapshot::default()
    }
}

#[test]
fn each_access_is_told_and_only_an_open_disk_can_be_opened() {
    for (access, says) in [
        (Access::Open, texts::OPEN.to_string()),
        (Access::Locked, texts::LOCKED.to_string()),
        (Access::Gone("why".into()), texts::gone("why")),
    ] {
        let can_open = access == Access::Open;
        let mut test = Test::new(Snapshot {
            disks: vec![disk(access, DiskState::NoDamageRecorded)],
            ..Snapshot::default()
        });
        let frame = test.settle();
        assert!(frame.has_text(&says), "{}", frame.text());
        assert!(frame.has_text("Backup") && frame.has_text("id on usb:1"));
        assert!(!frame.has_text(texts::NO_DISK));
        assert_eq!(
            frame.control(texts::OPEN_FILES).is_some(),
            can_open,
            "{says}"
        );
    }
}

#[test]
fn an_open_disk_is_asked_for_by_its_root_unless_the_engine_stopped() {
    let mut test = Test::new(open_with(counts(0, 0)));
    assert_eq!(
        test.press(texts::OPEN_FILES),
        [Action::OpenFiles("id".into())]
    );
    test.snapshot.stopped = Some("start the app again".into());
    let frame = test.settle();
    assert!(frame.has_text("start the app again"), "{}", frame.text());
    assert!(frame.control(texts::OPEN_FILES).is_none());
    assert!(frame.has_text(texts::STOPPED) && !frame.has_text(texts::OPEN));
}

#[test]
fn a_disk_in_a_partition_has_its_place_and_what_is_said_of_its_table() {
    let remark = |text: &str, is_warning| Remark {
        text: text.into(),
        is_warning,
    };
    let mut open = disk(Access::Open, DiskState::NoDamageRecorded);
    open.partition = Some(2);
    open.remarks = vec![
        remark(texts::TABLE_MAYBE_OLD, true),
        remark(texts::PARTITION_EXTENDED, false),
    ];
    let mut test = Test::new(Snapshot {
        disks: vec![open],
        ..Snapshot::default()
    });
    let frame = test.settle();
    for text in [
        "id on usb:1, partition 2",
        texts::TABLE_MAYBE_OLD,
        texts::PARTITION_EXTENDED,
    ] {
        assert!(frame.has_text(text), "{text}: {}", frame.text());
    }
}

#[test]
fn what_is_known_beside_the_open_disks_is_told() {
    let mut refused = disk(Access::CannotOpen("why".into()), DiskState::DamageRecorded);
    refused.cut_off = true;
    let mut closed = disk(Access::Closed, DiskState::NoDamageRecorded);
    closed.listed = listed(counts(1, 30_000));
    let mut test = Test::new(Snapshot {
        opening: vec!["usb:2".into()],
        closed: vec![closed],
        failures: vec![Failure::Disk(refused)],
        ..Snapshot::default()
    });
    let frame = test.settle();
    for text in [
        "Opening usb:2 ...",
        "closed",
        "1 file damaged",
        "Part of the disk's index was damaged. 30000 files were opened that could not be checked.",
        "cannot be opened: why",
        texts::DAMAGE_RECORDED,
        texts::CUT_OFF,
    ] {
        assert!(frame.has_text(text), "{text}: {}", frame.text());
    }
    assert!(
        !frame.text().contains("Copy your files"),
        "{}",
        frame.text()
    );

    let mut test = Test::new(Snapshot {
        failures: vec![
            Failure::Other {
                why: "a\n\u{202e}b".into(),
                device: "usb:3".into(),
                partition: None,
                remarks: Vec::new(),
            },
            Failure::Other {
                why: "another".into(),
                device: "usb:3".into(),
                partition: Some(2),
                remarks: Vec::new(),
            },
        ],
        ..Snapshot::default()
    });
    let frame = test.settle();
    for text in [
        texts::NO_DISK,
        texts::LAST_FAILURE,
        "a\u{fffd}\u{fffd}b",
        "usb:3",
        "another",
        "usb:3, partition 2",
    ] {
        assert!(frame.has_text(text), "{text}: {}", frame.text());
    }

    // Of a disk of which nothing is known, no line at all.
    for (state, says) in [
        (
            DiskState::IndexDamaged,
            Some("Part of the disk's index is damaged."),
        ),
        (
            DiskState::DamageFound,
            Some("At least one file is damaged."),
        ),
        (DiskState::NoDamageRecorded, None),
    ] {
        let mut test = Test::new(Snapshot {
            disks: vec![disk(Access::Open, state)],
            ..Snapshot::default()
        });
        let frame = test.settle();
        let at = frame.texts.iter().position(|t| t.text == texts::OPEN);
        let next = &frame.texts[at.expect("the access") + 1].text;
        assert_eq!(next, says.unwrap_or(texts::OPEN_FILES), "{state:?}");
    }
}

#[test]
fn a_stick_that_is_not_ours_is_on_the_screen_and_in_the_text() {
    let snapshot = Snapshot {
        sticks: vec![Stick {
            device: "usb:\n3".into(),
            known: Known::NotTouched,
            reader: Reader::Perhaps,
            card: Default::default(),
        }],
        ..Snapshot::default()
    };
    let said = format!("{}: {}", texts::STICK_LEFT, texts::STICK_NOT_TOUCHED);
    assert!(snapshot.text().contains(&said), "{}", snapshot.text());
    let frame = Test::new(snapshot).settle();
    for text in [
        texts::NO_DISK,
        texts::STICK_LEFT,
        texts::STICK_NOT_TOUCHED,
        "usb:\u{fffd}3",
    ] {
        assert!(frame.has_text(text), "{text}: {}", frame.text());
    }
    assert!(!frame.has_text(texts::LAST_FAILURE), "{}", frame.text());
}

#[test]
fn a_stick_android_has_is_checked_only_from_its_card_and_can_be_given_back() {
    let mut asked = Test::new(Snapshot {
        sticks: vec![Stick {
            device: "usb:mixed".into(),
            known: Known::NotTouched,
            reader: Reader::Android,
            card: Card::Button { always: false },
        }],
        ..Snapshot::default()
    });
    let frame = asked.settle();
    assert!(frame.has_text(texts::CHECK_STICK), "{}", frame.text());
    assert!(
        frame.text().contains(texts::CHECK_WARNING),
        "{}",
        frame.text()
    );
    assert!(!frame.has_text(texts::OPEN_STICK), "{}", frame.text());
    assert_eq!(
        asked.press(texts::CHECK_STICK),
        [Action::CheckStick {
            device: "usb:mixed".into(),
            always: false,
        }]
    );

    let left = Test::new(Snapshot {
        sticks: vec![Stick {
            device: "usb:left".into(),
            known: Known::NotTouched,
            reader: Reader::Android,
            card: Card::Plain,
        }],
        ..Snapshot::default()
    })
    .settle();
    assert!(left.has_text(texts::STICK_LEFT), "{}", left.text());
    assert!(!left.has_text(texts::CHECK_STICK), "{}", left.text());
    assert!(!left.has_text(texts::OPEN_STICK), "{}", left.text());

    let mut eject = Test::new(Snapshot {
        sticks: vec![Stick {
            device: "usb:eject".into(),
            known: Known::NotTouched,
            reader: Reader::Android,
            card: Card::Eject { checking: false },
        }],
        ..Snapshot::default()
    });
    let frame = eject.settle();
    assert!(frame.text().contains(texts::EJECT_HOW), "{}", frame.text());
    assert!(
        frame.text().contains("Android's notification"),
        "{}",
        frame.text()
    );
    assert_eq!(eject.press(texts::OPEN_SETTINGS), [Action::OpenSettings]);

    let mut open = disk(Access::Open, DiskState::NoDamageRecorded);
    open.device = "usb:found".into();
    let mut taken = Test::new(Snapshot {
        disks: vec![open],
        give_back: vec!["usb:found".into()],
        ..Snapshot::default()
    });
    let frame = taken.settle();
    assert!(frame.has_text(texts::GIVE_BACK), "{}", frame.text());
    assert!(frame.has_text(texts::UNTIL_GIVEN_BACK), "{}", frame.text());
    assert_eq!(
        taken.press(texts::GIVE_BACK),
        [Action::GiveBack("usb:found".into())]
    );
}

#[test]
fn a_usb_device_that_was_not_opened_is_the_last_failure() {
    for (allowed, why) in [
        (false, "access to the device was not allowed"),
        (true, "Android gave no connection to the device"),
    ] {
        api::not_opened("/dev/bus/usb/001/002", allowed);
        let frame = Test::new(api::snapshot()).settle();
        for text in [texts::LAST_FAILURE, why, "usb:/dev/bus/usb/001/002"] {
            assert!(frame.has_text(text), "{text}: {}", frame.text());
        }
    }
}

#[test]
fn a_list_says_what_is_wrong_with_each_file_and_folder() {
    let mut test = Test::new(open_with(counts(1, 1)));
    let mut torn = entry(2, What::File, Kind::Damaged, Some("/a/b/torn\n.jpg"));
    torn.missing = Some(Missing {
        bytes: 512,
        more: true,
        whole: false,
    });
    let mut copied = entry(8, What::File, Kind::Unverified, Some("/copied"));
    copied.missing = Some(Missing {
        bytes: 0,
        more: true,
        whole: true,
    });
    let mut met = counts(1, 1);
    met.unread.more = true;
    let entries = vec![
        entry(1, What::Folder, Kind::Damaged, Some("/")),
        torn,
        entry(3, What::File, Kind::Unverified, Some("/top.txt")),
        entry(4, What::File, Kind::Io, Some("somewhere/x")),
        entry(5, What::File, Kind::Unverified, Some("alone")),
        entry(6, What::File, Kind::Damaged, None),
        copied,
    ];
    test.losses = whole(met, entries);
    assert_eq!(test.press(texts::SHOW_LIST), []);
    let frame = test.settle();
    assert!(frame.text().contains("file could not be checked"));
    let missing = texts::missing(texts::IS_DAMAGED, 512, true);
    let not_told = texts::missing(texts::IS_UNVERIFIED, 0, true);
    let below = texts::below_unknown("somewhere");
    let unnamed = texts::unnamed(texts::FILE, 6);
    for text in [
        "/",
        texts::MAY_MISS_ENTRIES,
        "torn\u{fffd}.jpg",
        "in /a/b",
        &missing,
        "top.txt",
        "in /",
        texts::IS_UNVERIFIED,
        "x",
        &below,
        texts::IS_NOT_READ,
        "alone",
        &unnamed,
        texts::IS_DAMAGED,
        texts::LIST_FULL,
        "id on usb:1",
        texts::OPEN,
    ] {
        assert!(frame.has_text(text), "{text}: {}", frame.text());
    }
    // Each below its own name.
    for (name, wrong) in [
        ("top.txt", texts::IS_UNVERIFIED),
        ("copied", not_told.as_str()),
    ] {
        let mut below = frame.texts.iter().skip_while(|t| t.text != name).skip(1);
        assert_eq!(below.next().map(|t| t.text.as_str()), Some(wrong), "{name}");
    }
}

/// A list of @files damaged files.
fn list_of(files: usize) -> Option<Part> {
    let file = |i| entry(i as u64, What::File, Kind::Damaged, Some("/f"));
    whole(counts(files as u64, 0), (0..files).map(file).collect())
}

#[test]
fn a_page_is_copied_when_it_is_opened_and_when_the_list_changed() {
    let mut test = Test::new(open_with(counts(PAGE as u64 + 1, 0)));
    test.losses = list_of(PAGE + 1);
    test.settle();
    assert_eq!(test.copies, 0, "no list is open");
    test.press(texts::SHOW_LIST);
    test.press(texts::LATER);
    let frame = test.settle();
    assert_eq!(test.copies, 2, "one for each page");
    assert!(frame.has_text(&texts::part_of(PAGE + 1, PAGE + 1, PAGE + 1)));
    test.wait(3.0);
    assert_eq!(test.copies, 2, "nothing changed");

    test.snapshot = open_with(counts(2, 0));
    test.losses = list_of(2);
    let frame = test.settle();
    assert_eq!(test.copies, 3);
    assert!(frame.has_text(&texts::part_of(1, 2, 2)), "{}", frame.text());

    // Its disk is told of no more.
    test.snapshot = Snapshot::default();
    assert!(test.settle().has_text(texts::LIST_GONE));
}

#[test]
fn a_list_that_changes_all_the_time_is_copied_once_a_second() {
    let mut test = Test::new(open_with(counts(1, 0)));
    test.losses = list_of(1);
    test.press(texts::SHOW_LIST);
    test.wait(2.0);
    assert_eq!(test.copies, 1);
    // For ten seconds, another change in each frame.
    for files in 2..=200 {
        test.snapshot = open_with(counts(files, 0));
        test.losses = list_of(files as usize);
        test.with(|device, draw| device.frame(Vec::new(), draw));
    }
    assert!((9..=12).contains(&test.copies), "{}", test.copies);
    // And the last one is shown without another change.
    let frame = test.wait(1.5);
    assert!(
        frame.has_text(&texts::part_of(1, PAGE, 200)),
        "{}",
        frame.text()
    );
}

#[test]
fn a_clock_that_went_back_does_not_keep_an_old_list() {
    let mut test = Test::new(open_with(counts(1, 0)));
    test.losses = list_of(1);
    test.wait(10.0);
    test.press(texts::SHOW_LIST);
    test.settle();
    assert_eq!(test.copies, 1);
    test.snapshot = open_with(counts(2, 0));
    test.losses = list_of(2);
    test.device = device();
    let frame = test.settle();
    assert_eq!(test.copies, 2);
    assert!(frame.has_text(&texts::part_of(1, 2, 2)), "{}", frame.text());
}

#[test]
fn a_list_that_is_not_the_newest_asks_for_another_frame() {
    let mut test = Test::new(open_with(counts(1, 0)));
    test.losses = list_of(1);
    test.press(texts::SHOW_LIST);
    test.wait(2.0);
    // Two changes: the first is copied at once, the second later.
    for files in [2, 3] {
        test.snapshot = open_with(counts(files, 0));
        test.losses = list_of(files as usize);
        test.with(|device, draw| device.frame(Vec::new(), draw));
    }
    let input = RawInput::default();
    let (snapshot, whole) = (&test.snapshot, &test.losses);
    let losses = |_, _, _| whole.clone();
    let ctx = &test.device.ctx;
    let (output, _) = test.screen.frame(ctx, input, 1.0, snapshot, losses);
    let delay = output
        .viewport_output
        .values()
        .map(|v| v.repaint_delay)
        .min();
    output.drop_without_applying_deltas();
    let second = std::time::Duration::from_secs(1);
    assert!(delay.is_some_and(|delay| delay <= second), "{delay:?}");
}

#[test]
fn the_appearance_and_the_switch_stay_as_the_user_set_them() {
    let mut test = Test::new(api::snapshot());
    test.press(texts::SETTINGS);
    test.press(texts::DARK);
    test.snapshot = api::snapshot();
    let dark = test.settle().control(texts::DARK).and_then(|c| c.on);
    assert_eq!(dark, Some(true));
    test.press(texts::BACK);
    for on in [true, false] {
        test.press(texts::EVERY_STICK);
        test.snapshot = api::snapshot();
        assert_eq!(test.snapshot.settings.every_stick, on);
        let switch = test.settle().control(texts::EVERY_STICK).and_then(|c| c.on);
        assert_eq!(switch, Some(on));
    }
}

/// The refusal of a file for a doubt of this kind, as the app makes it.
fn refusal(kind: DoubtKind) -> AppError {
    AppError::doubted("id", &Doubt::new(kind, "why"))
}

#[test]
fn a_refused_open_brings_its_warning_and_what_is_said_of_a_file_that_opened_none() {
    use DoubtKind::{Damaged, Unread, Unverified};
    for (kind, buttons) in [
        (Damaged, &[texts::CLOSE][..]),
        (Unread, &[texts::CLOSE]),
        (Unverified, &[texts::SETTINGS, texts::EVERY_STICK]),
    ] {
        let mut test = Test::new(Snapshot::default());
        test.settle();
        let e = refusal(kind).with_place(Some(9));
        test.snapshot.refused.count(&e);
        let frame = test.settle();
        let names: Vec<&str> = frame.controls.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, buttons, "{kind:?}");
    }
}

#[test]
fn files_that_opened_unchecked_are_told_once_beside_their_disk() {
    let told = |counts: Counts| Test::new(open_with(counts)).settle().text();
    const BEGIN: &str = "Part of the disk's index is damaged.";
    assert!(!told(counts(3, 0)).contains(BEGIN));
    let many = told(counts(0, 312));
    let is = format!("{BEGIN} 312 files were opened that could not be checked.");
    assert_eq!(many.matches(&is).count(), 1, "{many}");
    // In place of the count, which is told of the others alone.
    assert!(!many.contains("files damaged"), "{many}");
    assert!(!many.contains("files could not be checked"), "{many}");
    let both = told(Counts {
        names: true,
        ..counts(3, 1)
    });
    let is =
        format!("{BEGIN} 1 file was opened that could not be checked, and files may be missing.");
    assert!(both.contains(&is), "{both}");
    assert!(both.contains("3 files damaged"), "{both}");
}

/// A damaged disk that can have the rescue place, which is @on. The app itself has no such disk.
fn rescuable(on: Option<Rescue>) -> Snapshot {
    Snapshot {
        rescues: vec![Offer {
            root_id: "id".into(),
            open: 9,
            on,
        }],
        ..open_with(counts(1, 0))
    }
}

#[test]
fn only_a_disk_that_is_offered_the_rescue_and_can_be_read_shows_it() {
    let has = |snapshot: &Snapshot| {
        let frame = Test::new(snapshot.clone()).settle();
        let shows = [texts::RESCUE, texts::SHOW_RESCUED];
        shows.map(|name| frame.control(name).is_some())
    };
    assert_eq!(has(&open_with(counts(0, 0))), [false; 2]);
    assert_eq!(has(&rescuable(None)), [true, false]);
    let mut on = rescuable(Some(Rescue::default()));
    assert_eq!(has(&on), [false, true]);
    on.stopped = Some("start the app again".into());
    assert_eq!(has(&on), [false; 2], "nothing is read any more");
    on.stopped = None;
    on.rescues[0].root_id = "other".into();
    assert_eq!(has(&on), [false; 2]);
    // An earlier state of the same disk has the same id.
    on.rescues[0].root_id = "id".into();
    on.disks[0].access = Access::Gone("why".into());
    assert_eq!(has(&on), [false; 2]);
}

#[test]
fn a_rescue_of_a_disk_that_the_app_has_no_more_does_not_begin_and_says_so() {
    let mut test = Test::new(rescuable(None));
    test.press(texts::RESCUE);
    test.wait(1.0);
    let asked = test.press(texts::SHOW_RESCUED);
    assert!(
        matches!(&asked[..], [Action::StartRescue { open: 9, root }] if root == "id:zeroes"),
        "no file browser: {asked:?}"
    );
    test.snapshot = Snapshot::default();
    let frame = test.settle();
    assert!(frame.has_text(texts::RESCUE_GONE), "{}", frame.text());
    assert_eq!(test.press(texts::CLOSE), [Action::CloseWarning]);
}

#[test]
fn a_damaged_file_that_was_refused_brings_its_warning_and_a_disk_that_is_gone_none() {
    for (kind, warns) in [
        (Kind::Damaged, true),
        (Kind::Unread, true),
        (Kind::Gone, false),
        (Kind::Timeout, false),
        (Kind::KeyNeeded, false),
    ] {
        let mut test = Test::new(rescuable(None));
        test.settle();
        let e = AppError::new(kind, "why").with_place(Some(9));
        assert_eq!(test.snapshot.refused.count(&e), warns, "{kind:?}");
        let frame = test.settle();
        assert_eq!(frame.has_text(texts::NOT_WHOLE_RESCUE), warns, "{kind:?}");
    }
}

#[test]
fn a_refused_file_leads_to_the_rescue_of_its_own_disk_only() {
    // Two disks with the same label; the second one can have the rescue as the open 10.
    let mut two = rescuable(None);
    let mut other = two.disks[0].clone();
    other.root_id = "other".into();
    two.disks.push(other);
    two.rescues.push(Offer {
        root_id: "other".into(),
        open: 10,
        on: None,
    });
    let e = refusal(DoubtKind::Damaged);
    for (place, root) in [(9, "id:zeroes"), (10, "other:zeroes")] {
        let mut test = Test::new(two.clone());
        test.settle();
        test.snapshot
            .refused
            .count(&e.clone().with_place(Some(place)));
        let frame = test.settle();
        let offered = frame.has_text(texts::NOT_WHOLE_RESCUE);
        assert!(offered, "{place}: {}", frame.text());
        let names: Vec<&str> = frame.controls.iter().map(|c| c.name.as_str()).collect();
        let [rescue, texts::CLOSE] = names[..] else {
            panic!("{place}: {names:?}");
        };
        test.press(rescue);
        test.wait(1.0);
        let asked = test.press(texts::SHOW_RESCUED);
        assert!(
            matches!(&asked[..], [Action::StartRescue { open, root: of }]
                if *open == place && of == root),
            "{place}: {asked:?}"
        );
    }
    // Its disk is gone, and the other one has nothing of it.
    let mut test = Test::new(two);
    test.settle();
    test.snapshot.refused.count(&e.with_place(Some(8)));
    let frame = test.settle();
    assert!(frame.has_text(texts::NOT_WHOLE_IS), "{}", frame.text());
    assert_eq!(frame.controls.len(), 1, "Close alone");
}

#[test]
fn refusals_that_go_on_bring_no_second_warning_until_the_user_is_back() {
    let mut test = Test::new(Snapshot {
        disks: vec![disk(Access::Open, DiskState::DamageFound)],
        ..Snapshot::default()
    });
    let e = refusal(DoubtKind::Damaged).with_place(Some(9));
    let warned = |test: &mut Test| test.settle().has_text(texts::NOT_WHOLE);
    // Unplugged and plugged in again, or the app left and opened again.
    for replugged in [false, true] {
        // Also what is refused while the warning is open.
        test.snapshot.refused.count(&e);
        assert!(warned(&mut test));
        test.snapshot.refused.count(&e);
        assert_eq!(test.press(texts::CLOSE), [Action::CloseWarning]);
        for _ in 0..20 {
            test.snapshot.refused.count(&e);
            assert!(!warned(&mut test), "another app tries again");
        }
        assert!(test.settle().has_text(texts::REFUSED_NOT_WHOLE));
        if replugged {
            let disks = std::mem::take(&mut test.snapshot.disks);
            assert!(!warned(&mut test));
            test.snapshot.disks = disks;
        } else {
            test.screen.resumed();
        }
        assert!(!warned(&mut test), "nothing new was refused");
    }
}

#[test]
fn settings_that_are_not_saved_are_told() {
    let mut test = Test::new(Snapshot::default());
    assert!(!test.settle().has_text(texts::NOT_SAVED));
    test.snapshot.unsaved = true;
    assert!(test.settle().has_text(texts::NOT_SAVED));
}

#[test]
fn an_earlier_state_of_a_disk_is_told_beside_the_disk() {
    let mut earlier = disk(Access::Superseded, DiskState::IndexDamaged);
    earlier.cut_off = true;
    earlier.listed = listed(counts(1, 0));
    let mut now = disk(Access::Open, DiskState::NoDamageRecorded);
    now.listed = Some(Listed {
        list: 6,
        counts: Counts::default(),
        changed: 0,
        earlier: None,
    });
    let mut test = Test::new(Snapshot {
        disks: vec![now],
        closed: vec![earlier],
        ..Snapshot::default()
    });
    test.losses = list_of(1);
    let frame = test.settle();
    let was = "Part of the disk's index was damaged.";
    for text in [texts::SUPERSEDED, was, texts::OPEN] {
        assert!(frame.has_text(text), "{text}: {}", frame.text());
    }
    for text in ["Copy your files", texts::CUT_OFF] {
        assert!(!frame.text().contains(text), "{text}: {}", frame.text());
    }
    // The one button of each: the disk's files, and the list of its earlier state.
    let opened = [Action::OpenFiles("id".into())];
    assert_eq!(test.press(texts::OPEN_FILES), opened);
    assert_eq!(test.press(texts::SHOW_LIST), []);
    assert!(test.settle().has_text(texts::SUPERSEDED));
}

#[test]
fn a_disk_that_does_not_open_again_is_told_once_with_its_list() {
    let mut refused = disk(Access::CannotOpen("why".into()), DiskState::DamageFound);
    refused.listed = listed(counts(1, 0));
    let mut closed = disk(Access::Closed, DiskState::DamageFound);
    // It has grown since.
    closed.listed = listed(counts(2, 0));
    let mut test = Test::new(Snapshot {
        closed: vec![closed],
        failures: vec![Failure::Disk(refused)],
        ..Snapshot::default()
    });
    test.losses = list_of(2);
    let frame = test.settle();
    let names = frame.texts.iter().filter(|t| t.text == "Backup").count();
    assert_eq!(names, 1, "{}", frame.text());
    assert!(frame.has_text("2 files damaged"), "{}", frame.text());
    assert!(!frame.has_text(texts::CLOSED), "{}", frame.text());
    test.press(texts::SHOW_LIST);
    let frame = test.settle();
    for text in ["cannot be opened: why", &texts::part_of(1, 2, 2)] {
        assert!(frame.has_text(text), "{text}: {}", frame.text());
    }
}

#[test]
fn a_disk_that_goes_while_the_warning_is_shown_changes_the_screen_behind_it() {
    let mut test = Test::new(open_with(counts(1, 0)));
    test.losses = list_of(1);
    test.press(texts::SHOW_LIST);
    for (snapshot, shows) in [
        (
            Snapshot {
                disks: vec![Disk {
                    listed: listed(counts(1, 0)),
                    ..disk(Access::Gone("why".into()), DiskState::DamageFound)
                }],
                ..Snapshot::default()
            },
            texts::gone("why"),
        ),
        (Snapshot::default(), texts::LIST_GONE.to_string()),
    ] {
        test.screen.resumed();
        test.screen.warn(Warning::Damaged(None));
        test.settle();
        test.snapshot = snapshot;
        let frame = test.settle();
        assert!(frame.has_text(texts::NOT_WHOLE), "{}", frame.text());
        assert!(!frame.has_text(&shows), "{}", frame.text());
        assert_eq!(test.press(texts::CLOSE), [Action::CloseWarning]);
        let frame = test.settle();
        assert!(frame.has_text(&shows), "{shows}: {}", frame.text());
    }
}

#[test]
fn the_report_that_is_shared_is_the_one_that_was_read() {
    use abfs_android_glue::{Priority, log};
    /// The report on the screen as it is shared, held against what is shown.
    fn shared(test: &mut Test) -> String {
        let frame = test.settle();
        let other = [texts::REPORT, texts::SHARE, texts::ABOUT_FULL];
        let shown = frame.texts.iter().map(|t| t.text.as_str());
        let shown: Vec<&str> = shown.filter(|t| !other.contains(t)).collect();
        let asked = test.press(texts::SHARE);
        let [Action::ShareText(text)] = asked.as_slice() else {
            panic!("{asked:?}");
        };
        let lines = text.lines().filter(|line| !line.is_empty());
        assert_eq!(shown, lines.collect::<Vec<_>>());
        text.to_string()
    }
    let mut test = Test::new(Snapshot::default());
    log(Priority::Info, "written before the report");
    test.press(texts::SETTINGS);
    for (form, asked, title) in [
        (
            texts::REPORT_DEFAULT,
            abfs_ui::Form::Default,
            "bcachefs reader: report\n",
        ),
        (
            texts::REPORT_FULL,
            abfs_ui::Form::Full,
            "bcachefs reader: full report\n",
        ),
    ] {
        test.press(form);
        assert_eq!(test.press(texts::READ), [Action::Read(asked)]);
        let later = format!("written while {title:?} was read");
        log(Priority::Info, &later);
        test.wait(1.0);
        let text = shared(&mut test);
        assert!(text.starts_with(title), "{text}");
        assert!(text.contains("written before the report"), "{text}");
        assert!(!text.contains(&later), "{text}");
        test.press(texts::BACK);
        // Opened again it is a new one.
        test.press(texts::READ);
        assert!(shared(&mut test).contains(&later));
        test.press(texts::BACK);
    }
}

#[test]
fn the_form_of_the_report_is_the_one_chosen() {
    use abfs_app::report::Form;
    assert_eq!(Form::from(abfs_ui::Form::Default), Form::Default);
    assert_eq!(Form::from(abfs_ui::Form::Full), Form::Full);
}
