# HANDOFF

Current state only, at most 60 lines. The rules in force: [rules](docs/agents/rules.md). The order of the work: [ROADMAP](ROADMAP.md).
History: [devlog](docs/agents/devlog.md).

## State

- A normal app reads a bcachefs USB stick on the owner's tablet and shows it to other apps, read-only (goals 1 to 5). Its own screens, the
  notifications, the rescue and up to 4 bcachefs partitions on a stick are on `main`, tested on GitHub or in the cloud.
- The button "Open this stick" is on `main` (a3fa564): reviewed, its four faults cured, all checks passed on GitHub.
- The shorter text, and that button on a refused stick, are on `origin/main` (c370fe0, d650ea3, c37f4cc): reviewed 2026-12-31, no findings. A press asks Android and does not take the stick. Not on the tablet. GitHub's checks passed on `test/cards` the same day.
- On `main` since 2026-12-30 too: the small change for SonarCloud's one finding (python:S5443). Whether its quality gate passes now was not looked at.
- What was not seen on the tablet yet: [gaps](docs/gaps.md) G42. The debug app of 58ae50c is still on it.

## The next step

**The empty reader on a hub is not accepted.** `fd329fa` (local) covers a reader that is the only disk. `41491b3` (local) reads `busnum` and `devnum` under `/sys/bus/usb/devices`. This app is `untrusted_app` ([seccomp](docs/probes/seccomp.md)), and that domain may not open a sysfs file. A failed read leaves the question. Next, if the owner agrees: one such read on the tablet, no stick opened. If it is refused, `41491b3` comes out.

After that, in this order: 16 KiB pages (G43); the icon of the notification and of our disks in the Files app; the two faults of `scripts/ui-smoke.sh` (G42).

After that: the two messages (ROADMAP, *Now* 2; decision "two messages, for all three readers", 2026-12-30). (a) The advice `COPY_FIRST` goes: `tools/ui/src/texts.rs`, `ADVICE` in the tests of
`tools/app/rust/src/state.rs`. (b) "files may be missing" also if the index of subvolumes or snapshots is damaged: `tools/fs-read/src/damage.rs` and `trust.rs`.

## Questions to the owner

1. Patch 0021 (a stick pulled out while it is written to) as the next report upstream? Recommended: yes; the owner sees the text and sends it.
2. One read on the tablet of the two files `41491b3` uses, the owner present, no stick opened? Recommended: yes. It shows whether that change can work. Nothing else runs.

## For the owner: told, no answer needed

- The Java of the app: 1127 lines; no Java library. 45 of the 100 lines allowed for the partitions are left.
- Inside a folder another app was given, a link to a folder outside it does not open (`SecurityException`), as follows from the decision on links.
- A move of the upstream pin must redo or drop patch 0010 (G34, android-build.md).
