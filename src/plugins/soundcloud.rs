//! SoundCloud. On the desktops SoundCloud's own site runs hidden in the app
//! ([`super::webapp`]): searching, the user's likes, playlists and listening
//! history go through SoundCloud's own API from its page (with the page's
//! client id and, signed in on SoundCloud's own page, its session), and a
//! track plays in that page, from the stream SoundCloud hands its own
//! player. Searching needs no account. A web page cannot host another
//! site's, so on the web SoundCloud is not available.

use nsh_core::prelude::*;
use serde_json::Value;

use super::{AuthKind, Engine, LocalFuture, PlaylistCaps, Plugin, RemoteCommand, RemoteState, http, webapp};
use crate::{
    model::{RecentPlay, RemotePlaylist, Shelf, Track},
    ui::icons::Icon,
};

pub struct SoundCloud;

const ID: &str = "soundcloud";

/// SoundCloud's site, hosted hidden.
pub static WEB: webapp::App = webapp::App {
    id: ID,
    name: "SoundCloud",
    home: "https://soundcloud.com/discover",
    sign_in: "https://soundcloud.com/signin",
    done_prefix: "https://soundcloud.com",
    // The sign-in ends inside a frame; the page may stay on /signin.
    signed_in: Some("document.cookie.includes('oauth_token=')"),
    boot: BOOT,
    sign_out: "https://soundcloud.com/logout",
};

/// In SoundCloud's page: its API (`api-v2`) with the client id its own
/// requests carry and, signed in, its OAuth token; and an audio element of
/// Anyamp's own that plays the stream SoundCloud's player would.
const BOOT: &str = r#"
(function () {
  if (window.__anyamp) return;
  const st = { cid: null, auth: null, me: null, audio: null, held: false };
  // The page's own requests carry its client id (and, signed in, its token).
  const take = (u) => { try { const m = String(u || '').match(/[?&]client_id=([A-Za-z0-9]{16,})/); if (m) st.cid = m[1]; } catch (e) {} };
  const f = window.fetch;
  window.fetch = function (input, init) {
    try {
      take(typeof input === 'string' ? input : input && input.url);
      const h = (init && init.headers) || (input && input.headers);
      if (h) {
        let a = null;
        if (typeof Headers !== 'undefined' && h instanceof Headers) a = h.get('authorization');
        else if (!Array.isArray(h)) for (const k in h) if (k.toLowerCase() === 'authorization') a = h[k];
        if (a && /^OAuth /i.test(a)) st.auth = a.slice(6);
      }
    } catch (e) {}
    return f.apply(this, arguments);
  };
  const open = XMLHttpRequest.prototype.open, setHeader = XMLHttpRequest.prototype.setRequestHeader;
  XMLHttpRequest.prototype.open = function (m, u) { take(u); return open.apply(this, arguments); };
  XMLHttpRequest.prototype.setRequestHeader = function (k, v) {
    try { if (String(k).toLowerCase() === 'authorization' && /^OAuth /i.test(v)) st.auth = String(v).slice(6); } catch (e) {}
    return setHeader.apply(this, arguments);
  };
  const sleep = (ms) => new Promise(r => setTimeout(r, ms));
  const until = async (fn, ms) => { const end = Date.now() + ms; while (Date.now() < end) { const v = fn(); if (v) return v; await sleep(250); } return null; };
  const token = () => {
    const m = document.cookie.match(/(?:^|; )oauth_token=([^;]+)/);
    return (m && decodeURIComponent(m[1])) || st.auth || null;
  };
  // A call to SoundCloud's API: a path, or a whole URL (a page's `next_href`).
  const api = async (path, method, body) => {
    const cid = await until(() => st.cid, 20000);
    if (!cid) throw new Error('SoundCloud is not ready');
    let url = /^https?:/.test(path) ? path : 'https://api-v2.soundcloud.com' + path;
    url = url.replace(/([?&])client_id=[^&]*&?/, '$1').replace(/[?&]$/, '');
    url += (url.includes('?') ? '&' : '?') + 'client_id=' + cid;
    const headers = { Accept: 'application/json' };
    const t = token();
    if (t) headers.Authorization = 'OAuth ' + t;
    if (body != null) headers['Content-Type'] = 'application/json';
    const r = await f.call(window, url, { method: method || 'GET', headers, body: body == null ? undefined : JSON.stringify(body) });
    if (r.status === 401 || r.status === 403) { const e = new Error('SoundCloud (' + r.status + ')'); e.status = r.status; throw e; }
    if (!r.ok) throw new Error('SoundCloud (' + r.status + ')');
    return r.status === 204 ? null : r.json().catch(() => null);
  };
  // Every page of a collection, up to `max` items.
  const all = async (path, max) => {
    const out = [];
    let next = path + (path.includes('?') ? '&' : '?') + 'linked_partitioning=1';
    while (next && out.length < max) {
      const j = await api(next);
      out.push(...((j && j.collection) || []));
      next = j && j.next_href;
    }
    return out;
  };
  const art = (u) => u ? String(u).replace('-large.', '-t500x500.') : null;
  // A track as Anyamp reads it (null for one SoundCloud does not stream).
  const trackOf = (t) => {
    if (!t || t.kind !== 'track' || !t.title || t.policy === 'BLOCK') return null;
    const pm = t.publisher_metadata || {};
    return {
      id: String(t.id), title: t.title, artist: pm.artist || (t.user && t.user.username) || '',
      album: pm.album_title || '', cover: art(t.artwork_url || (t.user && t.user.avatar_url)), ms: t.duration || null,
    };
  };
  // Tracks that came as bare ids (a playlist's beyond its first few),
  // filled in, in their order.
  const filled = async (tracks) => {
    const missing = tracks.filter(t => t && !t.title).map(t => t.id);
    const found = {};
    for (let i = 0; i < missing.length; i += 50) {
      for (const t of (await api('/tracks?ids=' + missing.slice(i, i + 50).join(','))) || []) found[t.id] = t;
    }
    return tracks.map(t => (t && !t.title ? found[t.id] : t)).map(trackOf).filter(Boolean);
  };
  const me = async () => {
    if (st.me) return st.me;
    if (!token()) return null;
    try { st.me = await api('/me'); } catch (e) { if (e.status) return null; throw e; }
    return st.me;
  };
  const listOf = (p, mine) => {
    if (!p) return null;
    if (p.kind === 'system-playlist' && p.urn) {
      return { id: p.urn, name: p.title || p.short_title || '', description: p.short_description || p.description || '', owner: (p.user && p.user.username) || 'SoundCloud', cover: art(p.artwork_url || p.calculated_artwork_url), count: (p.tracks && p.tracks.length) || null, editable: false, owned: false };
    }
    if (p.kind !== 'playlist' || p.id == null) return null;
    const first = (p.tracks || []).find(t => t && t.artwork_url);
    return {
      id: String(p.id), name: p.title || '', description: p.description || '', owner: (p.user && p.user.username) || '',
      cover: art(p.artwork_url || (first && first.artwork_url)), count: p.track_count == null ? null : p.track_count,
      editable: false, owned: !!(mine && p.user && p.user.id === mine.id),
    };
  };
  const LIKES = 'likes';
  const audio = () => {
    if (st.audio) return st.audio;
    const a = new Audio();
    a.preload = 'auto';
    st.audio = a;
    return a;
  };
  // The streams to try, best first: plain MP3, then AAC over HLS (WebKit
  // plays HLS natively), then any other HLS; never an encrypted one.
  const streams = (t) => {
    const list = ((t.media && t.media.transcodings) || []).filter(x => x && x.url && x.format && !/encrypted/.test(x.format.protocol || '') && !/ogg|opus/.test(x.format.mime_type || ''));
    const rank = (x) => x.format.protocol === 'progressive' ? 0 : /mp4|aac/.test(x.format.mime_type || '') ? 1 : 2;
    return list.sort((a, b) => rank(a) - rank(b));
  };
  window.__anyamp = {
    st,
    async ready() { return !!(await until(() => st.cid, 20000)); },
    async search(q) {
      const j = await api('/search/tracks?q=' + encodeURIComponent(q) + '&limit=50');
      return ((j && j.collection) || []).map(trackOf).filter(Boolean);
    },
    async signedIn() { return !!(await me()); },
    async account() { const m = await me(); return (m && (m.full_name || m.username)) || null; },
    async liked() {
      const m = await me();
      if (!m) return [];
      return (await all('/users/' + m.id + '/track_likes?limit=200', 2000)).map(x => trackOf(x.track)).filter(Boolean);
    },
    async history() {
      if (!(await me())) return [];
      return (await all('/me/play-history/tracks?limit=50', 200)).map(x => {
        const t = trackOf(x.track);
        return t && x.played_at ? Object.assign(t, { at: x.played_at }) : null;
      }).filter(Boolean);
    },
    // The user's own playlists and the ones they liked, after their likes.
    async playlists() {
      const m = await me();
      if (!m) return [];
      const out = [{ id: LIKES, name: 'Likes', description: '', owner: m.username || '', cover: art(m.avatar_url), count: m.likes_count == null ? null : m.likes_count, editable: false, owned: true, fixed: true }];
      const seen = new Set();
      const add = (p) => { const l = listOf(p, m); if (l && !seen.has(l.id)) { seen.add(l.id); out.push(l); } };
      for (const p of await all('/users/' + m.id + '/playlists?limit=200', 1000)) add(p);
      try { for (const x of await all('/users/' + m.id + '/playlist_likes?limit=200', 1000)) add(x.playlist || x); } catch (e) {}
      return out;
    },
    // The selections SoundCloud's Discover page shows.
    async suggested() {
      const m = await me();
      const j = await api('/mixed-selections?limit=10');
      return ((j && j.collection) || []).map(s => ({
        title: s.title || '',
        playlists: (((s.items && s.items.collection) || [])).map(p => listOf(p, m)).filter(Boolean),
      })).filter(s => s.playlists.length);
    },
    async playlist(id) {
      const m = await me();
      if (id === LIKES) {
        const tracks = await this.liked();
        return { meta: { id, name: 'Likes', description: '', owner: (m && m.username) || '', cover: tracks[0] && tracks[0].cover, count: tracks.length, editable: false, owned: true, saved: true, fixed: true }, tracks };
      }
      const p = /^soundcloud:system-playlists:/.test(id)
        ? await api('/system-playlists/' + encodeURIComponent(id))
        : await api('/playlists/' + encodeURIComponent(id) + '?representation=full');
      const meta = listOf(p, m);
      if (!meta) throw new Error('SoundCloud could not open this playlist');
      const tracks = await filled(p.tracks || []);
      meta.count = tracks.length;
      return { meta, tracks };
    },
    // Plays track `id` from its start.
    async play(id) {
      const a = audio();
      st.ended = false;
      st.held = false;
      a.pause();
      const t = await api('/tracks/' + encodeURIComponent(id));
      const options = streams(t || {});
      if (!options.length) throw new Error('SoundCloud does not stream this track outside its own apps');
      let s = null, failed = null;
      for (const tc of options) {
        const auth = t.track_authorization ? (tc.url.includes('?') ? '&' : '?') + 'track_authorization=' + encodeURIComponent(t.track_authorization) : '';
        try { s = await api(tc.url + auth); } catch (e) { failed = e; continue; }
        if (s && s.url) break;
      }
      if (!s || !s.url) throw failed || new Error('SoundCloud did not give a stream for this track');
      a.src = s.url;
      a.currentTime = 0;
      await a.play();
      return true;
    },
    pause() { const a = audio(); a.pause(); return true; },
    resume() { const a = audio(); if (a.src && !a.ended) a.play().catch(() => {}); return true; },
    seek(ms) { const a = audio(); a.currentTime = ms / 1000; return true; },
    volume(x) { audio().volume = Math.max(0, Math.min(1, x)); return true; },
    // The DJ deck: the track's speed, its pitch with it; held still, it pauses.
    rate(x) {
      const a = audio();
      a.preservesPitch = false;
      if (x < 0.07) { if (!a.paused) { st.held = true; a.pause(); } }
      else {
        a.playbackRate = Math.min(4, Math.max(0.0625, x));
        if (st.held) { st.held = false; a.play().catch(() => {}); }
      }
      return true;
    },
    state() {
      const a = st.audio;
      if (!a || !a.src) return { ready: false };
      return {
        ready: true, playing: !a.paused && !a.ended, pos: Math.round(a.currentTime * 1000),
        dur: isFinite(a.duration) ? Math.round(a.duration * 1000) : null, ended: a.ended,
      };
    },
    signOut() { st.me = null; st.auth = null; document.cookie = 'oauth_token=; Max-Age=0; path=/; domain=.soundcloud.com'; return true; },
  };
})();
"#;

fn js(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_default()
}

/// Tracks the page's script read.
fn tracks_of(value: &Value) -> Vec<Track> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(track_of)
        .collect()
}

fn track_of(v: &Value) -> Option<Track> {
    let id = v.get("id")?.as_str()?.to_owned();
    Some(Track {
        id: format!("{ID}:{id}"),
        source: ID.into(),
        title: http::str_at(v, "/title"),
        artist: http::str_at(v, "/artist"),
        album: http::str_at(v, "/album"),
        duration_ms: v.get("ms").and_then(Value::as_u64),
        artwork: v.get("cover").and_then(Value::as_str).map(str::to_owned),
        locator: id,
        added_ms: nsh_core::time::unix_ms() as u64,
        entry: None,
    })
}

/// The listening history (`[{ ..track, at }]`, `at` in ms), newest first.
fn history_of(value: &Value) -> Vec<RecentPlay> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| Some(RecentPlay { track: track_of(v)?, at_ms: v.get("at")?.as_u64()?, day_only: false }))
        .collect()
}

fn signed_in() -> bool {
    untracked(|| super::status(ID).signed_in)
}

impl Plugin for SoundCloud {
    fn id(&self) -> &'static str {
        ID
    }
    fn name(&self) -> &'static str {
        "SoundCloud"
    }
    fn tagline(&self) -> &'static str {
        "soundcloud.tagline"
    }
    fn icon(&self) -> Icon {
        Icon::SoundCloud
    }
    fn color_token(&self) -> &'static str {
        "soundcloud"
    }
    fn auth(&self) -> AuthKind {
        AuthKind::WebLogin
    }
    /// Searching needs no account (signing in adds the likes, playlists
    /// and history); the web cannot host SoundCloud's page.
    fn ready(&self) -> bool {
        webapp::available()
    }
    fn warm_up(&self) {
        webapp::want(&WEB);
    }
    /// The desktops drive its hidden page; the web, its embedded widget
    /// (tracks from pasted links).
    fn engine(&self) -> Engine {
        if webapp::available() { Engine::Remote } else { Engine::Embed }
    }
    fn can_play(&self) -> bool {
        true
    }
    fn embed_url(&self, track: &Track) -> Option<String> {
        Some(super::embeds::soundcloud_url(&track.locator))
    }
    fn embed_origin(&self) -> Option<&'static str> {
        (!webapp::available()).then_some(super::embeds::SOUNDCLOUD_ORIGIN)
    }
    fn embed_messages(&self, command: super::EmbedCommand) -> (Vec<Value>, bool) {
        super::embeds::soundcloud_messages(command)
    }
    fn embed_report(&self, message: &Value) -> Option<super::EmbedReport> {
        super::embeds::soundcloud_report(message)
    }
    fn playback_note(&self) -> Option<&'static str> {
        Some(if webapp::available() { "soundcloud.playback_note" } else { "soundcloud.playback_note_web" })
    }
    fn search(&self, query: String) -> LocalFuture<Result<Vec<Track>, String>> {
        Box::pin(async move {
            if !webapp::available() {
                return Err(t!("webapp.desktop_only"));
            }
            Ok(tracks_of(&webapp::eval(&WEB, &format!("window.__anyamp.search({})", js(&query))).await?))
        })
    }
    fn library(&self) -> Option<LocalFuture<Result<Vec<Track>, String>>> {
        if !webapp::available() {
            return None;
        }
        Some(Box::pin(async move {
            if !signed_in() {
                return Ok(Vec::new());
            }
            Ok(tracks_of(&webapp::eval(&WEB, "window.__anyamp.liked()").await?))
        }))
    }
    fn recently_played(&self) -> Option<LocalFuture<Result<Vec<RecentPlay>, String>>> {
        if !webapp::available() || !signed_in() {
            return None;
        }
        Some(Box::pin(async move { Ok(history_of(&webapp::eval(&WEB, "window.__anyamp.history()").await?)) }))
    }
    fn playlist_caps(&self) -> PlaylistCaps {
        PlaylistCaps { browse: webapp::available(), ..PlaylistCaps::default() }
    }
    fn my_playlists(&self) -> LocalFuture<Result<Vec<RemotePlaylist>, String>> {
        Box::pin(async move {
            if !signed_in() {
                return Ok(Vec::new());
            }
            Ok(super::playlists_of(ID, &webapp::eval(&WEB, "window.__anyamp.playlists()").await?))
        })
    }
    fn suggested_playlists(&self) -> LocalFuture<Result<Vec<Shelf>, String>> {
        Box::pin(async move { Ok(super::shelves_of(ID, &webapp::eval(&WEB, "window.__anyamp.suggested()").await?)) })
    }
    fn open_playlist(&self, id: String) -> LocalFuture<Result<(RemotePlaylist, Vec<Track>), String>> {
        Box::pin(async move {
            let answer = webapp::eval(&WEB, &format!("window.__anyamp.playlist({})", js(&id))).await?;
            let meta = answer.get("meta").and_then(|m| super::playlist_of(ID, m)).ok_or_else(|| t!("playlists.not_found"))?;
            Ok((meta, tracks_of(answer.get("tracks").unwrap_or(&Value::Null))))
        })
    }
    fn sign_in(&self) -> LocalFuture<Result<(), String>> {
        Box::pin(async move {
            webapp::sign_in(&WEB).await?;
            if !webapp::wait_for(&WEB, "window.__anyamp.signedIn()", 20).await {
                return Err(t!("webapp.not_verified", name = "SoundCloud", reason = ""));
            }
            let account = webapp::eval(&WEB, "window.__anyamp.account()")
                .await
                .ok()
                .and_then(|v| v.as_str().map(str::to_owned))
                .filter(|n| !n.is_empty());
            super::set_signed_in(ID, true, account);
            Ok(())
        })
    }
    fn sign_out(&self) -> LocalFuture<()> {
        Box::pin(async move {
            let _ = webapp::eval(&WEB, "window.__anyamp.signOut()").await;
            webapp::sign_out(&WEB);
            super::set_signed_in(ID, false, None);
        })
    }
    fn remote(&self, command: RemoteCommand) -> LocalFuture<Result<Option<RemoteState>, String>> {
        Box::pin(async move {
            let script = match command {
                RemoteCommand::Play(track) => format!("window.__anyamp.play({})", js(&track.locator)),
                RemoteCommand::Pause => "window.__anyamp.pause()".to_owned(),
                RemoteCommand::Resume => "window.__anyamp.resume()".to_owned(),
                RemoteCommand::Seek(ms) => format!("window.__anyamp.seek({ms})"),
                RemoteCommand::Volume(v) => format!("window.__anyamp.volume({})", v.clamp(0.0, 1.0).powf(1.6)),
                RemoteCommand::Rate(x) => format!("window.__anyamp.rate({})", x.clamp(-8.0, 8.0)),
                RemoteCommand::Poll => return poll(&WEB).await,
            };
            webapp::eval(&WEB, &script).await?;
            Ok(None)
        })
    }
}

/// Where a page's player is (`state()`: `{ ready, playing, pos, dur, ended }`).
pub(crate) async fn poll(app: &webapp::App) -> Result<Option<RemoteState>, String> {
    let state = webapp::eval(app, "window.__anyamp.state()").await?;
    if state.get("ready").and_then(Value::as_bool) != Some(true) {
        return Ok(None);
    }
    Ok(Some(RemoteState {
        playing: state.get("playing").and_then(Value::as_bool).unwrap_or(false),
        position_ms: state.get("pos").and_then(Value::as_u64).unwrap_or(0),
        duration_ms: state.get("dur").and_then(Value::as_u64),
        ended: state.get("ended").and_then(Value::as_bool).unwrap_or(false),
        elsewhere: false,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_tracks_and_history() {
        let v = serde_json::json!([
            { "id": "42", "title": "Song", "artist": "Artist", "album": "", "cover": "https://i1.sndcdn.com/a-t500x500.jpg", "ms": 200000, "at": 1_700_000_000_000_u64 },
            { "title": "no id" }
        ]);
        let tracks = tracks_of(&v);
        assert_eq!(tracks.len(), 1);
        assert_eq!(tracks[0].id, "soundcloud:42");
        assert_eq!(tracks[0].locator, "42");
        assert_eq!(tracks[0].duration_ms, Some(200_000));
        let plays = history_of(&v);
        assert_eq!(plays.len(), 1);
        assert_eq!(plays[0].at_ms, 1_700_000_000_000);
    }
}
