//! Spotify: search and the user's liked songs through the Web API, signed in
//! with OAuth (PKCE, the user's own app's client id). Spotify does not hand
//! out audio, so tracks play through Spotify Connect on one of the user's
//! devices (the Spotify app on this Mac, a phone, a speaker), which the
//! app's controls drive. Playback needs Spotify Premium.

use nsh_core::prelude::*;
use serde_json::Value;

use super::{
    AuthKind, ConfigField, Engine, LocalFuture, Plugin, RemoteCommand, RemoteState, http, oauth,
};
use crate::{model::Track, ui::icons::Icon};

pub struct Spotify;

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
        AuthKind::OAuth
    }
    fn fields(&self) -> Vec<ConfigField> {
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
        Some("spotify.playback_note")
    }
    fn search(&self, query: String) -> LocalFuture<Result<Vec<Track>, String>> {
        Box::pin(async move {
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
    fn remote(&self, command: RemoteCommand) -> LocalFuture<Result<Option<RemoteState>, String>> {
        Box::pin(async move {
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
