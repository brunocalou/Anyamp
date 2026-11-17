//! Work that must outlive the view that started it (a menu that closes as
//! its item runs): it runs under the app's root, which lives as long as
//! the app.

use std::cell::Cell;

use nsh_core::prelude::*;

thread_local! {
    static ROOT: Cell<Option<Owner>> = const { Cell::new(None) };
}

/// Keeps the root's owner (called once, by the root).
pub fn init() {
    ROOT.with(|r| r.set(Some(Owner::current())));
    scroll_bars();
}

/// The app's scroll bars, in place of the platform's on every scroll view
/// and list: thin, in the theme's colors, shown whenever there is more to
/// scroll to and never while the content fits (the platform's, with
/// "always show" on, draw an empty track even on a two-item menu).
fn scroll_bars() {
    let mut look = nsh_base::ScrollbarLook::default();
    look.class = Some("absolute top-0 right-0 bottom-0 w-[10px] p-[2px]".into());
    look.thumb_class = Some("w-full rounded-full bg-foreground/25 hover:bg-foreground/45 active:bg-foreground/55".into());
    let mut theme = nsh_base::ScrollbarTheme::default();
    theme.mode = nsh_base::ScrollbarMode::Always;
    theme.min_thumb_length = px(32.0);
    theme.vertical = Some(look);
    nsh_base::set_scrollbar_theme(Some(theme));
}

/// Runs `f` under the root: tasks and menus it starts outlive the caller.
pub fn run<R>(f: impl FnOnce() -> R) -> R {
    match ROOT.with(|r| r.get()) {
        Some(owner) => owner.run(f),
        None => f(),
    }
}

/// Spawns `task` under the root.
pub fn spawn_task(task: impl std::future::Future<Output = ()> + 'static) {
    run(|| {
        spawn(task);
    });
}
