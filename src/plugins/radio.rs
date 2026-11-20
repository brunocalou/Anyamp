//! Internet radio as a source: stations from Radio Browser ([`crate::radio`])
//! found by Search like any track, played live by the platform's audio
//! player (a stream has no end and no length; it is not sought). The Radio
//! page browses them on a map and keeps the user's saved stations.

use super::{AuthKind, Engine, LocalFuture, Plugin};
use crate::{model::Track, radio, ui::icons::Icon};

pub struct Radio;

impl Plugin for Radio {
    fn id(&self) -> &'static str {
        radio::SOURCE
    }
    fn name(&self) -> &'static str {
        "Radio"
    }
    fn tagline(&self) -> &'static str {
        "radio.tagline"
    }
    fn icon(&self) -> Icon {
        Icon::Radio
    }
    fn color_token(&self) -> &'static str {
        "radio"
    }
    fn auth(&self) -> AuthKind {
        AuthKind::None
    }
    fn engine(&self) -> Engine {
        Engine::Audio
    }
    fn playback_note(&self) -> Option<&'static str> {
        Some("radio.playback_note")
    }
    fn search(&self, query: String) -> LocalFuture<Result<Vec<Track>, String>> {
        Box::pin(async move {
            let found = radio::search(query).await?;
            radio::add_to_map(&found);
            Ok(found.iter().map(radio::Station::track).collect())
        })
    }
    /// The saved stations, as Search's "Liked" shows a source's own.
    fn library(&self) -> Option<LocalFuture<Result<Vec<Track>, String>>> {
        let saved: Vec<Track> = radio::saved().iter().map(radio::Station::track).collect();
        Some(Box::pin(async move { Ok(saved) }))
    }
    fn stream(&self, track: &Track) -> LocalFuture<Result<String, String>> {
        if let Some(uuid) = radio::uuid_of(track) {
            radio::clicked(uuid);
        }
        let url = track.locator.clone();
        Box::pin(async move { Ok(url) })
    }
}
