//! Short messages over the app: a success, a failure. They rise in from the
//! bottom, stay four seconds (longer while hovered), and leave.

use std::{cell::Cell, time::Duration};

use nsh_core::prelude::*;

use super::{
    icons::{Icon, icon},
    motion, tokens,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Success,
    Error,
    Info,
}

#[derive(Clone, Debug, PartialEq)]
struct Toast {
    id: u64,
    kind: Kind,
    message: String,
}

thread_local! {
    static STORE: Cell<Option<(Signal<Vec<Toast>>, Stored<u64>)>> = const { Cell::new(None) };
}

fn push(kind: Kind, message: String) {
    let Some((toasts, next)) = STORE.with(|s| s.get()) else {
        log::warn!("{message}");
        return;
    };
    let id = next.with(|n| {
        *n += 1;
        *n
    });
    toasts.update(|t| {
        t.push(Toast { id, kind, message });
        // Three at most: the oldest goes.
        if t.len() > 3 {
            t.remove(0);
        }
    });
}

pub fn success(message: impl Into<String>) {
    push(Kind::Success, message.into());
}

pub fn error(message: impl Into<String>) {
    let message = message.into();
    log::warn!("{message}");
    push(Kind::Error, message);
}

pub fn info(message: impl Into<String>) {
    push(Kind::Info, message.into());
}

/// The toasts' layer, mounted once at the root.
pub fn host() -> impl IntoElement {
    let toasts = signal(Vec::<Toast>::new());
    STORE.with(|s| s.set(Some((toasts, stored(0)))));
    view()
        .absolute()
        .left(px(0.0))
        .right(px(0.0))
        .bottom(px(112.0))
        .items_center()
        .gap_2()
        .pointer_events(PointerEvents::BoxNone)
        .child(each(toasts, |t: &Toast| t.id, move |toast, _| {
            let toast = toast.get_untracked();
            let id = toast.id;
            let dismiss = move || toasts.update(|t| t.retain(|t| t.id != id));
            set_timeout(Duration::from_millis(if toast.kind == Kind::Error { 6000 } else { 4000 }), dismiss);
            let (which, tone): (Icon, fn() -> AdaptiveColor) = match toast.kind {
                Kind::Success => (Icon::Check, tokens::success),
                Kind::Error => (Icon::Alert, tokens::destructive),
                Kind::Info => (Icon::Info, tokens::primary),
            };
            view()
                .flex_row()
                .items_center()
                .gap_3()
                .max_w(px(520.0))
                .pl_3()
                .pr_2()
                .py_2()
                .rounded(move || tokens::radius())
                .bg(move || tokens::popover())
                .border_1()
                .border_color(move || tokens::border())
                .shadow_lg()
                .role(AccessibilityRole::Alert)
                .bind_motion(&motion::entering(motion::grow(0.94, motion::SLOW, 0.0)))
                .child(
                    view()
                        .size(px(24.0))
                        .rounded_full()
                        .items_center()
                        .justify_center()
                        .bg(move || tone().opacity(0.15))
                        .child(icon(which, 14.0).text_color(move || tone())),
                )
                .child(text(toast.message).text_size(px(13.0)).flex_shrink(1.0).number_of_lines(3))
                .child(super::button::icon_button(
                    Icon::Close,
                    t!("common.dismiss"),
                    super::button::Variant::Ghost,
                    super::button::Size::Sm,
                    dismiss,
                ))
        }))
}
