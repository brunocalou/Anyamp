//! The DJ deck's hold on what plays: its speed (a hand on the record, the
//! pitch fader, the motor spinning up and braking) and, for the sound
//! Anyamp plays itself, a filter and an echo. Anyamp's engine does all of
//! it, backwards too on the desktops; a provider's page (Spotify, YouTube)
//! takes the speed alone, forwards (held still, it pauses).

use std::cell::Cell;

use nsh_core::prelude::*;

use crate::{
    audio::{self, dsp::Deck},
    player,
    plugins::{self, Engine, RemoteCommand},
};

/// What the deck can do with what plays now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Caps {
    /// Its speed changes.
    pub speed: bool,
    /// It plays backwards (a scratch back).
    pub backwards: bool,
    /// The filter and the echo apply.
    pub effects: bool,
}

/// What the deck can do now (tracked).
pub fn caps() -> Caps {
    if player::current().is_none() {
        return Caps::default();
    }
    if player::media().processed {
        return Caps { speed: true, backwards: cfg!(not(target_arch = "wasm32")), effects: true };
    }
    let remote = player::current()
        .and_then(|t| plugins::by_id(&t.source))
        .is_some_and(|p| p.engine() == Engine::Remote && plugins::webapp::available());
    Caps { speed: remote, backwards: false, effects: false }
}

thread_local! {
    /// What a page was last told, and when (ms), so a moving hand sends at
    /// most a few changes a second.
    static SENT: Cell<(f32, f64)> = const { Cell::new((1.0, 0.0)) };
    /// A change held back by that, sent a moment later.
    static PENDING: Cell<Option<f32>> = const { Cell::new(None) };
}

/// Applies the deck to what plays now.
pub fn apply(deck: Deck) {
    if untracked(player::media).processed {
        audio::set_deck(deck);
        return;
    }
    let Some(plugin) = untracked(player::current).and_then(|t| plugins::by_id(&t.source)) else { return };
    if plugin.engine() != Engine::Remote {
        return;
    }
    let rate = deck.rate.max(0.0);
    let now = nsh_core::time::unix_ms();
    let (last, at) = SENT.with(Cell::get);
    // Held still and moving again go at once; the rest a few times a second.
    let edge = (last < 0.07) != (rate < 0.07);
    if !edge && now - at < 90.0 {
        let first = PENDING.with(|p| p.replace(Some(rate))).is_none();
        if first {
            crate::ui::root::spawn_task(async move {
                timer(std::time::Duration::from_millis(100)).await;
                if let Some(rate) = PENDING.with(Cell::take) {
                    send(plugin, rate);
                }
            });
        }
        return;
    }
    PENDING.with(Cell::take);
    send(plugin, rate);
}

fn send(plugin: &'static dyn plugins::Plugin, rate: f32) {
    SENT.with(|s| s.set((rate, nsh_core::time::unix_ms())));
    crate::ui::root::spawn_task(async move {
        let _ = plugin.remote(RemoteCommand::Rate(rate)).await;
    });
}

/// Puts what plays back as recorded (leaving the deck).
pub fn reset() {
    PENDING.with(Cell::take);
    if untracked(player::media).processed {
        audio::set_deck(Deck::default());
    } else if SENT.with(Cell::get).0 != 1.0 {
        if let Some(plugin) = untracked(player::current).and_then(|t| plugins::by_id(&t.source))
            && plugin.engine() == Engine::Remote
        {
            send(plugin, 1.0);
        }
    }
}
