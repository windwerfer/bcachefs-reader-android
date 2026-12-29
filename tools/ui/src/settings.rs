// SPDX-License-Identifier: GPL-2.0-only
//! The settings, the report, and what the app is.

use egui::{RadioButton, ThemePreference, Ui};

use crate::look::GAP;
use crate::parts::{button, card, full_report_warning, small, text, title, unsaved};
use crate::{Action, Form, Shown, texts};

pub(crate) fn draw(ui: &mut Ui, shown: &Shown, form: &mut Form) -> Option<Action> {
    let look = card(ui, |ui| appearance(ui, shown.appearance));
    ui.add_space(GAP);
    // Below what is set: nothing moves away from the finger that has just set it.
    unsaved(ui, shown.unsaved);
    let share = card(ui, |ui| report(ui, form));
    ui.add_space(GAP);
    card(ui, |ui| about(ui, &shown.versions));
    look.or(share)
}

fn appearance(ui: &mut Ui, now: ThemePreference) -> Option<Action> {
    title(ui, texts::APPEARANCE);
    let mut asked = None;
    for (preference, name) in [
        (ThemePreference::System, texts::AS_THE_SYSTEM),
        (ThemePreference::Light, texts::LIGHT),
        (ThemePreference::Dark, texts::DARK),
    ] {
        let pressed = ui.add(RadioButton::new(now == preference, name)).clicked();
        if pressed && now != preference {
            asked = Some(Action::SetAppearance(preference));
        }
    }
    asked
}

fn report(ui: &mut Ui, form: &mut Form) -> Option<Action> {
    title(ui, texts::REPORT);
    text(ui, texts::ABOUT_REPORT);
    for (one, name) in [
        (Form::Default, texts::REPORT_DEFAULT),
        (Form::Full, texts::REPORT_FULL),
    ] {
        if ui.add(RadioButton::new(*form == one, name)).clicked() {
            *form = one;
        }
    }
    match form {
        Form::Default => small(ui, texts::ABOUT_DEFAULT),
        Form::Full => full_report_warning(ui),
    }
    let read = button(ui, texts::READ, texts::READ).then_some(Action::Read(*form));
    let share = button(ui, texts::SHARE, texts::SHARE).then_some(Action::Share(*form));
    read.or(share)
}

fn about(ui: &mut Ui, versions: &[String]) {
    title(ui, texts::ABOUT);
    text(ui, texts::ONLY_READS);
    for version in versions {
        text(ui, version.as_str());
    }
    text(ui, texts::LICENCE);
    text(ui, texts::PARTS);
    for part in texts::LICENCES {
        small(ui, part);
    }
}
