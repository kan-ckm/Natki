use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtistRef {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub id: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlbumRef {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub id: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SongItem {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub artists: Vec<ArtistRef>,
    #[serde(default)]
    pub album: Option<AlbumRef>,
    #[serde(default)]
    pub duration: Option<i64>,
    #[serde(default)]
    pub thumbnail: String,
    #[serde(default)]
    pub explicit: bool,
    #[serde(default)]
    pub music_video_type: Option<String>,
    // where the audio lives when it isn't youtube, local for a file on this computer or link plus a device id for one on a paired device
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

impl SongItem {
    pub fn artist_names(&self) -> String {
        self.artists
            .iter()
            .map(|a| a.name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    }

    pub fn is_video(&self) -> bool {
        match &self.music_video_type {
            Some(t) => t != "MUSIC_VIDEO_TYPE_ATV",
            None => false,
        }
    }

    pub fn is_remote_or_local(&self) -> bool {
        self.source.is_some()
    }

    #[cfg(feature = "desktop")]
    pub fn is_remote_server(&self) -> bool {
        self.source
            .as_deref()
            .is_some_and(|s| crate::sources::parse_source_tag(s).is_some())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlbumItem {
    pub browse_id: String,
    #[serde(default)]
    pub playlist_id: Option<String>,
    pub title: String,
    pub artists: Vec<ArtistRef>,
    #[serde(default)]
    pub year: Option<i64>,
    pub thumbnail: String,
    #[serde(default)]
    pub explicit: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtistItem {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub thumbnail: Option<String>,
    #[serde(default)]
    pub subtitle: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistItem {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub song_count_text: Option<String>,
    #[serde(default)]
    pub thumbnail: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", content = "data", rename_all = "camelCase")]
pub enum YTItem {
    Song(SongItem),
    Album(AlbumItem),
    Artist(ArtistItem),
    Playlist(PlaylistItem),
}

impl YTItem {
    pub fn id(&self) -> String {
        match self {
            YTItem::Song(s) => format!("song-{}", s.id),
            YTItem::Album(a) => format!("album-{}", a.browse_id),
            YTItem::Artist(a) => format!("artist-{}", a.id),
            YTItem::Playlist(p) => format!("playlist-{}", p.id),
        }
    }

    pub fn title(&self) -> &str {
        match self {
            YTItem::Song(s) => &s.title,
            YTItem::Album(a) => &a.title,
            YTItem::Artist(a) => &a.title,
            YTItem::Playlist(p) => &p.title,
        }
    }

    pub fn thumbnail(&self) -> Option<&str> {
        match self {
            YTItem::Song(s) => Some(&s.thumbnail),
            YTItem::Album(a) => Some(&a.thumbnail),
            YTItem::Artist(a) => a.thumbnail.as_deref(),
            YTItem::Playlist(p) => p.thumbnail.as_deref(),
        }
    }

    pub fn song(&self) -> Option<&SongItem> {
        if let YTItem::Song(s) = self {
            Some(s)
        } else {
            None
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WatchEndpoint {
    #[serde(default)]
    pub video_id: Option<String>,
    #[serde(default)]
    pub playlist_id: Option<String>,
    #[serde(default)]
    pub params: Option<String>,
    #[serde(default)]
    pub index: Option<usize>,
}

impl WatchEndpoint {
    pub fn radio(video_id: &str) -> Self {
        Self {
            video_id: Some(video_id.to_string()),
            playlist_id: Some(format!("RDAMVM{}", video_id)),
            params: Some("wAEB".to_string()),
            index: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FeedSection {
    pub title: String,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub thumbnail: Option<String>,
    #[serde(default)]
    pub more_browse_id: Option<String>,
    #[serde(default)]
    pub more_params: Option<String>,
    pub items: Vec<YTItem>,
}

impl FeedSection {
    pub fn id(&self) -> String {
        let first_id = self.items.first().map(|i| i.id()).unwrap_or_default();
        format!("{}{}", self.title, first_id)
    }

    // the same row with other cards in it
    pub fn with_items(&self, items: Vec<YTItem>) -> Self {
        Self {
            title: self.title.clone(),
            label: self.label.clone(),
            thumbnail: self.thumbnail.clone(),
            more_browse_id: self.more_browse_id.clone(),
            more_params: self.more_params.clone(),
            items,
        }
    }

    pub fn is_all_songs(&self) -> bool {
        !self.items.is_empty() && self.items.iter().all(|i| i.song().is_some())
    }
}

// one tile on search's moods and genres page, a name, its colour stripe and the page it opens
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MoodItem {
    pub title: String,
    pub stripe_color: Option<i64>,
    pub browse_id: String,
    pub params: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MoodSection {
    pub title: String,
    pub items: Vec<MoodItem>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HomeChip {
    pub title: String,
    pub params: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HomePage {
    pub chips: Vec<HomeChip>,
    pub sections: Vec<FeedSection>,
    pub continuation: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchSummary {
    pub top: Option<YTItem>,
    pub sections: Vec<FeedSection>,
    #[serde(default)]
    pub corrected_query: Option<String>,
    #[serde(default)]
    pub did_you_mean: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResult {
    pub items: Vec<YTItem>,
    pub continuation: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchSuggestions {
    pub queries: Vec<String>,
    pub items: Vec<YTItem>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlbumPage {
    pub album: AlbumItem,
    pub songs: Vec<SongItem>,
    pub other_versions: Vec<YTItem>,
    pub description: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtistPage {
    pub artist: ArtistItem,
    pub banner: Option<String>,
    pub subscribers: Option<String>,
    pub monthly_listeners: Option<String>,
    pub description: Option<String>,
    pub shuffle_endpoint: Option<WatchEndpoint>,
    pub radio_endpoint: Option<WatchEndpoint>,
    pub sections: Vec<FeedSection>,
}

impl ArtistPage {
    // Picks the newest album or single across shelves (YouTube lists newest first within each shelf).
    pub fn latest_release(&self) -> Option<&AlbumItem> {
        let candidates: Vec<&AlbumItem> = self
            .sections
            .iter()
            .filter_map(|s| {
                s.items.iter().find_map(|i| match i {
                    YTItem::Album(a) => Some(a),
                    _ => None,
                })
            })
            .collect();
        if candidates.is_empty() {
            return None;
        }
        let mut best = candidates[0];
        for cand in candidates.into_iter().skip(1) {
            match (cand.year, best.year) {
                (Some(cy), Some(by)) if cy > by => best = cand,
                (Some(_), None) => best = cand,
                _ => {}
            }
        }
        Some(best)
    }
}

#[cfg(test)]
mod artist_page_tests {
    use super::*;

    fn mk_album(id: &str, title: &str, year: Option<i64>) -> YTItem {
        YTItem::Album(AlbumItem {
            browse_id: id.into(),
            playlist_id: None,
            title: title.into(),
            artists: vec![],
            year,
            thumbnail: String::new(),
            explicit: false,
        })
    }

    #[test]
    fn latest_release_prefers_newest_year_across_shelves() {
        let page = ArtistPage {
            artist: ArtistItem { id: "UC1".into(), title: "Artist".into(), thumbnail: None, subtitle: None },
            banner: None,
            subscribers: None,
            monthly_listeners: None,
            description: None,
            shuffle_endpoint: None,
            radio_endpoint: None,
            sections: vec![
                FeedSection {
                    title: "Albums".into(),
                    label: None,
                    thumbnail: None,
                    more_browse_id: None,
                    more_params: None,
                    items: vec![mk_album("MPREold", "Old Album", Some(2023))],
                },
                FeedSection {
                    title: "Singles".into(),
                    label: None,
                    thumbnail: None,
                    more_browse_id: None,
                    more_params: None,
                    items: vec![mk_album("MPREnew", "New Single", Some(2026))],
                },
            ],
        };
        assert_eq!(page.latest_release().map(|a| a.browse_id.as_str()), Some("MPREnew"));
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistPage {
    pub playlist: PlaylistItem,
    pub songs: Vec<SongItem>,
    pub continuation: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NextResult {
    pub items: Vec<SongItem>,
    pub current_index: Option<usize>,
    pub continuation: Option<String>,
    pub lyrics_browse_id: Option<String>,
    pub related_browse_id: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamInfo {
    pub url: String,
    pub proxy_url: String,
    pub headers: HashMap<String, String>,
    pub codec: String,
    pub sample_rate: Option<i64>,
    pub bitrate: Option<i64>,
    pub loudness_db: Option<f64>,
    pub expires_at_unix: i64,
    pub is_hls: bool,
    pub approx_duration: Option<f64>,
    pub format_label: String,
    #[serde(default)]
    pub content_length: Option<u64>,
    #[serde(default)]
    pub mime_type: Option<String>,
    #[serde(skip)]
    pub patched_init: Option<Vec<u8>>,
    #[serde(skip)]
    pub client_name: Option<&'static str>,
}

// adaptive h.264 video stream from youtube with dash init and segment index byte ranges
#[derive(Clone, Debug)]
pub struct VideoStreamInfo {
    pub video_id: String,
    pub url: String,
    pub headers: HashMap<String, String>,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub init_range: Option<(u64, u64)>,
    pub index_range: Option<(u64, u64)>,
    pub content_length: Option<u64>,
    pub duration: Option<f64>,
    // a playlist of pieces without sound, only given to phones
    pub is_hls: bool,
}
