# Anyamp

A music player for local files and any provider through plugins, with playlists, classic and modern Winamp skins,
color themes (presets, or your own) in system/light/dark, in English, Spanish, Brazilian Portuguese and Simplified Chinese. Built in Rust with
[Native Shell (NSH)](https://github.com/longbridge/nsh): native AppKit on macOS, HTML on the web.

## Run

```sh
nsh run                 # macOS window
nsh run --target web    # in the browser (needs `llvm-ar` on PATH: export PATH="/opt/homebrew/opt/llvm/bin:$PATH")
cargo test              # unit tests and headless UI flows
nsh package --target macos --sign -   # .app in .nsh/out (signed ad hoc)
nsh package --target web     # static site in .nsh/out
scripts/deploy-web.sh        # build the web version and publish it to Cloudflare Pages (https://anyamp.pages.dev)
scripts/release.sh           # build macOS, Windows and Linux, sign and publish the update (below)
```

Anyamp builds with NSH 0.12.0 from crates.io, and the `nsh` CLI must be the same release (`nsh --version` shows it;
`curl -fsSL https://nsh.dev/install.sh | NSH_VERSION=v0.12.0 sh` installs it). Upgrade the CLI and the `nsh-*` crates in
`Cargo.toml` together. The web target also needs the `wasm-bindgen` CLI at `Cargo.lock`'s version
(`cargo install wasm-bindgen-cli --version 0.2.131 --locked`). NSH's runners take
exactly the platform-crate features `Cargo.toml` turns on (`svg`, `updater`, `net`, `media`, ...), so a runtime
feature the app needs is listed there.

## Releases and updates

The desktop apps update themselves with NSH's updater (`nsh.json` `"updater"`): a little after it starts and every
six hours the app reads `latest.json` from the `anyamp-releases` R2 bucket
(`https://anyamp-updates.brunocalou.com`; 0.2.0 reads the same bucket through its r2.dev address,
`https://pub-5380f9eedafb4ac4ade6d82bf3cddd8c.r2.dev`), checks its signature against the `publicKey` it was built with,
and NSH's update window offers the new version (Install Update, Skip This Version, Remind Me Later, or automatic
updates). Settings → *Check for updates* asks at once. The bucket is public to read and writable only with the
Cloudflare account's credentials.

To release:

1. Raise `version` (semver) and `build` in `nsh.json`, and `version` in `Cargo.toml`.
2. Write `release-notes/<version>.md`, and `release-notes/<version>.<es|pt-BR|zh>.md` for the other languages,
   as plain text under 600 characters: apps up to 0.2.2 show them in the system's alert, which cuts them there and
   shows Markdown raw (from 0.2.3 NSH's update window shows them whole, as Markdown). `release.sh` checks it.
3. Run `scripts/release.sh` (`--dry-run` builds and signs without publishing). On this Mac it builds macOS, cross-builds
   Windows, and builds Linux x86_64 in a Docker container (`scripts/linux/`), signs the manifest with the release key
   (`~/.config/anyamp/update.secret`, or `ANYAMP_UPDATE_KEY`), adds patches from the published version, uploads the
   archives to `releases/<version>/` and `latest.json` last. It also makes a macOS disk image, refreshes the
   website's downloads (`downloads/Anyamp-macos.dmg`, `Anyamp-windows-x86_64.zip`, `Anyamp-linux-x86_64.tar.gz`) and
   rebuilds the website ([anyamp.brunocalou.com](https://anyamp.brunocalou.com), the `Anyamp-Site` repository on
   Cloudflare Pages) so it shows the new version.

Keep the release key safe and backed up: installed apps only accept updates signed with it. The builds are not signed
with a Developer ID (macOS) or a code-signing certificate (Windows), so Gatekeeper and SmartScreen may warn on first
launch; the Windows executable shows the default icon (icons are embedded only when packaging on Windows).

## What's inside

| Area | Where |
|---|---|
| Plugins (sources) | `src/plugins/`: `Plugin` trait; `local`, `spotify`, `applemusic`, `youtube`, `soundcloud`, `radio`. Add a provider by implementing `Plugin` and listing it in `plugins::all()` |
| Secrets | `src/secrets.rs`: macOS Keychain (`keyring`), Windows Credential Manager, Linux Secret Service; web: AES-GCM in IndexedDB under a non-extractable WebCrypto key |
| OAuth | `src/plugins/oauth.rs`: PKCE; loopback redirect `http://127.0.0.1:43821/callback` on desktop, the app's page on the web |
| Player | `src/player/`: queue, shuffle/repeat, one session per track on the plugin's engine (audio player, embedded web player, remote device) |
| Library & playlists | `src/library.rs`, persisted in NSH storage |
| Recently played | `src/history.rs` (plays, the sources' histories merged), `pages/history.rs` |
| Source playlists | `src/remote.rs` (read, cached, imported, edited), `pages/playlists.rs`, `pages/remote_playlist.rs`; each plugin says what it can do (`PlaylistCaps`) |
| Lyrics | `src/lyrics.rs`: LRCLIB, timed lines in Now Playing's Lyrics tab |
| Radio | `src/radio/` (Radio Browser, saved stations, the world map's data and camera), `plugins/radio.rs`, `pages/radio.rs` |
| Winamp skins | `src/skins/`: `.wsz` parsing, sprites, install/activate/delete; files copied to `<app data>/Skins/` (web: IndexedDB) |
| Modern skins | `src/wal/`: `.wal` XML, MAKI bytecode interpreter, object engine; drawn by `src/pages/modern.rs` |
| UI layer | `src/ui/`: tokens, motion, icons, buttons, controls, slider, toasts |
| Pages | `src/pages/`: home, search, library, playlist, sources, skins, settings, modern player bar, Now Playing, Winamp player |
| i18n | `locales/en.json`, `locales/pt-BR.json` |
| Theme | `theme.json` (light and dark tokens, the default theme); `src/themes.rs` (presets, custom themes, share codes) |
| Design | `DESIGN.md` (standards, motion inventory) |

## Themes

Settings → Theme picks the app's colors: nine presets (Anyamp, Heavy Metal, Frutiger Aero, Synthwave, Late Night Jazz,
Vinyl Café, Evergreen, Bubblegum, Studio) or your own. A theme is a few seeds: an accent, the brand gradient's three
stops, the surface color and how much of it the surfaces take (a slider: 0% is neutral gray, 100% makes the
background that exact color), the corners (Sharp, Soft, Round) and an optional
glow behind the top of the pages. `src/themes.rs` grows them into every token of `theme.json` for light and for dark,
so Appearance still picks between the two, and keeps text and buttons readable (unit-tested over the presets, random themes and
every hue at every tint). The editor previews both appearances side by side; any preset can be copied into it with its pencil.
**Save** names the theme and adds it to *Your themes* above the presets; each saved theme's ⋯ menu opens it in the editor
(*Save changes* writes back to it, *Save as new* makes another) or deletes it (after asking; a theme in use keeps its
look as your custom theme).
A theme can also have a **background image** (PNG, JPEG, WebP or BMP) behind the sidebar and the pages, with an opacity
slider. The picture is kept on this device (`<data>/Backdrops/`, IndexedDB on the web), shrunk to at most 2560 px a
side when shown, and deleted once no theme uses it (`src/backdrops.rs`).
Share copies the theme as a line of text (`Anyamp theme: #EC4899, #F72585, #7209B7, #4CC9F0, #6D28D9, 55%, soft,
glow`), without its background image; Import reads one from the clipboard; Surprise me rolls a random, coherent one.

## Playlists

**Playlists** shows every playlist: Anyamp's own, and for each source that has them (Spotify, Apple Music, YouTube and SoundCloud on the
desktops) the user's playlists there and the rows the source suggests (Spotify's home page; Apple Music's charts; YouTube's mixes; SoundCloud's Discover). A
source's playlist plays, shuffles, imports into Anyamp (a playlist that can then take tracks from any source;
importing again adds what it lacks), and is saved or removed at the source. Where the source allows it, the user
adds and removes its tracks (any track's ⋯ menu lists the user's editable playlists at that track's source), and
makes, renames and deletes playlists (YouTube). A new source joins by implementing `Plugin`'s playlist methods.

## Recently played

**Recently played** (⌘Y) lists every play, newest first: what Anyamp played (recorded once it starts playing),
and what Spotify and YouTube remember the user played there, in Anyamp or in their own apps (`src/history.rs`).
A play Anyamp made that the source also reports is matched to Anyamp's record (same track, or same title and artist,
at about the same time), so it shows once. Spotify's recently played gives the last 50 tracks with their times;
YouTube's watch history (signed in, on the desktops) gives the day only, so those plays show the day and sit under the
newer ones of that day. The sources are read when the page opens (at most every two minutes) and with *Refresh*.
Filters split the timeline: *Anyamp* is what played here; a source is what played from it, here or there. Rows
select as in every list, to play, queue, add to a playlist or a new one, save to the library or remove. A removed
play the source also remembers stays hidden, so the next read does not bring it back. A source joins by implementing
`Plugin::recently_played`.
Above the plays, *Playlists played* lists the playlists Anyamp played from (its own and the sources'), each once, the
last first: pressed, one opens; its ▶ plays it again. The one the queue plays now is outlined. Each play keeps the
playlist it came from (`PlayedFrom` in `src/model.rs`); an Anyamp playlist since deleted is left out.

## Picking up where you left off

The queue, its current song, the playlist it plays and the place in the song are kept as they change
(`anyamp.player.queue`, and `anyamp.player.position` every 5 s of play and on pause). On the next start the queue comes
back paused on that song at that place; Play resumes there (the session seeks once the engine plays). A seek before
pressing Play moves where it starts.

## Lyrics

Now Playing's **Lyrics** tab shows the current track's words from [LRCLIB](https://lrclib.net), an open lyrics
database, for any source: timed lines follow the song (a line pressed plays from there), else the plain text. A
video's title is cleaned up first ("Artist - Song [Official Video]").

## Radio

**Radio** (⌘⇧R) plays live stations from [Radio Browser](https://www.radio-browser.info), a free directory kept by
its community. *Explore* is a world map: drag to move it, scroll (or the + / − buttons) to zoom, the globe to see the
whole world again. Countries are shaded by how many stations they have; each dot is a station (the world's most played
load first, and a place's own as the map comes close to it). A dot pressed plays its station; a country pressed shows
its stations and the map goes to it. Beside the map, the list follows what the map looks at, a country, or a search
(by name or genre, which also frames its stations on the map). A row pressed plays its station with the list as the
queue, so next and previous change stations. The heart keeps a station under *Saved* (`anyamp.radio.saved`).

Stations are a source like the others (`plugins/radio.rs`): Search finds them too, and they go in the queue, the
history and playlists. A station plays live in the platform's player (`AVPlayer` on macOS, an `<audio>` element on the
web): it has no length, the bar shows *Live* instead of the seek slider, seeking does nothing, and the queue does not
resume it where it was. The equalizer does not reach it. macOS allows plain-HTTP streams (`NSAllowsArbitraryLoadsForMedia`);
a web build served over HTTPS cannot play `http://` streams (the browser blocks mixed content).

The map is Natural Earth's 1:110m countries (public domain), packed into `assets/radio/world.bin` by
`tools/worldmap/build.py` and drawn on a canvas in Web Mercator. Radio Browser's server list comes from
`all.api.radio-browser.info`; a request that fails moves on to the next server. A station played is reported to it
(`/json/url`), as it asks clients to.

## Media keys

The keyboard's play/pause, next and previous keys control Anyamp. On macOS Anyamp registers with the system's Now
Playing (`MPRemoteCommandCenter`), which also shows the track in Control Center and lets it seek; on the web the
browser's Media Session does the same. Windows' media controls and Linux's MPRIS go through NSH's media session: they show
the track and play, pause and stop it (it has no next, previous or seeking yet).

## Sources

- **Local files**: add songs (*Add music*) or whole folders (*Add folder*, on the desktops) (tags and covers are read with `lofty`). On the desktops, Search's Local tab also
  lists every song in your home folder (Music, Downloads, Desktop, Documents and their subfolders; hidden, system and
  code folders and files under 100 KB are skipped), found in the background and kept between runs. On the web, files are copied into the
  browser's IndexedDB.
- **Spotify** (macOS): *Sign in to Spotify* opens Spotify's own sign-in page in a window; no developer app or key.
  Spotify's web player then runs hidden in Anyamp (`src/plugins/webapp.rs`): it plays the music (Premium needed), and
  search and your liked songs come from the web player's own queries. Anyamp drives its controls (play, pause, seek,
  volume) and reads where it is.
- **YouTube** (macOS): search works with no account; *Sign in to YouTube* (Google's own page) adds your liked videos.
  YouTube's site runs hidden in Anyamp: search uses the site's own API from its page, and tracks play in its watch page.
- **Apple Music** (macOS): search and the charts' playlists work with no account, and a song plays Apple's 30-second
  preview. *Sign in to Apple Music* (Apple's own sign-in, in Apple Music's page) plays whole songs (a subscription is
  needed) and adds your library and playlists. Apple Music's web player runs hidden in Anyamp
  (`src/plugins/applemusic.rs`): Anyamp uses the MusicKit instance it runs on for the catalog, the library and
  playback (its own autoplay off, so Anyamp's queue decides what follows).
- **SoundCloud** (macOS): search and the Discover page's selections work with no account; *Sign in to SoundCloud*
  (SoundCloud's own page) adds your likes, playlists and listening history. SoundCloud's site runs hidden in Anyamp
  (`src/plugins/soundcloud.rs`): its own API, called from its page with the page's client id and session, finds the
  tracks, and the page plays the stream SoundCloud's player would (MP3, or HLS; never an encrypted one). Go+ tracks
  play their 30-second preview without a subscription.
- **On the web** a page cannot host or script another site's page, so it cannot search those sites the way the
  desktop app does. **Paste a link** in Search instead: a Spotify track, a YouTube video or a SoundCloud track becomes
  the same track that source's search gives (named from the provider's oEmbed answer, which needs no key), and plays in
  the provider's own embedded player (`src/plugins/links.rs`, `src/plugins/embeds.rs`). Anyamp speaks each player's
  message protocol to play, pause and seek, and follows its reports for the position, the length and the end. Spotify's
  embed plays 30-second previews unless the browser is signed in to Spotify. The keys stay
  optional, for search: Spotify with your own app's client ID (then it plays through Spotify Connect on one of your
  devices) and YouTube with a Data API v3 key. Apple Music plays in the desktop app only.

Ads and trackers are blocked in these pages (`src/blocker/`), from EasyList and EasyPrivacy, as Brave does: on macOS
and Linux the lists are a WebKit content blocker (`assets/blocker/rules.zip`, compiled once and kept by WebKit) applied
to every request a page makes; each web view waits on `about:blank` until its rules are in. On Windows, WebView2 takes
no filter from the app, so the few hundred hosts the lists block whole (`assets/blocker/hosts.txt`) are refused by name
(`--host-resolver-rules`). YouTube's video ads come from its own servers with the video, so its page script
(`src/plugins/youtube.rs`) also takes the ad slots out of the player's data, and skips any ad that plays anyway, muted.
Refresh the lists with
`tools/blocklists/update.sh` (EasyList and EasyPrivacy are © The EasyList authors, under GPLv3 or CC BY-SA 3.0).

Debug builds can check the hidden web apps from the command line:
`ANYAMP_PROBE="spotify:daft punk,youtube:daft punk,youtube-play:<video id>" RUST_LOG=info nsh run` logs the search
results and the playback state; `recent:spotify` (or `youtube`) logs what the source reports as recently played, and
`eval:spotify` runs the script in `ANYAMP_EVAL` in that page and logs the answer.

## Winamp skins

Install `.wsz` (classic) or `.wal` (modern) files from Skins → *Install skin…* or by dropping them on the window. Switch players with the
Modern / Winamp control in the sidebar, the bolt button in the player bar, or ⌘⇧W. The skin dresses only the player.

On macOS the Winamp player is a window of its own with no system frame: the skin is the frame, shaped by the skin's
`region.txt`, moved by its title bars, kept where you leave it. On the web it floats over the page. It has the classic
main window, equalizer and playlist editor, docked, and every classic control works:

- **Main window:** transport, eject (open files), position, volume, balance, shuffle, repeat, EQ/PL toggles, time
  (click for remaining), kbps/kHz and mono/stereo from the file, scrolling title, visualizer (click: spectrum →
  oscilloscope → off), window shade (button or double-click the title bar), minimize, close (back to modern).
- **Clutterbar:** O options menu, A always on top, I file info, D double size, V visualization menu.
- **Equalizer:** on, auto (remembers settings per track), presets (Winamp's built-in ones), preamp, 10 bands
  (60 Hz–16 kHz), +12/0/−12 dB shortcuts, the curve graph, window shade with volume and balance.
- **Playlist editor:** the queue, click/shift/⌘ selection, double-click to play, wheel and scroll bar, running time,
  mini transport, resize corner, window shade, and the skin's own Add / Remove / Select / Misc / List popout menus.

The equalizer, balance and visualizer act on Anyamp's own audio engine (`src/audio/`): on macOS a decode thread
(symphonia) feeds the output device (cpal) through the preamp, ten filters, balance and volume, with an FFT for the
spectrum; on the web the same chain is a Web Audio graph. Spotify and YouTube
play in their own web players, so the equalizer cannot reach them. The visualizers still hear them: a Core Audio
process tap on macOS (`src/audio/tap.rs`, after the user allows audio capture), WASAPI loopback of the output device
on Windows (`src/audio/loopback.rs`, the device's whole mix, no permission); elsewhere their visualizer moves on its own.

### Modern skins (`.wal`)

Modern skins are Wasabi XML (containers, layouts, groups, layers, buttons, sliders, texts, visualizers...) driven by
compiled MAKI scripts. Anyamp runs them itself (`src/wal/`):

- `archive.rs`, `xml.rs`: the zip and its XML, includes expanded, read leniently, paths case-insensitive.
- `model.rs`, `system.rs`: resources (bitmaps, bitmap and TrueType fonts, colors, aliases), groupdefs and XUI tags,
  containers; under them Anyamp's own system definitions (window frames, title bars, standard buttons and sliders,
  drawn in code), which a skin overrides by id.
- `maki/`: the `.maki` format, values with the bytecode's conversion rules, the standard classes' interface.
- `engine/`: the object tree (layout math, `relat`, groups and XUI instances, `sendparams`), the bytecode
  interpreter with events, timers, target animations, and the standard methods scripts call (System, GuiObject,
  Group, Layout, Container, Button, Slider, Text, AnimatedLayer, Timer, List, PopupMenu, Config...).
- `src/pages/modern.rs` draws it: each shown container is a frameless, transparent window on macOS (side by side over
  the page on the web), shaped by the skin's alpha; widgets take the pointer only on their opaque pixels.

Skins' buttons, sliders (seek, volume, balance, EQ bands and preamp), texts (title, time, info), status and the
visualizer follow the player, and their scripts hear its events. The playlist editor a skin hosts shows Anyamp's
queue. Tested with HeadAMP, Winamp Modern, Simple Modern, Winamp Zune, Bento, Big Bento, WMP11, MMD3, Nokia, Fifi and
Classix (`WAL_CORPUS=<folder of .wal files> cargo test wal` runs them all headless).

The implementation follows behavioral specifications written from studying the format; no Winamp code is used.

Not supported: color themes (gamma sets) are not applied; hosted media library, video and AVS windows are empty;
script popup menus close at once (a script waits for the choice, the UI cannot); a skin's custom mouse cursors are
ignored because NSH has no custom cursors.

## License

Anyamp © 2026 Bruno Calou, under [CC BY-NC-SA 4.0](LICENSE)
(Creative Commons Attribution-NonCommercial-ShareAlike 4.0 International). You may use, share and change it if you:

- give credit and link to the license,
- do not use it for commercial purposes, and
- share what you make from it under this same license.

For anything else, ask: the author can grant other terms.

Not covered, each under its own terms: the ad and tracker lists in `assets/blocker/` (© The EasyList authors, GPLv3 or
CC BY-SA 3.0), the crates Anyamp is built with, and the Winamp skins you load, which belong to their authors.
