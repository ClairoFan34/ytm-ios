//! Aeri Link as an iPhone shows it: the computers it's paired with, pairing with one, and
//! where the music plays.

use std::net::SocketAddr;

use eframe::egui::{self, Color32, Rect, Sense, Ui, pos2, vec2};

use super::{PhoneIs, last_here};
use crate::aerilink::{Fail, Pairing, typed};
use crate::theme::{self, icon};
use crate::ui::pages::{self, divider, setting_row, settings_section, toggle};
use crate::ui::{App, Dialog, dialogs, sheet, widgets};

/// The window to pair with a computer, as far as it's filled in.
#[derive(Default)]
pub(in crate::ui) struct PairComputer {
    /// The computer picked of the ones found.
    picked: Option<String>,
    /// Its address is typed instead.
    by_address: bool,
    address: String,
    code: String,
}

impl PairComputer {
    /// Where to connect, once that much is filled in.
    fn at(&self, near: &[crate::aerilink::Near]) -> Option<(Option<String>, Vec<SocketAddr>)> {
        if self.by_address {
            return Some((None, vec![typed(&self.address)?]));
        }
        let n = near.iter().find(|n| Some(&n.id) == self.picked.as_ref())?;
        Some((Some(n.id.clone()), n.at.clone()))
    }
}

fn why(fail: Fail) -> &'static str {
    match fail {
        Fail::Unreachable => tr!("computer-fail-unreachable"),
        Fail::NoCode => tr!("computer-fail-no-code"),
        Fail::Tries => tr!("computer-fail-tries"),
        Fail::WrongCode => tr!("computer-fail-code"),
        Fail::Busy => tr!("computer-fail-busy"),
        Fail::NotAeri => tr!("computer-fail-not-aeri"),
        Fail::Lost | Fail::Unpaired => tr!("computer-fail-lost"),
        Fail::NotSaved => tr!("computer-fail-not-saved"),
    }
}

fn text(ui: &mut Ui, text: &str, px: f32, color: Color32) {
    ui.add(egui::Label::new(egui::RichText::new(text).font(theme::regular(px)).color(color)).wrap());
}

/// A place the music can play: `note` under its name says why it can't, or what's going on. The
/// one it plays at is marked, with a circle going round while it's `coming`.
fn row(ui: &mut Ui, glyph: Option<char>, name: &str, note: Option<&str>, on: bool, selected: bool, coming: bool) -> bool {
    let sense = if on { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), if note.is_some() { 60.0 } else { sheet::ROW }), sense);
    let resp = widgets::named(resp, name);
    let h = theme::anim_bool(ui.ctx(), resp.id.with("h"), on && resp.hovered(), 0.12);
    if h > 0.0 || selected {
        ui.painter().rect_filled(rect, theme::menu_item_radius(), theme::glass(0.05 * f32::from(u8::from(selected)) + 0.08 * h));
    }
    let (dim, full) = if on || selected { (theme::text_dim(), theme::text()) } else { (theme::text_faint(), theme::text_faint()) };
    let at = pos2(rect.left() + 24.0, rect.center().y);
    match glyph {
        Some(g) => widgets::icon_at(ui, at, g, 19.0, dim),
        None => pages::phone_icon(ui, at, 19.0, dim),
    }
    let (x, w) = (rect.left() + 48.0, rect.width() - 48.0 - 40.0);
    let font = if selected { theme::semibold(16.0) } else { theme::regular(16.0) };
    let y = rect.center().y - if note.is_some() { 20.0 } else { 10.5 };
    widgets::text_at_elided(ui, pos2(x, y), name, font, full, w);
    if let Some(note) = note {
        widgets::text_at_elided(ui, pos2(x, y + 22.0), note, theme::regular(13.0), theme::text_dim(), w);
    }
    if selected {
        pages::picked_mark(ui, pos2(rect.right() - 20.0, rect.center().y), coming);
    }
    resp.clicked()
}

/// Now playing's button for where the music plays, this iPhone or a computer, once there's a
/// computer to choose. Whether a finger or the pointer is on it.
pub(in crate::ui) fn place_button(app: &mut App, ui: &mut Ui) -> bool {
    if !super::dials() || !app.phones.link.has_phones() {
        return false;
    }
    let there = app.phone_place();
    let resp = widgets::icon_button(ui, icon::MONITOR_SPEAKER, 19.0, tr!("computer-play-on"), there.is_some());
    if there.is_some() {
        widgets::icon_at(ui, resp.rect.center(), icon::MONITOR_SPEAKER, 19.0, app.accent_color());
    }
    if resp.clicked() {
        app.dial_now();
    }
    widgets::menu_title(&resp, tr!("computer-play-on"));
    let popup = widgets::menu_popup(&resp);
    // It stays open on a pick, to watch the music get there.
    popup.close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        // They connect while it's open.
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
        widgets::menu_body(ui, 300.0);
        let places = app.phone_places();
        let here = places.iter().all(|p| p.is == PhoneIs::NotIt);
        if row(ui, None, tr!("settings-this-computer"), None, true, here, false) && !here {
            app.back_from_phone();
        }
        for (i, p) in places.iter().enumerate() {
            let note = match p.is {
                PhoneIs::Reconnecting => Some(tr!("settings-link-reconnecting")),
                PhoneIs::NotIt if !p.here => Some(tr!("settings-link-open-there")),
                _ => None,
            };
            let selected = p.is != PhoneIs::NotIt;
            let picked = ui.push_id(i, |ui| row(ui, Some(icon::MONITOR_SPEAKER), &p.name, note, p.to.is_some(), selected, selected && p.is != PhoneIs::Place)).inner;
            if picked
                && !selected
                && let Some(to) = p.to
            {
                app.move_to_phone(to, &p.name);
            }
        }
        // The iPhone's own buttons turn the iPhone up or down, not the computer.
        if places.iter().any(|p| p.is == PhoneIs::Place) {
            widgets::menu_divider(ui);
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), sheet::ROW), Sense::hover());
            widgets::icon_at(ui, pos2(r.left() + 24.0, r.center().y), icon::VOLUME_2, 19.0, theme::text_dim());
            let slider = Rect::from_min_max(pos2(r.left() + 52.0, r.top() + 6.0), pos2(r.right() - 20.0, r.bottom() - 6.0));
            crate::ui::shell::volume_slider(app, ui, slider, "computer-volume");
        }
    });
    resp.contains_pointer() || resp.is_pointer_button_down_on() || resp.clicked()
}

impl App {
    /// Pairing with a computer: which, and the code it shows. False once it's closed.
    pub(in crate::ui) fn pair_computer_dialog(&mut self, ctx: &egui::Context) -> bool {
        let Some(Dialog::PairComputer(mut d)) = self.dialog.take() else { return false };
        let (near, denied) = self.phones.link.near();
        // With one there's nothing to choose.
        if d.picked.as_ref().is_none_or(|id| near.iter().all(|n| n.id != *id)) {
            d.picked = if near.len() == 1 { Some(near[0].id.clone()) } else { None };
        }
        let pairing = self.phones.link.pairing();
        let trying = pairing == Pairing::Trying;
        let accent = self.accent_color();
        let was = (d.picked.clone(), d.by_address, d.address.clone(), d.code.clone());
        let modal = sheet::dialog(ctx, egui::Id::unique("pair-computer"), 440.0, dialogs::DIALOG, |ui| {
            ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
            sheet::heading(ui, tr!("computer-pair"), 10.0);
            text(ui, tr!("computer-pair-body"), 14.0, theme::text_dim());
            ui.add_space(16.0);
            if d.by_address {
                dialogs::text_field(ui, tr!("computer-address"), &mut d.address, false, "192.168.1.20");
                ui.add_space(8.0);
                text(ui, tr!("computer-address-desc"), 12.5, theme::text_faint());
            } else {
                for n in &near {
                    if ui.push_id(&n.id, |ui| row(ui, Some(icon::MONITOR_SPEAKER), &n.name, None, true, d.picked.as_ref() == Some(&n.id), false)).inner {
                        d.picked = Some(n.id.clone());
                    }
                }
                if near.is_empty() {
                    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
                    if !denied {
                        pages::spinner(ui, pos2(r.left() + 20.0, r.center().y), 7.0, theme::text_dim());
                        widgets::text_at_elided(ui, pos2(r.left() + 42.0, r.center().y - 9.5), tr!("computer-looking"), theme::regular(14.5), theme::text_dim(), r.width() - 42.0);
                    } else {
                        ui.scope_builder(egui::UiBuilder::new().max_rect(r), |ui| text(ui, tr!("computer-denied"), 14.0, theme::text()));
                    }
                }
            }
            ui.add_space(12.0);
            let other = if d.by_address { tr!("computer-by-list") } else { tr!("computer-by-address") };
            if widgets::pill(ui, other, None, false).clicked() {
                d.by_address = !d.by_address;
            }
            ui.add_space(18.0);
            dialogs::text_field(ui, tr!("computer-code"), &mut d.code, false, "123 456");
            // As it's shown there, a space may be typed too.
            d.code.retain(|c| c.is_ascii_digit() || c == ' ');
            if let Pairing::Failed(fail) = pairing {
                ui.add_space(12.0);
                text(ui, why(fail), 14.0, theme::text());
            }
            ui.add_space(20.0);
            let digits: String = d.code.chars().filter(char::is_ascii_digit).collect();
            let at = d.at(&near).filter(|_| digits.len() == 6 && !trying);
            let label = if trying { tr!("computer-connecting") } else { tr!("computer-connect") };
            let (ok, _, cancel) = dialogs::dialog_buttons_or(ui, label, None, tr!("ui-cancel"), at.is_some(), accent);
            (at.filter(|_| ok).map(|(id, at)| (id, at, digits)), cancel)
        });
        let (go, cancel) = modal.inner;
        if was != (d.picked.clone(), d.by_address, d.address.clone(), d.code.clone()) {
            // Something else is to be tried: what went wrong before is over.
            self.phones.link.pairing_seen();
        }
        if let Some((id, at, code)) = go {
            self.phones.link.pair(id, at, code);
            // A code is good for one try or a few, so a wrong one is typed anew.
            d.code.clear();
        }
        let open = !cancel && !modal.closed && !modal.escaped;
        if open {
            self.dialog = Some(Dialog::PairComputer(d));
        } else {
            self.phones.link.pairing_seen();
        }
        open
    }
}

/// Settings › Connections › Aeri on your computer.
pub(super) fn settings(app: &mut App, ui: &mut Ui) {
    settings_section(ui, tr!("computer-section"), None, None, |ui| {
        setting_row(ui, tr!("computer-pair"), Some(tr!("computer-pair-desc")), |ui| {
            if widgets::pill(ui, tr!("computer-connect"), None, false).clicked() {
                app.dialog = Some(Dialog::PairComputer(PairComputer::default()));
            }
        });
        let left_out = crate::sources::current().iter().filter(|s| crate::sources::on_this_computer(&s.url)).count();
        for p in app.phones.link.phones() {
            ui.push_id(&p.id, |ui| {
                divider(ui);
                let now = if p.here.is_some() {
                    tr!("settings-link-here-now").to_owned()
                } else if app.phones.link.turned_down(&p.id) {
                    tr!("computer-forgot-this").to_owned()
                } else {
                    last_here(p.last_seen, crate::unix_secs())
                };
                let mut forget = false;
                setting_row(ui, &p.name, Some(&now), |ui| {
                    forget = widgets::pill(ui, tr!("settings-link-forget"), None, false).clicked();
                });
                divider(ui);
                let title = tr!("settings-link-share-sources", name = p.name.as_str());
                let mut desc = tr!("settings-link-share-sources-desc", name = p.name.as_str());
                if left_out > 0 {
                    desc = format!("{desc} {}", tr!("settings-link-share-sources-left-out", count = left_out));
                }
                let mut share = p.share_sources;
                setting_row(ui, &title, Some(&desc), |ui| {
                    if toggle(ui, &mut share, &title).changed() {
                        app.phones.link.share_sources(&p.id, share);
                        app.phones.forget_times(app.backend.data_dir());
                    }
                });
                divider(ui);
                let title = tr!("settings-link-share-plays", name = p.name.as_str());
                let desc = tr!("settings-link-share-plays-desc", name = p.name.as_str());
                let mut share = p.share_plays;
                setting_row(ui, &title, Some(&desc), |ui| {
                    if toggle(ui, &mut share, &title).changed() {
                        app.phones.link.share_plays(&p.id, share);
                        app.phones.forget_times(app.backend.data_dir());
                    }
                });
                divider(ui);
                let title = tr!("computer-share-settings", name = p.name.as_str());
                let mut share = p.share_settings;
                setting_row(ui, &title, Some(tr!("computer-share-settings-desc")), |ui| {
                    if toggle(ui, &mut share, &title).changed() {
                        app.phones.link.share_settings(&p.id, share);
                        app.phones.forget_times(app.backend.data_dir());
                    }
                });
                if forget {
                    app.forget_phone(&p.id);
                }
            });
        }
        if app.phones.link.has_phones() {
            divider(ui);
            let mut sync = false;
            setting_row(ui, tr!("settings-link-sync"), Some(tr!("settings-link-sync-desc")), |ui| {
                sync = widgets::pill(ui, tr!("settings-link-sync"), None, false).clicked();
            });
            if sync {
                app.sync_now();
                app.toast(tr!("settings-link-sync-done"));
            }
        }
    });
}
