//! Anyamp's own audio engine, for sources it can decode (local files on the
//! desktops, any URL on the web): playback with Winamp's 10-band equalizer
//! and preamp, balance, and the spectrum and waveform the visualizers draw.
//! Sources it cannot reach (Spotify Connect, YouTube's player) play
//! elsewhere and pass none of this.

pub mod dsp;
#[cfg(not(target_arch = "wasm32"))]
mod native;
#[cfg(target_arch = "wasm32")]
mod web;

#[cfg(not(target_arch = "wasm32"))]
use native as engine;
#[cfg(target_arch = "wasm32")]
use web as engine;

/// Where the engine is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub position_ms: u64,
    pub duration_ms: Option<u64>,
    pub playing: bool,
    pub ended: bool,
    pub error: Option<String>,
    pub sample_rate: u32,
    pub channels: u32,
    pub kbps: u32,
}

/// Whether the engine plays `src` (else the platform's player does).
pub fn plays(src: &str) -> bool {
    engine::plays(src)
}

static OPENED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Starts playing `src`, replacing what played; the number of this opening.
pub fn open(src: &str) -> u64 {
    engine::open(src);
    OPENED.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1
}

/// Stops opening `opened`, if nothing opened since.
pub fn stop_if(opened: u64) {
    if OPENED.load(std::sync::atomic::Ordering::SeqCst) == opened {
        engine::stop()
    }
}

pub fn play() {
    engine::play()
}

pub fn pause() {
    engine::pause()
}

pub fn seek(ms: u64) {
    engine::seek(ms)
}

/// Applies volume, balance and the equalizer, now and to what opens next.
pub fn set_params(params: dsp::Params) {
    engine::set_params(params)
}

pub fn state() -> Option<State> {
    engine::state()
}

/// Sets the DJ deck's speed (below 0: backwards), filter and echo. The
/// desktops' engine does all of it; the web's, speed alone (forwards).
pub fn set_deck(deck: dsp::Deck) {
    engine::set_deck(deck)
}

/// `bars` levels 0..1 of what plays now, low to high.
pub fn spectrum(bars: usize) -> Vec<f32> {
    engine::spectrum(bars)
}

/// `points` samples -1..1 of what plays now.
pub fn waveform(points: usize) -> Vec<f32> {
    engine::waveform(points)
}

#[cfg(target_os = "macos")]
mod tap;

/// Plays what the web views play through the DJ deck (`true`), or stops:
/// a muted tap on them feeds the engine, so the deck's scratches (back
/// too), filter and echo work on Spotify and YouTube. macOS only; called
/// again while the deck is open, it starts once the tap is up.
pub fn live(on: bool) {
    #[cfg(target_os = "macos")]
    {
        tap::want_live(on);
        if on && tap::live() {
            if !native::live_open() {
                native::open_live(tap::take_live);
            }
        } else {
            native::stop_live();
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = on;
}

/// Whether the DJ deck plays the web views live ([`live`]).
pub fn live_running() -> bool {
    #[cfg(target_os = "macos")]
    {
        tap::live() && native::live_running()
    }
    #[cfg(not(target_os = "macos"))]
    false
}

#[cfg(target_os = "windows")]
mod loopback;

/// What hears the system's sound for the visualizers: the process tap on
/// macOS, the output device's loopback on Windows.
#[cfg(target_os = "macos")]
use tap as system;
#[cfg(target_os = "windows")]
use loopback as system;

/// Listens (`true`) to what the web views play, for the visualizers: the
/// system's process tap on macOS, the output device's loopback on Windows;
/// nothing elsewhere.
pub fn listen(on: bool) {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    system::want(on);
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let _ = on;
}

/// How listening to the web views goes.
#[derive(Clone, Debug, PartialEq)]
pub enum Listening {
    /// It hears them.
    Hearing,
    /// It is starting, or hears silence.
    Waiting,
    /// It cannot (no permission, an older macOS, another platform).
    Unavailable(String),
}

pub fn listening() -> Listening {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        if system::hearing() {
            return Listening::Hearing;
        }
        match system::running() {
            Err(e) => Listening::Unavailable(e),
            Ok(_) => Listening::Waiting,
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    Listening::Unavailable(String::new())
}

/// Whether listening needs the user's permission, which the system's
/// settings give (macOS's "record audio from other apps").
pub fn listening_needs_permission() -> bool {
    cfg!(target_os = "macos")
}

/// What the web views play as heard by the system, when it is heard:
/// `bars` levels and `points` samples, as [`spectrum`] and [`waveform`].
pub fn heard(bars: usize, points: usize) -> Option<(Vec<f32>, Vec<f32>)> {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        if !system::hearing() {
            return None;
        }
        let s = system::samples();
        let wave = (0..points).map(|i| s[i * s.len() / points]).collect();
        Some((dsp::bars(&dsp::magnitudes(&s), bars), wave))
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = (bars, points);
        None
    }
}
