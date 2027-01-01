// finds and repairs what is broken or doubled in a library, and the playlists that fill themselves

use super::*;

impl Library {
    pub async fn diagnose_library(&self) -> LibraryDoctorReport {
        let store = self.data.read().await;
        inspect_library_health(&store)
    }

    pub async fn smart_playlist_songs(
        &self,
        kind: SmartPlaylistKind,
        offline_ids: &HashSet<String>,
        local_lossless: &[SongItem],
    ) -> Vec<SongItem> {
        let store = self.data.read().await;
        match kind {
            SmartPlaylistKind::RecentlyAdded => {
                let mut entries: Vec<&LibrarySong> = store
                    .songs
                    .values()
                    .filter(|s| s.liked_at.is_some())
                    .collect();
                entries.sort_by(|a, b| b.liked_at.cmp(&a.liked_at));
                entries.into_iter().take(100).map(|s| s.item.clone()).collect()
            }
            SmartPlaylistKind::TopThisMonth => {
                let since = Self::now_ms() - 30 * 86_400_000;
                let mut counts: HashMap<&str, usize> = HashMap::new();
                for ev in &store.events {
                    if ev.played_at >= since {
                        *counts.entry(ev.song_id.as_str()).or_insert(0) += 1;
                    }
                }
                let mut ranked: Vec<(&str, usize)> = counts.into_iter().collect();
                ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
                ranked
                    .into_iter()
                    .filter_map(|(id, _)| store.songs.get(id).map(|s| s.item.clone()))
                    .take(100)
                    .collect()
            }
            SmartPlaylistKind::NeverPlayed => {
                let mut entries: Vec<&LibrarySong> = store
                    .songs
                    .values()
                    .filter(|s| s.play_count == 0 && s.last_played_at.is_none())
                    .collect();
                entries.sort_by(|a, b| b.liked_at.cmp(&a.liked_at).then_with(|| a.item.title.cmp(&b.item.title)));
                entries.into_iter().take(100).map(|s| s.item.clone()).collect()
            }
            SmartPlaylistKind::LosslessLocal => local_lossless.to_vec(),
            SmartPlaylistKind::OfflineReady => {
                let mut entries: Vec<&LibrarySong> = store
                    .songs
                    .values()
                    .filter(|s| offline_ids.contains(&s.item.id))
                    .collect();
                entries.sort_by(|a, b| b.liked_at.cmp(&a.liked_at).then_with(|| b.last_played_at.cmp(&a.last_played_at)));
                entries.into_iter().map(|s| s.item.clone()).collect()
            }
        }
    }

    pub async fn repair_library(&self) -> LibraryDoctorReport {
        let mut store = self.data.write().await;
        let report = inspect_library_health(&store);
        if report.total_issues() == 0 {
            return report;
        }
        let mut changed = false;

        // drop dangling song references and duplicates inside each playlist
        {
            let s = &mut *store;
            let songs = &s.songs;
            let now = Self::now_ms();
            for p in &mut s.playlists {
                let mut seen_ids: HashSet<String> = HashSet::new();
                let mut seen_keys: HashSet<String> = HashSet::new();
                let mut cleaned = Vec::with_capacity(p.song_ids.len());
                for sid in p.song_ids.drain(..) {
                    let Some(entry) = songs.get(&sid) else {
                        changed = true;
                        continue;
                    };
                    let key = song_dedupe_key(&entry.item);
                    let twice = !seen_ids.insert(sid.clone());
                    if twice || key.as_ref().is_some_and(|k| !seen_keys.insert(k.clone())) {
                        // or a paired phone would put the same recording back
                        if !twice {
                            s.marks.taken_out(&p.id, &sid, now);
                        }
                        changed = true;
                        continue;
                    }
                    cleaned.push(sid);
                }
                p.song_ids = cleaned;
            }

            let liked_before = s.liked_order.len();
            s.liked_order.retain(|sid| songs.contains_key(sid));
            if s.liked_order.len() != liked_before {
                changed = true;
            }
        }

        let files_before = store.settings.local_files.len();
        store.settings.local_files.retain(|p| Path::new(p).exists());
        if store.settings.local_files.len() != files_before {
            changed = true;
        }

        let valid_playlists: HashSet<String> = store
            .playlists
            .iter()
            .map(|p| p.id.clone())
            .chain(store.saved_collections.iter().map(|c| c.id.clone()))
            .collect();
        let folders_before = store.playlist_folders.len();
        for folder in &mut store.playlist_folders {
            let before = folder.playlist_ids.len();
            folder.playlist_ids.retain(|id| valid_playlists.contains(id));
            if folder.playlist_ids.len() != before {
                changed = true;
            }
        }
        store.playlist_folders.retain(|f| !f.playlist_ids.is_empty());
        if store.playlist_folders.len() != folders_before {
            changed = true;
        }

        if changed {
            self.save(&store).await;
        }
        report
    }
}

pub(super) fn normalize_dedupe_part(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

pub(super) fn song_dedupe_key(song: &SongItem) -> Option<String> {
    let title = normalize_dedupe_part(&song.title);
    let artist = song
        .artists
        .first()
        .map(|a| normalize_dedupe_part(&a.name))
        .unwrap_or_default();
    if title.is_empty() || artist.is_empty() {
        return None;
    }
    Some(format!("{title}|{artist}"))
}

pub(super) fn inspect_library_health(store: &StoreData) -> LibraryDoctorReport {
    let mut report = LibraryDoctorReport::default();
    for p in &store.playlists {
        let mut seen_ids: HashSet<&str> = HashSet::new();
        let mut seen_keys: HashSet<String> = HashSet::new();
        let mut dup_here = 0usize;
        for sid in &p.song_ids {
            let Some(entry) = store.songs.get(sid) else {
                report.dangling_song_refs += 1;
                continue;
            };
            let key = song_dedupe_key(&entry.item);
            if !seen_ids.insert(sid.as_str()) || key.as_ref().is_some_and(|k| !seen_keys.insert(k.clone())) {
                dup_here += 1;
            }
        }
        if dup_here > 0 {
            report.duplicate_entries += dup_here;
            report.affected_playlists += 1;
        }
    }
    report.dangling_song_refs += store.liked_order.iter().filter(|sid| !store.songs.contains_key(*sid)).count();
    report.missing_local_files = store
        .settings
        .local_files
        .iter()
        .filter(|p| !Path::new(p).exists())
        .count();
    let valid_playlists: HashSet<&str> = store
        .playlists
        .iter()
        .map(|p| p.id.as_str())
        .chain(store.saved_collections.iter().map(|c| c.id.as_str()))
        .collect();
    report.empty_folders = store
        .playlist_folders
        .iter()
        .filter(|f| !f.playlist_ids.iter().any(|id| valid_playlists.contains(id.as_str())))
        .count();
    report
}
