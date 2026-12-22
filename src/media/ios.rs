//! iPhone and iPad: calls, unplugged headphones and buttons pressed while the app is
//! asleep (ios/media.m). The metadata and the buttons themselves are souvlaki's.

use std::ffi::c_int;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use super::Interruption;

unsafe extern "C" {
    fn aeri_watch_audio(tell: extern "C" fn(c_int));
    fn aeri_audio_activate() -> bool;
    fn aeri_background_time();
}

type Tell = Box<dyn Fn(Interruption) + Send + Sync>;
static TELL: OnceLock<Tell> = OnceLock::new();

/// The system stopped the sound since it was last opened: that stream stays silent, even
/// played again.
static STOPPED: AtomicBool = AtomicBool::new(false);

extern "C" fn told(kind: c_int) {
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
    if let Some(tell) = TELL.get() {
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

/// Whether the output has to be opened again before anything's heard. Asking clears it.
pub fn take_stopped() -> bool {
    STOPPED.swap(false, Ordering::Relaxed)
}

/// Turns the audio session on (again), before opening the output.
pub fn activate() {
    // SAFETY: no arguments; AVAudioSession may be used from any thread.
    unsafe { aeri_audio_activate() };
}

/// Asks for time to act on a button in the background.
pub fn background_time() {
    // SAFETY: no arguments; it goes to the main thread itself.
    unsafe { aeri_background_time() }
}
