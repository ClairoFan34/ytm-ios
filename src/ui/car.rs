//! CarPlay: Home, Explore, the library and the downloads as on the phone, on the car's screen:
//! shelves of covers, an album under its cover, an artist's page, the queue.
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

mod widget;
pub use widget::{WidgetOrder, installed as widgets_installed};

use super::collections::pinned_first;
use super::lists::{LIBRARY_SONGS, LIKED_MUSIC};
use super::playback::Order;
use super::queue::{QueueFill, QueueList};
use super::{Action, App, Repeat};
use super::pages::browse_label;
use crate::backend::{ArtistPage, Req};
use crate::model::{Card, Shelf, ShelfKind, Target, Thumb, Track};
use crate::ytm::MoodPage;

/// The lists are made again this often at most; a tap answers at once.
const EVERY: Duration = Duration::from_millis(400);
/// The library is asked for again when it's shown after this long.
const LIBRARY_AGE: Duration = Duration::from_secs(300);
/// The most rows in one list. The car shows fewer still, and says how many (carplay.m).
const ROWS: usize = 500;
/// The most of one shelf: as many as fit beside each other are drawn, the rest is under its title.
const SHELF: usize = 12;
/// The song rows of a shelf, as in Home's Quick picks on the phone.
const SHELF_SONGS: usize = 4;
/// Explore is asked for again when it's shown after this long.
const EXPLORE_AGE: Duration = Duration::from_secs(900);
/// A page asked for that hasn't come by then isn't coming.
const PAGE_WAIT: Duration = Duration::from_secs(20);
/// Songs shown after the one playing.
const UP_NEXT: usize = 100;
const COVER_PX: u32 = 320;
/// The large one over an album.
const TOP_PX: u32 = 544;

/// One list on the car's screen. Its JSON is its name on the other side.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
enum Screen {
    Home,
    Explore,
    Library,
    Downloads,
    Queue,
    /// An album, a playlist or an artist.
    List(Target),
    /// A Moods & genres category, by its browse params.
    Mood(String),
    /// All of the shelf with this title on that page.
    Shelf(Box<Screen>, String),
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
    /// A song on a shelf: its radio, as on the phone.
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
    /// The same from a widget, with that widget's own order if it was given one.
    Widget {
        tap: Tap,
        #[serde(default)]
        order: Option<WidgetOrder>,
    },
    /// A playlist asked for by its id, from Siri or a shortcut (ios/widget/Siri.swift).
    List {
        id: String,
        #[serde(default)]
        order: Option<WidgetOrder>,
    },
    /// A cover to send over.
    Cover(String),
    Shuffle,
    Repeat,
    Like,
    /// A widget's buttons (ios/widget).
    Toggle,
    /// Goes on with the music, and never pauses it (ios/widget/Resume.swift).
    Play,
    /// Pauses it, and never starts it (ios/widget/Siri.swift).
    Pause,
    Next,
    Previous,
    /// The app is on the phone's screen again (ios/native.m).
    Returned,
    /// There's a connection, or there's none any more (ios/native.m).
    Network(bool),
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
    /// A category's own color, 0xRRGGBB.
    #[serde(skip_serializing_if = "Option::is_none")]
    color: Option<u32>,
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
    /// How its rows are drawn; a car too old for that has them as a list.
    #[serde(skip_serializing_if = "Option::is_none")]
    look: Option<Look>,
    /// The `Screen` with all of it.
    #[serde(skip_serializing_if = "Option::is_none")]
    more: Option<String>,
    rows: Vec<Row>,
}

#[derive(Serialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
enum Look {
    /// Covers beside each other, one row of them.
    Shelf,
    /// Covers in as many rows as it takes.
    Grid,
    /// Small ones, a color and a name.
    Colors,
}

/// A list's own cover and name over its rows, with Play and Shuffle.
#[derive(Serialize)]
struct Top {
    title: String,
    detail: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    cover: Option<String>,
    play: String,
    shuffle: String,
    /// What Play and Shuffle are called.
    names: [&'static str; 2],
}

/// A button over a tab's rows.
#[derive(Serialize)]
struct Button {
    title: String,
    symbol: &'static str,
    /// The `Screen` it opens.
    opens: String,
}

#[derive(Serialize, Default)]
struct List {
    name: String,
    title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    top: Option<Top>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    buttons: Vec<Button>,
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
    show_all: &'static str,
}

/// An artist's or a category's page, kept here: the phone keeps only the one it shows.
struct Page {
    screen: Screen,
    title: String,
    detail: String,
    thumbs: Vec<Thumb>,
    /// The artist's top songs, and the playlist with all of them.
    songs: Vec<Track>,
    all_songs: Option<String>,
    shelves: Vec<Shelf>,
}

/// One shelf of a page, whichever it comes from.
struct Part<'a> {
    title: &'a str,
    holds: Holds<'a>,
}

enum Holds<'a> {
    Cards { first: &'a [Card], all: &'a [Card] },
    Songs(&'a [Track]),
}

impl<'a> Part<'a> {
    fn cards(title: &'a str, cards: &'a [Card]) -> Self {
        Part { title, holds: Holds::Cards { first: cards, all: cards } }
    }

    fn of(s: &'a Shelf) -> Self {
        match &s.kind {
            ShelfKind::Cards(cards) => Part::cards(browse_label(&s.title), cards),
            ShelfKind::Songs { tracks, .. } => Part { title: browse_label(&s.title), holds: Holds::Songs(tracks) },
        }
    }
}

/// The app's side of a connected car.
#[derive(Default)]
pub(super) struct Car {
    connected: bool,
    open: Vec<Screen>,
    /// The pages of those open that the app itself doesn't keep.
    pages: Vec<Page>,
    asked: Vec<(Screen, Instant)>,
    covers: Vec<String>,
    sent: String,
    made: Option<Instant>,
    /// The home screen's widgets, there without a car too.
    widget: widget::Widget,
}

fn json(v: &impl Serialize) -> String {
    serde_json::to_string(v).unwrap_or_default()
}

fn cover(thumbs: &[Thumb]) -> Option<String> {
    crate::model::pick(thumbs, 120).map(|u| crate::model::sized(&u, COVER_PX))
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
        list => Row { opens: Some(json(&Screen::List(list.clone()))), ..row },
    }
}

/// Play and Shuffle for all of `screen`, under its name and cover.
fn top(screen: &Screen, title: &str, detail: &str, thumbs: &[Thumb]) -> Top {
    let all = |shuffle| json(&Tap::All { screen: screen.clone(), shuffle });
    Top {
        title: title.to_owned(),
        detail: detail.to_owned(),
        cover: crate::model::pick(thumbs, 120).map(|u| crate::model::sized(&u, TOP_PX)),
        play: all(false),
        shuffle: all(true),
        names: [crate::tr!("ui-play"), crate::tr!("ui-shuffle")],
    }
}

/// Each song `shows` lets through, by its row in `tracks`.
fn songs(screen: &Screen, tracks: &[Track], shows: impl Fn(&Track) -> bool) -> Vec<Section> {
    let rows: Vec<Row> = tracks
        .iter()
        .enumerate()
        .filter(|(_, t)| shows(t))
        .take(ROWS)
        .map(|(at, t)| song_row(t, &Tap::Row { screen: screen.clone(), at, id: t.id.clone() }))
        .collect();
    if rows.is_empty() { Vec::new() } else { vec![Section { rows, ..Section::default() }] }
}

/// `part` on its page `on`: what's first of it, and where the rest is. `whole`: all of it.
fn part_section(on: &Screen, part: &Part, whole: bool, shows: impl Fn(&Track) -> bool) -> Section {
    let (rows, look, fit): (Vec<Row>, _, _) = match &part.holds {
        Holds::Cards { first, all } => {
            let cards = if whole { all } else { first };
            let rows = cards.iter().filter(|c| !matches!(&c.target, Target::Song(t) if !shows(t))).take(if whole { ROWS } else { SHELF });
            (rows.map(card_row).collect(), Some(if whole { Look::Grid } else { Look::Shelf }), 0)
        }
        Holds::Songs(tracks) => {
            let rows = tracks.iter().filter(|t| shows(t)).take(if whole { ROWS } else { SHELF_SONGS + 1 });
            (rows.map(|t| song_row(t, &Tap::Radio(t.id.clone()))).collect(), None, SHELF_SONGS)
        }
    };
    if whole {
        return Section { rows, look, ..Section::default() };
    }
    let more = (rows.len() > fit).then(|| json(&Screen::Shelf(Box::new(on.clone()), part.title.to_owned())));
    let keep = if fit == 0 { rows.len() } else { fit };
    Section { title: part.title.to_owned(), look, more, rows: rows.into_iter().take(keep).collect() }
}

impl App {
    /// Every frame, drawn or not: does what the car asked for and tells it what changed.
    pub(super) fn sync_car(&mut self, ctx: &egui::Context) {
        let events = native::events(ctx);
        let did = events.len();
        let asked = did > 0;
        for e in events {
            log::debug!("car: {e:?}");
            if matches!(e, Event::Returned | Event::Connected(true)) {
                self.came_back(ctx.input(|i| i.time));
                self.link_awake();
            }
            if let Event::Network(on) = e {
                self.offline_mode.network(on, ctx.input(|i| i.time));
                self.link_awake();
            }
            self.car_event(e);
        }
        self.sync_widget(ctx, did);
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
                self.car = Car { connected: on, widget: std::mem::take(&mut self.car.widget), ..Car::default() };
                if on {
                    self.car_shown(&Screen::Home);
                    self.car_shown(&Screen::Explore);
                    self.car_shown(&Screen::Library);
                    self.car_shown(&Screen::Downloads);
                }
            }
            // `sync_car` has caught up.
            Event::Returned | Event::Network(_) => {}
            Event::Shown(screen) => {
                self.car_shown(&screen);
                if !matches!(screen, Screen::Home | Screen::Explore | Screen::Library | Screen::Downloads) && !self.car.open.contains(&screen) {
                    self.car.open.push(screen);
                }
            }
            Event::Closed(screen) => {
                self.car.open.retain(|s| *s != screen);
                // A page stays while a shelf of it is open.
                let open = &self.car.open;
                let used = |p: &Screen| open.iter().any(|s| s == p || matches!(s, Screen::Shelf(on, _) if **on == *p));
                self.car.pages.retain(|p| used(&p.screen));
                self.car.asked.retain(|(s, _)| *s == Screen::Explore || used(s));
            }
            Event::Tap(tap) => self.car_tap(tap),
            Event::Widget { tap: Tap::All { screen, .. }, order } => self.car_play_all(screen, order.unwrap_or(self.widget_order).order()),
            Event::Widget { tap, .. } => self.car_tap(tap),
            // Liked Music is an account's: signed out there's nothing to load.
            Event::List { id, .. } if id == LIKED_MUSIC && !self.logged_in => {}
            Event::List { id, order } => {
                let screen = self.widget_screen(&id);
                self.car_play_all(screen, order.unwrap_or(self.widget_order).order());
            }
            Event::Cover(uri) => self.car.covers.push(uri),
            Event::Shuffle => self.toggle_shuffle(),
            Event::Toggle => self.toggle(),
            // Buffering, it's on its way: a second start would begin the song again.
            Event::Play if self.playing() || self.buffering => {}
            Event::Play => self.toggle(),
            Event::Pause if self.playing() => self.toggle(),
            // The song starting, or the list still on its way, doesn't play either.
            Event::Pause => {
                self.drop_pending_play();
                self.audio.send(crate::audio::AudioCmd::Pause);
            }
            Event::Next => self.next(),
            Event::Previous => {
                self.prev();
                // After a start by the button, last session's song waits for Play: this one plays too.
                if self.resume_at.is_some() {
                    self.toggle();
                }
            }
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
            Screen::Explore if self.explore.is_none() || self.car_asked(screen).is_none_or(|t| t.elapsed() > EXPLORE_AGE) => {
                self.car_ask(screen, Req::Explore(self.preferred_artist_ids(), None));
            }
            Screen::List(Target::Artist(id)) if self.car_page(screen).is_none() => self.car_ask(screen, Req::Artist(id.clone())),
            Screen::Mood(params) if self.car_page(screen).is_none() => self.car_ask(screen, Req::Mood(params.clone())),
            Screen::Downloads if self.downloads.is_none() => self.read_downloads(),
            Screen::List(Target::Album(id)) => self.visit_list(id, true),
            Screen::List(Target::Playlist(id)) => self.visit_list(id, false),
            _ => {}
        }
    }

    fn car_asked(&self, screen: &Screen) -> Option<Instant> {
        self.car.asked.iter().find(|(s, _)| s == screen).map(|(_, t)| *t)
    }

    /// Asks for a page, unless it's on its way.
    fn car_ask(&mut self, screen: &Screen, req: Req) {
        if self.car_asked(screen).is_some_and(|t| t.elapsed() < PAGE_WAIT) {
            return;
        }
        self.car.asked.retain(|(s, _)| s != screen);
        self.car.asked.push((screen.clone(), Instant::now()));
        self.backend.request(req);
    }

    fn car_waits(&self, screen: &Screen) -> bool {
        self.car_asked(screen).is_some_and(|t| t.elapsed() < PAGE_WAIT)
    }

    fn car_page(&self, screen: &Screen) -> Option<&Page> {
        self.car.pages.iter().find(|p| p.screen == *screen)
    }

    /// An artist's page came, for the phone or the car.
    pub(super) fn car_artist(&mut self, a: &ArtistPage) {
        let cards = |title: &str, cards: &[Card]| Shelf {
            title: title.to_owned(),
            strapline: None,
            strap_thumb: None,
            own: false,
            speed_dial: false,
            more: None,
            not_interested: Default::default(),
            kind: ShelfKind::Cards(cards.to_vec()),
        };
        let mut shelves: Vec<Shelf> =
            a.releases.iter().map(|s| cards(if s.title.is_empty() { crate::tr!("nav-albums-singles") } else { &s.title }, &s.cards)).collect();
        // As on the phone: videos stand in for songs where there are none.
        if a.top.is_empty() {
            shelves.push(cards(crate::tr!("nav-videos"), &a.videos));
        }
        shelves.push(cards(crate::tr!("nav-from-library"), &a.library));
        shelves.push(cards(crate::tr!("nav-featured-on"), &a.playlists));
        shelves.push(cards(crate::tr!("nav-similar-artists"), &a.similar));
        let detail = a.subscribers.map(|s| crate::tr!("status-subscribers", count = s, shown = crate::i18n::count(s)));
        self.car_came(Page {
            screen: Screen::List(Target::Artist(a.id.clone())),
            title: a.name.clone(),
            detail: detail.unwrap_or_default(),
            thumbs: a.banner.clone(),
            songs: a.top.clone(),
            all_songs: a.top_playlist.clone(),
            shelves,
        });
    }

    /// A Moods & genres category came.
    pub(super) fn car_mood(&mut self, m: &MoodPage) {
        self.car_came(Page {
            screen: Screen::Mood(m.params.clone()),
            title: browse_label(&m.title).to_owned(),
            detail: String::new(),
            thumbs: Vec::new(),
            songs: Vec::new(),
            all_songs: None,
            shelves: m.shelves.clone(),
        });
    }

    fn car_came(&mut self, page: Page) {
        if self.car.open.contains(&page.screen) {
            self.car.pages.retain(|p| p.screen != page.screen);
            self.car.pages.push(page);
        }
    }

    /// Plays all of this list, once it's here.
    fn car_play_all(&mut self, screen: Screen, order: Order) {
        match self.car_tracks(&screen) {
            Some(tracks) => self.car_play(&screen, tracks, None, order),
            None => {
                if let Screen::List(target) = screen {
                    self.play_collection(target, order);
                }
            }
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
                self.car_play(&screen, tracks, Some(at), Order::Usual);
            }
            Tap::All { screen, shuffle } => self.car_play_all(screen, shuffle.into()),
            Tap::Radio(id) => {
                if self.playing_song().is(&id) {
                    return self.car_resume();
                }
                if let Some(t) = self.shelf_song(&id) {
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

    /// Song `id` from whichever shelf it was tapped on.
    fn shelf_song(&self, id: &str) -> Option<Track> {
        let in_cards = |cards: &[Card]| {
            cards.iter().find_map(|c| match &c.target {
                Target::Song(t) if t.id == id => Some(t.clone()),
                _ => None,
            })
        };
        let shelves = self.home.iter().flat_map(|h| &h.shelves).chain(self.car.pages.iter().flat_map(|p| &p.shelves));
        shelves
            .into_iter()
            .find_map(|s| match &s.kind {
                ShelfKind::Songs { tracks, .. } => tracks.iter().find(|t| t.id == id).cloned(),
                ShelfKind::Cards(cards) => in_cards(cards),
            })
            .or_else(|| {
                let e = self.explore.as_ref()?;
                e.top.iter().find(|t| t.id == id).cloned().or_else(|| [&e.new_albums, &e.new_all, &e.charts].into_iter().find_map(|c| in_cards(c)))
            })
    }

    /// The shelves of a page, as the phone's page has them.
    fn car_parts(&self, screen: &Screen) -> Vec<Part<'_>> {
        match screen {
            Screen::Home => {
                let shelves = self.home.iter().flat_map(|h| &h.shelves);
                shelves.filter(|s| !self.hidden_home.iter().any(|t| super::pages::same_home_section(t, &s.title))).map(Part::of).collect()
            }
            Screen::Explore => {
                let Some(e) = &self.explore else { return Vec::new() };
                let new = if self.logged_in { crate::tr!("nav-new-releases-for-you") } else { crate::tr!("nav-new-releases") };
                let all = if e.new_all.len() > e.new_albums.len() { &e.new_all } else { &e.new_albums };
                vec![
                    Part { title: new, holds: Holds::Cards { first: &e.new_albums, all } },
                    Part { title: crate::tr!("nav-top-songs"), holds: Holds::Songs(&e.top) },
                    Part::cards(crate::tr!("nav-charts"), &e.charts),
                ]
            }
            Screen::Library if self.logged_in => {
                let mut parts = Vec::new();
                if let Some(l) = &self.library {
                    parts.push(Part::cards(crate::tr!("nav-albums"), &l.albums));
                    parts.push(Part::cards(crate::tr!("nav-artists"), &l.artists));
                }
                parts
            }
            page => self.car_page(page).iter().flat_map(|p| &p.shelves).map(Part::of).collect(),
        }
    }

    /// The library's playlists, pinned ones first, and the ones kept downloaded.
    fn car_playlists(&self) -> Vec<Row> {
        let playlists = self.library.as_ref().map(|l| l.playlists.as_slice()).or(self.sidebar_cache.as_deref()).unwrap_or_default();
        let own_row = |c: &&Card| !matches!(&c.target, Target::Playlist(id) if id == LIKED_MUSIC || id == LIBRARY_SONGS);
        pinned_first(&self.pinned, playlists, 0..playlists.len()).into_iter().map(|i| &playlists[i]).filter(own_row).take(ROWS).map(card_row).collect()
    }

    fn car_kept(&self) -> Vec<Row> {
        self.kept_playlists()
            .map(|k| Row { title: k.title.to_owned(), detail: k.author.to_owned(), cover: cover(k.thumbs), opens: Some(json(&Screen::Kept(k.id.to_owned()))), ..Row::default() })
            .collect()
    }

    /// Whether the queue plays from this list.
    fn car_plays(&self, screen: &Screen) -> bool {
        !self.queue.plays_elsewhere() && self.queue_list.is_some() && self.queue_list == queue_list(screen)
    }

    fn car_tracks(&self, screen: &Screen) -> Option<Vec<Track>> {
        match screen {
            Screen::List(Target::Album(id) | Target::Playlist(id)) => self.opened(id).map(|o| o.c.tracks.clone()),
            Screen::List(Target::Artist(_)) => self.car_page(screen).filter(|p| !p.songs.is_empty()).map(|p| p.songs.clone()),
            Screen::Downloads => self.downloads.clone(),
            Screen::Kept(id) => self.kept_playlists().find(|k| k.id == id).map(|k| k.tracks.to_vec()),
            _ => None,
        }
    }

    /// Plays `tracks`, all of this list, from row `at` or from the top, as its page would.
    fn car_play(&mut self, screen: &Screen, tracks: Vec<Track>, at: Option<usize>, order: Order) {
        // In someone else's jam: a song is asked of the host, a whole list can't be.
        if self.jam.guest() {
            return self.apply(match at {
                Some(at) => Action::Play(tracks, at),
                None => Action::PlayAll(tracks),
            });
        }
        self.drop_pending_play();
        if let Screen::Kept(_) = screen {
            // Its files are only looked for, which takes no time worth a wait of its own.
            let checked = crate::downloads::check_playback_queue(tracks, at, self.allows_song_versions(), self.hide_explicit);
            let Some((tracks, start)) = checked.queue else { return self.toast(crate::tr!("nav-offline-track-missing")) };
            self.queue_source = None;
            self.queue_list = queue_list(screen);
            return self.play_kept_ordered(tracks, start, order);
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
        match at {
            Some(at) => self.play_list_filling(tracks, at, fill),
            None => self.play_ordered(tracks, fill, order),
        }
    }

    fn car_state(&self) -> State {
        let [listed, plays] = self.playing_song().0;
        State {
            tabs: [Screen::Home, Screen::Explore, Screen::Library, Screen::Downloads].iter().map(|s| self.car_list(s)).collect(),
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
            show_all: crate::tr!("nav-show-all"),
        }
    }

    fn car_list(&self, screen: &Screen) -> List {
        let list = List { name: json(screen), empty: crate::tr!("nav-empty").to_owned(), ..List::default() };
        let shows = |t: &Track| !(self.hide_explicit && t.explicit);
        let failed = || if self.offline { crate::tr!("nav-offline") } else { crate::tr!("nav-load-failed") }.to_owned();
        let parts = || self.car_parts(screen).iter().map(|p| part_section(screen, p, false, shows)).filter(|s| !s.rows.is_empty()).collect::<Vec<_>>();
        // One whose rows are made already.
        let shelf = |title: &str, rows: Vec<Row>| {
            let more = Some(json(&Screen::Shelf(Box::new(screen.clone()), title.to_owned())));
            Section { title: title.to_owned(), look: Some(Look::Shelf), more, rows: rows.into_iter().take(SHELF).collect() }
        };
        match screen {
            Screen::Home => List { title: crate::tr!("settings-home").to_owned(), symbol: Some("house.fill"), loading: self.home_loading, empty: failed(), sections: parts(), ..list },
            Screen::Explore => {
                let mut sections = parts();
                for g in self.explore.iter().flat_map(|e| &e.moods) {
                    let mood = |m: &crate::ytm::Mood| Row {
                        title: browse_label(&m.title).to_owned(),
                        color: Some(m.color & 0xff_ffff),
                        opens: Some(json(&Screen::Mood(m.params.clone()))),
                        ..Row::default()
                    };
                    sections.push(Section { title: browse_label(&g.title).to_owned(), look: Some(Look::Colors), rows: g.moods.iter().map(mood).collect(), more: None });
                }
                let loading = self.explore.is_none() && self.car_waits(screen);
                List { title: crate::tr!("nav-explore").to_owned(), symbol: Some("safari.fill"), loading, empty: failed(), sections, ..list }
            }
            Screen::Library => {
                let mut buttons = Vec::new();
                let mut sections = Vec::new();
                if self.logged_in {
                    let own = |title: &str, symbol, id: &str| Button {
                        title: title.to_owned(),
                        symbol,
                        opens: json(&Screen::List(Target::Playlist(id.to_owned()))),
                    };
                    buttons = vec![own(crate::tr!("nav-liked-songs"), "heart.fill", LIKED_MUSIC), own(crate::tr!("nav-songs"), "music.note", LIBRARY_SONGS)];
                    sections.push(shelf(crate::tr!("nav-playlists"), self.car_playlists()));
                    sections.extend(parts());
                    sections.retain(|s| !s.rows.is_empty());
                }
                List { title: crate::tr!("nav-library").to_owned(), symbol: Some("books.vertical.fill"), empty: crate::tr!("nav-library-sign-in").to_owned(), buttons, sections, ..list }
            }
            Screen::Downloads => {
                let mut sections = Vec::new();
                let kept = self.car_kept();
                if !kept.is_empty() {
                    sections.push(shelf(crate::tr!("nav-kept-playlists"), kept));
                }
                let mut all = songs(screen, self.downloads.as_deref().unwrap_or_default(), shows);
                if let Some(first) = all.first_mut() {
                    first.title = crate::tr!("nav-all-downloads").to_owned();
                    let row = |name: &str, symbol, shuffle| Row {
                        title: name.to_owned(),
                        symbol: Some(symbol),
                        tap: Some(json(&Tap::All { screen: screen.clone(), shuffle })),
                        ..Row::default()
                    };
                    first.rows.splice(0..0, [row(crate::tr!("ui-play"), "play.fill", false), row(crate::tr!("ui-shuffle"), "shuffle", true)]);
                }
                sections.extend(all);
                List { title: crate::tr!("settings-downloads").to_owned(), symbol: Some("arrow.down.circle.fill"), empty: crate::tr!("nav-no-downloads").to_owned(), sections, ..list }
            }
            Screen::Shelf(on, title) => {
                let whole = |rows| vec![Section { rows, look: Some(Look::Grid), ..Section::default() }];
                let sections = match **on {
                    Screen::Library if title == crate::tr!("nav-playlists") => whole(self.car_playlists()),
                    Screen::Downloads => whole(self.car_kept()),
                    _ => self.car_parts(on).iter().find(|p| p.title == title).map(|p| vec![part_section(on, p, true, shows)]).unwrap_or_default(),
                };
                List { title: title.clone(), sections, ..list }
            }
            Screen::Mood(_) => {
                let page = self.car_page(screen);
                List { title: page.map(|p| p.title.clone()).unwrap_or_default(), sections: parts(), loading: page.is_none() && self.car_waits(screen), empty: failed(), ..list }
            }
            Screen::List(Target::Artist(_)) => {
                let Some(p) = self.car_page(screen) else { return List { loading: self.car_waits(screen), empty: failed(), ..list } };
                let mut sections = songs(screen, &p.songs, shows);
                if let Some(first) = sections.first_mut() {
                    first.title = crate::tr!("nav-top-songs").to_owned();
                    first.rows.truncate(SHELF_SONGS + 1);
                    first.more = p.all_songs.as_ref().map(|id| json(&Screen::List(Target::Playlist(id.clone()))));
                }
                sections.extend(parts());
                List { title: p.title.clone(), top: Some(top(screen, &p.title, &p.detail, &p.thumbs)), sections, ..list }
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
                let sections = if rows.is_empty() { Vec::new() } else { vec![Section { rows, ..Section::default() }] };
                List { title: crate::tr!("ui-queue").to_owned(), sections, ..list }
            }
            Screen::List(Target::Album(id) | Target::Playlist(id)) => {
                let opened = self.opened(id);
                let own = match id.as_str() {
                    LIKED_MUSIC => Some(crate::tr!("nav-liked-songs")),
                    LIBRARY_SONGS => Some(crate::tr!("nav-songs")),
                    _ => None,
                };
                let title = own.map(str::to_owned).or(opened.map(|o| o.c.title.clone())).unwrap_or_default();
                let mut sections = opened.map(|o| songs(screen, &o.c.tracks, shows)).unwrap_or_default();
                // Under an album's songs, whose it is: on the phone their name opens their page.
                if let Some(o) = opened.filter(|o| o.c.is_album && !sections.is_empty()) {
                    let artist = |a: &crate::model::Link| {
                        let opens = Some(json(&Screen::List(Target::Artist(a.id.clone()?))));
                        Some(Row { title: a.name.clone(), symbol: Some("person.fill"), opens, ..Row::default() })
                    };
                    let rows: Vec<Row> = o.c.artists.iter().filter_map(artist).collect();
                    if !rows.is_empty() {
                        sections.push(Section { title: crate::tr!("nav-artists").to_owned(), rows, ..Section::default() });
                    }
                }
                List {
                    top: opened.filter(|_| !sections.is_empty()).map(|o| top(screen, &title, &o.c.subtitle, &o.c.thumbs)),
                    title,
                    sections,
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
                let top = (!sections.is_empty()).then(|| top(screen, k.title, k.author, k.thumbs));
                List { title: k.title.to_owned(), top, sections, empty: crate::tr!("nav-offline-track-missing").to_owned(), ..list }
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
        let taps: Vec<Tap> = made[0].rows.iter().map(|r| serde_json::from_str(r.tap.as_deref().unwrap()).unwrap()).collect();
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

    /// A shelf shows the first of it and its title opens the rest, by a name that comes back.
    #[test]
    fn a_shelf_opens_whole() {
        let tracks: Vec<Track> = (0..9).map(|i| track(&format!("s{i}"), i == 1)).collect();
        let part = Part { title: "Quick picks", holds: Holds::Songs(&tracks) };
        let some = part_section(&Screen::Home, &part, false, |t| !t.explicit);
        assert_eq!(some.rows.len(), SHELF_SONGS);
        assert_eq!(some.rows[1].song.as_deref(), Some("s2"));
        let all: Screen = serde_json::from_str(&some.more.unwrap()).unwrap();
        assert_eq!(all, Screen::Shelf(Box::new(Screen::Home), "Quick picks".into()));
        assert_eq!(part_section(&Screen::Home, &part, true, |t| !t.explicit).rows.len(), 8);
        let few = Part { title: "Quick picks", holds: Holds::Songs(&tracks[..3]) };
        assert!(part_section(&Screen::Home, &few, false, |_| true).more.is_none(), "nothing more to show");
    }

    /// Cards open their page, and a song starts its radio.
    #[test]
    fn a_card_opens_or_plays() {
        let card = |target| Card { title: "T".into(), subtitle: String::new(), thumbs: vec![], target, round: false, links: vec![], album: None };
        let album = card_row(&card(Target::Album("MPRE1".into())));
        assert!(album.tap.is_none());
        assert_eq!(serde_json::from_str::<Screen>(&album.opens.unwrap()).unwrap(), Screen::List(Target::Album("MPRE1".into())));
        let artist = card_row(&card(Target::Artist("UC1".into())));
        assert_eq!(serde_json::from_str::<Screen>(&artist.opens.unwrap()).unwrap(), Screen::List(Target::Artist("UC1".into())));
        let song = card_row(&card(Target::Song(track("a", true))));
        assert!(song.explicit && song.opens.is_none() && song.song.as_deref() == Some("a"));
    }
}
