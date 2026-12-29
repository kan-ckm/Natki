use crate::lyrics::models::LyricsProvider;
use crate::youtube::models::SongItem;
use chrono::{Datelike, Local, TimeZone, Timelike, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::RwLock;
use uuid::Uuid;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibrarySong {
    pub id: String,
    pub item: SongItem,
    pub liked_at: Option<i64>,
    pub last_played_at: Option<i64>,
    pub play_count: usize,
    // how long it's really been listened to here, for the listening stats
    #[serde(default)]
    pub listened_ms: i64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PlaylistSource {
    #[default]
    Local,
    YoutubeMusic,
    Spotify,
    AppleMusic,
    Device,
}

impl PlaylistSource {
    pub fn label(self) -> &'static str {
        match self {
            Self::Local => "Local",
            Self::YoutubeMusic => "YouTube Music",
            Self::Spotify => "Spotify",
            Self::AppleMusic => "Apple Music",
            Self::Device => "From devices",
        }
    }
}

pub fn infer_playlist_source(p: &LocalPlaylist) -> PlaylistSource {
    if let Some(source) = p.source {
        return source;
    }
    if let Some(desc) = p.description.as_deref() {
        let lower = desc.to_ascii_lowercase();
        if lower.contains("synced from spotify") || lower.contains("imported from spotify") {
            return PlaylistSource::Spotify;
        }
        if lower.contains("synced from apple music") || lower.contains("imported from apple music") {
            return PlaylistSource::AppleMusic;
        }
        if lower.contains("synced from youtube music") || lower.contains("imported from youtube music") {
            return PlaylistSource::YoutubeMusic;
        }
    }
    if p.id.starts_with("ytm-") {
        return PlaylistSource::YoutubeMusic;
    }
    PlaylistSource::Local
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalPlaylist {
    pub id: String,
    pub name: String,
    pub created_at: i64,
    pub song_ids: Vec<String>,
    pub is_pinned: bool,
    // either a phone style key (gt, gb, bl, bd) or a picked file under playlist_covers
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover: Option<String>,
    // what it's about, the phone's playlist description
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<PlaylistSource>,
    // keeps fields written by newer builds when this build saves the file back
    #[serde(flatten)]
    extra: HashMap<String, serde_json::Value>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayEvent {
    pub song_id: String,
    pub played_at: i64,
    // how long it was really heard, from this computer's own listen or the device's playTime, 0 when nobody said
    #[serde(default, skip_serializing_if = "is_zero")]
    pub play_time: i64,
}

fn is_zero(v: &i64) -> bool {
    *v == 0
}

// the song playing right now and how much of it was heard, written down as it goes so quitting or a crash doesn't lose it before the next song starts
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingListen {
    pub song: SongItem,
    pub started_at: i64,
    pub listened_ms: i64,
}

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
}

// one change made here that the paired devices haven't heard about yet, a like, an unlike or a play
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JournalEntry {
    pub seq: u64,
    pub kind: String,
    pub song_id: String,
    pub at: i64,
    #[serde(default)]
    pub play_time: i64,
}

// a playlist that lives on a paired device, mirrored here read-only and replaced on every sync
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MirroredPlaylist {
    pub id: String,
    pub device_id: String,
    pub device_name: String,
    pub name: String,
    pub song_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

// one playlist received from a paired device or backup, carrying its cover choice or raw cover bytes
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemotePlaylist {
    pub id: String,
    pub name: String,
    pub song_ids: Vec<String>,
    pub cover: Option<String>,
    pub description: Option<String>,
    pub cover_bytes: Option<Vec<u8>>,
}

// what a paired device's library said at the last sync, in this app's own terms
#[derive(Clone, Debug, Default)]
pub struct RemoteLibrary {
    pub songs: HashMap<String, SongItem>,
    pub liked: Vec<(String, i64)>,
    pub known: HashSet<String>,
    pub playlists: Vec<RemotePlaylist>,
    // song, when it was played (utc) and how long it was heard
    pub events: Vec<(String, i64, i64)>,
    // the newest play's time as the device itself wrote it, for asking only for what came after next time
    pub events_mark: Option<i64>,
}

// what another device pushed here, the songs it talks about, its plays and what it liked or unliked
#[derive(Clone, Debug, Default)]
pub struct IncomingChanges {
    pub songs: Vec<SongItem>,
    // song, when (utc) and how long it was heard
    pub plays: Vec<(String, i64, i64)>,
    pub liked: Vec<String>,
    pub unliked: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TopSongEntry {
    pub song: SongItem,
    pub plays: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TopArtistEntry {
    pub name: String,
    pub id: Option<String>,
    pub plays: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MonthRecap {
    pub month_label: String,
    pub plays: usize,
    pub minutes: usize,
    pub top_songs: Vec<TopSongEntry>,
    pub top_artists: Vec<TopArtistEntry>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TopGenreEntry {
    pub name: String,
    pub plays: usize,
    pub fraction: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeriodStats {
    pub plays: usize,
    pub minutes: usize,
    pub unique_songs: usize,
    pub unique_artists: usize,
    pub skips: usize,
    pub hourly: [u32; 24],
    pub peak_hour: Option<u8>,
    pub top_songs: Vec<TopSongEntry>,
    pub top_artists: Vec<TopArtistEntry>,
    #[serde(default)]
    pub top_genres: Vec<TopGenreEntry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prev_period_minutes: Option<usize>,
}

impl Default for PeriodStats {
    fn default() -> Self {
        Self {
            plays: 0,
            minutes: 0,
            unique_songs: 0,
            unique_artists: 0,
            skips: 0,
            hourly: [0; 24],
            peak_hour: None,
            top_songs: Vec::new(),
            top_artists: Vec::new(),
            top_genres: Vec::new(),
            prev_period_minutes: None,
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListeningInsights {
    pub streak_days: usize,
    pub active_days_30d: usize,
    pub today_minutes: usize,
    pub week: PeriodStats,
    pub month: PeriodStats,
    pub all_time: PeriodStats,
}

// returns (hour, minute, second, formatted date label) using the host's local timezone
pub fn local_clock_now() -> (u32, u32, u32, String) {
    let now = Local::now();
    (now.hour(), now.minute(), now.second(), now.format("%A, %b %-d").to_string())
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerSession {
    pub queue: Vec<SongItem>,
    pub index: usize,
    pub position: f64,
    pub title: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderMeta {
    pub id: String,
    pub display_name: String,
    pub detail: String,
    pub enabled: bool,
}

fn default_player_bar_style() -> String {
    "auto".to_string()
}

fn default_true() -> bool {
    true
}

fn default_audio_quality() -> String {
    "auto".to_string()
}

fn default_extra_prefs() -> serde_json::Value {
    serde_json::json!({})
}

fn default_shared_folders() -> Vec<String> {
    dirs::audio_dir()
        .filter(|d| d.is_dir())
        .map(|d| vec![d.to_string_lossy().into_owned()])
        .unwrap_or_default()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    #[serde(default = "default_player_bar_style")]
    pub player_bar_style: String,
    pub high_quality_audio: bool,
    pub normalize_volume: bool,
    pub hide_explicit: bool,
    pub lyrics_blur: bool,
    pub lyrics_glow: bool,
    pub animated_backgrounds: bool,
    pub lyrics_size: f64,
    // default lyrics timing offset in milliseconds, positive advances lyrics earlier
    #[serde(default)]
    pub lyrics_offset_ms: i32,
    pub lyrics_position: String,
    pub lyrics_open: bool,
    pub player_volume: f64,
    pub profile_name: String,
    pub recent_searches: Vec<String>,
    pub lyrics_provider_order: Vec<String>,
    pub lyrics_providers_disabled: Vec<String>,
    // folders whose songs play here and stream to paired devices (flac included)
    #[serde(default = "default_shared_folders")]
    pub shared_folders: Vec<String>,
    // individual audio files imported in-place without copying, played straight from disk
    #[serde(default)]
    pub local_files: Vec<String>,
    #[serde(default = "default_true")]
    pub share_local_files: bool,
    // the name paired devices see, and empty means the computer's own name
    #[serde(default)]
    pub device_name: String,
    #[serde(default = "default_true")]
    pub hero_auto_turn: bool,
    #[serde(default = "default_audio_quality")]
    pub audio_quality: String,
    #[serde(default = "default_extra_prefs")]
    pub prefs: serde_json::Value,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            player_bar_style: default_player_bar_style(),
            high_quality_audio: true,
            normalize_volume: true,
            hide_explicit: false,
            lyrics_blur: true,
            lyrics_glow: true,
            animated_backgrounds: true,
            lyrics_size: 1.0,
            lyrics_offset_ms: 0,
            lyrics_position: "left".to_string(),
            lyrics_open: false,
            player_volume: 1.0,
            profile_name: String::new(),
            recent_searches: Vec::new(),
            lyrics_provider_order: LyricsProvider::DEFAULT_ORDER
                .iter()
                .map(|p| p.as_str().to_string())
                .collect(),
            lyrics_providers_disabled: Vec::new(),
            shared_folders: default_shared_folders(),
            local_files: Vec::new(),
            share_local_files: true,
            device_name: String::new(),
            hero_auto_turn: true,
            audio_quality: default_audio_quality(),
            prefs: default_extra_prefs(),
        }
    }
}

impl AppSettings {
    pub fn ordered_providers(&self) -> Vec<LyricsProvider> {
        let mut seen = HashSet::new();
        let mut order = Vec::new();
        for s in &self.lyrics_provider_order {
            if let Some(p) = LyricsProvider::from_str(s) {
                if seen.insert(p) {
                    order.push(p);
                }
            }
        }
        for p in LyricsProvider::DEFAULT_ORDER {
            if seen.insert(p) {
                order.push(p);
            }
        }
        order
    }

    pub fn ordered_enabled_providers(&self) -> Vec<LyricsProvider> {
        let disabled: HashSet<LyricsProvider> = self
            .lyrics_providers_disabled
            .iter()
            .filter_map(|s| LyricsProvider::from_str(s))
            .collect();
        self.ordered_providers()
            .into_iter()
            .filter(|p| !disabled.contains(p))
            .collect()
    }

    pub fn provider_metas(&self) -> Vec<ProviderMeta> {
        let disabled: HashSet<LyricsProvider> = self
            .lyrics_providers_disabled
            .iter()
            .filter_map(|s| LyricsProvider::from_str(s))
            .collect();
        self.ordered_providers()
            .into_iter()
            .map(|p| ProviderMeta {
                id: p.as_str().to_string(),
                display_name: p.display_name().to_string(),
                detail: p.detail().to_string(),
                enabled: !disabled.contains(&p),
            })
            .collect()
    }
}

fn default_speed() -> f32 {
    1.0
}

// per-song playback tuning saved alongside lyrics_offsets
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SongTuning {
    #[serde(default = "default_speed")]
    pub speed: f32,
    #[serde(default)]
    pub pitch_semitones: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub eq_preset_id: Option<String>,
}

impl Default for SongTuning {
    fn default() -> Self {
        Self {
            speed: 1.0,
            pitch_semitones: 0.0,
            eq_preset_id: None,
        }
    }
}

impl SongTuning {
    pub fn clamped(mut self) -> Self {
        self.speed = if self.speed.is_finite() {
            self.speed.clamp(0.5, 2.0)
        } else {
            1.0
        };
        self.pitch_semitones = if self.pitch_semitones.is_finite() {
            self.pitch_semitones.clamp(-12.0, 12.0)
        } else {
            0.0
        };
        self.eq_preset_id = self
            .eq_preset_id
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        self
    }

    pub fn is_default(&self) -> bool {
        (self.speed - 1.0).abs() < 1e-3
            && self.pitch_semitones.abs() < 1e-2
            && self.eq_preset_id.is_none()
    }
}

// manual per-song metadata/video overrides stored separately so original files and synced caches stay untouched
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SongEdit {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artist: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video_id: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_video: bool,
}

impl SongEdit {
    pub fn normalized(mut self) -> Self {
        let clean = |v: Option<String>| v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        self.title = clean(self.title);
        self.artist = clean(self.artist);
        self.album = clean(self.album);
        self.cover = clean(self.cover);
        self.video_id = clean(self.video_id);
        if self.no_video {
            self.video_id = None;
        }
        self
    }

    pub fn is_empty(&self) -> bool {
        self.title.is_none()
            && self.artist.is_none()
            && self.album.is_none()
            && self.cover.is_none()
            && self.video_id.is_none()
            && !self.no_video
    }

    pub fn apply_to(&self, song: &mut SongItem) {
        if let Some(title) = &self.title {
            song.title = title.clone();
        }
        if let Some(artist) = &self.artist {
            song.artists = vec![crate::youtube::models::ArtistRef {
                name: artist.clone(),
                id: song.artists.first().and_then(|a| a.id.clone()),
            }];
        }
        if let Some(album) = &self.album {
            let id = song.album.as_ref().map(|a| a.id.clone()).unwrap_or_default();
            song.album = Some(crate::youtube::models::AlbumRef { name: album.clone(), id });
        }
        if let Some(cover) = &self.cover {
            song.thumbnail = cover.clone();
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoreData {
    #[serde(default)]
    songs: HashMap<String, LibrarySong>,
    #[serde(default)]
    playlists: Vec<LocalPlaylist>,
    #[serde(default)]
    events: Vec<PlayEvent>,
    #[serde(default)]
    session: Option<PlayerSession>,
    #[serde(default)]
    settings: AppSettings,
    #[serde(default)]
    journal: Vec<JournalEntry>,
    #[serde(default)]
    journal_seq: u64,
    #[serde(default)]
    mirrored: Vec<MirroredPlaylist>,
    // ids of mirrored playlists the listener put in their own playlists, kept apart since every sync replaces the mirrors
    #[serde(default)]
    shown_mirrored: Vec<String>,
    #[serde(default)]
    skips: Vec<Skip>,
    // per-song lyrics timing offsets in milliseconds, positive advances lyrics earlier
    #[serde(default)]
    lyrics_offsets: HashMap<String, i32>,
    // per-song speed, pitch, and EQ preset overrides
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    song_tunings: HashMap<String, SongTuning>,
    // manual per-song metadata/cover/video overrides
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    song_edits: HashMap<String, SongEdit>,
    // user-marked AI artists (canonical key -> display name)
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    ai_artists: HashMap<String, String>,
    // real genre tags collected from local files or SongAbout metadata
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    song_genres: HashMap<String, String>,
    // bookmarked external playlists and albums from YouTube Music
    #[serde(default)]
    saved_collections: Vec<SavedCollection>,
    // collapsible Zen Browser-style folders grouping sidebar playlists
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    playlist_folders: Vec<PlaylistFolder>,
    // artists followed by the listener on this device
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    followed_artists: Vec<FollowedArtist>,
    // custom drag-and-drop ordering of liked songs; empty falls back to newest liked_at first
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    liked_order: Vec<String>,
    // keeps top-level fields from other builds intact when saving the shared file
    #[serde(flatten)]
    extra: HashMap<String, serde_json::Value>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SavedCollectionKind {
    Playlist,
    Album,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedCollection {
    pub id: String,
    pub kind: SavedCollectionKind,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover: Option<String>,
    #[serde(default)]
    pub is_pinned: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_cover: Option<String>,
    pub saved_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtistRelease {
    pub browse_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub playlist_id: Option<String>,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover: Option<String>,
    #[serde(default)]
    pub explicit: bool,
    pub discovered_at: i64,
}

impl ArtistRelease {
    pub fn from_album(album: &crate::youtube::models::AlbumItem, discovered_at: i64) -> Self {
        Self {
            browse_id: album.browse_id.clone(),
            playlist_id: album.playlist_id.clone(),
            title: album.title.clone(),
            year: album.year,
            cover: (!album.thumbnail.trim().is_empty()).then(|| album.thumbnail.clone()),
            explicit: album.explicit,
            discovered_at,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FollowedArtist {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subscribers: Option<String>,
    #[serde(default)]
    pub is_pinned: bool,
    pub followed_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_release: Option<ArtistRelease>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_checked_at: Option<i64>,
    #[serde(default)]
    pub has_unseen_release: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistSummary {
    pub id: String,
    pub name: String,
    pub created_at: i64,
    pub song_ids: Vec<String>,
    pub is_pinned: bool,
    pub covers: Vec<String>,
    // chosen style key or local cover path, when the listener picked one
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    // set for a playlist mirrored from a paired device
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_id: Option<String>,
    // a device's playlist the listener chose to see among their own playlists and in the sidebar
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub in_my_playlists: bool,
    #[serde(default)]
    pub source: PlaylistSource,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistFolder {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub playlist_ids: Vec<String>,
    #[serde(default)]
    pub collapsed: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibrarySnapshot {
    pub liked_ids: Vec<String>,
    pub liked_songs: Vec<SongItem>,
    pub recent_songs: Vec<SongItem>,
    pub playlists: Vec<PlaylistSummary>,
    pub on_repeat: Option<SongItem>,
    pub forgotten_favorites: Vec<SongItem>,
    pub gacha_pool: Vec<SongItem>,
    pub recap: MonthRecap,
    pub device_playlists: Vec<PlaylistSummary>,
    #[serde(default)]
    pub lyrics_offsets: HashMap<String, i32>,
    #[serde(default)]
    pub song_tunings: HashMap<String, SongTuning>,
    #[serde(default)]
    pub song_edits: HashMap<String, SongEdit>,
    #[serde(default)]
    pub ai_artists: HashMap<String, String>,
    #[serde(default)]
    pub saved_collections: Vec<SavedCollection>,
    #[serde(default)]
    pub playlist_folders: Vec<PlaylistFolder>,
    #[serde(default)]
    pub followed_artists: Vec<FollowedArtist>,
    #[serde(default)]
    pub insights: ListeningInsights,
}

impl LibrarySnapshot {
    pub fn is_collection_saved(&self, kind: SavedCollectionKind, id: &str) -> bool {
        self.saved_collections.iter().any(|c| c.kind == kind && c.id == id)
    }

    pub fn is_artist_followed(&self, id: &str) -> bool {
        self.followed_artists.iter().any(|a| a.id == id)
    }

    pub fn unseen_release_count(&self) -> usize {
        self.followed_artists.iter().filter(|a| a.has_unseen_release && a.latest_release.is_some()).count()
    }
}

pub struct Library {
    path: PathBuf,
    data: RwLock<StoreData>,
}

impl Library {
    // the open profile's library, and the first profile's is where it always was
    pub fn new() -> Arc<Self> {
        let dir = crate::profiles::active_data_dir();
        Self::open(dir.join("Library.json"))
    }

    // opens a library at a specific path without touching the user's real store
    pub fn open(path: PathBuf) -> Arc<Self> {
        let data: StoreData = fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();

        Arc::new(Self {
            path,
            data: RwLock::new(data),
        })
    }

    // re-reads the library from disk, replacing what's in memory
    pub async fn reload(&self) {
        let Ok(raw) = fs::read_to_string(&self.path) else {
            return;
        };
        let Ok(parsed) = serde_json::from_str::<StoreData>(&raw) else {
            return;
        };
        *self.data.write().await = parsed;
    }

    pub fn now_ms() -> i64 {
        Utc::now().timestamp_millis()
    }

    // the folder the library lives in, where the link and the local file index keep their own files
    pub fn data_dir(&self) -> PathBuf {
        self.path.parent().map(|p| p.to_path_buf()).unwrap_or_else(|| PathBuf::from("."))
    }

    // where picked playlist cover pictures are stored on disk
    pub fn covers_dir(&self) -> PathBuf {
        self.data_dir().join("playlist_covers")
    }

    // where synced covers for paired-device playlists are cached on disk
    pub fn mirrored_covers_dir(&self) -> PathBuf {
        self.data_dir().join("mirrored_covers")
    }

    // raw bytes and mime for a local playlist's custom picture cover, for LAN and cloud sync
    pub async fn playlist_cover_bytes(&self, id: &str) -> Option<(Vec<u8>, &'static str)> {
        let cover = self.data.read().await.playlists.iter().find(|p| p.id == id)?.cover.clone()?;
        let path = Path::new(&cover);
        if !path.is_absolute() || !path.is_file() {
            return None;
        }
        let bytes = fs::read(path).ok()?;
        let mime = match path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
            Some("png") => "image/png",
            Some("webp") => "image/webp",
            _ => "image/jpeg",
        };
        Some((bytes, mime))
    }

    fn remove_managed_cover(&self, cover: Option<&str>) {
        let Some(path) = cover.map(Path::new) else {
            return;
        };
        if path.parent() == Some(self.covers_dir().as_path()) {
            let _ = fs::remove_file(path);
        }
    }

    async fn save(&self, store: &StoreData) {
        if let Some(dir) = self.path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        if let Ok(json) = serde_json::to_string_pretty(store) {
            // swap through a temp file so another app reading the library never sees half a write
            let tmp = self.path.with_extension("json.tmp");
            if fs::write(&tmp, &json).is_ok() && fs::rename(&tmp, &self.path).is_ok() {
                return;
            }
            let _ = fs::write(&self.path, json);
        }
    }

    fn upsert_song<'a>(store: &'a mut StoreData, song: &SongItem) -> &'a mut LibrarySong {
        let entry = store
            .songs
            .entry(song.id.clone())
            .or_insert_with(|| LibrarySong {
                id: song.id.clone(),
                item: song.clone(),
                liked_at: None,
                last_played_at: None,
                play_count: 0,
                listened_ms: 0,
            });
        entry.item.title = song.title.clone();
        if !song.artists.is_empty() {
            entry.item.artists = song.artists.clone();
        }
        if song.album.is_some() {
            entry.item.album = song.album.clone();
        }
        if !song.thumbnail.is_empty() {
            entry.item.thumbnail = song.thumbnail.clone();
        }
        if song.duration.is_some() {
            entry.item.duration = song.duration;
        }
        entry
    }

    // a file on this computer only means something here, the other devices never hear of it
    fn journaled(song: &SongItem) -> bool {
        song.source.as_deref() != Some("local")
    }

    fn journal(store: &mut StoreData, kind: &str, song_id: &str, at: i64, play_time: i64) {
        store.journal_seq += 1;
        let seq = store.journal_seq;
        store.journal.push(JournalEntry {
            seq,
            kind: kind.to_string(),
            song_id: song_id.to_string(),
            at,
            play_time,
        });
        // a device that never comes back mustn't grow this forever
        if store.journal.len() > 20_000 {
            let drop = store.journal.len() - 20_000;
            store.journal.drain(..drop);
        }
    }

    pub async fn toggle_like(&self, song: SongItem) -> bool {
        let mut store = self.data.write().await;
        let now = Self::now_ms();
        let entry = Self::upsert_song(&mut store, &song);
        let is_liked = if entry.liked_at.is_some() {
            entry.liked_at = None;
            store.liked_order.retain(|id| id != &song.id);
            false
        } else {
            entry.liked_at = Some(now);
            if !store.liked_order.is_empty() {
                store.liked_order.retain(|id| id != &song.id);
                store.liked_order.insert(0, song.id.clone());
            }
            true
        };
        if Self::journaled(&song) {
            Self::journal(&mut store, if is_liked { "like" } else { "unlike" }, &song.id, now, 0);
        }
        self.save(&store).await;
        is_liked
    }

    // likes a batch of songs idempotently (preserving existing liked_at timestamps) and returns only newly-liked IDs for undo
    pub async fn like_songs_batch(&self, songs: Vec<SongItem>) -> Vec<String> {
        if songs.is_empty() {
            return Vec::new();
        }
        let mut store = self.data.write().await;
        let now = Self::now_ms();
        let mut newly_liked = Vec::new();
        for song in songs {
            let entry = Self::upsert_song(&mut store, &song);
            if entry.liked_at.is_none() {
                entry.liked_at = Some(now);
                if Self::journaled(&song) {
                    Self::journal(&mut store, "like", &song.id, now, 0);
                }
                newly_liked.push(song.id);
            }
        }
        if !newly_liked.is_empty() && !store.liked_order.is_empty() {
            let new_set: HashSet<&str> = newly_liked.iter().map(String::as_str).collect();
            store.liked_order.retain(|id| !new_set.contains(id.as_str()));
            let mut updated = newly_liked.clone();
            updated.extend(std::mem::take(&mut store.liked_order));
            store.liked_order = updated;
        }
        self.save(&store).await;
        newly_liked
    }

    // at is when it started, the same moment record_listen later sends to the devices, so a play that comes back from one is known as this one
    pub async fn record_play(&self, song: SongItem, at: i64) {
        let mut store = self.data.write().await;
        let entry = Self::upsert_song(&mut store, &song);
        entry.last_played_at = Some(at);
        entry.play_count += 1;
        store.events.push(PlayEvent {
            song_id: song.id,
            played_at: at,
            play_time: 0,
        });
        self.save(&store).await;
    }

    fn pending_path(&self) -> PathBuf {
        self.data_dir().join("PendingListen.json")
    }

    fn read_pending(&self) -> Option<PendingListen> {
        fs::read(self.pending_path()).ok().and_then(|b| serde_json::from_slice(&b).ok())
    }

    // the song still playing, saved every so often so its listen survives the app closing mid song
    pub fn checkpoint_listen(&self, pending: &PendingListen) {
        let path = self.pending_path();
        if let Ok(json) = serde_json::to_vec(pending) {
            let tmp = path.with_extension("json.tmp");
            if fs::write(&tmp, json).is_ok() {
                let _ = fs::rename(&tmp, &path);
            }
        }
    }

    // a song the app closed in the middle of last time, counted now as the listen it was
    pub async fn finish_pending_listen(&self) {
        let pending = self.read_pending();
        let _ = fs::remove_file(self.pending_path());
        if let Some(p) = pending {
            self.record_listen(p.song, p.started_at, p.listened_ms).await;
        }
    }

    // a play that's over, how long it was really heard, which is what the other devices count towards their stats
    pub async fn record_listen(&self, song: SongItem, started_at: i64, listened_ms: i64) {
        // this listen is over, so what was saved of it while it played isn't needed any more
        if self.read_pending().is_some_and(|p| p.started_at == started_at && p.song.id == song.id) {
            let _ = fs::remove_file(self.pending_path());
        }
        let skipped = is_skip(&song, listened_ms);
        if listened_ms < 5_000 && !skipped {
            return;
        }
        let mut store = self.data.write().await;
        // the play it started with; one that already has its time was counted by an earlier call (a checkpoint racing the song's end)
        let event = store.events.iter().rposition(|e| e.song_id == song.id && e.played_at == started_at);
        if event.is_some_and(|i| store.events[i].play_time > 0) {
            return;
        }
        if skipped {
            let artists = song.artists.iter().map(|a| a.name.clone()).collect();
            store.skips.push(Skip { song_id: song.id.clone(), artists, at: Self::now_ms() });
            if store.skips.len() > MAX_SKIPS {
                let drop = store.skips.len() - MAX_SKIPS;
                store.skips.drain(..drop);
            }
        }
        if listened_ms >= 5_000 {
            if let Some(i) = event {
                store.events[i].play_time = listened_ms;
            }
            let entry = Self::upsert_song(&mut store, &song);
            entry.listened_ms += listened_ms;
            if Self::journaled(&song) {
                Self::journal(&mut store, "play", &song.id, started_at, listened_ms);
            }
        }
        self.save(&store).await;
    }

    // what the recommendations need, read in one go so home builds its rows without holding the library
    pub async fn listening(&self) -> Listening {
        let store = self.data.read().await;
        let now = Self::now_ms();
        let song = |id: &str| store.songs.get(id).map(|s| s.item.clone());
        let plays = store
            .events
            .iter()
            .filter(|e| now - e.played_at <= 90 * DAY_MS)
            .filter_map(|e| Some((song(&e.song_id)?, e.played_at)))
            .collect();

        let mut liked: Vec<&LibrarySong> = store.songs.values().filter(|s| s.liked_at.is_some()).collect();
        liked.sort_by_key(|s| std::cmp::Reverse(s.liked_at));
        let liked = liked.into_iter().take(50).map(|s| s.item.clone()).collect();

        let skips = store.skips.iter().filter(|s| now - s.at <= 14 * DAY_MS).cloned().collect();

        let mut artists: HashMap<String, (String, usize)> = HashMap::new();
        for event in store.events.iter().filter(|e| now - e.played_at <= 30 * DAY_MS) {
            let Some(entry) = store.songs.get(&event.song_id) else { continue };
            for artist in &entry.item.artists {
                // only youtube channels have a page to grow rows from
                let Some(id) = artist.id.as_deref().filter(|id| id.starts_with("UC")) else { continue };
                artists.entry(id.to_string()).or_insert_with(|| (artist.name.clone(), 0)).1 += 1;
            }
        }
        // boost explicitly followed artists so recommendations stay anchored to who the listener chose
        for followed in &store.followed_artists {
            if !followed.id.starts_with("UC") {
                continue;
            }
            let bonus = if followed.is_pinned { 6 } else { 4 };
            let entry = artists
                .entry(followed.id.clone())
                .or_insert_with(|| (followed.name.clone(), 0));
            entry.1 += bonus;
        }
        let mut top_artists: Vec<(String, String, usize)> = artists.into_iter().map(|(id, (name, plays))| (id, name, plays)).collect();
        top_artists.sort_by(|a, b| b.2.cmp(&a.2));
        top_artists.truncate(14);

        Listening { plays, liked, skips, top_artists }
    }

    // the playlists made on this computer with their songs, for a device to keep a copy of
    pub async fn own_playlists(&self) -> Vec<(LocalPlaylist, Vec<SongItem>)> {
        let store = self.data.read().await;
        store
            .playlists
            .iter()
            .map(|p| (p.clone(), p.song_ids.iter().filter_map(|id| store.songs.get(id)).map(|s| s.item.clone()).filter(Self::journaled).collect()))
            .collect()
    }

    // minutes really listened on this computer, across every song
    pub async fn listened_minutes(&self) -> i64 {
        self.data.read().await.songs.values().map(|s| s.listened_ms).sum::<i64>() / 60_000
    }

    pub async fn is_liked(&self, id: &str) -> bool {
        self.data
            .read()
            .await
            .songs
            .get(id)
            .map(|s| s.liked_at.is_some())
            .unwrap_or(false)
    }

    pub async fn song(&self, id: &str) -> Option<SongItem> {
        self.data.read().await.songs.get(id).map(|s| s.item.clone())
    }

    // the changes a device hasn't heard yet, and the songs they talk about, oldest first
    pub async fn journal_since(&self, seq: u64) -> (Vec<JournalEntry>, Vec<(SongItem, Option<i64>)>, u64) {
        let store = self.data.read().await;
        let entries: Vec<JournalEntry> = store.journal.iter().filter(|e| e.seq > seq).cloned().collect();
        let mut seen = HashSet::new();
        let songs = entries
            .iter()
            .filter(|e| seen.insert(e.song_id.clone()))
            .filter_map(|e| store.songs.get(&e.song_id).map(|s| (s.item.clone(), s.liked_at)))
            .collect();
        (entries, songs, store.journal_seq)
    }

    // every like here, for a device synced for the first time so nothing liked before pairing is lost
    pub async fn all_liked(&self) -> Vec<(SongItem, i64)> {
        let store = self.data.read().await;
        store
            .songs
            .values()
            .filter(|s| Self::journaled(&s.item))
            .filter_map(|s| s.liked_at.map(|at| (s.item.clone(), at)))
            .collect()
    }

    pub async fn journal_head(&self) -> u64 {
        self.data.read().await.journal_seq
    }

    // entries every device already has can go
    pub async fn prune_journal(&self, delivered_to_all: u64) {
        let mut store = self.data.write().await;
        let before = store.journal.len();
        store.journal.retain(|e| e.seq > delivered_to_all);
        if store.journal.len() != before {
            self.save(&store).await;
        }
    }

    // folds in a paired device's library, its likes and plays count here, its playlists show read-only, and a like it took back is taken back here too
    pub async fn apply_remote(&self, device_id: &str, device_name: &str, remote: RemoteLibrary, last_sync_at: i64) -> usize {
        let mut store = self.data.write().await;
        let now = Self::now_ms();
        let mut referenced: HashSet<String> = HashSet::new();
        referenced.extend(remote.liked.iter().map(|(id, _)| id.clone()));
        for p in &remote.playlists {
            referenced.extend(p.song_ids.iter().cloned());
        }
        referenced.extend(remote.events.iter().map(|(id, _, _)| id.clone()));
        for id in &referenced {
            if let Some(song) = remote.songs.get(id) {
                Self::upsert_song(&mut store, song);
            }
        }

        let liked_there: HashSet<&str> = remote.liked.iter().map(|(id, _)| id.as_str()).collect();
        let mut changed = 0usize;
        for (id, at) in &remote.liked {
            if let Some(entry) = store.songs.get_mut(id) {
                if entry.liked_at.is_none() {
                    entry.liked_at = Some(if *at > 0 { *at } else { now });
                    changed += 1;
                }
            }
        }
        // only a like the device has already had a chance to hear about can have been taken back there
        if last_sync_at > 0 {
            for entry in store.songs.values_mut() {
                if let Some(at) = entry.liked_at {
                    if at < last_sync_at && remote.known.contains(&entry.id) && !liked_there.contains(entry.id.as_str()) {
                        entry.liked_at = None;
                        changed += 1;
                    }
                }
            }
        }

        let old_covers: Vec<String> = store
            .mirrored
            .iter()
            .filter(|p| p.device_id == device_id)
            .filter_map(|p| p.cover.clone())
            .collect();
        store.mirrored.retain(|p| p.device_id != device_id);
        let mdir = self.mirrored_covers_dir();
        let mut kept_covers: HashSet<String> = HashSet::new();
        for p in remote.playlists {
            let ids: Vec<String> = p.song_ids.into_iter().filter(|id| store.songs.contains_key(id)).collect();
            if ids.is_empty() {
                continue;
            }
            let cover = if let Some(bytes) = p.cover_bytes.filter(|b| !b.is_empty()) {
                let _ = fs::create_dir_all(&mdir);
                let safe_dev: String = device_id.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
                let safe_pid: String = p.id.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
                let ext = if bytes.starts_with(&[0x89, b'P', b'N', b'G']) { "png" } else if bytes.starts_with(b"RIFF") { "webp" } else { "jpg" };
                let dest = mdir.join(format!("{safe_dev}.{safe_pid}.{ext}"));
                if fs::write(&dest, &bytes).is_ok() {
                    let s = dest.to_string_lossy().into_owned();
                    kept_covers.insert(s.clone());
                    Some(s)
                } else {
                    p.cover
                }
            } else {
                if let Some(c) = &p.cover {
                    kept_covers.insert(c.clone());
                }
                p.cover
            };
            store.mirrored.push(MirroredPlaylist {
                id: format!("link:{}:{}", device_id, p.id),
                device_id: device_id.to_string(),
                device_name: device_name.to_string(),
                name: p.name,
                song_ids: ids,
                cover,
                description: p.description,
            });
        }
        for old in old_covers {
            if !kept_covers.contains(&old) && Path::new(&old).starts_with(&mdir) {
                let _ = fs::remove_file(&old);
            }
        }

        let mut have: HashSet<(String, i64)> = store.events.iter().map(|e| (e.song_id.clone(), e.played_at)).collect();
        let mut added = Vec::new();
        for (id, at, play_time) in remote.events {
            if store.songs.contains_key(&id) && have.insert((id.clone(), at)) {
                added.push(PlayEvent { song_id: id, played_at: at, play_time });
            }
        }
        for ev in &added {
            if let Some(entry) = store.songs.get_mut(&ev.song_id) {
                entry.play_count += 1;
                if entry.last_played_at.map(|t| t < ev.played_at).unwrap_or(true) {
                    entry.last_played_at = Some(ev.played_at);
                }
            }
        }
        changed += added.len();
        store.events.extend(added);
        store.events.sort_by_key(|e| e.played_at);
        if store.events.len() > MAX_EVENTS {
            let drop = store.events.len() - MAX_EVENTS;
            store.events.drain(..drop);
        }
        self.save(&store).await;
        changed
    }

    // a device pushed what happened on it, the songs it mentions, its plays, its likes and unlikes
    pub async fn apply_changes(&self, changes: IncomingChanges) {
        let mut store = self.data.write().await;
        let now = Self::now_ms();
        for song in &changes.songs {
            Self::upsert_song(&mut store, song);
        }
        for id in &changes.liked {
            if let Some(entry) = store.songs.get_mut(id) {
                if entry.liked_at.is_none() {
                    entry.liked_at = Some(now);
                }
            }
        }
        for id in &changes.unliked {
            if let Some(entry) = store.songs.get_mut(id) {
                entry.liked_at = None;
            }
        }
        let mut have: HashSet<(String, i64)> = store.events.iter().map(|e| (e.song_id.clone(), e.played_at)).collect();
        for (id, at, play_time) in changes.plays {
            if !store.songs.contains_key(&id) || !have.insert((id.clone(), at)) {
                continue;
            }
            if let Some(entry) = store.songs.get_mut(&id) {
                entry.play_count += 1;
                if entry.last_played_at.map(|t| t < at).unwrap_or(true) {
                    entry.last_played_at = Some(at);
                }
            }
            store.events.push(PlayEvent { song_id: id, played_at: at, play_time });
        }
        store.events.sort_by_key(|e| e.played_at);
        self.save(&store).await;
    }

    // this library for another computer running mochy, likes, playlists and the last months of plays
    pub async fn export(&self) -> serde_json::Value {
        let store = self.data.read().await;
        let since = Self::now_ms() - 120 * 86_400_000;
        let mut ids: HashSet<&str> = HashSet::new();
        let liked: Vec<serde_json::Value> = store
            .songs
            .values()
            .filter(|s| Self::journaled(&s.item))
            .filter_map(|s| s.liked_at.map(|at| (s, at)))
            .map(|(s, at)| {
                ids.insert(s.id.as_str());
                serde_json::json!({ "id": s.id, "at": at })
            })
            .collect();
        let playlists: Vec<serde_json::Value> = store
            .playlists
            .iter()
            .map(|p| {
                ids.extend(p.song_ids.iter().map(|s| s.as_str()));
                let mut obj = serde_json::json!({ "id": p.id, "name": p.name, "songIds": p.song_ids });
                if let Some(desc) = &p.description {
                    obj["description"] = serde_json::json!(desc);
                }
                if let Some(cover) = &p.cover {
                    if let Some(data_uri) = cover_as_data_uri(cover) {
                        obj["cover"] = serde_json::json!(data_uri);
                    } else {
                        obj["cover"] = serde_json::json!(cover);
                    }
                }
                obj
            })
            .collect();
        let events: Vec<serde_json::Value> = store
            .events
            .iter()
            .filter(|e| e.played_at >= since)
            .map(|e| {
                ids.insert(e.song_id.as_str());
                serde_json::json!({ "songId": e.song_id, "at": e.played_at, "playTime": e.play_time })
            })
            .collect();
        let songs: Vec<&SongItem> = ids
            .iter()
            .filter_map(|id| store.songs.get(*id))
            .map(|s| &s.item)
            .filter(|s| Self::journaled(s))
            .collect();
        serde_json::json!({ "songs": songs, "liked": liked, "playlists": playlists, "events": events })
    }

    pub async fn forget_device(&self, device_id: &str) {
        let mut store = self.data.write().await;
        let mdir = self.mirrored_covers_dir();
        for p in store.mirrored.iter().filter(|p| p.device_id == device_id) {
            if let Some(c) = &p.cover {
                if Path::new(c).starts_with(&mdir) {
                    let _ = fs::remove_file(c);
                }
            }
        }
        store.mirrored.retain(|p| p.device_id != device_id);
        let prefix = format!("link:{device_id}:");
        store.shown_mirrored.retain(|id| !id.starts_with(&prefix));
        self.save(&store).await;
    }

    // puts a device's playlist among the listener's own playlists, or takes it back out; true when it's now shown
    pub async fn toggle_in_my_playlists(&self, id: &str) -> bool {
        let mut store = self.data.write().await;
        let shown = if let Some(at) = store.shown_mirrored.iter().position(|s| s == id) {
            store.shown_mirrored.remove(at);
            false
        } else {
            store.shown_mirrored.push(id.to_string());
            true
        };
        self.save(&store).await;
        shown
    }

    // the id is picked before the playlist exists, so a generated cover previewed while it's being made looks the same once it's saved
    pub async fn create_playlist(&self, id: String, name: String, description: Option<String>, cover: Option<String>) -> LocalPlaylist {
        self.create_playlist_with_source(id, name, description, cover, None).await
    }

    pub async fn create_playlist_with_source(
        &self,
        id: String,
        name: String,
        description: Option<String>,
        cover: Option<String>,
        source: Option<PlaylistSource>,
    ) -> LocalPlaylist {
        let mut store = self.data.write().await;
        let playlist = LocalPlaylist {
            id,
            name,
            created_at: Self::now_ms(),
            song_ids: Vec::new(),
            is_pinned: true,
            cover,
            description,
            source,
            extra: HashMap::new(),
        };
        store.playlists.push(playlist.clone());
        self.save(&store).await;
        playlist
    }

    // persists inferred/store-matched platform sources for playlists created before the source field existed
    pub async fn backfill_playlist_sources(
        &self,
        spotify_ids: &HashSet<String>,
        apple_ids: &HashSet<String>,
        ytm_ids: &HashSet<String>,
    ) -> bool {
        let mut store = self.data.write().await;
        let mut changed = false;
        for p in &mut store.playlists {
            if p.source.is_some() {
                continue;
            }
            let inferred = if spotify_ids.contains(&p.id) {
                Some(PlaylistSource::Spotify)
            } else if apple_ids.contains(&p.id) {
                Some(PlaylistSource::AppleMusic)
            } else if ytm_ids.contains(&p.id) {
                Some(PlaylistSource::YoutubeMusic)
            } else {
                let by_meta = infer_playlist_source(p);
                (by_meta != PlaylistSource::Local).then_some(by_meta)
            };
            if let Some(src) = inferred {
                p.source = Some(src);
                changed = true;
            }
        }
        if changed {
            self.save(&store).await;
        }
        changed
    }

    // saves a generated style key or picked cover path, or clears it back to the songs'/original cover
    pub async fn set_playlist_cover(&self, id: &str, cover: Option<String>) -> bool {
        let next = cover.map(|c| c.trim().to_string()).filter(|c| !c.is_empty());
        let old = {
            let mut store = self.data.write().await;
            let prev = if let Some(p) = store.playlists.iter_mut().find(|p| p.id == id) {
                let prev = p.cover.clone();
                p.cover = next.clone();
                prev
            } else if let Some(c) = store.saved_collections.iter_mut().find(|c| c.id == id) {
                let prev = c.custom_cover.clone();
                c.custom_cover = next.clone();
                prev
            } else {
                return false;
            };
            self.save(&store).await;
            prev
        };
        if old != next {
            self.remove_managed_cover(old.as_deref());
        }
        true
    }

    pub async fn edit_playlist(&self, id: &str, name: String, description: Option<String>) {
        let mut store = self.data.write().await;
        if let Some(p) = store.playlists.iter_mut().find(|p| p.id == id) {
            p.name = name;
            p.description = description;
            self.save(&store).await;
        }
    }

    // a song dragged onto another's spot in one of your playlists, found by id since the page leaves out songs the library no longer has
    pub async fn move_in_playlist(&self, id: &str, song_id: &str, onto: &str) {
        let mut store = self.data.write().await;
        let Some(p) = store.playlists.iter_mut().find(|p| p.id == id) else { return };
        let (Some(from), Some(to)) = (p.song_ids.iter().position(|s| s == song_id), p.song_ids.iter().position(|s| s == onto)) else { return };
        if from == to {
            return;
        }
        let song = p.song_ids.remove(from);
        p.song_ids.insert(to, song);
        self.save(&store).await;
    }

    pub async fn move_in_liked(&self, song_id: &str, onto: &str) {
        let mut store = self.data.write().await;
        let mut order = ordered_liked_ids(&store);
        let (Some(from), Some(to)) = (order.iter().position(|s| s == song_id), order.iter().position(|s| s == onto)) else { return };
        if from == to {
            return;
        }
        let moved = order.remove(from);
        order.insert(to, moved);
        store.liked_order = order;
        self.save(&store).await;
    }

    // reorders a playlist within your own playlists, or a saved collection within saved collections
    pub async fn move_playlist(&self, playlist_id: &str, onto_id: &str) -> bool {
        if playlist_id == onto_id {
            return false;
        }
        let mut store = self.data.write().await;
        if let (Some(from), Some(to)) = (
            store.playlists.iter().position(|p| p.id == playlist_id),
            store.playlists.iter().position(|p| p.id == onto_id),
        ) {
            if from != to {
                let moved = store.playlists.remove(from);
                store.playlists.insert(to, moved);
                self.save(&store).await;
                return true;
            }
            return false;
        }
        if let (Some(from), Some(to)) = (
            store.saved_collections.iter().position(|c| c.id == playlist_id),
            store.saved_collections.iter().position(|c| c.id == onto_id),
        ) {
            if from != to {
                let moved = store.saved_collections.remove(from);
                store.saved_collections.insert(to, moved);
                self.save(&store).await;
                return true;
            }
        }
        false
    }

    pub async fn toggle_pin(&self, id: &str) {
        let mut store = self.data.write().await;
        if let Some(p) = store.playlists.iter_mut().find(|p| p.id == id) {
            p.is_pinned = !p.is_pinned;
            self.save(&store).await;
        } else if let Some(c) = store.saved_collections.iter_mut().find(|c| c.id == id) {
            c.is_pinned = !c.is_pinned;
            self.save(&store).await;
        }
    }

    pub async fn delete_playlist(&self, id: &str) {
        let old = {
            let mut store = self.data.write().await;
            let prev = store.playlists.iter().find(|p| p.id == id).and_then(|p| p.cover.clone());
            store.playlists.retain(|p| p.id != id);
            prune_playlist_from_folders(&mut store, id);
            self.save(&store).await;
            prev
        };
        self.remove_managed_cover(old.as_deref());
    }

    pub async fn create_folder(&self, id: String, name: String, initial_playlist_ids: Vec<String>) -> bool {
        let trimmed = name.trim();
        if id.trim().is_empty() || trimmed.is_empty() {
            return false;
        }
        let mut store = self.data.write().await;
        if store.playlist_folders.iter().any(|f| f.id == id) {
            return false;
        }
        let mut unique = Vec::new();
        for pid in initial_playlist_ids {
            if !unique.contains(&pid) {
                prune_playlist_from_folders(&mut store, &pid);
                unique.push(pid);
            }
        }
        store.playlist_folders.push(PlaylistFolder {
            id,
            name: trimmed.to_string(),
            playlist_ids: unique,
            collapsed: false,
        });
        self.save(&store).await;
        true
    }

    pub async fn rename_folder(&self, folder_id: &str, name: String) -> bool {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return false;
        }
        let mut store = self.data.write().await;
        let Some(f) = store.playlist_folders.iter_mut().find(|f| f.id == folder_id) else {
            return false;
        };
        if f.name == trimmed {
            return false;
        }
        f.name = trimmed.to_string();
        self.save(&store).await;
        true
    }

    // removes a folder and leaves all its playlists intact at root level
    pub async fn delete_folder(&self, folder_id: &str) -> bool {
        let mut store = self.data.write().await;
        let before = store.playlist_folders.len();
        store.playlist_folders.retain(|f| f.id != folder_id);
        if store.playlist_folders.len() == before {
            return false;
        }
        self.save(&store).await;
        true
    }

    pub async fn toggle_folder_collapsed(&self, folder_id: &str) -> bool {
        let mut store = self.data.write().await;
        let Some(f) = store.playlist_folders.iter_mut().find(|f| f.id == folder_id) else {
            return false;
        };
        f.collapsed = !f.collapsed;
        self.save(&store).await;
        true
    }

    pub async fn set_folder_collapsed(&self, folder_id: &str, collapsed: bool) -> bool {
        let mut store = self.data.write().await;
        let Some(f) = store.playlist_folders.iter_mut().find(|f| f.id == folder_id) else {
            return false;
        };
        if f.collapsed == collapsed {
            return false;
        }
        f.collapsed = collapsed;
        self.save(&store).await;
        true
    }

    // moves a playlist into a folder (expanding it) or back to root, inserting before or after onto_playlist_id
    // automatically drops any emptied folder when dragging the last playlist out
    pub async fn move_playlist_to_folder(
        &self,
        playlist_id: &str,
        folder_id: Option<&str>,
        onto_playlist_id: Option<&str>,
        after: bool,
    ) -> bool {
        if onto_playlist_id == Some(playlist_id) {
            return false;
        }
        let mut store = self.data.write().await;
        let orig_fid = store
            .playlist_folders
            .iter()
            .find(|f| f.playlist_ids.iter().any(|id| id == playlist_id))
            .map(|f| f.id.clone());

        if let Some(target_fid) = folder_id {
            if !store.playlist_folders.iter().any(|f| f.id == target_fid) {
                return false;
            }
            prune_playlist_from_folders(&mut store, playlist_id);
            if let Some(old_fid) = orig_fid.as_deref() {
                if old_fid != target_fid {
                    store.playlist_folders.retain(|f| f.id != old_fid || !f.playlist_ids.is_empty());
                }
            }
            let Some(folder) = store.playlist_folders.iter_mut().find(|f| f.id == target_fid) else {
                return false;
            };
            folder.collapsed = false;
            if let Some(pos) = onto_playlist_id.and_then(|onto| folder.playlist_ids.iter().position(|id| id == onto)) {
                let idx = if after { pos + 1 } else { pos };
                folder.playlist_ids.insert(idx, playlist_id.to_string());
            } else {
                folder.playlist_ids.push(playlist_id.to_string());
            }
            self.save(&store).await;
            return true;
        }

        let removed = prune_playlist_from_folders(&mut store, playlist_id);
        if let Some(old_fid) = orig_fid.as_deref() {
            store.playlist_folders.retain(|f| f.id != old_fid || !f.playlist_ids.is_empty());
        }
        let mut reordered = false;
        if let Some(onto) = onto_playlist_id {
            if let (Some(from), true) = (
                store.playlists.iter().position(|p| p.id == playlist_id),
                store.playlists.iter().any(|p| p.id == onto),
            ) {
                let moved = store.playlists.remove(from);
                if let Some(to) = store.playlists.iter().position(|p| p.id == onto) {
                    let idx = if after { to + 1 } else { to };
                    if idx != from {
                        reordered = true;
                    }
                    store.playlists.insert(idx, moved);
                } else {
                    store.playlists.insert(from, moved);
                }
            } else if let (Some(from), true) = (
                store.saved_collections.iter().position(|c| c.id == playlist_id),
                store.saved_collections.iter().any(|c| c.id == onto),
            ) {
                let moved = store.saved_collections.remove(from);
                if let Some(to) = store.saved_collections.iter().position(|c| c.id == onto) {
                    let idx = if after { to + 1 } else { to };
                    if idx != from {
                        reordered = true;
                    }
                    store.saved_collections.insert(idx, moved);
                } else {
                    store.saved_collections.insert(from, moved);
                }
            }
        }
        if removed || reordered {
            self.save(&store).await;
            return true;
        }
        false
    }

    // Discord-style: creates a new folder directly from two playlists dropped onto each other
    pub async fn group_playlists_into_folder(&self, id: String, name: String, first_id: String, second_id: String) -> bool {
        let trimmed = name.trim();
        if id.trim().is_empty() || trimmed.is_empty() || first_id == second_id {
            return false;
        }
        let mut store = self.data.write().await;
        if store.playlist_folders.iter().any(|f| f.id == id) {
            return false;
        }
        prune_playlist_from_folders(&mut store, &first_id);
        prune_playlist_from_folders(&mut store, &second_id);
        store.playlist_folders.retain(|f| !f.playlist_ids.is_empty());
        store.playlist_folders.push(PlaylistFolder {
            id,
            name: trimmed.to_string(),
            playlist_ids: vec![first_id, second_id],
            collapsed: false,
        });
        self.save(&store).await;
        true
    }

    pub async fn move_folder(&self, folder_id: &str, onto_folder_id: &str) -> bool {
        if folder_id == onto_folder_id {
            return false;
        }
        let mut store = self.data.write().await;
        let (Some(from), Some(to)) = (
            store.playlist_folders.iter().position(|f| f.id == folder_id),
            store.playlist_folders.iter().position(|f| f.id == onto_folder_id),
        ) else {
            return false;
        };
        if from == to {
            return false;
        }
        let moved = store.playlist_folders.remove(from);
        store.playlist_folders.insert(to, moved);
        self.save(&store).await;
        true
    }

    // songs into a playlist, a whole album or playlist at once, saved once instead of once per song, and songs already there are left where they are
    pub async fn add_all_to_playlist(&self, songs: Vec<SongItem>, playlist_id: &str) {
        let _ = self.add_all_to_playlist_returning_new(songs, playlist_id).await;
    }

    // same as add_all_to_playlist, returning only the song IDs newly appended so sync undo can revert them cleanly
    pub async fn add_all_to_playlist_returning_new(&self, songs: Vec<SongItem>, playlist_id: &str) -> Vec<String> {
        let mut store = self.data.write().await;
        for song in &songs {
            Self::upsert_song(&mut store, song);
        }
        let mut added = Vec::new();
        if let Some(p) = store.playlists.iter_mut().find(|p| p.id == playlist_id) {
            for song in songs {
                if !p.song_ids.contains(&song.id) {
                    p.song_ids.push(song.id.clone());
                    added.push(song.id);
                }
            }
        }
        self.save(&store).await;
        added
    }

    // adds songs to a playlist skipping duplicates by exact id or normalized title|primary_artist
    pub async fn add_all_to_playlist_report(&self, songs: Vec<SongItem>, playlist_id: &str) -> AddToPlaylistReport {
        let mut store = self.data.write().await;
        for song in &songs {
            Self::upsert_song(&mut store, song);
        }
        let mut existing_ids: HashSet<String> = HashSet::new();
        let mut existing_keys: HashSet<String> = HashSet::new();
        if let Some(p) = store.playlists.iter().find(|p| p.id == playlist_id) {
            for sid in &p.song_ids {
                existing_ids.insert(sid.clone());
                if let Some(entry) = store.songs.get(sid) {
                    if let Some(key) = song_dedupe_key(&entry.item) {
                        existing_keys.insert(key);
                    }
                }
            }
        } else {
            return AddToPlaylistReport::default();
        }
        let mut report = AddToPlaylistReport::default();
        let mut to_push = Vec::new();
        for song in songs {
            let key = song_dedupe_key(&song);
            let dup_id = !existing_ids.insert(song.id.clone());
            let dup_key = key.as_ref().is_some_and(|k| !existing_keys.insert(k.clone()));
            if dup_id || dup_key {
                report.skipped_duplicates += 1;
            } else {
                to_push.push(song.id);
                report.added += 1;
            }
        }
        if !to_push.is_empty() {
            if let Some(p) = store.playlists.iter_mut().find(|p| p.id == playlist_id) {
                p.song_ids.extend(to_push);
            }
            self.save(&store).await;
        }
        report
    }

    pub async fn diagnose_library(&self) -> LibraryDoctorReport {
        let store = self.data.read().await;
        inspect_library_health(&store)
    }

    pub async fn smart_playlist_songs(
        &self,
        kind: SmartPlaylistKind,
        offline_ids: &HashSet<String>,
        local_lossless: &[SongItem],
    ) -> Vec<SongItem> {
        let store = self.data.read().await;
        match kind {
            SmartPlaylistKind::RecentlyAdded => {
                let mut entries: Vec<&LibrarySong> = store
                    .songs
                    .values()
                    .filter(|s| s.liked_at.is_some())
                    .collect();
                entries.sort_by(|a, b| b.liked_at.cmp(&a.liked_at));
                entries.into_iter().take(100).map(|s| s.item.clone()).collect()
            }
            SmartPlaylistKind::TopThisMonth => {
                let since = Self::now_ms() - 30 * 86_400_000;
                let mut counts: HashMap<&str, usize> = HashMap::new();
                for ev in &store.events {
                    if ev.played_at >= since {
                        *counts.entry(ev.song_id.as_str()).or_insert(0) += 1;
                    }
                }
                let mut ranked: Vec<(&str, usize)> = counts.into_iter().collect();
                ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
                ranked
                    .into_iter()
                    .filter_map(|(id, _)| store.songs.get(id).map(|s| s.item.clone()))
                    .take(100)
                    .collect()
            }
            SmartPlaylistKind::NeverPlayed => {
                let mut entries: Vec<&LibrarySong> = store
                    .songs
                    .values()
                    .filter(|s| s.play_count == 0 && s.last_played_at.is_none())
                    .collect();
                entries.sort_by(|a, b| b.liked_at.cmp(&a.liked_at).then_with(|| a.item.title.cmp(&b.item.title)));
                entries.into_iter().take(100).map(|s| s.item.clone()).collect()
            }
            SmartPlaylistKind::LosslessLocal => local_lossless.to_vec(),
            SmartPlaylistKind::OfflineReady => {
                let mut entries: Vec<&LibrarySong> = store
                    .songs
                    .values()
                    .filter(|s| offline_ids.contains(&s.item.id))
                    .collect();
                entries.sort_by(|a, b| b.liked_at.cmp(&a.liked_at).then_with(|| b.last_played_at.cmp(&a.last_played_at)));
                entries.into_iter().map(|s| s.item.clone()).collect()
            }
        }
    }

    pub async fn repair_library(&self) -> LibraryDoctorReport {
        let mut store = self.data.write().await;
        let report = inspect_library_health(&store);
        if report.total_issues() == 0 {
            return report;
        }
        let mut changed = false;

        // drop dangling song references and duplicates inside each playlist
        {
            let s = &mut *store;
            let songs = &s.songs;
            for p in &mut s.playlists {
                let mut seen_ids: HashSet<String> = HashSet::new();
                let mut seen_keys: HashSet<String> = HashSet::new();
                let mut cleaned = Vec::with_capacity(p.song_ids.len());
                for sid in p.song_ids.drain(..) {
                    let Some(entry) = songs.get(&sid) else {
                        changed = true;
                        continue;
                    };
                    let key = song_dedupe_key(&entry.item);
                    if !seen_ids.insert(sid.clone()) || key.as_ref().is_some_and(|k| !seen_keys.insert(k.clone())) {
                        changed = true;
                        continue;
                    }
                    cleaned.push(sid);
                }
                p.song_ids = cleaned;
            }

            let liked_before = s.liked_order.len();
            s.liked_order.retain(|sid| songs.contains_key(sid));
            if s.liked_order.len() != liked_before {
                changed = true;
            }
        }

        let files_before = store.settings.local_files.len();
        store.settings.local_files.retain(|p| Path::new(p).exists());
        if store.settings.local_files.len() != files_before {
            changed = true;
        }

        let valid_playlists: HashSet<String> = store
            .playlists
            .iter()
            .map(|p| p.id.clone())
            .chain(store.saved_collections.iter().map(|c| c.id.clone()))
            .collect();
        let folders_before = store.playlist_folders.len();
        for folder in &mut store.playlist_folders {
            let before = folder.playlist_ids.len();
            folder.playlist_ids.retain(|id| valid_playlists.contains(id));
            if folder.playlist_ids.len() != before {
                changed = true;
            }
        }
        store.playlist_folders.retain(|f| !f.playlist_ids.is_empty());
        if store.playlist_folders.len() != folders_before {
            changed = true;
        }

        if changed {
            self.save(&store).await;
        }
        report
    }

    // reverts the most recent Spotify sync batch without touching pre-existing likes or user playlists
    pub async fn undo_spotify_sync(
        &self,
        liked_ids: &[String],
        created_playlist_ids: &[String],
        added_to_playlists: &[(String, Vec<String>)],
    ) -> usize {
        let (reverted, old_covers) = {
            let mut store = self.data.write().await;
            let now = Self::now_ms();
            let mut reverted = 0usize;
            for id in liked_ids {
                if let Some(entry) = store.songs.get_mut(id) {
                    if entry.liked_at.is_some() {
                        entry.liked_at = None;
                        reverted += 1;
                        if Self::journaled(&entry.item) {
                            Self::journal(&mut store, "unlike", id, now, 0);
                        }
                    }
                }
            }
            let created_set: HashSet<&str> = created_playlist_ids.iter().map(String::as_str).collect();
            let old_covers: Vec<Option<String>> = store
                .playlists
                .iter()
                .filter(|p| created_set.contains(p.id.as_str()))
                .map(|p| p.cover.clone())
                .collect();
            let before_pl = store.playlists.len();
            store.playlists.retain(|p| !created_set.contains(p.id.as_str()));
            reverted += before_pl.saturating_sub(store.playlists.len());

            for (pid, sids) in added_to_playlists {
                if let Some(p) = store.playlists.iter_mut().find(|p| p.id == *pid) {
                    let remove_set: HashSet<&str> = sids.iter().map(String::as_str).collect();
                    let before = p.song_ids.len();
                    p.song_ids.retain(|sid| !remove_set.contains(sid.as_str()));
                    reverted += before.saturating_sub(p.song_ids.len());
                }
            }
            if !store.liked_order.is_empty() {
                let mut order = std::mem::take(&mut store.liked_order);
                order.retain(|id| store.songs.get(id).is_some_and(|s| s.liked_at.is_some()));
                store.liked_order = order;
            }
            self.save(&store).await;
            (reverted, old_covers)
        };
        for cover in old_covers {
            self.remove_managed_cover(cover.as_deref());
        }
        reverted
    }

    pub async fn remove_from_playlist(&self, song_id: &str, playlist_id: &str) {
        let mut store = self.data.write().await;
        if let Some(p) = store.playlists.iter_mut().find(|p| p.id == playlist_id) {
            p.song_ids.retain(|id| id != song_id);
        }
        self.save(&store).await;
    }

    pub async fn clear_history(&self) {
        let mut store = self.data.write().await;
        store.events.clear();
        for song in store.songs.values_mut() {
            song.last_played_at = None;
            song.play_count = 0;
        }
        self.save(&store).await;
    }

    pub async fn save_session(&self, session: PlayerSession) {
        let mut store = self.data.write().await;
        store.session = Some(session);
        self.save(&store).await;
    }

    pub async fn get_session(&self) -> Option<PlayerSession> {
        self.data.read().await.session.clone()
    }

    pub async fn get_settings(&self) -> AppSettings {
        self.data.read().await.settings.clone()
    }

    pub async fn update_settings(&self, settings: AppSettings) -> AppSettings {
        let mut store = self.data.write().await;
        store.settings = settings.clone();
        self.save(&store).await;
        settings
    }

    pub fn store_size_bytes(&self) -> u64 {
        fs::metadata(&self.path).map(|m| m.len()).unwrap_or(0)
    }

    pub async fn export_json(&self) -> Result<String, String> {
        self.export_backup(crate::backup::BackupScope::all(), &[]).await
    }

    pub async fn import_json(&self, raw: &str) -> Result<LibrarySnapshot, String> {
        let scope = crate::backup::BackupScope {
            keep_machine_prefs: false,
            ..crate::backup::BackupScope::all()
        };
        let (snap, _) = self.import_backup(raw, scope, crate::backup::BackupMode::Replace).await?;
        Ok(snap)
    }

    pub async fn backup_summary(&self, modules_count: usize) -> crate::backup::BackupSummary {
        let store = self.data.read().await;
        let all_lyrics = crate::offline::load_all_lyrics(&self.data_dir());
        let mut custom_covers = 0usize;
        let mut cover_bytes = 0usize;
        for p in &store.playlists {
            if let Some(len) = p.cover.as_deref().and_then(local_cover_len) {
                custom_covers += 1;
                cover_bytes += len;
            }
        }
        for c in &store.saved_collections {
            if let Some(len) = c.custom_cover.as_deref().and_then(local_cover_len) {
                custom_covers += 1;
                cover_bytes += len;
            }
        }
        for e in store.song_edits.values() {
            if let Some(len) = e.cover.as_deref().and_then(local_cover_len) {
                custom_covers += 1;
                cover_bytes += len;
            }
        }
        let lyrics_bytes: usize = all_lyrics.values().map(|(raw, _)| raw.len()).sum();
        let base_bytes = serde_json::to_vec(&*store).map(|v| v.len()).unwrap_or(0);
        let b64_overhead = cover_bytes.saturating_mul(4) / 3;
        let mod_estimate = modules_count.saturating_mul(600);
        let mut summary = summarize_store(&store, all_lyrics.len(), modules_count, custom_covers, true);
        summary.estimated_bytes = base_bytes + lyrics_bytes + b64_overhead + mod_estimate + 512;
        summary
    }

    pub async fn export_backup(
        &self,
        scope: crate::backup::BackupScope,
        modules: &[crate::modules::Module],
    ) -> Result<String, String> {
        let store = self.data.read().await;
        let mut filtered = StoreData::default();
        let mut playlist_cover_data = serde_json::Map::new();
        let mut song_edit_cover_data = serde_json::Map::new();
        let mut imported_lyrics = serde_json::Map::new();

        if scope.library {
            filtered.playlists = store.playlists.clone();
            filtered.saved_collections = store.saved_collections.clone();
            filtered.playlist_folders = store.playlist_folders.clone();
            filtered.followed_artists = store.followed_artists.clone();
            filtered.liked_order = store.liked_order.clone();
            let mut keep_ids: HashSet<&str> = HashSet::new();
            for p in &store.playlists {
                for sid in &p.song_ids {
                    keep_ids.insert(sid.as_str());
                }
                if let Some(uri) = p.cover.as_deref().and_then(cover_as_data_uri) {
                    playlist_cover_data.insert(p.id.clone(), serde_json::Value::String(uri));
                }
            }
            for c in &store.saved_collections {
                if let Some(uri) = c.custom_cover.as_deref().and_then(cover_as_data_uri) {
                    playlist_cover_data.insert(c.id.clone(), serde_json::Value::String(uri));
                }
            }
            for (id, s) in &store.songs {
                if s.liked_at.is_some() || keep_ids.contains(id.as_str()) {
                    let mut copy = s.clone();
                    if !scope.history {
                        copy.play_count = 0;
                        copy.last_played_at = None;
                        copy.listened_ms = 0;
                    }
                    filtered.songs.insert(id.clone(), copy);
                }
            }
        }

        if scope.history {
            filtered.events = store.events.clone();
            filtered.skips = store.skips.clone();
            filtered.song_genres = store.song_genres.clone();
            let mut event_ids: HashSet<&str> = HashSet::new();
            for ev in &store.events {
                event_ids.insert(ev.song_id.as_str());
            }
            for (id, s) in &store.songs {
                if s.play_count > 0 || s.last_played_at.is_some() || s.listened_ms > 0 || event_ids.contains(id.as_str()) {
                    if let Some(existing) = filtered.songs.get_mut(id) {
                        existing.play_count = s.play_count;
                        existing.last_played_at = s.last_played_at;
                        existing.listened_ms = s.listened_ms;
                    } else {
                        let mut copy = s.clone();
                        if !scope.library {
                            copy.liked_at = None;
                        }
                        filtered.songs.insert(id.clone(), copy);
                    }
                }
            }
        }

        if scope.per_song {
            filtered.song_tunings = store.song_tunings.clone();
            filtered.song_edits = store.song_edits.clone();
            filtered.lyrics_offsets = store.lyrics_offsets.clone();
            filtered.ai_artists = store.ai_artists.clone();
            for (song_id, edit) in &store.song_edits {
                if let Some(uri) = edit.cover.as_deref().and_then(cover_as_data_uri) {
                    song_edit_cover_data.insert(song_id.clone(), serde_json::Value::String(uri));
                }
            }
            for (song_id, (raw, _)) in crate::offline::load_all_lyrics(&self.data_dir()) {
                imported_lyrics.insert(song_id, serde_json::Value::String(raw));
            }
        }

        if scope.settings {
            filtered.settings = crate::backup::sanitize_settings_for_export(&store.settings);
        }

        let custom_covers = playlist_cover_data.len() + song_edit_cover_data.len();
        let exported_modules = if scope.modules { modules.len() } else { 0 };
        let mut summary = summarize_store(
            &filtered,
            imported_lyrics.len(),
            exported_modules,
            custom_covers,
            scope.settings,
        );

        let mut value = serde_json::to_value(&filtered).map_err(|e| e.to_string())?;
        if let Some(obj) = value.as_object_mut() {
            if !scope.settings {
                obj.remove("settings");
            }
            if !playlist_cover_data.is_empty() {
                obj.insert("playlistCoverData".into(), serde_json::Value::Object(playlist_cover_data));
            }
            if !song_edit_cover_data.is_empty() {
                obj.insert("songEditCoverData".into(), serde_json::Value::Object(song_edit_cover_data));
            }
            if !imported_lyrics.is_empty() {
                obj.insert("importedLyrics".into(), serde_json::Value::Object(imported_lyrics));
            }
            if scope.modules && !modules.is_empty() {
                if let Ok(arr) = serde_json::to_value(modules) {
                    obj.insert("modules".into(), arr);
                }
            }
            obj.insert("backupFormat".into(), serde_json::Value::String(crate::backup::BACKUP_FORMAT_TAG.into()));
            obj.insert("schemaVersion".into(), serde_json::json!(crate::backup::BACKUP_SCHEMA_VERSION));
            obj.insert("appVersion".into(), serde_json::Value::String(env!("CARGO_PKG_VERSION").into()));
            obj.insert("exportedAt".into(), serde_json::json!(Self::now_ms()));
            if !store.settings.device_name.trim().is_empty() {
                obj.insert("deviceName".into(), serde_json::Value::String(store.settings.device_name.clone()));
            }
            if let Ok(inc) = serde_json::to_value(scope) {
                obj.insert("included".into(), inc);
            }
            let est = serde_json::to_vec(&*obj).map(|v| v.len()).unwrap_or(0);
            summary.estimated_bytes = est;
            if let Ok(sum_val) = serde_json::to_value(&summary) {
                obj.insert("summary".into(), sum_val);
            }
        }
        serde_json::to_string_pretty(&value).map_err(|e| e.to_string())
    }

    pub fn preview_backup(
        raw: &str,
        file_name: String,
        file_path: String,
    ) -> Result<crate::backup::BackupPreview, String> {
        let value: serde_json::Value =
            serde_json::from_str(raw).map_err(|e| format!("Invalid backup file: {e}"))?;
        let obj = value
            .as_object()
            .ok_or_else(|| "Invalid backup file: expected a JSON object.".to_string())?;
        const KNOWN_KEYS: &[&str] = &[
            "schemaVersion",
            "backupFormat",
            "songs",
            "playlists",
            "events",
            "settings",
            "savedCollections",
            "followedArtists",
            "songTunings",
            "songEdits",
            "lyricsOffsets",
            "importedLyrics",
            "modules",
        ];
        if !KNOWN_KEYS.iter().any(|k| obj.contains_key(*k)) {
            return Err("This JSON file does not look like a Natki backup.".into());
        }
        let schema_version = obj
            .get("schemaVersion")
            .and_then(|v| v.as_u64())
            .map(|v| v as u32)
            .unwrap_or(1);
        let app_version = obj
            .get("appVersion")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let exported_at = obj.get("exportedAt").and_then(|v| v.as_i64());
        let device_name = obj
            .get("deviceName")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let has_settings = obj.contains_key("settings");
        let imported_lyrics = obj
            .get("importedLyrics")
            .and_then(|v| v.as_object())
            .map_or(0, |m| m.len());
        let modules_count = obj
            .get("modules")
            .and_then(|v| v.as_array())
            .map_or(0, |a| a.len());
        let custom_covers = obj
            .get("playlistCoverData")
            .and_then(|v| v.as_object())
            .map_or(0, |m| m.len())
            + obj
                .get("songEditCoverData")
                .and_then(|v| v.as_object())
                .map_or(0, |m| m.len());

        let parsed: StoreData =
            serde_json::from_value(value.clone()).map_err(|e| format!("Invalid backup file: {e}"))?;
        let mut summary = summarize_store(&parsed, imported_lyrics, modules_count, custom_covers, has_settings);
        summary.estimated_bytes = raw.len();

        let mut available = summary.available_scope();
        if let Some(inc_val) = obj.get("included") {
            if let Ok(inc) = serde_json::from_value::<crate::backup::BackupScope>(inc_val.clone()) {
                available = available.intersect(&inc);
            }
        }
        Ok(crate::backup::BackupPreview {
            file_name,
            file_path,
            schema_version,
            app_version,
            exported_at,
            device_name,
            summary,
            available,
            raw_bytes: raw.len(),
        })
    }

    pub async fn import_backup(
        &self,
        raw: &str,
        scope: crate::backup::BackupScope,
        mode: crate::backup::BackupMode,
    ) -> Result<(LibrarySnapshot, crate::backup::BackupSummary), String> {
        let preview = Self::preview_backup(raw, String::new(), String::new())?;
        let mut parsed: StoreData =
            serde_json::from_str(raw).map_err(|e| format!("Invalid backup file: {e}"))?;

        // best-effort local safety snapshot before modifying any data
        if let Ok(snap_json) = self.export_backup(crate::backup::BackupScope::all(), &[]).await {
            let _ = crate::backup::write_auto_backup(&self.data_dir(), "pre-import", &snap_json);
        }

        let dir = self.data_dir();
        let covers_dir = self.covers_dir();

        if scope.library {
            if let Some(serde_json::Value::Object(map)) = parsed.extra.remove("playlistCoverData") {
                let _ = fs::create_dir_all(&covers_dir);
                for p in &mut parsed.playlists {
                    if let Some(dest) = restore_cover_entry(&covers_dir, "img", &p.id, map.get(&p.id)) {
                        p.cover = Some(dest);
                    }
                }
                for c in &mut parsed.saved_collections {
                    if let Some(dest) = restore_cover_entry(&covers_dir, "img", &c.id, map.get(&c.id)) {
                        c.custom_cover = Some(dest);
                    }
                }
            }
        }

        if scope.per_song {
            if let Some(serde_json::Value::Object(map)) = parsed.extra.remove("songEditCoverData") {
                let _ = fs::create_dir_all(&covers_dir);
                for (song_id, edit) in &mut parsed.song_edits {
                    if let Some(dest) = restore_cover_entry(&covers_dir, "song_edit", song_id, map.get(song_id)) {
                        edit.cover = Some(dest);
                    }
                }
            }
            if let Some(serde_json::Value::Object(lyrics_map)) = parsed.extra.remove("importedLyrics") {
                for (song_id, value) in lyrics_map {
                    if let Some(text) = value.as_str() {
                        let should_write = matches!(mode, crate::backup::BackupMode::Replace)
                            || crate::offline::load_lyrics(&dir, &song_id).is_none();
                        if should_write {
                            let _ = crate::offline::save_lyrics(&dir, &song_id, text);
                        }
                    }
                }
            }
        }

        {
            let mut store = self.data.write().await;

            if scope.library {
                let playlist_song_ids: HashSet<String> = parsed
                    .playlists
                    .iter()
                    .flat_map(|p| p.song_ids.iter().cloned())
                    .collect();
                match mode {
                    crate::backup::BackupMode::Replace => {
                        for s in store.songs.values_mut() {
                            s.liked_at = None;
                        }
                        for (id, inc) in &parsed.songs {
                            if inc.liked_at.is_some() || playlist_song_ids.contains(id) {
                                if let Some(existing) = store.songs.get_mut(id) {
                                    existing.item = inc.item.clone();
                                    existing.liked_at = inc.liked_at;
                                    if scope.history {
                                        existing.play_count = inc.play_count;
                                        existing.last_played_at = inc.last_played_at;
                                        existing.listened_ms = inc.listened_ms;
                                    }
                                } else {
                                    let mut copy = inc.clone();
                                    if !scope.history {
                                        copy.play_count = 0;
                                        copy.last_played_at = None;
                                        copy.listened_ms = 0;
                                    }
                                    store.songs.insert(id.clone(), copy);
                                }
                            }
                        }
                        store.playlists = parsed.playlists.clone();
                        store.saved_collections = parsed.saved_collections.clone();
                        store.playlist_folders = parsed.playlist_folders.clone();
                        store.followed_artists = parsed.followed_artists.clone();
                        store.liked_order = parsed.liked_order.clone();
                    }
                    crate::backup::BackupMode::Merge => {
                        for (id, inc) in &parsed.songs {
                            if inc.liked_at.is_some() || playlist_song_ids.contains(id) {
                                if let Some(existing) = store.songs.get_mut(id) {
                                    if existing.liked_at.is_none() {
                                        existing.liked_at = inc.liked_at;
                                    }
                                } else {
                                    let mut copy = inc.clone();
                                    if !scope.history {
                                        copy.play_count = 0;
                                        copy.last_played_at = None;
                                        copy.listened_ms = 0;
                                    }
                                    store.songs.insert(id.clone(), copy);
                                }
                            }
                        }
                        if !parsed.liked_order.is_empty() {
                            if store.liked_order.is_empty() {
                                store.liked_order = ordered_liked_ids(&store);
                            }
                            let mut seen: HashSet<String> = store.liked_order.iter().cloned().collect();
                            for id in &parsed.liked_order {
                                if seen.insert(id.clone()) {
                                    store.liked_order.push(id.clone());
                                }
                            }
                        }
                        for inc_pl in &parsed.playlists {
                            if let Some(existing) = store.playlists.iter_mut().find(|p| p.id == inc_pl.id) {
                                let mut seen: HashSet<String> = existing.song_ids.iter().cloned().collect();
                                for sid in &inc_pl.song_ids {
                                    if seen.insert(sid.clone()) {
                                        existing.song_ids.push(sid.clone());
                                    }
                                }
                                if existing.cover.is_none() && inc_pl.cover.is_some() {
                                    existing.cover = inc_pl.cover.clone();
                                }
                                if existing.description.is_none() && inc_pl.description.is_some() {
                                    existing.description = inc_pl.description.clone();
                                }
                            } else {
                                store.playlists.push(inc_pl.clone());
                            }
                        }
                        let mut seen_saved: HashSet<String> = store.saved_collections.iter().map(|c| c.id.clone()).collect();
                        for inc_col in &parsed.saved_collections {
                            if seen_saved.insert(inc_col.id.clone()) {
                                store.saved_collections.push(inc_col.clone());
                            }
                        }
                        let mut assigned_in_folders: HashSet<String> = store
                            .playlist_folders
                            .iter()
                            .flat_map(|f| f.playlist_ids.iter().cloned())
                            .collect();
                        for inc_folder in &parsed.playlist_folders {
                            let unassigned: Vec<String> = inc_folder
                                .playlist_ids
                                .iter()
                                .filter(|pid| assigned_in_folders.insert((*pid).clone()))
                                .cloned()
                                .collect();
                            if let Some(existing) = store.playlist_folders.iter_mut().find(|f| f.id == inc_folder.id) {
                                existing.playlist_ids.extend(unassigned);
                            } else if !unassigned.is_empty() || inc_folder.playlist_ids.is_empty() {
                                store.playlist_folders.push(PlaylistFolder {
                                    id: inc_folder.id.clone(),
                                    name: inc_folder.name.clone(),
                                    playlist_ids: unassigned,
                                    collapsed: inc_folder.collapsed,
                                });
                            }
                        }
                        let mut seen_artists: HashSet<String> = store.followed_artists.iter().map(|a| a.id.clone()).collect();
                        for inc_artist in &parsed.followed_artists {
                            if seen_artists.insert(inc_artist.id.clone()) {
                                store.followed_artists.push(inc_artist.clone());
                            }
                        }
                    }
                }
            }

            if scope.history {
                match mode {
                    crate::backup::BackupMode::Replace => {
                        if !scope.library {
                            for s in store.songs.values_mut() {
                                s.play_count = 0;
                                s.last_played_at = None;
                                s.listened_ms = 0;
                            }
                        }
                        for (id, inc) in &parsed.songs {
                            if inc.play_count > 0 || inc.last_played_at.is_some() || inc.listened_ms > 0 {
                                if let Some(existing) = store.songs.get_mut(id) {
                                    existing.play_count = inc.play_count;
                                    existing.last_played_at = inc.last_played_at;
                                    existing.listened_ms = inc.listened_ms;
                                } else {
                                    let mut copy = inc.clone();
                                    if !scope.library {
                                        copy.liked_at = None;
                                    }
                                    store.songs.insert(id.clone(), copy);
                                }
                            }
                        }
                        store.events = parsed.events.clone();
                        store.skips = parsed.skips.clone();
                        store.song_genres = parsed.song_genres.clone();
                    }
                    crate::backup::BackupMode::Merge => {
                        for (id, inc) in &parsed.songs {
                            if inc.play_count > 0 || inc.last_played_at.is_some() || inc.listened_ms > 0 {
                                if let Some(existing) = store.songs.get_mut(id) {
                                    existing.play_count = existing.play_count.max(inc.play_count);
                                    existing.last_played_at = existing.last_played_at.max(inc.last_played_at);
                                    existing.listened_ms = existing.listened_ms.max(inc.listened_ms);
                                } else {
                                    let mut copy = inc.clone();
                                    if !scope.library {
                                        copy.liked_at = None;
                                    }
                                    store.songs.insert(id.clone(), copy);
                                }
                            }
                        }
                        let mut seen_events: HashSet<(String, i64)> =
                            store.events.iter().map(|e| (e.song_id.clone(), e.played_at)).collect();
                        for ev in &parsed.events {
                            if seen_events.insert((ev.song_id.clone(), ev.played_at)) {
                                store.events.push(ev.clone());
                            }
                        }
                        store.events.sort_by_key(|e| e.played_at);
                        if store.events.len() > MAX_EVENTS {
                            let drop = store.events.len() - MAX_EVENTS;
                            store.events.drain(..drop);
                        }
                        let mut seen_skips: HashSet<(String, i64)> =
                            store.skips.iter().map(|s| (s.song_id.clone(), s.at)).collect();
                        for sk in &parsed.skips {
                            if seen_skips.insert((sk.song_id.clone(), sk.at)) {
                                store.skips.push(sk.clone());
                            }
                        }
                        store.skips.sort_by_key(|s| s.at);
                        if store.skips.len() > MAX_SKIPS {
                            let drop = store.skips.len() - MAX_SKIPS;
                            store.skips.drain(..drop);
                        }
                        for (k, v) in &parsed.song_genres {
                            store.song_genres.entry(k.clone()).or_insert_with(|| v.clone());
                        }
                    }
                }
            }

            if scope.per_song {
                match mode {
                    crate::backup::BackupMode::Replace => {
                        store.song_tunings = parsed.song_tunings;
                        store.song_edits = parsed.song_edits;
                        store.lyrics_offsets = parsed.lyrics_offsets;
                        store.ai_artists = parsed.ai_artists;
                    }
                    crate::backup::BackupMode::Merge => {
                        for (k, v) in parsed.song_tunings {
                            store.song_tunings.entry(k).or_insert(v);
                        }
                        for (k, v) in parsed.song_edits {
                            store.song_edits.entry(k).or_insert(v);
                        }
                        for (k, v) in parsed.lyrics_offsets {
                            store.lyrics_offsets.entry(k).or_insert(v);
                        }
                        for (k, v) in parsed.ai_artists {
                            store.ai_artists.entry(k).or_insert(v);
                        }
                    }
                }
            }

            if scope.settings && preview.summary.has_settings {
                let mut next = parsed.settings;
                if scope.keep_machine_prefs {
                    crate::backup::preserve_machine_prefs(&mut next, &store.settings);
                }
                store.settings = next;
            }

            self.save(&store).await;
        }
        Ok((self.snapshot().await, preview.summary))
    }

    pub async fn snapshot(&self) -> LibrarySnapshot {
        let store = self.data.read().await;
        let now = Self::now_ms();

        // liked songs, custom drag order when set, otherwise newest first
        let ordered_ids = ordered_liked_ids(&store);
        let liked_songs: Vec<SongItem> = ordered_ids
            .into_iter()
            .take(2000)
            .filter_map(|id| store.songs.get(&id).map(|s| s.item.clone()))
            .collect();
        let liked_ids: Vec<String> = liked_songs.iter().map(|s| s.id.clone()).collect();

        // recent songs, newest first
        let mut recent_entries: Vec<&LibrarySong> = store
            .songs
            .values()
            .filter(|s| s.last_played_at.is_some())
            .collect();
        recent_entries.sort_by(|a, b| b.last_played_at.cmp(&a.last_played_at));
        let recent_songs: Vec<SongItem> = recent_entries
            .into_iter()
            .take(300)
            .map(|s| s.item.clone())
            .collect();

        // playlists
        let playlists: Vec<PlaylistSummary> = store
            .playlists
            .iter()
            .map(|p| {
                let covers: Vec<String> = p
                    .song_ids
                    .iter()
                    .take(4)
                    .filter_map(|id| store.songs.get(id).map(|s| s.item.thumbnail.clone()))
                    .filter(|t| !t.is_empty())
                    .collect();
                PlaylistSummary {
                    id: p.id.clone(),
                    name: p.name.clone(),
                    created_at: p.created_at,
                    song_ids: p.song_ids.clone(),
                    is_pinned: p.is_pinned,
                    covers,
                    cover: p.cover.clone(),
                    description: p.description.clone(),
                    device_name: None,
                    device_id: None,
                    in_my_playlists: false,
                    source: infer_playlist_source(p),
                }
            })
            .collect();

        let device_playlists: Vec<PlaylistSummary> = store
            .mirrored
            .iter()
            .map(|p| PlaylistSummary {
                id: p.id.clone(),
                name: p.name.clone(),
                created_at: 0,
                song_ids: p.song_ids.clone(),
                is_pinned: false,
                covers: p
                    .song_ids
                    .iter()
                    .filter_map(|id| store.songs.get(id).map(|s| s.item.thumbnail.clone()))
                    .filter(|t| !t.is_empty())
                    .take(4)
                    .collect(),
                cover: p.cover.clone(),
                description: p.description.clone(),
                device_name: Some(p.device_name.clone()),
                device_id: Some(p.device_id.clone()),
                in_my_playlists: store.shown_mirrored.contains(&p.id),
                source: PlaylistSource::Device,
            })
            .collect();

        // on repeat is 3 or more plays in the last 14 days
        let since_14d = now - 14 * 86_400_000;
        let mut counts_14d: HashMap<&str, usize> = HashMap::new();
        for ev in &store.events {
            if ev.played_at >= since_14d {
                *counts_14d.entry(&ev.song_id).or_insert(0) += 1;
            }
        }
        let on_repeat = counts_14d
            .into_iter()
            .filter(|(_, c)| *c >= 3)
            .max_by_key(|(_, c)| *c)
            .and_then(|(id, _)| store.songs.get(id).map(|s| s.item.clone()));

        // forgotten favourites are songs played 3 or more times but not in the last 21 days
        let cutoff_21d = now - 21 * 86_400_000;
        let mut forgotten: Vec<&LibrarySong> = store
            .songs
            .values()
            .filter(|s| {
                s.play_count >= 3
                    && s.last_played_at
                        .map(|t| t < cutoff_21d)
                        .unwrap_or(false)
            })
            .collect();
        forgotten.sort_by(|a, b| b.play_count.cmp(&a.play_count));
        let forgotten_favorites: Vec<SongItem> = forgotten
            .into_iter()
            .take(5)
            .map(|s| s.item.clone())
            .collect();

        // the gacha pool, the 80 most recent and 80 liked songs with no repeats
        let mut seen = HashSet::new();
        let mut gacha_pool = Vec::new();
        for s in recent_songs.iter().take(80).chain(liked_songs.iter().take(80)) {
            if seen.insert(s.id.clone()) {
                gacha_pool.push(s.clone());
            }
        }

        // the month recap
        let local_now = Local::now();
        let start_of_month = Local
            .with_ymd_and_hms(local_now.year(), local_now.month(), 1, 0, 0, 0)
            .single()
            .map(|dt| dt.timestamp_millis())
            .unwrap_or(0);
        let month_names = [
            "JANUARY",
            "FEBRUARY",
            "MARCH",
            "APRIL",
            "MAY",
            "JUNE",
            "JULY",
            "AUGUST",
            "SEPTEMBER",
            "OCTOBER",
            "NOVEMBER",
            "DECEMBER",
        ];
        let month_idx = (local_now.month0() as usize).min(11);
        let month_label = format!("{} {}", month_names[month_idx], local_now.year());

        let mut month_counts: HashMap<String, usize> = HashMap::new();
        let mut total_plays = 0usize;
        // what was really heard where some device said, the song's length where nobody did
        let mut total_ms = 0i64;
        for ev in &store.events {
            if ev.played_at >= start_of_month {
                *month_counts.entry(ev.song_id.clone()).or_insert(0) += 1;
                total_plays += 1;
                total_ms += if ev.play_time > 0 {
                    ev.play_time
                } else {
                    store.songs.get(&ev.song_id).and_then(|s| s.item.duration).unwrap_or(200).max(0) * 1000
                };
            }
        }

        let mut top_songs: Vec<TopSongEntry> = month_counts
            .iter()
            .filter_map(|(id, &plays)| {
                store.songs.get(id).map(|s| TopSongEntry {
                    song: s.item.clone(),
                    plays,
                })
            })
            .collect();
        top_songs.sort_by(|a, b| b.plays.cmp(&a.plays));

        let mut artist_plays: HashMap<String, (Option<String>, usize, Option<String>, usize)> = HashMap::new();
        for (id, &plays) in &month_counts {
            if let Some(s) = store.songs.get(id) {
                let thumb = (!s.item.thumbnail.is_empty()).then(|| s.item.thumbnail.clone());
                for artist in s.item.artists.iter().take(2) {
                    let entry = artist_plays
                        .entry(artist.name.clone())
                        .or_insert((artist.id.clone(), 0, None, 0));
                    if entry.0.is_none() && artist.id.is_some() {
                        entry.0 = artist.id.clone();
                    }
                    entry.1 += plays;
                    if plays >= entry.3 && thumb.is_some() {
                        entry.2 = thumb.clone();
                        entry.3 = plays;
                    }
                }
            }
        }

        let mut top_artists: Vec<TopArtistEntry> = artist_plays
            .into_iter()
            .map(|(name, (id, plays, cover, _))| TopArtistEntry { name, id, plays, cover })
            .collect();
        top_artists.sort_by(|a, b| b.plays.cmp(&a.plays));
        top_songs.truncate(20);
        top_artists.truncate(10);

        let recap = MonthRecap {
            month_label,
            plays: total_plays,
            minutes: (total_ms / 60_000) as usize,
            top_songs,
            top_artists,
        };
        let insights = compute_insights(&store, Self::now_ms());

        let mut saved_collections = store.saved_collections.clone();
        saved_collections.sort_by(|a, b| b.saved_at.cmp(&a.saved_at));

        let mut followed_artists = store.followed_artists.clone();
        followed_artists.sort_by(|a, b| {
            b.is_pinned
                .cmp(&a.is_pinned)
                .then_with(|| b.has_unseen_release.cmp(&a.has_unseen_release))
                .then_with(|| b.followed_at.cmp(&a.followed_at))
        });

        LibrarySnapshot {
            liked_ids,
            liked_songs,
            recent_songs,
            playlists,
            on_repeat,
            forgotten_favorites,
            gacha_pool,
            recap,
            device_playlists,
            lyrics_offsets: store.lyrics_offsets.clone(),
            song_tunings: store.song_tunings.clone(),
            song_edits: store.song_edits.clone(),
            ai_artists: store.ai_artists.clone(),
            saved_collections,
            playlist_folders: store.playlist_folders.clone(),
            followed_artists,
            insights,
        }
    }

    // follows or unfollows an artist locally; returns true when now followed
    pub async fn toggle_follow_artist(
        &self,
        id: String,
        name: String,
        thumbnail: Option<String>,
        subscribers: Option<String>,
    ) -> bool {
        let id = id.trim().to_string();
        if id.is_empty() {
            return false;
        }
        let name = name.trim().to_string();
        let thumbnail = thumbnail.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        let subscribers = subscribers.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        let mut store = self.data.write().await;
        if let Some(pos) = store.followed_artists.iter().position(|a| a.id == id) {
            store.followed_artists.remove(pos);
            self.save(&store).await;
            false
        } else {
            store.followed_artists.push(FollowedArtist {
                id,
                name,
                thumbnail,
                subscribers,
                is_pinned: false,
                followed_at: Self::now_ms(),
                latest_release: None,
                last_checked_at: None,
                has_unseen_release: false,
            });
            self.save(&store).await;
            true
        }
    }

    pub async fn toggle_pin_artist(&self, id: &str) -> Option<bool> {
        let mut store = self.data.write().await;
        let artist = store.followed_artists.iter_mut().find(|a| a.id == id)?;
        artist.is_pinned = !artist.is_pinned;
        let pinned = artist.is_pinned;
        self.save(&store).await;
        Some(pinned)
    }

    // refreshes cached metadata on an already-followed artist without redundant disk writes
    pub async fn update_followed_artist_meta(
        &self,
        id: &str,
        name: Option<String>,
        thumbnail: Option<String>,
        subscribers: Option<String>,
    ) -> bool {
        let mut store = self.data.write().await;
        let Some(artist) = store.followed_artists.iter_mut().find(|a| a.id == id) else {
            return false;
        };
        let mut changed = false;
        if let Some(n) = name.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
            if artist.name != n {
                artist.name = n;
                changed = true;
            }
        }
        if let Some(t) = thumbnail.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
            if artist.thumbnail.as_deref() != Some(t.as_str()) {
                artist.thumbnail = Some(t);
                changed = true;
            }
        }
        if let Some(sub) = subscribers.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
            if artist.subscribers.as_deref() != Some(sub.as_str()) {
                artist.subscribers = Some(sub);
                changed = true;
            }
        }
        if changed {
            self.save(&store).await;
        }
        changed
    }

    // follows multiple artists in one atomic write, deduplicating by trimmed id
    pub async fn follow_artists_batch(
        &self,
        artists: Vec<(String, String, Option<String>, Option<String>)>,
    ) -> usize {
        if artists.is_empty() {
            return 0;
        }
        let now = Self::now_ms();
        let mut store = self.data.write().await;
        let mut seen: HashSet<String> = store.followed_artists.iter().map(|a| a.id.clone()).collect();
        let mut added = 0usize;
        for (raw_id, raw_name, raw_thumb, raw_subs) in artists {
            let id = raw_id.trim().to_string();
            let name = raw_name.trim().to_string();
            if id.is_empty() || name.is_empty() || !seen.insert(id.clone()) {
                continue;
            }
            let thumbnail = raw_thumb.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
            let subscribers = raw_subs.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
            store.followed_artists.push(FollowedArtist {
                id,
                name,
                thumbnail,
                subscribers,
                is_pinned: false,
                followed_at: now,
                latest_release: None,
                last_checked_at: None,
                has_unseen_release: false,
            });
            added += 1;
        }
        if added > 0 {
            self.save(&store).await;
        }
        added
    }

    // returns followed YouTube channel artists due for a Release Radar check (pinned first, oldest checked first)
    pub async fn due_release_check_artists(&self, min_interval_ms: i64, max_batch: usize) -> Vec<FollowedArtist> {
        let now = Self::now_ms();
        let store = self.data.read().await;
        let mut due: Vec<FollowedArtist> = store
            .followed_artists
            .iter()
            .filter(|a| {
                a.id.starts_with("UC")
                    && (min_interval_ms <= 0
                        || a.last_checked_at.is_none_or(|ts| now.saturating_sub(ts) >= min_interval_ms))
            })
            .cloned()
            .collect();
        due.sort_by(|a, b| {
            b.is_pinned
                .cmp(&a.is_pinned)
                .then_with(|| a.last_checked_at.unwrap_or(0).cmp(&b.last_checked_at.unwrap_or(0)))
        });
        due.truncate(max_batch);
        due
    }

    // records a release check result; first discovery sets a quiet baseline (has_unseen_release = false)
    pub async fn record_artist_release(
        &self,
        artist_id: &str,
        release: Option<ArtistRelease>,
        mark_seen: bool,
    ) -> (bool, bool) {
        let now = Self::now_ms();
        let mut store = self.data.write().await;
        let Some(artist) = store.followed_artists.iter_mut().find(|a| a.id == artist_id) else {
            return (false, false);
        };
        artist.last_checked_at = Some(now);
        let changed = true;
        let mut newly_unseen = false;
        match release {
            Some(rel) => match artist.latest_release.as_mut() {
                None => {
                    artist.latest_release = Some(rel);
                    artist.has_unseen_release = false;
                }
                Some(existing) if existing.browse_id != rel.browse_id => {
                    artist.latest_release = Some(rel);
                    artist.has_unseen_release = !mark_seen;
                    newly_unseen = !mark_seen;
                }
                Some(existing) => {
                    if existing.cover.is_none() && rel.cover.is_some() {
                        existing.cover = rel.cover;
                    }
                    if existing.year.is_none() && rel.year.is_some() {
                        existing.year = rel.year;
                    }
                    if existing.playlist_id.is_none() && rel.playlist_id.is_some() {
                        existing.playlist_id = rel.playlist_id;
                    }
                    if mark_seen && artist.has_unseen_release {
                        artist.has_unseen_release = false;
                    }
                }
            },
            None => {
                if mark_seen && artist.has_unseen_release {
                    artist.has_unseen_release = false;
                }
            }
        }
        if changed {
            self.save(&store).await;
        }
        (changed, newly_unseen)
    }

    pub async fn mark_artist_release_seen(&self, artist_id: &str) -> bool {
        let mut store = self.data.write().await;
        let Some(artist) = store.followed_artists.iter_mut().find(|a| a.id == artist_id) else {
            return false;
        };
        if !artist.has_unseen_release {
            return false;
        }
        artist.has_unseen_release = false;
        self.save(&store).await;
        true
    }

    pub async fn mark_all_releases_seen(&self) -> bool {
        let mut store = self.data.write().await;
        let mut changed = false;
        for artist in &mut store.followed_artists {
            if artist.has_unseen_release {
                artist.has_unseen_release = false;
                changed = true;
            }
        }
        if changed {
            self.save(&store).await;
        }
        changed
    }

    // bookmarks or unbookmarks an external playlist or album; returns true when saved
    pub async fn toggle_saved_collection(
        &self,
        id: String,
        kind: SavedCollectionKind,
        title: String,
        subtitle: Option<String>,
        cover: Option<String>,
    ) -> bool {
        let removed_cover = {
            let mut store = self.data.write().await;
            if let Some(pos) = store.saved_collections.iter().position(|c| c.kind == kind && c.id == id) {
                let removed = store.saved_collections.remove(pos);
                prune_playlist_from_folders(&mut store, &id);
                self.save(&store).await;
                removed.custom_cover
            } else if kind == SavedCollectionKind::Playlist && store.playlists.iter().any(|p| p.id == id) {
                return false;
            } else {
                store.saved_collections.push(SavedCollection {
                    id,
                    kind,
                    title,
                    subtitle: subtitle.filter(|s| !s.trim().is_empty()),
                    cover: cover.filter(|s| !s.trim().is_empty()),
                    is_pinned: false,
                    custom_cover: None,
                    saved_at: Self::now_ms(),
                });
                self.save(&store).await;
                return true;
            }
        };
        self.remove_managed_cover(removed_cover.as_deref());
        false
    }

    pub async fn remove_saved_collection(&self, kind: SavedCollectionKind, id: &str) -> bool {
        let removed_cover = {
            let mut store = self.data.write().await;
            let Some(pos) = store.saved_collections.iter().position(|c| c.kind == kind && c.id == id) else {
                return false;
            };
            let removed = store.saved_collections.remove(pos);
            prune_playlist_from_folders(&mut store, id);
            self.save(&store).await;
            removed.custom_cover
        };
        self.remove_managed_cover(removed_cover.as_deref());
        true
    }

    pub async fn saved_custom_cover(&self, kind: SavedCollectionKind, id: &str) -> Option<String> {
        let store = self.data.read().await;
        store
            .saved_collections
            .iter()
            .find(|c| c.kind == kind && c.id == id)
            .and_then(|c| c.custom_cover.clone())
    }

    // saves or clears a per-song lyrics timing offset in milliseconds
    pub async fn set_lyrics_offset(&self, song_id: &str, offset_ms: i32) {
        let clamped = offset_ms.clamp(-15_000, 15_000);
        let mut store = self.data.write().await;
        if clamped == 0 {
            store.lyrics_offsets.remove(song_id);
        } else {
            store.lyrics_offsets.insert(song_id.to_string(), clamped);
        }
        self.save(&store).await;
    }

    // saves or clears per-song speed, pitch, and EQ preset tuning
    pub async fn set_song_tuning(&self, song_id: &str, tuning: Option<SongTuning>) {
        let mut store = self.data.write().await;
        match tuning.map(SongTuning::clamped) {
            Some(t) if !t.is_default() => {
                store.song_tunings.insert(song_id.to_string(), t);
            }
            _ => {
                store.song_tunings.remove(song_id);
            }
        }
        self.save(&store).await;
    }

    // saves or clears manual per-song metadata/cover/video overrides
    pub async fn set_song_edit(&self, song_id: &str, edit: Option<SongEdit>) {
        let mut store = self.data.write().await;
        match edit.map(SongEdit::normalized) {
            Some(e) if !e.is_empty() => {
                store.song_edits.insert(song_id.to_string(), e);
            }
            _ => {
                store.song_edits.remove(song_id);
            }
        }
        self.save(&store).await;
    }

    // marks one or more artists as AI-generated; returns how many new keys were added
    pub async fn mark_ai_artists(&self, entries: Vec<(String, String)>) -> usize {
        let mut store = self.data.write().await;
        let mut added = 0usize;
        for (key, name) in entries {
            let k = key.trim().to_string();
            let n = name.trim().to_string();
            if !k.is_empty() && !n.is_empty() && !store.ai_artists.contains_key(&k) {
                store.ai_artists.insert(k, n);
                added += 1;
            }
        }
        if added > 0 {
            self.save(&store).await;
        }
        added
    }

    pub async fn unmark_ai_artist(&self, key: &str) {
        let mut store = self.data.write().await;
        if store.ai_artists.remove(key).is_some() {
            self.save(&store).await;
        }
    }

    // stores real genre tags (from local files or SongAbout metadata); saves only when values change
    pub async fn record_song_genres(&self, pairs: Vec<(String, String)>) {
        if pairs.is_empty() {
            return;
        }
        let mut store = self.data.write().await;
        let mut changed = false;
        for (song_id, genre) in pairs {
            let g = genre.trim();
            if song_id.is_empty() || g.is_empty() {
                continue;
            }
            if store.song_genres.get(&song_id).map(String::as_str) != Some(g) {
                store.song_genres.insert(song_id, g.to_string());
                changed = true;
            }
        }
        if changed {
            self.save(&store).await;
        }
    }

    pub async fn songs_by_ids(&self, ids: &[String]) -> Vec<SongItem> {
        let store = self.data.read().await;
        ids.iter()
            .filter_map(|id| store.songs.get(id).map(|s| s.item.clone()))
            .collect()
    }

    // resolves a local or mirrored playlist to its title, cover choice, and songs for the collection page
    // a playlist's name, cover, description and songs, for its page
    pub async fn playlist_songs(&self, id: &str) -> Option<(String, Option<String>, Option<String>, Vec<SongItem>)> {
        let store = self.data.read().await;
        if let Some(p) = store.playlists.iter().find(|p| p.id == id) {
            let songs = p
                .song_ids
                .iter()
                .filter_map(|sid| store.songs.get(sid).map(|s| s.item.clone()))
                .collect();
            return Some((p.name.clone(), p.cover.clone(), p.description.clone(), songs));
        }
        if let Some(p) = store.mirrored.iter().find(|p| p.id == id) {
            let songs = p
                .song_ids
                .iter()
                .filter_map(|sid| store.songs.get(sid).map(|s| s.item.clone()))
                .collect();
            return Some((p.name.clone(), p.cover.clone(), p.description.clone(), songs));
        }
        None
    }

    // collects all unique online downloadable songs across liked songs and playlists (local and linked tracks skipped)
    pub async fn all_library_songs(&self) -> Vec<SongItem> {
        let store = self.data.read().await;
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        let mut push_unique = |song: &SongItem| {
            if !song.id.is_empty() && song.source.is_none() && seen.insert(song.id.clone()) {
                out.push(song.clone());
            }
        };

        let mut liked: Vec<&LibrarySong> = store.songs.values().filter(|s| s.liked_at.is_some()).collect();
        liked.sort_by(|a, b| b.liked_at.cmp(&a.liked_at));
        for entry in liked {
            push_unique(&entry.item);
        }
        for sid in store
            .playlists
            .iter()
            .flat_map(|p| p.song_ids.iter())
            .chain(store.mirrored.iter().flat_map(|p| p.song_ids.iter()))
        {
            if let Some(entry) = store.songs.get(sid) {
                push_unique(&entry.item);
            }
        }
        out
    }
}

const DAY_MS: i64 = 86_400_000;
const MAX_EVENTS: usize = 50_000;
const MAX_SYNC_COVER_BYTES: usize = 512 * 1024;

fn local_cover_len(cover: &str) -> Option<usize> {
    let path = Path::new(cover);
    if !path.is_absolute() || !path.is_file() {
        return None;
    }
    let len = fs::metadata(path).ok()?.len() as usize;
    (len > 0 && len <= MAX_SYNC_COVER_BYTES).then_some(len)
}

fn restore_cover_entry(
    covers_dir: &Path,
    prefix: &str,
    key: &str,
    uri_val: Option<&serde_json::Value>,
) -> Option<String> {
    let uri = uri_val.and_then(|v| v.as_str())?;
    let (bytes, ext) = decode_data_uri(uri)?;
    let safe: String = key.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    let dest = covers_dir.join(format!("{prefix}.{safe}.restored.{ext}"));
    fs::write(&dest, &bytes).ok()?;
    Some(dest.to_string_lossy().into_owned())
}

fn summarize_store(
    store: &StoreData,
    imported_lyrics: usize,
    modules: usize,
    custom_covers: usize,
    has_settings: bool,
) -> crate::backup::BackupSummary {
    let liked_songs = store.songs.values().filter(|s| s.liked_at.is_some()).count();
    let event_ms: i64 = store.events.iter().map(|e| e.play_time.max(0)).sum();
    let song_ms: i64 = store.songs.values().map(|s| s.listened_ms.max(0)).sum();
    let listened_ms = if event_ms > 0 { event_ms } else { song_ms };
    crate::backup::BackupSummary {
        liked_songs,
        playlists: store.playlists.len(),
        saved_collections: store.saved_collections.len(),
        playlist_folders: store.playlist_folders.len(),
        followed_artists: store.followed_artists.len(),
        play_events: store.events.len(),
        listening_minutes: (listened_ms / 60_000) as usize,
        song_tunings: store.song_tunings.len(),
        song_edits: store.song_edits.len(),
        lyrics_offsets: store.lyrics_offsets.len(),
        imported_lyrics,
        ai_artists: store.ai_artists.len(),
        modules,
        has_settings,
        custom_covers,
        estimated_bytes: 0,
    }
}

// encodes a local playlist cover file as a data URI for portable sync and backups
pub fn cover_as_data_uri(cover: &str) -> Option<String> {
    use base64::Engine;
    let path = Path::new(cover);
    if !path.is_absolute() || !path.is_file() {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    if bytes.is_empty() || bytes.len() > MAX_SYNC_COVER_BYTES {
        return None;
    }
    let mime = match path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
        Some("png") => "image/png",
        Some("webp") => "image/webp",
        _ => "image/jpeg",
    };
    let encoded = base64::engine::general_purpose::STANDARD.encode(&bytes);
    Some(format!("data:{mime};base64,{encoded}"))
}

// decodes a base64 data URI back into image bytes and extension
pub fn decode_data_uri(uri: &str) -> Option<(Vec<u8>, &'static str)> {
    use base64::Engine;
    let rest = uri.strip_prefix("data:")?;
    let (meta, body) = rest.split_once(";base64,")?;
    let ext = match meta {
        "image/png" => "png",
        "image/webp" => "webp",
        _ => "jpg",
    };
    let bytes = base64::engine::general_purpose::STANDARD.decode(body.trim()).ok()?;
    (!bytes.is_empty() && bytes.len() <= 2 * 1024 * 1024).then_some((bytes, ext))
}

// a fresh id for a playlist about to be made
pub fn new_playlist_id() -> String {
    Uuid::new_v4().to_string()
}

// the newest skips kept across launches, the same as the phone
const MAX_SKIPS: usize = 200;

// a song left in its first 30 seconds and before its halfway point, not counting one never heard or a short intro (ListeningSignals.onTrackLeft)
fn is_skip(song: &SongItem, listened_ms: i64) -> bool {
    let duration_ms = song.duration.unwrap_or(0) * 1000;
    if listened_ms < 300 || (1..40_000).contains(&duration_ms) {
        return false;
    }
    listened_ms < 30_000 && (duration_ms <= 0 || listened_ms < duration_ms / 2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_early_leave_counts_as_a_skip() {
        let song = |secs: i64| SongItem {
            id: "s".into(),
            title: "Song".into(),
            artists: vec![],
            album: None,
            duration: Some(secs),
            thumbnail: String::new(),
            explicit: false,
            music_video_type: None,
            source: None,
        };
        assert!(is_skip(&song(200), 8_000));
        assert!(!is_skip(&song(200), 100));
        assert!(!is_skip(&song(200), 45_000));
        assert!(!is_skip(&song(30), 8_000));
        assert!(!is_skip(&song(50), 28_000));
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mochy-lib-test-{tag}-{}", Uuid::new_v4()));
        let _ = fs::create_dir_all(&dir);
        dir
    }

    #[tokio::test]
    async fn a_device_playlist_stays_in_my_playlists_across_syncs() {
        let dir = temp_dir("shown-mirrored");
        let path = dir.join("Library.json");
        let lib = Library::open(path.clone());
        let song = SongItem {
            id: "s1".into(),
            title: "Song".into(),
            artists: vec![],
            album: None,
            duration: Some(180),
            thumbnail: String::new(),
            explicit: false,
            music_video_type: None,
            source: None,
        };
        let remote = || RemoteLibrary {
            songs: HashMap::from([("s1".to_string(), song.clone())]),
            playlists: vec![RemotePlaylist { id: "gym".into(), name: "Gym".into(), song_ids: vec!["s1".into()], cover: None, description: None, cover_bytes: None }],
            ..RemoteLibrary::default()
        };
        lib.apply_remote("phone", "Pixel", remote(), 0).await;
        let id = "link:phone:gym";
        assert!(!lib.snapshot().await.device_playlists[0].in_my_playlists);

        assert!(lib.toggle_in_my_playlists(id).await);
        lib.apply_remote("phone", "Pixel", remote(), 1).await;
        assert!(lib.snapshot().await.device_playlists[0].in_my_playlists, "a sync replaces the mirrors but keeps the choice");
        assert!(Library::open(path.clone()).snapshot().await.device_playlists[0].in_my_playlists, "the choice is saved");

        assert!(!lib.toggle_in_my_playlists(id).await);
        assert!(!lib.snapshot().await.device_playlists[0].in_my_playlists);

        lib.toggle_in_my_playlists(id).await;
        lib.forget_device("phone").await;
        lib.apply_remote("phone", "Pixel", remote(), 2).await;
        assert!(!lib.snapshot().await.device_playlists[0].in_my_playlists, "unpairing clears the device's choices");
        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn old_library_without_cover_loads_and_preserves_unknown_fields() {
        let dir = temp_dir("compat");
        let path = dir.join("Library.json");
        let legacy = serde_json::json!({
            "playlists": [{
                "id": "p1",
                "name": "Late night",
                "createdAt": 100,
                "songIds": [],
                "isPinned": true,
                "futureTag": "keep-me"
            }],
            "futureTopLevel": 42
        });
        fs::write(&path, serde_json::to_string_pretty(&legacy).unwrap()).unwrap();

        let lib = Library::open(path.clone());
        let snap = lib.snapshot().await;
        assert_eq!(snap.playlists.len(), 1);
        assert_eq!(snap.playlists[0].cover, None);

        assert!(lib.set_playlist_cover("p1", Some("bl".into())).await);
        let reloaded = Library::open(path.clone());
        let snap2 = reloaded.snapshot().await;
        assert_eq!(snap2.playlists[0].cover.as_deref(), Some("bl"));

        let saved: serde_json::Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(saved["futureTopLevel"], 42);
        assert_eq!(saved["playlists"][0]["futureTag"], "keep-me");
        assert_eq!(saved["playlists"][0]["cover"], "bl");

        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn clearing_or_replacing_cover_cleans_up_managed_file() {
        let dir = temp_dir("cleanup");
        let path = dir.join("Library.json");
        let lib = Library::open(path.clone());
        let created = lib.create_playlist(new_playlist_id(), "Road trip".into(), None, None).await;

        let covers = lib.covers_dir();
        fs::create_dir_all(&covers).unwrap();
        let first = covers.join("img.first.jpg");
        let second = covers.join("img.second.jpg");
        fs::write(&first, b"a").unwrap();
        fs::write(&second, b"b").unwrap();

        assert!(lib.set_playlist_cover(&created.id, Some(first.to_string_lossy().into_owned())).await);
        assert!(first.exists());

        assert!(lib.set_playlist_cover(&created.id, Some(second.to_string_lossy().into_owned())).await);
        assert!(!first.exists());
        assert!(second.exists());

        assert!(lib.set_playlist_cover(&created.id, None).await);
        assert!(!second.exists());
        let saved: serde_json::Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert!(saved["playlists"][0].get("cover").is_none());

        let _ = fs::remove_dir_all(&dir);
    }

    fn yt_song(id: &str, secs: i64) -> SongItem {
        SongItem {
            id: id.into(),
            title: format!("Song {id}"),
            artists: vec![],
            album: None,
            duration: Some(secs),
            thumbnail: String::new(),
            explicit: false,
            music_video_type: None,
            source: None,
        }
    }

    #[tokio::test]
    async fn a_listen_goes_out_at_the_moment_its_play_was_counted() {
        let dir = temp_dir("listen");
        let lib = Library::open(dir.join("Library.json"));
        let at = Library::now_ms() - 120_000;
        lib.record_play(yt_song("a", 200), at).await;
        lib.record_listen(yt_song("a", 200), at, 95_000).await;
        // a checkpoint that lost the race with the song's end doesn't count it twice
        lib.record_listen(yt_song("a", 200), at, 95_000).await;
        let (entries, _, _) = lib.journal_since(0).await;
        assert_eq!(entries.len(), 1);
        assert_eq!((entries[0].at, entries[0].play_time), (at, 95_000));
        let store = lib.data.read().await;
        assert_eq!(store.events.len(), 1);
        assert_eq!(store.events[0].play_time, 95_000);
        assert_eq!(store.songs["a"].listened_ms, 95_000);
        drop(store);
        // the same play coming back from the phone is the one already here
        let remote = RemoteLibrary { events: vec![("a".into(), at, 95_000)], ..Default::default() };
        lib.apply_remote("phone", "Phone", remote, 1).await;
        assert_eq!(lib.data.read().await.events.len(), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn a_song_cut_off_by_quitting_is_counted_next_time() {
        let dir = temp_dir("pending");
        let path = dir.join("Library.json");
        let at = Library::now_ms() - 60_000;
        {
            let lib = Library::open(path.clone());
            lib.record_play(yt_song("b", 240), at).await;
            lib.checkpoint_listen(&PendingListen { song: yt_song("b", 240), started_at: at, listened_ms: 60_000 });
        }
        let lib = Library::open(path);
        lib.finish_pending_listen().await;
        let (entries, _, _) = lib.journal_since(0).await;
        assert_eq!(entries.len(), 1);
        assert_eq!((entries[0].song_id.as_str(), entries[0].at, entries[0].play_time), ("b", at, 60_000));
        assert!(!dir.join("PendingListen.json").exists());
        // nothing left over to count again
        lib.finish_pending_listen().await;
        assert_eq!(lib.journal_since(0).await.0.len(), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn the_recap_counts_time_really_heard() {
        let dir = temp_dir("recap");
        let lib = Library::open(dir.join("Library.json"));
        let now = Library::now_ms();
        let remote = RemoteLibrary {
            songs: [("c".to_string(), yt_song("c", 300)), ("d".to_string(), yt_song("d", 180))].into_iter().collect(),
            // one play heard for two minutes, one with no time said, which falls back to the song's three minutes
            events: vec![("c".into(), now - 1_000, 120_000), ("d".into(), now - 2_000, 0)],
            ..Default::default()
        };
        lib.apply_remote("phone", "Phone", remote, 0).await;
        let recap = lib.snapshot().await.recap;
        // start of month could fall between the two, only check when both are in it
        if recap.plays == 2 {
            assert_eq!(recap.minutes, 5);
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn all_library_songs_deduplicates_and_skips_local() {
        let dir = temp_dir("all-songs");
        let lib = Library::open(dir.join("Library.json"));
        let mut local = yt_song("local1", 180);
        local.source = Some("local".into());
        let mut linked = yt_song("link1", 180);
        linked.source = Some("link:phone".into());
        let s1 = yt_song("s1", 180);
        let s2 = yt_song("s2", 200);
        let s3 = yt_song("s3", 210);
        {
            let mut store = lib.data.write().await;
            store.songs.insert("s1".into(), LibrarySong { id: "s1".into(), item: s1.clone(), liked_at: Some(20), last_played_at: None, play_count: 0, listened_ms: 0 });
            store.songs.insert("s2".into(), LibrarySong { id: "s2".into(), item: s2.clone(), liked_at: Some(10), last_played_at: None, play_count: 0, listened_ms: 0 });
            store.songs.insert("s3".into(), LibrarySong { id: "s3".into(), item: s3.clone(), liked_at: None, last_played_at: None, play_count: 0, listened_ms: 0 });
            store.songs.insert("local1".into(), LibrarySong { id: "local1".into(), item: local, liked_at: Some(30), last_played_at: None, play_count: 0, listened_ms: 0 });
            store.songs.insert("link1".into(), LibrarySong { id: "link1".into(), item: linked, liked_at: None, last_played_at: None, play_count: 0, listened_ms: 0 });
            store.playlists.push(LocalPlaylist {
                id: "pl1".into(),
                name: "Test".into(),
                created_at: 1,
                song_ids: vec!["s1".into(), "s3".into(), "link1".into(), "s2".into()],
                is_pinned: false,
                cover: None,
                description: None,
                source: None,
                extra: HashMap::new(),
            });
        }
        let ids: Vec<String> = lib.all_library_songs().await.into_iter().map(|s| s.id).collect();
        assert_eq!(ids, vec!["s1", "s2", "s3"]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn like_songs_batch_and_undo_are_idempotent() {
        let dir = temp_dir("spotify-batch-undo");
        let lib = Library::open(dir.join("Library.json"));
        let s1 = yt_song("sp1", 180);
        let s2 = yt_song("sp2", 200);
        let s3 = yt_song("sp3", 210);
        let existing = yt_song("existing", 190);

        lib.toggle_like(existing.clone()).await;
        let existing_liked_at = lib.data.read().await.songs["existing"].liked_at;

        let first = lib.like_songs_batch(vec![s1.clone(), s2.clone()]).await;
        assert_eq!(first, vec!["sp1", "sp2"]);
        let sp1_liked_at = lib.data.read().await.songs["sp1"].liked_at;

        // liking again keeps original timestamp and only reports newly-liked songs
        let second = lib.like_songs_batch(vec![s1.clone(), s3.clone()]).await;
        assert_eq!(second, vec!["sp3"]);
        assert_eq!(lib.data.read().await.songs["sp1"].liked_at, sp1_liked_at);

        lib.create_playlist("user-pl".into(), "User PL".into(), None, None).await;
        let added_existing = lib.add_all_to_playlist_returning_new(vec![existing.clone(), s3.clone()], "user-pl").await;
        assert_eq!(added_existing, vec!["existing", "sp3"]);
        lib.create_playlist("sp-pl".into(), "Spotify PL".into(), None, None).await;
        let added_sp = lib.add_all_to_playlist_returning_new(vec![s1.clone(), s2.clone()], "sp-pl").await;
        assert_eq!(added_sp, vec!["sp1", "sp2"]);

        let reverted = lib
            .undo_spotify_sync(&second, &["sp-pl".into()], &[("user-pl".into(), vec!["sp3".into()])])
            .await;
        assert_eq!(reverted, 3);
        assert_eq!(lib.data.read().await.songs["existing"].liked_at, existing_liked_at);
        assert!(lib.is_liked("sp1").await);
        assert!(!lib.is_liked("sp3").await);
        let snap = lib.snapshot().await;
        assert_eq!(snap.playlists.len(), 1);
        assert_eq!(snap.playlists[0].id, "user-pl");
        assert_eq!(snap.playlists[0].song_ids, vec!["existing"]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn saved_collections_toggle_order_and_persist() {
        let dir = temp_dir("saved-collections");
        let path = dir.join("Library.json");
        let lib = Library::open(path.clone());

        assert!(lib
            .toggle_saved_collection(
                "PL1".into(),
                SavedCollectionKind::Playlist,
                "Late Night".into(),
                Some("YouTube Music".into()),
                Some("https://cover/pl1".into()),
            )
            .await);
        // ensure strictly later saved_at so ordering assertion is deterministic
        tokio::time::sleep(std::time::Duration::from_millis(2)).await;
        assert!(lib
            .toggle_saved_collection(
                "MPREb_1".into(),
                SavedCollectionKind::Album,
                "After Hours".into(),
                Some("The Weeknd · 2020".into()),
                Some("  ".into()),
            )
            .await);

        let reopened = Library::open(path);
        let snap = reopened.snapshot().await;
        assert_eq!(snap.saved_collections.len(), 2);
        assert_eq!(snap.saved_collections[0].id, "MPREb_1");
        assert_eq!(snap.saved_collections[0].cover, None);
        assert_eq!(snap.saved_collections[1].id, "PL1");
        assert!(snap.is_collection_saved(SavedCollectionKind::Playlist, "PL1"));
        assert!(snap.is_collection_saved(SavedCollectionKind::Album, "MPREb_1"));
        assert!(!snap.is_collection_saved(SavedCollectionKind::Playlist, "MPREb_1"));

        // local playlists are never duplicated as saved external collections
        reopened.create_playlist("local-pl".into(), "Mine".into(), None, None).await;
        assert!(!reopened
            .toggle_saved_collection("local-pl".into(), SavedCollectionKind::Playlist, "Mine".into(), None, None)
            .await);

        // saved collections support pinning and custom cover styles/paths
        assert!(reopened.set_playlist_cover("PL1", Some("bl".into())).await);
        reopened.toggle_pin("PL1").await;
        assert_eq!(reopened.saved_custom_cover(SavedCollectionKind::Playlist, "PL1").await.as_deref(), Some("bl"));
        let snap = Library::open(dir.join("Library.json")).snapshot().await;
        let pl1 = snap.saved_collections.iter().find(|c| c.id == "PL1").unwrap();
        assert!(pl1.is_pinned);
        assert_eq!(pl1.custom_cover.as_deref(), Some("bl"));

        // toggling or removing cleans up cleanly
        assert!(!reopened
            .toggle_saved_collection("PL1".into(), SavedCollectionKind::Playlist, "Late Night".into(), None, None)
            .await);
        assert!(reopened.remove_saved_collection(SavedCollectionKind::Album, "MPREb_1").await);
        assert!(!reopened.remove_saved_collection(SavedCollectionKind::Album, "MPREb_1").await);
        let snap = reopened.snapshot().await;
        assert!(snap.saved_collections.is_empty());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn legacy_library_json_without_saved_collections_deserializes() {
        let legacy = r#"{"songs":{},"playlists":[],"events":[]}"#;
        let parsed: StoreData = serde_json::from_str(legacy).unwrap();
        assert!(parsed.saved_collections.is_empty());
        assert!(parsed.followed_artists.is_empty());
        assert!(parsed.liked_order.is_empty());
    }

    #[tokio::test]
    async fn followed_artists_toggle_pin_refresh_and_persist() {
        let dir = std::env::temp_dir().join(format!("natki-follow-artist-{}", uuid::Uuid::new_v4()));
        let path = dir.join("Library.json");
        let lib = Library::open(path.clone());

        assert!(
            !lib.toggle_follow_artist("  ".into(), "Empty".into(), None, None).await
        );
        assert!(
            lib.toggle_follow_artist(
                "UC111".into(),
                "Artist One".into(),
                Some("https://img/1".into()),
                Some("1M subscribers".into()),
            )
            .await
        );
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        assert!(
            lib.toggle_follow_artist("UC222".into(), "Artist Two".into(), None, None).await
        );

        let snap = lib.snapshot().await;
        assert_eq!(snap.followed_artists.len(), 2);
        assert!(snap.is_artist_followed("UC111"));
        assert_eq!(snap.followed_artists[0].id, "UC222");

        assert_eq!(lib.toggle_pin_artist("UC111").await, Some(true));
        let changed = lib
            .update_followed_artist_meta(
                "UC111",
                Some("Artist One Updated".into()),
                None,
                Some("2M subscribers".into()),
            )
            .await;
        assert!(changed);
        assert!(
            !lib.update_followed_artist_meta(
                "UC111",
                Some("Artist One Updated".into()),
                None,
                Some("2M subscribers".into()),
            )
            .await
        );
        assert!(
            !lib.update_followed_artist_meta("UC999", Some("Ghost".into()), None, None).await
        );

        let reopened = Library::open(path);
        let snap2 = reopened.snapshot().await;
        assert_eq!(snap2.followed_artists[0].id, "UC111");
        assert!(snap2.followed_artists[0].is_pinned);
        assert_eq!(snap2.followed_artists[0].name, "Artist One Updated");
        assert_eq!(snap2.followed_artists[0].thumbnail.as_deref(), Some("https://img/1"));
        assert_eq!(snap2.followed_artists[0].subscribers.as_deref(), Some("2M subscribers"));

        assert!(
            !reopened.toggle_follow_artist("UC111".into(), "Artist One Updated".into(), None, None).await
        );
        assert!(!reopened.snapshot().await.is_artist_followed("UC111"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn listening_prioritizes_followed_artists_in_top_artists() {
        let dir = std::env::temp_dir().join(format!("natki-follow-listen-{}", uuid::Uuid::new_v4()));
        let lib = Library::open(dir.join("Library.json"));

        lib.toggle_follow_artist("UCfollow1".into(), "Followed One".into(), None, None).await;
        lib.toggle_follow_artist("UCfollow2".into(), "Followed Pinned".into(), None, None).await;
        lib.toggle_pin_artist("UCfollow2").await;

        let listen = lib.listening().await;
        assert_eq!(listen.top_artists.len(), 2);
        assert_eq!(listen.top_artists[0].0, "UCfollow2");
        assert_eq!(listen.top_artists[0].2, 6);
        assert_eq!(listen.top_artists[1].0, "UCfollow1");
        assert_eq!(listen.top_artists[1].2, 4);

        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn backup_v2_roundtrips_followed_artists_merge_and_replace() {
        let dir1 = std::env::temp_dir().join(format!("natki-bk-fa-1-{}", uuid::Uuid::new_v4()));
        let dir2 = std::env::temp_dir().join(format!("natki-bk-fa-2-{}", uuid::Uuid::new_v4()));
        let lib1 = Library::open(dir1.join("Library.json"));
        let lib2 = Library::open(dir2.join("Library.json"));

        lib1.toggle_follow_artist("UCa".into(), "Alpha".into(), None, None).await;
        lib1.toggle_follow_artist("UCb".into(), "Beta".into(), None, None).await;
        lib1.create_playlist("pf1".into(), "One".into(), None, None).await;
        lib1.create_playlist("pf2".into(), "Two".into(), None, None).await;
        lib1.create_folder("f_night".into(), "Night".into(), vec!["pf1".into(), "pf2".into()]).await;
        let exported = lib1.export_backup(crate::backup::BackupScope::all(), &[]).await.unwrap();
        let preview = Library::preview_backup(&exported, "b.json".into(), "/b.json".into()).unwrap();
        assert_eq!(preview.summary.followed_artists, 2);
        assert_eq!(preview.summary.playlist_folders, 1);
        assert!(preview.available.library);

        lib2.toggle_follow_artist("UCb".into(), "Beta Existing".into(), None, None).await;
        lib2.toggle_follow_artist("UCc".into(), "Gamma".into(), None, None).await;
        lib2.create_playlist("pf1".into(), "One".into(), None, None).await;
        lib2.create_folder("f_local".into(), "Local Vibe".into(), vec!["pf1".into()]).await;
        let (merged, _) = lib2
            .import_backup(&exported, crate::backup::BackupScope::all(), crate::backup::BackupMode::Merge)
            .await
            .unwrap();
        assert_eq!(merged.followed_artists.len(), 3);
        let beta = merged.followed_artists.iter().find(|a| a.id == "UCb").unwrap();
        assert_eq!(beta.name, "Beta Existing");
        assert_eq!(merged.playlist_folders.len(), 2);
        // pf1 stays in existing f_local; incoming f_night gets only unassigned pf2
        assert_eq!(
            merged.playlist_folders.iter().find(|f| f.id == "f_night").unwrap().playlist_ids,
            vec!["pf2"]
        );

        let (replaced, _) = lib2
            .import_backup(&exported, crate::backup::BackupScope::all(), crate::backup::BackupMode::Replace)
            .await
            .unwrap();
        assert_eq!(replaced.followed_artists.len(), 2);
        assert!(!replaced.is_artist_followed("UCc"));
        assert_eq!(replaced.playlist_folders.len(), 1);
        assert_eq!(replaced.playlist_folders[0].id, "f_night");
        assert_eq!(replaced.playlist_folders[0].playlist_ids, vec!["pf1", "pf2"]);

        let _ = fs::remove_dir_all(&dir1);
        let _ = fs::remove_dir_all(&dir2);
    }

    #[tokio::test]
    async fn release_radar_baseline_new_release_seen_and_batch_follow() {
        let dir = std::env::temp_dir().join(format!("natki-release-radar-{}", uuid::Uuid::new_v4()));
        let lib = Library::open(dir.join("Library.json"));

        let added = lib
            .follow_artists_batch(vec![
                ("UCa".into(), "Alpha".into(), Some("https://img/a".into()), None),
                ("UCa".into(), "Alpha Dup".into(), None, None),
                ("  ".into(), "Empty".into(), None, None),
                ("UCb".into(), "Beta".into(), None, None),
            ])
            .await;
        assert_eq!(added, 2);

        let due = lib.due_release_check_artists(60_000, 10).await;
        assert_eq!(due.len(), 2);

        // First discovery sets a quiet baseline (not marked unseen)
        let rel1 = ArtistRelease {
            browse_id: "MPRE1".into(),
            playlist_id: None,
            title: "First Album".into(),
            year: Some(2025),
            cover: None,
            explicit: false,
            discovered_at: 100,
        };
        let (changed, newly_unseen) = lib.record_artist_release("UCa", Some(rel1), false).await;
        assert!(changed && !newly_unseen);
        assert_eq!(lib.snapshot().await.unseen_release_count(), 0);
        // Recently checked artist drops out of due list
        assert_eq!(lib.due_release_check_artists(60_000, 10).await.len(), 1);

        // New browse_id triggers unseen flag
        let rel2 = ArtistRelease {
            browse_id: "MPRE2".into(),
            playlist_id: None,
            title: "Brand New Single".into(),
            year: Some(2026),
            cover: Some("https://img/new".into()),
            explicit: false,
            discovered_at: 200,
        };
        let (changed, newly_unseen) = lib.record_artist_release("UCa", Some(rel2), false).await;
        assert!(changed && newly_unseen);
        let snap = lib.snapshot().await;
        assert_eq!(snap.unseen_release_count(), 1);
        assert_eq!(snap.followed_artists[0].id, "UCa");

        // Mark seen clears flag
        assert!(lib.mark_artist_release_seen("UCa").await);
        assert!(!lib.mark_artist_release_seen("UCa").await);
        assert_eq!(lib.snapshot().await.unseen_release_count(), 0);

        // Second unseen release cleared by mark_all_releases_seen
        let rel3 = ArtistRelease {
            browse_id: "MPRE3".into(),
            playlist_id: None,
            title: "Another Drop".into(),
            year: Some(2026),
            cover: None,
            explicit: false,
            discovered_at: 300,
        };
        let (_, newly_unseen) = lib.record_artist_release("UCa", Some(rel3), false).await;
        assert!(newly_unseen);
        assert!(lib.mark_all_releases_seen().await);
        assert_eq!(lib.snapshot().await.unseen_release_count(), 0);

        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn playlist_folders_crud_reorder_ungroup_and_prune() {
        let dir = std::env::temp_dir().join(format!("natki-pl-folders-{}", uuid::Uuid::new_v4()));
        let path = dir.join("Library.json");
        let lib = Library::open(path.clone());

        lib.create_playlist("p1".into(), "Chill".into(), None, None).await;
        lib.create_playlist("p2".into(), "Lo-fi".into(), None, None).await;
        lib.create_playlist("p3".into(), "Gym".into(), None, None).await;

        assert!(lib.create_folder("f1".into(), "Night Vibe".into(), vec!["p1".into()]).await);
        assert!(lib.create_folder("f2".into(), "Workout".into(), vec!["p3".into()]).await);
        assert!(!lib.create_folder("f3".into(), "   ".into(), vec![]).await);

        // move p2 into f1 before p1
        assert!(lib.move_playlist_to_folder("p2", Some("f1"), Some("p1"), false).await);
        assert_eq!(lib.snapshot().await.playlist_folders[0].playlist_ids, vec!["p2", "p1"]);

        // collapse + rename + reorder folders
        assert!(lib.toggle_folder_collapsed("f1").await);
        assert!(lib.rename_folder("f1", "Midnight".into()).await);
        assert!(lib.move_folder("f2", "f1").await);

        // persist across reopen
        let reopened = Library::open(path);
        let snap = reopened.snapshot().await;
        assert_eq!(snap.playlist_folders.iter().map(|f| f.id.as_str()).collect::<Vec<_>>(), vec!["f2", "f1"]);
        assert_eq!(snap.playlist_folders[1].name, "Midnight");
        assert!(snap.playlist_folders[1].collapsed);

        // moving p3 out of f2 into collapsed f1 expands f1 and auto-removes emptied f2 (Discord behavior)
        assert!(reopened.move_playlist_to_folder("p3", Some("f1"), None, false).await);
        let snap = reopened.snapshot().await;
        assert_eq!(snap.playlist_folders.len(), 1);
        assert!(!snap.playlist_folders[0].collapsed);
        assert_eq!(snap.playlist_folders[0].playlist_ids, vec!["p2", "p1", "p3"]);

        // reorder inside folder with after=true
        assert!(reopened.move_playlist_to_folder("p2", Some("f1"), Some("p3"), true).await);
        assert_eq!(reopened.snapshot().await.playlist_folders[0].playlist_ids, vec!["p1", "p3", "p2"]);

        // drag out to root removes it from folder without deleting playlist
        assert!(reopened.move_playlist_to_folder("p2", None, None, false).await);
        assert_eq!(reopened.snapshot().await.playlist_folders[0].playlist_ids, vec!["p1", "p3"]);
        assert_eq!(reopened.snapshot().await.playlists.len(), 3);

        // deleting playlist prunes it from folder
        reopened.delete_playlist("p1").await;
        assert_eq!(reopened.snapshot().await.playlist_folders[0].playlist_ids, vec!["p3"]);

        // deleting folder ungroups without deleting playlists
        assert!(reopened.delete_folder("f1").await);
        assert!(reopened.snapshot().await.playlists.iter().any(|p| p.id == "p3"));
        assert!(!reopened.snapshot().await.playlist_folders.iter().any(|f| f.id == "f1"));

        // Discord-style direct grouping of two playlists into a new folder
        assert!(reopened.group_playlists_into_folder("fg".into(), "Vibe".into(), "p2".into(), "p3".into()).await);
        assert!(!reopened.group_playlists_into_folder("fg2".into(), "Bad".into(), "p2".into(), "p2".into()).await);
        let snap = reopened.snapshot().await;
        assert_eq!(snap.playlist_folders.len(), 1);
        assert_eq!(snap.playlist_folders[0].playlist_ids, vec!["p2", "p3"]);

        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn add_all_report_skips_exact_and_normalized_duplicates() {
        let dir = std::env::temp_dir().join(format!("natki-dedupe-{}", uuid::Uuid::new_v4()));
        let lib = Library::open(dir.join("Library.json"));
        lib.create_playlist("p1".into(), "Mix".into(), None, None).await;
        let mk = |id: &str, title: &str, artist: &str| SongItem {
            id: id.into(),
            title: title.into(),
            artists: vec![crate::youtube::models::ArtistRef { name: artist.into(), id: None }],
            album: None,
            duration: Some(180),
            thumbnail: String::new(),
            explicit: false,
            music_video_type: None,
            source: None,
        };
        let r1 = lib.add_all_to_playlist_report(vec![mk("id1", "Night Drive", "M83")], "p1").await;
        assert_eq!(r1, AddToPlaylistReport { added: 1, skipped_duplicates: 0 });
        let r2 = lib
            .add_all_to_playlist_report(
                vec![
                    mk("id1", "Night Drive", "M83"),
                    mk("id2", "  night   drive ", "m83"),
                    mk("id3", "Midnight City", "M83"),
                ],
                "p1",
            )
            .await;
        assert_eq!(r2, AddToPlaylistReport { added: 1, skipped_duplicates: 2 });
        assert_eq!(lib.snapshot().await.playlists[0].song_ids, vec!["id1", "id3"]);
        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn library_doctor_detects_and_repairs_all_issue_kinds() {
        let dir = std::env::temp_dir().join(format!("natki-doctor-{}", uuid::Uuid::new_v4()));
        let lib = Library::open(dir.join("Library.json"));
        lib.create_playlist("p1".into(), "Mix".into(), None, None).await;
        let song = |id: &str, title: &str, artist: &str| SongItem {
            id: id.into(),
            title: title.into(),
            artists: vec![crate::youtube::models::ArtistRef { name: artist.into(), id: None }],
            album: None,
            duration: Some(180),
            thumbnail: String::new(),
            explicit: false,
            music_video_type: None,
            source: None,
        };
        {
            let mut store = lib.data.write().await;
            Library::upsert_song(&mut store, &song("a1", "Echo", "Nova"));
            Library::upsert_song(&mut store, &song("a2", "  echo ", "NOVA"));
            let p = store.playlists.iter_mut().find(|p| p.id == "p1").unwrap();
            p.song_ids = vec!["a1".into(), "a1".into(), "a2".into(), "missing-id".into()];
            store.liked_order = vec!["missing-like".into()];
            store.settings.local_files = vec!["/nonexistent/natki/missing.flac".into()];
            store.playlist_folders.push(PlaylistFolder {
                id: "empty-f".into(),
                name: "Ghost".into(),
                playlist_ids: vec!["no-such-pl".into()],
                collapsed: false,
            });
            lib.save(&store).await;
        }

        let before = lib.diagnose_library().await;
        assert_eq!(before.duplicate_entries, 2);
        assert_eq!(before.affected_playlists, 1);
        assert_eq!(before.dangling_song_refs, 2);
        assert_eq!(before.missing_local_files, 1);
        assert_eq!(before.empty_folders, 1);
        assert!(before.total_issues() > 0);

        let fixed = lib.repair_library().await;
        assert_eq!(fixed, before);
        let after = lib.diagnose_library().await;
        assert_eq!(after.total_issues(), 0);
        let snap = lib.snapshot().await;
        assert_eq!(snap.playlists[0].song_ids, vec!["a1"]);
        assert!(snap.playlist_folders.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn smart_playlists_compute_all_five_rules_accurately() {
        let dir = std::env::temp_dir().join(format!("natki-smart-pl-{}", uuid::Uuid::new_v4()));
        let lib = Library::open(dir.join("Library.json"));
        let mk = |id: &str, title: &str| SongItem {
            id: id.into(),
            title: title.into(),
            artists: vec![],
            album: None,
            duration: Some(180),
            thumbnail: String::new(),
            explicit: false,
            music_video_type: None,
            source: None,
        };
        let s1 = mk("s1", "Alpha");
        let s2 = mk("s2", "Beta");
        let s3 = mk("s3", "Gamma");
        let mut flac = mk("l1", "Studio FLAC");
        flac.source = Some("local".into());

        lib.toggle_like(s1.clone()).await;
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        lib.toggle_like(s2.clone()).await;
        {
            let mut store = lib.data.write().await;
            Library::upsert_song(&mut store, &s3);
            lib.save(&store).await;
        }
        let now = Library::now_ms();
        lib.record_play(s1.clone(), now - 10_000).await;
        lib.record_listen(s1.clone(), now - 10_000, 120_000).await;
        lib.record_play(s1.clone(), now - 5_000).await;
        lib.record_listen(s1.clone(), now - 5_000, 120_000).await;
        lib.record_play(s2.clone(), now).await;
        lib.record_listen(s2.clone(), now, 120_000).await;

        let recent = lib.smart_playlist_songs(SmartPlaylistKind::RecentlyAdded, &HashSet::new(), &[]).await;
        assert_eq!(recent.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), vec!["s2", "s1"]);

        let top = lib.smart_playlist_songs(SmartPlaylistKind::TopThisMonth, &HashSet::new(), &[]).await;
        assert_eq!(top.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), vec!["s1", "s2"]);

        let never = lib.smart_playlist_songs(SmartPlaylistKind::NeverPlayed, &HashSet::new(), &[]).await;
        assert_eq!(never.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), vec!["s3"]);

        let lossless = lib.smart_playlist_songs(SmartPlaylistKind::LosslessLocal, &HashSet::new(), std::slice::from_ref(&flac)).await;
        assert_eq!(lossless.len(), 1);
        assert_eq!(lossless[0].id, "l1");

        let mut off = HashSet::new();
        off.insert("s2".into());
        let offline = lib.smart_playlist_songs(SmartPlaylistKind::OfflineReady, &off, &[]).await;
        assert_eq!(offline.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), vec!["s2"]);

        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn move_in_liked_persists_custom_order_and_puts_new_likes_on_top() {
        let dir = std::env::temp_dir().join(format!("mochy-liked-order-{}", uuid::Uuid::new_v4()));
        let path = dir.join("Library.json");
        let lib = Library::open(path.clone());

        let mk = |id: &str| SongItem {
            id: id.into(),
            title: format!("Song {id}"),
            artists: vec![],
            album: None,
            duration: Some(120),
            thumbnail: String::new(),
            explicit: false,
            music_video_type: None,
            source: None,
        };

        // explicit timestamps via toggle_like in sequence
        lib.toggle_like(mk("a")).await;
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        lib.toggle_like(mk("b")).await;
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        lib.toggle_like(mk("c")).await;
        assert_eq!(lib.snapshot().await.liked_ids, vec!["c", "b", "a"]);

        // drag "a" onto "c" (top)
        lib.move_in_liked("a", "c").await;
        assert_eq!(lib.snapshot().await.liked_ids, vec!["a", "c", "b"]);

        // persists across reopen
        let reopened = Library::open(path);
        assert_eq!(reopened.snapshot().await.liked_ids, vec!["a", "c", "b"]);

        // newly liked song lands on top of custom order
        reopened.toggle_like(mk("d")).await;
        assert_eq!(reopened.snapshot().await.liked_ids, vec!["d", "a", "c", "b"]);

        // unliking drops it from custom order cleanly
        reopened.toggle_like(mk("c")).await;
        assert_eq!(reopened.snapshot().await.liked_ids, vec!["d", "a", "b"]);

        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn move_playlist_reorders_own_and_saved_separately_and_persists() {
        let dir = std::env::temp_dir().join(format!("natki-pl-order-{}", uuid::Uuid::new_v4()));
        let path = dir.join("Library.json");
        let lib = Library::open(path.clone());

        lib.create_playlist("p1".into(), "One".into(), None, None).await;
        lib.create_playlist("p2".into(), "Two".into(), None, None).await;
        lib.create_playlist("p3".into(), "Three".into(), None, None).await;
        lib.toggle_saved_collection("s1".into(), SavedCollectionKind::Playlist, "Saved 1".into(), None, None).await;
        lib.toggle_saved_collection("s2".into(), SavedCollectionKind::Playlist, "Saved 2".into(), None, None).await;

        assert!(lib.move_playlist("p3", "p1").await);
        assert_eq!(
            lib.snapshot().await.playlists.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
            vec!["p3", "p1", "p2"]
        );

        // cross-group move is ignored
        assert!(!lib.move_playlist("p1", "s1").await);
        // moving onto self is ignored
        assert!(!lib.move_playlist("p1", "p1").await);

        assert!(lib.move_playlist("s2", "s1").await);
        assert_eq!(
            lib.snapshot().await.saved_collections.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
            vec!["s2", "s1"]
        );

        let reopened = Library::open(path);
        assert_eq!(
            reopened.snapshot().await.playlists.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
            vec!["p3", "p1", "p2"]
        );
        assert_eq!(
            reopened.snapshot().await.saved_collections.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
            vec!["s2", "s1"]
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn export_and_import_json_roundtrips_imported_lyrics() {
        let root = std::env::temp_dir().join(format!(
            "natki-lib-lyrics-rt-{}",
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let src_dir = root.join("src");
        let dst_dir = root.join("dst");
        fs::create_dir_all(&src_dir).unwrap();
        fs::create_dir_all(&dst_dir).unwrap();

        let src = Library::open(src_dir.join("Library.json"));
        crate::offline::save_lyrics(&src_dir, "song42", "[00:02.00]Synced line\n").unwrap();
        let exported = src.export_json().await.unwrap();
        assert!(exported.contains("\"importedLyrics\""));

        let dst = Library::open(dst_dir.join("Library.json"));
        dst.import_json(&exported).await.unwrap();
        assert_eq!(
            crate::offline::load_lyrics(&dst_dir, "song42").as_deref(),
            Some("[00:02.00]Synced line\n")
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn set_song_tuning_persists_clamps_and_clears_default() {
        let root = std::env::temp_dir().join(format!(
            "natki-lib-song-tuning-{}",
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        fs::create_dir_all(&root).unwrap();
        let lib = Library::open(root.join("Library.json"));

        lib.set_song_tuning(
            "s1",
            Some(SongTuning {
                speed: 3.5,
                pitch_semitones: -20.0,
                eq_preset_id: Some("  vocal  ".into()),
            }),
        )
        .await;
        let snap = lib.snapshot().await;
        let t = snap.song_tunings.get("s1").expect("tuning saved");
        assert_eq!(t.speed, 2.0);
        assert_eq!(t.pitch_semitones, -12.0);
        assert_eq!(t.eq_preset_id.as_deref(), Some("vocal"));

        let json = lib.export_json().await.unwrap();
        assert!(json.contains("\"songTunings\""));

        lib.set_song_tuning("s1", Some(SongTuning::default())).await;
        assert!(!lib.snapshot().await.song_tunings.contains_key("s1"));
        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn song_edit_and_ai_artists_persist_and_apply() {
        let root = std::env::temp_dir().join(format!(
            "natki-lib-edit-ai-{}",
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        fs::create_dir_all(&root).unwrap();
        let lib = Library::open(root.join("Library.json"));

        let edit = SongEdit {
            title: Some("  Fixed Title ".into()),
            artist: Some("Custom Artist".into()),
            album: Some("".into()),
            cover: Some("file:///tmp/cover.png".into()),
            video_id: Some("vid123".into()),
            no_video: true,
        };
        lib.set_song_edit("s1", Some(edit)).await;
        assert_eq!(lib.mark_ai_artists(vec![("UC1".into(), "Bot Band".into())]).await, 1);
        assert_eq!(lib.mark_ai_artists(vec![("UC1".into(), "Bot Band".into())]).await, 0);

        let snap = lib.snapshot().await;
        let saved = snap.song_edits.get("s1").expect("edit saved");
        assert_eq!(saved.title.as_deref(), Some("Fixed Title"));
        assert_eq!(saved.album, None);
        assert_eq!(saved.video_id, None);
        assert!(saved.no_video);
        assert_eq!(snap.ai_artists.get("UC1").map(String::as_str), Some("Bot Band"));

        let mut song = yt_song("s1", 180);
        saved.apply_to(&mut song);
        assert_eq!(song.title, "Fixed Title");
        assert_eq!(song.artist_names(), "Custom Artist");
        assert_eq!(song.thumbnail, "file:///tmp/cover.png");

        let json = lib.export_json().await.unwrap();
        assert!(json.contains("\"songEdits\""));
        assert!(json.contains("\"aiArtists\""));

        lib.set_song_edit("s1", Some(SongEdit::default())).await;
        lib.unmark_ai_artist("UC1").await;
        let snap2 = lib.snapshot().await;
        assert!(!snap2.song_edits.contains_key("s1"));
        assert!(!snap2.ai_artists.contains_key("UC1"));
        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn backup_v2_selective_export_preview_and_song_edit_cover_roundtrip() {
        let root = std::env::temp_dir().join(format!(
            "natki-bk-v2-sel-{}",
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let src_dir = root.join("src");
        let dst_dir = root.join("dst");
        fs::create_dir_all(&src_dir).unwrap();
        fs::create_dir_all(&dst_dir).unwrap();
        let cover_path = src_dir.join("edit_cover.png");
        fs::write(&cover_path, [137u8, 80, 78, 71, 13, 10, 26, 10, 1, 2, 3, 4]).unwrap();

        let src = Library::open(src_dir.join("Library.json"));
        src.toggle_like(yt_song("s1", 180)).await;
        src.create_playlist("p1".into(), "Mix".into(), None, None).await;
        src.set_song_edit(
            "s1",
            Some(SongEdit {
                title: Some("Edited".into()),
                cover: Some(cover_path.to_string_lossy().into_owned()),
                ..SongEdit::default()
            }),
        )
        .await;
        let mut st = src.get_settings().await;
        st.prefs = serde_json::json!({ "network": { "proxyPass": "topsecret" }, "appearance": { "blur": false } });
        src.update_settings(st).await;

        let scope = crate::backup::BackupScope {
            library: false,
            history: false,
            per_song: true,
            settings: true,
            modules: false,
            keep_machine_prefs: true,
        };
        let raw = src.export_backup(scope, &[]).await.unwrap();
        assert!(!raw.contains("topsecret"));
        assert!(raw.contains("\"songEditCoverData\""));

        let preview = Library::preview_backup(&raw, "bk.json".into(), "/tmp/bk.json".into()).unwrap();
        assert_eq!(preview.schema_version, 2);
        assert!(!preview.available.library);
        assert!(preview.available.per_song);
        assert!(preview.available.settings);
        assert_eq!(preview.summary.song_edits, 1);

        let dst = Library::open(dst_dir.join("Library.json"));
        dst.import_backup(&raw, preview.available, crate::backup::BackupMode::Replace)
            .await
            .unwrap();
        let snap = dst.snapshot().await;
        let edit = snap.song_edits.get("s1").unwrap();
        assert_eq!(edit.title.as_deref(), Some("Edited"));
        assert!(edit.cover.as_deref().is_some_and(|p| Path::new(p).is_file()));
        assert!(!crate::backup::list_auto_backups(&dst_dir).is_empty());
        let _ = fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn backup_merge_preserves_existing_and_machine_prefs() {
        let root = std::env::temp_dir().join(format!(
            "natki-bk-merge-{}",
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let src_dir = root.join("src");
        let dst_dir = root.join("dst");
        fs::create_dir_all(&src_dir).unwrap();
        fs::create_dir_all(&dst_dir).unwrap();

        let src = Library::open(src_dir.join("Library.json"));
        src.toggle_like(yt_song("s_new", 180)).await;
        src.create_playlist("p_shared".into(), "Shared".into(), None, None).await;
        src.add_all_to_playlist(vec![yt_song("s_new", 180)], "p_shared").await;
        src.record_play(yt_song("s_new", 180), 1_700_000_001_000).await;
        let mut src_st = src.get_settings().await;
        src_st.shared_folders = vec!["/src/music".into()];
        src_st.prefs = serde_json::json!({ "playback": { "outputDevice": "src-dac" }, "appearance": { "blur": false } });
        src.update_settings(src_st).await;
        let raw = src.export_backup(crate::backup::BackupScope::all(), &[]).await.unwrap();

        let dst = Library::open(dst_dir.join("Library.json"));
        dst.toggle_like(yt_song("s_old", 180)).await;
        dst.create_playlist("p_shared".into(), "Shared".into(), None, None).await;
        dst.add_all_to_playlist(vec![yt_song("s_old", 180)], "p_shared").await;
        dst.record_play(yt_song("s_old", 180), 1_700_000_002_000).await;
        let mut dst_st = dst.get_settings().await;
        dst_st.shared_folders = vec!["/dst/music".into()];
        dst_st.prefs = serde_json::json!({ "playback": { "outputDevice": "dst-spkr" } });
        dst.update_settings(dst_st).await;

        let scope = crate::backup::BackupScope::all();
        dst.import_backup(&raw, scope, crate::backup::BackupMode::Merge).await.unwrap();
        let snap1 = dst.snapshot().await;
        assert!(snap1.liked_ids.contains(&"s_old".to_string()));
        assert!(snap1.liked_ids.contains(&"s_new".to_string()));
        let pl = snap1.playlists.iter().find(|p| p.id == "p_shared").unwrap();
        assert_eq!(pl.song_ids.len(), 2);
        let events_after_first = dst.data.read().await.events.len();
        assert_eq!(events_after_first, 2);

        // re-importing same backup must not duplicate events
        dst.import_backup(&raw, scope, crate::backup::BackupMode::Merge).await.unwrap();
        assert_eq!(dst.data.read().await.events.len(), 2);

        let after_st = dst.get_settings().await;
        assert_eq!(after_st.shared_folders, vec!["/dst/music"]);
        assert_eq!(after_st.prefs.pointer("/playback/outputDevice").and_then(|v| v.as_str()), Some("dst-spkr"));
        assert_eq!(after_st.prefs.pointer("/appearance/blur").and_then(|v| v.as_bool()), Some(false));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn backup_v1_legacy_previews_and_rejects_unrelated_json() {
        let legacy = r#"{"songs":{"a":{"id":"a","item":{"id":"a","title":"T","artists":[],"album":null,"duration":100,"thumbnail":"","explicit":false},"likedAt":1,"lastPlayedAt":null,"playCount":0}},"playlists":[],"events":[]}"#;
        let preview = Library::preview_backup(legacy, "old.json".into(), "/old.json".into()).unwrap();
        assert_eq!(preview.schema_version, 1);
        assert_eq!(preview.summary.liked_songs, 1);
        assert!(!preview.summary.has_settings);
        assert!(preview.available.library);
        assert!(!preview.available.settings);
        assert!(Library::preview_backup("{}", "bad.json".into(), "/bad.json".into()).is_err());
    }

    #[tokio::test]
    async fn playlist_source_persists_infers_and_backfills() {
        let root = std::env::temp_dir().join(format!(
            "natki-lib-pl-src-{}",
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        fs::create_dir_all(&root).unwrap();
        let lib = Library::open(root.join("Library.json"));
        lib.create_playlist("local1".into(), "Mine".into(), None, None).await;
        lib.create_playlist("sp-desc".into(), "Old Sp".into(), Some("Synced from Spotify".into()), None).await;
        lib.create_playlist("am-desc".into(), "Old Am".into(), Some("Imported from Apple Music".into()), None).await;
        lib.create_playlist("ytm-123".into(), "Old Ytm".into(), None, None).await;
        lib.create_playlist("sp-map".into(), "Mapped Sp".into(), None, None).await;
        lib.create_playlist_with_source("sp-exp".into(), "Explicit Sp".into(), None, None, Some(PlaylistSource::Spotify)).await;

        let snap = lib.snapshot().await;
        let src_of = |id: &str| snap.playlists.iter().find(|p| p.id == id).unwrap().source;
        assert_eq!(src_of("local1"), PlaylistSource::Local);
        assert_eq!(src_of("sp-desc"), PlaylistSource::Spotify);
        assert_eq!(src_of("am-desc"), PlaylistSource::AppleMusic);
        assert_eq!(src_of("ytm-123"), PlaylistSource::YoutubeMusic);
        assert_eq!(src_of("sp-map"), PlaylistSource::Local);
        assert_eq!(src_of("sp-exp"), PlaylistSource::Spotify);

        let sp_ids: HashSet<String> = ["sp-map".to_string()].into_iter().collect();
        let changed = lib.backfill_playlist_sources(&sp_ids, &HashSet::new(), &HashSet::new()).await;
        assert!(changed);
        let snap2 = lib.snapshot().await;
        assert_eq!(snap2.playlists.iter().find(|p| p.id == "sp-map").unwrap().source, PlaylistSource::Spotify);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn compute_insights_tracks_periods_streak_hours_and_artist_cover() {
        let now_ms = Local
            .with_ymd_and_hms(2026, 12, 26, 22, 15, 0)
            .single()
            .unwrap()
            .timestamp_millis();
        let day_ms = 86_400_000i64;

        let make_song = |id: &str, artist: &str, thumb: &str| SongItem {
            id: id.into(),
            title: id.into(),
            artists: vec![crate::youtube::models::ArtistRef { name: artist.into(), id: Some(format!("ar_{artist}")) }],
            album: None,
            duration: Some(180),
            thumbnail: thumb.into(),
            explicit: false,
            music_video_type: None,
            source: None,
        };
        let mut store = StoreData::default();
        store.songs.insert(
            "s1".into(),
            LibrarySong { id: "s1".into(), item: make_song("s1", "Artist A", "https://img/a"), liked_at: None, last_played_at: Some(now_ms), play_count: 3, listened_ms: 0 },
        );
        store.songs.insert(
            "s2".into(),
            LibrarySong { id: "s2".into(), item: make_song("s2", "Artist B", "https://img/b"), liked_at: None, last_played_at: Some(now_ms - 10 * day_ms), play_count: 1, listened_ms: 0 },
        );
        store.events.push(PlayEvent { song_id: "s1".into(), played_at: now_ms - 60_000, play_time: 120_000 });
        store.events.push(PlayEvent { song_id: "s1".into(), played_at: now_ms - day_ms, play_time: 180_000 });
        store.events.push(PlayEvent { song_id: "s1".into(), played_at: now_ms - 2 * day_ms, play_time: 180_000 });
        store.events.push(PlayEvent { song_id: "s2".into(), played_at: now_ms - 12 * day_ms, play_time: 240_000 });
        store.events.push(PlayEvent { song_id: "s2".into(), played_at: now_ms - 45 * day_ms, play_time: 300_000 });
        store.skips.push(Skip { song_id: "s2".into(), artists: vec!["Artist B".into()], at: now_ms - 2 * day_ms });

        let ins = compute_insights(&store, now_ms);
        assert_eq!(ins.streak_days, 3);
        assert_eq!(ins.active_days_30d, 4);
        assert_eq!(ins.today_minutes, 2);
        assert_eq!(ins.week.plays, 3);
        assert_eq!(ins.week.skips, 1);
        assert_eq!(ins.week.peak_hour, Some(22));
        assert_eq!(ins.week.hourly[22], 3);
        assert_eq!(ins.week.top_artists[0].cover.as_deref(), Some("https://img/a"));
        assert_eq!(ins.month.plays, 4);
        assert_eq!(ins.all_time.plays, 5);
        assert_eq!(ins.all_time.unique_songs, 2);
        assert_eq!(ins.all_time.unique_artists, 2);

        // real genre tags override heuristic buckets
        store.song_genres.insert("s1".into(), "Synthwave".into());
        let ins_g = compute_insights(&store, now_ms);
        assert_eq!(ins_g.week.top_genres[0].name, "Synthwave");
    }
}

fn build_period_stats(
    store: &StoreData,
    since_ms: Option<i64>,
    now_ms: i64,
) -> PeriodStats {
    let mut song_counts: HashMap<String, usize> = HashMap::new();
    let mut artist_counts: HashMap<String, (Option<String>, usize, Option<String>, usize)> = HashMap::new();
    let mut hourly = [0u32; 24];
    let mut plays = 0usize;
    let mut total_ms = 0i64;

    for ev in &store.events {
        if ev.played_at > now_ms {
            continue;
        }
        if let Some(min_ms) = since_ms {
            if ev.played_at < min_ms {
                continue;
            }
        }
        plays += 1;
        *song_counts.entry(ev.song_id.clone()).or_insert(0) += 1;
        total_ms += if ev.play_time > 0 {
            ev.play_time
        } else {
            store.songs.get(&ev.song_id).and_then(|s| s.item.duration).unwrap_or(200).max(0) * 1000
        };
        if let Some(dt) = Local.timestamp_millis_opt(ev.played_at).single() {
            hourly[dt.hour() as usize] += 1;
        }
    }

    let skips = store
        .skips
        .iter()
        .filter(|sk| sk.at <= now_ms && since_ms.is_none_or(|min_ms| sk.at >= min_ms))
        .count();

    let mut top_songs: Vec<TopSongEntry> = song_counts
        .iter()
        .filter_map(|(id, &count)| {
            store.songs.get(id).map(|s| {
                let thumb = (!s.item.thumbnail.is_empty()).then(|| s.item.thumbnail.clone());
                for artist in s.item.artists.iter().take(2) {
                    let entry = artist_counts
                        .entry(artist.name.clone())
                        .or_insert((artist.id.clone(), 0, None, 0));
                    if entry.0.is_none() && artist.id.is_some() {
                        entry.0 = artist.id.clone();
                    }
                    entry.1 += count;
                    if count >= entry.3 && thumb.is_some() {
                        entry.2 = thumb.clone();
                        entry.3 = count;
                    }
                }
                TopSongEntry { song: s.item.clone(), plays: count }
            })
        })
        .collect();
    top_songs.sort_by(|a, b| b.plays.cmp(&a.plays).then_with(|| a.song.title.cmp(&b.song.title)));
    let unique_songs = song_counts.len();
    let unique_artists = artist_counts.len();

    let mut top_artists: Vec<TopArtistEntry> = artist_counts
        .into_iter()
        .map(|(name, (id, count, cover, _))| TopArtistEntry { name, id, plays: count, cover })
        .collect();
    top_artists.sort_by(|a, b| b.plays.cmp(&a.plays).then_with(|| a.name.cmp(&b.name)));
    top_songs.truncate(20);
    top_artists.truncate(12);

    let peak_hour = hourly
        .iter()
        .enumerate()
        .filter(|(_, &c)| c > 0)
        .max_by_key(|(_, &c)| c)
        .map(|(h, _)| h as u8);

    PeriodStats {
        plays,
        minutes: (total_ms / 60_000) as usize,
        unique_songs,
        unique_artists,
        skips,
        hourly,
        peak_hour,
        top_songs,
        top_artists,
        top_genres: build_top_genres(&song_counts, store, plays),
        prev_period_minutes: prev_minutes(store, since_ms, now_ms),
    }
}

fn prev_minutes(store: &StoreData, since_ms: Option<i64>, now_ms: i64) -> Option<usize> {
    let min_ms = since_ms?;
    let span = (now_ms - min_ms).max(1);
    let prev_start = min_ms - span;
    let mut ms = 0i64;
    for ev in &store.events {
        if ev.played_at >= prev_start && ev.played_at < min_ms {
            ms += if ev.play_time > 0 {
                ev.play_time
            } else {
                store.songs.get(&ev.song_id).and_then(|s| s.item.duration).unwrap_or(200).max(0) * 1000
            };
        }
    }
    (ms > 0).then_some((ms / 60_000) as usize)
}

// groups listening activity using real genre tags first, falling back to lightweight style buckets
fn build_top_genres(song_counts: &HashMap<String, usize>, store: &StoreData, total_plays: usize) -> Vec<TopGenreEntry> {
    if total_plays == 0 {
        return Vec::new();
    }
    let mut buckets: HashMap<String, usize> = HashMap::new();
    for (id, &count) in song_counts {
        let Some(song) = store.songs.get(id) else { continue };
        let label = store
            .song_genres
            .get(id)
            .filter(|g| !g.trim().is_empty())
            .cloned()
            .unwrap_or_else(|| infer_style_bucket(&song.item).to_string());
        *buckets.entry(label).or_insert(0) += count;
    }
    let mut out: Vec<TopGenreEntry> = buckets
        .into_iter()
        .map(|(name, plays)| TopGenreEntry {
            name,
            plays,
            fraction: plays as f32 / total_plays as f32,
        })
        .collect();
    out.sort_by(|a, b| b.plays.cmp(&a.plays).then_with(|| a.name.cmp(&b.name)));
    out.truncate(5);
    out
}

fn infer_style_bucket(song: &SongItem) -> &'static str {
    let lower = format!(
        "{} {}",
        song.title,
        song.album.as_ref().map(|a| a.name.as_str()).unwrap_or("")
    )
    .to_lowercase();
    if song.id.starts_with("LOCAL_") {
        return "Local Library";
    }
    if lower.contains("lo-fi") || lower.contains("lofi") || lower.contains("chill") || lower.contains("ambient") {
        "Chill & Lo-Fi"
    } else if lower.contains("remix") || lower.contains("edm") || lower.contains("house") || lower.contains("synth") {
        "Electronic"
    } else if lower.contains("acoustic") || lower.contains("piano") || lower.contains("ballad") {
        "Acoustic & Ballad"
    } else if lower.contains("rap") || lower.contains("hip hop") || lower.contains("hip-hop") || lower.contains("trap") {
        "Hip-Hop"
    } else if lower.contains("rock") || lower.contains("metal") || lower.contains("punk") || lower.contains("indie") {
        "Rock & Indie"
    } else if lower.contains("jazz") || lower.contains("blues") || lower.contains("soul") || lower.contains("r&b") {
        "R&B & Jazz"
    } else if lower.contains("ost") || lower.contains("soundtrack") || lower.contains("theme") || lower.contains("score") {
        "Soundtracks"
    } else if lower.contains("live") || lower.contains("session") || lower.contains("cover") {
        "Live & Sessions"
    } else {
        "Pop & Vocal"
    }
}

fn compute_insights(store: &StoreData, now_ms: i64) -> ListeningInsights {
    const DAY_MS: i64 = 86_400_000;
    let week = build_period_stats(store, Some(now_ms - 7 * DAY_MS), now_ms);
    let month = build_period_stats(store, Some(now_ms - 30 * DAY_MS), now_ms);
    let all_time = build_period_stats(store, None, now_ms);

    let mut today_ms = 0i64;
    let mut active_days: HashSet<chrono::NaiveDate> = HashSet::new();
    let today_date = Local
        .timestamp_millis_opt(now_ms)
        .single()
        .unwrap_or_else(Local::now)
        .date_naive();

    for ev in &store.events {
        if ev.played_at > now_ms {
            continue;
        }
        let Some(dt) = Local.timestamp_millis_opt(ev.played_at).single() else { continue };
        let date = dt.date_naive();
        if date == today_date {
            today_ms += if ev.play_time > 0 {
                ev.play_time
            } else {
                store.songs.get(&ev.song_id).and_then(|s| s.item.duration).unwrap_or(200).max(0) * 1000
            };
        }
        if ev.played_at >= now_ms - 30 * DAY_MS {
            active_days.insert(date);
        }
    }

    // count consecutive local days ending today (or yesterday if nothing played yet today)
    let mut streak_days = 0usize;
    let start_day = if active_days.contains(&today_date) {
        Some(today_date)
    } else {
        today_date.pred_opt().filter(|d| active_days.contains(d))
    };
    if let Some(mut day) = start_day {
        let mut all_dates: HashSet<chrono::NaiveDate> = active_days.clone();
        for ev in &store.events {
            if ev.played_at <= now_ms {
                if let Some(dt) = Local.timestamp_millis_opt(ev.played_at).single() {
                    all_dates.insert(dt.date_naive());
                }
            }
        }
        while all_dates.contains(&day) {
            streak_days += 1;
            let Some(prev) = day.pred_opt() else { break };
            day = prev;
        }
    }

    ListeningInsights {
        streak_days,
        active_days_30d: active_days.len(),
        today_minutes: (today_ms / 60_000) as usize,
        week,
        month,
        all_time,
    }
}

pub const SMART_PLAYLIST_PREFIX: &str = "smart:";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SmartPlaylistKind {
    RecentlyAdded,
    TopThisMonth,
    NeverPlayed,
    LosslessLocal,
    OfflineReady,
}

impl SmartPlaylistKind {
    pub const ALL: [Self; 5] = [
        Self::RecentlyAdded,
        Self::TopThisMonth,
        Self::NeverPlayed,
        Self::LosslessLocal,
        Self::OfflineReady,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Self::RecentlyAdded => "smart:recently-added",
            Self::TopThisMonth => "smart:top-month",
            Self::NeverPlayed => "smart:never-played",
            Self::LosslessLocal => "smart:lossless",
            Self::OfflineReady => "smart:offline",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.id() == id)
    }

    pub const fn title(self) -> &'static str {
        match self {
            Self::RecentlyAdded => "Recently added",
            Self::TopThisMonth => "Top this month",
            Self::NeverPlayed => "Never played",
            Self::LosslessLocal => "Lossless & FLAC",
            Self::OfflineReady => "Ready offline",
        }
    }

    pub const fn subtitle(self) -> &'static str {
        match self {
            Self::RecentlyAdded => "Latest liked & saved tracks",
            Self::TopThisMonth => "Most played in 30 days",
            Self::NeverPlayed => "Songs in your library with 0 plays",
            Self::LosslessLocal => "Local FLAC, ALAC & WAV files",
            Self::OfflineReady => "Downloaded for offline playback",
        }
    }

    pub const fn icon(self) -> &'static str {
        match self {
            Self::RecentlyAdded => "clock",
            Self::TopThisMonth => "chart",
            Self::NeverPlayed => "music",
            Self::LosslessLocal => "graphicEq",
            Self::OfflineReady => "download",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AddToPlaylistReport {
    pub added: usize,
    pub skipped_duplicates: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryDoctorReport {
    pub duplicate_entries: usize,
    pub affected_playlists: usize,
    pub dangling_song_refs: usize,
    pub missing_local_files: usize,
    pub empty_folders: usize,
}

impl LibraryDoctorReport {
    pub const fn total_issues(&self) -> usize {
        self.duplicate_entries + self.dangling_song_refs + self.missing_local_files + self.empty_folders
    }
}

fn normalize_dedupe_part(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

fn song_dedupe_key(song: &SongItem) -> Option<String> {
    let title = normalize_dedupe_part(&song.title);
    let artist = song
        .artists
        .first()
        .map(|a| normalize_dedupe_part(&a.name))
        .unwrap_or_default();
    if title.is_empty() || artist.is_empty() {
        return None;
    }
    Some(format!("{title}|{artist}"))
}

fn inspect_library_health(store: &StoreData) -> LibraryDoctorReport {
    let mut report = LibraryDoctorReport::default();
    for p in &store.playlists {
        let mut seen_ids: HashSet<&str> = HashSet::new();
        let mut seen_keys: HashSet<String> = HashSet::new();
        let mut dup_here = 0usize;
        for sid in &p.song_ids {
            let Some(entry) = store.songs.get(sid) else {
                report.dangling_song_refs += 1;
                continue;
            };
            let key = song_dedupe_key(&entry.item);
            if !seen_ids.insert(sid.as_str()) || key.as_ref().is_some_and(|k| !seen_keys.insert(k.clone())) {
                dup_here += 1;
            }
        }
        if dup_here > 0 {
            report.duplicate_entries += dup_here;
            report.affected_playlists += 1;
        }
    }
    report.dangling_song_refs += store.liked_order.iter().filter(|sid| !store.songs.contains_key(*sid)).count();
    report.missing_local_files = store
        .settings
        .local_files
        .iter()
        .filter(|p| !Path::new(p).exists())
        .count();
    let valid_playlists: HashSet<&str> = store
        .playlists
        .iter()
        .map(|p| p.id.as_str())
        .chain(store.saved_collections.iter().map(|c| c.id.as_str()))
        .collect();
    report.empty_folders = store
        .playlist_folders
        .iter()
        .filter(|f| !f.playlist_ids.iter().any(|id| valid_playlists.contains(id.as_str())))
        .count();
    report
}

fn prune_playlist_from_folders(store: &mut StoreData, playlist_id: &str) -> bool {
    let mut changed = false;
    for folder in &mut store.playlist_folders {
        let before = folder.playlist_ids.len();
        folder.playlist_ids.retain(|id| id != playlist_id);
        if folder.playlist_ids.len() != before {
            changed = true;
        }
    }
    changed
}

fn ordered_liked_ids(store: &StoreData) -> Vec<String> {
    let mut liked: Vec<&LibrarySong> = store.songs.values().filter(|s| s.liked_at.is_some()).collect();
    if store.liked_order.is_empty() {
        liked.sort_by(|a, b| b.liked_at.cmp(&a.liked_at));
        return liked.into_iter().map(|s| s.item.id.clone()).collect();
    }
    let known: HashSet<&str> = store.liked_order.iter().map(String::as_str).collect();
    let mut fresh: Vec<&LibrarySong> = liked.iter().copied().filter(|s| !known.contains(s.item.id.as_str())).collect();
    fresh.sort_by(|a, b| b.liked_at.cmp(&a.liked_at));
    let mut out: Vec<String> = Vec::with_capacity(liked.len());
    let mut seen: HashSet<&str> = HashSet::with_capacity(liked.len());
    for s in fresh {
        if seen.insert(s.item.id.as_str()) {
            out.push(s.item.id.clone());
        }
    }
    for id in &store.liked_order {
        if store.songs.get(id).is_some_and(|s| s.liked_at.is_some()) && seen.insert(id.as_str()) {
            out.push(id.clone());
        }
    }
    out
}
