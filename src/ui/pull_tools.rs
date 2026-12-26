//! A phone's playlist or album keeps Sort and the find box out of sight until the page is
//! pulled down from its top: they slide out under the buttons, following the finger.

use egui::{Pos2, Rect, Ui, UiBuilder, pos2, vec2};

use crate::theme;

/// The row's height, and the room above it.
const ROW: f32 = 38.0;
const FULL: f32 = ROW + 10.0;
/// A finger moves this far before it counts as pulling.
const SLOP: f32 = 8.0;

#[derive(Clone, Default)]
struct Pull {
    /// The visit this belongs to: another page, or this one again, starts hidden.
    visit: u64,
    /// Pulled out, to stay until the page is left.
    open: bool,
    /// Where a finger that may be pulling went down.
    from: Option<Pos2>,
    pulled: f32,
}

/// How far a finger at `by` from where it went down has pulled the row out, or `None` when
/// it's going some other way: up, or across a row.
fn pulled(by: egui::Vec2) -> Option<f32> {
    if by.length() > SLOP && by.x.abs() > by.y.abs() || by.y < -SLOP {
        return None;
    }
    Some((by.y - SLOP).clamp(0.0, FULL))
}

/// Draws the row `add` makes, or as much of it as is out. `active`: a sort or a search is
/// on, which keeps it in sight. `at_top`: the page is scrolled to its top. `bottom`: how
/// much of the page's foot is under the player. `busy`: something else has the finger.
pub(super) fn show(ui: &mut Ui, visit: impl std::hash::Hash + std::fmt::Debug, active: bool, at_top: bool, bottom: f32, busy: bool, add: impl FnOnce(&mut Ui)) {
    let visit = egui::Id::unique(visit).value();
    let id = egui::Id::unique("pull-tools");
    let ctx = ui.ctx().clone();
    let mut s: Pull = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
    if s.visit != visit {
        s = Pull { visit, ..Pull::default() };
    }
    // One that goes back to the list's own order keeps its place, not to vanish as it's picked.
    s.open |= active;
    if s.open || busy {
        (s.from, s.pulled) = (None, 0.0);
    } else {
        let (pressed, down, at) = ctx.input(|i| (i.pointer.primary_pressed(), i.pointer.primary_down(), i.pointer.latest_pos()));
        if pressed {
            let page = ui.clip_rect().with_max_y(ui.clip_rect().bottom() - bottom);
            s.from = at.filter(|&p| at_top && page.contains(p) && ctx.layer_id_at(p) == Some(ui.layer_id()) && !egui::Popup::is_any_open(&ctx));
        }
        if let (Some(from), Some(at), true) = (s.from, at, down) {
            match pulled(at - from) {
                Some(px) => s.pulled = px,
                None => (s.from, s.pulled) = (None, 0.0),
            }
        } else if !down {
            if s.from.is_some() && s.pulled > FULL / 2.0 {
                s.open = true;
                super::phone::tap(super::phone::Tap::Light);
            }
            (s.from, s.pulled) = (None, 0.0);
        }
    }
    let held = s.from.is_some() && s.pulled > 0.0;
    let target = if s.open { FULL } else { s.pulled };
    // Under the finger it keeps up; let go of, it glides.
    let secs = if held || super::phone::reduce_motion() { 0.0 } else { 0.22 };
    // A row in sight from the start is just there.
    let first = !ctx.data(|d| d.get_temp::<Pull>(id)).is_some_and(|p| p.visit == visit);
    let h = theme::anim(&ctx, ("pull-tools-h", visit), target, if first { 0.0 } else { secs });
    ctx.data_mut(|d| d.insert_temp(id, s));
    if h < 0.5 {
        return;
    }
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), egui::Sense::hover());
    // Slid out from under the buttons: its foot leads.
    let row = Rect::from_min_size(pos2(rect.left(), rect.bottom() - ROW), vec2(rect.width(), ROW));
    let mut child = ui.new_child(UiBuilder::new().max_rect(row));
    child.shrink_clip_rect(rect);
    child.multiply_opacity((h / FULL).clamp(0.0, 1.0));
    child.horizontal(add);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_pull_downwards_brings_the_row_out() {
        assert_eq!(pulled(vec2(0.0, 4.0)), Some(0.0));
        assert_eq!(pulled(vec2(5.0, 30.0)), Some(22.0));
        assert_eq!(pulled(vec2(0.0, 300.0)), Some(FULL));
        assert_eq!(pulled(vec2(40.0, 10.0)), None);
        assert_eq!(pulled(vec2(0.0, -20.0)), None);
    }
}
