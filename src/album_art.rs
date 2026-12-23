//! On the iPhone, a song that's listed as a video shows its album cover instead of a frame of
//! the video. YouTube lists a video with its own thumbnail only, so the cover is looked up,
//! from the song the video is of (`Backend::find_album_cover`), the first time it's drawn;
//! the thumbnail stays until then, and for a video no album has.
//!
//! Every cover goes through `model::pick_thumb`, which asks here with the thumbnail's own
//! address: that names the video, whatever list it's in.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{OnceLock, RwLock};
use std::time::{Duration, Instant};

use crate::backend::Backend;
use crate::model::Thumb;

/// Lookups at once. More covers than `WAITING` aren't noted: the ones on screen ask again as
/// they're drawn, so a long list flung past doesn't look up all of it.
const AT_ONCE: usize = 3;
const WAITING: usize = 24;
/// A lookup that failed, offline say, is tried again after this.
const RETRY_AFTER: Duration = Duration::from_secs(60);
/// A video without a cover may get one, its song out later than it.
const NONE_FOR: u64 = 14 * 24 * 60 * 60;
/// Videos remembered, the oldest found going first.
const KEPT: usize = 5000;

/// What a lookup found, and when (unix seconds).
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct Found {
    cover: Option<Thumb>,
    at: u64,
}

#[derive(Default)]
struct Covers {
    found: HashMap<String, Found>,
    failed: HashMap<String, Instant>,
    waiting: std::collections::VecDeque<String>,
    running: HashSet<String>,
}

impl Covers {
    /// The cover of video `id`, if known.
    fn get(&self, id: &str) -> Option<&Thumb> {
        self.found.get(id)?.cover.as_ref()
    }

    /// Whether `id` should be looked up. `now` in unix seconds.
    fn wants(&self, id: &str, now: u64) -> bool {
        let known = self.found.get(id).is_some_and(|f| f.cover.is_some() || now.saturating_sub(f.at) < NONE_FOR);
        !known
            && self.waiting.len() < WAITING
            && !self.running.contains(id)
            && !self.waiting.iter().any(|w| w == id)
            && self.failed.get(id).is_none_or(|at| at.elapsed() >= RETRY_AFTER)
    }

    fn next(&mut self) -> Option<String> {
        if self.running.len() >= AT_ONCE {
            return None;
        }
        let id = self.waiting.pop_front()?;
        self.running.insert(id.clone());
        Some(id)
    }

    fn done(&mut self, id: &str, cover: Option<Option<Thumb>>, now: u64) {
        self.running.remove(id);
        let Some(cover) = cover else {
            self.failed.insert(id.to_owned(), Instant::now());
            return;
        };
        self.failed.remove(id);
        self.found.insert(id.to_owned(), Found { cover, at: now });
        if self.found.len() > KEPT {
            let mut ages: Vec<u64> = self.found.values().map(|f| f.at).collect();
            ages.sort_unstable();
            // A tenth at once, not one for each found from here on.
            let oldest = ages[KEPT / 10];
            self.found.retain(|_, f| f.at > oldest);
        }
    }
}

struct Service {
    backend: Backend,
    file: PathBuf,
    covers: RwLock<Covers>,
    /// How many covers have been found: what drew a thumbnail before can tell to look again.
    count: AtomicU64,
}

/// Unset but on the iPhone: covers are then as listed.
static SERVICE: OnceLock<Service> = OnceLock::new();

/// Starts looking covers up. They're kept with the pictures, and cleared with them.
pub fn start(backend: &Backend) {
    if !cfg!(target_os = "ios") {
        return;
    }
    let file = backend.data_dir().join("thumbs").join("album-art.json");
    let found = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let covers = RwLock::new(Covers { found, ..Covers::default() });
    let _ = SERVICE.set(Service { backend: backend.clone(), file, covers, count: AtomicU64::new(0) });
}

/// The video a YouTube thumbnail is of.
pub fn video_of(url: &str) -> Option<&str> {
    let (host, path) = url.split_once("://")?.1.split_once('/')?;
    if !host.ends_with("ytimg.com") {
        return None;
    }
    path.strip_prefix("vi/").or_else(|| path.strip_prefix("vi_webp/"))?.split('/').next().filter(|id| !id.is_empty())
}

/// The album cover to show for `thumbs`, a video's. `None`: they're no video's, or it has none,
/// or it isn't known yet, and is looked up.
pub fn cover(thumbs: &[Thumb]) -> Option<Thumb> {
    let s = SERVICE.get()?;
    let id = video_of(&thumbs.first()?.url)?;
    let now = crate::unix_secs();
    {
        let covers = s.covers.read().unwrap();
        if let Some(cover) = covers.get(id) {
            return Some(cover.clone());
        }
        if !covers.wants(id, now) {
            return None;
        }
    }
    let mut covers = s.covers.write().unwrap();
    if covers.wants(id, now) {
        covers.waiting.push_back(id.to_owned());
        if let Some(id) = covers.next() {
            s.backend.spawn(look_up(s, id));
        }
    }
    None
}

/// Goes up with each cover found.
pub fn count() -> u64 {
    SERVICE.get().map_or(0, |s| s.count.load(Ordering::Relaxed))
}

/// Looks up `id`, and then the ones waiting.
async fn look_up(s: &'static Service, mut id: String) {
    loop {
        let cover = tokio::time::timeout(Duration::from_secs(30), s.backend.find_album_cover(&id)).await.map_err(anyhow::Error::from).flatten();
        match &cover {
            Ok(Some(t)) => log::info!("album cover of video {id}: {}", t.url),
            Ok(None) => log::info!("album cover of video {id}: none found"),
            Err(e) => log::debug!("album cover of video {id}: {e:#}"),
        }
        let found = matches!(cover, Ok(Some(_)));
        let next = {
            let mut covers = s.covers.write().unwrap();
            covers.done(&id, cover.ok(), crate::unix_secs());
            covers.next()
        };
        if found {
            s.count.fetch_add(1, Ordering::Relaxed);
        }
        // Even with none found: covers that had no room to wait ask again when drawn.
        s.backend.wake();
        match next {
            Some(n) => id = n,
            None => break,
        }
    }
    save(s);
}

/// Written whole beside the file first, so a stop midway leaves the old one.
fn save(s: &Service) {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap();
    let Ok(text) = serde_json::to_vec(&s.covers.read().unwrap().found) else { return };
    let part = s.file.with_extension("part");
    if let Err(e) = std::fs::write(&part, text).and_then(|()| std::fs::rename(&part, &s.file)) {
        log::debug!("album covers not saved: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn thumb(url: &str) -> Thumb {
        Thumb { url: url.into(), width: 544, height: 544 }
    }

    #[test]
    fn a_thumbnail_names_its_video() {
        assert_eq!(video_of("https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg?sqp=-oay&rs=AMz"), Some("dQw4w9WgXcQ"));
        assert_eq!(video_of("https://i9.ytimg.com/vi_webp/dQw4w9WgXcQ/hq720.webp"), Some("dQw4w9WgXcQ"));
        assert_eq!(video_of("https://yt3.googleusercontent.com/vi/abc=w60-h60"), None);
        assert_eq!(video_of("https://i.ytimg.com/pl_c/PL1/studio_square_thumbnail.jpg"), None);
        assert_eq!(video_of("song-cover://abc"), None);
    }

    #[test]
    fn a_video_is_looked_up_once() {
        let mut c = Covers::default();
        assert!(c.wants("a", 100));
        c.waiting.push_back("a".into());
        assert!(!c.wants("a", 100), "waiting");
        assert_eq!(c.next().as_deref(), Some("a"));
        assert!(!c.wants("a", 100), "being looked up");
        c.done("a", Some(Some(thumb("cover"))), 100);
        assert_eq!(c.get("a").map(|t| t.url.as_str()), Some("cover"));
        assert!(!c.wants("a", u64::MAX), "a cover found stays");

        c.done("b", Some(None), 100);
        assert!(c.get("b").is_none() && !c.wants("b", 100 + NONE_FOR - 1) && c.wants("b", 100 + NONE_FOR));
        c.done("offline", None, 100);
        assert!(!c.wants("offline", 100), "not again at once");
        assert!(!c.found.contains_key("offline"), "a failure isn't an answer");
    }

    #[test]
    fn only_so_many_wait_and_run() {
        let mut c = Covers::default();
        for i in 0..WAITING {
            assert!(c.wants(&i.to_string(), 0));
            c.waiting.push_back(i.to_string());
        }
        assert!(!c.wants("one more", 0));
        let running: Vec<_> = std::iter::from_fn(|| c.next()).collect();
        assert_eq!(running, ["0", "1", "2"], "the first drawn first");
        assert!(c.wants("one more", 0));
    }

    #[test]
    fn the_oldest_go_first() {
        let mut c = Covers::default();
        for i in 0..=KEPT as u64 {
            c.done(&i.to_string(), Some(None), i);
        }
        assert!(c.found.len() < KEPT && !c.found.contains_key("0") && c.found.contains_key(&KEPT.to_string()));
    }

    /// Off the iPhone nothing is looked up, and covers are as listed.
    #[test]
    fn only_on_the_iphone() {
        assert_eq!(cover(&[thumb("https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg")]), None);
        assert_eq!(count(), 0);
    }
}
