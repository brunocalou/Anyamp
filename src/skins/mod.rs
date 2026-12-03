//! Winamp skins: installing (a copy goes to the app's `Skins` folder, or
//! the browser's storage on the web), choosing, deleting, and the active
//! skin's sprites for the Winamp player.

mod wsz;

use std::{cell::Cell, cell::RefCell, collections::HashMap, rc::Rc};

use image::RgbaImage;
use nsh_core::{element::ImageSrc, prelude::*};

pub use wsz::{PIXELS, PlaylistColors};

use crate::settings::Vis;

use crate::{blobs, settings, ui::toast};

/// An installed skin: its file name (the id) and a name to show.
#[derive(Clone, Debug, PartialEq)]
pub struct Installed {
    pub id: String,
    pub name: String,
}

/// The active skin, ready to draw.
pub struct Skin {
    pub id: String,
    pub name: String,
    sprites: HashMap<&'static str, ImageSrc>,
    volume: Vec<ImageSrc>,
    balance: Vec<ImageSrc>,
    eq_slider: Vec<ImageSrc>,
    eq_graph: Option<RgbaImage>,
    eq_line: Vec<[u8; 4]>,
    eq_preamp_line: Option<RgbaImage>,
    /// The playlist's font, when the skin names one.
    pub font_name: Option<String>,
    font: Option<RgbaImage>,
    numbers: Option<RgbaImage>,
    pub vis: Vec<u32>,
    pub playlist: PlaylistColors,
    #[allow(dead_code)]
    pub about: Option<String>,
    digits: RefCell<HashMap<char, ImageSrc>>,
}

fn src(p: &wsz::Pixels) -> ImageSrc {
    ImageSrc::rgba(p.width, p.height, p.data.clone())
}

impl Skin {
    fn new(id: String, parsed: wsz::Parsed) -> Self {
        Self {
            name: display_name(&id),
            id,
            sprites: parsed.sprites.iter().map(|(k, v)| (*k, src(v))).collect(),
            volume: parsed.volume.iter().map(src).collect(),
            balance: parsed.balance.iter().map(src).collect(),
            eq_slider: parsed.eq_slider.iter().map(src).collect(),
            eq_graph: parsed.eq_graph,
            eq_line: parsed.eq_line,
            eq_preamp_line: parsed.eq_preamp_line,
            font_name: parsed.font_name,
            font: parsed.font,
            numbers: parsed.numbers,
            vis: parsed.vis,
            playlist: parsed.playlist,
            about: parsed.about,
            digits: RefCell::new(HashMap::new()),
        }
    }

    /// A sprite by name (`main`, `play_p`, ...).
    pub fn sprite(&self, name: &str) -> Option<ImageSrc> {
        self.sprites.get(name).cloned()
    }

    /// The volume slider's background for `volume` (0..1).
    pub fn volume_frame(&self, volume: f32) -> Option<ImageSrc> {
        if self.volume.is_empty() {
            return None;
        }
        let i = ((volume.clamp(0.0, 1.0) * (self.volume.len() - 1) as f32).round()) as usize;
        self.volume.get(i).cloned()
    }

    /// The balance slider's background for `balance` (-1..1).
    pub fn balance_frame(&self, balance: f32) -> Option<ImageSrc> {
        if self.balance.is_empty() {
            return None;
        }
        let i = (balance.abs().clamp(0.0, 1.0) * (self.balance.len() - 1) as f32).round() as usize;
        self.balance.get(i).cloned()
    }

    /// An equalizer slider's background for `db` (-12..12).
    pub fn eq_frame(&self, db: f32) -> Option<ImageSrc> {
        if self.eq_slider.is_empty() {
            return None;
        }
        let up = (db.clamp(-12.0, 12.0) + 12.0) / 24.0;
        let i = ((1.0 - up) * (self.eq_slider.len() - 1) as f32).round() as usize;
        self.eq_slider.get(i).cloned()
    }

    /// The equalizer's graph: its curve through the bands, in the skin's
    /// line colors, with the preamp's line.
    pub fn eq_graph(&self, eq: &crate::audio::dsp::Eq) -> Option<ImageSrc> {
        let mut img = self.eq_graph.clone()?;
        let (w, h) = (113_i32, 19_i32);
        let to_y = |db: f32| ((9.0 - db / 12.0 * 9.0).round() as i32).clamp(0, h - 1);
        if let Some(line) = &self.eq_preamp_line {
            let y = to_y(eq.preamp) as u32;
            image::imageops::replace(&mut img, line, 0, y as i64);
        }
        // Catmull-Rom through the ten bands, spread over the width.
        let b = &eq.bands;
        let point = |x: f32| -> f32 {
            let t = x / (w - 1) as f32 * 9.0;
            let i = (t.floor() as usize).min(8);
            let f = t - i as f32;
            let p = |k: isize| b[(i as isize + k).clamp(0, 9) as usize];
            let (p0, p1, p2, p3) = (p(-1), p(0), p(1), p(2));
            0.5 * ((2.0 * p1) + (-p0 + p2) * f + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * f * f + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * f * f * f)
        };
        let mut last = to_y(point(0.0));
        for x in 0..w {
            let y = to_y(point(x as f32));
            let (lo, hi) = if x == 0 { (y, y) } else { (last.min(y), last.max(y)) };
            for yy in lo..=hi {
                let color = self.eq_line.get(yy as usize).copied().unwrap_or([0, 255, 0, 255]);
                img.put_pixel(x as u32, yy as u32, image::Rgba(color));
            }
            last = y;
        }
        let p = wsz::scale(&img);
        Some(src(&p))
    }

    /// A frame of the visualizer, `w` × `h` skin pixels: `levels` for the
    /// spectrum (with `peaks`), `wave` for the oscilloscope.
    pub fn vis_frame(&self, mode: Vis, levels: &[f32], peaks: &[f32], wave: &[f32], w: u32, h: u32) -> ImageSrc {
        let rgb = |i: usize| {
            let c = self.vis_color(i);
            image::Rgba([(c >> 16) as u8, (c >> 8) as u8, c as u8, 255])
        };
        let mut img = RgbaImage::from_pixel(w, h, rgb(0));
        if h > 8 {
            for y in (1..h).step_by(2) {
                for x in (1..w).step_by(2) {
                    img.put_pixel(x, y, rgb(1));
                }
            }
        }
        match mode {
            Vis::Off => {}
            Vis::Spectrum => {
                let bar = (w / levels.len().max(1) as u32).max(1);
                let width = if bar > 2 { bar - 1 } else { 1 };
                for (i, level) in levels.iter().enumerate() {
                    let filled = (level.clamp(0.0, 1.0) * h as f32).round() as u32;
                    for y in h.saturating_sub(filled)..h {
                        let color = 2 + (y * 16 / h) as usize;
                        for dx in 0..width {
                            let x = i as u32 * bar + dx;
                            if x < w {
                                img.put_pixel(x, y, rgb(color));
                            }
                        }
                    }
                    if let Some(peak) = peaks.get(i) {
                        let y = h.saturating_sub((peak.clamp(0.0, 1.0) * h as f32).round() as u32 + 1).min(h - 1);
                        if *peak > 0.02 {
                            for dx in 0..width {
                                let x = i as u32 * bar + dx;
                                if x < w {
                                    img.put_pixel(x, y, rgb(23));
                                }
                            }
                        }
                    }
                }
            }
            Vis::Oscilloscope => {
                let mid = (h / 2) as i32;
                let mut last = None;
                for x in 0..w {
                    let s = wave.get((x as usize * wave.len()) / w as usize).copied().unwrap_or(0.0);
                    let y = (mid - (s * mid as f32).round() as i32).clamp(0, h as i32 - 1);
                    let (lo, hi) = match last {
                        Some(l) => (y.min(l), y.max(l)),
                        None => (y, y),
                    };
                    for yy in lo..=hi {
                        let shade = ((yy - mid).unsigned_abs() as usize * 5 / (mid.max(1) as usize + 1)).min(4);
                        img.put_pixel(x, yy as u32, rgb(18 + shade));
                    }
                    last = Some(y);
                }
            }
        }
        let p = wsz::scale(&img);
        src(&p)
    }

    /// `text` in the skin's font, and its width in skin pixels.
    pub fn text(&self, text: &str) -> Option<(ImageSrc, f32)> {
        let p = wsz::render_text(self.font.as_ref()?, text);
        let width = (p.width / PIXELS) as f32;
        Some((src(&p), width))
    }

    /// A digit of the time display.
    pub fn digit(&self, digit: char) -> Option<ImageSrc> {
        let numbers = self.numbers.as_ref()?;
        Some(self.digits.borrow_mut().entry(digit).or_insert_with(|| src(&wsz::render_digit(numbers, digit))).clone())
    }

    /// The time's minus sign and its size in skin pixels.
    pub fn minus(&self) -> Option<(ImageSrc, f32, f32)> {
        let (p, w, h) = wsz::render_minus(self.numbers.as_ref()?);
        Some((src(&p), w as f32, h as f32))
    }

    /// Visualizer color `i` (0 background, 2–17 the bars top to bottom).
    pub fn vis_color(&self, i: usize) -> u32 {
        self.vis.get(i).copied().unwrap_or(0x00ff00)
    }
}

/// "Winamp5_Classified_v5.5.wsz" → "Winamp5 Classified v5.5".
pub fn display_name(id: &str) -> String {
    bare(id).replace('_', " ")
}

/// A skin's file name without its extensions (`Van_Helsing.wal.zip` is
/// `Van_Helsing`): downloads often keep the skin's own after the archive's.
fn bare(name: &str) -> &str {
    let mut stem = name;
    while let Some((s, ext)) = stem.rsplit_once('.')
        && !s.is_empty()
        && ["wal", "wsz", "zip"].iter().any(|x| ext.eq_ignore_ascii_case(x))
    {
        stem = s;
    }
    stem
}

/// An active modern (`.wal`) skin: its definitions, decoded.
pub struct ModernSkin {
    pub id: String,
    pub model: Rc<crate::wal::model::Model>,
}

#[derive(Clone, Copy)]
struct Store {
    installed: Signal<Vec<Installed>>,
    active: Signal<Option<Rc<Skin>>>,
    modern: Signal<Option<Rc<ModernSkin>>>,
    previews: Signal<HashMap<String, Option<ImageSrc>>>,
    busy: Signal<bool>,
}

thread_local! {
    static STORE: Cell<Option<Store>> = const { Cell::new(None) };
}

fn store() -> Store {
    STORE.with(|s| s.get()).expect("skins::init runs in the root")
}

pub fn init() {
    let s = Store {
        installed: signal(Vec::new()),
        active: signal_with(None, SignalEquals::Never),
        modern: signal_with(None, SignalEquals::Never),
        previews: signal_with(HashMap::new(), SignalEquals::Never),
        busy: signal(false),
    };
    STORE.with(|c| c.set(Some(s)));
    spawn(async move {
        refresh().await;
        if let Some(id) = settings::settings().with_untracked(|s| s.active_skin.clone()) {
            if let Err(e) = activate(&id).await {
                log::warn!("skin {id}: {e}");
                settings::update(|s| s.active_skin = None);
            }
        }
    });
}

/// The installed skins (tracked).
pub fn installed() -> Vec<Installed> {
    store().installed.get()
}

/// The active skin (tracked).
pub fn active() -> Option<Rc<Skin>> {
    store().active.get()
}

/// The active modern skin (tracked).
pub fn active_modern() -> Option<Rc<ModernSkin>> {
    store().modern.get()
}

/// The active skin's id, classic or modern (tracked).
pub fn active_id() -> Option<String> {
    let s = store();
    s.modern.with(|m| m.as_ref().map(|m| m.id.clone())).or_else(|| s.active.with(|a| a.as_ref().map(|a| a.id.clone())))
}

fn is_modern(id: &str) -> bool {
    id.to_ascii_lowercase().ends_with(".wal")
}

/// A modern skin's picture: its `screenshot` if it ships one, else its
/// main window drawn from the skin.
fn modern_preview(bytes: &[u8]) -> Option<wsz::Pixels> {
    shipped_screenshot(bytes).or_else(|| {
        let p = crate::wal::render::preview(bytes)?;
        Some(wsz::Pixels { width: p.w, height: p.h, data: p.data.into() })
    })
}

fn shipped_screenshot(bytes: &[u8]) -> Option<wsz::Pixels> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).ok()?;
    let name = zip.file_names().find(|n| {
        let l = n.to_ascii_lowercase();
        l.ends_with("screenshot.png") || l.ends_with("screenshot.jpg") || l.ends_with("screenshot.bmp")
    })?.to_owned();
    let mut data = Vec::new();
    std::io::Read::read_to_end(&mut zip.by_name(&name).ok()?, &mut data).ok()?;
    let img = image::load_from_memory(&data).ok()?.to_rgba8();
    Some(wsz::Pixels { width: img.width(), height: img.height(), data: img.into_raw().into() })
}

/// Whether a skin is being installed or loaded (tracked).
pub fn busy() -> bool {
    store().busy.get()
}

/// A skin's preview (tracked): `None` while it is being made, then the
/// picture, or `Some(None)` when there is none to show.
pub fn preview(id: &str) -> Option<Option<ImageSrc>> {
    store().previews.with(|p| p.get(id).cloned())
}

/// Reads the skins folder again, and makes missing previews.
pub async fn refresh() {
    let names: Vec<String> = blobs::list("Skins")
        .await
        .into_iter()
        .filter(|n| {
            let n = n.to_ascii_lowercase();
            n.ends_with(".wsz") || n.ends_with(".zip") || n.ends_with(".wal")
        })
        .collect();
    let s = store();
    s.installed.set(names.iter().map(|id| Installed { id: id.clone(), name: display_name(id) }).collect());
    for id in names {
        if s.previews.with_untracked(|p| p.contains_key(&id)) {
            continue;
        }
        let made = match blobs::get("Skins", &id).await {
            Ok(bytes) => {
                let modern = is_modern(&id);
                decode_off_thread(move || if modern { modern_preview(&bytes) } else { wsz::preview(&bytes) }).await.flatten()
            }
            Err(_) => None,
        };
        // Made or not, it is done: the card stops waiting for it.
        s.previews.update(|map| {
            map.insert(id.clone(), made.as_ref().map(src));
        });
    }
}

/// Runs `f` where it does not hold up the UI (a thread on the desktops).
async fn decode_off_thread<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        blocking(f).await.ok()
    }
    #[cfg(target_arch = "wasm32")]
    {
        Some(f())
    }
}

/// Makes skin `id` the active one.
pub async fn activate(id: &str) -> Result<(), String> {
    let s = store();
    s.busy.set(true);
    let result = async {
        let bytes = blobs::get("Skins", id).await?;
        if is_modern(id) {
            let model = decode_off_thread(move || crate::wal::model::Model::load(&bytes))
                .await
                .ok_or("decoding failed")??;
            s.modern.set(Some(Rc::new(ModernSkin { id: id.to_owned(), model: Rc::new(model) })));
            s.active.set(None);
            let id = id.to_owned();
            settings::update(|st| st.active_skin = Some(id));
            return Ok(());
        }
        let parsed = decode_off_thread(move || wsz::parse(&bytes))
            .await
            .ok_or("decoding failed")?
            .map_err(|e| e.to_string())?;
        s.active.set(Some(Rc::new(Skin::new(id.to_owned(), parsed))));
        s.modern.set(None);
        let id = id.to_owned();
        settings::update(|st| st.active_skin = Some(id));
        Ok(())
    }
    .await;
    s.busy.set(false);
    result
}

/// A file name for a skin, unique in the folder.
fn unique_name(file_name: &str) -> String {
    let base = std::path::Path::new(file_name)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("skin.wsz")
        .to_owned();
    let (stem, ext) = base.rsplit_once('.').map_or((base.as_str(), "wsz"), |(s, e)| (s, e));
    let ext = if ext.eq_ignore_ascii_case("zip") { "wsz" } else { ext };
    let stem = bare(stem);
    let taken = |n: &str| store().installed.with_untracked(|i| i.iter().any(|x| x.id == n));
    let mut name = format!("{stem}.{ext}");
    let mut n = 2;
    while taken(&name) {
        name = format!("{stem} {n}.{ext}");
        n += 1;
    }
    name
}

/// Checks skin file `file_name` and copies it into the skins folder under
/// a name of its own there; the skin's id.
async fn add(file_name: String, bytes: Vec<u8>) -> Result<String, String> {
    let lower = file_name.to_ascii_lowercase();
    let check = bytes.clone();
    // A modern skin (also one named .wsz or .zip) installs as `.wal`.
    let modern = decode_off_thread(move || crate::wal::archive::Archive::read(&check).map(|a| a.is_modern()).unwrap_or(false))
        .await
        .unwrap_or(false);
    let id = if modern || lower.ends_with(".wal") {
        let check = bytes.clone();
        match decode_off_thread(move || crate::wal::model::Model::load(&check).map(|_| ())).await {
            Some(Ok(())) => {}
            Some(Err(e)) => return Err(t!("skins.invalid", name = display_name(&file_name), reason = e)),
            None => return Err(t!("skins.invalid", name = display_name(&file_name), reason = "")),
        }
        let base = std::path::Path::new(&file_name).file_name().and_then(|s| s.to_str()).unwrap_or("skin");
        unique_name(&format!("{}.wal", bare(base)))
    } else {
        let check = bytes.clone();
        match decode_off_thread(move || wsz::parse(&check).map(|_| ())).await {
            Some(Ok(())) => {}
            Some(Err(wsz::SkinError::Modern)) => {
                return Err(t!("skins.invalid", name = display_name(&file_name), reason = "modern skin"));
            }
            Some(Err(e)) => return Err(t!("skins.invalid", name = display_name(&file_name), reason = e.to_string())),
            None => return Err(t!("skins.invalid", name = display_name(&file_name), reason = "")),
        }
        unique_name(&file_name)
    };
    blobs::put("Skins", &id, bytes).await?;
    // Listed at once, so the next file of the same name takes another.
    store().installed.update(|list| list.push(Installed { id: id.clone(), name: display_name(&id) }));
    Ok(id)
}

/// Installs skin files, every one of them, then makes the last one that
/// installed active and shows the Winamp player. Run it where it outlives
/// the view that started it ([`crate::ui::root::spawn_task`]): activating a
/// skin rebuilds the player, and may leave the page.
pub async fn install_all(files: Vec<(String, Vec<u8>)>) {
    if files.is_empty() {
        return;
    }
    let s = store();
    s.busy.set(true);
    let mut added = Vec::new();
    for (name, bytes) in files {
        match add(name, bytes).await {
            Ok(id) => added.push(id),
            Err(e) => toast::error(e),
        }
    }
    refresh().await;
    s.busy.set(false);
    let Some(last) = added.last().cloned() else { return };
    match added.as_slice() {
        [one] => toast::success(t!("skins.installed", name = display_name(one))),
        many => toast::success(t!("skins.installed_many", count = many.len())),
    }
    match activate(&last).await {
        Ok(()) => settings::update(|s| s.player_mode = settings::PlayerMode::Winamp),
        Err(e) => toast::error(e),
    }
}

/// Asks for skin files and installs them.
pub async fn install_dialog() {
    install_all(pick().await).await;
}

/// Installs skins dropped on a window (`file:` URLs).
pub async fn install_dropped(uris: Vec<String>) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let paths: Vec<String> = uris
            .into_iter()
            .map(|uri| {
                let path = uri.strip_prefix("file://").unwrap_or(&uri);
                urlencoding::decode(path).map(|p| p.into_owned()).unwrap_or_else(|_| path.to_owned())
            })
            .filter(|path| {
                let lower = path.to_ascii_lowercase();
                lower.ends_with(".wsz") || lower.ends_with(".zip") || lower.ends_with(".wal")
            })
            .collect();
        let files = blocking(move || {
            paths
                .into_iter()
                .filter_map(|path| {
                    let name = std::path::Path::new(&path).file_name()?.to_str()?.to_owned();
                    Some((name, std::fs::read(&path).ok()?))
                })
                .collect::<Vec<_>>()
        })
        .await
        .unwrap_or_default();
        install_all(files).await;
    }
    #[cfg(target_arch = "wasm32")]
    let _ = uris;
}

/// Reads the skins folder again, as files were added, removed or changed
/// there by hand: the list and every preview anew, and the active skin
/// loaded again (or put away, when its file is gone).
pub async fn reload() {
    let s = store();
    s.previews.set(HashMap::new());
    refresh().await;
    if let Some(id) = untracked(active_id) {
        if s.installed.with_untracked(|list| list.iter().any(|i| i.id == id)) {
            if let Err(e) = activate(&id).await {
                toast::error(e);
            }
        } else {
            s.modern.set(None);
            s.active.set(None);
            settings::update(|st| {
                st.active_skin = None;
                st.player_mode = settings::PlayerMode::Modern;
            });
        }
    }
    toast::success(crate::ui::counted("skins.reloaded", s.installed.with_untracked(Vec::len)));
}

#[cfg(not(target_arch = "wasm32"))]
async fn pick() -> Vec<(String, Vec<u8>)> {
    use nsh_core::file_dialog::{FileFilter, OpenDialog};
    let mut dialog = OpenDialog::files();
    dialog.multiple = true;
    dialog.title = Some(t!("skins.pick_title"));
    dialog.filters = vec![FileFilter::new(t!("skins.file_kind"), ["wsz", "zip", "wal"])];
    let paths = match pick_paths(dialog).await {
        Ok(Some(paths)) => paths,
        Ok(None) => return Vec::new(),
        Err(e) => {
            toast::error(e);
            return Vec::new();
        }
    };
    blocking(move || {
        paths
            .into_iter()
            .filter_map(|p| {
                let name = p.file_name()?.to_str()?.to_owned();
                Some((name, std::fs::read(&p).ok()?))
            })
            .collect()
    })
    .await
    .unwrap_or_default()
}

#[cfg(target_arch = "wasm32")]
async fn pick() -> Vec<(String, Vec<u8>)> {
    use nsh_core::{file_dialog::FileFilter, picker::FilePickRequest};
    let request = FilePickRequest::new(true, 20).filter(FileFilter::new(t!("skins.file_kind"), ["wsz", "zip", "wal"]));
    pick_files(request).await.into_iter().map(|f| (f.name.clone(), f.data.bytes().to_vec())).collect()
}

/// Deletes skin `id` (the UI asks first).
pub async fn delete(id: &str) -> Result<(), String> {
    blobs::delete("Skins", id).await?;
    let s = store();
    let was_modern = s.modern.with_untracked(|m| m.as_ref().is_some_and(|m| m.id == id));
    if was_modern {
        s.modern.set(None);
    }
    if was_modern || s.active.with_untracked(|a| a.as_ref().is_some_and(|a| a.id == id)) {
        s.active.set(None);
        settings::update(|st| {
            st.active_skin = None;
            st.player_mode = settings::PlayerMode::Modern;
        });
    }
    s.previews.update(|p| {
        p.remove(id);
    });
    refresh().await;
    Ok(())
}

#[cfg(test)]
mod name_tests {
    #[test]
    fn names_lose_every_skin_extension() {
        assert_eq!(super::display_name("Van_Helsing.wal.wal"), "Van Helsing");
        assert_eq!(super::bare("Van_Helsing.wal.zip"), "Van_Helsing");
        assert_eq!(super::bare("base-2.91.wsz"), "base-2.91");
        assert_eq!(super::bare(".wal"), ".wal");
    }
}
