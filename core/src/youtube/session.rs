// YouTube session state: system locale, optional account auth, network/proxy settings,
// and persistent guest visitorData cache (YouTubeSession.json).

use crate::storage::{self, WriteOptions};
use crate::youtube::innertube::IpFamily;
use ring::digest;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::Path;

pub const SESSION_STORE_FILE: &str = "YouTubeSession.json";
pub const SESSION_TTL_SECS: i64 = 7 * 24 * 3600;
pub const POTOKEN_TTL_SECS: i64 = 3600;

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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CachedPoToken {
    pub po_token: String,
    pub visitor_data: Option<String>,
    pub content_binding: Option<String>,
    pub expires_at_unix: i64,
}

/// Validates and normalizes a local/remote PoToken server URL (e.g. `http://127.0.0.1:4416` -> `.../get_pot`).
pub fn parse_potoken_endpoint(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err("PoToken server URL is empty.".to_string());
    }
    if !(trimmed.starts_with("http://") || trimmed.starts_with("https://")) {
        return Err("PoToken server URL must start with http:// or https://.".to_string());
    }
    let url = reqwest::Url::parse(trimmed).map_err(|e| format!("Invalid PoToken URL: {e}"))?;
    if url.host_str().is_none_or(|h| h.is_empty()) {
        return Err("PoToken server URL is missing a host.".to_string());
    }
    let normalized = if trimmed.ends_with("/get_pot") {
        trimmed.to_string()
    } else {
        format!("{trimmed}/get_pot")
    };
    Ok(normalized)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YouTubeLocale {
    pub gl: String,
    pub hl: String,
    pub utc_offset_minutes: i32,
}

impl YouTubeLocale {
    pub fn default_us() -> Self {
        Self {
            gl: "US".to_string(),
            hl: "en".to_string(),
            utc_offset_minutes: 0,
        }
    }

    pub fn from_system() -> Self {
        let raw = std::env::var("LC_ALL")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| std::env::var("LC_MESSAGES").ok().filter(|s| !s.trim().is_empty()))
            .or_else(|| std::env::var("LANG").ok().filter(|s| !s.trim().is_empty()))
            .unwrap_or_default();
        let utc_offset_minutes = chrono::Local::now().offset().local_minus_utc() / 60;
        Self::parse(&raw, utc_offset_minutes)
    }

    pub fn parse(raw_locale: &str, utc_offset_minutes: i32) -> Self {
        let cleaned = raw_locale
            .split('.')
            .next()
            .unwrap_or("")
            .split('@')
            .next()
            .unwrap_or("")
            .trim();
        let upper = cleaned.to_ascii_uppercase();
        if cleaned.is_empty() || upper == "C" || upper == "POSIX" {
            return Self {
                gl: "US".to_string(),
                hl: "en".to_string(),
                utc_offset_minutes,
            };
        }
        let mut parts = cleaned.split(['_', '-']).filter(|p| !p.is_empty());
        let lang = parts.next().unwrap_or("en").to_ascii_lowercase();
        let region = parts
            .next()
            .filter(|r| r.len() == 2 && r.chars().all(|c| c.is_ascii_alphabetic()))
            .map(|r| r.to_ascii_uppercase());
        let hl = if (2..=3).contains(&lang.len()) && lang.chars().all(|c| c.is_ascii_alphabetic()) {
            lang
        } else {
            "en".to_string()
        };
        let gl = region.unwrap_or_else(|| "US".to_string());
        Self { gl, hl, utc_offset_minutes }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YouTubeSessionAuth {
    pub cookie: Option<String>,
    pub auth_user: String,
    pub visitor_data: Option<String>,
    pub data_sync_id: Option<String>,
    pub page_id: Option<String>,
    pub use_for_playback: bool,
    pub use_for_browse: bool,
}

impl Default for YouTubeSessionAuth {
    fn default() -> Self {
        Self {
            cookie: None,
            auth_user: "0".to_string(),
            visitor_data: None,
            data_sync_id: None,
            page_id: None,
            use_for_playback: false,
            use_for_browse: false,
        }
    }
}

impl YouTubeSessionAuth {
    pub fn has_cookie(&self) -> bool {
        self.cookie
            .as_deref()
            .is_some_and(|c| extract_sapisid(c).is_some())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProxyScheme {
    #[default]
    Http,
    Socks5,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub scheme: ProxyScheme,
    #[serde(default)]
    pub host_port: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: String,
}

impl ProxyConfig {
    /// Parses `host:port`, `[::1]:1080`, or pasted `http://user:pass@host:port/` into `(host, port)`.
    pub fn parse_host_port(&self) -> Result<(String, u16), String> {
        let trimmed = self.host_port.trim();
        if trimmed.is_empty() {
            return Err("Proxy address is empty.".to_string());
        }
        let no_scheme = trimmed
            .split_once("://")
            .map(|(_, rest)| rest)
            .unwrap_or(trimmed);
        let authority = no_scheme
            .split('/')
            .next()
            .unwrap_or("")
            .rsplit('@')
            .next()
            .unwrap_or("")
            .trim();
        if authority.is_empty() {
            return Err("Enter proxy address as host:port.".to_string());
        }
        let (host, port_str) = if let Some(rest) = authority.strip_prefix('[') {
            let Some((h, after)) = rest.split_once("]:") else {
                return Err("IPv6 proxy address must look like [::1]:1080.".to_string());
            };
            (h.trim(), after.trim())
        } else {
            let Some((h, p)) = authority.rsplit_once(':') else {
                return Err("Enter proxy address as host:port.".to_string());
            };
            if h.contains(':') {
                return Err("Wrap IPv6 proxy hosts in brackets, e.g. [::1]:1080.".to_string());
            }
            (h.trim(), p.trim())
        };
        if host.is_empty() || host.contains(char::is_whitespace) {
            return Err("Invalid proxy host.".to_string());
        }
        let port = port_str
            .parse::<u16>()
            .ok()
            .filter(|&p| p > 0)
            .ok_or_else(|| "Proxy port must be between 1 and 65535.".to_string())?;
        Ok((host.to_string(), port))
    }

    pub fn to_reqwest_proxy(&self) -> Result<Option<reqwest::Proxy>, String> {
        if !self.enabled || self.host_port.trim().is_empty() {
            return Ok(None);
        }
        let (host, port) = self.parse_host_port()?;
        let scheme = match self.scheme {
            ProxyScheme::Http => "http",
            // socks5h resolves DNS through the proxy so ISP DNS does not diverge from exit IP
            ProxyScheme::Socks5 => "socks5h",
        };
        let host_fmt = if host.contains(':') {
            format!("[{host}]")
        } else {
            host
        };
        let url = format!("{scheme}://{host_fmt}:{port}");
        let mut proxy = reqwest::Proxy::all(&url).map_err(|e| format!("Invalid proxy URL: {e}"))?;
        let user = self.username.trim();
        if !user.is_empty() || !self.password.is_empty() {
            proxy = proxy.basic_auth(user, &self.password);
        }
        Ok(Some(proxy))
    }

    pub fn effective(&self) -> Option<&ProxyConfig> {
        (self.enabled && !self.host_port.trim().is_empty()).then_some(self)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YouTubeNetworkConfig {
    pub ip_family: IpFamily,
    pub proxy: Option<ProxyConfig>,
    pub potoken_url: Option<String>,
}

impl Default for YouTubeNetworkConfig {
    fn default() -> Self {
        Self {
            ip_family: IpFamily::Auto,
            proxy: None,
            potoken_url: None,
        }
    }
}

impl YouTubeNetworkConfig {
    pub fn effective_proxy(&self) -> Option<&ProxyConfig> {
        self.proxy.as_ref().and_then(ProxyConfig::effective)
    }

    pub fn effective_potoken_url(&self) -> Option<&str> {
        self.potoken_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedYouTubeSession {
    #[serde(default)]
    pub visitor_data: Option<String>,
    #[serde(default)]
    pub own_visitor_ids: HashMap<String, String>,
    // the visitor ids were given out over ipv4 after ipv6 was turned away, so the next start goes there right away
    #[serde(default)]
    pub over_ipv4: bool,
    #[serde(default)]
    pub updated_at_unix: i64,
}

pub fn load_persisted_session(path: &Path, now_unix: i64) -> Option<PersistedYouTubeSession> {
    let raw = fs::read_to_string(path).ok()?;
    let session: PersistedYouTubeSession = serde_json::from_str(&raw).ok()?;
    if session.updated_at_unix <= 0 || now_unix.saturating_sub(session.updated_at_unix) > SESSION_TTL_SECS {
        return None;
    }
    if session.visitor_data.is_none() && session.own_visitor_ids.is_empty() {
        return None;
    }
    Some(session)
}

pub fn save_persisted_session(path: &Path, session: &PersistedYouTubeSession) -> bool {
    storage::write_json(path, session, WriteOptions::PRIVATE_BACKED_UP).is_ok()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StreamErrorKind {
    BotCheck {
        cooldown_secs: Option<u64>,
        both_ip_blocked: bool,
    },
    RateLimited { retry_after_secs: Option<u64> },
    AuthExpired,
    PremiumOrAgeRestricted,
    GeoOrUnavailable,
    CdnForbidden { cooldown_secs: Option<u64> },
    Network,
    Other,
}

impl StreamErrorKind {
    pub fn is_bot_check(&self) -> bool {
        matches!(self, Self::BotCheck { .. })
    }

    pub fn cooldown_secs(&self) -> Option<u64> {
        match self {
            Self::BotCheck { cooldown_secs, .. } | Self::CdnForbidden { cooldown_secs } => *cooldown_secs,
            Self::RateLimited { retry_after_secs } => *retry_after_secs,
            _ => None,
        }
    }

    pub fn user_message(&self) -> String {
        match self {
            Self::BotCheck { cooldown_secs: Some(secs), both_ip_blocked: true } => format!(
                "Both IPv4 and IPv6 are blocked by YouTube. Wait {secs}s, enable account playback in Settings, or play offline music."
            ),
            Self::BotCheck { cooldown_secs: None, both_ip_blocked: true } => {
                "Both IPv4 and IPv6 are blocked by YouTube. Enable account playback in Settings or play offline music.".into()
            }
            Self::BotCheck { cooldown_secs: Some(secs), both_ip_blocked: false } => format!(
                "YouTube requires bot verification. Wait {secs}s, switch IPv4/IPv6, or play offline music."
            ),
            Self::BotCheck { cooldown_secs: None, both_ip_blocked: false } => {
                "YouTube requires bot verification. Switch IPv4/IPv6 or play offline music.".into()
            }
            Self::RateLimited { retry_after_secs: Some(secs) } => {
                format!("YouTube rate-limited requests. Wait {secs}s and try again.")
            }
            Self::RateLimited { retry_after_secs: None } => {
                "YouTube rate-limited requests. Wait a moment or switch IPv4/IPv6.".into()
            }
            Self::AuthExpired => "Your YouTube Music session expired. Sign in again.".into(),
            Self::PremiumOrAgeRestricted => "Sign in required on YouTube for this track. Skipped.".into(),
            Self::GeoOrUnavailable => {
                "This YouTube video is unavailable and no audio match was found.".into()
            }
            Self::CdnForbidden { cooldown_secs: Some(secs) } => {
                format!("YouTube only returned the start of this song. Wait {secs}s and try again.")
            }
            Self::CdnForbidden { cooldown_secs: None } => {
                "YouTube blocked the audio stream for this track. Reset session or try again.".into()
            }
            Self::Network => "Unable to reach YouTube. Check your connection and try again.".into(),
            Self::Other => "Unable to load this track from YouTube. Try again shortly.".into(),
        }
    }
}

pub fn parse_retry_after_secs(raw: &str) -> Option<u64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let secs = trimmed.parse::<u64>().ok()?;
    Some(secs.clamp(5, 300))
}

pub fn extract_wait_secs(raw: &str) -> Option<u64> {
    let lower = raw.to_ascii_lowercase();
    for needle in ["wait ", "retry-after: "] {
        if let Some(pos) = lower.find(needle) {
            let digits: String = lower[pos + needle.len()..]
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            if let Ok(n) = digits.parse::<u64>() {
                if n > 0 {
                    return Some(n);
                }
            }
        }
    }
    None
}

pub fn classify_stream_error_kind(raw: &str) -> StreamErrorKind {
    let lower = raw.to_ascii_lowercase();
    let wait = extract_wait_secs(raw);
    if lower.contains("not a bot") || lower.contains("checking this isn't a bot") {
        return StreamErrorKind::BotCheck {
            cooldown_secs: wait,
            both_ip_blocked: false,
        };
    }
    if lower.contains("429") || lower.contains("too many requests") || lower.contains("limiting requests") {
        return StreamErrorKind::RateLimited { retry_after_secs: wait };
    }
    if lower.contains("session expired") || lower.contains("(401)") {
        return StreamErrorKind::AuthExpired;
    }
    if lower.contains("only served the start of this song recently")
        || lower.contains("(403)")
        || lower.contains("http 403")
    {
        return StreamErrorKind::CdnForbidden { cooldown_secs: wait };
    }
    if lower.contains("sign in") || lower.contains("age") || lower.contains("login_required") || lower.contains("premium") {
        return StreamErrorKind::PremiumOrAgeRestricted;
    }
    if lower.contains("network error") || lower.contains("dns") || lower.contains("timed out") || lower.contains("took too long")
        || lower.contains("unable to resolve host") || lower.contains("connection")
    {
        return StreamErrorKind::Network;
    }
    if lower.contains("not available") || lower.contains("unplayable") || lower.contains("unavailable") {
        return StreamErrorKind::GeoOrUnavailable;
    }
    if lower.contains("only serves the start") {
        return StreamErrorKind::CdnForbidden { cooldown_secs: wait };
    }
    StreamErrorKind::Other
}

fn format_transport_error(label: &str, leaf: Option<&str>) -> String {
    let Some(raw) = leaf else {
        return label.to_string();
    };
    let collapsed = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() || collapsed.eq_ignore_ascii_case(label) {
        return label.to_string();
    }
    let trimmed = if collapsed.chars().count() > 120 {
        collapsed.chars().take(120).collect::<String>()
    } else {
        collapsed
    };
    format!("{label}: {trimmed}")
}

/// Formats a `reqwest::Error` into a concise single-line label plus deepest useful cause.
pub fn describe_reqwest_error(err: &reqwest::Error) -> String {
    let status_label;
    let label = if err.is_timeout() {
        "timed out"
    } else if err.is_connect() {
        "connect failed"
    } else if err.is_status() {
        status_label = format!("HTTP {}", err.status().map(|s| s.as_u16()).unwrap_or(0));
        status_label.as_str()
    } else if err.is_body() {
        "body read failed"
    } else if err.is_decode() {
        "decode failed"
    } else if err.is_request() {
        "request failed"
    } else {
        "transport error"
    };

    let mut leaf: Option<String> = None;
    let mut cur = std::error::Error::source(err);
    while let Some(src) = cur {
        let msg = src.to_string();
        if !msg.trim().is_empty()
            && !msg
                .trim_start()
                .to_ascii_lowercase()
                .starts_with("error sending request for url")
        {
            leaf = Some(msg);
        }
        cur = src.source();
    }
    format_transport_error(label, leaf.as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_sapisid_and_computes_sapisidhash() {
        const ORIGIN: &str = "https://music.youtube.com";
        let cookie = "VISITOR_INFO1_LIVE=xyz; SAPISID=abc/123; __Secure-3PAPISID=pref/456";
        assert_eq!(extract_sapisid(cookie).as_deref(), Some("pref/456"));
        assert_eq!(extract_sapisid("SAPISID=only_plain; SID=s1").as_deref(), Some("only_plain"));
        assert_eq!(extract_sapisid("__Secure-1PAPISID=one_p").as_deref(), Some("one_p"));
        assert_eq!(extract_sapisid("SID=s1; HSID=h1"), None);

        // SHA-1("1700000000 abc/123 https://music.youtube.com")
        let hdr = sapisidhash_scheme("SAPISIDHASH", "abc/123", 1_700_000_000, ORIGIN);
        assert!(hdr.starts_with("SAPISIDHASH 1700000000_"));
        assert_eq!(hdr.len(), "SAPISIDHASH 1700000000_".len() + 40);
        // Deterministic for identical inputs
        assert_eq!(hdr, sapisidhash_scheme("SAPISIDHASH", "abc/123", 1_700_000_000, ORIGIN));

        let multi = "SAPISID=plain_v; __Secure-1PAPISID=one_v; __Secure-3PAPISID=three_v";
        let full_auth = sapisidhash_authorization_for_cookie(multi, 1_700_000_000, ORIGIN).unwrap();
        let pieces: Vec<&str> = full_auth.split(' ').collect();
        assert_eq!(pieces.len(), 6);
        assert_eq!(pieces[0], "SAPISIDHASH");
        assert_eq!(pieces[2], "SAPISID1PHASH");
        assert_eq!(pieces[4], "SAPISID3PHASH");
        assert_eq!(format!("{} {}", pieces[0], pieces[1]), sapisidhash_scheme("SAPISIDHASH", "plain_v", 1_700_000_000, ORIGIN));
        assert_eq!(format!("{} {}", pieces[2], pieces[3]), sapisidhash_scheme("SAPISID1PHASH", "one_v", 1_700_000_000, ORIGIN));
        assert_eq!(format!("{} {}", pieces[4], pieces[5]), sapisidhash_scheme("SAPISID3PHASH", "three_v", 1_700_000_000, ORIGIN));
        assert_eq!(sapisidhash_authorization_for_cookie("SID=only", 1_700_000_000, ORIGIN), None);
    }

    #[test]
    fn locale_parse_handles_posix_and_regions() {
        let vi = YouTubeLocale::parse("vi_VN.UTF-8", 420);
        assert_eq!(vi.hl, "vi");
        assert_eq!(vi.gl, "VN");
        assert_eq!(vi.utc_offset_minutes, 420);

        let ja = YouTubeLocale::parse("ja-JP@euro", 540);
        assert_eq!(ja.hl, "ja");
        assert_eq!(ja.gl, "JP");

        let c = YouTubeLocale::parse("C.UTF-8", 0);
        assert_eq!(c.hl, "en");
        assert_eq!(c.gl, "US");
    }

    #[test]
    fn proxy_parse_and_build_supports_ipv4_ipv6_and_schemes() {
        let p = ProxyConfig {
            enabled: true,
            scheme: ProxyScheme::Http,
            host_port: "http://user:pass@127.0.0.1:7890/".into(),
            username: String::new(),
            password: String::new(),
        };
        assert_eq!(p.parse_host_port().unwrap(), ("127.0.0.1".into(), 7890));
        assert!(p.to_reqwest_proxy().unwrap().is_some());

        let v6 = ProxyConfig {
            enabled: true,
            scheme: ProxyScheme::Socks5,
            host_port: "[::1]:1080".into(),
            username: "u".into(),
            password: "p".into(),
        };
        assert_eq!(v6.parse_host_port().unwrap(), ("::1".into(), 1080));
        assert!(v6.to_reqwest_proxy().unwrap().is_some());

        let bad = ProxyConfig {
            enabled: true,
            scheme: ProxyScheme::Http,
            host_port: "127.0.0.1:0".into(),
            ..ProxyConfig::default()
        };
        assert!(bad.parse_host_port().is_err());

        let off = ProxyConfig {
            enabled: false,
            host_port: "not-a-proxy".into(),
            ..ProxyConfig::default()
        };
        assert!(off.to_reqwest_proxy().unwrap().is_none());
    }

    #[test]
    fn persisted_session_roundtrip_and_ttl() {
        let dir = std::env::temp_dir().join(format!("natki-yt-sess-test-{}", uuid::Uuid::new_v4()));
        let path = dir.join(SESSION_STORE_FILE);
        let mut own = HashMap::new();
        own.insert("VISIONOS".to_string(), "CgtVision".to_string());
        let saved = PersistedYouTubeSession {
            visitor_data: Some("CgtWeb".to_string()),
            own_visitor_ids: own,
            over_ipv4: true,
            updated_at_unix: 1_000_000,
        };
        assert!(save_persisted_session(&path, &saved));
        assert_eq!(load_persisted_session(&path, 1_000_100), Some(saved.clone()));
        assert_eq!(load_persisted_session(&path, 1_000_000 + SESSION_TTL_SECS + 1), None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn retry_after_and_error_classification_work() {
        assert_eq!(parse_retry_after_secs("2"), Some(5));
        assert_eq!(parse_retry_after_secs("120"), Some(120));
        assert_eq!(parse_retry_after_secs("9999"), Some(300));
        assert_eq!(parse_retry_after_secs("invalid"), None);

        assert_eq!(
            classify_stream_error_kind("YouTube is checking this isn't a bot. Wait 45s."),
            StreamErrorKind::BotCheck {
                cooldown_secs: Some(45),
                both_ip_blocked: false,
            }
        );
        assert_eq!(
            classify_stream_error_kind("player [VISIONOS] HTTP 429 (Retry-After: 90)"),
            StreamErrorKind::RateLimited { retry_after_secs: Some(90) }
        );
        assert_eq!(
            classify_stream_error_kind("YouTube Music session expired"),
            StreamErrorKind::AuthExpired
        );
        assert_eq!(
            classify_stream_error_kind("LOGIN_REQUIRED: Sign in to view this video"),
            StreamErrorKind::PremiumOrAgeRestricted
        );
        assert_eq!(
            classify_stream_error_kind("YouTube only served the start of this song recently. Wait 60s."),
            StreamErrorKind::CdnForbidden { cooldown_secs: Some(60) }
        );
        assert_eq!(classify_stream_error_kind("Network error: dns"), StreamErrorKind::Network);
        assert_eq!(classify_stream_error_kind("Video not available"), StreamErrorKind::GeoOrUnavailable);
    }

    #[test]
    fn parse_potoken_endpoint_normalizes_and_validates() {
        assert_eq!(
            parse_potoken_endpoint("http://127.0.0.1:4416").unwrap(),
            "http://127.0.0.1:4416/get_pot"
        );
        assert_eq!(
            parse_potoken_endpoint("http://127.0.0.1:4416/get_pot/").unwrap(),
            "http://127.0.0.1:4416/get_pot"
        );
        assert!(parse_potoken_endpoint("127.0.0.1:4416").is_err());
        assert!(parse_potoken_endpoint("ftp://127.0.0.1:4416").is_err());
        assert!(parse_potoken_endpoint("   ").is_err());
    }

    #[test]
    fn format_transport_error_normalizes_dedupes_and_truncates_utf8() {
        assert_eq!(format_transport_error("timed out", None), "timed out");
        assert_eq!(format_transport_error("timed out", Some("   ")), "timed out");
        assert_eq!(format_transport_error("timed out", Some("Timed Out")), "timed out");
        assert_eq!(
            format_transport_error("connect failed", Some("  connection\n  refused\tby peer ")),
            "connect failed: connection refused by peer"
        );
        let long_utf8 = "é".repeat(140);
        let formatted = format_transport_error("transport error", Some(&long_utf8));
        let suffix = formatted.strip_prefix("transport error: ").unwrap();
        assert_eq!(suffix.chars().count(), 120);
        assert!(suffix.chars().all(|c| c == 'é'));

        assert_eq!(
            classify_stream_error_kind("Network error: timed out"),
            StreamErrorKind::Network
        );
        assert_eq!(
            classify_stream_error_kind("Network error: connect failed: connection refused"),
            StreamErrorKind::Network
        );
    }
}
