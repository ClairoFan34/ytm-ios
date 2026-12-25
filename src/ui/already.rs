//! A phone's "Already in …" toast, with a button to add the songs anyway.

use super::{App, Dialog, without_urls};
use crate::model::Track;
use crate::ytm::Duplicates;

pub(super) struct Offer {
    msg: String,
    playlist_id: String,
    /// What Add anyway adds.
    tracks: Vec<Track>,
    /// Raised by the Add to playlist sheet, and goes with it. `true`: it has Remove too.
    sheet: Option<bool>,
}

impl Offer {
    pub(super) fn in_sheet(&self) -> bool {
        self.sheet.is_some()
    }

    pub(super) fn can_remove(&self) -> bool {
        self.sheet == Some(true)
    }
}

/// The songs of `tracks` that didn't go in, `added` naming the ones that did (once for
/// each copy that went in).
fn left_out(tracks: Vec<Track>, mut added: Vec<String>) -> Vec<Track> {
    tracks
        .into_iter()
        .filter(|t| match added.iter().position(|a| *a == t.id) {
            Some(i) => {
                added.swap_remove(i);
                false
            }
            None => true,
        })
        .collect()
}

impl App {
    /// The offer whose toast is up now.
    pub(super) fn shown_offer(&self) -> Option<&Offer> {
        let (msg, _) = self.toast.as_ref()?;
        let sheet_open = matches!(self.dialog, Some(Dialog::PickPlaylist { .. }));
        self.offer.as_ref().filter(|o| o.msg == *msg && (o.sheet.is_none() || sheet_open))
    }

    /// Show `offer`, or keep it until another playlist's has had its turn.
    pub(super) fn offer(&mut self, offer: Offer) {
        if self.shown_offer().is_some_and(|o| o.playlist_id != offer.playlist_id && o.sheet.is_none()) {
            self.offers.push_back(offer);
            return;
        }
        let msg = offer.msg.clone();
        self.offer = Some(offer);
        self.toast(msg);
    }

    /// A tap on Add anyway (`add`) or Remove.
    pub(super) fn take_offer(&mut self, add: bool) {
        let Some(offer) = self.offer.take() else { return };
        self.toast = None;
        if add {
            self.add_to_playlist(offer.playlist_id, &offer.tracks, Duplicates::Add, false);
        } else if let Some(Dialog::PickPlaylist { ticks, .. }) = &mut self.dialog {
            // Out on Done, as any other box unticked.
            ticks.toggle(&offer.playlist_id);
        }
    }

    /// The Add to playlist sheet has this one song in playlist `id` already.
    pub(super) fn there_already_in_sheet(&mut self, id: String, tracks: Vec<Track>, can_remove: bool) {
        let title = self.playlist_title(&id);
        let msg = without_urls(crate::tr!("status-already-in", title = title.as_str()));
        self.offer(Offer { msg, playlist_id: id, tracks, sheet: Some(can_remove) });
    }

    /// An add found songs in the playlist already. `added`: the ones that went in all the
    /// same; `None`, none did, and which are there isn't known.
    pub(super) fn some_already_there(&mut self, id: String, tracks: Vec<Track>, added: Option<Vec<String>>) {
        let known = added.is_some();
        let added = added.unwrap_or_default();
        let all = tracks.len();
        let skipped = left_out(tracks, added.clone());
        let skipped_ids: Vec<String> = skipped.iter().map(|t| t.id.clone()).collect();
        self.lists.add_failed(&id, &skipped_ids);
        self.sync_card_count(&id);
        if !added.is_empty() {
            self.lists.edits.confirm_add(&id, &added);
            self.on_playlist_changed(id.clone(), crate::backend::PlaylistChange::Added, false);
        }
        if skipped.is_empty() {
            return;
        }
        let title = self.playlist_title(&id);
        let title = title.as_str();
        let msg = if !known {
            crate::tr!("status-some-already-in", title = title)
        } else if all == 1 {
            crate::tr!("status-already-in", title = title)
        } else if added.is_empty() {
            crate::tr!("status-all-already-in", title = title, count = all)
        } else {
            crate::tr!("status-added-some-already-in", title = title, added = added.len(), skipped = skipped.len())
        };
        let msg = without_urls(msg);
        self.offer(Offer { msg, playlist_id: id, tracks: skipped, sheet: None });
    }

    /// Signed in or out: offers about the last account's playlists go.
    pub(super) fn forget_offers(&mut self) {
        if self.shown_offer().is_some() {
            self.toast = None;
        }
        self.offer = None;
        self.offers.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::left_out;
    use crate::model::Track;

    #[test]
    fn add_anyway_gets_the_songs_that_did_not_go_in() {
        let song = |id: &str| Track { id: id.to_owned(), ..Default::default() };
        let ids = |v: Vec<Track>| v.into_iter().map(|t| t.id).collect::<Vec<_>>();
        let tracks = || vec![song("a"), song("b"), song("b"), song("c")];
        assert_eq!(ids(left_out(tracks(), vec!["b".into()])), ["a", "b", "c"]);
        assert_eq!(ids(left_out(tracks(), Vec::new())), ["a", "b", "b", "c"]);
        assert!(left_out(tracks(), vec!["a".into(), "b".into(), "b".into(), "c".into()]).is_empty());
    }
}
