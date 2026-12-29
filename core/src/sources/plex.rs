// Plex Media Server client supporting OAuth PIN (plex.tv) and direct X-Plex-Token auth
// Uses X-Plex-Token header on requests so tokens are never persisted inside saved URLs

use super::{
    cover_uri, encode_remote_collection_id, source_tag, DiscoveredServer, PlexPinPoll, PlexPinStart,
    RemoteAccount, RemoteBrowseResult, RemoteCollection, RemoteSecret, RemoteStreamInfo,
    RemoteTestResult, ServerKind, TranscodePolicy, CLIENT_NAME, CLIENT_VERSION,
};
use crate::replaygain::ReplayGainInfo;
use crate::youtube::models::{AlbumItem, AlbumRef, ArtistRef, PlaylistItem, SongItem};
use serde_json::Value;
use std::time::Instant;

const PLEX_TV_API: &str = "https://plex.tv/api/v2";

pub fn plex_headers(secret: &RemoteSecret) -> Vec<(String, String)> {
    let device_id = if secret.device_id.trim().is_empty() {
        "natki-desktop"
    } else {
        secret.device_id.trim()
    };
    let mut headers = vec![
        ("Accept".to_string(), "application/json".to_string()),
        ("X-Plex-Product".to_string(), CLIENT_NAME.to_string()),
        ("X-Plex-Version".to_string(), CLIENT_VERSION.to_string()),
        ("X-Plex-Client-Identifier".to_string(), device_id.to_string()),
        ("X-Plex-Platform".to_string(), "Desktop".to_string()),
    ];
    let token = active_token(secret);
    if !token.is_empty() {
        headers.push(("X-Plex-Token".to_string(), token.to_string()));
    }
    headers
}

fn active_token(secret: &RemoteSecret) -> &str {
    if !secret.access_token.trim().is_empty() {
        secret.access_token.trim()
    } else {
        secret.api_key.trim()
    }
}

fn apply_headers(mut req: reqwest::RequestBuilder, headers: &[(String, String)]) -> reqwest::RequestBuilder {
    for (k, v) in headers {
        req = req.header(k.as_str(), v.as_str());
    }
    req
}

fn base(account: &RemoteAccount) -> &str {
    account.base_url.trim_end_matches('/')
}

pub fn build_pin_auth_url(device_id: &str, code: &str) -> String {
    let mut params = url::form_urlencoded::Serializer::new(String::new());
    params.append_pair("clientID", device_id);
    params.append_pair("code", code);
    params.append_pair("context[device][product]", CLIENT_NAME);
    format!("https://app.plex.tv/auth#?{}", params.finish())
}

pub fn parse_pin_response(body: &Value) -> Result<(u64, String, Option<String>), String> {
    let id = body
        .get("id")
        .and_then(Value::as_u64)
        .ok_or_else(|| "Plex returned an invalid PIN response.".to_string())?;
    let code = body
        .get("code")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let token = body
        .get("authToken")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    Ok((id, code, token))
}

pub async fn start_pin(client: &reqwest::Client, device_id: &str) -> Result<PlexPinStart, String> {
    let secret = RemoteSecret {
        device_id: device_id.to_string(),
        ..Default::default()
    };
    let resp = apply_headers(
        client.post(format!("{PLEX_TV_API}/pins?strong=true")),
        &plex_headers(&secret),
    )
    .send()
    .await
    .map_err(|e| format!("Couldn't reach Plex: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Plex returned HTTP {}.", resp.status().as_u16()));
    }
    let body: Value = resp.json().await.map_err(|e| format!("Invalid Plex response: {e}"))?;
    let (id, code, _) = parse_pin_response(&body)?;
    if code.is_empty() {
        return Err("Plex did not return a PIN code.".into());
    }
    Ok(PlexPinStart {
        id,
        auth_url: build_pin_auth_url(device_id, &code),
        code,
        device_id: device_id.to_string(),
    })
}

pub fn parse_plex_resources(resources: &Value) -> Vec<DiscoveredServer> {
    let Some(list) = resources.as_array() else {
        return Vec::new();
    };
    let mut ranked: Vec<(u8, DiscoveredServer)> = Vec::new();
    for res in list {
        let provides = res.get("provides").and_then(Value::as_str).unwrap_or("");
        if !provides.split(',').any(|p| p.trim().eq_ignore_ascii_case("server")) {
            continue;
        }
        let name = res
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("Plex Media Server")
            .to_string();
        let owned = res.get("owned").and_then(Value::as_bool).unwrap_or(false);
        let Some(conns) = res.get("connections").and_then(Value::as_array) else {
            continue;
        };
        let mut best: Option<(u8, String, String)> = None;
        for c in conns {
            let Some(uri) = c.get("uri").and_then(Value::as_str).filter(|s| !s.is_empty()) else {
                continue;
            };
            let local = c.get("local").and_then(Value::as_bool).unwrap_or(false);
            let relay = c.get("relay").and_then(Value::as_bool).unwrap_or(false);
            let https = c
                .get("protocol")
                .and_then(Value::as_str)
                .map(|p| p.eq_ignore_ascii_case("https"))
                .unwrap_or_else(|| uri.starts_with("https://"));
            let rank = match (local, https, relay) {
                (true, true, false) => 0,
                (true, false, false) => 1,
                (false, true, false) => 2,
                (false, false, false) => 3,
                _ => 4,
            };
            let label = match (local, relay) {
                (true, false) => "Local",
                (_, true) => "Relay",
                _ => "Remote",
            };
            let detail = if owned {
                format!("{label} · Owned")
            } else {
                label.to_string()
            };
            if best.as_ref().is_none_or(|b| rank < b.0) {
                best = Some((rank, uri.trim_end_matches('/').to_string(), detail));
            }
        }
        if let Some((rank, base_url, detail)) = best {
            ranked.push((
                rank,
                DiscoveredServer {
                    kind: ServerKind::Plex,
                    name,
                    base_url,
                    detail,
                },
            ));
        }
    }
    ranked.sort_by_key(|(rank, _)| *rank);
    ranked.into_iter().map(|(_, s)| s).collect()
}

pub async fn poll_pin(
    client: &reqwest::Client,
    pin_id: u64,
    device_id: &str,
) -> Result<PlexPinPoll, String> {
    let secret = RemoteSecret {
        device_id: device_id.to_string(),
        ..Default::default()
    };
    let resp = apply_headers(
        client.get(format!("{PLEX_TV_API}/pins/{pin_id}")),
        &plex_headers(&secret),
    )
    .send()
    .await
    .map_err(|e| format!("Couldn't reach Plex: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Plex returned HTTP {}.", resp.status().as_u16()));
    }
    let body: Value = resp.json().await.map_err(|e| format!("Invalid Plex response: {e}"))?;
    let (_, _, token) = parse_pin_response(&body)?;
    let Some(auth_token) = token else {
        return Ok(PlexPinPoll {
            token: None,
            servers: Vec::new(),
        });
    };
    let authed_secret = RemoteSecret {
        access_token: auth_token.clone(),
        device_id: device_id.to_string(),
        ..Default::default()
    };
    let servers = match apply_headers(
        client.get(format!("{PLEX_TV_API}/resources?includeHttps=1&includeRelay=1")),
        &plex_headers(&authed_secret),
    )
    .send()
    .await
    {
        Ok(r) if r.status().is_success() => r
            .json::<Value>()
            .await
            .ok()
            .map(|v| parse_plex_resources(&v))
            .unwrap_or_default(),
        _ => Vec::new(),
    };
    Ok(PlexPinPoll {
        token: Some(auth_token),
        servers,
    })
}

async fn get_json(
    client: &reqwest::Client,
    account: &RemoteAccount,
    secret: &RemoteSecret,
    path: &str,
) -> Result<Value, String> {
    let url = format!("{}{path}", base(account));
    let resp = apply_headers(client.get(url), &plex_headers(secret))
        .send()
        .await
        .map_err(|e| format!("Couldn't reach server: {e}"))?;
    if resp.status().as_u16() == 401 || resp.status().as_u16() == 403 {
        return Err(format!("Credential check failed (HTTP {}).", resp.status().as_u16()));
    }
    if !resp.status().is_success() {
        return Err(format!("Server returned HTTP {}.", resp.status().as_u16()));
    }
    resp.json::<Value>()
        .await
        .map_err(|e| format!("Invalid Plex response: {e}"))
}

pub async fn test_connection(
    client: &reqwest::Client,
    account: &RemoteAccount,
    secret: &RemoteSecret,
) -> Result<RemoteTestResult, String> {
    if active_token(secret).is_empty() {
        return Err("Sign in with Plex or enter an X-Plex-Token.".into());
    }
    let started = Instant::now();
    let root = get_json(client, account, secret, "/").await?;
    let sections = get_json(client, account, secret, "/library/sections").await?;
    let server_name = root
        .pointer("/MediaContainer/friendlyName")
        .and_then(Value::as_str)
        .unwrap_or("Plex Media Server")
        .to_string();
    let server_version = root
        .pointer("/MediaContainer/version")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let music_count = music_section_keys(&sections).len();
    let auth_mode = if !secret.access_token.trim().is_empty() {
        "Plex OAuth"
    } else {
        "X-Plex-Token"
    };
    Ok(RemoteTestResult {
        server_name,
        server_version: if music_count > 0 {
            format!("{server_version} · {music_count} music")
        } else {
            server_version
        },
        extensions: Vec::new(),
        auth_mode: auth_mode.into(),
        latency_ms: started.elapsed().as_millis() as u64,
        access_token: None,
        user_id: None,
    })
}

fn music_section_keys(sections_json: &Value) -> Vec<String> {
    sections_json
        .pointer("/MediaContainer/Directory")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter(|d| d.get("type").and_then(Value::as_str) == Some("artist"))
                .filter_map(|d| d.get("key").and_then(Value::as_str).map(str::to_string))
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
        let path = {
            let mut encoded = url::form_urlencoded::Serializer::new(String::new());
            encoded.append_pair("query", q);
            encoded.append_pair("limit", "25");
            format!("/hubs/search?{}", encoded.finish())
        };
        let data = get_json(client, account, secret, &path).await?;
        return Ok(parse_hubs_search(&account.id, &data));
    }

    let sections = get_json(client, account, secret, "/library/sections").await?;
    let keys = music_section_keys(&sections);
    let mut albums = Vec::new();
    let mut songs = Vec::new();
    for key in keys.iter().take(4) {
        if let Ok(alb_json) = get_json(
            client,
            account,
            secret,
            &format!("/library/sections/{key}/all?type=9&sort=addedAt:desc&X-Plex-Container-Start=0&X-Plex-Container-Size=24"),
        )
        .await
        {
            albums.extend(parse_albums(&account.id, &alb_json));
        }
        if let Ok(trk_json) = get_json(
            client,
            account,
            secret,
            &format!("/library/sections/{key}/all?type=10&sort=viewCount:desc,addedAt:desc&X-Plex-Container-Start=0&X-Plex-Container-Size=30"),
        )
        .await
        {
            songs.extend(parse_songs(&account.id, &trk_json));
        }
    }
    let playlists = get_json(client, account, secret, "/playlists?playlistType=audio")
        .await
        .ok()
        .map(|v| parse_playlists(&account.id, &v))
        .unwrap_or_default();

    Ok(RemoteBrowseResult {
        account_id: account.id.clone(),
        albums,
        playlists,
        songs,
    })
}

pub fn parse_hubs_search(account_id: &str, data: &Value) -> RemoteBrowseResult {
    let mut albums = Vec::new();
    let mut playlists = Vec::new();
    let mut songs = Vec::new();
    if let Some(hubs) = data.pointer("/MediaContainer/Hub").and_then(Value::as_array) {
        for hub in hubs {
            let hub_type = hub.get("type").and_then(Value::as_str).unwrap_or("");
            let Some(meta) = hub.get("Metadata").and_then(Value::as_array) else {
                continue;
            };
            match hub_type {
                "album" => {
                    for v in meta {
                        if let Some(a) = map_album(account_id, v) {
                            albums.push(a);
                        }
                    }
                }
                "playlist" => {
                    for v in meta {
                        if let Some(p) = map_playlist(account_id, v) {
                            playlists.push(p);
                        }
                    }
                }
                "track" => {
                    for v in meta {
                        if let Some(s) = map_song(account_id, v) {
                            songs.push(s);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    RemoteBrowseResult {
        account_id: account_id.to_string(),
        albums,
        playlists,
        songs,
    }
}

pub async fn album_tracks(
    client: &reqwest::Client,
    account: &RemoteAccount,
    secret: &RemoteSecret,
    rating_key: &str,
) -> Result<RemoteCollection, String> {
    let meta = get_json(client, account, secret, &format!("/library/metadata/{rating_key}")).await?;
    let children = get_json(client, account, secret, &format!("/library/metadata/{rating_key}/children")).await?;
    let head = meta
        .pointer("/MediaContainer/Metadata")
        .and_then(Value::as_array)
        .and_then(|a| a.first());
    let title = head
        .and_then(|v| v.get("title"))
        .and_then(Value::as_str)
        .unwrap_or("Album")
        .to_string();
    let artist = head
        .and_then(|v| v.get("parentTitle"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let songs = parse_songs(&account.id, &children);
    let subtitle = if !artist.is_empty() {
        format!("{artist} · {} songs", songs.len())
    } else {
        format!("{} · {} songs", account.name, songs.len())
    };
    let cover = Some(cover_uri(ServerKind::Plex, &account.id, rating_key));
    Ok(RemoteCollection { title, subtitle, cover, songs })
}

pub async fn playlist_tracks(
    client: &reqwest::Client,
    account: &RemoteAccount,
    secret: &RemoteSecret,
    rating_key: &str,
) -> Result<RemoteCollection, String> {
    let meta = get_json(client, account, secret, &format!("/playlists/{rating_key}")).await?;
    let items = get_json(client, account, secret, &format!("/playlists/{rating_key}/items")).await?;
    let title = meta
        .pointer("/MediaContainer/Metadata/0/title")
        .and_then(Value::as_str)
        .unwrap_or("Playlist")
        .to_string();
    let songs = parse_songs(&account.id, &items);
    let subtitle = format!("{} · {} songs", account.name, songs.len());
    let cover = Some(cover_uri(ServerKind::Plex, &account.id, rating_key));
    Ok(RemoteCollection { title, subtitle, cover, songs })
}

pub fn parse_stream_meta(
    account: &RemoteAccount,
    secret: &RemoteSecret,
    song: &SongItem,
    meta_json: &Value,
) -> Result<RemoteStreamInfo, String> {
    let item = meta_json
        .pointer("/MediaContainer/Metadata/0")
        .ok_or_else(|| "Track metadata not found on Plex.".to_string())?;
    let media = item
        .get("Media")
        .and_then(Value::as_array)
        .and_then(|a| a.first());
    let part = media
        .and_then(|m| m.get("Part"))
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .ok_or_else(|| "No playable file found on Plex.".to_string())?;
    let part_key = part
        .get("key")
        .and_then(Value::as_str)
        .ok_or_else(|| "Plex returned no media path.".to_string())?;
    let mut codec = media
        .and_then(|m| m.get("audioCodec"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_ascii_uppercase();
    let bitrate_kbps = media.and_then(|m| m.get("bitrate")).and_then(Value::as_i64);
    let file_size = part.get("size").and_then(Value::as_u64);
    let duration_secs = part
        .get("duration")
        .or_else(|| item.get("duration"))
        .and_then(Value::as_f64)
        .map(|ms| ms / 1000.0)
        .or_else(|| song.duration.map(|d| d as f64));

    let streams = part.get("Stream").and_then(Value::as_array);
    let audio_stream = streams.and_then(|arr| {
        arr.iter()
            .find(|s| s.get("streamType").and_then(Value::as_u64) == Some(2))
    });
    let sample_rate = audio_stream
        .and_then(|s| s.get("samplingRate"))
        .and_then(Value::as_i64);
    let replay_gain = audio_stream.and_then(|s| {
        let gain_db = s
            .get("gain")
            .and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|x| x.parse::<f64>().ok())))?;
        let peak = s
            .get("peak")
            .and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|x| x.parse::<f64>().ok())))
            .unwrap_or(1.0);
        Some(ReplayGainInfo {
            track_gain_db: Some(gain_db as f32),
            track_peak: Some(peak as f32),
            album_gain_db: s
                .get("albumGain")
                .and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|x| x.parse::<f64>().ok())))
                .map(|g| g as f32),
            album_peak: s
                .get("albumPeak")
                .and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|x| x.parse::<f64>().ok())))
                .map(|p| p as f32),
        })
    });

    let (url, transcoded, mime, final_bitrate) = match account.transcode_policy {
        TranscodePolicy::DirectPlay => {
            let m = match codec.as_str() {
                "FLAC" => Some("audio/flac".to_string()),
                "ALAC" | "AAC" => Some("audio/mp4".to_string()),
                "MP3" => Some("audio/mpeg".to_string()),
                "OPUS" | "VORBIS" => Some("audio/ogg".to_string()),
                "WAV" => Some("audio/wav".to_string()),
                _ => None,
            };
            (format!("{}{part_key}", base(account)), false, m, bitrate_kbps)
        }
        policy => {
            let kbps = policy.max_bitrate_kbps().unwrap_or(256);
            let mut q = url::form_urlencoded::Serializer::new(String::new());
            q.append_pair("path", &format!("/library/metadata/{}", song.id));
            q.append_pair("mediaIndex", "0");
            q.append_pair("partIndex", "0");
            q.append_pair("protocol", "http");
            q.append_pair("maxAudioBitrate", &kbps.to_string());
            q.append_pair("audioCodec", "mp3");
            codec = "MP3".into();
            (
                format!("{}/music/:/transcode/universal/start.mp3?{}", base(account), q.finish()),
                true,
                Some("audio/mpeg".to_string()),
                Some(i64::from(kbps)),
            )
        }
    };

    Ok(RemoteStreamInfo {
        url,
        headers: plex_headers(secret),
        codec,
        mime,
        bitrate_kbps: final_bitrate,
        sample_rate,
        file_size: if transcoded { None } else { file_size },
        duration_secs,
        replay_gain,
        transcoded,
        live: false,
        allow_invalid_certs: account.allow_invalid_certs,
        provider_label: format!("{} ({})", account.name, ServerKind::Plex.label()),
    })
}

pub async fn resolve_stream(
    client: &reqwest::Client,
    account: &RemoteAccount,
    secret: &RemoteSecret,
    song: &SongItem,
) -> Result<RemoteStreamInfo, String> {
    let meta = get_json(client, account, secret, &format!("/library/metadata/{}", song.id)).await?;
    parse_stream_meta(account, secret, song, &meta)
}

pub async fn fetch_cover(
    client: &reqwest::Client,
    account: &RemoteAccount,
    secret: &RemoteSecret,
    rating_key: &str,
) -> Option<Vec<u8>> {
    let headers = plex_headers(secret);
    let thumb_path = format!("/library/metadata/{rating_key}/thumb");
    let transcode_url = {
        let mut q = url::form_urlencoded::Serializer::new(String::new());
        q.append_pair("width", "512");
        q.append_pair("height", "512");
        q.append_pair("minSize", "1");
        q.append_pair("upscale", "1");
        q.append_pair("url", &thumb_path);
        format!("{}/photo/:/transcode?{}", base(account), q.finish())
    };
    if let Ok(resp) = apply_headers(client.get(transcode_url), &headers).send().await {
        if resp.status().is_success() {
            if let Ok(bytes) = resp.bytes().await {
                if !bytes.is_empty() {
                    return Some(bytes.to_vec());
                }
            }
        }
    }
    let fallback_url = format!("{}{thumb_path}", base(account));
    let resp = apply_headers(client.get(fallback_url), &headers).send().await.ok()?;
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
    rating_key: &str,
) -> Option<String> {
    let meta = get_json(client, account, secret, &format!("/library/metadata/{rating_key}")).await.ok()?;
    let lyric_key = meta
        .pointer("/MediaContainer/Metadata/0/Media/0/Part/0/Stream")
        .and_then(Value::as_array)
        .and_then(|streams| {
            streams.iter().find(|s| {
                s.get("streamType").and_then(Value::as_u64) == Some(4)
                    && s.get("key").and_then(Value::as_str).is_some()
            })
        })
        .and_then(|s| s.get("key").and_then(Value::as_str))?;
    let resp = apply_headers(client.get(format!("{}{lyric_key}", base(account))), &plex_headers(secret))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let text = resp.text().await.ok()?;
    let clean = text.strip_prefix('\u{feff}').unwrap_or(&text);
    (!clean.trim().is_empty()).then(|| clean.to_string())
}

pub async fn report_playback(
    client: &reqwest::Client,
    account: &RemoteAccount,
    secret: &RemoteSecret,
    rating_key: &str,
    submission: bool,
) {
    let headers = plex_headers(secret);
    let state = if submission { "stopped" } else { "playing" };
    let timeline_url = format!(
        "{}/:/timeline?ratingKey={rating_key}&key=/library/metadata/{rating_key}&state={state}",
        base(account)
    );
    let _ = apply_headers(client.get(timeline_url), &headers).send().await;
    if submission {
        let scrobble_url = format!(
            "{}/:/scrobble?key={rating_key}&identifier=com.plexapp.plugins.library",
            base(account)
        );
        let _ = apply_headers(client.get(scrobble_url), &headers).send().await;
    }
}

pub fn parse_albums(account_id: &str, data: &Value) -> Vec<AlbumItem> {
    data.pointer("/MediaContainer/Metadata")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(|v| map_album(account_id, v)).collect())
        .unwrap_or_default()
}

pub fn parse_playlists(account_id: &str, data: &Value) -> Vec<PlaylistItem> {
    data.pointer("/MediaContainer/Metadata")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(|v| map_playlist(account_id, v)).collect())
        .unwrap_or_default()
}

pub fn parse_songs(account_id: &str, data: &Value) -> Vec<SongItem> {
    data.pointer("/MediaContainer/Metadata")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(|v| map_song(account_id, v)).collect())
        .unwrap_or_default()
}

fn map_album(account_id: &str, v: &Value) -> Option<AlbumItem> {
    let key = v.get("ratingKey").and_then(Value::as_str)?;
    let title = v.get("title").and_then(Value::as_str).unwrap_or("Album").to_string();
    let artist = v.get("parentTitle").and_then(Value::as_str).unwrap_or("");
    Some(AlbumItem {
        browse_id: encode_remote_collection_id(account_id, key),
        playlist_id: None,
        title,
        artists: if artist.is_empty() {
            Vec::new()
        } else {
            vec![ArtistRef { name: artist.to_string(), id: None }]
        },
        year: v.get("year").and_then(Value::as_i64),
        thumbnail: cover_uri(ServerKind::Plex, account_id, key),
        explicit: false,
    })
}

fn map_playlist(account_id: &str, v: &Value) -> Option<PlaylistItem> {
    let key = v.get("ratingKey").and_then(Value::as_str)?;
    let title = v.get("title").and_then(Value::as_str).unwrap_or("Playlist").to_string();
    let count = v.get("leafCount").and_then(Value::as_u64);
    Some(PlaylistItem {
        id: encode_remote_collection_id(account_id, key),
        title,
        author: None,
        song_count_text: count.map(|n| format!("{n} songs")),
        thumbnail: Some(cover_uri(ServerKind::Plex, account_id, key)),
    })
}

fn map_song(account_id: &str, v: &Value) -> Option<SongItem> {
    let key = v.get("ratingKey").and_then(Value::as_str)?;
    let title = v.get("title").and_then(Value::as_str).unwrap_or("Track").to_string();
    let artist = v
        .get("originalTitle")
        .or_else(|| v.get("grandparentTitle"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let album_title = v.get("parentTitle").and_then(Value::as_str).unwrap_or("");
    let album_key = v.get("parentRatingKey").and_then(Value::as_str).unwrap_or("");
    let duration = v
        .get("duration")
        .and_then(Value::as_i64)
        .map(|ms| ms / 1000);
    Some(SongItem {
        id: key.to_string(),
        title,
        artists: if artist.is_empty() {
            Vec::new()
        } else {
            vec![ArtistRef { name: artist.to_string(), id: None }]
        },
        album: if !album_title.is_empty() {
            Some(AlbumRef {
                name: album_title.to_string(),
                id: if album_key.is_empty() {
                    String::new()
                } else {
                    encode_remote_collection_id(account_id, album_key)
                },
            })
        } else {
            None
        },
        duration,
        thumbnail: cover_uri(ServerKind::Plex, account_id, key),
        explicit: false,
        music_video_type: None,
        source: Some(source_tag(ServerKind::Plex, account_id)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn builds_plex_headers_without_query_token() {
        let secret = RemoteSecret {
            access_token: "tok-plex".into(),
            device_id: "dev-uuid".into(),
            ..Default::default()
        };
        let headers = plex_headers(&secret);
        assert!(headers.iter().any(|(k, v)| k == "X-Plex-Token" && v == "tok-plex"));
        assert!(headers.iter().any(|(k, v)| k == "X-Plex-Client-Identifier" && v == "dev-uuid"));
        assert!(headers.iter().any(|(k, v)| k == "Accept" && v == "application/json"));
    }

    #[test]
    fn parses_pin_and_ranks_server_connections() {
        let pin = json!({ "id": 42, "code": "ABCD", "authToken": "sec-token" });
        assert_eq!(parse_pin_response(&pin).unwrap(), (42, "ABCD".into(), Some("sec-token".into())));
        assert!(build_pin_auth_url("dev-1", "ABCD").contains("code=ABCD"));

        let resources = json!([
            {
                "name": "Home Plex",
                "provides": "server",
                "owned": true,
                "connections": [
                    { "uri": "https://relay.plex.direct", "local": false, "relay": true, "protocol": "https" },
                    { "uri": "http://192.168.1.10:32400", "local": true, "relay": false, "protocol": "http" },
                    { "uri": "https://192-168-1-10.plex.direct:32400", "local": true, "relay": false, "protocol": "https" }
                ]
            }
        ]);
        let found = parse_plex_resources(&resources);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].base_url, "https://192-168-1-10.plex.direct:32400");
        assert!(found[0].detail.contains("Local"));
    }

    #[test]
    fn parses_hubs_search_and_stream_replaygain() {
        let hubs = json!({
            "MediaContainer": {
                "Hub": [
                    {
                        "type": "album",
                        "Metadata": [{ "ratingKey": "101", "title": "Discovery", "parentTitle": "Daft Punk", "year": 2001 }]
                    },
                    {
                        "type": "track",
                        "Metadata": [{
                            "ratingKey": "202",
                            "title": "One More Time",
                            "grandparentTitle": "Daft Punk",
                            "parentTitle": "Discovery",
                            "parentRatingKey": "101",
                            "duration": 320000
                        }]
                    }
                ]
            }
        });
        let res = parse_hubs_search("p1", &hubs);
        assert_eq!(res.albums.len(), 1);
        assert_eq!(res.songs.len(), 1);
        assert_eq!(res.songs[0].duration, Some(320));

        let acc = RemoteAccount {
            id: "p1".into(),
            kind: ServerKind::Plex,
            name: "Home".into(),
            base_url: "http://192.168.1.10:32400".into(),
            username: String::new(),
            enabled: true,
            allow_insecure_http: true,
            allow_invalid_certs: false,
            transcode_policy: TranscodePolicy::DirectPlay,
            server_version: String::new(),
            extensions: Vec::new(),
            created_at: 0,
        };
        let sec = RemoteSecret { access_token: "t".into(), device_id: "d".into(), ..Default::default() };
        let meta = json!({
            "MediaContainer": {
                "Metadata": [{
                    "duration": 210000,
                    "Media": [{
                        "audioCodec": "flac",
                        "bitrate": 980,
                        "Part": [{
                            "key": "/library/parts/99/file.flac",
                            "size": 25000000,
                            "duration": 210000,
                            "Stream": [{
                                "streamType": 2,
                                "samplingRate": 44100,
                                "gain": "-5.2",
                                "peak": "0.98"
                            }]
                        }]
                    }]
                }]
            }
        });
        let st = parse_stream_meta(&acc, &sec, &res.songs[0], &meta).unwrap();
        assert_eq!(st.codec, "FLAC");
        assert!(!st.transcoded);
        assert_eq!(st.sample_rate, Some(44100));
        assert_eq!(st.replay_gain.unwrap().track_gain_db, Some(-5.2));
    }
}
