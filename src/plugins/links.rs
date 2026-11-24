//! Tracks from pasted links: a Spotify, YouTube or SoundCloud address
//! becomes the same track that source's search would give (its id and
//! locator), named from the provider's oEmbed answer, which needs no key or
//! account and answers web pages too. On the web, where those sites cannot
//! be searched without a key, this is how their music gets in; the tracks
//! then play in the provider's embedded player.

use nsh_core::prelude::*;
use serde_json::Value;

use super::http;
use crate::model::Track;

/// What a link points at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    /// The source (`spotify`, `youtube`, `soundcloud`).
    pub source: &'static str,
    /// Spotify: `track` or `episode`; the others: `track`.
    pub kind: &'static str,
    /// The source's id for it where the link says (Spotify's, YouTube's);
    /// SoundCloud's comes from oEmbed.
    pub id: Option<String>,
    /// The page, as oEmbed takes it.
    pub page: String,
}

/// The parts of a URL this needs: host (lower case, no `www.` / `m.`),
/// path segments, query pairs.
struct Parts<'a> {
    host: String,
    segments: Vec<&'a str>,
    query: Vec<(&'a str, &'a str)>,
}

fn parts(text: &str) -> Option<Parts<'_>> {
    let rest = text.strip_prefix("https://").or_else(|| text.strip_prefix("http://")).unwrap_or(text);
    let (authority, rest) = rest.split_once('/').unwrap_or((rest, ""));
    let host = authority.rsplit('@').next()?.split(':').next()?.to_ascii_lowercase();
    let host = host.trim_start_matches("www.").trim_start_matches("m.").to_owned();
    if !host.contains('.') {
        return None;
    }
    let rest = rest.split('#').next().unwrap_or_default();
    let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
    Some(Parts {
        host,
        segments: path.split('/').filter(|s| !s.is_empty()).collect(),
        query: query.split('&').filter_map(|p| p.split_once('=')).collect(),
    })
}

fn is_spotify_id(s: &str) -> bool {
    s.len() == 22 && s.chars().all(|c| c.is_ascii_alphanumeric())
}

fn is_youtube_id(s: &str) -> bool {
    s.len() == 11 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// SoundCloud paths that are not a user's track.
const SOUNDCLOUD_RESERVED: [&str; 12] =
    ["discover", "search", "you", "stream", "upload", "settings", "messages", "notifications", "charts", "pages", "terms-of-use", "mobile"];

/// The link in `text` (pasted as it is: spaces around it are fine), if it
/// is one of a single track or video this can add.
pub fn parse(text: &str) -> Option<Link> {
    let text = text.trim();
    if text.contains(char::is_whitespace) {
        return None;
    }
    // Spotify's own URIs: spotify:track:<id>.
    if let Some(rest) = text.strip_prefix("spotify:") {
        let (kind, id) = rest.split_once(':')?;
        let kind = match kind {
            "track" => "track",
            "episode" => "episode",
            _ => return None,
        };
        return is_spotify_id(id).then(|| Link {
            source: "spotify",
            kind,
            id: Some(id.to_owned()),
            page: format!("https://open.spotify.com/{kind}/{id}"),
        });
    }
    let p = parts(text)?;
    match p.host.as_str() {
        "open.spotify.com" | "play.spotify.com" => {
            // A locale before the kind: /intl-pt/track/<id>.
            let segs: Vec<&str> = p.segments.iter().copied().filter(|s| !s.starts_with("intl-")).collect();
            let kind = match *segs.first()? {
                "track" => "track",
                "episode" => "episode",
                _ => return None,
            };
            let id = *segs.get(1)?;
            is_spotify_id(id).then(|| Link {
                source: "spotify",
                kind,
                id: Some(id.to_owned()),
                page: format!("https://open.spotify.com/{kind}/{id}"),
            })
        }
        "youtube.com" | "music.youtube.com" | "youtu.be" | "youtube-nocookie.com" => {
            let id = if p.host == "youtu.be" {
                p.segments.first().copied()
            } else {
                match p.segments.first().copied() {
                    Some("watch") => p.query.iter().find(|(k, _)| *k == "v").map(|(_, v)| *v),
                    Some("shorts" | "embed" | "live" | "v") => p.segments.get(1).copied(),
                    _ => None,
                }
            }?;
            is_youtube_id(id).then(|| Link {
                source: "youtube",
                kind: "track",
                id: Some(id.to_owned()),
                page: format!("https://www.youtube.com/watch?v={id}"),
            })
        }
        "soundcloud.com" => {
            // /<user>/<track>; not a set, a user's tabs or the site's pages.
            let [user, track] = p.segments.as_slice() else { return None };
            if SOUNDCLOUD_RESERVED.contains(user)
                || ["sets", "tracks", "likes", "reposts", "albums", "popular-tracks", "followers", "following"].contains(track)
            {
                return None;
            }
            Some(Link { source: "soundcloud", kind: "track", id: None, page: format!("https://soundcloud.com/{user}/{track}") })
        }
        // SoundCloud's short links: oEmbed follows them.
        "on.soundcloud.com" => {
            let code = p.segments.first()?;
            Some(Link { source: "soundcloud", kind: "track", id: None, page: format!("https://on.soundcloud.com/{code}") })
        }
        _ => None,
    }
}

/// The provider's oEmbed address for `link`.
fn oembed_url(link: &Link) -> String {
    let page = urlencoding::encode(&link.page);
    match link.source {
        "spotify" => format!("https://open.spotify.com/oembed?url={page}"),
        "youtube" => format!("https://www.youtube.com/oembed?format=json&url={page}"),
        _ => format!("https://soundcloud.com/oembed?format=json&url={page}"),
    }
}

/// SoundCloud's numeric track id in its oEmbed player (`…api.soundcloud.com%2Ftracks%2F<id>`).
fn soundcloud_id(html: &str) -> Option<String> {
    let decoded = urlencoding::decode(html).map(|s| s.into_owned()).unwrap_or_else(|_| html.to_owned());
    let at = decoded.find("api.soundcloud.com/tracks/")? + "api.soundcloud.com/tracks/".len();
    let id: String = decoded[at..].chars().take_while(char::is_ascii_digit).collect();
    (!id.is_empty()).then_some(id)
}

/// The track `link` names, from the provider's oEmbed answer.
pub fn track_of(link: &Link, oembed: &Value, now_ms: u64) -> Option<Track> {
    let text = |k: &str| http::str_at(oembed, &format!("/{k}")).trim().to_owned();
    let title = text("title");
    let author = text("author_name");
    let artwork = Some(text("thumbnail_url")).filter(|t| !t.is_empty());
    let (id, locator, title, artist) = match link.source {
        "spotify" => {
            let id = link.id.clone()?;
            (format!("spotify:{id}"), format!("spotify:{}:{id}", link.kind), title, author)
        }
        "youtube" => {
            let id = link.id.clone()?;
            (format!("youtube:{id}"), id, title, author)
        }
        _ => {
            let id = soundcloud_id(&text("html"))?;
            // SoundCloud titles it "<title> by <artist>".
            let suffix = format!(" by {author}");
            let title = if !author.is_empty() && title.ends_with(&suffix) {
                title[..title.len() - suffix.len()].to_owned()
            } else {
                title
            };
            (format!("soundcloud:{id}"), id, title, author)
        }
    };
    if title.is_empty() {
        return None;
    }
    Some(Track {
        id,
        source: link.source.to_owned(),
        title,
        artist,
        album: String::new(),
        duration_ms: None,
        artwork,
        locator,
        added_ms: now_ms,
        entry: None,
    })
}

/// The track a pasted link names (asking the provider for its title and
/// cover), or why not.
pub async fn resolve(link: Link) -> Result<Track, String> {
    let answer = http::json(HttpRequest::get(oembed_url(&link))).await.map_err(|e| {
        if matches!(e.status, 400 | 401 | 403 | 404) { t!("links.not_found") } else { e.to_string() }
    })?;
    track_of(&link, &answer, nsh_core::time::unix_ms() as u64).ok_or_else(|| t!("links.not_found"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(text: &str) -> Option<(&'static str, &'static str, Option<String>)> {
        parse(text).map(|l| (l.source, l.kind, l.id))
    }

    #[test]
    fn reads_spotify_links() {
        let want = Some(("spotify", "track", Some("4uLU6hMCjMI75M1A2tKUQC".to_owned())));
        assert_eq!(id("https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC"), want);
        assert_eq!(id("  https://open.spotify.com/intl-pt/track/4uLU6hMCjMI75M1A2tKUQC?si=abc123 "), want);
        assert_eq!(id("spotify:track:4uLU6hMCjMI75M1A2tKUQC"), want);
        assert_eq!(id("open.spotify.com/episode/4uLU6hMCjMI75M1A2tKUQC").map(|l| l.1), Some("episode"));
        // Not a single track.
        assert_eq!(id("https://open.spotify.com/album/4uLU6hMCjMI75M1A2tKUQC"), None);
        assert_eq!(id("https://open.spotify.com/track/short"), None);
    }

    #[test]
    fn reads_youtube_links() {
        let want = Some(("youtube", "track", Some("dQw4w9WgXcQ".to_owned())));
        assert_eq!(id("https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=42s"), want);
        assert_eq!(id("https://youtu.be/dQw4w9WgXcQ?si=x"), want);
        assert_eq!(id("https://m.youtube.com/watch?feature=share&v=dQw4w9WgXcQ"), want);
        assert_eq!(id("https://music.youtube.com/watch?v=dQw4w9WgXcQ&list=RD"), want);
        assert_eq!(id("https://www.youtube.com/shorts/dQw4w9WgXcQ"), want);
        assert_eq!(id("https://www.youtube.com/@RickAstleyYT"), None);
        assert_eq!(id("https://www.youtube.com/watch?v=tooshort"), None);
    }

    #[test]
    fn reads_soundcloud_links() {
        let l = parse("https://soundcloud.com/forss/flickermood?in=x").unwrap();
        assert_eq!((l.source, l.page.as_str()), ("soundcloud", "https://soundcloud.com/forss/flickermood"));
        assert!(parse("https://on.soundcloud.com/AbC123").is_some());
        assert_eq!(parse("https://soundcloud.com/forss/sets/soulhack"), None);
        assert_eq!(parse("https://soundcloud.com/forss"), None);
        assert_eq!(parse("https://soundcloud.com/discover/sets"), None);
    }

    #[test]
    fn leaves_other_text_alone() {
        for text in ["daft punk", "https://example.com/track/4uLU6hMCjMI75M1A2tKUQC", "dQw4w9WgXcQ", "one https://youtu.be/dQw4w9WgXcQ"] {
            assert_eq!(parse(text), None, "{text}");
        }
    }

    #[test]
    fn makes_the_tracks_search_would() {
        let spotify = parse("https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC").unwrap();
        let t = track_of(&spotify, &serde_json::json!({ "title": "Never Gonna Give You Up", "thumbnail_url": "https://i/c.jpg" }), 7).unwrap();
        assert_eq!((t.id.as_str(), t.locator.as_str(), t.source.as_str()), ("spotify:4uLU6hMCjMI75M1A2tKUQC", "spotify:track:4uLU6hMCjMI75M1A2tKUQC", "spotify"));
        assert_eq!(t.artwork.as_deref(), Some("https://i/c.jpg"));

        let youtube = parse("https://youtu.be/dQw4w9WgXcQ").unwrap();
        let t = track_of(&youtube, &serde_json::json!({ "title": "Song", "author_name": "Rick Astley" }), 7).unwrap();
        assert_eq!((t.id.as_str(), t.locator.as_str(), t.artist.as_str()), ("youtube:dQw4w9WgXcQ", "dQw4w9WgXcQ", "Rick Astley"));

        let soundcloud = parse("https://soundcloud.com/forss/flickermood").unwrap();
        let answer = serde_json::json!({
            "title": "Flickermood by Forss",
            "author_name": "Forss",
            "html": "<iframe src=\"https://w.soundcloud.com/player/?visual=true&url=https%3A%2F%2Fapi.soundcloud.com%2Ftracks%2F293&show_artwork=true\"></iframe>",
        });
        let t = track_of(&soundcloud, &answer, 7).unwrap();
        assert_eq!((t.id.as_str(), t.locator.as_str(), t.title.as_str(), t.artist.as_str()), ("soundcloud:293", "293", "Flickermood", "Forss"));
        // No id in the player: nothing to play.
        assert_eq!(track_of(&soundcloud, &serde_json::json!({ "title": "x", "html": "" }), 7), None);
    }
}
