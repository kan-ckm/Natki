// home's recommendation rows grown from what you play, the phone's HomeRecommender.kt, rows from a song, from an artist, from a genre and new releases from who you play

mod genres;

use crate::youtube::innertube::InnerTube;
use crate::youtube::models::{AlbumItem, ArtistPage, FeedSection, MoodItem, SongItem, WatchEndpoint, YTItem};
use chrono::Datelike;
use futures_util::future::join_all;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::Semaphore;

const DAY_MS: f64 = 86_400_000.0;

// youtube's music video kinds, plain audio tracks are atv
const VIDEO_TYPES: [&str; 3] = ["MUSIC_VIDEO_TYPE_OMV", "MUSIC_VIDEO_TYPE_UGC", "MUSIC_VIDEO_TYPE_OFFICIAL_SOURCE_MUSIC"];

// how many of each the phone takes, artist pages for the artist rows and videos, and seeds for the song rows
const ARTIST_PAGES: usize = 8;
const VIDEO_ARTISTS: usize = 6;
const SONG_ROWS: usize = 4;
const ARTIST_ROWS: usize = 3;
const GENRE_ROWS: usize = 5;
const VIDEO_ROW_MAX: usize = 12;

// a row left with fewer cards than this, once repeats are taken out, isn't worth a row
const CARDS_MIN: usize = 4;

// a song dropped in its first seconds, so it and an artist skipped again and again stay out of recommendations for a while (ListeningSignals.kt)
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Skip {
    pub song_id: String,
    pub artists: Vec<String>,
    pub at: i64,
}

// what home's recommendations grow from, the last three months of plays, the newest likes, recent skips and this month's artists
#[derive(Clone, Debug, Default)]
pub struct Listening {
    pub plays: Vec<(SongItem, i64)>,
    pub liked: Vec<SongItem>,
    pub skips: Vec<Skip>,
    // youtube artists by plays in the last 30 days, id, name and plays, most first
    pub top_artists: Vec<(String, String, usize)>,
    // songs by id and artists by name that someone asked not to be offered again
    pub unwanted_songs: Vec<String>,
    pub unwanted_artists: Vec<String>,
}

// which recommendation row this is, home deals them in turn
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RowKind {
    BecauseYouLike,
    MoreLike,
    YourGenre,
    NewGenre,
    NewFromArtists,
}

impl RowKind {
    // what stands over the row's own title, new releases have only that one line
    const LABELLED: [(Self, &'static str); 4] = [
        (Self::BecauseYouLike, "Because you like"),
        (Self::MoreLike, "More like"),
        (Self::YourGenre, "Because you listen to"),
        (Self::NewGenre, "Try something new"),
    ];

    fn label(self) -> Option<&'static str> {
        Self::LABELLED.iter().find(|(kind, _)| *kind == self).map(|(_, label)| *label)
    }

    // which kind a row was made as, for an app that words the labels itself
    pub fn of(section: &FeedSection) -> Self {
        let label = section.label.as_deref();
        Self::LABELLED.iter().find(|(_, l)| Some(*l) == label).map_or(Self::NewFromArtists, |(kind, _)| *kind)
    }
}

// what you've been listening to, worked out once per load and shared by every row
pub struct Taste {
    heard: HashSet<String>,
    avoid_songs: HashSet<String>,
    avoid_artists: HashSet<String>,
    // songs to grow rows from, strongest first and one per artist
    song_seeds: Vec<SongItem>,
    // youtube artist ids, names and plays this month, most first
    top_artists: Vec<(String, String, usize)>,
}

impl Taste {
    // a play today counts 1, two weeks ago about a third, three months ago next to nothing, and a like says more than a play
    pub fn new(listening: &Listening) -> Self {
        let now = now_ms();
        let mut scores: HashMap<String, f64> = HashMap::new();
        let mut songs: HashMap<String, &SongItem> = HashMap::new();
        for (song, at) in &listening.plays {
            let age_days = (now - at) as f64 / DAY_MS;
            *scores.entry(song.id.clone()).or_default() += (-age_days / 14.0).exp();
            songs.insert(song.id.clone(), song);
        }
        for song in &listening.liked {
            *scores.entry(song.id.clone()).or_default() += 1.5;
            songs.entry(song.id.clone()).or_insert(song);
        }

        let avoid_songs: HashSet<String> = listening.skips.iter().map(|s| &s.song_id).chain(&listening.unwanted_songs).cloned().collect();
        let mut skipped: HashMap<String, usize> = HashMap::new();
        for name in listening.skips.iter().flat_map(|s| &s.artists) {
            *skipped.entry(name.to_lowercase()).or_default() += 1;
        }
        let unwanted = listening.unwanted_artists.iter().map(|name| name.to_lowercase());
        let avoid_artists: HashSet<String> = skipped.into_iter().filter(|(_, n)| *n >= 3).map(|(name, _)| name).chain(unwanted).collect();
        let avoided = |song: &SongItem| avoid_songs.contains(&song.id) || song.artists.iter().any(|a| avoid_artists.contains(&a.name.to_lowercase()));

        let mut ranked: Vec<(&SongItem, f64)> = scores.iter().filter_map(|(id, score)| Some((*songs.get(id)?, *score))).collect();
        ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
        let mut lead_artists = HashSet::new();
        let candidates: Vec<(SongItem, f64)> = ranked
            .into_iter()
            .filter(|(song, _)| song.source.is_none() && !avoided(song))
            .filter(|(song, _)| lead_artists.insert(song.artists.first().map_or_else(|| song.id.clone(), |a| a.name.to_lowercase())))
            .take(14)
            .map(|(song, score)| (song.clone(), score))
            .collect();
        let song_seeds = weighted_sample(candidates, 8, &mut Rng::new(1));
        let top_artists = listening.top_artists.iter().filter(|(_, name, _)| !avoid_artists.contains(&name.to_lowercase())).cloned().collect();
        Self { heard: scores.into_keys().collect(), avoid_songs, avoid_artists, song_seeds, top_artists }
    }

    // nothing was played or liked yet, so there is nothing to grow a row from
    pub fn is_empty(&self) -> bool {
        self.song_seeds.is_empty() && self.top_artists.is_empty()
    }
}

pub struct Recommender {
    innertube: Arc<InnerTube>,
    // four requests at a time like the phone, so a home load doesn't flood youtube
    gate: Semaphore,
    genres: genres::ArtistGenres,
}

impl Recommender {
    pub fn new(innertube: Arc<InnerTube>) -> Arc<Self> {
        Arc::new(Self { innertube, gate: Semaphore::new(4), genres: genres::ArtistGenres::default() })
    }

    // the youtube ids of artists only known by name, as the phone keeps them, leaving out the ones it has no page for
    pub async fn find_artists(&self, names: Vec<(String, usize)>) -> Vec<(String, String, usize)> {
        let found = names.into_iter().take(ARTIST_PAGES).map(|(name, plays)| async move {
            let _turn = self.gate.acquire().await.ok()?;
            let items = self.innertube.search(&name, "artists").await.ok()?.items;
            let wanted = name.to_lowercase();
            let id = items.into_iter().find_map(|item| match item {
                YTItem::Artist(a) if a.title.trim().to_lowercase() == wanted && a.id.starts_with("UC") => Some(a.id),
                _ => None,
            })?;
            Some((id, name, plays))
        });
        join_all(found).await.into_iter().flatten().collect()
    }

    // every row at once in the order they are shown, for an app that doesn't take them one by one
    pub async fn rows(&self, taste: &Taste, hide_explicit: bool) -> Vec<FeedSection> {
        if taste.is_empty() {
            return Vec::new();
        }
        let artists = async {
            let pages = self.artist_pages(taste).await;
            let fresh: Vec<FeedSection> = new_from_artists(&pages, hide_explicit).into_iter().collect();
            (self.more_like(taste, &pages, hide_explicit).await, fresh)
        };
        let (because, (yours, new), (more_like, fresh)) = tokio::join!(self.because_you_like(taste, hide_explicit), self.genres(taste, hide_explicit), artists);
        arrange(&because, &more_like, &yours, &fresh, &new)
    }

    // the pages of the artists you play most, shared by the artist rows, new releases and the video rows
    pub async fn artist_pages(&self, taste: &Taste) -> Vec<ArtistPage> {
        let pages = taste.top_artists.iter().take(ARTIST_PAGES).map(|(id, _, _)| async move {
            let _turn = self.gate.acquire().await.ok()?;
            self.innertube.artist(id).await.ok()
        });
        join_all(pages).await.into_iter().flatten().collect()
    }

    // because you like, each seed song's related page, mostly songs new to you
    pub async fn because_you_like(&self, taste: &Taste, hide_explicit: bool) -> Vec<FeedSection> {
        let rows = taste.song_seeds.iter().take(SONG_ROWS).enumerate().map(|(i, seed)| async move {
            let _turn = self.gate.acquire().await.ok()?;
            let endpoint = WatchEndpoint { video_id: Some(seed.id.clone()), ..WatchEndpoint::default() };
            let related = self.innertube.next(endpoint, None).await.ok()?.related_browse_id?;
            let shelves = self.innertube.related(&related).await.ok()?;
            let items: Vec<&YTItem> = shelves.iter().flat_map(|s| &s.items).collect();
            let songs = songs_of(items.iter().copied()).filter(|s| s.id != seed.id);
            let songs = pick(songs, taste, hide_explicit, 10, 2, &mut Rng::new(10 + i as u64));
            let playlists = items.iter().filter(|i| matches!(i, YTItem::Playlist(_))).take(3).map(|i| (*i).clone()).collect();
            row(&seed.title, RowKind::BecauseYouLike.label(), Some(seed.thumbnail.clone()), None, mix(songs, playlists))
        });
        join_all(rows).await.into_iter().flatten().collect()
    }

    // more like, an artist's radio without the artist, one song per artist, and playlists they're on
    pub async fn more_like(&self, taste: &Taste, pages: &[ArtistPage], hide_explicit: bool) -> Vec<FeedSection> {
        let mut seeds: Vec<&ArtistPage> = pages.iter().collect();
        Rng::new(20).shuffle(&mut seeds);
        seeds.truncate(ARTIST_ROWS);
        let rows = seeds.into_iter().enumerate().map(|(i, page)| async move {
            let radio = page.radio_endpoint.clone()?;
            let queue = {
                let _turn = self.gate.acquire().await.ok()?;
                self.innertube.next(radio, None).await.ok()?.items
            };
            let (id, name) = (&page.artist.id, page.artist.title.to_lowercase());
            let others = queue.into_iter().filter(|s| !s.artists.iter().any(|a| a.id.as_deref() == Some(id) || a.name.to_lowercase() == name));
            let songs = pick(others, taste, hide_explicit, 12, 1, &mut Rng::new(30 + i as u64));
            // featured on comes before playlists by, and both are all playlists
            let playlists = page.sections.iter().find(|s| all_of(s, |i| matches!(i, YTItem::Playlist(_)))).map(|s| s.items.iter().take(2).cloned().collect()).unwrap_or_default();
            let more = Some((id.clone(), None));
            row(&page.artist.title, RowKind::MoreLike.label(), page.artist.thumbnail.clone(), more, mix(songs, playlists))
        });
        join_all(rows).await.into_iter().flatten().collect()
    }

    // up to three genres your top artists are filed under, weighted by plays, then genres you don't play yet to make five
    pub async fn genres(&self, taste: &Taste, hide_explicit: bool) -> (Vec<FeedSection>, Vec<FeedSection>) {
        let Ok(grids) = self.innertube.moods_and_genres().await else { return (Vec::new(), Vec::new()) };
        // the grid whose titles read as genres, the other one is moods
        let Some(tiles) = grids.into_iter().max_by_key(|g| genres::genre_score(&g.items)).map(|g| g.items).filter(|t| !t.is_empty()) else {
            return (Vec::new(), Vec::new());
        };

        let looked_up = join_all(taste.top_artists.iter().take(12).map(|(_, name, plays)| async move {
            let _turn = self.gate.acquire().await.ok()?;
            Some((self.genres.lookup(&self.innertube.http, name).await?, *plays))
        }))
        .await;
        let mut weights: HashMap<usize, usize> = HashMap::new();
        for (genre, plays) in looked_up.into_iter().flatten() {
            if let Some(tile) = genres::matching_tile(&genre, &tiles) {
                *weights.entry(tile).or_default() += plays.max(1);
            }
        }
        let mut weighted: Vec<(usize, usize)> = weights.into_iter().collect();
        weighted.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        let yours: Vec<usize> = weighted.into_iter().take(3).map(|(tile, _)| tile).collect();
        let mut fresh: Vec<usize> = (0..tiles.len()).filter(|t| !yours.contains(t) && genres::is_genre(&tiles[*t].title)).collect();
        Rng::new(40).shuffle(&mut fresh);
        fresh.truncate(GENRE_ROWS - yours.len());

        let yours_rows = join_all(yours.iter().map(|&t| self.genre_row(&tiles[t], RowKind::YourGenre, taste, hide_explicit, t)));
        let fresh_rows = join_all(fresh.iter().map(|&t| self.genre_row(&tiles[t], RowKind::NewGenre, taste, hide_explicit, t)));
        let (yours_rows, fresh_rows) = tokio::join!(yours_rows, fresh_rows);
        (yours_rows.into_iter().flatten().collect(), fresh_rows.into_iter().flatten().collect())
    }

    async fn genre_row(&self, tile: &MoodItem, kind: RowKind, taste: &Taste, hide_explicit: bool, salt: usize) -> Option<FeedSection> {
        let items = {
            let _turn = self.gate.acquire().await.ok()?;
            self.innertube.browse_section(&tile.browse_id, tile.params.as_deref()).await.ok()?
        };
        let mut rng = Rng::new(50 + salt as u64);
        let mut songs: Vec<SongItem> = songs_of(items.iter()).take(40).collect();
        rng.shuffle(&mut songs);
        let songs = pick(songs.into_iter(), taste, hide_explicit, 9, 2, &mut rng);
        let mut playlists: Vec<YTItem> = items.iter().filter(|i| matches!(i, YTItem::Playlist(_))).cloned().collect();
        rng.shuffle(&mut playlists);
        playlists.truncate(3);
        let more = Some((tile.browse_id.clone(), tile.params.clone()));
        row(&tile.title, kind.label(), None, more, mix(songs, playlists))
    }
}

// the recommendation rows in the phone's order (HomeRecommender.arrange), because you like, more like and your genre in turn, new releases after the first round, new genres last
pub fn arrange(because: &[FeedSection], more_like: &[FeedSection], genre: &[FeedSection], new_releases: &[FeedSection], new_genres: &[FeedSection]) -> Vec<FeedSection> {
    let rounds = because.len().max(more_like.len()).max(genre.len());
    let mut ordered: Vec<&FeedSection> = Vec::new();
    for i in 0..rounds {
        ordered.extend([because.get(i), more_like.get(i), genre.get(i)].into_iter().flatten());
        if i == 0 {
            ordered.extend(new_releases);
        }
    }
    if rounds == 0 {
        ordered.extend(new_releases);
    }
    ordered.extend(new_genres);
    // a card only shows in the first row that has it, which can leave a later row too thin to keep
    let mut seen = HashSet::new();
    ordered
        .into_iter()
        .filter_map(|section| {
            let items: Vec<YTItem> = section.items.iter().filter(|i| seen.insert(i.id())).cloned().collect();
            (items.len() >= CARDS_MIN).then(|| section.with_items(items))
        })
        .collect()
}

// the newest singles and albums of the artists you play most, this year and last
pub fn new_from_artists(pages: &[ArtistPage], hide_explicit: bool) -> Option<FeedSection> {
    let since = chrono::Local::now().year() as i64 - 1;
    let mut seen = HashSet::new();
    // albums and singles shelves list the newest first
    let mut releases: Vec<AlbumItem> = pages
        .iter()
        .flat_map(|p| p.sections.iter().filter(|s| all_of(s, |i| matches!(i, YTItem::Album(_)))).flat_map(|s| s.items.iter().take(2)))
        .filter_map(|i| match i {
            YTItem::Album(a) => Some(a.clone()),
            _ => None,
        })
        .filter(|a| a.year.unwrap_or(0) >= since && !(hide_explicit && a.explicit) && seen.insert(a.browse_id.clone()))
        .collect();
    releases.sort_by_key(|a| std::cmp::Reverse(a.year));
    releases.truncate(12);
    if releases.len() < 3 {
        return None;
    }
    row("New from your artists", None, None, None, releases.into_iter().map(YTItem::Album).collect())
}

// live shows and music videos off the pages of the artists you play most, a few each dealt out one artist at a time
pub fn artist_videos(pages: &[ArtistPage], hide_explicit: bool) -> (Vec<SongItem>, Vec<SongItem>) {
    let mut rng = Rng::new(60);
    let mut few = |list: Vec<SongItem>| {
        // a few of each artist's six most popular, so a refresh doesn't show the same three
        let mut list: Vec<SongItem> = list.into_iter().filter(|s| !(hide_explicit && s.explicit)).take(6).collect();
        rng.shuffle(&mut list);
        list.truncate(3);
        list
    };
    let (live, videos): (Vec<Vec<SongItem>>, Vec<Vec<SongItem>>) = pages
        .iter()
        .take(VIDEO_ARTISTS)
        .map(|p| video_shelves(&p.sections))
        .map(|(live, videos)| (few(live), few(videos)))
        .unzip();
    let live = interleave(&live, VIDEO_ROW_MAX);
    let live_ids: HashSet<&str> = live.iter().map(|s| s.id.as_str()).collect();
    let videos: Vec<Vec<SongItem>> = videos.into_iter().map(|list| list.into_iter().filter(|s| !live_ids.contains(s.id.as_str())).collect()).collect();
    let videos = interleave(&videos, VIDEO_ROW_MAX);
    (live, videos)
}

// an artist page's live and music video shelves, told apart by title, and lyric videos and teasers left out of the music videos (ArtistVideos.shelves)
fn video_shelves(sections: &[FeedSection]) -> (Vec<SongItem>, Vec<SongItem>) {
    let shelves: Vec<&FeedSection> = sections
        .iter()
        .filter(|s| {
            let videos = s.items.iter().filter(|i| i.song().is_some_and(|song| is_video(song) && song.album.is_none())).count();
            videos > 0 && videos * 4 >= s.items.len() * 3
        })
        .collect();
    let live = shelves.iter().position(|s| live_title().is_match(&s.title)).or((shelves.len() > 1).then_some(1));
    let videos = (0..shelves.len()).find(|&i| Some(i) != live);
    // the same title twice is two uploads of one performance
    let mut titles = HashSet::new();
    let live_shows: Vec<SongItem> = live.map(|i| songs_of(shelves[i].items.iter()).filter(|s| is_video(s) && titles.insert(s.title.to_lowercase())).collect()).unwrap_or_default();
    let live_ids: HashSet<&str> = live_shows.iter().map(|s| s.id.as_str()).collect();
    let mut titles = HashSet::new();
    let music_videos = videos
        .map(|i| {
            songs_of(shelves[i].items.iter())
                .filter(|s| is_video(s) && !live_ids.contains(s.id.as_str()) && !not_a_music_video().is_match(&s.title) && titles.insert(s.title.to_lowercase()))
                .collect()
        })
        .unwrap_or_default();
    (live_shows, music_videos)
}

// mostly songs you haven't heard plus a few you have, nothing you skipped, no videos, and only per_artist songs from any one artist
fn pick(songs: impl Iterator<Item = SongItem>, taste: &Taste, hide_explicit: bool, limit: usize, per_artist: usize, rng: &mut Rng) -> Vec<SongItem> {
    let mut seen = HashSet::new();
    let usable = songs.filter(|s| {
        !(hide_explicit && s.explicit)
            && !is_video(s)
            && !taste.avoid_songs.contains(&s.id)
            && !s.artists.iter().any(|a| taste.avoid_artists.contains(&a.name.to_lowercase()))
            && seen.insert(s.id.clone())
    });
    let (mut heard, mut unheard): (Vec<SongItem>, Vec<SongItem>) = usable.partition(|s| taste.heard.contains(&s.id));
    let familiar = (limit / 4).max(1);
    unheard.truncate(limit * 2);
    rng.shuffle(&mut unheard);
    unheard.truncate(limit - familiar.min(heard.len()));
    rng.shuffle(&mut heard);
    heard.truncate(familiar);
    let mut chosen = unheard;
    chosen.extend(heard);
    rng.shuffle(&mut chosen);
    let mut per: HashMap<String, usize> = HashMap::new();
    chosen
        .into_iter()
        .filter(|s| {
            let Some(artist) = s.artists.first() else { return true };
            let count = per.entry(artist.name.to_lowercase()).or_default();
            *count += 1;
            *count <= per_artist
        })
        .collect()
}

// a playlist after every three songs, and the rest of the playlists at the end
fn mix(songs: Vec<SongItem>, playlists: Vec<YTItem>) -> Vec<YTItem> {
    let mut rest = playlists.into_iter();
    let mut out = Vec::new();
    for (i, song) in songs.into_iter().enumerate() {
        out.push(YTItem::Song(song));
        if i % 3 == 2 {
            out.extend(rest.next());
        }
    }
    out.extend(rest);
    out
}

// one from each list in turn until the limit, without repeats
fn interleave(lists: &[Vec<SongItem>], limit: usize) -> Vec<SongItem> {
    let mut out: Vec<SongItem> = Vec::new();
    let mut seen = HashSet::new();
    let longest = lists.iter().map(Vec::len).max().unwrap_or(0);
    for round in 0..longest {
        for song in lists.iter().filter_map(|l| l.get(round)) {
            if out.len() < limit && seen.insert(song.id.clone()) {
                out.push(song.clone());
            }
        }
    }
    out
}

// count picks where a stronger score is likelier to win but never certain to, so a refresh doesn't grow every row from the same few songs (efraimidis spirakis)
fn weighted_sample<T>(candidates: Vec<(T, f64)>, count: usize, rng: &mut Rng) -> Vec<T> {
    let mut keyed: Vec<(T, f64)> = candidates.into_iter().map(|(item, weight)| (item, rng.unit().max(1e-9).ln() / weight.max(1e-6))).collect();
    keyed.sort_by(|a, b| b.1.total_cmp(&a.1));
    keyed.into_iter().take(count).map(|(item, _)| item).collect()
}

fn row(title: &str, label: Option<&str>, thumbnail: Option<String>, more: Option<(String, Option<String>)>, items: Vec<YTItem>) -> Option<FeedSection> {
    if items.is_empty() {
        return None;
    }
    let (more_browse_id, more_params) = more.map_or((None, None), |(id, params)| (Some(id), params));
    Some(FeedSection { title: title.to_string(), label: label.map(str::to_string), thumbnail, more_browse_id, more_params, items })
}

fn songs_of<'a>(items: impl Iterator<Item = &'a YTItem> + 'a) -> impl Iterator<Item = SongItem> + 'a {
    items.filter_map(|i| i.song().cloned())
}

fn all_of(section: &FeedSection, test: impl Fn(&YTItem) -> bool) -> bool {
    !section.items.is_empty() && section.items.iter().all(test)
}

fn is_video(song: &SongItem) -> bool {
    song.music_video_type.as_deref().is_some_and(|t| VIDEO_TYPES.contains(&t))
}

// the live shelf's title in the listener's language, and the cjk words have no spaces round them
fn live_title() -> &'static Regex {
    static LIVE: OnceLock<Regex> = OnceLock::new();
    LIVE.get_or_init(|| Regex::new(r"(?i)\b(live|langsung|en vivo|ao vivo|en directo|en direct|dal vivo|konser|concerts?)\b|라이브|ライブ|现场|現場").unwrap())
}

// the videos shelf mixes in lyric videos and teasers, and the row is for the real thing
fn not_a_music_video() -> &'static Regex {
    static NOT_MV: OnceLock<Regex> = OnceLock::new();
    NOT_MV.get_or_init(|| Regex::new(r"(?i)\b(lyrics?|lirik|audio|visuali[sz]er|teaser|trailer|behind the scenes|making of|shorts|dance practice)\b").unwrap())
}

fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

// a small xorshift seeded from the clock, so every load deals a little differently
struct Rng(u64);

impl Rng {
    fn new(salt: u64) -> Self {
        let clock = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
        Self((clock ^ salt.wrapping_mul(0x9e37_79b9_7f4a_7c15)) | 1)
    }

    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }

    fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            let j = (self.next() % (i as u64 + 1)) as usize;
            items.swap(i, j);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::youtube::models::ArtistRef;

    fn song(id: &str, artist: &str) -> SongItem {
        SongItem {
            id: id.into(),
            title: id.into(),
            artists: vec![ArtistRef { name: artist.into(), id: None }],
            album: None,
            duration: Some(200),
            thumbnail: String::new(),
            explicit: false,
            music_video_type: None,
            source: None,
        }
    }

    fn taste() -> Taste {
        Taste { heard: HashSet::new(), avoid_songs: HashSet::from(["skipped".to_string()]), avoid_artists: HashSet::new(), song_seeds: Vec::new(), top_artists: Vec::new() }
    }

    #[test]
    fn picks_keep_to_the_artist_cap_and_leave_skips_out() {
        let songs = vec![song("a1", "A"), song("a2", "A"), song("a3", "A"), song("b1", "B"), song("skipped", "C")];
        let picked = pick(songs.into_iter(), &taste(), false, 10, 2, &mut Rng::new(0));
        assert_eq!(picked.iter().filter(|s| s.artists[0].name == "A").count(), 2);
        assert!(picked.iter().all(|s| s.id != "skipped"));
    }

    #[test]
    fn a_playlist_follows_every_third_song() {
        let songs = (0..6).map(|i| song(&format!("s{i}"), "A")).collect();
        let playlist = |id: &str| YTItem::Playlist(crate::youtube::models::PlaylistItem { id: id.into(), title: id.into(), author: None, song_count_text: None, thumbnail: None });
        let mixed = mix(songs, vec![playlist("p1"), playlist("p2"), playlist("p3")]);
        let ids: Vec<String> = mixed.iter().map(YTItem::id).collect();
        assert_eq!(ids[3], "playlist-p1");
        assert_eq!(ids[7], "playlist-p2");
        assert_eq!(ids.last().map(String::as_str), Some("playlist-p3"));
    }

    fn labelled(kind: RowKind, title: &str, ids: &[&str]) -> FeedSection {
        row(title, kind.label(), None, None, ids.iter().map(|id| YTItem::Song(song(id, "A"))).collect()).unwrap()
    }

    #[test]
    fn rows_take_turns_and_thin_ones_are_dropped() {
        let because = [labelled(RowKind::BecauseYouLike, "b0", &["1", "2", "3", "4"]), labelled(RowKind::BecauseYouLike, "b1", &["5", "6", "7", "8"])];
        let more_like = [labelled(RowKind::MoreLike, "m0", &["1", "9", "10", "11", "12"])];
        let fresh = [labelled(RowKind::NewFromArtists, "n0", &["20", "21", "22", "23"])];
        let genres = [labelled(RowKind::NewGenre, "g0", &["2", "3", "4", "30"])];
        let rows = arrange(&because, &more_like, &[], &fresh, &genres);
        assert_eq!(rows.iter().map(|s| s.title.as_str()).collect::<Vec<_>>(), ["b0", "m0", "n0", "b1"]);
        let kinds: Vec<RowKind> = rows.iter().map(RowKind::of).collect();
        assert_eq!(kinds, [RowKind::BecauseYouLike, RowKind::MoreLike, RowKind::NewFromArtists, RowKind::BecauseYouLike]);
    }

    #[test]
    fn someone_new_has_no_taste_yet_and_one_play_is_enough() {
        assert!(Taste::new(&Listening::default()).is_empty());
        let played = Listening { plays: vec![(song("a", "A"), now_ms())], ..Listening::default() };
        assert!(!Taste::new(&played).is_empty());
        let unwanted = Listening { unwanted_artists: vec!["a".into()], ..played };
        assert!(Taste::new(&unwanted).is_empty());
    }
}
