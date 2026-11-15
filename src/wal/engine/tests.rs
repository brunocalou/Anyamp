use std::rc::Rc;

use super::{Engine, PlayerState, gui};
use crate::wal::{maki::ObjId, model::Model};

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

fn van_helsing() -> Option<Engine> {
    let home = std::env::var("HOME").ok()?;
    skin(&format!("{home}/Library/Application Support/dev.anyamp.app/Skins/Van_Helsing.wal.wal"))
}

/// Van Helsing shows its buttons while the pointer is over its middle (a
/// script polls `isMouseOverRect` on a ghost layer).
#[test]
fn van_helsing_buttons_show_on_hover() {
    let Some(mut e) = van_helsing() else { return };
    let (_, layout) = gui::windows(&e)[0];
    let ring = gui::find_in(&e, layout, "ani.cbutton").unwrap();
    for t in 0..100 {
        e.tick(t as f64 * 20.0);
    }
    let before = e.gui(ring).unwrap().frame;
    // The cover opens first.
    let cover = gui::find_in(&e, layout, "but.cover").unwrap();
    gui::mouse_down(&mut e, cover, false, 0, 0);
    gui::mouse_up(&mut e, cover, false, 0, 0, true);
    for t in 0..100 {
        e.tick(5_000.0 + t as f64 * 20.0);
    }
    let lid = gui::find_in(&e, layout, "ani.cover").unwrap();
    assert!(!e.gui(lid).unwrap().visible && !e.gui(cover).unwrap().visible, "the cover opened");
    gui::pointer_moved(&mut e, Some((layout, 187, 186)));
    for t in 0..100 {
        e.tick(10_000.0 + t as f64 * 20.0);
    }
    let over = e.gui(ring).unwrap().frame;
    gui::pointer_moved(&mut e, None);
    for t in 0..100 {
        e.tick(15_000.0 + t as f64 * 20.0);
    }
    let after = e.gui(ring).unwrap().frame;
    eprintln!("ring frames: {before} -> {over} -> {after}; errors {:?}", e.errors);
    assert_ne!(before, over, "the buttons come out");
    assert_eq!(after, before, "and go back");
}

/// Van Helsing's PL button shows its playlist, its EQ button its equalizer,
/// and its shade's buttons play.
#[test]
fn van_helsing_buttons_act() {
    let Some(mut e) = van_helsing() else { return };
    let (main, layout) = gui::windows(&e)[0];
    let press = |e: &mut Engine, o: ObjId| {
        gui::mouse_down(e, o, false, 0, 0);
        gui::mouse_up(e, o, false, 0, 0, true);
    };
    let by_action = |e: &Engine, root: ObjId, action: &str| {
        gui::descendants(e, root).into_iter().find(|o| e.gui(*o).is_some_and(|g| g.get("action").eq_ignore_ascii_case(action) && g.get("param").contains("pl") == (action == "toggle")))
    };
    let pl = by_action(&e, layout, "toggle").expect("PL");
    press(&mut e, pl);
    let shown: Vec<_> = gui::windows(&e).iter().map(|(c, _)| e.container(*c).unwrap().id.clone()).collect();
    eprintln!("after PL: {shown:?}, commands {:?}", e.commands);
    assert!(shown.iter().any(|c| c == "playlist"), "the playlist opens");
    let ml = gui::descendants(&e, layout).into_iter().find(|o| e.gui(*o).is_some_and(|g| g.get("param") == "guid:ml")).expect("ML");
    e.commands.clear();
    press(&mut e, ml);
    assert!(matches!(e.commands.as_slice(), [super::Command::OpenLibrary]), "ML opens the library: {:?}", e.commands);
    let eq = gui::find_in(&e, layout, "eq.toggle").unwrap();
    let eqg = gui::find_in(&e, layout, "main.eq").unwrap();
    press(&mut e, eq);
    eprintln!("after EQ: eq group visible {} errors {:?}", e.gui(eqg).unwrap().visible, e.errors);
    assert!(e.gui(eqg).unwrap().visible, "the equalizer shows");
    gui::switch_layout(&mut e, main, "shade");
    let (_, shade) = gui::windows(&e).into_iter().find(|(c, _)| *c == main).unwrap();
    e.commands.clear();
    let play = by_action(&e, shade, "play").expect("shade play");
    press(&mut e, play);
    assert!(!e.commands.is_empty(), "play sends a command");
}

