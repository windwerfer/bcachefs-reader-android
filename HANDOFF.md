# HANDOFF

Current state only, at most 60 lines (AGENTS.md section 10). History is in
[docs/agents/devlog.md](docs/agents/devlog.md).

## State
Goals 1 to 5 are met: a normal app reads a bcachefs USB stick on the owner's tablet and shows it to
other apps, read-only. The project runs with a manager and workers ([manager.md](docs/agents/manager.md)).
`main` has D9, check A and tests for the faults that nothing noticed, since 2026-12-26, and since 2026-12-28 folders with many snapshots.
Look at GitHub's own checks and SonarCloud for the newest push.

- **On `main`, reviewed and tested:** D1 to D6, D8 and D9 (the notifications; D5: damage told in other apps' lists; D6 and D8: the rescue, a place of its own in the Files app), D12 ("Open unverified files too"), S1 to S6: the app's own
  screens, "Open in the file browser", "Share", the settings file, the warning after a refusal; the page of the
  full report and the new advice; and `scripts/ui-smoke.sh` (S7).
  **The screens on the tablet** (2026-12-28, `scripts/ui-smoke.sh`, the app of 3f6d5ef): 10 of 11 parts passed; the screen off and on (d) failed at its
  last step, cause not known, the script says more now. D5 and D8 in the Files app have not been looked at on a device. What the app cannot notice is
  in G38, the screens' limits in G40.
- **D9, the notifications,** seen on the tablet with the owner's stick (2026-12-28): the one of the disk is right, its button opens the Files app, and it goes and comes with the stick. Not seen: the one of a refused file. Java: 842 lines before it, 1059 now.
- **Check A** (a key that names a snapshot which does not exist makes a folder damaged and a file unverified) is on `main`, reviewed twice; its limits are in
  G38.
- **The damage test runs in 83 named parts**, a process each, four at a time (`scripts/host-smoke.sh`, `--damage-jobs N`); `--damage-short` runs 50 of them.
  In the cloud host-smoke took 318 s instead of 1032 s; here, at the lowest priority, 1079 s. Measured before the split: a short set noticed the same 28 of 52
  deliberate faults as the whole test; not measured again since. The full set stays the gate; whether a short one is used anywhere is the manager's decision.
- **The disk's state** says damaged now also when a part of the journal to be replayed failed its checks (`Sign::Journal`).
- **Two cloud computers** (cloud-jobs.md) compile and test. The queue of heavy jobs here is mostly taken by other projects.
- **On the tablet:** no app of ours (the debug app was uninstalled on 2026-12-28).

## Exact next step
1. Under way since 2026-12-28: (a) `main` (folders with many snapshots, the image kind `snapshots`, the app's name) passed all 9 gates and the licences on the second cloud
   computer (59dc832) and is pushed: look at GitHub's checks and SonarCloud. (b) Going on again: `/var/tmp/abfs/wt-names`, branch `names`: a stick is opened by Android's own list of volumes
   (decision of 2026-12-28); a worker tests and commits the last 25 files. Then a review, sentences for the contracts (jni-boundary, block-source; the owner
   is asked), gates, `main`, the tablet.
   (c) Sticks pulled out: `/var/tmp/abfs/wt-journal`, branch `journal`, two commits (an older state of a long journal gets a word), passed `ci.sh` in the
   cloud on 31e7a17, under review here. The first cloud computer builds two more, patches in folder `journal2/` of the exchange artifact: a disk pulled out twice
   that does not open, and entries after a clean mark. A third proposal (times that run backwards) is not built: it flagged right disks.
2. The tablet is reached over Wi-Fi again. With the owner: D5, D8 in the Files app with a damaged image,
   light and dark (G38); an exFAT and an Apple stick once `names` is on `main`; `scripts/ui-smoke.sh` again, for d.
   Today's two sticks: bcachefs, and one with exFAT and NTFS partitions. Another day, the owner has them: a hub with a card reader in it, a card reader with
   five slots (the app reads LUN 0 only), a USB hard disk. No Apple stick.
   Later, once that passed on the tablet: the same with sticks on the owner's second device, a Xiaomi phone (owner, 2026-12-28); say before what is installed and shown.
   After the work under way is on `main`: the package name `io.github.windwerfer.bcachefsreader`, then tell the owner to rename the repository to
   `bcachefs-reader-android` on GitHub, then links, scripts, push and backup commands, SonarCloud (decision of 2026-12-28); and the README's first lines and GitHub's description say that it is not an official part of bcachefs.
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
