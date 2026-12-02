//! New versions of the app, from the releases bucket (`nsh.json`
//! `"updater"`: a manifest signed with the release key, which the app checks
//! before it downloads anything). NSH's updater does the work and asks the
//! user in its own window (as Sparkle does on macOS): Install Update, Skip
//! This Version, Remind Me Later, then Install and Relaunch or Install on
//! Quit, or every update without asking once the user chooses so.
//!
//! The app looks on its own a little after it starts and then every few
//! hours, quietly (nothing shows when it is up to date, offline, or the
//! version was skipped); Settings' "Check for updates" asks out loud. In a
//! development run (`nsh run`) and on the web there is nothing to update.

use std::time::Duration;

use nsh_core::{
    prelude::*,
    runtime::{UpdatePromptOptions, prompt_for_update},
};

/// How long after the start the first look waits (the app settles first),
/// and how often it looks again while it runs.
const FIRST: Duration = Duration::from_secs(20);
const EVERY: Duration = Duration::from_secs(6 * 60 * 60);

/// Starts looking for updates (the desktops' packaged app; nothing
/// elsewhere).
pub fn init() {
    if !available() {
        return;
    }
    crate::ui::root::spawn_task(async {
        timer(FIRST).await;
        loop {
            prompt_for_update(options().quiet(true)).await;
            timer(EVERY).await;
        }
    });
}

/// Looks now, as the user asked: every outcome shows, "up to date" too.
pub fn check_now() {
    spawn(prompt_for_update(options()));
}

/// Whether this app updates itself: a desktop app (installed apps on the
/// web update with the site; phones from their stores).
pub fn available() -> bool {
    cfg!(not(target_arch = "wasm32")) && os().is_desktop()
}

/// The notes in the app's language when the release has them.
fn options() -> UpdatePromptOptions {
    UpdatePromptOptions::default().locale(locale().to_string())
}
