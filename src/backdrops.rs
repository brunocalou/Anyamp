//! Pictures behind the app: a theme's background image. The file the user
//! picked is kept as it came (`<data>/Backdrops/`, IndexedDB on the web)
//! under a random name the theme refers to; it is read and decoded once,
//! shrunk to at most [`LONGEST`] pixels a side, and drawn behind the
//! sidebar and the pages at the theme's opacity. Pictures no theme refers
//! to any more are deleted ([`prune`]).

use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
};

use nsh_core::{element::ImageSrc, prelude::*};

use crate::{
    blobs, settings, themes,
    ui::{motion, root, toast},
};

const KIND: &str = "Backdrops";

/// The longest side a picture keeps once decoded: a window's worth, so a
/// photo straight from a camera does not hold a hundred megabytes.
const LONGEST: u32 = 2560;

/// The kinds of picture read.
const EXTENSIONS: [&str; 5] = ["png", "jpg", "jpeg", "webp", "bmp"];

#[derive(Clone, Copy)]
struct Store {
    /// Decoded pictures by name; `None` when one could not be read.
    images: Signal<HashMap<String, Option<ImageSrc>>>,
    /// The pictures being read.
    loading: Stored<HashSet<String>>,
}

thread_local! {
    static STORE: Cell<Option<Store>> = const { Cell::new(None) };
}

fn store() -> Store {
    STORE.with(|s| s.get()).expect("backdrops::init runs in the root")
}

pub fn init() {
    STORE.with(|s| {
        s.set(Some(Store { images: signal_with(HashMap::new(), SignalEquals::Never), loading: stored(HashSet::new()) }))
    });
    spawn(prune());
}

/// Picture `name`, decoded (tracked). `None` until it has loaded; asking
/// starts loading it.
pub fn picture(name: &str) -> Option<ImageSrc> {
    let s = store();
    if let Some(image) = s.images.with(|m| m.get(name).cloned()) {
        return image;
    }
    if s.loading.with(|l| l.insert(name.to_owned())) {
        let name = name.to_owned();
        root::spawn_task(async move {
            let decoded = match blobs::get(KIND, &name).await {
                Ok(bytes) => decode(bytes).await,
                Err(e) => Err(e),
            };
            let image = decoded.inspect_err(|e| log::warn!("backdrop {name}: {e}")).ok();
            s.loading.with(|l| l.remove(&name));
            s.images.update(|m| {
                m.insert(name, image);
            });
        });
    }
    None
}

/// The theme in use's picture and its opacity, once it has loaded (tracked).
pub fn shown() -> Option<(ImageSrc, f32)> {
    let backdrop = settings::get(|s| themes::palette_of(&s.color_theme, s.custom_theme.as_ref(), &s.saved_themes).backdrop)?;
    if backdrop.opacity <= 0.0 {
        return None;
    }
    Some((picture(&backdrop.image)?, backdrop.opacity))
}

/// Whether a picture is drawn behind the app (tracked).
pub fn on() -> bool {
    shown().is_some()
}

/// Decodes `bytes` into a picture no larger than [`LONGEST`] a side.
async fn decode(bytes: Vec<u8>) -> Result<ImageSrc, String> {
    let work = move || -> Result<(u32, u32, Vec<u8>), String> {
        let image = image::load_from_memory(&bytes).map_err(|e| e.to_string())?;
        let image = if image.width().max(image.height()) > LONGEST {
            image.resize(LONGEST, LONGEST, image::imageops::FilterType::Triangle)
        } else {
            image
        };
        let rgba = image.into_rgba8();
        Ok((rgba.width(), rgba.height(), rgba.into_raw()))
    };
    #[cfg(not(target_arch = "wasm32"))]
    let (w, h, pixels) = blocking(work).await.map_err(|e| e.to_string())??;
    #[cfg(target_arch = "wasm32")]
    let (w, h, pixels) = work()?;
    if w == 0 || h == 0 {
        return Err("empty image".into());
    }
    Ok(ImageSrc::rgba(w, h, pixels))
}

/// Asks for a picture, keeps it and shows it at once; its name, or `None`
/// when the user picked none or it could not be read (which is said).
pub async fn choose() -> Option<String> {
    let (file, bytes) = pick().await?;
    let image = match decode(bytes.clone()).await {
        Ok(image) => image,
        Err(e) => {
            log::warn!("backdrop {file}: {e}");
            toast::error(t!("themes.image_unreadable", name = file));
            return None;
        }
    };
    let ext = file.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_else(|| "png".into());
    let mut random = [0u8; 6];
    let _ = getrandom::getrandom(&mut random);
    let name = format!("{}.{ext}", random.iter().map(|b| format!("{b:02x}")).collect::<String>());
    if let Err(e) = blobs::put(KIND, &name, bytes).await {
        toast::error(e);
        return None;
    }
    store().images.update(|m| {
        m.insert(name.clone(), Some(image));
    });
    Some(name)
}

/// Deletes the pictures no theme refers to: not the user's own, nor a
/// saved one.
pub async fn prune() {
    let used: HashSet<String> = settings::settings().with_untracked(|s| {
        s.custom_theme
            .iter()
            .chain(s.saved_themes.iter().map(|t| &t.palette))
            .filter_map(|p| p.backdrop.as_ref().map(|b| b.image.clone()))
            .collect()
    });
    for name in blobs::list(KIND).await {
        if !used.contains(&name) {
            if let Err(e) = blobs::delete(KIND, &name).await {
                log::warn!("backdrop {name}: {e}");
            }
            if let Some(s) = STORE.with(|s| s.get()) {
                s.images.update(|m| {
                    m.remove(&name);
                });
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
async fn pick() -> Option<(String, Vec<u8>)> {
    use nsh_core::file_dialog::{FileFilter, OpenDialog};
    let mut dialog = OpenDialog::files();
    dialog.title = Some(t!("themes.image_pick"));
    dialog.filters = vec![FileFilter::new(t!("themes.image_kind"), EXTENSIONS)];
    let path = match pick_paths(dialog).await {
        Ok(Some(paths)) => paths.into_iter().next()?,
        Ok(None) => return None,
        Err(e) => {
            toast::error(e);
            return None;
        }
    };
    blocking(move || {
        let name = path.file_name()?.to_str()?.to_owned();
        Some((name, std::fs::read(&path).ok()?))
    })
    .await
    .ok()
    .flatten()
}

#[cfg(target_arch = "wasm32")]
async fn pick() -> Option<(String, Vec<u8>)> {
    use nsh_core::{file_dialog::FileFilter, picker::FilePickRequest};
    let request = FilePickRequest::new(false, 1).filter(FileFilter::new(t!("themes.image_kind"), EXTENSIONS));
    pick_files(request).await.into_iter().next().map(|f| (f.name.clone(), f.data.bytes().to_vec()))
}

/// The picture behind the app, under everything else. It fades in when a
/// theme brings one; its opacity follows the theme's as it is dragged.
pub fn layer() -> impl IntoElement {
    let src = computed(|| shown().map(|(src, _)| src));
    let opacity = computed(|| shown().map_or(0.0, |(_, o)| o));
    view()
        .absolute()
        .inset_0()
        .pointer_events(PointerEvents::None)
        .child(dynamic(move || {
            let current = src.get();
            untracked(move || match current {
                Some(src) => view()
                    .absolute()
                    .inset_0()
                    .bind_motion(&motion::entering(motion::rise(0.0, motion::SLOWER, 0.0)))
                    .child(
                        image(src)
                            .absolute()
                            .inset_0()
                            .object_fit(ResizeMode::Cover)
                            .opacity(move || opacity.get()),
                    )
                    .into_element(),
                None => view().into_element(),
            })
        }))
}
