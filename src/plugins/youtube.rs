//! YouTube. On the desktops YouTube's own site runs hidden in the app
//! ([`super::webapp`]): searching and the liked videos use the site's own
//! API from its page (signed in on Google's page for the liked videos; no
//! API key), and tracks play in its watch page, which the app drives. On
//! the web (where a page cannot script another site's) it searches with
//! the YouTube Data API (the user's API key) and plays in YouTube's
//! embedded player, shown in a small video window.

use nsh_core::prelude::*;
use serde_json::Value;

use super::{AuthKind, ConfigField, Engine, LocalFuture, Plugin, RemoteCommand, RemoteState, http, webapp};
use crate::{model::Track, ui::icons::Icon};

pub struct YouTube;

/// YouTube's site, hosted hidden.
pub static WEB: webapp::App = webapp::App {
    id: "youtube",
    name: "YouTube",
    home: "https://www.youtube.com/",
    sign_in: "https://accounts.google.com/ServiceLogin?service=youtube&continue=https%3A%2F%2Fwww.youtube.com%2F",
    done_prefix: "https://www.youtube.com",
    boot: BOOT,
    sign_out: "https://www.youtube.com/logout",
};

/// In YouTube's page: its own API (InnerTube, with the page's config and,
/// signed in, its cookie-based authorization) and the watch page's video.
const BOOT: &str = r#"
(function () {
  // No ads: YouTube serves its video ads from its own servers, with the
  // video, so blocking requests cannot tell them apart. The player data
  // (the page's `ytInitialPlayerResponse`, and what `/youtubei/v1/player`
  // answers, through `fetch` or `JSON.parse`) loses its ad slots before the
  // player reads it, and the message YouTube shows ad blockers (which pauses
  // the video, in a page no one sees) with them. An ad that plays anyway
  // runs muted at 16x and is skipped to its end.
  if (window.__anyampNoAds) return;
  window.__anyampNoAds = true;
  const AD_KEYS = ['adPlacements', 'adSlots', 'playerAds', 'adBreakHeartbeatParams'];
  const prune = (o, depth) => {
    if (!o || typeof o !== 'object' || depth > 3) return o;
    if (Array.isArray(o)) { o.forEach(x => prune(x, depth + 1)); return o; }
    for (const k of AD_KEYS) if (k in o) delete o[k];
    const ui = o.auxiliaryUi && o.auxiliaryUi.messageRenderers;
    if (ui && ui.enforcementMessageViewModel) delete ui.enforcementMessageViewModel;
    if (o.playerResponse) prune(o.playerResponse, depth + 1);
    if (o.response) prune(o.response, depth + 1);
    return o;
  };
  const parse = JSON.parse;
  JSON.parse = function () { return prune(parse.apply(this, arguments), 0); };
  const json = Response.prototype.json;
  Response.prototype.json = function () { return json.call(this).then(j => prune(j, 0)); };
  let initial;
  try {
    Object.defineProperty(window, 'ytInitialPlayerResponse', { configurable: true, get: () => initial, set: (v) => { initial = prune(v, 0); } });
  } catch (e) {}
  let quieted = null;
  setInterval(() => { try {
    const player = document.querySelector('#movie_player');
    const v = document.querySelector('#movie_player video');
    const enforcement = document.querySelector('ytd-enforcement-message-view-model');
    if (enforcement) {
      (enforcement.closest('tp-yt-paper-dialog') || enforcement).remove();
      if (v && v.paused && !window.__anyampPaused) v.play().catch(() => {});
    }
    if (!v) return;
    if (player && player.classList.contains('ad-showing')) {
      if (!quieted) quieted = { muted: v.muted };
      v.muted = true;
      try { v.playbackRate = 16; } catch (e) {}
      if (isFinite(v.duration) && v.duration > 0 && v.currentTime < v.duration - 0.1) v.currentTime = v.duration - 0.05;
      const skip = document.querySelector('.ytp-skip-ad-button, .ytp-ad-skip-button, .ytp-ad-skip-button-modern');
      if (skip) skip.click();
    } else if (quieted) {
      v.muted = quieted.muted;
      v.playbackRate = 1;
      quieted = null;
    }
  } catch (e) {} }, 200);
})();
(function () {
  if (window.__anyamp) return;
  const sleep = (ms) => new Promise(r => setTimeout(r, ms));
  const cfg = (k) => (window.ytcfg && ytcfg.get) ? ytcfg.get(k) : null;
  const cookie = (n) => { const c = document.cookie.split('; ').find(c => c.startsWith(n + '=')); return c ? c.slice(n.length + 1) : ''; };
  const sha1 = async (s) => { const b = await crypto.subtle.digest('SHA-1', new TextEncoder().encode(s)); return [...new Uint8Array(b)].map(x => x.toString(16).padStart(2, '0')).join(''); };
  const call = async (endpoint, body) => {
    const headers = { 'Content-Type': 'application/json', 'X-Youtube-Client-Name': String(cfg('INNERTUBE_CONTEXT_CLIENT_NAME') || 1), 'X-Youtube-Client-Version': String(cfg('INNERTUBE_CLIENT_VERSION') || '') };
    const sapisid = cookie('SAPISID') || cookie('__Secure-3PAPISID');
    if (sapisid) {
      const ts = Math.floor(Date.now() / 1000);
      headers.Authorization = 'SAPISIDHASH ' + ts + '_' + await sha1(ts + ' ' + sapisid + ' https://www.youtube.com');
      headers['X-Origin'] = 'https://www.youtube.com';
    }
    const key = cfg('INNERTUBE_API_KEY');
    const r = await fetch('/youtubei/v1/' + endpoint + '?prettyPrint=false' + (key ? '&key=' + key : ''), { method: 'POST', credentials: 'include', headers, body: JSON.stringify(Object.assign({ context: cfg('INNERTUBE_CONTEXT') }, body)) });
    return r.json();
  };
  const walk = (o, name, out) => { if (!o || typeof o !== 'object') return out; if (o[name]) out.push(o[name]); for (const k in o) walk(o[k], name, out); return out; };
  const text = (t) => t ? (t.simpleText || (t.runs || []).map(r => r.text).join('')) : '';
  const item = (v) => {
    const thumbs = (v.thumbnail && v.thumbnail.thumbnails) || [];
    return { id: v.videoId, title: text(v.title), channel: text(v.ownerText || v.shortBylineText || v.longBylineText), length: text(v.lengthText), thumb: thumbs.length ? thumbs[thumbs.length - 1].url : null };
  };
  const ready = async () => { for (let i = 0; i < 60 && !cfg('INNERTUBE_CONTEXT'); i++) await sleep(250); return !!cfg('INNERTUBE_CONTEXT'); };
  let ended = false, hooked = null;
  const video = () => document.querySelector('#movie_player video') || document.querySelector('video');
  const hook = () => {
    const v = video();
    if (v && hooked !== v) { hooked = v; v.addEventListener('ended', () => { ended = true; }); v.addEventListener('playing', () => { ended = false; }); }
    return v;
  };
  window.__anyamp = {
    async search(q) { if (!await ready()) return []; const j = await call('search', { query: q, params: 'EgIQAQ==' }); return walk(j, 'videoRenderer', []).map(item).filter(v => v.id); },
    async liked() { if (!await ready()) return []; const j = await call('browse', { browseId: 'VLLL' }); return walk(j, 'playlistVideoRenderer', []).map(item).filter(v => v.id); },
    async signedIn() { await ready(); return cfg('LOGGED_IN') === true; },
    state() {
      const v = hook();
      const player = document.querySelector('#movie_player');
      const ad = !!(player && player.classList.contains('ad-showing'));
      if (ad) { const skip = document.querySelector('.ytp-skip-ad-button, .ytp-ad-skip-button, .ytp-ad-skip-button-modern'); if (skip) skip.click(); }
      if (!v) return { ready: false };
      if (v.paused && !ended && !ad && v.currentTime < 0.5 && !window.__anyampPaused) v.play().catch(() => {});
      return { ready: true, ad, playing: !v.paused && !v.ended, pos: ad ? 0 : Math.round(v.currentTime * 1000), dur: (!ad && isFinite(v.duration)) ? Math.round(v.duration * 1000) : null, ended: ended || v.ended };
    },
    play() { window.__anyampPaused = false; const v = hook(); if (v) v.play().catch(() => {}); return true; },
    pause() { window.__anyampPaused = true; const v = hook(); if (v) v.pause(); return true; },
    seek(ms) { const v = hook(); if (v) v.currentTime = ms / 1000; return true; },
    volume(x) { const v = hook(); if (v) { v.muted = false; v.volume = Math.max(0, Math.min(1, x)); } return true; },
    restart() { ended = false; window.__anyampPaused = false; const v = hook(); if (v) { v.currentTime = 0; v.play().catch(() => {}); } return true; },
  };
})();
"#;

/// `3:20`, `1:02:03` in milliseconds.
fn clock(text: &str) -> Option<u64> {
    let mut total = 0_u64;
    for part in text.trim().split(':') {
        total = total * 60 + part.trim().parse::<u64>().ok()?;
    }
    (!text.trim().is_empty()).then_some(total * 1000)
}

/// Tracks from the page's search or list results.
fn tracks_of(value: &Value) -> Vec<Track> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| {
            let id = v.get("id")?.as_str()?.to_owned();
            Some(Track {
                id: format!("youtube:{id}"),
                source: "youtube".into(),
                title: http::str_at(v, "/title"),
                artist: http::str_at(v, "/channel"),
                album: String::new(),
                duration_ms: clock(&http::str_at(v, "/length")),
                artwork: v.get("thumb").and_then(Value::as_str).map(|u| u.split('?').next().unwrap_or(u).to_owned()),
                locator: id,
                added_ms: nsh_core::time::unix_ms() as u64,
            })
        })
        .collect()
}

fn watch_url(id: &str) -> String {
    format!("https://www.youtube.com/watch?v={id}")
}

const API: &str = "https://www.googleapis.com/youtube/v3";

/// Runs in the player's page: reports the video's state to the app
/// (`window.nsh.postMessage`) and takes the app's commands (`message`
/// events of `{"anyamp": ..}`).
const SCRIPT: &str = r#"
(function () {
  if (window.__anyampBridge) return;
  window.__anyampBridge = true;
  const video = () => document.querySelector('video');
  const send = (data) => { try { window.nsh && window.nsh.postMessage(JSON.stringify(data)); } catch (e) {} };
  let last = '';
  setInterval(() => {
    const v = video();
    if (!v) return;
    const state = { t: 'state', pos: Math.round(v.currentTime * 1000), dur: isFinite(v.duration) ? Math.round(v.duration * 1000) : null, playing: !v.paused && !v.ended, ended: v.ended };
    const key = JSON.stringify(state);
    if (key !== last) { last = key; send(state); }
  }, 400);
  const tryStart = () => {
    const v = video();
    if (v && v.paused && !v.ended) {
      const big = document.querySelector('.ytp-large-play-button');
      if (big) big.click(); else v.play().catch(() => {});
    }
  };
  setTimeout(tryStart, 800);
  setTimeout(tryStart, 2000);
  window.addEventListener('message', (e) => {
    let data = e.data;
    try { if (typeof data === 'string') data = JSON.parse(data); } catch (err) { return; }
    if (!data || !data.anyamp) return;
    const v = video();
    if (!v) return;
    switch (data.anyamp) {
      case 'play': v.play().catch(() => {}); break;
      case 'pause': v.pause(); break;
      case 'seek': v.currentTime = (data.value || 0) / 1000; break;
      case 'volume': v.volume = Math.max(0, Math.min(1, data.value)); break;
    }
  });
  send({ t: 'ready' });
})();
"#;

fn key() -> String {
    super::value("youtube", "api_key")
}

/// `PT1H2M3S` in milliseconds.
fn iso_duration(text: &str) -> Option<u64> {
    let rest = text.strip_prefix("PT")?;
    let (mut total, mut number) = (0_u64, 0_u64);
    for c in rest.chars() {
        match c {
            '0'..='9' => number = number * 10 + c.to_digit(10)? as u64,
            'H' => (total, number) = (total + number * 3600, 0),
            'M' => (total, number) = (total + number * 60, 0),
            'S' => (total, number) = (total + number, 0),
            _ => return None,
        }
    }
    Some(total * 1000)
}

/// Decodes the few HTML entities the API puts in titles.
fn unescape(text: &str) -> String {
    text.replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
}

impl Plugin for YouTube {
    fn id(&self) -> &'static str {
        "youtube"
    }
    fn name(&self) -> &'static str {
        "YouTube"
    }
    fn tagline(&self) -> &'static str {
        "youtube.tagline"
    }
    fn icon(&self) -> Icon {
        Icon::YouTube
    }
    fn color_token(&self) -> &'static str {
        "youtube"
    }
    fn auth(&self) -> AuthKind {
        if webapp::available() { AuthKind::WebLogin } else { AuthKind::ApiKey }
    }
    /// Searching needs no account on the desktops (signing in adds the
    /// liked videos).
    fn ready(&self) -> bool {
        if webapp::available() {
            return true;
        }
        !super::value("youtube", "api_key").is_empty()
    }
    fn warm_up(&self) {
        webapp::want(&WEB);
    }
    fn fields(&self) -> Vec<ConfigField> {
        if webapp::available() {
            return Vec::new();
        }
        vec![ConfigField {
            key: "api_key",
            label: "youtube.api_key",
            help: "youtube.api_key_help",
            placeholder: "AIza…",
            secret: true,
        }]
    }
    fn engine(&self) -> Engine {
        if webapp::available() { Engine::Remote } else { Engine::Embed }
    }
    fn playback_note(&self) -> Option<&'static str> {
        Some(if super::webapp::available() { "youtube.playback_note" } else { "youtube.playback_note_web" })
    }
    fn search(&self, query: String) -> LocalFuture<Result<Vec<Track>, String>> {
        Box::pin(async move {
            if webapp::available() {
                let script = format!("window.__anyamp.search({})", serde_json::to_string(&query).unwrap_or_default());
                return Ok(tracks_of(&webapp::eval(&WEB, &script).await?));
            }
            let key = key();
            if key.is_empty() {
                return Err(t!("youtube.need_key"));
            }
            let url = format!(
                "{API}/search?part=snippet&type=video&videoEmbeddable=true&maxResults=30&q={}&key={}",
                urlencoding::encode(&query),
                urlencoding::encode(&key)
            );
            let value = http::json(HttpRequest::get(url)).await?;
            let items = value.get("items").and_then(Value::as_array).cloned().unwrap_or_default();
            let mut tracks: Vec<Track> = items
                .iter()
                .filter_map(|item| {
                    let id = item.pointer("/id/videoId")?.as_str()?.to_owned();
                    let artwork = ["high", "medium", "default"]
                        .iter()
                        .find_map(|q| item.pointer(&format!("/snippet/thumbnails/{q}/url"))?.as_str())
                        .map(str::to_owned);
                    Some(Track {
                        id: format!("youtube:{id}"),
                        source: "youtube".into(),
                        title: unescape(&http::str_at(item, "/snippet/title")),
                        artist: unescape(&http::str_at(item, "/snippet/channelTitle")),
                        album: String::new(),
                        duration_ms: None,
                        artwork,
                        locator: id,
                        added_ms: nsh_core::time::unix_ms() as u64,
                    })
                })
                .collect();
            // Durations come from a second, cheap call.
            if !tracks.is_empty() {
                let ids = tracks.iter().map(|t| t.locator.as_str()).collect::<Vec<_>>().join(",");
                let url = format!("{API}/videos?part=contentDetails&id={ids}&key={}", urlencoding::encode(&key));
                if let Ok(details) = http::json(HttpRequest::get(url)).await {
                    for item in details.get("items").and_then(Value::as_array).into_iter().flatten() {
                        let id = http::str_at(item, "/id");
                        let duration = iso_duration(&http::str_at(item, "/contentDetails/duration"));
                        if let Some(track) = tracks.iter_mut().find(|t| t.locator == id) {
                            track.duration_ms = duration;
                        }
                    }
                }
            }
            Ok(tracks)
        })
    }
    fn library(&self) -> Option<LocalFuture<Result<Vec<Track>, String>>> {
        if !webapp::available() {
            return None;
        }
        Some(Box::pin(async move {
            if !super::status("youtube").signed_in {
                return Ok(Vec::new());
            }
            Ok(tracks_of(&webapp::eval(&WEB, "window.__anyamp.liked()").await?))
        }))
    }
    fn sign_in(&self) -> LocalFuture<Result<(), String>> {
        Box::pin(async move {
            webapp::sign_in(&WEB).await?;
            if !webapp::wait_for(&WEB, "window.__anyamp.signedIn()", 15).await {
                return Err(t!("webapp.not_verified", name = "YouTube", reason = ""));
            }
            super::set_signed_in("youtube", true, None);
            Ok(())
        })
    }
    fn sign_out(&self) -> LocalFuture<()> {
        Box::pin(async move {
            webapp::sign_out(&WEB);
            super::set_signed_in("youtube", false, None);
        })
    }
    fn remote(&self, command: RemoteCommand) -> LocalFuture<Result<Option<RemoteState>, String>> {
        Box::pin(async move {
            let script = match command {
                RemoteCommand::Play(track) => {
                    let url = watch_url(&track.locator);
                    if webapp::current_url(&WEB) == url {
                        "window.__anyamp.restart()".to_owned()
                    } else {
                        webapp::navigate(&WEB, url);
                        return Ok(None);
                    }
                }
                RemoteCommand::Pause => "window.__anyamp.pause()".to_owned(),
                RemoteCommand::Resume => "window.__anyamp.play()".to_owned(),
                RemoteCommand::Seek(ms) => format!("window.__anyamp.seek({ms})"),
                RemoteCommand::Volume(v) => format!("window.__anyamp.volume({})", v.clamp(0.0, 1.0).powf(1.6)),
                RemoteCommand::Poll => {
                    let state = webapp::eval(&WEB, "window.__anyamp.state()").await?;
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
            webapp::eval(&WEB, &script).await?;
            Ok(None)
        })
    }
    fn embed_url(&self, track: &Track) -> Option<String> {
        Some(format!(
            "https://www.youtube.com/embed/{}?autoplay=1&enablejsapi=1&playsinline=1&rel=0&modestbranding=1&iv_load_policy=3",
            track.locator
        ))
    }
    fn embed_script(&self) -> Option<&'static str> {
        Some(SCRIPT)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_iso_durations() {
        assert_eq!(iso_duration("PT3M20S"), Some(200_000));
        assert_eq!(iso_duration("PT1H0M5S"), Some(3_605_000));
        assert_eq!(iso_duration("PT45S"), Some(45_000));
        assert_eq!(iso_duration("P1D"), None);
    }

    #[test]
    fn reads_clock_durations() {
        assert_eq!(clock("3:20"), Some(200_000));
        assert_eq!(clock("1:02:03"), Some(3_723_000));
        assert_eq!(clock(""), None);
    }

    #[test]
    fn unescapes_titles() {
        assert_eq!(unescape("Tom &amp; Jerry &#39;live&#39;"), "Tom & Jerry 'live'");
    }
}
