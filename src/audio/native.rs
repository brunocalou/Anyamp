//! The desktops' engine: a thread decodes the file (symphonia) into a
//! buffer; the output device's callback (cpal) takes from it, resamples to
//! the device's rate when they differ, and applies the preamp, the
//! equalizer, balance and volume, keeping the last samples for the
//! visualizers.
//!
//! It also plays live for the DJ deck ([`open_live`]): what the web views
//! play, as a tap hears it, through the deck's speed, filter, echo and
//! scratches. That sound arrives as it plays, so the deck works as a DJ's
//! slip mode: the track goes on underneath a scratch, and letting go
//! comes back to where it got to.

use std::{
    collections::VecDeque,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
    },
    thread::JoinHandle,
    time::Duration,
};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use symphonia::core::{
    codecs::audio::AudioDecoderOptions,
    errors::Error as SymphoniaError,
    formats::{FormatOptions, SeekMode, SeekTo, Track, TrackType, probe::Hint},
    io::MediaSourceStream,
    meta::MetadataOptions,
    units::Time,
};

use super::{State, dsp};

/// Samples kept for analysis.
const SCOPE: usize = 1024;

struct Shared {
    /// Decoded audio, interleaved stereo, at the file's rate.
    queue: Mutex<VecDeque<f32>>,
    playing: AtomicBool,
    decoded_all: AtomicBool,
    ended: AtomicBool,
    stop: AtomicBool,
    /// Frames of the file the device has played (its position).
    played: AtomicU64,
    rate: AtomicU32,
    channels: AtomicU32,
    duration_ms: AtomicU64,
    kbps: AtomicU32,
    seek: Mutex<Option<u64>>,
    error: Mutex<Option<String>>,
    params: Mutex<dsp::Params>,
    params_version: AtomicU64,
    scope: Mutex<(Vec<f32>, usize)>,
    /// The DJ deck's speed, filter and echo.
    deck: Mutex<dsp::Deck>,
    deck_version: AtomicU64,
    /// Seeks so far: the output forgets what it played before one.
    seeks: AtomicU64,
    /// How far behind the newest frame a scratch has gone (frames, f64 bits).
    back: AtomicU64,
    /// It plays what a tap hears as it plays (the DJ deck), not a file.
    live: bool,
}

struct Engine {
    shared: Arc<Shared>,
    threads: Vec<JoinHandle<()>>,
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        // The threads end on their own; nobody waits for them here.
        self.threads.clear();
    }
}

static ENGINE: Mutex<Option<Engine>> = Mutex::new(None);
/// The DJ deck's live engine, beside the file engine.
static LIVE: Mutex<Option<Engine>> = Mutex::new(None);
static PARAMS: Mutex<Option<dsp::Params>> = Mutex::new(None);
static DECK: Mutex<Option<dsp::Deck>> = Mutex::new(None);
/// Seconds the output keeps of what it played, to scratch back into.
const HISTORY_SECONDS: usize = 10;

fn with<R>(f: impl FnOnce(&Shared) -> R) -> Option<R> {
    ENGINE.lock().ok()?.as_ref().map(|e| f(&e.shared))
}

fn with_live<R>(f: impl FnOnce(&Shared) -> R) -> Option<R> {
    LIVE.lock().ok()?.as_ref().map(|e| f(&e.shared))
}

/// A fresh engine's state.
fn shared(live: bool, params: dsp::Params) -> Arc<Shared> {
    Arc::new(Shared {
        queue: Mutex::new(VecDeque::new()),
        // Live, it starts once a little is buffered.
        playing: AtomicBool::new(!live),
        decoded_all: AtomicBool::new(false),
        ended: AtomicBool::new(false),
        stop: AtomicBool::new(false),
        played: AtomicU64::new(0),
        rate: AtomicU32::new(0),
        channels: AtomicU32::new(0),
        duration_ms: AtomicU64::new(0),
        kbps: AtomicU32::new(0),
        seek: Mutex::new(None),
        error: Mutex::new(None),
        params: Mutex::new(params),
        params_version: AtomicU64::new(1),
        scope: Mutex::new((vec![0.0; SCOPE], 0)),
        deck: Mutex::new(DECK.lock().ok().and_then(|d| *d).unwrap_or_default()),
        deck_version: AtomicU64::new(1),
        seeks: AtomicU64::new(0),
        back: AtomicU64::new(0),
        live,
    })
}

/// Whether this engine plays `src`: a file on this machine.
pub fn plays(src: &str) -> bool {
    !src.contains("://") || src.starts_with("file://")
}

pub fn open(src: &str) {
    stop();
    let path = src.strip_prefix("file://").unwrap_or(src).to_owned();
    let shared = shared(false, PARAMS.lock().ok().and_then(|p| p.clone()).unwrap_or_default());
    let decoder = {
        let shared = shared.clone();
        std::thread::Builder::new()
            .name("anyamp-decode".into())
            .spawn(move || {
                if let Err(e) = decode(&path, &shared) {
                    *shared.error.lock().unwrap() = Some(e);
                    shared.decoded_all.store(true, Ordering::SeqCst);
                }
            })
            .ok()
    };
    let output = {
        let shared = shared.clone();
        std::thread::Builder::new()
            .name("anyamp-output".into())
            .spawn(move || {
                if let Err(e) = output(&shared) {
                    *shared.error.lock().unwrap() = Some(e);
                }
            })
            .ok()
    };
    *ENGINE.lock().unwrap() = Some(Engine { shared, threads: decoder.into_iter().chain(output).collect() });
}

pub fn stop() {
    if let Ok(mut engine) = ENGINE.lock() {
        engine.take();
    }
}

/// Seconds buffered before the live engine starts, and most it lets build
/// up behind what plays before it slips forward to it.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const LIVE_LEAD: f32 = 0.04;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const LIVE_SLIP: f32 = 0.25;
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const LIVE_MAX_SECONDS: usize = 3;

/// Plays live for the DJ deck what `feed` hands it (interleaved stereo, and
/// its rate), as it comes. The web views' own volume is already in it, so
/// it plays at full volume, flat, centered.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn open_live(feed: fn() -> (Vec<f32>, u32)) {
    stop_live();
    let params = dsp::Params { volume: 1.0, balance: 0.0, eq: dsp::Eq { enabled: false, ..Default::default() } };
    let shared = shared(true, params);
    let feeder = {
        let shared = shared.clone();
        std::thread::Builder::new()
            .name("anyamp-live".into())
            .spawn(move || {
                while !shared.stop.load(Ordering::SeqCst) {
                    let (samples, rate) = feed();
                    if rate > 0 && shared.rate.load(Ordering::SeqCst) == 0 {
                        shared.channels.store(2, Ordering::SeqCst);
                        shared.rate.store(rate, Ordering::SeqCst);
                    }
                    if !samples.is_empty() {
                        let mut queue = shared.queue.lock().unwrap();
                        queue.extend(samples);
                        let cap = rate.max(1) as usize * 2 * LIVE_MAX_SECONDS;
                        if queue.len() > cap {
                            let extra = (queue.len() - cap) & !1;
                            queue.drain(..extra);
                        }
                        if !shared.playing.load(Ordering::SeqCst) && queue.len() as f32 >= rate as f32 * 2.0 * LIVE_LEAD {
                            shared.playing.store(true, Ordering::SeqCst);
                        }
                    }
                    std::thread::sleep(Duration::from_millis(3));
                }
            })
            .ok()
    };
    let output = {
        let shared = shared.clone();
        std::thread::Builder::new()
            .name("anyamp-live-output".into())
            .spawn(move || {
                if let Err(e) = output(&shared) {
                    *shared.error.lock().unwrap() = Some(e);
                }
            })
            .ok()
    };
    *LIVE.lock().unwrap() = Some(Engine { shared, threads: feeder.into_iter().chain(output).collect() });
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn stop_live() {
    if let Ok(mut engine) = LIVE.lock() {
        engine.take();
    }
}

/// Whether the live engine is open (playing or failed).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn live_open() -> bool {
    with_live(|_| ()).is_some()
}

/// Whether the live engine plays (it has not failed).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn live_running() -> bool {
    with_live(|s| s.error.lock().unwrap().is_none()).unwrap_or(false)
}

pub fn play() {
    with(|s| s.playing.store(true, Ordering::SeqCst));
}

pub fn pause() {
    with(|s| s.playing.store(false, Ordering::SeqCst));
}

pub fn seek(ms: u64) {
    with(|s| {
        *s.seek.lock().unwrap() = Some(ms);
        s.seeks.fetch_add(1, Ordering::SeqCst);
        s.ended.store(false, Ordering::SeqCst);
    });
}

/// Sets the DJ deck's speed, filter and echo, now and for what opens next.
pub fn set_deck(deck: dsp::Deck) {
    *DECK.lock().unwrap() = Some(deck);
    let apply = |s: &Shared| {
        *s.deck.lock().unwrap() = deck;
        s.deck_version.fetch_add(1, Ordering::SeqCst);
    };
    with(apply);
    with_live(apply);
}

pub fn set_params(params: dsp::Params) {
    *PARAMS.lock().unwrap() = Some(params.clone());
    with(|s| {
        *s.params.lock().unwrap() = params;
        s.params_version.fetch_add(1, Ordering::SeqCst);
    });
}

pub fn state() -> Option<State> {
    with(|s| {
        let rate = s.rate.load(Ordering::SeqCst);
        let duration = s.duration_ms.load(Ordering::SeqCst);
        // A scratch plays from behind the newest frame.
        let back = f64::from_bits(s.back.load(Ordering::SeqCst)) as u64;
        State {
            position_ms: if rate > 0 { s.played.load(Ordering::SeqCst).saturating_sub(back) * 1000 / rate as u64 } else { 0 },
            duration_ms: (duration > 0).then_some(duration),
            playing: s.playing.load(Ordering::SeqCst),
            ended: s.ended.load(Ordering::SeqCst),
            error: s.error.lock().unwrap().clone(),
            sample_rate: rate,
            channels: s.channels.load(Ordering::SeqCst),
            kbps: s.kbps.load(Ordering::SeqCst),
        }
    })
}

/// The last samples played, oldest first (mono): the file engine's, else
/// the live one's.
fn scope_samples() -> Vec<f32> {
    let read = |s: &Shared| -> Vec<f32> {
        let scope = s.scope.lock().unwrap();
        let (buf, at) = &*scope;
        buf[*at..].iter().chain(&buf[..*at]).copied().collect()
    };
    with(read).or_else(|| with_live(read)).unwrap_or_else(|| vec![0.0; SCOPE])
}

pub fn spectrum(bars: usize) -> Vec<f32> {
    dsp::bars(&dsp::magnitudes(&scope_samples()), bars)
}

pub fn waveform(points: usize) -> Vec<f32> {
    let s = scope_samples();
    (0..points).map(|i| s[i * s.len() / points]).collect()
}

/// `track`'s length, where its container says it.
fn duration_ms(track: &Track, rate: u32) -> Option<u64> {
    let length = track.duration.zip(track.time_base).and_then(|(d, tb)| tb.calc_duration(d));
    match (length, track.num_frames) {
        (Some(t), _) => u64::try_from(t.as_millis()).ok(),
        (None, Some(frames)) => Some(frames * 1000 / rate as u64),
        (None, None) => None,
    }
}

/// How many frames of a file at `rate` go before `time` (none before its
/// start: an encoder's delay puts the first ones there).
fn frames_at(time: Time, rate: u32) -> u64 {
    (time.as_nanos().max(0) * rate as i128 / 1_000_000_000) as u64
}

fn decode(path: &str, shared: &Shared) -> Result<(), String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let size = file.metadata().map(|m| m.len()).unwrap_or(0);
    let stream = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.rsplit('.').next() {
        hint.with_extension(ext);
    }
    let mut format = symphonia::default::get_probe()
        .probe(&hint, stream, FormatOptions::default(), MetadataOptions::default())
        .map_err(|e| e.to_string())?;
    let track = format.first_track_known_codec(TrackType::Audio).ok_or("no audio track")?.clone();
    let params = track.codec_params.as_ref().and_then(|p| p.audio()).ok_or("no audio track")?;
    let rate = params.sample_rate.ok_or("unknown sample rate")?;
    let channels = params.channels.as_ref().map(|c| c.count()).unwrap_or(2) as u32;
    if let Some(ms) = duration_ms(&track, rate) {
        shared.duration_ms.store(ms, Ordering::SeqCst);
        if ms > 0 {
            shared.kbps.store((size * 8 / ms) as u32, Ordering::SeqCst);
        }
    }
    shared.channels.store(channels, Ordering::SeqCst);
    shared.rate.store(rate, Ordering::SeqCst);
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(params, &AudioDecoderOptions::default())
        .map_err(|e| e.to_string())?;
    let mut samples: Vec<f32> = Vec::new();
    loop {
        if shared.stop.load(Ordering::SeqCst) {
            return Ok(());
        }
        if let Some(ms) = shared.seek.lock().unwrap().take() {
            let time = Time::from_millis_u64(ms);
            match format.seek(SeekMode::Accurate, SeekTo::Time { time, track_id: Some(track.id) }) {
                Ok(seeked) => {
                    decoder.reset();
                    shared.queue.lock().unwrap().clear();
                    // Where the seek landed, in the track's time base.
                    let landed = track.time_base.and_then(|tb| tb.calc_time(seeked.actual_ts)).unwrap_or(time);
                    let frames = frames_at(landed, rate);
                    shared.played.store(frames, Ordering::SeqCst);
                    shared.decoded_all.store(false, Ordering::SeqCst);
                }
                Err(e) => log::warn!("seek: {e}"),
            }
        }
        // About a second ahead is enough.
        if shared.decoded_all.load(Ordering::SeqCst) || shared.queue.lock().unwrap().len() > rate as usize * 2 {
            std::thread::sleep(Duration::from_millis(10));
            continue;
        }
        let packet = match format.next_packet() {
            Ok(Some(p)) => p,
            Ok(None) => {
                shared.decoded_all.store(true, Ordering::SeqCst);
                continue;
            }
            Err(SymphoniaError::ResetRequired) => {
                decoder.reset();
                continue;
            }
            Err(e) => {
                log::warn!("decode: {e}");
                shared.decoded_all.store(true, Ordering::SeqCst);
                continue;
            }
        };
        if packet.track_id != track.id {
            continue;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(d) => d,
            Err(SymphoniaError::DecodeError(_)) => continue,
            Err(e) => return Err(e.to_string()),
        };
        let n = decoded.num_planes().max(1);
        decoded.copy_to_vec_interleaved(&mut samples);
        let mut queue = shared.queue.lock().unwrap();
        for frame in samples.chunks_exact(n) {
            let (l, r) = match n {
                1 => (frame[0], frame[0]),
                _ => (frame[0], frame[1]),
            };
            queue.push_back(l);
            queue.push_back(r);
        }
    }
}

/// The output device, built for the file's rate when it can be.
fn output(shared: &Arc<Shared>) -> Result<(), String> {
    // Wait for the decoder to know the file's rate.
    let mut waited = 0;
    while shared.rate.load(Ordering::SeqCst) == 0 {
        if shared.stop.load(Ordering::SeqCst) || shared.error.lock().unwrap().is_some() || waited > 5000 {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(5));
        waited += 5;
    }
    let file_rate = shared.rate.load(Ordering::SeqCst);
    let host = cpal::default_host();
    let device = host.default_output_device().ok_or("no audio output device")?;
    let config = device
        .supported_output_configs()
        .map_err(|e| e.to_string())?
        .filter(|c| c.channels() >= 2 && c.sample_format() == cpal::SampleFormat::F32)
        .find(|c| c.min_sample_rate() <= file_rate && file_rate <= c.max_sample_rate())
        .map(|c| c.with_sample_rate(file_rate))
        .or_else(|| device.default_output_config().ok())
        .ok_or("no output configuration")?;
    let out_rate = config.sample_rate();
    let out_channels = config.channels() as usize;
    let format = config.sample_format();
    let config: cpal::StreamConfig = config.into();
    let mut dsp = Dsp::new(out_rate as f32, file_rate as f32, file_rate as usize * HISTORY_SECONDS);
    dsp.live = shared.live;
    let callback_shared = shared.clone();
    let on_error = |e| log::error!("audio output: {e}");
    let stream = match format {
        cpal::SampleFormat::F32 => device.build_output_stream(
            config,
            move |out: &mut [f32], _| dsp.fill(&callback_shared, out, out_channels, |v| v),
            on_error,
            None,
        ),
        cpal::SampleFormat::I16 => device.build_output_stream(
            config,
            move |out: &mut [i16], _| dsp.fill(&callback_shared, out, out_channels, |v| (v * i16::MAX as f32) as i16),
            on_error,
            None,
        ),
        other => return Err(format!("unsupported output format {other:?}")),
    }
    .map_err(|e| e.to_string())?;
    stream.play().map_err(|e| e.to_string())?;
    while !shared.stop.load(Ordering::SeqCst) {
        std::thread::sleep(Duration::from_millis(50));
    }
    drop(stream);
    Ok(())
}

/// What the callback keeps between calls.
struct Dsp {
    out_rate: f32,
    step: f64,
    pos: f64,
    prev: [f32; 2],
    cur: [f32; 2],
    version: u64,
    filters: [dsp::Biquad; 10],
    pre: f32,
    left: f32,
    right: f32,
    /// The deck: what it asks, the speed now (eased toward it), its filter
    /// and echo.
    deck: dsp::Deck,
    deck_version: u64,
    speed: f32,
    deck_filter: Option<dsp::Biquad>,
    echo: Vec<[f32; 2]>,
    echo_at: usize,
    /// What played, newest last (file frames), and how far behind its end
    /// a scratch plays.
    history: VecDeque<[f32; 2]>,
    history_cap: usize,
    back: f64,
    seeks: u64,
    /// The source's rate, and whether it plays live (a tap's sound).
    in_rate: f32,
    live: bool,
}

impl Dsp {
    fn new(out_rate: f32, file_rate: f32, history_cap: usize) -> Self {
        Self {
            out_rate,
            step: file_rate as f64 / out_rate as f64,
            pos: 1.0,
            prev: [0.0; 2],
            cur: [0.0; 2],
            version: 0,
            filters: dsp::filters(&dsp::Eq::default(), out_rate),
            pre: 1.0,
            left: 1.0,
            right: 1.0,
            deck: dsp::Deck::default(),
            deck_version: 0,
            speed: 1.0,
            deck_filter: None,
            // A dotted-eighth-ish echo: 0.36 s.
            echo: vec![[0.0; 2]; (out_rate * 0.36) as usize],
            echo_at: 0,
            history: VecDeque::with_capacity(history_cap),
            history_cap,
            back: 0.0,
            seeks: 0,
            in_rate: file_rate,
            live: false,
        }
    }

    fn retune_deck(&mut self, shared: &Shared) {
        let version = shared.deck_version.load(Ordering::SeqCst);
        if version != self.deck_version {
            self.deck_version = version;
            let deck = *shared.deck.lock().unwrap();
            if deck.filter != self.deck.filter {
                match (dsp::deck_filter(deck.filter, self.out_rate), &mut self.deck_filter) {
                    (Some(new), Some(old)) => old.retune(&new),
                    (new, old) => *old = new,
                }
            }
            self.deck = deck;
        }
        let seeks = shared.seeks.load(Ordering::SeqCst);
        if seeks != self.seeks {
            self.seeks = seeks;
            self.history.clear();
            self.back = 0.0;
        }
    }

    fn retune(&mut self, shared: &Shared) {
        let version = shared.params_version.load(Ordering::SeqCst);
        if version == self.version {
            return;
        }
        self.version = version;
        let p = shared.params.lock().unwrap().clone();
        let fresh = dsp::filters(&p.eq, self.out_rate);
        for (f, n) in self.filters.iter_mut().zip(&fresh) {
            f.retune(n);
        }
        self.pre = if p.eq.enabled { dsp::gain(p.eq.preamp) } else { 1.0 };
        let (l, r) = dsp::balance_gains(p.balance);
        let v = p.volume.clamp(0.0, 1.0).powf(1.6);
        self.left = l * v;
        self.right = r * v;
    }

    /// Live, once the deck plays at speed again on what is newest: too
    /// much built up behind what the web views play (a scratch, a slow-down,
    /// the clocks drifting) is skipped, cross-faded, so it plays where the
    /// track got to.
    fn slip(&mut self, queue: &mut VecDeque<f32>) {
        if !self.live || self.back > 0.0 || (self.speed - 1.0).abs() > 0.15 {
            return;
        }
        let frames = queue.len() / 2;
        if (frames as f32) < self.in_rate * LIVE_SLIP {
            return;
        }
        let keep = (self.in_rate * LIVE_LEAD * 1.5) as usize;
        let skip = frames - keep;
        let fade = keep.min(256);
        for i in 0..fade {
            let t = i as f32 / fade as f32;
            for c in 0..2 {
                let (old, new) = (queue[i * 2 + c], queue[(skip + i) * 2 + c]);
                queue[(skip + i) * 2 + c] = old * (1.0 - t) + new * t;
            }
        }
        queue.drain(..skip * 2);
    }

    fn fill<T: Copy>(&mut self, shared: &Shared, out: &mut [T], channels: usize, convert: impl Fn(f32) -> T) {
        self.retune(shared);
        self.retune_deck(shared);
        let playing = shared.playing.load(Ordering::SeqCst);
        let mut queue = shared.queue.lock().unwrap();
        self.slip(&mut queue);
        let mut scope = shared.scope.lock().unwrap();
        let mut taken = 0_u64;
        for frame in out.chunks_mut(channels) {
            let (mut l, mut r) = (0.0, 0.0);
            if playing {
                // The platter has weight: the speed eases to the deck's in a
                // few milliseconds (no clicks as a hand moves it).
                self.speed += (self.deck.rate - self.speed) * 0.004;
                let step = self.step * self.speed as f64;
                if step > 0.0 && self.back <= 0.0 {
                    while self.pos >= 1.0 {
                        if queue.len() < 2 {
                            break;
                        }
                        self.prev = self.cur;
                        self.cur = [queue.pop_front().unwrap_or(0.0), queue.pop_front().unwrap_or(0.0)];
                        if self.history.len() >= self.history_cap {
                            self.history.pop_front();
                        }
                        self.history.push_back(self.cur);
                        self.pos -= 1.0;
                        taken += 1;
                    }
                    if self.pos < 1.0 {
                        let t = self.pos as f32;
                        l = self.prev[0] + (self.cur[0] - self.prev[0]) * t;
                        r = self.prev[1] + (self.cur[1] - self.prev[1]) * t;
                        self.pos += step;
                    }
                } else if self.history.len() >= 2 {
                    // Behind the newest frame: backwards, or forwards again
                    // until it catches up.
                    let last = (self.history.len() - 2) as f64;
                    self.back = (self.back - step).clamp(0.0, last);
                    let at = self.history.len() as f64 - 1.0 - self.back;
                    let i = at.floor() as usize;
                    let t = (at - i as f64) as f32;
                    let (a, b) = (self.history[i], self.history[(i + 1).min(self.history.len() - 1)]);
                    l = a[0] + (b[0] - a[0]) * t;
                    r = a[1] + (b[1] - a[1]) * t;
                }
                let g = dsp::speed_gain(self.speed);
                l *= self.pre * g;
                r *= self.pre * g;
                for f in self.filters.iter_mut() {
                    l = f.process(0, l);
                    r = f.process(1, r);
                }
                if let Some(f) = self.deck_filter.as_mut() {
                    l = f.process(0, l);
                    r = f.process(1, r);
                }
                // The echo: what went in a moment ago, fed back.
                if !self.echo.is_empty() {
                    let e = self.echo[self.echo_at];
                    let mix = self.deck.echo * 0.7;
                    let feedback = self.deck.echo * 0.55;
                    self.echo[self.echo_at] = [l + e[0] * feedback, r + e[1] * feedback];
                    self.echo_at = (self.echo_at + 1) % self.echo.len();
                    l += e[0] * mix;
                    r += e[1] * mix;
                }
                l = (l * self.left).clamp(-1.0, 1.0);
                r = (r * self.right).clamp(-1.0, 1.0);
            }
            let (buf, at) = &mut *scope;
            buf[*at] = (l + r) * 0.5;
            *at = (*at + 1) % SCOPE;
            for (c, s) in frame.iter_mut().enumerate() {
                *s = convert(match c {
                    0 => l,
                    1 => r,
                    _ => 0.0,
                });
            }
        }
        shared.played.fetch_add(taken, Ordering::SeqCst);
        shared.back.store(self.back.to_bits(), Ordering::SeqCst);
        if playing && queue.len() < 2 && shared.decoded_all.load(Ordering::SeqCst) && shared.seek.lock().unwrap().is_none() {
            shared.ended.store(true, Ordering::SeqCst);
            shared.playing.store(false, Ordering::SeqCst);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Live, what built up behind the newest sound is skipped (cross-faded)
    /// once the deck plays at speed on it; a scratch behind it keeps it.
    #[test]
    fn live_slips_forward_to_what_plays() {
        let mut dsp = Dsp::new(48_000.0, 48_000.0, 48_000);
        dsp.live = true;
        let mut queue: VecDeque<f32> = (0..48_000 * 2).map(|i| (i / 2) as f32).collect();
        dsp.back = 10.0;
        dsp.slip(&mut queue);
        assert_eq!(queue.len(), 48_000 * 2, "not while scratching");
        dsp.back = 0.0;
        dsp.slip(&mut queue);
        let keep = (48_000.0 * LIVE_LEAD * 1.5) as usize;
        assert_eq!(queue.len(), keep * 2);
        assert_eq!(*queue.back().unwrap(), 47_999.0, "the newest stays");
        let mut file = Dsp::new(48_000.0, 48_000.0, 48_000);
        let mut queue: VecDeque<f32> = vec![0.0; 48_000 * 2].into();
        file.slip(&mut queue);
        assert_eq!(queue.len(), 48_000 * 2, "a file never slips");
    }

    /// The preamp turns both channels by its gain, once.
    #[test]
    fn the_preamp_keeps_the_channels_even() {
        for db in [-6.0, 0.0, 6.0] {
            let mut params = dsp::Params { volume: 1.0, ..Default::default() };
            params.eq.preamp = db;
            let shared = shared(false, params);
            shared.queue.lock().unwrap().extend([0.1_f32; 4_000]);
            let mut out = [0.0_f32; 2_000];
            Dsp::new(48_000.0, 48_000.0, 48_000).fill(&shared, &mut out, 2, |s| s);
            let (l, r) = (out[1_998], out[1_999]);
            assert_eq!(l, r, "{db} dB");
            assert!((l - 0.1 * dsp::gain(db)).abs() < 1e-3, "{db} dB: {l}");
        }
    }

    /// Decodes and plays a file on this machine's output device (quietly),
    /// and checks position, length, format and analysis. Plays sound, so it
    /// runs on demand: `ANYAMP_AUDIO_FILE=song.m4a cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn plays_a_file_through_the_equalizer() {
        let Ok(path) = std::env::var("ANYAMP_AUDIO_FILE") else { return };
        let mut params = dsp::Params { volume: 0.05, ..Default::default() };
        params.eq.bands = [12.0; 10];
        set_params(params);
        open(&path);
        std::thread::sleep(Duration::from_millis(1500));
        let s = state().expect("an engine");
        assert_eq!(s.error, None);
        assert!(s.sample_rate > 0 && s.channels > 0, "{s:?}");
        assert!(s.duration_ms.is_some_and(|d| d > 1000), "{s:?}");
        assert!(s.position_ms > 500, "{s:?}");
        assert!(spectrum(19).iter().any(|l| *l > 0.1), "the analysis hears it");
        seek(0);
        std::thread::sleep(Duration::from_millis(300));
        assert!(state().unwrap().position_ms < 1000);
        pause();
        stop();
    }
}
