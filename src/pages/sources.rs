//! Sources: each plugin, what it needs (an API key, a client id), signing
//! in and out, and how it plays. Secrets are saved to the platform's secure
//! store as soon as they are saved here.

use nsh_core::prelude::*;

use super::scrolling;
use crate::{
    plugins::{self, AuthKind, ConfigField, Plugin},
    ui::{
        button::{Size, Variant, button},
        controls::{badge, card, field, page_header, text_field},
        icons::{Icon, icon},
        motion, toast, tokens,
    },
};

fn config_field(plugin: &'static dyn Plugin, f: ConfigField) -> impl IntoElement {
    let id = plugin.id();
    let draft = signal(untracked(|| plugins::value(id, f.key)));
    // The value arrives from the secure store after the page opens.
    let loading = computed(move || plugins::status(id).loading);
    effect(move || {
        if !loading.get() {
            draft.set(untracked(|| plugins::value(id, f.key)));
        }
    });
    let saved = move || plugins::status(id).values.get(f.key).cloned().unwrap_or_default();
    let dirty = move || draft.get().trim() != saved();
    let save = move || {
        let value = draft.get_untracked();
        spawn(async move {
            match plugins::set_value(id, f, value).await {
                Ok(()) => toast::success(t!(if f.secret { "sources.saved_secure" } else { "sources.saved" })),
                Err(e) => toast::error(e),
            }
        });
    };
    let help = t!(f.help, redirect = plugins_redirect());
    field(
        t!(f.label),
        Some(help),
        view()
            .flex_row()
            .gap_2()
            .child(text_field(draft, f.placeholder.to_owned(), f.secret, Some(if f.secret { Icon::Key } else { Icon::Info })).flex_1())
            .child(button(t!("common.save"), None, Variant::Primary, Size::Md, save).disabled(move || !dirty())),
    )
}

fn plugins_redirect() -> String {
    crate::plugins::oauth_redirect()
}

fn plugin_card(plugin: &'static dyn Plugin, index: usize) -> impl IntoElement {
    let id = plugin.id();
    let status = computed(move || plugins::status(id));
    let ready = move || {
        let _ = status.get();
        plugin.ready()
    };
    let busy = signal(false);
    let sign_in = move || {
        busy.set(true);
        spawn(async move {
            match plugin.sign_in().await {
                Ok(()) => {
                    if cfg!(not(target_arch = "wasm32")) {
                        toast::success(t!("plugins.signed_in"));
                    }
                }
                Err(e) => toast::error(e),
            }
            busy.set(false);
        });
    };
    let sign_out = move || {
        spawn(async move {
            plugin.sign_out().await;
            toast::info(t!("plugins.signed_out"));
        });
    };
    let tone = move || tokens::source(plugin.color_token());
    card()
        .p_5()
        .gap_4()
        .bind_motion(&motion::entering(motion::rise(10.0, motion::SLOW, motion::wave_delay(index))))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap_3()
                .child(
                    view()
                        .size(px(44.0))
                        .rounded(px(12.0))
                        .items_center()
                        .justify_center()
                        .bg(move || tone().opacity(0.15))
                        .text_color(tone)
                        .child(icon(plugin.icon(), 22.0)),
                )
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .gap(px(2.0))
                        .child(text(if id == "local" { t!("local.name") } else { plugin.name().to_owned() }).text_size(px(16.0)).font_weight(FontWeight::SEMIBOLD))
                        .child(text(t!(plugin.tagline())).text_size(px(12.5)).text_color(move || tokens::muted_foreground())),
                )
                .child(dynamic(move || {
                    let s = status.get();
                    let label = if s.loading {
                        t!("common.loading")
                    } else if ready() {
                        match &s.account {
                            Some(a) => t!("sources.signed_in_as", name = a),
                            None => t!("sources.ready"),
                        }
                    } else {
                        t!("sources.needs_setup")
                    };
                    let ok = ready();
                    untracked(move || badge(label, move || if ok { tokens::success() } else { tokens::warning() }).into_element())
                })),
        )
        .children(plugin.fields().into_iter().map(move |f| config_field(plugin, f)))
        .child(matches!(plugin.auth(), AuthKind::OAuth | AuthKind::WebLogin).then(|| {
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .child(dynamic(move || {
                    let signed_in = status.get().signed_in;
                    untracked(move || {
                        if signed_in {
                            button(t!("plugins.sign_out"), Some(Icon::LogOut), Variant::Outline, Size::Md, sign_out).into_element()
                        } else {
                            button(t!("plugins.sign_in", name = plugin.name()), Some(Icon::LogIn), Variant::Brand, Size::Md, sign_in)
                                .disabled(move || {
                                    // OAuth needs the user's app's client id; a web sign-in needs nothing.
                                    busy.get()
                                        || (plugin.auth() == AuthKind::OAuth
                                            && plugins::status(id).values.get("client_id").is_none_or(|v| v.is_empty()))
                                })
                                .into_element()
                        }
                    })
                }))
                .child(when(busy, move || text(if plugin.auth() == AuthKind::WebLogin { t!("plugins.waiting_window", name = plugin.name()) } else { t!("plugins.waiting_browser") }).text_size(px(12.0)).text_color(move || tokens::muted_foreground())))
        }))
        .child(plugin.playback_note().map(|note| {
            view()
                .flex_row()
                .gap_2()
                .p_3()
                .rounded(move || tokens::radius_sm())
                .bg(move || tokens::muted())
                .child(icon(Icon::Info, 15.0).text_color(move || tokens::muted_foreground()))
                .child(text(t!(note)).flex_1().text_size(px(12.0)).text_color(move || tokens::muted_foreground()))
        }))
}

pub fn page() -> impl IntoElement {
    scrolling(
        view()
            .max_w(px(820.0))
            .child(page_header(t!("nav.sources"), Some(Box::new(|| t!("sources.subtitle"))), vec![]))
            .child(
                view()
                    .flex_row()
                    .gap_2()
                    .items_center()
                    .child(icon(Icon::Key, 15.0).text_color(move || tokens::primary()))
                    .child(text(t!(secure_note())).text_size(px(12.5)).text_color(move || tokens::muted_foreground())),
            )
            .children(plugins::all().into_iter().enumerate().map(|(i, p)| plugin_card(p, i))),
    )
}

fn secure_note() -> &'static str {
    if cfg!(target_arch = "wasm32") {
        "sources.secure_web"
    } else if cfg!(target_os = "macos") {
        "sources.secure_mac"
    } else {
        "sources.secure_other"
    }
}
