//! What the visual views (Video, DJ) draw from: the sound playing now,
//! analysed about 30 times a second. Local files come from Anyamp's own
//! engine; what the web views play (Spotify, YouTube) from the system's
//! tap on their audio ([`crate::audio::listen`]). Where neither hears it,
//! a stand-in moves with a guessed beat, and says so.

use std::{collections::VecDeque, f32::consts::TAU, time::Duration};

use nsh_core::{geometry::ScaledPixels, prelude::*};

use crate::{
    audio::{self, Listening},
    player::{self, Status},
};

/// Bands of the spectrum.
pub const BANDS: usize = 64;
/// Samples of the waveform.
pub const POINTS: usize = 512;
/// Rows the waterfall keeps.
pub const HISTORY: usize = 72;
/// Waves the scope's trail keeps.
const TRAILS: usize = 6;

/// Where the sound comes from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Source {
    /// Nothing plays.
    #[default]
    Silent,
    /// Anyamp's engine plays it.
    Engine,
    /// The system hears the web views.
    System,
    /// Waiting to hear the web views.
    Waiting,
    /// A stand-in: the web views cannot be heard.
    StandIn,
}

/// A spark a beat throws out.
#[derive(Clone, Copy, Debug)]
pub struct Spark {
    pub angle: f32,
    pub distance: f32,
    pub speed: f32,
    pub life: f32,
    pub hue: f32,
}

/// One analysed moment.
#[derive(Clone, Default)]
pub struct Frame {
    /// Levels 0..1, low to high, rising at once and falling softly.
    pub levels: Vec<f32>,
    /// The highest each band reached lately, falling slowly.
    pub peaks: Vec<f32>,
    /// Samples -1..1.
    pub wave: Vec<f32>,
    /// The last waves, oldest first.
    pub trails: VecDeque<Vec<f32>>,
    /// The last spectra, oldest first.
    pub history: VecDeque<Vec<f32>>,
    /// Seconds since the view opened.
    pub time: f32,
    /// Moments so far: the newest row of `history` is this one's, each row
    /// before it one earlier.
    pub ticks: u64,
    /// Energy 0..1 of the lows, middles and highs.
    pub bass: f32,
    pub mid: f32,
    pub high: f32,
    /// 1 on a beat, fading to 0.
    pub beat: f32,
    /// Beats so far.
    pub beats: u64,
    /// How far the music has carried the GPU effects: it grows with time,
    /// faster when loud and on the beat.
    pub travel: f32,
    pub sparks: Vec<Spark>,
    pub source: Source,
    /// The beat's running average (for finding the next one).
    bass_avg: f32,
    last_beat: f32,
}

fn energy(levels: &[f32], from: f32, to: f32) -> f32 {
    let n = levels.len();
    let (a, b) = ((from * n as f32) as usize, ((to * n as f32) as usize).max(1).min(n));
    if a >= b {
        return 0.0;
    }
    levels[a..b].iter().sum::<f32>() / (b - a) as f32
}

/// The stand-in: bars and a wave that move with a guessed beat.
fn stand_in(time: f32) -> (Vec<f32>, Vec<f32>) {
    let beat = (time * 2.1 * TAU).sin().max(0.0).powf(3.0);
    let levels = (0..BANDS)
        .map(|i| {
            let x = i as f32 / BANDS as f32;
            ((0.45 + 0.22 * (time * (1.3 + x * 3.0) + x * 9.0).sin()) * (1.0 - x * 0.6) + beat * (1.0 - x) * 0.4).clamp(0.0, 1.0)
        })
        .collect();
    let wave = (0..POINTS).map(|i| (time * 6.0 + i as f32 * 0.05).sin() * (0.3 + beat * 0.3)).collect();
    (levels, wave)
}

impl Frame {
    /// The next moment after `self`, from what plays now.
    fn next(&self, time: f32) -> Frame {
        let playing = untracked(player::status) == Status::Playing;
        let engine = untracked(player::media).processed;
        let (source, raw, wave) = if !playing {
            (Source::Silent, vec![0.0; BANDS], vec![0.0; POINTS])
        } else if engine {
            (Source::Engine, audio::spectrum(BANDS), audio::waveform(POINTS))
        } else if let Some((levels, wave)) = audio::heard(BANDS, POINTS) {
            (Source::System, levels, wave)
        } else {
            let (levels, wave) = stand_in(time);
            let source = if matches!(audio::listening(), Listening::Unavailable(_)) { Source::StandIn } else { Source::Waiting };
            (source, levels, wave)
        };
        let dt = (time - self.time).clamp(0.0, 0.2);
        // Rise at once, fall softly; peaks hold, then fall.
        let levels: Vec<f32> = raw.iter().enumerate().map(|(i, l)| l.max(self.levels.get(i).copied().unwrap_or(0.0) * 0.84)).collect();
        let peaks: Vec<f32> = levels.iter().enumerate().map(|(i, l)| l.max(self.peaks.get(i).copied().unwrap_or(0.0) - dt * 0.35)).collect();
        let bass = energy(&levels, 0.0, 0.12);
        let mut beat = self.beat * 0.86;
        let mut beats = self.beats;
        let mut last_beat = self.last_beat;
        if bass > self.bass_avg * 1.3 && bass > 0.22 && time - self.last_beat > 0.2 {
            beat = 1.0;
            beats += 1;
            last_beat = time;
        }
        let bass_avg = self.bass_avg * 0.94 + bass * 0.06;
        let travel = if source == Source::Silent { self.travel } else { self.travel + dt * (0.3 + bass * 1.4 + beat * 0.6) };
        let mut sparks: Vec<Spark> = self
            .sparks
            .iter()
            .map(|s| Spark { distance: s.distance + s.speed * dt, life: s.life - dt * 0.9, ..*s })
            .filter(|s| s.life > 0.0)
            .collect();
        if beat == 1.0 {
            let n = 18 + (bass * 20.0) as usize;
            for k in 0..n {
                let seed = (beats as f32 * 12.9898 + k as f32 * 78.233).sin() * 43758.547;
                let r = seed.fract().abs();
                sparks.push(Spark { angle: k as f32 / n as f32 * TAU + r, distance: 0.0, speed: 0.25 + r * 0.45, life: 1.0, hue: r });
            }
        }
        sparks.truncate(240);
        let mut trails = self.trails.clone();
        trails.push_back(wave.clone());
        while trails.len() > TRAILS {
            trails.pop_front();
        }
        let mut history = self.history.clone();
        history.push_back(levels.clone());
        while history.len() > HISTORY {
            history.pop_front();
        }
        Frame {
            bass,
            mid: energy(&levels, 0.12, 0.5),
            high: energy(&levels, 0.5, 1.0),
            levels,
            peaks,
            wave,
            trails,
            history,
            time,
            ticks: self.ticks + 1,
            beat,
            beats,
            travel,
            sparks,
            source,
            bass_avg,
            last_beat,
        }
    }
}

/// The analysed sound, updated while the calling view lives (and the
/// system's tap running while it needs it).
pub fn frames() -> Signal<Frame> {
    let frame = signal_with(Frame::default(), SignalEquals::Never);
    let started = nsh_core::time::unix_ms();
    set_interval(Duration::from_millis(33), move || {
        let time = ((nsh_core::time::unix_ms() - started) / 1000.0) as f32;
        // The web views are listened to only while they play here.
        let remote = untracked(player::status) == Status::Playing && !untracked(player::media).processed;
        audio::listen(remote);
        let next = frame.with_untracked(|f| f.next(time));
        frame.set(next);
    });
    cleanup(|| audio::listen(false));
    frame
}

/// The current track's cover to draw: a URL, or a file as one.
pub fn cover_uri() -> Option<String> {
    let art = player::current()?.artwork?;
    Some(if art.contains("://") { art } else { format!("file://{art}") })
}

thread_local! {
    /// The current cover's size in pixels, once it loaded (by its URI).
    static COVER_SIZE: std::cell::Cell<Option<Signal<Option<(String, f32, f32)>>>> = const { std::cell::Cell::new(None) };
}

fn cover_size() -> Signal<Option<(String, f32, f32)>> {
    COVER_SIZE.with(|c| match c.get() {
        Some(s) => s,
        None => {
            let s = crate::ui::root::run(|| signal(None));
            c.set(Some(s));
            s
        }
    })
}

/// A hidden copy of the current cover, loaded to learn its size (a canvas
/// draws an image into a box as told; [`cover_crop`] keeps its shape).
pub fn cover_probe() -> impl IntoElement {
    dynamic(move || match cover_uri() {
        Some(uri) => untracked(move || {
            let sized = cover_size();
            let key = uri.clone();
            image(uri)
                .absolute()
                .size(px(1.0))
                .opacity(0.0)
                .pointer_events(PointerEvents::None)
                .on_load(move |s: &Size<DevicePixels>| sized.set(Some((key.clone(), s.width.0 as f32, s.height.0 as f32))))
                .into_element()
        }),
        None => view().into_element(),
    })
}

/// The part of the cover at `uri` (in its pixels) that fills a `w` by `h`
/// box without stretching: its middle, cut to the box's shape (CSS's
/// `object-fit: cover`). A video's 4:3 thumbnail loses its black bands
/// first. `None` until its size is known.
pub fn cover_crop(uri: &str, w: f32, h: f32) -> Option<Bounds<ScaledPixels>> {
    let (known, iw, ih) = cover_size().with(|s| s.clone())?;
    if known != uri || iw <= 0.0 || ih <= 0.0 || w <= 0.0 || h <= 0.0 {
        return None;
    }
    // YouTube's `hqdefault` frames a 16:9 picture in 4:3, black above and below.
    let (mut x, mut y, mut cw, mut ch) = (0.0, 0.0, iw, ih);
    if uri.contains("ytimg.com") && (iw / ih - 4.0 / 3.0).abs() < 0.02 {
        ch = iw * 9.0 / 16.0;
        y = (ih - ch) / 2.0;
    }
    let want = w / h;
    if cw / ch > want {
        let nw = ch * want;
        x += (cw - nw) / 2.0;
        cw = nw;
    } else {
        let nh = cw / want;
        y += (ch - nh) / 2.0;
        ch = nh;
    }
    Some(bounds(point(ScaledPixels(x), ScaledPixels(y)), size(ScaledPixels(cw), ScaledPixels(ch))))
}

/// A color of the theme's brand gradient for the visuals: `t` runs along
/// it (from, via, to) and back, past 1 and below 0, so a `t` that grows
/// with time sweeps it to and fro. The gradient gives the hue and how
/// colorful it is (`saturation` scales that: a gray theme draws in grays);
/// the visual keeps its own `lightness` and `alpha`.
pub fn tint(t: f32, saturation: f32, lightness: f32, alpha: f32) -> Hsla {
    let stops = [
        color(crate::ui::tokens::brand_from()),
        color(crate::ui::tokens::brand_via()),
        color(crate::ui::tokens::brand_to()),
    ];
    let u = t.rem_euclid(2.0);
    let u = if u > 1.0 { 2.0 - u } else { u };
    let along = if u < 0.5 { stops[1].mix(stops[0], u * 2.0) } else { stops[2].mix(stops[1], (u - 0.5) * 2.0) };
    hsla(along.h, (saturation * (along.s / 0.85).min(1.0)).clamp(0.0, 1.0), lightness, alpha)
}
