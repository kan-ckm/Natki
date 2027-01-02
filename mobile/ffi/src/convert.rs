// the core's types as the app sees them, flat and with only what it shows

use crate::people::{Artist, Credit};
use crate::taste::ShelfReason;
use natki_core::lyrics::models::{LyricWord, Lyrics, LyricsSync};
use natki_core::lyrics::voices::split_line;
use natki_core::recommend::RowKind;
use natki_core::romanize::{detect_script, read_line};
use natki_core::youtube::innertube::{InnerTube, IpFamily};
use natki_core::youtube::models::{
    AlbumItem, AlbumPage, AlbumRef, ArtistRef, FeedSection, MoodItem, MoodSection, PlaylistItem, PlaylistPage, SearchResult, SearchSuggestions, SongItem, StreamInfo, VideoStreamInfo,
    YTItem,
};
use natki_core::youtube::session::{classify_stream_error_kind, StreamErrorKind};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum IpChoice {
    Auto,
    V4,
    V6,
}

impl From<IpChoice> for IpFamily {
    fn from(choice: IpChoice) -> Self {
        match choice {
            IpChoice::Auto => IpFamily::Auto,
            IpChoice::V4 => IpFamily::V4,
            IpChoice::V6 => IpFamily::V6,
        }
    }
}

impl From<IpFamily> for IpChoice {
    fn from(family: IpFamily) -> Self {
        match family {
            IpFamily::Auto => Self::Auto,
            IpFamily::V4 => Self::V4,
            IpFamily::V6 => Self::V6,
        }
    }
}

impl IpChoice {
    pub(crate) fn known(self) -> Option<IpFamily> {
        (self != Self::Auto).then(|| self.into())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum SearchKind {
    Songs,
    Albums,
    Playlists,
    Artists,
}

impl SearchKind {
    pub(crate) fn filter(self) -> &'static str {
        match self {
            Self::Songs => "songs",
            Self::Albums => "albums",
            Self::Playlists => "playlists",
            Self::Artists => "artists",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ErrorKind {
    BotCheck,
    RateLimited,
    AuthExpired,
    PremiumOrAgeRestricted,
    GeoOrUnavailable,
    CdnForbidden,
    Network,
    Other,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct StreamError {
    pub kind: ErrorKind,
    pub wait_secs: Option<u64>,
    pub both_ip_blocked: bool,
}

pub(crate) fn stream_error(raw: &str, both_blocked: bool) -> StreamError {
    let (kind, wait_secs, both_ip_blocked) = match classify_stream_error_kind(raw) {
        StreamErrorKind::BotCheck { cooldown_secs, both_ip_blocked } => (ErrorKind::BotCheck, cooldown_secs, both_ip_blocked || both_blocked),
        StreamErrorKind::RateLimited { retry_after_secs } => (ErrorKind::RateLimited, retry_after_secs, false),
        StreamErrorKind::AuthExpired => (ErrorKind::AuthExpired, None, false),
        StreamErrorKind::PremiumOrAgeRestricted => (ErrorKind::PremiumOrAgeRestricted, None, false),
        StreamErrorKind::GeoOrUnavailable => (ErrorKind::GeoOrUnavailable, None, false),
        StreamErrorKind::CdnForbidden { cooldown_secs } => (ErrorKind::CdnForbidden, cooldown_secs, false),
        StreamErrorKind::Network => (ErrorKind::Network, None, false),
        StreamErrorKind::Other => (ErrorKind::Other, None, false),
    };
    StreamError { kind, wait_secs, both_ip_blocked }
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct Song {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_secs: Option<i64>,
    pub thumbnail: String,
    pub explicit: bool,
}

impl From<SongItem> for Song {
    fn from(song: SongItem) -> Self {
        Self {
            artist: song.artist_names(),
            album: song.album.map(|a| a.name).unwrap_or_default(),
            id: song.id,
            title: song.title,
            duration_secs: song.duration,
            thumbnail: song.thumbnail,
            explicit: song.explicit,
        }
    }
}

impl From<Song> for SongItem {
    fn from(song: Song) -> Self {
        // the app keeps the names joined, and lyrics are looked up by the first one alone
        let artists = song
            .artist
            .split(", ")
            .filter(|n| !n.trim().is_empty())
            .map(|n| ArtistRef { name: n.trim().to_string(), id: None })
            .collect();
        Self {
            id: song.id,
            title: song.title,
            artists,
            album: (!song.album.trim().is_empty()).then(|| AlbumRef { name: song.album, id: String::new() }),
            duration: song.duration_secs,
            thumbnail: song.thumbnail,
            explicit: song.explicit,
            ..Default::default()
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct Collection {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub thumbnail: String,
    pub is_album: bool,
}

fn joined(parts: impl IntoIterator<Item = Option<String>>) -> String {
    let mut parts: Vec<String> = parts.into_iter().flatten().filter(|p| !p.trim().is_empty()).collect();
    // on an artist's page a single has its year where the artist would be
    parts.dedup();
    parts.join(" · ")
}

impl From<AlbumItem> for Collection {
    fn from(album: AlbumItem) -> Self {
        let artists = album.artists.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", ");
        Self {
            subtitle: joined([Some(artists), album.year.map(|y| y.to_string())]),
            id: album.browse_id,
            title: album.title,
            thumbnail: album.thumbnail,
            is_album: true,
        }
    }
}

impl From<PlaylistItem> for Collection {
    fn from(playlist: PlaylistItem) -> Self {
        Self {
            // with one thing to say, youtube's answer reads as both the author and the count
            subtitle: joined([playlist.song_count_text.filter(|c| playlist.author.as_ref() != Some(c)), playlist.author].into_iter().rev()),
            id: playlist.id.strip_prefix("VL").unwrap_or(&playlist.id).to_string(),
            title: playlist.title,
            thumbnail: playlist.thumbnail.unwrap_or_default(),
            is_album: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum Item {
    Track { song: Song },
    // not called Collection, inside the generated class that would hide the type
    Group { collection: Collection },
    Person { artist: Artist },
}

impl From<YTItem> for Item {
    fn from(item: YTItem) -> Self {
        match item {
            YTItem::Song(song) => Self::Track { song: song.into() },
            YTItem::Album(album) => Self::Group { collection: album.into() },
            YTItem::Playlist(playlist) => Self::Group { collection: playlist.into() },
            YTItem::Artist(artist) => Self::Person { artist: artist.into() },
        }
    }
}

pub(crate) fn items(found: Vec<YTItem>) -> Vec<Item> {
    found.into_iter().map(Item::from).collect()
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct Found {
    pub items: Vec<Item>,
    // asks for what comes after these
    pub more: Option<String>,
}

impl From<SearchResult> for Found {
    fn from(found: SearchResult) -> Self {
        Self { items: items(found.items), more: found.continuation }
    }
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct SearchHints {
    pub queries: Vec<String>,
    pub items: Vec<Item>,
}

impl From<SearchSuggestions> for SearchHints {
    fn from(hints: SearchSuggestions) -> Self {
        Self { queries: hints.queries, items: items(hints.items) }
    }
}

// a mood or a genre, and what youtube wants to hear to open it
#[derive(Clone, Debug, uniffi::Record)]
pub struct Mood {
    pub title: String,
    pub color: Option<u32>,
    pub browse_id: String,
    pub params: Option<String>,
}

impl From<MoodItem> for Mood {
    fn from(mood: MoodItem) -> Self {
        Self {
            title: mood.title,
            // argb in the low 32 bits
            color: mood.stripe_color.map(|c| c as u32),
            browse_id: mood.browse_id,
            params: mood.params,
        }
    }
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct MoodGroup {
    pub title: String,
    pub moods: Vec<Mood>,
}

impl From<MoodSection> for MoodGroup {
    fn from(section: MoodSection) -> Self {
        Self { title: section.title, moods: section.items.into_iter().map(Mood::from).collect() }
    }
}

// what a mood opens, each thing once: youtube lists some under several headings
pub(crate) fn mood_items(found: Vec<YTItem>) -> Vec<Item> {
    let mut seen = HashSet::new();
    items(found)
        .into_iter()
        .filter(|item| {
            seen.insert(match item {
                Item::Track { song } => song.id.clone(),
                Item::Group { collection } => collection.id.clone(),
                Item::Person { artist } => artist.id.clone(),
            })
        })
        .collect()
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct HomeShelf {
    pub id: String,
    pub title: String,
    // set on the rows grown from what someone listens to
    pub reason: Option<ShelfReason>,
    pub items: Vec<Item>,
}

pub(crate) fn shelves(sections: Vec<FeedSection>) -> Vec<HomeShelf> {
    listed(sections, |_| None)
}

// the rows grown from what someone plays. youtube labels some of its own rows too, so only the caller knows which are which
pub(crate) fn own_shelves(sections: Vec<FeedSection>) -> Vec<HomeShelf> {
    listed(sections, |section| Some(RowKind::of(section).into()))
}

fn listed(sections: Vec<FeedSection>, reason: impl Fn(&FeedSection) -> Option<ShelfReason>) -> Vec<HomeShelf> {
    let mut seen = HashSet::new();
    sections
        .into_iter()
        .filter_map(|section| {
            let reason = reason(&section);
            // the list on screen needs every id to be different, also between the two kinds of rows
            let id = if reason.is_some() { format!("yours/{}", section.id()) } else { section.id() };
            let items = items(section.items);
            (!items.is_empty() && seen.insert(id.clone())).then_some(HomeShelf { id, title: section.title, reason, items })
        })
        .collect()
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct CollectionPage {
    pub title: String,
    pub subtitle: String,
    pub thumbnail: String,
    // who made an album, empty for a playlist
    pub artists: Vec<Credit>,
    pub songs: Vec<Song>,
    // asks for the songs after these, a long playlist comes a hundred at a time
    pub more: Option<String>,
}

impl CollectionPage {
    fn new(about: Collection, songs: Vec<SongItem>) -> Self {
        Self {
            title: about.title,
            subtitle: about.subtitle,
            thumbnail: about.thumbnail,
            artists: Vec::new(),
            songs: songs.into_iter().map(Song::from).collect(),
            more: None,
        }
    }
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct MoreSongs {
    pub songs: Vec<Song>,
    pub more: Option<String>,
}

impl From<PlaylistPage> for CollectionPage {
    fn from(mut page: PlaylistPage) -> Self {
        // the app counts the songs it has, and for some playlists youtube puts the views here instead
        page.playlist.song_count_text = None;
        Self { more: page.continuation, ..Self::new(page.playlist.into(), page.songs) }
    }
}

impl From<AlbumPage> for CollectionPage {
    fn from(page: AlbumPage) -> Self {
        let artists = page.album.artists.iter().cloned().map(Credit::from).collect();
        Self { artists, ..Self::new(page.album.into(), page.songs) }
    }
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct Stream {
    pub url: String,
    pub codec: String,
    pub label: String,
    pub is_hls: bool,
    pub duration_secs: Option<f64>,
    // how much louder than the rest the song is, when youtube says so
    pub loudness_db: Option<f64>,
    pub headers: HashMap<String, String>,
    // the link only answers the kind of address it was given to, so the player has to use the same
    pub ip_family: IpChoice,
}

impl From<StreamInfo> for Stream {
    fn from(info: StreamInfo) -> Self {
        let codec = info.codec.to_uppercase();
        let label = match info.bitrate {
            Some(bps) if bps > 0 => format!("{codec} {}kbps", bps / 1000),
            _ => info.format_label,
        };
        Self {
            ip_family: InnerTube::url_bound_ip_family(&info.url).map_or(IpChoice::Auto, IpChoice::from),
            url: info.url,
            codec,
            label,
            is_hls: info.is_hls,
            duration_secs: info.approx_duration,
            loudness_db: info.loudness_db,
            headers: info.headers,
        }
    }
}

// a song's video without its sound
#[derive(Clone, Debug, uniffi::Record)]
pub struct Video {
    // which one it is, to forget its link
    pub id: String,
    pub url: String,
    pub is_hls: bool,
    pub width: u32,
    pub height: u32,
    pub headers: HashMap<String, String>,
    pub ip_family: IpChoice,
}

impl From<VideoStreamInfo> for Video {
    fn from(info: VideoStreamInfo) -> Self {
        Self {
            ip_family: InnerTube::url_bound_ip_family(&info.url).map_or(IpChoice::Auto, IpChoice::from),
            id: info.video_id,
            url: info.url,
            is_hls: info.is_hls,
            width: info.width,
            height: info.height,
            headers: info.headers,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct LyricsWord {
    pub text: String,
    pub start_ms: i64,
    pub end_ms: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct LyricsLine {
    pub time_ms: i64,
    // when the singing stops, where the source says so
    pub end_ms: Option<i64>,
    pub text: String,
    // empty unless the source timed every word
    pub words: Vec<LyricsWord>,
    // the voices behind the lead, which the text above then leaves out
    pub backing: Option<LyricsBacking>,
    // the line in latin letters, for writing many can't read
    pub reading: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct LyricsBacking {
    pub time_ms: i64,
    pub end_ms: i64,
    pub text: String,
    pub words: Vec<LyricsWord>,
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct LyricsSheet {
    pub source: String,
    pub is_synced: bool,
    pub lines: Vec<LyricsLine>,
}

impl From<Lyrics> for LyricsSheet {
    fn from(lyrics: Lyrics) -> Self {
        let is_synced = lyrics.is_synced;
        let has_words = lyrics.sync == LyricsSync::Word;
        let ms = |secs: f64| (secs.max(0.0) * 1000.0).round() as i64;
        let words = |words: Vec<LyricWord>| -> Vec<LyricsWord> {
            words.into_iter().filter(|_| has_words).map(|w| LyricsWord { text: w.text, start_ms: ms(w.start), end_ms: ms(w.end) }).collect()
        };
        let texts: Vec<String> = lyrics.lines.iter().map(|l| l.text.clone()).collect();
        let script = detect_script(&texts);
        let after: Vec<f64> = lyrics.lines.iter().skip(1).map(|l| l.time).collect();
        let lines = lyrics
            .lines
            .into_iter()
            .enumerate()
            // an empty line in timed lyrics is a pause worth showing, in plain ones it is only spacing
            .filter(|(_, l)| is_synced || !l.text.trim().is_empty())
            .map(|(at, line)| {
                let parts = split_line(&line, after.get(at).copied().unwrap_or(line.time + 4.0));
                // a line that is nothing but brackets is sung by someone too
                let (lead, backing) = if parts.lead.text.trim().is_empty() { (line, None) } else { (parts.lead, parts.backing) };
                let given = lead.sub_line.filter(|s| !s.trim().is_empty());
                LyricsLine {
                    time_ms: ms(lead.time),
                    end_ms: lead.end.map(ms),
                    words: words(lead.words),
                    reading: given.or_else(|| read_line(&lead.text, script)),
                    text: lead.text,
                    backing: backing.map(|b| LyricsBacking { time_ms: ms(b.time), end_ms: ms(b.end.unwrap_or(b.time)), text: b.text, words: words(b.words) }),
                }
            })
            .collect();
        Self { source: lyrics.provider_name, is_synced, lines }
    }
}
