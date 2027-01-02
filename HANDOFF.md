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
- The disk icon is on `origin/main` (`9749215`). The notification is a white silhouette. Files uses `disk` at `0x7f080000`: black in the light theme, the same shape in white in the dark. Reviewed, that fault cured first. Build, CI and CodeQL passed on `test/icons`; the branch is deleted. Not on the tablet.
- The screen test of `scripts/ui-smoke.sh` is on `origin/main` (`1884591`). A missing 16 KB warning is not a failure, and one that stays up still fails. Part d keeps the frame count outside the 256 KiB ring. Reviewed, no findings. Build, CI and CodeQL passed on `test/ui-smoke` after the icon was on `main`; the branch is deleted. Not run on the tablet.
- The two messages are on `origin/main` (`cf1ae16`). The screen no longer says to copy files first. "Files may be missing" is said for damaged names, inodes, subvolumes or snapshots, and when a folder's list could not be read. Reviewed, the gap page corrected. Build, CI and CodeQL passed on `test/messages`; the branch is deleted. Not on the tablet. SonarCloud runs for this `main` and has not been looked at.
- What was not seen on the tablet yet: [gaps](docs/gaps.md) G42. The debug app of 58ae50c is still on it.

## The next step

**Cure one race on the mixed-stick check, then review that cure.** `work/mixed` (`/var/tmp/abfs/worktrees/mixed`) is clean at `f1c27e3`, from `60df80a` (it does not contain `fd27a24`). A review of `58747a1`, `38a2891`, `2551755` and `f1c27e3` accepted the other two cures. One fault is left. `look_at_plugged` drops the plug lock around `asked()`. `front(false)` can set `paused` in that gap. The same look then sees an open volume and clears `paused`. `resume` adds nothing. Stay longer than the time left, come back, and the next look hits `now >= until` and stops the check. A later unmount is not asked. Keep a pause set in that gap: that look must not clear `paused` and must not stop the check on the old deadline. Time away still extends the card deadline and `history.check_until()`. A test stops the activity during a look, stays away longer than the time left, comes back while a volume is still open, then sees it unmount, and the stick is still asked. Do not weaken a test. No tablet, no install, no push. After a review with nothing left: rebase onto current `main`, push `test/mixed`, and land only after Build, CI and CodeQL pass. P6 is not in this build.

## For the owner: told, no answer needed

- Patch 0021 is the next report upstream (decision 2026-12-31). The finding is already written. No letter is written yet. The owner sends it in a day or two, after a check that it still happens on the newest `testing`.
- The Java of the app on `main`: 1127 lines; no Java library. 45 of the 100 lines allowed for the partitions are left. The mixed-stick branch added a settings intent and a back call in existing files; count those lines before any further Java.
- Inside a folder another app was given, a link to a folder outside it does not open (`SecurityException`), as follows from the decision on links.
- A move of the upstream pin must redo or drop patch 0010 (G34, android-build.md).
