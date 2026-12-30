# HANDOFF

Current state only, at most 60 lines. The rules in force: [rules](docs/agents/rules.md). The order of the work: [ROADMAP](ROADMAP.md).
History: [devlog](docs/agents/devlog.md).

## State

- A normal app reads a bcachefs USB stick on the owner's tablet and shows it to other apps, read-only (goals 1 to 5). Its own screens, the
  notifications, the rescue and up to 4 bcachefs partitions on a stick are on `main`, tested on GitHub or in the cloud.
- The button "Open this stick" is on `main` (a3fa564): reviewed, its four faults cured, all checks passed on GitHub.
- Not pushed yet: a small change to `scripts/make-partitioned-image.py` and `lib.sh` for SonarCloud's one finding (python:S5443, a public folder named as the default;
  it alone makes the quality gate fail). Tried by hand here; it goes out with the next piece.
- What was not seen on the tablet yet: [gaps](docs/gaps.md) G42. No app of ours is on it now.

## The next step

**The tablet with the owner** (G42; the owner put it first on 2026-12-30). Nothing of it has run yet, and no app of ours is installed. Ready: the debug app of 7981cee
(`$ABFS/build/app/gradle/outputs/apk/debug/`), and `$ABFS/images/g42/damaged.img`, the smoke image with one byte of `random-1m.bin` inverted (`make.py` beside it).
**The tablet has Android 17 and kernel 6.18 now;** all we know of sticks (G30) was measured on Android 16: look first whether Android's list of disks can still be read.
Part 1, no stick, the tablet on its charger and unlocked: `scripts/ui-smoke.sh`, then the damaged image, seen by the owner in the app and the Files app, light and dark. Part 2, each step in
the chat: the bcachefs stick; the second stick as it is (exFAT and bcachefs); the hub with the button "Open this stick"; the card reader and the USB hard disk; last the other layouts.

After that: the two messages (ROADMAP, *Now* 2; decision "two messages, for all three readers", 2026-12-30). (a) The advice `COPY_FIRST` goes: `tools/ui/src/texts.rs`, `ADVICE` in the tests of
`tools/app/rust/src/state.rs`. (b) "files may be missing" also if the index of subvolumes or snapshots is damaged: `tools/fs-read/src/damage.rs` and `trust.rs`.

## Questions to the owner

1. A shorter text for the card of the button: "Android is using one of the plugged-in sticks. To find out whether it is this one, the app needs your
   permission. If it is, the stick stays with Android." Recommended: yes.
2. The notification of a refused file without a sound? Built so, recommended: yes.
3. Patch 0021 (a stick pulled out while it is written to) as the next report upstream? Recommended: yes; the owner sees the text and sends it.

## For the owner: told, no answer needed

- The Java of the app: 1127 lines; no Java library. 45 of the 100 lines allowed for the partitions are left.
- Inside a folder another app was given, a link to a folder outside it does not open (`SecurityException`), as follows from the decision on links.
- A move of the upstream pin must redo or drop patch 0010 (G34, android-build.md).
