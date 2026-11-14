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
