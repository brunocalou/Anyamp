//! Recently played: every play in one timeline, newest first: what Anyamp
//! played and what the sources remember (Spotify's and YouTube's own
//! histories). Filters split it: Anyamp (played here), or one source
//! (played from it, here or in its own apps). Rows select as every list's
//! do, to play, queue, add to a playlist or a new one, save or remove.

use nsh_base::alert_dialog;
use nsh_core::prelude::*;

use super::{tracks::{Context, Selection, select_button, track_list}, with_list};
use crate::{
    history, plugins,
    ui::{
        button::{Size, Variant, button},
        controls::{Segment, empty_state, page_header, segmented, text_field},
        icons::Icon,
    },
};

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
        let answer = alert_dialog()
            .title(t!("history.clear_title"))
            .description(t!("history.clear_body"))
            .cancel("cancel", t!("common.cancel"))
            .destructive("clear", t!("history.clear"))
            .show();
        spawn(async move {
            if answer.await.is_ok_and(|a| a.action.as_deref() == Some("clear")) {
                selection.leave();
                history::clear();
            }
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
        );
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
