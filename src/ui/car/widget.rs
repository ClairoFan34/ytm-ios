//! The home screen's widgets, which a car shows too, CarPlay app or not (ios/widget): what's
//! playing and a few playlists. Their buttons come in as the car's do (`Event`).

use std::time::{Duration, Instant};

use serde::Serialize;

use super::{App, EVERY, Row, Screen, card_row, cover, json};
use crate::model::{ShelfKind, Target};

/// How many playlists the widget has room for.
const LISTS: usize = 4;

#[derive(Serialize)]
struct State {
    title: String,
    artist: String,
    cover: Option<String>,
    playing: bool,
    playlists: Vec<Playlist>,
    /// How many events were done, and whether what they asked for is still loading: a button
    /// waits for its answer.
    done: u32,
    busy: bool,
}

#[derive(Serialize)]
struct Playlist {
    title: String,
    cover: Option<String>,
    /// A `Tap` on all of it.
    tap: String,
}

#[derive(Default)]
pub(super) struct Widget {
    done: u32,
    sent: String,
    made: Option<Instant>,
    /// Covers to send over once they're loaded, and since when.
    covers: Vec<(String, Instant)>,
}

/// How long a cover that won't load is tried for, and how often.
const COVER_WAIT: Duration = Duration::from_secs(120);
const COVER_RETRY: Duration = Duration::from_secs(5);

/// A row that opens a list, as the widget's tile that plays it.
fn tile(row: Row) -> Option<Playlist> {
    let screen: Screen = serde_json::from_str(row.opens.as_deref()?).ok()?;
    Some(Playlist { title: row.title, cover: row.cover, tap: json(&super::Tap::All { screen, shuffle: false }) })
}

impl App {
    /// Every frame, with how many events it just did.
    pub(super) fn sync_widget(&mut self, ctx: &egui::Context, did: usize) {
        if !cfg!(target_os = "ios") {
            return;
        }
        self.car.widget.done = self.car.widget.done.wrapping_add(did as u32);
        self.send_widget_covers(ctx);
        if let Some(wait) = self.car.widget.made.filter(|_| did == 0).and_then(|t| EVERY.checked_sub(t.elapsed())) {
            return ctx.request_repaint_after(wait.max(Duration::from_millis(1)));
        }
        self.car.widget.made = Some(Instant::now());
        let state = self.widget_state();
        let text = json(&state);
        if text == self.car.widget.sent {
            return;
        }
        for uri in state.cover.into_iter().chain(state.playlists.into_iter().filter_map(|p| p.cover)) {
            if !self.car.widget.covers.iter().any(|(u, _)| *u == uri) && !native::has_cover(&uri) {
                self.car.widget.covers.push((uri, Instant::now()));
            }
        }
        native::show(&text);
        self.car.widget.sent = text;
    }

    fn widget_state(&self) -> State {
        let song = self.current();
        // The library's, and for someone signed out the ones kept downloaded.
        let mut lists = self.car_playlists();
        lists.extend(self.car_kept());
        let mut lists: Vec<Playlist> = lists.into_iter().filter_map(tile).take(LISTS).collect();
        // None at all: Home's, so there's something to tap.
        if lists.is_empty() {
            let cards = self.home.iter().flat_map(|h| &h.shelves).flat_map(|s| match &s.kind {
                ShelfKind::Cards(cards) => cards.as_slice(),
                ShelfKind::Songs { .. } => &[],
            });
            lists.extend(cards.filter(|c| matches!(c.target, Target::Playlist(_))).map(card_row).filter_map(tile).take(LISTS));
        }
        State {
            title: song.map(|t| t.title.clone()).unwrap_or_default(),
            artist: song.map(|t| t.artist_line()).unwrap_or_default(),
            cover: song.and_then(|t| if crate::downloads::indexed(&t.id) { Some(format!("{}{}", crate::images::FILE_COVER, t.id)) } else { cover(&t.thumbs) }),
            playing: self.playing() || self.buffering,
            playlists: lists,
            done: self.car.widget.done,
            busy: self.buffering || self.play_pending.is_some() || self.offline_play_pending.is_some(),
        }
    }

    fn send_widget_covers(&mut self, ctx: &egui::Context) {
        use egui::load::BytesPoll;
        let hidden = self.window_hidden;
        self.car.widget.covers.retain(|(uri, since)| match ctx.try_load_bytes(uri) {
            Ok(BytesPoll::Pending { .. }) => true,
            Ok(BytesPoll::Ready { bytes, .. }) => {
                native::cover(uri, &bytes);
                if hidden {
                    ctx.forget_image(uri);
                }
                false
            }
            Err(e) => {
                // The loader tries again by itself, when asked.
                let again = since.elapsed() < COVER_WAIT;
                if again {
                    ctx.request_repaint_after(COVER_RETRY);
                } else {
                    log::info!("widget: cover {uri}: {e}");
                }
                again
            }
        });
    }
}

/// The functions of ios/widget/App.swift.
#[cfg(target_os = "ios")]
mod native {
    use std::ffi::{CString, c_char};

    unsafe extern "C" {
        fn aeri_widget_show(state: *const c_char);
        fn aeri_widget_cover(uri: *const c_char, bytes: *const u8, len: isize);
        fn aeri_widget_has_cover(uri: *const c_char) -> bool;
    }

    pub fn show(state: &str) {
        let state = CString::new(state).unwrap_or_default();
        // SAFETY: the string outlives the call, which copies it; the app's frames are on the main thread.
        unsafe { aeri_widget_show(state.as_ptr()) }
    }

    pub fn cover(uri: &str, bytes: &[u8]) {
        let uri = CString::new(uri).unwrap_or_default();
        // SAFETY: as above, for both.
        unsafe { aeri_widget_cover(uri.as_ptr(), bytes.as_ptr(), bytes.len() as isize) }
    }

    pub fn has_cover(uri: &str) -> bool {
        let uri = CString::new(uri).unwrap_or_default();
        // SAFETY: as above.
        unsafe { aeri_widget_has_cover(uri.as_ptr()) }
    }
}

#[cfg(not(target_os = "ios"))]
mod native {
    pub fn show(_: &str) {}
    pub fn cover(_: &str, _: &[u8]) {}
    pub fn has_cover(_: &str) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Event, Tap};
    use super::*;

    /// A playlist's tile plays all of it, by an event the car's side understands.
    #[test]
    fn a_tile_plays_its_playlist() {
        let screen = Screen::List(Target::Playlist("PL1".into()));
        let made = tile(Row { title: "Mix".into(), opens: Some(json(&screen)), ..Row::default() }).unwrap();
        let event: Event = serde_json::from_str(&format!("{{\"Tap\":{}}}", made.tap)).unwrap();
        assert!(matches!(event, Event::Tap(Tap::All { screen: s, shuffle: false }) if s == screen));
        assert!(tile(Row::default()).is_none(), "a row that opens nothing");
    }

    #[test]
    fn the_buttons_are_events() {
        for (text, wanted) in [("\"Toggle\"", "Toggle"), ("\"Play\"", "Play"), ("\"Next\"", "Next"), ("\"Previous\"", "Previous")] {
            assert_eq!(format!("{:?}", serde_json::from_str::<Event>(text).unwrap()), wanted);
        }
    }
}
