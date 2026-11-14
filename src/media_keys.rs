//! The keyboard's media keys (play/pause, next, previous) and the
//! system's Now Playing. On macOS the keys reach the app that holds Now
//! Playing through `MPRemoteCommandCenter`: Anyamp registers its commands
//! there and keeps `MPNowPlayingInfoCenter` told of the track and where it
//! is, which also fills Control Center's player. On the web the Media
//! Session API does the same in the browser.
//!
//! The system calls the handlers on its own thread; they queue the command
//! and the engine thread carries it out.

use std::{collections::VecDeque, sync::Mutex, time::Duration};

use nsh_core::prelude::*;

use crate::player::{self, Status};

/// A command from the keys or the system's player.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Command {
    Play,
    Pause,
    /// The play/pause key (the web reports play and pause apart).
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    Toggle,
    Next,
    Previous,
    Stop,
    /// Seconds.
    Seek(f64),
}

static QUEUE: Mutex<VecDeque<Command>> = Mutex::new(VecDeque::new());

fn push(command: Command) {
    if let Ok(mut q) = QUEUE.lock() {
        q.push_back(command);
    }
}

fn apply(command: Command) {
    match command {
        Command::Play => player::resume(),
        Command::Pause => player::pause(),
        Command::Toggle => player::toggle(),
        Command::Next => player::next(),
        Command::Previous => player::previous(),
        Command::Stop => player::stop(),
        Command::Seek(s) => player::seek((s.max(0.0) * 1000.0) as u64),
    }
}

/// What the system shows of the track playing.
#[derive(Clone, Debug, Default, PartialEq)]
struct NowPlaying {
    title: String,
    artist: String,
    album: String,
    duration: f64,
    elapsed: f64,
    playing: bool,
    stopped: bool,
}

/// Registers the commands, and keeps the system told of what plays.
pub fn init() {
    platform::register();
    set_interval(Duration::from_millis(100), || {
        #[cfg(target_arch = "wasm32")]
        platform::take().into_iter().for_each(push);
        let commands: Vec<Command> = QUEUE.lock().map(|mut q| q.drain(..).collect()).unwrap_or_default();
        for c in commands {
            apply(c);
        }
    });
    // Told when the track, the state or the length changes, and when the
    // position moves by more than playing explains (a seek).
    let info = computed(|| {
        let status = player::status();
        let track = player::current();
        NowPlaying {
            title: track.as_ref().map(|t| t.title.clone()).unwrap_or_default(),
            artist: track.as_ref().map(|t| t.artist.clone()).unwrap_or_default(),
            album: track.as_ref().map(|t| t.album.clone()).unwrap_or_default(),
            duration: player::duration().unwrap_or(0) as f64 / 1000.0,
            elapsed: 0.0,
            playing: status == Status::Playing,
            stopped: status == Status::Idle || track.is_none(),
        }
    });
    effect(move || {
        let mut now = info.get();
        now.elapsed = untracked(player::position) as f64 / 1000.0;
        platform::publish(now);
    });
    // A seek: the position jumps.
    let last = stored((0_u64, 0_f64));
    effect(move || {
        let position = player::position();
        let at = nsh_core::time::unix_ms();
        let (before, then) = last.replace((position, at));
        let expected = before as f64 + if untracked(player::status) == Status::Playing { at - then } else { 0.0 };
        if (position as f64 - expected).abs() > 1500.0 {
            let mut now = untracked(|| info.get());
            now.elapsed = position as f64 / 1000.0;
            platform::publish(now);
        }
    });
}

#[cfg(target_os = "macos")]
mod platform {
    use std::ptr::NonNull;

    use block2::RcBlock;
    use objc2::runtime::AnyObject;
    use objc2_foundation::{NSDictionary, NSNumber, NSString};
    use objc2_media_player::{
        MPChangePlaybackPositionCommandEvent, MPMediaItemPropertyAlbumTitle, MPMediaItemPropertyArtist,
        MPMediaItemPropertyPlaybackDuration, MPMediaItemPropertyTitle, MPNowPlayingInfoCenter,
        MPNowPlayingInfoPropertyElapsedPlaybackTime, MPNowPlayingInfoPropertyPlaybackRate, MPNowPlayingPlaybackState,
        MPRemoteCommand, MPRemoteCommandCenter, MPRemoteCommandEvent, MPRemoteCommandHandlerStatus,
    };

    use super::{Command, NowPlaying, push};

    fn handle(command: &MPRemoteCommand, make: fn(NonNull<MPRemoteCommandEvent>) -> Command) {
        let block = RcBlock::new(move |event: NonNull<MPRemoteCommandEvent>| {
            push(make(event));
            MPRemoteCommandHandlerStatus::Success
        });
        unsafe {
            command.setEnabled(true);
            // The target lives as long as the app.
            std::mem::forget(command.addTargetWithHandler(&block));
        }
    }

    pub fn register() {
        let _ = nsh_core::prelude::run_on_main_thread(|| unsafe {
            let center = MPRemoteCommandCenter::sharedCommandCenter();
            handle(&center.playCommand(), |_| Command::Play);
            handle(&center.pauseCommand(), |_| Command::Pause);
            handle(&center.togglePlayPauseCommand(), |_| Command::Toggle);
            handle(&center.nextTrackCommand(), |_| Command::Next);
            handle(&center.previousTrackCommand(), |_| Command::Previous);
            handle(&center.stopCommand(), |_| Command::Stop);
            handle(&center.changePlaybackPositionCommand(), |event| {
                let event = event.cast::<MPChangePlaybackPositionCommandEvent>();
                Command::Seek(event.as_ref().positionTime())
            });
        });
    }

    pub fn publish(now: NowPlaying) {
        let _ = nsh_core::prelude::run_on_main_thread(move || unsafe {
            let center = MPNowPlayingInfoCenter::defaultCenter();
            if now.stopped {
                center.setNowPlayingInfo(None);
                center.setPlaybackState(MPNowPlayingPlaybackState::Stopped);
                return;
            }
            let title = NSString::from_str(&now.title);
            let artist = NSString::from_str(&now.artist);
            let album = NSString::from_str(&now.album);
            let duration = NSNumber::numberWithDouble(now.duration);
            let elapsed = NSNumber::numberWithDouble(now.elapsed);
            let rate = NSNumber::numberWithDouble(if now.playing { 1.0 } else { 0.0 });
            let keys: [&NSString; 6] = [
                MPMediaItemPropertyTitle,
                MPMediaItemPropertyArtist,
                MPMediaItemPropertyAlbumTitle,
                MPMediaItemPropertyPlaybackDuration,
                MPNowPlayingInfoPropertyElapsedPlaybackTime,
                MPNowPlayingInfoPropertyPlaybackRate,
            ];
            let values: [&AnyObject; 6] = [&title, &artist, &album, &duration, &elapsed, &rate];
            let info = NSDictionary::<NSString, AnyObject>::from_slices(&keys, &values);
            center.setNowPlayingInfo(Some(&info));
            center.setPlaybackState(if now.playing { MPNowPlayingPlaybackState::Playing } else { MPNowPlayingPlaybackState::Paused });
        });
    }
}

#[cfg(target_arch = "wasm32")]
mod platform {
    use js_sys::Array;
    use wasm_bindgen::JsValue;

    use super::{Command, NowPlaying};
    use crate::web;

    pub fn register() {
        let _ = web::call_sync("mediaSessionInit", &[]);
    }

    /// The actions the browser reported since the last call.
    pub fn take() -> Vec<Command> {
        let Ok(list) = web::call_sync("mediaSessionTake", &[]) else { return Vec::new() };
        Array::from(&list)
            .iter()
            .filter_map(|a| {
                let action = Array::from(&a);
                Some(match action.get(0).as_string()?.as_str() {
                    "play" => Command::Play,
                    "pause" => Command::Pause,
                    "nexttrack" => Command::Next,
                    "previoustrack" => Command::Previous,
                    "stop" => Command::Stop,
                    "seekto" => Command::Seek(action.get(1).as_f64().unwrap_or(0.0)),
                    _ => return None,
                })
            })
            .collect()
    }

    pub fn publish(now: NowPlaying) {
        let _ = web::call_sync(
            "mediaSessionSet",
            &[
                JsValue::from_str(&now.title),
                JsValue::from_str(&now.artist),
                JsValue::from_str(&now.album),
                JsValue::from_f64(now.duration),
                JsValue::from_f64(now.elapsed),
                JsValue::from_str(if now.stopped { "none" } else if now.playing { "playing" } else { "paused" }),
            ],
        );
    }
}

#[cfg(not(any(target_os = "macos", target_arch = "wasm32")))]
mod platform {
    use super::NowPlaying;

    pub fn register() {}

    pub fn publish(_now: NowPlaying) {}
}
