//! The player: one queue, one current track, and a session that plays it
//! with the engine its plugin names (the audio player, an embedded web
//! player, or a remote device). Every player UI (the modern bar, the Winamp
//! skin) reads these signals and calls these functions.

mod host;
mod session;

use std::{cell::Cell, cell::RefCell, collections::VecDeque, task::Waker};

use nsh_core::prelude::*;

pub use host::host;

use serde::{Deserialize, Serialize};

use crate::{
    model::{PlayedFrom, Track},
    persist,
    settings::{self, Repeat},
};

/// Where the player is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Idle,
    Loading,
    Playing,
    Paused,
}

/// The page that plays an embedded track, and its bridge script.
#[derive(Clone, Debug, PartialEq)]
pub struct Embed {
    pub url: String,
    pub script: Option<&'static str>,
    pub session: u64,
}

/// What a session is asked to do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Command {
    Pause,
    Resume,
    Seek(u64),
    Volume(f32),
}

#[derive(Clone, Copy)]
struct Store {
    queue: Signal<Vec<Track>>,
    index: Signal<Option<usize>>,
    /// The playlist the queue plays, when it plays one.
    origin: Signal<Option<PlayedFrom>>,
    status: Signal<Status>,
    position: Signal<u64>,
    duration: Signal<Option<u64>>,
    error: Signal<Option<String>>,
    /// Bumped to (re)start playing the current track.
    session: Signal<u64>,
    embed: Signal<Option<Embed>>,
    /// The embedded player's web view.
    web: ElementRef,
    /// What the engine knows of the file: rate, channels, bitrate.
    media: Signal<Media>,
    /// The video playing, and whether it is paused.
    video: Signal<Option<VideoSession>>,
    video_paused: Signal<bool>,
    video_ref: ElementRef,
}

/// A video file playing in the video view.
#[derive(Clone, Debug, PartialEq)]
pub struct VideoSession {
    pub src: String,
    pub session: u64,
}

/// What the audio engine says of the file playing.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Media {
    pub kbps: u32,
    pub sample_rate: u32,
    pub channels: u32,
    /// Anyamp's own engine plays it: the equalizer and balance apply.
    pub processed: bool,
}

const AUTO_EQ: &str = "anyamp.eq.tracks";
/// The queue, its current track and its playlist, kept as they change.
const QUEUE_KEY: &str = "anyamp.player.queue";
/// Where the current track was, kept every few seconds and on pause.
const POSITION_KEY: &str = "anyamp.player.position";
/// How often (ms of the track) the position is kept while it plays.
const POSITION_STEP: u64 = 5000;

#[derive(Default, Serialize, Deserialize)]
struct KeptQueue {
    tracks: Vec<Track>,
    index: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    origin: Option<PlayedFrom>,
}

#[derive(Default, Serialize, Deserialize)]
struct KeptPosition {
    index: Option<usize>,
    ms: u64,
}

thread_local! {
    static STORE: Cell<Option<Store>> = const { Cell::new(None) };
    /// Where the next track to play starts (ms): the place it was left in
    /// the last run, or one sought before it played.
    static RESUME_AT: Cell<Option<u64>> = const { Cell::new(None) };
    static COMMANDS: RefCell<(VecDeque<Command>, Option<Waker>)> = const { RefCell::new((VecDeque::new(), None)) };
}

fn store() -> Store {
    STORE.with(|s| s.get()).expect("player::init runs in the root")
}

pub fn init() {
    // The queue as the last run left it: paused at its place, until the
    // user plays.
    let kept = persist::load::<KeptQueue>(QUEUE_KEY).unwrap_or_default();
    let index = kept.index.filter(|&i| i < kept.tracks.len());
    let at = persist::load::<KeptPosition>(POSITION_KEY)
        .filter(|p| index.is_some() && p.index == index)
        .map_or(0, |p| p.ms);
    let duration = index.and_then(|i| kept.tracks[i].duration_ms);
    let at = duration.map_or(at, |d| at.min(d));
    // A live stream starts where the broadcast is, not where it was left.
    let at = if index.is_some_and(|i| is_live_track(&kept.tracks[i])) { 0 } else { at };
    RESUME_AT.with(|r| r.set((at > 0).then_some(at)));
    let store = Store {
        queue: signal(kept.tracks),
        index: signal(index),
        origin: signal(kept.origin),
        status: signal(Status::Idle),
        position: signal(at),
        duration: signal(duration),
        error: signal(None),
        session: signal(0),
        embed: signal(None),
        web: element_ref(),
        media: signal(Media::default()),
        video: signal(None),
        video_paused: signal(false),
        video_ref: element_ref(),
    };
    STORE.with(|s| s.set(Some(store)));
    // The engine follows volume, balance and the equalizer.
    let params = computed(|| {
        settings::get(|s| crate::audio::dsp::Params { volume: s.volume, balance: s.balance, eq: s.eq.clone() })
    });
    effect(move || crate::audio::set_params(params.get()));
    keep(store);
}

/// Keeps the queue as it changes, and the position every few seconds of
/// play and when it pauses or stops, for the next run.
fn keep(store: Store) {
    effect(move || {
        let kept = KeptQueue { tracks: store.queue.get(), index: store.index.get(), origin: store.origin.get() };
        if kept.tracks.is_empty() {
            persist::remove(QUEUE_KEY);
            persist::remove(POSITION_KEY);
        } else {
            persist::save(QUEUE_KEY, &kept);
        }
    });
    let mark = computed(move || {
        (store.index.get(), store.position.get() / POSITION_STEP, store.status.get() == Status::Playing)
    });
    effect(move || {
        let (index, _, _) = mark.get();
        if index.is_some() {
            persist::save(POSITION_KEY, &KeptPosition { index, ms: store.position.get_untracked() });
        }
    });
}

// --- The equalizer and balance ----------------------------------------------

pub fn media() -> Media {
    store().media.get()
}

pub(crate) fn report_media(media: Media) {
    store().media.set(media);
}

pub fn balance() -> f32 {
    settings::get(|s| s.balance)
}

pub fn set_balance(balance: f32) {
    // Near the middle snaps to it, as Winamp's slider does.
    let b = balance.clamp(-1.0, 1.0);
    let b = if b.abs() < 0.08 { 0.0 } else { b };
    settings::update(|s| s.balance = b);
}

pub fn eq() -> crate::audio::dsp::Eq {
    settings::get(|s| s.eq.clone())
}

/// Changes the equalizer; with Auto on, remembers it for the track playing.
pub fn set_eq(f: impl FnOnce(&mut crate::audio::dsp::Eq)) {
    settings::update(|s| f(&mut s.eq));
    let eq = settings::settings().with_untracked(|s| s.eq.clone());
    if eq.auto
        && let Some(track) = current_untracked()
    {
        let mut saved: std::collections::HashMap<String, (f32, [f32; 10])> =
            crate::persist::load(AUTO_EQ).unwrap_or_default();
        saved.insert(track.id, (eq.preamp, eq.bands));
        crate::persist::save(AUTO_EQ, &saved);
    }
}

/// With Auto on, the track's own equalizer, when it has one.
fn load_auto_eq() {
    let auto = settings::settings().with_untracked(|s| s.eq.auto);
    let Some(track) = current_untracked() else { return };
    if !auto {
        return;
    }
    let saved: std::collections::HashMap<String, (f32, [f32; 10])> =
        crate::persist::load(AUTO_EQ).unwrap_or_default();
    if let Some((preamp, bands)) = saved.get(&track.id) {
        settings::update(|s| {
            s.eq.preamp = *preamp;
            s.eq.bands = *bands;
        });
    }
}

// --- Commands to the session ------------------------------------------------

fn send(command: Command) {
    COMMANDS.with(|c| {
        let mut c = c.borrow_mut();
        // A newer seek or volume replaces one not yet taken.
        if let Some(last) = c.0.back_mut()
            && std::mem::discriminant(last) == std::mem::discriminant(&command)
        {
            *last = command;
        } else {
            c.0.push_back(command);
        }
        if let Some(waker) = c.1.take() {
            waker.wake();
        }
    });
}

/// The next command for the session, once there is one.
pub(crate) fn poll_command(cx: &mut std::task::Context<'_>) -> std::task::Poll<Command> {
    COMMANDS.with(|c| {
        let mut c = c.borrow_mut();
        match c.0.pop_front() {
            Some(command) => std::task::Poll::Ready(command),
            None => {
                c.1 = Some(cx.waker().clone());
                std::task::Poll::Pending
            }
        }
    })
}

fn clear_commands() {
    COMMANDS.with(|c| c.borrow_mut().0.clear());
}

// --- Reading (tracked) -----------------------------------------------------

pub fn current() -> Option<Track> {
    let s = store();
    let index = s.index.get()?;
    s.queue.with(|q| q.get(index).cloned())
}

pub fn current_untracked() -> Option<Track> {
    untracked(current)
}

pub fn queue() -> Vec<Track> {
    store().queue.get()
}

pub fn queue_len() -> usize {
    store().queue.with(Vec::len)
}

pub fn queue_at(index: usize) -> Option<Track> {
    store().queue.with(|q| q.get(index).cloned())
}

pub fn index() -> Option<usize> {
    store().index.get()
}

/// The playlist the queue plays, when it plays one (tracked).
pub fn origin() -> Option<PlayedFrom> {
    store().origin.get()
}

pub fn status() -> Status {
    store().status.get()
}

pub fn is_playing() -> bool {
    matches!(status(), Status::Playing | Status::Loading)
}

pub fn position() -> u64 {
    store().position.get()
}

pub fn duration() -> Option<u64> {
    store().duration.get()
}

/// Played fraction, 0..1.
pub fn progress() -> f32 {
    match duration() {
        Some(d) if d > 0 => (position() as f32 / d as f32).clamp(0.0, 1.0),
        _ => 0.0,
    }
}

pub fn error() -> Option<String> {
    store().error.get()
}

pub fn embed() -> Option<Embed> {
    store().embed.get()
}

/// The video file playing, if one is (tracked).
pub fn video() -> Option<VideoSession> {
    store().video.get()
}

pub(crate) fn set_video(video: Option<VideoSession>) {
    let s = store();
    batch(|| {
        s.video.set(video);
        s.video_paused.set(false);
    });
}

pub(crate) fn video_paused() -> Signal<bool> {
    store().video_paused
}

pub(crate) fn video_ref() -> ElementRef {
    store().video_ref
}

pub fn volume() -> f32 {
    settings::get(|s| s.volume)
}

pub fn shuffle() -> bool {
    settings::get(|s| s.shuffle)
}

pub fn repeat() -> Repeat {
    settings::get(|s| s.repeat)
}

pub(crate) fn web_ref() -> ElementRef {
    store().web
}

// --- Acting -----------------------------------------------------------------

/// Plays `tracks` from `start`, replacing the queue.
pub fn play_list(tracks: Vec<Track>, start: usize) {
    play_from(tracks, start, None);
}

/// Plays `tracks` from `start`, replacing the queue, as playlist `origin`
/// (`None`: tracks picked from elsewhere).
pub fn play_from(tracks: Vec<Track>, start: usize, origin: Option<PlayedFrom>) {
    if tracks.is_empty() {
        return;
    }
    let s = store();
    let start = start.min(tracks.len() - 1);
    batch(|| {
        s.queue.set(tracks);
        s.index.set(Some(start));
        s.origin.set(origin);
        restart();
    });
}

/// Plays one track now, keeping the queue: it goes after the current one.
pub fn play_now(track: Track) {
    let s = store();
    if let Some(at) = s.queue.with_untracked(|q| q.iter().position(|t| t.id == track.id)) {
        batch(|| {
            s.index.set(Some(at));
            restart();
        });
        return;
    }
    let at = s.index.get_untracked().map_or(0, |i| i + 1);
    batch(|| {
        s.queue.update(|q| {
            let at = at.min(q.len());
            q.insert(at, track);
        });
        s.index.set(Some(at));
        restart();
    });
}

/// Adds tracks at the end of the queue.
pub fn enqueue(tracks: Vec<Track>) {
    let s = store();
    let was_empty = s.queue.with_untracked(Vec::is_empty);
    s.queue.update(|q| q.extend(tracks));
    if was_empty {
        play_at(0);
    }
}

/// Plays the queue's track `index`.
pub fn play_at(index: usize) {
    let s = store();
    if s.queue.with_untracked(|q| index < q.len()) {
        batch(|| {
            s.index.set(Some(index));
            restart();
        });
    }
}

/// Removes the queue's track `index`.
pub fn remove_at(index: usize) {
    let s = store();
    let current = s.index.get_untracked();
    if current == Some(index) {
        return;
    }
    batch(|| {
        s.queue.update(|q| {
            if index < q.len() {
                q.remove(index);
            }
        });
        if let Some(c) = current
            && index < c
        {
            s.index.set(Some(c - 1));
        }
    });
}

fn restart() {
    reload();
    crate::history::starting(current_untracked(), store().origin.get_untracked());
}

/// Loads the current track again from its start, in a new session.
fn reload() {
    let s = store();
    RESUME_AT.with(|r| r.set(None));
    clear_commands();
    s.position.set(0);
    s.duration.set(current_untracked().and_then(|t| t.duration_ms));
    s.error.set(None);
    s.media.set(Media::default());
    s.status.set(Status::Loading);
    s.session.update(|n| *n += 1);
    load_auto_eq();
}

pub fn pause() {
    if matches!(store().status.get_untracked(), Status::Playing | Status::Loading) {
        send(Command::Pause);
    }
}

pub fn resume() {
    let s = store();
    match s.status.get_untracked() {
        // A paused stream's connection goes stale (the station drops it, and
        // the player may never say so): a station plays again from a fresh
        // connection, at the live edge, without joining the history again.
        Status::Paused if current_untracked().is_some_and(|t| is_live_track(&t)) => reload(),
        Status::Paused => send(Command::Resume),
        Status::Idle => {
            if s.index.get_untracked().is_some() {
                // From where it was left (the last run, or a seek).
                let at = RESUME_AT.with(Cell::take);
                restart();
                if let Some(at) = at {
                    RESUME_AT.with(|r| r.set(Some(at)));
                    s.position.set(at);
                }
            } else if s.queue.with_untracked(|q| !q.is_empty()) {
                play_at(0);
            }
        }
        _ => {}
    }
}

/// Play or pause.
pub fn toggle() {
    match store().status.get_untracked() {
        Status::Playing | Status::Loading => pause(),
        _ => resume(),
    }
}

/// Stops and forgets where it was.
pub fn stop() {
    let s = store();
    batch(|| {
        s.status.set(Status::Idle);
        s.position.set(0);
        // A new session id with an idle status ends the session's task.
        s.session.update(|n| *n += 1);
    });
}

/// Whether `track` is a live stream (a radio station): no length, no
/// seeking.
pub fn is_live_track(track: &Track) -> bool {
    track.source == crate::radio::SOURCE
}

/// Whether what plays is live (tracked).
pub fn is_live() -> bool {
    current().is_some_and(|t| is_live_track(&t))
}

pub fn seek(ms: u64) {
    if untracked(is_live) {
        return;
    }
    let s = store();
    let ms = s.duration.get_untracked().map_or(ms, |d| ms.min(d));
    s.position.set(ms);
    if s.status.get_untracked() == Status::Idle {
        // Nothing plays: the track starts there when it does.
        RESUME_AT.with(|r| r.set(Some(ms)));
        return;
    }
    send(Command::Seek(ms));
}

/// Seeks to a fraction of the track.
pub fn seek_fraction(fraction: f32) {
    if let Some(d) = store().duration.get_untracked() {
        seek((d as f32 * fraction.clamp(0.0, 1.0)) as u64);
    }
}

pub fn set_volume(volume: f32) {
    let volume = volume.clamp(0.0, 1.0);
    settings::update(|s| s.volume = volume);
    send(Command::Volume(volume));
}

pub fn toggle_shuffle() {
    settings::update(|s| s.shuffle = !s.shuffle);
}

pub fn cycle_repeat() {
    settings::update(|s| {
        s.repeat = match s.repeat {
            Repeat::Off => Repeat::All,
            Repeat::All => Repeat::One,
            Repeat::One => Repeat::Off,
        }
    });
}

fn random_below(n: usize) -> usize {
    let mut b = [0_u8; 4];
    let _ = getrandom::getrandom(&mut b);
    (u32::from_le_bytes(b) as usize) % n.max(1)
}

/// The next track, by the user.
pub fn next() {
    advance(false);
}

/// The previous track, or the start of this one after three seconds.
pub fn previous() {
    let s = store();
    if s.position.get_untracked() > 3000 && !untracked(is_live) {
        seek(0);
        return;
    }
    let len = s.queue.with_untracked(Vec::len);
    if let Some(i) = s.index.get_untracked()
        && len > 0
    {
        let prev = if i == 0 {
            if settings::get(|s| s.repeat) == Repeat::All { len - 1 } else { 0 }
        } else {
            i - 1
        };
        play_at(prev);
    }
}

/// Moves on; `ended` when the track played to its end.
fn advance(ended: bool) {
    let s = store();
    let len = s.queue.with_untracked(Vec::len);
    let Some(i) = s.index.get_untracked() else { return };
    let (shuffle, repeat) = settings::settings().with_untracked(|s| (s.shuffle, s.repeat));
    if ended && repeat == Repeat::One {
        play_at(i);
        return;
    }
    if shuffle && len > 1 {
        let mut next = random_below(len - 1);
        if next >= i {
            next += 1;
        }
        play_at(next);
    } else if i + 1 < len {
        play_at(i + 1);
    } else if repeat == Repeat::All || !ended {
        play_at(0);
    } else {
        batch(|| {
            s.status.set(Status::Idle);
            s.position.set(0);
        });
    }
}

// --- What sessions report ---------------------------------------------------

pub(crate) fn report_status(status: Status) {
    if status == Status::Playing {
        crate::history::started();
    }
    store().status.set(status);
    if status == Status::Playing
        && let Some(at) = RESUME_AT.with(Cell::take)
    {
        seek(at);
    }
}

pub(crate) fn report_position(position: u64, duration: Option<u64>) {
    let s = store();
    batch(|| {
        s.position.set(position);
        if duration.is_some() {
            s.duration.set(duration);
        }
    });
}

pub(crate) fn report_ended() {
    advance(true);
}

pub(crate) fn report_error(message: String) {
    let s = store();
    batch(|| {
        s.status.set(Status::Idle);
        s.error.set(Some(message.clone()));
    });
    crate::ui::toast::error(message);
}

pub(crate) fn set_embed(embed: Option<Embed>) {
    store().embed.set(embed);
}

pub(crate) fn session_signal() -> Signal<u64> {
    store().session
}

pub(crate) fn status_untracked() -> Status {
    store().status.get_untracked()
}

pub(crate) fn position_untracked() -> u64 {
    store().position.get_untracked()
}

pub(crate) fn duration_untracked() -> Option<u64> {
    store().duration.get_untracked()
}

// --- The queue, as the playlist editor edits it ------------------------------

/// Keeps the queue's tracks for which `keep(index, track)` holds; the
/// current track stays current when it stays.
fn retain_queue(keep: impl Fn(usize, &Track) -> bool) {
    let s = store();
    let current = s.index.get_untracked().and_then(|i| s.queue.with_untracked(|q| q.get(i).map(|t| t.id.clone())));
    let mut kept = Vec::new();
    s.queue.with_untracked(|q| {
        for (i, t) in q.iter().enumerate() {
            if keep(i, t) {
                kept.push(t.clone());
            }
        }
    });
    let index = current.and_then(|id| kept.iter().position(|t| t.id == id));
    batch(|| {
        s.queue.set(kept);
        if index.is_none() && s.index.get_untracked().is_some() {
            s.status.set(Status::Idle);
            s.session.update(|n| *n += 1);
        }
        s.index.set(index);
    });
}

/// What separates a track's id from its copy number in [`queue_entries`].
pub const ENTRY_MARK: char = '\u{1}';

/// The queue as a list shows it (tracked): each entry's id made unique by
/// its copy number (`id`, `id\u{1}1`, ...), as a queue may hold a track
/// twice.
pub fn queue_entries() -> Vec<Track> {
    store().queue.with(|q| {
        let mut seen: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
        q.iter()
            .map(|t| {
                let n = seen.entry(t.id.as_str()).or_insert(0);
                let mut entry = t.clone();
                if *n > 0 {
                    entry.id = format!("{}{ENTRY_MARK}{n}", t.id);
                }
                *n += 1;
                entry
            })
            .collect()
    })
}

/// The track an entry of [`queue_entries`] is (its own id back).
pub fn entry_track(mut t: Track) -> Track {
    if let Some((id, _)) = t.id.split_once(ENTRY_MARK) {
        t.id = id.to_owned();
    }
    t
}

/// Where the entries `keys` are in the queue.
pub fn entry_indices(keys: &std::collections::BTreeSet<String>) -> std::collections::BTreeSet<usize> {
    untracked(queue_entries).iter().enumerate().filter(|(_, t)| keys.contains(&t.id)).map(|(i, _)| i).collect()
}

/// The queue's position of entry `key`.
pub fn entry_index(key: &str) -> Option<usize> {
    untracked(queue_entries).iter().position(|t| t.id == key)
}

/// Puts the queue in the order of `keys` (entries of [`queue_entries`]);
/// the current entry stays current.
pub fn reorder_queue(keys: &[String]) {
    let s = store();
    let entries = untracked(queue_entries);
    let order: Vec<usize> = keys.iter().filter_map(|k| entries.iter().position(|t| &t.id == k)).collect();
    if order.len() != entries.len() {
        return;
    }
    let tracks: Vec<Track> = s.queue.with_untracked(|q| order.iter().map(|&i| q[i].clone()).collect());
    let index = s.index.get_untracked().and_then(|cur| order.iter().position(|&i| i == cur));
    batch(|| {
        s.queue.set(tracks);
        s.index.set(index);
    });
}

/// Empties the queue and stops.
pub fn clear_queue() {
    retain_queue(|_, _| false);
    store().origin.set(None);
}

/// Removes the queue's tracks at `indices`.
pub fn remove_many(indices: &std::collections::BTreeSet<usize>) {
    retain_queue(|i, _| !indices.contains(&i));
}

/// Keeps only the queue's tracks at `indices`.
pub fn crop(indices: &std::collections::BTreeSet<usize>) {
    retain_queue(|i, _| indices.contains(&i));
}

/// Removes the second and later copies of a track.
pub fn dedupe() {
    let mut seen = std::collections::HashSet::new();
    let ids: Vec<bool> = store().queue.with_untracked(|q| q.iter().map(|t| seen.insert(t.id.clone())).collect());
    retain_queue(|i, _| ids.get(i).copied().unwrap_or(true));
}

/// How the queue sorts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortBy {
    Title,
    Artist,
    Reverse,
    Random,
}

/// Sorts the queue, keeping the current track current.
pub fn sort_queue(by: SortBy) {
    let s = store();
    let current = s.index.get_untracked().and_then(|i| s.queue.with_untracked(|q| q.get(i).map(|t| t.id.clone())));
    let mut q = s.queue.get_untracked();
    match by {
        SortBy::Title => q.sort_by_key(|t| t.title.to_lowercase()),
        SortBy::Artist => q.sort_by_key(|t| (t.artist.to_lowercase(), t.title.to_lowercase())),
        SortBy::Reverse => q.reverse(),
        SortBy::Random => {
            for i in (1..q.len()).rev() {
                q.swap(i, random_below(i + 1));
            }
        }
    }
    let index = current.and_then(|id| q.iter().position(|t| t.id == id));
    batch(|| {
        s.queue.set(q);
        s.index.set(index);
    });
}

/// The queue's length in time, and whether every track's length is known.
pub fn queue_time() -> (u64, bool) {
    store().queue.with(|q| (q.iter().filter_map(|t| t.duration_ms).sum(), q.iter().all(|t| t.duration_ms.is_some())))
}
