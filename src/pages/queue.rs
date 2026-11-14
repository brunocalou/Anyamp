//! The play queue as a page: what plays now and next, every source mixed,
//! with the shared list's selection, bulk actions and drag to reorder.

use nsh_core::prelude::*;

use super::{tracks::{Context, Selection, select_button, track_list}, with_list};
use crate::{
    model::format_time,
    player,
    ui::{
        button::{Size, Variant, button},
        controls::{empty_state, page_header},
        icons::Icon,
    },
};

/// The queue's entries (each copy of a track its own), for the lists.
pub fn entries() -> Memo<Vec<crate::model::Track>> {
    computed(player::queue_entries)
}

pub fn page() -> impl IntoElement {
    let tracks = entries();
    let empty = computed(move || tracks.with(Vec::is_empty));
    let selection = Selection::new(tracks);
    let subtitle = move || {
        let (ms, partial) = player::queue_time();
        let n = crate::ui::counted("queue.count", tracks.with(Vec::len));
        if ms == 0 { n } else { format!("{n} · {}{}", format_time(ms), if partial { "+" } else { "" }) }
    };
    let header = page_header(
        t!("nav.queue"),
        Some(Box::new(subtitle)),
        vec![
            select_button(selection).into_element(),
            button(t!("queue.shuffle"), Some(Icon::Shuffle), Variant::Outline, Size::Md, || player::sort_queue(player::SortBy::Random))
                .disabled(move || empty.get())
                .into_element(),
            button(t!("queue.clear"), Some(Icon::Trash), Variant::Outline, Size::Md, player::clear_queue)
                .disabled(move || empty.get())
                .into_element(),
        ],
    );
    with_list(
        header,
        dynamic(move || {
            if empty.get() {
                return untracked(|| empty_state(Icon::Queue, t!("queue.empty_title"), t!("queue.empty_body"), None).into_element());
            }
            untracked(move || track_list(tracks, Context::Queue, selection).into_element())
        }),
    )
}
