//! Back to where a page was left, on a phone. egui keeps each page's scroll position, but
//! only within what the page is long: one that has to load again is short meanwhile, and
//! would come back at its top.

use egui::scroll_area::State;
use egui::{Context, Id, Ui};

/// What of the page is still to come.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Coming {
    /// Nothing's here yet: a skeleton, or a retry.
    Nothing,
    /// It's here in part, and grows.
    More,
    All,
}

#[derive(Default)]
pub(super) struct ScrollBack {
    /// The page's scroll area and when it was gone to.
    page: Option<(Id, f64)>,
    /// How far it was scrolled when left, until it's there again.
    left_at: Option<f32>,
    /// It's long enough now: scrolled there on the next frame.
    ready: bool,
}

impl ScrollBack {
    /// Before the page is drawn, in the scroll area `salt`; `arrived` is when it was gone
    /// to (negative on the frame that did). Returns where to scroll it to, once.
    pub(super) fn before(&mut self, ui: &Ui, salt: Id, arrived: f64) -> Option<f32> {
        let here = self.page.is_some_and(|(id, at)| id == salt && (at == arrived || at < 0.0));
        self.page = Some((salt, arrived));
        if !here {
            // The scroll area's own id: egui makes a salt of what it's given first.
            let state = State::load(ui.ctx(), ui.make_persistent_id(egui::IdSalt::new(salt)));
            self.left_at = state.map(|s| s.clamped_offset().y).filter(|y| *y >= 1.0);
            self.ready = false;
        }
        if std::mem::take(&mut self.ready) { self.left_at.take() } else { None }
    }

    /// Where it is now is where it's to be: not back to where it was left.
    pub(super) fn stay(&mut self) {
        self.left_at = None;
        self.ready = false;
    }

    /// After it: `room` is how far it can scroll now.
    pub(super) fn after(&mut self, ctx: &Context, state: &State, room: f32, coming: Coming) {
        let Some(y) = self.left_at.filter(|_| coming != Coming::Nothing) else { return };
        // Scrolled by hand meanwhile: that's where it stays.
        let by_hand = ctx.input(|i| i.pointer.any_down() || i.smooth_scroll_delta().y != 0.0);
        if by_hand || (state.clamped_offset().y - y).abs() < 1.0 {
            self.left_at = None;
        } else if room >= y || coming == Coming::All {
            self.left_at = Some(y.min(room)).filter(|y| *y >= 1.0);
            self.ready = true;
            ctx.request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Coming, ScrollBack};
    use egui::{Event, Id, RawInput, Rect, ScrollArea, pos2, vec2};

    /// A frame of the page `name`, `height` long on a 400 point screen, as `pages::page`
    /// draws it. Returns how far it's scrolled.
    fn frame(ctx: &egui::Context, back: &mut ScrollBack, name: &str, arrived: f64, height: f32, coming: Coming, events: Vec<Event>) -> f32 {
        let mut at = 0.0;
        let input = RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(300.0, 400.0))), events, ..Default::default() };
        ctx.run_ui(input, |ui| {
            let salt = Id::unique(("page", name));
            let mut area = ScrollArea::vertical().id_salt(salt).auto_shrink(false);
            if let Some(y) = back.before(ui, salt, arrived) {
                area = area.vertical_scroll_offset(y);
            }
            let out = area.show(ui, |ui| ui.allocate_space(vec2(100.0, height)));
            at = out.state.clamped_offset().y;
            back.after(ui.ctx(), &out.state, out.content_size.y - out.inner_rect.height(), coming);
        })
        .textures_delta
        .clear();
        at
    }

    /// Page a, left 1500 points down, then page b.
    fn left_a() -> (egui::Context, ScrollBack) {
        let (ctx, mut back) = (egui::Context::default(), ScrollBack::default());
        let _ = frame(&ctx, &mut back, "a", 1.0, 3000.0, Coming::All, vec![]);
        back.left_at = Some(1500.0);
        back.ready = true;
        assert_eq!(frame(&ctx, &mut back, "a", 1.0, 3000.0, Coming::All, vec![]), 1500.0);
        assert_eq!(frame(&ctx, &mut back, "b", 2.0, 3000.0, Coming::All, vec![]), 0.0);
        (ctx, back)
    }

    #[test]
    fn a_page_that_loads_again_is_back_where_it_was_left() {
        let (ctx, mut back) = left_a();
        // Drawn first in the frame that went back, before that's stamped with its time.
        for at in [-1.0, 3.0, 3.0, 3.0] {
            assert!(frame(&ctx, &mut back, "a", at, 500.0, Coming::Nothing, vec![]) <= 100.0);
        }
        // The first songs aren't that long yet.
        frame(&ctx, &mut back, "a", 3.0, 1000.0, Coming::More, vec![]);
        frame(&ctx, &mut back, "a", 3.0, 2500.0, Coming::More, vec![]);
        assert_eq!(frame(&ctx, &mut back, "a", 3.0, 3000.0, Coming::All, vec![]), 1500.0);
        assert_eq!(back.left_at, None);
    }

    #[test]
    fn a_page_still_here_or_shorter_now() {
        let (ctx, mut back) = left_a();
        assert_eq!(frame(&ctx, &mut back, "a", 3.0, 3000.0, Coming::All, vec![]), 1500.0, "at once, with nothing to load");
        assert_eq!(back.left_at, None);
        let (ctx, mut back) = left_a();
        frame(&ctx, &mut back, "a", 3.0, 500.0, Coming::Nothing, vec![]);
        frame(&ctx, &mut back, "a", 3.0, 1200.0, Coming::All, vec![]);
        assert_eq!(frame(&ctx, &mut back, "a", 3.0, 1200.0, Coming::All, vec![]), 800.0, "its end");
    }

    #[test]
    fn a_finger_on_it_meanwhile_keeps_it_where_it_is() {
        let (ctx, mut back) = left_a();
        frame(&ctx, &mut back, "a", 3.0, 500.0, Coming::Nothing, vec![]);
        let p = pos2(50.0, 50.0);
        let press = Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() };
        frame(&ctx, &mut back, "a", 3.0, 1000.0, Coming::More, vec![Event::PointerMoved(p), press]);
        assert_eq!(back.left_at, None);
    }
}
