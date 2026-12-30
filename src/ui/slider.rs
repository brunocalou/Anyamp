//! A horizontal slider for seeking and volume, NSH's `Slider` in the app's
//! look: press anywhere to jump, drag the thumb to scrub (it follows the
//! pointer in the same frame), or move it by the keyboard and screen
//! readers (arrows a hundredth, Page Up / Down a tenth, Home, End). The
//! value is committed when the change ends.

use nsh_base::{SliderValue, slider as base_slider};
use nsh_core::prelude::*;

use super::{motion, tokens};

/// `value` is 0..1; `on_commit` gets the value the user chose.
pub fn slider(
    value: impl Fn() -> f32 + Copy + 'static,
    label: impl Into<SharedString>,
    on_commit: impl Fn(f32) + Copy + 'static,
) -> impl IntoElement {
    let label: SharedString = label.into();
    // What a held key has moved it to: the value stays the app's until the
    // key comes up (a drag's moves the slider shows by itself).
    let moving = signal(None::<f64>);
    base_slider()
        .flex_1()
        .min_w(px(40.0))
        .min(0.0)
        .max(100.0)
        // Any value: a track's seconds are finer than hundredths.
        .step(0.0)
        .value(move || Some(SliderValue::Single(moving.get().unwrap_or_else(|| f64::from(value().clamp(0.0, 1.0)) * 100.0))))
        .accessibility_label(label)
        .on_change(move |v: &SliderValue| moving.set(Some(v.end())))
        .on_change_end(move |v: &SliderValue| {
            on_commit((v.end() / 100.0) as f32);
            moving.set(None);
        })
        .track_style(|s| s.h(px(20.0)).justify_center().cursor_pointer())
        .indicator_style(|s| s.h(px(4.0)).rounded_full().bg(move || tokens::muted()))
        .range_style(|s| {
            s.rounded_full()
                .bg_linear_to_r()
                .gradient_from(move || tokens::brand_from())
                .gradient_to(move || tokens::brand_to())
        })
        .thumb_style(|s| {
            s.size(px(12.0))
                .rounded_full()
                .bg(move || tokens::foreground())
                .shadow_md()
                .opacity(0.0)
                .transition_opacity()
                .duration(motion::FAST)
                .group_hover(|s| s.opacity(1.0))
        })
        .thumb_class("data-dragging:opacity-100 focus-visible:opacity-100 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring")
}
