//! Radio: live stations from Radio Browser. *Explore* is a world map (drag
//! to move, wheel or the buttons to zoom) with a dot per station and the
//! countries shaded by how many they have, beside a list of what the map
//! looks at: the stations in view, a country's (a country pressed), or a
//! search's. A dot pressed plays its station; a row pressed plays its
//! station with the list as the queue. *Saved* lists the stations kept with
//! the heart.

use std::{collections::HashSet, f32::consts::PI, time::Duration};

use nsh_base::button as base_button;
use nsh_core::{
    canvas::{CanvasTextAlign, CanvasTextBaseline, FillRule, LineJoin, Num, PathOp},
    prelude::*,
};

use crate::{
    player::{self, Status},
    radio::{
        self, Station,
        map::{self, Camera},
    },
    remote::Load,
    ui::{
        button::{Size, Variant, button, icon_button},
        controls::{Segment, artwork, badge, empty_state, page_header, segmented, spinner, text_field},
        icons::{Icon, icon, icon_bound},
        motion, toast, tokens,
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tab {
    Explore,
    Saved,
}

/// Row height of the station lists.
const ROW: f32 = 60.0;
/// How near (points) a press must be to a dot to be on it.
const HIT: f32 = 9.0;
/// Most stations the "on the map" list shows.
const IN_VIEW_MAX: usize = 150;

/// What the page shows, kept while the user is elsewhere.
#[derive(Clone, Copy)]
struct State {
    tab: Signal<Tab>,
    query: Signal<String>,
    results: Signal<Load<Vec<Station>>>,
    /// The (query) the results are for.
    searched: Stored<String>,
    camera: Signal<Camera>,
    /// The camera once it stops moving: the list and the area's stations
    /// follow it.
    settled: Signal<Camera>,
    country: Signal<Option<String>>,
    country_list: Signal<Load<Vec<Station>>>,
    /// The station under the pointer, and the one pressed on the map.
    hovered: Signal<Option<String>>,
    picked: Signal<Option<String>>,
    /// Counts searches, flights and area loads: only the newest one acts.
    search_gen: Stored<u64>,
    flight_gen: Stored<u64>,
    /// The places whose stations were asked for: center and radius.
    asked: Stored<Vec<((f32, f32), f32)>>,
}

thread_local! {
    static STATE: std::cell::Cell<Option<State>> = const { std::cell::Cell::new(None) };
}

fn state() -> State {
    STATE.with(|c| match c.get() {
        Some(s) => s,
        None => {
            let s = crate::ui::root::run(|| State {
                tab: signal(Tab::Explore),
                query: signal(String::new()),
                results: signal(Load::Idle),
                searched: stored(String::new()),
                camera: signal(Camera::default()),
                settled: signal(Camera::default()),
                country: signal(None),
                country_list: signal(Load::Idle),
                hovered: signal(None),
                picked: signal(None),
                search_gen: stored(0),
                flight_gen: stored(0),
                asked: stored(Vec::new()),
            });
            c.set(Some(s));
            s
        }
    })
}

pub fn page() -> impl IntoElement {
    let st = state();
    radio::load_world();
    search_as_typed(st);
    load_the_area(st);
    let tabs = vec![
        Segment { value: Tab::Explore, label: Box::new(|| t!("radio.explore")), icon: Some(Icon::Globe) },
        Segment { value: Tab::Saved, label: Box::new(|| t!("radio.saved")), icon: Some(Icon::Heart) },
    ];
    view()
        .flex_1()
        .min_h(px(0.0))
        .child(
            view()
                .px(move || px(super::gutter()))
                .pt_safe_area_plus(px(28.0))
                .pb_4()
                .gap_4()
                .child(page_header(
                    t!("nav.radio"),
                    Some(Box::new(|| t!("radio.subtitle"))),
                    vec![segmented(tabs, move || st.tab.get(), move |t| st.tab.set(t)).into_element()],
                ))
                .child(when(move || st.tab.get() == Tab::Explore, move || {
                    text_field(st.query, t!("radio.search_placeholder"), false, Some(Icon::Search)).max_w(px(560.0))
                })),
        )
        .child(
            view().flex_1().min_h(px(0.0)).px(move || px(super::gutter())).pb(move || px(super::gutter())).child(dynamic(move || match st.tab.get() {
                Tab::Explore => untracked(move || explore(st).into_element()),
                Tab::Saved => untracked(move || saved_list().into_element()),
            })),
        )
}

/// Searches a moment after the user stops typing; a newer query wins. A
/// search that failed tries again once the device is back online.
fn search_as_typed(st: State) {
    effect(move || {
        let q = st.query.get().trim().to_owned();
        let online = network().online();
        let failed = untracked(|| matches!(st.results.get(), Load::Failed(_)));
        if st.searched.get() == q && (!failed || !online) {
            return;
        }
        st.searched.replace(q.clone());
        let mine = st.search_gen.with(|g| {
            *g += 1;
            *g
        });
        if q.is_empty() {
            st.results.set(Load::Idle);
            return;
        }
        st.results.set(Load::Loading);
        crate::ui::root::spawn_task(async move {
            timer(Duration::from_millis(350)).await;
            if st.search_gen.get() != mine {
                return;
            }
            let answer = radio::search(q).await;
            if st.search_gen.get() != mine {
                return;
            }
            st.results.set(match answer {
                Ok(found) => {
                    radio::add_to_map(&found);
                    frame_results(st, &found);
                    Load::Ready(found)
                }
                Err(e) => Load::Failed(e),
            });
        });
    });
}

/// Moves the map to show where a search's stations are (those with a
/// place; the whole world when they are all over it).
fn frame_results(st: State, found: &[Station]) {
    let points: Vec<(f32, f32)> = found.iter().take(40).filter_map(|s| s.geo).map(|(lon, lat)| map::project(lon, lat)).collect();
    if points.is_empty() {
        return;
    }
    let bounds = points.iter().fold((f32::MAX, f32::MAX, f32::MIN, f32::MIN), |b, p| (b.0.min(p.0), b.1.min(p.1), b.2.max(p.0), b.3.max(p.1)));
    // A single place: not as close as a street.
    let pad = 0.01;
    let cam = st.camera.get_untracked();
    let to = cam.fitting((bounds.0 - pad, bounds.1 - pad, bounds.2 + pad, bounds.3 + pad));
    fly(st, Camera { zoom: to.zoom.min(8.0), ..to }.clamped());
}

/// Settles the camera a moment after it stops moving, and asks for the
/// stations of the place it settles on once it is close enough to see one.
fn load_the_area(st: State) {
    let moves = stored(0_u64);
    effect(move || {
        let cam = st.camera.get();
        let mine = moves.with(|m| {
            *m += 1;
            *m
        });
        crate::ui::root::spawn_task(async move {
            timer(Duration::from_millis(220)).await;
            if moves.get() == mine {
                st.settled.set(cam);
            }
        });
    });
    effect(move || {
        let cam = st.settled.get();
        if cam.w <= 0.0 || cam.zoom < 2.5 {
            return;
        }
        let (center, radius) = cam.area();
        let radius = radius.min(2500.0);
        // Already asked for (about) this place.
        let known = st.asked.with(|a| a.iter().any(|(c, r)| *r >= radius * 0.8 && map::distance_km(*c, center) < r * 0.4));
        if known {
            return;
        }
        st.asked.with(|a| {
            a.push((center, radius));
            if a.len() > 200 {
                a.remove(0);
            }
        });
        crate::ui::root::spawn_task(async move {
            match radio::near(center.0, center.1, radius, 400).await {
                Ok(found) => radio::add_to_map(&found),
                Err(e) => log::warn!("radio: the area's stations: {e}"),
            }
        });
    });
}

/// Moves the camera to `to`, gliding (at once with reduced motion).
fn fly(st: State, to: Camera) {
    let mine = st.flight_gen.with(|g| {
        *g += 1;
        *g
    });
    let from = st.camera.get_untracked();
    if reduce_motion() || from.w <= 0.0 {
        st.camera.set(to);
        return;
    }
    crate::ui::root::spawn_task(async move {
        let steps = (motion::SLOW / 16.0).ceil() as u32;
        // The zoom glides in its logarithm, so it feels even.
        let (z0, z1) = (from.zoom.ln(), to.zoom.ln());
        for i in 1..=steps {
            timer(Duration::from_millis(16)).await;
            if st.flight_gen.get() != mine {
                return;
            }
            let p = i as f32 / steps as f32;
            // The app's settle curve, near enough: a quick start, a soft end.
            let e = 1.0 - (1.0 - p).powi(3);
            let now = st.camera.get_untracked();
            st.camera.set(Camera {
                cx: from.cx + (to.cx - from.cx) * e,
                cy: from.cy + (to.cy - from.cy) * e,
                zoom: (z0 + (z1 - z0) * e).exp(),
                w: now.w,
                h: now.h,
            });
        }
    });
}

/// Stops a flight (the user took the map).
fn land(st: State) {
    st.flight_gen.with(|g| *g += 1);
}

/// Picks a country: its stations in the list, the map on it. `None` leaves it.
fn pick_country(st: State, code: Option<String>) {
    st.country.set(code.clone());
    let Some(code) = code else {
        st.country_list.set(Load::Idle);
        return;
    };
    if let Some(c) = map::country(&code) {
        let cam = st.camera.get_untracked();
        fly(st, cam.fitting(c.bounds));
    }
    st.country_list.set(Load::Loading);
    crate::ui::root::spawn_task(async move {
        let answer = radio::by_country(code.clone()).await;
        // Another country was picked meanwhile.
        if st.country.get_untracked().as_deref() != Some(code.as_str()) {
            return;
        }
        st.country_list.set(match answer {
            Ok(list) => {
                radio::add_to_map(&list);
                Load::Ready(list)
            }
            Err(e) => Load::Failed(e),
        });
    });
}

/// What the list shows.
#[derive(Clone, Debug, PartialEq)]
enum Listing {
    Search(Load<Vec<Station>>),
    Country(String, Load<Vec<Station>>),
    InView(Vec<Station>),
}

fn listing(st: State) -> Listing {
    if !st.query.with(|q| q.trim().is_empty()) {
        return Listing::Search(st.results.get());
    }
    if let Some(code) = st.country.get() {
        return Listing::Country(code, st.country_list.get());
    }
    let cam = st.settled.get();
    let (l, t, r, b) = cam.visible();
    let mut in_view: Vec<Station> = radio::on_map().with(|m| {
        m.values()
            .filter(|s| {
                s.geo.is_some_and(|(lon, lat)| {
                    let (x, y) = map::project(lon, lat);
                    x >= l && x <= r && y >= t && y <= b
                })
            })
            .cloned()
            .collect()
    });
    in_view.sort_by(|a, b| b.clicks.cmp(&a.clicks).then_with(|| a.name.cmp(&b.name)));
    in_view.truncate(IN_VIEW_MAX);
    Listing::InView(in_view)
}

fn explore(st: State) -> impl IntoElement {
    let wide = computed(|| window().width.0 - crate::shell::sidebar_width() > 900.0);
    let listed = computed(move || listing(st));
    let stations = computed(move || match listed.get() {
        Listing::Search(Load::Ready(l)) | Listing::Country(_, Load::Ready(l)) | Listing::InView(l) => l,
        _ => Vec::new(),
    });
    view()
        .flex_1()
        .min_h(px(0.0))
        .gap_4()
        .style_with(move |s| if wide.get() { s.flex_row() } else { s.flex_col() })
        .child(
            map_view(st, stations)
                .style_with(move |s| if wide.get() { s.flex_1().min_w(px(0.0)) } else { s.h(px(320.0)).flex_shrink_0() }),
        )
        .child(
            crate::ui::controls::card()
                .overflow_hidden()
                .style_with(move |s| if wide.get() { s.w(px(360.0)) } else { s.flex_1().min_h(px(0.0)) })
                .bind_motion(&motion::entering(motion::rise(8.0, motion::SLOW, 0.06)))
                .child(list_header(st, listed))
                .child(dynamic(move || {
                    let l = listed.get();
                    untracked(move || list_body(st, l, stations).into_element())
                })),
        )
}

fn list_header(st: State, listed: Memo<Listing>) -> impl IntoElement {
    let title = move || match listed.get() {
        Listing::Search(_) => t!("radio.results", query = st.query.get().trim().to_owned()),
        Listing::Country(code, _) => {
            map::country(&code).map(|c| c.name(radio::portuguese()).to_owned()).unwrap_or(code)
        }
        Listing::InView(_) => t!("radio.on_map"),
    };
    let subtitle = move || match listed.get() {
        Listing::Search(Load::Ready(l)) => crate::ui::counted("radio.count", l.len()),
        Listing::Country(code, _) => radio::count_of(&code).map(|n| crate::ui::counted("radio.count", n as usize)).unwrap_or_default(),
        Listing::InView(_) => t!("radio.on_map_hint"),
        _ => String::new(),
    };
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .px_4()
        .pt_4()
        .pb_2()
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .gap(px(2.0))
                .child(text(title).text_size(px(15.0)).font_weight(FontWeight::BOLD).number_of_lines(1))
                .child(text(subtitle).text_size(px(12.0)).number_of_lines(2).text_color(move || tokens::muted_foreground())),
        )
        .child(when(move || matches!(listed.get(), Listing::Country(..)), move || {
            icon_button(Icon::Close, t!("radio.leave_country"), Variant::Ghost, Size::Sm, move || pick_country(st, None))
        }))
}

fn list_body(st: State, listed: Listing, stations: Memo<Vec<Station>>) -> AnyElement {
    let loading = || view().items_center().pt(px(48.0)).child(spinner(26.0)).into_element();
    let failed = |e: String, retry: Box<dyn Fn()>| {
        empty_state(
            Icon::Alert,
            t!("radio.failed"),
            e,
            Some(button(t!("radio.retry"), Some(Icon::Refresh), Variant::Outline, Size::Md, move || retry()).into_element()),
        )
        .into_element()
    };
    match listed {
        Listing::Search(Load::Loading | Load::Idle) | Listing::Country(_, Load::Loading | Load::Idle) => loading(),
        Listing::Search(Load::Failed(e)) => failed(e, Box::new(move || {
            // The search's effect runs again and asks again.
            st.searched.replace(String::new());
            st.query.update(|_| {});
        })),
        Listing::Country(code, Load::Failed(e)) => failed(e, Box::new(move || pick_country(st, Some(code.clone())))),
        Listing::Search(Load::Ready(l)) if l.is_empty() => {
            empty_state(Icon::Radio, t!("radio.none_title"), t!("radio.none_body"), None).into_element()
        }
        Listing::Country(_, Load::Ready(l)) if l.is_empty() => {
            empty_state(Icon::Radio, t!("radio.country_empty_title"), t!("radio.country_empty_body"), None).into_element()
        }
        Listing::InView(l) if l.is_empty() => match radio::world_state() {
            Load::Failed(e) => failed(e, Box::new(radio::load_world)),
            Load::Ready(()) => empty_state(Icon::Globe, t!("radio.area_empty_title"), t!("radio.area_empty_body"), None).into_element(),
            _ => loading(),
        },
        _ => station_list(stations).into_element(),
    }
}

/// A virtualized list of stations: a row pressed plays it, with the list as
/// the queue.
fn station_list(stations: Memo<Vec<Station>>) -> impl IntoElement {
    virtual_list(move || stations.with(Vec::len), move |at| station_row(stations, at))
        .keys(move || stations.with(|l| l.iter().map(|s| s.uuid.clone()).collect::<Vec<_>>()))
        .estimated_item_size(px(ROW))
        .content_padding(px(6.0))
        .flex_1()
}

fn station_row(stations: Memo<Vec<Station>>, at: Position) -> impl IntoElement {
    let station = computed(move || stations.with(|l| l.get(at.index()).cloned()));
    let field = move |f: fn(&Station) -> String| move || station.with(|s| s.as_ref().map(f).unwrap_or_default());
    let uuid = move || station.with(|s| s.as_ref().map(|s| s.uuid.clone()).unwrap_or_default());
    let current = move || radio::playing().is_some_and(|p| p == uuid());
    let saved = move || radio::is_saved(&uuid());
    let first = untracked(|| at.index());
    let entering = (first < motion::STAGGER_ROWS).then(|| motion::entering(motion::rise(6.0, motion::SLOW, motion::wave_delay(first))));
    let play = move || {
        if current() {
            return player::toggle();
        }
        let list = stations.get_untracked();
        let index = untracked(|| at.index());
        if let Some(s) = list.get(index) {
            let st = state();
            st.picked.set(Some(s.uuid.clone()));
            // A search's result: the map goes to it (the stations in view
            // stay put, as the list follows the map).
            if !st.query.with_untracked(|q| q.trim().is_empty())
                && let Some((lon, lat)) = s.geo
            {
                fly(st, st.camera.get_untracked().centered_on(map::project(lon, lat), 4.0));
            }
        }
        radio::play_list(&list, index);
    };
    let mut row = base_button()
        .flex_row()
        .items_center()
        .gap_3()
        .mx_2()
        .px_2()
        .h(px(ROW - 4.0))
        .my(px(2.0))
        .rounded(move || tokens::radius_sm())
        .cursor_pointer()
        .group()
        .accessibility_label(move || Some(SharedString::from(t!("radio.play_station", name = field(|s| s.name.clone())()))))
        .on_press(play)
        .transition_colors()
        .duration(motion::INSTANT)
        .hover(|s| s.bg(move || tokens::hover()))
        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || tokens::ring()))
        .style_when(current, |s| s.bg(move || tokens::accent()))
        .child(
            view()
                .child(artwork(move || station.with(|s| s.as_ref().and_then(|s| s.track().artwork)), 40.0, 8.0))
                .child(
                    // Play over the cover on hover; the playing one's bars.
                    view()
                        .absolute()
                        .inset_0()
                        .rounded(px(8.0))
                        .items_center()
                        .justify_center()
                        .bg(move || tokens::scrim())
                        .text_color(move || tokens::brand_foreground())
                        .opacity(0.0)
                        .transition_opacity()
                        .duration(motion::FAST)
                        .group_hover(|s| s.opacity(1.0))
                        .style_when(current, |s| s.opacity(1.0))
                        .child(icon_bound(
                            move || if current() && matches!(player::status(), Status::Playing | Status::Loading) { Icon::Pause } else { Icon::Play },
                            16.0,
                        )),
                ),
        )
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .gap(px(2.0))
                .child(
                    text(field(|s| s.name.clone()))
                        .text_size(px(13.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .number_of_lines(1)
                        .text_color(move || if current() { tokens::primary() } else { tokens::foreground() }),
                )
                .child(
                    text(field(|s| {
                        [s.place(), s.genres()].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" · ")
                    }))
                    .text_size(px(12.0))
                    .number_of_lines(1)
                    .text_color(move || tokens::muted_foreground()),
                ),
        )
        .child(save_button(move || station.get_untracked(), saved, Size::Sm));
    if let Some(m) = entering {
        row = row.bind_motion(&m);
    }
    row
}

/// The heart: saves the station, or forgets it.
fn save_button(station: impl Fn() -> Option<Station> + 'static, saved: impl Fn() -> bool + Copy + 'static, size: Size) -> impl IntoElement {
    base_button()
        .size(px(if size == Size::Sm { 30.0 } else { 36.0 }))
        .flex_shrink_0()
        .rounded_full()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .selected(saved)
        .transition_all()
        .duration(motion::FAST)
        .hover(|s| s.bg(move || tokens::hover()))
        .active(|s| s.scale(0.9))
        .focus_visible(|s| s.outline(px(2.0)).outline_color(move || tokens::ring()))
        .accessibility_label(move || Some(SharedString::from(if saved() { t!("radio.unsave") } else { t!("radio.save") })))
        .text_color(move || if saved() { tokens::primary() } else { tokens::muted_foreground() })
        .on_press(move || {
            if let Some(s) = station() {
                if radio::toggle_saved(&s) {
                    toast::success(t!("radio.saved_toast", name = s.name));
                } else {
                    toast::info(t!("radio.unsaved_toast", name = s.name));
                }
            }
        })
        .child(icon_bound(move || if saved() { Icon::HeartFilled } else { Icon::Heart }, if size == Size::Sm { 16.0 } else { 18.0 }))
}

fn saved_list() -> impl IntoElement {
    let stations = computed(radio::saved);
    view().flex_1().min_h(px(0.0)).child(dynamic(move || {
        if stations.with(Vec::is_empty) {
            untracked(|| {
                empty_state(Icon::Heart, t!("radio.saved_empty_title"), t!("radio.saved_empty_body"), Some(
                    button(t!("radio.explore"), Some(Icon::Globe), Variant::Brand, Size::Md, || state().tab.set(Tab::Explore)).into_element(),
                ))
                .into_element()
            })
        } else {
            untracked(move || {
                crate::ui::controls::card()
                    .flex_1()
                    .min_h(px(0.0))
                    .overflow_hidden()
                    .bind_motion(&motion::entering(motion::rise(8.0, motion::SLOW, 0.0)))
                    .child(station_list(stations))
                    .into_element()
            })
        }
    }))
}

// --- The map ------------------------------------------------------------------

/// The colors the map is drawn in (the theme's, read where it draws).
struct Palette {
    ocean: Hsla,
    land: Hsla,
    tint: Hsla,
    border: Hsla,
    dot: Hsla,
    dim: Hsla,
    saved: Hsla,
    live: Hsla,
    ring: Hsla,
    label: Hsla,
    halo: Hsla,
}

fn palette() -> Palette {
    Palette {
        ocean: color(tokens::card()),
        land: color(tokens::muted()),
        tint: color(tokens::primary()),
        border: color(tokens::card()),
        dot: color(tokens::primary()),
        dim: color(tokens::muted_foreground()),
        saved: color(tokens::brand_via()),
        live: color(tokens::brand_to()),
        ring: color(tokens::card()),
        label: color(tokens::muted_foreground()),
        halo: color(tokens::foreground()),
    }
}

/// What the map draws besides the camera.
struct Scene<'a> {
    stations: &'a std::collections::HashMap<String, Station>,
    listed: &'a HashSet<String>,
    focus: bool,
    country: Option<&'a str>,
    saved: HashSet<String>,
    playing: Option<String>,
    hovered: Option<String>,
    picked: Option<String>,
    portuguese: bool,
}

/// The map, drawn for `cam` and moved by the drag in progress (`pan`,
/// animated values a drag moves natively): it draws a canvas's width and
/// height around what shows, for the drag to bring in.
fn draw(cam: &Camera, pan: (&AnimatedValue, &AnimatedValue), scene: &Scene, p: &Palette) -> Painter {
    let mut paint = Painter::new();
    if cam.w <= 0.0 || cam.h <= 0.0 {
        return paint;
    }
    paint = paint.fill_color(p.ocean).fill_rect(0.0, 0.0, cam.w, cam.h).save().translate(pan.0, pan.1);
    let (vl, vt, vr, vb) = {
        let (l, t, r, b) = cam.visible();
        let (mw, mh) = (r - l, b - t);
        (l - mw, t - mh, r + mw, b + mh)
    };
    let scale = cam.scale();
    let most = radio::most_in_a_country() as f32;
    let mut labels = Vec::new();
    for c in map::world() {
        let (l, t, r, b) = c.bounds;
        if r < vl || l > vr || b < vt || t > vb {
            continue;
        }
        // Each ring's points, skipping those under half a point apart.
        let mut ops = Vec::new();
        for ring in &c.rings {
            let mut last = (f32::MAX, f32::MAX);
            for (i, &pt) in ring.iter().enumerate() {
                let (x, y) = cam.to_screen(pt);
                if i > 0 && i + 1 < ring.len() && (x - last.0).abs() + (y - last.1).abs() < 0.6 {
                    continue;
                }
                ops.push(if i == 0 { PathOp::MoveTo(Num::Const(x), Num::Const(y)) } else { PathOp::LineTo(Num::Const(x), Num::Const(y)) });
                last = (x, y);
            }
            ops.push(PathOp::Close);
        }
        let path: nsh_core::canvas::Path = ops.into();
        let picked = scene.country == Some(c.code.as_str());
        // Shaded by how many stations it has (on a log scale).
        let count = radio::count_of(&c.code).unwrap_or(0) as f32;
        let share = if count > 0.0 { (count + 1.0).ln() / (most + 1.0).ln() } else { 0.0 };
        paint = paint.fill_color(p.land).fill_path(&path, FillRule::EvenOdd);
        let tint = if picked { 0.42 } else { 0.05 + 0.28 * share };
        paint = paint.fill_color(p.tint.opacity(tint)).fill_path(&path, FillRule::EvenOdd);
        paint = paint.stroke_color(p.border).line_width(if picked { 1.2 } else { 0.7 }).line_join(LineJoin::Round).stroke_path(&path);
        if picked {
            paint = paint.stroke_color(p.tint.opacity(0.9)).line_width(1.4).stroke_path(&path);
        }
        // Names, where the country is big enough on screen.
        let width = (c.main.2 - c.main.0) * scale;
        if width > 70.0 || (picked && width > 24.0) {
            let (x, y) = cam.to_screen(c.label);
            labels.push((c.name(scene.portuguese).to_owned(), x, y, picked));
        }
    }
    paint = paint.font("600 11px system-ui").text_align(CanvasTextAlign::Center).text_baseline(CanvasTextBaseline::Middle);
    for (name, x, y, picked) in labels {
        paint = paint.fill_color(if picked { p.halo } else { p.label.opacity(0.85) }).fill_text(&name, x, y);
    }
    // The stations: small dots, larger closer in; those listed stand out
    // while a search or a country is shown, the rest fade.
    let r = (1.6 + cam.zoom.log2() * 0.55).clamp(1.8, 4.2);
    let (mut plain, mut faded, mut saved) = (Vec::new(), Vec::new(), Vec::new());
    let mut marks: Vec<(f32, f32, &Station)> = Vec::new();
    for s in scene.stations.values() {
        let Some((lon, lat)) = s.geo else { continue };
        let (x, y) = cam.to_screen(map::project(lon, lat));
        if x < -cam.w || y < -cam.h || x > cam.w * 2.0 || y > cam.h * 2.0 {
            continue;
        }
        let special = [&scene.playing, &scene.hovered, &scene.picked].iter().any(|u| u.as_deref() == Some(s.uuid.as_str()));
        if special {
            marks.push((x, y, s));
        } else if scene.saved.contains(&s.uuid) {
            saved.push((x, y));
        } else if scene.focus && !scene.listed.contains(&s.uuid) {
            faded.push((x, y));
        } else {
            plain.push((x, y));
        }
    }
    let dots = |paint: Painter, at: &[(f32, f32)], r: f32| {
        at.iter().fold(paint.begin_path(), |p, &(x, y)| p.move_to(x + r, y).arc(x, y, r, 0.0, PI * 2.0))
    };
    paint = dots(paint, &faded, r * 0.8).fill_color(p.dim.opacity(0.35)).fill();
    paint = dots(paint, &plain, r).stroke_color(p.ring.opacity(0.7)).line_width(1.2).stroke().fill_color(p.dot.opacity(0.9)).fill();
    paint = dots(paint, &saved, r + 0.6).stroke_color(p.ring).line_width(1.5).stroke().fill_color(p.saved).fill();
    // The playing, hovered and picked stations: a ring around, and a name.
    for (x, y, s) in marks {
        let playing = scene.playing.as_deref() == Some(s.uuid.as_str());
        let big = r + 3.0;
        if playing {
            paint = paint.begin_path().arc(x, y, big + 5.0, 0.0, PI * 2.0).fill_color(p.live.opacity(0.22)).fill();
        }
        paint = paint
            .begin_path()
            .arc(x, y, big, 0.0, PI * 2.0)
            .fill_color(if playing { p.live } else if scene.saved.contains(&s.uuid) { p.saved } else { p.dot })
            .fill()
            .stroke_color(p.ring)
            .line_width(2.0)
            .stroke();
        let name: String = s.name.chars().take(40).collect();
        paint = paint
            .font("600 12px system-ui")
            .text_align(CanvasTextAlign::Left)
            .text_baseline(CanvasTextBaseline::Middle)
            .stroke_color(p.ocean)
            .line_width(3.0)
            .line_join(LineJoin::Round)
            .stroke_text(&name, x + big + 6.0, y)
            .fill_color(p.halo)
            .fill_text(&name, x + big + 6.0, y);
    }
    paint.restore()
}

/// The station dot nearest canvas point (`x`, `y`), within reach.
fn station_at(cam: &Camera, x: f32, y: f32) -> Option<Station> {
    radio::on_map().with_untracked(|m| {
        m.values()
            .filter_map(|s| {
                let (lon, lat) = s.geo?;
                let (sx, sy) = cam.to_screen(map::project(lon, lat));
                let d = ((sx - x).powi(2) + (sy - y).powi(2)).sqrt();
                (d <= HIT).then_some((d, s))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0).then(b.1.clicks.cmp(&a.1.clicks)))
            .map(|(_, s)| s.clone())
    })
}

fn map_view(st: State, listed: Memo<Vec<Station>>) -> View {
    let listed_ids = computed(move || listed.with(|l| l.iter().map(|s| s.uuid.clone()).collect::<HashSet<_>>()));
    // A search or a country is shown: its stations stand out.
    let focus = computed(move || !st.query.with(|q| q.trim().is_empty()) || st.country.with(Option::is_some));
    let saved_ids = computed(|| radio::saved().into_iter().map(|s| s.uuid).collect::<HashSet<_>>());
    let dragging = signal(false);
    // A drag moves these natively; the camera takes them when it ends.
    let pan_x = animated_value(0.0);
    let pan_y = animated_value(0.0);
    view()
        .rounded(move || tokens::radius_xl())
        .overflow_hidden()
        .border_1()
        .border_color(move || tokens::border())
        .bg(move || tokens::card())
        .bind_motion(&motion::entering(motion::grow(0.98, motion::SLOWER, 0.0)))
        .on_layout(move |b: &Bounds<Points>| {
            let (w, h) = (b.size.width.0, b.size.height.0);
            let first = st.camera.with_untracked(|c| c.w <= 0.0);
            st.camera.update(|c| {
                c.w = w;
                c.h = h;
                *c = c.clamped();
            });
            if first {
                st.settled.set(st.camera.get_untracked());
            }
        })
        .child(
            canvas(move || {
                let cam = st.camera.get();
                let p = palette();
                let country = st.country.get();
                let (focus, saved, playing, hovered, picked) = (focus.get(), saved_ids.get(), radio::playing(), st.hovered.get(), st.picked.get());
                radio::on_map().with(|stations| {
                    listed_ids.with(|listed| {
                        let scene = Scene {
                            stations,
                            listed,
                            focus,
                            country: country.as_deref(),
                            saved,
                            playing,
                            hovered,
                            picked,
                            portuguese: radio::portuguese(),
                        };
                        draw(&cam, (&pan_x, &pan_y), &scene, &p)
                    })
                })
            })
            .absolute()
            .inset_0(),
        )
        .child(
            // The hand: drags move the map; a press picks the station under
            // it, else the country.
            view()
                .absolute()
                .inset_0()
                .role(AccessibilityRole::Image)
                .label(t!("radio.map_label"))
                .style_with(move |s| {
                    s.cursor(if dragging.get() {
                        Cursor::Grabbing
                    } else if st.hovered.get().is_some() {
                        Cursor::Pointer
                    } else {
                        Cursor::Grab
                    })
                })
                .pan_values(Some(&pan_x), Some(&pan_y))
                .on_pan_start(move |_: &PanEvent| {
                    land(st);
                    dragging.set(true);
                    st.hovered.set(None);
                })
                .on_pan_end(move |e: &PanEvent| {
                    dragging.set(false);
                    let (dx, dy) = (e.value_x.unwrap_or(e.translation.x.0), e.value_y.unwrap_or(e.translation.y.0));
                    batch(|| {
                        st.camera.update(|c| *c = c.panned(dx, dy));
                        pan_x.set(0.0);
                        pan_y.set(0.0);
                    });
                })
                .on_press(move |e: &PressEvent| {
                    let cam = st.camera.get_untracked();
                    let (x, y) = (e.position.x.0, e.position.y.0);
                    if let Some(s) = station_at(&cam, x, y) {
                        st.picked.set(Some(s.uuid.clone()));
                        if radio::playing().as_deref() == Some(s.uuid.as_str()) {
                            player::toggle();
                        } else {
                            radio::play(&s);
                        }
                        return;
                    }
                    let (wx, wy) = cam.to_world(x, y);
                    match map::country_at(wx, wy) {
                        Some(c) if st.country.get_untracked().as_deref() != Some(c.code.as_str()) && c.code != "--" => {
                            st.query.set(String::new());
                            pick_country(st, Some(c.code.clone()));
                        }
                        Some(_) => {}
                        None => pick_country(st, None),
                    }
                })
                .on_mouse_move(move |e: &MouseEvent| {
                    if dragging.get_untracked() {
                        return;
                    }
                    let cam = st.camera.get_untracked();
                    let found = station_at(&cam, e.position.x.0, e.position.y.0).map(|s| s.uuid);
                    if st.hovered.get_untracked() != found {
                        st.hovered.set(found);
                    }
                })
                .on_mouse_leave(move |_: &MouseEvent| st.hovered.set(None))
                .on_wheel(move |e: &WheelEvent| {
                    land(st);
                    let cam = st.camera.get_untracked();
                    let (x, y) = (e.position.x.0, e.position.y.0);
                    // As maps do: the wheel zooms about the pointer (a
                    // touchpad's pinch, Control, faster); sideways it pans.
                    let next = match e.delta {
                        WheelDelta::Lines(d) => cam.zoomed_at(1.25_f32.powf(-d.y), x, y).panned(-d.x * 16.0, 0.0),
                        WheelDelta::Points(d) => {
                            let rate = if e.modifiers.ctrl { 0.01 } else { 0.0025 };
                            cam.zoomed_at((-d.y.0 * rate).exp(), x, y).panned(-d.x.0, 0.0)
                        }
                    };
                    st.camera.set(next);
                }),
        )
        .child(zoom_controls(st))
        .child(country_chip(st))
        .child(loading_chip())
        .child(picked_card(st))
}

/// Zoom in, out, and the whole world: the map's corner.
fn zoom_controls(st: State) -> impl IntoElement {
    let zoom = move |factor: f32| {
        let cam = st.camera.get_untracked();
        fly(st, cam.zoomed_at(factor, cam.w / 2.0, cam.h / 2.0));
    };
    view()
        .absolute()
        .top(px(12.0))
        .right(px(12.0))
        .gap_1()
        .p(px(4.0))
        .rounded(move || tokens::radius())
        .bg(move || tokens::popover())
        .border_1()
        .border_color(move || tokens::border())
        .shadow_md()
        .child(icon_button(Icon::Plus, t!("radio.zoom_in"), Variant::Ghost, Size::Sm, move || zoom(2.0)))
        .child(icon_button(Icon::Minus, t!("radio.zoom_out"), Variant::Ghost, Size::Sm, move || zoom(0.5)))
        .child(icon_button(Icon::Globe, t!("radio.whole_world"), Variant::Ghost, Size::Sm, move || {
            pick_country(st, None);
            let cam = st.camera.get_untracked();
            fly(st, Camera { w: cam.w, h: cam.h, ..Camera::default() }.clamped());
        }))
}

/// The picked country's name over the map, to leave it.
fn country_chip(st: State) -> impl IntoElement {
    when(move || st.country.with(Option::is_some), move || {
        let name = move || {
            st.country
                .get()
                .map(|code| map::country(&code).map(|c| c.name(radio::portuguese()).to_owned()).unwrap_or(code))
                .unwrap_or_default()
        };
        base_button()
            .absolute()
            .top(px(12.0))
            .left(px(12.0))
            .flex_row()
            .items_center()
            .gap(px(6.0))
            .h(px(30.0))
            .pl_3()
            .pr_2()
            .rounded_full()
            .bg(move || tokens::popover())
            .border_1()
            .border_color(move || tokens::border())
            .shadow_md()
            .cursor_pointer()
            .hover(|s| s.bg(move || tokens::accent()))
            .active(|s| s.scale(0.96))
            .focus_visible(|s| s.outline(px(2.0)).outline_color(move || tokens::ring()))
            .accessibility_label(t!("radio.leave_country"))
            .bind_motion(&motion::entering(motion::grow(0.94, motion::BASE, 0.0)))
            .on_press(move || pick_country(st, None))
            .child(icon(Icon::Globe, 14.0).text_color(move || tokens::primary()))
            .child(text(name).text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD))
            .child(icon(Icon::Close, 13.0).text_color(move || tokens::muted_foreground()))
    })
}

/// "Loading stations…" while the world's first stations come.
fn loading_chip() -> impl IntoElement {
    when(|| matches!(radio::world_state(), Load::Loading), || {
        view()
            .absolute()
            .left(px(12.0))
            .bottom(px(12.0))
            .flex_row()
            .items_center()
            .gap_2()
            .h(px(28.0))
            .px_3()
            .rounded_full()
            .bg(move || tokens::popover())
            .border_1()
            .border_color(move || tokens::border())
            .bind_motion(&motion::entering(motion::rise(4.0, motion::BASE, 0.0)))
            .child(spinner(12.0))
            .child(text(t!("radio.loading_map")).text_size(px(12.0)).text_color(move || tokens::muted_foreground()))
    })
}

/// The station pressed on the map: a card over it with its name, where it
/// is, play / pause and the heart.
fn picked_card(st: State) -> impl IntoElement {
    let picked = computed(move || st.picked.get().and_then(|id| radio::known(&id)));
    view().absolute().left(px(12.0)).right(px(64.0)).bottom(px(12.0)).items_start().pointer_events(PointerEvents::BoxNone).child(dynamic(move || {
        let Some(s) = picked.get() else { return view().into_element() };
        untracked(move || {
            let uuid = s.uuid.clone();
            let id = uuid.clone();
            let current = move || radio::playing().as_deref() == Some(id.as_str());
            let saved_id = uuid.clone();
            let saved_now = computed(move || radio::is_saved(&saved_id));
            let saved = move || saved_now.get();
            let for_save = s.clone();
            let for_play = s.clone();
            let playing_now = current.clone();
            view()
                .flex_row()
                .items_center()
                .gap_3()
                .p_3()
                .max_w(px(420.0))
                .rounded(move || tokens::radius_lg())
                .bg(move || tokens::popover())
                .border_1()
                .border_color(move || tokens::border())
                .shadow_xl()
                .pointer_events(PointerEvents::Auto)
                .bind_motion(&motion::entering(motion::rise(8.0, motion::SLOW, 0.0)))
                .child(artwork({
                    let a = s.track().artwork;
                    move || a.clone()
                }, 44.0, 9.0))
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .gap(px(3.0))
                        .child(text(s.name.clone()).text_size(px(14.0)).font_weight(FontWeight::SEMIBOLD).number_of_lines(1))
                        .child(
                            text([s.place(), s.quality()].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" · "))
                                .text_size(px(12.0))
                                .number_of_lines(1)
                                .text_color(move || tokens::muted_foreground()),
                        )
                        .child(when(move || current(), || view().flex_row().child(badge(t!("radio.live"), || tokens::destructive())))),
                )
                .child(save_button(move || Some(for_save.clone()), saved, Size::Md))
                .child(
                    base_button()
                        .size(px(40.0))
                        .rounded_full()
                        .items_center()
                        .justify_center()
                        .bg_linear_to_br()
                        .gradient_from(move || tokens::brand_from())
                        .gradient_to(move || tokens::brand_to())
                        .text_color(move || tokens::brand_foreground())
                        .shadow_md()
                        .cursor_pointer()
                        .transition_transform()
                        .duration(motion::FAST)
                        .hover(|s| s.scale(1.05))
                        .active(|s| s.scale(0.94))
                        .focus_visible(|s| s.outline(px(2.0)).outline_offset(px(2.0)).outline_color(move || tokens::ring()))
                        .accessibility_label(t!("radio.play_station", name = s.name.clone()))
                        .on_press(move || if playing_now() { player::toggle() } else { radio::play(&for_play) })
                        .child(icon_bound(
                            move || if radio::playing().as_deref() == Some(uuid.as_str()) && matches!(player::status(), Status::Playing | Status::Loading) { Icon::Pause } else { Icon::Play },
                            17.0,
                        )),
                )
                .child(icon_button(Icon::Close, t!("common.close"), Variant::Ghost, Size::Sm, move || st.picked.set(None)))
                .into_element()
        })
    }))
}
