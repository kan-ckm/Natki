// signing in on a service's own page inside the app: where the page starts, what is listened for on it, and when enough is known
// the desktop's window and the phone's sheet only show the page and pass on what it says

use super::apple_music::AppleSessionCapture;
use super::spotify::{SavedPathfinderQuery, WebSessionCapture};
use super::youtube_music::{extract_sapisid, YtMusicSessionCapture};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;
use std::time::{Duration, Instant};

const SPOTIFY_START: &str = "https://accounts.spotify.com/login?continue=https%3A%2F%2Fopen.spotify.com%2F";
const SPOTIFY_LIKED: &str = "https://open.spotify.com/collection/tracks";
const APPLE_START: &str = "https://music.apple.com/login";
const YOUTUBE_START: &str = "https://accounts.google.com/ServiceLogin?ltmpl=music&service=youtube&continue=https%3A%2F%2Fmusic.youtube.com%2F";

// the bundles get this long to name every query before the page that asks for liked songs is opened
const BUNDLES_MAY_TAKE: Duration = Duration::from_millis(4500);
// what is missing by then can be looked up without the page
const ENOUGH_WAITING: Duration = Duration::from_secs(12);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Service {
    Spotify,
    AppleMusic,
    YouTubeMusic,
}

impl Service {
    pub fn name(self) -> &'static str {
        match self {
            Self::Spotify => "Spotify",
            Self::AppleMusic => "Apple Music",
            Self::YouTubeMusic => "YouTube Music",
        }
    }

    pub fn start_url(self) -> &'static str {
        match self {
            Self::Spotify => SPOTIFY_START,
            Self::AppleMusic => APPLE_START,
            Self::YouTubeMusic => YOUTUBE_START,
        }
    }

    // runs before the page's own scripts and reports through window.ipc.postMessage
    pub fn script(self) -> &'static str {
        match self {
            Self::Spotify => include_str!("spotify.js"),
            Self::AppleMusic => include_str!("apple_music.js"),
            Self::YouTubeMusic => include_str!("youtube_music.js"),
        }
    }

    // the only site the script does anything on
    pub fn player_origin(self) -> &'static str {
        match self {
            Self::Spotify => "https://open.spotify.com",
            Self::AppleMusic => "https://music.apple.com",
            Self::YouTubeMusic => "https://music.youtube.com",
        }
    }

    // signing in with google or apple goes on in a second window
    pub fn allows_popup(self, url: &str) -> bool {
        let url = url.trim();
        if url.is_empty() || url == "about:blank" {
            return self != Self::Spotify;
        }
        let allowed: &[&str] = match self {
            Self::Spotify => &[],
            Self::AppleMusic => &["apple.com", "icloud.com"],
            Self::YouTubeMusic => &["google.com", "youtube.com", "googleusercontent.com"],
        };
        host(url).is_some_and(|host| allowed.iter().any(|site| is_within(&host, site)))
    }
}

fn host(url: &str) -> Option<String> {
    let url = url::Url::parse(url).ok()?;
    matches!(url.scheme(), "https" | "http").then(|| url.host_str().map(str::to_lowercase)).flatten()
}

fn is_within(host: &str, site: &str) -> bool {
    host == site || host.strip_suffix(site).is_some_and(|rest| rest.ends_with('.'))
}

// what a page gave away, in the shape its service's store takes
#[derive(Clone, Debug, Serialize)]
#[serde(untagged)]
pub enum Capture {
    Spotify(WebSessionCapture),
    AppleMusic(AppleSessionCapture),
    YouTubeMusic(YtMusicSessionCapture),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Wait,
    // spotify's site for phones only asks for its app, so there it has to be opened as on a computer
    Open(&'static str),
    Done,
}

// one sign-in, from the page opening to its session being known
pub struct SignIn {
    service: Service,
    on_phone: bool,
    page: Page,
}

enum Page {
    Spotify(SpotifyPage),
    AppleMusic(ApplePage),
    YouTubeMusic(YouTubePage),
}

impl SignIn {
    pub fn new(service: Service) -> Self {
        let page = match service {
            Service::Spotify => Page::Spotify(SpotifyPage::default()),
            Service::AppleMusic => Page::AppleMusic(ApplePage::default()),
            Service::YouTubeMusic => Page::YouTubeMusic(YouTubePage::default()),
        };
        Self { service, on_phone: false, page }
    }

    pub fn on_phone(service: Service) -> Self {
        Self { on_phone: true, ..Self::new(service) }
    }

    pub fn service(&self) -> Service {
        self.service
    }

    // what the script reported
    pub fn heard(&mut self, message: &str) {
        let Ok(said) = serde_json::from_str::<Value>(message) else { return };
        match &mut self.page {
            Page::Spotify(page) => page.heard(&said),
            Page::AppleMusic(page) => page.heard(&said),
            Page::YouTubeMusic(page) => page.heard(&said),
        }
    }

    // whose cookies the next look needs, the ones that matter can't be read by the script
    pub fn cookies_wanted(&self) -> &'static [&'static str] {
        match &self.page {
            Page::Spotify(page) if page.capture.sp_dc.is_none() => &["https://open.spotify.com"],
            Page::AppleMusic(page) if page.capture.music_user_token.is_none() => &["https://music.apple.com", "https://amp-api.music.apple.com"],
            Page::YouTubeMusic(page) if page.on_music_home || page.is_logged_in => &["https://music.youtube.com"],
            _ => &[],
        }
    }

    // called about twice a second with the page it is on now and the cookies asked for, as name and value
    pub fn look(&mut self, url: &str, cookies: &[(String, String)]) -> Step {
        let on_phone = self.on_phone;
        match &mut self.page {
            Page::Spotify(page) => page.look(url, cookies, on_phone),
            Page::AppleMusic(page) => page.look(cookies),
            Page::YouTubeMusic(page) => page.look(cookies),
        }
    }

    pub fn capture(&self) -> Capture {
        match &self.page {
            Page::Spotify(page) => Capture::Spotify(page.capture.clone()),
            Page::AppleMusic(page) => Capture::AppleMusic(page.capture.clone()),
            Page::YouTubeMusic(page) => Capture::YouTubeMusic(page.capture.clone()),
        }
    }
}

// spotify only gives tokens to its own player, each good for an hour. so once one ran out the player is opened unseen, already signed in, and what it got is taken
pub struct Renewal {
    page: SpotifyPage,
    opened_at: Instant,
    token_at: Option<Instant>,
}

#[derive(Clone, Debug)]
pub enum Renewed {
    Session(Box<WebSessionCapture>),
    // spotify doesn't know the cookie any more
    SignedOut,
}

impl Renewal {
    pub const URL: &'static str = "https://open.spotify.com/";
    const COOKIE: &'static str = "sp_dc";
    // the second token is asked for right after the first
    const SECOND_MAY_TAKE: Duration = Duration::from_secs(3);
    const PATIENCE: Duration = Duration::from_secs(30);

    // as a page's server would set it
    pub fn cookie(sp_dc: &str) -> String {
        format!("{}={sp_dc}; Domain=.spotify.com; Path=/; Secure; HttpOnly", Self::COOKIE)
    }

    // the same one, taken back
    pub fn no_cookie() -> String {
        format!("{}=; Domain=.spotify.com; Path=/; Secure; HttpOnly; Max-Age=0", Self::COOKIE)
    }

    pub fn heard(&mut self, message: &str) {
        let Ok(said) = serde_json::from_str::<Value>(message) else { return };
        self.page.heard(&said);
        if self.page.verified_token {
            self.token_at.get_or_insert_with(Instant::now);
        }
    }

    // called about twice a second, none while there is still something to wait for
    pub fn look(&self) -> Option<Result<Renewed, String>> {
        if let Some(since) = self.token_at {
            let is_all = self.page.capture.client_token.is_some() || since.elapsed() >= Self::SECOND_MAY_TAKE;
            return is_all.then(|| Ok(Renewed::Session(Box::new(self.page.capture.clone()))));
        }
        if !self.page.anon_tokens.is_empty() {
            return Some(Ok(Renewed::SignedOut));
        }
        (self.opened_at.elapsed() >= Self::PATIENCE).then(|| Err("Spotify's player took too long".to_string()))
    }
}

impl Default for Renewal {
    fn default() -> Self {
        Self { page: SpotifyPage::default(), opened_at: Instant::now(), token_at: None }
    }
}

fn text<'v>(said: &'v Value, field: &str) -> &'v str {
    said.get(field).and_then(Value::as_str).unwrap_or_default().trim()
}

fn cookie<'c>(cookies: &'c [(String, String)], name: &str) -> Option<&'c str> {
    cookies.iter().find(|(n, v)| n == name && v.len() >= 16).map(|(_, v)| v.as_str())
}

#[derive(Default)]
struct SpotifyPage {
    capture: WebSessionCapture,
    anon_tokens: HashSet<String>,
    verified_token: bool,
    on_web_player: bool,
    opened_liked: bool,
    logged_in_at: Option<Instant>,
}

impl SpotifyPage {
    fn heard(&mut self, said: &Value) {
        match text(said, "kind") {
            "page" => self.on_web_player |= text(said, "url").contains("open.spotify.com"),
            "version" => {
                let version = text(said, "value");
                if !version.is_empty() {
                    self.capture.client_version = Some(version.to_string());
                }
            }
            "token" => self.token(text(said, "token"), text(said, "clientId"), said.get("anonymous").and_then(Value::as_bool)),
            "header" => self.header(&text(said, "name").to_lowercase(), text(said, "value")),
            "query" => {
                let (name, hash, url) = (text(said, "name"), text(said, "hash"), text(said, "url"));
                if name.is_empty() || hash.is_empty() {
                    return;
                }
                let url = if url.starts_with("https://") { url } else { "https://api-partner.spotify.com/pathfinder/v2/query" };
                let post = said.get("post").and_then(Value::as_bool).unwrap_or(true);
                let query = SavedPathfinderQuery { name: name.to_string(), hash: hash.to_string(), url: url.to_string(), post };
                self.capture.pathfinder_queries.insert(name.to_string(), query);
            }
            _ => {}
        }
    }

    fn token(&mut self, token: &str, client_id: &str, anonymous: Option<bool>) {
        if !client_id.is_empty() {
            self.capture.client_id = Some(client_id.to_string());
        }
        if token.len() < 20 {
            return;
        }
        if anonymous == Some(true) {
            self.anon_tokens.insert(token.to_string());
            if self.capture.access_token.as_deref() == Some(token) {
                self.capture.access_token = None;
            }
        } else {
            self.anon_tokens.remove(token);
            self.capture.access_token = Some(token.to_string());
            self.verified_token |= anonymous == Some(false);
        }
    }

    fn header(&mut self, name: &str, value: &str) {
        if value.is_empty() {
            return;
        }
        match name {
            "authorization" => {
                let Some(token) = value.strip_prefix("Bearer ").or_else(|| value.strip_prefix("bearer ")).map(str::trim) else { return };
                if token.len() >= 20 && !self.anon_tokens.contains(token) {
                    self.capture.access_token = Some(token.to_string());
                }
            }
            "client-token" => self.capture.client_token = Some(value.to_string()),
            "app-platform" => self.capture.app_platform = Some(value.to_string()),
            "spotify-app-version" => self.capture.app_version = Some(value.to_string()),
            _ => {}
        }
    }

    fn knows(&self, query: impl Fn(&str) -> bool) -> bool {
        self.capture.pathfinder_queries.keys().any(|name| query(name))
    }

    fn knows_liked(&self) -> bool {
        self.knows(|name| name.contains("LibraryTracks") || name.contains("LikedSongs"))
    }

    fn is_complete(&self) -> bool {
        self.capture.sp_dc.is_some()
            && self.capture.access_token.is_some()
            && self.capture.client_token.is_some()
            && self.knows(|name| name.starts_with("libraryV"))
            && self.knows_liked()
            && self.knows(|name| name.starts_with("fetchPlaylist") && !name.contains("Metadata"))
    }

    fn look(&mut self, url: &str, cookies: &[(String, String)], on_phone: bool) -> Step {
        if let Some(sp_dc) = cookie(cookies, "sp_dc") {
            self.capture.sp_dc = Some(sp_dc.to_string());
        }
        let has_token = self.verified_token && self.capture.access_token.is_some();
        let is_past_login = self.on_web_player || (on_phone && is_past_spotify_login(url));
        if self.logged_in_at.is_none() && (has_token || (self.capture.sp_dc.is_some() && is_past_login)) {
            self.logged_in_at = Some(Instant::now());
        }
        let Some(since) = self.logged_in_at else { return Step::Wait };
        if self.is_complete() {
            return Step::Done;
        }
        // the phone's own site has no player, and so nothing to wait for on it
        if !self.opened_liked && (on_phone || (!self.knows_liked() && since.elapsed() >= BUNDLES_MAY_TAKE)) {
            self.opened_liked = true;
            return Step::Open(SPOTIFY_LIKED);
        }
        let can_do_without = self.capture.sp_dc.is_some() || self.capture.access_token.is_some();
        if since.elapsed() >= ENOUGH_WAITING && can_do_without { Step::Done } else { Step::Wait }
    }
}

// it may also end on a page about the account instead of going on to the player
fn is_past_spotify_login(url: &str) -> bool {
    let Ok(url) = url::Url::parse(url) else { return false };
    match url.host_str() {
        Some("accounts.spotify.com") => url.path().ends_with("/status") || url.path().ends_with("/overview"),
        Some("challenge.spotify.com") | None => false,
        Some(host) => is_within(host, "spotify.com"),
    }
}

#[derive(Default)]
struct ApplePage {
    capture: AppleSessionCapture,
    token_at: Option<Instant>,
}

impl ApplePage {
    fn user_token(&mut self, token: &str) {
        if token.len() >= 16 && self.capture.music_user_token.is_none() {
            self.capture.music_user_token = Some(token.to_string());
            self.token_at = Some(Instant::now());
        }
    }

    fn heard(&mut self, said: &Value) {
        let value = text(said, "value");
        match text(said, "kind") {
            "user_token" => self.user_token(value),
            "dev_token" if value.matches('.').count() == 2 && value.len() >= 60 => self.capture.developer_token = Some(value.to_string()),
            "storefront" if !value.is_empty() => self.capture.storefront = Some(value.to_lowercase()),
            _ => {}
        }
    }

    fn look(&mut self, cookies: &[(String, String)]) -> Step {
        if let Some(token) = cookie(cookies, "media-user-token") {
            self.user_token(token);
        }
        let Some(since) = self.token_at else { return Step::Wait };
        let is_ready = self.capture.developer_token.is_some() || since.elapsed() >= Duration::from_millis(2500);
        if is_ready { Step::Done } else { Step::Wait }
    }
}

#[derive(Default)]
struct YouTubePage {
    capture: YtMusicSessionCapture,
    on_music_home: bool,
    is_logged_in: bool,
    cookie_at: Option<Instant>,
}

impl YouTubePage {
    fn heard(&mut self, said: &Value) {
        let value = text(said, "value");
        match text(said, "kind") {
            "page" => self.on_music_home |= value.contains("music.youtube.com"),
            "auth_user" if !value.is_empty() => self.capture.auth_user = Some(value.to_string()),
            "visitor_data" if value.len() > 8 => self.capture.visitor_data = Some(value.to_string()),
            "data_sync_id" if value.len() > 2 => self.capture.data_sync_id = Some(value.to_string()),
            "page_id" if value.len() > 2 => self.capture.page_id = Some(value.to_string()),
            "logged_in" => self.is_logged_in |= value == "1",
            _ => {}
        }
    }

    fn look(&mut self, cookies: &[(String, String)]) -> Step {
        let header = cookies.iter().map(|(name, value)| format!("{name}={value}")).collect::<Vec<_>>().join("; ");
        if is_google_session(cookies, &header) {
            self.capture.cookie = Some(header);
            self.cookie_at.get_or_insert_with(Instant::now);
        }
        let Some(since) = self.cookie_at else { return Step::Wait };
        let has_rest = self.capture.auth_user.is_some() && self.capture.visitor_data.is_some();
        if has_rest || since.elapsed() >= Duration::from_millis(1200) { Step::Done } else { Step::Wait }
    }
}

fn is_google_session(cookies: &[(String, String)], header: &str) -> bool {
    let has_id = cookies.iter().any(|(name, value)| !value.trim().is_empty() && matches!(name.as_str(), "SID" | "__Secure-3PSID" | "__Secure-1PSID" | "LOGIN_INFO"));
    has_id && extract_sapisid(header).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jar(cookies: &[(&str, &str)]) -> Vec<(String, String)> {
        cookies.iter().map(|(n, v)| (n.to_string(), v.to_string())).collect()
    }

    const PLAYER: &str = r#"{"kind":"page","url":"https://open.spotify.com/"}"#;
    const SP_DC: (&str, &str) = ("sp_dc", "AQAabcdefghijklmnop");

    fn told_everything(sign_in: &mut SignIn) {
        for name in ["libraryV3", "fetchLibraryTracks", "fetchPlaylist"] {
            sign_in.heard(&format!(r#"{{"kind":"query","name":"{name}","hash":"abc","url":"","post":true}}"#));
        }
        sign_in.heard(r#"{"kind":"token","token":"a-token-that-is-long-enough","anonymous":false,"clientId":"id"}"#);
        sign_in.heard(r#"{"kind":"header","name":"client-token","value":"ct"}"#);
    }

    #[test]
    fn a_renewal_takes_the_players_token_and_knows_a_dead_cookie() {
        let mut page = Renewal::default();
        page.heard(r#"{"kind":"page","url":"https://open.spotify.com/"}"#);
        page.heard(r#"{"kind":"header","name":"authorization","value":"Bearer not-known-whose-token-it-is"}"#);
        assert!(page.look().is_none(), "a token is only taken once the player said whose it is");
        page.heard(r#"{"kind":"token","token":"a-token-of-the-listener","anonymous":false,"clientId":"c"}"#);
        assert!(page.look().is_none(), "its second token is still on the way");
        page.heard(r#"{"kind":"header","name":"client-token","value":"second"}"#);
        let Some(Ok(Renewed::Session(session))) = page.look() else { panic!("no session") };
        assert_eq!((session.access_token.as_deref(), session.client_token.as_deref()), (Some("a-token-of-the-listener"), Some("second")));

        let mut nobody = Renewal::default();
        nobody.heard(r#"{"kind":"token","token":"a-token-for-just-anyone","anonymous":true}"#);
        assert!(matches!(nobody.look(), Some(Ok(Renewed::SignedOut))));
    }

    #[test]
    fn spotify_is_done_once_everything_is_known() {
        let mut sign_in = SignIn::new(Service::Spotify);
        sign_in.heard(PLAYER);
        assert_eq!(sign_in.look("", &[]), Step::Wait, "nobody has signed in yet");
        assert_eq!(sign_in.cookies_wanted(), ["https://open.spotify.com"]);
        assert_eq!(sign_in.look("", &jar(&[SP_DC])), Step::Wait);
        assert!(sign_in.cookies_wanted().is_empty());
        told_everything(&mut sign_in);
        assert_eq!(sign_in.look("", &[]), Step::Done);
        let Capture::Spotify(capture) = sign_in.capture() else { panic!() };
        assert_eq!(capture.sp_dc.as_deref(), Some(SP_DC.1));
        assert_eq!(capture.pathfinder_queries.len(), 3);
        assert!(capture.pathfinder_queries["libraryV3"].url.starts_with("https://api-partner.spotify.com/"));
    }

    #[test]
    fn a_visitors_token_is_no_sign_in() {
        let mut sign_in = SignIn::new(Service::Spotify);
        let token = "a-token-that-is-long-enough";
        sign_in.heard(&format!(r#"{{"kind":"header","name":"Authorization","value":"Bearer {token}"}}"#));
        sign_in.heard(&format!(r#"{{"kind":"token","token":"{token}","anonymous":true}}"#));
        sign_in.heard(&format!(r#"{{"kind":"header","name":"Authorization","value":"Bearer {token}"}}"#));
        sign_in.heard(PLAYER);
        assert_eq!(sign_in.look("https://open.spotify.com/", &[]), Step::Wait);
        let Capture::Spotify(capture) = sign_in.capture() else { panic!() };
        assert_eq!(capture.access_token, None);
    }

    #[test]
    fn a_phone_goes_on_to_the_player_by_itself() {
        let cookies = jar(&[SP_DC]);
        let mut sign_in = SignIn::on_phone(Service::Spotify);
        for still_signing_in in ["https://accounts.spotify.com/vi/login?continue=x", "https://challenge.spotify.com/c/1", "about:blank"] {
            assert_eq!(sign_in.look(still_signing_in, &cookies), Step::Wait, "{still_signing_in}");
        }
        assert_eq!(sign_in.look("https://accounts.spotify.com/vi/status", &cookies), Step::Open(SPOTIFY_LIKED));
        assert_eq!(sign_in.look("https://open.spotify.com/collection/tracks", &cookies), Step::Wait, "opened only once");
        told_everything(&mut sign_in);
        assert_eq!(sign_in.look("https://open.spotify.com/collection/tracks", &[]), Step::Done);
    }

    #[test]
    fn apple_waits_for_the_token_of_the_page_too() {
        let mut sign_in = SignIn::new(Service::AppleMusic);
        let cookies = jar(&[("media-user-token", "0123456789abcdef")]);
        assert_eq!(sign_in.look("", &jar(&[("media-user-token", "short")])), Step::Wait);
        assert_eq!(sign_in.look("", &cookies), Step::Wait);
        sign_in.heard(&format!(r#"{{"kind":"dev_token","value":"{}.b.c"}}"#, "a".repeat(60)));
        assert_eq!(sign_in.look("", &cookies), Step::Done);
    }

    #[test]
    fn youtube_needs_a_signed_in_cookie() {
        let mut sign_in = SignIn::new(Service::YouTubeMusic);
        assert!(sign_in.cookies_wanted().is_empty(), "google's own pages are left alone");
        sign_in.heard(r#"{"kind":"page","value":"https://music.youtube.com/"}"#);
        sign_in.heard(r#"{"kind":"auth_user","value":"0"}"#);
        sign_in.heard(r#"{"kind":"visitor_data","value":"CgtabcdefghiJK"}"#);
        assert_eq!(sign_in.cookies_wanted(), ["https://music.youtube.com"]);
        assert_eq!(sign_in.look("", &jar(&[("VISITOR_INFO1_LIVE", "x")])), Step::Wait);
        assert_eq!(sign_in.look("", &jar(&[("SID", "s"), ("SAPISID", "abc/def")])), Step::Done);
        let Capture::YouTubeMusic(capture) = sign_in.capture() else { panic!() };
        assert_eq!(capture.cookie.as_deref(), Some("SID=s; SAPISID=abc/def"));
    }

    #[test]
    fn only_the_services_own_windows_open() {
        assert!(Service::AppleMusic.allows_popup("https://idmsa.apple.com/signin"));
        assert!(Service::AppleMusic.allows_popup("about:blank"));
        assert!(Service::YouTubeMusic.allows_popup("https://accounts.google.com/x"));
        for url in ["https://apple.com.evil.example/", "https://notapple.com/", "https://apple.com@evil.example/", "javascript:alert(1)"] {
            assert!(!Service::AppleMusic.allows_popup(url), "{url}");
        }
        assert!(!Service::Spotify.allows_popup("https://open.spotify.com/"));
    }
}
