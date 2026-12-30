# HANDOFF

Current state only, at most 60 lines. The rules in force: [rules](docs/agents/rules.md). The order of the work: [ROADMAP](ROADMAP.md).
History: [devlog](docs/agents/devlog.md).

## State

- A normal app reads a bcachefs USB stick on the owner's tablet and shows it to other apps, read-only (goals 1 to 5). Its own screens, the
  notifications, the rescue and up to 4 bcachefs partitions on a stick are on `main`, tested on GitHub or in the cloud.
- The button "Open this stick" is on `main` (a3fa564): reviewed, its four faults cured, all checks passed on GitHub.
- Not pushed yet: a small change to `scripts/make-partitioned-image.py` and `lib.sh` for SonarCloud's one finding (python:S5443, a public folder named as the default;
  it alone makes the quality gate fail). Tried by hand here; it goes out with the next piece.
- What was not seen on the tablet yet: [gaps](docs/gaps.md) G42. The debug app of 58ae50c is still on it.

## The next step

**What the tablet test of 2026-12-30 found** (devlog tablet-g42 to tablet-card; G42, G43). Most of the list was seen, on Android 17. One fault was cured: behind a hub no stick was found in Android's list (58ae50c); it has
no review yet; all is on `test/hub-port`, look there how the checks ended. So: a review of 58ae50c, then `main`; with it go the small changes the owner decided or that were found:
the shorter text and the button on the card of a refused stick (decisions 2026-12-30, twice); no question for a card reader whose slots are all empty (size -1 in Android's list); 16 KiB pages (G43);
the icon of the notification and of our disks in the Files app; the two faults of `scripts/ui-smoke.sh` (G42).

After that: the two messages (ROADMAP, *Now* 2; decision "two messages, for all three readers", 2026-12-30). (a) The advice `COPY_FIRST` goes: `tools/ui/src/texts.rs`, `ADVICE` in the tests of
`tools/app/rust/src/state.rs`. (b) "files may be missing" also if the index of subvolumes or snapshots is damaged: `tools/fs-read/src/damage.rs` and `trust.rs`.

## Questions to the owner

1. Patch 0021 (a stick pulled out while it is written to) as the next report upstream? Recommended: yes; the owner sees the text and sends it.

## For the owner: told, no answer needed

- The Java of the app: 1127 lines; no Java library. 45 of the 100 lines allowed for the partitions are left.
- Inside a folder another app was given, a link to a folder outside it does not open (`SecurityException`), as follows from the decision on links.
- A move of the upstream pin must redo or drop patch 0010 (G34, android-build.md).
