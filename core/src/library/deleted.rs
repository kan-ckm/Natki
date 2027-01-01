// playlists that were deleted, here or by a paired phone, kept for a while in case someone wants one back

use super::*;
use crate::link::marks::Turned;

// the library page names the same number
const KEPT_DAYS: i64 = 30;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct DeletedPlaylist {
    playlist: LocalPlaylist,
    at: i64,
}

impl DeletedPlaylist {
    fn is_old(&self, now: i64) -> bool {
        now - self.at > KEPT_DAYS * DAY_MS
    }
}

impl LocalPlaylist {
    pub(super) fn empty(id: &str, created_at: i64) -> Self {
        Self { id: id.into(), name: String::new(), created_at, song_ids: Vec::new(), is_pinned: false, cover: None, description: None, source: None, extra: HashMap::new() }
    }
}

impl StoreData {
    // gives back the covers nothing uses any more, those of playlists that were kept long enough
    pub(super) fn keep_deleted(&mut self, gone: impl IntoIterator<Item = LocalPlaylist>, now: i64) -> Vec<String> {
        let mut unused = Vec::new();
        for playlist in gone {
            if playlist.song_ids.is_empty() {
                unused.extend(playlist.cover);
                continue;
            }
            self.deleted.retain(|d| d.playlist.id != playlist.id);
            self.deleted.push(DeletedPlaylist { playlist: LocalPlaylist { is_pinned: false, ..playlist }, at: now });
        }
        let (old, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.deleted).into_iter().partition(|d| d.is_old(now));
        self.deleted = kept;
        unused.extend(old.into_iter().filter_map(|d| d.playlist.cover));
        unused
    }

    pub(super) fn take_deleted(&mut self, id: &str) -> Option<LocalPlaylist> {
        let at = self.deleted.iter().position(|d| d.playlist.id == id)?;
        Some(self.deleted.remove(at).playlist)
    }

    // the last one that went comes first
    pub(super) fn deleted_summaries(&self, now: i64) -> Vec<PlaylistSummary> {
        let is_back = |id: &str| self.playlists.iter().any(|p| p.id == id);
        self.deleted.iter().rev().filter(|d| !d.is_old(now) && !is_back(&d.playlist.id)).map(|d| self.summary(&d.playlist)).collect()
    }
}

impl Library {
    // a paired phone gets it back too, and the name is for a message that says so
    pub async fn restore_playlist(&self, id: &str) -> Option<String> {
        let mut store = self.data.write().await;
        if store.playlists.iter().any(|p| p.id == id) {
            return None;
        }
        let playlist = store.take_deleted(id)?;
        store.playlists.push(playlist);
        store.mark_list(id);
        // one that went from here alone may have changed on the phone since
        if let Some(shared) = store.marks.list(id) {
            store.take_over(Turned::default(), HashMap::from([(id.to_string(), Some(shared))]));
        }
        self.save(&store).await;
        store.playlists.iter().find(|p| p.id == id).map(|p| p.name.clone())
    }

    pub(super) fn remove_covers(&self, unused: Vec<String>) {
        for cover in unused {
            self.remove_managed_cover(Some(&cover));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn playlist(id: &str, songs: &[&str]) -> LocalPlaylist {
        LocalPlaylist { song_ids: songs.iter().map(|s| s.to_string()).collect(), cover: Some(format!("/covers/{id}.jpg")), ..LocalPlaylist::empty(id, 1) }
    }

    #[test]
    fn deleted_playlists_are_kept_for_a_month() {
        let mut store = StoreData::default();
        let days = |n: i64| n * DAY_MS;
        assert!(store.keep_deleted([playlist("a", &["s"])], days(1)).is_empty());
        // an empty one is nothing to come back to, so its picture can go at once
        assert_eq!(store.keep_deleted([playlist("empty", &[])], days(2)), ["/covers/empty.jpg"]);
        assert!(store.keep_deleted([playlist("b", &["s"])], days(20)).is_empty());
        assert_eq!(store.deleted_summaries(days(20)).iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), ["b", "a"]);
        // told apart by time even before the next one goes
        assert_eq!(store.deleted_summaries(days(32)).len(), 1);
        assert_eq!(store.keep_deleted([], days(32)), ["/covers/a.jpg"]);
        assert!(store.take_deleted("a").is_none());
        assert_eq!(store.take_deleted("b").unwrap().cover.as_deref(), Some("/covers/b.jpg"));
    }
}
