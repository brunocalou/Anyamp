//! The track list every page shares: a virtualized list with the current
//! track marked, a press to play, a menu of what else a track can do, and,
//! where the list has an order of its own, rows dragged by their handle.
//! A select mode (the Select button, or a ⌘/⇧-click) selects rows as a
//! file manager does: a click selects one, ⌘-click adds or takes one,
//! ⇧-click a range, ⌘A all; a bar over the list acts on the selection.

use std::{collections::BTreeSet, rc::Rc};

use nsh_base::{button as base_button, menu, menu_item, menu_separator};
use nsh_core::prelude::*;

use crate::{
    library,
    model::{Track, format_time},
    order, player, plugins,
    ui::{
        button::{Size, Variant, button, icon_button},
        controls::{Tri, artwork, badge, check_box, tri_checkbox},
        icons::{Icon, icon},
        motion, toast, tokens,
    },
};

/// The height of a row, which a drag counts in.
const ROW: f32 = 56.0;

/// Where a list is, for the actions its menu offers.
#[derive(Clone, Debug, PartialEq)]
pub enum Context {
    Library,
    /// Results of a provider: tracks may not be in the library yet.
    Results,
    Playlist(String),
    /// The play queue: its entries ([`player::queue_entries`]).
    Queue,
    /// A playlist at a source ([`crate::remote`]): its entries can be
    /// removed when the user can edit it there.
    Remote { source: &'static str, id: String, editable: bool },
    /// Recently played ([`crate::history`]): each row a play
    /// ([`crate::history::row`]), newest first.
    History,
}

impl Context {
    /// Whether its order is the user's (and rows can be dragged).
    fn reorders(&self) -> bool {
        !matches!(self, Context::Results | Context::Remote { .. } | Context::History)
    }

    /// Puts the list's tracks in a new order.
    fn apply_order(&self, new_order: &[String]) {
        match self {
            Context::Library => library::reorder_tracks(new_order),
            Context::Playlist(id) => library::reorder_playlist(id, new_order),
            Context::Queue => player::reorder_queue(new_order),
            Context::Results | Context::Remote { .. } | Context::History => {}
        }
    }
}

/// A list's selection: whether select mode is on, the selected tracks (by
/// id, so it survives reordering) and where a ⇧-click range starts.
#[derive(Clone, Copy)]
pub struct Selection {
    pub active: Signal<bool>,
    pub ids: Signal<BTreeSet<String>>,
    anchor: Stored<Option<String>>,
}

impl Selection {
    /// A selection, with ⌘A (select all) and Escape (leave select mode) for
    /// `tracks` while its page shows.
    pub fn new(tracks: Memo<Vec<Track>>) -> Self {
        let s = Self { active: signal(false), ids: signal(BTreeSet::new()), anchor: stored(None) };
        if is_desktop() {
            on_key("mod+a", move |_| {
                s.active.set(true);
                s.all(tracks);
            });
            // With nothing selected, Escape is still the window's: a page
            // opened in full screen binds it after the shell did.
            on_key("escape", move |_| {
                if s.active.get_untracked() {
                    s.leave();
                } else {
                    crate::shell::escape_full_screen();
                }
            });
        }
        s
    }

    pub fn leave(&self) {
        batch(|| {
            self.active.set(false);
            self.ids.set(BTreeSet::new());
        });
    }

    fn all(&self, tracks: Memo<Vec<Track>>) {
        self.ids.set(tracks.with_untracked(|t| t.iter().map(|t| t.id.clone()).collect()));
    }

    /// How much of `tracks` is selected (tracked).
    pub fn tri(&self, tracks: Memo<Vec<Track>>) -> Tri {
        let n = tracks.with(|t| t.iter().filter(|t| self.ids.with(|ids| ids.contains(&t.id))).count());
        match n {
            0 => Tri::None,
            n if n == tracks.with(Vec::len) => Tri::All,
            _ => Tri::Some,
        }
    }

    /// A press on a row in select mode: it toggles (as iOS lists do); ⇧
    /// adds the range from the last press.
    fn press(&self, tracks: Memo<Vec<Track>>, id: &str, toggle: bool, range: bool) {
        let anchor = self.anchor.get().filter(|_| range);
        self.ids.update(|ids| match anchor {
            Some(a) => {
                let order: Vec<String> = tracks.with_untracked(|t| t.iter().map(|t| t.id.clone()).collect());
                let (Some(i), Some(j)) = (order.iter().position(|x| *x == a), order.iter().position(|x| x == id)) else {
                    return;
                };
                let _ = toggle;
                ids.extend(order[i.min(j)..=i.max(j)].iter().cloned());
            }
            None => {
                if !ids.remove(id) {
                    ids.insert(id.to_owned());
                }
            }
        });
        if !range {
            self.anchor.replace(Some(id.to_owned()));
        }
    }

    /// A press on a row's checkbox: that row alone, on or off.
    fn flip(&self, id: &str) {
        self.ids.update(|ids| {
            if !ids.remove(id) {
                ids.insert(id.to_owned());
            }
        });
        self.anchor.replace(Some(id.to_owned()));
    }

    fn selected_tracks(&self, tracks: Memo<Vec<Track>>) -> Vec<Track> {
        let ids = self.ids.get_untracked();
        tracks.with_untracked(|t| t.iter().filter(|t| ids.contains(&t.id)).cloned().map(player::entry_track).collect())
    }
}

/// A drag of rows by their handle: which row, the rows it carries, how
/// far the pointer has moved.
#[derive(Clone, Copy)]
struct Drag {
    id: Signal<Option<String>>,
    from: Stored<usize>,
    moving: Signal<BTreeSet<String>>,
    start: Stored<f32>,
    dy: Signal<f32>,
}

impl Drag {
    fn new() -> Self {
        Drag { id: signal(None), from: stored(0), moving: signal(BTreeSet::new()), start: stored(0.0), dy: signal(0.0) }
    }

    /// Where the dragged rows land, as an index (tracked).
    fn target(&self, len: usize) -> usize {
        let steps = (self.dy.get() / ROW).round() as i64;
        (self.from.get() as i64 + steps).clamp(0, len.saturating_sub(1) as i64) as usize
    }
}

/// A virtualized list of `tracks`.
pub fn track_list(tracks: Memo<Vec<Track>>, context: Context, selection: Selection) -> impl IntoElement {
    rows(tracks, context, selection, computed(|| window().width.0 > 1100.0))
}

/// The list in a narrow column (no album column).
pub fn track_list_narrow(tracks: Memo<Vec<Track>>, context: Context, selection: Selection) -> impl IntoElement {
    rows(tracks, context, selection, computed(|| false))
}

fn rows(tracks: Memo<Vec<Track>>, context: Context, selection: Selection, wide: Memo<bool>) -> impl IntoElement {
    let context = Rc::new(context);
    let drag = Drag::new();
    view().flex_1().min_h(px(0.0))
    .child(when(move || selection.active.get(), {
        let context = context.clone();
        move || action_bar(tracks, context.clone(), selection)
    }))
    .child(
        list(move || tracks.with(Vec::len), move |at| {
            let context = context.clone();
            row(tracks, at, context, wide, selection, drag)
        })
        .keys(move || tracks.with(|t| t.iter().map(|t| t.id.clone()).collect::<Vec<_>>()))
        .estimated_item_size(px(ROW))
        .content_padding(px(4.0))
        .flex_1(),
    )
}

/// The Select button of a page's header.
pub fn select_button(selection: Selection) -> nsh_base::ButtonElement {
    button(
        move || if selection.active.get() { t!("select.done") } else { t!("select.select") },
        Some(Icon::Select),
        Variant::Outline,
        Size::Md,
        move || {
            if selection.active.get_untracked() {
                selection.leave();
            } else {
                selection.active.set(true);
            }
        },
    )
    .selected(move || selection.active.get())
}

/// What the selection can do, over the list.
fn action_bar(tracks: Memo<Vec<Track>>, context: Rc<Context>, selection: Selection) -> impl IntoElement {
    let count = computed(move || {
        let ids = selection.ids.get();
        tracks.with(|t| t.iter().filter(|t| ids.contains(&t.id)).count())
    });
    let none = move || count.get() == 0;
    let visible = move || tracks.with_untracked(|t| t.iter().map(|t| t.id.clone()).collect::<Vec<_>>());
    let nudge = {
        let context = context.clone();
        move |by: i32| {
            let new = order::nudge(&visible(), &selection.ids.get_untracked(), by);
            context.apply_order(&new);
        }
    };
    let (up, down) = (nudge.clone(), nudge);
    let remove = {
        let context = context.clone();
        move || {
            let ids = selection.ids.get_untracked();
            match &*context {
                Context::Playlist(id) => {
                    library::remove_from_playlist_many(id, &ids);
                    selection.ids.set(BTreeSet::new());
                }
                Context::Library => {
                    crate::ui::dialog::ask_destructive(
                        crate::ui::counted("select.remove_title", ids.len()),
                        t!("select.remove_body"),
                        t!("tracks.remove_from_library"),
                        move || {
                            library::remove_tracks(&ids);
                            // The Library lists saved stations too.
                            crate::radio::forget_saved(ids.iter().map(String::as_str));
                            selection.ids.set(BTreeSet::new());
                        },
                    );
                }
                Context::Results | Context::Remote { editable: false, .. } => {
                    let added = library::add_tracks(selection.selected_tracks(tracks));
                    toast::success(crate::ui::counted("select.saved", added));
                }
                Context::Remote { source, id, editable: true } => {
                    crate::remote::remove_tracks(source, id.clone(), selection.selected_tracks(tracks));
                    selection.ids.set(BTreeSet::new());
                }
                Context::Queue => {
                    player::remove_many(&player::entry_indices(&ids));
                    selection.ids.set(BTreeSet::new());
                }
                Context::History => {
                    crate::history::remove(&ids);
                    selection.ids.set(BTreeSet::new());
                }
            }
        }
    };
    let reorders = context.reorders();
    let results = matches!(*context, Context::Results | Context::Remote { editable: false, .. });
    // Plays may be of tracks not in the library: they can be saved too.
    let saves = matches!(*context, Context::History);
    view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap_2()
        .mx_3()
        .mb_2()
        .px_2()
        .py(px(6.0))
        .rounded(move || tokens::radius())
        .bg(move || tokens::accent())
        .bind_motion(&motion::entering(motion::rise(-6.0, motion::BASE, 0.0)))
        .child(tri_checkbox(
            move || selection.tri(tracks),
            t!("select.all"),
            move || match selection.tri(tracks) {
                Tri::None => selection.all(tracks),
                _ => selection.ids.set(BTreeSet::new()),
            },
        ))
        .child(
            text(move || crate::ui::counted("select.count", count.get()))
                .text_size(px(13.0))
                .font_weight(FontWeight::SEMIBOLD)
                .min_w(px(96.0)),
        )
        .child(view().flex_1())
        .child(button(t!("player.play"), Some(Icon::Play), Variant::Ghost, Size::Sm, move || {
            player::play_list(selection.selected_tracks(tracks), 0)
        }).disabled(none))
        .child(button(t!("tracks.add_to_queue"), Some(Icon::Queue), Variant::Ghost, Size::Sm, move || {
            player::enqueue(selection.selected_tracks(tracks));
            toast::success(t!("select.queued"));
        }).disabled(none))
        .child(add_to_playlist_menu(tracks, selection, none))
        .child(reorders.then(|| {
            icon_button(Icon::ChevronUp, t!("tracks.move_up"), Variant::Ghost, Size::Sm, move || up(-1))
                .disabled(none)
                .into_element()
        }))
        .child(reorders.then(|| {
            icon_button(Icon::ChevronDown, t!("tracks.move_down"), Variant::Ghost, Size::Sm, move || down(1))
                .disabled(none)
                .into_element()
        }))
        .child(saves.then(|| {
            button(t!("tracks.save_to_library"), Some(Icon::Heart), Variant::Ghost, Size::Sm, move || {
                let added = library::add_tracks(selection.selected_tracks(tracks));
                toast::success(crate::ui::counted("select.saved", added));
            })
            .disabled(none)
            .into_element()
        }))
        .child(button(
            if results { t!("tracks.save_to_library") } else { t!("select.remove") },
            Some(if results { Icon::Heart } else { Icon::Trash }),
            if results { Variant::Ghost } else { Variant::Danger },
            Size::Sm,
            remove,
        ).disabled(none))
}

/// "Add to playlist" for the selection: each playlist, or a new one.
fn add_to_playlist_menu(tracks: Memo<Vec<Track>>, selection: Selection, none: impl Fn() -> bool + Copy + 'static) -> impl IntoElement {
    menu()
        .offset(px(4.0))
        .popup_style(|s| {
            s.p_1()
                .min_w(px(220.0))
                .rounded(px(10.0))
                .bg(move || tokens::popover())
                .border_1()
                .border_color(move || tokens::border())
                .shadow_xl()
        })
        .popup_starting_style(|s| s.opacity(0.0).scale(0.96).translate_y(px(-4.0)))
        .popup_ending_style(|s| s.opacity(0.0).scale(0.98))
        .trigger(
            view()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .h(px(28.0))
                .px(px(10.0))
                .rounded(move || tokens::radius_sm())
                .hover(|s| s.bg(move || tokens::hover()))
                .style_when(none, |s| s.opacity(0.45))
                .label(t!("select.add_to_playlist"))
                .child(icon(Icon::ListPlus, 14.0))
                .child(text(t!("select.add_to_playlist")).text_size(px(13.0)).font_weight(FontWeight::SEMIBOLD)),
        )
        .child(dynamic(move || {
            let playlists = library::playlists();
            view()
                .children(playlists.into_iter().map(move |p| {
                    let id = p.id.clone();
                    menu_row(p.name, Icon::Playlist, move || {
                        let added = library::add_to_playlist(&id, selection.selected_tracks(tracks));
                        toast::success(crate::ui::counted("select.added", added));
                    })
                    .into_element()
                }))
                .into_element()
        }))
        .child(dynamic(move || {
            // The user's playlists at the sources of the selected tracks.
            let picked = selection.selected_tracks(tracks);
            let mut sources: Vec<&'static str> = Vec::new();
            for t in &picked {
                if let Some(p) = plugins::by_id(&t.source).filter(|p| p.playlist_caps().edit)
                    && !sources.contains(&p.id())
                {
                    sources.push(p.id());
                }
            }
            view()
                .children(sources.into_iter().flat_map(move |source| source_playlist_rows(source, move || selection.selected_tracks(tracks))))
                .into_element()
        }))
        .child(menu_separator().h(px(1.0)).my_1().bg(move || tokens::border()))
        .child(menu_row(t!("playlists.new"), Icon::Plus, move || {
            let id = library::create_playlist(&t!("playlists.untitled"));
            library::add_to_playlist(&id, selection.selected_tracks(tracks));
            crate::shell::go(crate::shell::Route::Playlist(id));
        }))
}

/// "Add to …" rows for the user's editable playlists at `source` (read
/// once, when a menu first needs them), each adding `picked()`'s tracks of
/// that source.
fn source_playlist_rows(source: &'static str, picked: impl Fn() -> Vec<Track> + Copy + 'static) -> Vec<AnyElement> {
    crate::remote::load(source, false);
    let Some(plugin) = plugins::by_id(source) else { return Vec::new() };
    let lists = crate::remote::mine(source).ready().map(|l| l.iter().filter(|p| p.editable).cloned().collect::<Vec<_>>()).unwrap_or_default();
    lists
        .into_iter()
        .map(|p| {
            menu_row(t!("tracks.add_to", name = p.name.clone()), plugin.icon(), move || {
                crate::remote::add_tracks(source, &p.id, &p.name, picked());
            })
            .into_element()
        })
        .collect()
}

/// The playlist a list's rows play from, when it is one.
fn played_from(context: &Context) -> Option<crate::model::PlayedFrom> {
    match context {
        Context::Playlist(id) => {
            let name = untracked(|| crate::library::playlist(id).map(|p| p.name)).unwrap_or_default();
            Some(crate::model::PlayedFrom::Playlist { id: id.clone(), name })
        }
        Context::Remote { source, id, .. } => Some(crate::remote::played_from(source, id)),
        _ => None,
    }
}

fn row(tracks: Memo<Vec<Track>>, at: Position, context: Rc<Context>, wide: Memo<bool>, selection: Selection, list_drag: Drag) -> impl IntoElement {
    let track = computed(move || tracks.with(|t| t.get(at.index()).cloned()));
    let id = move || track.with(|t| t.as_ref().map(|t| t.id.clone()).unwrap_or_default());
    let field = move |f: fn(&Track) -> String| move || track.with(|t| t.as_ref().map(f).unwrap_or_default());
    let in_queue = matches!(*context, Context::Queue);
    let in_history = matches!(*context, Context::History);
    let current = move || {
        if in_queue {
            return player::index() == Some(at.index());
        }
        // A track played many times: only its newest play is the one playing.
        if in_history {
            let id = id();
            return at.index() == 0 && player::current().is_some_and(|c| id.split(player::ENTRY_MARK).next() == Some(c.id.as_str()));
        }
        let id = id();
        !id.is_empty() && player::current().map(|c| c.id) == Some(id)
    };
    let selecting = move || selection.active.get();
    let selected = move || selecting() && selection.ids.with(|ids| ids.contains(&id()));
    let in_results = matches!(*context, Context::Results | Context::History);
    // The playlist the list is, read when a row plays (kept as a Copy).
    let from = stored((*context).clone());
    let play = move || {
        if in_queue {
            return player::play_at(untracked(|| at.index()));
        }
        // A search result plays alone (put after what plays now): the
        // queue holds what the user chose, not every result.
        if in_results {
            if let Some(t) = track.get_untracked() {
                player::play_now(player::entry_track(t));
            }
            return;
        }
        let all = tracks.get_untracked();
        player::play_from(all, untracked(|| at.index()), from.with(|c| played_from(c)));
    };
    // While a row is dragged it follows the pointer and the rows between
    // where it was and where it would land step aside, on springs.
    let drag = animated_value(0.0);
    let dragging = computed(move || {
        let mine = id();
        list_drag.id.with(|d| d.is_some()) && list_drag.moving.with(|m| m.contains(&mine))
    });
    effect(move || {
        let Some(_) = list_drag.id.get() else {
            drag.set(0.0);
            return;
        };
        if dragging.get() {
            drag.set(list_drag.dy.get());
            return;
        }
        let len = tracks.with_untracked(Vec::len);
        let from = list_drag.from.get();
        let to = list_drag.target(len);
        let i = at.index();
        let shift = if from < i && i <= to {
            -ROW
        } else if to <= i && i < from {
            ROW
        } else {
            0.0
        };
        let _ = drag.spring(shift, Spring::new(220.0).damping_ratio(0.86));
    });
    let reorders = context.reorders();
    let drop_context = context.clone();
    let on_drop = Rc::new(move |dy: f32| {
        let from = list_drag.from.get();
        let steps = (dy / ROW).round() as i64;
        let moving = list_drag.moving.get_untracked();
        list_drag.id.set(None);
        list_drag.dy.set(0.0);
        list_drag.moving.set(BTreeSet::new());
        if steps == 0 {
            return;
        }
        let visible: Vec<String> = tracks.with_untracked(|t| t.iter().map(|t| t.id.clone()).collect());
        let to = (from as i64 + steps).clamp(0, visible.len() as i64 - 1) as usize;
        drop_context.apply_order(&order::drop_block(&visible, &moving, from, to));
    });
    // The first rows come in as a wave when the list opens.
    let first = untracked(|| at.index());
    let entering = (first < motion::STAGGER_ROWS).then(|| motion::entering(motion::rise(6.0, motion::SLOW, motion::wave_delay(first))));
    let mut row = view()
        .flex_row()
        .items_center()
        .gap_3()
        .mx_3()
        .px_3()
        .h(px(ROW - 2.0))
        .my(px(1.0))
        .rounded(move || tokens::radius_sm())
        .cursor_pointer()
        .group()
        .role(AccessibilityRole::Button)
        .focusable(true)
        .label(move || track.with(|t| t.as_ref().map(Track::display).unwrap_or_default()))
        .on_press(move |e: &PressEvent| {
            let range = e.modifiers.shift;
            let toggle = e.modifiers.cmd || e.modifiers.ctrl;
            if !selection.active.get_untracked() {
                if range || toggle {
                    // A ⌘ or ⇧ click starts selecting, as in a file manager.
                    selection.active.set(true);
                } else {
                    play();
                    return;
                }
            }
            selection.press(tracks, &untracked(id), toggle, range);
        })
        .transition_colors()
        .duration(motion::INSTANT)
        .hover(|s| s.bg(move || tokens::hover()))
        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || tokens::ring()))
        .style_when(current, |s| s.bg(move || tokens::accent()))
        .style_when(selected, |s| s.bg(move || tokens::primary().opacity(0.16)))
        .style_when(dragging, |s| s.bg(move || tokens::card()).shadow_xl().z_index(10).scale(1.02))
        .bind_translate_y(&drag);
    if let Some(m) = entering {
        row = row.bind_motion(&m);
    }
    row.child(when(selecting, move || {
        view()
            .window_drag(false)
            .role(AccessibilityRole::Checkbox)
            .label(t!("select.select"))
            .on_press(move || selection.flip(&untracked(id)))
            .child(check_box(selected))
            .bind_motion(&motion::entering(motion::slide_x(-8.0, motion::FAST, 0.0)))
    }))
    .child(
        view()
            .child(artwork(move || track.with(|t| t.as_ref().and_then(|t| t.artwork.clone())), 38.0, 8.0))
            .child(
                // Play on hover, bars while this is the current track.
                base_button()
                    .absolute()
                    .inset_0()
                    .rounded(px(8.0))
                    .items_center()
                    .justify_center()
                    .bg(move || tokens::scrim())
                    .opacity(0.0)
                    .transition_opacity()
                    .duration(motion::INSTANT)
                    .group_hover(|s| s.opacity(1.0))
                    .style_when(current, |s| s.opacity(1.0))
                    .accessibility_label(t!("player.play"))
                    .on_press(play)
                    .text_color(move || tokens::brand_foreground())
                    .child(dynamic(move || {
                        if current() && player::is_playing() {
                            crate::pages::now_playing::bars(14.0).into_element()
                        } else {
                            icon(Icon::Play, 16.0).into_element()
                        }
                    })),
            ),
    )
    .child(
        view()
            .flex_1()
            .min_w(px(0.0))
            .gap(px(2.0))
            .child(
                text(field(|t| t.title.clone()))
                    .text_size(px(13.5))
                    .font_weight(FontWeight::MEDIUM)
                    .number_of_lines(1)
                    .text_color(move || if current() { tokens::primary() } else { tokens::foreground() }),
            )
            .child(
                text(field(|t| t.artist_or_unknown()))
                    .text_size(px(12.0))
                    .number_of_lines(1)
                    .text_color(move || tokens::muted_foreground()),
            ),
    )
    .child(when(move || wide.get(), move || {
        text(field(|t| t.album.clone()))
            .w(px(220.0))
            .text_size(px(12.5))
            .number_of_lines(1)
            .text_color(move || tokens::muted_foreground())
    }))
    .child(in_history.then(|| {
        text(move || {
            let id = id();
            crate::history::play_of(&id).map(|p| crate::history::when(&p)).unwrap_or_default()
        })
        .w(px(116.0))
        .text_right()
        .text_size(px(12.5))
        .number_of_lines(1)
        .tabular_nums()
        .text_color(move || tokens::muted_foreground())
        .into_element()
    }))
    .child(source_badge(move || track.with(|t| t.as_ref().map(|t| t.source.clone()).unwrap_or_default())))
    .child(
        text(move || track.with(|t| t.as_ref().and_then(|t| t.duration_ms).map(format_time).unwrap_or_default()))
            .w(px(48.0))
            .text_right()
            .text_size(px(12.5))
            .tabular_nums()
            .text_color(move || tokens::muted_foreground()),
    )
    .child(more_menu(track, context))
    .child(reorders.then(|| {
        // The handle: drag to move the row (or the selection with it).
        view()
            .size(px(28.0))
            .items_center()
            .justify_center()
            .rounded(px(6.0))
            .cursor(Cursor::Grab)
            .opacity(0.35)
            .transition_opacity()
            .duration(motion::INSTANT)
            .group_hover(|s| s.opacity(0.9))
            .label(t!("select.drag"))
            .window_drag(false)
            // The handle holds the pointer from press to release (the list
            // never takes it to scroll, and leaving the handle does not end
            // the drag): the rows land where the pointer lets go.
            .claim_touches(TouchClaim::on_start().ask(|r: &ClaimRequest| r.claim()))
            .keep_touches(true)
            .on_responder_grant(move |e: &ResponderEvent| {
                let mine = untracked(id);
                // A selected row carries the whole selection with it.
                let moving = if untracked(selected) { selection.ids.get_untracked() } else { BTreeSet::from([mine.clone()]) };
                list_drag.from.replace(untracked(|| at.index()));
                list_drag.start.replace(e.page.y.0);
                list_drag.moving.set(moving);
                list_drag.dy.set(0.0);
                list_drag.id.set(Some(mine));
            })
            .on_responder_move(move |e: &ResponderEvent| {
                if list_drag.id.with_untracked(Option::is_some) {
                    list_drag.dy.set(e.page.y.0 - list_drag.start.get());
                }
            })
            .on_responder_release({
                let on_drop = on_drop.clone();
                move |_: &ResponderEvent| {
                    if list_drag.id.with_untracked(Option::is_some) {
                        on_drop(list_drag.dy.get_untracked());
                    }
                }
            })
            // Taken away (a native scroll that started first): back in place.
            .on_responder_terminate(move |_: &ResponderEvent| {
                if list_drag.id.with_untracked(Option::is_some) {
                    on_drop(0.0);
                }
            })
            .child(icon(Icon::Grip, 16.0).text_color(move || tokens::muted_foreground()))
            .into_element()
    }))
}

/// The source of a track, in its brand color.
pub fn source_badge(source: impl Fn() -> String + Copy + 'static) -> impl IntoElement {
    let token = move || plugins::by_id(&source()).map_or("local", |p| p.color_token());
    let name = move || match source().as_str() {
        "local" => t!("local.short"),
        other => plugins::by_id(other).map(|p| p.name().to_owned()).unwrap_or_default(),
    };
    badge(name, move || tokens::source(token()))
}

pub(crate) fn menu_row(label: String, which: Icon, on_select: impl Fn() + 'static) -> impl IntoElement {
    menu_item()
        .on_select(on_select)
        .flex_row()
        .items_center()
        .gap_2()
        .px_2()
        .h(px(30.0))
        .rounded(px(6.0))
        .cursor_pointer()
        .hover(|s| s.bg(move || tokens::hover()))
        .focus(|s| s.bg(move || tokens::hover()))
        .child(icon(which, 14.0).text_color(move || tokens::muted_foreground()))
        .child(text(label).text_size(px(13.0)).number_of_lines(1))
}

fn more_menu(entry: Memo<Option<Track>>, context: Rc<Context>) -> impl IntoElement {
    // A queue entry is its track (with its own id) for everything but the queue.
    let track = computed(move || entry.get().map(player::entry_track));
    let with_track = move |f: fn(Track)| move || {
        if let Some(t) = track.get_untracked() {
            f(t)
        }
    };
    menu()
        .offset(px(4.0))
        .popup_style(|s| {
            s.p_1()
                .min_w(px(220.0))
                .rounded(px(10.0))
                .bg(move || tokens::popover())
                .border_1()
                .border_color(move || tokens::border())
                .shadow_xl()
        })
        .popup_starting_style(|s| s.opacity(0.0).scale(0.96).translate_y(px(-4.0)))
        .popup_ending_style(|s| s.opacity(0.0).scale(0.98))
        .trigger(
            view()
                .size(px(30.0))
                .rounded_full()
                .items_center()
                .justify_center()
                .opacity(0.55)
                .transition_all()
                .duration(motion::INSTANT)
                .group_hover(|s| s.opacity(1.0))
                .hover(|s| s.bg(move || tokens::hover()))
                .label(t!("tracks.more"))
                .child(icon(Icon::More, 16.0)),
        )
        .child(menu_row(t!("tracks.play_next"), Icon::Play, with_track(player::play_now)))
        .child(menu_row(t!("tracks.add_to_queue"), Icon::Queue, with_track(|t| player::enqueue(vec![t]))))
        .child(menu_separator().h(px(1.0)).my_1().bg(move || tokens::border()))
        .child(dynamic(move || {
            let playlists = library::playlists();
            view()
                .children(playlists.into_iter().map(move |p| {
                    let id = p.id.clone();
                    menu_row(t!("tracks.add_to", name = p.name), Icon::ListPlus, move || {
                        if let Some(t) = track.get_untracked() {
                            let added = library::add_to_playlist(&id, vec![t]);
                            if added > 0 {
                                crate::ui::toast::success(t!("tracks.added_to_playlist"));
                            }
                        }
                    })
                    .into_element()
                }))
                .into_element()
        }))
        .child(dynamic(move || {
            let Some(source) = track.with(|t| t.as_ref().and_then(|t| plugins::by_id(&t.source))).filter(|p| p.playlist_caps().edit) else {
                return view().into_element();
            };
            let picked = move || track.get_untracked().into_iter().collect::<Vec<_>>();
            view().children(source_playlist_rows(source.id(), picked)).into_element()
        }))
        .child(menu_row(t!("tracks.new_playlist_with"), Icon::Plus, move || {
            if let Some(t) = track.get_untracked() {
                let id = library::create_playlist(&t.title);
                library::add_to_playlist(&id, vec![t]);
                crate::shell::go(crate::shell::Route::Playlist(id));
            }
        }))
        .child(menu_separator().h(px(1.0)).my_1().bg(move || tokens::border()))
        .child(match (*context).clone() {
            Context::Results | Context::Remote { editable: false, .. } => menu_row(t!("tracks.save_to_library"), Icon::Heart, move || {
                if let Some(t) = track.get_untracked() {
                    if library::add_tracks(vec![t]) > 0 {
                        crate::ui::toast::success(t!("tracks.saved"));
                    }
                }
            })
            .into_element(),
            Context::Remote { source, id, editable: true } => view()
                .child(menu_row(t!("tracks.save_to_library"), Icon::Heart, move || {
                    if let Some(t) = track.get_untracked()
                        && library::add_tracks(vec![t]) > 0
                    {
                        crate::ui::toast::success(t!("tracks.saved"));
                    }
                }))
                .child(menu_row(t!("tracks.remove_from_playlist"), Icon::Trash, move || {
                    if let Some(t) = track.get_untracked() {
                        crate::remote::remove_tracks(source, id.clone(), vec![t]);
                    }
                }))
                .into_element(),
            Context::History => view()
                .child(menu_row(t!("tracks.save_to_library"), Icon::Heart, move || {
                    if let Some(t) = track.get_untracked()
                        && library::add_tracks(vec![t]) > 0
                    {
                        crate::ui::toast::success(t!("tracks.saved"));
                    }
                }))
                .child(menu_row(t!("history.remove"), Icon::Trash, move || {
                    if let Some(t) = entry.get_untracked() {
                        crate::history::remove(&BTreeSet::from([t.id]));
                    }
                }))
                .into_element(),
            Context::Library => menu_row(t!("tracks.remove_from_library"), Icon::Trash, move || {
                if let Some(t) = track.get_untracked() {
                    library::remove_track(&t.id);
                    crate::radio::forget_saved([t.id.as_str()]);
                }
            })
            .into_element(),
            Context::Queue => menu_row(t!("now_playing.remove"), Icon::Trash, move || {
                if let Some(t) = entry.get_untracked()
                    && let Some(i) = player::entry_index(&t.id)
                {
                    player::remove_at(i);
                }
            })
            .into_element(),
            Context::Playlist(id) => {
                let (up, down) = (id.clone(), id.clone());
                view()
                    .child(menu_row(t!("tracks.move_up"), Icon::ChevronUp, move || {
                        if let Some(t) = track.get_untracked() {
                            library::move_in_playlist(&up, &t.id, -1);
                        }
                    }))
                    .child(menu_row(t!("tracks.move_down"), Icon::ChevronDown, move || {
                        if let Some(t) = track.get_untracked() {
                            library::move_in_playlist(&down, &t.id, 1);
                        }
                    }))
                    .child(menu_row(t!("tracks.remove_from_playlist"), Icon::Trash, move || {
                        if let Some(t) = track.get_untracked() {
                            library::remove_from_playlist(&id, &t.id);
                        }
                    }))
                    .into_element()
            }
        })
}
