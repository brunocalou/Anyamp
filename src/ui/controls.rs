//! The app's other controls and surfaces: fields, a segmented control, a
//! dropdown, a switch, cards, badges, artwork, empty states and a spinner.

use nsh_base::{SelectEntry, SelectItem, SelectValue, button as base_button, input, select, switch};
use nsh_core::prelude::*;

use super::{
    icons::{Icon, icon},
    motion, tokens,
};

/// A text field. `masked` hides what is typed (secrets).
pub fn text_field(
    value: Signal<String>,
    placeholder: String,
    masked: bool,
    leading: Option<Icon>,
) -> View {
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .h(px(36.0))
        .px_3()
        .rounded(move || tokens::radius_sm())
        .bg(move || tokens::background())
        .border_1()
        .border_color(move || tokens::input())
        .transition_colors()
        .duration(motion::INSTANT)
        .focus_within(|s| s.border_color(move || tokens::ring()))
        .child(leading.map(|i| icon(i, 15.0).text_color(move || tokens::muted_foreground())))
        .child(
            input()
                .value(move || value.get())
                .on_change(move |text: &str| value.set(text.to_owned()))
                // Named for assistive technology (and tests) by its hint.
                .label(placeholder.clone())
                .placeholder(placeholder)
                .placeholder_color(|| color(tokens::muted_foreground()))
                .caret_color(|| color(tokens::primary()))
                .masked(masked)
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(13.5))
                .text_color(move || tokens::foreground()),
        )
}

/// A label, a control and a line of help under it.
pub fn field(label: impl IntoReactive<SharedString>, help: Option<String>, control: impl IntoElement) -> View {
    view()
        .gap(px(6.0))
        .child(text(label).text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD))
        .child(control)
        .child(help.map(|h| text(h).text_size(px(12.0)).text_color(move || tokens::muted_foreground())))
}

/// One option of a [`segmented`] control.
pub struct Segment<T> {
    pub value: T,
    pub label: Box<dyn Fn() -> String>,
    pub icon: Option<Icon>,
}

/// A row of choices with one sliding selection.
pub fn segmented<T: Clone + PartialEq + 'static>(
    options: Vec<Segment<T>>,
    selected: impl Fn() -> T + Copy + 'static,
    on_select: impl Fn(T) + Copy + 'static,
) -> View {
    let count = options.len().max(1) as f32;
    let index = {
        let values: Vec<T> = options.iter().map(|o| o.value.clone()).collect();
        move || values.iter().position(|v| *v == selected()).unwrap_or(0) as f32
    };
    let width = signal(0.0_f32);
    // The widest option's content: every option is at least that wide (and
    // all are as wide as each other), so no label is cut in any language.
    let widest = signal(0.0_f32);
    let slide = animated_value(0.0);
    let placed = stored(false);
    effect(move || {
        let to = index() * width.get() / count;
        // The first placement and reduced motion jump; a change slides.
        if !placed.get() || reduce_motion() {
            slide.set(to);
            placed.replace(width.get() > 0.0);
        } else {
            let _ = slide.timing(to, motion::BASE, motion::settle());
        }
    });
    // Phones: the control spans its row, and a label too long for its
    // share ends in an ellipsis rather than pushing past the screen.
    let phone = move || window().width.0 < 640.0;
    view()
        .flex_row()
        .style_with(move |s| if phone() { s.w_full() } else { s })
        .p(px(3.0))
        .rounded(move || tokens::radius_sm())
        .bg(move || tokens::muted())
        .role(AccessibilityRole::Tablist)
        .on_layout(move |b: &Bounds<Points>| width.set(b.size.width.0 - 6.0))
        .child(
            // The one selection, sliding to the chosen option.
            view()
                .absolute()
                .top(px(3.0))
                .bottom(px(3.0))
                .left(px(3.0))
                .w(move || px(width.get() / count))
                .rounded(move || px(tokens::radius_sm().0 - 2.0))
                .bg(move || tokens::card())
                .shadow_sm()
                .bind_translate_x(&slide),
        )
        .children(options.into_iter().map(move |option| {
            let value = option.value.clone();
            let on = {
                let value = value.clone();
                move || selected() == value
            };
            let label = option.label;
            nsh_base::button()
                .flex_1()
                .min_w(move || px(if phone() { 0.0 } else { widest.get() + 24.0 }))
                .h(px(28.0))
                .px(move || px(if phone() { 6.0 } else { 12.0 }))
                .flex_row()
                .items_center()
                .justify_center()
                .gap(px(6.0))
                .role(AccessibilityRole::Tab)
                .selected(on.clone())
                .cursor_pointer()
                .focus_visible(|s| s.outline(px(2.0)).outline_color(move || tokens::ring()))
                .on_press(move || on_select(value.clone()))
                .text_color({
                    let on = on.clone();
                    move || if on() { tokens::foreground() } else { tokens::muted_foreground() }
                })
                .transition_colors()
                .duration(motion::BASE)
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .style_with(move |s| if phone() { s.flex_shrink(1.0).min_w(px(0.0)) } else { s.flex_shrink_0() })
                        .on_layout(move |b: &Bounds<Points>| {
                            if b.size.width.0 > widest.get_untracked() {
                                widest.set(b.size.width.0);
                            }
                        })
                        .child(option.icon.map(|i| icon(i, 14.0)))
                        .child(text(move || label()).text_size(px(12.5)).font_weight(FontWeight::MEDIUM).number_of_lines(1).flex_shrink(1.0).min_w(px(0.0))),
                )
        }))
}

/// A dropdown: a muted button showing the chosen choice's label, opening
/// the choices (`(value, label)`) with a check by the chosen one. For a
/// choice among more options than a [`segmented`] control holds.
pub fn dropdown(
    choices: Vec<(String, String)>,
    chosen: impl Fn() -> String + Copy + 'static,
    accessibility_label: String,
    on_change: impl Fn(String) + 'static,
) -> impl IntoElement {
    let items: Vec<SelectItem> = choices.iter().map(|(v, l)| SelectItem::new(v.clone(), l.clone())).collect();
    let label = move || {
        let now = chosen();
        choices.iter().find(|(v, _)| *v == now).map(|(_, l)| l.clone()).unwrap_or_default()
    };
    select()
        .items(items)
        .value(move || SelectValue::from(chosen()))
        .accessibility_label(accessibility_label)
        .offset(px(4.0))
        .popup_style(|s| {
            s.p_1()
                .min_w(px(180.0))
                .rounded(px(10.0))
                .bg(move || tokens::popover())
                .border_1()
                .border_color(move || tokens::border())
                .shadow_xl()
        })
        .item_class("focus:bg-accent")
        .item_style(|s| s.h(px(30.0)).px_2().rounded(px(6.0)).flex_row().items_center().cursor_pointer())
        .render_item(move |entry: &SelectEntry| {
            let value = entry.value.clone();
            view()
                .flex_1()
                .flex_row()
                .items_center()
                .justify_between()
                .gap_3()
                .child(text(entry.title.clone()).text_size(px(13.0)).font_weight(FontWeight::MEDIUM))
                .child(when(move || chosen() == value.as_ref(), || icon(Icon::Check, 14.0)))
        })
        .on_change(move |v: &Option<SharedString>| {
            if let Some(v) = v {
                on_change(v.to_string());
            }
        })
        .trigger(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .h(px(32.0))
                .pl_3()
                .pr_2()
                .rounded(move || tokens::radius_sm())
                .bg(move || tokens::muted())
                .cursor_pointer()
                .transition_colors()
                .duration(motion::INSTANT)
                .hover(|s| s.bg(move || tokens::hover()))
                .focus_visible(|s| s.outline(px(2.0)).outline_color(move || tokens::ring()))
                .child(text(label).text_size(px(13.0)).font_weight(FontWeight::MEDIUM).number_of_lines(1))
                .child(icon(Icon::ChevronDown, 14.0).text_color(move || tokens::muted_foreground())),
        )
}

/// A switch with its label and description.
pub fn switch_row(
    label: impl IntoReactive<SharedString>,
    description: Option<String>,
    checked: impl Fn() -> bool + 'static,
    on_change: impl Fn(bool) + 'static,
) -> View {
    view()
        .flex_row()
        .items_center()
        .gap_4()
        .child(
            view()
                .flex_1()
                .gap(px(2.0))
                .child(text(label).text_size(px(13.5)).font_weight(FontWeight::MEDIUM))
                .child(description.map(|d| text(d).text_size(px(12.0)).text_color(move || tokens::muted_foreground()))),
        )
        .child(
            switch()
                .checked(checked)
                .on_change(move |v: &bool| on_change(*v))
                .track_style(|s| {
                    s.w(px(38.0))
                        .h(px(22.0))
                        .p(px(2.0))
                        .rounded_full()
                        .bg(move || tokens::input())
                        .transition_colors()
                        .duration(motion::BASE)
                        .checked(|s| s.bg(move || tokens::primary()))
                })
                .thumb_style(|s| {
                    s.size(px(18.0))
                        .rounded_full()
                        .bg(move || tokens::card())
                        .shadow_sm()
                        .transition_transform()
                        .duration(motion::BASE)
                        .checked(|s| s.translate_x(px(16.0)))
                }),
        )
}

/// A raised surface for a group of content.
pub fn card() -> View {
    view()
        .rounded(move || tokens::radius_lg())
        .bg(move || tokens::card())
        .border_1()
        .border_color(move || tokens::border())
}

/// A small label: a source, a status.
pub fn badge(label: impl IntoReactive<SharedString>, tone: impl Fn() -> AdaptiveColor + Copy + 'static) -> View {
    view()
        .flex_row()
        .items_center()
        .h(px(20.0))
        .px(px(8.0))
        .rounded_full()
        .bg(move || tone().opacity(0.14))
        .child(
            text(label)
                .text_size(px(11.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || tone())
                .number_of_lines(1),
        )
}

/// A cover: the image when there is one, else the brand gradient and a note.
pub fn artwork(url: impl Fn() -> Option<String> + 'static, size: f32, radius: f32) -> View {
    let url = computed(url);
    let url = move || url.get();
    view()
        .size(px(size))
        .flex_shrink_0()
        .rounded(px(radius))
        .overflow_hidden()
        .bg_linear_to_br()
        .gradient_from(move || tokens::brand_from())
        .gradient_to(move || tokens::brand_to())
        .items_center()
        .justify_center()
        .child(icon(Icon::Music, (size * 0.42).max(12.0)).text_color(move || tokens::brand_foreground().opacity(0.85)))
        .child(when(move || url().is_some(), move || {
            image(move || url().unwrap_or_default())
                .absolute()
                .inset_0()
                .object_fit(ResizeMode::Cover)
                .fade_duration(motion::BASE)
        }))
}

/// A cover with a title and a line under it, pressed as one button (a
/// track, an album, a playlist). `overlay` is the round action that rises
/// over the cover on hover (play); `index` staggers its entrance in a row.
pub fn cover_tile(
    title: String,
    subtitle: String,
    cover: Option<String>,
    index: usize,
    overlay: Option<Icon>,
    on_press: impl Fn() + 'static,
) -> nsh_base::ButtonElement {
    base_button()
        .w(px(168.0))
        .p_2()
        .gap_2()
        .rounded(move || tokens::radius_lg())
        .cursor_pointer()
        .group()
        .transition_all()
        .duration(motion::FAST)
        .hover(|s| s.bg(move || tokens::hover()))
        .active(|s| s.scale(0.97))
        .focus_visible(|s| s.outline(px(2.0)).outline_offset(px(2.0)).outline_color(move || tokens::ring()))
        .accessibility_label(title.clone())
        .on_press(move || on_press())
        .bind_motion(&motion::entering(motion::rise(10.0, motion::SLOW, motion::wave_delay(index))))
        .child(
            view().child(artwork(move || cover.clone(), 152.0, 14.0).shadow_md()).child(overlay.map(|which| {
                view()
                    .absolute()
                    .right(px(8.0))
                    .bottom(px(8.0))
                    .size(px(40.0))
                    .rounded_full()
                    .items_center()
                    .justify_center()
                    .bg_linear_to_br()
                    .gradient_from(move || tokens::brand_from())
                    .gradient_to(move || tokens::brand_to())
                    .text_color(move || tokens::brand_foreground())
                    .shadow_lg()
                    .opacity(0.0)
                    .translate_y(px(6.0))
                    .transition_all()
                    .duration(motion::BASE)
                    .group_hover(|s| s.opacity(1.0).translate_y(px(0.0)))
                    .child(icon(which, 18.0))
            })),
        )
        .child(text(title).text_size(px(13.5)).font_weight(FontWeight::SEMIBOLD).number_of_lines(1).px_1())
        .child(text(subtitle).text_size(px(12.0)).number_of_lines(1).px_1().text_color(move || tokens::muted_foreground()))
}

/// What a view shows with nothing in it: an icon, a title, a line and an
/// action.
pub fn empty_state(which: Icon, title: impl IntoReactive<SharedString>, body: impl IntoReactive<SharedString>, action: Option<AnyElement>) -> View {
    view()
        .items_center()
        .justify_center()
        .gap_3()
        .py(px(56.0))
        .px_6()
        .bind_motion(&motion::entering(motion::rise(12.0, motion::SLOW, 0.0)))
        .child(
            view()
                .size(px(64.0))
                .rounded_full()
                .items_center()
                .justify_center()
                .bg(move || tokens::accent())
                .child(icon(which, 28.0).text_color(move || tokens::primary())),
        )
        .child(text(title).text_size(px(17.0)).font_weight(FontWeight::SEMIBOLD).text_center())
        .child(
            text(body)
                .text_size(px(13.0))
                .max_w(px(380.0))
                .text_center()
                .text_color(move || tokens::muted_foreground()),
        )
        .child(action)
}

/// A turning ring, for work that takes a moment.
pub fn spinner(size: f32) -> View {
    let turn = animated_value(0.0);
    if !reduce_motion() {
        Animation::timing(&turn, 360.0, {
            let mut t = Timing::default();
            t.duration_ms = 900.0;
            t.easing = Easing::Linear;
            t
        })
        .looped(None)
        .reset_before_iteration(true)
        .start();
    }
    view()
        .size(px(size))
        .rounded_full()
        .border(px(2.0))
        .border_color(move || tokens::muted())
        .border_t_color(move || tokens::primary())
        .bind_rotate(&turn)
        .label(t!("common.loading"))
}

/// A page's title row: a title, a subtitle and actions on the right.
pub fn page_header(
    title: impl IntoReactive<SharedString>,
    subtitle: Option<Box<dyn Fn() -> String>>,
    actions: Vec<AnyElement>,
) -> View {
    view()
        .flex_row()
        .items_end()
        .justify_between()
        .gap_4()
        .flex_wrap()
        .bind_motion(&motion::entering(motion::rise(8.0, motion::SLOW, 0.0)))
        .child(
            view()
                .gap(px(4.0))
                .min_w(px(0.0))
                .flex_shrink(1.0)
                .child(
                    text(title)
                        .text_size(px(28.0))
                        .font_weight(FontWeight::BOLD)
                        .letter_spacing(px(-0.5))
                        .number_of_lines(1),
                )
                .child(subtitle.map(|s| text(move || s()).text_size(px(13.0)).text_color(move || tokens::muted_foreground()))),
        )
        .child(view().flex_row().items_center().gap_2().children(actions))
}

/// A thin line.
pub fn separator() -> View {
    view().h(px(1.0)).bg(move || tokens::border())
}

/// How much of a list is selected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tri {
    None,
    Some,
    All,
}

/// A checkbox's box: empty, checked, or a dash (some).
fn check_mark(state: impl Fn() -> Tri + Copy + 'static) -> View {
    view()
        .size(px(18.0))
        .rounded(px(5.0))
        .items_center()
        .justify_center()
        .border_1()
        .transition_all()
        .duration(motion::FAST)
        .style_with(move |s| match state() {
            Tri::None => s.border_color(move || tokens::input()).bg(move || tokens::background()),
            _ => s.border_color(move || tokens::primary()).bg(move || tokens::primary()),
        })
        .text_color(move || tokens::primary_foreground())
        .child(super::icons::icon_bound(
            move || if state() == Tri::Some { Icon::Minus } else { Icon::Check },
            13.0,
        )
        .style_with(move |s| if state() == Tri::None { s.opacity(0.0).scale(0.6) } else { s.opacity(1.0).scale(1.0) })
        .transition_all()
        .duration(motion::FAST))
}

/// A checkbox of a row: checked or not.
pub fn check_box(checked: impl Fn() -> bool + Copy + 'static) -> View {
    check_mark(move || if checked() { Tri::All } else { Tri::None })
}

/// A checkbox over a whole list: checked, unchecked, or a dash when some
/// are; a press selects all from unchecked and none otherwise.
pub fn tri_checkbox(state: impl Fn() -> Tri + Copy + 'static, label: impl Into<SharedString>, on_press: impl Fn() + 'static) -> nsh_base::ButtonElement {
    nsh_base::button()
        .p(px(4.0))
        .rounded(px(6.0))
        .role(AccessibilityRole::Checkbox)
        .accessibility_label(label.into())
        .selected(move || state() == Tri::All)
        .cursor_pointer()
        .hover(|s| s.bg(move || tokens::hover()))
        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || tokens::ring()))
        .on_press(move || on_press())
        .child(check_mark(state))
}
