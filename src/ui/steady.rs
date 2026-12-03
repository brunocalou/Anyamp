//! An image whose source changes as it plays (a skin's animation frames,
//! its digits and text, a slider's thumb, a visualizer drawn into pixels)
//! with no blink between one source and the next.
//!
//! Windows and Linux show nothing while an image view loads: a view drops
//! its picture the moment its source changes and makes the next one off
//! the UI thread (even a pixel buffer, which is copied there), so a sprite
//! that changes many times a second flickers. There a second view under
//! the first keeps the last picture that loaded until the next one has.
//! macOS shows a pixel buffer at once, so there it is a plain image.

use nsh_core::{element::ImageSrc, geometry::DevicePixels, prelude::*};

/// Whether image views go blank while a new source loads.
const BLINKS: bool = cfg!(any(target_os = "windows", target_os = "linux"));

/// An image of `src`, filling the view it returns (which the caller sizes
/// and places), that keeps showing its last picture while the next loads.
pub fn steady_image(src: impl Fn() -> ImageSrc + 'static) -> View {
    if !BLINKS {
        return view().child(image(src).absolute().inset_0());
    }
    let current = computed(src);
    // The source the front view last loaded, which the view under it shows.
    let shown = signal(None::<ImageSrc>);
    // Under the front view only while it is still loading a newer source.
    let waiting = move || shown.with(|s| s.as_ref().is_some_and(|s| *s != current.get()));
    let back = image(move || shown.get().unwrap_or_else(|| current.get_untracked()))
        .absolute()
        .inset_0()
        .opacity(move || if waiting() { 1.0_f32 } else { 0.0 });
    let front = image(move || current.get())
        .absolute()
        .inset_0()
        .on_load(move |_: &Size<DevicePixels>| shown.set(Some(current.get_untracked())));
    view().child(back).child(front)
}
