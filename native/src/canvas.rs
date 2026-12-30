// animated covers and artist banners ported from the phone, using apple music, tidal, boidu and koiiverse

use crate::backend::Wake;
use crate::gfx::{Gpu, ImageId, Renderer};
use crate::video::{self, FrameSlot, PureH264Loop, YuvScaler};
use natki_core::youtube::models::SongItem;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use unicode_normalization::UnicodeNormalization;

pub const FRAME_SIZE_HQ: u32 = 768;
pub const FRAME_SIZE_LQ: u32 = 512;
pub const BANNER_HQ: (u32, u32) = (1280, 720);
pub const BANNER_LQ: (u32, u32) = (854, 480);

const BROWSER_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124 Safari/537.36";

const TIDAL_INSTANCES: &[&str] = &[
    "https://eu-central.monochrome.tf/",
    "https://us-west.monochrome.tf/",
    "https://arran.monochrome.tf/",
    "https://api.monochrome.tf/",
];

const BOIDU_ALBUM_CANVAS: &str = "https://artwork.boidu.dev/";
const KOIIVERSE_ARTIST_VIDEO: &str = "https://artwork-archivetune.koiiverse.cloud/";

// further than this from the song's length, a search result is another recording and skipped
const DURATION_TOLERANCE_SECS: f64 = 4.0;

// lookup cache lifetimes and size cap so long sessions never accumulate stale entries
const HIT_TTL: Duration = Duration::from_secs(24 * 3600);
const MISS_TTL: Duration = Duration::from_secs(10 * 60);
const MAX_CACHE_ENTRIES: usize = 256;

static URL_CACHE: OnceLock<Mutex<HashMap<String, (Option<String>, Instant)>>> = OnceLock::new();
static ARTIST_CACHE: OnceLock<Mutex<HashMap<String, (Option<ArtistEditorial>, Instant)>>> = OnceLock::new();

// an artist's editorial art, motion banner, name logo, bio and latest release from apple music
#[derive(Clone, Debug, Default)]
pub struct ArtistEditorial {
    pub video: Option<String>,
    pub video_square: Option<String>,
    // the still frame of the wide loop (or square loop), shown before the video starts so nothing pops
    pub preview_frame: Option<String>,
    // an mzstatic template with a {w}x{h} slot, sized by apple_art
    pub banner: Option<String>,
    // the artist's white transparent name logo and its width over height ratio
    pub logo: Option<String>,
    pub logo_aspect: Option<f32>,
    pub bio: Option<String>,
    pub latest: Option<AppleRelease>,
}

impl ArtistEditorial {
    // prefers the 16 by 9 wide loop on desktop and falls back to the square one when missing
    pub fn preferred_video(&self) -> Option<&str> {
        self.video.as_deref().or(self.video_square.as_deref())
    }
}

#[derive(Clone, Debug)]
pub struct AppleRelease {
    pub name: String,
    pub date: Option<String>,
    pub artwork: Option<String>,
    pub single: bool,
}

// a sized jpg link from apple's artwork template
pub fn apple_art(template: &str, w: u32, h: u32) -> String {
    apple_art_format(template, w, h, "jpg")
}

// a sized link from apple's artwork template, png or webp keeps transparency for artist logos
pub fn apple_art_format(template: &str, w: u32, h: u32, format: &str) -> String {
    let crop = if format == "jpg" { "cc" } else { "bb" };
    let filled = template
        .replace("{w}", &w.to_string())
        .replace("{h}", &h.to_string())
        .replace("{f}", format)
        .replace("{c}", crop);
    for ext in [".jpg", ".jpeg", ".png", ".webp"] {
        if let Some(stem) = filled.strip_suffix(ext) {
            return format!("{stem}.{format}");
        }
    }
    filled
}

// looks up an artist's moving banner, preview still, name logo, bio and latest release from apple music
pub async fn lookup_artist_editorial(http: &reqwest::Client, name: &str) -> Option<ArtistEditorial> {
    let wanted = fold(name);
    if wanted.chars().count() < 2 {
        return None;
    }
    let cache_key = format!("artist|{wanted}");
    if let Some(cached) = cache_get(&ARTIST_CACHE, &cache_key) {
        return cached;
    }
    let found = fetch_artist_editorial(http, name, &wanted).await;
    cache_put(&ARTIST_CACHE, cache_key, found.clone());
    found
}

async fn fetch_artist_editorial(http: &reqwest::Client, name: &str, wanted: &str) -> Option<ArtistEditorial> {
    let found = apple_get(http, "https://amp-api.music.apple.com/v1/catalog/us/search", &[("term", name), ("types", "artists"), ("limit", "5")]).await?;
    let mut scored: Vec<(i32, String)> = found
        .pointer("/results/artists/data")?
        .as_array()?
        .iter()
        .filter_map(|item| {
            let got = fold(item.pointer("/attributes/name")?.as_str()?);
            let score = if got == wanted {
                10
            } else if got.contains(wanted) || wanted.contains(&got) {
                5
            } else {
                return None;
            };
            Some((score, item.get("id")?.as_str()?.to_string()))
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0));
    for (score, id) in scored {
        if score < 5 {
            continue;
        }
        let url = format!("https://amp-api.music.apple.com/v1/catalog/us/artists/{id}");
        let Some(root) = apple_get(http, &url, &[("extend", "editorialVideo,editorialArtwork,artistBio"), ("views", "latest-release")]).await else {
            continue;
        };
        let Some(artist) = root.pointer("/data/0") else { continue };
        let Some(attrs) = artist.get("attributes") else { continue };
        let video = attrs.get("editorialVideo");
        let art = attrs.get("editorialArtwork");

        let motion_obj = |keys: &[&str]| keys.iter().find_map(|k| video?.get(*k).filter(|v| v.get("video").and_then(Value::as_str).is_some_and(|s| !s.is_empty())));
        let wide_obj = motion_obj(&["motionArtistWide16x9", "motionArtistFullscreen16x9", "motionDetailRaw"]);
        let square_obj = motion_obj(&["motionArtistSquare1x1", "motionDetailSquare", "motionSquareVideo1x1"]);

        let wide_url = wide_obj
            .and_then(|o| o.get("video"))
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| extract_any_video(video))
            .or_else(|| extract_any_video(art));
        let square_url = square_obj.and_then(|o| o.get("video")).and_then(Value::as_str).map(str::to_string);

        // desktop hero is wide, so prefer the wide loop's preview frame first and fall back to the square one
        let preview_frame = wide_obj
            .or(square_obj)
            .and_then(|o| o.pointer("/previewFrame/url"))
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        let logo_obj = art.and_then(|a| {
            a.get("musicContentColorLogoTrimmed")
                .or_else(|| a.get("musicContentLogoTrimmed"))
                .or_else(|| {
                    a.as_object()?
                        .iter()
                        .find(|(k, v)| k.to_ascii_lowercase().contains("logotrimmed") && v.get("url").and_then(Value::as_str).is_some())
                        .map(|(_, v)| v)
                })
        });
        let logo = logo_obj.and_then(|l| l.get("url")).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string);
        let logo_aspect = logo_obj.and_then(|l| {
            let w = l.get("width").and_then(Value::as_f64)? as f32;
            let h = l.get("height").and_then(Value::as_f64)? as f32;
            (w > 0.0 && h > 0.0).then_some(w / h)
        });

        let banner = ["bannerUber", "storeFlowcase", "subscriptionHero", "originalFlowcaseBrick", "centeredFullscreenBackground"]
            .iter()
            .find_map(|k| art?.get(*k)?.get("url")?.as_str().filter(|s| !s.is_empty()).map(str::to_string));
        let bio = attrs.get("artistBio").and_then(Value::as_str).map(plain_text).filter(|b| !b.is_empty());
        let latest = artist.pointer("/views/latest-release/data/0/attributes").and_then(|r| {
            let name = r.get("name")?.as_str()?;
            let name = name.trim_end_matches(" - Single").trim_end_matches(" - EP").to_string();
            Some(AppleRelease {
                name,
                date: r.get("releaseDate").and_then(Value::as_str).map(str::to_string),
                artwork: r.pointer("/artwork/url").and_then(Value::as_str).map(str::to_string),
                single: r.get("isSingle").and_then(Value::as_bool).unwrap_or(false),
            })
        });
        let editorial = ArtistEditorial { video: wide_url, video_square: square_url, preview_frame, banner, logo, logo_aspect, bio, latest };
        if score == 10 || editorial.preferred_video().is_some() || editorial.logo.is_some() || editorial.preview_frame.is_some() || editorial.banner.is_some() {
            return Some(editorial);
        }
    }
    None
}

// when apple music has no artist motion video, check the artist's top songs like the phone does
pub async fn lookup_artist_fallback_video(http: &reqwest::Client, artist_name: &str, top_songs: &[SongItem]) -> Option<String> {
    let clean_artist = clean_artist_name(artist_name);
    if clean_artist.chars().count() < 2 {
        return None;
    }
    let cache_key = format!("artist_fb|{}", fold(&clean_artist));
    if let Some(cached) = cache_get(&URL_CACHE, &cache_key) {
        return cached;
    }
    let mut found = None;
    for song in top_songs.iter().take(3) {
        let clean_title = clean_song_title(&song.title);
        if clean_title.chars().count() < 2 {
            continue;
        }
        if let Some(url) = lookup_koiiverse(http, &clean_title, &clean_artist, song.album.as_ref().map(|a| a.name.as_str()), song.duration).await {
            found = Some(url);
            break;
        }
        let album = song.album.as_ref().map(|a| a.name.as_str());
        if let Some(url) = lookup_apple_song(http, &clean_title, &clean_artist, album, song.duration).await {
            found = Some(url);
            break;
        }
    }
    cache_put(&URL_CACHE, cache_key, found.clone());
    found
}

fn extract_any_video(editorial: Option<&Value>) -> Option<String> {
    let map = editorial?.as_object()?;
    for value in map.values() {
        for field in ["video", "videoUrl", "hlsUrl"] {
            if let Some(u) = value.get(field).and_then(Value::as_str).filter(|s| !s.is_empty()) {
                return Some(u.to_string());
            }
        }
    }
    None
}

// apple's bios are bits of html with line breaks, the odd tag and a few entities
fn plain_text(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    for c in html.replace("<br>", "\n").replace("<br/>", "\n").replace("<br />", "\n").chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out.replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .trim()
        .to_string()
}

// finds an animated cover url for an album via apple music and boidu
async fn lookup_album_canvas_url(http: &reqwest::Client, title: &str, artist: &str) -> Option<String> {
    let clean_title = clean_song_title(title);
    let clean_artist = clean_artist_name(artist);
    if clean_title.chars().count() < 2 {
        return None;
    }
    let cache_key = format!("album|{}|{}", fold(&clean_title), fold(&clean_artist));
    if let Some(cached) = cache_get(&URL_CACHE, &cache_key) {
        return cached;
    }
    let mut found = lookup_apple_album(http, &clean_title, &clean_artist).await;
    if found.is_none() && clean_artist.chars().count() >= 2 {
        found = lookup_boidu_album(http, &clean_title, &clean_artist).await;
    }
    cache_put(&URL_CACHE, cache_key, found.clone());
    found
}

// finds an animated cover url for a song via the phone's apple music and tidal providers
async fn lookup_canvas_url(http: &reqwest::Client, title: &str, artist: &str, album: Option<&str>, duration_sec: Option<i64>) -> Option<String> {
    let clean_title = clean_song_title(title);
    let clean_artist = clean_artist_name(artist);
    if clean_title.chars().count() < 2 || clean_artist.chars().count() < 2 {
        return None;
    }
    let cache_key = format!("song|{}|{}|{}|{}", fold(&clean_title), fold(&clean_artist), album.map(fold).unwrap_or_default(), duration_sec.unwrap_or(0));
    if let Some(cached) = cache_get(&URL_CACHE, &cache_key) {
        return cached;
    }
    let mut found = lookup_apple_song(http, &clean_title, &clean_artist, album, duration_sec).await;
    if found.is_none() {
        found = lookup_tidal(http, &clean_title, &clean_artist, album, duration_sec).await;
    }
    if found.is_none() {
        if let Some(alb) = album.map(str::trim).filter(|a| a.chars().count() >= 2) {
            found = lookup_boidu_album(http, alb, &clean_artist).await;
        }
    }
    if found.is_none() {
        found = lookup_koiiverse(http, &clean_title, &clean_artist, album, duration_sec).await;
    }
    cache_put(&URL_CACHE, cache_key, found.clone());
    found
}

// one call to apple music's catalog with the shared web player developer token, retrying once after a 401 or 403
async fn apple_get(http: &reqwest::Client, url: &str, query: &[(&str, &str)]) -> Option<Value> {
    for attempt in 0..2 {
        let token = natki_core::integrations::apple_music::shared_developer_token(http).await?;
        let resp = http
            .get(url)
            .header("Authorization", format!("Bearer {token}"))
            .header("Origin", "https://music.apple.com")
            .header("Referer", "https://music.apple.com/")
            .header("User-Agent", BROWSER_UA)
            .query(query)
            .timeout(Duration::from_secs(12))
            .send()
            .await
            .ok()?;
        let status = resp.status();
        if matches!(status.as_u16(), 401 | 403) {
            natki_core::integrations::apple_music::forget_shared_developer_token().await;
            if attempt == 0 {
                continue;
            }
            return None;
        }
        if !status.is_success() {
            return None;
        }
        return resp.json().await.ok();
    }
    None
}

// searches apple music for a song and checks every matching album candidate until one carries motion artwork
async fn lookup_apple_song(http: &reqwest::Client, title: &str, artist: &str, album: Option<&str>, duration_sec: Option<i64>) -> Option<String> {
    let base = if title.to_lowercase().contains(&artist.to_lowercase()) { title.to_string() } else { format!("{artist} {title}") };
    let album = album.map(str::trim).filter(|a| !a.is_empty());
    let mut queries = Vec::with_capacity(2);
    if let Some(alb) = album.filter(|a| !base.to_lowercase().contains(&a.to_lowercase())) {
        queries.push(format!("{base} {alb}"));
    }
    queries.push(base);

    let mut tried_albums = HashSet::new();
    for query in &queries {
        if let Some(url) = search_apple_songs(http, query, title, artist, album, duration_sec, &mut tried_albums).await {
            return Some(url);
        }
    }
    None
}

async fn search_apple_songs(
    http: &reqwest::Client,
    query: &str,
    title: &str,
    artist: &str,
    album: Option<&str>,
    duration_sec: Option<i64>,
    tried_albums: &mut HashSet<String>,
) -> Option<String> {
    let search = [("term", query), ("types", "songs"), ("limit", "10"), ("extend", "editorialVideo"), ("include", "albums")];
    let root = apple_get(http, "https://amp-api.music.apple.com/v1/catalog/us/search", &search).await?;
    let data = root.pointer("/results/songs/data")?.as_array()?;

    let mut scored: Vec<(i32, Option<String>, Option<String>)> = Vec::new();
    for item in data {
        let Some(attrs) = item.get("attributes") else { continue };
        let r_name = attrs.get("name").and_then(Value::as_str).unwrap_or("");
        let r_artist = attrs.get("artistName").and_then(Value::as_str).unwrap_or("");
        // newer apple responses use album name and older ones use collection name
        let r_album = attrs
            .get("albumName")
            .or_else(|| attrs.get("collectionName"))
            .and_then(Value::as_str)
            .unwrap_or("");
        if is_blacklisted(r_name, r_album) {
            continue;
        }
        if !same_artist(r_artist, artist) || !same_song(r_name, title) {
            continue;
        }
        let result_secs = attrs.get("durationInMillis").and_then(Value::as_f64).map(|ms| ms / 1000.0);
        if !close_duration(result_secs, duration_sec) {
            continue;
        }
        let score = score_apple_candidate(r_name, r_artist, r_album, title, artist, album);
        if score < 12 {
            continue;
        }
        let direct = attrs.get("editorialVideo").and_then(extract_editorial_video);
        let album_id = extract_song_album_id(item, attrs).filter(|id| !id.starts_with("pl."));
        scored.push((score, direct, album_id));
    }
    scored.sort_by(|a, b| b.0.cmp(&a.0));

    // try every matching album in score order so a single without motion art falls through to the album that has it
    for (_, direct, album_id) in scored {
        if let Some(url) = direct {
            return Some(url);
        }
        let Some(aid) = album_id else { continue };
        if !tried_albums.insert(aid.clone()) {
            continue;
        }
        if let Some(url) = fetch_apple_album_motion(http, &aid).await {
            return Some(url);
        }
    }
    None
}

async fn lookup_apple_album(http: &reqwest::Client, title: &str, artist: &str) -> Option<String> {
    let query = if artist.is_empty() || title.to_lowercase().contains(&artist.to_lowercase()) {
        title.to_string()
    } else {
        format!("{artist} {title}")
    };
    let search = [("term", query.as_str()), ("types", "albums"), ("limit", "10"), ("extend", "editorialVideo")];
    let root = apple_get(http, "https://amp-api.music.apple.com/v1/catalog/us/search", &search).await?;
    let data = root.pointer("/results/albums/data")?.as_array()?;

    let mut scored: Vec<(i32, Option<String>, String)> = Vec::new();
    for item in data {
        let Some(attrs) = item.get("attributes") else { continue };
        let Some(id) = item.get("id").and_then(Value::as_str) else { continue };
        if id.starts_with("pl.") {
            continue;
        }
        let r_name = attrs.get("name").and_then(Value::as_str).unwrap_or("");
        let r_artist = attrs.get("artistName").and_then(Value::as_str).unwrap_or("");
        if is_blacklisted(r_name, "") {
            continue;
        }
        if !artist.is_empty() && !same_artist(r_artist, artist) {
            continue;
        }
        if !same_album(r_name, title) {
            continue;
        }
        let score = score_apple_candidate(r_name, r_artist, "", title, artist, Some(title));
        if score < 12 {
            continue;
        }
        let direct = attrs.get("editorialVideo").and_then(extract_editorial_video);
        scored.push((score, direct, id.to_string()));
    }
    scored.sort_by(|a, b| b.0.cmp(&a.0));

    for (_, direct, id) in scored {
        if let Some(url) = direct {
            return Some(url);
        }
        if let Some(url) = fetch_apple_album_motion(http, &id).await {
            return Some(url);
        }
    }
    None
}

async fn fetch_apple_album_motion(http: &reqwest::Client, album_id: &str) -> Option<String> {
    if album_id.starts_with("pl.") {
        return None;
    }
    let url = format!("https://amp-api.music.apple.com/v1/catalog/us/albums/{album_id}");
    let root = apple_get(http, &url, &[("extend", "editorialVideo"), ("include", "tracks")]).await?;
    let attrs = root.pointer("/data/0/attributes")?;
    let name = attrs.get("name").and_then(Value::as_str).unwrap_or("");
    if is_blacklisted(name, "") {
        return None;
    }
    attrs.get("editorialVideo").and_then(extract_editorial_video)
}

fn score_apple_candidate(r_name: &str, r_artist: &str, r_album: &str, term: &str, artist: &str, album: Option<&str>) -> i32 {
    let mut score = 0;
    if !artist.is_empty() {
        if r_artist.eq_ignore_ascii_case(artist) {
            score += 10;
        } else {
            score += 5;
        }
    } else {
        score += 5;
    }
    let name_lower = r_name.to_lowercase();
    let term_lower = term.to_lowercase();
    if name_lower == term_lower {
        score += 15;
    } else if name_lower.contains(&term_lower) || term_lower.contains(&name_lower) {
        score += 7;
    } else {
        score -= 10;
    }
    for word in ["deluxe", "expanded", "remastered", "remix", "version", "edit", "mix", "bonus"] {
        let in_term = term_lower.contains(word);
        let in_result = name_lower.contains(word);
        if in_term && in_result {
            score += 5;
        } else if !in_term && in_result {
            score -= 3;
        }
    }
    if let Some(alb) = album.filter(|a| !a.is_empty()) {
        if !r_album.is_empty() {
            let ra = r_album.to_lowercase();
            let wa = alb.to_lowercase();
            if ra == wa {
                score += 20;
            } else if ra.contains(&wa) || wa.contains(&ra) {
                score += 10;
            }
        }
    }
    score
}

fn extract_song_album_id(item: &Value, attrs: &Value) -> Option<String> {
    item.pointer("/relationships/albums/data/0/id")
        .and_then(Value::as_str)
        .or_else(|| attrs.get("collectionId").and_then(Value::as_str))
        .map(str::to_string)
        .or_else(|| {
            attrs
                .get("url")
                .and_then(Value::as_str)
                .and_then(|u| u.split("/album/").nth(1))
                .and_then(|rest| rest.split('?').next())
                .and_then(|rest| rest.rsplit('/').next())
                .filter(|id| !id.is_empty() && id.chars().all(|c| c.is_ascii_digit()))
                .map(str::to_string)
        })
}

fn is_blacklisted(name: &str, collection: &str) -> bool {
    let n = name.to_lowercase();
    let c = collection.to_lowercase();
    for bad in ["playlist", "set list", "essentials", "session"] {
        if n.contains(bad) || c.contains(bad) {
            return true;
        }
    }
    for bad in ["dj mix", "mixed", "apple music", "today's hits"] {
        if c.contains(bad) {
            return true;
        }
    }
    false
}

fn extract_editorial_video(ev: &Value) -> Option<String> {
    // prefer square motion art first so it fills our square cover cleanly without cropping
    for key in ["motionDetailSquare", "motionSquareVideo1x1", "motionDetailRaw", "motionDetailTall", "motionTallVideo3x4", "motionDetailStatic"] {
        let Some(asset) = ev.get(key) else { continue };
        for field in ["video", "videoUrl", "hlsUrl", "url"] {
            if let Some(u) = asset.get(field).and_then(Value::as_str).filter(|s| !s.is_empty()) {
                return Some(u.to_string());
            }
        }
    }
    extract_any_video(Some(ev))
}

async fn lookup_tidal(http: &reqwest::Client, title: &str, artist: &str, album: Option<&str>, duration_sec: Option<i64>) -> Option<String> {
    let query = match album.filter(|a| !a.trim().is_empty()) {
        Some(a) => format!("{artist} - {title} - {a}"),
        None => format!("{artist} - {title}"),
    };
    for base in TIDAL_INSTANCES {
        let Ok(resp) = http
            .get(format!("{base}search/"))
            .query(&[("s", query.as_str())])
            .timeout(Duration::from_secs(6))
            .send()
            .await
        else {
            continue;
        };
        if !resp.status().is_success() {
            continue;
        }
        let Ok(root) = resp.json::<Value>().await else { continue };
        let Some(items) = find_tracks_items(&root) else { continue };
        for track in items {
            let t_title = track.get("title").and_then(Value::as_str).unwrap_or("");
            if !same_song(t_title, title) {
                continue;
            }
            let artists_ok = track
                .get("artists")
                .and_then(Value::as_array)
                .is_some_and(|arr| arr.iter().filter_map(|a| a.get("name").and_then(Value::as_str)).any(|n| same_artist(n, artist)));
            if !artists_ok {
                continue;
            }
            let track_secs = track.get("duration").and_then(Value::as_f64);
            if !close_duration(track_secs, duration_sec) {
                continue;
            }
            if let Some(vc) = track.pointer("/album/videoCover").and_then(Value::as_str) {
                let parts: Vec<&str> = vc.split('-').collect();
                if parts.len() == 5 {
                    return Some(format!(
                        "https://resources.tidal.com/videos/{}/{}/{}/{}/{}/1280x1280.mp4",
                        parts[0], parts[1], parts[2], parts[3], parts[4]
                    ));
                }
            }
        }
    }
    None
}

// boidu's album motion cover endpoint from the phone
async fn lookup_boidu_album(http: &reqwest::Client, album: &str, artist: &str) -> Option<String> {
    let resp = http
        .get(BOIDU_ALBUM_CANVAS)
        .query(&[("s", album), ("a", artist)])
        .timeout(Duration::from_secs(8))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let body = resp.json::<Value>().await.ok()?;
    if let Some(r_artist) = body.get("artist").and_then(Value::as_str) {
        if !same_artist(r_artist, artist) {
            return None;
        }
    }
    if let Some(r_name) = body.get("name").and_then(Value::as_str) {
        if !same_album(r_name, album) {
            return None;
        }
    }
    body.get("animated")
        .or_else(|| body.get("videoUrl"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

// koiiverse's song motion artwork endpoint from the phone
async fn lookup_koiiverse(http: &reqwest::Client, song: &str, artist: &str, album: Option<&str>, duration_sec: Option<i64>) -> Option<String> {
    let mut query: Vec<(&str, String)> = vec![("s", song.to_string()), ("a", artist.to_string())];
    if let Some(alb) = album.filter(|a| !a.trim().is_empty()) {
        query.push(("al", alb.to_string()));
    }
    if let Some(d) = duration_sec.filter(|&d| d > 0) {
        query.push(("d", d.to_string()));
    }
    let resp = http.get(KOIIVERSE_ARTIST_VIDEO).query(&query).timeout(Duration::from_secs(6)).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let body = resp.json::<Value>().await.ok()?;
    body.get("animated")
        .or_else(|| body.get("videoUrl"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn find_tracks_items(v: &Value) -> Option<&Vec<Value>> {
    if let Some(arr) = v.get("items").and_then(Value::as_array) {
        return Some(arr);
    }
    if let Some(sub) = v.get("tracks") {
        if let Some(found) = find_tracks_items(sub) {
            return Some(found);
        }
    }
    if let Some(obj) = v.as_object() {
        for val in obj.values() {
            if let Some(found) = find_tracks_items(val) {
                return Some(found);
            }
        }
    }
    None
}

// a song's animated cover as a clip on disk, one saved before needs no network at all, else it's looked up and saved
pub async fn song_clip(http: &reqwest::Client, song: &SongItem, high_quality: bool) -> Option<PathBuf> {
    let tier = if high_quality { "hq" } else { "lq" };
    let name = format!("{tier}_{}", song.id);
    if let Some(path) = cached_clip(&name) {
        return Some(path);
    }
    let album = song.album.as_ref().map(|a| a.name.as_str());
    let url = lookup_canvas_url(http, &song.title, &song.artist_names(), album, song.duration).await?;
    let side = if high_quality { 1080 } else { 480 };
    save_clip(http, name, url, side, 24).await
}

// an album or playlist's animated cover, using the album's own name and artist first and then its first song
pub async fn collection_clip(http: &reqwest::Client, key: &str, title: &str, artist: &str, is_album: bool, first_song: Option<&SongItem>, high_quality: bool) -> Option<PathBuf> {
    let tier = if high_quality { "hq" } else { "lq" };
    let name = format!("{tier}_col_{key}");
    if let Some(path) = cached_clip(&name) {
        return Some(path);
    }
    let mut url = if is_album { lookup_album_canvas_url(http, title, artist).await } else { None };
    if url.is_none() {
        if let Some(song) = first_song {
            let album = song.album.as_ref().map(|a| a.name.as_str());
            url = lookup_canvas_url(http, &song.title, &song.artist_names(), album, song.duration).await;
        }
    }
    let side = if high_quality { 1080 } else { 480 };
    save_clip(http, name, url?, side, 24).await
}

// downloads the smallest h.264 stream covering side pixels straight into a cached mp4 with pure rust, falling back to ffmpeg only for streams our decoder doesn't handle
pub async fn save_clip(http: &reqwest::Client, name: String, url: String, side: u32, seconds: u32) -> Option<PathBuf> {
    if let Some(path) = cached_clip(&name) {
        return Some(path);
    }
    let dest = clip_path(&name);
    if let Some(playable) = video::download_mp4(http, &url, &dest, side, seconds as f64).await {
        if playable {
            if let Some(dir) = dest.parent() {
                prune_cache(dir, 24);
            }
            return Some(dest);
        }
        // non-h.264 file landed on disk, keep it only when desktop ffmpeg is around to decode it
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        if ffmpeg().is_some() {
            if let Some(dir) = dest.parent() {
                prune_cache(dir, 24);
            }
            return Some(dest);
        }
        let _ = std::fs::remove_file(&dest);
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let variant = light_variant(http, &url, side).await;
        return tokio::task::spawn_blocking(move || cache_clip_ffmpeg(&name, &variant, seconds)).await.ok().flatten();
    }
    #[cfg(any(target_os = "android", target_os = "ios"))]
    None
}

fn cache_dir() -> PathBuf {
    if let Ok(data) = std::env::var("NATKI_DATA_DIR") {
        let p = PathBuf::from(data);
        if !p.as_os_str().is_empty() {
            return p.join("cache").join("canvas");
        }
    }
    std::env::temp_dir().join("natki-canvas")
}

fn clip_path(name: &str) -> PathBuf {
    let safe: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    cache_dir().join(format!("{safe}.mp4"))
}

fn cached_clip(name: &str) -> Option<PathBuf> {
    let path = clip_path(name);
    if !path.metadata().is_ok_and(|m| m.len() > 8192) {
        return None;
    }
    // if ffmpeg isn't installed, make sure an old non-h.264 cache file is refreshed instead of silently failing to decode
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    let has_ffmpeg = ffmpeg().is_some();
    #[cfg(any(target_os = "android", target_os = "ios"))]
    let has_ffmpeg = false;
    if !has_ffmpeg {
        let ok = std::fs::read(&path).ok().is_some_and(|b| video::Mp4Track::parse(&b).is_some());
        if !ok {
            let _ = std::fs::remove_file(&path);
            return None;
        }
    }
    Some(path)
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
async fn light_variant(http: &reqwest::Client, url: &str, side: u32) -> String {
    if !url.contains(".m3u8") {
        return url.to_string();
    }
    let list = match http.get(url).timeout(Duration::from_secs(8)).send().await {
        Ok(resp) if resp.status().is_success() => resp.text().await.unwrap_or_default(),
        _ => String::new(),
    };
    video::pick_variant(url, &list, side).unwrap_or_else(|| url.to_string())
}

// desktop fallback for rare non-h.264 or mpeg-ts streams when system ffmpeg happens to be installed
#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn cache_clip_ffmpeg(name: &str, url: &str, seconds: u32) -> Option<PathBuf> {
    use std::process::{Command, Stdio};
    let ffmpeg = ffmpeg()?;
    let dest = clip_path(name);
    let dir = dest.parent()?.to_path_buf();
    let _ = std::fs::create_dir_all(&dir);
    let tmp = dest.with_extension("tmp.mp4");
    // a stalled read gives up after 15 seconds, or it holds one of the backend's few blocking threads for good, and those also look up every server's address
    let status = quiet(Command::new(ffmpeg))
        .args(["-y", "-loglevel", "error", "-rw_timeout", "15000000", "-i", url, "-t", &seconds.to_string(), "-an", "-c:v", "copy", "-movflags", "+faststart"])
        .arg(&tmp)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .ok()?;
    if status.success() && tmp.metadata().is_ok_and(|m| m.len() > 8192) {
        let _ = std::fs::rename(&tmp, &dest);
        prune_cache(&dir, 24);
        return Some(dest);
    }
    let _ = std::fs::remove_file(&tmp);
    None
}

// optional desktop fallback for rare non-h.264 streams, never required for normal animated covers
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn ffmpeg() -> Option<&'static PathBuf> {
    static FOUND: OnceLock<Option<PathBuf>> = OnceLock::new();
    FOUND.get_or_init(find_ffmpeg).as_ref()
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn find_ffmpeg() -> Option<PathBuf> {
    let name = if cfg!(windows) { "ffmpeg.exe" } else { "ffmpeg" };
    let mut places: Vec<PathBuf> = Vec::new();
    if let Some(own) = std::env::var_os("NATKI_FFMPEG") {
        places.push(PathBuf::from(own));
    }
    if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(PathBuf::from)) {
        places.push(dir.join(name));
        places.push(dir.join("../Resources").join(name));
    }
    if let Some(path) = std::env::var_os("PATH") {
        places.extend(std::env::split_paths(&path).map(|d| d.join(name)));
    }
    for dir in ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/snap/bin", "/opt/local/bin"] {
        places.push(PathBuf::from(dir).join(name));
    }
    if cfg!(windows) {
        for var in ["LOCALAPPDATA", "USERPROFILE", "ProgramData", "ProgramFiles"] {
            if let Some(base) = std::env::var_os(var).map(PathBuf::from) {
                places.push(base.join("Microsoft/WinGet/Links").join(name));
                places.push(base.join("scoop/shims").join(name));
                places.push(base.join("chocolatey/bin").join(name));
                places.push(base.join("ffmpeg/bin").join(name));
            }
        }
        places.push(PathBuf::from("C:/ffmpeg/bin").join(name));
    }
    places.into_iter().find(|p| p.is_file())
}

// on windows a child program would flash a console window without this
#[cfg(windows)]
fn quiet(mut command: std::process::Command) -> std::process::Command {
    use std::os::windows::process::CommandExt;
    command.creation_flags(0x0800_0000);
    command
}

#[cfg(all(not(windows), not(any(target_os = "android", target_os = "ios"))))]
fn quiet(command: std::process::Command) -> std::process::Command {
    command
}

fn prune_cache(dir: &std::path::Path, keep: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = entries
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            let m = e.metadata().ok()?;
            if m.is_file() { Some((m.modified().ok()?, p)) } else { None }
        })
        .collect();
    if files.len() <= keep {
        return;
    }
    files.sort_by_key(|(t, _)| *t);
    for (_, p) in files.iter().take(files.len() - keep) {
        let _ = std::fs::remove_file(p);
    }
}

// the soft copy mirrored behind the player, 128px and blurred like the phone's 96px reflection, made fresh every frame so it moves as smoothly as the cover
const BG_SIZE: u32 = 128;
const BG_BLUR: usize = 4;
const HIBERNATE_AFTER: Duration = Duration::from_secs(2);
#[cfg(not(any(target_os = "android", target_os = "ios")))]
const FFMPEG_FRAME_TIME: Duration = Duration::from_micros(41_667);

// plays the looping video as premultiplied rgba in one reused gpu texture using our pure rust h.264 decoder
pub struct CanvasPlayer {
    song_id: String,
    width: u32,
    height: u32,
    stop: Arc<AtomicBool>,
    visible: Arc<AtomicBool>,
    hibernate_now: Arc<AtomicBool>,
    background: Arc<AtomicBool>,
    latest: Arc<Mutex<FrameSlot>>,
    latest_bg: Arc<Mutex<FrameSlot>>,
    texture: Option<ImageId>,
    bg_texture: Option<ImageId>,
}

impl CanvasPlayer {
    pub fn start(song_id: String, clip_path: PathBuf, high_quality: bool, wake: Wake) -> Self {
        let side = if high_quality { FRAME_SIZE_HQ } else { FRAME_SIZE_LQ };
        Self::start_sized(song_id, clip_path, side, side, wake)
    }

    // any frame size, cropped from the middle like css object fit cover, with soft background reflection for square covers
    pub fn start_sized(song_id: String, clip_path: PathBuf, width: u32, height: u32, wake: Wake) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let visible = Arc::new(AtomicBool::new(true));
        let hibernate_now = Arc::new(AtomicBool::new(false));
        let background = Arc::new(AtomicBool::new(false));
        let latest = Arc::new(Mutex::new(FrameSlot::default()));
        let latest_bg = Arc::new(Mutex::new(FrameSlot::default()));
        let (stop_bg, visible_bg, hib_bg, wants_bg, frames, bgs) = (
            stop.clone(),
            visible.clone(),
            hibernate_now.clone(),
            background.clone(),
            latest.clone(),
            latest_bg.clone(),
        );
        let _ = std::thread::Builder::new().name("natki-canvas".into()).spawn(move || {
            if let Some(mut decoder) = PureH264Loop::open(&clip_path) {
                run_pure_h264(&mut decoder, FrameOut {
                        width,
                        height,
                        stop: &stop_bg,
                        visible: &visible_bg,
                        hibernate_now: &hib_bg,
                        wants_bg: &wants_bg,
                        frames: &frames,
                        bgs: &bgs,
                        wake: &wake,
                    });
                return;
            }
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            run_ffmpeg_pipe(&clip_path, FrameOut {
                    width,
                    height,
                    stop: &stop_bg,
                    visible: &visible_bg,
                    hibernate_now: &hib_bg,
                    wants_bg: &wants_bg,
                    frames: &frames,
                    bgs: &bgs,
                    wake: &wake,
                });
        });
        Self { song_id, width, height, stop, visible, hibernate_now, background, latest, latest_bg, texture: None, bg_texture: None }
    }

    pub fn song_id(&self) -> &str {
        &self.song_id
    }

    // whether anything shows the canvas right now, the decoder rests while hidden
    pub fn set_visible(&self, on: bool) {
        if on {
            self.hibernate_now.store(false, Ordering::Relaxed);
        }
        self.visible.store(on, Ordering::Relaxed);
    }

    // whether the soft copy behind the player is wanted, no frame spends time on it while off
    pub fn set_background(&self, on: bool) {
        self.background.store(on, Ordering::Relaxed);
    }

    // drops gpu textures and cpu frame buffers right away when entering the background
    pub fn release_gpu(&mut self, renderer: &mut Renderer) {
        self.visible.store(false, Ordering::Relaxed);
        self.background.store(false, Ordering::Relaxed);
        self.hibernate_now.store(true, Ordering::Relaxed);
        if let Some(id) = self.texture.take() {
            renderer.remove_image(id);
        }
        if let Some(id) = self.bg_texture.take() {
            renderer.remove_image(id);
        }
        if let Ok(mut s) = self.latest.lock() {
            s.clear();
        }
        if let Ok(mut s) = self.latest_bg.lock() {
            s.clear();
        }
    }

    // stops decoding immediately and hands back any texture ids so the renderer can destroy them later
    pub fn stop_and_take_textures(&mut self) -> Vec<ImageId> {
        self.stop.store(true, Ordering::Relaxed);
        if let Ok(mut s) = self.latest.lock() {
            s.clear();
        }
        if let Ok(mut s) = self.latest_bg.lock() {
            s.clear();
        }
        let mut out = Vec::new();
        if let Some(id) = self.texture.take() {
            out.push(id);
        }
        if let Some(id) = self.bg_texture.take() {
            out.push(id);
        }
        out
    }

    // uploads any newly decoded frame into the single reused gpu texture and recycles the cpu buffer
    pub fn upload(&mut self, gpu: &Gpu, renderer: &mut Renderer) -> Option<ImageId> {
        let frame = self.latest.lock().ok().and_then(|mut s| s.take_ready());
        if let Some(rgba) = frame {
            match self.texture {
                Some(id) => {
                    renderer.update_image_premul(gpu, id, self.width, self.height, &rgba);
                }
                None => self.texture = Some(renderer.upload_image_premul(gpu, self.width, self.height, &rgba)),
            }
            if let Ok(mut s) = self.latest.lock() {
                s.recycle(rgba);
            }
        }
        self.texture
    }

    // uploads the blurred background copy in place and recycles its buffer
    pub fn upload_bg(&mut self, gpu: &Gpu, renderer: &mut Renderer) -> Option<ImageId> {
        let frame = self.latest_bg.lock().ok().and_then(|mut s| s.take_ready());
        if let Some(rgba) = frame {
            match self.bg_texture {
                Some(id) => {
                    renderer.update_image_premul(gpu, id, BG_SIZE, BG_SIZE, &rgba);
                }
                None => self.bg_texture = Some(renderer.upload_image_premul(gpu, BG_SIZE, BG_SIZE, &rgba)),
            }
            if let Ok(mut s) = self.latest_bg.lock() {
                s.recycle(rgba);
            }
        }
        self.bg_texture
    }

    pub fn dispose(mut self, renderer: &mut Renderer) {
        self.stop.store(true, Ordering::Relaxed);
        if let Ok(mut s) = self.latest.lock() {
            s.clear();
        }
        if let Ok(mut s) = self.latest_bg.lock() {
            s.clear();
        }
        if let Some(id) = self.texture.take() {
            renderer.remove_image(id);
        }
        if let Some(id) = self.bg_texture.take() {
            renderer.remove_image(id);
        }
    }
}

impl Drop for CanvasPlayer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

// where a decoder puts its frames and what tells it to hold on
#[derive(Clone, Copy)]
struct FrameOut<'s> {
    width: u32,
    height: u32,
    stop: &'s AtomicBool,
    visible: &'s AtomicBool,
    hibernate_now: &'s AtomicBool,
    wants_bg: &'s AtomicBool,
    frames: &'s Mutex<FrameSlot>,
    bgs: &'s Mutex<FrameSlot>,
    wake: &'s Wake,
}

fn run_pure_h264(decoder: &mut PureH264Loop, out: FrameOut<'_>) {
    let FrameOut { width, height, stop, visible, hibernate_now, wants_bg, frames, bgs, wake } = out;
    let square = width == height;
    let frame_bytes = (width * height * 4) as usize;
    let bg_bytes = if square { (BG_SIZE * BG_SIZE * 4) as usize } else { 0 };
    let frame_time = decoder.frame_time();
    let mut scaler = YuvScaler::default();
    let mut blur = SoftBlur::new(BG_SIZE as usize);
    let mut buf = vec![0u8; frame_bytes];
    let mut bg_buf = vec![0u8; bg_bytes];
    let mut bg_tick = 0u32;
    let mut hidden_since: Option<Instant> = None;
    let mut due = Instant::now();
    while !stop.load(Ordering::Relaxed) {
        if !visible.load(Ordering::Relaxed) {
            let since = *hidden_since.get_or_insert_with(Instant::now);
            if hibernate_now.load(Ordering::Relaxed) || since.elapsed() >= HIBERNATE_AFTER {
                decoder.hibernate();
                if !buf.is_empty() {
                    buf = Vec::new();
                }
                if !bg_buf.is_empty() {
                    bg_buf = Vec::new();
                }
                scaler = YuvScaler::default();
                if let Ok(mut slot) = frames.lock() {
                    slot.clear();
                }
                if let Ok(mut slot) = bgs.lock() {
                    slot.clear();
                }
            }
            std::thread::sleep(Duration::from_millis(120));
            due = Instant::now();
            continue;
        }
        hidden_since = None;
        if buf.len() != frame_bytes {
            buf.resize(frame_bytes, 0);
        }
        if square && bg_buf.len() != bg_bytes {
            bg_buf.resize(bg_bytes, 0);
        }
        let Some(frame) = decoder.next_frame() else { break };
        scaler.convert(&frame, width, height, &mut buf);
        if square && wants_bg.load(Ordering::Relaxed) {
            // blurred reflection moves smoothly at half video rate while halving blur cpu cost
            if bg_tick.is_multiple_of(2) {
                blur.render(&buf, width, height, &mut bg_buf);
                if let Ok(mut slot) = bgs.lock() {
                    slot.publish(&mut bg_buf);
                }
            }
            bg_tick = bg_tick.wrapping_add(1);
        }
        if let Ok(mut slot) = frames.lock() {
            slot.publish(&mut buf);
        }
        wake();
        due += frame_time;
        let now = Instant::now();
        if due > now {
            std::thread::sleep(due - now);
        } else {
            due = now;
        }
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn run_ffmpeg_pipe(clip_path: &PathBuf, out: FrameOut<'_>) {
    let FrameOut { width, height, stop, visible, hibernate_now, wants_bg, frames, bgs, wake } = out;
    use std::io::Read;
    use std::process::{Child, ChildStdout, Command, Stdio};
    let Some(ffmpeg) = ffmpeg() else { return };
    let spawn_pipe = || -> Option<(Child, ChildStdout)> {
        let mut child = quiet(Command::new(ffmpeg))
            .args(["-loglevel", "error", "-stream_loop", "-1", "-i"])
            .arg(clip_path)
            .args(["-an", "-vf", &format!("scale={width}:{height}:force_original_aspect_ratio=increase,crop={width}:{height},fps=24"), "-f", "rawvideo", "-pix_fmt", "rgba", "-"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let Some(out) = child.stdout.take() else {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        };
        Some((child, out))
    };
    let square = width == height;
    let frame_bytes = (width * height * 4) as usize;
    let bg_bytes = if square { (BG_SIZE * BG_SIZE * 4) as usize } else { 0 };
    let mut blur = SoftBlur::new(BG_SIZE as usize);
    let mut buf = Vec::new();
    let mut bg_buf = Vec::new();
    let mut pipe: Option<(Child, ChildStdout)> = None;
    let mut bg_tick = 0u32;
    let mut hidden_since: Option<Instant> = None;
    let mut due = Instant::now();
    while !stop.load(Ordering::Relaxed) {
        if !visible.load(Ordering::Relaxed) {
            let since = *hidden_since.get_or_insert_with(Instant::now);
            if hibernate_now.load(Ordering::Relaxed) || since.elapsed() >= HIBERNATE_AFTER {
                if let Some((mut child, _)) = pipe.take() {
                    let _ = child.kill();
                    let _ = child.wait();
                }
                if !buf.is_empty() {
                    buf = Vec::new();
                }
                if !bg_buf.is_empty() {
                    bg_buf = Vec::new();
                }
                if let Ok(mut slot) = frames.lock() {
                    slot.clear();
                }
                if let Ok(mut slot) = bgs.lock() {
                    slot.clear();
                }
            }
            std::thread::sleep(Duration::from_millis(120));
            due = Instant::now();
            continue;
        }
        hidden_since = None;
        if pipe.is_none() {
            pipe = spawn_pipe();
            if pipe.is_none() {
                break;
            }
        }
        if buf.len() != frame_bytes {
            buf.resize(frame_bytes, 0);
        }
        if square && bg_buf.len() != bg_bytes {
            bg_buf.resize(bg_bytes, 0);
        }
        let Some((_, out)) = pipe.as_mut() else { break };
        if out.read_exact(&mut buf).is_err() {
            break;
        }
        if square && wants_bg.load(Ordering::Relaxed) {
            if bg_tick.is_multiple_of(2) {
                blur.render(&buf, width, height, &mut bg_buf);
                if let Ok(mut slot) = bgs.lock() {
                    slot.publish(&mut bg_buf);
                }
            }
            bg_tick = bg_tick.wrapping_add(1);
        }
        if let Ok(mut slot) = frames.lock() {
            slot.publish(&mut buf);
        }
        wake();
        due += FFMPEG_FRAME_TIME;
        let now = Instant::now();
        if due > now {
            std::thread::sleep(due - now);
        } else {
            due = now;
        }
    }
    if let Some((mut child, _)) = pipe.take() {
        let _ = child.kill();
        let _ = child.wait();
    }
}

// reusable scratch buffers for downsampling and box blurring animated covers with zero per frame heap allocations
struct SoftBlur {
    n: usize,
    a: Vec<f32>,
    b: Vec<f32>,
    tmp: Vec<f32>,
}

impl SoftBlur {
    fn new(n: usize) -> Self {
        let len = n * n * 3;
        Self { n, a: vec![0.0; len], b: vec![0.0; len], tmp: vec![0.0; len] }
    }

    fn render(&mut self, frame: &[u8], width: u32, height: u32, out_rgba: &mut [u8]) {
        let n = self.n;
        let (w, h) = (width as usize, height as usize);
        if w == 0 || h == 0 || out_rgba.len() < n * n * 4 {
            return;
        }
        // stride sample large covers since two box blurs erase fine subpixel detail anyway
        let step_x = (w / n / 2).max(1);
        let step_y = (h / n / 2).max(1);
        for y in 0..n {
            let sy0 = y * h / n;
            let sy1 = ((y + 1) * h / n).max(sy0 + 1).min(h);
            for x in 0..n {
                let sx0 = x * w / n;
                let sx1 = ((x + 1) * w / n).max(sx0 + 1).min(w);
                let mut sum = [0u32; 3];
                let mut count = 0u32;
                let mut sy = sy0;
                while sy < sy1 {
                    let row = sy * w * 4;
                    let mut sx = sx0;
                    while sx < sx1 {
                        let p = row + sx * 4;
                        sum[0] += frame[p] as u32;
                        sum[1] += frame[p + 1] as u32;
                        sum[2] += frame[p + 2] as u32;
                        count += 1;
                        sx += step_x;
                    }
                    sy += step_y;
                }
                let k = count.max(1) as f32;
                let o = (y * n + x) * 3;
                self.a[o] = sum[0] as f32 / k;
                self.a[o + 1] = sum[1] as f32 / k;
                self.a[o + 2] = sum[2] as f32 / k;
            }
        }
        box_blur_into(&self.a, &mut self.tmp, &mut self.b, n, BG_BLUR);
        box_blur_into(&self.b, &mut self.tmp, &mut self.a, n, BG_BLUR);
        for (i, c) in self.a.chunks_exact(3).enumerate() {
            let o = i * 4;
            out_rgba[o] = c[0] as u8;
            out_rgba[o + 1] = c[1] as u8;
            out_rgba[o + 2] = c[2] as u8;
            out_rgba[o + 3] = 255;
        }
    }
}

// one horizontal and one vertical box pass clamped at the edges using caller owned buffers
fn box_blur_into(src: &[f32], tmp: &mut [f32], out: &mut [f32], n: usize, r: usize) {
    let span = (2 * r + 1) as f32;
    for pass in 0..2 {
        let (from, to): (&[f32], &mut [f32]) = if pass == 0 { (src, tmp) } else { (&*tmp, out) };
        let at = |a: usize, b: usize| if pass == 0 { (a * n + b) * 3 } else { (b * n + a) * 3 };
        for a in 0..n {
            let mut sum = [0f32; 3];
            for k in 0..=2 * r {
                let i = at(a, k.saturating_sub(r).min(n - 1));
                for ch in 0..3 {
                    sum[ch] += from[i + ch];
                }
            }
            for b in 0..n {
                let o = at(a, b);
                let (leaving, entering) = (at(a, b.saturating_sub(r)), at(a, (b + r + 1).min(n - 1)));
                for ch in 0..3 {
                    to[o + ch] = sum[ch] / span;
                    sum[ch] += from[entering + ch] - from[leaving + ch];
                }
            }
        }
    }
}

#[cfg(test)]
fn box_blur(src: &[f32], n: usize, r: usize) -> Vec<f32> {
    let mut tmp = vec![0f32; src.len()];
    let mut out = vec![0f32; src.len()];
    box_blur_into(src, &mut tmp, &mut out, n, r);
    out
}

fn cache_get<T: Clone>(cell: &OnceLock<Mutex<HashMap<String, (Option<T>, Instant)>>>, key: &str) -> Option<Option<T>> {
    let map = cell.get_or_init(|| Mutex::new(HashMap::new()));
    let guard = map.lock().ok()?;
    let (val, expires) = guard.get(key)?;
    (Instant::now() < *expires).then(|| val.clone())
}

fn cache_put<T: Clone>(cell: &OnceLock<Mutex<HashMap<String, (Option<T>, Instant)>>>, key: String, val: Option<T>) {
    let map = cell.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(mut guard) = map.lock() {
        let now = Instant::now();
        if guard.len() >= MAX_CACHE_ENTRIES {
            guard.retain(|_, (_, exp)| *exp > now);
            if guard.len() >= MAX_CACHE_ENTRIES {
                guard.clear();
            }
        }
        let ttl = if val.is_some() { HIT_TTL } else { MISS_TTL };
        guard.insert(key, (val, now + ttl));
    }
}

// strips brackets, featured credits and video tags from youtube titles like the phone does
fn clean_song_title(raw: &str) -> String {
    let mut s = raw.trim().to_string();
    while let (Some(a), Some(b)) = (s.find('['), s.find(']')) {
        if b > a {
            s.replace_range(a..=b, " ");
        } else {
            break;
        }
    }
    let mut search_from = 0usize;
    while let Some(rel_a) = s[search_from..].find('(') {
        let a = search_from + rel_a;
        let Some(rel_b) = s[a + 1..].find(')') else { break };
        let b = a + 1 + rel_b;
        let inner = s[a + 1..b].trim().to_lowercase();
        let drop_it = inner.starts_with("feat")
            || inner.starts_with("ft.")
            || inner.starts_with("ft ")
            || inner.starts_with("with ")
            || ["official", "music video", "video", "mv", "lyric", "audio", "visualizer", "live", "remaster", "version", "edit", "mix", "remix"]
                .iter()
                .any(|w| inner.contains(w));
        if drop_it {
            s.replace_range(a..=b, " ");
            search_from = a;
        } else {
            search_from = b + 1;
        }
    }
    for sep in [" - ", " – ", " — "] {
        if let Some(pos) = s.find(sep) {
            let tail = s[pos + sep.len()..].to_lowercase();
            if ["official", "music video", "video", "mv", "lyric", "audio", "visualizer", "live", "remaster", "version", "edit", "mix", "remix"]
                .iter()
                .any(|w| tail.contains(w))
            {
                s.truncate(pos);
                break;
            }
        }
    }
    s.trim_matches('-').split_whitespace().collect::<Vec<_>>().join(" ")
}

// keeps only the lead artist name before commas, features or separators
fn clean_artist_name(raw: &str) -> String {
    let mut cut = raw.len();
    for sep in [",", "&", "·", "×", " x ", " X ", " feat.", " feat ", " ft.", " ft ", " featuring ", " with "] {
        if let Some(pos) = raw.to_lowercase().find(&sep.to_lowercase()) {
            cut = cut.min(pos);
        }
    }
    raw[..cut].split_whitespace().collect::<Vec<_>>().join(" ")
}

// folds accents and punctuation away so accented and plain spellings match
fn fold(s: &str) -> String {
    s.nfkd().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

// strips brackets, parentheses and dash tails down to the bare title
fn title_key(title: &str) -> String {
    let mut s = title.to_string();
    for (open, close) in [('(', ')'), ('[', ']')] {
        while let Some(a) = s.find(open) {
            let Some(rel_b) = s[a + 1..].find(close) else { break };
            s.replace_range(a..=a + 1 + rel_b, " ");
        }
    }
    for sep in [" - ", " – ", " — "] {
        if let Some(pos) = s.find(sep) {
            s.truncate(pos);
        }
    }
    fold(&s)
}

// a live, remix or other take only matches when the wanted song names that kind of take too
fn has_other_take(text: &str) -> bool {
    let lower = text.to_lowercase();
    if lower.contains("sped up") {
        return true;
    }
    lower
        .split(|c: char| !c.is_alphanumeric())
        .any(|w| matches!(w, "live" | "remix" | "instrumental" | "acoustic" | "karaoke" | "slowed" | "nightcore" | "8d" | "demo" | "inst"))
}

fn same_song(candidate: &str, wanted: &str) -> bool {
    let key = title_key(candidate);
    if key.is_empty() || key != title_key(wanted) {
        return false;
    }
    !has_other_take(candidate) || has_other_take(wanted)
}

fn same_album(candidate: &str, wanted: &str) -> bool {
    let (a, b) = (title_key(candidate), title_key(wanted));
    !a.is_empty() && !b.is_empty() && (a == b || a.contains(&b) || b.contains(&a))
}

fn same_artist(candidate: &str, wanted: &str) -> bool {
    let (a, b) = (fold(candidate), fold(wanted));
    !a.is_empty() && !b.is_empty() && (a.contains(&b) || b.contains(&a))
}

fn close_duration(candidate_secs: Option<f64>, wanted_secs: Option<i64>) -> bool {
    let (Some(c), Some(w)) = (candidate_secs, wanted_secs) else { return true };
    if c <= 0.0 || w <= 0 {
        return true;
    }
    (c - w as f64).abs() <= DURATION_TOLERANCE_SECS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canvas_match_follows_phone_rules() {
        assert!(same_song("Blinding Lights", "Blinding Lights (Official Audio)"));
        assert!(same_song("Blinding Lights - Radio Edit", "Blinding Lights"));
        assert!(!same_song("Blinding Lights (Remix)", "Blinding Lights"));
        assert!(same_song("Blinding Lights (Remix)", "Blinding Lights (Remix)"));
        assert!(!same_song("After Hours", "Blinding Lights"));
        assert!(same_artist("Beyoncé", "Beyonce"));
        assert!(same_artist("AC/DC", "acdc"));
        assert!(close_duration(Some(200.0), Some(202)));
        assert!(!close_duration(Some(216.0), Some(200)));
        assert!(close_duration(None, Some(200)));
    }

    #[test]
    fn cleans_titles_and_artists_like_the_phone() {
        assert_eq!(clean_song_title("Blinding Lights (Official Music Video) [4K]"), "Blinding Lights");
        assert_eq!(clean_song_title("Die For You (feat. Ariana Grande)"), "Die For You");
        assert_eq!(clean_artist_name("The Weeknd & Ariana Grande"), "The Weeknd");
        assert_eq!(clean_artist_name("The Weeknd · 2020"), "The Weeknd");
    }

    #[test]
    fn apple_art_format_keeps_png_for_logos() {
        let tpl = "https://is1-ssl.mzstatic.com/image/thumb/x/{w}x{h}bb.jpg";
        assert_eq!(apple_art_format(tpl, 600, 200, "png"), "https://is1-ssl.mzstatic.com/image/thumb/x/600x200bb.png");
        assert_eq!(apple_art_format(tpl, 900, 236, "webp"), "https://is1-ssl.mzstatic.com/image/thumb/x/900x236bb.webp");
        assert_eq!(apple_art(tpl, 600, 200), "https://is1-ssl.mzstatic.com/image/thumb/x/600x200bb.jpg");
    }

    #[test]
    fn running_box_blur_keeps_a_flat_colour_flat() {
        let flat = vec![100.0f32; 16 * 16 * 3];
        assert!(box_blur(&flat, 16, 4).iter().all(|v| (v - 100.0).abs() < 0.01));
    }

    #[test]
    #[ignore]
    fn live_apple_cover_and_artist_banner_decode_in_pure_rust() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let http = reqwest::Client::new();
        rt.block_on(async {
            let t0 = Instant::now();
            let tok_res = natki_core::integrations::apple_music::shared_developer_token(&http).await;
            println!("token fetched: {} in {:.2}s", tok_res.is_some(), t0.elapsed().as_secs_f32());
            let song_url = lookup_canvas_url(&http, "Blinding Lights", "The Weeknd", Some("After Hours"), Some(200)).await.expect("blinding lights cover url");
            println!("song_url = {song_url} in {:.2}s", t0.elapsed().as_secs_f32());
            let dest = std::env::temp_dir().join("natki_live_song_test.mp4");
            let _ = std::fs::remove_file(&dest);
            let playable = video::download_mp4(&http, &song_url, &dest, 512, 12.0).await.expect("download song mp4");
            assert!(playable, "song mp4 should parse for pure rust h.264");
            let mut loop_dec = PureH264Loop::open(&dest).expect("open pure h264 song");
            let t0 = Instant::now();
            let mut rgba = vec![0u8; 512 * 512 * 4];
            let mut count = 0;
            for _ in 0..10 {
                let frame = loop_dec.next_frame().expect("decode song frame");
                video::yuv_to_rgba_cover(&frame, 512, 512, &mut rgba);
                count += 1;
            }
            let ms = t0.elapsed().as_secs_f64() * 1000.0 / count as f64;
            println!("song cover decoded {count} frames at {:.1} ms/frame ({:?} target)", ms, loop_dec.frame_time());
            assert!(rgba.iter().any(|&b| b != 0 && b != 255));
            let _ = std::fs::remove_file(&dest);

            let editorial = lookup_artist_editorial(&http, "Billie Eilish").await.expect("billie eilish editorial");
            let art_url = editorial.preferred_video().expect("billie eilish motion video");
            assert!(editorial.preview_frame.is_some(), "should include preview frame");
            let adest = std::env::temp_dir().join("natki_live_artist_test.mp4");
            let _ = std::fs::remove_file(&adest);
            let aplayable = video::download_mp4(&http, art_url, &adest, 540, 12.0).await.expect("download artist mp4");
            assert!(aplayable, "artist mp4 should parse for pure rust h.264");
            let mut aloop = PureH264Loop::open(&adest).expect("open pure h264 artist");
            let t1 = Instant::now();
            let mut argba = vec![0u8; 960 * 540 * 4];
            let mut acount = 0;
            for _ in 0..10 {
                let frame = aloop.next_frame().expect("decode artist frame");
                video::yuv_to_rgba_cover(&frame, 960, 540, &mut argba);
                acount += 1;
            }
            let ams = t1.elapsed().as_secs_f64() * 1000.0 / acount as f64;
            println!("artist banner decoded {acount} frames at {:.1} ms/frame ({:?} target)", ams, aloop.frame_time());
            assert!(argba.iter().any(|&b| b != 0 && b != 255));
            let _ = std::fs::remove_file(&adest);
        });
    }
}
