//! The app's pages and players, composed from `ui`.

pub mod dj;
pub mod history;
pub mod home;
pub mod library;
pub mod modern;
pub mod now_playing;
pub mod player_bar;
pub mod playlist;
pub mod playlists;
pub mod remote_playlist;
pub mod queue;
pub mod radio;
pub mod search;
pub mod settings;
pub mod shaders;
pub mod skins;
pub mod themes;
pub mod sources;
pub mod tracks;
pub mod video;
pub mod visuals;
pub mod winamp;

use nsh_core::prelude::*;

/// A page's padding: generous on wide windows, tighter on phones (tracked:
/// read it in a binding so the padding follows the window as it resizes).
pub fn gutter() -> f32 {
    if window().width.0 < 640.0 { 16.0 } else { 32.0 }
}

/// A scrolling page of sections.
pub fn scrolling(content: View) -> impl IntoElement {
    scroll().flex_1().child(content.px(move || px(gutter())).pt(px(28.0)).pb(px(40.0)).gap(px(28.0)).pt_safe_area_plus(px(20.0)))
}

/// A page whose list scrolls under a fixed header.
pub fn with_list(header: impl IntoElement, list: impl IntoElement) -> View {
    view()
        .flex_1()
        .min_h(px(0.0))
        .child(view().px(move || px(gutter())).pt_safe_area_plus(px(28.0)).pb_3().gap_4().child(header))
        .child(view().flex_1().min_h(px(0.0)).px(move || px(gutter() - 12.0)).child(list))
}
