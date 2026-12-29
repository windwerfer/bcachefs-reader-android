// SPDX-License-Identifier: GPL-2.0-only
//! The app's settings (plan-goal6 S6): in memory for whoever asks, and in one small text file in the
//! app's own files directory, so that they outlive the process. That file is trusted only if it is
//! to the letter one that this version writes, or one before it; anything else gives the defaults.

use std::fs::{self, File};
use std::io::{self, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;

use abfs_android_glue::{Priority, log};
use abfs_ui::egui::ThemePreference;

/// The name of the file.
pub const FILE: &str = "settings.txt";
/// The most bytes read of it, more than any text of [`Settings::text`] has.
const READ_MAX: u64 = 1024;

/// What a file from before there was [`Settings::every_stick`] can have where the option for unverified files was, which
/// is gone since 2026-12-29: nothing, or its line.
const OLD_LINES: [&str; 3] = [
    "",
    "open unverified files too: off\n",
    "open unverified files too: on\n",
];

/// How often the user was asked for something that is asked twice at most.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Asked {
    #[default]
    No,
    /// Without an answer so far: the question can close by itself.
    Once,
    /// Answered, or asked twice.
    Done,
}

impl Asked {
    pub(crate) fn once_more(self) -> Asked {
        match self {
            Asked::No => Asked::Once,
            Asked::Once | Asked::Done => Asked::Done,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Settings {
    pub appearance: ThemePreference,
    /// Whether the app may show notifications ([`crate::api::notices_asked`]).
    pub notices_asked: Asked,
    /// Whether Android offers the app for every USB stick that is plugged in.
    pub every_stick: bool,
}

impl Settings {
    /// What holds unless the file says otherwise.
    pub const DEFAULT: Settings = Settings {
        appearance: ThemePreference::System,
        notices_asked: Asked::No,
        every_stick: false,
    };

    fn text(self) -> String {
        let every_stick = if self.every_stick { "on" } else { "off" };
        self.text_with(&format!("check every USB stick: {every_stick}\n"))
    }

    /// The text with the lines @between, one of [`OLD_LINES`] in an older file.
    fn text_with(self, between: &str) -> String {
        let appearance = match self.appearance {
            ThemePreference::System => "system",
            ThemePreference::Light => "light",
            ThemePreference::Dark => "dark",
        };
        let notices_asked = match self.notices_asked {
            Asked::No => "no",
            Asked::Once => "once",
            Asked::Done => "yes",
        };
        format!(
            "bcachefs reader settings, version 1\n\
             asked for notifications: {notices_asked}\n\
             {between}\
             appearance: {appearance}\n"
        )
    }

    /// The settings whose [`Self::text`] is @text, now or before there was [`Self::every_stick`].
    fn parse(text: &[u8]) -> Option<Settings> {
        let appearances = [
            ThemePreference::System,
            ThemePreference::Light,
            ThemePreference::Dark,
        ];
        let asked = [Asked::No, Asked::Once, Asked::Done];
        let all = asked.into_iter().flat_map(|notices_asked| {
            appearances.map(|appearance| Settings {
                appearance,
                notices_asked,
                every_stick: false,
            })
        });
        let mut all = all.flat_map(|settings| {
            [false, true].map(|every_stick| Settings {
                every_stick,
                ..settings
            })
        });
        let is_old = |settings: &Settings| {
            let texts = OLD_LINES.map(|old| settings.text_with(old));
            !settings.every_stick && texts.iter().any(|one| one.as_bytes() == text)
        };
        all.find(|settings| settings.text().as_bytes() == text || is_old(settings))
    }
}

/// The settings kept in @dir, the defaults if there are none.
fn read(dir: &Path) -> io::Result<Settings> {
    let file = match File::open(dir.join(FILE)) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Settings::DEFAULT),
        opened => opened?,
    };
    let mut text = Vec::new();
    file.take(READ_MAX).read_to_end(&mut text)?;
    Settings::parse(&text)
        .ok_or_else(|| io::Error::new(ErrorKind::InvalidData, "not as this version writes it"))
}

/// @settings beside the file in @dir, on the storage once this returns.
fn write_new(dir: &Path, settings: Settings) -> io::Result<()> {
    let mut file = File::create(new_file(dir))?;
    file.write_all(settings.text().as_bytes())?;
    file.sync_all()
}

fn new_file(dir: &Path) -> PathBuf {
    dir.join(format!("{FILE}.new"))
}

/// What was renamed or removed in @dir is so on the storage too.
fn sync(dir: &Path) -> io::Result<()> {
    File::open(dir)?.sync_all()
}

struct State {
    /// The app's files directory, once it is known.
    dir: Option<PathBuf>,
    now: Settings,
    /// The last change is not in the file.
    unsaved: bool,
}

/// The settings and their file. Who holds several of these locks took them in this order.
struct Keeper {
    /// Held by the one who writes, until that is on the storage.
    writing: Mutex<()>,
    /// Held only to put the new file in its place or to remove the one there.
    placing: Mutex<()>,
    /// Held only to look at it or to change it.
    state: Mutex<State>,
}

/// Those of the app.
static KEEPER: Keeper = Keeper::new();

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Keeper {
    const fn new() -> Keeper {
        Keeper {
            writing: Mutex::new(()),
            placing: Mutex::new(()),
            state: Mutex::new(State {
                dir: None,
                now: Settings::DEFAULT,
                unsaved: false,
            }),
        }
    }

    /// The settings are those kept in @dir from now on; only the first call does anything. A file that is
    /// not used is removed.
    fn start(&self, dir: &Path) {
        let read = read(dir);
        {
            let mut state = locked(&self.state);
            if state.dir.is_some() {
                return;
            }
            state.dir = Some(dir.to_path_buf());
            state.now = *read.as_ref().unwrap_or(&Settings::DEFAULT);
        }
        match read {
            Ok(_) => {}
            Err(e) => {
                let line = format!("{FILE} is not used, the settings are the defaults: {e}");
                log(Priority::Warn, &line);
                if let Err(e) = self.remove(dir) {
                    self.failed(&format!("{FILE} could not be removed: {e}"));
                }
            }
        }
    }

    /// Whether @change made them others, and whether they are to be saved: also if an earlier change was not.
    fn set(&self, change: impl FnOnce(&mut Settings)) -> (bool, bool) {
        let mut state = locked(&self.state);
        let before = state.now;
        change(&mut state.now);
        let changed = state.now != before;
        (changed, changed || state.unsaved)
    }

    fn dir_and_now(&self) -> (Option<PathBuf>, Settings) {
        let state = locked(&self.state);
        (state.dir.clone(), state.now)
    }

    /// The last change is not in the file, and @why; logged once.
    fn failed(&self, why: &str) {
        if !std::mem::replace(&mut locked(&self.state).unsaved, true) {
            let line = format!("the settings could not be saved: {why}");
            log(Priority::Error, &line);
        }
    }

    fn remove(&self, dir: &Path) -> io::Result<()> {
        {
            let _placing = locked(&self.placing);
            match fs::remove_file(dir.join(FILE)) {
                Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
                removed => removed?,
            }
        }
        sync(dir)
    }

    /// Puts the new file, which has @settings, in its place, unless they are others by now: whoever changed
    /// them writes them too.
    fn place(&self, dir: &Path, settings: Settings) -> io::Result<bool> {
        {
            let _placing = locked(&self.placing);
            if locked(&self.state).now != settings {
                return Ok(false);
            }
            fs::rename(new_file(dir), dir.join(FILE))?;
        }
        sync(dir).map(|()| true)
    }

    /// Writes them as they are now. If the write fails, the earlier file goes too.
    fn save(&self) {
        let (Some(dir), _) = self.dir_and_now() else {
            return self.failed("the app's files directory is not known");
        };
        let _writing = locked(&self.writing);
        // Maybe newer: the last to write has the newest.
        let (_, now) = self.dir_and_now();
        match write_new(&dir, now).and_then(|()| self.place(&dir, now)) {
            Ok(true) => {
                let mut state = locked(&self.state);
                // A newer change may have found nobody to write it.
                if state.now == now {
                    state.unsaved = false;
                }
            }
            Ok(false) => {}
            Err(e) => {
                let left = self.remove(&dir).err();
                let left =
                    left.map(|left| format!("; the earlier one could not be removed: {left}"));
                self.failed(&format!("{FILE}: {e}{}", left.unwrap_or_default()));
            }
        }
    }
}

/// Reads the settings kept in @dir, the app's files directory; before the first file is opened.
pub fn start(dir: &Path) {
    KEEPER.start(dir);
}

/// The settings, and whether their last change could not be saved.
pub fn now() -> (Settings, bool) {
    let state = locked(&KEEPER.state);
    (state.now, state.unsaved)
}

/// Whether @change made the settings others. They hold at once; a thread of their own writes them, as the
/// one that draws must not wait for the storage.
pub fn change(change: impl FnOnce(&mut Settings)) -> bool {
    let (changed, to_save) = KEEPER.set(change);
    if to_save {
        let thread = thread::Builder::new().name("abfs-settings".into());
        if locked(&KEEPER.state).dir.is_none() {
            KEEPER.failed("the app's files directory is not known");
        } else if let Err(e) = thread.spawn(|| KEEPER.save()) {
            KEEPER.failed(&format!("no thread to write them: {e}"));
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    const SET: Settings = Settings {
        appearance: ThemePreference::Dark,
        notices_asked: Asked::Done,
        every_stick: true,
    };

    /// A directory of its own, removed on drop.
    struct Dir(PathBuf);

    impl Dir {
        fn new(test: &str) -> Dir {
            let name = format!("abfs-settings-{}-{test}", std::process::id());
            let dir = std::env::temp_dir().join(name);
            fs::create_dir(&dir).expect("a scratch directory");
            Dir(dir)
        }

        fn file(&self) -> PathBuf {
            self.0.join(FILE)
        }

        /// What an app that starts now has.
        fn started(&self) -> Keeper {
            let keeper = Keeper::new();
            keeper.start(&self.0);
            keeper
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            if let Err(e) = fs::remove_dir_all(&self.0) {
                eprintln!("removing {}: {e}", self.0.display());
            }
        }
    }

    fn is(keeper: &Keeper) -> (Settings, bool) {
        let state = locked(&keeper.state);
        (state.now, state.unsaved)
    }

    #[test]
    fn what_was_set_is_there_after_a_restart() {
        let dir = Dir::new("restart");
        assert_eq!(is(&dir.started()), (Settings::default(), false), "no file");
        for notices_asked in [Asked::Once, Asked::No, Asked::Done] {
            for appearance in [
                ThemePreference::Dark,
                ThemePreference::Light,
                ThemePreference::System,
            ] {
                let settings = Settings {
                    appearance,
                    notices_asked,
                    every_stick: appearance == ThemePreference::Light,
                };
                let app = dir.started();
                assert_eq!(app.set(|s| *s = settings), (true, true), "{settings:?}");
                assert_eq!(app.set(|s| *s = settings), (false, false), "the same");
                app.save();
                assert_eq!(is(&app), (settings, false));
                assert_eq!(is(&dir.started()), (settings, false));
                let files = fs::read_dir(&dir.0).expect("the directory").count();
                assert_eq!(files, 1, "nothing beside it");
            }
        }
        // A second directory changes nothing.
        let app = dir.started();
        app.set(|s| *s = SET);
        app.start(&dir.0);
        assert_eq!(is(&app).0, SET);
    }

    #[test]
    fn a_question_without_an_answer_comes_twice_at_most() {
        let once = Asked::default().once_more();
        assert_eq!(once, Asked::Once);
        assert_eq!(once.once_more(), Asked::Done);
        assert_eq!(Asked::Done.once_more(), Asked::Done);
    }

    #[test]
    fn the_file_can_be_read_by_a_person() {
        assert_eq!(
            SET.text(),
            "bcachefs reader settings, version 1\nasked for notifications: yes\ncheck every USB stick: on\n\
             appearance: dark\n"
        );
        assert_eq!(Settings::DEFAULT, Settings::default());
        assert!((SET.text().len() as u64) < READ_MAX / 2);
    }

    #[test]
    fn an_older_file_is_read_and_the_app_is_not_offered() {
        let dir = Dir::new("old");
        for line in OLD_LINES {
            let old = format!(
                "bcachefs reader settings, version 1\nasked for notifications: yes\n\
                 {line}appearance: dark\n"
            );
            fs::write(dir.file(), &old).expect("written");
            let app = dir.started();
            let every_stick = false;
            assert_eq!(is(&app), (Settings { every_stick, ..SET }, false));
            assert_eq!(
                app.set(|s| s.appearance = ThemePreference::Light),
                (true, true)
            );
            app.save();
            let now = fs::read_to_string(dir.file()).expect("the file");
            let light = "notifications: yes\ncheck every USB stick: off\nappearance: light\n";
            assert!(now.ends_with(light), "without the option: {now}");
        }
    }

    /// No part of @good, and nothing that is another by a bit or more, is taken for a file of settings.
    fn assert_only_whole(good: &str) {
        assert!(Settings::parse(good.as_bytes()).is_some());
        let mut bad: Vec<Vec<u8>> = (0..good.len())
            .map(|end| good.as_bytes()[..end].to_vec())
            .collect();
        // Each bit of it the other way round.
        for bit in 0..good.len() * 8 {
            let mut one = good.as_bytes().to_vec();
            one[bit / 8] ^= 1 << (bit % 8);
            bad.push(one);
        }
        bad.extend([
            format!("{good}\n").into_bytes(),
            format!("{good}more: on\n").into_bytes(),
            good.replace("version 1", "version 2").into_bytes(),
            good.replace(": yes", ": YES").into_bytes(),
            good.replace('\n', "\r\n").into_bytes(),
            [good.as_bytes(), &[0; 4096]].concat(),
            vec![0xff; 1 << 20],
        ]);
        for text in bad {
            assert_eq!(Settings::parse(&text), None, "{} bytes", text.len());
        }
    }

    #[test]
    fn a_file_with_any_doubt_gives_the_defaults() {
        let dir = Dir::new("doubt");
        for good in OLD_LINES.map(|old| SET.text_with(old)) {
            assert_only_whole(&good);
        }
        assert_only_whole(&SET.text());
        assert_only_whole(&Settings::DEFAULT.text().replace(": no", ": yes"));
        for text in ["", "open unverified files too: on\n", &"x".repeat(1 << 20)] {
            fs::write(dir.file(), text).expect("written");
            let app = dir.started();
            assert_eq!(is(&app), (Settings::default(), false));
            assert!(!dir.file().exists(), "told once");
        }
        fs::create_dir(dir.file()).expect("a directory in its place");
        let app = dir.started();
        assert_eq!(is(&app), (Settings::default(), true), "not removed: told");
        fs::remove_dir(dir.file()).expect("out of the way");
        assert_eq!(app.set(|_| ()), (false, true));
        app.save();
        assert_eq!(is(&app), (Settings::default(), false));
        assert_eq!(read(&dir.0).expect("written"), Settings::default());
    }

    #[test]
    fn who_wrote_the_earlier_settings_does_not_put_them_in_place_of_newer_ones() {
        let dir = Dir::new("in-flight");
        let app = dir.started();
        app.set(|s| *s = SET);
        write_new(&dir.0, SET).expect("written");
        app.set(|s| *s = Settings::DEFAULT);
        assert!(!app.place(&dir.0, SET).expect("no failure"));
        assert!(!dir.file().exists());
        // The process ends here: what is left beside the file counts for nothing.
        assert!(new_file(&dir.0).exists());
        assert_eq!(is(&dir.started()), (Settings::default(), false));
        app.save();
        assert_eq!(is(&dir.started()), (Settings::default(), false));
        assert!(!new_file(&dir.0).exists());
    }

    #[test]
    fn a_failed_write_is_told_and_leaves_no_earlier_file() {
        let dir = Dir::new("failed");
        let app = dir.started();
        app.set(|s| *s = SET);
        app.save();
        // In the way of the new file.
        let new = dir.0.join(format!("{FILE}.new"));
        fs::create_dir(&new).expect("in the way");
        app.set(|s| s.appearance = ThemePreference::Light);
        app.save();
        assert!(is(&app).1, "told");
        assert_eq!(is(&dir.started()).0, Settings::default(), "not the earlier");
        // It holds until the app ends, and is saved once that can be done.
        app.set(|s| *s = SET);
        app.save();
        assert_eq!(is(&app), (SET, true));
        assert_eq!(is(&dir.started()).0, Settings::default());
        fs::remove_dir(&new).expect("out of the way");
        app.save();
        assert_eq!(is(&app), (SET, false));
        assert_eq!(is(&dir.started()).0, SET);
    }

    #[test]
    fn without_a_place_for_the_file_a_change_is_told_as_unsaved() {
        let app = Keeper::new();
        app.save();
        assert!(is(&app).1);
        let dir = Dir::new("gone");
        let app = dir.started();
        fs::remove_dir(&dir.0).expect("removed");
        app.set(|s| *s = SET);
        app.save();
        assert_eq!(is(&app), (SET, true));
        fs::create_dir(&dir.0).expect("for the drop");
        // Neither the new file nor the removal of the earlier one.
        fs::create_dir(dir.file()).expect("in its place");
        app.save();
        assert_eq!(is(&app), (SET, true));
    }
}
