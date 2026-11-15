//! Playlists: every playlist in one place. Anyamp's own, and for each
//! source that has playlists ([`crate::remote`]) the user's playlists there
//! and the rows it suggests. A source's playlist opens on its own page.

use std::cell::Cell;

use nsh_core::prelude::*;

use super::{home::section, scrolling};
use crate::{
    library,
    model::RemotePlaylist,
    plugins,
    remote::{self, Load},
    shell::{self, Route},
    ui::{
        button::{Size, Variant, button, icon_button},
        controls::{Segment, cover_tile, empty_state, page_header, segmented, spinner},
        icons::Icon,
        tokens,
    },
};

/// The tab Anyamp's own playlists are under.
const ANYAMP: &str = "anyamp";

thread_local! {
    /// The tab shown, kept while the user is elsewhere.
    static TAB: Cell<Option<Signal<SharedString>>> = const { Cell::new(None) };
}

fn tab() -> Signal<SharedString> {
    TAB.with(|t| match t.get() {
        Some(s) => s,
        None => {
            let s = crate::ui::root::run(|| signal(SharedString::from(ANYAMP)));
            t.set(Some(s));
            s
        }
    })
}

/// The line under a source playlist's name: who made it, or its size.
fn subtitle(p: &RemotePlaylist) -> String {
    if !p.owner.is_empty() {
        t!("playlists.by", name = p.owner)
    } else if let Some(n) = p.count {
        crate::ui::counted("playlists.count", n)
    } else {
        String::new()
    }
}

fn open(p: &RemotePlaylist) -> impl Fn() + 'static {
    let (source, id) = (p.source.clone(), p.id.clone());
    move || shell::go(Route::RemotePlaylist(source.clone(), id.clone()))
}

/// Playlists in rows that wrap.
fn grid(lists: Vec<RemotePlaylist>) -> View {
    view().flex_row().flex_wrap().gap_2().children(lists.into_iter().enumerate().map(|(i, p)| {
        let go = open(&p);
        cover_tile(p.name.clone(), subtitle(&p), p.artwork.clone(), i, None, go)
    }))
}

/// Playlists in one row that scrolls sideways.
fn shelf(lists: Vec<RemotePlaylist>) -> impl IntoElement {
    scroll().horizontal().child(view().flex_row().gap_2().children(lists.into_iter().enumerate().map(|(i, p)| {
        let go = open(&p);
        cover_tile(p.name.clone(), subtitle(&p), p.artwork.clone(), i, None, go)
    })))
}

/// A place holding a moment's work.
fn loading() -> AnyElement {
    view().h(px(200.0)).items_center().justify_center().child(spinner(24.0)).into_element()
}

/// What failed, and a way to try again.
fn failed(error: String, retry: impl Fn() + 'static) -> AnyElement {
    view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_3()
        .p_4()
        .rounded(move || tokens::radius_lg())
        .bg(move || tokens::destructive().opacity(0.08))
        .child(text(error).flex_1().min_w(px(200.0)).text_size(px(13.0)).text_color(move || tokens::foreground()))
        .child(button(t!("playlists.retry"), Some(Icon::Refresh), Variant::Secondary, Size::Sm, retry))
        .into_element()
}

/// Anyamp's own playlists.
fn anyamp() -> impl IntoElement {
    let new = || {
        let id = library::create_playlist(&t!("playlists.untitled"));
        shell::go(Route::Playlist(id));
    };
    dynamic(move || {
        let lists = library::playlists();
        untracked(move || {
            if lists.is_empty() {
                // The empty state offers its own button.
                let empty = empty_state(
                    Icon::Playlist,
                    t!("playlists.none_title"),
                    t!("playlists.none_body_anyamp"),
                    Some(button(t!("playlists.new"), Some(Icon::Plus), Variant::Brand, Size::Md, new).into_element()),
                );
                return section(t!("playlists.yours"), None, empty).into_element();
            }
            let grid = view().flex_row().flex_wrap().gap_2().children(lists.into_iter().enumerate().map(|(i, p)| {
                let cover = library::playlist_tracks(&p.id).iter().find_map(|t| t.artwork.clone());
                let line = match p.origin.as_ref().and_then(|o| plugins::by_id(&o.source)) {
                    Some(from) => t!("playlists.from", name = from.name()),
                    None => crate::ui::counted("playlists.count", p.track_ids.len()),
                };
                let id = p.id.clone();
                cover_tile(p.name.clone(), line, cover, i, None, move || shell::go(Route::Playlist(id.clone())))
            }));
            section(t!("playlists.yours"), Some((t!("playlists.new"), Some(Icon::Plus), Box::new(new))), grid).into_element()
        })
    })
}

/// A source's playlists and suggestions.
fn source(id: &'static str) -> impl IntoElement {
    let Some(plugin) = plugins::by_id(id) else { return view().into_element() };
    dynamic(move || {
        if !plugin.ready() {
            return untracked(|| {
                empty_state(
                    Icon::Key,
                    t!("playlists.connect_title", name = plugin.name()),
                    t!("playlists.connect_body", name = plugin.name()),
                    Some(button(t!("search.open_sources"), Some(Icon::Puzzle), Variant::Brand, Size::Md, || shell::go(Route::Sources)).into_element()),
                )
                .into_element()
            });
        }
        let caps = plugin.playlist_caps();
        untracked(move || {
            remote::load(id, false);
            let new = move || remote::create(id, t!("playlists.untitled"));
            view()
                .gap(px(28.0))
                .child(section(
                    t!("playlists.yours_at", name = plugin.name()),
                    caps.create.then(|| (t!("playlists.new"), Some(Icon::Plus), Box::new(new) as Box<dyn Fn()>)),
                    dynamic(move || match remote::mine(id) {
                        Load::Idle | Load::Loading => loading(),
                        Load::Failed(e) => failed(e, move || remote::load(id, true)),
                        Load::Ready(lists) if lists.is_empty() => text(if plugins::status(id).signed_in {
                            t!("playlists.none_at", name = plugin.name())
                        } else {
                            t!("playlists.sign_in_for_yours", name = plugin.name())
                        })
                        .text_size(px(13.0))
                        .text_color(move || tokens::muted_foreground())
                        .into_element(),
                        Load::Ready(lists) => untracked(|| grid(lists).into_element()),
                    }),
                ))
                .child(dynamic(move || match remote::suggested(id) {
                    Load::Idle | Load::Loading => untracked(|| section(t!("playlists.suggested"), None, loading()).into_element()),
                    Load::Failed(e) => untracked(|| section(t!("playlists.suggested"), None, failed(e, move || remote::load(id, true))).into_element()),
                    Load::Ready(shelves) => untracked(move || {
                        view()
                            .gap(px(28.0))
                            .children(shelves.into_iter().map(|s| section(s.title, None, shelf(s.playlists))))
                            .into_element()
                    }),
                }))
                .into_element()
        })
    })
    .into_element()
}

pub fn page() -> impl IntoElement {
    let tab = tab();
    let mut options = vec![Segment { value: SharedString::from(ANYAMP), label: Box::new(|| "Anyamp".to_owned()), icon: Some(Icon::Collection) }];
    for p in remote::sources() {
        options.push(Segment { value: SharedString::from(p.id()), label: Box::new(move || p.name().to_owned()), icon: Some(p.icon()) });
    }
    // With no source that has playlists (the web), only Anyamp's: no tabs.
    let single = options.len() == 1;
    let refresh = move || {
        let current = tab.get_untracked();
        if let Some(p) = plugins::by_id(&current) {
            remote::load(p.id(), true);
        }
    };
    scrolling(
        view()
            .child(page_header(
                t!("nav.playlists"),
                Some(Box::new(|| t!("playlists.subtitle"))),
                vec![
                    when(move || tab.get().as_str() != ANYAMP, move || {
                        icon_button(Icon::Refresh, t!("playlists.refresh"), Variant::Ghost, Size::Md, refresh)
                    })
                    .into_element(),
                ],
            ))
            .child((!single).then(|| view().flex_row().child(segmented(options, move || tab.get(), move |v| tab.set(v)))))
            .child(dynamic(move || {
                let current = if single { SharedString::from(ANYAMP) } else { tab.get() };
                untracked(move || match plugins::by_id(&current) {
                    Some(p) if current.as_str() != ANYAMP => source(p.id()).into_element(),
                    _ => anyamp().into_element(),
                })
            })),
    )
}
