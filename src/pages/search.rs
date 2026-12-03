//! Search: one field, every source. Results from a provider can be played,
//! saved to the library or added to a playlist.

use std::time::Duration;

use nsh_core::prelude::*;

use super::{tracks::{Context, Selection, select_button, track_list}, with_list};
use crate::{
    model::Track,
    plugins,
    shell::{self, Route},
    ui::{
        button::{Size, Variant, button, toggle_button},
        controls::{Segment, empty_state, page_header, segmented, spinner, text_field},
        icons::Icon,
        motion, tokens,
    },
};

#[derive(Clone, PartialEq)]
enum Results {
    Idle,
    Loading,
    Done(Vec<Track>),
    Failed(String),
}

/// What the page shows, kept while the user is elsewhere: coming back
/// finds the same source, query and results.
#[derive(Clone, Copy)]
struct State {
    query: Signal<String>,
    source: Signal<SharedString>,
    liked: Signal<bool>,
    results: Signal<Results>,
    /// The (query, source, liked) the results are for.
    searched: Stored<Option<(String, SharedString, bool)>>,
    /// Counts searches: only the newest one's answer shows.
    generation: Stored<u64>,
}

thread_local! {
    static STATE: std::cell::Cell<Option<State>> = const { std::cell::Cell::new(None) };
}

fn state() -> State {
    STATE.with(|c| match c.get() {
        Some(s) => s,
        None => {
            let s = crate::ui::root::run(|| State {
                query: signal(String::new()),
                // Local first: it needs no setup.
                source: signal(SharedString::from("local")),
                liked: signal(false),
                results: signal(Results::Idle),
                searched: stored(None),
                generation: stored(0),
            });
            c.set(Some(s));
            s
        }
    })
}

/// Debug builds' probe (`ANYAMP_PROBE="search-ui:youtube|query"`): searches
/// `query` in `source` as the page does when the user types it.
#[cfg(all(debug_assertions, not(target_arch = "wasm32")))]
pub fn probe(source: &str, query: &str) {
    let s = state();
    s.source.set(SharedString::from(source.to_owned()));
    s.liked.set(false);
    s.query.set(query.to_owned());
}

pub fn page() -> impl IntoElement {
    let State { query, source, liked, results, searched, generation } = state();
    let tracks = computed(move || match results.get() {
        Results::Done(t) => t,
        _ => Vec::new(),
    });
    let selection = Selection::new(tracks);
    // Search as the user types, a moment after they stop; a newer query
    // cancels the last.
    effect(move || {
        let q = query.get().trim().to_owned();
        let source = source.get();
        let liked = liked.get();
        let Some(plugin) = plugins::by_id(&source) else { return };
        // Back on the page: what it showed is still right.
        let key = (q.clone(), source.clone(), liked);
        if &*source != "local" && searched.get().as_ref() == Some(&key) && untracked(|| matches!(results.get(), Results::Done(_) | Results::Loading)) {
            return;
        }
        // Local: the songs on this computer, all of them before anything is
        // typed, filtered as the user types (in memory: no wait). The list
        // follows the folder scan as it finds more.
        if &*source == "local" && !liked && plugins::links::parse(&q).is_none() {
            crate::local_scan::start();
            let found = crate::local_scan::filter(&q);
            searched.replace(Some(key));
            generation.with(|g| *g += 1);
            results.set(Results::Done(found));
            return;
        }
        searched.replace(Some(key));
        // A pasted link names its track: no search, no key (its source's
        // embedded player plays it).
        if !liked && let Some(link) = plugins::links::parse(&q) {
            let mine = generation.with(|g| {
                *g += 1;
                *g
            });
            results.set(Results::Loading);
            crate::ui::root::spawn_task(async move {
                let answer = match plugins::links::resolve(link).await {
                    Ok(track) => Results::Done(vec![track]),
                    Err(e) => Results::Failed(e),
                };
                if generation.get() == mine {
                    results.set(answer);
                }
            });
            return;
        }
        if !untracked(|| plugin.ready()) {
            results.set(Results::Idle);
            return;
        }
        // Searches outlive the page (it may be left mid-search); the
        // newest one's answer is the one shown.
        let mine = generation.with(|g| {
            *g += 1;
            *g
        });
        let current = move || generation.get() == mine;
        if liked {
            results.set(Results::Loading);
            if let Some(load) = plugin.library() {
                crate::ui::root::spawn_task(async move {
                    let answer = match load.await {
                        Ok(t) => Results::Done(t),
                        Err(e) => Results::Failed(e),
                    };
                    if current() {
                        results.set(answer);
                    }
                });
            }
            return;
        }
        if q.is_empty() {
            results.set(Results::Idle);
            return;
        }
        results.set(Results::Loading);
        crate::ui::root::spawn_task(async move {
            timer(Duration::from_millis(350)).await;
            if !current() {
                return;
            }
            let id = plugin.id();
            let answer = match plugin.search(q).await {
                Ok(t) => {
                    log::info!("search {id}: {} results", t.len());
                    Results::Done(t)
                }
                Err(e) => {
                    log::warn!("search {id}: {e}");
                    Results::Failed(e)
                }
            };
            if current() {
                results.set(answer);
            }
        });
    });
    let options = plugins::all()
        .into_iter()
        .map(|p| Segment {
            value: SharedString::from(p.id()),
            label: Box::new(move || if p.id() == "local" { t!("local.short") } else { p.name().to_owned() }),
            icon: Some(p.icon()),
        })
        .collect();
    let has_library = move || plugins::by_id(&source.get()).is_some_and(|p| p.library().is_some());
    let header = view()
        .gap_4()
        .child(page_header(t!("nav.search"), Some(Box::new(|| t!("search.subtitle"))), vec![select_button(selection).into_element()]))
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_3()
                .child(segmented(options, move || source.get(), move |v| {
                    liked.set(false);
                    source.set(v);
                }))
                .child(when(has_library, move || {
                    toggle_button(t!("search.liked"), Icon::Heart, Icon::HeartFilled, move || liked.get(), Size::Md, move || {
                        liked.update(|l| *l = !*l)
                    })
                })),
        )
        .child(text_field(query, t!("search.placeholder"), false, Some(Icon::Search)).max_w(px(560.0)));
    let is_link = computed(move || plugins::links::parse(&query.get()).is_some());
    // The songs on this computer (Local, not a link, not Liked).
    let local = computed(move || &*source.get() == "local" && !liked.get() && !is_link.get());
    // What shows, by kind: the list is made when it first shows, not again
    // with each keystroke or each folder the scan finishes.
    let shown = computed(move || {
        let plugin = plugins::by_id(&source.get());
        let ready = (is_link.get() && !liked.get()) || plugin.is_some_and(|p| p.ready());
        if !ready {
            return Shown::Setup;
        }
        results.with(|r| match r {
            Results::Idle => Shown::Idle,
            Results::Loading => Shown::Loading,
            Results::Failed(e) => Shown::Failed(e.clone()),
            Results::Done(t) if t.is_empty() && local.get() => {
                if crate::local_scan::scanning() {
                    Shown::Scanning
                } else if query.with(|q| q.trim().is_empty()) {
                    Shown::NoLocalMusic
                } else {
                    Shown::None
                }
            }
            Results::Done(t) if t.is_empty() => Shown::None,
            Results::Done(_) => Shown::List,
        })
    });
    with_list(
        header,
        dynamic(move || {
            let kind = shown.get();
            untracked(move || match kind {
                Shown::Setup => {
                    let plugin = plugins::by_id(&source.get_untracked());
                    empty_state(
                        Icon::Key,
                        t!("search.setup_title", name = plugin.map(|p| p.name()).unwrap_or_default()),
                        t!("search.setup_body"),
                        Some(button(t!("search.open_sources"), Some(Icon::Puzzle), Variant::Brand, Size::Md, || shell::go(Route::Sources)).into_element()),
                    )
                    .into_element()
                }
                Shown::Idle => empty_state(Icon::Search, t!("search.idle_title"), t!("search.idle_body"), None).into_element(),
                Shown::Loading => view().items_center().pt(px(64.0)).child(spinner(28.0)).into_element(),
                Shown::Scanning => view()
                    .items_center()
                    .gap_3()
                    .pt(px(64.0))
                    .child(spinner(28.0))
                    .child(text(t!("search.local_scanning")).text_size(px(13.0)).text_color(move || tokens::muted_foreground()))
                    .into_element(),
                Shown::Failed(e) => empty_state(Icon::Alert, t!("search.failed"), e, None).into_element(),
                Shown::NoLocalMusic => empty_state(
                    Icon::Folder,
                    t!("search.local_none_title"),
                    t!("search.local_none_body"),
                    Some(button(t!("library.add_music"), Some(Icon::Plus), Variant::Brand, Size::Md, super::library::import).into_element()),
                )
                .into_element(),
                Shown::None => empty_state(Icon::Search, t!("search.none_title"), t!("search.none_body"), None).into_element(),
                Shown::List => view()
                    .flex_1()
                    .min_h(px(0.0))
                    .child(when(move || local.get(), move || local_status(tracks)))
                    .child(track_list(tracks, Context::Results, selection))
                    .into_element(),
            })
        }),
    )
}

/// What the body shows ([`page`]).
#[derive(Clone, PartialEq)]
enum Shown {
    Setup,
    Idle,
    Loading,
    /// Local, nothing found yet, the folder scan still looking.
    Scanning,
    Failed(String),
    /// Local, the scan done, nothing in the folders or the library.
    NoLocalMusic,
    None,
    List,
}

/// Over the Local list: how many songs, and whether the folders are still
/// being looked through (or a button to look again).
fn local_status(tracks: Memo<Vec<Track>>) -> impl IntoElement {
    let scanning = computed(crate::local_scan::scanning);
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .px_3()
        .pb_2()
        .min_h(px(28.0))
        .child(
            text(move || crate::ui::counted("search.local_count", tracks.with(Vec::len)))
                .text_size(px(12.5))
                .text_color(move || tokens::muted_foreground()),
        )
        .child(when(move || scanning.get(), move || {
            view()
                .flex_row()
                .items_center()
                .gap_2()
                .bind_motion(&motion::entering(motion::rise(4.0, motion::BASE, 0.0)))
                .child(spinner(12.0))
                .child(text(t!("search.local_looking")).text_size(px(12.5)).text_color(move || tokens::muted_foreground()))
        }))
        .child(when(move || !scanning.get() && crate::local_scan::available(), || {
            button(t!("search.local_rescan"), Some(Icon::Refresh), Variant::Ghost, Size::Sm, crate::local_scan::rescan)
        }))
}
