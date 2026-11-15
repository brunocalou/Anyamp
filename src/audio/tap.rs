//! Hearing what the web views play (Spotify, YouTube) on macOS: a Core
//! Audio process tap (macOS 14.2+) on the processes that play Anyamp's
//! audio (its web views' media process), read through a private aggregate
//! device into the same kind of buffer the engine keeps, for the
//! visualizers. The pages' own Web Audio hears nothing (their media is
//! streamed or protected), but the system mixes it like any other sound.
//! macOS asks once for permission ("record audio from other apps"); the
//! tap only runs while a view wants it.
//!
//! The DJ deck taps them too ([`want_live`]): then the tap leaves out
//! Anyamp's own process (its engine plays what the tap hears), mutes the
//! web views at the source, and keeps their sound in stereo, at full rate,
//! for the engine to take ([`take_live`]).

use std::{
    ffi::{CStr, c_void},
    ptr::NonNull,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
    },
};

use objc2::{AnyThread, rc::Retained};
use objc2_core_audio::{
    AudioDeviceCreateIOProcID, AudioDeviceDestroyIOProcID, AudioDeviceIOProcID, AudioDeviceStart, AudioDeviceStop,
    AudioHardwareCreateAggregateDevice, AudioHardwareCreateProcessTap, AudioHardwareDestroyAggregateDevice,
    AudioHardwareDestroyProcessTap, AudioObjectGetPropertyData, AudioObjectGetPropertyDataSize, AudioObjectID,
    AudioObjectPropertyAddress, CATapDescription, CATapMuteBehavior, kAudioDevicePropertyNominalSampleRate, kAudioAggregateDeviceIsPrivateKey, kAudioAggregateDeviceNameKey,
    kAudioAggregateDeviceTapAutoStartKey, kAudioAggregateDeviceTapListKey, kAudioAggregateDeviceUIDKey,
    kAudioHardwarePropertyProcessObjectList, kAudioObjectPropertyElementMain, kAudioObjectPropertyScopeGlobal,
    kAudioObjectSystemObject, kAudioProcessPropertyBundleID, kAudioProcessPropertyPID, kAudioSubTapDriftCompensationKey,
    kAudioSubTapUIDKey, kAudioTapPropertyUID,
};
use objc2_core_audio_types::{AudioBufferList, AudioTimeStamp};
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSObject, NSString};

/// Samples kept for analysis (as the engine's).
const SCOPE: usize = 1024;

/// Most the live buffer holds before the engine takes it (seconds).
const LIVE_SECONDS: usize = 2;

struct Ring {
    samples: Mutex<(Vec<f32>, usize)>,
    /// When it last heard something (ms since the epoch).
    heard_ms: AtomicU64,
    /// For the DJ deck: whether to keep the sound, the sound kept since the
    /// engine last took it (interleaved stereo) and its rate.
    live: AtomicBool,
    live_samples: Mutex<Vec<f32>>,
    live_rate: AtomicU32,
}

/// What the tap is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    /// The visualizers: everything Anyamp plays, heard as it plays.
    Listen,
    /// The DJ deck: the web views alone, muted, for the engine to play.
    Live,
}

struct Tap {
    mode: Mode,
    tap: AudioObjectID,
    device: AudioObjectID,
    proc_id: AudioDeviceIOProcID,
    /// The callback's data, alive as long as the device runs.
    _ring: Arc<Ring>,
}

impl Drop for Tap {
    fn drop(&mut self) {
        unsafe {
            AudioDeviceStop(self.device, self.proc_id);
            AudioDeviceDestroyIOProcID(self.device, self.proc_id);
            AudioHardwareDestroyAggregateDevice(self.device);
            AudioHardwareDestroyProcessTap(self.tap);
        }
    }
}

// The IDs are plain numbers the HAL hands out; the tap is only touched
// behind the mutex.
unsafe impl Send for Tap {}

static TAP: Mutex<Option<Tap>> = Mutex::new(None);
static RING: Mutex<Option<Arc<Ring>>> = Mutex::new(None);
/// When starting last failed (ms), so a refusal is not asked again at once.
static FAILED_MS: AtomicU64 = AtomicU64::new(0);
/// Why it last failed.
static ERROR: Mutex<Option<String>> = Mutex::new(None);
/// What the visualizers and the DJ deck want.
static WANT_LISTEN: AtomicBool = AtomicBool::new(false);
static WANT_LIVE: AtomicBool = AtomicBool::new(false);
/// A tap is being started (off the caller's thread).
static STARTING: AtomicBool = AtomicBool::new(false);

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

unsafe extern "C" {
    /// The process an XPC helper (a web view's media process) works for.
    fn responsibility_get_pid_responsible_for_pid(pid: i32) -> i32;
}

fn address(selector: u32) -> AudioObjectPropertyAddress {
    AudioObjectPropertyAddress {
        mSelector: selector,
        mScope: kAudioObjectPropertyScopeGlobal,
        mElement: kAudioObjectPropertyElementMain,
    }
}

/// A property that is a plain value.
unsafe fn get<T: Default>(object: AudioObjectID, selector: u32) -> Option<T> {
    let addr = address(selector);
    let mut value = T::default();
    let mut size = std::mem::size_of::<T>() as u32;
    let status = unsafe {
        AudioObjectGetPropertyData(object, NonNull::from(&addr), 0, std::ptr::null(), NonNull::from(&mut size), NonNull::from(&mut value).cast())
    };
    (status == 0).then_some(value)
}

/// A property that is a CFString.
unsafe fn get_string(object: AudioObjectID, selector: u32) -> Option<String> {
    let addr = address(selector);
    let mut value: *const NSString = std::ptr::null();
    let mut size = std::mem::size_of::<*const NSString>() as u32;
    let status = unsafe {
        AudioObjectGetPropertyData(object, NonNull::from(&addr), 0, std::ptr::null(), NonNull::from(&mut size), NonNull::from(&mut value).cast())
    };
    if status != 0 || value.is_null() {
        return None;
    }
    // A CFString the caller owns (toll-free bridged).
    let s = unsafe { Retained::from_raw(value as *mut NSString)? };
    Some(s.to_string())
}

/// The audio process objects that play for Anyamp: its web views' helpers,
/// and its own process unless `web_only`.
fn our_processes(web_only: bool) -> Vec<AudioObjectID> {
    let me = std::process::id() as i32;
    let addr = address(kAudioHardwarePropertyProcessObjectList);
    let system = kAudioObjectSystemObject as AudioObjectID;
    let mut size = 0_u32;
    if unsafe { AudioObjectGetPropertyDataSize(system, NonNull::from(&addr), 0, std::ptr::null(), NonNull::from(&mut size)) } != 0 {
        return Vec::new();
    }
    let mut list = vec![0 as AudioObjectID; size as usize / std::mem::size_of::<AudioObjectID>()];
    if list.is_empty()
        || unsafe {
            AudioObjectGetPropertyData(system, NonNull::from(&addr), 0, std::ptr::null(), NonNull::from(&mut size), NonNull::new_unchecked(list.as_mut_ptr()).cast())
        } != 0
    {
        return Vec::new();
    }
    list.into_iter()
        .filter(|&object| {
            let Some(pid) = (unsafe { get::<i32>(object, kAudioProcessPropertyPID) }) else { return false };
            if pid == me {
                return !web_only;
            }
            let responsible = unsafe { responsibility_get_pid_responsible_for_pid(pid) };
            let bundle = unsafe { get_string(object, kAudioProcessPropertyBundleID) }.unwrap_or_default();
            responsible == me && bundle.starts_with("com.apple.WebKit")
        })
        .collect()
}

fn key(k: &CStr) -> Retained<NSString> {
    NSString::from_str(k.to_str().unwrap_or_default())
}

/// The device's callback: the tap's samples, mixed to mono, into the ring
/// (and kept in stereo for the DJ deck when it is live).
unsafe extern "C-unwind" fn on_audio(
    _device: AudioObjectID,
    _now: NonNull<AudioTimeStamp>,
    input: NonNull<AudioBufferList>,
    _input_time: NonNull<AudioTimeStamp>,
    _output: NonNull<AudioBufferList>,
    _output_time: NonNull<AudioTimeStamp>,
    client: *mut c_void,
) -> i32 {
    let ring = unsafe { &*(client as *const Ring) };
    let list = unsafe { input.as_ref() };
    let count = list.mNumberBuffers as usize;
    if count == 0 {
        return 0;
    }
    let buffers = unsafe { std::slice::from_raw_parts(list.mBuffers.as_ptr(), count) };
    let read = |b: &objc2_core_audio_types::AudioBuffer| -> &[f32] {
        if b.mData.is_null() {
            return &[];
        }
        unsafe { std::slice::from_raw_parts(b.mData as *const f32, b.mDataByteSize as usize / 4) }
    };
    if ring.live.load(Ordering::Relaxed)
        && let Ok(mut live) = ring.live_samples.try_lock()
    {
        let cap = ring.live_rate.load(Ordering::Relaxed).max(48_000) as usize * 2 * LIVE_SECONDS;
        if live.len() < cap {
            if count >= 2 {
                for (a, b) in read(&buffers[0]).iter().zip(read(&buffers[1])) {
                    live.push(*a);
                    live.push(*b);
                }
            } else {
                let channels = buffers[0].mNumberChannels.max(1) as usize;
                for frame in read(&buffers[0]).chunks(channels) {
                    live.push(frame[0]);
                    live.push(*frame.get(1).unwrap_or(&frame[0]));
                }
            }
        }
    }
    let Ok(mut guard) = ring.samples.try_lock() else { return 0 };
    let (buf, at) = &mut *guard;
    let mut loud = false;
    if count >= 2 {
        // One buffer a channel.
        let (l, r) = (read(&buffers[0]), read(&buffers[1]));
        for (a, b) in l.iter().zip(r) {
            let s = (a + b) * 0.5;
            loud |= s.abs() > 1e-4;
            buf[*at] = s;
            *at = (*at + 1) % SCOPE;
        }
    } else {
        let channels = buffers[0].mNumberChannels.max(1) as usize;
        for frame in read(&buffers[0]).chunks(channels) {
            let s = frame.iter().sum::<f32>() / channels as f32;
            loud |= s.abs() > 1e-4;
            buf[*at] = s;
            *at = (*at + 1) % SCOPE;
        }
    }
    if loud {
        ring.heard_ms.store(now_ms(), Ordering::Relaxed);
    }
    0
}

fn start(mode: Mode) -> Result<Tap, String> {
    let processes = our_processes(mode == Mode::Live);
    if processes.is_empty() {
        return Err("no audio process of Anyamp's yet".into());
    }
    let numbers: Vec<Retained<NSNumber>> = processes.iter().map(|&p| NSNumber::new_u32(p)).collect();
    let refs: Vec<&NSNumber> = numbers.iter().map(|n| &**n).collect();
    let list = NSArray::from_slice(&refs);
    let description = unsafe { CATapDescription::initStereoMixdownOfProcesses(CATapDescription::alloc(), &list) };
    unsafe {
        description.setName(&NSString::from_str("Anyamp visualizer"));
        description.setPrivate(true);
        if mode == Mode::Live {
            // Anyamp's engine plays it instead, through the deck.
            description.setMuteBehavior(CATapMuteBehavior::Muted);
        }
    }
    let mut tap: AudioObjectID = 0;
    let status = unsafe { AudioHardwareCreateProcessTap(Some(&description), &mut tap) };
    if status != 0 || tap == 0 {
        return Err(format!("process tap refused ({status})"));
    }
    let Some(tap_uid) = (unsafe { get_string(tap, kAudioTapPropertyUID) }) else {
        unsafe { AudioHardwareDestroyProcessTap(tap) };
        return Err("the tap has no id".into());
    };
    let sub: Retained<NSDictionary<NSString, NSObject>> = NSDictionary::from_retained_objects(
        &[&*key(kAudioSubTapUIDKey), &*key(kAudioSubTapDriftCompensationKey)],
        &[Retained::into_super(NSString::from_str(&tap_uid)), Retained::into_super(Retained::into_super(NSNumber::new_bool(true)))],
    );
    let taps = NSArray::from_retained_slice(&[sub]);
    let uid = format!("dev.anyamp.tap.{}.{}", std::process::id(), now_ms());
    let dict: Retained<NSDictionary<NSString, NSObject>> = NSDictionary::from_retained_objects(
        &[
            &*key(kAudioAggregateDeviceNameKey),
            &*key(kAudioAggregateDeviceUIDKey),
            &*key(kAudioAggregateDeviceIsPrivateKey),
            &*key(kAudioAggregateDeviceTapAutoStartKey),
            &*key(kAudioAggregateDeviceTapListKey),
        ],
        &[
            Retained::into_super(NSString::from_str("Anyamp visualizer")),
            Retained::into_super(NSString::from_str(&uid)),
            Retained::into_super(Retained::into_super(NSNumber::new_bool(true))),
            Retained::into_super(Retained::into_super(NSNumber::new_bool(true))),
            Retained::into_super(taps),
        ],
    );
    let mut device: AudioObjectID = 0;
    // NSDictionary and CFDictionary are the same object (toll-free bridged).
    let cf = unsafe { &*(Retained::as_ptr(&dict) as *const objc2_core_foundation::CFDictionary) };
    let status = unsafe { AudioHardwareCreateAggregateDevice(cf, NonNull::from(&mut device)) };
    if status != 0 || device == 0 {
        unsafe { AudioHardwareDestroyProcessTap(tap) };
        return Err(format!("aggregate device refused ({status})"));
    }
    let ring = RING
        .lock()
        .unwrap()
        .get_or_insert_with(|| {
            Arc::new(Ring {
                samples: Mutex::new((vec![0.0; SCOPE], 0)),
                heard_ms: AtomicU64::new(0),
                live: AtomicBool::new(false),
                live_samples: Mutex::new(Vec::new()),
                live_rate: AtomicU32::new(0),
            })
        })
        .clone();
    let rate = unsafe { get::<f64>(device, kAudioDevicePropertyNominalSampleRate) }.unwrap_or(0.0);
    ring.live_rate.store(rate as u32, Ordering::SeqCst);
    ring.live_samples.lock().unwrap().clear();
    ring.live.store(mode == Mode::Live, Ordering::SeqCst);
    let mut proc_id: AudioDeviceIOProcID = None;
    let status = unsafe { AudioDeviceCreateIOProcID(device, Some(on_audio), Arc::as_ptr(&ring) as *mut c_void, NonNull::from(&mut proc_id)) };
    if status != 0 {
        unsafe {
            AudioHardwareDestroyAggregateDevice(device);
            AudioHardwareDestroyProcessTap(tap);
        }
        return Err(format!("no callback ({status})"));
    }
    let status = unsafe { AudioDeviceStart(device, proc_id) };
    let made = Tap { mode, tap, device, proc_id, _ring: ring };
    if status != 0 {
        return Err(format!("the tap did not start ({status})"));
    }
    log::info!("tap: hearing {} process(es) ({mode:?}, {rate} Hz)", processes.len());
    Ok(made)
}

/// Runs the tap for the visualizers (`true`) or no longer for them.
pub fn want(on: bool) {
    WANT_LISTEN.store(on, Ordering::SeqCst);
    reconcile();
}

/// Runs the tap for the DJ deck (`true`) or no longer for it: the web views
/// muted, their sound kept for [`take_live`].
pub fn want_live(on: bool) {
    WANT_LIVE.store(on, Ordering::SeqCst);
    reconcile();
}

/// Starts, switches or stops the tap for what is wanted (the deck before
/// the visualizers). Starting happens off the caller's thread (macOS may
/// ask the user first) and is not retried for a while after it failed.
fn reconcile() {
    let wanted = if WANT_LIVE.load(Ordering::SeqCst) {
        Some(Mode::Live)
    } else if WANT_LISTEN.load(Ordering::SeqCst) {
        Some(Mode::Listen)
    } else {
        None
    };
    let running = TAP.lock().ok().and_then(|t| t.as_ref().map(|t| t.mode));
    if running == wanted {
        return;
    }
    if running.is_some() {
        // A muted tap must not outlive the deck, nor a tap the views.
        TAP.lock().unwrap().take();
        if let Some(ring) = RING.lock().unwrap().as_ref() {
            ring.live.store(false, Ordering::SeqCst);
        }
    }
    let Some(mode) = wanted else { return };
    if STARTING.load(Ordering::SeqCst) || now_ms().saturating_sub(FAILED_MS.load(Ordering::Relaxed)) < 15_000 {
        return;
    }
    STARTING.store(true, Ordering::SeqCst);
    FAILED_MS.store(now_ms(), Ordering::Relaxed);
    std::thread::spawn(move || {
        match start(mode) {
            Ok(tap) => {
                FAILED_MS.store(0, Ordering::Relaxed);
                *ERROR.lock().unwrap() = None;
                *TAP.lock().unwrap() = Some(tap);
            }
            Err(e) => {
                log::warn!("tap: {e}");
                *ERROR.lock().unwrap() = Some(e);
            }
        }
        STARTING.store(false, Ordering::SeqCst);
        // What is wanted may have changed while it started.
        reconcile();
    });
}

/// Whether the tap runs for the DJ deck.
pub fn live() -> bool {
    TAP.lock().ok().is_some_and(|t| t.as_ref().is_some_and(|t| t.mode == Mode::Live))
}

/// The DJ deck's sound since the last call (interleaved stereo) and its rate.
pub fn take_live() -> (Vec<f32>, u32) {
    RING.lock()
        .ok()
        .and_then(|r| {
            r.as_ref().map(|r| {
                let samples = std::mem::take(&mut *r.live_samples.lock().unwrap());
                (samples, r.live_rate.load(Ordering::SeqCst))
            })
        })
        .unwrap_or_default()
}

/// Whether the tap runs, and why it does not when it failed.
pub fn running() -> Result<bool, String> {
    if TAP.lock().map(|t| t.is_some()).unwrap_or(false) {
        return Ok(true);
    }
    match ERROR.lock().ok().and_then(|e| e.clone()) {
        Some(e) => Err(e),
        None => Ok(false),
    }
}

/// Whether the tap heard sound in the last moment.
pub fn hearing() -> bool {
    RING.lock().ok().and_then(|r| r.as_ref().map(|r| now_ms().saturating_sub(r.heard_ms.load(Ordering::Relaxed)) < 400)).unwrap_or(false)
}

/// The last samples heard, oldest first (mono).
pub fn samples() -> Vec<f32> {
    RING.lock()
        .ok()
        .and_then(|r| {
            r.as_ref().map(|r| {
                let guard = r.samples.lock().unwrap();
                let (buf, at) = &*guard;
                buf[*at..].iter().chain(&buf[..*at]).copied().collect()
            })
        })
        .unwrap_or_else(|| vec![0.0; SCOPE])
}

