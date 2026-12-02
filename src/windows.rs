//! The app's windows on the desktops. The main window is a [`window`] of
//! the app's own (NSH's window model: the app root is an invisible host).
//! Closing it hides it rather than ending the app, so the music and the
//! Winamp player go on; the Dock icon (or the Winamp player's menu) brings
//! it back, and Quit ends the app (`nsh.json` `application.quitMode` is
//! `explicit`). It has no system title bar: the app fills it to the top,
//! the traffic lights over its sidebar, beside its own sidebar and
//! back / forward buttons ([`crate::shell`]). It opens where the user
//! left it.
//!
//! [`window`]: nsh_core::element::desktop::window

use nsh_core::prelude::*;

#[cfg(not(target_arch = "wasm32"))]
use nsh_core::element::desktop::WindowRef;

#[cfg(not(target_arch = "wasm32"))]
thread_local! {
    /// The main window, once it opens (tracked, so what reads its state
    /// follows it).
    static MAIN: std::cell::Cell<Option<Signal<Option<WindowRef>>>> = const { std::cell::Cell::new(None) };
}

#[cfg(not(target_arch = "wasm32"))]
fn main_ref() -> Signal<Option<WindowRef>> {
    MAIN.with(|m| match m.get() {
        Some(s) => s,
        None => {
            let s = crate::ui::root::run(|| signal(None));
            m.set(Some(s));
            s
        }
    })
}

/// The main window, showing `content`; off the desktops, `content` in the
/// app's one surface.
#[cfg(not(target_arch = "wasm32"))]
pub fn main<E: IntoElement + 'static>(content: impl Fn() -> E + 'static) -> impl IntoElement {
    use nsh_core::{
        desktop::{TitleBarOptions, TitleBarStyle, WindowAttributes, WindowKind},
        element::desktop::{current_window, on_reopen, window},
    };
    // The Dock icon (or the taskbar's) brings a hidden window back.
    on_reopen(show_main);
    let mut attributes = WindowAttributes::default();
    attributes.close_on_press = Some(false);
    attributes.min_size = Some(Some(size(px(360.0), px(520.0))));
    let mut title_bar = TitleBarOptions::default();
    title_bar.style = TitleBarStyle::Hidden;
    title_bar.height = Some(px(crate::shell::TITLE_ROW));
    attributes.title_bar = Some(title_bar);
    window()
        .id("main")
        .kind(WindowKind::Normal)
        .title("Anyamp")
        .default_size(size(px(1200.0), px(800.0)))
        .restore_bounds(true)
        .attributes(attributes)
        .on_close_press(|_| {
            if let Some(main) = main_ref().get_untracked() {
                main.hide();
            }
        })
        .content(move || {
            main_ref().set(Some(current_window()));
            content()
        })
}

#[cfg(target_arch = "wasm32")]
pub fn main<E: IntoElement + 'static>(content: impl Fn() -> E + 'static) -> impl IntoElement {
    content()
}

/// Whether the main window is on screen (tracked).
pub fn main_visible() -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    {
        main_ref().with(|m| m.as_ref().is_none_or(|w| w.state().is_none_or(|s| s.visible || s.minimized)))
    }
    #[cfg(target_arch = "wasm32")]
    {
        true
    }
}

/// Shows the main window and brings it forward.
pub fn show_main() {
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(main) = main_ref().get_untracked() {
        main.focus();
    }
}

/// Ends the app.
pub fn quit() {
    #[cfg(not(target_arch = "wasm32"))]
    nsh_core::element::desktop::quit();
}
