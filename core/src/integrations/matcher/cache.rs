// Shared cross-platform match cache (SharedMatchCache.json) with self-healing sanity validation.

use super::{
    evaluate_candidate, make_matched, normalize_isrc, normalize_title, primary_artist, version_signature,
    MatchedTrack, SpotifyTrack,
};
use crate::romanize::transliterate_for_matching;
use crate::storage::{self, WriteOptions};
use crate::youtube::models::SongItem;
use crate::youtube::search::fold_phrase;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const CACHE_FILE: &str = "SharedMatchCache.json";

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SharedMatchCacheData {
    #[serde(default)]
    by_isrc: HashMap<String, MatchedTrack>,
    #[serde(default)]
    by_fingerprint: HashMap<String, MatchedTrack>,
}

#[derive(Clone)]
pub struct SharedMatchCache {
    path: PathBuf,
    data: Arc<Mutex<SharedMatchCacheData>>,
}

pub fn track_fingerprint(track: &SpotifyTrack) -> Option<String> {
    let clean_title = fold_phrase(&transliterate_for_matching(&normalize_title(&track.title)));
    let artist = fold_phrase(&transliterate_for_matching(primary_artist(&track.artist)));
    if clean_title.is_empty() || artist.is_empty() || track.duration_ms <= 0 {
        return None;
    }
    let dur_bucket = (track.duration_ms + 2_500) / 5_000;
    let ver = version_signature(track);
    Some(format!("{clean_title}|{artist}|{dur_bucket}|{ver}"))
}

// Validates a cached match at 0ms local cost so poisoned auto-matches (e.g. "Past Lives" -> "Dame Tu Cosita")
// automatically invalidate and re-match, while user-pinned choices are always honored.
pub fn is_valid_cached_match(track: &SpotifyTrack, hit: &MatchedTrack) -> bool {
    if hit.pinned {
        return true;
    }
    if hit.video_id.is_empty() || hit.song.id.is_empty() {
        return false;
    }
    let bd = evaluate_candidate(track, &hit.song);
    bd.score >= 0.35 || bd.title_sim >= 0.35 || bd.artist_sim >= 0.45
}

impl SharedMatchCache {
    pub fn open(data_dir: &Path) -> Self {
        let path = data_dir.join(CACHE_FILE);
        let data = fs::read_to_string(&path)
            .ok()
            .and_then(|raw| serde_json::from_str::<SharedMatchCacheData>(&raw).ok())
            .unwrap_or_default();
        Self { path, data: Arc::new(Mutex::new(data)) }
    }

    pub fn get(&self, track: &SpotifyTrack) -> Option<MatchedTrack> {
        let data = self.data.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(isrc) = track.isrc.as_deref().and_then(normalize_isrc) {
            if let Some(hit) = data.by_isrc.get(&isrc) {
                if is_valid_cached_match(track, hit) {
                    return Some(hit.clone());
                }
            }
        }
        if let Some(fp) = track_fingerprint(track) {
            if let Some(hit) = data.by_fingerprint.get(&fp) {
                if is_valid_cached_match(track, hit) {
                    return Some(hit.clone());
                }
            }
        }
        None
    }

    pub fn put_deferred(&self, track: &SpotifyTrack, matched: MatchedTrack) {
        let mut data = self.data.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(isrc) = track.isrc.as_deref().and_then(normalize_isrc) {
            let preserve = data.by_isrc.get(&isrc).is_some_and(|e| e.pinned && !matched.pinned);
            if !preserve {
                data.by_isrc.insert(isrc, matched.clone());
            }
        }
        if let Some(fp) = track_fingerprint(track) {
            let preserve = data.by_fingerprint.get(&fp).is_some_and(|e| e.pinned && !matched.pinned);
            if !preserve {
                data.by_fingerprint.insert(fp, matched);
            }
        }
    }

    pub fn pin(&self, track: &SpotifyTrack, song: SongItem) {
        let mut matched = make_matched(song, 1.0);
        matched.pinned = true;
        self.put_deferred(track, matched);
        self.flush();
    }

    // Seeds official YouTube Music ATV tracks into the shared cache without overriding pinned or stronger matches.
    pub fn seed_ytm_song(&self, song: &SongItem) {
        if song.music_video_type.as_deref() != Some("MUSIC_VIDEO_TYPE_ATV") {
            return;
        }
        let Some(dur_s) = song.duration.filter(|d| *d > 0) else {
            return;
        };
        let probe = SpotifyTrack {
            source_id: format!("ytm:{}", song.id),
            title: song.title.clone(),
            artist: song.artist_names(),
            album: song.album.as_ref().map(|a| a.name.clone()).unwrap_or_default(),
            duration_ms: dur_s * 1000,
            added_at_ms: None,
            isrc: None,
            cover_url: None,
        };
        let Some(fp) = track_fingerprint(&probe) else {
            return;
        };
        let mut data = self.data.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(existing) = data.by_fingerprint.get(&fp) {
            if existing.pinned || existing.confidence >= 0.95 {
                return;
            }
        }
        data.by_fingerprint.insert(fp, make_matched(song.clone(), 0.95));
    }

    pub fn flush(&self) {
        let data = self.data.lock().unwrap_or_else(|e| e.into_inner());
        let _ = storage::write_json(&self.path, &*data, WriteOptions::PRIVATE_BACKED_UP);
    }
}
