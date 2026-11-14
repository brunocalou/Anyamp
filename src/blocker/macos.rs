//! WebKit content rule lists (macOS): `WKContentRuleListStore` compiles a
//! list once and keeps it on disk; each web view gets the lists through
//! its `WKUserContentController`.

use std::{
    cell::RefCell,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

use block2::RcBlock;
use objc2::{
    msg_send,
    rc::Retained,
    runtime::{AnyClass, AnyObject},
};
use objc2_foundation::{NSArray, NSString};

use super::State;

static STATE: Mutex<State> = Mutex::new(State::Idle);

thread_local! {
    /// The compiled lists (main thread).
    static LISTS: RefCell<Vec<Retained<AnyObject>>> = const { RefCell::new(Vec::new()) };
}

pub(super) fn state() -> State {
    STATE.lock().map(|s| *s).unwrap_or(State::Failed)
}

fn set_state(state: State) {
    if let Ok(mut s) = STATE.lock() {
        *s = state;
    }
}

/// Looks the compiled lists up, compiling those WebKit does not have yet
/// (main thread); [`state`] says when they are ready.
pub(super) fn prepare() {
    {
        let Ok(mut s) = STATE.lock() else { return };
        if *s != State::Idle {
            return;
        }
        *s = State::Preparing;
    }
    let lists = super::lists();
    let Some(store) = store() else {
        log::warn!("blocker: WebKit has no content rule list store");
        return set_state(State::Failed);
    };
    if lists.is_empty() {
        return set_state(State::Failed);
    }
    // SAFETY: WebKit's documented API (WKContentRuleListStore), on the main
    // thread; the blocks are copied by WebKit and called on the main thread.
    unsafe { forget_stale(&store, lists.clone()) };
    let left = Arc::new(AtomicUsize::new(lists.len()));
    for (name, id) in lists {
        let left = left.clone();
        let store_for_compile = store.clone();
        let finish = move |list: Option<Retained<AnyObject>>| {
            if let Some(list) = list {
                LISTS.with(|l| l.borrow_mut().push(list));
            }
            if left.fetch_sub(1, Ordering::AcqRel) == 1 {
                let count = LISTS.with(|l| l.borrow().len());
                log::info!("blocker: {count} content rule lists ready");
                set_state(if count > 0 { State::Ready } else { State::Failed });
            }
        };
        let finish = Arc::new(Mutex::new(Some(finish)));
        let key = NSString::from_str(&id);
        let looked_up = RcBlock::new(move |list: *mut AnyObject, _error: *mut AnyObject| {
            // SAFETY: WebKit passes a live list, or nil.
            if let Some(list) = unsafe { Retained::retain(list) } {
                if let Some(finish) = finish.lock().ok().and_then(|mut f| f.take()) {
                    finish(Some(list));
                }
                return;
            }
            let Some(json) = super::rules(&name) else {
                if let Some(finish) = finish.lock().ok().and_then(|mut f| f.take()) {
                    finish(None);
                }
                return;
            };
            let finish = finish.clone();
            let name = name.clone();
            let compiled = RcBlock::new(move |list: *mut AnyObject, error: *mut AnyObject| {
                // SAFETY: WebKit passes a live list, or nil and an error.
                let list = unsafe { Retained::retain(list) };
                if list.is_none() {
                    log::warn!("blocker: cannot compile {name}: {}", unsafe { describe(error) });
                }
                if let Some(finish) = finish.lock().ok().and_then(|mut f| f.take()) {
                    finish(list);
                }
            });
            let id = NSString::from_str(&id);
            let json = NSString::from_str(&json);
            // SAFETY: as above.
            let _: () = unsafe {
                msg_send![
                    &store_for_compile,
                    compileContentRuleListForIdentifier: &*id,
                    encodedContentRuleList: &*json,
                    completionHandler: &*compiled
                ]
            };
        });
        // SAFETY: as above.
        let _: () = unsafe { msg_send![&store, lookUpContentRuleListForIdentifier: &*key, completionHandler: &*looked_up] };
    }
}

/// Adds the lists to the web view tagged `tag` (main thread); `false` if
/// no window has it yet.
pub(super) fn install(tag: &str) -> bool {
    // SAFETY: AppKit's and WebKit's documented API, on the main thread.
    unsafe {
        let (Some(app_class), Some(web_class)) = (AnyClass::get(c"NSApplication"), AnyClass::get(c"WKWebView")) else {
            return false;
        };
        let app: Option<Retained<AnyObject>> = msg_send![app_class, sharedApplication];
        let Some(app) = app else { return false };
        let windows: Option<Retained<NSArray<AnyObject>>> = msg_send![&app, windows];
        for window in windows.into_iter().flat_map(|w| w.to_vec()) {
            let content: Option<Retained<AnyObject>> = msg_send![&window, contentView];
            let Some(holder) = content.and_then(|c| tagged(&c, tag)) else { continue };
            let Some(web) = find(&holder, web_class) else { return false };
            let config: Option<Retained<AnyObject>> = msg_send![&web, configuration];
            let controller: Option<Retained<AnyObject>> = config.and_then(|c| msg_send![&c, userContentController]);
            let Some(controller) = controller else { return false };
            LISTS.with(|lists| {
                for list in lists.borrow().iter() {
                    let _: () = msg_send![&controller, addContentRuleList: &**list];
                }
            });
            return true;
        }
    }
    false
}

/// The view in `view`'s tree whose accessibility identifier is `tag`.
unsafe fn tagged(view: &AnyObject, tag: &str) -> Option<Retained<AnyObject>> {
    // SAFETY: NSView's documented API.
    unsafe {
        let id: Option<Retained<NSString>> = msg_send![view, accessibilityIdentifier];
        if id.is_some_and(|id| id.to_string() == tag) {
            return Retained::retain(view as *const AnyObject as *mut AnyObject);
        }
        let subviews: Option<Retained<NSArray<AnyObject>>> = msg_send![view, subviews];
        for sub in subviews?.iter() {
            if let Some(found) = tagged(&sub, tag) {
                return Some(found);
            }
        }
        None
    }
}

/// The view of `class` in `view`'s tree.
unsafe fn find(view: &AnyObject, class: &AnyClass) -> Option<Retained<AnyObject>> {
    // SAFETY: NSView's documented API.
    unsafe {
        let is: bool = msg_send![view, isKindOfClass: class];
        if is {
            return Retained::retain(view as *const AnyObject as *mut AnyObject);
        }
        let subviews: Option<Retained<NSArray<AnyObject>>> = msg_send![view, subviews];
        for sub in subviews?.iter() {
            if let Some(found) = find(&sub, class) {
                return Some(found);
            }
        }
        None
    }
}

/// WebKit's store of compiled lists (the app's own, in its container).
fn store() -> Option<Retained<AnyObject>> {
    let class = AnyClass::get(c"WKContentRuleListStore")?;
    // SAFETY: WebKit's documented API.
    unsafe { msg_send![class, defaultStore] }
}

/// Removes the compiled lists of older versions of the lists.
unsafe fn forget_stale(store: &Retained<AnyObject>, current: Vec<(String, String)>) {
    let target = store.clone();
    let listed = RcBlock::new(move |ids: *mut NSArray<NSString>| {
        // SAFETY: WebKit passes a live array of identifiers, or nil.
        let Some(ids) = (unsafe { ids.as_ref() }) else { return };
        for id in ids.iter() {
            if super::stale(&id.to_string(), &current) {
                log::info!("blocker: removing old rules {id}");
                let done = RcBlock::new(|_error: *mut AnyObject| {});
                // SAFETY: WebKit's documented API.
                let _: () = unsafe { msg_send![&target, removeContentRuleListForIdentifier: &*id, completionHandler: &*done] };
            }
        }
    });
    // SAFETY: WebKit's documented API.
    let _: () = unsafe { msg_send![store, getAvailableContentRuleListIdentifiers: &*listed] };
}

/// An NSError's description.
unsafe fn describe(error: *mut AnyObject) -> String {
    // SAFETY: `error` is a live NSError, or nil.
    let Some(error) = (unsafe { error.as_ref() }) else { return "unknown error".into() };
    let text: Option<Retained<NSString>> = unsafe { msg_send![error, localizedDescription] };
    text.map(|t| t.to_string()).unwrap_or_default()
}
