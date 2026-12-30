//! Confirmations: the platform's own alert (NSH's `AlertDialog`), over the
//! window the user is in. Cancel takes Escape, and a button that destroys
//! something is never the one Return presses, so nothing is deleted by
//! accident.

use nsh_base::alert_dialog;

use super::root;

const CONFIRM: &str = "confirm";

/// Asks to confirm an action that destroys something: `action` is its
/// button ("Delete"), `on_confirm` what it does (it runs under the app's
/// root: the view that asked may be gone by then).
pub fn ask_destructive(title: String, body: String, action: String, on_confirm: impl Fn() + 'static) {
    root::spawn_task(async move {
        let answer = alert_dialog()
            .title(title)
            .description(body)
            .cancel("cancel", nsh_core::prelude::t!("common.cancel"))
            .destructive(CONFIRM, action)
            .close_on_escape(true)
            .close_on_backdrop_press(true)
            .show()
            .await;
        match answer {
            Ok(answer) if answer.action.as_deref() == Some(CONFIRM) => root::run(on_confirm),
            Ok(_) => {}
            Err(e) => log::warn!("dialog: {e}"),
        }
    });
}
