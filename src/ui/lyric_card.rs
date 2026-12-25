//! iPhone: a few lines of the song's lyrics as a picture to share. The ⋯ menu's row in
//! Now playing's lyrics asks for one; the lines are picked, the card drawn and shared
//! natively (ios/lyriccard.m), which sets any alphabet in the system's fonts.

use egui::load::BytesPoll;
use egui::{Id, Ui};

use super::{App, widgets};
use crate::lyrics::Line;
use crate::model::Track;
use crate::theme::icon;

/// A card holds a short quote, not the song.
const MAX_LINES: usize = 4;
/// And this many characters in all. One line alone may be longer: the card cuts it.
const MAX_CHARS: usize = 200;
/// The cover's size on the card is 160 px; this is one the app is likely to have.
const COVER_PX: u32 = 544;
/// After this long the card is made without the cover.
const COVER_WAIT: f64 = 3.0;

fn id() -> Id {
    Id::unique("lyric-card-wanted")
}

/// The lines that can go on a card, with when each starts: not the breaks nobody sings over.
fn singable(lines: &[Line]) -> Vec<(i32, String)> {
    lines.iter().filter(|l| !l.instrumental).map(|l| (l.start, crate::lyrics::line_words(l))).filter(|(_, t)| !t.is_empty()).collect()
}

/// The line being sung at `ms`: the last one begun.
fn sung(lines: &[(i32, String)], ms: i32) -> usize {
    lines.iter().rposition(|(start, _)| *start <= ms).unwrap_or(0)
}

/// The row in the ⋯ menu, for a song with lyrics.
pub(super) fn menu_row(app: &App, ui: &mut Ui) {
    if app.lyric_choice().is_some_and(|l| !singable(&l.lines).is_empty()) && widgets::menu_action(ui, Some(icon::COPY), crate::tr!("player-lyric-card")) {
        let now = ui.input(|i| i.time);
        ui.ctx().data_mut(|d| d.insert_temp(id(), now));
        egui::Popup::close_all(ui.ctx());
    }
}

/// Every frame: once a card was asked for, waits for the cover and shows the lines.
pub(super) fn poll(app: &App, ctx: &egui::Context) {
    let now = ctx.input(|i| i.time);
    // Dev hook: YTM_LYRIC_CARD=1 asks for a card once the lyrics are in.
    if super::dev_var("YTM_LYRIC_CARD").is_some() && app.lyric_choice().is_some() && !ctx.data(|d| d.get_temp::<bool>(id()).unwrap_or(false)) {
        ctx.data_mut(|d| {
            d.insert_temp(id(), true);
            d.insert_temp(id(), now);
        });
    }
    let Some(since) = ctx.data(|d| d.get_temp::<f64>(id())) else { return };
    let (Some(lyrics), Some(track)) = (app.lyric_choice(), app.playing_track()) else {
        ctx.data_mut(|d| d.remove::<f64>(id()));
        return;
    };
    let cover = match cover_bytes(ctx, track) {
        Cover::Loading if now - since < COVER_WAIT => {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
            return;
        }
        Cover::Ready(bytes) => Some(bytes),
        _ => None,
    };
    ctx.data_mut(|d| d.remove::<f64>(id()));
    let lines = singable(&lyrics.lines);
    let status = &app.audio.status;
    // Plain lyrics have no times: their list opens at the top, with nothing ticked.
    let current = lyrics.lines.iter().any(|l| l.start > 0).then(|| {
        let ms = (status.position_smooth().saturating_sub(status.lyric_latency())).as_millis() as i32;
        sung(&lines, ms)
    });
    show(track, &lines, current, cover.as_deref());
}

enum Cover {
    Ready(egui::load::Bytes),
    Loading,
    None,
}

/// The cover's file: from the net, or for a downloaded song without it, from the song's.
fn cover_bytes(ctx: &egui::Context, track: &Track) -> Cover {
    let remote = crate::model::pick_thumb(&track.thumbs, COVER_PX).map(|t| crate::model::sized_for(&t.url, COVER_PX, false));
    let file = crate::downloads::is_listed(track).then(|| format!("{}{}", crate::images::FILE_COVER, track.id));
    for uri in remote.into_iter().chain(file) {
        match ctx.try_load_bytes(&uri) {
            Ok(BytesPoll::Ready { bytes, .. }) => return Cover::Ready(bytes),
            Ok(BytesPoll::Pending { .. }) => return Cover::Loading,
            Err(_) => {}
        }
    }
    Cover::None
}

/// The card's background, top and bottom, out of the cover's colours: the two strongest
/// hues, each dark enough for white text. Grey covers give greys.
fn colors(cover: Option<&[u8]>) -> [[u8; 3]; 2] {
    let Some(picture) = cover.and_then(|b| image::load_from_memory(b).ok()) else {
        return [[58, 58, 70], [20, 20, 26]];
    };
    let small = picture.thumbnail(48, 48).to_rgb8();
    // Twelve hues: how much colour each has, and the sum of it.
    let mut hues = [(0.0f32, [0.0f32; 3]); 12];
    let mut all = [0.0f32; 3];
    for p in small.pixels() {
        let rgb = p.0.map(f32::from);
        for (sum, c) in all.iter_mut().zip(rgb) {
            *sum += c;
        }
        let [r, g, b] = rgb;
        let (max, min) = (r.max(g).max(b), r.min(g).min(b));
        let spread = max - min;
        // Near grey or near black says nothing about the cover's colour.
        if max < 40.0 || spread / max < 0.25 {
            continue;
        }
        let hue = if max == r { ((g - b) / spread).rem_euclid(6.0) } else if max == g { (b - r) / spread + 2.0 } else { (r - g) / spread + 4.0 };
        let bucket = &mut hues[(hue * 2.0) as usize % 12];
        let weight = spread / 255.0;
        bucket.0 += weight;
        for (sum, c) in bucket.1.iter_mut().zip(rgb) {
            *sum += c * weight;
        }
    }
    let count = (small.width() * small.height()).max(1) as f32;
    let average = all.map(|c| c / count);
    let mut order: Vec<usize> = (0..12).collect();
    order.sort_by(|&a, &b| hues[b].0.total_cmp(&hues[a].0));
    // Colour on less than a hundredth or so of the cover is a speck, not its colour.
    let colored = |i: usize| (hues[i].0 > count * 0.01).then(|| hues[i].1.map(|c| c / hues[i].0));
    let first = colored(order[0]).unwrap_or(average);
    let second = colored(order[1]).unwrap_or(first);
    [darkened(first, 0.11), darkened(second, 0.028)]
}

/// How light a colour looks, 0 to 1 (WCAG's relative luminance).
fn luminance(rgb: [f32; 3]) -> f32 {
    let [r, g, b] = rgb.map(|c| {
        let c = c / 255.0;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    });
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// The colour scaled to look as light as `target`, its hue kept.
fn darkened(rgb: [f32; 3], target: f32) -> [u8; 3] {
    let (mut low, mut high) = (0.0f32, 4.0f32);
    for _ in 0..24 {
        let k = (low + high) / 2.0;
        if luminance(rgb.map(|c| (c * k).min(255.0))) > target { high = k } else { low = k }
    }
    rgb.map(|c| (c * low).min(255.0) as u8)
}

/// What the native side is told, as JSON.
fn request(track: &Track, lines: &[(i32, String)], current: Option<usize>, colors: [[u8; 3]; 2]) -> serde_json::Value {
    let lines: Vec<_> = lines.iter().map(|(_, text)| serde_json::json!({ "text": text, "rtl": crate::bidi::rtl_base(text) })).collect();
    serde_json::json!({
        "lines": lines,
        "current": current,
        "title": track.title,
        "artist": track.artist_line(),
        "colors": colors,
        "maxLines": MAX_LINES,
        "maxChars": MAX_CHARS,
        "strings": {
            "pick": crate::tr!("player-lyric-card-pick"),
            "card": crate::tr!("player-lyric-card-title"),
            "hint": crate::tr!("player-lyric-card-hint", max = MAX_LINES),
            "next": crate::tr!("player-lyric-card-next"),
            "cancel": crate::tr!("ui-cancel"),
        },
    })
}

#[cfg(target_os = "ios")]
fn show(track: &Track, lines: &[(i32, String)], current: Option<usize>, cover: Option<&[u8]>) {
    unsafe extern "C" {
        fn aeri_lyric_card(json: *const std::ffi::c_char, cover: *const u8, len: usize);
    }
    let json = request(track, lines, current, colors(cover)).to_string();
    let Ok(json) = std::ffi::CString::new(json) else { return };
    let cover = cover.unwrap_or_default();
    // SAFETY: both outlive the call, which copies them; on the main thread, which egui
    // draws on.
    unsafe { aeri_lyric_card(json.as_ptr(), cover.as_ptr(), cover.len()) }
}

#[cfg(not(target_os = "ios"))]
fn show(track: &Track, lines: &[(i32, String)], current: Option<usize>, cover: Option<&[u8]>) {
    let _ = request(track, lines, current, colors(cover));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(start: i32, text: &str, instrumental: bool) -> Line {
        Line { start, dur: 1000, text: text.into(), parts: Vec::new(), agent: None, instrumental, translations: Vec::new(), romanization: None, timed_roman: Vec::new(), section: None }
    }

    #[test]
    fn breaks_and_empty_lines_are_left_off() {
        let lines = [line(0, "", true), line(1000, "one", false), line(2000, "  ", false), line(3000, "שלום", false)];
        assert_eq!(singable(&lines), [(1000, "one".into()), (3000, "שלום".into())]);
    }

    #[test]
    fn the_sung_line_is_the_last_begun() {
        let lines = [(1000, "a".into()), (3000, "b".into())];
        assert_eq!([sung(&lines, 0), sung(&lines, 2999), sung(&lines, 3000), sung(&lines, 90_000)], [0, 0, 1, 1]);
    }

    #[test]
    fn white_text_reads_on_any_covers_colors() {
        for rgb in [[255, 255, 255], [255, 230, 0], [0, 200, 255], [3, 3, 3], [120, 120, 120]] {
            let png = {
                let mut out = std::io::Cursor::new(Vec::new());
                image::RgbImage::from_pixel(8, 8, image::Rgb(rgb)).write_to(&mut out, image::ImageFormat::Png).unwrap();
                out.into_inner()
            };
            for c in colors(Some(&png)) {
                let contrast = 1.05 / (luminance(c.map(f32::from)) + 0.05);
                assert!(contrast > 6.0, "{rgb:?} gave {c:?}");
            }
        }
    }

    #[test]
    fn a_colored_cover_keeps_its_hue() {
        let mut out = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(8, 8, image::Rgb([220, 30, 40])).write_to(&mut out, image::ImageFormat::Png).unwrap();
        let [top, _] = colors(Some(&out.into_inner()));
        assert!(top[0] > 2 * top[1] && top[0] > 2 * top[2], "{top:?}");
    }
}
