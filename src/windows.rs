//! The app's windows on the desktops. Closing the main window hides it
//! rather than ending the app, so the music and the Winamp player go on;
//! the Dock icon (or the Winamp player's menu) brings it back, and Quit
//! ends the app. The main window has no system title bar: the app fills it
//! to the top, the traffic lights over its sidebar, beside its own
//! sidebar and back / forward buttons ([`crate::shell`]).

/// Makes the main window hide when closed.
#[cfg(not(target_arch = "wasm32"))]
pub fn init() {
    use nsh_core::{
        desktop::{TitleBarOptions, TitleBarStyle, WindowAttributes},
        element::desktop::main_window,
    };
    let main = main_window();
    let mut attributes = WindowAttributes::default();
    attributes.close_on_press = Some(false);
    let mut title_bar = TitleBarOptions::default();
    title_bar.style = TitleBarStyle::Hidden;
    title_bar.height = Some(nsh_core::prelude::px(crate::shell::TITLE_ROW));
    attributes.title_bar = Some(title_bar);
    main.set(attributes);
    let hide = main.clone();
    main.on_close_press(move |_| hide.hide());
}

#[cfg(target_arch = "wasm32")]
pub fn init() {}

/// Whether the main window is on screen (tracked).
pub fn main_visible() -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    {
        nsh_core::element::desktop::main_window().state().is_none_or(|s| s.visible || s.minimized)
    }
    #[cfg(target_arch = "wasm32")]
    {
        true
    }
}

/// Shows the main window and brings it forward.
pub fn show_main() {
    #[cfg(not(target_arch = "wasm32"))]
    nsh_core::element::desktop::main_window().focus();
}

/// Ends the app.
pub fn quit() {
    #[cfg(not(target_arch = "wasm32"))]
    nsh_core::element::desktop::quit();
}
