//! Skins: install Winamp skins from files (or by dropping them on the
//! window), choose one, delete one, and pick which player shows.

use nsh_base::button as base_button;
use nsh_core::prelude::*;

use super::scrolling;
use crate::{
    settings::{self, PlayerMode},
    skins,
    ui::{
        button::{Size, Variant, button, icon_button},
        controls::{Segment, badge, card, empty_state, page_header, segmented, spinner},
        icons::{Icon, icon},
        dialog, motion, toast, tokens,
    },
};

fn confirm_delete(id: String, name: String) {
    let title = t!("skins.delete_title", name = name.clone());
    dialog::ask_destructive(title, t!("skins.delete_body"), t!("common.delete"), move || {
        let (id, name) = (id.clone(), name.clone());
        spawn(async move {
            match skins::delete(&id).await {
                Ok(()) => toast::info(t!("skins.deleted", name = name)),
                Err(e) => toast::error(e),
            }
        });
    });
}

fn skin_card(entry: skins::Installed, index: usize) -> impl IntoElement {
    let id = entry.id.clone();
    let active = {
        let id = id.clone();
        move || skins::active_id().is_some_and(|s| s == id)
    };
    let preview_id = id.clone();
    let apply_id = id.clone();
    let apply = move || {
        let id = apply_id.clone();
        spawn(async move {
            match skins::activate(&id).await {
                Ok(()) => {
                    settings::update(|s| s.player_mode = PlayerMode::Winamp);
                    // In front of the app, whatever kind of skin it is.
                    crate::pages::winamp::bring_forward();
                }
                Err(e) => toast::error(e),
            }
        });
    };
    let name = entry.name.clone();
    base_button()
        .w(px(296.0))
        .p_3()
        .gap_3()
        .rounded(move || tokens::radius_lg())
        .bg(move || tokens::card())
        .border_1()
        .border_color(move || tokens::border())
        .cursor_pointer()
        .group()
        .transition_all()
        .duration(motion::FAST)
        .hover(|s| s.border_color(move || tokens::ring()))
        .active(|s| s.scale(0.98))
        .style_when(active.clone(), |s| s.border_2().border_color(move || tokens::primary()))
        .accessibility_label(entry.name.clone())
        .on_press(apply.clone())
        .bind_motion(&motion::entering(motion::rise(10.0, motion::SLOW, motion::wave_delay(index))))
        .child(
            view()
                .w(px(270.0))
                .h(px(114.0))
                .rounded(px(8.0))
                .overflow_hidden()
                .bg(move || tokens::muted())
                .items_center()
                .justify_center()
                .child(dynamic(move || match skins::preview(&preview_id) {
                    // Fitted, not stretched: modern skins come in any shape.
                    Some(Some(src)) => image(src).w(px(270.0)).h(px(114.0)).object_fit(ResizeMode::Contain).into_element(),
                    Some(None) => icon(Icon::Palette, 28.0).text_color(move || tokens::muted_foreground()).into_element(),
                    None => spinner(18.0).into_element(),
                })),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .child(text(entry.name).flex_1().text_size(px(13.5)).font_weight(FontWeight::SEMIBOLD).number_of_lines(1))
                .child(when(active, || badge(t!("skins.active"), move || tokens::primary())))
                .child(icon_button(Icon::Trash, t!("skins.delete"), Variant::Ghost, Size::Sm, move || {
                    confirm_delete(id.clone(), name.clone())
                })),
        )
}

pub fn page() -> impl IntoElement {
    let installed = computed(skins::installed);
    let mode = move || settings::get(|s| s.player_mode);
    let scale = move || (settings::get(|s| s.winamp_scale) * 10.0) as u32;
    scrolling(
        view()
            .child(page_header(
                t!("nav.skins"),
                Some(Box::new(|| t!("skins.subtitle"))),
                vec![
                    when(|| skins::busy(), || spinner(18.0)).into_element(),
                    button(t!("skins.install"), Some(Icon::Upload), Variant::Brand, Size::Md, || {
                        crate::ui::root::spawn_task(skins::install_dialog());
                    })
                    .into_element(),
                ],
            ))
            .child(
                card()
                    .p_5()
                    .gap_4()
                    .child(
                        view()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .gap_4()
                            .child(
                                view()
                                    .gap(px(2.0))
                                    .child(text(t!("skins.player")).text_size(px(14.0)).font_weight(FontWeight::SEMIBOLD))
                                    .child(text(t!("skins.player_help")).text_size(px(12.5)).text_color(move || tokens::muted_foreground())),
                            )
                            .child(segmented(
                                vec![
                                    Segment { value: PlayerMode::Modern, label: Box::new(|| t!("player.modern")), icon: Some(Icon::Sparkles) },
                                    Segment { value: PlayerMode::Winamp, label: Box::new(|| "Winamp".into()), icon: Some(Icon::Bolt) },
                                ],
                                mode,
                                |m| settings::update(|s| s.player_mode = m),
                            )),
                    )
                    .child(
                        view()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .gap_4()
                            .child(text(t!("skins.scale")).text_size(px(14.0)).font_weight(FontWeight::SEMIBOLD))
                            .child(segmented(
                                [10_u32, 15, 20, 30]
                                    .into_iter()
                                    .map(|v| Segment { value: v, label: Box::new(move || format!("{}×", v as f32 / 10.0)), icon: None })
                                    .collect(),
                                scale,
                                |v| settings::update(|s| s.winamp_scale = v as f32 / 10.0),
                            )),
                    ),
            )
            .child(
                view()
                    .flex_row()
                    .gap_3()
                    .items_center()
                    .p_4()
                    .rounded(move || tokens::radius_lg())
                    .border_1()
                    .border_dashed()
                    .border_color(move || tokens::input())
                    .child(icon(Icon::Upload, 18.0).text_color(move || tokens::primary()))
                    .child(
                        text(if cfg!(target_arch = "wasm32") { t!("skins.hint_web") } else { t!("skins.hint_drop") })
                            .flex_1()
                            .text_size(px(12.5))
                            .text_color(move || tokens::muted_foreground()),
                    )
                    .child(folder_buttons()),
            )
            .child(dynamic(move || {
                let list = installed.get();
                untracked(move || {
                    if list.is_empty() {
                        return empty_state(Icon::Palette, t!("skins.empty_title"), t!("skins.empty_body"), None).into_element();
                    }
                    view()
                        .flex_row()
                        .flex_wrap()
                        .gap_4()
                        .children(list.into_iter().enumerate().map(|(i, e)| skin_card(e, i)))
                        .into_element()
                })
            })),
    )
}

/// Opens the skins folder in Finder, and reads it again after the user
/// changed its files there (the desktops).
fn folder_buttons() -> Option<AnyElement> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        Some(
            view()
                .flex_row()
                .gap_2()
                .child(button(t!("skins.reload"), Some(Icon::Refresh), Variant::Ghost, Size::Sm, || {
                    crate::ui::root::spawn_task(skins::reload());
                }))
                .child(button(t!("skins.show_folder"), Some(Icon::Folder), Variant::Ghost, Size::Sm, || {
                    if let Some(dir) = crate::blobs::folder("Skins") {
                        spawn(async move {
                            let _ = open_path(dir).await;
                        });
                    }
                }))
                .into_element(),
        )
    }
    #[cfg(target_arch = "wasm32")]
    {
        None
    }
}
