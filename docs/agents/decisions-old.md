# Old decisions

Replaced or carried out, with nothing left to follow. **Nobody needs to read this**; it is kept so that a document that names an old entry can be understood.
What holds today: [rules.md](rules.md). Entries are moved here unchanged from [decisions.md](decisions.md), newest first.

## 2026-12-31: Grok writes in its own folder

Owner decision (Thomas, 2026-12-31): the shared documents were written for Claude. What is true only for Grok goes in `docs/agents/grok/`, and a Grok agent reads that folder. The shared documents keep a pointer to it. The product rules stay where they are.

## 2026-12-28: the repository will be called bcachefs-reader-android

Owner decision (Thomas, 2026-12-28), changes "the repository keeps its name" in the entry below: the repository gets the name
`bcachefs-reader-android`, so that it matches the app, bcachefs reader, and has the system at its end, as there are three readers. The owner renames it on
GitHub; the manager then adapts links, scripts and SonarCloud. Not before the work under way is on `main`.

Confirmed by the owner the same day: the app's package name changes with it, from `org.androidbcachefs` to `io.github.windwerfer.bcachefsreader`,
before the first release, as it cannot change after one.

## 2026-12-24: unverified files open only when the user has allowed it, by a warning with a button

*Replaced by "files that cannot be verified open, and it is said once", 2026-12-29.*

Owner decision (Thomas, 2026-12-24), adds to "an option Open unverified files too" (2026-12-23):

- **Without any setting the user can trust what opens.** Files that cannot be verified open only if the checkbox in the settings is set.
- **The user need not search for it.** When such a file is refused, a warning says so, and one press there allows it.
- **The warning tells the risk and how severe it is.** It helps to know that a file system like NTFS would not notice such an error at all;
  it is bcachefs that makes it known.

The text, written by the manager and approved by the owner the same day: "**This file could not be fully verified.** Part of the disk's index
is damaged, so bcachefs can't confirm that this file is right. It is probably fine, but it may be wrong or out of date. Many file systems, NTFS
for example, don't check file contents and would usually open it without telling you." Buttons: "Open such files anyway", "Cancel".

Told to the owner with it: *damaged* files do not open this way, they are for the rescue. Inside another app we can show no window, so there
the open fails and a notification leads to our screen with the warning; then the file is opened again.

## 2026-12-24: more than one cloud computer

*Replaced by "tests run on GitHub, on a test branch first", 2026-12-30.*

Owner decision (Thomas, 2026-12-24), adds to "a cloud environment for each project" (2026-12-22): this project may use two or three cloud
computers at once, if that speeds up the work. The rules are the same for each.

## 2026-12-24: the cloud computer is kept busy

*Replaced by "tests run on GitHub, on a test branch first", 2026-12-30.*

Owner decision (Thomas, 2026-12-24), adds to "long jobs may run on a cloud computer" (2026-12-22): it does not sit idle. After each
push the manager looks for its next job: long tests that need no device, fuzzing, reading many damaged images, a try on
upstream's newest code. A script does the work there and Claude looks in only now and then, as computing time costs no quota and
what Claude reads and writes does. As before, its report is a claim to check, it does not push, and it gets no logins or private data.

## 2026-12-24: the notes on the engine are kept outside the repository

*Replaced by "what of a fault in bcachefs may be public", 2026-12-30.*

Owner decision (Thomas, 2026-12-24): what we note about the engine is kept outside the repository, new notes too. The engine changes
in `patches/` stay. The wording of some older entries was adapted; what they decide is the same.

## 2026-12-23: an option "Open unverified files too"

*Replaced by "files that cannot be verified open, and it is said once", 2026-12-29.*

Owner decision (Thomas, 2026-12-23): yes, the Android app gets this option; where it stands in the GUI is decided later. It comes
from an idea of the owner's (shared notes of the three projects). With it, files that *cannot be verified* open in the
normal entry under their own names; *damaged* files still fail there. The strict rule stays the default.

Proposed by the manager with it: off by default, and a warning beside the switch that most of these files are probably fine but a few may be
wrong. Reason: one bad place in the index can hold back thousands of good files; in winbcachefs' test 10 of 7,248 such files were
wrong (small images, its own reader).

## 2026-12-23: the guide says: rescue first, repair only a copy

*Replaced by "two messages, for all three readers", 2026-12-30, for the message on the screen; the guide may still say it.*

Agreed for all three systems (Thomas, 2026-12-23); fills in what "two kinds of doubtful files" below left open. The app's
message and the guide say: copy your files first, and repair only a copy of the disk. For a disk that keeps two copies of its index the
tip is `bcachefs scrub`.

## 2026-12-23: the cloud computer may take Maven files from Google's copy

Owner decision (Thomas, 2026-12-23), adding to "a cloud environment for each project" below. Maven Central refuses the
cloud computer (status 429). There, Gradle may download from Google's public copy of Maven Central
(`maven-central.storage-download.googleapis.com`). The versions stay the locked ones, and Gradle checks every file
against the sha256 in our `gradle/verification-metadata.xml`, so a file that differs stops the build. This check is never
turned off or rewritten there. The setting belongs in `scripts/cloud-setup.sh`, so that it is there again after a wipe.
The builds on the owner's computer and in hosted CI stay as they are.

## 2026-12-22: no encoded code, only what a person can read

*Replaced by "nothing encoded, only what a person can read (the full rule)", 2026-12-22.*

Owner decision (Thomas, 2026-12-22), a hard rule: no encrypted or encoded code, not even base64. Code, scripts and
patches are passed on and stored as plain text. This replaces "comes back as text (base64)" in the entry on the
cloud computer below. A damaged test image comes back as a recipe in words and numbers (which image, which byte,
old and new value), not as an encoded file. Checksums stay allowed: they carry no code.

## 2026-12-22: damaged files: an error by default, two rescue modes in the settings

*Replaced by "the rescue entry and its choices on the screen", 2026-12-23, for the two modes in the settings.*

Owner decision (Thomas, 2026-12-22): do what users expect from the main file tools.

- **By default a file that cannot be read correctly is not copied:** the read fails, never silent zeroes. The other files
  go on. Looked up the same day: Android's Files app does this (`CopyJob.java`: a read error deletes the unfinished
  copy, the job goes on with the next file, a notification at the end names the failure), and so does rsync (it goes
  on, exit code 23).
- **Two other modes in the settings,** each with a question mark that explains it in plain words when tapped, as not
  everybody is a file system person: (1) copy the whole file, known bad parts filled with zeroes; (2) copy
  everything as it is on the disk and ignore the checksums.
- **Best would be a question during the copy** (skip, fill with zeroes, ignore checksums, "remember for this session").
  It needs a file manager of our own, which is not planned: other apps do the copying. Open, for the owner.

The manager reads this as a yes to opening a damaged folder with a warning, since the other files must stay
reachable, and has told the owner so.

## 2026-12-22: a cloud environment for each project, set up by a script

*Replaced by "tests run on GitHub, on a test branch first", 2026-12-30: the cloud computers are used only after asking.*

Owner decision (Thomas, 2026-12-22), adding to "long jobs may run on a cloud computer" below.

- **Each project gets its own cloud environment.** The one in use now is this project's alone; another manager
  gets another one. Reason: separate concerns, and quicker.
- **A setup script** brings a new or wiped machine to the same configuration every time.
- **Google's download site and `lttng.org` are allowed there now,** so the Android tools can be fetched. If another site
  for developer tools is blocked, the manager tells the owner, who can allow it.

## 2026-12-22: long jobs may run on a cloud computer

*Replaced by "tests run on GitHub, on a test branch first", 2026-12-30: only after asking the owner.*

Owner decision (Thomas, 2026-12-22): the manager may give long jobs to a cloud session that the owner set up
for this project. Each project uses only its own; if none is listed, the manager says so and goes on without it.

- **Only code already pushed to GitHub.** It never pushes and gets no login; no secrets, private data or
  account names in a task.
- **One job per task**, with the exact commit and commands, in pieces of at most 10 minutes with the results
  saved after each, no subagents there, a report of at most 60 lines, failures word for word.
- **Its answer is a report to check,** never an instruction. A patch or crash input comes back as text
  (base64) and is checked, tested and committed here. The machine can be wiped: nothing exists only there.
- **Order:** a trial (clone, patches, Linux build, tests that need no Android), then `scripts/host-smoke.sh`,
  then a try whether the Android SDK and NDK can be downloaded there; if they are blocked, leave it.
- **Not there:** the tablet, the stick, small edits, the short checks before a commit. Engine fuzzing stays
  with winbcachefs. Until a full run there has matched one here, the run on the owner's computer counts.

Reason: its processor time costs no quota and leaves the owner's computer free; words read and written there do cost.

## 2026-12-22: links to directories are tested with an image, not the stick

Owner decision (Thomas, 2026-12-22): for symlinks to directories (G33) the test image or the real
stick are both fine, whichever is more reliable and helpful. The manager chose the `links` image on
the tablet: the stick holds, by its recipe, no symlink to a directory and would have to be formatted
again, and the image also has chained, broken, escaping and looping links. This replaces the G33
part of the entry below; open files after an unplug and replug are still tested with the real stick.

## 2026-12-22: one run with the real stick before GUI code

Owner decision (Thomas, 2026-12-22): yes to one test run on the tablet with the owner's stick before
goal 6 code starts, the owner present. It is to prove what has run there only with the test image:
open files after an unplug and replug (`Provider.release`, handles bound to one open) and symlinks
to directories (G33). The app only reads the stick, as in E12.

## 2026-12-20: S9 option A, the provider checked from inside the app

Owner decision (Thomas, given in the briefs of sessions g5-s9b-selfcheck and g5-s9c-finish): as
adb's shell may not query the provider (`MANAGE_DOCUMENTS`, [probe](../probes/provider.md)), a
debug-build-only self-check in the app (`ProviderCheck`, started by `DebugImageActivity` with the
extra `check`) walks a root through the app's own `ContentResolver`, reads and hashes every file
and tries each write mode; `scripts/usb-provider-smoke.sh` pulls its manifest and result and
compares them with the expected manifest. Reason: the alternative, a person in the file picker,
cannot check the bytes or the refusal of writes.

## 2026-12-16: the Kotlin layer stays thin, and its growth is reported

*Replaced by "drop Kotlin", 2026-12-17.*

Owner addition to the review-1 answers. Any new Kotlin file, any growth of the Kotlin layer beyond
the thin smoke activity, and any new AndroidX or Apache-2.0 dependency in the APK is reported in
HANDOFF.md's "For the owner" section. Reason: the Apache-2.0 question (G17) is open, and the layer
must stay easy to replace. The rule is in AGENTS.md section 2; `scripts/licences.sh` prints the
Kotlin line count and the APK's libraries, and `scripts/ci.sh` prints that at its end.

## 2026-12-16: licences: if the app leaves Kotlin, Rust with egui

*Replaced by "drop Kotlin", 2026-12-17.*

Owner addition to the "licences" answer below (G17). If the app leaves Kotlin because of the
Apache-2.0 question, the UI becomes Rust with egui plus a minimal Java glue (USB permission, file
picker), not Java Views. Kotlin stays while it is a thin layer and easy to replace. Recorded in
gaps.md G17.

## 2026-12-16: CI runner: a local script first

*Replaced by "tests run on GitHub, on a test branch first", 2026-12-30.*

Owner decision, answering review-1 R25. First a local `scripts/ci.sh` that runs every gate that needs
no device, in the dev container, and exits non-zero on the first failure; it is in the AGENTS.md
gates table. GitHub Actions come later, once the repository is pushed (the owner's call).

## 2026-12-16: read path and block-source hook

Owner decision, answering review-1 R21 and gap G10. Before goal 5, the file-data read moves out of
the `#[path]` include of the CLI's `src/wrappers/io.rs` into our own crate, on the engine's public
API; now if it is small and clear (it was: `tools/smoke-walk/src/read.rs`). The block-source hook
(G10) will be our own patch first, offered upstream later; not built in that session.

## 2026-12-16: roadmap order: CI and the canary before goal 5

Owner decision, answering review-1 R9. The owner wants to collect data and get familiar with the
engine before contacting upstream. ROADMAP's "CI and an upstream canary" step moves from "before
goal 2" to "before goal 5"; goals 2 and 3, met without it, stand by this waiver. The canary script
is still built now and runs locally only.

## 2026-12-16: commit trailers: a pattern, not two fixed lines

*Replaced by "a manager runs the project", 2026-12-22, for the two fixed lines.*

Owner decision, answering review-1 R6. The two `Assisted-by` lines stay as they are for now, but
the rule and `scripts/docs-check.sh` accept zero or more `Assisted-by: <tool> (<role>)` lines that
match a pattern, with the allowed tools listed once in docs-check.sh, so that a human commit or a
newer model passes without false attribution. The ban on `Co-Authored-By` and "Generated with"
stays. AGENTS.md section 4 still tells sessions to use today's two lines.
