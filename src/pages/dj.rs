//! DJ: the track as a record on a turntable, its cover the sleeve beside
//! it and the record's label; the record turns at 33⅓ (or 45) and plays where
//! the needle sits. A hand on the record scratches (the speed follows it,
//! backwards too where the sound is Anyamp's own; elsewhere pulling it
//! back moves the song back); the tonearm lifts
//! (pausing) and drops anywhere on the record (playing from there); the
//! motor spins up and brakes; the pitch fader, a filter, an echo and a
//! backspin play with the sound. The deck itself ([`crate::deck`]) tells
//! what plays what to do; the visuals move with the analysed sound
//! ([`super::visuals`]).

use std::{f32::consts::PI, time::Duration};

use nsh_core::{
    canvas::{CanvasGradient, CanvasTextAlign, LineCap},
    prelude::*,
};

use super::visuals::{self, Frame};
use crate::{
    audio::dsp,
    deck,
    player::{self, Status},
    shell::STAGE_TOP,
    ui::{
        icons::{Icon, icon},
        motion, tokens,
    },
};

/// Turns a second at 33⅓.
const SPIN: f32 = 33.333 / 60.0 * 2.0 * PI;
/// The pitch fader's range.
const PITCH: f32 = 0.08;

fn pt(x: f32, y: f32) -> Point<Points> {
    point(px(x), px(y))
}

/// Where everything is on a stage `w` by `h`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Geo {
    /// The deck's plinth.
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    /// The platter's center and the record's radius.
    cx: f32,
    cy: f32,
    r: f32,
    /// The tonearm's pivot and length.
    px: f32,
    py: f32,
    arm: f32,
    /// The sleeve's center and size.
    sx: f32,
    sy: f32,
    sleeve: f32,
}

impl Geo {
    fn new(w: f32, h: f32) -> Geo {
        let pad = 24.0;
        // The deck is 1.75 times as wide as it is tall; the sleeve beside
        // it takes 0.72 of its height.
        let dh = ((h - pad * 2.0 - 40.0).max(10.0)).min((w - pad * 3.0).max(10.0) / 2.47);
        let dw = dh * 1.75;
        let sleeve = dh * 0.72;
        let total = sleeve + pad + dw;
        let left = ((w - total) / 2.0).max(pad);
        let x = left + sleeve + pad;
        let y = (h - dh) / 2.0;
        Geo {
            x,
            y,
            w: dw,
            h: dh,
            // The platter high and to the left, so the buttons have the
            // strip under it to themselves.
            cx: x + dh * 0.5,
            cy: y + dh * 0.43,
            r: dh * 0.355,
            px: x + dh * 0.98,
            py: y + dh * 0.15,
            arm: dh * 0.535,
            sx: left + sleeve / 2.0,
            sy: y + dh * 0.46,
            sleeve,
        }
    }

    /// The groove's radius at `progress` (the outer edge first).
    fn groove(&self, progress: f32) -> f32 {
        let (outer, inner) = (self.r * 0.93, self.r * 0.4);
        outer - progress.clamp(0.0, 1.0) * (outer - inner)
    }

    /// The progress a needle `radius` from the center plays, when on the
    /// record.
    fn progress_at(&self, radius: f32) -> Option<f32> {
        let (outer, inner) = (self.r * 0.93, self.r * 0.4);
        // Anywhere on the vinyl: past the last groove is its end.
        (radius <= self.r * 1.02).then(|| ((outer - radius) / (outer - inner)).clamp(0.0, 1.0))
    }

    /// The arm's angle at rest (straight down, off the record).
    fn rest(&self) -> f32 {
        PI / 2.0 + 0.08
    }

    /// The arm's angle that puts the needle `radius` from the center.
    fn angle_for(&self, radius: f32) -> f32 {
        let (dx, dy) = (self.cx - self.px, self.cy - self.py);
        let d = (dx * dx + dy * dy).sqrt().max(1.0);
        let a = (self.arm * self.arm - radius * radius + d * d) / (2.0 * d);
        let h = (self.arm * self.arm - a * a).max(0.0).sqrt();
        let (ux, uy) = (dx / d, dy / d);
        // The crossing on the pivot's left: the needle swings inward.
        let (nx, ny) = (self.px + a * ux + h * uy, self.py + a * uy - h * ux);
        (ny - self.py).atan2(nx - self.px)
    }

    /// The needle's point for an arm at `angle`.
    fn needle(&self, angle: f32) -> (f32, f32) {
        (self.px + angle.cos() * self.arm, self.py + angle.sin() * self.arm)
    }
}

/// What the arm does.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Arm {
    /// On its rest.
    #[default]
    Rest,
    /// Swinging over the record to drop at the groove.
    Cue,
    /// In the groove, playing.
    Down,
    /// In a hand, lifted.
    Held,
}

/// A hand on the record.
#[derive(Clone, Copy, Debug)]
struct Hand {
    /// The pointer's angle around the center, last time.
    angle: f32,
    at: f64,
    /// The speed it gives, as the motor's (1).
    speed: f32,
    /// Where in the sound the hand has moved the record to (ms): where the
    /// sound cannot play backwards, the deck seeks there.
    target: f64,
    /// When the deck last sought for it (ms).
    seek_at: f64,
}

/// The deck's state, moved about 60 times a second.
#[derive(Clone, Debug, Default)]
struct Deck {
    /// Seconds the music has played here: the strobe light's clock, which
    /// stops with it (the dots hold still while paused).
    time: f32,
    /// The record's turn.
    angle: f32,
    /// The platter's speed: 1 at 33⅓, below 0 backwards.
    speed: f32,
    motor: bool,
    fast: bool,
    pitch: f32,
    filter: f32,
    echo: f32,
    hand: Option<Hand>,
    arm: f32,
    mode: Arm,
    /// A backspin's pull, fading.
    spin_back: f32,
    /// What the deck last told the sound.
    sent: dsp::Deck,
    /// When this deck paused the player (ms), so it does not read that as
    /// the user's.
    paused_at: f64,
    /// The player's status last tick, to notice it change elsewhere.
    last_status: Option<Status>,
}

impl Deck {
    /// The speed the sound plays at.
    fn rate(&self) -> f32 {
        let s = match self.hand {
            Some(h) => h.speed,
            None => self.speed,
        };
        s * (1.0 + self.pitch) * if self.fast { 1.35 } else { 1.0 }
    }
}

/// Moves the deck on by `dt` seconds.
fn tick(d: &mut Deck, g: &Geo, dt: f32) {
    let now = nsh_core::time::unix_ms();
    let status = untracked(player::status);
    if status == Status::Playing {
        d.time += dt;
    }
    let current = untracked(player::current);
    // The player started or stopped elsewhere (the bar, a key): the deck
    // follows the change, not the state (its own start comes first).
    let was = d.last_status.replace(status);
    if was.is_some_and(|w| w != Status::Playing) && status == Status::Playing && !d.motor && d.hand.is_none() {
        d.motor = true;
    }
    if status == Status::Playing && d.mode == Arm::Rest {
        d.mode = Arm::Cue;
        d.motor = true;
    }
    if was == Some(Status::Playing) && status == Status::Paused && d.hand.is_none() && now - d.paused_at > 800.0 {
        d.motor = false;
    }
    // The platter: a hand, or the motor pulling it (a brake slower).
    if let Some(h) = d.hand.as_mut() {
        // A hand that stops moving holds the record still.
        if now - h.at > 60.0 {
            h.speed *= 0.6;
        }
        d.speed = h.speed;
        // Where the sound only plays forwards, a hand pulling the record
        // back (or holding it still behind where it played) moves the sound
        // there; forwards, the page's speed follows the hand, and a hand far
        // ahead of it (faster than the page plays) takes the sound along.
        if !untracked(deck::caps).backwards && current.is_some() && now - h.seek_at > 160.0 {
            let behind = h.target - untracked(player::position) as f64;
            if (h.speed < 0.07 && behind < -120.0) || behind > 1500.0 {
                h.seek_at = now;
                player::seek(h.target.max(0.0) as u64);
            }
        }
    } else {
        let target = if d.motor { 1.0 } else { 0.0 };
        let pull = if d.spin_back > 0.0 { 1.6 } else if d.motor { 7.0 } else { 2.2 };
        d.speed += (target - d.speed) * (pull * dt).min(1.0);
        if !d.motor && d.speed.abs() < 0.01 {
            d.speed = 0.0;
        }
        d.spin_back = (d.spin_back - dt).max(0.0);
    }
    d.angle = (d.angle + SPIN * d.rate() * dt) % (PI * 2.0);
    // The arm: on its rest, swinging in, or riding the groove.
    let progress = match untracked(player::duration) {
        Some(total) if total > 0 => untracked(player::position) as f32 / total as f32,
        _ => 0.0,
    };
    let target = match d.mode {
        Arm::Rest => g.rest(),
        Arm::Cue | Arm::Down => g.angle_for(g.groove(progress)),
        Arm::Held => d.arm,
    };
    if d.mode != Arm::Held {
        let ease = if d.mode == Arm::Down { 10.0 } else { 4.5 };
        d.arm += (target - d.arm) * (ease * dt).min(1.0);
    }
    if d.mode == Arm::Cue && (d.arm - target).abs() < 0.01 {
        d.mode = Arm::Down;
    }
    // The sound: playing while the needle is down and the record turns.
    let down = d.mode == Arm::Down;
    let turning = d.rate().abs() > 0.02;
    // (Only the motor or a hand plays it: a record braking after a pause
    // elsewhere does not.)
    let driven = d.motor || d.hand.is_some_and(|h| h.speed > 0.07);
    if down && turning && driven && status != Status::Playing && current.is_some() && now - d.paused_at > 400.0 {
        player::resume();
    }
    let stopped = !d.motor && d.hand.is_none() && d.speed == 0.0;
    if status == Status::Playing && ((down && stopped) || d.mode == Arm::Held) {
        d.paused_at = now;
        player::pause();
    }
    let want = dsp::Deck { rate: if down { d.rate() } else { 1.0 }, filter: d.filter, echo: d.echo };
    if (want.rate - d.sent.rate).abs() > 0.004 || want.filter != d.sent.filter || want.echo != d.sent.echo {
        d.sent = want;
        deck::apply(want);
    }
}

fn draw(d: &Deck, f: &Frame, g: &Geo, cover: Option<&str>, title: &str) -> Painter {
    let mut p = Painter::new();
    if g.w <= 0.0 {
        return p;
    }
    let dh = g.h;
    // The sleeve, leaning a little, with the cover.
    let s = g.sleeve;
    p = p
        .save()
        .translate(g.sx, g.sy)
        .rotate(-0.05)
        .shadow(hsla(0.0, 0.0, 0.0, 0.55), px(28.0), pt(0.0, 14.0))
        .fill_color(hsla(0.0, 0.0, 0.12, 1.0))
        .begin_path()
        .round_rect(bounds(pt(-s / 2.0, -s / 2.0), size(px(s), px(s))), px(6.0))
        .fill()
        .restore()
        .save()
        .translate(g.sx, g.sy)
        .rotate(-0.05)
        .begin_path()
        .round_rect(bounds(pt(-s / 2.0, -s / 2.0), size(px(s), px(s))), px(6.0))
        .clip();
    p = match cover {
        Some(uri) => p.draw_image_part(uri, visuals::cover_crop(uri, s, s), bounds(pt(-s / 2.0, -s / 2.0), size(px(s), px(s)))),
        None => p
            .fill_style(
                CanvasGradient::linear(pt(-s / 2.0, -s / 2.0), pt(s / 2.0, s / 2.0))
                    .add_color_stop(Percentage(0.0), visuals::tint(0.0, 0.8, 0.5, 1.0))
                    .add_color_stop(Percentage(1.0), visuals::tint(0.6, 0.8, 0.55, 1.0)),
            )
            .fill_rect(-s / 2.0, -s / 2.0, s, s),
    };
    // Its paper: a sheen and worn edges.
    p = p
        .fill_style(
            CanvasGradient::linear(pt(-s / 2.0, -s / 2.0), pt(s / 2.0, s / 2.0))
                .add_color_stop(Percentage(0.0), hsla(0.0, 0.0, 1.0, 0.16))
                .add_color_stop(Percentage(0.45), hsla(0.0, 0.0, 1.0, 0.0))
                .add_color_stop(Percentage(1.0), hsla(0.0, 0.0, 0.0, 0.25)),
        )
        .fill_rect(-s / 2.0, -s / 2.0, s, s)
        .restore()
        .fill_color(hsla(0.0, 0.0, 1.0, 0.85))
        .font("600 13px system-ui")
        .text_align(CanvasTextAlign::Center)
        .fill_text_max_width(title, g.sx, g.sy + s / 2.0 + 30.0, px(s));
    // The plinth: dark brushed metal.
    p = p
        .save()
        .shadow(hsla(0.0, 0.0, 0.0, 0.6), px(40.0), pt(0.0, 18.0))
        .fill_style(
            CanvasGradient::linear(pt(g.x, g.y), pt(g.x, g.y + dh))
                .add_color_stop(Percentage(0.0), hsla(0.0, 0.0, 0.2, 1.0))
                .add_color_stop(Percentage(1.0), hsla(0.0, 0.0, 0.1, 1.0)),
        )
        .begin_path()
        .round_rect(bounds(pt(g.x, g.y), size(px(g.w), px(dh))), px(dh * 0.05))
        .fill()
        .restore()
        .stroke_color(hsla(0.0, 0.0, 1.0, 0.08))
        .line_width(1.0)
        .begin_path()
        .round_rect(bounds(pt(g.x + 0.5, g.y + 0.5), size(px(g.w - 1.0), px(dh - 1.0))), px(dh * 0.05))
        .stroke();
    // The platter and its strobe dots: still at exact speed, drifting
    // as the pitch moves it (as under a strobe light).
    let pr = g.r * 1.06;
    p = p
        .fill_style(
            CanvasGradient::radial(pt(g.cx, g.cy), px(pr * 0.9), pt(g.cx, g.cy), px(pr))
                .add_color_stop(Percentage(0.0), hsla(0.0, 0.0, 0.32, 1.0))
                .add_color_stop(Percentage(1.0), hsla(0.0, 0.0, 0.18, 1.0)),
        )
        .begin_path()
        .arc(g.cx, g.cy, pr, 0.0, PI * 2.0)
        .fill();
    let drift = d.angle - SPIN * d.time;
    for k in 0..90 {
        let a = drift + k as f32 / 90.0 * PI * 2.0;
        let rr = pr * 0.985;
        p = p
            .fill_color(hsla(0.0, 0.0, 0.85, 0.55))
            .fill_rect(g.cx + a.cos() * rr - 1.0, g.cy + a.sin() * rr - 1.0, 2.0, 2.0);
    }
    // The record, on the platter.
    let (rx, ry, r) = (g.cx, g.cy, g.r);
    p = p
        .save()
        .shadow(hsla(0.0, 0.0, 0.0, 0.6), px(16.0), pt(0.0, 6.0))
        .fill_style(
            CanvasGradient::radial(pt(rx, ry), px(r * 0.3), pt(rx, ry), px(r))
                .add_color_stop(Percentage(0.0), hsla(0.0, 0.0, 0.09, 1.0))
                .add_color_stop(Percentage(1.0), hsla(0.0, 0.0, 0.04, 1.0)),
        )
        .begin_path()
        .arc(rx, ry, r, 0.0, PI * 2.0)
        .fill()
        .restore();
    // Grooves.
    for k in 0..34 {
        let gr = r * (0.38 + k as f32 / 34.0 * 0.56);
        p = p
            .stroke_color(hsla(0.0, 0.0, 1.0, if k % 2 == 0 { 0.045 } else { 0.02 }))
            .line_width(1.0)
            .begin_path()
            .arc(rx, ry, gr, 0.0, PI * 2.0)
            .stroke();
    }
    // Light on the vinyl: it stays put as the record turns under it.
    p = p
        .save()
        .begin_path()
        .arc(rx, ry, r, 0.0, PI * 2.0)
        .clip()
        .fill_style(
            CanvasGradient::conic(Radians(-PI / 4.0), pt(rx, ry))
                .add_color_stop(Percentage(0.0), hsla(0.0, 0.0, 1.0, 0.0))
                .add_color_stop(Percentage(0.08), visuals::tint(0.5, 0.3, 0.9, 0.14 + f.beat * 0.08))
                .add_color_stop(Percentage(0.18), hsla(0.0, 0.0, 1.0, 0.0))
                .add_color_stop(Percentage(0.5), hsla(0.0, 0.0, 1.0, 0.0))
                .add_color_stop(Percentage(0.58), visuals::tint(0.1, 0.3, 0.9, 0.12 + f.beat * 0.08))
                .add_color_stop(Percentage(0.68), hsla(0.0, 0.0, 1.0, 0.0))
                .add_color_stop(Percentage(1.0), hsla(0.0, 0.0, 1.0, 0.0)),
        )
        .fill_rect(rx - r, ry - r, r * 2.0, r * 2.0)
        .restore();
    // The label (the cover), and marks that show it turning.
    let lr = r * 0.33;
    p = p.save().translate(rx, ry).rotate(d.angle).begin_path().arc(0.0, 0.0, lr, 0.0, PI * 2.0).clip();
    p = match cover {
        Some(uri) => p.draw_image_part(uri, visuals::cover_crop(uri, lr * 2.0, lr * 2.0), bounds(pt(-lr, -lr), size(px(lr * 2.0), px(lr * 2.0)))),
        None => p
            .fill_style(
                CanvasGradient::linear(pt(-lr, -lr), pt(lr, lr))
                    .add_color_stop(Percentage(0.0), visuals::tint(0.0, 0.85, 0.5, 1.0))
                    .add_color_stop(Percentage(1.0), visuals::tint(0.6, 0.85, 0.55, 1.0)),
            )
            .fill_rect(-lr, -lr, lr * 2.0, lr * 2.0),
    };
    p = p
        .restore()
        .save()
        .translate(rx, ry)
        .rotate(d.angle)
        .fill_color(hsla(0.0, 0.0, 1.0, 0.18))
        .fill_rect(lr * 1.15, -1.0, r * 0.5, 2.0)
        .restore()
        .fill_color(hsla(0.0, 0.0, 0.8, 1.0))
        .begin_path()
        .arc(rx, ry, r * 0.025, 0.0, PI * 2.0)
        .fill();
    // A ring of light on the beat.
    if f.beat > 0.05 {
        p = p
            .stroke_color(visuals::tint(0.3, 0.95, 0.6, f.beat * 0.45))
            .line_width(3.0)
            .begin_path()
            .arc(g.cx, g.cy, pr + 6.0, 0.0, PI * 2.0)
            .stroke();
    }
    // The tonearm: its base, counterweight, tube and headshell; its
    // shadow longer while lifted.
    let lifted = matches!(d.mode, Arm::Held | Arm::Cue | Arm::Rest);
    let lift = if lifted { 1.0 } else { 0.0 };
    let (nx, ny) = g.needle(d.arm);
    let rest = g.needle(g.rest());
    p = p
        .fill_color(hsla(0.0, 0.0, 0.3, 1.0))
        .begin_path()
        .arc(rest.0, rest.1 + dh * 0.01, dh * 0.018, 0.0, PI * 2.0)
        .fill()
        .fill_style(
            CanvasGradient::radial(pt(g.px - 4.0, g.py - 4.0), px(2.0), pt(g.px, g.py), px(dh * 0.07))
                .add_color_stop(Percentage(0.0), hsla(0.0, 0.0, 0.75, 1.0))
                .add_color_stop(Percentage(1.0), hsla(0.0, 0.0, 0.25, 1.0)),
        )
        .begin_path()
        .arc(g.px, g.py, dh * 0.065, 0.0, PI * 2.0)
        .fill();
    let (bx, by) = (g.px - d.arm.cos() * dh * 0.12, g.py - d.arm.sin() * dh * 0.12);
    p = p
        .save()
        .shadow(hsla(0.0, 0.0, 0.0, 0.55), px(6.0 + lift * 10.0), pt(4.0 + lift * 8.0, 6.0 + lift * 10.0))
        .line_cap(LineCap::Round)
        .stroke_color(hsla(0.0, 0.0, 0.8, 1.0))
        .line_width(dh * 0.018)
        .begin_path()
        .move_to(bx, by)
        .line_to(nx, ny)
        .stroke()
        .fill_color(hsla(0.0, 0.0, 0.55, 1.0))
        .begin_path()
        .arc(bx, by, dh * 0.035, 0.0, PI * 2.0)
        .fill()
        .translate(nx, ny)
        .rotate(d.arm + 0.35)
        .fill_color(hsla(0.0, 0.0, 0.88, 1.0))
        .begin_path()
        .round_rect(bounds(pt(-dh * 0.02, -dh * 0.028), size(px(dh * 0.07), px(dh * 0.056))), px(3.0))
        .fill()
        .fill_color(visuals::tint(0.0, 0.85, 0.62, 1.0))
        .fill_rect(dh * 0.03, -dh * 0.006, dh * 0.03, dh * 0.012)
        .restore();
    // The level meter: what the sound is doing.
    let level = (f.levels.iter().copied().sum::<f32>() / f.levels.len().max(1) as f32 * 1.8).min(1.0);
    let (mx, my, mh) = (g.x + g.w - dh * 0.05, g.y + dh * 0.1, dh * 0.22);
    for k in 0..12 {
        let on = (k as f32 + 0.5) / 12.0 < level;
        let y = my + mh - (k as f32 + 1.0) * mh / 12.0;
        let c = if k >= 10 { hsla(0.0, 0.9, 0.55, 1.0) } else if k >= 8 { hsla(0.12, 0.9, 0.55, 1.0) } else { hsla(0.35, 0.8, 0.5, 1.0) };
        p = p.fill_color(if on { c } else { hsla(0.0, 0.0, 1.0, 0.07) }).fill_rect(mx, y, dh * 0.025, mh / 12.0 - 2.0);
    }
    p
}

/// A round knob turned by dragging up and down: `value` in `range`, its
/// label and what it reads.
fn knob(
    label: String,
    value: impl Fn() -> f32 + Copy + 'static,
    range: (f32, f32),
    set: impl Fn(f32) + Copy + 'static,
    reads: impl Fn(f32) -> String + 'static,
    enabled: impl Fn() -> bool + Copy + 'static,
    size_px: f32,
) -> impl IntoElement {
    let start = signal(0.0_f32);
    let frac = move || (value() - range.0) / (range.1 - range.0);
    view()
        .items_center()
        .gap(px(6.0))
        .opacity(move || if enabled() { 1.0_f32 } else { 0.35 })
        .child(
            view()
                .size(px(size_px))
                .rounded_full()
                .bg_linear_to_b()
                .gradient_from(move || hsla(0.0, 0.0, 0.32, 1.0))
                .gradient_to(move || hsla(0.0, 0.0, 0.14, 1.0))
                .border_1()
                .border_color(white().opacity(0.12))
                .shadow_lg()
                .cursor_pointer()
                .role(AccessibilityRole::Adjustable)
                .label(label.clone())
                .claim_touches(TouchClaim::on_start().ask(move |r: &ClaimRequest| {
                    if enabled() {
                        r.claim();
                    }
                }))
                .keep_touches(true)
                .on_responder_grant(move |_: &ResponderEvent| start.set(value()))
                .on_responder_move(move |e: &ResponderEvent| {
                    let span = range.1 - range.0;
                    set((start.get_untracked() - e.gesture.delta.y.0 / 160.0 * span).clamp(range.0, range.1));
                })
                .on_press(move || {})
                .child(
                    // The pointer: turned from -135° to +135°.
                    view()
                        .absolute()
                        .inset_0()
                        .rotate(move || Radians((frac() * 1.5 - 0.75) * PI))
                        .child(view().absolute().top(px(5.0)).left(px(size_px / 2.0 - 1.5)).w(px(3.0)).h(px(size_px * 0.28)).rounded_full().bg(move || tokens::primary())),
                ),
        )
        .child(text(label).number_of_lines(1).text_size(px(10.0)).font_weight(FontWeight::SEMIBOLD).letter_spacing(px(1.0)).text_color(white().opacity(0.6)))
        .child(text(move || reads(value())).text_size(px(11.0)).text_color(white().opacity(0.85)))
}

/// A square deck button: its label, lit when `on`.
fn deck_button(label: impl IntoReactive<SharedString>, on: impl Fn() -> bool + Copy + 'static, w: f32, h: f32, press: impl Fn() + 'static) -> impl IntoElement {
    nsh_base::button()
        .on_press(move || press())
        .selected(on)
        .w(px(w))
        .h(px(h))
        .rounded(px(6.0))
        .items_center()
        .justify_center()
        .gap(px(4.0))
        .bg_linear_to_b()
        .gradient_from(move || hsla(0.0, 0.0, 0.3, 1.0))
        .gradient_to(move || hsla(0.0, 0.0, 0.17, 1.0))
        .border_1()
        .border_color(white().opacity(0.1))
        .shadow_md()
        .cursor_pointer()
        .transition_all()
        .duration(motion::FAST)
        .active(|s| s.scale(0.95))
        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || tokens::ring()))
        .child(
            view()
                .w(px(14.0))
                .h(px(3.0))
                .rounded_full()
                .bg(move || if on() { tokens::primary() } else { tokens::muted_foreground().opacity(0.25) })
                .shadow_color(tokens::primary())
                .transition_all()
                .duration(motion::BASE),
        )
        .child(
            text(label)
                .text_size(px(9.5))
                .font_weight(FontWeight::BOLD)
                .letter_spacing(px(0.6))
                .number_of_lines(1)
                .text_color(white().opacity(0.8)),
        )
}

pub fn page() -> impl IntoElement {
    let frame = visuals::frames();
    let stage = signal((0.0_f32, 0.0_f32));
    let geo = computed(move || {
        let (w, h) = stage.get();
        Geo::new(w, h)
    });
    let deck = signal_with(Deck { arm: Geo::default().rest(), motor: untracked(player::status) == Status::Playing, ..Deck::default() }, SignalEquals::Never);
    // The arm starts on its rest whatever the stage's size.
    deck.update(|d| d.arm = PI / 2.0 + 0.08);
    let last = std::cell::Cell::new(nsh_core::time::unix_ms());
    set_interval(Duration::from_millis(16), move || {
        let now = nsh_core::time::unix_ms();
        let dt = ((now - last.replace(now)) / 1000.0) as f32;
        let g = geo.get_untracked();
        // A provider's page plays through the deck live where it can.
        let fresh = deck::keep_live();
        deck.update(|d| {
            if fresh {
                // Sent again, whole, to the live engine.
                d.sent.rate = -100.0;
            }
            tick(d, &g, dt.clamp(0.0, 0.1))
        });
    });
    // Leaving the deck puts the sound back as recorded.
    cleanup(deck::reset);
    let caps = computed(deck::caps);
    let title = move || player::current().map(|t| t.display()).unwrap_or_else(|| t!("dj.empty"));
    // A press on the stage: the arm's head, the record, or nothing.
    let grab = signal(0_u8);
    let pointer_angle = move |g: &Geo, x: f32, y: f32| (y - g.cy).atan2(x - g.cx);
    view()
        .flex_1()
        .child(
            view()
                .px(move || px(super::gutter()))
                .pt(px(28.0))
                .h(px(STAGE_TOP - 12.0))
                .flex_row()
                .items_end()
                .gap_4()
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .gap(px(4.0))
                        .child(text(t!("nav.dj")).text_size(px(28.0)).font_weight(FontWeight::BOLD).letter_spacing(px(-0.5)))
                        .child(text(title).text_size(px(13.0)).number_of_lines(1).text_color(move || tokens::muted_foreground())),
                )
                // Beside the title, not over the deck: the stage's size
                // follows the window, and a note on it would be cut.
                .child(notice(caps)),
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
                .bg_linear_to_b()
                .gradient_from(move || visuals::tint(0.0, 0.25, 0.1, 1.0))
                .gradient_to(move || hsla(0.0, 0.0, 0.03, 1.0))
                .on_layout(move |b: &Bounds<Points>| stage.set((b.size.width.0, b.size.height.0)))
                .bind_motion(&motion::entering(motion::grow(0.97, motion::SLOWER, 0.0)))
                .child(visuals::cover_probe())
                .child(
                    canvas(move || {
                        let g = geo.get();
                        let cover = visuals::cover_uri();
                        let name = player::current().map(|t| t.title).unwrap_or_default();
                        deck.with(|d| frame.with(|f| draw(d, f, &g, cover.as_deref(), &name)))
                    })
                    .absolute()
                    .inset_0(),
                )
                .child(
                    // The hand: on the arm's head it lifts and moves the arm;
                    // on the record it scratches.
                    view()
                        .absolute()
                        .inset_0()
                        .claim_touches(TouchClaim::on_start().ask(|r: &ClaimRequest| r.claim()))
                        .keep_touches(true)
                        .on_responder_grant(move |e: &ResponderEvent| {
                            let g = geo.get_untracked();
                            let (x, y) = (e.location.x.0, e.location.y.0);
                            let (nx, ny) = deck.with_untracked(|d| g.needle(d.arm));
                            let near_head = ((x - nx).powi(2) + (y - ny).powi(2)).sqrt() < g.h * 0.09;
                            let on_record = ((x - g.cx).powi(2) + (y - g.cy).powi(2)).sqrt() < g.r;
                            if near_head {
                                grab.set(1);
                                deck.update(|d| d.mode = Arm::Held);
                            } else if on_record {
                                grab.set(2);
                                let a = pointer_angle(&g, x, y);
                                let target = untracked(player::position) as f64;
                                deck.update(|d| d.hand = Some(Hand { angle: a, at: e.timestamp, speed: 0.0, target, seek_at: 0.0 }));
                            } else {
                                grab.set(0);
                            }
                        })
                        .on_responder_move(move |e: &ResponderEvent| {
                            let g = geo.get_untracked();
                            let (x, y) = (e.location.x.0, e.location.y.0);
                            match grab.get_untracked() {
                                1 => {
                                    let a = (y - g.py).atan2(x - g.px);
                                    // Between its rest and the label.
                                    let inner = g.angle_for(g.r * 0.4);
                                    let (lo, hi) = (g.rest().min(inner), g.rest().max(inner));
                                    deck.update(|d| d.arm = a.clamp(lo, hi));
                                }
                                2 => {
                                    let a = pointer_angle(&g, x, y);
                                    deck.update(|d| {
                                        if let Some(h) = d.hand.as_mut() {
                                            let mut da = a - h.angle;
                                            if da > PI {
                                                da -= PI * 2.0;
                                            } else if da < -PI {
                                                da += PI * 2.0;
                                            }
                                            let dt = ((e.timestamp - h.at) / 1000.0).max(0.004) as f32;
                                            // The record follows the hand exactly; the sound,
                                            // its speed (smoothed a little).
                                            let speed = (da / dt / SPIN).clamp(-6.0, 6.0);
                                            h.speed = h.speed * 0.4 + speed * 0.6;
                                            h.angle = a;
                                            h.at = e.timestamp;
                                            // A turn of the record is 1.8 s of sound.
                                            h.target += (da / SPIN) as f64 * 1000.0;
                                            d.angle += da - SPIN * h.speed * 0.016;
                                        }
                                    });
                                }
                                _ => {}
                            }
                        })
                        .on_responder_release(move |_: &ResponderEvent| release(deck, geo, grab))
                        .on_responder_terminate(move |_: &ResponderEvent| release(deck, geo, grab)),
                )
                .child(dynamic(move || {
                    let g = geo.get();
                    if g.w <= 0.0 {
                        return view().into_element();
                    }
                    untracked(move || controls(g, deck, caps).into_element())
                })),
        )
}

/// What the deck cannot do with what plays: an alert for a station (the
/// record does not move a live stream: nothing to pull back or run ahead
/// to), a note for a source it only speeds up.
fn notice(caps: Memo<deck::Caps>) -> impl IntoElement {
    let max_w = move || px((window().width.0 * 0.4).clamp(220.0, 380.0));
    view()
        .flex_shrink(1.0)
        .child(when(player::is_live, move || {
            view()
                .max_w(max_w)
                .flex_row()
                .items_start()
                .gap(px(10.0))
                .px(px(12.0))
                .py(px(10.0))
                .rounded(move || tokens::radius_sm())
                .bg(move || tokens::card())
                .border_1()
                .border_color(move || tokens::border())
                .role(AccessibilityRole::Alert)
                .bind_motion(&motion::entering(motion::rise(6.0, motion::BASE, 0.0)))
                .child(icon(Icon::Radio, 16.0).text_color(move || tokens::foreground()).mt(px(1.0)))
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .gap(px(2.0))
                        .child(text(t!("dj.radio_title")).text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD))
                        .child(text(t!("dj.radio_body")).text_size(px(11.5)).text_color(move || tokens::muted_foreground())),
                )
        }))
        .child(when(move || player::current().is_some() && !player::is_live() && !caps.get().effects, move || {
            view()
                .max_w(max_w)
                .flex_row()
                .items_start()
                .gap(px(6.0))
                .pb(px(2.0))
                .child(icon(Icon::Info, 13.0).text_color(move || tokens::muted_foreground()).mt(px(2.0)))
                .child(text(t!("dj.limited")).flex_1().min_w(px(0.0)).text_size(px(11.5)).text_color(move || tokens::muted_foreground()))
        }))
}

/// A hand let go: the arm drops where it is (or goes back to its rest);
/// the record goes back to the motor.
fn release(deck: Signal<Deck>, geo: Memo<Geo>, grab: Signal<u8>) {
    let g = geo.get_untracked();
    match grab.get_untracked() {
        1 => {
            let (nx, ny) = deck.with_untracked(|d| g.needle(d.arm));
            let radius = ((nx - g.cx).powi(2) + (ny - g.cy).powi(2)).sqrt();
            match g.progress_at(radius) {
                Some(progress) => {
                    // The needle drops: play from there, the motor on.
                    if let Some(total) = untracked(player::duration) {
                        player::seek((progress * total as f32) as u64);
                    }
                    deck.update(|d| {
                        d.mode = Arm::Down;
                        d.motor = true;
                    });
                    if untracked(player::status) != Status::Playing {
                        player::resume();
                    }
                }
                None => deck.update(|d| d.mode = Arm::Rest),
            }
        }
        2 => deck.update(|d| {
            if let Some(h) = d.hand.take() {
                d.speed = h.speed;
                // Let go behind where the sound is: it plays on from there.
                if !untracked(deck::caps).backwards && h.target + 120.0 < untracked(player::position) as f64 {
                    player::seek(h.target.max(0.0) as u64);
                }
            }
        }),
        _ => {}
    }
    grab.set(0);
}

/// The deck's buttons, knobs and fader, placed for `g`.
fn controls(g: Geo, deck: Signal<Deck>, caps: Memo<deck::Caps>) -> impl IntoElement {
    let dh = g.h;
    let bw = (dh * 0.2).max(88.0);
    let bh = (dh * 0.085).max(34.0);
    let motor = move || deck.with(|d| d.motor);
    let fast = move || deck.with(|d| d.fast);
    let effects = move || caps.get().effects;
    let knob_size = (dh * 0.12).clamp(44.0, 64.0);
    // Right of the arm: the knobs side by side, the backspin under them,
    // the pitch fader at the edge.
    let col = g.x + dh * 1.38;
    let fader_x = g.x + g.w - dh * 0.13;
    let (fader_top, fader_h) = (g.y + dh * 0.4, dh * 0.46);
    let pitch_frac = move || 0.5 - deck.with(|d| d.pitch) / PITCH / 2.0;
    view()
        .absolute()
        .inset_0()
        .pointer_events(PointerEvents::BoxNone)
        // Start / stop, and the speeds, in the corner as on a real deck.
        .child(
            view()
                .absolute()
                .left(px(g.x + dh * 0.035))
                .top(px(g.y + dh - bh - dh * 0.035))
                .flex_row()
                .gap_2()
                .child(deck_button(t!("dj.start_stop"), motor, bw, bh, move || deck.update(|d| {
                    d.motor = !d.motor;
                    if d.motor && d.mode == Arm::Rest && untracked(player::current).is_some() {
                        d.mode = Arm::Cue;
                    }
                })))
                .child(deck_button("33", move || !fast(), bh, bh, move || deck.update(|d| d.fast = false)))
                .child(deck_button("45", fast, bh, bh, move || deck.update(|d| d.fast = true))),
        )
        // The filter and the echo (for what Anyamp plays itself), and the
        // backspin.
        .child(
            view()
                .absolute()
                .left(px(col - dh * 0.18))
                .w(px(dh * 0.36))
                .top(px(g.y + dh * 0.4))
                .gap_4()
                .items_center()
                .child(view().flex_row().gap_4().justify_center().child(knob(
                    t!("dj.filter"),
                    move || deck.with(|d| d.filter),
                    (-1.0, 1.0),
                    move |v| deck.update(|d| d.filter = if v.abs() < 0.04 { 0.0 } else { v }),
                    |v| if v.abs() < 0.04 { t!("dj.open") } else if v < 0.0 { format!("LP {:.0}%", -v * 100.0) } else { format!("HP {:.0}%", v * 100.0) },
                    effects,
                    knob_size,
                ))
                .child(knob(
                    t!("dj.echo"),
                    move || deck.with(|d| d.echo),
                    (0.0, 1.0),
                    move |v| deck.update(|d| d.echo = if v < 0.03 { 0.0 } else { v }),
                    |v| if v < 0.03 { t!("dj.off") } else { format!("{:.0}%", v * 100.0) },
                    effects,
                    knob_size,
                )))
                .child(deck_button(t!("dj.backspin"), || false, bw, bh, move || {
                    let backwards = untracked(|| caps.get().backwards);
                    deck.update(|d| {
                        d.spin_back = 0.6;
                        d.speed = if backwards { -4.0 } else { 0.0 };
                    });
                    // Where the sound cannot go backwards, it jumps back.
                    if !backwards {
                        player::seek(untracked(player::position).saturating_sub(3000));
                    }
                })),
        )
        // The pitch fader: ±8%, its middle notched.
        .child(
            view()
                .absolute()
                .left(px(fader_x - 24.0))
                .top(px(fader_top - 22.0))
                .w(px(48.0))
                .items_center()
                .gap(px(6.0))
                .child(text(t!("dj.pitch")).number_of_lines(1).text_size(px(10.0)).font_weight(FontWeight::SEMIBOLD).letter_spacing(px(1.0)).text_color(white().opacity(0.6)))
                .child(
                    view()
                        .w(px(36.0))
                        .h(px(fader_h))
                        .items_center()
                        .cursor_pointer()
                        .role(AccessibilityRole::Adjustable)
                        .label(t!("dj.pitch"))
                        .claim_touches(TouchClaim::on_start().ask(|r: &ClaimRequest| r.claim()))
                        .keep_touches(true)
                        // Presses land on the track alone: a location in the
                        // thumb (which moves with the value) would fight it.
                        .pointer_events(PointerEvents::BoxOnly)
                        .on_responder_grant(move |e: &ResponderEvent| set_pitch(deck, e.location.y.0, fader_h))
                        .on_responder_move(move |e: &ResponderEvent| set_pitch(deck, e.location.y.0, fader_h))
                        .opacity(move || if caps.get().speed { 1.0_f32 } else { 0.4 })
                        .child(view().w(px(4.0)).h_full().rounded_full().bg(white().opacity(0.12)))
                        .child(view().absolute().top(px(fader_h / 2.0 - 1.0)).left(px(6.0)).w(px(24.0)).h(px(2.0)).bg(white().opacity(0.25)))
                        .child(
                            view()
                                .absolute()
                                .left(px(2.0))
                                .w(px(32.0))
                                .h(px(18.0))
                                .rounded(px(4.0))
                                .bg_linear_to_b()
                                .gradient_from(move || hsla(0.0, 0.0, 0.85, 1.0))
                                .gradient_to(move || hsla(0.0, 0.0, 0.55, 1.0))
                                .shadow_md()
                                .top(move || px(pitch_frac() * (fader_h - 18.0))),
                        ),
                )
                .child(
                    text(move || format!("{:+.1}%", deck.with(|d| d.pitch) * 100.0))
                        .text_size(px(11.0))
                        
                        .text_color(white().opacity(0.85)),
                ),
        )
}

fn set_pitch(deck: Signal<Deck>, y: f32, h: f32) {
    let frac = (y / h).clamp(0.0, 1.0);
    let mut pitch = (0.5 - frac) * 2.0 * PITCH;
    // A notch at the middle.
    if pitch.abs() < 0.004 {
        pitch = 0.0;
    }
    deck.update(|d| d.pitch = pitch);
}
