//! The app's frame: the sidebar (icons only on narrow windows or when
//! collapsed, a tab bar on phones), the current page, and the player of the
//! user's choice. On the desktops the window has no system title bar: the
//! traffic lights sit over the sidebar, beside its toggle and the back /
//! forward buttons, which walk the pages visited.

use std::cell::Cell;

use nsh_base::button as base_button;
use nsh_core::{element::desktop::title_bar, prelude::*};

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
    /// Recently played.
    History,
    Playlist(String),
    /// Every playlist: Anyamp's and the sources'.
    Playlists,
    /// A source's playlist: the source's id, the playlist's id there.
    RemotePlaylist(String, String),
    Video,
    /// The track as a record on a turntable.
    Dj,
    /// Live radio: the world map, search and saved stations.
    Radio,
    Sources,
    Skins,
    Settings,
}

thread_local! {
    static ROUTE: Cell<Option<Signal<Route>>> = const { Cell::new(None) };
    static NOW_PLAYING: Cell<Option<Signal<bool>>> = const { Cell::new(None) };
    /// The pages visited before the current one (newest last), and those
    /// left by going back (the next one last).
    static HISTORY: Cell<Option<Signal<History>>> = const { Cell::new(None) };
    /// The sidebar opened wide on a narrow window (until it closes).
    static NARROW_OPEN: Cell<Option<Signal<bool>>> = const { Cell::new(None) };
    /// The Visualizer's stage fills the window, in full screen.
    static STAGE_FULL: Cell<Option<Signal<bool>>> = const { Cell::new(None) };
}

#[derive(Clone, Debug, Default, PartialEq)]
struct History {
    back: Vec<Route>,
    forward: Vec<Route>,
}

/// Most pages remembered to go back to.
const HISTORY_MAX: usize = 100;

fn history() -> Signal<History> {
    HISTORY.with(|h| h.get()).expect("the shell makes the history")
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

/// Goes to `route`, remembering the page it leaves to go back to.
pub fn go(route: Route) {
    let current = untracked(route_signal);
    let from = current.get_untracked();
    if from == route {
        return;
    }
    history().update(|h| {
        h.back.push(from);
        if h.back.len() > HISTORY_MAX {
            h.back.remove(0);
        }
        h.forward.clear();
    });
    current.set(route);
}

/// Whether there is a page to go back / forward to (tracked).
pub fn can_go_back() -> bool {
    history().with(|h| !h.back.is_empty())
}

pub fn can_go_forward() -> bool {
    history().with(|h| !h.forward.is_empty())
}

/// Goes back to the page before.
pub fn go_back() {
    let current = route_signal();
    let mut to = None;
    history().update(|h| {
        if let Some(r) = h.back.pop() {
            h.forward.push(current.get_untracked());
            to = Some(r);
        }
    });
    if let Some(r) = to {
        current.set(r);
    }
}

/// Goes forward again to the page left by going back.
pub fn go_forward() {
    let current = route_signal();
    let mut to = None;
    history().update(|h| {
        if let Some(r) = h.forward.pop() {
            h.back.push(current.get_untracked());
            to = Some(r);
        }
    });
    if let Some(r) = to {
        current.set(r);
    }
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
    match width_class() {
        Width::Phone => 0.0,
        _ if sidebar_compact() => 64.0,
        _ => 236.0,
    }
}

/// The height of the window's title row (the traffic lights' row): the
/// sidebar's top, where its toggle and the back / forward buttons are.
pub const TITLE_ROW: f32 = 52.0;

/// How far down the page starts (tracked): under the title row where the
/// system's title bar is hidden (or the row's buttons would cover it).
/// Phones have no such row: the tab bar is their way around.
pub fn content_top() -> f32 {
    let bar = title_bar().top.0;
    if bar > 0.0 {
        bar
    } else if width_class() == Width::Phone {
        0.0
    } else if sidebar_compact() {
        TITLE_ROW
    } else {
        0.0
    }
}

/// The window's width class (tracked).
fn width_class() -> Width {
    let w = window().width.0;
    if w < 640.0 {
        Width::Phone
    } else if w < 980.0 {
        Width::Narrow
    } else {
        Width::Wide
    }
}

/// Whether the sidebar shows its icons alone (tracked): collapsed by the
/// user on wide windows; on narrow ones, unless opened for the moment.
pub fn sidebar_compact() -> bool {
    match width_class() {
        Width::Wide => settings::get(|s| s.sidebar_collapsed),
        _ => !NARROW_OPEN.with(|n| n.get()).is_some_and(|n| n.get()),
    }
}

/// Collapses the sidebar to its icons, or opens it, the page sliding over
/// with it.
pub fn toggle_sidebar() {
    motion::relayout(motion::BASE);
    if untracked(width_class) == Width::Wide {
        settings::update(|s| s.sidebar_collapsed = !s.sidebar_collapsed);
    } else if let Some(n) = NARROW_OPEN.with(|n| n.get()) {
        n.update(|o| *o = !*o);
    }
}

/// Whether the Visualizer's stage fills the window, in full screen
/// (tracked): [`crate::pages::video::full_stage`] shows while it does.
pub fn stage_full() -> bool {
    STAGE_FULL.with(|f| f.get()).is_some_and(|s| s.get())
}

/// Shows the Visualizer's stage in full screen, or back in its page.
pub fn set_stage_full(full: bool) {
    if let Some(s) = STAGE_FULL.with(|f| f.get()) {
        s.set(full);
    }
}

/// How far below the top the Video view's stage starts.
pub const STAGE_TOP: f32 = 132.0;

/// The Video view's stage in the window: left, top, right and bottom
/// insets (tracked), where the video player sits while the view is open.
pub fn stage_frame() -> (f32, f32, f32, f32) {
    if stage_full() {
        return (0.0, 0.0, 0.0, 0.0);
    }
    let g = crate::pages::gutter();
    let phone = window().width.0 < 640.0;
    // The player bar's height (shorter on phones), and the tab bar's.
    let bar = if phone { 72.0 } else { 88.0 };
    let tabs = if phone { 58.0 } else { 0.0 };
    (sidebar_width() + g, content_top() + STAGE_TOP, g, bar + tabs + g)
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
    HISTORY.with(|h| h.set(Some(signal(History::default()))));
    NARROW_OPEN.with(|n| n.set(Some(signal(false))));
    STAGE_FULL.with(|f| f.set(Some(signal(false))));
    crate::deck::init();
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
    let width = computed(width_class);
    let compact = computed(sidebar_compact);
    let mode = computed(|| settings::get(|s| s.player_mode));
    // Space plays and pauses, as in media players: not while typing in a
    // field, and over a button the pointer pressed (the keyboard's focus
    // keeps its Space). While a hidden provider page holds the keyboard it
    // hands Space over instead ([`crate::plugins::webapp`]).
    on_key_with(
        "space",
        KeyOptions {
            when: nsh_core::keymap::When::NotEditing,
            over_focused: nsh_core::keymap::OverFocused::Pointer,
            ..KeyOptions::default()
        },
        |_| crate::player::toggle(),
    );
    // Next, previous and stop. While a hidden provider page holds the
    // keyboard, mod+←/→ (keys that edit text, so these stay silent) are
    // handed over by the page ([`crate::plugins::webapp`]).
    on_key("mod+right", |_| crate::player::next());
    on_key("mod+left", |_| crate::player::previous());
    on_key("mod+.", |_| crate::player::stop());
    on_key("mod+shift+w", |_| toggle_player_mode());
    on_key("mod+k", |_| go(Route::Search));
    on_key("mod+,", |_| go(Route::Settings));
    on_key("mod+y", |_| go(Route::History));
    on_key("mod+shift+r", |_| go(Route::Radio));
    on_key("mod+[", |_| go_back());
    on_key("mod+]", |_| go_forward());
    on_key("mod+alt+s", |_| toggle_sidebar());
    view()
        .flex_1()
        .flex_row()
        .on_file_drop(|e: &FileDropEvent| {
            let uris = e.uris.clone();
            crate::ui::root::spawn_task(skins::install_dropped(uris));
        })
        .child(when(move || width.get() != Width::Phone, move || sidebar(move || compact.get())))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .child(glow())
                // The title row over the page: the window moves by it.
                .child(view().h(move || px(content_top())).window_drag(true))
                .child(content())
                // Slides down under Now Playing as it opens, and back up. It
                // stays with the Winamp player too, its bolt lit.
                .child(view().bind_translate_y(&bar_shift()).child(crate::pages::player_bar::player_bar()))
                .child(when(move || width.get() == Width::Phone, tab_bar)),
        )
        // Phones go around by the tab bar: no back / forward over the page.
        .child(when(move || width.get() != Width::Phone, title_controls))
        .child(when(now_playing_open, crate::pages::now_playing::now_playing))
        .child(when(move || mode.get() == PlayerMode::Winamp, crate::pages::winamp::winamp))
        // Over everything of the shell: the Visualizer's stage in full
        // screen, while its page is the one open.
        .child(when(|| stage_full() && route() == Route::Video, crate::pages::video::full_stage))
        // The Visualizer's full screen has its own Escape.
        .child(when(|| crate::windows::is_full_screen() == Some(true) && !stage_full(), full_screen_escape))
}

/// Escape leaves the window's full screen, however it went in (the green
/// button, the system's menu). Bound only while the window is in full
/// screen, so Escape otherwise stays with what takes it (a sheet, a
/// field); a dialog or Now Playing opened in full screen binds its own
/// Escape later, which comes first.
fn full_screen_escape() -> impl IntoElement {
    on_key("escape", |_| escape_full_screen());
    view().absolute().size(px(0.0))
}

/// What Escape does when nothing else takes it: the Visualizer's full
/// screen closes, else the window leaves full screen; out of full screen,
/// nothing. A binding that holds Escape for something it may not have (a
/// track list's selection) and a hidden provider page that held the
/// keyboard ([`crate::plugins::webapp`]) hand it here.
pub fn escape_full_screen() {
    if stage_full() {
        set_stage_full(false);
    } else {
        crate::windows::leave_full_screen();
    }
}

/// The theme's glow: a wash of the gradient's first color behind the top
/// of the pages, when the theme has one.
fn glow() -> impl IntoElement {
    when(tokens::glow_on, || {
        view()
            .absolute()
            .top(px(0.0))
            .left(px(0.0))
            .right(px(0.0))
            .h(px(360.0))
            .pointer_events(PointerEvents::None)
            .bg_linear_to_b()
            .gradient_from(move || tokens::brand_from().opacity(0.16))
            .gradient_via(move || tokens::brand_via().opacity(0.05))
            .gradient_to(move || tokens::brand_via().opacity(0.0))
            .bind_motion(&motion::entering(motion::rise(0.0, motion::SLOWER, 0.0)))
    })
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
                    Route::History => pages::history::page().into_element(),
                    Route::Playlist(id) => pages::playlist::page(id).into_element(),
                    Route::Playlists => pages::playlists::page().into_element(),
                    Route::RemotePlaylist(source, id) => pages::remote_playlist::page(source, id).into_element(),
                    Route::Video => pages::video::page().into_element(),
                    Route::Dj => pages::dj::page().into_element(),
                    Route::Radio => pages::radio::page().into_element(),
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
        // Its width moves with the layout ([`toggle_sidebar`]).
        .w(move || px(if compact() { 64.0 } else { 236.0 }))
        // A theme's picture shows through it, faintly.
        .bg(move || if crate::backdrops::on() { tokens::sidebar().opacity(0.82) } else { tokens::sidebar() })
        .border_r_1()
        .border_color(move || tokens::border())
        .pt_safe_area()
        // Under the traffic lights and the row's buttons; the window moves
        // by it.
        .child(view().h(px(TITLE_ROW)).window_drag(true))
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
                    .child(nav_item(Icon::Radio, || t!("nav.radio"), Route::Radio, compact))
                    .child(nav_item(Icon::History, || t!("nav.history"), Route::History, compact))
                    .child(nav_item(Icon::Queue, || t!("nav.queue"), Route::Queue, compact))
                    .child(nav_item(Icon::Waves, || t!("nav.video"), Route::Video, compact))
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
}

/// The title row's buttons, after the traffic lights: the sidebar's
/// toggle and back / forward. NSH's `TitleBar` keeps them clear of the
/// window's controls (moving aside as they come and go in full screen),
/// moves the window by the rest of the row and zooms it on a double click.
fn title_controls() -> impl IntoElement {
    let nav = |which: Icon, label: String, enabled: fn() -> bool, press: fn()| {
        icon_button(which, label, Variant::Ghost, Size::Sm, press)
            .disabled(move || !enabled())
            .opacity(move || if enabled() { 1.0_f32 } else { 0.4 })
    };
    nsh_base::title_bar()
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .h(px(TITLE_ROW))
        .pt_safe_area()
        .gap(px(2.0))
        .child(
            icon_button(Icon::Sidebar, t!("nav.toggle_sidebar"), Variant::Ghost, Size::Sm, toggle_sidebar)
                .selected(move || !sidebar_compact())
                .ml(px(8.0))
                .mr(px(6.0)),
        )
        .child(nav(Icon::ChevronLeft, t!("nav.back"), can_go_back, go_back))
        .child(nav(Icon::ChevronRight, t!("nav.forward"), can_go_forward, go_forward))
}

/// The pages a phone reaches from the tab bar's More sheet: all but the
/// four with tabs of their own.
const MORE: [(Icon, fn() -> String, Route); 8] = [
    (Icon::Collection, || t!("nav.playlists"), Route::Playlists),
    (Icon::History, || t!("nav.history"), Route::History),
    (Icon::Queue, || t!("nav.queue"), Route::Queue),
    (Icon::Waves, || t!("nav.video"), Route::Video),
    (Icon::Disc, || t!("nav.dj"), Route::Dj),
    (Icon::Puzzle, || t!("nav.sources"), Route::Sources),
    (Icon::Palette, || t!("nav.skins"), Route::Skins),
    (Icon::Settings, || t!("nav.settings"), Route::Settings),
];

/// Whether the page is one of the More sheet's (tracked).
fn route_in_more() -> bool {
    MORE.iter().any(|(_, _, target)| route_is(target))
}

/// The phone's tab bar: four pages and More, whose sheet rises with the
/// rest, so every page is a tap or two away.
fn tab_bar() -> impl IntoElement {
    let more_open = signal(false);
    let tab = |which: Icon, label: fn() -> String, selected: std::rc::Rc<dyn Fn() -> bool>, press: std::rc::Rc<dyn Fn()>| {
        let shown = selected.clone();
        base_button()
            .flex_1()
            .min_h(px(48.0))
            .items_center()
            .justify_center()
            .gap(px(2.0))
            .py_2()
            .accessibility_label(label())
            .selected(move || selected())
            .on_press(move || press())
            .cursor_pointer()
            .transition_all()
            .duration(motion::INSTANT)
            .active(|s| s.scale(0.94))
            .focus_visible(|s| s.outline(px(2.0)).outline_color(move || tokens::ring()))
            .text_color(move || if shown() { tokens::primary() } else { tokens::muted_foreground() })
            .child(icon(which, 20.0))
            .child(text(label()).text_size(px(10.5)).font_weight(FontWeight::MEDIUM).number_of_lines(1))
    };
    let page = |which: Icon, label: fn() -> String, target: Route| {
        let selected = {
            let target = target.clone();
            std::rc::Rc::new(move || route_is(&target)) as std::rc::Rc<dyn Fn() -> bool>
        };
        tab(which, label, selected, std::rc::Rc::new(move || go(target.clone())))
    };
    view()
        .test_id("tab-bar")
        .flex_row()
        .bg(move || tokens::sidebar())
        .border_t_1()
        .border_color(move || tokens::border())
        .pb_safe_area()
        .child(page(Icon::Home, || t!("nav.home"), Route::Home))
        .child(page(Icon::Search, || t!("nav.search"), Route::Search))
        .child(page(Icon::Library, || t!("nav.library"), Route::Library))
        .child(page(Icon::Radio, || t!("nav.radio"), Route::Radio))
        .child(tab(
            Icon::More,
            || t!("nav.more"),
            std::rc::Rc::new(move || more_open.get() || route_in_more()),
            std::rc::Rc::new(move || more_open.set(true)),
        ))
        .child(more_sheet(more_open))
}

/// The More sheet: the pages without a tab, as rows a thumb can hit.
fn more_sheet(open: Signal<bool>) -> impl IntoElement {
    let row = move |which: Icon, label: fn() -> String, target: Route| {
        let selected = {
            let target = target.clone();
            move || route_is(&target)
        };
        base_button()
            .on_press(move || {
                go(target.clone());
                open.set(false);
            })
            .selected(selected.clone())
            .accessibility_label(label())
            .flex_row()
            .items_center()
            .gap_3()
            .min_h(px(48.0))
            .px(px(14.0))
            .rounded(move || tokens::radius_sm())
            .cursor_pointer()
            .transition_all()
            .duration(motion::INSTANT)
            .hover(|s| s.bg(move || tokens::hover()))
            .active(|s| s.bg(move || tokens::pressed()).scale(0.98))
            .focus_visible(|s| s.outline(px(2.0)).outline_color(move || tokens::ring()))
            .style_with({
                let selected = selected.clone();
                move |s| {
                    if selected() {
                        s.bg(move || tokens::accent()).text_color(move || tokens::accent_foreground())
                    } else {
                        s.text_color(move || tokens::foreground())
                    }
                }
            })
            .child(icon(which, 20.0))
            .child(text(label()).text_size(px(15.0)).font_weight(FontWeight::MEDIUM).number_of_lines(1).flex_1())
    };
    nsh_base::sheet()
        .open(move || Some(open.get()))
        .close_on_swipe(true)
        .on_open_change(move |e: &nsh_base::SheetEvent| {
            if let nsh_base::SheetEvent::OpenChange(next, _) = e {
                open.set(*next);
            }
        })
        .backdrop_style(move |s| s.bg(tokens::scrim()))
        .child(
            view()
                .test_id("more-sheet")
                .role(AccessibilityRole::Menu)
                .bg(move || tokens::popover())
                .rounded_t(move || tokens::radius_xl())
                .border_t_1()
                .border_color(move || tokens::border())
                .shadow_xl()
                .px_3()
                .pt_2()
                .pb_safe_area_plus(px(12.0))
                .gap(px(2.0))
                // The grabber: the sheet follows a swipe down.
                .child(view().self_center().w(px(36.0)).h(px(5.0)).mb_2().rounded_full().bg(move || tokens::border()))
                .children(MORE.iter().map(|(which, label, target)| row(*which, *label, target.clone()).into_element())),
        )
}
