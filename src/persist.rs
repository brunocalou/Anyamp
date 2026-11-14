//! JSON values kept in the app's key-value storage (a file in the app's data
//! directory on the desktops, `localStorage` on the web). Secrets never go
//! here: they go to [`crate::secrets`].

use nsh_core::storage::Storage;
use serde::{Serialize, de::DeserializeOwned};

/// The value stored under `key`, or `None` when missing or unreadable.
pub fn load<T: DeserializeOwned>(key: &str) -> Option<T> {
    let raw = Storage::get_item(key)?;
    match serde_json::from_str(&raw) {
        Ok(value) => Some(value),
        Err(error) => {
            log::warn!("storage `{key}` is unreadable: {error}");
            None
        }
    }
}

/// Stores `value` under `key`; a full storage is logged.
pub fn save<T: Serialize>(key: &str, value: &T) {
    match serde_json::to_string(value) {
        Ok(raw) => {
            if let Err(error) = Storage::set_item(key, raw) {
                log::error!("storage `{key}`: {error}");
            }
        }
        Err(error) => log::error!("storage `{key}`: {error}"),
    }
}

/// Forgets `key`.
pub fn remove(key: &str) {
    Storage::remove_item(key);
}
