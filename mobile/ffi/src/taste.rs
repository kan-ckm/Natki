// home for one listener: rows grown from what they play, and the last ones kept so the page is there before the network is

use crate::convert::{self, HomeShelf, Song};
use natki_core::recommend::{Listening, Recommender, RowKind, Skip, Taste};
use natki_core::storage::{self, WriteOptions};
use natki_core::youtube::models::FeedSection;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

const DAY_MS: i64 = 86_400_000;
// the same windows as Library::listening on the desktop
const PLAYS_DAYS: i64 = 90;
const ARTISTS_DAYS: i64 = 30;
const SKIPS_DAYS: i64 = 14;
// what an artist someone follows is worth in plays, as on the desktop
const FOLLOWED_PLAYS: usize = 4;

// why a row is there, the app says it in its own language around the row's title
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ShelfReason {
    BecauseYouLike,
    MoreLike,
    YourGenre,
    NewGenre,
    NewFromArtists,
}

impl From<RowKind> for ShelfReason {
    fn from(kind: RowKind) -> Self {
        match kind {
            RowKind::BecauseYouLike => Self::BecauseYouLike,
            RowKind::MoreLike => Self::MoreLike,
            RowKind::YourGenre => Self::YourGenre,
            RowKind::NewGenre => Self::NewGenre,
            RowKind::NewFromArtists => Self::NewFromArtists,
        }
    }
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct Played {
    pub song: Song,
    pub at_ms: i64,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct Skipped {
    pub song_id: String,
    pub artist: String,
    pub at_ms: i64,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct Followed {
    pub id: String,
    pub name: String,
}

// what the app's library knows about a listener, the newest first
#[derive(Clone, Debug, uniffi::Record)]
pub struct Habits {
    pub plays: Vec<Played>,
    pub liked: Vec<Song>,
    pub skips: Vec<Skipped>,
    pub followed: Vec<Followed>,
    pub unwanted_songs: Vec<String>,
    pub unwanted_artists: Vec<String>,
}

// artists by plays, whoever is followed with an id and the rest by name alone
struct Artists {
    known: Vec<(String, String, usize)>,
    named: Vec<(String, usize)>,
}

impl Habits {
    fn artists(&self, now: i64) -> Artists {
        // keeps the spelling that was played last
        let mut plays: HashMap<String, (String, usize)> = HashMap::new();
        for played in self.plays.iter().filter(|p| now - p.at_ms <= ARTISTS_DAYS * DAY_MS) {
            for name in names(&played.song.artist) {
                plays.entry(name.to_lowercase()).or_insert_with(|| (name.to_string(), 0)).1 += 1;
            }
        }
        let known = self
            .followed
            .iter()
            .map(|a| (a.id.clone(), a.name.clone(), plays.remove(&a.name.to_lowercase()).map_or(0, |(_, n)| n) + FOLLOWED_PLAYS))
            .collect();
        let mut named: Vec<(String, usize)> = plays.into_values().collect();
        named.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        Artists { known, named }
    }

    async fn into_taste(self, recommender: &Recommender) -> Taste {
        let now = now_ms();
        let Artists { known: mut top_artists, named } = self.artists(now);
        top_artists.extend(recommender.find_artists(named).await);
        top_artists.sort_by(|a, b| b.2.cmp(&a.2));
        let listening = Listening {
            plays: self.plays.into_iter().filter(|p| now - p.at_ms <= PLAYS_DAYS * DAY_MS).map(|p| (p.song.into(), p.at_ms)).collect(),
            liked: self.liked.into_iter().take(50).map(Into::into).collect(),
            skips: self
                .skips
                .into_iter()
                .filter(|s| now - s.at_ms <= SKIPS_DAYS * DAY_MS)
                .map(|s| Skip { artists: names(&s.artist).map(str::to_string).collect(), song_id: s.song_id, at: s.at_ms })
                .collect(),
            unwanted_songs: self.unwanted_songs,
            unwanted_artists: self.unwanted_artists,
            top_artists,
        };
        Taste::new(&listening)
    }
}

// the app keeps the names of a song's artists joined
fn names(joined: &str) -> impl Iterator<Item = &str> {
    joined.split(", ").map(str::trim).filter(|n| !n.is_empty())
}

pub(crate) async fn rows(recommender: &Recommender, habits: Habits) -> Vec<FeedSection> {
    // what the listener hides is hidden by the app, so changing that needs no connection
    recommender.rows(&habits.into_taste(recommender).await, false).await
}

fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct KeptHome {
    pub yours: Vec<HomeShelf>,
    // how old the rows above are, none when there are none
    pub yours_age_ms: Option<i64>,
    pub youtube: Vec<HomeShelf>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Kept {
    yours: Vec<FeedSection>,
    yours_at: i64,
    youtube: Vec<FeedSection>,
}

// home as it was last, in one file
pub(crate) struct HomeFile {
    path: PathBuf,
    kept: Mutex<Kept>,
}

impl HomeFile {
    pub(crate) fn open(dir: &std::path::Path) -> Self {
        let path = dir.join("Home.json");
        // nothing in it can't be asked for again
        let (kept, _) = storage::load_json(&path, |_| None);
        Self { path, kept: Mutex::new(kept) }
    }

    pub(crate) fn read(&self) -> KeptHome {
        let kept = self.kept.lock().unwrap_or_else(|e| e.into_inner());
        KeptHome {
            yours: convert::own_shelves(kept.yours.clone()),
            yours_age_ms: (!kept.yours.is_empty()).then(|| (now_ms() - kept.yours_at).max(0)),
            youtube: convert::shelves(kept.youtube.clone()),
        }
    }

    pub(crate) fn keep_youtube(&self, rows: &[FeedSection]) {
        self.change(|kept| kept.youtube = rows.to_vec());
    }

    pub(crate) fn keep_yours(&self, rows: &[FeedSection]) {
        self.change(|kept| {
            kept.yours = rows.to_vec();
            kept.yours_at = now_ms();
        });
    }

    fn change(&self, change: impl FnOnce(&mut Kept)) {
        let mut kept = self.kept.lock().unwrap_or_else(|e| e.into_inner());
        change(&mut kept);
        // without it the page only waits for the network the next time
        let _ = storage::write_json(&self.path, &*kept, WriteOptions::PLAIN);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(id: &str, artist: &str) -> Song {
        Song { id: id.into(), title: id.into(), artist: artist.into(), album: String::new(), duration_secs: None, thumbnail: String::new(), explicit: false }
    }

    #[test]
    fn artists_are_counted_one_by_one_and_followed_ones_lead() {
        let now = 100 * DAY_MS;
        let play = |id: &str, artist: &str, days: i64| Played { song: song(id, artist), at_ms: now - days * DAY_MS };
        let habits = Habits {
            plays: vec![play("1", "Ann, Bo", 1), play("2", "ann", 2), play("3", "Cy", 3), play("4", "Old", 60)],
            liked: Vec::new(),
            skips: Vec::new(),
            followed: vec![Followed { id: "UCcy".into(), name: "Cy".into() }],
            unwanted_songs: Vec::new(),
            unwanted_artists: Vec::new(),
        };
        let artists = habits.artists(now);
        assert_eq!(artists.known, [("UCcy".to_string(), "Cy".to_string(), 1 + FOLLOWED_PLAYS)]);
        assert_eq!(artists.named, [("Ann".to_string(), 2), ("Bo".to_string(), 1)]);
    }

    #[test]
    fn the_last_home_is_there_after_a_restart() {
        let dir = std::env::temp_dir().join(format!("natki-ffi-home-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let row = |title: &str, label: Option<&str>| FeedSection {
            title: title.into(),
            label: label.map(str::to_string),
            thumbnail: None,
            more_browse_id: None,
            more_params: None,
            items: vec![natki_core::youtube::models::YTItem::Song(song("a", "A").into())],
        };
        let file = HomeFile::open(&dir);
        assert!(file.read().yours_age_ms.is_none());
        file.keep_youtube(&[row("Hits", None)]);
        file.keep_yours(&[row("Ann", Some("More like"))]);
        let again = HomeFile::open(&dir).read();
        assert_eq!(again.youtube[0].title, "Hits");
        assert_eq!((again.yours[0].title.as_str(), again.yours[0].reason), ("Ann", Some(ShelfReason::MoreLike)));
        assert_eq!(again.youtube[0].reason, None);
        assert!(again.yours_age_ms.is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
