//! The providers' own web apps, signed in and kept running out of sight.
//! On the desktops Anyamp needs no API key or developer app for Spotify,
//! Apple Music, YouTube or SoundCloud: the user signs in on the provider's own page (a window showing
//! it), and a hidden web view keeps that session (its cookies live in the
//! app's web data). Searching, the user's library and playback all run as
//! scripts inside the provider's page, which plays the audio itself.
//!
//! A script given to [`App::boot`] runs in the page before its own scripts
//! and exposes `window.__anyamp`, which the plugin calls with [`eval`].

use std::{cell::RefCell, collections::HashMap, time::Duration};

use nsh_core::prelude::*;
use serde_json::Value;

/// Safari's own user agent: the providers serve their full web apps (and
/// let the user sign in) to it.
pub const SAFARI: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.5 Safari/605.1.15";

/// A provider's web app.
pub struct App {
    pub id: &'static str,
    pub name: &'static str,
    /// The page the hidden view keeps open.
    pub home: &'static str,
    /// The provider's sign-in page; it returns to `home` when done.
    pub sign_in: &'static str,
    /// A URL prefix that means the user is back from signing in.
    pub done_prefix: &'static str,
    /// A check run in the sign-in page that says the user is in, used in
    /// place of `done_prefix`. The page's storage then goes to the hidden
    /// page along with the cookies, for apps that keep the session there.
    pub signed_in: Option<&'static str>,
    /// Runs in the page before its own scripts.
    pub boot: &'static str,
    /// Signs out (visited in the hidden view).
    pub sign_out: &'static str,
}

#[derive(Clone, Copy)]
struct Slot {
    url: Signal<String>,
    el: ElementRef,
    /// The page loaded at least once since the URL was set.
    loaded: Signal<bool>,
    /// Shown (mounted): some plugin uses it.
    wanted: Signal<bool>,
}

#[derive(Clone, Copy)]
struct Store {
    slots: Stored<HashMap<&'static str, Slot>>,
    /// The app whose sign-in window is open.
    signing: Signal<Option<&'static str>>,
    /// How the last sign-in ended.
    outcome: Signal<Option<Result<(), String>>>,
}

thread_local! {
    static STORE: RefCell<Option<Store>> = const { RefCell::new(None) };
}

fn store() -> Store {
    STORE.with(|s| *s.borrow()).expect("webapp::init runs in the root")
}

/// Every app Anyamp can host.
pub fn apps() -> [&'static App; 4] {
    [&super::spotify::WEB, &super::applemusic::WEB, &super::youtube::WEB, &super::soundcloud::WEB]
}

pub fn init() {
    let slots: HashMap<&'static str, Slot> = apps()
        .into_iter()
        .map(|a| (a.id, Slot { url: signal(a.home.to_owned()), el: element_ref(), loaded: signal(false), wanted: signal(false) }))
        .collect();
    let s = Store { slots: stored(slots), signing: signal(None), outcome: signal(None) };
    STORE.with(|c| *c.borrow_mut() = Some(s));
}

fn slot(app: &App) -> Slot {
    store().slots.with(|m| m[app.id])
}

/// Whether the platform hosts web apps (the desktops; a web page cannot
/// script another site's page).
pub fn available() -> bool {
    cfg!(not(target_arch = "wasm32"))
}

/// Keeps `app`'s hidden page open (from now on).
pub fn want(app: &App) {
    let s = slot(app);
    if !s.wanted.get_untracked() {
        s.wanted.set(true);
    }
}

/// Opens `url` in `app`'s hidden page.
pub fn navigate(app: &App, url: String) {
    want(app);
    let s = slot(app);
    s.loaded.set(false);
    s.url.set(url);
}

/// The URL `app`'s hidden page was last sent to.
pub fn current_url(app: &App) -> String {
    slot(app).url.get_untracked()
}

/// Loads `app`'s page again (after signing in or out).
pub fn reload(app: &App) {
    let s = slot(app);
    s.loaded.set(false);
    s.el.reload();
}

/// Runs `script` in `app`'s hidden page and answers with its value (a
/// Promise's once it settles). The script is injected as it is (the
/// providers' pages forbid `eval`) and posts its result back through the
/// page's message bridge.
pub async fn eval(app: &App, script: &str) -> Result<Value, String> {
    want(app);
    let s = slot(app);
    for _ in 0..120 {
        if s.loaded.get_untracked() {
            break;
        }
        timer(Duration::from_millis(250)).await;
    }
    let mut last = String::from("timeout");
    // A navigation inside the page loses a script: it runs again.
    for _ in 0..3 {
        let id = NEXT_CALL.with(|n| {
            n.set(n.get() + 1);
            n.get()
        });
        s.el.inject_java_script(format!(
            "(async () => {{ let r; try {{ for (let i = 0; i < 80 && !window.__anyamp; i++) await new Promise(t => setTimeout(t, 250)); r = {{ ok: await ({script}) }}; }} catch (e) {{ r = {{ err: String(e && e.message || e) }}; }} if (r.ok === undefined) r.ok = null; window.nsh.postMessage(JSON.stringify(Object.assign({{ rpc: {id} }}, r))); }})()"
        ));
        // Waits up to 40 s for the answer.
        for _ in 0..160 {
            if let Some(answer) = ANSWERS.with(|a| a.borrow_mut().remove(&id)) {
                return answer;
            }
            timer(Duration::from_millis(250)).await;
        }
        last = "no answer".into();
    }
    Err(t!("webapp.unreachable", name = app.name, reason = last))
}

thread_local! {
    static NEXT_CALL: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    static ANSWERS: RefCell<HashMap<u64, Result<Value, String>>> = RefCell::new(HashMap::new());
}

/// A page's message: the answer to a call.
fn on_answer(data: &str) {
    let Ok(value) = serde_json::from_str::<Value>(data) else { return };
    // A player key typed while a hidden page held the keyboard
    // ([`KEY_GUARD`]).
    if let Some(key) = value.get("key").and_then(Value::as_str) {
        match key {
            "space" => crate::player::toggle(),
            "mod+right" => crate::player::next(),
            "mod+left" => crate::player::previous(),
            "escape" => crate::shell::escape_full_screen(),
            _ => {}
        }
        return;
    }
    let Some(id) = value.get("rpc").and_then(Value::as_u64) else { return };
    let answer = match value.get("err").and_then(Value::as_str) {
        Some(e) => Err(e.to_owned()),
        None => Ok(value.get("ok").cloned().unwrap_or(Value::Null)),
    };
    ANSWERS.with(|a| {
        let mut a = a.borrow_mut();
        if a.len() > 256 {
            a.clear();
        }
        a.insert(id, answer);
    });
}

/// Shows `app`'s sign-in page in a window; resolves once the user is back
/// on the app's home (signed in), or with an error if they close it.
pub async fn sign_in(app: &'static App) -> Result<(), String> {
    if !available() {
        return Err(t!("webapp.desktop_only"));
    }
    want(app);
    let st = store();
    st.outcome.set(None);
    st.signing.set(Some(app.id));
    loop {
        if let Some(outcome) = st.outcome.get_untracked() {
            st.signing.set(None);
            if outcome.is_ok() {
                reload(app);
            }
            return outcome;
        }
        timer(Duration::from_millis(250)).await;
    }
}

/// Signs out in `app`'s page.
pub fn sign_out(app: &App) {
    navigate(app, app.sign_out.to_owned());
    let home = app.home.to_owned();
    let id = app.id;
    crate::ui::root::spawn_task(async move {
        timer(Duration::from_secs(4)).await;
        if let Some(app) = apps().into_iter().find(|a| a.id == id) {
            navigate(app, home);
        }
    });
}

/// The hidden pages, and the sign-in window when one is open.
pub fn host() -> impl IntoElement {
    if !available() {
        return view().into_element();
    }
    let st = store();
    let pages = apps().into_iter().map(move |app| {
        let s = slot(app);
        when(move || s.wanted.get(), move || hidden_page(app, s)).into_element()
    });
    view()
        .absolute()
        .left(px(0.0))
        .bottom(px(0.0))
        .size(px(2.0))
        .opacity(0.01)
        .pointer_events(PointerEvents::None)
        .children(pages.collect::<Vec<_>>())
        .child(when(move || st.signing.get().is_some(), move || sign_in_window(st)))
        .into_element()
}

/// Keeps the user's keys from a hidden page. On macOS a press leaves the
/// keyboard focus where it is (NSH 0.7), so a page that once took it (a
/// `WKWebView` is a first responder like any view) would go on hearing
/// every key typed in the app: Space would play or pause Spotify's own
/// player behind Anyamp's. The page is never the user's to type in, so
/// its listeners never hear a real key (the app drives it by script, with
/// untrusted events, which still pass), and the player's keys (Space,
/// mod+←/→) go to the app's player, and Escape out of full screen
/// ([`crate::shell::escape_full_screen`]): their bindings, keys that edit
/// text, stay silent while a web view has the keyboard.
const KEY_GUARD: &str = r#"
if (!window.__anyampKeyGuard) {
  window.__anyampKeyGuard = true;
  for (const type of ['keydown', 'keypress', 'keyup']) {
    window.addEventListener(type, (e) => {
      if (!e.isTrusted) return;
      e.stopImmediatePropagation();
      const mod = /Mac/.test(navigator.platform) ? e.metaKey : e.ctrlKey;
      const plain = !e.metaKey && !e.ctrlKey && !e.altKey && !e.shiftKey;
      const modOnly = mod && !e.altKey && !e.shiftKey;
      // The player's keys are the app's: handed to it.
      let key = null;
      if (plain && e.key === ' ') key = 'space';
      else if (modOnly && e.key === 'ArrowRight') key = 'mod+right';
      else if (modOnly && e.key === 'ArrowLeft') key = 'mod+left';
      else if (plain && e.key === 'Escape') key = 'escape';
      // The app's other shortcuts (⌘Q, ⌘W, ...) go on to its menus: a key
      // the page prevents is one the web view keeps.
      if (mod && !key) return;
      e.preventDefault();
      if (key && type === 'keydown' && !e.repeat) {
        try { window.nsh && window.nsh.postMessage(JSON.stringify({ key })); } catch (_) {}
      }
    }, true);
  }
}
"#;

fn hidden_page(app: &'static App, s: Slot) -> impl IntoElement {
    let script = crate::blocker::page_script(&format!("{KEY_GUARD}\n{}", app.boot));
    crate::blocker::web_view(move || s.url.get())
        .element_ref(&s.el)
        .incognito(false)
        .user_agent(SAFARI.to_owned())
        .injected_java_script_before_content(script.clone())
        .injected_java_script(script)
        .absolute()
        .left(px(0.0))
        .top(px(0.0))
        .size(px(2.0))
        .on_load_start(move |n: &WebNavigation| log::debug!("{} loading {}", app.id, n.url))
        .on_load(move |n: &WebNavigation| {
            log::debug!("{} loaded {}", app.id, n.url);
            if !crate::blocker::is_placeholder(&n.url) {
                s.loaded.set(true);
            }
        })
        .on_message(|data: &str| on_answer(data))
        .on_error(move |e: &str| log::warn!("{}: {e}", app.id))
}

#[cfg(not(target_arch = "wasm32"))]
fn sign_in_window(st: Store) -> impl IntoElement {
    use nsh_core::{desktop::WindowPosition, element::desktop::window as os_window};
    let Some(app) = st.signing.get_untracked().and_then(|id| apps().into_iter().find(|a| a.id == id)) else {
        return view().into_element();
    };
    let finish = move |outcome: Result<(), String>| {
        if st.outcome.with_untracked(Option::is_none) {
            st.outcome.set(Some(outcome));
        }
    };
    let title = t!("webapp.sign_in_title", name = app.name);
    let adopting = stored(false);
    #[cfg(target_os = "macos")]
    let popups = stored(false);
    // Signed in: the session goes to the hidden pages.
    let adopt = move |title: String, storage: Option<(String, Value)>| {
        if adopting.replace(true) {
            return;
        }
        crate::ui::root::spawn_task(async move {
            #[cfg(target_os = "macos")]
            if !cookies::adopt(title).await {
                log::warn!("sign-in: could not copy the session");
            }
            #[cfg(not(target_os = "macos"))]
            let _ = title;
            if let Some((origin, storage)) = storage {
                carry(app, &origin, &storage).await;
            }
            finish(Ok(()));
        });
    };
    os_window()
        .id(format!("sign-in-{}", app.id))
        .title(title.clone())
        .default_size(size(px(480.0), px(720.0)))
        .default_position(WindowPosition::Center)
        .on_open_change(move |change| {
            if !change.open {
                finish(Err(t!("webapp.cancelled")));
            }
        })
        .content(move || {
            let on_nav = title.clone();
            let on_message = title.clone();
            // On macOS a clean slate each time (no account remembered from
            // a last try), whose cookies `cookies::adopt` then copies to the
            // hidden pages. Elsewhere nothing can copy them (WebView2 and
            // WebKitGTK keep an incognito view's cookies to itself), so the
            // window signs in within the hidden pages' own profile: the
            // session is theirs the moment the provider sets it.
            let page = web_view(app.sign_in.to_owned())
                .incognito(cfg!(target_os = "macos"))
                .user_agent(SAFARI.to_owned())
                .size_full()
                .on_navigation_state_change(move |nav: &WebNavigation| {
                    // Sign-ins with Google, Apple or Facebook open a window.
                    #[cfg(target_os = "macos")]
                    if !popups.replace(true) {
                        popups::allow(on_nav.clone());
                    }
                    let signing_page = nav.url.contains("login") || nav.url.contains("signin") || nav.url.contains("ServiceLogin");
                    if app.signed_in.is_none() && !nav.loading && nav.url.starts_with(app.done_prefix) && !signing_page {
                        adopt(on_nav.clone(), None);
                    }
                })
                .on_message(move |data: &str| {
                    let Ok(v) = serde_json::from_str::<Value>(data) else { return };
                    if let (Some(origin), Some(storage)) = (v.get("origin").and_then(Value::as_str), v.get("signedIn")) {
                        adopt(on_message.clone(), Some((origin.to_owned(), storage.clone())));
                    }
                });
            match app.signed_in {
                Some(check) => page.injected_java_script(watch(check)).into_element(),
                None => page.into_element(),
            }
        })
        .into_element()
}

/// Waits in the sign-in page for `check` to say the user is in, then sends
/// the page's storage.
#[cfg(not(target_arch = "wasm32"))]
fn watch(check: &str) -> String {
    format!(
        r#"(async () => {{
  if (window.top !== window || window.__anyampWatch) return;
  window.__anyampWatch = true;
  for (;;) {{
    let ok = false;
    try {{ ok = !!(await ({check})); }} catch (e) {{}}
    if (ok) break;
    await new Promise(r => setTimeout(r, 1000));
  }}
  // A moment for the page to finish writing its session.
  await new Promise(r => setTimeout(r, 1500));
  const storage = {{}};
  for (let i = 0; i < localStorage.length; i++) {{ const k = localStorage.key(i); storage[k] = localStorage.getItem(k); }}
  window.nsh.postMessage(JSON.stringify({{ origin: location.origin, signedIn: storage }}));
}})();"#
    )
}

/// Writes a sign-in page's `storage` into `app`'s hidden page (of the same
/// `origin`), before it loads again.
#[cfg(not(target_arch = "wasm32"))]
async fn carry(app: &App, origin: &str, storage: &Value) {
    if !app.home.starts_with(origin) || storage.as_object().is_none_or(|m| m.is_empty()) {
        return;
    }
    let script = format!(
        "(() => {{ if (location.origin !== {origin}) return false; const s = {storage}; for (const k in s) {{ try {{ localStorage.setItem(k, s[k]); }} catch (e) {{}} }} return true; }})()",
        origin = Value::from(origin),
    );
    match eval(app, &script).await {
        Ok(Value::Bool(true)) => {}
        other => log::warn!("sign-in: could not carry {}'s storage: {other:?}", app.id),
    }
}

#[cfg(target_arch = "wasm32")]
fn sign_in_window(_st: Store) -> impl IntoElement {
    view()
}

/// Copying a sign-in's cookies (macOS): the sign-in window starts with no
/// website data of its own, every time; once the user is in, its cookies
/// go to the data the hidden pages share.
#[cfg(target_os = "macos")]
pub(crate) mod cookies {
    use std::{
        ptr::NonNull,
        sync::{Arc, Mutex},
        time::Duration,
    };

    use block2::RcBlock;
    use nsh_core::prelude::*;
    use objc2::{
        msg_send,
        rc::Retained,
        runtime::{AnyClass, AnyObject},
    };
    use objc2_foundation::{NSArray, NSString};

    /// The web view inside `view`.
    unsafe fn find_web(view: &AnyObject, class: &AnyClass) -> Option<Retained<AnyObject>> {
        let is: bool = unsafe { msg_send![view, isKindOfClass: class] };
        if is {
            return unsafe { Retained::retain(view as *const AnyObject as *mut AnyObject) };
        }
        let subviews: Option<Retained<NSArray<AnyObject>>> = unsafe { msg_send![view, subviews] };
        for sub in subviews?.iter() {
            if let Some(web) = unsafe { find_web(&sub, class) } {
                return Some(web);
            }
        }
        None
    }

    /// The web view in the window titled `title`.
    pub(super) unsafe fn web_in(title: &str) -> Option<Retained<AnyObject>> {
        let app_class = AnyClass::get(c"NSApplication")?;
        let web_class = AnyClass::get(c"WKWebView")?;
        let app: Option<Retained<AnyObject>> = unsafe { msg_send![app_class, sharedApplication] };
        let windows: Option<Retained<NSArray<AnyObject>>> = unsafe { msg_send![&app?, windows] };
        for window in windows.into_iter().flat_map(|w| w.to_vec()) {
            let name: Option<Retained<NSString>> = unsafe { msg_send![&window, title] };
            if name.is_some_and(|n| n.to_string() == title) {
                let content: Option<Retained<AnyObject>> = unsafe { msg_send![&window, contentView] };
                return content.and_then(|c| unsafe { find_web(&c, web_class) });
            }
        }
        None
    }

    unsafe fn start(title: &str, done: Arc<Mutex<Option<bool>>>) {
        let fail = |done: &Arc<Mutex<Option<bool>>>| {
            if let Ok(mut d) = done.lock() {
                *d = Some(false);
            }
        };
        let Some(store_class) = AnyClass::get(c"WKWebsiteDataStore") else { return fail(&done) };
        let Some(web) = (unsafe { web_in(title) }) else { return fail(&done) };
        let config: Option<Retained<AnyObject>> = unsafe { msg_send![&web, configuration] };
        let Some(config) = config else { return fail(&done) };
        let source: Option<Retained<AnyObject>> = unsafe { msg_send![&config, websiteDataStore] };
        let source: Option<Retained<AnyObject>> = source.and_then(|s| unsafe { msg_send![&s, httpCookieStore] });
        let shared: Option<Retained<AnyObject>> = unsafe { msg_send![store_class, defaultDataStore] };
        let target: Option<Retained<AnyObject>> = shared.and_then(|s| unsafe { msg_send![&s, httpCookieStore] });
        let (Some(source), Some(target)) = (source, target) else { return fail(&done) };
        let block = RcBlock::new(move |cookies: NonNull<NSArray<AnyObject>>| {
            let cookies = unsafe { cookies.as_ref() };
            for cookie in cookies.iter() {
                let _: () = unsafe { msg_send![&target, setCookie: &*cookie, completionHandler: std::ptr::null::<AnyObject>()] };
            }
            if let Ok(mut d) = done.lock() {
                *d = Some(true);
            }
        });
        let _: () = unsafe { msg_send![&source, getAllCookies: &*block] };
    }

    /// Copies the cookies of the web view in the window titled `title`.
    pub async fn adopt(title: String) -> bool {
        let done = Arc::new(Mutex::new(None));
        let watch = done.clone();
        let _ = run_on_main_thread(move || unsafe { start(&title, done) });
        for _ in 0..100 {
            if let Some(ok) = watch.lock().ok().and_then(|d| *d) {
                // The store sets them a moment later.
                timer(Duration::from_millis(600)).await;
                return ok;
            }
            timer(Duration::from_millis(100)).await;
        }
        false
    }
}

/// Windows a sign-in page opens (macOS): signing in with Google, Apple or
/// Facebook happens in a window the page opens and talks to. The sign-in
/// page's web view gets a delegate that shows each over the page, sharing
/// its session, until it closes itself.
#[cfg(target_os = "macos")]
mod popups {
    use std::cell::RefCell;

    use nsh_core::prelude::*;
    use objc2::{
        AnyThread, define_class, msg_send,
        rc::Retained,
        runtime::{AnyClass, AnyObject, NSObject},
    };
    use objc2_foundation::{NSRect, NSString};

    define_class!(
        // SAFETY: NSObject has no subclassing requirements; no `Drop`.
        #[unsafe(super(NSObject))]
        #[name = "AnyampSignInPopups"]
        struct Popups;

        impl Popups {
            /// `window.open`: a web view over the one opening it.
            #[unsafe(method_id(webView:createWebViewWithConfiguration:forNavigationAction:windowFeatures:))]
            fn create(
                &self,
                opener: &AnyObject,
                config: &AnyObject,
                _action: &AnyObject,
                _features: &AnyObject,
            ) -> Option<Retained<AnyObject>> {
                unsafe { open(self, opener, config) }
            }

            /// `window.close` in the window.
            #[unsafe(method(webViewDidClose:))]
            fn did_close(&self, web: &AnyObject) {
                let _: () = unsafe { msg_send![web, removeFromSuperview] };
            }
        }
    );

    thread_local! {
        /// Web views hold their delegate weakly.
        static DELEGATE: RefCell<Option<Retained<Popups>>> = const { RefCell::new(None) };
    }

    unsafe fn open(delegate: &Popups, opener: &AnyObject, config: &AnyObject) -> Option<Retained<AnyObject>> {
        let class = AnyClass::get(c"WKWebView")?;
        let frame: NSRect = unsafe { msg_send![opener, bounds] };
        let web: Option<Retained<AnyObject>> =
            unsafe { msg_send![msg_send![class, alloc], initWithFrame: frame, configuration: config] };
        let web = web?;
        // Width and height follow the opener's.
        let _: () = unsafe { msg_send![&web, setAutoresizingMask: 18usize] };
        let _: () = unsafe { msg_send![&web, setUIDelegate: delegate] };
        let agent = NSString::from_str(super::SAFARI);
        let _: () = unsafe { msg_send![&web, setCustomUserAgent: &*agent] };
        let _: () = unsafe { msg_send![opener, addSubview: &*web] };
        log::debug!("sign-in: opened a window");
        Some(web)
    }

    unsafe fn install(title: &str) {
        let Some(web) = (unsafe { super::cookies::web_in(title) }) else {
            log::warn!("sign-in: no web view for popups");
            return;
        };
        let delegate = DELEGATE.with(|d| {
            d.borrow_mut()
                .get_or_insert_with(|| {
                    let this = Popups::alloc().set_ivars(());
                    unsafe { msg_send![super(this), init] }
                })
                .clone()
        });
        let _: () = unsafe { msg_send![&web, setUIDelegate: &*delegate] };
        // Also windows opened once a page's request is back.
        let config: Option<Retained<AnyObject>> = unsafe { msg_send![&web, configuration] };
        let prefs: Option<Retained<AnyObject>> = config.and_then(|c| unsafe { msg_send![&c, preferences] });
        if let Some(prefs) = prefs {
            let _: () = unsafe { msg_send![&prefs, setJavaScriptCanOpenWindowsAutomatically: true] };
        }
    }

    /// Lets the sign-in page in the window titled `title` open windows.
    pub fn allow(title: String) {
        let _ = run_on_main_thread(move || unsafe { install(&title) });
    }
}

/// Polls `check` in `app`'s page until it says yes, for up to `seconds`.
pub async fn wait_for(app: &App, check: &str, seconds: u64) -> bool {
    for _ in 0..seconds {
        if eval(app, check).await.ok().and_then(|v| v.as_bool()) == Some(true) {
            return true;
        }
        timer(Duration::from_secs(1)).await;
    }
    false
}

/// Whether `app`'s page holds a signed-in session, polled for up to
/// `seconds` (its page may still be drawing the account). `None` when the
/// page never answered (offline, not loaded), so a remembered sign-in is
/// only dropped on the page's own word.
pub async fn session(app: &App, seconds: u64) -> Option<bool> {
    let mut answered = false;
    for _ in 0..seconds {
        match eval(app, "window.__anyamp.signedIn()").await.ok().and_then(|v| v.as_bool()) {
            Some(true) => return Some(true),
            Some(false) => answered = true,
            None => {}
        }
        timer(Duration::from_secs(1)).await;
    }
    answered.then_some(false)
}
