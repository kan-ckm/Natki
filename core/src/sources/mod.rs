// unified self-hosted / remote media server layer (OpenSubsonic, Jellyfin, Emby, WebDAV, Plex, DLNA, Radio & Podcasts)
// secrets live separately in RemoteSecrets.json (0600 on unix), never in Settings, Backup v2, URLs, or logs

pub mod dlna;
pub mod jellyfin;
pub mod opensubsonic;
pub mod plex;
pub mod radio_rss;
pub mod webdav;

use crate::replaygain::ReplayGainInfo;
use crate::romanize::transliterate_for_matching;
use crate::youtube::models::{AlbumItem, PlaylistItem, SongItem};
use crate::youtube::search::fold_phrase;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
use std::time::Duration;
use tokio::sync::RwLock;
use uuid::Uuid;

pub const REMOTE_SOURCES_FILE: &str = "RemoteSources.json";
pub const REMOTE_SECRETS_FILE: &str = "RemoteSecrets.json";
pub const REMOTE_COVER_PREFIX: &str = "remote-art:";
pub const REMOTE_COLLECTION_PREFIX: &str = "remote:";

const CLIENT_NAME: &str = "Natki";
const CLIENT_VERSION: &str = "2.8.0";
const API_TIMEOUT: Duration = Duration::from_secs(18);
const STREAM_READ_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ServerKind {
    #[default]
    OpenSubsonic,
    Jellyfin,
    Emby,
    WebDav,
    Plex,
    Dlna,
    RadioRss,
}

impl ServerKind {
    pub const ALL: [Self; 7] = [
        Self::OpenSubsonic,
        Self::Jellyfin,
        Self::Emby,
        Self::WebDav,
        Self::Plex,
        Self::Dlna,
        Self::RadioRss,
    ];

    pub const fn prefix(self) -> &'static str {
        match self {
            Self::OpenSubsonic => "sub",
            Self::Jellyfin => "jf",
            Self::Emby => "emby",
            Self::WebDav => "dav",
            Self::Plex => "plex",
            Self::Dlna => "dlna",
            Self::RadioRss => "feed",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::OpenSubsonic => "OpenSubsonic",
            Self::Jellyfin => "Jellyfin",
            Self::Emby => "Emby",
            Self::WebDav => "WebDAV",
            Self::Plex => "Plex",
            Self::Dlna => "DLNA",
            Self::RadioRss => "Radio & Podcasts",
        }
    }

    pub const fn supports_auth(self) -> bool {
        !matches!(self, Self::Dlna | Self::RadioRss)
    }

    pub const fn supports_transcode(self) -> bool {
        matches!(self, Self::OpenSubsonic | Self::Jellyfin | Self::Emby | Self::Plex)
    }

    pub const fn supports_lossless_upgrade(self) -> bool {
        matches!(
            self,
            Self::OpenSubsonic | Self::Jellyfin | Self::Emby | Self::Plex | Self::WebDav
        )
    }

    pub fn from_prefix(prefix: &str) -> Option<Self> {
        match prefix {
            "sub" => Some(Self::OpenSubsonic),
            "jf" => Some(Self::Jellyfin),
            "emby" => Some(Self::Emby),
            "dav" => Some(Self::WebDav),
            "plex" => Some(Self::Plex),
            "dlna" => Some(Self::Dlna),
            "feed" => Some(Self::RadioRss),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TranscodePolicy {
    #[default]
    DirectPlay,
    Balanced256,
    DataSaver128,
}

impl TranscodePolicy {
    pub const ALL: [Self; 3] = [Self::DirectPlay, Self::Balanced256, Self::DataSaver128];

    pub const fn label(self) -> &'static str {
        match self {
            Self::DirectPlay => "Direct play",
            Self::Balanced256 => "Balanced 256k",
            Self::DataSaver128 => "Data saver 128k",
        }
    }

    pub const fn max_bitrate_kbps(self) -> Option<u32> {
        match self {
            Self::DirectPlay => None,
            Self::Balanced256 => Some(256),
            Self::DataSaver128 => Some(128),
        }
    }
}

// non-sensitive server account metadata saved in RemoteSources.json
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteAccount {
    pub id: String,
    pub kind: ServerKind,
    pub name: String,
    pub base_url: String,
    #[serde(default)]
    pub username: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub allow_insecure_http: bool,
    #[serde(default)]
    pub allow_invalid_certs: bool,
    #[serde(default)]
    pub transcode_policy: TranscodePolicy,
    #[serde(default)]
    pub server_version: String,
    #[serde(default)]
    pub extensions: Vec<String>,
    #[serde(default)]
    pub created_at: i64,
}

fn default_true() -> bool {
    true
}

// secret credentials saved exclusively in RemoteSecrets.json (0600 on unix)
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteSecret {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub api_key: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub password: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub access_token: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub user_id: String,
    #[serde(default)]
    pub device_id: String,
}

impl RemoteSecret {
    pub fn ensure_device_id(&mut self) {
        if self.device_id.trim().is_empty() {
            self.device_id = format!("natki-{}", Uuid::new_v4());
        }
    }

    pub fn has_any_credential(&self) -> bool {
        !self.api_key.is_empty() || !self.access_token.is_empty() || !self.password.is_empty()
    }
}

// input sent from UI when creating/updating/testing an account (empty fields keep existing secret on edit)
#[derive(Clone, Debug, Default)]
pub struct RemoteSecretInput {
    pub api_key: String,
    pub password: String,
    pub access_token: String,
    pub user_id: String,
}

impl RemoteSecretInput {
    pub fn is_empty(&self) -> bool {
        self.api_key.trim().is_empty()
            && self.password.is_empty()
            && self.access_token.trim().is_empty()
            && self.user_id.trim().is_empty()
    }

    pub fn merged_with(&self, existing: Option<&RemoteSecret>) -> RemoteSecret {
        let mut out = existing.cloned().unwrap_or_default();
        if !self.api_key.trim().is_empty() {
            out.api_key = self.api_key.trim().to_string();
        }
        if !self.password.is_empty() {
            out.password = self.password.clone();
        }
        if !self.access_token.trim().is_empty() {
            out.access_token = self.access_token.trim().to_string();
        }
        if !self.user_id.trim().is_empty() {
            out.user_id = self.user_id.trim().to_string();
        }
        out.ensure_device_id();
        out
    }
}

// safe projection sent to UI without any passwords, tokens, or api keys
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteAccountSummary {
    pub account: RemoteAccount,
    pub has_secret: bool,
    pub has_api_key: bool,
    pub has_token: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteTestResult {
    pub server_name: String,
    pub server_version: String,
    pub extensions: Vec<String>,
    pub auth_mode: String,
    pub latency_ms: u64,
    pub access_token: Option<String>,
    pub user_id: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct RemoteBrowseResult {
    pub account_id: String,
    pub albums: Vec<AlbumItem>,
    pub playlists: Vec<PlaylistItem>,
    pub songs: Vec<SongItem>,
}

#[derive(Clone, Debug)]
pub struct RemoteCollection {
    pub title: String,
    pub subtitle: String,
    pub cover: Option<String>,
    pub songs: Vec<SongItem>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscoveredServer {
    pub kind: ServerKind,
    pub name: String,
    pub base_url: String,
    pub detail: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlexPinStart {
    pub id: u64,
    pub code: String,
    pub auth_url: String,
    pub device_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlexPinPoll {
    pub token: Option<String>,
    pub servers: Vec<DiscoveredServer>,
}

#[derive(Clone, Debug)]
pub struct RemoteStreamInfo {
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub codec: String,
    pub mime: Option<String>,
    pub bitrate_kbps: Option<i64>,
    pub sample_rate: Option<i64>,
    pub file_size: Option<u64>,
    pub duration_secs: Option<f64>,
    pub replay_gain: Option<ReplayGainInfo>,
    pub transcoded: bool,
    pub live: bool,
    pub allow_invalid_certs: bool,
    pub provider_label: String,
}

pub fn is_live_remote_song(song: &SongItem) -> bool {
    song.is_remote_server() && song.id.starts_with("live-")
}

pub fn is_lossless_codec(codec: &str) -> bool {
    matches!(
        codec.trim().to_ascii_uppercase().as_str(),
        "FLAC" | "ALAC" | "WAV" | "AIFF" | "PCM"
    )
}

// Single Source of Truth URI / ID builders & parsers

pub fn source_tag(kind: ServerKind, account_id: &str) -> String {
    format!("{}:{}", kind.prefix(), account_id)
}

pub fn parse_source_tag(source: &str) -> Option<(ServerKind, &str)> {
    let (prefix, account_id) = source.split_once(':')?;
    if account_id.is_empty() {
        return None;
    }
    Some((ServerKind::from_prefix(prefix)?, account_id))
}

pub fn cover_uri(kind: ServerKind, account_id: &str, item_id: &str) -> String {
    format!("{REMOTE_COVER_PREFIX}{}:{account_id}:{item_id}", kind.prefix())
}

pub fn parse_cover_uri(url: &str) -> Option<(ServerKind, &str, &str)> {
    let rest = url.strip_prefix(REMOTE_COVER_PREFIX)?;
    let (prefix, rest) = rest.split_once(':')?;
    let (account_id, item_id) = rest.split_once(':')?;
    if account_id.is_empty() || item_id.is_empty() {
        return None;
    }
    Some((ServerKind::from_prefix(prefix)?, account_id, item_id))
}

pub fn encode_remote_collection_id(account_id: &str, item_id: &str) -> String {
    format!("{REMOTE_COLLECTION_PREFIX}{account_id}:{item_id}")
}

pub fn parse_remote_collection_id(id: &str) -> Option<(&str, &str)> {
    let rest = id.strip_prefix(REMOTE_COLLECTION_PREFIX)?;
    let (account_id, item_id) = rest.split_once(':')?;
    if account_id.is_empty() || item_id.is_empty() {
        return None;
    }
    Some((account_id, item_id))
}

pub fn is_remote_collection_id(id: &str) -> bool {
    parse_remote_collection_id(id).is_some()
}

pub fn normalize_base_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err("Enter a server URL.".into());
    }
    let with_scheme = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_string()
    } else {
        format!("https://{trimmed}")
    };
    let parsed = url::Url::parse(&with_scheme).map_err(|_| "Enter a valid server URL.".to_string())?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return Err("Server URL must start with http:// or https://.".into());
    }
    Ok(parsed.as_str().trim_end_matches('/').to_string())
}

// identifies loopback, RFC1918 LAN, Tailscale CGNAT, and local mDNS hostnames
pub fn is_lan_or_loopback_url(raw: &str) -> bool {
    let Ok(parsed) = url::Url::parse(raw.trim()) else {
        return false;
    };
    let Some(host) = parsed.host_str() else {
        return false;
    };
    let host_l = host.trim_matches(['[', ']']).to_ascii_lowercase();
    if host_l == "localhost"
        || host_l.ends_with(".local")
        || host_l.ends_with(".lan")
        || host_l.ends_with(".home")
        || host_l.ends_with(".internal")
    {
        return true;
    }
    match host_l.parse::<IpAddr>() {
        Ok(IpAddr::V4(v4)) => {
            let [a, b, _, _] = v4.octets();
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || (a == 100 && (64..=127).contains(&b))
        }
        Ok(IpAddr::V6(v6)) => v6.is_loopback() || (v6.segments()[0] & 0xfe00) == 0xfc00,
        Err(_) => false,
    }
}

// shared helper formatting millisecond timestamps into standard [mm:ss.xx] LRC lines
pub fn format_lrc_timestamp(ms: u64) -> String {
    let total_secs = ms / 1000;
    let mins = total_secs / 60;
    let secs = total_secs % 60;
    let centis = (ms % 1000) / 10;
    format!("[{mins:02}:{secs:02}.{centis:02}]")
}

#[derive(Default, Serialize, Deserialize)]
struct AccountsFile {
    #[serde(default)]
    accounts: Vec<RemoteAccount>,
}

#[derive(Default, Serialize, Deserialize)]
struct SecretsFile {
    #[serde(default)]
    secrets: HashMap<String, RemoteSecret>,
}

struct Store {
    accounts: Vec<RemoteAccount>,
    secrets: HashMap<String, RemoteSecret>,
}

pub struct RemoteSources {
    accounts_path: PathBuf,
    secrets_path: PathBuf,
    store: RwLock<Store>,
    webdav_cache: RwLock<HashMap<String, webdav::WebDavIndex>>,
    dlna_cache: RwLock<HashMap<String, dlna::DlnaCache>>,
    radio_cache: RwLock<HashMap<String, radio_rss::FeedIndex>>,
    http_strict: reqwest::Client,
    http_insecure: reqwest::Client,
    stream_strict: reqwest::Client,
    stream_insecure: reqwest::Client,
}

impl RemoteSources {
    pub fn new(data_dir: PathBuf) -> Self {
        let accounts_path = data_dir.join(REMOTE_SOURCES_FILE);
        let secrets_path = data_dir.join(REMOTE_SECRETS_FILE);
        let accounts = read_json::<AccountsFile>(&accounts_path).map(|f| f.accounts).unwrap_or_default();
        let secrets = read_json::<SecretsFile>(&secrets_path).map(|f| f.secrets).unwrap_or_default();

        let http_strict = build_client(false, Some(API_TIMEOUT), None);
        let http_insecure = build_client(true, Some(API_TIMEOUT), None);
        let stream_strict = build_client(false, None, Some(STREAM_READ_TIMEOUT));
        let stream_insecure = build_client(true, None, Some(STREAM_READ_TIMEOUT));

        Self {
            accounts_path,
            secrets_path,
            store: RwLock::new(Store { accounts, secrets }),
            webdav_cache: RwLock::new(HashMap::new()),
            dlna_cache: RwLock::new(HashMap::new()),
            radio_cache: RwLock::new(HashMap::new()),
            http_strict,
            http_insecure,
            stream_strict,
            stream_insecure,
        }
    }

    async fn clear_account_caches(&self, account_id: &str) {
        self.webdav_cache.write().await.remove(account_id);
        self.dlna_cache.write().await.remove(account_id);
        self.radio_cache.write().await.remove(account_id);
    }

    fn api_client(&self, allow_invalid_certs: bool) -> &reqwest::Client {
        if allow_invalid_certs { &self.http_insecure } else { &self.http_strict }
    }

    pub fn stream_client(&self, allow_invalid_certs: bool) -> reqwest::Client {
        if allow_invalid_certs { self.stream_insecure.clone() } else { self.stream_strict.clone() }
    }

    pub async fn list(&self) -> Vec<RemoteAccountSummary> {
        let guard = self.store.read().await;
        guard
            .accounts
            .iter()
            .map(|a| summary_of(a, guard.secrets.get(&a.id)))
            .collect()
    }

    pub async fn upsert(
        &self,
        mut account: RemoteAccount,
        secret_input: Option<RemoteSecretInput>,
    ) -> Result<RemoteAccountSummary, String> {
        account.base_url = normalize_base_url(&account.base_url)?;
        if account.name.trim().is_empty() {
            account.name = default_account_name(&account);
        } else {
            account.name = account.name.trim().to_string();
        }
        account.username = account.username.trim().to_string();
        if account.base_url.starts_with("http://") && !is_lan_or_loopback_url(&account.base_url) {
            account.allow_insecure_http = true;
        }
        if account.id.trim().is_empty() {
            account.id = format!("srv-{}", &Uuid::new_v4().simple().to_string()[..12]);
            account.created_at = chrono::Utc::now().timestamp_millis();
        }

        let (summary, accounts_snap, secrets_snap) = {
            let mut guard = self.store.write().await;
            let mut secret = secret_input
                .as_ref()
                .map(|inp| inp.merged_with(guard.secrets.get(&account.id)))
                .unwrap_or_else(|| guard.secrets.get(&account.id).cloned().unwrap_or_default());
            secret.ensure_device_id();
            guard.secrets.insert(account.id.clone(), secret.clone());

            if let Some(pos) = guard.accounts.iter().position(|a| a.id == account.id) {
                if account.created_at == 0 {
                    account.created_at = guard.accounts[pos].created_at;
                }
                guard.accounts[pos] = account.clone();
            } else {
                guard.accounts.push(account.clone());
            }
            let summary = summary_of(&account, Some(&secret));
            (summary, guard.accounts.clone(), guard.secrets.clone())
        };

        write_json_atomic(&self.accounts_path, &AccountsFile { accounts: accounts_snap }, false)?;
        write_json_atomic(&self.secrets_path, &SecretsFile { secrets: secrets_snap }, true)?;
        self.clear_account_caches(&summary.account.id).await;
        Ok(summary)
    }

    pub async fn remove(&self, account_id: &str) -> Result<(), String> {
        let (accounts_snap, secrets_snap) = {
            let mut guard = self.store.write().await;
            let prev = guard.accounts.len();
            guard.accounts.retain(|a| a.id != account_id);
            guard.secrets.remove(account_id);
            if guard.accounts.len() == prev {
                return Err("Server not found.".into());
            }
            (guard.accounts.clone(), guard.secrets.clone())
        };
        write_json_atomic(&self.accounts_path, &AccountsFile { accounts: accounts_snap }, false)?;
        write_json_atomic(&self.secrets_path, &SecretsFile { secrets: secrets_snap }, true)?;
        self.clear_account_caches(account_id).await;
        Ok(())
    }

    async fn account_and_secret(&self, account_id: &str) -> Option<(RemoteAccount, RemoteSecret)> {
        let guard = self.store.read().await;
        let account = guard.accounts.iter().find(|a| a.id == account_id)?.clone();
        let mut secret = guard.secrets.get(account_id).cloned().unwrap_or_default();
        secret.ensure_device_id();
        Some((account, secret))
    }

    pub async fn test_connection(
        &self,
        mut account: RemoteAccount,
        secret_input: RemoteSecretInput,
    ) -> Result<RemoteTestResult, String> {
        account.base_url = normalize_base_url(&account.base_url)?;
        account.username = account.username.trim().to_string();
        let existing = if account.id.is_empty() {
            None
        } else {
            self.store.read().await.secrets.get(&account.id).cloned()
        };
        let secret = secret_input.merged_with(existing.as_ref());
        let client = self.api_client(account.allow_invalid_certs);
        match account.kind {
            ServerKind::OpenSubsonic => opensubsonic::test_connection(client, &account, &secret).await,
            ServerKind::Jellyfin | ServerKind::Emby => jellyfin::test_connection(client, &account, &secret).await,
            ServerKind::WebDav => webdav::test_connection(client, &account, &secret).await,
            ServerKind::Plex => plex::test_connection(client, &account, &secret).await,
            ServerKind::Dlna => dlna::test_connection(client, &account).await,
            ServerKind::RadioRss => radio_rss::test_connection(client, &account).await,
        }
    }

    pub async fn start_plex_pin(&self, existing_account_id: Option<&str>) -> Result<PlexPinStart, String> {
        let device_id = existing_account_id
            .and_then(|id| {
                if id.is_empty() { None } else { Some(id) }
            })
            .map(|id| id.to_string());
        let resolved_id = match device_id {
            Some(id) => self
                .store
                .read()
                .await
                .secrets
                .get(&id)
                .map(|s| s.device_id.clone())
                .filter(|d| !d.trim().is_empty())
                .unwrap_or_else(|| format!("natki-{}", Uuid::new_v4())),
            None => format!("natki-{}", Uuid::new_v4()),
        };
        plex::start_pin(&self.http_strict, &resolved_id).await
    }

    pub async fn poll_plex_pin(&self, pin_id: u64, device_id: &str) -> Result<PlexPinPoll, String> {
        plex::poll_pin(&self.http_strict, pin_id, device_id).await
    }

    pub async fn discover_dlna_lan(&self) -> Vec<DiscoveredServer> {
        dlna::discover_lan(&self.http_strict).await
    }

    async fn ensure_webdav_index(
        &self,
        client: &reqwest::Client,
        account: &RemoteAccount,
        secret: &RemoteSecret,
        force_refresh: bool,
    ) -> Result<webdav::WebDavIndex, String> {
        if !force_refresh {
            if let Some(cached) = self.webdav_cache.read().await.get(&account.id).cloned() {
                return Ok(cached);
            }
        }
        let idx = webdav::crawl_index(client, account, secret).await?;
        self.webdav_cache.write().await.insert(account.id.clone(), idx.clone());
        Ok(idx)
    }

    async fn ensure_radio_index(
        &self,
        client: &reqwest::Client,
        account: &RemoteAccount,
        force_refresh: bool,
    ) -> Result<radio_rss::FeedIndex, String> {
        if !force_refresh {
            if let Some(cached) = self.radio_cache.read().await.get(&account.id).cloned() {
                return Ok(cached);
            }
        }
        let idx = radio_rss::load_feed(client, account).await?;
        self.radio_cache.write().await.insert(account.id.clone(), idx.clone());
        Ok(idx)
    }

    pub async fn browse(&self, account_id: &str, query: Option<&str>) -> Result<RemoteBrowseResult, String> {
        let (account, secret) = self
            .account_and_secret(account_id)
            .await
            .ok_or_else(|| "Server not found.".to_string())?;
        if !account.enabled {
            return Err("This server is disabled.".into());
        }
        let client = self.api_client(account.allow_invalid_certs);
        let q = query.map(str::trim).filter(|s| !s.is_empty());
        match account.kind {
            ServerKind::OpenSubsonic => opensubsonic::browse(client, &account, &secret, q).await,
            ServerKind::Jellyfin | ServerKind::Emby => jellyfin::browse(client, &account, &secret, q).await,
            ServerKind::WebDav => {
                let idx = self.ensure_webdav_index(client, &account, &secret, q.is_none()).await?;
                Ok(webdav::browse_from_index(&account.id, &idx, q))
            }
            ServerKind::Plex => plex::browse(client, &account, &secret, q).await,
            ServerKind::Dlna => {
                let mut cache = self.dlna_cache.read().await.get(&account.id).cloned().unwrap_or_default();
                let res = dlna::browse(client, &account, &mut cache, q).await?;
                self.dlna_cache.write().await.insert(account.id.clone(), cache);
                Ok(res)
            }
            ServerKind::RadioRss => {
                let idx = self.ensure_radio_index(client, &account, q.is_none()).await?;
                Ok(radio_rss::browse_from_index(&account.id, &idx, q))
            }
        }
    }

    pub async fn album_tracks(&self, account_id: &str, album_id: &str) -> Result<RemoteCollection, String> {
        let (account, secret) = self
            .account_and_secret(account_id)
            .await
            .ok_or_else(|| "Server not found.".to_string())?;
        let client = self.api_client(account.allow_invalid_certs);
        match account.kind {
            ServerKind::OpenSubsonic => opensubsonic::album_tracks(client, &account, &secret, album_id).await,
            ServerKind::Jellyfin | ServerKind::Emby => jellyfin::collection_tracks(client, &account, &secret, album_id, true).await,
            ServerKind::WebDav => {
                let idx = self.ensure_webdav_index(client, &account, &secret, false).await?;
                webdav::album_tracks_from_index(&account, &idx, album_id)
            }
            ServerKind::Plex => plex::album_tracks(client, &account, &secret, album_id).await,
            ServerKind::Dlna => {
                let mut cache = self.dlna_cache.read().await.get(&account.id).cloned().unwrap_or_default();
                let res = dlna::container_tracks(client, &account, &mut cache, album_id).await?;
                self.dlna_cache.write().await.insert(account.id.clone(), cache);
                Ok(res)
            }
            ServerKind::RadioRss => Err("Radio and podcast feeds do not have albums.".into()),
        }
    }

    pub async fn playlist_tracks(&self, account_id: &str, playlist_id: &str) -> Result<RemoteCollection, String> {
        let (account, secret) = self
            .account_and_secret(account_id)
            .await
            .ok_or_else(|| "Server not found.".to_string())?;
        let client = self.api_client(account.allow_invalid_certs);
        match account.kind {
            ServerKind::OpenSubsonic => opensubsonic::playlist_tracks(client, &account, &secret, playlist_id).await,
            ServerKind::Jellyfin | ServerKind::Emby => jellyfin::collection_tracks(client, &account, &secret, playlist_id, false).await,
            ServerKind::Plex => plex::playlist_tracks(client, &account, &secret, playlist_id).await,
            ServerKind::WebDav => {
                let idx = self.ensure_webdav_index(client, &account, &secret, false).await?;
                webdav::album_tracks_from_index(&account, &idx, playlist_id)
            }
            ServerKind::Dlna => {
                let mut cache = self.dlna_cache.read().await.get(&account.id).cloned().unwrap_or_default();
                let res = dlna::container_tracks(client, &account, &mut cache, playlist_id).await?;
                self.dlna_cache.write().await.insert(account.id.clone(), cache);
                Ok(res)
            }
            ServerKind::RadioRss => Err("Radio and podcast feeds do not have playlists.".into()),
        }
    }

    pub async fn resolve_stream(&self, song: &SongItem) -> Result<RemoteStreamInfo, String> {
        let source = song.source.as_deref().ok_or_else(|| "Not a remote server track.".to_string())?;
        let (kind, account_id) = parse_source_tag(source).ok_or_else(|| "Unsupported media server source.".to_string())?;
        let (account, secret) = self
            .account_and_secret(account_id)
            .await
            .ok_or_else(|| "The media server for this song was removed.".to_string())?;
        if !account.enabled {
            return Err("This media server is disabled.".into());
        }
        let client = self.api_client(account.allow_invalid_certs);
        match kind {
            ServerKind::OpenSubsonic => opensubsonic::resolve_stream(client, &account, &secret, song).await,
            ServerKind::Jellyfin | ServerKind::Emby => jellyfin::resolve_stream(&account, &secret, song),
            ServerKind::WebDav => {
                let idx = self.ensure_webdav_index(client, &account, &secret, false).await?;
                webdav::resolve_stream_from_index(&account, &secret, &idx, song)
            }
            ServerKind::Plex => plex::resolve_stream(client, &account, &secret, song).await,
            ServerKind::Dlna => {
                let mut cache = self.dlna_cache.read().await.get(&account.id).cloned().unwrap_or_default();
                let res = dlna::resolve_stream(client, &account, &mut cache, song).await?;
                self.dlna_cache.write().await.insert(account.id.clone(), cache);
                Ok(res)
            }
            ServerKind::RadioRss => {
                let idx = self.ensure_radio_index(client, &account, false).await?;
                radio_rss::resolve_stream_from_index(&account, &idx, song)
            }
        }
    }

    pub async fn fetch_cover(&self, url: &str) -> Option<Vec<u8>> {
        let (kind, account_id, item_id) = parse_cover_uri(url)?;
        let (account, secret) = self.account_and_secret(account_id).await?;
        if !account.enabled {
            return None;
        }
        let client = self.api_client(account.allow_invalid_certs);
        match kind {
            ServerKind::OpenSubsonic => opensubsonic::fetch_cover(client, &account, &secret, item_id).await,
            ServerKind::Jellyfin | ServerKind::Emby => jellyfin::fetch_cover(client, &account, &secret, item_id).await,
            ServerKind::WebDav => {
                let idx = self.webdav_cache.read().await.get(&account.id)?.clone();
                webdav::fetch_cover(client, &account, &secret, &idx, item_id).await
            }
            ServerKind::Plex => plex::fetch_cover(client, &account, &secret, item_id).await,
            ServerKind::Dlna => {
                let cache = self.dlna_cache.read().await.get(&account.id)?.clone();
                dlna::fetch_cover(client, &cache, item_id).await
            }
            ServerKind::RadioRss => {
                let idx = self.radio_cache.read().await.get(&account.id)?.clone();
                radio_rss::fetch_cover(client, &idx, item_id).await
            }
        }
    }

    pub async fn fetch_lyrics(&self, song: &SongItem) -> Option<String> {
        let source = song.source.as_deref()?;
        let (kind, account_id) = parse_source_tag(source)?;
        let (account, secret) = self.account_and_secret(account_id).await?;
        if !account.enabled {
            return None;
        }
        let client = self.api_client(account.allow_invalid_certs);
        match kind {
            ServerKind::OpenSubsonic => opensubsonic::fetch_lyrics(client, &account, &secret, song).await,
            ServerKind::Jellyfin => jellyfin::fetch_lyrics(client, &account, &secret, &song.id).await,
            ServerKind::WebDav => {
                let idx = self.webdav_cache.read().await.get(&account.id)?.clone();
                webdav::fetch_lyrics(client, &account, &secret, &idx, &song.id).await
            }
            ServerKind::Plex => plex::fetch_lyrics(client, &account, &secret, &song.id).await,
            ServerKind::Emby | ServerKind::Dlna | ServerKind::RadioRss => None,
        }
    }

    pub fn report_play(self: &Arc<Self>, song: &SongItem, submission: bool) {
        let Some(source) = song.source.as_deref() else { return };
        let Some((kind, account_id)) = parse_source_tag(source) else { return };
        if matches!(kind, ServerKind::WebDav | ServerKind::Dlna | ServerKind::RadioRss) {
            return;
        }
        let this = self.clone();
        let account_id = account_id.to_string();
        let song_id = song.id.clone();
        tokio::spawn(async move {
            let Some((account, secret)) = this.account_and_secret(&account_id).await else { return };
            if !account.enabled {
                return;
            }
            let client = this.api_client(account.allow_invalid_certs);
            match kind {
                ServerKind::OpenSubsonic => opensubsonic::scrobble(client, &account, &secret, &song_id, submission).await,
                ServerKind::Jellyfin | ServerKind::Emby => jellyfin::report_playback(client, &account, &secret, &song_id, submission).await,
                ServerKind::Plex => plex::report_playback(client, &account, &secret, &song_id, submission).await,
                ServerKind::WebDav | ServerKind::Dlna | ServerKind::RadioRss => {}
            }
        });
    }

    // Searches enabled self-hosted servers for a verified direct-play lossless (FLAC/ALAC/WAV/AIFF) match
    pub async fn find_lossless_match(&self, song: &SongItem) -> Option<(SongItem, RemoteStreamInfo)> {
        let accounts: Vec<(RemoteAccount, RemoteSecret)> = {
            let guard = self.store.read().await;
            guard
                .accounts
                .iter()
                .filter(|a| a.enabled && a.kind.supports_lossless_upgrade())
                .map(|a| {
                    let mut sec = guard.secrets.get(&a.id).cloned().unwrap_or_default();
                    sec.ensure_device_id();
                    (a.clone(), sec)
                })
                .collect()
        };
        if accounts.is_empty() {
            return None;
        }
        let clean_query = clean_search_title(&song.title);
        if clean_query.is_empty() {
            return None;
        }
        for (account, secret) in accounts {
            let Ok(browse) = self.browse(&account.id, Some(&clean_query)).await else {
                continue;
            };
            let Some((_score, best)) = browse
                .songs
                .into_iter()
                .filter_map(|cand| score_lossless_candidate(song, &cand).map(|sc| (sc, cand)))
                .max_by(|a, b| a.0.total_cmp(&b.0))
            else {
                continue;
            };
            let Ok(mut stream) = self.resolve_stream(&best).await else {
                continue;
            };
            if stream.transcoded || stream.live {
                continue;
            }
            if stream.codec.is_empty() && matches!(account.kind, ServerKind::Jellyfin | ServerKind::Emby) {
                let client = self.api_client(account.allow_invalid_certs);
                if let Some((codec, mime, sr, size)) =
                    jellyfin::fetch_direct_codec(client, &account, &secret, &best.id).await
                {
                    stream.codec = codec;
                    if stream.mime.is_none() {
                        stream.mime = mime;
                    }
                    if stream.sample_rate.is_none() {
                        stream.sample_rate = sr;
                    }
                    if stream.file_size.is_none() {
                        stream.file_size = size;
                    }
                }
            }
            if is_lossless_codec(&stream.codec) {
                return Some((best, stream));
            }
        }
        None
    }
}

static TITLE_NOISE_RE: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"(?i)\s*[\(\[](?:feat\.?|ft\.?|official|audio|video|mv|lyric|remaster|hd|4k)[^\)\]]*[\)\]]").unwrap()
});

const VERSION_TAGS: &[&str] = &[
    "live",
    "remix",
    "acoustic",
    "cover",
    "instrumental",
    "slowed",
    "sped up",
    "nightcore",
    "karaoke",
];

fn clean_search_title(raw: &str) -> String {
    TITLE_NOISE_RE.replace_all(raw, "").trim().to_string()
}

fn norm_match_text(raw: &str) -> String {
    let folded = fold_phrase(raw);
    let translit = transliterate_for_matching(&folded);
    fold_phrase(&translit)
}

fn version_flags(raw: &str) -> HashSet<&'static str> {
    let lower = raw.to_ascii_lowercase();
    VERSION_TAGS
        .iter()
        .copied()
        .filter(|tag| {
            lower
                .split(|c: char| !c.is_alphanumeric() && c != ' ')
                .any(|seg| seg.trim().contains(tag))
        })
        .collect()
}

fn token_jaccard(a: &str, b: &str) -> f32 {
    if a == b && !a.is_empty() {
        return 1.0;
    }
    let sa: HashSet<&str> = a.split_whitespace().collect();
    let sb: HashSet<&str> = b.split_whitespace().collect();
    if sa.is_empty() || sb.is_empty() {
        return 0.0;
    }
    let inter = sa.intersection(&sb).count() as f32;
    let union = sa.union(&sb).count() as f32;
    inter / union
}

// Strict matcher for lossless HotSwap: prevents swapping onto remixes, covers, live versions, or wrong artists
pub fn score_lossless_candidate(target: &SongItem, cand: &SongItem) -> Option<f32> {
    let t_title = norm_match_text(&clean_search_title(&target.title));
    let c_title = norm_match_text(&clean_search_title(&cand.title));
    if t_title.is_empty() || c_title.is_empty() {
        return None;
    }
    if version_flags(&target.title) != version_flags(&cand.title) {
        return None;
    }
    let title_sim = token_jaccard(&t_title, &c_title);
    if title_sim < 0.85 {
        return None;
    }
    let t_artist = norm_match_text(&target.artist_names());
    let c_artist = norm_match_text(&cand.artist_names());
    let artist_ok = !t_artist.is_empty()
        && !c_artist.is_empty()
        && (t_artist == c_artist
            || t_artist.contains(&c_artist)
            || c_artist.contains(&t_artist)
            || token_jaccard(&t_artist, &c_artist) >= 0.5);
    if !artist_ok {
        return None;
    }
    if let (Some(td), Some(cd)) = (target.duration, cand.duration) {
        if td > 0 && cd > 0 && (td - cd).abs() > 6 {
            return None;
        }
    }
    let dur_bonus = match (target.duration, cand.duration) {
        (Some(td), Some(cd)) if td > 0 && cd > 0 => 0.1 * (1.0 - ((td - cd).abs() as f32 / 6.0)).max(0.0),
        _ => 0.0,
    };
    Some(title_sim + dur_bonus)
}

fn summary_of(account: &RemoteAccount, secret: Option<&RemoteSecret>) -> RemoteAccountSummary {
    RemoteAccountSummary {
        account: account.clone(),
        has_secret: secret.is_some_and(RemoteSecret::has_any_credential),
        has_api_key: secret.is_some_and(|s| !s.api_key.is_empty()),
        has_token: secret.is_some_and(|s| !s.access_token.is_empty()),
    }
}

fn default_account_name(account: &RemoteAccount) -> String {
    url::Url::parse(&account.base_url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_string))
        .unwrap_or_else(|| account.kind.label().to_string())
}

fn build_client(allow_invalid_certs: bool, total_timeout: Option<Duration>, read_timeout: Option<Duration>) -> reqwest::Client {
    let mut builder = reqwest::Client::builder()
        .user_agent(format!("{CLIENT_NAME}/{CLIENT_VERSION}"))
        .danger_accept_invalid_certs(allow_invalid_certs);
    if let Some(t) = total_timeout {
        builder = builder.timeout(t);
    }
    if let Some(rt) = read_timeout {
        builder = builder.read_timeout(rt);
    }
    builder.build().unwrap_or_else(|_| reqwest::Client::new())
}

fn read_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Option<T> {
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

fn write_json_atomic<T: Serialize>(path: &Path, value: &T, private: bool) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Couldn't create data directory: {e}"))?;
    }
    let bytes = serde_json::to_vec_pretty(value).map_err(|e| format!("Couldn't encode server config: {e}"))?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, &bytes).map_err(|e| format!("Couldn't write server config: {e}"))?;
    #[cfg(unix)]
    if private {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    let _ = private;
    fs::rename(&tmp, path).map_err(|e| format!("Couldn't save server config: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_cover_and_collection_uris_roundtrip() {
        let src = source_tag(ServerKind::OpenSubsonic, "srv-1");
        assert_eq!(src, "sub:srv-1");
        assert_eq!(parse_source_tag(&src), Some((ServerKind::OpenSubsonic, "srv-1")));
        assert_eq!(parse_source_tag("local"), None);
        assert_eq!(parse_source_tag("link:phone1"), None);

        let cover = cover_uri(ServerKind::Jellyfin, "srv-2", "abc:123");
        assert_eq!(cover, "remote-art:jf:srv-2:abc:123");
        assert_eq!(parse_cover_uri(&cover), Some((ServerKind::Jellyfin, "srv-2", "abc:123")));

        let col = encode_remote_collection_id("srv-3", "pl:9");
        assert_eq!(col, "remote:srv-3:pl:9");
        assert_eq!(parse_remote_collection_id(&col), Some(("srv-3", "pl:9")));
        assert!(is_remote_collection_id(&col));
    }

    #[test]
    fn lan_detection_and_url_normalization_work() {
        assert_eq!(normalize_base_url("http://192.168.1.5:4533/").unwrap(), "http://192.168.1.5:4533");
        assert_eq!(normalize_base_url("music.example.com").unwrap(), "https://music.example.com");
        assert!(is_lan_or_loopback_url("http://localhost:4533"));
        assert!(is_lan_or_loopback_url("http://192.168.1.20:8096"));
        assert!(is_lan_or_loopback_url("http://10.0.0.2:4533"));
        assert!(is_lan_or_loopback_url("http://100.80.1.2:4533"));
        assert!(is_lan_or_loopback_url("http://nas.local:4533"));
        assert!(!is_lan_or_loopback_url("http://music.example.com"));
        assert_eq!(format_lrc_timestamp(65_430), "[01:05.43]");
    }

    #[test]
    fn secrets_merge_preserves_existing_values_when_blank() {
        let existing = RemoteSecret {
            api_key: "old-key".into(),
            password: "old-pass".into(),
            access_token: "old-tok".into(),
            user_id: "uid-1".into(),
            device_id: "dev-1".into(),
        };
        let merged = RemoteSecretInput::default().merged_with(Some(&existing));
        assert_eq!(merged.api_key, "old-key");
        assert_eq!(merged.password, "old-pass");
        assert_eq!(merged.access_token, "old-tok");
        assert_eq!(merged.device_id, "dev-1");
    }

    #[test]
    fn all_server_kind_prefixes_and_lossless_helpers_work() {
        for kind in ServerKind::ALL {
            assert_eq!(ServerKind::from_prefix(kind.prefix()), Some(kind));
            let src = source_tag(kind, "acc-1");
            assert_eq!(parse_source_tag(&src), Some((kind, "acc-1")));
        }
        assert!(is_lossless_codec("flac"));
        assert!(is_lossless_codec("ALAC"));
        assert!(is_lossless_codec("WAV"));
        assert!(!is_lossless_codec("OPUS"));
        assert!(!is_lossless_codec("MP3"));
    }

    #[test]
    fn lossless_matcher_accepts_exact_and_rejects_variants() {
        use crate::youtube::models::ArtistRef;
        let mk = |title: &str, artist: &str, dur: Option<i64>| SongItem {
            id: "x".into(),
            title: title.into(),
            artists: vec![ArtistRef { name: artist.into(), id: None }],
            album: None,
            duration: dur,
            thumbnail: String::new(),
            explicit: false,
            music_video_type: None,
            source: None,
        };
        let target = mk("Midnight City (Official Audio)", "M83", Some(243));
        assert!(score_lossless_candidate(&target, &mk("Midnight City", "M83", Some(244))).is_some());
        assert!(score_lossless_candidate(&target, &mk("Midnight City (Remix)", "M83", Some(243))).is_none());
        assert!(score_lossless_candidate(&target, &mk("Midnight City (Live)", "M83", Some(243))).is_none());
        assert!(score_lossless_candidate(&target, &mk("Midnight City", "Other Artist", Some(243))).is_none());
        assert!(score_lossless_candidate(&target, &mk("Midnight City", "M83", Some(280))).is_none());
    }
}
