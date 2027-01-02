// Shared track matching v2: normalization, EN/VI version buckets, cross-script similarity,
// official channel trust, Tier 1.5 verified ISRC lookup, and multi-query ensemble scoring.

pub mod pace;
pub mod cache;
#[cfg(test)]
mod bench_tests;

pub use cache::{is_valid_cached_match, track_fingerprint, SharedMatchCache};

use crate::romanize::{fold_cjk_variants, has_non_latin_script, transliterate_for_matching};
use crate::youtube::innertube::InnerTube;
use crate::youtube::models::{SearchResult, SongItem, YTItem};
use crate::youtube::search::fold_phrase;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const MIN_TITLE_SIM: f32 = 0.45;
const ACCEPT_SONGS_PRIMARY: f32 = 0.68;
const ACCEPT_SONGS_FAST: f32 = 0.84;
const ACCEPT_ISRC_CORROBORATED: f32 = 0.80;
const ACCEPT_VIDEOS: f32 = 0.75;
const ACCEPT_FALLBACK_BEST: f32 = 0.58;
pub const LOW_CONFIDENCE_THRESHOLD: f32 = 0.74;
const TENTATIVE_ISRC_CONFIDENCE: f32 = 0.65;
// below this the same artist and length may well be another song
const SURE_TITLE_SIM: f32 = 0.65;
const TIER_FALLBACK_PACING: Duration = Duration::from_millis(220);
const STAND_IN_LENGTH_OFF_MS: i64 = 8_000;
const VERSION_PENALTY: f32 = 0.46;
const ARTIST_MISMATCH_PENALTY: f32 = 0.45;

const REUPLOADER_CHANNEL_WORDS: &[&str] = &[
    "karaoke", "cover", "covers", "vietsub", "engsub", "lyrics", "tribute", "lullaby", "nightcore", "8d", "reup",
];

static PAREN_NOISE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\s*[\(\[](?:feat\.?|ft\.?|featuring|with|remaster(?:ed)?|mono|stereo|single|album|deluxe|bonus|explicit|clean|radio|official|lyric|music\s+video|m/v|mv|audio|visualizer|hd|4k|hq|full|prod\.?|from\s|nhac\s+goc|ban\s+goc)[^\)\]]*[\)\]]",
    )
    .unwrap()
});
static CJK_BRACKET_NOISE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"【[^】]*】|（[^）]*）").unwrap());
static INLINE_FEAT_PROD_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\s+(?:feat\.?|ft\.?|featuring|prod\.?)\s+.+$").unwrap()
});
static DASH_NOISE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\s+-\s+(?:remaster(?:ed)?(?:\s+\d{4})?|single(?:\s+version)?|radio\s+edit|album\s+version|explicit|clean|mono|stereo|bonus\s+track|deluxe.*|\d{4}\s+remaster.*|official(?:\s+mv|\s+music\s+video|\s+audio)?|mv\s+chinh\s+thuc|nhac\s+goc|ban\s+goc|audio\s+chinh\s+thuc|full\s+hd|visualizer|hd|4k)$",
    )
    .unwrap()
});
static FEAT_IN_TITLE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:[\(\[]\s*(?:feat\.?|ft\.?|featuring|with)\s+([^\)\]]+)[\)\]]|\s+(?:feat\.?|ft\.?|featuring)\s+([^(\[\-–—]+))").unwrap()
});
static ARTIST_WORD_SPLIT_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\s*(?:,|;|×|・|•|＆|&|/|\+)\s*|\s+(?:feat\.?|ft\.?|featuring|with|vs\.?|and|x)\s+").unwrap()
});

pub(crate) fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SpotifyTrack {
    #[serde(default)]
    pub source_id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub album: String,
    #[serde(default)]
    pub duration_ms: i64,
    #[serde(default)]
    pub added_at_ms: Option<i64>,
    #[serde(default)]
    pub isrc: Option<String>,
    #[serde(default)]
    pub cover_url: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchedTrack {
    #[serde(default)]
    pub video_id: String,
    #[serde(default)]
    pub song: SongItem,
    #[serde(default)]
    pub confidence: f32,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub matched_at: i64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnmatchedTrack {
    #[serde(default)]
    pub source_id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub album: String,
    #[serde(default)]
    pub duration_ms: i64,
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub target_playlist_id: Option<String>,
    #[serde(default)]
    pub cover_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub isrc: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matched_video_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matched_summary: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VersionKind {
    Remix,
    Live,
    Instrumental,
    Karaoke,
    Acoustic,
    Cover,
    Slowed,
    Reverb,
    SpedUp,
    Lofi,
    ArrVariant,
    Acapella,
    Extended,
    EightD,
    LangJapanese,
    LangKorean,
    LangEnglish,
    LangChinese,
    NonTrackNoise,
}

#[derive(Clone, Debug)]
pub struct ScoreBreakdown {
    pub score: f32,
    pub title_sim: f32,
    pub artist_sim: f32,
    pub album_sim: f32,
    pub duration_score: f32,
    pub duration_diff_ms: Option<i64>,
    pub version_conflicts: Vec<VersionKind>,
    pub is_atv: bool,
    pub is_omv: bool,
    pub is_ugc: bool,
    pub is_official_channel: bool,
    pub isrc_matched: bool,
    pub tentative_isrc_only: bool,
}

#[derive(Clone, Debug)]
pub struct MatchOutcome {
    pub matched: MatchedTrack,
    pub breakdown: ScoreBreakdown,
    pub review_reason: Option<String>,
    pub alternatives: Vec<SongItem>,
}

pub fn normalize_isrc(raw: &str) -> Option<String> {
    let cleaned: String = raw
        .chars()
        .filter(|c| *c != '-' && !c.is_whitespace())
        .map(|c| c.to_ascii_uppercase())
        .collect();
    if (10..=15).contains(&cleaned.len()) && cleaned.chars().all(|c| c.is_ascii_alphanumeric()) {
        Some(cleaned)
    } else {
        None
    }
}

static VERSION_TAG_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\s*[\(\[](?:remix|vinahouse|nonstop|ban\s+phoi|bản\s+phối|live|hat\s+live|hát\s+live|truc\s+tiep|trực\s+tiếp|acoustic|dem\s+dan|đệm\s+đàn|instrumental|inst\.?|nhac\s+khong\s+loi|nhạc\s+không\s+lời|khong\s+loi|không\s+lời|karaoke|tone\s+nam|tone\s+nu|tone\s+nữ|slowed|ban\s+cham|bản\s+chậm|reverb|sped\s+up|speed\s+up|nightcore|tua\s+nhanh|ban\s+nhanh|bản\s+nhanh|lofi|lo[\s-]fi|cover|hat\s+lai|hát\s+lại|vietsub|engsub|reaction|teaser|trailer|8d|16d|1\s+hour|1\s+gio|1\s+giờ|extended|a\s+cappella|acapella|radio\s+edit)[^\)\]]*[\)\]]",
    )
    .unwrap()
});

fn core_title_for_similarity(raw: &str) -> String {
    let stripped = VERSION_TAG_RE.replace_all(raw, " ");
    normalize_title(&stripped)
}

pub fn normalize_title(raw: &str) -> String {
    let stripped = PAREN_NOISE_RE.replace_all(raw, " ");
    let stripped = CJK_BRACKET_NOISE_RE.replace_all(&stripped, " ");
    let stripped = DASH_NOISE_RE.replace_all(&stripped, " ");
    let stripped = INLINE_FEAT_PROD_RE.replace_all(&stripped, " ");
    let cleaned = fold_phrase(&stripped);
    if cleaned.is_empty() { fold_phrase(raw) } else { cleaned }
}

pub fn strip_channel_suffix(raw: &str) -> String {
    let mut s = raw.trim().to_string();
    let lower = s.to_lowercase();
    for suffix in [
        " - topic",
        " official artist channel",
        " official channel",
        " official",
        " vevo",
    ] {
        if lower.ends_with(suffix) {
            let cut = s.len().saturating_sub(suffix.len());
            s.truncate(cut);
            break;
        }
    }
    s.trim().to_string()
}

fn is_official_channel_label(raw: &str) -> bool {
    let lower = raw.trim().to_lowercase();
    lower.ends_with("- topic")
        || lower.ends_with(" vevo")
        || lower.ends_with(" official")
        || lower.ends_with(" official channel")
        || lower.ends_with(" official artist channel")
}

pub fn split_artists(raw: &str) -> Vec<String> {
    ARTIST_WORD_SPLIT_RE
        .split(raw)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

// Extracts featured artists embedded in titles such as "(feat. X)" or "ft. Y".
fn extract_title_artists(title: &str) -> Vec<String> {
    let mut out = Vec::new();
    for caps in FEAT_IN_TITLE_RE.captures_iter(title) {
        if let Some(m) = caps.get(1).or_else(|| caps.get(2)) {
            for a in split_artists(m.as_str()) {
                if !a.is_empty() {
                    out.push(a);
                }
            }
        }
    }
    out
}

pub(crate) fn primary_artist(artist_str: &str) -> &str {
    let trimmed = artist_str.trim();
    match ARTIST_WORD_SPLIT_RE.find(trimmed) {
        Some(m) if m.start() > 0 => trimmed[..m.start()].trim(),
        _ => trimmed,
    }
}

fn is_cjk_char(c: char) -> bool {
    matches!(
        c as u32,
        0x3040..=0x30FF | // Hiragana & Katakana
        0x3400..=0x4DBF | // CJK Extension A
        0x4E00..=0x9FFF | // CJK Unified Ideographs
        0xAC00..=0xD7AF | // Hangul Syllables
        0xF900..=0xFAFF   // CJK Compatibility Ideographs
    )
}

fn cjk_char_similarity(a: &str, b: &str) -> f32 {
    let ca: Vec<char> = a.chars().filter(|c| !c.is_whitespace()).collect();
    let cb: Vec<char> = b.chars().filter(|c| !c.is_whitespace()).collect();
    if ca.is_empty() || cb.is_empty() {
        return 0.0;
    }
    if ca.len() >= 2 && cb.len() >= 2 {
        let ba: HashSet<(char, char)> = ca.windows(2).map(|w| (w[0], w[1])).collect();
        let bb: HashSet<(char, char)> = cb.windows(2).map(|w| (w[0], w[1])).collect();
        let inter = ba.intersection(&bb).count() as f32;
        let union = ba.union(&bb).count() as f32;
        let min_len = ba.len().min(bb.len()) as f32;
        let jaccard = inter / union;
        let containment = inter / min_len;
        (0.60 * jaccard + 0.40 * containment).clamp(0.0, 1.0)
    } else {
        let sa: HashSet<char> = ca.into_iter().collect();
        let sb: HashSet<char> = cb.into_iter().collect();
        let inter = sa.intersection(&sb).count() as f32;
        let min_len = sa.len().min(sb.len()) as f32;
        (inter / min_len).clamp(0.0, 1.0)
    }
}

fn dice_bigram_similarity(a: &str, b: &str) -> f32 {
    let ca: Vec<char> = a.chars().collect();
    let cb: Vec<char> = b.chars().collect();
    if ca.len() < 2 || cb.len() < 2 {
        return 0.0;
    }
    let ba: HashSet<(char, char)> = ca.windows(2).map(|w| (w[0], w[1])).collect();
    let bb: HashSet<(char, char)> = cb.windows(2).map(|w| (w[0], w[1])).collect();
    let inter = ba.intersection(&bb).count() as f32;
    (2.0 * inter / (ba.len() + bb.len()) as f32).clamp(0.0, 1.0)
}

fn normalized_levenshtein(a: &str, b: &str) -> f32 {
    let ca: Vec<char> = a.chars().collect();
    let cb: Vec<char> = b.chars().collect();
    let (n, m) = (ca.len(), cb.len());
    if n == 0 || m == 0 {
        return 0.0;
    }
    let mut prev: Vec<usize> = (0..=m).collect();
    let mut curr = vec![0usize; m + 1];
    for i in 1..=n {
        curr[0] = i;
        for j in 1..=m {
            let cost = usize::from(ca[i - 1] != cb[j - 1]);
            curr[j] = (prev[j] + 1).min(curr[j - 1] + 1).min(prev[j - 1] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    1.0 - (prev[m] as f32 / n.max(m) as f32)
}

fn base_token_similarity(fa: &str, fb: &str) -> f32 {
    if fa.is_empty() || fb.is_empty() {
        return 0.0;
    }
    if fa == fb {
        return 1.0;
    }
    let ta: HashSet<&str> = fa.split_whitespace().collect();
    let tb: HashSet<&str> = fb.split_whitespace().collect();
    if ta.is_empty() || tb.is_empty() {
        return 0.0;
    }
    let inter = ta.intersection(&tb).count() as f32;
    let union = ta.union(&tb).count() as f32;
    let jaccard = inter / union;
    let min_len = ta.len().min(tb.len()) as f32;
    let containment = inter / min_len;
    let mut score = 0.65 * jaccard + 0.35 * containment;
    let short_chars = fa.chars().count().min(fb.chars().count());
    let short_len = fa.len().min(fb.len());
    let long_len = fa.len().max(fb.len()).max(1);
    // guard containment boost so short titles like "Run" never match "Runaway"
    if short_chars >= 5 && short_len * 100 / long_len >= 60 && (fa.contains(fb) || fb.contains(fa)) {
        score = score.max(0.72);
    }
    if fa.chars().any(is_cjk_char) || fb.chars().any(is_cjk_char) {
        score = score.max(cjk_char_similarity(fa, fb));
    }
    score.clamp(0.0, 1.0)
}

pub fn token_similarity(a: &str, b: &str) -> f32 {
    let fa = fold_phrase(a);
    let fb = fold_phrase(b);
    let mut best = base_token_similarity(&fa, &fb);
    if best >= 0.99 {
        return 1.0;
    }
    // Exact spaceless folded match catches Latin spacing splits like "Jungkook" vs "Jung Kook" safely.
    let raw_sa: String = fa.chars().filter(|c| !c.is_whitespace()).collect();
    let raw_sb: String = fb.chars().filter(|c| !c.is_whitespace()).collect();
    if raw_sa.chars().count() >= 5 && raw_sa == raw_sb {
        return 1.0;
    }
    if has_non_latin_script(a) || has_non_latin_script(b) {
        // Traditional <-> Simplified / Shinjitai CJK folding
        let ca = fold_phrase(&fold_cjk_variants(a));
        let cb = fold_phrase(&fold_cjk_variants(b));
        best = best.max(base_token_similarity(&ca, &cb));

        // Cross-script romanized token similarity (Hangul -> RR, Kana -> Hepburn, Cyrillic -> Latin)
        let ra = fold_phrase(&transliterate_for_matching(a));
        let rb = fold_phrase(&transliterate_for_matching(b));
        best = best.max(base_token_similarity(&ra, &rb));

        // Spaceless folded romanized similarity for Korean/Japanese spacing mismatches (e.g. "밤양갱" vs "Bam Yang Gang")
        let sa: String = ra.chars().filter(|c| !c.is_whitespace()).collect();
        let sb: String = rb.chars().filter(|c| !c.is_whitespace()).collect();
        let min_chars = sa.chars().count().min(sb.chars().count());
        let max_chars = sa.chars().count().max(sb.chars().count()).max(1);
        if min_chars >= 5 && min_chars * 100 / max_chars >= 65 {
            if sa == sb {
                best = 1.0;
            } else {
                let dice = dice_bigram_similarity(&sa, &sb);
                let lev = normalized_levenshtein(&sa, &sb);
                let fused = 0.55 * dice + 0.45 * lev;
                if fused >= 0.72 {
                    best = best.max(fused);
                }
            }
        }
    }
    best.clamp(0.0, 1.0)
}

fn contains_folded_phrase(padded_hay: &str, phrase: &str) -> bool {
    let needle = fold_phrase(phrase);
    if needle.is_empty() {
        return false;
    }
    padded_hay.contains(&format!(" {needle} "))
}

const VERSION_BUCKETS: &[(VersionKind, &[&str])] = &[
    (VersionKind::Remix, &["remix", "ban phoi", "vinahouse", "nonstop", "dj mix", "club mix", "bootleg", "vip", "dub", "mashup", "edit"]),
    (VersionKind::Live, &["live", "concert", "tour", "stage", "unplugged", "truc tiep", "hat live", "san khau", "tiny desk", "fancam", "sessions", "mtv"]),
    (VersionKind::Instrumental, &["instrumental", "inst", "nhac khong loi", "khong loi", "nhac nen", "minus one", "playback", "beat goc", "beat nhac"]),
    (VersionKind::Karaoke, &["karaoke", "tone nam", "tone nu", "beat karaoke"]),
    (VersionKind::Acoustic, &["acoustic", "dem dan", "ban acoustic", "stripped"]),
    (VersionKind::Cover, &["cover", "hat lai", "parody", "tribute"]),
    (VersionKind::Slowed, &["slowed", "ban cham", "chopped", "screwed"]),
    (VersionKind::Reverb, &["reverb"]),
    (VersionKind::SpedUp, &["sped up", "speed up", "nightcore", "tua nhanh", "ban nhanh"]),
    (VersionKind::Lofi, &["lofi", "lo fi"]),
    (VersionKind::ArrVariant, &["piano version", "guitar version", "ban piano", "ban guitar", "orchestral", "8 bit", "music box"]),
    (VersionKind::Acapella, &["a cappella", "acapella"]),
    (VersionKind::Extended, &["extended", "1 hour", "1 gio", "loop"]),
    (VersionKind::EightD, &["8d", "16d"]),
    (VersionKind::LangJapanese, &["japanese", "tieng nhat", "jp ver"]),
    (VersionKind::LangKorean, &["korean", "tieng han", "kr ver"]),
    (VersionKind::LangEnglish, &["english", "tieng anh", "en ver"]),
    (VersionKind::LangChinese, &["chinese", "tieng trung", "cn ver"]),
    (VersionKind::NonTrackNoise, &["reaction", "vietsub", "engsub", "teaser", "trailer", "behind the scenes", "making of", "amv", "mmv", "dance practice", "lyric", "lyrics", "nhac chuong", "ringtone", "full album", "cut", "doan cat"]),
];

fn detect_versions(meta: &str) -> HashSet<VersionKind> {
    let folded = fold_phrase(meta);
    let cleaned = folded.replace("radio edit", " ");
    let padded = format!(" {cleaned} ");
    let mut out = HashSet::new();
    for (kind, phrases) in VERSION_BUCKETS {
        if phrases.iter().any(|p| contains_folded_phrase(&padded, p)) {
            out.insert(*kind);
        }
    }
    out
}

pub fn version_signature(track: &SpotifyTrack) -> String {
    let meta = format!("{} {}", track.title, track.album);
    let set = detect_versions(&meta);
    let mut tags: Vec<&'static str> = set
        .into_iter()
        .filter(|k| *k != VersionKind::NonTrackNoise)
        .map(|k| match k {
            VersionKind::Remix => "remix",
            VersionKind::Live => "live",
            VersionKind::Instrumental => "inst",
            VersionKind::Karaoke => "kara",
            VersionKind::Acoustic => "acou",
            VersionKind::Cover => "cov",
            VersionKind::Slowed => "slow",
            VersionKind::Reverb => "rev",
            VersionKind::SpedUp => "sped",
            VersionKind::Lofi => "lofi",
            VersionKind::ArrVariant => "arr",
            VersionKind::Acapella => "acap",
            VersionKind::Extended => "ext",
            VersionKind::EightD => "8d",
            VersionKind::LangJapanese => "ja",
            VersionKind::LangKorean => "ko",
            VersionKind::LangEnglish => "en",
            VersionKind::LangChinese => "zh",
            VersionKind::NonTrackNoise => "",
        })
        .collect();
    tags.sort_unstable();
    tags.join(",")
}

fn split_bilingual_segments(title: &str) -> Vec<&str> {
    if !title.contains('|') && !title.contains('｜') && !title.contains(" / ") {
        return Vec::new();
    }
    let mut out = Vec::new();
    for part in title.split(['|', '｜']) {
        for sub in part.split(" / ") {
            let trimmed = sub
                .trim()
                .trim_matches(|c| matches!(c, '【' | '】' | '「' | '」' | '（' | '）'));
            if !trimmed.is_empty() {
                out.push(trimmed);
            }
        }
    }
    out
}

pub fn evaluate_candidate(track: &SpotifyTrack, candidate: &SongItem) -> ScoreBreakdown {
    let clean_sp = core_title_for_similarity(&track.title);
    let clean_cand = core_title_for_similarity(&candidate.title);
    let raw_title_sim = token_similarity(&track.title, &candidate.title);
    let clean_title_sim = token_similarity(&clean_sp, &clean_cand);
    let mut title_sim = raw_title_sim.max(clean_title_sim);

    // Bilingual titles like "【漫步香港1999】｜Wandering in Hong Kong" or "アイドル / Idol"
    for seg in split_bilingual_segments(&track.title) {
        title_sim = title_sim.max(token_similarity(seg, &candidate.title));
        title_sim = title_sim.max(token_similarity(seg, &clean_cand));
    }
    for seg in split_bilingual_segments(&candidate.title) {
        title_sim = title_sim.max(token_similarity(&track.title, seg));
        title_sim = title_sim.max(token_similarity(&clean_sp, seg));
    }

    let mut sp_artists = split_artists(&track.artist);
    for feat in extract_title_artists(&track.title) {
        if !sp_artists.iter().any(|existing| existing.eq_ignore_ascii_case(&feat)) {
            sp_artists.push(feat);
        }
    }
    let sp_full_artist = track.artist.trim();
    let yt_raw_artists: Vec<&str> = candidate.artists.iter().map(|a| a.name.trim()).filter(|s| !s.is_empty()).collect();
    let yt_clean_artists: Vec<String> = yt_raw_artists
        .iter()
        .flat_map(|s| {
            let stripped = strip_channel_suffix(s);
            let mut parts = split_artists(&stripped);
            if parts.len() > 1 {
                parts.push(stripped);
            }
            parts
        })
        .collect();

    let mut artist_sim = if sp_artists.is_empty() && sp_full_artist.is_empty() {
        0.5
    } else {
        let primary_sp = sp_artists.first().map(String::as_str).unwrap_or(sp_full_artist);
        let mut primary_sim = yt_clean_artists
            .iter()
            .map(|yt| token_similarity(primary_sp, yt))
            .fold(0.0f32, f32::max);
        // Preserve exact duo/band matches like "Above & Beyond" without letting a solo guest match "Artist A, Guest B"
        if !sp_full_artist.is_empty() {
            let full_sim = yt_clean_artists
                .iter()
                .filter(|yt| yt.contains('&') || yt.contains('＆') || yt.contains('×') || yt.contains('+'))
                .map(|yt| token_similarity(sp_full_artist, yt))
                .fold(0.0f32, f32::max);
            if full_sim >= 0.85 {
                primary_sim = primary_sim.max(full_sim);
            }
            if yt_clean_artists.len() >= 2 {
                let yt_joined = yt_clean_artists.join(" & ");
                let joined_sim = token_similarity(sp_full_artist, &yt_joined);
                if joined_sim >= 0.85 {
                    primary_sim = primary_sim.max(joined_sim);
                }
            }
        }
        let mut any_sim = primary_sim;
        for sp in sp_artists.iter().skip(1) {
            for yt in &yt_clean_artists {
                any_sim = any_sim.max(token_similarity(sp, yt));
            }
        }
        0.75 * primary_sim + 0.25 * any_sim
    };

    // Video titles frequently encode "Artist - Title" while the uploader channel differs
    if artist_sim < 0.60 && (!sp_artists.is_empty() || !sp_full_artist.is_empty()) {
        if let Some((left, right)) = candidate.title.split_once(" - ") {
            let left_parts = split_artists(left);
            let mut left_artist = sp_artists
                .iter()
                .flat_map(|sp| left_parts.iter().map(move |lp| token_similarity(sp, lp)))
                .fold(0.0f32, f32::max);
            if !sp_full_artist.is_empty() {
                left_artist = left_artist.max(token_similarity(sp_full_artist, left));
            }
            let right_title = token_similarity(&clean_sp, &normalize_title(right));
            if left_artist >= 0.60 && right_title >= 0.45 {
                artist_sim = artist_sim.max(left_artist);
                title_sim = title_sim.max(right_title);
            }
        }
    }

    let is_atv = candidate.music_video_type.as_deref() == Some("MUSIC_VIDEO_TYPE_ATV")
        || (candidate.music_video_type.is_none() && !candidate.is_video());
    let is_omv = candidate.music_video_type.as_deref() == Some("MUSIC_VIDEO_TYPE_OMV");
    let is_ugc = candidate.music_video_type.as_deref() == Some("MUSIC_VIDEO_TYPE_UGC");

    let has_matching_artist_id = candidate.artists.iter().any(|a| {
        if a.id.is_none() {
            return false;
        }
        let cleaned = strip_channel_suffix(&a.name);
        sp_artists.iter().any(|sp| token_similarity(sp, &cleaned) >= 0.75)
            || (!sp_full_artist.is_empty() && token_similarity(sp_full_artist, &cleaned) >= 0.75)
    });
    let has_official_suffix = yt_raw_artists.iter().any(|raw| {
        if !is_official_channel_label(raw) {
            return false;
        }
        let cleaned = strip_channel_suffix(raw);
        sp_artists.iter().any(|sp| token_similarity(sp, &cleaned) >= 0.75)
            || (!sp_full_artist.is_empty() && token_similarity(sp_full_artist, &cleaned) >= 0.75)
    });
    let is_official_channel = has_matching_artist_id || has_official_suffix;

    let cand_album = candidate.album.as_ref().map(|a| a.name.as_str()).unwrap_or("");
    let album_sim = if !track.album.is_empty() && !cand_album.is_empty() {
        token_similarity(&track.album, cand_album)
    } else {
        0.0
    };

    let sp_meta = format!("{} {}", track.title, track.album);
    let cand_meta = format!("{} {}", candidate.title, cand_album);
    let sp_versions = detect_versions(&sp_meta);
    let cand_versions = detect_versions(&cand_meta);
    let both_slowed = sp_versions.contains(&VersionKind::Slowed) && cand_versions.contains(&VersionKind::Slowed);

    let mut version_conflicts = Vec::new();
    for (kind, _) in VERSION_BUCKETS {
        if *kind == VersionKind::Reverb && both_slowed {
            continue;
        }
        let in_sp = sp_versions.contains(kind);
        let in_cand = cand_versions.contains(kind);
        if *kind == VersionKind::NonTrackNoise {
            if in_cand && !in_sp {
                version_conflicts.push(*kind);
            }
        } else if in_sp != in_cand {
            version_conflicts.push(*kind);
        }
    }

    let duration_diff_ms = candidate
        .duration
        .filter(|d| *d > 0)
        .filter(|_| track.duration_ms > 0)
        .map(|secs| (track.duration_ms - secs * 1000).abs());
    let cand_longer = candidate
        .duration
        .filter(|d| *d > 0)
        .filter(|_| track.duration_ms > 0)
        .is_some_and(|secs| secs * 1000 >= track.duration_ms);

    let strong_mv_candidate = (is_omv || (candidate.is_video() && is_official_channel))
        && title_sim >= 0.82
        && artist_sim >= 0.80
        && version_conflicts.is_empty()
        && cand_longer;

    let duration_score = match duration_diff_ms {
        Some(diff_ms) if strong_mv_candidate => {
            if diff_ms <= 3_000 {
                1.0
            } else if diff_ms <= 8_000 {
                0.75
            } else if diff_ms <= 25_000 {
                0.55
            } else if diff_ms <= 60_000 {
                0.25
            } else if diff_ms <= 90_000 {
                0.0
            } else {
                -0.60
            }
        }
        Some(diff_ms) => {
            if diff_ms <= 3_000 {
                1.0
            } else if diff_ms <= 8_000 {
                0.60
            } else if diff_ms <= 20_000 {
                0.10
            } else if diff_ms <= 60_000 {
                -0.30
            } else {
                -1.0
            }
        }
        None => 0.15,
    };

    if title_sim < MIN_TITLE_SIM {
        return ScoreBreakdown {
            score: 0.0,
            title_sim,
            artist_sim,
            album_sim,
            duration_score,
            duration_diff_ms,
            version_conflicts,
            is_atv,
            is_omv,
            is_ugc,
            is_official_channel,
            isrc_matched: false,
            tentative_isrc_only: false,
        };
    }

    let album_score = if album_sim >= 0.70 { 0.05 } else { 0.0 };

    let mut upload_score = if is_atv {
        0.07
    } else if is_omv && artist_sim >= 0.75 {
        0.02
    } else if is_ugc {
        if artist_sim >= 0.85 && has_matching_artist_id {
            -0.04
        } else {
            -0.16
        }
    } else {
        0.0
    };
    if is_official_channel {
        upload_score += 0.04;
    }
    if candidate.is_video()
        && duration_diff_ms.is_some_and(|d| d > 12_000)
        && !(is_omv && cand_longer && duration_diff_ms.is_some_and(|d| d <= 60_000))
    {
        upload_score -= 0.12;
    }
    let sp_artist_padded = format!(" {} ", fold_phrase(&track.artist));
    let has_reuploader_channel = yt_raw_artists.iter().any(|raw| {
        let padded = format!(" {} ", fold_phrase(raw));
        REUPLOADER_CHANNEL_WORDS
            .iter()
            .any(|w| contains_folded_phrase(&padded, w) && !contains_folded_phrase(&sp_artist_padded, w))
    });
    if has_reuploader_channel {
        upload_score -= 0.18;
    }
    let has_cjk_brackets = |s: &str| s.contains('【') || s.contains('「');
    if has_cjk_brackets(&candidate.title) && !has_cjk_brackets(&track.title) {
        upload_score -= 0.10;
    }

    let version_penalty = version_conflicts.len() as f32 * VERSION_PENALTY;
    let artist_mismatch = if (!sp_artists.is_empty() || !sp_full_artist.is_empty()) && artist_sim < 0.25 {
        ARTIST_MISMATCH_PENALTY
    } else {
        0.0
    };

    let score = 0.50 * title_sim + 0.25 * artist_sim + 0.25 * duration_score + album_score + upload_score - version_penalty - artist_mismatch;

    ScoreBreakdown {
        score,
        title_sim,
        artist_sim,
        album_sim,
        duration_score,
        duration_diff_ms,
        version_conflicts,
        is_atv,
        is_omv,
        is_ugc,
        is_official_channel,
        isrc_matched: false,
        tentative_isrc_only: false,
    }
}

pub fn score_candidate(track: &SpotifyTrack, candidate: &SongItem) -> f32 {
    evaluate_candidate(track, candidate).score
}

fn has_weak_title(bd: &ScoreBreakdown) -> bool {
    // youtube often adds a translation to a title, everything else then fits too well to doubt it
    bd.title_sim < SURE_TITLE_SIM && bd.score < ACCEPT_SONGS_FAST && !bd.isrc_matched
}

pub fn review_reason(bd: &ScoreBreakdown) -> String {
    if !bd.version_conflicts.is_empty() {
        "Version mismatch — check remix, live, or cover".into()
    } else if bd.tentative_isrc_only {
        "ISRC matched with different title — verify version".into()
    } else if bd.duration_diff_ms.is_some_and(|d| d > 20_000) {
        "Duration differs significantly — verify version".into()
    } else if bd.artist_sim < 0.40 {
        "Artist mismatch — verify uploader".into()
    } else if bd.is_ugc && !bd.is_official_channel {
        "Matched video or fan upload — verify audio".into()
    } else if has_weak_title(bd) {
        "Title similarity is low — verify version".into()
    } else {
        "Low confidence match — verify version".into()
    }
}

#[derive(Clone, Debug)]
struct PoolEntry {
    song: SongItem,
    breakdown: ScoreBreakdown,
    text_hits: usize,
    isrc_hit: bool,
}

#[derive(Default)]
pub(crate) struct EnsemblePool {
    entries: HashMap<String, PoolEntry>,
}

impl EnsemblePool {
    pub(crate) fn insert_items(&mut self, track: &SpotifyTrack, items: &[YTItem], from_isrc: bool) {
        let mut seen_this_batch = HashSet::new();
        for item in items {
            let YTItem::Song(song) = item else { continue };
            if !seen_this_batch.insert(song.id.clone()) {
                continue;
            }
            if let Some(existing) = self.entries.get_mut(&song.id) {
                if from_isrc {
                    existing.isrc_hit = true;
                    existing.breakdown.isrc_matched = true;
                } else {
                    existing.text_hits += 1;
                }
            } else {
                let mut bd = evaluate_candidate(track, song);
                if from_isrc {
                    bd.isrc_matched = true;
                }
                self.entries.insert(
                    song.id.clone(),
                    PoolEntry {
                        song: song.clone(),
                        breakdown: bd,
                        text_hits: usize::from(!from_isrc),
                        isrc_hit: from_isrc,
                    },
                );
            }
        }
    }

    pub(crate) fn best_winner(&self) -> Option<(SongItem, ScoreBreakdown)> {
        self.ranked().into_iter().next()
    }

    pub(crate) fn ranked(&self) -> Vec<(SongItem, ScoreBreakdown)> {
        let mut scored: Vec<(SongItem, ScoreBreakdown)> = self
            .entries
            .values()
            .map(|e| {
                let mut bd = e.breakdown.clone();
                if bd.title_sim >= MIN_TITLE_SIM {
                    if e.isrc_hit && e.text_hits > 0 {
                        bd.score += 0.05;
                    } else if e.text_hits >= 2 {
                        bd.score += 0.03;
                    }
                }
                (e.song.clone(), bd)
            })
            .collect();
        scored.sort_by(|a, b| {
            b.1.score
                .partial_cmp(&a.1.score)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        scored
    }
}

pub fn select_ensemble_winner(track: &SpotifyTrack, batches: &[(&[YTItem], bool)]) -> Option<(SongItem, ScoreBreakdown)> {
    let mut pool = EnsemblePool::default();
    for (items, from_isrc) in batches {
        pool.insert_items(track, items, *from_isrc);
    }
    pool.best_winner()
}

pub fn build_search_queries(track: &SpotifyTrack) -> Vec<(String, &'static str)> {
    let mut queries: Vec<(String, &'static str)> = Vec::new();
    let mut seen_songs_q: HashSet<String> = HashSet::new();

    let primary = primary_artist(&track.artist);
    let clean_title = normalize_title(&track.title);
    let push_unique = |list: &mut Vec<(String, &'static str)>, seen: &mut HashSet<String>, q: String, filter: &'static str| {
        let trimmed = q.trim().to_string();
        let key = fold_phrase(&trimmed);
        if !key.is_empty() && seen.insert(key) {
            list.push((trimmed, filter));
        }
    };

    // 1. Primary cleaned songs query
    let primary_query = format!("{clean_title} {primary}").trim().to_string();
    push_unique(&mut queries, &mut seen_songs_q, primary_query.clone(), "songs");

    // 2. Romanized songs query for CJK / Hangul / Cyrillic tracks
    if has_non_latin_script(&track.title) || has_non_latin_script(&track.artist) {
        let rom_title = fold_phrase(&transliterate_for_matching(&clean_title));
        let rom_artist = fold_phrase(&transliterate_for_matching(primary));
        let rom_query = format!("{rom_title} {rom_artist}").trim().to_string();
        push_unique(&mut queries, &mut seen_songs_q, rom_query, "songs");
    }

    // 3. Enriched raw query with second artist or album
    let artists = split_artists(&track.artist);
    let extra = if artists.len() >= 2 {
        artists[1].as_str()
    } else if !track.album.is_empty() {
        track.album.as_str()
    } else {
        ""
    };
    let enriched = format!("{} {primary} {extra}", track.title).trim().to_string();
    push_unique(&mut queries, &mut seen_songs_q, enriched, "songs");

    // 4. Video fallback query
    queries.push((primary_query, "videos"));
    queries
}

// Evaluates ISRC search results with a strict corroboration gate to prevent unrelated ATV hijacks
// (e.g. YouTube returning "Dame Tu Cosita" with a 1s duration match on an unindexed ISRC).
pub(crate) fn evaluate_isrc_results(
    track: &SpotifyTrack,
    items: &[YTItem],
) -> (Option<(SongItem, ScoreBreakdown)>, Option<(SongItem, ScoreBreakdown)>) {
    let mut best_verified: Option<(SongItem, ScoreBreakdown)> = None;
    let mut tentative_atv: Option<(SongItem, ScoreBreakdown)> = None;

    for item in items {
        let YTItem::Song(song) = item else { continue };
        let mut bd = evaluate_candidate(track, song);
        bd.isrc_matched = true;
        let dur_ok_4s = bd.duration_diff_ms.is_none_or(|d| d <= 4_000);
        let corroborated = bd.title_sim >= 0.38 || bd.artist_sim >= 0.45 || bd.album_sim >= 0.65;

        if bd.is_atv && dur_ok_4s && bd.version_conflicts.is_empty() && corroborated {
            bd.score = bd.score.max(0.92).min(0.98);
            if best_verified.as_ref().is_none_or(|(_, prev)| bd.score > prev.score) {
                best_verified = Some((song.clone(), bd));
            }
            continue;
        }
        if bd.score >= ACCEPT_ISRC_CORROBORATED
            && bd.title_sim >= MIN_TITLE_SIM
            && bd.artist_sim >= 0.45
            && bd.version_conflicts.is_empty()
        {
            if best_verified.as_ref().is_none_or(|(_, prev)| bd.score > prev.score) {
                best_verified = Some((song.clone(), bd));
            }
            continue;
        }

        // Only keep an uncorroborated ATV as a tentative last resort when the ISRC returned a tiny, specific set
        if items.len() <= 3
            && bd.is_atv
            && bd.duration_diff_ms.is_some_and(|d| d <= 3_000)
            && bd.version_conflicts.is_empty()
            && tentative_atv.is_none()
        {
            bd.tentative_isrc_only = true;
            bd.score = TENTATIVE_ISRC_CONFIDENCE;
            tentative_atv = Some((song.clone(), bd));
        }
    }

    (best_verified, tentative_atv)
}

pub(crate) fn make_matched(song: SongItem, confidence: f32) -> MatchedTrack {
    MatchedTrack {
        video_id: song.id.clone(),
        song,
        confidence,
        pinned: false,
        matched_at: now_unix(),
    }
}

fn outcome_from_pair(song: SongItem, bd: ScoreBreakdown, alternatives: Vec<SongItem>) -> MatchOutcome {
    let confidence = bd.score.clamp(0.0, 1.0);
    let doubtful = bd.tentative_isrc_only || confidence < LOW_CONFIDENCE_THRESHOLD || has_weak_title(&bd);
    let reason = if doubtful || !bd.version_conflicts.is_empty() {
        Some(review_reason(&bd))
    } else {
        None
    };
    MatchOutcome {
        matched: make_matched(song, confidence),
        breakdown: bd,
        review_reason: reason,
        alternatives,
    }
}

fn collect_alternatives(pool: &EnsemblePool, winner_id: &str) -> Vec<SongItem> {
    pool.ranked()
        .into_iter()
        .filter(|(s, bd)| s.id != winner_id && bd.title_sim >= MIN_TITLE_SIM)
        .take(5)
        .map(|(s, _)| s)
        .collect()
}

// Paces fallback tiers and surfaces 403/429 immediately so remaining tiers don't fan out requests.
// Any other failure is kept, a song must not count as missing because one request went wrong.
async fn search_fallback_tier(
    innertube: &InnerTube,
    query: &str,
    filter: &str,
    failed: &mut Option<String>,
) -> Result<Option<SearchResult>, String> {
    tokio::time::sleep(TIER_FALLBACK_PACING).await;
    match innertube.search(query, filter).await {
        Ok(res) => Ok(Some(res)),
        Err(e) if InnerTube::is_rate_limit_or_block_error(&e) => Err(e),
        Err(e) => {
            *failed = Some(e);
            Ok(None)
        }
    }
}

// Runs Tier 1.5 (verified ISRC) and Tiers 2–4 (multi-query ensemble) without touching persistent stores.
pub async fn match_track_detailed(innertube: &InnerTube, track: &SpotifyTrack) -> Result<Option<MatchOutcome>, String> {
    let mut pool = EnsemblePool::default();
    let mut tentative_isrc: Option<(SongItem, ScoreBreakdown)> = None;
    let mut did_search = false;
    let mut failed: Option<String> = None;

    // Tier 1.5: verified ISRC lookup before text search
    if let Some(isrc) = track.isrc.as_deref().and_then(normalize_isrc) {
        did_search = true;
        let isrc_res = innertube.search(&isrc, "songs").await?;
        pool.insert_items(track, &isrc_res.items, true);
        let (verified, tentative) = evaluate_isrc_results(track, &isrc_res.items);
        if let Some((song, bd)) = verified {
            let alts = collect_alternatives(&pool, &song.id);
            return Ok(Some(outcome_from_pair(song, bd, alts)));
        }
        tentative_isrc = tentative;
    }

    let queries = build_search_queries(track);
    for (idx, (q, filter)) in queries.iter().enumerate() {
        let res = if !did_search {
            did_search = true;
            Some(innertube.search(q, filter).await?)
        } else if *filter == "videos" {
            if pool.best_winner().is_some_and(|(_, b)| b.score >= ACCEPT_SONGS_PRIMARY && !has_weak_title(&b)) {
                break;
            }
            search_fallback_tier(innertube, q, filter, &mut failed).await?
        } else if idx >= 2 {
            let cur_best = pool.best_winner().map(|(_, b)| b.score).unwrap_or(0.0);
            if cur_best >= 0.78 {
                continue;
            }
            search_fallback_tier(innertube, q, filter, &mut failed).await?
        } else {
            search_fallback_tier(innertube, q, filter, &mut failed).await?
        };

        if let Some(r) = res {
            pool.insert_items(track, &r.items, false);
            if *filter == "songs" && idx == 0 {
                if let Some((song, bd)) = pool.best_winner() {
                    if bd.score >= ACCEPT_SONGS_FAST && bd.is_atv && bd.version_conflicts.is_empty() {
                        let alts = collect_alternatives(&pool, &song.id);
                        return Ok(Some(outcome_from_pair(song, bd, alts)));
                    }
                }
            }
        }
    }

    if let Some((song, bd)) = pool.best_winner() {
        let bar = if song.is_video() { ACCEPT_VIDEOS } else { ACCEPT_FALLBACK_BEST };
        if bd.score >= ACCEPT_SONGS_PRIMARY || (!song.is_video() && bd.score >= bar) || (song.is_video() && bd.score >= ACCEPT_VIDEOS) {
            let alts = collect_alternatives(&pool, &song.id);
            return Ok(Some(outcome_from_pair(song, bd, alts)));
        }
    }

    if let Some((song, bd)) = tentative_isrc {
        let alts = collect_alternatives(&pool, &song.id);
        return Ok(Some(outcome_from_pair(song, bd, alts)));
    }

    failed.map_or(Ok(None), Err)
}

pub async fn match_track_uncached(innertube: &InnerTube, track: &SpotifyTrack) -> Result<Option<MatchedTrack>, String> {
    Ok(match_track_detailed(innertube, track).await?.map(|o| o.matched))
}

// other uploads of a song that can't be played any more, best first. nobody is asked before one of them plays in its
// place, so only what is surely the same recording counts
pub async fn find_stand_ins(innertube: &InnerTube, track: &SpotifyTrack, gone: &[String]) -> Result<Vec<SongItem>, String> {
    let Some(found) = match_track_detailed(innertube, track).await? else { return Ok(Vec::new()) };
    Ok(stand_ins(track, std::iter::once(found.matched.song).chain(found.alternatives), gone))
}

fn stand_ins(track: &SpotifyTrack, found: impl Iterator<Item = SongItem>, gone: &[String]) -> Vec<SongItem> {
    found
        .filter(|song| !gone.contains(&song.id))
        .filter(|song| {
            let bd = evaluate_candidate(track, song);
            let same_length = bd.duration_diff_ms.is_none_or(|off| off.abs() <= STAND_IN_LENGTH_OFF_MS);
            same_length && bd.score >= LOW_CONFIDENCE_THRESHOLD && bd.version_conflicts.is_empty() && !has_weak_title(&bd)
        })
        .collect()
}

pub async fn find_candidates(innertube: &InnerTube, track: &UnmatchedTrack) -> Vec<SongItem> {
    let probe = SpotifyTrack {
        source_id: track.source_id.clone(),
        title: track.title.clone(),
        artist: track.artist.clone(),
        album: track.album.clone(),
        duration_ms: track.duration_ms,
        added_at_ms: None,
        isrc: track.isrc.clone(),
        cover_url: track.cover_url.clone(),
    };
    let queries = build_search_queries(&probe);
    let songs_q = queries
        .first()
        .map(|(q, _)| q.clone())
        .unwrap_or_else(|| format!("{} {}", track.title, primary_artist(&track.artist)));
    let rom_q = queries
        .iter()
        .skip(1)
        .find(|(_, f)| *f == "songs")
        .map(|(q, _)| q.clone());

    let (isrc_res, songs_res, rom_res, videos_res) = tokio::join!(
        async {
            match probe.isrc.as_deref().and_then(normalize_isrc) {
                Some(isrc) => innertube.search(&isrc, "songs").await.ok(),
                None => None,
            }
        },
        innertube.search(&songs_q, "songs"),
        async {
            match rom_q {
                Some(q) => innertube.search(&q, "songs").await.ok(),
                None => None,
            }
        },
        innertube.search(&songs_q, "videos"),
    );

    let mut pool = EnsemblePool::default();
    if let Some(res) = isrc_res {
        pool.insert_items(&probe, &res.items, true);
    }
    if let Ok(res) = songs_res {
        pool.insert_items(&probe, &res.items, false);
    }
    if let Some(res) = rom_res {
        pool.insert_items(&probe, &res.items, false);
    }
    if let Ok(res) = videos_res {
        pool.insert_items(&probe, &res.items, false);
    }

    pool.ranked().into_iter().take(5).map(|(s, _)| s).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::youtube::models::ArtistRef;

    fn upload(id: &str, title: &str, artist: &str, secs: i64) -> SongItem {
        let artists = vec![ArtistRef { name: artist.into(), id: None }];
        SongItem { id: id.into(), title: title.into(), artists, duration: Some(secs), ..Default::default() }
    }

    #[test]
    fn only_the_same_recording_stands_in_for_a_song_that_is_gone() {
        let track = SpotifyTrack { title: "Numb".into(), artist: "Linkin Park".into(), duration_ms: 187_000, ..Default::default() };
        let found = [
            upload("gone", "Numb", "Linkin Park", 187),
            upload("same", "Numb", "Linkin Park", 186),
            upload("live", "Numb (Live)", "Linkin Park", 190),
            upload("other", "Faint", "Linkin Park", 162),
            upload("mashup", "Numb / Encore", "Jay-Z, Linkin Park", 206),
            upload("cover", "Numb", "Someone Else", 240),
        ];
        let ids: Vec<String> = stand_ins(&track, found.into_iter(), &["gone".to_string()]).into_iter().map(|s| s.id).collect();
        assert_eq!(ids, ["same"]);
    }
}
