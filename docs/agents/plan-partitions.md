# Plan: bcachefs in a partition of a USB disk

> **Status:** P1 to P3 built, not seen on a device; the rest a plan · **Written:** 2026-12-28 at 2dbdff2 · **Gaps:** G27, G28, G30, G32 ([gaps](../gaps.md)) · **Decision:** "a stick with bcachefs and something else on it: the app asks" ([decisions](decisions.md), 2026-12-28) · **Contracts:** [block-source](../contracts/block-source.md), [jni-boundary](../contracts/jni-boundary.md), [test-images](../contracts/test-images.md)

Marks: **read** (in the code or file named), **supposed** (nobody checked it), **choice** (this plan's, may be changed). Nothing was run for this plan. Our Rust files are below `tools/app/rust/src/` unless said. Android's files are those of its published source (SMS = `StorageManagerService.java`, SM = `StorageManager.java`); a maker may have changed them.

**In short**
1. A partition becomes a block source of its own, a window over a part of the disk; the engine cannot ask for a byte outside it. No engine patch. It is found by bcachefs's own mark, not by its type.
2. A stick on which Android opens nothing opens by itself, as today: the first thing to use (P2).
3. While Android has a stick, the app **cannot see** a bcachefs partition on it. So the question comes only for a stick that the app has read before; for any other the user presses a button, "Check this stick for bcachefs partitions" (owner, 2026-12-28).
4. The app **cannot eject**. Whoever says yes, or has set "always", ejects the stick in Android first; then it opens by itself. So "always" saves the question, not the ejecting. Java: about 6 lines (estimate), for the way to Android's settings and for giving a stick back.

## 1. The source and the table

**The window** (new, `tools/block-source/src/window.rs`) holds the disk (`Arc<dyn BlockSource>`), a start and a length. Its constructor refuses (`Geometry`) a length of 0, a start + length that overflows or ends past the disk, and a start or length that is no multiple of the disk's logical block.
- `read_at` checks the range against the window's length first (`check_range`, patch 0006), then adds the start, which can no longer overflow. Errors pass through as they are, `Gone` too. All that the engine looks for, its spare superblocks too, is counted from the partition's start and ends with it.
- 512 and 4096: `Aligned` reads any range already (patch 0006). The numbers of an MBR count in the disk's logical blocks; those of a GPT in 512 or 4096, whichever place has its header (read: `foreign.rs:339-344, 377-383`), as an adapter may show a disk in other blocks than it was made with.

**One parser** (new, `tools/block-source/src/table.rs`): what `foreign.rs` has (315-405) keeps only where a partition begins. It moves there and gives back for each entry number, type, start and length, and what is wrong with the table. `foreign.rs` keeps the marks of filesystems, and its rule for a boot sector that looks like an MBR.

| The table | What we do |
|---|---|
| GPT, checksums of header and entries right | trusted, if each entry passes the checks below. Of the MBR beside it only the entry EE counts, as the sign of a GPT; a hybrid MBR's other entries are ignored |
| GPT, first copy wrong, the one in the disk's last block right | that copy is used, and the report says so. Only if the MBR has EE: making a bcachefs on the whole disk empties that sector (read: `foreign.rs:251-252`) |
| GPT, both copies wrong | nothing is opened from it: "The partition table of this stick is damaged." What is in it is named as far as today |
| MBR | has no checksum: the checks below, then the filesystem's own checksums. A GPT header without EE in the MBR is a leftover, as today (plan-goal6 4.2) |
| Entry that starts or ends past the disk | not opened, and said: "Partition 2 is not completely on this stick." Not cut to fit: such a filesystem would look damaged |
| Entries that overlap | none of these is opened, and it is said: the table contradicts itself, and we do not guess which one is right |
| Extended partition (MBR 05, 0F, 85) | not followed at first, and said (section 2) |
| Entry of length 0 or starting at 0; GPT entries not of 128 bytes, or more than 128 | skipped: no partition, or the disk itself; refused: no tool that we know makes them (supposed) |

- **Limits:** 16 used entries are looked into, as today; the report says if there were more. At most 4 filesystems of one stick are opened (choice: each may keep 64 MiB of journal in memory, `WHOLE_JOURNAL_MAX` in `tools/fs-read`).
- **Table or whole disk?** Today the whole disk is tried first (`Registry::open`). A stick that had bcachefs on all of it and got an MBR later can still have the old superblock at 4096. Making a bcachefs empties the first sector, so the table is newer. New order: a table with a bcachefs in a partition wins; else the whole disk, as today.
- **A GPT's checksum** is the usual CRC-32, not the engine's CRC-32C: a small function of our own, tested with known values; no new dependency. **Fuzzing:** there is no fuzz target yet. First a test that changes bytes of good tables by a fixed seed: no panic, every partition inside the disk, a limited number of reads. A real target is step P8; its library would be a new dependency, for tests only.

## 2. Which partitions, and several of them

- **By bcachefs's mark, whatever the type.** Tools often leave the type of another system (supposed). Android goes by the type, so both count: the mark for what we open, the type for who may have the stick.
- **Several filesystems on one stick:** each is a disk of its own on the screen and in the Files app (choice). A root id is the filesystem's UUID (`id.rs`), so no id has to name a partition. Two with one UUID, as after a copy: the second is refused as today ("open already"). **Members of one filesystem:** the engine takes a list of sources (`open_engine`), the app gives it one (G32). At first such a partition is only told as that. Members on one stick could follow (P7); over several sticks it stays G32. **Logical partitions of an MBR:** not at first (choice). About 80 lines with tests (estimate): a chain of sectors, so it needs a limit of steps, a check that each lies inside the extended partition, and that none comes twice. Only needed for more than four partitions. Until then the screen says that there are some.
- **How it looks.** Name: the label, else the UUID, as today. Place: "usb:/dev/bus/usb/001/004, partition 2". Size: the partition's. The notification lists several disks already, with at most 3 buttons (`notices.rs`, `note_of`). `Snapshot::failures` has a reason for each that did not open. The report gets the table: which copy was used, and of each partition number, type, start, length and what is in it; no names, no GUIDs.
- **Reading at once** is safe: `UsbDisk` holds a lock from a command to its answer (`usb/disk.rs:57-66, 206-207`), so all readers queue. What two copies at once cost in speed is not measured. A transfer that cannot be recovered ends the reads of all of them. **Unplug:** all go at once. Java knows one root id for a device and closes that one (`UsbVolumes.java`). So Rust keeps which roots came from which device, and `close` of one closes all of them; `open` gives the first one's id. If one opens and another fails, the stick is ours; only if no bcachefs was seen anywhere is it given back.

## 3. The rule about sticks

**In doubt: safe and unintrusive** (owner, 2026-12-28). Other sticks go on working while our app is open or in the background: for a stick that Android has, the app only asks Android's list, sends nothing to the stick, and shows a card on its own screen: no window, no notification. It takes a stick only if the port tells for certain that it is this one (`vold.rs:276-290`); what other sticks do then does not matter. **To solve in P5:** today `UsbVolumes.openAll` asks for the USB permission for every stick, also one that Android reads. That is a question the user of an exFAT stick does not need.

The USB interface belongs to the kernel's driver or to us, for the whole stick, never for a partition (read: `devio.c:782-812`). Android makes a volume of MBR types 06, 07, 0B, 0C, 0E and of GPT "basic data"; if there is none, it tries the whole disk (read: `Disk.cpp:377-423`). It mounts FAT and exFAT (`PublicVolume.cpp:114-127`), the owner's tablet NTFS too (G30).

| On the stick, beside bcachefs in a partition | Android | We |
|---|---|---|
| nothing, or what Android does not open: ext4, APFS, EFI's small FAT partition, on many devices NTFS | no volume, or "cannot be opened" | open it by ourselves, as today (`vold.rs:322-329`); no question, as nothing is taken from Android |
| exFAT, FAT, on some devices NTFS | has the stick | **the mixed stick:** the rest of this section |
| the same, but Android's list cannot be read | not known | not taken: without the list no ejecting can be seen. If Android shows no mount for 15 s we look, as today; what has something of Android's is given back (choice) |

### 3.1 How the app learns that there is a bcachefs partition

**It cannot see it.** No app may read a block device (read: `app.te:527`), and reading by USB means taking the stick. What takes nothing:

| Source | Tells | Enough? |
|---|---|---|
| Android's list: a volume's id (`public:8,50`), state, kind and UUID of its filesystem (read: `VolumeInfo.java:528-546`) | which partition numbers Android has; one that it "cannot open" beside one that is open; a missing number (2 is there, 1 is not) | no: at most that there is more, never what. A bcachefs of type "Linux" behind an exFAT partition leaves no trace at all |
| The number of volumes; sizes | only the volumes that Android made, not the partitions; the size of the disk (`SMS.java:1488`), and we found no way to that of a mounted partition | no |
| **We have read the stick before** | that it had bcachefs then, and in which partition | **yes**, for "had, when this app last read it" |

So there are two cases. **Not known to us:** the app does not guess: no question and no notification. Our screen shows the stick, as today, with the button "Check this stick for bcachefs partitions" and its warning (3.5). So a stick with only exFAT or NTFS never gets a question. **Known from before** (3.4): the question, on our screen, once for each plug-in, without a check first. No notification, also if our app is not in front (choice).

### 3.2 The safe moment

**Taking is safe only once Android has unmounted.** Until then there may be open files, or a check or repair that writes. A normal app cannot unmount: the call is there, but asks for `MOUNT_UNMOUNT_FILESYSTEMS`, a permission of system apps (read: `SM.java:1076`, `SMS.java:2453-2455`), and we know of no public intent that ejects. So the user ejects, our app notices it and goes on by itself. The app can open Android's storage settings for that (public `Settings.ACTION_INTERNAL_STORAGE_SETTINGS`; that a stick can be ejected there on each device is supposed, as is an eject button in the Files app).

| Android says of the stick | After "Check this stick" or "Use bcachefs", or with "always" |
|---|---|
| being checked, being formatted, being ejected | wait; never taken |
| open | "Eject it in Android's storage settings, and leave it plugged in. Then it opens here." |
| was open, now **all** its volumes are unmounted or "cannot be opened", unchanged for 2 s (choice), and the kernel's driver still has it | asked once more, then taken |
| unmounted, but we never saw it open | not taken: a volume is "unmounted" also just before its check (read: `VolumeBase.cpp:194, 232`). "Unplug it, plug it in again with this app open, then eject it." |
| the volumes have gone, or have other ids | Android starts anew, as after formatting: all from the beginning |

- **Why that is safe** (read): Android sets "being ejected", unmounts, and only then says "unmounted", and keeps the volume in its list (`VolumeBase.cpp:244-261`, `SMS.java:4152`). The kernel empties the disk's cache when its driver is unbound (`usbstorage.c:945-949`). Nobody has seen it on a device: P4 does. **What stays:** somebody presses "mount" in the instant between our last question and the taking. That cannot be closed. **To change:** the app stops asking once Android has opened a stick (`api.rs:570-572`); it has to go on, every 2 s while a yes waits, else every 5 s with "always", else not at all.
- **Taking without an eject** would be a pull-out, not an eject. What the kernel already has it still writes out ([choices](choices.md), 2026-12-28, read in Linux 5.15). But a copy in progress ends in the middle, so that file is incomplete, and a check or repair is cut off, which can damage the filesystem. Not proposed, not even with a warning.
- **Could "always" be faster than Android?** No: on the tablet Android has the first volume 1.22 s after the plug-in, our app starts at 1.8 s (G30). From then on taking would cut something off. An app that is already running gets no permission for the stick before that start (supposed).

### 3.3 How Android gets the stick back

- **The user is done:** a button "Give back to Android" at the disk, only on a mixed stick. All its filesystems are closed, the interface released, the driver bound (`usbfs.rs`, `give_back`); Android finds the disk anew and mounts it (read: `SMS.java:1624-1690`). Files that other apps still read from it fail, as after an unplug; the button says so. Then no question before the next plug-in, and "always" rests until then too. The same if the choice is changed to "ignore" while we have it. Unplugging always does it.
- **Our app ends:** nobody has the stick then, and Android does not look at it again (G30). At our next start we find it without a driver and open it, as today, also a mixed one: the user gave it to us in this plug-in (choice). The button is there again.
- **Java:** its connection has to be closed too, else the stick could not be opened by us a second time (`UsbVolumes.java`, `OPEN`). So a new kind of `DiskService.notice`, `back` with the device's name, that runs what an unplug runs (`detached`): about 3 lines. Giving back a real stick is still on the list "to see on the tablet" of G30.

### 3.4 How a drive is recognised

Dropped on 2027-01-02. The idea stays in this section and is not to be built. If it is built later, also look at the size of a partition Android has already mounted, such as the exFAT one. The whole stick's size is the same for two sticks of one model. That partition's size can differ when they were partitioned differently. A stick with only bcachefs has no such partition. Whether Android's list gives that size was not checked.

| Identifier | When a normal app gets it | Worth |
|---|---|---|
| USB vendor and product number, product name | always, from `UsbManager` | the same for all sticks of a model |
| USB serial number (`UsbDevice.getSerialNumber`) | only after the USB permission (supposed, from Android's documentation) | often missing, or the same on many cheap sticks (supposed) |
| the disk's size | from Android's list, or by us once we have the stick | the same for a model |
| the size of a partition Android has already mounted | from Android's list, while Android has the stick; not looked for yet | may differ for two sticks of one model |
| the UUID and partition number of each volume that Android has | from Android's list, while Android has the stick | new with each formatting; good |
| bcachefs's UUID | only once we have read it | the best, but too late for a question |

- **A stick is a known one** if vendor, product, serial number (also: none), size, and all volumes that Android shows, by number and UUID, are as stored. Anything else is a stick that we do not know, so a formatted one gets no wrong answer. Two sticks that agree in all of it are copies: they share an entry. Nothing can be cut off by that, as 3.2 holds for every choice. **After taking,** bcachefs's UUID is compared. Another one: the entry goes back to "default" and is stored anew. None any more: the entry goes, the stick is given back, and the screen says so.
- **A stick with only bcachefs** shows no volume. Without a serial number it is known only by reading it; as Android has no use for it, that is allowed. If it is one to ignore, it is given back.
- **Stored** in a second small text file in the app's own folder, beside `settings.txt` (`settings.rs`; that file is read back only to the letter, so a list does not fit in it): for each drive its name, the choice, the identifiers above, and the day it was last seen. At most 32, the oldest without a choice goes first (choice). It is in no backup (`AndroidManifest.xml`, `allowBackup`), not in the report and not in the log. **Which drives are in the list:** those on which this app found bcachefs, and those with a choice. Not every stick that was ever plugged in: it would be a diary of other people's sticks, with nothing to choose. **"Remove from the list"** at each entry; the stick is then as one never seen.

### 3.5 What the choices mean, and the screens

| | mixed stick | stick that Android does not open, with only bcachefs for example |
|---|---|---|
| **Default (ask)** | the question at each plug-in | opens by itself, as today; no question |
| **Ignore** | no question; one line on our screen: "Ignored, as set in the settings." | not opened and left to Android; the same line, no notification. Stock Android may offer to format it (G30): the settings say so beside this choice |
| **Always** | no question; the eject card below at each plug-in, then it opens | opens by itself |

**The question,** a card on the first screen, not a window over it (the owner's draft, with one line added below it):

> **Use the bcachefs partition?**\
> This stick has a bcachefs partition and an exFAT partition. Android and bcachefs reader can't use the stick at the same time, so you can use only one of them at a time.\
> *To use bcachefs, you first eject the stick in Android. The next step shows how.*\
> [ ] Don't ask again for this stick (you can change this in the settings)\
> **[Use bcachefs]** **[Leave it to Android]**

| When | The first sentence, or the whole text |
|---|---|
| the other's kind is known: Android's list names it (`exfat`, `vfat` = FAT, `ntfs`) | as above |
| not known; several others | "... a bcachefs partition and another partition that Android uses." "... and other partitions (exFAT, NTFS)." Several without kinds: "... and other partitions that Android uses." |
| the app cannot be sure that there is bcachefs: a stick it has not read | no question, but the button below. No hint either: what 3.1 has would be a guess |

"This stick has a bcachefs partition" is what the app remembers of a stick that agrees in all of 3.4. If it is gone, that shows only after taking: "There is no bcachefs on this stick any more. It is given back to Android." **The checkbox** stores with "Use bcachefs" *always*, with "Leave it to Android" *ignore*. Without it nothing is stored, and the answer holds until the unplug. A check has no checkbox: a drive gets its entry once bcachefs was found.

**The button,** on the card of a stick that Android has: **[Check this stick for bcachefs partitions]** Below it: "Android can't use the stick during the check, so you eject it from Android first. Make sure that nothing is being written to it."

| Then | Text |
|---|---|
| the eject card: after the button or "Use bcachefs", and at each plug-in with "always" | "**Eject the stick in Android first.** This app can't do that for you. Eject it in Android's storage settings, but leave it plugged in. This app then goes on by itself." **[Open Android's settings]** **[Not now]** |
| waiting, at most 2 minutes after the last press (Android's own check not counted), until the eject, "Not now" or the unplug; then the card is as before, so that a later eject is not taken for a yes. With "always" as long as it is plugged in | "Waiting until the stick is ejected. Leave it plugged in." While Android checks it: "Android is still checking this stick. Please wait." |
| bcachefs found | it opens at once: "bcachefs found: Backup, partition 2. Android can't use the stick until you give it back." **[Give back to Android]** No second question: the user has just asked for it and ejected the stick. The drive is in the list now, and the question with its checkbox comes at the next plug-in |
| nothing found | "No bcachefs partition found. The stick is given back to Android; its files are in the Files app again in a moment." If no driver took it: "Unplug the stick and plug it in again to use it in Android." |

**Back after a check:** an ejected stick that stays plugged in is not mounted again by Android on its own (supposed). But we bind the kernel's driver again, so Android finds it as a new disk and mounts it without a new plug-in (3.3; read, not yet seen on a device). **"Always" does not spare the eject:** it is needed at each plug-in, as Android opens the stick first each time.

**In the settings** a new card, "Known drives", with "This app asks only if Android uses another partition of the drive." below its title. Checkbox and radio buttons exist there (`tools/ui/src/settings.rs`). Texts are not final.

> **Backup** · 64 GB · SanDisk Ultra · last seen 2026-12-28\
> (•) Default (ask) ( ) Ignore ( ) Always (open with bcachefs reader) · [Remove from the list]

## 4. Contracts and Java (the owner's to approve, AGENTS.md section 5)

- **block-source:** a third source, the window; nothing outside it is read; which tables are trusted; a stick that was ejected on the user's word may be taken. **test-images:** rule 4 also for a disk image with a table, made by our script.
- **jni-boundary:** `open` gives the first root id, `close` closes all of that device. Rust also asks Android for a volume's id, filesystem and UUID, the disk's size, and a USB device's numbers, name and serial number. New: what the user pressed, `settings`; the notice `back`; the second text file; `open` also for a stick that the user has ejected for us.
- **Java: about 6 lines** (estimate; 1072 today), no library, no permission: 3 in `MainActivity.act` for Android's settings, 3 for `back`. The question, the list, the file and the waiting are Rust. Without these lines all works too, but the user finds the settings alone, and gives a stick back by unplugging it.

## 5. Tests

**Images:** a new `scripts/make-partitioned-image.py` (Python as in `make-test-image.sh`; no root, no loop device, no sfdisk) takes images that exist and writes a new sparse file: each field of the table by name, number and place, the checksum by Python's own `zlib.crc32`, then the image at 1 MiB. ROADMAP has asked for such rows in the shared repository; whoever is first, the other follows.

| Kind | Proves |
|---|---|
| `gpt-one`: smoke in partition 2, a FAT boot sector in an EFI partition 1 | found by the mark; the manifest equal to the whole-disk image's, at 512 and 4096 (USB simulator) |
| `mbr-one`: smoke in an entry of type 07; `mbr-old-super`: smoke in partition 1, an old superblock at 4096 of the whole disk | the type does not matter; the newer one wins |
| `gpt-two`: smoke and compressed, and a third with smoke's UUID | two roots, both manifests, the third refused; one `close` closes both; a pulled stick ends both |
| `gpt-exfat`: an exFAT boot sector and smoke | with the simulated Android: every row of 3.2's table, each choice of 3.5, given back and taken again |

- **The window:** first and last byte, one past the end, a start near the largest number, a disk that is gone; and a source below that records each read while a whole tree is read: none outside the window. **Damaged tables,** in memory: each row of section 1; a read error in either copy of a GPT and at a partition's start; a disk shorter than its table says; a loop of extended partitions (P7). **Recognising:** the same stick; formatted anew; without a serial number; two alike; a file of drives that is damaged or too long (then no drive is known).
- **On the tablet, with the owner:** the bcachefs reference stick first and last, unchanged: it opens as before. Then a second stick that the owner prepares on the PC; **the commands are a proposal, for the owner alone to run:**

> **Warning: these commands erase the whole stick that `/dev/sdX` names.** Unplug every other USB disk first, the bcachefs reference stick (about 58.6G) above all. Run `lsblk -o NAME,SIZE,MODEL,TRAN` before and after plugging in: only the new line with `usb` is the stick. Put its letter in the place of X in every line. If in doubt, stop.

```sh
sudo umount /dev/sdX?*                       # only if the desktop has mounted something of it
sudo wipefs -a /dev/sdX                      # erases: the old marks and the old table
# Layout 1: bcachefs beside a Linux partition; the app should open it by itself
sudo sgdisk -n 1:0:+1G -t 1:8300 -n 2:0:+5G -t 2:8300 /dev/sdX
sudo mkfs.ext4 /dev/sdX1
sudo ./bcachefs format --fs_label=abfs-part --source=tree /dev/sdX2 && sync
# Layout 2, once layout 1 was tested on the tablet: the first partition becomes exFAT; the app should leave the stick to Android
sudo sgdisk -t 1:0700 /dev/sdX
sudo wipefs -a /dev/sdX1
sudo mkfs.exfat /dev/sdX1 && sync
```

`bcachefs` and `tree` are those of [usb-stick](../usb-stick.md). To see: layout 1 opens, its files equal the manifest; layout 2 is not touched; what Android's list says before, during and after ejecting, and whether the stick stays plugged in for us; after P5 that the exFAT files are whole (`fsck.exfat -n` on the PC) and that Android opens them again when the stick is given back.

## 6. The steps

One worker each; every step also passes `scripts/ci.sh`. Lines are estimates of Rust, without tests. P4 can come right after P2; P5 needs P4, P6 needs P5; P7 and P8 need only P1 and P2.

| Step | What | Gate | Lines |
|---|---|---|---|
| P1 | `table.rs` and `window.rs`; `foreign.rs` uses them. Nothing changes for the user | unit tests, damaged tables, the seeded test; `foreign.rs`'s tests expect the same | 300, about 90 of them moved |
| P2 | **The first use:** a stick that Android does not open, with bcachefs in a partition, opens; of several the first, the others are named. Image script, contracts, texts | `gpt-one`, `mbr-one`, `mbr-old-super` in `host-smoke.sh` | 150 |
| P3 | Several filesystems on one stick | `gpt-two` | 200 |
| P4 | Tablet round with the owner: layouts 1 and 2, and what Android's list says of an ejected stick | written in the devlog; decides whether P5 can be built as planned | 0 |
| P5 | The mixed stick, and no permission question for sticks that Android reads: the button "Check this stick", the eject card, taking, giving back; the Java | `gpt-exfat`; then the tablet | 300 |
| P6 | Known drives. Dropped 2027-01-02: the idea in 3.4 stays, and it is not to be built | | |
| P7 | Logical partitions; then members of one filesystem on one stick | an image of each | 180 |
| P8 | The fuzz target, on a cloud computer | runs without a finding; length and count in the devlog | 60 |

## 7. Questions for the owner

All else is decided by the rule in section 3: no question if Android cannot use the stick anyway; ejecting by hand, also with "always"; only drives with bcachefs or a choice in the list.

1. **Two more buttons need about 6 lines of Java.** One opens Android's storage settings, where you eject the stick; the other gives a stick back to Android without unplugging it. The written rules between Java and Rust, for reading disks and for test images change to match this plan. (a) Approved. (b) No new Java: you find the settings yourself, and unplug the stick to give it back; only the written rules change. **Recommended: a.**
2. **A second stick for the test.** It is erased completely, by you on the PC, with commands that we give you; your bcachefs stick is not used for it. (a) You name a stick of 8 GB or more that may be erased. (b) No stick: then all this is tested with image files only, and ejecting on the tablet cannot be tried. **Recommended: a.**
