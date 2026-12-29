// Internet Radio (Icecast/Shoutcast, M3U/M3U8, PLS) & Podcast RSS/Atom feed client
// Zero-auth; detects live audio streams via response headers without buffering an infinite body

use super::{
    cover_uri, source_tag, RemoteAccount, RemoteBrowseResult, RemoteStreamInfo, RemoteTestResult,
    ServerKind,
};
use crate::youtube::models::{ArtistRef, SongItem};
use std::collections::HashMap;
use std::time::Instant;

const MAX_FEED_BYTES: usize = 2 * 1024 * 1024;

#[derive(Clone, Debug)]
struct FeedEntry {
    song: SongItem,
    url: String,
    mime: Option<String>,
    codec: String,
    live: bool,
    size: Option<u64>,
    cover_url: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct FeedIndex {
    title: String,
    entries: HashMap<String, FeedEntry>,
    order: Vec<String>,
    covers: HashMap<String, String>,
}

fn fnv1a_hex(input: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in input.as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

fn is_audio_stream_headers(headers: &reqwest::header::HeaderMap) -> bool {
    if headers.contains_key("icy-name") || headers.contains_key("icy-br") {
        return true;
    }
    headers
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_ascii_lowercase())
        .is_some_and(|ct| ct.starts_with("audio/") || ct.starts_with("application/ogg"))
}

fn codec_from_mime_or_url(mime: Option<&str>, url: &str) -> String {
    let lower_m = mime.unwrap_or("").to_ascii_lowercase();
    let lower_u = url.to_ascii_lowercase();
    if lower_m.contains("flac") || lower_u.ends_with(".flac") {
        "FLAC".into()
    } else if lower_m.contains("aac") || lower_m.contains("mp4") || lower_u.ends_with(".aac") || lower_u.ends_with(".m4a") {
        "AAC".into()
    } else if lower_m.contains("ogg") || lower_m.contains("opus") || lower_u.ends_with(".ogg") || lower_u.ends_with(".opus") {
        "OGG".into()
    } else {
        "MP3".into()
    }
}

pub fn parse_duration_text(raw: &str) -> Option<i64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(secs) = trimmed.parse::<i64>() {
        return (secs > 0).then_some(secs);
    }
    let parts: Vec<i64> = trimmed
        .split(':')
        .map(|p| p.parse::<i64>().ok())
        .collect::<Option<Vec<_>>>()?;
    match parts.as_slice() {
        [h, m, s] => Some(h * 3600 + m * 60 + s),
        [m, s] => Some(m * 60 + s),
        _ => None,
    }
}

pub fn parse_podcast_rss(account_id: &str, account_name: &str, xml: &str) -> Result<FeedIndex, String> {
    let doc = roxmltree::Document::parse(xml).map_err(|e| format!("Invalid RSS/Atom XML: {e}"))?;
    let channel_title = doc
        .descendants()
        .find(|n| n.tag_name().name() == "title")
        .and_then(|n| n.text())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(account_name)
        .to_string();
    let channel_cover = doc
        .descendants()
        .find(|n| n.tag_name().name() == "image" && n.attribute("href").is_some())
        .and_then(|n| n.attribute("href"))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            doc.descendants()
                .find(|n| n.tag_name().name() == "image")
                .and_then(|img| img.descendants().find(|c| c.tag_name().name() == "url"))
                .and_then(|u| u.text())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        });

    let mut index = FeedIndex {
        title: channel_title.clone(),
        ..Default::default()
    };
    let src = source_tag(ServerKind::RadioRss, account_id);

    for item in doc
        .descendants()
        .filter(|n| matches!(n.tag_name().name(), "item" | "entry"))
    {
        let (audio_url, mime, size) = if let Some(enc) = item.descendants().find(|n| n.tag_name().name() == "enclosure") {
            let Some(u) = enc.attribute("url").filter(|s| !s.is_empty()) else {
                continue;
            };
            let m = enc.attribute("type").map(str::to_string);
            let len = enc.attribute("length").and_then(|l| l.parse::<u64>().ok());
            (u.to_string(), m, len)
        } else if let Some(link) = item.descendants().find(|n| {
            n.tag_name().name() == "link"
                && n.attribute("rel") == Some("enclosure")
                && n.attribute("href").is_some()
        }) {
            let u = link.attribute("href").unwrap_or("").to_string();
            let m = link.attribute("type").map(str::to_string);
            let len = link.attribute("length").and_then(|l| l.parse::<u64>().ok());
            (u, m, len)
        } else {
            continue;
        };

        let title = item
            .descendants()
            .find(|n| n.tag_name().name() == "title")
            .and_then(|n| n.text())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Episode")
            .to_string();
        let author = item
            .descendants()
            .find(|n| matches!(n.tag_name().name(), "author" | "creator"))
            .and_then(|n| n.text())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&channel_title)
            .to_string();
        let duration = item
            .descendants()
            .find(|n| n.tag_name().name() == "duration")
            .and_then(|n| n.text())
            .and_then(parse_duration_text);
        let item_cover = item
            .descendants()
            .find(|n| n.tag_name().name() == "image" && n.attribute("href").is_some())
            .and_then(|n| n.attribute("href"))
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| channel_cover.clone());
        let id = format!("ep-{}", fnv1a_hex(&audio_url));
        if let Some(c) = &item_cover {
            index.covers.insert(id.clone(), c.clone());
        }
        let song = SongItem {
            id: id.clone(),
            title,
            artists: vec![ArtistRef { name: author, id: None }],
            album: None,
            duration,
            thumbnail: if item_cover.is_some() {
                cover_uri(ServerKind::RadioRss, account_id, &id)
            } else {
                String::new()
            },
            explicit: false,
            music_video_type: None,
            source: Some(src.clone()),
        };
        index.order.push(id.clone());
        index.entries.insert(
            id,
            FeedEntry {
                song,
                codec: codec_from_mime_or_url(mime.as_deref(), &audio_url),
                url: audio_url,
                mime,
                live: false,
                size,
                cover_url: item_cover,
            },
        );
        if index.order.len() >= 150 {
            break;
        }
    }
    Ok(index)
}

pub fn parse_m3u(account_id: &str, account_name: &str, text: &str) -> FeedIndex {
    let mut index = FeedIndex {
        title: account_name.to_string(),
        ..Default::default()
    };
    let src = source_tag(ServerKind::RadioRss, account_id);
    let mut pending_title: Option<String> = None;

    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("#EXTINF:") {
            let name = rest.split_once(',').map(|(_, n)| n.trim()).unwrap_or("");
            if !name.is_empty() {
                pending_title = Some(name.to_string());
            }
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        if line.starts_with("http://") || line.starts_with("https://") {
            let title = pending_title
                .take()
                .unwrap_or_else(|| format!("{account_name} {}", index.order.len() + 1));
            let id = format!("live-{}", fnv1a_hex(line));
            let song = SongItem {
                id: id.clone(),
                title,
                artists: vec![ArtistRef { name: "Live radio".into(), id: None }],
                album: None,
                duration: None,
                thumbnail: String::new(),
                explicit: false,
                music_video_type: None,
                source: Some(src.clone()),
            };
            index.order.push(id.clone());
            index.entries.insert(
                id,
                FeedEntry {
                    song,
                    codec: codec_from_mime_or_url(None, line),
                    url: line.to_string(),
                    mime: None,
                    live: true,
                    size: None,
                    cover_url: None,
                },
            );
        }
    }
    index
}

pub fn parse_pls(account_id: &str, account_name: &str, text: &str) -> FeedIndex {
    let mut files: HashMap<String, String> = HashMap::new();
    let mut titles: HashMap<String, String> = HashMap::new();
    for raw in text.lines() {
        let line = raw.trim();
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let key_l = k.trim().to_ascii_lowercase();
        let val = v.trim();
        if let Some(idx) = key_l.strip_prefix("file") {
            if val.starts_with("http://") || val.starts_with("https://") {
                files.insert(idx.to_string(), val.to_string());
            }
        } else if let Some(idx) = key_l.strip_prefix("title") {
            if !val.is_empty() {
                titles.insert(idx.to_string(), val.to_string());
            }
        }
    }
    let mut keys: Vec<String> = files.keys().cloned().collect();
    keys.sort_by_key(|k| k.parse::<usize>().unwrap_or(usize::MAX));

    let mut index = FeedIndex {
        title: account_name.to_string(),
        ..Default::default()
    };
    let src = source_tag(ServerKind::RadioRss, account_id);
    for k in keys {
        let Some(url) = files.remove(&k) else { continue };
        let title = titles
            .remove(&k)
            .unwrap_or_else(|| format!("{account_name} {k}"));
        let id = format!("live-{}", fnv1a_hex(&url));
        let song = SongItem {
            id: id.clone(),
            title,
            artists: vec![ArtistRef { name: "Live radio".into(), id: None }],
            album: None,
            duration: None,
            thumbnail: String::new(),
            explicit: false,
            music_video_type: None,
            source: Some(src.clone()),
        };
        index.order.push(id.clone());
        index.entries.insert(
            id,
            FeedEntry {
                song,
                codec: codec_from_mime_or_url(None, &url),
                url,
                mime: None,
                live: true,
                size: None,
                cover_url: None,
            },
        );
    }
    index
}

pub async fn load_feed(client: &reqwest::Client, account: &RemoteAccount) -> Result<FeedIndex, String> {
    let resp = client
        .get(&account.base_url)
        .header("Icy-MetaData", "0")
        .send()
        .await
        .map_err(|e| format!("Couldn't reach server: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Server returned HTTP {}.", resp.status().as_u16()));
    }
    let headers = resp.headers().clone();
    if is_audio_stream_headers(&headers) {
        let station_name = headers
            .get("icy-name")
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&account.name)
            .to_string();
        let mime = headers
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        let id = format!("live-{}", fnv1a_hex(&account.base_url));
        let song = SongItem {
            id: id.clone(),
            title: station_name.clone(),
            artists: vec![ArtistRef { name: "Live radio".into(), id: None }],
            album: None,
            duration: None,
            thumbnail: String::new(),
            explicit: false,
            music_video_type: None,
            source: Some(source_tag(ServerKind::RadioRss, &account.id)),
        };
        let mut index = FeedIndex {
            title: station_name,
            ..Default::default()
        };
        index.order.push(id.clone());
        index.entries.insert(
            id,
            FeedEntry {
                song,
                codec: codec_from_mime_or_url(mime.as_deref(), &account.base_url),
                url: account.base_url.clone(),
                mime,
                live: true,
                size: None,
                cover_url: None,
            },
        );
        // Drop live response immediately so we never buffer an infinite audio stream
        drop(resp);
        return Ok(index);
    }

    let mut resp = resp;
    let mut buf = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|e| format!("Couldn't read feed: {e}"))? {
        if buf.len().saturating_add(chunk.len()) > MAX_FEED_BYTES {
            return Err("Feed is too large to parse.".into());
        }
        buf.extend_from_slice(&chunk);
    }
    let text = String::from_utf8_lossy(&buf);
    let head = text.trim_start();
    let head_l = head.to_ascii_lowercase();
    if head_l.starts_with("<?xml") || head_l.starts_with("<rss") || head_l.starts_with("<feed") {
        parse_podcast_rss(&account.id, &account.name, head)
    } else if head_l.starts_with("[playlist]") {
        Ok(parse_pls(&account.id, &account.name, head))
    } else if head_l.contains("#extm3u") || head_l.contains("#extinf") || head_l.lines().any(|l| l.trim().starts_with("http")) {
        Ok(parse_m3u(&account.id, &account.name, head))
    } else {
        Err("URL did not return a radio stream, M3U/PLS playlist, or Podcast RSS feed.".into())
    }
}

pub async fn test_connection(
    client: &reqwest::Client,
    account: &RemoteAccount,
) -> Result<RemoteTestResult, String> {
    let started = Instant::now();
    let index = load_feed(client, account).await?;
    if index.order.is_empty() {
        return Err("No playable stations or episodes found at this URL.".into());
    }
    let first_live = index
        .order
        .first()
        .and_then(|id| index.entries.get(id))
        .is_some_and(|e| e.live);
    Ok(RemoteTestResult {
        server_name: index.title,
        server_version: if first_live {
            format!("{} stations", index.order.len())
        } else {
            format!("{} episodes", index.order.len())
        },
        extensions: Vec::new(),
        auth_mode: if first_live { "Live stream" } else { "Podcast RSS" }.into(),
        latency_ms: started.elapsed().as_millis() as u64,
        access_token: None,
        user_id: None,
    })
}

pub fn browse_from_index(account_id: &str, index: &FeedIndex, query: Option<&str>) -> RemoteBrowseResult {
    let needle = query.map(|s| s.trim().to_ascii_lowercase()).filter(|s| !s.is_empty());
    let songs = index
        .order
        .iter()
        .filter_map(|id| index.entries.get(id))
        .filter(|e| match &needle {
            None => true,
            Some(q) => {
                e.song.title.to_ascii_lowercase().contains(q)
                    || e.song.artist_names().to_ascii_lowercase().contains(q)
            }
        })
        .take(80)
        .map(|e| e.song.clone())
        .collect();
    RemoteBrowseResult {
        account_id: account_id.to_string(),
        albums: Vec::new(),
        playlists: Vec::new(),
        songs,
    }
}

pub fn resolve_stream_from_index(
    account: &RemoteAccount,
    index: &FeedIndex,
    song: &SongItem,
) -> Result<RemoteStreamInfo, String> {
    let entry = index
        .entries
        .get(&song.id)
        .ok_or_else(|| "Station or episode not found. Refresh the feed and try again.".to_string())?;
    Ok(RemoteStreamInfo {
        url: entry.url.clone(),
        headers: Vec::new(),
        codec: entry.codec.clone(),
        mime: entry.mime.clone(),
        bitrate_kbps: None,
        sample_rate: None,
        file_size: if entry.live { None } else { entry.size },
        duration_secs: if entry.live {
            None
        } else {
            song.duration.map(|d| d as f64)
        },
        replay_gain: None,
        transcoded: false,
        live: entry.live,
        allow_invalid_certs: account.allow_invalid_certs,
        provider_label: format!(
            "{} ({})",
            account.name,
            if entry.live { "Radio" } else { "Podcast" }
        ),
    })
}

pub async fn fetch_cover(
    client: &reqwest::Client,
    index: &FeedIndex,
    item_id: &str,
) -> Option<Vec<u8>> {
    let url = index
        .covers
        .get(item_id)
        .or_else(|| index.entries.get(item_id).and_then(|e| e.cover_url.as_ref()))?;
    let resp = client.get(url).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let bytes = resp.bytes().await.ok()?;
    (!bytes.is_empty()).then(|| bytes.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_podcast_rss_feed() {
        let rss = r#"<?xml version="1.0" encoding="UTF-8"?>
        <rss version="2.0" xmlns:itunes="http://www.itunes.com/dtds/podcast-1.0.dtd">
          <channel>
            <title>Sound Craft</title>
            <itunes:image href="https://example.com/show.jpg"/>
            <item>
              <title>Ep 1: Analog Tape</title>
              <itunes:author>Natki Lab</itunes:author>
              <itunes:duration>12:34</itunes:duration>
              <enclosure url="https://cdn.example.com/ep1.mp3" length="987654" type="audio/mpeg"/>
            </item>
          </channel>
        </rss>"#;
        let idx = parse_podcast_rss("f1", "Craft", rss).unwrap();
        assert_eq!(idx.title, "Sound Craft");
        assert_eq!(idx.order.len(), 1);
        let entry = idx.entries.get(&idx.order[0]).unwrap();
        assert!(!entry.live);
        assert!(entry.song.id.starts_with("ep-"));
        assert_eq!(entry.song.duration, Some(754));
        assert_eq!(entry.codec, "MP3");
    }

    #[test]
    fn parses_m3u_and_pls_live_playlists() {
        let m3u = "#EXTM3U\n#EXTINF:-1,Lofi Radio\nhttps://stream.example.com/lofi.aac\n";
        let idx = parse_m3u("r1", "Lofi", m3u);
        assert_eq!(idx.order.len(), 1);
        let entry = idx.entries.get(&idx.order[0]).unwrap();
        assert!(entry.live);
        assert!(entry.song.id.starts_with("live-"));
        assert_eq!(entry.song.title, "Lofi Radio");
        assert_eq!(entry.codec, "AAC");

        let pls = "[playlist]\nFile1=https://stream.example.com/jazz.mp3\nTitle1=Night Jazz\nNumberOfEntries=1\n";
        let pidx = parse_pls("r2", "Jazz", pls);
        assert_eq!(pidx.order.len(), 1);
        assert_eq!(pidx.entries.get(&pidx.order[0]).unwrap().song.title, "Night Jazz");
        assert_eq!(parse_duration_text("01:02:03"), Some(3723));
        assert_eq!(parse_duration_text("300"), Some(300));
    }
}
