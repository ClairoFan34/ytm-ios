//! "New from artists you follow", at the top of an iPhone's Home: the albums and singles
//! that turned up on those artists' pages since they were last looked at.
//!
//! An artist's page is one request each, so few are asked for at a time: at most
//! [`PER_CHECK`] artists, those looked at longest ago first, [`EVERY`] apart. An artist's
//! first look only notes what's there, so a back catalog isn't announced. Each release is
//! shown in one run of the app (until dismissed) and not again. Nothing is followed or
//! saved on YouTube Music.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::backend::{FollowedReleases, Req};
use crate::model::{Card, Target};

use super::App;

const FILE: &str = "followed-releases.json";
/// Seconds between checks.
const EVERY: u64 = 6 * 60 * 60;
/// Seconds before an artist already looked at is looked at again.
pub const ARTIST_EVERY: u64 = 24 * 60 * 60;
/// Artists looked at in one check.
pub const PER_CHECK: usize = 20;
/// Releases waiting to be shown, at most.
const KEPT: usize = 20;

/// The artists to look at now: of those `followed`, the ones never looked at, then the
/// ones looked at longest ago.
pub fn pick(followed: &[String], checked: &BTreeMap<String, u64>, now: u64) -> Vec<String> {
    let mut due: Vec<(u64, &String)> = followed
        .iter()
        .map(|id| (checked.get(id).copied().unwrap_or(0), id))
        // `abs_diff`: a clock set back doesn't hold it off.
        .filter(|(at, _)| *at == 0 || now.abs_diff(*at) >= ARTIST_EVERY)
        .collect();
    due.sort_by_key(|(at, _)| *at);
    due.into_iter().take(PER_CHECK).map(|(_, id)| id.clone()).collect()
}

/// The year `unix` seconds fall in.
fn year(unix: u64) -> u64 {
    let days = unix / 86_400 + 719_468;
    let era = days / 146_097;
    let doe = days - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    // Counted from March: January and February are the next year's.
    yoe + era * 400 + u64::from((5 * doy + 2) / 153 >= 10)
}

/// Whether a release card ("Single • 2026") is recent enough to be news: an old one can
/// turn up on a page for the first time too. One without a year counts.
fn recent(subtitle: &str, now: u64) -> bool {
    let last = subtitle.rsplit(" • ").next().unwrap_or_default();
    let digits: String = last.chars().filter(char::is_ascii_digit).collect();
    match digits.parse::<u64>() {
        // Sixty days back, so December's releases are still news in January.
        Ok(y) if digits.len() == 4 => y >= year(now.saturating_sub(60 * 86_400)),
        _ => true,
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Channel {
    /// When the last check was answered (unix seconds).
    checked_at: u64,
    /// When each artist was last looked at.
    artists: BTreeMap<String, u64>,
    /// Every release seen on their pages.
    seen: BTreeSet<String>,
    /// New ones not shown yet, newest found first.
    waiting: Vec<Card>,
}

impl Channel {
    fn merge(&mut self, found: FollowedReleases, now: u64) {
        let followed: BTreeSet<&String> = found.followed.iter().collect();
        self.artists.retain(|id, _| followed.contains(id));
        self.checked_at = now;
        let mut pages = found.pages;
        // Artists already known first: a release shared with one just followed is still news.
        pages.sort_by_key(|p| !self.artists.contains_key(&p.id));
        let mut new = Vec::new();
        for page in pages {
            let known = self.artists.insert(page.id, now).is_some();
            for mut card in page.releases {
                let Target::Album(id) = &card.target else { continue };
                if !self.seen.insert(id.clone()) || !known || !recent(&card.subtitle, now) {
                    continue;
                }
                // The shelf mixes artists, so each card names its own instead of the year.
                let kind = card.subtitle.split(" • ").next().unwrap_or_default();
                card.subtitle = format!("{kind} • {}", page.name);
                new.push(card);
            }
        }
        new.append(&mut self.waiting);
        new.truncate(KEPT);
        self.waiting = new;
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Store {
    login: String,
    channels: HashMap<String, Channel>,
}

#[derive(Default)]
pub(super) struct Followed {
    path: PathBuf,
    scope: Option<(String, String)>,
    store: Store,
    /// On Home now.
    showing: Vec<Card>,
    /// A check is wanted: at launch, and on coming back.
    want: bool,
    asking: bool,
}

impl Followed {
    pub fn new(dir: &Path) -> Self {
        Self { path: dir.join(FILE), want: true, ..Self::default() }
    }

    /// Another account or channel, or none.
    pub fn reset(&mut self) {
        *self = Self { path: std::mem::take(&mut self.path), want: true, ..Self::default() };
    }

    pub fn came_back(&mut self) {
        self.want = true;
    }

    /// Once per launch or return: the artists' last looks, if a check is due.
    fn ask(&mut self, scope: (String, String), now: u64) -> Option<BTreeMap<String, u64>> {
        if !self.want || self.asking {
            return None;
        }
        self.want = false;
        if self.scope.as_ref() != Some(&scope) {
            self.store = std::fs::read(&self.path).ok()
                .and_then(|bytes| serde_json::from_slice::<Store>(&bytes).ok())
                .filter(|s| s.login == scope.0)
                .unwrap_or_else(|| Store { login: scope.0.clone(), ..Store::default() });
            self.scope = Some(scope.clone());
        }
        let channel = self.store.channels.entry(scope.1).or_default();
        if now.abs_diff(channel.checked_at) < EVERY {
            return None;
        }
        self.asking = true;
        Some(channel.artists.clone())
    }

    /// `None`: it didn't load, and is asked for again on the next return.
    pub fn answered(&mut self, found: Option<FollowedReleases>, now: u64) {
        self.asking = false;
        let (Some(found), Some((_, channel))) = (found, &self.scope) else { return };
        self.store.channels.entry(channel.clone()).or_default().merge(found, now);
        self.save();
    }

    /// What Home shows. Taking it onto the screen is what counts as having shown it.
    pub fn shelf(&mut self) -> &[Card] {
        if let Some((_, channel)) = &self.scope
            && let Some(channel) = self.store.channels.get_mut(channel)
            && !channel.waiting.is_empty()
        {
            let mut new = std::mem::take(&mut channel.waiting);
            new.append(&mut self.showing);
            self.showing = new;
            self.save();
        }
        &self.showing
    }

    pub fn dismiss(&mut self) {
        self.showing.clear();
    }

    fn save(&self) {
        let result = serde_json::to_vec(&self.store).map_err(std::io::Error::other).and_then(|b| crate::cache::write_atomic(&self.path, &b));
        if let Err(e) = result {
            log::warn!("couldn't save followed releases: {e}");
        }
    }
}

impl App {
    /// Every frame.
    pub(super) fn sync_followed(&mut self) {
        if !cfg!(target_os = "ios") || !self.logged_in || !self.followed.want {
            return;
        }
        let Some(scope) = self.backend.playlist_cache_scope() else { return };
        if let Some(checked) = self.followed.ask(scope, crate::unix_secs()) {
            self.backend.request(Req::FollowedReleases(checked));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::ArtistNewest;

    /// 1 June 2027.
    const NOW: u64 = 1_811_808_000;

    fn card(id: &str, subtitle: &str) -> Card {
        Card { title: id.into(), subtitle: subtitle.into(), thumbs: Vec::new(), target: Target::Album(id.into()), round: false, links: Vec::new(), album: None }
    }

    fn found(artists: &[(&str, &[(&str, &str)])]) -> FollowedReleases {
        FollowedReleases {
            followed: artists.iter().map(|(id, _)| (*id).to_owned()).collect(),
            pages: artists
                .iter()
                .map(|(id, releases)| ArtistNewest { id: (*id).into(), name: format!("Name {id}"), releases: releases.iter().map(|(r, s)| card(r, s)).collect() })
                .collect(),
        }
    }

    fn titles(cards: &[Card]) -> Vec<&str> {
        cards.iter().map(|c| c.title.as_str()).collect()
    }

    #[test]
    fn years() {
        assert_eq!(year(0), 1970);
        assert_eq!(year(NOW), 2027);
        // 31 December 2026, and the day after.
        assert_eq!(year(1_798_675_200), 2026);
        assert_eq!(year(1_798_761_600), 2027);
        assert!(recent("Single • 2026", 1_798_761_600));
        assert!(!recent("Single • 2026", NOW));
        assert!(recent("Single", NOW));
    }

    #[test]
    fn a_first_look_announces_nothing_and_later_ones_only_whats_new() {
        let mut c = Channel::default();
        c.merge(found(&[("a", &[("old", "Album • 2027")])]), NOW);
        assert!(c.waiting.is_empty());
        c.merge(found(&[("a", &[("new", "Single • 2027"), ("old", "Album • 2027"), ("reissue", "Album • 2009")]), ("b", &[("theirs", "Album • 2027")])]), NOW + 1);
        assert_eq!(titles(&c.waiting), ["new"]);
        assert_eq!(c.waiting[0].subtitle, "Single • Name a");
        // Unfollowed and followed again: looked at afresh.
        c.merge(found(&[("b", &[])]), NOW + 2);
        c.merge(found(&[("a", &[("while_away", "Single • 2027")]), ("b", &[])]), NOW + 3);
        assert_eq!(titles(&c.waiting), ["new"]);
    }

    #[test]
    fn artists_never_looked_at_go_first_and_recent_ones_wait() {
        let followed: Vec<String> = (0..30).map(|i| format!("a{i}")).collect();
        let checked = BTreeMap::from([("a0".to_owned(), NOW - 10), ("a1".to_owned(), NOW - ARTIST_EVERY), ("a2".to_owned(), NOW - 2 * ARTIST_EVERY)]);
        let picked = pick(&followed, &checked, NOW);
        assert_eq!(picked.len(), PER_CHECK);
        assert_eq!(picked[0], "a3");
        assert_eq!(pick(&followed[..3], &checked, NOW), ["a2", "a1"]);
    }

    #[test]
    fn a_release_is_shown_in_one_run_only() {
        let dir = std::env::temp_dir().join(format!("aeri-followed-{}", std::process::id()));
        let scope = || ("me".to_owned(), String::new());
        let mut f = Followed::new(&dir);
        assert!(f.ask(scope(), NOW).is_some());
        assert!(f.ask(scope(), NOW).is_none(), "once a launch");
        f.answered(Some(found(&[("a", &[])])), NOW);
        f.came_back();
        assert!(f.ask(scope(), NOW + EVERY - 1).is_none(), "too soon");
        f.came_back();
        assert!(f.ask(scope(), NOW + EVERY).is_some());
        f.answered(Some(found(&[("a", &[("new", "Single • 2027")])])), NOW + EVERY);
        assert_eq!(titles(f.shelf()), ["new"]);
        assert_eq!(titles(f.shelf()), ["new"], "stays while the app runs");
        f.dismiss();
        assert!(f.shelf().is_empty());
        let mut next = Followed::new(&dir);
        assert!(next.ask(scope(), NOW + 2 * EVERY).is_some());
        assert!(next.shelf().is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }
}
