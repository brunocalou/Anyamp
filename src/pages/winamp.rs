//! The Winamp player: the classic main window, equalizer and playlist
//! editor, drawn entirely by the active skin, docked one under the other as
//! Winamp lays them out. On the desktops it is a window of its own with no
//! system frame (the skin is the frame, shaped by its `region.txt`, and its
//! title bars move the window); on the web, where an app opens no windows,
//! it floats over the page. Every control of a classic skin works: the
//! transport, position, volume, balance, shuffle and repeat, the clutterbar
//! (options, always on top, file info, double size, visualization), the
//! time (elapsed or remaining), the visualizer (spectrum, oscilloscope),
//! window shade on each window, the equalizer (on, auto, presets, preamp,
//! ten bands, its graph), and the playlist editor's list, selection,
//! scrolling, resizing and its add, remove, select, misc and list menus.

use std::{cell::Cell, collections::BTreeSet, rc::Rc, time::Duration};

use nsh_core::{element::ImageSrc, prelude::*};

use crate::{
    audio::dsp,
    library,
    model::format_time,
    player::{self, SortBy, Status},
    settings::{self, PlayerMode, Repeat, Vis, WinampOptions},
    shell,
    skins::{self, Skin},
    ui::{
        button::{Size, Variant, button},
        icons::Icon,
        motion,
        steady::steady_image,
        toast, tokens,
    },
};

/// Sizes in skin pixels.
const W: f32 = 275.0;
const MAIN_H: f32 = 116.0;
const SHADE_H: f32 = 14.0;
const PL_MIN_H: f32 = 116.0;
const ROW_H: f32 = 13.0;

type SpriteFn = Rc<dyn Fn() -> Option<ImageSrc>>;

// --- Moving, options, menus -------------------------------------------------

/// How the skin's title bars move the player.
#[derive(Clone, Copy)]
enum Mover {
    /// They move the player's own window (the desktops).
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    Window,
    /// They drag the player over the page (the web).
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    Pan(AnimatedValue, AnimatedValue),
}

impl Mover {
    fn apply(self, v: View) -> View {
        match self {
            Mover::Window => v.window_drag(true),
            Mover::Pan(x, y) => v.pan_values(Some(&x), Some(&y)).cursor(Cursor::Grab),
        }
    }
}

/// Back to the modern player, in the app's window (shown if it was hidden).
fn to_modern() {
    settings::update(|st| st.player_mode = PlayerMode::Modern);
    crate::windows::show_main();
}

/// The Winamp player's close (its button, ⌘W): the modern player takes
/// over in the app's window, shown if it was hidden. Quitting is ⌘Q's.
pub(crate) fn close_player() {
    to_modern();
}

fn opts<R>(f: impl FnOnce(&WinampOptions) -> R) -> R {
    settings::get(|s| f(&s.winamp))
}

fn set_opts(f: impl FnOnce(&mut WinampOptions)) {
    settings::update(|s| f(&mut s.winamp));
}

/// An item of a menu the player shows.
struct Item {
    label: String,
    checked: bool,
    action: Rc<dyn Fn()>,
}

fn item(label: impl Into<String>, checked: bool, action: impl Fn() + 'static) -> Item {
    Item { label: label.into(), checked, action: Rc::new(action) }
}

type MenuState = Option<Vec<(String, bool, Rc<dyn Fn()>)>>;

thread_local! {
    /// The web's menu over the player (the desktops show the system's).
    static MENU: Cell<Option<Signal<MenuState>>> = const { Cell::new(None) };
}

/// Shows `items` as a menu: the system's on the desktops, as Winamp's were.
fn show_menu(items: Vec<Item>) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        use nsh_core::element::desktop::{MenuItem, popup_menu};
        let menu = items
            .into_iter()
            .map(|i| {
                let action = i.action.clone();
                MenuItem::new(i.label).checked(i.checked).on_select(move || action())
            })
            .collect();
        crate::ui::root::run(|| {
            let _ = popup_menu(menu);
        });
    }
    #[cfg(target_arch = "wasm32")]
    if let Some(menu) = MENU.with(|m| m.get()) {
        menu.set(Some(items.into_iter().map(|i| (i.label, i.checked, i.action)).collect()));
    }
}

/// The web's menu: a list over the player; a press outside closes it.
fn menu_layer() -> impl IntoElement {
    let menu = signal_with(None::<Vec<(String, bool, Rc<dyn Fn()>)>>, SignalEquals::Never);
    MENU.with(|m| m.set(Some(menu)));
    dynamic(move || {
        let Some(items) = menu.with(|m| m.clone()) else { return view().into_element() };
        untracked(move || {
            view()
                .absolute()
                .inset_0()
                .window_drag(false)
                .on_press(move || menu.set(None))
                .child(
                    view()
                        .absolute()
                        .left(px(24.0))
                        .top(px(24.0))
                        .min_w(px(200.0))
                        .p_1()
                        .rounded(px(8.0))
                        .bg(move || tokens::popover())
                        .border_1()
                        .border_color(move || tokens::border())
                        .shadow_xl()
                        .bind_motion(&motion::entering(motion::grow(0.96, motion::FAST, 0.0)))
                        .children(items.into_iter().map(move |(label, checked, action)| {
                            nsh_base::button()
                                .flex_row()
                                .items_center()
                                .gap_2()
                                .px_2()
                                .h(px(26.0))
                                .rounded(px(5.0))
                                .hover(|s| s.bg(move || tokens::hover()))
                                .on_press(move || {
                                    let action = action.clone();
                                    crate::ui::root::run(move || action());
                                    menu.set(None);
                                })
                                .child(text(if checked { "✓" } else { "" }).w(px(12.0)).text_size(px(12.0)))
                                .child(text(label).text_size(px(13.0)).text_color(move || tokens::foreground()))
                        })),
                )
                .into_element()
        })
    })
}

// --- Sprites and controls ------------------------------------------------------

/// A sprite at skin position (`x`, `y`), `w` × `h` skin pixels.
fn sprite(src: Option<ImageSrc>, s: f32, x: f32, y: f32, w: f32, h: f32) -> View {
    let v = view().absolute().left(px(x * s)).top(px(y * s)).w(px(w * s)).h(px(h * s));
    match src {
        Some(src) => v.child(image(src).size_full()),
        None => v,
    }
}

/// A sprite whose image follows a signal (a state, a frame), with no blink
/// as it changes.
fn sprite_bound(src: impl Fn() -> Option<ImageSrc> + 'static, s: f32, x: f32, y: f32, w: f32, h: f32) -> View {
    steady_image(move || src().unwrap_or_else(|| ImageSrc::from("")))
        .absolute()
        .left(px(x * s))
        .top(px(y * s))
        .w(px(w * s))
        .h(px(h * s))
}

/// A pressable area of the skin: its `up` sprite, and its `down` sprite
/// while pressed (`None` where the background draws it).
#[allow(clippy::too_many_arguments)]
fn skin_button(
    skin: &Skin,
    up: Option<&str>,
    down: Option<&str>,
    s: f32,
    (x, y, w, h): (f32, f32, f32, f32),
    label: String,
    on_press: impl Fn() + 'static,
) -> View {
    let button = nsh_base::button()
        .absolute()
        .inset_0()
        .group()
        .accessibility_label(label)
        .on_press(move || on_press())
        .child(up.and_then(|n| skin.sprite(n)).map(|src| image(src).absolute().inset_0()))
        .child(down.and_then(|n| skin.sprite(n)).map(|src| {
            image(src).absolute().inset_0().opacity(0.0).group_active(|st| st.opacity(1.0))
        }));
    // No part of a title bar's drag region.
    view().absolute().left(px(x * s)).top(px(y * s)).w(px(w * s)).h(px(h * s)).window_drag(false).child(button)
}

/// A two-state button: four sprites (off, off pressed, on, on pressed).
#[allow(clippy::too_many_arguments)]
fn skin_toggle(
    skin: Rc<Skin>,
    (off, off_p, on_n, on_p): (&'static str, &'static str, &'static str, &'static str),
    on: impl Fn() -> bool + Copy + 'static,
    s: f32,
    (x, y, w, h): (f32, f32, f32, f32),
    label: String,
    on_press: impl Fn() + 'static,
) -> View {
    let up = {
        let skin = skin.clone();
        move || skin.sprite(if on() { on_n } else { off })
    };
    let down = move || skin.sprite(if on() { on_p } else { off_p });
    let button = nsh_base::button()
        .absolute()
        .inset_0()
        .group()
        .selected(on)
        .accessibility_label(label)
        .on_press(move || on_press())
        .child(steady_image(move || up().unwrap_or_else(|| ImageSrc::from(""))).absolute().inset_0())
        .child(
            steady_image(move || down().unwrap_or_else(|| ImageSrc::from("")))
                .absolute()
                .inset_0()
                .opacity(0.0)
                .group_active(|st| st.opacity(1.0)),
        );
    view().absolute().left(px(x * s)).top(px(y * s)).w(px(w * s)).h(px(h * s)).window_drag(false).child(button)
}

/// Which way a slider moves.
#[derive(Clone, Copy, PartialEq)]
enum Axis {
    X,
    Y,
}

/// A slider of the skin: press to jump, drag the thumb (natively: the pan
/// moves an animated value); `value` 0..1 along `axis` (0 at the left, or
/// at the top), committed on release.
#[allow(clippy::too_many_arguments)]
fn skin_slider(
    thumb: SpriteFn,
    thumb_pressed: Option<ImageSrc>,
    axis: Axis,
    s: f32,
    (x, y, w, h): (f32, f32, f32, f32),
    (tw, th, offset): (f32, f32, f32),
    value: impl Fn() -> f32 + Copy + 'static,
    on_commit: impl Fn(f32) + Copy + 'static,
    label: String,
) -> View {
    let travel = match axis {
        Axis::X => (w - tw) * s,
        Axis::Y => (h - th) * s,
    }
    .max(1.0);
    let pos = animated_value(untracked(value) * travel);
    let dragging = signal(false);
    effect(move || {
        let v = value().clamp(0.0, 1.0);
        if !dragging.get_untracked() {
            pos.set(v * travel);
        }
    });
    let clamped = pos.interpolate(&[0.0, travel], &[0.0, travel]);
    let thumb_view = view()
        .absolute()
        .w(px(tw * s))
        .h(px(th * s))
        .child(steady_image(move || thumb().unwrap_or_else(|| ImageSrc::from(""))).absolute().inset_0())
        .child(thumb_pressed.map(|src| image(src).absolute().inset_0().opacity(0.0).style_when(dragging, |st| st.opacity(1.0))));
    let thumb_view = match axis {
        Axis::X => thumb_view.left(px(0.0)).top(px(offset * s)).bind_translate_x(&clamped),
        Axis::Y => thumb_view.top(px(0.0)).left(px(offset * s)).bind_translate_y(&clamped),
    };
    let v = view()
        .absolute()
        .left(px(x * s))
        .top(px(y * s))
        .w(px(w * s))
        .h(px(h * s))
        .window_drag(false)
        .role(AccessibilityRole::Adjustable)
        .label(label)
        .on_press(move |e: &PressEvent| {
            let at = match axis {
                Axis::X => e.position.x.0 - tw * s / 2.0,
                Axis::Y => e.position.y.0 - th * s / 2.0,
            };
            on_commit((at / travel).clamp(0.0, 1.0));
        })
        .on_pan_start(move |_: &PanEvent| dragging.set(true))
        .on_pan_end(move |e: &PanEvent| {
            let end = match axis {
                Axis::X => e.value_x,
                Axis::Y => e.value_y,
            };
            let v = (end.unwrap_or(0.0) / travel).clamp(0.0, 1.0);
            pos.set(v * travel);
            dragging.set(false);
            on_commit(v);
        })
        .child(thumb_view);
    match axis {
        Axis::X => v.pan_values(Some(&pos), None),
        Axis::Y => v.pan_values(None, Some(&pos)),
    }
}

/// Text in the skin's font, clipped to `w` skin pixels.
fn skin_text(skin: Rc<Skin>, s: f32, (x, y, w): (f32, f32, f32), value: impl Fn() -> String + 'static) -> View {
    let value = computed(value);
    // The line drawn and its width; one view follows it (no blink as the
    // time ticks).
    let line = computed(move || {
        let text = value.get();
        if text.is_empty() { None } else { skin.text(&text) }
    });
    view()
        .absolute()
        .left(px(x * s))
        .top(px(y * s))
        .w(px(w * s))
        .h(px(6.0 * s))
        .overflow_hidden()
        .child(
            steady_image(move || line.get().map_or_else(|| ImageSrc::from(""), |(src, _)| src))
                .w(move || px(line.with(|l| l.as_ref().map_or(0.0, |(_, width)| *width)) * s))
                .h(px(6.0 * s))
                .opacity(move || if line.with(Option::is_some) { 1.0_f32 } else { 0.0 }),
        )
}

/// A pressable area the skin's background draws.
fn hit_area(s: f32, (x, y, w, h): (f32, f32, f32, f32), label: String, on_press: impl Fn() + 'static) -> View {
    view()
        .absolute()
        .left(px(x * s))
        .top(px(y * s))
        .w(px(w * s))
        .h(px(h * s))
        .window_drag(false)
        .role(AccessibilityRole::Button)
        .label(label)
        .on_press(move || on_press())
}

// --- The player -----------------------------------------------------------------

/// The skin's windows, made again when the skin or the scale changes.
fn player(mover: Mover, scale: Memo<f32>, focused: Signal<bool>) -> View {
    view()
        // Skins dropped on the player install too.
        .on_file_drop(|e: &FileDropEvent| crate::ui::root::spawn_task(skins::install_dropped(e.uris.clone())))
        .child(dynamic(move || {
            let skin = skins::active();
            let s = scale.get();
            untracked(move || match skin {
                Some(skin) => {
                    let vis = Visuals::new(skin.clone());
                    view()
                        .child(main_window(skin.clone(), s, mover, focused, vis))
                        .child(when(|| opts(|o| o.show_eq), {
                            let skin = skin.clone();
                            move || eq_window(skin.clone(), s, mover, focused)
                        }))
                        .child(when(|| opts(|o| o.show_playlist), move || playlist_window(skin.clone(), s, mover, focused)))
                        .into_element()
                }
                None => no_skin(mover).into_element(),
            })
        }))
        .child(menu_layer())
}

pub fn winamp() -> impl IntoElement {
    // A modern skin draws its own windows; a classic one, Winamp's.
    let modern = computed(|| skins::active_modern().map(|m| Rc::as_ptr(&m) as usize));
    dynamic(move || {
        let _ = modern.get();
        untracked(|| match skins::active_modern() {
            Some(skin) => crate::pages::modern::player(skin).into_element(),
            None => classic().into_element(),
        })
    })
}

fn classic() -> impl IntoElement {
    #[cfg(not(target_arch = "wasm32"))]
    {
        own_window()
    }
    #[cfg(target_arch = "wasm32")]
    {
        in_page()
    }
}

/// A window of its own: no system frame (the skin draws it), transparent
/// so the skin's shape shows, sized to the docked windows, kept where the
/// user left it, above other windows when "always on top" is on.
#[cfg(not(target_arch = "wasm32"))]
fn own_window() -> impl IntoElement {
    use nsh_core::{
        desktop::{SizeToContent, WindowAttributes, WindowFrameStyle, WindowKind, WindowLevel, WindowPosition},
        element::desktop::{current_window, window as os_window},
    };
    let scale = computed(|| settings::get(|s| s.winamp_scale));
    let on_top = computed(|| opts(|o| o.always_on_top));
    let focused = signal(true);
    os_window()
        .id("winamp")
        .kind(WindowKind::Normal)
        .title(|| match skins::active() {
            Some(skin) => format!("Winamp — {}", skin.name),
            None => "Winamp".to_owned(),
        })
        .attributes(move || {
            let mut a = WindowAttributes::default();
            a.frame = Some(WindowFrameStyle::None);
            a.size_to_content = Some(SizeToContent::Both);
            a.resizable = Some(false);
            a.maximizable = Some(false);
            a.transparent = Some(true);
            a.shadow = Some(true);
            a.level = Some(if on_top.get() { WindowLevel::Floating } else { WindowLevel::Normal });
            a
        })
        .default_position(WindowPosition::Center)
        .restore_bounds(true)
        // Closed by the system (⌘W, the Dock): as its close button.
        .on_open_change(|change| {
            if !change.open {
                close_player();
            }
        })
        .content(move || {
            let this = current_window();
            this.on_focus_change(move |f| focused.set(f));
            crate::windows::track(this.clone());
            // ⌘W closes the player as its close button does (the window has
            // no system frame, so the system's Close does nothing).
            on_key("mod+w", |_| close_player());
            raise_on_request(this);
            player(Mover::Window, scale, focused)
        })
}

thread_local! {
    /// Counts the asks to bring the player's window forward.
    static RAISE: std::cell::Cell<Option<Signal<u64>>> = const { std::cell::Cell::new(None) };
}

fn raise_requests() -> Signal<u64> {
    RAISE.with(|r| match r.get() {
        Some(s) => s,
        None => {
            let s = crate::ui::root::run(|| signal(0_u64));
            r.set(Some(s));
            s
        }
    })
}

/// Brings the Winamp player's window to the front (a skin was just
/// chosen): a classic skin's window stays open as its skin changes, so it
/// would stay behind the app's.
pub fn bring_forward() {
    raise_requests().update(|n| *n += 1);
}

/// Focuses `window` (its content's) each time [`bring_forward`] asks, after
/// the change that asked has drawn.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn raise_on_request(window: nsh_core::element::desktop::WindowRef) {
    let requests = raise_requests();
    let seen = stored(requests.get_untracked());
    effect(move || {
        let n = requests.get();
        if n == seen.get() {
            return;
        }
        seen.replace(n);
        let window = window.clone();
        spawn(async move {
            timer(std::time::Duration::from_millis(60)).await;
            window.focus();
        });
    });
}

/// Over the page, in its corner, dragged by its title bars.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
fn in_page() -> impl IntoElement {
    let x = animated_value(0.0);
    let y = animated_value(0.0);
    // The chosen scale, smaller when the page cannot hold it.
    let scale = computed(|| {
        let chosen = settings::get(|s| s.winamp_scale);
        let size = window();
        let fit = ((size.height.0 - 72.0) / (MAIN_H * 2.0 + PL_MIN_H)).min((size.width.0 - 56.0) / W);
        (chosen.min((fit * 2.0).floor() / 2.0)).max(1.0)
    });
    view()
        .absolute()
        .right(px(28.0))
        .bottom(px(28.0))
        .bind_translate_x(&x)
        .bind_translate_y(&y)
        .bind_motion(&motion::entering(motion::grow(0.92, motion::SLOW, 0.0)))
        .child(player(Mover::Pan(x, y), scale, signal(true)))
}

/// Shown in Winamp mode with no skin installed or chosen.
fn no_skin(mover: Mover) -> impl IntoElement {
    mover
        .apply(
            view()
                .w(px(340.0))
                .p_5()
                .gap_3()
                .rounded(move || tokens::radius_lg())
                .bg(move || tokens::popover())
                .border_1()
                .border_color(move || tokens::border()),
        )
        .child(text(t!("winamp.no_skin_title")).text_size(px(15.0)).font_weight(FontWeight::SEMIBOLD))
        .child(text(t!("winamp.no_skin_body")).text_size(px(13.0)).text_color(move || tokens::muted_foreground()))
        .child(
            view()
                .flex_row()
                .gap_2()
                .window_drag(false)
                .child(button(t!("skins.install"), Some(Icon::Upload), Variant::Brand, Size::Md, || {
                    crate::ui::root::spawn_task(skins::install_dialog());
                }))
                .child(button(t!("player.modern"), None, Variant::Ghost, Size::Md, to_modern)),
        )
}

// --- The visualizer -------------------------------------------------------------

/// The visualizers' frames, drawn about 30 times a second while music
/// plays: the engine's spectrum or waveform, or, for sources the engine
/// does not play (Spotify, YouTube), motion of the bars' own.
#[derive(Clone, Copy)]
struct Visuals {
    big: Signal<Option<ImageSrc>>,
    small: Signal<Option<ImageSrc>>,
}

impl Visuals {
    fn new(skin: Rc<Skin>) -> Self {
        let big = signal_with(None, SignalEquals::Never);
        let small = signal_with(None, SignalEquals::Never);
        let peaks = stored(vec![0.0_f32; 19]);
        let tick = stored(0_u32);
        let draw = Rc::new(move |active: bool| {
            let mode = untracked(|| opts(|o| o.vis));
            let processed = untracked(player::media).processed;
            let n = tick.with(|t| {
                *t = t.wrapping_add(1);
                *t
            });
            let (levels, wave): (Vec<f32>, Vec<f32>) = if !active {
                (vec![0.0; 19], vec![0.0; 76])
            } else if processed {
                (crate::audio::spectrum(19), crate::audio::waveform(76))
            } else {
                let t = n as f32 * 0.21;
                let levels = (0..19)
                    .map(|i| {
                        let f = i as f32;
                        (0.55 + 0.3 * (t * (1.0 + f * 0.13)).sin() + 0.15 * (t * 2.7 + f).sin()) * (1.0 - f / 30.0)
                    })
                    .collect();
                let wave = (0..76).map(|i| (t * 3.0 + i as f32 * 0.35).sin() * 0.6).collect();
                (levels, wave)
            };
            let peak_levels = peaks.with(|p| {
                for (p, l) in p.iter_mut().zip(&levels) {
                    *p = if *l > *p { *l } else { (*p - 0.02).max(0.0) };
                }
                p.clone()
            });
            big.set(Some(skin.vis_frame(mode, &levels, &peak_levels, &wave, 76, 16)));
            small.set(Some(skin.vis_frame(mode, &levels, &[], &wave, 38, 5)));
        });
        draw(false);
        let tick_draw = draw.clone();
        set_interval(Duration::from_millis(33), move || {
            let playing = untracked(player::status) == Status::Playing;
            let off = untracked(|| opts(|o| o.vis)) == Vis::Off;
            // At rest, the peaks fall to the floor, then nothing redraws.
            let resting = peaks.with(|p| p.iter().all(|p| *p <= 0.0));
            if (playing && !off) || !resting {
                tick_draw(playing && !off);
            }
        });
        let mode = computed(|| opts(|o| o.vis));
        effect(move || {
            let _ = mode.get();
            let draw = draw.clone();
            untracked(move || draw(false));
        });
        Self { big, small }
    }
}

/// Spectrum, oscilloscope, off: what a press on the visualizer moves to.
fn next_vis() {
    set_opts(|o| {
        o.vis = match o.vis {
            Vis::Spectrum => Vis::Oscilloscope,
            Vis::Oscilloscope => Vis::Off,
            Vis::Off => Vis::Spectrum,
        }
    });
}

fn vis_menu() {
    let mode = opts(|o| o.vis);
    show_menu(vec![
        item(t!("winamp.vis_spectrum"), mode == Vis::Spectrum, || set_opts(|o| o.vis = Vis::Spectrum)),
        item(t!("winamp.vis_oscilloscope"), mode == Vis::Oscilloscope, || set_opts(|o| o.vis = Vis::Oscilloscope)),
        item(t!("winamp.vis_off"), mode == Vis::Off, || set_opts(|o| o.vis = Vis::Off)),
    ]);
}

// --- The main window --------------------------------------------------------------

/// The time shown: elapsed, or what is left.
fn shown_time() -> Option<(bool, u64)> {
    if player::current().is_none() || player::status() == Status::Idle {
        return None;
    }
    let position = player::position();
    if opts(|o| o.time_remaining)
        && let Some(d) = player::duration()
    {
        return Some((true, d.saturating_sub(position)));
    }
    Some((false, position))
}

fn mini_time() -> String {
    match shown_time() {
        Some((remaining, ms)) => format!("{}{}", if remaining { "-" } else { "" }, format_time(ms)),
        None => String::new(),
    }
}

fn toggle_time() {
    set_opts(|o| o.time_remaining = !o.time_remaining);
}

fn double_size() -> bool {
    settings::get(|s| s.winamp_scale) >= 2.0
}

fn toggle_double() {
    settings::update(|s| s.winamp_scale = if s.winamp_scale >= 2.0 { 1.0 } else { 2.0 });
}

fn toggle_on_top() {
    set_opts(|o| o.always_on_top = !o.always_on_top);
}

fn file_info() {
    let Some(t) = untracked(player::current) else {
        toast::info(t!("winamp.no_file"));
        return;
    };
    let m = untracked(player::media);
    let mut lines = vec![t.display()];
    if !t.album.is_empty() {
        lines.push(t.album.clone());
    }
    if let Some(d) = t.duration_ms {
        lines.push(format_time(d));
    }
    if m.processed {
        lines.push(format!("{} kbps · {} kHz · {}", m.kbps, m.sample_rate / 1000, if m.channels > 1 { "stereo" } else { "mono" }));
    }
    toast::info(lines.join(" — "));
}

fn options_menu() {
    show_menu(vec![
        item(t!("winamp.show_main"), false, focus_main),
        item(t!("winamp.menu_skins"), false, || {
            shell::go(shell::Route::Skins);
            focus_main();
        }),
        item(t!("winamp.menu_preferences"), false, || {
            shell::go(shell::Route::Settings);
            focus_main();
        }),
        item(t!("winamp.time_remaining"), opts(|o| o.time_remaining), toggle_time),
        item(t!("winamp.double_size"), double_size(), toggle_double),
        item(t!("winamp.always_on_top"), opts(|o| o.always_on_top), toggle_on_top),
        item(t!("winamp.show_eq"), opts(|o| o.show_eq), || set_opts(|o| o.show_eq = !o.show_eq)),
        item(t!("winamp.show_playlist"), opts(|o| o.show_playlist), || set_opts(|o| o.show_playlist = !o.show_playlist)),
        item(t!("player.modern"), false, to_modern),
    ]);
}

/// Brings the app's main window forward (the desktops).
fn focus_main() {
    crate::windows::show_main();
}

/// Opens files as Winamp's eject did: they replace the queue and play.
fn eject() {
    crate::ui::root::spawn_task(async {
        match library::import_local_tracks(library::Import::Files).await {
            Ok((_, tracks)) if !tracks.is_empty() => player::play_list(tracks, 0),
            Ok(_) => {}
            Err(e) => toast::error(e),
        }
    });
}

/// The marquee's text: "N. Artist - Title (m:ss)".
fn marquee_text() -> String {
    match (player::current(), player::index()) {
        (Some(t), Some(i)) => {
            let length = t.duration_ms.map(|d| format!(" ({})", format_time(d))).unwrap_or_default();
            format!("{}. {}{}  ***  ", i + 1, t.display(), length)
        }
        _ => format!("Anyamp  ***  {}  ***  ", t!("winamp.marquee_idle")),
    }
}

fn main_window(skin: Rc<Skin>, s: f32, mover: Mover, focused: Signal<bool>, vis: Visuals) -> View {
    let shaded = move || opts(|o| o.main_shaded);
    let toggle_shade = || set_opts(|o| o.main_shaded = !o.main_shaded);
    // Minimize: the player's own window goes to the Dock; over the page,
    // back to the modern player.
    let minimize: Rc<dyn Fn()> = match mover {
        #[cfg(not(target_arch = "wasm32"))]
        Mover::Window => {
            let here = nsh_core::element::desktop::current_window();
            Rc::new(move || here.minimize())
        }
        _ => Rc::new(to_modern),
    };
    let title_bar = mover
        .apply(view().absolute().left(px(0.0)).top(px(0.0)).w(px(W * s)).h(px(14.0 * s)))
        // A double click shades the window, as Winamp's title bar did.
        .on_press(move |e: &PressEvent| {
            if e.clicks == 2 {
                toggle_shade();
            }
        })
        .child(sprite_bound(
            {
                let skin = skin.clone();
                move || {
                    let active = focused.get();
                    skin.sprite(match (shaded(), active) {
                        (true, true) => "shade",
                        (true, false) => "shade_inactive",
                        (false, true) => "title",
                        (false, false) => "title_inactive",
                    })
                }
            },
            s,
            0.0,
            0.0,
            W,
            14.0,
        ))
        .child(skin_button(&skin, None, Some("tb_options_p"), s, (6.0, 3.0, 9.0, 9.0), t!("winamp.options"), options_menu))
        .child(skin_button(&skin, None, Some("tb_min_p"), s, (244.0, 3.0, 9.0, 9.0), t!("winamp.minimize"), move || minimize()))
        .child(dynamic({
            let skin = skin.clone();
            move || {
                let (up, down) = if shaded() { (Some("tb_unshade"), "tb_unshade_p") } else { (None, "tb_shade_p") };
                untracked(|| skin_button(&skin, up, Some(down), s, (254.0, 3.0, 9.0, 9.0), t!("winamp.shade"), toggle_shade).into_element())
            }
        }))
        .child(skin_button(&skin, None, Some("tb_close_p"), s, (264.0, 3.0, 9.0, 9.0), t!("winamp.close"), close_player));
    let full = {
        let skin = skin.clone();
        move || main_body(skin.clone(), s, vis)
    };
    let small = {
        let skin = skin.clone();
        move || main_shade(skin.clone(), s, vis)
    };
    view()
        .w(px(W * s))
        .h(move || px(if shaded() { SHADE_H * s } else { MAIN_H * s }))
        .overflow_hidden()
        .label(format!("Winamp — {}", skin.name))
        .child(when(move || !shaded(), full).otherwise(small))
        .child(title_bar)
}

/// The shaded main window's own controls, under its title bar's buttons.
fn main_shade(skin: Rc<Skin>, s: f32, vis: Visuals) -> View {
    let thumb: SpriteFn = {
        let skin = skin.clone();
        Rc::new(move || {
            let p = player::progress();
            skin.sprite(if p < 0.33 { "shade_thumb_l" } else if p > 0.66 { "shade_thumb_r" } else { "shade_thumb" })
        })
    };
    view()
        .w(px(W * s))
        .h(px(SHADE_H * s))
        .child(sprite_bound(move || vis.small.get(), s, 79.0, 5.0, 38.0, 5.0).window_drag(false).on_press(next_vis))
        .child(skin_text(skin.clone(), s, (127.0, 4.0, 30.0), mini_time))
        .child(hit_area(s, (169.0, 2.0, 7.0, 10.0), t!("player.previous"), player::previous))
        .child(hit_area(s, (176.0, 2.0, 10.0, 10.0), t!("player.play"), player::resume))
        .child(hit_area(s, (186.0, 2.0, 9.0, 10.0), t!("player.pause"), player::pause))
        .child(hit_area(s, (195.0, 2.0, 9.0, 10.0), t!("player.stop"), player::stop))
        .child(hit_area(s, (204.0, 2.0, 10.0, 10.0), t!("player.next"), player::next))
        .child(hit_area(s, (215.0, 2.0, 10.0, 10.0), t!("winamp.eject"), eject))
        .child(sprite(skin.sprite("shade_pos"), s, 226.0, 4.0, 17.0, 7.0))
        .child(skin_slider(thumb, None, Axis::X, s, (226.0, 4.0, 17.0, 7.0), (3.0, 7.0, 0.0), player::progress, player::seek_fraction, t!("player.seek")))
}

fn main_body(skin: Rc<Skin>, s: f32, vis: Visuals) -> View {
    let playing = move || player::status() == Status::Playing;
    let status_sprite = {
        let skin = skin.clone();
        move || {
            skin.sprite(match player::status() {
                Status::Playing | Status::Loading => "st_playing",
                Status::Paused => "st_paused",
                Status::Idle => "st_stopped",
            })
        }
    };
    let work = {
        let skin = skin.clone();
        move || skin.sprite(if playing() { "st_work_on" } else { "st_work_off" })
    };
    let active = move || player::current().is_some() && player::status() != Status::Idle;
    let channels = move || {
        let m = player::media();
        if m.channels == 0 && active() { 2 } else { m.channels }
    };
    let stereo = {
        let skin = skin.clone();
        move || skin.sprite(if active() && channels() >= 2 { "stereo_on" } else { "stereo_off" })
    };
    let mono = {
        let skin = skin.clone();
        move || skin.sprite(if active() && channels() == 1 { "mono_on" } else { "mono_off" })
    };
    let volume_frame = {
        let skin = skin.clone();
        move || skin.volume_frame(player::volume())
    };
    let balance_frame = {
        let skin = skin.clone();
        move || skin.balance_frame(player::balance())
    };
    let sprite_fn = |name: &'static str| -> SpriteFn {
        let skin = skin.clone();
        Rc::new(move || skin.sprite(name))
    };
    view()
        .w(px(W * s))
        .h(px(MAIN_H * s))
        .child(sprite(skin.sprite("main"), s, 0.0, 0.0, W, MAIN_H))
        .child(clutterbar(skin.clone(), s))
        .child(sprite_bound(status_sprite, s, 26.0, 28.0, 9.0, 9.0))
        .child(sprite_bound(work, s, 24.0, 28.0, 3.0, 9.0))
        .child(time_display(skin.clone(), s))
        .child(
            sprite_bound(move || vis.big.get(), s, 24.0, 43.0, 76.0, 16.0)
                .window_drag(false)
                .role(AccessibilityRole::Button)
                .label(t!("winamp.visualization"))
                .on_press(move |e: &PressEvent| {
                    if e.modifiers.ctrl || e.modifiers.cmd { vis_menu() } else { next_vis() }
                }),
        )
        .child(marquee(skin.clone(), s))
        .child(skin_text(skin.clone(), s, (111.0, 43.0, 15.0), move || {
            let m = player::media();
            if !active() {
                String::new()
            } else if m.kbps > 0 {
                format!("{:>3}", m.kbps.min(999))
            } else {
                "320".into()
            }
        }))
        .child(skin_text(skin.clone(), s, (156.0, 43.0, 10.0), move || {
            let m = player::media();
            if !active() {
                String::new()
            } else if m.sample_rate > 0 {
                format!("{:>2}", (m.sample_rate / 1000).min(99))
            } else {
                "44".into()
            }
        }))
        .child(sprite_bound(mono, s, 212.0, 41.0, 27.0, 12.0))
        .child(sprite_bound(stereo, s, 239.0, 41.0, 29.0, 12.0))
        .child(sprite_bound(volume_frame, s, 107.0, 57.0, 68.0, 13.0))
        .child(skin_slider(
            sprite_fn("vol_thumb"),
            skin.sprite("vol_thumb_p"),
            Axis::X,
            s,
            (107.0, 57.0, 68.0, 13.0),
            (14.0, 11.0, 1.0),
            player::volume,
            player::set_volume,
            t!("player.volume"),
        ))
        .child(sprite_bound(balance_frame, s, 177.0, 57.0, 38.0, 13.0))
        .child(skin_slider(
            sprite_fn("bal_thumb"),
            skin.sprite("bal_thumb_p"),
            Axis::X,
            s,
            (177.0, 57.0, 38.0, 13.0),
            (14.0, 11.0, 1.0),
            || (player::balance() + 1.0) / 2.0,
            |v| player::set_balance(v * 2.0 - 1.0),
            t!("winamp.balance"),
        ))
        .child(skin_toggle(
            skin.clone(),
            ("eq_off", "eq_off_p", "eq_on", "eq_on_p"),
            || opts(|o| o.show_eq),
            s,
            (219.0, 58.0, 23.0, 12.0),
            t!("winamp.equalizer"),
            || set_opts(|o| o.show_eq = !o.show_eq),
        ))
        .child(skin_toggle(
            skin.clone(),
            ("pl_off", "pl_off_p", "pl_on", "pl_on_p"),
            || opts(|o| o.show_playlist),
            s,
            (242.0, 58.0, 23.0, 12.0),
            t!("winamp.playlist"),
            || set_opts(|o| o.show_playlist = !o.show_playlist),
        ))
        .child(when(|| player::current().is_some(), {
            let skin = skin.clone();
            move || {
                let thumb: SpriteFn = {
                    let skin = skin.clone();
                    Rc::new(move || skin.sprite("pos_thumb"))
                };
                view()
                    .absolute()
                    .inset_0()
                    .pointer_events(PointerEvents::BoxNone)
                    .child(sprite(skin.sprite("posbar"), s, 16.0, 72.0, 248.0, 10.0))
                    .child(skin_slider(
                        thumb,
                        skin.sprite("pos_thumb_p"),
                        Axis::X,
                        s,
                        (16.0, 72.0, 248.0, 10.0),
                        (29.0, 10.0, 0.0),
                        player::progress,
                        player::seek_fraction,
                        t!("player.seek"),
                    ))
            }
        }))
        .child(skin_button(&skin, Some("prev"), Some("prev_p"), s, (16.0, 88.0, 23.0, 18.0), t!("player.previous"), player::previous))
        .child(skin_button(&skin, Some("play"), Some("play_p"), s, (39.0, 88.0, 23.0, 18.0), t!("player.play"), || {
            // Play while playing starts the track again, as Winamp's did.
            if player::status() == Status::Playing { player::seek(0) } else { player::resume() }
        }))
        .child(skin_button(&skin, Some("pause"), Some("pause_p"), s, (62.0, 88.0, 23.0, 18.0), t!("player.pause"), || {
            if player::status() == Status::Paused { player::resume() } else { player::pause() }
        }))
        .child(skin_button(&skin, Some("stop"), Some("stop_p"), s, (85.0, 88.0, 23.0, 18.0), t!("player.stop"), player::stop))
        .child(skin_button(&skin, Some("next"), Some("next_p"), s, (108.0, 88.0, 22.0, 18.0), t!("player.next"), player::next))
        .child(skin_button(&skin, Some("eject"), Some("eject_p"), s, (136.0, 89.0, 22.0, 16.0), t!("winamp.eject"), eject))
        .child(skin_toggle(
            skin.clone(),
            ("shuffle_off", "shuffle_off_p", "shuffle_on", "shuffle_on_p"),
            player::shuffle,
            s,
            (164.0, 89.0, 47.0, 15.0),
            t!("player.shuffle"),
            player::toggle_shuffle,
        ))
        .child(skin_toggle(
            skin,
            ("repeat_off", "repeat_off_p", "repeat_on", "repeat_on_p"),
            || player::repeat() != Repeat::Off,
            s,
            (210.0, 89.0, 28.0, 15.0),
            t!("player.repeat"),
            // Winamp's repeat is on or off: all, or none.
            || settings::update(|st| st.repeat = if st.repeat == Repeat::Off { Repeat::All } else { Repeat::Off }),
        ))
        .child(hit_area(s, (253.0, 91.0, 13.0, 15.0), "Anyamp".into(), || toast::info(t!("settings.about"))))
}

/// The clutterbar: options, always on top, file info, double size, and the
/// visualization menu; its on states drawn by the skin.
fn clutterbar(skin: Rc<Skin>, s: f32) -> View {
    let lit = |name: &'static str, y: f32, h: f32, on: fn() -> bool| {
        let src = skin.sprite(name);
        view()
            .absolute()
            .left(px(0.0))
            .top(px(y * s))
            .w(px(8.0 * s))
            .h(px(h * s))
            .child(src.map(|src| image(src).absolute().inset_0().opacity(move || if on() { 1.0_f32 } else { 0.0 })))
    };
    let hit = |y: f32, h: f32, label: String, on_press: fn(), pressed: &'static str| {
        let src = skin.sprite(pressed);
        view()
            .absolute()
            .left(px(0.0))
            .top(px(y * s))
            .w(px(8.0 * s))
            .h(px(h * s))
            .group()
            .window_drag(false)
            .role(AccessibilityRole::Button)
            .label(label)
            .on_press(move || on_press())
            .child(src.map(|src| image(src).absolute().inset_0().opacity(0.0).group_active(|st| st.opacity(1.0))))
    };
    view()
        .absolute()
        .left(px(10.0 * s))
        .top(px(22.0 * s))
        .w(px(8.0 * s))
        .h(px(43.0 * s))
        .child(skin.sprite("clutter").map(|src| image(src).absolute().inset_0()))
        .child(lit("clutter_a", 11.0, 7.0, || opts(|o| o.always_on_top)))
        .child(lit("clutter_d", 25.0, 8.0, double_size))
        .child(hit(3.0, 8.0, t!("winamp.options"), options_menu, "clutter_o"))
        .child(hit(11.0, 7.0, t!("winamp.always_on_top"), toggle_on_top, "clutter_a"))
        .child(hit(18.0, 7.0, t!("winamp.file_info"), file_info, "clutter_i"))
        .child(hit(25.0, 8.0, t!("winamp.double_size"), toggle_double, "clutter_d"))
        .child(hit(33.0, 7.0, t!("winamp.visualization"), vis_menu, "clutter_v"))
}

/// The time in the skin's big digits; paused, it blinks; a press shows the
/// time left instead.
fn time_display(skin: Rc<Skin>, s: f32) -> View {
    let digits = computed(|| match shown_time() {
        None => (false, [' ', ' ', ' ', ' ']),
        Some((remaining, ms)) => {
            let total = ms / 1000;
            let (m, sec) = ((total / 60).min(99), total % 60);
            let d = |n: u64| char::from_digit(n as u32, 10).unwrap_or('0');
            (remaining, [d(m / 10), d(m % 10), d(sec / 10), d(sec % 10)])
        }
    });
    let blink = signal(true);
    set_interval(Duration::from_millis(500), move || {
        let paused = untracked(player::status) == Status::Paused;
        blink.set(!paused || !blink.get_untracked());
    });
    let minus = skin.minus();
    let places = [48.0, 60.0, 78.0, 90.0];
    view()
        .absolute()
        .inset_0()
        .pointer_events(PointerEvents::BoxNone)
        .opacity(move || if blink.get() { 1.0_f32 } else { 0.0 })
        .child(minus.map(|(src, w, h)| {
            let (x, y) = if h > 1.0 { (36.0, 26.0) } else { (38.0, 32.0) };
            sprite(Some(src), s, x, y, w, h).opacity(move || if digits.get().0 { 1.0_f32 } else { 0.0 })
        }))
        .children(places.into_iter().enumerate().map({
            let skin = skin.clone();
            move |(i, x)| {
                let skin = skin.clone();
                sprite_bound(move || skin.digit(digits.get().1[i]), s, x, 26.0, 9.0, 13.0)
            }
        }))
        .child(hit_area(s, (36.0, 26.0, 63.0, 13.0), t!("winamp.time_remaining"), toggle_time))
}

/// The song title, scrolling when it does not fit.
fn marquee(skin: Rc<Skin>, s: f32) -> View {
    let text_now = computed(marquee_text);
    let offset = animated_value(0.0);
    view()
        .absolute()
        .left(px(111.0 * s))
        .top(px(27.0 * s))
        .w(px(154.0 * s))
        .h(px(6.0 * s))
        .overflow_hidden()
        .child(dynamic(move || {
            let text = text_now.get();
            let skin = skin.clone();
            untracked(move || {
                let Some((src, width)) = skin.text(&text) else { return view().into_element() };
                let fits = width <= 154.0;
                offset.stop();
                offset.set(0.0);
                if !fits && !reduce_motion() {
                    // One copy after the other, a skin pixel at a time.
                    let mut t = Timing::default();
                    t.duration_ms = width * 1000.0 / 30.0;
                    t.easing = Easing::Steps(width as u32, StepPosition::JumpEnd);
                    Animation::timing(&offset, -width * s, t).looped(None).reset_before_iteration(true).start();
                }
                view()
                    .flex_row()
                    .bind_translate_x(&offset)
                    .child(image(src.clone()).w(px(width * s)).h(px(6.0 * s)))
                    .child((!fits).then(|| image(src).w(px(width * s)).h(px(6.0 * s))))
                    .into_element()
            })
        }))
}

// --- The equalizer --------------------------------------------------------------

fn presets_menu() {
    let current = untracked(player::eq);
    let mut items: Vec<Item> = dsp::PRESETS
        .iter()
        .map(|(name, bands)| {
            let bands = *bands;
            item(*name, current.bands == bands, move || player::set_eq(|e| e.bands = bands))
        })
        .collect();
    items.push(item(t!("winamp.eq_reset"), false, || {
        player::set_eq(|e| {
            e.bands = [0.0; 10];
            e.preamp = 0.0;
        })
    }));
    show_menu(items);
}

/// dB (-12..12) as a slider's 0..1 from the top.
fn db_to_slider(db: f32) -> f32 {
    (12.0 - db.clamp(-12.0, 12.0)) / 24.0
}

/// A slider's 0..1 from the top as dB; near zero snaps to it.
fn slider_to_db(v: f32) -> f32 {
    let db = 12.0 - v.clamp(0.0, 1.0) * 24.0;
    if db.abs() < 0.6 { 0.0 } else { (db * 10.0).round() / 10.0 }
}

fn eq_window(skin: Rc<Skin>, s: f32, mover: Mover, focused: Signal<bool>) -> View {
    let shaded = move || opts(|o| o.eq_shaded);
    let full = {
        let skin = skin.clone();
        move || eq_body(skin.clone(), s, mover, focused)
    };
    let small = move || eq_shade(skin.clone(), s, mover, focused);
    view()
        .w(px(W * s))
        .h(move || px(if shaded() { SHADE_H * s } else { MAIN_H * s }))
        .overflow_hidden()
        .label(t!("winamp.equalizer"))
        .child(when(move || !shaded(), full).otherwise(small))
}

/// The preamp's or a band's value: which, by index (10 is the preamp).
fn band(i: usize) -> f32 {
    let eq = player::eq();
    if i == 10 { eq.preamp } else { eq.bands[i] }
}

fn set_band(i: usize, db: f32) {
    player::set_eq(|e| {
        if i == 10 {
            e.preamp = db;
        } else {
            e.bands[i] = db;
        }
    });
}

/// A band's (or the preamp's) vertical slider at skin `x`.
fn band_slider(skin: Rc<Skin>, s: f32, i: usize, x: f32, label: String) -> View {
    let frame = {
        let skin = skin.clone();
        move || skin.eq_frame(band(i))
    };
    let thumb: SpriteFn = {
        let skin = skin.clone();
        Rc::new(move || skin.sprite("eq_thumb"))
    };
    let idx = stored(i);
    view()
        .absolute()
        .inset_0()
        .pointer_events(PointerEvents::BoxNone)
        .child(sprite_bound(frame, s, x, 38.0, 14.0, 63.0))
        .child(skin_slider(
            thumb,
            skin.sprite("eq_thumb_p"),
            Axis::Y,
            s,
            (x, 38.0, 14.0, 63.0),
            (11.0, 11.0, 1.0),
            move || db_to_slider(band(idx.get())),
            move |v| set_band(idx.get(), slider_to_db(v)),
            label,
        ))
}

fn eq_body(skin: Rc<Skin>, s: f32, mover: Mover, focused: Signal<bool>) -> View {
    let graph = {
        let skin = skin.clone();
        move || skin.eq_graph(&player::eq())
    };
    let set_all = |db: f32| move || player::set_eq(|e| e.bands = [db; 10]);
    let title = {
        let skin = skin.clone();
        move || skin.sprite(if focused.get() { "eq_title" } else { "eq_title_inactive" })
    };
    let mut body = view()
        .w(px(W * s))
        .h(px(MAIN_H * s))
        .child(sprite(skin.sprite("eq_bg"), s, 0.0, 0.0, W, MAIN_H))
        .child(mover.apply(view().absolute().left(px(0.0)).top(px(0.0)).w(px(W * s)).h(px(14.0 * s))).child(sprite_bound(title, s, 0.0, 0.0, W, 14.0)))
        .child(skin_button(&skin, None, Some("eq_shade_p"), s, (254.0, 3.0, 9.0, 9.0), t!("winamp.shade"), || set_opts(|o| o.eq_shaded = true)))
        .child(skin_button(&skin, Some("eq_close"), Some("eq_close_p"), s, (264.0, 3.0, 9.0, 9.0), t!("winamp.close_eq"), || set_opts(|o| o.show_eq = false)))
        .child(skin_toggle(
            skin.clone(),
            ("eq_on_off", "eq_on_off_p", "eq_on_on", "eq_on_on_p"),
            || player::eq().enabled,
            s,
            (14.0, 18.0, 26.0, 12.0),
            t!("winamp.eq_on"),
            || player::set_eq(|e| e.enabled = !e.enabled),
        ))
        .child(skin_toggle(
            skin.clone(),
            ("eq_auto_off", "eq_auto_off_p", "eq_auto_on", "eq_auto_on_p"),
            || player::eq().auto,
            s,
            (40.0, 18.0, 32.0, 12.0),
            t!("winamp.eq_auto"),
            || player::set_eq(|e| e.auto = !e.auto),
        ))
        .child(skin_button(&skin, Some("eq_presets"), Some("eq_presets_p"), s, (217.0, 18.0, 44.0, 12.0), t!("winamp.eq_presets"), presets_menu))
        .child(sprite_bound(graph, s, 86.0, 17.0, 113.0, 19.0))
        .child(band_slider(skin.clone(), s, 10, 21.0, t!("winamp.preamp")))
        .child(hit_area(s, (45.0, 36.0, 22.0, 8.0), "+12 dB".into(), set_all(12.0)))
        .child(hit_area(s, (45.0, 64.0, 22.0, 8.0), "0 dB".into(), set_all(0.0)))
        .child(hit_area(s, (45.0, 95.0, 22.0, 8.0), "-12 dB".into(), set_all(-12.0)));
    for (i, hz) in dsp::BANDS.iter().enumerate() {
        let label = if *hz >= 1000.0 { format!("{} kHz", hz / 1000.0) } else { format!("{hz} Hz") };
        body = body.child(band_slider(skin.clone(), s, i, 78.0 + 18.0 * i as f32, label));
    }
    body
}

fn eq_shade(skin: Rc<Skin>, s: f32, mover: Mover, focused: Signal<bool>) -> View {
    let bg = {
        let skin = skin.clone();
        move || skin.sprite(if focused.get() { "eqs_bg" } else { "eqs_bg_inactive" })
    };
    let thumb = |names: [&'static str; 3], value: fn() -> f32| -> SpriteFn {
        let skin = skin.clone();
        Rc::new(move || {
            let v = value();
            skin.sprite(if v < 0.33 { names[0] } else if v > 0.66 { names[2] } else { names[1] })
        })
    };
    fn balance01() -> f32 {
        (player::balance() + 1.0) / 2.0
    }
    view()
        .w(px(W * s))
        .h(px(SHADE_H * s))
        .child(mover.apply(view().absolute().inset_0()).child(sprite_bound(bg, s, 0.0, 0.0, W, SHADE_H)))
        .child(skin_slider(
            thumb(["eqs_vol_l", "eqs_vol_c", "eqs_vol_r"], player::volume),
            None,
            Axis::X,
            s,
            (61.0, 4.0, 97.0, 7.0),
            (3.0, 7.0, 0.0),
            player::volume,
            player::set_volume,
            t!("player.volume"),
        ))
        .child(skin_slider(
            thumb(["eqs_bal_l", "eqs_bal_c", "eqs_bal_r"], balance01),
            None,
            Axis::X,
            s,
            (164.0, 4.0, 43.0, 7.0),
            (3.0, 7.0, 0.0),
            balance01,
            |v| player::set_balance(v * 2.0 - 1.0),
            t!("winamp.balance"),
        ))
        .child(skin_button(&skin, Some("eqs_unshade"), Some("eqs_unshade_p"), s, (254.0, 3.0, 9.0, 9.0), t!("winamp.shade"), || set_opts(|o| o.eq_shaded = false)))
        .child(skin_button(&skin, Some("eqs_close"), Some("eqs_close_p"), s, (264.0, 3.0, 9.0, 9.0), t!("winamp.close_eq"), || set_opts(|o| o.show_eq = false)))
}

// --- The playlist editor ------------------------------------------------------

/// The editor's own state: what is selected, the first row shown, the
/// menu open.
#[derive(Clone, Copy)]
struct Editor {
    selected: Signal<BTreeSet<usize>>,
    anchor: Stored<Option<usize>>,
    first: Signal<usize>,
    menu: Signal<Option<PlMenu>>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PlMenu {
    Add,
    Remove,
    Select,
    Misc,
    List,
}

fn playlist_window(skin: Rc<Skin>, s: f32, mover: Mover, focused: Signal<bool>) -> View {
    let shaded = move || opts(|o| o.playlist_shaded);
    let full = {
        let skin = skin.clone();
        move || playlist_body(skin.clone(), s, mover, focused)
    };
    let small = move || playlist_shade(skin.clone(), s, mover, focused);
    view().w(px(W * s)).label(t!("winamp.playlist")).child(when(move || !shaded(), full).otherwise(small))
}

fn playlist_shade(skin: Rc<Skin>, s: f32, mover: Mover, focused: Signal<bool>) -> View {
    let mut v = view().w(px(W * s)).h(px(SHADE_H * s));
    let mut x = 25.0;
    while x < W - 50.0 {
        v = v.child(sprite(skin.sprite("pls_tile"), s, x, 0.0, 25.0, SHADE_H));
        x += 25.0;
    }
    let right = {
        let skin = skin.clone();
        move || skin.sprite(if focused.get() { "pls_right_active" } else { "pls_right" })
    };
    v.child(sprite(skin.sprite("pls_left"), s, 0.0, 0.0, 25.0, SHADE_H))
        .child(sprite_bound(right, s, W - 50.0, 0.0, 50.0, SHADE_H))
        .child(mover.apply(view().absolute().left(px(0.0)).top(px(0.0)).w(px((W - 24.0) * s)).h(px(SHADE_H * s))))
        .child(skin_text(skin.clone(), s, (5.0, 4.0, W - 65.0), || match (player::current(), player::index()) {
            (Some(t), Some(i)) => format!("{}. {}", i + 1, t.display()),
            _ => String::new(),
        }))
        .child(skin_text(skin.clone(), s, (W - 55.0, 4.0, 25.0), || {
            player::current().and_then(|t| t.duration_ms).map(format_time).unwrap_or_default()
        }))
        .child(skin_button(&skin, None, Some("pl_expand_p"), s, (W - 20.0, 3.0, 9.0, 9.0), t!("winamp.shade"), || set_opts(|o| o.playlist_shaded = false)))
        .child(skin_button(&skin, None, Some("pl_close_p"), s, (W - 11.0, 3.0, 9.0, 9.0), t!("winamp.close_playlist"), || set_opts(|o| o.show_playlist = false)))
}

fn top_name(base: &'static str, active: bool) -> &'static str {
    match (base, active) {
        (b, true) => b,
        ("pl_tl", false) => "pl_tl_inactive",
        ("pl_title", false) => "pl_title_inactive",
        ("pl_top", false) => "pl_top_inactive",
        _ => "pl_tr_inactive",
    }
}

fn playlist_body(skin: Rc<Skin>, s: f32, mover: Mover, focused: Signal<bool>) -> View {
    let colors = skin.playlist;
    let rows = computed(|| opts(|o| o.playlist_rows));
    let h = move || PL_MIN_H + 29.0 * rows.get() as f32;
    let editor = Editor { selected: signal(BTreeSet::new()), anchor: stored(None), first: signal(0), menu: signal(None) };
    let top = |base: &'static str, x: f32, w: f32| {
        let skin = skin.clone();
        sprite_bound(move || skin.sprite(top_name(base, focused.get())), s, x, 0.0, w, 20.0)
    };
    let mut frame = view().w(px(W * s)).h(move || px(h() * s)).bg(rgb(colors.normal_bg));
    let mut x = 0.0;
    while x < W {
        frame = frame.child(top("pl_top", x, 25.0));
        x += 25.0;
    }
    frame = frame
        .child(top("pl_tl", 0.0, 25.0))
        .child(top("pl_title", ((W - 100.0) / 2.0).round(), 100.0))
        .child(top("pl_tr", W - 25.0, 25.0))
        .child(mover.apply(view().absolute().left(px(0.0)).top(px(0.0)).w(px(W * s)).h(px(20.0 * s))))
        .child(skin_button(&skin, None, Some("pl_shade_p"), s, (W - 21.0, 3.0, 9.0, 9.0), t!("winamp.shade"), || set_opts(|o| o.playlist_shaded = true)))
        .child(skin_button(&skin, None, Some("pl_close_p"), s, (W - 11.0, 3.0, 9.0, 9.0), t!("winamp.close_playlist"), || set_opts(|o| o.show_playlist = false)));
    // The sides, tiled down to the bottom bar.
    frame = frame.child(dynamic({
        let skin = skin.clone();
        move || {
            let height = h();
            let skin = skin.clone();
            untracked(move || {
                let mut sides = view().absolute().inset_0().pointer_events(PointerEvents::BoxNone);
                let mut y = 20.0;
                while y < height - 38.0 {
                    let th = 29.0_f32.min(height - 38.0 - y);
                    sides = sides
                        .child(view().absolute().left(px(0.0)).top(px(y * s)).w(px(12.0 * s)).h(px(th * s)).overflow_hidden().child(sprite(skin.sprite("pl_left"), s, 0.0, 0.0, 12.0, 29.0)))
                        .child(view().absolute().left(px((W - 20.0) * s)).top(px(y * s)).w(px(20.0 * s)).h(px(th * s)).overflow_hidden().child(sprite(skin.sprite("pl_right"), s, 0.0, 0.0, 20.0, 29.0)));
                    y += 29.0;
                }
                sides
                    .child(sprite(skin.sprite("pl_bl"), s, 0.0, height - 38.0, 125.0, 38.0))
                    .child(sprite(skin.sprite("pl_br"), s, W - 150.0, height - 38.0, 150.0, 38.0))
                    .into_element()
            })
        }
    }));
    frame.child(list(skin.clone(), s, editor, h)).child(bottom(skin.clone(), s, editor)).child(menus(skin, s, editor, h))
}

/// How many rows the list shows at its height.
fn visible_rows(h: f32) -> usize {
    ((h - 58.0) / ROW_H).floor().max(1.0) as usize
}

/// One row of the list: slot `slot` from the first row shown.
fn list_row(skin: &Skin, s: f32, editor: Editor, slot: usize) -> View {
    let colors = skin.playlist;
    let size = 9.0 * s * 0.9;
    let index = move || editor.first.get() + slot;
    let track = computed(move || player::queue_at(index()));
    let current = move || player::index() == Some(index());
    let selected = move || editor.selected.with(|sel| sel.contains(&index()));
    let label = computed(move || track.with(|t| t.as_ref().map(|t| format!("{}. {}", index() + 1, t.display())).unwrap_or_default()));
    let color = move || if current() { rgb(colors.current) } else { rgb(colors.normal) };
    let title = text(move || label.get()).flex_1().number_of_lines(1).text_size(px(size)).text_color(color);
    let title = match &skin.font_name {
        Some(f) => title.font_family(SharedString::from(f.clone())),
        None => title,
    };
    view()
        .absolute()
        .left(px(0.0))
        .top(px(slot as f32 * ROW_H * s))
        .w_full()
        .h(px(ROW_H * s))
        .flex_row()
        .items_center()
        .px(px(2.0 * s))
        .style_when(selected, move |st| st.bg(rgb(colors.selected_bg)))
        .style_when(move || track.with(Option::is_none), |st| st.hidden())
        .role(AccessibilityRole::Button)
        .label(move || label.get())
        .on_press(move |e: &PressEvent| {
            let i = untracked(index);
            if e.clicks >= 2 {
                player::play_at(i);
                return;
            }
            editor.selected.update(|sel| {
                if e.modifiers.shift
                    && let Some(a) = editor.anchor.get()
                {
                    sel.clear();
                    sel.extend(a.min(i)..=a.max(i));
                } else if e.modifiers.cmd || e.modifiers.ctrl {
                    if !sel.remove(&i) {
                        sel.insert(i);
                    }
                } else {
                    sel.clear();
                    sel.insert(i);
                }
            });
            if !e.modifiers.shift {
                editor.anchor.replace(Some(i));
            }
        })
        .child(title)
        .child(
            text(move || track.with(|t| t.as_ref().and_then(|t| t.duration_ms).map(format_time).unwrap_or_default()))
                .text_size(px(size))
                .tabular_nums()
                .text_color(color),
        )
}

/// The rows and the scroll bar.
fn list(skin: Rc<Skin>, s: f32, editor: Editor, h: impl Fn() -> f32 + Copy + 'static) -> View {
    let count = computed(player::queue_len);
    let shown = computed(move || visible_rows(h()));
    let max_first = move || count.get().saturating_sub(shown.get());
    let scroll_to = move |first: usize| editor.first.set(first.min(untracked(max_first)));
    effect(move || {
        // Keeps the first row in range as the list shrinks.
        let max = max_first();
        if editor.first.get_untracked() > max {
            editor.first.set(max);
        }
    });
    let fraction = move || {
        let max = max_first();
        if max == 0 { 0.0 } else { editor.first.get() as f32 / max as f32 }
    };
    let rows_skin = skin.clone();
    view()
        .absolute()
        .inset_0()
        .pointer_events(PointerEvents::BoxNone)
        .child(dynamic(move || {
            let n = shown.get();
            let height = h();
            let skin = rows_skin.clone();
            untracked(move || {
                view()
                    .absolute()
                    .left(px(12.0 * s))
                    .top(px(20.0 * s))
                    .w(px((W - 31.0) * s))
                    .h(px((height - 58.0) * s))
                    .overflow_hidden()
                    .window_drag(false)
                    .on_wheel(move |e: &WheelEvent| {
                        let lines = match e.delta {
                            WheelDelta::Lines(p) => p.y,
                            WheelDelta::Points(p) => p.y.0 / (ROW_H * s),
                        };
                        let first = untracked(|| editor.first.get()) as f32 + lines.round();
                        scroll_to(first.max(0.0) as usize);
                    })
                    .children((0..n).map(|slot| list_row(&skin, s, editor, slot)))
                    .into_element()
            })
        }))
        .child(dynamic(move || {
            let height = h();
            let skin = skin.clone();
            untracked(move || {
                let thumb: SpriteFn = {
                    let skin = skin.clone();
                    Rc::new(move || skin.sprite("pl_scroll"))
                };
                skin_slider(
                    thumb,
                    skin.sprite("pl_scroll_p"),
                    Axis::Y,
                    s,
                    (W - 15.0, 20.0, 8.0, height - 58.0),
                    (8.0, 18.0, 0.0),
                    fraction,
                    move |v| scroll_to((v * untracked(max_first) as f32).round() as usize),
                    t!("winamp.scroll"),
                )
                .into_element()
            })
        }))
}

/// The bottom bar: menu buttons, the running time, the mini transport and
/// time, and the corner that resizes the editor.
fn bottom(skin: Rc<Skin>, s: f32, editor: Editor) -> View {
    let resize = animated_value(0.0);
    let open = move |m: PlMenu| move || editor.menu.set(if untracked(|| editor.menu.get()) == Some(m) { None } else { Some(m) });
    view()
        .absolute()
        .left(px(0.0))
        .right(px(0.0))
        .bottom(px(0.0))
        .h(px(38.0 * s))
        .child(hit_area(s, (14.0, 8.0, 22.0, 18.0), t!("winamp.pl_add"), open(PlMenu::Add)))
        .child(hit_area(s, (43.0, 8.0, 22.0, 18.0), t!("winamp.pl_remove"), open(PlMenu::Remove)))
        .child(hit_area(s, (72.0, 8.0, 22.0, 18.0), t!("winamp.pl_select"), open(PlMenu::Select)))
        .child(hit_area(s, (101.0, 8.0, 22.0, 18.0), t!("winamp.pl_misc"), open(PlMenu::Misc)))
        .child(hit_area(s, (W - 44.0, 8.0, 22.0, 18.0), t!("winamp.pl_list"), open(PlMenu::List)))
        .child(skin_text(skin.clone(), s, (W - 143.0, 10.0, 70.0), move || {
            let selected: u64 = editor.selected.with(|sel| sel.iter().filter_map(|i| player::queue_at(*i).and_then(|t| t.duration_ms)).sum());
            let (total, known) = player::queue_time();
            format!("{}/{}{}", format_time(selected), format_time(total), if known { "" } else { "+" })
        }))
        .child(skin_text(skin, s, (W - 84.0, 23.0, 25.0), mini_time))
        .child(hit_area(s, (W - 147.0, 22.0, 7.0, 8.0), t!("player.previous"), player::previous))
        .child(hit_area(s, (W - 140.0, 22.0, 8.0, 8.0), t!("player.play"), player::resume))
        .child(hit_area(s, (W - 132.0, 22.0, 10.0, 8.0), t!("player.pause"), player::pause))
        .child(hit_area(s, (W - 122.0, 22.0, 9.0, 8.0), t!("player.stop"), player::stop))
        .child(hit_area(s, (W - 113.0, 22.0, 8.0, 8.0), t!("player.next"), player::next))
        .child(hit_area(s, (W - 105.0, 22.0, 9.0, 8.0), t!("winamp.eject"), eject))
        .child(
            // The corner: drag down or up to add or take rows (29 pixels each).
            view()
                .absolute()
                .right(px(0.0))
                .bottom(px(0.0))
                .w(px(20.0 * s))
                .h(px(20.0 * s))
                .window_drag(false)
                .label(t!("winamp.resize"))
                .pan_values(None, Some(&resize))
                .on_pan_end(move |e: &PanEvent| {
                    let steps = (e.value_y.unwrap_or(0.0) / (29.0 * s)).round() as i32;
                    resize.set(0.0);
                    set_opts(|o| o.playlist_rows = (o.playlist_rows as i32 + steps).clamp(0, 20) as u32);
                }),
        )
}

type MenuEntry = (&'static str, String, Rc<dyn Fn()>);

/// What a menu of the editor holds: where its button is, its bar, its items.
fn menu_entries(m: PlMenu, editor: Editor) -> (f32, &'static str, Vec<MenuEntry>) {
    let all = || (0..untracked(player::queue_len)).collect::<BTreeSet<usize>>();
    let clear = move || editor.selected.set(BTreeSet::new());
    match m {
        PlMenu::Add => (
            14.0,
            "pl_bar_add",
            vec![
                ("pla_url", t!("winamp.add_url"), Rc::new(|| {
                    shell::go(shell::Route::Search);
                    focus_main();
                })),
                ("pla_dir", t!("winamp.add_dir"), Rc::new(|| add(library::Import::Folders))),
                ("pla_file", t!("winamp.add_file"), Rc::new(|| add(library::Import::Files))),
            ],
        ),
        PlMenu::Remove => (
            43.0,
            "pl_bar_rem",
            vec![
                ("plr_misc", t!("winamp.remove_dupes"), Rc::new(move || {
                    clear();
                    player::dedupe();
                })),
                ("plr_all", t!("winamp.remove_all"), Rc::new(move || {
                    clear();
                    player::clear_queue();
                })),
                ("plr_crop", t!("winamp.crop"), Rc::new(move || {
                    let sel = editor.selected.get_untracked();
                    clear();
                    player::crop(&sel);
                })),
                ("plr_sel", t!("winamp.remove_selected"), Rc::new(move || {
                    let sel = editor.selected.get_untracked();
                    clear();
                    player::remove_many(&sel);
                })),
            ],
        ),
        PlMenu::Select => (
            72.0,
            "pl_bar_sel",
            vec![
                ("pls_inv", t!("winamp.select_invert"), Rc::new(move || {
                    let sel = editor.selected.get_untracked();
                    editor.selected.set(all().difference(&sel).copied().collect());
                })),
                ("pls_zero", t!("winamp.select_none"), Rc::new(clear)),
                ("pls_all", t!("winamp.select_all"), Rc::new(move || editor.selected.set(all()))),
            ],
        ),
        PlMenu::Misc => (
            101.0,
            "pl_bar_misc",
            vec![
                ("plm_sort", t!("winamp.sort"), Rc::new(move || {
                    clear();
                    show_menu(vec![
                        item(t!("winamp.sort_title"), false, || player::sort_queue(SortBy::Title)),
                        item(t!("winamp.sort_artist"), false, || player::sort_queue(SortBy::Artist)),
                        item(t!("winamp.sort_reverse"), false, || player::sort_queue(SortBy::Reverse)),
                        item(t!("winamp.sort_random"), false, || player::sort_queue(SortBy::Random)),
                    ]);
                })),
                ("plm_info", t!("winamp.file_info"), Rc::new(file_info)),
                ("plm_opts", t!("winamp.menu_preferences"), Rc::new(|| {
                    shell::go(shell::Route::Settings);
                    focus_main();
                })),
            ],
        ),
        PlMenu::List => (
            W - 44.0,
            "pl_bar_list",
            vec![
                ("pll_new", t!("winamp.list_new"), Rc::new(move || {
                    clear();
                    player::clear_queue();
                })),
                ("pll_save", t!("winamp.list_save"), Rc::new(save_list)),
                ("pll_load", t!("winamp.list_load"), Rc::new(load_list)),
            ],
        ),
    }
}

/// The editor's menus: the skin's own popout buttons stacked over the
/// button that opened them; a press elsewhere closes them.
fn menus(skin: Rc<Skin>, s: f32, editor: Editor, h: impl Fn() -> f32 + Copy + 'static) -> View {
    let close = move || editor.menu.set(None);
    view().absolute().inset_0().pointer_events(PointerEvents::BoxNone).child(dynamic(move || {
        let Some(m) = editor.menu.get() else { return view().into_element() };
        let height = h();
        let skin = skin.clone();
        untracked(move || {
            let (x, bar, items) = menu_entries(m, editor);
            let n = items.len() as f32;
            let top = height - 12.0 - 18.0 * n;
            view()
                .absolute()
                .inset_0()
                .pointer_events(PointerEvents::Auto)
                .window_drag(false)
                .on_press(close)
                .child(sprite(skin.sprite(bar), s, x - 3.0, top, 3.0, 18.0 * n))
                .children(items.into_iter().enumerate().map(|(i, (name, label, act))| {
                    let up = skin.sprite(name);
                    let hover = skin.sprite(&format!("{name}_s"));
                    view()
                        .absolute()
                        .left(px(x * s))
                        .top(px((top + 18.0 * i as f32) * s))
                        .w(px(22.0 * s))
                        .h(px(18.0 * s))
                        .group()
                        .role(AccessibilityRole::Menuitem)
                        .label(label)
                        .on_press(move || {
                            // The menu's owner goes as it closes: the item
                            // runs under the app's root.
                            let act = act.clone();
                            crate::ui::root::run(move || act());
                            close();
                        })
                        .child(up.map(|src| image(src).absolute().inset_0()))
                        .child(hover.map(|src| image(src).absolute().inset_0().opacity(0.0).group_hover(|st| st.opacity(1.0))))
                }))
                .into_element()
        })
    }))
}

/// Adds songs at the end of the queue.
fn add(what: library::Import) {
    crate::ui::root::spawn_task(async move {
        match library::import_local_tracks(what).await {
            Ok((_, tracks)) if !tracks.is_empty() => player::enqueue(tracks),
            Ok(_) => {}
            Err(e) => toast::error(e),
        }
    });
}

/// Keeps the queue as one of the app's playlists.
fn save_list() {
    let tracks = untracked(player::queue);
    if tracks.is_empty() {
        return;
    }
    let id = library::create_playlist(&t!("winamp.saved_list_name"));
    library::add_to_playlist(&id, tracks);
    toast::success(t!("winamp.list_saved"));
}

/// Loads one of the app's playlists into the queue.
fn load_list() {
    let lists = untracked(library::playlists);
    if lists.is_empty() {
        toast::info(t!("home.no_playlists"));
        return;
    }
    show_menu(
        lists
            .into_iter()
            .map(|p| {
                let id = p.id.clone();
                item(p.name, false, move || {
                    let tracks = untracked(|| library::playlist_tracks(&id));
                    player::play_list(tracks, 0);
                })
            })
            .collect(),
    );
}
