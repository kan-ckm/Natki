// YouTube Music account sync: atomic local store (YouTubeMusicSync.json), SAPISIDHASH auth,
// authenticated InnerTube library/playlist fetching, public playlist URL import, and picker helpers.

use crate::integrations::spotify::{SpotifyTrack, UndoBatch};
use crate::youtube::client::YouTubeClient;
use crate::youtube::innertube::InnerTube;
use crate::youtube::json::Json;
use crate::youtube::models::{ArtistItem, SongItem, YTItem};
use crate::youtube::renderers;
use crate::youtube::session::YouTubeSessionAuth;
use ring::digest;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use url::Url;

pub const LIKED_COLLECTION_ID: &str = "ytmusic:liked";
pub const AUTO_SYNC_COOLDOWN_SECS: i64 = 300;
const STORE_FILE: &str = "YouTubeMusicSync.json";
const YTMUSIC_ORIGIN: &str = "https://music.youtube.com";
const MAX_PAGES: usize = 40;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct YouTubeMusicConfig {
    #[serde(default = "default_true")]
    pub sync_liked: bool,
    #[serde(default = "default_true")]
    pub sync_playlists: bool,
    #[serde(default)]
    pub auto_sync_on_start: bool,
    #[serde(default)]
    pub auto_download_synced: bool,
    // None = sync all playlists; Some(list) = sync only listed playlist IDs
    #[serde(default)]
    pub selected_playlists: Option<Vec<String>>,
    // Track source IDs ("ytm:<video_id>") excluded from syncing
    #[serde(default)]
    pub excluded_tracks: Vec<String>,
}

impl Default for YouTubeMusicConfig {
    fn default() -> Self {
        Self {
            sync_liked: true,
            sync_playlists: true,
            auto_sync_on_start: false,
            auto_download_synced: false,
            selected_playlists: None,
            excluded_tracks: Vec::new(),
        }
    }
}

impl YouTubeMusicConfig {
    pub fn is_playlist_selected(&self, id: &str) -> bool {
        match &self.selected_playlists {
            None => true,
            Some(list) => list.iter().any(|x| x == id),
        }
    }

    pub fn is_track_excluded(&self, source_id: &str) -> bool {
        self.excluded_tracks.iter().any(|x| x == source_id)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct YtMusicPlaylistMeta {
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
pub struct SyncedYtMusicPlaylist {
    #[serde(default)]
    pub playlist_id: String,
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
pub struct YtMusicSessionCapture {
    #[serde(default)]
    pub cookie: Option<String>,
    #[serde(default)]
    pub auth_user: Option<String>,
    #[serde(default)]
    pub visitor_data: Option<String>,
    #[serde(default)]
    pub data_sync_id: Option<String>,
    #[serde(default)]
    pub page_id: Option<String>,
    #[serde(default)]
    pub display_name: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct YouTubeMusicStoreData {
    #[serde(default)]
    cookie: Option<String>,
    #[serde(default)]
    auth_user: Option<String>,
    #[serde(default)]
    visitor_data: Option<String>,
    #[serde(default)]
    data_sync_id: Option<String>,
    #[serde(default)]
    page_id: Option<String>,
    #[serde(default)]
    display_name: Option<String>,
    #[serde(default)]
    needs_reconnect: bool,
    #[serde(default)]
    config: YouTubeMusicConfig,
    #[serde(default)]
    playlist_map: HashMap<String, SyncedYtMusicPlaylist>,
    #[serde(default)]
    synced_song_count: usize,
    #[serde(default)]
    last_synced_at: Option<i64>,
    #[serde(default)]
    last_undo: Option<UndoBatch>,
    #[serde(default)]
    cached_playlists: Vec<YtMusicPlaylistMeta>,
}

#[derive(Clone, Debug, Default)]
pub struct YouTubeMusicSnapshot {
    pub connected: bool,
    pub needs_reconnect: bool,
    pub display_name: Option<String>,
    pub config: YouTubeMusicConfig,
    pub synced_song_count: usize,
    pub playlist_count: usize,
    pub last_synced_at: Option<i64>,
    pub has_undo: bool,
    pub cached_playlists: Vec<YtMusicPlaylistMeta>,
}

pub struct YouTubeMusicStore {
    path: PathBuf,
    data: Mutex<YouTubeMusicStoreData>,
}

fn recover_ytm_store(val: &Value) -> YouTubeMusicStoreData {
    let opt_str = |k: &str| val.get(k).and_then(Value::as_str).map(str::to_string);
    let config = val
        .get("config")
        .and_then(|v| serde_json::from_value::<YouTubeMusicConfig>(v.clone()).ok())
        .unwrap_or_default();
    YouTubeMusicStoreData {
        cookie: opt_str("cookie"),
        auth_user: opt_str("authUser"),
        visitor_data: opt_str("visitorData"),
        data_sync_id: opt_str("dataSyncId"),
        page_id: opt_str("pageId"),
        display_name: opt_str("displayName"),
        needs_reconnect: val.get("needsReconnect").and_then(Value::as_bool).unwrap_or(false),
        config,
        playlist_map: super::recover_map(val, "playlistMap"),
        synced_song_count: val.get("syncedSongCount").and_then(Value::as_u64).unwrap_or(0) as usize,
        last_synced_at: val.get("lastSyncedAt").and_then(Value::as_i64),
        last_undo: val.get("lastUndo").and_then(|v| serde_json::from_value(v.clone()).ok()),
        cached_playlists: super::recover_vec(val, "cachedPlaylists"),
    }
}

impl YouTubeMusicStore {
    pub fn open(data_dir: &Path) -> Arc<Self> {
        let path = data_dir.join(STORE_FILE);
        let data = super::load_store_resilient(&path, recover_ytm_store);
        Arc::new(Self { path, data: Mutex::new(data) })
    }

    pub fn now_unix() -> i64 {
        SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
    }

    fn save_locked(&self, data: &YouTubeMusicStoreData) {
        let _ = super::atomic_write_json(&self.path, data);
    }

    fn has_session(data: &YouTubeMusicStoreData) -> bool {
        data.cookie.as_deref().is_some_and(|c| extract_sapisid(c).is_some()) && !data.needs_reconnect
    }

    pub fn snapshot(&self) -> YouTubeMusicSnapshot {
        let data = self.data.lock().unwrap_or_else(|e| e.into_inner());
        YouTubeMusicSnapshot {
            connected: Self::has_session(&data),
            needs_reconnect: data.needs_reconnect,
            display_name: data.display_name.clone(),
            config: data.config.clone(),
            synced_song_count: data.synced_song_count,
            playlist_count: data.playlist_map.len(),
            last_synced_at: data.last_synced_at,
            has_undo: data.last_undo.as_ref().is_some_and(|u| !u.is_empty()),
            cached_playlists: data.cached_playlists.clone(),
        }
    }

    pub fn config(&self) -> YouTubeMusicConfig {
        self.data.lock().unwrap_or_else(|e| e.into_inner()).config.clone()
    }

    pub fn save_config(&self, config: YouTubeMusicConfig) {
        let mut data = self.data.lock().unwrap_or_else(|e| e.into_inner());
        data.config = config;
        self.save_locked(&data);
    }

    pub fn set_web_session(&self, cap: YtMusicSessionCapture, display_name: Option<String>) {
        let mut data = self.data.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(raw_cookie) = cap.cookie.as_deref().map(clean_cookie_header) {
            if extract_sapisid(&raw_cookie).is_some() {
                data.cookie = Some(raw_cookie);
            }
        }
        if let Some(au) = cap.auth_user.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
            data.auth_user = Some(au);
        }
        if let Some(vd) = cap.visitor_data.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
            data.visitor_data = Some(vd);
        }
        if let Some(ds) = cap.data_sync_id.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
            data.data_sync_id = Some(ds);
        }
        if let Some(pid) = cap.page_id.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
            data.page_id = Some(pid);
        }
        if let Some(name) = display_name.or(cap.display_name).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
            data.display_name = Some(name);
        }
        data.needs_reconnect = false;
        self.save_locked(&data);
    }

    pub fn set_manual_cookie(&self, raw: String) -> Result<(), String> {
        let cleaned = clean_cookie_header(&raw);
        if cleaned.is_empty() || extract_sapisid(&cleaned).is_none() {
            return Err("Cookie header must include SAPISID or __Secure-3PAPISID from music.youtube.com.".into());
        }
        let mut data = self.data.lock().unwrap_or_else(|e| e.into_inner());
        data.cookie = Some(cleaned);
        data.needs_reconnect = false;
        self.save_locked(&data);
        Ok(())
    }

    pub fn cookie_header(&self) -> Option<String> {
        self.data.lock().unwrap_or_else(|e| e.into_inner()).cookie.clone()
    }

    pub fn auth_user(&self) -> String {
        self.data
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .auth_user
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "0".to_string())
    }

    pub fn visitor_data(&self) -> Option<String> {
        self.data.lock().unwrap_or_else(|e| e.into_inner()).visitor_data.clone()
    }

    pub fn data_sync_id(&self) -> Option<String> {
        self.data.lock().unwrap_or_else(|e| e.into_inner()).data_sync_id.clone()
    }

    pub fn page_id(&self) -> Option<String> {
        self.data.lock().unwrap_or_else(|e| e.into_inner()).page_id.clone()
    }

    pub fn to_session_auth(&self, use_for_playback: bool, use_for_browse: bool) -> YouTubeSessionAuth {
        let data = self.data.lock().unwrap_or_else(|e| e.into_inner());
        let active = Self::has_session(&data);
        YouTubeSessionAuth {
            cookie: if active { data.cookie.clone() } else { None },
            auth_user: data
                .auth_user
                .clone()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| "0".to_string()),
            visitor_data: if active { data.visitor_data.clone() } else { None },
            data_sync_id: if active { data.data_sync_id.clone() } else { None },
            page_id: if active { data.page_id.clone() } else { None },
            use_for_playback: active && use_for_playback,
            use_for_browse: active && use_for_browse,
        }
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

    pub fn mark_needs_reconnect(&self) {
        let mut data = self.data.lock().unwrap_or_else(|e| e.into_inner());
        data.needs_reconnect = true;
        self.save_locked(&data);
    }

    pub fn disconnect(&self) {
        let mut data = self.data.lock().unwrap_or_else(|e| e.into_inner());
        data.cookie = None;
        data.auth_user = None;
        data.visitor_data = None;
        data.data_sync_id = None;
        data.page_id = None;
        data.display_name = None;
        data.needs_reconnect = false;
        data.cached_playlists.clear();
        self.save_locked(&data);
    }

    pub fn set_cached_playlists(&self, playlists: Vec<YtMusicPlaylistMeta>) {
        let mut data = self.data.lock().unwrap_or_else(|e| e.into_inner());
        data.cached_playlists = playlists;
        self.save_locked(&data);
    }

    pub fn update_playlist_track_count(&self, playlist_id: &str, count: usize) {
        let mut data = self.data.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(meta) = data.cached_playlists.iter_mut().find(|p| p.id == playlist_id) {
            if meta.tracks_total != count {
                meta.tracks_total = count;
                self.save_locked(&data);
            }
        }
    }

    pub fn playlist_entry(&self, playlist_id: &str) -> Option<SyncedYtMusicPlaylist> {
        self.data.lock().unwrap_or_else(|e| e.into_inner()).playlist_map.get(playlist_id).cloned()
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

    pub fn put_playlist(&self, entry: SyncedYtMusicPlaylist) {
        let mut data = self.data.lock().unwrap_or_else(|e| e.into_inner());
        data.playlist_map.insert(entry.playlist_id.clone(), entry);
        self.save_locked(&data);
    }

    pub fn record_sync_result(&self, synced_song_count_delta: usize, undo: Option<UndoBatch>, now_unix: i64) {
        let mut data = self.data.lock().unwrap_or_else(|e| e.into_inner());
        data.last_synced_at = Some(now_unix);
        data.synced_song_count = data.synced_song_count.saturating_add(synced_song_count_delta);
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

    pub fn should_auto_sync(&self, now_unix: i64) -> bool {
        let data = self.data.lock().unwrap_or_else(|e| e.into_inner());
        if !data.config.auto_sync_on_start || !Self::has_session(&data) {
            return false;
        }
        data.last_synced_at.is_none_or(|last| now_unix.saturating_sub(last) >= AUTO_SYNC_COOLDOWN_SECS)
    }
}

pub fn new_playlist_id() -> String {
    format!("ytm-{}", uuid::Uuid::new_v4())
}

fn clean_cookie_header(raw: &str) -> String {
    let trimmed = raw.trim().trim_matches('"').trim_matches('\'').trim();
    let without_prefix = if trimmed.len() >= 7 && trimmed[..7].eq_ignore_ascii_case("cookie:") {
        trimmed[7..].trim()
    } else {
        trimmed
    };
    without_prefix.replace(['\r', '\n'], " ").trim().to_string()
}

pub fn extract_sapisid(cookie_header: &str) -> Option<String> {
    let mut secure_3p = None;
    let mut plain = None;
    let mut secure_1p = None;
    for part in cookie_header.split(';') {
        let Some((name, val)) = part.trim().split_once('=') else { continue };
        let name = name.trim();
        let val = val.trim();
        if val.is_empty() {
            continue;
        }
        match name {
            "__Secure-3PAPISID" => secure_3p = Some(val.to_string()),
            "SAPISID" => plain = Some(val.to_string()),
            "__Secure-1PAPISID" => secure_1p = Some(val.to_string()),
            _ => {}
        }
    }
    secure_3p.or(plain).or(secure_1p)
}

pub fn sapisidhash_header(sapisid: &str, unix_secs: u64, origin: &str) -> String {
    sapisidhash_scheme("SAPISIDHASH", sapisid, unix_secs, origin)
}

fn sapisidhash_scheme(scheme: &str, sapisid: &str, unix_secs: u64, origin: &str) -> String {
    let input = format!("{unix_secs} {sapisid} {origin}");
    let sum = digest::digest(&digest::SHA1_FOR_LEGACY_USE_ONLY, input.as_bytes());
    let mut hex = String::with_capacity(sum.as_ref().len() * 2);
    for b in sum.as_ref() {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{b:02x}");
    }
    format!("{scheme} {unix_secs}_{hex}")
}

/// Builds a full `Authorization` header carrying `SAPISIDHASH`, `SAPISID1PHASH`,
/// and `SAPISID3PHASH` for whichever SAPISID cookies are present.
pub fn sapisidhash_authorization_for_cookie(
    cookie_header: &str,
    unix_secs: u64,
    origin: &str,
) -> Option<String> {
    let mut plain = None;
    let mut secure_1p = None;
    let mut secure_3p = None;
    for part in cookie_header.split(';') {
        let Some((name, val)) = part.trim().split_once('=') else { continue };
        let name = name.trim();
        let val = val.trim();
        if val.is_empty() {
            continue;
        }
        match name {
            "SAPISID" => plain = Some(val),
            "__Secure-1PAPISID" => secure_1p = Some(val),
            "__Secure-3PAPISID" => secure_3p = Some(val),
            _ => {}
        }
    }
    let mut parts = Vec::with_capacity(3);
    if let Some(v) = plain.or(secure_3p).or(secure_1p) {
        parts.push(sapisidhash_scheme("SAPISIDHASH", v, unix_secs, origin));
    }
    if let Some(v) = secure_1p {
        parts.push(sapisidhash_scheme("SAPISID1PHASH", v, unix_secs, origin));
    }
    if let Some(v) = secure_3p {
        parts.push(sapisidhash_scheme("SAPISID3PHASH", v, unix_secs, origin));
    }
    (!parts.is_empty()).then(|| parts.join(" "))
}

async fn ytm_post(
    http: &reqwest::Client,
    store: &YouTubeMusicStore,
    endpoint: &str,
    mut body: Value,
    query: &[(&str, &str)],
) -> Result<Vec<u8>, String> {
    let cookie = store.cookie_header().ok_or_else(|| "Not signed in to YouTube Music.".to_string())?;
    let now_secs = YouTubeMusicStore::now_unix().max(0) as u64;
    let auth = sapisidhash_authorization_for_cookie(&cookie, now_secs, YTMUSIC_ORIGIN).ok_or_else(|| {
        store.mark_needs_reconnect();
        "YouTube Music session is missing SAPISID — please sign in again.".to_string()
    })?;
    let auth_user = store.auth_user();
    let visitor = store.visitor_data();

    let mut url = format!("{YTMUSIC_ORIGIN}/youtubei/v1/{endpoint}?prettyPrint=false");
    for (k, v) in query {
        let encoded_v: String = url::form_urlencoded::byte_serialize(v.as_bytes()).collect();
        url.push_str(&format!("&{k}={encoded_v}"));
    }

    if let Some(obj) = body.as_object_mut() {
        obj.insert("context".to_string(), YouTubeClient::WEB_REMIX.context(visitor.as_deref()));
    }

    let mut req = http
        .post(&url)
        .timeout(REQUEST_TIMEOUT)
        .header("Content-Type", "application/json")
        .header("User-Agent", YouTubeClient::WEB_USER_AGENT)
        .header("Accept-Language", "en-US,en;q=0.9")
        .header("Origin", YTMUSIC_ORIGIN)
        .header("X-Origin", YTMUSIC_ORIGIN)
        .header("Referer", format!("{YTMUSIC_ORIGIN}/"))
        .header("X-Goog-Api-Format-Version", "1")
        .header("X-Goog-AuthUser", auth_user)
        .header("X-YouTube-Client-Name", YouTubeClient::WEB_REMIX.id)
        .header("X-YouTube-Client-Version", YouTubeClient::WEB_REMIX.version)
        .header("Cookie", cookie)
        .header("Authorization", auth);

    if let Some(v) = visitor.as_deref().filter(|s| !s.is_empty()) {
        req = req.header("X-Goog-Visitor-Id", v);
    }
    if let Some(pid) = store.page_id().filter(|s| !s.is_empty()) {
        req = req.header("X-Goog-PageId", pid);
    }

    let resp = req
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("Couldn't reach YouTube Music ({e})."))?;

    let status = resp.status().as_u16();
    if status == 401 {
        store.mark_needs_reconnect();
        return Err("YouTube Music session expired — please sign in again.".to_string());
    }
    if status == 403 {
        // HTTP 403 frequently reflects transient IP/anti-bot/region blocks; keep the saved cookie.
        return Err("YouTube Music temporarily blocked this request (403). Try again later.".to_string());
    }
    if !(200..300).contains(&status) {
        return Err(format!("YouTube Music returned an error ({status})."));
    }

    resp.bytes().await.map(|b| b.to_vec()).map_err(|e| e.to_string())
}

fn parse_account_name(bytes: &[u8]) -> Option<String> {
    let val: Value = serde_json::from_slice(bytes).ok()?;
    let header = val.pointer("/actions/0/openPopupAction/popup/multiPageMenuRenderer/header/activeAccountHeaderRenderer")?;
    let name = header
        .pointer("/accountName/runs/0/text")
        .or_else(|| header.pointer("/accountName/simpleText"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    name.map(str::to_string)
}

fn response_looks_signed_out(bytes: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(bytes) else { return false };
    text.contains("FEmusic_signed_out") || text.contains("\"loggedOut\":true")
}

pub async fn verify_session(http: &reqwest::Client, store: &YouTubeMusicStore) -> Result<String, String> {
    let menu_bytes = ytm_post(http, store, "account/account_menu", json!({}), &[]).await;
    if let Ok(ref bytes) = menu_bytes {
        if let Some(name) = parse_account_name(bytes) {
            store.set_display_name(name.clone());
            return Ok(name);
        }
    }

    let check = ytm_post(http, store, "browse", json!({ "browseId": "FEmusic_liked_playlists" }), &[]).await?;
    if response_looks_signed_out(&check) {
        store.mark_needs_reconnect();
        return Err("YouTube Music session is signed out — please sign in again.".to_string());
    }

    let fallback = store
        .snapshot()
        .display_name
        .unwrap_or_else(|| "YouTube Music user".to_string());
    store.set_display_name(fallback.clone());
    Ok(fallback)
}

fn parse_track_count_from_text(text: &str) -> usize {
    let mut digits = String::new();
    for ch in text.chars() {
        if ch.is_ascii_digit() {
            digits.push(ch);
        } else if !digits.is_empty() && ch != ',' && ch != '.' && ch != '\u{a0}' {
            break;
        }
    }
    digits.parse::<usize>().unwrap_or(0)
}

fn normalize_playlist_id(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let id = trimmed.strip_prefix("VL").unwrap_or(trimmed);
    if id.is_empty()
        || id == "LM"
        || id == "SE"
        || id == "SS"
        || id == "LL"
        || id.starts_with("FEmusic_")
    {
        return None;
    }
    Some(id.to_string())
}

fn parse_playlists_from_json(json: &Json) -> (Vec<YtMusicPlaylistMeta>, Option<String>) {
    let mut out = Vec::new();
    let mut continuation = None;

    let mut push_meta = |raw_id: String, name: String, subtitle: String, cover_url: Option<String>| {
        let Some(id) = normalize_playlist_id(&raw_id) else { return };
        let name = name.trim().to_string();
        if name.is_empty() {
            return;
        }
        let tracks_total = parse_track_count_from_text(&subtitle);
        let snapshot_id = format!("{}|{}", subtitle.trim(), cover_url.as_deref().unwrap_or(""));
        out.push(YtMusicPlaylistMeta {
            id,
            name,
            snapshot_id,
            tracks_total,
            cover_url,
        });
    };

    let tabs = json
        .get("contents")
        .get("singleColumnBrowseResultsRenderer")
        .get("tabs");
    let section_contents = tabs
        .at(0)
        .get("tabRenderer")
        .get("content")
        .get("sectionListRenderer")
        .get("contents");

    for sec in section_contents.array() {
        let grid = sec.get("gridRenderer");
        if grid.exists() {
            let items = grid.get("items");
            for r in items.children("musicTwoRowItemRenderer") {
                if let Some(YTItem::Playlist(pl)) = renderers::two_row_item(r) {
                    let subtitle = r.get("subtitle").text().unwrap_or_default();
                    push_meta(pl.id, pl.title, subtitle, pl.thumbnail);
                }
            }
            if continuation.is_none() {
                continuation = items.continuation().or_else(|| grid.continuation());
            }
        }
        let shelf = sec.get("musicShelfRenderer");
        if shelf.exists() {
            let items = shelf.get("contents");
            for r in items.children("musicResponsiveListItemRenderer") {
                if let Some(YTItem::Playlist(pl)) = renderers::list_item(r, None) {
                    let subtitle = pl.song_count_text.or_else(|| pl.author).unwrap_or_default();
                    push_meta(pl.id, pl.title, subtitle, pl.thumbnail);
                }
            }
            if continuation.is_none() {
                continuation = items.continuation().or_else(|| shelf.continuation());
            }
        }
        if continuation.is_none() {
            continuation = sec.continuation();
        }
    }

    // Continuation page payloads
    let grid_cont = json.get("continuationContents").get("gridContinuation");
    if grid_cont.exists() {
        let items = grid_cont.get("items");
        for r in items.children("musicTwoRowItemRenderer") {
            if let Some(YTItem::Playlist(pl)) = renderers::two_row_item(r) {
                let subtitle = r.get("subtitle").text().unwrap_or_default();
                push_meta(pl.id, pl.title, subtitle, pl.thumbnail);
            }
        }
        continuation = items.continuation().or_else(|| grid_cont.continuation());
    }
    let shelf_cont = json.get("continuationContents").get("musicShelfContinuation");
    if shelf_cont.exists() {
        let items = shelf_cont.get("contents");
        for r in items.children("musicResponsiveListItemRenderer") {
            if let Some(YTItem::Playlist(pl)) = renderers::list_item(r, None) {
                let subtitle = pl.song_count_text.or_else(|| pl.author).unwrap_or_default();
                push_meta(pl.id, pl.title, subtitle, pl.thumbnail);
            }
        }
        continuation = items.continuation().or_else(|| shelf_cont.continuation());
    }

    (out, continuation)
}

pub async fn fetch_playlists_session(
    http: &reqwest::Client,
    store: &YouTubeMusicStore,
) -> Result<Vec<YtMusicPlaylistMeta>, String> {
    let bytes = ytm_post(http, store, "browse", json!({ "browseId": "FEmusic_liked_playlists" }), &[]).await?;
    let parsed = Json::from_slice(&bytes)?;
    let (mut playlists, mut next) = parse_playlists_from_json(&parsed);

    let mut seen: HashSet<String> = playlists.iter().map(|p| p.id.clone()).collect();
    let mut pages = 0usize;
    while let Some(token) = next.take() {
        if pages >= MAX_PAGES {
            break;
        }
        pages += 1;
        let Ok(page_bytes) = ytm_post(http, store, "browse", json!({}), &[("continuation", &token), ("ctoken", &token)]).await else {
            break;
        };
        let Ok(page_json) = Json::from_slice(&page_bytes) else { break };
        let (batch, cont) = parse_playlists_from_json(&page_json);
        for item in batch {
            if seen.insert(item.id.clone()) {
                playlists.push(item);
            }
        }
        next = cont;
    }

    Ok(playlists)
}

pub fn normalize_artist_channel_id(raw: &str) -> Option<String> {
    let s = raw.trim();
    if let Some(rest) = s.strip_prefix("MPLA") {
        if rest.starts_with("UC") && rest.len() > 2 {
            return Some(rest.to_string());
        }
        return None;
    }
    if s.starts_with("UC") && s.len() > 2 {
        Some(s.to_string())
    } else {
        None
    }
}

fn parse_artists_from_json(json: &Json) -> (Vec<ArtistItem>, Option<String>) {
    let mut out = Vec::new();
    let mut continuation = None;

    let mut push_artist = |row: &Json, item: Option<YTItem>| {
        let nav_id = row
            .get("navigationEndpoint")
            .get("browseEndpoint")
            .get("browseId")
            .str()
            .and_then(normalize_artist_channel_id);
        let Some(YTItem::Artist(mut a)) = item else { return };
        let Some(cid) = normalize_artist_channel_id(&a.id).or(nav_id) else { return };
        let name = a.title.trim().to_string();
        if name.is_empty() {
            return;
        }
        a.id = cid;
        a.title = name;
        out.push(a);
    };

    let tabs = json
        .get("contents")
        .get("singleColumnBrowseResultsRenderer")
        .get("tabs");
    let section_contents = tabs
        .at(0)
        .get("tabRenderer")
        .get("content")
        .get("sectionListRenderer")
        .get("contents");

    for sec in section_contents.array() {
        let grid = sec.get("gridRenderer");
        if grid.exists() {
            let items = grid.get("items");
            for r in items.children("musicTwoRowItemRenderer") {
                push_artist(r, renderers::two_row_item(r));
            }
            if continuation.is_none() {
                continuation = items.continuation().or_else(|| grid.continuation());
            }
        }
        let shelf = sec.get("musicShelfRenderer");
        if shelf.exists() {
            let items = shelf.get("contents");
            for r in items.children("musicResponsiveListItemRenderer") {
                push_artist(r, renderers::list_item(r, None));
            }
            if continuation.is_none() {
                continuation = items.continuation().or_else(|| shelf.continuation());
            }
        }
        if continuation.is_none() {
            continuation = sec.continuation();
        }
    }

    let cont = json.get("continuationContents");
    let grid_cont = cont.get("gridContinuation");
    if grid_cont.exists() {
        let items = grid_cont.get("items");
        for r in items.children("musicTwoRowItemRenderer") {
            push_artist(r, renderers::two_row_item(r));
        }
        continuation = items.continuation().or_else(|| grid_cont.continuation());
    }
    let shelf_cont = cont.get("musicShelfContinuation");
    if shelf_cont.exists() {
        let items = shelf_cont.get("contents");
        for r in items.children("musicResponsiveListItemRenderer") {
            push_artist(r, renderers::list_item(r, None));
        }
        if continuation.is_none() {
            continuation = items.continuation().or_else(|| shelf_cont.continuation());
        }
    }
    let appended = json
        .get("onResponseReceivedActions")
        .at(0)
        .get("appendContinuationItemsAction")
        .get("continuationItems");
    if appended.exists() {
        for r in appended.children("musicTwoRowItemRenderer") {
            push_artist(r, renderers::two_row_item(r));
        }
        for r in appended.children("musicResponsiveListItemRenderer") {
            push_artist(r, renderers::list_item(r, None));
        }
        if continuation.is_none() {
            continuation = appended.continuation();
        }
    }

    (out, continuation)
}

pub async fn fetch_subscribed_artists_session(
    http: &reqwest::Client,
    store: &YouTubeMusicStore,
) -> Result<Vec<ArtistItem>, String> {
    let bytes = ytm_post(
        http,
        store,
        "browse",
        json!({ "browseId": "FEmusic_library_corpus_artists" }),
        &[],
    )
    .await?;
    let parsed = Json::from_slice(&bytes)?;
    let (mut artists, mut next) = parse_artists_from_json(&parsed);
    let mut seen: HashSet<String> = artists.iter().map(|a| a.id.clone()).collect();
    let mut pages = 0usize;
    while let Some(token) = next.take() {
        if pages >= MAX_PAGES {
            break;
        }
        pages += 1;
        let Ok(page_bytes) =
            ytm_post(http, store, "browse", json!({}), &[("continuation", &token), ("ctoken", &token)]).await
        else {
            break;
        };
        let Ok(page_json) = Json::from_slice(&page_bytes) else { break };
        let (batch, cont) = parse_artists_from_json(&page_json);
        for item in batch {
            if seen.insert(item.id.clone()) {
                artists.push(item);
            }
        }
        next = cont;
    }
    Ok(artists)
}

fn parse_songs_from_playlist_json(json: &Json) -> (Vec<SongItem>, Option<String>) {
    let two_col = json.get("contents").get("twoColumnBrowseResultsRenderer");
    let shelf = if two_col.exists() {
        two_col
            .get("secondaryContents")
            .get("sectionListRenderer")
            .get("contents")
            .at(0)
            .get("musicPlaylistShelfRenderer")
    } else {
        let single_sec = json
            .get("contents")
            .get("singleColumnBrowseResultsRenderer")
            .get("tabs")
            .at(0)
            .get("tabRenderer")
            .get("content")
            .get("sectionListRenderer")
            .get("contents")
            .at(0);
        if single_sec.get("musicPlaylistShelfRenderer").exists() {
            single_sec.get("musicPlaylistShelfRenderer")
        } else {
            single_sec.get("musicShelfRenderer")
        }
    };

    if shelf.exists() {
        let contents = shelf.get("contents");
        let songs = contents
            .children("musicResponsiveListItemRenderer")
            .into_iter()
            .filter_map(|r| renderers::list_item(&r, None).and_then(|i| i.song().cloned()))
            .collect();
        let cont = contents.continuation().or_else(|| shelf.continuation());
        return (songs, cont);
    }

    let appended = json
        .get("onResponseReceivedActions")
        .at(0)
        .get("appendContinuationItemsAction")
        .get("continuationItems");
    if appended.exists() {
        let songs = appended
            .children("musicResponsiveListItemRenderer")
            .into_iter()
            .filter_map(|r| renderers::list_item(&r, None).and_then(|i| i.song().cloned()))
            .collect();
        return (songs, appended.continuation());
    }

    let cont_contents = json.get("continuationContents");
    let pl_cont = cont_contents.get("musicPlaylistShelfContinuation");
    if pl_cont.exists() {
        let contents = pl_cont.get("contents");
        let songs = contents
            .children("musicResponsiveListItemRenderer")
            .into_iter()
            .filter_map(|r| renderers::list_item(&r, None).and_then(|i| i.song().cloned()))
            .collect();
        return (songs, contents.continuation().or_else(|| pl_cont.continuation()));
    }

    let shelf_cont = cont_contents.get("musicShelfContinuation");
    if shelf_cont.exists() {
        let contents = shelf_cont.get("contents");
        let songs = contents
            .children("musicResponsiveListItemRenderer")
            .into_iter()
            .filter_map(|r| renderers::list_item(&r, None).and_then(|i| i.song().cloned()))
            .collect();
        return (songs, contents.continuation().or_else(|| shelf_cont.continuation()));
    }

    (Vec::new(), None)
}

async fn fetch_browse_songs_session(
    http: &reqwest::Client,
    store: &YouTubeMusicStore,
    browse_id: &str,
) -> Result<Vec<SongItem>, String> {
    let bytes = ytm_post(http, store, "browse", json!({ "browseId": browse_id }), &[]).await?;
    let parsed = Json::from_slice(&bytes)?;
    let (mut songs, mut next) = parse_songs_from_playlist_json(&parsed);

    let mut seen: HashSet<String> = songs.iter().map(|s| s.id.clone()).collect();
    let mut pages = 0usize;
    while let Some(token) = next.take() {
        if pages >= MAX_PAGES {
            break;
        }
        pages += 1;
        let Ok(page_bytes) = ytm_post(http, store, "browse", json!({}), &[("continuation", &token), ("ctoken", &token)]).await else {
            break;
        };
        let Ok(page_json) = Json::from_slice(&page_bytes) else { break };
        let (batch, cont) = parse_songs_from_playlist_json(&page_json);
        for song in batch {
            if seen.insert(song.id.clone()) {
                songs.push(song);
            }
        }
        next = cont;
    }

    Ok(songs)
}

pub async fn fetch_liked_songs_session(
    http: &reqwest::Client,
    store: &YouTubeMusicStore,
) -> Result<Vec<SongItem>, String> {
    fetch_browse_songs_session(http, store, "FEmusic_liked_videos").await
}

pub async fn fetch_playlist_tracks_session(
    http: &reqwest::Client,
    store: &YouTubeMusicStore,
    playlist_id: &str,
) -> Result<Vec<SongItem>, String> {
    let trimmed = playlist_id.trim();
    let vl_id = if trimmed.starts_with("VL") {
        trimmed.to_string()
    } else {
        format!("VL{trimmed}")
    };
    fetch_browse_songs_session(http, store, &vl_id).await
}

pub fn song_to_picker_track(song: &SongItem) -> SpotifyTrack {
    let artist = song.artists.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", ");
    SpotifyTrack {
        source_id: format!("ytm:{}", song.id),
        title: song.title.clone(),
        artist,
        album: song.album.as_ref().map(|a| a.name.clone()).unwrap_or_default(),
        duration_ms: song.duration.unwrap_or(0).saturating_mul(1000),
        added_at_ms: None,
        isrc: None,
        cover_url: (!song.thumbnail.is_empty()).then(|| song.thumbnail.clone()),
    }
}

pub fn parse_ytmusic_playlist_url(input: &str) -> Option<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }
    if !trimmed.contains("://") && !trimmed.contains('/') {
        let id = trimmed.strip_prefix("VL").unwrap_or(trimmed);
        let valid = (id.starts_with("PL") || id.starts_with("OLAK5uy_") || id.starts_with("RDCLAK5uy_"))
            && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
        return valid.then(|| id.to_string());
    }
    let url = Url::parse(trimmed).ok()?;
    let host = url.host_str()?.to_ascii_lowercase();
    let supported = host == "music.youtube.com"
        || host == "youtube.com"
        || host == "www.youtube.com"
        || host == "m.youtube.com"
        || host == "youtu.be";
    if !supported {
        return None;
    }
    let list_id = url.query_pairs().find(|(k, _)| k == "list").map(|(_, v)| v.into_owned())?;
    let id = list_id.strip_prefix("VL").unwrap_or(&list_id).trim();
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return None;
    }
    Some(id.to_string())
}

pub async fn fetch_public_playlist(
    innertube: &InnerTube,
    input: &str,
) -> Result<(String, Option<String>, Vec<SongItem>), String> {
    let id = parse_ytmusic_playlist_url(input)
        .ok_or_else(|| "Unrecognized YouTube Music playlist link. Paste a music.youtube.com/playlist?list=... link.".to_string())?;
    let page = innertube.playlist(&id).await?;
    let title = page.playlist.title;
    let cover_url = page.playlist.thumbnail;
    let mut songs = page.songs;
    let mut seen: HashSet<String> = songs.iter().map(|s| s.id.clone()).collect();
    let mut next = page.continuation;
    let mut pages = 0usize;
    while let Some(token) = next.take() {
        if pages >= MAX_PAGES {
            break;
        }
        pages += 1;
        let Ok((batch, cont)) = innertube.playlist_continuation(&token).await else {
            break;
        };
        for song in batch {
            if seen.insert(song.id.clone()) {
                songs.push(song);
            }
        }
        next = cont;
    }
    if songs.is_empty() {
        return Err("No songs found in that YouTube Music playlist.".to_string());
    }
    Ok((title, cover_url, songs))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("natki-ytm-test-{tag}-{}", uuid::Uuid::new_v4()));
        let _ = fs::create_dir_all(&dir);
        dir
    }

    #[test]
    fn extracts_sapisid_and_computes_sapisidhash() {
        let cookie = "VISITOR_INFO1_LIVE=xyz; SAPISID=abc/123; __Secure-3PAPISID=pref/456";
        assert_eq!(extract_sapisid(cookie).as_deref(), Some("pref/456"));
        assert_eq!(extract_sapisid("SAPISID=only_plain; SID=s1").as_deref(), Some("only_plain"));
        assert_eq!(extract_sapisid("__Secure-1PAPISID=one_p").as_deref(), Some("one_p"));
        assert_eq!(extract_sapisid("SID=s1; HSID=h1"), None);

        // SHA-1("1700000000 abc/123 https://music.youtube.com")
        let hdr = sapisidhash_header("abc/123", 1_700_000_000, YTMUSIC_ORIGIN);
        assert!(hdr.starts_with("SAPISIDHASH 1700000000_"));
        assert_eq!(hdr.len(), "SAPISIDHASH 1700000000_".len() + 40);
        // Deterministic for identical inputs
        assert_eq!(hdr, sapisidhash_header("abc/123", 1_700_000_000, YTMUSIC_ORIGIN));

        let multi = "SAPISID=plain_v; __Secure-1PAPISID=one_v; __Secure-3PAPISID=three_v";
        let full_auth = sapisidhash_authorization_for_cookie(multi, 1_700_000_000, YTMUSIC_ORIGIN).unwrap();
        let pieces: Vec<&str> = full_auth.split(' ').collect();
        assert_eq!(pieces.len(), 6);
        assert_eq!(pieces[0], "SAPISIDHASH");
        assert_eq!(pieces[2], "SAPISID1PHASH");
        assert_eq!(pieces[4], "SAPISID3PHASH");
        assert_eq!(format!("{} {}", pieces[0], pieces[1]), sapisidhash_header("plain_v", 1_700_000_000, YTMUSIC_ORIGIN));
        assert_eq!(format!("{} {}", pieces[2], pieces[3]), sapisidhash_scheme("SAPISID1PHASH", "one_v", 1_700_000_000, YTMUSIC_ORIGIN));
        assert_eq!(format!("{} {}", pieces[4], pieces[5]), sapisidhash_scheme("SAPISID3PHASH", "three_v", 1_700_000_000, YTMUSIC_ORIGIN));
        assert_eq!(sapisidhash_authorization_for_cookie("SID=only", 1_700_000_000, YTMUSIC_ORIGIN), None);
    }

    #[test]
    fn parses_ytmusic_playlist_urls() {
        assert_eq!(
            parse_ytmusic_playlist_url("https://music.youtube.com/playlist?list=PL12345_abc-9"),
            Some("PL12345_abc-9".into())
        );
        assert_eq!(
            parse_ytmusic_playlist_url("https://www.youtube.com/playlist?list=VLOLAK5uy_xyz"),
            Some("OLAK5uy_xyz".into())
        );
        assert_eq!(
            parse_ytmusic_playlist_url("PLrawId_123"),
            Some("PLrawId_123".into())
        );
        assert_eq!(parse_ytmusic_playlist_url("https://open.spotify.com/playlist/abc"), None);
        assert_eq!(parse_ytmusic_playlist_url(""), None);
    }

    #[test]
    fn parses_account_menu_and_playlists_payload() {
        let menu = br#"{
            "actions": [{
                "openPopupAction": {
                    "popup": {
                        "multiPageMenuRenderer": {
                            "header": {
                                "activeAccountHeaderRenderer": {
                                    "accountName": { "runs": [{ "text": "Tomato" }] }
                                }
                            }
                        }
                    }
                }
            }]
        }"#;
        assert_eq!(parse_account_name(menu).as_deref(), Some("Tomato"));

        let payload = br#"{
            "contents": {
                "singleColumnBrowseResultsRenderer": {
                    "tabs": [{
                        "tabRenderer": {
                            "content": {
                                "sectionListRenderer": {
                                    "contents": [{
                                        "gridRenderer": {
                                            "items": [
                                                {
                                                    "musicTwoRowItemRenderer": {
                                                        "title": { "runs": [{ "text": "Liked Music" }] },
                                                        "subtitle": { "runs": [{ "text": "Auto playlist" }] },
                                                        "navigationEndpoint": {
                                                            "browseEndpoint": {
                                                                "browseId": "VLLM",
                                                                "browseEndpointContextSupportedConfigs": {
                                                                    "browseEndpointContextMusicConfig": {
                                                                        "pageType": "MUSIC_PAGE_TYPE_PLAYLIST"
                                                                    }
                                                                }
                                                            }
                                                        }
                                                    }
                                                },
                                                {
                                                    "musicTwoRowItemRenderer": {
                                                        "title": { "runs": [{ "text": "Late Night" }] },
                                                        "subtitle": { "runs": [{ "text": "Playlist \u2022 24 songs" }] },
                                                        "thumbnailRenderer": {
                                                            "musicThumbnailRenderer": {
                                                                "thumbnail": {
                                                                    "thumbnails": [
                                                                        { "url": "https://example.com/small.jpg", "width": 120, "height": 120 },
                                                                        { "url": "https://example.com/large.jpg", "width": 544, "height": 544 }
                                                                    ]
                                                                }
                                                            }
                                                        },
                                                        "navigationEndpoint": {
                                                            "browseEndpoint": {
                                                                "browseId": "VLPLabc123",
                                                                "browseEndpointContextSupportedConfigs": {
                                                                    "browseEndpointContextMusicConfig": {
                                                                        "pageType": "MUSIC_PAGE_TYPE_PLAYLIST"
                                                                    }
                                                                }
                                                            }
                                                        }
                                                    }
                                                }
                                            ]
                                        }
                                    }]
                                }
                            }
                        }
                    }]
                }
            }
        }"#;
        let json = Json::from_slice(payload).unwrap();
        let (list, cont) = parse_playlists_from_json(&json);
        assert!(cont.is_none());
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, "PLabc123");
        assert_eq!(list[0].name, "Late Night");
        assert_eq!(list[0].tracks_total, 24);
        assert_eq!(list[0].cover_url.as_deref(), Some("https://example.com/large.jpg"));
    }

    #[test]
    fn parses_subscribed_artists_and_normalizes_mpla_prefix() {
        assert_eq!(normalize_artist_channel_id("MPLAUCxyz123").as_deref(), Some("UCxyz123"));
        assert_eq!(normalize_artist_channel_id("UCdirect456").as_deref(), Some("UCdirect456"));
        assert_eq!(normalize_artist_channel_id("PLnotartist"), None);
        let payload = r#"{
            "contents": {
                "singleColumnBrowseResultsRenderer": {
                    "tabs": [{
                        "tabRenderer": {
                            "content": {
                                "sectionListRenderer": {
                                    "contents": [{
                                        "musicShelfRenderer": {
                                            "contents": [{
                                                "musicResponsiveListItemRenderer": {
                                                    "thumbnail": {
                                                        "musicThumbnailRenderer": {
                                                            "thumbnail": {
                                                                "thumbnails": [
                                                                    { "url": "https://example.com/ar.jpg", "width": 120, "height": 120 }
                                                                ]
                                                            }
                                                        }
                                                    },
                                                    "flexColumns": [
                                                        {
                                                            "musicResponsiveListItemFlexColumnRenderer": {
                                                                "text": { "runs": [{ "text": "Sơn Tùng M-TP" }] }
                                                            }
                                                        },
                                                        {
                                                            "musicResponsiveListItemFlexColumnRenderer": {
                                                                "text": { "runs": [{ "text": "10M subscribers" }] }
                                                            }
                                                        }
                                                    ],
                                                    "navigationEndpoint": {
                                                        "browseEndpoint": {
                                                            "browseId": "MPLAUCabc999",
                                                            "browseEndpointContextSupportedConfigs": {
                                                                "browseEndpointContextMusicConfig": {
                                                                    "pageType": "MUSIC_PAGE_TYPE_LIBRARY_ARTIST"
                                                                }
                                                            }
                                                        }
                                                    }
                                                }
                                            }]
                                        }
                                    }]
                                }
                            }
                        }
                    }]
                }
            }
        }"#;
        let json = Json::from_slice(payload.as_bytes()).unwrap();
        let (artists, cont) = parse_artists_from_json(&json);
        assert!(cont.is_none());
        assert_eq!(artists.len(), 1);
        assert_eq!(artists[0].id, "UCabc999");
        assert_eq!(artists[0].title, "Sơn Tùng M-TP");
        assert_eq!(artists[0].thumbnail.as_deref(), Some("https://example.com/ar.jpg"));
    }

    #[test]
    fn store_roundtrips_session_config_cache_and_playlists() {
        let dir = temp_dir("store");
        let store = YouTubeMusicStore::open(&dir);
        assert!(!store.snapshot().connected);
        assert!(store.set_manual_cookie("SID=123".into()).is_err());

        store
            .set_manual_cookie("Cookie: SID=s1; __Secure-3PAPISID=abc999".into())
            .expect("valid cookie");
        store.set_display_name("Tomato".into());
        store.set_cached_playlists(vec![YtMusicPlaylistMeta {
            id: "PL1".into(),
            name: "Chill".into(),
            snapshot_id: "snap".into(),
            tracks_total: 12,
            cover_url: Some("https://example.com/c.jpg".into()),
        }]);
        store.put_playlist(SyncedYtMusicPlaylist {
            playlist_id: "PL1".into(),
            local_playlist_id: "ytm-local-1".into(),
            name: "Chill".into(),
            snapshot_id: "snap".into(),
            cover_url: Some("https://example.com/c.jpg".into()),
            last_synced_at: 100,
        });
        let mut cfg = store.config();
        cfg.selected_playlists = Some(vec!["PL1".into()]);
        cfg.excluded_tracks = vec!["ytm:skip1".into()];
        store.save_config(cfg);

        let reloaded = YouTubeMusicStore::open(&dir);
        let snap = reloaded.snapshot();
        assert!(snap.connected);
        assert_eq!(snap.display_name.as_deref(), Some("Tomato"));
        assert_eq!(snap.playlist_count, 1);
        assert_eq!(snap.cached_playlists.len(), 1);
        assert!(snap.config.is_playlist_selected("PL1"));
        assert!(!snap.config.is_playlist_selected("PL2"));
        assert!(snap.config.is_track_excluded("ytm:skip1"));

        reloaded.disconnect();
        assert!(!reloaded.snapshot().connected);
        assert!(reloaded.snapshot().cached_playlists.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn recovers_cookie_from_schema_drifted_store() {
        let dir = std::env::temp_dir().join(format!("natki-ytm-recover-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join(STORE_FILE),
            r#"{"cookie":"SAPISID=abc123; SID=xyz","displayName":"Kan","playlistMap":{"bad":123}}"#,
        )
        .unwrap();
        let recovered = YouTubeMusicStore::open(&dir);
        assert!(recovered.snapshot().connected);
        assert_eq!(recovered.snapshot().display_name.as_deref(), Some("Kan"));
        let _ = fs::remove_dir_all(&dir);
    }
}
