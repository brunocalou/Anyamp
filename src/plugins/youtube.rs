//! YouTube: search with the YouTube Data API (the user's API key) and play
//! in YouTube's own embedded player, shown in a small video window as
//! YouTube's terms require. The app drives the player with messages, and a
//! script in the player page reports where it is.

use nsh_core::prelude::*;
use serde_json::Value;

use super::{AuthKind, ConfigField, Engine, LocalFuture, Plugin, http};
use crate::{model::Track, ui::icons::Icon};

pub struct YouTube;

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
        AuthKind::ApiKey
    }
    fn fields(&self) -> Vec<ConfigField> {
        vec![ConfigField {
            key: "api_key",
            label: "youtube.api_key",
            help: "youtube.api_key_help",
            placeholder: "AIza…",
            secret: true,
        }]
    }
    fn engine(&self) -> Engine {
        Engine::Embed
    }
    fn playback_note(&self) -> Option<&'static str> {
        Some("youtube.playback_note")
    }
    fn search(&self, query: String) -> LocalFuture<Result<Vec<Track>, String>> {
        Box::pin(async move {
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
    fn unescapes_titles() {
        assert_eq!(unescape("Tom &amp; Jerry &#39;live&#39;"), "Tom & Jerry 'live'");
    }
}
