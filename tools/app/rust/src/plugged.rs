// SPDX-License-Identifier: GPL-2.0-only
//! The USB sticks that are plugged in and that the user has not allowed (decision of 2026-12-28, "the app is quiet
//! when a stick is plugged in"). Android's question for the permission comes only for one that Android has looked at
//! and has no use for, or whose button the user pressed ("Open this stick", decision of 2026-12-30: there are several
//! on one USB bus, and which of them Android uses is known only once he allows one, and the same button is on a stick
//! that was refused); and only while the app is on the
//! screen. Nothing can be asked of the stick itself before that,
//! only Android's list of disks, which needs no permission.

use std::time::{Duration, Instant};

use crate::always::{self, Id};
use crate::api::{LOOK_AT_MOST, LOOK_OFTEN, LOOK_SLOWLY, not_touched};
use crate::stick::{Card, Clock, Known, Reader, Stick};
use crate::vold::{self, History, Moment, Timetable, Verdict, Word};

/// How long a quiet answer must stay the same before a check takes the stick.
const QUIET: Duration = Duration::from_secs(2);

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
    /// The check of a stick that Android has.
    step: Step,
    /// "Not now", or the two minutes ran out: a later eject is not a yes.
    declined: bool,
    /// "Always do this with this stick".
    always: bool,
    /// A volume was seen open, or being ejected, since the check began.
    saw_open: bool,
    /// Android is checking the stick, for the card.
    checking: bool,
    /// The quiet answer and since when it has been that.
    quiet: Option<(String, Instant)>,
    /// The ids of the disks this check is about. A change starts it over.
    disk: Option<String>,
    /// The permission was asked for this check, once.
    handed: bool,
    /// Vendor, product and size, when those are known for this device alone.
    mark: Option<Id>,
    /// Two minutes still left when Android's check, format or eject began. None: they are running.
    paused: Option<Duration>,
    /// How many times [`One::pause`] has run. A look compares this with the count from before it
    /// dropped the lock (choices.md, 2027-01-02).
    pauses: u64,
}

/// Where a check of a stick that Android has has got to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    Off,
    /// The button is on the card.
    Button,
    /// Waiting for the eject until then.
    Eject {
        until: Instant,
    },
    /// Never seen open: the card says to plug it in again.
    Replug,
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
            step: Step::Off,
            declined: false,
            always: false,
            saw_open: false,
            checking: false,
            quiet: None,
            disk: None,
            handed: false,
            mark: None,
            paused: None,
            pauses: 0,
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

    /// The user came to the app: looked at as a new one, but for what its history keeps. The
    /// checkbox stays: it is this plug-in until the stick is unplugged.
    fn begin_anew(&mut self) {
        let always = self.always;
        let mark = self.mark;
        self.history.begin_anew();
        self.reader = Reader::NotKnown;
        (self.asked, self.is_pressed) = (false, false);
        (self.is_by_button, self.is_unnamed) = (false, false);
        self.told_empty = false;
        self.step = Step::Off;
        self.declined = false;
        (self.saw_open, self.checking) = (false, false);
        (self.quiet, self.disk, self.handed) = (None, None, false);
        self.paused = None;
        (self.always, self.mark) = (always, mark);
    }

    fn name(&self) -> String {
        format!("usb:{}", self.device)
    }

    /// What Android's @word means for it at the time @now: in which time to look again (None: not any more), and
    /// whether the user is to be asked, if that @may be. @keep_pause: as `while_ejected` has it.
    fn look(
        &mut self,
        word: &Word,
        now: Instant,
        may: bool,
        keep_pause: bool,
    ) -> (Option<Duration>, bool) {
        // Its button stays as long as nothing tells whether it is still there: Android's list can fail once.
        let has_button = self.is_by_button && self.reader == Reader::OneOfSeveral;
        if has_button && attached_in(word).is_none() {
            return (Some(LOOK_SLOWLY), false);
        }
        if matches!(self.step, Step::Eject { .. }) {
            return self.while_ejected(word, now, keep_pause);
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
            if reader == Reader::Android {
                self.offer_check(&word, now);
            }
            if matches!(self.step, Step::Eject { .. }) {
                return (Some(LOOK_OFTEN), false);
            }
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

    /// Android has this stick. The button, or the eject card when "always" was stored for it.
    fn offer_check(&mut self, word: &Word, now: Instant) {
        if self.history.no_medium() {
            return;
        }
        self.mark = mark_of(word, &self.device).or(self.mark);
        if self.declined {
            self.step = Step::Button;
            return;
        }
        // Not the file. Vendor, product and size do not tell two sticks apart (choices.md, 2027-01-02).
        if self.step == Step::Off && self.always {
            self.start_eject(now);
            self.history
                .note("always: waiting until the stick is ejected");
            return;
        }
        if self.step == Step::Off {
            self.step = Step::Button;
        }
    }

    fn start_eject(&mut self, now: Instant) {
        let until = now + LOOK_AT_MOST;
        if self.history.is_closed() {
            self.history.again();
        }
        self.history.begin_check(until);
        self.step = Step::Eject { until };
        (self.saw_open, self.checking, self.handed, self.asked) = (false, false, false, false);
        (self.quiet, self.disk, self.paused) = (None, None, None);
    }

    /// "Not now", or the two minutes: the card is the button again, and a later eject is not a yes.
    fn stop_check(&mut self) {
        self.step = Step::Button;
        self.declined = true;
        self.handed = false;
        self.asked = false;
        self.checking = false;
        self.paused = None;
        self.history.end_check();
        self.history.close();
        self.history
            .note("the check stopped: a later eject is not a yes");
    }

    /// Waiting for the eject: in which time to look again, and whether the user is to be asked so it can be taken.
    /// @keep_pause: `pause` ran while this look did not hold the lock, told by its count against the
    /// snapshot. It stays set, and the deadline from before that pause is not a reason to stop
    /// (choices.md, 2027-01-02).
    fn while_ejected(
        &mut self,
        word: &Word,
        now: Instant,
        keep_pause: bool,
    ) -> (Option<Duration>, bool) {
        if !matches!(self.step, Step::Eject { .. }) {
            return (None, false);
        }
        let (word, port, _) = seen_for(word, &self.device);
        self.mark = mark_of(&word, &self.device).or(self.mark);
        let moment = vold::moment(&word, port.as_deref());
        // A check, a format and an eject are Android's, so they are not part of the two minutes.
        if !keep_pause {
            if matches!(moment, Moment::Wait { .. }) {
                self.pause(now);
            } else {
                self.paused = None;
                let Step::Eject { until } = self.step else {
                    return (None, false);
                };
                if now >= until {
                    self.stop_check();
                    return (None, false);
                }
            }
        }
        match moment {
            Moment::Restart => {
                (self.saw_open, self.checking) = (false, false);
                (self.quiet, self.disk) = (None, None);
            }
            Moment::Open => {
                self.saw_open = true;
                self.checking = false;
                self.quiet = None;
                self.note_disk(&word, port.as_deref());
            }
            Moment::Wait { checking, ejecting } => {
                self.checking = checking;
                if ejecting {
                    self.saw_open = true;
                }
                self.quiet = None;
                self.note_disk(&word, port.as_deref());
            }
            Moment::Quiet { cannot_open, sign } => {
                self.checking = false;
                if self.note_disk(&word, port.as_deref()) {
                    self.saw_open = false;
                    self.quiet = None;
                }
                let since = match self.quiet.take() {
                    Some((before, since)) if before == sign => since,
                    _ => now,
                };
                self.quiet = Some((sign, since));
                if now.saturating_duration_since(since) >= QUIET {
                    if self.saw_open || cannot_open {
                        if !self.handed {
                            self.handed = true;
                            self.asked = true;
                            if self.saw_open {
                                self.history.see_open();
                            }
                            self.history
                                .note("ejected: the user is asked, then it is taken");
                            return (Some(LOOK_OFTEN), true);
                        }
                    } else {
                        self.step = Step::Replug;
                        self.declined = true;
                        self.handed = false;
                        self.asked = false;
                        self.history.end_check();
                        self.history.close();
                        self.history
                            .note("unmounted, and never seen open: not taken");
                        return (None, false);
                    }
                }
            }
            Moment::Unsure => self.checking = false,
        }
        (Some(LOOK_OFTEN), false)
    }

    /// Hold the two minutes still for as long as Android's own work goes on.
    /// The deadline a refused open restores moves by the same time.
    fn pause(&mut self, now: Instant) {
        let Step::Eject { until } = self.step else {
            return;
        };
        let left = self
            .paused
            .unwrap_or_else(|| until.saturating_duration_since(now));
        self.paused = Some(left);
        self.move_deadline(now + left);
        self.pauses = self.pauses.wrapping_add(1);
    }

    /// The two minutes start again from what was left, after the app was stopped.
    /// The time spent away is added to the deadline a refused open restores, and only then is the
    /// pause cleared, so the next one measures what is left and time in front counts.
    fn resume(&mut self, now: Instant) {
        let Some(left) = self.paused else {
            return;
        };
        self.move_deadline(now + left);
        self.paused = None;
    }

    /// The card and [`History::check_until`] name one instant. @until may be later by time that does not count.
    fn move_deadline(&mut self, until: Instant) {
        let Step::Eject { until: before } = self.step else {
            return;
        };
        let away = until.saturating_duration_since(before);
        self.step = Step::Eject { until };
        self.history.defer_check(away);
    }

    /// Whether the disks this can be are other ones than last time. The first time is not a change.
    fn note_disk(&mut self, word: &Word, port: Option<&str>) -> bool {
        let Word::Disks { list, .. } = word else {
            return false;
        };
        let is_other = |disk: &vold::Disk| {
            port.is_some() && disk.port.is_some() && disk.port.as_deref() != port
        };
        let ids = list
            .iter()
            .filter(|disk| !is_other(disk))
            .map(|disk| disk.id.as_str())
            .collect::<Vec<_>>()
            .join("+");
        let changed = self.disk.as_deref().is_some_and(|before| before != ids);
        self.disk = Some(ids);
        changed
    }

    fn shown_card(&self) -> Card {
        match self.step {
            Step::Button if self.reader == Reader::Android => Card::Button {
                always: self.always,
            },
            Step::Eject { .. } => Card::Eject {
                checking: self.checking,
            },
            Step::Replug => Card::Replug,
            Step::Off | Step::Button => Card::Plain,
        }
    }
}

/// All of them, and what Java was told of the setting for them.
#[derive(Debug)]
pub(crate) struct Plugged {
    all: Vec<One>,
    in_front: bool,
    offered: Option<bool>,
    /// The checkbox of a stick taken for an open, put back when Android is not done.
    held: Vec<Held>,
}

/// "Always" for one stick, across the open that may put it back.
#[derive(Debug)]
struct Held {
    device: String,
    always: bool,
    mark: Option<Id>,
}

impl Plugged {
    pub const NONE: Plugged = Plugged {
        all: Vec::new(),
        in_front: false,
        offered: None,
        held: Vec::new(),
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

    /// Whether the app is on the screen. Once it comes there, everything begins anew, but a check
    /// that is waiting for the eject, and that a button was pressed. Android's settings are another
    /// activity, so this one stops and starts; the notification shade leaves it in front.
    pub fn front(&mut self, in_front: bool) {
        if !in_front && self.in_front {
            for one in &mut self.all {
                if matches!(one.step, Step::Eject { .. }) {
                    one.pause(one.history.now());
                }
            }
        }
        if in_front && !self.in_front {
            for one in &mut self.all {
                if matches!(one.step, Step::Eject { .. }) {
                    // The wait stays, with the time that was left (choices.md, 2027-01-02).
                    one.resume(one.history.now());
                    continue;
                }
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

    /// The user pressed "Check this stick" on @device. @always is the checkbox. The eject card follows;
    /// nothing is asked of Android until the stick is ejected.
    pub fn check(&mut self, device: &str, always: bool) {
        let Some(one) = self.all.iter_mut().find(|one| {
            one.device == device
                && one.reader == Reader::Android
                && matches!(one.step, Step::Button)
        }) else {
            return;
        };
        one.always = always;
        always::keep(one.mark, always);
        let now = one.history.now();
        one.declined = false;
        one.start_eject(now);
        one.history.note("the user asked to check it");
    }

    /// The checkbox on that card, without starting the check.
    pub fn always_for(&mut self, device: &str, on: bool) {
        let Some(one) = self.all.iter_mut().find(|one| one.device == device) else {
            return;
        };
        one.always = on;
        if let Step::Button = one.step {
            always::keep(one.mark, on);
        }
    }

    /// "Not now" on the eject card.
    pub fn not_now(&mut self, device: &str) {
        let Some(one) = self.all.iter_mut().find(|one| one.device == device) else {
            return;
        };
        if matches!(one.step, Step::Eject { .. }) {
            one.stop_check();
        }
    }

    /// The USB permission for a check was refused: the button is back, and a later eject is not a yes.
    pub fn stop_if_check(&mut self, device: &str) -> bool {
        let Some(one) = self
            .all
            .iter_mut()
            .find(|one| one.device == device && one.handed)
        else {
            return false;
        };
        one.stop_check();
        true
    }

    /// @device was not taken: Android was not done, so the eject card continues.
    /// The checkbox of this plug-in stays, including after "Not now" or the deadline.
    pub fn put_back(&mut self, device: &str, history: History) {
        let until = history
            .check_until()
            .unwrap_or_else(|| history.now() + LOOK_AT_MOST);
        let saw = history.saw_open();
        let clock = history.clock();
        let held = self
            .held
            .iter()
            .position(|held| held.device == device)
            .map(|at| self.held.remove(at));
        let (always, mark) = held
            .map(|held| (held.always, held.mark))
            .unwrap_or((false, None));
        let mut one = One::new(device, clock);
        one.history = history;
        one.reader = Reader::Android;
        one.step = Step::Eject { until };
        one.saw_open = saw;
        (one.always, one.mark) = (always, mark);
        if let Some(at) = self.all.iter().position(|one| one.device == device) {
            self.all[at] = one;
        } else {
            self.all.push(one);
        }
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
        let one = self.all.remove(at);
        self.held.retain(|held| held.device != one.device);
        self.held.push(Held {
            device: one.device,
            always: one.always,
            mark: one.mark,
        });
        Some(one.history)
    }

    /// Whether Android is to be asked for one.
    pub fn is_asked_for(&self) -> bool {
        self.in_front && self.all.iter().any(One::is_asked_for)
    }

    /// What Android's @word means for them at the time @now: in which time to look again, and one that the user is to
    /// be asked about; one at a time. This look held the sticks the whole time.
    pub fn look(&mut self, word: &Word, now: Instant) -> (Option<Duration>, Option<String>) {
        self.look_keeping(word, now, None)
    }

    /// As [`Plugged::look`]. @paused_before is each device already paused when this look dropped the
    /// lock, with how many times `pause` had run. None: there was no such gap.
    pub(crate) fn look_keeping(
        &mut self,
        word: &Word,
        now: Instant,
        paused_before: Option<&[(String, u64)]>,
    ) -> (Option<Duration>, Option<String>) {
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
            let keep_pause = match paused_before {
                None => false,
                Some(before) => {
                    one.paused.is_some()
                        && match before.iter().find(|(name, _)| name == &one.device) {
                            Some((_, seen)) => one.pauses != *seen,
                            None => true,
                        }
                }
            };
            let (next, asks) = one.look(word, now, to_ask.is_none(), keep_pause);
            again = again.into_iter().chain(next).min();
            if asks {
                to_ask = Some(one.device.clone());
            }
        }
        (again, to_ask)
    }

    /// Devices whose two minutes are held, and how many times `pause` has run for each.
    pub(crate) fn paused_devices(&self) -> Vec<(String, u64)> {
        self.all
            .iter()
            .filter(|one| one.paused.is_some())
            .map(|one| (one.device.clone(), one.pauses))
            .collect()
    }

    /// Those that the screen shows: not one that the user is asked about.
    pub fn sticks(&self) -> impl Iterator<Item = Stick> {
        let shown = self.all.iter().filter(|one| !one.asked);
        shown.map(|one| {
            let device = one.name();
            let card = one.shown_card();
            if one.history.no_medium() {
                Stick {
                    device,
                    known: Known::Empty,
                    reader: one.reader,
                    card,
                }
            } else {
                Stick {
                    card,
                    ..Stick::left(&device, one.reader)
                }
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
/// itself. Without that every disk on the same bus may be this one. Then whether several are plugged in there, and the
/// port of each disk is known: once @device is allowed, its own tells which of them it is.
fn seen_for(word: &Word, device: &str) -> (Word, Option<String>, bool) {
    let Word::Disks {
        list,
        attached: Some(attached),
        marks,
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
    // The only one there: all disks are its own.
    let first = list.first().and_then(|disk| disk.port.clone());
    let is_only = attached == [device] && list.iter().all(|disk| disk.port == first);
    let port = first.filter(|_| is_only);
    let is_one_of_several = is_by_bus && attached.len() > 1;
    let attached = Some(attached);
    let marks = marks.clone();
    (
        Word::Disks {
            list,
            attached,
            marks,
        },
        port,
        is_one_of_several,
    )
}

/// Vendor, product and size of @device, only when it is the only one there and the size is one number.
/// Anything else is not stored: a guess would put "always" on the wrong stick.
fn mark_of(word: &Word, device: &str) -> Option<Id> {
    let (word, port, _) = seen_for(word, device);
    if port.is_none() {
        return None;
    }
    let Word::Disks { list, marks, .. } = word else {
        return None;
    };
    let sizes: Vec<u64> = list
        .iter()
        .filter_map(|disk| match disk.size {
            Some(size) if size > 0 => u64::try_from(size).ok(),
            _ => None,
        })
        .collect();
    if sizes.len() != 1 {
        return None;
    }
    let size = sizes[0];
    let mark = marks.into_iter().find(|mark| mark.name == device)?;
    Some(Id {
        vendor: mark.vendor,
        product: mark.product,
        size,
    })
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
            marks: Vec::new(),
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
            Word::Disks { list, marks, .. } => Word::Disks {
                list,
                attached: None,
                marks,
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
            marks: Vec::new(),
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

    #[test]
    fn java_has_the_setting_at_the_start_and_after_each_change() {
        let mut plugged = Plugged::NONE;
        assert_eq!(plugged.offer(false), Some(false));
        assert_eq!(plugged.offer(false), None);
        assert_eq!(plugged.offer(true), Some(true));
        assert_eq!(plugged.offer(true), None);
        assert_eq!(plugged.offer(false), Some(false));
    }

    fn card_of(test: &Test) -> Card {
        test.0.sticks().next().expect("a card").card
    }

    fn text_of(test: &Test) -> String {
        test.0.sticks().next().expect("a card").text()
    }

    /// Android has the stick: the button is there, and nobody is asked.
    fn android_has() -> (Test, Word) {
        let open = word(&[("1-1", &[OPEN])], &[STICK]);
        let mut test = Test::opened(&[STICK]);
        assert!(test.look(&open, MINUTE).is_empty(), "not asked");
        (test, open)
    }

    #[test]
    fn a_stick_android_is_using_is_not_asked_and_a_check_waits_for_the_eject() {
        use abfs_ui::texts;
        let (mut test, open) = android_has();
        let stick = test.0.sticks().next().expect("the card");
        assert_eq!(stick.reader, Reader::Android);
        assert!(!stick.has_button(), "no permission question");
        assert_eq!(stick.card, Card::Button { always: false });
        assert!(stick.text().contains(texts::CHECK_WARNING));
        assert!(!stick.text().contains("permission"));
        test.0.check(STICK, false);
        assert!(test.look(&open, MINUTE).is_empty(), "still Android's");
        assert!(matches!(card_of(&test), Card::Eject { .. }));
        let waiting = text_of(&test);
        assert!(waiting.contains("Android's notification"), "{waiting}");
        assert!(waiting.contains(texts::WAITING_FOR_EJECT), "{waiting}");

        let checking = word(&[("1-1", &[CHECKED])], &[STICK]);
        assert!(test.look(&checking, MINUTE).is_empty(), "checking");
        assert!(text_of(&test).contains(texts::STILL_CHECKING));
        let formatting = word(&[("1-1", &[4])], &[STICK]);
        assert!(test.look(&formatting, MINUTE).is_empty(), "formatting");
        let ejecting = word(&[("1-1", &[5])], &[STICK]);
        assert!(test.look(&ejecting, MINUTE).is_empty(), "ejecting");

        let unmounted = word(&[("1-1", &[0])], &[STICK]);
        assert!(
            test.look(&unmounted, Duration::from_millis(1900))
                .is_empty()
        );
        assert_eq!(test.look(&unmounted, Duration::from_secs(3)), [STICK]);
        assert!(test.look(&unmounted, MINUTE).is_empty(), "asked once");

        // Cannot be opened is enough, without an open volume.
        let (mut test, _) = android_has();
        test.0.check(STICK, false);
        let cannot = word(&[("1-1", &[NOT_FOR_ANDROID])], &[STICK]);
        assert_eq!(test.look(&cannot, Duration::from_secs(3)), [STICK]);

        // Unmounted, and never seen open during the check: not taken.
        let (mut test, _) = android_has();
        test.0.check(STICK, true);
        let only_unmounted = word(&[("1-1", &[0])], &[STICK]);
        assert!(
            test.look(&only_unmounted, Duration::from_secs(5))
                .is_empty()
        );
        assert_eq!(card_of(&test), Card::Replug);
        assert_eq!(text_of(&test), texts::RECHECK);

        // Not now, and the two minutes: a later eject is not a yes.
        let (mut test, _) = android_has();
        test.0.check(STICK, false);
        test.0.not_now(STICK);
        assert!(test.look(&unmounted, 5 * MINUTE).is_empty(), "not now");
        assert!(matches!(card_of(&test), Card::Button { .. }));
        let (mut test, open) = android_has();
        test.0.check(STICK, false);
        assert!(
            test.look(&open, LOOK_AT_MOST + Duration::from_secs(1))
                .is_empty()
        );
        assert!(
            matches!(card_of(&test), Card::Button { .. }),
            "the time ran out"
        );
        assert!(test.look(&unmounted, 5 * MINUTE).is_empty(), "too late");

        // Android's settings stop the activity. Coming back keeps the eject wait.
        let (mut test, open) = android_has();
        test.0.check(STICK, false);
        assert!(test.look(&open, Duration::from_secs(1)).is_empty());
        test.0.front(false);
        TIME.set(now() + 3 * MINUTE);
        test.0.front(true);
        assert!(
            matches!(card_of(&test), Card::Eject { .. }),
            "still waiting"
        );
        assert!(
            test.look(&unmounted, Duration::from_millis(1900))
                .is_empty()
        );
        assert_eq!(test.look(&unmounted, Duration::from_secs(3)), [STICK]);

        // The checkbox applies until this stick is unplugged, and not to a later plug-in.
        let (mut test, open) = android_has();
        test.0.always_for(STICK, true);
        assert!(matches!(card_of(&test), Card::Button { always: true }));
        test.0.front(false);
        test.0.front(true);
        assert!(test.look(&open, Duration::from_secs(1)).is_empty());
        assert!(
            matches!(card_of(&test), Card::Eject { .. }),
            "until it is unplugged"
        );
        test.tell(&[], false, false);
        let id = crate::always::Id {
            vendor: 0x0781,
            product: 0x5581,
            size: 8_000_000_000,
        };
        crate::always::keep(Some(id), true);
        assert!(crate::always::holds(Some(id)), "the file has it");
        let mut stored = sized(&[("1-1", Some(8_000_000_000), &[OPEN])], &[STICK]);
        if let Word::Disks { marks, .. } = &mut stored {
            marks.push(crate::vold::UsbName {
                name: STICK.into(),
                vendor: id.vendor,
                product: id.product,
            });
        }
        let mut test = Test::opened(&[STICK]);
        assert!(test.look(&stored, Duration::from_secs(1)).is_empty());
        assert!(
            matches!(card_of(&test), Card::Button { always: false }),
            "a later plug-in is not that stick"
        );
        assert!(
            test.look(&stored, Duration::from_secs(5)).is_empty(),
            "the file does not take it"
        );
        crate::always::keep(Some(id), false);
    }

    /// Away longer than the time left. Coming back, a volume is still open, then it unmounts.
    #[test]
    fn away_longer_than_was_left_still_asks_after_the_volume_unmounts() {
        let (mut test, open) = android_has();
        test.0.check(STICK, false);
        assert!(test.look(&open, Duration::from_secs(1)).is_empty());
        let unmounted = word(&[("1-1", &[0])], &[STICK]);
        assert_eq!(
            test.look(&unmounted, Duration::from_secs(3)),
            [STICK],
            "seen open"
        );
        test.0.front(false);
        TIME.set(now() + LOOK_AT_MOST);
        test.0.front(true);
        let history = test.0.take(STICK).expect("the check");
        let until = history.check_until().expect("a deadline");
        assert!(until > now(), "the time away is on the deadline");
        assert!(
            until < now() + LOOK_AT_MOST,
            "the time in front still counts"
        );
        test.0.put_back(STICK, history);
        assert!(matches!(card_of(&test), Card::Eject { .. }));
        assert!(test.look(&open, Duration::from_secs(1)).is_empty());
        assert!(
            matches!(card_of(&test), Card::Eject { .. }),
            "a volume still open continues the wait"
        );
        assert_eq!(test.look(&unmounted, Duration::from_secs(3)), [STICK]);
    }

    /// The box stays after a refused open, "Not now" or the deadline, and coming back.
    #[test]
    fn the_checkbox_stays_for_this_plug_in_after_a_refused_open() {
        for which in ["not now", "the time"] {
            let (mut test, open) = android_has();
            test.0.check(STICK, true);
            let history = test.0.take(STICK).expect("the open");
            test.0.put_back(STICK, history);
            if which == "not now" {
                test.0.not_now(STICK);
            } else {
                assert!(
                    test.look(&open, LOOK_AT_MOST + Duration::from_secs(1))
                        .is_empty()
                );
            }
            assert!(
                matches!(card_of(&test), Card::Button { always: true }),
                "{which}"
            );
            test.0.front(false);
            test.0.front(true);
            assert!(test.look(&open, Duration::from_secs(1)).is_empty());
            assert!(
                matches!(card_of(&test), Card::Eject { .. }),
                "{which}: coming back"
            );
        }
    }
}
