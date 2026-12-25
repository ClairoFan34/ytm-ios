//! The home screen's widgets, which a car shows too, CarPlay app or not (ios/widget): what's
//! playing, and Liked Music with the playlists played last. Their buttons come in as the
//! car's do (`Event`).

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::{App, EVERY, LIBRARY_SONGS, LIKED_MUSIC, QueueList, Row, Screen, Tap, card_row, cover, json};
use crate::model::{Card, ShelfKind, Target};
use crate::ui::playback::Order;

/// How many playlists the larger widget has room for; the small one shows the first four.
const LISTS: usize = 8;
/// How many played lately are looked at: not all of them may be shown.
const RECENT: usize = 12;
/// The names of those, for the ones neither the library nor Home has. In the data folder.
const NAMES: &str = "widget-playlists.json";

/// How a list started from a widget plays: Settings › Playback, and each Playlists widget's
/// own (ios/widget/Shared.swift has the same names).
#[derive(Deserialize, Clone, Copy, Debug, Default, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum WidgetOrder {
    /// With shuffle on or off as it is in the app.
    #[default]
    App,
    Shuffled,
    Ordered,
}

impl WidgetOrder {
    pub const ALL: [Self; 3] = [Self::App, Self::Shuffled, Self::Ordered];

    pub fn label(self) -> &'static str {
        match self {
            Self::App => crate::tr!("settings-widget-order-app"),
            Self::Shuffled => crate::tr!("settings-widget-order-shuffled"),
            Self::Ordered => crate::tr!("settings-widget-order-ordered"),
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::App => "app",
            Self::Shuffled => "shuffled",
            Self::Ordered => "ordered",
        }
    }

    pub fn from_key(key: &str) -> Self {
        Self::ALL.into_iter().find(|o| o.key() == key).unwrap_or_default()
    }

    pub(super) fn order(self) -> Order {
        match self {
            Self::App => Order::Usual,
            Self::Shuffled => Order::Once(true),
            Self::Ordered => Order::Once(false),
        }
    }
}

#[derive(Serialize)]
struct State {
    title: String,
    artist: String,
    cover: Option<String>,
    playing: bool,
    playlists: Vec<Playlist>,
    /// The `Tap` that plays Liked Music. `None`: signed out.
    liked: Option<String>,
    /// How many events were done, and whether what they asked for is still loading: a button
    /// waits for its answer.
    done: u32,
    busy: bool,
}

#[derive(Serialize, Debug, PartialEq)]
struct Playlist {
    #[serde(skip)]
    id: String,
    title: String,
    cover: Option<String>,
    /// Drawn in place of a cover.
    symbol: Option<&'static str>,
    /// A `Tap` on all of it.
    tap: String,
}

/// A playlist by its name, for Siri and the Shortcuts app.
#[derive(Serialize, Clone, Debug, PartialEq)]
struct Spoken {
    id: String,
    title: String,
}

/// What a playlist played lately is called.
#[derive(Serialize, Deserialize, Clone, PartialEq)]
struct Named {
    id: String,
    title: String,
    cover: Option<String>,
}

#[derive(Default)]
pub(super) struct Widget {
    /// The playlists played lately, the latest first, and the account they're of. `None`:
    /// not looked up yet.
    recent: Vec<String>,
    of: Option<Option<String>>,
    named: Vec<Named>,
    done: u32,
    sent: String,
    siri_sent: String,
    made: Option<Instant>,
    /// Covers to send over once they're loaded, and since when.
    covers: Vec<(String, Instant)>,
}

/// How long a cover that won't load is tried for, and how often.
const COVER_WAIT: Duration = Duration::from_secs(120);
const COVER_RETRY: Duration = Duration::from_secs(5);

/// The tile that plays all of `screen`.
fn list_tile(id: &str, title: String, cover: Option<String>, screen: Screen) -> Playlist {
    Playlist { id: id.to_owned(), title, cover, symbol: None, tap: json(&Tap::All { screen, shuffle: false }) }
}

/// A row that opens a playlist, as the widget's tile that plays it.
fn tile(row: Row) -> Option<Playlist> {
    let screen: Screen = serde_json::from_str(row.opens.as_deref()?).ok()?;
    let id = match &screen {
        Screen::List(Target::Playlist(id)) | Screen::Kept(id) => id.clone(),
        _ => return None,
    };
    Some(list_tile(&id, row.title, row.cover, screen))
}

/// The first of them, each playlist once.
fn first_of(tiles: impl IntoIterator<Item = Playlist>) -> Vec<Playlist> {
    let mut lists: Vec<Playlist> = Vec::new();
    for t in tiles {
        if lists.len() == LISTS {
            break;
        }
        if !lists.iter().any(|l| l.id == t.id) {
            lists.push(t);
        }
    }
    lists
}

/// Each once, those without a name left out.
fn spoken(lists: impl Iterator<Item = Spoken>) -> Vec<Spoken> {
    let mut seen = std::collections::HashSet::new();
    lists.filter(|l| !l.title.is_empty() && seen.insert(l.id.clone())).collect()
}

/// `id` was played last.
fn to_front(recent: &mut Vec<String>, id: &str) {
    recent.retain(|r| r != id);
    recent.insert(0, id.to_owned());
    recent.truncate(RECENT);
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
        self.sync_recents();
        if let Some(lists) = self.siri_playlists() {
            let text = json(&lists);
            if text != self.car.widget.siri_sent {
                native::siri(&text);
                self.car.widget.siri_sent = text;
            }
        }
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

    /// Keeps up with the playlists played, from the listening history: with that turned off,
    /// none are remembered.
    fn sync_recents(&mut self) {
        let account = self.backend.history_account();
        if self.car.widget.of.as_ref() != Some(&account) {
            let dir = self.backend.data_dir();
            self.car.widget.recent = crate::history::recent_playlists(dir, account.as_deref(), RECENT);
            self.car.widget.named = std::fs::read(dir.join(NAMES)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
            self.car.widget.of = Some(account);
        }
        if self.listening_on
            && self.playing()
            && !self.queue.plays_elsewhere()
            && let Some(QueueList::Playlist(id) | QueueList::Offline(id)) = &self.queue_list
            && self.car.widget.recent.first() != Some(id)
        {
            to_front(&mut self.car.widget.recent, id);
        }
        let known = |id: &String| self.playlist_named(id).or_else(|| self.car.widget.named.iter().find(|n| n.id == *id).cloned());
        let named: Vec<Named> = self.car.widget.recent.iter().filter_map(known).collect();
        if named != self.car.widget.named {
            if let Err(e) = std::fs::write(self.backend.data_dir().join(NAMES), json(&named)) {
                log::info!("widget: {NAMES}: {e}");
            }
            self.car.widget.named = named;
        }
    }

    /// The listening history was cleared.
    pub(in crate::ui) fn forget_widget_recents(&mut self) {
        self.car.widget.recent.clear();
        self.car.widget.named.clear();
        let _ = std::fs::remove_file(self.backend.data_dir().join(NAMES));
    }

    /// What playlist `id` is called, from wherever it's listed now.
    fn playlist_named(&self, id: &str) -> Option<Named> {
        let is = |c: &&Card| matches!(&c.target, Target::Playlist(p) if p == id);
        let library = self.library.as_ref().map(|l| l.playlists.as_slice()).or(self.sidebar_cache.as_deref()).unwrap_or_default();
        let (title, thumbs) = library
            .iter()
            .chain(self.home_cards())
            .find(is)
            .map(|c| (&*c.title, c.thumbs.as_slice()))
            .or_else(|| self.opened(id).map(|o| (&*o.c.title, o.c.thumbs.as_slice())))
            .or_else(|| self.kept_playlists().find(|k| k.id == id).map(|k| (k.title, k.thumbs)))?;
        (!title.is_empty()).then(|| Named { id: id.to_owned(), title: title.to_owned(), cover: cover(thumbs) })
    }

    fn home_cards(&self) -> impl Iterator<Item = &Card> {
        self.home.iter().flat_map(|h| &h.shelves).flat_map(|s| match &s.kind {
            ShelfKind::Cards(cards) => cards.as_slice(),
            ShelfKind::Songs { .. } => &[],
        })
    }

    /// Where playlist `id` plays from. With no connection, one kept downloaded plays from its files.
    pub(super) fn widget_screen(&self, id: &str) -> Screen {
        if self.offline && self.kept_playlists().any(|k| k.id == id) { Screen::Kept(id.to_owned()) } else { Screen::List(Target::Playlist(id.to_owned())) }
    }

    /// The playlists Siri and the Shortcuts app know by name (ios/widget/Siri.swift): all of the
    /// library's, unlike the widgets'. `None` while the library isn't known yet: the ones from
    /// last time stay until then.
    fn siri_playlists(&self) -> Option<Vec<Spoken>> {
        if self.logged_in && self.library.is_none() && self.sidebar_cache.is_none() {
            return None;
        }
        let lists = self.widget_lists().into_iter().chain(self.car_playlists().into_iter().chain(self.car_kept()).filter_map(tile));
        Some(spoken(lists.map(|l| Spoken { id: l.id, title: l.title })))
    }

    /// Liked Music, the playlists played last, then the library's, which YouTube Music lists
    /// by their latest use.
    fn widget_lists(&self) -> Vec<Playlist> {
        let screen = |id: &str| self.widget_screen(id);
        let liked = self.logged_in.then(|| Playlist { symbol: Some("heart.fill"), ..list_tile(LIKED_MUSIC, crate::tr!("nav-liked-songs").to_owned(), None, screen(LIKED_MUSIC)) });
        let recent = self.car.widget.named.iter().filter(|n| n.id != LIKED_MUSIC && n.id != LIBRARY_SONGS);
        let recent = recent.map(|n| list_tile(&n.id, n.title.clone(), n.cover.clone(), screen(&n.id)));
        let library = self.car_playlists().into_iter().chain(self.car_kept()).filter_map(tile);
        // Signed out there may be few: Home's too, so there's something to tap.
        let home = self.home_cards().filter(|_| !self.logged_in).map(card_row).filter_map(tile);
        first_of(liked.into_iter().chain(recent).chain(library).chain(home))
    }

    fn widget_state(&self) -> State {
        let song = self.current();
        let lists = self.widget_lists();
        State {
            title: song.map(|t| t.title.clone()).unwrap_or_default(),
            artist: song.map(|t| t.artist_line()).unwrap_or_default(),
            cover: song.and_then(|t| if crate::downloads::indexed(&t.id) { Some(format!("{}{}", crate::images::FILE_COVER, t.id)) } else { cover(&t.thumbs) }),
            playing: self.playing() || self.buffering,
            liked: lists.iter().find(|l| l.id == LIKED_MUSIC).map(|l| l.tap.clone()),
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

/// Whether this copy has the widgets: the small download (ios/build.sh) comes without them,
/// and a sideloading tool can leave them out.
pub fn installed() -> bool {
    std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("PlugIns/AeriWidgets.appex").is_dir())).unwrap_or(false)
}

/// The functions of ios/widget/App.swift.
#[cfg(target_os = "ios")]
mod native {
    use std::ffi::{CString, c_char};

    unsafe extern "C" {
        fn aeri_widget_show(state: *const c_char);
        fn aeri_widget_cover(uri: *const c_char, bytes: *const u8, len: isize);
        fn aeri_widget_has_cover(uri: *const c_char) -> bool;
        fn aeri_siri_playlists(lists: *const c_char);
    }

    pub fn show(state: &str) {
        let state = CString::new(state).unwrap_or_default();
        // SAFETY: the string outlives the call, which copies it; the app's frames are on the main thread.
        unsafe { aeri_widget_show(state.as_ptr()) }
    }

    pub fn siri(lists: &str) {
        let lists = CString::new(lists).unwrap_or_default();
        // SAFETY: as above.
        unsafe { aeri_siri_playlists(lists.as_ptr()) }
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
    pub fn siri(_: &str) {}
    pub fn cover(_: &str, _: &[u8]) {}
    pub fn has_cover(_: &str) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::super::Event;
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

    /// Each playlist once, where it comes first, and no more than there's room for.
    #[test]
    fn a_playlist_shows_once() {
        let made = |id: &str| list_tile(id, id.to_owned(), None, Screen::List(Target::Playlist(id.into())));
        let ids = |lists: Vec<Playlist>| lists.into_iter().map(|l| l.id).collect::<Vec<_>>();
        assert_eq!(ids(first_of(["LM", "PL2", "PL1", "PL2", "LM"].map(made))), ["LM", "PL2", "PL1"]);
        let many: Vec<String> = (0..20).map(|n| format!("PL{n}")).collect();
        assert_eq!(ids(first_of(many.iter().map(|m| made(m)))), many[..LISTS]);
    }

    #[test]
    fn the_one_played_last_comes_first() {
        let mut recent = vec!["PL1".to_owned(), "PL2".to_owned()];
        to_front(&mut recent, "PL2");
        assert_eq!(recent, ["PL2", "PL1"]);
        (0..30).for_each(|n| to_front(&mut recent, &format!("PX{n}")));
        assert_eq!((recent.len(), recent[0].as_str()), (RECENT, "PX29"));
    }

    /// Settings, and what a widget sends: with an order of its own, without one, and as an
    /// older version's widget, still on the home screen, does.
    #[test]
    fn a_widget_says_its_order() {
        for o in WidgetOrder::ALL {
            assert_eq!(WidgetOrder::from_key(o.key()), o);
            assert_eq!(serde_json::from_str::<WidgetOrder>(&json(&o.key())).unwrap(), o);
        }
        assert_eq!(WidgetOrder::from_key("?"), WidgetOrder::App);
        let tap = json(&Tap::All { screen: Screen::Kept("PL1".into()), shuffle: false });
        for (more, wanted) in [("", None), (",\"order\":null", None), (",\"order\":\"shuffled\"", Some(WidgetOrder::Shuffled)), (",\"order\":\"ordered\"", Some(WidgetOrder::Ordered))] {
            let event: Event = serde_json::from_str(&format!("{{\"Widget\":{{\"tap\":{tap}{more}}}}}")).unwrap();
            assert!(matches!(event, Event::Widget { tap: Tap::All { .. }, order } if order == wanted), "{more}");
        }
        assert_eq!(WidgetOrder::ALL.map(WidgetOrder::order), [Order::Usual, Order::Once(true), Order::Once(false)]);
    }

    /// What ios/widget/Siri.swift sends for a playlist, and what it's told of them.
    #[test]
    fn siri_asks_by_id() {
        for (text, wanted) in [("{\"List\":{\"id\":\"PL1\"}}", None), ("{\"List\":{\"id\":\"PL1\",\"order\":\"shuffled\"}}", Some(WidgetOrder::Shuffled))] {
            let event: Event = serde_json::from_str(text).unwrap();
            assert!(matches!(event, Event::List { id, order } if id == "PL1" && order == wanted), "{text}");
        }
        let s = |id: &str, title: &str| Spoken { id: id.into(), title: title.into() };
        let lists = spoken([s("LM", "Liked songs"), s("PL1", "Car"), s("PL2", ""), s("PL1", "Car")].into_iter());
        assert_eq!(lists, [s("LM", "Liked songs"), s("PL1", "Car")]);
        assert_eq!(json(&lists[..1].to_vec()), "[{\"id\":\"LM\",\"title\":\"Liked songs\"}]");
    }

    #[test]
    fn the_buttons_are_events() {
        for (text, wanted) in [("\"Toggle\"", "Toggle"), ("\"Play\"", "Play"), ("\"Pause\"", "Pause"), ("\"Next\"", "Next"), ("\"Previous\"", "Previous")] {
            assert_eq!(format!("{:?}", serde_json::from_str::<Event>(text).unwrap()), wanted);
        }
    }
}
