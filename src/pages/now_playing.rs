//! Now Playing: the current track large, over its own cover blurred, with
//! the transport and the queue. Rises over the app; Escape closes it.

use nsh_base::button as base_button;
use nsh_core::prelude::*;

use super::player_bar::{progress_row, transport, volume_row};
use crate::{
    model::format_time,
    player, shell,
    ui::{
        button::{Size, Variant, icon_button},
        controls::artwork,
        icons::Icon,
        motion, tokens,
    },
};

/// Three bars bouncing at different paces: "this is playing".
pub fn bars(size: f32) -> View {
    let paces = [520.0, 380.0, 610.0];
    view()
        .flex_row()
        .items_end()
        .gap(px(size * 0.12))
        .h(px(size))
        .w(px(size))
        .children(paces.into_iter().map(move |pace| {
            let level = animated_value(0.4);
            if !reduce_motion() {
                Animation::sequence([
                    Animation::timing(&level, 1.0, timing(pace)),
                    Animation::timing(&level, 0.25, timing(pace * 0.8)),
                    Animation::timing(&level, 0.7, timing(pace * 0.7)),
                    Animation::timing(&level, 0.4, timing(pace)),
                ])
                .looped(None)
                .start();
            }
            // A full-height bar slid down inside its slot: its top is the level.
            view().flex_1().h_full().overflow_hidden().rounded(px(1.5)).child(
                view()
                    .h_full()
                    .rounded(px(1.5))
                    .bg(move || tokens::primary())
                    .bind_translate_y(&level.interpolate(&[0.0, 1.0], &[size, 0.0])),
            )
        }))
}

fn timing(ms: f32) -> Timing {
    let mut t = Timing::default();
    t.duration_ms = ms;
    t.easing = Easing::EaseInOut;
    t
}

pub fn now_playing() -> impl IntoElement {
    let close = || shell::set_now_playing(false);
    on_key("escape", move |_| close());
    let cover = move || player::current().and_then(|t| t.artwork);
    let wide = computed(|| window().width.0 > 900.0);
    // The cover breathes while the music plays.
    let breathe = animated_value(1.0);
    effect(move || {
        if player::is_playing() && !reduce_motion() {
            Animation::sequence([
                Animation::timing(&breathe, 1.025, timing(1800.0)),
                Animation::timing(&breathe, 1.0, timing(1800.0)),
            ])
            .looped(None)
            .start();
        } else {
            let _ = breathe.timing(1.0, motion::BASE, motion::settle());
        }
    });
    view()
        .absolute()
        .inset_0()
        .bg(move || tokens::background())
        .overflow_hidden()
        .bind_motion(&motion::entering(motion::rise(40.0, motion::SLOW, 0.0)))
        .child(
            // The cover, blurred, as the backdrop.
            when(move || cover().is_some(), move || {
                image(move || cover().unwrap_or_default())
                    .absolute()
                    .inset_0()
                    .object_fit(ResizeMode::Cover)
                    .blur_radius(px(60.0))
                    .opacity(0.45)
            }),
        )
        .child(
            view()
                .absolute()
                .inset_0()
                .bg_linear_to_b()
                .gradient_from(move || tokens::background().opacity(0.3))
                .gradient_to(move || tokens::background()),
        )
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .px_6()
                .pt_safe_area_plus(px(14.0))
                .h(px(64.0))
                .window_drag(true)
                .child(
                    text(t!("now_playing.title"))
                        .text_size(px(12.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .letter_spacing(px(1.2))
                        .text_color(move || tokens::muted_foreground()),
                )
                .child(icon_button(Icon::ChevronDown, t!("common.close"), Variant::Secondary, Size::Md, close)),
        )
        .child(
            view()
                .flex_1()
                .flex_row()
                .gap(px(48.0))
                .px(px(48.0))
                .pb_8()
                .min_h(px(0.0))
                .child(
                    view()
                        .flex_1()
                        .items_center()
                        .justify_center()
                        .gap_6()
                        .child(
                            view()
                                .bind_scale(&breathe)
                                .shadow_xl()
                                .shadow_color(tokens::glow().opacity(0.5))
                                .rounded(px(24.0))
                                .bind_motion(&motion::entering(motion::grow(0.9, motion::SLOWER, 80.0)))
                                .child(artwork(cover, 320.0, 24.0)),
                        )
                        .child(
                            view()
                                .items_center()
                                .gap(px(6.0))
                                .max_w(px(520.0))
                                .bind_motion(&motion::entering(motion::rise(10.0, motion::SLOW, 160.0)))
                                .child(
                                    text(move || player::current().map(|t| t.title).unwrap_or_else(|| t!("player.nothing")))
                                        .text_size(px(26.0))
                                        .font_weight(FontWeight::BOLD)
                                        .text_center()
                                        .number_of_lines(2),
                                )
                                .child(
                                    text(move || {
                                        player::current()
                                            .map(|t| if t.album.is_empty() { t.artist_or_unknown() } else { format!("{} · {}", t.artist_or_unknown(), t.album) })
                                            .unwrap_or_default()
                                    })
                                    .text_size(px(15.0))
                                    .text_center()
                                    .number_of_lines(1)
                                    .text_color(move || tokens::muted_foreground()),
                                ),
                        )
                        .child(view().w_full().max_w(px(520.0)).child(progress_row()))
                        .child(transport(60.0))
                        .child(volume_row(220.0)),
                )
                .child(when(move || wide.get(), queue)),
        )
}

/// The queue, with the current track marked.
fn queue() -> impl IntoElement {
    view()
        .w(px(340.0))
        .my_6()
        .rounded(move || tokens::radius_xl())
        .bg(move || tokens::card().opacity(0.7))
        .border_1()
        .border_color(move || tokens::border())
        .overflow_hidden()
        .bind_motion(&motion::entering(motion::slide_x(24.0, motion::SLOW, 120.0)))
        .child(
            text(t!("now_playing.queue"))
                .text_size(px(15.0))
                .font_weight(FontWeight::SEMIBOLD)
                .px_5()
                .pt_5()
                .pb_2(),
        )
        .child(
            virtual_list(player::queue_len, |at| {
                let track = computed(move || player::queue_at(at.index()));
                let current = move || player::index() == Some(at.index());
                base_button()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .mx_2()
                    .px_3()
                    .h(px(50.0))
                    .rounded(px(10.0))
                    .cursor_pointer()
                    .hover(|s| s.bg(move || tokens::hover()))
                    .style_when(current, |s| s.bg(move || tokens::accent()))
                    .accessibility_label(move || track.with(|t| t.as_ref().map(|t| SharedString::from(t.display()))))
                    .on_press(move || player::play_at(untracked(|| at.index())))
                    .child(artwork(move || track.with(|t| t.as_ref().and_then(|t| t.artwork.clone())), 34.0, 7.0))
                    .child(
                        view()
                            .flex_1()
                            .min_w(px(0.0))
                            .child(
                                text(move || track.with(|t| t.as_ref().map(|t| t.title.clone()).unwrap_or_default()))
                                    .text_size(px(13.0))
                                    .font_weight(FontWeight::MEDIUM)
                                    .number_of_lines(1)
                                    .text_color(move || if current() { tokens::primary() } else { tokens::foreground() }),
                            )
                            .child(
                                text(move || track.with(|t| t.as_ref().map(|t| t.artist_or_unknown()).unwrap_or_default()))
                                    .text_size(px(11.5))
                                    .number_of_lines(1)
                                    .text_color(move || tokens::muted_foreground()),
                            ),
                    )
                    .child(
                        text(move || track.with(|t| t.as_ref().and_then(|t| t.duration_ms).map(format_time).unwrap_or_default()))
                            .text_size(px(11.5))
                            .tabular_nums()
                            .text_color(move || tokens::muted_foreground()),
                    )
                    .child(when(move || !current(), move || {
                        icon_button(Icon::Close, t!("now_playing.remove"), Variant::Ghost, Size::Sm, move || {
                            player::remove_at(untracked(|| at.index()))
                        })
                    }))
            })
            .estimated_item_size(px(50.0))
            .empty(text(t!("now_playing.queue_empty")).p_5().text_size(px(13.0)).text_color(move || tokens::muted_foreground()))
            .flex_1(),
        )
}
