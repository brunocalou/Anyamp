//! WebKitGTK content filters (Linux): a `UserContentFilterStore` in the
//! app's data compiles a list once and keeps it; each web view gets the
//! filters through its `UserContentManager`.

use std::{
    cell::RefCell,
    path::PathBuf,
    rc::Rc,
    sync::Mutex,
};

use webkit6::{
    UserContentFilter, UserContentFilterStore, WebView, gio, glib,
    gtk::{self, prelude::*},
    prelude::*,
};

use super::State;

static STATE: Mutex<State> = Mutex::new(State::Idle);

thread_local! {
    /// The compiled filters (main thread).
    static FILTERS: RefCell<Vec<UserContentFilter>> = const { RefCell::new(Vec::new()) };
}

pub(super) fn state() -> State {
    STATE.lock().map(|s| *s).unwrap_or(State::Failed)
}

fn set_state(state: State) {
    if let Ok(mut s) = STATE.lock() {
        *s = state;
    }
}

/// Loads the compiled filters from `dir`, compiling those it does not have
/// yet (main thread); [`state`] says when they are ready.
pub(super) fn prepare(dir: Option<PathBuf>) {
    {
        let Ok(mut s) = STATE.lock() else { return };
        if *s != State::Idle {
            return;
        }
        *s = State::Preparing;
    }
    let lists = super::lists();
    let Some(dir) = dir.filter(|d| std::fs::create_dir_all(d).is_ok()) else {
        log::warn!("blocker: no folder for the content filters");
        return set_state(State::Failed);
    };
    if lists.is_empty() {
        return set_state(State::Failed);
    }
    forget_stale(&dir, &lists);
    let store = UserContentFilterStore::new(&dir.to_string_lossy());
    let left = Rc::new(RefCell::new(lists.len()));
    for (name, id) in lists {
        let left = left.clone();
        let finish = move |filter: Option<UserContentFilter>| {
            if let Some(filter) = filter {
                FILTERS.with(|f| f.borrow_mut().push(filter));
            }
            let mut left = left.borrow_mut();
            *left -= 1;
            if *left == 0 {
                let count = FILTERS.with(|f| f.borrow().len());
                log::info!("blocker: {count} content filters ready");
                set_state(if count > 0 { State::Ready } else { State::Failed });
            }
        };
        let compile_store = store.clone();
        store.load(&id.clone(), None::<&gio::Cancellable>, move |loaded| {
            if let Ok(filter) = loaded {
                return finish(Some(filter));
            }
            let Some(json) = super::rules(&name) else { return finish(None) };
            let bytes = glib::Bytes::from_owned(json.into_bytes());
            compile_store.save(&id, &bytes, None::<&gio::Cancellable>, move |saved| match saved {
                Ok(filter) => finish(Some(filter)),
                Err(e) => {
                    log::warn!("blocker: cannot compile {name}: {e}");
                    finish(None);
                }
            });
        });
    }
}

/// Adds the filters to the web view tagged `tag` (main thread); `false` if
/// no window has it yet.
pub(super) fn install(tag: &str) -> bool {
    for window in gtk::Window::list_toplevels() {
        let Some(holder) = find(&window, &|w| w.widget_name() == tag) else { continue };
        let Some(web) = find(&holder, &|w| w.is::<WebView>()).and_then(|w| w.downcast::<WebView>().ok()) else {
            return false;
        };
        let Some(manager) = web.user_content_manager() else { return false };
        FILTERS.with(|filters| {
            for filter in filters.borrow().iter() {
                manager.add_filter(filter);
            }
        });
        return true;
    }
    false
}

/// The first widget of `widget`'s tree (itself included) that is `wanted`.
fn find(widget: &gtk::Widget, wanted: &dyn Fn(&gtk::Widget) -> bool) -> Option<gtk::Widget> {
    if wanted(widget) {
        return Some(widget.clone());
    }
    let mut child = widget.first_child();
    while let Some(c) = child {
        if let Some(found) = find(&c, wanted) {
            return Some(found);
        }
        child = c.next_sibling();
    }
    None
}

/// Deletes the compiled filters of older versions of the lists (WebKit
/// names its files after their identifiers).
fn forget_stale(dir: &std::path::Path, current: &[(String, String)]) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.contains("anyamp-") && !current.iter().any(|(_, id)| name.contains(id.as_str())) {
            log::info!("blocker: removing old filter {name}");
            let _ = std::fs::remove_file(entry.path());
        }
    }
}
