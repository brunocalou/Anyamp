//! The library: every saved track from every source, filtered by text and
//! source, with a button to add local music.

use nsh_core::prelude::*;

use super::{tracks::{Context, Selection, select_button, track_list}, with_list};
use crate::{
    library, plugins,
    ui::{
        button::{Size, Variant, button},
        controls::{Segment, empty_state, page_header, segmented, text_field},
        icons::Icon,
        toast,
    },
};

/// Asks for local music and adds it.
pub fn import() {
    spawn(async {
        match library::import_local().await {
            Ok(0) => {}
            Ok(n) => toast::success(crate::ui::counted("library.imported", n)),
            Err(e) => toast::error(e),
        }
    });
}

pub fn page() -> impl IntoElement {
    let query = signal(String::new());
    let source = signal(SharedString::from("all"));
    let tracks = computed(move || {
        let q = query.get().to_lowercase();
        let source = source.get();
        library::tracks()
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
    let total = computed(|| library::with_tracks(|t| t.len()));
    // The list is made once there are tracks, not again on each change:
    // remaking it as tracks came in left it blank until the page reopened.
    let empty = computed(move || total.get() == 0);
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
            untracked(move || track_list(tracks, Context::Library, selection).into_element())
        }),
    )
}
