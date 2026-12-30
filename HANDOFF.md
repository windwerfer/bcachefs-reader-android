# HANDOFF

Current state only, at most 60 lines. The rules in force: [rules](docs/agents/rules.md). The order of the work: [ROADMAP](ROADMAP.md).
History: [devlog](docs/agents/devlog.md).

## State

- A normal app reads a bcachefs USB stick on the owner's tablet and shows it to other apps, read-only (goals 1 to 5). Its own screens, the
  notifications, the rescue and up to 4 bcachefs partitions on a stick are on `main`, tested on GitHub or in the cloud.
- The button "Open this stick" is built (3ecc07e, 7670151; no Java) and reviewed once. It is **not on GitHub's `main`**: the commits here are ahead
  of it. All checks passed on the branch `test/open-this-stick` at a612639.
- What was not seen on the tablet yet: [gaps](docs/gaps.md) G42. No app of ours is on it now.

## The next step

Cure the four faults which the review of the button found (G41, "Found by the review"), with a fresh worker, each with a test that fails first. Then all
checks on `test/open-this-stick`, then `main`, then look at SonarCloud: d55ae2c should end its one finding (pythonsecurity:S8707). Nothing beside it.

After that: ROADMAP, *Now*, from 2 on.

## Questions to the owner

1. The list around damaged files in ROADMAP, *Later*: keep, later or drop? The suggestions stand there.
2. A shorter text for the card of the button: "Android is using one of the plugged-in sticks. To find out whether it is this one, the app needs your
   permission. If it is, the stick stays with Android." Recommended: yes.
3. The notification of a refused file without a sound? Built so, recommended: yes.
4. Patch 0021 (a stick pulled out while it is written to) as the next report upstream? Recommended: yes; the owner sees the text and sends it.
5. When is there time for the tablet (G42)?

## For the owner: told, no answer needed

- The Java of the app: 1127 lines; no Java library. 45 of the 100 lines allowed for the partitions are left.
- Inside a folder another app was given, a link to a folder outside it does not open (`SecurityException`), as follows from the decision on links.
- A move of the upstream pin must redo or drop patch 0010 (G34, android-build.md).
