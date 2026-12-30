//! The app's flows on the real engine, headless, at desktop size.

use nsh_engine::{EngineConfig, Points, Root, Size};
use nsh_testing::{DialogAnswer, Headless, MemoryStorage};

/// The app's `locales/` files as the build compiles them: flat keys by
/// language.
fn translations() -> String {
    fn flat(prefix: &str, value: &serde_json::Value, out: &mut serde_json::Map<String, serde_json::Value>) {
        match value {
            serde_json::Value::Object(map) => {
                for (k, v) in map {
                    let key = if prefix.is_empty() { k.clone() } else { format!("{prefix}.{k}") };
                    flat(&key, v, out);
                }
            }
            other => {
                out.insert(prefix.to_owned(), other.clone());
            }
        }
    }
    let mut all = serde_json::Map::new();
    // Every language in `locales/`, named by its file.
    for entry in std::fs::read_dir("locales").unwrap() {
        let path = entry.unwrap().path();
        let Some(tag) = path.file_stem().and_then(|s| s.to_str()) else { continue };
        let value: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let mut out = serde_json::Map::new();
        flat("", &value, &mut out);
        all.insert(tag.to_owned(), serde_json::Value::Object(out));
    }
    serde_json::Value::Object(all).to_string()
}

/// The app, for a test of many in this process: quitting one leaves the
/// process to the others.
fn root() -> Root {
    nsh_app_anyamp::keep_process();
    Root::of::<nsh_app_anyamp::App>().translations_json(&translations())
}

fn start() -> Headless {
    start_with([])
}

/// The folder the Local tab's scan looks through in the tests (it never
/// reads the machine's home folder): `Music/Albums` holds one song.
fn scan_home() -> &'static std::path::Path {
    static HOME: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
    HOME.get_or_init(|| {
        let home = std::env::temp_dir().join(format!("anyamp-test-home-{}", std::process::id()));
        let albums = home.join("Music/Albums");
        std::fs::create_dir_all(&albums).unwrap();
        std::fs::write(albums.join("Found Song.mp3"), vec![0_u8; 200 * 1024]).unwrap();
        std::fs::create_dir_all(home.join("Library/Sounds")).unwrap();
        std::fs::write(home.join("Library/Sounds/System Song.mp3"), vec![0_u8; 200 * 1024]).unwrap();
        // SAFETY: set once, before any app of the tests starts its scan.
        unsafe { std::env::set_var("ANYAMP_SCAN_HOME", &home) };
        home
    })
}

fn start_with(storage: impl IntoIterator<Item = (String, String)>) -> Headless {
    start_at(Size::new(Points(1280.0), Points(820.0)), storage)
}

/// A phone's portrait screen (an iPhone's, or a browser at that width).
fn phone() -> Size<Points> {
    Size::new(Points(390.0), Points(844.0))
}

fn start_at(viewport: Size<Points>, storage: impl IntoIterator<Item = (String, String)>) -> Headless {
    scan_home();
    let root = root();
    let mut app = Headless::start(EngineConfig {
        viewport,
        storage: Some(MemoryStorage::new(storage)),
        ..EngineConfig::new(root)
    })
    .unwrap();
    app.wait_for("All your music. Every source. One player.").unwrap();
    app
}

#[test]
fn home_shows_and_the_library_starts_empty() -> Result<(), String> {
    let mut app = start();
    app.press("label:Library")?;
    app.wait_for("Nothing here yet")?;
    Ok(())
}

#[test]
fn back_and_forward_walk_the_pages_visited() -> Result<(), String> {
    let mut app = start();
    app.press("label:Library")?;
    app.wait_for("Nothing here yet")?;
    app.press("label:Settings")?;
    app.press("label:Back")?;
    app.wait_for("Nothing here yet")?;
    app.press("label:Back")?;
    app.wait_for("All your music. Every source. One player.")?;
    app.press("label:Forward")?;
    app.wait_for("Nothing here yet")?;
    Ok(())
}

#[test]
fn the_sidebar_collapses_to_its_icons() -> Result<(), String> {
    let mut app = start();
    assert!(app.screen().selected("label:Show or hide the sidebar")?);
    app.press("label:Show or hide the sidebar")?;
    assert!(!app.screen().selected("label:Show or hide the sidebar")?);
    // Its pages are still a press away.
    app.press("label:Library")?;
    app.wait_for("Nothing here yet")?;
    Ok(())
}

#[test]
fn a_new_playlist_opens_and_can_be_found() -> Result<(), String> {
    let mut app = start();
    app.press("label:New playlist")?;
    app.wait_for("PLAYLIST")?;
    app.wait_for("This playlist is empty")?;
    Ok(())
}

#[test]
fn the_language_changes_to_portuguese() -> Result<(), String> {
    let mut app = start();
    app.press("label:Settings")?;
    app.wait_for("Make Anyamp yours.")?;
    // The language picker is a dropdown: open it, then choose.
    app.press("label:Language")?;
    app.press("text:Português (Brasil)")?;
    app.wait_for("Deixe o Anyamp do seu jeito.")?;
    Ok(())
}

#[test]
fn the_language_changes_to_spanish_and_chinese() -> Result<(), String> {
    let mut app = start();
    app.press("label:Settings")?;
    app.press("label:Language")?;
    app.press("text:Español")?;
    app.wait_for("Haz Anyamp a tu manera.")?;
    app.press("label:Idioma")?;
    app.press("text:简体中文")?;
    app.wait_for("打造属于你的 Anyamp。")?;
    Ok(())
}

#[test]
fn sources_list_every_plugin() -> Result<(), String> {
    let mut app = start();
    app.press("label:Sources")?;
    app.wait_for("Search Spotify, play your liked songs.")?;
    app.wait_for("Search YouTube and play music videos.")?;
    app.wait_for("Songs and folders on this device.")?;
    app.wait_for("Live radio from around the world, from Radio Browser.")?;
    Ok(())
}

#[test]
fn the_bolt_switches_to_winamp_and_keeps_the_bar() -> Result<(), String> {
    let mut app = start();
    assert!(!app.screen().selected("label:Winamp player")?);
    app.press("label:Winamp player")?;
    // The Winamp player opens a window of its own; the bar stays, its bolt lit.
    app.wait_for("label:Open Now Playing")?;
    assert!(app.screen().selected("label:Winamp player")?);
    app.press("label:Winamp player")?;
    assert!(!app.screen().selected("label:Winamp player")?);
    Ok(())
}

/// The app with three tracks in its library.
fn start_with_tracks() -> Headless {
    let tracks = serde_json::json!([
        {"id": "local:a", "source": "local", "title": "Alpha", "locator": "/a.mp3"},
        {"id": "local:b", "source": "local", "title": "Bravo", "locator": "/b.mp3"},
        {"id": "local:c", "source": "local", "title": "Charlie", "locator": "/c.mp3"}
    ]);
    let root = root();
    let mut app = Headless::start(EngineConfig {
        viewport: Size::new(Points(1280.0), Points(820.0)),
        storage: Some(MemoryStorage::new([("anyamp.library".to_owned(), tracks.to_string())])),
        ..EngineConfig::new(root)
    })
    .unwrap();
    app.wait_for("All your music. Every source. One player.").unwrap();
    app.press("label:Library").unwrap();
    app.wait_for("Bravo").unwrap();
    app
}

#[test]
fn select_mode_selects_all_and_none_from_the_bar() -> Result<(), String> {
    let mut app = start_with_tracks();
    app.press("text:Select")?;
    app.wait_for("0 selected")?;
    app.press("label:Select all")?;
    app.wait_for("3 selected")?;
    app.press("label:Select all")?;
    app.wait_for("0 selected")?;
    app.press("label:Bravo")?;
    app.wait_for("1 selected")?;
    Ok(())
}

#[test]
fn selected_tracks_move_down_together() -> Result<(), String> {
    let mut app = start_with_tracks();
    app.press("text:Select")?;
    app.press("label:Alpha")?;
    app.wait_for("1 selected")?;
    app.press("label:Move down")?;
    // Alpha now follows Bravo: the first row reads Bravo.
    let first = app.screen().texts().into_iter().position(|t| t == "Bravo");
    let second = app.screen().texts().into_iter().position(|t| t == "Alpha");
    assert!(first < second, "Bravo comes before Alpha after moving Alpha down");
    Ok(())
}

/// Where `title` is among the screen's texts.
fn place(app: &Headless, title: &str) -> Option<usize> {
    app.screen().texts().into_iter().position(|t| t == title)
}

#[test]
fn a_dragged_row_lands_only_when_let_go() -> Result<(), String> {
    let mut app = start_with_tracks();
    // Alpha's handle, two rows and a bit down, held there.
    app.drag_and_hold("label:Drag to reorder >> nth=0", nsh_engine::Point::new(Points(0.0), Points(124.0)), nsh_testing::DragOptions::default())?;
    assert!(place(&app, "Alpha") < place(&app, "Bravo"), "nothing moves while the row is held");
    app.drop_held()?;
    assert!(place(&app, "Charlie") < place(&app, "Alpha"), "let go, Alpha lands after Charlie");
    assert!(place(&app, "Bravo") < place(&app, "Charlie"));
    Ok(())
}

#[test]
fn taps_toggle_rows_in_select_mode() -> Result<(), String> {
    let mut app = start_with_tracks();
    app.press("text:Select")?;
    app.press("label:Alpha")?;
    app.wait_for("1 selected")?;
    // A second row joins the selection, as in iOS lists.
    app.press("label:Bravo")?;
    app.wait_for("2 selected")?;
    // Tapping a selected row takes it out.
    app.press("label:Alpha")?;
    app.wait_for("1 selected")?;
    Ok(())
}

#[test]
fn the_queue_page_selects_and_removes() -> Result<(), String> {
    let mut app = start_with_tracks();
    // Playing from the library fills the queue with its three tracks.
    app.press("label:Alpha")?;
    app.press("label:Queue")?;
    app.wait_for("3 tracks")?;
    app.press("text:Select")?;
    app.press("label:Bravo")?;
    app.wait_for("1 selected")?;
    app.press("text:Remove")?;
    app.wait_for("2 tracks")?;
    Ok(())
}

#[test]
fn search_keeps_its_state_while_away() -> Result<(), String> {
    let mut app = start_with_tracks();
    app.press("label:Search")?;
    app.type_text("label:Artists, songs, albums, or a link", "Bravo")?;
    app.wait_for("text:Bravo")?;
    app.press("label:Library")?;
    app.press("label:Search")?;
    // The query and its results are where they were.
    app.wait_for("text:Bravo")?;
    Ok(())
}

#[test]
fn a_search_result_plays_without_filling_the_queue() -> Result<(), String> {
    let mut app = start_with_tracks();
    app.press("label:Search")?;
    app.type_text("label:Artists, songs, albums, or a link", "a")?;
    app.wait_for("text:Charlie")?;
    app.press("label:Charlie")?;
    app.press("label:Queue")?;
    app.wait_for("1 track")?;
    Ok(())
}

/// A history of three plays: a Spotify track and a local file played in
/// Anyamp, a YouTube video played on YouTube itself.
fn history() -> (String, String) {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64;
    let play = |key: &str, source: &str, id: &str, title: &str, ago_min: u64, in_app: bool| {
        serde_json::json!({
            "key": key,
            "track": { "id": format!("{source}:{id}"), "source": source, "title": title, "artist": "Someone", "locator": id },
            "at_ms": now - ago_min * 60_000,
            "in_app": in_app,
            "source_ms": if in_app { serde_json::Value::Null } else { serde_json::json!(now - ago_min * 60_000) },
        })
    };
    let plays = serde_json::json!([
        play("k1", "spotify", "a", "Song From Spotify", 5, true),
        play("k2", "youtube", "b", "Video From YouTube", 30, false),
        play("k3", "local", "c", "Local Song", 60, true),
    ]);
    ("anyamp.history".to_owned(), plays.to_string())
}

#[test]
fn the_queue_comes_back_paused_where_it_was() -> Result<(), String> {
    let track = |id: &str, title: &str| {
        serde_json::json!({ "id": format!("local:{id}"), "source": "local", "title": title, "artist": "Band", "duration_ms": 240_000, "locator": id })
    };
    let queue = serde_json::json!({
        "tracks": [track("a", "First Song"), track("b", "Second Song"), track("c", "Third Song")],
        "index": 1,
        "origin": { "kind": "remote", "source": "spotify", "id": "road", "name": "Road Trip" },
    });
    let position = serde_json::json!({ "index": 1, "ms": 61_000 });
    let mut app = start_with([
        ("anyamp.player.queue".to_owned(), queue.to_string()),
        ("anyamp.player.position".to_owned(), position.to_string()),
    ]);
    // The song it was on, at its place, not playing yet.
    app.wait_for("Second Song")?;
    app.wait_for("1:01")?;
    app.press("label:Queue")?;
    app.wait_for("Third Song")?;
    Ok(())
}

#[test]
fn recently_played_lists_the_playlists_played() -> Result<(), String> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64;
    let play = |key: &str, title: &str, ago_min: u64, origin: serde_json::Value| {
        serde_json::json!({
            "key": key,
            "track": { "id": format!("spotify:{key}"), "source": "spotify", "title": title, "locator": key },
            "at_ms": now - ago_min * 60_000,
            "in_app": true,
            "origin": origin,
        })
    };
    let road = serde_json::json!({ "kind": "remote", "source": "spotify", "id": "road", "name": "Road Trip" });
    // An Anyamp playlist since deleted is not offered.
    let gone = serde_json::json!({ "kind": "playlist", "id": "gone", "name": "Deleted Mix" });
    let plays = serde_json::json!([
        play("k1", "Highway Song", 5, road.clone()),
        play("k2", "Desert Song", 9, road),
        play("k3", "Lost Song", 20, gone),
    ]);
    let mut app = start_with([("anyamp.history".to_owned(), plays.to_string())]);
    app.press("label:Recently played")?;
    app.wait_for("Playlists played")?;
    // Each playlist once, however many of its songs played.
    assert_eq!(app.screen().count("label:Road Trip")?, 1);
    assert_eq!(app.screen().count("text:Deleted Mix")?, 0);
    app.wait_for("label:Play Road Trip")?;
    // Filtered to another source, it goes.
    app.press("role:tab >> text:YouTube")?;
    app.wait_for_gone("text:Playlists played", std::time::Duration::from_secs(2))?;
    Ok(())
}

#[test]
fn recently_played_starts_empty() -> Result<(), String> {
    let mut app = start();
    app.press("label:Recently played")?;
    app.wait_for("Nothing played yet")?;
    Ok(())
}

#[test]
fn recently_played_filters_by_where_it_played() -> Result<(), String> {
    let mut app = start_with([history()]);
    app.press("label:Recently played")?;
    app.wait_for("Video From YouTube")?;
    app.wait_for("Song From Spotify")?;
    // Anyamp: only what played here.
    app.press("role:tab >> text:Anyamp")?;
    app.wait_for_gone("Video From YouTube", std::time::Duration::from_secs(2))?;
    app.wait_for("Local Song")?;
    // A source: what played from it, here or in its own apps.
    app.press("role:tab >> text:YouTube")?;
    app.wait_for("Video From YouTube")?;
    app.wait_for_gone("Song From Spotify", std::time::Duration::from_secs(2))?;
    Ok(())
}

#[test]
fn selected_plays_make_a_new_playlist() -> Result<(), String> {
    let mut app = start_with([history()]);
    app.press("label:Recently played")?;
    app.wait_for("Song From Spotify")?;
    app.press("text:Select")?;
    app.press("label:Select all")?;
    app.wait_for("3 selected")?;
    app.press("label:Add to playlist")?;
    app.press("text:New playlist")?;
    app.wait_for("PLAYLIST")?;
    app.wait_for("Local Song")?;
    app.wait_for("Video From YouTube")?;
    Ok(())
}

#[test]
fn a_removed_play_leaves_the_history() -> Result<(), String> {
    let mut app = start_with([history()]);
    app.press("label:Recently played")?;
    app.wait_for("Local Song")?;
    app.press("text:Select")?;
    app.press("label:Someone — Local Song")?;
    app.wait_for("1 selected")?;
    app.press("role:button >> text:Remove")?;
    app.wait_for_gone("Local Song", std::time::Duration::from_secs(2))?;
    app.wait_for("2 plays")?;
    Ok(())
}

#[test]
fn home_shows_what_played_lately() -> Result<(), String> {
    let mut app = start_with([history()]);
    app.wait_for("Song From Spotify")?;
    app.wait_for("Video From YouTube")?;
    Ok(())
}

#[test]
fn a_preset_theme_is_picked_and_kept() -> Result<(), String> {
    let mut app = start();
    app.press("label:Settings")?;
    app.wait_for("Black iron and blood red.")?;
    assert!(app.screen().selected("label:Anyamp")?);
    app.press("label:Heavy Metal")?;
    assert!(app.screen().selected("label:Heavy Metal")?);
    assert!(!app.screen().selected("label:Anyamp")?);
    Ok(())
}

#[test]
fn a_preset_opens_in_the_editor_as_the_users_own() -> Result<(), String> {
    let mut app = start();
    app.press("label:Settings")?;
    app.press("label:Customize Frutiger Aero")?;
    // The editor shows its colors, now the user's theme in use.
    app.wait_for("Gradient start")?;
    app.wait_for("#0284C7")?;
    app.wait_for("#0EA5E9")?;
    app.press("text:Themes")?;
    assert!(!app.screen().selected("label:Frutiger Aero")?);
    Ok(())
}

#[test]
fn surprise_me_makes_a_custom_theme() -> Result<(), String> {
    let mut app = start();
    app.press("label:Settings")?;
    app.press("text:Surprise me")?;
    app.wait_for("Gradient start")?;
    app.wait_for("Text and buttons are adjusted to stay readable in light and in dark.")?;
    Ok(())
}

#[test]
fn a_saved_custom_theme_comes_back() -> Result<(), String> {
    let settings = r##"{"color_theme":"custom","custom_theme":{"accent":"#123456","gradient":["#111111","#222222","#333333"],"surface":"#444444","tint":"rich","corners":"round","glow":true}}"##;
    let mut app = start_with([("anyamp.settings".to_owned(), settings.to_owned())]);
    app.press("label:Settings")?;
    app.wait_for("#123456")?;
    app.wait_for("#444444")?;
    Ok(())
}

#[test]
fn a_background_image_shows_its_opacity_and_is_removed() -> Result<(), String> {
    let settings = r##"{"color_theme":"custom","custom_theme":{"accent":"#123456","gradient":["#111111","#222222","#333333"],"surface":"#444444","tint":0.3,"corners":"soft","glow":false,"backdrop":{"image":"gone.png","opacity":0.6}}}"##;
    let mut app = start_with([("anyamp.settings".to_owned(), settings.to_owned())]);
    app.press("label:Settings")?;
    // A picture that can no longer be read leaves the app as it was.
    app.wait_for("Change image…")?;
    app.wait_for("60%")?;
    app.wait_for("Opacity")?;
    app.press("label:Remove background image")?;
    app.wait_for("Choose image…")?;
    app.wait_for_gone("text:Opacity", std::time::Duration::from_secs(2))?;
    Ok(())
}

#[test]
fn a_custom_theme_is_saved_edited_and_deleted() -> Result<(), String> {
    let mut app = start();
    app.press("label:Settings")?;
    app.press("label:Customize Frutiger Aero")?;
    app.wait_for("Save this theme to keep it with the presets.")?;
    // Saved under a name, it joins the gallery and is the theme in use.
    app.press("text:Save")?;
    app.type_text("label:Theme name", "Ocean Drive")?;
    // The popup's own Save, after the button that opened it.
    app.press("text:Save >> nth=1")?;
    app.wait_for("Editing “Ocean Drive”. Save to keep the changes in it.")?;
    app.press("text:Themes")?;
    app.wait_for("YOUR THEMES")?;
    assert!(app.screen().selected("label:Ocean Drive")?);
    // Its menu opens it in the editor.
    app.press("label:Options for Ocean Drive")?;
    app.press("text:Edit")?;
    app.wait_for("Save changes")?;
    app.wait_for("Save as new")?;
    // Deleted after asking (and not when cancelled), it leaves the gallery.
    app.press("text:Themes")?;
    app.press("label:Options for Ocean Drive")?;
    app.answer_dialogs_myself();
    app.press("text:Delete")?;
    assert_eq!(asked(&app).as_deref(), Some("Delete “Ocean Drive”?"));
    app.answer_dialog(DialogAnswer::Press("Cancel".into()))?;
    app.press("label:Options for Ocean Drive")?;
    app.press("text:Delete")?;
    app.answer_dialog(DialogAnswer::Press("Delete".into()))?;
    app.wait_for("Deleted “Ocean Drive”.")?;
    app.wait_for_gone("text:YOUR THEMES", std::time::Duration::from_secs(2))?;
    assert_eq!(app.screen().count("label:Ocean Drive")?, 0);
    Ok(())
}

/// The title of the alert the app asks with.
fn asked(app: &Headless) -> Option<String> {
    app.pending_dialog().and_then(|d| d.title.clone())
}

#[test]
fn deleting_a_playlist_asks_first() -> Result<(), String> {
    let mut app = start();
    app.answer_dialogs_myself();
    app.press("label:New playlist")?;
    app.wait_for("This playlist is empty")?;
    // Cancelled by its button or closed (Escape), it stays.
    for answer in [DialogAnswer::Press("Cancel".into()), DialogAnswer::Dismiss] {
        app.press("label:Delete playlist")?;
        assert!(asked(&app).is_some());
        app.answer_dialog(answer)?;
        app.wait_for("This playlist is empty")?;
    }
    // Confirmed, it goes and the library shows.
    app.press("label:Delete playlist")?;
    app.answer_dialog(DialogAnswer::Press("Delete".into()))?;
    app.wait_for("Nothing here yet")?;
    Ok(())
}

fn station(uuid: &str, name: &str) -> serde_json::Value {
    serde_json::json!({
        "uuid": uuid, "name": name, "url": format!("https://streams.example/{uuid}"),
        "tags": ["jazz", "smooth jazz"], "country": "Brazil", "country_code": "BR", "state": "São Paulo",
        "codec": "MP3", "bitrate": 128, "clicks": 10, "geo": [-46.6, -23.5],
    })
}

#[test]
fn saved_stations_list_and_can_be_removed() -> Result<(), String> {
    let saved = serde_json::json!([station("s1", "Jazz Paulista"), station("s2", "Rádio Samba")]);
    let mut app = start_with([("anyamp.radio.saved".to_owned(), saved.to_string())]);
    app.press_key("mod+shift+r")?;
    app.wait_for("Live stations from around the world, from Radio Browser")?;
    app.press("Saved")?;
    app.wait_for("Jazz Paulista")?;
    app.wait_for("Rádio Samba")?;
    app.wait_for("São Paulo, Brazil · jazz, smooth jazz")?;
    app.press("label:Remove from saved >> nth=0")?;
    app.wait_for("Removed Jazz Paulista from saved")?;
    app.press("label:Remove from saved")?;
    app.wait_for("No saved stations")?;
    Ok(())
}

#[test]
fn a_station_in_the_queue_comes_back_live_not_where_it_was() -> Result<(), String> {
    let track = serde_json::json!({ "id": "radio:s1", "source": "radio", "title": "Jazz Paulista", "artist": "São Paulo, Brazil", "locator": "https://streams.example/s1" });
    let queue = serde_json::json!({ "tracks": [track], "index": 0 });
    let position = serde_json::json!({ "index": 0, "ms": 61_000 });
    let mut app = start_with([
        ("anyamp.player.queue".to_owned(), queue.to_string()),
        ("anyamp.player.position".to_owned(), position.to_string()),
    ]);
    app.wait_for("Jazz Paulista")?;
    // A live stream has no place to resume and no seek slider.
    app.wait_for("label:Live")?;
    assert_eq!(app.screen().count("1:01")?, 0);
    Ok(())
}

// Phones: a tab bar instead of the sidebar, More for the rest of the pages,
// and a player bar that keeps room for the title.

#[test]
fn a_phone_has_tabs_instead_of_the_sidebar() -> Result<(), String> {
    let mut app = start_at(phone(), []);
    assert_eq!(app.screen().count("label:Show or hide the sidebar")?, 0);
    // The tabs are the way around: no back / forward over the page.
    assert_eq!(app.screen().count("label:Back")?, 0);
    assert_eq!(app.screen().count("label:Forward")?, 0);
    for tab in ["Home", "Search", "Library", "Radio", "More"] {
        assert_eq!(app.screen().count(&format!("id:tab-bar >> role:button[{tab}]"))?, 1, "the {tab} tab");
    }
    app.press("id:tab-bar >> label:Library")?;
    app.wait_for("Nothing here yet")?;
    assert!(app.screen().selected("id:tab-bar >> label:Library")?);
    Ok(())
}

#[test]
fn more_reaches_every_page_without_a_tab() -> Result<(), String> {
    let mut app = start_at(phone(), []);
    for (row, shows) in [
        ("Recently played", "Nothing played yet"),
        ("Sources", "Songs and folders on this device."),
        ("Settings", "Black iron and blood red."),
    ] {
        app.press("label:More")?;
        app.wait_for("id:more-sheet")?;
        app.press(&format!("id:more-sheet >> label:{row}"))?;
        app.wait_for(shows)?;
        app.wait_for_gone("id:more-sheet", std::time::Duration::from_secs(2))?;
        // More stays lit while one of its pages shows.
        assert!(app.screen().selected("label:More")?, "More lit on {row}");
    }
    // Every page without a tab is in the sheet.
    app.press("label:More")?;
    app.wait_for("id:more-sheet")?;
    for row in ["Playlists", "Recently played", "Queue", "Visualizer", "DJ", "Sources", "Skins", "Settings"] {
        assert_eq!(app.screen().count(&format!("id:more-sheet >> label:{row}"))?, 1, "{row} in More");
    }
    Ok(())
}

#[test]
fn escape_closes_the_more_sheet_where_it_was() -> Result<(), String> {
    let mut app = start_at(phone(), []);
    app.press("label:More")?;
    app.wait_for("id:more-sheet")?;
    app.press_key("Escape")?;
    app.wait_for_gone("id:more-sheet", std::time::Duration::from_secs(2))?;
    assert!(app.screen().selected("label:Home")?);
    Ok(())
}

#[test]
fn a_phones_player_bar_keeps_the_transports_core() -> Result<(), String> {
    let mut app = start_at(phone(), []);
    app.wait_for("label:Play")?;
    app.wait_for("label:Next")?;
    // Shuffle, repeat and the bolt wait in Now Playing and Settings.
    assert_eq!(app.screen().count("label:Winamp player")?, 0);
    assert_eq!(app.screen().count("label:Shuffle")?, 0);
    Ok(())
}

#[test]
fn the_layout_follows_the_window_as_it_resizes() -> Result<(), String> {
    let mut app = start();
    app.wait_for("label:Show or hide the sidebar")?;
    app.set_viewport(phone())?;
    app.wait_for("label:More")?;
    assert_eq!(app.screen().count("label:Show or hide the sidebar")?, 0);
    app.set_viewport(Size::new(Points(1280.0), Points(820.0)))?;
    app.wait_for("label:Show or hide the sidebar")?;
    assert_eq!(app.screen().count("label:More")?, 0);
    Ok(())
}

#[test]
fn local_search_lists_the_songs_in_the_users_folders() -> Result<(), String> {
    let mut app = start();
    app.press("label:Search")?;
    // Local, nothing typed: the songs the scan found, not an empty state.
    app.wait_for("Found Song")?;
    app.wait_for("1 song on this computer")?;
    assert_eq!(app.screen().count("System Song")?, 0, "the scan went into Library");
    // Typing filters them.
    app.type_text("label:Artists, songs, albums, or a link", "found")?;
    app.wait_for("Found Song")?;
    app.type_text("label:Artists, songs, albums, or a link", " nothing like it")?;
    app.wait_for("No results")?;
    Ok(())
}

#[test]
fn the_dj_deck_says_scratching_does_not_work_with_radio() -> Result<(), String> {
    let station = serde_json::json!({ "id": "radio:s1", "source": "radio", "title": "Jazz FM", "artist": "London", "locator": "http://example.invalid/live" });
    let queue = serde_json::json!({ "tracks": [station], "index": 0 }).to_string();
    // Whole at every window size (the stage under it shrinks with the
    // window: on it, the alert was cut off).
    for (w, h) in [(1280.0, 820.0), (980.0, 620.0), (700.0, 460.0)] {
        let mut app = start_at(Size::new(Points(w), Points(h)), [("anyamp.player.queue".to_owned(), queue.clone())]);
        app.press("label:DJ")?;
        app.wait_for("Scratching doesn't work with radio")?;
        for line in ["Scratching doesn't work with radio", "A live station can't be pulled back or sped up. Play a song to scratch."] {
            let layout = app.screen().layout(line)?.ok_or("no alert")?;
            assert!(!layout.clipped && !layout.hidden, "{line} cut at {w}x{h}: {layout:?}");
            assert!(layout.bounds.origin.y.0 + layout.bounds.size.height.0 <= h as f32, "{line} below the window at {w}x{h}");
        }
    }
    // A song: no such alert.
    let song = serde_json::json!({ "id": "local:a", "source": "local", "title": "Song", "artist": "Band", "duration_ms": 240_000, "locator": "a" });
    let queue = serde_json::json!({ "tracks": [song], "index": 0 }).to_string();
    let mut app = start_with([("anyamp.player.queue".to_owned(), queue)]);
    app.press("label:DJ")?;
    app.wait_for("Song")?;
    assert_eq!(app.screen().count("Scratching doesn't work with radio")?, 0);
    Ok(())
}

#[test]
fn mod_arrows_go_to_the_next_and_previous_tracks() -> Result<(), String> {
    let track = |id: &str, title: &str| serde_json::json!({ "id": id, "source": "local", "title": title, "artist": "Band", "duration_ms": 240_000, "locator": id });
    let queue = serde_json::json!({ "tracks": [track("local:a", "First Song"), track("local:b", "Second Song")], "index": 0 });
    let mut app = start_with([("anyamp.player.queue".to_owned(), queue.to_string())]);
    app.wait_for("First Song")?;
    app.press_key("mod+right")?;
    app.wait_for("Second Song")?;
    assert_eq!(app.screen().count("First Song")?, 0);
    app.press_key("mod+left")?;
    app.wait_for("First Song")?;
    Ok(())
}

#[test]
fn sources_sit_two_to_a_row_of_equal_height_where_they_fit() -> Result<(), String> {
    let at = |app: &Headless, id: &str| -> Result<(f32, f32, f32), String> {
        let b = app.screen().layout(&format!("id:source-{id}"))?.ok_or(format!("no {id} card"))?.bounds;
        Ok((b.origin.x.0, b.origin.y.0, b.size.height.0))
    };
    let mut app = start_at(Size::new(Points(1440.0), Points(900.0)), []);
    app.press("label:Sources")?;
    app.wait_for("Songs and folders on this device.")?;
    // The first two (Local, Spotify) share a row, as tall as each other.
    let (lx, ly, lh) = at(&app, "local")?;
    let (sx, sy, sh) = at(&app, "spotify")?;
    assert_eq!(ly, sy, "same row");
    assert!(sx > lx, "side by side");
    assert!((lh - sh).abs() < 0.5, "same height: {lh} and {sh}");
    // Narrower: one column.
    app.set_viewport(Size::new(Points(900.0), Points(900.0)))?;
    std::thread::sleep(std::time::Duration::from_millis(300));
    let (lx, ly, _) = at(&app, "local")?;
    let (sx, sy, _) = at(&app, "spotify")?;
    assert_eq!(lx, sx, "one column");
    assert!(sy > ly);
    Ok(())
}

/// Whether a toast saying playback failed shows (its reason is the OS's).
fn playback_failed(app: &Headless) -> bool {
    app.screen().texts().iter().any(|t| t.starts_with("Playback failed"))
}

#[test]
fn space_plays_but_types_in_a_field() -> Result<(), String> {
    // A local file the test does not have: playing it fails, and the
    // failure says Space started it.
    let track = serde_json::json!({ "id": "local:a", "source": "local", "title": "Space Song", "artist": "Band", "duration_ms": 240_000, "locator": "a" });
    let queue = serde_json::json!({ "tracks": [track], "index": 0 }).to_string();
    let wait = || std::thread::sleep(std::time::Duration::from_millis(1500));
    let mut app = start_with([("anyamp.player.queue".to_owned(), queue.clone())]);
    app.wait_for("label:Play")?;
    app.press_key("space")?;
    wait();
    assert!(playback_failed(&app), "Space did not play");
    // In a field, Space is a space: nothing plays.
    let mut app = start_with([("anyamp.player.queue".to_owned(), queue)]);
    app.press("label:Library")?;
    app.type_text("label:Filter by title, artist or album", "a")?;
    app.press_key("space")?;
    wait();
    assert!(!playback_failed(&app), "Space in the filter played");
    Ok(())
}

#[test]
fn a_phones_player_bar_shows_the_track_and_opens_now_playing() -> Result<(), String> {
    let track = serde_json::json!({ "id": "local:a", "source": "local", "title": "Pocket Song", "artist": "Band", "duration_ms": 240_000, "locator": "a" });
    let queue = serde_json::json!({ "tracks": [track], "index": 0 });
    let mut app = start_at(phone(), [("anyamp.player.queue".to_owned(), queue.to_string())]);
    // The title keeps its room beside the transport.
    app.wait_for("Pocket Song")?;
    app.wait_for("label:Play")?;
    // The cover opens Now Playing, where shuffle and repeat are.
    app.press("label:Open Now Playing")?;
    app.wait_for("label:Shuffle")?;
    Ok(())
}

#[test]
fn the_full_screen_visualizer_names_what_plays() -> Result<(), String> {
    let track = serde_json::json!({ "id": "local:a", "source": "local", "title": "Stage Song", "artist": "Band", "duration_ms": 240_000, "locator": "a" });
    let queue = serde_json::json!({ "tracks": [track], "index": 0 });
    let mut app = start_with([("anyamp.player.queue".to_owned(), queue.to_string())]);
    app.wait_for("Stage Song")?;
    app.press("label:Visualizer")?;
    // The page says what plays in its header; the full screen has none.
    assert_eq!(app.screen().count("id:full-track")?, 0);
    app.press("label:Full screen")?;
    app.wait_for("id:full-track >> Stage Song")?;
    app.wait_for("id:full-track >> Band")?;
    // At the window's bottom left, as the player bar has it.
    let b = app.screen().layout("id:full-track")?.ok_or("no plate")?.bounds;
    assert_eq!(b.origin.x.0, 24.0);
    assert_eq!(b.origin.y.0 + b.size.height.0, 820.0 - 24.0);
    app.press("label:Exit full screen")?;
    app.wait_for("label:Full screen")?;
    assert_eq!(app.screen().count("id:full-track")?, 0);
    Ok(())
}

#[test]
fn escape_leaves_the_visualizers_full_screen_and_the_windows() -> Result<(), String> {
    use nsh_core::desktop::WindowMode;
    // A Mac's: the app has windows of its own, and a full screen.
    let root = root();
    let mut config = EngineConfig { viewport: Size::new(Points(1280.0), Points(820.0)), ..EngineConfig::new(root) };
    config.environment.os = nsh_engine::Os::MacOs;
    let mut app = Headless::start(config).map_err(|e| e.to_string())?;
    app.wait_for("All your music. Every source. One player.")?;
    app.press("label:Visualizer")?;
    app.press("label:Full screen")?;
    app.wait_for("label:Exit full screen")?;
    let mode = |app: &mut Headless| app.window_state("main").map(|s| s.map(|s| s.mode));
    assert_eq!(mode(&mut app)?, Some(WindowMode::FullScreen));
    app.press_key("escape")?;
    app.wait_for("label:Full screen")?;
    assert_eq!(app.screen().count("label:Exit full screen")?, 0);
    assert_eq!(mode(&mut app)?, Some(WindowMode::Normal));
    Ok(())
}

#[test]
fn the_bars_times_keep_to_one_line_past_an_hour() -> Result<(), String> {
    // The bar with a track `ms` long, and how tall its length (`time`) is.
    let bar = |ms: u64, time: &str| -> Result<(Headless, f32), String> {
        let track = serde_json::json!({ "id": "local:a", "source": "local", "title": "Long Mix", "duration_ms": ms, "locator": "a" });
        let queue = serde_json::json!({ "tracks": [track], "index": 0 });
        let mut app = start_with([("anyamp.player.queue".to_owned(), queue.to_string())]);
        app.wait_for(time)?;
        let height = app.screen().layout(time)?.ok_or(format!("no {time}"))?.bounds.size.height.0;
        Ok((app, height))
    };
    // An hour's digits widen the label instead of breaking it in two.
    let (_short, one_line) = bar(240_000, "4:00")?;
    let (_long, past_an_hour) = bar(7_057_000, "1:57:37")?;
    assert_eq!(past_an_hour, one_line);
    Ok(())
}

// Pasted links: a Spotify, YouTube or SoundCloud address becomes its track
// from the provider's oEmbed answer, with no key or sign-in (the network is
// stubbed: nothing leaves the test).

fn ok_json(body: serde_json::Value) -> nsh_testing::StubResponse {
    let mut r = nsh_testing::StubResponse::default();
    r.status = 200;
    r.headers = vec![("content-type".to_owned(), "application/json".to_owned())];
    r.body = body.to_string().into_bytes();
    r
}

fn start_with_oembeds() -> Headless {
    let mut not_found = nsh_testing::StubResponse::default();
    not_found.status = 404;
    not_found.body = b"Not Found".to_vec();
    let network = nsh_testing::StubNetwork::new([
        (
            "GET https://open.spotify.com/oembed?url=*4uLU6hMCjMI75M1A2tKUQC".to_owned(),
            ok_json(serde_json::json!({ "title": "Never Gonna Give You Up", "thumbnail_url": "https://i.scdn.co/cover.jpg" })),
        ),
        (
            "GET https://soundcloud.com/oembed?format=json&url=*flickermood".to_owned(),
            ok_json(serde_json::json!({
                "title": "Flickermood by Forss",
                "author_name": "Forss",
                "html": "<iframe src=\"https://w.soundcloud.com/player/?url=https%3A%2F%2Fapi.soundcloud.com%2Ftracks%2F293\"></iframe>",
            })),
        ),
        ("GET https://www.youtube.com/oembed?*".to_owned(), not_found),
    ]);
    let root = root();
    let mut app = Headless::start(EngineConfig {
        viewport: Size::new(Points(1280.0), Points(820.0)),
        storage: Some(MemoryStorage::new([])),
        network: Some(std::sync::Arc::new(network)),
        ..EngineConfig::new(root)
    })
    .unwrap();
    app.wait_for("All your music. Every source. One player.").unwrap();
    app.press("label:Search").unwrap();
    app
}

#[test]
fn a_pasted_spotify_link_becomes_its_track_with_no_sign_in() -> Result<(), String> {
    let mut app = start_with_oembeds();
    // Spotify is not set up: it cannot search.
    app.press("role:tab[Spotify]")?;
    app.wait_for("Set up Spotify first")?;
    // A link needs no setup.
    app.type_text("text:Artists, songs, albums, or a link", "https://open.spotify.com/intl-pt/track/4uLU6hMCjMI75M1A2tKUQC?si=x")?;
    app.wait_for("Never Gonna Give You Up")?;
    assert!(!app.shows("Set up Spotify first"));
    Ok(())
}

#[test]
fn a_pasted_soundcloud_link_names_title_and_artist() -> Result<(), String> {
    let mut app = start_with_oembeds();
    app.type_text("text:Artists, songs, albums, or a link", "https://soundcloud.com/forss/flickermood")?;
    app.wait_for("Flickermood")?;
    app.wait_for("Forss")?;
    Ok(())
}

#[test]
fn a_link_to_nothing_says_so() -> Result<(), String> {
    let mut app = start_with_oembeds();
    app.type_text("text:Artists, songs, albums, or a link", "https://youtu.be/aaaaaaaaaaa")?;
    app.wait_for("That link doesn't lead to a track Anyamp can play.")?;
    Ok(())
}

#[test]
fn add_folder_adds_the_songs_in_it() -> Result<(), String> {
    use nsh_core::file_dialog::{FileRequest, OpenDialogKind};
    let folder = std::env::temp_dir().join(format!("anyamp-add-folder-{}", std::process::id()));
    std::fs::create_dir_all(folder.join("Disc 1")).map_err(|e| e.to_string())?;
    std::fs::write(folder.join("Disc 1/Deep_Cut.mp3"), b"").map_err(|e| e.to_string())?;
    std::fs::write(folder.join("cover.txt"), b"").map_err(|e| e.to_string())?;
    let mut app = start();
    app.on_open_dialog(vec![folder.clone()])?;
    app.press("label:Library")?;
    app.press("text:Add folder")?;
    app.wait_for("Deep Cut")?;
    app.wait_for("1 track")?;
    let kinds: Vec<_> = app
        .screen()
        .file_requests()
        .iter()
        .filter_map(|r| if let FileRequest::OpenDialog(d) = r { Some((d.kind, d.multiple)) } else { None })
        .collect();
    assert_eq!(kinds, [(OpenDialogKind::Folders, true)]);
    std::fs::remove_dir_all(&folder).map_err(|e| e.to_string())
}

#[test]
fn the_volume_moves_by_the_keyboard() -> Result<(), String> {
    // On a desktop, whose Tab stops at every control.
    let mut config = EngineConfig { viewport: Size::new(Points(1280.0), Points(820.0)), ..EngineConfig::new(root()) };
    config.environment.os = nsh_engine::Os::Linux;
    let mut app = Headless::start(config).map_err(|e| e.to_string())?;
    app.wait_for("All your music. Every source. One player.")?;
    let volume = |app: &Headless| -> Result<Option<String>, String> {
        Ok(app.screen().accessibility(Some("label:Volume"))?.and_then(|n| n.value))
    };
    // Tab reaches it (Home does nothing to the stops before it).
    for _ in 0..60 {
        app.press_key("tab")?;
        app.press_key("home")?;
        if volume(&app)?.as_deref() == Some("0") {
            break;
        }
    }
    assert_eq!(volume(&app)?.as_deref(), Some("0"));
    app.press_key("pageup")?;
    app.press_key("right")?;
    assert_eq!(volume(&app)?.as_deref(), Some("11"));
    app.press_key("end")?;
    assert_eq!(volume(&app)?.as_deref(), Some("100"));
    Ok(())
}
