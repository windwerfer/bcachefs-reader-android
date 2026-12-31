# HANDOFF

Current state only, at most 60 lines. The rules in force: [rules](docs/agents/rules.md). The order of the work: [ROADMAP](ROADMAP.md).
History: [devlog](docs/agents/devlog.md).

## State

- A normal app reads a bcachefs USB stick on the owner's tablet and shows it to other apps, read-only (goals 1 to 5). Its own screens, the
  notifications, the rescue and up to 4 bcachefs partitions on a stick are on `main`, tested on GitHub or in the cloud.
- The button "Open this stick" is on `main` (a3fa564): reviewed, its four faults cured, all checks passed on GitHub.
- The shorter text, and that button on a refused stick, are on `origin/main` (c370fe0, d650ea3, c37f4cc): reviewed 2026-12-31, no findings. A press asks Android and does not take the stick. Not on the tablet. GitHub's checks passed on `test/cards` the same day.
- On `main` since 2026-12-30 too: the small change for SonarCloud's one finding (python:S5443). Whether its quality gate passes now was not looked at.
- An empty card reader that is the only disk is not asked (`fd329fa`, on `origin/main` at b654ba0). On a hub the question stays: the read that would stop it was written and taken out (choices 2026-12-31). Not on the tablet. GitHub's checks passed on `test/empty-reader`.
- The native libraries are linked for 16 KiB pages (`a63b6aa`). Rebuilt here: LOAD alignment 0x4000. GitHub's checks passed on `test/page16k`. Not installed on the tablet, so the warning is still on the copy that is there.
- What was not seen on the tablet yet: [gaps](docs/gaps.md) G42. The debug app of 58ae50c is still on it.

## The next step

**Review the disk icon and the two faults of `scripts/ui-smoke.sh`, then a `test/` branch for each, then `main`.** Both are local only, still based on `910f27f`. After the review, move each onto current `main` (the 16 KiB libraries are there). Neither is reviewed or pushed. Do not run the tablet.

- Icon: branch `work/icons` (`/var/tmp/abfs/worktrees/icons`), `e9ad080` (white notification icon) and `6fbe4c3` (Files: `R.drawable.disk`, pinned at `0x7f080000`). No file in common with `main`. The provider row and `DiskService` need a review that did not write them.
- Screen test: branch `work/ui-smoke` (`/var/tmp/abfs/worktrees/ui-smoke`), `9a5f5a6`. Lint passed here. The script was not run on the tablet. `docs/pitfalls.md` also changed on `main`.

After that:

After that: the two messages (ROADMAP, *Now* 2; decision "two messages, for all three readers", 2026-12-30). (a) The advice `COPY_FIRST` goes: `tools/ui/src/texts.rs`, `ADVICE` in the tests of
`tools/app/rust/src/state.rs`. (b) "files may be missing" also if the index of subvolumes or snapshots is damaged: `tools/fs-read/src/damage.rs` and `trust.rs`.

## Questions to the owner

1. Patch 0021 (a stick pulled out while it is written to) as the next report upstream? Recommended: yes; the owner sees the text and sends it.

## For the owner: told, no answer needed

- The Java of the app: 1127 lines; no Java library. 45 of the 100 lines allowed for the partitions are left.
- Inside a folder another app was given, a link to a folder outside it does not open (`SecurityException`), as follows from the decision on links.
- A move of the upstream pin must redo or drop patch 0010 (G34, android-build.md).
