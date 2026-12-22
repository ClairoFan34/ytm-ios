//! The part of `rfd`'s interface Aeri uses, on iOS: files are picked with the system's
//! document picker (ios/native.m). Every call blocks until the picker closes, so it must
//! not run on the main thread; Aeri picks files on threads of their own.

use std::ffi::{CStr, CString, c_char};
use std::path::{Path, PathBuf};

unsafe extern "C" {
    /// Newline-separated paths of copies in the app's temporary folder, or null. `free` it.
    fn aeri_pick_files(extensions: *const c_char, many: bool) -> *mut c_char;
    fn aeri_alert(title: *const c_char, text: *const c_char);
    fn free(p: *mut std::ffi::c_void);
}

fn c(s: &str) -> CString {
    CString::new(s.replace('\0', "")).unwrap_or_default()
}

#[derive(Default)]
pub struct FileDialog {
    extensions: Vec<String>,
    name: String,
}

impl FileDialog {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_title(self, _: impl Into<String>) -> Self {
        self
    }

    pub fn set_directory(self, _: impl AsRef<Path>) -> Self {
        self
    }

    pub fn set_file_name(mut self, name: impl Into<String>) -> Self {
        self.name = name.into();
        self
    }

    pub fn add_filter(mut self, _: impl Into<String>, extensions: &[impl ToString]) -> Self {
        self.extensions.extend(extensions.iter().map(ToString::to_string));
        self
    }

    fn pick(&self, many: bool) -> Option<Vec<PathBuf>> {
        let exts = c(&self.extensions.join(","));
        // SAFETY: `exts` outlives the call; the answer is a malloc'd C string, freed once.
        let text = unsafe {
            let p = aeri_pick_files(exts.as_ptr(), many);
            if p.is_null() {
                return None;
            }
            let text = CStr::from_ptr(p).to_string_lossy().into_owned();
            free(p.cast());
            text
        };
        let files: Vec<PathBuf> = text.lines().map(PathBuf::from).collect();
        (!files.is_empty()).then_some(files)
    }

    pub fn pick_file(self) -> Option<PathBuf> {
        self.pick(false)?.pop()
    }

    pub fn pick_files(self) -> Option<Vec<PathBuf>> {
        self.pick(true)
    }

    /// iOS apps keep to their own folder: Aeri's downloads stay there, in the Files app.
    pub fn pick_folder(self) -> Option<PathBuf> {
        None
    }

    /// Exports go in Aeri's folder in the Files app, under a name nothing there has yet.
    pub fn save_file(self) -> Option<PathBuf> {
        let dir = PathBuf::from(std::env::var_os("HOME")?).join("Documents").join("Exports");
        std::fs::create_dir_all(&dir).ok()?;
        let safe = self.name.replace(['/', ':'], "-");
        let (stem, ext) = safe.rsplit_once('.').unwrap_or((&safe, "txt"));
        (1..).map(|n| dir.join(if n == 1 { format!("{stem}.{ext}") } else { format!("{stem} {n}.{ext}") })).find(|p| !p.exists())
    }
}

pub enum MessageLevel {
    Error,
}

pub enum MessageButtons {
    Ok,
}

#[derive(Default)]
pub struct MessageDialog {
    title: String,
    text: String,
}

impl MessageDialog {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_level(self, _: MessageLevel) -> Self {
        self
    }

    pub fn set_title(mut self, title: impl Into<String>) -> Self {
        self.title = title.into();
        self
    }

    pub fn set_description(mut self, text: impl Into<String>) -> Self {
        self.text = text.into();
        self
    }

    pub fn set_buttons(self, _: MessageButtons) -> Self {
        self
    }

    pub fn show(self) {
        let (title, text) = (c(&self.title), c(&self.text));
        // SAFETY: both strings outlive the call, which copies them.
        unsafe { aeri_alert(title.as_ptr(), text.as_ptr()) }
    }
}
