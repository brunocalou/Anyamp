//! The app's flows on the real engine, headless, at desktop size.

use nsh_engine::{EngineConfig, Points, Root, Size};
use nsh_testing::{Headless, MemoryStorage};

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
    for (tag, file) in [("en", "locales/en.json"), ("pt-BR", "locales/pt-BR.json")] {
        let value: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
        let mut out = serde_json::Map::new();
        flat("", &value, &mut out);
        all.insert(tag.to_owned(), serde_json::Value::Object(out));
    }
    serde_json::Value::Object(all).to_string()
}

fn start() -> Headless {
    let root = Root::of::<nsh_app_anyamp::App>().translations_json(&translations());
    let mut app = Headless::start(EngineConfig {
        viewport: Size::new(Points(1280.0), Points(820.0)),
        storage: Some(MemoryStorage::new([])),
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
    app.press("text:Português (Brasil)")?;
    app.wait_for("Deixe o Anyamp do seu jeito.")?;
    Ok(())
}

#[test]
fn sources_list_every_plugin() -> Result<(), String> {
    let mut app = start();
    app.press("label:Sources")?;
    app.wait_for("Search Spotify, play your liked songs.")?;
    app.wait_for("Search YouTube and play music videos.")?;
    app.wait_for("Songs and folders on this device.")?;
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
    let root = Root::of::<nsh_app_anyamp::App>().translations_json(&translations());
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
    app.drag_and_hold("label:Drag to reorder >> nth=0", nsh_engine::Point::new(Points(0.0), Points(124.0)))?;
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
    app.type_text("label:Artists, songs, albums", "Bravo")?;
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
    app.type_text("label:Artists, songs, albums", "a")?;
    app.wait_for("text:Charlie")?;
    app.press("label:Charlie")?;
    app.press("label:Queue")?;
    app.wait_for("1 track")?;
    Ok(())
}
