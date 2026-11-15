//! The app's motion tokens: durations, curves, distances and the entrances
//! built from them. Reduced motion lands every motion where it ends.

use nsh_core::{
    LayoutAnimation, LayoutCurve, LayoutTransition,
    animation::{KeyframeTiming, MotionChannel},
    prelude::*,
};

/// A hover wash, a color change.
pub const INSTANT: f32 = 120.0;
/// A press, a control's state.
pub const FAST: f32 = 180.0;
/// Moving into place: a selection sliding, a glyph swapping.
pub const BASE: f32 = 240.0;
/// Reveals: a popup or a page opening.
pub const SLOW: f32 = 360.0;
/// A list's wave, a hero entrance.
pub const SLOWER: f32 = 500.0;
/// The gap between rows of a wave, and how many rows wait for it.
pub const STAGGER: f32 = 40.0;
pub const STAGGER_ROWS: usize = 12;

/// Animates the next layout change (the sidebar collapsing, say): frames
/// move to their new places over `duration`, views that appear fade in
/// once the room for them is mostly there, views that go fade out first.
/// Reduced motion lands it at once.
pub fn relayout(duration: f32) {
    if reduce_motion() {
        return;
    }
    let mut appear = LayoutTransition::new(LayoutCurve::EaseOut, FAST);
    appear.delay_ms = duration * 0.5;
    animate_layout(LayoutAnimation {
        create: Some(appear),
        update: Some(LayoutTransition::new(LayoutCurve::EaseInEaseOut, duration)),
        delete: Some(LayoutTransition::new(LayoutCurve::EaseOut, INSTANT)),
    });
}

/// The soft settle presses and entrances end on.
pub fn settle() -> Easing {
    Easing::Bezier(0.22, 1.0, 0.36, 1.0)
}

fn timing(duration: f32, delay: f32) -> KeyframeTiming {
    let mut t = KeyframeTiming::default();
    t.duration_ms = duration;
    t.delay_ms = delay;
    t.easing = settle();
    t.iterations = Some(1);
    t
}

/// Rises `distance` points and fades in.
pub fn rise(distance: f32, duration: f32, delay: f32) -> MotionSpec {
    MotionSpec::new(timing(duration, delay))
        .values(MotionChannel::Opacity, [0.0, 1.0])
        .values(MotionChannel::TranslateY, [distance, 0.0])
}

/// Grows from `scale` and fades in.
pub fn grow(scale: f32, duration: f32, delay: f32) -> MotionSpec {
    MotionSpec::new(timing(duration, delay))
        .values(MotionChannel::Opacity, [0.0, 1.0])
        .values(MotionChannel::Scale, [scale, 1.0])
}

/// Slides in from `distance` points on the x axis and fades in.
pub fn slide_x(distance: f32, duration: f32, delay: f32) -> MotionSpec {
    MotionSpec::new(timing(duration, delay))
        .values(MotionChannel::Opacity, [0.0, 1.0])
        .values(MotionChannel::TranslateX, [distance, 0.0])
}

/// The delay of row `index` of a wave (capped).
pub fn wave_delay(index: usize) -> f32 {
    index.min(STAGGER_ROWS) as f32 * STAGGER
}

/// A motion that plays `spec` as its view comes in, for `.bind_motion(..)`.
pub fn entering(spec: MotionSpec) -> Motion {
    motion().entering(spec)
}
