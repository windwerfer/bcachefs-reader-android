// SPDX-License-Identifier: GPL-2.0-only
//! Made-up states of the app, for the tests and the pictures.

use abfs_ui::{Disk, Entry, Failure, Line, List, PAGE, Rescue, Shown, Stick, Weight, texts};

const UUID: &str = "8a3c1e52-6b0d-4c3f-9f1e-0123456789ab";
const DEVICE: &str = "usb:/dev/bus/usb/001/002";

fn line(weight: Weight, text: &str) -> Line {
    Line {
        weight,
        text: text.into(),
    }
}

/// An open disk of which nothing bad is known.
pub fn disk(name: &str) -> Disk {
    Disk {
        key: (name.into(), None),
        name: name.into(),
        place: texts::place(UUID, DEVICE),
        access: texts::OPEN.into(),
        lines: Vec::new(),
        counts: Vec::new(),
        root: Some(UUID.into()),
        list: None,
        rescue: None,
        give_back: None,
    }
}

fn with(name: &str, lines: &[(Weight, &str)]) -> Disk {
    let lines = lines.iter().map(|(weight, text)| line(*weight, text));
    Disk {
        lines: lines.collect(),
        ..disk(name)
    }
}

fn refused(name: &str, access: &str, lines: &[(Weight, &str)]) -> Disk {
    Disk {
        access: access.into(),
        root: None,
        ..with(name, lines)
    }
}

/// A disk with damage, and a list.
pub fn damaged(name: &str) -> Disk {
    let opened = texts::opened_unchecked(false, 30_000, true, true);
    let lines = [(Weight::Damage, opened.as_str())];
    Disk {
        counts: vec![
            texts::count(3, false, texts::DAMAGED),
            texts::count(1, false, texts::FOLDERS),
        ],
        list: Some(7),
        ..with(name, &lines)
    }
}

/// A damaged disk that can have the rescue, the one with the number @open; @on as [`Rescue::on`].
pub fn rescuable(name: &str, open: u64, on: Option<bool>) -> Disk {
    Disk {
        rescue: Some(Rescue {
            open,
            root: format!("{name}:zeroes"),
            on,
        }),
        ..damaged(name)
    }
}

fn shown(disks: Vec<Disk>) -> Shown {
    Shown {
        disks,
        versions: vec![
            "App: library 0.1.0, debug build of commit 0123456789ab".into(),
            "Engine: bcachefs-tools 0123456789abcdef0123456789abcdef01234567 with this app's patches"
                .into(),
            "Android: 16, API 36".into(),
            "Device: Somebody A tablet".into(),
        ],
        ..Shown::default()
    }
}

/// Every state of the first screen, by name.
pub fn states() -> Vec<(&'static str, Shown)> {
    use Weight::{Attention, Damage};
    let one = |disk| shown(vec![disk]);
    let recorded = format!("{} {}", texts::DAMAGE_RECORDED, texts::NOTHING_FOUND);
    let unchecked = texts::opened_unchecked(false, 312, false, false);
    let failed = |why: &str| Shown {
        idle: true,
        failures: vec![Failure {
            why: why.into(),
            remarks: Vec::new(),
            device: DEVICE.into(),
        }],
        ..shown(Vec::new())
    };
    let stick = |title: &str, text: String| Shown {
        idle: true,
        sticks: vec![Stick {
            title: title.into(),
            text,
            device: DEVICE.into(),
            opens: None,
            checks: None,
            ejects: None,
        }],
        ..shown(Vec::new())
    };
    vec![
        (
            "no-disk",
            Shown {
                idle: true,
                ..shown(Vec::new())
            },
        ),
        (
            "opening",
            Shown {
                opening: vec![DEVICE.into()],
                ..shown(Vec::new())
            },
        ),
        ("open", one(disk("Holiday photos"))),
        (
            "settings-not-saved",
            Shown {
                unsaved: true,
                ..one(disk("Holiday photos"))
            },
        ),
        (
            "cut-off",
            one(with(
                "Backup",
                &[
                    (Attention, texts::part_unread(false).as_str()),
                    (Attention, texts::CUT_OFF),
                ],
            )),
        ),
        ("unread", one(with("Backup", &[(Attention, texts::UNREAD)]))),
        (
            "damage-recorded",
            one(with("Backup", &[(Damage, recorded.as_str())])),
        ),
        ("damage-found", one(damaged("Backup"))),
        (
            "opened-unchecked",
            one(Disk {
                list: Some(7),
                ..with("Backup", &[(Damage, unchecked.as_str())])
            }),
        ),
        ("rescue-offered", one(rescuable("Backup", 1, None))),
        ("rescue-on", one(rescuable("Backup", 1, Some(false)))),
        ("rescue-of-all", one(rescuable("Backup", 1, Some(true)))),
        ("encrypted", one(refused("Private", texts::LOCKED, &[]))),
        (
            "gone",
            one(refused(
                "Backup",
                &texts::gone("reading block 1234: EIO"),
                &[],
            )),
        ),
        (
            "earlier-state",
            Shown {
                idle: true,
                ..one(refused(
                    "Backup",
                    texts::SUPERSEDED,
                    &[(Damage, texts::index_damaged(true, true).as_str())],
                ))
            },
        ),
        (
            "cannot-be-opened",
            Shown {
                idle: true,
                ..one(refused(
                    "Backup",
                    &texts::cannot_be_opened("reading the superblock: wrong checksum"),
                    &[],
                ))
            },
        ),
        (
            "not-bcachefs",
            failed("This disk looks like it has NTFS. This app reads only bcachefs."),
        ),
        (
            "stick-unread",
            stick(
                texts::STICK_UNREAD,
                format!(
                    "{} {}",
                    texts::formatted_with("APFS (Apple)"),
                    texts::ONLY_BCACHEFS
                ),
            ),
        ),
        (
            "stick-left",
            stick(texts::STICK_LEFT, texts::STICK_NOT_TOUCHED.into()),
        ),
        (
            "stick-not-open",
            Shown {
                idle: true,
                sticks: vec![Stick {
                    title: texts::STICK_NOT_OPEN.into(),
                    text: String::new(),
                    device: DEVICE.into(),
                    opens: Some(DEVICE.into()),
                    checks: None,
                    ejects: None,
                }],
                ..shown(Vec::new())
            },
        ),
        ("sticks-with-a-button", {
            let one = |device: &str| Stick {
                title: texts::STICK_NOT_OPEN.into(),
                text: texts::STICK_ONE_OF_SEVERAL.into(),
                device: device.into(),
                opens: Some(device.into()),
                checks: None,
                ejects: None,
            };
            Shown {
                idle: true,
                sticks: vec![one(DEVICE), one("usb:/dev/bus/usb/001/003")],
                ..shown(Vec::new())
            }
        }),
        (
            "stick-waits",
            stick(texts::STICK_WAITS, texts::STICK_CHECKED.into()),
        ),
        (
            "stopped",
            Shown {
                stopped: Some(
                    "The engine stopped after an internal error. Start the app again.".into(),
                ),
                ..one(refused("Holiday photos", texts::STOPPED, &[]))
            },
        ),
    ]
}

/// More disks than a screen has room for, some with names made to break a layout.
pub fn many() -> Shown {
    let mut disks: Vec<Disk> = (0..30).map(|i| damaged(&format!("Disk {i}"))).collect();
    disks.push(damaged(&"W".repeat(400)));
    disks.push(rescuable(&"V".repeat(400), 7, Some(false)));
    disks.push(damaged(&"\u{fffd}".repeat(32)));
    disks.push(damaged(&"a\u{301}\u{fe0f}\u{200d}".repeat(50)));
    disks.push(damaged(" "));
    disks.push(damaged(""));
    shown(disks)
}

/// The page from @first on of a list of @total files, for @shown.
pub fn with_list(shown: Shown, first: usize, total: usize) -> Shown {
    let entry = |i: usize| Entry {
        name: match i % 5 {
            0 => format!("{}.jpg", "long-name-without-a-space".repeat(9)),
            _ => format!("photo {i}.jpg"),
        },
        folder: (i % 7 != 6).then(|| texts::in_folder("/Pictures/2026/Somewhere far away")),
        wrong: match i % 3 {
            0 => line(
                Weight::Damage,
                &texts::missing(texts::IS_DAMAGED, 4096, false),
            ),
            1 => line(Weight::Attention, texts::IS_UNVERIFIED),
            _ => line(Weight::Attention, texts::IS_NOT_READ),
        },
    };
    Shown {
        list: Some(List {
            of: "Backup".into(),
            place: texts::place(UUID, DEVICE),
            access: texts::OPEN.into(),
            more: true,
            counts: {
                let mut counts = damaged("").counts;
                counts.push(texts::count(30_000, true, texts::UNVERIFIED));
                counts
            },
            total,
            first,
            entries: (first..total).take(PAGE).map(entry).collect(),
        }),
        ..shown
    }
}

/// A report with lines made to break a layout, and as many of a log as fit in @bytes. No line is there
/// twice, but the empty ones.
pub fn report(bytes: usize) -> String {
    let mut text = format!(
        "bcachefs reader: report\n\nDisks\n{} ({UUID}) on {DEVICE}: open, read-only\n{}\n{}\n\nLog\n",
        "W".repeat(1000),
        "\u{fffd}".repeat(300),
        "a\u{301}\u{fe0f}\u{200d}".repeat(150),
    );
    for i in 0.. {
        let line = format!("2026-12-25T10:00:00.000Z W message {i}\n");
        if text.len() + line.len() > bytes {
            break;
        }
        text += &line;
    }
    text
}
