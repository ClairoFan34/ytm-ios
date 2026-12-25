//! The frame round the pages on a phone, where the sidebar and the desktop's player bar
//! have no room: tabs along the bottom with the song playing above them, and with Now
//! playing open, its transport in their place. Everything between is the app's own pages.
//! On its side the height is short: the tabs go down the left edge, and the bar is one row.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use egui::{Align2, Rect, Sense, Ui, Vec2, pos2, vec2};

use super::widgets::{self, icon_at, icon_button, named};
use super::{Action, App, LibTab, NpTab, Page, Repeat, fmt_time};
use crate::theme::{self, icon};

/// Narrower than any window the desktop allows (`MIN_SIZE`). A phone on its side is as short.
const NARROW: f32 = 600.0;
const SONG_H: f32 = 62.0;
const TABS_H: f32 = 54.0;
/// The whole bar, the same with Now playing open so nothing jumps as it opens.
const BAR_H: f32 = SONG_H + TABS_H;
/// The bar on a phone on its side: one row.
const LOW_BAR_H: f32 = 56.0;
/// The tabs down the left edge of a phone on its side.
pub(super) const RAIL_W: f32 = 76.0;

static ON: AtomicBool = AtomicBool::new(false);
static SIDEWAYS: AtomicBool = AtomicBool::new(false);
/// How wide the window is, points, for `card_side`.
static WIDTH: AtomicU32 = AtomicU32::new(0);

/// Settles, once a frame, whether this window is a phone's, and which way up it is.
pub(super) fn sync(ctx: &egui::Context) {
    // By the whole window, which turns at once; what the notch takes can come a frame later.
    let (on, sideways) = shape(ctx.viewport_rect().size());
    ON.store(cfg!(target_os = "ios") && on, Ordering::Relaxed);
    SIDEWAYS.store(cfg!(target_os = "ios") && sideways, Ordering::Relaxed);
    WIDTH.store(ctx.content_rect().width() as u32, Ordering::Relaxed);
}

/// Whether a window this big is a phone's, and one on its side.
fn shape(window: Vec2) -> (bool, bool) {
    let on = window.min_elem() < NARROW;
    (on, on && window.x > window.y)
}

/// How much of the window the notch, the status bar and the home indicator take, for egui:
/// asked every frame. egui asks only as the window changes size, when a phone being turned
/// still answers for the way it was, and that would stay until the next turn.
#[cfg(target_os = "ios")]
pub(super) fn note_insets(ctx: &egui::Context, raw: &mut egui::RawInput) {
    let [top, left, bottom, right] = crate::ios::safe_area().map(|v| v / ctx.zoom_factor());
    let insets = egui::SafeAreaInsets(egui::epaint::MarginF32 { left, right, top, bottom });
    raw.safe_area_insets = Some(insets);
    // They can settle after the last frame a turn asked for: keep looking for a moment.
    let id = egui::Id::unique("phone-turned");
    let now = raw.time.unwrap_or(0.0);
    let size = raw.screen_rect.map_or(Vec2::ZERO, |r| r.size());
    let (was, at) = ctx.data(|d| d.get_temp::<(Vec2, f64)>(id)).unwrap_or((Vec2::ZERO, now));
    if was != size {
        ctx.data_mut(|d| d.insert_temp(id, (size, now)));
    }
    if was != size || now - at < 1.0 {
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
    }
}

/// The side of a shelf's cards, for as many as fit to fill a phone's width: two upright.
pub(super) fn card_side() -> Option<f32> {
    on().then(|| {
        let width = WIDTH.load(Ordering::Relaxed) as f32;
        if sideways() { low_card_side(width - RAIL_W) } else { ((width - 16.0 - 28.0 - 18.0) / 2.0).floor() }
    })
}

/// The cards' side on a page `width` wide with little height: small enough for a shelf to
/// show whole, its titles too.
fn low_card_side(width: f32) -> f32 {
    const GAP: f32 = 18.0;
    let room = width - 16.0 - 28.0;
    let n = ((room + GAP) / (130.0 + GAP)).floor().max(1.0);
    ((room - GAP * (n - 1.0)) / n).floor()
}

pub(super) fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// A phone on its side: wide, with little height.
pub(super) fn sideways() -> bool {
    SIDEWAYS.load(Ordering::Relaxed)
}

/// The bar's height, the same with Now playing open so nothing jumps as it opens.
pub(super) fn bar_h() -> f32 {
    if sideways() { LOW_BAR_H } else { BAR_H }
}

/// What a menu or dialog holds: scrolls on a phone when it's taller than the screen, which
/// on its side is soon.
pub(super) fn fits<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    if !on() {
        return add(ui);
    }
    // Its frame's margins, and a little of what's under it at either end.
    let tall = ui.ctx().content_rect().height() - 40.0;
    // Its bar shows without a touch, or a last row that just fits looks like the end.
    if sideways() {
        ui.spacing_mut().scroll.dormant_handle_opacity = 0.5;
    }
    egui::ScrollArea::vertical().id_salt("fits-screen").max_height(tall).show(ui, add).inner
}

/// [`fits`] for a dialog, whose backdrop egui stops at the notch and the home indicator:
/// this dims the rest of the screen the same.
pub(super) fn dialog_fits<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    if on() {
        let (all, inside) = (ui.ctx().viewport_rect(), ui.ctx().content_rect());
        let painter = egui::Painter::new(ui.ctx().clone(), ui.layer_id(), all);
        for strip in [
            all.with_max_y(inside.top()),
            all.with_min_y(inside.bottom()),
            Rect::from_min_max(pos2(all.left(), inside.top()), inside.left_bottom()),
            Rect::from_min_max(inside.right_top(), pos2(all.right(), inside.bottom())),
        ] {
            painter.rect_filled(strip, 0.0, theme::shade(0.55));
        }
    }
    fits(ui, add)
}

pub(super) fn bar(app: &mut App, ui: &mut Ui, now: f64) {
    let full = ui.max_rect();
    super::bar_swipe::swipe(app, ui.ctx(), full, "bar", None);
    if sideways() {
        if app.np_open && app.current().is_some() {
            low_transport(app, ui, full, now);
        } else {
            song(app, ui, full, now);
        }
    } else if app.np_open && app.current().is_some() {
        transport(app, ui, full, now);
    } else {
        song(app, ui, full.with_max_y(full.top() + SONG_H), now);
        tabs(app, ui, full.with_min_y(full.top() + SONG_H));
    }
}

/// What a touch feels like.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tap {
    /// A button.
    Light,
    /// A menu held open, or a song swiped to.
    Firm,
}

/// Taps back at the finger. The iPhone's own Settings › Sounds & Haptics turns it off.
pub(super) fn tap(kind: Tap) {
    log::debug!("haptics: {kind:?}");
    #[cfg(target_os = "ios")]
    crate::ios::haptic(kind == Tap::Firm);
}

/// The iPhone's Settings › Accessibility › Motion › Reduce Motion.
pub(super) fn reduce_motion() -> bool {
    #[cfg(target_os = "ios")]
    return crate::ios::reduce_motion();
    #[cfg(not(target_os = "ios"))]
    false
}

/// At the frame's end: a light tap if a finger pressed something in it. What only swallows
/// a tap (an empty part of Now playing) says nothing of itself, so isn't something.
pub(super) fn tapped(ctx: &egui::Context) {
    let lifted = ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Touch { phase: egui::TouchPhase::End, .. })));
    if lifted && ctx.output(|o| o.events.iter().any(|e| matches!(e, egui::output::OutputEvent::Clicked(_)))) {
        tap(Tap::Light);
    }
}

/// Now playing's AirPlay button, lit while the sound goes to a speaker or TV: opens the
/// system's list of them. Whether a finger or the pointer is on it. Nothing on a desktop,
/// whose list is the player bar's Play on.
#[cfg(target_os = "ios")]
pub(super) fn airplay_button(app: &App, ui: &mut Ui) -> bool {
    let on = crate::media::ios::on_airplay();
    let resp = icon_button(ui, icon::AIRPLAY, 19.0, "AirPlay", on);
    if on {
        icon_at(ui, resp.rect.center(), icon::AIRPLAY, 19.0, app.accent_color());
    }
    if resp.clicked() {
        crate::ios::pick_route(resp.rect * ui.ctx().zoom_factor());
    }
    resp.contains_pointer() || resp.is_pointer_button_down_on() || resp.clicked()
}

#[cfg(not(target_os = "ios"))]
pub(super) fn airplay_button(_: &App, _: &mut Ui) -> bool {
    false
}

/// The room Now playing's heart takes at the end of the song's title.
pub(super) const HEART_W: f32 = 48.0;

/// Now playing's heart, beside the song's title: likes what's heard, as the player's does.
pub(super) fn heart(app: &mut App, ui: &mut Ui, center: egui::Pos2) {
    let Some(id) = app.playing_id().map(str::to_owned) else { return };
    let liked = app.heard_liked();
    let hit = Rect::from_center_size(center, Vec2::splat(44.0));
    let resp = named(ui.interact(hit, ui.scope_id().with(("np-heart", &id)), Sense::click()), if liked { crate::tr!("ui-unlike") } else { crate::tr!("ui-like") });
    let gesture = super::ratings::like_gesture(ui, &resp, (), liked, None);
    let on = theme::anim_bool(ui.ctx(), ("np-liked", &id), liked, 0.3);
    let size = 26.0 * (1.0 + 0.25 * (on * std::f32::consts::PI).sin());
    super::ratings::unlike_heart(ui, center, size, on, theme::lerp_color(theme::text_dim(), theme::RED, on), theme::RED, gesture.progress);
    if gesture.hint {
        super::ratings::unlike_hint(ui, &resp);
    }
    if gesture.activate && let Some(action) = app.heard_like_action(!liked) {
        app.actions.push(action);
    }
}

/// How long the song is and where it is, seconds; where the seek line's being dragged to.
fn times(app: &App) -> (f32, f32) {
    let status = &app.audio.status;
    let total = status.duration().map(|d| d.as_secs_f32()).or(app.current().and_then(|t| t.duration).map(|d| d as f32)).unwrap_or(0.0);
    (app.seek_drag.unwrap_or(status.position_smooth().as_secs_f32()).min(total.max(0.0)), total)
}

fn play_button(app: &mut App, ui: &mut Ui, center: egui::Pos2, r: f32, disc: bool, now: f64) {
    let playing = app.playing();
    let resp = ui.interact(Rect::from_center_size(center, Vec2::splat((2.0 * r).max(44.0))), ui.scope_id().with("phone-play"), Sense::click());
    let resp = named(resp, if playing { crate::tr!("ui-pause") } else { crate::tr!("ui-play") });
    let glyph = if disc {
        ui.painter().circle_filled(center, r * if resp.is_pointer_button_down_on() { 0.92 } else { 1.0 }, theme::text());
        theme::on_text()
    } else {
        theme::text()
    };
    if app.buffering {
        let turn = now as f32 * 6.0;
        let arc = (0..20).map(|i| {
            let t = turn + i as f32 * 0.22;
            center + vec2(t.cos(), t.sin()) * r * 0.42
        });
        ui.painter().add(egui::Shape::line(arc.collect(), egui::Stroke::new(2.5, glyph)));
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
    } else if playing {
        widgets::pause_bars(ui, center, r * 0.38, glyph);
    } else {
        widgets::play_triangle(ui, center, r * 0.4, glyph);
    }
    if resp.clicked() {
        app.toggle();
    }
}

/// The song playing: a tap opens Now playing, a long press its menu.
fn song(app: &mut App, ui: &mut Ui, row: Rect, now: f64) {
    let cy = row.center().y;
    let Some(t) = app.current().cloned() else {
        ui.painter().text(pos2(row.left() + 20.0, cy), Align2::LEFT_CENTER, crate::tr!("player-nothing-playing"), theme::regular(14.0), theme::text_dim());
        return;
    };
    let resp = named(ui.interact(row, ui.scope_id().with("phone-song"), Sense::click()), crate::tr!("ui-open-now-playing"));
    if resp.clicked() {
        app.actions.push(Action::OpenNowPlaying(true));
    }
    let heard = app.playing_track().cloned().unwrap_or_else(|| t.clone());
    let liked = app.heard_liked();
    widgets::context_popup(&resp).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| super::shell::bar_song_menu(app, ui, &heard, liked, None));

    let art = Rect::from_center_size(pos2(row.left() + 36.0, cy), Vec2::splat(44.0));
    let px = (art.width() * ui.ctx().pixels_per_point()) as u32;
    super::cover_fade::show(ui, "bar", &t, |ui, t| widgets::paint_song_cover_shown(ui, art, t, theme::thumb_radius() + 1.0, px));
    let next = Rect::from_center_size(pos2(row.right() - 30.0, cy), Vec2::splat(44.0));
    let play = pos2(next.left() - 22.0, cy);
    // On its side there's room for all three.
    let prev = sideways().then(|| Rect::from_center_size(pos2(play.x - 44.0, cy), Vec2::splat(44.0)));
    let x = art.right() + 12.0;
    let room = (prev.map_or(play.x - 28.0, |p| p.left() - 6.0) - x).max(10.0);
    widgets::title_at_elided(ui, pos2(x, cy - 19.0), &t.title, t.explicit, theme::semibold(15.0), theme::text(), room);
    widgets::text_at_elided(ui, pos2(x, cy + 2.0), &t.artist_line(), theme::regular(13.0), theme::text_dim(), room);
    play_button(app, ui, play, 22.0, false, now);
    let nresp = named(ui.interact(next, ui.scope_id().with("phone-next"), Sense::click()), crate::tr!("ui-next"));
    icon_at(ui, next.center(), icon::SKIP_FORWARD, 21.0, theme::text());
    if nresp.clicked() {
        app.next();
    }
    if let Some(prev) = prev {
        let resp = named(ui.interact(prev, ui.scope_id().with("phone-prev"), Sense::click()), crate::tr!("ui-previous"));
        icon_at(ui, prev.center(), icon::SKIP_BACK, 21.0, theme::text());
        if resp.clicked() {
            app.prev();
        }
    }
    // Where the song is, along the bottom of its row: only to look at, too thin for a finger.
    let (pos, total) = times(app);
    let line = Rect::from_min_max(pos2(row.left() + 14.0, row.bottom() - 2.0), pos2(row.right() - 14.0, row.bottom()));
    ui.painter().rect_filled(line, 1.0, theme::glass(0.12));
    if total > 0.0 {
        ui.painter().rect_filled(line.with_max_x(egui::lerp(line.x_range(), pos / total)), 1.0, app.accent_color());
    }
}

fn tabs(app: &mut App, ui: &mut Ui, row: Rect) {
    let w = row.width() / TABS as f32;
    tabs_at(app, ui, |i| Rect::from_min_size(pos2(row.left() + w * i as f32, row.top()), vec2(w, row.height())), 0.0);
}

/// The tabs of a phone on its side, down its left edge, sharing the height.
pub(super) fn rail(app: &mut App, ui: &mut Ui) {
    let col = ui.max_rect();
    let h = col.height() / TABS as f32;
    // The icon and its label, in the middle of their share.
    let down = ((h - TABS_H) / 2.0).max(0.0);
    tabs_at(app, ui, |i| Rect::from_min_size(pos2(col.left(), col.top() + h * i as f32), vec2(col.width(), h)), down);
}

const TABS: usize = 5;

/// The tabs, each filling its `place`, what's drawn on it `down` from its top.
fn tabs_at(app: &mut App, ui: &mut Ui, place: impl Fn(usize) -> Rect, down: f32) {
    let p = app.page.clone();
    let settings = app.settings_open || p == Page::Settings;
    let items: [_; TABS] = [
        (icon::HOUSE, crate::tr!("settings-home"), Page::Home, p == Page::Home),
        (icon::COMPASS, crate::tr!("nav-explore"), Page::Explore, matches!(p, Page::Explore | Page::NewReleases | Page::Mood(_))),
        (icon::LIBRARY, crate::tr!("nav-library"), Page::Library(LibTab::Playlists), matches!(p, Page::Library(_) | Page::Folder(_))),
        (icon::USERS, crate::tr!("nav-listen-together"), Page::Jam, p == Page::Jam),
        (icon::SETTINGS, crate::tr!("settings-title"), Page::Settings, settings),
    ];
    for (i, (glyph, label, page, here)) in items.into_iter().enumerate() {
        let r = place(i);
        let top = r.top() + down;
        let resp = named(ui.interact(r, ui.scope_id().with(("phone-tab", i)), Sense::click()), label);
        // Settings opens over a page: the page's tab isn't where you are then.
        let here = here && (page == Page::Settings || !settings);
        let s = theme::anim_bool(ui.ctx(), resp.id.with("s"), here, 0.15);
        // Offline mode has only the downloads, in the library.
        let away = app.offline_mode.on() && !matches!(page, Page::Library(_) | Page::Settings);
        let color = theme::lerp_color(if away { theme::with_alpha(theme::text_dim(), 0.4) } else { theme::text_dim() }, app.accent_color(), s);
        icon_at(ui, pos2(r.center().x, top + 19.0), glyph, 21.0, color);
        // A newer Aeri is out: Settings › About says so.
        if page == Page::Settings && app.updater.as_ref().is_some_and(|u| matches!(u.state(), crate::update::State::Available { .. })) {
            ui.painter().circle_filled(pos2(r.center().x + 13.0, top + 9.0), 4.0, app.accent_color());
        }
        let g = widgets::galley_based(ui, label, theme::regular(10.5), color, r.width() - 6.0, widgets::ui_base());
        ui.painter().galley(pos2(r.center().x - g.size().x / 2.0, top + 34.0), g, color);
        if resp.clicked() {
            app.actions.push(Action::GoTab(page));
        }
    }
}

/// The seek line, dragged or tapped to go somewhere in the song. Where the song is and how
/// long it is, seconds.
fn seek_line(app: &mut App, ui: &mut Ui, line: Rect) -> (f32, f32) {
    let (pos, total) = times(app);
    let resp = ui.interact(line.expand2(vec2(8.0, 14.0)), ui.scope_id().with("phone-seek"), Sense::click_and_drag());
    resp.widget_info(|| egui::WidgetInfo::slider(total > 0.0, pos as f64, crate::tr!("ui-seek")));
    if total > 0.0
        && let Some(p) = resp.interact_pointer_pos()
    {
        let t = ((p.x - line.left()) / line.width()).clamp(0.0, 1.0) * total;
        if resp.dragged() {
            app.seek_drag = Some(t);
        }
        if resp.drag_stopped() || resp.clicked() {
            app.seek_drag = None;
            app.actions.push(Action::Seek(t));
        }
    }
    let frac = if total > 0.0 { pos / total } else { 0.0 };
    let knob = pos2(egui::lerp(line.x_range(), frac), line.center().y);
    ui.painter().rect_filled(line, 2.0, theme::glass(0.18));
    ui.painter().rect_filled(line.with_max_x(knob.x), 2.0, app.accent_color());
    ui.painter().circle_filled(knob, if resp.dragged() { 8.0 } else { 6.0 }, theme::text());
    (pos, total)
}

/// Now playing's controls on a phone upright: the seek line with its times, and the transport.
fn transport(app: &mut App, ui: &mut Ui, full: Rect, now: f64) {
    let line = Rect::from_min_size(pos2(full.left() + 24.0, full.top() + 14.0), vec2(full.width() - 48.0, 4.0));
    let (pos, total) = seek_line(app, ui, line);
    let font = theme::regular(12.0);
    ui.painter().text(pos2(line.left(), line.bottom() + 8.0), Align2::LEFT_TOP, fmt_time(pos as u32), font.clone(), theme::text_dim());
    ui.painter().text(pos2(line.right(), line.bottom() + 8.0), Align2::RIGHT_TOP, fmt_time(total as u32), font, theme::text_dim());

    let (cx, cy) = (full.center().x, full.bottom() - 36.0);
    // Seven across, whatever the phone's width.
    let step = ((full.width() - 60.0) / 6.0).min(62.0);
    controls(app, ui, |at| pos2(cx + at * step, cy), 27.0, now);
}

/// Now playing's controls on a phone on its side, in one row: previous, play and next, the
/// seek line between its times, then the rest.
fn low_transport(app: &mut App, ui: &mut Ui, full: Rect, now: f64) {
    const STEP: f32 = 50.0;
    let cy = full.center().y;
    let left = full.left() + 16.0;
    let right = full.right() - 16.0;
    controls(
        app,
        ui,
        |at| {
            let x = match at as i32 {
                at @ -1..=1 => left + STEP * (at as f32 + 1.5),
                // Lyrics, shuffle, repeat, queue.
                -3 => right - STEP * 3.5,
                -2 => right - STEP * 2.5,
                2 => right - STEP * 1.5,
                _ => right - STEP * 0.5,
            };
            pos2(x, cy)
        },
        21.0,
        now,
    );
    // Room for an hour's worth of digits at either end.
    const TIME_W: f32 = 54.0;
    let line = Rect::from_min_max(pos2(left + STEP * 3.0 + TIME_W, cy - 2.0), pos2(right - STEP * 4.0 - TIME_W, cy + 2.0));
    let (pos, total) = seek_line(app, ui, line);
    let font = theme::regular(12.0);
    ui.painter().text(pos2(line.left() - 12.0, cy), Align2::RIGHT_CENTER, fmt_time(pos as u32), font.clone(), theme::text_dim());
    ui.painter().text(pos2(line.right() + 12.0, cy), Align2::LEFT_CENTER, fmt_time(total as u32), font, theme::text_dim());
}

/// Lyrics, shuffle, previous, play (`r` round), next, repeat and queue, from -3 to 3, each
/// where `place` puts it.
fn controls(app: &mut App, ui: &mut Ui, place: impl Fn(f32) -> egui::Pos2, r: f32, now: f64) {
    let accent = app.accent_color();
    let button = |ui: &mut Ui, at: f32, glyph: char, name: &str, on: bool, size: f32| {
        let r = Rect::from_center_size(place(at), Vec2::splat(size + 16.0));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(r));
        let clicked = icon_button(&mut child, glyph, size, name, on).clicked();
        if on {
            ui.painter().circle_filled(pos2(r.center().x, r.bottom() + 2.0), 2.0, accent);
        }
        clicked
    };
    let (repeat, repeats) = match app.queue.repeat {
        Repeat::Off => (icon::REPEAT, false),
        Repeat::All => (icon::REPEAT, true),
        Repeat::One => (icon::REPEAT_1, true),
    };
    let (shuffled, queue) = (app.queue.shuffled(), app.queue_shown());
    // The cover or the lyrics, each over the whole screen. Closing is the header's arrow,
    // or a swipe down. Dimmed and dead with no lyrics to swap to: the cover stays.
    let lyrics_off = app.no_lyrics() || app.shown_video().is_some();
    let lyrics_on = app.np_tab == NpTab::Lyrics && !lyrics_off;
    let lyrics = ui.scope(|ui| {
        if lyrics_off {
            ui.disable();
        }
        button(ui, -3.0, icon::MIC_VOCAL, crate::tr!("settings-lyrics"), lyrics_on, 21.0)
    }).inner;
    let shuffle = button(ui, -2.0, icon::SHUFFLE, crate::tr!("ui-shuffle"), shuffled, 20.0);
    let prev = button(ui, -1.0, icon::SKIP_BACK, crate::tr!("ui-previous"), false, 25.0);
    let next = button(ui, 1.0, icon::SKIP_FORWARD, crate::tr!("ui-next"), false, 25.0);
    let again = button(ui, 2.0, repeat, crate::tr!("ui-repeat"), repeats, 20.0);
    let list = button(ui, 3.0, icon::LIST_MUSIC, crate::tr!("ui-queue"), queue, 21.0);
    play_button(app, ui, place(0.0), r, true, now);
    if lyrics {
        app.toggle_lyrics();
    }
    if shuffle {
        app.toggle_shuffle();
    }
    if prev {
        app.prev();
    }
    if next {
        app.next();
    }
    if again {
        app.queue.repeat = app.queue.repeat.next();
    }
    if list {
        app.toggle_queue();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_phone_is_a_phone_both_ways_up_and_a_tablet_is_not() {
        for (w, h) in [(375.0, 667.0), (393.0, 852.0), (430.0, 932.0), (440.0, 956.0)] {
            assert_eq!(shape(vec2(w, h)), (true, false), "{w}x{h}");
            assert_eq!(shape(vec2(h, w)), (true, true), "{h}x{w}");
        }
        for (w, h) in [(744.0, 1133.0), (1024.0, 1366.0)] {
            assert_eq!(shape(vec2(w, h)), (false, false));
            assert_eq!(shape(vec2(h, w)), (false, false));
        }
    }

    #[test]
    fn a_shelf_fits_the_height_of_a_phone_on_its_side() {
        // Each phone's width inside the notch, and its height inside the home indicator.
        for (w, h) in [(667.0, 375.0), (728.0, 372.0), (814.0, 409.0), (832.0, 419.0)] {
            let side = low_card_side(w - RAIL_W);
            assert!((120.0..=185.0).contains(&side), "{w}: {side}");
            // The search box over it, the shelf's heading, and a card with its two lines.
            assert!(56.0 + 50.0 + side + 50.0 <= h - LOW_BAR_H + 20.0, "{w}x{h}: {side}");
        }
    }
}
