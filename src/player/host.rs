//! The player's host, mounted once at the root: it starts a session for
//! each track (so playback outlives every page), and shows the embedded
//! player's video in a small floating window when a track needs one.

use nsh_core::prelude::*;
use serde_json::Value;

use super::{Status, session};
use crate::ui::{
    button::{Size, Variant, icon_button},
    icons::Icon,
    motion, tokens,
};

/// The host: a session per track and the video window.
pub fn host() -> impl IntoElement {
    let sessions = super::session_signal();
    effect(move || {
        let id = sessions.get();
        if super::status_untracked() == Status::Idle {
            super::set_embed(None);
            return;
        }
        let Some(track) = super::current_untracked() else { return };
        // The embedded player of this session goes with it.
        cleanup(|| super::set_embed(None));
        spawn(session::run(track, id));
    });
    view()
        .absolute()
        .inset_0()
        .pointer_events(PointerEvents::BoxNone)
        .child(dynamic(move || {
            if let Some(embed) = super::embed() {
                return untracked(move || frame(embed_player(embed)).into_element());
            }
            if let Some(video) = super::video() {
                return untracked(move || frame(video_player(video)).into_element());
            }
            view().into_element()
        }))
}

/// A video file's player: the session pauses and seeks it; it reports
/// where it is and its end.
fn video_player(video: super::VideoSession) -> AnyElement {
    let paused = super::video_paused();
    let ended = stored(false);
    nsh_core::element::video(video.src)
        .element_ref(&super::video_ref())
        .paused(move || paused.get())
        .volume(move || super::volume().powf(1.6))
        .progress_interval(250.0)
        .size_full()
        .on_load(|info: &VideoInfo| {
            super::report_position(0, Some((info.duration * 1000.0) as u64));
            super::report_status(Status::Playing);
        })
        .on_progress(move |p: &VideoProgress| {
            super::report_position((p.current_time * 1000.0) as u64, Some((p.duration * 1000.0) as u64));
            if !paused.get_untracked() {
                super::report_status(Status::Playing);
            }
        })
        .on_end(move || {
            if !ended.replace(true) {
                super::report_ended();
            }
        })
        .on_error(|message: &str| super::report_error(t!("player.failed", reason = message)))
        .into_element()
}

/// Where the video shows: in the corner, or on the Video view's stage.
fn frame(content: AnyElement) -> View {
    let theater = computed(|| crate::shell::route() == crate::shell::Route::Video);
    // The Visualizer in full screen: the video fills the window, square.
    let full = computed(crate::shell::stage_full);
    view()
        .absolute()
        .style_with(move |s| {
            let size = window();
            let (w, h) = (size.width.0, size.height.0);
            if theater.get() {
                let (l, t, r, b) = crate::shell::stage_frame();
                s.left(px(l)).top(px(t)).w(px((w - l - r).max(160.0))).h(px((h - t - b).max(90.0)))
            } else {
                let bottom = 108.0;
                s.left(px(w - 20.0 - 320.0)).top(px(h - bottom - 180.0)).w(px(320.0)).h(px(180.0))
            }
        })
        .transition_all()
        .duration(motion::SLOW)
        .ease_bezier(0.22, 1.0, 0.36, 1.0)
        .rounded(move || if full.get() { px(0.0) } else { tokens::radius_lg() })
        .overflow_hidden()
        .bg(black())
        .border(move || px(if full.get() { 0.0 } else { 1.0 }))
        .border_color(move || tokens::border())
        .shadow_xl()
        .pointer_events(PointerEvents::Auto)
        .group()
        .bind_motion(&motion::entering(motion::grow(0.9, motion::SLOW, 0.0)))
        .child(content)
        .child(
            view()
                .absolute()
                .top(px(6.0))
                .right(px(6.0))
                .flex_row()
                .gap(px(4.0))
                .opacity(0.0)
                .transition_opacity()
                .duration(motion::FAST)
                .group_hover(|s| s.opacity(1.0))
                .child(when(move || !theater.get(), || {
                    view().rounded_full().bg(move || tokens::scrim()).child(
                        icon_button(Icon::Expand, t!("video.open"), Variant::Ghost, Size::Sm, || {
                            crate::shell::go(crate::shell::Route::Video)
                        })
                        .text_color(move || tokens::brand_foreground()),
                    )
                }))
                // On the Visualizer's stage: into full screen, and back.
                .child(when(move || theater.get() && !full.get(), || {
                    view().rounded_full().bg(move || tokens::scrim()).child(
                        icon_button(Icon::Fullscreen, t!("video.fullscreen"), Variant::Ghost, Size::Sm, || {
                            crate::shell::set_stage_full(true)
                        })
                        .text_color(move || tokens::brand_foreground()),
                    )
                }))
                .child(when(move || full.get(), || {
                    view().rounded_full().bg(move || tokens::scrim()).child(
                        icon_button(Icon::FullscreenExit, t!("video.exit_fullscreen"), Variant::Ghost, Size::Sm, || {
                            crate::shell::set_stage_full(false)
                        })
                        .text_color(move || tokens::brand_foreground()),
                    )
                }))
                .child(
                    view()
                        .rounded_full()
                        .bg(move || tokens::scrim())
                        .child(icon_button(Icon::Close, t!("player.stop"), Variant::Ghost, Size::Sm, super::stop).text_color(move || tokens::brand_foreground())),
                ),
        )
}

fn embed_player(embed: super::Embed) -> AnyElement {
    let session = embed.session;
    let ended = stored(false);
    let url = embed.url.clone();
    let mut player = crate::blocker::web_view(move || url.clone())
        .element_ref(&super::web_ref())
        .incognito(false)
        .scrollable(false)
        .size_full()
        .on_message(move |data: &str| {
            let Ok(value) = serde_json::from_str::<Value>(data) else { return };
            session::bridge_reported(session);
            if value.get("t").and_then(Value::as_str) != Some("state") {
                return;
            }
            let position = value.get("pos").and_then(Value::as_u64).unwrap_or(0);
            let duration = value.get("dur").and_then(Value::as_u64);
            super::report_position(position, duration);
            if value.get("ended").and_then(Value::as_bool) == Some(true) {
                if !ended.replace(true) {
                    super::report_ended();
                }
            } else if value.get("playing").and_then(Value::as_bool) == Some(true) {
                super::report_status(Status::Playing);
            } else if super::status_untracked() != Status::Loading {
                super::report_status(Status::Paused);
            }
        })
        .on_error(|message: &str| log::warn!("video: {message}"));
    if let Some(script) = embed.script {
        player = player.injected_java_script(crate::blocker::page_script(script));
    }
    player.into_element()
}
