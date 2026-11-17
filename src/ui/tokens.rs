//! The app's semantic colors, read from the theme (`theme.json`): one
//! function per role, so nothing outside `ui` names a theme field or a
//! custom token. Read them in bindings (`.bg(move || tokens::card())`) so
//! they follow light and dark.

use nsh_base::theme;
use nsh_core::prelude::*;

fn custom(name: &str, fallback: AdaptiveColor) -> AdaptiveColor {
    theme().color(name).unwrap_or(fallback)
}

pub fn background() -> AdaptiveColor {
    theme().background
}
pub fn foreground() -> AdaptiveColor {
    theme().foreground
}
pub fn card() -> AdaptiveColor {
    theme().card
}
pub fn popover() -> AdaptiveColor {
    theme().popover
}
pub fn muted() -> AdaptiveColor {
    theme().muted
}
pub fn muted_foreground() -> AdaptiveColor {
    theme().muted_foreground
}
pub fn secondary() -> AdaptiveColor {
    theme().secondary
}
pub fn accent() -> AdaptiveColor {
    theme().accent
}
pub fn accent_foreground() -> AdaptiveColor {
    theme().accent_foreground
}
pub fn primary() -> AdaptiveColor {
    theme().primary
}
pub fn primary_foreground() -> AdaptiveColor {
    theme().primary_foreground
}
pub fn border() -> AdaptiveColor {
    theme().border
}
pub fn input() -> AdaptiveColor {
    theme().input
}
pub fn ring() -> AdaptiveColor {
    theme().ring
}
pub fn destructive() -> AdaptiveColor {
    theme().destructive
}
pub fn sidebar() -> AdaptiveColor {
    custom("sidebar", theme().card)
}
pub fn brand_from() -> AdaptiveColor {
    custom("brand-from", theme().primary)
}
pub fn brand_via() -> AdaptiveColor {
    custom("brand-via", theme().primary)
}
pub fn brand_to() -> AdaptiveColor {
    custom("brand-to", theme().primary)
}
pub fn brand_foreground() -> AdaptiveColor {
    custom("brand-foreground", theme().primary_foreground)
}
pub fn glow() -> AdaptiveColor {
    custom("glow", theme().primary)
}
pub fn player() -> AdaptiveColor {
    custom("player", theme().card)
}
pub fn hover() -> AdaptiveColor {
    custom("hover", theme().accent)
}
pub fn pressed() -> AdaptiveColor {
    custom("pressed", theme().accent)
}
pub fn scrim() -> AdaptiveColor {
    custom("scrim", theme().background)
}
pub fn success() -> AdaptiveColor {
    custom("success", theme().primary)
}
pub fn warning() -> AdaptiveColor {
    custom("warning", theme().primary)
}
/// A source's brand color, by its token name (`spotify`, `youtube`, `local`).
pub fn source(token: &str) -> AdaptiveColor {
    custom(token, theme().primary)
}

/// Radii of the app's shapes.
pub fn radius() -> Points {
    theme().radius
}
pub fn radius_sm() -> Points {
    px(theme().number("radius-sm").unwrap_or(8.0))
}
pub fn radius_lg() -> Points {
    px(theme().number("radius-lg").unwrap_or(18.0))
}
pub fn radius_xl() -> Points {
    px(theme().number("radius-xl").unwrap_or(24.0))
}

/// Whether the theme washes the top of the pages with its glow.
pub fn glow_on() -> bool {
    theme().number("glow").is_some_and(|g| g > 0.5)
}
