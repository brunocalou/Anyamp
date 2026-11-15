//! Drawing a modern skin's pieces into pixels: gradients, three-part and
//! nine-slice bars, bitmap-font text, hit masks, and a whole window for a
//! skin's preview (the skin built and its scripts run, headless).

use std::rc::Rc;

use super::{
    engine::{Engine, PlayerState, gui::{self, Tag}},
    maki::ObjId,
    model::{Font, Model, Rgba as Pixels},
};

/// The opaque parts of `px` drawn at `w`×`h`, as rectangles (on a 3-pixel
/// grid); `None` when it is opaque all over.
pub fn opaque_rects(px: &Pixels, w: i32, h: i32) -> Option<Vec<[i32; 4]>> {
    if px.w == 0 || px.h == 0 || w <= 0 || h <= 0 {
        return None;
    }
    if px.data.chunks(4).all(|p| p[3] > 0) {
        return None;
    }
    const CELL: i32 = 3;
    let cols = (w + CELL - 1) / CELL;
    let rows = (h + CELL - 1) / CELL;
    let solid = |cx: i32, cy: i32| -> bool {
        let x = ((cx * CELL + CELL / 2).min(w - 1) as i64 * px.w as i64 / w as i64) as u32;
        let y = ((cy * CELL + CELL / 2).min(h - 1) as i64 * px.h as i64 / h as i64) as u32;
        px.get(x, y)[3] > 24
    };
    // Runs per row, merged down while they repeat.
    let mut open: Vec<[i32; 4]> = Vec::new();
    let mut out = Vec::new();
    for cy in 0..rows {
        let mut runs = Vec::new();
        let mut cx = 0;
        while cx < cols {
            if solid(cx, cy) {
                let start = cx;
                while cx < cols && solid(cx, cy) {
                    cx += 1;
                }
                runs.push((start, cx));
            } else {
                cx += 1;
            }
        }
        let mut next = Vec::new();
        for (a, b) in runs {
            let (x, rw) = (a * CELL, (b - a) * CELL);
            match open.iter().position(|r| r[0] == x && r[2] == rw) {
                Some(i) => {
                    let mut r = open.remove(i);
                    r[3] += CELL;
                    next.push(r);
                }
                None => next.push([x, cy * CELL, rw, CELL]),
            }
        }
        out.append(&mut open);
        open = next;
    }
    out.append(&mut open);
    for r in &mut out {
        r[2] = r[2].min(w - r[0]);
        r[3] = r[3].min(h - r[1]);
    }
    Some(out)
}

/// A linear gradient over `w`×`h`, along `line` (in 0..1 units of the box).
pub fn gradient(line: &[f64; 4], stops: &[(f64, [u8; 4])], w: i32, h: i32) -> Pixels {
    let mut out = Pixels::new(w.max(1) as u32, h.max(1) as u32);
    if stops.is_empty() {
        return out;
    }
    let (dx, dy) = (line[2] - line[0], line[3] - line[1]);
    let len2 = (dx * dx + dy * dy).max(1e-9);
    for y in 0..out.h {
        for x in 0..out.w {
            let u = (x as f64 + 0.5) / out.w as f64;
            let v = (y as f64 + 0.5) / out.h as f64;
            let t = ((u - line[0]) * dx + (v - line[1]) * dy) / len2;
            let c = match stops.iter().position(|s| s.0 >= t) {
                Some(0) => stops[0].1,
                None => stops[stops.len() - 1].1,
                Some(i) => {
                    let (a, b) = (stops[i - 1], stops[i]);
                    let k = ((t - a.0) / (b.0 - a.0).max(1e-9)).clamp(0.0, 1.0);
                    let l = |j: usize| (a.1[j] as f64 + (b.1[j] as f64 - a.1[j] as f64) * k).round() as u8;
                    [l(0), l(1), l(2), l(3)]
                }
            };
            let i = ((y * out.w + x) * 4) as usize;
            out.data[i..i + 4].copy_from_slice(&c);
        }
    }
    out
}

/// Left cap, stretched middle, right cap (top/middle/bottom when vertical).
pub fn three_part(m: &Model, bars: &[String; 3], w: i32, h: i32, vertical: bool) -> Pixels {
    let mut out = Pixels::new(w.max(1) as u32, h.max(1) as u32);
    let a = m.bitmap(&bars[0]);
    let mid = m.bitmap(&bars[1]);
    let c = m.bitmap(&bars[2]);
    if vertical {
        let ah = a.as_ref().map_or(0, |p| p.h as i32);
        let ch = c.as_ref().map_or(0, |p| p.h as i32);
        if let Some(mid) = &mid {
            let span = (h - ah - ch).max(0);
            let mut y = ah;
            while y < ah + span && mid.h > 0 {
                let piece = mid.crop(0, 0, mid.w as i32, (ah + span - y).min(mid.h as i32));
                out.blend(&piece, (w - mid.w as i32) / 2, y);
                y += mid.h as i32;
            }
        }
        if let Some(a) = &a {
            out.blend(a, (w - a.w as i32) / 2, 0);
        }
        if let Some(c) = &c {
            out.blend(c, (w - c.w as i32) / 2, h - ch);
        }
    } else {
        let aw = a.as_ref().map_or(0, |p| p.w as i32);
        let cw = c.as_ref().map_or(0, |p| p.w as i32);
        if let Some(mid) = &mid {
            let span = (w - aw - cw).max(0);
            let mut x = aw;
            while x < aw + span && mid.w > 0 {
                let piece = mid.crop(0, 0, (aw + span - x).min(mid.w as i32), mid.h as i32);
                out.blend(&piece, x, (h - mid.h as i32) / 2);
                x += mid.w as i32;
            }
        }
        if let Some(a) = &a {
            out.blend(a, 0, (h - a.h as i32) / 2);
        }
        if let Some(c) = &c {
            out.blend(c, w - cw, (h - c.h as i32) / 2);
        }
    }
    out
}

/// A nine-slice grid at `w`×`h` (edges and middle repeated).
pub fn nine_slice(m: &Model, parts: &[String], w: i32, h: i32) -> Pixels {
    let mut out = Pixels::new(w.max(1) as u32, h.max(1) as u32);
    let p: Vec<Option<Pixels>> = parts.iter().map(|n| if n.is_empty() { None } else { m.bitmap(n) }).collect();
    let pw = |i: usize| p[i].as_ref().map_or(0, |x| x.w as i32);
    let ph = |i: usize| p[i].as_ref().map_or(0, |x| x.h as i32);
    let left = pw(0).max(pw(3)).max(pw(6));
    let right = pw(2).max(pw(5)).max(pw(8));
    let top = ph(0).max(ph(1)).max(ph(2));
    let bottom = ph(6).max(ph(7)).max(ph(8));
    let mid_w = (w - left - right).max(0);
    let mid_h = (h - top - bottom).max(0);
    let mut put = |i: usize, x: i32, y: i32, rw: i32, rh: i32| {
        if let Some(img) = &p[i]
            && rw > 0
            && rh > 0
        {
            out.blend(&img.tiled(rw as u32, rh as u32), x, y);
        }
    };
    put(4, left, top, mid_w, mid_h);
    put(1, left, 0, mid_w, top);
    put(7, left, h - bottom, mid_w, bottom);
    put(3, 0, top, left, mid_h);
    put(5, w - right, top, right, mid_h);
    put(0, 0, 0, pw(0), ph(0));
    put(2, w - pw(2), 0, pw(2), ph(2));
    put(6, 0, h - ph(6), pw(6), ph(6));
    put(8, w - pw(8), h - ph(8), pw(8), ph(8));
    out
}

/// Where a character is on a bitmap font's sheet (column, row).
pub fn glyph_cell(c: char) -> (i32, i32) {
    let c = match c {
        'á' | 'à' | 'â' | 'ã' | 'Á' | 'À' | 'Â' | 'Ã' => 'a',
        'é' | 'è' | 'ê' | 'É' | 'È' | 'Ê' => 'e',
        'í' | 'ì' | 'î' | 'Í' | 'Ì' | 'Î' => 'i',
        'ó' | 'ò' | 'ô' | 'õ' | 'Ó' | 'Ò' | 'Ô' | 'Õ' => 'o',
        'ú' | 'ù' | 'û' | 'ü' | 'Ú' | 'Ù' | 'Û' | 'Ü' => 'u',
        'ç' | 'Ç' => 'c',
        'ñ' | 'Ñ' => 'n',
        '°' => '0',
        other => other,
    };
    match c {
        'a'..='z' => (c as i32 - 'a' as i32, 0),
        'A'..='Z' => (c as i32 - 'A' as i32, 0),
        '"' => (26, 0),
        '@' => (27, 0),
        '0'..='9' => (c as i32 - '0' as i32, 1),
        '…' => (10, 1),
        '.' => (11, 1),
        ':' => (12, 1),
        '(' => (13, 1),
        ')' => (14, 1),
        '-' => (15, 1),
        '\'' | '`' => (16, 1),
        '!' => (17, 1),
        '_' => (18, 1),
        '+' => (19, 1),
        '\\' => (20, 1),
        '/' => (21, 1),
        '[' | '{' | '<' => (22, 1),
        ']' | '}' | '>' => (23, 1),
        '~' | '^' => (24, 1),
        '&' => (25, 1),
        '%' => (26, 1),
        ',' => (27, 1),
        '=' => (28, 1),
        '$' => (29, 1),
        '#' => (30, 1),
        'Å' | 'å' => (0, 2),
        'Ö' | 'ö' => (1, 2),
        'Ä' | 'ä' => (2, 2),
        '?' => (3, 2),
        '*' => (4, 2),
        _ => (30, 0),
    }
}

/// `text` drawn with a bitmap font.
pub fn glyphs(m: &Model, image: &str, cw: i32, ch: i32, hs: i32, text: &str) -> Pixels {
    let sheet = match image.strip_prefix("id:") {
        Some(id) => m.bitmap(id),
        None => m.images.get(image).map(|i| (**i).clone()),
    };
    let n = text.chars().count() as i32;
    let adv = (cw + hs).max(1);
    let mut out = Pixels::new((n * adv).max(1) as u32, ch.max(1) as u32);
    let Some(sheet) = sheet else { return out };
    for (i, c) in text.chars().enumerate() {
        let (col, row) = glyph_cell(c);
        let g = sheet.crop(col * cw, row * ch, cw, ch);
        out.blend(&g, i as i32 * adv, 0);
    }
    out
}


/// A picture of a modern skin's main window, drawn from the skin itself:
/// built, its scripts run, stopped. Text in TrueType fonts and the
/// visualizer are left out.
pub fn preview(bytes: &[u8]) -> Option<Pixels> {
    let model = Model::load(bytes).ok()?;
    let mut e = Engine::new(Rc::new(model));
    gui::build(&mut e);
    gui::set_player(&mut e, PlayerState { volume: 200, eq_on: true, ..PlayerState::default() });
    // Animations the scripts started settle.
    for t in 0..120 {
        e.tick(t as f64 * 20.0);
    }
    let windows = gui::windows(&e);
    let (_, layout) = windows
        .iter()
        .find(|(c, _)| e.container(*c).is_some_and(|c| c.id.eq_ignore_ascii_case("main")))
        .or(windows.first())
        .copied()?;
    let g = e.gui(layout)?;
    let (w, h) = (g.rect[2].clamp(1, 4096) as u32, g.rect[3].clamp(1, 4096) as u32);
    let mut out = Pixels::new(w, h);
    draw(&e, layout, &mut out, 0, 0, 1.0, 0);
    // Trimmed to what was drawn.
    trim(&out)
}

fn draw(e: &Engine, id: ObjId, target: &mut Pixels, x: i32, y: i32, alpha: f32, depth: usize) {
    let Some(g) = e.gui(id) else { return };
    if !g.visible || depth > 40 {
        return;
    }
    let a = alpha * g.alpha() as f32 / 255.0 * g.int("activealpha", 255).clamp(0, 255) as f32 / 255.0;
    if a <= 0.01 {
        return;
    }
    let (ox, oy) = if g.tag == Tag::Layout { (0, 0) } else { (g.rect[0], g.rect[1]) };
    let (w, h) = (g.rect[2], g.rect[3]);
    if w <= 0 || h <= 0 || w > 8192 || h > 8192 {
        return;
    }
    let (px, py) = (x + ox, y + oy);
    let m = &e.model;
    match g.tag {
        Tag::Group | Tag::Layout => {
            // Groups clip what they hold.
            let mut own = Pixels::new(w as u32, h as u32);
            let bg = g.get("background");
            if !bg.is_empty()
                && let Some(img) = m.bitmap(bg)
            {
                let img = if g.flag("tile", false) { img.tiled(w as u32, h as u32) } else { img.scaled(w as u32, h as u32) };
                own.blend(&img, 0, 0);
            }
            for c in &g.children {
                draw(e, *c, &mut own, 0, 0, 1.0, depth + 1);
            }
            target.blend_with(&own, px, py, a);
        }
        _ => {
            if let Some(img) = piece(e, id, w, h) {
                target.blend_with(&img, px, py, a);
            }
        }
    }
}

/// What one widget draws, at its size.
fn piece(e: &Engine, id: ObjId, w: i32, h: i32) -> Option<Pixels> {
    let g = e.gui(id)?;
    let m = &e.model;
    let fit = |img: Pixels| img.scaled(w as u32, h as u32);
    match g.tag {
        // Cuts the window's shape; never painted.
        Tag::Layer if g.int("regionop", 0) < 0 => None,
        Tag::Layer => {
            let img = m.bitmap(g.get("image"))?;
            Some(if g.flag("tile", false) { img.tiled(w as u32, h as u32) } else { fit(img) })
        }
        Tag::Button | Tag::Toggle => {
            let name = if g.activated && !g.get("activeimage").is_empty() { g.get("activeimage") } else { g.get("image") };
            m.bitmap(name).map(fit)
        }
        Tag::NStates => m.bitmap(&format!("{}{}", g.get("image"), g.state)).map(fit),
        Tag::Status => m.bitmap(g.get("stopbitmap")).map(fit),
        Tag::AnimLayer => {
            let img = m.bitmap(g.get("image"))?;
            let frame = g.frame.max(0);
            let fh = g.int("frameheight", 0);
            let fw = g.int("framewidth", 0);
            let piece = if fh > 0 || (fw == 0 && h < img.h as i32 && w >= img.w as i32) {
                let fh = if fh > 0 { fh } else { h };
                img.crop(0, frame * fh, img.w as i32, fh)
            } else {
                let fw = if fw > 0 { fw } else { w };
                img.crop(frame * fw, 0, fw, img.h as i32)
            };
            Some(fit(piece))
        }
        Tag::Grid => {
            let parts: Vec<String> = ["topleft", "top", "topright", "left", "middle", "right", "bottomleft", "bottom", "bottomright"]
                .iter()
                .map(|k| g.get(k).to_owned())
                .collect();
            Some(nine_slice(m, &parts, w, h))
        }
        Tag::Slider => {
            let bars = [g.get("barleft").to_owned(), g.get("barmiddle").to_owned(), g.get("barright").to_owned()];
            let vertical = g.is_vertical();
            let mut out = if bars.iter().all(String::is_empty) { Pixels::new(w as u32, h as u32) } else { three_part(m, &bars, w, h, vertical) };
            if let Some(thumb) = m.bitmap(g.get("thumb")) {
                let (lo, hi) = g.range();
                let frac = ((g.pos - lo.min(hi)) as f64 / (hi - lo).abs().max(1) as f64).clamp(0.0, 1.0);
                let (tw, th) = (thumb.w as i32, thumb.h as i32);
                let (tx, ty) = if vertical {
                    ((w - tw) / 2, ((1.0 - frac) * (h - th).max(0) as f64) as i32)
                } else {
                    ((frac * (w - tw).max(0) as f64) as i32, (h - th) / 2)
                };
                out.blend(&thumb, tx, ty);
            }
            Some(out)
        }
        Tag::Text => {
            let Some(Font::Bitmap { image, cw, ch, hs, .. }) = m.fonts.get(&g.get("font").to_ascii_lowercase()).cloned() else {
                return None;
            };
            let text = super::engine::natives_display_text(e, id);
            if text.is_empty() {
                return None;
            }
            let line = glyphs(m, &image, cw, ch, hs, &text);
            let mut out = Pixels::new(w as u32, h as u32);
            let lw = line.w as i32;
            let x = match g.get("align").to_ascii_lowercase().as_str() {
                "center" => (w - lw) / 2,
                "right" => w - lw,
                _ => 0,
            };
            out.blend(&line, x, (h - line.h as i32) / 2);
            Some(out)
        }
        Tag::Rect => {
            let c = m.color(g.get("color")).unwrap_or([0, 0, 0, 255]);
            let mut out = Pixels::new(w as u32, h as u32);
            let filled = g.flag("filled", true);
            for y in 0..h as u32 {
                for x in 0..w as u32 {
                    if filled || x == 0 || y == 0 || x == w as u32 - 1 || y == h as u32 - 1 {
                        let i = ((y * w as u32 + x) * 4) as usize;
                        out.data[i..i + 4].copy_from_slice(&c);
                    }
                }
            }
            Some(out)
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
            Some(gradient(&line, &stops, w, h))
        }
        _ => None,
    }
}

/// `px` without its fully transparent borders; `None` when nothing shows.
fn trim(px: &Pixels) -> Option<Pixels> {
    let (mut x0, mut y0, mut x1, mut y1) = (px.w, px.h, 0, 0);
    for y in 0..px.h {
        for x in 0..px.w {
            if px.get(x, y)[3] > 8 {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
            }
        }
    }
    (x1 >= x0 && y1 >= y0).then(|| px.crop(x0 as i32, y0 as i32, (x1 - x0 + 1) as i32, (y1 - y0 + 1) as i32))
}

#[cfg(test)]
mod tests {
    /// Every skin in `$WAL_CORPUS` gets a preview; they land in
    /// `$WAL_PREVIEWS` when set.
    #[test]
    fn previews_the_corpus() {
        let Ok(dir) = std::env::var("WAL_CORPUS") else { return };
        let out = std::env::var("WAL_PREVIEWS").ok();
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.extension().is_none_or(|x| x != "wal") {
                continue;
            }
            let bytes = std::fs::read(&path).unwrap();
            let p = super::preview(&bytes);
            let name = path.file_stem().unwrap().to_string_lossy().into_owned();
            eprintln!("{name}: {:?}", p.as_ref().map(|p| (p.w, p.h)));
            assert!(p.is_some(), "{name} has no preview");
            if let (Some(dir), Some(p)) = (&out, p) {
                image::save_buffer(format!("{dir}/{name}.png"), &p.data, p.w, p.h, image::ColorType::Rgba8).unwrap();
            }
        }
    }
}
