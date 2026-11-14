//! A modern skin's definitions, read once: its resources (bitmaps, fonts,
//! colors), group templates, XUI tags and containers, over the system
//! definitions Anyamp provides (which the skin may override), with every
//! image it uses decoded.

use std::{collections::HashMap, sync::Arc};

use super::{
    archive::{self, Archive},
    system,
    xml::Node,
};

/// Decoded pixels, RGBA, straight alpha.
#[derive(Clone, Debug, PartialEq)]
pub struct Rgba {
    pub w: u32,
    pub h: u32,
    pub data: Vec<u8>,
}

impl Rgba {
    pub fn new(w: u32, h: u32) -> Self {
        Self { w, h, data: vec![0; (w * h * 4) as usize] }
    }

    /// The `w`×`h` part at (`x`, `y`), clamped to the image.
    pub fn crop(&self, x: i32, y: i32, w: i32, h: i32) -> Rgba {
        let x = x.clamp(0, self.w as i32) as u32;
        let y = y.clamp(0, self.h as i32) as u32;
        let w = if w < 0 { self.w - x } else { (w as u32).min(self.w - x) };
        let h = if h < 0 { self.h - y } else { (h as u32).min(self.h - y) };
        let mut out = Rgba::new(w, h);
        for row in 0..h {
            let from = (((y + row) * self.w + x) * 4) as usize;
            let to = (row * w * 4) as usize;
            out.data[to..to + (w * 4) as usize].copy_from_slice(&self.data[from..from + (w * 4) as usize]);
        }
        out
    }

    pub fn get(&self, x: u32, y: u32) -> [u8; 4] {
        if x >= self.w || y >= self.h {
            return [0; 4];
        }
        let i = ((y * self.w + x) * 4) as usize;
        [self.data[i], self.data[i + 1], self.data[i + 2], self.data[i + 3]]
    }

    /// Draws `src` at (`x`, `y`) over this image.
    pub fn blend(&mut self, src: &Rgba, x: i32, y: i32) {
        for sy in 0..src.h as i32 {
            let ty = y + sy;
            if ty < 0 || ty >= self.h as i32 {
                continue;
            }
            for sx in 0..src.w as i32 {
                let tx = x + sx;
                if tx < 0 || tx >= self.w as i32 {
                    continue;
                }
                let s = src.get(sx as u32, sy as u32);
                if s[3] == 0 {
                    continue;
                }
                let i = ((ty as u32 * self.w + tx as u32) * 4) as usize;
                let a = s[3] as u32;
                for c in 0..3 {
                    self.data[i + c] = ((s[c] as u32 * a + self.data[i + c] as u32 * (255 - a)) / 255) as u8;
                }
                self.data[i + 3] = (a + self.data[i + 3] as u32 * (255 - a) / 255).min(255) as u8;
            }
        }
    }

    /// The image stretched to `w`×`h` (nearest pixel).
    pub fn scaled(&self, w: u32, h: u32) -> Rgba {
        if w == self.w && h == self.h {
            return self.clone();
        }
        let mut out = Rgba::new(w, h);
        if self.w == 0 || self.h == 0 {
            return out;
        }
        for y in 0..h {
            let sy = (y as u64 * self.h as u64 / h.max(1) as u64) as u32;
            for x in 0..w {
                let sx = (x as u64 * self.w as u64 / w.max(1) as u64) as u32;
                let p = self.get(sx, sy);
                let i = ((y * w + x) * 4) as usize;
                out.data[i..i + 4].copy_from_slice(&p);
            }
        }
        out
    }

    /// Draws `src` at (`x`, `y`) over this image at `opacity` (0..1).
    pub fn blend_with(&mut self, src: &Rgba, x: i32, y: i32, opacity: f32) {
        if opacity >= 0.999 {
            return self.blend(src, x, y);
        }
        let mut faded = src.clone();
        for a in faded.data.iter_mut().skip(3).step_by(4) {
            *a = (*a as f32 * opacity.clamp(0.0, 1.0)) as u8;
        }
        self.blend(&faded, x, y);
    }

    /// The image repeated to fill `w`×`h`.
    pub fn tiled(&self, w: u32, h: u32) -> Rgba {
        let mut out = Rgba::new(w, h);
        if self.w == 0 || self.h == 0 {
            return out;
        }
        for y in 0..h {
            for x in 0..w {
                let p = self.get(x % self.w, y % self.h);
                let i = ((y * w + x) * 4) as usize;
                out.data[i..i + 4].copy_from_slice(&p);
            }
        }
        out
    }
}

#[derive(Clone, Debug)]
pub struct Bitmap {
    /// The file (normalized path), or a system image (`sys:<name>`).
    pub file: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

#[derive(Clone, Debug)]
pub enum Font {
    /// A glyph sheet: (image reference, cell w, cell h, h spacing, v spacing).
    Bitmap { image: String, cw: i32, ch: i32, hs: i32, vs: i32 },
    TrueType { file: String },
}

/// A groupdef, as declared.
#[derive(Clone, Debug)]
pub struct GroupDef {
    pub node: Node,
}

pub struct Model {
    pub name: String,
    pub bitmaps: HashMap<String, Bitmap>,
    pub fonts: HashMap<String, Font>,
    pub colors: HashMap<String, String>,
    pub aliases: HashMap<String, String>,
    /// Every definition of each groupdef id, in order (the last wins).
    pub groupdefs: HashMap<String, Vec<GroupDef>>,
    /// XUI tag (lower case) → groupdef id.
    pub xuitags: HashMap<String, String>,
    pub containers: Vec<Node>,
    /// Scripts at the root: (file, param).
    pub root_scripts: Vec<(String, String)>,
    pub images: HashMap<String, Arc<Rgba>>,
    pub truetype: HashMap<String, Arc<Vec<u8>>>,
    files: HashMap<String, Arc<Vec<u8>>>,
    /// The skin's own `standardframe.maki`, used by its frames.
    pub has_frame_script: bool,
    pub screenshot: Option<Arc<Rgba>>,
}

fn decode(bytes: &[u8]) -> Option<Rgba> {
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    Some(Rgba { w: img.width(), h: img.height(), data: img.into_raw() })
}

impl Model {
    /// Reads a `.wal` skin.
    pub fn load(bytes: &[u8]) -> Result<Model, String> {
        let archive = Archive::read(bytes)?;
        if !archive.is_modern() {
            return Err("no skin.xml".into());
        }
        let mut m = Model {
            name: String::new(),
            bitmaps: HashMap::new(),
            fonts: HashMap::new(),
            colors: HashMap::new(),
            aliases: HashMap::new(),
            groupdefs: HashMap::new(),
            xuitags: HashMap::new(),
            containers: Vec::new(),
            root_scripts: Vec::new(),
            images: HashMap::new(),
            truetype: HashMap::new(),
            files: HashMap::new(),
            has_frame_script: false,
            screenshot: None,
        };
        // The system definitions first: the skin may override them.
        for node in super::xml::parse(system::XML) {
            m.read(&node, true);
        }
        let xml = archive.xml("skin.xml");
        for node in &xml {
            m.read(node, false);
        }
        // Keep the files scripts and fonts need, and decode the images used.
        for name in archive.names() {
            if name.ends_with(".maki") || name.ends_with(".ttf") || name.ends_with(".otf") {
                m.files.insert(name.clone(), Arc::new(archive.get("", name).unwrap_or_default().to_vec()));
            }
        }
        m.has_frame_script = archive.resolve("", "scripts/standardframe.maki").is_some();
        let mut wanted: Vec<String> = m.bitmaps.values().map(|b| b.file.clone()).collect();
        for f in m.fonts.values() {
            if let Font::Bitmap { image, .. } = f {
                wanted.push(image.clone());
            }
        }
        // Images named by path on objects.
        let mut paths = Vec::new();
        for defs in m.groupdefs.values() {
            for d in defs {
                collect_paths(&d.node, &mut paths);
            }
        }
        for c in &m.containers {
            collect_paths(c, &mut paths);
        }
        wanted.extend(paths);
        wanted.sort();
        wanted.dedup();
        for file in wanted {
            if m.images.contains_key(&file) {
                continue;
            }
            let img = if let Some(name) = file.strip_prefix("sys:") {
                system::image(name)
            } else {
                archive.get("", &file).and_then(decode)
            };
            if let Some(img) = img {
                m.images.insert(file, Arc::new(img));
            }
        }
        for (key, bytes) in &m.files {
            if key.ends_with(".ttf") || key.ends_with(".otf") {
                m.truetype.insert(key.clone(), bytes.clone());
            }
        }
        m.screenshot = archive
            .names()
            .find(|n| n.ends_with("screenshot.png") || n.ends_with("screenshot.jpg"))
            .and_then(|n| archive.get("", n))
            .and_then(decode)
            .map(Arc::new);
        if m.name.is_empty() {
            m.name = "Modern skin".into();
        }
        Ok(m)
    }

    fn read(&mut self, node: &Node, system: bool) {
        match node.name.as_str() {
            "winampabstractionlayer" | "wasabixml" | "scripts" => {
                for c in &node.children {
                    self.read(c, system);
                }
            }
            "skininfo" => {
                if let Some(n) = node.children.iter().find(|c| c.name == "name") {
                    self.name = n.text.clone();
                }
            }
            "elements" => {
                for c in &node.children {
                    self.element(c, system);
                }
            }
            "groupdef" => self.groupdef(node),
            "container" => {
                // Groupdefs inside are global.
                for c in &node.children {
                    if c.name == "groupdef" {
                        self.groupdef(c);
                    }
                    if c.name == "layout" {
                        for g in c.children.iter().filter(|g| g.name == "groupdef") {
                            self.groupdef(g);
                        }
                    }
                }
                self.containers.retain(|c| !c.get("id").eq_ignore_ascii_case(node.get("id")));
                self.containers.push(node.clone());
            }
            "script" => {
                if !system {
                    self.root_scripts.push((node.get("file").to_owned(), node.get("param").to_owned()));
                }
            }
            _ => {}
        }
    }

    fn file_ref(&self, file: &str, system: bool) -> String {
        if system {
            file.to_owned()
        } else {
            archive::normalize(file)
        }
    }

    fn element(&mut self, node: &Node, system: bool) {
        let id = node.get("id").to_ascii_lowercase();
        match node.name.as_str() {
            "bitmap" => {
                let target = self.aliases.get(&id).cloned().unwrap_or(id);
                let num = |k: &str| node.attr(k).and_then(|v| v.trim().parse().ok()).unwrap_or(-1);
                let file = self.file_ref(node.get("file"), system);
                self.bitmaps.insert(target, Bitmap { file, x: num("x"), y: num("y"), w: num("w"), h: num("h") });
            }
            "bitmapfont" => {
                let num = |k: &str| node.attr(k).and_then(|v| v.trim().parse().ok()).unwrap_or(0);
                let file = node.get("file");
                // A bitmap id or a file.
                let image = match self.bitmaps.get(&file.to_ascii_lowercase()) {
                    Some(_) => format!("id:{}", file.to_ascii_lowercase()),
                    None => self.file_ref(file, system),
                };
                self.fonts.insert(
                    id,
                    Font::Bitmap { image, cw: num("charwidth"), ch: num("charheight"), hs: num("hspacing"), vs: num("vspacing") },
                );
            }
            "truetypefont" => {
                self.fonts.insert(id, Font::TrueType { file: self.file_ref(node.get("file"), system) });
            }
            "color" => {
                let target = self.aliases.get(&id).cloned().unwrap_or(id);
                self.colors.insert(target, node.get("value").to_owned());
            }
            "elementalias" => {
                self.aliases.insert(id, node.get("target").to_ascii_lowercase());
            }
            _ => {}
        }
    }

    fn groupdef(&mut self, node: &Node) {
        let id = node.get("id").to_ascii_lowercase();
        if let Some(tag) = node.attr("xuitag") {
            self.xuitags.insert(tag.to_ascii_lowercase(), id.clone());
        }
        self.groupdefs.entry(id).or_default().push(GroupDef { node: node.clone() });
    }

    /// A file of the skin (scripts).
    pub fn file(&self, path: &str) -> Option<Arc<Vec<u8>>> {
        let n = archive::normalize(path);
        self.files.get(&n).cloned().or_else(|| {
            let base = n.rsplit('/').next().unwrap_or(&n).to_owned();
            self.files.iter().find(|(k, _)| k.rsplit('/').next() == Some(base.as_str())).map(|(_, v)| v.clone())
        })
    }

    /// The bitmap an image attribute names: an id (through aliases) or a
    /// file path.
    pub fn bitmap(&self, name: &str) -> Option<Rgba> {
        if name.is_empty() {
            return None;
        }
        let lower = name.to_ascii_lowercase();
        let id = self.aliases.get(&lower).cloned().unwrap_or(lower);
        if let Some(b) = self.bitmaps.get(&id) {
            let img = self.images.get(&b.file)?;
            if b.x < 0 && b.y < 0 && b.w < 0 && b.h < 0 {
                return Some((**img).clone());
            }
            return Some(img.crop(b.x.max(0), b.y.max(0), b.w, b.h));
        }
        self.images.get(&archive::normalize(name)).map(|i| (**i).clone())
    }

    /// The size of the bitmap `name` names, without copying it.
    pub fn bitmap_size(&self, name: &str) -> Option<(i32, i32)> {
        let lower = name.to_ascii_lowercase();
        let id = self.aliases.get(&lower).cloned().unwrap_or(lower);
        if let Some(b) = self.bitmaps.get(&id) {
            let img = self.images.get(&b.file)?;
            let x = b.x.max(0);
            let y = b.y.max(0);
            let w = if b.w < 0 { img.w as i32 - x } else { b.w.min(img.w as i32 - x) };
            let h = if b.h < 0 { img.h as i32 - y } else { b.h.min(img.h as i32 - y) };
            return Some((w.max(0), h.max(0)));
        }
        self.images.get(&archive::normalize(name)).map(|i| (i.w as i32, i.h as i32))
    }

    /// The latest definition of groupdef `id`.
    pub fn groupdef_node(&self, id: &str) -> Option<&Node> {
        self.groupdefs.get(&id.to_ascii_lowercase()).and_then(|d| d.last()).map(|d| &d.node)
    }

    /// A color value: a literal or a color id. (r, g, b, a)
    pub fn color(&self, value: &str) -> Option<[u8; 4]> {
        let mut v = value.trim().to_owned();
        for _ in 0..4 {
            let lower = v.to_ascii_lowercase();
            let key = self.aliases.get(&lower).cloned().unwrap_or(lower);
            match self.colors.get(&key) {
                Some(next) => v = next.clone(),
                None => break,
            }
        }
        parse_color(&v)
    }
}

/// `r,g,b[,a]`, `#rrggbb[aa]`, `white`, `black`.
pub fn parse_color(v: &str) -> Option<[u8; 4]> {
    let v = v.trim();
    if let Some(hex) = v.strip_prefix('#') {
        let n = u32::from_str_radix(hex, 16).ok()?;
        return Some(match hex.len() {
            6 => [(n >> 16) as u8, (n >> 8) as u8, n as u8, 255],
            8 => [(n >> 24) as u8, (n >> 16) as u8, (n >> 8) as u8, n as u8],
            _ => return None,
        });
    }
    match v.to_ascii_lowercase().as_str() {
        "white" => return Some([255, 255, 255, 255]),
        "black" => return Some([0, 0, 0, 255]),
        _ => {}
    }
    let parts: Vec<i32> = v.split(',').map(|p| p.trim().parse().unwrap_or(0)).collect();
    if parts.len() < 3 || !v.contains(',') {
        return None;
    }
    let c = |i: usize| parts.get(i).copied().unwrap_or(255).clamp(0, 255) as u8;
    Some([c(0), c(1), c(2), c(3)])
}

/// Image attributes holding paths (with an extension) in a definition.
fn collect_paths(node: &Node, out: &mut Vec<String>) {
    for (k, v) in &node.attrs {
        if matches!(
            k.as_str(),
            "image" | "downimage" | "hoverimage" | "activeimage" | "inactiveimage" | "background" | "thumb" | "downthumb" | "hoverthumb" | "barleft" | "barmiddle" | "barright"
        ) && (v.contains('.') && v.rsplit('.').next().is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "png" | "bmp" | "jpg" | "jpeg")))
        {
            out.push(archive::normalize(v));
        }
    }
    for c in &node.children {
        collect_paths(c, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_colors() {
        assert_eq!(parse_color("40,95,3"), Some([40, 95, 3, 255]));
        assert_eq!(parse_color("#ff0000"), Some([255, 0, 0, 255]));
        assert_eq!(parse_color("nope"), None);
    }

    #[test]
    fn reads_headamp() {
        let Ok(home) = std::env::var("HOME") else { return };
        let Ok(bytes) = std::fs::read(format!("{home}/Downloads/HeadAMP.wal")) else { return };
        let m = Model::load(&bytes).unwrap();
        assert!(m.containers.iter().any(|c| c.get("id") == "main"));
        assert_eq!(m.bitmap_size("bg.head"), Some((234, 394)));
        assert!(m.groupdef_node("player").is_some());
        assert!(m.file("scripts/playerMain.maki").is_some());
    }
}
