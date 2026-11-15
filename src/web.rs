//! The browser's services the web build needs and NSH does not wrap:
//! IndexedDB (skins, songs), WebCrypto (secrets, under a non-extractable key
//! kept in IndexedDB), blob URLs (playback) and the page's address (OAuth).
//! One small script, installed once on `window.__anyamp`.

use js_sys::{Array, Function, Promise, Reflect};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;

const SCRIPT: &str = r#"
if (window.__anyamp) return window.__anyamp;
const open = () => new Promise((resolve, reject) => {
  const request = indexedDB.open('anyamp', 1);
  request.onupgradeneeded = () => {
    const db = request.result;
    for (const name of ['blobs', 'keys', 'secrets']) {
      if (!db.objectStoreNames.contains(name)) db.createObjectStore(name);
    }
  };
  request.onsuccess = () => resolve(request.result);
  request.onerror = () => reject(request.error);
});
let opened;
const db = () => opened || (opened = open());
const tx = async (store, mode, f) => {
  const d = await db();
  return new Promise((resolve, reject) => {
    const t = d.transaction(store, mode);
    const r = f(t.objectStore(store));
    t.oncomplete = () => resolve(r ? r.result : undefined);
    t.onerror = () => reject(t.error);
    t.onabort = () => reject(t.error);
  });
};
const api = {
  idbPut: (k, v) => tx('blobs', 'readwrite', s => s.put(v, k)),
  idbGet: k => tx('blobs', 'readonly', s => s.get(k)),
  idbDelete: k => tx('blobs', 'readwrite', s => s.delete(k)),
  idbKeys: () => tx('blobs', 'readonly', s => s.getAllKeys()),
  async masterKey() {
    let key = await tx('keys', 'readonly', s => s.get('master'));
    if (!key) {
      key = await crypto.subtle.generateKey({ name: 'AES-GCM', length: 256 }, false, ['encrypt', 'decrypt']);
      await tx('keys', 'readwrite', s => s.put(key, 'master'));
    }
    return key;
  },
  async secretSet(name, value) {
    const key = await api.masterKey();
    const iv = crypto.getRandomValues(new Uint8Array(12));
    const data = new Uint8Array(await crypto.subtle.encrypt({ name: 'AES-GCM', iv }, key, new TextEncoder().encode(value)));
    await tx('secrets', 'readwrite', s => s.put({ iv, data }, name));
  },
  async secretGet(name) {
    const record = await tx('secrets', 'readonly', s => s.get(name));
    if (!record) return null;
    const key = await api.masterKey();
    const plain = await crypto.subtle.decrypt({ name: 'AES-GCM', iv: record.iv }, key, record.data);
    return new TextDecoder().decode(plain);
  },
  secretDelete: name => tx('secrets', 'readwrite', s => s.delete(name)),
  blobUrl: (bytes, type) => URL.createObjectURL(new Blob([bytes], { type })),
  revoke: url => URL.revokeObjectURL(url),
  href: () => location.href,
  origin: () => location.origin + location.pathname,
  replaceUrl: url => history.replaceState(null, '', url),
  go: url => { location.href = url; },
  // The audio engine: an <audio> element through Web Audio: preamp,
  // 10 shelving/peaking bands, balance, volume, and an analyser.
  audio() {
    if (api._audio) return api._audio;
    const el = new Audio();
    el.preload = 'auto';
    const ctx = new (window.AudioContext || window.webkitAudioContext)();
    const source = ctx.createMediaElementSource(el);
    const pre = ctx.createGain();
    const freqs = [60, 170, 310, 600, 1000, 3000, 6000, 12000, 14000, 16000];
    const bands = freqs.map((f, i) => {
      const b = ctx.createBiquadFilter();
      b.type = i === 0 ? 'lowshelf' : i === freqs.length - 1 ? 'highshelf' : 'peaking';
      b.frequency.value = f;
      b.Q.value = 1.4;
      return b;
    });
    const pan = ctx.createStereoPanner();
    const vol = ctx.createGain();
    const an = ctx.createAnalyser();
    an.fftSize = 1024;
    an.smoothingTimeConstant = 0.5;
    // The DJ deck's filter and echo, open and dry until used.
    const flt = ctx.createBiquadFilter();
    flt.type = 'allpass';
    const delay = ctx.createDelay(1);
    delay.delayTime.value = 0.36;
    const fb = ctx.createGain();
    fb.gain.value = 0;
    const wet = ctx.createGain();
    wet.gain.value = 0;
    let node = source.connect(pre);
    for (const b of bands) node = node.connect(b);
    node.connect(pan).connect(vol).connect(flt);
    flt.connect(an);
    flt.connect(delay);
    delay.connect(fb).connect(delay);
    delay.connect(wet).connect(an);
    an.connect(ctx.destination);
    const a = { el, ctx, pre, bands, pan, vol, an, flt, fb, wet, held: false, freq: new Uint8Array(512), time: new Uint8Array(1024), ended: false, error: null };
    el.addEventListener('ended', () => { a.ended = true; });
    el.addEventListener('error', () => { a.error = (el.error && el.error.message) || 'cannot play'; });
    api._audio = a;
    return a;
  },
  audioOpen(url) {
    const a = api.audio();
    a.ended = false;
    a.error = null;
    a.el.src = url;
    a.ctx.resume();
    a.el.play().catch(e => { a.error = String(e && e.message || e); });
  },
  audioPlay() { const a = api.audio(); a.ctx.resume(); a.el.play().catch(() => {}); },
  audioPause() { api.audio().el.pause(); },
  audioSeek(ms) { const a = api.audio(); a.el.currentTime = ms / 1000; a.ended = false; },
  audioStop() { const a = api.audio(); a.el.pause(); a.el.removeAttribute('src'); a.el.load(); },
  audioParams(volume, balance, enabled, preamp, gains) {
    const a = api.audio();
    a.vol.gain.value = Math.pow(volume, 1.6);
    a.pan.pan.value = balance;
    a.pre.gain.value = enabled ? Math.pow(10, preamp / 20) : 1;
    a.bands.forEach((b, i) => { b.gain.value = enabled ? gains[i] : 0; });
  },
  audioDeck(rate, filter, echo) {
    const a = api.audio();
    a.el.preservesPitch = false;
    // A record held still is silent; the element cannot play backwards.
    if (rate < 0.07) {
      if (!a.el.paused) { a.held = true; a.el.pause(); }
    } else {
      a.el.playbackRate = Math.min(4, Math.max(0.0625, rate));
      if (a.held) { a.held = false; a.el.play().catch(() => {}); }
    }
    if (Math.abs(filter) < 0.03) a.flt.type = 'allpass';
    else if (filter < 0) { a.flt.type = 'lowpass'; a.flt.frequency.value = 18000 * Math.pow(2, filter * 9); }
    else { a.flt.type = 'highpass'; a.flt.frequency.value = 25 * Math.pow(2, filter * 9); }
    a.fb.gain.value = echo * 0.55;
    a.wet.gain.value = echo * 0.7;
  },
  audioState() {
    const a = api.audio();
    const d = a.el.duration;
    return [a.el.currentTime * 1000, isFinite(d) ? d * 1000 : -1, !a.el.paused && !a.el.ended ? 1 : 0, a.ended ? 1 : 0, a.error || ''];
  },
  audioSpectrum() { const a = api.audio(); a.an.getByteFrequencyData(a.freq); return a.freq; },
  mediaSessionInit() {
    api._actions = [];
    if (!('mediaSession' in navigator)) return;
    const push = (name) => (d) => api._actions.push([name, d && d.seekTime]);
    for (const a of ['play', 'pause', 'nexttrack', 'previoustrack', 'stop', 'seekto']) {
      try { navigator.mediaSession.setActionHandler(a, push(a)); } catch (e) {}
    }
  },
  mediaSessionTake() { const a = api._actions || []; api._actions = []; return a; },
  mediaSessionSet(title, artist, album, duration, elapsed, state) {
    if (!('mediaSession' in navigator)) return;
    const s = navigator.mediaSession;
    s.playbackState = state;
    if (state === 'none') { s.metadata = null; return; }
    s.metadata = new MediaMetadata({ title, artist, album });
    if (duration > 0) {
      try { s.setPositionState({ duration, position: Math.min(elapsed, duration), playbackRate: 1 }); } catch (e) {}
    }
  },
  audioWaveform() { const a = api.audio(); a.an.getByteTimeDomainData(a.time); return a.time; },
};
window.__anyamp = api;
return api;
"#;

fn api() -> Result<JsValue, String> {
    Function::new_no_args(SCRIPT).call0(&JsValue::NULL).map_err(describe)
}

fn describe(error: JsValue) -> String {
    error
        .dyn_ref::<js_sys::Error>()
        .map(|e| String::from(e.message()))
        .or_else(|| error.as_string())
        .unwrap_or_else(|| format!("{error:?}"))
}

/// Calls `name` of the helper; its result, or what its promise resolves to.
pub fn call_sync(name: &str, args: &[JsValue]) -> Result<JsValue, String> {
    let api = api()?;
    let f: Function = Reflect::get(&api, &JsValue::from_str(name))
        .map_err(describe)?
        .dyn_into()
        .map_err(|_| format!("no helper `{name}`"))?;
    let args: Array = args.iter().cloned().collect();
    f.apply(&api, &args).map_err(describe)
}

/// [`call_sync`], awaiting a promise.
pub async fn call(name: &str, args: &[JsValue]) -> Result<JsValue, String> {
    let result = call_sync(name, args)?;
    match result.dyn_into::<Promise>() {
        Ok(promise) => JsFuture::from(promise).await.map_err(describe),
        Err(value) => Ok(value),
    }
}

/// A `blob:` URL of `bytes`, for the audio player.
pub fn blob_url(bytes: &[u8], mime: &str) -> Result<String, String> {
    let data = js_sys::Uint8Array::from(bytes);
    call_sync("blobUrl", &[data.into(), JsValue::from_str(mime)])?
        .as_string()
        .ok_or_else(|| "no blob URL".to_owned())
}

/// Lets a blob URL go.
pub fn revoke(url: &str) {
    let _ = call_sync("revoke", &[JsValue::from_str(url)]);
}

/// The page's address.
pub fn href() -> String {
    call_sync("href", &[]).ok().and_then(|v| v.as_string()).unwrap_or_default()
}

/// The page's address without its query: the OAuth redirect.
pub fn origin() -> String {
    call_sync("origin", &[]).ok().and_then(|v| v.as_string()).unwrap_or_default()
}

/// Rewrites the address bar without loading.
pub fn replace_url(url: &str) {
    let _ = call_sync("replaceUrl", &[JsValue::from_str(url)]);
}

/// Leaves for `url` (an OAuth consent page).
pub fn go(url: &str) {
    let _ = call_sync("go", &[JsValue::from_str(url)]);
}
