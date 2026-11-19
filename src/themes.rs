//! Color themes: the app's look, picked from presets or made by the user.
//! A theme is a few seeds ([`Palette`]: an accent, the brand gradient's three
//! stops, the color surfaces lean to and how much, the corners, a glow);
//! [`derive`] grows them into every token of `theme.json`, for light and for
//! dark, so the Appearance setting still picks between the two. Contrast is
//! kept by the derivation, not by the user: the accent darkens on light
//! surfaces and lightens on dark ones until it reads, and every foreground
//! is chosen against what it is drawn on.
//!
//! The default theme, Anyamp, is `theme.json` itself, untouched.

use std::{cell::RefCell, collections::BTreeMap, sync::Arc};

use nsh_base::Theme as BaseTheme;
use nsh_core::prelude::*;
use serde::{Deserialize, Serialize};

/// The id of the default theme, and of the user's own.
pub const DEFAULT: &str = "anyamp";
pub const CUSTOM: &str = "custom";

/// How round the app's shapes are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Corners {
    Sharp,
    #[default]
    Soft,
    Round,
}

impl Corners {
    /// `radius`, `radius-sm`, `radius-lg`, `radius-xl`.
    pub fn radii(self) -> [f32; 4] {
        match self {
            Corners::Sharp => [4.0, 3.0, 6.0, 8.0],
            Corners::Soft => [12.0, 8.0, 18.0, 24.0],
            Corners::Round => [18.0, 13.0, 24.0, 30.0],
        }
    }
    const ALL: [Corners; 3] = [Corners::Sharp, Corners::Soft, Corners::Round];
    fn name(self) -> &'static str {
        match self {
            Corners::Sharp => "sharp",
            Corners::Soft => "soft",
            Corners::Round => "round",
        }
    }
}

/// The words older themes named their tint with, as amounts.
const TINT_WORDS: [(&str, f32); 4] = [("neutral", 0.0), ("subtle", 0.3), ("tinted", 0.5), ("rich", 0.7)];

/// A tint as kept: a number from 0 to 1, or a word of older versions.
fn tint_of<'de, D: serde::Deserializer<'de>>(d: D) -> Result<f32, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Kept {
        Amount(f32),
        Word(String),
    }
    Ok(match Kept::deserialize(d)? {
        Kept::Amount(a) => a.clamp(0.0, 1.0),
        Kept::Word(w) => TINT_WORDS.iter().find(|(name, _)| *name == w).map_or(0.3, |(_, a)| *a),
    })
}

/// A theme's seeds, as the user picks them. Colors are `#rrggbb`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Palette {
    /// Buttons, links, the selection, focus.
    pub accent: String,
    /// The brand gradient (the play button, the hero, the main action):
    /// start, middle, end.
    pub gradient: [String; 3],
    /// The color surfaces (backgrounds, cards, the sidebar) lean to.
    pub surface: String,
    /// How far they go, 0 (neutral grays) to 1 (the background is the
    /// surface color itself, in light and in dark).
    #[serde(deserialize_with = "tint_of")]
    pub tint: f32,
    pub corners: Corners,
    /// A wash of the gradient's first color behind the top of the pages.
    pub glow: bool,
    /// A picture behind the app. Kept on this device only: a theme's text
    /// ([`Palette::code`]) leaves it out.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub backdrop: Option<Backdrop>,
}

/// A theme's background image: a picture the app keeps
/// ([`crate::backdrops`]) and how strongly it shows over the background.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Backdrop {
    /// Its name among the kept pictures.
    pub image: String,
    /// 0 (not at all) to 1 (the picture itself).
    pub opacity: f32,
}

impl Backdrop {
    /// How strongly a picture shows when first picked.
    pub const OPACITY: f32 = 0.35;
}

impl Default for Palette {
    fn default() -> Self {
        preset(DEFAULT).map(|p| p.palette()).expect("the default preset")
    }
}

fn hex(s: &str) -> Hsla {
    Hsla::parse_hex(s).unwrap_or_else(|_| Hsla::from(rgb(0x7c3aed)))
}

impl Palette {
    pub fn accent(&self) -> Hsla {
        hex(&self.accent)
    }
    pub fn stop(&self, i: usize) -> Hsla {
        hex(&self.gradient[i.min(2)])
    }
    pub fn surface(&self) -> Hsla {
        hex(&self.surface)
    }

    /// The theme as text to share: its colors, then its words
    /// (`Anyamp theme: #7C3AED, …, 30%, soft, glow`). The background image
    /// stays on this device.
    pub fn code(&self) -> String {
        let colors = [&self.accent, &self.gradient[0], &self.gradient[1], &self.gradient[2], &self.surface]
            .map(|c| hex(c).to_hex().to_uppercase());
        format!(
            "Anyamp theme: {}, {}%, {}, {}",
            colors.join(", "),
            (self.tint * 100.0).round() as u32,
            self.corners.name(),
            if self.glow { "glow" } else { "flat" }
        )
    }

    /// A theme read from [`Palette::code`]'s text (or any text with five hex
    /// colors in that order; the words are optional).
    pub fn from_code(code: &str) -> Option<Palette> {
        let words: Vec<String> = code
            .split(|c: char| c == ',' || c == ';' || c == ':' || c.is_whitespace())
            .filter(|w| !w.is_empty())
            .map(|w| w.to_lowercase())
            .collect();
        let colors: Vec<String> = words
            .iter()
            .filter_map(|w| {
                let digits = w.strip_prefix('#').unwrap_or(w);
                (digits.len() == 6 && digits.chars().all(|c| c.is_ascii_hexdigit())).then(|| format!("#{digits}"))
            })
            .collect();
        let [accent, from, via, to, surface] = <[String; 5]>::try_from(colors.get(..5)?.to_vec()).ok()?;
        let has = |w: &str| words.iter().any(|x| x == w);
        Some(Palette {
            accent,
            gradient: [from, via, to],
            surface,
            tint: words
                .iter()
                .find_map(|w| w.strip_suffix('%')?.parse::<f32>().ok().map(|n| (n / 100.0).clamp(0.0, 1.0)))
                .or_else(|| TINT_WORDS.iter().find(|(name, _)| has(name)).map(|(_, a)| *a))
                .unwrap_or(0.3),
            corners: Corners::ALL.into_iter().find(|c| has(c.name())).unwrap_or_default(),
            glow: has("glow"),
            backdrop: None,
        })
    }

    /// A random theme that holds together: a hue and its neighbors (or a
    /// sweep a third of the wheel wide), saturated enough to be a choice.
    pub fn surprise() -> Palette {
        let mut bytes = [0u8; 8];
        let _ = getrandom::getrandom(&mut bytes);
        let r = |i: usize| bytes[i] as f32 / 255.0;
        let hue = r(0);
        let (a, b) = if r(1) < 0.5 { (-0.09, 0.09) } else { (0.12, 0.26) };
        let s = 0.62 + r(2) * 0.3;
        let l = 0.5 + r(3) * 0.1;
        let at = |turn: f32| hsla((hue + turn).rem_euclid(1.0), s, l, 1.0).to_hex();
        Palette {
            accent: at(0.0),
            gradient: [at(a), at(0.0), at(b)],
            surface: if r(4) < 0.8 { at(0.0) } else { at(0.5) },
            tint: 0.15 + r(5) * 0.45,
            corners: Corners::ALL[(bytes[6] % 3) as usize],
            glow: bytes[7] % 2 == 0,
            backdrop: None,
        }
    }
}

/// A theme that ships with the app.
pub struct Preset {
    pub id: &'static str,
    pub name: &'static str,
    accent: &'static str,
    gradient: [&'static str; 3],
    surface: &'static str,
    tint: f32,
    corners: Corners,
    glow: bool,
}

impl Preset {
    pub fn palette(&self) -> Palette {
        Palette {
            accent: self.accent.into(),
            gradient: self.gradient.map(Into::into),
            surface: self.surface.into(),
            tint: self.tint,
            corners: self.corners,
            glow: self.glow,
            backdrop: None,
        }
    }
    /// Its line in the theme picker (`themes.blurb.<id>`).
    pub fn blurb(&self) -> String {
        t!(&format!("themes.blurb.{}", self.id))
    }
}

pub const PRESETS: [Preset; 9] = [
    Preset {
        id: DEFAULT,
        name: "Anyamp",
        accent: "#7c3aed",
        gradient: ["#7c3aed", "#c026d3", "#f43f5e"],
        surface: "#7c3aed",
        tint: 0.3,
        corners: Corners::Soft,
        glow: false,
    },
    Preset {
        id: "heavy-metal",
        name: "Heavy Metal",
        accent: "#ff0000",
        gradient: ["#ff0000", "#bd1313", "#140000"],
        // Black, all the way: black and red in light and in dark.
        surface: "#000000",
        tint: 1.0,
        corners: Corners::Sharp,
        glow: true,
    },
    Preset {
        id: "frutiger-aero",
        name: "Frutiger Aero",
        accent: "#0284c7",
        gradient: ["#06b6d4", "#38bdf8", "#4ade80"],
        surface: "#0ea5e9",
        tint: 0.4,
        corners: Corners::Round,
        glow: true,
    },
    Preset {
        id: "synthwave",
        name: "Synthwave",
        accent: "#ec4899",
        gradient: ["#f72585", "#7209b7", "#4cc9f0"],
        surface: "#6d28d9",
        tint: 0.55,
        corners: Corners::Soft,
        glow: true,
    },
    Preset {
        id: "late-night-jazz",
        name: "Late Night Jazz",
        accent: "#d4a017",
        gradient: ["#b45309", "#d4a017", "#fde68a"],
        surface: "#1e3a8a",
        tint: 0.4,
        corners: Corners::Soft,
        glow: false,
    },
    Preset {
        id: "vinyl-cafe",
        name: "Vinyl Café",
        accent: "#b45309",
        gradient: ["#78350f", "#c2410c", "#f59e0b"],
        surface: "#a16207",
        tint: 0.3,
        corners: Corners::Soft,
        glow: false,
    },
    Preset {
        id: "evergreen",
        name: "Evergreen",
        accent: "#059669",
        gradient: ["#065f46", "#10b981", "#a3e635"],
        surface: "#047857",
        tint: 0.3,
        corners: Corners::Soft,
        glow: false,
    },
    Preset {
        id: "bubblegum",
        name: "Bubblegum",
        accent: "#db2777",
        gradient: ["#f472b6", "#c084fc", "#67e8f9"],
        surface: "#ec4899",
        tint: 0.4,
        corners: Corners::Round,
        glow: true,
    },
    Preset {
        id: "studio",
        name: "Studio",
        accent: "#27272a",
        gradient: ["#18181b", "#52525b", "#a1a1aa"],
        surface: "#71717a",
        tint: 0.0,
        corners: Corners::Sharp,
        glow: false,
    },
];

pub fn preset(id: &str) -> Option<&'static Preset> {
    PRESETS.iter().find(|p| p.id == id)
}

/// The palette a theme id stands for (`custom`: the user's).
pub fn palette_of(id: &str, custom: Option<&Palette>, saved: &[Saved]) -> Palette {
    if let Some(theme) = saved.iter().find(|t| t.id == id) {
        return theme.palette.clone();
    }
    match (id, custom) {
        (CUSTOM, Some(custom)) => custom.clone(),
        _ => preset(id).unwrap_or(&PRESETS[0]).palette(),
    }
}

/// A theme the user saved, listed with the presets.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Saved {
    /// `saved-` and random hex: never a preset's id, nor `custom`.
    pub id: String,
    pub name: String,
    pub palette: Palette,
}

impl Saved {
    pub fn new(name: String, palette: Palette) -> Saved {
        let mut bytes = [0u8; 6];
        let _ = getrandom::getrandom(&mut bytes);
        let id = format!("saved-{}", bytes.iter().map(|b| format!("{b:02x}")).collect::<String>());
        Saved { id, name, palette }
    }
}

/// A theme's tokens, light and dark: the colors it sets over `theme.json`,
/// and its radii.
#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    colors: BTreeMap<&'static str, AdaptiveColor>,
    pub radii: [f32; 4],
    pub glow: bool,
    /// The picture behind it, if any (not a token: [`crate::backdrops`]
    /// draws it).
    pub backdrop: Option<Backdrop>,
}

impl Look {
    /// The color `name` (one of the theme's; `theme.json`'s for the rest).
    pub fn color(&self, name: &str) -> AdaptiveColor {
        self.colors
            .get(name)
            .copied()
            .or_else(|| base().color(name))
            .unwrap_or(AdaptiveColor::TRANSPARENT)
    }
}

thread_local! {
    static BASE: RefCell<Option<Arc<BaseTheme>>> = const { RefCell::new(None) };
}

/// `theme.json`, read once.
fn base() -> Arc<BaseTheme> {
    BASE.with_borrow_mut(|b| {
        b.get_or_insert_with(|| {
            Arc::new(BaseTheme::from_json(include_str!("../theme.json")).expect("theme.json parses"))
        })
        .clone()
    })
}

/// The look of theme `id`: `theme.json` itself for the default, the
/// palette's derivation for the rest.
pub fn look(id: &str, custom: Option<&Palette>, saved: &[Saved]) -> Look {
    if id == DEFAULT {
        let p = palette_of(DEFAULT, None, &[]);
        return Look { colors: BTreeMap::new(), radii: p.corners.radii(), glow: p.glow, backdrop: None };
    }
    derive(&palette_of(id, custom, saved))
}

/// The tokens a look draws the app with.
pub fn tokens_of(look: &Look) -> nsh_core::element::Tokens {
    let mut theme = (*base()).clone();
    for (name, color) in &look.colors {
        theme.set_color(name, *color);
    }
    let [radius, sm, lg, xl] = look.radii;
    theme.set_number("radius", radius);
    theme.set_number("radius-sm", sm);
    theme.set_number("radius-lg", lg);
    theme.set_number("radius-xl", xl);
    theme.set_number("glow", if look.glow { 1.0 } else { 0.0 });
    theme.into()
}

/// Draws the app with theme `id`.
pub fn apply(id: &str, custom: Option<&Palette>, saved: &[Saved]) {
    set_tokens(tokens_of(&look(id, custom, saved)));
}

fn tone(h: f32, s: f32, l: f32) -> Hsla {
    hsla(h, s.clamp(0.0, 1.0), l.clamp(0.0, 1.0), 1.0)
}

fn white() -> Hsla {
    Hsla::from(rgb(0xffffff))
}

fn black() -> Hsla {
    Hsla::from(rgb(0x000000))
}

/// Whether text on `bg` reads better light than dark.
fn is_dark(bg: Hsla) -> bool {
    bg.contrast_ratio(white()) > bg.contrast_ratio(black())
}

/// The best contrast anything can have on `bg`.
fn best_contrast(bg: Hsla) -> f32 {
    bg.contrast_ratio(white()).max(bg.contrast_ratio(black()))
}

/// What reads on `bg`: white, or `ink` (a near-black).
fn on(bg: Hsla, ink: Hsla) -> Hsla {
    if bg.contrast_ratio(white()) >= bg.contrast_ratio(ink) { white() } else { ink }
}

/// `c`, its lightness moved away from `bg` until it has `ratio` against it
/// (or as much as `bg` allows).
fn readable(mut c: Hsla, bg: Hsla, ratio: f32) -> Hsla {
    // Mid backgrounds cannot reach every ratio: then as near as they allow.
    let ratio = ratio.min(best_contrast(bg) - 0.05);
    let step = if is_dark(bg) { 0.02 } else { -0.02 };
    for _ in 0..60 {
        if c.contrast_ratio(bg) >= ratio {
            break;
        }
        c = c.lightness((c.l + step).clamp(0.0, 1.0));
    }
    c
}

/// How much of the surface color a tint puts in the background: slow at
/// first, so low tints stay quiet, and all of it at the end.
fn weight(tint: f32) -> f32 {
    tint.clamp(0.0, 1.0).powf(1.6)
}

/// One appearance's surfaces and their text, drawn from its background.
struct Surfaces {
    bg: Hsla,
    card: Hsla,
    popover: Hsla,
    secondary: Hsla,
    muted: Hsla,
    border: Hsla,
    input: Hsla,
    sidebar: Hsla,
    sidebar_accent: Hsla,
    sidebar_border: Hsla,
    player: Hsla,
    fg: Hsla,
    secondary_fg: Hsla,
    muted_fg: Hsla,
    sidebar_fg: Hsla,
}

fn surfaces(bg: Hsla) -> Surfaces {
    let dark = is_dark(bg);
    // Lighter by `x`; deeper (away from the text) by `x`.
    let lift = |x: f32| bg.lightness((bg.l + x).clamp(0.0, 1.0));
    let deep = |x: f32| bg.lightness((bg.l + if dark { x } else { -x }).clamp(0.0, 1.0));
    let ink = if dark { tone(bg.h, bg.s * 0.4, 0.96) } else { tone(bg.h, bg.s * 0.4, 0.1) };
    let fg = readable(ink, bg, 7.0);
    let sidebar = if dark { lift(0.017) } else { deep(0.022) };
    let muted_target = (fg.contrast_ratio(bg) * 0.75).min(4.8);
    Surfaces {
        bg,
        card: lift(if dark { 0.03 } else { 0.023 }),
        popover: lift(if dark { 0.05 } else { 0.023 }),
        secondary: deep(if dark { 0.065 } else { 0.032 }),
        muted: deep(if dark { 0.06 } else { 0.032 }),
        border: deep(if dark { 0.11 } else { 0.072 }),
        input: deep(if dark { 0.145 } else { 0.1 }),
        sidebar,
        sidebar_accent: deep(if dark { 0.07 } else { 0.057 }),
        sidebar_border: deep(if dark { 0.085 } else { 0.072 }),
        player: lift(if dark { 0.025 } else { 0.023 }),
        fg,
        secondary_fg: fg.mix_oklab(bg, 0.85),
        muted_fg: readable(fg.mix_oklab(bg, 0.55), bg, muted_target),
        sidebar_fg: fg.mix_oklab(sidebar, 0.82),
    }
}

/// Every color of a palette's theme, for light and for dark.
pub fn derive(p: &Palette) -> Look {
    let surface = p.surface();
    let w = weight(p.tint);
    let light = surfaces(surface.mix_oklab(tone(0.0, 0.0, 0.972), w));
    let dark = surfaces(surface.mix_oklab(tone(0.0, 0.0, 0.045), w));
    let accent = p.accent();
    let stops = [p.stop(0), p.stop(1), p.stop(2)];
    let gray = accent.s < 0.12;

    // The accent as it is on light; lifted on dark, as accents are.
    let l_primary = readable(accent, light.bg, 3.2);
    let lifted = if is_dark(dark.bg) {
        accent.saturation(accent.s * 0.92).lightness(accent.l.max(if gray { 0.9 } else { 0.7 }))
    } else {
        accent
    };
    let d_primary = readable(lifted, dark.bg, if is_dark(dark.bg) { 6.0 } else { 3.2 });
    let ink = |c: Hsla| tone(c.h, c.s * 0.5, 0.09);
    let l_primary_fg = on(l_primary, ink(l_primary));
    let d_primary_fg = on(d_primary, ink(d_primary));
    let l_accent = l_primary.mix_oklab(light.bg, 0.14);
    let d_accent = d_primary.mix_oklab(dark.card, 0.17);
    let l_brand = stops;
    let d_brand = stops.map(|c| c.lightness((c.l + 0.05).min(0.8).max(c.l)));
    let brand_fg = |b: [Hsla; 3]| {
        let mid = b[1].mix_oklab(b[0], 0.5);
        on(mid, ink(mid))
    };

    let both = |light: Hsla, dark: Hsla| AdaptiveColor::new(light, dark);
    let mut c = BTreeMap::new();
    let mut set = |name: &'static str, color: AdaptiveColor| {
        c.insert(name, color);
    };
    let (l, d) = (&light, &dark);
    set("background", both(l.bg, d.bg));
    set("foreground", both(l.fg, d.fg));
    set("card", both(l.card, d.card));
    set("card-foreground", both(readable(l.fg, l.card, 7.0), readable(d.fg, d.card, 7.0)));
    set("popover", both(l.popover, d.popover));
    set("popover-foreground", both(readable(l.fg, l.popover, 7.0), readable(d.fg, d.popover, 7.0)));
    set("primary", both(l_primary, d_primary));
    set("primary-foreground", both(l_primary_fg, d_primary_fg));
    set("secondary", both(l.secondary, d.secondary));
    set("secondary-foreground", both(l.secondary_fg, d.secondary_fg));
    set("muted", both(l.muted, d.muted));
    set("muted-foreground", both(l.muted_fg, d.muted_fg));
    set("accent", both(l_accent, d_accent));
    set("accent-foreground", both(readable(l_primary, l_accent, 4.5), readable(d_primary, d_accent, 4.5)));
    set("border", both(l.border, d.border));
    set("input", both(l.input, d.input));
    set("ring", both(l_primary, d_primary));
    set("chart-1", both(l_primary, d_primary));
    set("chart-2", both(l_brand[1], d_brand[1]));
    set("sidebar", both(l.sidebar, d.sidebar));
    set("sidebar-foreground", both(l.sidebar_fg, d.sidebar_fg));
    set("sidebar-primary", both(l_primary, d_primary));
    set("sidebar-primary-foreground", both(l_primary_fg, d_primary_fg));
    set("sidebar-accent", both(l.sidebar_accent, d.sidebar_accent));
    set("sidebar-accent-foreground", both(l.fg, d.fg));
    set("sidebar-border", both(l.sidebar_border, d.sidebar_border));
    set("sidebar-ring", both(l_primary, d_primary));
    set("brand-from", both(l_brand[0], d_brand[0]));
    set("brand-via", both(l_brand[1], d_brand[1]));
    set("brand-to", both(l_brand[2], d_brand[2]));
    set("brand-foreground", both(brand_fg(l_brand), brand_fg(d_brand)));
    set("glow", both(l_brand[0].lightness(l_brand[0].l.max(0.7)), d_brand[0]));
    set("player", both(l.player, d.player));
    set("player-foreground", both(readable(l.fg, l.player, 7.0), readable(d.fg, d.player, 7.0)));
    set("hover", both(l.fg.opacity(0.06), d.fg.opacity(0.07)));
    set("pressed", both(l.fg.opacity(0.11), d.fg.opacity(0.12)));
    set("scrim", both(tone(l.bg.h, l.bg.s * 0.3, 0.04).opacity(0.4), black().opacity(0.65)));
    set("local", both(l_primary, d_primary));
    // Danger stays red, but readable on what the theme made of popovers.
    let danger = base().color("destructive").unwrap_or(AdaptiveColor::rgb(0xe11d48, 0xfb7185));
    set("destructive", both(readable(danger.light, l.popover, 4.5), readable(danger.dark, d.popover, 4.5)));
    Look { colors: c, radii: p.corners.radii(), glow: p.glow, backdrop: p.backdrop.clone() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_reads_back_as_its_palette() {
        for preset in &PRESETS {
            let palette = preset.palette();
            assert_eq!(Palette::from_code(&palette.code()).map(|p| p.code()), Some(palette.code()));
        }
        assert_eq!(Palette::from_code("nothing here"), None);
    }

    fn check(p: &Palette, fg_ratio: f32) {
        let look = derive(p);
        for (fg, bg, ratio) in [
            ("foreground", "background", fg_ratio),
            ("card-foreground", "card", fg_ratio),
            ("muted-foreground", "background", 3.0),
            ("primary", "background", 3.0),
            ("primary-foreground", "primary", 3.0),
            ("accent-foreground", "accent", 3.0),
        ] {
            let (f, b) = (look.color(fg), look.color(bg));
            assert!(f.light.contrast_ratio(b.light) >= ratio, "{} light {fg} on {bg}", p.code());
            assert!(f.dark.contrast_ratio(b.dark) >= ratio, "{} dark {fg} on {bg}", p.code());
        }
    }

    #[test]
    fn every_theme_keeps_its_text_readable() {
        for p in PRESETS.iter().map(Preset::palette) {
            check(&p, 7.0);
        }
        for p in (0..60).map(|_| Palette::surprise()) {
            check(&p, 4.5);
        }
    }

    #[test]
    fn any_surface_color_at_any_tint_stays_readable() {
        for hue in 0..12 {
            for (s, l) in [(0.0, 0.5), (1.0, 0.5), (0.6, 0.25), (0.6, 0.8), (1.0, 0.95)] {
                for tint in [0.0, 0.25, 0.5, 0.75, 1.0] {
                    let mut p = Palette::default();
                    p.surface = hsla(hue as f32 / 12.0, s, l, 1.0).to_hex();
                    p.accent = hsla((hue as f32 / 12.0 + 0.3).rem_euclid(1.0), 0.8, 0.5, 1.0).to_hex();
                    p.tint = tint;
                    check(&p, 4.5);
                }
            }
        }
    }

    #[test]
    fn a_full_tint_is_the_surface_color() {
        let mut p = Palette::default();
        p.surface = "#ff0000".into();
        p.tint = 1.0;
        let bg = derive(&p).color("background");
        assert_eq!(bg.light.to_hex().to_lowercase(), "#ff0000");
        assert_eq!(bg.dark.to_hex().to_lowercase(), "#ff0000");
    }

    #[test]
    fn older_tint_words_still_read() {
        let p: Palette = serde_json::from_str(r##"{"tint":"rich"}"##).unwrap();
        assert_eq!(p.tint, 0.7);
        let p = Palette::from_code("Anyamp theme: #111111, #222222, #333333, #444444, #555555, 80%, round").unwrap();
        assert_eq!(p.tint, 0.8);
    }

    #[test]
    fn a_background_image_stays_out_of_the_shared_text() {
        let mut p = Palette::default();
        p.backdrop = Some(Backdrop { image: "a1b2.png".into(), opacity: 0.5 });
        let code = p.code();
        assert!(!code.contains("a1b2"), "{code}");
        let read = Palette::from_code(&code).unwrap();
        assert_eq!(read.backdrop, None);
        assert_eq!(Palette { backdrop: None, ..p.clone() }, read);
        // Kept themes still carry it; older ones, with none, still read.
        let kept: Palette = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
        assert_eq!(kept.backdrop, p.backdrop);
        let older: Palette = serde_json::from_str(r##"{"accent":"#ff0000"}"##).unwrap();
        assert_eq!(older.backdrop, None);
    }
}
