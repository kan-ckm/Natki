// offline downloads stored in a user-managed folder (default ~/Music/Natki/Downloads)
// with internal video_id mapping, cover cache paths, and 3-layer self-healing in data_dir

pub mod smart;
pub use smart::{smart_config_from_settings, SmartConfig, SmartSource, SMART_BATCH_CAP};

use crate::local::is_audio_path;
use crate::youtube::models::SongItem;
use lofty::config::WriteOptions;
use lofty::file::{AudioFile, TaggedFileExt};
use lofty::picture::{MimeType, Picture, PictureType};
use lofty::prelude::*;
use lofty::tag::{ItemKey, Tag};
use ring::digest::{Context, SHA256};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

const INDEX_FILE: &str = "OfflineIndex.json";
const FINGERPRINT_SLICE: usize = 64 * 1024;
const MAX_WALK_DEPTH: usize = 12;
const MAX_NAME_LEN: usize = 80;
pub const MAX_LYRICS_BYTES: usize = 1024 * 1024;
const NATKI_ID_PREFIX: &str = "natki:id=";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OfflineStatus {
    Ready,
    Missing,
    Broken,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DownloadOrigin {
    #[default]
    Manual,
    Smart,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OfflineEntry {
    pub song: SongItem,
    // relative to downloads_dir whenever the file lives inside it, so moving the whole folder keeps working
    pub file_path: String,
    pub cover_file: Option<String>,
    pub mime: String,
    pub codec: String,
    pub bytes: u64,
    pub modified_ms: i64,
    pub duration_secs: Option<f64>,
    pub loudness_db: Option<f64>,
    pub inode: Option<(u64, u64)>,
    pub fingerprint: Option<String>,
    pub tag_embedded: bool,
    pub status: OfflineStatus,
    pub high_quality: bool,
    pub downloaded_at: i64,
    #[serde(default)]
    pub origin: DownloadOrigin,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub smart_added_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_played_at: Option<i64>,
}

#[derive(Clone, Debug, Default)]
pub struct OfflineSnapshot {
    pub downloads_dir: String,
    pub entries: Vec<OfflineEntry>,
    pub ready_count: usize,
    pub broken_count: usize,
    pub total_bytes: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReconcileReport {
    pub healed: usize,
    pub updated: usize,
    pub removed: usize,
    pub broken: usize,
}

impl ReconcileReport {
    pub fn changed(self) -> bool {
        self.healed > 0 || self.updated > 0 || self.removed > 0 || self.broken > 0
    }
}

pub enum LookupResult {
    NotFound,
    Ready { entry: OfflineEntry, path: PathBuf },
    Broken { title: String },
    Missing,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct IndexFile {
    #[serde(default)]
    entries: Vec<OfflineEntry>,
}

struct State {
    downloads_dir: PathBuf,
    entries: HashMap<String, OfflineEntry>,
    // canonical thumbnail key -> song_id for O(1) offline cover lookup across size variants
    thumb_index: HashMap<String, String>,
}

// normalizes googleusercontent/ggpht size suffixes and ytimg variants so cached covers match any requested size
pub fn canonical_thumb_key(url: &str) -> String {
    let trimmed = url.trim();
    let base = trimmed.split('?').next().unwrap_or(trimmed);
    for marker in ["ytimg.com/vi/", "ytimg.com/vi_webp/"] {
        if let Some(pos) = base.find(marker) {
            let after = &base[pos + marker.len()..];
            if let Some(video_id) = after.split('/').next().filter(|s| !s.is_empty()) {
                return format!("ytimg:{video_id}");
            }
        }
    }
    if base.contains("googleusercontent.com/") || base.contains("ggpht.com/") {
        if let (Some(slash), Some(eq)) = (base.rfind('/'), base.rfind('=')) {
            if eq > slash {
                return base[..eq].to_string();
            }
        }
    }
    base.to_string()
}

fn build_thumb_index(entries: &HashMap<String, OfflineEntry>) -> HashMap<String, String> {
    let mut map = HashMap::with_capacity(entries.len() * 2);
    for (id, entry) in entries {
        map.insert(format!("ytimg:{id}"), id.clone());
        if !entry.song.thumbnail.is_empty() {
            map.insert(canonical_thumb_key(&entry.song.thumbnail), id.clone());
        }
    }
    map
}

pub struct OfflineStore {
    index_path: PathBuf,
    covers_dir: PathBuf,
    smart_dir: PathBuf,
    state: RwLock<State>,
}

pub fn default_downloads_dir() -> PathBuf {
    let music = dirs::audio_dir()
        .or_else(|| dirs::home_dir().map(|h| h.join("Music")))
        .unwrap_or_else(|| PathBuf::from("Music"));
    music.join("Natki").join("Downloads")
}

pub fn safe_id(video_id: &str) -> String {
    let out: String = video_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    if out.is_empty() {
        "track".to_string()
    } else {
        out
    }
}

pub fn lyrics_path(data_dir: &Path, song_id: &str) -> PathBuf {
    data_dir
        .join("offline")
        .join("lyrics")
        .join(format!("{}.lrc", safe_id(song_id)))
}

pub fn lyrics_translation_path(data_dir: &Path, song_id: &str, target_lang: &str) -> PathBuf {
    let lang = safe_id(target_lang);
    data_dir
        .join("offline")
        .join("lyrics_tr")
        .join(format!("{}_{}.json", safe_id(song_id), lang))
}

pub fn load_lyrics_translation(data_dir: &Path, song_id: &str, target_lang: &str) -> Option<Vec<Option<String>>> {
    let raw = fs::read_to_string(lyrics_translation_path(data_dir, song_id, target_lang)).ok()?;
    serde_json::from_str(&raw).ok()
}

pub fn save_lyrics_translation(data_dir: &Path, song_id: &str, target_lang: &str, lines: &[Option<String>]) {
    let path = lyrics_translation_path(data_dir, song_id, target_lang);
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string(lines) {
        let tmp = path.with_extension("json.tmp");
        if fs::write(&tmp, json.as_bytes()).is_ok() {
            let _ = fs::rename(&tmp, &path);
        } else {
            let _ = fs::remove_file(&tmp);
        }
    }
}

// saves user-imported lyrics atomically under <data_dir>/offline/lyrics/<safe_id>.lrc
pub fn save_lyrics(data_dir: &Path, song_id: &str, raw: &str) -> Result<PathBuf, String> {
    let text = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    if text.trim().is_empty() {
        return Err("That lyrics file is empty.".into());
    }
    if text.len() > MAX_LYRICS_BYTES {
        return Err("That lyrics file is too large.".into());
    }
    let path = lyrics_path(data_dir, song_id);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|_| "Couldn't save those lyrics.".to_string())?;
    }
    let tmp = path.with_extension("lrc.tmp");
    let res = File::create(&tmp)
        .and_then(|mut f| {
            f.write_all(text.as_bytes())?;
            f.sync_all()
        })
        .and_then(|_| fs::rename(&tmp, &path));
    if res.is_err() {
        let _ = fs::remove_file(&tmp);
        return Err("Couldn't save those lyrics.".into());
    }
    Ok(path)
}

pub fn load_lyrics(data_dir: &Path, song_id: &str) -> Option<String> {
    let path = lyrics_path(data_dir, song_id);
    let len = fs::metadata(&path).ok()?.len();
    if len == 0 || len > MAX_LYRICS_BYTES as u64 {
        return None;
    }
    let text = fs::read_to_string(&path).ok()?;
    let clean = text.strip_prefix('\u{feff}').unwrap_or(&text);
    (!clean.trim().is_empty()).then(|| clean.to_string())
}

pub fn remove_lyrics(data_dir: &Path, song_id: &str) -> bool {
    let path = lyrics_path(data_dir, song_id);
    fs::remove_file(&path).is_ok()
}

pub fn import_lyrics_raw(data_dir: &Path, song_id: &str, raw: &str) -> Result<crate::lyrics::models::Lyrics, String> {
    if raw.len() > MAX_LYRICS_BYTES {
        return Err("That lyrics file is too large.".into());
    }
    let clean = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let mut parsed = crate::lyrics::parser::LyricsParser::parse(clean, crate::lyrics::models::LyricsProvider::Module)
        .filter(|l| !l.lines.is_empty())
        .ok_or_else(|| "That lyrics file is empty.".to_string())?;
    save_lyrics(data_dir, song_id, clean)?;
    parsed.provider_name = crate::lyrics::models::IMPORTED_LYRICS_NAME.into();
    Ok(parsed)
}

pub fn validate_lyrics_url(raw_url: &str) -> Result<url::Url, String> {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() {
        return Err("Enter a lyrics URL first.".into());
    }
    let parsed = url::Url::parse(trimmed).map_err(|_| "That doesn't look like a valid URL.".to_string())?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return Err("Lyrics URL must start with http:// or https://.".into());
    }
    Ok(parsed)
}

pub async fn fetch_lyrics_url(http: &reqwest::Client, raw_url: &str) -> Result<String, String> {
    let url = validate_lyrics_url(raw_url)?;
    let mut resp = http
        .get(url)
        .header("Accept", "text/plain, */*;q=0.8")
        .timeout(std::time::Duration::from_secs(15))
        .send()
        .await
        .map_err(|e| format!("Couldn't download lyrics ({e})."))?;
    if !resp.status().is_success() {
        return Err(format!("Couldn't download lyrics (HTTP {}).", resp.status().as_u16()));
    }
    if let Some(ct) = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
    {
        let lower = ct.to_ascii_lowercase();
        if lower.starts_with("text/html") || lower.starts_with("application/xhtml") {
            return Err("That URL returned a web page, not a .lrc or .txt lyrics file.".into());
        }
    }
    let mut buf = Vec::new();
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| format!("Couldn't download lyrics ({e})."))?
    {
        if buf.len().saturating_add(chunk.len()) > MAX_LYRICS_BYTES {
            return Err("That lyrics file is too large.".into());
        }
        buf.extend_from_slice(&chunk);
    }
    let text = String::from_utf8(buf).map_err(|_| "That URL didn't return UTF-8 text lyrics.".to_string())?;
    let clean = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let head = clean.trim_start().to_ascii_lowercase();
    if head.starts_with("<!doctype html") || head.starts_with("<html") {
        return Err("That URL returned a web page, not a .lrc or .txt lyrics file.".into());
    }
    if clean.trim().is_empty() {
        return Err("That lyrics file is empty.".into());
    }
    Ok(clean.to_string())
}

pub fn lyrics_mtime_ms(data_dir: &Path, song_id: &str) -> Option<i64> {
    let meta = fs::metadata(lyrics_path(data_dir, song_id)).ok()?;
    let modified = meta.modified().ok()?;
    modified
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_millis()).ok())
}

pub fn list_lyrics(data_dir: &Path) -> Vec<(String, i64)> {
    let dir = data_dir.join("offline").join("lyrics");
    let Ok(entries) = fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        if out.len() >= 2000 {
            break;
        }
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("lrc") {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_LYRICS_BYTES as u64 {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()).filter(|s| !s.is_empty()) else {
            continue;
        };
        let mtime = meta
            .modified()
            .ok()
            .and_then(|m| m.duration_since(UNIX_EPOCH).ok())
            .and_then(|d| i64::try_from(d.as_millis()).ok())
            .unwrap_or(0);
        out.push((stem.to_string(), mtime));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

pub fn load_all_lyrics(data_dir: &Path) -> HashMap<String, (String, i64)> {
    let mut map = HashMap::new();
    for (id, mtime) in list_lyrics(data_dir) {
        if let Some(raw) = load_lyrics(data_dir, &id) {
            map.insert(id, (raw, mtime));
        }
    }
    map
}

pub fn save_lyrics_if_newer(
    data_dir: &Path,
    song_id: &str,
    raw: &str,
    remote_updated_ms: i64,
) -> Result<bool, String> {
    if let Some(local_ms) = lyrics_mtime_ms(data_dir, song_id) {
        if remote_updated_ms <= local_ms + 1000 {
            return Ok(false);
        }
    }
    let clean = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let parsed = crate::lyrics::parser::LyricsParser::parse(clean, crate::lyrics::models::LyricsProvider::Module)
        .filter(|l| !l.lines.is_empty())
        .ok_or_else(|| "That lyrics file is empty.".to_string())?;
    let _ = parsed;
    save_lyrics(data_dir, song_id, clean)?;
    Ok(true)
}

pub fn sanitize_component(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len().min(MAX_NAME_LEN));
    let mut prev_space = false;
    for ch in raw.chars() {
        let forbidden = ch.is_control()
            || matches!(ch, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|');
        let mapped = if forbidden { ' ' } else { ch };
        if mapped.is_whitespace() {
            if !prev_space && !out.is_empty() {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(mapped);
            prev_space = false;
        }
        if out.chars().count() >= MAX_NAME_LEN {
            break;
        }
    }
    out.trim_matches(|c: char| c.is_whitespace() || c == '.').to_string()
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub fn file_meta(path: &Path) -> Option<(u64, i64, Option<(u64, u64)>)> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    let modified_ms = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    #[cfg(unix)]
    let inode = {
        use std::os::unix::fs::MetadataExt;
        Some((meta.dev(), meta.ino()))
    };
    #[cfg(not(unix))]
    let inode = None;
    Some((meta.len(), modified_ms, inode))
}

// lightweight sha-256 over file length + first 64 KiB + last 64 KiB so renames/moves match without hashing whole files
pub fn file_fingerprint(path: &Path) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let mut ctx = Context::new(&SHA256);
    ctx.update(&len.to_le_bytes());
    let mut buf = vec![0u8; FINGERPRINT_SLICE];
    let head = file.read(&mut buf).ok()?;
    ctx.update(&buf[..head]);
    if len > FINGERPRINT_SLICE as u64 {
        let start = len.saturating_sub(FINGERPRINT_SLICE as u64);
        if file.seek(SeekFrom::Start(start)).is_ok() {
            let tail = file.read(&mut buf).ok()?;
            ctx.update(&buf[..tail]);
        }
    }
    let digest = ctx.finish();
    let mut hex = String::with_capacity(digest.as_ref().len() * 2);
    for b in digest.as_ref() {
        use std::fmt::Write as _;
        let _ = write!(hex, "{b:02x}");
    }
    Some(hex)
}

// picks a human-friendly unique path `<Artist> - <Title>.<ext>` and its `.{ext}.part` temp sibling
pub fn allocate_target(downloads_dir: &Path, song: &SongItem, ext: &str) -> Result<(PathBuf, PathBuf), String> {
    fs::create_dir_all(downloads_dir)
        .map_err(|e| format!("Couldn't create downloads folder ({e})."))?;
    let clean_ext = ext.trim_start_matches('.').to_ascii_lowercase();
    let ext = if clean_ext.is_empty() { "m4a" } else { clean_ext.as_str() };
    let artist = sanitize_component(&song.artist_names());
    let title = sanitize_component(&song.title);
    let stem = match (artist.is_empty(), title.is_empty()) {
        (false, false) => format!("{artist} - {title}"),
        (true, false) => title,
        (false, true) => format!("{artist} - {}", safe_id(&song.id)),
        (true, true) => safe_id(&song.id),
    };
    let mut final_path = downloads_dir.join(format!("{stem}.{ext}"));
    let mut n = 2usize;
    while final_path.exists() {
        final_path = downloads_dir.join(format!("{stem} ({n}).{ext}"));
        n += 1;
    }
    let part_name = format!(
        "{}.{ext}.part",
        final_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("track")
    );
    let part_path = downloads_dir.join(part_name);
    Ok((final_path, part_path))
}

// picks a deterministic managed path `<smart_dir>/<safe_id>.<ext>` outside the user's Downloads folder
pub fn allocate_smart_target(smart_dir: &Path, song_id: &str, ext: &str) -> Result<(PathBuf, PathBuf), String> {
    fs::create_dir_all(smart_dir)
        .map_err(|e| format!("Couldn't create smart downloads folder ({e})."))?;
    let clean_ext = ext.trim_start_matches('.').to_ascii_lowercase();
    let ext = if clean_ext.is_empty() { "m4a" } else { clean_ext.as_str() };
    let stem = safe_id(song_id);
    let final_path = smart_dir.join(format!("{stem}.{ext}"));
    let part_path = smart_dir.join(format!("{stem}.{ext}.part"));
    Ok((final_path, part_path))
}

// writes metadata and a `natki:id=<id>` marker via lofty; callers must run this on a copy and verify with symphonia before replacing
pub fn embed_tags_safe(path: &Path, song: &SongItem, cover_bytes: Option<&[u8]>, ext: &str) -> bool {
    if ext.eq_ignore_ascii_case("webm") {
        return false;
    }
    let Ok(mut tagged) = lofty::read_from_path(path) else {
        return false;
    };
    let tag_type = tagged.primary_tag_type();
    if tagged.tag(tag_type).is_none() {
        tagged.insert_tag(Tag::new(tag_type));
    }
    let Some(tag) = tagged.tag_mut(tag_type) else {
        return false;
    };
    if !song.title.trim().is_empty() {
        tag.set_title(song.title.trim().to_string());
    }
    let artist = song.artist_names();
    if !artist.trim().is_empty() {
        tag.set_artist(artist.trim().to_string());
    }
    if let Some(album) = song.album.as_ref().map(|a| a.name.trim()).filter(|n| !n.is_empty()) {
        tag.set_album(album.to_string());
    }
    tag.insert_text(ItemKey::Comment, format!("{NATKI_ID_PREFIX}{}", song.id));
    if let Some(bytes) = cover_bytes.filter(|b| !b.is_empty()) {
        let mime = detect_image_mime(bytes);
        let pic = Picture::unchecked(bytes.to_vec()).pic_type(PictureType::CoverFront).mime_type(mime).build();
        tag.push_picture(pic);
    }
    tagged.save_to_path(path, WriteOptions::default()).is_ok()
}

fn strip_embedded_id_prefix(raw: &str) -> Option<&str> {
    raw.trim()
        .strip_prefix(NATKI_ID_PREFIX)
        .map(str::trim)
        .filter(|id| !id.is_empty())
}

pub fn read_embedded_video_id(path: &Path) -> Option<String> {
    let tagged = lofty::read_from_path(path).ok()?;
    for tag in tagged.tags() {
        for item in tag.get_strings(ItemKey::Comment) {
            if let Some(id) = strip_embedded_id_prefix(item) {
                return Some(id.to_string());
            }
        }
        if let Some(comment) = tag.comment() {
            if let Some(id) = strip_embedded_id_prefix(&comment) {
                return Some(id.to_string());
            }
        }
    }
    None
}

fn detect_image_mime(bytes: &[u8]) -> MimeType {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        MimeType::Png
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        MimeType::Unknown("image/webp".to_string())
    } else {
        MimeType::Jpeg
    }
}

pub fn cleanup_orphan_parts(dir: &Path) -> usize {
    let mut removed = 0usize;
    cleanup_walk(dir, 0, &mut removed);
    removed
}

fn cleanup_walk(dir: &Path, depth: usize, removed: &mut usize) {
    if depth > 4 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if name_str.starts_with('.') {
            continue;
        }
        let path = entry.path();
        let Ok(ft) = entry.file_type() else { continue };
        if ft.is_dir() {
            cleanup_walk(&path, depth + 1, removed);
        } else if ft.is_file() && (name_str.ends_with(".part") || name_str.ends_with(".tagged.m4a")) {
            if fs::remove_file(&path).is_ok() {
                *removed += 1;
            }
        }
    }
}

fn walk_audio(dir: &Path, out: &mut Vec<PathBuf>, depth: usize) {
    if depth > MAX_WALK_DEPTH {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name();
        if name.to_string_lossy().starts_with('.') {
            continue;
        }
        let path = entry.path();
        let Ok(ft) = entry.file_type() else { continue };
        if ft.is_dir() {
            walk_audio(&path, out, depth + 1);
        } else if ft.is_file() && is_audio_path(&path) {
            out.push(path);
        }
    }
}

fn store_path(base: &Path, path: &Path) -> String {
    if let Ok(rel) = path.strip_prefix(base) {
        rel.to_string_lossy().into_owned()
    } else {
        path.to_string_lossy().into_owned()
    }
}

fn resolve_path(base: &Path, stored: &str) -> PathBuf {
    let p = Path::new(stored);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        base.join(p)
    }
}

fn load_index(index_path: &Path) -> HashMap<String, OfflineEntry> {
    let Ok(raw) = fs::read_to_string(index_path) else {
        return HashMap::new();
    };
    let Ok(parsed) = serde_json::from_str::<IndexFile>(&raw) else {
        return HashMap::new();
    };
    parsed
        .entries
        .into_iter()
        .filter(|e| !e.song.id.is_empty())
        .map(|e| (e.song.id.clone(), e))
        .collect()
}

fn save_index_atomic(index_path: &Path, entries: &HashMap<String, OfflineEntry>) -> Result<(), String> {
    if let Some(parent) = index_path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Couldn't create index directory ({e})."))?;
    }
    let mut list: Vec<OfflineEntry> = entries.values().cloned().collect();
    list.sort_by(|a, b| b.downloaded_at.cmp(&a.downloaded_at));
    let raw = serde_json::to_vec_pretty(&IndexFile { entries: list })
        .map_err(|e| format!("Couldn't encode offline index ({e})."))?;
    let tmp = index_path.with_extension("json.tmp");
    let mut file = File::create(&tmp).map_err(|e| format!("Couldn't write offline index ({e})."))?;
    file.write_all(&raw).map_err(|e| format!("Couldn't write offline index ({e})."))?;
    let _ = file.sync_all();
    drop(file);
    let mut last_err = None;
    for delay_ms in [0u64, 25, 50, 100] {
        if delay_ms > 0 {
            std::thread::sleep(std::time::Duration::from_millis(delay_ms));
        }
        match fs::rename(&tmp, index_path) {
            Ok(()) => return Ok(()),
            Err(e) => last_err = Some(e),
        }
    }
    let _ = fs::remove_file(&tmp);
    Err(format!("Couldn't commit offline index ({}).", last_err.map(|e| e.to_string()).unwrap_or_default()))
}

impl OfflineStore {
    pub fn open(data_dir: &Path, downloads_dir: PathBuf) -> Arc<Self> {
        let index_path = data_dir.join(INDEX_FILE);
        let covers_dir = data_dir.join("offline").join("covers");
        let smart_dir = data_dir.join("offline").join("smart");
        let entries = load_index(&index_path);
        let thumb_index = build_thumb_index(&entries);
        Arc::new(Self {
            index_path,
            covers_dir,
            smart_dir,
            state: RwLock::new(State { downloads_dir, entries, thumb_index }),
        })
    }

    pub fn smart_dir(&self) -> PathBuf {
        self.smart_dir.clone()
    }

    pub fn is_smart(&self, song_id: &str) -> bool {
        self.state
            .read()
            .ok()
            .and_then(|s| s.entries.get(song_id).map(|e| e.origin == DownloadOrigin::Smart))
            .unwrap_or(false)
    }

    pub fn entry(&self, song_id: &str) -> Option<OfflineEntry> {
        self.state.read().ok()?.entries.get(song_id).cloned()
    }

    pub fn entry_path(&self, song_id: &str) -> Option<PathBuf> {
        let s = self.state.read().ok()?;
        let entry = s.entries.get(song_id)?;
        Some(resolve_path(&s.downloads_dir, &entry.file_path))
    }

    // RAM-only touch so normal playback never rewrites OfflineIndex.json on every song start
    pub fn touch_played(&self, song_id: &str, at_ms: i64) {
        if let Ok(mut s) = self.state.write() {
            if let Some(e) = s.entries.get_mut(song_id) {
                e.last_played_at = Some(e.last_played_at.unwrap_or(0).max(at_ms));
            }
        }
    }

    pub fn promote_to_manual(&self, song_id: &str, abs_path: &Path, tag_embedded: bool) -> Result<bool, String> {
        let (bytes, modified_ms, inode) = file_meta(abs_path).ok_or_else(|| "Promoted file disappeared.".to_string())?;
        let fingerprint = file_fingerprint(abs_path);
        let mut s = self.state.write().map_err(|_| "Offline store lock poisoned.".to_string())?;
        let new_rel = store_path(&s.downloads_dir, abs_path);
        let Some(entry) = s.entries.get_mut(song_id) else {
            return Ok(false);
        };
        entry.origin = DownloadOrigin::Manual;
        entry.smart_added_at = None;
        entry.file_path = new_rel;
        entry.bytes = bytes;
        entry.modified_ms = modified_ms;
        entry.inode = inode;
        entry.fingerprint = fingerprint;
        entry.tag_embedded = tag_embedded;
        entry.status = OfflineStatus::Ready;
        save_index_atomic(&self.index_path, &s.entries)?;
        Ok(true)
    }

    pub fn downloads_dir(&self) -> PathBuf {
        self.state.read().map(|s| s.downloads_dir.clone()).unwrap_or_else(|_| default_downloads_dir())
    }

    pub fn set_downloads_dir(&self, dir: PathBuf) {
        if let Ok(mut s) = self.state.write() {
            // convert existing relative paths to absolute under the old base so tracks keep playing across folder change
            let old = s.downloads_dir.clone();
            if old != dir {
                for entry in s.entries.values_mut() {
                    let abs = resolve_path(&old, &entry.file_path);
                    entry.file_path = store_path(&dir, &abs);
                }
                s.downloads_dir = dir;
                let _ = save_index_atomic(&self.index_path, &s.entries);
            }
        }
    }

    pub fn cover_path_for(&self, video_id: &str) -> PathBuf {
        self.covers_dir.join(format!("{}.jpg", safe_id(video_id)))
    }

    pub fn has_ready(&self, song_id: &str) -> bool {
        self.state
            .read()
            .ok()
            .and_then(|s| s.entries.get(song_id).map(|e| e.status == OfflineStatus::Ready))
            .unwrap_or(false)
    }

    // O(1) ram-only check so online image requests pay zero blocking-thread overhead on cache miss
    pub fn has_cover_url(&self, url: &str) -> bool {
        if url.is_empty() {
            return false;
        }
        let key = canonical_thumb_key(url);
        self.state.read().ok().is_some_and(|s| s.thumb_index.contains_key(&key))
    }

    // reads cached cover bytes (or embedded lofty picture) without holding the lock across disk i/o
    pub fn cover_bytes_for_url(&self, url: &str) -> Option<Vec<u8>> {
        if url.is_empty() {
            return None;
        }
        let key = canonical_thumb_key(url);
        let (candidates, audio_path) = {
            let s = self.state.read().ok()?;
            let song_id = s.thumb_index.get(&key)?;
            let entry = s.entries.get(song_id)?;
            let mut paths = Vec::with_capacity(2);
            if let Some(cover) = &entry.cover_file {
                paths.push(PathBuf::from(cover));
            }
            let fallback = self.cover_path_for(&entry.song.id);
            if !paths.contains(&fallback) {
                paths.push(fallback);
            }
            let audio_path = resolve_path(&s.downloads_dir, &entry.file_path);
            (paths, audio_path)
        };
        for path in candidates {
            if let Ok(bytes) = fs::read(&path) {
                if !bytes.is_empty() {
                    return Some(bytes);
                }
            }
        }
        let tagged = lofty::read_from_path(&audio_path).ok()?;
        let tag = tagged.primary_tag().or_else(|| tagged.first_tag())?;
        let pic = tag
            .pictures()
            .iter()
            .find(|p| p.pic_type() == PictureType::CoverFront)
            .or_else(|| tag.pictures().first())?;
        let data = pic.data();
        (!data.is_empty()).then(|| data.to_vec())
    }

    // O(1) ram lookup with lazy stat() only on a hit; respects external user edits and marks 0-byte files broken
    pub fn lookup_for_playback(&self, song_id: &str) -> LookupResult {
        let (entry, path) = {
            let Ok(s) = self.state.read() else {
                return LookupResult::NotFound;
            };
            let Some(entry) = s.entries.get(song_id) else {
                return LookupResult::NotFound;
            };
            if entry.status == OfflineStatus::Broken {
                return LookupResult::Broken { title: entry.song.title.clone() };
            }
            let path = resolve_path(&s.downloads_dir, &entry.file_path);
            (entry.clone(), path)
        };

        let Some((bytes, modified_ms, inode)) = file_meta(&path) else {
            if let Ok(mut s) = self.state.write() {
                if let Some(e) = s.entries.get_mut(song_id) {
                    e.status = OfflineStatus::Missing;
                }
            }
            return LookupResult::Missing;
        };

        if bytes == 0 {
            self.mark_broken(song_id);
            return LookupResult::Broken { title: entry.song.title };
        }

        if bytes != entry.bytes || modified_ms != entry.modified_ms {
            let fp = file_fingerprint(&path);
            let dur = lofty::read_from_path(&path).ok().map(|t| t.properties().duration().as_secs_f64()).filter(|d| *d > 0.0);
            if let Ok(mut s) = self.state.write() {
                if let Some(e) = s.entries.get_mut(song_id) {
                    e.bytes = bytes;
                    e.modified_ms = modified_ms;
                    e.inode = inode;
                    if let Some(fp) = fp {
                        e.fingerprint = Some(fp);
                    }
                    if let Some(d) = dur {
                        e.duration_secs = Some(d);
                    }
                    e.status = OfflineStatus::Ready;
                    let updated = e.clone();
                    let _ = save_index_atomic(&self.index_path, &s.entries);
                    return LookupResult::Ready { entry: updated, path };
                }
            }
        }

        LookupResult::Ready { entry, path }
    }

    pub fn mark_broken(&self, song_id: &str) {
        if let Ok(mut s) = self.state.write() {
            if let Some(e) = s.entries.get_mut(song_id) {
                if e.status != OfflineStatus::Broken {
                    e.status = OfflineStatus::Broken;
                    let _ = save_index_atomic(&self.index_path, &s.entries);
                }
            }
        }
    }

    pub fn upsert(&self, mut entry: OfflineEntry, abs_path: &Path) -> Result<(), String> {
        let mut s = self.state.write().map_err(|_| "Offline store lock poisoned.".to_string())?;
        entry.file_path = store_path(&s.downloads_dir, abs_path);
        let id = entry.song.id.clone();
        s.thumb_index.insert(format!("ytimg:{id}"), id.clone());
        if !entry.song.thumbnail.is_empty() {
            s.thumb_index.insert(canonical_thumb_key(&entry.song.thumbnail), id.clone());
        }
        s.entries.insert(id, entry);
        save_index_atomic(&self.index_path, &s.entries)
    }

    pub fn remove(&self, song_id: &str, delete_file: bool) -> Option<OfflineEntry> {
        let (removed, abs_path) = {
            let mut s = self.state.write().ok()?;
            let entry = s.entries.remove(song_id)?;
            s.thumb_index.retain(|_, v| v != song_id);
            let abs = resolve_path(&s.downloads_dir, &entry.file_path);
            let _ = save_index_atomic(&self.index_path, &s.entries);
            (entry, abs)
        };
        if delete_file {
            let _ = fs::remove_file(&abs_path);
        }
        if let Some(cover) = &removed.cover_file {
            let _ = fs::remove_file(cover);
        }
        Some(removed)
    }

    // batch removes entries, audio files, and unreferenced covers while saving OfflineIndex.json once; never touches offline/lyrics/
    pub fn remove_many(&self, song_ids: &[String], delete_files: bool) -> (usize, u64) {
        if song_ids.is_empty() {
            return (0, 0);
        }
        let (removed, remaining_covers, dir) = {
            let Ok(mut s) = self.state.write() else {
                return (0, 0);
            };
            let mut removed = Vec::new();
            for id in song_ids {
                if let Some(entry) = s.entries.remove(id) {
                    removed.push(entry);
                }
            }
            if removed.is_empty() {
                return (0, 0);
            }
            let gone: HashSet<&str> = removed.iter().map(|e| e.song.id.as_str()).collect();
            s.thumb_index.retain(|_, v| !gone.contains(v.as_str()));
            let remaining_covers: HashSet<String> = s.entries.values().filter_map(|e| e.cover_file.clone()).collect();
            let dir = s.downloads_dir.clone();
            let _ = save_index_atomic(&self.index_path, &s.entries);
            (removed, remaining_covers, dir)
        };
        let count = removed.len();
        let mut freed = 0u64;
        for entry in removed {
            if delete_files {
                let p = resolve_path(&dir, &entry.file_path);
                if let Ok(m) = fs::metadata(&p) {
                    freed = freed.saturating_add(m.len());
                }
                let _ = fs::remove_file(&p);
            }
            if let Some(cover) = entry.cover_file {
                if !remaining_covers.contains(&cover) {
                    let _ = fs::remove_file(cover);
                }
            }
        }
        (count, freed)
    }

    pub fn clear_smart(&self) -> (usize, u64) {
        let smart_ids: Vec<String> = {
            let Ok(s) = self.state.read() else {
                return (0, 0);
            };
            s.entries
                .values()
                .filter(|e| e.origin == DownloadOrigin::Smart)
                .map(|e| e.song.id.clone())
                .collect()
        };
        let res = self.remove_many(&smart_ids, true);
        let _ = cleanup_orphan_parts(&self.smart_dir);
        res
    }

    pub fn split_storage_stats(&self) -> (usize, u64, usize, u64) {
        let Ok(s) = self.state.read() else {
            return (0, 0, 0, 0);
        };
        let (mut m_count, mut m_bytes, mut s_count, mut s_bytes) = (0usize, 0u64, 0usize, 0u64);
        for entry in s.entries.values() {
            match entry.origin {
                DownloadOrigin::Manual => {
                    m_count += 1;
                    m_bytes = m_bytes.saturating_add(entry.bytes);
                }
                DownloadOrigin::Smart => {
                    s_count += 1;
                    s_bytes = s_bytes.saturating_add(entry.bytes);
                }
            }
        }
        (m_count, m_bytes, s_count, s_bytes)
    }

    pub fn clear_all(&self, delete_files: bool) -> (usize, u64) {
        let (entries, dir) = {
            let Ok(mut s) = self.state.write() else {
                return (0, 0);
            };
            let taken: Vec<OfflineEntry> = s.entries.drain().map(|(_, e)| e).collect();
            s.thumb_index.clear();
            let dir = s.downloads_dir.clone();
            let _ = save_index_atomic(&self.index_path, &s.entries);
            (taken, dir)
        };
        let count = entries.len();
        let mut freed = 0u64;
        for entry in entries {
            if delete_files {
                let p = resolve_path(&dir, &entry.file_path);
                if let Ok(m) = fs::metadata(&p) {
                    freed = freed.saturating_add(m.len());
                }
                let _ = fs::remove_file(&p);
            }
            if let Some(cover) = entry.cover_file {
                let _ = fs::remove_file(cover);
            }
        }
        let _ = cleanup_orphan_parts(&dir);
        (count, freed)
    }

    // 3-layer self-heal: (1) (dev, inode), (2) lofty natki:id tag, (3) 64 KiB head/tail sha-256 fingerprint
    // unmatched missing entries are removed to honor user deletions without silently re-downloading
    pub fn reconcile(&self) -> ReconcileReport {
        let (dir, mut entries) = {
            let Ok(s) = self.state.read() else {
                return ReconcileReport::default();
            };
            (s.downloads_dir.clone(), s.entries.clone())
        };
        let _ = cleanup_orphan_parts(&dir);
        let _ = cleanup_orphan_parts(&self.smart_dir);
        let mut report = ReconcileReport::default();
        if entries.is_empty() {
            return report;
        }

        let mut claimed: HashSet<PathBuf> = HashSet::new();
        let mut missing_ids: Vec<String> = Vec::new();
        for (id, entry) in entries.iter_mut() {
            let abs = resolve_path(&dir, &entry.file_path);
            if let Some((bytes, modified_ms, inode)) = file_meta(&abs) {
                claimed.insert(abs.clone());
                if bytes == 0 {
                    if entry.status != OfflineStatus::Broken {
                        entry.status = OfflineStatus::Broken;
                        report.broken += 1;
                    }
                    continue;
                }
                if entry.status == OfflineStatus::Missing {
                    entry.status = OfflineStatus::Ready;
                    report.healed += 1;
                } else if entry.status == OfflineStatus::Broken && bytes > 0 {
                    entry.status = OfflineStatus::Ready;
                    report.healed += 1;
                }
                if bytes != entry.bytes || modified_ms != entry.modified_ms || inode != entry.inode {
                    entry.bytes = bytes;
                    entry.modified_ms = modified_ms;
                    entry.inode = inode;
                    entry.fingerprint = file_fingerprint(&abs);
                    if let Some(d) = lofty::read_from_path(&abs).ok().map(|t| t.properties().duration().as_secs_f64()).filter(|d| *d > 0.0) {
                        entry.duration_secs = Some(d);
                    }
                    report.updated += 1;
                }
            } else {
                missing_ids.push(id.clone());
            }
        }

        if !missing_ids.is_empty() {
            let mut walked = Vec::new();
            walk_audio(&dir, &mut walked, 0);
            let candidates: Vec<(PathBuf, u64, i64, Option<(u64, u64)>)> = walked
                .into_iter()
                .filter(|p| !claimed.contains(p))
                .filter_map(|p| {
                    let (bytes, modified_ms, inode) = file_meta(&p)?;
                    if bytes == 0 {
                        return None;
                    }
                    Some((p, bytes, modified_ms, inode))
                })
                .collect();

            let mut by_inode: HashMap<(u64, u64), usize> = HashMap::new();
            for (idx, (_, _, _, ino)) in candidates.iter().enumerate() {
                if let Some(k) = *ino {
                    by_inode.insert(k, idx);
                }
            }
            let mut used: HashSet<usize> = HashSet::new();
            let mut tag_cache: Option<HashMap<String, usize>> = None;
            let mut fp_cache: Option<HashMap<String, usize>> = None;

            for id in missing_ids {
                let Some(entry) = entries.get(&id).cloned() else { continue };
                if entry.origin == DownloadOrigin::Smart {
                    if let Some(old) = entries.remove(&id) {
                        if let Some(cover) = old.cover_file {
                            let _ = fs::remove_file(cover);
                        }
                    }
                    report.removed += 1;
                    continue;
                }
                let mut found: Option<usize> = None;

                // layer 1: exact same (dev, inode) (rename/move on same filesystem)
                if let Some(ino) = entry.inode {
                    if let Some(&idx) = by_inode.get(&ino) {
                        if !used.contains(&idx) {
                            found = Some(idx);
                        }
                    }
                }
                // layer 2: embedded lofty natki:id tag
                if found.is_none() {
                    let map = tag_cache.get_or_insert_with(|| {
                        let mut m = HashMap::new();
                        for (idx, (p, _, _, _)) in candidates.iter().enumerate() {
                            if used.contains(&idx) {
                                continue;
                            }
                            if let Some(vid) = read_embedded_video_id(p) {
                                m.entry(vid).or_insert(idx);
                            }
                        }
                        m
                    });
                    if let Some(&idx) = map.get(&id) {
                        if !used.contains(&idx) {
                            found = Some(idx);
                        }
                    }
                }
                // layer 3: lightweight head/tail sha-256 fingerprint
                if found.is_none() {
                    if let Some(want_fp) = &entry.fingerprint {
                        let map = fp_cache.get_or_insert_with(|| {
                            let mut m = HashMap::new();
                            for (idx, (p, _, _, _)) in candidates.iter().enumerate() {
                                if used.contains(&idx) {
                                    continue;
                                }
                                if let Some(fp) = file_fingerprint(p) {
                                    m.entry(fp).or_insert(idx);
                                }
                            }
                            m
                        });
                        if let Some(&idx) = map.get(want_fp) {
                            if !used.contains(&idx) {
                                found = Some(idx);
                            }
                        }
                    }
                }

                if let Some(idx) = found {
                    used.insert(idx);
                    let (new_path, bytes, modified_ms, inode) = &candidates[idx];
                    if let Some(e) = entries.get_mut(&id) {
                        e.file_path = store_path(&dir, new_path);
                        e.bytes = *bytes;
                        e.modified_ms = *modified_ms;
                        e.inode = *inode;
                        e.status = OfflineStatus::Ready;
                        if e.fingerprint.is_none() {
                            e.fingerprint = file_fingerprint(new_path);
                        }
                    }
                    report.healed += 1;
                } else {
                    if let Some(old) = entries.remove(&id) {
                        if let Some(cover) = old.cover_file {
                            let _ = fs::remove_file(cover);
                        }
                    }
                    report.removed += 1;
                }
            }
        }

        if report.changed() {
            if let Ok(mut s) = self.state.write() {
                s.thumb_index = build_thumb_index(&entries);
                s.entries = entries;
                let _ = save_index_atomic(&self.index_path, &s.entries);
            }
        }
        report
    }

    pub fn snapshot(&self) -> OfflineSnapshot {
        let Ok(s) = self.state.read() else {
            return OfflineSnapshot::default();
        };
        let mut entries: Vec<OfflineEntry> = s.entries.values().cloned().collect();
        entries.sort_by(|a, b| b.downloaded_at.cmp(&a.downloaded_at));
        let ready_count = entries.iter().filter(|e| e.status == OfflineStatus::Ready).count();
        let broken_count = entries.iter().filter(|e| e.status == OfflineStatus::Broken).count();
        let total_bytes = entries.iter().map(|e| e.bytes).sum();
        OfflineSnapshot {
            downloads_dir: s.downloads_dir.to_string_lossy().into_owned(),
            entries,
            ready_count,
            broken_count,
            total_bytes,
        }
    }

    pub fn storage_stats(&self) -> (usize, u64) {
        let Ok(s) = self.state.read() else {
            return (0, 0);
        };
        let count = s.entries.len();
        let bytes = s.entries.values().map(|e| e.bytes).sum();
        (count, bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::youtube::models::ArtistRef;

    fn sample_song(id: &str, artist: &str, title: &str) -> SongItem {
        SongItem {
            id: id.to_string(),
            title: title.to_string(),
            artists: vec![ArtistRef { name: artist.to_string(), id: None }],
            album: None,
            duration: Some(180),
            thumbnail: String::new(),
            explicit: false,
            music_video_type: None,
            source: None,
        }
    }

    fn temp_root(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("natki-offline-test-{tag}-{}", now_ms()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn safe_id_and_allocate_target_dedup() {
        assert_eq!(safe_id("a/b:c_1-2!"), "abc_1-2");
        let root = temp_root("alloc");
        let dl = root.join("Downloads");
        let song = sample_song("vid1", "A / B", "Song: One?");
        let (p1, part1) = allocate_target(&dl, &song, "m4a").unwrap();
        assert_eq!(p1.file_name().unwrap().to_str().unwrap(), "A B - Song One.m4a");
        assert!(part1.file_name().unwrap().to_str().unwrap().ends_with(".m4a.part"));
        fs::write(&p1, b"abc").unwrap();
        let (p2, _) = allocate_target(&dl, &song, "m4a").unwrap();
        assert_eq!(p2.file_name().unwrap().to_str().unwrap(), "A B - Song One (2).m4a");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn atomic_save_load_relative_paths_and_cleanup() {
        let root = temp_root("save");
        let data = root.join("data");
        let dl = root.join("Downloads");
        fs::create_dir_all(&dl).unwrap();
        let file = dl.join("Artist - Track.m4a");
        fs::write(&file, b"hello-audio-data").unwrap();
        fs::write(dl.join("leftover.m4a.part"), b"tmp").unwrap();
        fs::write(dl.join("leftover.tagged.m4a"), b"tmp").unwrap();
        let (bytes, modified_ms, inode) = file_meta(&file).unwrap();
        let fp = file_fingerprint(&file);
        let store = OfflineStore::open(&data, dl.clone());
        store
            .upsert(
                OfflineEntry {
                    song: sample_song("v1", "Artist", "Track"),
                    file_path: String::new(),
                    cover_file: None,
                    mime: "audio/mp4".into(),
                    codec: "AAC".into(),
                    bytes,
                    modified_ms,
                    duration_secs: Some(180.0),
                    loudness_db: None,
                    inode,
                    fingerprint: fp,
                    tag_embedded: false,
                    status: OfflineStatus::Ready,
                    high_quality: true,
                    downloaded_at: 100,
                    origin: DownloadOrigin::Manual,
                    smart_added_at: None,
                    last_played_at: None,
                },
                &file,
            )
            .unwrap();
        let reopened = OfflineStore::open(&data, dl.clone());
        let snap = reopened.snapshot();
        assert_eq!(snap.entries.len(), 1);
        assert_eq!(snap.entries[0].file_path, "Artist - Track.m4a");
        assert_eq!(cleanup_orphan_parts(&dl), 2);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn self_heal_rename_by_inode_and_fingerprint() {
        let root = temp_root("heal");
        let data = root.join("data");
        let dl = root.join("Downloads");
        let sub = dl.join("Sub");
        fs::create_dir_all(&sub).unwrap();
        let f1 = dl.join("Old1.m4a");
        let f2 = dl.join("Old2.m4a");
        let payload1 = vec![1u8; 4096];
        let payload2 = vec![2u8; 8192];
        fs::write(&f1, &payload1).unwrap();
        fs::write(&f2, &payload2).unwrap();
        let (b1, m1, i1) = file_meta(&f1).unwrap();
        let (b2, m2, _) = file_meta(&f2).unwrap();
        let fp1 = file_fingerprint(&f1);
        let fp2 = file_fingerprint(&f2);
        let store = OfflineStore::open(&data, dl.clone());
        store
            .upsert(
                OfflineEntry {
                    song: sample_song("inode_id", "A", "One"),
                    file_path: String::new(),
                    cover_file: None,
                    mime: "audio/mp4".into(),
                    codec: "AAC".into(),
                    bytes: b1,
                    modified_ms: m1,
                    duration_secs: None,
                    loudness_db: None,
                    inode: i1,
                    fingerprint: fp1,
                    tag_embedded: false,
                    status: OfflineStatus::Ready,
                    high_quality: true,
                    downloaded_at: 1,
                    origin: DownloadOrigin::Manual,
                    smart_added_at: None,
                    last_played_at: None,
                },
                &f1,
            )
            .unwrap();
        store
            .upsert(
                OfflineEntry {
                    song: sample_song("fp_id", "B", "Two"),
                    file_path: String::new(),
                    cover_file: None,
                    mime: "audio/mp4".into(),
                    codec: "AAC".into(),
                    bytes: b2,
                    modified_ms: m2,
                    duration_secs: None,
                    loudness_db: None,
                    inode: Some((999999, 999999)),
                    fingerprint: fp2,
                    tag_embedded: false,
                    status: OfflineStatus::Ready,
                    high_quality: true,
                    downloaded_at: 2,
                    origin: DownloadOrigin::Manual,
                    smart_added_at: None,
                    last_played_at: None,
                },
                &f2,
            )
            .unwrap();
        let moved1 = sub.join("Renamed1.m4a");
        let moved2 = sub.join("Copied2.m4a");
        fs::rename(&f1, &moved1).unwrap();
        fs::rename(&f2, &moved2).unwrap();
        let rep = store.reconcile();
        assert_eq!(rep.healed, 2);
        assert_eq!(rep.removed, 0);
        match store.lookup_for_playback("inode_id") {
            LookupResult::Ready { path, .. } => assert_eq!(path, moved1),
            _ => panic!("expected healed inode_id"),
        }
        match store.lookup_for_playback("fp_id") {
            LookupResult::Ready { path, .. } => assert_eq!(path, moved2),
            _ => panic!("expected healed fp_id"),
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn external_edit_zero_byte_and_deletion() {
        let root = temp_root("lifecycle");
        let data = root.join("data");
        let dl = root.join("Downloads");
        fs::create_dir_all(&dl).unwrap();
        let f_edit = dl.join("Edit.m4a");
        let f_zero = dl.join("Zero.m4a");
        let f_del = dl.join("Del.m4a");
        fs::write(&f_edit, b"original-bytes").unwrap();
        fs::write(&f_zero, b"some-bytes").unwrap();
        fs::write(&f_del, b"bye-bytes").unwrap();
        let store = OfflineStore::open(&data, dl.clone());
        for (id, f) in [("edit", &f_edit), ("zero", &f_zero), ("del", &f_del)] {
            let (bytes, modified_ms, inode) = file_meta(f).unwrap();
            let fp = file_fingerprint(f);
            store
                .upsert(
                    OfflineEntry {
                        song: sample_song(id, "Art", id),
                        file_path: String::new(),
                        cover_file: None,
                        mime: "audio/mp4".into(),
                        codec: "AAC".into(),
                        bytes,
                        modified_ms,
                        duration_secs: None,
                        loudness_db: None,
                        inode,
                        fingerprint: fp,
                        tag_embedded: false,
                        status: OfflineStatus::Ready,
                        high_quality: true,
                        downloaded_at: 10,
                        origin: DownloadOrigin::Manual,
                        smart_added_at: None,
                        last_played_at: None,
                    },
                    f,
                )
                .unwrap();
        }
        fs::write(&f_edit, b"edited-longer-bytes-by-user").unwrap();
        match store.lookup_for_playback("edit") {
            LookupResult::Ready { entry, .. } => assert_eq!(entry.bytes, b"edited-longer-bytes-by-user".len() as u64),
            _ => panic!("expected updated ready entry"),
        }
        fs::write(&f_zero, b"").unwrap();
        assert!(matches!(store.lookup_for_playback("zero"), LookupResult::Broken { .. }));
        fs::remove_file(&f_del).unwrap();
        assert!(matches!(store.lookup_for_playback("del"), LookupResult::Missing));
        let rep = store.reconcile();
        assert_eq!(rep.removed, 1);
        assert!(matches!(store.lookup_for_playback("del"), LookupResult::NotFound));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn canonical_thumb_key_normalizes_google_and_ytimg_variants() {
        assert_eq!(
            canonical_thumb_key("https://lh3.googleusercontent.com/abc123=w60-h60-l90-rj"),
            canonical_thumb_key("https://lh3.googleusercontent.com/abc123=w544-h544-l90-rj?foo=1")
        );
        assert_eq!(
            canonical_thumb_key("https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg?sqp=abc"),
            "ytimg:dQw4w9WgXcQ"
        );
        assert_eq!(
            canonical_thumb_key("https://i.ytimg.com/vi/dQw4w9WgXcQ/maxresdefault.jpg"),
            "ytimg:dQw4w9WgXcQ"
        );
    }

    #[test]
    fn cover_bytes_for_url_reads_cached_cover_across_size_variants() {
        let root = temp_root("cover-cache");
        let data = root.join("data");
        let dl = root.join("Downloads");
        fs::create_dir_all(&dl).unwrap();
        let file = dl.join("Track.m4a");
        fs::write(&file, b"audio-payload").unwrap();
        let store = OfflineStore::open(&data, dl.clone());
        let cover_path = store.cover_path_for("vid42");
        fs::create_dir_all(cover_path.parent().unwrap()).unwrap();
        fs::write(&cover_path, b"fake-jpeg-bytes").unwrap();
        let mut song = sample_song("vid42", "Art", "Track");
        song.thumbnail = "https://lh3.googleusercontent.com/xyz987=w60-h60-l90-rj".into();
        let (bytes, modified_ms, inode) = file_meta(&file).unwrap();
        store
            .upsert(
                OfflineEntry {
                    song,
                    file_path: String::new(),
                    cover_file: Some(cover_path.to_string_lossy().into_owned()),
                    mime: "audio/mp4".into(),
                    codec: "AAC".into(),
                    bytes,
                    modified_ms,
                    duration_secs: None,
                    loudness_db: None,
                    inode,
                    fingerprint: None,
                    tag_embedded: false,
                    status: OfflineStatus::Ready,
                    high_quality: true,
                    downloaded_at: 1,
                    origin: DownloadOrigin::Manual,
                    smart_added_at: None,
                    last_played_at: None,
                },
                &file,
            )
            .unwrap();
        let resized = "https://lh3.googleusercontent.com/xyz987=w320-h320-l90-rj";
        let yt = "https://i.ytimg.com/vi/vid42/maxresdefault.jpg";
        assert!(store.has_cover_url(resized));
        assert!(store.has_cover_url(yt));
        assert!(!store.has_cover_url("https://lh3.googleusercontent.com/other=w320-h320"));
        assert_eq!(store.cover_bytes_for_url(resized).as_deref(), Some(&b"fake-jpeg-bytes"[..]));
        assert_eq!(store.cover_bytes_for_url(yt).as_deref(), Some(&b"fake-jpeg-bytes"[..]));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn saves_loads_and_removes_imported_lyrics() {
        let root = std::env::temp_dir().join(format!(
            "natki-offline-lyrics-{}",
            SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()
        ));
        let raw = "\u{feff}[00:01.00]Hello\n[00:04.00]World\n";
        let path = save_lyrics(&root, "gz_s6Wmuzl0", raw).unwrap();
        assert!(path.is_file());
        assert_eq!(
            load_lyrics(&root, "gz_s6Wmuzl0").as_deref(),
            Some("[00:01.00]Hello\n[00:04.00]World\n")
        );
        assert!(save_lyrics(&root, "empty", "   \n").is_err());
        assert!(save_lyrics(&root, "huge", &"a".repeat(MAX_LYRICS_BYTES + 1)).is_err());
        assert!(remove_lyrics(&root, "gz_s6Wmuzl0"));
        assert!(!remove_lyrics(&root, "gz_s6Wmuzl0"));
        assert_eq!(load_lyrics(&root, "gz_s6Wmuzl0"), None);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn validates_lyrics_urls_imports_raw_and_merges_newer() {
        assert!(validate_lyrics_url("").is_err());
        assert!(validate_lyrics_url("ftp://example.com/a.lrc").is_err());
        assert!(validate_lyrics_url("file:///etc/passwd").is_err());
        assert!(validate_lyrics_url("https://example.com/song.lrc").is_ok());
        assert!(validate_lyrics_url("  http://example.com/song.txt  ").is_ok());

        let root = std::env::temp_dir().join(format!(
            "natki-offline-lyrics-sync-{}",
            SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()
        ));
        let parsed = import_lyrics_raw(&root, "abc_1", "[00:01.00]First\n").unwrap();
        assert!(parsed.is_imported());
        assert_eq!(list_lyrics(&root).len(), 1);
        let all = load_all_lyrics(&root);
        assert_eq!(all.get("abc_1").map(|(s, _)| s.as_str()), Some("[00:01.00]First\n"));

        let local_ms = lyrics_mtime_ms(&root, "abc_1").unwrap();
        // equal or older within 1s must not overwrite
        assert_eq!(save_lyrics_if_newer(&root, "abc_1", "[00:01.00]Older\n", local_ms + 500).unwrap(), false);
        assert_eq!(load_lyrics(&root, "abc_1").as_deref(), Some("[00:01.00]First\n"));
        // invalid/empty rejected
        assert!(save_lyrics_if_newer(&root, "abc_1", "   \n", local_ms + 10_000).is_err());
        // strictly newer (> 1s) overwrites
        assert_eq!(save_lyrics_if_newer(&root, "abc_1", "[00:01.00]Newer\n", local_ms + 5_000).unwrap(), true);
        assert_eq!(load_lyrics(&root, "abc_1").as_deref(), Some("[00:01.00]Newer\n"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn import_lyrics_raw_accepts_plain_copied_vietnamese_lyrics() {
        let root = temp_root("plain-copied-lyrics");
        let raw = "Winnodamidside boy\nOh-oh\nUh-uh (Hustlang)\n\nEm nói em sẽ làm đau anh\nVết thương đó chưa mau lành\n";
        let parsed = import_lyrics_raw(&root, "vn_song_1", raw).expect("plain text lyrics should import");
        assert!(parsed.is_imported());
        assert!(!parsed.is_synced);
        assert_eq!(parsed.sync, crate::lyrics::models::LyricsSync::Plain);
        assert!(parsed.lines.iter().any(|l| l.text == "Winnodamidside boy"));
        assert!(parsed.lines.iter().any(|l| l.text == "Uh-uh (Hustlang)"));
        assert!(parsed.lines.iter().any(|l| l.text == "Em nói em sẽ làm đau anh"));
        assert_eq!(load_lyrics(&root, "vn_song_1").as_deref(), Some(raw));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn reads_natki_id_prefix_only() {
        assert_eq!(strip_embedded_id_prefix("natki:id=abc123"), Some("abc123"));
        assert_eq!(strip_embedded_id_prefix("  natki:id=xyz_99  "), Some("xyz_99"));
        assert_eq!(strip_embedded_id_prefix("natki:id=   "), None);
        assert_eq!(strip_embedded_id_prefix("other:id=abc"), None);
    }

    #[test]
    fn offline_store_separates_smart_promotes_to_manual_and_preserves_imported_lyrics() {
        let root = temp_root("smart-store");
        let data = root.join("data");
        let dl = root.join("Downloads");
        fs::create_dir_all(&dl).unwrap();
        let store = OfflineStore::open(&data, dl.clone());
        let (smart_path, _) = allocate_smart_target(&store.smart_dir(), "s1", "m4a").unwrap();
        fs::write(&smart_path, b"smart-audio").unwrap();
        let (sb, sm, si) = file_meta(&smart_path).unwrap();
        store
            .upsert(
                OfflineEntry {
                    song: sample_song("s1", "Art", "Smart Track"),
                    file_path: String::new(),
                    cover_file: None,
                    mime: "audio/mp4".into(),
                    codec: "AAC".into(),
                    bytes: sb,
                    modified_ms: sm,
                    duration_secs: Some(120.0),
                    loudness_db: None,
                    inode: si,
                    fingerprint: None,
                    tag_embedded: false,
                    status: OfflineStatus::Ready,
                    high_quality: false,
                    downloaded_at: 10,
                    origin: DownloadOrigin::Smart,
                    smart_added_at: Some(10),
                    last_played_at: None,
                },
                &smart_path,
            )
            .unwrap();
        let lyrics_file = save_lyrics(&data, "s1", "[00:01.00]Keep me\n").unwrap();
        assert!(store.is_smart("s1"));
        assert_eq!(store.split_storage_stats(), (0, 0, 1, sb));

        // touch_played updates in RAM
        store.touch_played("s1", 99);
        assert_eq!(store.entry("s1").unwrap().last_played_at, Some(99));

        // clear_smart deletes audio but preserves imported .lrc
        let (removed, freed) = store.clear_smart();
        assert_eq!((removed, freed), (1, sb));
        assert!(!smart_path.exists());
        assert!(lyrics_file.exists());

        // promote_to_manual switches origin & clears smart_added_at
        let (sp2, _) = allocate_smart_target(&store.smart_dir(), "s2", "m4a").unwrap();
        fs::write(&sp2, b"smart-audio-2").unwrap();
        let (sb2, sm2, si2) = file_meta(&sp2).unwrap();
        store
            .upsert(
                OfflineEntry {
                    song: sample_song("s2", "Art", "Keep Me"),
                    file_path: String::new(),
                    cover_file: None,
                    mime: "audio/mp4".into(),
                    codec: "AAC".into(),
                    bytes: sb2,
                    modified_ms: sm2,
                    duration_secs: Some(120.0),
                    loudness_db: None,
                    inode: si2,
                    fingerprint: None,
                    tag_embedded: false,
                    status: OfflineStatus::Ready,
                    high_quality: false,
                    downloaded_at: 20,
                    origin: DownloadOrigin::Smart,
                    smart_added_at: Some(20),
                    last_played_at: None,
                },
                &sp2,
            )
            .unwrap();
        let dst = dl.join("Art - Keep Me.m4a");
        fs::rename(&sp2, &dst).unwrap();
        assert!(store.promote_to_manual("s2", &dst, true).unwrap());
        assert!(!store.is_smart("s2"));
        assert_eq!(store.split_storage_stats(), (1, sb2, 0, 0));
        assert!(store.entry("s2").unwrap().smart_added_at.is_none());
        let _ = fs::remove_dir_all(&root);
    }
}
