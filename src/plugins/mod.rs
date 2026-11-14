//! Music sources as plugins. A plugin finds tracks (search, the user's own
//! library) and says how they play:
//!
//! - [`Engine::Audio`]: a URL or file the app's audio player streams (local
//!   files, any provider that hands out audio URLs);
//! - [`Engine::Embed`]: the provider's own web player, embedded (YouTube);
//! - [`Engine::Remote`]: the provider plays on one of the user's devices and
//!   the app drives it (Spotify Connect).
//!
//! A plugin declares what it needs from the user ([`ConfigField`]s: an API
//! key, a client id) and whether it signs in ([`AuthKind::OAuth`]). Values
//! marked secret, and every token, live in [`crate::secrets`]; the rest in
//! storage. To add a provider, implement [`Plugin`] and list it in [`all`].

mod http;
mod local;
mod oauth;
mod spotify;
pub mod webapp;
mod youtube;

use std::{cell::Cell, collections::HashMap, future::Future, pin::Pin};

use nsh_core::prelude::*;


use crate::{model::Track, persist, secrets, ui::icons::Icon};

/// A future of the engine thread (plugins call `fetch`, which is not `Send`).
pub type LocalFuture<T> = Pin<Box<dyn Future<Output = T>>>;

/// How a plugin gets its credentials.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthKind {
    /// Nothing to sign in to.
    None,
    /// An API key the user pastes ([`ConfigField`]).
    ApiKey,
    /// The provider's sign-in page (OAuth 2 with PKCE).
    OAuth,
    /// The provider's own web app, signed in on its own page
    /// ([`webapp`]); no key or developer app.
    WebLogin,
}

/// How a plugin's tracks play.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Engine {
    Audio,
    Embed,
    Remote,
}

/// A value the user gives a plugin.
#[derive(Clone, Copy, Debug)]
pub struct ConfigField {
    pub key: &'static str,
    /// Translation keys.
    pub label: &'static str,
    pub help: &'static str,
    pub placeholder: &'static str,
    /// Kept in the platform's secure store, shown masked.
    pub secret: bool,
}

/// What the app asks of a remote player.
#[derive(Clone, Debug, PartialEq)]
pub enum RemoteCommand {
    Play(Track),
    Pause,
    Resume,
    Seek(u64),
    Volume(f32),
    /// Asks where it is.
    Poll,
}

/// Where a remote player is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RemoteState {
    pub playing: bool,
    pub position_ms: u64,
    pub duration_ms: Option<u64>,
    /// The device finished the track (it plays something else, or stopped
    /// at the end).
    pub ended: bool,
}

/// A source of music.
pub trait Plugin: Sync {
    /// A stable id, the prefix of its tracks' ids.
    fn id(&self) -> &'static str;
    /// Its brand name (not translated).
    fn name(&self) -> &'static str;
    /// A translation key: one line on what it does.
    fn tagline(&self) -> &'static str;
    fn icon(&self) -> Icon;
    /// A theme token naming its brand color (`spotify`, `youtube`, `local`).
    fn color_token(&self) -> &'static str;
    fn auth(&self) -> AuthKind;
    fn fields(&self) -> Vec<ConfigField> {
        Vec::new()
    }
    fn engine(&self) -> Engine;
    /// A translation key: what the user should know about playback.
    fn playback_note(&self) -> Option<&'static str> {
        None
    }
    /// Whether it has what it needs to search and play.
    fn ready(&self) -> bool {
        match self.auth() {
            AuthKind::None => true,
            AuthKind::ApiKey => self.fields().iter().all(|f| !value(self.id(), f.key).is_empty()),
            AuthKind::OAuth | AuthKind::WebLogin => status(self.id()).signed_in,
        }
    }
    fn search(&self, query: String) -> LocalFuture<Result<Vec<Track>, String>>;
    /// The user's own tracks at the provider (liked songs), if it has any.
    fn library(&self) -> Option<LocalFuture<Result<Vec<Track>, String>>> {
        None
    }
    fn sign_in(&self) -> LocalFuture<Result<(), String>> {
        Box::pin(async { Err("not supported".to_owned()) })
    }
    fn sign_out(&self) -> LocalFuture<()> {
        let id = self.id();
        Box::pin(async move { oauth::forget(id).await })
    }
    /// [`Engine::Audio`]: the URL or path the audio player streams.
    fn stream(&self, _track: &Track) -> LocalFuture<Result<String, String>> {
        Box::pin(async { Err("not supported".to_owned()) })
    }
    /// [`Engine::Embed`]: the page that plays the track.
    fn embed_url(&self, _track: &Track) -> Option<String> {
        None
    }
    /// [`Engine::Embed`]: a script run in that page after it loads.
    fn embed_script(&self) -> Option<&'static str> {
        None
    }
    /// Opens what it needs early (a web app's hidden page).
    fn warm_up(&self) {}
    /// [`Engine::Remote`]: carries out `command`, answering with where the
    /// remote player is when it knows.
    fn remote(&self, _command: RemoteCommand) -> LocalFuture<Result<Option<RemoteState>, String>> {
        Box::pin(async { Err("not supported".to_owned()) })
    }
}

static LOCAL: local::Local = local::Local;
static SPOTIFY: spotify::Spotify = spotify::Spotify;
static YOUTUBE: youtube::YouTube = youtube::YouTube;

/// Every plugin, in the order the app shows them.
pub fn all() -> [&'static dyn Plugin; 3] {
    [&LOCAL, &SPOTIFY, &YOUTUBE]
}

/// The plugin `id`.
pub fn by_id(id: &str) -> Option<&'static dyn Plugin> {
    all().into_iter().find(|p| p.id() == id)
}

/// What the app knows of a plugin's credentials.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    /// Its config values, secret or not (in memory only).
    pub values: HashMap<String, String>,
    pub signed_in: bool,
    /// Who is signed in, when the provider says.
    pub account: Option<String>,
    /// Loading its secrets.
    pub loading: bool,
}

thread_local! {
    static STORE: Cell<Option<Signal<HashMap<String, Status>>>> = const { Cell::new(None) };
}

fn store() -> Signal<HashMap<String, Status>> {
    STORE.with(|s| s.get()).expect("plugins::init runs in the root")
}

/// A plugin's status (tracked where it is read).
pub fn status(id: &str) -> Status {
    store().with(|all| all.get(id).cloned().unwrap_or_default())
}

/// A config value, untracked ("" when unset).
pub fn value(id: &str, key: &str) -> String {
    store().with_untracked(|all| {
        all.get(id).and_then(|s| s.values.get(key).cloned()).unwrap_or_default()
    })
}

fn storage_key(id: &str, key: &str) -> String {
    format!("anyamp.plugin.{id}.{key}")
}

/// The name of a secret of plugin `id`.
pub fn secret_name(id: &str, key: &str) -> String {
    format!("{id}.{key}")
}

/// Keeps a config value: a secret one in the secure store.
pub async fn set_value(id: &'static str, field: ConfigField, value: String) -> Result<(), String> {
    let value = value.trim().to_owned();
    if field.secret {
        if value.is_empty() {
            secrets::delete(&secret_name(id, field.key)).await?;
        } else {
            secrets::set(&secret_name(id, field.key), &value).await?;
        }
    } else if value.is_empty() {
        persist::remove(&storage_key(id, field.key));
    } else {
        persist::save(&storage_key(id, field.key), &value);
    }
    store().update(|all| {
        all.entry(id.to_owned()).or_default().values.insert(field.key.to_owned(), value);
    });
    Ok(())
}

/// Marks plugin `id` signed in or out (remembered for web sign-ins, whose
/// session lives in the web app's cookies).
pub fn set_signed_in(id: &str, signed_in: bool, account: Option<String>) {
    if by_id(id).is_some_and(|p| p.auth() == AuthKind::WebLogin) {
        if signed_in {
            persist::save(&storage_key(id, "web_account"), &account.clone().unwrap_or_default());
        } else {
            persist::remove(&storage_key(id, "web_account"));
        }
    }
    store().update(|all| {
        let status = all.entry(id.to_owned()).or_default();
        status.signed_in = signed_in;
        status.account = account;
    });
}

/// Makes the store and loads every plugin's values (secrets asynchronously).
pub fn init() {
    webapp::init();
    let mut initial = HashMap::new();
    for plugin in all() {
        let mut status = Status { loading: true, ..Status::default() };
        for field in plugin.fields().iter().filter(|f| !f.secret) {
            if let Some(v) = persist::load::<String>(&storage_key(plugin.id(), field.key)) {
                status.values.insert(field.key.to_owned(), v);
            }
        }
        initial.insert(plugin.id().to_owned(), status);
    }
    let store = signal(initial);
    STORE.with(|s| s.set(Some(store)));
    spawn(async move {
        for plugin in all() {
            let id = plugin.id();
            let mut values = HashMap::new();
            for field in plugin.fields().iter().filter(|f| f.secret) {
                if let Some(v) = secrets::get(&secret_name(id, field.key)).await {
                    values.insert(field.key.to_owned(), v);
                }
            }
            let web = (plugin.auth() == AuthKind::WebLogin)
                .then(|| persist::load::<String>(&storage_key(id, "web_account")))
                .flatten();
            let signed_in = match plugin.auth() {
                AuthKind::OAuth => oauth::has_token(id).await,
                AuthKind::WebLogin => web.is_some(),
                _ => false,
            };
            if signed_in && plugin.auth() == AuthKind::WebLogin {
                // Its page opens, so it is ready to search and play.
                plugin.warm_up();
                // The remembered sign-in is the app's; the session is the web
                // data's, which another build of the app (or the provider
                // ending it) may not share. The page has the last word.
                if let Some(app) = webapp::apps().into_iter().find(|a| a.id == id) {
                    spawn(async move {
                        if webapp::session(app, 30).await == Some(false) && untracked(|| status(id).signed_in) {
                            set_signed_in(id, false, None);
                        }
                    });
                }
            }
            store.update(|all| {
                let status = all.entry(id.to_owned()).or_default();
                status.values.extend(values);
                status.signed_in = signed_in;
                if let Some(account) = web.filter(|a| !a.is_empty()) {
                    status.account = Some(account);
                }
                status.loading = false;
            });
        }
        // Coming back from a provider's sign-in page (the web).
        oauth::finish_redirect().await;
    });
    #[cfg(all(debug_assertions, not(target_arch = "wasm32")))]
    probe();
}

/// Debug builds: `ANYAMP_PROBE="spotify:query,youtube:query"` searches each
/// at startup and logs what comes back (checks the hidden web apps).
#[cfg(all(debug_assertions, not(target_arch = "wasm32")))]
fn probe() {
    let Ok(spec) = std::env::var("ANYAMP_PROBE") else { return };
    for item in spec.split(',') {
        let Some((id, query)) = item.split_once(':') else { continue };
        if id == "route" {
            // `route:skins` (or sources, queue, library, search): opens that page.
            let page = query.to_owned();
            crate::ui::root::spawn_task(async move {
                timer(std::time::Duration::from_secs(2)).await;
                use crate::shell::{Route, go};
                go(match page.as_str() {
                    "skins" => Route::Skins,
                    "sources" => Route::Sources,
                    "queue" => Route::Queue,
                    "library" => Route::Library,
                    "search" => Route::Search,
                    _ => Route::Home,
                });
            });
            continue;
        }
        if id == "nowplaying" {
            // `nowplaying:<seconds>`: opens Now Playing, closes it after that long.
            let secs: u64 = query.parse().unwrap_or(3);
            crate::ui::root::spawn_task(async move {
                timer(std::time::Duration::from_secs(6)).await;
                log::info!("probe nowplaying: open");
                crate::shell::set_now_playing(true);
                timer(std::time::Duration::from_secs(secs)).await;
                log::info!("probe nowplaying: close");
                crate::shell::set_now_playing(false);
            });
            continue;
        }
        #[cfg(target_os = "macos")]
        if id == "cookies" {
            // `cookies:<window title>`: copies that window's web view's cookies.
            let title = query.to_owned();
            crate::ui::root::spawn_task(async move {
                timer(std::time::Duration::from_secs(8)).await;
                log::info!("probe cookies: {}", webapp::cookies::adopt(title).await);
            });
            continue;
        }
        if let Some(id) = id.strip_suffix("-play") {
            // `youtube-play:<video id>`: plays it and logs where it is.
            let Some(plugin) = by_id(id) else { continue };
            let locator = query.to_owned();
            crate::ui::root::spawn_task(async move {
                timer(std::time::Duration::from_secs(3)).await;
                let track = Track { id: format!("{}:{locator}", plugin.id()), source: plugin.id().into(), title: "probe".into(), locator, ..Track::default() };
                log::info!("probe play: {:?}", plugin.remote(RemoteCommand::Play(track)).await);
                let app = webapp::apps().into_iter().find(|a| a.id == plugin.id());
                for _ in 0..20 {
                    timer(std::time::Duration::from_secs(2)).await;
                    if let Some(app) = app {
                        log::info!("probe raw: {:?}", webapp::eval(app, "(() => { const s = window.__anyamp.state(); const v = document.querySelector('video'); return Object.assign(s, { href: location.pathname + location.search, vt: v ? v.currentTime : -1, vp: v ? v.paused : null, muted: v ? v.muted : null, rs: v ? v.readyState : -1 }); })()").await);
                    }
                }
                log::info!("probe pause: {:?}", plugin.remote(RemoteCommand::Pause).await);
            });
            continue;
        }
        let Some(plugin) = by_id(id) else { continue };
        let query = query.to_owned();
        crate::ui::root::spawn_task(async move {
            timer(std::time::Duration::from_secs(3)).await;
            if let Some(app) = webapp::apps().into_iter().find(|a| a.id == plugin.id()) {
                let diag = webapp::eval(app, "({ href: location.href, ready: document.readyState, boot: typeof window.__anyamp, ua: navigator.userAgent.slice(0, 60) })").await;
                log::info!("probe {} page: {diag:?}", plugin.id());
            }
            match plugin.search(query.clone()).await {
                Ok(tracks) => log::info!(
                    "probe {}: {} results for {query:?}: {:?}",
                    plugin.id(),
                    tracks.len(),
                    tracks.iter().take(3).map(|t| t.display()).collect::<Vec<_>>()
                ),
                Err(e) => log::warn!("probe {}: {e}", plugin.id()),
            }
        });
    }
}

/// Where OAuth providers send the user back (shown in setup help).
pub fn oauth_redirect() -> String {
    oauth::redirect_uri()
}
