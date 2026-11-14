//! Sensitive values (API keys, OAuth tokens): the macOS Keychain, the
//! Windows Credential Manager or the Linux Secret Service on the desktops;
//! on the web, IndexedDB encrypted with AES-GCM under a WebCrypto key that
//! cannot be exported. They never reach `localStorage` or the app's files.

/// The service name entries are kept under.
#[cfg(not(target_arch = "wasm32"))]
const SERVICE: &str = "dev.anyamp.app";

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use nsh_core::prelude::*;

    fn entry(name: &str) -> Result<keyring::Entry, String> {
        keyring::Entry::new(super::SERVICE, name).map_err(|e| e.to_string())
    }

    pub async fn get(name: &str) -> Option<String> {
        let name = name.to_owned();
        blocking(move || entry(&name).ok()?.get_password().ok()).await.ok().flatten()
    }

    pub async fn set(name: &str, value: &str) -> Result<(), String> {
        let (name, value) = (name.to_owned(), value.to_owned());
        blocking(move || entry(&name)?.set_password(&value).map_err(|e| e.to_string()))
            .await
            .map_err(|e| e.to_string())?
    }

    pub async fn delete(name: &str) -> Result<(), String> {
        let name = name.to_owned();
        blocking(move || match entry(&name)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(e.to_string()),
        })
        .await
        .map_err(|e| e.to_string())?
    }
}

#[cfg(target_arch = "wasm32")]
mod imp {
    use wasm_bindgen::JsValue;

    use crate::web;

    pub async fn get(name: &str) -> Option<String> {
        web::call("secretGet", &[JsValue::from_str(name)]).await.ok()?.as_string()
    }

    pub async fn set(name: &str, value: &str) -> Result<(), String> {
        web::call("secretSet", &[JsValue::from_str(name), JsValue::from_str(value)]).await.map(|_| ())
    }

    pub async fn delete(name: &str) -> Result<(), String> {
        web::call("secretDelete", &[JsValue::from_str(name)]).await.map(|_| ())
    }
}

pub use imp::{delete, get, set};
