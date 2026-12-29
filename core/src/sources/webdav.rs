// WebDAV music library client (Nextcloud, OwnCloud, Koofr, Synology/QNAP NAS, Caddy/Apache/rclone)
// Reuses PROPFIND + roxmltree + percent_decode from core/src/link/cloud.rs and is_audio_path from core/src/local/mod.rs

use super::{
    cover_uri, encode_remote_collection_id, source_tag, RemoteAccount, RemoteBrowseResult,
    RemoteCollection, RemoteSecret, RemoteStreamInfo, RemoteTestResult, ServerKind,
};
use crate::link::cloud::percent_decode;
use crate::local::is_audio_path;
use crate::youtube::models::{AlbumItem, AlbumRef, ArtistRef, SongItem};
use base64::Engine;
use std::collections::{HashMap, VecDeque};
use std::io::Cursor;
use std::path::Path;
use std::sync::LazyLock;
use std::time::Instant;

const MAX_DEPTH: usize = 4;
const MAX_DIRS: usize = 64;
const MAX_TRACKS: usize = 800;
const EMBED_COVER_RANGE_BYTES: usize = 512 * 1024;
const COVER_FILENAMES: &[&str] = &[
    "cover.jpg",
    "folder.jpg",
    "front.jpg",
    "album.jpg",
    "cover.png",
    "folder.png",
    "front.png",
    "cover.webp",
];

static TRACK_PREFIX_RE: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"^(?:\d{1,2}[-.\s]+)?\d{1,3}\s*[-._)]\s*").unwrap()
});

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DavEntry {
    pub href: String,
    pub decoded_path: String,
    pub name: String,
    pub is_dir: bool,
    pub size: Option<u64>,
    pub content_type: Option<String>,
}

#[derive(Clone, Debug)]
struct IndexedTrack {
    song: SongItem,
    rel_path: String,
    size: Option<u64>,
    codec: String,
    mime: String,
    lrc_rel_path: Option<String>,
    sort_key: String,
}

#[derive(Clone, Debug)]
struct IndexedFolder {
    album: AlbumItem,
    rel_path: String,
    cover_rel_path: Option<String>,
    track_ids: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct WebDavIndex {
    tracks: HashMap<String, IndexedTrack>,
    track_order: Vec<String>,
    folders: HashMap<String, IndexedFolder>,
    folder_order: Vec<String>,
    covers: HashMap<String, String>,
}

pub fn auth_headers(account: &RemoteAccount, secret: &RemoteSecret) -> Vec<(String, String)> {
    let bearer = if !secret.api_key.trim().is_empty() {
        secret.api_key.trim()
    } else {
        secret.access_token.trim()
    };
    if !bearer.is_empty() {
        return vec![("Authorization".to_string(), format!("Bearer {bearer}"))];
    }
    if !account.username.trim().is_empty() {
        let raw = format!("{}:{}", account.username.trim(), secret.password);
        let encoded = base64::engine::general_purpose::STANDARD.encode(raw.as_bytes());
        return vec![("Authorization".to_string(), format!("Basic {encoded}"))];
    }
    Vec::new()
}

fn apply_headers(mut req: reqwest::RequestBuilder, headers: &[(String, String)]) -> reqwest::RequestBuilder {
    for (k, v) in headers {
        req = req.header(k.as_str(), v.as_str());
    }
    req
}

fn fnv1a_hex(input: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in input.as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

fn base_root_path(base_url: &str) -> String {
    url::Url::parse(base_url)
        .ok()
        .map(|u| u.path().trim_end_matches('/').to_string())
        .unwrap_or_default()
}

fn build_dav_url(base_url: &str, rel_path: &str, trailing_slash: bool) -> Result<String, String> {
    let mut url = url::Url::parse(base_url.trim_end_matches('/'))
        .map_err(|_| "Enter a valid server URL.".to_string())?;
    let base_segs: Vec<String> = url
        .path_segments()
        .map(|it| it.filter(|s| !s.is_empty()).map(str::to_string).collect())
        .unwrap_or_default();
    {
        let mut segs = url
            .path_segments_mut()
            .map_err(|_| "Server URL cannot contain a path.".to_string())?;
        segs.clear();
        for s in &base_segs {
            segs.push(s);
        }
        for s in rel_path.split('/').filter(|s| !s.is_empty()) {
            segs.push(s);
        }
        if trailing_slash {
            segs.push("");
        }
    }
    Ok(url.into())
}

fn normalize_dav_path(raw: &str) -> String {
    let stripped = if let Ok(u) = url::Url::parse(raw) {
        u.path().to_string()
    } else {
        raw.to_string()
    };
    let decoded = percent_decode(&stripped);
    let trimmed = decoded.trim_end_matches('/');
    if trimmed.is_empty() {
        "/".to_string()
    } else if trimmed.starts_with('/') {
        trimmed.to_string()
    } else {
        format!("/{trimmed}")
    }
}

pub fn parse_multistatus_xml(xml: &str, requested_path: &str) -> Result<Vec<DavEntry>, String> {
    let doc = roxmltree::Document::parse(xml).map_err(|e| format!("Invalid WebDAV XML: {e}"))?;
    let req_norm = normalize_dav_path(requested_path);
    let mut out = Vec::new();
    for node in doc.descendants().filter(|n| n.tag_name().name().eq_ignore_ascii_case("response")) {
        let Some(href_raw) = node
            .descendants()
            .find(|n| n.tag_name().name().eq_ignore_ascii_case("href"))
            .and_then(|n| n.text())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let decoded_path = normalize_dav_path(href_raw);
        if decoded_path == req_norm {
            continue;
        }
        let is_dir = node
            .descendants()
            .any(|n| n.tag_name().name().eq_ignore_ascii_case("collection"));
        let display_name = node
            .descendants()
            .find(|n| n.tag_name().name().eq_ignore_ascii_case("displayname"))
            .and_then(|n| n.text())
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let tail = decoded_path.rsplit('/').next().unwrap_or("").trim();
        let name = display_name.unwrap_or(tail).to_string();
        if name.is_empty() || name.starts_with('.') || name == "@eaDir" || decoded_path.contains("/@eaDir/") {
            continue;
        }
        let size = node
            .descendants()
            .find(|n| n.tag_name().name().eq_ignore_ascii_case("getcontentlength"))
            .and_then(|n| n.text())
            .and_then(|s| s.trim().parse::<u64>().ok());
        let content_type = node
            .descendants()
            .find(|n| n.tag_name().name().eq_ignore_ascii_case("getcontenttype"))
            .and_then(|n| n.text())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        out.push(DavEntry {
            href: href_raw.to_string(),
            decoded_path,
            name,
            is_dir,
            size,
            content_type,
        });
    }
    Ok(out)
}

pub fn codec_and_mime_for_path(path: &str) -> (&'static str, &'static str) {
    let ext = Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "flac" => ("FLAC", "audio/flac"),
        "mp3" => ("MP3", "audio/mpeg"),
        "m4a" | "alac" => ("M4A", "audio/mp4"),
        "aac" => ("AAC", "audio/mp4"),
        "ogg" | "oga" => ("OGG", "audio/ogg"),
        "opus" => ("OPUS", "audio/ogg"),
        "wav" => ("WAV", "audio/wav"),
        "aif" | "aiff" => ("AIFF", "audio/aiff"),
        _ => ("AUDIO", "application/octet-stream"),
    }
}

// Extracts readable (title, artist, album) from relative path such as "Artist/Album/01 - Song.flac"
pub fn parse_track_meta(rel_path: &str) -> (String, String, String) {
    let parts: Vec<&str> = rel_path.split('/').filter(|s| !s.is_empty()).collect();
    let file_name = parts.last().copied().unwrap_or(rel_path);
    let stem = Path::new(file_name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(file_name)
        .trim();
    let stripped = TRACK_PREFIX_RE.replace(stem, "");
    let clean_stem = if stripped.trim().is_empty() { stem } else { stripped.trim() };

    let parent_album = if parts.len() >= 2 {
        parts[parts.len() - 2].trim().to_string()
    } else {
        String::new()
    };
    let parent_artist = if parts.len() >= 3 {
        parts[parts.len() - 3].trim().to_string()
    } else {
        String::new()
    };

    if let Some((art, title)) = clean_stem.split_once(" - ") {
        let a = art.trim();
        let t = title.trim();
        if !t.is_empty() && !a.is_empty() {
            let final_artist = if !parent_artist.is_empty() && parent_artist.eq_ignore_ascii_case(a) {
                parent_artist
            } else {
                a.to_string()
            };
            return (t.to_string(), final_artist, parent_album);
        }
    }
    (clean_stem.to_string(), parent_artist, parent_album)
}

async fn propfind(
    client: &reqwest::Client,
    account: &RemoteAccount,
    secret: &RemoteSecret,
    rel_path: &str,
    depth: &str,
) -> Result<(reqwest::StatusCode, String, String, reqwest::header::HeaderMap), String> {
    let url = build_dav_url(&account.base_url, rel_path, true)?;
    let parsed_path = url::Url::parse(&url).map(|u| u.path().to_string()).unwrap_or_default();
    let method = reqwest::Method::from_bytes(b"PROPFIND").map_err(|e| e.to_string())?;
    let body = r#"<?xml version="1.0" encoding="utf-8"?><d:propfind xmlns:d="DAV:"><d:prop><d:displayname/><d:resourcetype/><d:getcontentlength/><d:getcontenttype/></d:prop></d:propfind>"#;
    let headers = auth_headers(account, secret);
    let resp = apply_headers(
        client
            .request(method, &url)
            .header("Depth", depth)
            .header("Content-Type", "application/xml")
            .body(body),
        &headers,
    )
    .send()
    .await
    .map_err(|e| format!("Couldn't reach server: {e}"))?;
    let status = resp.status();
    let resp_headers = resp.headers().clone();
    let text = resp.text().await.unwrap_or_default();
    Ok((status, text, parsed_path, resp_headers))
}

pub async fn test_connection(
    client: &reqwest::Client,
    account: &RemoteAccount,
    secret: &RemoteSecret,
) -> Result<RemoteTestResult, String> {
    let started = Instant::now();
    let (mut status, mut _body, _path, mut headers) = propfind(client, account, secret, "", "0").await?;
    if matches!(status.as_u16(), 400 | 403 | 405) {
        let fallback = propfind(client, account, secret, "", "1").await?;
        status = fallback.0;
        _body = fallback.1;
        headers = fallback.3;
    }
    if status.as_u16() == 401 || status.as_u16() == 403 {
        return Err(format!("Sign-in failed (HTTP {}).", status.as_u16()));
    }
    if !status.is_success() && status.as_u16() != 207 {
        return Err(format!("Server returned HTTP {}.", status.as_u16()));
    }
    let server_name = headers
        .get("server")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("WebDAV")
        .to_string();
    let dav_ver = headers
        .get("dav")
        .and_then(|v| v.to_str().ok())
        .map(|s| format!("DAV {s}"))
        .unwrap_or_default();
    let auth_mode = if !secret.api_key.trim().is_empty() || !secret.access_token.trim().is_empty() {
        "Bearer token"
    } else if !account.username.trim().is_empty() {
        "Basic auth"
    } else {
        "Anonymous"
    };
    Ok(RemoteTestResult {
        server_name,
        server_version: dav_ver,
        extensions: Vec::new(),
        auth_mode: auth_mode.into(),
        latency_ms: started.elapsed().as_millis() as u64,
        access_token: None,
        user_id: None,
    })
}

fn rel_from_base(decoded_path: &str, root_path: &str) -> Option<String> {
    let clean_root = root_path.trim_end_matches('/');
    let rel = if clean_root.is_empty() {
        decoded_path.trim_start_matches('/')
    } else {
        decoded_path
            .strip_prefix(clean_root)?
            .trim_start_matches('/')
    };
    (!rel.is_empty()).then(|| rel.to_string())
}

pub async fn crawl_index(
    client: &reqwest::Client,
    account: &RemoteAccount,
    secret: &RemoteSecret,
) -> Result<WebDavIndex, String> {
    let root_path = base_root_path(&account.base_url);
    let mut queue: VecDeque<(String, usize)> = VecDeque::new();
    queue.push_back((String::new(), 0));
    let mut visited_dirs = 0usize;
    let mut index = WebDavIndex::default();

    while let Some((dir_rel, depth)) = queue.pop_front() {
        if visited_dirs >= MAX_DIRS || index.track_order.len() >= MAX_TRACKS {
            break;
        }
        visited_dirs += 1;
        let (status, xml, req_path, _headers) = propfind(client, account, secret, &dir_rel, "1").await?;
        if status.as_u16() == 401 || status.as_u16() == 403 {
            return Err(format!("Sign-in failed (HTTP {}).", status.as_u16()));
        }
        if !status.is_success() && status.as_u16() != 207 {
            if visited_dirs == 1 {
                return Err(format!("Server returned HTTP {}.", status.as_u16()));
            }
            continue;
        }
        let entries = parse_multistatus_xml(&xml, &req_path)?;
        let mut dir_audio: Vec<(DavEntry, String)> = Vec::new();
        let mut dir_lrcs: HashMap<String, String> = HashMap::new();
        let mut dir_cover: Option<String> = None;

        for entry in entries {
            let Some(rel) = rel_from_base(&entry.decoded_path, &root_path) else {
                continue;
            };
            if entry.is_dir {
                if depth < MAX_DEPTH {
                    queue.push_back((rel, depth + 1));
                }
                continue;
            }
            let lower_name = entry.name.to_ascii_lowercase();
            if dir_cover.is_none() && COVER_FILENAMES.iter().any(|c| *c == lower_name) {
                dir_cover = Some(rel);
                continue;
            }
            if lower_name.ends_with(".lrc") {
                if let Some(stem) = Path::new(&lower_name).file_stem().and_then(|s| s.to_str()) {
                    dir_lrcs.insert(stem.to_string(), rel);
                }
                continue;
            }
            if is_audio_path(Path::new(&entry.name)) {
                dir_audio.push((entry, rel));
            }
        }

        if dir_audio.is_empty() {
            continue;
        }
        dir_audio.sort_by(|a, b| a.0.name.to_lowercase().cmp(&b.0.name.to_lowercase()));

        let folder_id = format!("dir-{}", fnv1a_hex(if dir_rel.is_empty() { "/" } else { &dir_rel }));
        let cover_id = dir_cover.as_ref().map(|c| {
            let cid = format!("cov-{}", fnv1a_hex(c));
            index.covers.insert(cid.clone(), c.clone());
            cid
        });
        let folder_title = if dir_rel.is_empty() {
            account.name.clone()
        } else {
            dir_rel.rsplit('/').next().unwrap_or(&account.name).to_string()
        };
        let folder_artist = {
            let mut segs = dir_rel.split('/').filter(|s| !s.is_empty());
            let last = segs.next_back();
            let prev = segs.next_back();
            match (prev, last) {
                (Some(a), Some(_)) => a.to_string(),
                _ => String::new(),
            }
        };

        let mut folder_track_ids = Vec::with_capacity(dir_audio.len());
        let src = source_tag(ServerKind::WebDav, &account.id);
        for (entry, rel) in dir_audio {
            if index.track_order.len() >= MAX_TRACKS {
                break;
            }
            let tid = format!("dav-{}", fnv1a_hex(&rel));
            let (title, artist, album_name) = parse_track_meta(&rel);
            let (codec, mime) = codec_and_mime_for_path(&rel);
            let stem_lower = Path::new(&entry.name)
                .file_stem()
                .and_then(|s| s.to_str())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            let lrc_rel_path = dir_lrcs.get(&stem_lower).cloned();
            let thumb = match &cover_id {
                Some(cid) => cover_uri(ServerKind::WebDav, &account.id, cid),
                None => cover_uri(ServerKind::WebDav, &account.id, &format!("emb:{tid}")),
            };
            let song = SongItem {
                id: tid.clone(),
                title,
                artists: if artist.is_empty() {
                    Vec::new()
                } else {
                    vec![ArtistRef { name: artist, id: None }]
                },
                album: if album_name.is_empty() {
                    None
                } else {
                    Some(AlbumRef {
                        name: album_name,
                        id: encode_remote_collection_id(&account.id, &folder_id),
                    })
                },
                duration: None,
                thumbnail: thumb,
                explicit: false,
                music_video_type: None,
                source: Some(src.clone()),
            };
            folder_track_ids.push(tid.clone());
            index.track_order.push(tid.clone());
            index.tracks.insert(
                tid,
                IndexedTrack {
                    song,
                    rel_path: rel,
                    size: entry.size,
                    codec: codec.to_string(),
                    mime: entry.content_type.unwrap_or_else(|| mime.to_string()),
                    lrc_rel_path,
                    sort_key: entry.name.to_lowercase(),
                },
            );
        }

        let folder_thumb = cover_id
            .as_ref()
            .map(|cid| cover_uri(ServerKind::WebDav, &account.id, cid))
            .unwrap_or_default();
        let album = AlbumItem {
            browse_id: encode_remote_collection_id(&account.id, &folder_id),
            playlist_id: None,
            title: folder_title,
            artists: if folder_artist.is_empty() {
                Vec::new()
            } else {
                vec![ArtistRef { name: folder_artist, id: None }]
            },
            year: None,
            thumbnail: folder_thumb,
            explicit: false,
        };
        index.folder_order.push(folder_id.clone());
        index.folders.insert(
            folder_id,
            IndexedFolder {
                album,
                rel_path: dir_rel,
                cover_rel_path: dir_cover,
                track_ids: folder_track_ids,
            },
        );
    }

    Ok(index)
}

pub fn browse_from_index(account_id: &str, index: &WebDavIndex, query: Option<&str>) -> RemoteBrowseResult {
    let q = query.map(|s| s.trim().to_ascii_lowercase()).filter(|s| !s.is_empty());
    let albums = index
        .folder_order
        .iter()
        .filter_map(|id| index.folders.get(id))
        .filter(|f| match &q {
            None => true,
            Some(needle) => {
                f.album.title.to_ascii_lowercase().contains(needle)
                    || f.rel_path.to_ascii_lowercase().contains(needle)
                    || f.album
                        .artists
                        .iter()
                        .any(|a| a.name.to_ascii_lowercase().contains(needle))
            }
        })
        .take(36)
        .map(|f| f.album.clone())
        .collect();
    let songs = index
        .track_order
        .iter()
        .filter_map(|id| index.tracks.get(id))
        .filter(|t| match &q {
            None => true,
            Some(needle) => {
                t.song.title.to_ascii_lowercase().contains(needle)
                    || t.song.artist_names().to_ascii_lowercase().contains(needle)
                    || t.rel_path.to_ascii_lowercase().contains(needle)
            }
        })
        .take(60)
        .map(|t| t.song.clone())
        .collect();
    RemoteBrowseResult {
        account_id: account_id.to_string(),
        albums,
        playlists: Vec::new(),
        songs,
    }
}

pub fn album_tracks_from_index(account: &RemoteAccount, index: &WebDavIndex, folder_id: &str) -> Result<RemoteCollection, String> {
    let folder = index
        .folders
        .get(folder_id)
        .ok_or_else(|| "Folder not found. Refresh the server library.".to_string())?;
    let mut items: Vec<&IndexedTrack> = folder
        .track_ids
        .iter()
        .filter_map(|id| index.tracks.get(id))
        .collect();
    items.sort_by(|a, b| a.sort_key.cmp(&b.sort_key));
    let songs: Vec<SongItem> = items.into_iter().map(|t| t.song.clone()).collect();
    let artist = folder
        .album
        .artists
        .first()
        .map(|a| a.name.as_str())
        .unwrap_or("");
    let subtitle = if !artist.is_empty() {
        format!("{artist} · {} songs", songs.len())
    } else {
        format!("{} · {} songs", account.name, songs.len())
    };
    let cover = (!folder.album.thumbnail.is_empty()).then(|| folder.album.thumbnail.clone());
    Ok(RemoteCollection {
        title: folder.album.title.clone(),
        subtitle,
        cover,
        songs,
    })
}

pub fn resolve_stream_from_index(
    account: &RemoteAccount,
    secret: &RemoteSecret,
    index: &WebDavIndex,
    song: &SongItem,
) -> Result<RemoteStreamInfo, String> {
    let track = index
        .tracks
        .get(&song.id)
        .ok_or_else(|| "File not found on WebDAV server. Refresh library and try again.".to_string())?;
    let url = build_dav_url(&account.base_url, &track.rel_path, false)?;
    Ok(RemoteStreamInfo {
        url,
        headers: auth_headers(account, secret),
        codec: track.codec.clone(),
        mime: Some(track.mime.clone()),
        bitrate_kbps: None,
        sample_rate: None,
        file_size: track.size,
        duration_secs: song.duration.map(|d| d as f64),
        replay_gain: None,
        transcoded: false,
        live: false,
        allow_invalid_certs: account.allow_invalid_certs,
        provider_label: format!("{} ({})", account.name, ServerKind::WebDav.label()),
    })
}

pub async fn fetch_cover(
    client: &reqwest::Client,
    account: &RemoteAccount,
    secret: &RemoteSecret,
    index: &WebDavIndex,
    cover_id: &str,
) -> Option<Vec<u8>> {
    let headers = auth_headers(account, secret);
    if let Some(rel) = index.covers.get(cover_id) {
        let url = build_dav_url(&account.base_url, rel, false).ok()?;
        let resp = apply_headers(client.get(url), &headers).send().await.ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let bytes = resp.bytes().await.ok()?;
        return (!bytes.is_empty()).then(|| bytes.to_vec());
    }
    if let Some(tid) = cover_id.strip_prefix("emb:") {
        let track = index.tracks.get(tid)?;
        let url = build_dav_url(&account.base_url, &track.rel_path, false).ok()?;
        let resp = apply_headers(
            client
                .get(url)
                .header("Range", format!("bytes=0-{}", EMBED_COVER_RANGE_BYTES - 1)),
            &headers,
        )
        .send()
        .await
        .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let bytes = resp.bytes().await.ok()?;
        if bytes.is_empty() {
            return None;
        }
        let sliced = if bytes.len() > EMBED_COVER_RANGE_BYTES {
            bytes[..EMBED_COVER_RANGE_BYTES].to_vec()
        } else {
            bytes.to_vec()
        };
        return extract_embedded_cover(&sliced);
    }
    if let Some(folder) = index.folders.get(cover_id) {
        if let Some(rel) = &folder.cover_rel_path {
            let url = build_dav_url(&account.base_url, rel, false).ok()?;
            let resp = apply_headers(client.get(url), &headers).send().await.ok()?;
            if resp.status().is_success() {
                let bytes = resp.bytes().await.ok()?;
                return (!bytes.is_empty()).then(|| bytes.to_vec());
            }
        }
    }
    None
}

fn extract_embedded_cover(bytes: &[u8]) -> Option<Vec<u8>> {
    use lofty::file::TaggedFileExt;
    use lofty::picture::PictureType;
    let mut cursor = Cursor::new(bytes);
    let tagged = lofty::probe::Probe::new(&mut cursor).guess_file_type().ok()?.read().ok()?;
    let tag = tagged.primary_tag().or_else(|| tagged.first_tag())?;
    let pic = tag
        .pictures()
        .iter()
        .find(|p| p.pic_type() == PictureType::CoverFront)
        .or_else(|| tag.pictures().first())?;
    let data = pic.data();
    (!data.is_empty()).then(|| data.to_vec())
}

pub async fn fetch_lyrics(
    client: &reqwest::Client,
    account: &RemoteAccount,
    secret: &RemoteSecret,
    index: &WebDavIndex,
    song_id: &str,
) -> Option<String> {
    let rel = index.tracks.get(song_id)?.lrc_rel_path.as_ref()?;
    let url = build_dav_url(&account.base_url, rel, false).ok()?;
    let headers = auth_headers(account, secret);
    let resp = apply_headers(client.get(url), &headers).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let text = resp.text().await.ok()?;
    let clean = text.strip_prefix('\u{feff}').unwrap_or(&text);
    (!clean.trim().is_empty()).then(|| clean.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_multistatus_xml_and_skips_self_and_hidden() {
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
        <d:multistatus xmlns:d="DAV:">
          <d:response>
            <d:href>/music/</d:href>
            <d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop></d:propstat>
          </d:response>
          <d:response>
            <d:href>/music/Artist%20One/</d:href>
            <d:propstat><d:prop><d:displayname>Artist One</d:displayname><d:resourcetype><d:collection/></d:resourcetype></d:prop></d:propstat>
          </d:response>
          <d:response>
            <d:href>/music/.hidden.mp3</d:href>
            <d:propstat><d:prop><d:getcontentlength>1024</d:getcontentlength></d:prop></d:propstat>
          </d:response>
          <d:response>
            <d:href>/music/01%20-%20Midnight.flac</d:href>
            <d:propstat><d:prop><d:getcontentlength>32000000</d:getcontentlength><d:getcontenttype>audio/flac</d:getcontenttype></d:prop></d:propstat>
          </d:response>
        </d:multistatus>"#;
        let entries = parse_multistatus_xml(xml, "/music/").unwrap();
        assert_eq!(entries.len(), 2);
        assert!(entries[0].is_dir);
        assert_eq!(entries[0].name, "Artist One");
        assert!(!entries[1].is_dir);
        assert_eq!(entries[1].name, "01 - Midnight.flac");
        assert_eq!(entries[1].size, Some(32_000_000));
        assert_eq!(entries[1].content_type.as_deref(), Some("audio/flac"));
    }

    #[test]
    fn parses_track_metadata_from_relative_paths() {
        let (t, a, al) = parse_track_meta("Radiohead/In Rainbows/01 - 15 Step.flac");
        assert_eq!(t, "15 Step");
        assert_eq!(a, "Radiohead");
        assert_eq!(al, "In Rainbows");

        let (t2, a2, al2) = parse_track_meta("Single/02. Night Drive.mp3");
        assert_eq!(t2, "Night Drive");
        assert_eq!(a2, "");
        assert_eq!(al2, "Single");

        let (t3, a3, al3) = parse_track_meta("Artist/Album/Daft Punk - Harder.flac");
        assert_eq!(t3, "Harder");
        assert_eq!(a3, "Daft Punk");
        assert_eq!(al3, "Album");
    }

    #[test]
    fn builds_bearer_basic_and_anonymous_auth_headers() {
        let mut acc = RemoteAccount {
            id: "d1".into(),
            kind: ServerKind::WebDav,
            name: "NAS".into(),
            base_url: "https://nas.local/music".into(),
            username: "alice".into(),
            enabled: true,
            allow_insecure_http: false,
            allow_invalid_certs: false,
            transcode_policy: super::super::TranscodePolicy::DirectPlay,
            server_version: String::new(),
            extensions: Vec::new(),
            created_at: 0,
        };
        let mut sec = RemoteSecret { api_key: "tok123".into(), ..Default::default() };
        assert_eq!(auth_headers(&acc, &sec), vec![("Authorization".into(), "Bearer tok123".into())]);

        sec.api_key.clear();
        sec.password = "pw".into();
        let basic = auth_headers(&acc, &sec);
        assert!(basic[0].1.starts_with("Basic "));

        acc.username.clear();
        assert!(auth_headers(&acc, &sec).is_empty());
    }

    #[test]
    fn filters_index_for_browse_queries() {
        let mut idx = WebDavIndex::default();
        let fid = "dir-1".to_string();
        let tid = "dav-1".to_string();
        idx.folder_order.push(fid.clone());
        idx.folders.insert(
            fid.clone(),
            IndexedFolder {
                album: AlbumItem {
                    browse_id: "remote:d1:dir-1".into(),
                    playlist_id: None,
                    title: "Midnight Album".into(),
                    artists: vec![ArtistRef { name: "Luna".into(), id: None }],
                    year: None,
                    thumbnail: String::new(),
                    explicit: false,
                },
                rel_path: "Luna/Midnight Album".into(),
                cover_rel_path: None,
                track_ids: vec![tid.clone()],
            },
        );
        idx.track_order.push(tid.clone());
        idx.tracks.insert(
            tid.clone(),
            IndexedTrack {
                song: SongItem {
                    id: tid,
                    title: "Starlight".into(),
                    artists: vec![ArtistRef { name: "Luna".into(), id: None }],
                    album: None,
                    duration: None,
                    thumbnail: String::new(),
                    explicit: false,
                    music_video_type: None,
                    source: Some("dav:d1".into()),
                },
                rel_path: "Luna/Midnight Album/Starlight.flac".into(),
                size: Some(1234),
                codec: "FLAC".into(),
                mime: "audio/flac".into(),
                lrc_rel_path: None,
                sort_key: "starlight.flac".into(),
            },
        );
        let hit = browse_from_index("d1", &idx, Some("star"));
        assert_eq!(hit.songs.len(), 1);
        assert_eq!(hit.albums.len(), 0);
        let miss = browse_from_index("d1", &idx, Some("zzz"));
        assert!(miss.songs.is_empty());
    }
}
