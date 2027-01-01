mod browse;
mod captions;
mod cooldown;
mod identity;
mod network;
mod phone;
mod searching;
mod streams;
mod videos;
#[cfg(test)]
mod tests;

use crate::youtube::cipher::PlayerCipher;
use crate::youtube::client::YouTubeClient;
use crate::youtube::json::Json;
use crate::youtube::models::*;
use crate::youtube::potoken::{BuiltinPoTokenFn, PoTokenMintSpec, BUILTIN_POTOKEN_FAIL_COOLDOWN_SECS};
#[cfg(feature = "desktop")]
use crate::youtube::proxy;
use crate::youtube::renderers;
use crate::youtube::search::{self, Candidate, ParsedYouTubeUrl};
use crate::youtube::session::{
    describe_reqwest_error, load_persisted_session, parse_potoken_endpoint, parse_retry_after_secs,
    sapisidhash_authorization_for_cookie, save_persisted_session, CachedPoToken, PersistedYouTubeSession, ProxyConfig, YouTubeLocale,
    YouTubeNetworkConfig, YouTubeSessionAuth, POTOKEN_TTL_SECS, SESSION_STORE_FILE,
};
use crate::youtube::transport::{ApiAnswer, ApiRequest, SendFn};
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
    network_error: bool,
}

impl ClientTryError {
    fn has_bot_check(&self) -> bool {
        self.anon_bot_check_hits > 0 || self.auth_bot_check_hits > 0
    }

    // youtube gave links that stop after the start, which comes and goes with the visitor it handed out
    fn half_served(&self) -> bool {
        self.partial_hits > 0 && !self.has_bot_check()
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

// what one round over the clients has run into so far, and so which of the rest are still worth asking
#[derive(Default)]
struct ClientTally {
    reasons: Vec<String>,
    partial_reasons: Vec<String>,
    anon_bot_check_hits: usize,
    auth_bot_check_hits: usize,
    network_error: bool,
    skip_non_auth: bool,
    // hosts that let a call time out, where another client would only wait just as long
    silent_hosts: Vec<&'static str>,
}

impl ClientTally {
    fn skips(&self, client: &YouTubeClient) -> bool {
        (self.skip_non_auth && !client.send_origin_headers)
            || self.silent_hosts.contains(&client.api_origin)
    }

    fn failed(&mut self, client: &YouTubeClient, detail: &str) {
        self.reasons.push(format!("{}: {detail}", client.name));
    }

    fn only_partial(&mut self, client: &YouTubeClient, detail: &str) {
        self.failed(client, detail);
        self.partial_reasons
            .push(format!("{}: {detail}", client.name));
    }

    // takes note of a refused player call and says whether to stop instead of asking the clients still left
    fn refused(
        &mut self,
        client: &YouTubeClient,
        with_auth: bool,
        reason: &str,
        left: &[YouTubeClient],
        other_network_ready: bool,
    ) -> bool {
        self.failed(client, reason);
        if InnerTube::is_transport_network_error(reason) {
            self.network_error = true;
            if InnerTube::is_network_timeout(reason) {
                self.silent_hosts.push(client.api_origin);
                // the other ip family answers sooner than waiting out every host on this one
                return other_network_ready;
            }
            return false;
        }
        if !InnerTube::is_bot_check_error(reason) {
            return false;
        }
        if with_auth {
            self.auth_bot_check_hits += 1;
        } else {
            self.anon_bot_check_hits += 1;
        }
        // stop probing non-auth clients on bot-check; only allow signed-in WEB_REMIX if still ahead
        if !client.send_origin_headers && left.iter().any(|c| c.send_origin_headers) {
            self.skip_non_auth = true;
            return false;
        }
        true
    }

    fn into_error(self, nothing_tried: &str) -> ClientTryError {
        ClientTryError {
            message: if self.reasons.is_empty() {
                nothing_tried.to_string()
            } else {
                self.reasons.join(" | ")
            },
            partial_hits: self.partial_reasons.len(),
            partial_message: (!self.partial_reasons.is_empty())
                .then(|| self.partial_reasons.join(" | ")),
            anon_bot_check_hits: self.anon_bot_check_hits,
            auth_bot_check_hits: self.auth_bot_check_hits,
            network_error: self.network_error,
        }
    }
}

const BOT_COOLDOWN_SECS: [u64; 3] = [45, 90, 180];
const PARTIAL_STREAM_COOLDOWN_SECS: u64 = 60;
const IP_FLIP_COOLDOWN_SECS: u64 = 300;
// a dropped connection says nothing lasting about the other ip family, so it's only left alone briefly
const NETWORK_FLIP_COOLDOWN_SECS: u64 = 60;
// past this the backend's own time limit would cut one more round short
const NETWORK_RETRY_BUDGET: Duration = Duration::from_secs(12);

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
    // the family a song last really played over
    played_over: Option<IpFamily>,
    flip_cooldown_until: Option<std::time::Instant>,
    // kept apart so a flaky connection never takes away the flip that gets past a bot check
    network_flip_cooldown_until: Option<std::time::Instant>,
}

impl Default for IpFamilyState {
    fn default() -> Self {
        Self {
            pinned: IpFamily::Auto,
            active: IpFamily::Auto,
            last_player_family: None,
            played_over: None,
            flip_cooldown_until: None,
            network_flip_cooldown_until: None,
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

// whose player opens the links, they don't take the same ones
#[derive(Clone)]
enum Player {
    Desktop,
    // the phone app also sends every request to youtube itself
    Phone(SendFn),
}

pub struct InnerTube {
    pub http: Client,
    player: Player,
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
    // the video each song turned out to have, or that it has none, so coming back to a song doesn't look again
    found_videos: std::sync::Mutex<HashMap<String, Option<String>>>,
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

// who youtube takes a request to be from
struct AskAs<'s> {
    visitor: Option<&'s str>,
    auth: Option<&'s YouTubeSessionAuth>,
}

impl InnerTube {
    pub fn new() -> Arc<Self> {
        Self::for_player(Player::Desktop)
    }

    // the phone's player prefers opus and can open hls, and send carries the requests
    pub fn for_phone(send: SendFn) -> Arc<Self> {
        Self::for_player(Player::Phone(send))
    }

    fn for_player(player: Player) -> Arc<Self> {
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
            player,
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
            found_videos: std::sync::Mutex::new(HashMap::new()),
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
        let visitor = self.try_visitor_for(client).await?;
        let auth = self.auth.read().map(|a| a.clone()).unwrap_or_default();
        let use_auth = Self::should_attach_auth(client, endpoint, &auth);
        match self
            .post_inner_with_auth(http, endpoint, client, body.clone(), query, AskAs { visitor: visitor.as_deref(), auth: use_auth.then_some(&auth) })
            .await
        {
            Err(err) if use_auth && err == "YouTube answered with an error (401)." => {
                self.auth_expired.store(true, Ordering::Release);
                self.post_inner_with_auth(http, endpoint, client, body, query, AskAs { visitor: visitor.as_deref(), auth: None })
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
        self.post_inner_with_auth(http, endpoint, client, body, query, AskAs { visitor, auth: None })
            .await
    }

    async fn post_inner_with_auth(&self, http: &Client, endpoint: &str, client: &YouTubeClient, mut body: Value, query: &[(&str, &str)], who: AskAs<'_>) -> Result<Json, String> {
        let AskAs { visitor, auth } = who;
        let mut url = format!(
            "{}/youtubei/v1/{}?prettyPrint=false",
            client.api_origin, endpoint
        );
        for (k, v) in query {
            let encoded_v: String = url::form_urlencoded::byte_serialize(v.as_bytes()).collect();
            url.push_str(&format!("&{}={}", k, encoded_v));
        }

        let locale = self.locale_for(endpoint);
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

        let answer = self
            .exchange(req.json(&body), self.active_ip_family())
            .await
            .map_err(|e| format!("Network error: {e}"))?;

        if endpoint == "player" && answer.family.is_some() {
            if let Ok(mut guard) = self.ip_family.lock() {
                guard.last_player_family = answer.family;
            }
        }

        let status = answer.status;
        if !(200..300).contains(&status) {
            let retry_after = answer.retry_after;
            let parsed_wait = retry_after.as_deref().and_then(parse_retry_after_secs);
            if matches!(status, 429 | 503) {
                if let Some(secs) = parsed_wait {
                    if let Ok(mut guard) = self.last_retry_after.lock() {
                        *guard = Some(secs);
                    }
                }
            }
            let detail = format_http_error_detail(
                endpoint,
                client.name,
                status,
                retry_after.as_deref(),
                &answer.body,
            );
            if let Ok(mut guard) = self.last_http_error.lock() {
                *guard = Some(detail);
            }
            if status == 429 {
                if let Some(secs) = parsed_wait {
                    return Err(format!(
                        "YouTube answered with an error (429). Wait {secs}s."
                    ));
                }
            }
            return Err(format!(
                "YouTube answered with an error ({status})."
            ));
        }
        Json::from_slice(&answer.body)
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

// words for something other than the song's own video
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
    "instrumental",
    "acoustic",
];

// what a video is called on youtube itself and who posted it. youtube music lists some strangers' lyric videos as the artist's
// own, under the song's clean title
pub(super) struct PostedAs {
    title: String,
    channel: String,
}

impl PostedAs {
    // youtube makes these itself, a song over its cover, and puts them on a channel of their own
    fn is_art_track(&self) -> bool {
        self.channel.ends_with(" - Topic")
    }
}

// lobster 2.0 and part 2 are other songs than the one they're named after
fn names_song(posted: &str, song: &str) -> bool {
    let (posted, song) = (search::search_words(posted), search::search_words(song));
    !song.is_empty()
        && posted.windows(song.len()).enumerate().any(|(i, words)| {
            let next = posted.get(i + song.len()).map(String::as_str).unwrap_or("");
            words == song && !matches!(next, "pt" | "part") && (next.is_empty() || !next.chars().all(|c| c.is_ascii_digit()))
        })
}

// how sure it is that this is the song's real video, none when it isn't. the artist's channel comes first, and another one,
// like a label's, has to call it official
fn realness(song: &SongItem, posted: &PostedAs) -> Option<u8> {
    let says = |words: &[&str]| words.iter().any(|w| search::has_whole_word(&posted.title, w));
    let title = song.title.trim();
    let bare = strip_mv_noise_tags(title);
    // a title in two languages, 違う曲にしようよ - Flow Different, may be posted under either
    let named = [title, bare.as_str()].into_iter().chain(bare.split(" - ")).any(|part| names_song(&posted.title, part));
    // a remix has no use for the plain song's video either
    let another_kind = MV_REJECT_WORDS.iter().any(|w| says(&[w]) != search::has_whole_word(title, w));
    if !named || another_kind {
        return None;
    }
    let joined = |name: &str| name.split_whitespace().collect::<String>();
    let channel = clean_channel_name(&posted.channel);
    let by_artist = split_artists(&song.artist_names()).iter().any(|a| joined(a) == joined(&channel) || search::has_whole_word(&channel, a));
    let video = says(&["official video", "music video", "mv", "m v", "pv"]);
    match (by_artist, video) {
        (true, true) => Some(3),
        (true, false) => Some(2),
        (false, true) => Some(1),
        (false, false) => (says(&["official", "公式", "官方"]) && !says(&["audio"])).then_some(0),
    }
}

// the first of the surest ones. a video youtube wouldn't tell about is only taken when nothing better turned up
fn pick_real(song: &SongItem, posted: Vec<(String, Option<PostedAs>)>) -> Option<String> {
    let mut best: Option<(u8, String)> = None;
    let mut unknown = None;
    for (id, posted) in posted {
        match posted {
            Some(posted) => {
                if let Some(sure) = realness(song, &posted).filter(|sure| best.as_ref().is_none_or(|(had, _)| sure > had)) {
                    best = Some((sure, id));
                }
            }
            None => unknown = unknown.or(Some(id)),
        }
    }
    best.map(|(_, id)| id).or(unknown)
}

// likely videos for a song, the best match first
pub(crate) fn rank_music_videos(song: &SongItem, items: &[YTItem]) -> Vec<String> {

    let want_title = fold_match(&song.title);
    if want_title.is_empty() {
        return Vec::new();
    }
    let artist = song.artist_names();
    let want_artists: Vec<String> = split_artists(&artist);
    let primary_artist = want_artists.first().map(String::as_str).unwrap_or("");
    let want_title_words: HashSet<&str> = want_title.split_whitespace().collect();

    let mut ranked: Vec<(f32, String)> = Vec::new();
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
        // anyone can put the singer's name in a title, so an ordinary upload only counts from the artist's own channel. a
        // stranger's is a cover, a game or a still picture, and the song's cover art is better than that
        let by_anyone = cand.music_video_type.as_deref() == Some("MUSIC_VIDEO_TYPE_UGC");
        let channel_hint = channel_hint.filter(|_| !by_anyone);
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

        if score >= 0.55 {
            ranked.push((score, cand.id.clone()));
        }
    }

    ranked.sort_by(|a, b| b.0.total_cmp(&a.0));
    ranked.into_iter().map(|(_, id)| id).collect()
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
