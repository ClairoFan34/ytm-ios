//! While the window is in the tray, the app leaves the Dock and the Cmd-Tab
//! switcher on macOS, so only the tray icon is left. Elsewhere a hidden window
//! already leaves the taskbar and Alt-Tab, so this does nothing.

/// Out of the Dock and Cmd-Tab while `hidden`, back in them otherwise. Cheap to
/// call every frame: only a change reaches AppKit.
///
/// Goes by the policy AppKit reports, not by what this asked for last: going back
/// to Regular, `setActivationPolicy` can say NO and switch anyway, and a remembered
/// "hidden" would then skip the next close and leave the icon in the Dock.
#[cfg(target_os = "macos")]
pub fn set_hidden(hidden: bool) {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
    use std::sync::atomic::{AtomicBool, Ordering};

    static WARNED: AtomicBool = AtomicBool::new(false);
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let app = NSApplication::sharedApplication(mtm);
    let want = if hidden { NSApplicationActivationPolicy::Accessory } else { NSApplicationActivationPolicy::Regular };
    if app.activationPolicy() == want {
        return;
    }
    app.setActivationPolicy(want);
    if app.activationPolicy() != want {
        // Once per failure, not every frame.
        if !WARNED.swap(true, Ordering::Relaxed) {
            log::warn!("couldn't change the Dock icon's visibility");
        }
        return;
    }
    WARNED.store(false, Ordering::Relaxed);
    if !hidden {
        // Back as a regular app, it has to come to the front itself for the window to get focus.
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
    }
}

#[cfg(not(target_os = "macos"))]
pub fn set_hidden(_hidden: bool) {}
