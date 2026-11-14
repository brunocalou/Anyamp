//! Now Playing: the current track large, over its own cover blurred, with
//! the transport and the queue. Rises over the app; Escape closes it.

use nsh_core::prelude::*;

use super::{
    player_bar::{progress_row, transport, volume_row},
    tracks::{Context, Selection, select_button, track_list_narrow},
};
use crate::{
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

/// The cover's size in the view.
const COVER: f32 = 320.0;
/// How far the player bar moves down: out of view.
const BAR_OUT: f32 = 110.0;

/// Where the bar's cover is relative to the view's: (dx, dy, scale), or
/// `None` when either is not laid out.
async fn hero_offset(big: ElementRef) -> Option<(f32, f32, f32)> {
    let bar = shell::bar_cover().measure().await?;
    let big = big.measure().await?;
    let (bw, bh) = (bar.frame.size.width.0, bar.frame.size.height.0);
    let (w, h) = (big.frame.size.width.0, big.frame.size.height.0);
    if bw <= 0.0 || w <= 0.0 {
        return None;
    }
    let dx = (bar.page.x.0 + bw / 2.0) - (big.page.x.0 + w / 2.0);
    let dy = (bar.page.y.0 + bh / 2.0) - (big.page.y.0 + h / 2.0);
    Some((dx, dy, (bw / w).min(bh / h.max(1.0))))
}

fn hero_spring() -> Spring {
    Spring::new(420.0).damping_ratio(0.86)
}

pub fn now_playing() -> impl IntoElement {
    let close = || shell::set_now_playing(false);
    on_key("escape", move |_| close());
    // Everything but the cover fades in and out; the cover flies from the
    // player bar's and back (a hero).
    let sheet = animated_value(0.0);
    let hero_x = animated_value(0.0);
    let hero_y = animated_value(0.0);
    let hero_scale = animated_value(1.0);
    let hero_shown = animated_value(0.0);
    let big = element_ref();
    let calm = reduce_motion();
    // The bar's cover hides while this one stands in for it, swapping in
    // the same frame at each end: one cover on screen, never two.
    let source = shell::bar_cover_shown();
    // In flight the cover passes over the titles and controls: it rides
    // above them until it lands.
    let flying = signal(false);
    spawn(async move {
        let offset = if calm { None } else { hero_offset(big).await };
        if let Some((dx, dy, scale)) = offset {
            hero_x.set(dx);
            hero_y.set(dy);
            hero_scale.set(scale);
            hero_shown.set(1.0);
            source.set(0.0);
            flying.set(true);
            let x = hero_x.spring(0.0, hero_spring());
            let y = hero_y.spring(0.0, hero_spring());
            let s = hero_scale.spring(1.0, hero_spring());
            // Landed, unless the way out took over mid-flight.
            if x.await && y.await && s.await {
                flying.set(false);
            }
        } else {
            let _ = hero_shown.timing(1.0, motion::SLOW, motion::settle());
        }
    });
    let _ = sheet.timing(1.0, motion::SLOW, motion::settle());
    // The player bar slides out of view below.
    let bar = shell::bar_shift();
    let _ = bar.spring(BAR_OUT, hero_spring());
    let closing = stored(false);
    shell::set_now_playing_closer(Some(std::rc::Rc::new(move || {
        if closing.replace(true) {
            return;
        }
        crate::ui::root::spawn_task(async move {
            let offset = if calm { None } else { hero_offset(big).await };
            let fade = sheet.timing(0.0, motion::BASE, motion::settle());
            let _ = bar.spring(0.0, hero_spring());
            if let Some((dx, dy, scale)) = offset {
                flying.set(true);
                let x = hero_x.spring(dx, hero_spring());
                let y = hero_y.spring(dy, hero_spring());
                let s = hero_scale.spring(scale, hero_spring());
                let _ = (x.await, y.await, s.await);
                // Landed: the bar's own cover takes over in the same frame.
                hero_shown.set(0.0);
                source.set(1.0);
            } else {
                let _ = hero_shown.timing(0.0, motion::BASE, motion::settle());
                // No flight back (the bar's cover could not be measured):
                // it fades back in place as this one fades out.
                let _ = source.timing(1.0, motion::BASE, motion::settle());
                let _ = fade.await;
            }
            shell::unmount_now_playing();
        });
    })));
    cleanup(move || {
        shell::set_now_playing_closer(None);
        // Closed by other means: the bar and its cover come back.
        let _ = bar.spring(0.0, hero_spring());
        source.set(1.0);
    });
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
        .overflow_hidden()
        .child(view().absolute().inset_0().bg(move || tokens::background()).bind_opacity(&sheet))
        .child(
            // The cover, blurred, as the backdrop.
            view().absolute().inset_0().bind_opacity(&sheet).child(when(move || cover().is_some(), move || {
                image(move || cover().unwrap_or_default())
                    .absolute()
                    .inset_0()
                    .object_fit(ResizeMode::Cover)
                    .blur_radius(px(60.0))
                    .opacity(0.45)
            })),
        )
        .child(
            view()
                .absolute()
                .inset_0()
                .bind_opacity(&sheet)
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
                .bind_opacity(&sheet)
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
                        .z_index(move || if flying.get() { 1 } else { 0 })
                        .child(
                            // Where the cover lands (measured, never moved)...
                            view().element_ref(&big).size(px(COVER)).z_index(move || if flying.get() { 1 } else { 0 }).child(
                                // ...and the cover, flying in from the bar.
                                view()
                                    .bind_translate_x(&hero_x)
                                    .bind_translate_y(&hero_y)
                                    .bind_scale(&hero_scale)
                                    .bind_opacity(&hero_shown)
                                    .child(
                                        view()
                                            .bind_scale(&breathe)
                                            .shadow_xl()
                                            .shadow_color(tokens::glow().opacity(0.5))
                                            .rounded(px(24.0))
                                            .child(artwork(cover, COVER, 24.0)),
                                    ),
                            ),
                        )
                        .child(view().bind_opacity(&sheet).child(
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
                        ))
                        .child(view().w_full().max_w(px(520.0)).bind_opacity(&sheet).child(progress_row()))
                        .child(view().bind_opacity(&sheet).child(transport(60.0)))
                        .child(view().bind_opacity(&sheet).child(volume_row(220.0))),
                )
                .child(when(move || wide.get(), move || queue(sheet))),
        )
}

/// The queue: the shared list, so its tracks can be selected and acted
/// on (play, add to a playlist, move, remove) and dragged into order.
fn queue(sheet: AnimatedValue) -> impl IntoElement {
    let tracks = super::queue::entries();
    let selection = Selection::new(tracks);
    view()
        .w(px(440.0))
        .my_6()
        .rounded(move || tokens::radius_xl())
        .bg(move || tokens::card().opacity(0.7))
        .border_1()
        .border_color(move || tokens::border())
        .overflow_hidden()
        // Fades with the view, in and out.
        .bind_opacity(&sheet)
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .px_5()
                .pt_4()
                .pb_2()
                .child(text(t!("now_playing.queue")).text_size(px(15.0)).font_weight(FontWeight::SEMIBOLD))
                .child(select_button(selection)),
        )
        .child(view().flex_1().min_h(px(0.0)).child(dynamic(move || {
            if tracks.with(Vec::is_empty) {
                return untracked(|| {
                    text(t!("now_playing.queue_empty")).p_5().text_size(px(13.0)).text_color(move || tokens::muted_foreground()).into_element()
                });
            }
            untracked(move || track_list_narrow(tracks, Context::Queue, selection).into_element())
        })))
}
