//! YouTube. On the desktops YouTube's own site runs hidden in the app
//! ([`super::webapp`]): searching and the liked videos use the site's own
//! API from its page (signed in on Google's page for the liked videos; no
//! API key), and tracks play in its watch page, which the app drives. On
//! the web (where a page cannot script another site's) it searches with
//! the YouTube Data API (the user's API key) and plays in YouTube's
//! embedded player, shown in a small video window.

use nsh_core::prelude::*;
use serde_json::Value;

use super::{AuthKind, ConfigField, Engine, LocalFuture, PlaylistCaps, Plugin, RemoteCommand, RemoteState, http, webapp};
use crate::{
    model::{RecentPlay, RemotePlaylist, Shelf, Track},
    ui::icons::Icon,
};

pub struct YouTube;

/// YouTube's site, hosted hidden.
pub static WEB: webapp::App = webapp::App {
    id: "youtube",
    name: "YouTube",
    home: "https://www.youtube.com/",
    sign_in: "https://accounts.google.com/ServiceLogin?service=youtube&continue=https%3A%2F%2Fwww.youtube.com%2F",
    done_prefix: "https://www.youtube.com",
    signed_in: None,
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
  // Lockups, YouTube's newer list items (videos and playlists alike).
  const thumbOf = (sources) => { const s = (sources || []).slice().sort((a, b) => (a.width || 0) - (b.width || 0)); return s.length ? s[s.length - 1].url : null; };
  const lockups = (j) => walk(j, 'lockupViewModel', []);
  const lmeta = (l) => (l.metadata && l.metadata.lockupMetadataViewModel) || {};
  const rows = (l) => ((((lmeta(l).metadata || {}).contentMetadataViewModel || {}).metadataRows) || []).map(r => (r.metadataParts || []).map(p => p.text && p.text.content).filter(Boolean));
  const badge = (l) => walk(l.contentImage || {}, 'thumbnailBadgeViewModel', []).map(b => b.text).find(Boolean) || '';
  const videoOf = (l) => {
    const img = (l.contentImage || {}).thumbnailViewModel;
    const b = badge(l);
    return { id: l.contentId, title: (lmeta(l).title || {}).content || '', channel: (rows(l)[0] || [])[0] || '', length: /^\d+(:\d+)+$/.test(b) ? b : '', thumb: thumbOf(img && img.image && img.image.sources) };
  };
  const listOf = (l) => {
    const c = (l.contentImage || {}).collectionThumbnailViewModel;
    const img = c && c.primaryThumbnail && c.primaryThumbnail.thumbnailViewModel;
    const n = parseInt(badge(l).replace(/[^\d]/g, ''), 10);
    return { id: l.contentId, name: (lmeta(l).title || {}).content || '', description: '', owner: rows(l).flat().filter(t => !/^(View full|Updated)|^(Playlist|Mix|Private|Public|Unlisted|Podcast)$/i.test(t))[0] || '', cover: thumbOf(img && img.image && img.image.sources), count: isNaN(n) ? null : n, editable: false, owned: false };
  };
  // Every video in a page of results, old renderers and lockups alike.
  const videos = (j) => {
    const seen = new Set();
    return [
      ...walk(j, 'playlistVideoRenderer', []).map(item),
      ...walk(j, 'playlistPanelVideoRenderer', []).map(item),
      ...walk(j, 'videoRenderer', []).map(item),
      ...lockups(j).filter(l => l.contentType === 'LOCKUP_CONTENT_TYPE_VIDEO').map(videoOf),
    ].filter(v => v.id && !seen.has(v.id) && seen.add(v.id));
  };
  // A browse page and the pages after it.
  const browseAll = async (browseId, pages) => {
    const all = [];
    let j = await call('browse', { browseId });
    if (j.error) throw new Error(j.error.message);
    all.push(j);
    for (let p = 1; p < (pages || 30); p++) {
      const m = JSON.stringify(j).match(/"continuationCommand":\{"token":"([^"]+)"/);
      if (!m) break;
      j = await call('browse', { continuation: m[1] });
      if (j.error) break;
      all.push(j);
    }
    return all;
  };
  const check = (j, what) => {
    if (j && j.error) throw new Error(j.error.message || what);
    if (j && j.status && j.status !== 'STATUS_SUCCEEDED') throw new Error(what);
    return j;
  };
  const ready = async () => { for (let i = 0; i < 60 && !cfg('INNERTUBE_CONTEXT'); i++) await sleep(250); return !!cfg('INNERTUBE_CONTEXT'); };
  let ended = false, hooked = null;
  const video = () => document.querySelector('#movie_player video') || document.querySelector('video');
  const hook = () => {
    const v = video();
    if (v && hooked !== v) { hooked = v; v.addEventListener('ended', () => { ended = true; }); v.addEventListener('playing', () => { ended = false; }); }
    return v;
  };
  // The video the app opened this page for. YouTube's autoplay (and its
  // up-next) moves the page to another video without reloading it: that
  // one is not the app's, so it stays paused and the app's track reads as
  // ended (the app moves on to its own queue).
  const idOf = () => { try { return new URLSearchParams(location.search).get('v'); } catch (e) { return null; } };
  const want = location.pathname === '/watch' ? idOf() : null;
  const strayed = () => !!want && idOf() !== want;
  setInterval(() => { try {
    const v = video();
    if (ended || (v && v.ended)) {
      const cancel = document.querySelector('.ytp-autonav-endscreen-upnext-cancel-button');
      if (cancel) cancel.click();
    }
    if (strayed()) { window.__anyampPaused = true; if (v && !v.paused) v.pause(); }
  } catch (e) {} }, 200);
  window.__anyamp = {
    // Search results come as `videoRenderer`s or, more and more (signed
    // in), as lockups: `videos` reads both. An answer that is an error
    // says so rather than passing for no results.
    async search(q) {
      if (!await ready()) throw new Error('YouTube did not load');
      const j = await call('search', { query: q, params: 'EgIQAQ==' });
      if (j && j.error) throw new Error(j.error.message || 'YouTube could not search');
      return videos(j);
    },
    async liked() { if (!await ready()) return []; return videos(await browseAll('VLLL')); },
    // The watch history, newest first, by day: [{ day, videos }]. Asked in
    // English, so the days' headers ("Today", "Monday", "Nov 3") read the
    // same whatever the account's language. Shorts are left out.
    async history() {
      if (!await ready() || cfg('LOGGED_IN') !== true) return [];
      const context = JSON.parse(JSON.stringify(cfg('INNERTUBE_CONTEXT') || {}));
      context.client = Object.assign({}, context.client, { hl: 'en' });
      const headerOf = (s) => {
        const h = s.header || {};
        const r = h.itemSectionHeaderRenderer || h.sectionHeaderViewModel || h.pageHeaderRenderer || {};
        return text(r.title) || (r.headline && r.headline.content) || (r.title && r.title.content) || '';
      };
      const out = [];
      let j = await call('browse', { browseId: 'FEhistory', context });
      if (j.error) throw new Error(j.error.message);
      for (let p = 0; p < 4 && j; p++) {
        for (const s of walk(j, 'itemSectionRenderer', [])) {
          const list = videos({ contents: s.contents || [] });
          const day = headerOf(s);
          if (day || !out.length) out.push({ day, videos: list });
          else out[out.length - 1].videos.push(...list);
        }
        const m = JSON.stringify(j).match(/"continuationCommand":\{"token":"([^"]+)"/);
        if (!m) break;
        j = await call('browse', { continuation: m[1], context });
        if (j.error) break;
      }
      return out.filter(d => d.videos.length);
    },
    // The playlists in the user's library, marked editable when YouTube's
    // "Save to playlist" offers them (the user's own, and Watch later).
    async playlists() {
      if (!await ready() || cfg('LOGGED_IN') !== true) return [];
      const out = [], seen = new Set();
      for (const id of ['FEplaylist_aggregation', 'FElibrary']) {
        for (const j of await browseAll(id, 5)) {
          for (const l of lockups(j)) {
            if (l.contentType === 'LOCKUP_CONTENT_TYPE_PLAYLIST' && l.contentId && !seen.has(l.contentId)) { seen.add(l.contentId); out.push(listOf(l)); }
          }
        }
      }
      const editable = await this.editable();
      for (const [id, name] of editable) if (!seen.has(id)) out.push({ id, name, description: '', owner: '', cover: null, count: null });
      for (const p of out) {
        p.fixed = p.id === 'WL' || p.id === 'LL';
        p.editable = editable.has(p.id);
        p.owned = p.editable && !p.fixed;
        // The user's own: what the list shows under them is its privacy
        // (in the account's language), not who made it.
        if (p.editable || p.fixed) p.owner = '';
      }
      return out;
    },
    // The playlists YouTube lets the user add to: id → name.
    async editable() {
      try {
        const j = await call('playlist/get_add_to_playlist', { videoIds: ['dQw4w9WgXcQ'], excludeWatchLater: false });
        return new Map(walk(j, 'playlistAddToOptionRenderer', []).map(o => [o.playlistId, text(o.title)]));
      } catch (e) { return new Map(); }
    },
    // The home page's mixes.
    async suggested() {
      if (!await ready()) return [];
      const lists = [], seen = new Set();
      for (const j of await browseAll('FEwhat_to_watch', 3)) {
        for (const l of lockups(j)) {
          if (l.contentType === 'LOCKUP_CONTENT_TYPE_PLAYLIST' && l.contentId && !seen.has(l.contentId)) { seen.add(l.contentId); lists.push(listOf(l)); }
        }
      }
      return lists.length ? [{ title: '', playlists: lists }] : [];
    },
    // A playlist and its videos. Mixes (`RD…`) have no page of their own:
    // the watch page's queue holds them.
    async playlist(id) {
      await ready();
      if (/^RD/.test(id)) {
        const j = await call('next', { playlistId: id });
        const pl = walk(j, 'playlist', []).find(p => p && p.playlistId === id) || {};
        const tracks = walk(j, 'playlistPanelVideoRenderer', []).map(item).filter(v => v.id);
        return { meta: { id, name: (typeof pl.title === 'string' ? pl.title : text(pl.title || pl.titleText)) || 'Mix', description: '', owner: 'YouTube', cover: tracks.length ? tracks[0].thumb : null, count: tracks.length, editable: false, owned: false }, tracks };
      }
      const pages = await browseAll('VL' + id);
      const first = pages[0];
      const h = walk(first, 'playlistHeaderRenderer', [])[0];
      const mf = (first.microformat && first.microformat.microformatDataRenderer) || {};
      const tracks = pages.flatMap(videos);
      const editable = await this.editable();
      const meta = {
        id,
        name: (h && text(h.title)) || mf.title || '',
        description: (h && text(h.descriptionText)) || mf.description || '',
        owner: (h && text(h.ownerText)) || '',
        cover: thumbOf(((mf.thumbnail || {}).thumbnails)) || (tracks[0] && tracks[0].thumb) || null,
        count: tracks.length,
        editable: editable.has(id) || !!(h && h.isEditable),
        owned: !!(h && h.editableDetails && h.editableDetails.canDelete) || (editable.has(id) && id !== 'WL' && id !== 'LL'),
        fixed: id === 'WL' || id === 'LL',
      };
      return { meta, tracks };
    },
    async edit(id, actions) { check(await call('browse/edit_playlist', { playlistId: id, actions }), 'YouTube could not change the playlist'); return true; },
    addTo(id, videoIds) { return this.edit(id, videoIds.map(v => ({ action: 'ACTION_ADD_VIDEO', addedVideoId: v }))); },
    removeFrom(id, videoIds) { return this.edit(id, videoIds.map(v => ({ action: 'ACTION_REMOVE_VIDEO_BY_VIDEO_ID', removedVideoId: v }))); },
    rename(id, name) { return this.edit(id, [{ action: 'ACTION_SET_PLAYLIST_NAME', playlistName: name }]); },
    async create(name) {
      const j = check(await call('playlist/create', { title: name, privacyStatus: 'PRIVATE', videoIds: [] }), 'YouTube could not make the playlist');
      if (!j.playlistId) throw new Error('YouTube could not make the playlist');
      return { id: j.playlistId, name, description: '', owner: '', cover: null, count: 0, editable: true, owned: true, saved: true };
    },
    async remove(id) { check(await call('playlist/delete', { playlistId: id }), 'YouTube could not delete the playlist'); return true; },
    async follow(id, on) { check(await call(on ? 'like/like' : 'like/removelike', { target: { playlistId: id } }), 'YouTube could not save the playlist'); return true; },
    async signedIn() { await ready(); return cfg('LOGGED_IN') === true; },
    state() {
      const v = hook();
      const player = document.querySelector('#movie_player');
      const ad = !!(player && player.classList.contains('ad-showing'));
      if (ad) { const skip = document.querySelector('.ytp-skip-ad-button, .ytp-ad-skip-button, .ytp-ad-skip-button-modern'); if (skip) skip.click(); }
      if (!v) return { ready: false };
      if (strayed()) { if (!v.paused) v.pause(); return { ready: true, ad: false, playing: false, pos: 0, dur: null, ended: true }; }
      if (v.paused && !ended && !ad && v.currentTime < 0.5 && !window.__anyampPaused) v.play().catch(() => {});
      return { ready: true, ad, playing: !v.paused && !v.ended, pos: ad ? 0 : Math.round(v.currentTime * 1000), dur: (!ad && isFinite(v.duration)) ? Math.round(v.duration * 1000) : null, ended: ended || v.ended };
    },
    play() { if (strayed()) return true; window.__anyampPaused = false; const v = hook(); if (v) v.play().catch(() => {}); return true; },
    pause() { window.__anyampPaused = true; const v = hook(); if (v) v.pause(); return true; },
    seek(ms) { const v = hook(); if (v) v.currentTime = ms / 1000; return true; },
    volume(x) { const v = hook(); if (v) { v.muted = false; v.volume = Math.max(0, Math.min(1, x)); } return true; },
    // The DJ deck: the video's speed, its pitch with it (a record's);
    // held still, it pauses.
    rate(x) {
      const v = hook();
      if (!v) return false;
      v.preservesPitch = false;
      if (x < 0.07) { if (!v.paused) { window.__anyampHeld = true; v.pause(); } }
      else {
        v.playbackRate = Math.min(4, Math.max(0.0625, x));
        if (window.__anyampHeld) { window.__anyampHeld = false; if (!strayed()) v.play().catch(() => {}); }
      }
      return true;
    },
    // Plays `id` again from its start; a page YouTube moved on to another
    // video opens `id` afresh (after answering).
    restart(id) {
      if (id && idOf() !== id) { setTimeout(() => location.replace('/watch?v=' + encodeURIComponent(id)), 0); return true; }
      ended = false; window.__anyampPaused = false; const v = hook(); if (v) { v.currentTime = 0; v.play().catch(() => {}); } return true;
    },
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
                entry: None,
            })
        })
        .collect()
}

/// The day a history section's header names (in English): `Today`,
/// `Yesterday`, a weekday of the last week, `Nov 3`, `Nov 3, 2025`.
fn day_of(title: &str, today: chrono::NaiveDate) -> Option<chrono::NaiveDate> {
    use chrono::{Datelike, NaiveDate};
    let title = title.trim();
    match title.to_lowercase().as_str() {
        "today" => return Some(today),
        "yesterday" => return today.pred_opt(),
        _ => {}
    }
    for back in 2..=7 {
        let day = today - chrono::Duration::days(back);
        if day.format("%A").to_string().eq_ignore_ascii_case(title) {
            return Some(day);
        }
    }
    for format in ["%b %d, %Y", "%B %d, %Y"] {
        if let Ok(day) = NaiveDate::parse_from_str(title, format) {
            return Some(day);
        }
    }
    for format in ["%b %d %Y", "%B %d %Y"] {
        if let Ok(day) = NaiveDate::parse_from_str(&format!("{title} {}", today.year()), format) {
            return if day > today { day.with_year(day.year() - 1) } else { Some(day) };
        }
    }
    None
}

/// The plays of the page's history (`[{ day, videos }]`), each at the start
/// of its day (local time); a day not understood is taken as the one before.
fn history_of(value: &Value) -> Vec<RecentPlay> {
    use chrono::{Local, TimeZone};
    let today = Local::now().date_naive();
    let mut day = today;
    let mut out = Vec::new();
    for section in value.as_array().into_iter().flatten() {
        if let Some(d) = day_of(&http::str_at(section, "/day"), today) {
            day = d;
        }
        let Some(start) = day.and_hms_opt(0, 0, 0).and_then(|t| Local.from_local_datetime(&t).earliest()) else { continue };
        let at_ms = start.timestamp_millis().max(0) as u64;
        for track in tracks_of(section.get("videos").unwrap_or(&Value::Null)) {
            out.push(RecentPlay { track, at_ms, day_only: true });
        }
    }
    out
}

/// `s` as a JavaScript string literal.
fn js(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_default()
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
                        entry: None,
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
    /// Playlists through YouTube's own API in its page (the desktops): the
    /// mixes it suggests for anyone, the rest once signed in.
    /// The watch history (signed in, on the desktops), by day.
    fn recently_played(&self) -> Option<LocalFuture<Result<Vec<RecentPlay>, String>>> {
        if !webapp::available() || !untracked(|| super::status("youtube").signed_in) {
            return None;
        }
        Some(Box::pin(async move { Ok(history_of(&webapp::eval(&WEB, "window.__anyamp.history()").await?)) }))
    }
    fn playlist_caps(&self) -> PlaylistCaps {
        if !webapp::available() {
            return PlaylistCaps::default();
        }
        let signed_in = super::status("youtube").signed_in;
        PlaylistCaps { browse: true, create: signed_in, manage: signed_in, follow: signed_in, edit: signed_in }
    }
    fn my_playlists(&self) -> LocalFuture<Result<Vec<RemotePlaylist>, String>> {
        Box::pin(async move {
            if !untracked(|| super::status("youtube").signed_in) {
                return Ok(Vec::new());
            }
            Ok(super::playlists_of("youtube", &webapp::eval(&WEB, "window.__anyamp.playlists()").await?))
        })
    }
    fn suggested_playlists(&self) -> LocalFuture<Result<Vec<Shelf>, String>> {
        Box::pin(async move { Ok(super::shelves_of("youtube", &webapp::eval(&WEB, "window.__anyamp.suggested()").await?)) })
    }
    fn open_playlist(&self, id: String) -> LocalFuture<Result<(RemotePlaylist, Vec<Track>), String>> {
        Box::pin(async move {
            let answer = webapp::eval(&WEB, &format!("window.__anyamp.playlist({})", js(&id))).await?;
            let meta = answer.get("meta").and_then(|m| super::playlist_of("youtube", m)).ok_or_else(|| t!("playlists.not_found"))?;
            Ok((meta, tracks_of(answer.get("tracks").unwrap_or(&Value::Null))))
        })
    }
    fn create_playlist(&self, name: String) -> LocalFuture<Result<RemotePlaylist, String>> {
        Box::pin(async move {
            let answer = webapp::eval(&WEB, &format!("window.__anyamp.create({})", js(&name))).await?;
            super::playlist_of("youtube", &answer).ok_or_else(|| t!("playlists.not_found"))
        })
    }
    fn rename_playlist(&self, id: String, name: String) -> LocalFuture<Result<(), String>> {
        Box::pin(async move { webapp::eval(&WEB, &format!("window.__anyamp.rename({}, {})", js(&id), js(&name))).await.map(drop) })
    }
    fn delete_playlist(&self, id: String) -> LocalFuture<Result<(), String>> {
        Box::pin(async move { webapp::eval(&WEB, &format!("window.__anyamp.remove({})", js(&id))).await.map(drop) })
    }
    fn follow_playlist(&self, id: String, follow: bool) -> LocalFuture<Result<(), String>> {
        Box::pin(async move { webapp::eval(&WEB, &format!("window.__anyamp.follow({}, {follow})", js(&id))).await.map(drop) })
    }
    fn add_to_playlist(&self, id: String, tracks: Vec<Track>) -> LocalFuture<Result<(), String>> {
        Box::pin(async move {
            let ids: Vec<String> = tracks.into_iter().filter(|t| t.source == "youtube").map(|t| t.locator).collect();
            if ids.is_empty() {
                return Ok(());
            }
            webapp::eval(&WEB, &format!("window.__anyamp.addTo({}, {})", js(&id), serde_json::to_string(&ids).unwrap_or_default())).await.map(drop)
        })
    }
    fn remove_from_playlist(&self, id: String, tracks: Vec<Track>) -> LocalFuture<Result<(), String>> {
        Box::pin(async move {
            let ids: Vec<String> = tracks.into_iter().filter(|t| t.source == "youtube").map(|t| t.locator).collect();
            if ids.is_empty() {
                return Ok(());
            }
            webapp::eval(&WEB, &format!("window.__anyamp.removeFrom({}, {})", js(&id), serde_json::to_string(&ids).unwrap_or_default())).await.map(drop)
        })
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
                    // The page may hold another video than the one it was
                    // opened for (YouTube's autoplay): `restart` checks.
                    if webapp::current_url(&WEB) == url {
                        format!("window.__anyamp.restart({})", js(&track.locator))
                    } else {
                        webapp::navigate(&WEB, url);
                        return Ok(None);
                    }
                }
                RemoteCommand::Pause => "window.__anyamp.pause()".to_owned(),
                RemoteCommand::Resume => "window.__anyamp.play()".to_owned(),
                RemoteCommand::Seek(ms) => format!("window.__anyamp.seek({ms})"),
                RemoteCommand::Volume(v) => format!("window.__anyamp.volume({})", v.clamp(0.0, 1.0).powf(1.6)),
                RemoteCommand::Rate(x) => format!("window.__anyamp.rate({})", x.clamp(-8.0, 8.0)),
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
                        elsewhere: false,
                    }));
                }
            };
            webapp::eval(&WEB, &script).await?;
            Ok(None)
        })
    }
    fn embed_url(&self, track: &Track) -> Option<String> {
        #[cfg(target_arch = "wasm32")]
        let origin = crate::web::page_origin();
        #[cfg(not(target_arch = "wasm32"))]
        let origin: Option<String> = None;
        Some(super::embeds::youtube_url(&track.locator, origin.as_deref()))
    }
    /// Its embedded player plays any video, with no key (searching needs
    /// one on the web).
    fn can_play(&self) -> bool {
        true
    }
    fn embed_origin(&self) -> Option<&'static str> {
        (!webapp::available()).then_some(super::embeds::YOUTUBE_ORIGIN)
    }
    fn embed_messages(&self, command: super::EmbedCommand) -> (Vec<Value>, bool) {
        super::embeds::youtube_messages(command)
    }
    fn embed_report(&self, message: &Value) -> Option<super::EmbedReport> {
        super::embeds::youtube_report(message)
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
    fn reads_history_days() {
        use chrono::NaiveDate;
        let today = NaiveDate::from_ymd_opt(2026, 11, 15).unwrap(); // a Sunday
        let d = |m, d| NaiveDate::from_ymd_opt(2026, m, d);
        assert_eq!(day_of("Today", today), d(11, 15));
        assert_eq!(day_of("Yesterday", today), d(11, 14));
        assert_eq!(day_of("Wednesday", today), d(11, 11));
        assert_eq!(day_of("Nov 3", today), d(11, 3));
        assert_eq!(day_of("Dec 30", today), NaiveDate::from_ymd_opt(2025, 12, 30));
        assert_eq!(day_of("Mar 2, 2024", today), NaiveDate::from_ymd_opt(2024, 3, 2));
        assert_eq!(day_of("This week", today), None);
    }

    #[test]
    fn unescapes_titles() {
        assert_eq!(unescape("Tom &amp; Jerry &#39;live&#39;"), "Tom & Jerry 'live'");
    }
}
