//! Blocks ads and trackers in the providers' web pages, as Brave does: the
//! requests a page makes to the ad and tracking networks EasyList and
//! EasyPrivacy name are never sent.
//!
//! - macOS and Linux (WebKit): the lists, converted to a WebKit content
//!   blocker by `tools/blocklists`, are compiled once (WebKit keeps the
//!   compiled rules until the lists change) and added to each web view's
//!   content controller, which applies them to every request of its page:
//!   scripts, frames, images, XHRs.
//! - Windows (WebView2): NSH keeps its WebView2s to itself, so the hosts
//!   the lists block whole are refused when their name is resolved (a
//!   browser argument, `--host-resolver-rules`, given to every web view of
//!   the app). The command line has room for a few hundred of them.
//!
//! A web view must have its rules before its page starts loading, or the
//! page's first requests go out unfiltered. On WebKit, a web view made
//! with [`web_view`] therefore shows `about:blank` first, under a test id
//! of its own (the native view's accessibility identifier on macOS, its
//! widget name on Linux): its rules are added to the native web view found
//! by that id, and only then does it get its real URL.

use std::sync::atomic::{AtomicU64, Ordering};

use nsh_core::prelude::*;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod webview2;

/// The WebKit content blockers (macOS, Linux): `<list>.json` entries.
#[cfg(any(target_os = "macos", target_os = "linux"))]
const RULES: &[u8] = include_bytes!("../../assets/blocker/rules.zip");

/// What a web view shows until its rules are in.
const PLACEHOLDER: &str = "about:blank";

/// Starts what must come before the first web view: on Windows, the
/// browser argument every WebView2 of the app starts with.
pub fn init() {
    #[cfg(target_os = "windows")]
    webview2::init();
}

/// A web view whose pages are filtered: it shows `url` once its rules are
/// in (at once where the rules are the app's, on Windows).
pub fn web_view(url: impl Fn() -> String + 'static) -> WebView {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let webkit = cfg!(any(target_os = "macos", target_os = "linux"));
    let open = signal(!webkit);
    let view = nsh_core::prelude::web_view(move || if open.get() { url() } else { PLACEHOLDER.to_owned() });
    if !webkit {
        return view;
    }
    let tag = format!("anyamp-blocker-{}", NEXT.fetch_add(1, Ordering::Relaxed));
    let view = view.test_id(&tag);
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    spawn(async move {
        if !attach(tag.clone()).await {
            log::warn!("blocker: {tag} opens without its rules");
        }
        open.set(true);
    });
    view
}

/// Whether `url` is the placeholder: its loads are not the page's.
pub fn is_placeholder(url: &str) -> bool {
    url == PLACEHOLDER
}

/// `script`, kept from running in a gate's placeholder (a script injected
/// in a web view runs in every page it shows).
pub fn page_script(script: &str) -> String {
    format!("if (location.protocol !== 'about:') {{\n{script}\n}}")
}

/// Adds the rules to the web view tagged `tag` once they are compiled;
/// `false` if there are none or the web view is not found.
#[cfg(any(target_os = "macos", target_os = "linux"))]
async fn attach(tag: String) -> bool {
    use std::time::Duration;

    #[cfg(target_os = "linux")]
    use linux as native;
    #[cfg(target_os = "macos")]
    use macos as native;

    #[cfg(target_os = "linux")]
    let start = {
        let dir = data_dir().map(|d| d.join("content-filters"));
        move || native::prepare(dir)
    };
    #[cfg(target_os = "macos")]
    let start = native::prepare;
    if run_on_main_thread(start).await.is_err() {
        return false;
    }
    // Compiling happens once per version of the lists, and takes seconds;
    // later starts only look the compiled rules up.
    let mut ready = false;
    for _ in 0..600 {
        match native::state() {
            State::Ready => {
                ready = true;
                break;
            }
            State::Failed => return false,
            State::Idle | State::Preparing => timer(Duration::from_millis(50)).await,
        }
    }
    if !ready {
        return false;
    }
    // The native web view is made a moment after its component runs.
    for _ in 0..100 {
        let tag = tag.clone();
        if run_on_main_thread(move || native::install(&tag)).await == Ok(true) {
            return true;
        }
        timer(Duration::from_millis(50)).await;
    }
    false
}

/// Where compiling the rules is.
#[cfg(any(target_os = "macos", target_os = "linux"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Idle,
    Preparing,
    Ready,
    Failed,
}

/// The rule lists in [`RULES`]: their names and the identifiers WebKit
/// keeps their compiled rules under (with their checksum, so a new version
/// of a list is compiled again).
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn lists() -> Vec<(String, String)> {
    let Ok(mut zip) = zip::ZipArchive::new(std::io::Cursor::new(RULES)) else {
        return Vec::new();
    };
    (0..zip.len())
        .filter_map(|i| {
            let file = zip.by_index_raw(i).ok()?;
            let name = file.name().ok()?.strip_suffix(".json")?.to_owned();
            Some((name.clone(), format!("anyamp-{name}-{:08x}", file.crc32())))
        })
        .collect()
}

/// The rules of the list named `name`, as JSON.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn rules(name: &str) -> Option<String> {
    use std::io::Read;
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(RULES)).ok()?;
    let mut file = zip.by_name(&format!("{name}.json")).ok()?;
    let mut json = String::new();
    file.read_to_string(&mut json).ok()?;
    Some(json)
}

/// Whether `id` is a list's identifier of an older version of the lists.
#[cfg(target_os = "macos")]
fn stale(id: &str, current: &[(String, String)]) -> bool {
    id.starts_with("anyamp-") && !current.iter().any(|(_, c)| c == id)
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_the_blank_page_is_the_placeholder() {
        assert!(super::is_placeholder("about:blank"));
        assert!(!super::is_placeholder("https://open.spotify.com/"));
    }

    #[test]
    fn scripts_skip_the_placeholder() {
        let script = super::page_script("(function () { window.x = 1; })();");
        assert!(script.starts_with("if (location.protocol !== 'about:') {"));
        assert!(script.ends_with("}"));
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[test]
    fn the_bundled_lists_are_webkit_rules() {
        let lists = super::lists();
        let names: Vec<&str> = lists.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["easylist", "easyprivacy"]);
        for (name, id) in &lists {
            assert!(id.starts_with(&format!("anyamp-{name}-")), "{id}");
            let rules: serde_json::Value = serde_json::from_str(&super::rules(name).unwrap()).unwrap();
            let rules = rules.as_array().unwrap();
            // WebKit compiles at most 150,000 rules in a list.
            assert!((10_000..150_000).contains(&rules.len()), "{name}: {}", rules.len());
            assert!(rules.iter().all(|r| r["trigger"]["url-filter"].is_string() && r["action"]["type"].is_string()));
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn only_older_versions_are_stale() {
        let current = super::lists();
        assert!(!super::stale(&current[0].1, &current));
        assert!(super::stale("anyamp-easylist-00000000", &current));
        assert!(!super::stale("someone-else", &current));
    }
}
