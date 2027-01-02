// SPDX-License-Identifier: GPL-2.0-only
//! What the screens show and what they answer: plain data, its text ready to be drawn. Text that a
//! disk has a part in comes without control and bidirectional characters; who makes it sees to
//! that.

use std::sync::Arc;
use std::time::Duration;

use egui::ThemePreference;

/// What the app knows, for one frame.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Shown {
    /// Why nothing can be opened or read any more.
    pub stopped: Option<String>,
    /// The devices being opened.
    pub opening: Vec<String>,
    /// The disks that are connected, then those that are not and of which something is still to be
    /// told.
    pub disks: Vec<Disk>,
    /// Whether none is connected or being opened.
    pub idle: bool,
    /// The opens that failed and are of no disk of [`Shown::disks`].
    pub failures: Vec<Failure>,
    /// The USB disks that are plugged in and not ours.
    pub sticks: Vec<Stick>,
    /// The page of the list that [`crate::Screens::wanted`] names; None if it is no longer kept.
    pub list: Option<List>,
    /// After which time to draw again though nothing else changes, as what is shown is not the
    /// newest.
    pub again_in: Option<Duration>,
    /// Whether the last change of a setting could not be saved.
    pub unsaved: bool,
    /// Whether Android offers the app for every USB stick that is plugged in.
    pub every_stick: bool,
    pub appearance: ThemePreference,
    /// The system's factor for the size of text; 0 is taken for 1.
    pub text_scale: f32,
    /// What the app and its engine are, a line each.
    pub versions: Vec<String>,
}

/// An open that failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    pub why: String,
    /// What else is said of the stick.
    pub remarks: Vec<String>,
    pub device: String,
}

/// A USB disk that this app does not open, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stick {
    pub title: String,
    pub text: String,
    pub device: String,
    /// What [`Action::OpenStick`] names, if it has the button.
    pub opens: Option<String>,
    /// The button [`crate::texts::CHECK_STICK`] and whether "Always do this with this stick" is on.
    /// The string is what the actions name.
    pub checks: Option<(String, bool)>,
    /// The eject card, in place of that button: what [`Action::NotNow`] names.
    pub ejects: Option<String>,
}

/// How much a line asks for the user's attention.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Weight {
    Plain,
    Attention,
    Damage,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub weight: Weight,
    pub text: String,
}

/// A disk with bcachefs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Disk {
    /// Its place and the number of its list, if it has one: no other of [`Shown::disks`] has both,
    /// though an earlier state of a disk can have the same place, and a copy the same list.
    pub key: (String, Option<u64>),
    pub name: String,
    /// Its UUID and the device it is on.
    pub place: String,
    /// Whether its files can be reached, or why not.
    pub access: String,
    /// What is known of its state.
    pub lines: Vec<Line>,
    /// How many files of each kind were met, a line each; not those that opened, which are in @lines.
    pub counts: Vec<String>,
    /// Its root's id, if the file browser can open it.
    pub root: Option<String>,
    /// The number of its list, if that has entries.
    pub list: Option<u64>,
    /// None if it cannot have the rescue: nothing is known to be wrong with it, or it cannot be read.
    pub rescue: Option<Rescue>,
    /// The button [`crate::texts::GIVE_BACK`], naming the device, on a stick this app took from Android.
    pub give_back: Option<String>,
}

/// The rescue of a disk's damaged files, a root of its own in the file browser.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rescue {
    /// This open of the disk: plugged in again it has another number.
    pub open: u64,
    /// The id of that root.
    pub root: String,
    /// Whether it shows all files; None if it is off.
    pub on: Option<bool>,
}

/// A part of the list of files and folders that were refused, not completely read or not checked.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct List {
    /// The disk's name, place and access, as in [`Disk`].
    pub of: String,
    pub place: String,
    pub access: String,
    pub counts: Vec<String>,
    /// More were met than the list has room for.
    pub more: bool,
    /// How many entries the whole list has.
    pub total: usize,
    /// The place of the first of [`List::entries`] in it: a multiple of [`crate::PAGE`].
    pub first: usize,
    pub entries: Vec<Entry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    /// The folder it is in, as far as that is known.
    pub folder: Option<String>,
    /// What is wrong with it.
    pub wrong: Line,
}

/// Which report.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Form {
    /// Without the engine's messages.
    #[default]
    Default,
    /// With them.
    Full,
}

/// Which warning: about a file that did not open, or before something the user asked for. None is about a file
/// that opened and could not be checked: that is said beside the disk (decision of 2026-12-29).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Warning {
    /// It is damaged or could not be read whole. With the [`Rescue::open`] of its disk, if the rescue there may
    /// have it.
    Damaged(Option<u64>),
    /// What a rescued file is, before the rescue of the disk with this [`Rescue::open`] is on.
    Rescue(u64),
}

impl Warning {
    /// The number of the disk that it leads to.
    pub(crate) fn open(self) -> Option<u64> {
        match self {
            Warning::Damaged(open) => open,
            Warning::Rescue(open) => Some(open),
        }
    }
}

/// What the user asked for.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// The disk with this root's id opened in the system's file browser.
    OpenFiles(String),
    /// The report made and shown ([`crate::Screens::read`]).
    Read(Form),
    /// The report made and given to another app of the user's choice.
    Share(Form),
    /// This text, the report that is shown, given to another app.
    ShareText(Arc<str>),
    SetAppearance(ThemePreference),
    /// [`Shown::every_stick`] is to be this.
    CheckEveryStick(bool),
    /// The user asked for the permission for the stick with this [`Stick::opens`], and it opened if Android does not use it.
    OpenStick(String),
    /// The user asked to check the stick Android has, named as [`Stick::checks`]. @always is the checkbox.
    CheckStick {
        device: String,
        always: bool,
    },
    /// That checkbox, without starting the check.
    AlwaysFor {
        device: String,
        on: bool,
    },
    /// "Not now" on the eject card of this stick.
    NotNow(String),
    /// "Open Android's settings", from the eject card.
    OpenSettings,
    /// "Give back to Android" for the stick [`Disk::give_back`] names.
    GiveBack(String),
    /// The rescue of the disk with this [`Rescue::open`] on, and then @root opened as by
    /// [`Action::OpenFiles`]; [`crate::Screens::not_rescued`] if it could not be.
    StartRescue {
        open: u64,
        root: String,
    },
    /// All files shown in the rescue that is on, or only those with something wrong.
    RescueAll {
        open: u64,
        all: bool,
    },
    EndRescue(u64),
    /// The warning closed with nothing changed.
    CloseWarning,
}
