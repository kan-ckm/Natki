mod backup;
mod devices;
mod doctor;
mod follows;
mod playlists;
mod shared;
mod shared_covers;
pub use shared::PhoneSynced;
mod sign_ins;
mod stats;
#[cfg(test)]
mod tests;

use doctor::*;
use playlists::*;
use stats::*;

use crate::link::marks::Marks;
use crate::lyrics::models::LyricsProvider;
use crate::storage::{self, LoadState, WriteOptions};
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
    // what was last said about everything a paired phone shares, empty without one
    #[serde(default, skip_serializing_if = "Marks::is_off")]
    marks: Marks,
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

// something about the library file the user should hear about
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LibraryNotice {
    RestoredBackup,
    PartlyRead,
    Damaged,
    Unreadable,
    SaveFailed,
}

impl LibraryNotice {
    pub fn message(self) -> &'static str {
        match self {
            Self::RestoredBackup => "Your library file was damaged, so Natki restored the last good copy.",
            Self::PartlyRead => "Some library entries couldn't be read. The original file was kept.",
            Self::Damaged => "Your library file was damaged and had no backup. The damaged file was kept.",
            Self::Unreadable => "Natki can't open your library file, so changes won't be saved. Restart Natki to try again.",
            Self::SaveFailed => "Couldn't save your library. Check there's space on this computer.",
        }
    }
}

type NoticeHandler = Box<dyn Fn(LibraryNotice) + Send + Sync>;

// what the file on disk is known to hold, so memory is only ever replaced by something newer
#[derive(Default)]
struct DiskState {
    // the file's time and size when memory last matched it
    stamp: Option<(std::time::SystemTime, u64)>,
    // the file is there but unreadable, and saving would destroy it
    blocked: bool,
    // memory has changes the file doesn't
    unsaved: bool,
    pending_notice: Option<LibraryNotice>,
    on_notice: Option<NoticeHandler>,
}

impl DiskState {
    fn notify(&mut self, notice: LibraryNotice) {
        match &self.on_notice {
            Some(tell) => tell(notice),
            None => self.pending_notice = Some(notice),
        }
    }
}

fn file_stamp(path: &Path) -> Option<(std::time::SystemTime, u64)> {
    let meta = fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

// the saved preferences straight from the open profile's file, for what has to be known before the library itself opens
pub fn saved_prefs() -> Option<serde_json::Value> {
    prefs_in(&crate::profiles::active_data_dir().join("Library.json"))
}

fn prefs_in(path: &Path) -> Option<serde_json::Value> {
    #[derive(Deserialize)]
    struct Settings {
        prefs: serde_json::Value,
    }
    // everything else in the file is skipped over without being built
    #[derive(Deserialize)]
    struct Peek {
        settings: Settings,
    }
    [path.to_path_buf(), storage::backup_path(path)]
        .iter()
        .find_map(|p| serde_json::from_slice::<Peek>(&fs::read(p).ok()?).ok())
        .map(|peek| peek.settings.prefs)
}

pub struct Library {
    path: PathBuf,
    data: RwLock<StoreData>,
    disk: std::sync::Mutex<DiskState>,
    // none until the keyring is ready, and then the settings below have no sign-ins in them
    sign_ins: std::sync::Mutex<Option<sign_ins::SignIns>>,
}

impl Library {
    // the open profile's library, and the first profile's is where it always was
    pub fn new() -> Arc<Self> {
        let dir = crate::profiles::active_data_dir();
        Self::open(dir.join("Library.json"))
    }

    // opens a library at a specific path without touching the user's real store
    pub fn open(path: PathBuf) -> Arc<Self> {
        // taken before reading, so a change made in between is still noticed by the next reload
        let stamp = file_stamp(&path);
        let (data, state) = storage::load_json::<StoreData>(&path, storage::salvage);
        let pending_notice = match &state {
            LoadState::Missing | LoadState::Clean => None,
            LoadState::Salvaged { .. } => Some(LibraryNotice::PartlyRead),
            LoadState::FromBackup => Some(LibraryNotice::RestoredBackup),
            LoadState::Lost { .. } => Some(LibraryNotice::Damaged),
            LoadState::Blocked => Some(LibraryNotice::Unreadable),
        };
        let disk = DiskState {
            stamp: stamp.filter(|_| state == LoadState::Clean),
            blocked: state == LoadState::Blocked,
            pending_notice,
            ..DiskState::default()
        };

        Arc::new(Self {
            path,
            data: RwLock::new(data),
            disk: std::sync::Mutex::new(disk),
            sign_ins: std::sync::Mutex::default(),
        })
    }

    fn disk(&self) -> std::sync::MutexGuard<'_, DiskState> {
        self.disk.lock().unwrap_or_else(|e| e.into_inner())
    }

    // hears about trouble with the library file, including any found while opening it
    pub fn on_notice(&self, tell: impl Fn(LibraryNotice) + Send + Sync + 'static) {
        let mut disk = self.disk();
        if let Some(notice) = disk.pending_notice.take() {
            tell(notice);
        }
        disk.on_notice = Some(Box::new(tell));
    }

    // picks up what another app wrote to the library, and costs nothing when the file is the one this app saved
    pub async fn reload(&self) {
        // held while reading, or a like saved in between would be undone by the older copy just read
        let mut data = self.data.write().await;
        let stamp = file_stamp(&self.path);
        {
            let disk = self.disk();
            // memory is ahead of the file here, and reading it back would throw those changes away
            if disk.blocked || disk.unsaved || stamp.is_none() || disk.stamp == stamp {
                return;
            }
        }
        let Some(parsed) = fs::read(&self.path).ok().and_then(|raw| serde_json::from_slice::<StoreData>(&raw).ok()) else {
            return;
        };
        *data = parsed;
        self.disk().stamp = stamp;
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
        let mut disk = self.disk();
        if disk.blocked {
            return;
        }
        match storage::write_json(&self.path, store, WriteOptions::PRIVATE_BACKED_UP) {
            Ok(()) => {
                disk.stamp = file_stamp(&self.path);
                disk.unsaved = false;
            }
            Err(_) => {
                // told once, not on every song, until saving works again
                if !std::mem::replace(&mut disk.unsaved, true) {
                    disk.notify(LibraryNotice::SaveFailed);
                }
            }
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
            store.marks.unliked(&song.id, now);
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
        let _ = storage::write_json(&path, pending, WriteOptions::PLAIN);
    }

    // a song the app closed in the middle of last time, counted now as the listen it was
    pub async fn finish_pending_listen(&self) {
        // it couldn't be saved now, so it waits for a start that can
        if self.disk().blocked {
            return;
        }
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
                        store.marks.unliked(id, now);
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
            for id in created_playlist_ids {
                store.marks.deleted_everywhere(id, now);
            }
            reverted += before_pl.saturating_sub(store.playlists.len());

            for (pid, sids) in added_to_playlists {
                if let Some(p) = store.playlists.iter_mut().find(|p| p.id == *pid) {
                    let remove_set: HashSet<&str> = sids.iter().map(String::as_str).collect();
                    let before = p.song_ids.len();
                    p.song_ids.retain(|sid| !remove_set.contains(sid.as_str()));
                    reverted += before.saturating_sub(p.song_ids.len());
                    for sid in sids {
                        store.marks.taken_out(pid, sid, now);
                    }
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
        self.with_sign_ins(&self.data.read().await.settings)
    }

    pub async fn update_settings(&self, settings: AppSettings) -> AppSettings {
        let mut store = self.data.write().await;
        store.settings = self.without_sign_ins(settings.clone());
        self.save(&store).await;
        settings
    }

    pub fn store_size_bytes(&self) -> u64 {
        fs::metadata(&self.path).map(|m| m.len()).unwrap_or(0)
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

    // saves or clears a per-song lyrics timing offset in milliseconds
    pub async fn set_lyrics_offset(&self, song_id: &str, offset_ms: i32) {
        let clamped = offset_ms.clamp(-15_000, 15_000);
        let mut store = self.data.write().await;
        if clamped == 0 {
            store.lyrics_offsets.remove(song_id);
        } else {
            store.lyrics_offsets.insert(song_id.to_string(), clamped);
        }
        store.marks.see_offset(song_id, clamped, Self::now_ms());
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
