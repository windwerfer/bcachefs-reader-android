// SPDX-License-Identifier: GPL-2.0-only
//! A USB disk that is not ours (owner decision of 2026-12-28): one that Android or another app has a use for is not
//! touched ([`crate::vold`]); one that was looked at and has no bcachefs goes back to Android; and one that Android
//! does not open either is told to the user. Here is what is known of such a disk.

use std::time::{Duration, Instant};

use abfs_block_source::usb::Transport;
use abfs_block_source::usb::usbfs::{Bound, OpenError, Usbfs, Watch};
use abfs_ui::texts;

use crate::foreign::Found;

/// Who reads the disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reader {
    Android,
    /// Android has a USB disk open, and it cannot be told whether it is this one.
    Perhaps,
    /// The same with several on one USB bus: once the user allows this one, its port tells. The screen has a button for
    /// that.
    OneOfSeveral,
    /// Android has not decided. We do not, or not yet.
    NotKnown,
    /// The same after the longest time that we wait for it.
    Unfinished,
    /// Another app has claimed it.
    App,
    /// Nobody: the user was asked whether this app is to open it, by Android itself or after he pressed the button.
    /// The card has the button "Open this stick" (decision of 2026-12-30).
    Offered,
    Nobody,
}

/// What time it is. A test has one that does not wait.
pub(crate) type Clock = fn() -> Instant;

/// A USB device as Android gave it to us.
pub(crate) trait Device: Send + 'static {
    type Disk: Transport + 'static;
    /// The clock that [`Device::is_gone_within`] waits by.
    fn clock(&self) -> Clock {
        Instant::now
    }
    /// As [`Watch::is_gone_within`].
    fn is_gone_within(&self, limit: Duration) -> bool;
    /// As [`Watch::age`].
    fn age(&self) -> Option<Duration>;
    /// As [`Watch::bound`].
    fn bound(&self) -> Result<Bound, OpenError>;
    /// As [`Watch::port`].
    fn port(&self) -> Option<String>;
    /// As [`Watch::take`].
    fn take(&self, name: &str, had: Bound) -> Result<Self::Disk, OpenError>;
    /// As [`Watch::give_back`].
    fn give_back(&self) -> Result<bool, OpenError>;
}

impl Device for Watch {
    type Disk = Usbfs;

    fn is_gone_within(&self, limit: Duration) -> bool {
        Watch::is_gone_within(self, limit)
    }

    fn age(&self) -> Option<Duration> {
        Watch::age(self)
    }

    fn bound(&self) -> Result<Bound, OpenError> {
        Watch::bound(self)
    }

    fn port(&self) -> Option<String> {
        Watch::port(self)
    }

    fn take(&self, name: &str, had: Bound) -> Result<Usbfs, OpenError> {
        Watch::take(self, name, had)
    }

    fn give_back(&self) -> Result<bool, OpenError> {
        Watch::give_back(self)
    }
}

/// What we know of a disk that is not ours.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Known {
    /// It was not looked at, so it can be tried again.
    NotTouched,
    /// Nothing is in it: a card reader without a card.
    Empty,
    /// The error that ended the look.
    Unread(String),
    Found(Found),
}

/// What a check of a stick that Android has says on its card. [`Card::Plain`] is every other stick.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Card {
    #[default]
    Plain,
    /// The button, and whether "Always do this with this stick" is on.
    Button { always: bool },
    /// Waiting for the user to eject it. @checking: Android is still checking the stick.
    Eject { checking: bool },
    /// It was unmounted without ever being seen open.
    Replug,
    /// Given back after a check that found no bcachefs. @driver: one took it.
    Returned { driver: bool },
}

/// A USB disk that is not ours, as long as it is plugged in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stick {
    pub device: String,
    pub known: Known,
    pub reader: Reader,
    pub card: Card,
}

impl Stick {
    /// One that is not touched, for the sake of @reader.
    pub(crate) fn left(device: &str, reader: Reader) -> Stick {
        Stick {
            device: device.into(),
            known: Known::NotTouched,
            reader,
            card: Card::Plain,
        }
    }

    /// One that was looked at and given back.
    pub(crate) fn looked_at(device: &str, known: Known) -> Stick {
        Stick {
            device: device.into(),
            known,
            reader: Reader::NotKnown,
            card: Card::Plain,
        }
    }

    /// Whether the user can have himself asked for the permission.
    pub fn has_button(&self) -> bool {
        matches!(self.reader, Reader::OneOfSeveral | Reader::Offered)
    }

    pub fn title(&self) -> &'static str {
        match self.card {
            Card::Eject { .. } => return texts::EJECT_FIRST,
            Card::Returned { .. } => return texts::STICK_GIVEN_BACK,
            Card::Button { .. } | Card::Replug | Card::Plain => {}
        }
        match self.reader {
            Reader::Android | Reader::Perhaps => texts::STICK_LEFT,
            _ if self.known == Known::Empty => texts::STICK_EMPTY,
            Reader::Unfinished => texts::STICK_UNFINISHED,
            Reader::NotKnown if self.known == Known::NotTouched => texts::STICK_WAITS,
            Reader::NotKnown => texts::STICK_GIVEN_BACK,
            Reader::App => texts::STICK_IN_USE,
            Reader::Offered | Reader::OneOfSeveral => texts::STICK_NOT_OPEN,
            Reader::Nobody => texts::STICK_UNREAD,
        }
    }

    pub fn text(&self) -> String {
        match self.card {
            Card::Button { .. } => {
                return format!("{} {}", texts::STICK_ANDROIDS, texts::CHECK_WARNING);
            }
            Card::Eject { checking } => {
                let waits = if checking {
                    texts::STILL_CHECKING
                } else {
                    texts::WAITING_FOR_EJECT
                };
                return format!("{} {waits}", texts::EJECT_HOW);
            }
            Card::Replug => return texts::RECHECK.into(),
            Card::Returned { driver: true } => return texts::NO_BCACHEFS.into(),
            Card::Returned { driver: false } => return texts::NO_BCACHEFS_UNPLUG.into(),
            Card::Plain => {}
        }
        let is_held = matches!(&self.known, Known::Found(found) if found.is_held_for_android());
        let (what, has_bcachefs) = match &self.known {
            Known::NotTouched => {
                let text = match self.reader {
                    Reader::Android => texts::STICK_ANDROIDS,
                    Reader::Perhaps => texts::STICK_NOT_TOUCHED,
                    Reader::OneOfSeveral => texts::STICK_ONE_OF_SEVERAL,
                    Reader::NotKnown | Reader::Nobody => texts::STICK_CHECKED,
                    Reader::Unfinished => texts::STICK_TRY_AGAIN,
                    Reader::App => texts::STICK_APPS,
                    Reader::Offered => return String::new(),
                };
                return text.into();
            }
            // A card was put in since.
            Known::Empty if self.reader == Reader::Android => return texts::STICK_ANDROIDS.into(),
            Known::Empty => (texts::STICK_PUT_IN.into(), false),
            Known::Unread(e) => (texts::stick_failed(e), false),
            Known::Found(found) => (found.text(), found.has_bcachefs()),
        };
        let files = match self.reader {
            Reader::OneOfSeveral
            | Reader::NotKnown
            | Reader::Unfinished
            | Reader::App
            | Reader::Offered
            | Reader::Nobody => return what,
            Reader::Perhaps if is_held => texts::IF_ANDROID_OPENS_IT,
            Reader::Perhaps => texts::MAYBE_IN_THE_FILES_APP,
            Reader::Android if has_bcachefs => texts::OTHERS_IN_THE_FILES_APP,
            Reader::Android => texts::IN_THE_FILES_APP,
        };
        format!("{what} {files}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::foreign::Foreign;

    #[test]
    fn the_words_fit_to_who_reads_it() {
        let with = |foreign, reader| Stick {
            reader,
            ..Stick::looked_at("usb:1", Known::Found(Found::of(foreign)))
        };
        let given_back = with(Foreign::Apfs, Reader::NotKnown);
        assert_eq!(
            given_back,
            Stick::looked_at("usb:1", given_back.known.clone())
        );
        assert_eq!(given_back.title(), texts::STICK_GIVEN_BACK);
        let nobodys = with(Foreign::Apfs, Reader::Nobody);
        assert_eq!(nobodys.title(), texts::STICK_UNREAD);
        assert_eq!(given_back.text(), nobodys.text());
        let perhaps = with(Foreign::Apfs, Reader::Perhaps);
        assert_eq!(perhaps.title(), texts::STICK_LEFT);
        let said = format!("{} {}", nobodys.text(), texts::MAYBE_IN_THE_FILES_APP);
        assert_eq!(perhaps.text(), said);
        // NTFS too, on an Android that opens it.
        let ntfs = with(Foreign::Ntfs, Reader::Android);
        assert!(ntfs.text().ends_with(texts::IN_THE_FILES_APP));
        assert_eq!(
            texts::STICK_ONE_OF_SEVERAL,
            "Android is using one of the plugged-in sticks. To find out whether it is this one, the app needs your \
             permission. If it is, the stick stays with Android."
        );
        for (reader, title, text) in [
            (Reader::Android, texts::STICK_LEFT, texts::STICK_ANDROIDS),
            (Reader::Perhaps, texts::STICK_LEFT, texts::STICK_NOT_TOUCHED),
            (
                Reader::OneOfSeveral,
                texts::STICK_NOT_OPEN,
                texts::STICK_ONE_OF_SEVERAL,
            ),
            (Reader::NotKnown, texts::STICK_WAITS, texts::STICK_CHECKED),
            (
                Reader::Unfinished,
                texts::STICK_UNFINISHED,
                texts::STICK_TRY_AGAIN,
            ),
            (Reader::App, texts::STICK_IN_USE, texts::STICK_APPS),
            (Reader::Offered, texts::STICK_NOT_OPEN, ""),
        ] {
            let left = Stick::left("usb:1", reader);
            assert_eq!((left.title(), left.text().as_str()), (title, text));
            let with_button = matches!(reader, Reader::OneOfSeveral | Reader::Offered);
            assert_eq!(left.has_button(), with_button);
        }
        let offered = Stick::left("usb:1", Reader::Offered);
        let old = "To open it, open this app again by its icon.";
        assert!(offered.has_button(), "the refused card has the button");
        assert!(!offered.text().contains(old));
        assert!(!offered.text().contains("open this app again"));
        let unread = Stick::looked_at("usb:1", Known::Unread("why".into()));
        assert_eq!(unread.reader, Reader::NotKnown);
        let mut empty = Stick::looked_at("usb:1", Known::Empty);
        assert_eq!(
            (empty.title(), empty.text().as_str()),
            (texts::STICK_EMPTY, texts::STICK_PUT_IN)
        );
        empty.reader = Reader::Android;
        assert_eq!(
            (empty.title(), empty.text().as_str()),
            (texts::STICK_LEFT, texts::STICK_ANDROIDS)
        );
        assert_eq!(unread.text(), texts::stick_failed("why"));
    }
}
