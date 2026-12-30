# Anyamp design

## Language

Dark-first, quiet surfaces with one loud element per view: the brand gradient (violet → magenta → rose) on the
primary action, the play button and the hero. Content (covers, titles) carries the rest. Light mode keeps the same
hierarchy on a lavender-tinted white.

- **Targets.** Desktop (macOS) and web in the desktop idiom: compact pointer controls (28–44 pt), hover on everything
  pressable, visible focus rings, keyboard shortcuts. Web on a phone gets the tab bar.
- **Tokens.** All colors come from `theme.json` (`cssVars`, light and dark) through `src/ui/tokens.rs`. Custom roles:
  `brand-from/via/to`, `brand-foreground`, `glow`, `player`, `hover`, `pressed`, `scrim`, `success`, `warning`, and the
  sources' brand colors `spotify`, `youtube`, `local`. Skin colors in the Winamp player are data, not tokens.
- **Color themes** (`src/themes.rs`) replace the tokens at run time (`set_tokens`): `theme.json` is the default
  (Anyamp); every other theme is derived from seeds (accent, gradient, surface tint, corners, glow) for light and dark,
  with contrast enforced by the derivation. A theme also sets the radii and the `glow` number (the shell's wash).
  Colors the user picks are data: the theme previews and pickers draw them directly.
  A theme's background image (`src/backdrops.rs`) is drawn under the shell at the theme's opacity (cover-fitted); the
  sidebar lets it through at 82% while one is shown. Cards, popovers and the player bar stay opaque, so text keeps the
  contrast the derivation gave it.
  The visuals (Visualizer, DJ) draw from the theme's brand gradient (`visuals::tint`: its hue and saturation, their own
  lightness and alpha); only the DJ level meter keeps its green, amber and red.
  The Visualizer's shader effects (`src/pages/shaders.rs`: Aurora, Warp, Ribbons, Horizon) take the same
  gradient as a uniform (`brand(t)`, and `neon(t)` at full light), tone-map with ACES and dither; where the platform
  has no GPU or a program does not compile, the stage draws the canvas's Nebula instead.
- **Radii.** `radius-sm` 8 (controls, rows), `radius` 12 (toasts), `radius-lg` 18 (cards), `radius-xl` 24 (hero, panels).
- **Type.** System font. Page titles 28/700 (−0.5 tracking), section titles 19/700, body 13–14, meta 12 muted.
- **The `ui` layer** (`src/ui/`): `button` (Brand, Primary, Secondary, Ghost, Outline, Danger × Sm/Md/Lg; icon and
  `toggle_button`: outlined off, primary-filled with a filled icon on), `controls` (text field, field, segmented control with one sliding selection, dropdown, switch row, card,
  badge, artwork, empty state, spinner, page header, separator), `slider`, `toast`, `icons`, `motion`, `tokens`.
  Pages compose these and never style controls themselves. `dialog` asks before anything is deleted, in the
  platform's own alert (NSH's `AlertDialog`): Escape cancels, and Return never deletes.
- **Winamp skins** dress the Winamp player only (main window and playlist editor). Every other surface keeps the
  app's design.

## Motion tokens (`src/ui/motion.rs`)

| Token | Value | For |
|---|---|---|
| `INSTANT` | 120 ms | hover washes, color changes |
| `FAST` | 180 ms | presses, control state |
| `BASE` | 240 ms | sliding selection, glyph swaps, layout of the sidebar |
| `SLOW` | 360 ms | page, panel, toast and popup entrances |
| `SLOWER` | 500 ms | hero and cover entrances |
| `settle()` | cubic-bezier(0.22, 1, 0.36, 1) | every press and entrance |
| Waves | 40 ms apart, capped at 12 rows | lists and card grids |
| Distances | 6–10 pt rows and cards, 16 pt the bar, 40 pt Now Playing | |

Reduced motion: every `Motion` lands at its end without moving (NSH), looping animations (bars, cover breathing,
marquee, visualizer, spinner) do not start, the shader effects pause, and press scales are off.

## Motion inventory

| Screen | Change | Motion |
|---|---|---|
| Shell | Page changes | Page rises 8 pt and fades in, `SLOW`, settle (sibling sections cross-fade) |
| Shell | Sidebar narrows at < 980 pt | Width transitions, `BASE` |
| Shell | Nav item hover / press | Wash `INSTANT`; press 0.98 |
| Shell | Player mode switch | One sliding selection, `BASE`; Winamp window grows in from 0.92, `SLOW` |
| Buttons | Hover / press / focus | Wash or opacity `FAST`; press 0.96 on settle; focus ring |
| Toggles (shuffle, repeat) | On / off | Glyph color fades; the dot under it scales in, `BASE` |
| Toggle buttons (Liked songs) | On / off | Outline ↔ primary fill and border fade, `FAST`; outline icon swaps to its filled glyph |
| Play button | Play ↔ pause | Glyph swap: shrinks to 0.6 and springs back (response 260 ms, damping 0.6) |
| Player bar | Appears | Rises 16 pt, `SLOW` |
| Sliders (seek, volume) | Drag, keys | NSH's `Slider`: the thumb follows the pointer in the same frame, 1:1; it fades in on hover, keyboard focus (with a ring) and while dragged, `FAST` |
| Track lists | List opens | First 12 rows rise 6 pt in a 40 ms wave |
| Track rows | Hover / current | Wash `INSTANT`; play overlay fades in; current row shows bouncing bars |
| Track menu | Opens / closes | Grows from 0.96, slides 4 pt; leaves faster without overshoot |
| Home | Hero, tiles, source cards | Hero grows from 0.97 `SLOWER`; tiles and cards rise in a wave; tile play button rises on hover |
| Now Playing | Opens | Sheet and queue fade in `SLOW`; the cover flies from the player bar's (hero: spring, response 420 ms, damping 0.86) as the bar slides 110 pt out of view; titles rise 10 pt (+160 ms). In flight the cover rides above the titles and controls; the bar's cover hides the frame the flight starts: one cover on screen |
| Now Playing | Closes | Sheet fades `BASE`; the cover flies back to the bar's as the bar returns; the bar's cover reappears the frame it lands, the flying one hiding in the same frame. Reduced motion: no flight; the cover fades in and out in place |
| Now Playing | Playing | Cover breathes 1.0 ↔ 1.025 over 3.6 s; stops when paused |
| Now Playing | Queue ↔ Lyrics tab | One sliding selection, `BASE`; the panel's content swaps without motion |
| Now Playing | Lyrics follow the song | The sung line's color and opacity fade `BASE` (past lines 0.45, coming 0.7); the list scrolls to center it (animated; instant with reduced motion) |
| Playlists | Page, source tabs | Header rises 8 pt `SLOW`; one sliding selection for the source; tiles rise in a wave (as Home's) |
| Recently played | Page, filters | Header rises 8 pt `SLOW`; one sliding selection for the filter (All, Anyamp, a source); the list's first rows rise in a wave |
| Recently played | Sources read | The subtitle says so; Refresh dims (disabled) until they answer; new plays take their place in the list without motion |
| Recently played | Select | As every list: checkboxes slide in 8 pt `FAST`, the action bar drops in 6 pt `BASE`; removed plays leave at once |
| Recently played | Playlists played | Cards rise 8 pt `SLOW` in a wave; hover wash, press 0.98; the playing one's border and line turn primary at once (no motion: it follows the queue) |
| Player bar | Start | The kept song shows paused at its place, with no motion; Play resumes there |
| Home | Recently played row | Appears once something has played; tiles rise in a wave (as Recently added) |
| Source playlist | Opens | Header rises 8 pt `SLOW`; a spinner holds the list's place until the tracks arrive; entries removed leave at once (put back if the source refuses) |
| Visualizer | Full screen, what plays | The plate (cover, title, artist) rises 10 pt and fades in at the bottom left, `SLOW`, with the full screen; a new cover cross-fades `BASE`, the names swap at once; reduced motion: appears at once |
| Video window (YouTube) | Appears | Grows from 0.9, `SLOW`; close button fades in on hover |
| Radio | Page, tabs | Header rises 8 pt `SLOW`; Explore / Saved is one sliding selection, `BASE`; the map grows in from 0.98 `SLOWER`, the list card rises 8 pt `SLOW` (+60 ms) |
| Radio | Map drag | The map follows the pointer natively (pan values translate the canvas), 1:1; the camera takes the drag when it ends |
| Radio | Zoom (wheel) | Follows the wheel at once, about the pointer |
| Radio | Zoom buttons, country pressed, whole world, search framed, a result pressed | The camera glides `SLOW` on an ease-out (zoom in its logarithm); reduced motion: jumps |
| Radio | Station hovered / playing | Its dot grows with a ring and its name, at once; the playing one has a halo |
| Radio | Country chip, station card | Chip grows from 0.94 `BASE`; card rises 8 pt `SLOW`; both leave at once |
| Radio | Loading stations | A chip with a spinner rises 4 pt `BASE` in the map's corner |
| Radio | Station rows | First 12 rise 6 pt in a 40 ms wave; hover wash `INSTANT`; play glyph fades in over the cover `FAST`; heart press 0.9 |
| Player bar | Live stream | The seek slider gives way to a *Live* mark; its dot breathes (0.3 ↔ 1 over 1.8 s) while it plays; still with reduced motion |
| Toasts | Arrive / leave | Grow from 0.94 and fade, `SLOW`; dismiss on timer |
| Empty states | Appear | Rise 12 pt, `SLOW` |
| Segmented control | Selection | One background slides to the option, `BASE`, settle |
| Dropdown | Open / close | NSH's select popup grows from its trigger; trigger hover wash `INSTANT`; the chosen item's check swaps at once |
| Shell | Title row | NSH's `TitleBar`: the sidebar toggle and back / forward slide aside as the traffic lights come and go in full screen (180 ms ease-out); reduced motion: jumps |
| Search → Local | Songs on this computer | Listed at once from the last scan; the list grows as each folder is scanned (rows keyed by file, no rebuild); the status row's "Looking in your folders…" rises 4 pt `BASE` with a spinner, then gives way to *Look again* |
| Settings | Open at login | Row appears once the system answers; switch thumb slides `BASE` |
| Skins page | Cards | Rise in a wave; hover border to ring; active card border |
| Settings → Theme | Themes ↔ Custom | One sliding selection, `BASE`; the panel rises 6 pt, `BASE` |
| Settings → Theme | Saved themes | Join *Your themes* rising in the same wave as the presets; the ⋯ menu grows from 0.96 (as menus); a deleted card leaves at once |
| Settings → Theme | Save, name popup | Grows from 0.96 and slides 4 pt; closes on Save or Cancel |
| Settings → Theme | Surface amount slider | Thumb follows the pointer; the app's colors follow live, kept when the drag ends |
| Settings → Theme | Preset cards | Rise 8 pt in a wave; hover border to ring; press 0.98; active border and ring in primary |
| Settings → Theme | A theme is picked or edited | The whole app's colors follow at once (no cross-fade: tokens swap); dragging a color updates the app and both previews live, kept when the drag ends |
| Settings → Theme | Color picker | Grows from 0.96 and slides 4 pt in; leaves faster to 0.98 (as menus); gradient stops scale 1.1 on hover, 0.94 on press |
| Shell | Theme glow | Wash fades in, `SLOWER`, when a theme with glow is applied |
| Shell | Background image | Fades in, `SLOWER`, when a theme brings one (or it finishes loading); its opacity follows the slider live |
| Settings → Theme | Background image | The opacity row rises 4 pt, `BASE`, when an image is chosen; the thumbnail swaps in place |
| Winamp | Marquee | Scrolls a skin pixel at a time (stepped) when the title does not fit |
| Winamp | Visualizer | 19 bars in the skin's colors loop at their own paces while playing; fall to rest on pause |
| Winamp | Time | Digits blink every 500 ms while paused, as Winamp does |
| Winamp | Buttons | Pressed sprite shows while pressed (the skin's own press state) |
| Winamp | Shade | Height transitions to the title bar, `BASE` |
| Loading | Search, skins | Spinner turns (900 ms linear loop) |
