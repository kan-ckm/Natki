// the playlists made here, their folders, covers and order

use super::*;

impl StoreData {
    pub(super) fn summary(&self, p: &LocalPlaylist) -> PlaylistSummary {
        let covers = p.song_ids.iter().take(4).filter_map(|id| self.songs.get(id).map(|s| s.item.thumbnail.clone())).filter(|t| !t.is_empty()).collect();
        PlaylistSummary {
            id: p.id.clone(),
            name: p.name.clone(),
            created_at: p.created_at,
            song_ids: p.song_ids.clone(),
            is_pinned: p.is_pinned,
            covers,
            cover: p.cover.clone(),
            description: p.description.clone(),
            device_name: None,
            device_id: None,
            in_my_playlists: false,
            source: infer_playlist_source(p),
        }
    }
}

impl Library {
    // puts a device's playlist among the listener's own playlists, or takes it back out; true when it's now shown
    pub async fn toggle_in_my_playlists(&self, id: &str) -> bool {
        let mut store = self.data.write().await;
        let shown = if let Some(at) = store.shown_mirrored.iter().position(|s| s == id) {
            store.shown_mirrored.remove(at);
            false
        } else {
            store.shown_mirrored.push(id.to_string());
            true
        };
        self.save(&store).await;
        shown
    }

    // the id is picked before the playlist exists, so a generated cover previewed while it's being made looks the same once it's saved
    pub async fn create_playlist(&self, id: String, name: String, description: Option<String>, cover: Option<String>) -> LocalPlaylist {
        self.create_playlist_with_source(id, name, description, cover, None).await
    }

    pub async fn create_playlist_with_source(
        &self,
        id: String,
        name: String,
        description: Option<String>,
        cover: Option<String>,
        source: Option<PlaylistSource>,
    ) -> LocalPlaylist {
        let mut store = self.data.write().await;
        let playlist = LocalPlaylist {
            id,
            name,
            created_at: Self::now_ms(),
            song_ids: Vec::new(),
            is_pinned: true,
            cover,
            description,
            source,
            extra: HashMap::new(),
        };
        store.playlists.push(playlist.clone());
        self.save(&store).await;
        playlist
    }

    // persists inferred/store-matched platform sources for playlists created before the source field existed
    pub async fn backfill_playlist_sources(
        &self,
        spotify_ids: &HashSet<String>,
        apple_ids: &HashSet<String>,
        ytm_ids: &HashSet<String>,
    ) -> bool {
        let mut store = self.data.write().await;
        let mut changed = false;
        for p in &mut store.playlists {
            if p.source.is_some() {
                continue;
            }
            let inferred = if spotify_ids.contains(&p.id) {
                Some(PlaylistSource::Spotify)
            } else if apple_ids.contains(&p.id) {
                Some(PlaylistSource::AppleMusic)
            } else if ytm_ids.contains(&p.id) {
                Some(PlaylistSource::YoutubeMusic)
            } else {
                let by_meta = infer_playlist_source(p);
                (by_meta != PlaylistSource::Local).then_some(by_meta)
            };
            if let Some(src) = inferred {
                p.source = Some(src);
                changed = true;
            }
        }
        if changed {
            self.save(&store).await;
        }
        changed
    }

    // saves a generated style key or picked cover path, or clears it back to the songs'/original cover
    pub async fn set_playlist_cover(&self, id: &str, cover: Option<String>) -> bool {
        let next = cover.map(|c| c.trim().to_string()).filter(|c| !c.is_empty());
        let old = {
            let mut store = self.data.write().await;
            let prev = if let Some(p) = store.playlists.iter_mut().find(|p| p.id == id) {
                let prev = p.cover.clone();
                p.cover = next.clone();
                prev
            } else if let Some(c) = store.saved_collections.iter_mut().find(|c| c.id == id) {
                let prev = c.custom_cover.clone();
                c.custom_cover = next.clone();
                prev
            } else {
                return false;
            };
            self.save(&store).await;
            prev
        };
        if old != next {
            self.remove_managed_cover(old.as_deref());
        }
        true
    }

    pub async fn edit_playlist(&self, id: &str, name: String, description: Option<String>) {
        let mut store = self.data.write().await;
        if let Some(p) = store.playlists.iter_mut().find(|p| p.id == id) {
            p.name = name;
            p.description = description;
            store.mark_list(id);
            self.save(&store).await;
        }
    }

    // a song dragged onto another's spot in one of your playlists, found by id since the page leaves out songs the library no longer has
    pub async fn move_in_playlist(&self, id: &str, song_id: &str, onto: &str) {
        let mut store = self.data.write().await;
        let Some(p) = store.playlists.iter_mut().find(|p| p.id == id) else { return };
        let (Some(from), Some(to)) = (p.song_ids.iter().position(|s| s == song_id), p.song_ids.iter().position(|s| s == onto)) else { return };
        if from == to {
            return;
        }
        let song = p.song_ids.remove(from);
        p.song_ids.insert(to, song);
        store.mark_list(id);
        self.save(&store).await;
    }

    pub async fn move_in_liked(&self, song_id: &str, onto: &str) {
        let mut store = self.data.write().await;
        let mut order = ordered_liked_ids(&store);
        let (Some(from), Some(to)) = (order.iter().position(|s| s == song_id), order.iter().position(|s| s == onto)) else { return };
        if from == to {
            return;
        }
        let moved = order.remove(from);
        order.insert(to, moved);
        store.liked_order = order;
        self.save(&store).await;
    }

    // reorders a playlist within your own playlists, or a saved collection within saved collections
    pub async fn move_playlist(&self, playlist_id: &str, onto_id: &str) -> bool {
        if playlist_id == onto_id {
            return false;
        }
        let mut store = self.data.write().await;
        if let (Some(from), Some(to)) = (
            store.playlists.iter().position(|p| p.id == playlist_id),
            store.playlists.iter().position(|p| p.id == onto_id),
        ) {
            if from != to {
                let moved = store.playlists.remove(from);
                store.playlists.insert(to, moved);
                self.save(&store).await;
                return true;
            }
            return false;
        }
        if let (Some(from), Some(to)) = (
            store.saved_collections.iter().position(|c| c.id == playlist_id),
            store.saved_collections.iter().position(|c| c.id == onto_id),
        ) {
            if from != to {
                let moved = store.saved_collections.remove(from);
                store.saved_collections.insert(to, moved);
                self.save(&store).await;
                return true;
            }
        }
        false
    }

    pub async fn toggle_pin(&self, id: &str) {
        let mut store = self.data.write().await;
        if let Some(p) = store.playlists.iter_mut().find(|p| p.id == id) {
            p.is_pinned = !p.is_pinned;
            self.save(&store).await;
        } else if let Some(c) = store.saved_collections.iter_mut().find(|c| c.id == id) {
            c.is_pinned = !c.is_pinned;
            self.save(&store).await;
        }
    }

    // a playlist a paired phone has too can go from both, or stay there
    pub async fn delete_playlist(&self, id: &str, everywhere: bool) {
        let unused = {
            let mut store = self.data.write().await;
            let gone = store.playlists.iter().position(|p| p.id == id).map(|at| store.playlists.remove(at));
            let unused = store.keep_deleted(gone, Self::now_ms());
            prune_playlist_from_folders(&mut store, id);
            if everywhere {
                store.marks.deleted_everywhere(id, Self::now_ms());
            } else {
                store.marks.deleted_here(id);
            }
            self.save(&store).await;
            unused
        };
        self.remove_covers(unused);
    }

    pub async fn create_folder(&self, id: String, name: String, initial_playlist_ids: Vec<String>) -> bool {
        let trimmed = name.trim();
        if id.trim().is_empty() || trimmed.is_empty() {
            return false;
        }
        let mut store = self.data.write().await;
        if store.playlist_folders.iter().any(|f| f.id == id) {
            return false;
        }
        let mut unique = Vec::new();
        for pid in initial_playlist_ids {
            if !unique.contains(&pid) {
                prune_playlist_from_folders(&mut store, &pid);
                unique.push(pid);
            }
        }
        store.playlist_folders.push(PlaylistFolder {
            id,
            name: trimmed.to_string(),
            playlist_ids: unique,
            collapsed: false,
        });
        self.save(&store).await;
        true
    }

    pub async fn rename_folder(&self, folder_id: &str, name: String) -> bool {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return false;
        }
        let mut store = self.data.write().await;
        let Some(f) = store.playlist_folders.iter_mut().find(|f| f.id == folder_id) else {
            return false;
        };
        if f.name == trimmed {
            return false;
        }
        f.name = trimmed.to_string();
        self.save(&store).await;
        true
    }

    // removes a folder and leaves all its playlists intact at root level
    pub async fn delete_folder(&self, folder_id: &str) -> bool {
        let mut store = self.data.write().await;
        let before = store.playlist_folders.len();
        store.playlist_folders.retain(|f| f.id != folder_id);
        if store.playlist_folders.len() == before {
            return false;
        }
        self.save(&store).await;
        true
    }

    pub async fn toggle_folder_collapsed(&self, folder_id: &str) -> bool {
        let mut store = self.data.write().await;
        let Some(f) = store.playlist_folders.iter_mut().find(|f| f.id == folder_id) else {
            return false;
        };
        f.collapsed = !f.collapsed;
        self.save(&store).await;
        true
    }

    pub async fn set_folder_collapsed(&self, folder_id: &str, collapsed: bool) -> bool {
        let mut store = self.data.write().await;
        let Some(f) = store.playlist_folders.iter_mut().find(|f| f.id == folder_id) else {
            return false;
        };
        if f.collapsed == collapsed {
            return false;
        }
        f.collapsed = collapsed;
        self.save(&store).await;
        true
    }

    // moves a playlist into a folder (expanding it) or back to root, inserting before or after onto_playlist_id
    // automatically drops any emptied folder when dragging the last playlist out
    pub async fn move_playlist_to_folder(
        &self,
        playlist_id: &str,
        folder_id: Option<&str>,
        onto_playlist_id: Option<&str>,
        after: bool,
    ) -> bool {
        if onto_playlist_id == Some(playlist_id) {
            return false;
        }
        let mut store = self.data.write().await;
        let orig_fid = store
            .playlist_folders
            .iter()
            .find(|f| f.playlist_ids.iter().any(|id| id == playlist_id))
            .map(|f| f.id.clone());

        if let Some(target_fid) = folder_id {
            if !store.playlist_folders.iter().any(|f| f.id == target_fid) {
                return false;
            }
            prune_playlist_from_folders(&mut store, playlist_id);
            if let Some(old_fid) = orig_fid.as_deref() {
                if old_fid != target_fid {
                    store.playlist_folders.retain(|f| f.id != old_fid || !f.playlist_ids.is_empty());
                }
            }
            let Some(folder) = store.playlist_folders.iter_mut().find(|f| f.id == target_fid) else {
                return false;
            };
            folder.collapsed = false;
            if let Some(pos) = onto_playlist_id.and_then(|onto| folder.playlist_ids.iter().position(|id| id == onto)) {
                let idx = if after { pos + 1 } else { pos };
                folder.playlist_ids.insert(idx, playlist_id.to_string());
            } else {
                folder.playlist_ids.push(playlist_id.to_string());
            }
            self.save(&store).await;
            return true;
        }

        let removed = prune_playlist_from_folders(&mut store, playlist_id);
        if let Some(old_fid) = orig_fid.as_deref() {
            store.playlist_folders.retain(|f| f.id != old_fid || !f.playlist_ids.is_empty());
        }
        let mut reordered = false;
        if let Some(onto) = onto_playlist_id {
            if let (Some(from), true) = (
                store.playlists.iter().position(|p| p.id == playlist_id),
                store.playlists.iter().any(|p| p.id == onto),
            ) {
                let moved = store.playlists.remove(from);
                if let Some(to) = store.playlists.iter().position(|p| p.id == onto) {
                    let idx = if after { to + 1 } else { to };
                    if idx != from {
                        reordered = true;
                    }
                    store.playlists.insert(idx, moved);
                } else {
                    store.playlists.insert(from, moved);
                }
            } else if let (Some(from), true) = (
                store.saved_collections.iter().position(|c| c.id == playlist_id),
                store.saved_collections.iter().any(|c| c.id == onto),
            ) {
                let moved = store.saved_collections.remove(from);
                if let Some(to) = store.saved_collections.iter().position(|c| c.id == onto) {
                    let idx = if after { to + 1 } else { to };
                    if idx != from {
                        reordered = true;
                    }
                    store.saved_collections.insert(idx, moved);
                } else {
                    store.saved_collections.insert(from, moved);
                }
            }
        }
        if removed || reordered {
            self.save(&store).await;
            return true;
        }
        false
    }

    // Discord-style: creates a new folder directly from two playlists dropped onto each other
    pub async fn group_playlists_into_folder(&self, id: String, name: String, first_id: String, second_id: String) -> bool {
        let trimmed = name.trim();
        if id.trim().is_empty() || trimmed.is_empty() || first_id == second_id {
            return false;
        }
        let mut store = self.data.write().await;
        if store.playlist_folders.iter().any(|f| f.id == id) {
            return false;
        }
        prune_playlist_from_folders(&mut store, &first_id);
        prune_playlist_from_folders(&mut store, &second_id);
        store.playlist_folders.retain(|f| !f.playlist_ids.is_empty());
        store.playlist_folders.push(PlaylistFolder {
            id,
            name: trimmed.to_string(),
            playlist_ids: vec![first_id, second_id],
            collapsed: false,
        });
        self.save(&store).await;
        true
    }

    pub async fn move_folder(&self, folder_id: &str, onto_folder_id: &str) -> bool {
        if folder_id == onto_folder_id {
            return false;
        }
        let mut store = self.data.write().await;
        let (Some(from), Some(to)) = (
            store.playlist_folders.iter().position(|f| f.id == folder_id),
            store.playlist_folders.iter().position(|f| f.id == onto_folder_id),
        ) else {
            return false;
        };
        if from == to {
            return false;
        }
        let moved = store.playlist_folders.remove(from);
        store.playlist_folders.insert(to, moved);
        self.save(&store).await;
        true
    }

    // songs into a playlist, a whole album or playlist at once, saved once instead of once per song, and songs already there are left where they are
    pub async fn add_all_to_playlist(&self, songs: Vec<SongItem>, playlist_id: &str) {
        let _ = self.add_all_to_playlist_returning_new(songs, playlist_id).await;
    }

    // same as add_all_to_playlist, returning only the song IDs newly appended so sync undo can revert them cleanly
    pub async fn add_all_to_playlist_returning_new(&self, songs: Vec<SongItem>, playlist_id: &str) -> Vec<String> {
        let mut store = self.data.write().await;
        for song in &songs {
            Self::upsert_song(&mut store, song);
        }
        let mut added = Vec::new();
        if let Some(p) = store.playlists.iter_mut().find(|p| p.id == playlist_id) {
            for song in songs {
                if !p.song_ids.contains(&song.id) {
                    p.song_ids.push(song.id.clone());
                    added.push(song.id);
                }
            }
        }
        store.mark_list(playlist_id);
        self.save(&store).await;
        added
    }

    // adds songs to a playlist skipping duplicates by exact id or normalized title|primary_artist
    pub async fn add_all_to_playlist_report(&self, songs: Vec<SongItem>, playlist_id: &str) -> AddToPlaylistReport {
        let mut store = self.data.write().await;
        for song in &songs {
            Self::upsert_song(&mut store, song);
        }
        let mut existing_ids: HashSet<String> = HashSet::new();
        let mut existing_keys: HashSet<String> = HashSet::new();
        if let Some(p) = store.playlists.iter().find(|p| p.id == playlist_id) {
            for sid in &p.song_ids {
                existing_ids.insert(sid.clone());
                if let Some(entry) = store.songs.get(sid) {
                    if let Some(key) = song_dedupe_key(&entry.item) {
                        existing_keys.insert(key);
                    }
                }
            }
        } else {
            return AddToPlaylistReport::default();
        }
        let mut report = AddToPlaylistReport::default();
        let mut to_push = Vec::new();
        for song in songs {
            let key = song_dedupe_key(&song);
            let dup_id = !existing_ids.insert(song.id.clone());
            let dup_key = key.as_ref().is_some_and(|k| !existing_keys.insert(k.clone()));
            if dup_id || dup_key {
                report.skipped_duplicates += 1;
            } else {
                to_push.push(song.id);
                report.added += 1;
            }
        }
        if !to_push.is_empty() {
            if let Some(p) = store.playlists.iter_mut().find(|p| p.id == playlist_id) {
                p.song_ids.extend(to_push);
            }
            store.mark_list(playlist_id);
            self.save(&store).await;
        }
        report
    }

    pub async fn remove_from_playlist(&self, song_id: &str, playlist_id: &str) {
        let mut store = self.data.write().await;
        if let Some(p) = store.playlists.iter_mut().find(|p| p.id == playlist_id) {
            p.song_ids.retain(|id| id != song_id);
            store.marks.taken_out(playlist_id, song_id, Self::now_ms());
        }
        self.save(&store).await;
    }
}

pub(super) fn prune_playlist_from_folders(store: &mut StoreData, playlist_id: &str) -> bool {
    let mut changed = false;
    for folder in &mut store.playlist_folders {
        let before = folder.playlist_ids.len();
        folder.playlist_ids.retain(|id| id != playlist_id);
        if folder.playlist_ids.len() != before {
            changed = true;
        }
    }
    changed
}
