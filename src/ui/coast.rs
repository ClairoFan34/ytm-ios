//! How a shelf moves under a finger on an iPhone or iPad, as the system's own scrollers do:
//! it keeps the finger's speed when let go and slows down bit by bit, a finger coming down
//! stops it where it is, and it stretches a little past its ends and springs back.
//! With a mouse or on a desktop's touch screen a shelf glides as [`super::widgets`] has it.

use egui::{Context, Id, Rangef};

/// Speed drops by a factor e in this long, seconds: a normal iOS scroller's, and what egui
/// scrolls the pages with. It goes on for the speed it's let go at times this.
const DECAY: f32 = 0.5;
/// Let go past an end, it's back in a few of these, seconds.
const SPRING: f32 = 0.1;
/// Closer than this to where it stops, it's there, points.
const NEAR: f32 = 0.5;
/// How much of a finger's movement the shelf makes just past its end; less further out.
const STRETCH: f32 = 0.55;

/// Whether shelves move this way here.
pub(super) fn on(ctx: &Context) -> bool {
    #[cfg(test)]
    if ctx.data(|d| d.get_temp(Id::unique("coast-test"))).unwrap_or(false) {
        return true;
    }
    let _ = ctx;
    cfg!(target_os = "ios")
}

#[cfg(test)]
pub(super) fn turn_on(ctx: &Context) {
    ctx.data_mut(|d| d.insert_temp(Id::unique("coast-test"), true));
}

/// Something moving by itself or under a finger: where it is, and how fast it goes, in
/// points and points a second.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Coast {
    pub at: f32,
    pub speed: f32,
    /// The frame it was last moved in.
    frame: u64,
}

impl Coast {
    pub fn new(at: f32) -> Self {
        Self { at, speed: 0.0, frame: 0 }
    }

    pub fn going(self, speed: f32) -> Self {
        Self { speed, ..self }
    }

    /// The one kept as `id`, if it was moving a frame ago: one on a page left meanwhile
    /// doesn't go on when the page is back.
    pub fn load(ctx: &Context, id: Id) -> Option<Self> {
        ctx.data(|d| d.get_temp::<Self>(id)).filter(|c| c.frame + 1 >= ctx.cumulative_frame_nr())
    }

    pub fn store(mut self, ctx: &Context, id: Id) {
        self.frame = ctx.cumulative_frame_nr();
        ctx.data_mut(|d| d.insert_temp(id, self));
    }

    /// Whether this frame moved it already: egui can lay a frame out twice.
    pub fn moved(&self, ctx: &Context) -> bool {
        self.frame == ctx.cumulative_frame_nr()
    }

    /// Moves with a finger by `by`, with more and more resistance past the `ends` of a
    /// shelf `width` wide.
    pub fn drag(&mut self, by: f32, ends: Rangef, width: f32) {
        let to = self.at + by;
        let edge = ends.clamp(to);
        self.speed = 0.0;
        // Inside, or on its way back in: with the finger.
        let out = self.at - ends.clamp(self.at);
        if to == edge || out * by < 0.0 {
            self.at = to;
            return;
        }
        // Only what goes past the end is resisted.
        let past = if out == 0.0 { to - edge } else { by };
        let left = (1.0 - out.abs() / width.max(1.0)).clamp(0.0, 1.0);
        self.at = edge + out + past * STRETCH * left * left;
    }

    /// Moves on by itself for `dt` seconds. False once it has stopped.
    pub fn step(&mut self, dt: f32, ends: Rangef) -> bool {
        let edge = ends.clamp(self.at);
        let out = self.at - edge;
        if out != 0.0 {
            // A spring that comes to rest without swinging past.
            let (k, pull) = ((-dt / SPRING).exp(), self.speed + out / SPRING);
            let (out, speed) = ((out + pull * dt) * k, (self.speed - pull * dt / SPRING) * k);
            if out.abs() < NEAR && (speed * SPRING).abs() < NEAR {
                (self.at, self.speed) = (edge, 0.0);
                return false;
            }
            (self.at, self.speed) = (edge + out, speed);
            return true;
        }
        if self.speed.abs() * DECAY < NEAR {
            self.speed = 0.0;
            return false;
        }
        let slower = self.speed * (-dt / DECAY).exp();
        self.at += (self.speed - slower) * DECAY;
        self.speed = slower;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lets `c` go at 60 or 120 frames a second until it stops; where it was each frame.
    fn run(mut c: Coast, hz: f32, max: f32) -> Vec<f32> {
        let mut seen = vec![c.at];
        while c.step(1.0 / hz, Rangef::new(0.0, max)) {
            seen.push(c.at);
            assert!(seen.len() < 2000, "it never stops");
        }
        seen.push(c.at);
        seen
    }

    #[test]
    fn it_slows_down_bit_by_bit_and_goes_as_far_at_any_frame_rate() {
        let c = Coast::new(100.0).going(1200.0);
        let (slow, fast) = (run(c, 60.0, 5000.0), run(c, 120.0, 5000.0));
        assert!((slow.last().unwrap() - 700.0).abs() < 2.0, "{:?}", slow.last());
        assert!((slow.last().unwrap() - fast.last().unwrap()).abs() < 1.0);
        let steps: Vec<f32> = slow.windows(2).map(|w| w[1] - w[0]).collect();
        // The first frame goes as fast as the finger did, and each a little less than the last.
        assert!((steps[0] - 20.0).abs() < 1.0, "{}", steps[0]);
        assert!(steps.windows(2).all(|w| w[1] <= w[0] + 1e-3 && w[0] - w[1] < 1.0), "{steps:?}");
    }

    #[test]
    fn past_an_end_it_springs_back_to_it() {
        let seen = run(Coast::new(900.0).going(2000.0), 60.0, 1000.0);
        let most = seen.iter().copied().fold(0.0, f32::max);
        assert!(most > 1010.0 && most < 1120.0, "{most}");
        assert_eq!(*seen.last().unwrap(), 1000.0);
        let seen = run(Coast::new(-60.0), 60.0, 1000.0);
        assert_eq!(*seen.last().unwrap(), 0.0);
        assert!(seen.len() < 60 && seen.iter().all(|&x| x <= 0.0), "{seen:?}");
    }

    #[test]
    fn a_finger_stretches_it_less_and_less_and_brings_it_straight_back() {
        let mut c = Coast::new(10.0);
        c.drag(-30.0, Rangef::new(0.0, 1000.0), 340.0);
        assert!((c.at + 20.0 * STRETCH).abs() < 0.01, "only what's past the end is resisted: {}", c.at);
        let first = c.at;
        c.drag(-20.0, Rangef::new(0.0, 1000.0), 340.0);
        assert!(c.at < first && first - c.at < 20.0 * STRETCH);
        for _ in 0..200 {
            c.drag(-50.0, Rangef::new(0.0, 1000.0), 340.0);
        }
        assert!(c.at >= -340.0, "{}", c.at);
        let out = c.at;
        c.drag(15.0, Rangef::new(0.0, 1000.0), 340.0);
        assert!((c.at - out - 15.0).abs() < 0.01);
    }

    #[test]
    fn a_shelf_with_nothing_more_to_show_stays_put_once_let_go() {
        let mut c = Coast::new(0.0);
        c.drag(-40.0, Rangef::new(0.0, 0.0), 340.0);
        assert!(c.at < 0.0);
        assert_eq!(*run(c, 60.0, 0.0).last().unwrap(), 0.0);
    }
}
