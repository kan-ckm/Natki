// scrobbling, telling last.fm and listenbrainz what's playing and what was listened to, the way the phone does

use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::time::Duration;

const LASTFM_API: &str = "https://ws.audioscrobbler.com/2.0/";
const LISTENBRAINZ_API: &str = "https://api.listenbrainz.org/1";

// the keys a build can carry so people don't have to make their own, and settings can override them
pub const LASTFM_KEY: Option<&str> = option_env!("LASTFM_API_KEY");
pub const LASTFM_SECRET: Option<&str> = option_env!("LASTFM_SECRET");

// one song as a scrobble site wants it
#[derive(Clone, Debug)]
pub struct Listen {
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub duration_secs: Option<i64>,
    // when it started, in unix seconds
    pub started_at: i64,
    pub video_id: Option<String>,
}

// what scrobbling needs from settings, copied so a request never holds the settings lock
#[derive(Clone, Debug, Default)]
pub struct Accounts {
    pub lastfm_key: String,
    pub lastfm_secret: String,
    pub lastfm_session: String,
    pub listenbrainz_token: String,
}

impl Accounts {
    pub fn lastfm_ready(&self) -> bool {
        !self.lastfm_key.is_empty() && !self.lastfm_secret.is_empty() && !self.lastfm_session.is_empty()
    }

    pub fn listenbrainz_ready(&self) -> bool {
        !self.listenbrainz_token.trim().is_empty()
    }
}

// tells every connected site the song just started, errors stay quiet since a missed now playing costs nothing
pub async fn now_playing(http: &reqwest::Client, accounts: &Accounts, listen: &Listen) {
    if accounts.lastfm_ready() {
        let mut p = track_params(listen, false);
        p.insert("method", "track.updateNowPlaying".into());
        let _ = lastfm_call(http, accounts, p, true).await;
    }
    if accounts.listenbrainz_ready() {
        let _ = listenbrainz_submit(http, &accounts.listenbrainz_token, "playing_now", listen).await;
    }
}

// sends a finished listen, and the error says which site didn't take it
pub async fn scrobble(http: &reqwest::Client, accounts: &Accounts, listen: &Listen) -> Result<(), String> {
    let mut failed = Vec::new();
    if accounts.lastfm_ready() {
        let mut p = track_params(listen, true);
        p.insert("method", "track.scrobble".into());
        if lastfm_call(http, accounts, p, true).await.is_err() {
            failed.push("Last.fm");
        }
    }
    if accounts.listenbrainz_ready() && listenbrainz_submit(http, &accounts.listenbrainz_token, "single", listen).await.is_err() {
        failed.push("ListenBrainz");
    }
    if failed.is_empty() {
        Ok(())
    } else {
        Err(failed.join(" and "))
    }
}

fn track_params(listen: &Listen, with_time: bool) -> BTreeMap<&'static str, String> {
    let mut p = BTreeMap::new();
    p.insert("artist", listen.artist.clone());
    p.insert("track", listen.title.clone());
    if let Some(album) = listen.album.as_ref().filter(|a| !a.is_empty()) {
        p.insert("album", album.clone());
    }
    if let Some(d) = listen.duration_secs.filter(|d| *d > 0) {
        p.insert("duration", d.to_string());
    }
    if with_time {
        p.insert("timestamp", listen.started_at.to_string());
    }
    p
}

// last.fm signs every call with the parameters sorted by name, run together with the secret on the end and hashed with md5
async fn lastfm_call(http: &reqwest::Client, accounts: &Accounts, mut params: BTreeMap<&'static str, String>, with_session: bool) -> Result<Value, String> {
    params.insert("api_key", accounts.lastfm_key.clone());
    if with_session {
        params.insert("sk", accounts.lastfm_session.clone());
    }
    let mut raw = String::new();
    for (k, v) in &params {
        raw.push_str(k);
        raw.push_str(v);
    }
    raw.push_str(&accounts.lastfm_secret);
    params.insert("api_sig", md5_hex(raw.as_bytes()));
    params.insert("format", "json".into());
    let response = http.post(LASTFM_API).form(&params).timeout(Duration::from_secs(15)).send().await.map_err(|_| "Couldn't reach Last.fm.".to_string())?;
    let body: Value = response.json().await.map_err(|_| "Last.fm sent something unexpected.".to_string())?;
    if let Some(message) = body.get("message").and_then(Value::as_str).filter(|_| body.get("error").is_some()) {
        return Err(message.to_string());
    }
    Ok(body)
}

// the first step of signing in, a token people approve on last.fm's own page
pub async fn lastfm_token(http: &reqwest::Client, key: &str, secret: &str) -> Result<String, String> {
    let accounts = Accounts { lastfm_key: key.into(), lastfm_secret: secret.into(), ..Default::default() };
    let mut p = BTreeMap::new();
    p.insert("method", "auth.getToken".to_string());
    let body = lastfm_call(http, &accounts, p, false).await?;
    body.get("token").and_then(Value::as_str).map(str::to_string).ok_or_else(|| "Last.fm didn't hand out a sign-in token.".into())
}

pub fn lastfm_approve_url(key: &str, token: &str) -> String {
    format!("https://www.last.fm/api/auth/?api_key={key}&token={token}")
}

// once the token is approved it trades for a session that never expires, none while it's still waiting
pub async fn lastfm_session(http: &reqwest::Client, key: &str, secret: &str, token: &str) -> Option<(String, String)> {
    let accounts = Accounts { lastfm_key: key.into(), lastfm_secret: secret.into(), ..Default::default() };
    let mut p = BTreeMap::new();
    p.insert("method", "auth.getSession".to_string());
    p.insert("token", token.to_string());
    let body = lastfm_call(http, &accounts, p, false).await.ok()?;
    let session = body.get("session")?;
    Some((session.get("name")?.as_str()?.to_string(), session.get("key")?.as_str()?.to_string()))
}

async fn listenbrainz_submit(http: &reqwest::Client, token: &str, kind: &str, listen: &Listen) -> Result<(), String> {
    let mut info = json!({ "submission_client": "Natki", "submission_client_version": env!("CARGO_PKG_VERSION") });
    if let Some(d) = listen.duration_secs.filter(|d| *d > 0) {
        info["duration_ms"] = json!(d * 1000);
    }
    if let Some(id) = &listen.video_id {
        info["origin_url"] = json!(format!("https://music.youtube.com/watch?v={id}"));
        info["music_service"] = json!("music.youtube.com");
    }
    let mut meta = json!({ "artist_name": listen.artist, "track_name": listen.title, "additional_info": info });
    if let Some(album) = listen.album.as_ref().filter(|a| !a.is_empty()) {
        meta["release_name"] = json!(album);
    }
    let mut entry = json!({ "track_metadata": meta });
    if kind == "single" {
        entry["listened_at"] = json!(listen.started_at);
    }
    let body = json!({ "listen_type": kind, "payload": [entry] });
    let response = http
        .post(format!("{LISTENBRAINZ_API}/submit-listens"))
        .header("Authorization", format!("Token {}", token.trim()))
        .json(&body)
        .timeout(Duration::from_secs(15))
        .send()
        .await
        .map_err(|_| "Couldn't reach ListenBrainz.".to_string())?;
    if response.status().is_success() {
        Ok(())
    } else {
        Err(format!("ListenBrainz said no ({}).", response.status().as_u16()))
    }
}

// checks a listenbrainz token, answering the account's name when it works
pub async fn listenbrainz_user(http: &reqwest::Client, token: &str) -> Result<String, String> {
    let response = http
        .get(format!("{LISTENBRAINZ_API}/validate-token"))
        .header("Authorization", format!("Token {}", token.trim()))
        .timeout(Duration::from_secs(12))
        .send()
        .await
        .map_err(|_| "Couldn't reach ListenBrainz. Check your connection.".to_string())?;
    let body: Value = response.json().await.map_err(|_| "ListenBrainz sent something unexpected.".to_string())?;
    if body.get("valid").and_then(Value::as_bool) == Some(true) {
        Ok(body.get("user_name").and_then(Value::as_str).unwrap_or("you").to_string())
    } else {
        Err("That token didn't work. Copy it again from your ListenBrainz settings.".into())
    }
}

// md5 only for last.fm's signatures, small enough to keep here instead of pulling in a crate
pub fn md5_hex(input: &[u8]) -> String {
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11,
        16, 23, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    let k: Vec<u32> = (0..64).map(|i| ((i as f64 + 1.0).sin().abs() * 4294967296.0) as u32).collect();
    let (mut a0, mut b0, mut c0, mut d0) = (0x67452301u32, 0xefcdab89u32, 0x98badcfeu32, 0x10325476u32);
    let mut msg = input.to_vec();
    let bits = (input.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bits.to_le_bytes());
    for chunk in msg.chunks(64) {
        let m: Vec<u32> = chunk.chunks(4).map(|w| u32::from_le_bytes([w[0], w[1], w[2], w[3]])).collect();
        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
        for i in 0..64 {
            let (f, g) = match i / 16 {
                0 => ((b & c) | (!b & d), i),
                1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let f = f.wrapping_add(a).wrapping_add(k[i]).wrapping_add(m[g]);
            a = d;
            d = c;
            c = b;
            b = b.wrapping_add(f.rotate_left(S[i]));
        }
        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }
    [a0, b0, c0, d0].iter().flat_map(|v| v.to_le_bytes()).map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn md5_matches_known_answers() {
        assert_eq!(md5_hex(b""), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(md5_hex(b"The quick brown fox jumps over the lazy dog"), "9e107d9d372bb6826bd81d3542a419d6");
        assert_eq!(md5_hex(&[b'a'; 100]), "36a92cc94a9e0fa21f625f8bfb007adf");
    }
}
