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

/// Shows the main window and brings it forward.
pub fn show_main() {
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(main) = main_ref().get_untracked() {
        main.focus();
    }
}

#[cfg(not(target_arch = "wasm32"))]
thread_local! {
    /// The main window's mode before [`set_full_screen`] changed it.
    static BEFORE_FULL: std::cell::Cell<Option<nsh_core::desktop::WindowMode>> = const { std::cell::Cell::new(None) };
}

/// Whether the main window (the page, on the web) is in full screen;
/// `None` before the window says. Tracked on the desktops; the web has no
/// signal of it, so what follows it there asks again.
pub fn is_full_screen() -> Option<bool> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let state = main_ref().get()?.state()?;
        Some(state.mode == nsh_core::desktop::WindowMode::FullScreen)
    }
    #[cfg(target_arch = "wasm32")]
    Some(crate::web::is_fullscreen())
}

/// Puts the main window in full screen, or back in the mode it had (a
/// window that already was in full screen stays there). macOS itself
/// brings a window back from full screen as it was, zoomed or not, so
/// there it is only asked to leave.
pub fn set_full_screen(on: bool) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        use nsh_core::desktop::WindowMode;
        let Some(main) = main_ref().get_untracked() else { return };
        if on {
            let mode = untracked(|| main.state()).map(|s| s.mode).unwrap_or_default();
            if mode != WindowMode::FullScreen {
                BEFORE_FULL.with(|b| b.set(Some(mode)));
                main.set_mode(WindowMode::FullScreen);
            }
        } else if let Some(mode) = BEFORE_FULL.with(std::cell::Cell::take) {
            main.set_mode(if cfg!(target_os = "macos") { WindowMode::Normal } else { mode });
        }
    }
    #[cfg(target_arch = "wasm32")]
    crate::web::fullscreen(on);
}

/// Takes the main window out of full screen however it went in (the
/// system's green button, its menu, [`set_full_screen`]), back to the mode
/// it had where the app knows it (as [`set_full_screen`]). Elsewhere, and
/// while it is not in full screen, nothing happens.
pub fn leave_full_screen() {
    #[cfg(not(target_arch = "wasm32"))]
    {
        use nsh_core::desktop::WindowMode;
        let Some(main) = main_ref().get_untracked() else { return };
        if untracked(|| main.state()).is_some_and(|s| s.mode == WindowMode::FullScreen) {
            let before = BEFORE_FULL.with(std::cell::Cell::take).unwrap_or(WindowMode::Normal);
            main.set_mode(if cfg!(target_os = "macos") { WindowMode::Normal } else { before });
        }
    }
}

/// Ends the app.
pub fn quit() {
    #[cfg(not(target_arch = "wasm32"))]
    {
        // The windows go at once: quitting closes only the app root's
        // (invisible) window, so the others would stay on screen while
        // the app stops.
        if let Some(main) = main_ref().get_untracked() {
            main.hide();
        }
        others().with_untracked(|o| o.iter().for_each(WindowRef::hide));
        force_exit_soon();
        nsh_core::element::desktop::quit();
    }
}

#[cfg(not(target_arch = "wasm32"))]
thread_local! {
    /// The app's windows besides the main one (the skins' players), in the
    /// app's runtime (a window's ref holds signals: it goes with them).
    static OTHERS: std::cell::Cell<Option<Signal<Vec<WindowRef>>>> = const { std::cell::Cell::new(None) };
}

#[cfg(not(target_arch = "wasm32"))]
fn others() -> Signal<Vec<WindowRef>> {
    OTHERS.with(|o| match o.get() {
        Some(s) => s,
        None => {
            let s = crate::ui::root::run(|| signal(Vec::new()));
            o.set(Some(s));
            s
        }
    })
}

/// Counts `window` (a skin's, from its content) among the app's windows,
/// hidden at once when the app quits, while it is open.
#[cfg(not(target_arch = "wasm32"))]
pub fn track(window: WindowRef) {
    let list = others();
    list.update(|o| o.push(window.clone()));
    cleanup(move || list.update(|o| o.retain(|w| *w != window)));
}

/// Quitting always ends the app: ⌘Q (and the Quit item) goes through
/// [`quit`], and once the app starts quitting, however it does, the
/// process ends within a few seconds even if something it stops (a
/// provider's page, the audio) hangs.
pub fn init() {
    #[cfg(not(target_arch = "wasm32"))]
    {
        use nsh_core::element::desktop::{on_app_quit, on_quit_request};
        on_quit_request(quit);
        on_app_quit(|| {
            force_exit_soon();
            async {}
        });
    }
}

/// Whether the process is the app's to end (see [`keep_process`]).
#[cfg(not(target_arch = "wasm32"))]
static ENDS_PROCESS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// The process outlives the app: headless tests quit many apps in one,
/// which [`force_exit_soon`] would end (with success) at the first.
#[cfg(not(target_arch = "wasm32"))]
pub fn keep_process() {
    ENDS_PROCESS.store(false, std::sync::atomic::Ordering::SeqCst);
}

/// Ends the process in a few seconds, from a thread of its own, unless it
/// ended by then: what stopping the app waits for is cut short.
#[cfg(not(target_arch = "wasm32"))]
fn force_exit_soon() {
    if !ENDS_PROCESS.load(std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        std::thread::spawn(|| {
            std::thread::sleep(std::time::Duration::from_secs(3));
            log::warn!("quitting took too long: ending the app");
            std::process::exit(0);
        });
    });
}
