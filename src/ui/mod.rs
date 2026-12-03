//! The app's own component library over `nsh_base`: tokens, motion, icons
//! and styled controls. Pages compose these and never style controls.

pub mod button;
pub mod controls;
pub mod dialog;
pub mod icons;
pub mod motion;
pub mod root;
pub mod slider;
pub mod steady;
pub mod toast;
pub mod tokens;

/// `key` for a count: `<key>_one` when it is 1, `<key>` otherwise, with
/// `%{count}` filled in.
pub fn counted(key: &str, count: usize) -> String {
    if count == 1 {
        nsh_core::t!(&format!("{key}_one"), count = count)
    } else {
        nsh_core::t!(key, count = count)
    }
}
