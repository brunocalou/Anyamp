//! The music on this computer, found by looking through the user's folders
//! (as Spotify's "Local Files" does): every song file under the home folder
//! (Music, Downloads, Desktop, Documents and the rest, nested folders too),
//! not the whole disk. Search's Local tab lists them before anything is
//! typed, and its query filters them.
//!
//! The scan runs on a blocking thread, one top-level folder at a time, so
//! songs show as each folder is done (Music first). What it found is kept,
//! so the next start lists the songs at once while the scan looks again.
//! It starts when the Local tab first shows, not at launch: on macOS the
//! system asks the user before an app reads Desktop, Documents and
//! Downloads, and that question should follow the user's own action.
//!
//! Left out: hidden folders, the system's and apps' own (`~/Library`,
//! `AppData`, app bundles, photo libraries), code trees (`node_modules`,
//! `target`, `.git`, virtual environments) and files under 100 KB (the
//! sounds of games and projects, not songs). On the web there is no
//! folder to look in: the songs the user added are the local ones.

use nsh_core::prelude::*;

use crate::model::Track;

/// Where what the scan found is kept between runs.
#[cfg(not(target_arch = "wasm32"))]
const FOUND_KEY: &str = "anyamp.local.found";

/// Smallest song file: shorter files are interface and game sounds.
#[cfg(not(target_arch = "wasm32"))]
const MIN_BYTES: u64 = 100 * 1024;

#[derive(Clone, Copy)]
struct Store {
    found: Signal<Vec<Track>>,
    scanning: Signal<bool>,
    started: Stored<bool>,
}

thread_local! {
    static STORE: std::cell::Cell<Option<Store>> = const { std::cell::Cell::new(None) };
}

fn store() -> Store {
    STORE.with(|s| match s.get() {
        Some(s) => s,
        None => {
            #[cfg(not(target_arch = "wasm32"))]
            let kept: Vec<Track> = crate::persist::load(FOUND_KEY).unwrap_or_default();
            #[cfg(target_arch = "wasm32")]
            let kept: Vec<Track> = Vec::new();
            let made = crate::ui::root::run(|| Store { found: signal(kept), scanning: signal(false), started: stored(false) });
            s.set(Some(made));
            made
        }
    })
}

/// Whether this platform has folders to look through.
pub fn available() -> bool {
    cfg!(not(target_arch = "wasm32"))
}

/// The songs found in the user's folders (tracked).
pub fn found() -> Vec<Track> {
    store().found.get()
}

/// Whether a scan is running (tracked).
pub fn scanning() -> bool {
    store().scanning.get()
}

/// Every local song: the library's own, then those found in the folders
/// that it does not hold (tracked).
pub fn all() -> Vec<Track> {
    let mut all: Vec<Track> = crate::library::tracks().into_iter().filter(|t| t.source == "local").collect();
    let held: std::collections::HashSet<String> = all.iter().map(|t| t.id.clone()).collect();
    all.extend(found().into_iter().filter(|t| !held.contains(&t.id)));
    all
}

/// The local songs whose title, artist, album or file name has every word
/// of `query` (tracked). An empty query is all of them.
pub fn filter(query: &str) -> Vec<Track> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    all()
        .into_iter()
        .filter(|t| {
            let hay = format!("{} {} {} {}", t.title, t.artist, t.album, file_name(&t.locator)).to_lowercase();
            words.iter().all(|w| hay.contains(w.as_str()))
        })
        .collect()
}

fn file_name(locator: &str) -> &str {
    locator.rsplit(['/', '\\']).next().unwrap_or(locator)
}

/// Looks through the folders once per run (later calls do nothing).
pub fn start() {
    let s = store();
    if s.started.get() || !available() {
        return;
    }
    s.started.replace(true);
    rescan();
}

/// Looks through the folders again, the list growing as each one is done.
pub fn rescan() {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let s = store();
        if s.scanning.get_untracked() {
            return;
        }
        s.scanning.set(true);
        crate::ui::root::spawn_task(async move {
            let roots = blocking(roots).await.unwrap_or_default();
            let now = nsh_core::time::unix_ms() as u64;
            let covers = crate::blobs::folder("Covers");
            let mut fresh: Vec<Track> = Vec::new();
            for root in roots {
                let covers = covers.clone();
                let found = blocking(move || scan_folder(root, now, covers)).await.unwrap_or_default();
                if found.is_empty() {
                    continue;
                }
                fresh.extend(found);
                // What was kept from before stays listed until the scan
                // is done; what is new shows now.
                let shown = merged(&fresh, &s.found.get_untracked());
                s.found.set(shown);
            }
            // Done: exactly what is there now (deleted files are gone).
            fresh.sort_by(|a, b| a.locator.cmp(&b.locator));
            fresh.dedup_by(|a, b| a.id == b.id);
            crate::persist::save(FOUND_KEY, &fresh);
            s.found.set(fresh);
            s.scanning.set(false);
        });
    }
}

/// `fresh`, then what `kept` has that it does not (yet).
#[cfg(not(target_arch = "wasm32"))]
fn merged(fresh: &[Track], kept: &[Track]) -> Vec<Track> {
    let ids: std::collections::HashSet<&str> = fresh.iter().map(|t| t.id.as_str()).collect();
    fresh.iter().cloned().chain(kept.iter().filter(|t| !ids.contains(t.id.as_str())).cloned()).collect()
}

/// The home folder's folders to look in, Music first, then Downloads,
/// Desktop and Documents, then the rest; and the home folder's own songs.
#[cfg(not(target_arch = "wasm32"))]
fn roots() -> Vec<std::path::PathBuf> {
    use std::path::PathBuf;
    // `ANYAMP_SCAN_HOME` stands for the home folder (the tests' own folder).
    let Some(home) = std::env::var_os("ANYAMP_SCAN_HOME")
        .or_else(|| std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }))
        .map(PathBuf::from)
    else {
        return Vec::new();
    };
    let first = ["Music", "Downloads", "Desktop", "Documents"];
    let mut roots: Vec<PathBuf> = first.iter().map(|n| home.join(n)).filter(|p| p.is_dir()).collect();
    if let Ok(entries) = std::fs::read_dir(&home) {
        let mut rest: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .filter(|e| e.file_name().to_str().is_some_and(|n| !first.contains(&n) && !skipped(n)))
            .map(|e| e.path())
            .collect();
        rest.sort();
        roots.extend(rest);
    }
    // The songs right in the home folder, not its folders (`scan_folder`
    // on it alone would go through them all again).
    roots.push(home.join(".anyamp-home-files"));
    roots
}

/// A folder the scan does not go into, by name.
#[cfg(not(target_arch = "wasm32"))]
fn skipped(name: &str) -> bool {
    const NAMES: [&str; 14] = [
        "Library",
        "Applications",
        "AppData",
        "node_modules",
        "target",
        "build",
        "dist",
        "vendor",
        "venv",
        "site-packages",
        "Pods",
        "DerivedData",
        "$RECYCLE.BIN",
        "System Volume Information",
    ];
    const BUNDLES: [&str; 8] =
        [".app", ".photoslibrary", ".musiclibrary", ".tvlibrary", ".bundle", ".framework", ".logicx", ".band"];
    name.starts_with('.') || NAMES.contains(&name) || BUNDLES.iter().any(|b| name.ends_with(b))
}

/// The songs under `root` (the home folder's own files when `root` is the
/// marker [`roots`] adds), their covers kept in `covers`.
#[cfg(not(target_arch = "wasm32"))]
fn scan_folder(root: std::path::PathBuf, now: u64, covers: Option<std::path::PathBuf>) -> Vec<Track> {
    let mut files = Vec::new();
    let only_files = root.file_name().is_some_and(|n| n == ".anyamp-home-files");
    let mut stack = vec![if only_files { root.parent().map(|p| p.to_path_buf()).unwrap_or_default() } else { root }];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.filter_map(Result::ok) {
            let Ok(kind) = entry.file_type() else { continue };
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            // Links are not followed: they loop, or lead out of the home folder.
            if kind.is_dir() {
                if !only_files && !skipped(name) {
                    stack.push(entry.path());
                }
            } else if kind.is_file()
                && crate::library::is_song_name(name)
                && entry.metadata().is_ok_and(|m| m.len() >= MIN_BYTES)
            {
                files.push(entry.path());
            }
        }
    }
    files.sort();
    files.into_iter().filter_map(|path| crate::library::track_from_file(&path, now, covers.as_deref())).collect()
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn skips_hidden_system_and_code_folders() {
        for name in [".git", ".cache", "Library", "AppData", "node_modules", "Photos Library.photoslibrary", "Xcode.app"] {
            assert!(skipped(name), "{name}");
        }
        for name in ["Music", "Downloads", "Shows", "Projects"] {
            assert!(!skipped(name), "{name}");
        }
    }

    #[test]
    fn finds_songs_in_nested_folders_and_leaves_short_sounds() {
        let dir = std::env::temp_dir().join(format!("anyamp-scan-{}", std::process::id()));
        let nested = dir.join("Albums/Band/Disc 1");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::create_dir_all(dir.join("node_modules/pkg")).unwrap();
        std::fs::write(nested.join("01 Song.mp3"), vec![0_u8; 200 * 1024]).unwrap();
        std::fs::write(dir.join("click.wav"), vec![0_u8; 2 * 1024]).unwrap();
        std::fs::write(dir.join("node_modules/pkg/song.mp3"), vec![0_u8; 200 * 1024]).unwrap();
        std::fs::write(dir.join("notes.txt"), vec![0_u8; 200 * 1024]).unwrap();
        let found = scan_folder(dir.clone(), 0, None);
        std::fs::remove_dir_all(&dir).ok();
        let titles: Vec<&str> = found.iter().map(|t| t.title.as_str()).collect();
        assert_eq!(titles, ["01 Song"]);
    }
}
