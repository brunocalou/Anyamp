//! The library: every saved track from every source (saved radio stations
//! among them), filtered by text and source, with a button to add local
//! music.

use nsh_core::prelude::*;

use super::{tracks::{Context, Selection, select_button, track_list}, with_list};
use crate::{
    library::{self, Import},
    model::Track,
    plugins, radio,
    ui::{
        button::{Size, Variant, button},
        controls::{Segment, empty_state, page_header, segmented, text_field},
        icons::Icon,
        toast,
    },
};

/// Asks for local songs and adds them.
pub fn import() {
    ask(Import::Files);
}

/// Asks for local folders and adds the songs in them.
#[cfg(not(target_arch = "wasm32"))]
fn import_folders() {
    ask(Import::Folders);
}

fn ask(what: Import) {
    spawn(async move {
        match library::import_local(what).await {
            Ok(0) => {}
            Ok(n) => toast::success(crate::ui::counted("library.imported", n)),
            Err(e) => toast::error(e),
        }
    });
}

/// The library's tracks, then the saved radio stations it does not hold:
/// stations are saved on the Radio page, not added to the library.
fn everything() -> Vec<Track> {
    let mut all = library::tracks();
    let held: std::collections::HashSet<String> = all.iter().map(|t| t.id.clone()).collect();
    all.extend(radio::saved_tracks().into_iter().filter(|t| !held.contains(&t.id)));
    all
}

/// Why a library with tracks shows none.
#[derive(Clone, Copy, PartialEq)]
enum Nothing {
    /// Some tracks are shown.
    No,
    /// The Radio source, unfiltered, with no saved stations.
    NoStations,
    /// The filter or source leaves nothing.
    NoMatches,
}

pub fn page() -> impl IntoElement {
    let query = signal(String::new());
    let source = signal(SharedString::from("all"));
    let all = computed(everything);
    let tracks = computed(move || {
        let q = query.get().trim().to_lowercase();
        let source = source.get();
        all.get()
            .into_iter()
            .filter(|t| source == "all" || t.source == source.as_str())
            .filter(|t| {
                q.is_empty()
                    || t.title.to_lowercase().contains(&q)
                    || t.artist.to_lowercase().contains(&q)
                    || t.album.to_lowercase().contains(&q)
            })
            .collect::<Vec<_>>()
    });
    let total = computed(move || all.with(Vec::len));
    // The list is made once there are tracks, not again on each change:
    // remaking it as tracks came in left it blank until the page reopened.
    let empty = computed(move || total.get() == 0);
    let nothing = computed(move || {
        if !tracks.with(Vec::is_empty) {
            Nothing::No
        } else if source.get() == radio::SOURCE && query.with(|q| q.trim().is_empty()) {
            Nothing::NoStations
        } else {
            Nothing::NoMatches
        }
    });
    let selection = Selection::new(tracks);
    let mut options = vec![Segment { value: SharedString::from("all"), label: Box::new(|| t!("library.all")), icon: None }];
    for p in plugins::all() {
        options.push(Segment {
            value: SharedString::from(p.id()),
            label: Box::new(move || if p.id() == "local" { t!("local.short") } else { p.name().to_owned() }),
            icon: Some(p.icon()),
        });
    }
    let header = view()
        .gap_4()
        .child(page_header(
            t!("nav.library"),
            Some(Box::new(move || crate::ui::counted("library.count", total.get()))),
            vec![
                select_button(selection).into_element(),
                #[cfg(not(target_arch = "wasm32"))]
                button(t!("library.add_folder"), Some(Icon::Folder), Variant::Secondary, Size::Md, import_folders).into_element(),
                button(t!("library.add_music"), Some(Icon::Plus), Variant::Brand, Size::Md, import).into_element(),
            ],
        ))
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_3()
                .child(text_field(query, t!("library.filter"), false, Some(Icon::Search)).w(px(280.0)))
                .child(segmented(options, move || source.get(), move |v| source.set(v))),
        );
    with_list(
        header,
        dynamic(move || {
            if empty.get() {
                return untracked(|| {
                    empty_state(
                        Icon::Library,
                        t!("library.empty_title"),
                        t!("library.empty_body"),
                        Some(button(t!("library.add_music"), Some(Icon::Plus), Variant::Brand, Size::Md, import).into_element()),
                    )
                    .into_element()
                });
            }
            // The list stays made while a filter leaves nothing; the reason
            // shows over it.
            untracked(move || {
                view()
                    .flex_1()
                    .min_h(px(0.0))
                    .child(dynamic(move || match nothing.get() {
                        Nothing::No => view().into_element(),
                        Nothing::NoStations => untracked(|| {
                            empty_state(Icon::Radio, t!("library.no_stations_title"), t!("library.no_stations_body"), None).into_element()
                        }),
                        Nothing::NoMatches => untracked(|| {
                            empty_state(Icon::Search, t!("library.no_matches_title"), t!("library.no_matches_body"), None).into_element()
                        }),
                    }))
                    .child(track_list(tracks, Context::Library, selection))
                    .into_element()
            })
        }),
    )
}
