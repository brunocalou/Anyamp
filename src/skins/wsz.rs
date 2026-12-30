//! Classic Winamp skins (`.wsz`): a zip of BMP sprite sheets and a few text
//! files. Parsing decodes the sheets and cuts the sprites the main window
//! and the playlist draw, scaled up with nearest-neighbour pixels so they
//! stay sharp at any window scale. Modern skins (`.wal`: XML and MAKI
//! scripts) are another format and are refused with a clear reason.

use std::{collections::HashMap, io::Read, sync::Arc};

use image::{Rgba, RgbaImage, imageops};

/// How many device pixels each skin pixel becomes: sharp up to 2× on a
/// Retina screen.
pub const PIXELS: u32 = 4;

/// A sprite: a rectangle of a sheet, in skin pixels.
#[derive(Clone, Copy)]
struct Cut {
    name: &'static str,
    sheet: &'static str,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
}

const fn cut(name: &'static str, sheet: &'static str, x: u32, y: u32, w: u32, h: u32) -> Cut {
    Cut { name, sheet, x, y, w, h }
}

/// Which window shape (`region.txt`) a sprite takes, and where it sits in
/// that window.
#[derive(Clone, Copy, PartialEq)]
enum Shape {
    None,
    Main,
    MainShade,
    Eq,
    EqShade,
}

/// Every sprite the app draws: Winamp 2's positions in its sheets (as
/// Webamp maps them).
const CUTS: &[(Cut, Shape)] = &[
    // The main window.
    (cut("main", "main", 0, 0, 275, 116), Shape::Main),
    (cut("title", "titlebar", 27, 0, 275, 14), Shape::Main),
    (cut("title_inactive", "titlebar", 27, 15, 275, 14), Shape::Main),
    (cut("shade", "titlebar", 27, 29, 275, 14), Shape::MainShade),
    (cut("shade_inactive", "titlebar", 27, 42, 275, 14), Shape::MainShade),
    (cut("tb_options", "titlebar", 0, 0, 9, 9), Shape::None),
    (cut("tb_options_p", "titlebar", 0, 9, 9, 9), Shape::None),
    (cut("tb_min", "titlebar", 9, 0, 9, 9), Shape::None),
    (cut("tb_min_p", "titlebar", 9, 9, 9, 9), Shape::None),
    (cut("tb_close", "titlebar", 18, 0, 9, 9), Shape::None),
    (cut("tb_close_p", "titlebar", 18, 9, 9, 9), Shape::None),
    (cut("tb_shade", "titlebar", 0, 18, 9, 9), Shape::None),
    (cut("tb_shade_p", "titlebar", 9, 18, 9, 9), Shape::None),
    (cut("tb_unshade", "titlebar", 0, 27, 9, 9), Shape::None),
    (cut("tb_unshade_p", "titlebar", 9, 27, 9, 9), Shape::None),
    (cut("clutter", "titlebar", 304, 0, 8, 43), Shape::None),
    (cut("clutter_o", "titlebar", 304, 47, 8, 8), Shape::None),
    (cut("clutter_a", "titlebar", 312, 55, 8, 7), Shape::None),
    (cut("clutter_i", "titlebar", 320, 62, 8, 7), Shape::None),
    (cut("clutter_d", "titlebar", 328, 69, 8, 8), Shape::None),
    (cut("clutter_v", "titlebar", 336, 77, 8, 7), Shape::None),
    (cut("shade_pos", "titlebar", 0, 36, 17, 7), Shape::None),
    (cut("shade_thumb", "titlebar", 20, 36, 3, 7), Shape::None),
    (cut("shade_thumb_l", "titlebar", 17, 36, 3, 7), Shape::None),
    (cut("shade_thumb_r", "titlebar", 23, 36, 3, 7), Shape::None),
    (cut("prev", "cbuttons", 0, 0, 23, 18), Shape::None),
    (cut("prev_p", "cbuttons", 0, 18, 23, 18), Shape::None),
    (cut("play", "cbuttons", 23, 0, 23, 18), Shape::None),
    (cut("play_p", "cbuttons", 23, 18, 23, 18), Shape::None),
    (cut("pause", "cbuttons", 46, 0, 23, 18), Shape::None),
    (cut("pause_p", "cbuttons", 46, 18, 23, 18), Shape::None),
    (cut("stop", "cbuttons", 69, 0, 23, 18), Shape::None),
    (cut("stop_p", "cbuttons", 69, 18, 23, 18), Shape::None),
    (cut("next", "cbuttons", 92, 0, 22, 18), Shape::None),
    (cut("next_p", "cbuttons", 92, 18, 22, 18), Shape::None),
    (cut("eject", "cbuttons", 114, 0, 22, 16), Shape::None),
    (cut("eject_p", "cbuttons", 114, 16, 22, 16), Shape::None),
    (cut("st_playing", "playpaus", 0, 0, 9, 9), Shape::None),
    (cut("st_paused", "playpaus", 9, 0, 9, 9), Shape::None),
    (cut("st_stopped", "playpaus", 18, 0, 9, 9), Shape::None),
    (cut("st_work_off", "playpaus", 36, 0, 3, 9), Shape::None),
    (cut("st_work_on", "playpaus", 39, 0, 3, 9), Shape::None),
    (cut("stereo_on", "monoster", 0, 0, 29, 12), Shape::None),
    (cut("stereo_off", "monoster", 0, 12, 29, 12), Shape::None),
    (cut("mono_on", "monoster", 29, 0, 27, 12), Shape::None),
    (cut("mono_off", "monoster", 29, 12, 27, 12), Shape::None),
    (cut("posbar", "posbar", 0, 0, 248, 10), Shape::None),
    (cut("pos_thumb", "posbar", 248, 0, 29, 10), Shape::None),
    (cut("pos_thumb_p", "posbar", 278, 0, 29, 10), Shape::None),
    (cut("vol_thumb", "volume", 15, 422, 14, 11), Shape::None),
    (cut("vol_thumb_p", "volume", 0, 422, 14, 11), Shape::None),
    (cut("bal_thumb", "balance", 15, 422, 14, 11), Shape::None),
    (cut("bal_thumb_p", "balance", 0, 422, 14, 11), Shape::None),
    (cut("repeat_off", "shufrep", 0, 0, 28, 15), Shape::None),
    (cut("repeat_off_p", "shufrep", 0, 15, 28, 15), Shape::None),
    (cut("repeat_on", "shufrep", 0, 30, 28, 15), Shape::None),
    (cut("repeat_on_p", "shufrep", 0, 45, 28, 15), Shape::None),
    (cut("shuffle_off", "shufrep", 28, 0, 47, 15), Shape::None),
    (cut("shuffle_off_p", "shufrep", 28, 15, 47, 15), Shape::None),
    (cut("shuffle_on", "shufrep", 28, 30, 47, 15), Shape::None),
    (cut("shuffle_on_p", "shufrep", 28, 45, 47, 15), Shape::None),
    (cut("eq_off", "shufrep", 0, 61, 23, 12), Shape::None),
    (cut("eq_on", "shufrep", 0, 73, 23, 12), Shape::None),
    (cut("eq_off_p", "shufrep", 46, 61, 23, 12), Shape::None),
    (cut("eq_on_p", "shufrep", 46, 73, 23, 12), Shape::None),
    (cut("pl_off", "shufrep", 23, 61, 23, 12), Shape::None),
    (cut("pl_on", "shufrep", 23, 73, 23, 12), Shape::None),
    (cut("pl_off_p", "shufrep", 69, 61, 23, 12), Shape::None),
    (cut("pl_on_p", "shufrep", 69, 73, 23, 12), Shape::None),
    // The equalizer.
    (cut("eq_bg", "eqmain", 0, 0, 275, 116), Shape::Eq),
    (cut("eq_title", "eqmain", 0, 134, 275, 14), Shape::Eq),
    (cut("eq_title_inactive", "eqmain", 0, 149, 275, 14), Shape::Eq),
    (cut("eq_thumb", "eqmain", 0, 164, 11, 11), Shape::None),
    (cut("eq_thumb_p", "eqmain", 0, 176, 11, 11), Shape::None),
    (cut("eq_close", "eqmain", 0, 116, 9, 9), Shape::None),
    (cut("eq_close_p", "eqmain", 0, 125, 9, 9), Shape::None),
    (cut("eq_shade_p", "eqmain", 254, 152, 9, 9), Shape::None),
    (cut("eq_on_off", "eqmain", 10, 119, 26, 12), Shape::None),
    (cut("eq_on_off_p", "eqmain", 128, 119, 26, 12), Shape::None),
    (cut("eq_on_on", "eqmain", 69, 119, 26, 12), Shape::None),
    (cut("eq_on_on_p", "eqmain", 187, 119, 26, 12), Shape::None),
    (cut("eq_auto_off", "eqmain", 36, 119, 32, 12), Shape::None),
    (cut("eq_auto_off_p", "eqmain", 154, 119, 32, 12), Shape::None),
    (cut("eq_auto_on", "eqmain", 95, 119, 32, 12), Shape::None),
    (cut("eq_auto_on_p", "eqmain", 213, 119, 32, 12), Shape::None),
    (cut("eq_presets", "eqmain", 224, 164, 44, 12), Shape::None),
    (cut("eq_presets_p", "eqmain", 224, 176, 44, 12), Shape::None),
    (cut("eq_preamp_line", "eqmain", 0, 314, 113, 1), Shape::None),
    (cut("eqs_bg", "eq_ex", 0, 0, 275, 14), Shape::EqShade),
    (cut("eqs_bg_inactive", "eq_ex", 0, 15, 275, 14), Shape::EqShade),
    (cut("eqs_vol_l", "eq_ex", 1, 30, 3, 7), Shape::None),
    (cut("eqs_vol_c", "eq_ex", 4, 30, 3, 7), Shape::None),
    (cut("eqs_vol_r", "eq_ex", 7, 30, 3, 7), Shape::None),
    (cut("eqs_bal_l", "eq_ex", 11, 30, 3, 7), Shape::None),
    (cut("eqs_bal_c", "eq_ex", 14, 30, 3, 7), Shape::None),
    (cut("eqs_bal_r", "eq_ex", 17, 30, 3, 7), Shape::None),
    (cut("eqs_unshade", "eq_ex", 1, 38, 9, 9), Shape::None),
    (cut("eqs_unshade_p", "eq_ex", 1, 47, 9, 9), Shape::None),
    (cut("eqs_close", "eq_ex", 11, 38, 9, 9), Shape::None),
    (cut("eqs_close_p", "eq_ex", 11, 47, 9, 9), Shape::None),
    // The playlist editor.
    (cut("pl_tl", "pledit", 0, 0, 25, 20), Shape::None),
    (cut("pl_title", "pledit", 26, 0, 100, 20), Shape::None),
    (cut("pl_top", "pledit", 127, 0, 25, 20), Shape::None),
    (cut("pl_tr", "pledit", 153, 0, 25, 20), Shape::None),
    (cut("pl_tl_inactive", "pledit", 0, 21, 25, 20), Shape::None),
    (cut("pl_title_inactive", "pledit", 26, 21, 100, 20), Shape::None),
    (cut("pl_top_inactive", "pledit", 127, 21, 25, 20), Shape::None),
    (cut("pl_tr_inactive", "pledit", 153, 21, 25, 20), Shape::None),
    (cut("pl_left", "pledit", 0, 42, 12, 29), Shape::None),
    (cut("pl_right", "pledit", 31, 42, 20, 29), Shape::None),
    (cut("pl_bottom", "pledit", 179, 0, 25, 38), Shape::None),
    (cut("pl_bl", "pledit", 0, 72, 125, 38), Shape::None),
    (cut("pl_br", "pledit", 126, 72, 150, 38), Shape::None),
    (cut("pl_scroll", "pledit", 52, 53, 8, 18), Shape::None),
    (cut("pl_scroll_p", "pledit", 61, 53, 8, 18), Shape::None),
    (cut("pl_close_p", "pledit", 52, 42, 9, 9), Shape::None),
    (cut("pl_shade_p", "pledit", 62, 42, 9, 9), Shape::None),
    (cut("pl_expand_p", "pledit", 150, 42, 9, 9), Shape::None),
    (cut("pls_left", "pledit", 72, 42, 25, 14), Shape::None),
    (cut("pls_tile", "pledit", 72, 57, 25, 14), Shape::None),
    (cut("pls_right", "pledit", 99, 57, 50, 14), Shape::None),
    (cut("pls_right_active", "pledit", 99, 42, 50, 14), Shape::None),
    (cut("pla_url", "pledit", 0, 111, 22, 18), Shape::None),
    (cut("pla_url_s", "pledit", 23, 111, 22, 18), Shape::None),
    (cut("pla_dir", "pledit", 0, 130, 22, 18), Shape::None),
    (cut("pla_dir_s", "pledit", 23, 130, 22, 18), Shape::None),
    (cut("pla_file", "pledit", 0, 149, 22, 18), Shape::None),
    (cut("pla_file_s", "pledit", 23, 149, 22, 18), Shape::None),
    (cut("plr_all", "pledit", 54, 111, 22, 18), Shape::None),
    (cut("plr_all_s", "pledit", 77, 111, 22, 18), Shape::None),
    (cut("plr_crop", "pledit", 54, 130, 22, 18), Shape::None),
    (cut("plr_crop_s", "pledit", 77, 130, 22, 18), Shape::None),
    (cut("plr_sel", "pledit", 54, 149, 22, 18), Shape::None),
    (cut("plr_sel_s", "pledit", 77, 149, 22, 18), Shape::None),
    (cut("plr_misc", "pledit", 54, 168, 22, 18), Shape::None),
    (cut("plr_misc_s", "pledit", 77, 168, 22, 18), Shape::None),
    (cut("pls_inv", "pledit", 104, 111, 22, 18), Shape::None),
    (cut("pls_inv_s", "pledit", 127, 111, 22, 18), Shape::None),
    (cut("pls_zero", "pledit", 104, 130, 22, 18), Shape::None),
    (cut("pls_zero_s", "pledit", 127, 130, 22, 18), Shape::None),
    (cut("pls_all", "pledit", 104, 149, 22, 18), Shape::None),
    (cut("pls_all_s", "pledit", 127, 149, 22, 18), Shape::None),
    (cut("plm_sort", "pledit", 154, 111, 22, 18), Shape::None),
    (cut("plm_sort_s", "pledit", 177, 111, 22, 18), Shape::None),
    (cut("plm_info", "pledit", 154, 130, 22, 18), Shape::None),
    (cut("plm_info_s", "pledit", 177, 130, 22, 18), Shape::None),
    (cut("plm_opts", "pledit", 154, 149, 22, 18), Shape::None),
    (cut("plm_opts_s", "pledit", 177, 149, 22, 18), Shape::None),
    (cut("pll_new", "pledit", 204, 111, 22, 18), Shape::None),
    (cut("pll_new_s", "pledit", 227, 111, 22, 18), Shape::None),
    (cut("pll_save", "pledit", 204, 130, 22, 18), Shape::None),
    (cut("pll_save_s", "pledit", 227, 130, 22, 18), Shape::None),
    (cut("pll_load", "pledit", 204, 149, 22, 18), Shape::None),
    (cut("pll_load_s", "pledit", 227, 149, 22, 18), Shape::None),
    (cut("pl_bar_add", "pledit", 48, 111, 3, 54), Shape::None),
    (cut("pl_bar_rem", "pledit", 100, 111, 3, 72), Shape::None),
    (cut("pl_bar_sel", "pledit", 150, 111, 3, 54), Shape::None),
    (cut("pl_bar_misc", "pledit", 200, 111, 3, 54), Shape::None),
    (cut("pl_bar_list", "pledit", 250, 111, 3, 54), Shape::None),
];

/// A sprite's pixels, scaled by [`PIXELS`]: straight RGBA.
#[derive(Clone)]
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub data: Arc<[u8]>,
}

/// The colors of the playlist editor (`pledit.txt`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlaylistColors {
    pub normal: u32,
    pub current: u32,
    pub normal_bg: u32,
    pub selected_bg: u32,
}

impl Default for PlaylistColors {
    fn default() -> Self {
        Self { normal: 0x00ff00, current: 0xffffff, normal_bg: 0x000000, selected_bg: 0x0000c6 }
    }
}

/// A skin, decoded: what [`super::Skin`] is made of. `Send`, so it can be
/// made on another thread.
pub struct Parsed {
    pub sprites: HashMap<&'static str, Pixels>,
    /// The 28 backgrounds of the volume slider, empty to loud.
    pub volume: Vec<Pixels>,
    /// The 28 backgrounds of the balance slider, centre to either side.
    pub balance: Vec<Pixels>,
    /// The 28 backgrounds of an equalizer slider, top (+12 dB) to bottom.
    pub eq_slider: Vec<Pixels>,
    /// The equalizer graph's background, unscaled, and its line's colors
    /// top to bottom.
    pub eq_graph: Option<RgbaImage>,
    pub eq_line: Vec<[u8; 4]>,
    pub eq_preamp_line: Option<RgbaImage>,
    /// The playlist's font (`pledit.txt` `Font`).
    pub font_name: Option<String>,
    /// `text.bmp` and `numbers.bmp` (or `nums_ex.bmp`), unscaled, for
    /// drawing strings and the time.
    pub font: Option<RgbaImage>,
    pub numbers: Option<RgbaImage>,
    /// `viscolor.txt`: 24 RGB colors.
    pub vis: Vec<u32>,
    pub playlist: PlaylistColors,
    /// The skin's own readme line, when it has one.
    pub about: Option<String>,
}

/// Why a file is no skin the app plays.
#[derive(Debug, Clone, PartialEq)]
pub enum SkinError {
    /// A modern skin (`.wal`, `skin.xml`).
    Modern,
    /// Not a zip, or no `main.bmp` in it.
    NotASkin(String),
}

impl std::fmt::Display for SkinError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SkinError::Modern => write!(f, "modern"),
            SkinError::NotASkin(why) => write!(f, "{why}"),
        }
    }
}

/// The archive's files by lower-case base name (skins put their files at
/// the root or in a folder).
fn files(bytes: &[u8]) -> Result<HashMap<String, Vec<u8>>, SkinError> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes))
        .map_err(|e| SkinError::NotASkin(format!("not a zip archive ({e})")))?;
    let mut out = HashMap::new();
    for i in 0..archive.len() {
        let Ok(mut file) = archive.by_index(i) else { continue };
        if file.is_dir() || file.size() > 8 << 20 {
            continue;
        }
        let Ok(name) = file.name() else { continue };
        let name = name.rsplit(['/', '\\']).next().unwrap_or_default().to_ascii_lowercase();
        if name.is_empty() {
            continue;
        }
        let mut data = Vec::with_capacity(file.size() as usize);
        if file.read_to_end(&mut data).is_ok() {
            out.entry(name).or_insert(data);
        }
    }
    Ok(out)
}

fn decode(data: &[u8]) -> Option<RgbaImage> {
    image::load_from_memory(data).ok().map(|i| i.to_rgba8())
}

/// `sheet`'s rectangle, unscaled; out-of-sheet pixels are transparent.
fn piece(sheet: &RgbaImage, x: u32, y: u32, w: u32, h: u32) -> RgbaImage {
    let mut piece = RgbaImage::from_pixel(w, h, Rgba([0, 0, 0, 0]));
    if x < sheet.width() && y < sheet.height() {
        let cw = w.min(sheet.width() - x);
        let ch = h.min(sheet.height() - y);
        let view = imageops::crop_imm(sheet, x, y, cw, ch).to_image();
        imageops::replace(&mut piece, &view, 0, 0);
    }
    piece
}

/// `sheet`'s rectangle, scaled up.
fn crop(sheet: &RgbaImage, x: u32, y: u32, w: u32, h: u32) -> Pixels {
    scale(&piece(sheet, x, y, w, h))
}

/// A window's shape from `region.txt`: polygons, in window pixels.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Region(Vec<Vec<(f32, f32)>>);

impl Region {
    /// Whether the pixel at (`x`, `y`) is in the window.
    fn contains(&self, x: u32, y: u32) -> bool {
        let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
        self.0.iter().any(|poly| {
            let mut inside = false;
            let n = poly.len();
            for i in 0..n {
                let (xi, yi) = poly[i];
                let (xj, yj) = poly[(i + n - 1) % n];
                if (yi > py) != (yj > py) && px < (xj - xi) * (py - yi) / (yj - yi) + xi {
                    inside = !inside;
                }
            }
            inside
        })
    }

    /// Clears the pixels of `image` outside the window.
    fn apply(&self, image: &mut RgbaImage) {
        if self.0.is_empty() {
            return;
        }
        for (x, y, p) in image.enumerate_pixels_mut() {
            if !self.contains(x, y) {
                p.0[3] = 0;
            }
        }
    }
}

/// The sections of `region.txt`, by lower-case name.
fn regions(text: &str) -> HashMap<String, Region> {
    let mut out = HashMap::new();
    let mut section = String::new();
    let mut counts: Vec<usize> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            section = name.to_ascii_lowercase();
            counts.clear();
            continue;
        }
        let Some((key, value)) = line.split_once('=') else { continue };
        match key.trim().to_ascii_lowercase().as_str() {
            "numpoints" => counts = value.split(',').filter_map(|n| n.trim().parse().ok()).collect(),
            "pointlist" => {
                let numbers: Vec<f32> = value
                    .split(|c: char| c == ',' || c.is_whitespace())
                    .filter_map(|n| n.trim().parse().ok())
                    .collect();
                let points: Vec<(f32, f32)> = numbers.chunks(2).filter(|p| p.len() == 2).map(|p| (p[0], p[1])).collect();
                let mut polys = Vec::new();
                let mut at = 0;
                for count in &counts {
                    if at + count > points.len() {
                        break;
                    }
                    polys.push(points[at..at + count].to_vec());
                    at += count;
                }
                if !polys.is_empty() {
                    out.insert(section.clone(), Region(polys));
                }
            }
            _ => {}
        }
    }
    out
}

/// `image` with each pixel [`PIXELS`] wide.
pub fn scale(image: &RgbaImage) -> Pixels {
    let big = imageops::resize(image, image.width() * PIXELS, image.height() * PIXELS, imageops::FilterType::Nearest);
    Pixels { width: big.width(), height: big.height(), data: Arc::from(big.into_raw()) }
}

/// The colors of `text`'s `r,g,b` lines.
fn colors(text: &str) -> Vec<u32> {
    text.lines()
        .filter_map(|line| {
            let line = line.split("//").next()?;
            let parts: Vec<u32> = line
                .split(',')
                .filter_map(|p| p.trim().parse::<u32>().ok())
                .collect();
            (parts.len() >= 3).then(|| (parts[0].min(255) << 16) | (parts[1].min(255) << 8) | parts[2].min(255))
        })
        .collect()
}

fn hex(value: &str) -> Option<u32> {
    u32::from_str_radix(value.trim().trim_start_matches('#'), 16).ok()
}

fn playlist_colors(text: &str) -> PlaylistColors {
    let mut colors = PlaylistColors::default();
    for line in text.lines() {
        let Some((key, value)) = line.split_once('=') else { continue };
        let Some(value) = hex(value) else { continue };
        match key.trim().to_ascii_lowercase().as_str() {
            "normal" => colors.normal = value,
            "current" => colors.current = value,
            "normalbg" => colors.normal_bg = value,
            "selectedbg" => colors.selected_bg = value,
            _ => {}
        }
    }
    colors
}

/// The default visualizer colors of Winamp 2.
const VIS: [u32; 24] = [
    0x000000, 0x181821, 0xEF3110, 0xCE2921, 0xD65A00, 0xD66600, 0xD67300, 0xC67B08, 0xDEA518, 0xD6B521,
    0xBDDE29, 0x94DE21, 0x29CE10, 0x32BE10, 0x39B510, 0x319C08, 0x299400, 0x188408, 0x949494, 0x8C8C8C,
    0x848484, 0x7B7B7B, 0x737373, 0xC6C6C6,
];

/// Decodes a skin archive.
pub fn parse(bytes: &[u8]) -> Result<Parsed, SkinError> {
    let files = files(bytes)?;
    if !files.contains_key("main.bmp") {
        if files.contains_key("skin.xml") || files.keys().any(|k| k.ends_with(".maki")) {
            return Err(SkinError::Modern);
        }
        return Err(SkinError::NotASkin("no main.bmp".into()));
    }
    let sheet_names = [
        "main", "titlebar", "cbuttons", "playpaus", "monoster", "posbar", "volume", "balance", "shufrep", "pledit",
        "eqmain", "eq_ex",
    ];
    let mut sheets: HashMap<&str, RgbaImage> = HashMap::new();
    for name in sheet_names {
        if let Some(image) = files.get(&format!("{name}.bmp")).and_then(|d| decode(d)) {
            sheets.insert(name, image);
        }
    }
    // A skin without a balance sheet uses its volume sheet, as Winamp does.
    if !sheets.contains_key("balance")
        && let Some(volume) = sheets.get("volume").cloned()
    {
        sheets.insert("balance", volume);
    }
    let shapes = files.get("region.txt").map(|d| regions(&String::from_utf8_lossy(d))).unwrap_or_default();
    let shape = |s: Shape| -> Option<&Region> {
        shapes.get(match s {
            Shape::None => return None,
            Shape::Main => "normal",
            Shape::MainShade => "windowshade",
            Shape::Eq => "equalizer",
            Shape::EqShade => "equalizerws",
        })
    };
    let mut sprites = HashMap::new();
    for (c, s) in CUTS {
        if let Some(sheet) = sheets.get(c.sheet) {
            let mut p = piece(sheet, c.x, c.y, c.w, c.h);
            if let Some(region) = shape(*s) {
                region.apply(&mut p);
            }
            sprites.insert(c.name, scale(&p));
        }
    }
    let volume = sheets
        .get("volume")
        .map(|sheet| (0..28).map(|i| crop(sheet, 0, i * 15, 68, 13)).collect())
        .unwrap_or_default();
    let balance = sheets
        .get("balance")
        .map(|sheet| (0..28).map(|i| crop(sheet, 9, i * 15, 38, 13)).collect())
        .unwrap_or_default();
    let eq_slider = sheets
        .get("eqmain")
        .map(|sheet| (0..28).map(|i| crop(sheet, 13 + (i % 14) * 15, 164 + (i / 14) * 65, 14, 63)).collect())
        .unwrap_or_default();
    let eq_graph = sheets.get("eqmain").map(|sheet| piece(sheet, 0, 294, 113, 19));
    let eq_line = sheets
        .get("eqmain")
        .map(|sheet| (0..19).map(|y| piece(sheet, 115, 294 + y, 1, 1).get_pixel(0, 0).0).collect())
        .unwrap_or_default();
    let font = files.get("text.bmp").and_then(|d| decode(d));
    let numbers = files
        .get("numbers.bmp")
        .or_else(|| files.get("nums_ex.bmp"))
        .and_then(|d| decode(d));
    let mut vis = files
        .get("viscolor.txt")
        .map(|d| colors(&String::from_utf8_lossy(d)))
        .unwrap_or_default();
    if vis.len() < 24 {
        vis = VIS.to_vec();
    }
    let pledit = files.get("pledit.txt").map(|d| String::from_utf8_lossy(d).into_owned()).unwrap_or_default();
    let playlist = playlist_colors(&pledit);
    let font_name = pledit
        .lines()
        .filter_map(|l| l.split_once('='))
        .find(|(k, _)| k.trim().eq_ignore_ascii_case("font"))
        .map(|(_, v)| v.trim().to_owned())
        .filter(|v| !v.is_empty());
    let about = files
        .get("readme.txt")
        .map(|d| String::from_utf8_lossy(d).lines().find(|l| !l.trim().is_empty()).unwrap_or_default().trim().to_owned())
        .filter(|l| !l.is_empty() && l.len() < 120);
    Ok(Parsed {
        sprites,
        volume,
        balance,
        eq_slider,
        eq_graph,
        eq_line,
        eq_preamp_line: sheets.get("eqmain").map(|sheet| piece(sheet, 0, 314, 113, 1)),
        font_name,
        font,
        numbers,
        vis,
        playlist,
        about,
    })
}

// --- Strings in the skin's own font ----------------------------------------

/// Where `c` is in `text.bmp` (column, row), as Winamp draws it.
fn glyph(c: char) -> (u32, u32) {
    let c = c.to_ascii_lowercase();
    match c {
        'a'..='z' => (c as u32 - 'a' as u32, 0),
        '"' => (26, 0),
        '@' => (27, 0),
        '0'..='9' => (c as u32 - '0' as u32, 1),
        '…' => (10, 1),
        '.' => (11, 1),
        ':' => (12, 1),
        '(' | '{' | '<' => (13, 1),
        ')' | '}' | '>' => (14, 1),
        '-' | '–' | '—' | '~' => (15, 1),
        '\'' | '`' => (16, 1),
        '!' => (17, 1),
        '_' => (18, 1),
        '+' => (19, 1),
        '\\' => (20, 1),
        '/' => (21, 1),
        '[' => (22, 1),
        ']' => (23, 1),
        '^' => (24, 1),
        '&' => (25, 1),
        '%' => (26, 1),
        ',' => (27, 1),
        '=' => (28, 1),
        '$' => (29, 1),
        '#' => (30, 1),
        'å' | 'á' | 'à' | 'â' | 'ã' => (0, 2),
        'ö' | 'ó' | 'ò' | 'ô' | 'õ' => (1, 2),
        'ä' => (2, 2),
        '?' => (3, 2),
        '*' => (4, 2),
        _ => (30, 0),
    }
}

/// `text` drawn in the skin's 5 × 6 font, scaled.
pub fn render_text(font: &RgbaImage, text: &str) -> Pixels {
    let chars: Vec<char> = text.chars().collect();
    let mut out = RgbaImage::new((chars.len() as u32 * 5).max(5), 6);
    for (i, c) in chars.iter().enumerate() {
        let (col, row) = glyph(*c);
        let (x, y) = (col * 5, row * 6);
        if x + 5 <= font.width() && y + 6 <= font.height() {
            let piece = imageops::crop_imm(font, x, y, 5, 6).to_image();
            imageops::replace(&mut out, &piece, i as i64 * 5, 0);
        }
    }
    scale(&out)
}

/// `digits` ('0'–'9', ' ' blank, '-' minus) in the skin's 9 × 13 numbers.
pub fn render_digit(numbers: &RgbaImage, digit: char) -> Pixels {
    let index = match digit {
        '0'..='9' => digit as u32 - '0' as u32,
        '-' => 11,
        _ => 10,
    };
    let x = index * 9;
    if x + 9 <= numbers.width() {
        crop(numbers, x, 0, 9, 13)
    } else if digit == '-' && numbers.width() >= 108 {
        // numbers.bmp keeps its minus between the blank and the end.
        crop(numbers, 20, 6, 5, 1)
    } else {
        crop(numbers, 90, 0, 9, 13)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_colors() {
        let vis = colors("0,0,0, // background\n24,33,41, // dots\nbad line\n");
        assert_eq!(vis, vec![0x000000, 0x182129]);
        let pl = playlist_colors("[Text]\nNormal=#00FF00\nCurrent=#FFFFFF\nNormalBG=#0A0A0A\nSelectedBG=#123456\n");
        assert_eq!(pl.normal_bg, 0x0a0a0a);
        assert_eq!(pl.selected_bg, 0x123456);
    }

    #[test]
    fn regions_shape_windows() {
        let r = regions("[Normal]\nNumPoints=4\nPointList=2,0 273,0 273,116 2,116\n");
        let normal = &r["normal"];
        assert!(normal.contains(10, 10));
        assert!(!normal.contains(0, 10));
        assert!(!normal.contains(274, 10));
    }

    #[test]
    fn glyphs_have_places() {
        assert_eq!(glyph('A'), (0, 0));
        assert_eq!(glyph('9'), (9, 1));
        assert_eq!(glyph(':'), (12, 1));
        assert_eq!(glyph('漢'), (30, 0));
    }

    #[test]
    fn refuses_what_is_no_skin() {
        assert!(matches!(parse(b"not a zip"), Err(SkinError::NotASkin(_))));
    }
}

/// A small picture of the skin for lists: its main window with the active
/// title bar on it.
pub fn preview(bytes: &[u8]) -> Option<Pixels> {
    let files = files(bytes).ok()?;
    let mut main = decode(files.get("main.bmp")?)?;
    if let Some(title) = files.get("titlebar.bmp").and_then(|d| decode(d)) {
        let bar = imageops::crop_imm(&title, 27, 0, 275.min(title.width().saturating_sub(27)), 14.min(title.height())).to_image();
        imageops::replace(&mut main, &bar, 0, 0);
    }
    let mut main = imageops::crop_imm(&main, 0, 0, 275.min(main.width()), 116.min(main.height())).to_image();
    if let Some(region) = files.get("region.txt").map(|d| regions(&String::from_utf8_lossy(d))).and_then(|r| r.get("normal").cloned()) {
        region.apply(&mut main);
    }
    let big = imageops::resize(&main, main.width() * 2, main.height() * 2, imageops::FilterType::Nearest);
    Some(Pixels { width: big.width(), height: big.height(), data: Arc::from(big.into_raw()) })
}

/// The skins the user gave, when they are on this machine.
#[cfg(test)]
mod given_skins {
    use super::*;

    fn read(name: &str) -> Option<Vec<u8>> {
        let home = std::env::var("HOME").ok()?;
        std::fs::read(format!("{home}/Downloads/{name}")).ok()
    }

    #[test]
    fn classic_skins_parse_with_every_sprite() {
        for name in ["Winamp5_Classified_v5.5.wsz", "Carrie-Anne Moss.wsz"] {
            let Some(bytes) = read(name) else { continue };
            let skin = parse(&bytes).unwrap_or_else(|e| panic!("{name}: {e}"));
            for sprite in ["main", "title", "play", "pause", "posbar", "shuffle_on", "pl_tl"] {
                assert!(skin.sprites.contains_key(sprite), "{name} lacks {sprite}");
            }
            assert_eq!(skin.sprites["main"].width, 275 * PIXELS);
            assert_eq!(skin.volume.len(), 28, "{name}");
            assert!(skin.font.is_some() && skin.numbers.is_some(), "{name}");
            assert_eq!(skin.vis.len(), 24);
            assert!(preview(&bytes).is_some());
        }
    }

    #[test]
    fn a_modern_skin_is_refused() {
        if let Some(bytes) = read("HeadAMP.wal") {
            assert_eq!(parse(&bytes).err(), Some(SkinError::Modern));
        }
    }
}

/// The time's minus sign: `nums_ex.bmp` has a whole digit of it, `numbers.bmp`
/// a 5 × 1 dash. Its size in skin pixels.
pub fn render_minus(numbers: &RgbaImage) -> (Pixels, u32, u32) {
    if numbers.width() >= 108 {
        (crop(numbers, 99, 0, 9, 13), 9, 13)
    } else {
        (crop(numbers, 20, 6, 5, 1), 5, 1)
    }
}
