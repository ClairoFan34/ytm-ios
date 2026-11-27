//! While the window is in the tray, the app leaves the Dock and the Cmd-Tab
//! switcher on macOS, so only the tray icon is left. Elsewhere a hidden window
//! already leaves the taskbar and Alt-Tab, so this does nothing.

/// Out of the Dock and Cmd-Tab while `hidden`, back in them otherwise. Cheap to
/// call every frame: only a change reaches AppKit.
#[cfg(target_os = "macos")]
pub fn set_hidden(hidden: bool) {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
    use std::sync::atomic::{AtomicBool, Ordering};

    static HIDDEN: AtomicBool = AtomicBool::new(false);
    if HIDDEN.load(Ordering::Relaxed) == hidden {
        return;
    }
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let app = NSApplication::sharedApplication(mtm);
    let policy = if hidden { NSApplicationActivationPolicy::Accessory } else { NSApplicationActivationPolicy::Regular };
    if !app.setActivationPolicy(policy) {
        log::warn!("couldn't change the Dock icon's visibility");
        return;
    }
    HIDDEN.store(hidden, Ordering::Relaxed);
    if !hidden {
        // Back as a regular app, it has to come to the front itself for the window to get focus.
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
    }
}

#[cfg(not(target_os = "macos"))]
pub fn set_hidden(_hidden: bool) {}
