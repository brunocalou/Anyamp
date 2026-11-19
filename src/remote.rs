//! Playlists at the sources: the user's (what they made or saved there) and
//! the ones each source suggests, read when a page asks and kept for the
//! session; and what Anyamp does with them: open, import, save, edit. The
//! sources do the work ([`crate::plugins::Plugin`]'s playlist methods);
//! these functions keep the app's copy in step and tell the user how it
//! went.

use std::{cell::Cell, collections::HashMap};

use nsh_core::prelude::*;

use crate::{
    library,
    model::{RemotePlaylist, Shelf, Track},
    plugins::{self, Plugin},
    ui::toast,
};

/// Something read from a source.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Load<T> {
    #[default]
    Idle,
    Loading,
    Ready(T),
    Failed(String),
}

impl<T> Load<T> {
    pub fn ready(&self) -> Option<&T> {
        match self {
            Load::Ready(v) => Some(v),
            _ => None,
        }
    }
}

/// An open playlist: what the source says of it now, and its tracks.
pub type Opened = (RemotePlaylist, Vec<Track>);

#[derive(Clone, Copy)]
struct Store {
    mine: Signal<HashMap<String, Load<Vec<RemotePlaylist>>>>,
    suggested: Signal<HashMap<String, Load<Vec<Shelf>>>>,
    /// By `source|id`.
    opened: Signal<HashMap<String, Load<Opened>>>,
}

thread_local! {
    static STORE: Cell<Option<Store>> = const { Cell::new(None) };
}

fn store() -> Store {
    STORE.with(|s| s.get()).expect("remote::init runs in the root")
}

pub fn init() {
    STORE.with(|s| {
        s.set(Some(Store { mine: signal(HashMap::new()), suggested: signal(HashMap::new()), opened: signal(HashMap::new()) }))
    });
}

fn key(source: &str, id: &str) -> String {
    format!("{source}|{id}")
}

/// The sources whose playlists Anyamp can show.
pub fn sources() -> Vec<&'static dyn Plugin> {
    plugins::all().into_iter().filter(|p| p.playlist_caps().browse).collect()
}

/// The user's playlists at `source` (tracked).
pub fn mine(source: &str) -> Load<Vec<RemotePlaylist>> {
    store().mine.with(|m| m.get(source).cloned().unwrap_or_default())
}

/// The rows `source` suggests (tracked).
pub fn suggested(source: &str) -> Load<Vec<Shelf>> {
    store().suggested.with(|m| m.get(source).cloned().unwrap_or_default())
}

/// What the app already knows of playlist `id` at `source` (from the
/// user's list or a suggestion), to show while it opens (untracked).
pub fn known(source: &str, id: &str) -> Option<RemotePlaylist> {
    let s = store();
    s.mine
        .with_untracked(|m| m.get(source).and_then(Load::ready).and_then(|l| l.iter().find(|p| p.id == id).cloned()))
        .or_else(|| {
            s.suggested.with_untracked(|m| {
                m.get(source).and_then(Load::ready).and_then(|l| l.iter().flat_map(|s| &s.playlists).find(|p| p.id == id).cloned())
            })
        })
}

/// Playlist `id` at `source` as a queue's origin, named as last read
/// (untracked).
pub fn played_from(source: &str, id: &str) -> crate::model::PlayedFrom {
    let name = untracked(|| opened(source, id).ready().map(|(m, _)| m.name.clone()))
        .filter(|n| !n.is_empty())
        .or_else(|| known(source, id).map(|p| p.name))
        .unwrap_or_default();
    crate::model::PlayedFrom::Remote { source: source.to_owned(), id: id.to_owned(), name }
}

/// Whether playlist `id` is in the user's library at `source` (tracked).
pub fn is_saved(source: &str, id: &str) -> bool {
    store().mine.with(|m| m.get(source).and_then(Load::ready).is_some_and(|l| l.iter().any(|p| p.id == id)))
}

/// Whether `source`'s entry should be read (again).
fn stale<T>(m: &HashMap<String, Load<T>>, source: &str, force: bool) -> bool {
    force || matches!(m.get(source), None | Some(Load::Idle | Load::Failed(_)))
}

/// Reads `source`'s playlists and suggestions, unless they were read
/// already (`force` reads them again).
pub fn load(source: &'static str, force: bool) {
    let Some(plugin) = plugins::by_id(source) else { return };
    let s = store();
    if s.mine.with_untracked(|m| stale(m, source, force)) {
        s.mine.update(|m| {
            m.insert(source.to_owned(), Load::Loading);
        });
        crate::ui::root::spawn_task(async move {
            let answer = match plugin.my_playlists().await {
                Ok(l) => Load::Ready(l),
                Err(e) => Load::Failed(e),
            };
            store().mine.update(|m| {
                m.insert(source.to_owned(), answer);
            });
        });
    }
    if s.suggested.with_untracked(|m| stale(m, source, force)) {
        s.suggested.update(|m| {
            m.insert(source.to_owned(), Load::Loading);
        });
        crate::ui::root::spawn_task(async move {
            let answer = match plugin.suggested_playlists().await {
                Ok(l) => Load::Ready(
                    l.into_iter()
                        .map(|s| Shelf { title: if s.title.is_empty() { t!("playlists.more_for_you") } else { s.title }, ..s })
                        .collect(),
                ),
                Err(e) => Load::Failed(e),
            };
            store().suggested.update(|m| {
                m.insert(source.to_owned(), answer);
            });
        });
    }
}

/// Playlist `id` at `source` as read (tracked).
pub fn opened(source: &str, id: &str) -> Load<Opened> {
    store().opened.with(|m| m.get(&key(source, id)).cloned().unwrap_or_default())
}

/// Reads playlist `id` at `source`, unless it was read (`force` reads it
/// again).
pub fn open(source: &'static str, id: String, force: bool) {
    let Some(plugin) = plugins::by_id(source) else { return };
    let k = key(source, &id);
    let s = store();
    if !force && s.opened.with_untracked(|m| matches!(m.get(&k), Some(Load::Loading | Load::Ready(_)))) {
        return;
    }
    s.opened.update(|m| {
        m.insert(k.clone(), Load::Loading);
    });
    crate::ui::root::spawn_task(async move {
        let answer = match plugin.open_playlist(id).await {
            Ok(v) => Load::Ready(v),
            Err(e) => Load::Failed(e),
        };
        store().opened.update(|m| {
            m.insert(k, answer);
        });
    });
}

/// The playlist's tracks once read, reading them if they were not.
async fn tracks_of(p: &RemotePlaylist) -> Result<Vec<Track>, String> {
    if let Some((_, tracks)) = store().opened.with_untracked(|m| m.get(&key(&p.source, &p.id)).and_then(Load::ready).cloned()) {
        return Ok(tracks);
    }
    let plugin = plugins::by_id(&p.source).ok_or_else(|| t!("playlists.unsupported"))?;
    let opened = plugin.open_playlist(p.id.clone()).await?;
    let tracks = opened.1.clone();
    store().opened.update(|m| {
        m.insert(key(&p.source, &p.id), Load::Ready(opened));
    });
    Ok(tracks)
}

/// The source's name for messages (Local is "Anyamp").
fn name_of(source: &str) -> String {
    plugins::by_id(source).map(|p| p.name().to_owned()).unwrap_or_else(|| source.to_owned())
}

/// Copies the playlist into an Anyamp playlist (a new one, or the one an
/// earlier import made, brought up to date) and opens it.
pub fn import(p: RemotePlaylist) {
    crate::ui::root::spawn_task(async move {
        match tracks_of(&p).await {
            Ok(tracks) => {
                let id = library::import_playlist(&p.name, tracks, &p.source, &p.id);
                toast::success(t!("playlists.imported", name = p.name));
                crate::shell::go(crate::shell::Route::Playlist(id));
            }
            Err(e) => toast::error(e),
        }
    });
}

/// Plays the playlist from `start` (shuffled when `shuffle`).
pub fn play(p: RemotePlaylist, shuffle: bool) {
    crate::ui::root::spawn_task(async move {
        match tracks_of(&p).await {
            Ok(tracks) if !tracks.is_empty() => {
                crate::settings::update(|s| s.shuffle = shuffle);
                let start = if shuffle { (nsh_core::time::unix_ms() as usize) % tracks.len() } else { 0 };
                let from = crate::model::PlayedFrom::Remote { source: p.source.clone(), id: p.id.clone(), name: p.name.clone() };
                crate::player::play_from(tracks, start, Some(from));
            }
            Ok(_) => toast::info(t!("playlists.empty_remote")),
            Err(e) => toast::error(e),
        }
    });
}

/// Saves the playlist in the user's library at its source, or takes it out.
pub fn follow(p: RemotePlaylist, on: bool) {
    let Some(plugin) = plugins::by_id(&p.source) else { return };
    // The app shows the outcome at once and puts it back if the source says no.
    let before = store().mine.with_untracked(|m| m.get(&p.source).cloned());
    set_saved(&p, on);
    crate::ui::root::spawn_task(async move {
        match plugin.follow_playlist(p.id.clone(), on).await {
            Ok(()) => toast::success(if on {
                t!("playlists.saved_toast", name = name_of(&p.source))
            } else {
                t!("playlists.unsaved_toast", name = name_of(&p.source))
            }),
            Err(e) => {
                store().mine.update(|m| {
                    if let Some(before) = before {
                        m.insert(p.source.clone(), before);
                    }
                });
                toast::error(e);
            }
        }
    });
}

fn set_saved(p: &RemotePlaylist, on: bool) {
    store().mine.update(|m| {
        if let Some(Load::Ready(list)) = m.get_mut(&p.source) {
            list.retain(|x| x.id != p.id);
            if on {
                list.push(RemotePlaylist { saved: true, ..p.clone() });
            }
        }
    });
}

/// Adds tracks of `source` to its playlist `id` (named `name`).
pub fn add_tracks(source: &str, id: &str, name: &str, tracks: Vec<Track>) {
    let Some(plugin) = plugins::by_id(source) else { return };
    let tracks: Vec<Track> = tracks.into_iter().filter(|t| t.source == source).collect();
    if tracks.is_empty() {
        return;
    }
    let (source, id, name) = (plugin.id(), id.to_owned(), name.to_owned());
    crate::ui::root::spawn_task(async move {
        match plugin.add_to_playlist(id.clone(), tracks).await {
            Ok(()) => {
                toast::success(t!("playlists.added_to", name = name));
                // Read again, for the entries' ids.
                if store().opened.with_untracked(|m| m.contains_key(&key(source, &id))) {
                    open(source, id, true);
                }
            }
            Err(e) => toast::error(e),
        }
    });
}

/// Takes entries (tracks read from it) out of playlist `id` at `source`.
pub fn remove_tracks(source: &'static str, id: String, tracks: Vec<Track>) {
    let Some(plugin) = plugins::by_id(source) else { return };
    let k = key(source, &id);
    let before = store().opened.with_untracked(|m| m.get(&k).cloned());
    // Gone from the list at once; back if the source says no.
    let gone: Vec<(String, Option<String>)> = tracks.iter().map(|t| (t.id.clone(), t.entry.clone())).collect();
    store().opened.update(|m| {
        if let Some(Load::Ready((meta, list))) = m.get_mut(&k) {
            list.retain(|t| !gone.iter().any(|(tid, entry)| *tid == t.id && *entry == t.entry));
            meta.count = Some(list.len());
        }
    });
    crate::ui::root::spawn_task(async move {
        if let Err(e) = plugin.remove_from_playlist(id, tracks).await {
            if let Some(before) = before {
                store().opened.update(|m| {
                    m.insert(k, before);
                });
            }
            toast::error(e);
        }
    });
}

/// Makes a playlist at `source` and opens it.
pub fn create(source: &'static str, name: String) {
    let Some(plugin) = plugins::by_id(source) else { return };
    crate::ui::root::spawn_task(async move {
        match plugin.create_playlist(name).await {
            Ok(p) => {
                store().mine.update(|m| {
                    if let Some(Load::Ready(list)) = m.get_mut(source) {
                        list.insert(0, p.clone());
                    }
                });
                store().opened.update(|m| {
                    m.insert(key(source, &p.id), Load::Ready((p.clone(), Vec::new())));
                });
                crate::shell::go(crate::shell::Route::RemotePlaylist(source.to_owned(), p.id));
            }
            Err(e) => toast::error(e),
        }
    });
}

/// Renames playlist `id` at `source`.
pub fn rename(source: &'static str, id: String, name: String) {
    let Some(plugin) = plugins::by_id(source) else { return };
    let name = name.trim().to_owned();
    if name.is_empty() {
        return;
    }
    let old = store().opened.with_untracked(|m| m.get(&key(source, &id)).and_then(Load::ready).map(|(p, _)| p.name.clone()));
    let id2 = id.clone();
    let set = move |name: &str| {
        let s = store();
        s.mine.update(|m| {
            if let Some(Load::Ready(list)) = m.get_mut(source) {
                list.iter_mut().filter(|p| p.id == id).for_each(|p| p.name = name.to_owned());
            }
        });
        s.opened.update(|m| {
            if let Some(Load::Ready((meta, _))) = m.get_mut(&key(source, &id)) {
                meta.name = name.to_owned();
            }
        });
    };
    set(&name);
    crate::ui::root::spawn_task(async move {
        if let Err(e) = plugin.rename_playlist(id2, name).await {
            if let Some(old) = old {
                set(&old);
            }
            toast::error(e);
        }
    });
}

/// Deletes playlist `id` at `source` (after the page asked).
pub fn delete(source: &'static str, id: String) {
    let Some(plugin) = plugins::by_id(source) else { return };
    crate::ui::root::spawn_task(async move {
        match plugin.delete_playlist(id.clone()).await {
            Ok(()) => {
                store().mine.update(|m| {
                    if let Some(Load::Ready(list)) = m.get_mut(source) {
                        list.retain(|p| p.id != id);
                    }
                });
                crate::shell::go(crate::shell::Route::Playlists);
                toast::success(t!("playlists.deleted"));
            }
            Err(e) => toast::error(e),
        }
    });
}
