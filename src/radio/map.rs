//! The Radio page's world map: Natural Earth's countries (1:110m, public
//! domain; `assets/radio/world.bin`, made by `tools/worldmap/build.py`),
//! projected with Web Mercator, and the view onto them (where it looks, how
//! close) with the conversions between the screen, the projection and
//! longitude / latitude. Plain Rust: the page draws it.

use std::{f32::consts::PI, sync::OnceLock};

/// The map's file.
const WORLD: &[u8] = include_bytes!("../../assets/radio/world.bin");

/// The latitudes the map shows: the north of Greenland down to the tip of
/// South America (Antarctica, under it, has no stations to speak of).
pub const NORTH: f32 = 83.5;
pub const SOUTH: f32 = -58.0;
/// How much closer than the whole world the map goes.
pub const MAX_ZOOM: f32 = 96.0;

/// A country: its code, names, where its name goes, and its outline as
/// rings in the projection (0..1 across and down the world).
#[derive(Debug, Clone)]
pub struct Country {
    /// ISO 3166-1 alpha-2, as Radio Browser's `countrycode` (`--` when none).
    pub code: String,
    pub name_en: String,
    pub name_pt: String,
    /// Where its name goes (projected).
    pub label: (f32, f32),
    pub rings: Vec<Vec<(f32, f32)>>,
    /// Its rings' bounds (projected): left, top, right, bottom.
    pub bounds: (f32, f32, f32, f32),
    /// Its largest ring's bounds (the mainland: islands across the
    /// antimeridian make `bounds` span the world).
    pub main: (f32, f32, f32, f32),
}

impl Country {
    /// Its name in the app's language.
    pub fn name(&self, portuguese: bool) -> &str {
        if portuguese && !self.name_pt.is_empty() { &self.name_pt } else { &self.name_en }
    }

    /// Whether the projected point is in it (even-odd over its rings, so a
    /// lake is not).
    pub fn contains(&self, x: f32, y: f32) -> bool {
        let (l, t, r, b) = self.bounds;
        if x < l || x > r || y < t || y > b {
            return false;
        }
        let mut inside = false;
        for ring in &self.rings {
            let n = ring.len();
            let mut j = n.wrapping_sub(1);
            for i in 0..n {
                let (xi, yi) = ring[i];
                let (xj, yj) = ring[j];
                if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
                    inside = !inside;
                }
                j = i;
            }
        }
        inside
    }
}

/// Every country, read once.
pub fn world() -> &'static [Country] {
    static PARSED: OnceLock<Vec<Country>> = OnceLock::new();
    PARSED.get_or_init(|| parse(WORLD).unwrap_or_else(|| {
        log::error!("the world map is unreadable");
        Vec::new()
    }))
}

/// The country `code` (Radio Browser's `countrycode`).
pub fn country(code: &str) -> Option<&'static Country> {
    world().iter().find(|c| c.code.eq_ignore_ascii_case(code))
}

/// The country at a projected point.
pub fn country_at(x: f32, y: f32) -> Option<&'static Country> {
    world().iter().find(|c| c.contains(x, y))
}

fn parse(bytes: &[u8]) -> Option<Vec<Country>> {
    struct Reader<'a>(&'a [u8]);
    impl Reader<'_> {
        fn take(&mut self, n: usize) -> Option<&[u8]> {
            if self.0.len() < n {
                return None;
            }
            let (head, rest) = self.0.split_at(n);
            self.0 = rest;
            Some(head)
        }
        fn u8(&mut self) -> Option<u8> {
            self.take(1).map(|b| b[0])
        }
        fn u16(&mut self) -> Option<u16> {
            self.take(2).map(|b| u16::from_le_bytes([b[0], b[1]]))
        }
        fn deg(&mut self) -> Option<f32> {
            self.take(2).map(|b| i16::from_le_bytes([b[0], b[1]]) as f32 / 100.0)
        }
        fn text(&mut self) -> Option<String> {
            let n = self.u8()? as usize;
            self.take(n).map(|b| String::from_utf8_lossy(b).into_owned())
        }
    }
    let mut r = Reader(bytes);
    let count = r.u16()?;
    let mut out = Vec::with_capacity(count as usize);
    for _ in 0..count {
        let code = String::from_utf8_lossy(r.take(2)?).into_owned();
        let name_en = r.text()?;
        let name_pt = r.text()?;
        let (lon, lat) = (r.deg()?, r.deg()?);
        let rings_n = r.u16()?;
        let mut rings = Vec::with_capacity(rings_n as usize);
        let mut bounds = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        let mut main = (0, (0.0, 0.0, 0.0, 0.0));
        for _ in 0..rings_n {
            let n = r.u16()?;
            let mut ring = Vec::with_capacity(n as usize);
            let mut own = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
            for _ in 0..n {
                let (lon, lat) = (r.deg()?, r.deg()?);
                let p = project(lon, lat);
                own = (own.0.min(p.0), own.1.min(p.1), own.2.max(p.0), own.3.max(p.1));
                ring.push(p);
            }
            bounds = (bounds.0.min(own.0), bounds.1.min(own.1), bounds.2.max(own.2), bounds.3.max(own.3));
            if ring.len() > main.0 {
                main = (ring.len(), own);
            }
            rings.push(ring);
        }
        out.push(Country { code, name_en, name_pt, label: project(lon, lat), rings, bounds, main: main.1 });
    }
    Some(out)
}

/// Longitude and latitude (degrees) to the projection: 0..1 across from the
/// antimeridian, 0..1 down from the north (Web Mercator, clamped near the
/// poles).
pub fn project(lon: f32, lat: f32) -> (f32, f32) {
    let lat = lat.clamp(-85.0, 85.0).to_radians();
    let x = (lon + 180.0) / 360.0;
    let y = 0.5 - (PI / 4.0 + lat / 2.0).tan().ln() / (2.0 * PI);
    (x, y)
}

/// The projection back to longitude and latitude (degrees).
pub fn unproject(x: f32, y: f32) -> (f32, f32) {
    let lon = x * 360.0 - 180.0;
    let lat = (PI * (1.0 - 2.0 * y)).sinh().atan().to_degrees();
    (lon, lat)
}

/// Great-circle distance in km.
pub fn distance_km(a: (f32, f32), b: (f32, f32)) -> f32 {
    let (lon1, lat1) = (a.0.to_radians(), a.1.to_radians());
    let (lon2, lat2) = (b.0.to_radians(), b.1.to_radians());
    let h = ((lat2 - lat1) / 2.0).sin().powi(2) + lat1.cos() * lat2.cos() * ((lon2 - lon1) / 2.0).sin().powi(2);
    2.0 * 6371.0 * h.sqrt().min(1.0).asin()
}

/// Where the map looks: its center (projected), its zoom (1: the whole
/// world fits), and the size of the canvas.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub cx: f32,
    pub cy: f32,
    pub zoom: f32,
    pub w: f32,
    pub h: f32,
}

impl Default for Camera {
    fn default() -> Self {
        let (top, bottom) = (project(0.0, NORTH).1, project(0.0, SOUTH).1);
        // A little north of the band's middle: where most stations are.
        Camera { cx: 0.5, cy: (top + bottom) / 2.0 - 0.02, zoom: 1.0, w: 0.0, h: 0.0 }
    }
}

impl Camera {
    /// The projection's band the map shows: top and bottom.
    fn band() -> (f32, f32) {
        (project(0.0, NORTH).1, project(0.0, SOUTH).1)
    }

    /// Points per unit of the projection.
    pub fn scale(&self) -> f32 {
        let (top, bottom) = Self::band();
        // Zoom 1 shows the whole band.
        let fit = (self.w / 1.0).min(self.h / (bottom - top)).max(1.0);
        fit * self.zoom
    }

    /// A projected point on the canvas.
    pub fn to_screen(&self, p: (f32, f32)) -> (f32, f32) {
        let s = self.scale();
        ((p.0 - self.cx) * s + self.w / 2.0, (p.1 - self.cy) * s + self.h / 2.0)
    }

    /// A point of the canvas in the projection.
    pub fn to_world(&self, x: f32, y: f32) -> (f32, f32) {
        let s = self.scale();
        ((x - self.w / 2.0) / s + self.cx, (y - self.h / 2.0) / s + self.cy)
    }

    /// What the canvas shows, projected: left, top, right, bottom.
    pub fn visible(&self) -> (f32, f32, f32, f32) {
        let (l, t) = self.to_world(0.0, 0.0);
        let (r, b) = self.to_world(self.w, self.h);
        (l, t, r, b)
    }

    /// Keeps the world in view: a map smaller than the canvas stays
    /// centered, a larger one cannot be dragged off.
    pub fn clamped(mut self) -> Self {
        self.zoom = self.zoom.clamp(1.0, MAX_ZOOM);
        if self.w <= 0.0 || self.h <= 0.0 {
            return self;
        }
        let s = self.scale();
        let (top, bottom) = Self::band();
        let (half_w, half_h) = (self.w / 2.0 / s, self.h / 2.0 / s);
        self.cx = if half_w * 2.0 >= 1.0 { 0.5 } else { self.cx.clamp(half_w, 1.0 - half_w) };
        self.cy = if half_h * 2.0 >= bottom - top { (top + bottom) / 2.0 } else { self.cy.clamp(top + half_h, bottom - half_h) };
        self
    }

    /// Moved by a drag of (`dx`, `dy`) points.
    pub fn panned(self, dx: f32, dy: f32) -> Self {
        let s = self.scale();
        Camera { cx: self.cx - dx / s, cy: self.cy - dy / s, ..self }.clamped()
    }

    /// Zoomed by `factor`, keeping the canvas point (`x`, `y`) where it is.
    pub fn zoomed_at(self, factor: f32, x: f32, y: f32) -> Self {
        let before = self.to_world(x, y);
        let mut next = Camera { zoom: (self.zoom * factor).clamp(1.0, MAX_ZOOM), ..self };
        let after = next.to_world(x, y);
        next.cx += before.0 - after.0;
        next.cy += before.1 - after.1;
        next.clamped()
    }

    /// Looking at the projected bounds (a country), with a margin.
    pub fn fitting(self, bounds: (f32, f32, f32, f32)) -> Self {
        let (l, t, r, b) = bounds;
        let base = Camera { zoom: 1.0, ..self }.scale();
        let (bw, bh) = ((r - l).max(0.002), (b - t).max(0.002));
        let zoom = ((self.w * 0.7) / (bw * base)).min((self.h * 0.7) / (bh * base)).clamp(1.0, 24.0);
        Camera { cx: (l + r) / 2.0, cy: (t + b) / 2.0, zoom, ..self }.clamped()
    }

    /// Looking at a projected point, at least as close as `zoom`.
    pub fn centered_on(self, p: (f32, f32), zoom: f32) -> Self {
        Camera { cx: p.0, cy: p.1, zoom: self.zoom.max(zoom), ..self }.clamped()
    }

    /// The center's longitude / latitude and the radius (km) the canvas
    /// covers from it (to its corner).
    pub fn area(&self) -> ((f32, f32), f32) {
        let center = unproject(self.cx, self.cy);
        let corner = {
            let (x, y) = self.to_world(self.w, self.h);
            unproject(x.clamp(0.0, 1.0), y.clamp(0.0, 1.0))
        };
        (center, distance_km(center, corner))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.01
    }

    #[test]
    fn reads_the_world() {
        let world = world();
        assert!(world.len() > 170);
        let br = country("BR").expect("Brazil");
        assert_eq!(br.name_en, "Brazil");
        assert_eq!(br.name(true), "Brasil");
        assert!(country("FR").is_some() && country("NO").is_some());
    }

    #[test]
    fn projects_both_ways() {
        for (lon, lat) in [(0.0, 0.0), (-46.6, -23.5), (139.7, 35.7), (-122.4, 37.8)] {
            let (x, y) = project(lon, lat);
            let (lon2, lat2) = unproject(x, y);
            assert!(near(lon, lon2) && near(lat, lat2), "{lon},{lat} -> {lon2},{lat2}");
        }
        assert!(near(project(0.0, 0.0).1, 0.5));
    }

    #[test]
    fn finds_countries_by_point() {
        let (x, y) = project(2.35, 48.85);
        assert_eq!(country_at(x, y).map(|c| c.code.as_str()), Some("FR"));
        let (x, y) = project(-47.9, -15.8);
        assert_eq!(country_at(x, y).map(|c| c.code.as_str()), Some("BR"));
        // The middle of the Atlantic.
        let (x, y) = project(-30.0, 10.0);
        assert!(country_at(x, y).is_none());
    }

    #[test]
    fn the_camera_round_trips_and_stays_on_the_world() {
        let cam = Camera { w: 800.0, h: 500.0, ..Camera::default() }.clamped();
        let p = cam.to_world(123.0, 321.0);
        let (x, y) = cam.to_screen(p);
        assert!(near(x, 123.0) && near(y, 321.0));
        // Zooming keeps the point under the pointer.
        let zoomed = cam.zoomed_at(4.0, 600.0, 200.0);
        let before = cam.to_world(600.0, 200.0);
        let after = zoomed.to_world(600.0, 200.0);
        assert!((before.0 - after.0).abs() < 1e-3 && (before.1 - after.1).abs() < 1e-3);
        // At zoom 1 the world is centered whatever the drag.
        let dragged = cam.panned(5000.0, 0.0);
        assert!(near(dragged.cx, 0.5));
        // Zoomed in, a drag cannot take the world off the canvas.
        let far = zoomed.panned(1e6, 1e6);
        assert!(far.visible().0 >= -1e-3);
        // Zoom stays in its range.
        assert_eq!(cam.zoomed_at(0.01, 0.0, 0.0).zoom, 1.0);
        assert_eq!(cam.zoomed_at(1e6, 0.0, 0.0).zoom, MAX_ZOOM);
    }

    #[test]
    fn fits_a_country() {
        let cam = Camera { w: 800.0, h: 500.0, ..Camera::default() };
        let fr = country("FR").unwrap();
        // France's outline includes French Guiana: the fit takes both in.
        let fitted = cam.fitting(fr.bounds);
        assert!(fitted.zoom >= 1.0);
        let pt = country("PT").unwrap();
        let fitted = cam.fitting(pt.bounds);
        assert!(fitted.zoom > 4.0);
        let (l, t, r, b) = fitted.visible();
        assert!(l <= pt.bounds.0 && r >= pt.bounds.2 && t <= pt.bounds.1 && b >= pt.bounds.3);
    }

    #[test]
    fn measures_distances() {
        // Paris to London: about 344 km.
        let d = distance_km((2.35, 48.85), (-0.13, 51.5));
        assert!((d - 344.0).abs() < 10.0, "{d}");
    }
}
