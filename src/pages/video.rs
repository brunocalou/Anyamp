//! The Video view, as Windows Media Player's Now Playing was: a stage that
//! plays the track's video (a video file, YouTube's player) large, and
//! otherwise shows effects drawn from the sound playing now
//! ([`super::visuals`]): a spectrum, a scope, a halo around the cover, a
//! nebula and a waterfall of the spectrum over time. A label on the stage
//! says whether it hears the sound or stands in for it.

use std::f32::consts::TAU;

use nsh_core::{
    canvas::{CanvasGradient, Composite, LineCap},
    prelude::*,
};
use serde::{Deserialize, Serialize};

use super::visuals::{self, BANDS, Frame, HISTORY, Source};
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
    /// The spectrum's bars.
    #[default]
    Bars,
    Scope,
    /// A halo of bars around the cover, throwing sparks on the beat.
    Radial,
    Nebula,
    /// The spectrum over time.
    Waterfall,
}

fn pt(x: f32, y: f32) -> Point<Points> {
    point(px(x), px(y))
}

fn draw(effect: Effect, f: &Frame, w: f32, h: f32, cover: Option<&str>) -> Painter {
    let mut p = Painter::new();
    if w <= 0.0 || h <= 0.0 {
        return p;
    }
    let short = w.min(h);
    // A glow that swells on the beat, under every effect.
    let glow = CanvasGradient::radial(pt(w / 2.0, h * 0.6), px(0.0), pt(w / 2.0, h * 0.6), px(w.max(h) * 0.7))
        .add_color_stop(Percentage(0.0), visuals::tint(f.time * 0.02, 0.9, 0.45, 0.10 + f.beat * 0.22 + f.bass * 0.1))
        .add_color_stop(Percentage(1.0), visuals::tint(f.time * 0.02, 0.9, 0.3, 0.0));
    p = p.fill_style(glow).fill_rect(0.0, 0.0, w, h);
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
        Effect::Nebula => {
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
    }
    p
}

pub fn page() -> impl IntoElement {
    let effect = computed(|| settings::get(|s| s.video_effect));
    let frame = visuals::frames();
    let stage_size = signal((0.0_f32, 0.0_f32));
    let showing_video = move || player::video().is_some() || player::embed().is_some();
    let idle = move || player::current().is_none() || player::status() == Status::Idle;
    let g = super::gutter();
    let effects = vec![
        Segment { value: Effect::Bars, label: Box::new(|| t!("video.bars")), icon: Some(Icon::Waves) },
        Segment { value: Effect::Scope, label: Box::new(|| t!("video.scope")), icon: None },
        Segment { value: Effect::Radial, label: Box::new(|| t!("video.radial")), icon: None },
        Segment { value: Effect::Nebula, label: Box::new(|| t!("video.nebula")), icon: Some(Icon::Sparkles) },
        Segment { value: Effect::Waterfall, label: Box::new(|| t!("video.waterfall")), icon: None },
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
                .child(visuals::cover_probe())
                .bind_motion(&motion::entering(motion::grow(0.97, motion::SLOWER, 0.0)))
                .child(when(move || !showing_video(), move || {
                    canvas(move || {
                        let (w, h) = stage_size.get();
                        let cover = visuals::cover_uri();
                        frame.with(|f| draw(effect.get(), f, w, h, cover.as_deref()))
                    })
                    .absolute()
                    .inset_0()
                }))
                .child(when(move || !showing_video() && !idle(), move || source_label(frame)))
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
                    Effect::Waterfall => t!("video.waterfall"),
                }),
                icon: s.icon,
            }
        })
        .collect()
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
        .child(when(move || source.get() == Source::StandIn, || {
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
