use std::rc::Rc;

use super::{Engine, PlayerState, gui};
use crate::wal::model::Model;

fn skin(path: &str) -> Option<Engine> {
    let bytes = std::fs::read(path).ok()?;
    let model = Model::load(&bytes).unwrap_or_else(|e| panic!("{path}: {e}"));
    let mut e = Engine::new(Rc::new(model));
    gui::build(&mut e);
    Some(e)
}

fn headamp() -> Option<Engine> {
    let home = std::env::var("HOME").ok()?;
    skin(&format!("{home}/Downloads/HeadAMP.wal"))
}

fn visible(e: &Engine, id: &str) -> Option<bool> {
    let (_, layout) = *gui::windows(e).first()?;
    let o = gui::find_in(e, layout, id)?;
    Some(e.gui(o)?.visible)
}

#[test]
fn headamp_runs_its_scripts() {
    let Some(mut e) = headamp() else { return };
    assert!(e.script_count() >= 3, "scripts: {}", e.script_count());
    let wins = gui::windows(&e);
    assert_eq!(wins.len(), 1, "one window");
    let (_, layout) = wins[0];
    assert_eq!(e.gui(layout).unwrap().rect, [0, 0, 760, 394]);
    eprintln!("errors: {:#?}", e.errors);
    // Stopped: Play shows, Pause hides; playing swaps them.
    assert_eq!(visible(&e, "Play"), Some(true));
    assert_eq!(visible(&e, "Pause"), Some(false));
    gui::set_player(&mut e, PlayerState { status: 1, volume: 200, title: "x".into(), ..PlayerState::default() });
    assert_eq!(visible(&e, "Play"), Some(false));
    assert_eq!(visible(&e, "Pause"), Some(true));
}

#[test]
fn headamp_drawer_slides_open() {
    let Some(mut e) = headamp() else { return };
    let (_, layout) = gui::windows(&e)[0];
    let drawer = gui::find_in(&e, layout, "LeftDrawer").unwrap();
    let x0 = e.gui(drawer).unwrap().rect[0];
    let open = gui::find_in(&e, layout, "LeftDrawerOpen").unwrap();
    gui::mouse_down(&mut e, open, false, 0, 0);
    gui::mouse_up(&mut e, open, false, 0, 0, true);
    for t in 0..100 {
        e.tick(t as f64 * 20.0 + 10_000.0);
    }
    let x1 = e.gui(drawer).unwrap().rect[0];
    eprintln!("drawer {x0} -> {x1}; errors {:?}", e.errors);
    assert_ne!(x0, x1);
}

/// Every skin in `$WAL_CORPUS` builds and runs its scripts.
#[test]
fn corpus_builds() {
    let Ok(dir) = std::env::var("WAL_CORPUS") else { return };
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|x| x != "wal") {
            continue;
        }
        let Some(mut e) = skin(path.to_str().unwrap()) else { continue };
        gui::set_player(&mut e, PlayerState { status: 1, volume: 128, title: "Song".into(), length_ms: 1000, ..PlayerState::default() });
        for t in 0..50 {
            e.tick(t as f64 * 20.0);
        }
        let wins = gui::windows(&e);
        let sizes: Vec<_> = wins.iter().map(|(c, l)| (e.container(*c).unwrap().id.clone(), e.gui(*l).unwrap().rect)).collect();
        eprintln!("{:?}: {} scripts, windows {:?}, {} errors", path.file_name().unwrap(), e.script_count(), sizes, e.errors.len());
        for err in e.errors.iter().take(8) {
            eprintln!("    {err}");
        }
        assert!(!wins.is_empty(), "{path:?} shows no window");
    }
}

#[test]
fn headamp_eq_slider_sets_the_band() {
    let Some(mut e) = headamp() else { return };
    let (_, layout) = gui::windows(&e)[0];
    let ids = gui::descendants(&e, layout);
    let band = ids
        .into_iter()
        .find(|o| e.gui(*o).is_some_and(|g| g.get("action").eq_ignore_ascii_case("eq_band") && g.get("param") == "1"))
        .expect("band 1 slider");
    e.commands.clear();
    gui::mouse_down(&mut e, band, false, 0, 0);
    gui::slider_moved(&mut e, band, 100, false);
    gui::slider_moved(&mut e, band, 100, true);
    gui::mouse_up(&mut e, band, false, 0, 0, true);
    eprintln!("{:?}", e.commands);
    assert!(e.commands.contains(&super::Command::EqBand(0, 100)));
}

#[test]
fn winamp_modern_toggles_its_playlist() {
    let Ok(dir) = std::env::var("WAL_CORPUS") else { return };
    let Some(mut e) = skin(&format!("{dir}/Winamp Modern.wal")) else { return };
    let (_, layout) = gui::windows(&e)[0];
    let pl = gui::descendants(&e, layout)
        .into_iter()
        .find(|o| e.gui(*o).is_some_and(|g| g.get("action").eq_ignore_ascii_case("toggle") && g.get("param").eq_ignore_ascii_case("guid:pl")))
        .expect("PL button");
    let before = gui::windows(&e).len();
    gui::mouse_down(&mut e, pl, false, 0, 0);
    gui::mouse_up(&mut e, pl, false, 0, 0, true);
    let after = gui::windows(&e);
    eprintln!("windows {before} -> {}; errors {:?}", after.len(), e.errors.iter().rev().take(5).collect::<Vec<_>>());
    assert_eq!(after.len(), before + 1);
    assert!(e.gui(pl).unwrap().activated);
}
