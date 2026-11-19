//! Recently played: every track the user started in Anyamp, and what the
//! sources remember the user played (in Anyamp or in their own apps), in
//! one timeline, newest first, kept in storage.
//!
//! A play Anyamp started is recorded once it plays (not when it fails to
//! load). A source's history ([`crate::plugins::Plugin::recently_played`])
//! is read when the page opens: a play the source reports that Anyamp
//! itself made (a Spotify track played here also shows in Spotify's
//! history) is matched to Anyamp's record instead of being listed twice;
//! the rest join the timeline. The signals stay private; these functions
//! are the only writers.

use std::{
    cell::{Cell, RefCell},
    collections::{BTreeSet, HashMap},
};

use nsh_core::prelude::*;
use serde::{Deserialize, Serialize};

use crate::{
    model::{PlayedFrom, RecentPlay, Track, new_id},
    persist, player, plugins,
};

const KEY: &str = "anyamp.history";
/// Most plays kept.
const MAX: usize = 2000;
/// How long a source's history is trusted before it is read again.
const RESYNC_MS: u64 = 2 * 60 * 1000;
const DAY_MS: u64 = 24 * 60 * 60 * 1000;
const MINUTE_MS: u64 = 60 * 1000;

/// One play of a track.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Play {
    /// Unique among plays.
    pub key: String,
    pub track: Track,
    /// When it started (ms since the epoch); for `day_only` plays, an
    /// estimate within that day.
    pub at_ms: u64,
    /// The source told the day, not the time.
    #[serde(default)]
    pub day_only: bool,
    /// Anyamp played it.
    #[serde(default)]
    pub in_app: bool,
    /// The source's own record of this play (its time as the source gives
    /// it), once read: the next read knows it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_ms: Option<u64>,
    /// Removed by the user: kept (unseen) so the source's copy does not
    /// come back on the next read.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    /// The playlist it played from, when Anyamp played it from one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<PlayedFrom>,
}

#[derive(Clone, Copy)]
struct Store {
    plays: Signal<Vec<Play>>,
    /// The sources being read now.
    syncing: Signal<BTreeSet<&'static str>>,
}

thread_local! {
    static STORE: Cell<Option<Store>> = const { Cell::new(None) };
    /// The track just started, and its playlist, recorded once it plays.
    static PENDING: RefCell<Option<(Track, Option<PlayedFrom>)>> = const { RefCell::new(None) };
    /// When each source's history was last read.
    static SYNCED: RefCell<HashMap<&'static str, u64>> = RefCell::new(HashMap::new());
}

fn store() -> Store {
    STORE.with(|s| s.get()).expect("history::init runs in the root")
}

pub fn init() {
    let plays = signal(persist::load::<Vec<Play>>(KEY).unwrap_or_default());
    STORE.with(|s| s.set(Some(Store { plays, syncing: signal(BTreeSet::new()) })));
}

fn save() {
    store().plays.with_untracked(|p| persist::save(KEY, p));
}

fn now() -> u64 {
    nsh_core::time::unix_ms() as u64
}

// --- Recording ----------------------------------------------------------------

/// The player starts `track`, from playlist `origin` (recorded once it
/// plays).
pub(crate) fn starting(track: Option<Track>, origin: Option<PlayedFrom>) {
    PENDING.with(|p| *p.borrow_mut() = track.map(|t| (t, origin)));
}

/// The track started last now plays: it joins the history.
pub(crate) fn started() {
    let Some((track, origin)) = PENDING.with(|p| p.borrow_mut().take()) else { return };
    record(track, origin, now());
}

fn record(track: Track, origin: Option<PlayedFrom>, at_ms: u64) {
    let track = Track { entry: None, ..player::entry_track(track) };
    store().plays.update(|plays| {
        plays.insert(0, Play { key: new_id(), track, at_ms, day_only: false, in_app: true, source_ms: None, hidden: false, origin });
        plays.truncate(MAX);
    });
    save();
}

// --- Reading ------------------------------------------------------------------

/// Every play the user sees, newest first (tracked).
pub fn plays() -> Vec<Play> {
    store().plays.with(|p| p.iter().filter(|p| !p.hidden).cloned().collect())
}

/// A playlist played lately: its last play, and a cover from its tracks.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayedList {
    pub origin: PlayedFrom,
    pub last: Play,
    pub artwork: Option<String>,
}

/// The playlists Anyamp played from, each once, the last played first
/// (tracked); at most `max`.
pub fn playlists(max: usize) -> Vec<PlayedList> {
    store().plays.with(|plays| {
        let mut lists: Vec<PlayedList> = Vec::new();
        for p in plays.iter().filter(|p| !p.hidden) {
            let Some(origin) = &p.origin else { continue };
            if let Some(l) = lists.iter_mut().find(|l| l.origin.key() == origin.key()) {
                if l.artwork.is_none() {
                    l.artwork = p.track.artwork.clone();
                }
            } else if lists.len() < max {
                lists.push(PlayedList { origin: origin.clone(), last: p.clone(), artwork: p.track.artwork.clone() });
            }
        }
        lists
    })
}

/// Whether any source is being read (tracked).
pub fn syncing() -> bool {
    store().syncing.with(|s| !s.is_empty())
}

/// A play as a list row: its track, with an id unique to the play (the
/// lists key rows by id; [`player::entry_track`] gives the track back).
pub fn row(play: &Play) -> Track {
    let mut t = play.track.clone();
    t.id = format!("{}{}{}", t.id, player::ENTRY_MARK, play.key);
    t
}

/// The play a row of [`row`] is (untracked).
pub fn play_of(row_id: &str) -> Option<Play> {
    let key = row_id.rsplit_once(player::ENTRY_MARK)?.1;
    store().plays.with_untracked(|p| p.iter().find(|p| p.key == key).cloned())
}

/// When a play was, as a list shows it: `14:32` today, `Yesterday 09:10`,
/// `Mon 21:05` this week, `Nov 3` before; the day alone when the source
/// told no more.
pub fn when(play: &Play) -> String {
    let Some((day, time)) = moment(play.at_ms, play.day_only, now()) else { return String::new() };
    let day = match day {
        Day::Today => match time {
            Some(time) => return time,
            None => t!("history.today"),
        },
        Day::Yesterday => t!("history.yesterday"),
        Day::Weekday(n) => t!(&format!("history.weekday_{n}")),
        Day::Date { day, month, year: None } => t!("history.date", day = day, month = t!(&format!("history.month_{month}"))),
        Day::Date { day, month, year: Some(year) } => {
            t!("history.date_year", day = day, month = t!(&format!("history.month_{month}")), year = year)
        }
    };
    match time {
        Some(time) => format!("{day} {time}"),
        None => day,
    }
}

/// The day a time was, as the list names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Day {
    Today,
    Yesterday,
    /// Within the last week: 0 is Monday.
    Weekday(u32),
    /// Before: the year only when it is not this one.
    Date { day: u32, month: u32, year: Option<i32> },
}

/// The day of `at_ms` (local time) seen at `now_ms`, and its time (`14:32`)
/// unless the source told the day only or it is over a week ago.
fn moment(at_ms: u64, day_only: bool, now_ms: u64) -> Option<(Day, Option<String>)> {
    use chrono::{Datelike, Local, TimeZone, Timelike};
    let at = Local.timestamp_millis_opt(at_ms as i64).single()?;
    let now = Local.timestamp_millis_opt(now_ms as i64).single()?;
    let days = (now.date_naive() - at.date_naive()).num_days();
    let day = match days {
        ..=0 => Day::Today,
        1 => Day::Yesterday,
        2..=6 => Day::Weekday(at.weekday().num_days_from_monday()),
        _ => Day::Date { day: at.day(), month: at.month(), year: (at.year() != now.year()).then_some(at.year()) },
    };
    let time = (!day_only && days < 7).then(|| format!("{:02}:{:02}", at.hour(), at.minute()));
    Some((day, time))
}

// --- Changing -----------------------------------------------------------------

/// Removes the plays of rows `row_ids` ([`row`]).
pub fn remove(row_ids: &BTreeSet<String>) {
    let keys: BTreeSet<&str> = row_ids.iter().filter_map(|id| id.rsplit_once(player::ENTRY_MARK).map(|(_, k)| k)).collect();
    forget(|p| keys.contains(p.key.as_str()));
}

/// Empties the history.
pub fn clear() {
    forget(|_| true);
}

/// Takes away the plays `which` picks: those a source also remembers stay
/// hidden, so the next read does not bring them back.
fn forget(which: impl Fn(&Play) -> bool) {
    store().plays.update(|plays| {
        plays.retain_mut(|p| {
            if !which(p) {
                return true;
            }
            p.hidden = true;
            p.source_ms.is_some()
        });
    });
    save();
}

// --- The sources' histories ------------------------------------------------

/// Reads every ready source's history into the timeline, unless it was
/// read in the last minutes (`force` reads it again). Errors are told
/// only when `force` (the user asked).
pub fn sync(force: bool) {
    let at = now();
    for plugin in plugins::all() {
        let source = plugin.id();
        if !plugin.ready() || store().syncing.with_untracked(|s| s.contains(source)) {
            continue;
        }
        let fresh = SYNCED.with(|s| s.borrow().get(source).is_some_and(|&t| at.saturating_sub(t) < RESYNC_MS));
        if fresh && !force {
            continue;
        }
        let Some(read) = plugin.recently_played() else { continue };
        SYNCED.with(|s| s.borrow_mut().insert(source, at));
        store().syncing.update(|s| {
            s.insert(source);
        });
        crate::ui::root::spawn_task(async move {
            match read.await {
                Ok(remote) => {
                    let n = remote.len();
                    let mut added = 0;
                    store().plays.update(|plays| added = merge(plays, source, remote, now()));
                    save();
                    log::info!("history: {source} reported {n} plays, {added} new");
                }
                Err(e) => {
                    SYNCED.with(|s| s.borrow_mut().remove(source));
                    log::warn!("history: {source}: {e}");
                    if force {
                        crate::ui::toast::error(t!("history.sync_failed", name = plugin.name(), reason = e));
                    }
                }
            }
            store().syncing.update(|s| {
                s.remove(source);
            });
        });
    }
}

/// The same song: the same id, or (a source may answer with another
/// release of it) the same title and artist at the same source.
fn same(a: &Track, b: &Track) -> bool {
    a.id == b.id
        || (a.source == b.source
            && !a.title.is_empty()
            && a.title.to_lowercase() == b.title.to_lowercase()
            && a.artist.to_lowercase() == b.artist.to_lowercase())
}

/// Puts `source`'s history (newest first) into `plays`: what is known
/// already stays as it is, a play Anyamp made is matched to its record,
/// the rest is added. How many were added.
fn merge(plays: &mut Vec<Play>, source: &str, remote: Vec<RecentPlay>, now_ms: u64) -> usize {
    let mut new: Vec<Play> = Vec::new();
    // Where the play before (newer) in the source's list was: a play the
    // source gives only the day of goes just under it.
    let mut upper = now_ms;
    for r in remote {
        let mine = |p: &Play| p.track.source == source && same(&p.track, &r.track);
        if let Some(p) = plays.iter().chain(new.iter()).find(|p| mine(p) && p.source_ms == Some(r.at_ms)) {
            upper = p.at_ms;
            continue;
        }
        // Anyamp's own play this record is of: one not matched yet, from
        // a minute before the source's time (sources record a play once
        // it has gone on for a while) to the end of the song and then some.
        let matched = if r.day_only {
            plays.iter_mut().filter(|p| p.in_app && p.source_ms.is_none() && mine(p) && p.at_ms >= r.at_ms && p.at_ms < r.at_ms + DAY_MS).max_by_key(|p| p.at_ms)
        } else {
            plays
                .iter_mut()
                .filter(|p| {
                    let length = p.track.duration_ms.unwrap_or(10 * MINUTE_MS);
                    p.in_app && p.source_ms.is_none() && mine(p) && r.at_ms + MINUTE_MS >= p.at_ms && r.at_ms <= p.at_ms + length + 15 * MINUTE_MS
                })
                .min_by_key(|p| r.at_ms.abs_diff(p.at_ms))
        };
        if let Some(p) = matched {
            p.source_ms = Some(r.at_ms);
            upper = p.at_ms;
            continue;
        }
        let at_ms = if r.day_only { upper.saturating_sub(MINUTE_MS).min(r.at_ms + DAY_MS - 1).min(now_ms).max(r.at_ms) } else { r.at_ms };
        upper = at_ms;
        new.push(Play {
            key: new_id(),
            track: Track { entry: None, ..r.track },
            at_ms,
            day_only: r.day_only,
            in_app: false,
            source_ms: Some(r.at_ms),
            hidden: false,
            origin: None,
        });
    }
    let added = new.len();
    if added > 0 {
        plays.extend(new);
        plays.sort_by_key(|p| std::cmp::Reverse(p.at_ms));
        plays.truncate(MAX);
    }
    added
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(id: &str, title: &str) -> Track {
        Track {
            id: format!("spotify:{id}"),
            source: "spotify".into(),
            title: title.into(),
            artist: "Artist".into(),
            duration_ms: Some(3 * MINUTE_MS),
            ..Track::default()
        }
    }

    fn in_app(t: Track, at_ms: u64) -> Play {
        Play { key: new_id(), track: t, at_ms, day_only: false, in_app: true, source_ms: None, hidden: false, origin: None }
    }

    fn remote(t: Track, at_ms: u64, day_only: bool) -> RecentPlay {
        RecentPlay { track: t, at_ms, day_only }
    }

    const T0: u64 = 1_700_000_000_000;

    #[test]
    fn a_play_made_here_is_not_listed_twice() {
        let mut plays = vec![in_app(track("a", "A"), T0)];
        // The source records it a little after it started.
        let added = merge(&mut plays, "spotify", vec![remote(track("a", "A"), T0 + 40_000, false)], T0 + DAY_MS);
        assert_eq!(added, 0);
        assert_eq!(plays.len(), 1);
        assert_eq!(plays[0].source_ms, Some(T0 + 40_000));
        assert!(plays[0].in_app);
    }

    #[test]
    fn plays_elsewhere_join_the_timeline_in_order() {
        let mut plays = vec![in_app(track("a", "A"), T0 + 10 * MINUTE_MS)];
        let added = merge(
            &mut plays,
            "spotify",
            vec![remote(track("b", "B"), T0 + 20 * MINUTE_MS, false), remote(track("c", "C"), T0, false)],
            T0 + DAY_MS,
        );
        assert_eq!(added, 2);
        let order: Vec<&str> = plays.iter().map(|p| p.track.title.as_str()).collect();
        assert_eq!(order, ["B", "A", "C"]);
        assert!(!plays[0].in_app && plays[1].in_app);
    }

    #[test]
    fn reading_again_adds_nothing_new() {
        let mut plays = Vec::new();
        let history = vec![remote(track("a", "A"), T0 + 5 * MINUTE_MS, false), remote(track("a", "A"), T0, false)];
        assert_eq!(merge(&mut plays, "spotify", history.clone(), T0 + DAY_MS), 2);
        assert_eq!(merge(&mut plays, "spotify", history, T0 + DAY_MS), 0);
        assert_eq!(plays.len(), 2);
    }

    #[test]
    fn a_removed_play_stays_away() {
        let mut plays = Vec::new();
        let history = vec![remote(track("a", "A"), T0, false)];
        merge(&mut plays, "spotify", history.clone(), T0 + DAY_MS);
        plays[0].hidden = true;
        assert_eq!(merge(&mut plays, "spotify", history, T0 + DAY_MS), 0);
    }

    #[test]
    fn another_release_of_the_song_matches() {
        let mut plays = vec![in_app(track("a", "Song"), T0)];
        let added = merge(&mut plays, "spotify", vec![remote(track("relinked", "Song"), T0 + MINUTE_MS, false)], T0 + DAY_MS);
        assert_eq!(added, 0);
    }

    #[test]
    fn day_only_plays_go_under_the_newer_ones() {
        let day = T0 - T0 % DAY_MS;
        let mut plays = vec![in_app(track("a", "A"), day + 12 * 60 * MINUTE_MS)];
        // The source lists, that day, newest first: B (elsewhere), A (here), C.
        let added = merge(
            &mut plays,
            "spotify",
            vec![remote(track("b", "B"), day, true), remote(track("a", "A"), day, true), remote(track("c", "C"), day, true)],
            day + 20 * 60 * MINUTE_MS,
        );
        assert_eq!(added, 2);
        let order: Vec<&str> = plays.iter().map(|p| p.track.title.as_str()).collect();
        assert_eq!(order, ["B", "A", "C"]);
        assert!(plays.iter().all(|p| p.at_ms >= day && p.at_ms < day + DAY_MS));
        assert!(plays[0].day_only && !plays[1].day_only);
    }

    #[test]
    fn moments_say_when() {
        use chrono::{Local, TimeZone};
        let now = Local.with_ymd_and_hms(2026, 11, 15, 18, 0, 0).unwrap().timestamp_millis() as u64;
        let at = |y: i32, m: u32, d: u32| Local.with_ymd_and_hms(y, m, d, 9, 5, 0).unwrap().timestamp_millis() as u64;
        let time = Some("09:05".to_owned());
        assert_eq!(moment(at(2026, 11, 15), false, now), Some((Day::Today, time.clone())));
        assert_eq!(moment(at(2026, 11, 14), false, now), Some((Day::Yesterday, time.clone())));
        assert_eq!(moment(at(2026, 11, 14), true, now), Some((Day::Yesterday, None)));
        // 11 November 2026 is a Wednesday.
        assert_eq!(moment(at(2026, 11, 11), false, now), Some((Day::Weekday(2), time)));
        assert_eq!(moment(at(2026, 11, 1), false, now), Some((Day::Date { day: 1, month: 11, year: None }, None)));
        assert_eq!(moment(at(2025, 12, 30), false, now), Some((Day::Date { day: 30, month: 12, year: Some(2025) }, None)));
    }
}
