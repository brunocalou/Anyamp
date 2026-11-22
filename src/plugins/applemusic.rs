//! Apple Music. On the desktops Apple Music's web player runs hidden in the
//! app ([`super::webapp`]) and Anyamp uses the MusicKit instance it runs on:
//! the catalog's search and charts with no account; signed in on Apple's
//! own page (with a subscription), the user's library, their playlists and
//! the songs played whole by MusicKit in that page. Not signed in, a song
//! plays Apple's 30-second preview. A web page cannot host another site's,
//! so on the web Apple Music is not available.

use nsh_core::prelude::*;
use serde_json::Value;

use super::{AuthKind, Engine, LocalFuture, PlaylistCaps, Plugin, RemoteCommand, RemoteState, http, webapp};
use crate::{
    model::{RemotePlaylist, Shelf, Track},
    ui::icons::Icon,
};

pub struct AppleMusic;

const ID: &str = "applemusic";

/// Apple Music's web player, hosted hidden.
pub static WEB: webapp::App = webapp::App {
    id: ID,
    name: "Apple Music",
    home: "https://music.apple.com/",
    sign_in: "https://music.apple.com/login",
    done_prefix: "https://music.apple.com",
    // MusicKit keeps the session in the page's storage, written a moment after
    // the sign-in ends.
    signed_in: Some("window.MusicKit && MusicKit.getInstance && MusicKit.getInstance()?.isAuthorized"),
    boot: BOOT,
    // Signing out is MusicKit's (`signOut` below); the page then loads afresh.
    sign_out: "https://music.apple.com/",
};

/// In Apple Music's page: its MusicKit instance (the catalog and library
/// API, the player), and an audio element of Anyamp's own for previews.
const BOOT: &str = r#"
(function () {
  if (window.__anyamp) return;
  const st = { audio: null, media: null, mode: null, expect: null, ended: false, held: false, hooked: false };
  const sleep = (ms) => new Promise(r => setTimeout(r, ms));
  const until = async (fn, ms) => { const end = Date.now() + ms; while (Date.now() < end) { const v = fn(); if (v) return v; await sleep(250); } return null; };
  // MusicKit's own media element, for the deck's speed.
  const mplay = HTMLMediaElement.prototype.play;
  HTMLMediaElement.prototype.play = function () { if (this !== st.audio) st.media = this; return mplay.apply(this, arguments); };
  const kit = async () => {
    const mk = await until(() => { try { return window.MusicKit && MusicKit.getInstance && MusicKit.getInstance(); } catch (e) { return null; } }, 20000);
    if (!mk) throw new Error('Apple Music is not ready');
    if (!st.hooked && mk.addEventListener) {
      st.hooked = true;
      try { mk.addEventListener('playbackStateDidChange', (e) => { if (e && (e.state === 5 || e.state === 10)) st.ended = true; }); } catch (e) {}
    }
    return mk;
  };
  const sf = (mk) => mk.storefrontId || mk.storefrontCountryCode || 'us';
  // A call to the API MusicKit signs (a path with or without its query).
  const api = async (path, params) => {
    const mk = await kit();
    const [p, q] = String(path).split('?');
    const all = {};
    new URLSearchParams(q || '').forEach((v, k) => { all[k] = v; });
    const r = await mk.api.music(p, Object.assign(all, params || {}));
    return r && r.data;
  };
  // Every page of a list (its `next`), up to `max` items.
  const pages = async (path, params, max) => {
    const out = [];
    let next = path;
    while (next && out.length < max) {
      const j = await api(next, params);
      out.push(...((j && j.data) || []));
      next = j && j.next;
    }
    return out;
  };
  // Names can come with HTML entities (`&amp;`).
  const plain = (s) => String(s || '').replace(/&amp;/g, '&').replace(/&#x27;|&#39;/g, "'").replace(/&quot;/g, '"').replace(/&lt;/g, '<').replace(/&gt;/g, '>');
  const art = (a, n) => (a && a.url ? String(a.url).replace('{w}', n).replace('{h}', n).replace('{f}', 'jpg') : null);
  // A song (from the catalog or the library) as Anyamp reads it.
  const songOf = (s) => {
    if (!s || !s.attributes || !/^(songs|library-songs)$/.test(s.type)) return null;
    const a = s.attributes, pp = a.playParams || {};
    return { id: pp.catalogId || s.id, name: plain(a.name), artists: plain(a.artistName), album: plain(a.albumName), cover: art(a.artwork, 300), ms: a.durationInMillis || null };
  };
  const listOf = (p) => {
    if (!p || !/playlists$/.test(p.type || '')) return null;
    const a = p.attributes || {};
    const d = a.description || {};
    return {
      id: p.id, name: plain(a.name), description: plain(d.standard || d.short).replace(/<[^>]+>/g, ''), owner: plain(a.curatorName),
      cover: art(a.artwork, 300), count: a.trackCount || null, editable: false,
      owned: p.type === 'library-playlists' && !!a.canEdit,
    };
  };
  const audio = () => {
    if (st.audio) return st.audio;
    const a = new Audio();
    a.preload = 'auto';
    a.addEventListener('ended', () => { if (st.mode === 'preview') st.ended = true; });
    st.audio = a;
    return a;
  };
  // MusicKit plays what it was asked, or moved past it.
  const moved = (mk) => {
    const it = mk.nowPlayingItem;
    if (!it || !st.expect) return false;
    const pp = (it.attributes && it.attributes.playParams) || {};
    return ![it.id, it.songId, pp.id, pp.catalogId].map(x => x && String(x)).includes(st.expect);
  };
  window.__anyamp = {
    st,
    async signedIn() { return !!(await kit()).isAuthorized; },
    async search(q) {
      const mk = await kit();
      const out = [];
      let next = '/v1/catalog/' + sf(mk) + '/search';
      for (let i = 0; i < 2 && next; i++) {
        const j = await api(next, { term: q, types: 'songs', limit: 25 });
        const s = j && j.results && j.results.songs;
        out.push(...((s && s.data) || []));
        next = s && s.next;
      }
      return out.map(songOf).filter(Boolean);
    },
    // The songs in the user's library.
    async liked() {
      if (!(await kit()).isAuthorized) return [];
      return (await pages('/v1/me/library/songs', { limit: 100 }, 5000)).map(songOf).filter(Boolean);
    },
    async playlists() {
      if (!(await kit()).isAuthorized) return [];
      return (await pages('/v1/me/library/playlists', { limit: 100 }, 1000)).map(listOf).filter(Boolean);
    },
    // For the user, signed in; and the charts' playlists, for anyone.
    async suggested() {
      const mk = await kit();
      const out = [];
      if (mk.isAuthorized) {
        try {
          for (const r of ((await api('/v1/me/recommendations', { limit: 10 })) || {}).data || []) {
            const t = r.attributes && r.attributes.title;
            const lists = ((r.relationships && r.relationships.contents && r.relationships.contents.data) || []).map(listOf).filter(Boolean);
            if (lists.length) out.push({ title: (t && t.stringForDisplay) || '', playlists: lists });
          }
        } catch (e) {}
      }
      const c = await api('/v1/catalog/' + sf(mk) + '/charts', { types: 'playlists', limit: 24 });
      for (const ch of (c && c.results && c.results.playlists) || []) {
        const lists = (ch.data || []).map(listOf).filter(Boolean);
        if (lists.length) out.push({ title: ch.name || '', playlists: lists });
      }
      return out;
    },
    // A playlist (the user's library's, `p.…`, or the catalog's, `pl.…`)
    // and its songs.
    async playlist(id) {
      const mk = await kit();
      const lib = /^p\./.test(id);
      const base = (lib ? '/v1/me/library/playlists/' : '/v1/catalog/' + sf(mk) + '/playlists/') + encodeURIComponent(id);
      const j = await api(base);
      const meta = listOf(j && j.data && j.data[0]);
      if (!meta) throw new Error('Apple Music could not open this playlist');
      const tracks = (await pages(base + '/tracks', { limit: 100 }, 5000)).map(songOf).filter(Boolean);
      meta.count = tracks.length;
      meta.saved = lib;
      return { meta, tracks };
    },
    // Plays song `id`: whole with MusicKit (signed in), else its preview.
    async play(id) {
      const mk = await kit();
      st.expect = String(id);
      st.ended = false;
      st.held = false;
      if (st.audio) st.audio.pause();
      if (mk.isAuthorized) {
        st.mode = 'kit';
        // Anyamp's queue decides what is next.
        try { mk.autoplayEnabled = false; } catch (e) {}
        try { mk.repeatMode = 0; } catch (e) {}
        await mk.setQueue({ song: String(id), startPlaying: true });
        if (!mk.isPlaying) await mk.play();
        return true;
      }
      try { if (mk.isPlaying) mk.pause(); } catch (e) {}
      st.mode = 'preview';
      const j = await api('/v1/catalog/' + sf(mk) + '/songs/' + encodeURIComponent(id));
      const s = j && j.data && j.data[0];
      const url = s && s.attributes && s.attributes.previews && s.attributes.previews[0] && s.attributes.previews[0].url;
      if (!url) throw new Error('Apple Music has no preview of this song');
      const a = audio();
      a.src = url;
      a.currentTime = 0;
      await a.play();
      return true;
    },
    async pause() { if (st.mode === 'kit') (await kit()).pause(); else if (st.audio) st.audio.pause(); return true; },
    async resume() {
      if (st.mode === 'kit') await (await kit()).play();
      else if (st.audio && st.audio.src && !st.audio.ended) await st.audio.play();
      return true;
    },
    async seek(ms) { if (st.mode === 'kit') await (await kit()).seekToTime(ms / 1000); else if (st.audio) st.audio.currentTime = ms / 1000; return true; },
    async volume(x) {
      x = Math.max(0, Math.min(1, x));
      if (st.audio) st.audio.volume = x;
      try { (await kit()).volume = x; } catch (e) {}
      return true;
    },
    // The DJ deck: the song's speed, its pitch with it; held still, it pauses.
    async rate(x) {
      const kitMode = st.mode === 'kit';
      const mk = kitMode ? await kit() : null;
      const m = kitMode ? (st.media || document.querySelector('audio, video')) : st.audio;
      if (m) m.preservesPitch = false;
      if (x < 0.07) {
        const playing = kitMode ? mk.isPlaying : !!(m && !m.paused);
        if (playing) { st.held = true; if (kitMode) mk.pause(); else m.pause(); }
        return true;
      }
      const r = Math.min(4, Math.max(0.0625, x));
      if (kitMode) { try { mk.playbackRate = r; } catch (e) {} }
      if (m) m.playbackRate = r;
      if (st.held) { st.held = false; if (kitMode) mk.play(); else if (m) m.play().catch(() => {}); }
      return true;
    },
    async state() {
      if (st.mode === 'preview') {
        const a = st.audio;
        if (!a || !a.src) return { ready: false };
        return { ready: true, playing: !a.paused && !a.ended, pos: Math.round(a.currentTime * 1000), dur: isFinite(a.duration) ? Math.round(a.duration * 1000) : null, ended: a.ended || st.ended };
      }
      if (st.mode !== 'kit') return { ready: false };
      const mk = await kit();
      // MusicKit went on past the song: that is its end.
      if (!st.ended && moved(mk)) { st.ended = true; try { mk.pause(); } catch (e) {} }
      const dur = mk.currentPlaybackDuration;
      return {
        ready: true, playing: !!mk.isPlaying && !st.ended, pos: Math.round((mk.currentPlaybackTime || 0) * 1000),
        dur: dur > 0 ? Math.round(dur * 1000) : null, ended: st.ended,
      };
    },
    async signOut() { try { await (await kit()).unauthorize(); } catch (e) {} return true; },
  };
})();
"#;

fn js(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_default()
}

/// Songs the page's script read.
fn tracks_of(value: &Value) -> Vec<Track> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| {
            let id = v.get("id")?.as_str()?.to_owned();
            Some(Track {
                id: format!("{ID}:{id}"),
                source: ID.into(),
                title: http::str_at(v, "/name"),
                artist: http::str_at(v, "/artists"),
                album: http::str_at(v, "/album"),
                duration_ms: v.get("ms").and_then(Value::as_u64),
                artwork: v.get("cover").and_then(Value::as_str).map(str::to_owned),
                locator: id,
                added_ms: nsh_core::time::unix_ms() as u64,
                entry: None,
            })
        })
        .collect()
}

fn signed_in() -> bool {
    untracked(|| super::status(ID).signed_in)
}

impl Plugin for AppleMusic {
    fn id(&self) -> &'static str {
        ID
    }
    fn name(&self) -> &'static str {
        "Apple Music"
    }
    fn tagline(&self) -> &'static str {
        "applemusic.tagline"
    }
    fn icon(&self) -> Icon {
        Icon::AppleMusic
    }
    fn color_token(&self) -> &'static str {
        "applemusic"
    }
    fn auth(&self) -> AuthKind {
        AuthKind::WebLogin
    }
    /// Searching (and previews) need no account; the web cannot host Apple
    /// Music's page.
    fn ready(&self) -> bool {
        webapp::available()
    }
    fn warm_up(&self) {
        webapp::want(&WEB);
    }
    fn engine(&self) -> Engine {
        Engine::Remote
    }
    fn playback_note(&self) -> Option<&'static str> {
        Some(if webapp::available() { "applemusic.playback_note" } else { "applemusic.playback_note_web" })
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
                return Err(t!("webapp.not_verified", name = "Apple Music", reason = ""));
            }
            super::set_signed_in(ID, true, None);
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
                RemoteCommand::Poll => return super::soundcloud::poll(&WEB).await,
            };
            webapp::eval(&WEB, &script).await?;
            Ok(None)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_songs() {
        let v = serde_json::json!([
            { "id": "697195462", "name": "Get Lucky", "artists": "Daft Punk", "album": "Random Access Memories", "cover": "https://x/300x300bb.jpg", "ms": 369000 },
            { "name": "no id" }
        ]);
        let tracks = tracks_of(&v);
        assert_eq!(tracks.len(), 1);
        assert_eq!(tracks[0].id, "applemusic:697195462");
        assert_eq!(tracks[0].artist, "Daft Punk");
        assert_eq!(tracks[0].duration_ms, Some(369_000));
    }
}
