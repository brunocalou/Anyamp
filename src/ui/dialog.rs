//! Confirmations: the platform's own alert (NSH's `AlertDialog`), over the
//! window the user is in. Cancel takes Escape, and a button that destroys
//! something is never the one Return presses, so nothing is deleted by
//! accident.

use std::cell::Cell;

use nsh_base::alert_dialog;
use nsh_core::prelude::*;

use super::root;

const CONFIRM: &str = "confirm";

thread_local! {
    /// The alerts shown now.
    static OPEN: Cell<Option<Signal<u32>>> = const { Cell::new(None) };
}

/// Leaves an open alert its keys: on the web the app's shortcuts come
/// before it, and a page's Escape (select mode) or Space (play) would take
/// the one that closes the alert or presses its button. The newest binding
/// of a key wins, and these let it go on. Mounted once, by the root.
pub fn host() -> impl IntoElement {
    let open = signal(0);
    OPEN.with(|o| o.set(Some(open)));
    when(move || open.get() > 0, || {
        for key in ["escape", "space"] {
            on_key_with(key, KeyOptions { pass_through: true, ..KeyOptions::default() }, |_| {});
        }
        view().absolute().size(px(0.0))
    })
}

fn count(change: i32) {
    if let Some(open) = OPEN.with(Cell::get) {
        open.update(|n| *n = n.saturating_add_signed(change));
    }
}

/// Asks to confirm an action that destroys something: `action` is its
/// button ("Delete"), `on_confirm` what it does (it runs under the app's
/// root: the view that asked may be gone by then).
pub fn ask_destructive(title: String, body: String, action: String, on_confirm: impl Fn() + 'static) {
    root::spawn_task(async move {
        count(1);
        let answer = alert_dialog()
            .title(title)
            .description(body)
            .cancel("cancel", t!("common.cancel"))
            .destructive(CONFIRM, action)
            .close_on_escape(true)
            .close_on_backdrop_press(true)
            .show()
            .await;
        count(-1);
        match answer {
            Ok(answer) if answer.action.as_deref() == Some(CONFIRM) => root::run(on_confirm),
            Ok(_) => {}
            Err(e) => log::warn!("dialog: {e}"),
        }
    });
}
