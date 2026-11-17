//! Settings: appearance, the color theme, language, the player, and what
//! Anyamp is.

use nsh_core::prelude::*;

use super::scrolling;
use crate::{
    settings::{self, LANGUAGES, PlayerMode, Theme},
    ui::{
        controls::{Segment, card, page_header, segmented, separator},
        icons::Icon,
        tokens,
    },
};

fn row(title: String, help: String, control: impl IntoElement) -> View {
    view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_4()
        .child(
            view()
                .gap(px(2.0))
                .flex_1()
                .min_w(px(220.0))
                .child(text(title).text_size(px(14.0)).font_weight(FontWeight::SEMIBOLD))
                .child(text(help).text_size(px(12.5)).text_color(move || tokens::muted_foreground())),
        )
        .child(control)
}

pub fn page() -> impl IntoElement {
    let theme = move || settings::get(|s| s.theme);
    let language = move || settings::get(|s| s.language.clone().unwrap_or_default());
    let mode = move || settings::get(|s| s.player_mode);
    let mut languages = vec![Segment { value: String::new(), label: Box::new(|| t!("settings.system")), icon: Some(Icon::Globe) }];
    for (tag, name) in LANGUAGES {
        languages.push(Segment { value: tag.to_owned(), label: Box::new(move || name.to_owned()), icon: None });
    }
    scrolling(
        view()
            .max_w(px(820.0))
            .child(page_header(t!("nav.settings"), Some(Box::new(|| t!("settings.subtitle"))), vec![]))
            .child(
                card()
                    .p_5()
                    .gap_5()
                    .child(row(
                        t!("settings.appearance"),
                        t!("settings.appearance_help"),
                        segmented(
                            vec![
                                Segment { value: Theme::System, label: Box::new(|| t!("settings.system")), icon: Some(Icon::Monitor) },
                                Segment { value: Theme::Light, label: Box::new(|| t!("settings.light")), icon: Some(Icon::Sun) },
                                Segment { value: Theme::Dark, label: Box::new(|| t!("settings.dark")), icon: Some(Icon::Moon) },
                            ],
                            theme,
                            |v| settings::update(|s| s.theme = v),
                        ),
                    ))
                    .child(separator())
                    .child(row(
                        t!("settings.language"),
                        t!("settings.language_help"),
                        segmented(languages, language, |v: String| settings::update(|s| s.language = (!v.is_empty()).then_some(v))),
                    ))
                    .child(separator())
                    .child(row(
                        t!("skins.player"),
                        t!("settings.player_help"),
                        segmented(
                            vec![
                                Segment { value: PlayerMode::Modern, label: Box::new(|| t!("player.modern")), icon: Some(Icon::Sparkles) },
                                Segment { value: PlayerMode::Winamp, label: Box::new(|| "Winamp".into()), icon: Some(Icon::Bolt) },
                            ],
                            mode,
                            |m| settings::update(|s| s.player_mode = m),
                        ),
                    )),
            )
            .child(card().p_5().child(super::themes::section()))
            .child(
                card()
                    .p_5()
                    .gap_2()
                    .child(text(t!("settings.shortcuts")).text_size(px(14.0)).font_weight(FontWeight::SEMIBOLD))
                    .children(
                        [
                            ("mod+shift+w", "settings.shortcut_player"),
                            ("mod+k", "settings.shortcut_search"),
                            ("mod+right", "settings.shortcut_next"),
                            ("mod+left", "settings.shortcut_previous"),
                            ("mod+,", "settings.shortcut_settings"),
                        ]
                        .into_iter()
                        .map(|(keys, label)| {
                            view()
                                .flex_row()
                                .justify_between()
                                .py_1()
                                .child(text(t!(label)).text_size(px(13.0)))
                                .child(
                                    text(key_label(keys))
                                        .text_size(px(12.0))
                                        .px_2()
                                        .py(px(2.0))
                                        .rounded(px(6.0))
                                        .bg(move || tokens::muted())
                                        .text_color(move || tokens::muted_foreground()),
                                )
                        }),
                    ),
            )
            .child(
                card()
                    .p_5()
                    .gap_2()
                    .child(text("Anyamp 0.1.0").text_size(px(14.0)).font_weight(FontWeight::SEMIBOLD))
                    .child(text(t!("settings.about")).text_size(px(12.5)).text_color(move || tokens::muted_foreground())),
            ),
    )
}
