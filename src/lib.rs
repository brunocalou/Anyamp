//! Anyamp: a music player for local files and any provider through plugins,
//! with playlists, Winamp skins, themes and four languages. `nsh.json`
//! `"root"` names [`App`].

mod audio;
mod backdrops;
mod blobs;
mod blocker;
mod deck;
mod history;
mod library;
mod local_scan;
mod lyrics;
mod media_keys;
mod model;
mod order;
mod pages;
mod remote;
mod persist;
mod player;
mod plugins;
mod radio;
mod secrets;
mod settings;
mod shell;
mod skins;
mod themes;
mod ui;
mod updates;
// The engine keeps the whole of what skins read (some fields only scripts use).
#[allow(dead_code)]
mod wal;
#[cfg(target_arch = "wasm32")]
mod web;
mod windows;

use nsh_core::prelude::*;

#[doc(hidden)]
#[cfg(not(target_arch = "wasm32"))]
pub use windows::keep_process;

/// The app's UI set (`nsh.json` `"rust"`).
#[native_module("anyamp/native")]
fn native(registry: &mut Registry) {
    registry.register::<App>();
}

/// The app's root: the stores, the player's engine and the shell.
#[component]
pub fn App() -> impl IntoElement {
    ui::root::init();
    blocker::init();
    settings::init();
    library::init();
    history::init();
    plugins::init();
    remote::init();
    player::init();
    media_keys::init();
    skins::init();
    backdrops::init();
    shell::init();
    updates::init();
    windows::init();
    windows::main(|| {
        view()
            .flex_1()
            .bg(move || ui::tokens::background())
            .text_color(move || ui::tokens::foreground())
            .child(backdrops::layer())
            .child(shell::localized())
            .child(player::host())
            .child(plugins::webapp::host())
            .child(ui::dialog::host())
            .child(ui::toast::host())
    })
}
