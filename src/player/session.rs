//! A session plays one track with its plugin's engine, takes the player's
//! commands, and reports status and position. The host starts one per
//! track; starting the next drops the last (its audio player closes when
//! dropped).

use std::{
    cell::Cell,
    future::{Future, poll_fn},
    task::Poll,
    time::Duration,
};

use nsh_core::prelude::*;

use super::{Command, Embed, Status, poll_command};
use crate::{
    model::Track,
    plugins::{self, Engine, Plugin, RemoteCommand},
};

thread_local! {
    /// When the embedded player's bridge last reported (ms), and for which
    /// session: the web cannot run the bridge in another site's frame, so
    /// a session without reports keeps time itself.
    static BRIDGE: Cell<(u64, u64)> = const { Cell::new((0, 0)) };
}

fn now_ms() -> u64 {
    nsh_core::time::unix_ms() as u64
}

/// The bridge of session `session` reported.
pub(crate) fn bridge_reported(session: u64) {
    BRIDGE.with(|b| b.set((session, now_ms())));
}

fn bridge_alive(session: u64) -> bool {
    BRIDGE.with(|b| {
        let (s, at) = b.get();
        s == session && now_ms().saturating_sub(at) < 3000
    })
}

/// The next command, or `None` after `timeout`.
async fn command_or(timeout: Duration) -> Option<Command> {
    let mut waiting = Box::pin(timer(timeout));
    poll_fn(|cx| {
        if let Poll::Ready(command) = poll_command(cx) {
            return Poll::Ready(Some(command));
        }
        waiting.as_mut().poll(cx).map(|_| None)
    })
    .await
}

/// Plays `track` until it ends, fails, or the session is dropped.
pub(crate) async fn run(track: Track, session: u64) {
    let Some(plugin) = plugins::by_id(&track.source) else {
        super::report_error(t!("player.unknown_source", source = track.source));
        return;
    };
    if !plugin.can_play() {
        super::report_error(t!("player.plugin_not_ready", name = plugin.name()));
        return;
    }
    match plugin.engine() {
        Engine::Audio => audio(plugin, track).await,
        Engine::Embed => embedded(plugin, track, session).await,
        Engine::Remote => remote(plugin, track).await,
    }
}

/// Lets a `blob:` URL go when the session does.
struct BlobGuard(String);

impl Drop for BlobGuard {
    fn drop(&mut self) {
        #[cfg(target_arch = "wasm32")]
        if self.0.starts_with("blob:") {
            crate::web::revoke(&self.0);
        }
        #[cfg(not(target_arch = "wasm32"))]
        let _ = &self.0;
    }
}

/// Stops the engine when the session goes (a newer one keeps it).
struct EngineGuard(u64);

impl Drop for EngineGuard {
    fn drop(&mut self) {
        crate::audio::stop_if(self.0);
    }
}

async fn audio(plugin: &'static dyn Plugin, track: Track) {
    let src = match plugin.stream(&track).await {
        Ok(src) => src,
        Err(e) => return super::report_error(e),
    };
    let _guard = BlobGuard(src.clone());
    if track.is_video() {
        return video(src).await;
    }
    // A live stream plays in the platform's player: Anyamp's engine reads
    // files (and, on the web, would hear silence from another site's
    // stream through Web Audio).
    let live = super::is_live_track(&track);
    if crate::audio::plays(&src) && !live {
        return engine(&src).await;
    }
    // A station has no end. Its stream does stop, though: stations that
    // close the connection between programmes or serve one song at a time,
    // and a network that drops. The session then connects again, to the
    // same station, rather than report an end (which moves the queue on,
    // and the queue of a station is the other stations of its list).
    let mut drops = 0_u32;
    // The station has played: a failure from here on is a lost connection.
    let mut heard = false;
    loop {
        let Played::Dropped { played, settled } = platform_player(&src, live, heard).await else { return };
        heard |= played;
        drops = if settled { 1 } else { drops + 1 };
        if drops > RECONNECTS {
            return super::report_error(t!("radio.stream_stopped"));
        }
        super::report_status(Status::Loading);
        // A little longer each time it drops again at once.
        let until = now_ms() + (500_u64 << (drops - 1).min(4));
        loop {
            let left = until.saturating_sub(now_ms());
            if left == 0 {
                break;
            }
            // Paused while it waits: nothing to pause, and playing again
            // starts a session of its own ([`super::resume`]).
            if let Some(Command::Pause) = command_or(Duration::from_millis(left)).await {
                return super::report_status(Status::Paused);
            }
        }
    }
}

/// How many times in a row a station's stream is connected again after it
/// stopped before it had played for [`SETTLED_MS`].
const RECONNECTS: u32 = 6;
/// How long a stream plays before a stop counts as a new one, not as one
/// more failure to connect.
const SETTLED_MS: u64 = 10_000;

/// How the platform's player left what it played.
enum Played {
    /// It ended or failed, and the player was told; or the session goes.
    Over,
    /// A live stream stopped: whether it `played` at all, and for long
    /// enough to have `settled`.
    Dropped { played: bool, settled: bool },
}

/// Plays `src` in the platform's player until it ends, fails or, `live`,
/// its stream stops. `heard`: it played before (in an earlier connection
/// of this session), so a failure to connect is the same loss going on.
async fn platform_player(src: &str, live: bool, heard: bool) -> Played {
    let mut settings = nsh_core::audio::PlayerSettings::default();
    settings.volume = untracked(super::volume);
    let mut player = audio_player(src, settings);
    player.play();
    enum Next {
        Command(Command),
        Event(Option<nsh_core::audio::AudioEvent>),
    }
    // When its sound started (a player says it plays before it has any).
    let mut since: Option<u64> = None;
    let dropped = |since: Option<u64>| Played::Dropped {
        played: since.is_some(),
        settled: since.is_some_and(|at| now_ms().saturating_sub(at) >= SETTLED_MS),
    };
    loop {
        let next = poll_fn(|cx| {
            if let Poll::Ready(command) = poll_command(cx) {
                return Poll::Ready(Next::Command(command));
            }
            player.poll_next(cx).map(Next::Event)
        })
        .await;
        use nsh_core::audio::AudioEvent as E;
        match next {
            Next::Command(Command::Pause) => player.pause(),
            Next::Command(Command::Resume) => player.play(),
            Next::Command(Command::Seek(ms)) => player.seek(Duration::from_millis(ms)),
            Next::Command(Command::Volume(v)) => {
                let mut s = player.settings();
                s.volume = v;
                player.set_settings(s);
            }
            Next::Event(None) => return Played::Over,
            Next::Event(Some(event)) => match event {
                E::Load { duration } => {
                    super::report_position(super::position_untracked(), duration.map(|d| d.as_millis() as u64))
                }
                E::Playing => super::report_status(Status::Playing),
                E::Paused => super::report_status(Status::Paused),
                E::Progress { position, duration } => {
                    if !position.is_zero() {
                        since.get_or_insert_with(now_ms);
                    }
                    super::report_position(position.as_millis() as u64, duration.map(|d| d.as_millis() as u64))
                }
                E::Buffer { buffering } => {
                    super::report_status(if buffering { Status::Loading } else { Status::Playing })
                }
                E::Ended if live => return dropped(since),
                // A stream that fails once it has played lost its connection;
                // one that never played cannot be reached, and says so.
                E::Failed { .. } if live && (heard || since.is_some()) => return dropped(since),
                E::Ended => {
                    super::report_ended();
                    return Played::Over;
                }
                E::Failed { message, .. } => {
                    super::report_error(t!("player.failed", reason = message));
                    return Played::Over;
                }
                _ => {}
            },
        }
    }
}

/// The two message forms an embedded player takes: the bridge's (the
/// desktops, where the app runs a script in the page) and YouTube's own
/// iframe API (the web).
fn post(command: &str, value: Option<f64>, youtube: (&str, String)) {
    let web = super::web_ref();
    let ours = match value {
        Some(v) => format!(r#"{{"anyamp":"{command}","value":{v}}}"#),
        None => format!(r#"{{"anyamp":"{command}"}}"#),
    };
    web.post_message(ours);
    web.post_message(format!(r#"{{"event":"command","func":"{}","args":{}}}"#, youtube.0, youtube.1));
}

async fn embedded(plugin: &'static dyn Plugin, track: Track, session: u64) {
    let Some(url) = plugin.embed_url(&track) else {
        return super::report_error(t!("player.cannot_play"));
    };
    #[cfg(target_arch = "wasm32")]
    if let Some(origin) = plugin.embed_origin() {
        return embedded_web(plugin, url, session, origin, track.duration_ms).await;
    }
    super::set_embed(Some(Embed { url, script: plugin.embed_script(), session }));
    let started = now_ms();
    let mut last = now_ms();
    loop {
        let command = command_or(Duration::from_millis(500)).await;
        let bridged = bridge_alive(session);
        match command {
            Some(Command::Pause) => {
                post("pause", None, ("pauseVideo", "[]".into()));
                if !bridged {
                    super::report_status(Status::Paused);
                }
            }
            Some(Command::Resume) => {
                post("play", None, ("playVideo", "[]".into()));
                if !bridged {
                    super::report_status(Status::Playing);
                }
            }
            Some(Command::Seek(ms)) => {
                post("seek", Some(ms as f64), ("seekTo", format!("[{},true]", ms as f64 / 1000.0)));
            }
            Some(Command::Volume(v)) => {
                post("volume", Some(v as f64), ("setVolume", format!("[{}]", (v * 100.0).round())));
            }
            None => {}
        }
        // Without the bridge, keep time: the player autoplays.
        let now = now_ms();
        if !bridged {
            let status = super::status_untracked();
            if status == Status::Loading && now - started > 2500 {
                super::report_status(Status::Playing);
            }
            if status == Status::Playing {
                let position = super::position_untracked() + (now - last);
                super::report_position(position, None);
                if super::duration_untracked().is_some_and(|d| position >= d) {
                    super::report_ended();
                    return;
                }
            }
        }
        last = now;
    }
}

/// The web: the provider's player in an iframe, spoken to in its own
/// protocol ([`Plugin::embed_messages`]), its reports read from the
/// messages it sends the page. Until it reports (a player that never does,
/// or a page that blocked it), the session keeps time as it autoplays.
#[cfg(target_arch = "wasm32")]
async fn embedded_web(plugin: &'static dyn Plugin, url: String, session: u64, origin: &'static str, known: Option<u64>) {
    use plugins::EmbedCommand;

    crate::web::embed_listen();
    // What a player before it said is not this one's.
    let _ = crate::web::embed_take(origin);
    super::set_embed(Some(Embed { url, script: None, session }));
    let send = |command: EmbedCommand| {
        let (messages, objects) = plugin.embed_messages(command);
        for m in messages {
            crate::web::embed_post(origin, &m.to_string(), objects);
        }
    };
    let started = now_ms();
    let mut last = started;
    let mut last_hello = 0;
    let mut heard = false;
    let mut duration = known;
    loop {
        let command = command_or(Duration::from_millis(250)).await;
        match command {
            Some(Command::Pause) => {
                send(EmbedCommand::Pause);
                super::report_status(Status::Paused);
            }
            Some(Command::Resume) => {
                send(EmbedCommand::Resume);
                super::report_status(Status::Playing);
            }
            Some(Command::Seek(ms)) => {
                send(EmbedCommand::Seek(ms));
                super::report_position(ms, duration);
            }
            Some(Command::Volume(v)) => send(EmbedCommand::Volume(v)),
            None => {}
        }
        let now = now_ms();
        for text in crate::web::embed_take(origin) {
            let Ok(message) = serde_json::from_str::<serde_json::Value>(&text) else { continue };
            let Some(report) = plugin.embed_report(&message) else { continue };
            heard = true;
            if report.ready {
                // Listen, then play (a player that autoplays takes it as is).
                send(EmbedCommand::Hello);
                send(EmbedCommand::Play);
            }
            if report.duration_ms.is_some() {
                duration = report.duration_ms;
            }
            if let Some(position) = report.position_ms {
                super::report_position(position, duration);
            } else if report.duration_ms.is_some() {
                super::report_position(super::position_untracked(), duration);
            }
            if report.ended {
                super::report_ended();
                return;
            }
            match report.playing {
                Some(true) if super::status_untracked() != Status::Playing => super::report_status(Status::Playing),
                Some(false) if super::status_untracked() == Status::Playing => super::report_status(Status::Paused),
                _ => {}
            }
        }
        // Until it plays, greet it and ask it to, once a second: some
        // players wait to be asked (YouTube's), some never say they are
        // ready (Spotify's, at times), and none autoplays everywhere.
        if super::status_untracked() == Status::Loading && now - last_hello >= 1000 && now - started < 15_000 {
            last_hello = now;
            send(EmbedCommand::Hello);
            send(EmbedCommand::Play);
        }
        if !heard {
            let status = super::status_untracked();
            if status == Status::Loading && now - started > 6000 {
                super::report_status(Status::Playing);
            }
            if status == Status::Playing {
                let position = super::position_untracked() + (now - last);
                super::report_position(position, duration);
                if duration.is_some_and(|d| position >= d) {
                    super::report_ended();
                    return;
                }
            }
        }
        last = now;
    }
}

thread_local! {
    /// Counts each plugin's remote sessions: an ended one pauses its player
    /// only if no newer one of that plugin took it over.
    static REMOTE_GEN: std::cell::RefCell<std::collections::HashMap<&'static str, u64>> = std::cell::RefCell::new(std::collections::HashMap::new());
}

/// Pauses the remote player when its session ends without a successor
/// (Stop, or the queue ran out): a hidden web player would play on.
struct RemoteGuard(&'static dyn Plugin, u64);

impl Drop for RemoteGuard {
    fn drop(&mut self) {
        let (plugin, generation) = (self.0, self.1);
        crate::ui::root::spawn_task(async move {
            timer(Duration::from_millis(300)).await;
            // A newer session of the same plugin owns the player now.
            if REMOTE_GEN.with(|g| g.borrow().get(plugin.id()).copied()) == Some(generation) {
                let _ = plugin.remote(RemoteCommand::Pause).await;
            }
        });
    }
}

async fn remote(plugin: &'static dyn Plugin, track: Track) {
    let generation = REMOTE_GEN.with(|g| {
        let mut g = g.borrow_mut();
        let n = g.entry(plugin.id()).or_insert(0);
        *n += 1;
        *n
    });
    let _guard = RemoteGuard(plugin, generation);
    if let Err(e) = plugin.remote(RemoteCommand::Play(track.clone())).await {
        return super::report_error(e);
    }
    super::report_status(Status::Playing);
    let _ = plugin.remote(RemoteCommand::Volume(untracked(super::volume))).await;
    let mut seen_playing = false;
    // The account has played on another of its devices since the track
    // started here: what the player shows and would resume is that
    // device's.
    let mut elsewhere = false;
    loop {
        let result = match command_or(Duration::from_millis(1500)).await {
            Some(Command::Pause) => {
                super::report_status(Status::Paused);
                plugin.remote(RemoteCommand::Pause).await
            }
            // Playing again plays the track here again, from where it was,
            // rather than resume the other device.
            Some(Command::Resume) if elsewhere => {
                elsewhere = false;
                seen_playing = false;
                let at = super::position_untracked();
                super::report_status(Status::Loading);
                let played = plugin.remote(RemoteCommand::Play(track.clone())).await;
                if played.is_ok() {
                    super::report_status(Status::Playing);
                    if at > 0 {
                        let _ = plugin.remote(RemoteCommand::Seek(at)).await;
                    }
                }
                played
            }
            Some(Command::Resume) => {
                super::report_status(Status::Playing);
                plugin.remote(RemoteCommand::Resume).await
            }
            Some(Command::Seek(ms)) => plugin.remote(RemoteCommand::Seek(ms)).await,
            Some(Command::Volume(v)) => plugin.remote(RemoteCommand::Volume(v)).await,
            None => plugin.remote(RemoteCommand::Poll).await,
        };
        match result {
            // Another device plays (Spotify Connect), and the player shows
            // it: that playback is not this session's. Here the track is
            // paused where it was, the queue stays, and nothing is sent to
            // the player, whose buttons are that device's now.
            Ok(Some(state)) if state.elsewhere => {
                elsewhere = true;
                if super::status_untracked() == Status::Playing {
                    super::report_status(Status::Paused);
                }
            }
            Ok(Some(state)) => {
                if !elsewhere {
                    super::report_position(state.position_ms, state.duration_ms);
                }
                if state.playing {
                    seen_playing = true;
                    super::report_status(Status::Playing);
                } else if seen_playing && super::status_untracked() == Status::Playing {
                    let near_end = state
                        .duration_ms
                        .is_some_and(|d| state.position_ms == 0 || state.position_ms + 2500 >= d);
                    if near_end || state.ended {
                        super::report_ended();
                        return;
                    }
                    super::report_status(Status::Paused);
                }
            }
            Ok(None) => {}
            Err(e) => crate::ui::toast::error(e),
        }
    }
}

/// Plays `src` with Anyamp's own engine (equalizer, balance, analysis),
/// taking commands and reporting what the engine says.
async fn engine(src: &str) {
    use crate::audio;
    let _engine = EngineGuard(audio::open(src));
    let mut started = false;
    loop {
        match command_or(Duration::from_millis(120)).await {
            Some(Command::Pause) => audio::pause(),
            Some(Command::Resume) => audio::play(),
            Some(Command::Seek(ms)) => audio::seek(ms),
            // Volume reaches the engine with the other settings.
            Some(Command::Volume(_)) | None => {}
        }
        let Some(state) = audio::state() else { continue };
        if let Some(error) = state.error {
            return super::report_error(t!("player.failed", reason = error));
        }
        if state.ended {
            super::report_ended();
            return;
        }
        if !started && state.sample_rate > 0 {
            started = true;
            super::report_media(super::Media {
                kbps: state.kbps,
                sample_rate: state.sample_rate,
                channels: state.channels,
                processed: true,
            });
        }
        super::report_position(state.position_ms, state.duration_ms);
        super::report_status(if state.playing { Status::Playing } else if started { Status::Paused } else { Status::Loading });
    }
}

/// Plays a video file in the video view: the view's element plays it and
/// reports progress and its end; the session pauses, resumes and seeks it.
async fn video(src: String) {
    let session = untracked(|| super::session_signal().get());
    super::set_video(Some(super::VideoSession { src, session }));
    let paused = super::video_paused();
    struct Clear;
    impl Drop for Clear {
        fn drop(&mut self) {
            super::set_video(None);
        }
    }
    let _clear = Clear;
    loop {
        match command_or(Duration::from_millis(500)).await {
            Some(Command::Pause) => {
                paused.set(true);
                super::report_status(Status::Paused);
            }
            Some(Command::Resume) => {
                paused.set(false);
                super::report_status(Status::Playing);
            }
            Some(Command::Seek(ms)) => super::video_ref().seek(ms as f64 / 1000.0),
            Some(Command::Volume(_)) | None => {}
        }
    }
}
