// SPDX-License-Identifier: GPL-2.0-only
//! The USB sticks that are plugged in and that the user has not allowed (decision of 2026-12-28, "the app is quiet
//! when a stick is plugged in"). Android's question for the permission comes only for one that Android has looked at
//! and has no use for, or whose button the user pressed ("Open this stick", decision of 2026-12-30: there are several
//! on one USB bus, and which of them Android uses is known only once he allows one, and the same button is on a stick
//! that was refused); and only while the app is on the
//! screen. Nothing can be asked of the stick itself before that,
//! only Android's list of disks, which needs no permission.

use std::time::{Duration, Instant};

use crate::api::{LOOK_AT_MOST, LOOK_OFTEN, LOOK_SLOWLY, not_touched};
use crate::stick::{Clock, Known, Reader, Stick};
use crate::vold::{Disk, History, Timetable, Verdict, Word, is_empty_slot};

/// How often Android is asked as long as the answer comes soon ([`Verdict::Soon`]).
const LOOK_NOW: Duration = Duration::from_millis(500);

/// Such a stick.
#[derive(Debug)]
struct One {
    /// Android's name for it.
    device: String,
    history: History,
    reader: Reader,
    /// The user is asked whether we may have it, by us or by Android itself.
    asked: bool,
    /// He pressed its button and is to be asked.
    is_pressed: bool,
    /// He did so once, so it stays on the screen whatever he answers, and he is asked again only by the button.
    is_by_button: bool,
    /// Java no longer names it: he refused or allowed it, or it is unplugged. Each look tells whether that.
    is_unnamed: bool,
    /// The empty reader was noted once: the user is not asked about it.
    told_empty: bool,
}

impl One {
    fn new(device: &str, clock: Clock) -> One {
        One {
            device: device.into(),
            history: History::new(None, clock),
            reader: Reader::NotKnown,
            asked: false,
            is_pressed: false,
            is_by_button: false,
            is_unnamed: false,
            told_empty: false,
        }
    }

    /// One that Android itself asks the user about, as he set it: not looked at before he comes to the app.
    fn left_to_the_offer(device: &str, clock: Clock) -> One {
        let mut one = One::new(device, clock);
        one.asked = true;
        one.reader = Reader::Offered;
        one.history.close();
        one
    }

    /// The user came to the app: looked at as a new one, but for what its history keeps.
    fn begin_anew(&mut self) {
        self.history.begin_anew();
        self.reader = Reader::NotKnown;
        (self.asked, self.is_pressed) = (false, false);
        (self.is_by_button, self.is_unnamed) = (false, false);
        self.told_empty = false;
    }

    fn name(&self) -> String {
        format!("usb:{}", self.device)
    }

    /// What Android's @word means for it at the time @now: in which time to look again (None: not any more), and
    /// whether the user is to be asked, if that @may be.
    fn look(&mut self, word: &Word, now: Instant, may: bool) -> (Option<Duration>, bool) {
        // Its button stays as long as nothing tells whether it is still there: Android's list can fail once.
        let has_button = self.is_by_button && self.reader == Reader::OneOfSeveral;
        if has_button && attached_in(word).is_none() {
            return (Some(LOOK_SLOWLY), false);
        }
        let (word, port, is_one_of_several) = seen_for(word, &self.device);
        let verdict = self.history.judge(&word, port.as_deref(), now);
        let empty = self.history.no_medium();
        if let Verdict::Free { .. } = verdict
            && self.is_by_button
        {
            if self.reader != Reader::Offered {
                self.reader = Reader::Offered;
                self.history
                    .note("Android has no use for it; the user was asked already");
            }
            return (Some(LOOK_SLOWLY), false);
        }
        if let Verdict::Free { .. } = verdict
            && !empty
        {
            let asks = may && !self.asked;
            if asks {
                self.asked = true;
                self.history
                    .note("Android has no use for it: the user is asked");
            }
            // Also while the question is open, as Android may begin to use it.
            let again = if self.asked { LOOK_SLOWLY } else { LOOK_OFTEN };
            return (Some(again), asks);
        }
        if empty && matches!(verdict, Verdict::Free { .. }) && !self.told_empty {
            self.history
                .note("every slot is empty: the user is not asked");
            self.told_empty = true;
        }
        let is_late = !self.asked && self.history.age(now) >= LOOK_AT_MOST;
        let (reader, is_decided) = match verdict {
            Verdict::Androids { sure: true } => (Reader::Android, true),
            Verdict::Androids { sure: false } if is_one_of_several => {
                (Reader::OneOfSeveral, is_late)
            }
            Verdict::Androids { sure: false } => (Reader::Perhaps, is_late),
            _ if is_late => (Reader::Unfinished, true),
            Verdict::Busy => (Reader::NotKnown, false),
            Verdict::Soon | Verdict::Free { .. } => (self.reader, false),
        };
        if matches!(verdict, Verdict::Androids { .. }) {
            self.asked = false;
        }
        if reader != self.reader {
            self.reader = reader;
            self.history.note(not_touched(reader));
        }
        if is_decided {
            self.history.close();
            self.history.log(&self.name());
            return (None, false);
        }
        let again = if verdict == Verdict::Soon {
            LOOK_NOW
        } else {
            LOOK_OFTEN
        };
        (Some(again), false)
    }

    /// Whether Android's list is wanted for it.
    fn is_asked_for(&self) -> bool {
        self.is_pressed || self.is_unnamed || !self.history.is_closed()
    }
}

/// All of them, and what Java was told of the setting for them.
#[derive(Debug)]
pub(crate) struct Plugged {
    all: Vec<One>,
    in_front: bool,
    offered: Option<bool>,
}

impl Plugged {
    pub const NONE: Plugged = Plugged {
        all: Vec::new(),
        in_front: false,
        offered: None,
    };

    /// @devices are those that are there and not allowed. @opened: the user has come to the app, which begins anew with
    /// each that was decided. Else one was plugged in or out, or refused, or the app is in front of another window again: a
    /// new one is left to Android's own question if that is @offered, and shown the next time, as that window was the
    /// question. One whose button was pressed stays if it is still plugged in, which each look tells. If it is named
    /// again though the user has not come to the app, it was unplugged, and this is another one.
    pub fn tell(&mut self, devices: &[String], opened: bool, offered: bool, clock: Clock) {
        self.all.retain(|one| {
            if devices.contains(&one.device) {
                opened || !one.is_unnamed
            } else {
                // Not refused if he was not asked yet: unplugged.
                one.is_by_button && (one.is_unnamed || !one.is_pressed)
            }
        });
        for one in &mut self.all {
            one.is_unnamed = !devices.contains(&one.device);
        }
        for device in devices {
            match self.all.iter_mut().find(|one| one.device == *device) {
                Some(one)
                    if opened && (one.asked || one.is_by_button || one.history.is_closed()) =>
                {
                    one.begin_anew();
                }
                Some(one) if one.reader == Reader::Offered => one.asked = false,
                Some(_) => {}
                None if opened || !offered => self.all.push(One::new(device, clock)),
                None => self.all.push(One::left_to_the_offer(device, clock)),
            }
        }
    }

    /// Whether the app is on the screen; once it comes there, everything begins anew, but that a button was pressed.
    pub fn front(&mut self, in_front: bool) {
        if in_front && !self.in_front {
            for one in &mut self.all {
                if one.is_by_button {
                    // Too late for a question that he did not see.
                    one.is_pressed = false;
                    one.history.begin_anew();
                } else {
                    one.begin_anew();
                }
            }
        }
        self.in_front = in_front;
    }

    /// The user pressed the button of @device: he is to be asked, once, if it still has that button.
    pub fn press(&mut self, device: &str) {
        let mut all = self.all.iter_mut();
        let one = all.find(|one| {
            one.device == device && matches!(one.reader, Reader::OneOfSeveral | Reader::Offered)
        });
        let Some(one) = one else { return };
        if one.history.is_closed() {
            one.history.begin_anew();
        }
        (one.is_pressed, one.is_by_button) = (true, true);
    }

    /// Whether the user was asked about @device as he pressed its button.
    pub fn is_by_button(&self, device: &str) -> bool {
        let mut all = self.all.iter();
        all.any(|one| one.device == device && one.is_by_button)
    }

    /// @device is allowed or refused, and no longer one of these: what was seen of it.
    pub fn take(&mut self, device: &str) -> Option<History> {
        let at = self.all.iter().position(|one| one.device == device)?;
        Some(self.all.remove(at).history)
    }

    /// Whether Android is to be asked for one.
    pub fn is_asked_for(&self) -> bool {
        self.in_front && self.all.iter().any(One::is_asked_for)
    }

    /// What Android's @word means for them at the time @now: in which time to look again, and one that the user is to
    /// be asked about; one at a time.
    pub fn look(&mut self, word: &Word, now: Instant) -> (Option<Duration>, Option<String>) {
        self.all
            .retain(|one| !one.is_unnamed || !is_gone(word, &one.device));
        if let Some(one) = self.all.iter_mut().find(|one| one.is_pressed) {
            one.is_pressed = false;
            one.history.note("the user pressed its button and is asked");
            return (None, Some(one.device.clone()));
        }
        let has_unnamed = self.all.iter().any(|one| one.is_unnamed);
        let (mut again, mut to_ask) = (has_unnamed.then_some(LOOK_SLOWLY), None);
        for one in self.all.iter_mut().filter(|one| !one.history.is_closed()) {
            let (next, asks) = one.look(word, now, to_ask.is_none());
            again = again.into_iter().chain(next).min();
            if asks {
                to_ask = Some(one.device.clone());
            }
        }
        (again, to_ask)
    }

    /// Those that the screen shows: not one that the user is asked about.
    pub fn sticks(&self) -> impl Iterator<Item = Stick> {
        let shown = self.all.iter().filter(|one| !one.asked);
        shown.map(|one| {
            let device = one.name();
            if one.history.no_medium() {
                Stick {
                    device,
                    known: Known::Empty,
                    reader: one.reader,
                }
            } else {
                Stick::left(&device, one.reader)
            }
        })
    }

    /// Of those that Android is still asked for or was, for the report.
    pub fn timetables(&self) -> impl Iterator<Item = Timetable> {
        self.all
            .iter()
            .map(|one| one.history.timetable(&one.name()))
    }

    /// The setting, if Java does not have it yet: whether Android is to offer the app at each plug-in, which is
    /// @offered.
    pub fn offer(&mut self, offered: bool) -> Option<bool> {
        (self.offered.replace(offered) != Some(offered)).then_some(offered)
    }
}

/// The number of the bus in @device, Android's name for a USB device (`/dev/bus/usb/001/002`).
fn bus_of(device: &str) -> Option<u32> {
    let (bus, _) = device.strip_prefix("/dev/bus/usb/")?.split_once('/')?;
    bus.parse().ok()
}

/// The number of the bus in @port, as [`Disk::port`](crate::vold::Disk::port) has it.
fn bus_of_port(port: &str) -> Option<u32> {
    port.split_once('-')?.0.parse().ok()
}

/// Those that are plugged in, if @word tells it.
fn attached_in(word: &Word) -> Option<&[String]> {
    match word {
        Word::Disks { attached, .. } => attached.as_deref(),
        Word::Mounted(_) | Word::Nothing => None,
    }
}

/// Whether @word tells that @device is not plugged in.
fn is_gone(word: &Word, device: &str) -> bool {
    attached_in(word).is_some_and(|attached| !attached.iter().any(|name| name == device))
}

/// What of @word can be about @device, and where that is plugged in, if this tells it. Only an allowed device says so
/// itself. Without that every disk on the same bus may be this one, except an empty reader, whose port names its
/// device node ([`device_of_port`]): that one is judged on its own slots, and the others are judged without it. Then
/// whether several are plugged in there, and the port of each disk is known: once @device is allowed, its own tells
/// which of them it is.
fn seen_for(word: &Word, device: &str) -> (Word, Option<String>, bool) {
    let Word::Disks {
        list,
        attached: Some(attached),
    } = word
    else {
        return (word.clone(), None, false);
    };
    let (mut list, mut attached) = (list.clone(), attached.clone());
    let bus = bus_of(device);
    let ports = || list.iter().map(|disk| disk.port.as_deref());
    let disks_known = ports().all(|port| port.and_then(bus_of_port).is_some());
    let is_by_bus =
        bus.is_some() && disks_known && attached.iter().all(|name| bus_of(name).is_some());
    if is_by_bus {
        list.retain(|disk| disk.port.as_deref().and_then(bus_of_port) == bus);
        attached.retain(|name| bus_of(name) == bus);
    }
    if let Some(own) = without_an_empty_reader(&list, &attached, device) {
        return own;
    }
    // The only one there: all disks are its own.
    let first = list.first().and_then(|disk| disk.port.clone());
    let is_only = attached == [device] && list.iter().all(|disk| disk.port == first);
    let port = first.filter(|_| is_only);
    let is_one_of_several = is_by_bus && attached.len() > 1;
    let attached = Some(attached);
    (Word::Disks { list, attached }, port, is_one_of_several)
}

/// [`seen_for`] once an empty reader on this bus is tied to its device. None: no such reader, or the tie cannot be
/// read, or a device that is plugged in has no disk yet (that one is not empty).
fn without_an_empty_reader(
    list: &[Disk],
    attached: &[String],
    device: &str,
) -> Option<(Word, Option<String>, bool)> {
    if list.is_empty() || attached.is_empty() {
        return None;
    }
    let mut owned: Vec<(String, Disk)> = Vec::new();
    for disk in list {
        let port = disk.port.as_deref()?;
        let name = device_of_port(port)?;
        // A disk we already hold is not in @attached. It is not one of these devices.
        if attached.iter().any(|one| one == &name) {
            owned.push((name, disk.clone()));
        }
    }
    let is_placed = |name: &str| owned.iter().any(|(got, _)| got == name);
    if attached.iter().any(|name| !is_placed(name)) {
        return None;
    }
    let is_empty = |name: &str| {
        let mut slots = owned.iter().filter(|(got, _)| got == name);
        match slots.next() {
            Some((_, first)) => is_empty_slot(first) && slots.all(|(_, disk)| is_empty_slot(disk)),
            None => false,
        }
    };
    let readers: Vec<&str> = attached
        .iter()
        .filter(|name| is_empty(name))
        .map(String::as_str)
        .collect();
    if readers.is_empty() {
        return None;
    }
    let this_is_empty = readers.contains(&device);
    let mine: Vec<Disk> = owned
        .into_iter()
        .filter(|(got, _)| {
            if this_is_empty {
                got == device
            } else {
                !readers.contains(&got.as_str())
            }
        })
        .map(|(_, disk)| disk)
        .collect();
    let names: Vec<String> = if this_is_empty {
        vec![device.to_string()]
    } else {
        attached
            .iter()
            .filter(|name| !readers.contains(&name.as_str()))
            .cloned()
            .collect()
    };
    let is_only = names == [device];
    let port = is_only.then(|| one_port(&mine)).flatten();
    let several = names.len() > 1;
    Some((
        Word::Disks {
            list: mine,
            attached: Some(names),
        },
        port,
        several,
    ))
}

/// The port of every disk in @disks, if they are one place.
fn one_port(disks: &[Disk]) -> Option<String> {
    let first = disks.first()?.port.clone()?;
    disks
        .iter()
        .all(|disk| disk.port.as_deref() == Some(first.as_str()))
        .then_some(first)
}

/// The USB device node of @port. The list has the port and not the node; the port's own directory names it
/// (`busnum`, `devnum`). None: it cannot be read, so the devices on that bus are not guessed apart.
fn device_of_port(port: &str) -> Option<String> {
    if !is_sysfs_port(port) {
        return None;
    }
    let dir = sysfs_usb().join(port);
    let number = |name: &str| -> Option<u32> {
        std::fs::read_to_string(dir.join(name))
            .ok()?
            .trim()
            .parse()
            .ok()
    };
    let (bus, dev) = (number("busnum")?, number("devnum")?);
    Some(format!("/dev/bus/usb/{bus:03}/{dev:03}"))
}

/// Whether @port is a USB port and not a path: the shape [`crate::vold::port_in`] keeps.
fn is_sysfs_port(port: &str) -> bool {
    let Some((bus, rest)) = port.split_once('-') else {
        return false;
    };
    let numeric = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    numeric(bus) && !rest.is_empty() && rest.split('.').all(numeric)
}

#[cfg(test)]
thread_local! {
    static SYSFS: std::cell::RefCell<Option<std::path::PathBuf>> =
        const { std::cell::RefCell::new(None) };
}

fn sysfs_usb() -> std::path::PathBuf {
    #[cfg(test)]
    {
        SYSFS
            .with(|root| root.borrow().clone())
            .unwrap_or_else(|| std::path::PathBuf::from("/no/such/usb/sysfs"))
    }
    #[cfg(not(test))]
    std::path::PathBuf::from("/sys/bus/usb/devices")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vold::Disk;

    const STICK: &str = "/dev/bus/usb/001/002";
    const OTHER: &str = "/dev/bus/usb/001/003";
    const FAR: &str = "/dev/bus/usb/002/002";
    /// States of a volume.
    const CHECKED: i32 = 1;
    const OPEN: i32 = 2;
    const NOT_FOR_ANDROID: i32 = 6;

    std::thread_local! {
        /// The time of a test, which goes on only by [`Test::look`].
        static TIME: std::cell::Cell<Instant> = std::cell::Cell::new(Instant::now());
    }

    fn now() -> Instant {
        TIME.get()
    }

    /// Android's list: @disks with their ports and volumes, @attached plugged in.
    fn word(disks: &[(&str, &[i32])], attached: &[&str]) -> Word {
        let disk = |(port, volumes): &(&str, &[i32])| Disk {
            id: format!("disk:{port}"),
            port: (!port.is_empty()).then(|| port.to_string()),
            size: None,
            volumes: volumes.to_vec(),
        };
        Word::Disks {
            list: disks.iter().map(disk).collect(),
            attached: Some(names(attached)),
        }
    }

    fn names(of: &[&str]) -> Vec<String> {
        of.iter().map(|name| name.to_string()).collect()
    }

    struct Test(Plugged);

    impl Test {
        /// The user has opened the app with @devices plugged in.
        fn opened(devices: &[&str]) -> Test {
            let mut test = Test(Plugged::NONE);
            test.tell(devices, true, false);
            test.0.front(true);
            test
        }

        fn tell(&mut self, devices: &[&str], opened: bool, offered: bool) {
            self.0.tell(&names(devices), opened, offered, now);
        }

        /// Looks for @time as often as it is wanted; those that the user was asked about.
        fn look(&mut self, word: &Word, time: Duration) -> Vec<String> {
            let end = now() + time;
            let mut asked = Vec::new();
            while now() < end && self.0.is_asked_for() {
                let (again, to_ask) = self.0.look(word, now());
                asked.extend(to_ask);
                TIME.set(now() + again.unwrap_or(LOOK_NOW));
            }
            asked
        }

        fn readers(&self) -> Vec<Reader> {
            self.0.sticks().map(|stick| stick.reader).collect()
        }
    }

    const MINUTE: Duration = Duration::from_secs(60);

    #[test]
    fn a_stick_that_android_has_no_use_for_is_asked_about_once_and_not_at_once() {
        for volumes in [&[] as &[i32], &[NOT_FOR_ANDROID]] {
            let word = word(&[("1-1", volumes)], &[STICK]);
            let mut test = Test::opened(&[STICK]);
            assert!(test.look(&word, Duration::from_millis(1900)).is_empty());
            assert_eq!(test.readers(), [Reader::NotKnown], "waits");
            assert_eq!(test.look(&word, Duration::from_millis(1000)), [STICK]);
            assert!(test.look(&word, 5 * MINUTE).is_empty(), "once");
            assert!(test.readers().is_empty(), "the question says enough");
            let history = test.0.take(STICK).expect("kept for the open");
            assert!(!history.is_closed());
            assert!(!test.0.is_asked_for());
        }
    }

    #[test]
    fn a_stick_that_android_has_is_not_asked_about() {
        for volumes in [
            &[OPEN] as &[i32],
            &[NOT_FOR_ANDROID, OPEN],
            &[3],
            &[4],
            &[99],
        ] {
            let mut test = Test::opened(&[STICK]);
            let word = word(&[("1-1", volumes)], &[STICK]);
            assert!(test.look(&word, 5 * MINUTE).is_empty(), "{volumes:?}");
            // It is the only one, so it is not only perhaps this one.
            assert_eq!(test.readers(), [Reader::Android], "{volumes:?}");
            assert!(!test.0.is_asked_for(), "decided");
        }
    }

    #[test]
    fn a_stick_that_android_still_looks_at_waits_and_is_left_alone_after_two_minutes() {
        let checked = word(&[("1-1", &[CHECKED])], &[STICK]);
        let not_there = word(&[], &[STICK]);
        for waits in [&checked, &not_there, &Word::Nothing] {
            let mut test = Test::opened(&[STICK]);
            assert!(test.look(waits, MINUTE).is_empty());
            assert_eq!(test.readers(), [Reader::NotKnown], "{waits:?}");
            assert!(test.look(waits, 2 * MINUTE).is_empty());
            assert_eq!(test.readers(), [Reader::Unfinished], "{waits:?}");
            let free = word(&[("1-1", &[NOT_FOR_ANDROID])], &[STICK]);
            assert!(test.look(&free, MINUTE).is_empty(), "left alone");
            // Something else was plugged in or out: nothing new of this one.
            test.tell(&[STICK], false, false);
            assert!(test.look(&free, MINUTE).is_empty());
            test.tell(&[STICK], true, false);
            assert_eq!(test.look(&free, MINUTE), [STICK], "opened again");
        }
        let mut test = Test::opened(&[STICK]);
        assert!(test.look(&checked, MINUTE).is_empty());
        let free = word(&[("1-1", &[NOT_FOR_ANDROID])], &[STICK]);
        assert_eq!(test.look(&free, MINUTE), [STICK], "in time");
        let mut test = Test::opened(&[STICK]);
        assert!(test.look(&checked, MINUTE).is_empty());
        let open = word(&[("1-1", &[OPEN])], &[STICK]);
        assert!(test.look(&open, MINUTE).is_empty());
        assert_eq!(test.readers(), [Reader::Android]);
    }

    #[test]
    fn without_androids_list_its_mounts_tell_after_a_longer_time() {
        let mut test = Test::opened(&[STICK]);
        let none = Word::Mounted(false);
        assert!(test.look(&none, Duration::from_secs(14)).is_empty());
        assert_eq!(test.look(&none, Duration::from_secs(5)), [STICK]);
        let mut test = Test::opened(&[STICK]);
        assert!(test.look(&Word::Mounted(true), 5 * MINUTE).is_empty());
        assert_eq!(test.readers(), [Reader::Perhaps]);
    }

    #[test]
    fn only_on_the_screen_is_anybody_asked() {
        let free = word(&[("1-1", &[])], &[STICK]);
        let mut test = Test(Plugged::NONE);
        test.tell(&[STICK], false, false);
        assert!(!test.0.is_asked_for());
        assert!(test.look(&free, 5 * MINUTE).is_empty());
        // The time in the background does not count.
        TIME.set(now() + 5 * MINUTE);
        test.0.front(true);
        test.0.front(true);
        assert!(test.look(&free, Duration::from_millis(1900)).is_empty());
        assert_eq!(test.look(&free, MINUTE), [STICK]);
        test.0.front(true);
        assert!(
            test.look(&free, MINUTE).is_empty(),
            "it was there all along"
        );
        test.0.front(false);
        assert!(!test.0.is_asked_for());
        test.0.front(true);
        assert_eq!(test.look(&free, MINUTE), [STICK], "back again");
    }

    #[test]
    fn a_stick_plugged_in_while_the_app_is_open_is_left_to_androids_question_if_that_comes() {
        let free = word(&[("1-1", &[])], &[STICK]);
        let mut test = Test::opened(&[]);
        test.tell(&[STICK], false, true);
        assert!(test.look(&free, MINUTE).is_empty());
        assert!(test.readers().is_empty(), "nor is anything said yet");
        test.tell(&[STICK], false, true);
        assert_eq!(test.readers(), [Reader::Offered], "it was closed");
        assert!(test.look(&free, MINUTE).is_empty(), "no second question");
        test.tell(&[STICK], true, true);
        assert_eq!(test.look(&free, MINUTE), [STICK], "the user came for it");
        test.tell(&[], false, true);
        test.tell(&[STICK], false, true);
        test.0.front(false);
        test.0.front(true);
        assert_eq!(test.look(&free, MINUTE), [STICK], "or came back");
        test.tell(&[], false, true);
        assert!(!test.0.is_asked_for(), "unplugged");
        test.tell(&[STICK], false, false);
        assert_eq!(test.look(&free, MINUTE), [STICK], "Android does not ask");
    }

    #[test]
    fn a_stick_that_android_begins_to_use_during_the_question_is_shown_as_androids() {
        let mut test = Test::opened(&[STICK]);
        let free = word(&[("1-1", &[])], &[STICK]);
        assert_eq!(test.look(&free, 5 * MINUTE), [STICK]);
        let checked = word(&[("1-1", &[CHECKED])], &[STICK]);
        assert!(test.look(&checked, MINUTE).is_empty());
        assert!(test.readers().is_empty(), "the question is still open");
        let open = word(&[("1-1", &[OPEN])], &[STICK]);
        assert!(test.look(&open, MINUTE).is_empty());
        assert_eq!(test.readers(), [Reader::Android]);
    }

    #[test]
    fn of_several_sticks_none_is_asked_about_as_long_as_it_may_be_androids() {
        let both = [STICK, OTHER];
        // On one bus nothing tells which is which.
        let one_open = word(&[("1-1", &[]), ("1-2", &[OPEN])], &both);
        let mut test = Test::opened(&both);
        assert!(test.look(&one_open, 5 * MINUTE).is_empty());
        assert_eq!(test.readers(), [Reader::OneOfSeveral; 2]);
        // One that is not in the list yet may be this one.
        let one_missing = word(&[("1-1", &[])], &both);
        let mut test = Test::opened(&both);
        assert!(test.look(&one_missing, MINUTE).is_empty());
        assert_eq!(test.readers(), [Reader::NotKnown; 2]);
        // Both are free: one question after the other.
        let free = word(&[("1-1", &[]), ("1-2", &[])], &both);
        let mut test = Test::opened(&both);
        assert_eq!(test.look(&free, Duration::from_millis(2100)), [STICK]);
        assert_eq!(test.look(&free, MINUTE), [OTHER]);
        // One is unplugged: the rest is no longer in doubt.
        let mut test = Test::opened(&both);
        assert!(test.look(&one_open, MINUTE).is_empty());
        test.tell(&[STICK], false, false);
        let alone = word(&[("1-1", &[])], &[STICK]);
        assert_eq!(test.look(&alone, MINUTE), [STICK]);
    }

    /// Two sticks on one bus, one of them open in Android.
    const BOTH: [&str; 2] = [STICK, OTHER];

    fn one_open() -> Word {
        word(&[("1-1", &[]), ("1-2", &[OPEN])], &BOTH)
    }

    fn pressed(device: &str) -> Test {
        let mut test = Test::opened(&BOTH);
        assert!(test.look(&one_open(), MINUTE).is_empty());
        test.0.press(device);
        test
    }

    #[test]
    fn only_one_of_several_on_one_bus_has_the_button() {
        let has = |word: &Word, devices: &[&str]| -> Vec<bool> {
            let mut test = Test::opened(devices);
            assert!(test.look(word, MINUTE).is_empty());
            let has: Vec<bool> = test.0.sticks().map(|stick| stick.has_button()).collect();
            // Without it a press does nothing.
            for (device, _) in devices.iter().zip(&has).filter(|(_, has)| !**has) {
                test.0.press(device);
                assert!(!test.0.is_by_button(device));
            }
            has
        };
        assert_eq!(has(&one_open(), &BOTH), [true; 2]);
        for volumes in [&[OPEN] as &[i32], &[CHECKED]] {
            assert_eq!(has(&word(&[("1-1", volumes)], &[STICK]), &[STICK]), [false]);
        }
        let checked = word(&[("1-1", &[]), ("1-2", &[CHECKED])], &BOTH);
        assert_eq!(has(&checked, &BOTH), [false; 2], "waits");
        let far_open = word(&[("1-1", &[CHECKED]), ("2-1", &[OPEN])], &[STICK, FAR]);
        assert_eq!(has(&far_open, &[STICK, FAR]), [false; 2]);
        // The port of one that is allowed would not tell more.
        let no_port = word(&[("1-1", &[]), ("", &[OPEN])], &BOTH);
        assert_eq!(has(&no_port, &BOTH), [false; 2]);
        assert_eq!(has(&Word::Mounted(true), &BOTH), [false; 2]);
        // Only one is plugged in, and the list still has the other one.
        assert_eq!(
            has(&word(&[("1-1", &[]), ("1-2", &[OPEN])], &[STICK]), &[STICK]),
            [false]
        );
        // The other one is ours.
        let alone = word(&[("1-2", &[OPEN])], &[OTHER]);
        assert_eq!(has(&alone, &[OTHER]), [false]);
    }

    #[test]
    fn a_press_asks_once_also_after_the_two_minutes() {
        for time in [Duration::from_secs(1), 5 * MINUTE] {
            let mut test = Test::opened(&BOTH);
            assert!(test.look(&one_open(), time).is_empty(), "not by itself");
            for _ in 0..2 {
                test.0.press(OTHER);
                assert!(test.0.is_asked_for());
                assert_eq!(test.look(&one_open(), 5 * MINUTE), [OTHER]);
                assert_eq!(test.readers(), [Reader::OneOfSeveral; 2], "both stay");
            }
        }
        let mut test = pressed(STICK);
        test.0.front(false);
        test.0.front(true);
        assert!(test.look(&one_open(), MINUTE).is_empty(), "he had left");
        // The press begins the two minutes anew.
        let mut test = Test::opened(&BOTH);
        assert!(test.look(&one_open(), 5 * MINUTE).is_empty());
        test.0.press(STICK);
        assert_eq!(test.look(&one_open(), LOOK_NOW), [STICK]);
        let this_open = word(&[("1-1", &[OPEN])], &[STICK]);
        test.tell(&[STICK], false, false);
        assert!(test.look(&this_open, MINUTE).is_empty());
        assert_eq!(test.readers(), [Reader::Android]);
    }

    #[test]
    fn a_refused_one_keeps_its_button_and_is_asked_about_only_by_it() {
        let mut test = pressed(STICK);
        assert_eq!(test.look(&one_open(), MINUTE), [STICK]);
        assert!(test.0.is_by_button(STICK) && !test.0.is_by_button(OTHER));
        // As Java has it from now on, whatever comes or goes.
        for _ in 0..2 {
            test.tell(&[OTHER], false, false);
            assert!(test.look(&one_open(), 5 * MINUTE).is_empty());
            assert_eq!(test.readers(), [Reader::OneOfSeveral; 2]);
        }
        test.0.press(STICK);
        assert_eq!(test.look(&one_open(), 5 * MINUTE), [STICK]);
        // Unplugged, which Java tells in the same way.
        test.tell(&[OTHER], false, false);
        assert!(test.0.is_asked_for(), "though it was decided");
        // Android's list can be from right before that.
        let answer = test.0.look(&one_open(), now());
        assert_eq!(answer, (Some(LOOK_SLOWLY), None), "looks again");
        let gone = word(&[("1-2", &[OPEN])], &[OTHER]);
        assert!(test.look(&gone, LOOK_NOW).is_empty());
        assert_eq!(test.0.sticks().count(), 1);
        assert!(test.0.take(STICK).is_none());
    }

    #[test]
    fn the_card_of_a_refused_stick_has_the_button_and_a_press_only_asks() {
        let free = word(&[("1-1", &[])], &[STICK]);
        let mut test = Test::opened(&[]);
        test.tell(&[STICK], false, true);
        test.tell(&[STICK], false, true);
        let stick = test
            .0
            .sticks()
            .next()
            .expect("shown once the question is closed");
        assert_eq!(stick.reader, Reader::Offered);
        assert!(stick.has_button(), "the refused card has the button");
        let old = "To open it, open this app again by its icon.";
        assert!(!stick.text().contains(old));
        assert!(!stick.text().contains("open this app again"));
        test.0.press(STICK);
        assert_eq!(test.look(&free, MINUTE), [STICK], "Android is asked");
        assert_eq!(
            test.readers(),
            [Reader::Offered],
            "the press does not take it"
        );
        let open = word(&[("1-1", &[OPEN])], &[STICK]);
        assert!(test.look(&open, MINUTE).is_empty());
        assert_eq!(
            test.readers(),
            [Reader::Android],
            "one that Android uses is left alone"
        );
        assert_eq!(test.0.sticks().count(), 1);
    }

    #[test]
    fn a_refused_one_whose_neighbour_is_pulled_out_waits_for_the_icon() {
        let alone = word(&[("1-1", &[])], &[STICK]);
        for is_refused in [true, false] {
            let mut test = pressed(STICK);
            assert_eq!(test.look(&one_open(), LOOK_NOW), [STICK]);
            let named: &[&str] = if is_refused { &[] } else { &[STICK] };
            test.tell(named, false, false);
            assert!(
                test.look(&alone, 5 * MINUTE).is_empty(),
                "no other question"
            );
            assert_eq!(test.readers(), [Reader::Offered]);
            test.0.front(false);
            test.0.front(true);
            assert!(test.look(&alone, MINUTE).is_empty());
            test.tell(&[STICK], true, false);
            assert_eq!(test.look(&alone, MINUTE), [STICK], "by the icon");
        }
        let mut test = pressed(STICK);
        assert_eq!(test.look(&one_open(), LOOK_NOW), [STICK]);
        test.tell(&[], false, false);
        let open = word(&[("1-1", &[OPEN])], &[STICK]);
        assert!(test.look(&open, MINUTE).is_empty());
        assert_eq!(test.readers(), [Reader::Android]);
    }

    #[test]
    fn one_pulled_out_before_the_question_brings_none() {
        let mut test = pressed(STICK);
        test.tell(&[OTHER], false, false);
        let gone = word(&[("1-2", &[OPEN])], &[OTHER]);
        assert!(test.look(&gone, MINUTE).is_empty());
        assert_eq!(test.readers(), [Reader::Android], "the other one");
        // If it is not known what is plugged in, it is not shown either.
        let mut test = pressed(STICK);
        test.tell(&[], false, false);
        assert!(test.look(&Word::Nothing, MINUTE).is_empty());
        assert_eq!(test.0.sticks().count(), 0);
    }

    /// The card of @device.
    fn reader_of(test: &Test, device: &str) -> Option<Reader> {
        let mut sticks = test.0.sticks();
        let stick = sticks.find(|stick| stick.device == format!("usb:{device}"));
        stick.map(|stick| stick.reader)
    }

    /// He pressed the button of the first of both and refused; Java names it no more.
    fn refused() -> Test {
        let mut test = pressed(STICK);
        assert_eq!(test.look(&one_open(), LOOK_NOW), [STICK]);
        test.tell(&[OTHER], false, false);
        test
    }

    #[test]
    fn a_stick_whose_volumes_went_is_waited_for_also_after_everything_began_anew() {
        let both_open = word(&[("1-1", &[OPEN]), ("1-2", &[OPEN])], &BOTH);
        let formatted = word(&[("1-1", &[OPEN]), ("1-2", &[])], &BOTH);
        let press = |test: &mut Test| {
            test.0.press(OTHER);
            assert_eq!(test.look(&formatted, LOOK_NOW), [OTHER]);
        };
        let come_back = |test: &mut Test| {
            test.0.front(false);
            test.0.front(true);
        };
        let by_the_icon = |test: &mut Test| test.tell(&BOTH, true, false);
        let ways: [&dyn Fn(&mut Test); 3] = [&press, &come_back, &by_the_icon];
        for (way, begin) in ways.iter().enumerate() {
            let mut test = Test::opened(&BOTH);
            assert!(test.look(&both_open, 5 * MINUTE).is_empty());
            begin(&mut test);
            let mut history = test.0.take(OTHER).expect("there");
            history.allowed();
            history.again();
            let from = now();
            let mut judge = |seconds| {
                let now = from + Duration::from_secs(seconds);
                history.judge(&formatted, Some("1-2"), now)
            };
            assert_eq!(judge(0), Verdict::Busy, "way {way}");
            assert_eq!(judge(29), Verdict::Busy, "way {way}");
            assert_eq!(judge(30), Verdict::Free { sure: true }, "way {way}");
        }
    }

    #[test]
    fn another_stick_with_the_name_of_a_refused_one_is_a_new_one() {
        let free = word(&[("1-1", &[])], &[STICK]);
        let in_front = |test: &mut Test| {
            test.tell(&[], false, false);
            test.tell(&[STICK], false, false);
        };
        let behind = |test: &mut Test| {
            test.0.front(false);
            in_front(test);
            TIME.set(now() + MINUTE);
            test.0.front(true);
        };
        // Android can hold back the news until the app is on the screen, and Java then has the list of that time.
        let behind_and_told_late = |test: &mut Test| {
            test.0.front(false);
            TIME.set(now() + MINUTE);
            test.0.front(true);
            test.tell(&[STICK], false, false);
        };
        let ways: [&dyn Fn(&mut Test); 3] = [&in_front, &behind, &behind_and_told_late];
        for (way, replug) in ways.iter().enumerate() {
            let mut test = refused();
            replug(&mut test);
            assert_eq!(test.readers(), [Reader::NotKnown], "way {way}");
            assert!(!test.0.is_by_button(STICK), "way {way}");
            let early = test.look(&free, Duration::from_millis(1900));
            assert!(early.is_empty(), "way {way}");
            assert_eq!(test.look(&free, MINUTE), [STICK], "way {way}");
        }
        // If Android asks about each, it does so about this one.
        let mut test = refused();
        test.tell(&[], false, true);
        test.tell(&[STICK], false, true);
        assert!(test.look(&free, MINUTE).is_empty());
        assert!(test.readers().is_empty());
    }

    #[test]
    fn the_time_of_a_pressed_one_begins_anew_when_the_app_is_back() {
        let checked = word(&[("1-1", &[]), ("1-2", &[CHECKED])], &BOTH);
        for before in [LOOK_NOW, 5 * MINUTE] {
            let mut test = refused();
            assert!(test.look(&one_open(), before).is_empty());
            test.0.front(false);
            TIME.set(now() + 5 * MINUTE);
            test.0.front(true);
            assert_eq!(reader_of(&test, STICK), Some(Reader::OneOfSeveral));
            assert!(test.0.is_by_button(STICK));
            assert!(test.look(&checked, MINUTE).is_empty());
            assert_eq!(reader_of(&test, STICK), Some(Reader::NotKnown));
            assert!(test.look(&checked, 2 * MINUTE).is_empty());
            assert_eq!(reader_of(&test, STICK), Some(Reader::Unfinished));
        }
    }

    #[test]
    fn a_refused_one_keeps_its_button_while_androids_list_fails() {
        let no_devices = match one_open() {
            Word::Disks { list, .. } => Word::Disks {
                list,
                attached: None,
            },
            other => other,
        };
        let fails = [
            Word::Mounted(true),
            Word::Mounted(false),
            Word::Nothing,
            no_devices,
        ];
        for fails in &fails {
            for before in [LOOK_NOW, 5 * MINUTE] {
                let mut test = refused();
                assert!(test.look(&one_open(), before).is_empty());
                assert!(test.look(fails, MINUTE).is_empty());
                let reader = reader_of(&test, STICK);
                assert_eq!(reader, Some(Reader::OneOfSeveral), "{fails:?}");
                test.0.press(STICK);
                assert_eq!(test.look(fails, MINUTE), [STICK], "{fails:?}");
                assert!(test.look(&one_open(), MINUTE).is_empty());
                assert_eq!(reader_of(&test, STICK), Some(Reader::OneOfSeveral));
                let gone = word(&[("1-2", &[OPEN])], &[OTHER]);
                test.look(&gone, MINUTE);
                assert_eq!(reader_of(&test, STICK), None, "{fails:?}");
            }
        }
    }

    #[test]
    fn a_stick_on_another_bus_is_told_apart() {
        let both = [STICK, FAR];
        let far_open = word(&[("1-1.4", &[]), ("2-1", &[OPEN])], &both);
        let mut test = Test::opened(&both);
        assert_eq!(test.look(&far_open, MINUTE), [STICK]);
        assert_eq!(test.readers(), [Reader::Android]);
        // A disk whose place is not known may be any of them.
        for port in ["", "x"] {
            let not_known = word(&[("1-1.4", &[]), (port, &[OPEN])], &both);
            let mut test = Test::opened(&both);
            assert!(test.look(&not_known, MINUTE).is_empty());
            assert_eq!(test.readers(), [Reader::Perhaps; 2]);
        }
        let odd = word(&[("1-1.4", &[]), ("2-1", &[OPEN])], &["odd", FAR]);
        let mut test = Test::opened(&["odd"]);
        assert!(test.look(&odd, MINUTE).is_empty());
        assert_eq!(test.readers(), [Reader::Perhaps]);
    }

    #[test]
    fn the_slots_of_a_card_reader_are_one_stick() {
        // Two slots do not stand for a second stick that Android has not listed yet.
        let both = [STICK, OTHER];
        let slots = word(&[("1-1", &[]), ("1-1", &[])], &both);
        let mut test = Test::opened(&both);
        assert!(test.look(&slots, MINUTE).is_empty());
        assert_eq!(test.readers(), [Reader::NotKnown; 2]);
        let all = word(&[("1-1", &[]), ("1-1", &[]), ("1-2", &[])], &both);
        assert_eq!(test.look(&all, MINUTE), both);
        let slots = word(&[("1-1", &[]), ("1-1", &[OPEN])], &[STICK]);
        let mut test = Test::opened(&[STICK]);
        assert!(test.look(&slots, MINUTE).is_empty());
        assert_eq!(test.readers(), [Reader::Android]);
    }

    /// Android's list: disks at these ports, with these sizes and volumes.
    fn sized(slots: &[(&str, Option<i64>, &[i32])], attached: &[&str]) -> Word {
        let list = slots
            .iter()
            .map(|(port, size, volumes)| Disk {
                id: format!("disk:{port}"),
                port: (!port.is_empty()).then(|| port.to_string()),
                size: *size,
                volumes: volumes.to_vec(),
            })
            .collect();
        Word::Disks {
            list,
            attached: Some(names(attached)),
        }
    }

    #[test]
    fn an_empty_card_reader_is_not_asked_about() {
        use abfs_ui::texts;
        // Both slots of the reader's own list, as on the tablet: size -1, no volume.
        let empty = sized(
            &[("1-1.3", Some(-1), &[]), ("1-1.3", Some(-1), &[])],
            &[STICK],
        );
        let mut test = Test::opened(&[STICK]);
        assert!(test.look(&empty, MINUTE).is_empty(), "not asked");
        let shown = test.0.sticks().next().expect("the reader is shown");
        assert_eq!(shown.known, Known::Empty);
        assert_eq!(shown.title(), texts::STICK_EMPTY);
        assert_eq!(shown.reader, Reader::NotKnown);
        assert!(test.look(&empty, 5 * MINUTE).is_empty(), "still not asked");
        assert_eq!(test.readers(), [Reader::Unfinished]);
        assert_eq!(
            test.0.sticks().next().expect("still shown").known,
            Known::Empty
        );

        // One real volume, and an empty slot beside it: left to Android.
        let card = sized(
            &[
                ("1-1.3", Some(-1), &[]),
                ("1-1.3", Some(8_000_000_000), &[OPEN]),
            ],
            &[STICK],
        );
        let mut test = Test::opened(&[STICK]);
        assert!(test.look(&card, 5 * MINUTE).is_empty());
        assert_eq!(test.readers(), [Reader::Android]);
        assert!(test.0.sticks().all(|stick| stick.known != Known::Empty));

        // A stick Android can read.
        let open = sized(&[("1-1", Some(8_000_000_000), &[OPEN])], &[STICK]);
        let mut test = Test::opened(&[STICK]);
        assert!(test.look(&open, 5 * MINUTE).is_empty());
        assert_eq!(test.readers(), [Reader::Android]);

        // A stick Android has no use for: still asked about.
        let stick = sized(&[("1-1", Some(8_000_000_000), &[])], &[STICK]);
        let mut test = Test::opened(&[STICK]);
        assert_eq!(test.look(&stick, MINUTE), [STICK]);

        // Nothing in the list yet is not an empty reader, and an empty list still waits.
        let absent = sized(&[], &[STICK]);
        let mut test = Test::opened(&[STICK]);
        assert!(test.look(&absent, MINUTE).is_empty());
        assert_eq!(test.readers(), [Reader::NotKnown]);
        assert!(test.0.sticks().all(|stick| stick.known != Known::Empty));

        // One slot listed, another device not in the list yet: not empty.
        let half = sized(&[("1-1.3", Some(-1), &[])], &[STICK, OTHER]);
        let mut test = Test::opened(&[STICK, OTHER]);
        assert!(test.look(&half, MINUTE).is_empty());
        assert_eq!(test.readers(), [Reader::NotKnown; 2]);
        assert!(test.0.sticks().all(|stick| stick.known != Known::Empty));
    }

    /// @pairs are a port and the device node it names, as sysfs `busnum` and `devnum`.
    fn with_ports(pairs: &[(&str, &str)], body: impl FnOnce()) {
        use std::fs;
        use std::path::PathBuf;
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |age| age.as_nanos());
        let root = PathBuf::from(format!(
            "/var/tmp/abfs/usb-sysfs-{n}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        for (port, device) in pairs {
            let (bus, dev) = device
                .strip_prefix("/dev/bus/usb/")
                .and_then(|rest| rest.split_once('/'))
                .unwrap();
            let dir = root.join(port);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("busnum"), format!("{bus}\n")).unwrap();
            fs::write(dir.join("devnum"), format!("{dev}\n")).unwrap();
        }
        struct Guard(PathBuf);
        impl Drop for Guard {
            fn drop(&mut self) {
                SYSFS.with(|root| *root.borrow_mut() = None);
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _guard = Guard(root.clone());
        SYSFS.with(|cell| *cell.borrow_mut() = Some(root));
        body();
    }

    fn card(test: &Test, device: &str) -> Stick {
        let mut sticks = test.0.sticks();
        sticks
            .find(|stick| stick.device == format!("usb:{device}"))
            .unwrap_or_else(|| panic!("no card for {device}"))
    }

    #[test]
    fn an_empty_reader_on_a_shared_bus_is_not_asked_about() {
        use abfs_ui::texts;
        const READER: &str = "/dev/bus/usb/001/004";
        let ports = [
            ("1-1.3", READER),
            ("1-1.2", STICK),
            ("1-1.4", OTHER),
            ("2-1", FAR),
        ];
        let empty_slots = [("1-1.3", Some(-1), &[][..]), ("1-1.3", Some(-1), &[])];
        let beside = sized(
            &[
                empty_slots[0],
                empty_slots[1],
                ("1-1.2", Some(8_000_000_000), &[]),
            ],
            &[READER, STICK],
        );
        with_ports(&ports, || {
            for devices in [&[READER, STICK][..], &[STICK, READER][..]] {
                let mut test = Test::opened(devices);
                assert_eq!(test.look(&beside, MINUTE), [STICK], "{devices:?}");
                let shown = card(&test, READER);
                assert_eq!(shown.known, Known::Empty);
                assert!(!shown.has_button());
                assert_eq!(shown.title(), texts::STICK_EMPTY);
                test.0.press(READER);
                assert!(
                    test.look(&beside, MINUTE).is_empty(),
                    "the reader has no button"
                );
            }

            // The reader, a stick Android has open, and one it has no use for.
            let hub = sized(
                &[
                    empty_slots[0],
                    empty_slots[1],
                    ("1-1.2", Some(8_000_000_000), &[]),
                    ("1-1.4", Some(8_000_000_000), &[OPEN]),
                ],
                &[READER, STICK, OTHER],
            );
            let mut test = Test::opened(&[READER, STICK, OTHER]);
            assert!(test.look(&hub, MINUTE).is_empty(), "not by itself");
            let reader = card(&test, READER);
            assert_eq!(reader.known, Known::Empty);
            assert!(!reader.has_button());
            assert_eq!(reader.title(), texts::STICK_EMPTY);
            for device in [STICK, OTHER] {
                let stick = card(&test, device);
                assert_eq!(stick.reader, Reader::OneOfSeveral);
                assert!(stick.has_button());
                assert_eq!(stick.title(), texts::STICK_NOT_OPEN);
                assert_ne!(stick.known, Known::Empty);
            }
            test.0.press(READER);
            assert!(test.look(&hub, LOOK_NOW).is_empty());
            test.0.press(STICK);
            assert_eq!(test.look(&hub, LOOK_NOW), [STICK]);
            let mut test = Test::opened(&[READER, STICK, OTHER]);
            assert!(test.look(&hub, MINUTE).is_empty());
            test.0.press(OTHER);
            assert_eq!(test.look(&hub, LOOK_NOW), [OTHER]);

            // A real volume in the reader, beside a stick: not "No card", and Android's.
            let card_beside = sized(
                &[
                    ("1-1.3", Some(-1), &[]),
                    ("1-1.3", Some(8_000_000_000), &[OPEN]),
                    ("1-1.2", Some(8_000_000_000), &[]),
                ],
                &[READER, STICK],
            );
            let mut test = Test::opened(&[READER, STICK]);
            assert!(test.look(&card_beside, 5 * MINUTE).is_empty());
            let reader = card(&test, READER);
            assert_ne!(reader.known, Known::Empty);
            assert_ne!(reader.title(), texts::STICK_EMPTY);
            assert_eq!(reader.reader, Reader::OneOfSeveral);
            assert_eq!(card(&test, STICK).reader, Reader::OneOfSeveral);

            // A stick on another bus is asked. The empty reader on this one is not.
            let far = sized(
                &[
                    empty_slots[0],
                    empty_slots[1],
                    ("2-1", Some(8_000_000_000), &[]),
                ],
                &[READER, FAR],
            );
            let mut test = Test::opened(&[READER, FAR]);
            assert_eq!(test.look(&far, MINUTE), [FAR]);
            assert_eq!(card(&test, READER).known, Known::Empty);

            // One slot listed, another device not in the list: not an empty reader.
            let half = sized(&[("1-1.3", Some(-1), &[])], &[READER, STICK]);
            let mut test = Test::opened(&[READER, STICK]);
            assert!(test.look(&half, MINUTE).is_empty());
            assert_eq!(test.readers(), [Reader::NotKnown; 2]);
            assert!(test.0.sticks().all(|stick| stick.known != Known::Empty));

            // A volume state of -1 stays Android's. Size -1 alone would be an empty slot.
            let state = sized(&[("1-1.3", Some(-1), &[-1])], &[READER]);
            let mut test = Test::opened(&[READER]);
            assert!(test.look(&state, 5 * MINUTE).is_empty());
            assert_eq!(test.readers(), [Reader::Android]);
            assert!(test.0.sticks().all(|stick| stick.known != Known::Empty));
        });
    }

    #[test]
    fn java_has_the_setting_at_the_start_and_after_each_change() {
        let mut plugged = Plugged::NONE;
        assert_eq!(plugged.offer(false), Some(false));
        assert_eq!(plugged.offer(false), None);
        assert_eq!(plugged.offer(true), Some(true));
        assert_eq!(plugged.offer(true), None);
        assert_eq!(plugged.offer(false), Some(false));
    }
}
