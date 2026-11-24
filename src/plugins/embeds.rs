//! The embedded players' own message protocols, which the web build speaks
//! (it cannot run a script in another site's page, as the desktops do):
//!
//! - YouTube's iframe API: JSON text, `{"event":"command","func":…}` in,
//!   `infoDelivery` / `onStateChange` out, once told `listening`;
//! - Spotify's embed (its iFrame API's messages): objects,
//!   `{command: "play"}` in, `ready` / `playback_update` out;
//! - SoundCloud's widget API: JSON text, `{"method":"play"}` in, events
//!   out once listened for.
//!
//! The players' addresses are here too, so each plugin's
//! [`super::Plugin::embed_url`] and its protocol stay together.

use serde_json::{Value, json};

use super::{EmbedCommand, EmbedReport};

// --- YouTube ------------------------------------------------------------------

pub const YOUTUBE_ORIGIN: &str = "https://www.youtube.com";

/// YouTube's player for video `id`; `origin` (the app's page, on the web)
/// lets its iframe API answer the page.
pub fn youtube_url(id: &str, origin: Option<&str>) -> String {
    let mut url = format!(
        "{YOUTUBE_ORIGIN}/embed/{id}?autoplay=1&enablejsapi=1&playsinline=1&rel=0&modestbranding=1&iv_load_policy=3"
    );
    if let Some(origin) = origin {
        url.push_str("&origin=");
        url.push_str(&urlencoding::encode(origin));
    }
    url
}

pub fn youtube_messages(command: EmbedCommand) -> (Vec<Value>, bool) {
    let call = |func: &str, args: Value| json!({ "event": "command", "func": func, "args": args, "id": 1, "channel": "widget" });
    let messages = match command {
        EmbedCommand::Hello => vec![json!({ "event": "listening", "id": 1, "channel": "widget" })],
        EmbedCommand::Play | EmbedCommand::Resume => vec![call("playVideo", json!([]))],
        EmbedCommand::Pause => vec![call("pauseVideo", json!([]))],
        EmbedCommand::Seek(ms) => vec![call("seekTo", json!([ms as f64 / 1000.0, true]))],
        EmbedCommand::Volume(v) => vec![call("setVolume", json!([(v * 100.0).round()]))],
    };
    (messages, false)
}

/// YouTube's player states: -1 unstarted, 0 ended, 1 playing, 2 paused,
/// 3 buffering, 5 cued.
fn youtube_state(report: &mut EmbedReport, state: i64) {
    match state {
        0 => report.ended = true,
        1 => report.playing = Some(true),
        2 | 5 => report.playing = Some(false),
        _ => {}
    }
}

pub fn youtube_report(message: &Value) -> Option<EmbedReport> {
    let mut report = EmbedReport::default();
    match message.get("event")?.as_str()? {
        "onReady" => report.ready = true,
        "onStateChange" => youtube_state(&mut report, message.get("info")?.as_i64()?),
        "initialDelivery" | "infoDelivery" => {
            let info = message.get("info")?;
            if let Some(s) = info.get("currentTime").and_then(Value::as_f64) {
                report.position_ms = Some((s * 1000.0).max(0.0) as u64);
            }
            if let Some(s) = info.get("duration").and_then(Value::as_f64).filter(|d| *d > 0.0) {
                report.duration_ms = Some((s * 1000.0) as u64);
            }
            if let Some(state) = info.get("playerState").and_then(Value::as_i64) {
                youtube_state(&mut report, state);
            }
        }
        _ => return None,
    }
    Some(report)
}

// --- Spotify ------------------------------------------------------------------

pub const SPOTIFY_ORIGIN: &str = "https://open.spotify.com";

/// Spotify's embed for a `spotify:<kind>:<id>` locator.
pub fn spotify_url(locator: &str) -> Option<String> {
    let mut parts = locator.split(':');
    let (Some("spotify"), Some(kind), Some(id), None) = (parts.next(), parts.next(), parts.next(), parts.next()) else {
        return None;
    };
    Some(format!("{SPOTIFY_ORIGIN}/embed/{kind}/{id}?utm_source=oembed"))
}

pub fn spotify_messages(command: EmbedCommand) -> (Vec<Value>, bool) {
    let messages = match command {
        // The answer to its `ready`, as its iFrame API sends.
        EmbedCommand::Hello => vec![json!({ "command": "load_complete_ack" })],
        EmbedCommand::Play => vec![json!({ "command": "play" })],
        EmbedCommand::Resume => vec![json!({ "command": "resume" })],
        EmbedCommand::Pause => vec![json!({ "command": "pause" })],
        EmbedCommand::Seek(ms) => vec![json!({ "command": "seek", "timestamp": ms as f64 / 1000.0 })],
        // The embed has no volume of its own to set.
        EmbedCommand::Volume(_) => Vec::new(),
    };
    (messages, true)
}

pub fn spotify_report(message: &Value) -> Option<EmbedReport> {
    let mut report = EmbedReport::default();
    match message.get("type")?.as_str()? {
        "ready" => report.ready = true,
        "playback_started" => report.playing = Some(true),
        "playback_update" => {
            let p = message.get("payload")?;
            let paused = p.get("isPaused").and_then(Value::as_bool);
            let position = p.get("position").and_then(Value::as_f64).map(|v| v.max(0.0) as u64);
            let duration = p.get("duration").and_then(Value::as_f64).filter(|d| *d > 0.0).map(|v| v as u64);
            report.playing = paused.map(|p| !p);
            report.position_ms = position;
            report.duration_ms = duration;
            // It stops at the end, there.
            report.ended = paused == Some(true)
                && matches!((position, duration), (Some(p), Some(d)) if p + 500 >= d && p > 0);
        }
        _ => return None,
    }
    Some(report)
}

// --- SoundCloud ---------------------------------------------------------------

pub const SOUNDCLOUD_ORIGIN: &str = "https://w.soundcloud.com";

/// SoundCloud's widget for track `id` (its numeric id).
pub fn soundcloud_url(id: &str) -> String {
    format!(
        "{SOUNDCLOUD_ORIGIN}/player/?url=https%3A//api.soundcloud.com/tracks/{id}&auto_play=true&visual=false&show_comments=false&hide_related=true&show_reposts=false"
    )
}

pub fn soundcloud_messages(command: EmbedCommand) -> (Vec<Value>, bool) {
    let method = |m: &str| json!({ "method": m });
    let messages = match command {
        EmbedCommand::Hello => ["playProgress", "play", "pause", "finish"]
            .into_iter()
            .map(|e| json!({ "method": "addEventListener", "value": e }))
            .chain([method("getDuration")])
            .collect(),
        EmbedCommand::Play | EmbedCommand::Resume => vec![method("play")],
        EmbedCommand::Pause => vec![method("pause")],
        EmbedCommand::Seek(ms) => vec![json!({ "method": "seekTo", "value": ms })],
        EmbedCommand::Volume(v) => vec![json!({ "method": "setVolume", "value": (v * 100.0).round() })],
    };
    (messages, false)
}

pub fn soundcloud_report(message: &Value) -> Option<EmbedReport> {
    let mut report = EmbedReport::default();
    let value = message.get("value");
    match message.get("method")?.as_str()? {
        "ready" => report.ready = true,
        "play" => report.playing = Some(true),
        "pause" => report.playing = Some(false),
        "finish" => report.ended = true,
        "playProgress" => {
            report.playing = Some(true);
            report.position_ms = value?.get("currentPosition").and_then(Value::as_f64).map(|v| v.max(0.0) as u64);
        }
        "getDuration" => report.duration_ms = value?.as_f64().filter(|d| *d > 0.0).map(|v| v as u64),
        _ => return None,
    }
    Some(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn youtube_reports_where_it_is() {
        let r = youtube_report(&json!({ "event": "infoDelivery", "info": { "currentTime": 12.5, "duration": 200, "playerState": 1 } })).unwrap();
        assert_eq!((r.playing, r.position_ms, r.duration_ms, r.ended), (Some(true), Some(12_500), Some(200_000), false));
        assert!(youtube_report(&json!({ "event": "onStateChange", "info": 0 })).unwrap().ended);
        assert!(youtube_report(&json!({ "event": "onReady" })).unwrap().ready);
        assert_eq!(youtube_report(&json!({ "event": "apiInfoDelivery" })), None);
        let (m, objects) = youtube_messages(EmbedCommand::Seek(90_000));
        assert!(!objects);
        assert_eq!(m[0]["func"], "seekTo");
        assert_eq!(m[0]["args"], json!([90.0, true]));
        assert!(youtube_url("dQw4w9WgXcQ", Some("http://localhost:8799")).ends_with("&origin=http%3A%2F%2Flocalhost%3A8799"));
    }

    #[test]
    fn spotify_reports_and_ends() {
        let update = |paused: bool, position: u64| {
            spotify_report(&json!({ "type": "playback_update", "payload": { "isPaused": paused, "isBuffering": false, "position": position, "duration": 30_000 } })).unwrap()
        };
        let r = update(false, 1000);
        assert_eq!((r.playing, r.position_ms, r.duration_ms, r.ended), (Some(true), Some(1000), Some(30_000), false));
        assert!(!update(true, 10_000).ended, "paused midway");
        assert!(!update(true, 0).ended, "not started");
        assert!(update(true, 29_800).ended);
        assert!(spotify_report(&json!({ "type": "ready" })).unwrap().ready);
        let (m, objects) = spotify_messages(EmbedCommand::Seek(5_000));
        assert!(objects);
        assert_eq!(m[0], json!({ "command": "seek", "timestamp": 5.0 }));
        assert_eq!(spotify_url("spotify:track:4uLU6hMCjMI75M1A2tKUQC").as_deref(), Some("https://open.spotify.com/embed/track/4uLU6hMCjMI75M1A2tKUQC?utm_source=oembed"));
        assert_eq!(spotify_url("4uLU6hMCjMI75M1A2tKUQC"), None);
    }

    #[test]
    fn soundcloud_reports_and_listens() {
        let r = soundcloud_report(&json!({ "method": "playProgress", "value": { "currentPosition": 4321.7, "relativePosition": 0.1 } })).unwrap();
        assert_eq!((r.playing, r.position_ms), (Some(true), Some(4321)));
        assert_eq!(soundcloud_report(&json!({ "method": "getDuration", "value": 180_000 })).unwrap().duration_ms, Some(180_000));
        assert!(soundcloud_report(&json!({ "method": "finish" })).unwrap().ended);
        let (hello, objects) = soundcloud_messages(EmbedCommand::Hello);
        assert!(!objects);
        assert!(hello.contains(&json!({ "method": "addEventListener", "value": "finish" })));
        assert!(soundcloud_url("293").contains("api.soundcloud.com/tracks/293"));
    }
}
