# HANDOFF

Current state only, at most 60 lines (AGENTS.md section 10). History is in
[docs/agents/devlog.md](docs/agents/devlog.md).

## State
Goals 1 to 5 are met: a normal app reads a bcachefs USB stick on the owner's tablet and shows it to
other apps, read-only. The project runs with a manager and workers ([manager.md](docs/agents/manager.md)).
Look at GitHub's own checks and SonarCloud for the newest push.

- **On `main`, reviewed and tested:** D1 to D6, D8 and D9 (the notifications; D5: damage told in other apps' lists; D6 and D8: the rescue, a place of its own in the Files app), D12 (files that cannot be verified open, and it is said once; the messages in the owner's words, 2026-12-29), S1 to S6: the app's own
  screens, "Open in the file browser", "Share", the settings file, the warning after a refusal; the page of the
  full report and the new advice; and `scripts/ui-smoke.sh` (S7).
  **The screens on the tablet** (2026-12-28, `scripts/ui-smoke.sh`, the app of 78fc657): all 11 parts passed; the screen off and on (d) failed once that morning, cause not known. D5 and D8 in the Files app have not been looked at on a device. What the app cannot notice is
  in G38, the screens' limits in G40.
- **D9, the notifications,** seen on the tablet with the owner's stick (2026-12-28): the one of the disk is right, its button opens the Files app, and it goes and comes with the stick. Not seen: the one of a refused file. Java: 842 lines before it, 1059 with it.
- **The damage test runs in 83 named parts** (`scripts/host-smoke.sh`, `--damage-jobs N`); `--damage-short` runs 53 of them. The full set is the gate.
- **Tests run on GitHub** (branch `test/TOPIC`), here only the short checks; the cloud computers only after asking the owner (2026-12-30). The queue of heavy jobs here is mostly taken by other projects. On the tablet: no app of ours.

## Exact next step: see "Next pieces"; what is open from before
1. On `main` since 2026-12-28, reviewed twice, all gates passed in the cloud (a60cd37): (a) a stick is opened only when Android has looked and found nothing
   (decision of 2026-12-28, G30; Java 1072 lines); (b) sticks pulled out without ejecting: an older state gets a word, a disk pulled out twice opens (G38).
   GitHub's checks and SonarCloud passed for 78fc657. **Seen on the tablet with the owner** (devlog tablet-sticks): the bcachefs stick, exFAT with NTFS left alone, a stick
   pulled out during the wait. Still to see: the list in G30.
2. The tablet is reached over Wi-Fi again. With the owner: D5, D8 in the Files app with a damaged image,
   light and dark (G38).
   Today's two sticks: bcachefs, and one with exFAT and NTFS partitions. Another day, the owner has them: a hub with a card reader in it, a card reader with
   five slots (the app reads LUN 0 only), a USB hard disk. No Apple stick.
   Later, once that passed on the tablet: the same with sticks on the owner's second device, a Xiaomi phone (owner, 2026-12-28); say before what is installed and shown.
   **Renamed on GitHub by the owner on 2026-12-28:** `windwerfer/bcachefs-reader-android`; links, scripts and the README's first lines follow it, SonarCloud keeps its key. Never make a
   new repository `androidbcachefs`. The package name is `io.github.windwerfer.bcachefsreader` since 2026-12-28; on the tablet 10 of 11 parts of `ui-smoke.sh` passed under it (d: not unlocked in time).
   **Partitions (G27)** ([plan-partitions](docs/agents/plan-partitions.md), about 6 lines of Java approved): P1 and P2 (a bcachefs partition opens when Android leaves the stick alone) are on `main`
   since 2026-12-29, reviewed, all gates passed in the cloud (493865a, the same code). Never on a real stick. **Next: the tablet with the owner's second stick, layout 1** (`second-stick/`, not in the
   repository; the owner runs the script), then layout 2 with the app; say before what shows.
   P4, first half, seen on the tablet (devlog tablet-eject): an ejected stick stays in Android's list and reachable. The owner ejects with the button in Android's notification.
   **Week from the owner's next quota on:** the decision "we do not repair bcachefs" (2026-12-28): all 21 patches stay for now; one run of the damage tests (GitHub, on a test branch) without 0011
   to 0021, then the owner decides which stay; 0021 stays (2026-12-29). The run looks above all for content that is wrong or missing with no warning (0014, 0016, 0017); 0020 goes with the next move of the pin (2026-12-29); the rest goes with the next move of the pin. No new engine patch.
3. Small, open: the engine's own messages with file paths may reach logcat in release
   builds; whether a btree node that arrives wrong once is read again (end of G38); `report.txt` on the tablet; jni-boundary.md says an
   `Internal` error is logged with its message, a release build leaves out a panic's text; the gate row of `ui-smoke.sh` for AGENTS.md.

## Next pieces, in this order, each for a fresh worker
1. **The button "Open this stick"** (decision of 2026-12-30; `tools/app/rust/src/plugged.rs`, `seen_for`; `screen.rs`; `UsbVolumes.java` has the permission question): on the card of a stick when several are on one bus. 45 of the 100 lines of Java are left. To be seen with a hub, the bcachefs stick and the exFAT stick.
2. After a push to `main`: look at SonarCloud's result once it is done, and mend what it finds in the next piece. For 91fb59e: one finding, "Path Traversal via command-line argument", `scripts/make-partitioned-image.py:49`, a script for test images; it alone makes the quality gate fail (coverage of new code 96.4 %). With the next push of code: `save-if: ${{ github.ref == 'refs/heads/main' }}` at rust-cache (`.github/actions/setup-rust`), so that test branches save no cache; and `scripts/licences.sh` as a step behind android-build in `build.yml`, the one part of `ci.sh` that GitHub does not run yet.
3. P5, P6, P7, P8 of the plan, the page of tested sticks, the log in the app, then the trial of the engine in a process of its own.

## Questions to the owner
1. The texts of D5 and D8 (`tools/ui/src/texts.rs`): are they right? To be looked at with the owner in the tablet run.
2. D9: the notification for a refused file without a sound? Recommended: yes; built so.
3. Asked on 2026-12-29, not answered yet: 0021 as the next report upstream.
   The messages (decisions of 2026-12-29) are on `main`: reviewed once, all gates passed in the cloud (a5076d5, 83 of 83 damage parts). Not seen on the tablet.
   The quiet app at a plug-in (G41) is on `main` too: reviewed, all gates passed in the cloud (8fa65ed); steps for the tablet in G41 and the devlog. 45 of the 100 lines of Java for the partitions are left. **P3 (each bcachefs partition of a stick is a disk of its own, up to 4) is on `main`** since 2026-12-30: reviewed, cured, all gates passed in the cloud and on GitHub (bcd25d2, the same code). Not seen on a real stick; memory with several open not measured. `tiny_http` is 0.12.2 (G34).

Before the languages (English, German, Spanish) or the screen reader are built: tell the owner the approximate lines of code.

## For the owner: told, no answer needed
- The Java of the app: 459 lines before S5, 769 with it (`UiView.java` is new), 825 with S6, 842 with D5, 1059 with D9, 1072 with the rule about sticks, 1127 with the quiet app; no Java library.
- Inside a folder another app was given, a link to a folder outside it does not open
  (`SecurityException`), as follows from the decision on links (Q2 = a).
- A move of the upstream pin must redo or drop patch 0010 (G34, android-build.md).
