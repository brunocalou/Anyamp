//! Buttons: one press feedback, one focus ring, one disabled look. Callers
//! choose a variant and a size, never colors.

use nsh_base::button as base_button;
use nsh_core::prelude::*;

use super::{
    icons::{Icon, icon},
    motion, tokens,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Variant {
    /// The brand gradient: the one main action of a view.
    Brand,
    Primary,
    Secondary,
    Ghost,
    Outline,
    Danger,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Size {
    Sm,
    Md,
    Lg,
}

impl Size {
    fn height(self) -> f32 {
        match self {
            Size::Sm => 28.0,
            Size::Md => 34.0,
            Size::Lg => 44.0,
        }
    }
    fn icon(self) -> f32 {
        match self {
            Size::Sm => 14.0,
            Size::Md => 16.0,
            Size::Lg => 20.0,
        }
    }
    fn pad(self) -> f32 {
        match self {
            Size::Sm => 10.0,
            Size::Md => 14.0,
            Size::Lg => 22.0,
        }
    }
}

fn foreground(variant: Variant) -> AdaptiveColor {
    match variant {
        Variant::Brand => tokens::brand_foreground(),
        Variant::Primary => tokens::primary_foreground(),
        Variant::Danger => tokens::destructive(),
        _ => tokens::foreground(),
    }
}

/// The base of every button: shape, focus, press and motion.
fn frame(size: Size, round: bool) -> nsh_base::ButtonElement {
    let b = base_button()
        .h(px(size.height()))
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(6.0))
        .rounded(move || if round { px(999.0) } else { tokens::radius_sm() })
        .transition_all()
        .duration(motion::FAST)
        .ease_bezier(0.22, 1.0, 0.36, 1.0)
        .focus_visible(|s| s.outline(px(2.0)).outline_offset(px(2.0)).outline_color(move || tokens::ring()))
        .disabled_style(|s| s.opacity(0.45))
        .cursor_pointer();
    if reduce_motion() { b } else { b.active(|s| s.scale(0.96)) }
}

/// A variant's button: [`frame`] with its colors.
fn shell(variant: Variant, size: Size, round: bool) -> nsh_base::ButtonElement {
    let b = frame(size, round).text_color(move || foreground(variant));
    match variant {
        Variant::Brand => b
            .bg_linear_to_r()
            .gradient_from(move || tokens::brand_from())
            .gradient_via(move || tokens::brand_via())
            .gradient_to(move || tokens::brand_to())
            .shadow_md()
            .shadow_color(tokens::glow().opacity(0.35))
            .hover(|s| s.opacity(0.92)),
        Variant::Primary => b.bg(move || tokens::primary()).hover(|s| s.opacity(0.9)),
        Variant::Secondary => b
            .bg(move || tokens::secondary())
            .hover(|s| s.bg(move || tokens::accent())),
        Variant::Ghost => b.hover(|s| s.bg(move || tokens::hover())).active(|s| s.bg(move || tokens::pressed())),
        Variant::Outline => b
            .border_1()
            .border_color(move || tokens::border())
            .hover(|s| s.bg(move || tokens::hover())),
        Variant::Danger => b
            .border_1()
            .border_color(move || tokens::destructive().opacity(0.4))
            .hover(|s| s.bg(move || tokens::destructive().opacity(0.1))),
    }
}

/// A button with a label and, optionally, a leading icon.
pub fn button(
    label: impl IntoReactive<SharedString>,
    leading: Option<Icon>,
    variant: Variant,
    size: Size,
    on_press: impl Fn() + 'static,
) -> nsh_base::ButtonElement {
    shell(variant, size, false)
        .px(px(size.pad()))
        .on_press(move || on_press())
        .child(leading.map(|i| icon(i, size.icon())))
        .child(
            text(label)
                .text_size(px(if size == Size::Lg { 15.0 } else { 13.0 }))
                .font_weight(FontWeight::SEMIBOLD)
                .number_of_lines(1),
        )
}

/// A labelled button that stays on or off (a filter such as "Liked songs"):
/// outlined with `off_icon` when off, filled with the primary color and
/// `on_icon` when on, so its state reads at a glance, not only on hover.
/// Screen readers announce it as selected.
pub fn toggle_button(
    label: impl IntoReactive<SharedString>,
    off_icon: Icon,
    on_icon: Icon,
    on: impl Fn() -> bool + Copy + 'static,
    size: Size,
    on_press: impl Fn() + 'static,
) -> nsh_base::ButtonElement {
    frame(size, false)
        .px(px(size.pad()))
        .selected(on)
        .border_1()
        .border_color(move || if on() { tokens::primary() } else { tokens::border() })
        .bg(move || if on() { tokens::primary() } else { tokens::primary().opacity(0.0) })
        .text_color(move || if on() { tokens::primary_foreground() } else { tokens::foreground() })
        .hover(move |s| s.bg(move || if on() { tokens::primary().opacity(0.88) } else { tokens::hover() }))
        .on_press(move || on_press())
        .child(super::icons::icon_bound(move || if on() { on_icon } else { off_icon }, size.icon()))
        .child(
            text(label)
                .text_size(px(if size == Size::Lg { 15.0 } else { 13.0 }))
                .font_weight(FontWeight::SEMIBOLD)
                .number_of_lines(1),
        )
}

/// A square (or round) button showing only an icon; `label` is what screen
/// readers and tooltips say.
pub fn icon_button(
    which: Icon,
    label: impl Into<SharedString>,
    variant: Variant,
    size: Size,
    on_press: impl Fn() + 'static,
) -> nsh_base::ButtonElement {
    shell(variant, size, true)
        .w(px(size.height()))
        .accessibility_label(label.into())
        .on_press(move || on_press())
        .child(icon(which, size.icon()))
}

/// An icon button whose icon and "on" state follow signals (shuffle,
/// repeat, play / pause).
pub fn toggle_icon_button(
    which: impl Fn() -> Icon + 'static,
    on: impl Fn() -> bool + Copy + 'static,
    label: impl Into<SharedString>,
    size: Size,
    on_press: impl Fn() + 'static,
) -> nsh_base::ButtonElement {
    shell(Variant::Ghost, size, true)
        .w(px(size.height()))
        .accessibility_label(label.into())
        .selected(on)
        .on_press(move || on_press())
        .child(super::icons::icon_bound(which, size.icon()).text_color(move || {
            if on() { tokens::primary() } else { tokens::muted_foreground() }
        }))
        .child(
            // A dot under an active toggle, as players mark them.
            view()
                .absolute()
                .bottom(px(1.0))
                .size(px(4.0))
                .rounded_full()
                .bg(move || tokens::primary())
                .transition_all()
                .duration(motion::BASE)
                .style_with(move |s| if on() { s.opacity(1.0).scale(1.0) } else { s.opacity(0.0).scale(0.2) }),
        )
}

/// A button's face with no action of its own: the trigger of a popover or
/// a menu, which opens it on a press.
pub fn trigger(
    label: impl IntoReactive<SharedString>,
    leading: Option<Icon>,
    variant: Variant,
    size: Size,
) -> nsh_base::ButtonElement {
    shell(variant, size, false)
        .px(px(size.pad()))
        .child(leading.map(|i| icon(i, size.icon())))
        .child(
            text(label)
                .text_size(px(if size == Size::Lg { 15.0 } else { 13.0 }))
                .font_weight(FontWeight::SEMIBOLD)
                .number_of_lines(1),
        )
}

/// An icon button's face with no action of its own (a menu's trigger).
pub fn icon_trigger(which: Icon, label: impl Into<SharedString>, variant: Variant, size: Size) -> nsh_base::ButtonElement {
    shell(variant, size, true)
        .w(px(size.height()))
        .accessibility_label(label.into())
        .child(icon(which, size.icon()))
}
