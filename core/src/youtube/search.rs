// search accuracy helpers for ranking top results, scoring popularity, folding accents and parsing pasted youtube links

use crate::youtube::models::{SongItem, YTItem};
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

// what a pasted youtube or youtube music url points to
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ParsedYouTubeUrl {
    Video(String),
    Artist(String),
    Album(String),
    Playlist(String),
}

// one search candidate paired with youtube order and any popularity count parsed from its subtitle
#[derive(Clone, Debug)]
pub struct Candidate {
    pub item: YTItem,
    pub order: usize,
    pub from_card: bool,
    pub popularity: u64,
}

// edition and noise words penalized unless the listener typed them in the query
pub const VARIANT_WORDS: &[&str] = &[
    "video",
    "mv",
    "official",
    "live",
    "remix",
    "cover",
    "karaoke",
    "sped",
    "slowed",
    "reverb",
    "nightcore",
    "acoustic",
    "instrumental",
    "8d",
    "mashup",
    "reaction",
    "lyrics",
    "lyric",
    "concert",
    "tour",
    "tiktok",
    "mmv",
    "amv",
    "parody",
    "tribute",
    "lullaby",
    "piano",
    "guitar",
    "drum",
    "bass",
    "hour",
    "loop",
    "edit",
    "extended",
    "clean",
    "radio",
    "demo",
    "unplugged",
];

// shared version/noise phrases checked on whole words across track sync and music video scoring
pub const SYNC_VERSION_WORDS: &[&str] = &[
    "remix",
    "live",
    "instrumental",
    "inst",
    "acoustic",
    "karaoke",
    "cover",
    "sped up",
    "slowed",
    "nightcore",
    "reverb",
    "8d",
    "stage",
    "concert",
    "extended",
    "japanese",
    "korean",
    "english",
    "chinese",
    "stripped",
    "orchestral",
    "unplugged",
    "a cappella",
    "acapella",
    "mashup",
    "bootleg",
    "edit",
    "vip",
    "dub",
    "lofi",
    "lo fi",
    "8 bit",
    "piano version",
    "guitar version",
    "reaction",
    "vietsub",
    "engsub",
    "teaser",
    "trailer",
    "behind the scenes",
    "making of",
    "amv",
    "mmv",
    "lyric",
    "lyrics",
    "fancam",
    "dance practice",
];

// matches whole words/phrases after folding accents so "live" never matches "alive" or "deliver"
pub fn has_whole_word(haystack: &str, phrase: &str) -> bool {
    let hay = fold_phrase(haystack);
    let needle = fold_phrase(phrase);
    if hay.is_empty() || needle.is_empty() {
        return false;
    }
    let padded_hay = format!(" {hay} ");
    let padded_needle = format!(" {needle} ");
    padded_hay.contains(&padded_needle)
}

// words that mean the listener specifically asked for a music video rather than studio audio
const VIDEO_INTENT_WORDS: &[&str] = &["video", "mv", "live", "concert", "tour", "performance", "clip", "session", "tiny", "desk", "colors", "vevo", "mmv", "amv", "reaction"];

// folds accents and punctuation into lowercase search tokens while preserving cjk, hangul and other scripts
pub fn search_words(raw: &str) -> Vec<String> {
    let mut folded = String::with_capacity(raw.len());
    for ch in raw.chars() {
        for lc in ch.to_lowercase() {
            match fold_latin(lc) {
                Some(ascii) => folded.push_str(ascii),
                None if lc.is_alphanumeric() => folded.push(lc),
                None => folded.push(' '),
            }
        }
    }
    folded.split_whitespace().map(str::to_string).collect()
}

// joins folded tokens with single spaces for exact comparison
pub fn fold_phrase(raw: &str) -> String {
    search_words(raw).join(" ")
}

static GUESTS_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\s*[(（\[]\s*(?:feat\b|ft\b|featuring\b|with\s|cùng với\s|mit\s|合作演出)[^)）\]]*[)）\]]").unwrap());

// the title without "(feat. someone)", which youtube writes in the listener's language and no other service knows that way
pub fn without_guests(title: &str) -> String {
    GUESTS_RE.replace_all(title, "").trim().to_string()
}

// strips bracketed suffixes like official video or remastered so core titles compare cleanly
pub fn core_title_words(raw: &str) -> Vec<String> {
    let mut cleaned = raw.to_string();
    for (open, close) in [('(', ')'), ('[', ']'), ('【', '】'), ('「', '」')] {
        while let (Some(a), Some(b)) = (cleaned.find(open), cleaned.find(close)) {
            if b > a {
                cleaned.replace_range(a..b + close.len_utf8(), " ");
            } else {
                break;
            }
        }
    }
    search_words(&cleaned)
}

fn fold_latin(c: char) -> Option<&'static str> {
    match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą'
        | 'ạ' | 'ả' | 'ấ' | 'ầ' | 'ẩ' | 'ẫ' | 'ậ' | 'ắ' | 'ằ' | 'ẳ' | 'ẵ' | 'ặ' => Some("a"),
        'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => Some("c"),
        'ď' | 'đ' => Some("d"),
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě'
        | 'ẹ' | 'ẻ' | 'ẽ' | 'ế' | 'ề' | 'ể' | 'ễ' | 'ệ' => Some("e"),
        'ĝ' | 'ğ' | 'ġ' | 'ģ' => Some("g"),
        'ĥ' | 'ħ' => Some("h"),
        'ì' | 'í' | 'î' | 'ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' | 'ỉ' | 'ị' => Some("i"),
        'ĵ' => Some("j"),
        'ķ' => Some("k"),
        'ĺ' | 'ļ' | 'ľ' | 'ŀ' | 'ł' => Some("l"),
        'ñ' | 'ń' | 'ņ' | 'ň' => Some("n"),
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ŏ' | 'ő'
        | 'ọ' | 'ỏ' | 'ố' | 'ồ' | 'ổ' | 'ỗ' | 'ộ' | 'ơ' | 'ớ' | 'ờ' | 'ở' | 'ỡ' | 'ợ' => Some("o"),
        'ŕ' | 'ŗ' | 'ř' => Some("r"),
        'ś' | 'ŝ' | 'ş' | 'š' => Some("s"),
        'ß' => Some("ss"),
        'ţ' | 'ť' | 'ŧ' => Some("t"),
        'ù' | 'ú' | 'û' | 'ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų'
        | 'ụ' | 'ủ' | 'ư' | 'ứ' | 'ừ' | 'ử' | 'ữ' | 'ự' => Some("u"),
        'ŵ' => Some("w"),
        'ý' | 'ÿ' | 'ŷ' | 'ỳ' | 'ỵ' | 'ỷ' | 'ỹ' => Some("y"),
        'ź' | 'ż' | 'ž' => Some("z"),
        'æ' => Some("ae"),
        'œ' => Some("oe"),
        _ => None,
    }
}

// parses youtube subtitle counts like 3.7b plays, 248m monthly audience, 51m views or 4 subscribers
pub fn parse_popularity(text: &str) -> Option<u64> {
    let lower = text.to_lowercase();
    let is_metric = lower.contains("play")
        || lower.contains("view")
        || lower.contains("audience")
        || lower.contains("listener")
        || lower.contains("subscriber");
    if !is_metric {
        return None;
    }
    let token = lower.split_whitespace().next()?;
    let trimmed = token.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '.' && c != ',');
    if trimmed.is_empty() {
        return None;
    }
    let (num_part, mult) = match trimmed.chars().last()? {
        'b' => (&trimmed[..trimmed.len() - 1], 1_000_000_000.0),
        'm' => (&trimmed[..trimmed.len() - 1], 1_000_000.0),
        'k' => (&trimmed[..trimmed.len() - 1], 1_000.0),
        _ => (trimmed, 1.0),
    };
    let clean = num_part.replace(',', "");
    let value: f64 = clean.parse().ok()?;
    if !value.is_finite() || value < 0.0 {
        return None;
    }
    Some((value * mult).round() as u64)
}

// returns true for youtube metadata tokens that should never be treated as an artist name
pub fn is_meta_token(text: &str) -> bool {
    let t = text.trim();
    if t.is_empty() {
        return true;
    }
    let lower = t.to_lowercase();
    if matches!(
        lower.as_str(),
        "song" | "video" | "episode" | "podcast" | "single" | "album" | "ep" | "artist" | "playlist" | "profile"
    ) {
        return true;
    }
    if parse_popularity(t).is_some() {
        return true;
    }
    if lower.ends_with(" songs") || lower.ends_with(" song") || lower.ends_with(" tracks") {
        return true;
    }
    // plain 4 digit release year
    if t.len() == 4 && t.chars().all(|c| c.is_ascii_digit()) {
        return true;
    }
    // plain duration like 3 56 or 1 02 10
    crate::youtube::renderers::parsed_duration(t).is_some()
}

// picks the single best top result across all search candidates, preferring official audio over music videos unless video was requested
pub fn pick_top_result(candidates: &[Candidate], query: &str) -> Option<YTItem> {
    if candidates.is_empty() {
        return None;
    }
    let q_words = search_words(query);
    if q_words.is_empty() {
        return candidates.first().map(|c| c.item.clone());
    }
    let q_phrase = q_words.join(" ");
    let q_set: HashSet<&str> = q_words.iter().map(String::as_str).collect();
    let wants_video = q_words.iter().any(|w| VIDEO_INTENT_WORDS.contains(&w.as_str()));
    let wants_album = q_set.contains("album") || q_set.contains("ep") || q_set.contains("soundtrack") || q_set.contains("ost");
    let wants_playlist = q_set.contains("playlist") || q_set.contains("mix");

    // an exact artist match wins right away when youtube placed it near the top or it has a real audience
    if !wants_video && !wants_album && !wants_playlist {
        let exact_artist = candidates
            .iter()
            .filter(|c| matches!(c.item, YTItem::Artist(_)))
            .filter(|c| fold_phrase(c.item.title()) == q_phrase)
            .filter(|c| c.from_card || c.order <= 3 || c.popularity >= 10_000)
            .max_by_key(|c| (c.from_card, c.popularity, usize::MAX - c.order));
        if let Some(artist) = exact_artist {
            return Some(artist.item.clone());
        }
    }

    let best = candidates.iter().max_by_key(|c| {
        let s = score_candidate(c, &q_words, &q_phrase, &q_set, wants_video, wants_album, wants_playlist);
        (s, c.popularity, usize::MAX - c.order)
    })?;

    // when a music video wins on a normal song query, swap to its official studio audio companion when present
    if !wants_video {
        if let YTItem::Song(vid) = &best.item {
            if vid.is_video() {
                if let Some(studio) = find_studio_companion(candidates, vid, &q_set) {
                    return Some(studio);
                }
            }
        }
    }

    Some(best.item.clone())
}

fn same_artist(a: &SongItem, b: &SongItem) -> bool {
    for aa in &a.artists {
        for ba in &b.artists {
            if aa.id.is_some() && aa.id == ba.id {
                return true;
            }
            let an = fold_phrase(&aa.name);
            let bn = fold_phrase(&ba.name);
            if !an.is_empty() && an == bn {
                return true;
            }
        }
    }
    false
}

// pairs a bilingual or official music video with its studio audio counterpart by the same artist
fn find_studio_companion(candidates: &[Candidate], vid: &SongItem, q_set: &HashSet<&str>) -> Option<YTItem> {
    let vid_phrase = fold_phrase(&vid.title);
    let vid_words: HashSet<String> = search_words(&vid.title).into_iter().collect();
    candidates
        .iter()
        .filter(|c| match &c.item {
            YTItem::Song(s) if !s.is_video() && same_artist(s, vid) => {
                let sw = search_words(&s.title);
                let has_unwanted_variant = sw.iter().any(|w| VARIANT_WORDS.contains(&w.as_str()) && !q_set.contains(w.as_str()));
                if has_unwanted_variant {
                    return false;
                }
                let sp = fold_phrase(&s.title);
                !sp.is_empty() && (vid_phrase.contains(&sp) || sw.iter().any(|w| vid_words.contains(w)))
            }
            _ => false,
        })
        .max_by_key(|c| (c.popularity, usize::MAX - c.order))
        .map(|c| c.item.clone())
}

// checks whether two songs represent the same track edition so explicit and clean duplicates do not repeat under top result
pub fn is_same_song_edition(a: &YTItem, b: &YTItem) -> bool {
    match (a, b) {
        (YTItem::Song(sa), YTItem::Song(sb)) => {
            sa.is_video() == sb.is_video()
                && fold_phrase(&sa.title) == fold_phrase(&sb.title)
                && !sa.artists.is_empty()
                && fold_phrase(&sa.artist_names()) == fold_phrase(&sb.artist_names())
        }
        _ => false,
    }
}

// scores one candidate for relevance, official audio quality, popularity and youtube order
pub fn score_candidate(
    c: &Candidate,
    q_words: &[String],
    q_phrase: &str,
    q_set: &HashSet<&str>,
    wants_video: bool,
    wants_album: bool,
    wants_playlist: bool,
) -> i64 {
    let raw_title = c.item.title();
    let title_words = search_words(raw_title);
    let core_words = core_title_words(raw_title);
    let title_phrase = title_words.join(" ");
    let core_phrase = core_words.join(" ");

    let credit_words: Vec<String> = match &c.item {
        YTItem::Song(s) => s.artists.iter().flat_map(|a| search_words(&a.name)).collect(),
        YTItem::Album(a) => a.artists.iter().flat_map(|ar| search_words(&ar.name)).collect(),
        YTItem::Playlist(p) => p.author.as_deref().map(search_words).unwrap_or_default(),
        YTItem::Artist(_) => Vec::new(),
    };
    let album_words: Vec<String> = match &c.item {
        YTItem::Song(s) => s.album.as_ref().map(|a| search_words(&a.name)).unwrap_or_default(),
        _ => Vec::new(),
    };

    let mut known: HashSet<&str> = HashSet::new();
    for w in &title_words {
        known.insert(w.as_str());
    }
    for w in &credit_words {
        known.insert(w.as_str());
    }

    let mut matched = 0usize;
    let mut prefix_matched = 0usize;
    for qw in q_words {
        if known.contains(qw.as_str()) {
            matched += 1;
        } else if known.iter().any(|k| k.starts_with(qw.as_str()) || (qw.len() >= 4 && qw.starts_with(k))) {
            prefix_matched += 1;
        } else if album_words.iter().any(|a| a == qw) {
            prefix_matched += 1;
        }
    }

    let total = q_words.len().max(1) as i64;
    let mut score: i64 = (matched as i64 * 120 + prefix_matched as i64 * 60) / total;

    if matched == q_words.len() {
        score += 55;
    }

    // exact title or title plus artist match
    if title_phrase == q_phrase {
        score += 140;
    } else if !core_phrase.is_empty() && core_phrase == q_phrase {
        score += 105;
    } else if !title_phrase.is_empty() && (title_phrase.starts_with(q_phrase) || q_phrase.starts_with(&title_phrase)) {
        score += 45;
    }

    // song plus artist query like blinding lights the weeknd or cruel summer taylor
    let title_hits = q_words.iter().filter(|w| title_words.contains(w)).count();
    let credit_hits = q_words.iter().filter(|w| credit_words.contains(w)).count();
    if title_hits > 0 && credit_hits > 0 && matched == q_words.len() {
        score += 85;
    }

    // kind and official studio audio preference
    match &c.item {
        YTItem::Song(s) => {
            let is_atv = s.music_video_type.as_deref() == Some("MUSIC_VIDEO_TYPE_ATV");
            let is_omv = s.music_video_type.as_deref() == Some("MUSIC_VIDEO_TYPE_OMV");
            let is_ugc = s.music_video_type.as_deref() == Some("MUSIC_VIDEO_TYPE_UGC");
            if wants_video {
                if is_omv {
                    score += 55;
                } else if is_ugc {
                    score += 15;
                }
            } else if is_atv {
                score += 65;
            } else if is_omv {
                score -= 25;
            } else if is_ugc {
                score -= 75;
            }
            // penalize unrequested covers, remixes, live, karaoke, sped up or fan uploads
            for tw in &title_words {
                if VARIANT_WORDS.contains(&tw.as_str()) && !q_set.contains(tw.as_str()) {
                    score -= 32;
                }
            }
            for cw in &credit_words {
                if matches!(cw.as_str(), "karaoke" | "covers" | "tribute" | "lullaby") && !q_set.contains(cw.as_str()) {
                    score -= 50;
                }
            }
            // official studio tracks with album and duration metadata are stronger matches
            if s.album.is_some() {
                score += 8;
            }
            if s.duration.is_some() {
                score += 4;
            }
        }
        YTItem::Artist(_) => {
            if c.popularity > 0 && c.popularity < 500 && !c.from_card {
                score -= 120;
            }
            if title_phrase == q_phrase && (c.from_card || c.popularity >= 10_000) {
                score += 40;
            }
        }
        YTItem::Album(_) => {
            if wants_album {
                score += 75;
            }
        }
        YTItem::Playlist(_) => {
            if wants_playlist {
                score += 60;
            } else {
                score -= 25;
            }
        }
    }

    // logarithmic popularity bonus so 3.7b plays cleanly beats a 10k cover with the same name
    if c.popularity > 0 {
        let log_pop = (c.popularity as f64).log10().max(0.0);
        score += (log_pop * 11.0).round() as i64;
    }

    // gentle youtube rank bonus so top picks stay favored on close ties
    if c.from_card {
        score += 22;
    }
    score += (18i64 - c.order as i64).max(0);

    score
}

// reranks a list of songs using query relevance and popularity signals while keeping youtube order on ties
pub fn rank_songs(candidates: &mut Vec<Candidate>, query: &str) {
    let q_words = search_words(query);
    if q_words.is_empty() {
        return;
    }
    let q_phrase = q_words.join(" ");
    let q_set: HashSet<&str> = q_words.iter().map(String::as_str).collect();
    let wants_video = q_words.iter().any(|w| VIDEO_INTENT_WORDS.contains(&w.as_str()));
    candidates.sort_by(|a, b| {
        let sa = score_candidate(a, &q_words, &q_phrase, &q_set, wants_video, false, false);
        let sb = score_candidate(b, &q_words, &q_phrase, &q_set, wants_video, false, false);
        sb.cmp(&sa).then_with(|| b.popularity.cmp(&a.popularity)).then_with(|| a.order.cmp(&b.order))
    });
}

// merges richer album, artist, duration and explicit fields from a song result into an existing one with the same id
pub fn merge_song(dst: &mut SongItem, src: &SongItem) {
    if dst.artists.is_empty() && !src.artists.is_empty() {
        dst.artists = src.artists.clone();
    } else if dst.artists.iter().all(|a| a.id.is_none()) && src.artists.iter().any(|a| a.id.is_some()) {
        dst.artists = src.artists.clone();
    }
    if dst.album.is_none() && src.album.is_some() {
        dst.album = src.album.clone();
    }
    if dst.duration.is_none() && src.duration.is_some() {
        dst.duration = src.duration;
    }
    if !dst.explicit && src.explicit {
        dst.explicit = true;
    }
    if dst.music_video_type.is_none() && src.music_video_type.is_some() {
        dst.music_video_type = src.music_video_type.clone();
    }
    if dst.thumbnail.is_empty() && !src.thumbnail.is_empty() {
        dst.thumbnail = src.thumbnail.clone();
    }
}

// deduplicates candidates by item id, keeping the earliest order, highest popularity and richest song metadata
pub fn dedup_candidates(candidates: Vec<Candidate>) -> Vec<Candidate> {
    let mut out: Vec<Candidate> = Vec::with_capacity(candidates.len());
    let mut index: HashMap<String, usize> = HashMap::new();
    for cand in candidates {
        let key = cand.item.id().to_string();
        if key.is_empty() {
            continue;
        }
        if let Some(&pos) = index.get(&key) {
            let existing = &mut out[pos];
            existing.popularity = existing.popularity.max(cand.popularity);
            existing.from_card |= cand.from_card;
            if let (YTItem::Song(dst), YTItem::Song(src)) = (&mut existing.item, &cand.item) {
                merge_song(dst, src);
            }
        } else {
            index.insert(key, out.len());
            out.push(cand);
        }
    }
    out
}

// deduplicates a plain list of items while preserving first-seen order
pub fn dedup_items(items: Vec<YTItem>) -> Vec<YTItem> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let id = item.id().to_string();
        if !id.is_empty() && seen.insert(id) {
            out.push(item);
        }
    }
    out
}

// parses a pasted youtube or youtube music url into a direct song, artist, album or playlist target
pub fn parse_youtube_url(input: &str) -> Option<ParsedYouTubeUrl> {
    let raw = input.trim();
    if !raw.contains("youtu.be") && !raw.contains("youtube.com") {
        return None;
    }
    let normalized = if raw.starts_with("http://") || raw.starts_with("https://") {
        raw.to_string()
    } else {
        format!("https://{raw}")
    };
    let parsed = url::Url::parse(&normalized).ok()?;
    let host = parsed.host_str()?.to_lowercase();
    let is_yt = host == "youtu.be" || host == "youtube.com" || host.ends_with(".youtube.com");
    if !is_yt {
        return None;
    }

    if host == "youtu.be" {
        let id = parsed.path_segments()?.next()?.trim();
        if valid_video_id(id) {
            return Some(ParsedYouTubeUrl::Video(id.to_string()));
        }
        return None;
    }

    let query: HashMap<String, String> = parsed.query_pairs().map(|(k, v)| (k.into_owned(), v.into_owned())).collect();
    if let Some(v) = query.get("v").filter(|id| valid_video_id(id)) {
        return Some(ParsedYouTubeUrl::Video(v.clone()));
    }

    let segs: Vec<&str> = parsed.path_segments().map(|s| s.filter(|p| !p.is_empty()).collect()).unwrap_or_default();
    if segs.first() == Some(&"shorts") || segs.first() == Some(&"live") || segs.first() == Some(&"embed") {
        if let Some(id) = segs.get(1).filter(|id| valid_video_id(id)) {
            return Some(ParsedYouTubeUrl::Video((*id).to_string()));
        }
    }
    if segs.first() == Some(&"channel") {
        if let Some(cid) = segs.get(1).filter(|id| id.starts_with("UC") && id.len() >= 10) {
            return Some(ParsedYouTubeUrl::Artist((*cid).to_string()));
        }
    }
    if segs.first() == Some(&"browse") {
        if let Some(bid) = segs.get(1) {
            if bid.starts_with("MPREb_") {
                return Some(ParsedYouTubeUrl::Album((*bid).to_string()));
            }
            if bid.starts_with("UC") {
                return Some(ParsedYouTubeUrl::Artist((*bid).to_string()));
            }
            if let Some(pl) = bid.strip_prefix("VL") {
                return Some(ParsedYouTubeUrl::Playlist(pl.to_string()));
            }
        }
    }
    if let Some(list) = query.get("list").filter(|l| !l.is_empty()) {
        return Some(ParsedYouTubeUrl::Playlist(list.clone()));
    }
    None
}

fn valid_video_id(s: &str) -> bool {
    s.len() == 11 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::youtube::models::{ArtistItem, ArtistRef};

    #[test]
    fn guests_leave_the_title_in_every_language_of_the_app() {
        for title in ["Uptown Funk (feat. Bruno Mars)", "Uptown Funk (cùng với Bruno Mars)", "Uptown Funk (mit Bruno Mars)", "Uptown Funk (合作演出：Bruno Mars)"] {
            assert_eq!(without_guests(title), "Uptown Funk");
        }
        assert_eq!(without_guests("Mambo No. 5 (a Little Bit of...)"), "Mambo No. 5 (a Little Bit of...)");
        assert_eq!(without_guests("Finesse (Remix) (ft. Cardi B)"), "Finesse (Remix)");
    }

    fn song(id: &str, title: &str, artist: &str, mvt: &str) -> YTItem {
        YTItem::Song(SongItem {
            id: id.into(),
            title: title.into(),
            artists: vec![ArtistRef { name: artist.into(), id: Some("UC1".into()) }],
            album: None,
            duration: Some(200),
            thumbnail: String::new(),
            explicit: false,
            music_video_type: Some(mvt.into()),
            source: None,
        })
    }

    fn artist(id: &str, title: &str, sub: &str) -> YTItem {
        YTItem::Artist(ArtistItem {
            id: id.into(),
            title: title.into(),
            thumbnail: None,
            subtitle: Some(sub.into()),
        })
    }

    #[test]
    fn picks_official_song_over_music_video_and_tiny_artist() {
        let cands = vec![
            Candidate { item: song("vid1", "Blinding Lights (Official Video)", "The Weeknd", "MUSIC_VIDEO_TYPE_OMV"), order: 0, from_card: true, popularity: 1_000_000_000 },
            Candidate { item: song("atv1", "Blinding Lights", "The Weeknd", "MUSIC_VIDEO_TYPE_ATV"), order: 1, from_card: false, popularity: 3_700_000_000 },
            Candidate { item: song("cov1", "Blinding Lights", "Boostereo", "MUSIC_VIDEO_TYPE_ATV"), order: 2, from_card: false, popularity: 286_000 },
            Candidate { item: artist("UCsmall", "Blinding Lights", "Artist · 4 subscribers"), order: 10, from_card: false, popularity: 4 },
        ];
        let top = pick_top_result(&cands, "blinding lights").unwrap();
        assert_eq!(top.id(), "song-atv1");
    }

    #[test]
    fn picks_real_artist_for_artist_query() {
        let cands = vec![
            Candidate { item: artist("UCts", "Taylor Swift", "Artist · 424M monthly audience"), order: 0, from_card: true, popularity: 424_000_000 },
            Candidate { item: song("s1", "Cruel Summer", "Taylor Swift", "MUSIC_VIDEO_TYPE_ATV"), order: 1, from_card: false, popularity: 2_000_000_000 },
        ];
        let top = pick_top_result(&cands, "taylor swift").unwrap();
        assert_eq!(top.id(), "artist-UCts");
    }

    #[test]
    fn swaps_bilingual_music_video_to_studio_audio_companion() {
        let cands = vec![
            Candidate { item: song("vid_idol", "アイドル - Idol", "YOASOBI", "MUSIC_VIDEO_TYPE_OMV"), order: 0, from_card: true, popularity: 600_000_000 },
            Candidate { item: song("atv_idol", "アイドル", "YOASOBI", "MUSIC_VIDEO_TYPE_ATV"), order: 1, from_card: false, popularity: 800_000_000 },
            Candidate { item: song("atv_other", "夜に駆ける", "YOASOBI", "MUSIC_VIDEO_TYPE_ATV"), order: 2, from_card: false, popularity: 1_000_000_000 },
        ];
        assert_eq!(pick_top_result(&cands, "yoasobi idol").unwrap().id(), "song-atv_idol");
        assert_eq!(pick_top_result(&cands, "yoasobi idol mv").unwrap().id(), "song-vid_idol");
    }

    #[test]
    fn respects_live_or_video_intent_in_query() {
        let cands = vec![
            Candidate { item: song("atv1", "Blinding Lights", "The Weeknd", "MUSIC_VIDEO_TYPE_ATV"), order: 0, from_card: false, popularity: 3_700_000_000 },
            Candidate { item: song("live1", "Blinding Lights (Live)", "The Weeknd", "MUSIC_VIDEO_TYPE_OMV"), order: 1, from_card: false, popularity: 51_000_000 },
        ];
        let top = pick_top_result(&cands, "blinding lights live").unwrap();
        assert_eq!(top.id(), "song-live1");
    }

    #[test]
    fn merges_song_metadata_across_duplicate_candidates() {
        let sparse = YTItem::Song(SongItem {
            id: "dup1".into(),
            title: "Blinding Lights".into(),
            artists: vec![ArtistRef { name: "The Weeknd".into(), id: None }],
            album: None,
            duration: None,
            thumbnail: String::new(),
            explicit: false,
            music_video_type: Some("MUSIC_VIDEO_TYPE_ATV".into()),
            source: None,
        });
        let rich = YTItem::Song(SongItem {
            id: "dup1".into(),
            title: "Blinding Lights".into(),
            artists: vec![ArtistRef { name: "The Weeknd".into(), id: Some("UC0WP5P-ufpRfjbNrmOWwLBQ".into()) }],
            album: Some(crate::youtube::models::AlbumRef { name: "After Hours".into(), id: "MPREb_1".into() }),
            duration: Some(200),
            thumbnail: "https://example.com/art.jpg".into(),
            explicit: true,
            music_video_type: Some("MUSIC_VIDEO_TYPE_ATV".into()),
            source: None,
        });
        let merged = dedup_candidates(vec![
            Candidate { item: sparse, order: 1, from_card: false, popularity: 3_700_000_000 },
            Candidate { item: rich, order: 9, from_card: false, popularity: 3_700_000_000 },
        ]);
        assert_eq!(merged.len(), 1);
        let YTItem::Song(s) = &merged[0].item else { panic!("expected song") };
        assert_eq!(s.album.as_ref().map(|a| a.name.as_str()), Some("After Hours"));
        assert_eq!(s.duration, Some(200));
        assert!(s.explicit);
        assert_eq!(merged[0].order, 1);
    }

    #[test]
    fn folds_accents_and_parses_popularity_counts() {
        assert_eq!(fold_phrase("Beyoncé — CRAZY IN LOVE!"), "beyonce crazy in love");
        assert_eq!(parse_popularity("3.7B plays"), Some(3_700_000_000));
        assert_eq!(parse_popularity("248M monthly audience"), Some(248_000_000));
        assert_eq!(parse_popularity("51.2K views"), Some(51_200));
        assert_eq!(parse_popularity("4 subscribers"), Some(4));
        assert_eq!(parse_popularity("Song"), None);
    }

    #[test]
    fn parses_youtube_and_ytmusic_urls() {
        assert_eq!(parse_youtube_url("https://music.youtube.com/watch?v=J7p4bzqLvCw&si=abc"), Some(ParsedYouTubeUrl::Video("J7p4bzqLvCw".into())));
        assert_eq!(parse_youtube_url("https://youtu.be/J7p4bzqLvCw?t=12"), Some(ParsedYouTubeUrl::Video("J7p4bzqLvCw".into())));
        assert_eq!(parse_youtube_url("https://music.youtube.com/channel/UClYV6hHlupm_S_ObS1W-DYw"), Some(ParsedYouTubeUrl::Artist("UClYV6hHlupm_S_ObS1W-DYw".into())));
        assert_eq!(parse_youtube_url("https://music.youtube.com/playlist?list=PL12345"), Some(ParsedYouTubeUrl::Playlist("PL12345".into())));
        assert_eq!(parse_youtube_url("https://music.youtube.com/browse/MPREb_abc123"), Some(ParsedYouTubeUrl::Album("MPREb_abc123".into())));
        assert_eq!(parse_youtube_url("blinding lights"), None);
    }

    #[tokio::test]
    #[ignore]
    async fn live_youtube_music_search_accuracy() {
        let yt = crate::youtube::innertube::InnerTube::new();

        for q in ["blinding lights", "taylor swift", "bliding lihgts", "yoasobi idol", "cruel summer taylor", "blinding lights live"] {
            let s = yt.search_summary(q).await.unwrap();
            println!("\n=== QUERY: {q} | corrected={:?} | dym={:?} ===", s.corrected_query, s.did_you_mean);
            if let Some(top) = &s.top {
                match top {
                    YTItem::Song(song) => println!("  TOP SONG: {} | artists={} | album={:?} | dur={:?} | mvt={:?} | video={}", song.title, song.artist_names(), song.album.as_ref().map(|a| &a.name), song.duration, song.music_video_type, song.is_video()),
                    YTItem::Artist(a) => println!("  TOP ARTIST: {} | sub={:?}", a.title, a.subtitle),
                    YTItem::Album(a) => println!("  TOP ALBUM: {} | year={:?}", a.title, a.year),
                    YTItem::Playlist(p) => println!("  TOP PLAYLIST: {} | author={:?}", p.title, p.author),
                }
            } else {
                println!("  TOP: NONE");
            }
            for sec in &s.sections {
                println!("  SEC [{}] ({})", sec.title, sec.items.len());
                for item in sec.items.iter().take(3) {
                    match item {
                        YTItem::Song(song) => println!("    - {} | {} | album={:?} | dur={:?} | video={}", song.title, song.artist_names(), song.album.as_ref().map(|a| &a.name), song.duration, song.is_video()),
                        YTItem::Artist(a) => println!("    - ARTIST {} | {:?}", a.title, a.subtitle),
                        YTItem::Album(a) => println!("    - ALBUM {} | {:?}", a.title, a.year),
                        YTItem::Playlist(p) => println!("    - PL {} | {:?}", p.title, p.author),
                    }
                }
            }
        }

        let sug = yt.search_suggestions("blinding").await.unwrap();
        println!("\n=== SUGGESTIONS('blinding'): queries={:?} items={} ===", sug.queries, sug.items.len());

        let url_res = yt.search_summary("https://music.youtube.com/watch?v=J7p4bzqLvCw").await.unwrap();
        println!("\n=== URL RESOLVE: {:?} ===", url_res.top.as_ref().map(|t| t.title()));
        assert!(url_res.top.is_some());

        let songs_page = yt.search("blinding lights", "songs").await.unwrap();
        println!("\n=== SONGS FILTER: count={} cont={} ===", songs_page.items.len(), songs_page.continuation.is_some());
        assert!(!songs_page.items.is_empty());
        if let Some(tok) = songs_page.continuation {
            let page2 = yt.search_continuation(&tok).await.unwrap();
            println!("=== SONGS PAGE 2: count={} ===", page2.items.len());
            assert!(!page2.items.is_empty());
        }
    }
}
