//! Music on this device: files and folders the user adds, and on the
//! desktops every song in the user's folders ([`crate::local_scan`]). There a
//! track is its file's path; on the web its bytes are copied into the
//! browser's IndexedDB, so the library survives a reload.

use super::{AuthKind, Engine, LocalFuture, Plugin};
use crate::{model::Track, ui::icons::Icon};

pub struct Local;

impl Plugin for Local {
    fn id(&self) -> &'static str {
        "local"
    }
    fn name(&self) -> &'static str {
        "Local files"
    }
    fn tagline(&self) -> &'static str {
        "local.tagline"
    }
    fn icon(&self) -> Icon {
        Icon::Folder
    }
    fn color_token(&self) -> &'static str {
        "local"
    }
    fn auth(&self) -> AuthKind {
        AuthKind::None
    }
    fn engine(&self) -> Engine {
        Engine::Audio
    }
    /// The songs in the library and in the user's folders
    /// ([`crate::local_scan`]) that match `query`.
    fn search(&self, query: String) -> LocalFuture<Result<Vec<Track>, String>> {
        Box::pin(async move { Ok(crate::local_scan::filter(&query)) })
    }
    fn stream(&self, track: &Track) -> LocalFuture<Result<String, String>> {
        let locator = track.locator.clone();
        Box::pin(async move {
            #[cfg(target_arch = "wasm32")]
            {
                let bytes = crate::blobs::get("Music", &locator).await?;
                let mime = nsh_core::picker::mime_for_name(&locator).unwrap_or("audio/mpeg");
                crate::web::blob_url(&bytes, mime)
            }
            #[cfg(not(target_arch = "wasm32"))]
            {
                Ok(locator)
            }
        })
    }
}
