//! The Theme section of Settings: the presets as cards drawn in their own
//! colors, the user's own theme (an accent, the brand gradient, the
//! surfaces, the corners, a glow, a background image and its opacity) with
//! previews of it in light and in dark,
//! saving it to the user's themes (each with a menu to edit or delete it),
//! and sharing a theme as a line of text. The Appearance setting still
//! picks light or dark within the theme.

use std::rc::Rc;

use nsh_base::{
    ColorChannel, ColorPickerEvent, ColorSpace, PopoverEvent, SliderValue, button as base_button,
    color_area, color_field, color_picker, color_slider, color_swatch, menu, menu_item, popover, slider,
};
use nsh_core::prelude::*;

use crate::{
    settings,
    backdrops,
    themes::{self, Backdrop, CUSTOM, Corners, Look, PRESETS, Palette, Saved},
    ui::{
        button::{Size, Variant, button, icon_button, icon_trigger, trigger},
        controls::{Segment, field, segmented, switch_row, text_field},
        icons::{Icon, icon},
        dialog, motion, root, toast, tokens,
    },
};

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Presets,
    Custom,
}

/// Which appearance a preview draws: the app's, or one of them.
#[derive(Clone, Copy, PartialEq)]
enum Side {
    App,
    Light,
    Dark,
}

fn pick(color: AdaptiveColor, side: Side) -> AdaptiveColor {
    match side {
        Side::App => color,
        Side::Light => color.light.into(),
        Side::Dark => color.dark.into(),
    }
}

/// The user's theme as it is being edited: the saved one, or the theme in
/// use to start from.
fn current_palette() -> Palette {
    settings::get(|s| s.custom_theme.clone()).unwrap_or_else(|| {
        settings::get(|s| themes::palette_of(&s.color_theme, None, &s.saved_themes))
    })
}

/// Uses `palette` as the user's theme and keeps it (an edit: a saved theme
/// it was opened from stays the one Save updates).
fn use_custom(palette: Palette) {
    settings::update(|s| {
        s.custom_theme = Some(palette);
        s.color_theme = CUSTOM.into();
    });
}

/// Starts the user's theme anew from `palette`, opened from saved theme
/// `origin` (which Save then updates) or from nothing saved.
fn start_custom(palette: Palette, origin: Option<String>) {
    settings::update(|s| {
        s.custom_theme = Some(palette);
        s.color_theme = CUSTOM.into();
        s.custom_origin = origin;
    });
}

/// The saved theme the user's own was opened from, if it is still saved.
fn origin() -> Option<Saved> {
    settings::get(|s| {
        let id = s.custom_origin.as_ref()?;
        s.saved_themes.iter().find(|t| &t.id == id).cloned()
    })
}

/// Adds the user's theme to their themes as `name`, and uses it.
fn save_new(name: String, palette: Palette) {
    let fallback = settings::get(|s| t!("themes.default_name", count = s.saved_themes.len() + 1));
    let name = if name.trim().is_empty() { fallback } else { name.trim().to_owned() };
    let theme = Saved::new(name.clone(), palette);
    settings::update(|s| {
        s.color_theme = theme.id.clone();
        s.custom_origin = Some(theme.id.clone());
        s.saved_themes.push(theme);
    });
    toast::success(t!("themes.saved", name = name));
}

/// Writes the user's theme over the saved theme it was opened from.
fn save_changes(palette: Palette) {
    let Some(theme) = origin() else { return };
    settings::update(|s| {
        if let Some(t) = s.saved_themes.iter_mut().find(|t| t.id == theme.id) {
            t.palette = palette;
        }
        s.color_theme = theme.id.clone();
    });
    root::spawn_task(backdrops::prune());
    toast::success(t!("themes.updated", name = theme.name));
}

/// Asks, then deletes saved theme `theme`. In use, its look stays as the
/// user's own theme.
fn confirm_delete(theme: Saved) {
    dialog::confirm(dialog::Confirm {
        title: t!("themes.delete_title", name = theme.name.clone()),
        body: t!("themes.delete_body"),
        action: t!("common.delete"),
        destructive: true,
        on_confirm: std::rc::Rc::new(move || {
            settings::update(|s| {
                s.saved_themes.retain(|t| t.id != theme.id);
                if s.color_theme == theme.id {
                    s.color_theme = CUSTOM.into();
                    s.custom_theme = Some(theme.palette.clone());
                }
                if s.custom_origin.as_deref() == Some(&theme.id) {
                    s.custom_origin = None;
                }
            });
            root::spawn_task(backdrops::prune());
            toast::info(t!("themes.deleted", name = theme.name.clone()));
        }),
    });
}

pub fn section() -> impl IntoElement {
    let tab = signal(if settings::get(|s| s.color_theme == CUSTOM) { Tab::Custom } else { Tab::Presets });
    // What the editor and its previews show: the saved theme, or a color
    // still being dragged.
    let draft = signal(untracked(current_palette));
    let saved = computed(current_palette);
    effect(move || draft.set(saved.get()));
    view()
        .gap_4()
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap_3()
                .child(
                    view()
                        .gap(px(2.0))
                        .flex_1()
                        .min_w(px(220.0))
                        .child(text(t!("themes.title")).text_size(px(14.0)).font_weight(FontWeight::SEMIBOLD))
                        .child(text(t!("themes.help")).text_size(px(12.5)).text_color(move || tokens::muted_foreground())),
                )
                .child(
                    view()
                        .flex_row()
                        .gap_2()
                        .child(button(t!("themes.share"), Some(Icon::Share), Variant::Outline, Size::Sm, share))
                        .child(button(t!("themes.import"), Some(Icon::Download), Variant::Outline, Size::Sm, move || {
                            import(tab)
                        }))
                        .child(button(t!("themes.surprise"), Some(Icon::Sparkles), Variant::Outline, Size::Sm, move || {
                            start_custom(Palette::surprise(), None);
                            tab.set(Tab::Custom);
                        })),
                ),
        )
        .child(
            view().flex_row().child(segmented(
                vec![
                    Segment { value: Tab::Presets, label: Box::new(|| t!("themes.gallery")), icon: Some(Icon::Palette) },
                    Segment { value: Tab::Custom, label: Box::new(|| t!("themes.custom")), icon: Some(Icon::Pencil) },
                ],
                move || tab.get(),
                move |v| tab.set(v),
            )),
        )
        .child(dynamic(move || {
            let which = tab.get();
            untracked(move || {
                view()
                    .bind_motion(&motion::entering(motion::rise(6.0, motion::BASE, 0.0)))
                    .child(match which {
                        Tab::Presets => presets(tab).into_element(),
                        Tab::Custom => editor(draft).into_element(),
                    })
                    .into_element()
            })
        }))
}

/// Copies the theme in use as text.
fn share() {
    let code = settings::get(|s| themes::palette_of(&s.color_theme, s.custom_theme.as_ref(), &s.saved_themes).code());
    let has_image = settings::get(|s| {
        themes::palette_of(&s.color_theme, s.custom_theme.as_ref(), &s.saved_themes).backdrop.is_some()
    });
    spawn(async move {
        match set_clipboard_text(code).await {
            ClipboardWrite::Failed => toast::error(t!("themes.copy_failed")),
            _ => toast::success(if has_image { t!("themes.copied_without_image") } else { t!("themes.copied") }),
        }
    });
}

/// Uses the theme whose text is on the clipboard.
fn import(tab: Signal<Tab>) {
    let text = clipboard_text();
    spawn(async move {
        match Palette::from_code(&text.await) {
            Some(palette) => {
                start_custom(palette, None);
                tab.set(Tab::Custom);
                toast::success(t!("themes.imported"));
            }
            None => toast::error(t!("themes.import_none")),
        }
    });
}

/// The user's themes, then the presets.
fn presets(tab: Signal<Tab>) -> impl IntoElement {
    let saved = computed(|| settings::get(|s| s.saved_themes.clone()));
    let heading = |label: String| {
        text(label)
            .text_size(px(11.0))
            .font_weight(FontWeight::SEMIBOLD)
            .letter_spacing(px(0.6))
            .text_color(move || tokens::muted_foreground())
    };
    view()
        .gap_3()
        .child(dynamic(move || {
            let list = saved.get();
            untracked(move || {
                if list.is_empty() {
                    return view().into_element();
                }
                view()
                    .gap_3()
                    .pb_2()
                    .child(heading(t!("themes.yours").to_uppercase()))
                    .child(
                        view()
                            .flex_row()
                            .flex_wrap()
                            .gap_3()
                            .children(list.into_iter().enumerate().map(move |(i, t)| saved_card(t, i, tab))),
                    )
                    .into_element()
            })
        }))
        .child(when(move || !saved.get().is_empty(), move || heading(t!("themes.presets").to_uppercase())))
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .gap_3()
                .children(PRESETS.iter().enumerate().map(move |(i, p)| {
                    let look = Rc::new(themes::look(p.id, None, &[]));
                    theme_card(p.id.to_owned(), p.name.to_owned(), p.blurb(), look, i, move || {
                        icon_button(Icon::Pencil, t!("themes.customize", name = p.name), Variant::Ghost, Size::Sm, move || {
                            start_custom(p.palette(), None);
                            tab.set(Tab::Custom);
                        })
                        .into_element()
                    })
                })),
        )
}

/// A saved theme's card, with its menu: edit, delete.
fn saved_card(theme: Saved, index: usize, tab: Signal<Tab>) -> impl IntoElement {
    let look = Rc::new(themes::derive(&theme.palette));
    let blurb = t!("themes.yours_blurb");
    theme_card(theme.id.clone(), theme.name.clone(), blurb, look, index, move || {
        let (edit, delete) = (theme.clone(), theme.clone());
        menu()
            .offset(px(4.0))
            .popup_style(|s| {
                s.p_1()
                    .min_w(px(160.0))
                    .rounded(px(10.0))
                    .bg(move || tokens::popover())
                    .border_1()
                    .border_color(move || tokens::border())
                    .shadow_xl()
            })
            .popup_starting_style(|s| s.opacity(0.0).scale(0.96).translate_y(px(-4.0)))
            .popup_ending_style(|s| s.opacity(0.0).scale(0.98))
            .trigger(icon_trigger(Icon::More, t!("themes.options", name = theme.name.clone()), Variant::Ghost, Size::Sm))
            .child(menu_row(t!("themes.edit"), Icon::Pencil, false, move || {
                start_custom(edit.palette.clone(), Some(edit.id.clone()));
                tab.set(Tab::Custom);
            }))
            .child(menu_row(t!("common.delete"), Icon::Trash, true, move || confirm_delete(delete.clone())))
            .into_element()
    })
}

fn menu_row(label: String, which: Icon, danger: bool, on_select: impl Fn() + 'static) -> impl IntoElement {
    menu_item()
        .on_select(on_select)
        .flex_row()
        .items_center()
        .gap_2()
        .h(px(32.0))
        .px_2()
        .rounded(px(6.0))
        .cursor_pointer()
        .text_color(move || if danger { tokens::destructive() } else { tokens::foreground() })
        .hover(|s| s.bg(move || tokens::hover()))
        .focus(|s| s.bg(move || tokens::hover()))
        .child(icon(which, 14.0))
        .child(text(label).text_size(px(13.0)).font_weight(FontWeight::MEDIUM))
}

/// A theme as a card drawn in its own colors; a press uses it. `trailing`
/// is its action (customize, or a saved theme's menu).
fn theme_card(
    id: String,
    name: String,
    blurb: String,
    look: Rc<Look>,
    index: usize,
    trailing: impl FnOnce() -> AnyElement,
) -> impl IntoElement {
    let active = {
        let id = id.clone();
        move || settings::get(|s| s.color_theme == id)
    };
    let card = base_button()
        .flex_1()
        .min_w(px(220.0))
        .max_w(px(320.0))
        .p_2()
        .gap_2()
        .rounded(move || tokens::radius_lg())
        .bg(move || tokens::card())
        .border_1()
        .border_color(move || tokens::border())
        .cursor_pointer()
        .transition_all()
        .duration(motion::FAST)
        .hover(|s| s.border_color(move || tokens::ring()))
        .focus_visible(|s| s.outline(px(2.0)).outline_offset(px(2.0)).outline_color(move || tokens::ring()))
        .style_when(active.clone(), |s| s.border_color(move || tokens::primary()).ring(px(1.0)).ring_color(move || tokens::primary()))
        .selected(active.clone());
    let card = if reduce_motion() { card } else { card.active(|s| s.scale(0.98)) };
    card.accessibility_label(name.clone())
        .on_press(move || settings::update(|s| s.color_theme = id.clone()))
        .bind_motion(&motion::entering(motion::rise(8.0, motion::SLOW, motion::wave_delay(index))))
        .child(mini_window(look, Side::App, 86.0))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .px_1()
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .gap(px(1.0))
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .gap(px(6.0))
                                .child(text(name).text_size(px(13.5)).font_weight(FontWeight::SEMIBOLD).number_of_lines(1))
                                .child(when(active, || icon(Icon::Check, 14.0).text_color(move || tokens::primary()))),
                        )
                        .child(text(blurb).text_size(px(12.0)).text_color(move || tokens::muted_foreground()).number_of_lines(1)),
                )
                .child(trailing()),
        )
}

/// The app in miniature, drawn in a look's colors: the sidebar, a page with
/// a card and the play button's gradient, the player bar.
fn mini_window(look: Rc<Look>, side: Side, height: f32) -> View {
    let c = {
        let look = look.clone();
        move |name: &str| pick(look.color(name), side)
    };
    // The look's corners, scaled to the miniature.
    let [_, sm, lg, _] = look.radii;
    let (sm, lg) = (sm * 0.5, lg * 0.45);
    let bar = |w: f32, color: AdaptiveColor| view().w(px(w)).h(px(4.0)).rounded_full().bg(color);
    let backdrop = look.backdrop.clone();
    let has_backdrop = backdrop.is_some();
    view()
        .h(px(height))
        .flex_row()
        .rounded(px(lg.max(3.0)))
        .overflow_hidden()
        .border_1()
        .border_color(c("border"))
        .bg(c("background"))
        // The theme's picture, as the app draws it: under everything, the
        // sidebar letting it through faintly.
        .child(backdrop.map(|b| {
            dynamic(move || match backdrops::picture(&b.image) {
                Some(src) => image(src)
                    .absolute()
                    .inset_0()
                    .object_fit(ResizeMode::Cover)
                    .opacity(b.opacity)
                    .into_element(),
                None => view().into_element(),
            })
        }))
        .child(
            view()
                .w(px(46.0))
                .bg(if has_backdrop { c("sidebar").opacity(0.82) } else { c("sidebar") })
                .border_r_1()
                .border_color(c("sidebar-border"))
                .px(px(5.0))
                .pt(px(10.0))
                .gap(px(4.0))
                .child(view().h(px(9.0)).rounded(px(sm)).bg(c("accent")).px(px(4.0)).justify_center().child(bar(18.0, c("accent-foreground").opacity(0.8))))
                .child(view().h(px(9.0)).px(px(4.0)).justify_center().child(bar(22.0, c("sidebar-foreground").opacity(0.35))))
                .child(view().h(px(9.0)).px(px(4.0)).justify_center().child(bar(14.0, c("sidebar-foreground").opacity(0.35)))),
        )
        .child(
            view()
                .flex_1()
                .child(
                    view()
                        .flex_1()
                        .p(px(8.0))
                        .gap(px(6.0))
                        .child(when(move || look.glow, {
                            let glow = c("brand-from");
                            move || {
                                view()
                                    .absolute()
                                    .top(px(0.0))
                                    .left(px(0.0))
                                    .right(px(0.0))
                                    .h(px(40.0))
                                    .bg_linear_to_b()
                                    .gradient_from(glow.opacity(0.28))
                                    .gradient_to(glow.opacity(0.0))
                            }
                        }))
                        .child(bar(44.0, c("foreground").opacity(0.85)))
                        .child(
                            view()
                                .flex_row()
                                .items_center()
                                .gap(px(6.0))
                                .p(px(5.0))
                                .rounded(px(sm.max(2.0)))
                                .bg(c("card"))
                                .border_1()
                                .border_color(c("border"))
                                .child(
                                    view()
                                        .size(px(16.0))
                                        .rounded_full()
                                        .bg_linear_to_br()
                                        .gradient_from(c("brand-from"))
                                        .gradient_via(c("brand-via"))
                                        .gradient_to(c("brand-to")),
                                )
                                .child(view().gap(px(3.0)).child(bar(36.0, c("card-foreground").opacity(0.75))).child(bar(24.0, c("muted-foreground").opacity(0.6))))
                                .child(view().flex_1())
                                .child(view().h(px(10.0)).w(px(18.0)).rounded(px(sm.max(2.0))).bg(c("primary"))),
                        ),
                )
                .child(
                    view()
                        .h(px(16.0))
                        .flex_row()
                        .items_center()
                        .gap(px(5.0))
                        .px(px(8.0))
                        .bg(c("player"))
                        .border_t_1()
                        .border_color(c("border"))
                        .child(view().size(px(8.0)).rounded_full().bg(c("primary")))
                        .child(view().flex_1().h(px(3.0)).rounded_full().bg(c("muted")).child(view().w(px(30.0)).h(px(3.0)).rounded_full().bg(c("primary")))),
                ),
        )
}

/// The user's own theme: its seeds on the left, the app in it on the right,
/// light and dark.
fn editor(draft: Signal<Palette>) -> impl IntoElement {
    // A change being dragged shows at once; it is kept when the drag ends.
    let change = move |f: Box<dyn Fn(&mut Palette)>, end: bool| {
        draft.update(|p| f(p));
        let next = draft.get_untracked();
        if end {
            use_custom(next);
        } else {
            settings::update_quietly(|s| {
                s.custom_theme = Some(next);
                s.color_theme = CUSTOM.into();
            });
        }
    };
    let set_accent = move |c: Hsla, end: bool| change(Box::new(move |p| p.accent = c.to_hex()), end);
    let stop = move |i: usize| move |c: Hsla, end: bool| change(Box::new(move |p| p.gradient[i] = c.to_hex()), end);
    let set_surface = move |c: Hsla, end: bool| change(Box::new(move |p| p.surface = c.to_hex()), end);
    view()
        .gap_5()
        // Across the whole editor, above the seeds and the previews.
        .child(save_bar(draft))
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .gap_5()
                .child(
                    view()
                        .flex_1()
                        .min_w(px(300.0))
                        .gap_4()
                        .child(field(
                            t!("themes.accent"),
                            Some(t!("themes.accent_help")),
                            color_chip(t!("themes.accent"), move || draft.with(|p| p.accent()), set_accent, Chip::Wide),
                        ))
                        .child(field(
                            t!("themes.gradient"),
                            Some(t!("themes.gradient_help")),
                            // The gradient itself, its three stops on it.
                            view()
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .h(px(42.0))
                                .px(px(5.0))
                                .rounded_full()
                                .bg_linear_to_r()
                                .gradient_from(move || AdaptiveColor::from(draft.with(|p| p.stop(0))))
                                .gradient_via(move || AdaptiveColor::from(draft.with(|p| p.stop(1))))
                                .gradient_to(move || AdaptiveColor::from(draft.with(|p| p.stop(2))))
                                .border_1()
                                .border_color(move || tokens::border())
                                .child(color_chip(t!("themes.gradient_start"), move || draft.with(|p| p.stop(0)), stop(0), Chip::Stop))
                                .child(color_chip(t!("themes.gradient_middle"), move || draft.with(|p| p.stop(1)), stop(1), Chip::Stop))
                                .child(color_chip(t!("themes.gradient_end"), move || draft.with(|p| p.stop(2)), stop(2), Chip::Stop)),
                        ))
                        .child(field(
                            t!("themes.surfaces"),
                            Some(t!("themes.surfaces_help")),
                            view()
                                .flex_row()
                                .flex_wrap()
                                .items_center()
                                .gap_2()
                                .child(color_chip(t!("themes.surfaces"), move || draft.with(|p| p.surface()), set_surface, Chip::Pill))
                                .child(tint_slider(
                                    move || draft.with(|p| p.tint),
                                    move || draft.with(|p| p.surface()),
                                    move |v, end| change(Box::new(move |p| p.tint = v), end),
                                )),
                        ))
                        .child(field(
                            t!("themes.corners"),
                            None,
                            view().flex_row().child(segmented(
                                vec![
                                    Segment { value: Corners::Sharp, label: Box::new(|| t!("themes.corners_sharp")), icon: None },
                                    Segment { value: Corners::Soft, label: Box::new(|| t!("themes.corners_soft")), icon: None },
                                    Segment { value: Corners::Round, label: Box::new(|| t!("themes.corners_round")), icon: None },
                                ],
                                move || draft.with(|p| p.corners),
                                move |v| change(Box::new(move |p| p.corners = v), true),
                            )),
                        ))
                        .child(switch_row(
                            t!("themes.glow"),
                            Some(t!("themes.glow_help")),
                            move || draft.with(|p| p.glow),
                            move |v| change(Box::new(move |p| p.glow = v), true),
                        ))
                        .child(field(
                            t!("themes.image"),
                            Some(t!("themes.image_help")),
                            backdrop_control(
                                move || draft.with(|p| p.backdrop.clone()),
                                move |o, end| {
                                    change(
                                        Box::new(move |p| {
                                            if let Some(b) = p.backdrop.as_mut() {
                                                b.opacity = o;
                                            }
                                        }),
                                        end,
                                    )
                                },
                                move || {
                                    change(Box::new(|p| p.backdrop = None), true);
                                    root::spawn_task(backdrops::prune());
                                },
                            ),
                        )),
                )
                .child(
                    view()
                        .w(px(300.0))
                        .flex_grow(1.0)
                        .gap_3()
                        .child(dynamic(move || {
                            let look = Rc::new(themes::derive(&draft.get()));
                            untracked(move || {
                                view()
                                    .gap_3()
                                    .child(preview(look.clone(), Side::Light))
                                    .child(preview(look, Side::Dark))
                                    .into_element()
                            })
                        }))
                        .child(
                            view()
                                .flex_row()
                                .gap_2()
                                .child(icon(Icon::Check, 14.0).text_color(move || tokens::success()))
                                .child(text(t!("themes.contrast")).flex_1().text_size(px(12.0)).text_color(move || tokens::muted_foreground())),
                        ),
                )
        )
}

fn preview(look: Rc<Look>, side: Side) -> impl IntoElement {
    let (which, label) = match side {
        Side::Dark => (Icon::Moon, t!("settings.dark")),
        _ => (Icon::Sun, t!("settings.light")),
    };
    view()
        .gap(px(6.0))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .text_color(move || tokens::muted_foreground())
                .child(icon(which, 13.0))
                .child(text(label).text_size(px(12.0)).font_weight(FontWeight::MEDIUM)),
        )
        .child(mini_window(look, side, 112.0))
}

/// Colors a picker offers at a press: the presets' accents and gradients.
fn suggestions() -> Vec<Hsla> {
    let mut out: Vec<Hsla> = Vec::new();
    for p in &PRESETS {
        let palette = p.palette();
        for c in [palette.accent(), palette.stop(0), palette.stop(2)] {
            if !out.iter().any(|o| o.to_hex() == c.to_hex()) {
                out.push(c);
            }
        }
    }
    out.truncate(16);
    out
}

/// How a color opens its picker.
#[derive(Clone, Copy, PartialEq)]
enum Chip {
    /// A pill as wide as a field: its swatch, its hex and a pencil.
    Wide,
    /// The same pill, as wide as its content.
    Pill,
    /// A round handle on a gradient, its swatch alone.
    Stop,
}

/// A color that opens a picker of it. `set` hears each change, `true` when
/// it ends.
fn color_chip(
    label: String,
    get: impl Fn() -> Hsla + Copy + 'static,
    set: impl Fn(Hsla, bool) + Copy + 'static,
    chip: Chip,
) -> impl IntoElement {
    let accessible = label.clone();
    popover()
        .offset(px(6.0))
        .margin(px(8.0))
        .popup_style(|s| {
            s.p_3()
                .w(px(256.0))
                .gap_3()
                .rounded(px(12.0))
                .bg(move || tokens::popover())
                .border_1()
                .border_color(move || tokens::border())
                .shadow_xl()
        })
        .popup_starting_style(|s| s.opacity(0.0).scale(0.96).translate_y(px(-4.0)))
        .popup_ending_style(|s| s.opacity(0.0).scale(0.98))
        .trigger(if chip == Chip::Stop { stop_handle(accessible, get) } else { pill(accessible, get, chip == Chip::Wide) })
        .child(
            color_picker()
                .value(move || Some(get()))
                .on_change(move |e: &ColorPickerEvent| {
                    if let ColorPickerEvent::Change(value, _) = e {
                        set(*value, false);
                    }
                })
                .on_change_end(move |e: &ColorPickerEvent| {
                    if let ColorPickerEvent::ChangeEnd(value, _) = e {
                        set(*value, true);
                    }
                })
                .child(
                    view()
                        .gap_3()
                        .child(text(label.clone()).text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD))
                        .child(
                            color_area()
                                .accessibility_label(t!("themes.picker_area"))
                                .h(px(150.0))
                                .panel_style(|s| s.rounded(px(8.0)))
                                .thumb_style(|s| {
                                    s.size(px(16.0))
                                        .rounded_full()
                                        .border_2()
                                        .border_color(rgb(0xffffff))
                                        .shadow_md()
                                })
                                .thumb_class("focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring"),
                        )
                        .child(
                            color_slider()
                                .color_space(ColorSpace::Hsb)
                                .channel(ColorChannel::Hue)
                                .accessibility_label(t!("themes.picker_hue"))
                                .h(px(18.0))
                                .justify_center()
                                .track_style(|s| s.h(px(12.0)).rounded_full())
                                .fill_thumb(true)
                                .thumb_style(|s| {
                                    s.size(px(18.0))
                                        .rounded_full()
                                        .border_2()
                                        .border_color(rgb(0xffffff))
                                        .shadow_md()
                                })
                                .thumb_class("focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring"),
                        )
                        .child(
                            color_field()
                                .accessibility_label(t!("themes.picker_hex"))
                                .h(px(32.0))
                                .px_3()
                                .rounded(px(8.0))
                                .bg(move || tokens::background())
                                .border_1()
                                .border_color(move || tokens::input())
                                .focus(|s| s.border_color(move || tokens::ring()))
                                .text_size(px(13.0))
                                .text_color(move || tokens::foreground()),
                        )
                        .child(view().flex_row().flex_wrap().gap(px(6.0)).children(suggestions().into_iter().map(|c| {
                            color_swatch()
                                .color(Some(c))
                                .size(px(22.0))
                                .rounded_full()
                                .border_1()
                                .border_color(move || tokens::foreground().opacity(0.12))
                                .cursor_pointer()
                                .hover(|s| s.scale(1.12))
                                .transition_transform()
                                .duration(motion::FAST)
                                .selected_style(|s| s.border_2().border_color(move || tokens::foreground()))
                                .focus_visible(|s| s.outline(px(2.0)).outline_offset(px(1.0)).outline_color(move || tokens::ring()))
                        }))),
                ),
        )
}

/// A gradient's stop: a round swatch ringed in white.
fn stop_handle(label: String, get: impl Fn() -> Hsla + Copy + 'static) -> View {
    let handle = view()
        .size(px(30.0))
        .rounded_full()
        .bg(move || AdaptiveColor::from(get()))
        .border_2()
        .border_color(rgb(0xffffff))
        .shadow_md()
        .focusable(true)
        .role(AccessibilityRole::Button)
        .label(label)
        .cursor_pointer()
        .transition_transform()
        .duration(motion::FAST)
        .hover(|s| s.scale(1.1))
        .focus_visible(|s| s.outline(px(2.0)).outline_offset(px(2.0)).outline_color(move || tokens::ring()));
    if reduce_motion() { handle } else { handle.active(|s| s.scale(0.94)) }
}

/// A color as a pill: its swatch, its hex and a pencil.
fn pill(label: String, get: impl Fn() -> Hsla + Copy + 'static, wide: bool) -> View {
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .h(px(36.0))
        .pl(px(5.0))
        .pr(px(12.0))
        .min_w(px(if wide { 220.0 } else { 0.0 }))
        .rounded_full()
        .bg(move || AdaptiveColor::from(get().opacity(0.14)))
        .border_1()
        .border_color(move || tokens::border())
        .focusable(true)
        .role(AccessibilityRole::Button)
        .label(label)
        .cursor_pointer()
        .transition_colors()
        .duration(motion::INSTANT)
        .hover(|s| s.border_color(move || tokens::ring()))
        .focus_visible(|s| s.outline(px(2.0)).outline_offset(px(2.0)).outline_color(move || tokens::ring()))
        .child(
            view()
                .size(px(26.0))
                .rounded_full()
                .bg(move || AdaptiveColor::from(get()))
                .border_1()
                .border_color(move || tokens::foreground().opacity(0.15)),
        )
        // As wide as any hex, its digits even: the pill (and the picker
        // anchored to it) keeps still while the color changes.
        .child(
            text(move || get().to_hex().to_uppercase())
                .w(px(68.0))
                .tabular_nums()
                .text_size(px(13.0))
                .font_weight(FontWeight::MEDIUM)
                .number_of_lines(1),
        )
        .child(when(move || wide, || view().flex_1()))
        .child(icon(Icon::Pencil, 13.0).text_color(move || tokens::muted_foreground()))
}

/// How far the surfaces go to their color: a rail from gray to the color,
/// the amount beside it. `set` hears each change, `true` when it ends.
fn tint_slider(
    value: impl Fn() -> f32 + Copy + 'static,
    color: impl Fn() -> Hsla + Copy + 'static,
    set: impl Fn(f32, bool) + Copy + 'static,
) -> impl IntoElement {
    let read = |v: &SliderValue| match v {
        SliderValue::Single(v) | SliderValue::Range(_, v) => (*v / 100.0) as f32,
    };
    view()
        .flex_row()
        .items_center()
        .gap_3()
        .flex_1()
        .min_w(px(200.0))
        .child(
            slider()
                .flex_1()
                .value(move || Some(SliderValue::Single((value() * 100.0).round() as f64)))
                .accessibility_label(t!("themes.tint"))
                .on_change(move |v: &SliderValue| set(read(v), false))
                .on_change_end(move |v: &SliderValue| set(read(v), true))
                .track_style(|s| s.h(px(28.0)).justify_center().cursor_pointer())
                .indicator_style(move |s| {
                    s.h(px(10.0))
                        .rounded_full()
                        .border_1()
                        .border_color(move || tokens::border())
                        .bg_linear_to_r()
                        .gradient_from(rgb(0x8a8a8a))
                        .gradient_to(move || AdaptiveColor::from(color()))
                })
                .range_style(|s| s.opacity(0.0))
                .thumb_style(move |s| {
                    s.size(px(20.0))
                        .rounded_full()
                        .bg(move || AdaptiveColor::from(rgb(0x8a8a8a).into_hsla_mix(color(), value())))
                        .border_2()
                        .border_color(rgb(0xffffff))
                        .shadow_md()
                })
                .thumb_class("focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring"),
        )
        .child(
            text(move || format!("{}%", (value() * 100.0).round() as u32))
                .w(px(40.0))
                .text_right()
                .text_size(px(12.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || tokens::muted_foreground()),
        )
}

/// Asks for a picture and puts it behind the user's theme, at the opacity
/// the one it replaces had.
fn choose_backdrop() {
    root::spawn_task(async {
        let Some(image) = backdrops::choose().await else { return };
        let mut palette = untracked(current_palette);
        let opacity = palette.backdrop.as_ref().map_or(Backdrop::OPACITY, |b| b.opacity);
        palette.backdrop = Some(Backdrop { image, opacity });
        use_custom(palette);
        backdrops::prune().await;
    });
}

/// The theme's background image: a thumbnail of it, a button to choose one
/// (or another) and one to remove it; with one, how strongly it shows.
fn backdrop_control(
    get: impl Fn() -> Option<Backdrop> + Copy + 'static,
    set_opacity: impl Fn(f32, bool) + Copy + 'static,
    remove: impl Fn() + Copy + 'static,
) -> impl IntoElement {
    let has = move || get().is_some();
    let opacity = move || get().map_or(0.0, |b| b.opacity);
    let thumbnail = move || get().and_then(|b| backdrops::picture(&b.image));
    view()
        .gap_3()
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_2()
                .child(
                    view()
                        .w(px(72.0))
                        .h(px(44.0))
                        .rounded(move || tokens::radius_sm())
                        .overflow_hidden()
                        .border_1()
                        .border_color(move || tokens::border())
                        .bg(move || tokens::muted())
                        .items_center()
                        .justify_center()
                        .child(dynamic(move || match thumbnail() {
                            Some(src) => image(src).absolute().inset_0().object_fit(ResizeMode::Cover).into_element(),
                            None => icon(Icon::Image, 18.0).text_color(move || tokens::muted_foreground()).into_element(),
                        })),
                )
                .child(dynamic(move || {
                    let label = if has() { t!("themes.image_change") } else { t!("themes.image_choose") };
                    untracked(move || button(label, Some(Icon::Upload), Variant::Outline, Size::Sm, choose_backdrop).into_element())
                }))
                .child(when(has, move || {
                    icon_button(Icon::Trash, t!("themes.image_remove"), Variant::Ghost, Size::Sm, remove)
                })),
        )
        .child(when(has, move || {
            percent_slider(t!("themes.image_opacity"), opacity, set_opacity)
                .bind_motion(&motion::entering(motion::rise(4.0, motion::BASE, 0.0)))
        }))
}

/// A slider from 0 to 100%, its value beside it.
fn percent_slider(
    label: String,
    value: impl Fn() -> f32 + Copy + 'static,
    set: impl Fn(f32, bool) + Copy + 'static,
) -> View {
    let read = |v: &SliderValue| match v {
        SliderValue::Single(v) | SliderValue::Range(_, v) => (*v / 100.0) as f32,
    };
    view()
        .flex_row()
        .items_center()
        .gap_3()
        .child(text(label.clone()).text_size(px(12.5)).text_color(move || tokens::muted_foreground()))
        .child(
            slider()
                .flex_1()
                .min_w(px(160.0))
                .value(move || Some(SliderValue::Single((value() * 100.0).round() as f64)))
                .accessibility_label(label)
                .on_change(move |v: &SliderValue| set(read(v), false))
                .on_change_end(move |v: &SliderValue| set(read(v), true))
                .track_style(|s| s.h(px(28.0)).justify_center().cursor_pointer())
                .indicator_style(move |s| s.h(px(6.0)).rounded_full().bg(move || tokens::muted()))
                .range_style(move |s| s.h(px(6.0)).rounded_full().bg(move || tokens::primary()))
                .thumb_style(move |s| {
                    s.size(px(18.0))
                        .rounded_full()
                        .bg(rgb(0xffffff))
                        .border_1()
                        .border_color(move || tokens::border())
                        .shadow_md()
                })
                .thumb_class("focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring"),
        )
        .child(
            text(move || format!("{}%", (value() * 100.0).round() as u32))
                .w(px(40.0))
                .text_right()
                .tabular_nums()
                .text_size(px(12.5))
                .font_weight(FontWeight::MEDIUM)
                .text_color(move || tokens::muted_foreground()),
        )
}

trait Mix {
    fn into_hsla_mix(self, to: Hsla, amount: f32) -> Hsla;
}

impl Mix for Rgba {
    /// This gray and `to` mixed as the rail draws them, `amount` of `to`.
    fn into_hsla_mix(self, to: Hsla, amount: f32) -> Hsla {
        to.mix_oklab(Hsla::from(self), amount.clamp(0.0, 1.0))
    }
}

/// Saving the user's theme: to their themes under a name, or over the saved
/// theme it was opened from.
fn save_bar(draft: Signal<Palette>) -> impl IntoElement {
    let editing = computed(origin);
    view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_2()
        .p_3()
        .rounded(move || tokens::radius_sm())
        .bg(move || tokens::accent())
        .child(icon(Icon::Palette, 16.0).text_color(move || tokens::foreground()))
        .child(
            text(move || match editing.get() {
                Some(t) => t!("themes.editing", name = t.name),
                None => t!("themes.unsaved"),
            })
            .flex_1()
            .min_w(px(180.0))
            .text_size(px(13.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(move || tokens::foreground()),
        )
        .child(when(move || editing.get().is_some(), move || {
            button(t!("themes.save_changes"), Some(Icon::Check), Variant::Primary, Size::Sm, move || {
                save_changes(draft.get_untracked())
            })
        }))
        .child(dynamic(move || {
            let as_new = editing.get().is_some();
            untracked(move || save_popover(draft, as_new).into_element())
        }))
}

/// The Save button, asking for the theme's name.
fn save_popover(draft: Signal<Palette>, as_new: bool) -> impl IntoElement {
    let open = signal(false);
    let name = signal(String::new());
    let save = move || {
        // Saving swaps this button for "Save as new", disposing it: its
        // signals are done with before.
        let chosen = name.get_untracked();
        name.set(String::new());
        open.set(false);
        save_new(chosen, draft.get_untracked());
    };
    let label = if as_new { t!("themes.save_as_new") } else { t!("themes.save") };
    popover()
        .open(move || Some(open.get()))
        .on_open_change(move |e: &PopoverEvent| {
            if let PopoverEvent::OpenChange(next, _) = e {
                open.set(*next);
            }
        })
        .offset(px(6.0))
        .margin(px(8.0))
        .popup_style(|s| {
            s.p_3()
                .w(px(280.0))
                .gap_3()
                .rounded(px(12.0))
                .bg(move || tokens::popover())
                .border_1()
                .border_color(move || tokens::border())
                .shadow_xl()
        })
        .popup_starting_style(|s| s.opacity(0.0).scale(0.96).translate_y(px(-4.0)))
        .popup_ending_style(|s| s.opacity(0.0).scale(0.98))
        .trigger(trigger(label, Some(Icon::Plus), if as_new { Variant::Outline } else { Variant::Primary }, Size::Sm))
        .child(
            view()
                .gap_3()
                .child(text(t!("themes.save_title")).text_size(px(13.5)).font_weight(FontWeight::SEMIBOLD))
                .child(text_field(name, t!("themes.name_placeholder"), false, None))
                .child(
                    view()
                        .flex_row()
                        .justify_end()
                        .gap_2()
                        .child(button(t!("common.cancel"), None, Variant::Ghost, Size::Sm, move || open.set(false)))
                        .child(button(t!("themes.save_confirm"), Some(Icon::Check), Variant::Primary, Size::Sm, save)),
                ),
        )
}
