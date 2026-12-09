//! The Video view, as Windows Media Player's Now Playing was: a stage that
//! plays the track's video (a video file, YouTube's player) large, and
//! otherwise shows effects drawn from the sound playing now
//! ([`super::visuals`]): a spectrum, a scope, a halo around the cover, a
//! nebula, a waterfall of the spectrum over time and waves of it receding
//! into the distance, drawn on a canvas; and
//! GPU effects drawn by shaders ([`super::shaders`]): an aurora, a warp
//! tunnel, neon ribbons of the waveform and a neon horizon, all in one
//! select. A label on the stage says whether it hears
//! the sound or stands in for it. The stage also fills the screen
//! ([`full_stage`]), what plays named at its bottom left.

use std::f32::consts::TAU;

use nsh_core::{
    canvas::{CanvasGradient, Composite, LineCap, LineJoin},
    prelude::*,
    shader::Shader,
};
use serde::{Deserialize, Serialize};

use super::{
    shaders,
    visuals::{self, BANDS, Frame, HISTORY, Source},
};
use crate::{
    player::{self, Status},
    settings,
    shell::{self, STAGE_TOP},
    ui::{
        button::{Size as ButtonSize, Variant, icon_button},
        controls::{artwork, dropdown},
        icons::{Icon, icon},
        motion, tokens,
    },
};

/// An effect of the stage.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Effect {
    /// The spectrum's bars.
    #[default]
    Bars,
    Scope,
    /// A halo of bars around the cover, throwing sparks on the beat.
    Radial,
    Nebula,
    /// The spectrum over time.
    Waterfall,
    /// The spectrum over time as lines, the newest in front, fanning out
    /// into the distance.
    Waves,
    // Drawn by shaders. (`orb` and `prism`, since removed, read as the
    // aurora.)
    #[serde(alias = "orb", alias = "prism")]
    Aurora,
    Warp,
    Ribbons,
    Horizon,
}

/// The canvas's effects, then the shaders'.
const CLASSIC: [Effect; 6] = [Effect::Bars, Effect::Scope, Effect::Radial, Effect::Nebula, Effect::Waterfall, Effect::Waves];
const GPU: [Effect; 4] = [Effect::Aurora, Effect::Warp, Effect::Ribbons, Effect::Horizon];

impl Effect {
    /// Whether a shader draws it.
    pub fn is_gpu(self) -> bool {
        GPU.contains(&self)
    }

    fn label(self) -> String {
        match self {
            Effect::Bars => t!("video.bars"),
            Effect::Scope => t!("video.scope"),
            Effect::Radial => t!("video.radial"),
            Effect::Nebula => t!("video.nebula"),
            Effect::Waterfall => t!("video.waterfall"),
            Effect::Waves => t!("video.waves"),
            Effect::Aurora => t!("video.aurora"),
            Effect::Warp => t!("video.warp"),
            Effect::Ribbons => t!("video.ribbons"),
            Effect::Horizon => t!("video.horizon"),
        }
    }

    /// Its name in the settings (and the picker's value).
    fn key(self) -> &'static str {
        match self {
            Effect::Bars => "bars",
            Effect::Scope => "scope",
            Effect::Radial => "radial",
            Effect::Nebula => "nebula",
            Effect::Waterfall => "waterfall",
            Effect::Waves => "waves",
            Effect::Aurora => "aurora",
            Effect::Warp => "warp",
            Effect::Ribbons => "ribbons",
            Effect::Horizon => "horizon",
        }
    }

    fn from_key(key: &str) -> Option<Effect> {
        CLASSIC.into_iter().chain(GPU).find(|e| e.key() == key)
    }
}

fn pt(x: f32, y: f32) -> Point<Points> {
    point(px(x), px(y))
}

fn draw(effect: Effect, f: &Frame, w: f32, h: f32, cover: Option<&str>) -> Painter {
    // Where shaders cannot draw, their effects become the nebula.
    let effect = if effect.is_gpu() { Effect::Nebula } else { effect };
    let mut p = Painter::new();
    if w <= 0.0 || h <= 0.0 {
        return p;
    }
    let short = w.min(h);
    // A glow that swells on the beat, under every effect but the waves
    // (thin lines on black).
    if effect != Effect::Waves {
        let glow = CanvasGradient::radial(pt(w / 2.0, h * 0.6), px(0.0), pt(w / 2.0, h * 0.6), px(w.max(h) * 0.7))
            .add_color_stop(Percentage(0.0), visuals::tint(f.time * 0.02, 0.9, 0.45, 0.10 + f.beat * 0.22 + f.bass * 0.1))
            .add_color_stop(Percentage(1.0), visuals::tint(f.time * 0.02, 0.9, 0.3, 0.0));
        p = p.fill_style(glow).fill_rect(0.0, 0.0, w, h);
    }
    match effect {
        Effect::Bars => {
            let n = BANDS as f32;
            let gap = 2.0;
            let bw = ((w - gap * (n + 1.0)) / n).max(1.0);
            let horizon = h * 0.66;
            let tall = horizon * 0.9;
            p = p.save().shadow(visuals::tint(0.4, 0.9, 0.6, 0.55 + f.beat * 0.4), px(14.0 + f.beat * 16.0), pt(0.0, 0.0));
            for (i, l) in f.levels.iter().enumerate() {
                let x = gap + i as f32 * (bw + gap);
                let bh = (l * tall).max(2.0);
                let t = i as f32 / n;
                let fill = CanvasGradient::linear(pt(x, horizon), pt(x, horizon - tall))
                    .add_color_stop(Percentage(0.0), visuals::tint(t, 0.9, 0.42, 1.0))
                    .add_color_stop(Percentage(1.0), visuals::tint(t + 0.08, 0.95, 0.72, 1.0));
                p = p.fill_style(fill).begin_path().round_rect(bounds(pt(x, horizon - bh), size(px(bw), px(bh))), px(bw.min(4.0) / 2.0)).fill();
            }
            p = p.restore();
            for (i, (l, peak)) in f.levels.iter().zip(&f.peaks).enumerate() {
                let x = gap + i as f32 * (bw + gap);
                let t = i as f32 / n;
                // The reflection on the floor, and the peak's cap.
                let bh = (l * tall).max(2.0);
                let floor = CanvasGradient::linear(pt(x, horizon + 3.0), pt(x, horizon + 3.0 + bh * 0.45))
                    .add_color_stop(Percentage(0.0), visuals::tint(t, 0.9, 0.55, 0.28))
                    .add_color_stop(Percentage(1.0), visuals::tint(t, 0.9, 0.55, 0.0));
                p = p
                    .fill_style(floor)
                    .fill_rect(x, horizon + 3.0, bw, bh * 0.45)
                    .fill_color(hsla(0.0, 0.0, 1.0, 0.85))
                    .fill_rect(x, horizon - (peak * tall).max(2.0) - 5.0, bw, 2.5);
            }
        }
        Effect::Scope => {
            let mid = h / 2.0;
            let n = f.wave.len().max(2);
            p = p.line_cap(LineCap::Round).fill_color(hsla(0.0, 0.0, 1.0, 0.06)).fill_rect(0.0, mid, w, 1.0);
            let count = f.trails.len();
            for (k, wave) in f.trails.iter().enumerate() {
                let newest = k + 1 == count;
                let age = (count - 1 - k) as f32;
                let alpha = if newest { 1.0 } else { 0.35 / (1.0 + age) };
                let mut path = p
                    .save()
                    .stroke_color(visuals::tint(0.2 + f.time * 0.03 + age * 0.04, 0.95, 0.66, alpha))
                    .line_width(if newest { 2.6 + f.beat * 2.0 } else { 1.6 });
                if newest {
                    path = path.shadow(visuals::tint(0.25 + f.time * 0.03, 1.0, 0.6, 0.9), px(16.0 + f.beat * 18.0), pt(0.0, 0.0));
                }
                path = path.begin_path();
                for (i, s) in wave.iter().enumerate() {
                    let x = i as f32 / (n - 1) as f32 * w;
                    let y = mid + s * h * 0.4 * (1.0 + f.bass * 0.5) + age * 3.0;
                    path = if i == 0 { path.move_to(x, y) } else { path.line_to(x, y) };
                }
                p = path.stroke().restore();
            }
        }
        Effect::Radial => {
            let (cx, cy) = (w / 2.0, h / 2.0);
            let r0 = short * (0.17 + f.bass * 0.03 + f.beat * 0.015);
            // Bars all around, mirrored so the lows meet at the top.
            let spokes = BANDS * 2;
            p = p.save().line_cap(LineCap::Round).shadow(visuals::tint(0.3, 1.0, 0.6, 0.8), px(10.0 + f.beat * 14.0), pt(0.0, 0.0));
            for i in 0..spokes {
                let band = if i < BANDS { i } else { spokes - 1 - i };
                let l = f.levels.get(band).copied().unwrap_or(0.0);
                let a = i as f32 / spokes as f32 * TAU - TAU / 4.0 + f.time * 0.08;
                let len = short * 0.012 + l * short * 0.26;
                let (s, c) = a.sin_cos();
                let inner = r0 * 1.08;
                p = p
                    .stroke_color(visuals::tint(band as f32 / BANDS as f32, 0.95, 0.62, 0.95))
                    .line_width((TAU * inner / spokes as f32 * 0.55).max(2.0))
                    .begin_path()
                    .move_to(cx + c * inner, cy + s * inner)
                    .line_to(cx + c * (inner + len), cy + s * (inner + len))
                    .stroke();
            }
            p = p.restore();
            // The cover, turning slowly, in a ring that flashes on the beat.
            p = p.save().translate(cx, cy).rotate(f.time * 0.15).begin_path().arc(0.0, 0.0, r0, 0.0, TAU).clip();
            p = match cover {
                Some(uri) => p.draw_image_part(uri, visuals::cover_crop(uri, r0 * 2.0, r0 * 2.0), bounds(pt(-r0, -r0), size(px(r0 * 2.0), px(r0 * 2.0)))),
                None => p
                    .fill_style(
                        CanvasGradient::linear(pt(-r0, -r0), pt(r0, r0))
                            .add_color_stop(Percentage(0.0), visuals::tint(0.0, 0.85, 0.5, 1.0))
                            .add_color_stop(Percentage(1.0), visuals::tint(0.6, 0.85, 0.55, 1.0)),
                    )
                    .fill_rect(-r0, -r0, r0 * 2.0, r0 * 2.0),
            };
            p = p
                .restore()
                .stroke_color(hsla(0.0, 0.0, 1.0, 0.25 + f.beat * 0.6))
                .line_width(2.0 + f.beat * 3.0)
                .begin_path()
                .arc(cx, cy, r0, 0.0, TAU)
                .stroke();
            // Sparks the beats threw.
            p = p.save().composite(Composite::Lighter);
            for s in &f.sparks {
                let d = r0 + s.distance * short * 0.6;
                let (sn, cs) = s.angle.sin_cos();
                p = p
                    .fill_color(visuals::tint(s.hue, 1.0, 0.65, s.life * 0.9))
                    .begin_path()
                    .arc(cx + cs * d, cy + sn * d, 1.0 + s.life * 2.5, 0.0, TAU)
                    .fill();
            }
            p = p.restore();
        }
        Effect::Nebula | Effect::Aurora | Effect::Warp | Effect::Ribbons | Effect::Horizon => {
            p = p.save().composite(Composite::Lighter);
            let blobs = [(f.bass, 0.0_f32, 0.55), (f.mid, 2.1, 0.42), (f.high, 4.2, 0.3), (f.mid * 0.8, 1.0, 0.36), (f.bass * 0.7, 3.3, 0.46)];
            for (i, (energy, phase, radius)) in blobs.into_iter().enumerate() {
                let t = f.time * (0.16 + i as f32 * 0.05) + phase;
                let x = w / 2.0 + t.cos() * w * 0.24;
                let y = h / 2.0 + (t * 1.3).sin() * h * 0.22;
                let r = short * radius * (0.6 + energy * 0.9 + f.beat * 0.15);
                let cloud = CanvasGradient::radial(pt(x, y), px(0.0), pt(x, y), px(r))
                    .add_color_stop(Percentage(0.0), visuals::tint(i as f32 * 0.17 + f.time * 0.02, 0.95, 0.6, 0.35 + energy * 0.4))
                    .add_color_stop(Percentage(1.0), visuals::tint(i as f32 * 0.17 + f.time * 0.02, 0.95, 0.4, 0.0));
                p = p.fill_style(cloud).fill_rect(x - r, y - r, r * 2.0, r * 2.0);
            }
            // Stars that brighten with the highs.
            for k in 0..60 {
                let seed = (k as f32 * 12.9898).sin() * 43758.547;
                let (sx, sy) = (seed.fract().abs() * w, (seed * 1.7).fract().abs() * h);
                let tw = ((f.time * (0.5 + seed.fract().abs()) + k as f32).sin() * 0.5 + 0.5) * (0.2 + f.high * 1.2);
                p = p.fill_color(hsla(0.0, 0.0, 1.0, tw.min(0.9))).fill_rect(sx, sy, 1.6, 1.6);
            }
            p = p.restore();
        }
        Effect::Waterfall => {
            let rows = f.history.len();
            let cw = w / BANDS as f32;
            let rh = h / HISTORY as f32;
            // Newest at the bottom; time climbs.
            for (k, row) in f.history.iter().enumerate() {
                let y = h - (rows - k) as f32 * rh;
                for (i, l) in row.iter().enumerate() {
                    if *l < 0.06 {
                        continue;
                    }
                    p = p.fill_color(visuals::tint(0.05 + l * 0.7, 0.95, 0.12 + l * 0.55, 0.35 + l * 0.65)).fill_rect(i as f32 * cw, y, cw + 0.5, rh + 0.5);
                }
            }
        }
        Effect::Waves => p = waves(p, f, w, h),
    }
    p
}

/// How many moments apart the waves' lines are, and how many lines there
/// are behind the newest.
const WAVE_STEP: u64 = 2;
const WAVE_LINES: usize = 26;
/// How far along a line the lows start: before it, the line is flat.
const WAVE_LEAD: f32 = 0.18;

/// The row's level at `x` bands, smoothly between them (Catmull-Rom).
fn wave_level(row: &[f32], x: f32) -> f32 {
    let last = row.len() as isize - 1;
    if last < 0 {
        return 0.0;
    }
    let at = |i: isize| row[i.clamp(0, last) as usize];
    let i = x.floor() as isize;
    let u = x - i as f32;
    let (a, b, c, d) = (at(i - 1), at(i), at(i + 1), at(i + 2));
    0.5 * (2.0 * b + (c - a) * u + (2.0 * a - 5.0 * b + 4.0 * c - d) * u * u + (3.0 * b - a - 3.0 * c + d) * u * u * u)
}

/// The waves: each line a moment's spectrum, lows to highs, the newest in
/// front (bold) and the ones before it behind, further and fainter. The
/// lines fan out from the left, where the lows start, as a plane seen from
/// its corner: the highs come toward the viewer, time recedes up and to the
/// right. Thin lines in the brand's colors, lows to highs, and nothing else.
fn waves(mut p: Painter, f: &Frame, w: f32, h: f32) -> Painter {
    // Where the fan starts, how the newest line runs from there, and how
    // far its end moves for the oldest.
    let origin = (-0.03 * w, 0.47 * h);
    let along = (0.75 * w, 0.5 * h);
    let back = (0.46 * w, -1.02 * h);
    let lift = 0.3 * h * (1.0 + f.bass * 0.12);
    let thin = (w.min(h) / 480.0).clamp(1.1, 1.8);
    let drift = f.time * 0.015;
    p = p.save().line_cap(LineCap::Round).line_join(LineJoin::Round);
    let line = |mut p: Painter, row: &[f32], depth: f32, bold: bool| -> Painter {
        let t = (depth / WAVE_LINES as f32).clamp(0.0, 1.0);
        let start = (origin.0, origin.1 - t * 0.03 * h);
        let end = (origin.0 + along.0 + back.0 * t, origin.1 + along.1 + back.1 * t);
        // Fainter with the distance; the newest one a little bolder on the beat.
        let alpha = if bold { 1.0 } else { 0.1 + 0.75 * (1.0 - t).powf(1.3) };
        let light = if bold { 0.76 + f.beat * 0.08 } else { 0.64 };
        // The brand's gradient along the line, fading in from the fan's
        // corner and out at its end.
        let color = |u: f32, a: f32| visuals::tint(drift + u * 0.9 + t * 0.25, 0.95, light, alpha * a);
        let paint = CanvasGradient::linear(pt(start.0, start.1), pt(end.0, end.1))
            .add_color_stop(Percentage(0.0), color(0.0, 0.25))
            .add_color_stop(Percentage(0.14), color(0.14, 1.0))
            .add_color_stop(Percentage(0.55), color(0.55, 1.0))
            .add_color_stop(Percentage(0.86), color(0.86, 0.8))
            .add_color_stop(Percentage(1.0), color(1.0, 0.0));
        p = p.stroke_style(paint).line_width(if bold { thin * (1.9 + f.beat * 0.5) } else { thin }).begin_path();
        let bands = row.len().max(2);
        let steps = bands * 3;
        // The far lines rise a little less.
        let rise = lift * (1.0 - t * 0.3);
        for i in 0..=steps {
            let u = i as f32 / steps as f32;
            let level = if u <= WAVE_LEAD { 0.0 } else { wave_level(row, (u - WAVE_LEAD) / (1.0 - WAVE_LEAD) * (bands - 1) as f32) };
            // Loud bands stand out; the lows come in over the lead.
            let level = level.max(0.0).powf(1.5) * ((u - WAVE_LEAD) / 0.05).clamp(0.0, 1.0);
            let x = start.0 + (end.0 - start.0) * u;
            let y = start.1 + (end.1 - start.1) * u - level * rise;
            p = if i == 0 { p.move_to(x, y) } else { p.line_to(x, y) };
        }
        p.stroke()
    };
    // Oldest first, so the nearer lines are drawn over the further. A row
    // is a line while its moment is one of every `WAVE_STEP`, and moves back
    // as it ages: the lines flow away evenly, none jumps.
    let rows = f.history.len();
    for (k, row) in f.history.iter().enumerate() {
        let age = (rows - 1 - k) as u64;
        if age == 0 || age > f.ticks || (f.ticks - age) % WAVE_STEP != 0 {
            continue;
        }
        let depth = age as f32 / WAVE_STEP as f32;
        if depth <= WAVE_LINES as f32 {
            p = line(p, row, depth, false);
        }
    }
    p = line(p, &f.levels, 0.0, true).restore();
    // The lines leave softly into the dark at the right and the top.
    let right = CanvasGradient::linear(pt(w * 0.88, 0.0), pt(w, 0.0))
        .add_color_stop(Percentage(0.0), hsla(0.0, 0.0, 0.0, 0.0))
        .add_color_stop(Percentage(1.0), hsla(0.0, 0.0, 0.0, 0.92));
    let top = CanvasGradient::linear(pt(0.0, h * 0.14), pt(0.0, 0.0))
        .add_color_stop(Percentage(0.0), hsla(0.0, 0.0, 0.0, 0.0))
        .add_color_stop(Percentage(1.0), hsla(0.0, 0.0, 0.0, 0.92));
    p.fill_style(right).fill_rect(w * 0.88, 0.0, w * 0.12, h).fill_style(top).fill_rect(0.0, 0.0, w, h * 0.14)
}

pub fn page() -> impl IntoElement {
    let effect = computed(|| settings::get(|s| s.video_effect));
    let showing_video = move || player::video().is_some() || player::embed().is_some();
    view()
        .flex_1()
        .child(
            view()
                .px(move || px(super::gutter()))
                .pt(px(28.0))
                .h(px(STAGE_TOP - 12.0))
                .flex_row()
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
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .flex_shrink(0.0)
                        .child(when(move || !showing_video(), move || effect_select(move || effect.get())))
                        .child(icon_button(Icon::Fullscreen, t!("video.fullscreen"), Variant::Secondary, ButtonSize::Md, || {
                            shell::set_stage_full(true)
                        })),
                ),
        )
        .child(
            view()
                .absolute()
                .left(move || px(super::gutter()))
                .right(move || px(super::gutter()))
                .top(px(STAGE_TOP))
                .bottom(move || px(super::gutter()))
                .rounded(move || tokens::radius_xl())
                .overflow_hidden()
                .bg(black())
                .bind_motion(&motion::entering(motion::grow(0.97, motion::SLOWER, 0.0)))
                // In full screen the stage is drawn there, not twice.
                .child(when(|| !shell::stage_full(), || stage(false))),
        )
}

/// The stage, filling its parent: the effect drawn from the sound (the
/// video's player sits over it while a video plays, [`player::host`]), and
/// what it says: where the sound comes from (not in full screen, which
/// names what plays instead, [`full_track`]), or that nothing plays.
fn stage(full: bool) -> impl IntoElement {
    let effect = computed(|| settings::get(|s| s.video_effect));
    let frame = visuals::frames();
    let stage_size = signal((0.0_f32, 0.0_f32));
    let showing_video = move || player::video().is_some() || player::embed().is_some();
    let idle = move || player::current().is_none() || player::status() == Status::Idle;
    let energies = Energies::follow(frame);
    view()
        .absolute()
        .inset_0()
        .on_layout(move |b: &Bounds<Points>| stage_size.set((b.size.width.0, b.size.height.0)))
        .child(visuals::cover_probe())
        .child(when(move || !showing_video(), move || {
            dynamic(move || {
                let chosen = effect.get();
                match shaders_available().then(|| shaders::program(chosen)).flatten() {
                    Some(program) => untracked(move || gpu_stage(program, shaders::render_scale(chosen), frame, energies)),
                    None => untracked(move || {
                        canvas(move || {
                            let (w, h) = stage_size.get();
                            let cover = visuals::cover_uri();
                            frame.with(|f| draw(effect.get(), f, w, h, cover.as_deref()))
                        })
                        .absolute()
                        .inset_0()
                        .into_element()
                    }),
                }
            })
        }))
        .child(when(move || !full && !showing_video() && !idle(), move || source_label(frame)))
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
        }))
}

/// How long the pointer rests before the full screen's way out hides.
const CONTROLS_REST_MS: f64 = 2500.0;

/// The stage over the whole window, the window in full screen: what
/// [`shell::set_stage_full`] shows over the shell while the Visualizer is
/// open. Escape, its button (shown while the pointer moves) or leaving the
/// window's full screen by the system's own ways brings the page back, and
/// the window to the mode it had. What plays is named at its bottom left
/// ([`full_track`]) while the effects draw (a video has its own titles).
pub fn full_stage() -> impl IntoElement {
    crate::windows::set_full_screen(true);
    cleanup(|| {
        crate::windows::set_full_screen(false);
        shell::set_stage_full(false);
    });
    on_key("escape", |_| shell::set_stage_full(false));
    // Once the window is in full screen, its leaving it closes this too.
    let entered = stored(false);
    let follow = move || match crate::windows::is_full_screen() {
        Some(true) => {
            entered.replace(true);
        }
        Some(false) if entered.get() => shell::set_stage_full(false),
        _ => {}
    };
    #[cfg(not(target_arch = "wasm32"))]
    effect(follow);
    #[cfg(target_arch = "wasm32")]
    set_interval(std::time::Duration::from_millis(400), follow);
    let shown = signal(true);
    let moved = stored(nsh_core::time::unix_ms());
    set_interval(std::time::Duration::from_millis(500), move || {
        if nsh_core::time::unix_ms() - moved.get() > CONTROLS_REST_MS {
            shown.set(false);
        }
    });
    view()
        .absolute()
        .inset_0()
        .bg(black())
        .on_mouse_move(move |_: &MouseEvent| {
            moved.replace(nsh_core::time::unix_ms());
            shown.set(true);
        })
        .bind_motion(&motion::entering(motion::rise(0.0, motion::BASE, 0.0)))
        .child(stage(true))
        .child(when(
            || player::current().is_some() && player::video().is_none() && player::embed().is_none(),
            full_track,
        ))
        .child(
            view()
                .absolute()
                .top(px(14.0))
                .right(px(14.0))
                .rounded_full()
                .bg(black().opacity(0.45))
                .opacity(move || if shown.get() { 1.0_f32 } else { 0.0 })
                .transition_opacity()
                .duration(motion::BASE)
                .child(
                    icon_button(Icon::FullscreenExit, t!("video.exit_fullscreen"), Variant::Ghost, ButtonSize::Md, || {
                        shell::set_stage_full(false)
                    })
                    .text_color(white()),
                ),
        )
}

/// How far the full screen's track sits from the window's edges.
const TRACK_INSET: f32 = 24.0;

/// What plays, at the full screen's bottom left: its cover, title and
/// artist, as the player bar shows them, on a dark plate so they read over
/// any picture. It only tells: pointer events pass through it.
fn full_track() -> impl IntoElement {
    view()
        .absolute()
        .left(px(TRACK_INSET))
        .bottom(px(TRACK_INSET))
        .max_w(move || px((window().width.0 - TRACK_INSET * 2.0).clamp(0.0, 460.0)))
        .flex_row()
        .items_center()
        .gap_3()
        .p_2()
        .pr_4()
        // The cover's corners (10) and the plate's padding (8) around them.
        .rounded(px(18.0))
        .bg(black().opacity(0.45))
        .pointer_events(PointerEvents::None)
        .test_id("full-track")
        .bind_motion(&motion::entering(motion::rise(10.0, motion::SLOW, 0.0)))
        .child(artwork(|| player::current().and_then(|t| t.artwork), 56.0, 10.0))
        .child(
            view()
                .flex_shrink(1.0)
                .min_w(px(0.0))
                .gap(px(2.0))
                .child(
                    text(|| player::current().map(|t| t.title).unwrap_or_default())
                        .text_size(px(16.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .number_of_lines(1)
                        .text_color(white()),
                )
                .child(
                    text(|| player::current().map(|t| t.artist_or_unknown()).unwrap_or_default())
                        .text_size(px(13.0))
                        .number_of_lines(1)
                        .text_color(white().opacity(0.7)),
                ),
        )
}

/// The effect picker: the canvas's effects, then the shaders' (where
/// shaders draw), in one list.
fn effect_select(chosen: impl Fn() -> Effect + Copy + 'static) -> impl IntoElement {
    let gpu = shaders_available();
    let choices = CLASSIC
        .iter()
        .chain(GPU.iter().filter(|_| gpu))
        .map(|e| (e.key().to_owned(), e.label()))
        .collect();
    dropdown(choices, move || chosen().key().to_owned(), t!("video.effect"), |v| {
        if let Some(e) = Effect::from_key(&v) {
            settings::update(|s| s.video_effect = e);
        }
    })
}

/// The sound's energies as animated values: set about 30 times a second,
/// they glide to each new value natively, so the shaders move smoothly at
/// the display's rate.
#[derive(Clone, Copy)]
struct Energies {
    bass: AnimatedValue,
    mid: AnimatedValue,
    high: AnimatedValue,
    beat: AnimatedValue,
    travel: AnimatedValue,
}

impl Energies {
    fn follow(frame: Signal<Frame>) -> Energies {
        let e = Energies {
            bass: animated_value(0.0),
            mid: animated_value(0.0),
            high: animated_value(0.0),
            beat: animated_value(0.0),
            travel: animated_value(0.0),
        };
        effect(move || {
            frame.with(|f| {
                for (value, to) in [(e.bass, f.bass), (e.mid, f.mid), (e.high, f.high), (e.beat, f.beat), (e.travel, f.travel)] {
                    let _ = value.timing(to, 45.0, Easing::Linear);
                }
            })
        });
        e
    }
}

/// The stage drawn by a shader effect's `program`.
fn gpu_stage(program: Shader, render_scale: f32, frame: Signal<Frame>, e: Energies) -> AnyElement {
    let still = move || player::status() != Status::Playing || reduce_motion();
    shader()
        .source(program)
        .uniform("levels", move || frame.with(|f| shaders::levels(&f.levels)))
        .uniform("wave", move || frame.with(|f| shaders::wave(&f.wave)))
        .uniform("palette", shaders::palette)
        .uniform("bass", &e.bass)
        .uniform("mid", &e.mid)
        .uniform("high", &e.high)
        .uniform("beat", &e.beat)
        .uniform("travel", &e.travel)
        .paused(still)
        .render_scale(render_scale)
        .absolute()
        .inset_0()
        .accessibility_elements_hidden(true)
        .pointer_events(PointerEvents::None)
        .into_element()
}

/// Where the stage's sound comes from: heard, being listened for, or a
/// stand-in (with the way to let Anyamp hear it).
fn source_label(frame: Signal<Frame>) -> impl IntoElement {
    let source = computed(move || frame.with(|f| f.source));
    let line = move || match source.get() {
        Source::Engine | Source::System => t!("video.live"),
        Source::Waiting => t!("video.listening"),
        Source::StandIn => t!("video.stand_in"),
        Source::Silent => t!("video.paused"),
    };
    let dot = move || match source.get() {
        Source::Engine | Source::System => tokens::success(),
        Source::Waiting => tokens::warning(),
        _ => tokens::muted_foreground(),
    };
    view()
        .absolute()
        .top(px(14.0))
        .right(px(14.0))
        .flex_row()
        .items_center()
        .gap_2()
        .px_3()
        .py(px(6.0))
        .rounded_full()
        .bg(black().opacity(0.45))
        .child(view().size(px(7.0)).rounded_full().bg(dot).transition_all().duration(motion::BASE))
        .child(text(line).text_size(px(12.0)).font_weight(FontWeight::MEDIUM).text_color(white().opacity(0.85)))
        // Only macOS asks for a permission (System Settings' audio
        // capture); elsewhere there is nothing for the user to allow.
        .child(when(move || source.get() == Source::StandIn && crate::audio::listening_needs_permission(), || {
            nsh_base::button()
                .on_press(|| {
                    spawn(async {
                        let _ = open_url("x-apple.systempreferences:com.apple.preference.security?Privacy_AudioCapture").await;
                    });
                })
                .accessibility_label(t!("video.allow"))
                .cursor_pointer()
                .child(text(t!("video.allow")).text_size(px(12.0)).font_weight(FontWeight::SEMIBOLD).text_color(white()))
        }))
}

#[cfg(test)]
mod tests {
    use super::Effect;

    #[test]
    fn keys_match_the_settings_and_removed_effects_read_as_the_aurora() {
        assert_eq!(serde_json::from_str::<Effect>("\"orb\"").unwrap(), Effect::Aurora);
        assert_eq!(serde_json::from_str::<Effect>("\"prism\"").unwrap(), Effect::Aurora);
        for e in super::CLASSIC.into_iter().chain(super::GPU) {
            assert_eq!(serde_json::to_string(&e).unwrap(), format!("\"{}\"", e.key()));
            assert_eq!(Effect::from_key(e.key()), Some(e));
        }
    }
}
