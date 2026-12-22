//! CarPlay: Home, the library, the downloads and the queue as lists on the car's screen.
//! ios/carplay.m draws them with the system's templates. This side says what's in them,
//! as JSON, whenever that changes, and does what's tapped. What's playing and its
//! play and skip buttons there are the system's Now Playing (`media.rs`).

#[cfg(target_os = "ios")]
use std::sync::OnceLock;
#[cfg(target_os = "ios")]
use std::sync::atomic::AtomicBool;
#[cfg(target_os = "ios")]
use std::sync::{Mutex, atomic::Ordering};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::collections::pinned_first;
use super::lists::{LIBRARY_SONGS, LIKED_MUSIC};
use super::queue::{QueueFill, QueueList};
use super::{Action, App, Repeat};
use crate::model::{Card, ShelfKind, Target, Thumb, Track};

/// The lists are made again this often at most; a tap answers at once.
const EVERY: Duration = Duration::from_millis(400);
/// The library is asked for again when it's shown after this long.
const LIBRARY_AGE: Duration = Duration::from_secs(300);
/// The most rows in one list. The car shows fewer still, and says how many (carplay.m).
const ROWS: usize = 500;
/// The most of one Home shelf: a glance, not a page.
const SHELF: usize = 12;
/// Songs shown after the one playing.
const UP_NEXT: usize = 100;
const COVER_PX: u32 = 240;

/// One list on the car's screen. Its JSON is its name on the other side.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
enum Screen {
    Home,
    Library,
    Downloads,
    Queue,
    /// An album or a playlist.
    List(Target),
    /// A playlist kept downloaded, played from its files.
    Kept(String),
}

/// What a row does.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
enum Tap {
    /// Song `id`, row `at` of this list. Should the list have changed, it's looked for by its id.
    Row { screen: Screen, at: usize, id: String },
    /// All of this list.
    All { screen: Screen, shuffle: bool },
    /// An artist's songs.
    Artist(String),
    /// A song on Home: its radio, as on the phone.
    Radio(String),
}

/// What comes from the car.
#[derive(Debug, Deserialize)]
enum Event {
    /// The car connected, or left.
    Connected(bool),
    /// This list came up: what it shows is asked for if it isn't here.
    Shown(Screen),
    /// It was left for good.
    Closed(Screen),
    Tap(Tap),
    /// A cover to send over.
    Cover(String),
    Shuffle,
    Repeat,
    Like,
}

#[derive(Serialize, Default)]
struct Row {
    title: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    detail: String,
    /// The cover's address, or a system symbol's name.
    #[serde(skip_serializing_if = "Option::is_none")]
    cover: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    symbol: Option<&'static str>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    round: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    explicit: bool,
    /// The song's id, to mark the one playing.
    #[serde(skip_serializing_if = "Option::is_none")]
    song: Option<String>,
    /// A `Tap`, which leads to Now Playing.
    #[serde(skip_serializing_if = "Option::is_none")]
    tap: Option<String>,
    /// Or a `Screen` to open.
    #[serde(skip_serializing_if = "Option::is_none")]
    opens: Option<String>,
}

#[derive(Serialize, Default)]
struct Section {
    #[serde(skip_serializing_if = "String::is_empty")]
    title: String,
    rows: Vec<Row>,
}

#[derive(Serialize, Default)]
struct List {
    name: String,
    title: String,
    /// The tab's symbol.
    #[serde(skip_serializing_if = "Option::is_none")]
    symbol: Option<&'static str>,
    sections: Vec<Section>,
    loading: bool,
    /// Said in place of the rows when there are none.
    empty: String,
}

#[derive(Serialize)]
struct State {
    tabs: Vec<List>,
    /// The other lists up now.
    open: Vec<List>,
    /// The song playing (as listed, and the version of it that plays).
    playing: Vec<String>,
    shuffle: bool,
    repeat: &'static str,
    /// `None`: nothing to like, or signed out.
    liked: Option<bool>,
    up_next: &'static str,
}

/// The app's side of a connected car.
#[derive(Default)]
pub(super) struct Car {
    connected: bool,
    open: Vec<Screen>,
    covers: Vec<String>,
    sent: String,
    made: Option<Instant>,
}

fn json(v: &impl Serialize) -> String {
    serde_json::to_string(v).unwrap_or_default()
}

fn cover(thumbs: &[Thumb]) -> Option<String> {
    crate::model::pick(thumbs, 120).map(|u| crate::model::sized(u, COVER_PX))
}

/// Where song `id` is in `tracks`: at `at`, or else the first of it.
fn find(tracks: &[Track], at: usize, id: &str) -> Option<usize> {
    if tracks.get(at).is_some_and(|t| t.id == id) {
        return Some(at);
    }
    tracks.iter().position(|t| t.id == id)
}

fn song_row(t: &Track, tap: &Tap) -> Row {
    Row {
        title: t.title.clone(),
        detail: t.artist_line(),
        // A downloaded song's cover is in its file, so it shows with no connection.
        cover: if crate::downloads::indexed(&t.id) { Some(format!("{}{}", crate::images::FILE_COVER, t.id)) } else { cover(&t.thumbs) },
        explicit: t.explicit,
        song: Some(t.id.clone()),
        tap: Some(json(tap)),
        ..Row::default()
    }
}

fn card_row(c: &Card) -> Row {
    let row = Row { title: c.title.clone(), detail: c.subtitle.clone(), cover: cover(&c.thumbs), round: c.round, ..Row::default() };
    match &c.target {
        Target::Song(t) => Row { explicit: t.explicit, song: Some(t.id.clone()), tap: Some(json(&Tap::Radio(t.id.clone()))), ..row },
        Target::Artist(id) => Row { tap: Some(json(&Tap::Artist(id.clone()))), ..row },
        list => Row { opens: Some(json(&Screen::List(list.clone()))), ..row },
    }
}

/// The two rows on top of a list of songs.
fn play_rows(screen: &Screen) -> Section {
    let row = |title: &str, symbol, shuffle| Row {
        title: title.to_owned(),
        symbol: Some(symbol),
        tap: Some(json(&Tap::All { screen: screen.clone(), shuffle })),
        ..Row::default()
    };
    Section { title: String::new(), rows: vec![row(crate::tr!("ui-play"), "play.fill", false), row(crate::tr!("ui-shuffle"), "shuffle", true)] }
}

/// A list of songs: Play and Shuffle, then each song `shows` lets through, by its row in `tracks`.
fn songs(screen: &Screen, tracks: &[Track], shows: impl Fn(&Track) -> bool) -> Vec<Section> {
    let rows: Vec<Row> = tracks
        .iter()
        .enumerate()
        .filter(|(_, t)| shows(t))
        .take(ROWS)
        .map(|(at, t)| song_row(t, &Tap::Row { screen: screen.clone(), at, id: t.id.clone() }))
        .collect();
    if rows.is_empty() { Vec::new() } else { vec![play_rows(screen), Section { title: String::new(), rows }] }
}

impl App {
    /// Every frame, drawn or not: does what the car asked for and tells it what changed.
    pub(super) fn sync_car(&mut self, ctx: &egui::Context) {
        let events = native::events(ctx);
        let asked = !events.is_empty();
        for e in events {
            log::debug!("car: {e:?}");
            self.car_event(e);
        }
        if !self.car.connected {
            return;
        }
        self.send_covers(ctx);
        // A tap's answer shows at once; the rest waits its turn, and is never left unsaid.
        if let Some(wait) = self.car.made.filter(|_| !asked).and_then(|t| EVERY.checked_sub(t.elapsed())) {
            ctx.request_repaint_after(wait);
            return;
        }
        self.car.made = Some(Instant::now());
        let state = json(&self.car_state());
        if state != self.car.sent {
            native::show(&state);
            self.car.sent = state;
        }
    }

    fn car_event(&mut self, e: Event) {
        match e {
            Event::Connected(on) => {
                log::info!("CarPlay {}", if on { "connected" } else { "left" });
                self.car = Car { connected: on, ..Car::default() };
                if on {
                    self.car_shown(&Screen::Home);
                    self.car_shown(&Screen::Library);
                    self.car_shown(&Screen::Downloads);
                }
            }
            Event::Shown(screen) => {
                self.car_shown(&screen);
                if !matches!(screen, Screen::Home | Screen::Library | Screen::Downloads) && !self.car.open.contains(&screen) {
                    self.car.open.push(screen);
                }
            }
            Event::Closed(screen) => self.car.open.retain(|s| *s != screen),
            Event::Tap(tap) => self.car_tap(tap),
            Event::Cover(uri) => self.car.covers.push(uri),
            Event::Shuffle => self.toggle_shuffle(),
            Event::Repeat => self.queue.repeat = self.queue.repeat.next(),
            Event::Like => {
                if let Some(id) = self.playing_id().map(str::to_owned) {
                    let like = !self.heard_liked();
                    self.apply(Action::LikeHeard { like, video_id: id, generation: self.generation });
                }
            }
        }
    }

    /// Asks for what `screen` shows, unless it's here or on its way.
    fn car_shown(&mut self, screen: &Screen) {
        match screen {
            Screen::Home if self.home_due() => {
                self.home_loading = true;
                self.home_mood = false;
                self.request_home(None);
            }
            Screen::Library if self.logged_in => {
                let wait = if self.library.is_some() { LIBRARY_AGE } else { Duration::from_secs(20) };
                if self.library_requested.elapsed() > wait {
                    self.library_requested = Instant::now();
                    self.backend.request(crate::backend::Req::Library);
                }
            }
            Screen::Downloads if self.downloads.is_none() => self.read_downloads(),
            Screen::List(Target::Album(id)) => self.visit_list(id, true),
            Screen::List(Target::Playlist(id)) => self.visit_list(id, false),
            _ => {}
        }
    }

    fn car_tap(&mut self, tap: Tap) {
        match tap {
            Tap::Row { screen: Screen::Queue, at, id } => {
                let here = |e: &super::queue::Entry| e.track.id == id;
                let at = if self.queue.entries.get(at).is_some_and(here) { Some(at) } else { self.queue.entries.iter().position(here) };
                match at {
                    Some(at) if self.queue.index == Some(at) => self.car_resume(),
                    Some(at) => self.apply(Action::QueueJump(at)),
                    None => {}
                }
            }
            Tap::Row { screen, at, id } => {
                let Some(tracks) = self.car_tracks(&screen) else { return };
                let Some(at) = find(&tracks, at, &id) else { return };
                // The song playing goes on: here a tap on it asks for Now Playing, not a pause.
                if self.playing_song().is(&id) && self.car_plays(&screen) {
                    return self.car_resume();
                }
                self.car_play(&screen, tracks, Some(at), false);
            }
            Tap::All { screen, shuffle } => match self.car_tracks(&screen) {
                Some(tracks) => self.car_play(&screen, tracks, None, shuffle),
                None => {
                    if let Screen::List(target) = screen {
                        self.apply(Action::PlayCollection(target, shuffle));
                    }
                }
            },
            Tap::Artist(id) => self.apply(Action::PlayCollection(Target::Artist(id), false)),
            Tap::Radio(id) => {
                if self.playing_song().is(&id) {
                    return self.car_resume();
                }
                if let Some(t) = self.home_song(&id) {
                    self.apply(Action::Open(Target::Song(t)));
                }
            }
        }
    }

    fn car_resume(&mut self) {
        if !self.playing() && !self.buffering {
            self.toggle();
        }
    }

    fn home_song(&self, id: &str) -> Option<Track> {
        self.home.iter().flat_map(|h| &h.shelves).find_map(|s| match &s.kind {
            ShelfKind::Songs { tracks, .. } => tracks.iter().find(|t| t.id == id).cloned(),
            ShelfKind::Cards(cards) => cards.iter().find_map(|c| match &c.target {
                Target::Song(t) if t.id == id => Some(t.clone()),
                _ => None,
            }),
        })
    }

    /// Whether the queue plays from this list.
    fn car_plays(&self, screen: &Screen) -> bool {
        !self.queue.plays_elsewhere() && self.queue_list.is_some() && self.queue_list == queue_list(screen)
    }

    fn car_tracks(&self, screen: &Screen) -> Option<Vec<Track>> {
        match screen {
            Screen::List(Target::Album(id) | Target::Playlist(id)) => self.opened(id).map(|o| o.c.tracks.clone()),
            Screen::Downloads => self.downloads.clone(),
            Screen::Kept(id) => self.kept_playlists().find(|k| k.id == id).map(|k| k.tracks.to_vec()),
            _ => None,
        }
    }

    /// Plays `tracks`, all of this list, from row `at` or from the top, as its page would.
    fn car_play(&mut self, screen: &Screen, tracks: Vec<Track>, at: Option<usize>, shuffle: bool) {
        // In someone else's jam: a song is asked of the host, a whole list can't be.
        if self.jam.guest() {
            return self.apply(match at {
                Some(at) => Action::Play(tracks, at),
                None => Action::PlayAll(tracks),
            });
        }
        self.drop_pending_play();
        let start = at.unwrap_or(0);
        if let Screen::Kept(_) = screen {
            // Its files are only looked for, which takes no time worth a wait of its own.
            let checked = crate::downloads::check_playback_queue(tracks, at, self.allows_song_versions(), self.hide_explicit);
            let Some((tracks, start)) = checked.queue else { return self.toast(crate::tr!("nav-offline-track-missing")) };
            self.queue_source = None;
            self.queue_list = queue_list(screen);
            if shuffle {
                self.play_shuffled(tracks, None);
            } else {
                self.play_offline_list(tracks, start);
            }
            return;
        }
        let mut fill = None;
        self.queue_source = None;
        if let Screen::List(target) = screen {
            self.queue_source = Some(target.clone());
            if let Target::Album(id) | Target::Playlist(id) = target
                && self.receiving(id)
            {
                fill = self.opened(id).map(|o| QueueFill { id: id.clone(), load: o.load, ran_out: false });
            }
        }
        self.queue_list = queue_list(screen);
        let tracks = self.listed(tracks);
        if shuffle {
            self.play_shuffled(tracks, fill);
        } else {
            self.play_list_filling(tracks, start, fill);
        }
    }

    fn car_state(&self) -> State {
        let [listed, plays] = self.playing_song().0;
        State {
            tabs: [Screen::Home, Screen::Library, Screen::Downloads].iter().map(|s| self.car_list(s)).collect(),
            open: self.car.open.iter().map(|s| self.car_list(s)).collect(),
            playing: listed.into_iter().chain(plays).collect(),
            shuffle: self.queue.shuffled(),
            repeat: match self.queue.repeat {
                Repeat::Off => "off",
                Repeat::All => "all",
                Repeat::One => "one",
            },
            liked: (self.logged_in && self.current().is_some()).then(|| self.heard_liked()),
            up_next: crate::tr!("ui-queue"),
        }
    }

    fn car_list(&self, screen: &Screen) -> List {
        let list = List { name: json(screen), empty: crate::tr!("nav-empty").to_owned(), ..List::default() };
        let shows = |t: &Track| !(self.hide_explicit && t.explicit);
        let failed = || if self.offline { crate::tr!("nav-offline") } else { crate::tr!("nav-load-failed") }.to_owned();
        match screen {
            Screen::Home => {
                let shelves = self.home.iter().flat_map(|h| &h.shelves);
                let sections: Vec<Section> = shelves
                    .filter(|s| !self.hidden_home.iter().any(|t| super::pages::same_home_section(t, &s.title)))
                    .map(|s| Section {
                        title: s.title.clone(),
                        rows: match &s.kind {
                            ShelfKind::Cards(cards) => cards.iter().filter(|c| !matches!(&c.target, Target::Song(t) if !shows(t))).take(SHELF).map(card_row).collect(),
                            ShelfKind::Songs { tracks, .. } => tracks.iter().filter(|t| shows(t)).take(SHELF).map(|t| song_row(t, &Tap::Radio(t.id.clone()))).collect(),
                        },
                    })
                    .filter(|s| !s.rows.is_empty())
                    .collect();
                List { title: crate::tr!("settings-home").to_owned(), symbol: Some("house.fill"), loading: self.home_loading, empty: failed(), sections, ..list }
            }
            Screen::Library => {
                let playlists = self.library.as_ref().map(|l| l.playlists.as_slice()).or(self.sidebar_cache.as_deref()).unwrap_or_default();
                let section = |title: &str, rows: Vec<Row>| Section { title: title.to_owned(), rows };
                let mut sections = Vec::new();
                if self.logged_in {
                    let own = |title: &str, symbol, id: &str| Row {
                        title: title.to_owned(),
                        symbol: Some(symbol),
                        opens: Some(json(&Screen::List(Target::Playlist(id.to_owned())))),
                        ..Row::default()
                    };
                    sections.push(section("", vec![own(crate::tr!("nav-liked-songs"), "heart.fill", LIKED_MUSIC), own(crate::tr!("nav-songs"), "music.note", LIBRARY_SONGS)]));
                    let order = pinned_first(&self.pinned, playlists, 0..playlists.len());
                    let own_row = |c: &&Card| !matches!(&c.target, Target::Playlist(id) if id == LIKED_MUSIC || id == LIBRARY_SONGS);
                    sections.push(section(crate::tr!("nav-playlists"), order.into_iter().map(|i| &playlists[i]).filter(own_row).take(ROWS).map(card_row).collect()));
                    if let Some(l) = &self.library {
                        sections.push(section(crate::tr!("nav-albums"), l.albums.iter().take(ROWS).map(card_row).collect()));
                        sections.push(section(crate::tr!("nav-artists"), l.artists.iter().take(ROWS).map(card_row).collect()));
                    }
                    sections.retain(|s| !s.rows.is_empty());
                }
                List { title: crate::tr!("nav-library").to_owned(), symbol: Some("books.vertical.fill"), empty: crate::tr!("nav-library-sign-in").to_owned(), sections, ..list }
            }
            Screen::Downloads => {
                let kept: Vec<Row> = self
                    .kept_playlists()
                    .map(|k| Row { title: k.title.to_owned(), detail: k.author.to_owned(), cover: cover(k.thumbs), opens: Some(json(&Screen::Kept(k.id.to_owned()))), ..Row::default() })
                    .collect();
                let mut sections = Vec::new();
                if !kept.is_empty() {
                    sections.push(Section { title: crate::tr!("nav-kept-playlists").to_owned(), rows: kept });
                }
                let mut all = songs(screen, self.downloads.as_deref().unwrap_or_default(), shows);
                if let Some(first) = all.first_mut() {
                    first.title = crate::tr!("nav-all-downloads").to_owned();
                }
                sections.extend(all);
                List { title: crate::tr!("settings-downloads").to_owned(), symbol: Some("arrow.down.circle.fill"), empty: crate::tr!("nav-no-downloads").to_owned(), sections, ..list }
            }
            Screen::Queue => {
                let from = self.queue.index.unwrap_or(0);
                let rows: Vec<Row> = self
                    .queue
                    .entries
                    .iter()
                    .enumerate()
                    .skip(from)
                    .take(UP_NEXT + 1)
                    .map(|(at, e)| song_row(&e.track, &Tap::Row { screen: Screen::Queue, at, id: e.track.id.clone() }))
                    .collect();
                let sections = if rows.is_empty() { Vec::new() } else { vec![Section { title: String::new(), rows }] };
                List { title: crate::tr!("ui-queue").to_owned(), sections, ..list }
            }
            Screen::List(Target::Album(id) | Target::Playlist(id)) => {
                let opened = self.opened(id);
                let own = match id.as_str() {
                    LIKED_MUSIC => Some(crate::tr!("nav-liked-songs")),
                    LIBRARY_SONGS => Some(crate::tr!("nav-songs")),
                    _ => None,
                };
                List {
                    title: own.map(str::to_owned).or(opened.map(|o| o.c.title.clone())).unwrap_or_default(),
                    sections: opened.map(|o| songs(screen, &o.c.tracks, shows)).unwrap_or_default(),
                    loading: self.lists.loading(id),
                    empty: if opened.is_some() { list.empty.clone() } else { failed() },
                    ..list
                }
            }
            Screen::List(_) => list,
            Screen::Kept(id) => {
                let (allow_song, clean) = (self.allows_song_versions(), self.hide_explicit);
                let Some(k) = self.kept_playlists().find(|k| k.id == id) else { return list };
                let sections = songs(screen, k.tracks, |t| shows(t) && crate::downloads::can_play(t, allow_song, clean));
                List { title: k.title.to_owned(), sections, empty: crate::tr!("nav-offline-track-missing").to_owned(), ..list }
            }
        }
    }

    /// Sends over the covers asked for that are in, from the same cache as the phone's.
    fn send_covers(&mut self, ctx: &egui::Context) {
        use egui::load::BytesPoll;
        let hidden = self.window_hidden;
        self.car.covers.retain(|uri| match ctx.try_load_bytes(uri) {
            Ok(BytesPoll::Pending { .. }) => true,
            Ok(BytesPoll::Ready { bytes, .. }) => {
                native::cover(uri, &bytes);
                // Kept on disk and by the car's screen. The phone's may be drawing it too.
                if hidden {
                    ctx.forget_image(uri);
                }
                false
            }
            Err(e) => {
                log::debug!("car: cover {uri}: {e}");
                native::cover(uri, &[]);
                false
            }
        });
    }
}

fn queue_list(screen: &Screen) -> Option<QueueList> {
    match screen {
        Screen::List(target) => QueueList::of(target),
        Screen::Downloads => Some(QueueList::Downloads),
        Screen::Kept(id) => Some(QueueList::Offline(id.clone())),
        _ => None,
    }
}

/// The C functions between here and ios/carplay.m.
#[cfg(target_os = "ios")]
mod native {
    use super::*;
    use std::ffi::{CStr, CString, c_char};

    unsafe extern "C" {
        fn aeri_car_show(state: *const c_char);
        fn aeri_car_cover(uri: *const c_char, bytes: *const u8, len: usize);
    }

    static EVENTS: Mutex<Vec<Event>> = Mutex::new(Vec::new());
    /// Whether there are any, so a frame with none takes no lock.
    static WAITING: AtomicBool = AtomicBool::new(false);
    /// Wakes the app for one, once it has started.
    static WAKE: OnceLock<egui::Context> = OnceLock::new();

    /// Something happened on the car's screen: an `Event` as JSON.
    ///
    /// # Safety
    /// `event` is null or a zero-ended string that lives through the call.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn aeri_car_event(event: *const c_char) {
        if event.is_null() {
            return;
        }
        // SAFETY: the caller's promise.
        let text = unsafe { CStr::from_ptr(event) }.to_string_lossy();
        match serde_json::from_str(&text) {
            Ok(e) => {
                EVENTS.lock().unwrap_or_else(|e| e.into_inner()).push(e);
                WAITING.store(true, Ordering::Release);
                if let Some(ctx) = WAKE.get() {
                    ctx.request_repaint();
                }
            }
            Err(e) => log::warn!("car: {text}: {e}"),
        }
    }

    pub fn events(ctx: &egui::Context) -> Vec<Event> {
        WAKE.get_or_init(|| ctx.clone());
        if !WAITING.swap(false, Ordering::Acquire) {
            return Vec::new();
        }
        std::mem::take(&mut *EVENTS.lock().unwrap_or_else(|e| e.into_inner()))
    }

    pub fn show(state: &str) {
        let state = CString::new(state).unwrap_or_default();
        // SAFETY: the string outlives the call, which copies it.
        unsafe { aeri_car_show(state.as_ptr()) }
    }

    /// `bytes`: the picture as it came, or none if it couldn't be loaded.
    pub fn cover(uri: &str, bytes: &[u8]) {
        let uri = CString::new(uri).unwrap_or_default();
        // SAFETY: both outlive the call, which copies them.
        unsafe { aeri_car_cover(uri.as_ptr(), bytes.as_ptr(), bytes.len()) }
    }
}

/// Only iPhones have a car's screen; elsewhere this is built for the tests.
#[cfg(not(target_os = "ios"))]
mod native {
    pub fn events(_: &egui::Context) -> Vec<super::Event> {
        Vec::new()
    }
    pub fn show(_: &str) {}
    pub fn cover(_: &str, _: &[u8]) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(id: &str, explicit: bool) -> Track {
        Track { id: id.into(), title: id.to_uppercase(), explicit, ..Track::default() }
    }

    /// Names and taps go to the other side as text and come back in its events.
    #[test]
    fn a_tap_comes_back_as_it_went() {
        let tap = Tap::Row { screen: Screen::List(Target::Playlist("PL \"1\"".into())), at: 3, id: "abc".into() };
        let event: Event = serde_json::from_str(&format!("{{\"Tap\":{}}}", json(&tap))).unwrap();
        assert!(matches!(event, Event::Tap(t) if t == tap));
        let event: Event = serde_json::from_str(&format!("{{\"Shown\":{}}}", json(&Screen::Home))).unwrap();
        assert!(matches!(event, Event::Shown(Screen::Home)));
        assert!(matches!(serde_json::from_str("\"Shuffle\"").unwrap(), Event::Shuffle));
        assert!(matches!(serde_json::from_str("{\"Connected\":true}").unwrap(), Event::Connected(true)));
    }

    /// Hidden songs leave no row, and the others keep their own row's number.
    #[test]
    fn rows_know_their_place_in_the_whole_list() {
        let tracks = [track("a", false), track("b", true), track("c", false)];
        let made = songs(&Screen::Downloads, &tracks, |t| !t.explicit);
        assert_eq!(made[0].rows.len(), 2, "Play and Shuffle");
        let taps: Vec<Tap> = made[1].rows.iter().map(|r| serde_json::from_str(r.tap.as_deref().unwrap()).unwrap()).collect();
        assert_eq!(
            taps,
            [
                Tap::Row { screen: Screen::Downloads, at: 0, id: "a".into() },
                Tap::Row { screen: Screen::Downloads, at: 2, id: "c".into() },
            ]
        );
        assert!(songs(&Screen::Downloads, &tracks[1..2], |t| !t.explicit).is_empty(), "no Play with nothing to play");
    }

    #[test]
    fn a_song_that_moved_is_found_by_its_id() {
        let tracks = [track("a", false), track("b", false), track("a", false)];
        assert_eq!(find(&tracks, 2, "a"), Some(2));
        assert_eq!(find(&tracks, 0, "b"), Some(1));
        assert_eq!(find(&tracks, 9, "a"), Some(0));
        assert_eq!(find(&tracks, 0, "z"), None);
    }

    /// Cards open their list; an artist plays, and a song starts its radio.
    #[test]
    fn a_card_opens_or_plays() {
        let card = |target| Card { title: "T".into(), subtitle: String::new(), thumbs: vec![], target, round: false, links: vec![], album: None };
        let album = card_row(&card(Target::Album("MPRE1".into())));
        assert!(album.tap.is_none());
        assert_eq!(serde_json::from_str::<Screen>(&album.opens.unwrap()).unwrap(), Screen::List(Target::Album("MPRE1".into())));
        let artist = card_row(&card(Target::Artist("UC1".into())));
        assert!(artist.opens.is_none() && artist.tap.is_some());
        let song = card_row(&card(Target::Song(track("a", true))));
        assert!(song.explicit && song.opens.is_none() && song.song.as_deref() == Some("a"));
    }
}
