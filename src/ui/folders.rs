//! Folders for Library › Playlists on a phone. Kept in the app only: a folder groups
//! playlists by their ids, and nothing about it goes to the account.

use egui::{Rect, RichText, Sense, Ui, Vec2, pos2, vec2};
use serde::{Deserialize, Serialize};

use super::widgets::{self, icon_at, menu_action, menu_body, named, pill};
use super::{Action, LibTab, Page};
use crate::model::{Card, Target};
use crate::theme::{self, icon};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Folder {
    pub id: u64,
    pub name: String,
    /// Playlist ids. One the library doesn't list is kept, and shows when it does again.
    pub playlists: Vec<String>,
}

pub fn get(folders: &[Folder], id: u64) -> Option<&Folder> {
    folders.iter().find(|f| f.id == id)
}

/// The folder `playlist` is in.
pub fn of<'a>(folders: &'a [Folder], playlist: &str) -> Option<&'a Folder> {
    folders.iter().find(|f| f.playlists.iter().any(|p| p == playlist))
}

/// A new, empty folder, after the others. Its id.
pub fn add(folders: &mut Vec<Folder>, name: &str) -> u64 {
    let id = folders.iter().map(|f| f.id).max().map_or(1, |m| m + 1);
    folders.push(Folder { id, name: name.to_owned(), playlists: Vec::new() });
    id
}

/// Moves `playlist` into the folder `into`, or out of any with `None`. It is in one at most.
pub fn put(folders: &mut [Folder], playlist: &str, into: Option<u64>) {
    for f in folders {
        f.playlists.retain(|p| p != playlist);
        if Some(f.id) == into {
            f.playlists.push(playlist.to_owned());
        }
    }
}

/// Which of `order` (indices into `cards`) Library › Playlists lists on their own: the
/// pinned ones, in a folder or not, and those in no folder.
pub fn outside(folders: &[Folder], pinned: &[String], cards: &[Card], order: Vec<usize>) -> Vec<usize> {
    order.into_iter().filter(|&i| !matches!(&cards[i].target, Target::Playlist(id) if !pinned.contains(id) && of(folders, id).is_some())).collect()
}

/// Which of `order` are in `folder`.
pub fn inside(folder: &Folder, cards: &[Card], order: Vec<usize>) -> Vec<usize> {
    order.into_iter().filter(|&i| matches!(&cards[i].target, Target::Playlist(id) if folder.playlists.contains(id))).collect()
}

/// A folder's tile in the grid: up to four of its playlists' covers, its name and how many
/// it holds. A tap opens it; its ⋮ renames or removes it, or on an iPhone holding it does.
pub fn card(ui: &mut Ui, f: &Folder, cards: &[Card], side: f32, acts: &mut Vec<Action>) {
    let (rect, resp) = ui.allocate_exact_size(vec2(side, side + 58.0), Sense::click());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let resp = named(resp, &f.name);
    let img = Rect::from_min_size(rect.min, Vec2::splat(side));
    let radius = theme::card_radius().min(side / 2.0);
    ui.painter().rect_filled(img, radius, theme::glass(0.08));
    let held: Vec<&Card> = cards.iter().filter(|c| matches!(&c.target, Target::Playlist(id) if f.playlists.contains(id))).collect();
    if held.is_empty() {
        icon_at(ui, img.center(), icon::FOLDER_OPEN, side * 0.34, theme::text_dim());
    } else {
        let inner = img.shrink(side * 0.08);
        let gap = side * 0.04;
        let tile = (inner.width() - gap) / 2.0;
        // Four places, the empty ones faint, so one playlist doesn't pass for a cover.
        for k in 0..4 {
            let at = Rect::from_min_size(inner.min + vec2((k % 2) as f32, (k / 2) as f32) * (tile + gap), Vec2::splat(tile));
            match held.get(k) {
                Some(c) => widgets::paint_cover(ui, at, &c.thumbs, theme::corner(6.0).into(), 1.0),
                None => {
                    ui.painter().rect_filled(at, theme::corner(6.0), theme::glass(0.05));
                }
            }
        }
    }
    let y = img.bottom() + 10.0;
    widgets::text_at(ui, pos2(rect.left(), y), &f.name, theme::semibold(14.0), theme::text(), side);
    let count = crate::tr!("nav-folder-count", count = held.len());
    let hold = widgets::held_menus(ui.ctx());
    let more_w = if hold { 0.0 } else { 36.0 };
    widgets::text_at(ui, pos2(rect.left(), y + 22.0), &count, theme::regular(13.0), theme::text_dim(), side - more_w);
    let more = (!hold).then(|| {
        let more_rect = Rect::from_center_size(pos2(rect.right() - 16.0, y + 30.0), Vec2::splat(30.0));
        let more = widgets::more_button(ui, more_rect, resp.id.with("more"), crate::tr!("ui-options"));
        widgets::menu_popup(&more).show(|ui| menu(ui, f, acts));
        more
    });
    widgets::cover_menu(&resp, hold && resp.long_touched()).show(|ui| menu(ui, f, acts));
    if resp.clicked() && !more.is_some_and(|m| m.clicked()) {
        acts.push(Action::Go(Page::Folder(f.id)));
    }
}

fn menu(ui: &mut Ui, f: &Folder, acts: &mut Vec<Action>) {
    super::sheet::thing(ui, icon::FOLDER_OPEN, &f.name, &crate::tr!("nav-folder-count", count = f.playlists.len()));
    menu_body(ui, crate::preset::active().app.menu_look.min_px);
    if menu_action(ui, None, crate::tr!("nav-folder-rename")) {
        acts.push(Action::NameFolder(Some(f.id), None));
    }
    if menu_action(ui, Some(icon::TRASH_2), crate::tr!("nav-folder-remove")) {
        acts.push(Action::RemoveFolder(f.id));
    }
}

/// The top of an open folder's page: the way back, its name, and renaming or removing it.
pub fn header(ui: &mut Ui, f: &Folder, acts: &mut Vec<Action>) {
    ui.add_space(14.0);
    if pill(ui, crate::tr!("nav-library"), Some(icon::CHEVRON_LEFT), false).clicked() {
        acts.push(Action::Go(Page::Library(LibTab::Playlists)));
    }
    super::pages::page_title(ui, &f.name);
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        if pill(ui, crate::tr!("nav-folder-rename"), None, false).clicked() {
            acts.push(Action::NameFolder(Some(f.id), None));
        }
        if pill(ui, crate::tr!("nav-folder-remove"), None, false).clicked() {
            acts.push(Action::RemoveFolder(f.id));
        }
    });
    ui.add_space(14.0);
    if f.playlists.is_empty() {
        ui.label(RichText::new(crate::tr!("nav-folder-empty")).color(theme::text_dim()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cards(ids: &[&str]) -> Vec<Card> {
        ids.iter().map(|id| Card { title: String::new(), subtitle: String::new(), thumbs: Vec::new(), target: Target::Playlist((*id).to_owned()), round: false, links: Vec::new(), album: None }).collect()
    }

    #[test]
    fn a_playlist_is_in_one_folder_at_most_and_pinned_ones_stay_on_top() {
        let mut folders = Vec::new();
        let (a, b) = (add(&mut folders, "Car"), add(&mut folders, "Gym"));
        assert_eq!((a, b), (1, 2));
        put(&mut folders, "x", Some(a));
        put(&mut folders, "x", Some(b));
        put(&mut folders, "y", Some(b));
        assert_eq!(folders[0].playlists, Vec::<String>::new());
        assert_eq!(folders[1].playlists, ["x", "y"]);
        let cards = cards(&["x", "y", "z"]);
        assert_eq!(outside(&folders, &["y".to_owned()], &cards, vec![0, 1, 2]), [1, 2]);
        assert_eq!(inside(&folders[1], &cards, vec![2, 1, 0]), [1, 0]);
        put(&mut folders, "x", None);
        assert!(of(&folders, "x").is_none());
        // Removing a folder leaves its playlists on their own.
        folders.retain(|f| f.id != b);
        assert_eq!(outside(&folders, &[], &cards, vec![0, 1, 2]), [0, 1, 2]);
    }
}
