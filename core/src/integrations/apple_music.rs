// Apple Music sync: atomic local store (AppleMusicSync.json), AMP web API client (developer token + media-user-token),
// public link importer, Apple/iTunes XML plist & CSV/JSON importer, reusing Spotify's 5-tier TrackMatcher.

use super::spotify::{self, MatchedTrack, SpotifyTrack, UndoBatch, UnmatchedTrack, BROWSER_UA};
use crate::integrations::shared::{AccountCard, KnownList, LeftOut, Shares, SignedIn};
use crate::secrets::SealedFile;
use crate::youtube::innertube::InnerTube;
use crate::youtube::models::SongItem;
use crate::youtube::search::fold_phrase;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use url::Url;

pub type AppleMusicTrack = SpotifyTrack;

pub const AUTO_SYNC_COOLDOWN_SECS: i64 = 300;
pub const LIBRARY_SONGS_COLLECTION_ID: &str = "apple_music:library";
const STORE_FILE: &str = "AppleMusicSync.json";
// signs in as the user, so it is sealed on disk
const SECRET_FIELDS: &[&str] = &["musicUserToken"];
const AMP_API_BASE: &str = "https://amp-api.music.apple.com";
const TOKEN_MARGIN_SECS: u64 = 600;
const TOKEN_GUESS_SECS: u64 = 6 * 3600;
const TOKEN_RETRY_COOLDOWN_SECS: u64 = 10 * 60;
const MAX_PLAYLIST_PAGES: usize = 50;
const MAX_LIBRARY_PAGES: usize = 200;

#[derive(Default)]
struct SharedDevToken {
    cached: Option<(String, u64)>,
    retry_after: u64,
}

static SHARED_DEV_TOKEN: OnceLock<tokio::sync::Mutex<SharedDevToken>> = OnceLock::new();

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AppleMusicConfig {
    #[serde(default = "default_true")]
    pub sync_library_songs: bool,
    #[serde(default = "default_true")]
    pub sync_playlists: bool,
    #[serde(default)]
    pub auto_sync_on_start: bool,
    #[serde(default)]
    pub auto_download_synced: bool,
    // None means sync all playlists; Some(ids) restricts sync to those Apple Music playlist IDs
    #[serde(default)]
    pub selected_playlists: Option<Vec<String>>,
    // Apple Music track source_ids unchecked by the user (skipped in Library Songs and Playlists sync)
    #[serde(default)]
    pub excluded_tracks: Vec<String>,
}

impl Default for AppleMusicConfig {
    fn default() -> Self {
        Self {
            sync_library_songs: true,
            sync_playlists: true,
            auto_sync_on_start: false,
            auto_download_synced: false,
            selected_playlists: None,
            excluded_tracks: Vec::new(),
        }
    }
}

impl AppleMusicConfig {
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

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppleMusicPlaylistMeta {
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

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncedApplePlaylist {
    #[serde(default)]
    pub apple_id: String,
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

// credentials captured by the short-lived embedded webview sign-in subprocess
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppleSessionCapture {
    #[serde(default)]
    pub music_user_token: Option<String>,
    #[serde(default)]
    pub developer_token: Option<String>,
    #[serde(default)]
    pub storefront: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AppleMusicStoreData {
    #[serde(flatten)]
    config: AppleMusicConfig,
    #[serde(default)]
    music_user_token: Option<String>,
    #[serde(default)]
    developer_token: Option<String>,
    #[serde(default)]
    dev_token_expires_at: u64,
    #[serde(default)]
    storefront: Option<String>,
    #[serde(default)]
    display_name: Option<String>,
    #[serde(default)]
    last_synced_at: Option<i64>,
    #[serde(default)]
    needs_reconnect: bool,
    #[serde(default)]
    track_map: HashMap<String, MatchedTrack>,
    #[serde(default)]
    playlist_map: HashMap<String, SyncedApplePlaylist>,
    #[serde(default)]
    last_undo: Option<UndoBatch>,
    #[serde(default)]
    unmatched: Vec<UnmatchedTrack>,
    #[serde(default)]
    cached_playlists: Vec<AppleMusicPlaylistMeta>,
    #[serde(default)]
    signed_in_at: i64,
    #[serde(default)]
    signed_out_at: i64,
    #[serde(default)]
    left_out_at: i64,
}

// token-free snapshot safe to send to the UI
#[derive(Clone, Debug, Default)]
pub struct AppleMusicSnapshot {
    pub connected: bool,
    pub needs_reconnect: bool,
    pub display_name: Option<String>,
    pub storefront: Option<String>,
    pub config: AppleMusicConfig,
    pub matched_count: usize,
    pub playlist_count: usize,
    pub last_synced_at: Option<i64>,
    pub has_undo: bool,
    pub unmatched: Vec<UnmatchedTrack>,
    pub cached_playlists: Vec<AppleMusicPlaylistMeta>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppleMusicLinkKind {
    Playlist,
    Album,
    Song,
}

#[derive(Clone)]
pub struct AppleMusicStore {
    file: Arc<SealedFile>,
    data: Arc<Mutex<AppleMusicStoreData>>,
}

impl Shares for AppleMusicStore {
    fn card(&self) -> AccountCard {
        let data = self.data.lock().unwrap_or_else(|e| e.into_inner());
        AccountCard {
            signed_in: (Self::has_session(&data)).then(|| SignedIn {
                at: data.signed_in_at,
                name: data.display_name.clone(),
                session: serde_json::to_value(AppleSessionCapture {
                    music_user_token: data.music_user_token.clone(),
                    developer_token: data.developer_token.clone(),
                    storefront: data.storefront.clone(),
                }).unwrap_or_default(),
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

impl AppleMusicStore {
    pub fn open(data_dir: &Path) -> Self {
        let (file, data) = SealedFile::load(data_dir.join(STORE_FILE), SECRET_FIELDS);
        Self { file: Arc::new(file), data: Arc::new(Mutex::new(data)) }
    }

    pub fn now_unix() -> i64 {
        SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
    }

    fn save_locked(&self, data: &AppleMusicStoreData) {
        let _ = self.file.save(data);
    }

    fn has_session(data: &AppleMusicStoreData) -> bool {
        data.music_user_token.as_deref().is_some_and(|t| !t.trim().is_empty()) && !data.needs_reconnect
    }

    pub fn snapshot(&self) -> AppleMusicSnapshot {
        let data = self.data.lock().unwrap_or_else(|e| e.into_inner());
        AppleMusicSnapshot {
            connected: Self::has_session(&data),
            needs_reconnect: data.needs_reconnect,
            display_name: data.display_name.clone(),
            storefront: data.storefront.clone(),
            config: data.config.clone(),
            matched_count: data.track_map.len(),
            playlist_count: data.playlist_map.len(),
            last_synced_at: data.last_synced_at,
            has_undo: data.last_undo.as_ref().is_some_and(|u| !u.is_empty()),
            unmatched: data.unmatched.clone(),
            cached_playlists: data.cached_playlists.clone(),
        }
    }

    pub fn config(&self) -> AppleMusicConfig {
        self.data.lock().unwrap_or_else(|e| e.into_inner()).config.clone()
    }

    pub fn save_config(&self, config: AppleMusicConfig) {
        let mut data = self.data.lock().unwrap_or_else(|e| e.into_inner());
        if data.config.excluded_tracks != config.excluded_tracks {
            data.left_out_at = Self::now_unix();
        }
        data.config = config;
        self.save_locked(&data);
    }

    pub fn set_web_session(&self, cap: AppleSessionCapture, display_name: Option<String>) {
        let mut data = self.data.lock().unwrap_or_else(|e| e.into_inner());
        Self::keep_session(&mut data, cap, display_name, Self::now_unix());
        self.save_locked(&data);
    }

    fn keep_session(data: &mut AppleMusicStoreData, cap: AppleSessionCapture, display_name: Option<String>, at: i64) {
        if let Some(tok) = cap.music_user_token.map(|s| s.trim().to_string()).filter(|s| s.len() >= 16) {
            data.music_user_token = Some(tok);
        }
        if let Some(dev) = cap.developer_token.map(|s| s.trim().to_string()).filter(|s| s.matches('.').count() == 2 && s.len() >= 60) {
            let exp = jwt_exp(&dev).unwrap_or_else(|| Self::now_unix().max(0) as u64 + TOKEN_GUESS_SECS);
            data.developer_token = Some(dev);
            data.dev_token_expires_at = exp;
        }
        if let Some(sf) = cap.storefront.map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty()) {
            data.storefront = Some(sf);
        }
        if let Some(name) = display_name.filter(|s| !s.trim().is_empty()) {
            data.display_name = Some(name);
        }
        data.needs_reconnect = false;
        data.signed_in_at = at;
    }

    pub fn set_manual_token(&self, token: String) -> Result<(), String> {
        let trimmed = token.trim().trim_matches('"').trim_matches('\'').to_string();
        if trimmed.len() < 16 {
            return Err("That Apple Music media-user-token looks too short.".into());
        }
        let mut data = self.data.lock().unwrap_or_else(|e| e.into_inner());
        data.music_user_token = Some(trimmed);
        data.needs_reconnect = false;
        data.signed_in_at = Self::now_unix();
        self.save_locked(&data);
        Ok(())
    }

    pub fn set_developer_token(&self, token: String, expires_at: u64) {
        let mut data = self.data.lock().unwrap_or_else(|e| e.into_inner());
        data.developer_token = Some(token);
        data.dev_token_expires_at = expires_at;
        self.save_locked(&data);
    }

    pub fn set_storefront(&self, storefront: String) {
        let sf = storefront.trim().to_lowercase();
        if sf.is_empty() {
            return;
        }
        let mut data = self.data.lock().unwrap_or_else(|e| e.into_inner());
        data.storefront = Some(sf);
        self.save_locked(&data);
    }

    pub fn set_display_name(&self, name: String) {
        let trimmed = name.trim().to_string();
        if trimmed.is_empty() {
            return;
        }
        let mut data = self.data.lock().unwrap_or_else(|e| e.into_inner());
        data.display_name = Some(trimmed);
        self.save_locked(&data);
    }

    pub fn set_cached_playlists(&self, playlists: Vec<AppleMusicPlaylistMeta>) {
        let mut data = self.data.lock().unwrap_or_else(|e| e.into_inner());
        data.cached_playlists = playlists;
        self.save_locked(&data);
    }

    pub fn update_playlist_track_count(&self, playlist_id: &str, count: usize) {
        let mut data = self.data.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(pl) = data.cached_playlists.iter_mut().find(|p| p.id == playlist_id) {
            if pl.tracks_total != count {
                pl.tracks_total = count;
                self.save_locked(&data);
            }
        }
    }

    pub fn disconnect(&self) {
        let mut data = self.data.lock().unwrap_or_else(|e| e.into_inner());
        Self::drop_session(&mut data);
        data.signed_out_at = Self::now_unix();
        self.save_locked(&data);
    }

    fn drop_session(data: &mut AppleMusicStoreData) {
        data.music_user_token = None;
        data.storefront = None;
        data.display_name = None;
        data.needs_reconnect = false;
        data.cached_playlists.clear();
    }

    pub fn mark_needs_reconnect(&self) {
        let mut data = self.data.lock().unwrap_or_else(|e| e.into_inner());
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

    pub fn playlist_entry(&self, apple_id: &str) -> Option<SyncedApplePlaylist> {
        self.data.lock().unwrap_or_else(|e| e.into_inner()).playlist_map.get(apple_id).cloned()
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

    pub fn put_playlist(&self, entry: SyncedApplePlaylist) {
        let mut data = self.data.lock().unwrap_or_else(|e| e.into_inner());
        data.playlist_map.insert(entry.apple_id.clone(), entry);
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

    fn music_user_token(&self) -> Option<String> {
        self.data
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .music_user_token
            .clone()
            .filter(|t| !t.trim().is_empty())
    }

    fn cached_dev_token(&self) -> Option<(String, u64)> {
        let data = self.data.lock().unwrap_or_else(|e| e.into_inner());
        data.developer_token
            .clone()
            .filter(|t| !t.is_empty())
            .map(|t| (t, data.dev_token_expires_at))
    }
}

pub fn new_playlist_id() -> String {
    spotify::new_playlist_id()
}

// --- Developer Token Scraper & AMP API Client ---

fn jwt_exp(token: &str) -> Option<u64> {
    let payload = token.split('.').nth(1)?;
    let bytes = URL_SAFE_NO_PAD.decode(payload.trim_end_matches('=')).ok()?;
    let json: Value = serde_json::from_slice(&bytes).ok()?;
    json.get("exp").and_then(Value::as_u64)
}

fn extract_apple_scripts(html: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut push = |raw: &str| {
        let trimmed = raw.trim();
        if trimmed.is_empty() || !trimmed.contains(".js") {
            return;
        }
        let abs = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
            trimmed.to_string()
        } else if trimmed.starts_with('/') {
            format!("https://music.apple.com{trimmed}")
        } else {
            format!("https://music.apple.com/{trimmed}")
        };
        if seen.insert(abs.clone()) {
            out.push(abs);
        }
    };
    for part in html.split("/assets/index").skip(1) {
        if let Some(end) = part.find(".js") {
            let suffix = &part[..end + 3];
            if suffix.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '~' | '-' | '_' | '.')) {
                push(&format!("/assets/index{suffix}"));
            }
        }
    }
    for part in html.split("<script").skip(1) {
        let Some(tag_end) = part.find('>') else { continue };
        let tag = &part[..tag_end];
        for needle in ["src=\"", "src='"] {
            if let Some(pos) = tag.find(needle) {
                let quote = &needle[4..5];
                let rest = &tag[pos + 5..];
                if let Some(end) = rest.find(quote) {
                    push(&rest[..end]);
                }
            }
        }
    }
    out
}

pub async fn fetch_developer_token(http: &reqwest::Client) -> Option<(String, u64)> {
    let html = http
        .get("https://music.apple.com/us/browse")
        .header("User-Agent", BROWSER_UA)
        .timeout(Duration::from_secs(12))
        .send()
        .await
        .ok()?
        .text()
        .await
        .ok()?;
    let now = AppleMusicStore::now_unix().max(0) as u64;
    for path in extract_apple_scripts(&html).into_iter().take(6) {
        let Ok(resp) = http.get(&path).header("User-Agent", BROWSER_UA).timeout(Duration::from_secs(15)).send().await else {
            continue;
        };
        let Ok(js) = resp.text().await else { continue };
        let mut fallback: Option<(String, u64)> = None;
        for (pos, _) in js.match_indices("eyJ") {
            let token: String = js[pos..]
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_' || *c == '.')
                .collect();
            if token.matches('.').count() != 2 || token.len() < 80 {
                continue;
            }
            let Some(payload) = token.split('.').nth(1) else { continue };
            let Ok(bytes) = URL_SAFE_NO_PAD.decode(payload.trim_end_matches('=')) else { continue };
            let Ok(claims) = serde_json::from_slice::<Value>(&bytes) else { continue };
            let expires = claims.get("exp").and_then(Value::as_u64).unwrap_or(now + TOKEN_GUESS_SECS);
            if expires <= now + TOKEN_MARGIN_SECS {
                continue;
            }
            if claims.get("iss").and_then(Value::as_str) == Some("AMPWebPlay") {
                return Some((token, expires));
            }
            if fallback.is_none() && claims.get("root_https_origin").is_some() {
                fallback = Some((token, expires));
            }
        }
        if fallback.is_some() {
            return fallback;
        }
    }
    None
}

pub async fn shared_developer_token(http: &reqwest::Client) -> Option<String> {
    let lock = SHARED_DEV_TOKEN.get_or_init(|| tokio::sync::Mutex::new(SharedDevToken::default()));
    let mut state = lock.lock().await;
    let now = AppleMusicStore::now_unix().max(0) as u64;
    if let Some((ref tok, exp)) = state.cached {
        if now + TOKEN_MARGIN_SECS < exp {
            return Some(tok.clone());
        }
    }
    if now < state.retry_after {
        return None;
    }
    match fetch_developer_token(http).await {
        Some((tok, exp)) => {
            state.cached = Some((tok.clone(), exp));
            state.retry_after = 0;
            Some(tok)
        }
        None => {
            state.retry_after = now + TOKEN_RETRY_COOLDOWN_SECS;
            None
        }
    }
}

pub async fn forget_shared_developer_token() {
    if let Some(lock) = SHARED_DEV_TOKEN.get() {
        let mut state = lock.lock().await;
        state.cached = None;
        state.retry_after = 0;
    }
}

async fn seed_shared_developer_token(token: String, expires_at: u64) {
    let lock = SHARED_DEV_TOKEN.get_or_init(|| tokio::sync::Mutex::new(SharedDevToken::default()));
    let mut state = lock.lock().await;
    state.cached = Some((token, expires_at));
    state.retry_after = 0;
}

pub async fn ensure_developer_token(http: &reqwest::Client, store: &AppleMusicStore) -> Result<String, String> {
    let now = AppleMusicStore::now_unix().max(0) as u64;
    if let Some((tok, exp)) = store.cached_dev_token() {
        if now + TOKEN_MARGIN_SECS < exp {
            seed_shared_developer_token(tok.clone(), exp).await;
            return Ok(tok);
        }
    }
    if let Some(tok) = shared_developer_token(http).await {
        let exp = jwt_exp(&tok).unwrap_or(now + TOKEN_GUESS_SECS);
        store.set_developer_token(tok.clone(), exp);
        return Ok(tok);
    }
    Err("Couldn't fetch Apple Music web token. Check your connection and try again.".into())
}

enum AmpError {
    NotFound,
    Unauthorized(String),
    Other(String),
}

impl From<AmpError> for String {
    fn from(err: AmpError) -> Self {
        match err {
            AmpError::NotFound => "Apple Music item not found.".to_string(),
            AmpError::Unauthorized(m) | AmpError::Other(m) => m,
        }
    }
}

fn full_amp_url(path_or_url: &str, ensure_include_catalog: bool) -> String {
    let mut url = if path_or_url.starts_with("http://") || path_or_url.starts_with("https://") {
        path_or_url.to_string()
    } else {
        format!("{AMP_API_BASE}{path_or_url}")
    };
    if ensure_include_catalog && !url.contains("include=catalog") {
        url.push_str(if url.contains('?') { "&include=catalog" } else { "?include=catalog" });
    }
    url
}

async fn amp_get(
    http: &reqwest::Client,
    store: &AppleMusicStore,
    path_or_url: &str,
    ensure_include_catalog: bool,
) -> Result<Value, AmpError> {
    let Some(user_token) = store.music_user_token() else {
        store.mark_needs_reconnect();
        return Err(AmpError::Unauthorized("Apple Music is not signed in. Click Sign in with Apple Music first.".into()));
    };
    let url = full_amp_url(path_or_url, ensure_include_catalog);
    let mut dev_token = ensure_developer_token(http, store).await.map_err(AmpError::Other)?;
    let mut refreshed_dev_token = false;

    for attempt in 0..2 {
        let resp = http
            .get(&url)
            .header("Authorization", format!("Bearer {dev_token}"))
            .header("media-user-token", &user_token)
            .header("Origin", "https://music.apple.com")
            .header("Referer", "https://music.apple.com/")
            .header("User-Agent", BROWSER_UA)
            .timeout(Duration::from_secs(20))
            .send()
            .await
            .map_err(|e| AmpError::Other(format!("Couldn't reach Apple Music ({e}).")))?;
        let status = resp.status();
        if status.as_u16() == 404 {
            return Err(AmpError::NotFound);
        }
        if matches!(status.as_u16(), 401 | 403) {
            if attempt == 0 {
                forget_shared_developer_token().await;
                if let Some((fresh, exp)) = fetch_developer_token(http).await {
                    seed_shared_developer_token(fresh.clone(), exp).await;
                    store.set_developer_token(fresh.clone(), exp);
                    dev_token = fresh;
                    refreshed_dev_token = true;
                    continue;
                }
                return Err(AmpError::Other("Couldn't refresh Apple Music web token right now. Try again shortly.".into()));
            }
            // Only mark needs_reconnect when a freshly fetched developer token still receives HTTP 401.
            if refreshed_dev_token && status.as_u16() == 401 {
                store.mark_needs_reconnect();
                return Err(AmpError::Unauthorized("Apple Music session expired. Please sign in again.".into()));
            }
            return Err(AmpError::Other(format!("Apple Music returned HTTP {} — try again shortly.", status.as_u16())));
        }
        if !status.is_success() {
            return Err(AmpError::Other(format!("Apple Music returned HTTP {}.", status.as_u16())));
        }
        return resp
            .json::<Value>()
            .await
            .map_err(|e| AmpError::Other(format!("Invalid response from Apple Music ({e}).")));
    }
    Err(AmpError::Other("Apple Music request failed after retrying.".into()))
}

async fn amp_catalog_get(http: &reqwest::Client, store: &AppleMusicStore, path_or_url: &str) -> Result<Value, String> {
    let url = full_amp_url(path_or_url, false);
    let mut dev_token = ensure_developer_token(http, store).await?;

    for attempt in 0..2 {
        let resp = http
            .get(&url)
            .header("Authorization", format!("Bearer {dev_token}"))
            .header("Origin", "https://music.apple.com")
            .header("Referer", "https://music.apple.com/")
            .header("User-Agent", BROWSER_UA)
            .timeout(Duration::from_secs(20))
            .send()
            .await
            .map_err(|e| format!("Couldn't reach Apple Music ({e})."))?;
        let status = resp.status();
        if matches!(status.as_u16(), 401 | 403) {
            if attempt == 0 {
                forget_shared_developer_token().await;
                if let Some((fresh, exp)) = fetch_developer_token(http).await {
                    seed_shared_developer_token(fresh.clone(), exp).await;
                    store.set_developer_token(fresh.clone(), exp);
                    dev_token = fresh;
                    continue;
                }
            }
            return Err("Couldn't access Apple Music catalog right now.".into());
        }
        if status.as_u16() == 404 {
            return Err("This Apple Music link was not found or is private.".into());
        }
        if !status.is_success() {
            return Err(format!("Apple Music returned HTTP {}.", status.as_u16()));
        }
        return resp
            .json::<Value>()
            .await
            .map_err(|e| format!("Invalid response from Apple Music ({e})."));
    }
    Err("Couldn't access Apple Music catalog right now.".into())
}

// --- Artwork & JSON Parsers ---

pub fn format_artwork_url(template: &str, size: u32) -> String {
    let s = size.to_string();
    let filled = template
        .replace("{w}", &s)
        .replace("{h}", &s)
        .replace("{f}", "jpg")
        .replace("{c}", "cc");
    for ext in [".jpg", ".jpeg", ".png", ".webp"] {
        if let Some(stem) = filled.strip_suffix(ext) {
            return format!("{stem}.jpg");
        }
    }
    filled
}

pub fn parse_amp_playlists(json: &Value) -> Vec<AppleMusicPlaylistMeta> {
    let mut out = Vec::new();
    for item in json.get("data").and_then(Value::as_array).into_iter().flatten() {
        let Some(id) = item.get("id").and_then(Value::as_str).filter(|s| !s.is_empty()) else {
            continue;
        };
        let attrs = item.get("attributes");
        let name = attrs
            .and_then(|a| a.get("name"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Untitled Playlist")
            .to_string();
        let snapshot_id = attrs
            .and_then(|a| a.get("lastModifiedDate").or_else(|| a.get("dateAdded")))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let tracks_total = attrs
            .and_then(|a| a.get("trackCount"))
            .and_then(Value::as_u64)
            .or_else(|| item.pointer("/relationships/tracks/meta/total").and_then(Value::as_u64))
            .unwrap_or(0) as usize;
        let cover_url = attrs
            .and_then(|a| a.pointer("/artwork/url"))
            .and_then(Value::as_str)
            .filter(|s| s.starts_with("https://") || s.starts_with("http://"))
            .map(|tpl| format_artwork_url(tpl, 256));
        out.push(AppleMusicPlaylistMeta {
            id: id.to_string(),
            name,
            snapshot_id,
            tracks_total,
            cover_url,
        });
    }
    out
}

pub fn parse_amp_track(item: &Value) -> Option<AppleMusicTrack> {
    let item_type = item.get("type").and_then(Value::as_str).unwrap_or_default();
    if matches!(item_type, "library-music-videos" | "music-videos" | "podcasts" | "audiobooks") {
        return None;
    }
    let attrs = item.get("attributes")?;
    let title = attrs.get("name").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())?.to_string();
    let artist = attrs.get("artistName").and_then(Value::as_str).unwrap_or_default().trim().to_string();
    let album = attrs.get("albumName").and_then(Value::as_str).unwrap_or_default().trim().to_string();
    let duration_ms = attrs.get("durationInMillis").and_then(Value::as_i64).unwrap_or(0);
    let catalog_id = attrs
        .pointer("/playParams/catalogId")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .or_else(|| item.pointer("/relationships/catalog/data/0/id").and_then(Value::as_str).filter(|s| !s.is_empty()));
    let raw_id = catalog_id
        .or_else(|| item.get("id").and_then(Value::as_str).filter(|s| !s.is_empty()))
        .map(str::to_string)
        .unwrap_or_else(|| fallback_source_id(&title, &artist));
    let source_id = if raw_id.starts_with("am:") || raw_id.starts_with("imp:") {
        raw_id
    } else {
        format!("am:{raw_id}")
    };
    let isrc = attrs
        .get("isrc")
        .and_then(Value::as_str)
        .or_else(|| item.pointer("/relationships/catalog/data/0/attributes/isrc").and_then(Value::as_str))
        .map(str::trim)
        .filter(|s| s.len() >= 10)
        .map(str::to_string);
    let cover_url = attrs
        .pointer("/artwork/url")
        .and_then(Value::as_str)
        .filter(|s| s.starts_with("https://") || s.starts_with("http://"))
        .map(|tpl| format_artwork_url(tpl, 128));
    Some(AppleMusicTrack {
        source_id,
        title,
        artist,
        album,
        duration_ms,
        added_at_ms: None,
        isrc,
        cover_url,
    })
}

pub fn parse_amp_tracks(json: &Value) -> Vec<AppleMusicTrack> {
    json.get("data")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(parse_amp_track)
        .collect()
}

// --- Account API ---

pub async fn verify_session(http: &reqwest::Client, store: &AppleMusicStore) -> Result<String, String> {
    let sf_json = amp_get(http, store, "/v1/me/storefront", false).await?;
    let storefront = sf_json
        .pointer("/data/0/id")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "us".to_string());
    store.set_storefront(storefront.clone());

    let mut display_name = None;
    if let Ok(profile) = amp_get(http, store, "/v1/me/social/profiles", false).await {
        if let Some(attrs) = profile.pointer("/data/0/attributes") {
            display_name = attrs
                .get("name")
                .or_else(|| attrs.get("handle"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
        }
    }
    let final_name = display_name.unwrap_or_else(|| format!("Apple Music ({})", storefront.to_uppercase()));
    store.set_display_name(final_name.clone());
    Ok(final_name)
}

pub async fn fetch_playlists_session(http: &reqwest::Client, store: &AppleMusicStore) -> Result<Vec<AppleMusicPlaylistMeta>, String> {
    let mut all = Vec::new();
    let mut seen = HashSet::new();
    let mut next = Some("/v1/me/library/playlists?limit=100".to_string());
    let mut pages = 0usize;

    while let Some(path) = next.take() {
        if pages >= MAX_PLAYLIST_PAGES {
            break;
        }
        pages += 1;
        let json = match amp_get(http, store, &path, false).await {
            Ok(v) => v,
            Err(AmpError::NotFound) => break,
            Err(e) => return Err(e.into()),
        };
        for pl in parse_amp_playlists(&json) {
            if seen.insert(pl.id.clone()) {
                all.push(pl);
            }
        }
        next = json
            .get("next")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
    }
    Ok(all)
}

pub async fn fetch_playlist_tracks_session(
    http: &reqwest::Client,
    store: &AppleMusicStore,
    playlist_id: &str,
) -> Result<Vec<AppleMusicTrack>, String> {
    let mut tracks = Vec::new();
    let mut next = Some(format!("/v1/me/library/playlists/{playlist_id}/tracks?limit=100&include=catalog"));
    let mut pages = 0usize;

    while let Some(path) = next.take() {
        if pages >= MAX_LIBRARY_PAGES {
            break;
        }
        pages += 1;
        let json = match amp_get(http, store, &path, true).await {
            Ok(v) => v,
            Err(AmpError::NotFound) => {
                if pages == 1 {
                    store.update_playlist_track_count(playlist_id, 0);
                    return Ok(Vec::new());
                }
                break;
            }
            Err(e) => return Err(e.into()),
        };
        tracks.extend(parse_amp_tracks(&json));
        next = json
            .get("next")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
    }
    store.update_playlist_track_count(playlist_id, tracks.len());
    Ok(tracks)
}

pub async fn fetch_library_songs_session(
    http: &reqwest::Client,
    store: &AppleMusicStore,
    known_ids: &HashSet<String>,
    incremental: bool,
) -> Result<Vec<AppleMusicTrack>, String> {
    let mut tracks = Vec::new();
    let mut next = Some("/v1/me/library/songs?limit=100&include=catalog".to_string());
    let mut pages = 0usize;

    while let Some(path) = next.take() {
        if pages >= MAX_LIBRARY_PAGES {
            break;
        }
        pages += 1;
        let json = match amp_get(http, store, &path, true).await {
            Ok(v) => v,
            Err(AmpError::NotFound) => {
                if pages == 1 {
                    return Ok(Vec::new());
                }
                break;
            }
            Err(e) => return Err(e.into()),
        };
        for track in parse_amp_tracks(&json) {
            if incremental && known_ids.contains(&track.source_id) {
                continue;
            }
            tracks.push(track);
        }
        next = json
            .get("next")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
    }
    Ok(tracks)
}

// --- Public Link Importer (no login required) ---

// returns (kind, storefront, id)
pub fn parse_apple_music_url(input: &str) -> Option<(AppleMusicLinkKind, String, String)> {
    let trimmed = input.trim();
    let parsed = Url::parse(trimmed).ok()?;
    let host = parsed.host_str()?.to_lowercase();
    if !matches!(
        host.as_str(),
        "music.apple.com" | "embed.music.apple.com" | "geo.music.apple.com" | "itunes.apple.com"
    ) {
        return None;
    }
    let segments: Vec<&str> = parsed.path_segments()?.filter(|s| !s.is_empty()).collect();
    if segments.len() < 2 {
        return None;
    }
    let (storefront, rest) = if segments[0].len() == 2 && segments[0].chars().all(|c| c.is_ascii_alphabetic()) {
        (segments[0].to_lowercase(), &segments[1..])
    } else {
        ("us".to_string(), &segments[..])
    };
    if rest.len() < 2 {
        return None;
    }
    let kind_seg = rest[0].to_lowercase();
    let last_id = rest.last()?.trim();
    if last_id.is_empty() {
        return None;
    }
    match kind_seg.as_str() {
        "playlist" => Some((AppleMusicLinkKind::Playlist, storefront, last_id.to_string())),
        "album" => {
            if let Some(song_id) = parsed
                .query_pairs()
                .find(|(k, _)| k == "i")
                .map(|(_, v)| v.trim().to_string())
                .filter(|v| !v.is_empty())
            {
                Some((AppleMusicLinkKind::Song, storefront, song_id))
            } else {
                Some((AppleMusicLinkKind::Album, storefront, last_id.to_string()))
            }
        }
        "song" => Some((AppleMusicLinkKind::Song, storefront, last_id.to_string())),
        _ => None,
    }
}

pub fn parse_itunes_lookup(
    json: &Value,
    kind: AppleMusicLinkKind,
) -> Option<(String, Option<String>, Vec<AppleMusicTrack>)> {
    let results = json.get("results").and_then(Value::as_array)?;
    let upgrade_art = |v: &Value| -> Option<String> {
        v.get("artworkUrl100")
            .and_then(Value::as_str)
            .filter(|s| s.starts_with("https://") || s.starts_with("http://"))
            .map(|u| u.replace("100x100bb.jpg", "600x600bb.jpg"))
    };
    let mut title = String::new();
    let mut cover_url = None;
    let mut tracks = Vec::new();
    for item in results {
        let wrapper = item.get("wrapperType").and_then(Value::as_str).unwrap_or_default();
        if wrapper == "collection" {
            if title.is_empty() {
                title = item.get("collectionName").and_then(Value::as_str).unwrap_or_default().trim().to_string();
            }
            if cover_url.is_none() {
                cover_url = upgrade_art(item);
            }
            continue;
        }
        if wrapper != "track" || item.get("kind").and_then(Value::as_str) == Some("podcast") {
            continue;
        }
        let Some(name) = item.get("trackName").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) else {
            continue;
        };
        let artist = item.get("artistName").and_then(Value::as_str).unwrap_or_default().trim().to_string();
        let album = item.get("collectionName").and_then(Value::as_str).unwrap_or_default().trim().to_string();
        let duration_ms = item.get("trackTimeMillis").and_then(Value::as_i64).unwrap_or(0);
        let art = upgrade_art(item);
        if cover_url.is_none() {
            cover_url = art.clone();
        }
        if title.is_empty() && kind == AppleMusicLinkKind::Song {
            title = name.to_string();
        }
        let source_id = item
            .get("trackId")
            .and_then(Value::as_u64)
            .map(|id| format!("am:{id}"))
            .unwrap_or_else(|| fallback_source_id(name, &artist));
        tracks.push(AppleMusicTrack {
            source_id,
            title: name.to_string(),
            artist,
            album,
            duration_ms,
            added_at_ms: None,
            isrc: None,
            cover_url: art,
        });
    }
    if tracks.is_empty() {
        return None;
    }
    if title.is_empty() {
        title = tracks.first().map(|t| t.title.clone()).unwrap_or_else(|| "Imported from Apple Music".into());
    }
    Some((title, cover_url, tracks))
}

async fn fetch_itunes_lookup(
    http: &reqwest::Client,
    sf: &str,
    kind: AppleMusicLinkKind,
    id: &str,
) -> Result<(String, Option<String>, Vec<AppleMusicTrack>), String> {
    let entity = if kind == AppleMusicLinkKind::Album { "&entity=song" } else { "" };
    let url = format!("https://itunes.apple.com/lookup?id={id}&country={sf}{entity}");
    let json: Value = http
        .get(&url)
        .header("User-Agent", BROWSER_UA)
        .timeout(Duration::from_secs(12))
        .send()
        .await
        .map_err(|e| format!("Couldn't reach iTunes Lookup ({e})."))?
        .json()
        .await
        .map_err(|e| format!("Invalid iTunes Lookup response ({e})."))?;
    parse_itunes_lookup(&json, kind)
        .ok_or_else(|| "No tracks found at that Apple Music link.".to_string())
}

async fn fetch_amp_catalog_link(
    http: &reqwest::Client,
    store: &AppleMusicStore,
    kind: AppleMusicLinkKind,
    sf: &str,
    id: &str,
) -> Result<(AppleMusicLinkKind, String, Option<String>, Vec<AppleMusicTrack>), String> {
    let endpoint = match kind {
        AppleMusicLinkKind::Playlist => format!("/v1/catalog/{sf}/playlists/{id}?include=tracks"),
        AppleMusicLinkKind::Album => format!("/v1/catalog/{sf}/albums/{id}?include=tracks"),
        AppleMusicLinkKind::Song => format!("/v1/catalog/{sf}/songs/{id}"),
    };
    let root = amp_catalog_get(http, store, &endpoint).await?;
    let entity = root
        .pointer("/data/0")
        .ok_or_else(|| "No item found at that Apple Music link.".to_string())?;
    let title = entity
        .pointer("/attributes/name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Imported from Apple Music")
        .to_string();
    let cover_url = entity
        .pointer("/attributes/artwork/url")
        .and_then(Value::as_str)
        .filter(|s| s.starts_with("https://") || s.starts_with("http://"))
        .map(|tpl| format_artwork_url(tpl, 720));

    let mut tracks = Vec::new();
    match kind {
        AppleMusicLinkKind::Song => {
            if let Some(tr) = parse_amp_track(entity) {
                tracks.push(tr);
            }
        }
        AppleMusicLinkKind::Playlist | AppleMusicLinkKind::Album => {
            if let Some(track_rel) = entity.pointer("/relationships/tracks") {
                tracks.extend(parse_amp_tracks(track_rel));
                let mut next = track_rel
                    .get("next")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                let mut pages = 0usize;
                while let Some(path) = next.take() {
                    if pages >= MAX_PLAYLIST_PAGES {
                        break;
                    }
                    pages += 1;
                    let Ok(page) = amp_catalog_get(http, store, &path).await else { break };
                    tracks.extend(parse_amp_tracks(&page));
                    next = page
                        .get("next")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .map(str::to_string);
                }
            }
        }
    }
    if tracks.is_empty() {
        return Err("No tracks found in that Apple Music link.".to_string());
    }
    Ok((kind, title, cover_url, tracks))
}

pub async fn fetch_public_link(
    http: &reqwest::Client,
    store: &AppleMusicStore,
    input: &str,
) -> Result<(AppleMusicLinkKind, String, Option<String>, Vec<AppleMusicTrack>), String> {
    let (kind, sf, id) = parse_apple_music_url(input)
        .ok_or_else(|| "Unrecognized Apple Music link. Paste a music.apple.com playlist, album, or song link.".to_string())?;
    match fetch_amp_catalog_link(http, store, kind, &sf, &id).await {
        Ok(res) => Ok(res),
        Err(amp_err) => {
            if sf != "us" {
                if let Ok(res) = fetch_amp_catalog_link(http, store, kind, "us", &id).await {
                    return Ok(res);
                }
            }
            if matches!(kind, AppleMusicLinkKind::Song | AppleMusicLinkKind::Album) {
                if let Ok((title, cover, tracks)) = fetch_itunes_lookup(http, &sf, kind, &id).await {
                    return Ok((kind, title, cover, tracks));
                }
                if sf != "us" {
                    if let Ok((title, cover, tracks)) = fetch_itunes_lookup(http, "us", kind, &id).await {
                        return Ok((kind, title, cover, tracks));
                    }
                }
            }
            Err(amp_err)
        }
    }
}

// --- XML Plist / CSV / JSON File Importer ---

// returns (collection_name, tracks, as_library_songs)
pub fn parse_import_file(raw: &str, filename: &str) -> Result<(String, Vec<AppleMusicTrack>, bool), String> {
    let text = raw.strip_prefix('\u{feff}').unwrap_or(raw).trim();
    if text.is_empty() {
        return Err("The selected file is empty.".to_string());
    }
    let stem = Path::new(filename)
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("Imported from Apple Music")
        .to_string();
    let lower = filename.to_lowercase();
    if lower.ends_with(".xml") || text.starts_with("<?xml") || text.starts_with("<plist") {
        return parse_plist_xml(text, &stem);
    }
    if lower.ends_with(".json") || text.starts_with('{') || text.starts_with('[') {
        return parse_json_import(text, &stem);
    }
    let tracks = parse_csv_import(text)?;
    if tracks.is_empty() {
        return Err("No tracks found in that CSV file.".to_string());
    }
    let as_liked = lower.contains("library") || lower.contains("liked");
    Ok((stem, tracks, as_liked))
}

fn plist_dict_entries<'a>(dict: roxmltree::Node<'a, 'a>) -> Vec<(&'a str, roxmltree::Node<'a, 'a>)> {
    let children: Vec<_> = dict.children().filter(|n| n.is_element()).collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i + 1 < children.len() {
        if children[i].has_tag_name("key") {
            let key = children[i].text().unwrap_or_default().trim();
            out.push((key, children[i + 1]));
            i += 2;
        } else {
            i += 1;
        }
    }
    out
}

fn plist_val_string(node: roxmltree::Node<'_, '_>) -> String {
    node.text().unwrap_or_default().trim().to_string()
}

fn parse_plist_xml(xml: &str, fallback_name: &str) -> Result<(String, Vec<AppleMusicTrack>, bool), String> {
    let doc = roxmltree::Document::parse(xml).map_err(|e| format!("Invalid Apple Music XML ({e})."))?;
    let root_dict = doc
        .descendants()
        .find(|n| n.has_tag_name("plist"))
        .and_then(|p| p.children().find(|n| n.has_tag_name("dict")))
        .ok_or_else(|| "Apple Music XML is missing its root dictionary.".to_string())?;

    let mut tracks_map: HashMap<String, AppleMusicTrack> = HashMap::new();
    let mut tracks_ordered: Vec<AppleMusicTrack> = Vec::new();
    let mut user_playlists: Vec<(String, Vec<String>)> = Vec::new();

    for (key, val) in plist_dict_entries(root_dict) {
        if key == "Tracks" && val.has_tag_name("dict") {
            for (tid, tnode) in plist_dict_entries(val) {
                if !tnode.has_tag_name("dict") {
                    continue;
                }
                let mut name = String::new();
                let mut artist = String::new();
                let mut album = String::new();
                let mut total_time = 0i64;
                let mut persistent_id = String::new();
                let mut skip = false;
                for (tk, tv) in plist_dict_entries(tnode) {
                    match tk {
                        "Name" => name = plist_val_string(tv),
                        "Artist" => artist = plist_val_string(tv),
                        "Album" => album = plist_val_string(tv),
                        "Total Time" => total_time = plist_val_string(tv).parse::<i64>().unwrap_or(0),
                        "Persistent ID" => persistent_id = plist_val_string(tv),
                        "Podcast" if tv.has_tag_name("true") => skip = true,
                        "Has Video" if tv.has_tag_name("true") => skip = true,
                        _ => {}
                    }
                }
                if skip || name.is_empty() {
                    continue;
                }
                let raw_id = if !persistent_id.is_empty() { persistent_id } else { tid.to_string() };
                let tr = AppleMusicTrack {
                    source_id: format!("am:{raw_id}"),
                    title: name,
                    artist,
                    album,
                    duration_ms: total_time.max(0),
                    added_at_ms: None,
                    isrc: None,
                    cover_url: None,
                };
                tracks_ordered.push(tr.clone());
                tracks_map.insert(tid.to_string(), tr);
            }
        } else if key == "Playlists" && val.has_tag_name("array") {
            for pnode in val.children().filter(|n| n.has_tag_name("dict")) {
                let mut pname = String::new();
                let mut is_system = false;
                let mut item_ids = Vec::new();
                for (pk, pv) in plist_dict_entries(pnode) {
                    match pk {
                        "Name" => pname = plist_val_string(pv),
                        "Master" if pv.has_tag_name("true") => is_system = true,
                        "Distinguished Kind" => is_system = true,
                        "Playlist Items" if pv.has_tag_name("array") => {
                            for entry in pv.children().filter(|n| n.has_tag_name("dict")) {
                                for (ek, ev) in plist_dict_entries(entry) {
                                    if ek == "Track ID" {
                                        let id = plist_val_string(ev);
                                        if !id.is_empty() {
                                            item_ids.push(id);
                                        }
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }
                if !is_system && !item_ids.is_empty() {
                    let final_name = if pname.is_empty() { fallback_name.to_string() } else { pname };
                    user_playlists.push((final_name, item_ids));
                }
            }
        }
    }

    if user_playlists.len() == 1 {
        let (pl_name, item_ids) = user_playlists.into_iter().next().unwrap();
        let resolved: Vec<AppleMusicTrack> = item_ids.into_iter().filter_map(|id| tracks_map.get(&id).cloned()).collect();
        if !resolved.is_empty() {
            return Ok((pl_name, resolved, false));
        }
    }
    if tracks_ordered.is_empty() {
        return Err("No music tracks found in that Apple Music XML file.".to_string());
    }
    Ok(("Apple Music Library".to_string(), tracks_ordered, true))
}

fn parse_json_import(text: &str, fallback_name: &str) -> Result<(String, Vec<AppleMusicTrack>, bool), String> {
    let root: Value = serde_json::from_str(text).map_err(|e| format!("Invalid JSON file ({e})."))?;
    if let Some(arr) = root.get("tracks").and_then(Value::as_array) {
        let tracks: Vec<_> = arr.iter().filter_map(json_track_object).collect();
        if !tracks.is_empty() {
            return Ok((fallback_name.to_string(), tracks, true));
        }
    }
    if let Some(playlists) = root.get("playlists").and_then(Value::as_array) {
        let mut tracks = Vec::new();
        let mut picked_name = fallback_name.to_string();
        for pl in playlists {
            if let Some(name) = pl.get("name").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
                if tracks.is_empty() {
                    picked_name = name.to_string();
                }
            }
            for item in pl.get("items").or_else(|| pl.get("tracks")).and_then(Value::as_array).into_iter().flatten() {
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
        let tracks: Vec<_> = arr.iter().filter_map(json_track_object).collect();
        if !tracks.is_empty() {
            return Ok((fallback_name.to_string(), tracks, false));
        }
    }
    Err("Unrecognized JSON format. Use Apple Music XML, CSV, or playlist JSON.".to_string())
}

fn json_track_object(v: &Value) -> Option<AppleMusicTrack> {
    if !v.is_object() {
        return None;
    }
    let title = v
        .get("trackName")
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
        .get("durationInMillis")
        .or_else(|| v.get("duration_ms"))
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
        .get("id")
        .or_else(|| v.get("trackId"))
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(|s| if s.starts_with("am:") { s.to_string() } else { format!("am:{s}") })
        .unwrap_or_else(|| fallback_source_id(&title, &artist));
    Some(AppleMusicTrack {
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

fn parse_csv_import(text: &str) -> Result<Vec<AppleMusicTrack>, String> {
    let rows = spotify::parse_csv_rows(text);
    if rows.is_empty() {
        return Err("CSV file has no header row.".to_string());
    }
    let header: Vec<String> = rows[0].iter().map(|h| h.trim().to_lowercase()).collect();
    let find_col = |names: &[&str]| -> Option<usize> {
        names.iter().find_map(|name| header.iter().position(|h| h == name))
    };
    let title_col = find_col(&["track name", "title", "name", "song"])
        .ok_or_else(|| "CSV is missing a Title or Track Name column.".to_string())?;
    let artist_col = find_col(&["artist name(s)", "artist name", "artists", "artist"]);
    let album_col = find_col(&["album name", "album"]);
    let dur_col = find_col(&["duration (ms)", "track duration (ms)", "duration_ms", "duration"]);
    let id_col = find_col(&["apple music id", "track id", "id", "uri"]);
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
        let raw_id = get(id_col);
        let source_id = if !raw_id.is_empty() {
            if raw_id.starts_with("am:") { raw_id.to_string() } else { format!("am:{raw_id}") }
        } else {
            fallback_source_id(title, &artist)
        };
        out.push(AppleMusicTrack {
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

fn fallback_source_id(title: &str, artist: &str) -> String {
    format!("imp:am:{}|{}", fold_phrase(title), fold_phrase(artist))
}

// --- Track Matching (reuses Spotify's 5-tier matcher) ---

pub async fn match_track(
    innertube: &InnerTube,
    store: &AppleMusicStore,
    track: &AppleMusicTrack,
) -> Result<Option<(MatchedTrack, bool)>, String> {
    if let Some(hit) = store.get_match(&track.source_id) {
        return Ok(Some((hit, true)));
    }
    match spotify::match_track_uncached(innertube, track).await? {
        Some(m) => {
            store.put_match(track.source_id.clone(), m.clone());
            Ok(Some((m, false)))
        }
        None => Ok(None),
    }
}

pub async fn find_candidates(innertube: &InnerTube, track: &UnmatchedTrack) -> Vec<SongItem> {
    spotify::find_candidates(innertube, track).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn parses_apple_music_public_urls() {
        assert_eq!(
            parse_apple_music_url("https://music.apple.com/vn/playlist/chill-vibes/pl.u-123456"),
            Some((AppleMusicLinkKind::Playlist, "vn".into(), "pl.u-123456".into()))
        );
        assert_eq!(
            parse_apple_music_url("https://music.apple.com/us/album/midnight/1440857781"),
            Some((AppleMusicLinkKind::Album, "us".into(), "1440857781".into()))
        );
        assert_eq!(
            parse_apple_music_url("https://music.apple.com/us/album/midnight/1440857781?i=1440857789"),
            Some((AppleMusicLinkKind::Song, "us".into(), "1440857789".into()))
        );
        assert_eq!(
            parse_apple_music_url("https://embed.music.apple.com/jp/song/test/98765"),
            Some((AppleMusicLinkKind::Song, "jp".into(), "98765".into()))
        );
        assert_eq!(
            parse_apple_music_url("https://music.apple.com/song/1756182857"),
            Some((AppleMusicLinkKind::Song, "us".into(), "1756182857".into()))
        );
        assert_eq!(
            parse_apple_music_url("https://geo.music.apple.com/vn/song/past-lives/1756182857?l=vi"),
            Some((AppleMusicLinkKind::Song, "vn".into(), "1756182857".into()))
        );
        assert_eq!(
            parse_apple_music_url("https://itunes.apple.com/us/album/midnight/1440857781?i=1440857789"),
            Some((AppleMusicLinkKind::Song, "us".into(), "1440857789".into()))
        );
        assert!(parse_apple_music_url("https://open.spotify.com/playlist/abc").is_none());
        assert!(parse_apple_music_url("https://music.apple.com/us/artist/123").is_none());
    }

    #[test]
    fn parses_itunes_lookup_and_recovers_drifted_store() {
        let json = serde_json::json!({
            "resultCount": 1,
            "results": [{
                "wrapperType": "track",
                "kind": "song",
                "trackId": 1756182857u64,
                "trackName": "Past Lives",
                "artistName": "sapientdream & Slushii",
                "collectionName": "Past Lives - Single",
                "trackTimeMillis": 153103,
                "artworkUrl100": "https://is1-ssl.mzstatic.com/image/thumb/53.jpg/100x100bb.jpg"
            }]
        });
        let (title, cover, tracks) = parse_itunes_lookup(&json, AppleMusicLinkKind::Song).unwrap();
        assert_eq!(title, "Past Lives");
        assert_eq!(cover.as_deref(), Some("https://is1-ssl.mzstatic.com/image/thumb/53.jpg/600x600bb.jpg"));
        assert_eq!(tracks.len(), 1);
        assert_eq!(tracks[0].source_id, "am:1756182857");
        assert_eq!(tracks[0].duration_ms, 153103);

        // Schema drift in trackMap must not wipe musicUserToken
        let dir = std::env::temp_dir().join(format!("natki-am-recover-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join(STORE_FILE),
            r#"{"musicUserToken":"valid_mut_token_123456","storefront":"vn","trackMap":{"bad":"not_an_object"}}"#,
        )
        .unwrap();
        let recovered = AppleMusicStore::open(&dir);
        assert!(recovered.snapshot().connected);
        assert_eq!(recovered.snapshot().storefront.as_deref(), Some("vn"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn formats_artwork_and_parses_amp_json() {
        assert_eq!(
            format_artwork_url("https://is1-ssl.mzstatic.com/image/thumb/abc/{w}x{h}{c}.png", 256),
            "https://is1-ssl.mzstatic.com/image/thumb/abc/256x256cc.jpg"
        );
        let playlists = serde_json::json!({
            "data": [{
                "id": "p.abc123",
                "attributes": {
                    "name": "Late Night",
                    "lastModifiedDate": "2026-10-01T12:00:00Z",
                    "artwork": { "url": "https://example.com/{w}x{h}{c}.{f}" }
                },
                "relationships": { "tracks": { "meta": { "total": 42 } } }
            }]
        });
        let parsed = parse_amp_playlists(&playlists);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].id, "p.abc123");
        assert_eq!(parsed[0].name, "Late Night");
        assert_eq!(parsed[0].snapshot_id, "2026-10-01T12:00:00Z");
        assert_eq!(parsed[0].tracks_total, 42);
        assert_eq!(parsed[0].cover_url.as_deref(), Some("https://example.com/256x256cc.jpg"));

        let tracks = serde_json::json!({
            "data": [
                {
                    "id": "i.lib1",
                    "type": "library-songs",
                    "attributes": {
                        "name": "Nights",
                        "artistName": "Frank Ocean",
                        "albumName": "Blonde",
                        "durationInMillis": 307151,
                        "playParams": { "catalogId": "1146195596" }
                    },
                    "relationships": {
                        "catalog": { "data": [{ "id": "1146195596", "attributes": { "isrc": "USUM71607558" } }] }
                    }
                },
                {
                    "id": "mv.1",
                    "type": "library-music-videos",
                    "attributes": { "name": "Ignored MV" }
                }
            ]
        });
        let list = parse_amp_tracks(&tracks);
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].source_id, "am:1146195596");
        assert_eq!(list[0].isrc.as_deref(), Some("USUM71607558"));
        assert_eq!(list[0].duration_ms, 307151);
    }

    #[test]
    fn parses_apple_plist_xml_single_playlist_and_skips_podcasts() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
  <key>Tracks</key><dict>
    <key>101</key><dict>
      <key>Track ID</key><integer>101</integer>
      <key>Persistent ID</key><string>AAA111</string>
      <key>Name</key><string>Song A</string>
      <key>Artist</key><string>Artist A</string>
      <key>Album</key><string>Album A</string>
      <key>Total Time</key><integer>180000</integer>
    </dict>
    <key>102</key><dict>
      <key>Track ID</key><integer>102</integer>
      <key>Name</key><string>Episode 1</string>
      <key>Podcast</key><true/>
    </dict>
  </dict>
  <key>Playlists</key><array>
    <dict>
      <key>Name</key><string>Library</string>
      <key>Master</key><true/>
      <key>Playlist Items</key><array>
        <dict><key>Track ID</key><integer>101</integer></dict>
      </array>
    </dict>
    <dict>
      <key>Name</key><string>Road Trip</string>
      <key>Playlist Items</key><array>
        <dict><key>Track ID</key><integer>101</integer></dict>
      </array>
    </dict>
  </array>
</dict></plist>"#;
        let (name, tracks, as_liked) = parse_import_file(xml, "RoadTrip.xml").unwrap();
        assert_eq!(name, "Road Trip");
        assert!(!as_liked);
        assert_eq!(tracks.len(), 1);
        assert_eq!(tracks[0].source_id, "am:AAA111");
        assert_eq!(tracks[0].title, "Song A");
        assert_eq!(tracks[0].duration_ms, 180000);
    }

    #[test]
    fn parses_csv_and_json_imports() {
        let csv = "Title,Artist,Album,Duration (ms),ISRC,Track ID\n\"Blue, Green\",Mino,Sky,210000,KRA123456789,555";
        let (name, tracks, as_liked) = parse_import_file(csv, "Favorites.csv").unwrap();
        assert_eq!(name, "Favorites");
        assert!(!as_liked);
        assert_eq!(tracks.len(), 1);
        assert_eq!(tracks[0].source_id, "am:555");
        assert_eq!(tracks[0].isrc.as_deref(), Some("KRA123456789"));

        let json = r#"{"tracks":[{"name":"Test","artistName":"Someone","durationInMillis":195000,"id":"777"}]}"#;
        let (_, jtracks, jliked) = parse_import_file(json, "AppleLibrary.json").unwrap();
        assert!(jliked);
        assert_eq!(jtracks.len(), 1);
        assert_eq!(jtracks[0].source_id, "am:777");
    }

    #[test]
    fn store_roundtrips_config_session_cache_and_pins() {
        let dir = std::env::temp_dir().join(format!("natki-am-store-test-{}", uuid::Uuid::new_v4()));
        let store = AppleMusicStore::open(&dir);
        assert!(!store.snapshot().connected);
        assert!(store.set_manual_token("short".into()).is_err());
        store.set_manual_token("a_valid_media_user_token_123456".into()).unwrap();
        store.set_cached_playlists(vec![AppleMusicPlaylistMeta {
            id: "p.1".into(),
            name: "Focus".into(),
            snapshot_id: "s1".into(),
            tracks_total: 10,
            cover_url: None,
        }]);
        store.update_playlist_track_count("p.1", 12);

        let reopened = AppleMusicStore::open(&dir);
        let snap = reopened.snapshot();
        assert!(snap.connected);
        assert_eq!(snap.cached_playlists.len(), 1);
        assert_eq!(snap.cached_playlists[0].tracks_total, 12);

        let mut cfg = reopened.config();
        cfg.selected_playlists = Some(vec!["p.1".into()]);
        cfg.excluded_tracks = vec!["am:99".into()];
        reopened.save_config(cfg);
        assert!(reopened.config().is_playlist_selected("p.1"));
        assert!(!reopened.config().is_playlist_selected("p.2"));
        assert!(reopened.config().is_track_excluded("am:99"));

        reopened.mark_needs_reconnect();
        assert!(!reopened.snapshot().connected);
        assert!(reopened.snapshot().needs_reconnect);

        reopened.disconnect();
        assert!(reopened.snapshot().cached_playlists.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_jwt_exp_and_extracts_apple_scripts() {
        assert_eq!(jwt_exp("header.eyJpc3MiOiJBTVBXZWJQbGF5IiwiZXhwIjoxNzg0MDU2ODU1fQ.sig"), Some(1784056855));
        assert_eq!(jwt_exp("not-a-jwt"), None);
        assert_eq!(jwt_exp("header.not_base64!.sig"), None);

        let html = r#"
            <html><head>
            <script type="module" src="/assets/index~abc123.js"></script>
            <script src="https://music.apple.com/assets/extra.js"></script>
            <script src="/assets/index~abc123.js"></script>
            <script src="/not-a-script.css"></script>
            </head></html>
        "#;
        let scripts = extract_apple_scripts(html);
        assert_eq!(
            scripts,
            vec![
                "https://music.apple.com/assets/index~abc123.js".to_string(),
                "https://music.apple.com/assets/extra.js".to_string(),
            ]
        );
    }
}
