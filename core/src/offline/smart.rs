// smart downloads planner: capacity-driven LRU + skip-aware scoring with strict manual/queue/grace safeguards (Mode A)

use super::{DownloadOrigin, OfflineEntry};
use crate::library::{AppSettings, Listening};
use crate::local::LocalTrack;
use crate::youtube::models::SongItem;
use crate::youtube::search::fold_phrase;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

pub const SMART_BATCH_CAP: usize = 8;
pub const SMART_GRACE_MS: i64 = 48 * 3600 * 1000;
pub const SMART_SKIP_WINDOW_MS: i64 = 72 * 3600 * 1000;
pub const ESTIMATED_TRACK_BYTES: u64 = 5 * 1024 * 1024;
const RECENT_WINDOW_MS: i64 = 30 * 24 * 3600 * 1000;
const DAY_MS: f64 = 24.0 * 3600.0 * 1000.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SmartSource {
    #[default]
    Both,
    RecentOnly,
    LikedOnly,
}

impl SmartSource {
    pub fn from_pref(raw: &str) -> Self {
        match raw {
            "recent" => Self::RecentOnly,
            "liked" => Self::LikedOnly,
            _ => Self::Both,
        }
    }

    pub fn as_pref(self) -> &'static str {
        match self {
            Self::Both => "both",
            Self::RecentOnly => "recent",
            Self::LikedOnly => "liked",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SmartConfig {
    pub enabled: bool,
    pub max_songs: usize,
    pub max_mb: u64,
    pub source: SmartSource,
}

impl Default for SmartConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            max_songs: 100,
            max_mb: 1024,
            source: SmartSource::Both,
        }
    }
}

impl SmartConfig {
    pub fn max_bytes(self) -> u64 {
        self.max_mb.saturating_mul(1024 * 1024)
    }
}

pub fn smart_config_from_settings(settings: &AppSettings) -> SmartConfig {
    let section = settings
        .prefs
        .get("storage")
        .and_then(|s| s.get("smartDownloads"));
    let Some(obj) = section else {
        return SmartConfig::default();
    };
    let enabled = obj.get("enabled").and_then(|v| v.as_bool()).unwrap_or(false);
    let max_songs = obj
        .get("maxSongs")
        .and_then(|v| v.as_u64())
        .map(|n| (n as usize).clamp(10, 500))
        .unwrap_or(100);
    let max_mb = obj
        .get("maxMb")
        .and_then(|v| v.as_u64())
        .map(|n| n.clamp(128, 16_384))
        .unwrap_or(1024);
    let source = obj
        .get("source")
        .and_then(|v| v.as_str())
        .map(SmartSource::from_pref)
        .unwrap_or(SmartSource::Both);
    SmartConfig { enabled, max_songs, max_mb, source }
}

// normalized (title, artist) pairs for O(1) RAM deduplication against Local music without hitting disk
pub fn local_track_keys(tracks: &[LocalTrack]) -> HashSet<(String, String)> {
    tracks
        .iter()
        .map(|t| (fold_phrase(&t.title), fold_phrase(&t.artist)))
        .filter(|(title, _)| !title.is_empty())
        .collect()
}

fn song_local_key(song: &SongItem) -> (String, String) {
    (fold_phrase(&song.title), fold_phrase(&song.artist_names()))
}

fn is_eligible_online_song(song: &SongItem) -> bool {
    !song.id.is_empty() && song.source.is_none()
}

fn latest_skips(listening: &Listening) -> HashMap<&str, i64> {
    let mut map: HashMap<&str, i64> = HashMap::new();
    for skip in &listening.skips {
        let slot = map.entry(skip.song_id.as_str()).or_insert(skip.at);
        if skip.at > *slot {
            *slot = skip.at;
        }
    }
    map
}

fn play_counts_and_latest(listening: &Listening, cutoff_ms: i64) -> HashMap<&str, (usize, i64)> {
    let mut stats: HashMap<&str, (usize, i64)> = HashMap::new();
    for (song, at) in &listening.plays {
        if song.id.is_empty() || song.source.is_some() {
            continue;
        }
        let entry = stats.entry(song.id.as_str()).or_insert((0, *at));
        if *at >= cutoff_ms {
            entry.0 += 1;
        }
        if *at > entry.1 {
            entry.1 = *at;
        }
    }
    stats
}

#[derive(Clone, Debug)]
pub struct SmartCandidate {
    pub song: SongItem,
    pub score: f64,
}

// scores every online song the listening makes worth keeping, best first; recently skipped ones are left out
fn rank(config: &SmartConfig, listening: &Listening, now_ms: i64) -> Vec<SmartCandidate> {
    let skips = latest_skips(listening);
    let play_stats = play_counts_and_latest(listening, now_ms.saturating_sub(RECENT_WINDOW_MS));
    let mut scores: HashMap<String, (f64, SongItem)> = HashMap::new();

    if matches!(config.source, SmartSource::Both | SmartSource::RecentOnly) {
        for (song, at) in &listening.plays {
            if !is_eligible_online_song(song) {
                continue;
            }
            let (recent_plays, latest_play) = play_stats.get(song.id.as_str()).copied().unwrap_or((1, *at));
            if let Some(&skip_at) = skips.get(song.id.as_str()) {
                if skip_at >= latest_play && now_ms.saturating_sub(skip_at) <= SMART_SKIP_WINDOW_MS {
                    continue;
                }
            }
            let age_days = (now_ms.saturating_sub(latest_play) as f64 / DAY_MS).max(0.0);
            let recency = 1.0 / (1.0 + age_days / 7.0);
            let score = 2.0 * (recent_plays.min(20) as f64).ln_1p() + 3.0 * recency;
            scores
                .entry(song.id.clone())
                .and_modify(|(s, _)| {
                    if score > *s {
                        *s = score;
                    }
                })
                .or_insert_with(|| (score, song.clone()));
        }
    }

    if matches!(config.source, SmartSource::Both | SmartSource::LikedOnly) {
        let total = listening.liked.len().max(1) as f64;
        for (idx, song) in listening.liked.iter().enumerate() {
            if !is_eligible_online_song(song) {
                continue;
            }
            let latest_play = play_stats.get(song.id.as_str()).map(|(_, t)| *t).unwrap_or(0);
            if let Some(&skip_at) = skips.get(song.id.as_str()) {
                if skip_at > latest_play && now_ms.saturating_sub(skip_at) <= SMART_SKIP_WINDOW_MS {
                    continue;
                }
            }
            let freshness = 1.0 - (idx as f64 / total);
            let liked_bonus = if config.source == SmartSource::LikedOnly { 5.0 } else { 2.6 } + freshness * 1.4;
            scores
                .entry(song.id.clone())
                .and_modify(|(s, _)| *s += liked_bonus)
                .or_insert_with(|| (liked_bonus, song.clone()));
        }
    }

    let mut ranked: Vec<SmartCandidate> = scores.into_values().map(|(score, song)| SmartCandidate { song, score }).collect();
    ranked.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.song.id.cmp(&b.song.id)));
    ranked
}

// selects top-scoring online songs for Smart Downloads while skipping Local, already-offline, blocked, and recently skipped tracks
pub fn select_smart_candidates(
    config: &SmartConfig,
    listening: &Listening,
    local_keys: &HashSet<(String, String)>,
    existing_ids: &HashSet<String>,
    blocked_ids: &HashSet<String>,
    now_ms: i64,
    limit: usize,
) -> Vec<SmartCandidate> {
    if !config.enabled || limit == 0 {
        return Vec::new();
    }
    rank(config, listening, now_ms)
        .into_iter()
        .filter(|c| !existing_ids.contains(&c.song.id) && !blocked_ids.contains(&c.song.id) && !local_keys.contains(&song_local_key(&c.song)))
        .take(limit)
        .collect()
}

// Mode A eviction planner: only evicts Smart entries when exceeding song count or byte cap, protecting queue and grace window, dropping skipped tracks first.
// An `incoming` song may only push out skipped songs, or weaker ones past the grace window; None means it isn't worth it. Without that rule a library
// with more songs than the cap would be downloaded in circles
pub fn plan_smart_evictions(
    entries: &[OfflineEntry],
    config: &SmartConfig,
    listening: &Listening,
    protected_ids: &HashSet<String>,
    incoming: Option<&SmartCandidate>,
    now_ms: i64,
) -> Option<Vec<String>> {
    let smart_entries: Vec<&OfflineEntry> = entries
        .iter()
        .filter(|e| e.origin == DownloadOrigin::Smart)
        .collect();
    let mut current_count = smart_entries.len() + usize::from(incoming.is_some());
    let mut current_bytes: u64 = smart_entries.iter().map(|e| e.bytes).sum::<u64>().saturating_add(if incoming.is_some() { ESTIMATED_TRACK_BYTES } else { 0 });
    let max_bytes = config.max_bytes();

    if current_count <= config.max_songs && current_bytes <= max_bytes {
        return Some(Vec::new());
    }

    let skips = latest_skips(listening);
    let play_stats = play_counts_and_latest(listening, now_ms.saturating_sub(RECENT_WINDOW_MS));

    let scores: HashMap<String, f64> = match incoming {
        Some(_) => rank(config, listening, now_ms).into_iter().map(|c| (c.song.id, c.score)).collect(),
        None => HashMap::new(),
    };

    let mut candidates: Vec<(&OfflineEntry, bool, bool, i64, usize)> = smart_entries
        .into_iter()
        .filter(|e| !protected_ids.contains(&e.song.id))
        .map(|e| {
            let (recent_plays, latest_play) = play_stats.get(e.song.id.as_str()).copied().unwrap_or((0, 0));
            let touch = e
                .last_played_at
                .unwrap_or(0)
                .max(latest_play)
                .max(e.smart_added_at.unwrap_or(0))
                .max(e.downloaded_at);
            let skipped_after_touch = skips
                .get(e.song.id.as_str())
                .is_some_and(|&skip_at| skip_at >= latest_play.max(e.last_played_at.unwrap_or(0)));
            let in_grace = now_ms.saturating_sub(touch) < SMART_GRACE_MS;
            (e, skipped_after_touch, in_grace, touch, recent_plays)
        })
        .filter(|(e, skipped, in_grace, _, _)| {
            incoming.is_none_or(|new| *skipped || (!in_grace && scores.get(&e.song.id).copied().unwrap_or(0.0) < new.score))
        })
        .collect();

    // lower retention priority sorts first: skipped -> past grace -> oldest touch -> fewest recent plays
    candidates.sort_by(|a, b| {
        b.1.cmp(&a.1)
            .then_with(|| a.2.cmp(&b.2))
            .then_with(|| a.3.cmp(&b.3))
            .then_with(|| a.4.cmp(&b.4))
            .then_with(|| a.0.song.id.cmp(&b.0.song.id))
    });

    let mut evict = Vec::new();
    for (entry, _, _, _, _) in candidates {
        if current_count <= config.max_songs && current_bytes <= max_bytes {
            break;
        }
        evict.push(entry.song.id.clone());
        current_count = current_count.saturating_sub(1);
        current_bytes = current_bytes.saturating_sub(entry.bytes);
    }
    let fits = current_count <= config.max_songs && current_bytes <= max_bytes;
    (incoming.is_none() || fits).then_some(evict)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::Skip;
    use crate::offline::OfflineStatus;
    use crate::youtube::models::ArtistRef;

    fn song(id: &str, title: &str, artist: &str) -> SongItem {
        SongItem {
            id: id.into(),
            title: title.into(),
            artists: vec![ArtistRef { name: artist.into(), id: None }],
            album: None,
            duration: Some(180),
            thumbnail: String::new(),
            explicit: false,
            music_video_type: None,
            source: None,
        }
    }

    fn smart_entry(id: &str, bytes: u64, added_at: i64, last_played_at: Option<i64>) -> OfflineEntry {
        OfflineEntry {
            song: song(id, id, "Art"),
            file_path: format!("{id}.m4a"),
            cover_file: None,
            mime: "audio/mp4".into(),
            codec: "AAC".into(),
            bytes,
            modified_ms: added_at,
            duration_secs: Some(180.0),
            loudness_db: None,
            inode: None,
            fingerprint: None,
            tag_embedded: false,
            status: OfflineStatus::Ready,
            high_quality: false,
            downloaded_at: added_at,
            origin: DownloadOrigin::Smart,
            smart_added_at: Some(added_at),
            last_played_at,
        }
    }

    #[test]
    fn select_smart_candidates_respects_source_local_dedupe_and_recent_skips() {
        let now = 10 * 24 * 3600 * 1000i64;
        let listening = Listening {
            plays: vec![
                (song("fav", "Favorite", "A"), now - 1_000),
                (song("fav", "Favorite", "A"), now - 2_000),
                (song("fav", "Favorite", "A"), now - 3_000),
                (song("loc", "Local Song", "B"), now - 1_000),
                (song("skp", "Skipped", "C"), now - 10_000),
                (song("have", "Already", "D"), now - 1_000),
            ],
            liked: vec![song("like1", "Liked One", "E"), song("blk", "Blocked", "F")],
            skips: vec![Skip { song_id: "skp".into(), artists: vec![], at: now - 5_000 }],
            top_artists: vec![],
            ..Listening::default()
        };
        let local_keys: HashSet<(String, String)> = [(fold_phrase("Local Song"), fold_phrase("B"))].into();
        let existing: HashSet<String> = ["have".into()].into();
        let blocked: HashSet<String> = ["blk".into()].into();

        let cfg = SmartConfig { enabled: true, max_songs: 10, max_mb: 1024, source: SmartSource::Both };
        let picks = select_smart_candidates(&cfg, &listening, &local_keys, &existing, &blocked, now, 10);
        let ids: Vec<&str> = picks.iter().map(|c| c.song.id.as_str()).collect();
        assert_eq!(ids, vec!["fav", "like1"]);

        let liked_cfg = SmartConfig { source: SmartSource::LikedOnly, ..cfg };
        let liked_picks = select_smart_candidates(&liked_cfg, &listening, &local_keys, &existing, &blocked, now, 10);
        assert_eq!(liked_picks.iter().map(|c| c.song.id.as_str()).collect::<Vec<_>>(), vec!["like1"]);

        let recent_cfg = SmartConfig { source: SmartSource::RecentOnly, ..cfg };
        let recent_picks = select_smart_candidates(&recent_cfg, &listening, &local_keys, &existing, &blocked, now, 10);
        assert_eq!(recent_picks.iter().map(|c| c.song.id.as_str()).collect::<Vec<_>>(), vec!["fav"]);
    }

    #[test]
    fn plan_smart_evictions_mode_a_keeps_under_cap_protects_queue_and_evicts_skips_first() {
        let now = 20 * 24 * 3600 * 1000i64;
        let old = now - 10 * 24 * 3600 * 1000;
        let fresh = now - 3600 * 1000;
        let mb = 1024 * 1024;
        let mut manual = smart_entry("manual1", 50 * mb, old, None);
        manual.origin = DownloadOrigin::Manual;
        let entries = vec![
            manual,
            smart_entry("s_old", 10 * mb, old, Some(old)),
            smart_entry("s_prot", 10 * mb, old, Some(old)),
            smart_entry("s_skip", 10 * mb, fresh, Some(fresh - 1000)),
            smart_entry("s_fresh", 10 * mb, fresh, Some(fresh)),
        ];
        let listening = Listening {
            plays: vec![],
            liked: vec![],
            skips: vec![Skip { song_id: "s_skip".into(), artists: vec![], at: fresh }],
            top_artists: vec![],
            ..Listening::default()
        };
        let protected: HashSet<String> = ["s_prot".into()].into();

        // under cap -> Mode A evicts nothing
        let roomy = SmartConfig { enabled: true, max_songs: 10, max_mb: 100, source: SmartSource::Both };
        let new = SmartCandidate { song: song("new", "New", "Art"), score: 1.0 };
        assert_eq!(plan_smart_evictions(&entries, &roomy, &listening, &protected, Some(&new), now), Some(vec![]));

        // over count cap by 2 -> evict skipped first, then oldest un-protected (never manual, never protected)
        let tight = SmartConfig { enabled: true, max_songs: 3, max_mb: 100, source: SmartSource::Both };
        let evicted = plan_smart_evictions(&entries, &tight, &listening, &protected, Some(&new), now).unwrap();
        assert_eq!(evicted, vec!["s_skip", "s_old"]);

        // byte cap triggers eviction even when song count is under limit
        let byte_tight = SmartConfig { enabled: true, max_songs: 20, max_mb: 35, source: SmartSource::Both };
        let byte_evicted = plan_smart_evictions(&entries, &byte_tight, &listening, &protected, Some(&new), now).unwrap();
        assert_eq!(byte_evicted, vec!["s_skip"]);

        // only the queued and the fresh song are left to drop: the new one stays out, but lowering the limit still trims
        let one = SmartConfig { max_songs: 1, ..tight };
        assert_eq!(plan_smart_evictions(&entries, &one, &listening, &protected, Some(&new), now), None);
        let trimmed = plan_smart_evictions(&entries, &one, &listening, &protected, None, now).unwrap();
        assert_eq!(trimmed, vec!["s_skip", "s_old", "s_fresh"]);
    }

    #[test]
    fn a_library_larger_than_the_limit_settles_instead_of_downloading_in_circles() {
        let quarter_hour = 15 * 60 * 1000i64;
        let start = 20 * 24 * 3600 * 1000i64;
        let config = SmartConfig { enabled: true, max_songs: 5, max_mb: 1024, source: SmartSource::LikedOnly };
        let liked = (0..20).map(|n| { let id = format!("s{n:02}"); song(&id, &id, "Art") }).collect();
        let listening = Listening { liked, ..Listening::default() };
        let mut entries: Vec<OfflineEntry> = Vec::new();
        let mut downloads = 0;

        // two weeks of the desktop left on
        for run in 0..(14 * 24 * 4) {
            let now = start + run * quarter_hour;
            let existing = entries.iter().map(|e| e.song.id.clone()).collect();
            for new in select_smart_candidates(&config, &listening, &HashSet::new(), &existing, &HashSet::new(), now, SMART_BATCH_CAP) {
                let Some(evict) = plan_smart_evictions(&entries, &config, &listening, &HashSet::new(), Some(&new), now) else { break };
                entries.retain(|e| !evict.contains(&e.song.id));
                entries.push(smart_entry(&new.song.id, ESTIMATED_TRACK_BYTES, now, None));
                downloads += 1;
            }
        }
        assert_eq!(downloads, 5);
        let mut kept: Vec<&str> = entries.iter().map(|e| e.song.id.as_str()).collect();
        kept.sort();
        assert_eq!(kept, vec!["s00", "s01", "s02", "s03", "s04"]);
    }
}
