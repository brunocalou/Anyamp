//! A playlist at a source: its cover, name and who made it, play and
//! shuffle, import into Anyamp, save it at the source (or take it out),
//! rename or delete it where the source allows, and its tracks, which can
//! be removed when the user can edit it.

use nsh_base::alert_dialog;
use nsh_core::prelude::*;

use super::{tracks::{Context, Selection, select_button, track_list}, with_list};
use crate::{
    library,
    model::{RemotePlaylist, format_time},
    plugins::{self, Plugin},
    remote::{self, Load},
    shell::{self, Route},
    ui::{
        button::{Size, Variant, button, icon_button, toggle_button},
        controls::{artwork, empty_state, spinner, text_field},
        icons::{Icon, icon},
        motion, tokens,
    },
};

pub fn page(source: String, id: String) -> impl IntoElement {
    let Some(plugin) = plugins::by_id(&source) else {
        return with_list(view(), empty_state(Icon::Alert, t!("playlists.not_found"), String::new(), None)).into_element();
    };
    let src = plugin.id();
    remote::open(src, id.clone(), false);
    remote::load(src, false);
    let pid = stored(id.clone());
    let state = computed(move || remote::opened(src, &pid.get()));
    // What is known before it opens (from the list it was picked in).
    let early = remote::known(src, &id).unwrap_or_else(|| RemotePlaylist { source: src.to_owned(), id: id.clone(), ..RemotePlaylist::default() });
    let meta = computed(move || state.with(|s| s.ready().map(|(m, _)| m.clone())).unwrap_or_else(|| early.clone()));
    let tracks = computed(move || state.with(|s| s.ready().map(|(_, t)| t.clone()).unwrap_or_default()));
    let selection = Selection::new(tracks);
    with_list(header(plugin, pid, meta, tracks, selection), body(plugin, pid, state, tracks, selection)).into_element()
}

fn header(plugin: &'static dyn Plugin, pid: Stored<String>, meta: Memo<RemotePlaylist>, tracks: Memo<Vec<Track>>, selection: Selection) -> impl IntoElement {
    let src = plugin.id();
    let caps = plugin.playlist_caps();
    let loaded = move || !tracks.with(Vec::is_empty);
    let editing = signal(false);
    let draft = signal(String::new());
    let commit = move || {
        remote::rename(src, pid.get(), draft.get_untracked());
        editing.set(false);
    };
    let manageable = move || caps.manage && meta.with(|m| m.owned && !m.fixed);
    let followable = move || caps.follow && meta.with(|m| !m.owned && !m.fixed);
    let saved = move || remote::is_saved(src, &pid.get()) || meta.with(|m| m.saved && !m.id.is_empty() && remote::mine(src).ready().is_none());
    let imported = move || library::imported(src, &pid.get());
    let delete = move || {
        let name = meta.with_untracked(|m| m.name.clone());
        let answer = alert_dialog()
            .title(t!("playlists.delete_title", name = name))
            .description(t!("playlists.delete_remote_body", name = plugin.name()))
            .cancel("cancel", t!("common.cancel"))
            .destructive("delete", t!("common.delete"))
            .show();
        spawn(async move {
            if answer.await.is_ok_and(|a| a.action.as_deref() == Some("delete")) {
                remote::delete(src, pid.get());
            }
        });
    };
    let total_ms = move || tracks.with(|t| t.iter().filter_map(|t| t.duration_ms).sum::<u64>());
    let details = move || {
        let m = meta.get();
        let n = tracks.with(Vec::len);
        let mut parts = Vec::new();
        if !m.owner.is_empty() {
            parts.push(t!("playlists.by", name = m.owner));
        }
        if n > 0 {
            parts.push(crate::ui::counted("playlists.count", n));
            let ms = total_ms();
            if ms > 0 {
                parts.push(format_time(ms));
            }
        } else if let Some(c) = m.count {
            parts.push(crate::ui::counted("playlists.count", c));
        }
        parts.join(" · ")
    };
    view()
        .flex_row()
        .flex_wrap()
        .items_end()
        .gap_6()
        .bind_motion(&motion::entering(motion::rise(8.0, motion::SLOW, 0.0)))
        .child(
            view()
                .shadow_xl()
                .shadow_color(tokens::glow().opacity(0.35))
                .rounded(px(20.0))
                .child(artwork(move || meta.with(|m| m.artwork.clone()), 168.0, 20.0)),
        )
        .child(
            view()
                .flex_1()
                .min_w(px(260.0))
                .gap_3()
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(px(6.0))
                        .text_color(move || tokens::source(plugin.color_token()))
                        .child(icon(plugin.icon(), 14.0))
                        .child(
                            text(t!("playlists.kind_at", name = plugin.name()).to_uppercase())
                                .text_size(px(11.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .letter_spacing(px(1.0)),
                        ),
                )
                .child(
                    when(editing, move || {
                        view()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .child(text_field(draft, String::new(), false, None).w(px(320.0)))
                            .child(icon_button(Icon::Check, t!("common.save"), Variant::Primary, Size::Md, commit))
                            .child(icon_button(Icon::Close, t!("common.cancel"), Variant::Ghost, Size::Md, move || editing.set(false)))
                    })
                    .otherwise(move || {
                        view()
                            .flex_row()
                            .items_center()
                            .gap_2()
                            .child(
                                text(move || meta.with(|m| m.name.clone()))
                                    .text_size(px(34.0))
                                    .font_weight(FontWeight::BOLD)
                                    .letter_spacing(px(-0.8))
                                    .number_of_lines(2)
                                    .flex_shrink(1.0),
                            )
                            .child(when(manageable, move || {
                                icon_button(Icon::Pencil, t!("playlists.rename"), Variant::Ghost, Size::Sm, move || {
                                    draft.set(meta.with_untracked(|m| m.name.clone()));
                                    editing.set(true);
                                })
                            }))
                    }),
                )
                .child(when(move || meta.with(|m| !m.description.is_empty()), move || {
                    text(move || meta.with(|m| m.description.clone()))
                        .text_size(px(13.0))
                        .number_of_lines(2)
                        .max_w(px(640.0))
                        .text_color(move || tokens::muted_foreground())
                }))
                .child(text(details).text_size(px(13.0)).text_color(move || tokens::muted_foreground()))
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .child(
                            button(t!("player.play"), Some(Icon::Play), Variant::Brand, Size::Md, move || remote::play(meta.get_untracked(), false))
                                .disabled(move || !loaded()),
                        )
                        .child(
                            button(t!("player.shuffle"), Some(Icon::Shuffle), Variant::Secondary, Size::Md, move || remote::play(meta.get_untracked(), true))
                                .disabled(move || !loaded()),
                        )
                        .child(dynamic(move || match imported() {
                            Some(aid) => untracked(move || {
                                view()
                                    .flex_row()
                                    .gap_2()
                                    .child(button(t!("playlists.open_imported"), Some(Icon::Collection), Variant::Secondary, Size::Md, move || {
                                        shell::go(Route::Playlist(aid.clone()))
                                    }))
                                    .child(
                                        icon_button(Icon::Download, t!("playlists.update_import"), Variant::Ghost, Size::Md, move || remote::import(meta.get_untracked()))
                                            .disabled(move || !loaded()),
                                    )
                                    .into_element()
                            }),
                            None => untracked(move || {
                                button(t!("playlists.import"), Some(Icon::Download), Variant::Secondary, Size::Md, move || remote::import(meta.get_untracked()))
                                    .disabled(move || !loaded())
                                    .into_element()
                            }),
                        }))
                        .child(when(followable, move || {
                            toggle_button(
                                move || if saved() { t!("playlists.saved_label") } else { t!("playlists.save") },
                                Icon::Heart,
                                Icon::HeartFilled,
                                saved,
                                Size::Md,
                                move || remote::follow(meta.get_untracked(), !saved()),
                            )
                        }))
                        .child(select_button(selection))
                        .child(view().flex_1())
                        .child(icon_button(Icon::Refresh, t!("playlists.refresh"), Variant::Ghost, Size::Md, move || remote::open(src, pid.get(), true)))
                        .child(when(manageable, move || icon_button(Icon::Trash, t!("playlists.delete"), Variant::Danger, Size::Md, delete))),
                ),
        )
}

fn body(
    plugin: &'static dyn Plugin,
    pid: Stored<String>,
    state: Memo<Load<remote::Opened>>,
    tracks: Memo<Vec<Track>>,
    selection: Selection,
) -> impl IntoElement {
    let src = plugin.id();
    // Rebuilt when it loads or fails, not on every change to its tracks.
    let phase = computed(move || {
        state.with(|s| match s {
            Load::Idle | Load::Loading => (0, false, String::new()),
            Load::Failed(e) => (1, false, e.clone()),
            Load::Ready((m, t)) => (if t.is_empty() { 2 } else { 3 }, m.editable && plugin.playlist_caps().edit, String::new()),
        })
    });
    dynamic(move || {
        let (phase, editable, error) = phase.get();
        untracked(move || match phase {
            0 => view().h(px(240.0)).items_center().justify_center().child(spinner(28.0)).into_element(),
            1 => empty_state(
                Icon::Alert,
                t!("playlists.open_failed"),
                error,
                Some(button(t!("playlists.retry"), Some(Icon::Refresh), Variant::Secondary, Size::Md, move || remote::open(src, pid.get(), true)).into_element()),
            )
            .into_element(),
            2 => empty_state(
                Icon::Playlist,
                t!("playlists.empty_remote"),
                if editable { t!("playlists.empty_remote_body") } else { String::new() },
                None,
            )
            .into_element(),
            _ => track_list(tracks, Context::Remote { source: src, id: pid.get(), editable }, selection).into_element(),
        })
    })
}

use crate::model::Track;
