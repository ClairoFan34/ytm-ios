//! Coming back to the app on an iPhone: what other devices changed meanwhile is asked for,
//! so a song started on the computer, or a playlist edited there, is here too.
//!
//! The desktop checks when its window gets the focus back. An iPhone's window never loses
//! it: the system only puts the app to sleep, for days perhaps, with the page and playlists
//! as they were. Nor does the clock behind `Instant` (and egui's time) run while the phone
//! sleeps, so a playlist kept overnight passes for minutes old. This goes by the date.
//!
//! A phone just unlocked often has no connection yet, so YouTube Music is asked for only
//! once it answers (`Req::Reachable`), and the check is made again a few times until then.

use std::time::Duration;

use super::{App, LibTab, Page};
use crate::backend::Req;

/// Coming back this soon after the last catch-up asks for nothing (seconds).
const EVERY: u64 = 60;
/// What takes many requests, Liked Music and the playlists kept downloaded, at most this
/// often (seconds). Opening one loads it again all the same.
const WHOLE_EVERY: u64 = 5 * 60;
/// Checks without an answer before giving up until the next time the app is opened, each
/// wait twice the last.
const TRIES: u32 = 5;
const FIRST_WAIT: f64 = 2.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum State {
    Idle,
    /// Check whether YouTube Music can be reached at this time (egui's).
    CheckAt(f64),
    /// Its answer is awaited.
    Checking,
}

pub(super) struct CatchUp {
    state: State,
    tries: u32,
    /// When everything was last asked for (unix seconds): at first, as the app starts.
    done_at: u64,
    whole_at: u64,
}

impl CatchUp {
    pub fn new(unix: u64) -> Self {
        Self { state: State::Idle, tries: 0, done_at: unix, whole_at: unix }
    }

    /// The app is on screen again. One under way starts over: its answer may have been lost
    /// while the app slept.
    fn came_back(&mut self, now: f64, unix: u64) {
        // `abs_diff`: a clock set back doesn't hold it off.
        if unix.abs_diff(self.done_at) >= EVERY {
            (self.state, self.tries) = (State::CheckAt(now), 0);
        }
    }

    /// Whether to check now, or how long until then.
    fn due(&mut self, now: f64) -> Result<(), Option<f64>> {
        match self.state {
            State::CheckAt(at) if at <= now => {
                self.state = State::Checking;
                Ok(())
            }
            State::CheckAt(at) => Err(Some(at - now)),
            _ => Err(None),
        }
    }

    /// Whether YouTube Music was `reached`. `Some`: catch up now, on the whole lists too if true.
    fn answered(&mut self, reached: bool, now: f64, unix: u64) -> Option<bool> {
        if self.state != State::Checking {
            return None;
        }
        if !reached {
            self.tries += 1;
            self.state = if self.tries < TRIES { State::CheckAt(now + FIRST_WAIT * f64::from(1 << (self.tries - 1))) } else { State::Idle };
            return None;
        }
        self.state = State::Idle;
        self.done_at = unix;
        let whole = unix.abs_diff(self.whole_at) >= WHOLE_EVERY;
        if whole {
            self.whole_at = unix;
        }
        Some(whole)
    }
}

impl App {
    /// The app is on screen again, or the car's screen came up.
    pub(super) fn came_back(&mut self, now: f64) {
        self.catch_up.came_back(now, crate::unix_secs());
        self.offline_mode.came_back(now);
    }

    /// Every frame.
    pub(super) fn sync_catch_up(&mut self, ctx: &egui::Context, now: f64) {
        match self.catch_up.due(now) {
            Ok(()) => self.backend.request(Req::Reachable),
            Err(Some(wait)) => ctx.request_repaint_after(Duration::from_secs_f64(wait)),
            Err(None) => {}
        }
    }

    /// `Req::Reachable`'s answer: asks for what may have changed on other devices.
    pub(super) fn catch_up_answered(&mut self, reached: bool, now: f64) {
        let Some(whole) = self.catch_up.answered(reached, now, crate::unix_secs()) else { return };
        log::info!("back in the app: asking for changes from other devices (whole lists: {whole}, signed in: {})", self.logged_in);
        self.updates_came_back();
        if !self.logged_in {
            return;
        }
        self.check_server_queue(now);
        self.followed.came_back();
        // Every kept playlist loads again when it's next opened, and the one on screen now.
        self.lists.outdate();
        self.request_library();
        if whole {
            self.ratings.refresh();
            self.request_liked(false);
            self.load_kept_downloaded();
        }
        // Picks are row numbers: rows aren't moved under them.
        if self.selection.rows.is_empty()
            && let Some(id) = self.page_list().map(str::to_owned)
        {
            self.visit_list(&id, matches!(self.page, Page::Album(_)));
        }
        if self.page == Page::Library(LibTab::History) {
            self.backend.request(Req::History);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: u64 = 1_800_000_000;

    #[test]
    fn a_return_catches_up_once_youtube_music_answers() {
        let mut c = CatchUp::new(START);
        // Hardly any of egui's time passed: the phone slept.
        c.came_back(5.0, START + 3600);
        assert_eq!(c.due(5.0), Ok(()));
        assert_eq!(c.due(5.1), Err(None), "asked once");
        assert_eq!(c.answered(true, 5.2, START + 3600), Some(true));
        assert_eq!(c.answered(true, 5.3, START + 3600), None, "another check's answer");
    }

    #[test]
    fn a_quick_return_asks_for_nothing_and_one_soon_after_leaves_whole_lists() {
        let mut c = CatchUp::new(START);
        c.came_back(1.0, START + EVERY - 1);
        assert_eq!(c.due(1.0), Err(None));
        c.came_back(2.0, START + EVERY);
        assert_eq!(c.due(2.0), Ok(()));
        assert_eq!(c.answered(true, 2.0, START + EVERY), Some(false));
        c.came_back(3.0, START + EVERY + 1);
        assert_eq!(c.due(3.0), Err(None));
    }

    #[test]
    fn no_connection_yet_is_tried_again_then_left_for_the_next_return() {
        let mut c = CatchUp::new(START);
        let (mut now, unix) = (0.0, START + 3600);
        c.came_back(now, unix);
        for wait in [2.0, 4.0, 8.0, 16.0] {
            assert_eq!(c.due(now), Ok(()));
            assert_eq!(c.answered(false, now, unix), None);
            assert_eq!(c.due(now), Err(Some(wait)));
            now += wait;
        }
        assert_eq!(c.due(now), Ok(()));
        assert_eq!(c.answered(false, now, unix), None);
        assert_eq!(c.due(now + 100.0), Err(None));
        // Nothing was asked for, so opening it again does, however soon.
        c.came_back(now, unix + 1);
        assert_eq!(c.due(now), Ok(()));
        assert_eq!(c.answered(true, now, unix + 1), Some(true));
    }

    #[test]
    fn a_return_while_one_waits_starts_over() {
        let mut c = CatchUp::new(START);
        c.came_back(0.0, START + 100);
        assert_eq!(c.due(0.0), Ok(()));
        // The answer never came: the app was put to sleep.
        c.came_back(1.0, START + 9000);
        assert_eq!(c.due(1.0), Ok(()));
    }
}
