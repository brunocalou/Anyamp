//! Recently played: every play in one timeline, newest first: what Anyamp
//! played and what the sources remember (Spotify's and YouTube's own
//! histories). Filters split it: Anyamp (played here), or one source
//! (played from it, here or in its own apps). Rows select as every list's
//! do, to play, queue, add to a playlist or a new one, save or remove.
//! Above them, the playlists played lately, each once: pressed, one opens;
//! its play button plays it again.

use nsh_core::prelude::*;

use super::{tracks::{Context, Selection, select_button, track_list}, with_list};
use nsh_base::button as base_button;

use crate::{
    history::{self, PlayedList},
    library,
    model::{PlayedFrom, RemotePlaylist},
    player, plugins, settings,
    shell::{self, Route},
    ui::{
        button::{Size, Variant, button, icon_button},
        controls::{Segment, artwork, empty_state, page_header, segmented, text_field},
        icons::{Icon, icon},
        motion, tokens,
    },
};

/// Most playlists the shelf shows.
const SHELF: usize = 12;

/// The filter that shows only what Anyamp played.
const ANYAMP: &str = "anyamp";

pub fn page() -> impl IntoElement {
    // The sources' histories, read again when the page opens (unless read
    // in the last minutes).
    untracked(|| history::sync(false));
    let query = signal(String::new());
    let filter = signal(SharedString::from("all"));
    let tracks = computed(move || {
        let q = query.get().to_lowercase();
        let filter = filter.get();
        history::plays()
            .iter()
            .filter(|p| match filter.as_str() {
                "all" => true,
                ANYAMP => p.in_app,
                source => p.track.source == source,
            })
            .filter(|p| {
                let t = &p.track;
                q.is_empty() || t.title.to_lowercase().contains(&q) || t.artist.to_lowercase().contains(&q) || t.album.to_lowercase().contains(&q)
            })
            .map(history::row)
            .collect::<Vec<_>>()
    });
    let total = computed(|| history::plays().len());
    let empty = computed(move || total.get() == 0);
    let selection = Selection::new(tracks);
    let mut options = vec![
        Segment { value: SharedString::from("all"), label: Box::new(|| t!("library.all")), icon: None },
        Segment { value: SharedString::from(ANYAMP), label: Box::new(|| "Anyamp".to_owned()), icon: Some(Icon::Music) },
    ];
    for p in plugins::all() {
        options.push(Segment {
            value: SharedString::from(p.id()),
            label: Box::new(move || if p.id() == "local" { t!("local.short") } else { p.name().to_owned() }),
            icon: Some(p.icon()),
        });
    }
    let subtitle = move || {
        let n = crate::ui::counted("history.count", total.get());
        if history::syncing() { format!("{n} · {}", t!("history.syncing")) } else { n }
    };
    let clear = move || {
        crate::ui::dialog::ask_destructive(t!("history.clear_title"), t!("history.clear_body"), t!("history.clear"), move || {
            selection.leave();
            history::clear();
        });
    };
    let header = view()
        .gap_4()
        .child(page_header(
            t!("nav.history"),
            Some(Box::new(subtitle)),
            vec![
                select_button(selection).into_element(),
                button(t!("history.refresh"), Some(Icon::Refresh), Variant::Outline, Size::Md, || history::sync(true))
                    .disabled(history::syncing)
                    .into_element(),
                button(t!("history.clear"), Some(Icon::Trash), Variant::Outline, Size::Md, clear).disabled(move || empty.get()).into_element(),
            ],
        ))
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_3()
                .child(text_field(query, t!("history.filter"), false, Some(Icon::Search)).w(px(280.0)))
                .child(segmented(options, move || filter.get(), move |v| filter.set(v))),
        )
        .child(shelf(query, filter));
    with_list(
        header,
        dynamic(move || {
            if empty.get() {
                return untracked(|| empty_state(Icon::History, t!("history.empty_title"), t!("history.empty_body"), None).into_element());
            }
            untracked(move || track_list(tracks, Context::History, selection).into_element())
        }),
    )
}

/// The playlists played lately, as the filters leave them: Anyamp's under
/// All and Anyamp, a source's under its own (all of them played here).
fn shelf(query: Signal<String>, filter: Signal<SharedString>) -> impl IntoElement {
    let lists = computed(move || {
        let q = query.get().to_lowercase();
        let filter = filter.get();
        history::playlists(SHELF)
            .into_iter()
            .filter_map(|mut l| {
                // Anyamp's playlist as it is now: renamed, or gone.
                if let PlayedFrom::Playlist { id, name } = &mut l.origin {
                    *name = library::playlist(id)?.name;
                }
                Some(l)
            })
            .filter(|l| match (filter.as_str(), &l.origin) {
                ("all", _) | (ANYAMP, _) => true,
                (source, PlayedFrom::Remote { source: s, .. }) => s == source,
                _ => false,
            })
            .filter(|l| q.is_empty() || l.origin.name().to_lowercase().contains(&q))
            .collect::<Vec<_>>()
    });
    when(move || lists.with(|l| !l.is_empty()), move || {
        view()
            .gap_2()
            .child(
                text(t!("history.playlists"))
                    .text_size(px(12.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(move || tokens::muted_foreground()),
            )
            .child(dynamic(move || {
                let lists = lists.get();
                untracked(move || {
                    scroll()
                        .horizontal()
                        .child(
                            view()
                                .flex_row()
                                .gap_2()
                                .pb_1()
                                .children(lists.into_iter().enumerate().map(|(i, l)| played_card(l, i))),
                        )
                        .into_element()
                })
            }))
    })
}

/// Opens playlist `from`.
fn open(from: &PlayedFrom) {
    match from {
        PlayedFrom::Playlist { id, .. } => shell::go(Route::Playlist(id.clone())),
        PlayedFrom::Remote { source, id, .. } => shell::go(Route::RemotePlaylist(source.clone(), id.clone())),
    }
}

/// Plays playlist `from` from its start (shuffled as the player is).
fn play(from: &PlayedFrom) {
    match from {
        PlayedFrom::Playlist { id, .. } => {
            let tracks = library::playlist_tracks(id);
            let start = if untracked(player::shuffle) && !tracks.is_empty() { (nsh_core::time::unix_ms() as usize) % tracks.len() } else { 0 };
            player::play_from(tracks, start, Some(from.clone()));
        }
        PlayedFrom::Remote { source, id, name } => {
            let p = RemotePlaylist { source: source.clone(), id: id.clone(), name: name.clone(), ..RemotePlaylist::default() };
            crate::remote::play(p, settings::settings().with_untracked(|s| s.shuffle));
        }
    }
}

/// A playlist played lately: its cover, its name, where it is and when it
/// last played; the one the queue plays now is marked.
fn played_card(list: PlayedList, index: usize) -> impl IntoElement {
    let from = list.origin.clone();
    let key = from.key();
    let playing = computed(move || player::origin().is_some_and(|o| o.key() == key));
    let playing = move || playing.get();
    let place = match &from {
        PlayedFrom::Playlist { .. } => "Anyamp".to_owned(),
        PlayedFrom::Remote { source, .. } => plugins::by_id(source).map_or_else(|| source.clone(), |p| p.name().to_owned()),
    };
    let line = format!("{place} · {}", history::when(&list.last));
    let cover = list.artwork.clone();
    let name = from.name().to_owned();
    let (opened, played) = (from.clone(), from);
    base_button()
        .flex_row()
        .items_center()
        .gap_3()
        .w(px(264.0))
        .p_2()
        .pr_3()
        .rounded(move || tokens::radius_lg())
        .bg(move || tokens::card())
        .border_1()
        .border_color(move || if playing() { tokens::primary() } else { tokens::border() })
        .cursor_pointer()
        .group()
        .transition_all()
        .duration(motion::FAST)
        .hover(|s| s.bg(move || tokens::hover()))
        .active(|s| s.scale(0.98))
        .focus_visible(|s| s.outline(px(2.0)).outline_offset(px(2.0)).outline_color(move || tokens::ring()))
        .accessibility_label(name.clone())
        .on_press(move || open(&opened))
        .bind_motion(&motion::entering(motion::rise(8.0, motion::SLOW, motion::wave_delay(index))))
        .child(artwork(move || cover.clone(), 44.0, 8.0))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .gap(px(2.0))
                .child(text(name.clone()).text_size(px(13.5)).font_weight(FontWeight::SEMIBOLD).number_of_lines(1))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap_1()
                        .text_color(move || if playing() { tokens::primary() } else { tokens::muted_foreground() })
                        .child(when(playing, || icon(Icon::Volume, 12.0)))
                        .child(text(line).text_size(px(12.0)).number_of_lines(1)),
                ),
        )
        .child(icon_button(Icon::Play, t!("history.play_playlist", name = name), Variant::Ghost, Size::Sm, move || play(&played)))
}
