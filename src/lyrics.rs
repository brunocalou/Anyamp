//! Lyrics for whatever plays, from any source: LRCLIB (lrclib.net), an
//! open database of lyrics, timed line by line where it has them. Looked
//! up by artist, title and length; a video's title ("Artist - Song
//! [Official Video]") is cleaned up first. Kept for the session.

use std::{cell::Cell, collections::HashMap};

use nsh_core::prelude::*;
use serde_json::Value;

use crate::{model::Track, remote::Load};

const API: &str = "https://lrclib.net/api";
/// LRCLIB asks clients to say who they are.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
const AGENT: &str = "Anyamp/0.1 (a music player; https://lrclib.net)";

/// A song's words: timed lines (ms, text) when the database has them,
/// else plain lines.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lyrics {
    pub timed: Vec<(u64, String)>,
    pub plain: Vec<String>,
    /// An instrumental: no words.
    pub instrumental: bool,
}

thread_local! {
    static STORE: Cell<Option<Signal<HashMap<String, Load<Option<Lyrics>>>>>> = const { Cell::new(None) };
}

fn store() -> Signal<HashMap<String, Load<Option<Lyrics>>>> {
    STORE.with(|s| match s.get() {
        Some(s) => s,
        None => {
            let made = crate::ui::root::run(|| signal(HashMap::new()));
            s.set(Some(made));
            made
        }
    })
}

/// `track`'s lyrics (tracked): `Ready(None)` when none were found. Looks
/// them up the first time.
pub fn of(track: &Track) -> Load<Option<Lyrics>> {
    let found = store().with(|m| m.get(&track.id).cloned());
    match found {
        Some(l) => l,
        None => {
            let id = track.id.clone();
            store().update(|m| {
                m.insert(id.clone(), Load::Loading);
            });
            let track = track.clone();
            crate::ui::root::spawn_task(async move {
                let answer = match find(&track).await {
                    Ok(l) => Load::Ready(l),
                    Err(e) => Load::Failed(e),
                };
                store().update(|m| {
                    m.insert(id, answer);
                });
            });
            Load::Loading
        }
    }
}

/// Looks `track` up again (after a failure).
pub fn retry(track: &Track) {
    store().update(|m| {
        m.remove(&track.id);
    });
}

/// The line playing at `ms`: the last one that started.
pub fn line_at(timed: &[(u64, String)], ms: u64) -> Option<usize> {
    timed.iter().rposition(|(at, _)| *at <= ms)
}

async fn get(url: String) -> Result<Option<Value>, String> {
    // Browsers set the agent themselves (and a custom header would need a
    // preflight), so only the desktops name the app.
    let request = HttpRequest::get(url);
    #[cfg(not(target_arch = "wasm32"))]
    let request = request.header("User-Agent", AGENT);
    let response = fetch(request)
        .await
        .map_err(|e| e.to_string())?;
    match response.status() {
        200 => Ok(serde_json::from_str(&response.text()).ok()),
        404 => Ok(None),
        status => Err(format!("LRCLIB ({status})")),
    }
}

async fn find(track: &Track) -> Result<Option<Lyrics>, String> {
    let (artist, title) = names(track);
    if title.is_empty() {
        return Ok(None);
    }
    let enc = |s: &str| urlencoding::encode(s).into_owned();
    // The exact match first: artist, title and length.
    if !artist.is_empty() {
        let mut url = format!("{API}/get?artist_name={}&track_name={}", enc(&artist), enc(&title));
        if !track.album.is_empty() {
            url.push_str(&format!("&album_name={}", enc(&track.album)));
        }
        if let Some(ms) = track.duration_ms {
            url.push_str(&format!("&duration={}", ms / 1000));
        }
        if let Some(v) = get(url).await?
            && let Some(l) = lyrics_of(&v)
        {
            return Ok(Some(l));
        }
    }
    // Then a search, the closest length winning (timed lyrics first).
    let url = if artist.is_empty() {
        format!("{API}/search?q={}", enc(&title))
    } else {
        format!("{API}/search?track_name={}&artist_name={}", enc(&title), enc(&artist))
    };
    let Some(Value::Array(hits)) = get(url).await? else { return Ok(None) };
    let want = track.duration_ms.map(|ms| ms as f64 / 1000.0);
    let best = hits
        .iter()
        .filter(|h| want.is_none_or(|w| h.get("duration").and_then(Value::as_f64).is_none_or(|d| (d - w).abs() <= 8.0)))
        .min_by_key(|h| {
            let untimed = h.get("syncedLyrics").and_then(Value::as_str).is_none_or(str::is_empty);
            let off = match (want, h.get("duration").and_then(Value::as_f64)) {
                (Some(w), Some(d)) => ((d - w).abs() * 10.0) as u64,
                _ => 0,
            };
            (untimed, off)
        });
    Ok(best.and_then(lyrics_of))
}

fn lyrics_of(v: &Value) -> Option<Lyrics> {
    let text = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default();
    let lyrics = Lyrics {
        timed: parse_lrc(text("syncedLyrics")),
        plain: text("plainLyrics").lines().map(|l| l.trim().to_owned()).collect(),
        instrumental: v.get("instrumental").and_then(Value::as_bool).unwrap_or(false),
    };
    (lyrics.instrumental || !lyrics.timed.is_empty() || lyrics.plain.iter().any(|l| !l.is_empty())).then_some(lyrics)
}

/// Timed lines of an LRC text (`[mm:ss.xx] words`; a line may carry
/// several times), in order.
pub fn parse_lrc(text: &str) -> Vec<(u64, String)> {
    let mut out = Vec::new();
    for line in text.lines() {
        let mut rest = line.trim();
        let mut times = Vec::new();
        while let Some(stripped) = rest.strip_prefix('[') {
            let Some(end) = stripped.find(']') else { break };
            let stamp = &stripped[..end];
            rest = stripped[end + 1..].trim_start();
            if let Some(ms) = stamp_ms(stamp) {
                times.push(ms);
            }
        }
        for ms in times {
            out.push((ms, rest.trim().to_owned()));
        }
    }
    out.sort_by_key(|(ms, _)| *ms);
    out
}

fn stamp_ms(stamp: &str) -> Option<u64> {
    let (m, s) = stamp.split_once(':')?;
    let minutes: u64 = m.trim().parse().ok()?;
    let seconds: f64 = s.trim().parse().ok()?;
    Some(minutes * 60_000 + (seconds * 1000.0).round() as u64)
}

/// The artist and title to look up: a video's title often holds both
/// ("Artist - Song") and words about the video, not the song.
pub fn names(track: &Track) -> (String, String) {
    let mut title = clean(&track.title);
    let mut artist = track.artist.trim().trim_end_matches(" - Topic").trim_end_matches("VEVO").trim().to_owned();
    if track.source == "youtube"
        && let Some((a, t)) = title.split_once(" - ").or_else(|| title.split_once(" – "))
    {
        let (a, t) = (a.trim(), t.trim());
        // "Song - Artist" when the channel is the artist.
        if !artist.is_empty() && t.eq_ignore_ascii_case(&artist) {
            title = a.to_owned();
        } else {
            artist = a.to_owned();
            title = t.to_owned();
        }
    }
    (artist, title)
}

/// A title without its bracketed notes about the release ("(Official
/// Video)", "[4K]", "- Remastered 2011").
fn clean(title: &str) -> String {
    const NOTES: [&str; 12] = ["official", "video", "audio", "lyric", "visualizer", "hd", "4k", "remaster", "live", "mv", "m/v", "explicit"];
    let mut out = String::new();
    let mut depth = 0;
    let mut note = String::new();
    for c in title.chars() {
        match c {
            '(' | '[' | '【' => {
                depth += 1;
                note.clear();
                note.push(c);
            }
            ')' | ']' | '】' if depth > 0 => {
                depth -= 1;
                note.push(c);
                let lower = note.to_lowercase();
                if !NOTES.iter().any(|n| lower.contains(n)) {
                    out.push_str(&note);
                }
                note.clear();
            }
            _ if depth > 0 => note.push(c),
            _ => out.push(c),
        }
    }
    let mut out = out.split_whitespace().collect::<Vec<_>>().join(" ");
    // "Song - Remastered 2009"
    if let Some((head, tail)) = out.rsplit_once(" - ")
        && NOTES.iter().any(|n| tail.to_lowercase().contains(n))
    {
        out = head.to_owned();
    }
    out.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(source: &str, artist: &str, title: &str) -> Track {
        Track { source: source.into(), artist: artist.into(), title: title.into(), ..Track::default() }
    }

    #[test]
    fn parses_lrc() {
        let l = parse_lrc("[00:01.50] One\n[00:03.00][00:10.00] Two\n[ar: x]\nnot timed");
        assert_eq!(l, vec![(1500, "One".into()), (3000, "Two".into()), (10_000, "Two".into())]);
        assert_eq!(line_at(&l, 0), None);
        assert_eq!(line_at(&l, 3200), Some(1));
        assert_eq!(line_at(&l, 99_000), Some(2));
    }

    #[test]
    fn cleans_video_titles() {
        assert_eq!(names(&track("youtube", "Linkin Park", "In The End [Official HD Music Video] - Linkin Park")), ("Linkin Park".into(), "In The End".into()));
        assert_eq!(names(&track("youtube", "Rick Astley", "Rick Astley - Never Gonna Give You Up (Official Music Video)")), ("Rick Astley".into(), "Never Gonna Give You Up".into()));
        assert_eq!(names(&track("spotify", "Queen", "Bohemian Rhapsody - Remastered 2011")), ("Queen".into(), "Bohemian Rhapsody".into()));
        assert_eq!(names(&track("local", "", "Song (feat. Someone)")), (String::new(), "Song (feat. Someone)".into()));
    }
}
