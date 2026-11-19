//! The app's data: tracks and playlists, plain Rust with no NSH in them.

use serde::{Deserialize, Serialize};

/// A song from any source. `id` is unique across sources:
/// `<source>:<the source's own id>`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Track {
    pub id: String,
    /// The plugin it comes from (`local`, `spotify`, `youtube`, ...).
    pub source: String,
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub album: String,
    #[serde(default)]
    pub duration_ms: Option<u64>,
    /// A cover image URL, when the source has one.
    #[serde(default)]
    pub artwork: Option<String>,
    /// What the source plays: a file path, a blob key, a URI, a video id.
    pub locator: String,
    /// When it was added to the library (ms since the epoch).
    #[serde(default)]
    pub added_ms: u64,
    /// Its entry in a source's playlist (Spotify's item uid), to remove that
    /// entry; only on tracks read from one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry: Option<String>,
}

impl Track {
    /// "Artist — Title", or the title alone.
    pub fn display(&self) -> String {
        if self.artist.is_empty() {
            self.title.clone()
        } else {
            format!("{} — {}", self.artist, self.title)
        }
    }

    /// A video file (it plays in the Video view).
    pub fn is_video(&self) -> bool {
        self.source == "local" && is_video_name(&self.locator)
    }

    /// The artist, or a dash when unknown.
    pub fn artist_or_unknown(&self) -> String {
        if self.artist.is_empty() { "—".to_owned() } else { self.artist.clone() }
    }
}

/// A user's playlist: an ordered list of track ids from any source.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Playlist {
    pub id: String,
    pub name: String,
    pub track_ids: Vec<String>,
    #[serde(default)]
    pub created_ms: u64,
    /// Its own copy of each track: a playlist holds tracks from any
    /// source, whether or not they are in the library.
    #[serde(default)]
    pub tracks: Vec<Track>,
    /// The source's playlist it was imported from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<Origin>,
}

/// Where an imported playlist came from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Origin {
    pub source: String,
    pub id: String,
}

/// What the queue plays: a playlist, Anyamp's own or a source's. Kept with
/// the queue (so it comes back with it) and with each play (so Recently
/// played lists the playlists played).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum PlayedFrom {
    /// One of Anyamp's playlists.
    Playlist { id: String, name: String },
    /// A playlist at a source: the plugin's id, the playlist's id there.
    Remote { source: String, id: String, name: String },
}

impl PlayedFrom {
    /// Unique among origins.
    pub fn key(&self) -> String {
        match self {
            PlayedFrom::Playlist { id, .. } => format!("anyamp/{id}"),
            PlayedFrom::Remote { source, id, .. } => format!("{source}/{id}"),
        }
    }
    pub fn name(&self) -> &str {
        match self {
            PlayedFrom::Playlist { name, .. } | PlayedFrom::Remote { name, .. } => name,
        }
    }
}

/// A playlist at a source: the user's own, one they follow, or one the
/// source suggests. Its tracks are read when it opens.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RemotePlaylist {
    /// The plugin it is at.
    pub source: String,
    /// The source's own id (a URI, a list id).
    pub id: String,
    pub name: String,
    pub description: String,
    /// Who made it, when the source says.
    pub owner: String,
    pub artwork: Option<String>,
    /// How many tracks, when the source says.
    pub count: Option<usize>,
    /// The user can add and remove its tracks.
    pub editable: bool,
    /// The user made it: it can be renamed or deleted (where the source
    /// allows).
    pub owned: bool,
    /// It is in the user's library at the source (saved, followed).
    pub saved: bool,
    /// The source keeps it itself (liked songs, watch later): it is not
    /// renamed, deleted or unsaved.
    pub fixed: bool,
}

/// A play a source remembers (its own history: what the user played there,
/// in Anyamp or in the source's own apps).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RecentPlay {
    pub track: Track,
    /// When it played (ms since the epoch); with `day_only`, the start of
    /// that day (local time), as the source tells no more.
    pub at_ms: u64,
    pub day_only: bool,
}

/// A row of playlists a source suggests, under its title.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shelf {
    pub title: String,
    pub playlists: Vec<RemotePlaylist>,
}

/// Video file extensions Anyamp plays.
pub const VIDEO_EXTENSIONS: [&str; 4] = ["mp4", "m4v", "mov", "webm"];

/// Whether `name` is a video file, by its extension.
pub fn is_video_name(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, ext)| VIDEO_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()))
}

/// `m:ss` (or `h:mm:ss`) of a duration in milliseconds.
pub fn format_time(ms: u64) -> String {
    let total = ms / 1000;
    let (h, m, s) = (total / 3600, (total / 60) % 60, total % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

/// A short random id (hex), for playlists and keys.
pub fn new_id() -> String {
    let mut bytes = [0_u8; 8];
    let _ = getrandom::getrandom(&mut bytes);
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_times() {
        assert_eq!(format_time(0), "0:00");
        assert_eq!(format_time(61_000), "1:01");
        assert_eq!(format_time(3_725_000), "1:02:05");
    }

    #[test]
    fn ids_are_unique() {
        assert_ne!(new_id(), new_id());
        assert_eq!(new_id().len(), 16);
    }
}
