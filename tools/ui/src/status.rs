// SPDX-License-Identifier: GPL-2.0-only
//! The first screen: every disk and what is known of it.

use egui::Ui;

use crate::look::GAP;
use crate::parts::{button, card, check_box, line, small, text, title, unsaved};
use crate::{Action, Disk, Line, Rescue, Shown, Stick, Warning, Weight, texts};

/// What was pressed here.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Pressed {
    /// What the app does.
    Do(Action),
    /// The button to the list with this number.
    List(u64),
    /// The button to this warning.
    Warning(Warning),
}

/// @later: the warning that waits, if there is one.
pub(crate) fn draw(ui: &mut Ui, shown: &Shown, later: Option<Warning>) -> Option<Pressed> {
    if let Some(why) = &shown.stopped {
        card(ui, |ui| text(ui, why.as_str()));
        ui.add_space(GAP);
    }
    unsaved(ui, shown.unsaved);
    let mut pressed = None;
    if let Some(which) = later
        && refused(ui)
    {
        pressed = Some(Pressed::Warning(which));
    }
    for device in &shown.opening {
        card(ui, |ui| text(ui, texts::opening(device)));
        ui.add_space(GAP);
    }
    if shown.idle {
        card(ui, |ui| text(ui, texts::NO_DISK));
        ui.add_space(GAP);
    }
    for one in &shown.disks {
        pressed = pressed.or(card(ui, |ui| disk(ui, one)));
        ui.add_space(GAP);
    }
    for one in &shown.sticks {
        pressed = pressed.or(card(ui, |ui| stick(ui, one)));
        ui.add_space(GAP);
    }
    for failure in &shown.failures {
        card(ui, |ui| {
            title(ui, texts::LAST_FAILURE);
            text(ui, failure.why.as_str());
            for remark in &failure.remarks {
                text(ui, remark.as_str());
            }
            small(ui, &failure.device);
        });
        ui.add_space(GAP);
    }
    pressed.or(card(ui, |ui| every_stick(ui, shown.every_stick)))
}

fn stick(ui: &mut Ui, stick: &Stick) -> Option<Pressed> {
    title(ui, &stick.title);
    if !stick.text.is_empty() {
        text(ui, stick.text.as_str());
    }
    small(ui, &stick.device);
    if let Some(device) = &stick.ejects {
        let settings = button(ui, texts::OPEN_SETTINGS, texts::OPEN_SETTINGS);
        let not_now = button(ui, (texts::NOT_NOW, device), texts::NOT_NOW);
        if settings {
            return Some(Pressed::Do(Action::OpenSettings));
        }
        return not_now.then(|| Pressed::Do(Action::NotNow(device.clone())));
    }
    if let Some((device, on)) = &stick.checks {
        let toggled = check_box(
            ui,
            (texts::ALWAYS_THIS_STICK, device),
            *on,
            texts::ALWAYS_THIS_STICK,
        );
        let pressed = button(ui, (texts::CHECK_STICK, device), texts::CHECK_STICK);
        if toggled {
            return Some(Pressed::Do(Action::AlwaysFor {
                device: device.clone(),
                on: !*on,
            }));
        }
        return pressed.then(|| {
            Pressed::Do(Action::CheckStick {
                device: device.clone(),
                always: *on,
            })
        });
    }
    let opens = stick.opens.as_ref()?;
    let pressed = button(ui, (texts::OPEN_STICK, opens), texts::OPEN_STICK);
    pressed.then(|| Pressed::Do(Action::OpenStick(opens.clone())))
}

/// Whether the app is offered at each plug-in, which is so if @on.
fn every_stick(ui: &mut Ui, on: bool) -> Option<Pressed> {
    let pressed = check_box(ui, texts::EVERY_STICK, on, texts::EVERY_STICK);
    small(ui, texts::ABOUT_EVERY_STICK);
    pressed.then_some(Pressed::Do(Action::CheckEveryStick(!on)))
}

/// That a file was refused, with a button to the warning about it; whether it was pressed.
fn refused(ui: &mut Ui) -> bool {
    let is = texts::REFUSED_NOT_WHOLE;
    let told = Line {
        weight: Weight::Attention,
        text: is.into(),
    };
    let pressed = card(ui, |ui| {
        line(ui, &told);
        button(ui, (texts::ABOUT_REFUSED, is), texts::ABOUT_REFUSED)
    });
    ui.add_space(GAP);
    pressed
}

fn disk(ui: &mut Ui, disk: &Disk) -> Option<Pressed> {
    title(ui, &disk.name);
    small(ui, &disk.place);
    text(ui, disk.access.as_str());
    for one in &disk.lines {
        line(ui, one);
    }
    if !disk.counts.is_empty() {
        ui.add_space(GAP / 2.0);
        counts(ui, &disk.counts);
    }
    let mut pressed = None;
    if let Some(list) = disk.list
        && button(ui, (texts::SHOW_LIST, &disk.key), texts::SHOW_LIST)
    {
        pressed = Some(Pressed::List(list));
    }
    if let Some(root) = &disk.root
        && button(ui, (texts::OPEN_FILES, &disk.key), texts::OPEN_FILES)
    {
        pressed = Some(Pressed::Do(Action::OpenFiles(root.clone())));
    }
    if let Some(of) = &disk.rescue {
        pressed = pressed.or(rescue(ui, of, &disk.name));
    }
    if let Some(device) = &disk.give_back {
        text(ui, texts::UNTIL_GIVEN_BACK);
        text(ui, texts::GIVE_BACK_WARNING);
        if button(ui, (texts::GIVE_BACK, device), texts::GIVE_BACK) {
            pressed = Some(Pressed::Do(Action::GiveBack(device.clone())));
        }
    }
    pressed
}

/// The way to the rescue of the disk @name, or that it is on and what can be done with it.
fn rescue(ui: &mut Ui, rescue: &Rescue, name: &str) -> Option<Pressed> {
    let open = rescue.open;
    let Some(all) = rescue.on else {
        let pressed = button(ui, (texts::RESCUE, open), texts::RESCUE);
        return pressed.then_some(Pressed::Warning(Warning::Rescue(open)));
    };
    ui.add_space(GAP / 2.0);
    text(ui, texts::rescue_is_on(name, all));
    let mut asked = None;
    if check_box(ui, (texts::ALL_FILES, open), all, texts::ALL_FILES) {
        asked = Some(Action::RescueAll { open, all: !all });
    }
    if button(ui, (texts::SHOW_RESCUED, open), texts::SHOW_RESCUED) {
        asked = Some(Action::OpenFiles(rescue.root.clone()));
    }
    if button(ui, (texts::END_RESCUE, open), texts::END_RESCUE) {
        asked = Some(Action::EndRescue(open));
    }
    asked.map(Pressed::Do)
}

/// The numbers of files met, those of each kind on a line of their own.
pub(crate) fn counts(ui: &mut Ui, counts: &[String]) {
    for count in counts {
        text(ui, texts::as_a_line(count));
    }
}
