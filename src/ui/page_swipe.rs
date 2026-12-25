//! A finger going sideways over a phone's Now playing turns its page: the lyrics, the cover
//! and the queue, left to right, with the page following the finger. The cover's own swipe
//! (the next song) and a queue row's (play next, take out) stay theirs, so those pages are
//! turned from beside them. As with `bar_swipe`, only touches count.

use egui::{Event, Pos2, Rect, TouchId, TouchPhase, pos2};

use super::{App, NpTab};
use crate::theme;

/// How far a finger goes before it's sideways, or up or down, points. Further than a row's
/// or the cover's, so theirs is theirs first.
const SLOP: f32 = 14.0;
/// How much more sideways than up or down it sets out: a slanted scroll isn't a swipe, and
/// a steep drag is the one that closes Now playing.
const FLAT: f32 = 1.5;
/// How far of the page's width it has to go.
const FAR: f32 = 0.3;
/// Or how fast it's going as it lets go, points a second, having gone `FLICK_LEAST`.
const FLICK: f32 = 450.0;
const FLICK_LEAST: f32 = 32.0;
/// How much of the finger's way the page goes with no page on that side.
const HELD_BACK: f32 = 0.2;
/// How fast it settles once let go: how many times over a second it closes in on its place.
const SETTLE: f32 = 13.0;

/// The page beside `tab` that a finger going `dx` brings in. `lyrics`: the song has them.
fn beside(tab: NpTab, dx: f32, lyrics: bool) -> Option<NpTab> {
    match (tab, dx < 0.0) {
        (NpTab::Art, true) => Some(NpTab::UpNext),
        (NpTab::Art, false) => lyrics.then_some(NpTab::Lyrics),
        (NpTab::Lyrics, true) | (NpTab::UpNext, false) => Some(NpTab::Art),
        _ => None,
    }
}

/// The page on show: the choice stays Lyrics on a song without them, which shows its cover.
/// `None` for the tabs that aren't pages here.
pub(super) fn page(tab: NpTab, lyrics: bool) -> Option<NpTab> {
    match tab {
        NpTab::Lyrics if !lyrics => Some(NpTab::Art),
        NpTab::Art | NpTab::Lyrics | NpTab::UpNext => Some(tab),
        NpTab::Related | NpTab::Comments => None,
    }
}

#[derive(Clone, Copy)]
struct Finger {
    id: TouchId,
    from: Pos2,
    /// Where and when it last was, and how fast it's going sideways.
    at: (Pos2, f64),
    speed: f32,
    sideways: bool,
}

/// The finger and the pages, between frames.
#[derive(Clone, Copy, Default)]
struct Swipe {
    finger: Option<Finger>,
    /// How far the page is off its place.
    offset: f32,
    /// The page on show, as last seen.
    shows: Option<NpTab>,
    /// The page just left, going out.
    left: Option<NpTab>,
    /// From one page's middle to the next one's, and the pass that said so.
    step: (f32, u64),
    last: f64,
}

impl Swipe {
    /// This frame's touches, on the page `shows`. `starts`: whether a finger coming down
    /// there may turn the page. The page to go to, once it lets go far or fast enough.
    fn feed(&mut self, events: &[Event], now: f64, shows: NpTab, lyrics: bool, starts: impl Fn(Pos2) -> bool) -> Option<NpTab> {
        let mut went = None;
        let width = self.step.0;
        for e in events {
            let Event::Touch { phase, pos, id, .. } = e else { continue };
            match phase {
                // A second finger isn't a swipe.
                TouchPhase::Start => {
                    let alone = self.finger.is_none();
                    self.finger = (alone && starts(*pos)).then_some(Finger { id: *id, from: *pos, at: (*pos, now), speed: 0.0, sideways: false });
                }
                TouchPhase::Move | TouchPhase::End => {
                    let Some(f) = self.finger.as_mut().filter(|f| f.id == *id) else { continue };
                    let dt = (now - f.at.1) as f32;
                    if dt > 0.0 && (*phase == TouchPhase::Move || *pos != f.at.0) {
                        let speed = (pos.x - f.at.0.x) / dt;
                        f.speed = if f.speed == 0.0 { speed } else { egui::lerp(f.speed..=speed, 0.6) };
                        f.at = (*pos, now);
                    } else if dt > 0.1 {
                        // It rested before letting go: no flick.
                        f.speed = 0.0;
                    }
                    let d = *pos - f.from;
                    if !f.sideways && d.length() > SLOP {
                        if d.x.abs() < FLAT * d.y.abs() {
                            self.finger = None;
                            continue;
                        }
                        f.sideways = true;
                    }
                    let (sideways, speed) = (f.sideways, f.speed);
                    if *phase == TouchPhase::End {
                        self.finger = None;
                    }
                    if !sideways {
                        continue;
                    }
                    let to = beside(shows, d.x, lyrics);
                    self.left = None;
                    self.offset = if to.is_some() { d.x.clamp(-width, width) } else { d.x * HELD_BACK };
                    if *phase == TouchPhase::End {
                        let flicked = d.x.abs() >= FLICK_LEAST && speed.abs() >= FLICK && speed.signum() == d.x.signum();
                        // Thrown back the other way, it stays.
                        let back = speed.abs() >= FLICK && speed.signum() != d.x.signum();
                        if !back && (flicked || d.x.abs() >= width * FAR) {
                            went = to;
                        }
                    }
                }
                TouchPhase::Cancel => self.finger = None,
            }
        }
        went
    }

    fn held(&self) -> bool {
        self.finger.is_some_and(|f| f.sideways)
    }

    /// Let go, it closes in on its place.
    fn settle(&mut self, dt: f32, instant: bool) {
        if self.held() || self.offset == 0.0 {
            return;
        }
        self.offset *= (-SETTLE * dt).exp();
        if instant || self.offset.abs() < 0.5 {
            self.offset = 0.0;
            self.left = None;
        }
    }

    /// The page turned to `to`: it carries on from where it was beside the old one.
    fn went(&mut self, old: NpTab, to: NpTab) {
        self.offset += if self.offset < 0.0 { self.step.0 } else { -self.step.0 };
        self.left = Some(old);
        self.shows = Some(to);
    }

    /// The page beside the one `shows`, and how far off its place that one is drawn.
    fn other(&self, shows: NpTab, lyrics: bool) -> Option<(NpTab, f32)> {
        let to = self.left.or_else(|| beside(shows, self.offset, lyrics))?;
        Some((to, self.offset + if self.offset < 0.0 { self.step.0 } else { -self.step.0 }))
    }
}

fn id() -> egui::Id {
    egui::Id::unique("page-swipe")
}

/// The pages while they're off their places: the one on show and how far off it is, and
/// the one beside it, if any.
pub(super) struct Turning {
    pub shows: (NpTab, f32),
    pub other: Option<(NpTab, f32)>,
}

/// Now playing has pages this pass, `step` apart, on `shows`. Where they are, if a finger
/// has them or they're settling.
pub(super) fn place(ctx: &egui::Context, shows: NpTab, lyrics: bool, step: f32) -> Option<Turning> {
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| {
        let s = d.get_temp_mut_or_default::<Swipe>(id());
        // Turned some other way (a button), or laid out anew (the phone turned).
        if (s.shows.is_some_and(|was| was != shows) && !s.held()) || (s.step.0 != step && s.offset != 0.0) {
            (s.offset, s.left, s.finger) = (0.0, None, None);
        }
        (s.shows, s.step) = (Some(shows), (step, pass));
        (s.offset != 0.0).then(|| Turning { shows: (shows, s.offset), other: s.other(shows, lyrics) })
    })
}

/// Reads the finger, once the page is drawn, so what took the drag for itself is known.
/// `area`: Now playing above the player bar.
pub(super) fn update(app: &mut App, ctx: &egui::Context, area: Rect) {
    let mut s: Swipe = ctx.data(|d| d.get_temp(id())).unwrap_or_default();
    let (touched, now) = ctx.input(|i| (i.events.iter().any(|e| matches!(e, Event::Touch { .. })), i.time));
    // No pages this pass (a video, another tab, a wide screen).
    if s.step.1 != ctx.cumulative_pass_nr() {
        ctx.data_mut(|d| d.remove::<Swipe>(id()));
        return;
    }
    if !touched && s.finger.is_none() && s.offset == 0.0 {
        return;
    }
    let dt = ((now - s.last) as f32).clamp(0.0, 0.05);
    s.last = now;
    let Some(shows) = s.shows else { return };
    let lyrics = !app.no_lyrics();
    // A queue row's swipe, or a song held to be moved.
    if app.row_drag.is_some() || super::row_swipe::holds(ctx) || egui::Popup::is_any_open(ctx) {
        s.finger = None;
    }
    let cover = super::cover_swipe::cover_at(ctx);
    let events = ctx.input(|i| i.events.clone());
    let was_held = s.held();
    let starts = |p: Pos2| area.contains(p) && !cover.contains(p) && ctx.layer_id_at(p).is_none_or(|l| l == super::nowplaying::layer());
    let went = s.feed(&events, now, shows, lyrics, starts);
    if s.held() && !was_held {
        // From the lyrics or the list, which would scroll with it.
        ctx.set_dragged_id(id());
        // What the lyrics took of its first points as a scroll isn't one.
        app.lyric_view.resume();
    }
    if let Some(to) = went {
        app.np_tab = to;
        app.queue_open = to == NpTab::UpNext;
        super::nowplaying::snap_panel(ctx, to);
        super::phone::tap(super::phone::Tap::Light);
        s.went(shows, to);
    }
    s.settle(dt, theme::anim_off() || super::phone::reduce_motion());
    if s.offset != 0.0 || went.is_some() {
        ctx.request_repaint();
    }
    ctx.data_mut(|d| d.insert_temp(id(), s));
}

/// Small dots for where this page is among them, centered at the bottom of `area`.
pub(super) fn dots(ui: &egui::Ui, area: Rect, shows: NpTab, lyrics: bool) {
    const GAP: f32 = 14.0;
    let pages: &[NpTab] = if lyrics { &[NpTab::Lyrics, NpTab::Art, NpTab::UpNext] } else { &[NpTab::Art, NpTab::UpNext] };
    let left = area.center().x - GAP * (pages.len() - 1) as f32 / 2.0;
    for (i, page) in pages.iter().enumerate() {
        let alpha = if *page == shows { 0.85 } else { 0.3 };
        ui.painter().circle_filled(pos2(left + GAP * i as f32, area.bottom() - 4.0), 3.0, theme::with_alpha(egui::Color32::WHITE, alpha));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::TouchDeviceId;

    fn touch(id: u64, phase: TouchPhase, x: f32, y: f32) -> Event {
        Event::Touch { device_id: TouchDeviceId(1), id: TouchId(id), phase, pos: pos2(x, y), force: None }
    }

    fn state() -> Swipe {
        Swipe { step: (400.0, 0), ..Swipe::default() }
    }

    /// A finger from (200, 500) by (dx, dy) over `secs`, ten moves on the way.
    fn swipe(s: &mut Swipe, shows: NpTab, lyrics: bool, dx: f32, dy: f32, secs: f64) -> Option<NpTab> {
        let at = |k: f32| (200.0 + dx * k, 500.0 + dy * k);
        let mut out = s.feed(&[touch(1, TouchPhase::Start, 200.0, 500.0)], 0.0, shows, lyrics, |_| true);
        for i in 1..=10 {
            let (x, y) = at(i as f32 / 10.0);
            out = out.or(s.feed(&[touch(1, TouchPhase::Move, x, y)], secs * f64::from(i) / 10.0, shows, lyrics, |_| true));
        }
        let (x, y) = at(1.0);
        out.or(s.feed(&[touch(1, TouchPhase::End, x, y)], secs + 0.008, shows, lyrics, |_| true))
    }

    #[test]
    fn lyrics_cover_and_queue_are_left_to_right() {
        use NpTab::{Art, Lyrics, UpNext};
        for (from, dx, to) in [(Art, -150.0, Some(UpNext)), (Art, 150.0, Some(Lyrics)), (Lyrics, -150.0, Some(Art)), (UpNext, 150.0, Some(Art)), (Lyrics, 150.0, None), (UpNext, -150.0, None)] {
            assert!(swipe(&mut state(), from, true, dx, 10.0, 0.6) == to);
        }
    }

    #[test]
    fn without_lyrics_there_is_no_page_left_of_the_cover() {
        let mut s = state();
        assert!(swipe(&mut s, NpTab::Art, false, 200.0, 0.0, 0.2).is_none());
        assert_eq!(s.offset, 200.0 * HELD_BACK);
        assert!(s.other(NpTab::Art, false).is_none());
        assert!(page(NpTab::Lyrics, false) == Some(NpTab::Art));
        assert!(page(NpTab::Related, true).is_none());
    }

    #[test]
    fn a_short_flick_counts_and_a_short_slow_one_does_not() {
        assert!(swipe(&mut state(), NpTab::Art, true, -60.0, 0.0, 0.08) == Some(NpTab::UpNext));
        assert!(swipe(&mut state(), NpTab::Art, true, -60.0, 0.0, 0.6).is_none());
    }

    #[test]
    fn a_scroll_or_a_swipe_down_is_not_a_turn() {
        let mut s = state();
        assert!(swipe(&mut s, NpTab::Lyrics, true, -80.0, 160.0, 0.2).is_none());
        assert_eq!(s.offset, 0.0);
    }

    #[test]
    fn the_new_page_carries_on_from_beside_the_old_one() {
        let mut s = state();
        let to = swipe(&mut s, NpTab::Art, true, -150.0, 0.0, 0.6).unwrap();
        s.went(NpTab::Art, to);
        assert_eq!(s.offset, 250.0);
        // The old one is where the finger left it.
        let (old, at) = s.other(to, true).unwrap();
        assert!(old == NpTab::Art);
        assert_eq!(at, -150.0);
        s.settle(1.0, false);
        assert_eq!(s.offset, 0.0);
    }
}
