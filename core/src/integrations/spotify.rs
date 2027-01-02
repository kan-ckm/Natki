// Spotify sync: atomic local store (SpotifySync.json), OAuth 2.0 PKCE, Web API client (/tracks -> /items fallback),
// public link importer, Exportify CSV/JSON importer, and 5-tier TrackMatcher adapted from realidkroo/Mochy-Music.

use crate::integrations::shared::{AccountCard, KnownList, LeftOut, Shares, SignedIn};
use crate::integrations::sign_in::Renewed;
use crate::secrets::SealedFile;
use crate::youtube::innertube::InnerTube;
use crate::youtube::models::SongItem;
use crate::youtube::search::fold_phrase;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use regex::Regex;
use ring::digest::{digest, SHA256};
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use url::Url;

pub const REDIRECT_URI: &str = "http://127.0.0.1:47805/callback";
pub const CALLBACK_PORT: u16 = 47805;
pub const DASHBOARD_URL: &str = "https://developer.spotify.com/dashboard";
pub const AUTO_SYNC_COOLDOWN_SECS: i64 = 300;
pub const LIKED_COLLECTION_ID: &str = "spotify:liked";
const STORE_FILE: &str = "SpotifySync.json";
// signs in as the user, so it is sealed on disk
const SECRET_FIELDS: &[&str] = &["refreshToken", "accessToken", "spDc"];
const SCOPES: &str = "user-read-private user-library-read playlist-read-private playlist-read-collaborative";
pub const BROWSER_UA: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

pub use super::matcher::{
    find_candidates, match_track_uncached, normalize_title, score_candidate,
    MatchedTrack, SpotifyTrack, UnmatchedTrack, LOW_CONFIDENCE_THRESHOLD,
};
#[cfg(test)]
use super::matcher::make_matched;


fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SpotifyConfig {
    #[serde(default)]
    pub client_id: String,
    #[serde(default = "default_true")]
    pub sync_liked: bool,
    #[serde(default = "default_true")]
    pub sync_playlists: bool,
    #[serde(default)]
    pub auto_sync_on_start: bool,
    #[serde(default)]
    pub auto_download_synced: bool,
    // None means sync all playlists; Some(ids) restricts sync to those Spotify playlist IDs
    #[serde(default)]
    pub selected_playlists: Option<Vec<String>>,
    // Spotify track source_ids unchecked by the user (skipped in Liked Songs and Playlists sync)
    #[serde(default)]
    pub excluded_tracks: Vec<String>,
    // the phone brings followed artists along with the lists, the desktop has a button for them
    #[serde(default)]
    pub sync_artists: bool,
}

impl Default for SpotifyConfig {
    fn default() -> Self {
        Self {
            client_id: String::new(),
            sync_liked: true,
            sync_playlists: true,
            auto_sync_on_start: false,
            auto_download_synced: false,
            selected_playlists: None,
            excluded_tracks: Vec::new(),
            sync_artists: false,
        }
    }
}

impl SpotifyConfig {
    pub fn is_playlist_selected(&self, playlist_id: &str) -> bool {
        match &self.selected_playlists {
            None => true,
            Some(ids) => ids.iter().any(|id| id == playlist_id),
        }
    }

    pub fn is_track_excluded(&self, source_id: &str) -> bool {
        self.excluded_tracks.iter().any(|id| id == source_id)
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncedPlaylist {
    #[serde(default)]
    pub spotify_id: String,
    #[serde(default)]
    pub local_playlist_id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub snapshot_id: String,
    #[serde(default)]
    pub cover_url: Option<String>,
    #[serde(default)]
    pub last_synced_at: i64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UndoBatch {
    #[serde(default)]
    pub liked_ids: Vec<String>,
    #[serde(default)]
    pub created_playlist_ids: Vec<String>,
    #[serde(default)]
    pub added_to_playlists: Vec<(String, Vec<String>)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub followed_artist_ids: Vec<String>,
}

impl UndoBatch {
    pub fn is_empty(&self) -> bool {
        self.liked_ids.is_empty() && self.created_playlist_ids.is_empty() && self.added_to_playlists.iter().all(|(_, ids)| ids.is_empty()) && self.followed_artist_ids.is_empty()
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SavedPathfinderQuery {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub hash: String,
    #[serde(default = "default_pathfinder_url")]
    pub url: String,
    #[serde(default = "default_true")]
    pub post: bool,
}

fn default_pathfinder_url() -> String {
    "https://api-partner.spotify.com/pathfinder/v2/query".to_string()
}

// credentials captured by the short-lived embedded webview sign-in subprocess
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebSessionCapture {
    #[serde(default)]
    pub access_token: Option<String>,
    #[serde(default)]
    pub sp_dc: Option<String>,
    #[serde(default)]
    pub client_token: Option<String>,
    #[serde(default)]
    pub client_id: Option<String>,
    #[serde(default)]
    pub client_version: Option<String>,
    #[serde(default)]
    pub app_platform: Option<String>,
    #[serde(default)]
    pub app_version: Option<String>,
    #[serde(default)]
    pub pathfinder_queries: HashMap<String, SavedPathfinderQuery>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SpotifyStoreData {
    #[serde(flatten)]
    config: SpotifyConfig,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    access_token: Option<String>,
    #[serde(default)]
    sp_dc: Option<String>,
    #[serde(default)]
    client_token: Option<String>,
    #[serde(default)]
    web_client_id: Option<String>,
    #[serde(default)]
    client_version: Option<String>,
    #[serde(default)]
    app_platform: Option<String>,
    #[serde(default)]
    app_version: Option<String>,
    #[serde(default)]
    pathfinder_queries: HashMap<String, SavedPathfinderQuery>,
    #[serde(default)]
    expires_at_unix: i64,
    #[serde(default)]
    user_id: Option<String>,
    #[serde(default)]
    display_name: Option<String>,
    #[serde(default)]
    last_synced_at: Option<i64>,
    #[serde(default)]
    needs_reconnect: bool,
    #[serde(default)]
    track_map: HashMap<String, MatchedTrack>,
    #[serde(default)]
    playlist_map: HashMap<String, SyncedPlaylist>,
    #[serde(default)]
    last_undo: Option<UndoBatch>,
    #[serde(default)]
    unmatched: Vec<UnmatchedTrack>,
    #[serde(default)]
    cached_playlists: Vec<SpotifyPlaylistMeta>,
    #[serde(default)]
    signed_in_at: i64,
    #[serde(default)]
    signed_out_at: i64,
    #[serde(default)]
    left_out_at: i64,
}

// token-free snapshot safe to send to the UI
#[derive(Clone, Debug, Default)]
pub struct SpotifySnapshot {
    pub connected: bool,
    pub needs_reconnect: bool,
    pub display_name: Option<String>,
    pub config: SpotifyConfig,
    pub matched_count: usize,
    pub playlist_count: usize,
    pub last_synced_at: Option<i64>,
    pub has_undo: bool,
    pub unmatched: Vec<UnmatchedTrack>,
    pub cached_playlists: Vec<SpotifyPlaylistMeta>,
}

#[derive(Clone, Debug)]
pub struct TokenResponse {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_in: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpotifyPlaylistMeta {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub snapshot_id: String,
    #[serde(default)]
    pub tracks_total: usize,
    #[serde(default)]
    pub cover_url: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpotifyLinkKind {
    Playlist,
    Album,
    Track,
}

impl SpotifyLinkKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Playlist => "playlist",
            Self::Album => "album",
            Self::Track => "track",
        }
    }
}

const RENEW_AGAIN_AFTER: Duration = Duration::from_secs(60);

// opens spotify's player unseen with that sp_dc cookie and listens as sign_in::Renewal says. each app has its own web view for it
pub type OpenPlayerFn = Arc<dyn Fn(String) -> Pin<Box<dyn Future<Output = Result<Renewed, String>> + Send>> + Send + Sync>;

#[derive(Default)]
struct TokenRenewal {
    player: OnceLock<OpenPlayerFn>,
    // held while the player is open, so there is only ever one
    failed_at: tokio::sync::Mutex<Option<Instant>>,
}

#[derive(Clone)]
pub struct SpotifyStore {
    file: Arc<SealedFile>,
    data: Arc<Mutex<SpotifyStoreData>>,
    renewal: Arc<TokenRenewal>,
}

impl Shares for SpotifyStore {
    fn card(&self) -> AccountCard {
        let data = self.data.lock().unwrap_or_else(|e| e.into_inner());
        AccountCard {
            signed_in: (Self::has_session(&data) && data.sp_dc.is_some()).then(|| SignedIn {
                at: data.signed_in_at,
                name: data.display_name.clone(),
                // a token is over within the hour and nobody can see when, so the other device gets its own
                session: serde_json::to_value(WebSessionCapture { access_token: None, ..Self::session_of(&data) }).unwrap_or_default(),
            }),
            lists: data.playlist_map.values().cloned().map(KnownList::from).collect(),
            left_out: LeftOut { at: data.left_out_at, songs: data.config.excluded_tracks.clone() },
            signed_out_at: data.signed_out_at,
        }
    }

    fn take(&self, news: AccountCard) {
        let mut data = self.data.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(theirs) = news.signed_in {
            if let Ok(session) = serde_json::from_value(theirs.session) {
                Self::drop_session(&mut data);
                Self::keep_session(&mut data, session, theirs.name, theirs.at);
            }
        }
        for list in news.lists {
            data.playlist_map.insert(list.id.clone(), list.into());
        }
        if news.left_out != LeftOut::default() {
            data.left_out_at = news.left_out.at;
            data.config.excluded_tracks = news.left_out.songs;
        }
        self.save_locked(&data);
    }
}

impl SpotifyStore {
    pub fn open(data_dir: &Path) -> Self {
        let (file, data) = SealedFile::load(data_dir.join(STORE_FILE), SECRET_FIELDS);
        Self { file: Arc::new(file), data: Arc::new(Mutex::new(data)), renewal: Arc::default() }
    }

    pub fn now_unix() -> i64 {
        SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
    }

    fn save_locked(&self, data: &SpotifyStoreData) {
        let _ = self.file.save(data);
    }

    fn has_session(data: &SpotifyStoreData) -> bool {
        let has_cred = data.sp_dc.as_deref().is_some_and(|t| !t.is_empty())
            || data.access_token.as_deref().is_some_and(|t| !t.is_empty())
            || data.refresh_token.as_deref().is_some_and(|t| !t.is_empty());
        has_cred && !data.needs_reconnect
    }

    pub fn snapshot(&self) -> SpotifySnapshot {
        let data = self.data.lock().unwrap_or_else(|e| e.into_inner());
        SpotifySnapshot {
            connected: Self::has_session(&data),
            needs_reconnect: data.needs_reconnect,
            display_name: data.display_name.clone(),
            config: data.config.clone(),
            matched_count: data.track_map.len(),
            playlist_count: data.playlist_map.len(),
            last_synced_at: data.last_synced_at,
            has_undo: data.last_undo.as_ref().is_some_and(|u| !u.is_empty()),
            unmatched: data.unmatched.clone(),
            cached_playlists: data.cached_playlists.clone(),
        }
    }

    pub fn set_cached_playlists(&self, playlists: Vec<SpotifyPlaylistMeta>) {
        let mut data = self.data.lock().unwrap_or_else(|e| e.into_inner());
        data.cached_playlists = playlists;
        self.save_locked(&data);
    }

    pub fn config(&self) -> SpotifyConfig {
        self.data.lock().unwrap_or_else(|e| e.into_inner()).config.clone()
    }

    pub fn save_config(&self, config: SpotifyConfig) {
        let mut data = self.data.lock().unwrap_or_else(|e| e.into_inner());
        if data.config.excluded_tracks != config.excluded_tracks {
            data.left_out_at = Self::now_unix();
        }
        data.config = SpotifyConfig { client_id: config.client_id.trim().to_string(), ..config };
        self.save_locked(&data);
    }

    pub fn set_tokens(&self, tokens: &TokenResponse, user: Option<(String, String)>) {
        let mut data = self.data.lock().unwrap_or_else(|e| e.into_inner());
        data.access_token = Some(tokens.access_token.clone());
        if let Some(ref rt) = tokens.refresh_token {
            if !rt.is_empty() {
                data.refresh_token = Some(rt.clone());
            }
        }
        data.expires_at_unix = Self::now_unix() + tokens.expires_in.max(60);
        data.needs_reconnect = false;
        if let Some((uid, name)) = user {
            data.user_id = Some(uid);
            data.display_name = Some(name);
        }
        self.save_locked(&data);
    }

    pub fn set_web_session(&self, cap: WebSessionCapture, display_name: Option<String>) {
        let mut data = self.data.lock().unwrap_or_else(|e| e.into_inner());
        Self::keep_session(&mut data, cap, display_name, Self::now_unix());
        self.save_locked(&data);
    }

    fn keep_session(data: &mut SpotifyStoreData, cap: WebSessionCapture, display_name: Option<String>, at: i64) {
        if let Some(tok) = cap.access_token.filter(|s| s.len() >= 20) {
            data.access_token = Some(tok);
            data.expires_at_unix = Self::now_unix() + 3300;
        }
        if let Some(cookie) = cap.sp_dc.filter(|s| s.len() >= 16) {
            data.sp_dc = Some(cookie);
        }
        if let Some(ct) = cap.client_token.filter(|s| !s.trim().is_empty()) {
            data.client_token = Some(ct);
        }
        if let Some(cid) = cap.client_id.filter(|s| !s.trim().is_empty()) {
            data.web_client_id = Some(cid);
        }
        if let Some(cv) = cap.client_version.filter(|s| !s.trim().is_empty()) {
            data.client_version = Some(cv);
        }
        if let Some(ap) = cap.app_platform.filter(|s| !s.trim().is_empty()) {
            data.app_platform = Some(ap);
        }
        if let Some(av) = cap.app_version.filter(|s| !s.trim().is_empty()) {
            data.app_version = Some(av);
        }
        for (k, v) in cap.pathfinder_queries {
            data.pathfinder_queries.insert(k, v);
        }
        if let Some(name) = display_name.filter(|s| !s.trim().is_empty()) {
            data.display_name = Some(name);
        }
        data.needs_reconnect = false;
        data.signed_in_at = at;
    }

    pub fn web_session(&self) -> WebSessionCapture {
        Self::session_of(&self.data.lock().unwrap_or_else(|e| e.into_inner()))
    }

    fn session_of(data: &SpotifyStoreData) -> WebSessionCapture {
        WebSessionCapture {
            access_token: data.access_token.clone(),
            sp_dc: data.sp_dc.clone(),
            client_token: data.client_token.clone(),
            client_id: data.web_client_id.clone(),
            client_version: data.client_version.clone(),
            app_platform: data.app_platform.clone(),
            app_version: data.app_version.clone(),
            pathfinder_queries: data.pathfinder_queries.clone(),
        }
    }

    pub fn use_player(&self, open: OpenPlayerFn) {
        let _ = self.renewal.player.set(open);
    }

    // the same sign-in goes on with new tokens
    fn renewed(&self, found: WebSessionCapture) {
        let mut data = self.data.lock().unwrap_or_else(|e| e.into_inner());
        let signed_in_at = data.signed_in_at;
        Self::keep_session(&mut data, WebSessionCapture { sp_dc: None, ..found }, None, signed_in_at);
        self.save_locked(&data);
    }

    pub fn update_web_token(&self, access_token: String, client_id: Option<String>) {
        let mut data = self.data.lock().unwrap_or_else(|e| e.into_inner());
        data.access_token = Some(access_token);
        data.expires_at_unix = Self::now_unix() + 3300;
        if let Some(cid) = client_id.filter(|s| !s.trim().is_empty()) {
            data.web_client_id = Some(cid);
        }
        data.needs_reconnect = false;
        self.save_locked(&data);
    }

    pub fn update_client_token(&self, ct: String) {
        let mut data = self.data.lock().unwrap_or_else(|e| e.into_inner());
        data.client_token = Some(ct);
        self.save_locked(&data);
    }

    pub fn update_client_version(&self, ver: String) {
        let mut data = self.data.lock().unwrap_or_else(|e| e.into_inner());
        data.client_version = Some(ver);
        self.save_locked(&data);
    }

    pub fn set_display_name(&self, name: String) {
        let mut data = self.data.lock().unwrap_or_else(|e| e.into_inner());
        data.display_name = Some(name);
        self.save_locked(&data);
    }

    // inserts discovered persisted-query hashes without overwriting live-captured queries
    pub fn merge_pathfinder_queries(&self, queries: HashMap<String, SavedPathfinderQuery>) -> usize {
        if queries.is_empty() {
            return 0;
        }
        let mut data = self.data.lock().unwrap_or_else(|e| e.into_inner());
        let mut added = 0usize;
        for (k, v) in queries {
            if !data.pathfinder_queries.contains_key(&k) {
                data.pathfinder_queries.insert(k, v);
                added += 1;
            }
        }
        if added > 0 {
            self.save_locked(&data);
        }
        added
    }

    pub fn disconnect(&self) {
        let mut data = self.data.lock().unwrap_or_else(|e| e.into_inner());
        Self::drop_session(&mut data);
        data.signed_out_at = Self::now_unix();
        self.save_locked(&data);
    }

    fn drop_session(data: &mut SpotifyStoreData) {
        data.access_token = None;
        data.refresh_token = None;
        data.sp_dc = None;
        data.client_token = None;
        data.web_client_id = None;
        data.client_version = None;
        data.app_platform = None;
        data.app_version = None;
        data.pathfinder_queries.clear();
        data.expires_at_unix = 0;
        data.user_id = None;
        data.display_name = None;
        data.needs_reconnect = false;
        data.cached_playlists.clear();
    }

    pub fn mark_needs_reconnect(&self) {
        let mut data = self.data.lock().unwrap_or_else(|e| e.into_inner());
        data.access_token = None;
        data.expires_at_unix = 0;
        data.needs_reconnect = true;
        self.save_locked(&data);
    }

    pub fn known_source_ids(&self) -> HashSet<String> {
        self.data.lock().unwrap_or_else(|e| e.into_inner()).track_map.keys().cloned().collect()
    }

    pub fn get_match(&self, source_id: &str) -> Option<MatchedTrack> {
        self.data.lock().unwrap_or_else(|e| e.into_inner()).track_map.get(source_id).cloned()
    }

    // pinned matches chosen by the user are never overwritten by automatic re-matching
    pub fn put_match(&self, source_id: String, matched: MatchedTrack) {
        let mut data = self.data.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(existing) = data.track_map.get(&source_id) {
            if existing.pinned && !matched.pinned {
                return;
            }
        }
        data.track_map.insert(source_id, matched);
        self.save_locked(&data);
    }

    pub fn put_match_deferred(&self, source_id: String, matched: MatchedTrack) {
        let mut data = self.data.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(existing) = data.track_map.get(&source_id) {
            if existing.pinned && !matched.pinned {
                return;
            }
        }
        data.track_map.insert(source_id, matched);
    }

    pub fn flush(&self) {
        let data = self.data.lock().unwrap_or_else(|e| e.into_inner());
        self.save_locked(&data);
    }

    pub fn pin_match(&self, source_id: String, song: SongItem) {
        let mut data = self.data.lock().unwrap_or_else(|e| e.into_inner());
        data.unmatched.retain(|u| u.source_id != source_id);
        data.track_map.insert(
            source_id,
            MatchedTrack {
                video_id: song.id.clone(),
                song,
                confidence: 1.0,
                pinned: true,
                matched_at: Self::now_unix(),
            },
        );
        self.save_locked(&data);
    }

    pub fn playlist_entry(&self, spotify_id: &str) -> Option<SyncedPlaylist> {
        self.data.lock().unwrap_or_else(|e| e.into_inner()).playlist_map.get(spotify_id).cloned()
    }

    pub fn synced_local_playlist_ids(&self) -> std::collections::HashSet<String> {
        self.data
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .playlist_map
            .values()
            .map(|e| e.local_playlist_id.clone())
            .collect()
    }

    pub fn put_playlist(&self, entry: SyncedPlaylist) {
        let mut data = self.data.lock().unwrap_or_else(|e| e.into_inner());
        data.playlist_map.insert(entry.spotify_id.clone(), entry);
        self.save_locked(&data);
    }

    pub fn record_sync_result(&self, unmatched: Vec<UnmatchedTrack>, undo: Option<UndoBatch>, now_unix: i64) {
        let mut data = self.data.lock().unwrap_or_else(|e| e.into_inner());
        data.last_synced_at = Some(now_unix);
        data.unmatched = unmatched;
        if let Some(u) = undo.filter(|b| !b.is_empty()) {
            data.last_undo = Some(u);
        }
        self.save_locked(&data);
    }

    pub fn take_undo(&self) -> Option<UndoBatch> {
        let mut data = self.data.lock().unwrap_or_else(|e| e.into_inner());
        let batch = data.last_undo.take()?;
        let removed: HashSet<&str> = batch.created_playlist_ids.iter().map(String::as_str).collect();
        data.playlist_map.retain(|_, p| !removed.contains(p.local_playlist_id.as_str()));
        self.save_locked(&data);
        Some(batch)
    }

    pub fn clear_unmatched(&self) {
        let mut data = self.data.lock().unwrap_or_else(|e| e.into_inner());
        data.unmatched.clear();
        self.save_locked(&data);
    }

    pub fn should_auto_sync(&self, now_unix: i64) -> bool {
        let data = self.data.lock().unwrap_or_else(|e| e.into_inner());
        if !Self::has_session(&data) || !data.config.auto_sync_on_start {
            return false;
        }
        data.last_synced_at.is_none_or(|last| now_unix.saturating_sub(last) >= AUTO_SYNC_COOLDOWN_SECS)
    }

    fn has_sp_dc(&self) -> bool {
        self.data.lock().unwrap_or_else(|e| e.into_inner()).sp_dc.as_deref().is_some_and(|s| !s.is_empty())
    }

    fn token_state(&self) -> (String, Option<String>, Option<String>, i64) {
        let data = self.data.lock().unwrap_or_else(|e| e.into_inner());
        (data.config.client_id.clone(), data.access_token.clone(), data.refresh_token.clone(), data.expires_at_unix)
    }
}

// --- OAuth 2.0 PKCE ---

pub fn new_playlist_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

pub fn pkce_challenge(verifier: &str) -> String {
    let hash = digest(&SHA256, verifier.as_bytes());
    URL_SAFE_NO_PAD.encode(hash.as_ref())
}

pub fn pkce_pair() -> Result<(String, String, String), String> {
    let rng = SystemRandom::new();
    let mut verifier_bytes = [0u8; 48];
    let mut state_bytes = [0u8; 24];
    rng.fill(&mut verifier_bytes).map_err(|_| "Couldn't generate OAuth randomness.".to_string())?;
    rng.fill(&mut state_bytes).map_err(|_| "Couldn't generate OAuth state.".to_string())?;
    let verifier = URL_SAFE_NO_PAD.encode(verifier_bytes);
    let challenge = pkce_challenge(&verifier);
    let state = URL_SAFE_NO_PAD.encode(state_bytes);
    Ok((verifier, challenge, state))
}

pub fn authorize_url(client_id: &str, challenge: &str, state: &str) -> Result<String, String> {
    let url = Url::parse_with_params(
        "https://accounts.spotify.com/authorize",
        [
            ("response_type", "code"),
            ("client_id", client_id.trim()),
            ("redirect_uri", REDIRECT_URI),
            ("code_challenge_method", "S256"),
            ("code_challenge", challenge),
            ("state", state),
            ("scope", SCOPES),
            ("show_dialog", "true"),
        ],
    )
    .map_err(|e| format!("Invalid Spotify authorization URL ({e})."))?;
    Ok(url.into())
}

// binds the loopback port before returning the listener so callers can open the browser with zero race
pub async fn bind_oauth_listener() -> Result<TcpListener, String> {
    TcpListener::bind(("127.0.0.1", CALLBACK_PORT))
        .await
        .map_err(|e| format!("Port {CALLBACK_PORT} is unavailable for Spotify login ({e})."))
}

pub async fn await_oauth_callback(listener: TcpListener, expected_state: &str, timeout: Duration) -> Result<String, String> {
    let (mut stream, _) = tokio::time::timeout(timeout, listener.accept())
        .await
        .map_err(|_| "Spotify sign-in timed out. Please try again.".to_string())?
        .map_err(|e| format!("Spotify callback listener failed ({e})."))?;

    let mut buf = [0u8; 8192];
    let n = tokio::time::timeout(Duration::from_secs(10), stream.read(&mut buf))
        .await
        .map_err(|_| "Timed out reading Spotify callback.".to_string())?
        .map_err(|e| format!("Couldn't read Spotify callback ({e})."))?;
    let request = String::from_utf8_lossy(&buf[..n]);
    let target = request
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .unwrap_or("/");
    let parsed = Url::parse(&format!("http://127.0.0.1{target}")).map_err(|_| "Malformed Spotify callback request.".to_string())?;
    let params: HashMap<String, String> = parsed.query_pairs().into_owned().collect();

    let (ok, message) = if let Some(err) = params.get("error") {
        (false, format!("Spotify sign-in was cancelled ({err})."))
    } else if params.get("state").map(String::as_str) != Some(expected_state) {
        (false, "Spotify sign-in failed state verification. Please try again.".to_string())
    } else if params.get("code").is_some_and(|c| !c.is_empty()) {
        (true, "Signed in! You can close this tab and return to Natki.".to_string())
    } else {
        (false, "Spotify callback did not include an authorization code.".to_string())
    };

    let body = format!(
        "<!doctype html><html><head><meta charset='utf-8'><title>Natki</title>\
         <style>body{{background:#111;color:#eee;font-family:system-ui,sans-serif;display:flex;align-items:center;justify-content:center;height:100vh;margin:0}}\
         div{{background:#1d1d1f;padding:28px 34px;border-radius:18px;max-width:420px;text-align:center}}</style></head>\
         <body><div><h2>{}</h2><p>{message}</p></div></body></html>",
        if ok { "Spotify connected" } else { "Spotify sign-in failed" }
    );
    let resp = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    );
    let _ = stream.write_all(resp.as_bytes()).await;
    let _ = stream.shutdown().await;
    drop(listener);

    if ok {
        Ok(params["code"].clone())
    } else {
        Err(message)
    }
}

pub async fn exchange_code(http: &reqwest::Client, client_id: &str, code: &str, verifier: &str) -> Result<TokenResponse, String> {
    let resp = http
        .post("https://accounts.spotify.com/api/token")
        .form(&[
            ("grant_type", "authorization_code"),
            ("client_id", client_id.trim()),
            ("code", code),
            ("redirect_uri", REDIRECT_URI),
            ("code_verifier", verifier),
        ])
        .send()
        .await
        .map_err(|e| format!("Couldn't reach Spotify token endpoint ({e})."))?;
    parse_token_response(resp).await
}

pub async fn refresh_access_token(http: &reqwest::Client, client_id: &str, refresh_token: &str) -> Result<TokenResponse, String> {
    let resp = http
        .post("https://accounts.spotify.com/api/token")
        .form(&[
            ("grant_type", "refresh_token"),
            ("client_id", client_id.trim()),
            ("refresh_token", refresh_token),
        ])
        .send()
        .await
        .map_err(|e| format!("Couldn't refresh Spotify session ({e})."))?;
    parse_token_response(resp).await
}

async fn parse_token_response(resp: reqwest::Response) -> Result<TokenResponse, String> {
    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        let detail = serde_json::from_str::<Value>(&body)
            .ok()
            .and_then(|v| {
                v.get("error_description")
                    .or_else(|| v.get("error"))
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .unwrap_or_else(|| format!("HTTP {}", status.as_u16()));
        return Err(detail);
    }
    let json: Value = serde_json::from_str(&body).map_err(|_| "Invalid JSON from Spotify token endpoint.".to_string())?;
    let access_token = json
        .get("access_token")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Spotify did not return an access token.".to_string())?
        .to_string();
    let refresh_token = json.get("refresh_token").and_then(Value::as_str).map(str::to_string);
    let expires_in = json.get("expires_in").and_then(Value::as_i64).unwrap_or(3600);
    Ok(TokenResponse { access_token, refresh_token, expires_in })
}

pub async fn ensure_valid_token(http: &reqwest::Client, store: &SpotifyStore) -> Result<String, String> {
    let (client_id, access, refresh, expires_at) = store.token_state();
    let now = SpotifyStore::now_unix();
    if let Some(tok) = access.filter(|t| !t.is_empty()) {
        if expires_at > now + 60 {
            return Ok(tok);
        }
    }
    let Some(rt) = refresh.filter(|t| !t.is_empty()) else {
        store.mark_needs_reconnect();
        return Err("Spotify is not connected. Sign in from Settings → Integrations → Spotify.".to_string());
    };
    if client_id.trim().is_empty() {
        store.mark_needs_reconnect();
        return Err("Missing Spotify Client ID.".to_string());
    }
    match refresh_access_token(http, &client_id, &rt).await {
        Ok(tokens) => {
            let tok = tokens.access_token.clone();
            store.set_tokens(&tokens, None);
            Ok(tok)
        }
        Err(err) => {
            let low = err.to_lowercase();
            if low.contains("invalid_grant") || low.contains("revoked") || low.contains("http 400") || low.contains("http 401") {
                store.mark_needs_reconnect();
                Err("Spotify session expired. Please reconnect.".to_string())
            } else {
                Err(format!("Couldn't refresh Spotify session ({err})."))
            }
        }
    }
}

// --- Spotify Web API Client ---

enum ApiError {
    Unauthorized,
    Status(u16, String),
    Network(String),
}

impl ApiError {
    fn into_message(self) -> String {
        match self {
            Self::Unauthorized => "Spotify session expired. Please reconnect.".to_string(),
            Self::Status(code, msg) => format!("Spotify API error ({code}): {msg}"),
            Self::Network(msg) => format!("Couldn't reach Spotify ({msg})."),
        }
    }
}

fn spotify_error_detail(body: &str, canonical_reason: Option<&str>) -> String {
    if let Some(msg) = serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|v| v.pointer("/error/message").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string))
    {
        return msg;
    }
    let trimmed = body.trim();
    if !trimmed.is_empty() {
        return trimmed.chars().take(160).collect();
    }
    canonical_reason.unwrap_or("request failed").to_string()
}

async fn spotify_get_json(http: &reqwest::Client, token: &str, url: &str) -> Result<Value, ApiError> {
    for attempt in 0..2 {
        let resp = http
            .get(url)
            .bearer_auth(token)
            .timeout(Duration::from_secs(20))
            .send()
            .await
            .map_err(|e| ApiError::Network(e.to_string()))?;
        let status = resp.status();
        if status.as_u16() == 429 && attempt == 0 {
            let retry_after = resp
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.parse::<u64>().ok());
            // never block the UI sync for 30s on Web API rate limits; fail fast so Pathfinder takes over
            match retry_after {
                Some(wait) if wait <= 5 => {
                    tokio::time::sleep(Duration::from_secs(wait.max(1))).await;
                    continue;
                }
                _ => return Err(ApiError::Status(429, "API rate limit exceeded".to_string())),
            }
        }
        if status.as_u16() == 401 {
            return Err(ApiError::Unauthorized);
        }
        if !status.is_success() {
            let text = resp.text().await.unwrap_or_default();
            let detail = spotify_error_detail(&text, status.canonical_reason());
            return Err(ApiError::Status(status.as_u16(), detail));
        }
        return resp.json::<Value>().await.map_err(|e| ApiError::Network(e.to_string()));
    }
    Err(ApiError::Status(429, "Rate limited by Spotify. Try again shortly.".to_string()))
}

pub async fn fetch_profile(http: &reqwest::Client, token: &str) -> Result<(String, String), String> {
    let json = spotify_get_json(http, token, "https://api.spotify.com/v1/me").await.map_err(ApiError::into_message)?;
    let id = json.get("id").and_then(Value::as_str).unwrap_or_default().to_string();
    let name = json
        .get("display_name")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .or_else(|| json.get("id").and_then(Value::as_str))
        .unwrap_or("Spotify user")
        .to_string();
    Ok((id, name))
}

// reads both legacy `entry.track` (/tracks) and newer `entry.item` (/items) shapes, skipping podcast episodes and local stubs
pub fn parse_spotify_track_entry(entry: &Value) -> Option<SpotifyTrack> {
    let item = entry.get("track").or_else(|| entry.get("item")).filter(|v| v.is_object())?;
    if item.get("is_local").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    if item.get("type").and_then(Value::as_str) == Some("episode") {
        return None;
    }
    let id = item.get("id").and_then(Value::as_str).filter(|s| !s.is_empty())?;
    let title = item.get("name").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())?.to_string();
    let artist = item
        .get("artists")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|a| a.get("name").and_then(Value::as_str))
                .filter(|s| !s.trim().is_empty())
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default();
    let album = item.pointer("/album/name").and_then(Value::as_str).unwrap_or_default().to_string();
    let duration_ms = item.get("duration_ms").and_then(Value::as_i64).unwrap_or(0);
    let isrc = item
        .pointer("/external_ids/isrc")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| s.len() >= 10)
        .map(str::to_string);
    let added_at_ms = entry
        .get("added_at")
        .and_then(Value::as_str)
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .map(|dt| dt.timestamp_millis());
    let cover_url = item.pointer("/album/images").and_then(pick_image_url);
    Some(SpotifyTrack {
        source_id: id.to_string(),
        title,
        artist,
        album,
        duration_ms,
        added_at_ms,
        isrc,
        cover_url,
    })
}

pub async fn fetch_liked_tracks(
    http: &reqwest::Client,
    token: &str,
    known_ids: &HashSet<String>,
    incremental: bool,
) -> Result<Vec<SpotifyTrack>, String> {
    let mut out = Vec::new();
    let mut next_url = Some("https://api.spotify.com/v1/me/tracks?limit=50".to_string());
    while let Some(url) = next_url {
        let page = spotify_get_json(http, token, &url).await.map_err(ApiError::into_message)?;
        let items = page.get("items").and_then(Value::as_array).cloned().unwrap_or_default();
        let mut page_tracks = Vec::new();
        for entry in &items {
            if let Some(track) = parse_spotify_track_entry(entry) {
                page_tracks.push(track);
            }
        }
        let all_known = incremental && !known_ids.is_empty() && !page_tracks.is_empty() && page_tracks.iter().all(|t| known_ids.contains(&t.source_id));
        out.extend(page_tracks);
        if all_known {
            break;
        }
        next_url = page.get("next").and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string);
    }
    Ok(out)
}

pub async fn fetch_playlists(http: &reqwest::Client, token: &str) -> Result<Vec<SpotifyPlaylistMeta>, String> {
    let mut out = Vec::new();
    let mut next_url = Some("https://api.spotify.com/v1/me/playlists?limit=50".to_string());
    while let Some(url) = next_url {
        let page = spotify_get_json(http, token, &url).await.map_err(ApiError::into_message)?;
        for item in page.get("items").and_then(Value::as_array).into_iter().flatten() {
            let Some(id) = item.get("id").and_then(Value::as_str).filter(|s| !s.is_empty()) else { continue };
            let name = item.get("name").and_then(Value::as_str).unwrap_or("Spotify playlist").to_string();
            let snapshot_id = item.get("snapshot_id").and_then(Value::as_str).unwrap_or_default().to_string();
            let tracks_total = item
                .pointer("/tracks/total")
                .or_else(|| item.pointer("/items/total"))
                .and_then(Value::as_u64)
                .unwrap_or(0) as usize;
            let cover_url = item.get("images").and_then(pick_image_url);
            out.push(SpotifyPlaylistMeta { id: id.to_string(), name, snapshot_id, tracks_total, cover_url });
        }
        next_url = page.get("next").and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string);
    }
    Ok(out)
}

pub async fn fetch_playlist_tracks(http: &reqwest::Client, token: &str, playlist_id: &str) -> Result<Vec<SpotifyTrack>, String> {
    let tracks_url = format!("https://api.spotify.com/v1/playlists/{playlist_id}/tracks?limit=100");
    let items_url = format!("https://api.spotify.com/v1/playlists/{playlist_id}/items?limit=100");

    // try /tracks first, fall back to /items on 403/404 for newer Spotify Web API tiers
    let first_page = match spotify_get_json(http, token, &tracks_url).await {
        Ok(page) => page,
        Err(ApiError::Status(403 | 404, _)) => spotify_get_json(http, token, &items_url).await.map_err(ApiError::into_message)?,
        Err(e) => return Err(e.into_message()),
    };

    let mut out = Vec::new();
    let mut current = first_page;
    loop {
        for entry in current.get("items").and_then(Value::as_array).into_iter().flatten() {
            if let Some(track) = parse_spotify_track_entry(entry) {
                out.push(track);
            }
        }
        match current.get("next").and_then(Value::as_str).filter(|s| !s.is_empty()) {
            Some(next) => {
                current = spotify_get_json(http, token, next).await.map_err(ApiError::into_message)?;
            }
            None => break,
        }
    }
    Ok(out)
}

// --- Web Player Session (sp_dc + accessToken + Pathfinder GraphQL fallback) ---

fn extract_script_body(html: &str, id: &str) -> Option<String> {
    let marker = format!("id=\"{id}\"");
    let start = html.find(&marker)?;
    let open_end = html[start..].find('>')? + start + 1;
    let close = html[open_end..].find("</script>")? + open_end;
    Some(html[open_end..close].trim().to_string())
}

pub async fn refresh_access_token_from_cookie(store: &SpotifyStore) -> Result<String, String> {
    const LATER: &str = "Couldn't refresh Spotify session right now. Check your connection and try again.";
    let stale = store.web_session().access_token;
    let mut failed_at = store.renewal.failed_at.lock().await;
    let session = store.web_session();
    // another caller did it in the meantime
    if let Some(token) = session.access_token.filter(|token| stale.as_ref() != Some(token)) {
        return Ok(token);
    }
    let Some(sp_dc) = session.sp_dc.filter(|s| s.len() >= 16) else {
        store.mark_needs_reconnect();
        return Err("Spotify session expired. Please sign in again.".to_string());
    };
    // one thing asked of spotify tries this more than once
    if failed_at.is_some_and(|at| at.elapsed() < RENEW_AGAIN_AFTER) {
        return Err(LATER.to_string());
    }
    let Some(open_player) = store.renewal.player.get() else { return Err(LATER.to_string()) };
    match open_player(sp_dc).await {
        Ok(Renewed::Session(found)) => {
            *failed_at = None;
            let token = found.access_token.clone().unwrap_or_default();
            store.renewed(*found);
            Ok(token)
        }
        Ok(Renewed::SignedOut) => {
            store.mark_needs_reconnect();
            Err("Spotify session expired. Please sign in again.".to_string())
        }
        Err(why) => {
            *failed_at = Some(Instant::now());
            Err(format!("{LATER} ({why})"))
        }
    }
}

// extracts Spotify Pathfinder persisted-query SHA-256 hashes from web player JS bundles
pub fn extract_pathfinder_hashes(js_text: &str) -> HashMap<String, SavedPathfinderQuery> {
    static TUPLE_RE: OnceLock<Regex> = OnceLock::new();
    static OBJ_RE: OnceLock<Regex> = OnceLock::new();
    let tuple_re = TUPLE_RE.get_or_init(|| {
        Regex::new(r#"["'](libraryV\d+|fetchLibraryTracks|fetchPlaylistContents|fetchPlaylist|fetchPlaylistWithGatedEntityRelations|profileAttributes)["']\s*,\s*["']query["']\s*,\s*["']([0-9a-f]{64})["']"#).unwrap()
    });
    let obj_re = OBJ_RE.get_or_init(|| {
        Regex::new(r#"(?:operationName|name)\s*:\s*["'](libraryV\d+|fetchLibraryTracks|fetchPlaylistContents|fetchPlaylist|fetchPlaylistWithGatedEntityRelations|profileAttributes)["'][^}]{0,220}?(?:sha256Hash|hash)\s*:\s*["']([0-9a-f]{64})["']"#).unwrap()
    });
    let mut found = HashMap::new();
    for caps in tuple_re.captures_iter(js_text) {
        let name = caps[1].to_string();
        let hash = caps[2].to_string();
        found.insert(name.clone(), SavedPathfinderQuery { name, hash, url: default_pathfinder_url(), post: true });
    }
    for caps in obj_re.captures_iter(js_text) {
        let name = caps[1].to_string();
        found.entry(name.clone()).or_insert_with(|| SavedPathfinderQuery {
            name,
            hash: caps[2].to_string(),
            url: default_pathfinder_url(),
            post: true,
        });
    }
    found
}

// fetches open.spotify.com and scans its spotifycdn.com JS bundles to self-heal missing Pathfinder query hashes
pub async fn discover_pathfinder_queries_from_web(http: &reqwest::Client, store: &SpotifyStore) -> usize {
    static SCRIPT_RE: OnceLock<Regex> = OnceLock::new();
    let script_re = SCRIPT_RE.get_or_init(|| {
        Regex::new(r#"src=["'](https://[^"']*spotifycdn\.com/[^"']+\.js(?:\?[^"']*)?)["']"#).unwrap()
    });

    let mut req = http
        .get("https://open.spotify.com/")
        .header("User-Agent", BROWSER_UA)
        .header("Accept", "text/html")
        .timeout(Duration::from_secs(15));
    if let Some(sp_dc) = store.web_session().sp_dc.filter(|s| s.len() >= 16) {
        req = req.header("Cookie", format!("sp_dc={sp_dc}"));
    }
    let Ok(resp) = req.send().await else { return 0 };
    if !resp.status().is_success() {
        return 0;
    }
    let Ok(html) = resp.text().await else { return 0 };

    if store.web_session().client_version.is_none() {
        if let Some(b64) = extract_script_body(&html, "appServerConfig") {
            if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(b64.trim()) {
                if let Ok(json) = serde_json::from_slice::<Value>(&bytes) {
                    if let Some(ver) = json.get("clientVersion").and_then(Value::as_str).filter(|s| !s.is_empty()) {
                        store.update_client_version(ver.to_string());
                    }
                }
            }
        }
    }

    let mut urls = Vec::new();
    let mut seen = HashSet::new();
    for caps in script_re.captures_iter(&html) {
        let u = caps[1].to_string();
        if seen.insert(u.clone()) {
            urls.push(u);
            if urls.len() >= 16 {
                break;
            }
        }
    }
    if urls.is_empty() {
        return 0;
    }

    let fetches = urls.into_iter().map(|url| {
        let client = http.clone();
        async move {
            let r = client
                .get(&url)
                .header("User-Agent", BROWSER_UA)
                .timeout(Duration::from_secs(10))
                .send()
                .await
                .ok()?;
            if !r.status().is_success() {
                return None;
            }
            let text = r.text().await.ok()?;
            Some(extract_pathfinder_hashes(&text))
        }
    });
    let mut discovered = HashMap::new();
    for maybe_map in futures_util::future::join_all(fetches).await {
        if let Some(map) = maybe_map {
            for (k, v) in map {
                discovered.entry(k).or_insert(v);
            }
        }
    }
    store.merge_pathfinder_queries(discovered)
}

pub async fn ensure_session_token(http: &reqwest::Client, store: &SpotifyStore) -> Result<String, String> {
    let (_, access, refresh, expires_at) = store.token_state();
    let now = SpotifyStore::now_unix();
    if let Some(tok) = access.filter(|t| !t.is_empty()) {
        if expires_at > now + 60 {
            return Ok(tok);
        }
    }
    if store.has_sp_dc() {
        return refresh_access_token_from_cookie(store).await;
    }
    if refresh.as_deref().is_some_and(|t| !t.is_empty()) {
        return ensure_valid_token(http, store).await;
    }
    store.mark_needs_reconnect();
    Err("Spotify is not signed in. Click Sign in with Spotify first.".to_string())
}

async fn fetch_client_version(http: &reqwest::Client) -> Option<String> {
    let html = http
        .get("https://open.spotify.com/")
        .header("User-Agent", BROWSER_UA)
        .timeout(Duration::from_secs(15))
        .send()
        .await
        .ok()?
        .text()
        .await
        .ok()?;
    let b64 = extract_script_body(&html, "appServerConfig")?;
    let bytes = base64::engine::general_purpose::STANDARD.decode(b64.trim()).ok()?;
    let json: Value = serde_json::from_slice(&bytes).ok()?;
    json.get("clientVersion").and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string)
}

async fn ensure_client_token(http: &reqwest::Client, store: &SpotifyStore) -> Option<String> {
    let session = store.web_session();
    if let Some(ct) = session.client_token.filter(|s| !s.is_empty()) {
        return Some(ct);
    }
    let cid = session.client_id?;
    let version = match session.client_version.filter(|s| !s.is_empty()) {
        Some(v) => v,
        None => {
            let v = fetch_client_version(http).await?;
            store.update_client_version(v.clone());
            v
        }
    };
    let body = serde_json::json!({
        "client_data": {
            "client_version": version,
            "client_id": cid,
            "js_sdk_data": {
                "device_brand": "unknown",
                "device_model": "unknown",
                "os": "linux",
                "os_version": "unknown",
                "device_id": uuid::Uuid::new_v4().to_string(),
                "device_type": "computer"
            }
        }
    });
    let resp = http
        .post("https://clienttoken.spotify.com/v1/clienttoken")
        .header("Accept", "application/json")
        .header("User-Agent", BROWSER_UA)
        .json(&body)
        .timeout(Duration::from_secs(15))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let json: Value = resp.json().await.ok()?;
    let token = json.pointer("/granted_token/token").and_then(Value::as_str).filter(|s| !s.is_empty())?.to_string();
    store.update_client_token(token.clone());
    Some(token)
}

async fn run_pathfinder(
    http: &reqwest::Client,
    store: &SpotifyStore,
    query: &SavedPathfinderQuery,
    variables: Value,
) -> Option<Value> {
    let session = store.web_session();
    let mut token = ensure_session_token(http, store).await.ok()?;
    let client_token = ensure_client_token(http, store).await;
    let extensions = serde_json::json!({
        "persistedQuery": {
            "version": 1,
            "sha256Hash": query.hash
        }
    });

    for attempt in 0..2 {
        let mut req = if query.post {
            http.post(&query.url).json(&serde_json::json!({
                "variables": variables,
                "operationName": query.name,
                "extensions": extensions,
            }))
        } else {
            let url = Url::parse_with_params(
                &query.url,
                [
                    ("operationName", query.name.clone()),
                    ("variables", variables.to_string()),
                    ("extensions", extensions.to_string()),
                ],
            )
            .ok()?;
            http.get(url)
        };
        req = req
            .bearer_auth(&token)
            .header("Accept", "application/json")
            .header("Origin", "https://open.spotify.com")
            .header("Referer", "https://open.spotify.com/")
            .header("User-Agent", BROWSER_UA)
            .timeout(Duration::from_secs(20));
        if let Some(ref ct) = client_token {
            req = req.header("client-token", ct);
        }
        if let Some(ref ap) = session.app_platform {
            req = req.header("app-platform", ap);
        }
        if let Some(ref av) = session.app_version {
            req = req.header("spotify-app-version", av);
        }
        let resp = req.send().await.ok()?;
        if resp.status().as_u16() == 401 && attempt == 0 && store.has_sp_dc() {
            if let Ok(fresh) = refresh_access_token_from_cookie(store).await {
                token = fresh;
                continue;
            }
        }
        if !resp.status().is_success() {
            return None;
        }
        let obj: Value = resp.json().await.ok()?;
        let has_data = obj.get("data").is_some_and(Value::is_object);
        let has_errors_only = obj.get("errors").is_some()
            && obj.pointer("/data/me").is_none()
            && obj.pointer("/data/playlistV2").is_none()
            && obj.pointer("/data/playlist").is_none();
        return (has_data && !has_errors_only).then_some(obj);
    }
    None
}

fn default_library_variables(offset: usize, limit: usize) -> Value {
    serde_json::json!({
        "filters": [],
        "order": Value::Null,
        "textFilter": "",
        "features": ["LIKED_SONGS", "YOUR_EPISODES_V2", "PRERELEASES", "PRERELEASES_V2", "CLIPS", "EVENTS"],
        "limit": limit,
        "offset": offset,
        "flatten": true,
        "expandedFolders": [],
        "folderUri": Value::Null,
        "includeFoldersWhenFlattening": true
    })
}

fn library_page_size(page: &Value, query_name: &str) -> usize {
    for c in [query_name, "libraryV3", "libraryV2", "library"] {
        if let Some(items) = page.get("data").and_then(|d| d.get("me")).and_then(|m| m.get(c)).and_then(|x| x.get("items")).and_then(Value::as_array) {
            return items.len();
        }
    }
    0
}

fn track_page_items<'a>(page: &'a Value, is_liked: bool) -> Option<&'a Vec<Value>> {
    let paths: &[&str] = if is_liked {
        &["/data/me/library/tracks/items", "/data/me/libraryV3/tracks/items", "/data/me/tracks/items"]
    } else {
        &[
            "/data/playlistV2/content/items",
            "/data/playlist/content/items",
            "/data/playlistV2/tracks/items",
            "/data/playlist/tracks/items",
        ]
    };
    paths.iter().find_map(|p| page.pointer(p).and_then(Value::as_array))
}

fn track_page_total(page: &Value, is_liked: bool) -> Option<usize> {
    let paths: &[&str] = if is_liked {
        &["/data/me/library/tracks/totalCount", "/data/me/libraryV3/tracks/totalCount", "/data/me/tracks/totalCount"]
    } else {
        &[
            "/data/playlistV2/content/totalCount",
            "/data/playlist/content/totalCount",
            "/data/playlistV2/tracks/totalCount",
            "/data/playlist/tracks/totalCount",
        ]
    };
    paths.iter().find_map(|p| page.pointer(p).and_then(Value::as_u64).map(|n| n as usize))
}

fn best_library_query(queries: &HashMap<String, SavedPathfinderQuery>) -> Option<SavedPathfinderQuery> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"^libraryV(\d+)$").unwrap());
    queries
        .values()
        .filter_map(|q| {
            let ver = re.captures(&q.name)?.get(1)?.as_str().parse::<u32>().ok()?;
            Some((ver, q))
        })
        .max_by_key(|(ver, _)| *ver)
        .map(|(_, q)| q.clone())
}

fn liked_queries(queries: &HashMap<String, SavedPathfinderQuery>) -> Vec<SavedPathfinderQuery> {
    let mut list: Vec<SavedPathfinderQuery> = queries
        .values()
        .filter(|q| q.name == "fetchLibraryTracks" || q.name.contains("LibraryTracks") || q.name.contains("LikedSongs"))
        .cloned()
        .collect();
    list.sort_by_key(|q| if q.name == "fetchLibraryTracks" { 0 } else { 1 });
    list
}

fn playlist_queries(queries: &HashMap<String, SavedPathfinderQuery>) -> Vec<SavedPathfinderQuery> {
    let mut list: Vec<SavedPathfinderQuery> = queries
        .values()
        .filter(|q| q.name.starts_with("fetchPlaylist") && !q.name.contains("Metadata"))
        .cloned()
        .collect();
    list.sort_by_key(|q| match q.name.as_str() {
        "fetchPlaylistContents" => 0,
        "fetchPlaylist" => 1,
        "fetchPlaylistWithGatedEntityRelations" => 2,
        _ => 3,
    });
    list
}

fn pick_image_url(val: &Value) -> Option<String> {
    let arr = val.as_array()?;
    // prefer the smallest image that still looks sharp at ~38pt @ 2x (76px), falling back to the first URL
    let mut best: Option<(u64, &str)> = None;
    let mut fallback: Option<&str> = None;
    for entry in arr {
        let Some(url) = entry
            .get("url")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| s.starts_with("https://") || s.starts_with("http://"))
        else {
            continue;
        };
        if fallback.is_none() {
            fallback = Some(url);
        }
        let w = entry.get("width").and_then(Value::as_u64).unwrap_or(0);
        if w >= 128 && best.is_none_or(|(bw, _)| w < bw) {
            best = Some((w, url));
        }
    }
    best.map(|(_, u)| u).or(fallback).map(str::to_string)
}

fn extract_playlist_cover(map: &serde_json::Map<String, Value>) -> Option<String> {
    if let Some(items) = map.get("images").and_then(|v| v.get("items")).and_then(Value::as_array) {
        for item in items {
            if let Some(url) = item.get("sources").and_then(pick_image_url) {
                return Some(url);
            }
        }
    }
    map.get("images")
        .and_then(pick_image_url)
        .or_else(|| map.get("coverArt").and_then(|v| v.get("sources")).and_then(pick_image_url))
}

pub fn collect_pathfinder_playlists(val: &Value, parent_uri: Option<&str>, out: &mut HashMap<String, SpotifyPlaylistMeta>) {
    static PL_RE: OnceLock<Regex> = OnceLock::new();
    let re = PL_RE.get_or_init(|| Regex::new(r"^spotify:(?:user:[^:]+:)?playlist:([A-Za-z0-9]+)$").unwrap());
    match val {
        Value::Array(arr) => {
            for item in arr {
                collect_pathfinder_playlists(item, None, out);
            }
        }
        Value::Object(map) => {
            let uri = map.get("uri").and_then(Value::as_str).or(parent_uri);
            let name = map.get("name").and_then(Value::as_str);
            if let (Some(u), Some(n)) = (uri, name) {
                if let Some(pid) = re.captures(u).and_then(|c| c.get(1)).map(|m| m.as_str()) {
                    let tracks_total = map
                        .get("content")
                        .or_else(|| map.get("tracks"))
                        .and_then(|c| c.get("totalCount"))
                        .and_then(Value::as_u64)
                        .unwrap_or(0) as usize;
                    let cover_url = extract_playlist_cover(map);
                    out.entry(pid.to_string()).or_insert_with(|| SpotifyPlaylistMeta {
                        id: pid.to_string(),
                        name: n.to_string(),
                        snapshot_id: String::new(),
                        tracks_total,
                        cover_url,
                    });
                    return;
                }
            }
            for (k, v) in map {
                let child_uri = if k == "data" { map.get("_uri").and_then(Value::as_str) } else { None };
                collect_pathfinder_playlists(v, child_uri, out);
            }
        }
        _ => {}
    }
}

pub fn collect_pathfinder_tracks(val: &Value, parent_uri: Option<&str>, out: &mut Vec<SpotifyTrack>) {
    match val {
        Value::Array(arr) => {
            for item in arr {
                collect_pathfinder_tracks(item, None, out);
            }
        }
        Value::Object(map) => {
            let uri = map.get("uri").and_then(Value::as_str).or(parent_uri);
            let typename = map.get("__typename").and_then(Value::as_str);
            if typename == Some("Episode") || uri.is_some_and(|u| u.starts_with("spotify:episode:")) {
                return;
            }
            let is_local = typename == Some("LocalTrack") || uri.is_some_and(|u| u.starts_with("spotify:local:"));
            let is_track = typename == Some("Track") || uri.is_some_and(|u| u.starts_with("spotify:track:")) || is_local;
            if is_track && !is_local {
                if let Some(title) = map.get("name").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
                    if let Some(id) = uri.and_then(|u| u.strip_prefix("spotify:track:")).filter(|s| !s.is_empty()) {
                        let artist = val
                            .pointer("/artists/items")
                            .and_then(Value::as_array)
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(|a| {
                                        a.pointer("/profile/name")
                                            .or_else(|| a.pointer("/data/profile/name"))
                                            .or_else(|| a.get("name"))
                                            .and_then(Value::as_str)
                                    })
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            })
                            .filter(|s| !s.is_empty())
                            .or_else(|| map.get("artistName").and_then(Value::as_str).map(str::to_string))
                            .unwrap_or_default();
                        let album = map
                            .get("albumOfTrack")
                            .or_else(|| map.get("album"))
                            .and_then(|a| a.get("name"))
                            .or_else(|| map.get("albumName"))
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string();
                        let duration_ms = map
                            .get("trackDuration")
                            .or_else(|| map.get("duration"))
                            .and_then(|d| d.get("totalMilliseconds"))
                            .or_else(|| map.get("duration_ms"))
                            .and_then(Value::as_i64)
                            .unwrap_or(0);
                        let cover_url = map
                            .get("albumOfTrack")
                            .or_else(|| map.get("album"))
                            .and_then(|a| a.get("coverArt"))
                            .and_then(|c| c.get("sources"))
                            .and_then(pick_image_url);
                        out.push(SpotifyTrack {
                            source_id: id.to_string(),
                            title: title.to_string(),
                            artist,
                            album,
                            duration_ms,
                            added_at_ms: None,
                            isrc: None,
                            cover_url,
                        });
                        return;
                    }
                }
            }
            for (k, v) in map {
                let child_uri = if k == "data" { map.get("_uri").and_then(Value::as_str) } else { None };
                collect_pathfinder_tracks(v, child_uri, out);
            }
        }
        _ => {}
    }
}

async fn read_tracks_via_pathfinder(
    http: &reqwest::Client,
    store: &SpotifyStore,
    query: &SavedPathfinderQuery,
    playlist_id: Option<&str>,
    known_ids: &HashSet<String>,
    incremental: bool,
) -> Option<Vec<SpotifyTrack>> {
    let is_liked = playlist_id.is_none();
    let mut tracks = Vec::new();
    let mut offset = 0usize;
    let mut pages = 0usize;
    while pages < 200 {
        pages += 1;
        let mut vars = serde_json::json!({ "offset": offset, "limit": 100 });
        if let Some(pid) = playlist_id {
            vars["uri"] = Value::String(format!("spotify:playlist:{pid}"));
        }
        if query.name == "fetchPlaylist" || query.name == "fetchPlaylistWithGatedEntityRelations" {
            vars["enableWatchFeedEntrypoint"] = Value::Bool(false);
        }
        let page = run_pathfinder(http, store, query, vars).await?;
        let items = track_page_items(&page, is_liked);
        let mut page_tracks = Vec::new();
        if let Some(arr) = items {
            for item in arr {
                let added_at_ms = item
                    .pointer("/addedAt/isoString")
                    .or_else(|| item.get("addedAt"))
                    .and_then(Value::as_str)
                    .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
                    .map(|dt| dt.timestamp_millis());
                let mut sub = Vec::new();
                collect_pathfinder_tracks(item, None, &mut sub);
                for mut t in sub {
                    t.added_at_ms = added_at_ms;
                    page_tracks.push(t);
                }
            }
        } else if let Some(data) = page.get("data") {
            collect_pathfinder_tracks(data, None, &mut page_tracks);
        }
        if page_tracks.is_empty() {
            break;
        }
        let all_known = is_liked && incremental && !known_ids.is_empty() && page_tracks.iter().all(|t| known_ids.contains(&t.source_id));
        let page_count = items.map(|a| a.len()).unwrap_or(page_tracks.len());
        let total = track_page_total(&page, is_liked);
        tracks.extend(page_tracks);
        if all_known || page_count == 0 {
            break;
        }
        offset += page_count;
        if total.is_some_and(|t| offset >= t) {
            break;
        }
    }
    Some(tracks)
}

pub async fn verify_web_session(http: &reqwest::Client, store: &SpotifyStore) -> Result<String, String> {
    let mut token = ensure_session_token(http, store).await?;

    // 1. Pathfinder profileAttributes first (fast, avoids Web API 429 rate limits)
    let queries = store.web_session().pathfinder_queries;
    if let Some(q) = queries.get("profileAttributes") {
        if let Some(page) = run_pathfinder(http, store, q, serde_json::json!({})).await {
            if let Some(name) = page
                .pointer("/data/me/profile/name")
                .or_else(|| page.pointer("/data/me/profile/username"))
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
            {
                let n = name.to_string();
                store.set_display_name(n.clone());
                return Ok(n);
            }
        }
    }

    // 2. Pathfinder libraryV* check
    if let Some(q) = best_library_query(&queries) {
        if let Some(page) = run_pathfinder(http, store, &q, default_library_variables(0, 1)).await {
            if page.pointer("/data/me").is_some_and(Value::is_object) {
                let fallback = store.snapshot().display_name.unwrap_or_else(|| "Spotify user".to_string());
                store.set_display_name(fallback.clone());
                return Ok(fallback);
            }
        }
    }

    // 3. Fallback: Web API /v1/me (retry once only on 401; ignore 429/403 without wiping session)
    let mut me = spotify_get_json(http, &token, "https://api.spotify.com/v1/me").await;
    if matches!(me, Err(ApiError::Unauthorized)) && store.has_sp_dc() {
        if let Ok(fresh) = refresh_access_token_from_cookie(store).await {
            token = fresh;
            me = spotify_get_json(http, &token, "https://api.spotify.com/v1/me").await;
        }
    }
    if let Ok(json) = me {
        let name = json
            .get("display_name")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .or_else(|| json.get("id").and_then(Value::as_str))
            .unwrap_or("Spotify user")
            .to_string();
        store.set_display_name(name.clone());
        return Ok(name);
    }

    if store.has_sp_dc() {
        let fallback = store.snapshot().display_name.unwrap_or_else(|| "Spotify user".to_string());
        store.set_display_name(fallback.clone());
        return Ok(fallback);
    }

    store.mark_needs_reconnect();
    Err("Spotify didn't confirm sign-in. Please try again.".to_string())
}

pub async fn fetch_liked_tracks_session(
    http: &reqwest::Client,
    store: &SpotifyStore,
    known_ids: &HashSet<String>,
    incremental: bool,
) -> Result<Vec<SpotifyTrack>, String> {
    let _ = ensure_session_token(http, store).await?;

    // Self-heal missing Pathfinder hashes from Spotify's public web bundles before hitting rate-limited Web API
    if liked_queries(&store.web_session().pathfinder_queries).is_empty() {
        let _ = discover_pathfinder_queries_from_web(http, store).await;
    }

    // 1. Pathfinder first (avoids Web API 429 on web player tokens)
    let queries = store.web_session().pathfinder_queries;
    for q in liked_queries(&queries) {
        if let Some(tracks) = read_tracks_via_pathfinder(http, store, &q, None, known_ids, incremental).await {
            return Ok(tracks);
        }
    }

    // 2. Fallback to Web API (retry once on 401 only)
    let token = ensure_session_token(http, store).await?;
    let mut web_res = fetch_liked_tracks(http, &token, known_ids, incremental).await;
    if web_res.as_ref().is_err_and(|e| e.contains("expired")) && store.has_sp_dc() {
        if let Ok(fresh) = refresh_access_token_from_cookie(store).await {
            web_res = fetch_liked_tracks(http, &fresh, known_ids, incremental).await;
        }
    }
    web_res
}

pub async fn fetch_playlists_session(http: &reqwest::Client, store: &SpotifyStore) -> Result<Vec<SpotifyPlaylistMeta>, String> {
    let _ = ensure_session_token(http, store).await?;

    if best_library_query(&store.web_session().pathfinder_queries).is_none() {
        let _ = discover_pathfinder_queries_from_web(http, store).await;
    }

    // 1. Pathfinder libraryV* first
    let queries = store.web_session().pathfinder_queries;
    if let Some(q) = best_library_query(&queries) {
        let mut out = HashMap::new();
        let mut offset = 0usize;
        let mut pages = 0usize;
        let mut ok_first = false;
        while pages < 40 {
            pages += 1;
            let Some(page) = run_pathfinder(http, store, &q, default_library_variables(offset, 50)).await else { break };
            if pages == 1 && page.pointer("/data/me").is_some_and(Value::is_object) {
                ok_first = true;
            }
            let before = out.len();
            collect_pathfinder_playlists(&page, None, &mut out);
            let count = library_page_size(&page, &q.name);
            if count == 0 || (out.len() == before && count < 50) {
                break;
            }
            offset += count;
        }
        if ok_first {
            let mut list: Vec<SpotifyPlaylistMeta> = out.into_values().collect();
            list.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then_with(|| a.id.cmp(&b.id)));
            return Ok(list);
        }
    }

    // 2. Fallback to Web API
    let token = ensure_session_token(http, store).await?;
    let mut web_res = fetch_playlists(http, &token).await;
    if web_res.as_ref().is_err_and(|e| e.contains("expired")) && store.has_sp_dc() {
        if let Ok(fresh) = refresh_access_token_from_cookie(store).await {
            web_res = fetch_playlists(http, &fresh).await;
        }
    }
    web_res
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpotifyArtistMeta {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub cover_url: Option<String>,
}

pub fn collect_pathfinder_artists(val: &Value, parent_uri: Option<&str>, out: &mut HashMap<String, SpotifyArtistMeta>) {
    static AR_RE: OnceLock<Regex> = OnceLock::new();
    let re = AR_RE.get_or_init(|| Regex::new(r"^spotify:artist:([A-Za-z0-9]+)$").unwrap());
    match val {
        Value::Array(arr) => {
            for item in arr {
                collect_pathfinder_artists(item, None, out);
            }
        }
        Value::Object(map) => {
            let uri = map.get("uri").and_then(Value::as_str).or(parent_uri);
            let name = map
                .get("profile")
                .and_then(|p| p.get("name"))
                .and_then(Value::as_str)
                .or_else(|| map.get("name").and_then(Value::as_str));
            if let (Some(u), Some(n)) = (uri, name) {
                let n_trim = n.trim();
                if !n_trim.is_empty() {
                    if let Some(aid) = re.captures(u).and_then(|c| c.get(1)).map(|m| m.as_str()) {
                        let cover_url = map
                            .get("visuals")
                            .and_then(|v| v.get("avatarImage"))
                            .and_then(|a| a.get("sources"))
                            .and_then(pick_image_url)
                            .or_else(|| map.get("images").and_then(pick_image_url));
                        out.entry(aid.to_string()).or_insert_with(|| SpotifyArtistMeta {
                            id: aid.to_string(),
                            name: n_trim.to_string(),
                            cover_url,
                        });
                        return;
                    }
                }
            }
            for (k, v) in map {
                let child_uri = if k == "data" { map.get("_uri").and_then(Value::as_str) } else { None };
                collect_pathfinder_artists(v, child_uri, out);
            }
        }
        _ => {}
    }
}

pub async fn fetch_followed_artists(http: &reqwest::Client, token: &str) -> Result<Vec<SpotifyArtistMeta>, String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut next_url = Some("https://api.spotify.com/v1/me/following?type=artist&limit=50".to_string());
    while let Some(url) = next_url {
        let page = spotify_get_json(http, token, &url).await.map_err(ApiError::into_message)?;
        let Some(artists_obj) = page.get("artists") else { break };
        for item in artists_obj.get("items").and_then(Value::as_array).into_iter().flatten() {
            let Some(id) = item.get("id").and_then(Value::as_str).filter(|s| !s.is_empty()) else { continue };
            let Some(name) = item.get("name").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) else { continue };
            if seen.insert(id.to_string()) {
                let cover_url = item.get("images").and_then(pick_image_url);
                out.push(SpotifyArtistMeta {
                    id: id.to_string(),
                    name: name.to_string(),
                    cover_url,
                });
            }
        }
        next_url = artists_obj
            .get("next")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
    }
    Ok(out)
}

pub async fn fetch_followed_artists_session(http: &reqwest::Client, store: &SpotifyStore) -> Result<Vec<SpotifyArtistMeta>, String> {
    let _ = ensure_session_token(http, store).await?;

    if best_library_query(&store.web_session().pathfinder_queries).is_none() {
        let _ = discover_pathfinder_queries_from_web(http, store).await;
    }

    // 1. Pathfinder libraryV* first
    let queries = store.web_session().pathfinder_queries;
    if let Some(q) = best_library_query(&queries) {
        let mut out = HashMap::new();
        let mut offset = 0usize;
        let mut pages = 0usize;
        let mut ok_first = false;
        while pages < 40 {
            pages += 1;
            let Some(page) = run_pathfinder(http, store, &q, default_library_variables(offset, 50)).await else { break };
            if pages == 1 && page.pointer("/data/me").is_some_and(Value::is_object) {
                ok_first = true;
            }
            let before = out.len();
            collect_pathfinder_artists(&page, None, &mut out);
            let count = library_page_size(&page, &q.name);
            if count == 0 || (out.len() == before && count < 50) {
                break;
            }
            offset += count;
        }
        if ok_first {
            let mut list: Vec<SpotifyArtistMeta> = out.into_values().collect();
            list.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then_with(|| a.id.cmp(&b.id)));
            return Ok(list);
        }
    }

    // 2. Fallback to Web API
    let token = ensure_session_token(http, store).await?;
    let mut web_res = fetch_followed_artists(http, &token).await;
    if web_res.as_ref().is_err_and(|e| e.contains("expired")) && store.has_sp_dc() {
        if let Ok(fresh) = refresh_access_token_from_cookie(store).await {
            web_res = fetch_followed_artists(http, &fresh).await;
        }
    }
    web_res
}

pub async fn fetch_playlist_tracks_session(
    http: &reqwest::Client,
    store: &SpotifyStore,
    playlist_id: &str,
) -> Result<Vec<SpotifyTrack>, String> {
    let _ = ensure_session_token(http, store).await?;

    if playlist_queries(&store.web_session().pathfinder_queries).is_empty() {
        let _ = discover_pathfinder_queries_from_web(http, store).await;
    }

    // 1. Pathfinder fetchPlaylist* first
    let empty = HashSet::new();
    let queries = store.web_session().pathfinder_queries;
    for q in playlist_queries(&queries) {
        if let Some(tracks) = read_tracks_via_pathfinder(http, store, &q, Some(playlist_id), &empty, false).await {
            return Ok(tracks);
        }
    }

    // 2. Fallback to Web API (/tracks -> /items)
    let token = ensure_session_token(http, store).await?;
    let mut web_res = fetch_playlist_tracks(http, &token, playlist_id).await;
    if web_res.as_ref().is_err_and(|e| e.contains("expired")) && store.has_sp_dc() {
        if let Ok(fresh) = refresh_access_token_from_cookie(store).await {
            web_res = fetch_playlist_tracks(http, &fresh, playlist_id).await;
        }
    }
    web_res
}

// --- Public Spotify Link Importer (0 login / 0 API key) ---

pub fn parse_spotify_link(input: &str) -> Option<(SpotifyLinkKind, String)> {
    static URL_RE: OnceLock<Regex> = OnceLock::new();
    static URI_RE: OnceLock<Regex> = OnceLock::new();
    let url_re = URL_RE.get_or_init(|| {
        Regex::new(r"open\.spotify\.com/(?:intl-[a-zA-Z]{2}/)?(?:embed/)?(?:user/[^/]+/)?(playlist|album|track)/([A-Za-z0-9]{22})").unwrap()
    });
    let uri_re = URI_RE.get_or_init(|| Regex::new(r"spotify:(playlist|album|track):([A-Za-z0-9]{22})").unwrap());
    let caps = url_re.captures(input.trim()).or_else(|| uri_re.captures(input.trim()))?;
    let kind = match caps.get(1)?.as_str() {
        "playlist" => SpotifyLinkKind::Playlist,
        "album" => SpotifyLinkKind::Album,
        "track" => SpotifyLinkKind::Track,
        _ => return None,
    };
    Some((kind, caps.get(2)?.as_str().to_string()))
}

fn spotify_id_from_uri(uri: &str) -> Option<String> {
    uri.rsplit(':').next().filter(|s| s.len() >= 10 && s.chars().all(|c| c.is_ascii_alphanumeric())).map(str::to_string)
}

fn extract_next_data_json(html: &str) -> Option<String> {
    let marker = "id=\"__NEXT_DATA__\"";
    let start = html.find(marker)?;
    let open_end = html[start..].find('>')? + start + 1;
    let close = html[open_end..].find("</script>")? + open_end;
    Some(html[open_end..close].trim().to_string())
}

pub async fn fetch_public_link(http: &reqwest::Client, input: &str) -> Result<(SpotifyLinkKind, String, Option<String>, Vec<SpotifyTrack>), String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err("Paste a Spotify playlist, album, or track link first.".to_string());
    }
    let resolved = if trimmed.contains("spoti.fi/") || trimmed.contains("spotify.link/") {
        let resp = http
            .get(trimmed)
            .header("User-Agent", BROWSER_UA)
            .timeout(Duration::from_secs(15))
            .send()
            .await
            .map_err(|e| format!("Couldn't follow short Spotify link ({e})."))?;
        resp.url().to_string()
    } else {
        trimmed.to_string()
    };
    let (kind, id) = parse_spotify_link(&resolved)
        .ok_or_else(|| "Unrecognized Spotify link. Paste an open.spotify.com playlist, album, or track link.".to_string())?;
    let embed_url = format!("https://open.spotify.com/embed/{}/{id}", kind.as_str());
    let html = http
        .get(&embed_url)
        .header("User-Agent", BROWSER_UA)
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .map_err(|e| format!("Couldn't load Spotify embed page ({e})."))?
        .text()
        .await
        .map_err(|e| format!("Couldn't read Spotify embed page ({e})."))?;
    let raw_json = extract_next_data_json(&html)
        .ok_or_else(|| "This Spotify link is private or unavailable. For private Liked Songs, connect Spotify or import CSV/JSON.".to_string())?;
    let root: Value = serde_json::from_str(&raw_json).map_err(|_| "Couldn't parse Spotify embed metadata.".to_string())?;
    let entity = root
        .pointer("/props/pageProps/state/data/entity")
        .ok_or_else(|| "This Spotify item is private or empty.".to_string())?;

    let title = entity
        .get("name")
        .or_else(|| entity.get("title"))
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("Spotify Import")
        .to_string();
    let cover_url = entity
        .as_object()
        .and_then(extract_playlist_cover)
        .or_else(|| entity.pointer("/visualIdentity/image").and_then(pick_image_url));

    let mut tracks = Vec::new();
    match kind {
        SpotifyLinkKind::Track => {
            let artist = entity
                .get("artists")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|a| a.get("name").and_then(Value::as_str))
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .filter(|s| !s.is_empty())
                .or_else(|| entity.get("subtitle").and_then(Value::as_str).map(str::to_string))
                .unwrap_or_default();
            let duration_ms = entity.get("duration").and_then(Value::as_i64).unwrap_or(0);
            tracks.push(SpotifyTrack {
                source_id: id,
                title: title.clone(),
                artist,
                album: String::new(),
                duration_ms,
                added_at_ms: None,
                isrc: None,
                cover_url: cover_url.clone(),
            });
        }
        SpotifyLinkKind::Playlist | SpotifyLinkKind::Album => {
            let album_name = if kind == SpotifyLinkKind::Album { title.clone() } else { String::new() };
            for (idx, item) in entity.get("trackList").and_then(Value::as_array).into_iter().flatten().enumerate() {
                let Some(t_title) = item.get("title").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) else { continue };
                let artist = item.get("subtitle").and_then(Value::as_str).unwrap_or_default().replace('\u{a0}', " ");
                let duration_ms = item.get("duration").and_then(Value::as_i64).unwrap_or(0);
                let source_id = item
                    .get("uri")
                    .and_then(Value::as_str)
                    .and_then(spotify_id_from_uri)
                    .unwrap_or_else(|| format!("embed:{id}:{idx}"));
                let item_cover = (kind == SpotifyLinkKind::Album).then(|| cover_url.clone()).flatten();
                tracks.push(SpotifyTrack {
                    source_id,
                    title: t_title.to_string(),
                    artist,
                    album: album_name.clone(),
                    duration_ms,
                    added_at_ms: None,
                    isrc: None,
                    cover_url: item_cover,
                });
            }
        }
    }
    if tracks.is_empty() {
        return Err("No tracks found in that Spotify link (it may be private or empty).".to_string());
    }
    Ok((kind, title, cover_url, tracks))
}

// --- CSV / JSON Importer (Exportify & Spotify Account Data) ---

// returns (collection_name, tracks, is_liked_library)
pub fn parse_import_file(raw: &str, filename: &str) -> Result<(String, Vec<SpotifyTrack>, bool), String> {
    let text = raw.strip_prefix('\u{feff}').unwrap_or(raw).trim();
    if text.is_empty() {
        return Err("The selected file is empty.".to_string());
    }
    let stem = Path::new(filename)
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("Imported from Spotify")
        .to_string();
    let lower_name = filename.to_lowercase();
    if lower_name.ends_with(".json") || text.starts_with('{') || text.starts_with('[') {
        return parse_json_import(text, &stem);
    }
    let tracks = parse_csv_import(text)?;
    if tracks.is_empty() {
        return Err("No tracks found in that CSV file.".to_string());
    }
    let is_liked = lower_name.contains("liked");
    Ok((stem, tracks, is_liked))
}

fn parse_json_import(text: &str, fallback_name: &str) -> Result<(String, Vec<SpotifyTrack>, bool), String> {
    let root: Value = serde_json::from_str(text).map_err(|e| format!("Invalid JSON file ({e})."))?;
    if let Some(arr) = root.get("tracks").and_then(Value::as_array) {
        // Spotify YourLibrary.json
        let tracks = arr.iter().filter_map(json_track_object).collect::<Vec<_>>();
        if !tracks.is_empty() {
            return Ok(("Spotify Liked Songs".to_string(), tracks, true));
        }
    }
    if let Some(playlists) = root.get("playlists").and_then(Value::as_array) {
        // Spotify Playlist1.json
        let mut tracks = Vec::new();
        let mut picked_name = fallback_name.to_string();
        for pl in playlists {
            if let Some(name) = pl.get("name").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
                if tracks.is_empty() {
                    picked_name = name.to_string();
                }
            }
            for item in pl.get("items").and_then(Value::as_array).into_iter().flatten() {
                let obj = item.get("track").unwrap_or(item);
                if let Some(t) = json_track_object(obj) {
                    tracks.push(t);
                }
            }
            if !tracks.is_empty() && playlists.len() == 1 {
                break;
            }
        }
        if !tracks.is_empty() {
            let name = if playlists.len() > 1 { fallback_name.to_string() } else { picked_name };
            return Ok((name, tracks, false));
        }
    }
    if let Some(arr) = root.as_array() {
        let tracks = arr.iter().filter_map(json_track_object).collect::<Vec<_>>();
        if !tracks.is_empty() {
            return Ok((fallback_name.to_string(), tracks, false));
        }
    }
    Err("Unrecognized Spotify JSON format. Use YourLibrary.json, Playlist1.json, or Exportify CSV.".to_string())
}

fn json_track_object(v: &Value) -> Option<SpotifyTrack> {
    if !v.is_object() {
        return None;
    }
    let title = v
        .get("trackName")
        .or_else(|| v.get("track"))
        .or_else(|| v.get("title"))
        .or_else(|| v.get("name"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())?
        .to_string();
    let artist = v
        .get("artistName")
        .or_else(|| v.get("artist"))
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| {
            v.get("artists").and_then(Value::as_array).map(|arr| {
                arr.iter()
                    .filter_map(|a| a.as_str().or_else(|| a.get("name").and_then(Value::as_str)))
                    .collect::<Vec<_>>()
                    .join(", ")
            })
        })
        .unwrap_or_default();
    let album = v
        .get("albumName")
        .or_else(|| v.get("album"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let duration_ms = v
        .get("duration_ms")
        .or_else(|| v.get("durationMs"))
        .or_else(|| v.get("duration"))
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let isrc = v
        .get("isrc")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| s.len() >= 10)
        .map(str::to_string);
    let source_id = v
        .get("trackUri")
        .or_else(|| v.get("uri"))
        .or_else(|| v.get("id"))
        .and_then(Value::as_str)
        .and_then(|s| spotify_id_from_uri(s).or_else(|| (!s.is_empty()).then(|| s.to_string())))
        .unwrap_or_else(|| fallback_source_id(&title, &artist));
    Some(SpotifyTrack {
        source_id,
        title,
        artist,
        album,
        duration_ms,
        added_at_ms: None,
        isrc,
        cover_url: None,
    })
}

fn parse_csv_import(text: &str) -> Result<Vec<SpotifyTrack>, String> {
    let rows = parse_csv_rows(text);
    if rows.is_empty() {
        return Err("CSV file has no header row.".to_string());
    }
    let header: Vec<String> = rows[0].iter().map(|h| h.trim().to_lowercase()).collect();
    let find_col = |names: &[&str]| -> Option<usize> {
        names.iter().find_map(|name| header.iter().position(|h| h == name))
    };
    let title_col = find_col(&["track name", "title", "name", "song"])
        .ok_or_else(|| "CSV is missing a Track Name column.".to_string())?;
    let artist_col = find_col(&["artist name(s)", "artist", "artists", "artist name"]);
    let album_col = find_col(&["album name", "album"]);
    let dur_col = find_col(&["duration (ms)", "track duration (ms)", "duration_ms", "duration"]);
    let uri_col = find_col(&["track uri", "spotify uri", "uri", "track id", "id"]);
    let isrc_col = find_col(&["isrc", "track isrc"]);

    let mut out = Vec::new();
    for cols in rows.iter().skip(1) {
        let get = |idx: Option<usize>| idx.and_then(|i| cols.get(i)).map(|s| s.trim()).unwrap_or("");
        let title = get(Some(title_col));
        if title.is_empty() {
            continue;
        }
        let artist = get(artist_col).replace(';', ", ");
        let album = get(album_col).to_string();
        let duration_ms = get(dur_col).parse::<i64>().unwrap_or(0);
        let isrc = Some(get(isrc_col)).filter(|s| s.len() >= 10).map(str::to_string);
        let raw_uri = get(uri_col);
        let source_id = if !raw_uri.is_empty() {
            spotify_id_from_uri(raw_uri).unwrap_or_else(|| raw_uri.to_string())
        } else {
            fallback_source_id(title, &artist)
        };
        out.push(SpotifyTrack {
            source_id,
            title: title.to_string(),
            artist,
            album,
            duration_ms,
            added_at_ms: None,
            isrc,
            cover_url: None,
        });
    }
    Ok(out)
}

pub(crate) fn parse_csv_rows(text: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if in_quotes {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(c);
            }
        } else {
            match c {
                '"' => in_quotes = true,
                ',' => {
                    row.push(std::mem::take(&mut field));
                }
                '\n' => {
                    row.push(std::mem::take(&mut field));
                    if row.iter().any(|s| !s.trim().is_empty()) {
                        rows.push(std::mem::take(&mut row));
                    } else {
                        row.clear();
                    }
                }
                '\r' => {}
                _ => field.push(c),
            }
        }
    }
    row.push(field);
    if row.iter().any(|s| !s.trim().is_empty()) {
        rows.push(row);
    }
    rows
}

fn fallback_source_id(title: &str, artist: &str) -> String {
    format!("imp:{}|{}", fold_phrase(title), fold_phrase(artist))
}

// returns Ok(Some((matched, cache_hit))) | Ok(None) | Err(youtube_error)
pub async fn match_track(
    innertube: &InnerTube,
    store: &SpotifyStore,
    track: &SpotifyTrack,
) -> Result<Option<(MatchedTrack, bool)>, String> {
    // Tier 1: O(1) trackMap cache (pinned matches are always respected)
    if let Some(hit) = store.get_match(&track.source_id) {
        return Ok(Some((hit, true)));
    }
    match match_track_uncached(innertube, track).await? {
        Some(m) => {
            store.put_match(track.source_id.clone(), m.clone());
            Ok(Some((m, false)))
        }
        None => Ok(None),
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::fs;
    use crate::youtube::models::{AlbumRef, ArtistRef};

    fn sample_song(id: &str, title: &str, artist: &str, album: Option<&str>, duration: i64, mv_type: Option<&str>) -> SongItem {
        SongItem {
            id: id.into(),
            title: title.into(),
            artists: vec![ArtistRef { name: artist.into(), id: None }],
            album: album.map(|a| AlbumRef { id: String::new(), name: a.into() }),
            duration: Some(duration),
            thumbnail: String::new(),
            explicit: false,
            music_video_type: mv_type.map(str::to_string),
            source: None,
        }
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("natki-spotify-test-{name}-{}", uuid::Uuid::new_v4()));
        let _ = fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn pkce_challenge_matches_rfc7636_vector() {
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(pkce_challenge(verifier), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    }

    #[test]
    fn parse_spotify_track_entry_handles_track_item_and_skips_episodes() {
        let legacy = serde_json::json!({
            "added_at": "2025-05-01T12:00:00Z",
            "track": {
                "id": "abc1234567890",
                "type": "track",
                "name": "Em Của Ngày Hôm Qua",
                "artists": [{"name": "Sơn Tùng M-TP"}],
                "album": {"name": "m-tp M-TP"},
                "duration_ms": 230000,
                "external_ids": {"isrc": "VNAA12345678"}
            }
        });
        let modern = serde_json::json!({
            "item": {
                "id": "xyz9876543210",
                "type": "track",
                "name": "夜に駆ける",
                "artists": [{"name": "YOASOBI"}],
                "album": {"name": "THE BOOK"},
                "duration_ms": 261000,
                "external_ids": {"isrc": "JPP302000123"}
            }
        });
        let episode = serde_json::json!({
            "track": { "id": "ep1", "type": "episode", "name": "Some Podcast" }
        });

        let t1 = parse_spotify_track_entry(&legacy).expect("legacy track should parse");
        assert_eq!(t1.source_id, "abc1234567890");
        assert_eq!(t1.isrc.as_deref(), Some("VNAA12345678"));
        assert!(t1.added_at_ms.is_some());

        let t2 = parse_spotify_track_entry(&modern).expect("modern item should parse");
        assert_eq!(t2.title, "夜に駆ける");
        assert_eq!(t2.isrc.as_deref(), Some("JPP302000123"));

        assert!(parse_spotify_track_entry(&episode).is_none());
    }

    #[test]
    fn parse_import_file_handles_exportify_csv_and_spotify_json() {
        let csv = "\u{feff}Track URI,Track Name,Artist Name(s),Album Name,Duration (ms),ISRC\r\n\
spotify:track:1111111111111111111111,\"Love, \"\"Again\"\"\",\"A, B\",Album One,180000,USRC17607839\r\n\
spotify:track:2222222222222222222222,Đom Đóm,Jack,Single,245000,\r\n";
        let (name, tracks, is_liked) = parse_import_file(csv, "my_favorites.csv").unwrap();
        assert_eq!(name, "my_favorites");
        assert!(!is_liked);
        assert_eq!(tracks.len(), 2);
        assert_eq!(tracks[0].title, "Love, \"Again\"");
        assert_eq!(tracks[0].artist, "A, B");
        assert_eq!(tracks[0].source_id, "1111111111111111111111");
        assert_eq!(tracks[0].isrc.as_deref(), Some("USRC17607839"));
        assert_eq!(tracks[1].title, "Đom Đóm");

        let your_lib = r#"{"tracks":[{"artist":"Hikaru Utada","album":"First Love","track":"First Love","uri":"spotify:track:3333333333333333333333"}]}"#;
        let (name, tracks, is_liked) = parse_import_file(your_lib, "YourLibrary.json").unwrap();
        assert_eq!(name, "Spotify Liked Songs");
        assert!(is_liked);
        assert_eq!(tracks.len(), 1);
        assert_eq!(tracks[0].artist, "Hikaru Utada");

        let pl_json = r#"{"playlists":[{"name":"Late Night","items":[{"track":{"trackName":"Midnight","artistName":"Artist X","albumName":"Night","trackUri":"spotify:track:4444444444444444444444"}}]}]}"#;
        let (name, tracks, is_liked) = parse_import_file(pl_json, "Playlist1.json").unwrap();
        assert_eq!(name, "Late Night");
        assert!(!is_liked);
        assert_eq!(tracks[0].source_id, "4444444444444444444444");
    }

    #[test]
    fn parse_spotify_link_handles_all_formats() {
        assert_eq!(
            parse_spotify_link("https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M?si=123"),
            Some((SpotifyLinkKind::Playlist, "37i9dQZF1DXcBWIGoYBM5M".into()))
        );
        assert_eq!(
            parse_spotify_link("https://open.spotify.com/intl-vi/embed/album/4aawyAB9vmqN3uQ7FjRGTy"),
            Some((SpotifyLinkKind::Album, "4aawyAB9vmqN3uQ7FjRGTy".into()))
        );
        assert_eq!(
            parse_spotify_link("spotify:track:11dFghVXANMlKmJXsNCbNl"),
            Some((SpotifyLinkKind::Track, "11dFghVXANMlKmJXsNCbNl".into()))
        );
    }

    #[test]
    fn store_atomic_roundtrip_and_pinned_preservation() {
        let dir = temp_dir("roundtrip");
        let store = SpotifyStore::open(&dir);
        let pinned_song = sample_song("pinned_vid", "Song", "Artist", None, 200, Some("MUSIC_VIDEO_TYPE_ATV"));
        let other_song = sample_song("other_vid", "Song", "Artist", None, 201, Some("MUSIC_VIDEO_TYPE_UGC"));

        store.pin_match("sp1".into(), pinned_song.clone());
        store.put_match("sp1".into(), make_matched(other_song, 0.7));
        assert_eq!(store.get_match("sp1").unwrap().video_id, "pinned_vid");

        store.record_sync_result(
            Vec::new(),
            Some(UndoBatch { liked_ids: vec!["pinned_vid".into()], ..Default::default() }),
            1234,
        );
        let reloaded = SpotifyStore::open(&dir);
        assert_eq!(reloaded.get_match("sp1").unwrap().video_id, "pinned_vid");
        assert!(reloaded.snapshot().has_undo);
        let undone = reloaded.take_undo().unwrap();
        assert_eq!(undone.liked_ids, vec!["pinned_vid"]);
        assert!(!reloaded.snapshot().has_undo);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn spotify_error_detail_reads_json_and_plain_text_bodies() {
        assert_eq!(
            spotify_error_detail(r#"{"error":{"status":403,"message":"Insufficient client scope"}}"#, Some("Forbidden")),
            "Insufficient client scope"
        );
        assert_eq!(
            spotify_error_detail("User not registered in the Developer Dashboard\n", Some("Forbidden")),
            "User not registered in the Developer Dashboard"
        );
        let long_msg = "x".repeat(220);
        assert_eq!(spotify_error_detail(&long_msg, Some("Forbidden")).chars().count(), 160);
        assert_eq!(spotify_error_detail("   ", Some("Forbidden")), "Forbidden");
    }

    #[test]
    fn pathfinder_collectors_parse_playlists_and_tracks_skipping_episodes() {
        let lib_json = serde_json::json!({
            "data": {
                "me": {
                    "libraryV3": {
                        "items": [
                            {
                                "item": {
                                    "_uri": "spotify:playlist:37i9dQZF1DXcBWIGoYBM5M",
                                    "data": {
                                        "__typename": "Playlist",
                                        "name": "Today Hits",
                                        "content": { "totalCount": 50 },
                                        "images": {
                                            "items": [{
                                                "sources": [
                                                    { "url": "https://i.scdn.co/image/large", "width": 640 },
                                                    { "url": "https://i.scdn.co/image/small", "width": 300 },
                                                    { "url": "https://i.scdn.co/image/tiny", "width": 64 }
                                                ]
                                            }]
                                        }
                                    }
                                }
                            },
                            { "item": { "_uri": "spotify:user:alice:playlist:4aawyAB9vmqN3uQ7FjRGTy", "data": { "__typename": "Playlist", "name": "Chill Mix" } } }
                        ]
                    }
                }
            }
        });
        let mut pls = HashMap::new();
        collect_pathfinder_playlists(&lib_json, None, &mut pls);
        assert_eq!(pls.len(), 2);
        assert_eq!(pls["37i9dQZF1DXcBWIGoYBM5M"].name, "Today Hits");
        assert_eq!(pls["37i9dQZF1DXcBWIGoYBM5M"].tracks_total, 50);
        assert_eq!(pls["37i9dQZF1DXcBWIGoYBM5M"].cover_url.as_deref(), Some("https://i.scdn.co/image/small"));
        assert_eq!(pls["4aawyAB9vmqN3uQ7FjRGTy"].name, "Chill Mix");
        assert_eq!(pls["4aawyAB9vmqN3uQ7FjRGTy"].cover_url, None);

        let tracks_json = serde_json::json!({
            "items": [
                {
                    "__typename": "Track",
                    "uri": "spotify:track:11dFghVXANMlKmJXsNCbNl",
                    "name": "Cut To The Feeling",
                    "artists": { "items": [{ "profile": { "name": "Carly Rae Jepsen" } }] },
                    "albumOfTrack": { "name": "Dedicated" },
                    "duration": { "totalMilliseconds": 207959 }
                },
                {
                    "__typename": "Episode",
                    "uri": "spotify:episode:9999999999999999999999",
                    "name": "Ignored Podcast"
                }
            ]
        });
        let mut tracks = Vec::new();
        collect_pathfinder_tracks(&tracks_json, None, &mut tracks);
        assert_eq!(tracks.len(), 1);
        assert_eq!(tracks[0].source_id, "11dFghVXANMlKmJXsNCbNl");
        assert_eq!(tracks[0].artist, "Carly Rae Jepsen");
        assert_eq!(tracks[0].album, "Dedicated");
        assert_eq!(tracks[0].duration_ms, 207959);
    }

    #[test]
    fn collects_pathfinder_followed_artists() {
        let lib_json = serde_json::json!({
            "data": {
                "me": {
                    "libraryV3": {
                        "items": [
                            {
                                "item": {
                                    "_uri": "spotify:artist:1Xyo4u8uXC1ZmMpatF05PJ",
                                    "data": {
                                        "__typename": "Artist",
                                        "profile": { "name": "The Weeknd" },
                                        "visuals": {
                                            "avatarImage": {
                                                "sources": [
                                                    { "url": "https://i.scdn.co/image/weeknd.jpg", "width": 640 }
                                                ]
                                            }
                                        }
                                    }
                                }
                            },
                            {
                                "item": {
                                    "_uri": "spotify:playlist:37i9dQZF1DXcBWIGoYBM5M",
                                    "data": { "__typename": "Playlist", "name": "Ignored" }
                                }
                            }
                        ]
                    }
                }
            }
        });
        let mut out = HashMap::new();
        collect_pathfinder_artists(&lib_json, None, &mut out);
        assert_eq!(out.len(), 1);
        assert_eq!(out["1Xyo4u8uXC1ZmMpatF05PJ"].name, "The Weeknd");
        assert_eq!(out["1Xyo4u8uXC1ZmMpatF05PJ"].cover_url.as_deref(), Some("https://i.scdn.co/image/weeknd.jpg"));
    }

    #[test]
    fn web_session_roundtrip_and_disconnect_preserves_cache() {
        let dir = temp_dir("web-session");
        let store = SpotifyStore::open(&dir);
        let mut queries = HashMap::new();
        queries.insert(
            "libraryV3".into(),
            SavedPathfinderQuery {
                name: "libraryV3".into(),
                hash: "abc123".into(),
                url: default_pathfinder_url(),
                post: true,
            },
        );
        store.set_web_session(
            WebSessionCapture {
                access_token: Some("tok_12345678901234567890".into()),
                sp_dc: Some("sp_dc_cookie_value_12345".into()),
                client_token: Some("ct_xyz".into()),
                client_id: Some("cid_web".into()),
                client_version: Some("1.2.3".into()),
                app_platform: Some("WebPlayer".into()),
                app_version: Some("1.2.3.4".into()),
                pathfinder_queries: queries,
            },
            Some("Tomato".into()),
        );
        store.pin_match(
            "sp1".into(),
            sample_song("yt1", "Song", "Artist", None, 200, Some("MUSIC_VIDEO_TYPE_ATV")),
        );

        let reloaded = SpotifyStore::open(&dir);
        let snap = reloaded.snapshot();
        assert!(snap.connected);
        assert_eq!(snap.display_name.as_deref(), Some("Tomato"));
        assert!(reloaded.web_session().pathfinder_queries.contains_key("libraryV3"));

        reloaded.disconnect();
        let after = reloaded.snapshot();
        assert!(!after.connected);
        assert!(reloaded.web_session().sp_dc.is_none());
        assert!(reloaded.web_session().pathfinder_queries.is_empty());
        assert_eq!(reloaded.get_match("sp1").unwrap().video_id, "yt1");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn extract_pathfinder_hashes_finds_tuple_and_object_forms() {
        let h1 = "a".repeat(64);
        let h2 = "b".repeat(64);
        let h3 = "c".repeat(64);
        let sample = format!(
            r#"var x = ["libraryV3","query","{h1}"]; var y = {{operationName:"fetchLibraryTracks",extensions:{{sha256Hash:"{h2}"}}}}; var z = ["fetchPlaylistContents","query","{h3}"];"#
        );
        let found = extract_pathfinder_hashes(&sample);
        assert_eq!(found["libraryV3"].hash, h1);
        assert_eq!(found["fetchLibraryTracks"].hash, h2);
        assert_eq!(found["fetchPlaylistContents"].hash, h3);
    }

    #[test]
    fn config_playlist_and_track_filters_work() {
        let old_json = r#"{"clientId":"","syncLiked":true,"syncPlaylists":true}"#;
        let cfg: SpotifyConfig = serde_json::from_str(old_json).unwrap();
        assert!(cfg.selected_playlists.is_none());
        assert!(cfg.is_playlist_selected("any_pl"));
        assert!(!cfg.is_track_excluded("t1"));

        let custom = SpotifyConfig {
            selected_playlists: Some(vec!["pl_a".into()]),
            excluded_tracks: vec!["t_skip".into()],
            ..SpotifyConfig::default()
        };
        assert!(custom.is_playlist_selected("pl_a"));
        assert!(!custom.is_playlist_selected("pl_b"));
        assert!(custom.is_track_excluded("t_skip"));
        assert!(!custom.is_track_excluded("t_keep"));
    }

    #[test]
    fn cached_playlists_persist_and_clear_on_disconnect() {
        let dir = temp_dir("cached-playlists");
        let store = SpotifyStore::open(&dir);
        let list = vec![SpotifyPlaylistMeta {
            id: "pl_1".into(),
            name: "Late Night".into(),
            snapshot_id: "snap1".into(),
            tracks_total: 42,
            cover_url: Some("https://i.scdn.co/image/cover".into()),
        }];
        store.set_cached_playlists(list.clone());

        let reloaded = SpotifyStore::open(&dir);
        assert_eq!(reloaded.snapshot().cached_playlists, list);

        // backward-compat: legacy entry without coverUrl still deserializes
        let legacy: SpotifyPlaylistMeta =
            serde_json::from_str(r#"{"id":"pl_old","name":"Old","snapshotId":"","tracksTotal":3}"#).unwrap();
        assert_eq!(legacy.cover_url, None);

        reloaded.disconnect();
        let after = SpotifyStore::open(&dir);
        assert!(after.snapshot().cached_playlists.is_empty());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn put_match_deferred_batches_disk_writes_and_respects_pins() {
        let dir = temp_dir("deferred-matches");
        let store = SpotifyStore::open(&dir);
        let pinned_song = sample_song("pin_id", "Pinned", "Artist", None, 180, None);
        let auto_song = sample_song("auto_id", "Auto", "Artist", None, 180, None);
        let other_song = sample_song("other_id", "Other", "Artist", None, 180, None);

        store.pin_match("sp:1".into(), pinned_song);
        store.put_match_deferred("sp:1".into(), make_matched(other_song, 0.9));
        store.put_match_deferred("sp:2".into(), make_matched(auto_song, 0.8));

        // Before flush, sp:2 exists in memory only
        assert_eq!(store.get_match("sp:1").unwrap().song.id, "pin_id");
        assert_eq!(store.get_match("sp:2").unwrap().song.id, "auto_id");
        let on_disk_before = SpotifyStore::open(&dir);
        assert!(on_disk_before.get_match("sp:2").is_none());

        store.flush();
        let on_disk_after = SpotifyStore::open(&dir);
        assert_eq!(on_disk_after.get_match("sp:1").unwrap().song.id, "pin_id");
        assert_eq!(on_disk_after.get_match("sp:2").unwrap().song.id, "auto_id");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn recovers_credentials_from_schema_drifted_or_bak_store() {
        let dir = temp_dir("recover");
        let path = dir.join(STORE_FILE);
        // Schema drift in trackMap must preserve spDc and accessToken
        fs::write(
            &path,
            r#"{"spDc":"valid_sp_dc_cookie_1234567890","accessToken":"valid_access_token_1234567890","displayName":"Kan","trackMap":{"bad":"oops"}}"#,
        )
        .unwrap();
        let recovered = SpotifyStore::open(&dir);
        assert!(recovered.snapshot().connected);
        assert_eq!(recovered.snapshot().display_name.as_deref(), Some("Kan"));

        // Save once to create valid .bak on next write, then corrupt primary file
        recovered.set_display_name("Kan2".into());
        fs::write(&path, "{truncated json").unwrap();
        let from_bak = SpotifyStore::open(&dir);
        assert!(from_bak.snapshot().connected);
        let kept = fs::read_dir(&dir).unwrap().flatten().any(|e| e.file_name().to_string_lossy().contains(".corrupt-"));
        assert!(kept, "the damaged file is kept");
        let _ = fs::remove_dir_all(&dir);
    }


    fn token_store(player: impl Fn(String) -> Result<Renewed, String> + Send + Sync + 'static) -> (SpotifyStore, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("natki-renew-{}", new_playlist_id()));
        let store = SpotifyStore::open(&dir);
        let old = WebSessionCapture { access_token: Some("old".repeat(10)), sp_dc: Some("c".repeat(20)), ..Default::default() };
        store.set_web_session(old, Some("Mai".into()));
        store.use_player(Arc::new(move |sp_dc| {
            let end = player(sp_dc);
            Box::pin(async move {
                tokio::time::sleep(Duration::from_millis(20)).await;
                end
            })
        }));
        (store, dir)
    }

    #[tokio::test]
    async fn an_old_token_is_renewed_once_for_everyone_who_asks() {
        let opened = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = opened.clone();
        let (store, dir) = token_store(move |sp_dc| {
            assert_eq!(sp_dc, "c".repeat(20));
            count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(Renewed::Session(Box::new(WebSessionCapture { access_token: Some("new".repeat(10)), client_token: Some("second".into()), ..Default::default() })))
        });
        let signed_in_at = store.card().signed_in.unwrap().at;
        let (a, b) = tokio::join!(refresh_access_token_from_cookie(&store), refresh_access_token_from_cookie(&store));
        assert_eq!((a.unwrap(), b.unwrap()), ("new".repeat(10), "new".repeat(10)));
        assert_eq!(opened.load(std::sync::atomic::Ordering::SeqCst), 1);
        let session = store.web_session();
        assert_eq!((session.sp_dc, session.client_token.as_deref()), (Some("c".repeat(20)), Some("second")));
        let card = store.card().signed_in.unwrap();
        assert_eq!((card.at, card.name.as_deref()), (signed_in_at, Some("Mai")), "it is still the same sign-in");
        assert!(card.session["accessToken"].is_null(), "the other device gets a token of its own");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn only_a_dead_cookie_ends_the_sign_in() {
        let (store, dir) = token_store(|_| Err("offline".into()));
        assert!(refresh_access_token_from_cookie(&store).await.unwrap_err().contains("offline"));
        assert!(!refresh_access_token_from_cookie(&store).await.unwrap_err().contains("offline"), "not opened again right away");
        assert!(store.snapshot().connected);
        let _ = std::fs::remove_dir_all(dir);

        let (store, dir) = token_store(|_| Ok(Renewed::SignedOut));
        assert!(refresh_access_token_from_cookie(&store).await.is_err());
        assert!(store.snapshot().needs_reconnect);
        let _ = std::fs::remove_dir_all(dir);
    }
}
