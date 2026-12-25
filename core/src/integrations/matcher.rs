// Shared 5-tier track matching, normalization, scoring, and candidate lookup across sync integrations.

use crate::youtube::innertube::InnerTube;
use crate::youtube::models::{SearchResult, SongItem, YTItem};
use crate::youtube::search::{fold_phrase, has_whole_word, SYNC_VERSION_WORDS};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::sync::OnceLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const MIN_TITLE_SIM: f32 = 0.45;
const ACCEPT_SONGS_PRIMARY: f32 = 0.66;
const ACCEPT_ISRC: f32 = 0.55;
const ACCEPT_VIDEOS: f32 = 0.75;
const ACCEPT_FALLBACK_BEST: f32 = 0.58;
pub const LOW_CONFIDENCE_THRESHOLD: f32 = 0.74;
const TIER_FALLBACK_PACING: Duration = Duration::from_millis(220);
const VERSION_PENALTY: f32 = 0.30;
const ARTIST_MISMATCH_PENALTY: f32 = 0.45;

const LIVE_ALBUM_WORDS: &[&str] = &["live", "concert", "tour", "unplugged", "sessions", "mtv"];

fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SpotifyTrack {
    pub source_id: String,
    pub title: String,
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


#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchedTrack {
    pub video_id: String,
    pub song: SongItem,
    pub confidence: f32,
    #[serde(default)]
    pub pinned: bool,
    pub matched_at: i64,
}


#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnmatchedTrack {
    pub source_id: String,
    pub title: String,
    pub artist: String,
    #[serde(default)]
    pub album: String,
    #[serde(default)]
    pub duration_ms: i64,
    pub reason: String,
    #[serde(default)]
    pub target_playlist_id: Option<String>,
    #[serde(default)]
    pub cover_url: Option<String>,
}


// --- 5-Tier TrackMatcher ---

pub fn normalize_title(raw: &str) -> String {
    static PAREN_RE: OnceLock<Regex> = OnceLock::new();
    static CJK_BRACKET_RE: OnceLock<Regex> = OnceLock::new();
    static DASH_RE: OnceLock<Regex> = OnceLock::new();
    let paren_re = PAREN_RE.get_or_init(|| {
        Regex::new(r"(?i)\s*[\(\[](?:feat\.?|ft\.?|featuring|remaster(?:ed)?|mono|stereo|single|album|deluxe|bonus|explicit|clean|radio|official|lyric|music video)[^\)\]]*[\)\]]").unwrap()
    });
    let cjk_bracket_re = CJK_BRACKET_RE.get_or_init(|| Regex::new(r"【[^】]*】|（[^）]*）").unwrap());
    let dash_re = DASH_RE.get_or_init(|| {
        Regex::new(r"(?i)\s+-\s+(?:remaster(?:ed)?(?:\s+\d{4})?|single(?:\s+version)?|radio\s+edit|album\s+version|explicit|clean|mono|stereo|bonus\s+track|deluxe.*|\d{4}\s+remaster.*)$").unwrap()
    });
    let stripped = paren_re.replace_all(raw, " ");
    let stripped = cjk_bracket_re.replace_all(&stripped, " ");
    let stripped = dash_re.replace_all(&stripped, " ");
    let cleaned = fold_phrase(&stripped);
    if cleaned.is_empty() { fold_phrase(raw) } else { cleaned }
}

fn is_cjk_char(c: char) -> bool {
    matches!(c as u32,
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

fn token_similarity(a: &str, b: &str) -> f32 {
    let fa = fold_phrase(a);
    let fb = fold_phrase(b);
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
    if short_chars >= 5 && short_len * 100 / long_len >= 60 && (fa.contains(&fb) || fb.contains(&fa)) {
        score = score.max(0.72);
    }
    if fa.chars().any(is_cjk_char) || fb.chars().any(is_cjk_char) {
        score = score.max(cjk_char_similarity(&fa, &fb));
    }
    score.clamp(0.0, 1.0)
}

pub(crate) fn primary_artist(artist_str: &str) -> &str {
    artist_str.split(',').next().map(str::trim).unwrap_or(artist_str).trim()
}

pub fn score_candidate(track: &SpotifyTrack, candidate: &SongItem) -> f32 {
    let raw_title_sim = token_similarity(&track.title, &candidate.title);
    let clean_title_sim = token_similarity(&normalize_title(&track.title), &normalize_title(&candidate.title));
    let mut title_sim = raw_title_sim.max(clean_title_sim);

    // bilingual titles such as "【漫步香港1999】｜Wandering in Hong Kong" often match one segment on YouTube
    if track.title.contains('|') || track.title.contains('｜') {
        for part in track.title.split(['|', '｜']) {
            let trimmed = part.trim().trim_matches(|c| matches!(c, '【' | '】' | '「' | '」' | '（' | '）'));
            if !trimmed.is_empty() {
                title_sim = title_sim.max(token_similarity(trimmed, &candidate.title));
                title_sim = title_sim.max(token_similarity(trimmed, &normalize_title(&candidate.title)));
            }
        }
    }

    let sp_artists: Vec<&str> = track.artist.split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
    let yt_artists: Vec<&str> = candidate.artists.iter().map(|a| a.name.trim()).filter(|s| !s.is_empty()).collect();
    let mut artist_sim = if sp_artists.is_empty() {
        0.5
    } else {
        // weight primary artist strongly so matching only a featured guest cannot pass off another song
        let primary_sim = yt_artists
            .iter()
            .map(|yt| token_similarity(sp_artists[0], yt))
            .fold(0.0f32, f32::max);
        let mut any_sim = primary_sim;
        for sp in &sp_artists[1..] {
            for yt in &yt_artists {
                any_sim = any_sim.max(token_similarity(sp, yt));
            }
        }
        0.75 * primary_sim + 0.25 * any_sim
    };

    // video titles frequently encode "Artist - Title" while the uploader channel differs
    if artist_sim < 0.60 && !sp_artists.is_empty() {
        if let Some((left, right)) = candidate.title.split_once(" - ") {
            let left_artist = sp_artists.iter().map(|sp| token_similarity(sp, left)).fold(0.0f32, f32::max);
            let right_title = token_similarity(&normalize_title(&track.title), &normalize_title(right));
            if left_artist >= 0.60 && right_title >= 0.45 {
                artist_sim = artist_sim.max(left_artist);
                title_sim = title_sim.max(right_title);
            }
        }
    }

    if title_sim < MIN_TITLE_SIM {
        return 0.0;
    }

    let duration_diff_ms = candidate
        .duration
        .filter(|d| *d > 0)
        .filter(|_| track.duration_ms > 0)
        .map(|secs| (track.duration_ms - secs * 1000).abs());
    let duration_score = match duration_diff_ms {
        Some(diff_ms) => {
            if diff_ms <= 3_000 {
                1.0
            } else if diff_ms <= 8_000 {
                0.6
            } else if diff_ms <= 20_000 {
                0.1
            } else if diff_ms <= 60_000 {
                -0.3
            } else {
                -1.0
            }
        }
        None => 0.15,
    };

    let cand_album = candidate.album.as_ref().map(|a| a.name.as_str()).unwrap_or("");
    let sp_meta = format!("{} {}", track.title, track.album);
    let cand_meta = format!("{} {}", candidate.title, cand_album);
    let mut album_score = 0.0f32;
    if !track.album.is_empty() && !cand_album.is_empty() && token_similarity(&track.album, cand_album) >= 0.70 {
        album_score += 0.05;
    }
    if !cand_album.is_empty()
        && LIVE_ALBUM_WORDS.iter().any(|w| has_whole_word(cand_album, w))
        && !LIVE_ALBUM_WORDS.iter().any(|w| has_whole_word(&sp_meta, w))
    {
        album_score -= 0.30;
    }

    let mut upload_score = match candidate.music_video_type.as_deref() {
        Some("MUSIC_VIDEO_TYPE_ATV") => 0.05,
        Some("MUSIC_VIDEO_TYPE_UGC") => -0.14,
        None if !candidate.is_video() => 0.05,
        _ => 0.0,
    };
    if candidate.is_video() && duration_diff_ms.is_some_and(|d| d > 12_000) {
        upload_score -= 0.12;
    }
    let has_cjk_brackets = |s: &str| s.contains('【') || s.contains('「');
    if has_cjk_brackets(&candidate.title) && !has_cjk_brackets(&track.title) {
        upload_score -= 0.10;
    }

    let both_slowed = (has_whole_word(&track.title, "slowed") || has_whole_word(&track.album, "slowed"))
        && has_whole_word(&cand_meta, "slowed");
    let mut version_penalty = 0.0f32;
    for word in SYNC_VERSION_WORDS {
        // avoid rejecting "want u - slowed + reverb" when YouTube labels it simply "(slowed)"
        if both_slowed && *word == "reverb" {
            continue;
        }
        let in_sp = has_whole_word(&track.title, word) || has_whole_word(&track.album, word);
        let in_cand = has_whole_word(&cand_meta, word);
        if in_sp != in_cand {
            version_penalty += VERSION_PENALTY;
        }
    }

    let artist_mismatch = if !sp_artists.is_empty() && artist_sim < 0.25 { ARTIST_MISMATCH_PENALTY } else { 0.0 };

    0.50 * title_sim + 0.25 * artist_sim + 0.25 * duration_score + album_score + upload_score - version_penalty - artist_mismatch
}

fn best_scored(track: &SpotifyTrack, items: &[YTItem]) -> Option<(SongItem, f32)> {
    let mut best: Option<(SongItem, f32)> = None;
    for item in items {
        if let YTItem::Song(song) = item {
            let s = score_candidate(track, song);
            if best.as_ref().is_none_or(|(_, prev)| s > *prev) {
                best = Some((song.clone(), s));
            }
        }
    }
    best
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

// Paces fallback tiers and surfaces 403/429 immediately so remaining tiers don't fan out requests
async fn search_fallback_tier(innertube: &InnerTube, query: &str, filter: &str) -> Result<Option<SearchResult>, String> {
    tokio::time::sleep(TIER_FALLBACK_PACING).await;
    match innertube.search(query, filter).await {
        Ok(res) => Ok(Some(res)),
        Err(e) if InnerTube::is_rate_limit_or_block_error(&e) => Err(e),
        Err(_) => Ok(None),
    }
}

// runs Tiers 2–5 of track matching without reading or writing any integration store
pub async fn match_track_uncached(innertube: &InnerTube, track: &SpotifyTrack) -> Result<Option<MatchedTrack>, String> {
    let artist = primary_artist(&track.artist);
    let clean_title = normalize_title(&track.title);
    let primary_query = format!("{clean_title} {artist}").trim().to_string();
    let mut best_overall: Option<(SongItem, f32)> = None;

    // Tier 2: primary songs query
    let primary_res = innertube.search(&primary_query, "songs").await?;
    if let Some((song, score)) = best_scored(track, &primary_res.items) {
        if score >= ACCEPT_SONGS_PRIMARY {
            return Ok(Some(make_matched(song, score)));
        }
        best_overall = Some((song, score));
    }

    // Tier 3: ISRC songs lookup (great for CJK / Korean / Vietnamese cross-script titles)
    if let Some(isrc) = track.isrc.as_deref().filter(|s| s.len() >= 10) {
        if let Some(isrc_res) = search_fallback_tier(innertube, isrc, "songs").await? {
            if let Some((song, score)) = best_scored(track, &isrc_res.items) {
                if score >= ACCEPT_ISRC {
                    return Ok(Some(make_matched(song, score)));
                }
                if best_overall.as_ref().is_none_or(|(_, prev)| score > *prev) {
                    best_overall = Some((song, score));
                }
            }
            if track.duration_ms > 0 {
                let atv_matches: Vec<SongItem> = isrc_res
                    .items
                    .into_iter()
                    .filter_map(|it| match it {
                        YTItem::Song(s) => Some(s),
                        _ => None,
                    })
                    .filter(|s| {
                        s.music_video_type.as_deref() == Some("MUSIC_VIDEO_TYPE_ATV")
                            && s.duration.is_some_and(|d| (d * 1000 - track.duration_ms).abs() <= 5_000)
                    })
                    .collect();
                if let Some(first_atv) = atv_matches.into_iter().next() {
                    return Ok(Some(make_matched(first_atv, 0.85)));
                }
            }
        }
    }

    // Tier 4: fallback songs query with raw title + album
    let raw_query = if !track.album.is_empty() {
        format!("{} {} {}", track.title, artist, track.album)
    } else {
        format!("{} {}", track.title, artist)
    }
    .trim()
    .to_string();
    if fold_phrase(&raw_query) != fold_phrase(&primary_query) {
        if let Some(fb_res) = search_fallback_tier(innertube, &raw_query, "songs").await? {
            if let Some((song, score)) = best_scored(track, &fb_res.items) {
                if score >= ACCEPT_SONGS_PRIMARY {
                    return Ok(Some(make_matched(song, score)));
                }
                if best_overall.as_ref().is_none_or(|(_, prev)| score > *prev) {
                    best_overall = Some((song, score));
                }
            }
        }
    }

    // Tier 5: video fallback (higher bar) or relaxed best songs candidate
    if let Some(vid_res) = search_fallback_tier(innertube, &primary_query, "videos").await? {
        if let Some((song, score)) = best_scored(track, &vid_res.items) {
            if score >= ACCEPT_VIDEOS {
                return Ok(Some(make_matched(song, score)));
            }
        }
    }

    if let Some((song, score)) = best_overall {
        if score >= ACCEPT_FALLBACK_BEST {
            return Ok(Some(make_matched(song, score)));
        }
    }

    Ok(None)
}

// returns Ok(Some((matched, cache_hit))) | Ok(None) | Err(youtube_error)

pub async fn find_candidates(innertube: &InnerTube, track: &UnmatchedTrack) -> Vec<SongItem> {
    let query = format!("{} {}", track.title, primary_artist(&track.artist)).trim().to_string();
    let probe = SpotifyTrack {
        source_id: track.source_id.clone(),
        title: track.title.clone(),
        artist: track.artist.clone(),
        album: track.album.clone(),
        duration_ms: track.duration_ms,
        added_at_ms: None,
        isrc: None,
        cover_url: track.cover_url.clone(),
    };
    let (songs_res, videos_res) = tokio::join!(innertube.search(&query, "songs"), innertube.search(&query, "videos"));
    let mut seen = HashSet::new();
    let mut scored: Vec<(SongItem, f32)> = Vec::new();
    for res in [songs_res, videos_res].into_iter().flatten() {
        for item in res.items {
            if let YTItem::Song(song) = item {
                if seen.insert(song.id.clone()) {
                    let s = score_candidate(&probe, &song);
                    scored.push((song, s));
                }
            }
        }
    }
    scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    scored.into_iter().take(5).map(|(s, _)| s).collect()
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::youtube::models::{AlbumRef, ArtistRef};

    fn sample_song(id: &str, title: &str, artist: &str, album: Option<&str>, duration: i64, mv_type: Option<&str>) -> SongItem {
        SongItem {
            id: id.into(),
            title: title.into(),
            artists: vec![ArtistRef { name: artist.into(), id: None }],
            album: album.map(|a| AlbumRef { id: String::new(), name: a.into() }),
            duration: Some(duration),
            thumbnail: String::new(),
            explicit: false,
            music_video_type: mv_type.map(str::to_string),
            source: None,
        }
    }

    #[test]
    fn scorer_prefers_atv_over_ugc_and_penalizes_wrong_versions() {
        let track = SpotifyTrack {
            source_id: "t1".into(),
            title: "Alive".into(),
            artist: "Pearl Jam".into(),
            album: "Ten".into(),
            duration_ms: 340_000,
            added_at_ms: None,
            isrc: None,
            cover_url: None,
        };
        let atv = sample_song("a1", "Alive", "Pearl Jam", Some("Ten"), 340, Some("MUSIC_VIDEO_TYPE_ATV"));
        let ugc = sample_song("u1", "Alive", "Pearl Jam", Some("Ten"), 340, Some("MUSIC_VIDEO_TYPE_UGC"));
        let remix = sample_song("r1", "Alive (Remix)", "Pearl Jam", Some("Ten"), 340, Some("MUSIC_VIDEO_TYPE_ATV"));
        let live_album = sample_song("l1", "Alive", "Pearl Jam", Some("MTV Unplugged Live"), 340, Some("MUSIC_VIDEO_TYPE_ATV"));
        let wrong_artist = sample_song("w1", "Alive", "Completely Different", Some("Other"), 340, Some("MUSIC_VIDEO_TYPE_ATV"));

        let s_atv = score_candidate(&track, &atv);
        let s_ugc = score_candidate(&track, &ugc);
        let s_remix = score_candidate(&track, &remix);
        let s_live = score_candidate(&track, &live_album);
        let s_wrong = score_candidate(&track, &wrong_artist);

        // "Alive" must NOT trigger the whole-word "live" penalty
        assert!(s_atv > 0.95, "expected high ATV score for Alive, got {s_atv}");
        assert!(s_atv > s_ugc, "ATV should beat UGC");
        assert!(s_remix < s_atv - 0.25, "Remix should be penalized");
        assert!(s_live < s_atv - 0.25, "Live album should be penalized");
        assert!(s_wrong < 0.50, "Wrong artist should fail threshold, got {s_wrong}");
    }


    #[test]
    fn scorer_handles_cjk_bilingual_brackets_and_slowed_reverb() {
        // CJK unspaced titles share character bigrams
        assert!(token_similarity("希望雨能下不停", "希望雨能下不停 完整版") >= 0.70);

        // Fullwidth bracket + bilingual pipe title matches English segment
        let bilingual = SpotifyTrack {
            source_id: "c1".into(),
            title: "【漫步香港1999】｜Wandering in Hong Kong".into(),
            artist: "xingying".into(),
            album: String::new(),
            duration_ms: 195_000,
            added_at_ms: None,
            isrc: None,
            cover_url: None,
        };
        let cand = sample_song("yt1", "Wandering in Hong Kong", "xingying", None, 195, Some("MUSIC_VIDEO_TYPE_ATV"));
        assert!(score_candidate(&bilingual, &cand) >= ACCEPT_SONGS_PRIMARY);

        // Both slowed: omitting "reverb" on YouTube does not penalize it below acceptance
        let slowed = SpotifyTrack {
            source_id: "s1".into(),
            title: "want u - slowed + reverb".into(),
            artist: "noevdv".into(),
            album: String::new(),
            duration_ms: 160_000,
            added_at_ms: None,
            isrc: None,
            cover_url: None,
        };
        let yt_slowed = sample_song("yt2", "want u (slowed)", "noevdv", None, 160, Some("MUSIC_VIDEO_TYPE_ATV"));
        assert!(score_candidate(&slowed, &yt_slowed) >= ACCEPT_SONGS_PRIMARY);
    }


    #[test]
    fn scorer_rejects_short_substrings_wrong_primary_artist_and_variants() {
        let short_track = SpotifyTrack {
            source_id: "r1".into(),
            title: "Run".into(),
            artist: "Joji".into(),
            album: String::new(),
            duration_ms: 195_000,
            added_at_ms: None,
            isrc: None,
            cover_url: None,
        };
        let wrong_long = sample_song("yt_runaway", "Runaway", "Joji", None, 195, Some("MUSIC_VIDEO_TYPE_ATV"));
        assert!(score_candidate(&short_track, &wrong_long) < ACCEPT_SONGS_PRIMARY);

        let guest_mismatch = SpotifyTrack {
            source_id: "g1".into(),
            title: "Midnight".into(),
            artist: "Artist A, Guest B".into(),
            album: String::new(),
            duration_ms: 200_000,
            added_at_ms: None,
            isrc: None,
            cover_url: None,
        };
        let only_guest = sample_song("yt_guest", "Midnight", "Guest B", None, 200, Some("MUSIC_VIDEO_TYPE_ATV"));
        let right_primary = sample_song("yt_prim", "Midnight", "Artist A", None, 200, Some("MUSIC_VIDEO_TYPE_ATV"));
        assert!(score_candidate(&guest_mismatch, &right_primary) > score_candidate(&guest_mismatch, &only_guest) + 0.10);

        for variant_title in [
            "Run (Vietsub)",
            "Run (Reaction)",
            "Run (Cover)",
            "Run (Live)",
            "Run (Remix)",
            "Run (Teaser)",
        ] {
            let cand = sample_song("yt_v", variant_title, "Joji", None, 195, Some("MUSIC_VIDEO_TYPE_ATV"));
            assert!(
                score_candidate(&short_track, &cand) < ACCEPT_SONGS_PRIMARY,
                "expected {variant_title} to be rejected"
            );
        }

        let ugc_bad_dur = sample_song("yt_ugc", "Run", "Joji", None, 230, Some("MUSIC_VIDEO_TYPE_UGC"));
        assert!(score_candidate(&short_track, &ugc_bad_dur) < ACCEPT_VIDEOS);
    }
}
