use crate::integrations::youtube_music::sapisidhash_authorization_for_cookie;
use crate::youtube::cipher::PlayerCipher;
use crate::youtube::client::YouTubeClient;
use crate::youtube::json::Json;
use crate::youtube::models::*;
use crate::youtube::potoken::{BuiltinPoTokenFn, PoTokenMintSpec, BUILTIN_POTOKEN_FAIL_COOLDOWN_SECS};
use crate::youtube::proxy;
use crate::youtube::renderers;
use crate::youtube::search::{self, Candidate, ParsedYouTubeUrl};
use crate::youtube::session::{
    load_persisted_session, parse_potoken_endpoint, parse_retry_after_secs, save_persisted_session,
    CachedPoToken, PersistedYouTubeSession, ProxyConfig, YouTubeLocale, YouTubeNetworkConfig,
    YouTubeSessionAuth, POTOKEN_TTL_SECS, SESSION_STORE_FILE,
};
use base64::Engine;
use regex::Regex;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::RwLock;

// how long the web player's live version and signature timestamp stay good, and how soon a failed lookup is retried
const WEB_CONFIG_TTL: Duration = Duration::from_secs(6 * 3600);
const WEB_CONFIG_RETRY: Duration = Duration::from_secs(120);

static RE_CLIENT_VERSION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#""INNERTUBE_CLIENT_VERSION"\s*:\s*"([^"]+)""#).expect("client version regex")
});
static RE_JS_URL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#""jsUrl"\s*:\s*"([^"]+)""#).expect("js url regex"));
static RE_SIGNATURE_TIMESTAMP: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:signatureTimestamp|sts)\s*:\s*(\d{5})").expect("sts regex"));

// what music.youtube.com itself reports, the client version its player sends and the signature timestamp of the player script
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WebPlayerConfig {
    pub client_version: Option<String>,
    pub signature_timestamp: Option<u64>,
}

struct CachedWebConfig {
    config: WebPlayerConfig,
    cipher: Option<Arc<PlayerCipher>>,
    valid_until: std::time::Instant,
}

// the client version and player script path out of the music page's html
fn parse_web_page(html: &str) -> (Option<String>, Option<String>) {
    let version = RE_CLIENT_VERSION.captures(html).map(|c| c[1].to_string());
    let js = RE_JS_URL.captures(html).map(|c| c[1].replace("\\/", "/"));
    (version, js)
}

fn parse_signature_timestamp(js: &str) -> Option<u64> {
    RE_SIGNATURE_TIMESTAMP
        .captures(js)
        .and_then(|c| c[1].parse().ok())
}

fn url_has_n_param(raw_url: &str) -> bool {
    url::Url::parse(raw_url)
        .ok()
        .is_some_and(|url| url.query_pairs().any(|(key, _)| key == "n"))
}

fn normalize_data_sync_id(raw: &str) -> Option<String> {
    let part = raw.split("||").next()?.trim();
    (!part.is_empty()).then(|| part.to_string())
}

fn append_pot_query_param(raw_url: &str, po_token: &str) -> String {
    let pot = po_token.trim();
    if pot.is_empty() {
        return raw_url.to_string();
    }
    let Ok(mut parsed) = url::Url::parse(raw_url) else {
        return raw_url.to_string();
    };
    if parsed.query_pairs().any(|(k, _)| k == "pot") {
        return raw_url.to_string();
    }
    parsed.query_pairs_mut().append_pair("pot", pot);
    parsed.to_string()
}

struct ClientTryError {
    message: String,
    partial_message: Option<String>,
    partial_hits: usize,
    anon_bot_check_hits: usize,
    auth_bot_check_hits: usize,
}

impl ClientTryError {
    fn has_bot_check(&self) -> bool {
        self.anon_bot_check_hits > 0 || self.auth_bot_check_hits > 0
    }

    fn should_record_anon_bot_cooldown(&self) -> bool {
        self.anon_bot_check_hits > 0 && self.partial_hits == 0
    }

    fn should_record_auth_bot_cooldown(&self) -> bool {
        self.auth_bot_check_hits > 0 && self.partial_hits == 0
    }

    fn should_record_bot_cooldown(&self) -> bool {
        self.has_bot_check() && self.partial_hits == 0
    }

    fn user_facing_error(&self) -> String {
        if self.partial_hits > 0 && self.has_bot_check() {
            self.partial_message
                .clone()
                .unwrap_or_else(|| self.message.clone())
        } else {
            self.message.clone()
        }
    }
}

const BOT_COOLDOWN_SECS: [u64; 3] = [45, 90, 180];
const PARTIAL_STREAM_COOLDOWN_SECS: u64 = 60;
const IP_FLIP_COOLDOWN_SECS: u64 = 300;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum IpFamily {
    Auto,
    V4,
    V6,
}

struct IpFamilyState {
    pinned: IpFamily,
    active: IpFamily,
    last_player_family: Option<IpFamily>,
    flip_cooldown_until: Option<std::time::Instant>,
}

impl Default for IpFamilyState {
    fn default() -> Self {
        Self {
            pinned: IpFamily::Auto,
            active: IpFamily::Auto,
            last_player_family: None,
            flip_cooldown_until: None,
        }
    }
}

#[derive(Clone, Debug)]
struct CachedVideo {
    sd: Option<VideoStreamInfo>,
    hd: Option<VideoStreamInfo>,
    expires_at_unix: i64,
}

#[derive(Default)]
struct BotCooldown {
    until: Option<std::time::Instant>,
    strikes: usize,
}

struct RefreshTarget<'a> {
    failed_client: Option<&'a str>,
    at_byte: u64,
    expected_total: Option<u64>,
    expected_codec: &'a str,
}

#[derive(Clone, Copy)]
struct StreamMatch<'a> {
    expected_total: Option<u64>,
    expected_codec: Option<&'a str>,
}

struct StreamCandidate {
    info: StreamInfo,
    size: Option<u64>,
    init_end: Option<u64>,
    direct_url: Option<String>,
    cipher_param: Option<String>,
}

pub struct InnerTube {
    pub http: Client,
    yt_http: std::sync::RwLock<Client>,
    image_http: std::sync::RwLock<Client>,
    image_http_v4: std::sync::RwLock<Client>,
    stream_http: std::sync::RwLock<Client>,
    stream_http_v4: std::sync::RwLock<Client>,
    stream_http_v6: std::sync::RwLock<Client>,
    // playback's own connections, swapped for new ones when songs keep failing, the way reopening the app would
    playback: std::sync::RwLock<Client>,
    network: std::sync::RwLock<YouTubeNetworkConfig>,
    auth: std::sync::RwLock<YouTubeSessionAuth>,
    locale: std::sync::RwLock<YouTubeLocale>,
    session_store_path: std::sync::RwLock<Option<PathBuf>>,
    preferred_stream_client: std::sync::Mutex<Option<&'static str>>,
    auth_expired: AtomicBool,
    both_ip_families_blocked: AtomicBool,
    ip_family: std::sync::Mutex<IpFamilyState>,
    visitor_data: RwLock<Option<String>>,
    own_visitor_ids: RwLock<HashMap<&'static str, String>>,
    visitor_mint_lock: tokio::sync::Mutex<()>,
    potoken_cache: RwLock<Option<CachedPoToken>>,
    potoken_mint_lock: tokio::sync::Mutex<()>,
    builtin_potoken: std::sync::RwLock<Option<BuiltinPoTokenFn>>,
    builtin_potoken_fail_until: std::sync::Mutex<Option<std::time::Instant>>,
    stream_cache: RwLock<HashMap<String, StreamInfo>>,
    video_cache: RwLock<HashMap<String, CachedVideo>>,
    proxy_port: RwLock<u16>,
    last_http_error: std::sync::Mutex<Option<String>>,
    last_playability: std::sync::Mutex<Option<String>>,
    last_web_config_diag: std::sync::Mutex<Option<String>>,
    web_config: RwLock<Option<CachedWebConfig>>,
    last_retry_after: std::sync::Mutex<Option<u64>>,
    bot_cooldown: std::sync::Mutex<BotCooldown>,
    auth_bot_cooldown: std::sync::Mutex<BotCooldown>,
    partial_stream_cooldowns: std::sync::Mutex<HashMap<String, std::time::Instant>>,
}

impl InnerTube {
    pub fn new() -> Arc<Self> {
        let http = Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(30))
            .pool_max_idle_per_host(4)
            .build()
            .expect("Failed to create HTTP client");
        let yt_http = Self::build_http_client(IpFamily::Auto, None, false, 4)
            .expect("Failed to create YouTube HTTP client");
        let image_http = Self::build_image_http_client(IpFamily::Auto, None)
            .expect("Failed to create image HTTP client");
        let image_http_v4 = Self::build_image_http_client(IpFamily::V4, None)
            .expect("Failed to create IPv4 image HTTP client");
        let stream_http = Self::build_http_client(IpFamily::Auto, None, true, 2)
            .expect("Failed to create stream HTTP client");
        let stream_http_v4 = Self::build_http_client(IpFamily::V4, None, true, 2)
            .expect("Failed to create IPv4 stream HTTP client");
        let stream_http_v6 = Self::build_http_client(IpFamily::V6, None, true, 2)
            .expect("Failed to create IPv6 stream HTTP client");
        let playback = Self::build_http_client(IpFamily::Auto, None, false, 2)
            .expect("Failed to create playback HTTP client");
        Arc::new(Self {
            http,
            yt_http: std::sync::RwLock::new(yt_http),
            image_http: std::sync::RwLock::new(image_http),
            image_http_v4: std::sync::RwLock::new(image_http_v4),
            stream_http: std::sync::RwLock::new(stream_http),
            stream_http_v4: std::sync::RwLock::new(stream_http_v4),
            stream_http_v6: std::sync::RwLock::new(stream_http_v6),
            playback: std::sync::RwLock::new(playback),
            network: std::sync::RwLock::new(YouTubeNetworkConfig::default()),
            auth: std::sync::RwLock::new(YouTubeSessionAuth::default()),
            locale: std::sync::RwLock::new(YouTubeLocale::from_system()),
            session_store_path: std::sync::RwLock::new(None),
            preferred_stream_client: std::sync::Mutex::new(None),
            auth_expired: AtomicBool::new(false),
            both_ip_families_blocked: AtomicBool::new(false),
            ip_family: std::sync::Mutex::new(IpFamilyState::default()),
            visitor_data: RwLock::new(None),
            own_visitor_ids: RwLock::new(HashMap::new()),
            visitor_mint_lock: tokio::sync::Mutex::new(()),
            potoken_cache: RwLock::new(None),
            potoken_mint_lock: tokio::sync::Mutex::new(()),
            builtin_potoken: std::sync::RwLock::new(None),
            builtin_potoken_fail_until: std::sync::Mutex::new(None),
            stream_cache: RwLock::new(HashMap::new()),
            video_cache: RwLock::new(HashMap::new()),
            proxy_port: RwLock::new(0),
            last_http_error: std::sync::Mutex::new(None),
            last_playability: std::sync::Mutex::new(None),
            last_web_config_diag: std::sync::Mutex::new(None),
            web_config: RwLock::new(None),
            last_retry_after: std::sync::Mutex::new(None),
            bot_cooldown: std::sync::Mutex::new(BotCooldown::default()),
            auth_bot_cooldown: std::sync::Mutex::new(BotCooldown::default()),
            partial_stream_cooldowns: std::sync::Mutex::new(HashMap::new()),
        })
    }

    pub fn is_bot_check_error(err: &str) -> bool {
        let lower = err.to_ascii_lowercase();
        lower.contains("not a bot") || lower.contains("checking this isn't a bot")
    }

    pub fn url_bound_ip_family(stream_url: &str) -> Option<IpFamily> {
        let parsed = url::Url::parse(stream_url).ok()?;
        let ip_str = parsed.query_pairs().find_map(|(k, v)| {
            if k == "ip" {
                Some(v.into_owned())
            } else {
                None
            }
        })?;
        match ip_str.parse::<IpAddr>().ok()? {
            IpAddr::V4(_) => Some(IpFamily::V4),
            IpAddr::V6(_) => Some(IpFamily::V6),
        }
    }

    pub fn bot_cooldown_remaining(&self) -> Option<Duration> {
        let guard = self.bot_cooldown.lock().ok()?;
        let until = guard.until?;
        until
            .checked_duration_since(std::time::Instant::now())
            .filter(|d| !d.is_zero())
    }

    pub fn take_last_retry_after(&self) -> Option<u64> {
        self.last_retry_after.lock().ok().and_then(|mut g| g.take())
    }

    pub fn record_bot_check(&self) -> Duration {
        let retry_after = self.take_last_retry_after();
        let mut guard = self.bot_cooldown.lock().unwrap_or_else(|e| e.into_inner());
        let fallback = BOT_COOLDOWN_SECS[guard.strikes.min(BOT_COOLDOWN_SECS.len() - 1)];
        let wait = Duration::from_secs(retry_after.unwrap_or(fallback));
        guard.strikes = guard.strikes.saturating_add(1);
        guard.until = Some(std::time::Instant::now() + wait);
        wait
    }

    fn record_bot_check_error(&self, err: String) -> String {
        let wait = self.record_bot_check().as_secs().max(1);
        if err.to_ascii_lowercase().contains("wait ") {
            err
        } else {
            format!("{err} (Wait {wait}s.)")
        }
    }

    fn auth_bot_cooldown_remaining(&self) -> Option<Duration> {
        let guard = self.auth_bot_cooldown.lock().ok()?;
        let until = guard.until?;
        until
            .checked_duration_since(std::time::Instant::now())
            .filter(|d| !d.is_zero())
    }

    fn record_auth_bot_check(&self) -> Duration {
        let retry_after = self.take_last_retry_after();
        let mut guard = self
            .auth_bot_cooldown
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let fallback = BOT_COOLDOWN_SECS[guard.strikes.min(BOT_COOLDOWN_SECS.len() - 1)];
        let wait = Duration::from_secs(retry_after.unwrap_or(fallback));
        guard.strikes = guard.strikes.saturating_add(1);
        guard.until = Some(std::time::Instant::now() + wait);
        wait
    }

    fn clear_auth_bot_cooldown(&self) {
        if let Ok(mut guard) = self.auth_bot_cooldown.lock() {
            guard.until = None;
            guard.strikes = 0;
        }
    }

    pub fn clear_bot_cooldown(&self) {
        if let Ok(mut guard) = self.bot_cooldown.lock() {
            guard.until = None;
            guard.strikes = 0;
        }
        self.clear_auth_bot_cooldown();
        self.both_ip_families_blocked.store(false, Ordering::Release);
    }

    pub fn both_ip_families_blocked(&self) -> bool {
        self.both_ip_families_blocked.load(Ordering::Acquire)
    }

    pub fn current_ip_family_label(&self) -> &'static str {
        match self.active_ip_family() {
            IpFamily::Auto => "Auto",
            IpFamily::V4 => "V4",
            IpFamily::V6 => "V6",
        }
    }

    pub fn take_last_web_config_diag(&self) -> Option<String> {
        self.last_web_config_diag
            .lock()
            .ok()
            .and_then(|mut g| g.take())
    }

    fn set_web_config_diag(&self, line: String) {
        if let Ok(mut guard) = self.last_web_config_diag.lock() {
            *guard = Some(line);
        }
    }

    fn has_auth_playback(&self) -> bool {
        self.auth
            .read()
            .map(|a| a.use_for_playback && a.has_cookie())
            .unwrap_or(false)
    }

    fn stream_short_circuit_cooldown(&self) -> Option<Duration> {
        if self.has_auth_playback() {
            self.auth_bot_cooldown_remaining()
        } else {
            self.bot_cooldown_remaining()
        }
    }

    fn finalize_try_error(&self, video_id: &str, err: ClientTryError) -> String {
        if err.should_record_auth_bot_cooldown() {
            let wait = self.record_auth_bot_check().as_secs().max(1);
            if err.should_record_anon_bot_cooldown() {
                let _ = self.record_bot_check();
            }
            if err.message.to_ascii_lowercase().contains("wait ") {
                err.message
            } else {
                format!("{} (Wait {wait}s.)", err.message)
            }
        } else if err.should_record_anon_bot_cooldown() {
            self.record_bot_check_error(err.message)
        } else if err.partial_hits > 0 {
            self.record_partial_stream(video_id);
            err.user_facing_error()
        } else {
            err.user_facing_error()
        }
    }

    pub fn partial_stream_cooldown_remaining(&self, video_id: &str) -> Option<Duration> {
        let now = std::time::Instant::now();
        let mut guard = self.partial_stream_cooldowns.lock().ok()?;
        guard.retain(|_, until| *until > now);
        guard
            .get(video_id)
            .and_then(|until| until.checked_duration_since(now))
            .filter(|d| !d.is_zero())
    }

    pub fn record_partial_stream(&self, video_id: &str) -> Duration {
        let now = std::time::Instant::now();
        let wait = Duration::from_secs(PARTIAL_STREAM_COOLDOWN_SECS);
        let mut guard = self
            .partial_stream_cooldowns
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        guard.retain(|_, until| *until > now);
        while guard.len() >= 128 {
            let Some(oldest) = guard
                .iter()
                .min_by_key(|(_, until)| *until)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            guard.remove(&oldest);
        }
        guard.insert(video_id.to_string(), now + wait);
        wait
    }

    pub fn clear_partial_stream_cooldown(&self, video_id: &str) {
        if let Ok(mut guard) = self.partial_stream_cooldowns.lock() {
            guard.remove(video_id);
        }
    }

    pub fn take_last_http_error(&self) -> Option<String> {
        self.last_http_error.lock().ok().and_then(|mut g| g.take())
    }

    // why the last refused /player answer was refused, status and both reason lines, for the log
    pub fn take_last_playability(&self) -> Option<String> {
        self.last_playability.lock().ok().and_then(|mut g| g.take())
    }

    // the web player's live client version and signature timestamp, looked up at most every few hours and never blocking on a failure for long
    pub async fn web_player_config(&self) -> WebPlayerConfig {
        if let Some(cached) = self.web_config.read().await.as_ref() {
            if cached.valid_until > std::time::Instant::now() {
                return cached.config.clone();
            }
        }
        let (config, cipher) = self.fetch_web_player_config().await;
        let complete = config.client_version.is_some()
            && config.signature_timestamp.is_some()
            && cipher.as_ref().is_some_and(|c| c.has_sig() && c.has_n());
        *self.web_config.write().await = Some(CachedWebConfig {
            config: config.clone(),
            cipher,
            valid_until: std::time::Instant::now()
                + if complete {
                    WEB_CONFIG_TTL
                } else {
                    WEB_CONFIG_RETRY
                },
        });
        config
    }

    async fn web_player_cipher(&self) -> Option<Arc<PlayerCipher>> {
        if let Some(cached) = self.web_config.read().await.as_ref() {
            if cached.valid_until > std::time::Instant::now() {
                return cached.cipher.clone();
            }
        }
        let _ = self.web_player_config().await;
        self.web_config
            .read()
            .await
            .as_ref()
            .and_then(|c| c.cipher.clone())
    }

    async fn pick_stream_async(
        &self,
        response: &Json,
        client: &YouTubeClient,
        prefer_high_quality: bool,
        quality: Option<&str>,
        video_id: &str,
        proxy_port: u16,
        match_req: Option<StreamMatch<'_>>,
        po_token: Option<&str>,
    ) -> Result<Option<(StreamInfo, Option<u64>, Option<u64>)>, String> {
        let Some(mut candidate) = self.pick_stream_candidate(
            response,
            client,
            prefer_high_quality,
            quality,
            video_id,
            proxy_port,
            client.send_origin_headers,
            match_req,
        ) else {
            return Ok(None);
        };

        let needs_decipher = client.send_origin_headers
            && (candidate.cipher_param.is_some()
                || candidate.direct_url.as_deref().is_some_and(url_has_n_param));
        if needs_decipher {
            let cipher = self.web_player_cipher().await;
            let diagnostic = cipher
                .as_ref()
                .map_or_else(|| "sig=false n=false".to_string(), |c| c.diagnostic());
            let Some(cipher) = cipher else {
                return Err(format!(
                    "WEB_REMIX cipher decode failed ({diagnostic}): player cipher unavailable"
                ));
            };
            let direct_url = candidate.direct_url.clone();
            let cipher_param = candidate.cipher_param.clone();
            let decode_diagnostic = diagnostic.clone();
            let resolved = tokio::task::spawn_blocking(move || {
                cipher.resolve_format_url(direct_url.as_deref(), cipher_param.as_deref())
            })
            .await
            .map_err(|e| {
                format!("WEB_REMIX cipher decode failed ({decode_diagnostic}): worker failed: {e}")
            })?
            .map_err(|e| format!("WEB_REMIX cipher decode failed ({diagnostic}): {e}"))?;
            candidate.info.url = resolved;
        } else if let Some(url) = candidate.direct_url {
            candidate.info.url = url;
        }

        if client.send_origin_headers {
            if let Some(pot) = po_token {
                candidate.info.url = append_pot_query_param(&candidate.info.url, pot);
            }
        }

        Ok(Some((candidate.info, candidate.size, candidate.init_end)))
    }

    fn append_playability_detail(&self, detail: &str) {
        if let Ok(mut guard) = self.last_playability.lock() {
            match guard.as_mut() {
                Some(prev) => {
                    prev.push_str(" | ");
                    prev.push_str(detail);
                }
                None => *guard = Some(detail.to_string()),
            }
        }
    }

    async fn fetch_web_player_config(&self) -> (WebPlayerConfig, Option<Arc<PlayerCipher>>) {
        let http = self.play_http();
        let auth_cookie = self
            .auth
            .read()
            .ok()
            .filter(|a| a.use_for_playback && a.has_cookie())
            .and_then(|a| a.cookie.clone());
        let get = |url: String, with_cookie: bool| {
            let http = http.clone();
            let cookie = with_cookie.then(|| auth_cookie.clone()).flatten();
            async move {
                let mut req = http
                    .get(url)
                    .header("User-Agent", YouTubeClient::WEB_USER_AGENT)
                    .header("Accept-Language", "en-US,en;q=0.9")
                    .timeout(Duration::from_secs(10));
                if let Some(c) = cookie {
                    req = req.header("Cookie", c);
                }
                req.send()
                    .await
                    .ok()?
                    .error_for_status()
                    .ok()?
                    .text()
                    .await
                    .ok()
            }
        };
        let Some(html) = get("https://music.youtube.com/".to_string(), true).await else {
            self.set_web_config_diag(format!(
                "html fetch failed (ip={}, auth={})",
                self.current_ip_family_label(),
                auth_cookie.is_some()
            ));
            return (WebPlayerConfig::default(), None);
        };
        let (client_version, js_path) = parse_web_page(&html);
        let (signature_timestamp, cipher) = match js_path {
            Some(ref path) => match get(format!("https://music.youtube.com{path}"), false).await {
                Some(js) => {
                    let sts = parse_signature_timestamp(&js);
                    let built = tokio::task::spawn_blocking(move || {
                        Arc::new(PlayerCipher::from_player_js(&js))
                    })
                    .await
                    .ok();
                    let js_short = path.rsplit('/').next().unwrap_or(path.as_str());
                    let (sig_ok, n_ok) = built
                        .as_ref()
                        .map_or((false, false), |c| (c.has_sig(), c.has_n()));
                    let suffix = if sig_ok && n_ok {
                        ""
                    } else {
                        " [INCOMPLETE — base.js parser may need update]"
                    };
                    self.set_web_config_diag(format!(
                        "ver={} sts={} js={js_short} sig={sig_ok} n={n_ok}{suffix}",
                        client_version.as_deref().unwrap_or("none"),
                        sts.map_or_else(|| "none".to_string(), |v| v.to_string()),
                    ));
                    (sts, built)
                }
                None => {
                    self.set_web_config_diag(format!(
                        "ver={} js={path} fetch failed",
                        client_version.as_deref().unwrap_or("none"),
                    ));
                    (None, None)
                }
            },
            None => {
                self.set_web_config_diag(format!(
                    "ver={} js=missing [INCOMPLETE — music.youtube.com HTML parser may need update]",
                    client_version.as_deref().unwrap_or("none"),
                ));
                (None, None)
            }
        };
        (
            WebPlayerConfig {
                client_version,
                signature_timestamp,
            },
            cipher,
        )
    }

    pub fn is_rate_limit_or_block_error(err: &str) -> bool {
        if err.contains("(403)") || err.contains("(429)") {
            return true;
        }
        let lower = err.to_ascii_lowercase();
        lower.contains("too many requests") || Self::is_bot_check_error(err)
    }

    fn build_image_http_client(
        family: IpFamily,
        proxy: Option<&ProxyConfig>,
    ) -> reqwest::Result<Client> {
        let mut builder = Client::builder()
            .connect_timeout(Duration::from_secs(6))
            .timeout(Duration::from_secs(10))
            .pool_max_idle_per_host(12);
        let parsed_proxy = proxy.and_then(|p| p.to_reqwest_proxy().ok().flatten());
        if let Some(p) = parsed_proxy {
            builder = builder.proxy(p);
        } else {
            match family {
                IpFamily::Auto => {}
                IpFamily::V4 => builder = builder.local_address(IpAddr::V4(Ipv4Addr::UNSPECIFIED)),
                IpFamily::V6 => builder = builder.local_address(IpAddr::V6(Ipv6Addr::UNSPECIFIED)),
            }
        }
        builder.build()
    }

    fn build_http_client(
        family: IpFamily,
        proxy: Option<&ProxyConfig>,
        read_timeout_only: bool,
        pool_idle: usize,
    ) -> reqwest::Result<Client> {
        let mut builder = Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .pool_max_idle_per_host(pool_idle);
        if read_timeout_only {
            builder = builder.read_timeout(Duration::from_secs(30));
        } else {
            builder = builder.timeout(Duration::from_secs(30));
        }
        let parsed_proxy = proxy.and_then(|p| p.to_reqwest_proxy().ok().flatten());
        if let Some(p) = parsed_proxy {
            builder = builder.proxy(p);
        } else {
            // Only pin local address when connecting directly so loopback proxies still work cleanly
            match family {
                IpFamily::Auto => {}
                IpFamily::V4 => builder = builder.local_address(IpAddr::V4(Ipv4Addr::UNSPECIFIED)),
                IpFamily::V6 => builder = builder.local_address(IpAddr::V6(Ipv6Addr::UNSPECIFIED)),
            }
        }
        builder.build()
    }

    fn current_proxy_config(&self) -> Option<ProxyConfig> {
        self.network
            .read()
            .ok()
            .and_then(|n| n.effective_proxy().cloned())
    }

    fn active_ip_family(&self) -> IpFamily {
        self.ip_family
            .lock()
            .map(|g| {
                if g.pinned != IpFamily::Auto {
                    g.pinned
                } else {
                    g.active
                }
            })
            .unwrap_or(IpFamily::Auto)
    }

    fn rebuild_all_yt_clients(&self, family: IpFamily, proxy: Option<&ProxyConfig>) {
        if let Ok(fresh_yt) = Self::build_http_client(family, proxy, false, 4) {
            if let Ok(mut client) = self.yt_http.write() {
                *client = fresh_yt;
            }
        }
        if let Ok(fresh_img) = Self::build_image_http_client(family, proxy) {
            if let Ok(mut client) = self.image_http.write() {
                *client = fresh_img;
            }
        }
        if let Ok(fresh_img_v4) = Self::build_image_http_client(IpFamily::V4, proxy) {
            if let Ok(mut client) = self.image_http_v4.write() {
                *client = fresh_img_v4;
            }
        }
        if let Ok(fresh) = Self::build_http_client(family, proxy, false, 2) {
            if let Ok(mut client) = self.playback.write() {
                *client = fresh;
            }
        }
        if let Ok(fresh_stream) = Self::build_http_client(family, proxy, true, 2) {
            if let Ok(mut client) = self.stream_http.write() {
                *client = fresh_stream;
            }
        }
        if let Ok(fresh_v4) = Self::build_http_client(IpFamily::V4, proxy, true, 2) {
            if let Ok(mut client) = self.stream_http_v4.write() {
                *client = fresh_v4;
            }
        }
        if let Ok(fresh_v6) = Self::build_http_client(IpFamily::V6, proxy, true, 2) {
            if let Ok(mut client) = self.stream_http_v6.write() {
                *client = fresh_v6;
            }
        }
    }

    fn rebuild_playback_clients(&self, family: IpFamily) {
        let proxy = self.current_proxy_config();
        if let Ok(fresh) = Self::build_http_client(family, proxy.as_ref(), false, 2) {
            if let Ok(mut client) = self.playback.write() {
                *client = fresh;
            }
        }
        if let Ok(fresh_stream) = Self::build_http_client(family, proxy.as_ref(), true, 2) {
            if let Ok(mut client) = self.stream_http.write() {
                *client = fresh_stream;
            }
        }
        if let Ok(fresh_v4) = Self::build_http_client(IpFamily::V4, proxy.as_ref(), true, 2) {
            if let Ok(mut client) = self.stream_http_v4.write() {
                *client = fresh_v4;
            }
        }
        if let Ok(fresh_v6) = Self::build_http_client(IpFamily::V6, proxy.as_ref(), true, 2) {
            if let Ok(mut client) = self.stream_http_v6.write() {
                *client = fresh_v6;
            }
        }
    }

    fn next_alternate_family(&self) -> Option<IpFamily> {
        let now = std::time::Instant::now();
        let guard = self.ip_family.lock().ok()?;
        if guard.pinned != IpFamily::Auto || self.current_proxy_config().is_some() {
            return None;
        }
        if guard.flip_cooldown_until.is_some_and(|until| until > now) {
            return None;
        }
        let current = guard.last_player_family.or(match guard.active {
            IpFamily::V4 => Some(IpFamily::V4),
            IpFamily::V6 => Some(IpFamily::V6),
            IpFamily::Auto => None,
        })?;
        Some(match current {
            IpFamily::V6 => IpFamily::V4,
            IpFamily::V4 => IpFamily::V6,
            IpFamily::Auto => return None,
        })
    }

    async fn switch_ip_family(&self, family: IpFamily) {
        if let Ok(mut guard) = self.ip_family.lock() {
            guard.active = family;
            guard.last_player_family = None;
        }
        let proxy = self.current_proxy_config();
        self.rebuild_all_yt_clients(family, proxy.as_ref());
        self.reset_visitor_data().await;
        self.own_visitor_ids.write().await.clear();
        self.stream_cache.write().await.clear();
        self.persist_visitor_state().await;
    }

    pub fn yt_http(&self) -> Client {
        match self.yt_http.read() {
            Ok(client) => client.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    pub fn image_http(&self) -> Client {
        match self.image_http.read() {
            Ok(client) => client.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    // IPv4 fallback client for cover images on Auto dual-stack networks where IPv6 stalls or drops
    pub fn image_http_v4(&self) -> Option<Client> {
        if self.active_ip_family() != IpFamily::Auto || self.current_proxy_config().is_some() {
            return None;
        }
        Some(match self.image_http_v4.read() {
            Ok(client) => client.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        })
    }

    // what playback asks youtube through right now, a clone is only a handle to the shared connections
    pub fn play_http(&self) -> Client {
        match self.playback.read() {
            Ok(client) => client.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    pub fn stream_http(&self) -> Client {
        match self.stream_http.read() {
            Ok(client) => client.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    // pins chunk downloads to the IP family signed into the CDN URL so concurrent prefetches cannot break an in-flight stream
    pub fn stream_http_for_url(&self, url: &str) -> Client {
        if self.current_proxy_config().is_none() {
            match Self::url_bound_ip_family(url) {
                Some(IpFamily::V4) => {
                    return match self.stream_http_v4.read() {
                        Ok(client) => client.clone(),
                        Err(poisoned) => poisoned.into_inner().clone(),
                    };
                }
                Some(IpFamily::V6) => {
                    return match self.stream_http_v6.read() {
                        Ok(client) => client.clone(),
                        Err(poisoned) => poisoned.into_inner().clone(),
                    };
                }
                Some(IpFamily::Auto) | None => {}
            }
        }
        self.stream_http()
    }

    pub async fn attach_session_store(&self, data_dir: &Path) {
        let path = data_dir.join(SESSION_STORE_FILE);
        let now_unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        if let Some(saved) = load_persisted_session(&path, now_unix) {
            if let Some(vd) = saved.visitor_data {
                *self.visitor_data.write().await = Some(vd);
            }
            let mut own = self.own_visitor_ids.write().await;
            for (k, v) in saved.own_visitor_ids {
                if let Some(static_name) = match k.as_str() {
                    "VISIONOS" => Some(YouTubeClient::VISION_OS.name),
                    "ANDROID_VR" => Some(YouTubeClient::ANDROID_VR.name),
                    "IOS" => Some(YouTubeClient::IPAD_OS.name),
                    "WEB_REMIX" => Some(YouTubeClient::WEB_REMIX.name),
                    "WEB" => Some(YouTubeClient::WEB.name),
                    _ => None,
                } {
                    own.insert(static_name, v);
                }
            }
        }
        if let Ok(mut guard) = self.session_store_path.write() {
            *guard = Some(path);
        }
    }

    async fn persist_visitor_state(&self) {
        let path = self.session_store_path.read().ok().and_then(|g| g.clone());
        let Some(path) = path else { return };
        let visitor_data = self.visitor_data.read().await.clone();
        let own_visitor_ids: HashMap<String, String> = self
            .own_visitor_ids
            .read()
            .await
            .iter()
            .map(|(k, v)| ((*k).to_string(), v.clone()))
            .collect();
        let updated_at_unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        let session = PersistedYouTubeSession {
            visitor_data,
            own_visitor_ids,
            updated_at_unix,
        };
        let _ = save_persisted_session(&path, &session);
    }

    pub async fn set_session_auth(&self, auth: YouTubeSessionAuth) {
        let changed = {
            let mut guard = self.auth.write().unwrap_or_else(|e| e.into_inner());
            if *guard == auth {
                false
            } else {
                *guard = auth;
                true
            }
        };
        if changed {
            self.auth_expired.store(false, Ordering::Release);
            self.clear_bot_cooldown();
            if let Ok(mut guard) = self.builtin_potoken_fail_until.lock() {
                *guard = None;
            }
            self.stream_cache.write().await.clear();
            self.video_cache.write().await.clear();
            *self.web_config.write().await = None;
        }
    }

    pub fn take_auth_expired(&self) -> bool {
        self.auth_expired.swap(false, Ordering::AcqRel)
    }

    pub fn current_locale(&self) -> YouTubeLocale {
        self.locale
            .read()
            .map(|g| g.clone())
            .unwrap_or_else(|_| YouTubeLocale::default_us())
    }

    pub fn set_locale(&self, locale: YouTubeLocale) {
        if let Ok(mut guard) = self.locale.write() {
            *guard = locale;
        }
    }

    pub async fn apply_network_config(&self, cfg: YouTubeNetworkConfig) -> Result<(), String> {
        if let Some(p) = cfg.effective_proxy() {
            let _ = p.to_reqwest_proxy()?;
        }
        if let Some(url) = cfg.effective_potoken_url() {
            let _ = parse_potoken_endpoint(url)?;
        }
        let (changed, proxy_changed, pot_changed) = {
            let mut guard = self.network.write().unwrap_or_else(|e| e.into_inner());
            if *guard == cfg {
                (false, false, false)
            } else {
                let p_changed = guard.effective_proxy() != cfg.effective_proxy();
                let pot_chg = guard.effective_potoken_url() != cfg.effective_potoken_url();
                *guard = cfg.clone();
                (true, p_changed, pot_chg)
            }
        };
        if !changed {
            return Ok(());
        }
        if pot_changed {
            *self.potoken_cache.write().await = None;
        }
        if let Ok(mut guard) = self.builtin_potoken_fail_until.lock() {
            *guard = None;
        }
        if let Ok(mut ip) = self.ip_family.lock() {
            ip.pinned = cfg.ip_family;
            ip.active = cfg.ip_family;
            ip.last_player_family = None;
            ip.flip_cooldown_until = None;
        }
        self.clear_bot_cooldown();
        if let Ok(mut guard) = self.partial_stream_cooldowns.lock() {
            guard.clear();
        }
        self.rebuild_all_yt_clients(cfg.ip_family, cfg.effective_proxy());
        self.stream_cache.write().await.clear();
        self.video_cache.write().await.clear();
        // Rotate guest visitor ids when changing exit proxy so sessions are never mixed across IPs
        let has_cookie = self.auth.read().map(|a| a.has_cookie()).unwrap_or(false);
        if proxy_changed && !has_cookie {
            self.reset_visitor_data().await;
            self.own_visitor_ids.write().await.clear();
            self.persist_visitor_state().await;
        }
        Ok(())
    }

    pub fn set_builtin_potoken_provider(&self, provider: BuiltinPoTokenFn) {
        if let Ok(mut guard) = self.builtin_potoken.write() {
            *guard = Some(provider);
        }
    }

    pub fn has_builtin_potoken(&self) -> bool {
        self.builtin_potoken
            .read()
            .map(|g| g.is_some())
            .unwrap_or(false)
    }

    fn effective_potoken_ip_family(&self) -> IpFamily {
        let active = self.active_ip_family();
        if active != IpFamily::Auto {
            return active;
        }
        self.ip_family
            .lock()
            .ok()
            .and_then(|g| g.last_player_family)
            .unwrap_or(IpFamily::Auto)
    }

    pub async fn test_builtin_potoken(&self) -> Result<u64, String> {
        let provider = self
            .builtin_potoken
            .read()
            .ok()
            .and_then(|g| g.clone())
            .ok_or_else(|| "Built-in PoToken is not available on this platform.".to_string())?;
        let auth = self.auth.read().map(|a| a.clone()).unwrap_or_default();
        let binding = if auth.use_for_playback && auth.has_cookie() {
            auth.data_sync_id
                .as_deref()
                .and_then(normalize_data_sync_id)
                .or_else(|| auth.visitor_data.clone().filter(|s| !s.is_empty()))
        } else {
            None
        };
        let effective_binding = match binding {
            Some(b) => b,
            None => self
                .ensure_visitor_data()
                .await
                .unwrap_or_else(|| "natki-test-binding".to_string()),
        };
        let spec = PoTokenMintSpec {
            content_binding: effective_binding.clone(),
            ip_family: self.effective_potoken_ip_family(),
            proxy: self.current_proxy_config(),
        };
        let started = std::time::Instant::now();
        let minted = provider(spec).await?;
        let po_token = minted.po_token.trim().to_string();
        if po_token.is_empty() {
            return Err("Built-in PoToken returned an empty token.".to_string());
        }
        let now_unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        if let Ok(mut guard) = self.builtin_potoken_fail_until.lock() {
            *guard = None;
        }
        *self.potoken_cache.write().await = Some(CachedPoToken {
            po_token,
            visitor_data: None,
            content_binding: Some(effective_binding),
            expires_at_unix: now_unix + minted.ttl_secs.clamp(300, 3600).saturating_sub(60),
        });
        Ok(started.elapsed().as_millis() as u64)
    }

    pub async fn warm_builtin_potoken(&self) {
        let has_external = self
            .network
            .read()
            .map(|n| n.effective_potoken_url().is_some())
            .unwrap_or(false);
        if has_external || !self.has_builtin_potoken() {
            return;
        }
        let auth = self.auth.read().map(|a| a.clone()).unwrap_or_default();
        if !(auth.use_for_playback && auth.has_cookie()) {
            return;
        }
        let binding = auth
            .data_sync_id
            .as_deref()
            .and_then(normalize_data_sync_id)
            .or_else(|| auth.visitor_data.clone().filter(|s| !s.is_empty()));
        let effective = match binding {
            Some(b) => Some(b),
            None => self.ensure_visitor_data().await,
        };
        let _ = self.fetch_potoken(effective.as_deref()).await;
    }

    async fn fetch_potoken(&self, content_binding: Option<&str>) -> Option<(String, Option<String>)> {
        let binding = content_binding.map(str::trim).filter(|s| !s.is_empty());
        let now_unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        if let Some(cached) = self.potoken_cache.read().await.as_ref() {
            if cached.content_binding.as_deref() == binding && now_unix < cached.expires_at_unix {
                return Some((cached.po_token.clone(), cached.visitor_data.clone()));
            }
        }

        // Deduplicate concurrent mints so simultaneous requests share one freshly minted token
        let _mint_guard = self.potoken_mint_lock.lock().await;
        let now_unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        if let Some(cached) = self.potoken_cache.read().await.as_ref() {
            if cached.content_binding.as_deref() == binding && now_unix < cached.expires_at_unix {
                return Some((cached.po_token.clone(), cached.visitor_data.clone()));
            }
        }

        // Path A: External PoToken server URL configured by the user
        let external_endpoint = self.network.read().ok().and_then(|n| {
            n.effective_potoken_url()
                .and_then(|u| parse_potoken_endpoint(u).ok())
        });
        if let Some(endpoint) = external_endpoint {
            // Request a session-scoped token bound to data_sync_id when signed in
            let body = match binding {
                Some(b) => json!({ "content_binding": b }),
                None => json!({}),
            };
            // Talk directly to the local PoToken endpoint rather than routing loopback traffic through an external proxy
            let resp = self
                .http
                .post(&endpoint)
                .timeout(Duration::from_secs(6))
                .json(&body)
                .send()
                .await
                .ok()?;
            if !resp.status().is_success() {
                return None;
            }
            let payload: Value = resp.json().await.ok()?;
            let po_token = payload
                .get("poToken")
                .or_else(|| payload.get("po_token"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())?
                .to_string();
            let visitor_data = payload
                .get("visitorData")
                .or_else(|| payload.get("visitor_data"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            *self.potoken_cache.write().await = Some(CachedPoToken {
                po_token: po_token.clone(),
                visitor_data: visitor_data.clone(),
                content_binding: binding.map(str::to_string),
                expires_at_unix: now_unix + POTOKEN_TTL_SECS,
            });
            return Some((po_token, visitor_data));
        }

        // Path B: Built-in BotGuard WebView PoToken provider
        let provider = self.builtin_potoken.read().ok().and_then(|g| g.clone())?;
        if self
            .builtin_potoken_fail_until
            .lock()
            .ok()
            .and_then(|g| *g)
            .is_some_and(|until| until > std::time::Instant::now())
        {
            return None;
        }
        let effective_binding = match binding {
            Some(b) => b.to_string(),
            None => self.ensure_visitor_data().await?,
        };
        let spec = PoTokenMintSpec {
            content_binding: effective_binding,
            ip_family: self.effective_potoken_ip_family(),
            proxy: self.current_proxy_config(),
        };
        match provider(spec).await {
            Ok(res) if !res.po_token.trim().is_empty() => {
                let po_token = res.po_token.trim().to_string();
                if let Ok(mut guard) = self.builtin_potoken_fail_until.lock() {
                    *guard = None;
                }
                let ttl = res.ttl_secs.clamp(300, 3600).saturating_sub(60);
                *self.potoken_cache.write().await = Some(CachedPoToken {
                    po_token: po_token.clone(),
                    visitor_data: None,
                    content_binding: binding.map(str::to_string),
                    expires_at_unix: now_unix + ttl,
                });
                Some((po_token, None))
            }
            _ => {
                if let Ok(mut guard) = self.builtin_potoken_fail_until.lock() {
                    *guard = Some(
                        std::time::Instant::now()
                            + Duration::from_secs(BUILTIN_POTOKEN_FAIL_COOLDOWN_SECS),
                    );
                }
                None
            }
        }
    }

    pub async fn test_potoken_provider(raw_url: &str) -> Result<u64, String> {
        let endpoint = parse_potoken_endpoint(raw_url)?;
        let client = Client::builder()
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(8))
            .build()
            .map_err(|e| format!("Invalid client configuration: {e}"))?;
        let started = std::time::Instant::now();
        let resp = client
            .post(&endpoint)
            .json(&json!({}))
            .send()
            .await
            .map_err(|e| format!("PoToken server unreachable: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!(
                "PoToken server returned HTTP {}.",
                resp.status().as_u16()
            ));
        }
        let payload: Value = resp
            .json()
            .await
            .map_err(|_| "PoToken response was not valid JSON.".to_string())?;
        let has_token = payload
            .get("poToken")
            .or_else(|| payload.get("po_token"))
            .and_then(Value::as_str)
            .is_some_and(|s| !s.trim().is_empty());
        if !has_token {
            return Err("Response did not include a poToken field.".to_string());
        }
        Ok(started.elapsed().as_millis() as u64)
    }

    pub async fn test_proxy(cfg: &ProxyConfig) -> Result<u64, String> {
        let proxy = cfg
            .to_reqwest_proxy()?
            .ok_or_else(|| "Enter a proxy host:port first.".to_string())?;
        let client = Client::builder()
            .proxy(proxy)
            .connect_timeout(Duration::from_secs(8))
            .timeout(Duration::from_secs(10))
            .build()
            .map_err(|e| format!("Invalid proxy configuration: {e}"))?;
        let started = std::time::Instant::now();
        let resp = client
            .get("https://connectivitycheck.gstatic.com/generate_204")
            .send()
            .await
            .map_err(|e| format!("Proxy unreachable: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("Proxy returned HTTP {}.", resp.status().as_u16()));
        }
        Ok(started.elapsed().as_millis() as u64)
    }

    // what reopening the app gives playback, new connections, a new visitor id and no remembered song links
    pub async fn recover(&self) {
        let proxy = self.current_proxy_config();
        self.rebuild_all_yt_clients(self.active_ip_family(), proxy.as_ref());
        self.reset_visitor_data().await;
        self.own_visitor_ids.write().await.clear();
        self.stream_cache.write().await.clear();
        self.video_cache.write().await.clear();
        if let Ok(mut pref) = self.preferred_stream_client.lock() {
            *pref = None;
        }
        if let Ok(mut guard) = self.partial_stream_cooldowns.lock() {
            guard.clear();
        }
        self.persist_visitor_state().await;
    }

    pub async fn reset_session(&self) {
        *self.potoken_cache.write().await = None;
        if let Ok(mut guard) = self.builtin_potoken_fail_until.lock() {
            *guard = None;
        }
        self.recover().await;
        self.clear_bot_cooldown();
        if let Some(path) = self.session_store_path.read().ok().and_then(|g| g.clone()) {
            let _ = std::fs::remove_file(path);
        }
    }

    pub async fn set_proxy_port(&self, port: u16) {
        *self.proxy_port.write().await = port;
    }

    pub async fn get_proxy_port(&self) -> u16 {
        *self.proxy_port.read().await
    }

    pub async fn ensure_visitor_data(&self) -> Option<String> {
        if let Some(existing) = self.visitor_data.read().await.clone() {
            return Some(existing);
        }
        let fetched = self.fetch_visitor_data().await;
        if let Some(ref val) = fetched {
            *self.visitor_data.write().await = Some(val.clone());
            self.persist_visitor_state().await;
        }
        fetched
    }

    pub async fn reset_visitor_data(&self) {
        *self.visitor_data.write().await = None;
    }

    async fn fetch_visitor_data(&self) -> Option<String> {
        let resp = self
            .play_http()
            .get("https://music.youtube.com/sw.js_data")
            .header("User-Agent", YouTubeClient::WEB_USER_AGENT)
            .send()
            .await
            .ok()?;
        let text = resp.text().await.ok()?;
        if text.len() <= 5 {
            return None;
        }
        let json = Json::from_str(&text[5..]).ok()?;
        json.at(0)
            .at(2)
            .array()
            .into_iter()
            .filter_map(|v| v.string())
            .find(|s| s.starts_with("Cgt") || s.starts_with("Cgs"))
    }

    async fn visitor_for(&self, client: &YouTubeClient) -> Option<String> {
        if !client.own_visitor_id {
            return self.ensure_visitor_data().await;
        }
        if let Some(existing) = self.own_visitor_ids.read().await.get(client.name).cloned() {
            return Some(existing);
        }
        let _guard = self.visitor_mint_lock.lock().await;
        if let Some(existing) = self.own_visitor_ids.read().await.get(client.name).cloned() {
            return Some(existing);
        }
        let body = json!({ "context": client.context(None) });
        let answer = self
            .post_inner(&self.play_http(), "visitor_id", client, body, &[], None)
            .await
            .ok()?;
        let visitor = answer.get("responseContext").get("visitorData").string()?;
        self.own_visitor_ids
            .write()
            .await
            .insert(client.name, visitor.clone());
        self.persist_visitor_state().await;
        Some(visitor)
    }

    async fn reset_visitor_for(&self, client: &YouTubeClient) {
        if client.own_visitor_id {
            self.own_visitor_ids.write().await.remove(client.name);
        } else {
            self.reset_visitor_data().await;
        }
    }

    fn should_attach_auth(
        client: &YouTubeClient,
        endpoint: &str,
        auth: &YouTubeSessionAuth,
    ) -> bool {
        // Never attach browser cookies to native mobile/VR clients
        if !client.send_origin_headers || !auth.has_cookie() {
            return false;
        }
        match endpoint {
            "player" => auth.use_for_playback,
            "visitor_id" => false,
            _ => auth.use_for_browse,
        }
    }

    pub async fn post(
        &self,
        endpoint: &str,
        client: &YouTubeClient,
        body: Value,
        query: &[(&str, &str)],
    ) -> Result<Json, String> {
        self.post_with(&self.yt_http(), endpoint, client, body, query)
            .await
    }

    // the same ask over a chosen set of connections, so playback can use its own
    async fn post_with(
        &self,
        http: &Client,
        endpoint: &str,
        client: &YouTubeClient,
        body: Value,
        query: &[(&str, &str)],
    ) -> Result<Json, String> {
        let visitor = self.visitor_for(client).await;
        let auth = self.auth.read().map(|a| a.clone()).unwrap_or_default();
        let use_auth = Self::should_attach_auth(client, endpoint, &auth);
        match self
            .post_inner_with_auth(
                http,
                endpoint,
                client,
                body.clone(),
                query,
                visitor.as_deref(),
                use_auth.then_some(&auth),
            )
            .await
        {
            Err(err) if use_auth && err == "YouTube answered with an error (401)." => {
                self.auth_expired.store(true, Ordering::Release);
                self.post_inner_with_auth(
                    http,
                    endpoint,
                    client,
                    body,
                    query,
                    visitor.as_deref(),
                    None,
                )
                .await
            }
            other => other,
        }
    }

    async fn post_inner(
        &self,
        http: &Client,
        endpoint: &str,
        client: &YouTubeClient,
        body: Value,
        query: &[(&str, &str)],
        visitor: Option<&str>,
    ) -> Result<Json, String> {
        self.post_inner_with_auth(http, endpoint, client, body, query, visitor, None)
            .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn post_inner_with_auth(
        &self,
        http: &Client,
        endpoint: &str,
        client: &YouTubeClient,
        mut body: Value,
        query: &[(&str, &str)],
        visitor: Option<&str>,
        auth: Option<&YouTubeSessionAuth>,
    ) -> Result<Json, String> {
        let mut url = format!(
            "{}/youtubei/v1/{}?prettyPrint=false",
            client.api_origin, endpoint
        );
        for (k, v) in query {
            let encoded_v: String = url::form_urlencoded::byte_serialize(v.as_bytes()).collect();
            url.push_str(&format!("&{}={}", k, encoded_v));
        }

        let locale = self.current_locale();
        // a stale web client version is refused, so the player asks with the one music.youtube.com itself reports once it's known
        let live_version = if endpoint == "player" && client.name == YouTubeClient::WEB_REMIX.name {
            self.web_config
                .read()
                .await
                .as_ref()
                .and_then(|c| c.config.client_version.clone())
        } else {
            None
        };
        let client_version = live_version.as_deref().unwrap_or(client.version);
        let effective_visitor = auth
            .and_then(|a| a.visitor_data.as_deref())
            .filter(|s| !s.is_empty())
            .or(visitor);

        if let Some(obj) = body.as_object_mut() {
            obj.insert(
                "context".to_string(),
                client.context_with_locale(effective_visitor, &locale),
            );
            if let Some(v) = live_version.as_deref() {
                obj["context"]["client"]["clientVersion"] = json!(v);
            }
        }

        let accept_lang = if locale.hl.eq_ignore_ascii_case("en") {
            "en-US,en;q=0.9".to_string()
        } else {
            format!("{}-{}, {};q=0.9, en;q=0.7", locale.hl, locale.gl, locale.hl)
        };

        let mut req = http
            .post(&url)
            .header("Content-Type", "application/json")
            .header("User-Agent", client.user_agent)
            .header("Accept-Language", accept_lang)
            .header("X-Goog-Api-Format-Version", client.api_format_version)
            .header("X-YouTube-Client-Name", client.id)
            .header("X-YouTube-Client-Version", client_version);

        if client.send_origin_headers {
            req = req
                .header("Origin", client.api_origin)
                .header("X-Origin", client.api_origin)
                .header("Referer", format!("{}/", client.api_origin));
        }

        if let Some(v) = effective_visitor {
            req = req.header("X-Goog-Visitor-Id", v);
        }

        if let Some(a) = auth {
            if let Some(cookie) = a.cookie.as_deref() {
                let now_secs = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs();
                if let Some(auth_header) =
                    sapisidhash_authorization_for_cookie(cookie, now_secs, client.api_origin)
                {
                    req = req
                        .header("Cookie", cookie)
                        .header("Authorization", auth_header)
                        .header("X-Goog-AuthUser", a.auth_user.as_str());
                    if let Some(pid) = a.page_id.as_deref().filter(|s| !s.is_empty()) {
                        req = req.header("X-Goog-PageId", pid);
                    }
                }
            }
        }

        let resp = req
            .json(&body)
            .send()
            .await
            .map_err(|e| format!("Network error: {}", e))?;

        if endpoint == "player" {
            if let Some(addr) = resp.remote_addr() {
                if let Ok(mut guard) = self.ip_family.lock() {
                    guard.last_player_family = Some(if addr.is_ipv6() {
                        IpFamily::V6
                    } else {
                        IpFamily::V4
                    });
                }
            }
        }

        let status = resp.status();
        if !status.is_success() {
            let retry_after = resp
                .headers()
                .get(reqwest::header::RETRY_AFTER)
                .and_then(|v| v.to_str().ok())
                .map(str::to_string);
            let parsed_wait = retry_after.as_deref().and_then(parse_retry_after_secs);
            if matches!(status.as_u16(), 429 | 503) {
                if let Some(secs) = parsed_wait {
                    if let Ok(mut guard) = self.last_retry_after.lock() {
                        *guard = Some(secs);
                    }
                }
            }
            let body = resp.bytes().await.unwrap_or_default();
            let detail = format_http_error_detail(
                endpoint,
                client.name,
                status.as_u16(),
                retry_after.as_deref(),
                &body,
            );
            if let Ok(mut guard) = self.last_http_error.lock() {
                *guard = Some(detail);
            }
            if status.as_u16() == 429 {
                if let Some(secs) = parsed_wait {
                    return Err(format!(
                        "YouTube answered with an error (429). Wait {secs}s."
                    ));
                }
            }
            return Err(format!(
                "YouTube answered with an error ({}).",
                status.as_u16()
            ));
        }

        let bytes = resp.bytes().await.map_err(|e| e.to_string())?;
        Json::from_slice(&bytes)
    }

    pub async fn home(&self, params: Option<&str>) -> Result<HomePage, String> {
        self.ensure_visitor_data().await;
        let mut body = json!({ "browseId": "FEmusic_home" });
        if let Some(p) = params {
            body["params"] = json!(p);
        }
        let response = self
            .post("browse", &YouTubeClient::WEB_REMIX, body, &[])
            .await?;
        let section_list = response
            .get("contents")
            .get("singleColumnBrowseResultsRenderer")
            .get("tabs")
            .at(0)
            .get("tabRenderer")
            .get("content")
            .get("sectionListRenderer");

        let chips = section_list
            .get("header")
            .get("chipCloudRenderer")
            .get("chips")
            .array()
            .into_iter()
            .filter_map(|chip| {
                let renderer = chip.get("chipCloudChipRenderer");
                let title = renderer.get("text").text()?;
                Some(HomeChip {
                    title,
                    params: renderer
                        .get("navigationEndpoint")
                        .get("browseEndpoint")
                        .get("params")
                        .string(),
                })
            })
            .collect();

        let sections = section_list
            .get("contents")
            .array()
            .iter()
            .filter_map(renderers::section)
            .collect();

        Ok(HomePage {
            chips,
            sections,
            continuation: section_list.continuation(),
        })
    }

    pub async fn home_continuation(&self, token: &str) -> Result<HomePage, String> {
        let response = self
            .post(
                "browse",
                &YouTubeClient::WEB_REMIX,
                json!({}),
                &[("continuation", token), ("ctoken", token)],
            )
            .await?;
        let list = response
            .get("continuationContents")
            .get("sectionListContinuation");
        let sections = list
            .get("contents")
            .array()
            .iter()
            .filter_map(renderers::section)
            .collect();
        Ok(HomePage {
            chips: Vec::new(),
            sections,
            continuation: list.continuation(),
        })
    }

    pub async fn search_suggestions(&self, input: &str) -> Result<SearchSuggestions, String> {
        self.ensure_visitor_data().await;
        if let Some(parsed) = search::parse_youtube_url(input) {
            let items = self.resolve_url(&parsed).await.into_iter().collect();
            return Ok(SearchSuggestions {
                queries: Vec::new(),
                items,
            });
        }
        let response = self
            .post(
                "music/get_search_suggestions",
                &YouTubeClient::WEB_REMIX,
                json!({ "input": input }),
                &[],
            )
            .await?;
        let groups: Vec<&Json> = response
            .get("contents")
            .array()
            .iter()
            .map(|g| g.get("searchSuggestionsSectionRenderer").get("contents"))
            .collect();
        let mut seen_q: HashSet<String> = HashSet::new();
        let queries: Vec<String> = groups
            .iter()
            .flat_map(|g| g.children("searchSuggestionRenderer"))
            .filter_map(|r| r.get("suggestion").text())
            .filter(|q| !q.trim().is_empty() && seen_q.insert(q.to_lowercase()))
            .collect();
        let raw_items: Vec<YTItem> = groups
            .iter()
            .flat_map(|g| g.children("musicResponsiveListItemRenderer"))
            .filter_map(|r| renderers::list_item(&r, None))
            .collect();
        Ok(SearchSuggestions {
            queries,
            items: search::dedup_items(raw_items),
        })
    }

    // fetches one song or video by id from the youtube music queue panel
    async fn video_item(&self, id: &str) -> Option<SongItem> {
        let response = self
            .post(
                "next",
                &YouTubeClient::WEB_REMIX,
                json!({ "videoId": id }),
                &[],
            )
            .await
            .ok()?;
        let contents = response
            .get("contents")
            .get("singleColumnMusicWatchNextResultsRenderer")
            .get("tabbedRenderer")
            .get("watchNextTabbedResultsRenderer")
            .get("tabs")
            .at(0)
            .get("tabRenderer")
            .get("content")
            .get("musicQueueRenderer")
            .get("content")
            .get("playlistPanelRenderer")
            .get("contents");
        let mut first = None;
        for content in contents.array() {
            let renderer = if content.get("playlistPanelVideoRenderer").exists() {
                content.get("playlistPanelVideoRenderer")
            } else {
                content
                    .get("playlistPanelVideoWrapperRenderer")
                    .get("primaryRenderer")
                    .get("playlistPanelVideoRenderer")
            };
            if let Some(song) = renderers::queue_item(&renderer) {
                if song.id == id {
                    return Some(song);
                }
                if first.is_none() {
                    first = Some(song);
                }
            }
        }
        first
    }

    // turns a pasted youtube or youtube music url directly into the matching song, album, artist or playlist
    pub async fn resolve_url(&self, parsed: &ParsedYouTubeUrl) -> Option<YTItem> {
        match parsed {
            ParsedYouTubeUrl::Video(id) => self.video_item(id).await.map(YTItem::Song),
            ParsedYouTubeUrl::Artist(id) => {
                self.artist(id).await.ok().map(|p| YTItem::Artist(p.artist))
            }
            ParsedYouTubeUrl::Album(id) => {
                self.album(id).await.ok().map(|p| YTItem::Album(p.album))
            }
            ParsedYouTubeUrl::Playlist(id) => self
                .playlist(id)
                .await
                .ok()
                .map(|p| YTItem::Playlist(p.playlist)),
        }
    }

    pub async fn search_summary(&self, query: &str) -> Result<SearchSummary, String> {
        self.ensure_visitor_data().await;
        if let Some(parsed) = search::parse_youtube_url(query) {
            let top = self.resolve_url(&parsed).await;
            return Ok(SearchSummary {
                top,
                sections: Vec::new(),
                corrected_query: None,
                did_you_mean: None,
            });
        }

        // fetch the summary and official studio songs together so songs carry full albums, durations and play counts
        let (summary_res, songs_res) = tokio::join!(
            self.post(
                "search",
                &YouTubeClient::WEB_REMIX,
                json!({ "query": query }),
                &[]
            ),
            self.search_filtered_candidates(query, "EgWKAQIIAWoKEAkQBRAKEAMQBA=="),
        );
        let response = summary_res?;
        let contents = response
            .get("contents")
            .get("tabbedSearchResultsRenderer")
            .get("tabs")
            .at(0)
            .get("tabRenderer")
            .get("content")
            .get("sectionListRenderer")
            .get("contents");

        let mut corrected_query: Option<String> = None;
        let mut did_you_mean: Option<String> = None;
        let mut candidates: Vec<Candidate> = Vec::new();
        let mut order = 0usize;

        for content in contents.array() {
            let card = content.get("musicCardShelfRenderer");
            if card.exists() {
                let mut card_artist: Option<ArtistRef> = None;
                if let Some((top_item, pop)) = Self::top_result_with_pop(&card) {
                    if let YTItem::Artist(ref a) = top_item {
                        card_artist = Some(ArtistRef {
                            name: a.title.clone(),
                            id: Some(a.id.clone()),
                        });
                    }
                    candidates.push(Candidate {
                        item: top_item,
                        order,
                        from_card: true,
                        popularity: pop,
                    });
                    order += 1;
                }
                for item in card
                    .get("contents")
                    .children("musicResponsiveListItemRenderer")
                {
                    if let Some(parsed) =
                        renderers::list_item_with_artist(&item, None, card_artist.as_ref())
                    {
                        let pop = renderers::list_item_popularity(&item);
                        candidates.push(Candidate {
                            item: parsed,
                            order,
                            from_card: false,
                            popularity: pop,
                        });
                        order += 1;
                    }
                }
            } else if content.get("itemSectionRenderer").exists() {
                for entry in content.get("itemSectionRenderer").get("contents").array() {
                    if entry.get("showingResultsForRenderer").exists() {
                        corrected_query = entry
                            .get("showingResultsForRenderer")
                            .get("correctedQuery")
                            .text();
                    } else if entry.get("didYouMeanRenderer").exists() {
                        did_you_mean = entry.get("didYouMeanRenderer").get("correctedQuery").text();
                    } else if entry.get("musicResponsiveListItemRenderer").exists() {
                        let r = entry.get("musicResponsiveListItemRenderer");
                        if let Some(parsed) = renderers::list_item(&r, None) {
                            let pop = renderers::list_item_popularity(&r);
                            candidates.push(Candidate {
                                item: parsed,
                                order,
                                from_card: false,
                                popularity: pop,
                            });
                            order += 1;
                        }
                    }
                }
            } else if content.get("musicShelfRenderer").exists() {
                for r in content
                    .get("musicShelfRenderer")
                    .get("contents")
                    .children("musicResponsiveListItemRenderer")
                {
                    if let Some(parsed) = renderers::list_item(&r, None) {
                        let pop = renderers::list_item_popularity(&r);
                        candidates.push(Candidate {
                            item: parsed,
                            order,
                            from_card: false,
                            popularity: pop,
                        });
                        order += 1;
                    }
                }
            } else if let Some(sec) = renderers::section(&content) {
                for item in sec.items {
                    candidates.push(Candidate {
                        item,
                        order,
                        from_card: false,
                        popularity: 0,
                    });
                    order += 1;
                }
            }
        }

        // merge top filtered official studio songs to enrich album, duration and play counts without losing summary order
        if let Ok((song_cands, _)) = songs_res {
            for (i, mut sc) in song_cands.into_iter().take(12).enumerate() {
                sc.order = order + i;
                candidates.push(sc);
            }
        }

        let effective_query = corrected_query.as_deref().unwrap_or(query);
        let deduped = search::dedup_candidates(candidates);
        let top = search::pick_top_result(&deduped, effective_query);
        let remaining: Vec<Candidate> = deduped
            .into_iter()
            .filter(|c| {
                top.as_ref().is_none_or(|t| {
                    c.item.id() != t.id() && !search::is_same_song_edition(&c.item, t)
                })
            })
            .collect();
        let sections = Self::grouped_by_kind_ranked(remaining, effective_query);

        Ok(SearchSummary {
            top,
            sections,
            corrected_query,
            did_you_mean,
        })
    }

    fn grouped_by_kind_ranked(items: Vec<Candidate>, query: &str) -> Vec<FeedSection> {
        let mut songs: Vec<Candidate> = Vec::new();
        let mut artists: Vec<Candidate> = Vec::new();
        let mut albums: Vec<Candidate> = Vec::new();
        let mut videos: Vec<Candidate> = Vec::new();
        let mut playlists: Vec<Candidate> = Vec::new();

        for c in items {
            match &c.item {
                YTItem::Song(s) if !s.is_video() => songs.push(c),
                YTItem::Song(_) => videos.push(c),
                YTItem::Artist(_) => artists.push(c),
                YTItem::Album(_) => albums.push(c),
                YTItem::Playlist(_) => playlists.push(c),
            }
        }

        // rank studio songs by relevance and play count so official tracks sit ahead of covers and remixes
        search::rank_songs(&mut songs, query);
        // keep artists with real audiences ahead of tiny homonym channels
        artists.sort_by(|a, b| {
            let a_real = a.popularity >= 1_000 || a.order <= 4;
            let b_real = b.popularity >= 1_000 || b.order <= 4;
            b_real
                .cmp(&a_real)
                .then_with(|| b.popularity.cmp(&a.popularity))
                .then_with(|| a.order.cmp(&b.order))
        });

        let mut sections = Vec::new();
        let mut push_sec = |title: &str, list: Vec<Candidate>| {
            if !list.is_empty() {
                sections.push(FeedSection {
                    title: title.to_string(),
                    label: None,
                    thumbnail: None,
                    more_browse_id: None,
                    more_params: None,
                    items: list.into_iter().map(|c| c.item).collect(),
                });
            }
        };
        push_sec("Songs", songs);
        push_sec("Artists", artists);
        push_sec("Albums", albums);
        push_sec("Videos", videos);
        push_sec("Playlists", playlists);
        sections
    }

    async fn search_filtered_candidates(
        &self,
        query: &str,
        params: &str,
    ) -> Result<(Vec<Candidate>, Option<String>), String> {
        let response = self
            .post(
                "search",
                &YouTubeClient::WEB_REMIX,
                json!({ "query": query, "params": params }),
                &[],
            )
            .await?;
        let shelf = response
            .get("contents")
            .get("tabbedSearchResultsRenderer")
            .get("tabs")
            .at(0)
            .get("tabRenderer")
            .get("content")
            .get("sectionListRenderer")
            .get("contents")
            .first_child("musicShelfRenderer");
        let mut out = Vec::new();
        for (order, r) in shelf
            .get("contents")
            .children("musicResponsiveListItemRenderer")
            .into_iter()
            .enumerate()
        {
            if let Some(item) = renderers::list_item(&r, None) {
                let popularity = renderers::list_item_popularity(&r);
                out.push(Candidate {
                    item,
                    order,
                    from_card: false,
                    popularity,
                });
            }
        }
        Ok((out, shelf.continuation()))
    }

    pub async fn search(&self, query: &str, filter: &str) -> Result<SearchResult, String> {
        self.ensure_visitor_data().await;
        if let Some(parsed) = search::parse_youtube_url(query) {
            let items = self.resolve_url(&parsed).await.into_iter().collect();
            return Ok(SearchResult {
                items,
                continuation: None,
            });
        }
        if filter == "playlists" {
            // combine youtube music featured playlists and community playlists under one playlists filter
            let (feat, comm) = tokio::join!(
                self.search_filtered_candidates(query, "EgeKAQQoADgBagwQDhAKEAMQBRAJEAQ="),
                self.search_filtered_candidates(query, "EgeKAQQoAEABagoQAxAEEAoQCRAF"),
            );
            let mut combined = Vec::new();
            let mut continuation = None;
            if let Ok((items, _)) = feat {
                combined.extend(items.into_iter().take(6).map(|c| c.item));
            }
            if let Ok((items, cont)) = comm {
                combined.extend(items.into_iter().map(|c| c.item));
                continuation = cont;
            }
            return Ok(SearchResult {
                items: search::dedup_items(combined),
                continuation,
            });
        }
        let params = match filter {
            "songs" => Some("EgWKAQIIAWoKEAkQBRAKEAMQBA=="),
            "videos" => Some("EgWKAQIQAWoKEAkQChAFEAMQBA=="),
            "albums" => Some("EgWKAQIYAWoKEAkQChAFEAMQBA=="),
            "artists" => Some("EgWKAQIgAWoKEAkQChAFEAMQBA=="),
            _ => None,
        };
        let Some(p) = params else {
            let sum = self.search_summary(query).await?;
            let mut items: Vec<YTItem> = sum.top.into_iter().collect();
            items.extend(sum.sections.into_iter().flat_map(|s| s.items));
            return Ok(SearchResult {
                items: search::dedup_items(items),
                continuation: None,
            });
        };
        let (mut cands, continuation) = self.search_filtered_candidates(query, p).await?;
        cands = search::dedup_candidates(cands);
        if filter == "songs" {
            search::rank_songs(&mut cands, query);
        }
        Ok(SearchResult {
            items: cands.into_iter().map(|c| c.item).collect(),
            continuation,
        })
    }

    pub async fn search_continuation(&self, token: &str) -> Result<SearchResult, String> {
        let response = self
            .post(
                "search",
                &YouTubeClient::WEB_REMIX,
                json!({}),
                &[("continuation", token), ("ctoken", token)],
            )
            .await?;
        let shelf = response
            .get("continuationContents")
            .get("musicShelfContinuation");
        let items: Vec<YTItem> = shelf
            .get("contents")
            .children("musicResponsiveListItemRenderer")
            .into_iter()
            .filter_map(|r| renderers::list_item(&r, None))
            .collect();
        let continuation = if items.is_empty() {
            None
        } else {
            shelf.continuation()
        };
        Ok(SearchResult {
            items,
            continuation,
        })
    }

    pub async fn album(&self, browse_id: &str) -> Result<AlbumPage, String> {
        let response = self
            .post(
                "browse",
                &YouTubeClient::WEB_REMIX,
                json!({ "browseId": browse_id }),
                &[],
            )
            .await?;
        let columns = response
            .get("contents")
            .get("twoColumnBrowseResultsRenderer");
        let header = columns
            .get("tabs")
            .at(0)
            .get("tabRenderer")
            .get("content")
            .get("sectionListRenderer")
            .get("contents")
            .first_child("musicResponsiveHeaderRenderer");
        let title = header
            .get("title")
            .text()
            .ok_or_else(|| "YouTube's answer was missing the album title.".to_string())?;

        let canonical = response
            .get("microformat")
            .get("microformatDataRenderer")
            .get("urlCanonical")
            .string();
        let playlist_id = canonical.and_then(|c| c.split("list=").nth(1).map(|s| s.to_string()));

        let album = AlbumItem {
            browse_id: browse_id.to_string(),
            playlist_id,
            title,
            artists: renderers::as_artists(&renderers::names_only(
                &header.get("straplineTextOne").runs(),
            )),
            year: header
                .get("subtitle")
                .runs()
                .last()
                .and_then(|r| r.text.parse::<i64>().ok()),
            thumbnail: header.get("thumbnail").thumbnail_url().unwrap_or_default(),
            explicit: false,
        };

        let secondary = columns
            .get("secondaryContents")
            .get("sectionListRenderer")
            .get("contents");
        let tracks = secondary
            .first_child("musicShelfRenderer")
            .get("contents")
            .children("musicResponsiveListItemRenderer");
        let songs = tracks
            .into_iter()
            .filter_map(|r| renderers::list_item(&r, Some(&album)).and_then(|i| i.song().cloned()))
            .collect();
        let other_versions = secondary
            .array()
            .iter()
            .find_map(renderers::section)
            .map(|s| s.items)
            .unwrap_or_default();

        Ok(AlbumPage {
            album,
            songs,
            other_versions,
            description: header
                .get("description")
                .get("musicDescriptionShelfRenderer")
                .get("description")
                .text(),
        })
    }

    pub async fn artist(&self, browse_id: &str) -> Result<ArtistPage, String> {
        let response = self
            .post(
                "browse",
                &YouTubeClient::WEB_REMIX,
                json!({ "browseId": browse_id }),
                &[],
            )
            .await?;
        let header = if response
            .get("header")
            .get("musicImmersiveHeaderRenderer")
            .exists()
        {
            response.get("header").get("musicImmersiveHeaderRenderer")
        } else {
            response.get("header").get("musicVisualHeaderRenderer")
        };
        let name = header
            .get("title")
            .text()
            .ok_or_else(|| "YouTube's answer was missing the artist name.".to_string())?;
        let contents = response
            .get("contents")
            .get("singleColumnBrowseResultsRenderer")
            .get("tabs")
            .at(0)
            .get("tabRenderer")
            .get("content")
            .get("sectionListRenderer")
            .get("contents");
        let subscribe = header
            .get("subscriptionButton")
            .get("subscribeButtonRenderer");

        Ok(ArtistPage {
            artist: ArtistItem {
                id: browse_id.to_string(),
                title: name,
                thumbnail: header
                    .get("thumbnail")
                    .thumbnail_url()
                    .or_else(|| header.get("foregroundThumbnail").thumbnail_url()),
                subtitle: None,
            },
            banner: header.get("thumbnail").thumbnail_url(),
            subscribers: subscribe
                .get("longSubscriberCountText")
                .text()
                .or_else(|| subscribe.get("shortSubscriberCountText").text()),
            monthly_listeners: header.get("monthlyListenerCount").text(),
            description: header.get("description").text().or_else(|| {
                contents
                    .first_child("musicDescriptionShelfRenderer")
                    .get("description")
                    .text()
            }),
            shuffle_endpoint: Self::watch_endpoint(
                &header
                    .get("playButton")
                    .get("buttonRenderer")
                    .get("navigationEndpoint"),
            ),
            radio_endpoint: Self::watch_endpoint(
                &header
                    .get("startRadioButton")
                    .get("buttonRenderer")
                    .get("navigationEndpoint"),
            ),
            sections: contents
                .array()
                .iter()
                .filter_map(renderers::section)
                .collect(),
        })
    }

    pub async fn playlist(&self, playlist_id: &str) -> Result<PlaylistPage, String> {
        let browse_id = if playlist_id.starts_with("VL") {
            playlist_id.to_string()
        } else {
            format!("VL{}", playlist_id)
        };
        let response = self
            .post(
                "browse",
                &YouTubeClient::WEB_REMIX,
                json!({ "browseId": browse_id }),
                &[],
            )
            .await?;
        let columns = response
            .get("contents")
            .get("twoColumnBrowseResultsRenderer");
        let base = columns
            .get("tabs")
            .at(0)
            .get("tabRenderer")
            .get("content")
            .get("sectionListRenderer")
            .get("contents")
            .at(0);
        let header = if base.get("musicResponsiveHeaderRenderer").exists() {
            base.get("musicResponsiveHeaderRenderer")
        } else {
            base.get("musicEditablePlaylistDetailHeaderRenderer")
                .get("header")
                .get("musicResponsiveHeaderRenderer")
        };
        let title = header
            .get("title")
            .text()
            .ok_or_else(|| "YouTube's answer was missing the playlist title.".to_string())?;
        let shelf = columns
            .get("secondaryContents")
            .get("sectionListRenderer")
            .get("contents")
            .at(0)
            .get("musicPlaylistShelfRenderer");

        let songs = shelf
            .get("contents")
            .children("musicResponsiveListItemRenderer")
            .into_iter()
            .filter_map(|r| renderers::list_item(&r, None).and_then(|i| i.song().cloned()))
            .collect();

        Ok(PlaylistPage {
            playlist: PlaylistItem {
                id: playlist_id.to_string(),
                title,
                author: header.get("straplineTextOne").text(),
                song_count_text: header
                    .get("secondSubtitle")
                    .runs()
                    .first()
                    .map(|r| r.text.clone()),
                thumbnail: header.get("thumbnail").thumbnail_url(),
            },
            songs,
            continuation: shelf
                .get("contents")
                .continuation()
                .or_else(|| shelf.continuation()),
        })
    }

    pub async fn playlist_continuation(
        &self,
        token: &str,
    ) -> Result<(Vec<SongItem>, Option<String>), String> {
        let response = self
            .post(
                "browse",
                &YouTubeClient::WEB_REMIX,
                json!({}),
                &[("continuation", token), ("ctoken", token)],
            )
            .await?;
        let appended = response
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
            return Ok((songs, appended.continuation()));
        }
        let shelf = response
            .get("continuationContents")
            .get("musicPlaylistShelfContinuation");
        let songs = shelf
            .get("contents")
            .children("musicResponsiveListItemRenderer")
            .into_iter()
            .filter_map(|r| renderers::list_item(&r, None).and_then(|i| i.song().cloned()))
            .collect();
        Ok((songs, shelf.continuation()))
    }

    pub async fn browse_section(
        &self,
        browse_id: &str,
        params: Option<&str>,
    ) -> Result<Vec<YTItem>, String> {
        let mut body = json!({ "browseId": browse_id });
        if let Some(p) = params {
            body["params"] = json!(p);
        }
        let response = self
            .post("browse", &YouTubeClient::WEB_REMIX, body, &[])
            .await?;
        let contents = response
            .get("contents")
            .get("singleColumnBrowseResultsRenderer")
            .get("tabs")
            .at(0)
            .get("tabRenderer")
            .get("content")
            .get("sectionListRenderer")
            .get("contents");
        let mut items = Vec::new();
        for content in contents.array() {
            if let Some(sec) = renderers::section(&content) {
                items.extend(sec.items);
            }
            let grid = content.get("gridRenderer").get("items");
            for item in grid.array() {
                if item.get("musicTwoRowItemRenderer").exists() {
                    if let Some(parsed) =
                        renderers::two_row_item(&item.get("musicTwoRowItemRenderer"))
                    {
                        items.push(parsed);
                    }
                }
            }
        }
        Ok(items)
    }

    // the moods and genres page search opens on, each grid's title and its tiles
    pub async fn moods_and_genres(&self) -> Result<Vec<MoodSection>, String> {
        self.ensure_visitor_data().await;
        let response = self
            .post(
                "browse",
                &YouTubeClient::WEB_REMIX,
                json!({ "browseId": "FEmusic_moods_and_genres" }),
                &[],
            )
            .await?;
        let contents = response
            .get("contents")
            .get("singleColumnBrowseResultsRenderer")
            .get("tabs")
            .at(0)
            .get("tabRenderer")
            .get("content")
            .get("sectionListRenderer")
            .get("contents");
        let sections = contents
            .array()
            .into_iter()
            .filter_map(|content| {
                let grid = content.get("gridRenderer");
                let title = grid
                    .get("header")
                    .get("gridHeaderRenderer")
                    .get("title")
                    .text()?;
                let items: Vec<MoodItem> = grid
                    .get("items")
                    .children("musicNavigationButtonRenderer")
                    .into_iter()
                    .filter_map(|button| {
                        let endpoint = button.get("clickCommand").get("browseEndpoint");
                        Some(MoodItem {
                            title: button.get("buttonText").text()?,
                            stripe_color: button.get("solid").get("leftStripeColor").int(),
                            browse_id: endpoint.get("browseId").string()?,
                            params: endpoint.get("params").string(),
                        })
                    })
                    .collect();
                (!items.is_empty()).then_some(MoodSection { title, items })
            })
            .collect();
        Ok(sections)
    }

    pub fn next<'a>(
        &'a self,
        endpoint: WatchEndpoint,
        continuation: Option<String>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<NextResult, String>> + Send + 'a>>
    {
        Box::pin(async move {
            let mut body = json!({
                "enablePersistentPlaylistPanel": true,
                "isAudioOnly": true,
            });
            if let Some(ref v) = endpoint.video_id {
                body["videoId"] = json!(v);
            }
            if let Some(ref p) = endpoint.playlist_id {
                body["playlistId"] = json!(p);
            }
            if let Some(ref p) = endpoint.params {
                body["params"] = json!(p);
            }
            if let Some(idx) = endpoint.index {
                body["index"] = json!(idx);
            }
            if let Some(ref c) = continuation {
                body["continuation"] = json!(c);
            }

            let response = self
                .post("next", &YouTubeClient::WEB_REMIX, body, &[])
                .await?;
            let tabs = response
                .get("contents")
                .get("singleColumnMusicWatchNextResultsRenderer")
                .get("tabbedRenderer")
                .get("watchNextTabbedResultsRenderer")
                .get("tabs");
            let panel = if response
                .get("continuationContents")
                .get("playlistPanelContinuation")
                .exists()
            {
                response
                    .get("continuationContents")
                    .get("playlistPanelContinuation")
            } else {
                tabs.at(0)
                    .get("tabRenderer")
                    .get("content")
                    .get("musicQueueRenderer")
                    .get("content")
                    .get("playlistPanelRenderer")
            };

            let mut items = Vec::new();
            let mut current_index = None;
            for content in panel.get("contents").array() {
                let renderer = if content.get("playlistPanelVideoRenderer").exists() {
                    content.get("playlistPanelVideoRenderer")
                } else {
                    content
                        .get("playlistPanelVideoWrapperRenderer")
                        .get("primaryRenderer")
                        .get("playlistPanelVideoRenderer")
                };
                if let Some(song) = renderers::queue_item(&renderer) {
                    if renderer.get("selected").bool() == Some(true) {
                        current_index = Some(items.len());
                    }
                    items.push(song);
                }
            }

            let lyrics_browse_id = tabs
                .at(1)
                .get("tabRenderer")
                .get("endpoint")
                .get("browseEndpoint")
                .get("browseId")
                .string();
            let related_browse_id = tabs
                .at(2)
                .get("tabRenderer")
                .get("endpoint")
                .get("browseEndpoint")
                .get("browseId")
                .string();

            let automix = panel
                .get("contents")
                .last()
                .get("automixPreviewVideoRenderer")
                .get("content")
                .get("automixPlaylistVideoRenderer")
                .get("navigationEndpoint")
                .get("watchPlaylistEndpoint");

            if continuation.is_none() {
                if let Some(playlist_id) = automix.get("playlistId").string() {
                    if let Ok(mix) = self
                        .next(
                            WatchEndpoint {
                                video_id: None,
                                playlist_id: Some(playlist_id),
                                params: automix.get("params").string(),
                                index: None,
                            },
                            None,
                        )
                        .await
                    {
                        let known: HashSet<String> = items.iter().map(|i| i.id.clone()).collect();
                        items.extend(mix.items.into_iter().filter(|i| !known.contains(&i.id)));
                        return Ok(NextResult {
                            items,
                            current_index,
                            continuation: mix.continuation,
                            lyrics_browse_id,
                            related_browse_id,
                        });
                    }
                }
            }

            Ok(NextResult {
                items,
                current_index,
                continuation: panel.continuation(),
                lyrics_browse_id,
                related_browse_id,
            })
        })
    }

    // the shelves on a song's related tab, songs, albums, artists and playlists like it
    pub async fn related(&self, browse_id: &str) -> Result<Vec<FeedSection>, String> {
        let response = self
            .post(
                "browse",
                &YouTubeClient::WEB_REMIX,
                json!({ "browseId": browse_id }),
                &[],
            )
            .await?;
        Ok(response
            .get("contents")
            .get("sectionListRenderer")
            .get("contents")
            .array()
            .iter()
            .filter_map(renderers::section)
            .collect())
    }

    pub async fn lyrics(&self, browse_id: &str) -> Result<Option<String>, String> {
        let response = self
            .post(
                "browse",
                &YouTubeClient::WEB_REMIX,
                json!({ "browseId": browse_id }),
                &[],
            )
            .await?;
        Ok(response
            .get("contents")
            .get("sectionListRenderer")
            .get("contents")
            .at(0)
            .get("musicDescriptionShelfRenderer")
            .get("description")
            .text())
    }

    pub async fn stream(
        &self,
        video_id: &str,
        prefer_high_quality: bool,
    ) -> Result<StreamInfo, String> {
        self.stream_with_quality(video_id, prefer_high_quality, None)
            .await
    }

    pub async fn stream_with_quality(
        &self,
        video_id: &str,
        prefer_high_quality: bool,
        quality: Option<&str>,
    ) -> Result<StreamInfo, String> {
        let now_unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        if let Some(cached) = self.stream_cache.read().await.get(video_id).cloned() {
            if cached.expires_at_unix > now_unix {
                return Ok(cached);
            }
        }

        if let Some(rem) = self.stream_short_circuit_cooldown() {
            let _ = self.take_last_playability();
            return Err(format!(
                "YouTube is checking this isn't a bot. Wait {}s.",
                rem.as_secs().max(1)
            ));
        }
        if let Some(rem) = self.partial_stream_cooldown_remaining(video_id) {
            let _ = self.take_last_playability();
            return Err(format!(
                "YouTube only served the start of this song recently. Wait {}s.",
                rem.as_secs().max(1)
            ));
        }

        // Clear stale refusal diagnostics from any earlier track before probing this one
        let _ = self.take_last_playability();
        let port = self.get_proxy_port().await;
        match self
            .try_stream_clients(video_id, prefer_high_quality, quality, port, now_unix)
            .await
        {
            Ok(info) => Ok(info),
            Err(err) => {
                if err.has_bot_check() || err.partial_hits > 0 {
                    if let Some(alt) = self.next_alternate_family() {
                        let prev = self.active_ip_family();
                        self.switch_ip_family(alt).await;
                        match self
                            .try_stream_clients(
                                video_id,
                                prefer_high_quality,
                                quality,
                                port,
                                now_unix,
                            )
                            .await
                        {
                            Ok(info) => return Ok(info),
                            Err(alt_err) => {
                                if let Ok(mut guard) = self.ip_family.lock() {
                                    guard.flip_cooldown_until = Some(
                                        std::time::Instant::now()
                                            + Duration::from_secs(IP_FLIP_COOLDOWN_SECS),
                                    );
                                }
                                // revert so single-stack networks stay on their working family
                                self.switch_ip_family(prev).await;
                                if err.has_bot_check() && alt_err.has_bot_check() {
                                    self.both_ip_families_blocked.store(true, Ordering::Release);
                                }
                                if err.partial_hits > 0 && !err.has_bot_check() {
                                    // prev was not bot-checked; never poison it with discarded alt_err
                                    // switch_ip_family(prev) already cleared visitor ids, so retry once fresh
                                    return match self
                                        .try_stream_clients(
                                            video_id,
                                            prefer_high_quality,
                                            quality,
                                            port,
                                            now_unix,
                                        )
                                        .await
                                    {
                                        Ok(info) => Ok(info),
                                        Err(retry_err) => {
                                            Err(self.finalize_try_error(video_id, retry_err))
                                        }
                                    };
                                }
                                if !err.should_record_bot_cooldown() && alt_err.partial_hits > 0 {
                                    self.record_partial_stream(video_id);
                                    return Err(alt_err.user_facing_error());
                                }
                                return Err(self.finalize_try_error(video_id, err));
                            }
                        }
                    }
                    if err.partial_hits > 0 && !err.should_record_bot_cooldown() {
                        // Single-stack network or flip on cooldown: one fresh visitor retry before cooling down
                        self.reset_visitor_data().await;
                        self.own_visitor_ids.write().await.clear();
                        return match self
                            .try_stream_clients(
                                video_id,
                                prefer_high_quality,
                                quality,
                                port,
                                now_unix,
                            )
                            .await
                        {
                            Ok(info) => Ok(info),
                            Err(retry_err) => Err(self.finalize_try_error(video_id, retry_err)),
                        };
                    }
                    return Err(self.finalize_try_error(video_id, err));
                }
                Err(err.user_facing_error())
            }
        }
    }

    fn stream_client_order(&self) -> Vec<YouTubeClient> {
        let has_auth_playback = self
            .auth
            .read()
            .map(|a| a.use_for_playback && a.has_cookie())
            .unwrap_or(false);
        let has_external_potoken = self
            .network
            .read()
            .map(|n| n.effective_potoken_url().is_some())
            .unwrap_or(false);
        let has_builtin = self.has_builtin_potoken();
        let mut clients = Vec::with_capacity(4);
        if has_auth_playback && (has_external_potoken || has_builtin) {
            clients.push(YouTubeClient::WEB_REMIX);
            clients.push(YouTubeClient::VISION_OS);
            clients.push(YouTubeClient::ANDROID_VR);
        } else if has_auth_playback || has_external_potoken {
            clients.push(YouTubeClient::VISION_OS);
            clients.push(YouTubeClient::WEB_REMIX);
            clients.push(YouTubeClient::ANDROID_VR);
        } else if has_builtin {
            clients.push(YouTubeClient::VISION_OS);
            clients.push(YouTubeClient::ANDROID_VR);
            clients.push(YouTubeClient::WEB_REMIX);
        } else {
            clients.push(YouTubeClient::VISION_OS);
            clients.push(YouTubeClient::ANDROID_VR);
        }
        clients.push(YouTubeClient::IPAD_OS);
        if let Some(pref) = self.preferred_stream_client.lock().ok().and_then(|g| *g) {
            if let Some(idx) = clients.iter().position(|c| c.name == pref) {
                if idx > 0 {
                    let chosen = clients.remove(idx);
                    clients.insert(0, chosen);
                }
            }
        }
        clients
    }

    fn stream_client_order_demoting(&self, demote: Option<&str>) -> Vec<YouTubeClient> {
        let mut clients = self.stream_client_order();
        if let Some(name) = demote {
            if let Some(idx) = clients.iter().position(|c| c.name == name) {
                if idx + 1 < clients.len() {
                    let chosen = clients.remove(idx);
                    clients.push(chosen);
                }
            }
        }
        clients
    }

    async fn cache_stream_entry(&self, video_id: &str, info: &StreamInfo, now_unix: i64) {
        // prune expired links and cap the cache so long sessions never pile up stream entries
        let mut cache = self.stream_cache.write().await;
        cache.retain(|_, v| v.expires_at_unix > now_unix);
        while cache.len() >= 48 {
            let Some(oldest) = cache
                .iter()
                .min_by_key(|(_, v)| v.expires_at_unix)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            cache.remove(&oldest);
        }
        cache.insert(video_id.to_string(), info.clone());
    }

    // replaces a dropped mid-song stream by demoting the failing client and verifying a byte near EOF before returning
    pub async fn refresh_stream_after_drop(
        &self,
        video_id: &str,
        prefer_high_quality: bool,
        failed_client: Option<&str>,
        at_byte: u64,
        expected_total: Option<u64>,
        expected_codec: &str,
    ) -> Result<StreamInfo, String> {
        // Clear stale refusal diagnostics before refreshing so later songs never inherit them
        let _ = self.take_last_playability();
        self.invalidate_stream(video_id).await;
        if let Some(name) = failed_client {
            if let Ok(mut pref) = self.preferred_stream_client.lock() {
                if *pref == Some(name) {
                    *pref = None;
                }
            }
        }
        if let Some(rem) = self.stream_short_circuit_cooldown() {
            return Err(format!(
                "YouTube is checking this isn't a bot. Wait {}s.",
                rem.as_secs().max(1)
            ));
        }

        let now_unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        let port = self.get_proxy_port().await;
        let target = RefreshTarget {
            failed_client,
            at_byte,
            expected_total,
            expected_codec,
        };

        match self
            .try_refresh_clients(video_id, prefer_high_quality, &target, port, now_unix)
            .await
        {
            Ok(info) => Ok(info),
            Err(err) => {
                if err.has_bot_check() || err.partial_hits > 0 {
                    if let Some(alt) = self.next_alternate_family() {
                        let prev = self.active_ip_family();
                        self.switch_ip_family(alt).await;
                        match self
                            .try_refresh_clients(
                                video_id,
                                prefer_high_quality,
                                &target,
                                port,
                                now_unix,
                            )
                            .await
                        {
                            Ok(info) => return Ok(info),
                            Err(alt_err) => {
                                if let Ok(mut guard) = self.ip_family.lock() {
                                    guard.flip_cooldown_until = Some(
                                        std::time::Instant::now()
                                            + Duration::from_secs(IP_FLIP_COOLDOWN_SECS),
                                    );
                                }
                                self.switch_ip_family(prev).await;
                                if err.has_bot_check() && alt_err.has_bot_check() {
                                    self.both_ip_families_blocked.store(true, Ordering::Release);
                                }
                                if err.partial_hits > 0 && !err.has_bot_check() {
                                    return match self
                                        .try_refresh_clients(
                                            video_id,
                                            prefer_high_quality,
                                            &target,
                                            port,
                                            now_unix,
                                        )
                                        .await
                                    {
                                        Ok(info) => Ok(info),
                                        Err(retry_err) => {
                                            Err(self.finalize_try_error(video_id, retry_err))
                                        }
                                    };
                                }
                                if !err.should_record_bot_cooldown() && alt_err.partial_hits > 0 {
                                    self.record_partial_stream(video_id);
                                    return Err(alt_err.user_facing_error());
                                }
                                return Err(self.finalize_try_error(video_id, err));
                            }
                        }
                    }
                    if err.partial_hits > 0 && !err.should_record_bot_cooldown() {
                        self.reset_visitor_data().await;
                        self.own_visitor_ids.write().await.clear();
                        return match self
                            .try_refresh_clients(
                                video_id,
                                prefer_high_quality,
                                &target,
                                port,
                                now_unix,
                            )
                            .await
                        {
                            Ok(info) => Ok(info),
                            Err(retry_err) => Err(self.finalize_try_error(video_id, retry_err)),
                        };
                    }
                    return Err(self.finalize_try_error(video_id, err));
                }
                Err(err.user_facing_error())
            }
        }
    }

    async fn try_refresh_clients(
        &self,
        video_id: &str,
        prefer_high_quality: bool,
        target: &RefreshTarget<'_>,
        port: u16,
        now_unix: i64,
    ) -> Result<StreamInfo, ClientTryError> {
        let mut reasons = Vec::new();
        let mut partial_reasons = Vec::new();
        let clients = self.stream_client_order_demoting(target.failed_client);
        let auth_playback = self.has_auth_playback();
        let mut partial_hits = 0usize;
        let mut anon_bot_check_hits = 0usize;
        let mut auth_bot_check_hits = 0usize;
        let mut skip_non_auth = false;
        let match_req = StreamMatch {
            expected_total: target.expected_total,
            expected_codec: Some(target.expected_codec),
        };

        for (idx, client) in clients.iter().enumerate() {
            if skip_non_auth && !client.send_origin_headers {
                continue;
            }
            let is_auth_client = auth_playback && client.send_origin_headers;
            if is_auth_client {
                if let Some(rem) = self.auth_bot_cooldown_remaining() {
                    reasons.push(format!(
                        "{}: YouTube is checking this isn't a bot. Wait {}s.",
                        client.name,
                        rem.as_secs().max(1)
                    ));
                    continue;
                }
            } else if let Some(rem) = self.bot_cooldown_remaining() {
                reasons.push(format!(
                    "{}: YouTube is checking this isn't a bot. Wait {}s.",
                    client.name,
                    rem.as_secs().max(1)
                ));
                continue;
            }
            let (response, po_token) = match self.player_with_retry(client, video_id).await {
                Ok(r) => r,
                Err(reason) => {
                    reasons.push(format!("{}: {}", client.name, reason));
                    if Self::is_bot_check_error(&reason) {
                        if is_auth_client {
                            auth_bot_check_hits += 1;
                        } else {
                            anon_bot_check_hits += 1;
                        }
                        if !client.send_origin_headers
                            && clients[idx + 1..].iter().any(|c| c.send_origin_headers)
                        {
                            skip_non_auth = true;
                            continue;
                        }
                        break;
                    }
                    continue;
                }
            };

            let picked = self
                .pick_stream_async(
                    &response,
                    client,
                    prefer_high_quality,
                    None,
                    video_id,
                    port,
                    Some(match_req),
                    po_token.as_deref(),
                )
                .await;
            let (info, size, _init_end) = match picked {
                Ok(Some(stream)) => stream,
                Ok(None) => {
                    reasons.push(format!("{}: no matching stream found", client.name));
                    continue;
                }
                Err(detail) => {
                    self.append_playability_detail(&detail);
                    reasons.push(format!("{}: {detail}", client.name));
                    continue;
                }
            };

            let (probe_byte, accept_416) = match target.expected_total.or(size) {
                Some(s) if s > 1 => (s - 1, false),
                _ => {
                    let probe = target.at_byte.max(2 * 1024 * 1024);
                    (probe, target.at_byte < 2 * 1024 * 1024)
                }
            };
            if let Err(detail) = self
                .probe_byte_range(&info.url, &info.headers, probe_byte, accept_416)
                .await
            {
                partial_hits += 1;
                let msg = format!("{}: refresh probe failed ({})", client.name, detail);
                partial_reasons.push(msg.clone());
                reasons.push(msg);
                continue;
            }

            if let Ok(mut pref) = self.preferred_stream_client.lock() {
                *pref = Some(client.name);
            }
            self.cache_video_formats(&response, client, video_id, now_unix)
                .await;
            self.cache_stream_entry(video_id, &info, now_unix).await;
            self.both_ip_families_blocked.store(false, Ordering::Release);
            if is_auth_client {
                self.clear_auth_bot_cooldown();
            } else {
                self.clear_bot_cooldown();
            }
            self.clear_partial_stream_cooldown(video_id);
            return Ok(info);
        }

        let err = if reasons.is_empty() {
            "Couldn't refresh this song's stream.".to_string()
        } else {
            reasons.join(" | ")
        };
        let partial_message = (!partial_reasons.is_empty()).then(|| partial_reasons.join(" | "));
        Err(ClientTryError {
            message: err,
            partial_message,
            partial_hits,
            anon_bot_check_hits,
            auth_bot_check_hits,
        })
    }

    async fn try_stream_clients(
        &self,
        video_id: &str,
        prefer_high_quality: bool,
        quality: Option<&str>,
        port: u16,
        now_unix: i64,
    ) -> Result<StreamInfo, ClientTryError> {
        let mut reasons = Vec::new();
        let mut partial_reasons = Vec::new();
        let clients = self.stream_client_order();
        let auth_playback = self.has_auth_playback();
        let mut partial_hits = 0usize;
        let mut anon_bot_check_hits = 0usize;
        let mut auth_bot_check_hits = 0usize;
        let mut skip_non_auth = false;

        for (idx, client) in clients.iter().enumerate() {
            if skip_non_auth && !client.send_origin_headers {
                continue;
            }
            let is_auth_client = auth_playback && client.send_origin_headers;
            if is_auth_client {
                if let Some(rem) = self.auth_bot_cooldown_remaining() {
                    reasons.push(format!(
                        "{}: YouTube is checking this isn't a bot. Wait {}s.",
                        client.name,
                        rem.as_secs().max(1)
                    ));
                    continue;
                }
            } else if let Some(rem) = self.bot_cooldown_remaining() {
                reasons.push(format!(
                    "{}: YouTube is checking this isn't a bot. Wait {}s.",
                    client.name,
                    rem.as_secs().max(1)
                ));
                continue;
            }
            let (response, po_token) = match self.player_with_retry(client, video_id).await {
                Ok(r) => r,
                Err(reason) => {
                    reasons.push(format!("{}: {}", client.name, reason));
                    // stop probing non-auth clients on bot-check; only allow signed-in WEB_REMIX if still ahead
                    if Self::is_bot_check_error(&reason) {
                        if is_auth_client {
                            auth_bot_check_hits += 1;
                        } else {
                            anon_bot_check_hits += 1;
                        }
                        if !client.send_origin_headers
                            && clients[idx + 1..].iter().any(|c| c.send_origin_headers)
                        {
                            skip_non_auth = true;
                            continue;
                        }
                        break;
                    }
                    continue;
                }
            };

            let picked = self
                .pick_stream_async(
                    &response,
                    client,
                    prefer_high_quality,
                    quality,
                    video_id,
                    port,
                    None,
                    po_token.as_deref(),
                )
                .await;
            let (info, size, _init_end) = match picked {
                Ok(Some(stream)) => stream,
                Ok(None) => {
                    // say why: formats may arrive as signatureCipher or SABR-only, which this client can't open
                    let sd = response.get("streamingData");
                    let fmts = sd.get("adaptiveFormats").array();
                    let with_url = fmts
                        .iter()
                        .filter(|f| f.get("url").string().is_some())
                        .count();
                    let ciphered = fmts
                        .iter()
                        .filter(|f| {
                            f.get("signatureCipher").string().is_some()
                                || f.get("cipher").string().is_some()
                        })
                        .count();
                    let sabr = sd.get("serverAbrStreamingUrl").string().is_some();
                    self.append_playability_detail(&format!(
                        "{} ok but formats={} url={with_url} cipher={ciphered} sabr={sabr}",
                        client.name,
                        fmts.len()
                    ));
                    reasons.push(format!("{}: no playable stream found", client.name));
                    continue;
                }
                Err(detail) => {
                    self.append_playability_detail(&detail);
                    reasons.push(format!("{}: {detail}", client.name));
                    continue;
                }
            };
            if client.needs_whole_song_probe {
                if let Err(detail) = self.serves_whole_song(&info, size).await {
                    partial_hits += 1;
                    let msg = format!(
                        "{}: only serves the start of the song ({})",
                        client.name, detail
                    );
                    partial_reasons.push(msg.clone());
                    reasons.push(msg);
                    continue;
                }
            }
            // Align local socket IP family with the accepted URL's ip= after probing succeeds
            self.align_ip_family_for_url(&info.url);
            if let Ok(mut pref) = self.preferred_stream_client.lock() {
                *pref = Some(client.name);
            }
            // reuse adaptive h.264 video formats from the same /player response so opening video costs 0 extra requests
            self.cache_video_formats(&response, client, video_id, now_unix)
                .await;
            self.cache_stream_entry(video_id, &info, now_unix).await;
            self.both_ip_families_blocked.store(false, Ordering::Release);
            if is_auth_client {
                self.clear_auth_bot_cooldown();
            } else {
                self.clear_bot_cooldown();
            }
            self.clear_partial_stream_cooldown(video_id);
            return Ok(info);
        }

        let err = if reasons.is_empty() {
            "Couldn't play this song.".to_string()
        } else {
            reasons.join(" | ")
        };
        let partial_message = (!partial_reasons.is_empty()).then(|| partial_reasons.join(" | "));
        Err(ClientTryError {
            message: err,
            partial_message,
            partial_hits,
            anon_bot_check_hits,
            auth_bot_check_hits,
        })
    }

    // caches a working fallback stream under the original video id to skip repeated lookups this session
    pub async fn cache_stream_alias(&self, video_id: &str, info: StreamInfo) {
        let now_unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        let mut cache = self.stream_cache.write().await;
        cache.retain(|_, v| v.expires_at_unix > now_unix);
        while cache.len() >= 48 {
            let Some(oldest) = cache
                .iter()
                .min_by_key(|(_, v)| v.expires_at_unix)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            cache.remove(&oldest);
        }
        cache.insert(video_id.to_string(), info);
    }

    pub async fn cached_stream(&self, video_id: &str) -> Option<StreamInfo> {
        self.stream_cache.read().await.get(video_id).cloned()
    }

    pub async fn invalidate_stream(&self, video_id: &str) {
        self.stream_cache.write().await.remove(video_id);
    }

    pub async fn stream_cache_len(&self) -> usize {
        self.stream_cache.read().await.len()
    }

    pub async fn clear_stream_cache(&self) -> usize {
        let mut guard = self.stream_cache.write().await;
        let n = guard.len();
        guard.clear();
        n
    }

    // one client's player answer; never immediately retry or re-mint visitor_id on bot checks
    async fn player_with_retry(
        &self,
        client: &YouTubeClient,
        video_id: &str,
    ) -> Result<(Json, Option<String>), String> {
        let auth = self.auth.read().map(|a| a.clone()).unwrap_or_default();
        let used_auth = Self::should_attach_auth(client, "player", &auth);
        let answer = self.player(client, video_id).await;
        if let Err(ref reason) = answer {
            let lower = reason.to_lowercase();
            if lower.contains("login_required") && !Self::is_bot_check_error(reason) {
                if used_auth {
                    // Single-video LOGIN_REQUIRED (age-gate or bot check) can happen with valid cookies;
                    // retry guest without marking the entire YouTube Music session expired.
                    let visitor = self.visitor_for(client).await;
                    let body = json!({
                        "videoId": video_id,
                        "contentCheckOk": true,
                        "racyCheckOk": true,
                    });
                    let fallback = self
                        .post_inner_with_auth(
                            &self.play_http(),
                            "player",
                            client,
                            body,
                            &[],
                            visitor.as_deref(),
                            None,
                        )
                        .await?;
                    let playability = fallback.get("playabilityStatus");
                    let status = playability
                        .get("status")
                        .string()
                        .unwrap_or_else(|| "UNKNOWN".to_string());
                    if status != "OK" {
                        return Err(playability.get("reason").string().unwrap_or(status));
                    }
                    return Ok((fallback, None));
                }
                self.reset_visitor_for(client).await;
                return self.player(client, video_id).await;
            }
        }
        answer
    }

    // one client's player answer, or youtube's reason when it won't play the song for that client
    async fn player(
        &self,
        client: &YouTubeClient,
        video_id: &str,
    ) -> Result<(Json, Option<String>), String> {
        let mut body = json!({
            "videoId": video_id,
            "contentCheckOk": true,
            "racyCheckOk": true,
        });
        let mut used_po_token: Option<String> = None;
        if client.send_origin_headers {
            let auth = self.auth.read().map(|a| a.clone()).unwrap_or_default();
            let used_auth = Self::should_attach_auth(client, "player", &auth);
            let has_external = self
                .network
                .read()
                .map(|n| n.effective_potoken_url().is_some())
                .unwrap_or(false);
            let content_binding = if used_auth {
                match auth
                    .data_sync_id
                    .as_deref()
                    .and_then(normalize_data_sync_id)
                    .or_else(|| auth.visitor_data.clone().filter(|s| !s.is_empty()))
                {
                    Some(b) => Some(b),
                    None => self.visitor_for(client).await,
                }
            } else if !has_external && self.has_builtin_potoken() {
                self.visitor_for(client).await
            } else {
                None
            };
            if let Some((po_token, vd)) = self.fetch_potoken(content_binding.as_deref()).await {
                body["serviceIntegrityDimensions"] = json!({ "poToken": po_token });
                used_po_token = Some(po_token);
                if !used_auth {
                    if let Some(visitor) = vd {
                        *self.visitor_data.write().await = Some(visitor);
                    }
                }
            }
        }

        if client.name == YouTubeClient::WEB_REMIX.name {
            // the web player always names the signature timestamp of the script it runs, and a player answer without it is refused
            if let Some(sts) = self.web_player_config().await.signature_timestamp {
                body["playbackContext"] =
                    json!({ "contentPlaybackContext": { "signatureTimestamp": sts } });
            }
        }
        let response = self
            .post_with(&self.play_http(), "player", client, body, &[])
            .await?;
        let playability = response.get("playabilityStatus");
        let status = playability
            .get("status")
            .string()
            .unwrap_or_else(|| "UNKNOWN".to_string());
        if status != "OK" {
            let reason = playability.get("reason").string();
            let subreason = playability
                .get("errorScreen")
                .get("playerErrorMessageRenderer")
                .get("subreason")
                .get("simpleText")
                .string();
            let auth_sent = self
                .auth
                .read()
                .map(|a| Self::should_attach_auth(client, "player", &a))
                .unwrap_or(false);
            if let Ok(mut guard) = self.last_playability.lock() {
                let line = format!(
                    "{} status={status} reason={:?} subreason={:?} auth={auth_sent}",
                    client.name, reason, subreason
                );
                // every client tried for one song, kept short so refusals from songs that played anyway never pile up
                match guard.as_mut().filter(|prev| prev.len() < 600) {
                    Some(prev) => {
                        prev.push_str(" | ");
                        prev.push_str(&line);
                    }
                    None => *guard = Some(line),
                }
            }
            return Err(reason.unwrap_or(status));
        }
        Ok((response, used_po_token))
    }

    fn align_ip_family_for_url(&self, url: &str) -> (IpFamily, Option<IpFamily>) {
        let active = self.active_ip_family();
        let bound = Self::url_bound_ip_family(url);
        let pinned = self
            .ip_family
            .lock()
            .map(|g| g.pinned)
            .unwrap_or(IpFamily::Auto);
        if pinned == IpFamily::Auto
            && active == IpFamily::Auto
            && self.current_proxy_config().is_none()
        {
            if let Some(b) = bound {
                self.rebuild_playback_clients(b);
                if let Ok(mut guard) = self.ip_family.lock() {
                    guard.last_player_family = Some(b);
                }
            }
        }
        (active, bound)
    }

    // ipad links answer 403 past their first megabyte, and webkit then plays silence until the song's full length
    async fn serves_whole_song(&self, info: &StreamInfo, size: Option<u64>) -> Result<(), String> {
        self.probe_whole_url(&info.url, &info.headers, size).await
    }

    // aligns the CDN probe client with the URL-bound IP family and verifies bytes past the first megabyte
    async fn probe_whole_url(
        &self,
        url: &str,
        headers: &HashMap<String, String>,
        size: Option<u64>,
    ) -> Result<(), String> {
        // without a size, ask well past that first megabyte, where a song shorter than that answers 416
        let (byte, size_known) = match size {
            Some(s) if s > 1 => (s - 1, true),
            _ => (2 * 1024 * 1024, false),
        };
        self.probe_byte_range(url, headers, byte, !size_known).await
    }

    async fn probe_byte_range(
        &self,
        url: &str,
        headers: &HashMap<String, String>,
        byte: u64,
        accept_416: bool,
    ) -> Result<(), String> {
        let (active, bound) = self.align_ip_family_for_url(url);
        let mut req = self
            .stream_http_for_url(url)
            .get(url)
            .header("Range", format!("bytes={}-{}", byte, byte))
            .timeout(Duration::from_secs(8));
        for (k, v) in headers {
            req = req.header(k, v);
        }
        match req.send().await {
            Ok(resp) => {
                let status = resp.status();
                if status.is_success() || (accept_416 && status.as_u16() == 416) {
                    Ok(())
                } else {
                    Err(format!(
                        "HTTP {} bound={bound:?} active={active:?}",
                        status.as_u16()
                    ))
                }
            }
            Err(e) => Err(format!("net={e} bound={bound:?} active={active:?}")),
        }
    }

    // lazily fetch and cache the patched fMP4 init segment only when the local HTTP proxy serves a stream
    pub async fn ensure_patched_init(&self, video_id: &str, info: &StreamInfo) -> Option<Vec<u8>> {
        if let Some(ref cached) = info.patched_init {
            return Some(cached.clone());
        }
        let patched = self.fetch_patched_init(info, None).await?;
        if let Some(entry) = self.stream_cache.write().await.get_mut(video_id) {
            entry.patched_init = Some(patched.clone());
        }
        Some(patched)
    }

    // fetch the fMP4 init segment (ftyp + moov) and zero its header durations so CoreMedia doesn't double-count them
    async fn fetch_patched_init(
        &self,
        info: &StreamInfo,
        init_end: Option<u64>,
    ) -> Option<Vec<u8>> {
        if info.codec != "AAC" {
            return None;
        }
        let end = init_end
            .filter(|&e| (32..=65_535).contains(&e))
            .unwrap_or(4095);
        let mut req = self
            .play_http()
            .get(&info.url)
            .header("Range", format!("bytes=0-{}", end))
            .timeout(Duration::from_secs(8));
        for (k, v) in &info.headers {
            req = req.header(k, v);
        }
        let resp = req.send().await.ok()?;
        let status = resp.status().as_u16();
        if status != 200 && status != 206 {
            return None;
        }
        if status == 206 {
            let cr = resp.headers().get("content-range")?.to_str().ok()?;
            if !cr.trim().starts_with("bytes 0-") {
                return None;
            }
        }
        let mut buf = resp.bytes().await.ok()?.to_vec();
        let moov_end = proxy::patch_fmp4_init(&mut buf)?;
        buf.truncate(moov_end);
        Some(buf)
    }

    fn pick_stream_candidate(
        &self,
        response: &Json,
        client: &YouTubeClient,
        prefer_high_quality: bool,
        quality: Option<&str>,
        video_id: &str,
        proxy_port: u16,
        allow_cipher: bool,
        match_req: Option<StreamMatch<'_>>,
    ) -> Option<StreamCandidate> {
        let streaming = response.get("streamingData");
        let lifetime = streaming.get("expiresInSeconds").int().unwrap_or(21_540);
        let now_unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        let expires_at_unix = now_unix + lifetime - 60;
        let loudness = response
            .get("playerConfig")
            .get("audioConfig")
            .get("loudnessDb")
            .double();

        let mut audio: Vec<&Json> = streaming
            .get("adaptiveFormats")
            .array()
            .iter()
            .filter(|f| {
                let mime = f.get("mimeType").string().unwrap_or_default();
                let has_direct_url = f.get("url").string().is_some();
                let has_cipher = f.get("signatureCipher").string().is_some()
                    || f.get("cipher").string().is_some();
                if !supported_audio_mime(&mime)
                    || (!has_direct_url && !(allow_cipher && has_cipher))
                {
                    return false;
                }
                if let Some(req) = match_req {
                    if let Some(codec) = req.expected_codec {
                        let is_mp4 = mime.starts_with("audio/mp4");
                        let codec_ok = match codec {
                            "AAC" => is_mp4,
                            "Opus" => !is_mp4,
                            _ => false,
                        };
                        if !codec_ok {
                            return false;
                        }
                    }
                    if let Some(known) = req.expected_total {
                        let cl = f
                            .get("contentLength")
                            .int()
                            .and_then(|n| u64::try_from(n).ok());
                        if cl != Some(known) {
                            return false;
                        }
                    }
                }
                true
            })
            .collect();

        // aac in mp4 wins whenever there is one, and webm opus is only the fallback for a client that offers no mp4
        audio.sort_by_key(|f| {
            let is_mp4 = f
                .get("mimeType")
                .string()
                .unwrap_or_default()
                .starts_with("audio/mp4");
            let bitrate = f.get("bitrate").int().unwrap_or(0);
            (if is_mp4 { 1 } else { 0 }, bitrate)
        });

        let tier = quality.unwrap_or(if prefer_high_quality { "high" } else { "low" });
        let format: &Json = match tier {
            "low" => audio
                .iter()
                .copied()
                .filter(|f| {
                    f.get("mimeType")
                        .string()
                        .unwrap_or_default()
                        .starts_with("audio/mp4")
                })
                .min_by_key(|f| f.get("bitrate").int().unwrap_or(i64::MAX))
                .or_else(|| audio.first().copied()),
            "medium" => {
                let mp4s: Vec<&Json> = audio
                    .iter()
                    .copied()
                    .filter(|f| {
                        f.get("mimeType")
                            .string()
                            .unwrap_or_default()
                            .starts_with("audio/mp4")
                    })
                    .collect();
                mp4s.iter()
                    .rev()
                    .copied()
                    .find(|f| f.get("bitrate").int().unwrap_or(0) <= 145_000)
                    .or_else(|| mp4s.first().copied())
                    .or_else(|| audio.first().copied())
            }
            _ => {
                if prefer_high_quality || tier == "high" || tier == "auto" {
                    audio.last().copied()
                } else {
                    audio
                        .iter()
                        .copied()
                        .find(|f| {
                            f.get("mimeType")
                                .string()
                                .unwrap_or_default()
                                .starts_with("audio/mp4")
                        })
                        .or_else(|| audio.first().copied())
                }
            }
        }?;

        let direct_url = format.get("url").string();
        let cipher_param = if allow_cipher && direct_url.is_none() {
            format
                .get("signatureCipher")
                .string()
                .or_else(|| format.get("cipher").string())
        } else {
            None
        };
        if direct_url.is_none() && cipher_param.is_none() {
            return None;
        }
        let mime = format.get("mimeType").string().unwrap_or_default();
        let codec = if mime.starts_with("audio/mp4") {
            "AAC".to_string()
        } else {
            "Opus".to_string()
        };
        let sample_rate = format.get("audioSampleRate").int();
        let format_label = match sample_rate {
            Some(sr) => format!("{} · {:.1} kHz", codec, (sr as f64) / 1000.0),
            None => codec.clone(),
        };
        let proxy_url = format!("http://127.0.0.1:{}/stream/{}", proxy_port, video_id);

        let size = format
            .get("contentLength")
            .int()
            .and_then(|n| u64::try_from(n).ok());
        let info = StreamInfo {
            url: direct_url.clone().unwrap_or_default(),
            proxy_url,
            headers: client.stream_headers(),
            codec,
            sample_rate,
            bitrate: format.get("bitrate").int(),
            loudness_db: format.get("loudnessDb").double().or(loudness),
            expires_at_unix,
            is_hls: false,
            approx_duration: format
                .get("approxDurationMs")
                .double()
                .map(|ms| ms / 1000.0),
            format_label,
            content_length: size,
            mime_type: (!mime.is_empty()).then_some(mime),
            patched_init: None,
            client_name: Some(client.name),
        };
        let init_end = format
            .get("initRange")
            .get("end")
            .int()
            .and_then(|n| u64::try_from(n).ok());
        Some(StreamCandidate {
            info,
            size,
            init_end,
            direct_url,
            cipher_param,
        })
    }

    #[cfg(test)]
    fn pick_stream_matching(
        &self,
        response: &Json,
        client: &YouTubeClient,
        prefer_high_quality: bool,
        quality: Option<&str>,
        video_id: &str,
        proxy_port: u16,
        match_req: Option<StreamMatch<'_>>,
    ) -> Option<(StreamInfo, Option<u64>, Option<u64>)> {
        let candidate = self.pick_stream_candidate(
            response,
            client,
            prefer_high_quality,
            quality,
            video_id,
            proxy_port,
            false,
            match_req,
        )?;
        let url = candidate.direct_url?;
        let mut info = candidate.info;
        info.url = url;
        Some((info, candidate.size, candidate.init_end))
    }

    // description text off youtube's player metadata for the song about sheet
    pub async fn media_description(&self, video_id: &str) -> Option<String> {
        let response = self
            .post(
                "player",
                &YouTubeClient::WEB_REMIX,
                json!({ "videoId": video_id, "contentCheckOk": true, "racyCheckOk": true }),
                &[],
            )
            .await
            .ok()?;
        let desc = response
            .get("videoDetails")
            .get("shortDescription")
            .string()?;
        let trimmed = desc.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_string())
    }

    // finds the official music video id matching a song, or returns its own id when it already is a video
    pub async fn find_music_video_id(&self, song: &SongItem) -> Option<String> {
        if song.is_video() {
            return Some(song.id.clone());
        }
        let title = song.title.trim();
        if title.is_empty() {
            return None;
        }
        let artist = song.artist_names();
        let query = if artist.trim().is_empty() {
            title.to_string()
        } else {
            format!("{title} {artist}")
        };
        if let Ok(found) = self.search(&query, "videos").await {
            if let Some(id) = pick_best_music_video_id(song, &found.items) {
                return Some(id);
            }
        }
        // retry once with CJK/bracket noise tags stripped (e.g. "エミリア（CV：高橋李依）")
        let clean_title = strip_mv_noise_tags(title);
        let clean_artist = strip_mv_noise_tags(&artist);
        let clean_query = if clean_artist.trim().is_empty() {
            clean_title.clone()
        } else {
            format!("{clean_title} {clean_artist}")
        };
        if clean_query != query {
            if let Ok(found) = self.search(&clean_query, "videos").await {
                if let Some(id) = pick_best_music_video_id(song, &found.items) {
                    return Some(id);
                }
            }
        }
        // untyped YouTube items (type=None) are often music videos or anime edits; play their own video instead of failing
        fallback_self_video_id(song)
    }

    async fn cache_video_formats(
        &self,
        response: &Json,
        client: &YouTubeClient,
        video_id: &str,
        now_unix: i64,
    ) {
        let sd = self.pick_video_stream(response, client, video_id, 480);
        let hd = self.pick_video_stream(response, client, video_id, 720);
        if sd.is_none() && hd.is_none() {
            return;
        }
        let lifetime = response
            .get("streamingData")
            .get("expiresInSeconds")
            .int()
            .unwrap_or(21_540);
        let expires_at_unix = now_unix + lifetime - 60;
        self.store_cached_video(
            video_id,
            CachedVideo {
                sd,
                hd,
                expires_at_unix,
            },
            now_unix,
        )
        .await;
    }

    async fn store_cached_video(&self, video_id: &str, entry: CachedVideo, now_unix: i64) {
        let mut cache = self.video_cache.write().await;
        cache.retain(|_, v| v.expires_at_unix > now_unix);
        while cache.len() >= 48 {
            let Some(oldest) = cache
                .iter()
                .min_by_key(|(_, v)| v.expires_at_unix)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            cache.remove(&oldest);
        }
        cache.insert(video_id.to_string(), entry);
    }

    async fn cached_video_stream(
        &self,
        video_id: &str,
        high_quality: bool,
        now_unix: i64,
    ) -> Option<VideoStreamInfo> {
        let mut cache = self.video_cache.write().await;
        cache.retain(|_, v| v.expires_at_unix > now_unix);
        let entry = cache.get(video_id)?;
        if high_quality {
            entry.hd.clone().or_else(|| entry.sd.clone())
        } else {
            entry.sd.clone().or_else(|| entry.hd.clone())
        }
    }

    // resolves an adaptive h.264 mp4 video stream for pure rust playback in the player cover
    pub async fn video_stream(
        &self,
        video_id: &str,
        high_quality: bool,
    ) -> Result<VideoStreamInfo, String> {
        let now_unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        if let Some(cached) = self
            .cached_video_stream(video_id, high_quality, now_unix)
            .await
        {
            return Ok(cached);
        }
        if let Some(rem) = self.bot_cooldown_remaining() {
            return Err(format!(
                "YouTube is checking this isn't a bot. Wait {}s.",
                rem.as_secs().max(1)
            ));
        }
        let max_height = if high_quality { 720 } else { 480 };
        match self.try_video_clients(video_id, max_height).await {
            Ok(info) => Ok(info),
            Err((err, partial_hits, reason_count)) => {
                let all_partial = partial_hits > 0 && partial_hits == reason_count;
                let is_bot_check = Self::is_bot_check_error(&err);
                if is_bot_check || all_partial {
                    if let Some(alt) = self.next_alternate_family() {
                        let prev = self.active_ip_family();
                        self.switch_ip_family(alt).await;
                        match self.try_video_clients(video_id, max_height).await {
                            Ok(info) => return Ok(info),
                            Err((alt_err, _, _)) => {
                                if let Ok(mut guard) = self.ip_family.lock() {
                                    guard.flip_cooldown_until = Some(
                                        std::time::Instant::now()
                                            + Duration::from_secs(IP_FLIP_COOLDOWN_SECS),
                                    );
                                }
                                self.switch_ip_family(prev).await;
                                // Video fetches must never escalate the global audio bot_cooldown
                                if Self::is_bot_check_error(&alt_err) {
                                    return Err(alt_err);
                                }
                                if is_bot_check {
                                    return Err(err);
                                }
                                return Err(err);
                            }
                        }
                    }
                    if is_bot_check {
                        return Err(err);
                    } else if all_partial {
                        self.reset_visitor_data().await;
                        self.own_visitor_ids.write().await.clear();
                        match self.try_video_clients(video_id, max_height).await {
                            Ok(info) => return Ok(info),
                            Err((retry_err, _, _)) => return Err(retry_err),
                        }
                    }
                }
                Err(err)
            }
        }
    }

    async fn try_video_clients(
        &self,
        video_id: &str,
        max_height: u32,
    ) -> Result<VideoStreamInfo, (String, usize, usize)> {
        let clients = [
            YouTubeClient::VISION_OS,
            YouTubeClient::ANDROID_VR,
            YouTubeClient::IPAD_OS,
        ];
        let mut reasons = Vec::new();
        let mut partial_hits = 0usize;
        for client in &clients {
            let (response, _) = match self.player_with_retry(client, video_id).await {
                Ok(r) => r,
                Err(e) => {
                    reasons.push(format!("{}: {e}", client.name));
                    if Self::is_bot_check_error(&e) {
                        break;
                    }
                    continue;
                }
            };
            let Some(picked) = self.pick_video_stream(&response, client, video_id, max_height)
            else {
                reasons.push(format!("{}: no playable h264 format", client.name));
                continue;
            };
            self.align_ip_family_for_url(&picked.url);
            if client.needs_whole_song_probe {
                if let Err(detail) = self
                    .probe_whole_url(&picked.url, &picked.headers, picked.content_length)
                    .await
                {
                    partial_hits += 1;
                    reasons.push(format!(
                        "{}: probe failed ({}x{}, {detail})",
                        client.name, picked.width, picked.height
                    ));
                    continue;
                }
            }
            let now_unix = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs() as i64;
            self.cache_video_formats(&response, client, video_id, now_unix)
                .await;
            return Ok(picked);
        }
        Err((
            format!(
                "Couldn't find a playable H.264 video stream ({})",
                reasons.join(" | ")
            ),
            partial_hits,
            reasons.len(),
        ))
    }

    fn pick_video_stream(
        &self,
        response: &Json,
        client: &YouTubeClient,
        video_id: &str,
        max_height: u32,
    ) -> Option<VideoStreamInfo> {
        let range_of = |obj: &Json, name: &str| -> Option<(u64, u64)> {
            let r = obj.get(name);
            let s = r.get("start").int().and_then(|v| u64::try_from(v).ok())?;
            let e = r.get("end").int().and_then(|v| u64::try_from(v).ok())?;
            (e >= s).then_some((s, e))
        };
        let formats = response.get("streamingData").get("adaptiveFormats").array();
        let mut h264: Vec<(u32, u32, &Json)> = formats
            .iter()
            .filter_map(|f| {
                let mime = f.get("mimeType").string()?;
                if !mime.starts_with("video/mp4") || !mime.contains("avc1") {
                    return None;
                }
                let _url = f.get("url").string()?;
                range_of(f, "initRange")?;
                range_of(f, "indexRange")?;
                let h = f.get("height").int().and_then(|v| u32::try_from(v).ok())?;
                let br = f
                    .get("bitrate")
                    .int()
                    .and_then(|v| u32::try_from(v).ok())
                    .unwrap_or(0);
                (h >= 240).then_some((h, br, f))
            })
            .collect();
        if h264.is_empty() {
            return None;
        }
        // prefer the sharpest stream up to max_height, falling back to the smallest available above it
        h264.sort_by_key(|(h, br, _)| (*h, *br));
        let chosen = h264
            .iter()
            .rev()
            .find(|(h, _, _)| *h <= max_height)
            .or_else(|| h264.first())?;
        let f = &chosen.2;
        let url = f.get("url").string()?;
        let width = f
            .get("width")
            .int()
            .and_then(|v| u32::try_from(v).ok())
            .unwrap_or(0);
        let height = chosen.0;
        let fps = f
            .get("fps")
            .int()
            .and_then(|v| u32::try_from(v).ok())
            .unwrap_or(30);
        let duration = f
            .get("approxDurationMs")
            .double()
            .map(|ms| ms / 1000.0)
            .or_else(|| response.get("videoDetails").get("lengthSeconds").double());
        Some(VideoStreamInfo {
            video_id: video_id.to_string(),
            url,
            headers: client.stream_headers(),
            width,
            height,
            fps,
            init_range: range_of(f, "initRange"),
            index_range: range_of(f, "indexRange"),
            content_length: f
                .get("contentLength")
                .int()
                .and_then(|v| u64::try_from(v).ok()),
            duration,
        })
    }

    pub async fn transcript(&self, video_id: &str) -> Result<Option<String>, String> {
        let mut raw = vec![0x0au8, 0x0bu8];
        raw.extend_from_slice(video_id.as_bytes());
        let params = base64::engine::general_purpose::STANDARD.encode(&raw);
        let response = self
            .post(
                "get_transcript",
                &YouTubeClient::WEB,
                json!({ "params": params }),
                &[],
            )
            .await?;
        let groups = response
            .get("actions")
            .at(0)
            .get("updateEngagementPanelAction")
            .get("content")
            .get("transcriptRenderer")
            .get("body")
            .get("transcriptBodyRenderer")
            .get("cueGroups")
            .array();
        let mut lines = Vec::new();
        for group in groups {
            let cue = group
                .get("transcriptCueGroupRenderer")
                .get("cues")
                .at(0)
                .get("transcriptCueRenderer");
            if let (Some(ms), Some(text)) = (
                cue.get("startOffsetMs").int(),
                cue.get("cue").get("simpleText").string(),
            ) {
                let clean = text.trim_matches(|c: char| c == '♪' || c.is_whitespace());
                if !clean.is_empty() {
                    lines.push(format!(
                        "[{:02}:{:02}.{:03}]{}",
                        ms / 60_000,
                        (ms / 1000) % 60,
                        ms % 1000,
                        clean
                    ));
                }
            }
        }
        if lines.is_empty() {
            Ok(None)
        } else {
            Ok(Some(lines.join("\n")))
        }
    }

    pub async fn subtitle_lyrics(&self, video_id: &str) -> Result<Option<String>, String> {
        if let Ok(Some(uploaded)) = self.caption_lyrics(video_id, true).await {
            return Ok(Some(uploaded));
        }
        Ok(self.transcript(video_id).await.ok().flatten())
    }

    pub async fn caption_lyrics(
        &self,
        video_id: &str,
        uploaded_only: bool,
    ) -> Result<Option<String>, String> {
        if self.bot_cooldown_remaining().is_some() {
            return Ok(None);
        }
        let clients = [
            YouTubeClient::VISION_OS,
            YouTubeClient::IPAD_OS,
            YouTubeClient::WEB_REMIX,
        ];
        for client in &clients {
            let Ok(response) = self
                .post(
                    "player",
                    client,
                    json!({
                        "videoId": video_id,
                        "contentCheckOk": true,
                        "racyCheckOk": true,
                    }),
                    &[],
                )
                .await
            else {
                continue;
            };
            let tracks = response
                .get("captions")
                .get("playerCaptionsTracklistRenderer")
                .get("captionTracks")
                .array();
            let Some(auto_track) = tracks.iter().find(|t| t.get("kind").str() == Some("asr"))
            else {
                continue;
            };
            let language = auto_track
                .get("languageCode")
                .string()
                .and_then(|l| l.split('-').next().map(|s| s.to_string()));
            let uploaded = tracks.iter().find(|t| {
                t.get("kind").str() != Some("asr")
                    && t.get("languageCode")
                        .string()
                        .and_then(|l| l.split('-').next().map(|s| s.to_string()))
                        == language
            });
            let track = if uploaded_only {
                uploaded
            } else {
                uploaded.or(Some(auto_track))
            };
            let Some(track) = track else {
                return Ok(None);
            };
            let Some(base_url) = track.get("baseUrl").string() else {
                continue;
            };
            let url = if base_url.contains("fmt=") {
                static FMT_RE: std::sync::LazyLock<Regex> =
                    std::sync::LazyLock::new(|| Regex::new(r"fmt=[^&]+").unwrap());
                FMT_RE.replace(&base_url, "fmt=json3").to_string()
            } else {
                format!("{}&fmt=json3", base_url)
            };
            let Ok(resp) = self
                .http
                .get(&url)
                .header("User-Agent", client.user_agent)
                .timeout(Duration::from_secs(10))
                .send()
                .await
            else {
                continue;
            };
            let Ok(bytes) = resp.bytes().await else {
                continue;
            };
            let Ok(json) = Json::from_slice(&bytes) else {
                continue;
            };
            if let Some(lrc) = Self::timed_text_to_lrc(&json) {
                if !lrc.is_empty() {
                    return Ok(Some(lrc));
                }
            }
        }
        Ok(None)
    }

    fn timed_text_to_lrc(json: &Json) -> Option<String> {
        let mut lines = Vec::new();
        let mut previous: Option<String> = None;
        static BRACKET_RE: std::sync::LazyLock<Regex> =
            std::sync::LazyLock::new(|| Regex::new(r"\[[^\]]*\]").unwrap());
        static WS_RE: std::sync::LazyLock<Regex> =
            std::sync::LazyLock::new(|| Regex::new(r"\s+").unwrap());

        for event in json.get("events").array() {
            let Some(start) = event.get("tStartMs").int() else {
                continue;
            };
            let joined: String = event
                .get("segs")
                .array()
                .into_iter()
                .filter_map(|s| s.get("utf8").string())
                .collect();
            let step1 = BRACKET_RE.replace_all(&joined, " ");
            let step2 = step1.replace('♪', " ");
            let text = WS_RE.replace_all(&step2, " ").trim().to_string();
            if text.is_empty() || previous.as_deref() == Some(text.as_str()) {
                continue;
            }
            previous = Some(text.clone());
            lines.push(format!(
                "[{:02}:{:02}.{:03}]{}",
                start / 60_000,
                (start / 1000) % 60,
                start % 1000,
                text
            ));
        }
        if lines.is_empty() {
            None
        } else {
            Some(lines.join("\n"))
        }
    }

    fn top_result_with_pop(card: &Json) -> Option<(YTItem, u64)> {
        let title_runs = card.get("title").runs();
        let endpoint = title_runs
            .first()
            .map(|r| r.endpoint)
            .filter(|e| e.exists())
            .unwrap_or_else(|| card.get("onTap"));
        let title = card.get("title").text().unwrap_or_default();
        let subtitle = card.get("subtitle").runs();
        let thumbnail = card.get("thumbnail").thumbnail_url();
        let explicit = card.get("subtitleBadges").has_explicit_badge();
        let pop = subtitle
            .iter()
            .filter_map(|r| search::parse_popularity(&r.text))
            .max()
            .unwrap_or(0);

        if let Some(video_id) = endpoint.get("watchEndpoint").get("videoId").string() {
            let mut artists: Vec<ArtistRef> = subtitle
                .iter()
                .filter(|r| {
                    r.browse_id()
                        .as_deref()
                        .map(|id| id.starts_with("UC"))
                        .unwrap_or(false)
                })
                .map(|r| ArtistRef {
                    name: r.text.clone(),
                    id: r.browse_id(),
                })
                .collect();
            if artists.is_empty() {
                for part in renderers::split_by_separator(&subtitle) {
                    let clean: Vec<ArtistRef> = renderers::names_only(&part)
                        .into_iter()
                        .filter(|r| !search::is_meta_token(&r.text))
                        .map(|r| ArtistRef {
                            name: r.text.clone(),
                            id: r.browse_id(),
                        })
                        .collect();
                    if !clean.is_empty() {
                        artists = clean;
                        break;
                    }
                }
            }
            let album = subtitle
                .iter()
                .find(|r| {
                    r.browse_id()
                        .as_deref()
                        .map(|id| id.starts_with("MPREb_"))
                        .unwrap_or(false)
                })
                .and_then(|r| {
                    r.browse_id().map(|id| AlbumRef {
                        name: r.text.clone(),
                        id,
                    })
                });
            let item = YTItem::Song(SongItem {
                id: video_id,
                title,
                artists,
                album,
                duration: subtitle
                    .iter()
                    .rev()
                    .find_map(|r| renderers::parsed_duration(r.text.trim())),
                thumbnail: thumbnail.unwrap_or_default(),
                explicit,
                music_video_type: endpoint
                    .get("watchEndpoint")
                    .get("watchEndpointMusicSupportedConfigs")
                    .get("watchEndpointMusicConfig")
                    .get("musicVideoType")
                    .string(),
                source: None,
            });
            return Some((item, pop));
        }

        let browse_id = endpoint.get("browseEndpoint").get("browseId").string()?;
        let pt = endpoint.page_type().unwrap_or_default();
        if renderers::is_artist_page(&pt) {
            return Some((
                YTItem::Artist(ArtistItem {
                    id: browse_id,
                    title,
                    thumbnail,
                    subtitle: card.get("subtitle").text(),
                }),
                pop,
            ));
        }
        if renderers::is_album_page(&pt) {
            let playlist_id = card.get("buttons").array().into_iter().find_map(|b| {
                let cmd = b.get("buttonRenderer").get("command");
                cmd.get("watchPlaylistEndpoint")
                    .get("playlistId")
                    .string()
                    .or_else(|| cmd.get("watchEndpoint").get("playlistId").string())
            });
            let mut artists: Vec<ArtistRef> = subtitle
                .iter()
                .filter(|r| r.browse_id().is_some())
                .map(|r| ArtistRef {
                    name: r.text.clone(),
                    id: r.browse_id(),
                })
                .collect();
            if artists.is_empty() {
                for part in renderers::split_by_separator(&subtitle) {
                    let clean: Vec<ArtistRef> = renderers::names_only(&part)
                        .into_iter()
                        .filter(|r| !search::is_meta_token(&r.text))
                        .map(|r| ArtistRef {
                            name: r.text.clone(),
                            id: r.browse_id(),
                        })
                        .collect();
                    if !clean.is_empty() {
                        artists = clean;
                        break;
                    }
                }
            }
            let year = subtitle.iter().rev().find_map(|r| {
                r.text
                    .trim()
                    .parse::<i64>()
                    .ok()
                    .filter(|&y| (1900..=2100).contains(&y))
            });
            return Some((
                YTItem::Album(AlbumItem {
                    browse_id,
                    playlist_id,
                    title,
                    artists,
                    year,
                    thumbnail: thumbnail.unwrap_or_default(),
                    explicit,
                }),
                pop,
            ));
        }
        if pt == "MUSIC_PAGE_TYPE_PLAYLIST" {
            return Some((
                YTItem::Playlist(PlaylistItem {
                    id: browse_id
                        .strip_prefix("VL")
                        .unwrap_or(&browse_id)
                        .to_string(),
                    title,
                    author: subtitle.last().map(|r| r.text.clone()),
                    song_count_text: None,
                    thumbnail,
                }),
                pop,
            ));
        }
        None
    }

    fn watch_endpoint(navigation: &Json) -> Option<WatchEndpoint> {
        let endpoint = if navigation.get("watchEndpoint").exists() {
            navigation.get("watchEndpoint")
        } else {
            navigation.get("watchPlaylistEndpoint")
        };
        if !endpoint.exists() {
            return None;
        }
        Some(WatchEndpoint {
            video_id: endpoint.get("videoId").string(),
            playlist_id: endpoint.get("playlistId").string(),
            params: endpoint.get("params").string(),
            index: None,
        })
    }
}

// only what the decoder opens, since youtube also lists he-aac and dolby tracks that end in the unplayable format popup
fn supported_audio_mime(mime: &str) -> bool {
    let lower = mime.to_ascii_lowercase();
    let codecs = lower
        .split_once("codecs=")
        .map(|(_, c)| c.trim_matches(['\'', '"', ' ']).to_string());
    let lists = |name: &str| {
        codecs
            .as_deref()
            .is_some_and(|c| c.split(',').any(|c| c.trim() == name))
    };
    if lower.starts_with("audio/mp4") {
        // an mp4 with no codec list is the player's plain aac
        return codecs.is_none() || lists("mp4a.40.2");
    }
    lower.starts_with("audio/webm") && lists("opus")
}

#[cfg(test)]
mod stream_format_tests {
    use super::supported_audio_mime;

    #[test]
    fn only_selects_streams_the_decoder_opens() {
        assert!(supported_audio_mime("audio/mp4; codecs=\"mp4a.40.2\""));
        assert!(supported_audio_mime("audio/mp4"));
        assert!(supported_audio_mime("audio/webm; codecs=\"opus\""));
        assert!(!supported_audio_mime("audio/mp4; codecs=\"ac-3\""));
        assert!(!supported_audio_mime("audio/mp4; codecs=\"ec-3\""));
        assert!(!supported_audio_mime("audio/mp4; codecs=\"mp4a.40.5\""));
        assert!(!supported_audio_mime("audio/mp4; codecs=\"mp4a.40.29\""));
        assert!(!supported_audio_mime("audio/webm; codecs=\"vorbis\""));
        assert!(!supported_audio_mime("audio/webm"));
    }
}

// strips bracketed tags like official video and folds case for loose title matching
fn fold_match(raw: &str) -> String {
    let mut s = raw.to_lowercase();
    for (open, close) in [('(', ')'), ('[', ']')] {
        while let (Some(a), Some(b)) = (s.find(open), s.find(close)) {
            if b > a {
                s.replace_range(a..=b, " ");
            } else {
                break;
            }
        }
    }
    s.chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn clean_channel_name(raw: &str) -> String {
    let mut s = raw.trim().to_ascii_lowercase();
    for suffix in [" - topic", "vevo", " official"] {
        if let Some(stripped) = s.strip_suffix(suffix) {
            s = stripped.trim().to_string();
        }
    }
    fold_match(&s)
}

fn title_token_overlap(a: &str, b: &str) -> f32 {
    let fa = fold_match(a);
    let fb = fold_match(b);
    if fa.is_empty() || fb.is_empty() {
        return 0.0;
    }
    if fa == fb {
        return 1.0;
    }
    let ta: HashSet<&str> = fa.split_whitespace().collect();
    let tb: HashSet<&str> = fb.split_whitespace().collect();
    if ta.is_empty() || tb.is_empty() {
        return 0.0;
    }
    let inter = ta.intersection(&tb).count() as f32;
    let union = ta.union(&tb).count() as f32;
    inter / union
}

pub(crate) fn pick_best_music_video_id(song: &SongItem, items: &[YTItem]) -> Option<String> {
    const MV_REJECT_WORDS: &[&str] = &[
        "live",
        "remix",
        "cover",
        "karaoke",
        "reaction",
        "lyric",
        "lyrics",
        "vietsub",
        "engsub",
        "teaser",
        "trailer",
        "behind the scenes",
        "making of",
        "sped up",
        "slowed",
        "nightcore",
        "8d",
        "amv",
        "mmv",
        "concert",
        "fancam",
        "dance practice",
        "audio only",
    ];

    let want_title = fold_match(&song.title);
    if want_title.is_empty() {
        return None;
    }
    let artist = song.artist_names();
    let want_artists: Vec<String> = split_artists(&artist);
    let primary_artist = want_artists.first().map(String::as_str).unwrap_or("");
    let want_title_words: HashSet<&str> = want_title.split_whitespace().collect();

    let mut best: Option<(f32, String)> = None;
    for cand in items.iter().filter_map(YTItem::song) {
        if cand.id.is_empty() {
            continue;
        }
        // check "Artist - Title" / "Artist — Title" format used by VEVO & label channels
        let (title_part, channel_hint) = cand
            .title
            .split_once(" - ")
            .or_else(|| cand.title.split_once(" — "))
            .map(|(l, r)| (r, Some(l)))
            .unwrap_or((cand.title.as_str(), None));
        let clean_cand_title = strip_mv_noise_tags(title_part);
        let title_sim = title_token_overlap(&song.title, &clean_cand_title)
            .max(title_token_overlap(&song.title, &cand.title));
        let whole_phrase_in =
            !want_title_words.is_empty() && search::has_whole_word(&clean_cand_title, &song.title);
        let title_score = if whole_phrase_in {
            title_sim.max(0.88)
        } else {
            title_sim
        };
        if title_score < 0.50 {
            continue;
        }

        let cand_artists: Vec<String> = cand
            .artists
            .iter()
            .flat_map(|a| {
                let mut v = split_artists(&a.name);
                let cleaned = clean_channel_name(&a.name);
                if !cleaned.is_empty() {
                    v.push(cleaned);
                }
                v
            })
            .collect();
        let artist_hit = |target: &str| {
            !target.is_empty()
                && (cand_artists.iter().any(|ca| {
                    ca == target
                        || (ca.len() >= 4
                            && target.len() >= 4
                            && (ca.contains(target) || target.contains(ca.as_str())))
                }) || channel_hint.is_some_and(|ch| search::has_whole_word(ch, target)))
        };
        let primary_ok = artist_hit(primary_artist);
        let any_ok = primary_ok || want_artists.iter().any(|wa| artist_hit(wa));
        if !want_artists.is_empty() && !any_ok {
            continue;
        }

        // reject teasers & 1-hour loops cleanly when duration is known
        let mut dur_score = 0.0f32;
        if let (Some(want_d), Some(got_d)) = (
            song.duration.filter(|&d| d > 0),
            cand.duration.filter(|&d| d > 0),
        ) {
            let ratio = got_d as f32 / want_d as f32;
            if !(0.50..=2.20).contains(&ratio) {
                continue;
            }
            let diff = (got_d - want_d).abs();
            dur_score = if diff <= 20 {
                0.15
            } else if diff <= 45 {
                0.0
            } else {
                -0.25
            };
        }

        let mut variant_penalty = 0.0f32;
        for w in MV_REJECT_WORDS {
            if search::has_whole_word(&cand.title, w) && !search::has_whole_word(&song.title, w) {
                variant_penalty += 0.35;
            }
        }

        let mut score =
            0.55 * title_score + if primary_ok { 0.25 } else { 0.12 } + dur_score - variant_penalty;
        match cand.music_video_type.as_deref() {
            Some("MUSIC_VIDEO_TYPE_OMV") => score += 0.22,
            Some("MUSIC_VIDEO_TYPE_UGC") => score -= 0.12,
            _ => {}
        }
        let lower = cand.title.to_ascii_lowercase();
        if lower.contains("official music video") || lower.contains("official mv") {
            score += 0.12;
        }

        if best.as_ref().is_none_or(|(prev, _)| score > *prev) {
            best = Some((score, cand.id.clone()));
        }
    }

    best.filter(|(score, _)| *score >= 0.55).map(|(_, id)| id)
}

fn is_youtube_video_id(id: &str) -> bool {
    id.len() == 11
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn fallback_self_video_id(song: &SongItem) -> Option<String> {
    let is_local = song.is_remote_or_local()
        || song.id.starts_with("local:")
        || song.id.starts_with("local_")
        || song.id.starts_with("link:");
    if !is_local && song.music_video_type.is_none() && is_youtube_video_id(&song.id) {
        Some(song.id.clone())
    } else {
        None
    }
}

fn strip_mv_noise_tags(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut depth = 0usize;
    for ch in raw.chars() {
        match ch {
            '(' | '[' | '【' | '（' | '「' => depth += 1,
            ')' | ']' | '】' | '）' | '」' => depth = depth.saturating_sub(1),
            _ if depth == 0 => out.push(ch),
            _ => {}
        }
    }
    let cleaned = out.trim();
    if cleaned.is_empty() {
        raw.trim().to_string()
    } else {
        cleaned.to_string()
    }
}

fn split_artists(raw: &str) -> Vec<String> {
    let lower = raw
        .to_lowercase()
        .replace(" feat. ", ",")
        .replace(" feat ", ",")
        .replace(" ft. ", ",")
        .replace(" ft ", ",")
        .replace(" featuring ", ",")
        .replace(" & ", ",")
        .replace(" x ", ",")
        .replace('×', ",");
    lower
        .split(',')
        .map(fold_match)
        .filter(|s| !s.is_empty())
        .collect()
}

fn format_http_error_detail(
    endpoint: &str,
    client_name: &str,
    status: u16,
    retry_after: Option<&str>,
    body: &[u8],
) -> String {
    let limit = body.len().min(400);
    let snippet_raw = String::from_utf8_lossy(&body[..limit]);
    let mut snippet = String::with_capacity(snippet_raw.len());
    let mut last_space = true;
    for ch in snippet_raw.chars() {
        if ch.is_whitespace() || ch.is_control() {
            if !last_space {
                snippet.push(' ');
                last_space = true;
            }
        } else {
            snippet.push(ch);
            last_space = false;
        }
    }
    let snippet = snippet.trim();
    match (
        retry_after.map(str::trim).filter(|s| !s.is_empty()),
        snippet.is_empty(),
    ) {
        (Some(ra), false) => {
            format!("{endpoint} [{client_name}] HTTP {status} (Retry-After: {ra}): {snippet}")
        }
        (Some(ra), true) => format!("{endpoint} [{client_name}] HTTP {status} (Retry-After: {ra})"),
        (None, false) => format!("{endpoint} [{client_name}] HTTP {status}: {snippet}"),
        (None, true) => format!("{endpoint} [{client_name}] HTTP {status}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_rate_limit_and_block_errors() {
        assert!(InnerTube::is_rate_limit_or_block_error(
            "YouTube answered with an error (403)."
        ));
        assert!(InnerTube::is_rate_limit_or_block_error(
            "YouTube answered with an error (429)."
        ));
        assert!(InnerTube::is_rate_limit_or_block_error(
            "HTTP Too Many Requests"
        ));
        assert!(InnerTube::is_rate_limit_or_block_error(
            "Sign in to confirm you're not a bot"
        ));
        assert!(!InnerTube::is_rate_limit_or_block_error(
            "YouTube answered with an error (500)."
        ));
        assert!(!InnerTube::is_rate_limit_or_block_error(
            "Network error: timeout"
        ));
    }

    #[test]
    fn formats_http_error_detail_as_bounded_single_line() {
        let mut long_body = b"{\n  \"error\": \"quota\texceeded\",\n  \"msg\": \"".to_vec();
        long_body.extend(std::iter::repeat_n(b'x', 600));
        let detail = format_http_error_detail("search", "WEB_REMIX", 403, Some("120"), &long_body);
        assert!(detail.starts_with("search [WEB_REMIX] HTTP 403 (Retry-After: 120): { \"error\": \"quota exceeded\", \"msg\": \""));
        assert!(!detail.contains('\n'));
        assert!(!detail.contains('\t'));
        assert!(detail.len() < 470);

        let empty = format_http_error_detail("search", "WEB_REMIX", 429, None, b"   \n\t ");
        assert_eq!(empty, "search [WEB_REMIX] HTTP 429");
    }

    #[test]
    fn detects_bot_check_errors_and_escalates_cooldown() {
        assert!(InnerTube::is_bot_check_error(
            "Sign in to confirm you're not a bot"
        ));
        assert!(InnerTube::is_bot_check_error(
            "YouTube is checking this isn't a bot. Wait a moment."
        ));
        assert!(!InnerTube::is_bot_check_error(
            "YouTube answered with an error (403)."
        ));
        assert!(!InnerTube::is_bot_check_error("Network error: timed out"));

        let it = InnerTube::new();
        assert!(it.bot_cooldown_remaining().is_none());
        assert_eq!(it.record_bot_check(), Duration::from_secs(45));
        assert!(it.bot_cooldown_remaining().is_some());
        assert_eq!(it.record_bot_check(), Duration::from_secs(90));
        assert_eq!(it.record_bot_check(), Duration::from_secs(180));
        assert_eq!(it.record_bot_check(), Duration::from_secs(180));
        it.clear_bot_cooldown();
        assert!(it.bot_cooldown_remaining().is_none());
    }

    #[tokio::test]
    async fn stream_with_quality_short_circuits_during_bot_cooldown_without_escalating() {
        let it = InnerTube::new();
        it.record_bot_check();
        let before = it.bot_cooldown_remaining().expect("cooldown active");

        let err = it
            .stream_with_quality("dQw4w9WgXcQ", false, None)
            .await
            .expect_err("must short-circuit during cooldown");
        assert!(
            InnerTube::is_bot_check_error(&err),
            "unexpected error: {err}"
        );
        assert!(err.contains("Wait "));

        // must not bump cooldown from 45s -> 90s while merely short-circuiting
        let after = it.bot_cooldown_remaining().expect("cooldown still active");
        assert!(after <= before + Duration::from_secs(1));
    }

    #[tokio::test]
    async fn stream_with_quality_short_circuits_during_partial_stream_cooldown() {
        let it = InnerTube::new();
        let id = "8SpA_EOgi9E";
        assert_eq!(
            it.record_partial_stream(id),
            Duration::from_secs(PARTIAL_STREAM_COOLDOWN_SECS)
        );

        let err = it
            .stream_with_quality(id, false, None)
            .await
            .expect_err("must short-circuit during partial-stream cooldown");
        assert!(
            err.contains("only served the start of this song recently"),
            "unexpected error: {err}"
        );
        assert!(err.contains("Wait "));

        it.clear_partial_stream_cooldown(id);
        assert!(it.partial_stream_cooldown_remaining(id).is_none());
    }

    #[tokio::test]
    async fn ip_family_flips_bidirectionally_and_respects_cooldown() {
        let it = InnerTube::new();
        assert_eq!(it.active_ip_family(), IpFamily::Auto);
        assert_eq!(it.next_alternate_family(), None);

        if let Ok(mut guard) = it.ip_family.lock() {
            guard.last_player_family = Some(IpFamily::V6);
        }
        assert_eq!(it.next_alternate_family(), Some(IpFamily::V4));

        it.switch_ip_family(IpFamily::V4).await;
        assert_eq!(it.active_ip_family(), IpFamily::V4);
        assert_eq!(it.next_alternate_family(), Some(IpFamily::V6));

        it.recover().await;
        assert_eq!(it.active_ip_family(), IpFamily::V4);

        if let Ok(mut guard) = it.ip_family.lock() {
            guard.flip_cooldown_until = Some(std::time::Instant::now() + Duration::from_secs(60));
        }
        assert_eq!(it.next_alternate_family(), None);

        if let Ok(mut guard) = it.ip_family.lock() {
            guard.flip_cooldown_until = None;
        }
        assert_eq!(it.next_alternate_family(), Some(IpFamily::V6));
    }

    #[test]
    fn pick_best_music_video_id_prefers_omv_and_rejects_noise() {
        let mk = |id: &str, title: &str, artist: &str, dur: i64, mvt: Option<&str>| SongItem {
            id: id.into(),
            title: title.into(),
            artists: vec![ArtistRef {
                name: artist.into(),
                id: None,
            }],
            album: None,
            duration: Some(dur),
            thumbnail: String::new(),
            explicit: false,
            music_video_type: mvt.map(str::to_string),
            source: None,
        };
        let song = mk(
            "atv1",
            "Blinding Lights",
            "The Weeknd",
            200,
            Some("MUSIC_VIDEO_TYPE_ATV"),
        );
        let items = vec![
            YTItem::Song(mk(
                "teaser1",
                "Blinding Lights (Official Teaser)",
                "The Weeknd",
                35,
                Some("MUSIC_VIDEO_TYPE_OMV"),
            )),
            YTItem::Song(mk(
                "lyric1",
                "Blinding Lights (Official Lyric Video)",
                "The Weeknd",
                200,
                Some("MUSIC_VIDEO_TYPE_UGC"),
            )),
            YTItem::Song(mk(
                "live1",
                "Blinding Lights (Live)",
                "The Weeknd",
                210,
                Some("MUSIC_VIDEO_TYPE_OMV"),
            )),
            YTItem::Song(mk(
                "wrong1",
                "Blinding Lights",
                "Random Cover Band",
                200,
                Some("MUSIC_VIDEO_TYPE_OMV"),
            )),
            YTItem::Song(mk(
                "mv1",
                "The Weeknd - Blinding Lights (Official Music Video)",
                "TheWeekndVEVO",
                208,
                Some("MUSIC_VIDEO_TYPE_OMV"),
            )),
        ];
        assert_eq!(
            pick_best_music_video_id(&song, &items).as_deref(),
            Some("mv1")
        );

        let only_noise = vec![
            YTItem::Song(mk(
                "react1",
                "Blinding Lights (Reaction)",
                "Some Reactor",
                600,
                Some("MUSIC_VIDEO_TYPE_UGC"),
            )),
            YTItem::Song(mk(
                "cover1",
                "Blinding Lights (Cover)",
                "The Weeknd",
                200,
                Some("MUSIC_VIDEO_TYPE_UGC"),
            )),
        ];
        assert!(pick_best_music_video_id(&song, &only_noise).is_none());
    }

    #[test]
    fn strip_mv_noise_tags_handles_cjk_brackets_and_untyped_video_fallback() {
        assert_eq!(strip_mv_noise_tags("エミリア（CV：高橋李依）"), "エミリア");
        assert_eq!(
            strip_mv_noise_tags("Stay Alive「Regain」[Official]"),
            "Stay Alive"
        );
        assert!(is_youtube_video_id("yEnJ57zM12A"));
        assert!(!is_youtube_video_id("local:12345"));

        let untyped = SongItem {
            id: "yEnJ57zM12A".into(),
            title: "Stay Alive ~Regain~".into(),
            artists: vec![],
            album: None,
            duration: Some(294),
            thumbnail: String::new(),
            explicit: false,
            music_video_type: None,
            source: None,
        };
        assert_eq!(
            fallback_self_video_id(&untyped).as_deref(),
            Some("yEnJ57zM12A")
        );

        let local_same_len = SongItem {
            id: "local_12345".into(),
            source: Some("local".into()),
            ..untyped.clone()
        };
        assert!(fallback_self_video_id(&local_same_len).is_none());

        let atv = SongItem {
            music_video_type: Some("MUSIC_VIDEO_TYPE_ATV".into()),
            ..untyped
        };
        assert!(fallback_self_video_id(&atv).is_none());
    }

    #[tokio::test]
    async fn video_cache_serves_sd_hd_and_evicts_expired() {
        let it = InnerTube::new();
        let make = |h: u32| VideoStreamInfo {
            video_id: "vid12345678".into(),
            url: format!("https://example.com/{h}.mp4"),
            headers: HashMap::new(),
            width: if h == 720 { 1280 } else { 854 },
            height: h,
            fps: 30,
            init_range: Some((0, 700)),
            index_range: Some((701, 1400)),
            content_length: Some(1_000_000),
            duration: Some(180.0),
        };
        it.store_cached_video(
            "vid12345678",
            CachedVideo {
                sd: Some(make(480)),
                hd: Some(make(720)),
                expires_at_unix: 200,
            },
            100,
        )
        .await;
        assert_eq!(
            it.cached_video_stream("vid12345678", false, 150)
                .await
                .unwrap()
                .height,
            480
        );
        assert_eq!(
            it.cached_video_stream("vid12345678", true, 150)
                .await
                .unwrap()
                .height,
            720
        );
        assert!(it
            .cached_video_stream("vid12345678", true, 200)
            .await
            .is_none());
    }

    // a real song's link before and after playback starts fresh, the second asked anew and served over the new connections
    #[tokio::test]
    #[ignore]
    async fn live_stream_link_after_a_fresh_start() {
        let innertube = InnerTube::new();
        let id = "dQw4w9WgXcQ";
        innertube
            .stream(id, false)
            .await
            .expect("a link before starting fresh");
        assert!(innertube.cached_stream(id).await.is_some());
        innertube.recover().await;
        assert!(innertube.cached_stream(id).await.is_none());
        let info = innertube
            .stream(id, false)
            .await
            .expect("a link after starting fresh");
        let mut first_bytes = innertube
            .play_http()
            .get(&info.url)
            .header("Range", "bytes=0-1023");
        for (k, v) in &info.headers {
            first_bytes = first_bytes.header(k, v);
        }
        let answer = first_bytes.send().await.expect("the song's first bytes");
        assert_eq!(answer.status().as_u16(), 206);
    }

    #[tokio::test]
    #[ignore]
    async fn live_stream_auto_flips_ip_family_on_bot_check() {
        let innertube = InnerTube::new();
        let id = std::env::var("NATKI_LIVE_VIDEO_ID").unwrap_or_else(|_| "398aoauysgk".to_string());
        let before = innertube.active_ip_family();
        let info = innertube
            .stream(&id, false)
            .await
            .expect("stream after auto ip flip");
        let after = innertube.active_ip_family();
        let mut req = innertube
            .stream_http()
            .get(&info.url)
            .header("Range", "bytes=0-1023");
        for (k, v) in &info.headers {
            req = req.header(k, v);
        }
        let resp = req.send().await.expect("first bytes");
        println!(
            "video={id} before={before:?} after={after:?} remote={:?} codec={} status={}",
            resp.remote_addr(),
            info.codec,
            resp.status().as_u16()
        );
        assert_eq!(resp.status().as_u16(), 206);
    }

    #[test]
    fn url_bound_ip_family_parses_v4_v6_and_missing() {
        assert_eq!(
            InnerTube::url_bound_ip_family(
                "https://rr1.googlevideo.com/videoplayback?expire=1&ip=203.0.113.5&itag=140"
            ),
            Some(IpFamily::V4)
        );
        assert_eq!(
            InnerTube::url_bound_ip_family(
                "https://rr1.googlevideo.com/videoplayback?ip=2405%3A4802%3A1234%3A%3A1&itag=140"
            ),
            Some(IpFamily::V6)
        );
        assert_eq!(
            InnerTube::url_bound_ip_family("https://rr1.googlevideo.com/videoplayback?itag=140"),
            None
        );
    }

    #[test]
    fn auth_headers_never_attach_to_native_clients() {
        let auth = YouTubeSessionAuth {
            cookie: Some("SID=abc; SAPISID=xyz".into()),
            use_for_playback: true,
            use_for_browse: true,
            ..YouTubeSessionAuth::default()
        };
        assert!(!InnerTube::should_attach_auth(
            &YouTubeClient::VISION_OS,
            "player",
            &auth
        ));
        assert!(!InnerTube::should_attach_auth(
            &YouTubeClient::IPAD_OS,
            "player",
            &auth
        ));
        assert!(InnerTube::should_attach_auth(
            &YouTubeClient::WEB_REMIX,
            "player",
            &auth
        ));
        assert!(InnerTube::should_attach_auth(
            &YouTubeClient::WEB_REMIX,
            "browse",
            &auth
        ));
        assert!(!InnerTube::should_attach_auth(
            &YouTubeClient::WEB_REMIX,
            "visitor_id",
            &auth
        ));

        let playback_only = YouTubeSessionAuth {
            use_for_browse: false,
            ..auth
        };
        assert!(InnerTube::should_attach_auth(
            &YouTubeClient::WEB_REMIX,
            "player",
            &playback_only
        ));
        assert!(!InnerTube::should_attach_auth(
            &YouTubeClient::WEB_REMIX,
            "browse",
            &playback_only
        ));
    }

    #[tokio::test]
    async fn pinned_ip_family_disables_auto_flip() {
        let it = InnerTube::new();
        it.apply_network_config(YouTubeNetworkConfig {
            ip_family: IpFamily::V4,
            proxy: None,
            potoken_url: None,
        })
        .await
        .unwrap();
        assert_eq!(it.active_ip_family(), IpFamily::V4);
        assert_eq!(it.next_alternate_family(), None);
    }

    #[test]
    fn stream_client_order_includes_android_vr_and_honors_preferred() {
        let it = InnerTube::new();
        let order: Vec<&str> = it
            .stream_client_order()
            .into_iter()
            .map(|c| c.name)
            .collect();
        assert_eq!(order, vec!["VISIONOS", "ANDROID_VR", "IOS"]);

        *it.preferred_stream_client.lock().unwrap() = Some("ANDROID_VR");
        let order2: Vec<&str> = it
            .stream_client_order()
            .into_iter()
            .map(|c| c.name)
            .collect();
        assert_eq!(order2, vec!["ANDROID_VR", "VISIONOS", "IOS"]);
    }

    #[tokio::test]
    async fn potoken_url_enables_web_remix_in_guest_stream_order() {
        let it = InnerTube::new();
        it.apply_network_config(YouTubeNetworkConfig {
            ip_family: IpFamily::Auto,
            proxy: None,
            potoken_url: Some("http://127.0.0.1:4416".into()),
        })
        .await
        .unwrap();
        let order: Vec<&str> = it
            .stream_client_order()
            .into_iter()
            .map(|c| c.name)
            .collect();
        assert_eq!(order, vec!["VISIONOS", "WEB_REMIX", "ANDROID_VR", "IOS"]);
    }

    #[test]
    fn web_page_parsing_reads_live_version_player_path_and_signature_timestamp() {
        let html = r#"..."INNERTUBE_CLIENT_VERSION":"1.20261213.16.00","x":1,"jsUrl":"\/s\/player\/e03ac44d\/player_es6.vflset\/en_US\/base.js"..."#;
        let (version, js) = parse_web_page(html);
        assert_eq!(version.as_deref(), Some("1.20261213.16.00"));
        assert_eq!(
            js.as_deref(),
            Some("/s/player/e03ac44d/player_es6.vflset/en_US/base.js")
        );

        assert_eq!(
            parse_signature_timestamp("var a={signatureTimestamp:20802,b:1}"),
            Some(20802)
        );
        assert_eq!(parse_signature_timestamp("sts:20802"), Some(20802));
        assert_eq!(parse_signature_timestamp("no timestamp here"), None);
        assert_eq!(parse_web_page("<html></html>"), (None, None));
    }

    #[test]
    fn stream_client_order_demoting_moves_failed_client_to_back() {
        let it = InnerTube::new();
        let order: Vec<&str> = it
            .stream_client_order_demoting(Some("VISIONOS"))
            .into_iter()
            .map(|c| c.name)
            .collect();
        assert_eq!(order, vec!["ANDROID_VR", "IOS", "VISIONOS"]);

        let unchanged: Vec<&str> = it
            .stream_client_order_demoting(Some("MISSING"))
            .into_iter()
            .map(|c| c.name)
            .collect();
        assert_eq!(unchanged, vec!["VISIONOS", "ANDROID_VR", "IOS"]);
    }

    #[tokio::test]
    async fn stream_http_for_url_handles_v4_v6_and_proxy() {
        let it = InnerTube::new();
        let _ = it.stream_http_for_url(
            "https://rr1.googlevideo.com/videoplayback?ip=203.0.113.5&itag=140",
        );
        let _ = it.stream_http_for_url(
            "https://rr1.googlevideo.com/videoplayback?ip=2405%3A4802%3A1234%3A%3A1&itag=140",
        );
        let _ = it.stream_http_for_url("https://rr1.googlevideo.com/videoplayback?itag=140");

        // With an active proxy, stream_http_for_url falls back to the proxied client cleanly.
        it.apply_network_config(YouTubeNetworkConfig {
            ip_family: IpFamily::Auto,
            proxy: Some(ProxyConfig {
                enabled: true,
                scheme: crate::youtube::session::ProxyScheme::Http,
                host_port: "127.0.0.1:8888".into(),
                username: String::new(),
                password: String::new(),
            }),
            potoken_url: None,
        })
        .await
        .unwrap();
        let _ = it.stream_http_for_url(
            "https://rr1.googlevideo.com/videoplayback?ip=203.0.113.5&itag=140",
        );
    }

    #[test]
    fn pick_stream_matching_prefers_exact_content_length_and_codec() {
        let it = InnerTube::new();
        let raw = r#"{
            "streamingData": {
                "expiresInSeconds": "21600",
                "adaptiveFormats": [
                    {
                        "url": "https://rr1.googlevideo.com/aac-small",
                        "mimeType": "audio/mp4; codecs=\"mp4a.40.2\"",
                        "bitrate": 128000,
                        "contentLength": "3000000",
                        "audioSampleRate": "44100"
                    },
                    {
                        "url": "https://rr1.googlevideo.com/aac-big",
                        "mimeType": "audio/mp4; codecs=\"mp4a.40.2\"",
                        "bitrate": 256000,
                        "contentLength": "5000000",
                        "audioSampleRate": "44100"
                    },
                    {
                        "url": "https://rr1.googlevideo.com/opus",
                        "mimeType": "audio/webm; codecs=\"opus\"",
                        "bitrate": 160000,
                        "contentLength": "3000000",
                        "audioSampleRate": "48000"
                    }
                ]
            }
        }"#;
        let json = Json::from_str(raw).expect("valid json");

        let (aac, size, _) = it
            .pick_stream_matching(
                &json,
                &YouTubeClient::ANDROID_VR,
                true,
                None,
                "vid1",
                0,
                Some(StreamMatch {
                    expected_total: Some(3_000_000),
                    expected_codec: Some("AAC"),
                }),
            )
            .expect("matching AAC stream");
        assert_eq!(aac.url, "https://rr1.googlevideo.com/aac-small");
        assert_eq!(aac.codec, "AAC");
        assert_eq!(aac.client_name, Some("ANDROID_VR"));
        assert_eq!(size, Some(3_000_000));

        let (opus, _, _) = it
            .pick_stream_matching(
                &json,
                &YouTubeClient::VISION_OS,
                true,
                None,
                "vid1",
                0,
                Some(StreamMatch {
                    expected_total: Some(3_000_000),
                    expected_codec: Some("Opus"),
                }),
            )
            .expect("matching Opus stream");
        assert_eq!(opus.url, "https://rr1.googlevideo.com/opus");
        assert_eq!(opus.codec, "Opus");
        assert_eq!(opus.client_name, Some("VISIONOS"));

        assert!(it
            .pick_stream_matching(
                &json,
                &YouTubeClient::VISION_OS,
                true,
                None,
                "vid1",
                0,
                Some(StreamMatch {
                    expected_total: Some(9_999_999),
                    expected_codec: Some("AAC"),
                }),
            )
            .is_none());
    }

    #[tokio::test]
    async fn web_remix_resolves_ciphered_stream_and_n_parameter() {
        let it = InnerTube::new();
        let cipher = Arc::new(PlayerCipher::from_player_js(
            r#"
var helpers={reverse:function(a){a.reverse();},drop:function(a){a.splice(0,1);}};
var sigFn=function(a){a=a.split("");helpers.reverse(a);helpers.drop(a);return a.join("");};
function wire(a,c){a.set("alr","yes");c&&(c=sigFn(decodeURIComponent(c)));}
var nTransform=function(a){return a.split("").reverse().join("")+"_ok";};
function nWire(a){var b;if((b=a.get("n"))&&(b=nTransform(b),a.set("n",b))){}}
"#,
        ));
        assert!(cipher.has_sig());
        assert!(cipher.has_n());
        *it.web_config.write().await = Some(CachedWebConfig {
            config: WebPlayerConfig::default(),
            cipher: Some(cipher),
            valid_until: std::time::Instant::now() + Duration::from_secs(60),
        });

        let response = Json::from_str(
            r#"{
                "streamingData": {
                    "adaptiveFormats": [{
                        "signatureCipher": "s=12345&sp=sig&url=https%3A%2F%2Frr1.googlevideo.com%2Fvideoplayback%3Fitag%3D140%26n%3Dabcd",
                        "mimeType": "audio/mp4; codecs=\"mp4a.40.2\"",
                        "bitrate": 128000,
                        "contentLength": "3000000"
                    }]
                }
            }"#,
        )
        .expect("valid player response");
        let (stream, _, _) = it
            .pick_stream_async(
                &response,
                &YouTubeClient::WEB_REMIX,
                true,
                None,
                "vid1",
                0,
                None,
                None,
            )
            .await
            .expect("cipher decode")
            .expect("ciphered stream");
        let resolved = url::Url::parse(&stream.url).expect("resolved stream URL");
        let query: HashMap<_, _> = resolved.query_pairs().into_owned().collect();
        assert_eq!(query.get("sig").map(String::as_str), Some("4321"));
        assert_eq!(query.get("n").map(String::as_str), Some("dcba_ok"));
    }

    #[tokio::test]
    async fn network_or_auth_change_clears_bot_cooldown() {
        let it = InnerTube::new();
        it.record_bot_check();
        assert!(it.bot_cooldown_remaining().is_some());

        it.apply_network_config(YouTubeNetworkConfig {
            ip_family: IpFamily::V4,
            proxy: None,
            potoken_url: None,
        })
        .await
        .unwrap();
        assert!(it.bot_cooldown_remaining().is_none());

        it.record_bot_check();
        assert!(it.bot_cooldown_remaining().is_some());

        it.set_session_auth(YouTubeSessionAuth {
            cookie: Some("SID=a; SAPISID=b".into()),
            use_for_playback: true,
            ..YouTubeSessionAuth::default()
        })
        .await;
        assert!(it.bot_cooldown_remaining().is_none());
    }

    #[test]
    fn record_bot_check_error_appends_wait_seconds() {
        let it = InnerTube::new();
        let e1 = it.record_bot_check_error("VISIONOS: Sign in to confirm you’re not a bot".into());
        assert_eq!(
            crate::youtube::session::classify_stream_error_kind(&e1),
            crate::youtube::session::StreamErrorKind::BotCheck {
                cooldown_secs: Some(45),
                both_ip_blocked: false,
            }
        );
        let e2 = it.record_bot_check_error("VISIONOS: Sign in to confirm you're not a bot".into());
        assert_eq!(
            crate::youtube::session::classify_stream_error_kind(&e2),
            crate::youtube::session::StreamErrorKind::BotCheck {
                cooldown_secs: Some(90),
                both_ip_blocked: false,
            }
        );
    }

    #[test]
    fn normalize_data_sync_id_and_append_pot_work() {
        assert_eq!(
            normalize_data_sync_id("12345||67890"),
            Some("12345".to_string())
        );
        assert_eq!(normalize_data_sync_id("  abc  "), Some("abc".to_string()));
        assert_eq!(normalize_data_sync_id("   "), None);
        assert_eq!(normalize_data_sync_id("||rest"), None);

        let base = "https://rr1.googlevideo.com/videoplayback?itag=140&n=abc";
        let with_pot = append_pot_query_param(base, "my_pot_123");
        let parsed = url::Url::parse(&with_pot).unwrap();
        let map: HashMap<_, _> = parsed.query_pairs().into_owned().collect();
        assert_eq!(map.get("pot").map(String::as_str), Some("my_pot_123"));
        // Preserves existing pot param
        let existing = "https://rr1.googlevideo.com/videoplayback?itag=140&pot=already";
        assert_eq!(append_pot_query_param(existing, "new_pot"), existing);
    }

    #[tokio::test]
    async fn auth_and_potoken_put_web_remix_first() {
        let it = InnerTube::new();
        it.set_session_auth(YouTubeSessionAuth {
            cookie: Some("SID=a; SAPISID=b".into()),
            use_for_playback: true,
            ..YouTubeSessionAuth::default()
        })
        .await;
        it.apply_network_config(YouTubeNetworkConfig {
            ip_family: IpFamily::Auto,
            proxy: None,
            potoken_url: Some("http://127.0.0.1:4416".into()),
        })
        .await
        .unwrap();
        let order: Vec<&str> = it
            .stream_client_order()
            .into_iter()
            .map(|c| c.name)
            .collect();
        assert_eq!(order, vec!["WEB_REMIX", "VISIONOS", "ANDROID_VR", "IOS"]);
    }

    #[test]
    fn mixed_bot_check_and_partial_403_does_not_trigger_bot_cooldown() {
        let err = ClientTryError {
            message: "VISIONOS: Sign in to confirm you're not a bot | WEB_REMIX: only serves the start of the song (HTTP 403)".into(),
            partial_message: Some("WEB_REMIX: only serves the start of the song (HTTP 403)".into()),
            partial_hits: 1,
            anon_bot_check_hits: 1,
            auth_bot_check_hits: 0,
        };
        assert!(err.has_bot_check());
        assert!(!err.should_record_bot_cooldown());
        let facing = err.user_facing_error();
        assert!(!InnerTube::is_bot_check_error(&facing));
        assert!(facing.contains("HTTP 403"));
    }

    #[tokio::test]
    async fn anon_bot_cooldown_does_not_short_circuit_signed_in_playback() {
        let it = InnerTube::new();
        it.record_bot_check();
        assert!(it.stream_short_circuit_cooldown().is_some());

        it.set_session_auth(YouTubeSessionAuth {
            cookie: Some("SID=a; SAPISID=b".into()),
            use_for_playback: true,
            ..YouTubeSessionAuth::default()
        })
        .await;
        // set_session_auth clears cooldowns, so re-record an anonymous bot-check
        it.record_bot_check();
        assert!(it.bot_cooldown_remaining().is_some());
        assert!(it.auth_bot_cooldown_remaining().is_none());
        assert!(it.stream_short_circuit_cooldown().is_none());

        it.record_auth_bot_check();
        assert!(it.stream_short_circuit_cooldown().is_some());

        it.clear_bot_cooldown();
        assert!(it.bot_cooldown_remaining().is_none());
        assert!(it.auth_bot_cooldown_remaining().is_none());
        assert!(it.stream_short_circuit_cooldown().is_none());
    }

    #[tokio::test]
    async fn finalize_try_error_scopes_cooldown_to_anon_vs_auth_and_clears_stale_playability() {
        let it = InnerTube::new();

        let partial_err = ClientTryError {
            message: "VISIONOS: only serves the start of the song (HTTP 403)".into(),
            partial_message: Some("VISIONOS: only serves the start of the song (HTTP 403)".into()),
            partial_hits: 1,
            anon_bot_check_hits: 0,
            auth_bot_check_hits: 0,
        };
        let msg = it.finalize_try_error("AS4niFBHyDY", partial_err);
        assert!(msg.contains("HTTP 403"));
        assert!(it.bot_cooldown_remaining().is_none());
        assert!(it.auth_bot_cooldown_remaining().is_none());
        assert!(it.partial_stream_cooldown_remaining("AS4niFBHyDY").is_some());

        let anon_err = ClientTryError {
            message: "ANDROID_VR: Sign in to confirm you're not a bot".into(),
            partial_message: None,
            partial_hits: 0,
            anon_bot_check_hits: 1,
            auth_bot_check_hits: 0,
        };
        let msg = it.finalize_try_error("VJhN9D4SM_c", anon_err);
        assert!(msg.contains("Wait "));
        assert!(it.bot_cooldown_remaining().is_some());
        assert!(it.auth_bot_cooldown_remaining().is_none());

        // Simulate stale playability from an earlier song, then hit early cooldown return
        if let Ok(mut guard) = it.last_playability.lock() {
            *guard = Some("WEB_REMIX status=UNPLAYABLE reason=Some(\"Video unavailable\")".into());
        }
        let err = it
            .stream_with_quality("VJhN9D4SM_c", false, None)
            .await
            .expect_err("guest should short-circuit on anon bot cooldown");
        assert!(InnerTube::is_bot_check_error(&err));
        assert!(it.take_last_playability().is_none());

        it.clear_bot_cooldown();
        let auth_err = ClientTryError {
            message: "WEB_REMIX: Sign in to confirm you're not a bot".into(),
            partial_message: None,
            partial_hits: 0,
            anon_bot_check_hits: 0,
            auth_bot_check_hits: 1,
        };
        let msg = it.finalize_try_error("VJhN9D4SM_c", auth_err);
        assert!(msg.contains("Wait "));
        assert!(it.auth_bot_cooldown_remaining().is_some());
        assert!(it.bot_cooldown_remaining().is_none());
    }

    #[tokio::test]
    async fn builtin_potoken_provider_caches_deduplicates_and_puts_signed_in_web_remix_first() {
        use crate::youtube::potoken::PoTokenMintResult;
        use std::sync::atomic::AtomicUsize;

        let calls = Arc::new(AtomicUsize::new(0));
        let calls_ref = calls.clone();
        let it = InnerTube::new();
        it.set_builtin_potoken_provider(Arc::new(move |spec| {
            let calls_ref = calls_ref.clone();
            Box::pin(async move {
                let n = calls_ref.fetch_add(1, Ordering::SeqCst) + 1;
                tokio::time::sleep(Duration::from_millis(20)).await;
                Ok(PoTokenMintResult {
                    po_token: format!("pot_{n}_{}", spec.content_binding),
                    ttl_secs: 3600,
                })
            })
        }));

        assert!(it.has_builtin_potoken());
        let guest_order: Vec<&str> = it
            .stream_client_order()
            .into_iter()
            .map(|c| c.name)
            .collect();
        assert_eq!(guest_order, vec!["VISIONOS", "ANDROID_VR", "WEB_REMIX", "IOS"]);

        it.set_session_auth(YouTubeSessionAuth {
            cookie: Some("SID=a; SAPISID=b".into()),
            use_for_playback: true,
            ..YouTubeSessionAuth::default()
        })
        .await;
        let auth_order: Vec<&str> = it
            .stream_client_order()
            .into_iter()
            .map(|c| c.name)
            .collect();
        assert_eq!(auth_order, vec!["WEB_REMIX", "VISIONOS", "ANDROID_VR", "IOS"]);

        let (a, b) = tokio::join!(
            it.fetch_potoken(Some("bind_1")),
            it.fetch_potoken(Some("bind_1"))
        );
        assert_eq!(a.as_ref().map(|x| x.0.as_str()), Some("pot_1_bind_1"));
        assert_eq!(b.as_ref().map(|x| x.0.as_str()), Some("pot_1_bind_1"));
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        // Third call hits cache
        let c = it.fetch_potoken(Some("bind_1")).await;
        assert_eq!(c.as_ref().map(|x| x.0.as_str()), Some("pot_1_bind_1"));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn builtin_potoken_failure_sets_cooldown_and_resets_on_session_reset() {
        use std::sync::atomic::AtomicUsize;

        let calls = Arc::new(AtomicUsize::new(0));
        let calls_ref = calls.clone();
        let it = InnerTube::new();
        it.set_builtin_potoken_provider(Arc::new(move |_| {
            let calls_ref = calls_ref.clone();
            Box::pin(async move {
                calls_ref.fetch_add(1, Ordering::SeqCst);
                Err("simulated failure".to_string())
            })
        }));

        assert!(it.fetch_potoken(Some("bind_fail")).await.is_none());
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        // Immediate retry is suppressed by cooldown
        assert!(it.fetch_potoken(Some("bind_fail")).await.is_none());
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        it.reset_session().await;
        assert!(it.fetch_potoken(Some("bind_fail")).await.is_none());
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }
}
