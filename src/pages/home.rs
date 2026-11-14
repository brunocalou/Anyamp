//! Home: a greeting, what was added lately, the playlists, and the sources
//! to connect.

use nsh_base::button as base_button;
use nsh_core::prelude::*;

use super::scrolling;
use crate::{
    library,
    model::Track,
    player, plugins,
    shell::{self, Route},
    ui::{
        button::{Size, Variant, button},
        controls::artwork,
        icons::{Icon, icon},
        motion, tokens,
    },
};

/// The hour on the user's clock.
fn local_hour() -> u32 {
    use chrono::Timelike;
    chrono::Local::now().hour()
}

fn greeting() -> String {
    match local_hour() {
        5..=11 => t!("home.morning"),
        12..=17 => t!("home.afternoon"),
        _ => t!("home.evening"),
    }
}

fn hero() -> impl IntoElement {
    let count = computed(|| library::with_tracks(|t| t.len()));
    view()
        .rounded(move || tokens::radius_xl())
        .overflow_hidden()
        .bg_linear_to_br()
        .gradient_from(move || tokens::brand_from())
        .gradient_via(move || tokens::brand_via())
        .gradient_to(move || tokens::brand_to())
        .shadow_xl()
        .shadow_color(tokens::glow().opacity(0.35))
        .bind_motion(&motion::entering(motion::grow(0.97, motion::SLOWER, 0.0)))
        .child(
            // Soft light across the gradient.
            view()
                .absolute()
                .top(px(-80.0))
                .right(px(-60.0))
                .size(px(280.0))
                .rounded_full()
                .bg(move || tokens::brand_foreground().opacity(0.12)),
        )
        .child(
            view()
                .p(px(28.0))
                .gap_3()
                .text_color(move || tokens::brand_foreground())
                .child(text(greeting()).text_size(px(13.0)).font_weight(FontWeight::SEMIBOLD).opacity(0.85))
                .child(
                    text(t!("home.hero_title"))
                        .text_size(px(32.0))
                        .font_weight(FontWeight::BOLD)
                        .letter_spacing(px(-0.8))
                        .max_w(px(560.0)),
                )
                .child(
                    text(move || crate::ui::counted("home.hero_body", count.get()))
                        .text_size(px(14.0))
                        .opacity(0.88)
                        .max_w(px(520.0)),
                )
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .gap_2()
                        .pt_2()
                        .child(button(t!("home.play_all"), Some(Icon::Play), Variant::Secondary, Size::Lg, || {
                            let all = library::tracks_untracked();
                            player::play_list(all, 0);
                        }).disabled(move || count.get() == 0))
                        .child(button(t!("library.add_music"), Some(Icon::Plus), Variant::Ghost, Size::Lg, super::library::import)
                            .text_color(move || tokens::brand_foreground())),
                ),
        )
}

/// A section's action on the right of its title: a label, an icon, what it does.
type Action = (String, Option<Icon>, Box<dyn Fn()>);

fn go_to(label: String, route: Route) -> Option<Action> {
    Some((label, None, Box::new(move || shell::go(route.clone()))))
}

fn section(title: String, action: Option<Action>, body: impl IntoElement) -> View {
    view()
        .gap_3()
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .child(text(title).text_size(px(19.0)).font_weight(FontWeight::BOLD).letter_spacing(px(-0.3)))
                .child(action.map(|(label, icon, on_press)| button(label, icon, Variant::Ghost, Size::Sm, on_press))),
        )
        .child(body)
}

/// A cover tile that plays its tracks.
fn tile(title: String, subtitle: String, cover: Option<String>, index: usize, on_press: impl Fn() + 'static) -> impl IntoElement {
    base_button()
        .w(px(168.0))
        .p_2()
        .gap_2()
        .rounded(move || tokens::radius_lg())
        .cursor_pointer()
        .group()
        .transition_all()
        .duration(motion::FAST)
        .hover(|s| s.bg(move || tokens::hover()))
        .active(|s| s.scale(0.97))
        .accessibility_label(title.clone())
        .on_press(move || on_press())
        .bind_motion(&motion::entering(motion::rise(10.0, motion::SLOW, motion::wave_delay(index))))
        .child(
            view()
                .child(artwork(move || cover.clone(), 152.0, 14.0).shadow_md())
                .child(
                    view()
                        .absolute()
                        .right(px(8.0))
                        .bottom(px(8.0))
                        .size(px(40.0))
                        .rounded_full()
                        .items_center()
                        .justify_center()
                        .bg_linear_to_br()
                        .gradient_from(move || tokens::brand_from())
                        .gradient_to(move || tokens::brand_to())
                        .text_color(move || tokens::brand_foreground())
                        .shadow_lg()
                        .opacity(0.0)
                        .translate_y(px(6.0))
                        .transition_all()
                        .duration(motion::BASE)
                        .group_hover(|s| s.opacity(1.0).translate_y(px(0.0)))
                        .child(icon(Icon::Play, 18.0)),
                ),
        )
        .child(text(title).text_size(px(13.5)).font_weight(FontWeight::SEMIBOLD).number_of_lines(1).px_1())
        .child(text(subtitle).text_size(px(12.0)).number_of_lines(1).px_1().text_color(move || tokens::muted_foreground()))
}

fn recent() -> impl IntoElement {
    let recent = computed(|| {
        let mut all: Vec<Track> = library::tracks();
        all.sort_by(|a, b| b.added_ms.cmp(&a.added_ms));
        all.truncate(12);
        all
    });
    dynamic(move || {
        let tracks = recent.get();
        if tracks.is_empty() {
            return crate::ui::controls::empty_state(
                Icon::Music,
                t!("home.empty_title"),
                t!("home.empty_body"),
                Some(button(t!("library.add_music"), Some(Icon::Plus), Variant::Brand, Size::Md, super::library::import).into_element()),
            )
            .into_element();
        }
        untracked(move || {
            scroll()
                .horizontal()
                .child(view().flex_row().gap_2().children(tracks.clone().into_iter().enumerate().map(move |(i, t)| {
                    let all = tracks.clone();
                    tile(t.title.clone(), t.artist_or_unknown(), t.artwork.clone(), i, move || player::play_list(all.clone(), i))
                })))
                .into_element()
        })
    })
}

fn playlists() -> impl IntoElement {
    dynamic(move || {
        let lists = library::playlists();
        untracked(move || {
            if lists.is_empty() {
                return text(t!("home.no_playlists_yet")).text_size(px(13.0)).text_color(move || tokens::muted_foreground()).into_element();
            }
            scroll()
                .horizontal()
                .child(view().flex_row().gap_2().children(lists.into_iter().enumerate().map(|(i, p)| {
                    let id = p.id.clone();
                    let cover = library::playlist_tracks(&p.id).iter().find_map(|t| t.artwork.clone());
                    let count = p.track_ids.len();
                    tile(p.name.clone(), crate::ui::counted("playlists.count", count), cover, i, move || shell::go(Route::Playlist(id.clone())))
                })))
                .into_element()
        })
    })
}

fn sources() -> impl IntoElement {
    view().flex_row().flex_wrap().gap_3().children(plugins::all().into_iter().enumerate().map(|(i, p)| {
        let ready = move || p.ready();
        base_button()
            .flex_row()
            .items_center()
            .gap_3()
            .p_4()
            .min_w(px(240.0))
            .flex_1()
            .rounded(move || tokens::radius_lg())
            .bg(move || tokens::card())
            .border_1()
            .border_color(move || tokens::border())
            .cursor_pointer()
            .transition_all()
            .duration(motion::FAST)
            .hover(|s| s.border_color(move || tokens::ring()))
            .active(|s| s.scale(0.98))
            .accessibility_label(p.name())
            .on_press(|| shell::go(Route::Sources))
            .bind_motion(&motion::entering(motion::rise(10.0, motion::SLOW, motion::wave_delay(i))))
            .child(
                view()
                    .size(px(40.0))
                    .rounded(px(12.0))
                    .items_center()
                    .justify_center()
                    .bg(move || tokens::source(p.color_token()).opacity(0.15))
                    .text_color(move || tokens::source(p.color_token()))
                    .child(icon(p.icon(), 20.0)),
            )
            .child(
                view()
                    .flex_1()
                    .min_w(px(0.0))
                    .child(text(match p.id() { "local" => t!("local.name"), _ => p.name().to_owned() }).text_size(px(14.0)).font_weight(FontWeight::SEMIBOLD))
                    .child(
                        text(move || if ready() { t!("sources.ready") } else { t!("sources.needs_setup") })
                            .text_size(px(12.0))
                            .text_color(move || if ready() { tokens::success() } else { tokens::muted_foreground() }),
                    ),
            )
            .child(icon(Icon::ChevronRight, 16.0).text_color(move || tokens::muted_foreground()))
    }))
}

pub fn page() -> impl IntoElement {
    scrolling(
        view()
            .child(hero())
            .child(section(t!("home.recent"), go_to(t!("home.see_all"), Route::Library), recent()))
            .child(section(
                t!("nav.playlists"),
                Some((
                    t!("playlists.new"),
                    Some(Icon::Plus),
                    Box::new(|| {
                        let id = library::create_playlist(&t!("playlists.untitled"));
                        shell::go(Route::Playlist(id));
                    }),
                )),
                playlists(),
            ))
            .child(section(t!("home.sources"), go_to(t!("home.manage"), Route::Sources), sources())),
    )
}
