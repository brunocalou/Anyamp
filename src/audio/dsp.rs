//! Sound processing shared by the engines: Winamp's 10-band equalizer as
//! peaking filters, its presets, and the analysis the visualizers draw.

// The web hands the filtering and analysis to Web Audio.
#![cfg_attr(target_arch = "wasm32", allow(dead_code))]

use serde::{Deserialize, Serialize};

/// The equalizer's bands, as Winamp has them (Hz).
pub const BANDS: [f32; 10] = [60.0, 170.0, 310.0, 600.0, 1000.0, 3000.0, 6000.0, 12000.0, 14000.0, 16000.0];

/// How far a band or the preamp goes, each way (dB).
#[cfg_attr(not(test), allow(dead_code))]
pub const RANGE_DB: f32 = 12.0;

/// The equalizer's settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Eq {
    pub enabled: bool,
    /// Remembers settings per track and loads them when it plays.
    pub auto: bool,
    pub preamp: f32,
    pub bands: [f32; 10],
}

impl Default for Eq {
    fn default() -> Self {
        Self { enabled: true, auto: false, preamp: 0.0, bands: [0.0; 10] }
    }
}

/// What the engine applies after decoding.
#[derive(Clone, Debug, PartialEq)]
pub struct Params {
    pub volume: f32,
    /// -1 (left) to 1 (right).
    pub balance: f32,
    pub eq: Eq,
}

impl Default for Params {
    fn default() -> Self {
        Self { volume: 0.8, balance: 0.0, eq: Eq::default() }
    }
}

/// Winamp's built-in presets (dB), as players that adopted them keep them.
pub const PRESETS: &[(&str, [f32; 10])] = &[
    ("Classical", [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, -7.2, -7.2, -7.2, -9.6]),
    ("Club", [0.0, 0.0, 8.0, 5.6, 5.6, 5.6, 3.2, 0.0, 0.0, 0.0]),
    ("Dance", [9.6, 7.2, 2.4, 0.0, 0.0, -5.6, -7.2, -7.2, 0.0, 0.0]),
    ("Flat", [0.0; 10]),
    ("Full Bass", [-8.0, 9.6, 9.6, 5.6, 1.6, -4.0, -8.0, -10.4, -11.2, -11.2]),
    ("Full Bass & Treble", [7.2, 5.6, 0.0, -7.2, -4.8, 1.6, 8.0, 11.2, 12.0, 12.0]),
    ("Full Treble", [-9.6, -9.6, -9.6, -4.0, 2.4, 11.2, 12.0, 12.0, 12.0, 12.0]),
    ("Laptop Speakers / Headphones", [4.8, 11.2, 5.6, -3.2, -2.4, 1.6, 4.8, 9.6, 12.0, 12.0]),
    ("Large Hall", [10.4, 10.4, 5.6, 5.6, 0.0, -4.8, -4.8, -4.8, 0.0, 0.0]),
    ("Live", [-4.8, 0.0, 4.0, 5.6, 5.6, 5.6, 4.0, 2.4, 2.4, 2.4]),
    ("Party", [7.2, 7.2, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 7.2, 7.2]),
    ("Pop", [-1.6, 4.8, 7.2, 8.0, 5.6, 0.0, -2.4, -2.4, -1.6, -1.6]),
    ("Reggae", [0.0, 0.0, 0.0, -5.6, 0.0, 6.4, 6.4, 0.0, 0.0, 0.0]),
    ("Rock", [8.0, 4.8, -5.6, -8.0, -3.2, 4.0, 8.8, 11.2, 11.2, 11.2]),
    ("Ska", [-2.4, -4.8, -4.0, 0.0, 4.0, 5.6, 8.8, 9.6, 11.2, 9.6]),
    ("Soft", [4.8, 1.6, 0.0, -2.4, 0.0, 4.0, 8.0, 9.6, 11.2, 12.0]),
    ("Soft Rock", [4.0, 4.0, 2.4, 0.0, -4.0, -5.6, -3.2, 0.0, 2.4, 8.8]),
    ("Techno", [8.0, 5.6, 0.0, -5.6, -4.8, 0.0, 8.0, 9.6, 9.6, 8.8]),
];

/// A second-order filter (RBJ's cookbook), direct form I, per channel.
#[derive(Clone, Copy, Debug, Default)]
pub struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    x: [[f32; 2]; 2],
    y: [[f32; 2]; 2],
}

/// Which shape a band has: the ends shelve, the middle peaks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    LowShelf,
    Peak,
    HighShelf,
    /// The DJ filter's two sides (gain unused).
    LowPass,
    HighPass,
}

impl Biquad {
    /// A filter at `freq` Hz with `gain_db`, for `rate` Hz audio.
    pub fn new(shape: Shape, freq: f32, gain_db: f32, rate: f32) -> Self {
        let freq = freq.min(rate * 0.45);
        let a = 10f32.powf(gain_db / 40.0);
        let w0 = 2.0 * std::f32::consts::PI * freq / rate;
        let (sin, cos) = w0.sin_cos();
        let q = 1.4_f32;
        let alpha = sin / (2.0 * q);
        let (b0, b1, b2, a0, a1, a2) = match shape {
            Shape::Peak => (1.0 + alpha * a, -2.0 * cos, 1.0 - alpha * a, 1.0 + alpha / a, -2.0 * cos, 1.0 - alpha / a),
            Shape::LowShelf => {
                let s = 2.0 * a.sqrt() * alpha;
                (
                    a * ((a + 1.0) - (a - 1.0) * cos + s),
                    2.0 * a * ((a - 1.0) - (a + 1.0) * cos),
                    a * ((a + 1.0) - (a - 1.0) * cos - s),
                    (a + 1.0) + (a - 1.0) * cos + s,
                    -2.0 * ((a - 1.0) + (a + 1.0) * cos),
                    (a + 1.0) + (a - 1.0) * cos - s,
                )
            }
            Shape::LowPass => ((1.0 - cos) / 2.0, 1.0 - cos, (1.0 - cos) / 2.0, 1.0 + alpha, -2.0 * cos, 1.0 - alpha),
            Shape::HighPass => ((1.0 + cos) / 2.0, -(1.0 + cos), (1.0 + cos) / 2.0, 1.0 + alpha, -2.0 * cos, 1.0 - alpha),
            Shape::HighShelf => {
                let s = 2.0 * a.sqrt() * alpha;
                (
                    a * ((a + 1.0) + (a - 1.0) * cos + s),
                    -2.0 * a * ((a - 1.0) + (a + 1.0) * cos),
                    a * ((a + 1.0) + (a - 1.0) * cos - s),
                    (a + 1.0) - (a - 1.0) * cos + s,
                    2.0 * ((a - 1.0) - (a + 1.0) * cos),
                    (a + 1.0) - (a - 1.0) * cos - s,
                )
            }
        };
        Self { b0: b0 / a0, b1: b1 / a0, b2: b2 / a0, a1: a1 / a0, a2: a2 / a0, ..Self::default() }
    }

    /// Keeps the history, takes `other`'s coefficients (no click on change).
    pub fn retune(&mut self, other: &Biquad) {
        self.b0 = other.b0;
        self.b1 = other.b1;
        self.b2 = other.b2;
        self.a1 = other.a1;
        self.a2 = other.a2;
    }

    #[inline]
    pub fn process(&mut self, channel: usize, x: f32) -> f32 {
        let [x1, x2] = self.x[channel];
        let [y1, y2] = self.y[channel];
        let y = self.b0 * x + self.b1 * x1 + self.b2 * x2 - self.a1 * y1 - self.a2 * y2;
        self.x[channel] = [x, x1];
        self.y[channel] = [y, y1];
        y
    }
}

/// The band filters for `eq` at `rate`.
pub fn filters(eq: &Eq, rate: f32) -> [Biquad; 10] {
    std::array::from_fn(|i| {
        let shape = match i {
            0 => Shape::LowShelf,
            9 => Shape::HighShelf,
            _ => Shape::Peak,
        };
        Biquad::new(shape, BANDS[i], if eq.enabled { eq.bands[i] } else { 0.0 }, rate)
    })
}

/// A linear gain of `db` decibels.
pub fn gain(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

/// Left and right gains of `balance`.
pub fn balance_gains(balance: f32) -> (f32, f32) {
    let b = balance.clamp(-1.0, 1.0);
    ((1.0 - b).min(1.0), (1.0 + b).min(1.0))
}

/// An in-place radix-2 FFT of `re` and `im` (their length a power of two).
pub fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let angle = -2.0 * std::f32::consts::PI / len as f32;
        let (ws, wc) = angle.sin_cos();
        for start in (0..n).step_by(len) {
            let (mut cr, mut ci) = (1.0_f32, 0.0_f32);
            for k in 0..len / 2 {
                let (a, b) = (start + k, start + k + len / 2);
                let tr = re[b] * cr - im[b] * ci;
                let ti = re[b] * ci + im[b] * cr;
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
                let next = cr * wc - ci * ws;
                ci = cr * ws + ci * wc;
                cr = next;
            }
        }
        len <<= 1;
    }
}

/// Levels 0..1 of the frequencies of `samples` (mono, a power of two long),
/// one per bin up to half of them, on a decibel scale.
pub fn magnitudes(samples: &[f32]) -> Vec<f32> {
    let n = samples.len();
    let mut re: Vec<f32> = samples
        .iter()
        .enumerate()
        .map(|(i, s)| s * (0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / (n - 1) as f32).cos()))
        .collect();
    let mut im = vec![0.0; n];
    fft(&mut re, &mut im);
    (0..n / 2)
        .map(|i| {
            let m = (re[i] * re[i] + im[i] * im[i]).sqrt() / (n as f32 / 4.0);
            let db = 20.0 * m.max(1e-6).log10();
            ((db + 70.0) / 70.0).clamp(0.0, 1.0)
        })
        .collect()
}

/// The DJ deck's hold on what plays.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Deck {
    /// Speed: 1 as recorded; below 0 it plays backwards (a scratch).
    pub rate: f32,
    /// -1 (low-pass, all the way down) .. 0 (open) .. 1 (high-pass).
    pub filter: f32,
    /// 0..1: how much echo.
    pub echo: f32,
}

impl Default for Deck {
    fn default() -> Self {
        Self { rate: 1.0, filter: 0.0, echo: 0.0 }
    }
}

/// The filter the deck's knob asks for, at `rate` Hz; `None` when open.
pub fn deck_filter(knob: f32, rate: f32) -> Option<Biquad> {
    if knob.abs() < 0.03 {
        return None;
    }
    // Swept on an octave scale: the ear hears octaves evenly.
    Some(if knob < 0.0 {
        Biquad::new(Shape::LowPass, 18_000.0 * 2f32.powf(knob * 9.0), 0.0, rate)
    } else {
        Biquad::new(Shape::HighPass, 25.0 * 2f32.powf(knob * 9.0), 0.0, rate)
    })
}

/// How loud a record is at `speed` (silent when held still).
pub fn speed_gain(speed: f32) -> f32 {
    (speed.abs() * 3.0).min(1.0)
}

/// `bins` (levels 0..1, linear in frequency up to half the rate) grouped
/// into `bars` bars spaced as the ear hears.
pub fn bars(bins: &[f32], bars: usize) -> Vec<f32> {
    if bins.is_empty() {
        return vec![0.0; bars];
    }
    let n = bins.len() as f32;
    (0..bars)
        .map(|b| {
            // Logarithmic edges from the second bin up to the top, so the
            // low bars do not share one bin.
            let edge = |k: usize| (2.0 * (n / 2.0).powf(k as f32 / bars as f32)) as usize;
            let lo = edge(b).max(1);
            let hi = edge(b + 1).max(lo + 1);
            let slice = &bins[lo.min(bins.len() - 1)..hi.min(bins.len())];
            slice.iter().copied().fold(0.0, f32::max)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flat_eq_passes_sound_through() {
        let mut f = filters(&Eq::default(), 44100.0);
        let mut out = 0.0;
        for i in 0..2000 {
            let x = (i as f32 * 0.05).sin();
            out = f.iter_mut().fold(x, |s, b| b.process(0, s));
            if i == 1999 {
                assert!((out - x).abs() < 1e-3, "{out} vs {x}");
            }
        }
        let _ = out;
    }

    #[test]
    fn a_boosted_band_is_louder_there() {
        let mut eq = Eq::default();
        eq.bands[4] = 12.0;
        let mut f = filters(&eq, 44100.0);
        let mut peak = 0.0_f32;
        for i in 0..44100 {
            let x = (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / 44100.0).sin() * 0.1;
            let y = f.iter_mut().fold(x, |s, b| b.process(0, s));
            if i > 22050 {
                peak = peak.max(y.abs());
            }
        }
        assert!(peak > 0.3, "1 kHz +12 dB should be near 4x: {peak}");
    }

    #[test]
    fn the_fft_finds_a_tone() {
        let n = 1024;
        let samples: Vec<f32> = (0..n).map(|i| (2.0 * std::f32::consts::PI * 64.0 * i as f32 / n as f32).sin()).collect();
        let m = magnitudes(&samples);
        let loudest = m.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).unwrap().0;
        assert_eq!(loudest, 64);
    }

    #[test]
    fn the_deck_filter_cuts_its_side() {
        let tone = |hz: f32, knob: f32| {
            let mut f = deck_filter(knob, 44100.0).unwrap();
            let mut peak = 0.0_f32;
            for i in 0..44100 {
                let x = (2.0 * std::f32::consts::PI * hz * i as f32 / 44100.0).sin();
                let y = f.process(0, x);
                if i > 22050 {
                    peak = peak.max(y.abs());
                }
            }
            peak
        };
        assert!(tone(5000.0, -0.6) < 0.1, "low-pass cuts the highs");
        assert!(tone(60.0, -0.6) > 0.8, "low-pass keeps the lows");
        assert!(tone(60.0, 0.6) < 0.1, "high-pass cuts the lows");
        assert!(deck_filter(0.0, 44100.0).is_none());
        assert_eq!(speed_gain(0.0), 0.0);
        assert_eq!(speed_gain(-1.0), 1.0);
    }

    #[test]
    fn balance_quiets_one_side() {
        assert_eq!(balance_gains(0.0), (1.0, 1.0));
        assert_eq!(balance_gains(1.0), (0.0, 1.0));
        assert_eq!(balance_gains(-0.5), (1.0, 0.5));
    }

    #[test]
    fn presets_stay_in_range() {
        for (name, bands) in PRESETS {
            assert!(bands.iter().all(|b| b.abs() <= RANGE_DB), "{name}");
        }
    }
}
