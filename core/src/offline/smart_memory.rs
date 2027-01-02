// what Smart Downloads leaves alone for a while, kept on disk so a restart doesn't bring it all back

use crate::storage;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const FILE: &str = "SmartMemory.json";
const DAY_MS: i64 = 24 * 3600 * 1000;
// the phone forgets a removal after as long
const REMOVED_MS: i64 = 30 * DAY_MS;
const FAILED_MS: i64 = DAY_MS;
// one failure can be bad luck
const FAILURES_TO_SKIP: u8 = 2;

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct Failures {
    count: u8,
    at: i64,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Kept {
    removed: HashMap<String, i64>,
    failed: HashMap<String, Failures>,
}

impl Kept {
    // true when something had run out
    fn expire(&mut self, now_ms: i64) -> bool {
        let before = self.removed.len() + self.failed.len();
        self.removed.retain(|_, at| now_ms - *at < REMOVED_MS);
        self.failed.retain(|_, f| now_ms - f.at < FAILED_MS);
        before != self.removed.len() + self.failed.len()
    }
}

pub struct SmartMemory {
    path: PathBuf,
    kept: Mutex<Kept>,
}

impl SmartMemory {
    pub(super) fn open(data_dir: &Path) -> Self {
        let path = data_dir.join(FILE);
        let kept = Mutex::new(storage::load_json::<Kept>(&path, storage::salvage).0);
        Self { path, kept }
    }

    // `change` says whether there's anything new to write
    fn update(&self, change: impl FnOnce(&mut Kept) -> bool) {
        let Ok(mut kept) = self.kept.lock() else { return };
        if change(&mut kept) {
            // a full disk costs only the memory of it after a restart
            let _ = storage::write_json(&self.path, &*kept, storage::WriteOptions::PLAIN);
        }
    }

    // taken out by hand, so bringing it straight back would undo that choice
    pub fn note_removed(&self, song_id: &str, now_ms: i64) {
        self.update(|kept| {
            kept.expire(now_ms);
            kept.removed.insert(song_id.to_string(), now_ms);
            true
        });
    }

    pub fn note_failed(&self, song_id: &str, now_ms: i64) {
        self.update(|kept| {
            kept.expire(now_ms);
            let failures = kept.failed.entry(song_id.to_string()).or_insert(Failures { count: 0, at: now_ms });
            *failures = Failures { count: failures.count.saturating_add(1), at: now_ms };
            true
        });
    }

    // the song is here now, so neither counts any more
    pub(super) fn forget(&self, song_id: &str) {
        self.update(|kept| {
            let removed = kept.removed.remove(song_id).is_some();
            kept.failed.remove(song_id).is_some() || removed
        });
    }

    pub fn skipped(&self, now_ms: i64) -> HashSet<String> {
        let mut skipped = HashSet::new();
        self.update(|kept| {
            let expired = kept.expire(now_ms);
            skipped.extend(kept.removed.keys().cloned());
            skipped.extend(kept.failed.iter().filter(|(_, f)| f.count >= FAILURES_TO_SKIP).map(|(id, _)| id.clone()));
            expired
        });
        skipped
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("natki-smart-memory-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn ids(list: &[&str]) -> HashSet<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn removals_and_failures_outlive_a_restart_and_then_run_out() {
        let dir = folder("restart");
        let memory = SmartMemory::open(&dir);
        memory.note_removed("gone", 0);
        memory.note_failed("once", 0);
        memory.note_failed("twice", 0);
        memory.note_failed("twice", 1);

        let memory = SmartMemory::open(&dir);
        assert_eq!(memory.skipped(2), ids(&["gone", "twice"]));
        assert_eq!(memory.skipped(2 * DAY_MS), ids(&["gone"]));
        assert_eq!(memory.skipped(31 * DAY_MS), ids(&[]));
        // what ran out is gone from the file too
        assert_eq!(SmartMemory::open(&dir).skipped(0), ids(&[]));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_song_that_came_in_after_all_is_no_longer_skipped() {
        let dir = folder("forget");
        let memory = SmartMemory::open(&dir);
        memory.note_removed("a", 0);
        memory.note_failed("a", 0);
        memory.note_failed("a", 0);
        memory.forget("a");
        assert_eq!(SmartMemory::open(&dir).skipped(1), ids(&[]));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
