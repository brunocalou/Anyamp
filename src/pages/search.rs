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
        button::{Size, Variant, button},
        controls::{Segment, empty_state, page_header, segmented, spinner, text_field},
        icons::Icon,
    },
};

#[derive(Clone, PartialEq)]
enum Results {
    Idle,
    Loading,
    Done(Vec<Track>),
    Failed(String),
}

pub fn page() -> impl IntoElement {
    let query = signal(String::new());
    // Local first: it needs no setup.
    let source = signal(SharedString::from("local"));
    let liked = signal(false);
    let results = signal(Results::Idle);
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
        if !untracked(|| plugin.ready()) {
            results.set(Results::Idle);
            return;
        }
        if liked {
            results.set(Results::Loading);
            if let Some(load) = plugin.library() {
                spawn(async move {
                    results.set(match load.await {
                        Ok(t) => Results::Done(t),
                        Err(e) => Results::Failed(e),
                    });
                });
            }
            return;
        }
        if q.is_empty() {
            results.set(Results::Idle);
            return;
        }
        results.set(Results::Loading);
        spawn(async move {
            timer(Duration::from_millis(350)).await;
            results.set(match plugin.search(q).await {
                Ok(t) => Results::Done(t),
                Err(e) => Results::Failed(e),
            });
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
                    crate::ui::button::button(
                        t!("search.liked"),
                        Some(Icon::Heart),
                        if liked.get_untracked() { Variant::Primary } else { Variant::Outline },
                        Size::Md,
                        move || liked.update(|l| *l = !*l),
                    )
                    .selected(liked)
                })),
        )
        .child(text_field(query, t!("search.placeholder"), false, Some(Icon::Search)).max_w(px(560.0)));
    with_list(
        header,
        dynamic(move || {
            let plugin = plugins::by_id(&source.get());
            let ready = plugin.is_some_and(|p| p.ready());
            let state = results.get();
            untracked(move || match (ready, state) {
                (false, _) => empty_state(
                    Icon::Key,
                    t!("search.setup_title", name = plugin.map(|p| p.name()).unwrap_or_default()),
                    t!("search.setup_body"),
                    Some(button(t!("search.open_sources"), Some(Icon::Puzzle), Variant::Brand, Size::Md, || shell::go(Route::Sources)).into_element()),
                )
                .into_element(),
                (true, Results::Idle) => empty_state(Icon::Search, t!("search.idle_title"), t!("search.idle_body"), None).into_element(),
                (true, Results::Loading) => view().items_center().pt(px(64.0)).child(spinner(28.0)).into_element(),
                (true, Results::Failed(e)) => empty_state(Icon::Alert, t!("search.failed"), e, None).into_element(),
                (true, Results::Done(t)) if t.is_empty() => {
                    empty_state(Icon::Search, t!("search.none_title"), t!("search.none_body"), None).into_element()
                }
                (true, Results::Done(_)) => track_list(tracks, Context::Results, selection).into_element(),
            })
        }),
    )
}
