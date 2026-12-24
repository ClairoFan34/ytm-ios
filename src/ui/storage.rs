//! Settings › Storage on an iPhone: what takes up room, a row for each part with a button
//! that frees it. The songs downloaded are asked about first. Only files go: playlists,
//! likes and the account are YouTube Music's.

use egui::Ui;

use super::lists::LIKED_MUSIC;
use super::widgets::pill;
use super::{App, Dialog, pages};
use crate::cache::{Part, size_text};

/// The rows, under a line with all of it. `cache`: how much of it is only the cache, in
/// words, or what's being done to it.
pub(super) fn rows(app: &mut App, ui: &mut Ui, cache: &str) {
    let clearing = app.storage.clearing();
    let sizes = app.storage.sizes();
    let text = |n: Option<u64>| n.map_or_else(|| cache.to_owned(), size_text);
    let total = if clearing { cache.to_owned() } else { text(sizes.map(|s| s.total())) };
    pages::setting_row(ui, crate::tr!("storage-total"), Some(crate::tr!("storage-total-desc")), |ui| {
        ui.label(egui::RichText::new(&total).font(crate::theme::semibold(14.5)).color(crate::theme::text()));
    });
    pages::divider(ui);
    let songs = sizes.map_or(0, |s| s.songs);
    let taken = match sizes {
        Some(s) if songs > 0 => crate::tr!("storage-downloads-size", size = size_text(s.downloads), count = songs),
        Some(_) => crate::tr!("storage-no-downloads").to_owned(),
        None => cache.to_owned(),
    };
    pages::setting_row(ui, crate::tr!("settings-downloads"), Some(&taken), |ui| {
        ui.add_enabled_ui(songs > 0 && !clearing, |ui| {
            if pill(ui, crate::tr!("storage-delete-all"), None, false).clicked() {
                app.dialog = Some(Dialog::ConfirmDeleteDownloads);
            }
        });
    });
    for (part, title, desc, size) in [
        (Part::Covers, crate::tr!("storage-covers"), crate::tr!("storage-covers-desc"), sizes.map(|s| s.covers)),
        (Part::Played, crate::tr!("storage-played"), crate::tr!("storage-played-desc"), sizes.map(|s| s.played)),
        (Part::Rest, crate::tr!("storage-rest"), crate::tr!("storage-rest-desc"), sizes.map(|s| s.rest)),
    ] {
        pages::divider(ui);
        pages::setting_row(ui, title, Some(&format!("{}\n{desc}", text(size))), |ui| {
            ui.add_enabled_ui(size.is_some_and(|n| n > 0) && !clearing, |ui| {
                if pill(ui, crate::tr!("settings-clear"), None, false).clicked() {
                    app.storage.clear(ui.ctx(), app.backend.data_dir(), part);
                }
            });
        });
    }
}

impl App {
    /// The playlists kept downloaded, Liked Music with them: they'd bring the songs back.
    fn kept_lists(&self) -> Vec<String> {
        self.kept_downloaded.iter().chain(&self.kept_asking).cloned().chain(self.download_liked.then(|| LIKED_MUSIC.to_owned())).collect()
    }

    pub(super) fn delete_downloads_body(&self) -> String {
        let mut body = match self.storage.sizes() {
            Some(s) => crate::tr!("storage-delete-body", count = s.songs, size = size_text(s.downloads)),
            None => crate::tr!("storage-delete-body-unmeasured").to_owned(),
        };
        if !self.kept_lists().is_empty() {
            body.push(' ');
            body.push_str(crate::tr!("storage-delete-kept"));
        }
        body
    }

    /// Every downloaded song, once asked. What's still downloading stops, and playlists kept
    /// downloaded aren't any more, or the songs would be back at the next launch.
    pub(super) fn delete_downloads(&mut self, ctx: &egui::Context) {
        for id in self.kept_lists() {
            self.keep_downloaded(&id, false);
        }
        for run in &self.download_runs {
            self.backend.cancel_downloads(&run.key);
        }
        self.storage.clear(ctx, self.backend.data_dir(), Part::Downloads);
    }

    /// Every frame: says what a clear that's done freed.
    pub(super) fn poll_storage(&mut self) {
        let Some((part, freed, failed)) = self.storage.take_freed() else { return };
        let size = size_text(freed);
        match part {
            Part::Downloads => {
                self.all_downloaded.clear();
                if self.selection.page == Some(super::Page::Library(super::LibTab::Downloads)) {
                    self.selection.clear();
                }
                self.read_downloads();
                self.toast(if failed > 0 { crate::tr!("storage-delete-failed", count = failed) } else { crate::tr!("storage-downloads-deleted", size = size) });
            }
            Part::All { .. } => self.toast(crate::tr!("settings-cache-cleared", size = size)),
            Part::Covers | Part::Played | Part::Rest => self.toast(crate::tr!("storage-freed", size = size)),
        }
    }
}
