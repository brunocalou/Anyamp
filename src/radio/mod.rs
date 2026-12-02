//! Internet radio from [Radio Browser](https://www.radio-browser.info), a
//! free, community-kept directory of stations: search, the stations of a
//! country or of a place on the map, the user's saved stations, and a
//! station as a [`Track`] the player plays (live: no length, no seeking).
//!
//! Radio Browser runs on several servers; the list comes from
//! `all.api.radio-browser.info` and a request that fails moves on to the
//! next one. A station played is reported to it (`/json/url`), as it asks
//! clients to, which keeps its popularity counts honest.

pub mod map;

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
};

use nsh_core::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{model::Track, persist, remote::Load};

/// The plugin's id: the source of a station's track.
pub const SOURCE: &str = "radio";
const ENTRY: &str = "https://all.api.radio-browser.info";
/// Radio Browser asks clients to say who they are.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
const AGENT: &str = "Anyamp/0.1";
const SAVED_KEY: &str = "anyamp.radio.saved";
/// Most stations the map keeps (its dots).
const MAP_MAX: usize = 6000;

/// A radio station.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Station {
    pub uuid: String,
    pub name: String,
    /// What plays: the stream (playlists resolved by Radio Browser).
    pub url: String,
    #[serde(default)]
    pub homepage: String,
    #[serde(default)]
    pub favicon: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub country: String,
    /// ISO 3166-1 alpha-2.
    #[serde(default)]
    pub country_code: String,
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub language: String,
    #[serde(default)]
    pub codec: String,
    #[serde(default)]
    pub bitrate: u32,
    #[serde(default)]
    pub votes: u64,
    #[serde(default)]
    pub clicks: u64,
    /// Longitude, latitude, when the directory knows where it is.
    #[serde(default)]
    pub geo: Option<(f32, f32)>,
}

impl Station {
    /// One of Radio Browser's station objects.
    pub fn from_json(v: &Value) -> Option<Station> {
        let text = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default().trim().to_owned();
        let num = |k: &str| v.get(k).and_then(Value::as_u64).unwrap_or(0);
        let uuid = text("stationuuid");
        let url = Some(text("url_resolved")).filter(|u| !u.is_empty()).unwrap_or_else(|| text("url"));
        if uuid.is_empty() || url.is_empty() {
            return None;
        }
        let lat = v.get("geo_lat").and_then(Value::as_f64);
        let lon = v.get("geo_long").and_then(Value::as_f64);
        Some(Station {
            uuid,
            name: Some(text("name")).filter(|n| !n.is_empty()).unwrap_or_else(|| t!("radio.unnamed")),
            url,
            homepage: text("homepage"),
            favicon: text("favicon"),
            tags: text("tags").split(',').map(str::trim).filter(|t| !t.is_empty()).map(str::to_owned).collect(),
            country: tidy_country(&text("country")),
            country_code: text("countrycode").to_uppercase(),
            state: text("state"),
            language: text("language"),
            codec: text("codec"),
            bitrate: num("bitrate") as u32,
            votes: num("votes"),
            clicks: num("clickcount"),
            geo: match (lon, lat) {
                (Some(lon), Some(lat)) if (lon != 0.0 || lat != 0.0) && lat.abs() <= 90.0 && lon.abs() <= 180.0 => {
                    Some((lon as f32, lat as f32))
                }
                _ => None,
            },
        })
    }

    /// Where it is: "State, Country", or what of that is known.
    pub fn place(&self) -> String {
        self.place_in(portuguese())
    }

    fn place_in(&self, portuguese: bool) -> String {
        let country = map::country(&self.country_code)
            .map(|c| c.name(portuguese).to_owned())
            .unwrap_or_else(|| self.country.clone());
        match (self.state.is_empty(), country.is_empty()) {
            (false, false) if !self.state.eq_ignore_ascii_case(&country) => format!("{}, {country}", self.state),
            (_, false) => country,
            (false, true) => self.state.clone(),
            _ => String::new(),
        }
    }

    /// "MP3 · 128 kbps", or what of that is known.
    pub fn quality(&self) -> String {
        match (self.codec.is_empty(), self.bitrate) {
            (false, 0) => self.codec.clone(),
            (false, b) => format!("{} · {b} kbps", self.codec),
            (true, 0) => String::new(),
            (true, b) => format!("{b} kbps"),
        }
    }

    /// Its first few tags, for a line under its name.
    pub fn genres(&self) -> String {
        self.tags.iter().take(3).cloned().collect::<Vec<_>>().join(", ")
    }

    /// The station as a track the player plays.
    pub fn track(&self) -> Track {
        self.track_in(portuguese())
    }

    fn track_in(&self, portuguese: bool) -> Track {
        Track {
            id: format!("{SOURCE}:{}", self.uuid),
            source: SOURCE.to_owned(),
            title: self.name.clone(),
            artist: self.place_in(portuguese),
            album: self.genres(),
            duration_ms: None,
            artwork: Some(self.favicon.clone()).filter(|f| f.starts_with("http")),
            locator: self.url.clone(),
            added_ms: 0,
            entry: None,
        }
    }
}

/// Radio Browser's long official names, shortened ("The United Kingdom Of
/// Great Britain And Northern Ireland" stays readable through `map`'s names;
/// this only drops a leading "The").
fn tidy_country(name: &str) -> String {
    name.strip_prefix("The ").unwrap_or(name).to_owned()
}

/// The station a track is, when it is one.
pub fn uuid_of(track: &Track) -> Option<&str> {
    (track.source == SOURCE).then(|| track.id.strip_prefix("radio:")).flatten()
}

/// Whether the app speaks Portuguese (for the map's names).
pub fn portuguese() -> bool {
    locale().to_string().starts_with("pt")
}

// --- Radio Browser -----------------------------------------------------------

thread_local! {
    /// The servers to ask, the one in use first.
    static SERVERS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static FETCHED_SERVERS: Cell<bool> = const { Cell::new(false) };
}

async fn get_from(base: &str, path: &str) -> Result<Value, String> {
    let request = HttpRequest::get(format!("{base}{path}"));
    // Browsers name themselves (a custom agent would need a preflight).
    #[cfg(not(target_arch = "wasm32"))]
    let request = request.header("User-Agent", AGENT);
    let response = fetch(request).await.map_err(|e| e.to_string())?;
    if !response.ok() {
        return Err(t!("radio.server_error", status = response.status()));
    }
    serde_json::from_str(&response.text()).map_err(|e| e.to_string())
}

/// The servers, asked for once (in a random order, as Radio Browser asks,
/// to share the load).
async fn servers() -> Vec<String> {
    if !FETCHED_SERVERS.with(|f| f.replace(true))
        && let Ok(Value::Array(list)) = get_from(ENTRY, "/json/servers").await
    {
        let mut names: Vec<String> = list
            .iter()
            .filter_map(|s| s.get("name").and_then(Value::as_str))
            .map(|n| format!("https://{n}"))
            .collect();
        names.sort();
        names.dedup();
        // A random first server.
        if names.len() > 1 {
            let mut b = [0_u8; 1];
            let _ = getrandom::getrandom(&mut b);
            let first = b[0] as usize % names.len();
            names.rotate_left(first);
        }
        SERVERS.with(|s| *s.borrow_mut() = names);
    }
    let mut list = SERVERS.with(|s| s.borrow().clone());
    list.push(ENTRY.to_owned());
    list
}

/// GETs `path` from the first server that answers.
async fn get(path: &str) -> Result<Value, String> {
    let mut last = t!("radio.unreachable");
    for (i, base) in servers().await.into_iter().enumerate() {
        match get_from(&base, path).await {
            Ok(v) => {
                // The one that answered goes first next time.
                if i > 0 {
                    SERVERS.with(|s| {
                        let mut s = s.borrow_mut();
                        if let Some(at) = s.iter().position(|b| *b == base) {
                            let found = s.remove(at);
                            s.insert(0, found);
                        }
                    });
                }
                return Ok(v);
            }
            Err(e) => {
                log::warn!("radio: {base}{path}: {e}");
                last = e;
            }
        }
    }
    Err(last)
}

async fn stations(path: &str) -> Result<Vec<Station>, String> {
    let v = get(path).await?;
    Ok(v.as_array().into_iter().flatten().filter_map(Station::from_json).collect())
}

/// Search's common terms: working stations, the most played first.
const LISTED: &str = "hidebroken=true&order=clickcount&reverse=true";

/// Stations whose name or tags match `query`, the most played first.
pub async fn search(query: String) -> Result<Vec<Station>, String> {
    let q = urlencoding::encode(query.trim()).into_owned();
    let mut found = stations(&format!("/json/stations/search?name={q}&limit=80&{LISTED}")).await?;
    if let Ok(tagged) = stations(&format!("/json/stations/search?tag={q}&limit=60&{LISTED}")).await {
        for s in tagged {
            if !found.iter().any(|f| f.uuid == s.uuid) {
                found.push(s);
            }
        }
    }
    found.sort_by(|a, b| b.clicks.cmp(&a.clicks));
    Ok(dedupe(found))
}

/// A country's stations (`code`: ISO 3166-1 alpha-2), the most played first.
pub async fn by_country(code: String) -> Result<Vec<Station>, String> {
    let code = urlencoding::encode(&code).into_owned();
    Ok(dedupe(stations(&format!("/json/stations/search?countrycode={code}&limit=300&{LISTED}")).await?))
}

/// Stations within `radius_km` of a place, the most played first.
pub async fn near(lon: f32, lat: f32, radius_km: f32, limit: usize) -> Result<Vec<Station>, String> {
    let meters = (radius_km * 1000.0).clamp(1000.0, 20_000_000.0);
    stations(&format!(
        "/json/stations/search?geo_lat={lat:.4}&geo_long={lon:.4}&geo_distance={meters:.0}&has_geo_info=true&limit={limit}&{LISTED}"
    ))
    .await
}

/// The most played stations that are on the map.
pub async fn top_on_map(limit: usize) -> Result<Vec<Station>, String> {
    stations(&format!("/json/stations/search?has_geo_info=true&limit={limit}&{LISTED}")).await
}

/// How many stations each country has (by code).
pub async fn country_counts() -> Result<HashMap<String, u32>, String> {
    let v = get("/json/countries").await?;
    let mut out = HashMap::new();
    for c in v.as_array().into_iter().flatten() {
        let code = c.get("iso_3166_1").and_then(Value::as_str).unwrap_or_default().to_uppercase();
        let count = c.get("stationcount").and_then(Value::as_u64).unwrap_or(0) as u32;
        if code.len() == 2 {
            *out.entry(code).or_insert(0) += count;
        }
    }
    Ok(out)
}

/// Tells Radio Browser a station was played.
pub fn clicked(uuid: &str) {
    let path = format!("/json/url/{}", urlencoding::encode(uuid));
    crate::ui::root::spawn_task(async move {
        let _ = get(&path).await;
    });
}

/// The same station is often listed more than once (the same stream, a
/// name in different case): the first (most played) stays.
fn dedupe(stations: Vec<Station>) -> Vec<Station> {
    let mut seen = std::collections::HashSet::new();
    stations
        .into_iter()
        .filter(|s| seen.insert(s.url.trim_end_matches('/').to_lowercase()) && seen.insert(format!("name:{}", s.name.to_lowercase())))
        .collect()
}

// --- What the app keeps -----------------------------------------------------

#[derive(Clone, Copy)]
struct Store {
    saved: Signal<Vec<Station>>,
    /// The stations the map shows, by id.
    on_map: Signal<HashMap<String, Station>>,
    /// Stations played this session, by id (with or without a place).
    played: Signal<HashMap<String, Station>>,
    /// The world's most played stations, loaded for the map once.
    world: Signal<Load<()>>,
    counts: Signal<Load<HashMap<String, u32>>>,
}

thread_local! {
    static STORE: Cell<Option<Store>> = const { Cell::new(None) };
}

fn store() -> Store {
    STORE.with(|s| match s.get() {
        Some(s) => s,
        None => {
            let made = crate::ui::root::run(|| Store {
                saved: signal(persist::load(SAVED_KEY).unwrap_or_default()),
                on_map: signal(HashMap::new()),
                played: signal(HashMap::new()),
                world: signal(Load::Idle),
                counts: signal(Load::Idle),
            });
            s.set(Some(made));
            made
        }
    })
}

/// The saved stations, the newest first (tracked).
pub fn saved() -> Vec<Station> {
    store().saved.get()
}

/// Whether station `uuid` is saved (tracked).
pub fn is_saved(uuid: &str) -> bool {
    store().saved.with(|s| s.iter().any(|x| x.uuid == uuid))
}

/// Saves the station, or forgets it if saved. Whether it is saved now.
pub fn toggle_saved(station: &Station) -> bool {
    let s = store();
    let mut now = false;
    s.saved.update(|list| {
        if let Some(at) = list.iter().position(|x| x.uuid == station.uuid) {
            list.remove(at);
        } else {
            list.insert(0, station.clone());
            now = true;
        }
    });
    persist::save(SAVED_KEY, &s.saved.get_untracked());
    now
}

/// The saved stations as tracks, the newest first (tracked).
pub fn saved_tracks() -> Vec<Track> {
    store().saved.with(|l| l.iter().map(Station::track).collect())
}

/// Forgets the saved stations among `track_ids` ("radio:<uuid>"); other ids
/// are left alone.
pub fn forget_saved<'a>(track_ids: impl IntoIterator<Item = &'a str>) {
    let uuids: Vec<&str> = track_ids.into_iter().filter_map(|id| id.strip_prefix("radio:")).collect();
    if uuids.is_empty() {
        return;
    }
    let s = store();
    let mut changed = false;
    s.saved.update(|list| {
        let before = list.len();
        list.retain(|x| !uuids.contains(&x.uuid.as_str()));
        changed = list.len() != before;
    });
    if changed {
        persist::save(SAVED_KEY, &s.saved.get_untracked());
    }
}

/// A station the app has seen (saved, played, or on the map), by id
/// (tracked).
pub fn known(uuid: &str) -> Option<Station> {
    let s = store();
    s.saved
        .with(|l| l.iter().find(|x| x.uuid == uuid).cloned())
        .or_else(|| s.played.with(|m| m.get(uuid).cloned()))
        .or_else(|| s.on_map.with(|m| m.get(uuid).cloned()))
}

/// Remembers stations about to play.
fn remember(stations: &[Station]) {
    store().played.update(|m| {
        if m.len() > 2000 {
            m.clear();
        }
        for s in stations {
            m.insert(s.uuid.clone(), s.clone());
        }
    });
}

/// The stations on the map (tracked).
pub fn on_map() -> Signal<HashMap<String, Station>> {
    store().on_map
}

/// Puts stations on the map (those with a place).
pub fn add_to_map(stations: &[Station]) {
    let fresh: Vec<&Station> = stations.iter().filter(|s| s.geo.is_some()).collect();
    if fresh.is_empty() {
        return;
    }
    store().on_map.update(|m| {
        for s in fresh {
            m.insert(s.uuid.clone(), s.clone());
        }
        // Too many: the least played go.
        if m.len() > MAP_MAX {
            let mut by_clicks: Vec<(u64, String)> = m.values().map(|s| (s.clicks, s.uuid.clone())).collect();
            by_clicks.sort();
            for (_, id) in by_clicks.into_iter().take(m.len() - MAP_MAX) {
                m.remove(&id);
            }
        }
    });
}

/// Loads the world's most played stations onto the map and the countries'
/// counts, once (again after a failure).
pub fn load_world() {
    let s = store();
    if matches!(s.world.get_untracked(), Load::Idle | Load::Failed(_)) {
        s.world.set(Load::Loading);
        crate::ui::root::spawn_task(async move {
            match top_on_map(1500).await {
                Ok(list) => {
                    add_to_map(&list);
                    s.world.set(Load::Ready(()));
                }
                Err(e) => s.world.set(Load::Failed(e)),
            }
        });
    }
    if matches!(s.counts.get_untracked(), Load::Idle | Load::Failed(_)) {
        s.counts.set(Load::Loading);
        crate::ui::root::spawn_task(async move {
            s.counts.set(match country_counts().await {
                Ok(c) => Load::Ready(c),
                Err(e) => Load::Failed(e),
            });
        });
    }
}

/// How the world's stations load (tracked).
pub fn world_state() -> Load<()> {
    store().world.get()
}

/// How many stations country `code` has, once known (tracked).
pub fn count_of(code: &str) -> Option<u32> {
    store().counts.with(|c| c.ready().map(|m| m.get(code).copied().unwrap_or(0)))
}

/// The most stations a country has (tracked; 1 until known).
pub fn most_in_a_country() -> u32 {
    store().counts.with(|c| c.ready().and_then(|m| m.values().copied().max()).unwrap_or(1).max(1))
}

/// Plays a station now (after what plays, as a search result does).
pub fn play(station: &Station) {
    add_to_map(std::slice::from_ref(station));
    remember(std::slice::from_ref(station));
    crate::player::play_now(station.track());
}

/// Plays the station at `index` of `list`, with the rest of the list as the
/// queue (next and previous change stations).
pub fn play_list(list: &[Station], index: usize) {
    add_to_map(list);
    remember(list);
    crate::player::play_list(list.iter().map(Station::track).collect(), index);
}

/// The station playing now, if one is (tracked).
pub fn playing() -> Option<String> {
    crate::player::current().as_ref().and_then(uuid_of).map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn json() -> Value {
        serde_json::json!({
            "stationuuid": "d28420a4",
            "name": " 101 SMOOTH JAZZ ",
            "url": "http://www.101smoothjazz.com/101-smoothjazz.m3u",
            "url_resolved": "http://jking.cdnstream1.com/b22139_128mp3",
            "favicon": "http://101smoothjazz.com/favicon.ico",
            "tags": "easy listening,jazz, smooth jazz,",
            "country": "The United States Of America",
            "countrycode": "us",
            "state": "California",
            "codec": "MP3",
            "bitrate": 192,
            "clickcount": 851,
            "geo_lat": 39.34,
            "geo_long": -103.97
        })
    }

    #[test]
    fn reads_a_station() {
        let s = Station::from_json(&json()).unwrap();
        assert_eq!(s.name, "101 SMOOTH JAZZ");
        assert_eq!(s.url, "http://jking.cdnstream1.com/b22139_128mp3");
        assert_eq!(s.tags, vec!["easy listening", "jazz", "smooth jazz"]);
        assert_eq!(s.country_code, "US");
        assert_eq!(s.quality(), "MP3 · 192 kbps");
        assert_eq!(s.geo, Some((-103.97, 39.34)));
        let t = s.track_in(false);
        assert_eq!(t.id, "radio:d28420a4");
        assert_eq!(t.artist, "California, United States of America");
        let br = Station { country_code: "BR".into(), state: String::new(), ..s.clone() };
        assert_eq!(br.place_in(true), "Brasil");
        assert_eq!(t.duration_ms, None);
        assert_eq!(uuid_of(&t), Some("d28420a4"));
        assert_eq!(t.album, "easy listening, jazz, smooth jazz");
    }

    #[test]
    fn needs_an_id_and_a_stream() {
        let mut v = json();
        v["url_resolved"] = Value::String(String::new());
        assert_eq!(Station::from_json(&v).unwrap().url, "http://www.101smoothjazz.com/101-smoothjazz.m3u");
        v["url"] = Value::String(String::new());
        assert!(Station::from_json(&v).is_none());
        let mut v = json();
        v["stationuuid"] = Value::Null;
        assert!(Station::from_json(&v).is_none());
    }

    #[test]
    fn no_place_is_not_null_island() {
        let mut v = json();
        v["geo_lat"] = serde_json::json!(0.0);
        v["geo_long"] = serde_json::json!(0.0);
        assert_eq!(Station::from_json(&v).unwrap().geo, None);
        v["geo_lat"] = Value::Null;
        assert_eq!(Station::from_json(&v).unwrap().geo, None);
    }

    #[test]
    fn drops_duplicates() {
        let a = Station::from_json(&json()).unwrap();
        let b = Station { uuid: "other".into(), url: format!("{}/", a.url), ..a.clone() };
        let c = Station { uuid: "third".into(), name: "101 smooth jazz".into(), url: "http://elsewhere".into(), ..a.clone() };
        let d = Station { uuid: "fourth".into(), name: "Jazz FM".into(), url: "http://jazz".into(), ..a.clone() };
        let kept = dedupe(vec![a, b, c, d]);
        assert_eq!(kept.iter().map(|s| s.uuid.as_str()).collect::<Vec<_>>(), vec!["d28420a4", "fourth"]);
    }
}
