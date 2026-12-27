//! iPhone and iPad: the native side (ios/native.m), and what differs from the desktop.

use std::ffi::{CStr, CString, c_char};

unsafe extern "C" {
    fn aeri_web_login(title: *const c_char, start: *const c_char, home: *const c_char, cookie: *const c_char, agent: *const c_char) -> *mut c_char;
    fn aeri_web_challenge(title: *const c_char, url: *const c_char, script: *const c_char) -> *mut c_char;
    fn aeri_audio_session() -> bool;
    fn aeri_keep_screen_on(on: bool);
    fn aeri_open_url(url: *const c_char);
    fn aeri_haptic(firm: bool);
    fn aeri_reduce_motion() -> bool;
    fn aeri_app_icon() -> *mut c_char;
    fn aeri_set_app_icon(name: *const c_char);
    fn aeri_watch_return();
    fn aeri_watch_network(on: extern "C" fn(bool, bool));
    fn aeri_keyboard_height() -> f64;
    fn aeri_safe_area(out: *mut f64);
    fn aeri_pick_route(x: f64, y: f64, w: f64, h: f64);
    fn aeri_device_name() -> *mut c_char;
}

fn c(s: &str) -> CString {
    CString::new(s.replace('\0', "")).unwrap_or_default()
}

/// Takes over a C string the native side made with `strdup`.
///
/// # Safety
/// `p` is null or a malloc'd, zero-ended string nothing else frees.
unsafe fn take(p: *mut c_char) -> String {
    if p.is_null() {
        return String::new();
    }
    // SAFETY: the caller's promise; copied out, then freed once.
    unsafe {
        let s = CStr::from_ptr(p).to_string_lossy().into_owned();
        libc::free(p.cast());
        s
    }
}

/// Shows a sign-in page in a sheet until it's done. Blocks: never on the main thread.
/// The answer is `cookie …`, `cancelled` or `failed …`, as the desktop's window prints.
pub fn web_login(title: &str, start: &str, home: &str, cookie: &str, agent: &str) -> String {
    let (t, s, h, k, a) = (c(title), c(start), c(home), c(cookie), c(agent));
    // SAFETY: the strings outlive the call, which copies them.
    unsafe { take(aeri_web_login(t.as_ptr(), s.as_ptr(), h.as_ptr(), k.as_ptr(), a.as_ptr())) }
}

/// Runs the lyrics check's page, shown only if it wants a tap. Blocks, as above.
/// The answer is `token …`, `cancelled` or `failed …`.
pub fn web_challenge(title: &str, url: &str, script: &str) -> String {
    let (t, u, s) = (c(title), c(url), c(script));
    // SAFETY: as above.
    unsafe { take(aeri_web_challenge(t.as_ptr(), u.as_ptr(), s.as_ptr())) }
}

/// Sound that goes on with the screen locked or another app in front.
pub fn audio_session() -> bool {
    // SAFETY: no arguments; AVAudioSession may be used from any thread.
    unsafe { aeri_audio_session() }
}

pub fn keep_screen_on(on: bool) {
    // SAFETY: a plain value; the native side goes to the main thread itself.
    unsafe { aeri_keep_screen_on(on) }
}

/// Says each time the app comes on screen again (`Event::Returned` in src/ui/car.rs). Once,
/// on the main thread.
pub fn watch_return() {
    // SAFETY: no arguments; it only adds an observer.
    unsafe { aeri_watch_return() }
}

/// Says whether there's a connection, and each time that changes (`Event::Network` in
/// src/ui/car.rs). Going from one network to another, and whether it's mobile data, is told to
/// the connections directly: music plays on with the app out of sight.
pub fn watch_network() {
    extern "C" fn on(mobile_data: bool, moved: bool) {
        // First, so what's asked for again is what the new network takes.
        crate::proxy::set_mobile_data(mobile_data);
        if moved {
            crate::proxy::moved();
        }
    }
    // SAFETY: a plain function that stays; it only starts a monitor, once.
    unsafe { aeri_watch_network(on) }
}

/// How much of the bottom of the screen the keyboard covers, in UIKit's points; 0 with it
/// away. Kept up to date from [`watch_return`] on.
pub fn keyboard_height() -> f32 {
    // SAFETY: no arguments; written and read on the main thread, which egui draws on.
    unsafe { aeri_keyboard_height() as f32 }
}

/// What the notch, the status bar and the home indicator take off each edge of the window
/// now, in UIKit's points: top, left, bottom, right.
pub fn safe_area() -> [f32; 4] {
    let mut out = [0.0f64; 4];
    // SAFETY: it writes four numbers; on the main thread, which egui draws on.
    unsafe { aeri_safe_area(out.as_mut_ptr()) }
    out.map(|v| v as f32)
}

/// Settings › Accessibility › Motion › Reduce Motion. On the main thread.
pub fn reduce_motion() -> bool {
    // SAFETY: takes nothing, and reads one setting.
    unsafe { aeri_reduce_motion() }
}

/// A small tap under the finger.
pub fn haptic(firm: bool) {
    // SAFETY: a plain value; the native side goes to the main thread itself.
    unsafe { aeri_haptic(firm) }
}

/// The icon picked in place of the app's own one, by its name in ios/build.sh; empty for its
/// own. On the main thread.
pub fn app_icon() -> String {
    // SAFETY: no arguments; the string is ours to free.
    unsafe { take(aeri_app_icon()) }
}

/// Puts another icon on the Home Screen, or with no name the app's own one.
pub fn set_app_icon(name: &str) {
    let name = c(name);
    // SAFETY: the string outlives the call, which copies it.
    unsafe { aeri_set_app_icon(name.as_ptr()) }
}

/// What this iPhone is called: only "iPhone" or "iPad", unless Apple lets the app know its own
/// name. On the main thread.
pub fn device_name() -> String {
    // SAFETY: no arguments; the string is ours to free.
    unsafe { take(aeri_device_name()) }
}

/// Shows the system's list of speakers and TVs to play on, from the button at `from` (in
/// UIKit's points): an iPad points at it.
pub fn pick_route(from: egui::Rect) {
    // SAFETY: as above.
    unsafe { aeri_pick_route(from.left().into(), from.top().into(), from.width().into(), from.height().into()) }
}

/// Opens a link, or shows a file or folder of the app's in the Files app.
pub fn open(target: &std::ffi::OsStr) {
    let target = target.to_string_lossy();
    let url = match target.strip_prefix('/') {
        Some(_) => url::Url::from_file_path(&*target).map(|u| u.as_str().replacen("file://", "shareddocuments://", 1)).unwrap_or_default(),
        None => target.into_owned(),
    };
    let url = c(&url);
    // SAFETY: the string outlives the call, which copies it.
    unsafe { aeri_open_url(url.as_ptr()) }
}

/// The part of the app's folder the Files app shows (On My iPhone › Aeri).
pub fn documents() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join("Documents")
}
