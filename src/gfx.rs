//! OpenGL's types, from eframe. On iOS eframe has no OpenGL (Metal draws everything), so
//! there they come from the crates themselves, only so the same code compiles: there's
//! never a context to call it with.

#[cfg(not(target_os = "ios"))]
pub use eframe::{egui_glow, glow};
#[cfg(target_os = "ios")]
pub use {egui_glow, glow};

#[cfg(not(target_os = "ios"))]
pub fn of<'a>(cc: &'a eframe::CreationContext<'_>) -> Option<&'a std::sync::Arc<glow::Context>> {
    cc.gl.as_ref()
}

#[cfg(target_os = "ios")]
pub fn of<'a>(_: &'a eframe::CreationContext<'_>) -> Option<&'a std::sync::Arc<glow::Context>> {
    None
}

#[cfg(not(target_os = "ios"))]
pub fn of_frame(frame: &eframe::Frame) -> Option<&std::sync::Arc<glow::Context>> {
    frame.gl()
}

#[cfg(target_os = "ios")]
pub fn of_frame(_: &eframe::Frame) -> Option<&std::sync::Arc<glow::Context>> {
    None
}
