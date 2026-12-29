// SPDX-License-Identifier: GPL-2.0-only
//! The app's settings from one start to the next (plan-goal6 S6), through its own calls. One test: the
//! settings are those of the process.

use std::path::Path;
use std::time::{Duration, Instant};

use abfs_app::api;
use abfs_app::settings::{self, Asked, FILE, Settings};
use abfs_app::vold::Word;
use abfs_ui::egui::ThemePreference;

/// Waits until the file in @dir ends with @text: another thread writes it.
fn wait_for(dir: &Path, text: &str) {
    let end = Instant::now() + Duration::from_secs(60);
    loop {
        let now = std::fs::read_to_string(dir.join(FILE)).unwrap_or_else(|e| e.to_string());
        if now.ends_with(text) {
            return;
        }
        assert!(Instant::now() < end, "not {text:?} but {now:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn the_kept_settings_hold_before_the_first_open_and_a_change_is_kept() {
    let dir = std::env::temp_dir().join(format!("abfs-app-{}-settings", std::process::id()));
    std::fs::create_dir(&dir).expect("a scratch directory");
    let kept = "bcachefs reader settings, version 1\nasked for notifications: no\n\
        open unverified files too: on\nappearance: dark\n";
    std::fs::write(dir.join(FILE), kept).expect("written");

    assert_eq!(api::snapshot().settings, Settings::default());
    api::start(&dir);
    let snapshot = api::snapshot();
    let settings = Settings {
        appearance: ThemePreference::Dark,
        notices_asked: Asked::No,
        every_stick: false,
    };
    assert_eq!((snapshot.settings, snapshot.unsaved), (settings, false));

    // The line of an option that there is no more is gone with the first change, and nothing else.
    api::set_appearance(ThemePreference::Light);
    let now = api::snapshot().settings.appearance;
    assert_eq!(now, ThemePreference::Light, "at once");
    let asked = "\ncheck every USB stick: off\nappearance: light\n";
    wait_for(&dir, &format!("notifications: no{asked}"));
    api::notices_asked();
    wait_for(&dir, &format!("notifications: once{asked}"));
    api::notices_answered();
    wait_for(&dir, &format!("notifications: yes{asked}"));
    // An answer to the first question is one too: there is no second.
    settings::change(|settings| settings.notices_asked = Asked::No);
    wait_for(&dir, &format!("notifications: no{asked}"));
    api::notices_answered();
    wait_for(&dir, &format!("notifications: yes{asked}"));
    // Android is told at the start and after each change.
    let offer = || {
        let next = api::wait_for_next(Some(Duration::ZERO), &|| Word::Nothing);
        next.map(|next| next.to_java())
    };
    let is = |on: &str| Some(vec!["offer".to_string(), on.to_string()]);
    assert_eq!(offer(), is("off"));
    assert_eq!(offer(), None);
    api::set_every_stick(true);
    assert_eq!(offer(), is("on"));
    assert_eq!(offer(), None);
    wait_for(&dir, "\ncheck every USB stick: on\nappearance: light\n");
    // Many in a row: the last one stays.
    for n in 0..=20 {
        api::set_appearance([ThemePreference::Dark, ThemePreference::Light][n % 2]);
    }
    wait_for(&dir, "\nappearance: dark\n");
    assert!(!api::snapshot().unsaved);
    // A thread that writes the same once more may still be in it.
    let end = Instant::now() + Duration::from_secs(60);
    while let Err(e) = std::fs::remove_dir_all(&dir) {
        assert!(Instant::now() < end, "removing {}: {e}", dir.display());
        std::thread::sleep(Duration::from_millis(5));
    }
}
