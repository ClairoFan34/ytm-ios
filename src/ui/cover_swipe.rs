//! A finger on Now playing's cover takes it sideways: to the left for the next song, to the
//! right for the one before, whose covers come in beside it. Let go too early, or with no
//! song on that side, it springs back. As with `bar_swipe`, only touches count, and up or
//! down is that one's.

use std::sync::Arc;

use egui::{Event, Pos2, Rect, TouchId, TouchPhase, Vec2, vec2};

use super::App;
use crate::model::Track;
use crate::theme;

/// How far a finger goes before it's sideways, or up or down, points.
const SLOP: f32 = 10.0;
/// How far of the cover's width it has to go to change the song.
const FAR: f32 = 0.3;
/// Or how fast it's going as it lets go, points a second, having gone `FLICK_LEAST`.
const FLICK: f32 = 450.0;
const FLICK_LEAST: f32 = 24.0;
/// How much of the finger's way the cover goes with no song on that side.
const HELD_BACK: f32 = 0.25;
/// How fast it settles once let go: how many times over a second it closes in on its place.
const SETTLE: f32 = 13.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Side {
    Next,
    Before,
}

/// A finger that came down on the cover.
#[derive(Clone, Copy)]
struct Finger {
    id: TouchId,
    from: Pos2,
    /// Where and when it last was, and how fast it's going sideways.
    at: (Pos2, f64),
    speed: f32,
    /// It has gone sideways, so it moves the cover.
    sideways: bool,
}

/// The finger and the cover, between frames.
#[derive(Clone, Default)]
struct Swipe {
    finger: Option<Finger>,
    /// How far the cover is off its place.
    offset: f32,
    /// The song just left, going out on this side of the one playing.
    left: Option<(Side, Arc<Track>)>,
    /// Where the cover rests, as last drawn, and in which pass.
    cover: Option<(Rect, u64)>,
    last: f64,
}

impl Swipe {
    /// This frame's touches. `taken`: something else has the drag. `has`: whether there's a
    /// song on a side. The side to go to, once a finger lets go far or fast enough.
    fn feed(&mut self, events: &[Event], cover: Rect, now: f64, taken: bool, has: impl Fn(Side) -> bool) -> Option<Side> {
        if taken {
            self.finger = None;
        }
        let mut went = None;
        for e in events {
            let Event::Touch { phase, pos, id, .. } = e else { continue };
            match phase {
                // A second finger isn't a swipe.
                TouchPhase::Start => {
                    let alone = self.finger.is_none();
                    self.finger = (alone && !taken && cover.contains(*pos)).then_some(Finger { id: *id, from: *pos, at: (*pos, now), speed: 0.0, sideways: false });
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
                        if d.x.abs() <= d.y.abs() {
                            self.finger = None;
                            continue;
                        }
                        f.sideways = true;
                    }
                    if !f.sideways {
                        if *phase == TouchPhase::End {
                            self.finger = None;
                        }
                        continue;
                    }
                    let side = if d.x < 0.0 { Side::Next } else { Side::Before };
                    let open = has(side);
                    self.left = None;
                    self.offset = if open { d.x } else { d.x * HELD_BACK };
                    if *phase == TouchPhase::End {
                        let flicked = d.x.abs() >= FLICK_LEAST && f.speed.abs() >= FLICK && f.speed.signum() == d.x.signum();
                        // Thrown back the other way, it stays.
                        let back = f.speed.abs() >= FLICK && f.speed.signum() != d.x.signum();
                        if open && !back && (flicked || d.x.abs() >= cover.width() * FAR) {
                            went = Some(side);
                        }
                        self.finger = None;
                    }
                }
                TouchPhase::Cancel => self.finger = None,
            }
        }
        went
    }

    /// Whether a finger is moving the cover.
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

    /// The song changed to the one on `side`: its cover carries on from where it was beside
    /// the old one, `step` away.
    fn went(&mut self, side: Side, old: Arc<Track>, step: f32) {
        match side {
            Side::Next => {
                self.offset += step;
                self.left = Some((Side::Before, old));
            }
            Side::Before => {
                self.offset -= step;
                self.left = Some((Side::Next, old));
            }
        }
    }
}

fn id() -> egui::Id {
    egui::Id::unique("cover-swipe")
}

/// From one cover's middle to the next one's: just past the window's edge, so none peeks in
/// at rest.
fn step(ctx: &egui::Context, side: f32) -> f32 {
    (ctx.viewport_rect().width() + side) / 2.0 + 24.0
}

/// Reads the finger, before the cover's drawn. `under`: Now playing's sheet, whose drags
/// are nobody's.
pub(super) fn update(app: &mut App, ctx: &egui::Context, under: egui::Id) {
    let mut s: Swipe = ctx.data(|d| d.get_temp(id())).unwrap_or_default();
    let (touched, now) = ctx.input(|i| (i.events.iter().any(|e| matches!(e, Event::Touch { .. })), i.time));
    if !touched && s.finger.is_none() && s.offset == 0.0 {
        return;
    }
    let dt = ((now - s.last) as f32).clamp(0.0, 0.05);
    s.last = now;
    // Not a cover that isn't there any more (the lyrics over it).
    let cover = s.cover.filter(|(_, pass)| pass + 2 >= ctx.cumulative_pass_nr()).map_or(Rect::NOTHING, |(r, _)| r);
    let taken = ctx.dragged_id().is_some_and(|d| d != under) || egui::Popup::is_any_open(ctx) || super::sheet::any_open(ctx);
    let events = ctx.input(|i| i.events.clone());
    let went = s.feed(&events, cover, now, taken, |side| beside(app, side).is_some());
    if let Some(side) = went {
        let old = app.current().cloned();
        let at = app.queue.index;
        match side {
            Side::Next => app.next(),
            Side::Before => app.previous_song(),
        }
        super::phone::tap(super::phone::Tap::Firm);
        // A guest's jam changes it later: the cover goes back until then.
        if app.queue.index != at
            && let Some(old) = old
        {
            s.went(side, Arc::new(old), step(ctx, cover.width()));
        }
    }
    s.settle(dt, theme::anim_off());
    if s.offset != 0.0 {
        ctx.request_repaint();
    }
    ctx.data_mut(|d| d.insert_temp(id(), s));
}

fn beside(app: &App, side: Side) -> Option<&Track> {
    // A guest's skips are the host's to make, and the host's to know what's next.
    app.queue.beside(side == Side::Next, &app.passed_over_lately()).or_else(|| app.jam.guest().then(|| app.current()).flatten())
}

/// Where the cover is, if one was drawn lately.
pub(super) fn cover_at(ctx: &egui::Context) -> Rect {
    let pass = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<Swipe>(id())).and_then(|s| s.cover).filter(|(_, at)| at + 1 >= pass).map_or(Rect::NOTHING, |(r, _)| r)
}

/// The cover was drawn on a page off its place: a finger finds it where it'll rest, `by` on.
pub(super) fn rests(ctx: &egui::Context, by: Vec2) {
    ctx.data_mut(|d| {
        if let Some((r, _)) = &mut d.get_temp_mut_or_default::<Swipe>(id()).cover {
            *r = r.translate(by);
        }
    });
}

/// The cover's at `rest` this pass, for a finger to find. How far off it to draw it.
pub(super) fn place(ctx: &egui::Context, rest: Rect) -> Vec2 {
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| {
        let s = d.get_temp_mut_or_default::<Swipe>(id());
        s.cover = Some((rest, pass));
        vec2(s.offset, 0.0)
    })
}

/// The cover coming in or going out beside the one `offset` off its place, and how far off
/// that place it is itself.
pub(super) fn neighbour(app: &App, ctx: &egui::Context, side: f32) -> Option<(Arc<Track>, Vec2)> {
    let s: Swipe = ctx.data(|d| d.get_temp(id()))?;
    if s.offset == 0.0 {
        return None;
    }
    let (at, track) = match s.left {
        Some(left) => left,
        None => {
            let at = if s.offset < 0.0 { Side::Next } else { Side::Before };
            (at, Arc::new(app.queue.beside(at == Side::Next, &app.passed_over_lately())?.clone()))
        }
    };
    let step = step(ctx, side);
    Some((track, vec2(s.offset + if at == Side::Next { step } else { -step }, 0.0)))
}

/// Has the covers either side loaded, so a swipe brings in a picture and not its empty place.
pub(super) fn preload(app: &App, ctx: &egui::Context, px: u32) {
    for side in [Side::Next, Side::Before] {
        if let Some(t) = app.queue.beside(side == Side::Next, &app.passed_over_lately()) {
            super::widgets::preload_cover(ctx, &t.thumbs, px);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{TouchDeviceId, pos2};

    const COVER: Rect = Rect { min: pos2(50.0, 100.0), max: pos2(350.0, 400.0) };

    fn touch(id: u64, phase: TouchPhase, x: f32, y: f32) -> Event {
        Event::Touch { device_id: TouchDeviceId(1), id: TouchId(id), phase, pos: pos2(x, y), force: None }
    }

    /// A finger from the cover's middle by (dx, dy) over `secs`, ten moves on the way.
    fn swipe(s: &mut Swipe, dx: f32, dy: f32, secs: f64, has: bool) -> Option<Side> {
        let at = |k: f32| (200.0 + dx * k, 250.0 + dy * k);
        let mut out = s.feed(&[touch(1, TouchPhase::Start, 200.0, 250.0)], COVER, 0.0, false, |_| has);
        for i in 1..=10 {
            let (x, y) = at(i as f32 / 10.0);
            out = out.or(s.feed(&[touch(1, TouchPhase::Move, x, y)], COVER, secs * f64::from(i) / 10.0, false, |_| has));
        }
        let (x, y) = at(1.0);
        out.or(s.feed(&[touch(1, TouchPhase::End, x, y)], COVER, secs + 0.008, false, |_| has))
    }

    #[test]
    fn left_is_next_and_right_is_before() {
        assert_eq!(swipe(&mut Swipe::default(), -150.0, 10.0, 0.6, true), Some(Side::Next));
        assert_eq!(swipe(&mut Swipe::default(), 150.0, -10.0, 0.6, true), Some(Side::Before));
    }

    #[test]
    fn a_short_flick_counts_and_a_short_slow_one_does_not() {
        assert_eq!(swipe(&mut Swipe::default(), -45.0, 0.0, 0.06, true), Some(Side::Next));
        assert_eq!(swipe(&mut Swipe::default(), -45.0, 0.0, 0.5, true), None);
    }

    #[test]
    fn down_is_not_a_skip_nor_is_a_tap() {
        let mut s = Swipe::default();
        assert_eq!(swipe(&mut s, 60.0, 150.0, 0.2, true), None);
        assert_eq!(s.offset, 0.0);
        assert_eq!(swipe(&mut s, 3.0, 2.0, 0.1, true), None);
        assert_eq!(s.offset, 0.0);
        assert!(s.finger.is_none());
    }

    #[test]
    fn with_no_song_there_it_gives_a_little_and_springs_back() {
        let mut s = Swipe::default();
        assert_eq!(swipe(&mut s, -200.0, 0.0, 0.2, false), None);
        assert_eq!(s.offset, -200.0 * HELD_BACK);
        for _ in 0..60 {
            s.settle(1.0 / 60.0, false);
        }
        assert_eq!(s.offset, 0.0);
    }

    #[test]
    fn the_new_cover_carries_on_from_beside_the_old_one() {
        let mut s = Swipe::default();
        assert_eq!(swipe(&mut s, -150.0, 0.0, 0.6, true), Some(Side::Next));
        s.went(Side::Next, Arc::new(Track::default()), 400.0);
        // The old one, a step before it, is where the finger left it.
        assert_eq!(s.offset, 250.0);
        assert!(matches!(s.left, Some((Side::Before, _))));
        s.settle(1.0, false);
        assert_eq!(s.offset, 0.0);
        assert!(s.left.is_none());
    }

    #[test]
    fn off_the_cover_taken_or_with_two_fingers_it_is_not_a_swipe() {
        let mut s = Swipe::default();
        s.feed(&[touch(1, TouchPhase::Start, 10.0, 10.0)], COVER, 0.0, false, |_| true);
        assert!(s.finger.is_none());
        s.feed(&[touch(1, TouchPhase::Start, 200.0, 200.0)], COVER, 0.0, false, |_| true);
        s.feed(&[touch(1, TouchPhase::Move, 100.0, 200.0)], COVER, 0.1, true, |_| true);
        assert_eq!(s.feed(&[touch(1, TouchPhase::End, 60.0, 200.0)], COVER, 0.2, false, |_| true), None);
        s.feed(&[touch(1, TouchPhase::Start, 200.0, 200.0)], COVER, 0.0, false, |_| true);
        s.feed(&[touch(2, TouchPhase::Start, 210.0, 220.0)], COVER, 0.1, false, |_| true);
        assert_eq!(s.feed(&[touch(1, TouchPhase::End, 60.0, 200.0)], COVER, 0.2, false, |_| true), None);
    }
}
