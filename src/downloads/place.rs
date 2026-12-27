//! Where a downloaded file is when the app's own folder moves: iOS gives it another path
//! with each update (`…/Containers/Data/Application/<another name>/…`), and what's in it
//! comes along. So a file in it is written down by its place in it, `Documents/Music/…`,
//! and one written down whole, as older versions did, is looked for in the folder of now.
//! Only the record changes, never a file. Elsewhere there's no such folder, and paths are
//! kept as they are.

use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};

use super::Entry;

/// The app's own folder, where the system moves it.
pub(super) fn app_folder() -> Option<PathBuf> {
    if !cfg!(target_os = "ios") {
        return None;
    }
    std::env::var_os("HOME").filter(|h| !h.is_empty()).map(PathBuf::from)
}

/// `path` as it's written down.
pub(super) fn written(path: &Path, app: Option<&Path>) -> PathBuf {
    let Some(app) = app else { return path.to_owned() };
    let here = path.strip_prefix(app).ok().or_else(|| in_an_app_folder(path).filter(|(name, _)| Some(*name) == app.file_name()).map(|(_, rest)| rest));
    here.filter(|rest| plain(rest)).unwrap_or(path).to_owned()
}

/// Where a folder written down is now.
pub(super) fn folder(saved: &str, app: Option<&Path>) -> PathBuf {
    let saved = Path::new(saved);
    app.and_then(|app| place_in(saved, app)).unwrap_or_else(|| saved.to_owned())
}

/// Turns the paths of an index just read into where the files are now. One written down
/// whole is left as it is unless its file is there, and is no other song's. Whether any
/// would be written down another way now.
pub(super) fn find(index: &mut HashMap<String, Entry>, app: Option<&Path>) -> bool {
    let Some(app) = app else { return false };
    let mut old = false;
    // Whose place is known, then what's to be looked for: two songs that both lead to one
    // file can't be told apart.
    let mut taken = HashSet::new();
    let mut wanted: HashMap<PathBuf, Vec<String>> = HashMap::new();
    for (id, e) in index.iter_mut() {
        if e.path.is_relative() {
            if let Some(now) = place_in(&e.path, app) {
                e.path = now;
            }
        } else if let Some(now) = place_in(&e.path, app).filter(|now| *now != e.path) {
            wanted.entry(now).or_default().push(id.clone());
            continue;
        } else {
            old |= written(&e.path, Some(app)) != e.path;
        }
        taken.insert(e.path.clone());
    }
    let (mut found, mut left) = (0, 0);
    for (now, ids) in wanted {
        match ids.as_slice() {
            [id] if !taken.contains(&now) && now.is_file() => {
                if let Some(e) = index.get_mut(id) {
                    e.path = now;
                    found += 1;
                }
            }
            _ => left += ids.len(),
        }
    }
    if found + left > 0 {
        log::info!("the app's folder moved: found {found} downloaded songs in it, {left} not there");
    }
    old || found > 0
}

/// The place in the app's folder of now that `path` stands for: one in it by its place, or
/// whole, in the folder as it was.
fn place_in(path: &Path, app: &Path) -> Option<PathBuf> {
    if path.is_relative() {
        return plain(path).then(|| app.join(path));
    }
    if path.starts_with(app) {
        return None;
    }
    in_an_app_folder(path).map(|(_, rest)| app.join(rest))
}

/// The name of the app folder `path` is in, going by how iOS and its simulator name them,
/// and its place there.
fn in_an_app_folder(path: &Path) -> Option<(&OsStr, &Path)> {
    let mut parts = path.components();
    let mut last = [None; 3];
    while let Some(part) = parts.next() {
        let Component::Normal(part) = part else { continue };
        if last == ["Containers", "Data", "Application"].map(|n| Some(OsStr::new(n))) {
            let name = part.to_str().filter(|n| n.len() == 36 && n.bytes().all(|b| b == b'-' || b.is_ascii_hexdigit()));
            return (name.is_some() && plain(parts.as_path())).then_some((part, parts.as_path()));
        }
        last = [last[1], last[2], Some(part)];
    }
    None
}

/// Only names, so that it can't lead out of the folder.
fn plain(rest: &Path) -> bool {
    rest.components().next().is_some() && rest.components().all(|c| matches!(c, Component::Normal(_)))
}

#[cfg(all(test, unix))]
mod tests {
    use std::sync::RwLock;

    use super::super::{State, save_index};
    use super::*;

    const WAS: &str = "0F1A98A3-189A-4982-AEC0-87F3C64929D0";
    const NOW: &str = "5C327057-C299-4E6B-B425-B3BB6C2BD9B4";

    /// A phone's app folders, on disk.
    struct Phone(PathBuf);

    impl Drop for Phone {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    impl Phone {
        fn new(name: &str) -> Self {
            let root = std::env::temp_dir().join(format!("ytm-rs-place-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            Self(root)
        }

        fn app(&self, name: &str) -> PathBuf {
            self.0.join("Containers/Data/Application").join(name)
        }

        fn song(&self, app: &str, file: &str) -> PathBuf {
            self.app(app).join("Documents/Music/Aeri").join(file)
        }

        fn put(&self, path: &Path) -> PathBuf {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, path.file_name().unwrap().as_encoded_bytes()).unwrap();
            path.to_owned()
        }
    }

    fn index(songs: &[(&str, PathBuf)]) -> HashMap<String, Entry> {
        let entry = |p: &PathBuf| serde_json::from_value(serde_json::json!({ "path": p, "duration_ms": 1, "loudness_db": null, "kept_for": ["PL1"] })).unwrap();
        songs.iter().map(|(id, p)| ((*id).to_owned(), entry(p))).collect()
    }

    fn paths(index: &HashMap<String, Entry>) -> HashMap<&str, &Path> {
        index.iter().map(|(id, e)| (id.as_str(), e.path.as_path())).collect()
    }

    #[test]
    fn songs_are_found_after_the_apps_folder_moved() {
        let p = Phone::new("found");
        let app = p.app(NOW);
        let (here, sub) = (p.put(&p.song(NOW, "a.m4a")), p.put(&p.song(NOW, "Mix/b.m4a")));
        let outside = p.put(&p.0.join("elsewhere/c.m4a"));
        let mut songs = index(&[
            ("whole", p.song(WAS, "a.m4a")),
            ("in_a_list", p.song(WAS, "Mix/b.m4a")),
            ("missing", p.song(WAS, "gone.m4a")),
            ("outside", outside.clone()),
            ("by_place", "Documents/Music/Aeri/d.m4a".into()),
            ("leads_out", "../../x.m4a".into()),
        ]);
        assert!(find(&mut songs, Some(&app)));
        let wanted = HashMap::from([
            ("whole", here),
            ("in_a_list", sub),
            // Its entry stays as it was, for when the file is back.
            ("missing", p.song(WAS, "gone.m4a")),
            ("outside", outside),
            // Known by its place, there or not.
            ("by_place", p.song(NOW, "d.m4a")),
            ("leads_out", PathBuf::from("../../x.m4a")),
        ]);
        assert_eq!(paths(&songs), wanted.iter().map(|(k, v)| (*k, v.as_path())).collect::<HashMap<_, _>>());
        assert!(songs.values().all(|e| e.kept_for == ["PL1"]), "nothing else of them changes");
        // Over again: nothing more to do, and all as it is.
        let before: HashMap<String, PathBuf> = songs.iter().map(|(id, e)| (id.clone(), e.path.clone())).collect();
        find(&mut songs, Some(&app));
        assert!(songs.iter().all(|(id, e)| before[id] == e.path));
    }

    /// Written down, read again and moved again, as with one update after another.
    #[test]
    fn what_is_saved_outlives_every_update() {
        let p = Phone::new("saved");
        let mut state = State::empty();
        state.file = p.0.join("downloads.json");
        p.put(&p.song(WAS, "a.m4a"));
        state.index = index(&[("a", p.song("11111111-2222-3333-4444-555555555555", "a.m4a")), ("gone", p.song("11111111-2222-3333-4444-555555555555", "gone.m4a"))]);
        let mut from = WAS;
        for to in [NOW, "99999999-2222-3333-4444-555555555555", WAS] {
            let app = p.app(from);
            assert_eq!(find(&mut state.index, Some(&app)), to == NOW, "only the first finds it by its whole path");
            state.app = Some(app);
            let lock = RwLock::new(state);
            assert!(save_index(&lock, false));
            state = lock.into_inner().unwrap();
            assert_eq!(state.index["a"].path, p.song(from, "a.m4a"), "in memory it's the whole path");
            let saved: HashMap<String, Entry> = serde_json::from_slice(&std::fs::read(&state.file).unwrap()).unwrap();
            assert_eq!(saved["a"].path, Path::new("Documents/Music/Aeri/a.m4a"));
            assert_eq!(saved["gone"].path, p.song("11111111-2222-3333-4444-555555555555", "gone.m4a"));
            state.index = saved;
            std::fs::rename(p.app(from), p.app(to)).unwrap();
            from = to;
        }
        find(&mut state.index, Some(&p.app(from)));
        assert_eq!(std::fs::read(&state.index["a"].path).unwrap(), b"a.m4a");
    }

    /// A file that could be another song's isn't given to one.
    #[test]
    fn a_file_is_only_one_songs() {
        let p = Phone::new("one");
        let app = p.app(NOW);
        let (mine, both) = (p.put(&p.song(NOW, "same.m4a")), p.put(&p.song(NOW, "both.m4a")));
        let other = "11111111-2222-3333-4444-555555555555";
        let mut songs = index(&[("new", mine.clone()), ("old", p.song(WAS, "same.m4a")), ("x", p.song(WAS, "both.m4a")), ("y", p.song(other, "both.m4a"))]);
        find(&mut songs, Some(&app));
        assert_eq!(songs["new"].path, mine);
        assert_eq!(songs["old"].path, p.song(WAS, "same.m4a"));
        assert!(songs["x"].path != both && songs["y"].path != both);
    }

    #[test]
    fn a_computers_paths_stay_as_they_are() {
        let all = ["/Users/me/Music/Aeri/a.m4a", "/Volumes/Disk/b.m4a", "Documents/c.m4a", &format!("/x/Containers/Data/Application/{WAS}/d.m4a")];
        for path in all.map(Path::new) {
            assert_eq!(written(path, None), path);
            assert_eq!(folder(path.to_str().unwrap(), None), path);
            let mut songs = index(&[("a", path.to_owned())]);
            assert!(!find(&mut songs, None));
            assert_eq!(songs["a"].path, path);
        }
    }

    #[test]
    fn a_path_is_written_down_by_its_place() {
        let app = PathBuf::from(format!("/var/mobile/Containers/Data/Application/{NOW}"));
        let to = |p: &str| written(Path::new(p), Some(&app)).display().to_string();
        assert_eq!(to(&format!("/var/mobile/Containers/Data/Application/{NOW}/Documents/a.m4a")), "Documents/a.m4a");
        // The same folder by its other name.
        assert_eq!(to(&format!("/private/var/mobile/Containers/Data/Application/{NOW}/Documents/a.m4a")), "Documents/a.m4a");
        for other in [format!("/var/mobile/Containers/Data/Application/{WAS}/Documents/a.m4a"), format!("/var/mobile/Containers/Shared/AppGroup/{NOW}/a.m4a"), "/music/a.m4a".into()] {
            assert_eq!(to(&other), other);
        }
        // A folder picked for downloads.
        assert_eq!(folder(&format!("/var/mobile/Containers/Data/Application/{WAS}/Documents/Mine"), Some(&app)), app.join("Documents/Mine"));
        assert_eq!(folder("Documents/Mine", Some(&app)), app.join("Documents/Mine"));
        assert_eq!(folder("/music", Some(&app)), Path::new("/music"));
    }
}
