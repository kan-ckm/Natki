// what's saved for offline listening and what's on its way, as the last news from the backend had it

use super::download_bar::{BatchEnd, DownloadBarState};
use natki_core::offline::{DownloadOrigin, OfflineSnapshot, OfflineStatus};
use natki_core::youtube::models::SongItem;
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub(crate) struct Downloads {
    pub(crate) ids: HashSet<String>,
    // the ones smart downloads picked, among those above
    pub(crate) smart_ids: HashSet<String>,
    // still listed, but the file is gone or damaged
    pub(crate) broken: HashSet<String>,
    // songs on their way and how much of each is here
    pub(crate) active: HashMap<String, f32>,
    pub(crate) dir: String,
    pub(crate) bar: DownloadBarState,
    // a first press on a clear button in settings asks for a second
    pub(crate) clear_armed: bool,
    pub(crate) smart_clear_armed: bool,
}

impl Downloads {
    // saved and playable
    pub(crate) fn has(&self, song_id: &str) -> bool {
        self.ids.contains(song_id) && !self.broken.contains(song_id)
    }

    pub(crate) fn is_active(&self, song_id: &str) -> bool {
        self.active.contains_key(song_id)
    }

    // takes the whole list in and gives back the songs that can be played
    pub(super) fn accept(&mut self, snap: OfflineSnapshot) -> Vec<SongItem> {
        self.dir = snap.downloads_dir;
        self.ids.clear();
        self.smart_ids.clear();
        self.broken.clear();
        let mut songs = Vec::new();
        for entry in snap.entries {
            let song_id = entry.song.id.clone();
            match entry.status {
                OfflineStatus::Ready => {
                    self.active.remove(&song_id);
                    if entry.origin == DownloadOrigin::Smart {
                        self.smart_ids.insert(song_id.clone());
                    }
                    self.ids.insert(song_id);
                    songs.push(entry.song);
                }
                OfflineStatus::Broken => {
                    self.broken.insert(song_id);
                }
                OfflineStatus::Missing => {}
            }
        }
        songs
    }

    pub(super) fn queued(&mut self, song_id: String, title: String, artist: String) {
        self.active.entry(song_id.clone()).or_insert(0.0);
        self.bar.on_queued(song_id, title, artist);
    }

    pub(super) fn progress(&mut self, song_id: String, fraction: f32, downloaded_bytes: u64, total_bytes: Option<u64>) {
        self.bar.on_progress(&song_id, fraction, downloaded_bytes, total_bytes);
        self.active.insert(song_id, fraction);
    }

    pub(super) fn finished(&mut self, song_id: &str, ok: bool) -> Option<BatchEnd> {
        self.active.remove(song_id);
        self.bar.on_finished(song_id, ok)
    }

    pub(super) fn halted(&mut self, cancelled_ids: &[String]) {
        for song_id in cancelled_ids {
            self.active.remove(song_id);
        }
        self.bar.on_halted(cancelled_ids);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot(entries: &[(&str, &str, &str)]) -> OfflineSnapshot {
        let entries = entries
            .iter()
            .map(|(id, status, origin)| {
                serde_json::from_value(serde_json::json!({
                    "song": SongItem { id: id.to_string(), ..SongItem::default() },
                    "filePath": "", "mime": "", "codec": "", "bytes": 0, "modifiedMs": 0, "tagEmbedded": false,
                    "status": status, "highQuality": false, "downloadedAt": 0, "origin": origin,
                }))
                .expect("a saved entry")
            })
            .collect();
        OfflineSnapshot { downloads_dir: "/music".into(), entries, ready_count: 0, broken_count: 0, total_bytes: 0 }
    }

    #[test]
    fn a_new_list_sorts_songs_and_ends_what_arrived() {
        let mut downloads = Downloads::default();
        downloads.queued("a".into(), "A".into(), String::new());
        downloads.queued("b".into(), "B".into(), String::new());
        let songs = downloads.accept(snapshot(&[("a", "ready", "manual"), ("s", "ready", "smart"), ("x", "broken", "manual"), ("m", "missing", "manual")]));
        assert_eq!(songs.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["a", "s"]);
        assert!(downloads.has("a") && downloads.has("s") && !downloads.has("x") && !downloads.has("m"));
        assert!(downloads.smart_ids.contains("s") && !downloads.smart_ids.contains("a"));
        assert!(downloads.broken.contains("x"));
        assert!(!downloads.is_active("a") && downloads.is_active("b"));

        // the next list replaces this one
        assert!(downloads.accept(snapshot(&[])).is_empty());
        assert!(!downloads.has("a") && downloads.broken.is_empty() && downloads.is_active("b"));
    }

    #[test]
    fn stopped_downloads_are_no_longer_on_their_way() {
        let mut downloads = Downloads::default();
        for song in ["a", "b", "c"] {
            downloads.queued(song.into(), song.into(), String::new());
        }
        downloads.progress("a".into(), 0.5, 5, Some(10));
        assert_eq!(downloads.active["a"], 0.5);
        downloads.finished("a", true);
        downloads.halted(&["b".to_string()]);
        assert!(!downloads.is_active("a") && !downloads.is_active("b") && downloads.is_active("c"));
    }
}
