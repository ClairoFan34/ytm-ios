//! The photo at the top of an artist's page on a phone: all of it, at its own shape, below the
//! search box, its edges softened into the page, with nothing over it but the name at its foot.
//! YouTube lists only a 2.4:1 cut of it, so it's asked for again without the cut.

use egui::{Color32, Rect, Ui, lerp, pos2, vec2};

use crate::model::Thumb;
use crate::theme;

/// The longest side asked for, pixels: a phone's width and a little over.
const ASK: u32 = 1440;
/// Its shape until it has loaded and says what it is.
const UNKNOWN: f32 = 4.0 / 3.0;
/// The name, numbers and two rows of buttons beside the photo on a phone on its side.
const BESIDE_H: f32 = 176.0;
/// How far up from its foot an upright phone's photo has the name and numbers over it.
const UNDER: f32 = 40.0;

/// Where the header's words go.
pub(super) struct Header {
    /// The name's left end, at the bottom of its line.
    pub name: egui::Pos2,
    /// The room the name has, across.
    pub name_room: f32,
    /// The subscribers' left end, at the bottom of their line.
    pub numbers: egui::Pos2,
    /// On a phone on its side, where the buttons go: in the column beside the photo.
    pub buttons: Option<Rect>,
}

/// How far each side of the photo takes to fade to nothing, points.
#[derive(Clone, Copy)]
struct Fade {
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
}

/// Draws the photo, takes its room on the page, and says where the words go.
pub(super) fn header(ui: &mut Ui, banner: &[Thumb], accent: Color32, scrolled: f32) -> Header {
    let screen = ui.ctx().content_rect();
    let from = ui.cursor().min;
    let width = ui.available_width();
    let picture = banner.iter().max_by_key(|t| t.width).map(|t| picture(ui, &t.url));
    let (aspect, native) = picture.as_ref().map_or((UNKNOWN, f32::INFINITY), |p| (p.aspect, p.native));
    // Twice its own pixels is as far as a small photo goes.
    let widest = native * 2.0 / ui.ctx().pixels_per_point();
    let has = picture.is_some();
    if super::phone::sideways() {
        // Beside the name and buttons, so it stands whole on a screen with little height.
        // All that shows between the search box and the bar while the page is at its top.
        let above = from.y + scrolled - screen.top();
        let tallest = (screen.height() - super::phone::bar_h() - above).max(160.0);
        let w = if has { (tallest * aspect).min((screen.right() - from.x) * 0.66).min(widest) } else { width };
        let h = if has { w / aspect } else { 130.0 };
        let img = Rect::from_min_size(pos2(screen.right() - w, from.y), vec2(w, h));
        let fade = Fade { left: (w * 0.34).min(170.0), right: 28.0, top: 18.0, bottom: (h * 0.34).clamp(40.0, 100.0) };
        draw(ui, picture, img, fade, accent);
        let column = if has { img.left() + fade.left * 0.5 - from.x } else { width * 0.6 }.max(220.0);
        let height = h.max(BESIDE_H);
        ui.allocate_exact_size(vec2(width, height), egui::Sense::hover());
        // Name, numbers and buttons as one block, halfway down the photo.
        let top = from.y + ((h - BESIDE_H) / 2.0).max(0.0);
        let left = from.x + 4.0;
        Header {
            name: pos2(left, top + 44.0),
            name_room: column - 16.0,
            numbers: pos2(left, top + 68.0),
            buttons: Some(Rect::from_min_size(pos2(from.x, top + 82.0), vec2(column, 96.0))),
        }
    } else {
        let tallest = screen.height() * 0.75;
        let w = if has { screen.width().min(widest).min(tallest * aspect) } else { screen.width() };
        let h = if has { w / aspect } else { 180.0 };
        let img = Rect::from_min_size(pos2(screen.center().x - w / 2.0, from.y), vec2(w, h));
        // Narrower than the screen (tall, or small), its sides fade too.
        let side = if w < screen.width() - 1.0 { 36.0 } else { 0.0 };
        // It starts below the search box, with a short fade at its top and a longer one at its foot.
        let fade = Fade { left: side, right: side, top: (h * 0.1).clamp(18.0, 30.0), bottom: (h * 0.22).clamp(44.0, 96.0) };
        draw(ui, picture, img, fade, accent);
        // The name sits on the faded foot, the numbers and buttons under the photo.
        let name_top = (img.bottom() - UNDER).max(from.y);
        let left = from.x + 4.0;
        ui.allocate_exact_size(vec2(width, name_top + 74.0 - from.y), egui::Sense::hover());
        Header {
            name: pos2(left, name_top + 44.0),
            name_room: width - 8.0,
            numbers: pos2(left, name_top + 68.0),
            buttons: None,
        }
    }
}

struct Picture {
    /// What's loaded, if it has: its texture and the part of it across that isn't a plain bar.
    texture: Option<(egui::TextureId, egui::Rangef)>,
    aspect: f32,
    /// Its own width, pixels.
    native: f32,
}

/// The whole of the picture listed at `url`, or the listed cut of it if that can't be had.
fn picture(ui: &Ui, url: &str) -> Picture {
    let ctx = ui.ctx();
    let whole = crate::model::sized_for(url, ASK, true);
    let size_hint = vec2(ASK as f32, ASK as f32) / ctx.pixels_per_point();
    let load = |url: &str| egui::Image::new(url.to_owned()).load_for_size(ctx, size_hint);
    let mut shown = whole.clone();
    let mut poll = load(&shown);
    if poll.is_err() && shown != url {
        shown = url.to_owned();
        poll = load(&shown);
    }
    // Kept once known, so the page doesn't move again if the picture's dropped and reloaded.
    let id = egui::Id::unique(("artist-photo", url));
    match poll {
        Ok(egui::load::TexturePoll::Ready { texture }) => {
            let inside = crate::images::inside_bars(ctx, &shown);
            let native = texture.size.x * inside.span();
            let aspect = native / texture.size.y.max(1.0);
            ctx.data_mut(|d| d.insert_temp(id, (aspect, native)));
            Picture { texture: Some((texture.id, inside)), aspect, native }
        }
        _ => {
            ctx.request_repaint_after(std::time::Duration::from_millis(66));
            let (aspect, native) = ctx.data(|d| d.get_temp(id)).unwrap_or((UNKNOWN, f32::INFINITY));
            Picture { texture: None, aspect, native }
        }
    }
}

/// The photo, or with none a wash of the page's accent, fading out as `fade` says. It may
/// reach past the page's margins, to the screen's edges.
fn draw(ui: &Ui, picture: Option<Picture>, img: Rect, fade: Fade, accent: Color32) {
    let mut painter = ui.painter().clone();
    let clip = painter.clip_rect();
    painter.set_clip_rect(Rect::from_x_y_ranges(ui.ctx().content_rect().x_range(), clip.y_range()));
    match picture.map(|p| p.texture) {
        Some(Some((texture, inside))) => {
            let mut mesh = faded(img, fade, Color32::WHITE, |u, v| pos2(lerp(inside.min..=inside.max, u), v));
            mesh.texture_id = texture;
            painter.add(mesh);
        }
        // Loading.
        Some(None) => {
            painter.add(faded(img, fade, theme::glass_panel(0.07), |_, _| egui::epaint::WHITE_UV));
        }
        None => {
            let fade = Fade { left: 0.0, right: 0.0, top: 40.0, bottom: img.height() * 0.7 };
            painter.add(faded(img, fade, theme::with_alpha(accent, 0.3), |_, _| egui::epaint::WHITE_UV));
        }
    }
}

/// A grid over `rect` whose colour goes from `tint` to nothing toward the faded sides;
/// `uv` gives the texture's spot for a place in it, both 0 to 1.
fn faded(rect: Rect, fade: Fade, tint: Color32, uv: impl Fn(f32, f32) -> egui::Pos2) -> egui::Mesh {
    const STEPS: u32 = 8;
    // Lines close together through each fade, for its curve; none needed in the middle.
    let lines = |len: f32, lead: f32, trail: f32| {
        let mut at: Vec<f32> = (0..=STEPS).map(|i| lead.min(len) * i as f32 / STEPS as f32).collect();
        at.extend((0..=STEPS).map(|i| len - trail.min(len) * (STEPS - i) as f32 / STEPS as f32));
        at.sort_by(f32::total_cmp);
        at.dedup_by(|a, b| (*a - *b).abs() < 0.01);
        at
    };
    let across = lines(rect.width(), fade.left, fade.right);
    let down = lines(rect.height(), fade.top, fade.bottom);
    let mut mesh = egui::Mesh::default();
    for &y in &down {
        for &x in &across {
            let a = ramp(x, fade.left) * ramp(rect.width() - x, fade.right) * ramp(y, fade.top) * ramp(rect.height() - y, fade.bottom);
            mesh.vertices.push(egui::epaint::Vertex {
                pos: rect.min + vec2(x, y),
                uv: uv(x / rect.width(), y / rect.height()),
                color: tint.gamma_multiply(a),
            });
        }
    }
    let n = across.len() as u32;
    for row in 0..down.len() as u32 - 1 {
        for col in 0..n - 1 {
            let i = row * n + col;
            mesh.add_triangle(i, i + 1, i + n);
            mesh.add_triangle(i + 1, i + n + 1, i + n);
        }
    }
    mesh
}

/// How much shows `from` points inside a side that fades over `over`: none at the edge,
/// all of it past the fade, easing in and out between.
fn ramp(from: f32, over: f32) -> f32 {
    if over <= 0.0 {
        return 1.0;
    }
    let t = (from / over).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::{Fade, faded, ramp};
    use egui::{Color32, Rect, pos2, vec2};

    #[test]
    fn a_faded_side_runs_out_and_the_rest_shows() {
        assert_eq!((ramp(0.0, 50.0), ramp(50.0, 50.0), ramp(0.0, 0.0)), (0.0, 1.0, 1.0));
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(200.0, 100.0));
        let mesh = faded(rect, Fade { left: 0.0, right: 0.0, top: 0.0, bottom: 40.0 }, Color32::WHITE, pos2);
        assert!(mesh.is_valid());
        for v in &mesh.vertices {
            match v.pos.y {
                y if y >= 100.0 => assert_eq!(v.color.a(), 0),
                y if y <= 60.0 => assert_eq!(v.color.a(), 255),
                _ => {}
            }
        }
    }
}
