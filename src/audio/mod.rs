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

/// `bars` levels 0..1 of what plays now, low to high.
pub fn spectrum(bars: usize) -> Vec<f32> {
    engine::spectrum(bars)
}

/// `points` samples -1..1 of what plays now.
pub fn waveform(points: usize) -> Vec<f32> {
    engine::waveform(points)
}
