//! A playlist: its name (renamed in place), play and shuffle, its tracks,
//! and deleting it.

use nsh_base::alert_dialog;
use nsh_core::prelude::*;

use super::{tracks::{Context, Selection, select_button, track_list}, with_list};
use crate::{
    library, player,
    settings,
    shell::{self, Route},
    ui::{
        button::{Size, Variant, button, icon_button},
        controls::{artwork, empty_state, text_field},
        icons::Icon,
        motion, tokens,
    },
};

pub fn page(id: String) -> impl IntoElement {
    let pid = id.clone();
    let tracks = computed(move || library::playlist_tracks(&pid));
    let pid = id.clone();
    let name = computed(move || library::playlist(&pid).map(|p| p.name).unwrap_or_default());
    let selection = Selection::new(tracks);
    let editing = signal(false);
    let draft = signal(String::new());
    let cover = move || tracks.with(|t| t.iter().find_map(|t| t.artwork.clone()));
    let total_ms = move || tracks.with(|t| t.iter().filter_map(|t| t.duration_ms).sum::<u64>());
    let play = move |shuffle: bool| {
        settings::update(|s| s.shuffle = shuffle);
        let all = tracks.get_untracked();
        let start = if shuffle && !all.is_empty() { (nsh_core::time::unix_ms() as usize) % all.len() } else { 0 };
        player::play_list(all, start);
    };
    let rename_id = stored(id.clone());
    let commit = move || {
        library::rename_playlist(&rename_id.get(), &draft.get_untracked());
        editing.set(false);
    };
    let delete_id = id.clone();
    let delete = move || {
        let id = delete_id.clone();
        let answer = alert_dialog()
            .title(t!("playlists.delete_title", name = name.get_untracked()))
            .description(t!("playlists.delete_body"))
            .cancel("cancel", t!("common.cancel"))
            .destructive("delete", t!("common.delete"))
            .show();
        spawn(async move {
            if answer.await.is_ok_and(|a| a.action.as_deref() == Some("delete")) {
                shell::go(Route::Library);
                library::delete_playlist(&id);
            }
        });
    };
    let header = view()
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
                .child(artwork(cover, 168.0, 20.0)),
        )
        .child(
            view()
                .flex_1()
                .min_w(px(240.0))
                .gap_3()
                .child(
                    text(t!("playlists.kind"))
                        .text_size(px(11.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .letter_spacing(px(1.0))
                        .text_color(move || tokens::muted_foreground()),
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
                                text(move || name.get())
                                    .text_size(px(34.0))
                                    .font_weight(FontWeight::BOLD)
                                    .letter_spacing(px(-0.8))
                                    .number_of_lines(1)
                                    .flex_shrink(1.0),
                            )
                            .child(icon_button(Icon::Pencil, t!("playlists.rename"), Variant::Ghost, Size::Sm, move || {
                                draft.set(name.get_untracked());
                                editing.set(true);
                            }))
                    }),
                )
                .child(
                    text(move || {
                        let n = tracks.with(Vec::len);
                        format!("{} · {}", crate::ui::counted("playlists.count", n), crate::model::format_time(total_ms()))
                    })
                    .text_size(px(13.0))
                    .text_color(move || tokens::muted_foreground()),
                )
                .child(
                    view()
                        .flex_row()
                        .gap_2()
                        .child(button(t!("player.play"), Some(Icon::Play), Variant::Brand, Size::Md, move || play(false)).disabled(move || tracks.with(Vec::is_empty)))
                        .child(button(t!("player.shuffle"), Some(Icon::Shuffle), Variant::Secondary, Size::Md, move || play(true)).disabled(move || tracks.with(Vec::is_empty)))
                        .child(select_button(selection))
                        .child(icon_button(Icon::Trash, t!("playlists.delete"), Variant::Danger, Size::Md, delete)),
                ),
        );
    let pid = id.clone();
    let is_empty = computed(move || tracks.with(Vec::is_empty));
    with_list(
        header,
        dynamic(move || {
            let empty = is_empty.get();
            let pid = pid.clone();
            untracked(move || {
                if empty {
                    empty_state(
                        Icon::Playlist,
                        t!("playlists.empty_title"),
                        t!("playlists.empty_body"),
                        Some(button(t!("nav.search"), Some(Icon::Search), Variant::Secondary, Size::Md, || shell::go(Route::Search)).into_element()),
                    )
                    .into_element()
                } else {
                    track_list(tracks, Context::Playlist(pid), selection).into_element()
                }
            })
        }),
    )
}
