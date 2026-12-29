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
  **The screens on the tablet** (2026-12-28, `scripts/ui-smoke.sh`, the app of 78fc657): all 11 parts passed; the screen off and on (d) failed once that morning, cause not known. D5 and D8 in the Files app have not been looked at on a device. What the app cannot notice is
  in G38, the screens' limits in G40.
- **D9, the notifications,** seen on the tablet with the owner's stick (2026-12-28): the one of the disk is right, its button opens the Files app, and it goes and comes with the stick. Not seen: the one of a refused file. Java: 842 lines before it, 1059 with it.
- **The damage test runs in 86 named parts**, a process each, four at a time (`scripts/host-smoke.sh`, `--damage-jobs N`); `--damage-short` runs 50 of them.
  In the cloud host-smoke took 318 s instead of 1032 s; here, at the lowest priority, 1079 s. Measured before the split: a short set noticed the same 28 of 52
  deliberate faults as the whole test; not measured again since. The full set stays the gate; whether a short one is used anywhere is the manager's decision.
- **The disk's state** says damaged now also when a part of the journal to be replayed failed its checks (`Sign::Journal`).
- **Two cloud computers** (cloud-jobs.md) compile and test. The queue of heavy jobs here is mostly taken by other projects. On the tablet: no app of ours.

## Exact next step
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
   repository; the owner runs the script), then layout 2 with the app; say before what shows. Then **the app is quiet at a plug-in** (G41, two decisions of 2026-12-28; tell the owner the Java lines
   before it goes in), P3, P5 with the screen the owner decided.
   P4, first half, seen on the tablet (devlog tablet-eject): an ejected stick stays in Android's list and reachable. The owner ejects with the button in Android's notification.
   **Week from the owner's next quota on:** the decision "we do not repair bcachefs" (2026-12-28): all 21 patches stay for now; one run of the damage tests in the cloud without 0011
   to 0021, then the owner decides which stay; 0021 stays (2026-12-29). The run looks above all for content that is wrong or missing with no warning (0014, 0016, 0017); 0020 goes with the next move of the pin (2026-12-29); the rest goes with the next move of the pin. No new engine patch.
3. Small, open: the engine's own messages with file paths may reach logcat in release
   builds; whether a btree node that arrives wrong once is read again (end of G38); `report.txt` on the tablet; jni-boundary.md says an
   `Internal` error is logged with its message, a release build leaves out a panic's text; the gate row of `ui-smoke.sh` for AGENTS.md.

## Questions to the owner
1. The texts of D5 and D8 (`tools/ui/src/texts.rs`): are they right? To be looked at with the owner in the tablet run.
2. D9: the notification for a refused file without a sound? Recommended: yes; built so.
3. Asked on 2026-12-29, not answered yet: 0021 as the next report upstream.
   **First, before the partitions go on: branch `verify` (`test/verify`, 92406b2)**: files that cannot be verified open, and the nine messages the owner approved on 2026-12-29 (decisions.md there). Built; `ci.sh` passed in the cloud for 712b439 only.
   To do there: (a) "and files may be missing" is said twice when the sentence of a folder stands before that of the disk: drop the ending of the second; (b) "Part of this disk could not be read." stands before "The last changes were cut off and are lost." though no read failed; (c) a unit test for when `Sign::CutOff` is met; (d) check whether the notification of a disk that comes once more is silent; then one separate review, `ci.sh` in the cloud, `main` (83 damage parts instead of 86 above; ROADMAP line 81 on the note "not removed safely"). The trial of the engine in a process of its own: after the partitions.

Before the languages (English, German, Spanish) or the screen reader are built: tell the owner the approximate lines of code.

## For the owner: told, no answer needed
- The Java of the app: 459 lines before S5, 769 with it (`UiView.java` is new), 825 with S6, 842 with D5, 1059 with D9, 1072 with the rule about sticks; no Java library.
- Inside a folder another app was given, a link to a folder outside it does not open
  (`SecurityException`), as follows from the decision on links (Q2 = a).
- A move of the upstream pin must redo or drop patch 0010 (G34, android-build.md).
