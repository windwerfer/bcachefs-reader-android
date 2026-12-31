# The rules that hold today

The owner's decisions in force, on one page. The manager reads this at the start **instead of** [decisions.md](decisions.md), which has the
reasons. Open a single entry there when the work touches it: `grep -n '^## ' docs/agents/decisions.md` shows the titles.

- **If the two differ, the newest dated decision wins**, and this page is the mistake: mend it.
- **A new decision changes this page in the same commit**, and the entry it replaces moves to [decisions-old.md](decisions-old.md), which nobody reads.
- At most 80 lines. What [AGENTS.md](../../AGENTS.md) or a [contract](../contracts/README.md) says is not repeated here.

## What the app is
- A small, calm reader: somebody with a bcachefs disk can read their files on Android, simply and safely. Nothing more.
- **The measure is Linux.** What does bcachefs do there? We do the same, in what is shown and in what is left unsaid. Where Linux has no
  answer, as with sticks, we do what is usual on Android.
- We do not repair bcachefs: a change to the engine only where it cannot run on Android without it, no new patch for damaged disks. Reports to
  its developer: one at a time, the text seen and sent by the owner only.
- An extra waits until reading works well. What is on the roadmap's *later* list is not begun without the owner's word.
- The app is called "bcachefs reader", the package `io.github.windwerfer.bcachefsreader`, the repository `bcachefs-reader-android`. Never make a
  new repository with the old name `androidbcachefs`: the links to it would break. SonarCloud keeps the old key.

## Sticks
- Only one can have a stick at a time, Android or the app, and always the whole stick.
- A stick is opened only when Android has looked at it and has no use for it. What is mounted, being checked or in use by another app is left
  alone. **What is not certain is not taken.** Times and cases: decisions 2026-12-28, G30.
- The app is quiet at a plug-in: Android does not offer it unless the switch on the main screen is on (off by default), and it does not
  ask by itself for the permission for a stick that Android can read; only after the user pressed a button.
- Several sticks on one bus: the card has the button "Open this stick" (2026-12-30). So has the card of a stick that was refused, instead of the advice to open the app again.
- A stick with a bcachefs partition beside one that Android reads: the card says so and has a button to look for bcachefs; the user ejects the stick
  in Android, we never do. "Always do this with this stick" is a checkbox; the settings list the known drives (ask, ignore, always).
- One notification for an open disk, one for a stick that nobody can read; none for a stick that Android reads. That of a refused file has no sound and no vibration (2026-12-30).
- Every bcachefs partition of a stick is a disk of its own, up to 4.

## Messages and damaged files
- A message says what happened and what the user can do, not what we suspect. None suggests that the filesystem is not to be trusted. If nothing is
  wrong, nothing is said. Texts: decisions 2026-12-29, twice.
- Damage never looks like success. A damaged file does not open under its own name, never with silent zeroes; it is named. All other files open.
- A file that cannot be verified opens under its own name; that is said once, with a list apart from the damaged ones.
- "..., and files may be missing" only if the index of names, inodes, subvolumes or snapshots is damaged (2026-12-30).
- No advice "copy your files first" on the screen; the guide may explain it (2026-12-30).
- The rescue is a place of its own, offered only when files are damaged or unread. Its files are called `NAME.incomplete`. It stays as it is;
  ideas beyond it are parked, not deleted (ROADMAP, *Parked*).
- "Lost" is said only if something was really lost.

## Code, tests, GitHub
- The app is Rust and egui; no Kotlin, no Java library. For the partitions 100 lines of Java above 1072 are allowed, 45 are left; beyond that, ask.
- Before the languages (English, German, Spanish), the screen reader or a text input: tell the owner the approximate lines of code.
- Tests run on GitHub on a branch `test/TOPIC`; here only the short checks. Only what passed there goes to `main`. SonarCloud runs for `main`.
- The cloud computers are not used; for what GitHub cannot do, ask the owner first.
- Code that needs no test may be left out of the coverage; the manager decides. A SonarCloud rule is met, not switched off.
- What of a fault in bcachefs may be public: AGENTS.md section 7.
- A second stick of the owner may be erased by a script of ours that **only the owner** runs. The bcachefs reference stick stays as it is.
- Patch 0021 stays until it is reported; 0020 goes with the next move of the pin; which of the others stay is settled after one test run without them.

## Grok
- A Grok agent reads [docs/agents/grok/](grok/README.md) and writes there what is true only for Grok. These shared rules were written for Claude.

## Quota: what is expensive
- Every step reads the whole conversation again, and after a pause it is loaded anew at full price. So: small contexts, and no waiting.
- A worker never waits for a long run: it hands back the command (worker.md 5). One piece is at most about 50 to 80 steps.
- A fresh worker rather than an old one with a large context; a small change at a known place the manager makes without a worker.
- One script waits for GitHub and prints once. Nobody looks in between.
- The manager asks for a new session as manager.md says, *Ending your session*, before the context is large.
