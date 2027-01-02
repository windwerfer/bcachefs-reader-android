# Decisions

Dated owner decisions, with the reason. **What holds today is on one page, [rules.md](rules.md)**; here is the reason, one entry at a time.
Newest first, append-only: an entry is never edited. One that is replaced or carried out, with nothing left to follow, moves unchanged to
[decisions-old.md](decisions-old.md); one replaced in part stays and says so in one line. An entry that another document names and that is not here is
there. Owner entries only: the manager records what the owner (Thomas) decides; a worker only reports that one is needed. Engineering
choices a session makes on its own are in [choices.md](choices.md).

## 2027-01-02: remembering a stick is dropped

Owner decision (Thomas, 2027-01-02). The idea stays in [plan-partitions](plan-partitions.md) section 3.4 and is not to be built. Two sticks of one model cannot be told apart before the app reads them, and the owner buys the same model more than once. The check button stays. The choice for the stick that is plugged in lasts until it is unplugged.

## 2027-01-02: a stick is not remembered

Owner decision (Thomas, 2027-01-02). Replaces the lasting checkbox and the list of known drives in "a stick with bcachefs and something else" (2026-12-28). The button "Check this stick for bcachefs partitions" stays.

The owner buys the same model more than once. Before the app may read a stick, Android gives the maker, the model and the size, and those are the same for every stick of that model. A remembered answer would then land on the wrong stick. The feature is not built. Dropped the same day: it is not expected to come back.

The choice for the stick that is plugged in now lasts until it is unplugged. A later plug-in is asked again, with the same button.

## 2026-12-31: the partition round goes ahead, and E15 is the next report

Owner decision (Thomas, 2026-12-31):

- The tablet round for partitions (P4) goes ahead. The owner prepares the second stick and is present for the run. The reference stick stays as it is. Nothing is erased from here.
- Patch 0021 is the next report upstream: a disk pulled out while its newest journal flush is written is refused, though the flush before it has the data. The owner sends the letter in a day or two. The finding is already written; the letter is not.

## 2026-12-31: notes about the agent tool stay out of this repository

Owner decision (Thomas, 2026-12-31): it replaces "Grok writes in its own folder" of the same day. What is true only for the agent tool does not go in this repository. The product rules stay where they are.

## 2026-12-30: a shorter text for the card with the button "Open this stick"

Owner decision (Thomas, 2026-12-30): "Android is using one of the plugged-in sticks. To find out whether it is this one, the app needs your permission. If
it is, the stick stays with Android."

## 2026-12-30: the button "Open this stick" also on the card of a refused stick

Owner decision (Thomas, 2026-12-30), on the tablet: the card "This stick is not open" gets the button "Open this stick" instead of "To open it, open
this app again by its icon.", which reads strangely to somebody who is in the app. Not a new way of taking a stick: Android still asks.

## 2026-12-30: the notification of a refused file is quiet

Owner decision (Thomas, 2026-12-30), after seeing it on the tablet: it stays as built, among the normal notifications, with no sound and no
vibration. Later, together with the log in the app, it may get a button that shows the log.

## 2026-12-30: ideas around damaged files are parked, not deleted

Owner decision (Thomas, 2026-12-30), on the manager's list. First the app behaves like bcachefs on Linux; what goes beyond that waits.

- The rescue that is built stays as it is; nothing is added to it.
- Later: "check this disk"; an older state of the disk and deleted files.
- Parked: "view" and "download" in the list of damaged files, ignoring checksums, all rescued files as one zip. The owner likes these ideas, so their plans are
  kept. They are not built now.

## 2026-12-30: two messages, for all three readers

Owner decision (Thomas, 2026-12-30), made with the managers of the other two readers and taken over from their notes:

- A damaged index no longer brings the advice to copy or rescue the files first and to repair only a copy. Reason: whoever has such a disk plugs it
  into Linux anyway, where they expect better tools. The guide may still explain it.
- ", and files may be missing" is said if the index of the names, inodes, subvolumes or snapshots is damaged, and for no other.

## 2026-12-30: one page with the rules that hold, and a roadmap in three parts

Owner decision (Thomas, 2026-12-30), on a proposal by the managers of this project and of macosbcachefs. Reason: the owner had to steer too much, as old
and valid rules stood side by side.

- [rules.md](rules.md) holds the rules in force and is read at every start, this file is not. If they differ, the newest dated
  decision wins. A new decision changes the page in the same commit.
- Old decisions that are not needed any more go into a file of their own, [decisions-old.md](decisions-old.md), so that nobody loads them (owner, the same day).
  An entry replaced only in part stays here, with one line that says so.
- ROADMAP has the parts now, later and dropped. Only the owner drops something or moves it.
- Before anything is built: is it on the *now* list? Then: what does Linux do, and what is usual on Android? The manager decides and records it; the owner
  is asked only what is really theirs ([manager.md](manager.md), *Deciding*).

## 2026-12-30: tests run on GitHub, on a test branch first

Owner decision (Thomas, 2026-12-30), for all three readers. Finished work goes to a branch `test/TOPIC`, GitHub runs its checks there, and it goes to `main` only once all passed there; the laptop runs only the short checks. What is merged is what was
tested. SonarCloud runs for `main` only and is looked at later. The cloud computers are not used as a rule any more, this replaces "it does not sit idle" (2026-12-24): for something GitHub cannot do the owner is asked first.

## 2026-12-30: what of a fault in bcachefs may be public

Owner decision (Thomas, 2026-12-30), for all three readers; it replaces "not public until reported" of 2026-12-24. A crash, a hang, wrong or missing data or a wrong message may be named at once: in notes,
tests, commits and on test branches. If a prepared disk could read or write memory that it should not, run code or get around the encryption, it stays private: the owner tells Kent first, and it is public
once it is fixed. If that is not clear, it is private until somebody has looked. The wording is friendly: "this input makes it stop here". Public in our notes is not reported: reports go as before, one at a time, only by the owner.

## 2026-12-30: a button "Open this stick" when it is unclear which stick Android has

Owner decision (Thomas, 2026-12-30), on the manager's proposal: with several sticks on one USB bus the app cannot tell before the permission which of them Android uses, and
does not ask by itself. The card of such a stick gets the button "Open this stick": Android then asks for the permission, which takes nothing from Android; once allowed, the
port tells which stick it is. One that Android uses is left alone, and the app says so; else it is opened. The rule of 2026-12-28 stays: what is not certain is not taken.

## 2026-12-29: up to 100 more lines of Java for the partitions

Owner decision (Thomas, 2026-12-29): the Java part must not get bloated, but as long as the partition work, the quiet app at a plug-in (G41) included, adds no more than 100 lines to the 1072 of today,
nobody has to ask first. It replaces "about 6 lines" for P5. Beyond that: ask. The keyboard for the log's search box is not part of it.

## 2026-12-29: a log in the app, after the partitions

Owner decision (Thomas, 2026-12-29). On Linux the user finds bcachefs's own messages in the system's log; on Android nobody gets there without adb. So the app shows its log, which it keeps in memory already
for the full report. No priority: the partitions come first.

- A "Log" button; a drop-down for the mount (last, the one before, all) and one for the kind of message; sharing.
- A search box. The app has no text input yet, so this needs Java: tell the owner the number of lines first.
- Later, in the settings: save log files, off by default, for a number of days.

Proposed to the owner, not confirmed one by one: a search for all words typed instead of a fuzzy one; 1, 7 or 30 days to choose from; a limit on the size; a button to delete the files.

## 2026-12-29: the messages assume a healthy disk

Owner decision (Thomas, 2026-12-29); it replaces the second sentence of message 6 in the entry below. No message may suggest that the filesystem is not to be trusted. We stay as close to bcachefs on Linux as
possible: no warnings of our own about what might be wrong; what bcachefs itself warns about has to be there, and what can go wrong on Android only. New words:

- "Damage was recorded on this disk earlier. It is reading normally."
- "Something could not be read. Check the cable, then plug the disk in again."
- "At least one file is damaged." instead of "Damage found while reading."
- "3 files damaged." without "So far:"
- "This list is empty." instead of "Nothing so far."
- "1 folder not completely read" instead of "1 folder may miss entries"
- "Part of this folder could not be read, and files may be missing." instead of "Entries of this folder may be missing: a part of it could not be read."

## 2026-12-29: nine messages say what happened, and only when it matters

*Replaced by "the messages assume a healthy disk", 2026-12-29, for message 6, and "two messages, for all three readers", 2026-12-30, for message 5.*

Owner decision (Thomas, 2026-12-29), after a look at all messages of the app. "Index" is the disk's index of files.

1. A damaged index: "Part of the disk's index is damaged." It ends "..., and files may be missing." if a folder's list or the list of files is affected.
2. An unread part: "Part of this disk could not be read.", with the same ending in the same case.
3. A folder with a damaged list: "Part of this folder's list is damaged, and files may be missing."
4. "This stick was not removed safely." is no longer said by itself; only if something was really lost: "The last changes were cut off and are lost."
5. The advice to copy the files first comes only if the index is damaged.
6. Damage recorded earlier: "Damage was recorded on this disk earlier. Nothing wrong was found so far."
7. No damage recorded: nothing is said.
8. "A check is due" is left out, unless something really cannot be read.
9. A partition table newer than the bcachefs: "This stick was partitioned after this bcachefs was made. Parts of it may have been overwritten."

With it: "Rescue damaged files" is offered only when there are damaged or unread files, and about an earlier state of a disk the app says "was damaged".
Not done: guessing from a file's contents whether it is damaged. Healthy files can look the same, and it would be a suspicion, not something that happened.

## 2026-12-29: files that cannot be verified open, and it is said once

Owner decision (Thomas, 2026-12-29), for all three readers; it replaces "An option 'Open unverified files too'" (2026-12-23) and "unverified files open only when the user has allowed it" (2026-12-24).
A file that reads well, but whose part of the disk's index is damaged, opens under its own name without a setting. The app says it once, with a list of these files apart from the damaged ones: "Part of
the disk's index is damaged. 312 files were opened that could not be checked." If the damaged part is a folder's list or the list of files itself, it ends "..., and files may be missing." Files in which a
piece could be missing unnoticed are treated the same, with no mark of their own. A file known to be damaged stays closed and named. Our messages say what happened, not what we suspect, and what the
user can do. Not built yet: first a list of all our messages for the owner; the contracts change with the code.

## 2026-12-29: patch 0020 goes with the next move of the pin

Owner decision (Thomas, 2026-12-29): it is taken out then and kept outside the repository; if a user reports the fault, it comes back.

## 2026-12-29: patch 0021 stays for now

Owner decision (Thomas, 2026-12-29), an exception to the entry below: patch 0021 stays until it has been reported upstream. A USB stick pulled out while it is written to is
common, and the patch changes one line. The other patches from 0011 on are settled after the test without them.

## 2026-12-28: we do not repair bcachefs

Owner decision (Thomas, 2026-12-28), for all three readers. We stay very close to upstream and change its files only where that is absolutely necessary for the engine to run on our
system. What Linux has as well is upstream's to change: reported if it is important, one report at a time, sent by the owner. If something hits our users really hard, we first look
for a way around it in our own code, or have it changed upstream; a change of our own is the last resort. The tests with damaged images stay: our own code has to answer such an image
with an error. Which patches of the present series stay under this rule is settled with the owner, at the latest with the next move of the pin.

## 2026-12-28: the switch for the pop-up is on the main screen

Owner decision (Thomas, 2026-12-28), confirms the entry below after the log of the day showed that Android's pop-up came for a stick with exFAT and NTFS too, 1.3 s before Android
had opened it: at that moment nobody knows what is on the stick, so a pop-up only for sticks that Android cannot read is not possible.

- The default stays: no pop-up for any stick.
- Changes the place: the switch is on the app's main screen, not in the settings. It means that every stick that is plugged in is checked for bcachefs, as far as the rule about
  sticks allows: one that Android has is left alone also then. Below it stands that Android then asks at every stick.

## 2026-12-28: the app is quiet when a stick is plugged in

*Replaced by "the switch for the pop-up is on the main screen", 2026-12-28, for the place of the switch only.*

Owner decision (Thomas, 2026-12-28). Reason: a file manager that asked at every plug-in whether to open the stick was so annoying that the owner removed it, and our app does the
same today: it is registered for every USB stick, so Android offers it for each, and it asks for the permission also for sticks that Android reads.

- **By default Android does not offer the app at a plug-in,** whatever is on the stick. The user opens the app; then Android asks for the permission.
- **No permission question for a stick that Android can read,** also when the app is open, until the user presses "Look for bcachefs partitions".
- **A switch in the settings, off by default:** "Offer this app when a USB stick is plugged in", with the note that Android then asks for other sticks too.
- The README and the first screen say: plug in the stick, then open this app.
- Built after step P2 of [plan-partitions](plan-partitions.md) and before the first release. The switch needs some more lines of Java: the owner is told the number before it goes in.
- On the entry below: if "Always do this with this stick" is set and no bcachefs partition is found, the choice is forgotten and the app says so. The texts shown to the owner are liked.

## 2026-12-28: what the app's screen shows for a stick that Android has

Owner decision (Thomas, 2026-12-28), after the eject was seen to work on the tablet (devlog tablet-eject); for step P5 of [plan-partitions](plan-partitions.md):

- The app's own screen shows such a stick: it is plugged in and has a partition that Android can read by itself. There may also be a bcachefs partition on it, which the app
  cannot see. No notification of ours, as before.
- A button on that card looks for bcachefs partitions. Only then does the app say that the stick has to be ejected first and left plugged in, with Android's notification named as
  the way (the shade opens over our app, so nobody has to change between apps). The app waits for the eject, then looks by itself and opens what it finds.
- With the button there is a checkbox, "Always do this with this stick". It is the choice "always" of the list of known drives: the app then waits for the eject without the button
  being pressed. Changes the plan, in which this step had no checkbox. The eject itself stays with the user, each time.

## 2026-12-28: partitions: the Java, the contracts, and a second test stick

Owner decision (Thomas, 2026-12-28), on [plan-partitions](plan-partitions.md), section 7:

- The Java of the app may grow by about 6 lines (1072 today; no library, no permission), for a button that opens Android's storage settings, where the user ejects a
  stick, and one that gives a stick back to Android without unplugging it. The contracts between Java and Rust, for block sources and for test images change to match the plan.
- The owner has a second stick that may be erased. The manager writes a script for it; **only the owner runs it on a stick**, a session tries it on image files only.
  The bcachefs reference stick stays as it is.

## 2026-12-28: a stick with bcachefs and something else on it: the app asks

Owner decision (Thomas, 2026-12-28), for the support of partitions (G27). Only Android or our app can have a USB stick at one time, never both. So:

- **A stick with a bcachefs partition and another one:** the app asks whether the user wants to use the bcachefs partition or not.
- **The question always has a checkbox,** "Don't ask again for this stick", with a note in brackets that this can be changed in the app's settings.
- **The settings get a list of all known drives,** each with one of three choices: default (ask), ignore, always (open it with bcachefs reader).

Adds to "a stick is opened only when Android has looked and found nothing" below: that entry stays the rule for every stick for which the user has not chosen otherwise.
Added by the owner the same day: the question says why it is asked: only Android or our app can have the stick at one time, so the user can use either the other
partition, named by its kind where the app knows it, or the bcachefs one.

Also added the same day: if the app cannot know of a bcachefs partition because Android has mounted the other one, it does not guess. Its screen has a button for such a
stick, "Check this stick for bcachefs partitions", with a warning that the stick is ejected from Android for it and that nothing should be writing to it.

The rule behind it, in doubt (owner, the same day): safe and unintrusive. The app does only what works reliably, nothing risky and nothing annoying; it does not guess. Users
have other sticks too, and these must go on working without closing our app. If that makes a step longer for the user, it is a limit of Android and we say so.

How the app learns of the bcachefs partition while Android has the stick, and when it is safe to take it, is for the plan (plan-partitions.md) to say; texts are not final.

The lasting checkbox and the list of known drives were replaced on 2027-01-02: a stick is not remembered.

## 2026-12-28: the Java and the contracts for the rule about sticks

Owner decision (Thomas, 2026-12-28), on the entry below: the Java of the app may grow by 13 lines (1059 to 1072; no library, no permission), so that a stick
that was left to Android is opened when it is free: that one only, only if the user has allowed it already, never with a question from the background. The
contracts say it: Rust may ask Android for its USB disks, their volumes and their states ([jni-boundary](../contracts/jni-boundary.md)); before a stick is
taken, the kernel is asked who uses it, one that another program has is left alone, and one that no driver has is looked at directly
([block-source](../contracts/block-source.md)). The last point adds to the rule below: Android cannot be using such a stick.

## 2026-12-28: a stick is opened only when Android has looked and found nothing

Owner decision (Thomas, 2026-12-28), with the manager. Two seconds after the plug-in (or after our start, if its time is not known) the app asks Android's own list of
disks and volumes, for every stick, also one it opened before, as it may have been formatted since:

- the stick is not in the list: Android has not got to it yet (a hard disk that starts slowly): wait;
- it is there without a volume, or Android could not mount what it found: ours to look at; without bcachefs it is given back, with the notification;
- a volume is being checked or waits for that: wait, as Android may be writing to it;
- a volume is mounted, or another app has the stick: left alone.

With several USB disks that cannot be told apart for certain, all of them must be free before one is taken. While it is in doubt the app asks again every few seconds,
for two minutes; then it touches nothing and says so, and opening the app tries again.

Only if Android does not answer: 15 seconds, then a look. Reason: on the owner's tablet Android repaired an NTFS partition for 11 seconds before it mounted it, and a stick
taken in that time would be left half repaired. How long each step took goes into the app's report, so that other devices can be tested without adb.

## 2026-12-28: a program of ours may put snapshots into a test image

Owner decision (Thomas, 2026-12-28): `abfs-make-snapshots`, a small program for our tests only, may put subvolumes and snapshots into an image file that
`bcachefs format` made ([test-images](../contracts/test-images.md), rule 3). Reason: `bcachefs format` makes none, and the other way needs a mount and
administrator rights. It opens regular files only, never a device, and is not in the app.

## 2026-12-28: a notification for a stick that nobody can read, the name, and the order of the next work

*Replaced by "the repository will be called bcachefs-reader-android", 2026-12-28, for the names; the order of the work is in ROADMAP.*

Owner decisions (Thomas, 2026-12-28):

- **A stick that Android itself reads, exFAT for example, is left to Android:** no notification of ours, and we do not interfere.
- **A stick that neither Android nor we can read gets a notification of ours:** it names the file system, for example one of Apple's, and says that it
  cannot be read. Reason: Android says nothing then, and the user may think that it is a bcachefs stick. Narrows Q6 of 2026-12-22.
- **The app is called "bcachefs reader" everywhere,** on the icon and on the screens. The repository and the package keep their names.
- **The order of the next work:** the tablet test and what it shows; then partition tables (G27); the list of damaged files with view and
  download; "check this disk"; the real stick on the tablet, which completes goal 6. After that the zip and the languages.

## 2026-12-25: no request in the app to keep a damaged disk for a report

Owner decision (Thomas, 2026-12-25): the app does not ask the user to keep a damaged disk as it is until someone has looked at it. What
we find goes to upstream first, by the owner.

## 2026-12-25: a page to read the full report, a clearer advice, the rescue behind the last warning

*Replaced by "two messages, for all three readers", 2026-12-30, for the advice.*

Owner decision (Thomas, 2026-12-25), the open questions of plan-goal6 S4 to S6:

- **The full report can be read on a page of the app before it is shared.** No search in it for now: the owner looks through the app first,
  then the screens are improved.
- **The advice on a damaged disk** is: "Copy your files to another disk before you try to repair this one."
- **A file that does not open with "Open unverified files too" either** keeps its own warning as a placeholder until the rescue is there
  (plan-damage D8). Then that warning leads to the rescue, and the owner sees the new text.
- **The history of `main` on GitHub is never overwritten**, unless the owner agrees to that one time. The backup server follows this computer.

## 2026-12-24: unfinished work may go to test branches on GitHub

Owner decision (Thomas, 2026-12-24), adds to "the manager pushes to GitHub" (same day): the manager may push unfinished work to a
branch of its own, so that the cloud computer can test it early. Its name says what it is: `test/TOPIC`. `main` still gets only what
passed `scripts/ci.sh`.

## 2026-12-24: SonarCloud, code that needs no test may be left out of the coverage

Owner decision (Thomas, 2026-12-24): where testing is not important or not necessary, and it really makes sense not to test, the
manager may exclude the code from SonarCloud's coverage, so that its gate can pass. The manager decides which.

## 2026-12-24: how we write about bcachefs

Owner decision (Thomas, 2026-12-24): whoever works on bcachefs and reads this repository shall not get a bad impression. We
build on their work and may be wrong. So documents, comments, commit messages and the app's texts say what we did and what we
saw, not a verdict; no criticism of the design. What a user must know stays, in neutral words. At the
owner's request the wording of the entries of 2026-12-22 and 23 was changed for this; what they decide is the same.

## 2026-12-24: an information icon beside the damage message

Owner decision (Thomas, 2026-12-24): beside the message that damage was found stands an information icon with a short explanation,
no wall of text. Its text is written later; until the owner releases one, none goes into the code or the documents.

## 2026-12-24: the queue for heavy jobs, worded for everybody

Owner decision (Thomas, 2026-12-24), changes the wording of "heavy jobs run one at a time" (2026-12-22): AGENTS.md no longer names a
script of another project, which others do not have. Where a computer has a queue script, heavy jobs go through it; otherwise the
command runs directly. On the owner's computer nothing changes.

## 2026-12-24: the manager pushes to GitHub

*Replaced by "tests run on GitHub, on a test branch first", 2026-12-30, for what has to pass before a push.*

Owner decision (Thomas, 2026-12-24), replaces "the owner pushes": the managers of the three projects push to GitHub themselves, `main`
included, with an account of their own that is a collaborator. Only what passed the project's checks, only the project's own
repository, never by force and never rewriting what is pushed; look at GitHub's checks afterwards. A push is public at once: no
secrets, no private data. Workers and cloud computers do not push. Tags, releases and settings stay the owner's.

## 2026-12-24: build output goes to `/var/tmp`, `/tmp` keeps small files that must survive

Owner decision (Thomas, 2026-12-24): build output does not go into `/tmp` any more, only below `/var/tmp`, which is an external
USB SSD. `/tmp` stays a named volume on the internal SSD, so that what is there survives when the external one drops out, as
on 2026-12-23 after another drive was plugged in. For this project: whatever can be made again (builds, test images, logs) goes to
`/var/tmp/abfs`; notes and small scripts of a session may be in `/tmp`; what must last is committed.

## 2026-12-23: the details of the rescue design are approved

Owner decision (Thomas, 2026-12-23): yes to the three details of the zip (a text file of what is missing, its size shown before
it starts, an unfinished one is deleted) and to the rest of the design as told to the owner. So what the entries of this day
below mark as "filled in by the manager" is the owner's decision too.

## 2026-12-23: two kinds of doubtful files, a stick not removed safely, all rescued files as one zip

*Replaced by "files that cannot be verified open, and it is said once" and "nine messages say what happened", 2026-12-29, for files that cannot be verified and for the stick not removed safely.*

Owner decisions (Thomas, 2026-12-23), the first four made for all three systems; they change the entries below.

- **Two kinds, always counted apart:** "3 files are damaged, 30,000 cannot be verified." *Damaged*: the file's own data fails
  its checksum, cannot be read, or something is known to be missing. *Cannot be verified*: it reads well, but the part of
  the index that leads to it fails its checksum. By default neither is copied; rescue gives both.
- **Names, the ending last so that a file opens as usual:** `photo.jpg.incomplete` for a damaged file (as before),
  `photo.unverified.jpg` for one that cannot be verified, `photo.recovered-DATE.jpg` for a previous version. The last
  replaces `NAME.older-DATE`.
- **"This stick was not removed safely":** a note when the stick is opened, with the time up to which everything was saved.
  Not an error: the files can be used. "Everything is fine" is said only if nothing damaged was found; "were lost" only with
  a sign of a later write that was cut off.
- **"Check this disk" and the list** give both numbers, the two kinds apart.
- **On our rescue screen** (proposed by the manager, the owner said yes): the choice of three is for damaged files only; files
  that cannot be verified are in the rescue entry anyway. Windows has no such choice, it can save several versions.
- **The guide** says: copy first, and repair only a copy.
- **All rescued files as one zip** (for this app): a button beside the list of damaged files saves the whole set into one zip,
  at a place the user chooses, with the folder structure of the disk, since names can occur twice.

Filled in by the manager, told to the owner: the zip holds the same names as the rescue entry and a text file that lists
each file and what is missing in it; before it starts, the app says how large it gets; one that was not finished is deleted.

## 2026-12-23: getting deleted files back is on the roadmap

Owner decision (Thomas, 2026-12-23), settles what the entry below leaves open: undelete is wanted and will be built, after the
recovery of damaged files or whenever there is time. It has no priority. First the trial of `journal_rewind`.

## 2026-12-23: a list of the damaged files in the app, with view and download

Owner decision (Thomas, 2026-12-23): a button on the app's screen opens the list of damaged files.

- **Each row:** the file's name on the left; on the right the date of the previous version, if one can be read.
- **Each file has "view" and "download",** so that the user can check whether it is still usable. No file manager of our own
  is needed for it.
- **Deleted files:** the owner asked whether they can be got back. By upstream's manual yes, within limits: *Manual rewind*
  in `doc/bcachefs-principles-of-operation.tex` names `journal_rewind` with `nochanges` "for attempting to recover recently
  deleted files". Limits it names: how much the journal still holds; space that was used again is lost; not for `nocow`
  data; the disk must have been written with `journal_transaction_names` (on by default). Not tried here; it belongs to
  the trial for "an older state later" below. Whether the app gets it is not decided.

Filled in by the manager, told to the owner: a download from this list is a copy the app makes itself. So there it can
keep R2, R3 and R6 in full: it sees every error and the end, and gives the name. "View" of a rescued file says that
the file is damaged. The result of a check is "no damage found", never "clean" (Q3, 2026-12-22).

## 2026-12-23: the rescue entry and its choices on the screen

Owner decision (Thomas, 2026-12-23), question 2 of [plan-damage](plan-damage.md) section 9: yes, "Rescue: *stick*" is an
entry of its own beside the stick, whose normal entry stays as it is (damaged files fail there). Replaces the two
switches in "damaged files: an error by default, two rescue modes in the settings" below. The screen has for rescue:

- **One choice of three (radio buttons), how to rescue,** each with the number of files it can give back in brackets:
  1. *previous version*, **the default**; the number, and the date of that version;
  2. *fill damaged parts with zeroes*;
  3. *ignore checksums*, with its warning (R5: still separate, never part of 2).
- **A tick box "show all files"**, off by default: the entry then holds only the damaged ones.
- **Not everything has to work at once,** but the screen is laid out for all of it from the start.

Filled in by the manager, told to the owner: the numbers are known only after "check this disk"; before that the screen says so
instead of a number. A choice that is not built yet, or gives back nothing, is shown but cannot be chosen, and the next
one is the default. With "show all files" undamaged files keep their names; the names `NAME.incomplete` and
`NAME.older-DATE` stay for the others.

## 2026-12-23: a "check this disk" button, and what its result offers

Owner decision (Thomas, 2026-12-23), question 1 of [plan-damage](plan-damage.md) section 9: yes, the app gets a check that
reads the whole disk. When it is done, a notification tells how many files are damaged **and what the user can do**.

- Later, with the older state (entry below), it also says how old the newest state is in which the damaged files are whole, for
  example: "5 damaged files. A version of 2026-12-09 can be read." The user shall know: what I had then is still there,
  only what came after may be lost.
- The app says so only after it has read that older state and found the files whole, never from its date alone.

Read in the engine the same day, not tried: `journal_rewind_info` lists the states one can go back to, with date and time; the
engine keeps 4% of the disk's space undiscarded for it (`journal_rewind_discard_buffer_percent`). How far back that goes
depends on how much was written since; nobody has measured it.

## 2026-12-23: damaged files: strict by default, only the damaged ones, an older state later

*Replaced by "files that cannot be verified open, and it is said once", 2026-12-29, for files with only a doubtful index entry.*

Owner decisions (Thomas, 2026-12-23), made with the manager of winbcachefs for all three systems; add to R1 to R8 below.

- **Strict (to R2):** a file under its own name must be trustworthy; nobody can search thousands of files for the few bad
  ones. A file also counts as damaged when only the index entry that leads to it is doubtful: its btree node fails its
  checksum and there is no good copy, even if the file looks whole. The price: one flipped bit can hold back many good
  files. Rescue still gives them.
- **Only the damaged files (to R4):** rescue has a choice to copy only the damaged files, for a user who has the good ones.
- **How the end reads (to R3):** short, numbers and not the names again: "1195 files copied", "5 damaged files skipped",
  and where the list is. *Skipped* is the word for a damaged file that was not copied; what is only not supported, such
  as links, comes after and gets other words. No vague warning about the copied files: strict makes it needless.
- **R4 also tells** that a rescued file can hold old or misplaced data.
- **Later: an older state.** Reading the disk as it was some time ago, when the newest state is damaged; wanted, in
  ROADMAP. Such a file gets a tag with the date of that state, for example `NAME.older-2026-12-22_1530`, never its real
  name and not `.incomplete`. Open: how far back the engine's `journal_rewind` goes, and whether it works read-only.
- Ignoring the checksums of metadata is not planned.

## 2026-12-23: damaged files behave the same on Windows, Android and macOS (R1 to R8)

Owner decision (Thomas, 2026-12-23), adds to "damaged files: an error by default, two rescue modes in the settings" below.

- R1: damage never looks like success; an answer that may be wrong or incomplete comes with an error the user sees.
- R2: by default a damaged file is not copied, not even its beginning; all others are. Never silent zeroes.
- R3: at the end the user learns which files were not copied or not completely, what was lost before what was skipped.
- R4: rescue only on request: all that can be read, gaps are zeroes at their place, the user learns how much is missing.
- R5: ignoring checksums is a separate second choice, never part of rescue alone, with a warning in plain words.
- R6: a rescued file is called `NAME.incomplete`, never by its real name.
- R7: nothing is overwritten, nothing is repaired; the disk is only read.
- R8: the same words everywhere: damaged, incomplete, rescue, ignore checksums; the guide says: copy a dying disk with
  `ddrescue` first.

Where the app cannot meet a rule because another app does the copying, it says "cannot" and why; the rule stays.

## 2026-12-22: nothing encoded, only what a person can read (the full rule)

Owner decision (Thomas, 2026-12-22), replaces the shorter entry "no encoded code" below.

- **No encrypted or encoded code or data,** base64 included: above all in the repository, but also in files passed
  between sessions and in what a cloud session sends back. Checksums are fine.
- **The only exception, as a last resort:** data that a test really needs, where the encoding cannot be avoided. It is
  a smell to whoever stumbles across it, so the reason must be valid and well explained right beside it.
- **Every exception** can be turned into plain text easily, or generated again with exactly the same bytes. It has
  (1) a comment beside it: what it is, why it cannot be readable, where it came from, which script handles it; and
  (2) a readable script in the repository with `show` (prints the content as plain text) and `check` (generates the
  data again and compares it byte for byte). A description alone is not enough: the script is run.
- **Instead of encoded data:** the test makes its data, or a script names each byte it changes. For a crash input: the
  commit, test target and seed that find it, or a short script that rebuilds the damaged image.
- **Ordinary binary app files,** such as icons: list them for the owner and ask; do not delete them.
- Git history that is already pushed is not rewritten.

Checked the same day: no base64, no binary patch, no tracked binary file, no exception needed.

## 2026-12-22: files from the cloud computer come through one private artifact

Owner decision (Thomas, 2026-12-22): files between the cloud computer and here go through one private Claude
artifact, "abfs exchange", whose files are replaced each time. Tried the same day: a script arrived with the right
checksum; replacing and removing a file needs no approval, deleting an artifact asks the owner every time. So it is
kept, not deleted. It holds no secrets (old versions stay in its history), only readable code, and every file is
checked, tested and committed here. If GitHub becomes more practical, the owner makes an account for it.

## 2026-12-22: notes on the engine are shared among the three projects

Owner decision (Thomas, 2026-12-22): whoever notes something about the engine shares it with the other two projects without
asking first; what is uncertain is said there.

## 2026-12-22: the app's first languages

Owner decision (Thomas, 2026-12-22): English, German and Spanish. As for Q7 below, the owner gets the approximate
lines of code before this is built.

## 2026-12-22: goal 6, a notification for the connected stick, and the settings

*Replaced by "a notification for a stick that nobody can read", 2026-12-28, in part: none for a stick that Android reads.*

Owner decision (Thomas, 2026-12-22), the two answers still missing for [plan-goal6](plan-goal6.md) section 8.

- **Q6 = b, and more:** while a stick is connected the app shows a notification, which also keeps the app running
  so that the disk stays available. It says the basics: what is mounted, the file system, also when it is one we
  cannot read, and the size of the stick. A button "Open" opens the file manager at the disk.
- **Q8 = a:** light or dark, the log, "About".

Reason: nothing is more annoying than knowing that something happened and not finding where the files are. The
Java this needs (a service and the notification) is approved with it; it stays as small as Android allows.

## 2026-12-22: the newest egui, with a small helper of our own

Owner decision (Thomas, 2026-12-22), replaces Q1 of the entry below: use the recent egui (0.38.1 today) if the
Apache-2.0-only `unicode-general-category` can be replaced by a small helper of ours that is surely right.
Found the same day: egui asks it one question, "is this a combining mark", and already brings
`unicode-properties` 0.1.5 ((MIT OR Apache-2.0) AND Unicode-3.0), which answers it. The helper is a crate of the
same name with one function that passes the question on, put in by `[patch.crates-io]`; no table of our own.
No other library of egui and egui_glow 0.38.1 is Apache-2.0-only (`cargo metadata`, Android target). The step that
adds it compares helper and original for every character, and raises `log` and `smallvec` in the engine's lock
(our lock patch). The stricter licence check stays.

## 2026-12-22: goal 6, the answers to the plan's questions

Owner decision (Thomas, 2026-12-22), on [plan-goal6](plan-goal6.md) section 8. Questions 6 (disk in the
background) and 8 (settings) are not answered yet.

- **Q1 = a:** egui 0.34.3, and the stricter licence check.
- **Q2 = a:** the Java-Rust contract and the Java grow as in the plan's section 3; a crash of only the drawing
  code does not stop other apps from reading.
- **Q3 = a:** careful wording about a disk's state, never "clean" or "healthy".
- **Q4, other than recommended:** tests must be able to fetch the log without the owner, from logcat or from a
  file in the app's own folder. The less the owner is needed for testing, the better.
- **Q5 = a, and more:** also name the other major file systems, among them those of macOS and btrfs, as long
  as it means checking a few bytes and not pulling in much code.
- **Q7: wanted if it stays reasonable.** Screen reader support must not complicate the app much. Several languages
  matter more to the owner than the screen reader; both are welcome within reasonable limits. Before either is
  built, the owner gets the approximate lines of code.
- **Q9 = a for now.** In the final version a folder with a damaged entry opens, and the user gets as much of
  the data as possible, as in winbcachefs: a rescue mode that fills damaged parts with zeroes, and one that
  also ignores wrong checksums. How the app offers this is open.
- **The stick run:** the manager picks a sensible time; the owner is present. An
  exFAT stick may be read in it as well (read only, as in E12).

## 2026-12-22: heavy jobs run one at a time, at the lowest priority

Owner decision (Thomas, 2026-12-22): the owner uses the computer while the agents work.

- **Every build, test and fuzz run** goes through `/workspaces/bcachefs/winbcachefs/scripts/heavy.sh COMMAND`.
  It sets the lowest priority and lets only one heavy job run at a time, across the Windows and the Android
  project. Every worker is told so.
- **In the background, with a log:** waiting for the lock counts against a foreground command's time limit.
- **A test that fails only because of a timeout** is reported to the owner; the test is not weakened.

This project uses the script where it is and changes nothing in winbcachefs.

## 2026-12-22: two manager sessions, one turn

Owner decision (Thomas, 2026-12-22). The owner has two accounts, and each may have a manager session
open in this project. Only one manager works at a time; the other waits.

- **The turn.** A small state file outside git, in `$(git rev-parse --git-common-dir)/manager/`, says who
  has the turn, since when, the last sign of life and a one-line note; an append-only log beside it
  records every handover. A manager's name there is the base name of `CLAUDE_CONFIG_DIR` (the default
  folder's name if it is not set).
- **Only the manager with the turn** changes files, commits or starts workers. The other may read and
  answer the owner's questions.
- **Usage limits stay out of the repository.** Each manager keeps its own limit, and how it reads its usage,
  in its private notes. (Owner, later the same day; the numbers first written here were removed at the
  owner's word.)
- **At the limit:** stop the workers, commit what is finished and passes, write what is left into HANDOFF,
  give up the turn, tell the owner. No big piece of work is started shortly before the limit.
- **Waiting:** check every few minutes, in a background loop, whether the turn is free and the own usage is
  below the own limit. Then take the turn, and first read HANDOFF, the work queue and `git log` again.
- **No sign of life for 20 minutes** means the other manager was cut off. The turn may then be taken, after
  a look for uncommitted changes, leftover worktrees and running workers.
- **Both at their limit:** both wait; the one whose window resets first goes on.
- **No account names or email addresses** in the repository.
- **The script:** winbcachefs is building a tested one, `scripts/manager-turn.sh`; it is copied here once it
  is finished there, none is built here. Until then the owner says who works, and a manager that is not
  sure it has the turn asks before it changes anything.

Reason: the owner needs one account for studying, and two managers must not write at the same time.

## 2026-12-22: a manager runs the project, workers do the work

Owner decision (Thomas, 2026-12-22): this project works as macosbcachefs does. The owner talks only
to a manager session; a new session told to be the manager picks up the role by itself, from this
repository alone: state, plan, pitfalls, next step, how to run workers. The manager uses subagents
for the work, and says by itself when a clean manager session is due. Written down in
[manager.md](manager.md) and [worker.md](worker.md). This is the standing request to use subagents.
It replaces the earlier way of working, in which a manager outside the repository started each
session; "sessions" in older entries are today's workers. Commit trailers name the model that did
the work, so the second fixed line of 2026-12-16 *commit trailers* is no longer added. Reason:
small, clean contexts, and no knowledge outside the repository.

## 2026-12-21: standing rules, written down so any session or CLI has them

Owner rules (Thomas, given in the brief of session docs-cli-ready), with the date the owner gave
where the brief gives one. Rules already in this file are not repeated: only real goals, nothing
with root, no long shots (2026-12-15, *the founding decisions*, Scope); every contract change and
every case where code cannot meet a contract is reported to the owner (2026-12-16, *decisions and
contracts*). Reason: the repository alone must carry every rule a human or any CLI agent needs.

- **Pushing (2026-12-20).** The owner pushes; an agent never runs `git push`. Sharpens "the owner
  pushes" of the founding decisions.
- **The tablet.** Tests on the owner's tablet run only with the owner's knowledge, and no
  emulator is used. Adds "with the owner's knowledge" to 2026-12-15 *device tests on the owner's
  tablet*.
- **Upstream.** Nothing goes upstream, and nobody contacts upstream (Kent Overstreet, or a crate's
  maintainers), without the owner's go.
- **Deferred until the owner's go:** moving the upstream pin and running the canary against a new
  pin; review-goal4 finding 45; offering patches upstream; G2 (the linux-keyutils fix); the licence questions of G15
  and G17, decided before any publication (as 2026-12-16 *licences*).
- **Small steps (2026-12-18).** Changes to upstream code stay small, traceable integration points
  (the series in `patches/`). Work is done in small steps, each with its own commit and its own
  check.

## 2026-12-21: the scripts use `[[ ]]`; shell:S7688 is no longer suppressed

Owner decision (Thomas, given in the brief of session sh-double-bracket): the bash scripts
(`scripts/*.sh`) test with `[[ ]]` instead of `[ ]`, which satisfies SonarCloud rule shell:S7688,
and its suppression (e1 in `sonar-project.properties`, owner approval 2026-12-20) is removed. The
other suppressions (e2 to e4) stay. Reason: fix what the rule asks for rather than suppress it.
Supersedes the S7688 part of the 2026-12-20 approval of the suppressions.

## 2026-12-21: a lock patch moves the engine past its advisories (G34)

Owner decision (Thomas, given in the brief of session g34-lock-patch): ctutils 0.4.4, rustix 1.1.6
and serde_json 1.0.157 are pinned in `bcachefs-tools/Cargo.lock` by a new patch in `patches/`,
following the series' conventions, and `tools/Cargo.lock` carries the same versions. The
temporary ignores of RUSTSEC-2026-0385, -0486, -0649, -0650 and -0659 (`tools/deny.toml`,
`.github/workflows/audit.yml`) are removed; no new ignore is added. Reason: the hosted audit
should fail on every advisory, and each of the three has a fixed patch release.

## 2026-12-21: a symlink to a directory opens as its target (review-goal5 Q2 = a)

Owner decision (Thomas, given in the brief of session g5-fix-g33), for review-goal5 finding 2
(G33: a symlink to a directory is listed as a folder that does not open): option (a), best
practice, done before the goal 5 checkmark. The row of a symlink to a directory in
`queryChildDocuments` carries the target directory's document id (`UUID:subvol:target_inum`) under
the link's display name and `MIME_TYPE_DIR`, so tapping it in Files or Total Commander opens the
target directory. The symlink rules stay as they are (relative, below the root, at most 40
symlinks); a broken, escaping or looping symlink stays left out, without a panic.
`isChildDocument` answers by the target's own directories. Reason: what a user taps must open.

## 2026-12-21: multi-configuration USB devices stay refused (review-goal5 Q3)

Owner decision (Thomas, given in the brief of session g5-fix-g33), for review-goal5 finding 5: a
USB device with more than one configuration stays refused, as session g5-fix-usb implemented
(`find_bot`, G31). No `GET_CONFIGURATION` request. Reason: the MVP reads ordinary sticks, which
have one configuration; refusing is the safe answer for the rest.

## 2026-12-21: document handles bound to the volume's open (review-goal5 Q1 = b)

Owner decision (Thomas, given in the brief of session g5-fix-replug), for review-goal5 finding 1
(a descriptor of an unplugged stick read again after replug, possibly another file's bytes):
option (b). Document ids stay stable (`UUID:subvol:inum`, no open generation). `Provider.open`
returns a handle bound to the current open of the volume, `Provider.read` takes that handle, and a
new `Provider.release` call frees it from `ProxyRead.onRelease`. When the volume closes (unplug),
every handle of that open fails for good, also after the same stick is plugged in again; a new
`openDocument` of the same id after replug works. [jni-boundary.md](../contracts/jni-boundary.md)
and [documents-provider.md](../contracts/documents-provider.md) change to match. Reason: apps such
as Total Commander store a root or document id as a saved location, and that location must still
work after the stick is unplugged and plugged in again, and after the app restarts.

## 2026-12-20: after goal 5: goal 6, G27, G30, shared test images, the stick's size

*Replaced by "nine messages say what happened", 2026-12-29, for the status "clean or damaged", and "a stick is opened only when Android has looked and found nothing", 2026-12-28, for G30.*

Owner decisions (Thomas, 2026-12-20; recorded 2026-12-21 from the brief of session
docs-cli-ready), carried into [ROADMAP.md](../../ROADMAP.md).

- **Goal 6, a minimal GUI:** the filesystem's status (clean or damaged); detection of NTFS, exFAT
  and a partition table if it is small, otherwise a roadmap item of its own (detection names
  what is on the stick; reading other filesystems stays no goal); export of the log and the
  errors; a settings gear at the top right; a button that opens the volume in the system file
  picker.
- **G27:** the MVP reads whole-disk sticks only (E6); partition tables are a roadmap item.
- **G30:** the app takes over the stick and detaches the kernel's usb-storage driver from it; no
  NotificationListenerService in the MVP.
- **Shared test images:** the shared repository `windwerfer/bcachefs-test-images` (made by the
  winbcachefs project) will hold the image generator. The kinds of `scripts/make-test-image.sh`
  map to its rows: smoke to `smoke`, compressed to `smoke-zstd`, encrypted to `smoke-encrypted`,
  many to `smoke-many`, usb-stick to `usb-stick`. This repository adopts it later.
- **The test stick:** if it is formatted again, it is made 5 GB. The owner formats it (AGENTS 1.2).

Reason: the brief gives none beyond the goals themselves.

## 2026-12-20: hosted CI on GitHub, SonarCloud, README badges (G9)

Owner decision (Thomas, given in the brief of session g9-ci-sonarcloud): the repository
(`https://github.com/windwerfer/androidbcachefs`) gets the same GitHub CI checks, CI-based
SonarCloud scan and top-of-README badges as winbcachefs: `ci.yml` (the gates of `scripts/ci.sh`
that run on a GitHub runner), `build.yml` (the Android build and its checks), `sonarcloud.yml`
(project `windwerfer_androidbcachefs`, organization `windwerfer`; Automatic Analysis already
switched off and the `SONAR_TOKEN` secret already set by the owner), `codeql.yml`, `audit.yml`
(cargo audit, cargo deny) and `dependency-review.yml`, with `sonar-project.properties` keeping
`bcachefs-tools/` and build output out of the analysis. The owner pushes. This carries out the
"later" of 2026-12-16 "CI runner: a local script first"; `scripts/ci.sh` stays the local runner.
Reason: the repository is going public on GitHub, and the owner wants the same visible checks as
winbcachefs.

## 2026-12-20: `FLAG_SUPPORTS_IS_CHILD` and `isChildDocument` (contract change)

Owner decision (Thomas, given in the brief of session g5-s9c-finish): the roots carry
`Root.FLAG_SUPPORTS_IS_CHILD` (16) as well as `FLAG_LOCAL_ONLY` (2), root flags 18, and
`Provider.isChildDocument(parentDocumentId, documentId)` is implemented, backed by Rust over JNI.
[documents-provider.md](../contracts/documents-provider.md) and
[jni-boundary.md](../contracts/jni-boundary.md) change to match. Reason: the owner opened the USB
stick on the tablet (TB336FU, Android 16; the app logged the root open, read-only), but Total
Commander asks for a folder with `ACTION_OPEN_DOCUMENT_TREE`, and the system picker hides every
root without `FLAG_SUPPORTS_IS_CHILD` from that request; with it, apps that use tree URIs can
browse a bcachefs volume.

## 2026-12-20: a debug-only JNI call for E11's image root

Owner decision (Thomas, given in the brief of session g5-s8-provider): the contract change to
[jni-boundary.md](../contracts/jni-boundary.md) for E11's debug-build-only image root is approved.
A JNI call opens an image file as a root; it exists in debug builds only and is absent from release
builds; jni-boundary.md marks and documents it as debug-only, with a revision-history row. Reason:
E11 (2026-12-19) asks for a root from an image so the provider is tested on the tablet without a
stick, and the boundary had no call to open an image file.

## 2026-12-19: goal 5, plan-goal5 E1-E13

Owner answers to E1-E13 of [plan-goal5.md](plan-goal5.md) (section 6): all thirteen follow the
plan's recommendation. E2 and E7 are contract changes the owner accepted; the text of
[jni-boundary.md](../contracts/jni-boundary.md) and
[documents-provider.md](../contracts/documents-provider.md) is changed in S7 and S8 (plan section
5), not before. Reason: the plan's reasons for each.

- **E1 (S1):** Rust talks to the USB device through the `UsbDeviceConnection`'s fd with usbfs
  ioctls (plan 1.4, A); the jni-boundary USB row stays as it is.
- **E2 (contract change, S7):** jni-boundary.md: (a) the boundary for goal 5 is hand-written over
  jni-sys, not uniffi; (b) Java passes the fd only, Rust reads the descriptors and finds the
  interface and endpoints; (c) the new calls: open a USB device, close, roots, document, children,
  size, read at offset, status text; (d) Rust throws what Android expects at each entry
  (`FileNotFoundException` in queries, `ErrnoException(EIO)` in proxy reads,
  `UnsupportedOperationException`), the contract's error kind in the message.
- **E3 (S4):** rustix's ioctl API in `usbfs.rs`, rustix a dependency of `tools/block-source` on
  Android and Linux; no new crate in the lock (checked by `scripts/licences.sh`).
- **E4 (S2):** the new crates (`usb-sim`, `fs-read`, `android-glue`, `app/rust`) in the `tools/`
  workspace, the app at `tools/app/`, package `org.androidbcachefs`.
- **E5 (S8):** `openDocument` gives a descriptor by `StorageManager.openProxyFileDescriptor`.
- **E6 (S5):** the MVP reads a whole-disk filesystem only; MBR and GPT parsing after goal 5 (G27).
- **E7 (contract change, S7):** documents-provider.md: a symlink is shown as its target when it is
  relative and resolves below the root, at most 40 links deep; absolute targets are left out. MIME
  from the extension in Rust (a small table, `application/octet-stream` otherwise).
- **E8 (S5, S8):** the Java growth of plan 1.2 is accepted: the smoke activity's USB mode, and in
  the app `MainActivity`, `UsbVolumes`, `Provider` and the proxy callback; every method one call
  into Rust; no Java library in the APK; reported by `scripts/licences.sh`.
- **E9 (S8):** the MVP's UI is a status text written by Rust; no egui in goal 5.
- **E10 (S8):** no foreground service in the MVP; S9 measures whether the roots survive (G29).
- **E11 (S8):** a debug-build-only root from an image in the app's files directory, started over
  adb.
- **E12 (S5, S9):** the test device: a **Generic USB flash drive, 60 GB, 122,880,000 blocks of 512
  bytes**, verified empty by the owner. The owner formats it as in plan-goal5 section 3.4; the app
  only reads it, in S5 and S9. No session writes to it or opens it otherwise (AGENTS 1.2).
- **E13 (S9, S10):** the sessions in the order of plan section 5; the review S10 runs before goal
  5 is called met.

## 2026-12-19: review goal 4, findings 44, 41 and 18

Owner answers to the questions of session goal4-fix-j ([review-goal4](review-goal4.md)).

- **Finding 44:** the block-source contract's error table gains a sixth kind, `Geometry` (the
  size, block size or transfer limit is not a source's; `EINVAL`), matching patch 0006. Reason:
  the contract says the error names its kind, and a bad geometry is not an out-of-range read.
- **Finding 41:** code-quality rule 7 says how sourced shell files differ: `# shellcheck
  shell=bash`, an SPDX line and what they set; no shebang or `set`. Reason: they run in the
  caller's shell, which already has both.
- **Finding 18:** engine stderr goes to logcat inside the JNI library, with `libc` or `rustix` as
  a direct dependency of our crate (both already in the engine's tree, MIT/Apache-2.0). Reason:
  the engine's messages are otherwise lost on Android. Implemented by its own session (E).

## 2026-12-17: drop Kotlin; the app side is Rust, egui for real UI, minimal Java glue

Kotlin is dropped completely. The app side is Rust, with egui for real UI later, plus minimal Java
only where Android requires it (an Activity, loading the native library). This supersedes
"the Kotlin layer stays thin" (2026-12-16): the rule becomes "the Java glue stays minimal", and its
size is reported in the same way. Reason: one language for the app's logic, no Kotlin toolchain or
kotlin-stdlib in the build or the APK.

## 2026-12-17: block-source hook, plan-g10 D1-D9

Owner answers to D1-D9 of [plan-g10.md](plan-g10.md) (*Decisions for the owner*). D1-D4 and D6-D9
follow the plan's recommendation; D5 takes the alternative. D1 and D2 are contract changes the
owner accepted; the text of [block-source.md](../contracts/block-source.md) is updated in S3, not
before. Reason: the plan's reasons for each; for D5, a panic poisons the engine (jni-boundary.md),
so a source-backed device must not panic on `fd()`.

- **D1 (contract change, S1):** `size()` and `logical_block_size()` are plain values, checked once
  at construction (the constructor returns the `Result`); only `read_at` returns a `Result`.
- **D2 (contract change, S1):** `close` is `Drop` only: the last holder's drop releases the file or
  USB interface; a release error is logged by the source, not returned.
- **D3 (S1):** the trait and the bio layer live in new upstream files `os/block_source/` in our
  patch series; our sources (`FileSource`, later USB) live in our own crate `tools/block-source`.
- **D4 (S2):** an open asking `BLK_OPEN_WRITE` on a source gets `EACCES`, so the engine's own
  fallback retries read-only.
- **D5 (S2):** `BlockDevice::fd()` returns `Option<BorrowedFd>` (`None` for a source-backed
  device). No panic. The four CLI call sites (`src/commands/dump.rs`, `image.rs`,
  `kill_btree_node.rs`, `src/wrappers/sb_display.rs`) are updated in S2.
- **D6 (S2):** a flush bio (or `REQ_PREFLUSH`/`REQ_FUA`) on a source completes as success with no
  IO; writes, discards and other ops fail with `BLK_STS_IOERR`.
  - *Added 2026-12-18 22:58 CET (owner, "ok, dann der patch"):* the engine's flush, an empty
    `REQ_OP_WRITE` with `REQ_PREFLUSH`, is treated as a flush, by a new patch (0009) in
    `os/block_source/bio.rs` only; a write that carries data stays refused, with or without
    `REQ_PREFLUSH`.
- **D7 (S4):** Android `FileSource` reopens `/proc/self/fd/N` with `std::fs::File::open`
  (`O_RDONLY`, std only, no new dependency); the caller's descriptor is untouched.
- **D8 (S3):** the block-source.md *Read-only* section is updated in S3 as a factual correction.
- **D9 (S3):** the `Source` arm is `#[cfg(not(kernel))]`; the kernel build of `fs/` stays unchecked
  until the hook is offered upstream.

## 2026-12-16: images written by the kernel: later

Owner answer to the ask part of review-1 R16. An image written by the bcachefs kernel driver would
be made once on a Linux PC by the owner; not now. Recorded in gaps.md G14.

## 2026-12-16: licences

Owner answer to review-1 R18 and gaps G15 and G17: no decision yet, as nothing is distributed. The
licence questions (kotlin-stdlib's Apache-2.0 in the APK, uniffi's and JNA's licences) are decided
before any publication. An inventory of what the `.so` and the APK contain is made now
(`docs/licences.md`).

## 2026-12-16: Rust pin

Owner decision, answering review-1 R14. Keep Rust 1.100.0 while nothing conflicts; move it only when
upstream requires it or the canary shows a break, and record the reason. The policy is written in
[android-build.md](../android-build.md).

## 2026-12-16: tablet clean-up

Owner decision, answering review-1 R10. `scripts/android-smoke.sh` uninstalls the app at the end by
default, which removes what it put on the device (the image and the results in the app's own
files directory); `--keep` leaves it. The test-images contract describes how the script sends an
image today (`adb shell -T` and run-as).

## 2026-12-16: decisions and contracts

Owner decision, answering review-1 R7. This file holds owner entries only; the engineering choices
of sessions move to [choices.md](choices.md), with their dates and text. A contract's factual
sections (status, *Checks* lines, file paths) may be corrected without a decision when the revision
row says "factual correction". Any change of what a contract requires, and any case where code
cannot meet a contract, gets a line in HANDOFF.md's "For the owner" section with the reason: the
owner wants to know of every such change.

## 2026-12-16: panic policy: catch, then poison

Owner decision, answering review-1 R5 and gap G11. Panics keep unwinding in the app's library; the
boundary catches them. The first caught panic marks the engine poisoned: that call and every later
call return an error to Kotlin (in the smoke test, `EngineException`, whose message names the
poisoning) instead of running the engine again, because after a panic its state is unknown. Also
recorded in the JNI boundary contract: all engine work runs on one native thread that never exits
(gap G18). Recorded from the fix-3 brief, which gives no further reason.

## 2026-12-15: the contracts, first version

Asked for by the structure-1 brief: `docs/contracts/` with code-quality (adapted from winbcachefs,
plus Kotlin rules), block-source, jni-boundary, documents-provider and test-images, all draft. From
now on a contract changes only by an entry here (contracts README, rule 1).

## 2026-12-15: a SIGSYS handler is rejected; the engine does not make the killed calls

Owner decision, after the probe of 2026-12-14 ([seccomp](../probes/seccomp.md)).
In an app, io_uring and keyring syscalls kill the process with SIGSYS. A handler that turns the kill
into ENOSYS works (the probe shows it) but is rejected: it is installed for the whole app process
and would change what every other library in it sees. Instead, on Android the engine never makes
those calls: `blkdev.rs` takes synchronous IO without trying `IoUring::new`, `keyring.rs`
`request_key` returns ENOKEY without `keyctl` (and `revoke_key` in `checksum.rs` is looked at too),
and the app passes keys directly. The two patches are built and proven in roadmap goal 3 (an app on
the tablet reading an image file), not in a separate test.

## 2026-12-15: licence and distribution

The engine is GPL-2.0, so the APK is too. Store distribution (Play Store or any other) is out of
scope until the owner decides it.

## 2026-12-15: device tests on the owner's tablet, no emulator

Device tests run on Thomas's Lenovo tablet (TB336FU) over adb. No emulator: his computer is too
slow for one. He plugs the tablet in; the adb server runs on his host
(`export ADB_SERVER_SOCKET=tcp:host.containers.internal:5037`).

## 2026-12-15: the founding decisions

Recorded from the structure-1 brief; they held from the start of the project. Where no reason is
given, the brief gave none.

- **Goal and promise.** Read bcachefs on Android from a normal app. The product is read-only. Write
  support is "later, not planned": no document promises it or gives it a phase or a date.
- **Scope.** A normal app reading a USB OTG disk through the Android USB host API. Root, Shizuku,
  FUSE, kernel modules and other filesystems are not goals: no document gives them a stage, a phase
  or a promise. Reason: only real goals, nothing that needs root and no long shots.
- **Engine.** bcachefs-tools userspace (Rust), the upstream commit pinned in `UPSTREAM`. Changes to
  upstream only as a minimal series in `patches/`.
- **Languages.** Rust for the core, the block backends and mass storage (SCSI over USB bulk). Kotlin
  only for the thin Android layer (USB permission, DocumentsProvider, UI), joined over JNI, uniffi
  preferred.
- **Toolchain.** NDK r27c, API 29, `aarch64-linux-android`; the environment is in
  `/var/tmp/abfs/env.sh` (see gap G3).
- **Pushing.** The owner pushes.
- **Repository location.** The repo lives in `~/androidbcachefs` for now (`/workspaces` is
  root-owned, see [pitfalls](../pitfalls.md)).
