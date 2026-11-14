//! Bytes the app keeps: installed skins and, on the web, the songs the user
//! added. On the desktops they are files in the app's data directory
//! (`<data>/Skins/`, ...); on the web, entries of IndexedDB, which holds far
//! more than `localStorage`.

/// The app's folder of `kind` (`Skins`, `Music`), made if missing. `None`
/// on the web.
#[cfg(not(target_arch = "wasm32"))]
pub fn folder(kind: &str) -> Option<std::path::PathBuf> {
    let dir = nsh_core::prelude::data_dir()?.join(kind);
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use nsh_core::prelude::*;

    fn path(kind: &str, name: &str) -> Result<std::path::PathBuf, String> {
        let dir = super::folder(kind).ok_or("no data directory")?;
        // A name from the user never leaves the folder.
        let name = std::path::Path::new(name)
            .file_name()
            .ok_or("bad file name")?
            .to_owned();
        Ok(dir.join(name))
    }

    pub async fn put(kind: &str, name: &str, bytes: Vec<u8>) -> Result<(), String> {
        let path = path(kind, name)?;
        blocking(move || std::fs::write(path, bytes))
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())
    }

    pub async fn get(kind: &str, name: &str) -> Result<Vec<u8>, String> {
        let path = path(kind, name)?;
        blocking(move || std::fs::read(path))
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())
    }

    pub async fn delete(kind: &str, name: &str) -> Result<(), String> {
        let path = path(kind, name)?;
        blocking(move || std::fs::remove_file(path))
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())
    }

    pub async fn list(kind: &str) -> Vec<String> {
        let Some(dir) = super::folder(kind) else { return Vec::new() };
        blocking(move || {
            let mut names: Vec<String> = std::fs::read_dir(dir)
                .map(|entries| {
                    entries
                        .filter_map(Result::ok)
                        .filter(|e| e.path().is_file())
                        .filter_map(|e| e.file_name().into_string().ok())
                        .filter(|n| !n.starts_with('.'))
                        .collect()
                })
                .unwrap_or_default();
            names.sort_by_key(|n| n.to_lowercase());
            names
        })
        .await
        .unwrap_or_default()
    }
}

#[cfg(target_arch = "wasm32")]
mod imp {
    use crate::web;
    use js_sys::{Array, Uint8Array};
    use wasm_bindgen::JsValue;

    fn key(kind: &str, name: &str) -> String {
        format!("{kind}/{name}")
    }

    pub async fn put(kind: &str, name: &str, bytes: Vec<u8>) -> Result<(), String> {
        let data = Uint8Array::from(bytes.as_slice());
        web::call("idbPut", &[JsValue::from_str(&key(kind, name)), data.into()]).await?;
        Ok(())
    }

    pub async fn get(kind: &str, name: &str) -> Result<Vec<u8>, String> {
        let value = web::call("idbGet", &[JsValue::from_str(&key(kind, name))]).await?;
        if value.is_undefined() || value.is_null() {
            return Err("not found".into());
        }
        Ok(Uint8Array::new(&value).to_vec())
    }

    pub async fn delete(kind: &str, name: &str) -> Result<(), String> {
        web::call("idbDelete", &[JsValue::from_str(&key(kind, name))]).await?;
        Ok(())
    }

    pub async fn list(kind: &str) -> Vec<String> {
        let prefix = format!("{kind}/");
        let Ok(keys) = web::call("idbKeys", &[]).await else { return Vec::new() };
        let mut names: Vec<String> = Array::from(&keys)
            .iter()
            .filter_map(|k| k.as_string())
            .filter_map(|k| k.strip_prefix(&prefix).map(str::to_owned))
            .collect();
        names.sort_by_key(|n| n.to_lowercase());
        names
    }
}

pub use imp::{delete, get, list, put};
