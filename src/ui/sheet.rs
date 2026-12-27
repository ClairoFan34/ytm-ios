//! A phone's menus and dialogs: one sheet for them all, that slides up from the window's
//! bottom edge. It closes by a swipe down, a tap on the dimmed page above it, or a pick, and
//! slides back out as it was last drawn, so whoever draws it only has to stop. A menu over a
//! menu (Sleep timer in Now playing's) is a second sheet over the first. On a phone's side it
//! is as wide as a phone held up, in the middle, and may take nearly all the height.
//!
//! What it holds is one scroll. A swipe down closes the sheet only from the top of it; from
//! further down it scrolls back up. [`head`] and [`foot`] pin what goes above and below it: the
//! song a menu is for, a dialog's buttons.

use egui::scroll_area::{DragScroll, ScrollSource};
use std::cell::RefCell;
use std::sync::Arc;

use egui::emath::TSTransform;
use egui::epaint::ClippedShape;
use egui::{Align, Color32, CornerRadius, Id, LayerId, Layout, Order, Pos2, Rect, Response, Sense, Ui, UiBuilder, Vec2, pos2, vec2};

use super::{notes, widgets};
use crate::model::{Card, Track};
use crate::theme;

/// How tall a row of a menu is, for a finger.
pub(super) const ROW: f32 = 50.0;
/// The strip along the top with the grab handle.
const GRAB: f32 = 22.0;
/// Under the last row, above the home indicator or the keyboard.
const PAD: f32 = 10.0;
/// As wide as it gets on a phone's side.
const WIDE: f32 = 480.0;
/// With less height than this for everything (a phone on its side, typing), nothing is
/// pinned: head and buttons scroll with the rest.
const TIGHT: f32 = 250.0;
const IN: f64 = 0.30;
const OUT: f64 = 0.22;
/// A pull further than this lets go of the sheet, or as much of it if it's a short one.
const FAR: f32 = 140.0;
/// A flick faster than this does too, points a second.
const FLICK: f32 = 700.0;

/// One sheet, between frames.
#[derive(Clone)]
struct Sheet {
    id: Id,
    /// The pass it was last drawn in, and first: the second tells one opening from the next.
    pass: u64,
    serial: u64,
    /// When it started up, once it has been measured.
    shown_at: Option<f64>,
    head: f32,
    foot: f32,
    body: f32,
    scroll: f32,
    /// How far down a finger has it, or it still is on its way back from there.
    pulled: f32,
    back: Option<(f64, f32)>,
    press: Option<Press>,
    /// What the keyboard covered last frame.
    covered: f32,
    /// What it held as it opened, and whether that has changed since.
    first: Option<u64>,
    unsaved: bool,
    /// Whether it's asking about that.
    asking: bool,
    /// What it looked like, for sliding out, and since when it has been.
    ghost: Option<Ghost>,
    left: Option<f64>,
}

/// A finger down on the sheet.
#[derive(Clone, Copy)]
struct Press {
    at: Pos2,
    /// The scroll was at its top then.
    top: bool,
    /// It went up or sideways first, or something in the sheet took it.
    other: bool,
    /// It pulls the sheet, from this height.
    pulls: Option<f32>,
    speed: f32,
}

#[derive(Clone)]
struct Ghost {
    shapes: Arc<Vec<ClippedShape>>,
    top: f32,
    dim: f32,
}

impl Sheet {
    fn new(id: Id, pass: u64) -> Self {
        Self {
            id,
            pass,
            serial: pass,
            shown_at: None,
            head: 0.0,
            foot: 0.0,
            body: 0.0,
            scroll: 0.0,
            pulled: 0.0,
            back: None,
            press: None,
            covered: 0.0,
            first: None,
            unsaved: false,
            asking: false,
            ghost: None,
            left: None,
        }
    }
}

type Sheets = Vec<Sheet>;

fn sheets<R>(ctx: &egui::Context, f: impl FnOnce(&mut Sheets) -> R) -> R {
    ctx.data_mut(|d| f(d.get_temp_mut_or_default::<Sheets>(Id::unique("sheets"))))
}

/// The sheet being drawn, for what it holds. Sheets draw inside one another, so a stack.
#[derive(Clone, Copy)]
struct Current {
    layer: LayerId,
    serial: u64,
    panel: Rect,
    head: Pos2,
    foot: Pos2,
    width: f32,
    tight: bool,
    /// A click on anything in it closes it.
    by_click: bool,
    head_h: f32,
    foot_h: f32,
    /// This frame's click opened a menu over it, so doesn't close it.
    kept: bool,
    /// Doesn't get shorter as what it holds does.
    steady: bool,
    holds: Option<u64>,
}

thread_local! {
    static STACK: RefCell<Vec<Current>> = const { RefCell::new(Vec::new()) };
}

/// Takes a sheet off the stack however its drawing ends.
struct Drawing;

impl Drop for Drawing {
    fn drop(&mut self) {
        STACK.with_borrow_mut(|s| s.pop());
    }
}

fn current(ui: &Ui) -> Option<Current> {
    STACK.with_borrow(|s| s.last().filter(|c| c.layer == ui.layer_id()).copied())
}

fn change(f: impl FnOnce(&mut Current)) {
    STACK.with_borrow_mut(|s| {
        if let Some(c) = s.last_mut() {
            f(c);
        }
    });
}

/// Whether menus and dialogs are sheets here: on a phone.
pub(super) fn on(ctx: &egui::Context) -> bool {
    #[cfg(test)]
    if ctx.data(|d| d.get_temp(Id::unique("sheets-test"))).unwrap_or(false) {
        return true;
    }
    let _ = ctx;
    super::phone::on()
}

/// Whether `ui` is in a sheet.
pub(super) fn inside(ui: &Ui) -> bool {
    current(ui).is_some()
}

/// Whether a sheet is up: what's behind it takes no swipes.
pub(super) fn any_open(ctx: &egui::Context) -> bool {
    let pass = ctx.cumulative_pass_nr();
    sheets(ctx, |all| all.iter().any(|s| s.pass + 1 >= pass))
}

fn still() -> bool {
    theme::anim_off() || super::phone::reduce_motion()
}

struct Shown<R> {
    inner: R,
    response: Response,
    /// Swiped down, or a tap above it.
    dismissed: bool,
    /// Something in it was picked.
    picked: bool,
}

struct Kind {
    menu: bool,
    by_click: bool,
    /// Over another sheet.
    over: bool,
}

/// Draws the sheet `id`, open until this isn't called.
fn show<R>(ctx: &egui::Context, id: Id, kind: &Kind, add: impl FnOnce(&mut Ui) -> R) -> Shown<R> {
    let (all, inside) = (ctx.viewport_rect(), ctx.content_rect());
    let (now, pass) = (ctx.input(|i| i.time), ctx.cumulative_pass_nr());
    let still = still();
    let mut s = sheets(ctx, |v| v.iter().find(|s| s.id == id && s.pass + 1 >= pass && s.left.is_none()).cloned()).unwrap_or_else(|| Sheet::new(id, pass));
    s.pass = pass;

    // How much room there is, over the keyboard as it comes up.
    let covered = super::phone::keyboard_covers(ctx);
    let lift = if still { covered } else { ctx.animate_value_with_time(id.with("keyboard"), covered, 0.25) };
    let sideways = all.width() > all.height();
    let floor = inside.bottom() - lift;
    let ceiling = inside.top() + if sideways { 8.0 } else { 28.0 };
    let room = floor - PAD - ceiling - GRAB;
    let tight = room < TIGHT;
    let measured = s.body > 0.0;
    let most = (room - s.head - s.foot).max(80.0);
    let body_h = if measured { s.body.min(most) } else { most };
    let height = GRAB + s.head + body_h + s.foot + PAD + all.bottom() - floor;

    if measured && s.shown_at.is_none() {
        s.shown_at = Some(now);
    }
    let up = match s.shown_at {
        None => 0.0,
        Some(_) if still => 1.0,
        Some(at) => theme::ease_out(((now - at) / theme::secs(IN)) as f32),
    };
    if let Some((at, from)) = s.back {
        let t = if still { 1.0 } else { theme::ease_out(((now - at) / theme::secs(OUT)) as f32) };
        s.pulled = from * (1.0 - t);
        if t >= 1.0 {
            s.back = None;
        }
    }
    if up < 1.0 || s.back.is_some() || lift != covered {
        ctx.request_repaint();
    }
    let ppp = ctx.pixels_per_point();
    let top = ((all.bottom() - height * up + s.pulled) * ppp).round() / ppp;
    let across = if sideways {
        let w = WIDE.min(inside.width() - 16.0);
        egui::Rangef::new(inside.center().x - w / 2.0, inside.center().x + w / 2.0)
    } else {
        all.x_range()
    };
    let panel = Rect::from_x_y_ranges(across, top..=top + height);
    let dim = if kind.over { 0.35 } else { 0.55 } * up * (1.0 - (s.pulled / height.max(1.0)).clamp(0.0, 1.0));
    let side = if kind.menu { 8.0 } else { 22.0 };
    let content = Rect::from_min_max(pos2(panel.left() + side, top + GRAB), pos2(panel.right() - side, top + GRAB + s.head + body_h + s.foot));
    let body = Rect::from_min_size(content.min + vec2(0.0, s.head), vec2(content.width(), body_h));
    let ground = id.with("ground");

    let area = egui::Area::new(id).order(Order::Foreground).fixed_pos(all.min).constrain(false).fade_in(false).sense(Sense::hover());
    let layer = area.layer();
    if !kind.menu {
        ctx.memory_mut(|m| m.set_modal_layer(layer));
    }
    let shown = area.show(ctx, |ui| {
        ui.set_clip_rect(all);
        ui.allocate_rect(all, Sense::hover());
        // Over everything, so a touch above the sheet only closes it: what's under it is
        // neither pressed nor scrolled.
        let above = ui.interact(all, id.with("above"), Sense::click_and_drag());
        ui.painter().rect_filled(all, 0.0, theme::shade(dim));
        let start = ctx.graphics(|g| g.get(layer).map_or(0, |l| l.next_idx().0));
        ui.interact(panel, ground, Sense::click_and_drag());
        surface(ui, panel, all);

        STACK.with_borrow_mut(|v| {
            v.push(Current {
                layer,
                serial: s.serial,
                panel: panel.intersect(all),
                head: content.min,
                foot: body.left_bottom(),
                width: content.width(),
                tight,
                by_click: kind.by_click,
                head_h: 0.0,
                foot_h: 0.0,
                kept: false,
                steady: false,
                holds: None,
            });
        });
        let _drawing = Drawing;
        let layout = if kind.menu { Layout::top_down_justified(Align::Min) } else { Layout::top_down(Align::Min) };
        let mut inner = ui.new_child(UiBuilder::new().id_salt("sheet").max_rect(body).layout(layout).closable());
        if kind.menu {
            egui::containers::menu::menu_style(inner.style_mut());
        }
        // Its bar shows without a touch, or a last row that just fits looks like the end.
        inner.spacing_mut().scroll.dormant_handle_opacity = 0.4;
        let pulls = s.press.is_some_and(|p| p.pulls.is_some());
        // By a finger from the first touch on, not only once egui has seen one.
        let source = if pulls { ScrollSource::NONE } else { ScrollSource { drag: DragScroll::Always, ..ScrollSource::default() } };
        let scroll = egui::ScrollArea::vertical().id_salt("sheet-body").max_height(body_h).min_scrolled_height(body_h).auto_shrink([false, true]).scroll_source(source);
        let typing = covered != s.covered || lift != covered;
        let out = scroll.show(&mut inner, |ui| {
            let out = add(ui);
            // The field being typed in stays in view as the keyboard comes up.
            if typing && let Some(field) = ui.memory(|m| m.focused()).and_then(|f| ctx.read_response(f)).filter(|r| r.layer_id == layer) {
                ui.scroll_to_rect(field.rect.expand(12.0), None);
            }
            out
        });
        let cur = current(ui).expect("the sheet being drawn");
        let shapes: Vec<ClippedShape> = ctx.graphics(|g| g.get(layer).map(|l| l.all_entries().skip(start).cloned().collect())).unwrap_or_default();
        (out.inner, cur, out.id.with("area"), out.state.clamped_offset().y, out.content_size.y, above.clicked(), inner.should_close(), shapes)
    });
    let (inner, cur, scroller, scroll, tall, tapped_above, mut picked, shapes) = shown.inner;

    if !measured || (s.head, s.foot) != (cur.head_h, cur.foot_h) || (tall.ceil() != s.body && !cur.steady) {
        ctx.request_repaint();
    }
    s.head = cur.head_h;
    s.foot = cur.foot_h;
    s.body = if cur.steady { s.body.max(tall.ceil()) } else { tall.ceil() }.max(1.0);
    s.scroll = scroll;
    s.covered = covered;
    s.ghost = (!still && up > 0.0).then(|| Ghost { shapes: Arc::new(shapes), top, dim });
    if let Some(holds) = cur.holds {
        s.unsaved = *s.first.get_or_insert(holds) != holds;
    }

    // The finger on it.
    let p = ctx.input(|i| i.pointer.clone());
    let mine = |at: Pos2| ctx.layer_id_at(at) == Some(layer);
    if p.primary_pressed() {
        s.press = p.press_origin().filter(|at| panel.contains(*at) && mine(*at)).map(|at| Press { at, top: s.scroll <= 0.5, other: false, pulls: None, speed: 0.0 });
    }
    let mut dismissed = tapped_above;
    if let Some(mut press) = s.press {
        if p.primary_down() {
            if let Some(at) = p.latest_pos() {
                let d = at - press.at;
                if press.pulls.is_none() && !press.other && p.is_decidedly_dragging() {
                    let by = ctx.dragged_id();
                    if d.y > d.x.abs() && (by == Some(ground) || (by == Some(scroller) && press.top)) {
                        press.pulls = Some(at.y);
                        s.back = None;
                    } else {
                        press.other = true;
                    }
                }
                if let Some(from) = press.pulls {
                    s.pulled = (at.y - from).max(0.0);
                    press.speed = p.velocity().y;
                }
            }
            s.press = Some(press);
        } else {
            s.press = None;
            if press.pulls.is_some() {
                if s.pulled > FAR.min(height * 0.35) || (press.speed > FLICK && s.pulled > 8.0) {
                    dismissed = true;
                } else {
                    s.back = Some((now, s.pulled));
                    ctx.request_repaint();
                }
            } else if kind.by_click && !cur.kept && p.primary_clicked() && body.contains(press.at) {
                picked = true;
            }
        }
    }
    let last = sheets(ctx, |v| v.iter().filter(|s| s.pass + 1 >= pass && s.left.is_none()).max_by_key(|s| s.serial).is_none_or(|s| s.id == id));
    dismissed |= last && ctx.input(|i| i.key_pressed(egui::Key::Escape));
    if dismissed && s.unsaved {
        // Back up it goes, with a question over it.
        dismissed = false;
        s.asking = true;
        s.back = Some((now, s.pulled));
        ctx.request_repaint();
    }
    sheets(ctx, |v| {
        v.retain(|o| o.id != id);
        v.push(s);
    });
    Shown { inner, response: shown.response, dismissed, picked }
}

/// The sheet itself, down past the window's edge so no corner shows there.
fn surface(ui: &Ui, panel: Rect, all: Rect) {
    let frame = notes::surface();
    let r = (theme::menu_radius() + 4).min(24);
    let rect = panel.with_max_y(all.bottom().max(panel.bottom()) + f32::from(r) + 2.0);
    if let Some(look) = crate::preset::active().app.glass.dialog {
        crate::shader::frost(ui.painter(), rect, crate::shader::Frost { look, radius: f32::from(r), opacity: 1.0, fade: 0.0 });
    }
    let corners = CornerRadius { nw: r, ne: r, sw: 0, se: 0 };
    ui.painter().rect(rect, corners, frame.fill, frame.stroke, egui::StrokeKind::Inside);
    let handle = Rect::from_center_size(pos2(panel.center().x, panel.top() + 10.0), vec2(38.0, 5.0));
    ui.painter().rect_filled(handle, 2.5, theme::glass(0.28));
}

/// At the frame's end: slides out the sheets that weren't drawn in it.
pub(super) fn slide_out(ctx: &egui::Context) {
    let (now, pass, all) = (ctx.input(|i| i.time), ctx.cumulative_pass_nr(), ctx.viewport_rect());
    let leaving = sheets(ctx, |v| {
        let mut leaving = Vec::new();
        v.retain_mut(|s| {
            if s.pass == pass {
                return true;
            }
            // Long gone, from a frame that draws none of this.
            if s.left.is_none() && s.pass + 2 < pass {
                return false;
            }
            let at = *s.left.get_or_insert(now);
            let t = ((now - at) / theme::secs(OUT)) as f32;
            match &s.ghost {
                Some(ghost) if t < 1.0 => {
                    leaving.push((s.id, ghost.clone(), t));
                    true
                }
                _ => false,
            }
        });
        leaving
    });
    for (id, ghost, t) in leaving {
        // The same area as it had, so it stays under whatever opened after it.
        let area = egui::Area::new(id).order(Order::Foreground).fixed_pos(all.min).constrain(false).fade_in(false).interactable(false);
        area.show(ctx, |ui| {
            ui.set_clip_rect(all);
            ui.painter().rect_filled(all, 0.0, theme::shade(ghost.dim * (1.0 - t)));
            let down = TSTransform::from_translation(vec2(0.0, (all.bottom() - ghost.top).max(0.0) * t * t * (3.0 - 2.0 * t)));
            for shape in ghost.shapes.iter() {
                let mut shape = shape.clone();
                shape.transform(down);
                ui.painter().with_clip_rect(shape.clip_rect).add(shape.shape);
            }
        });
        ctx.request_repaint();
    }
}

/// A menu's sheet, with `title` along its top. Whether it's to close, too.
pub(super) fn menu<R>(ctx: &egui::Context, id: Id, by_click: bool, title: Option<&str>, contents: impl FnOnce(&mut Ui) -> R) -> (egui::InnerResponse<R>, bool) {
    let shown = show(ctx, id.with("sheet"), &Kind { menu: true, by_click, over: false }, |ui| {
        if let Some(title) = title {
            self::title(ui, title);
        }
        contents(ui)
    });
    (egui::InnerResponse::new(shown.inner, shown.response), shown.dismissed || shown.picked)
}

/// What the row `response` of a menu's sheet opens: a second sheet over it. Closing that
/// goes back to the first, and a pick in it closes both.
pub(super) fn submenu(ui: &mut Ui, response: &Response, title: &str, contents: impl FnOnce(&mut Ui)) {
    let Some(under) = current(ui) else { return };
    let id = response.id.with("submenu");
    if response.clicked() {
        ui.data_mut(|d| d.insert_temp(id, under.serial));
        change(|c| c.kept = true);
    }
    if !submenu_open(ui, response) {
        return;
    }
    let shown = show(ui.ctx(), id, &Kind { menu: true, by_click: under.by_click, over: true }, |ui| {
        self::title(ui, title);
        contents(ui);
    });
    if shown.dismissed || shown.picked {
        ui.data_mut(|d| d.remove::<u64>(id));
    }
    if shown.picked {
        ui.close();
    }
}

/// Whether [`submenu`]'s sheet is up, from this opening of the menu under it.
pub(super) fn submenu_open(ui: &Ui, response: &Response) -> bool {
    current(ui).is_some_and(|c| ui.data(|d| d.get_temp::<u64>(response.id.with("submenu"))) == Some(c.serial))
}

/// A dialog that was drawn.
pub(super) struct Dialog<R> {
    pub inner: R,
    /// Dismissed: a click outside, Esc, or a swipe down.
    pub closed: bool,
    /// Esc, with nothing over the dialog. Never a sheet's.
    pub escaped: bool,
    /// Pressed beside it, on a desktop.
    pub pressed_outside: bool,
}

/// A dialog, `width` wide with `margin` in it: a sheet on a phone, elsewhere a card in the
/// middle of the window. Closing a sheet whose [`unsaved`] changed asks first.
pub(super) fn dialog<R>(ctx: &egui::Context, id: Id, width: f32, margin: egui::Margin, add: impl FnOnce(&mut Ui) -> R) -> Dialog<R> {
    if !on(ctx) {
        widgets::modal_extras(ctx, id);
        let modal = egui::Modal::new(id).frame(notes::surface()).backdrop_color(theme::shade(0.55)).show(ctx, |ui| {
            ui.set_width(width.min(ctx.content_rect().width() - 48.0));
            egui::Frame::new().inner_margin(margin).show(ui, add).inner
        });
        let pressed_outside = modal.is_top_modal
            && ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::PointerButton { pos, pressed: true, .. } if !modal.response.rect.contains(*pos))));
        let (closed, escaped) = (modal.should_close(), modal.is_top_modal && ctx.input(|i| i.key_pressed(egui::Key::Escape)));
        return Dialog { inner: modal.inner, closed, escaped, pressed_outside };
    }
    let id = id.with("sheet");
    let shown = show(ctx, id, &Kind { menu: false, by_click: false, over: false }, |ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        add(ui)
    });
    let mut closed = shown.dismissed;
    if sheets(ctx, |v| v.iter().any(|s| s.id == id && s.asking)) {
        let asked = show(ctx, id.with("discard"), &Kind { menu: false, by_click: false, over: true }, |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            heading(ui, crate::tr!("sheet-discard-title"), 10.0);
            ui.label(egui::RichText::new(crate::tr!("sheet-discard-body")).font(theme::regular(15.0)).color(theme::text_dim()));
            ui.add_space(20.0);
            buttons(ui, &[Button::plain(crate::tr!("sheet-discard")), Button::filled(crate::tr!("sheet-keep-editing"), theme::text())])
        });
        closed |= asked.inner == Some(0);
        if asked.inner == Some(1) || asked.dismissed {
            sheets(ctx, |v| v.iter_mut().filter(|s| s.id == id).for_each(|s| s.asking = false));
            ctx.request_repaint();
        }
    }
    Dialog { inner: shown.inner, closed, escaped: false, pressed_outside: false }
}

/// Says what a dialog holds that a stray swipe would lose. If it isn't what it was as the
/// dialog opened, swiping it away or tapping above it asks first.
pub(super) fn unsaved(ui: &Ui, holds: impl std::hash::Hash) {
    use std::hash::{DefaultHasher, Hasher};
    if inside(ui) {
        let mut h = DefaultHasher::new();
        holds.hash(&mut h);
        change(|c| c.holds = Some(h.finish()));
    }
}

/// Keeps the sheet as tall as it has been, while a search shortens the list in it.
pub(super) fn steady(ui: &Ui) {
    if inside(ui) {
        change(|c| c.steady = true);
    }
}

/// Draws `add` pinned at `at` in the sheet, and says how tall it came out.
fn pinned<R>(ui: &mut Ui, c: &Current, at: Pos2, salt: &str, add: impl FnOnce(&mut Ui) -> R) -> (R, f32) {
    let slot = Rect::from_min_size(at, vec2(c.width, 0.0));
    let mut child = ui.new_child(UiBuilder::new().id_salt(salt).max_rect(slot).layout(Layout::top_down(Align::Min)));
    child.set_clip_rect(c.panel);
    child.spacing_mut().item_spacing = Vec2::ZERO;
    let out = add(&mut child);
    (out, child.min_rect().height().ceil())
}

/// Puts `add` over the sheet's scroll, where it stays. In place where there's no sheet, or
/// no room to pin it.
pub(super) fn head<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    match current(ui) {
        Some(c) if !c.tight => {
            let (out, h) = pinned(ui, &c, c.head + vec2(0.0, c.head_h), "sheet-head", add);
            change(|c| c.head_h += h);
            out
        }
        _ => add(ui),
    }
}

/// Puts `add` under the sheet's scroll, nearest the thumb. As [`head`] elsewhere.
pub(super) fn foot<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    match current(ui) {
        Some(c) if !c.tight => {
            let (out, h) = pinned(ui, &c, c.foot, "sheet-foot", add);
            change(|c| c.foot_h = h);
            out
        }
        _ => add(ui),
    }
}

/// A dialog's heading, with `gap` under it: pinned in a sheet.
pub(super) fn heading(ui: &mut Ui, text: &str, gap: f32) {
    head(ui, |ui| {
        ui.label(egui::RichText::new(text).font(theme::bold(22.0)).color(theme::text()));
        ui.add_space(gap);
    });
}

fn line_under(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 7.0), Sense::hover());
    ui.painter().rect_filled(Rect::from_min_size(r.min, vec2(r.width(), 1.0)).shrink2(vec2(10.0, 0.0)), 0.0, theme::glass_panel(0.10));
}

/// What a menu is of, along its top: "Sort", "Sleep timer". Nothing outside a sheet.
pub(super) fn title(ui: &mut Ui, text: &str) {
    if !inside(ui) {
        return;
    }
    head(ui, |ui| {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
        widgets::text_at(ui, pos2(r.left() + 12.0, r.top() + 4.0), text, theme::bold(18.0), theme::text(), r.width() - 24.0);
        line_under(ui);
    });
}

/// What a menu is for: its cover, name, and the line under that. Nothing outside a sheet.
pub(super) fn about(ui: &mut Ui, name: &str, explicit: bool, sub: &str, cover: impl FnOnce(&Ui, Rect)) {
    if !inside(ui) {
        return;
    }
    head(ui, |ui| {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 66.0), Sense::hover());
        let art = Rect::from_min_size(r.min + vec2(12.0, 2.0), Vec2::splat(52.0));
        cover(ui, art);
        let (x, w) = (art.right() + 14.0, r.right() - 12.0 - art.right() - 14.0);
        let y = if sub.is_empty() { art.center().y - 11.0 } else { art.top() + 5.0 };
        widgets::title_at_elided(ui, pos2(x, y), name, explicit, theme::semibold(16.5), theme::text(), w);
        if !sub.is_empty() {
            widgets::text_at_elided(ui, pos2(x, art.top() + 28.0), sub, theme::regular(14.0), theme::text_dim(), w);
        }
        line_under(ui);
    });
}

/// The song a menu is for, along its top.
pub(super) fn song(ui: &mut Ui, t: &Track) {
    about(ui, &t.title, t.explicit, &t.artist_line(), |ui, art| widgets::paint_song_cover(ui, art, t, theme::corner(8.0)));
}

/// The card a menu is for, along its top.
pub(super) fn card(ui: &mut Ui, c: &Card) {
    if let crate::model::Target::Song(t) = &c.target {
        return song(ui, t);
    }
    about(ui, &c.title, false, &c.subtitle, |ui, art| widgets::paint_cover(ui, art, &c.thumbs, if c.round { art.width() / 2.0 } else { theme::corner(8.0) }, 1.0));
}

/// A folder of playlists, or anything else without a cover: `glyph` in its place.
pub(super) fn thing(ui: &mut Ui, glyph: char, name: &str, sub: &str) {
    about(ui, name, false, sub, |ui, art| {
        ui.painter().rect_filled(art, theme::corner(8.0), theme::glass_panel(0.1));
        widgets::icon_at(ui, art.center(), glyph, 22.0, theme::text());
    });
}

/// One of a sheet's full-width buttons.
pub(super) struct Button<'a> {
    label: &'a str,
    name: &'a str,
    fill: Option<Color32>,
    enabled: bool,
}

impl<'a> Button<'a> {
    pub fn plain(label: &'a str) -> Self {
        Self { label, name: label, fill: None, enabled: true }
    }

    pub fn filled(label: &'a str, fill: Color32) -> Self {
        Self { label, name: label, fill: Some(fill), enabled: true }
    }

    /// What a screen reader says instead of the label.
    pub fn named(self, name: &'a str) -> Self {
        Self { name, ..self }
    }

    pub fn enabled(self, enabled: bool) -> Self {
        Self { enabled, ..self }
    }
}

/// A dialog's buttons along a sheet's bottom, the last nearest the thumb: one under
/// another, or side by side where the height is short. Which was tapped.
pub(super) fn buttons(ui: &mut Ui, all: &[Button]) -> Option<usize> {
    const H: f32 = 50.0;
    const GAP: f32 = 10.0;
    let beside = ui.ctx().viewport_rect().width() > ui.ctx().viewport_rect().height();
    foot(ui, |ui| {
        let n = all.len() as f32;
        let h = if beside { H } else { n * H + (n - 1.0) * GAP };
        // Some room above them; what they follow has left the rest.
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), h + 8.0), Sense::hover());
        let r = r.with_min_y(r.top() + 6.0).with_max_y(r.top() + 6.0 + h);
        let mut tapped = None;
        for (i, b) in all.iter().enumerate() {
            let rect = if beside {
                let w = (r.width() - (n - 1.0) * GAP) / n;
                Rect::from_min_size(pos2(r.left() + i as f32 * (w + GAP), r.top()), vec2(w, H))
            } else {
                Rect::from_min_size(pos2(r.left(), r.top() + i as f32 * (H + GAP)), vec2(r.width(), H))
            };
            let resp = ui.interact(rect, ui.scope_id().with(("sheet-button", i)), if b.enabled { Sense::click() } else { Sense::hover() });
            let resp = widgets::named(resp, b.name);
            let down = if resp.is_pointer_button_down_on() { 0.8 } else { 1.0 };
            let (fill, fg) = match b.fill {
                Some(fill) => (fill, theme::on_fill(fill)),
                None => (theme::glass(0.10), theme::text()),
            };
            let (a, fg_a) = if b.enabled { (down, 1.0) } else { (0.35, 0.6) };
            ui.painter().rect_filled(rect, H / 2.0, theme::with_alpha(fill, a));
            let g = widgets::galley(ui, b.label, theme::semibold(16.0), theme::with_alpha(fg, fg_a), rect.width() - 28.0);
            ui.painter().galley(rect.center() - g.size() / 2.0, g, fg);
            if b.enabled && resp.clicked() {
                tapped = Some(i);
            }
        }
        tapped
    })
}

/// A sheet's lone Done, for a dialog whose changes apply as they're made.
pub(super) fn done(ui: &mut Ui) -> bool {
    buttons(ui, &[Button::filled(crate::tr!("ui-done"), theme::text())]).is_some()
}

/// The size of a menu row's icon, bigger in a sheet.
pub(super) fn icon_px(ui: &Ui, desktop: f32) -> f32 {
    if inside(ui) { 21.0 } else { desktop }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, Modifiers, PointerButton, RawInput};

    /// A phone's page: a button with a menu, something else to tap, and maybe a dialog.
    struct Phone {
        ctx: Context,
        time: f64,
        size: Vec2,
        rows: usize,
        picked: Option<usize>,
        under: u32,
        open: bool,
        /// Where the menu's first row and its submenu's are.
        first: Rect,
        inner: Rect,
        sub: bool,
        dialog: Option<String>,
        saved: Option<bool>,
        buttons: Vec<Rect>,
    }

    const BUTTON: Pos2 = pos2(40.0, 60.0);
    /// What the finger can press behind a short sheet.
    const UNDER: Pos2 = pos2(200.0, 200.0);

    impl Phone {
        fn new(rows: usize) -> Self {
            let mut p = Self {
                ctx: Context::default(),
                time: 0.0,
                size: vec2(400.0, 800.0),
                rows,
                picked: None,
                under: 0,
                open: false,
                first: Rect::NOTHING,
                inner: Rect::NOTHING,
                sub: false,
                dialog: None,
                saved: None,
                buttons: Vec::new(),
            };
            p.ctx.data_mut(|d| d.insert_temp(Id::unique("sheets-test"), true));
            crate::theme::set_ios_hold(&p.ctx);
            // egui scrolls by dragging only once it has seen a touch screen.
            p.frame(vec![Event::Touch { device_id: egui::TouchDeviceId(0), id: egui::TouchId(1), phase: egui::TouchPhase::Cancel, pos: Pos2::ZERO, force: None }]);
            p.wait(2);
            p
        }

        fn frame(&mut self, events: Vec<Event>) {
            self.time += 1.0 / 60.0;
            let input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)), time: Some(self.time), events, ..Default::default() };
            let ctx = self.ctx.clone();
            let mut out = ctx.run_ui(input, |ui| {
                if ui.interact(Rect::from_center_size(UNDER, vec2(150.0, 150.0)), Id::unique("under"), Sense::click()).clicked() {
                    self.under += 1;
                }
                let button = ui.interact(Rect::from_center_size(BUTTON, vec2(40.0, 40.0)), Id::unique("button"), Sense::click());
                let shown = widgets::menu_popup(&button).show(|ui| {
                    widgets::menu_body(ui, 200.0);
                    for i in 0..self.rows {
                        let at = ui.cursor().min;
                        if widgets::menu_plain(ui, "Row") {
                            self.picked = Some(i);
                        }
                        if i == 0 {
                            self.first = Rect::from_min_size(at, vec2(300.0, ROW));
                        }
                    }
                    if self.sub {
                        self.inner = Rect::from_min_size(ui.cursor().min, vec2(300.0, ROW));
                        widgets::menu_submenu(ui, None, "More", |ui| {
                            widgets::menu_body(ui, 200.0);
                            self.first = Rect::from_min_size(ui.cursor().min, vec2(300.0, ROW));
                            if widgets::menu_plain(ui, "Inner") {
                                self.picked = Some(100);
                            }
                        });
                    }
                });
                self.open = shown.is_some();
                if let Some(text) = &mut self.dialog {
                    let d = dialog(ui.ctx(), Id::unique("test-dialog"), 400.0, egui::Margin::ZERO, |ui| {
                        heading(ui, "Name", 10.0);
                        ui.text_edit_singleline(text);
                        unsaved(ui, text.as_str());
                        buttons(ui, &[Button::plain("Cancel"), Button::filled("Save", Color32::RED)])
                    });
                    if d.closed || d.inner.is_some() {
                        self.saved = Some(d.inner == Some(1));
                        self.dialog = None;
                    }
                }
                slide_out(ui.ctx());
            });
            out.textures_delta.clear();
            // Where the topmost sheet's buttons are, by what was drawn.
            self.buttons = sheets(&self.ctx, |v| v.last().map(|s| s.ghost.iter().flat_map(|g| g.shapes.iter()).filter_map(|c| match &c.shape {
                egui::Shape::Rect(r) if r.rect.height() == 50.0 && r.rect.width() > 300.0 => Some(r.rect),
                _ => None,
            }).collect()).unwrap_or_default());
        }

        fn wait(&mut self, frames: usize) {
            for _ in 0..frames {
                self.frame(vec![]);
            }
        }

        fn press(at: Pos2, pressed: bool) -> Event {
            Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }
        }

        fn tap(&mut self, at: Pos2) {
            self.frame(vec![Event::PointerMoved(at), Self::press(at, true)]);
            self.frame(vec![Self::press(at, false), Event::PointerGone]);
            self.wait(30);
        }

        /// A finger from `at` by `by`, over a second, held still at the end.
        fn pull(&mut self, at: Pos2, by: Vec2) {
            self.frame(vec![Event::PointerMoved(at), Self::press(at, true)]);
            for i in 1..=30 {
                self.frame(vec![Event::PointerMoved(at + by * i as f32 / 30.0)]);
            }
            for _ in 0..12 {
                self.frame(vec![Event::PointerMoved(at + by)]);
            }
            self.frame(vec![Self::press(at + by, false), Event::PointerGone]);
            self.wait(30);
        }

        fn top(&self) -> f32 {
            sheets(&self.ctx, |v| v.last().and_then(|s| s.ghost.as_ref()).map_or(f32::NAN, |g| g.top))
        }
    }

    fn opened(rows: usize) -> Phone {
        let mut p = Phone::new(rows);
        p.tap(BUTTON);
        assert!(p.open, "the menu didn't open");
        p
    }

    #[test]
    fn a_menu_sits_on_the_bottom_edge_as_wide_as_the_phone() {
        let p = opened(4);
        let tall = GRAB + 4.0 * ROW + PAD;
        assert!((p.top() - (800.0 - tall)).abs() < 1.5, "top at {}, for {tall} tall", p.top());
    }

    #[test]
    fn a_tap_above_only_closes_it() {
        let mut p = opened(4);
        p.tap(UNDER);
        assert!(!p.open);
        assert_eq!(p.under, 0, "the tap went through");
        p.tap(UNDER);
        assert_eq!(p.under, 1, "something outlived the menu");
    }

    #[test]
    fn a_tap_on_a_row_picks_it_and_closes() {
        let mut p = opened(4);
        p.tap(p.first.center());
        assert_eq!(p.picked, Some(0));
        assert!(!p.open);
    }

    #[test]
    fn a_swipe_down_closes_it_and_a_short_one_does_not() {
        let mut p = opened(4);
        let (at, top) = (p.first.center(), p.top());
        p.pull(at, vec2(0.0, 30.0));
        assert!(p.open, "a small pull closed it");
        assert_eq!(p.top(), top, "it didn't go back up");
        p.pull(at, vec2(5.0, 160.0));
        assert!(!p.open, "a swipe down didn't close it");
        assert_eq!(p.picked, None, "the swipe picked a row");
    }

    #[test]
    fn a_long_menu_scrolls_and_closes_only_from_its_top() {
        let mut p = opened(40);
        assert!(p.top() >= 27.0, "past the top of the screen: {}", p.top());
        let mid = pos2(200.0, 400.0);
        p.pull(mid, vec2(0.0, -300.0));
        let scrolled = p.first.top();
        assert!(scrolled < -100.0, "it didn't scroll: {scrolled}");
        p.pull(mid, vec2(0.0, 200.0));
        assert!(p.open, "scrolling back up closed it");
        assert!(p.first.top() > scrolled);
        p.pull(mid, vec2(0.0, 350.0));
        assert!(p.open, "reaching the top closed it");
        p.wait(60);
        p.pull(mid, vec2(0.0, 250.0));
        assert!(!p.open, "at the top, a swipe down didn't close it");
    }

    #[test]
    fn on_its_side_it_is_narrower_and_on_the_screen() {
        let mut p = Phone::new(20);
        p.size = vec2(800.0, 400.0);
        p.tap(BUTTON);
        assert!(p.open);
        assert!(p.top() >= 7.0);
        // Beside it is outside it.
        p.tap(pos2(60.0, 300.0));
        assert!(!p.open);
    }

    #[test]
    fn a_second_menu_goes_over_the_first_and_back() {
        let mut p = Phone::new(3);
        p.sub = true;
        p.tap(BUTTON);
        p.tap(p.inner.center());
        assert!(p.open);
        assert_eq!(sheets(&p.ctx, |v| v.len()), 2, "no second sheet");
        // Above it: back to the first.
        p.tap(UNDER);
        assert!(p.open, "closing the second closed the first");
        assert_eq!(sheets(&p.ctx, |v| v.len()), 1);
        // And a pick in it closes both.
        p.tap(p.inner.center());
        p.tap(p.first.center());
        assert_eq!(p.picked, Some(100));
        assert!(!p.open);
        assert_eq!(sheets(&p.ctx, |v| v.len()), 0, "one was left behind");
    }

    #[test]
    fn a_dialog_with_nothing_typed_just_closes() {
        let mut p = Phone::new(1);
        p.dialog = Some(String::new());
        p.wait(30);
        p.tap(UNDER);
        assert_eq!(p.saved, Some(false));
    }

    #[test]
    fn typed_text_is_not_lost_to_a_swipe() {
        let mut p = Phone::new(1);
        p.dialog = Some(String::new());
        p.wait(30);
        p.dialog = Some("Road trip".into());
        p.wait(2);
        p.tap(UNDER);
        assert_eq!(p.dialog.as_deref(), Some("Road trip"), "it closed without asking");
        // Keep editing, nearest the thumb.
        let [_, keep] = p.buttons[..] else { panic!("no question: {:?}", p.buttons) };
        p.tap(keep.center());
        assert!(p.dialog.is_some());
        assert_eq!(sheets(&p.ctx, |v| v.len()), 1, "the question stayed");
        // Discard.
        p.tap(UNDER);
        let [discard, _] = p.buttons[..] else { panic!("no question: {:?}", p.buttons) };
        p.tap(discard.center());
        assert_eq!(p.saved, Some(false));
        assert!(p.dialog.is_none());
    }

    #[test]
    fn a_dialogs_main_button_is_the_lowest_and_full_width() {
        let mut p = Phone::new(1);
        p.dialog = Some("x".into());
        p.wait(30);
        let [cancel, save] = p.buttons[..] else { panic!("{:?}", p.buttons) };
        assert!(save.top() > cancel.bottom() && save.width() > 340.0 && save.bottom() < 800.0);
        p.tap(save.center());
        assert_eq!(p.saved, Some(true));
    }

    #[test]
    fn it_slides_out_once_it_is_no_longer_drawn() {
        let mut p = opened(4);
        p.frame(vec![Event::PointerMoved(UNDER), Phone::press(UNDER, true)]);
        p.frame(vec![Phone::press(UNDER, false)]);
        p.wait(3);
        assert!(!p.open);
        assert_eq!(sheets(&p.ctx, |v| v.len()), 1, "it vanished");
        p.wait(20);
        assert_eq!(sheets(&p.ctx, |v| v.len()), 0, "it never left");
    }
}
