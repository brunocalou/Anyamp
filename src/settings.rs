//! The user's preferences: appearance, color theme, language, which player shows, the
//! Winamp skin and its scale. Kept in storage and applied by effects of the
//! root.

use std::cell::Cell;

use nsh_core::{platform::Locale, prelude::*};
use serde::{Deserialize, Serialize};

use crate::persist;

const KEY: &str = "anyamp.settings";

/// System, light or dark.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

/// Which player draws the controls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlayerMode {
    /// Anyamp's own bar and Now Playing view.
    #[default]
    Modern,
    /// The classic main window, drawn by the active Winamp skin.
    Winamp,
}

/// The settings kept between runs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: Theme,
    /// `None` follows the system's language.
    pub language: Option<String>,
    pub player_mode: PlayerMode,
    pub active_skin: Option<String>,
    /// The Winamp window's scale (1, 1.5, 2, 3).
    pub winamp_scale: f32,
    pub volume: f32,
    pub shuffle: bool,
    pub repeat: Repeat,
    /// -1 (left) to 1 (right).
    pub balance: f32,
    pub eq: crate::audio::dsp::Eq,
    /// The Winamp windows shown, and their options.
    pub winamp: WinampOptions,
    /// The Video view's effect.
    pub video_effect: crate::pages::video::Effect,
    /// The sidebar shows its icons alone (on wide windows).
    pub sidebar_collapsed: bool,
    /// The color theme: a preset's id, or `custom` ([`crate::themes`]).
    pub color_theme: String,
    /// The user's own theme, kept while a preset is in use.
    pub custom_theme: Option<crate::themes::Palette>,
    /// The saved theme the user's own was opened from to edit, which Save
    /// updates.
    pub custom_origin: Option<String>,
    /// The themes the user saved, listed with the presets.
    pub saved_themes: Vec<crate::themes::Saved>,
}

/// What the Winamp visualizer draws.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Vis {
    #[default]
    Spectrum,
    Oscilloscope,
    Off,
}

/// The Winamp player's own options.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WinampOptions {
    pub show_eq: bool,
    pub show_playlist: bool,
    pub main_shaded: bool,
    pub eq_shaded: bool,
    pub playlist_shaded: bool,
    /// Rows of the playlist editor beyond its smallest (29 px each).
    pub playlist_rows: u32,
    pub time_remaining: bool,
    pub always_on_top: bool,
    pub vis: Vis,
}

impl Default for WinampOptions {
    fn default() -> Self {
        Self {
            show_eq: true,
            show_playlist: true,
            main_shaded: false,
            eq_shaded: false,
            playlist_shaded: false,
            playlist_rows: 4,
            time_remaining: false,
            always_on_top: false,
            vis: Vis::Spectrum,
        }
    }
}

/// What happens at the end of the queue.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: Theme::System,
            language: None,
            player_mode: PlayerMode::Modern,
            active_skin: None,
            winamp_scale: 2.0,
            volume: 0.8,
            shuffle: false,
            repeat: Repeat::Off,
            balance: 0.0,
            eq: crate::audio::dsp::Eq::default(),
            winamp: WinampOptions::default(),
            video_effect: Default::default(),
            sidebar_collapsed: false,
            color_theme: crate::themes::DEFAULT.into(),
            custom_theme: None,
            custom_origin: None,
            saved_themes: Vec::new(),
        }
    }
}

/// The languages the app ships, with their names in themselves.
/// The languages the app is translated to (`locales/`), each named in
/// itself, as the language picker lists them.
pub const LANGUAGES: [(&str, &str); 4] =
    [("en", "English"), ("es", "Español"), ("pt-BR", "Português (Brasil)"), ("zh", "简体中文")];

thread_local! {
    static STORE: Cell<Option<Signal<Settings>>> = const { Cell::new(None) };
}

/// The settings signal (made by the root).
pub fn settings() -> Signal<Settings> {
    STORE.with(|s| s.get()).expect("settings::init runs in the root")
}

/// Reads one field (tracked where it is read).
pub fn get<R>(f: impl FnOnce(&Settings) -> R) -> R {
    settings().with(f)
}

/// Changes the settings and keeps them.
pub fn update(f: impl FnOnce(&mut Settings)) {
    let store = settings();
    store.update(f);
    store.with_untracked(|s| persist::save(KEY, s));
}

/// Changes the settings without keeping them yet (a color being dragged);
/// [`save`] keeps them.
pub fn update_quietly(f: impl FnOnce(&mut Settings)) {
    settings().update(f);
}

/// Makes the store and applies appearance, color theme and language as they
/// change.
pub fn init() {
    let store = signal(persist::load::<Settings>(KEY).unwrap_or_default());
    STORE.with(|s| s.set(Some(store)));
    let theme = computed(move || store.with(|s| s.theme));
    effect(move || {
        set_color_scheme(match theme.get() {
            Theme::System => Appearance::System,
            Theme::Light => Appearance::Light,
            Theme::Dark => Appearance::Dark,
        });
    });
    let color_theme =
        computed(move || store.with(|s| (s.color_theme.clone(), s.custom_theme.clone(), s.saved_themes.clone())));
    effect(move || {
        let (id, custom, saved) = color_theme.get();
        crate::themes::apply(&id, custom.as_ref(), &saved);
    });
    let language = computed(move || store.with(|s| s.language.clone()));
    effect(move || {
        set_locale(language.get().as_deref().and_then(|tag| Locale::parse(tag)));
    });
}
