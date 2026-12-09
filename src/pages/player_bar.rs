//! The modern player: a bar under every page with the current track, the
//! transport, the progress and the volume. Its cover opens Now Playing.

use nsh_base::button as base_button;
use nsh_core::prelude::*;

use crate::{
    model::format_time,
    player::{self, Status},
    settings::{self, PlayerMode, Repeat},
    shell,
    ui::{
        button::{Size, Variant, icon_button, toggle_icon_button},
        controls::artwork,
        icons::{Icon, icon_bound},
        motion,
        slider::slider,
        tokens,
    },
};

/// The play / pause button: a round brand button whose glyph swaps.
pub fn play_button(size: f32) -> impl IntoElement {
    let playing = move || matches!(player::status(), Status::Playing | Status::Loading);
    let swap = animated_value(1.0);
    // The glyph shrinks and grows back as it changes.
    effect(move || {
        let _ = playing();
        if !reduce_motion() {
            swap.set(0.6);
            let _ = swap.spring(1.0, Spring::new(260.0).damping_ratio(0.6));
        }
    });
    base_button()
        .size(px(size))
        .rounded_full()
        .items_center()
        .justify_center()
        .bg_linear_to_br()
        .gradient_from(move || tokens::brand_from())
        .gradient_to(move || tokens::brand_to())
        .shadow_lg()
        .shadow_color(tokens::glow().opacity(0.45))
        .text_color(move || tokens::brand_foreground())
        .cursor_pointer()
        .transition_transform()
        .duration(motion::FAST)
        .hover(|s| s.scale(1.05))
        .active(|s| s.scale(0.94))
        .focus_visible(|s| s.outline(px(2.0)).outline_offset(px(2.0)).outline_color(move || tokens::ring()))
        .accessibility_label(move || Some(SharedString::from(if playing() { t!("player.pause") } else { t!("player.play") })))
        .on_press(player::toggle)
        .child(
            view()
                .bind_scale(&swap)
                .child(icon_bound(move || if playing() { Icon::Pause } else { Icon::Play }, size * 0.42)),
        )
}

/// Previous, play, next, with shuffle and repeat around them.
pub fn transport(size: f32) -> View {
    transport_with(size, || true)
}

/// The transport, with shuffle and repeat only while `full` (a phone's
/// bar leaves them to Now Playing, to keep room for the title).
fn transport_with(size: f32, full: impl Fn() -> bool + Copy + 'static) -> View {
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .child(when(full, || {
            toggle_icon_button(|| Icon::Shuffle, player::shuffle, t!("player.shuffle"), Size::Md, player::toggle_shuffle)
        }))
        .child(icon_button(Icon::Prev, t!("player.previous"), Variant::Ghost, Size::Md, player::previous))
        .child(play_button(size))
        .child(icon_button(Icon::Next, t!("player.next"), Variant::Ghost, Size::Md, player::next))
        .child(when(full, || {
            toggle_icon_button(
                || if player::repeat() == Repeat::One { Icon::RepeatOne } else { Icon::Repeat },
                || player::repeat() != Repeat::Off,
                t!("player.repeat"),
                Size::Md,
                player::cycle_repeat,
            )
        }))
}

/// Elapsed, the seek slider, and the length. The times keep to one line:
/// past an hour (a long mix, a radio left on) they widen instead.
pub fn progress_row() -> View {
    let time = |ms: u64| format_time(ms);
    view()
        .flex_row()
        .items_center()
        .gap_3()
        .w_full()
        .child(
            text(move || time(player::position()))
                .text_size(px(11.5))
                .tabular_nums()
                .number_of_lines(1)
                .min_w(px(42.0))
                .flex_shrink_0()
                .text_right()
                .text_color(move || tokens::muted_foreground()),
        )
        .child(when(move || !player::is_live(), || slider(player::progress, t!("player.seek"), player::seek_fraction)))
        .child(when(player::is_live, live_line))
        .child(
            text(move || if player::is_live() { String::new() } else { player::duration().map(time).unwrap_or_else(|| "–:––".into()) })
                .text_size(px(11.5))
                .tabular_nums()
                .number_of_lines(1)
                .min_w(px(42.0))
                .flex_shrink_0()
                .text_color(move || tokens::muted_foreground()),
        )
}

/// In place of the seek slider while a live stream plays: a line with a
/// "Live" mark, its dot breathing while it plays.
fn live_line() -> View {
    let pulse = animated_value(1.0);
    effect(move || {
        let playing = player::status() == Status::Playing;
        if playing && !reduce_motion() {
            let half = || {
                let mut t = Timing::default();
                t.duration_ms = 900.0;
                t.easing = Easing::EaseInOut;
                t
            };
            Animation::sequence([Animation::timing(&pulse, 0.3, half()), Animation::timing(&pulse, 1.0, half())]).looped(None).start();
        } else {
            pulse.set(1.0);
        }
    });
    view()
        .flex_1()
        .flex_row()
        .items_center()
        .gap_2()
        .h(px(18.0))
        .label(t!("radio.live"))
        .bind_motion(&motion::entering(motion::rise(0.0, motion::BASE, 0.0)))
        .child(view().flex_1().h(px(3.0)).rounded_full().bg(move || tokens::muted()))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .px(px(8.0))
                .h(px(18.0))
                .rounded_full()
                .bg(move || tokens::destructive().opacity(0.14))
                .child(view().size(px(6.0)).rounded_full().bg(move || tokens::destructive()).bind_opacity(&pulse))
                .child(
                    text(t!("radio.live").to_uppercase())
                        .text_size(px(10.0))
                        .font_weight(FontWeight::BOLD)
                        .letter_spacing(px(0.6))
                        .text_color(move || tokens::destructive()),
                ),
        )
        .child(view().flex_1().h(px(3.0)).rounded_full().bg(move || tokens::muted()))
}

/// The volume: a mute button and a slider.
pub fn volume_row(width: f32) -> View {
    let before_mute = stored(0.8_f32);
    view()
        .flex_row()
        .items_center()
        .gap_2()
        .w(px(width))
        .child(
            base_button()
                .size(px(30.0))
                .rounded_full()
                .items_center()
                .justify_center()
                .hover(|s| s.bg(move || tokens::hover()))
                .accessibility_label(t!("player.mute"))
                .text_color(move || tokens::muted_foreground())
                .on_press(move || {
                    let v = player::volume();
                    if v > 0.0 {
                        before_mute.replace(v);
                        player::set_volume(0.0);
                    } else {
                        player::set_volume(before_mute.get().max(0.1));
                    }
                })
                .child(icon_bound(move || if player::volume() <= 0.0 { Icon::Mute } else { Icon::Volume }, 17.0)),
        )
        .child(slider(player::volume, t!("player.volume"), player::set_volume))
}

pub fn player_bar() -> impl IntoElement {
    let has_track = move || player::current().is_some();
    let wide = computed(|| window().width.0 > 760.0);
    // Phones: a shorter bar, the title first, and the transport's core.
    let phone = computed(|| window().width.0 < 640.0);
    view()
        .h(move || px(if phone.get() { 72.0 } else { 88.0 }))
        .flex_row()
        .items_center()
        .gap(move || px(if phone.get() { 8.0 } else { 16.0 }))
        .px(move || px(if phone.get() { 8.0 } else { 16.0 }))
        .bg(move || tokens::player())
        .border_t_1()
        .border_color(move || tokens::border())
        .bind_motion(&motion::entering(motion::rise(16.0, motion::SLOW, 0.0)))
        .child(
            // The current track; pressing it opens Now Playing.
            base_button()
                .flex_row()
                .items_center()
                .gap_3()
                .w(move || if wide.get() { px(280.0) } else { px(0.0) })
                .flex_1()
                .min_w(px(0.0))
                .p_1()
                .rounded(move || tokens::radius_sm())
                .cursor_pointer()
                .disabled(move || !has_track())
                .hover(|s| s.bg(move || tokens::hover()))
                .accessibility_label(t!("player.open_now_playing"))
                .on_press(|| shell::set_now_playing(true))
                .child(
                    view()
                        .element_ref(&shell::bar_cover())
                        .bind_opacity(&shell::bar_cover_shown())
                        .child(dynamic(move || {
                            let size = if phone.get() { 44.0 } else { 52.0 };
                            untracked(move || artwork(move || player::current().and_then(|t| t.artwork), size, 10.0).shadow_md().into_element())
                        })),
                )
                .child(
                    view()
                        .flex_1()
                        .min_w(px(0.0))
                        .gap(px(2.0))
                        .child(
                            text(move || player::current().map(|t| t.title).unwrap_or_else(|| t!("player.nothing")))
                                .text_size(px(14.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .number_of_lines(1),
                        )
                        .child(
                            text(move || match player::error() {
                                Some(e) => e,
                                None => player::current().map(|t| t.artist_or_unknown()).unwrap_or_else(|| t!("player.pick_something")),
                            })
                            .text_size(px(12.0))
                            .number_of_lines(1)
                            .text_color(move || if player::error().is_some() { tokens::destructive() } else { tokens::muted_foreground() }),
                        ),
                ),
        )
        .child(
            view()
                // Phones: as wide as the buttons; else a third of the bar.
                .style_with(move |s| if phone.get() { s.flex_none() } else { s.flex_1() })
                .max_w(px(620.0))
                .items_center()
                .gap(px(4.0))
                .child(transport_with(42.0, move || !phone.get()))
                .child(when(move || wide.get(), progress_row)),
        )
        .child(
            view()
                .style_with(move |s| if phone.get() { s.flex_none() } else { s.flex_1() })
                .flex_row()
                .items_center()
                .justify_end()
                .gap_2()
                .child(when(move || wide.get(), || volume_row(150.0)))
                // Phones switch players in Settings and Skins.
                .child(when(move || !phone.get(), || {
                    toggle_icon_button(
                        || Icon::Bolt,
                        || settings::get(|s| s.player_mode == PlayerMode::Winamp),
                        t!("player.winamp_player"),
                        Size::Md,
                        shell::toggle_player_mode,
                    )
                }))
                .child(when(move || !phone.get(), || {
                    icon_button(Icon::Expand, t!("player.open_now_playing"), Variant::Ghost, Size::Md, || shell::set_now_playing(true))
                })),
        )
        .child(
            // The track's progress along the bar's top edge on narrow windows.
            when(move || !wide.get(), || {
                view()
                    .absolute()
                    .top(px(0.0))
                    .left(px(0.0))
                    .h(px(2.0))
                    .w(move || relative(player::progress()))
                    .bg(move || tokens::primary())
            }),
        )
}
