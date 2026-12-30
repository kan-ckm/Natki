// makes a log line safe to post in public: names, passwords, tokens, addresses and folders go, what explains a bug stays
//
// what is hidden is labelled rather than cut out, and the same address gets the same label for the whole run,
// so a reader can still follow one server or one connection through the file

use regex::{Captures, Regex};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::LazyLock;
use url::Url;

const HIDDEN: &str = "<hidden>";

// services everyone shares, so their names say nothing about who sent the log
const PUBLIC_HOSTS: &[&str] = &[
    "youtube.com", "youtu.be", "googlevideo.com", "googleapis.com", "googleusercontent.com", "google.com", "gstatic.com", "ytimg.com", "ggpht.com",
    "spotify.com", "scdn.co", "apple.com", "mzstatic.com", "itunes.com", "tidal.com", "monochrome.tf", "deezer.com", "163.com", "qq.com", "kugou.com",
    "musixmatch.com", "lrclib.net", "lrc.red", "genius.com", "simpmusic.org", "betterlyrics.org", "boidu.dev", "prjktla.my.id", "binimum.org",
    "koiiverse.cloud", "last.fm", "audioscrobbler.com", "listenbrainz.org", "discord.com", "dropboxapi.com", "github.com", "githubusercontent.com", "plex.tv",
];

// query values that explain a failure and identify nobody; every other value is hidden
const PLAIN_PARAMS: &[&str] = &[
    "itag", "mime", "c", "cver", "clen", "dur", "expire", "range", "rn", "source", "f", "format", "maxbitrate", "static", "audiocodec", "container",
];

// path words of the music server apis; any other segment on a private server may be a user, folder or song name
const SERVER_WORDS: &[&str] = &[
    "rest", "emby", "jellyfin", "audio", "items", "users", "playlists", "sessions", "stream", "universal", "lyrics", "images", "library", "sections", "parts",
    "metadata", "all", "file", "remote.php", "dav", "webdav", "files", "authenticatebyname", "library.json", "changes", "hello", "pair",
];

static URL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?i)\b[a-z][a-z0-9+.-]*://[^\s"<>`]+"#).unwrap());
static HEADER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?i)\b(set-cookie|cookie|proxy-authorization|authorization)("?\s*[:=]\s*)[^\r\n]+"#).unwrap());
static BEARER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b(bearer|basic|sapisidhash|sapisid1phash|sapisid3phash)\s+[A-Za-z0-9._~+/=-]{6,}").unwrap());
static SECRET: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?ix)\b(
            [a-z0-9_-]*(?:token|secret|password|passwd|passcode|api[_-]?key|apikey|signature|verifier)
            | [a-z_0-9-]*(?:sapisid|papisid|apisid|psid|psidts|psidcc|hsid|ssid|sidcc) | sid | login_info | sp_dc | sp_key | visitor_?data | x-natki-(?:auth|key) | username
        )("?\s*[:=]\s*"?)(?:some\(")?[^\s;&"',)}<>]+"#,
    )
    .unwrap()
});
static QUERY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"[\w.%-]+=[^\s&"'<>]*(?:&[\w.%-]+=[^\s&"'<>]*)+"#).unwrap());
static EMAIL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b[a-z0-9._%+-]+@[a-z0-9-]+(?:\.[a-z0-9-]+)*\.[a-z]{2,}\b").unwrap());
static ADDRESS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[0-9A-Fa-f:]*:[0-9A-Fa-f:.]+|\d{1,3}(?:\.\d{1,3}){3}").unwrap());
static HOME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?i)(?:/home/|/users/)[^/\\"'\s:,)]+|\b[a-z]:(?:\\\\|\\|/)users(?:\\\\|\\|/)[^/\\"'\r\n:]+"#).unwrap());
static MEDIA: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(/run/media/|/media/)[^/"'\r\n]+"#).unwrap());

// the local time a line was written, to match it with what the user says they did
pub fn clock() -> String {
    chrono::Local::now().format("%H:%M:%S").to_string()
}

// remembers which label each hidden address got
#[derive(Default)]
pub struct Cleaner {
    home: Option<String>,
    seen: Vec<(&'static str, String)>,
}

impl Cleaner {
    // home is this user's folder, which may sit somewhere the usual patterns don't cover
    pub fn new(home: Option<String>) -> Self {
        Self { home: home.filter(|h| h.len() > 3), seen: Vec::new() }
    }

    pub fn for_this_user() -> Self {
        Self::new(dirs::home_dir().map(|h| h.to_string_lossy().into_owned()))
    }

    pub fn clean(&mut self, text: &str) -> String {
        // headers run to the end of the line and may hold anything, so they go before the line is taken apart
        let text = HEADER.replace_all(text, format!("${{1}}${{2}}{HIDDEN}"));
        let mut out = String::with_capacity(text.len());
        let mut at = 0;
        for found in URL.find_iter(&text) {
            out += &self.words(&text[at..found.start()]);
            // the closing bracket of "for url (https://…):" belongs to the sentence
            let link = found.as_str().trim_end_matches([')', ']', '}', ',', ';', ':', '.', '\'']);
            out += &self.link(link);
            at = found.start() + link.len();
        }
        out + &self.words(&text[at..])
    }

    fn label(&mut self, kind: &'static str, value: &str) -> usize {
        let of_kind = self.seen.iter().filter(|(k, _)| *k == kind);
        if let Some(i) = of_kind.clone().position(|(_, v)| v == value) {
            return i + 1;
        }
        let n = of_kind.count() + 1;
        self.seen.push((kind, value.to_string()));
        n
    }

    // the kind of address is often the bug itself (a vpn, docker, no dhcp), so it stays readable
    fn ip(&mut self, ip: IpAddr) -> String {
        let ip = ip.to_canonical();
        if ip.is_loopback() || ip.is_unspecified() {
            return ip.to_string();
        }
        let (kind, hint) = match ip {
            IpAddr::V4(v4) => match v4.octets() {
                [10, ..] => ("lan-ip", " 10.*"),
                [172, 16..=31, ..] => ("lan-ip", " 172.*"),
                [192, 168, ..] => ("lan-ip", " 192.168.*"),
                [169, 254, ..] => ("lan-ip", " 169.254.*"),
                [100, 64..=127, ..] => ("shared-ip", " 100.*"),
                _ => ("public-ipv4", ""),
            },
            IpAddr::V6(v6) if v6.segments()[0] & 0xffc0 == 0xfe80 => ("lan-ipv6", " fe80"),
            IpAddr::V6(v6) if v6.segments()[0] & 0xfe00 == 0xfc00 => ("lan-ipv6", ""),
            IpAddr::V6(_) => ("public-ipv6", ""),
        };
        format!("<{kind}-{}{hint}>", self.label(kind, &ip.to_string()))
    }

    fn link(&mut self, raw: &str) -> String {
        let Ok(url) = Url::parse(raw) else { return "<link>".into() };
        let Some(host) = url.host_str() else { return format!("{}://{HIDDEN}", url.scheme()) };
        let host = host.trim_matches(['[', ']']).to_ascii_lowercase();
        let public = PUBLIC_HOSTS.iter().find(|h| host == **h || host.strip_suffix(**h).is_some_and(|rest| rest.ends_with('.')));
        let shown = match (host.parse::<IpAddr>(), public) {
            (Ok(ip), _) => self.ip(ip),
            // the machine names in front say which provider and city the listener is in
            (_, Some(&"googlevideo.com")) => "*.googlevideo.com".into(),
            (_, Some(_)) => host.clone(),
            _ if host == "localhost" => host.clone(),
            _ => format!("<server-{}>", self.label("server", &host)),
        };
        let mut out = format!("{}://", url.scheme());
        if !url.username().is_empty() || url.password().is_some() {
            out += "<login>@";
        }
        out += &shown;
        if let Some(port) = url.port() {
            out += &format!(":{port}");
        }
        out += &match public {
            Some(&"googlevideo.com") => {
                let mut parts = url.path().splitn(3, '/').skip(1);
                let first = parts.next().unwrap_or_default();
                format!("/{first}{}", if parts.next().is_some_and(|rest| !rest.is_empty()) { "/…" } else { "" })
            }
            Some(_) => self.words(url.path()),
            None => url.path().split('/').map(server_word).collect::<Vec<_>>().join("/"),
        };
        if let Some(query) = url.query().filter(|q| !q.is_empty()) {
            out += &format!("?{}", self.query(query));
        }
        out
    }

    // the names of hidden values are kept, since a missing sig or pot is a usual reason for a refusal
    fn query(&mut self, query: &str) -> String {
        let mut shown = Vec::new();
        let mut hidden = Vec::new();
        for pair in query.split('&').filter(|p| !p.is_empty()) {
            let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
            if !name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')) || name.len() > 32 {
                hidden.push("?".to_string());
                continue;
            }
            let decoded = value.replace("%3A", ":").replace("%3a", ":");
            if let Ok(ip) = decoded.parse::<IpAddr>() {
                shown.push(format!("{name}={}", self.ip(ip)));
            } else if value.len() <= 40 && PLAIN_PARAMS.contains(&name.to_ascii_lowercase().as_str()) {
                shown.push(format!("{name}={value}"));
            } else {
                hidden.push(name.to_string());
            }
        }
        if !hidden.is_empty() {
            shown.push(format!("<hidden:{}>", hidden.join(",")));
        }
        shown.join("&")
    }

    // everything outside a link
    fn words(&mut self, text: &str) -> String {
        if text.is_empty() {
            return String::new();
        }
        let mut out = match &self.home {
            Some(home) => text.replace(&home.replace('\\', "\\\\"), "~").replace(home.as_str(), "~"),
            None => text.to_string(),
        };
        out = HOME.replace_all(&out, "~").into_owned();
        out = MEDIA.replace_all(&out, "${1}<user>").into_owned();
        out = QUERY.replace_all(&out, |c: &Captures| self.query(&c[0])).into_owned();
        out = BEARER.replace_all(&out, format!("${{1}} {HIDDEN}")).into_owned();
        out = SECRET.replace_all(&out, format!("${{1}}${{2}}{HIDDEN}")).into_owned();
        out = EMAIL.replace_all(&out, "<email>").into_owned();
        self.addresses(&out)
    }

    fn addresses(&mut self, text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut at = 0;
        for found in ADDRESS.find_iter(text) {
            // "std::backend" holds a piece that looks like an ipv6 address, and 32.0.15.7680 one like an ipv4
            let v6 = found.as_str().contains(':');
            let joined = |c: Option<char>| c.is_some_and(|c| c.is_ascii_digit() || (v6 && (c.is_alphanumeric() || c == '_')));
            if joined(text[..found.start()].chars().next_back()) || joined(text[found.end()..].chars().next()) {
                continue;
            }
            let raw = found.as_str();
            let trimmed = raw.trim_end_matches(['.', ':']);
            let ip = trimmed.parse::<Ipv6Addr>().map(IpAddr::V6).or_else(|_| trimmed.parse::<Ipv4Addr>().map(IpAddr::V4));
            // a browser version such as 131.0.0.0 is no address
            let version = matches!(ip, Ok(IpAddr::V4(v4)) if v4.octets()[1..] == [0, 0, 0]);
            let Ok(ip) = ip else { continue };
            if version {
                continue;
            }
            out += &text[at..found.start()];
            out += &self.ip(ip);
            at = found.start() + trimmed.len();
        }
        out + &text[at..]
    }
}

fn server_word(segment: &str) -> String {
    let lower = segment.to_ascii_lowercase();
    if segment.is_empty() || SERVER_WORDS.contains(&lower.as_str()) || lower.strip_suffix(".view").is_some_and(|w| w.chars().all(|c| c.is_ascii_alphabetic())) {
        return segment.to_string();
    }
    // the file type still tells which decoder was involved
    match lower.rsplit_once('.') {
        Some((_, ext)) if (2..=5).contains(&ext.len()) && ext.chars().all(|c| c.is_ascii_alphanumeric()) => format!("*.{ext}"),
        _ => "*".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clean(line: &str) -> String {
        Cleaner::new(Some("/srv/people/alice".into())).clean(line)
    }

    #[test]
    fn a_failed_subsonic_link_keeps_the_error_and_loses_the_login() {
        let line = "[remote] stream error: error sending request for url (http://music.alice.net:4533/rest/stream.view?v=1.16.1&c=Natki&f=json&u=alice&t=26719a1196d2a940705a59634eb18eab&s=c19b2d&id=77): connection refused (os error 111)";
        assert_eq!(
            clean(line),
            "[remote] stream error: error sending request for url (http://<server-1>:4533/rest/stream.view?c=Natki&f=json&<hidden:v,u,t,s,id>): connection refused (os error 111)"
        );
        let key = clean("error for url (https://nas.local/rest/ping.view?apiKey=nk_secret)");
        assert_eq!(key, "error for url (https://<server-1>/rest/ping.view?<hidden:apiKey>)");
    }

    // the wording of a real failure, in case the http crate ever changes it
    #[tokio::test]
    async fn a_real_connection_error_is_cleaned() {
        let e = reqwest::Client::new().get("http://127.0.0.1:1/rest/stream.view?f=json&u=alice&t=supersecret").send().await.unwrap_err();
        assert!(e.to_string().contains("supersecret"), "the error no longer carries its link: {e}");
        let out = clean(&e.to_string());
        assert!(out.contains("http://127.0.0.1:1/rest/stream.view?f=json&<hidden:u,t>"), "{out}");
    }

    #[test]
    fn a_youtube_link_keeps_what_explains_a_refusal() {
        let line = "[yt-video] range 0-99 transport error for dQw4w9WgXcQ: error sending request for url (https://rr3---sn-8qj-nbo66.googlevideo.com/videoplayback?expire=1767080000&ip=203.0.113.9&id=o-AB&itag=251&c=IOS&sig=AJfQdSswRQ&pot=Mnabc)";
        let out = clean(line);
        assert!(out.ends_with("(https://*.googlevideo.com/videoplayback?expire=1767080000&ip=<public-ipv4-1>&itag=251&c=IOS&<hidden:id,sig,pot>)"), "{out}");
        assert!(out.contains("range 0-99 transport error for dQw4w9WgXcQ"));
        let v6 = clean("https://rr1.googlevideo.com/videoplayback?ip=2001%3Adb8%3A%3A5&itag=140");
        assert_eq!(v6, "https://*.googlevideo.com/videoplayback?ip=<public-ipv6-1>&itag=140");
        let manifest = clean("https://manifest.googlevideo.com/api/manifest/hls_playlist/ip/203.0.113.9/sig/abc");
        assert_eq!(manifest, "https://*.googlevideo.com/api/…");
    }

    #[test]
    fn a_bracket_inside_a_link_does_not_let_the_rest_out() {
        let out = clean("for url (https://dav.alice.net/remote.php/dav/files/alice/Live_(2020)/song.flac?token=supersecret): timed out");
        assert_eq!(out, "for url (https://<server-1>/remote.php/dav/files/*/*/*.flac?<hidden:token>): timed out");
    }

    #[test]
    fn the_same_address_keeps_its_label() {
        let mut c = Cleaner::default();
        assert_eq!(c.clean("a at 192.168.1.216:47801"), "a at <lan-ip-1 192.168.*>:47801");
        assert_eq!(c.clean("b at 192.168.1.7"), "b at <lan-ip-2 192.168.*>");
        assert_eq!(c.clean("http://192.168.1.216:47801/hello"), "http://<lan-ip-1 192.168.*>:47801/hello");
        assert_eq!(c.clean("https://one.example/rest and https://two.example/rest"), "https://<server-1>/rest and https://<server-2>/rest");
        assert_eq!(c.clean("https://one.example/rest"), "https://<server-1>/rest");
        assert_eq!(c.clean("tailscale 100.100.1.2, wan 203.0.113.9, v6 fe80::1 and 2001:db8::5."), "tailscale <shared-ip-1 100.*>, wan <public-ipv4-1>, v6 <lan-ipv6-1 fe80> and <public-ipv6-1>.");
    }

    #[test]
    fn logins_outside_links_are_hidden() {
        for line in [
            "Cookie: SAPISID=abcdef/ghi; HSID=zzz",
            "Authorization: Bearer supersecretvalue",
            r#"{"access_token":"supersecretvalue","expires_in":3600}"#,
            "sp_dc=supersecretvalue; path=/",
            r#"password: Some("supersecretvalue")"#,
            "X-Plex-Token: supersecretvalue",
            "__Secure-3PSID=supersecretvalue",
            "/rest/ping.view?u=alice&t=supersecretvalue&s=abc",
            "socks5://alice:supersecretvalue@203.0.113.9:1080",
            "wrote to alice@example.com",
        ] {
            let out = clean(line);
            for secret in ["supersecretvalue", "abcdef", "zzz", "alice", "203.0.113"] {
                assert!(!out.contains(secret), "{line} -> {out}");
            }
        }
        assert_eq!(clean("socks5://alice:pw@203.0.113.9:1080 refused"), "socks5://<login>@<public-ipv4-1>:1080 refused");
    }

    #[test]
    fn home_folders_become_a_tilde() {
        assert_eq!(clean("/home/alice/Music/a.flac: No such file (os error 2)"), "~/Music/a.flac: No such file (os error 2)");
        assert_eq!(clean("couldn't open /home/alice: permission denied"), "couldn't open ~: permission denied");
        assert_eq!(clean(r"C:\Users\Alice Tran\AppData\Roaming\Natki\Library.json"), r"~\AppData\Roaming\Natki\Library.json");
        assert_eq!(clean(r#""C:\\Users\\Alice\\Music""#), r#""~\\Music""#);
        assert_eq!(clean("/srv/people/alice/Natki"), "~/Natki");
        assert_eq!(clean("/run/media/alice/disk/a.mp3"), "/run/media/<user>/disk/a.mp3");
    }

    #[test]
    fn what_explains_a_bug_is_untouched() {
        for line in [
            "natki 2.10.0 (linux/x86_64)",
            "gpu ready: NVIDIA GeForce RTX 3050 Laptop GPU (DiscreteGpu, Vulkan, fallback=false)",
            "surface ready: Bgra8Unorm Srgb Opaque",
            "[stream] ok 4QePrv24TBU via VISIONOS (codec=AAC, ip=V4, pot=false)",
            "[vocal-sync] frames=24332 best=0.479 runner=0.446 sharp=0.07 z=2.79 off=-200ms conf=0.49",
            "[remote] stream HTTP 403",
            "panic: panicked at native/src/shell/mod.rs:812:9: index out of bounds: the len is 3 but the index is 7",
            "driver 32.0.15.7680",
            "called std::backend::add::fade at 12:30:45 with Chrome/131.0.0.0",
            "[link] link server listening on 0.0.0.0:47801, lan address None",
        ] {
            assert_eq!(clean(line), line);
        }
    }

    #[test]
    fn cleaning_twice_changes_nothing() {
        let once = clean("https://nas.local:8096/Audio/x/universal?api_key=abc&container=flac from 203.0.113.9 at /home/alice/x, Cookie: a=b");
        assert_eq!(clean(&once), once);
    }
}
