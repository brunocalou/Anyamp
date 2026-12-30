//! The player drawn by a modern (`.wal`) skin. The skin runs in the wal
//! engine (its XML objects and MAKI scripts); this draws what the engine
//! holds, each of the skin's windows its own frameless window on the
//! desktops (side by side over the page on the web), and reports the
//! pointer back to it. The engine's requests (play, seek, volume, the
//! equalizer...) reach the player, and the player's state reaches the
//! engine's scripts and widgets.

use std::{
    cell::RefCell,
    collections::HashMap,
    rc::Rc,
    time::Duration,
};

use nsh_core::{element::ImageSrc, prelude::*};

use crate::{
    library,
    player::{self, Status},
    settings::{self, Repeat},
    skins::ModernSkin,
    ui::{steady::steady_image, toast},
    wal::{
        engine::{Command, Engine, PlayerState, gui::{self, Tag}},
        maki::ObjId,
        model::{Font, Model, Rgba as Pixels},
        render::{glyphs, gradient, nine_slice, opaque_rects, three_part},
    },
};

/// What a widget shows, as the views read it.
#[derive(Clone)]
enum Content {
    None,
    Image(ImageSrc),
    /// Bitmap-font text: the rendered line and its size; the alignment.
    Glyphs(ImageSrc, i32, i32, Align),
    Text(TextStyle),
    Slider { track: Option<ImageSrc>, thumb: Option<ImageSrc>, thumb_rect: [i32; 4] },
    Fill([u8; 4]),
    Vis { mode: i32, colors: Vec<[u8; 4]> },
    Playlist,
}

#[derive(Clone, Copy, PartialEq)]
enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, PartialEq)]
struct TextStyle {
    text: String,
    family: String,
    /// Left, right padding; x, y offset.
    pad: [f32; 4],
    size: f32,
    color: [u8; 4],
    bold: bool,
    align: Align,
}

#[derive(Clone)]
struct Look {
    rect: [i32; 4],
    visible: bool,
    alpha: f32,
    active_alpha: f32,
    inactive_alpha: f32,
    /// Identifies `content` (equal keys: the same picture).
    key: String,
    content: Content,
    children: Vec<ObjId>,
    interactive: bool,
    drag: bool,
    /// The skin lets the pointer move the window by it (`move`), whether
    /// or not it also takes presses (a title bar that shades on a double
    /// click).
    movable: bool,
    ghost: bool,
    clip: bool,
    /// Where it takes the pointer, when not its whole box (its image's
    /// opaque parts).
    hit: Option<Rc<Vec<[i32; 4]>>>,
}

impl PartialEq for Look {
    fn eq(&self, o: &Self) -> bool {
        self.rect == o.rect
            && self.visible == o.visible
            && self.alpha == o.alpha
            && self.active_alpha == o.active_alpha
            && self.inactive_alpha == o.inactive_alpha
            && self.key == o.key
            && self.children == o.children
            && self.interactive == o.interactive
            && self.drag == o.drag
            && self.movable == o.movable
            && self.ghost == o.ghost
            && self.hit == o.hit
    }
}

impl Default for Look {
    fn default() -> Self {
        Look {
            rect: [0; 4],
            visible: false,
            alpha: 1.0,
            active_alpha: 1.0,
            inactive_alpha: 1.0,
            key: String::new(),
            content: Content::None,
            children: Vec::new(),
            interactive: false,
            drag: false,
            movable: false,
            ghost: true,
            clip: false,
            hit: None,
        }
    }
}

/// A window of the skin: its container, the layout shown, its title.
#[derive(Clone, PartialEq)]
struct Win {
    container: ObjId,
    layout: ObjId,
    title: String,
    key: String,
    main: bool,
}

struct State {
    engine: Engine,
    looks: HashMap<ObjId, Signal<Look>>,
    images: HashMap<String, ImageSrc>,
    masks: HashMap<String, Option<Rc<Vec<[i32; 4]>>>>,
    windows: Signal<Vec<Win>>,
    skin_id: String,
    /// Font ids → the family their registered TrueType data took.
    families: HashMap<String, String>,
    /// The player's owner: the looks' signals live under it, as long as
    /// the engine, whichever view first asked for them.
    owner: Owner,
    /// On the web, where each window was dragged to, by window: kept as
    /// its layout changes (shade and back).
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    pans: HashMap<String, Pan>,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
    /// The visualizer's latest levels (0..1) and waveform (-1..1).
    static VIS: Cell<Option<Signal<(Vec<f32>, Vec<f32>)>>> = const { Cell::new(None) };
}

use std::cell::Cell;

/// Runs `f` on the engine (if it is not already busy), then brings the
/// views and the player up to date.
fn with<R>(f: impl FnOnce(&mut Engine) -> R) -> Option<R> {
    let r = STATE.with(|s| {
        let mut s = s.try_borrow_mut().ok()?;
        let st = s.as_mut()?;
        Some(f(&mut st.engine))
    });
    flush();
    r
}

fn pixels_src(p: &Pixels) -> ImageSrc {
    ImageSrc::rgba(p.w.max(1), p.h.max(1), if p.w == 0 || p.h == 0 { vec![0; 4] } else { p.data.clone() })
}

impl State {
    /// An image of the skin, cached: `name` at its size, or tiled to `w`×`h`.
    fn image(&mut self, name: &str, tile: Option<(i32, i32)>) -> Option<ImageSrc> {
        if name.is_empty() {
            return None;
        }
        let key = match tile {
            Some((w, h)) => format!("{name}|{w}x{h}"),
            None => name.to_owned(),
        };
        if let Some(i) = self.images.get(&key) {
            return Some(i.clone());
        }
        let px = self.engine.model.bitmap(name)?;
        let px = match tile {
            Some((w, h)) if w > 0 && h > 0 => px.tiled(w as u32, h as u32),
            _ => px,
        };
        let src = pixels_src(&px);
        self.images.insert(key, src.clone());
        Some(src)
    }

    fn cached(&mut self, key: String, make: impl FnOnce(&Model) -> Option<Pixels>) -> Option<ImageSrc> {
        if let Some(i) = self.images.get(&key) {
            return Some(i.clone());
        }
        let px = make(&self.engine.model)?;
        let src = pixels_src(&px);
        if self.images.len() > 4000 {
            self.images.clear();
        }
        self.images.insert(key, src.clone());
        Some(src)
    }

    fn look(&mut self, id: ObjId) -> Look {
        let e = &self.engine;
        let Some(g) = e.gui(id) else { return Look::default() };
        let tag = g.tag;
        let mut look = Look {
            rect: g.rect,
            visible: g.visible,
            alpha: g.alpha() as f32 / 255.0,
            active_alpha: g.int("activealpha", 255).clamp(0, 255) as f32 / 255.0,
            inactive_alpha: {
                let a = g.int("inactivealpha", 255);
                (if a == 1 { 0 } else if a == 254 { 255 } else { a }).clamp(0, 255) as f32 / 255.0
            },
            key: String::new(),
            content: Content::None,
            children: g.children.clone(),
            interactive: false,
            drag: false,
            movable: false,
            ghost: g.flag("ghost", false),
            clip: matches!(tag, Tag::Group | Tag::Layout),
            hit: None,
        };
        let listened = e.listens_pointer(id);
        let move_default = matches!(tag, Tag::Layer | Tag::AnimLayer | Tag::Layout);
        let movable = g.flag("move", move_default);
        let has_dbl = !g.get("dblclickaction").is_empty();
        // Groups pass the pointer to what they hold.
        look.interactive = !matches!(tag, Tag::Group | Tag::Layout)
            && (listened || has_dbl)
            || has_dbl
            || matches!(tag, Tag::Button | Tag::Toggle | Tag::NStates | Tag::Slider | Tag::Vis)
            || (tag == Tag::Text && g.get("display").eq_ignore_ascii_case("time"));
        look.drag = movable && !look.interactive;
        look.movable = movable;
        let (w, h) = (g.rect[2], g.rect[3]);
        let rev = g.rev;
        match tag {
            // A layer with a negative `regionop` cuts its opaque pixels out
            // of the window's shape (often a magenta mask): nothing of it
            // shows, and the pointer goes through it.
            Tag::Layer if g.int("regionop", 0) < 0 => {
                look.hit = Some(Rc::new(Vec::new()));
            }
            Tag::Layer | Tag::Group | Tag::Layout => {
                let name = if tag == Tag::Layer { g.get("image") } else { g.get("background") }.to_owned();
                let tile = g.flag("tile", false);
                if !name.is_empty() {
                    look.key = format!("{name}|{tile}|{w}x{h}|{rev}");
                    let tiled = tile.then_some((w, h));
                    if let Some(src) = self.image(&name, tiled) {
                        look.content = Content::Image(src);
                    }
                    if !tile {
                        let mkey = format!("{name}|{w}x{h}");
                        if !self.masks.contains_key(&mkey) {
                            let mask = self.engine.model.bitmap(&name).and_then(|px| opaque_rects(&px, w, h)).map(Rc::new);
                            self.masks.insert(mkey.clone(), mask);
                        }
                        look.hit = self.masks.get(&mkey).cloned().flatten();
                    }
                }
            }
            Tag::Button | Tag::Toggle | Tag::NStates => {
                let (base, down, hover, active) = if tag == Tag::NStates {
                    let st = g.state;
                    (format!("{}{st}", g.get("image")), format!("{}{st}", g.get("downimage")), format!("{}{st}", g.get("hoverimage")), String::new())
                } else {
                    (g.get("image").to_owned(), g.get("downimage").to_owned(), g.get("hoverimage").to_owned(), g.get("activeimage").to_owned())
                };
                let pick = if g.pressed && !g.get("downimage").is_empty() {
                    down
                } else if g.hover && !g.get("hoverimage").is_empty() {
                    hover
                } else if g.activated && !active.is_empty() {
                    active
                } else {
                    base
                };
                look.key = format!("{pick}|{rev}");
                if let Some(src) = self.image(&pick, None) {
                    look.content = Content::Image(src);
                }
            }
            Tag::Status => {
                let name = match e.player.status {
                    1 => g.get("playbitmap"),
                    -1 => g.get("pausebitmap"),
                    _ => g.get("stopbitmap"),
                }
                .to_owned();
                look.key = name.clone();
                if let Some(src) = self.image(&name, None) {
                    look.content = Content::Image(src);
                }
            }
            Tag::AnimLayer => {
                let name = g.get("image").to_owned();
                let frame = g.frame;
                let fw = g.int("framewidth", 0);
                let fh = g.int("frameheight", 0);
                look.key = format!("{name}|{frame}|{w}x{h}");
                let key = look.key.clone();
                let frame_of = move |m: &Model| -> Option<Pixels> {
                    let px = m.bitmap(&name)?;
                    let (iw, ih) = (px.w as i32, px.h as i32);
                    Some(if fh > 0 || (fw == 0 && h > 0 && h < ih && w >= iw) {
                        let fh = if fh > 0 { fh } else { h };
                        px.crop(0, frame * fh, iw, fh)
                    } else {
                        let fw = if fw > 0 { fw } else if w > 0 { w } else { iw };
                        px.crop(frame * fw, 0, fw, ih)
                    })
                };
                // The frame's opaque parts take the pointer (a frame
                // showing nothing lets it through to what is under it).
                let mkey = format!("{key}|hit");
                if !self.masks.contains_key(&mkey) {
                    let mask = frame_of(&self.engine.model).and_then(|f| opaque_rects(&f, w, h)).map(Rc::new);
                    self.masks.insert(mkey.clone(), mask);
                }
                look.hit = self.masks.get(&mkey).cloned().flatten().or_else(|| Some(Rc::new(Vec::new())));
                look.content = self.cached(key, &frame_of).map_or(Content::None, Content::Image);
            }
            Tag::Grid | Tag::ProgressGrid => {
                let parts: Vec<String> = ["topleft", "top", "topright", "left", "middle", "right", "bottomleft", "bottom", "bottomright"]
                    .iter()
                    .map(|k| g.get(k).to_owned())
                    .collect();
                let fill = if tag == Tag::ProgressGrid {
                    let p = &e.player;
                    if p.length_ms > 0 { (p.position_ms as f64 / p.length_ms as f64).clamp(0.0, 1.0) } else { 0.0 }
                } else {
                    1.0
                };
                let orient = g.get("orientation").to_ascii_lowercase();
                let (fw, fh) = if orient == "top" || orient == "bottom" { (w, (h as f64 * fill) as i32) } else { ((w as f64 * fill) as i32, h) };
                look.key = format!("{}|{fw}x{fh}", parts.join(","));
                let key = look.key.clone();
                look.content = self.cached(key, |m| Some(nine_slice(m, &parts, fw.max(0), fh.max(0)))).map_or(Content::None, Content::Image);
            }
            Tag::Slider => {
                let (lo, hi) = g.range();
                let span = (hi - lo).abs().max(1) as f64;
                let frac = ((g.pos - lo.min(hi)) as f64 / span).clamp(0.0, 1.0);
                let frac = if hi < lo { 1.0 - frac } else { frac };
                let thumb_name = if g.pressed && !g.get("downthumb").is_empty() {
                    g.get("downthumb")
                } else if g.hover && !g.get("hoverthumb").is_empty() {
                    g.get("hoverthumb")
                } else {
                    g.get("thumb")
                }
                .to_owned();
                let (tw, th) = e.model.bitmap_size(&thumb_name).unwrap_or((0, 0));
                let vertical = g.is_vertical();
                let thumb_rect = if vertical {
                    let travel = (h - th).max(0) as f64;
                    [(w - tw) / 2, ((1.0 - frac) * travel) as i32, tw, th]
                } else {
                    let travel = (w - tw).max(0) as f64;
                    [(frac * travel) as i32, (h - th) / 2, tw, th]
                };
                let bars = [g.get("barleft").to_owned(), g.get("barmiddle").to_owned(), g.get("barright").to_owned()];
                let track_key = format!("{}|{w}x{h}|{vertical}", bars.join(","));
                let track = if bars.iter().all(String::is_empty) {
                    None
                } else {
                    self.cached(track_key.clone(), |m| Some(three_part(m, &bars, w, h, vertical)))
                };
                look.key = format!("{track_key}|{thumb_name}|{thumb_rect:?}");
                let thumb = self.image(&thumb_name, None);
                look.content = Content::Slider { track, thumb, thumb_rect };
            }
            Tag::Text => {
                let text = crate::wal::engine::natives_display_text(e, id);
                let font = g.get("font").to_ascii_lowercase();
                let align = match g.get("align").to_ascii_lowercase().as_str() {
                    "center" => Align::Center,
                    "right" => Align::Right,
                    _ => Align::Left,
                };
                match e.model.fonts.get(&font).cloned() {
                    Some(Font::Bitmap { image, cw, ch, hs, .. }) => {
                        look.key = format!("{font}|{text}|{align:?}", align = align as u8);
                        let key = look.key.clone();
                        let tw = text.chars().count() as i32 * (cw + hs);
                        let img = self.cached(key, |m| Some(glyphs(m, &image, cw, ch, hs, &text)));
                        look.content = img.map_or(Content::None, |i| Content::Glyphs(i, tw.max(1), ch, align));
                    }
                    other => {
                        let color = e.model.color(g.param("color").unwrap_or("255,255,255")).unwrap_or([255, 255, 255, 255]);
                        // A font of the skin, or a system family by name.
                        let family = match other {
                            Some(Font::TrueType { .. }) => self.families.get(&font).cloned().unwrap_or_else(|| "Arial".into()),
                            _ if !font.is_empty() && !font.contains('.') => windows_family(&font).map_or_else(|| g.get("font").to_owned(), str::to_owned),
                            _ => "Arial".into(),
                        };
                        let style = TextStyle {
                            pad: [
                                g.int("leftpadding", 0) as f32,
                                g.int("rightpadding", 0) as f32,
                                g.int("offsetx", 0) as f32,
                                g.int("offsety", 0) as f32,
                            ],
                            family,
                            text: text.clone(),
                            size: g.int("fontsize", 14).clamp(6, 64) as f32,
                            color,
                            bold: g.flag("bold", false),
                            align,
                        };
                        look.key = format!("t|{text}|{}|{color:?}|{}|{}|{}|{:?}", style.size, style.bold, align as u8, style.family, style.pad);
                        look.content = Content::Text(style);
                    }
                }
            }
            Tag::Rect => {
                let color = e.model.color(g.get("color")).unwrap_or([0, 0, 0, 255]);
                if g.flag("filled", true) {
                    look.key = format!("{color:?}");
                    look.content = Content::Fill(color);
                } else {
                    look.key = format!("outline|{color:?}|{w}x{h}");
                    let key = look.key.clone();
                    look.content = self
                        .cached(key, |_| {
                            let mut p = Pixels::new(w.max(1) as u32, h.max(1) as u32);
                            for y in 0..p.h {
                                for x in 0..p.w {
                                    if x == 0 || y == 0 || x == p.w - 1 || y == p.h - 1 {
                                        let i = ((y * p.w + x) * 4) as usize;
                                        p.data[i..i + 4].copy_from_slice(&color);
                                    }
                                }
                            }
                            Some(p)
                        })
                        .map_or(Content::None, Content::Image);
                }
            }
            Tag::Gradient => {
                let num = |k: &str, d: f64| g.param(k).and_then(|v| v.trim().parse::<f64>().ok()).unwrap_or(d);
                let line = [num("gradient_x1", 0.0), num("gradient_y1", 0.0), num("gradient_x2", 1.0), num("gradient_y2", 1.0)];
                let mut stops: Vec<(f64, [u8; 4])> = g
                    .get("points")
                    .split(';')
                    .filter_map(|p| {
                        let (pos, c) = p.split_once('=')?;
                        let parts: Vec<i32> = c.split(',').map(|x| x.trim().parse().unwrap_or(255)).collect();
                        let ch = |i: usize| parts.get(i).copied().unwrap_or(255).clamp(0, 255) as u8;
                        Some((pos.trim().parse().ok()?, [ch(0), ch(1), ch(2), ch(3)]))
                    })
                    .collect();
                stops.sort_by(|a, b| a.0.total_cmp(&b.0));
                look.key = format!("grad|{line:?}|{}|{w}x{h}", g.get("points"));
                let key = look.key.clone();
                look.content = self.cached(key, |_| Some(gradient(&line, &stops, w, h))).map_or(Content::None, Content::Image);
            }
            Tag::Vis => {
                let mut colors: Vec<[u8; 4]> = (1..=16)
                    .map(|i| {
                        let def = vis_default(i);
                        g.param(&format!("colorband{i}")).or(g.param("colorallbands")).and_then(|c| e.model.color(c)).unwrap_or(def)
                    })
                    .collect();
                colors.push(g.param("colorbandpeak").and_then(|c| e.model.color(c)).unwrap_or([150, 150, 150, 255]));
                colors.push(g.param("colorosc1").or(g.param("colorallosc")).and_then(|c| e.model.color(c)).unwrap_or([255, 255, 255, 255]));
                look.key = format!("vis|{}|{colors:?}", g.vis_mode);
                look.content = Content::Vis { mode: g.vis_mode, colors };
            }
            Tag::Holder => {
                let hold = format!("{};{};{}", g.get("hold"), g.get("component"), g.get("param")).to_ascii_lowercase();
                if hold.split(';').any(|h| gui::symbolic_guid(h) == "{45f3f7c1-a6f3-4ee6-a15e-125e92fc3f8d}") || hold.contains("@all@") {
                    look.content = Content::Playlist;
                    look.key = "playlist".into();
                }
            }
            _ => {}
        }
        look
    }
}

fn vis_default(i: i32) -> [u8; 4] {
    // A green to red ramp, red at the top band.
    let t = (i - 1) as f32 / 15.0;
    [(255.0 * (1.0 - t)) as u8, (80.0 + 175.0 * t) as u8, 40, 255]
}

/// Brings views and the player up to date with the engine.
fn flush() {
    let Some((updates, windows, commands, store)) = STATE.with(|s| {
        let mut s = s.try_borrow_mut().ok()?;
        let st = s.as_mut()?;
        let dirty = st.engine.take_dirty();
        let mut updates = Vec::new();
        for id in dirty {
            if let Some(sig) = st.looks.get(&id).copied() {
                let look = st.look(id);
                updates.push((sig, look));
            }
        }
        let windows = if std::mem::take(&mut st.engine.windows_dirty) {
            Some((
                st.windows,
                gui::windows(&st.engine)
                    .into_iter()
                    .map(|(c, l)| {
                        let cont = st.engine.container(c);
                        let id = cont.map(|x| x.id.clone()).unwrap_or_default();
                        Win {
                            container: c,
                            layout: l,
                            title: cont.map(|x| x.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| id.clone()),
                            key: id.to_ascii_lowercase(),
                            main: id.eq_ignore_ascii_case("main"),
                        }
                    })
                    .collect::<Vec<_>>(),
            ))
        } else {
            None
        };
        let commands = std::mem::take(&mut st.engine.commands);
        let store = std::mem::take(&mut st.engine.store_dirty).then(|| (st.skin_id.clone(), st.engine.store.clone()));
        Some((updates, windows, commands, store))
    }) else {
        return;
    };
    for (sig, look) in updates {
        // A look whose player is gone (the skin was switched off as this
        // ran) is left alone.
        if untracked(|| sig.try_get()).is_some_and(|l| l != look) {
            sig.set(look);
        }
    }
    if let Some((sig, w)) = windows
        && untracked(|| sig.try_get()).is_some_and(|old| old != w)
    {
        sig.set(w);
    }
    for c in commands {
        run(c);
    }
    if let Some((id, store)) = store {
        crate::persist::save(&store_key(&id), &store);
    }
}

fn store_key(skin: &str) -> String {
    format!("wal-store-{skin}")
}

/// Carries out what the skin asked.
fn run(c: Command) {
    match c {
        Command::Play => match untracked(player::status) {
            Status::Paused => player::resume(),
            Status::Playing => player::seek(0),
            _ => {
                if player::queue_len() > 0 {
                    player::play_at(untracked(player::index).unwrap_or(0));
                } else {
                    eject();
                }
            }
        },
        Command::Pause => match untracked(player::status) {
            Status::Playing => player::pause(),
            Status::Paused => player::resume(),
            _ => {}
        },
        Command::Stop => player::stop(),
        Command::Prev => player::previous(),
        Command::Next => player::next(),
        Command::Eject => eject(),
        Command::Seek(ms) => player::seek(ms.max(0) as u64),
        Command::Volume(v) => player::set_volume(v.clamp(0, 255) as f32 / 255.0),
        Command::Pan(v) => player::set_balance(v.clamp(-127, 127) as f32 / 127.0),
        Command::EqBand(i, v) => player::set_eq(|e| e.bands[i.min(9)] = v.clamp(-127, 127) as f32 / 127.0 * 12.0),
        Command::Preamp(v) => player::set_eq(|e| e.preamp = v.clamp(-127, 127) as f32 / 127.0 * 12.0),
        Command::EqOn(on) => player::set_eq(|e| e.enabled = on),
        Command::Shuffle(on) => {
            if untracked(player::shuffle) != on {
                player::toggle_shuffle();
            }
        }
        Command::Repeat(r) => {
            let want = match r {
                0 => Repeat::Off,
                1 => Repeat::All,
                _ => Repeat::One,
            };
            for _ in 0..3 {
                if untracked(player::repeat) == want {
                    break;
                }
                player::cycle_repeat();
            }
        }
        Command::ClosePlayer => crate::pages::winamp::close_player(),
        Command::Minimize => {}
        Command::OpenMain => crate::windows::show_main(),
        Command::OpenLibrary => {
            crate::shell::go(crate::shell::Route::Library);
            crate::windows::show_main();
        }
        Command::Menu(_) => crate::windows::show_main(),
        Command::Message(m) => toast::info(m),
        Command::OpenUrl(_) => {}
    }
}

fn eject() {
    crate::ui::root::spawn_task(async {
        match library::import_local_tracks(library::Import::Files).await {
            Ok((_, tracks)) if !tracks.is_empty() => player::play_list(tracks, 0),
            Ok(_) => {}
            Err(e) => toast::error(e),
        }
    });
}

/// The player's state as the skin sees it.
fn player_state() -> PlayerState {
    let track = player::current();
    let eq = player::eq();
    let db = |v: f32| (v / 12.0 * 127.0).round().clamp(-127.0, 127.0) as i32;
    let mut bands = [0; 10];
    for (b, v) in bands.iter_mut().zip(eq.bands) {
        *b = db(v);
    }
    let processed = player::media().processed;
    PlayerState {
        status: match player::status() {
            Status::Playing => 1,
            Status::Paused => -1,
            _ => 0,
        },
        position_ms: player::position() as i32,
        length_ms: player::duration().unwrap_or(0) as i32,
        volume: (player::volume() * 255.0).round() as i32,
        pan: (player::balance() * 127.0).round() as i32,
        title: track.as_ref().map(|t| t.title.clone()).unwrap_or_default(),
        artist: track.as_ref().map(|t| t.artist.clone()).unwrap_or_default(),
        album: track.as_ref().map(|t| t.album.clone()).unwrap_or_default(),
        file: track.as_ref().map(|t| t.locator.clone()).unwrap_or_default(),
        info: if processed { "44khz stereo".into() } else { track.as_ref().map(|t| t.source.clone()).unwrap_or_default() },
        bitrate: 0,
        samplerate: if processed { 44100 } else { 0 },
        eq_bands: bands,
        preamp: db(eq.preamp),
        eq_on: eq.enabled,
        shuffle: player::shuffle(),
        repeat: match player::repeat() {
            Repeat::Off => 0,
            Repeat::All => 1,
            Repeat::One => -1,
        },
        vu: (0, 0),
    }
}

/// The signal of `id`'s look (made on first use).
fn look_of(id: ObjId) -> Signal<Look> {
    if let Some(sig) = STATE.with(|s| s.borrow().as_ref().and_then(|st| st.looks.get(&id).copied())) {
        return sig;
    }
    let (look, owner) = STATE
        .with(|s| s.borrow_mut().as_mut().map(|st| (st.look(id), Some(st.owner))))
        .unwrap_or_default();
    // Made under the player, not the view asking: a layout or window that
    // goes away would otherwise take the signal with it while the engine
    // still updates it.
    let make = move || signal_with(look, SignalEquals::Never);
    let sig = match owner {
        Some(owner) => owner.run(make),
        None => make(),
    };
    STATE.with(|s| {
        if let Some(st) = s.borrow_mut().as_mut() {
            st.looks.insert(id, sig);
        }
    });
    sig
}

/// On the web, the offset a skin window's drag areas pan it by (the
/// desktops move the window itself).
#[derive(Clone, Copy)]
struct Pan(AnimatedValue, AnimatedValue);

/// `v` as an area that moves its window: the system's window drag on the
/// desktops; on the web, a pan of the window over the page.
fn drag_area(v: View) -> View {
    match use_context::<Pan>() {
        Some(Pan(x, y)) => v.pan_values(Some(&x), Some(&y)).cursor(Cursor::Grab),
        None => v.window_drag(true),
    }
}

/// On the web, a widget that takes presses and also moves its window (a
/// title bar that shades on a double click) pans it once the pointer moves;
/// a press or a double click stays the widget's. The desktops leave it as
/// it is: a system window drag would take its presses.
fn pans_too(v: View) -> View {
    match use_context::<Pan>() {
        Some(Pan(x, y)) => v.pan_values(Some(&x), Some(&y)),
        None => v,
    }
}

fn rgba_color(c: [u8; 4]) -> nsh_core::color::Rgba {
    rgba(((c[0] as u32) << 24) | ((c[1] as u32) << 16) | ((c[2] as u32) << 8) | c[3] as u32)
}

/// The family of a Windows font named by its file (`trebuc` for
/// Trebuchet MS), as skins made on Windows name them.
fn windows_family(file: &str) -> Option<&'static str> {
    Some(match file.trim_end_matches(".ttf") {
        "trebuc" | "trebucbd" | "trebucit" | "trebucbi" => "Trebuchet MS",
        "arial" | "arialbd" | "ariali" | "arialbi" => "Arial",
        "tahoma" | "tahomabd" => "Tahoma",
        "verdana" | "verdanab" | "verdanai" | "verdanaz" => "Verdana",
        "georgia" | "georgiab" | "georgiai" | "georgiaz" => "Georgia",
        "times" | "timesbd" | "timesi" | "timesbi" => "Times New Roman",
        "cour" | "courbd" | "couri" | "courbi" => "Courier New",
        "comic" | "comicbd" => "Comic Sans MS",
        "impact" => "Impact",
        "lucon" => "Lucida Console",
        _ => return None,
    })
}

/// Where the pointer is in the window, in skin pixels.
fn at(p: Point<Points>) -> (i32, i32) {
    (p.x.0 as i32, p.y.0 as i32)
}

/// A slider position for a pointer at `local` in a slider of `look`.
fn slider_pos(id: ObjId, local: (f32, f32)) -> Option<i32> {
    STATE.with(|s| {
        let s = s.borrow();
        let st = s.as_ref()?;
        let g = st.engine.gui(id)?;
        let (lo, hi) = g.range();
        let (tw, th) = st.engine.model.bitmap_size(g.get("thumb")).unwrap_or((0, 0));
        let (w, h) = (g.rect[2] as f32, g.rect[3] as f32);
        let frac = if g.is_vertical() {
            1.0 - ((local.1 - th as f32 / 2.0) / (h - th as f32).max(1.0)).clamp(0.0, 1.0)
        } else {
            ((local.0 - tw as f32 / 2.0) / (w - tw as f32).max(1.0)).clamp(0.0, 1.0)
        };
        Some(lo + ((hi - lo) as f32 * frac).round() as i32)
    })
}

/// One of the skin's objects, and its children.
fn object(id: ObjId, focused: Signal<bool>) -> View {
    let look = look_of(id);
    let get = move |f: fn(&Look) -> f32| move || look.with(f);
    let x = get(|l| l.rect[0] as f32);
    let y = get(|l| l.rect[1] as f32);
    let w = get(|l| l.rect[2] as f32);
    let h = get(|l| l.rect[3] as f32);
    let opacity = move || {
        look.with(|l| l.alpha * if focused.get() { l.active_alpha } else { l.inactive_alpha })
    };
    let (interactive, drag, movable, ghost, clip, hit) =
        look.with_untracked(|l| (l.interactive, l.drag, l.movable, l.ghost, l.clip, l.hit.clone()));
    let mut v = view()
        .absolute()
        .left(move || px(x()))
        .top(move || px(y()))
        .w(move || px(w()))
        .h(move || px(h()))
        .opacity(opacity)
        .style_when(move || !look.with(|l| l.visible), |s| s.hidden());
    if clip {
        v = v.overflow_hidden();
    }
    // What it draws: made again when it draws something of another kind.
    // Pictures that change (an animation's frames, a slider's thumb, text
    // in a bitmap font) follow the look in the views already there, which
    // keep the last picture until the next one is ready (`steady_image`).
    let shape = computed(move || look.with(shape_of));
    v = v.child(dynamic(move || {
        let _ = shape.get();
        let content = look.with_untracked(|l| l.content.clone());
        untracked(move || content_view(id, content, look).into_element())
    }));
    // Shaped: only the image's opaque parts take the pointer (as they are
    // now: an animation's frames change them), under what it holds (a
    // shade's background under its buttons).
    let shaped = !ghost && !interactive && hit.is_some();
    if shaped {
        let rects = computed(move || look.with(|l| l.hit.clone()));
        v = v.child(dynamic(move || {
            let rects = rects.get().unwrap_or_default();
            let mut areas = view().absolute().inset_0().pointer_events(PointerEvents::BoxNone);
            for r in rects.iter() {
                let area = view().absolute().left(px(r[0] as f32)).top(px(r[1] as f32)).w(px(r[2] as f32)).h(px(r[3] as f32));
                areas = areas.child(if drag { drag_area(area) } else { area });
            }
            areas.into_element()
        }));
    }
    // Its children.
    v = v.child(each(move || look.with(|l| l.children.clone()), |c: &ObjId| *c, move |c, _| object(c.get_untracked(), focused)));
    if ghost {
        return v.pointer_events(PointerEvents::None);
    }
    if !interactive {
        if shaped {
            return v.pointer_events(PointerEvents::BoxNone);
        }
        // A group without a background holds the pointer nowhere itself.
        let image = look.with_untracked(|l| matches!(l.content, Content::Image(_)));
        return if drag && (image || !clip) {
            drag_area(v)
        } else {
            v.pointer_events(PointerEvents::BoxNone)
        };
    }
    let is_slider = STATE.with(|s| s.borrow().as_ref().and_then(|st| st.engine.gui(id).map(|g| g.tag == Tag::Slider))).unwrap_or(false);
    // A slider's drag is its own; anything else movable can move the window.
    if movable && !is_slider {
        v = pans_too(v);
    }
    v = v
        .window_drag(false)
        .on_mouse_enter(move |_: &MouseEvent| {
            with(|e| gui::hover(e, id, true));
        })
        .on_mouse_leave(move |_: &MouseEvent| {
            with(|e| gui::hover(e, id, false));
        });
    v = if is_slider {
        // A slider holds the pointer from press to release, wherever it
        // goes (leaving the thin slider does not end the drag): its value
        // follows the pointer and is set where it lets go.
        let set_at = move |e: &ResponderEvent, done: bool| {
            let (lx, ly) = (e.location.x.0, e.location.y.0);
            if let Some(p) = slider_pos(id, (lx, ly)) {
                with(|en| gui::slider_moved(en, id, p, done));
            }
            (lx, ly)
        };
        let end = move |e: &ResponderEvent| {
            let (px_, py) = at(e.page);
            let (lx, ly) = set_at(e, true);
            let inside = look.with_untracked(|l| lx >= 0.0 && ly >= 0.0 && lx < l.rect[2] as f32 && ly < l.rect[3] as f32);
            with(|en| gui::mouse_up(en, id, false, px_, py, inside));
        };
        v.claim_touches(TouchClaim::on_start().ask(|r: &ClaimRequest| r.claim()))
            .keep_touches(true)
            .on_responder_grant(move |e: &ResponderEvent| {
                let (px_, py) = at(e.page);
                with(|en| gui::mouse_down(en, id, false, px_, py));
                set_at(e, false);
            })
            .on_responder_move(move |e: &ResponderEvent| {
                set_at(e, false);
            })
            .on_responder_release(end)
            .on_responder_terminate(end)
    } else {
        v.on_press_down(move |ev: &PressEvent| {
            let (px_, py) = at(ev.page_position);
            if ev.clicks >= 2 {
                with(|e| gui::double_click(e, id, px_, py));
                return;
            }
            with(|e| gui::mouse_down(e, id, false, px_, py));
        })
        .on_press_up(move |ev: &PressEvent| {
            let (px_, py) = at(ev.page_position);
            let (lx, ly) = (ev.position.x.0, ev.position.y.0);
            let inside = look.with_untracked(|l| lx >= 0.0 && ly >= 0.0 && lx < l.rect[2] as f32 && ly < l.rect[3] as f32);
            with(|e| gui::mouse_up(e, id, false, px_, py, inside));
        })
    };
    v = v
        .on_context_menu(move |ev: &ContextMenuEvent| {
            let _ = ev;
            with(|e| {
                gui::mouse_down(e, id, true, 0, 0);
                gui::mouse_up(e, id, true, 0, 0, true);
            });
        });
    v
}

/// What kind of thing a look draws: equal shapes draw in the same views,
/// whose pictures and places follow the look.
fn shape_of(l: &Look) -> String {
    match &l.content {
        Content::Image(_) => "image".into(),
        Content::Glyphs(..) => "glyphs".into(),
        Content::Slider { track, thumb, .. } => format!("slider|{}|{}", track.is_some(), thumb.is_some()),
        _ => format!("other|{}", l.key),
    }
}

/// Where bitmap-font text of `w`×`h` sits in a look's box.
fn glyphs_box(l: &Look, w: i32, h: i32, align: Align) -> [f32; 4] {
    let (lw, lh) = (l.rect[2], l.rect[3]);
    let left = match align {
        Align::Left => 0,
        Align::Center => (lw - w) / 2,
        Align::Right => lw - w,
    };
    [left as f32, ((lh - h) / 2) as f32, w as f32, h as f32]
}

fn content_view(id: ObjId, content: Content, look: Signal<Look>) -> View {
    let _ = id;
    // What an object draws never takes the pointer itself: the object does,
    // over its box or its image's opaque parts (the playlist scrolls).
    if matches!(content, Content::Playlist) {
        return playlist_view();
    }
    drawing(content, look).pointer_events(PointerEvents::None)
}

fn drawing(content: Content, look: Signal<Look>) -> View {
    match content {
        Content::None => view(),
        Content::Image(first) => steady_image(move || {
            look.with(|l| match &l.content {
                Content::Image(src) => src.clone(),
                _ => first.clone(),
            })
        })
        .absolute()
        .inset_0(),
        Content::Glyphs(first, w, h, align) => {
            let first_box = look.with_untracked(|l| glyphs_box(l, w, h, align));
            let at = computed(move || {
                look.with(|l| match &l.content {
                    Content::Glyphs(_, w, h, align) => glyphs_box(l, *w, *h, *align),
                    _ => first_box,
                })
            });
            steady_image(move || {
                look.with(|l| match &l.content {
                    Content::Glyphs(src, ..) => src.clone(),
                    _ => first.clone(),
                })
            })
            .absolute()
            .left(move || px(at.with(|b| b[0])))
            .top(move || px(at.with(|b| b[1])))
            .w(move || px(at.with(|b| b[2])))
            .h(move || px(at.with(|b| b[3])))
        }
        Content::Text(style) => {
            let t = text(style.text.clone())
                .font_family(SharedString::from(style.family.clone()))
                .text_size(px(style.size))
                .text_color(rgba_color(style.color))
                .number_of_lines(1);
            let t = if style.bold { t.font_weight(FontWeight::BOLD) } else { t };
            let t = match style.align {
                Align::Left => t,
                Align::Center => t.text_center(),
                Align::Right => t.text_right(),
            };
            view()
                .absolute()
                .top(px(style.pad[3]))
                .bottom(px(-style.pad[3]))
                .left(px(style.pad[0] + style.pad[2]))
                .right(px(style.pad[1] - style.pad[2]))
                .justify_center()
                .child(t.w_full())
        }
        Content::Slider { track, thumb, thumb_rect } => {
            // The slider's parts as the look has them now (the first ones
            // while the look turns into something else).
            let part = move |first: ImageSrc, pick: fn(&Content) -> Option<&ImageSrc>| {
                move || look.with(|l| pick(&l.content).cloned().unwrap_or_else(|| first.clone()))
            };
            let rect = computed(move || {
                look.with(|l| match &l.content {
                    Content::Slider { thumb_rect, .. } => *thumb_rect,
                    _ => thumb_rect,
                })
            });
            let mut v = view().absolute().inset_0();
            if let Some(t) = track {
                let track = part(t, |c| match c {
                    Content::Slider { track, .. } => track.as_ref(),
                    _ => None,
                });
                v = v.child(steady_image(track).absolute().inset_0());
            }
            if let Some(t) = thumb {
                let thumb = part(t, |c| match c {
                    Content::Slider { thumb, .. } => thumb.as_ref(),
                    _ => None,
                });
                v = v.child(
                    steady_image(thumb)
                        .absolute()
                        .left(move || px(rect.with(|r| r[0]) as f32))
                        .top(move || px(rect.with(|r| r[1]) as f32))
                        .w(move || px(rect.with(|r| r[2]) as f32))
                        .h(move || px(rect.with(|r| r[3]) as f32)),
                );
            }
            v
        }
        Content::Fill(c) => view().absolute().inset_0().bg(rgba_color(c)),
        Content::Vis { mode, colors } => vis_view(mode, colors, look),
        Content::Playlist => playlist_view(),
    }
}

/// The spectrum or oscilloscope, drawn from the latest levels.
fn vis_view(mode: i32, colors: Vec<[u8; 4]>, look: Signal<Look>) -> View {
    if mode == 0 {
        return view();
    }
    let Some(levels) = VIS.with(Cell::get) else { return view() };
    let frame = move || {
        let (w, h) = look.with_untracked(|l| (l.rect[2].max(1) as u32, l.rect[3].max(1) as u32));
        levels.with(|(lv, wave)| draw_vis(mode, &colors, lv, wave, w, h))
    };
    steady_image(frame).absolute().inset_0()
}

fn draw_vis(mode: i32, colors: &[[u8; 4]], levels: &[f32], wave: &[f32], w: u32, h: u32) -> ImageSrc {
    let mut px = vec![0u8; (w * h * 4) as usize];
    let mut put = |x: u32, y: u32, c: [u8; 4]| {
        if x < w && y < h {
            let i = ((y * w + x) * 4) as usize;
            px[i..i + 4].copy_from_slice(&c);
        }
    };
    if mode == 1 {
        let bars = levels.len().max(1) as u32;
        let bw = (w / bars).max(1);
        for (i, l) in levels.iter().enumerate() {
            let top = ((1.0 - l.clamp(0.0, 1.0)) * h as f32) as u32;
            for y in top..h {
                let band = ((y as f32 / h as f32) * 16.0) as usize;
                let c = colors.get(band.min(15)).copied().unwrap_or([255, 255, 255, 255]);
                for x in 0..bw.saturating_sub(1).max(1) {
                    put(i as u32 * bw + x, y, c);
                }
            }
        }
    } else {
        let c = colors.get(17).copied().unwrap_or([255, 255, 255, 255]);
        let n = wave.len().max(2);
        for x in 0..w {
            let s = wave.get((x as usize * n) / w as usize).copied().unwrap_or(0.0);
            let y = ((0.5 - s.clamp(-1.0, 1.0) * 0.5) * (h - 1) as f32) as u32;
            put(x, y, c);
        }
    }
    ImageSrc::rgba(w, h, px)
}

/// The queue, where the skin hosts the playlist editor.
fn playlist_view() -> View {
    let colors = STATE.with(|s| {
        s.borrow().as_ref().map(|st| {
            let m = &st.engine.model;
            (
                m.color("wasabi.list.text").unwrap_or([214, 218, 226, 255]),
                m.color("wasabi.list.background").unwrap_or([22, 24, 30, 255]),
                m.color("wasabi.list.text.current").unwrap_or([120, 200, 255, 255]),
            )
        })
    });
    let (fg, bg, current) = colors.unwrap_or(([214, 218, 226, 255], [22, 24, 30, 255], [120, 200, 255, 255]));
    let rows = move || player::queue().into_iter().enumerate().collect::<Vec<_>>();
    view().absolute().inset_0().bg(rgba_color(bg)).overflow_hidden().child(
        scroll().size_full().child(each(rows, |(i, t)| (*i, t.id.clone()), move |row, _| {
            let (i, t) = row.get_untracked();
            let label = format!("{}. {}", i + 1, t.display());
            let color = move || if player::index() == Some(i) { rgba_color(current) } else { rgba_color(fg) };
            view()
                .h(px(16.0))
                .px(px(4.0))
                .justify_center()
                .on_press(move |ev: &PressEvent| {
                    if ev.clicks >= 2 {
                        player::play_at(i);
                    }
                })
                .child(text(label).text_size(px(11.0)).number_of_lines(1).text_color(color))
        })),
    )
}

/// The engine for `skin`, made and ticking while this lives.
fn start(skin: &Rc<ModernSkin>) {
    let mut engine = Engine::new(skin.model.clone());
    if let Some(store) = crate::persist::load::<HashMap<String, String>>(&store_key(&skin.id)) {
        engine.store = store;
    }
    engine.player = untracked(player_state);
    let windows = signal(Vec::new());
    STATE.with(|s| {
        *s.borrow_mut() = Some(State {
            engine,
            looks: HashMap::new(),
            images: HashMap::new(),
            masks: HashMap::new(),
            windows,
            skin_id: skin.id.clone(),
            families: HashMap::new(),
            owner: Owner::current(),
            pans: HashMap::new(),
        });
    });
    with(|e| {
        e.now = nsh_core::time::unix_ms();
        gui::build(e);
        if !e.errors.is_empty() {
            log::info!("wal: {} script errors, first: {:?}", e.errors.len(), e.errors.first());
        }
    });
    // The skin's fonts, registered; texts using them are drawn again.
    let fonts: Vec<(String, std::sync::Arc<Vec<u8>>)> = skin
        .model
        .fonts
        .iter()
        .filter_map(|(id, f)| match f {
            Font::TrueType { file } => skin.model.truetype.get(file).map(|d| (id.clone(), d.clone())),
            _ => None,
        })
        .collect();
    if !fonts.is_empty() {
        crate::ui::root::spawn_task(async move {
            for (id, data) in fonts {
                if let Ok(family) = register_font((*data).clone()).await {
                    STATE.with(|s| {
                        if let Ok(mut s) = s.try_borrow_mut()
                            && let Some(st) = s.as_mut()
                        {
                            st.families.insert(id, family);
                        }
                    });
                }
            }
            with(gui::touch_texts);
        });
    }
    // The player, as scripts see it.
    effect(move || {
        let state = player_state();
        with(move |e| gui::set_player(e, state));
    });
    // Time: timers, animations.
    set_interval(Duration::from_millis(20), || {
        with(|e| e.tick(nsh_core::time::unix_ms()));
    });
    // The visualizer's data.
    let vis = signal_with((vec![0.0; 24], vec![0.0; 76]), SignalEquals::Never);
    VIS.with(|v| v.set(Some(vis)));
    let tick = stored(0_u32);
    set_interval(Duration::from_millis(33), move || {
        if untracked(player::status) != Status::Playing {
            return;
        }
        let n = tick.with(|t| {
            *t = t.wrapping_add(1);
            *t
        });
        let data = if untracked(player::media).processed {
            (crate::audio::spectrum(24), crate::audio::waveform(76))
        } else {
            let t = n as f32 * 0.21;
            (
                (0..24).map(|i| (0.55 + 0.3 * (t * (1.0 + i as f32 * 0.13)).sin() + 0.15 * (t * 2.7 + i as f32).sin()) * (1.0 - i as f32 / 36.0)).collect(),
                (0..76).map(|i| (t * 3.0 + i as f32 * 0.35).sin() * 0.6).collect(),
            )
        };
        vis.set(data);
    });
    cleanup(|| {
        STATE.with(|s| {
            if let Ok(mut s) = s.try_borrow_mut() {
                *s = None;
            }
        });
        VIS.with(|v| v.set(None));
    });
}

fn windows_signal() -> Option<Signal<Vec<Win>>> {
    STATE.with(|s| s.borrow().as_ref().map(|st| st.windows))
}

/// The skin's windows.
pub fn player(skin: Rc<ModernSkin>) -> impl IntoElement {
    start(&skin);
    let Some(wins) = windows_signal() else { return view().into_element() };
    view()
        .child(each(move || wins.get(), |w: &Win| (w.key.clone(), w.layout), |w, i| skin_window(w.get_untracked(), i)))
        .into_element()
}

fn layout_root(win: &Win, focused: Signal<bool>) -> View {
    let look = look_of(win.layout);
    let layout = win.layout;
    view()
        // Skins dropped on the player install too.
        .on_file_drop(|e: &FileDropEvent| crate::ui::root::spawn_task(crate::skins::install_dropped(e.uris.clone())))
        // Where the pointer is, for scripts that ask (whatever it is over).
        .on_mouse_move(move |ev: &MouseEvent| {
            let (x, y) = (ev.position.x.0 as i32, ev.position.y.0 as i32);
            with(|e| gui::pointer_moved(e, Some((layout, x, y))));
        })
        .on_mouse_leave(move |_: &MouseEvent| {
            with(|e| gui::pointer_moved(e, None));
        })
        .w(move || px(look.with(|l| l.rect[2]) as f32))
        .h(move || px(look.with(|l| l.rect[3]) as f32))
        .child(object(win.layout, focused))
}

#[cfg(not(target_arch = "wasm32"))]
fn skin_window(win: Win, _index: ReadSignal<usize>) -> impl IntoElement {
    use nsh_core::{
        desktop::{SizeToContent, WindowAttributes, WindowFrameStyle, WindowKind, WindowLevel, WindowPosition},
        element::desktop::{current_window, window as os_window},
    };
    let on_top = computed(|| settings::get(|s| s.winamp.always_on_top));
    let focused = signal(true);
    let main = win.main;
    let container = win.container;
    let title = win.title.clone();
    let content_win = win.clone();
    os_window()
        .id(format!("wal-{}", win.key))
        .kind(WindowKind::Normal)
        .title(move || title.clone())
        .attributes(move || {
            let mut a = WindowAttributes::default();
            a.frame = Some(WindowFrameStyle::None);
            a.size_to_content = Some(SizeToContent::Both);
            a.resizable = Some(false);
            a.maximizable = Some(false);
            a.transparent = Some(true);
            a.shadow = Some(false);
            a.level = Some(if on_top.get() { WindowLevel::Floating } else { WindowLevel::Normal });
            a
        })
        .default_position(WindowPosition::Center)
        .restore_bounds(true)
        .on_open_change(move |change| {
            if !change.open {
                if main {
                    crate::pages::winamp::close_player();
                } else {
                    with(|e| gui::show_container(e, container, false));
                }
            }
        })
        .content(move || {
            let this = current_window();
            this.on_focus_change(move |f| focused.set(f));
            crate::windows::track(this.clone());
            // ⌘W closes the window as its close button does (it has no
            // system frame, so the system's Close does nothing).
            on_key("mod+w", move |_| {
                if main {
                    crate::pages::winamp::close_player();
                } else {
                    with(|e| gui::show_container(e, container, false));
                }
            });
            if main {
                crate::pages::winamp::raise_on_request(this.clone());
            }
            // A window the skin opens (its playlist, equalizer) comes to the
            // front, not behind the app's.
            if !main {
                let this = this.clone();
                spawn(async move {
                    timer(std::time::Duration::from_millis(60)).await;
                    this.focus();
                });
            }
            layout_root(&content_win, focused)
        })
}

/// Window `key`'s offset over the page (made on first use, under the
/// player, so a layout change keeps it).
#[cfg(target_arch = "wasm32")]
fn window_pan(key: &str) -> Pan {
    if let Some(pan) = STATE.with(|s| s.borrow().as_ref().and_then(|st| st.pans.get(key).copied())) {
        return pan;
    }
    let owner = STATE.with(|s| s.borrow().as_ref().map(|st| st.owner));
    let make = || Pan(animated_value(0.0), animated_value(0.0));
    let pan = match owner {
        Some(owner) => owner.run(make),
        None => make(),
    };
    STATE.with(|s| {
        if let Some(st) = s.borrow_mut().as_mut() {
            st.pans.insert(key.to_owned(), pan);
        }
    });
    pan
}

/// On the web: the windows over the page, from its corner, each dragged
/// by its title bars (its drag areas) as on the desktops, by mouse or
/// finger.
#[cfg(target_arch = "wasm32")]
fn skin_window(win: Win, index: ReadSignal<usize>) -> impl IntoElement {
    let focused = signal(true);
    let Pan(x, y) = window_pan(&win.key);
    provide_context(Pan(x, y));
    view()
        .absolute()
        .right(move || px(28.0 + index.get() as f32 * 12.0))
        .bottom(move || px(28.0 + index.get() as f32 * 12.0))
        .bind_translate_x(&x)
        .bind_translate_y(&y)
        .child(layout_root(&win, focused))
}
