//! The Video view, as Windows Media Player's Now Playing was: a stage that
//! plays the track's video (a video file, YouTube's player) large, and
//! otherwise shows visual effects that move with the music: bars, a
//! scope, a radial burst and a nebula, drawn on a canvas from the audio
//! engine's spectrum and waveform.

use std::{f32::consts::TAU, time::Duration};

use nsh_core::prelude::*;
use serde::{Deserialize, Serialize};

use crate::{
    player::{self, Status},
    settings,
    shell::STAGE_TOP,
    ui::{
        controls::{Segment, segmented},
        icons::{Icon, icon},
        motion, tokens,
    },
};

/// An effect of the stage.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Effect {
    #[default]
    Bars,
    Scope,
    Radial,
    Nebula,
}

/// What the effects draw from, about 30 times a second.
#[derive(Clone, Default)]
struct Frame {
    levels: Vec<f32>,
    wave: Vec<f32>,
    /// Seconds since the view opened.
    time: f32,
    /// Low, middle and high energy, 0..1.
    bass: f32,
    mid: f32,
    high: f32,
}

const BARS: usize = 48;

fn hue(t: f32) -> f32 {
    // Violet through magenta to rose, the brand's range, then on.
    (0.74 + t * 0.32).fract()
}

fn draw(effect: Effect, f: &Frame, w: f32, h: f32) -> Painter {
    let mut p = Painter::new();
    if w <= 0.0 || h <= 0.0 {
        return p;
    }
    match effect {
        Effect::Bars => {
            let gap = 3.0;
            let bw = (w - gap * (BARS as f32 + 1.0)) / BARS as f32;
            let base = h * 0.72;
            for (i, l) in f.levels.iter().enumerate() {
                let x = gap + i as f32 * (bw + gap);
                let bh = (l * base * 0.95).max(2.0);
                let c = hsla(hue(i as f32 / BARS as f32), 0.85, 0.6, 1.0);
                p = p
                    .fill_color(c)
                    .begin_path()
                    .round_rect(bounds(point(px(x), px(base - bh)), size(px(bw), px(bh))), px(bw.min(6.0) / 2.0))
                    .fill()
                    // The reflection on the floor.
                    .fill_color(hsla(hue(i as f32 / BARS as f32), 0.85, 0.6, 0.18))
                    .fill_rect(x, base + 4.0, bw, bh * 0.35);
            }
        }
        Effect::Scope => {
            let mid = h / 2.0;
            for (layer, (width, alpha, scale)) in [(10.0, 0.08, 1.15), (5.0, 0.2, 1.05), (2.2, 1.0, 1.0)].into_iter().enumerate() {
                let mut path = p
                    .stroke_color(hsla(hue(0.25 + layer as f32 * 0.15 + f.time * 0.03), 0.9, 0.65, alpha))
                    .line_width(width)
                    .begin_path();
                let n = f.wave.len().max(2);
                for (i, s) in f.wave.iter().enumerate() {
                    let x = i as f32 / (n - 1) as f32 * w;
                    let y = mid + s * h * 0.38 * scale * (1.0 + f.bass * 0.4);
                    path = if i == 0 { path.move_to(x, y) } else { path.line_to(x, y) };
                }
                p = path.stroke();
            }
        }
        Effect::Radial => {
            let (cx, cy) = (w / 2.0, h / 2.0);
            let r0 = w.min(h) * (0.16 + f.bass * 0.06);
            p = p
                .fill_color(hsla(hue(f.time * 0.05), 0.8, 0.55, 0.25 + f.bass * 0.3))
                .begin_path()
                .arc(cx, cy, r0 * 0.92, 0.0, TAU)
                .fill();
            let spokes = 96;
            for i in 0..spokes {
                let l = f.levels.get((i % (spokes / 2)) * f.levels.len() / (spokes / 2)).copied().unwrap_or(0.0);
                let a = i as f32 / spokes as f32 * TAU + f.time * 0.25;
                let len = r0 * 0.15 + l * w.min(h) * 0.32;
                let (s, c) = a.sin_cos();
                p = p
                    .stroke_color(hsla(hue(i as f32 / spokes as f32), 0.9, 0.62, 0.95))
                    .line_width(3.0)
                    .begin_path()
                    .move_to(cx + c * r0, cy + s * r0)
                    .line_to(cx + c * (r0 + len), cy + s * (r0 + len))
                    .stroke();
            }
        }
        Effect::Nebula => {
            let blobs = [(f.bass, 0.0_f32, 0.45), (f.mid, 2.1, 0.32), (f.high, 4.2, 0.22), (f.mid * 0.8, 1.0, 0.28), (f.bass * 0.7, 3.3, 0.36)];
            for (i, (energy, phase, radius)) in blobs.into_iter().enumerate() {
                let t = f.time * (0.18 + i as f32 * 0.05) + phase;
                let x = w / 2.0 + t.cos() * w * 0.22;
                let y = h / 2.0 + (t * 1.3).sin() * h * 0.2;
                let r = w.min(h) * radius * (0.7 + energy * 0.8);
                // Soft edges: rings fading out.
                for ring in 0..6 {
                    let k = 1.0 - ring as f32 / 6.0;
                    p = p
                        .fill_color(hsla(hue(i as f32 * 0.17 + f.time * 0.02), 0.85, 0.6, 0.05 + energy * 0.06))
                        .begin_path()
                        .arc(x, y, r * k, 0.0, TAU)
                        .fill();
                }
            }
        }
    }
    p
}

/// Bars of their own for sources the engine does not hear (Spotify,
/// YouTube): the stage still moves with the beat it guesses.
fn synthetic(time: f32) -> (Vec<f32>, Vec<f32>) {
    let beat = (time * 2.1 * TAU).sin().max(0.0).powf(3.0);
    let levels = (0..BARS)
        .map(|i| {
            let x = i as f32 / BARS as f32;
            ((0.5 + 0.25 * (time * (1.3 + x * 3.0) + x * 9.0).sin()) * (1.0 - x * 0.6) + beat * (1.0 - x) * 0.4).clamp(0.0, 1.0)
        })
        .collect();
    let wave = (0..256).map(|i| (time * 6.0 + i as f32 * 0.12).sin() * (0.4 + beat * 0.3)).collect();
    (levels, wave)
}

fn energy(levels: &[f32], from: f32, to: f32) -> f32 {
    let n = levels.len();
    let (a, b) = ((from * n as f32) as usize, ((to * n as f32) as usize).max(1).min(n));
    if a >= b {
        return 0.0;
    }
    levels[a..b].iter().sum::<f32>() / (b - a) as f32
}

pub fn page() -> impl IntoElement {
    let effect = computed(|| settings::get(|s| s.video_effect));
    let frame = signal_with(Frame::default(), SignalEquals::Never);
    let started = nsh_core::time::unix_ms();
    set_interval(Duration::from_millis(33), move || {
        let playing = untracked(player::status) == Status::Playing;
        let time = ((nsh_core::time::unix_ms() - started) / 1000.0) as f32;
        let (levels, wave) = if !playing {
            (vec![0.02; BARS], vec![0.0; 256])
        } else if untracked(player::media).processed {
            (crate::audio::spectrum(BARS), crate::audio::waveform(256))
        } else {
            synthetic(time)
        };
        // Levels fall softly and rise at once.
        let previous = frame.with_untracked(|f| f.levels.clone());
        let levels: Vec<f32> = levels
            .iter()
            .enumerate()
            .map(|(i, l)| l.max(previous.get(i).copied().unwrap_or(0.0) * 0.86))
            .collect();
        frame.set(Frame {
            bass: energy(&levels, 0.0, 0.15),
            mid: energy(&levels, 0.15, 0.55),
            high: energy(&levels, 0.55, 1.0),
            levels,
            wave,
            time,
        });
    });
    let stage_size = signal((0.0_f32, 0.0_f32));
    let showing_video = move || player::video().is_some() || player::embed().is_some();
    let idle = move || player::current().is_none() || player::status() == Status::Idle;
    let g = super::gutter();
    let effects = vec![
        Segment { value: Effect::Bars, label: Box::new(|| t!("video.bars")), icon: Some(Icon::Waves) },
        Segment { value: Effect::Scope, label: Box::new(|| t!("video.scope")), icon: None },
        Segment { value: Effect::Radial, label: Box::new(|| t!("video.radial")), icon: None },
        Segment { value: Effect::Nebula, label: Box::new(|| t!("video.nebula")), icon: Some(Icon::Sparkles) },
    ];
    view()
        .flex_1()
        .child(
            view()
                .px(px(g))
                .pt(px(28.0))
                .h(px(STAGE_TOP - 12.0))
                .flex_row()
                .flex_wrap()
                .items_end()
                .justify_between()
                .gap_4()
                .child(
                    view()
                        .gap(px(4.0))
                        .min_w(px(0.0))
                        .flex_shrink(1.0)
                        .child(text(t!("nav.video")).text_size(px(28.0)).font_weight(FontWeight::BOLD).letter_spacing(px(-0.5)))
                        .child(
                            text(move || player::current().map(|t| t.display()).unwrap_or_else(|| t!("video.subtitle")))
                                .text_size(px(13.0))
                                .number_of_lines(1)
                                .text_color(move || tokens::muted_foreground()),
                        ),
                )
                .child(when(move || !showing_video(), move || {
                    segmented(effects_clone(&effects), move || effect.get(), |e| settings::update(|s| s.video_effect = e))
                })),
        )
        .child(
            view()
                .absolute()
                .left(px(g))
                .right(px(g))
                .top(px(STAGE_TOP))
                .bottom(px(g))
                .rounded(move || tokens::radius_xl())
                .overflow_hidden()
                .bg(black())
                .on_layout(move |b: &Bounds<Points>| stage_size.set((b.size.width.0, b.size.height.0)))
                .bind_motion(&motion::entering(motion::grow(0.97, motion::SLOWER, 0.0)))
                .child(when(move || !showing_video(), move || {
                    canvas(move || {
                        let (w, h) = stage_size.get();
                        frame.with(|f| draw(effect.get(), f, w, h))
                    })
                    .absolute()
                    .inset_0()
                }))
                .child(when(move || idle() && !showing_video(), || {
                    view()
                        .absolute()
                        .inset_0()
                        .items_center()
                        .justify_center()
                        .gap_3()
                        .bind_motion(&motion::entering(motion::rise(10.0, motion::SLOW, 0.0)))
                        .child(icon(Icon::Film, 36.0).text_color(white().opacity(0.6)))
                        .child(text(t!("video.idle")).text_size(px(15.0)).text_color(white().opacity(0.75)))
                })),
        )
}

/// The effects' segments again (the control is made again as the stage
/// shows or hides a video).
fn effects_clone(effects: &[Segment<Effect>]) -> Vec<Segment<Effect>> {
    effects
        .iter()
        .map(|s| {
            let value = s.value;
            Segment {
                value,
                label: Box::new(move || match value {
                    Effect::Bars => t!("video.bars"),
                    Effect::Scope => t!("video.scope"),
                    Effect::Radial => t!("video.radial"),
                    Effect::Nebula => t!("video.nebula"),
                }),
                icon: s.icon,
            }
        })
        .collect()
}
