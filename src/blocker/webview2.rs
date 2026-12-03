//! Browser arguments for the app's WebView2s (Windows). NSH creates its
//! environments with no options, so WebView2 reads them from
//! `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS`, set once at start:
//!
//! - Refused hosts: WebView2 takes no content filter from the app (NSH
//!   keeps its web views to itself), so every WebView2 of the app starts
//!   with a browser argument mapping the hosts the lists block whole to
//!   nothing (`--host-resolver-rules`): their requests fail before they
//!   are sent.
//! - Playback the app starts: the hidden pages play what the app asks, by
//!   script, never after a press in the page itself. Chromium's autoplay
//!   policy pauses such media (a video started, or unmuted, without the
//!   user's gesture in the page: YouTube stops a few seconds in), which
//!   WebKit's web views on macOS and Linux do not.

/// The hosts, one per line (`tools/blocklists`).
const HOSTS: &str = include_str!("../../assets/blocker/hosts.txt");

const VARIABLE: &str = "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS";

const AUTOPLAY: &str = "--autoplay-policy=no-user-gesture-required";

/// Sets the browser arguments, before the first web view starts.
pub(super) fn init() {
    let theirs = std::env::var(VARIABLE).unwrap_or_default();
    let mut arguments: Vec<String> = Vec::new();
    // Arguments the user set themselves come first, and win.
    if !theirs.trim().is_empty() {
        arguments.push(theirs.trim().to_owned());
    }
    if !theirs.contains("--autoplay-policy") {
        arguments.push(AUTOPLAY.to_owned());
    }
    let rules = rules(HOSTS);
    if !rules.is_empty() && !theirs.contains("--host-resolver-rules") {
        arguments.push(format!("--host-resolver-rules=\"{rules}\""));
    }
    let value = arguments.join(" ");
    if value == theirs.trim() {
        return;
    }
    // SAFETY: on Windows the environment is the process's, set and read
    // through `SetEnvironmentVariableW` / `GetEnvironmentVariableW`, which
    // are thread-safe; it is set once, at start, before any web view.
    unsafe { std::env::set_var(VARIABLE, value) };
}

/// `MAP host ~NOTFOUND` and `MAP *.host ~NOTFOUND` for each host.
fn rules(hosts: &str) -> String {
    hosts
        .lines()
        .map(str::trim)
        .filter(|h| !h.is_empty() && !h.starts_with('#'))
        .flat_map(|h| [format!("MAP {h} ~NOTFOUND"), format!("MAP *.{h} ~NOTFOUND")])
        .collect::<Vec<_>>()
        .join(",")
}
