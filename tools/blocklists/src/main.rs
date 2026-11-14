//! Turns filter lists (EasyList, EasyPrivacy) into what Anyamp bundles in
//! `assets/blocker/`:
//!
//! - `rules.zip`: `rules.json`, a WebKit content blocker (the format of
//!   Safari's content blockers), which macOS (`WKContentRuleList`) and
//!   Linux (WebKitGTK's `UserContentFilter`) compile and apply to every
//!   request a page makes.
//! - `hosts.txt`: hosts to refuse outright, for Windows, where WebView2
//!   only takes them as a browser argument (`--host-resolver-rules`), so
//!   the list has to stay short.
//!
//! Anyamp's web views only ever show a few sites (Spotify's and YouTube's
//! web apps and YouTube's embedded player), so the rules that apply only
//! to other sites are left out, and only network rules are kept: the pages
//! are hidden, so hiding their elements would do nothing.
//!
//! ```sh
//! cargo run --release -- <list.txt>... <out dir>
//! ```

use std::{collections::BTreeSet, fs, io::Write, path::PathBuf};

use adblock::{
    Engine,
    content_blocking::{CbRule, CbType},
    lists::{FilterSet, ParseOptions, RuleTypes},
    request::Request,
};

/// The sites Anyamp's web views show.
const SITES: &[&str] = &["spotify.com", "youtube.com", "youtube-nocookie.com"];

/// Hosts these sites need to work: never refused by host on Windows, where
/// a host is refused whole, whatever the path (the WebKit rules still
/// block their tracking paths).
const ESSENTIAL: &[&str] = &[
    "spotify.com",
    "spotifycdn.com",
    "scdn.co",
    "spotify.map.fastly.net",
    "youtube.com",
    "youtube-nocookie.com",
    "googlevideo.com",
    "ytimg.com",
    "ggpht.com",
    "google.com",
    "gstatic.com",
    "googleapis.com",
    "googleusercontent.com",
    "recaptcha.net",
];

/// The ad and tracking networks most pages call, first on Windows' short
/// list (each only if the lists block it).
const MAJOR: &[&str] = &[
    "doubleclick.net",
    "googlesyndication.com",
    "googleadservices.com",
    "googletagservices.com",
    "google-analytics.com",
    "googletagmanager.com",
    "adservice.google.com",
    "pagead2.googlesyndication.com",
    "imasdk.googleapis.com",
    "scorecardresearch.com",
    "quantserve.com",
    "quantcount.com",
    "adnxs.com",
    "amazon-adsystem.com",
    "criteo.com",
    "criteo.net",
    "taboola.com",
    "outbrain.com",
    "hotjar.com",
    "hotjar.io",
    "mixpanel.com",
    "segment.io",
    "branch.io",
    "app-measurement.com",
    "connect.facebook.net",
    "bat.bing.com",
    "clarity.ms",
    "adsrvr.org",
    "rubiconproject.com",
    "pubmatic.com",
    "openx.net",
    "casalemedia.com",
    "moatads.com",
    "adform.net",
    "smartadserver.com",
    "teads.tv",
    "3lift.com",
    "sharethrough.com",
    "media.net",
    "chartbeat.com",
    "chartbeat.net",
    "bam.nr-data.net",
    "doubleverify.com",
    "adsafeprotected.com",
    "imrworldwide.com",
    "omtrdc.net",
    "demdex.net",
    "everesttech.net",
    "krxd.net",
    "bluekai.com",
    "mathtag.com",
    "bidswitch.net",
    "rlcdn.com",
    "agkn.com",
    "tapad.com",
    "liadm.com",
    "crwdcntrl.net",
    "exelator.com",
    "yieldmo.com",
    "adition.com",
    "serving-sys.com",
    "flashtalking.com",
    "innovid.com",
    "spotxchange.com",
    "springserver.com",
    "tremorhub.com",
    "lijit.com",
    "sovrn.com",
    "contextweb.com",
    "indexww.com",
    "33across.com",
    "gumgum.com",
    "zemanta.com",
    "adroll.com",
    "quantcast.com",
    "advertising.com",
    "yahoo.net",
    "ads.yahoo.com",
    "analytics.yahoo.com",
    "ads.linkedin.com",
    "px.ads.linkedin.com",
    "analytics.tiktok.com",
    "ads-api.tiktok.com",
    "ads.pinterest.com",
    "ct.pinterest.com",
    "sc-static.net",
    "tr.snapchat.com",
    "ads-twitter.com",
    "static.ads-twitter.com",
    "analytics.twitter.com",
    "braze.com",
    "appsflyer.com",
    "adjust.com",
    "kochava.com",
    "onesignal.com",
    "fullstory.com",
    "mouseflow.com",
    "crazyegg.com",
    "luckyorange.com",
    "inspectlet.com",
    "heapanalytics.com",
    "amplitude.com",
    "optimizely.com",
    "newrelic.com",
    "js-agent.newrelic.com",
    "omniture.com",
    "2o7.net",
    "adobedtm.com",
    "tealiumiq.com",
    "tiqcdn.com",
    "cookielaw.org",
    "onetrust.com",
];

/// Windows' budget for its hosts, in characters of the browser argument
/// (the command line of WebView2's browser process holds 32,767 at most,
/// and has its own arguments too).
const WINDOWS_BUDGET: usize = 24_000;

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let Some(out) = args.pop().map(PathBuf::from) else {
        eprintln!("usage: anyamp-blocklists <list.txt>... <out dir>");
        std::process::exit(2);
    };
    if args.is_empty() {
        eprintln!("usage: anyamp-blocklists <list.txt>... <out dir>");
        std::process::exit(2);
    }
    let lists: Vec<String> = args.iter().map(|p| fs::read_to_string(p).unwrap_or_else(|e| panic!("{p}: {e}"))).collect();
    let opts = || ParseOptions { rule_types: RuleTypes::NetworkOnly, ..ParseOptions::default() };

    // WebKit's rules: a rule list per filter list, as WebKit takes up to
    // 150,000 rules in one.
    fs::create_dir_all(&out).expect("the out dir");
    let mut zip = zip::ZipWriter::new(fs::File::create(out.join("rules.zip")).expect("rules.zip"));
    let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (path, list) in args.iter().zip(&lists) {
        let mut set = FilterSet::new(true);
        set.add_filter_list(list.clone(), opts());
        let (rules, _) = set.into_content_blocking().expect("convert the list");
        let total = rules.len();
        let mut rules: Vec<CbRule> = rules.into_iter().filter(applies_here).collect();
        // WebKit applies a list's rules in order: its exceptions
        // (ignore-previous-rules) go last, so they undo the blocks before
        // them.
        rules.sort_by_key(|r| matches!(r.action.typ, CbType::IgnorePreviousRules));
        let json = serde_json::to_string(&rules).expect("rules as JSON");
        let name = PathBuf::from(path).file_stem().expect("a list's name").to_string_lossy().into_owned();
        zip.start_file(format!("{name}.json"), options).expect("a rule list");
        zip.write_all(json.as_bytes()).expect("a rule list");
        eprintln!("WebKit, {name}: {} of {total} rules ({} KB of JSON)", rules.len(), json.len() / 1024);
    }
    zip.finish().expect("rules.zip");

    // Windows' hosts: the major networks first, then every host the lists
    // block whole, as long as they fit.
    let mut set = FilterSet::new(false);
    for list in &lists {
        set.add_filter_list(list.clone(), opts());
    }
    let engine = Engine::new_with_filter_set(set);
    // Blocked whole (from any page), and with no exception on our sites (a
    // host is refused there whatever the path).
    let check = |host: &str, page: &str| {
        Request::new(&format!("https://{host}/"), page, "script", "GET").map(|r| engine.check_network_request(&r))
    };
    let blocked = |host: &str| {
        check(host, "https://example.org/").is_ok_and(|r| r.should_block())
            && SITES.iter().all(|site| {
                check(host, &format!("https://www.{site}/")).is_ok_and(|r| r.exception.is_none())
            })
    };
    let mut hosts: Vec<String> = Vec::new();
    let mut seen = BTreeSet::new();
    let mut used = 0;
    let candidates = MAJOR.iter().map(|h| h.to_string()).chain(whole_hosts(&lists));
    for host in candidates {
        if essential(&host) || !seen.insert(host.clone()) || covered(&hosts, &host) || !blocked(&host) {
            continue;
        }
        // `MAP <host> ~NOTFOUND,MAP *.<host> ~NOTFOUND,`
        let cost = 2 * (host.len() + 15) + 2;
        if used + cost > WINDOWS_BUDGET {
            break;
        }
        used += cost;
        hosts.push(host);
    }
    let mut text = String::from(
        "# Hosts Anyamp's web views refuse on Windows (generated by tools/blocklists from EasyList and EasyPrivacy).\n",
    );
    for host in &hosts {
        text.push_str(host);
        text.push('\n');
    }
    fs::write(out.join("hosts.txt"), text).expect("hosts.txt");
    eprintln!("Windows: {} hosts ({used} characters)", hosts.len());
}

/// Whether `rule` can apply to a page of one of [`SITES`].
fn applies_here(rule: &CbRule) -> bool {
    let ours = |domains: &Vec<String>| {
        domains.iter().any(|d| {
            let d = d.trim_start_matches('*');
            SITES.iter().any(|site| d == *site || d.ends_with(&format!(".{site}")) || site.ends_with(&format!(".{d}")))
        })
    };
    let t = &rule.trigger;
    if t.if_domain.as_ref().is_some_and(|d| !ours(d)) {
        return false;
    }
    if t.if_top_url.as_ref().is_some_and(|urls| !urls.iter().any(|u| SITES.iter().any(|s| u.contains(s)))) {
        return false;
    }
    true
}

/// Whether `host` is one of [`ESSENTIAL`]'s or under one.
fn essential(host: &str) -> bool {
    ESSENTIAL.iter().any(|e| host == *e || host.ends_with(&format!(".{e}")))
}

/// Whether `host` is under one of `hosts` already.
fn covered(hosts: &[String], host: &str) -> bool {
    hosts.iter().any(|h| host.ends_with(&format!(".{h}")))
}

/// The hosts the lists block whole (`||host^`, with no options), shortest
/// first: a parent covers its subdomains.
fn whole_hosts(lists: &[String]) -> Vec<String> {
    let mut hosts: Vec<String> = lists
        .iter()
        .flat_map(|l| l.lines())
        .filter_map(|line| line.strip_prefix("||")?.strip_suffix('^'))
        .filter(|h| !h.is_empty() && h.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-') && h.contains('.'))
        .map(str::to_ascii_lowercase)
        .collect();
    hosts.sort_by(|a, b| a.len().cmp(&b.len()).then_with(|| a.cmp(b)));
    hosts.dedup();
    hosts
}
