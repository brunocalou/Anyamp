//! The web's engine: the page's `<audio>` element through a Web Audio
//! graph (preamp, 10 bands, balance, volume, analyser), in the helper
//! script of [`crate::web`].

use js_sys::{Array, Uint8Array};
use wasm_bindgen::JsValue;

use super::{State, dsp};
use crate::web;

/// Any URL the browser loads.
pub fn plays(_src: &str) -> bool {
    true
}

pub fn open(src: &str) {
    let _ = web::call_sync("audioOpen", &[JsValue::from_str(src)]);
}

pub fn stop() {
    let _ = web::call_sync("audioStop", &[]);
}

pub fn play() {
    let _ = web::call_sync("audioPlay", &[]);
}

pub fn pause() {
    let _ = web::call_sync("audioPause", &[]);
}

pub fn seek(ms: u64) {
    let _ = web::call_sync("audioSeek", &[JsValue::from_f64(ms as f64)]);
}

pub fn set_params(p: dsp::Params) {
    let gains: Array = p.eq.bands.iter().map(|g| JsValue::from_f64(*g as f64)).collect();
    let _ = web::call_sync(
        "audioParams",
        &[
            JsValue::from_f64(p.volume as f64),
            JsValue::from_f64(p.balance as f64),
            JsValue::from_bool(p.eq.enabled),
            JsValue::from_f64(p.eq.preamp as f64),
            gains.into(),
        ],
    );
}

pub fn set_deck(deck: dsp::Deck) {
    let _ = web::call_sync(
        "audioDeck",
        &[JsValue::from_f64(deck.rate as f64), JsValue::from_f64(deck.filter as f64), JsValue::from_f64(deck.echo as f64)],
    );
}

pub fn state() -> Option<State> {
    let value = web::call_sync("audioState", &[]).ok()?;
    let a = Array::from(&value);
    let n = |i: u32| a.get(i).as_f64().unwrap_or(0.0);
    let error = a.get(4).as_string().filter(|e| !e.is_empty());
    Some(State {
        position_ms: n(0).max(0.0) as u64,
        duration_ms: (n(1) > 0.0).then(|| n(1) as u64),
        playing: n(2) > 0.0,
        ended: n(3) > 0.0,
        error,
        sample_rate: 44100,
        channels: 2,
        kbps: 0,
    })
}

fn bytes(name: &str) -> Vec<f32> {
    web::call_sync(name, &[]).map(|v| Uint8Array::new(&v).to_vec().into_iter().map(|b| b as f32 / 255.0).collect()).unwrap_or_default()
}

pub fn spectrum(bars: usize) -> Vec<f32> {
    dsp::bars(&bytes("audioSpectrum"), bars)
}

pub fn waveform(points: usize) -> Vec<f32> {
    let s = bytes("audioWaveform");
    if s.is_empty() {
        return vec![0.0; points];
    }
    (0..points).map(|i| s[i * s.len() / points] * 2.0 - 1.0).collect()
}
