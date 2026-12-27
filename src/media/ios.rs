//! iPhone and iPad: calls, unplugged headphones and buttons pressed while the app is
//! asleep (ios/media.m). The metadata and the buttons themselves are souvlaki's.

use std::ffi::c_int;
use std::sync::{Mutex, OnceLock};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use super::Interruption;

unsafe extern "C" {
    fn aeri_watch_audio(tell: extern "C" fn(c_int));
    fn aeri_audio_activate() -> bool;
    fn aeri_background_time();
    fn aeri_on_airplay() -> bool;
    fn aeri_on_bluetooth() -> bool;
    fn aeri_output_latency_ms() -> c_int;
    fn aeri_volume() -> f32;
    fn aeri_set_volume(v: f32);
}

type Tell = Box<dyn Fn(Interruption) + Send + Sync>;
static TELL: OnceLock<Tell> = OnceLock::new();

/// The system stopped the sound since it was last opened: that stream stays silent, even
/// played again.
static STOPPED: AtomicBool = AtomicBool::new(false);

/// The sound plays on a computer (Aeri Link): what happens to this iPhone's own output is
/// nothing to it.
static AWAY: AtomicBool = AtomicBool::new(false);

/// When the sound last went to another output.
static ROUTED: Mutex<Option<Instant>> = Mutex::new(None);

extern "C" fn told(kind: c_int) {
    if kind == 4 {
        *ROUTED.lock().unwrap() = Some(Instant::now());
        return;
    }
    let what = match kind {
        0 => Interruption::Began,
        1 => Interruption::Ended { resume: false },
        2 => Interruption::Ended { resume: true },
        3 => Interruption::OutputGone,
        _ => return,
    };
    log::info!("media controls: {what:?}");
    if what == Interruption::Began {
        STOPPED.store(true, Ordering::Relaxed);
    }
    if let Some(tell) = TELL.get().filter(|_| !AWAY.load(Ordering::Relaxed)) {
        tell(what);
    }
}

/// Calls `tell` on the main thread for each interruption from here on. Only the first
/// call counts.
pub fn watch(tell: impl Fn(Interruption) + Send + Sync + 'static) {
    if TELL.set(Box::new(tell)).is_ok() {
        // SAFETY: a plain function that stays; called once, on the main thread.
        unsafe { aeri_watch_audio(told) }
    }
}

/// Whether the music plays on a computer, for what the system says from here on.
pub fn set_away(away: bool) {
    AWAY.store(away, Ordering::Relaxed);
}

/// When the sound last went to another output, and whether that's Bluetooth now.
pub fn routed() -> (Option<Instant>, bool) {
    // SAFETY: reads a value the native side keeps, atomically.
    (*ROUTED.lock().unwrap(), unsafe { aeri_on_bluetooth() })
}

/// Whether the output has to be opened again before anything's heard. Asking clears it.
pub fn take_stopped() -> bool {
    STOPPED.swap(false, Ordering::Relaxed)
}

/// Turns the audio session on (again), before opening the output.
pub fn activate() {
    // SAFETY: no arguments; AVAudioSession may be used from any thread.
    unsafe { aeri_audio_activate() };
}

/// Whether the system plays the app on an AirPlay speaker or TV.
pub fn on_airplay() -> bool {
    // SAFETY: reads a value the native side keeps, atomically.
    unsafe { aeri_on_airplay() }
}

/// How long after the app hands sound over the system's speakers play it.
pub fn output_latency() -> std::time::Duration {
    // SAFETY: as above.
    std::time::Duration::from_millis(unsafe { aeri_output_latency_ms() }.max(0) as u64)
}

/// Asks for time to act on a button in the background.
pub fn background_time() {
    // SAFETY: no arguments; it goes to the main thread itself.
    unsafe { aeri_background_time() }
}

/// The iPhone's own volume as it was last set from a computer, and when: it's a moment until
/// the system says the same.
static VOLUME_SET: std::sync::Mutex<Option<(f32, std::time::Instant)>> = std::sync::Mutex::new(None);

/// How loud the iPhone is, 0 to 1, as its buttons set it.
pub fn volume() -> f32 {
    if let Some((v, at)) = *VOLUME_SET.lock().unwrap_or_else(|e| e.into_inner())
        && at.elapsed() < std::time::Duration::from_secs(1)
    {
        return v;
    }
    // SAFETY: no arguments; it reads one property of the audio session.
    unsafe { aeri_volume() }.clamp(0.0, 1.0)
}

/// Turns the iPhone up or down, as its buttons do.
pub fn set_volume(v: f32) {
    let v = v.clamp(0.0, 1.0);
    *VOLUME_SET.lock().unwrap_or_else(|e| e.into_inner()) = Some((v, std::time::Instant::now()));
    // SAFETY: a plain value; it goes to the main thread itself.
    unsafe { aeri_set_volume(v) }
}
