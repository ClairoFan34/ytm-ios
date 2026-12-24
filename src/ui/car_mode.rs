//! Car mode: one screen of very large buttons, for a phone mounted in a car. It takes the
//! place of everything else until Exit, and the screen stays on while it's up (`logic`).
//! Not CarPlay's screens, which are in `car.rs`.

use egui::{Align2, Color32, CornerRadius, Rect, Sense, Ui, Vec2, pos2, vec2};

use super::widgets::{self, icon_at, named};
use super::{Action, App, fmt_time};
use crate::theme::{self, icon};

const MARGIN: f32 = 16.0;
const GAP: f32 = 12.0;
const EXIT: Vec2 = vec2(128.0, 56.0);
const TEXT_H: f32 = 72.0;
const SEEK_H: f32 = 34.0;
/// Shuffle and Like.
const SECOND_H: f32 = 84.0;
/// A cover smaller than this is left out: the buttons have the room.
const LEAST_COVER: f32 = 80.0;

/// Where everything goes.
#[derive(Debug)]
struct Places {
    exit: Rect,
    cover: Option<Rect>,
    /// The song's title, its artist under it.
    text: Rect,
    seek: Rect,
    prev: Rect,
    play: Rect,
    next: Rect,
    shuffle: Rect,
    like: Rect,
}

/// Upright: cover, song, then the buttons down where a thumb reaches. On its side: the song
/// on the left, the buttons on the right.
fn places(area: Rect) -> Places {
    let inner = area.shrink(MARGIN);
    let wide = inner.width() > inner.height();
    let (song, controls) = if wide {
        let split = inner.left() + inner.width() * 0.34;
        (inner.with_max_x(split - GAP), inner.with_min_x(split + GAP))
    } else {
        (inner, inner)
    };
    let exit = Rect::from_min_size(pos2(inner.right() - EXIT.x, inner.top()), EXIT);
    // From the bottom up.
    let second = controls.with_min_y(controls.bottom() - SECOND_H);
    // On its side the height is short: the seek line shares Exit's row, to leave it to the buttons.
    let main_h = if wide { controls.height() - EXIT.y - SECOND_H - 2.0 * GAP } else { (controls.height() * 0.24).clamp(110.0, 190.0) };
    let main = Rect::from_min_max(pos2(controls.left(), second.top() - GAP - main_h), pos2(controls.right(), second.top() - GAP));
    let seek = if wide {
        Rect::from_min_size(pos2(controls.left(), exit.center().y - SEEK_H / 2.0), vec2(exit.left() - GAP - controls.left(), SEEK_H))
    } else {
        Rect::from_min_max(pos2(controls.left(), main.top() - GAP - SEEK_H), pos2(controls.right(), main.top() - GAP))
    };
    let (text, above) = if wide {
        let text = song.with_min_y(song.bottom() - TEXT_H);
        (text, song.with_max_y(text.top() - GAP))
    } else {
        let text = Rect::from_min_max(pos2(song.left(), seek.top() - GAP - TEXT_H), pos2(song.right(), seek.top() - GAP));
        (text, Rect::from_min_max(pos2(song.left(), exit.bottom() + GAP), pos2(song.right(), text.top() - GAP)))
    };
    let side = above.width().min(above.height());
    let cover = (side >= LEAST_COVER).then(|| Rect::from_center_size(above.center(), Vec2::splat(side)));
    // Play is wider than the two beside it.
    let unit = (main.width() - 2.0 * GAP) / 3.3;
    let prev = Rect::from_min_size(main.min, vec2(unit, main.height()));
    let play = Rect::from_min_size(pos2(prev.right() + GAP, main.top()), vec2(unit * 1.3, main.height()));
    let next = main.with_min_x(play.right() + GAP);
    let half = (second.width() - GAP) / 2.0;
    let shuffle = second.with_max_x(second.left() + half);
    let like = second.with_min_x(second.right() - half);
    Places { exit, cover, text, seek, prev, play, next, shuffle, like }
}

/// A button: a rounded block, lighter while a finger's on it. Dead and dim unless `live`.
fn tile(ui: &mut Ui, rect: Rect, name: &str, fill: Color32, live: bool) -> egui::Response {
    let sense = if live { Sense::click() } else { Sense::hover() };
    let resp = named(ui.interact(rect, ui.scope_id().with(("car-mode", name)), sense), name);
    let fill = if !live {
        Color32::from_gray(22)
    } else if resp.is_pointer_button_down_on() {
        fill.lerp_to_gamma(Color32::GRAY, 0.35)
    } else {
        fill
    };
    ui.painter().rect_filled(rect, CornerRadius::same(24), fill);
    resp
}

/// An icon with a word beside it, centred on the tile.
fn labelled(ui: &Ui, rect: Rect, glyph: char, label: &str, color: Color32) {
    const ICON: f32 = 30.0;
    let text = ui.painter().layout_no_wrap(label.to_owned(), theme::semibold(20.0), color);
    let room = ICON + 10.0 + text.size().x;
    let left = rect.center().x - room / 2.0;
    icon_at(ui, pos2(left + ICON / 2.0, rect.center().y), glyph, ICON, color);
    ui.painter().galley(pos2(left + ICON + 10.0, rect.center().y - text.size().y / 2.0), text, color);
}

pub(super) fn show(app: &mut App, ui: &mut Ui, now: f64) {
    ui.painter().rect_filled(ui.ctx().viewport_rect(), 0.0, Color32::BLACK);
    let p = places(ui.max_rect());
    let grey = Color32::from_gray(38);
    let dim = Color32::from_gray(170);
    let off = Color32::from_gray(80);
    let accent = app.accent_color();

    let exit = tile(ui, p.exit, crate::tr!("player-car-mode-exit"), grey, true);
    labelled(ui, p.exit, icon::X, crate::tr!("player-car-mode-exit"), Color32::WHITE);
    if exit.clicked() {
        app.car_mode = false;
    }

    let song = app.current().cloned();
    let live = song.is_some();
    let mid = p.text.center().x;
    let line = |ui: &Ui, y: f32, text: &str, font: egui::FontId, color: Color32| {
        let g = widgets::galley_based(ui, text, font, color, p.text.width(), widgets::ui_base());
        ui.painter().galley(pos2(mid - g.size().x / 2.0, y), g, color);
    };
    if let Some(t) = &song {
        if let Some(art) = p.cover {
            let px = (art.width() * ui.ctx().pixels_per_point()) as u32;
            widgets::paint_song_cover_shown(ui, art, t, 16.0, px);
        }
        line(ui, p.text.top(), &t.title, theme::semibold(30.0), Color32::WHITE);
        line(ui, p.text.top() + 44.0, &t.artist_line(), theme::regular(20.0), dim);
    } else {
        line(ui, p.text.top() + 18.0, crate::tr!("player-nothing-playing"), theme::semibold(26.0), dim);
    }

    // Where the song is: to glance at, not to drag.
    let status = &app.audio.status;
    let total = status.duration().map(|d| d.as_secs_f32()).or(song.as_ref().and_then(|t| t.duration).map(|d| d as f32)).unwrap_or(0.0);
    let pos = status.position_smooth().as_secs_f32().min(total.max(0.0));
    if live {
        let bar = Rect::from_min_size(p.seek.min, vec2(p.seek.width(), 8.0));
        ui.painter().rect_filled(bar, 4.0, grey);
        if total > 0.0 {
            ui.painter().rect_filled(bar.with_max_x(egui::lerp(bar.x_range(), pos / total)), 4.0, accent);
        }
        ui.painter().text(pos2(bar.left(), bar.bottom() + 6.0), Align2::LEFT_TOP, fmt_time(pos as u32), theme::regular(17.0), dim);
        ui.painter().text(pos2(bar.right(), bar.bottom() + 6.0), Align2::RIGHT_TOP, fmt_time(total as u32), theme::regular(17.0), dim);
    }

    let white = if live { Color32::WHITE } else { off };
    let prev = tile(ui, p.prev, crate::tr!("ui-previous"), grey, live);
    icon_at(ui, p.prev.center(), icon::SKIP_BACK, p.prev.size().min_elem() * 0.48, white);
    let next = tile(ui, p.next, crate::tr!("ui-next"), grey, live);
    icon_at(ui, p.next.center(), icon::SKIP_FORWARD, p.next.size().min_elem() * 0.48, white);

    let playing = app.playing();
    let name = if playing { crate::tr!("ui-pause") } else { crate::tr!("ui-play") };
    let play = tile(ui, p.play, name, Color32::WHITE, live);
    let (c, r) = (p.play.center(), p.play.size().min_elem() * 0.24);
    let glyph = if live { Color32::BLACK } else { off };
    if app.buffering {
        let turn = now as f32 * 6.0;
        let arc = (0..20).map(|i| c + vec2((turn + i as f32 * 0.22).cos(), (turn + i as f32 * 0.22).sin()) * r);
        ui.painter().add(egui::Shape::line(arc.collect(), egui::Stroke::new(5.0, glyph)));
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
    } else if playing {
        widgets::pause_bars(ui, c, r, glyph);
    } else {
        widgets::play_triangle(ui, c, r, glyph);
    }

    let shuffled = app.queue.shuffled();
    let shuffle = tile(ui, p.shuffle, crate::tr!("ui-shuffle"), grey, live);
    let color = if live && shuffled { accent } else { white };
    labelled(ui, p.shuffle, icon::SHUFFLE, crate::tr!("ui-shuffle"), color);
    if live && shuffled {
        ui.painter().rect_stroke(p.shuffle, CornerRadius::same(24), egui::Stroke::new(2.5, accent), egui::StrokeKind::Inside);
    }

    let liked = live && app.heard_liked();
    let label = if liked { crate::tr!("player-car-mode-liked") } else { crate::tr!("ui-like") };
    let like = tile(ui, p.like, crate::tr!("ui-like"), grey, live);
    labelled(ui, p.like, icon::HEART, label, if liked { accent } else { white });
    if liked {
        ui.painter().rect_stroke(p.like, CornerRadius::same(24), egui::Stroke::new(2.5, accent), egui::StrokeKind::Inside);
    }

    if prev.clicked() {
        app.prev();
    }
    if play.clicked() {
        app.toggle();
    }
    if next.clicked() {
        app.next();
    }
    if shuffle.clicked() {
        app.toggle_shuffle();
    }
    if like.clicked() {
        // As the player's heart does: a song version standing in for a music video too.
        if let Some(t) = app.playing_track().cloned() {
            let action = app.heard_like_action(!liked).unwrap_or(Action::Like(t, !liked));
            app.actions.push(action);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What's left of iPhone screens inside the status bar and home indicator, both ways up,
    /// from the smallest that runs iOS 17 to the largest.
    const SCREENS: [(f32, f32); 7] = [(750.0, 305.0), (375.0, 647.0), (667.0, 355.0), (390.0, 763.0), (750.0, 369.0), (440.0, 860.0), (832.0, 419.0)];

    #[test]
    fn the_buttons_are_huge_and_nothing_overlaps() {
        for (w, h) in SCREENS {
            let area = Rect::from_min_size(pos2(0.0, 0.0), vec2(w, h));
            let p = places(area);
            let buttons = [p.prev, p.play, p.next, p.shuffle, p.like];
            for r in buttons {
                assert!(r.width() >= 80.0 && r.height() >= 80.0, "{w}x{h}: {r:?}");
            }
            let mut all = vec![p.exit, p.text, p.seek];
            all.extend(buttons);
            all.extend(p.cover);
            for (i, a) in all.iter().enumerate() {
                assert!(area.contains_rect(*a), "{w}x{h}: {a:?} off the screen");
                for b in &all[i + 1..] {
                    assert!(!a.shrink(0.5).intersects(*b), "{w}x{h}: {a:?} over {b:?}");
                }
            }
        }
    }
}
