//! The desktops' engine: a thread decodes the file (symphonia) into a
//! buffer; the output device's callback (cpal) takes from it, resamples to
//! the device's rate when they differ, and applies the preamp, the
//! equalizer, balance and volume, keeping the last samples for the
//! visualizers.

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
    audio::SampleBuffer,
    codecs::{CODEC_TYPE_NULL, DecoderOptions},
    errors::Error as SymphoniaError,
    formats::{FormatOptions, SeekMode, SeekTo},
    io::MediaSourceStream,
    meta::MetadataOptions,
    probe::Hint,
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
static PARAMS: Mutex<Option<dsp::Params>> = Mutex::new(None);
static DECK: Mutex<Option<dsp::Deck>> = Mutex::new(None);
/// Seconds the output keeps of what it played, to scratch back into.
const HISTORY_SECONDS: usize = 10;

fn with<R>(f: impl FnOnce(&Shared) -> R) -> Option<R> {
    ENGINE.lock().ok()?.as_ref().map(|e| f(&e.shared))
}

/// Whether this engine plays `src`: a file on this machine.
pub fn plays(src: &str) -> bool {
    !src.contains("://") || src.starts_with("file://")
}

pub fn open(src: &str) {
    stop();
    let path = src.strip_prefix("file://").unwrap_or(src).to_owned();
    let shared = Arc::new(Shared {
        queue: Mutex::new(VecDeque::new()),
        playing: AtomicBool::new(true),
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
        params: Mutex::new(PARAMS.lock().ok().and_then(|p| p.clone()).unwrap_or_default()),
        params_version: AtomicU64::new(1),
        scope: Mutex::new((vec![0.0; SCOPE], 0)),
        deck: Mutex::new(DECK.lock().ok().and_then(|d| *d).unwrap_or_default()),
        deck_version: AtomicU64::new(1),
        seeks: AtomicU64::new(0),
        back: AtomicU64::new(0),
    });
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
    with(|s| {
        *s.deck.lock().unwrap() = deck;
        s.deck_version.fetch_add(1, Ordering::SeqCst);
    });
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

/// The last samples played, oldest first (mono).
fn scope_samples() -> Vec<f32> {
    with(|s| {
        let scope = s.scope.lock().unwrap();
        let (buf, at) = &*scope;
        buf[*at..].iter().chain(&buf[..*at]).copied().collect()
    })
    .unwrap_or_else(|| vec![0.0; SCOPE])
}

pub fn spectrum(bars: usize) -> Vec<f32> {
    dsp::bars(&dsp::magnitudes(&scope_samples()), bars)
}

pub fn waveform(points: usize) -> Vec<f32> {
    let s = scope_samples();
    (0..points).map(|i| s[i * s.len() / points]).collect()
}

fn decode(path: &str, shared: &Shared) -> Result<(), String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let size = file.metadata().map(|m| m.len()).unwrap_or(0);
    let stream = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.rsplit('.').next() {
        hint.with_extension(ext);
    }
    let probed = symphonia::default::get_probe()
        .format(&hint, stream, &FormatOptions { enable_gapless: true, ..Default::default() }, &MetadataOptions::default())
        .map_err(|e| e.to_string())?;
    let mut format = probed.format;
    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        .ok_or("no audio track")?
        .clone();
    let params = &track.codec_params;
    let rate = params.sample_rate.ok_or("unknown sample rate")?;
    let channels = params.channels.map(|c| c.count()).unwrap_or(2) as u32;
    if let (Some(frames), Some(tb)) = (params.n_frames, params.time_base) {
        let t = tb.calc_time(frames);
        let ms = t.seconds * 1000 + (t.frac * 1000.0) as u64;
        shared.duration_ms.store(ms, Ordering::SeqCst);
        if ms > 0 {
            shared.kbps.store((size * 8 / ms) as u32, Ordering::SeqCst);
        }
    }
    shared.channels.store(channels, Ordering::SeqCst);
    shared.rate.store(rate, Ordering::SeqCst);
    let mut decoder = symphonia::default::get_codecs()
        .make(params, &DecoderOptions::default())
        .map_err(|e| e.to_string())?;
    let mut buffer: Option<SampleBuffer<f32>> = None;
    loop {
        if shared.stop.load(Ordering::SeqCst) {
            return Ok(());
        }
        if let Some(ms) = shared.seek.lock().unwrap().take() {
            let time = Time { seconds: ms / 1000, frac: (ms % 1000) as f64 / 1000.0 };
            match format.seek(SeekMode::Accurate, SeekTo::Time { time, track_id: Some(track.id) }) {
                Ok(seeked) => {
                    decoder.reset();
                    shared.queue.lock().unwrap().clear();
                    let frames = params.time_base.map_or(ms * rate as u64 / 1000, |_| seeked.actual_ts);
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
            Ok(p) => p,
            Err(SymphoniaError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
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
        if packet.track_id() != track.id {
            continue;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(d) => d,
            Err(SymphoniaError::DecodeError(_)) => continue,
            Err(e) => return Err(e.to_string()),
        };
        let spec = *decoded.spec();
        let buf = buffer.get_or_insert_with(|| SampleBuffer::new(decoded.capacity() as u64, spec));
        if buf.capacity() < decoded.capacity() {
            *buf = SampleBuffer::new(decoded.capacity() as u64, spec);
        }
        buf.copy_interleaved_ref(decoded);
        let n = spec.channels.count().max(1);
        let mut queue = shared.queue.lock().unwrap();
        for frame in buf.samples().chunks(n) {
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
        .find(|c| c.min_sample_rate().0 <= file_rate && file_rate <= c.max_sample_rate().0)
        .map(|c| c.with_sample_rate(cpal::SampleRate(file_rate)))
        .or_else(|| device.default_output_config().ok())
        .ok_or("no output configuration")?;
    let out_rate = config.sample_rate().0;
    let out_channels = config.channels() as usize;
    let format = config.sample_format();
    let config: cpal::StreamConfig = config.into();
    let mut dsp = Dsp::new(out_rate as f32, file_rate as f32, file_rate as usize * HISTORY_SECONDS);
    let callback_shared = shared.clone();
    let on_error = |e| log::error!("audio output: {e}");
    let stream = match format {
        cpal::SampleFormat::F32 => device.build_output_stream(
            &config,
            move |out: &mut [f32], _| dsp.fill(&callback_shared, out, out_channels, |v| v),
            on_error,
            None,
        ),
        cpal::SampleFormat::I16 => device.build_output_stream(
            &config,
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

    fn fill<T: Copy>(&mut self, shared: &Shared, out: &mut [T], channels: usize, convert: impl Fn(f32) -> T) {
        self.retune(shared);
        self.retune_deck(shared);
        let playing = shared.playing.load(Ordering::SeqCst);
        let mut queue = shared.queue.lock().unwrap();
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
                r *= self.pre;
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
