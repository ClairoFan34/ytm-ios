//! A finger on a song's row takes it sideways, on a phone: to the right to play it next, and
//! in the queue to the left to take it out. Let go too early, it springs back. Playlists
//! never lose a song to a swipe. Up or down is the list scrolling, as ever: a finger that
//! sets out that way is the list's until it lifts.

use egui::{Align2, Event, Id, LayerId, Pos2, Rect, TouchId, TouchPhase, Ui, pos2, vec2};

use super::Action;
use super::widgets::{self, RowOpts, icon_at};
use crate::model::Track;
use crate::theme::{self, icon};

/// How far a finger goes before it's sideways, or the list's to scroll, points.
const SLOP: f32 = 10.0;
/// How much more sideways than up or down it sets out: a slanted scroll isn't a swipe.
const FLAT: f32 = 1.5;
/// How far of the row's width it has to go.
const FAR: f32 = 0.28;
/// Or how fast it's going as it lets go, points a second, having gone `FLICK_LEAST`.
const FLICK: f32 = 600.0;
const FLICK_LEAST: f32 = 48.0;
/// How much of the finger's way the row goes to a side with nothing to do.
const HELD_BACK: f32 = 0.15;
/// How fast it settles once let go: how many times over a second it closes in on its place.
const SETTLE: f32 = 14.0;
/// How fast a song taken out leaves, of its row's width a second.
const LEAVE: f32 = 6.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Side {
    /// To the right.
    Next,
    /// To the left.
    Out,
}

#[derive(Clone, Copy)]
struct Finger {
    id: TouchId,
    from: Pos2,
    /// Where and when it last was, and how fast it's going sideways.
    at: (Pos2, f64),
    speed: f32,
    /// It has gone sideways, so it moves the row.
    sideways: bool,
}

/// Which row a finger came down on. Not by its egui id: Now playing counts its widgets
/// differently once something's dragged, which gives the rows below others mid-swipe.
#[derive(Clone)]
struct Row {
    layer: LayerId,
    song: String,
    /// Its place in the queue.
    queued: Option<usize>,
    /// Where the finger came down: a list can have a song twice.
    y: f32,
}

impl Row {
    fn is(&self, ui: &Ui, rect: Rect, t: &Track, o: &RowOpts) -> bool {
        self.layer == ui.layer_id() && self.song == t.id && self.queued == o.queue_remove && (self.queued.is_some() || rect.y_range().contains(self.y))
    }
}

/// The finger and the one row it moves, between frames.
#[derive(Clone, Default)]
struct Swipe {
    row: Option<Row>,
    finger: Option<Finger>,
    /// How far the row is off its place.
    offset: f32,
    /// Far enough for something to happen, let go now.
    armed: bool,
    /// Let go to take it out: it goes the rest of the way first.
    leaving: bool,
    last: f64,
}

impl Swipe {
    /// This frame's touches, for a row this wide: where a finger lets go far or fast enough.
    /// `starts`: whether one coming down there is on the row. `out`: it can be taken out.
    fn feed(&mut self, events: &[Event], now: f64, width: f32, out: bool, starts: impl Fn(Pos2) -> bool) -> Option<Side> {
        let mut went = None;
        for e in events {
            let Event::Touch { phase, pos, id, .. } = e else { continue };
            match phase {
                // A second finger isn't a swipe.
                TouchPhase::Start => {
                    let alone = self.finger.is_none();
                    self.finger = (alone && starts(*pos)).then_some(Finger { id: *id, from: *pos, at: (*pos, now), speed: 0.0, sideways: false });
                    self.armed = false;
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
                    if sideways {
                        let side = if d.x > 0.0 { Side::Next } else { Side::Out };
                        let open = side == Side::Next || out;
                        self.offset = if open { d.x } else { d.x * HELD_BACK };
                        self.armed = open && d.x.abs() >= width * FAR;
                        if *phase == TouchPhase::End {
                            let fast = speed.abs() >= FLICK;
                            let onward = speed.signum() == d.x.signum();
                            // Thrown back the other way, it stays.
                            if open && !(fast && !onward) && (self.armed || fast && d.x.abs() >= FLICK_LEAST) {
                                went = Some(side);
                            }
                        }
                    }
                    if *phase == TouchPhase::End {
                        self.finger = None;
                    }
                }
                TouchPhase::Cancel => {
                    self.finger = None;
                    self.armed = false;
                }
            }
        }
        went
    }

    fn held(&self) -> bool {
        self.finger.is_some_and(|f| f.sideways)
    }

    /// Let go, it closes in on its place, or leaves: true once it has left.
    fn settle(&mut self, dt: f32, width: f32, instant: bool) -> bool {
        if self.leaving {
            self.offset -= width * LEAVE * dt;
            return instant || self.offset <= -width;
        }
        if !self.held() {
            self.offset *= (-SETTLE * dt).exp();
            if instant || self.offset.abs() < 0.5 {
                self.offset = 0.0;
            }
        }
        false
    }
}

fn swipe_id() -> Id {
    Id::unique("row-swipe")
}

/// Whether a finger has a row off its place.
pub(super) fn holds(ctx: &egui::Context) -> bool {
    let now = ctx.input(|i| i.time);
    ctx.data(|d| d.get_temp::<Swipe>(swipe_id())).is_some_and(|s| s.offset != 0.0 && now - s.last < 0.1)
}

/// Reads the finger for the row at `rect`, before it's drawn, and paints what a swipe
/// does where the row has left its place. How far off it to draw the row.
pub(super) fn row(ui: &mut Ui, rect: Rect, t: &Track, o: &RowOpts, acts: &mut Vec<Action>) -> f32 {
    if !super::phone::on() {
        return 0.0;
    }
    swiped(ui, rect, t, o, acts)
}

fn swiped(ui: &mut Ui, rect: Rect, t: &Track, o: &RowOpts, acts: &mut Vec<Action>) -> f32 {
    let ctx = &ui.ctx().clone();
    let mut s: Swipe = ctx.data(|d| d.get_temp(swipe_id())).unwrap_or_default();
    let (now, touches) = ctx.input(|i| (i.time, i.events.iter().filter(|e| matches!(e, Event::Touch { .. })).cloned().collect::<Vec<_>>()));
    // The handle in the queue is for moving it.
    let starts = |p: Pos2| {
        rect.intersect(ui.clip_rect()).contains(p) && ctx.layer_id_at(p).is_none_or(|l| l == ui.layer_id()) && !(o.grip && widgets::grip_rect(rect).contains(p)) && !egui::Popup::is_any_open(ctx) && !super::sheet::any_open(ctx)
    };
    if !s.row.as_ref().is_some_and(|row| row.is(ui, rect, t, o)) {
        // Another row's finger, or one on its way out: that comes first, if it's still there.
        let busy = (s.finger.is_some() || s.leaving) && now - s.last < 0.5;
        let down = touches.iter().find_map(|e| match e {
            Event::Touch { phase: TouchPhase::Start, pos, .. } if starts(*pos) => Some(pos.y),
            _ => None,
        });
        let Some(y) = down.filter(|_| !busy) else { return 0.0 };
        s = Swipe { row: Some(Row { layer: ui.layer_id(), song: t.id.clone(), queued: o.queue_remove, y }), last: now, ..Swipe::default() };
    }
    let dt = ((now - s.last) as f32).clamp(0.0, 0.05);
    s.last = now;
    let (was_held, was_armed) = (s.held(), s.armed);
    let went = if s.leaving { None } else { s.feed(&touches, now, rect.width(), o.queue_remove.is_some(), starts) };
    if s.held() && !was_held {
        // From the list, which would scroll with it.
        ctx.set_dragged_id(swipe_id());
    }
    if s.armed != was_armed && s.held() {
        super::phone::tap(if s.armed { super::phone::Tap::Firm } else { super::phone::Tap::Light });
    }
    match went {
        Some(Side::Next) => acts.push(match o.queue_remove {
            Some(i) => Action::QueueNext(i),
            None => Action::PlayNext(t.clone()),
        }),
        Some(Side::Out) => s.leaving = true,
        None => {}
    }
    if s.settle(dt, rect.width(), theme::anim_off()) {
        if let Some(i) = o.queue_remove {
            acts.push(Action::QueueRemove(i));
        }
        ctx.data_mut(|d| d.remove::<Swipe>(swipe_id()));
        ctx.request_repaint();
        return -rect.width();
    }
    let offset = s.offset;
    if offset != 0.0 {
        behind(ui, rect, offset, s.armed || s.leaving || went.is_some(), o);
        ctx.request_repaint();
    }
    if s.finger.is_none() && offset == 0.0 {
        ctx.data_mut(|d| d.remove::<Swipe>(swipe_id()));
    } else {
        ctx.data_mut(|d| d.insert_temp(swipe_id(), s));
    }
    offset
}

/// What the swipe does, in the place the row has left: brighter once letting go does it.
fn behind(ui: &mut Ui, rect: Rect, offset: f32, armed: bool, o: &RowOpts) {
    let right = offset > 0.0;
    if !right && o.queue_remove.is_none() {
        return;
    }
    let (strip, color, glyph, label) = if right {
        (rect.with_max_x(rect.left() + offset), o.accent, icon::SKIP_FORWARD, crate::tr!("player-play-next"))
    } else {
        (rect.with_min_x(rect.right() + offset), egui::Color32::from_rgb(214, 40, 57), icon::TRASH_2, crate::tr!("ui-remove-queue"))
    };
    let on = theme::anim_bool(ui.ctx(), swipe_id().with("armed"), armed, 0.12);
    let painter = ui.painter_at(strip);
    painter.rect_filled(strip, theme::corner(8.0), theme::with_alpha(color, egui::lerp(0.45..=1.0, on)));
    let ink = widgets::contrast(color);
    let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(strip));
    inside.set_clip_rect(painter.clip_rect());
    let (x, align, text_x) = if right { (rect.left() + 26.0, Align2::LEFT_CENTER, rect.left() + 46.0) } else { (rect.right() - 26.0, Align2::RIGHT_CENTER, rect.right() - 46.0) };
    icon_at(&inside, pos2(x, rect.center().y), glyph, 18.0, ink);
    let g = widgets::galley(ui, label, theme::semibold(13.5), ink, rect.width() * 0.5);
    let at = align.anchor_size(pos2(text_x, rect.center().y), g.size());
    // Whole, or not yet.
    if strip.expand2(vec2(-6.0, 0.0)).contains_rect(at) {
        painter.galley(at.min, g, ink);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::queue::Entry;
    use crate::ui::row_drag::{self, Dropped, RowDrag, Rows, note_pointer};
    use egui::{Modifiers, PointerButton, RawInput, TouchDeviceId};

    fn touch(id: u64, phase: TouchPhase, p: Pos2) -> Event {
        Event::Touch { device_id: TouchDeviceId(1), id: TouchId(id), phase, pos: p, force: None }
    }

    /// A finger by (dx, dy) over `secs` on a row 360 wide that can be taken out, or not.
    fn swipe(s: &mut Swipe, dx: f32, dy: f32, secs: f64, out: bool) -> Option<Side> {
        let at = |k: f32| pos2(180.0 + dx * k, 30.0 + dy * k);
        let mut went = s.feed(&[touch(1, TouchPhase::Start, at(0.0))], 0.0, 360.0, out, |_| true);
        for i in 1..=10 {
            went = went.or(s.feed(&[touch(1, TouchPhase::Move, at(i as f32 / 10.0))], secs * f64::from(i) / 10.0, 360.0, out, |_| true));
        }
        went.or(s.feed(&[touch(1, TouchPhase::End, at(1.0))], secs + 0.008, 360.0, out, |_| true))
    }

    #[test]
    fn right_is_next_and_left_is_out_of_the_queue_only() {
        assert_eq!(swipe(&mut Swipe::default(), 130.0, 10.0, 0.6, true), Some(Side::Next));
        assert_eq!(swipe(&mut Swipe::default(), -130.0, 10.0, 0.6, true), Some(Side::Out));
        assert_eq!(swipe(&mut Swipe::default(), 130.0, 0.0, 0.6, false), Some(Side::Next));
        let mut s = Swipe::default();
        assert_eq!(swipe(&mut s, -300.0, 0.0, 0.1, false), None);
        assert!(s.offset > -60.0 && !s.armed);
    }

    #[test]
    fn a_short_slow_one_springs_back_and_a_flick_counts() {
        let mut s = Swipe::default();
        assert_eq!(swipe(&mut s, 70.0, 0.0, 0.6, true), None);
        for _ in 0..60 {
            s.settle(1.0 / 60.0, 360.0, false);
        }
        assert_eq!(s.offset, 0.0);
        assert_eq!(swipe(&mut Swipe::default(), 70.0, 0.0, 0.08, true), Some(Side::Next));
    }

    #[test]
    fn a_scroll_is_never_a_swipe_however_it_ends() {
        let mut s = Swipe::default();
        assert_eq!(swipe(&mut s, 100.0, 90.0, 0.1, true), None);
        assert_eq!(swipe(&mut s, 10.0, 200.0, 0.1, true), None);
        // Set out down the list, then sideways.
        s.feed(&[touch(1, TouchPhase::Start, pos2(100.0, 0.0))], 0.0, 360.0, true, |_| true);
        s.feed(&[touch(1, TouchPhase::Move, pos2(102.0, 30.0))], 0.1, 360.0, true, |_| true);
        s.feed(&[touch(1, TouchPhase::Move, pos2(300.0, 30.0))], 0.2, 360.0, true, |_| true);
        assert_eq!(s.feed(&[touch(1, TouchPhase::End, pos2(300.0, 30.0))], 0.21, 360.0, true, |_| true), None);
        assert_eq!(s.offset, 0.0);
    }

    #[test]
    fn a_finger_taken_away_or_brought_back_does_nothing() {
        let mut s = Swipe::default();
        s.feed(&[touch(1, TouchPhase::Start, pos2(100.0, 0.0))], 0.0, 360.0, true, |_| true);
        s.feed(&[touch(1, TouchPhase::Move, pos2(300.0, 0.0))], 0.1, 360.0, true, |_| true);
        assert!(s.armed);
        assert_eq!(s.feed(&[touch(1, TouchPhase::Cancel, pos2(300.0, 0.0))], 0.2, 360.0, true, |_| true), None);
        assert!(!s.held() && !s.armed);
        s.feed(&[touch(1, TouchPhase::Start, pos2(100.0, 0.0))], 1.0, 360.0, true, |_| true);
        s.feed(&[touch(1, TouchPhase::Move, pos2(300.0, 0.0))], 1.5, 360.0, true, |_| true);
        s.feed(&[touch(1, TouchPhase::Move, pos2(110.0, 0.0))], 2.0, 360.0, true, |_| true);
        assert_eq!(s.feed(&[touch(1, TouchPhase::End, pos2(110.0, 0.0))], 2.01, 360.0, true, |_| true), None);
    }

    /// The queue's rows in a real scroll area, on the events a finger makes.
    struct Phone {
        ctx: egui::Context,
        queue: Vec<Entry>,
        in_queue: bool,
        drag: Option<RowDrag>,
        time: f64,
        top: f32,
        row: f32,
        offset: f32,
        clicked: usize,
        acts: Vec<Action>,
        dropped: Vec<Dropped>,
    }

    impl Phone {
        fn new(in_queue: bool) -> Self {
            let ctx = egui::Context::default();
            crate::theme::install_fonts(&ctx, "", &[]);
            let queue = (0..40).map(|i| Entry::from(Track { id: format!("song{i}"), title: format!("Song {i}"), duration: Some(200), ..Default::default() })).collect();
            let mut p = Self { ctx, queue, in_queue, drag: None, time: 0.0, top: 0.0, row: 0.0, offset: 0.0, clicked: 0, acts: vec![], dropped: vec![] };
            // A finger's been here: egui scrolls by dragging once it has seen one.
            p.finger(TouchPhase::Start, pos2(380.0, 590.0));
            p.finger(TouchPhase::End, pos2(380.0, 590.0));
            p.clicked = 0;
            p.rest(30);
            p
        }

        fn frame(&mut self, events: Vec<Event>) {
            let raw = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(390.0, 600.0))), time: Some(self.time), predicted_dt: 1.0 / 60.0, events, ..Default::default() };
            self.time += 1.0 / 60.0;
            let ctx = self.ctx.clone();
            note_pointer(&ctx, &raw.events);
            let list = Id::unique("test-queue");
            let mut output = ctx.run_ui(raw, |ui| {
                let area = egui::ScrollArea::vertical().id_salt("test-scroll").auto_shrink(false).show(ui, |ui| {
                    (self.top, self.row) = (ui.cursor().top(), widgets::row_height(ui));
                    let (queue, drag, acts, clicked, in_queue) = (&self.queue, &mut self.drag, &mut self.acts, &mut self.clicked, self.in_queue);
                    widgets::visible_rows(ui, queue.len(), |ui, i| {
                        let row = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width(), widgets::row_height(ui)));
                        let o = RowOpts { number: None, playlist_number: None, show_album: false, plays_col: false, plays: None, dur_w: 52.0, current: false, playing: false, accent: egui::Color32::RED, time: 0.0, liked: false, added: None, smart_shuffle: false, pick: false, selected: None, focused: None, remove: None, queue_remove: (in_queue && drag.is_none()).then_some(i), album_artists: false, replays: false, hidden: false, artist_col: false, swipe: true, grip: in_queue };
                        // `track_row` asks only on a phone, which this isn't.
                        swiped(ui, row, &queue[i].track, &o, acts);
                        *clicked += usize::from(widgets::track_row(ui, &queue[i].track, &o, acts).clicked());
                        if in_queue {
                            row_drag::handle(ui, drag, list, i, &queue[i], widgets::grip_rect(row));
                        }
                    });
                    row_drag::feedback(ui, drag, list, Rows { top: self.top, first: 0, lowest: 0, end: queue.len(), accent: egui::Color32::RED, spaced: None })
                });
                self.offset = area.state.clamped_offset().y;
                self.dropped.extend(area.inner);
            });
            output.textures_delta.clear();
        }

        fn rest(&mut self, frames: usize) {
            for _ in 0..frames {
                self.frame(vec![]);
            }
        }

        /// As egui-winit sends it.
        fn finger(&mut self, phase: TouchPhase, p: Pos2) {
            let press = |pressed| Event::PointerButton { pos: p, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
            self.frame(match phase {
                TouchPhase::Start => vec![touch(1, phase, p), Event::PointerMoved(p), press(true)],
                TouchPhase::Move => vec![touch(1, phase, p), Event::PointerMoved(p)],
                TouchPhase::End => vec![touch(1, phase, p), press(false), Event::PointerGone],
                TouchPhase::Cancel => vec![touch(1, phase, p), Event::PointerGone],
            });
        }

        fn on_row(&self, i: usize, x: f32) -> Pos2 {
            pos2(x, self.top + i as f32 * self.row + 28.0)
        }

        fn stroke(&mut self, from: Pos2, by: egui::Vec2, end: TouchPhase) {
            self.finger(TouchPhase::Start, from);
            for i in 1..=12 {
                self.finger(TouchPhase::Move, from + by * (i as f32 / 12.0));
            }
            self.finger(end, from + by);
            self.rest(40);
        }

        fn handle(&self, i: usize) -> Pos2 {
            widgets::grip_rect(Rect::from_min_size(pos2(8.0, self.on_row(i, 0.0).y - 28.0), vec2(374.0, self.row))).center()
        }
    }

    #[test]
    fn swiping_a_row_acts_once_without_scrolling_or_playing() {
        let mut p = Phone::new(true);
        p.stroke(p.on_row(3, 100.0), vec2(150.0, 20.0), TouchPhase::End);
        assert!(matches!(p.acts[..], [Action::QueueNext(3)]));
        p.acts.clear();
        p.stroke(p.on_row(5, 250.0), vec2(-150.0, -20.0), TouchPhase::End);
        assert!(matches!(p.acts[..], [Action::QueueRemove(5)]));
        assert_eq!(p.clicked, 0);
        assert!(p.offset < 8.0, "scrolled {}", p.offset);
        assert!(p.drag.is_none());
    }

    #[test]
    fn a_lists_song_plays_next_and_never_comes_out() {
        let mut p = Phone::new(false);
        p.stroke(p.on_row(3, 100.0), vec2(150.0, 0.0), TouchPhase::End);
        assert!(matches!(&p.acts[..], [Action::PlayNext(t)] if t.id == "song3"));
        p.acts.clear();
        p.stroke(p.on_row(3, 300.0), vec2(-250.0, 0.0), TouchPhase::End);
        assert!(p.acts.is_empty());
    }

    #[test]
    fn scrolling_scrolls_and_a_tap_still_plays() {
        let mut p = Phone::new(true);
        p.stroke(p.on_row(6, 100.0), vec2(40.0, -200.0), TouchPhase::End);
        assert!(p.offset >= 189.0, "{}", p.offset);
        assert!(p.acts.is_empty() && p.dropped.is_empty());
        let at = pos2(100.0, 300.0);
        p.finger(TouchPhase::Start, at);
        p.finger(TouchPhase::End, at);
        assert_eq!(p.clicked, 1);
    }

    #[test]
    fn the_handle_moves_a_song_without_scrolling() {
        let mut p = Phone::new(true);
        let from = p.handle(2);
        p.stroke(from, vec2(0.0, 3.0 * p.row + 6.0), TouchPhase::End);
        let [d] = p.dropped.as_slice() else { panic!("{} drops", p.dropped.len()) };
        assert_eq!((d.from, d.gap, d.id.as_str()), (2, 6, "song2"));
        assert_eq!(p.offset, 0.0);
        assert!(p.acts.is_empty() && p.clicked == 0 && p.drag.is_none());
    }

    #[test]
    fn a_finger_resting_on_the_handle_still_moves_it() {
        let mut p = Phone::new(true);
        let from = p.handle(4);
        p.finger(TouchPhase::Start, from);
        p.rest(90);
        assert!(p.drag.is_some());
        let to = from - vec2(0.0, 3.0 * p.row + 6.0);
        p.finger(TouchPhase::Move, to);
        p.finger(TouchPhase::End, to);
        assert_eq!(p.dropped.len(), 1);
        assert_eq!(p.dropped[0].gap, 1);
        assert_eq!((p.offset, p.clicked), (0.0, 0));
    }

    #[test]
    fn the_handle_swiped_sideways_or_taken_away_changes_nothing() {
        let mut p = Phone::new(true);
        let from = p.handle(4);
        p.stroke(from, vec2(-200.0, 0.0), TouchPhase::End);
        p.stroke(from, vec2(0.0, 200.0), TouchPhase::Cancel);
        assert!(p.acts.is_empty() && p.dropped.is_empty() && p.drag.is_none());
    }
}
