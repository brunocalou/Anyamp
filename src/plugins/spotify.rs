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
    AuthKind, ConfigField, Engine, LocalFuture, PlaylistCaps, Plugin, RemoteCommand, RemoteState, http, oauth,
};
use crate::{
    model::{RecentPlay, RemotePlaylist, Shelf, Track},
    ui::icons::Icon,
};

pub struct Spotify;

/// Spotify's web player, hosted hidden.
pub static WEB: super::webapp::App = super::webapp::App {
    id: "spotify",
    name: "Spotify",
    home: "https://open.spotify.com/",
    sign_in: "https://accounts.spotify.com/login?continue=https%3A%2F%2Fopen.spotify.com%2F",
    done_prefix: "https://open.spotify.com",
    signed_in: None,
    boot: BOOT,
    sign_out: "https://www.spotify.com/logout/",
};

/// In the web player's page: keeps the session's access token (from the
/// player's own requests) and its device id (from its registration), and
/// calls the Web API with them.
const BOOT: &str = r#"
(function () {
  if (window.__anyamp) return;
  const st = { token: null, device: null, gql: null, seen: {}, hashes: null, medias: new Set() };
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
      // The page's own GraphQL calls: where they go and with which
      // headers (its session), to make the same calls ([`gql`]).
      if (/pathfinder\/v\d+\/query/.test(url) && h && !st.mine) {
        const plain = {};
        if (typeof Headers !== 'undefined' && h instanceof Headers) h.forEach((v, k) => { plain[k] = v; });
        else if (Array.isArray(h)) for (const [k, v] of h) plain[String(k).toLowerCase()] = v;
        else for (const k in h) plain[k.toLowerCase()] = h[k];
        if (plain.authorization) st.gql = { url: url.split('?')[0], headers: plain };
        const body = init && typeof init.body === 'string' ? JSON.parse(init.body) : null;
        if (body && body.operationName) st.seen[body.operationName] = body.variables;
      }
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
  // The image of `sources` closest above `min` pixels wide.
  const cover = (sources, min) => {
    const s = (sources || []).slice().sort((a, b) => (a.width || 0) - (b.width || 0));
    return (s.find(x => (x.width || 0) >= min) || s[s.length - 1] || {}).url || null;
  };
  // A GraphQL `Track` as Anyamp reads it.
  const trackOf = (o) => {
    if (!o || o.__typename !== 'Track' || typeof o.uri !== 'string' || !o.name) return null;
    const artists = ((o.artists || {}).items || []).map(a => a && a.profile && a.profile.name).filter(Boolean).join(', ');
    const album = o.albumOfTrack || {};
    const ms = (o.duration && o.duration.totalMilliseconds) || (o.trackDuration && o.trackDuration.totalMilliseconds) || null;
    return { uri: o.uri, id: o.uri.split(':').pop(), name: o.name, artists, album: album.name || '', cover: cover((album.coverArt || {}).sources, 200), ms };
  };
  const collect = (root) => {
    const out = [], seen = new Set();
    const walk = (o, depth) => {
      if (!o || typeof o !== 'object' || depth > 40) return;
      if (o.__typename === 'Track' && typeof o.uri === 'string' && !seen.has(o.uri)) {
        const t = trackOf(o);
        if (t) { seen.add(o.uri); out.push(t); }
      }
      for (const k in o) walk(o[k], depth + 1);
    };
    walk(root, 0);
    return out;
  };
  // Descriptions come as HTML (links to other playlists).
  const plain = (s) => String(s || '').replace(/<[^>]+>/g, '').replace(/&amp;/g, '&').replace(/&#x27;|&#39;/g, "'").replace(/&quot;/g, '"').replace(/&lt;/g, '<').replace(/&gt;/g, '>');
  // A GraphQL `Playlist` (or the Liked Songs pseudo playlist) as Anyamp
  // reads it.
  const listOf = (d) => {
    if (!d) return null;
    if (d.__typename === 'PseudoPlaylist' && d.uri === 'spotify:collection:tracks') {
      return { id: d.uri, name: d.name || 'Liked Songs', description: '', owner: '', cover: cover(d.image && d.image.sources, 300), count: d.count || null, editable: false, owned: true, fixed: true };
    }
    if (d.__typename !== 'Playlist' || !d.uri) return null;
    const caps = d.currentUserCapabilities || {};
    const image = (d.images && d.images.items && d.images.items[0]) || {};
    const owner = d.ownerV2 && d.ownerV2.data;
    return {
      id: d.uri, name: d.name || '', description: plain(d.description), owner: (owner && owner.name) || '',
      cover: cover(image.sources, 300), count: (d.content && d.content.totalCount) || null,
      editable: !!caps.canEditItems, owned: !!(caps.canEditMetadata || caps.canEditItems),
    };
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
  // The playing track, as the page tells the system (title and artist):
  // the player bar no longer links to the track itself.
  const playingNow = () => {
    const m = navigator.mediaSession && navigator.mediaSession.metadata;
    return m && m.title ? m.title + '\u0001' + (m.artist || '') : null;
  };
  // The page is the account's player, not only this one's: when another of
  // its devices plays (Spotify Connect: a phone, a speaker), the player bar
  // shows that device's track and its buttons are that device's. This player
  // itself plays when one of its own media elements does (all of them, as
  // the page plays through them; none known yet: taken as playing here).
  // Not the page's silent looping video, which is no one's sound.
  const local = () => {
    let known = false;
    for (const m of st.medias) {
      if (m.loop) continue;
      known = true;
      if (!m.paused && !m.ended) return true;
    }
    return !known;
  };
  // Another device plays: the bar says something plays and nothing does
  // here, for a while (the bar says so a little before this player's own
  // sound starts). That device is left alone: nothing below presses its
  // buttons.
  const away = () => {
    const b = btn('control-button-playpause');
    if (!b || !isPause(label(b)) || local()) { st.awaySince = null; return false; }
    if (!st.awaySince) st.awaySince = Date.now();
    return Date.now() - st.awaySince > 2500;
  };
  // Silences this player (and gives its sound back) without a press.
  const hush = (on) => {
    for (const m of st.medias) {
      if (on && !m.muted) { m.muted = true; m.__anyampHush = true; }
      else if (!on && m.__anyampHush) { m.muted = false; m.__anyampHush = false; }
    }
  };
  // Spotify plays on after a track (its queue, autoplay); Anyamp's queue
  // decides what is next. Once the asked-for track plays, any other one
  // this player plays is silenced at once, paused within a moment and
  // reported as the end. A moment, because the bar names another track too
  // when another device takes the playback over, just before this player
  // stops: that one is the other device's, and pausing it would pause there.
  const guard = () => {
    away();
    if (!st.actual || st.moved) return;
    const here = local();
    if (st.suspect) {
      if (!here) { st.suspect = null; hush(false); return; }
      if (Date.now() - st.suspect < 350) return;
      st.suspect = null;
      st.moved = true;
      const b = btn('control-button-playpause');
      if (b && isPause(label(b))) b.click();
      return;
    }
    const current = playingNow();
    // The player bar changes first: another length, or the clock back at
    // the start right after the end (not after a seek).
    const pos = clock((btn('playback-position') || {}).textContent);
    const dur = clock((btn('playback-duration') || {}).textContent);
    const wrapped = st.lastPos != null && st.actualDur && st.lastPos >= st.actualDur - 4000 && pos != null && pos < 2500 && Date.now() - (st.seekAt || 0) > 1500;
    st.lastPos = here ? pos : null;
    if (here && ((current && current !== st.actual) || (dur && st.actualDur && dur !== st.actualDur) || wrapped)) {
      st.suspect = Date.now();
      hush(true);
    }
  };
  setInterval(guard, 300);
  // And at once, when the page names the next track to the system.
  try {
    const d = Object.getOwnPropertyDescriptor(MediaSession.prototype, 'metadata');
    if (d && d.set) Object.defineProperty(MediaSession.prototype, 'metadata', {
      configurable: true, enumerable: d.enumerable, get: d.get,
      set(v) { d.set.call(this, v); guard(); },
    });
  } catch (e) {}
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
  // The asked-for track stops itself at its end, before Spotify can start
  // anything after it (its queue, autoplay): a moment before the media's
  // end it pauses, and that is the end Anyamp's queue goes on from. (Only
  // when the media is that one track: its length is the track's.)
  const nearEnd = (m) => {
    if (!st.actual || st.moved || m !== st.media || m.paused) return;
    const d = m.duration;
    if (!isFinite(d) || !st.actualDur || Math.abs(d * 1000 - st.actualDur) > 2500) return;
    if (d - m.currentTime > 0.35 || Date.now() - (st.seekAt || 0) < 1500) return;
    st.moved = true;
    m.pause();
    const b = btn('control-button-playpause');
    if (b && isPause(label(b))) b.click();
  };
  // The player's media element (often outside the page), for the deck and
  // the end.
  const mplay = HTMLMediaElement.prototype.play;
  HTMLMediaElement.prototype.play = function () {
    st.media = this;
    st.medias.add(this);
    if (!this.__anyampEnd) {
      this.__anyampEnd = true;
      this.addEventListener('timeupdate', () => nearEnd(this));
    }
    return mplay.apply(this, arguments);
  };
  const sleep = (ms) => new Promise(r => setTimeout(r, ms));
  const until = async (f, ms) => { const end = Date.now() + ms; while (Date.now() < end) { const v = f(); if (v) return v; await sleep(250); } return null; };
  window.__anyamp = {
    st,
    // The web player's GraphQL operations by name: their persisted-query
    // hashes, read from its own scripts (they change with its releases).
    async hashes() {
      if (st.hashes) return st.hashes;
      const found = {};
      const re = /"([A-Za-z0-9_]+)","(?:query|mutation)","([0-9a-f]{64})"/g;
      for (const s of document.scripts) {
        if (!s.src) continue;
        try { const t = await (await f.call(window, s.src)).text(); let m; while ((m = re.exec(t))) found[m[1]] = m[2]; } catch (e) {}
      }
      if (Object.keys(found).length) st.hashes = found;
      return found;
    },
    // Runs one of them with the page's session.
    async gql(op, variables) {
      const hash = (await this.hashes())[op];
      if (!hash) throw new Error('Spotify changed (' + op + ')');
      const c = await until(() => st.gql, 20000);
      if (!c) throw new Error('Spotify is not ready');
      st.mine = true;
      let r;
      try {
        r = await f.call(window, c.url, {
          method: 'POST',
          headers: Object.assign({}, c.headers, { 'content-type': 'application/json;charset=UTF-8' }),
          body: JSON.stringify({ variables, operationName: op, extensions: { persistedQuery: { version: 1, sha256Hash: hash } } }),
        });
      } finally { st.mine = false; }
      const j = await r.json().catch(() => null);
      if (r.status === 401) st.gql = null;
      if (!r.ok) throw new Error('Spotify (' + r.status + ')');
      if (j && j.errors && j.errors.length && !j.data) throw new Error(j.errors[0].message);
      return j;
    },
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
    // What the user played lately: the Web API's recently played (each
    // track, with its time) when it answers; it is often throttled for the
    // web player's session, and then Spotify's own list of what was played
    // (each playlist, album or artist, with the last track played there and
    // when), the tracks read with the page's own query.
    async recent() {
      const r = await this.api('GET', '/me/player/recently-played?limit=50');
      if (r.status === 200 && r.body && r.body.items) return { api: r.body };
      let user = null;
      try { const m = JSON.stringify(await this.gql('profileAttributes', st.seen.profileAttributes || {})).match(/"username":"([^"]+)"/); if (m) user = m[1]; } catch (e) {}
      if (!user) user = Object.keys(localStorage).map(k => k.split(':')).filter(p => p.length === 2 && p[0] !== 'anonymous' && p[1] === 'queue-view').map(p => p[0])[0] || null;
      if (!user) throw new Error('Spotify did not say who is signed in');
      const c = await until(() => st.gql, 20000);
      if (!c) throw new Error('Spotify is not ready');
      const headers = Object.assign({}, c.headers);
      delete headers['content-type'];
      st.mine = true;
      let res;
      try {
        res = await f.call(window, 'https://spclient.wg.spotify.com/recently-played/v3/user/' + encodeURIComponent(user) + '/recently-played?format=json&offset=0&limit=50&filter=default%2Ctrack&market=from_token', { headers });
      } finally { st.mine = false; }
      if (!res.ok) throw new Error('Spotify (' + res.status + ')');
      const played = (((await res.json()) || {}).playContexts || [])
        .map(p => ({ uri: /^spotify:track:/.test(p.uri || '') ? p.uri : p.lastPlayedTrackUri, at: p.lastPlayedTime }))
        .filter(p => p.uri && p.at);
      const uris = [...new Set(played.map(p => p.uri))], meta = {};
      for (let i = 0; i < uris.length; i += 50) {
        for (const t of collect(await this.gql('fetchEntitiesForRecentlyPlayed', { uris: uris.slice(i, i + 50) }))) meta[t.uri] = t;
      }
      return { plays: played.filter(p => meta[p.uri]).map(p => Object.assign({ at: p.at }, meta[p.uri])) };
    },
    // Every liked song, page by page (the Liked Songs page, if Spotify
    // changed its query).
    async liked() {
      try {
        const out = [];
        for (let offset = 0; offset < 5000; offset += 50) {
          const j = await this.gql('fetchLibraryTracks', { offset, limit: 50 });
          const page = j && j.data && j.data.me && j.data.me.library && j.data.me.library.tracks;
          const items = (page && page.items) || [];
          for (const it of items) { const t = trackOf(it.track && it.track.data); if (t) out.push(t); }
          if (items.length < 50 || (page.totalCount && offset + 50 >= page.totalCount)) break;
        }
        return out;
      } catch (e) {
        return fromPage('/collection/tracks');
      }
    },
    // The playlists in the user's library (folders flattened), with Liked
    // Songs first.
    async playlists() {
      const out = [];
      for (let offset = 0; offset < 1000; offset += 50) {
        const j = await this.gql('libraryV3', { filters: ['Playlists'], order: null, textFilter: '', features: ['LIKED_SONGS', 'YOUR_EPISODES'], limit: 50, offset, flatten: true, expandedFolders: [], folderUri: null, includeFoldersWhenFlattening: false });
        const lib = j && j.data && j.data.me && j.data.me.libraryV3;
        const items = (lib && lib.items) || [];
        for (const it of items) { const p = listOf(it.item && it.item.data); if (p) out.push(p); }
        if (items.length < 50 || offset + 50 >= (lib.totalCount || 0)) break;
      }
      return out;
    },
    // The home page's rows of playlists: the titled ones, then the rest
    // together (untitled).
    async suggested() {
      const spt = (document.cookie.match(/(?:^|; )sp_t=([^;]+)/) || [])[1] || '';
      const seen = st.seen.home || {};
      const j = await this.gql('home', {
        timeZone: Intl.DateTimeFormat().resolvedOptions().timeZone, sp_t: seen.sp_t || spt, facet: '', sectionItemsLimit: 20,
        homeEndUserIntegration: seen.homeEndUserIntegration || 'INTEGRATION_WEB_PLAYER', includeEpisodeContentRatingsV2: false, includeHomeChapterVideoCards: false,
      });
      const sections = (((j.data || {}).home || {}).sectionContainer || {}).sections;
      const out = [], more = [], taken = new Set();
      for (const s of (sections && sections.items) || []) {
        const title = (s.data && s.data.title && (s.data.title.transformedLabel || s.data.title.text)) || '';
        const lists = ((s.sectionItems && s.sectionItems.items) || [])
          .map(i => listOf(i.content && i.content.data))
          .filter(p => p && p.id !== 'spotify:collection:tracks' && !taken.has(p.id));
        if (!lists.length) continue;
        lists.forEach(p => taken.add(p.id));
        if (title && s.data.__typename === 'HomeGenericSectionData') out.push({ title, playlists: lists });
        else more.push(...lists);
      }
      if (more.length) out.push({ title: '', playlists: more });
      return out;
    },
    // A playlist and its tracks (each with its entry's uid).
    async playlist(uri) {
      if (uri === 'spotify:collection:tracks') {
        const tracks = await this.liked();
        return { meta: { id: uri, name: 'Liked Songs', description: '', owner: '', cover: 'https://misc.scdn.co/liked-songs/liked-songs-640.png', count: tracks.length, editable: false, owned: true, saved: true, fixed: true }, tracks };
      }
      let meta = null;
      const tracks = [];
      for (let offset = 0; offset < 5000; offset += 100) {
        const j = await this.gql('fetchPlaylist', { uri, offset, limit: 100, enableWatchFeedEntrypoint: false });
        const p = j && j.data && j.data.playlistV2;
        if (!p || p.__typename !== 'Playlist') throw new Error((p && p.message) || 'Spotify could not open this playlist');
        if (!meta) { meta = listOf(p); meta.saved = p.following === true; }
        const items = (p.content && p.content.items) || [];
        for (const it of items) {
          const t = trackOf(it.itemV2 && it.itemV2.data);
          if (t) { t.uid = it.uid; tracks.push(t); }
        }
        if (items.length < 100 || offset + 100 >= ((p.content && p.content.totalCount) || 0)) break;
      }
      return { meta, tracks };
    },
    // A mutation: its answer names an error type when it failed.
    async mutate(op, variables) {
      const j = await this.gql(op, variables);
      const r = j && j.data && Object.values(j.data)[0];
      if (r && r.message && !/Payload|Success/.test(r.__typename || '')) throw new Error(r.message);
      return true;
    },
    addTo(uri, uris) { return this.mutate('addToPlaylist', { playlistUri: uri, playlistItemUris: uris, newPosition: { moveType: 'BOTTOM_OF_PLAYLIST', fromUid: null } }); },
    removeFrom(uri, uids) { return this.mutate('removeFromPlaylist', { playlistUri: uri, uids }); },
    follow(uri, on) { return this.mutate(on ? 'addToLibrary' : 'removeFromLibrary', { libraryItemUris: [uri] }); },
    // Spotify's own ways of playing past a track (Autoplay, Crossfade,
    // Automix) off, in its settings, once a session: Anyamp's queue decides
    // what follows, without a fade into something else.
    async settle() {
      st.settled = true;
      go('/preferences');
      const ready = await until(() => document.querySelector('input[id^="desktop.settings"], input[id^="settings."]'), 8000);
      if (!ready) return 0;
      // The playback section can come a moment after the rest.
      await sleep(1200);
      const off = /autoplay|auto-play|crossfade|automix|reprodu[cç][aã]o autom[aá]tica|reproducci[oó]n autom[aá]tica|transi[cç][aã]o|mixagem autom/i;
      let n = 0;
      for (const input of document.querySelectorAll('input[type="checkbox"]')) {
        if (/^ot-|^chkbox|^select-all/.test(input.id) || !input.checked) continue;
        const row = ((input.closest('div[class]') || {}).parentElement || {}).innerText || '';
        if (off.test(input.id) || (row.length < 200 && off.test(row))) {
          input.click();
          n++;
          await sleep(250);
        }
      }
      return n;
    },
    // Plays track `id` (titled `title`): true once it plays, false when the
    // page has no player yet, 'stale' when the press did not start it (the
    // page kept showing the last track's page: its button then plays that
    // one again, or nothing), for the caller to load the page afresh.
    async play(id, title) {
      if (!st.settled) { try { await this.settle(); } catch (e) {} }
      st.expect = id;
      st.actual = null;
      st.moved = false;
      st.suspect = null;
      st.posHere = 0;
      st.durHere = null;
      hush(false);
      const start = playingNow();
      go('/track/' + id);
      const since = Date.now();
      const b = await until(() => document.querySelector('[data-testid="action-bar-row"] [data-testid="play-button"]') && location.pathname === '/track/' + id ? document.querySelector('[data-testid="action-bar-row"] [data-testid="play-button"]') : null, 15000);
      if (!b) return false;
      await sleep(400);
      const before = playingNow();
      if (!isPause(label(b))) b.click();
      // It plays: the page names another track than before the press (or
      // this one, by its title), and its button says pause.
      const want = String(title || '').trim().toLowerCase();
      const named = (now) => { const t = String(now || '').split('\u0001')[0].trim().toLowerCase(); return !!want && !!t && (t === want || t.startsWith(want) || want.startsWith(t)); };
      const started = await until(() => {
        const now = playingNow(), p = btn('control-button-playpause');
        return !!now && !!p && isPause(label(p)) && (named(now) || (now !== before && now !== start));
      }, 8000);
      if (!started) return 'stale';
      this.claim().catch(() => {});
      // What plays once it started (a relinked track has its own title):
      // the first track the page names after the press (the same one, when
      // it was already playing).
      (async () => {
        await until(() => playingNow() && playingNow() !== before, 8000);
        await sleep(300);
        if (st.expect === id) {
          st.lastPos = null;
          st.actualDur = null;
          st.actual = playingNow();
          // Its length once the bar surely shows it.
          await sleep(1500);
          if (st.expect === id && !st.moved) st.actualDur = clock((btn('playback-duration') || {}).textContent);
        }
      })();
      return Date.now() - since;
    },
    // The press played on the account's active device, which can be another
    // one (the button is that device's while it is the active one): the
    // playback is brought to this player.
    async claim() {
      if (await until(local, 4000)) return true;
      const b = btn('control-button-playpause');
      if (!b || !isPause(label(b))) return false;
      const id = await this.device();
      if (!id) return false;
      await this.api('PUT', '/me/player', { device_ids: [id], play: true });
      return !!(await until(local, 5000));
    },
    // Pausing presses the button only while this player is the one that
    // plays: when another device does, the press would pause that device.
    toggle(want) {
      const b = btn('control-button-playpause');
      if (!b) return false;
      const on = isPause(label(b));
      if (want) { hush(false); if (!on) b.click(); }
      else if (on && !away()) b.click();
      return true;
    },
    // The DJ deck: the track's speed, its pitch with it; held still, it
    // pauses (the page's own button, so the player keeps up).
    rate(x) {
      const m = st.media || document.querySelector('video, audio');
      if (!m) return false;
      m.preservesPitch = false;
      if (x < 0.07) { if (!m.paused) { st.held = true; this.toggle(false); } }
      else {
        m.playbackRate = Math.min(4, Math.max(0.0625, x));
        if (st.held) { st.held = false; this.toggle(true); }
      }
      return true;
    },
    seek(ms) { st.seekAt = Date.now(); const bar = btn('playback-progressbar'); const input = bar && bar.querySelector('input[type="range"]'); if (!input) return false; return setRange(input, ms); },
    volume(x) { const bar = btn('volume-bar'); const input = bar && bar.querySelector('input[type="range"]'); if (!input) return false; const max = parseFloat(input.max || '1'); return setRange(input, x * max); },
    state() {
      const b = btn('control-button-playpause');
      guard();
      // What plays on another device is not this player's (`elsewhere`).
      const elsewhere = away();
      const playing = !!b && isPause(label(b)) && !elsewhere;
      const moved = !!st.moved;
      if (moved && playing && local()) b.click();
      // The bar's clock is this player's while nothing says another device
      // plays; from then on, where this player was.
      if (!st.awaySince) {
        st.posHere = clock((btn('playback-position') || {}).textContent) || 0;
        st.durHere = clock((btn('playback-duration') || {}).textContent);
      }
      return { ready: !!b, playing: playing && !moved, pos: st.posHere || 0, dur: st.durHere, ended: moved, elsewhere };
    },
    account() { const a = btn('user-widget-link'); return label(a) || null; },
    signedIn() { return !document.querySelector('[data-testid="login-button"]') && !!document.querySelector('[data-testid="user-widget-link"], [data-testid="user-widget-avatar"], button[data-testid="user-widget-link"]'); },
  };
})();
"#;

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
const API: &str = "https://api.spotify.com/v1";
const SCOPES: &str = "user-read-private user-library-read user-read-playback-state \
    user-modify-playback-state user-read-currently-playing playlist-read-private user-read-recently-played";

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
        entry: None,
    })
}

/// The plays of a recently-played answer (`items: [{ track, played_at }]`),
/// newest first.
fn recent_of(value: &Value) -> Vec<RecentPlay> {
    value
        .get("items")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let track = track_of(item.get("track")?)?;
            let at = chrono::DateTime::parse_from_rfc3339(item.get("played_at")?.as_str()?).ok()?;
            Some(RecentPlay { track, at_ms: at.timestamp_millis().max(0) as u64, day_only: false })
        })
        .collect()
}

/// `s` as a JavaScript string literal.
fn json_str(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_default()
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
                entry: v.get("uid").and_then(Value::as_str).map(str::to_owned),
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
            let call = format!("window.__anyamp.play({}, {})", json_str(&id), json_str(&track.title));
            let mut started = eval(&WEB, &call).await?;
            // The page stopped following its own navigation (it does after
            // hours open): the track's page loaded afresh, and once more.
            if started.as_str() == Some("stale") {
                log::warn!("spotify: the web player did not start {id}; loading its page afresh");
                let url = format!("https://open.spotify.com/track/{id}");
                if super::webapp::current_url(&WEB) == url {
                    super::webapp::reload(&WEB);
                } else {
                    super::webapp::navigate(&WEB, url);
                }
                started = eval(&WEB, &call).await?;
            }
            return match started {
                Value::Bool(false) => Err(t!("spotify.no_web_player")),
                Value::String(s) if s == "stale" => Err(t!("spotify.not_started")),
                _ => Ok(None),
            };
        }
        RemoteCommand::Pause => "window.__anyamp.toggle(false)".to_owned(),
        RemoteCommand::Resume => "window.__anyamp.toggle(true)".to_owned(),
        RemoteCommand::Seek(ms) => format!("window.__anyamp.seek({ms})"),
        RemoteCommand::Volume(v) => format!("window.__anyamp.volume({})", v.clamp(0.0, 1.0)),
        RemoteCommand::Rate(x) => format!("window.__anyamp.rate({})", x.clamp(-8.0, 8.0)),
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
                elsewhere: state.get("elsewhere").and_then(Value::as_bool).unwrap_or(false),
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
    /// The desktops drive its hidden web player; the web, Spotify Connect
    /// once signed in, else its embedded player (tracks from pasted links).
    fn engine(&self) -> Engine {
        if super::webapp::available() || super::status("spotify").signed_in { Engine::Remote } else { Engine::Embed }
    }
    fn can_play(&self) -> bool {
        self.engine() == Engine::Embed || self.ready()
    }
    fn embed_url(&self, track: &Track) -> Option<String> {
        super::embeds::spotify_url(&track.locator)
    }
    fn embed_origin(&self) -> Option<&'static str> {
        (self.engine() == Engine::Embed).then_some(super::embeds::SPOTIFY_ORIGIN)
    }
    fn embed_messages(&self, command: super::EmbedCommand) -> (Vec<Value>, bool) {
        super::embeds::spotify_messages(command)
    }
    fn embed_report(&self, message: &Value) -> Option<super::EmbedReport> {
        super::embeds::spotify_report(message)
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
    /// The Web API's recently played (the last 50 tracks, with the time
    /// each was played), with OAuth; through the web player's session,
    /// that or Spotify's own list (`recent` in its page).
    fn recently_played(&self) -> Option<LocalFuture<Result<Vec<RecentPlay>, String>>> {
        Some(Box::pin(async move {
            if super::webapp::available() {
                let answer = super::webapp::eval(&WEB, "window.__anyamp.recent()").await?;
                if let Some(api) = answer.get("api") {
                    return Ok(recent_of(api));
                }
                return Ok(answer
                    .get("plays")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|p| {
                        let track = page_tracks(&Value::Array(vec![p.clone()])).pop()?;
                        Some(RecentPlay { track, at_ms: p.get("at")?.as_u64()?, day_only: false })
                    })
                    .collect());
            }
            let value = request("GET", "/me/player/recently-played?limit=50", None).await?;
            Ok(recent_of(&value))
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
    /// Playlists go through the web player's own queries (the desktops).
    fn playlist_caps(&self) -> PlaylistCaps {
        if super::webapp::available() {
            PlaylistCaps { browse: true, follow: true, edit: true, ..PlaylistCaps::default() }
        } else {
            PlaylistCaps::default()
        }
    }
    fn my_playlists(&self) -> LocalFuture<Result<Vec<RemotePlaylist>, String>> {
        Box::pin(async move { Ok(super::playlists_of("spotify", &super::webapp::eval(&WEB, "window.__anyamp.playlists()").await?)) })
    }
    fn suggested_playlists(&self) -> LocalFuture<Result<Vec<Shelf>, String>> {
        Box::pin(async move { Ok(super::shelves_of("spotify", &super::webapp::eval(&WEB, "window.__anyamp.suggested()").await?)) })
    }
    fn open_playlist(&self, id: String) -> LocalFuture<Result<(RemotePlaylist, Vec<Track>), String>> {
        Box::pin(async move {
            let script = format!("window.__anyamp.playlist({})", json_str(&id));
            let answer = super::webapp::eval(&WEB, &script).await?;
            let meta = answer.get("meta").and_then(|m| super::playlist_of("spotify", m)).ok_or_else(|| t!("playlists.not_found"))?;
            Ok((meta, page_tracks(answer.get("tracks").unwrap_or(&Value::Null))))
        })
    }
    fn follow_playlist(&self, id: String, follow: bool) -> LocalFuture<Result<(), String>> {
        Box::pin(async move {
            super::webapp::eval(&WEB, &format!("window.__anyamp.follow({}, {follow})", json_str(&id))).await?;
            Ok(())
        })
    }
    fn add_to_playlist(&self, id: String, tracks: Vec<Track>) -> LocalFuture<Result<(), String>> {
        Box::pin(async move {
            let uris: Vec<String> = tracks.into_iter().filter(|t| t.source == "spotify").map(|t| t.locator).collect();
            if uris.is_empty() {
                return Ok(());
            }
            let script = format!("window.__anyamp.addTo({}, {})", json_str(&id), serde_json::to_string(&uris).unwrap_or_default());
            super::webapp::eval(&WEB, &script).await?;
            Ok(())
        })
    }
    fn remove_from_playlist(&self, id: String, tracks: Vec<Track>) -> LocalFuture<Result<(), String>> {
        Box::pin(async move {
            let uids: Vec<String> = tracks.into_iter().filter_map(|t| t.entry).collect();
            if uids.is_empty() {
                return Ok(());
            }
            let script = format!("window.__anyamp.removeFrom({}, {})", json_str(&id), serde_json::to_string(&uids).unwrap_or_default());
            super::webapp::eval(&WEB, &script).await?;
            Ok(())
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
                // Spotify Connect has no speed.
                RemoteCommand::Rate(_) => {}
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
                        elsewhere: false,
                    }));
                }
            }
            Ok(None)
        })
    }
}
