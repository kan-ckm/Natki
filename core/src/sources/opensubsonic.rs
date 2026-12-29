// OpenSubsonic / Subsonic API client (Navidrome, Gonic, epoupon/lms, Airsonic-Advanced, Ampache, Funkwhale, Melodee)
// prefers apiKeyAuthentication (omits `u` per OpenSubsonic error 43) and falls back to legacy MD5 token/salt auth

use super::{
    cover_uri, encode_remote_collection_id, format_lrc_timestamp, source_tag, RemoteAccount,
    RemoteBrowseResult, RemoteCollection, RemoteSecret, RemoteStreamInfo, RemoteTestResult,
    ServerKind, TranscodePolicy, CLIENT_NAME,
};
use crate::youtube::models::{AlbumItem, ArtistRef, PlaylistItem, SongItem, AlbumRef};
use serde_json::{json, Value};
use std::time::Instant;
use uuid::Uuid;

const API_VERSION: &str = "1.16.1";

pub fn auth_query_params(account: &RemoteAccount, secret: &RemoteSecret, salt_override: Option<&str>) -> Vec<(String, String)> {
    let mut params = vec![
        ("v".to_string(), API_VERSION.to_string()),
        ("c".to_string(), CLIENT_NAME.to_string()),
        ("f".to_string(), "json".to_string()),
    ];
    if !secret.api_key.trim().is_empty() {
        // OpenSubsonic spec: sending `u` alongside `apiKey` must return error 43
        params.push(("apiKey".to_string(), secret.api_key.trim().to_string()));
    } else {
        let salt = salt_override
            .map(str::to_string)
            .unwrap_or_else(|| Uuid::new_v4().simple().to_string()[..12].to_string());
        let token = md5_hex(format!("{}{salt}", secret.password).as_bytes());
        params.push(("u".to_string(), account.username.clone()));
        params.push(("t".to_string(), token));
        params.push(("s".to_string(), salt));
    }
    params
}

fn rest_url(account: &RemoteAccount, endpoint: &str) -> String {
    format!("{}/rest/{endpoint}.view", account.base_url.trim_end_matches('/'))
}

async fn get_json(
    client: &reqwest::Client,
    account: &RemoteAccount,
    secret: &RemoteSecret,
    endpoint: &str,
    extra: &[(&str, &str)],
) -> Result<Value, String> {
    let mut params = auth_query_params(account, secret, None);
    for &(k, v) in extra {
        params.push((k.to_string(), v.to_string()));
    }
    let resp = client
        .get(rest_url(account, endpoint))
        .query(&params)
        .send()
        .await
        .map_err(|e| format!("Couldn't reach server: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Server returned HTTP {}.", resp.status().as_u16()));
    }
    let body: Value = resp
        .json()
        .await
        .map_err(|e| format!("Invalid OpenSubsonic response: {e}"))?;
    parse_subsonic_envelope(&body)
}

pub fn parse_subsonic_envelope(body: &Value) -> Result<Value, String> {
    let inner = body
        .get("subsonic-response")
        .ok_or_else(|| "Server did not return a Subsonic response.".to_string())?;
    if inner.get("status").and_then(Value::as_str) == Some("ok") {
        Ok(inner.clone())
    } else {
        let msg = inner
            .pointer("/error/message")
            .and_then(Value::as_str)
            .unwrap_or("Authentication or request failed.");
        Err(msg.to_string())
    }
}

pub async fn test_connection(
    client: &reqwest::Client,
    account: &RemoteAccount,
    secret: &RemoteSecret,
) -> Result<RemoteTestResult, String> {
    if secret.api_key.trim().is_empty() && (account.username.trim().is_empty() || secret.password.is_empty()) {
        return Err("Enter an API key or username and password.".into());
    }
    let started = Instant::now();
    let ping = get_json(client, account, secret, "ping", &[]).await?;
    let latency_ms = started.elapsed().as_millis() as u64;
    let server_name = ping
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("OpenSubsonic")
        .to_string();
    let server_version = ping
        .get("serverVersion")
        .or_else(|| ping.get("version"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let extensions = get_json(client, account, secret, "getOpenSubsonicExtensions", &[])
        .await
        .ok()
        .map(|v| parse_extensions(&v))
        .unwrap_or_default();
    let auth_mode = if !secret.api_key.trim().is_empty() {
        "API key"
    } else {
        "MD5 token"
    }
    .to_string();
    Ok(RemoteTestResult {
        server_name,
        server_version,
        extensions,
        auth_mode,
        latency_ms,
        access_token: None,
        user_id: None,
    })
}

fn parse_extensions(body: &Value) -> Vec<String> {
    body.get("openSubsonicExtensions")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|e| e.get("name").and_then(Value::as_str).map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

pub async fn browse(
    client: &reqwest::Client,
    account: &RemoteAccount,
    secret: &RemoteSecret,
    query: Option<&str>,
) -> Result<RemoteBrowseResult, String> {
    if let Some(q) = query {
        let data = get_json(
            client,
            account,
            secret,
            "search3",
            &[("query", q), ("albumCount", "24"), ("songCount", "50"), ("artistCount", "0")],
        )
        .await?;
        Ok(parse_search3(&account.id, &data))
    } else {
        let (albums_res, playlists_res, songs_res) = tokio::join!(
            get_json(client, account, secret, "getAlbumList2", &[("type", "newest"), ("size", "30")]),
            get_json(client, account, secret, "getPlaylists", &[]),
            get_json(client, account, secret, "getRandomSongs", &[("size", "24")]),
        );
        let albums = albums_res
            .ok()
            .and_then(|v| v.pointer("/albumList2/album").and_then(Value::as_array).cloned())
            .map(|arr| arr.iter().filter_map(|x| map_album(&account.id, x)).collect())
            .unwrap_or_default();
        let playlists = playlists_res
            .ok()
            .and_then(|v| v.pointer("/playlists/playlist").and_then(Value::as_array).cloned())
            .map(|arr| arr.iter().filter_map(|x| map_playlist(&account.id, x)).collect())
            .unwrap_or_default();
        let songs = songs_res
            .ok()
            .and_then(|v| v.pointer("/randomSongs/song").and_then(Value::as_array).cloned())
            .map(|arr| arr.iter().filter_map(|x| map_song(&account.id, x)).collect())
            .unwrap_or_default();
        Ok(RemoteBrowseResult {
            account_id: account.id.clone(),
            albums,
            playlists,
            songs,
        })
    }
}

pub fn parse_search3(account_id: &str, data: &Value) -> RemoteBrowseResult {
    let albums = data
        .pointer("/searchResult3/album")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(|x| map_album(account_id, x)).collect())
        .unwrap_or_default();
    let songs = data
        .pointer("/searchResult3/song")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(|x| map_song(account_id, x)).collect())
        .unwrap_or_default();
    RemoteBrowseResult {
        account_id: account_id.to_string(),
        albums,
        playlists: Vec::new(),
        songs,
    }
}

pub async fn album_tracks(
    client: &reqwest::Client,
    account: &RemoteAccount,
    secret: &RemoteSecret,
    album_id: &str,
) -> Result<RemoteCollection, String> {
    let data = get_json(client, account, secret, "getAlbum", &[("id", album_id)]).await?;
    parse_album_collection(&account.id, &data)
}

pub fn parse_album_collection(account_id: &str, data: &Value) -> Result<RemoteCollection, String> {
    let alb = data
        .get("album")
        .ok_or_else(|| "Album details were missing.".to_string())?;
    let title = alb.get("name").and_then(Value::as_str).unwrap_or("Album").to_string();
    let artist = alb.get("artist").and_then(Value::as_str).unwrap_or("").to_string();
    let year = alb.get("year").and_then(Value::as_i64);
    let subtitle = match (artist.is_empty(), year) {
        (false, Some(y)) => format!("{artist} · {y}"),
        (false, None) => artist,
        (true, Some(y)) => y.to_string(),
        (true, None) => "Album".into(),
    };
    let cover = alb
        .get("coverArt")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(|c| cover_uri(ServerKind::OpenSubsonic, account_id, c));
    let songs = alb
        .get("song")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(|x| map_song(account_id, x)).collect())
        .unwrap_or_default();
    Ok(RemoteCollection { title, subtitle, cover, songs })
}

pub async fn playlist_tracks(
    client: &reqwest::Client,
    account: &RemoteAccount,
    secret: &RemoteSecret,
    playlist_id: &str,
) -> Result<RemoteCollection, String> {
    let data = get_json(client, account, secret, "getPlaylist", &[("id", playlist_id)]).await?;
    let pl = data
        .get("playlist")
        .ok_or_else(|| "Playlist details were missing.".to_string())?;
    let title = pl.get("name").and_then(Value::as_str).unwrap_or("Playlist").to_string();
    let songs: Vec<SongItem> = pl
        .get("entry")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(|x| map_song(&account.id, x)).collect())
        .unwrap_or_default();
    let subtitle = format!("{} · {} songs", account.name, songs.len());
    let cover = pl
        .get("coverArt")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(|c| cover_uri(ServerKind::OpenSubsonic, &account.id, c));
    Ok(RemoteCollection { title, subtitle, cover, songs })
}

pub async fn resolve_stream(
    client: &reqwest::Client,
    account: &RemoteAccount,
    secret: &RemoteSecret,
    song: &SongItem,
) -> Result<RemoteStreamInfo, String> {
    let max_kbps = account.transcode_policy.max_bitrate_kbps();
    let supports_transcode_ext = account.extensions.iter().any(|e| e == "transcoding");
    let mut transcoded = false;
    let mut mime: Option<String> = None;
    let mut codec = String::new();
    let mut url = String::new();

    if let (Some(kbps), true) = (max_kbps, supports_transcode_ext) {
        let decision_url = rest_url(account, "getTranscodeDecision");
        let params = auth_query_params(account, secret, None);
        let payload = json!({
            "mediaType": "song",
            "mediaId": song.id,
            "clientInfo": {
                "name": CLIENT_NAME,
                "platform": std::env::consts::OS,
                "maxAudioBitrate": kbps * 1000,
                "directPlayProfiles": [{
                    "containers": ["flac", "mp3", "m4a", "mp4", "ogg", "opus", "wav", "aiff"],
                    "audioCodecs": ["flac", "mp3", "aac", "alac", "vorbis", "opus", "pcm"],
                    "maxAudioChannels": 2
                }],
                "transcodingProfiles": [{
                    "container": "ogg",
                    "audioCodec": "opus",
                    "protocol": "http",
                    "maxAudioChannels": 2
                }]
            }
        });
        if let Ok(resp) = client.post(&decision_url).query(&params).json(&payload).send().await {
            if let Ok(body) = resp.json::<Value>().await {
                if let Ok(inner) = parse_subsonic_envelope(&body) {
                    if let Some(decision) = inner.get("transcodeDecision") {
                        let can_transcode = decision.get("canTranscode").and_then(Value::as_bool).unwrap_or(false);
                        let transcode_params = decision.get("transcodeParams").and_then(Value::as_str).unwrap_or("");
                        if can_transcode && !transcode_params.is_empty() {
                            let mut q = auth_query_params(account, secret, None);
                            q.push(("mediaId".into(), song.id.clone()));
                            q.push(("mediaType".into(), "song".into()));
                            q.push(("transcodeParams".into(), transcode_params.to_string()));
                            url = build_url_with_query(&rest_url(account, "getTranscodeStream"), &q)?;
                            transcoded = true;
                            codec = "OPUS".into();
                            mime = Some("audio/ogg".into());
                        }
                    }
                }
            }
        }
    }

    if url.is_empty() {
        let mut q = auth_query_params(account, secret, None);
        q.push(("id".into(), song.id.clone()));
        match account.transcode_policy {
            TranscodePolicy::DirectPlay => {
                q.push(("format".into(), "raw".into()));
            }
            policy => {
                if let Some(kbps) = policy.max_bitrate_kbps() {
                    q.push(("maxBitRate".into(), kbps.to_string()));
                    q.push(("format".into(), "opus".into()));
                    transcoded = true;
                    codec = "OPUS".into();
                    mime = Some("audio/ogg".into());
                }
            }
        }
        url = build_url_with_query(&rest_url(account, "stream"), &q)?;
    }

    Ok(RemoteStreamInfo {
        url,
        headers: Vec::new(),
        codec,
        mime,
        bitrate_kbps: max_kbps.map(i64::from),
        sample_rate: None,
        file_size: None,
        duration_secs: song.duration.map(|d| d as f64),
        replay_gain: None,
        transcoded,
        live: false,
        allow_invalid_certs: account.allow_invalid_certs,
        provider_label: format!("{} ({})", account.name, ServerKind::OpenSubsonic.label()),
    })
}

pub async fn fetch_cover(
    client: &reqwest::Client,
    account: &RemoteAccount,
    secret: &RemoteSecret,
    cover_id: &str,
) -> Option<Vec<u8>> {
    let mut params = auth_query_params(account, secret, None);
    params.push(("id".into(), cover_id.to_string()));
    params.push(("size".into(), "600".into()));
    let resp = client.get(rest_url(account, "getCoverArt")).query(&params).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let bytes = resp.bytes().await.ok()?;
    (!bytes.is_empty()).then(|| bytes.to_vec())
}

pub async fn fetch_lyrics(
    client: &reqwest::Client,
    account: &RemoteAccount,
    secret: &RemoteSecret,
    song: &SongItem,
) -> Option<String> {
    if let Ok(data) = get_json(client, account, secret, "getLyricsBySongId", &[("id", &song.id)]).await {
        if let Some(lrc) = parse_structured_lyrics(&data) {
            return Some(lrc);
        }
    }
    let artist = song.artists.first().map(|a| a.name.as_str()).unwrap_or("");
    let data = get_json(client, account, secret, "getLyrics", &[("artist", artist), ("title", &song.title)]).await.ok()?;
    let value = data.pointer("/lyrics/value").and_then(Value::as_str)?.trim();
    (!value.is_empty()).then(|| value.to_string())
}

pub fn parse_structured_lyrics(data: &Value) -> Option<String> {
    let list = data.pointer("/lyricsList/structuredLyrics").and_then(Value::as_array)?;
    let chosen = list
        .iter()
        .find(|entry| entry.get("synced").and_then(Value::as_bool).unwrap_or(false))
        .or_else(|| list.first())?;
    let synced = chosen.get("synced").and_then(Value::as_bool).unwrap_or(false);
    let lines = chosen.get("line").and_then(Value::as_array)?;
    let mut out = Vec::with_capacity(lines.len());
    for line in lines {
        let text = line.get("value").and_then(Value::as_str).unwrap_or("").trim();
        if text.is_empty() {
            continue;
        }
        if synced {
            let start = line.get("start").and_then(Value::as_u64).unwrap_or(0);
            out.push(format!("{} {text}", format_lrc_timestamp(start)));
        } else {
            out.push(text.to_string());
        }
    }
    (!out.is_empty()).then(|| out.join("\n"))
}

pub async fn scrobble(
    client: &reqwest::Client,
    account: &RemoteAccount,
    secret: &RemoteSecret,
    song_id: &str,
    submission: bool,
) {
    let sub_flag = if submission { "true" } else { "false" };
    let _ = get_json(client, account, secret, "scrobble", &[("id", song_id), ("submission", sub_flag)]).await;
}

fn build_url_with_query(base: &str, params: &[(String, String)]) -> Result<String, String> {
    let mut url = url::Url::parse(base).map_err(|_| "Invalid server URL.".to_string())?;
    {
        let mut pairs = url.query_pairs_mut();
        for (k, v) in params {
            pairs.append_pair(k, v);
        }
    }
    Ok(url.into())
}

fn map_album(account_id: &str, v: &Value) -> Option<AlbumItem> {
    let raw_id = v.get("id").and_then(Value::as_str)?;
    let title = v.get("name").or_else(|| v.get("title")).and_then(Value::as_str).unwrap_or("Album").to_string();
    let artist = v.get("artist").and_then(Value::as_str).unwrap_or("").to_string();
    let thumb = v
        .get("coverArt")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(|c| cover_uri(ServerKind::OpenSubsonic, account_id, c))
        .unwrap_or_default();
    Some(AlbumItem {
        browse_id: encode_remote_collection_id(account_id, raw_id),
        playlist_id: None,
        title,
        artists: if artist.is_empty() {
            Vec::new()
        } else {
            vec![ArtistRef { name: artist, id: None }]
        },
        year: v.get("year").and_then(Value::as_i64),
        thumbnail: thumb,
        explicit: false,
    })
}

fn map_playlist(account_id: &str, v: &Value) -> Option<PlaylistItem> {
    let raw_id = v.get("id").and_then(Value::as_str)?;
    let title = v.get("name").and_then(Value::as_str).unwrap_or("Playlist").to_string();
    let count = v.get("songCount").and_then(Value::as_u64);
    let thumb = v
        .get("coverArt")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(|c| cover_uri(ServerKind::OpenSubsonic, account_id, c));
    Some(PlaylistItem {
        id: encode_remote_collection_id(account_id, raw_id),
        title,
        author: v.get("owner").and_then(Value::as_str).map(str::to_string),
        song_count_text: count.map(|n| format!("{n} songs")),
        thumbnail: thumb,
    })
}

fn map_song(account_id: &str, v: &Value) -> Option<SongItem> {
    let id = v.get("id").and_then(Value::as_str)?.to_string();
    let title = v.get("title").and_then(Value::as_str).unwrap_or("Track").to_string();
    let artist = v.get("artist").and_then(Value::as_str).unwrap_or("").to_string();
    let album_name = v.get("album").and_then(Value::as_str).unwrap_or("");
    let album_id = v.get("albumId").and_then(Value::as_str).unwrap_or("");
    let album = if !album_name.is_empty() {
        Some(AlbumRef {
            name: album_name.to_string(),
            id: if album_id.is_empty() {
                String::new()
            } else {
                encode_remote_collection_id(account_id, album_id)
            },
        })
    } else {
        None
    };
    let thumb = v
        .get("coverArt")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(|c| cover_uri(ServerKind::OpenSubsonic, account_id, c))
        .unwrap_or_default();
    Some(SongItem {
        id,
        title,
        artists: if artist.is_empty() {
            Vec::new()
        } else {
            vec![ArtistRef { name: artist, id: None }]
        },
        album,
        duration: v.get("duration").and_then(Value::as_i64),
        thumbnail: thumb,
        explicit: false,
        music_video_type: None,
        source: Some(source_tag(ServerKind::OpenSubsonic, account_id)),
    })
}

// compact RFC 1321 MD5 implementation so OpenSubsonic legacy token/salt auth needs zero extra crates
pub fn md5_hex(input: &[u8]) -> String {
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22,
        5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20,
        4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23,
        6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    const K: [u32; 64] = [
        0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613, 0xfd469501,
        0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193, 0xa679438e, 0x49b40821,
        0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d, 0x02441453, 0xd8a1e681, 0xe7d3fbc8,
        0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed, 0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a,
        0xfffa3942, 0x8771f681, 0x6d9d6122, 0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70,
        0x289b7ec6, 0xeaa127fa, 0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665,
        0xf4292244, 0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
        0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb, 0xeb86d391,
    ];

    let mut msg = input.to_vec();
    let bit_len = (input.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_le_bytes());

    let (mut a0, mut b0, mut c0, mut d0): (u32, u32, u32, u32) =
        (0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476);

    for chunk in msg.chunks_exact(64) {
        let mut m = [0u32; 16];
        for (i, w) in m.iter_mut().enumerate() {
            *w = u32::from_le_bytes([chunk[i * 4], chunk[i * 4 + 1], chunk[i * 4 + 2], chunk[i * 4 + 3]]);
        }
        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
        for i in 0..64 {
            let (f, g) = match i {
                0..=15 => ((b & c) | ((!b) & d), i),
                16..=31 => ((d & b) | ((!d) & c), (5 * i + 1) % 16),
                32..=47 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | (!d)), (7 * i) % 16),
            };
            let temp = d;
            d = c;
            c = b;
            let sum = a.wrapping_add(f).wrapping_add(K[i]).wrapping_add(m[g]);
            b = b.wrapping_add(sum.rotate_left(S[i]));
            a = temp;
        }
        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }

    let mut digest = [0u8; 16];
    digest[0..4].copy_from_slice(&a0.to_le_bytes());
    digest[4..8].copy_from_slice(&b0.to_le_bytes());
    digest[8..12].copy_from_slice(&c0.to_le_bytes());
    digest[12..16].copy_from_slice(&d0.to_le_bytes());
    let mut out = String::with_capacity(32);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_account() -> RemoteAccount {
        RemoteAccount {
            id: "srv1".into(),
            kind: ServerKind::OpenSubsonic,
            name: "Navidrome".into(),
            base_url: "https://music.local".into(),
            username: "alice".into(),
            enabled: true,
            allow_insecure_http: false,
            allow_invalid_certs: false,
            transcode_policy: TranscodePolicy::DirectPlay,
            server_version: String::new(),
            extensions: vec!["apiKeyAuthentication".into(), "songLyrics".into()],
            created_at: 0,
        }
    }

    #[test]
    fn md5_matches_rfc1321_vectors() {
        assert_eq!(md5_hex(b""), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(md5_hex(b"abc"), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(md5_hex(b"message digest"), "f96b697d7cb7938d525a2f31aaf161d0");
    }

    #[test]
    fn api_key_auth_omits_username_while_legacy_uses_md5_salt() {
        let acc = sample_account();
        let key_secret = RemoteSecret { api_key: "nk_secret".into(), ..Default::default() };
        let key_params = auth_query_params(&acc, &key_secret, None);
        assert!(key_params.iter().any(|(k, v)| k == "apiKey" && v == "nk_secret"));
        assert!(!key_params.iter().any(|(k, _)| k == "u"));

        let pw_secret = RemoteSecret { password: "pw".into(), ..Default::default() };
        let pw_params = auth_query_params(&acc, &pw_secret, Some("c19b2d"));
        assert!(pw_params.iter().any(|(k, v)| k == "u" && v == "alice"));
        assert!(pw_params.iter().any(|(k, v)| k == "s" && v == "c19b2d"));
        assert!(pw_params.iter().any(|(k, v)| k == "t" && v == &md5_hex(b"pwc19b2d")));
    }

    #[test]
    fn parses_subsonic_envelope_search_and_structured_lyrics() {
        let err = json!({ "subsonic-response": { "status": "failed", "error": { "code": 40, "message": "Wrong credentials" } } });
        assert_eq!(parse_subsonic_envelope(&err).unwrap_err(), "Wrong credentials");

        let search = json!({
            "subsonic-response": {
                "status": "ok",
                "searchResult3": {
                    "album": [{ "id": "a1", "name": "Midnight", "artist": "Synth", "year": 2024, "coverArt": "al-1" }],
                    "song": [{ "id": "s1", "title": "Drive", "artist": "Synth", "album": "Midnight", "albumId": "a1", "duration": 215, "coverArt": "so-1" }]
                }
            }
        });
        let inner = parse_subsonic_envelope(&search).unwrap();
        let res = parse_search3("srv1", &inner);
        assert_eq!(res.albums.len(), 1);
        assert_eq!(res.albums[0].browse_id, "remote:srv1:a1");
        assert_eq!(res.songs[0].source.as_deref(), Some("sub:srv1"));
        assert_eq!(res.songs[0].thumbnail, "remote-art:sub:srv1:so-1");

        let lyrics = json!({
            "lyricsList": {
                "structuredLyrics": [
                    { "synced": false, "line": [{ "value": "Plain line" }] },
                    { "synced": true, "line": [{ "start": 12500, "value": "Hello world" }, { "start": 65000, "value": "Second" }] }
                ]
            }
        });
        assert_eq!(parse_structured_lyrics(&lyrics).unwrap(), "[00:12.50] Hello world\n[01:05.00] Second");
    }
}
