//! Offline mode, on an iPhone: only the songs on the phone, in the list and in what plays
//! next. A switch turns it on (Library › Downloads, Settings › Downloads), and it comes on
//! by itself while there's no signal, going off again when that's back unless it was
//! switched on by hand.
//!
//! Two things say the signal's gone: the system (`Event::Network`, from ios/native.m), and
//! YouTube Music not being reached though there's a connection, as in a dead spot where the
//! bars still show. It's back once YouTube Music answers (`Req::Reachable`).
//!
//! While it's on, Library › Downloads stands in for every page of the account's.

use std::cell::RefCell;
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::Ui;

use super::hidden::Hidden;
use super::{App, LibTab, ONLINE_WAIT_FIRST, ONLINE_WAIT_MOST, Page, pages};
use crate::backend::Req;
use crate::model::Track;

/// How long the signal is gone before the app goes by it (seconds): a tunnel's start, or
/// Wi-Fi handing over to mobile data, isn't yet.
const GONE_AFTER: f64 = 3.0;

/// How long an answer is waited for before asking again: past `ytmapi::reachable`'s own limit.
const ANSWER_WAIT: f64 = 30.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Signal {
    Here,
    /// Something says it's gone: settled at this time.
    Doubted(f64),
    /// YouTube Music was asked for once more, and is again at this time without an answer.
    Asking(f64),
    /// Gone, and asked for again at this time, then after twice this long.
    Gone { next: f64, wait: f64 },
}

pub(super) struct OfflineMode {
    /// Switched on by hand: stays on with a signal, and the next time the app starts.
    pub by_hand: bool,
    signal: Signal,
    /// The system says there's a connection.
    connected: bool,
    /// Switched off by hand while there's no signal: off until it has been back.
    refused: bool,
    /// Whether it was on last frame, and nothing's been touched since it came on.
    was: bool,
    untouched: bool,
    /// Songs of the queue it passes over, as last looked: for what's drawn every frame.
    passed: RefCell<Option<(Instant, Arc<Hidden>)>>,
}

/// What changed by itself.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Turn {
    Gone,
    Back,
}

/// What to do now.
#[derive(Debug, Default, PartialEq)]
struct Due {
    /// Ask whether YouTube Music can be reached.
    ask: bool,
    turn: Option<Turn>,
    /// Seconds until there's something to do again.
    wait: Option<f64>,
}

impl OfflineMode {
    pub fn new(by_hand: bool) -> Self {
        Self { by_hand, signal: Signal::Here, connected: true, refused: false, was: false, untouched: false, passed: RefCell::default() }
    }

    pub fn on(&self) -> bool {
        self.by_hand || (self.gone() && !self.refused)
    }

    fn gone(&self) -> bool {
        matches!(self.signal, Signal::Gone { .. })
    }

    /// The switch.
    fn set(&mut self, on: bool) {
        self.by_hand = on;
        self.refused = !on && self.gone();
    }

    /// The system's word on the connection.
    pub fn network(&mut self, connected: bool, now: f64) {
        self.connected = connected;
        self.signal = match (connected, self.signal) {
            (false, s @ Signal::Gone { .. }) => s,
            (false, _) => Signal::Doubted(now + GONE_AFTER),
            // It hands out an address before anything answers: asked for first.
            (true, Signal::Gone { .. }) => Signal::Gone { next: now, wait: ONLINE_WAIT_FIRST / 2.0 },
            (true, _) => Signal::Here,
        };
    }

    /// The app is on screen again, maybe after sleeping through a change.
    pub fn came_back(&mut self, now: f64) {
        if let Signal::Gone { next, wait } = &mut self.signal {
            (*next, *wait) = (now, ONLINE_WAIT_FIRST / 2.0);
        }
    }

    /// Something asked of YouTube Music didn't get through.
    pub fn unreached(&mut self, now: f64) {
        if supported() && self.signal == Signal::Here {
            self.signal = Signal::Doubted(now + GONE_AFTER);
        }
    }

    /// `Req::Reachable`'s answer, whoever asked.
    fn answered(&mut self, reached: bool, now: f64) -> Option<Turn> {
        if !reached {
            return match self.signal {
                Signal::Here => {
                    self.unreached(now);
                    None
                }
                Signal::Asking(_) => self.lose(now),
                _ => None,
            };
        }
        // One from before the connection went says nothing of now.
        if !self.connected {
            return None;
        }
        let turned = self.gone() && !self.by_hand && !self.refused;
        (self.signal, self.refused) = (Signal::Here, false);
        turned.then_some(Turn::Back)
    }

    fn lose(&mut self, now: f64) -> Option<Turn> {
        self.signal = Signal::Gone { next: now + ONLINE_WAIT_FIRST, wait: ONLINE_WAIT_FIRST };
        (!self.by_hand).then_some(Turn::Gone)
    }

    fn due(&mut self, now: f64) -> Due {
        let wait = |at: f64| Due { wait: Some(at - now), ..Due::default() };
        match self.signal {
            Signal::Here => Due::default(),
            Signal::Doubted(at) | Signal::Asking(at) if at > now => wait(at),
            // No connection at all: there's nothing to ask.
            Signal::Doubted(_) | Signal::Asking(_) if !self.connected => Due { turn: self.lose(now), ..Due::default() },
            Signal::Doubted(_) | Signal::Asking(_) => {
                self.signal = Signal::Asking(now + ANSWER_WAIT);
                Due { ask: true, ..wait(now + ANSWER_WAIT) }
            }
            // The system says when there's one again.
            Signal::Gone { .. } if !self.connected => Due::default(),
            Signal::Gone { next, .. } if next > now => wait(next),
            Signal::Gone { wait: last, .. } => {
                let next = (last * 2.0).min(ONLINE_WAIT_MOST);
                self.signal = Signal::Gone { next: now + next, wait: next };
                Due { ask: true, ..wait(now + next) }
            }
        }
    }
}

/// An iPhone or iPad. A desktop says a page can't load, and offers its downloads there.
pub(super) fn supported() -> bool {
    cfg!(target_os = "ios")
}

const DOWNLOADS: Page = Page::Library(LibTab::Downloads);
/// Songs kept since they last played, which play offline too.
const CACHED: Page = Page::Library(LibTab::Cached);

impl App {
    /// Every frame, drawn or not, after what was tapped is done.
    pub(super) fn sync_offline_mode(&mut self, ctx: &egui::Context, now: f64) {
        if !supported() {
            return;
        }
        self.dev_signal(ctx, now);
        let due = self.offline_mode.due(now);
        if due.ask {
            self.backend.request(Req::Reachable);
        }
        if let Some(wait) = due.wait {
            ctx.request_repaint_after(Duration::from_secs_f64(wait.max(0.05)));
        }
        self.signal_turned(due.turn);
        self.offline_page(ctx);
    }

    /// `Req::Reachable`'s answer.
    pub(super) fn signal_answered(&mut self, reached: bool, now: f64) {
        if supported() {
            let turn = self.offline_mode.answered(reached, now);
            self.signal_turned(turn);
        }
    }

    fn signal_turned(&mut self, turn: Option<Turn>) {
        let Some(turn) = turn else { return };
        log::info!("offline mode: signal {turn:?}");
        match turn {
            Turn::Gone => self.toast(crate::tr!("offline-mode-lost")),
            Turn::Back => {
                self.toast(crate::tr!("offline-mode-back"));
                self.offline_mode_off();
            }
        }
    }

    /// Autoplay goes on where it was held. Not once the music has run out: it wouldn't
    /// start again by itself, minutes later.
    fn offline_mode_off(&mut self) {
        if self.playing() && !self.ended {
            self.top_up();
            self.prefetch_next();
        }
    }

    /// While it's on, Library › Downloads is the page: any other one gives way to it. The
    /// one it came on over comes back with the signal, unless something's been done since;
    /// then it's a Back away.
    fn offline_page(&mut self, ctx: &egui::Context) {
        let on = self.offline_mode.on();
        let was = std::mem::replace(&mut self.offline_mode.was, on);
        if ctx.input(|i| i.pointer.any_pressed()) {
            self.offline_mode.untouched = false;
        }
        if !on {
            if was && std::mem::take(&mut self.offline_mode.untouched)
                && self.page == DOWNLOADS
                && let Some(p) = self.back.pop()
            {
                self.page = p;
                self.page_loaded();
            }
            return;
        }
        // Listening together goes on until it's left.
        // A phone's Settings is a page, and where offline mode is switched.
        if self.page == DOWNLOADS || self.page == CACHED || self.page == Page::Settings || (self.page == Page::Jam && self.jam.active()) {
            return;
        }
        let page = std::mem::replace(&mut self.page, DOWNLOADS);
        if self.back.last() == Some(&DOWNLOADS) {
            // Gone to from there: as if it never was.
            self.back.pop();
        } else {
            // Back to it: still there once offline mode's off.
            if self.forward.last() == Some(&DOWNLOADS) {
                self.forward.pop();
            }
            self.back.push(page);
        }
        if was {
            self.toast(if self.offline_mode.by_hand { crate::tr!("offline-mode-only") } else { crate::tr!("offline-mode-lost") });
        } else {
            self.offline_mode.untouched = true;
        }
        self.page_loaded();
    }

    /// The queue's songs that Next and the end of a song go past: the hidden ones and, in
    /// offline mode, those not on the phone.
    pub(super) fn passed_over(&self) -> Arc<Hidden> {
        if !self.offline_mode.on() {
            return Arc::clone(&self.hiding);
        }
        let mut all = Hidden::clone(&self.hiding);
        all.songs.extend(self.queue.entries.iter().map(|e| &e.track).filter(|t| !self.plays_offline(t)).map(|t| t.id.clone()));
        let all = Arc::new(all);
        *self.offline_mode.passed.borrow_mut() = Some((Instant::now(), all.clone()));
        all
    }

    /// [`Self::passed_over`] as it was up to a second ago, to draw by.
    pub(super) fn passed_over_lately(&self) -> Arc<Hidden> {
        if self.offline_mode.on()
            && let Some((at, all)) = &*self.offline_mode.passed.borrow()
            && at.elapsed() < Duration::from_secs(1)
        {
            return all.clone();
        }
        self.passed_over()
    }

    /// Downloaded, or kept whole since it last played.
    fn plays_offline(&self, t: &Track) -> bool {
        crate::downloads::can_play(t, self.play_songs, self.hide_explicit) || crate::audio_cache::kept(self.backend.data_dir(), &t.id)
    }

    /// Dev hook: YTM_NO_SIGNAL=<secs>[,<secs>…] takes the signal away and gives it back at
    /// those times, as the system would say it. The connection itself stays.
    fn dev_signal(&mut self, ctx: &egui::Context, now: f64) {
        let Some(v) = super::dev_var("YTM_NO_SIGNAL") else { return };
        let times: Vec<f64> = v.split(',').filter_map(|t| t.parse().ok()).collect();
        let id = egui::Id::unique("dev-no-signal");
        let done: usize = ctx.data(|d| d.get_temp(id)).unwrap_or(0);
        let Some(&t) = times.get(done) else { return };
        if now >= t {
            ctx.data_mut(|d| d.insert_temp(id, done + 1));
            self.offline_mode.network(done % 2 == 1, now);
        }
        ctx.request_repaint_after(Duration::from_secs_f64((t - now).clamp(0.05, 1.0)));
    }
}

/// The switch, on Library › Downloads and in Settings › Downloads.
pub(super) fn row(app: &mut App, ui: &mut Ui) {
    let mode = &app.offline_mode;
    let desc = if mode.by_hand {
        crate::tr!("offline-mode-by-hand")
    } else if mode.on() {
        crate::tr!("offline-mode-by-itself")
    } else {
        crate::tr!("offline-mode-desc")
    };
    let mut on = mode.on();
    pages::setting_row(ui, crate::tr!("offline-mode"), Some(desc), |ui| {
        if pages::toggle(ui, &mut on, crate::tr!("offline-mode")).changed() {
            app.offline_mode.set(on);
            if !on {
                app.offline_mode_off();
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lost at 10, by the system's word.
    fn lost() -> OfflineMode {
        let mut m = OfflineMode::new(false);
        m.network(false, 10.0);
        assert!(!m.on(), "not at once");
        assert_eq!(m.due(12.0).turn, None);
        assert_eq!(m.due(13.0).turn, Some(Turn::Gone));
        assert!(m.on());
        m
    }

    #[test]
    fn it_comes_on_without_a_signal_and_goes_off_once_youtube_music_answers() {
        let mut m = lost();
        assert_eq!(m.due(500.0), Due::default(), "nothing to ask without a connection");
        assert_eq!(m.answered(true, 501.0), None, "an answer from before");
        assert!(m.on());
        m.network(true, 600.0);
        assert!(m.on(), "not until something answers");
        assert!(m.due(600.0).ask);
        assert_eq!(m.answered(false, 600.5), None);
        assert!(m.on());
        assert!(!m.due(602.0).ask);
        assert!(m.due(605.0).ask);
        assert_eq!(m.answered(true, 605.5), Some(Turn::Back));
        assert!(!m.on());
    }

    #[test]
    fn a_short_gap_changes_nothing() {
        let mut m = OfflineMode::new(false);
        m.network(false, 10.0);
        m.network(true, 11.0);
        assert_eq!(m.due(20.0), Due::default());
        assert!(!m.on());
    }

    #[test]
    fn switched_on_by_hand_it_stays_on_when_the_signal_is_back() {
        let mut m = OfflineMode::new(false);
        m.set(true);
        assert!(m.on());
        m.network(false, 10.0);
        assert_eq!(m.due(13.0).turn, None, "nothing new to say");
        m.network(true, 20.0);
        assert!(m.due(20.0).ask);
        assert_eq!(m.answered(true, 21.0), None);
        assert!(m.on());
        m.set(false);
        assert!(!m.on());
    }

    #[test]
    fn switched_off_without_a_signal_it_stays_off_until_the_next_loss() {
        let mut m = lost();
        m.set(false);
        assert!(!m.on());
        m.network(true, 20.0);
        assert!(m.due(20.0).ask);
        assert_eq!(m.answered(true, 21.0), None, "it was off already");
        m.network(false, 30.0);
        assert_eq!(m.due(33.0).turn, Some(Turn::Gone));
        assert!(m.on());
    }

    #[test]
    fn switched_off_and_on_again_without_a_signal_it_is_on_by_hand() {
        let mut m = lost();
        m.set(false);
        m.set(true);
        m.network(true, 20.0);
        m.due(20.0);
        m.answered(true, 21.0);
        assert!(m.on());
    }

    /// Bars, but nothing gets through: asked twice before it counts, then less and less often.
    #[test]
    fn a_connection_nothing_answers_on_is_no_signal() {
        let mut m = OfflineMode::new(false);
        m.signal = Signal::Doubted(3.0);
        assert!(!m.due(1.0).ask);
        assert!(m.due(3.0).ask);
        assert!(!m.due(4.0).ask, "asked once");
        assert_eq!(m.answered(false, 5.0), Some(Turn::Gone));
        assert!(m.on());
        assert!(m.due(10.0).ask);
        assert!(!m.due(19.0).ask);
        assert!(m.due(20.0).ask);
        m.came_back(21.0);
        assert!(m.due(21.0).ask, "opened again, it looks at once");
        assert_eq!(m.answered(true, 22.0), Some(Turn::Back));
    }

    #[test]
    fn one_failure_with_a_good_answer_after_it_changes_nothing() {
        let mut m = OfflineMode::new(false);
        m.signal = Signal::Doubted(3.0);
        assert!(m.due(3.0).ask);
        assert_eq!(m.answered(true, 4.0), None);
        assert!(!m.on());
        assert_eq!(m.due(100.0), Due::default());
    }
}
