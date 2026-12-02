//! Now Playing: the current track large, over its own cover blurred, with
//! the transport and the queue. Rises over the app; Escape closes it.

use nsh_core::prelude::*;

use super::{
    player_bar::{progress_row, transport, volume_row},
    tracks::{Context, Selection, select_button, track_list_narrow},
};
use crate::{
    lyrics, player,
    remote::Load,
    shell,
    ui::{
        button::{Size, Variant, button, icon_button},
        controls::{Segment, artwork, segmented, spinner},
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
            // The window's title row: clear of the traffic lights, and it
            // moves the window.
            nsh_base::title_bar()
                .pt_safe_area_plus(px(14.0))
                .h(px(64.0))
                .bind_opacity(&sheet)
                .child(
                    view()
                        .flex_1()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .px_6()
                        .child(
                            text(t!("now_playing.title"))
                                .text_size(px(12.0))
                                .font_weight(FontWeight::SEMIBOLD)
                                .letter_spacing(px(1.2))
                                .text_color(move || tokens::muted_foreground()),
                        )
                        .child(icon_button(Icon::ChevronDown, t!("common.close"), Variant::Secondary, Size::Md, close)),
                ),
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
                .child(when(move || wide.get(), move || side(sheet))),
        )
}

thread_local! {
    /// The side panel's tab ("queue" or "lyrics"), kept between openings.
    static PANEL: std::cell::Cell<Option<Signal<SharedString>>> = const { std::cell::Cell::new(None) };
}

fn panel() -> Signal<SharedString> {
    PANEL.with(|p| match p.get() {
        Some(s) => s,
        None => {
            let s = crate::ui::root::run(|| signal(SharedString::from("queue")));
            p.set(Some(s));
            s
        }
    })
}

/// The side panel: the queue or the lyrics, a tab each.
fn side(sheet: AnimatedValue) -> impl IntoElement {
    let tab = panel();
    let tracks = super::queue::entries();
    let selection = Selection::new(tracks);
    let options = vec![
        Segment { value: SharedString::from("queue"), label: Box::new(|| t!("now_playing.queue")), icon: Some(Icon::Queue) },
        Segment { value: SharedString::from("lyrics"), label: Box::new(|| t!("now_playing.lyrics")), icon: Some(Icon::Lyrics) },
    ];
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
                .gap_2()
                .px_4()
                .pt_4()
                .pb_2()
                .child(segmented(options, move || tab.get(), move |v| tab.set(v)))
                .child(when(move || tab.get().as_str() == "queue", move || select_button(selection))),
        )
        .child(view().flex_1().min_h(px(0.0)).child(dynamic(move || {
            if tab.get().as_str() == "lyrics" {
                return untracked(|| lyrics_panel().into_element());
            }
            untracked(move || queue(tracks, selection).into_element())
        })))
}

/// The queue: the shared list, so its tracks can be selected and acted
/// on (play, add to a playlist, move, remove) and dragged into order.
fn queue(tracks: Memo<Vec<crate::model::Track>>, selection: Selection) -> impl IntoElement {
    dynamic(move || {
        if tracks.with(Vec::is_empty) {
            return untracked(|| {
                text(t!("now_playing.queue_empty")).p_5().text_size(px(13.0)).text_color(move || tokens::muted_foreground()).into_element()
            });
        }
        untracked(move || track_list_narrow(tracks, Context::Queue, selection).into_element())
    })
}

/// A message in the lyrics panel.
fn note(message: String) -> AnyElement {
    text(message).p_5().text_size(px(13.0)).text_center().text_color(move || tokens::muted_foreground()).into_element()
}

/// The current track's lyrics: timed lines that follow the song, or the
/// plain words.
fn lyrics_panel() -> impl IntoElement {
    let current = computed(|| player::current());
    let id = computed(move || current.with(|t| t.as_ref().map(|t| t.id.clone())));
    let state = computed(move || current.with(|t| t.as_ref().map(lyrics::of)));
    // Rebuilt for a new track or a new answer, not as the song plays.
    let shape = computed(move || {
        state.with(|s| match s {
            None => 0,
            Some(Load::Idle | Load::Loading) => 1,
            Some(Load::Failed(_)) => 2,
            Some(Load::Ready(None)) => 3,
            Some(Load::Ready(Some(l))) if !l.timed.is_empty() => 5,
            Some(Load::Ready(Some(l))) if l.plain.iter().any(|l| !l.is_empty()) => 6,
            Some(Load::Ready(Some(_))) => 4,
        })
    });
    view()
        .flex_1()
        .min_h(px(0.0))
        .child(dynamic(move || {
            let (shape, _) = (shape.get(), id.get());
            untracked(move || match shape {
                0 => note(t!("now_playing.lyrics_nothing")),
                1 => view().h(px(200.0)).items_center().justify_center().child(spinner(22.0)).into_element(),
                2 => view()
                    .items_center()
                    .gap_3()
                    .p_5()
                    .child(note(t!("now_playing.lyrics_failed")))
                    .child(button(t!("playlists.retry"), Some(Icon::Refresh), Variant::Secondary, Size::Sm, move || {
                        if let Some(t) = current.get_untracked() {
                            lyrics::retry(&t);
                        }
                    }))
                    .into_element(),
                3 => note(t!("now_playing.lyrics_none")),
                4 => note(t!("now_playing.instrumental")),
                5 => {
                    let timed = state.with_untracked(|s| match s {
                        Some(Load::Ready(Some(l))) => l.timed.clone(),
                        _ => Vec::new(),
                    });
                    timed_lyrics(timed).into_element()
                }
                _ => {
                    let lines = state.with_untracked(|s| match s {
                        Some(Load::Ready(Some(l))) => l.plain.clone(),
                        _ => Vec::new(),
                    });
                    scroll()
                        .flex_1()
                        .child(
                            view()
                                .px_6()
                                .py_5()
                                .gap_2()
                                .children(lines.into_iter().map(|l| {
                                    text(if l.is_empty() { " ".to_owned() } else { l }).text_size(px(17.0)).font_weight(FontWeight::SEMIBOLD)
                                }))
                                .child(credit()),
                        )
                        .into_element()
                }
            })
        }))
}

/// Where the lyrics come from.
fn credit() -> impl IntoElement {
    text(t!("now_playing.lyrics_credit")).pt_6().text_size(px(11.0)).text_color(move || tokens::muted_foreground())
}

/// Timed lines: the one being sung bright and kept in the middle, the rest
/// dimmed; a line pressed plays from there.
fn timed_lyrics(timed: Vec<(u64, String)>) -> impl IntoElement {
    // Where the song is now: the last reported position, moved on by the
    // time since while it plays (a remote player reports every second or so).
    let anchor = signal((player::position(), nsh_core::time::unix_ms() as u64));
    effect(move || {
        let p = player::position();
        anchor.set((p, nsh_core::time::unix_ms() as u64));
    });
    let tick = signal(0_u64);
    spawn(async move {
        loop {
            timer(std::time::Duration::from_millis(150)).await;
            tick.update(|t| *t = t.wrapping_add(1));
        }
    });
    let lines = timed.clone();
    let line = computed(move || {
        tick.get();
        let (p, at) = anchor.get();
        let now = if player::is_playing() { p + (nsh_core::time::unix_ms() as u64).saturating_sub(at).min(2500) } else { p };
        // A moment early: the eye leads the voice.
        lyrics::line_at(&lines, now + 200)
    });
    let refs: Vec<ElementRef> = timed.iter().map(|_| element_ref()).collect();
    let follow = refs.clone();
    effect(move || {
        if let Some(i) = line.get()
            && let Some(r) = follow.get(i)
        {
            r.reveal(RevealOptions::default().vertical(ScrollAlignment::Center).animated(!reduce_motion()));
        }
    });
    scroll().flex_1().child(
        view()
            .px_4()
            .pt(px(120.0))
            .pb(px(160.0))
            .gap(px(2.0))
            .children(timed.into_iter().enumerate().map(move |(i, (ms, words))| {
                let state = move || match line.get() {
                    Some(c) if c == i => 0,
                    Some(c) if c > i => -1,
                    _ => 1,
                };
                nsh_base::button()
                    .element_ref(&refs[i])
                    .on_press(move || player::seek(ms))
                    .accessibility_label(words.clone())
                    .px_2()
                    .py(px(6.0))
                    .rounded(move || tokens::radius_sm())
                    .cursor_pointer()
                    .hover(|s| s.bg(move || tokens::hover()))
                    .focus_visible(|s| s.outline(px(2.0)).outline_color(move || tokens::ring()))
                    .child(
                        text(if words.is_empty() { "♪".to_owned() } else { words })
                            .text_size(px(20.0))
                            .font_weight(FontWeight::BOLD)
                            .letter_spacing(px(-0.2))
                            .transition_all()
                            .duration(motion::BASE)
                            .text_color(move || if state() == 0 { tokens::foreground() } else { tokens::muted_foreground() })
                            .opacity(move || match state() {
                                0 => 1.0_f32,
                                -1 => 0.45,
                                _ => 0.7,
                            }),
                    )
            }))
            .child(view().px_2().child(credit())),
    )
}
