# HANDOFF

Current state only, at most 60 lines (AGENTS.md section 10). History is in
[docs/agents/devlog.md](docs/agents/devlog.md).

## State
Goals 1 to 5 are met: a normal app reads a bcachefs USB stick on the owner's tablet and shows it to
other apps, read-only. The project runs with a manager and workers ([manager.md](docs/agents/manager.md)).
`main` has D9, check A and tests for the faults that nothing noticed, since 2026-12-26: all 9 gates and the licences passed here on 3f6d5ef.
Look at GitHub's own checks and SonarCloud for the newest push.

- **On `main`, reviewed and tested:** D1 to D6, D8 and D9 (the notifications; D5: damage told in other apps' lists; D6 and D8: the rescue, a place of its own in the Files app), D12 ("Open unverified files too"), S1 to S6: the app's own
  screens, "Open in the file browser", "Share", the settings file, the warning after a refusal; the page of the
  full report and the new advice; and `scripts/ui-smoke.sh` (S7).
  **The first run on the tablet** (2026-12-25, `scripts/ui-smoke.sh`, the app of 998e6f5): 7 of 11 parts passed, the pictures look right. Two failed by the
  script (corrected), one because Android asked which app opens a disk (corrected), one because the tablet stayed locked. D5 and D8 in the Files app
  have not been looked at on a device. What the app cannot notice is in G38, the screens' limits in G40.
- **D9** has not run on a device. Java: 842 lines before it, 1059 now.
- **Check A** (a key that names a snapshot which does not exist makes a folder damaged and a file unverified) is on `main`, reviewed twice; its limits are in
  G38.
- **The damage test runs in 83 named parts**, a process each, four at a time (`scripts/host-smoke.sh`, `--damage-jobs N`); `--damage-short` runs 50 of them.
  In the cloud host-smoke took 318 s instead of 1032 s; here, at the lowest priority, 1079 s. Measured before the split: a short set noticed the same 28 of 52
  deliberate faults as the whole test; not measured again since. The full set stays the gate; whether a short one is used anywhere is the manager's decision.
- **The disk's state** says damaged now also when a part of the journal to be replayed failed its checks (`Sign::Journal`).
- **Two cloud computers** (cloud-jobs.md) compile and test. The queue of heavy jobs here is mostly taken by other projects.
- **No app of ours is on the tablet:** the script removed it.

## Exact next step
1. Under way since 2026-12-28 on the cloud computers, both on 31e7a17: (a) the second one: a folder with more than 1000 snapshots, and a kind of test image
   with snapshots (G19); (b) the first one: sticks pulled out once and twice, whether an older state is ever shown without a word. Patches in the exchange
   artifact, folders `snapshots/` and `journal/`; a review of each, all gates, `main`. For (b) the manager decides on two proposals.
   Here: a worker in `/var/tmp/abfs/wt-names`, branch `names`: the name, and the notification for a stick that nobody can read (decisions of 2026-12-28).
2. The tablet again (not reached on 2026-12-25: connection refused; the owner was asked for wireless debugging and for a yes to the run), `scripts/ui-smoke.sh` (tablet unlocked, no stick; it has to be unlocked once near the end). Then with the owner: D5, D8 and
   D9 in the Files app with a damaged image or a stick, light and dark (G38).
   After the work under way is on `main`: the package name `io.github.windwerfer.bcachefsreader`, then tell the owner to rename the repository to
   `bcachefs-reader-android` on GitHub, then links, scripts, push and backup commands, SonarCloud (decision of 2026-12-28).
3. Small, open: the engine's own messages with file paths may reach logcat in release
   builds; whether a btree node that arrives wrong once is read again (end of G38); `report.txt` on the tablet; jni-boundary.md says an
   `Internal` error is logged with its message, a release build leaves out a panic's text; the gate row of `ui-smoke.sh` for AGENTS.md.

## Questions to the owner
1. The texts of D5 and D8 (`tools/ui/src/texts.rs`): are they right? To be looked at with the owner in the tablet run.
2. D9: the notification for a refused file without a sound? Recommended: yes; built so.

Before the languages (English, German, Spanish) or the screen reader are built: tell the owner the approximate lines of code.

## For the owner: told, no answer needed
- The Java of the app: 459 lines before S5, 769 with it (`UiView.java` is new), 825 with S6, 842 with D5; no Java library.
- Inside a folder another app was given, a link to a folder outside it does not open
  (`SecurityException`), as follows from the decision on links (Q2 = a).
- A move of the upstream pin must redo or drop patch 0010 (G34, android-build.md).
