//! Refused hosts (Windows): WebView2 takes no content filter from the app
//! (NSH keeps its web views to itself), so every WebView2 of the app starts
//! with a browser argument mapping the hosts the lists block whole to
//! nothing (`--host-resolver-rules`): their requests fail before they are
//! sent. NSH creates its environments with no options, so WebView2 reads
//! the arguments from `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS`.

/// The hosts, one per line (`tools/blocklists`).
const HOSTS: &str = include_str!("../../assets/blocker/hosts.txt");

const VARIABLE: &str = "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS";

/// Sets the browser argument, before the first web view starts.
pub(super) fn init() {
    let rules = rules(HOSTS);
    if rules.is_empty() {
        return;
    }
    let argument = format!("--host-resolver-rules=\"{rules}\"");
    // Arguments the user set themselves come first.
    let value = match std::env::var(VARIABLE) {
        Ok(theirs) if theirs.contains("--host-resolver-rules") => return,
        Ok(theirs) if !theirs.trim().is_empty() => format!("{theirs} {argument}"),
        _ => argument,
    };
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
