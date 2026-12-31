//! The frame round the pages on a phone, where the sidebar and the desktop's player bar
//! have no room: tabs along the bottom with the song playing above them, and with Now
//! playing open, its transport and its own pages' tabs in their place. Everything between is
//! the app's own pages. On its side the height is short: the tabs go down the left edge, and
//! the bar is one row. What's Now playing's own on a phone is here too: the seek line over
//! the bar, and the song with its row of buttons under the cover.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use egui::{Align2, Rect, Sense, Ui, Vec2, pos2, vec2};

use super::widgets::{self, icon_at, icon_button, named};
use super::{Action, App, LibTab, NpTab, Page, Repeat, ShuffleState, fmt_time};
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

/// A phone held up, the way Now playing stacks everything.
pub(super) fn upright() -> bool {
    on() && !sideways()
}

/// A phone on its side: wide, with little height.
pub(super) fn sideways() -> bool {
    SIDEWAYS.load(Ordering::Relaxed)
}

/// The bar's height, the same with Now playing open so nothing jumps as it opens.
pub(super) fn bar_h() -> f32 {
    if sideways() { LOW_BAR_H } else { BAR_H }
}

/// How much of `content_rect`'s bottom the on-screen keyboard is over, in egui's points.
/// The window keeps its size under it, so nothing else makes room.
pub(super) fn keyboard_covers(ctx: &egui::Context) -> f32 {
    #[cfg(target_os = "ios")]
    if on() {
        let keyboard = crate::ios::keyboard_height() / ctx.zoom_factor();
        return (keyboard - (ctx.viewport_rect().bottom() - ctx.content_rect().bottom())).max(0.0);
    }
    let _ = ctx;
    0.0
}

pub(super) fn bar(app: &mut App, ui: &mut Ui, now: f64) {
    let full = ui.max_rect();
    super::bar_swipe::swipe(app, ui.ctx(), full, "bar", &[]);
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

/// The height of the song and its buttons under the cover, `title_px` and `artist_px` large.
pub(super) fn song_h(title_px: f32, artist_px: f32) -> f32 {
    (title_px * 1.4 + artist_px * 1.4).ceil() + 16.0 + PILL_H + 4.0
}

/// The song under its cover, in `r`: its title and artists, and its buttons in a row that
/// goes on to the screen's edges.
pub(super) fn song_block(app: &mut App, ui: &mut Ui, r: Rect, track: &crate::model::Track, title: (egui::FontId, f32), artist: (egui::FontId, f32)) {
    let line = track.artist_line();
    // The quality, at the end of the title's line (Settings › Appearance).
    let badge = super::nowplaying::quality_badge_width(app, ui, track);
    widgets::title_at(ui, r.min, &track.title, track.explicit, title.0, egui::Color32::WHITE, r.width() - badge.map_or(0.0, |w| w + 10.0));
    if let Some(w) = badge {
        super::nowplaying::quality_badge_at(app, ui, pos2(r.right() - w, r.top() + title.1 * 0.7 - 12.0), track, true);
    }
    widgets::linked_text(ui, pos2(r.left(), r.top() + title.1 * 1.4), &line, &track.artists, artist.0, theme::text_dim(), r.width(), &mut app.actions);
    pills(app, ui, Rect::from_min_max(pos2(r.left(), r.bottom() - 4.0 - PILL_H), pos2(r.right(), r.bottom() - 4.0)), [SIDE, SIDE]);
}

/// How far Now playing's things keep from the sides of a phone upright.
pub(super) const SIDE: f32 = 24.0;
/// The height of the buttons under the song.
pub(super) const PILL_H: f32 = 38.0;
const PILL_ICON: f32 = 18.0;

/// What a button under the song does.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Pill {
    Rate,
    Comments,
    Save,
}

/// The drag of the buttons under the song as they slide: theirs only sideways.
pub(super) fn pills_drag_id() -> egui::Id {
    widgets::h_scroll_drag_id("np-pills")
}

/// Where the buttons under the song were last drawn, if they slide: a finger going sideways
/// there moves them, and doesn't turn the page.
fn pills_id() -> egui::Id {
    egui::Id::unique("np-pills")
}

/// The chips over a radio's songs in Now playing, which slide too.
pub(super) const RADIO_CHIPS: &str = "radio-chips";

pub(super) fn note_radio_chips(ctx: &egui::Context, y: std::ops::RangeInclusive<f32>) {
    let (r, pass) = (Rect::from_x_y_ranges(ctx.content_rect().x_range(), y), ctx.cumulative_pass_nr());
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique(RADIO_CHIPS), (r, pass)));
}

/// Where they were last drawn.
pub(super) fn sliding_chips(ctx: &egui::Context) -> Rect {
    let pass = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<(Rect, u64)>(egui::Id::unique(RADIO_CHIPS))).filter(|(_, at)| at + 1 >= pass).map_or(Rect::NOTHING, |(r, _)| r)
}

pub(super) fn sliding_pills(ctx: &egui::Context) -> Rect {
    let pass = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<(Rect, u64)>(pills_id())).filter(|(_, at)| at + 1 >= pass).map_or(Rect::NOTHING, |(r, _)| r)
}

/// The buttons for what's heard, in one row across `r`: like and dislike, comments and save.
/// Share is in the ⋮ menu. When there's no room for them all they slide, as far as `bleed`
/// past its sides.
pub(super) fn pills(app: &mut App, ui: &mut Ui, r: Rect, bleed: [f32; 2]) {
    const GAP: f32 = 8.0;
    let Some(heard) = app.playing_track().or(app.current()).cloned() else { return };
    let counts = app.counts.get(&heard.id).cloned().unwrap_or_default();
    let liked = app.heard_liked();
    let likes = if liked { counts.likes_liked.or(counts.likes) } else { counts.likes };
    let comments = app.show_comments && crate::jam::is_video_id(&heard.id);
    let thumb = app.rating_settings.player_button;
    let text = |ui: &Ui, s: &str| ui.painter().layout_no_wrap(s.to_owned(), theme::semibold(13.0), egui::Color32::PLACEHOLDER);
    let labelled = |ui: &Ui, s: &Option<String>| s.as_ref().map(|s| text(ui, s));
    let mut row = vec![(Pill::Rate, labelled(ui, &likes))];
    if comments {
        row.push((Pill::Comments, labelled(ui, &counts.comments)));
    }
    row.push((Pill::Save, Some(text(ui, crate::tr!("settings-save")))));
    type Row = [(Pill, Option<std::sync::Arc<egui::Galley>>)];
    let width = |(pill, label): &(Pill, Option<std::sync::Arc<egui::Galley>>), pad: f32| {
        let one = pad + PILL_ICON + label.as_ref().map_or(0.0, |g| 7.0 + g.size().x) + pad;
        if *pill == Pill::Rate && thumb { one + THUMB_W } else { one }
    };
    let whole = |row: &Row, pad: f32| row.iter().map(|one| width(one, pad)).sum::<f32>() + GAP * (row.len() - 1) as f32;
    let mut pad = 14.0;
    // All of them on screen, narrower if need be. Beside the cover there's no edge of the
    // screen for them to slide off: there Save then goes without its word, and last the
    // comments without their count.
    if whole(&row, pad) > r.width() {
        pad = 10.0;
    }
    if sideways() {
        for pill in [Pill::Save, Pill::Comments] {
            if whole(&row, pad) > r.width() {
                row.iter_mut().filter(|(p, _)| *p == pill).for_each(|(_, label)| *label = None);
            }
        }
    }
    let all = whole(&row, pad);
    // What's left of the width goes to them in equal parts, half to each side of what's on them.
    let extra = ((r.width() - all) / row.len() as f32).max(0.0);
    let widths: Vec<f32> = row.iter().map(|one| width(one, pad) + extra).collect();
    let draw = |app: &mut App, ui: &mut Ui| {
        for ((pill, label), w) in row.iter().zip(&widths) {
            let (at, _) = ui.allocate_exact_size(vec2(*w, r.height()), Sense::hover());
            one_pill(app, ui, at, pad + extra / 2.0, *pill, label.clone(), &heard, liked, thumb);
        }
    };
    let ctx = ui.ctx().clone();
    if all <= r.width() {
        let mut line = ui.new_child(egui::UiBuilder::new().max_rect(r).layout(egui::Layout::left_to_right(egui::Align::Min)));
        line.spacing_mut().item_spacing.x = GAP;
        draw(app, &mut line);
        ctx.data_mut(|d| d.remove::<(Rect, u64)>(pills_id()));
        return;
    }
    let wide = Rect::from_min_max(pos2(r.left() - bleed[0], r.top()), pos2(r.right() + bleed[1], r.bottom()));
    // The room at either end is part of what slides.
    let ends = bleed.map(|b| (b - GAP).max(0.0));
    let start = (ends[0] > 0.0).then_some(ends[0]);
    let slots: Vec<f32> = start.into_iter().chain(widths.iter().copied()).chain([ends[1]]).collect();
    let mut line = ui.new_child(egui::UiBuilder::new().max_rect(wide));
    widgets::h_scroll_widths(&mut line, "np-pills", 0, &slots, GAP, |ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        if let Some(w) = start {
            ui.allocate_exact_size(vec2(w, r.height()), Sense::hover());
        }
        draw(app, ui);
    });
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| d.insert_temp(pills_id(), (wide, pass)));
}

/// The dislike's half of its button.
const THUMB_W: f32 = 46.0;

#[allow(clippy::too_many_arguments)]
fn one_pill(app: &mut App, ui: &mut Ui, at: Rect, pad: f32, pill: Pill, label: Option<std::sync::Arc<egui::Galley>>, heard: &crate::model::Track, liked: bool, thumb: bool) {
    // A finger's height, though the button's drawn lower.
    let tall = |r: Rect| r.expand2(vec2(0.0, (44.0 - r.height()).max(0.0) / 2.0));
    let round = at.height() / 2.0;
    let (first, second) = if pill == Pill::Rate && thumb { at.split_left_right_at_x(at.right() - THUMB_W) } else { (at, Rect::NOTHING) };
    let commenting = pill == Pill::Comments && app.np_tab == NpTab::Comments;
    let name = match pill {
        Pill::Rate if liked => crate::tr!("ui-unlike"),
        Pill::Rate => crate::tr!("ui-like"),
        Pill::Comments => crate::tr!("player-comments"),
        Pill::Save => crate::tr!("ui-add-playlist"),
    };
    let id = ui.scope_id().with(("np-pill", pill as u8, &heard.id));
    let resp = named(ui.interact(tall(first), id, Sense::click()), name);
    let lit = |down: bool| theme::glass(if down { 0.2 } else { 0.11 });
    let ends = |left: bool, right: bool| {
        let r = |on: bool| if on { round as u8 } else { 0 };
        egui::CornerRadius { nw: r(left), sw: r(left), ne: r(right), se: r(right) }
    };
    ui.painter().rect_filled(first, ends(true, second == Rect::NOTHING), lit(resp.is_pointer_button_down_on() || commenting));
    let icon = pos2(first.left() + pad + PILL_ICON / 2.0, first.center().y);
    let ink = theme::text();
    match pill {
        Pill::Rate => {
            let gesture = super::ratings::like_gesture(ui, &resp, (), liked, None);
            let on = theme::anim_bool(ui.ctx(), ("np-liked", &heard.id), liked, 0.3);
            let size = PILL_ICON * (1.0 + 0.25 * (on * std::f32::consts::PI).sin());
            super::ratings::unlike_heart(ui, icon, size, on, theme::lerp_color(ink, theme::RED, on), theme::RED, gesture.progress);
            if gesture.hint {
                super::ratings::unlike_hint(ui, &resp);
            }
            if gesture.activate && let Some(action) = app.heard_like_action(!liked) {
                app.actions.push(action);
            }
        }
        Pill::Comments => {
            super::vector::comments(ui, icon, PILL_ICON, ink);
            if resp.clicked() {
                show(app, if commenting { NpTab::Art } else { NpTab::Comments });
            }
        }
        Pill::Save => {
            icon_at(ui, icon, icon::LIST_PLUS, PILL_ICON, ink);
            if resp.clicked() {
                app.actions.push(Action::AddToPlaylist(vec![heard.clone()]));
            }
        }
    }
    if let Some(g) = label {
        ui.painter().galley(pos2(icon.x + PILL_ICON / 2.0 + 7.0, first.center().y - g.size().y / 2.0), g, ink);
    }
    if second == Rect::NOTHING {
        return;
    }
    let disliked = app.ratings.get(&heard.id) == Some(crate::ytm::SongRating::Dislike);
    let resp = named(ui.interact(tall(second), id.with("dislike"), Sense::click()), if disliked { crate::tr!("ui-remove-dislike") } else { crate::tr!("ui-dislike-song") });
    ui.painter().rect_filled(second, ends(false, true), lit(resp.is_pointer_button_down_on()));
    ui.painter().vline(second.left(), second.y_range().shrink(9.0), egui::Stroke::new(1.0, theme::glass(0.2)));
    super::vector::dislike(ui, second.center() - vec2(1.0, 0.0), PILL_ICON, disliked, if disliked { theme::RED } else { ink });
    if resp.clicked() {
        app.actions.push(if disliked { Action::RemoveDislike(heard.id.clone()) } else { Action::Dislike(heard.clone()) });
    }
}

/// Now playing on `tab`. Opened again it's on the cover, unless the queue was left up.
fn show(app: &mut App, tab: NpTab) {
    app.np_tab = tab;
    app.queue_open = tab == NpTab::UpNext;
}

/// Over a page that has no tab of its own: its name, or `text`, after an arrow back to the
/// cover. Whether that was pressed.
pub(super) fn page_head(ui: &mut Ui, text: &str) -> bool {
    let back = icon_button(ui, icon::CHEVRON_LEFT, 21.0, crate::tr!("nav-back"), false).clicked();
    ui.label(egui::RichText::new(text).font(theme::semibold(16.0)).color(theme::text()));
    back
}

/// Song or Video, as one button in two halves in the middle of `at`. The side picked now.
pub(super) fn song_video(ui: &mut Ui, at: Rect, video: bool) -> Option<bool> {
    let labels = [crate::tr!("ui-song"), crate::tr!("ui-video")].map(|s| ui.painter().layout_no_wrap(s.to_owned(), theme::semibold(13.5), egui::Color32::PLACEHOLDER));
    let half = labels.iter().map(|g| g.size().x + 30.0).fold(66.0, f32::max).min(at.width() / 2.0);
    let whole = Rect::from_center_size(at.center(), vec2(half * 2.0, 34.0));
    // In line with the title under it, beside the cover.
    let whole = if sideways() { whole.translate(vec2(at.left() - whole.left(), 0.0)) } else { whole };
    ui.painter().rect_filled(whole, 17.0, theme::shade(0.28));
    ui.painter().rect_filled(whole, 17.0, theme::glass(0.06));
    let s = theme::anim_bool(ui.ctx(), "np-song-video", video, 0.2);
    let lit = Rect::from_min_size(pos2(whole.left() + half * s, whole.top()), vec2(half, whole.height()));
    ui.painter().rect_filled(lit, 17.0, theme::glass(0.2));
    let mut picked = None;
    for (i, (g, side)) in labels.into_iter().zip([false, true]).enumerate() {
        let r = Rect::from_min_size(pos2(whole.left() + half * i as f32, whole.top()), lit.size());
        let resp = named(ui.interact(r.expand2(vec2(0.0, 5.0)), ui.scope_id().with(("np-song-video", side)), Sense::click()), if side { crate::tr!("ui-video") } else { crate::tr!("ui-song") });
        ui.painter().galley(r.center() - g.size() / 2.0, g, if side == video { theme::text() } else { theme::text_dim() });
        if resp.clicked() {
            picked = Some(side);
        }
    }
    picked
}

/// How long the song is and where it is, seconds; where the seek line's being dragged to.
fn times(app: &App) -> (f32, f32) {
    let status = &app.audio.status;
    // A live stream has no end to go to.
    if app.is_live() {
        return (0.0, 0.0);
    }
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
    // The song's shape grows out of the line once it's known (Settings › Appearance).
    let wave = app.waveform(total);
    let grown = theme::anim_bool(ui.ctx(), resp.id.with("wave"), wave.is_some(), if wave.is_some() { 0.4 } else { 0.0 });
    if let Some(wave) = wave {
        let tall = Rect::from_center_size(line.center(), vec2(line.width(), 24.0 * grown));
        widgets::paint_wave(ui.painter(), wave, tall, egui::Align::Center, knob.x, (app.accent_color(), theme::glass(0.35)), grown);
    }
    if grown < 1.0 {
        ui.painter().rect_filled(line, 2.0, theme::glass(0.18).gamma_multiply(1.0 - grown));
        ui.painter().rect_filled(line.with_max_x(knob.x), 2.0, app.accent_color().gamma_multiply(1.0 - grown));
    }
    if app.is_live() {
        return (pos, total);
    }
    ui.painter().circle_filled(knob, if resp.dragged() { 8.0 } else { 6.0 }, theme::text());
    (pos, total)
}

/// The height of the seek line and its times over the bar on a phone upright.
pub(super) const SEEK_H: f32 = 42.0;

/// The seek line with its times under it, at the bottom of Now playing on a phone upright.
pub(super) fn seek(app: &mut App, ui: &mut Ui, r: Rect) {
    let line = Rect::from_min_size(pos2(r.left(), r.top() + 12.0), vec2(r.width(), 4.0));
    let (pos, total) = seek_line(app, ui, line);
    if app.is_live() {
        widgets::live_badge_at(ui, pos2(line.left(), line.bottom() + 8.0), Align2::LEFT_TOP, theme::semibold(12.0), theme::text());
        return;
    }
    let font = theme::regular(12.0);
    ui.painter().text(pos2(line.left(), line.bottom() + 8.0), Align2::LEFT_TOP, fmt_time(pos as u32), font.clone(), theme::text_dim());
    ui.painter().text(pos2(line.right(), line.bottom() + 8.0), Align2::RIGHT_TOP, fmt_time(total as u32), font, theme::text_dim());
}

/// Now playing's controls on a phone upright: the transport, and its pages' tabs under it.
fn transport(app: &mut App, ui: &mut Ui, full: Rect, now: f64) {
    let (cx, cy) = (full.center().x, full.top() + 32.0);
    // Shuffle and repeat at the sides, in line with the seek line's ends.
    let out = (full.width() / 2.0 - SIDE - 10.0).min(190.0);
    controls(app, ui, |at| pos2(cx + if at.abs() > 1.5 { out * at.signum() } else { out * 0.54 * at }, cy), 31.0, now);
    let row = full.with_min_y(full.top() + 68.0);
    let w = row.width() / PAGES as f32;
    pages(app, ui, |i| Rect::from_min_size(pos2(row.left() + w * i as f32, row.top()), vec2(w, row.height())), false);
}

/// Now playing's controls on a phone on its side, in one row: the transport, the seek line
/// between its times, then the pages' tabs.
fn low_transport(app: &mut App, ui: &mut Ui, full: Rect, now: f64) {
    const STEP: f32 = 48.0;
    let cy = full.center().y;
    let left = full.left() + 16.0;
    let right = full.right() - 16.0;
    controls(app, ui, |at| pos2(left + STEP * (at + 2.5), cy), 21.0, now);
    // Room for an hour's worth of digits at either end.
    const TIME_W: f32 = 54.0;
    let words: Vec<f32> = page_names().iter().map(|s| ui.painter().layout_no_wrap((*s).to_owned(), page_font(), egui::Color32::PLACEHOLDER).size().x + 24.0).collect();
    let (icons, widths) = low_tabs(right - left - STEP * 5.0 - TIME_W * 2.0, &words);
    let tabs = right - widths.iter().sum::<f32>();
    let line = Rect::from_min_max(pos2(left + STEP * 5.0 + TIME_W, cy - 2.0), pos2(tabs - TIME_W, cy + 2.0));
    let (pos, total) = seek_line(app, ui, line);
    let font = theme::regular(12.0);
    if app.is_live() {
        widgets::live_badge_at(ui, pos2(line.left() - 12.0, cy), Align2::RIGHT_CENTER, theme::semibold(12.0), theme::text());
    } else {
        ui.painter().text(pos2(line.left() - 12.0, cy), Align2::RIGHT_CENTER, fmt_time(pos as u32), font.clone(), theme::text_dim());
        ui.painter().text(pos2(line.right() + 12.0, cy), Align2::LEFT_CENTER, fmt_time(total as u32), font, theme::text_dim());
    }
    pages(app, ui, |i| Rect::from_min_size(pos2(tabs + widths[..i].iter().sum::<f32>(), full.top()), vec2(widths[i], full.height())), icons);
}

/// The pages' tabs on a phone on its side, with `room` for them and the seek line: whether
/// they're icons, their names (`words` wide) leaving too little of the line, and how wide each is.
fn low_tabs(room: f32, words: &[f32]) -> (bool, Vec<f32>) {
    if room - words.iter().sum::<f32>() >= 150.0 { (false, words.to_vec()) } else { (true, vec![44.0; words.len()]) }
}

/// Shuffle, previous, play (`r` round), next and repeat, from -2 to 2, each where `place`
/// puts it.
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
    // Off, on, then Smart shuffle where it's allowed (Settings › Playback).
    let smart_ok = app.smart_shuffle_enabled && !app.phone_plays();
    let (mode, next_mode, name) = match (app.queue.shuffled(), smart_ok, app.smart_shuffle) {
        (false, ..) => (ShuffleState::Off, ShuffleState::On, crate::tr!("settings-shuffle-tip-off")),
        (true, true, true) => (ShuffleState::Smart, ShuffleState::Off, crate::tr!("settings-shuffle-tip-smart")),
        (true, true, false) => (ShuffleState::On, ShuffleState::Smart, crate::tr!("settings-shuffle-tip-on-smart")),
        (true, false, _) => (ShuffleState::On, ShuffleState::Off, crate::tr!("settings-shuffle-tip-on")),
    };
    let shuffle = if mode == ShuffleState::Smart {
        let r = Rect::from_center_size(place(-2.0), Vec2::splat(37.0));
        let resp = named(ui.interact(r, ui.scope_id().with("phone-smart-shuffle"), Sense::click()), name);
        super::vector::lucide(ui, super::vector::SMART_SHUFFLE, r.center(), 21.0, accent);
        ui.painter().circle_filled(pos2(r.center().x, r.bottom() + 2.0), 2.0, accent);
        resp.clicked()
    } else {
        button(ui, -2.0, icon::SHUFFLE, name, mode == ShuffleState::On, 21.0)
    };
    let prev = button(ui, -1.0, icon::SKIP_BACK, crate::tr!("ui-previous"), false, 27.0);
    let next = button(ui, 1.0, icon::SKIP_FORWARD, crate::tr!("ui-next"), false, 27.0);
    let again = button(ui, 2.0, repeat, crate::tr!("ui-repeat"), repeats, 21.0);
    play_button(app, ui, place(0.0), r, true, now);
    if shuffle {
        app.actions.push(Action::SetShuffleMode(next_mode));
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
}

const PAGES: usize = 3;

fn page_names() -> [&'static str; PAGES] {
    [crate::tr!("ui-up-next"), crate::tr!("settings-lyrics"), crate::tr!("player-related")]
}

fn page_font() -> egui::FontId {
    theme::semibold(13.5)
}

/// Now playing's pages (the queue, the lyrics and what's related), each a tab filling its
/// `place`: a press opens it, or on the open one goes back to the cover.
fn pages(app: &mut App, ui: &mut Ui, place: impl Fn(usize) -> Rect, icons: bool) {
    // Dimmed and dead with no lyrics to swap to: the cover stays.
    let lyrics_off = app.no_lyrics() || app.shown_video().is_some();
    let tabs: [_; PAGES] = [(NpTab::UpNext, icon::LIST_MUSIC, false), (NpTab::Lyrics, icon::MIC_VOCAL, lyrics_off), (NpTab::Related, icon::RADIO, false)];
    for (i, ((tab, glyph, off), name)) in tabs.into_iter().zip(page_names()).enumerate() {
        let r = place(i);
        let here = app.np_tab == tab && !off;
        let resp = named(ui.interact(r, ui.scope_id().with(("np-page", i)), if off { Sense::hover() } else { Sense::click() }), name);
        let s = theme::anim_bool(ui.ctx(), resp.id.with("s"), here, 0.15);
        let rest = if off { theme::with_alpha(theme::text_dim(), 0.4) } else { theme::text_dim() };
        let color = theme::lerp_color(rest, theme::text(), s);
        let c = r.center();
        let half = if icons {
            icon_at(ui, c, glyph, 20.0, color);
            10.0
        } else {
            let g = widgets::galley(ui, name, page_font(), color, r.width() - 6.0);
            let size = g.size();
            ui.painter().galley(c - size / 2.0, g, color);
            size.x / 2.0
        };
        if s > 0.0 {
            let line = Rect::from_center_size(pos2(c.x, c.y + 15.0), vec2(half * 2.0 * s, 2.5));
            ui.painter().rect_filled(line, 1.25, theme::with_alpha(app.accent_color(), s));
        }
        if resp.clicked() {
            show(app, if here { NpTab::Art } else { tab });
        }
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
    fn on_its_side_the_seek_line_keeps_room_and_the_tabs_are_words_where_they_fit() {
        // The bar's width inside the notch, smallest phone to largest, without its sides,
        // the transport and the times.
        for (w, icons) in [(667.0, true), (750.0, false), (832.0, false)] {
            let room = w - 32.0 - 48.0 * 5.0 - 54.0 * 2.0;
            let (as_icons, widths) = low_tabs(room, &[78.0, 66.0, 74.0]);
            assert_eq!(as_icons, icons, "{w}");
            assert!(room - widths.iter().sum::<f32>() >= 140.0, "{w}");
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
