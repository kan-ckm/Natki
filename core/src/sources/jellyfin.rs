// Jellyfin / Emby REST API client
// uses Authorization: MediaBrowser header (no ?api_key= query string) and supports Jellyfin >= 10.9 native lyrics

use super::{
    cover_uri, encode_remote_collection_id, format_lrc_timestamp, source_tag, RemoteAccount,
    RemoteBrowseResult, RemoteCollection, RemoteSecret, RemoteStreamInfo, RemoteTestResult,
    ServerKind, TranscodePolicy, CLIENT_NAME, CLIENT_VERSION,
};
use crate::youtube::models::{AlbumItem, AlbumRef, ArtistRef, PlaylistItem, SongItem};
use serde_json::{json, Value};
use std::time::Instant;

pub fn auth_headers(kind: ServerKind, secret: &RemoteSecret) -> Vec<(String, String)> {
    let token = if !secret.access_token.trim().is_empty() {
        secret.access_token.trim()
    } else {
        secret.api_key.trim()
    };
    let device_id = if secret.device_id.trim().is_empty() { "natki-desktop" } else { secret.device_id.trim() };
    let header_val = if token.is_empty() {
        format!(
            "MediaBrowser Client=\"{CLIENT_NAME}\", Device=\"Natki Desktop\", DeviceId=\"{device_id}\", Version=\"{CLIENT_VERSION}\""
        )
    } else {
        format!(
            "MediaBrowser Token=\"{token}\", Client=\"{CLIENT_NAME}\", Device=\"Natki Desktop\", DeviceId=\"{device_id}\", Version=\"{CLIENT_VERSION}\""
        )
    };
    let mut headers = vec![("Authorization".to_string(), header_val)];
    if kind == ServerKind::Emby && !token.is_empty() {
        headers.push(("X-Emby-Token".to_string(), token.to_string()));
    }
    headers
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

async fn authenticate_by_name(
    client: &reqwest::Client,
    account: &RemoteAccount,
    secret: &RemoteSecret,
) -> Result<(String, String), String> {
    let headers = auth_headers(account.kind, &RemoteSecret { device_id: secret.device_id.clone(), ..Default::default() });
    let resp = apply_headers(client.post(format!("{}/Users/AuthenticateByName", base(account))), &headers)
        .json(&json!({ "Username": account.username, "Pw": secret.password }))
        .send()
        .await
        .map_err(|e| format!("Couldn't reach server: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Sign-in failed (HTTP {}).", resp.status().as_u16()));
    }
    let body: Value = resp.json().await.map_err(|e| format!("Invalid sign-in response: {e}"))?;
    let token = body.get("AccessToken").and_then(Value::as_str).unwrap_or("").to_string();
    let user_id = body.pointer("/User/Id").and_then(Value::as_str).unwrap_or("").to_string();
    if token.is_empty() {
        return Err("Server did not return an access token.".into());
    }
    Ok((token, user_id))
}

pub async fn test_connection(
    client: &reqwest::Client,
    account: &RemoteAccount,
    secret: &RemoteSecret,
) -> Result<RemoteTestResult, String> {
    let started = Instant::now();
    let pub_resp = client
        .get(format!("{}/System/Info/Public", base(account)))
        .send()
        .await
        .map_err(|e| format!("Couldn't reach server: {e}"))?;
    if !pub_resp.status().is_success() {
        return Err(format!("Server returned HTTP {}.", pub_resp.status().as_u16()));
    }
    let info: Value = pub_resp.json().await.unwrap_or(Value::Null);
    let server_name = info
        .get("ServerName")
        .and_then(Value::as_str)
        .unwrap_or(account.kind.label())
        .to_string();
    let server_version = info
        .get("Version")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    let mut active_secret = secret.clone();
    let mut new_token = None;
    let mut new_uid = None;
    let auth_mode = if !active_secret.api_key.trim().is_empty() || !active_secret.access_token.trim().is_empty() {
        "Token"
    } else if !account.username.trim().is_empty() && !active_secret.password.is_empty() {
        let (tok, uid) = authenticate_by_name(client, account, &active_secret).await?;
        active_secret.access_token = tok.clone();
        active_secret.user_id = uid.clone();
        new_token = Some(tok);
        new_uid = Some(uid);
        "Account sign-in"
    } else {
        return Err("Enter an API key or username and password.".into());
    };

    let headers = auth_headers(account.kind, &active_secret);
    let check_url = if !active_secret.user_id.is_empty() {
        format!("{}/Users/{}", base(account), active_secret.user_id)
    } else {
        format!("{}/Users/Me", base(account))
    };
    let me_resp = apply_headers(client.get(check_url), &headers)
        .send()
        .await
        .map_err(|e| format!("Couldn't verify credentials: {e}"))?;
    if !me_resp.status().is_success() {
        return Err(format!("Credential check failed (HTTP {}).", me_resp.status().as_u16()));
    }
    if new_uid.is_none() {
        if let Ok(me_json) = me_resp.json::<Value>().await {
            if let Some(id) = me_json.get("Id").and_then(Value::as_str).filter(|s| !s.is_empty()) {
                new_uid = Some(id.to_string());
            }
        }
    }

    Ok(RemoteTestResult {
        server_name,
        server_version,
        extensions: Vec::new(),
        auth_mode: auth_mode.into(),
        latency_ms: started.elapsed().as_millis() as u64,
        access_token: new_token,
        user_id: new_uid,
    })
}

fn items_prefix(account: &RemoteAccount, secret: &RemoteSecret) -> String {
    if !secret.user_id.trim().is_empty() {
        format!("{}/Users/{}/Items", base(account), secret.user_id.trim())
    } else {
        format!("{}/Items", base(account))
    }
}

pub async fn browse(
    client: &reqwest::Client,
    account: &RemoteAccount,
    secret: &RemoteSecret,
    query: Option<&str>,
) -> Result<RemoteBrowseResult, String> {
    let headers = auth_headers(account.kind, secret);
    let url = items_prefix(account, secret);

    let mut album_q = vec![
        ("IncludeItemTypes", "MusicAlbum"),
        ("Recursive", "true"),
        ("Limit", "24"),
        ("SortBy", "DateCreated,SortName"),
        ("SortOrder", "Descending"),
    ];
    let mut playlist_q = vec![
        ("IncludeItemTypes", "Playlist"),
        ("Recursive", "true"),
        ("Limit", "24"),
    ];
    let mut song_q = vec![
        ("IncludeItemTypes", "Audio"),
        ("Recursive", "true"),
        ("Limit", "50"),
        ("Fields", "MediaSources"),
        ("SortBy", if query.is_some() { "SortName" } else { "DatePlayed,DateCreated" }),
        ("SortOrder", "Descending"),
    ];
    if let Some(term) = query {
        album_q.push(("SearchTerm", term));
        playlist_q.push(("SearchTerm", term));
        song_q.push(("SearchTerm", term));
    }

    let (alb_r, pl_r, sg_r) = tokio::join!(
        apply_headers(client.get(&url).query(&album_q), &headers).send(),
        apply_headers(client.get(&url).query(&playlist_q), &headers).send(),
        apply_headers(client.get(&url).query(&song_q), &headers).send(),
    );

    let albums = match alb_r {
        Ok(r) if r.status().is_success() => r
            .json::<Value>()
            .await
            .ok()
            .map(|v| parse_albums(account.kind, &account.id, &v))
            .unwrap_or_default(),
        _ => Vec::new(),
    };
    let playlists = match pl_r {
        Ok(r) if r.status().is_success() => r
            .json::<Value>()
            .await
            .ok()
            .map(|v| parse_playlists(account.kind, &account.id, &v))
            .unwrap_or_default(),
        _ => Vec::new(),
    };
    let songs = match sg_r {
        Ok(r) if r.status().is_success() => r
            .json::<Value>()
            .await
            .ok()
            .map(|v| parse_songs(account.kind, &account.id, &v))
            .unwrap_or_default(),
        Ok(r) => return Err(format!("Server returned HTTP {}.", r.status().as_u16())),
        Err(e) => return Err(format!("Couldn't reach server: {e}")),
    };

    Ok(RemoteBrowseResult {
        account_id: account.id.clone(),
        albums,
        playlists,
        songs,
    })
}

pub async fn collection_tracks(
    client: &reqwest::Client,
    account: &RemoteAccount,
    secret: &RemoteSecret,
    item_id: &str,
    is_album: bool,
) -> Result<RemoteCollection, String> {
    let headers = auth_headers(account.kind, secret);
    let url = items_prefix(account, secret);
    let meta_url = format!("{url}/{item_id}");
    let tracks_q = [
        ("ParentId", item_id),
        ("IncludeItemTypes", "Audio"),
        ("Recursive", "true"),
        ("SortBy", "ParentIndexNumber,IndexNumber,SortName"),
        ("Fields", "MediaSources"),
    ];
    let (meta_r, tracks_r) = tokio::join!(
        apply_headers(client.get(&meta_url), &headers).send(),
        apply_headers(client.get(&url).query(&tracks_q), &headers).send(),
    );
    let meta_json = match meta_r {
        Ok(r) if r.status().is_success() => r.json::<Value>().await.unwrap_or(Value::Null),
        _ => Value::Null,
    };
    let tracks_json = tracks_r
        .map_err(|e| format!("Couldn't reach server: {e}"))?
        .error_for_status()
        .map_err(|e| format!("Server returned HTTP {}.", e.status().map(|s| s.as_u16()).unwrap_or(500)))?
        .json::<Value>()
        .await
        .map_err(|e| format!("Invalid collection response: {e}"))?;
    let songs = parse_songs(account.kind, &account.id, &tracks_json);
    let title = meta_json
        .get("Name")
        .and_then(Value::as_str)
        .unwrap_or(if is_album { "Album" } else { "Playlist" })
        .to_string();
    let artist = meta_json
        .get("AlbumArtist")
        .and_then(Value::as_str)
        .unwrap_or("");
    let subtitle = if is_album && !artist.is_empty() {
        artist.to_string()
    } else {
        format!("{} · {} songs", account.name, songs.len())
    };
    let cover = Some(cover_uri(account.kind, &account.id, item_id));
    Ok(RemoteCollection { title, subtitle, cover, songs })
}

pub async fn fetch_direct_codec(
    client: &reqwest::Client,
    account: &RemoteAccount,
    secret: &RemoteSecret,
    item_id: &str,
) -> Option<(String, Option<String>, Option<i64>, Option<u64>)> {
    let headers = auth_headers(account.kind, secret);
    let url = format!("{}/{item_id}", items_prefix(account, secret));
    let resp = apply_headers(client.get(url), &headers).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let body: Value = resp.json().await.ok()?;
    let ms = body.get("MediaSources").and_then(Value::as_array).and_then(|a| a.first())?;
    let container = ms.get("Container").and_then(Value::as_str).unwrap_or("");
    let audio_stream = ms
        .get("MediaStreams")
        .and_then(Value::as_array)
        .and_then(|arr| arr.iter().find(|s| s.get("Type").and_then(Value::as_str) == Some("Audio")));
    let codec = audio_stream
        .and_then(|s| s.get("Codec").and_then(Value::as_str))
        .filter(|s| !s.is_empty())
        .unwrap_or(container)
        .to_ascii_uppercase();
    let sample_rate = audio_stream.and_then(|s| s.get("SampleRate").and_then(Value::as_i64));
    let size = ms.get("Size").and_then(Value::as_u64);
    let mime = match codec.as_str() {
        "FLAC" => Some("audio/flac".to_string()),
        "ALAC" | "AAC" => Some("audio/mp4".to_string()),
        "MP3" => Some("audio/mpeg".to_string()),
        "OPUS" | "VORBIS" => Some("audio/ogg".to_string()),
        "WAV" | "PCM" => Some("audio/wav".to_string()),
        _ => None,
    };
    Some((codec, mime, sample_rate, size))
}

pub fn resolve_stream(
    account: &RemoteAccount,
    secret: &RemoteSecret,
    song: &SongItem,
) -> Result<RemoteStreamInfo, String> {
    let headers = auth_headers(account.kind, secret);
    let (url, transcoded, codec, mime) = match account.transcode_policy {
        TranscodePolicy::DirectPlay => (
            format!("{}/Audio/{}/stream?static=true", base(account), song.id),
            false,
            String::new(),
            None,
        ),
        policy => {
            let max_bps = policy.max_bitrate_kbps().unwrap_or(256) * 1000;
            let mut u = url::Url::parse(&format!("{}/Audio/{}/universal", base(account), song.id))
                .map_err(|_| "Invalid server URL.".to_string())?;
            {
                let mut pairs = u.query_pairs_mut();
                if !secret.user_id.is_empty() {
                    pairs.append_pair("userId", &secret.user_id);
                }
                pairs.append_pair("deviceId", &secret.device_id);
                pairs.append_pair("container", "opus,webm|opus,m4a,mp3,flac");
                pairs.append_pair("transcodingProtocol", "http");
                pairs.append_pair("audioCodec", "opus");
                pairs.append_pair("maxStreamingBitrate", &max_bps.to_string());
            }
            (u.into(), true, "OPUS".to_string(), Some("audio/ogg".to_string()))
        }
    };
    Ok(RemoteStreamInfo {
        url,
        headers,
        codec,
        mime,
        bitrate_kbps: account.transcode_policy.max_bitrate_kbps().map(i64::from),
        sample_rate: None,
        file_size: None,
        duration_secs: song.duration.map(|d| d as f64),
        replay_gain: None,
        transcoded,
        live: false,
        allow_invalid_certs: account.allow_invalid_certs,
        provider_label: format!("{} ({})", account.name, account.kind.label()),
    })
}

pub async fn fetch_cover(
    client: &reqwest::Client,
    account: &RemoteAccount,
    secret: &RemoteSecret,
    item_id: &str,
) -> Option<Vec<u8>> {
    let headers = auth_headers(account.kind, secret);
    let url = format!("{}/Items/{item_id}/Images/Primary?maxWidth=600&quality=90", base(account));
    let resp = apply_headers(client.get(url), &headers).send().await.ok()?;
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
    item_id: &str,
) -> Option<String> {
    let headers = auth_headers(account.kind, secret);
    let url = format!("{}/Audio/{item_id}/Lyrics", base(account));
    let resp = apply_headers(client.get(url), &headers).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let body: Value = resp.json().await.ok()?;
    parse_jellyfin_lyrics(&body)
}

pub fn parse_jellyfin_lyrics(body: &Value) -> Option<String> {
    let lines = body.get("Lyrics").and_then(Value::as_array)?;
    let has_ticks = lines.iter().any(|l| l.get("Start").and_then(Value::as_u64).is_some());
    let mut out = Vec::with_capacity(lines.len());
    for line in lines {
        let text = line.get("Text").and_then(Value::as_str).unwrap_or("").trim();
        if text.is_empty() {
            continue;
        }
        if has_ticks {
            if let Some(ticks) = line.get("Start").and_then(Value::as_u64) {
                // Jellyfin ticks are 100ns units; divide by 10_000 for milliseconds
                out.push(format!("{} {text}", format_lrc_timestamp(ticks / 10_000)));
            } else {
                out.push(text.to_string());
            }
        } else {
            out.push(text.to_string());
        }
    }
    (!out.is_empty()).then(|| out.join("\n"))
}

pub async fn report_playback(
    client: &reqwest::Client,
    account: &RemoteAccount,
    secret: &RemoteSecret,
    item_id: &str,
    stopped: bool,
) {
    let headers = auth_headers(account.kind, secret);
    let ep = if stopped { "/Sessions/Playing/Stopped" } else { "/Sessions/Playing" };
    let _ = apply_headers(client.post(format!("{}{ep}", base(account))), &headers)
        .json(&json!({ "ItemId": item_id }))
        .send()
        .await;
}

pub fn parse_albums(kind: ServerKind, account_id: &str, data: &Value) -> Vec<AlbumItem> {
    data.get("Items")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| {
                    let raw_id = v.get("Id").and_then(Value::as_str)?;
                    let title = v.get("Name").and_then(Value::as_str).unwrap_or("Album").to_string();
                    let artist = v
                        .get("AlbumArtist")
                        .and_then(Value::as_str)
                        .or_else(|| v.get("Artists").and_then(Value::as_array).and_then(|a| a.first()).and_then(Value::as_str))
                        .unwrap_or("");
                    Some(AlbumItem {
                        browse_id: encode_remote_collection_id(account_id, raw_id),
                        playlist_id: None,
                        title,
                        artists: if artist.is_empty() {
                            Vec::new()
                        } else {
                            vec![ArtistRef { name: artist.to_string(), id: None }]
                        },
                        year: v.get("ProductionYear").and_then(Value::as_i64),
                        thumbnail: cover_uri(kind, account_id, raw_id),
                        explicit: false,
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn parse_playlists(kind: ServerKind, account_id: &str, data: &Value) -> Vec<PlaylistItem> {
    data.get("Items")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| {
                    let raw_id = v.get("Id").and_then(Value::as_str)?;
                    let title = v.get("Name").and_then(Value::as_str).unwrap_or("Playlist").to_string();
                    let count = v.get("ChildCount").and_then(Value::as_u64);
                    Some(PlaylistItem {
                        id: encode_remote_collection_id(account_id, raw_id),
                        title,
                        author: None,
                        song_count_text: count.map(|n| format!("{n} songs")),
                        thumbnail: Some(cover_uri(kind, account_id, raw_id)),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn parse_songs(kind: ServerKind, account_id: &str, data: &Value) -> Vec<SongItem> {
    data.get("Items")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| {
                    let id = v.get("Id").and_then(Value::as_str)?.to_string();
                    let title = v.get("Name").and_then(Value::as_str).unwrap_or("Track").to_string();
                    let artists: Vec<ArtistRef> = v
                        .get("Artists")
                        .and_then(Value::as_array)
                        .map(|list| {
                            list.iter()
                                .filter_map(|n| n.as_str().filter(|s| !s.is_empty()))
                                .map(|n| ArtistRef { name: n.to_string(), id: None })
                                .collect()
                        })
                        .unwrap_or_default();
                    let album_name = v.get("Album").and_then(Value::as_str).unwrap_or("");
                    let album_id = v.get("AlbumId").and_then(Value::as_str).unwrap_or("");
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
                    let duration = v
                        .get("RunTimeTicks")
                        .and_then(Value::as_u64)
                        .map(|ticks| (ticks / 10_000_000) as i64);
                    Some(SongItem {
                        id: id.clone(),
                        title,
                        artists,
                        album,
                        duration,
                        thumbnail: cover_uri(kind, account_id, &id),
                        explicit: false,
                        music_video_type: None,
                        source: Some(source_tag(kind, account_id)),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mediabrowser_auth_header_has_no_query_token_and_emby_adds_header() {
        let secret = RemoteSecret { access_token: "tok123".into(), device_id: "dev-xyz".into(), ..Default::default() };
        let jf = auth_headers(ServerKind::Jellyfin, &secret);
        assert_eq!(jf.len(), 1);
        assert!(jf[0].1.contains("Token=\"tok123\""));
        assert!(jf[0].1.contains("DeviceId=\"dev-xyz\""));

        let emby = auth_headers(ServerKind::Emby, &secret);
        assert!(emby.iter().any(|(k, v)| k == "X-Emby-Token" && v == "tok123"));

        let acc = RemoteAccount {
            id: "j1".into(),
            kind: ServerKind::Jellyfin,
            name: "Home JF".into(),
            base_url: "https://jf.local".into(),
            username: "bob".into(),
            enabled: true,
            allow_insecure_http: false,
            allow_invalid_certs: false,
            transcode_policy: TranscodePolicy::Balanced256,
            server_version: String::new(),
            extensions: Vec::new(),
            created_at: 0,
        };
        let stream = resolve_stream(&acc, &secret, &SongItem {
            id: "item42".into(),
            title: "Song".into(),
            artists: vec![],
            album: None,
            duration: Some(180),
            thumbnail: String::new(),
            explicit: false,
            music_video_type: None,
            source: Some("jf:j1".into()),
        }).unwrap();
        assert!(stream.url.contains("/Audio/item42/universal"));
        assert!(!stream.url.contains("api_key="));
        assert!(stream.transcoded);
    }

    #[test]
    fn parses_jellyfin_items_and_ticks_lyrics() {
        let items = json!({
            "Items": [{
                "Id": "tr-1",
                "Name": "Nightfall",
                "Artists": ["Luna"],
                "Album": "Sky",
                "AlbumId": "alb-1",
                "RunTimeTicks": 1_850_000_000u64
            }]
        });
        let songs = parse_songs(ServerKind::Jellyfin, "j1", &items);
        assert_eq!(songs.len(), 1);
        assert_eq!(songs[0].duration, Some(185));
        assert_eq!(songs[0].source.as_deref(), Some("jf:j1"));
        assert_eq!(songs[0].album.as_ref().unwrap().id, "remote:j1:alb-1");

        let lyrics = json!({
            "Lyrics": [
                { "Start": 120_500_000u64, "Text": "First line" },
                { "Start": 650_000_000u64, "Text": "Second line" }
            ]
        });
        assert_eq!(parse_jellyfin_lyrics(&lyrics).unwrap(), "[00:12.05] First line\n[01:05.00] Second line");
    }
}
