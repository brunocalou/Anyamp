//! Hearing what the web views play (Spotify, YouTube) on Windows: WASAPI
//! loopback on the default output device, for the visualizers. It hears
//! the device's whole mix (what Anyamp's pages play, with whatever else the
//! computer plays at the time), which needs no permission. cpal opens an
//! output device as an input in loopback mode. The capture runs on a
//! thread of its own, which owns the stream, only while a view wants it.

use std::{
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

use cpal::{
    FromSample, SampleFormat, SizedSample,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};

/// Samples kept for analysis (as the engine's and macOS's tap).
const SCOPE: usize = 1024;

/// The last samples heard (mono) and where the next one goes.
static RING: Mutex<Option<(Vec<f32>, usize)>> = Mutex::new(None);
/// When it last heard something (ms since the epoch).
static HEARD_MS: AtomicU64 = AtomicU64::new(0);
/// What the visualizers want.
static WANT: AtomicBool = AtomicBool::new(false);
/// The capture thread runs.
static RUNNING: AtomicBool = AtomicBool::new(false);
/// When starting last failed (ms), so it is not tried again at once.
static FAILED_MS: AtomicU64 = AtomicU64::new(0);
/// Why it last failed.
static ERROR: Mutex<Option<String>> = Mutex::new(None);

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// Captures for the visualizers (`true`) or no longer for them.
pub fn want(on: bool) {
    WANT.store(on, Ordering::SeqCst);
    if !on || RUNNING.load(Ordering::SeqCst) || now_ms().saturating_sub(FAILED_MS.load(Ordering::Relaxed)) < 15_000 {
        return;
    }
    RUNNING.store(true, Ordering::SeqCst);
    let spawned = std::thread::Builder::new().name("anyamp-loopback".into()).spawn(|| {
        if let Err(e) = run() {
            log::warn!("loopback: {e}");
            FAILED_MS.store(now_ms(), Ordering::Relaxed);
            *ERROR.lock().unwrap() = Some(e);
        }
        RUNNING.store(false, Ordering::SeqCst);
    });
    if spawned.is_err() {
        RUNNING.store(false, Ordering::SeqCst);
    }
}

/// Opens the loopback, then keeps it until no view wants it.
fn run() -> Result<(), String> {
    let device = cpal::default_host().default_output_device().ok_or("no output device")?;
    let supported = device.default_output_config().map_err(|e| e.to_string())?;
    let channels = supported.channels().max(1) as usize;
    let config = supported.config();
    let stream = match supported.sample_format() {
        SampleFormat::F32 => build::<f32>(&device, config.clone(), channels),
        SampleFormat::I16 => build::<i16>(&device, config.clone(), channels),
        SampleFormat::I32 => build::<i32>(&device, config.clone(), channels),
        SampleFormat::U16 => build::<u16>(&device, config.clone(), channels),
        other => return Err(format!("unsupported sample format {other:?}")),
    }?;
    stream.play().map_err(|e| e.to_string())?;
    FAILED_MS.store(0, Ordering::Relaxed);
    *ERROR.lock().unwrap() = None;
    log::info!("loopback: hearing the output device ({} Hz, {channels} ch)", config.sample_rate);
    while WANT.load(Ordering::SeqCst) {
        std::thread::sleep(Duration::from_millis(100));
    }
    drop(stream);
    Ok(())
}

fn build<T>(device: &cpal::Device, config: cpal::StreamConfig, channels: usize) -> Result<cpal::Stream, String>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    device
        .build_input_stream(
            config,
            move |data: &[T], _| push(data, channels),
            |e| log::warn!("loopback: {e}"),
            None,
        )
        .map_err(|e| e.to_string())
}

/// Keeps `data` (interleaved, `channels` a frame) as mono.
fn push<T>(data: &[T], channels: usize)
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let Ok(mut guard) = RING.try_lock() else { return };
    let (buf, at) = guard.get_or_insert_with(|| (vec![0.0; SCOPE], 0));
    let mut loud = false;
    for frame in data.chunks(channels) {
        let s = frame.iter().map(|&x| x.to_sample::<f32>()).sum::<f32>() / channels as f32;
        loud |= s.abs() > 1e-4;
        buf[*at] = s;
        *at = (*at + 1) % SCOPE;
    }
    if loud {
        HEARD_MS.store(now_ms(), Ordering::Relaxed);
    }
}

/// Whether it captures, and why it does not when it failed.
pub fn running() -> Result<bool, String> {
    if RUNNING.load(Ordering::SeqCst) {
        return Ok(true);
    }
    match ERROR.lock().ok().and_then(|e| e.clone()) {
        Some(e) => Err(e),
        None => Ok(false),
    }
}

/// Whether it heard sound in the last moment.
pub fn hearing() -> bool {
    RUNNING.load(Ordering::SeqCst) && now_ms().saturating_sub(HEARD_MS.load(Ordering::Relaxed)) < 400
}

/// The last samples heard, oldest first (mono).
pub fn samples() -> Vec<f32> {
    RING.lock()
        .ok()
        .and_then(|r| r.as_ref().map(|(buf, at)| buf[*at..].iter().chain(&buf[..*at]).copied().collect()))
        .unwrap_or_else(|| vec![0.0; SCOPE])
}
