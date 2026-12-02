//! Settings: appearance, the color theme, language, the player, and what
//! Anyamp is.

use nsh_core::{
    element::desktop::{launch_at_login, set_launch_at_login},
    prelude::*,
};

use super::scrolling;
use crate::{
    settings::{self, LANGUAGES, PlayerMode, Theme},
    ui::{
        button::{Size, Variant, button},
        controls::{Segment, card, dropdown, page_header, segmented, separator, switch_row},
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
    // The system's language first, then each language in its own name.
    let mut languages = vec![(String::new(), t!("settings.system"))];
    languages.extend(LANGUAGES.iter().map(|(tag, name)| (tag.to_string(), name.to_string())));
    scrolling(
        view()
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
                        dropdown(languages, language, t!("settings.language"), |v: String| {
                            settings::update(|s| s.language = (!v.is_empty()).then_some(v))
                        }),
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
                    ))
                    // Only the desktops open apps at login.
                    .child(when(|| os().is_desktop(), login_row)),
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
                    .child(
                        view()
                            .flex_row()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .child(text(about_title()).text_size(px(14.0)).font_weight(FontWeight::SEMIBOLD))
                            .child(
                                view()
                                    .flex_row()
                                    .gap_2()
                                    .child(button(t!("settings.website"), Some(Icon::Globe), Variant::Ghost, Size::Sm, || {
                                        spawn(async {
                                            let _ = open_url(WEBSITE).await;
                                        });
                                    }))
                                    .child(crate::updates::available().then(|| {
                                        button(t!("settings.check_updates"), Some(Icon::Refresh), Variant::Outline, Size::Sm, crate::updates::check_now)
                                    })),
                            ),
                    )
                    .child(text(t!("settings.about")).text_size(px(12.5)).text_color(move || tokens::muted_foreground())),
            ),
    )
}

/// Anyamp's website: what it does, downloads, and how to support it.
const WEBSITE: &str = "https://anyamp.brunocalou.com";

/// "Anyamp" and its version, as the app was built (`nsh.json`).
fn about_title() -> String {
    let info = app_info().unwrap_or_default();
    let name = info.name.unwrap_or_else(|| "Anyamp".to_owned());
    match info.version {
        Some(version) => format!("{name} {version}"),
        None => name,
    }
}

/// Whether the system opens the app at login, where it can: read from the
/// system each time the page shows (the user may change it there), set
/// when the user turns it on or off here.
fn login_row() -> impl IntoElement {
    let on = signal(false);
    let known = signal(false);
    spawn(async move {
        on.set(launch_at_login().await);
        known.set(true);
    });
    when(move || known.get(), move || {
        view().gap_5().child(separator()).child(switch_row(
            t!("settings.launch_at_login"),
            Some(t!("settings.launch_at_login_help")),
            move || on.get(),
            move |enabled| {
                on.set(enabled);
                spawn(async move {
                    if set_launch_at_login(enabled).await.is_err() {
                        on.set(!enabled);
                        crate::ui::toast::error(t!("settings.launch_at_login_failed"));
                    }
                });
            },
        ))
    })
}
