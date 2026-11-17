//! A confirmation over the app, drawn by the app (not the system's alert,
//! which neither moves nor shows at once): the scrim fades in and the card
//! grows from 0.96 as it rises; both leave faster than they came. Escape or
//! a press on the scrim cancels; Cancel holds the focus at first, so Return
//! never confirms a deletion by accident.

use std::{cell::Cell, rc::Rc, time::Duration};

use nsh_core::prelude::*;

use super::{
    button::{Size, Variant, button},
    motion, tokens,
};

/// What a confirmation asks.
#[derive(Clone)]
pub struct Confirm {
    pub title: String,
    pub body: String,
    /// The confirming button's label ("Delete").
    pub action: String,
    /// The action destroys something: its button is the danger one.
    pub destructive: bool,
    pub on_confirm: Rc<dyn Fn()>,
}

#[derive(Clone, Copy)]
struct Store {
    /// The confirmation shown (its number), if any.
    shown: Signal<Option<u64>>,
    /// It is leaving.
    closing: Signal<bool>,
    content: Stored<Option<Confirm>>,
    next: Stored<u64>,
}

thread_local! {
    static STORE: Cell<Option<Store>> = const { Cell::new(None) };
}

/// Asks `confirm` over the app.
pub fn confirm(confirm: Confirm) {
    let Some(store) = STORE.with(|s| s.get()) else {
        log::warn!("no dialog host: {}", confirm.title);
        return;
    };
    let id = store.next.with(|n| {
        *n += 1;
        *n
    });
    store.content.replace(Some(confirm));
    store.closing.set(false);
    store.shown.set(Some(id));
}

/// Asks to confirm an action that destroys something: `action` is its
/// button ("Delete"), `on_confirm` what it does.
pub fn ask_destructive(title: String, body: String, action: String, on_confirm: impl Fn() + 'static) {
    confirm(Confirm { title, body, action, destructive: true, on_confirm: Rc::new(on_confirm) });
}

/// Closes the confirmation shown, running its action when `confirmed`.
fn close(store: Store, confirmed: bool) {
    if store.closing.get_untracked() || store.shown.get_untracked().is_none() {
        return;
    }
    let action = store.content.with(|c| c.as_ref().map(|c| c.on_confirm.clone()));
    store.closing.set(true);
    let leaving = store.shown.get_untracked();
    let ms = if reduce_motion() { 0 } else { motion::FAST as u64 };
    set_timeout(Duration::from_millis(ms), move || {
        // A confirmation asked meanwhile stays.
        if store.shown.get_untracked() == leaving {
            store.shown.set(None);
            store.closing.set(false);
            store.content.replace(None);
        }
    });
    if confirmed && let Some(action) = action {
        action();
    }
}

/// The confirmations' layer, mounted once at the root.
pub fn host() -> impl IntoElement {
    let store = Store { shown: signal(None), closing: signal(false), content: stored(None), next: stored(0) };
    STORE.with(|s| s.set(Some(store)));
    dynamic(move || {
        let shown = store.shown.get();
        untracked(move || match (shown, store.content.with(|c| c.clone())) {
            (Some(_), Some(c)) => panel(store, c).into_element(),
            _ => view().into_element(),
        })
    })
}

fn panel(store: Store, c: Confirm) -> impl IntoElement {
    let cancel = move || close(store, false);
    on_key("escape", move |_| cancel());
    let first = element_ref();
    set_timeout(Duration::from_millis(0), move || first.focus());
    let leaving = move || store.closing.get();
    view()
        .absolute()
        .inset_0()
        .items_center()
        .justify_center()
        .p_6()
        .child(
            // The scrim: fades in, out as the card goes.
            view()
                .absolute()
                .inset_0()
                .transition_opacity()
                .duration(motion::FAST)
                .style_with(move |s| if leaving() { s.opacity(0.0) } else { s.opacity(1.0) })
                .child(
                    view()
                        .absolute()
                        .inset_0()
                        .bg(move || tokens::scrim())
                        .on_press(move |_: &PressEvent| cancel())
                        .bind_motion(&motion::entering(motion::rise(0.0, motion::BASE, 0.0))),
                ),
        )
        .child(
            view()
                .w_full()
                .max_w(px(400.0))
                .transition_all()
                .duration(motion::FAST)
                .ease_bezier(0.4, 0.0, 1.0, 1.0)
                .style_with(move |s| if leaving() { s.opacity(0.0).scale(0.97) } else { s.opacity(1.0).scale(1.0) })
                .child(
                    view()
                        .p_5()
                        .gap_2()
                        .rounded(move || tokens::radius_lg())
                        .bg(move || tokens::popover())
                        .border_1()
                        .border_color(move || tokens::border())
                        .shadow_xl()
                        .role(AccessibilityRole::Alert)
                        .bind_motion(&motion::entering(motion::grow(0.96, motion::SLOW, 0.0).values(
                            nsh_core::animation::MotionChannel::TranslateY,
                            [8.0, 0.0],
                        )))
                        .child(
                            text(c.title)
                                .text_size(px(16.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(move || tokens::foreground()),
                        )
                        .child(text(c.body).text_size(px(13.0)).text_color(move || tokens::muted_foreground()))
                        .child(
                            view()
                                .flex_row()
                                .justify_end()
                                .gap_2()
                                .pt_3()
                                .child(button(t!("common.cancel"), None, Variant::Outline, Size::Md, cancel).element_ref(&first))
                                .child(button(
                                    c.action,
                                    None,
                                    if c.destructive { Variant::Danger } else { Variant::Primary },
                                    Size::Md,
                                    move || close(store, true),
                                )),
                        ),
                ),
        )
}
