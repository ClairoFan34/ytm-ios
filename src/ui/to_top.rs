//! Tapping the tab you're already on takes its page back to the top, as in other iPhone apps.
//! `App::go_tab` asks for it, so any layout of the tabs has it; what draws a tab's page does it.

use egui::style::ScrollAnimation;
use egui::{Align, Rect, Ui, Vec2, vec2};

/// Glides the scroll area being drawn back to its top: at once with animations off or the
/// system's Reduce Motion on. A finger dragging it meanwhile takes over.
pub(super) fn scroll(ui: &Ui) {
    let animation = if crate::theme::anim_off() || reduce_motion() { ScrollAnimation::none() } else { ui.style().scroll_animation };
    // egui leaves an item's spacing above what it aligns to the top.
    let top = ui.min_rect().min + vec2(0.0, ui.spacing().item_spacing.y);
    ui.scroll_to_rect_animation(Rect::from_min_size(top, Vec2::ZERO), Some(Align::TOP), animation);
}

#[cfg(target_os = "ios")]
fn reduce_motion() -> bool {
    #[link(name = "UIKit", kind = "framework")]
    unsafe extern "C" {
        safe fn UIAccessibilityIsReduceMotionEnabled() -> bool;
    }
    UIAccessibilityIsReduceMotionEnabled()
}

#[cfg(not(target_os = "ios"))]
fn reduce_motion() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use egui::{Id, RawInput, Rect, ScrollArea, pos2, vec2};

    /// A frame of a long page at `time`; returns how far it's scrolled.
    fn frame(ctx: &egui::Context, time: f64, offset: Option<f32>, top: bool) -> f32 {
        let mut at = 0.0;
        let input = RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(300.0, 400.0))), time: Some(time), ..Default::default() };
        ctx.run_ui(input, |ui| {
            let mut area = ScrollArea::vertical().id_salt(Id::unique("to-top-test")).auto_shrink(false);
            if let Some(y) = offset {
                area = area.vertical_scroll_offset(y);
            }
            let out = area.show(ui, |ui| {
                ui.allocate_space(vec2(100.0, 3000.0));
                if top {
                    super::scroll(ui);
                }
            });
            at = out.state.clamped_offset().y;
        })
        .textures_delta
        .clear();
        at
    }

    #[test]
    fn a_page_glides_back_to_its_top() {
        let ctx = egui::Context::default();
        frame(&ctx, 0.0, Some(1500.0), false);
        frame(&ctx, 0.1, None, true);
        let mut between = false;
        let mut at = 1500.0;
        for i in 1..60 {
            at = frame(&ctx, 0.1 + f64::from(i) / 60.0, None, false);
            between |= at > 100.0 && at < 1400.0;
        }
        assert!(between, "jumped");
        assert_eq!(at, 0.0);
    }
}
