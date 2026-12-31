# HANDOFF

Current state only, at most 60 lines. The rules in force: [rules](docs/agents/rules.md). The order of the work: [ROADMAP](ROADMAP.md).
History: [devlog](docs/agents/devlog.md).

## State

- A normal app reads a bcachefs USB stick on the owner's tablet and shows it to other apps, read-only (goals 1 to 5). Its own screens, the
  notifications, the rescue and up to 4 bcachefs partitions on a stick are on `main`, tested on GitHub or in the cloud.
- The button "Open this stick" is on `main` (a3fa564): reviewed, its four faults cured, all checks passed on GitHub.
- On `main` since 2026-12-30 too: the small change for SonarCloud's one finding (python:S5443). Whether its quality gate passes now was not looked at.
- What was not seen on the tablet yet: [gaps](docs/gaps.md) G42. The debug app of 58ae50c is still on it.

## The next step

The hub fix (58ae50c) was reviewed on 2026-12-31: no findings, and it stays. A line that Android breaks, with both pieces kept, yields the stick's port. A tail that is dropped yields the hub's port, and that stick is not taken. The vold tests passed here: 11.

**The small changes from the tablet test**, in this order. (1) The shorter text, and the button on the card of a refused stick (decisions 2026-12-30, twice). (2) No question for a card reader whose slots are all empty (size -1). (3) 16 KiB pages (G43). (4) The icon of the notification and of our disks in the Files app. (5) The two faults of `scripts/ui-smoke.sh` (G42).

After that: the two messages (ROADMAP, *Now* 2; decision "two messages, for all three readers", 2026-12-30). (a) The advice `COPY_FIRST` goes: `tools/ui/src/texts.rs`, `ADVICE` in the tests of
`tools/app/rust/src/state.rs`. (b) "files may be missing" also if the index of subvolumes or snapshots is damaged: `tools/fs-read/src/damage.rs` and `trust.rs`.

## Questions to the owner

1. Patch 0021 (a stick pulled out while it is written to) as the next report upstream? Recommended: yes; the owner sees the text and sends it.

## For the owner: told, no answer needed

- The Java of the app: 1127 lines; no Java library. 45 of the 100 lines allowed for the partitions are left.
- Inside a folder another app was given, a link to a folder outside it does not open (`SecurityException`), as follows from the decision on links.
- A move of the upstream pin must redo or drop patch 0010 (G34, android-build.md).
