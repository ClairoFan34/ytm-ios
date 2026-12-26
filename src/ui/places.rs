//! Where each playlist or album was when something else took its place, on a phone: the
//! whole queue (with what was added and reordered), the song and how far into it, and
//! shuffle. Continue on its page puts that back. Playing the list any other way starts
//! fresh. The extension of `resume::Lists`, which keeps only the song.

use std::path::Path;
use std::time::Duration;

use super::queue::{Entry, Left, QueueList};
use super::playback::Start;
use super::{App, PlayingAs};
use crate::model::{Target, Track};

/// How many lists are remembered, and how many songs among them: the one left longest ago
/// goes first.
const KEPT: usize = 20;
const KEPT_SONGS: usize = 5000;

/// How many songs before and after the current one a place keeps.
const BEFORE: usize = 100;
const AFTER: usize = 1000;

const FILE: &str = "list_places.json";

/// Less than this far into a list's first song isn't worth continuing.
const BARELY: Duration = Duration::from_secs(10);

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Song {
    pub track: Track,
    /// Its playlist row's id (see `queue::Row`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row: Option<String>,
    /// It joined the queue after the list started (Play next, Add to queue, autoplay).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub added: bool,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Place {
    /// The list the queue was started from (`Offline` for one played from Downloads).
    pub list: QueueList,
    pub name: String,
    /// The account and channel whose it is.
    #[serde(default)]
    pub scope: Option<(String, String)>,
    pub songs: Vec<Song>,
    pub index: usize,
    pub position_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unshuffled: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mixed: Vec<String>,
    /// The song version or music video that was playing for the current song.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub playing_as: Option<Track>,
    /// Songs of the list were still coming in.
    #[serde(default)]
    pub filling: bool,
}

/// The list a place is filed under: one played from Downloads is the same playlist.
fn filed(list: &QueueList) -> Option<QueueList> {
    match list {
        QueueList::Playlist(id) | QueueList::Offline(id) => Some(QueueList::Playlist(id.clone())),
        QueueList::Album(id) => Some(list.clone()).filter(|_| !id.is_empty()),
        _ => None,
    }
}

fn target(list: &QueueList) -> Option<Target> {
    match list {
        QueueList::Offline(id) => Some(Target::Playlist(id.clone())),
        other => other.target(),
    }
}

/// The places kept, the one left longest ago first.
#[derive(Default, serde::Serialize, serde::Deserialize)]
pub struct Places(Vec<Place>);

impl Places {
    pub(super) fn load(dir: &Path) -> Self {
        std::fs::read(dir.join(FILE)).ok().and_then(|j| serde_json::from_slice(&j).ok()).unwrap_or_default()
    }

    fn store(&self, dir: &Path) {
        // Whole or not at all: the app can be stopped partway.
        let tmp = dir.join(format!("{FILE}.tmp"));
        let written = serde_json::to_vec(self).map_err(std::io::Error::other).and_then(|j| std::fs::write(&tmp, j)).and_then(|()| std::fs::rename(&tmp, dir.join(FILE)));
        if let Err(e) = written {
            log::warn!("couldn't save where playlists were left: {e}");
        }
    }

    pub fn get(&self, scope: &Option<(String, String)>, list: &QueueList) -> Option<&Place> {
        let list = filed(list)?;
        self.0.iter().find(|p| p.scope == *scope && filed(&p.list).as_ref() == Some(&list))
    }

    /// Whether there was one.
    fn forget(&mut self, scope: &Option<(String, String)>, list: &QueueList) -> bool {
        let Some(list) = filed(list) else { return false };
        let n = self.0.len();
        self.0.retain(|p| p.scope != *scope || filed(&p.list).as_ref() != Some(&list));
        self.0.len() != n
    }

    fn keep(&mut self, place: Place) {
        self.forget(&place.scope.clone(), &place.list.clone());
        self.0.push(place);
        let mut songs: usize = self.0.iter().map(|p| p.songs.len()).sum();
        while self.0.len() > KEPT || (songs > KEPT_SONGS && self.0.len() > 1) {
            songs -= self.0.remove(0).songs.len();
        }
    }
}

impl Place {
    /// The queue `left` as a place in `list`, `at` into its song; `ended`: that song played
    /// out. `None` when there's nothing to continue: barely begun, or played to the end.
    fn of(left: Left, list: QueueList, name: String, scope: Option<(String, String)>, at: Duration, ended: bool, repeats: bool) -> Option<Self> {
        let current = left.entries.get(left.index)?;
        let added = |e: &Entry| left.elsewhere.contains(&e.track.id);
        let more_of_the_list = left.entries[left.index + 1..].iter().any(|e| !added(e));
        let near_end = current.track.duration.is_some_and(|d| at + BARELY >= Duration::from_secs(d.into()));
        if !more_of_the_list && !left.filling && !repeats && (ended || near_end || added(current)) {
            return None;
        }
        if left.index == 0 && at < BARELY {
            return None;
        }
        let from = left.index.saturating_sub(BEFORE);
        let to = (left.index + AFTER).min(left.entries.len());
        let songs = left.entries[from..to]
            .iter()
            .map(|e| Song { track: e.track.clone(), row: e.row.as_ref().map(|r| r.set_id.clone()), added: added(e) })
            .collect();
        Some(Self {
            list,
            name,
            scope,
            songs,
            index: left.index - from,
            position_ms: if ended { 0 } else { at.as_millis() as u64 },
            unshuffled: left.unshuffled,
            mixed: left.mixed.into_iter().collect(),
            playing_as: None,
            filling: left.filling,
        })
    }

    pub fn current(&self) -> Option<&Track> {
        self.songs.get(self.index).map(|s| &s.track)
    }

    /// Take out the list's songs that `keep` says are gone, keeping what was added to the
    /// queue. The place moves to the next song that's left, from its start. False when
    /// none is left to play from there.
    fn prune(&mut self, keep: impl Fn(&Track) -> bool) -> bool {
        let stays = |s: &Song| s.added || keep(&s.track);
        let before = self.songs[..self.index.min(self.songs.len())].iter().filter(|s| stays(s)).count();
        if !self.current_stays(&stays) {
            self.position_ms = 0;
            self.playing_as = None;
        }
        self.songs.retain(|s| stays(s));
        self.index = before;
        self.index < self.songs.len()
    }

    fn current_stays(&self, stays: &impl Fn(&Song) -> bool) -> bool {
        self.songs.get(self.index).is_some_and(stays)
    }
}

impl App {
    /// The queue was just replaced, or cut down to the song playing: what it was goes down
    /// as its list's place, and the list it's from now starts fresh. Call it before
    /// anything of the new song starts, while the position is still the old one's.
    pub(super) fn keep_place(&mut self) {
        let left = self.queue.take_left();
        if !super::phone::on() || self.jam.active() {
            return;
        }
        let scope = self.backend.playlist_cache_scope();
        let now = self.queue_list.clone().filter(|l| filed(l).is_some()).map(|list| {
            let name = self.queue_source.as_ref().and_then(|s| self.source_label_and_name(s)).map(|(_, name)| name).unwrap_or_default();
            (list, name)
        });
        let was = std::mem::replace(&mut self.live_list, now.clone());
        let Some(left) = left else { return };
        let mut changed = false;
        if let Some((list, name)) = was
            && now.as_ref().and_then(|(l, _)| filed(l)) != filed(&list)
        {
            let id = left.entries.get(left.index).map(|e| e.track.id.as_str());
            // A song still loading hasn't got anywhere, unless it was waiting to start there.
            let started = self.resume_at.is_some() || (self.left_from.is_some() && self.left_from.as_deref() == id);
            let at = if started { self.current_at() } else { Duration::ZERO };
            let playing_as = self.playing_as.as_ref().filter(|p| p.generation == self.generation && id == Some(p.listed.as_str())).map(|p| p.song.clone());
            let ended = self.ended;
            let repeats = self.queue.repeat == super::Repeat::All;
            match Place::of(left, list.clone(), name.clone(), scope.clone(), at, ended, repeats) {
                Some(mut place) => {
                    place.playing_as = playing_as;
                    self.places.keep(place);
                    // Offered at once, unless an Undo is up: that isn't cut short for it.
                    if self.undo.is_none() && !name.is_empty() {
                        let msg = crate::tr!("status-left-list", name = name.as_str());
                        self.toast(msg.clone());
                        self.toast_continue = Some((msg, list));
                    }
                }
                None => {
                    self.places.forget(&scope, &list);
                    if let Some(Target::Playlist(id)) = target(&list) {
                        self.left_lists.forget(&id);
                    }
                }
            }
            changed = true;
        }
        if let Some((list, _)) = &now {
            changed |= self.places.forget(&scope, list);
        }
        if changed {
            self.places.store(self.backend.data_dir());
        }
    }

    /// The place Continue would go back to on `list`'s page: none while the queue is
    /// playing from it.
    pub(super) fn place_in(&self, list: &QueueList) -> Option<&Place> {
        if !super::phone::on() || self.jam.guest() {
            return None;
        }
        let playing = self.live_list.as_ref().is_some_and(|(l, _)| filed(l) == filed(list));
        self.places.get(&self.backend.playlist_cache_scope(), list).filter(|_| !playing)
    }

    /// Put `list`'s queue back as it was left, and play on from there.
    pub(super) fn continue_list(&mut self, list: &QueueList) {
        if self.jam.guest() {
            return;
        }
        let scope = self.backend.playlist_cache_scope();
        let Some(mut place) = self.places.get(&scope, list).cloned() else { return };
        // What's been taken out of the playlist since is left out, when all of it is here to
        // tell. Its songs still to come when it was left follow.
        let mut more = Vec::new();
        let mut left_to_play = true;
        if let Some(Target::Playlist(id) | Target::Album(id)) = target(&place.list)
            && let Some(o) = self.opened(&id).filter(|o| o.complete && !o.c.tracks.is_empty())
        {
            let there: std::collections::HashSet<&str> = o.c.tracks.iter().map(|t| t.id.as_str()).collect();
            if place.filling {
                let have: std::collections::HashSet<&str> = place.songs.iter().map(|s| s.track.id.as_str()).collect();
                let got_to = o.c.tracks.iter().rposition(|t| have.contains(t.id.as_str())).map_or(0, |i| i + 1);
                more = o.c.tracks[got_to..].to_vec();
            }
            // None of it in the playlist: it's another version of it, nothing to go by.
            if place.songs.iter().any(|s| there.contains(s.track.id.as_str())) {
                left_to_play = place.prune(|t| there.contains(t.id.as_str()));
            }
        }
        // In offline mode, on from the first song that's on the phone.
        if left_to_play && self.offline_mode.on() {
            let (allow_song, clean) = (self.allows_song_versions(), self.hide_explicit);
            match place.songs.iter().skip(place.index).position(|s| crate::downloads::can_play(&s.track, allow_song, clean)) {
                Some(0) => {}
                Some(n) => {
                    place.index += n;
                    place.position_ms = 0;
                    place.playing_as = None;
                }
                None => return self.toast(crate::tr!("nav-offline-track-missing")),
            }
        }
        if !left_to_play && more.is_empty() {
            self.places.forget(&scope, list);
            self.places.store(self.backend.data_dir());
            return self.toast(crate::tr!("status-nothing-to-continue"));
        }
        let Place { list, name, songs, index, position_ms, unshuffled, mixed, playing_as, .. } = place;
        let Some(source) = target(&list) else { return };
        let playlist = match &source {
            Target::Playlist(id) => id.clone(),
            _ => String::new(),
        };
        let elsewhere = songs.iter().filter(|s| s.added).map(|s| s.track.id.clone()).collect();
        let entries: Vec<Entry> = songs.into_iter().map(|s| Entry::listed(s.track, &playlist, s.row)).collect();
        self.drop_pending_play();
        self.radio_pending = None;
        let queued = super::jam::to_come(self);
        self.queue.take_up(entries, index, unshuffled, elsewhere, mixed.into_iter().collect(), more);
        super::jam::requeue(self, queued);
        self.played_title = Some((source.clone(), name));
        self.queue_source = Some(source);
        self.queue_list = Some(list);
        super::jam::queue_replaced(self);
        self.keep_place();
        let Some(track) = self.current().cloned() else { return };
        self.picked = false;
        self.recoveries = 0;
        self.video_choice = None;
        self.playing_as = playing_as.map(|song| PlayingAs { generation: self.generation, listed: track.id.clone(), song });
        self.start_current(Duration::from_millis(position_ms), true, Start::Usual);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::queue::{Queue, Repeat};

    fn track(id: &str) -> Track {
        Track { id: id.into(), title: id.into(), duration: Some(200), ..Default::default() }
    }

    fn list() -> QueueList {
        QueueList::Playlist("PL".into())
    }

    /// The queue's place as it's replaced by something else, `at` seconds into its song.
    fn place(q: &mut Queue, at: u64, ended: bool) -> Option<Place> {
        assert!(q.replace(vec![track("other")], 0, None));
        Place::of(q.take_left().unwrap(), list(), "Mix".into(), None, Duration::from_secs(at), ended, false)
    }

    fn ids(songs: &[Song]) -> Vec<&str> {
        songs.iter().map(|s| s.track.id.as_str()).collect()
    }

    #[test]
    fn keeps_the_queue_as_it_was() {
        let mut q = Queue::new(Repeat::Off);
        q.replace(["a", "b", "c", "d"].map(track).to_vec(), 0, None);
        q.toggle_shuffle();
        q.advance();
        q.play_next(track("added"));
        let order: Vec<String> = q.entries.iter().map(|e| e.track.id.clone()).collect();
        let p = place(&mut q, 42, false).unwrap();
        assert_eq!(ids(&p.songs), order);
        assert_eq!((p.index, p.position_ms), (1, 42_000));
        assert!(p.songs.iter().any(|s| s.added && s.track.id == "added"));
        // Put back: shuffled still, and shuffle off returns the playlist's order.
        let elsewhere = p.songs.iter().filter(|s| s.added).map(|s| s.track.id.clone()).collect();
        let entries = p.songs.iter().map(|s| Entry::from(s.track.clone())).collect();
        q.take_up(entries, p.index, p.unshuffled, elsewhere, Default::default(), Vec::new());
        assert!(q.shuffled());
        assert_eq!(q.entries.iter().map(|e| e.track.id.clone()).collect::<Vec<_>>(), order);
        q.toggle_shuffle();
        let back: Vec<&str> = q.entries.iter().map(|e| e.track.id.as_str()).filter(|i| *i != "added").collect();
        assert_eq!(back, ["a", "b", "c", "d"]);
    }

    #[test]
    fn nothing_to_continue_barely_begun_or_finished() {
        let mut q = Queue::new(Repeat::Off);
        q.replace(["a", "b"].map(track).to_vec(), 0, None);
        assert!(place(&mut q, 3, false).is_none());
        q.replace(["a", "b"].map(track).to_vec(), 1, None);
        assert!(place(&mut q, 195, false).is_none());
        q.replace(["a", "b"].map(track).to_vec(), 1, None);
        assert!(place(&mut q, 0, true).is_none());
        // Gone on into autoplay's songs: the playlist is over.
        q.replace(["a", "b"].map(track).to_vec(), 1, None);
        q.add_radio("b", vec![track("radio")]);
        q.advance();
        assert!(place(&mut q, 60, false).is_none());
        // Midway through the last song, it isn't.
        q.replace(["a", "b"].map(track).to_vec(), 1, None);
        assert!(place(&mut q, 60, false).is_some());
    }

    #[test]
    fn songs_removed_since_are_left_out() {
        let mut q = Queue::new(Repeat::Off);
        q.replace(["a", "b", "c", "d"].map(track).to_vec(), 1, None);
        q.enqueue(track("added"));
        let mut p = place(&mut q, 42, false).unwrap();
        let mut gone = p.clone();
        assert!(p.prune(|t| t.id != "a"));
        assert_eq!((ids(&p.songs), p.index, p.position_ms), (vec!["b", "c", "d", "added"], 0, 42_000));
        // The song it was on is gone: the next one, from its start.
        assert!(gone.prune(|t| t.id != "b" && t.id != "c"));
        assert_eq!((gone.current().unwrap().id.as_str(), gone.position_ms), ("d", 0));
    }

    #[test]
    fn only_so_many_are_kept() {
        let mut places = Places::default();
        let mut q = Queue::new(Repeat::Off);
        q.replace(["a", "b"].map(track).to_vec(), 0, None);
        let one = place(&mut q, 42, false).unwrap();
        for i in 0..=KEPT {
            places.keep(Place { list: QueueList::Playlist(i.to_string()), ..one.clone() });
        }
        assert!(places.get(&None, &QueueList::Playlist("0".into())).is_none());
        // Played from Downloads, it's the same playlist; another account's isn't.
        assert!(places.get(&None, &QueueList::Offline("1".into())).is_some());
        assert!(places.get(&Some(("x".into(), String::new())), &QueueList::Playlist("1".into())).is_none());
    }
}
