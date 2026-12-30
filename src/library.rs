//! The library and the playlists: the app's own tracks from every source,
//! kept in storage. The signals stay private; these functions are the only
//! writers.

use std::cell::Cell;

use nsh_core::prelude::*;
use sha2::Digest;

use crate::{
    model::{Playlist, Track, new_id},
    persist,
};

const TRACKS: &str = "anyamp.library";
const PLAYLISTS: &str = "anyamp.playlists";

/// File extensions the audio players play.
pub const AUDIO_EXTENSIONS: [&str; 9] = ["mp3", "m4a", "aac", "flac", "wav", "ogg", "opus", "aiff", "alac"];

#[derive(Clone, Copy)]
struct Store {
    tracks: Signal<Vec<Track>>,
    playlists: Signal<Vec<Playlist>>,
}

thread_local! {
    static STORE: Cell<Option<Store>> = const { Cell::new(None) };
}

fn store() -> Store {
    STORE.with(|s| s.get()).expect("library::init runs in the root")
}

pub fn init() {
    let tracks = signal(persist::load::<Vec<Track>>(TRACKS).unwrap_or_default());
    let playlists = signal(persist::load::<Vec<Playlist>>(PLAYLISTS).unwrap_or_default());
    STORE.with(|s| s.set(Some(Store { tracks, playlists })));
}

fn save_tracks() {
    store().tracks.with_untracked(|t| persist::save(TRACKS, t));
}

fn save_playlists() {
    store().playlists.with_untracked(|p| persist::save(PLAYLISTS, p));
}

// --- Tracks ---------------------------------------------------------------

/// Every track (tracked).
pub fn tracks() -> Vec<Track> {
    store().tracks.get()
}

/// Every track, untracked: for listeners and tasks.
pub fn tracks_untracked() -> Vec<Track> {
    store().tracks.get_untracked()
}

/// Reads the tracks without cloning them (tracked).
pub fn with_tracks<R>(f: impl FnOnce(&[Track]) -> R) -> R {
    store().tracks.with(|t| f(t))
}

/// Adds tracks not in the library yet; how many were new.
pub fn add_tracks(new: Vec<Track>) -> usize {
    let mut added = 0;
    store().tracks.update(|tracks| {
        for track in new {
            if !tracks.iter().any(|t| t.id == track.id) {
                tracks.push(track);
                added += 1;
            }
        }
    });
    save_tracks();
    added
}

/// Puts the library in a view's new order ([`crate::order`]).
pub fn reorder_tracks(new_order: &[String]) {
    store().tracks.update(|t| crate::order::apply(t, |t| t.id.as_str(), new_order));
    save_tracks();
}

/// Removes tracks from the library and every playlist.
/// Removes tracks from the library (playlists keep their copies).
pub fn remove_tracks(ids: &std::collections::BTreeSet<String>) {
    keep_copies(ids.iter().map(String::as_str));
    store().tracks.update(|t| t.retain(|t| !ids.contains(&t.id)));
    save_tracks();
    save_playlists();
}

/// Makes sure every playlist holding one of `ids` has its own copy.
fn keep_copies<'a>(ids: impl Iterator<Item = &'a str>) {
    let ids: Vec<&str> = ids.collect();
    let library = store().tracks.get_untracked();
    store().playlists.update(|playlists| {
        for p in playlists.iter_mut() {
            for id in &ids {
                if p.track_ids.iter().any(|t| t == id)
                    && !p.tracks.iter().any(|t| t.id == *id)
                    && let Some(t) = library.iter().find(|t| t.id == *id)
                {
                    p.tracks.push(t.clone());
                }
            }
        }
    });
}

/// Puts playlist `id` in a view's new order.
pub fn reorder_playlist(id: &str, new_order: &[String]) {
    store().playlists.update(|p| {
        if let Some(p) = p.iter_mut().find(|p| p.id == id) {
            crate::order::apply(&mut p.track_ids, |t| t.as_str(), new_order);
        }
    });
    save_playlists();
}

/// Removes tracks from playlist `id`.
pub fn remove_from_playlist_many(id: &str, ids: &std::collections::BTreeSet<String>) {
    store().playlists.update(|p| {
        if let Some(p) = p.iter_mut().find(|p| p.id == id) {
            p.track_ids.retain(|t| !ids.contains(t));
            p.tracks.retain(|t| !ids.contains(&t.id));
        }
    });
    save_playlists();
}

/// Removes a track from the library (playlists keep their copies).
pub fn remove_track(id: &str) {
    keep_copies(std::iter::once(id));
    store().tracks.update(|t| t.retain(|t| t.id != id));
    save_tracks();
    save_playlists();
}

// --- Playlists ------------------------------------------------------------

/// Every playlist (tracked).
pub fn playlists() -> Vec<Playlist> {
    store().playlists.get()
}

/// Playlist `id` (tracked).
pub fn playlist(id: &str) -> Option<Playlist> {
    store().playlists.with(|p| p.iter().find(|p| p.id == id).cloned())
}

/// The tracks of playlist `id`, in order (tracked).
pub fn playlist_tracks(id: &str) -> Vec<Track> {
    let Some(p) = playlist(id) else { return Vec::new() };
    // The library's (fresher) track, else the playlist's own copy.
    store().tracks.with(|tracks| {
        p.track_ids
            .iter()
            .filter_map(|id| tracks.iter().find(|t| &t.id == id).or_else(|| p.tracks.iter().find(|t| &t.id == id)).cloned())
            .collect()
    })
}

/// Makes a playlist; its id.
pub fn create_playlist(name: &str) -> String {
    let id = new_id();
    let name = if name.trim().is_empty() { t!("playlists.untitled") } else { name.trim().to_owned() };
    store().playlists.update(|p| {
        p.push(Playlist {
            id: id.clone(),
            name,
            track_ids: Vec::new(),
            created_ms: nsh_core::time::unix_ms() as u64,
            tracks: Vec::new(),
            origin: None,
        })
    });
    save_playlists();
    id
}

pub fn rename_playlist(id: &str, name: &str) {
    let name = name.trim();
    if name.is_empty() {
        return;
    }
    store().playlists.update(|p| {
        if let Some(p) = p.iter_mut().find(|p| p.id == id) {
            p.name = name.to_owned();
        }
    });
    save_playlists();
}

pub fn delete_playlist(id: &str) {
    store().playlists.update(|p| p.retain(|p| p.id != id));
    save_playlists();
}

/// The Anyamp playlist imported from playlist `id` at `source` (tracked).
pub fn imported(source: &str, id: &str) -> Option<String> {
    store().playlists.with(|p| {
        p.iter()
            .find(|p| p.origin.as_ref().is_some_and(|o| o.source == source && o.id == id))
            .map(|p| p.id.clone())
    })
}

/// Copies a source's playlist into Anyamp: a new playlist, or the one an
/// earlier import made, which gains the tracks it lacks (tracks the user
/// added from elsewhere stay). Its id.
pub fn import_playlist(name: &str, tracks: Vec<Track>, source: &str, from: &str) -> String {
    // Entries are the source's; an Anyamp playlist holds plain tracks.
    let tracks: Vec<Track> = tracks.into_iter().map(|t| Track { entry: None, ..t }).collect();
    let id = match untracked(|| imported(source, from)) {
        Some(id) => id,
        None => {
            let id = create_playlist(name);
            store().playlists.update(|p| {
                if let Some(p) = p.iter_mut().find(|p| p.id == id) {
                    p.origin = Some(crate::model::Origin { source: source.to_owned(), id: from.to_owned() });
                }
            });
            id
        }
    };
    add_to_playlist(&id, tracks);
    id
}

/// Adds `tracks` to playlist `id` (and to the library, for tracks found at
/// a provider); how many were added.
/// Adds tracks from any source to playlist `id` (without adding them to
/// the library); how many were new to it.
pub fn add_to_playlist(id: &str, tracks: Vec<Track>) -> usize {
    let mut added = 0;
    store().playlists.update(|p| {
        if let Some(p) = p.iter_mut().find(|p| p.id == id) {
            for track in tracks {
                if !p.track_ids.contains(&track.id) {
                    p.track_ids.push(track.id.clone());
                    added += 1;
                }
                if !p.tracks.iter().any(|t| t.id == track.id) {
                    p.tracks.push(track);
                }
            }
        }
    });
    save_playlists();
    added
}

pub fn remove_from_playlist(id: &str, track: &str) {
    store().playlists.update(|p| {
        if let Some(p) = p.iter_mut().find(|p| p.id == id) {
            p.track_ids.retain(|t| t != track);
            p.tracks.retain(|t| t.id != track);
        }
    });
    save_playlists();
}

/// Moves a playlist's track `from` one place up (-1) or down (1).
pub fn move_in_playlist(id: &str, track: &str, by: isize) {
    store().playlists.update(|p| {
        if let Some(p) = p.iter_mut().find(|p| p.id == id)
            && let Some(at) = p.track_ids.iter().position(|t| t == track)
        {
            let to = at as isize + by;
            if to >= 0 && (to as usize) < p.track_ids.len() {
                p.track_ids.swap(at, to as usize);
            }
        }
    });
    save_playlists();
}

// --- Importing local files ------------------------------------------------

/// A stable id for a local file.
fn local_id(key: &str) -> String {
    let digest = sha2::Sha256::digest(key.as_bytes());
    format!("local:{}", digest.iter().take(10).map(|b| format!("{b:02x}")).collect::<String>())
}

/// Whether a file is a song by its name (audio only: the folder scan
/// leaves videos out, which are rarely music).
pub(crate) fn is_song_name(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, ext)| AUDIO_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()))
}

fn is_audio(name: &str) -> bool {
    name.rsplit_once('.')
        .is_some_and(|(_, ext)| AUDIO_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()))
        || crate::model::is_video_name(name)
}

/// What the file pickers offer: audio and video.
fn media_extensions() -> Vec<&'static str> {
    AUDIO_EXTENSIONS.iter().chain(crate::model::VIDEO_EXTENSIONS.iter()).copied().collect()
}

/// Title, artist, album and length from a file's tags.
fn read_tags(tagged: &lofty::file::TaggedFile) -> (Option<String>, String, String, Option<u64>) {
    use lofty::{file::AudioFile, file::TaggedFileExt, tag::Accessor};
    let tag = tagged.primary_tag().or_else(|| tagged.first_tag());
    let title = tag.and_then(|t| t.title().map(|s| s.into_owned())).filter(|s| !s.trim().is_empty());
    let artist = tag.and_then(|t| t.artist().map(|s| s.into_owned())).unwrap_or_default();
    let album = tag.and_then(|t| t.album().map(|s| s.into_owned())).unwrap_or_default();
    let duration = tagged.properties().duration().as_millis() as u64;
    (title, artist, album, (duration > 0).then_some(duration))
}

/// The file name without its extension, as a title.
fn title_of(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    base.rsplit_once('.').map_or(base, |(stem, _)| stem).replace('_', " ")
}

/// What the user is asked for: the systems' dialogs pick one or the other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Import {
    /// Songs.
    Files,
    /// Folders, with every song in them. The browser's picker has none: it
    /// asks for songs.
    Folders,
}

/// Asks for songs, or folders of them, and adds them; how many were new.
pub async fn import_local(what: Import) -> Result<usize, String> {
    import_local_tracks(what).await.map(|(added, _)| added)
}

/// Asks for songs, or folders of them, and adds the songs; how many were
/// new, and every song picked.
#[cfg(not(target_arch = "wasm32"))]
pub async fn import_local_tracks(what: Import) -> Result<(usize, Vec<Track>), String> {
    use nsh_core::file_dialog::FileFilter;
    let paths = match what {
        Import::Files => {
            file_dialog()
                .title(t!("library.import_title"))
                .filter(FileFilter::new(t!("library.audio_files"), media_extensions()))
                .open_files()
                .await?
        }
        Import::Folders => file_dialog().title(t!("library.import_folders_title")).open_folders().await?,
    };
    if paths.is_empty() {
        return Ok((0, Vec::new()));
    }
    let covers = crate::blobs::folder("Covers");
    let tracks = blocking(move || scan(paths, covers)).await.map_err(|e| e.to_string())?;
    Ok((add_tracks(tracks.clone()), tracks))
}

/// The songs under `paths`, read with their tags (on a blocking thread).
#[cfg(not(target_arch = "wasm32"))]
fn scan(paths: Vec<std::path::PathBuf>, covers: Option<std::path::PathBuf>) -> Vec<Track> {
    let mut files = Vec::new();
    let mut stack = paths;
    while let Some(path) = stack.pop() {
        if path.is_dir() {
            if let Ok(entries) = std::fs::read_dir(&path) {
                stack.extend(entries.filter_map(Result::ok).map(|e| e.path()));
            }
        } else if path.to_str().is_some_and(is_audio) {
            files.push(path);
        }
    }
    files.sort();
    let now = nsh_core::time::unix_ms() as u64;
    files.into_iter().filter_map(|path| track_from_file(&path, now, covers.as_deref())).collect()
}

/// The track a song file is, read with its tags; with `covers`, its
/// embedded cover is kept there (beside the app's data, for rows and the
/// bar). The same file is always the same track (its id is its path's).
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn track_from_file(path: &std::path::Path, now: u64, covers: Option<&std::path::Path>) -> Option<Track> {
    use lofty::file::TaggedFileExt;
    let locator = path.to_str()?.to_owned();
    let id = local_id(&locator);
    let tagged = lofty::read_from_path(path).ok();
    let (title, artist, album, duration_ms) =
        tagged.as_ref().map(read_tags).unwrap_or((None, String::new(), String::new(), None));
    let artwork = tagged.as_ref().and_then(|tagged| {
        let picture = tagged.primary_tag().or_else(|| tagged.first_tag())?.pictures().first()?.clone();
        let file = covers?.join(format!("{}.img", id.trim_start_matches("local:")));
        if !file.exists() {
            std::fs::write(&file, picture.data()).ok()?;
        }
        Some(file.to_str()?.to_owned())
    });
    Some(Track {
        id,
        source: "local".into(),
        title: title.unwrap_or_else(|| title_of(&locator)),
        artist,
        album,
        duration_ms,
        artwork,
        locator,
        added_ms: now,
        entry: None,
    })
}

/// Asks for songs and copies them into the browser; how many were new,
/// and every song picked.
#[cfg(target_arch = "wasm32")]
pub async fn import_local_tracks(_what: Import) -> Result<(usize, Vec<Track>), String> {
    use nsh_core::{file_dialog::FileFilter, picker::FilePickRequest};
    let request = FilePickRequest::new(true, 500)
        .filter(FileFilter::new(t!("library.audio_files"), media_extensions()));
    let files = pick_files(request).await;
    let now = nsh_core::time::unix_ms() as u64;
    let mut tracks = Vec::new();
    for file in files {
        if !is_audio(&file.name) {
            continue;
        }
        let bytes = file.data.bytes().to_vec();
        let id = local_id(&format!("{}:{}", file.name, bytes.len()));
        let key = format!("{}.{}", id.trim_start_matches("local:"), file.name.rsplit('.').next().unwrap_or("mp3"));
        let tags = lofty::probe::Probe::new(std::io::Cursor::new(&bytes))
            .guess_file_type()
            .ok()
            .and_then(|p| p.read().ok());
        let (title, artist, album, duration_ms) =
            tags.as_ref().map(read_tags).unwrap_or((None, String::new(), String::new(), None));
        crate::blobs::put("Music", &key, bytes).await?;
        tracks.push(Track {
            id,
            source: "local".into(),
            title: title.unwrap_or_else(|| title_of(&file.name)),
            artist,
            album,
            duration_ms,
            artwork: None,
            locator: key,
            added_ms: now,
            entry: None,
        });
    }
    Ok((add_tracks(tracks.clone()), tracks))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_audio_files() {
        assert!(is_audio("/a/Song.MP3"));
        assert!(is_audio("x.flac"));
        assert!(!is_audio("cover.jpg"));
        assert!(!is_audio("noext"));
    }

    #[test]
    fn titles_from_names() {
        assert_eq!(title_of("/music/01_Intro.mp3"), "01 Intro");
        assert_eq!(title_of("song"), "song");
    }

    #[test]
    fn local_ids_are_stable() {
        assert_eq!(local_id("/a.mp3"), local_id("/a.mp3"));
        assert_ne!(local_id("/a.mp3"), local_id("/b.mp3"));
    }
}
