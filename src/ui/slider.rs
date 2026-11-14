//! A horizontal slider for seeking and volume: press anywhere to jump, drag
//! the thumb to scrub. The drag runs natively (an animated value the pan
//! moves), so the thumb follows the pointer in the same frame; the value is
//! committed when the drag ends.

use nsh_core::prelude::*;

use super::{motion, tokens};

/// `value` is 0..1; `on_commit` gets the value the user chose.
pub fn slider(
    value: impl Fn() -> f32 + Copy + 'static,
    label: impl Into<SharedString>,
    on_commit: impl Fn(f32) + Copy + 'static,
) -> View {
    let width = signal(0.0_f32);
    let label: SharedString = label.into();
    view()
        .h(px(20.0))
        .justify_center()
        .flex_1()
        .min_w(px(40.0))
        .on_layout(move |b: &Bounds<Points>| width.set(b.size.width.0.round()))
        .child(dynamic(move || {
            let w = width.get();
            let label = label.clone();
            untracked(move || track(w, value, label, on_commit).into_element())
        }))
}

fn track(w: f32, value: impl Fn() -> f32 + Copy + 'static, label: SharedString, on_commit: impl Fn(f32) + Copy + 'static) -> View {
    let w = w.max(1.0);
    let pos = animated_value(untracked(value) * w);
    let dragging = signal(false);
    // Follows the value while nobody drags.
    effect(move || {
        let v = value().clamp(0.0, 1.0);
        if !dragging.get_untracked() {
            pos.set(v * w);
        }
    });
    let clamped = pos.interpolate(&[0.0, w], &[0.0, w]);
    view()
        .h(px(20.0))
        .justify_center()
        .cursor_pointer()
        .group()
        .role(AccessibilityRole::Adjustable)
        .label(label)
        .on_press(move |e: &PressEvent| on_commit((e.position.x.0 / w).clamp(0.0, 1.0)))
        .pan_values(Some(&pos), None)
        .on_pan_start(move |_: &PanEvent| dragging.set(true))
        .on_pan_end(move |e: &PanEvent| {
            let v = (e.value_x.unwrap_or(0.0) / w).clamp(0.0, 1.0);
            pos.set(v * w);
            dragging.set(false);
            on_commit(v);
        })
        .child(
            view()
                .h(px(4.0))
                .rounded_full()
                .bg(move || tokens::muted())
                .overflow_hidden()
                .child(
                    // The fill: a full-width bar slid left by what is left.
                    view()
                        .h_full()
                        .w(px(w))
                        .rounded_full()
                        .bg_linear_to_r()
                        .gradient_from(move || tokens::brand_from())
                        .gradient_to(move || tokens::brand_to())
                        .bind_translate_x(&clamped.sub(w)),
                ),
        )
        .child(
            view()
                .absolute()
                .left(px(-6.0))
                .size(px(12.0))
                .rounded_full()
                .bg(move || tokens::foreground())
                .shadow_md()
                .bind_translate_x(&clamped)
                .child(
                    view()
                        .size_full()
                        .rounded_full()
                        .opacity(0.0)
                        .transition_opacity()
                        .duration(motion::FAST)
                        .group_hover(|s| s.opacity(1.0)),
                )
                .opacity(0.0)
                .transition_opacity()
                .duration(motion::FAST)
                .group_hover(|s| s.opacity(1.0))
                .style_when(dragging, |s| s.opacity(1.0)),
        )
}
