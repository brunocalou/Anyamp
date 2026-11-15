//! The app's frame: the sidebar (icons only on narrow windows, a tab bar on
//! phones), the current page, and the player of the user's choice.

use std::cell::Cell;

use nsh_base::button as base_button;
use nsh_core::prelude::*;

use crate::{
    library, pages,
    settings::{self, PlayerMode},
    skins,
    ui::{
        button::{Size, Variant, icon_button},
        icons::{Icon, icon},
        motion, tokens,
    },
};

/// A page of the app.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum Route {
    #[default]
    Home,
    Search,
    Library,
    Queue,
    Playlist(String),
    /// Every playlist: Anyamp's and the sources'.
    Playlists,
    /// A source's playlist: the source's id, the playlist's id there.
    RemotePlaylist(String, String),
    Video,
    /// The track as a record on a turntable.
    Dj,
    Sources,
    Skins,
    Settings,
}

thread_local! {
    static ROUTE: Cell<Option<Signal<Route>>> = const { Cell::new(None) };
    static NOW_PLAYING: Cell<Option<Signal<bool>>> = const { Cell::new(None) };
}

fn route_signal() -> Signal<Route> {
    ROUTE.with(|r| r.get()).expect("the shell makes the route")
}

/// The current page (tracked).
pub fn route() -> Route {
    route_signal().get()
}

/// Whether the page is `target`'s (a source's playlist is under Playlists).
fn route_is(target: &Route) -> bool {
    let current = route();
    current == *target || (*target == Route::Playlists && matches!(current, Route::RemotePlaylist(..)))
}

/// Goes to `route`.
pub fn go(route: Route) {
    route_signal().set(route);
}

/// Whether the Now Playing view is open (tracked).
pub fn now_playing_open() -> bool {
    NOW_PLAYING.with(|n| n.get()).is_some_and(|s| s.get())
}

thread_local! {
    /// The open Now Playing view's way out (it animates, then unmounts).
    static NOW_PLAYING_CLOSER: std::cell::RefCell<Option<std::rc::Rc<dyn Fn()>>> = const { std::cell::RefCell::new(None) };
    /// The player bar's cover, where the Now Playing cover flies from and to.
    static BAR_COVER: Cell<Option<ElementRef>> = const { Cell::new(None) };
    /// How far the player bar is pushed down (out of view under Now Playing).
    static BAR_SHIFT: Cell<Option<AnimatedValue>> = const { Cell::new(None) };
    /// The player bar's cover's opacity: 0 while the Now Playing cover
    /// stands in for it (in flight, or open), so it never shows twice.
    static BAR_COVER_SHOWN: Cell<Option<AnimatedValue>> = const { Cell::new(None) };
}

/// The player bar's cover's opacity (see `BAR_COVER_SHOWN`).
pub fn bar_cover_shown() -> AnimatedValue {
    BAR_COVER_SHOWN.with(|c| match c.get() {
        Some(v) => v,
        None => {
            let v = crate::ui::root::run(|| animated_value(1.0));
            c.set(Some(v));
            v
        }
    })
}

/// The player bar's shift down.
pub fn bar_shift() -> AnimatedValue {
    BAR_SHIFT.with(|c| match c.get() {
        Some(v) => v,
        None => {
            let v = crate::ui::root::run(|| animated_value(0.0));
            c.set(Some(v));
            v
        }
    })
}

/// Opens or closes the Now Playing view (closing plays its way out).
pub fn set_now_playing(open: bool) {
    let Some(s) = NOW_PLAYING.with(|n| n.get()) else { return };
    if open {
        s.set(true);
        return;
    }
    match NOW_PLAYING_CLOSER.with(|c| c.borrow_mut().take()) {
        Some(close) => close(),
        None => s.set(false),
    }
}

/// The view's way out, while it shows.
pub(crate) fn set_now_playing_closer(close: Option<std::rc::Rc<dyn Fn()>>) {
    NOW_PLAYING_CLOSER.with(|c| *c.borrow_mut() = close);
}

/// Takes the view away at once (its way out has played).
pub(crate) fn unmount_now_playing() {
    NOW_PLAYING_CLOSER.with(|c| *c.borrow_mut() = None);
    if let Some(s) = NOW_PLAYING.with(|n| n.get()) {
        s.set(false);
    }
}

/// The player bar's cover.
pub fn bar_cover() -> ElementRef {
    BAR_COVER.with(|c| match c.get() {
        Some(r) => r,
        None => {
            let r = crate::ui::root::run(element_ref);
            c.set(Some(r));
            r
        }
    })
}

/// The sidebar's width now (0 on phones).
pub fn sidebar_width() -> f32 {
    let w = window().width.0;
    if w < 640.0 {
        0.0
    } else if w < 980.0 {
        64.0
    } else {
        236.0
    }
}

/// How far below the top the Video view's stage starts.
pub const STAGE_TOP: f32 = 132.0;

/// The Video view's stage in the window: left, top, right and bottom
/// insets (tracked), where the video player sits while the view is open.
pub fn stage_frame() -> (f32, f32, f32, f32) {
    let g = crate::pages::gutter();
    let bar = if settings::get(|s| s.player_mode) == PlayerMode::Modern { 88.0 } else { 0.0 };
    let tabs = if window().width.0 < 640.0 { 58.0 } else { 0.0 };
    (sidebar_width() + g, STAGE_TOP, g, bar + tabs + g)
}

/// The window's width class.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Width {
    Phone,
    Narrow,
    Wide,
}

/// Makes the navigation state, once, so it outlives a rebuild of the shell.
pub fn init() {
    ROUTE.with(|r| r.set(Some(signal(Route::Home))));
    NOW_PLAYING.with(|n| n.set(Some(signal(false))));
}

/// The shell, made again when the language changes so every text is in it.
pub fn localized() -> impl IntoElement {
    let tag = computed(|| locale().to_string());
    view().flex_1().child(dynamic(move || {
        let _ = tag.get();
        untracked(|| shell().into_element())
    }))
}

fn shell() -> impl IntoElement {
    let width = computed(|| {
        let w = window().width.0;
        if w < 640.0 {
            Width::Phone
        } else if w < 980.0 {
            Width::Narrow
        } else {
            Width::Wide
        }
    });
    let mode = computed(|| settings::get(|s| s.player_mode));
    on_key("mod+shift+w", |_| toggle_player_mode());
    on_key("mod+k", |_| go(Route::Search));
    on_key("mod+,", |_| go(Route::Settings));
    view()
        .flex_1()
        .flex_row()
        .on_file_drop(|e: &FileDropEvent| {
            let uris = e.uris.clone();
            spawn(skins::install_dropped(uris));
        })
        .child(when(move || width.get() != Width::Phone, move || sidebar(move || width.get() == Width::Narrow)))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .child(content())
                .child(when(move || mode.get() == PlayerMode::Modern, || {
                    // Slides down under Now Playing as it opens, and back up.
                    view().bind_translate_y(&bar_shift()).child(crate::pages::player_bar::player_bar())
                }))
                .child(when(move || width.get() == Width::Phone, tab_bar)),
        )
        .child(when(now_playing_open, crate::pages::now_playing::now_playing))
        .child(when(move || mode.get() == PlayerMode::Winamp, crate::pages::winamp::winamp))
}

/// Switches between the modern player and the Winamp skin.
pub fn toggle_player_mode() {
    settings::update(|s| {
        s.player_mode = match s.player_mode {
            PlayerMode::Modern => PlayerMode::Winamp,
            PlayerMode::Winamp => PlayerMode::Modern,
        }
    });
}

/// The page, cross-fading as the route changes.
fn content() -> impl IntoElement {
    let key = computed(|| format!("{:?}", route()));
    view().flex_1().min_h(px(0.0)).child(dynamic(move || {
        let _ = key.get();
        let route = untracked(route);
        untracked(move || {
            view()
                .flex_1()
                .bind_motion(&motion::entering(motion::rise(8.0, motion::SLOW, 0.0)))
                .child(match route {
                    Route::Home => pages::home::page().into_element(),
                    Route::Search => pages::search::page().into_element(),
                    Route::Library => pages::library::page().into_element(),
                    Route::Queue => pages::queue::page().into_element(),
                    Route::Playlist(id) => pages::playlist::page(id).into_element(),
                    Route::Playlists => pages::playlists::page().into_element(),
                    Route::RemotePlaylist(source, id) => pages::remote_playlist::page(source, id).into_element(),
                    Route::Video => pages::video::page().into_element(),
                    Route::Dj => pages::dj::page().into_element(),
                    Route::Sources => pages::sources::page().into_element(),
                    Route::Skins => pages::skins::page().into_element(),
                    Route::Settings => pages::settings::page().into_element(),
                })
                .into_element()
        })
    }))
}

/// A sidebar entry.
fn nav_item(which: Icon, label: impl Fn() -> String + 'static, target: Route, compact: impl Fn() -> bool + Copy + 'static) -> impl IntoElement {
    let selected = {
        let target = target.clone();
        move || route_is(&target)
    };
    let label = std::rc::Rc::new(label);
    let spoken = label.clone();
    base_button()
        .on_press(move || go(target.clone()))
        .selected(selected.clone())
        .accessibility_label(move || Some(SharedString::from(spoken())))
        .flex_row()
        .items_center()
        .gap_3()
        .h(px(36.0))
        .px(px(10.0))
        .rounded(move || tokens::radius_sm())
        .cursor_pointer()
        .transition_all()
        .duration(motion::INSTANT)
        .hover(|s| s.bg(move || tokens::hover()))
        .active(|s| s.scale(0.98))
        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || tokens::ring()))
        .style_with({
            let selected = selected.clone();
            move |s| {
                if selected() {
                    s.bg(move || tokens::accent()).text_color(move || tokens::accent_foreground())
                } else {
                    s.text_color(move || tokens::muted_foreground())
                }
            }
        })
        .child(icon(which, 18.0))
        .child(when(move || !compact(), move || {
            let label = label.clone();
            text(move || label()).text_size(px(13.5)).font_weight(FontWeight::MEDIUM).number_of_lines(1).flex_1()
        }))
}

fn section_label(label: impl Fn() -> String + 'static, compact: impl Fn() -> bool + Copy + 'static) -> impl IntoElement {
    when(move || !compact(), move || {
        text(label())
            .text_size(px(11.0))
            .font_weight(FontWeight::SEMIBOLD)
            .letter_spacing(px(0.6))
            .text_color(move || tokens::muted_foreground())
            .px(px(10.0))
            .pt_4()
            .pb_1()
    })
}

fn sidebar(compact: impl Fn() -> bool + Copy + 'static) -> impl IntoElement {
    view()
        .w(move || px(if compact() { 64.0 } else { 236.0 }))
        .transition_all()
        .duration(motion::BASE)
        .bg(move || tokens::sidebar())
        .border_r_1()
        .border_color(move || tokens::border())
        .pt_safe_area()
        .child(brand(compact))
        .child(
            scroll().flex_1().child(
                view()
                    .px_3()
                    .pb_4()
                    .gap(px(2.0))
                    .child(nav_item(Icon::Home, || t!("nav.home"), Route::Home, compact))
                    .child(nav_item(Icon::Search, || t!("nav.search"), Route::Search, compact))
                    .child(nav_item(Icon::Library, || t!("nav.library"), Route::Library, compact))
                    .child(nav_item(Icon::Collection, || t!("nav.playlists"), Route::Playlists, compact))
                    .child(nav_item(Icon::Queue, || t!("nav.queue"), Route::Queue, compact))
                    .child(nav_item(Icon::Film, || t!("nav.video"), Route::Video, compact))
                    .child(nav_item(Icon::Disc, || t!("nav.dj"), Route::Dj, compact))
                    .child(
                        view()
                            .flex_row()
                            .items_center()
                            .justify_between()
                            .child(section_label(|| t!("nav.playlists").to_uppercase(), compact))
                            .child(when(move || !compact(), || {
                                icon_button(Icon::Plus, t!("playlists.new"), Variant::Ghost, Size::Sm, || {
                                    let id = library::create_playlist(&t!("playlists.untitled"));
                                    go(Route::Playlist(id));
                                })
                                .mt_3()
                            })),
                    )
                    .child(each(
                        library::playlists,
                        |p: &crate::model::Playlist| p.id.clone(),
                        move |p, _| {
                            let id = p.get_untracked().id;
                            nav_item(Icon::Playlist, move || p.with(|p| p.name.clone()), Route::Playlist(id), compact)
                        },
                    ))
                    .child(section_label(|| t!("nav.app").to_uppercase(), compact))
                    .child(nav_item(Icon::Puzzle, || t!("nav.sources"), Route::Sources, compact))
                    .child(nav_item(Icon::Palette, || t!("nav.skins"), Route::Skins, compact))
                    .child(nav_item(Icon::Settings, || t!("nav.settings"), Route::Settings, compact)),
            ),
        )
        .child(mode_switch(compact))
}

fn brand(compact: impl Fn() -> bool + Copy + 'static) -> impl IntoElement {
    view()
        .flex_row()
        .items_center()
        .gap_3()
        .px(px(18.0))
        .h(px(64.0))
        .window_drag(true)
        .child(
            view()
                .size(px(30.0))
                .rounded(px(9.0))
                .items_center()
                .justify_center()
                .bg_linear_to_br()
                .gradient_from(move || tokens::brand_from())
                .gradient_via(move || tokens::brand_via())
                .gradient_to(move || tokens::brand_to())
                .shadow_md()
                .shadow_color(tokens::glow().opacity(0.4))
                .child(icon(Icon::Bolt, 16.0).text_color(move || tokens::brand_foreground())),
        )
        .child(when(move || !compact(), || {
            text("Anyamp").text_size(px(18.0)).font_weight(FontWeight::BOLD).letter_spacing(px(-0.3))
        }))
}

/// The player switch at the bottom of the sidebar.
fn mode_switch(compact: impl Fn() -> bool + Copy + 'static) -> impl IntoElement {
    let winamp = move || settings::get(|s| s.player_mode == PlayerMode::Winamp);
    view()
        .p_3()
        .border_t_1()
        .border_color(move || tokens::border())
        .child(dynamic(move || {
            if compact() {
                icon_button(Icon::Bolt, t!("player.toggle_mode"), Variant::Ghost, Size::Md, toggle_player_mode)
                    .self_center()
                    .into_element()
            } else {
                untracked(|| {
                    crate::ui::controls::segmented(
                        vec![
                            crate::ui::controls::Segment { value: false, label: Box::new(|| t!("player.modern")), icon: Some(Icon::Sparkles) },
                            crate::ui::controls::Segment { value: true, label: Box::new(|| "Winamp".to_owned()), icon: Some(Icon::Bolt) },
                        ],
                        winamp,
                        |w: bool| settings::update(|s| s.player_mode = if w { PlayerMode::Winamp } else { PlayerMode::Modern }),
                    )
                    .into_element()
                })
            }
        }))
}

/// The phone's tab bar.
fn tab_bar() -> impl IntoElement {
    let tab = |which: Icon, label: fn() -> String, target: Route| {
        let selected = {
            let target = target.clone();
            move || route_is(&target)
        };
        base_button()
            .flex_1()
            .items_center()
            .justify_center()
            .gap(px(2.0))
            .py_2()
            .accessibility_label(label())
            .selected(selected.clone())
            .on_press(move || go(target.clone()))
            .text_color(move || if selected() { tokens::primary() } else { tokens::muted_foreground() })
            .child(icon(which, 20.0))
            .child(text(label()).text_size(px(10.5)).font_weight(FontWeight::MEDIUM))
    };
    view()
        .flex_row()
        .bg(move || tokens::sidebar())
        .border_t_1()
        .border_color(move || tokens::border())
        .pb_safe_area()
        .child(tab(Icon::Home, || t!("nav.home"), Route::Home))
        .child(tab(Icon::Search, || t!("nav.search"), Route::Search))
        .child(tab(Icon::Library, || t!("nav.library"), Route::Library))
        .child(tab(Icon::Collection, || t!("nav.playlists"), Route::Playlists))
        .child(tab(Icon::Palette, || t!("nav.skins"), Route::Skins))
        .child(tab(Icon::Settings, || t!("nav.settings"), Route::Settings))
}
