//! Spotify. On the desktops the user signs in on Spotify's own page and
//! Spotify's web player runs hidden in the app ([`super::webapp`]): it
//! plays the music, and searching and the liked songs go through the Web
//! API with the web player's own session, so there is no developer app or
//! key to set up. On the web (where a page cannot host another site's), it
//! signs in with OAuth (the user's own app's client id) and drives
//! Spotify Connect on one of the user's devices. Playback needs Premium.

use nsh_core::prelude::*;
use serde_json::Value;

use super::{
    AuthKind, ConfigField, Engine, LocalFuture, Plugin, RemoteCommand, RemoteState, http, oauth,
};
use crate::{model::Track, ui::icons::Icon};

pub struct Spotify;

/// Spotify's web player, hosted hidden.
pub static WEB: super::webapp::App = super::webapp::App {
    id: "spotify",
    name: "Spotify",
    home: "https://open.spotify.com/",
    sign_in: "https://accounts.spotify.com/login?continue=https%3A%2F%2Fopen.spotify.com%2F",
    done_prefix: "https://open.spotify.com",
    boot: BOOT,
    sign_out: "https://www.spotify.com/logout/",
};

/// In the web player's page: keeps the session's access token (from the
/// player's own requests) and its device id (from its registration), and
/// calls the Web API with them.
const BOOT: &str = r#"
(function () {
  if (window.__anyamp) return;
  const st = { token: null, device: null };
  const grab = (url, headers, body) => {
    try {
      url = String(url || '');
      let auth = null;
      if (headers) {
        if (typeof Headers !== 'undefined' && headers instanceof Headers) auth = headers.get('authorization');
        else if (Array.isArray(headers)) { for (const [k, v] of headers) if (String(k).toLowerCase() === 'authorization') auth = v; }
        else for (const k in headers) if (k.toLowerCase() === 'authorization') auth = headers[k];
      }
      if (auth && /^Bearer /i.test(auth) && /spotify\.com/.test(url) && !st.mine) st.token = auth.slice(7);
      if (/track-playback\/v1\/devices/.test(url) && body) {
        const b = JSON.parse(body);
        if (b && b.device && b.device.device_id) st.device = b.device.device_id;
      }
    } catch (e) {}
  };
  const f = window.fetch;
  st.responses = [];
  window.fetch = function (input, init) {
    let url = '';
    try {
      url = String(typeof input === 'string' ? input : (input && input.url) || '');
      const h = (init && init.headers) || (input && input.headers);
      grab(url, h, init && typeof init.body === 'string' ? init.body : null);
    } catch (e) {}
    const p = f.apply(this, arguments);
    // The web player's own queries (search, the library): their tracks.
    if (/pathfinder/.test(url)) {
      p.then(r => r.clone().json()).then(j => {
        const tracks = collect(j);
        if (tracks.length) { st.responses.push({ at: Date.now(), tracks }); if (st.responses.length > 20) st.responses.shift(); }
      }).catch(() => {});
    }
    return p;
  };
  const collect = (root) => {
    const out = [], seen = new Set();
    const walk = (o, depth) => {
      if (!o || typeof o !== 'object' || depth > 40) return;
      if (o.__typename === 'Track' && typeof o.uri === 'string' && o.name && !seen.has(o.uri)) {
        seen.add(o.uri);
        const artists = ((o.artists || {}).items || []).map(a => a && a.profile && a.profile.name).filter(Boolean).join(', ');
        const album = o.albumOfTrack || {};
        const sources = ((album.coverArt || {}).sources || []).slice().sort((a, b) => (a.width || 0) - (b.width || 0));
        const cover = (sources.find(x => (x.width || 0) >= 200) || sources[sources.length - 1] || {}).url || null;
        const ms = (o.duration && o.duration.totalMilliseconds) || (o.trackDuration && o.trackDuration.totalMilliseconds) || null;
        out.push({ uri: o.uri, id: o.uri.split(':').pop(), name: o.name, artists, album: album.name || '', cover, ms });
      }
      for (const k in o) walk(o[k], depth + 1);
    };
    walk(root, 0);
    return out;
  };
  const go = (path) => {
    if (location.pathname !== path) {
      history.pushState({}, '', path);
      window.dispatchEvent(new PopStateEvent('popstate', { state: {} }));
    }
  };
  const fromPage = async (path) => {
    const since = Date.now();
    go(path);
    const hit = await until(() => st.responses.filter(r => r.at >= since).pop(), 15000);
    // More pages may follow: a moment for them.
    await sleep(600);
    const all = st.responses.filter(r => r.at >= since).flatMap(r => r.tracks);
    const seen = new Set();
    return hit ? all.filter(t => !seen.has(t.uri) && seen.add(t.uri)) : [];
  };
  const btn = (id) => document.querySelector('[data-testid="' + id + '"]');
  const label = (e) => (e && (e.getAttribute('aria-label') || '')) || '';
  const isPause = (s) => /pause|pausar|pausa/i.test(s);
  const clock = (s) => { const p = String(s || '').trim().split(':').map(x => parseInt(x, 10)); if (!p.length || p.some(isNaN)) return null; return p.reduce((a, x) => a * 60 + x, 0) * 1000; };
  const nowPlaying = () => { const a = document.querySelector('[data-testid="now-playing-widget"] a[href*="/track/"], [data-testid="context-item-link"][href*="/track/"]'); return a ? a.getAttribute('href').split('/track/').pop().split('?')[0] : null; };
  const setRange = (input, value) => {
    if (!input) return false;
    const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
    setter.call(input, String(value));
    input.dispatchEvent(new Event('input', { bubbles: true }));
    input.dispatchEvent(new Event('change', { bubbles: true }));
    return true;
  };
  const open = XMLHttpRequest.prototype.open, setHeader = XMLHttpRequest.prototype.setRequestHeader;
  XMLHttpRequest.prototype.open = function (m, u) { this.__u = u; return open.apply(this, arguments); };
  XMLHttpRequest.prototype.setRequestHeader = function (k, v) {
    if (String(k).toLowerCase() === 'authorization') grab(this.__u, { authorization: v });
    return setHeader.apply(this, arguments);
  };
  const sleep = (ms) => new Promise(r => setTimeout(r, ms));
  const until = async (f, ms) => { const end = Date.now() + ms; while (Date.now() < end) { const v = f(); if (v) return v; await sleep(250); } return null; };
  window.__anyamp = {
    st,
    async api(method, path, body) {
      const token = await until(() => st.token, 20000);
      if (!token) return { status: 401, body: null };
      st.mine = true;
      let r;
      try {
        r = await f.call(window, 'https://api.spotify.com/v1' + path, {
          method,
          headers: { Authorization: 'Bearer ' + token, 'Content-Type': 'application/json' },
          body: body == null ? undefined : JSON.stringify(body),
        });
      } finally { st.mine = false; }
      let json = null;
      try { json = await r.json(); } catch (e) {}
      if (r.status === 401) st.token = null;
      return { status: r.status, body: json };
    },
    async device() {
      if (st.device) return st.device;
      const found = await until(() => st.device, 8000);
      if (found) return found;
      const r = await this.api('GET', '/me/player/devices');
      const list = (r.body && r.body.devices) || [];
      const d = list.find(d => /web player/i.test(d.name || ''));
      return d ? d.id : null;
    },
    search(q) { return fromPage('/search/' + encodeURIComponent(q) + '/tracks'); },
    liked() { return fromPage('/collection/tracks'); },
    async play(id) {
      st.expect = id;
      go('/track/' + id);
      const since = Date.now();
      const b = await until(() => document.querySelector('[data-testid="action-bar-row"] [data-testid="play-button"]') && location.pathname === '/track/' + id ? document.querySelector('[data-testid="action-bar-row"] [data-testid="play-button"]') : null, 15000);
      if (!b) return false;
      await sleep(400);
      if (!isPause(label(b))) b.click();
      return Date.now() - since;
    },
    toggle(want) { const b = btn('control-button-playpause'); if (!b) return false; if (isPause(label(b)) !== want) b.click(); return true; },
    seek(ms) { const bar = btn('playback-progressbar'); const input = bar && bar.querySelector('input[type="range"]'); if (!input) return false; return setRange(input, ms); },
    volume(x) { const bar = btn('volume-bar'); const input = bar && bar.querySelector('input[type="range"]'); if (!input) return false; const max = parseFloat(input.max || '1'); return setRange(input, x * max); },
    state() {
      const b = btn('control-button-playpause');
      const playing = !!b && isPause(label(b));
      const current = nowPlaying();
      const moved = !!(st.expect && current && current !== st.expect);
      if (moved && playing) b.click();
      return { ready: !!b, playing: playing && !moved, pos: clock((btn('playback-position') || {}).textContent) || 0, dur: clock((btn('playback-duration') || {}).textContent), ended: moved };
    },
    account() { const a = btn('user-widget-link'); return label(a) || null; },
    signedIn() { return !document.querySelector('[data-testid="login-button"]') && !!document.querySelector('[data-testid="user-widget-link"], [data-testid="user-widget-avatar"], button[data-testid="user-widget-link"]'); },
  };
})();
"#;

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
const API: &str = "https://api.spotify.com/v1";
const SCOPES: &str = "user-read-private user-library-read user-read-playback-state \
    user-modify-playback-state user-read-currently-playing playlist-read-private";

fn config() -> oauth::Config {
    oauth::Config {
        plugin: "spotify".into(),
        authorize_url: "https://accounts.spotify.com/authorize".into(),
        token_url: "https://accounts.spotify.com/api/token".into(),
        client_id: super::value("spotify", "client_id"),
        scopes: SCOPES.into(),
    }
}

/// A Web API call through the web player's session (the desktops).
#[cfg(not(target_arch = "wasm32"))]
async fn request(method: &str, path: &str, body: Option<Value>) -> Result<Value, String> {
    // The web player's own device, for the player calls.
    let path = if path.starts_with("/me/player") && method != "GET" {
        let device = super::webapp::eval(&WEB, "window.__anyamp.device()").await?;
        match device.as_str() {
            Some(d) => format!("{path}{}device_id={d}", if path.contains('?') { '&' } else { '?' }),
            None => return Err(t!("spotify.no_web_player")),
        }
    } else {
        path.to_owned()
    };
    let script = format!(
        "window.__anyamp.api({}, {}, {})",
        serde_json::to_string(method).unwrap_or_default(),
        serde_json::to_string(&path).unwrap_or_default(),
        body.map(|b| b.to_string()).unwrap_or_else(|| "null".into())
    );
    let answer = super::webapp::eval(&WEB, &script).await?;
    let status = answer.get("status").and_then(Value::as_u64).unwrap_or(0);
    let json = answer.get("body").cloned().unwrap_or(Value::Null);
    match status {
        200..=299 => Ok(json),
        401 => Err(t!("plugins.not_signed_in")),
        403 if method != "GET" => Err(t!("spotify.premium")),
        404 if method != "GET" => Err(t!("spotify.no_web_player")),
        _ => Err(json
            .pointer("/error/message")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .unwrap_or_else(|| format!("Spotify ({status})"))),
    }
}

/// A Web API call with the OAuth token (the web).
#[cfg(target_arch = "wasm32")]
async fn request(method: &str, path: &str, body: Option<Value>) -> Result<Value, String> {
    let token = oauth::access_token(&config()).await?;
    let url = if path.starts_with("http") { path.to_owned() } else { format!("{API}{path}") };
    let mut request = HttpRequest::new(method, url).header("Authorization", format!("Bearer {token}"));
    if let Some(body) = body {
        request = request.header("Content-Type", "application/json").body(body.to_string());
    } else if method != "GET" {
        request = request.header("Content-Length", "0");
    }
    http::json(request).await.map_err(|e| match e.status {
        404 if e.message.contains("device") || e.message.contains("NO_ACTIVE_DEVICE") => {
            t!("spotify.no_device")
        }
        403 if method != "GET" => t!("spotify.premium"),
        401 => t!("plugins.not_signed_in"),
        _ => e.to_string(),
    })
}

fn track_of(item: &Value) -> Option<Track> {
    let uri = item.get("uri")?.as_str()?.to_owned();
    let id = item.get("id")?.as_str()?.to_owned();
    let artists = item
        .get("artists")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|x| x.get("name")?.as_str()).collect::<Vec<_>>().join(", "))
        .unwrap_or_default();
    // The smallest cover above 200 px reads well in rows and the bar.
    let artwork = item
        .pointer("/album/images")
        .and_then(Value::as_array)
        .and_then(|images| {
            images
                .iter()
                .rev()
                .find(|i| i.get("width").and_then(Value::as_u64).unwrap_or(0) >= 200)
                .or_else(|| images.first())
        })
        .and_then(|i| i.get("url")?.as_str())
        .map(str::to_owned);
    Some(Track {
        id: format!("spotify:{id}"),
        source: "spotify".into(),
        title: http::str_at(item, "/name"),
        artist: artists,
        album: http::str_at(item, "/album/name"),
        duration_ms: item.get("duration_ms").and_then(Value::as_u64),
        artwork,
        locator: uri,
        added_ms: nsh_core::time::unix_ms() as u64,
    })
}

/// Tracks the web player's own queries returned.
fn page_tracks(value: &Value) -> Vec<Track> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| {
            let uri = v.get("uri")?.as_str()?.to_owned();
            let id = v.get("id")?.as_str()?.to_owned();
            Some(Track {
                id: format!("spotify:{id}"),
                source: "spotify".into(),
                title: http::str_at(v, "/name"),
                artist: http::str_at(v, "/artists"),
                album: http::str_at(v, "/album"),
                duration_ms: v.get("ms").and_then(Value::as_u64),
                artwork: v.get("cover").and_then(Value::as_str).map(str::to_owned),
                locator: uri,
                added_ms: nsh_core::time::unix_ms() as u64,
            })
        })
        .collect()
}

/// Drives the hidden web player's own controls.
async fn web_remote(command: RemoteCommand) -> Result<Option<RemoteState>, String> {
    use super::webapp::eval;
    let script = match command {
        RemoteCommand::Play(track) => {
            let id = track.locator.rsplit(':').next().unwrap_or_default().to_owned();
            let started = eval(&WEB, &format!("window.__anyamp.play({})", serde_json::to_string(&id).unwrap_or_default())).await?;
            if started == Value::Bool(false) {
                return Err(t!("spotify.no_web_player"));
            }
            return Ok(None);
        }
        RemoteCommand::Pause => "window.__anyamp.toggle(false)".to_owned(),
        RemoteCommand::Resume => "window.__anyamp.toggle(true)".to_owned(),
        RemoteCommand::Seek(ms) => format!("window.__anyamp.seek({ms})"),
        RemoteCommand::Volume(v) => format!("window.__anyamp.volume({})", v.clamp(0.0, 1.0)),
        RemoteCommand::Poll => {
            let state = eval(&WEB, "window.__anyamp.state()").await?;
            if state.get("ready").and_then(Value::as_bool) != Some(true) {
                return Ok(None);
            }
            return Ok(Some(RemoteState {
                playing: state.get("playing").and_then(Value::as_bool).unwrap_or(false),
                position_ms: state.get("pos").and_then(Value::as_u64).unwrap_or(0),
                duration_ms: state.get("dur").and_then(Value::as_u64),
                ended: state.get("ended").and_then(Value::as_bool).unwrap_or(false),
            }));
        }
    };
    eval(&WEB, &script).await?;
    Ok(None)
}

impl Plugin for Spotify {
    fn id(&self) -> &'static str {
        "spotify"
    }
    fn name(&self) -> &'static str {
        "Spotify"
    }
    fn tagline(&self) -> &'static str {
        "spotify.tagline"
    }
    fn icon(&self) -> Icon {
        Icon::Spotify
    }
    fn color_token(&self) -> &'static str {
        "spotify"
    }
    fn auth(&self) -> AuthKind {
        if super::webapp::available() { AuthKind::WebLogin } else { AuthKind::OAuth }
    }
    fn warm_up(&self) {
        super::webapp::want(&WEB);
    }
    fn fields(&self) -> Vec<ConfigField> {
        if super::webapp::available() {
            return Vec::new();
        }
        vec![ConfigField {
            key: "client_id",
            label: "spotify.client_id",
            help: "spotify.client_id_help",
            placeholder: "e.g. 3f2b…",
            secret: false,
        }]
    }
    fn engine(&self) -> Engine {
        Engine::Remote
    }
    fn playback_note(&self) -> Option<&'static str> {
        Some(if super::webapp::available() { "spotify.playback_note" } else { "spotify.playback_note_web" })
    }
    fn search(&self, query: String) -> LocalFuture<Result<Vec<Track>, String>> {
        Box::pin(async move {
            if super::webapp::available() {
                let script = format!("window.__anyamp.search({})", serde_json::to_string(&query).unwrap_or_default());
                return Ok(page_tracks(&super::webapp::eval(&WEB, &script).await?));
            }
            let path = format!("/search?type=track&limit=40&q={}", urlencoding::encode(&query));
            let value = request("GET", &path, None).await?;
            Ok(value
                .pointer("/tracks/items")
                .and_then(Value::as_array)
                .map(|items| items.iter().filter_map(track_of).collect())
                .unwrap_or_default())
        })
    }
    fn library(&self) -> Option<LocalFuture<Result<Vec<Track>, String>>> {
        Some(Box::pin(async move {
            if super::webapp::available() {
                return Ok(page_tracks(&super::webapp::eval(&WEB, "window.__anyamp.liked()").await?));
            }
            let value = request("GET", "/me/tracks?limit=50", None).await?;
            Ok(value
                .get("items")
                .and_then(Value::as_array)
                .map(|items| items.iter().filter_map(|i| track_of(i.get("track")?)).collect())
                .unwrap_or_default())
        }))
    }
    fn sign_in(&self) -> LocalFuture<Result<(), String>> {
        Box::pin(async move {
            if super::webapp::available() {
                super::webapp::sign_in(&WEB).await?;
                if !super::webapp::wait_for(&WEB, "window.__anyamp.signedIn()", 20).await {
                    return Err(t!("webapp.not_verified", name = "Spotify", reason = ""));
                }
                let account = super::webapp::eval(&WEB, "window.__anyamp.account()")
                    .await
                    .ok()
                    .and_then(|v| v.as_str().map(str::to_owned))
                    .filter(|n| !n.is_empty());
                super::set_signed_in("spotify", true, account);
                return Ok(());
            }
            oauth::sign_in(config()).await?;
            // The web leaves the page; it finishes on coming back.
            if cfg!(not(target_arch = "wasm32")) {
                let account = request("GET", "/me", None)
                    .await
                    .ok()
                    .map(|me| http::str_at(&me, "/display_name"))
                    .filter(|n| !n.is_empty());
                super::set_signed_in("spotify", true, account);
            }
            Ok(())
        })
    }
    fn sign_out(&self) -> LocalFuture<()> {
        Box::pin(async move {
            if super::webapp::available() {
                super::webapp::sign_out(&WEB);
                super::set_signed_in("spotify", false, None);
            } else {
                oauth::forget("spotify").await;
            }
        })
    }
    fn remote(&self, command: RemoteCommand) -> LocalFuture<Result<Option<RemoteState>, String>> {
        Box::pin(async move {
            if super::webapp::available() {
                return web_remote(command).await;
            }
            match command {
                RemoteCommand::Play(track) => {
                    request("PUT", "/me/player/play", Some(serde_json::json!({ "uris": [track.locator] })))
                        .await?;
                }
                RemoteCommand::Pause => {
                    request("PUT", "/me/player/pause", None).await?;
                }
                RemoteCommand::Resume => {
                    request("PUT", "/me/player/play", None).await?;
                }
                RemoteCommand::Seek(ms) => {
                    request("PUT", &format!("/me/player/seek?position_ms={ms}"), None).await?;
                }
                RemoteCommand::Volume(v) => {
                    let percent = (v.clamp(0.0, 1.0) * 100.0).round() as u32;
                    // Some devices refuse volume; that is not an error to show.
                    let _ = request("PUT", &format!("/me/player/volume?volume_percent={percent}"), None).await;
                }
                RemoteCommand::Poll => {
                    let value = request("GET", "/me/player", None).await?;
                    if value.is_null() {
                        return Ok(Some(RemoteState::default()));
                    }
                    return Ok(Some(RemoteState {
                        playing: value.get("is_playing").and_then(Value::as_bool).unwrap_or(false),
                        position_ms: value.get("progress_ms").and_then(Value::as_u64).unwrap_or(0),
                        duration_ms: value.pointer("/item/duration_ms").and_then(Value::as_u64),
                        ended: false,
                    }));
                }
            }
            Ok(None)
        })
    }
}
