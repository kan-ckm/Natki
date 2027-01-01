// animated covers and artist banners ported from the phone, using apple music, tidal, boidu and koiiverse. only where they are, playing them is up to each app

use crate::integrations::apple_music;
use crate::youtube::models::SongItem;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use unicode_normalization::UnicodeNormalization;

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
pub async fn lookup_album_canvas_url(http: &reqwest::Client, title: &str, artist: &str) -> Option<String> {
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
pub async fn lookup_canvas_url(http: &reqwest::Client, title: &str, artist: &str, album: Option<&str>, duration_sec: Option<i64>) -> Option<String> {
    let (clean_title, clean_artist) = clean_names(title, artist)?;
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

// the same from apple music alone, the other places are someone's own servers and come and go
pub async fn lookup_apple_canvas_url(http: &reqwest::Client, title: &str, artist: &str, album: Option<&str>, duration_sec: Option<i64>) -> Option<String> {
    let (clean_title, clean_artist) = clean_names(title, artist)?;
    let cache_key = format!("apple|{}|{}|{}|{}", fold(&clean_title), fold(&clean_artist), album.map(fold).unwrap_or_default(), duration_sec.unwrap_or(0));
    if let Some(cached) = cache_get(&URL_CACHE, &cache_key) {
        return cached;
    }
    let found = lookup_apple_song(http, &clean_title, &clean_artist, album, duration_sec).await;
    cache_put(&URL_CACHE, cache_key, found.clone());
    found
}

// none when too little is left to search by
fn clean_names(title: &str, artist: &str) -> Option<(String, String)> {
    let (title, artist) = (clean_song_title(title), clean_artist_name(artist));
    (title.chars().count() >= 2 && artist.chars().count() >= 2).then_some((title, artist))
}

// one call to apple music's catalog with the shared web player developer token, retrying once after a 401 or 403
async fn apple_get(http: &reqwest::Client, url: &str, query: &[(&str, &str)]) -> Option<Value> {
    for attempt in 0..2 {
        let token = apple_music::shared_developer_token(http).await?;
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
            apple_music::forget_shared_developer_token().await;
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
}
