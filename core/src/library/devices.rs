// what paired devices send over and what goes back to them

use super::*;

impl Library {
    // folds in a paired device's library, its likes and plays count here, its playlists show read-only, and a like it took back is taken back here too
    pub async fn apply_remote(&self, device_id: &str, device_name: &str, remote: RemoteLibrary, last_sync_at: i64) -> usize {
        let mut store = self.data.write().await;
        let now = Self::now_ms();
        let mut referenced: HashSet<String> = HashSet::new();
        referenced.extend(remote.liked.iter().map(|(id, _)| id.clone()));
        for p in &remote.playlists {
            referenced.extend(p.song_ids.iter().cloned());
        }
        referenced.extend(remote.events.iter().map(|(id, _, _)| id.clone()));
        for id in &referenced {
            if let Some(song) = remote.songs.get(id) {
                Self::upsert_song(&mut store, song);
            }
        }

        let liked_there: HashSet<&str> = remote.liked.iter().map(|(id, _)| id.as_str()).collect();
        let mut changed = 0usize;
        for (id, at) in &remote.liked {
            if let Some(entry) = store.songs.get_mut(id) {
                if entry.liked_at.is_none() {
                    entry.liked_at = Some(if *at > 0 { *at } else { now });
                    changed += 1;
                }
            }
        }
        // only a like the device has already had a chance to hear about can have been taken back there
        if last_sync_at > 0 {
            for entry in store.songs.values_mut() {
                if let Some(at) = entry.liked_at {
                    if at < last_sync_at && remote.known.contains(&entry.id) && !liked_there.contains(entry.id.as_str()) {
                        entry.liked_at = None;
                        changed += 1;
                    }
                }
            }
        }

        let old_covers: Vec<String> = store
            .mirrored
            .iter()
            .filter(|p| p.device_id == device_id)
            .filter_map(|p| p.cover.clone())
            .collect();
        store.mirrored.retain(|p| p.device_id != device_id);
        let mdir = self.mirrored_covers_dir();
        let mut kept_covers: HashSet<String> = HashSet::new();
        for p in remote.playlists {
            let ids: Vec<String> = p.song_ids.into_iter().filter(|id| store.songs.contains_key(id)).collect();
            if ids.is_empty() {
                continue;
            }
            let cover = if let Some(bytes) = p.cover_bytes.filter(|b| !b.is_empty()) {
                let _ = fs::create_dir_all(&mdir);
                let safe_dev: String = device_id.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
                let safe_pid: String = p.id.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
                let ext = if bytes.starts_with(&[0x89, b'P', b'N', b'G']) { "png" } else if bytes.starts_with(b"RIFF") { "webp" } else { "jpg" };
                let dest = mdir.join(format!("{safe_dev}.{safe_pid}.{ext}"));
                if fs::write(&dest, &bytes).is_ok() {
                    let s = dest.to_string_lossy().into_owned();
                    kept_covers.insert(s.clone());
                    Some(s)
                } else {
                    p.cover
                }
            } else {
                if let Some(c) = &p.cover {
                    kept_covers.insert(c.clone());
                }
                p.cover
            };
            store.mirrored.push(MirroredPlaylist {
                id: format!("link:{}:{}", device_id, p.id),
                device_id: device_id.to_string(),
                device_name: device_name.to_string(),
                name: p.name,
                song_ids: ids,
                cover,
                description: p.description,
            });
        }
        for old in old_covers {
            if !kept_covers.contains(&old) && Path::new(&old).starts_with(&mdir) {
                let _ = fs::remove_file(&old);
            }
        }

        let mut have: HashSet<(String, i64)> = store.events.iter().map(|e| (e.song_id.clone(), e.played_at)).collect();
        let mut added = Vec::new();
        for (id, at, play_time) in remote.events {
            if store.songs.contains_key(&id) && have.insert((id.clone(), at)) {
                added.push(PlayEvent { song_id: id, played_at: at, play_time });
            }
        }
        for ev in &added {
            if let Some(entry) = store.songs.get_mut(&ev.song_id) {
                entry.play_count += 1;
                if entry.last_played_at.map(|t| t < ev.played_at).unwrap_or(true) {
                    entry.last_played_at = Some(ev.played_at);
                }
            }
        }
        changed += added.len();
        store.events.extend(added);
        store.events.sort_by_key(|e| e.played_at);
        if store.events.len() > MAX_EVENTS {
            let drop = store.events.len() - MAX_EVENTS;
            store.events.drain(..drop);
        }
        self.save(&store).await;
        changed
    }

    // a device pushed what happened on it, the songs it mentions, its plays, its likes and unlikes
    pub async fn apply_changes(&self, changes: IncomingChanges) {
        let mut store = self.data.write().await;
        let now = Self::now_ms();
        for song in &changes.songs {
            Self::upsert_song(&mut store, song);
        }
        for id in &changes.liked {
            if let Some(entry) = store.songs.get_mut(id) {
                if entry.liked_at.is_none() {
                    entry.liked_at = Some(now);
                }
            }
        }
        for id in &changes.unliked {
            if let Some(entry) = store.songs.get_mut(id) {
                entry.liked_at = None;
            }
        }
        let mut have: HashSet<(String, i64)> = store.events.iter().map(|e| (e.song_id.clone(), e.played_at)).collect();
        for (id, at, play_time) in changes.plays {
            if !store.songs.contains_key(&id) || !have.insert((id.clone(), at)) {
                continue;
            }
            if let Some(entry) = store.songs.get_mut(&id) {
                entry.play_count += 1;
                if entry.last_played_at.map(|t| t < at).unwrap_or(true) {
                    entry.last_played_at = Some(at);
                }
            }
            store.events.push(PlayEvent { song_id: id, played_at: at, play_time });
        }
        store.events.sort_by_key(|e| e.played_at);
        self.save(&store).await;
    }

    // this library for another computer running mochy, likes, playlists and the last months of plays
    pub async fn export(&self) -> serde_json::Value {
        let store = self.data.read().await;
        let since = Self::now_ms() - 120 * 86_400_000;
        let mut ids: HashSet<&str> = HashSet::new();
        let liked: Vec<serde_json::Value> = store
            .songs
            .values()
            .filter(|s| Self::journaled(&s.item))
            .filter_map(|s| s.liked_at.map(|at| (s, at)))
            .map(|(s, at)| {
                ids.insert(s.id.as_str());
                serde_json::json!({ "id": s.id, "at": at })
            })
            .collect();
        let playlists: Vec<serde_json::Value> = store
            .playlists
            .iter()
            .map(|p| {
                ids.extend(p.song_ids.iter().map(|s| s.as_str()));
                let mut obj = serde_json::json!({ "id": p.id, "name": p.name, "songIds": p.song_ids });
                if let Some(desc) = &p.description {
                    obj["description"] = serde_json::json!(desc);
                }
                if let Some(cover) = &p.cover {
                    if let Some(data_uri) = cover_as_data_uri(cover) {
                        obj["cover"] = serde_json::json!(data_uri);
                    } else {
                        obj["cover"] = serde_json::json!(cover);
                    }
                }
                obj
            })
            .collect();
        let events: Vec<serde_json::Value> = store
            .events
            .iter()
            .filter(|e| e.played_at >= since)
            .map(|e| {
                ids.insert(e.song_id.as_str());
                serde_json::json!({ "songId": e.song_id, "at": e.played_at, "playTime": e.play_time })
            })
            .collect();
        let songs: Vec<&SongItem> = ids
            .iter()
            .filter_map(|id| store.songs.get(*id))
            .map(|s| &s.item)
            .filter(|s| Self::journaled(s))
            .collect();
        serde_json::json!({ "songs": songs, "liked": liked, "playlists": playlists, "events": events })
    }

    pub async fn forget_device(&self, device_id: &str) {
        let mut store = self.data.write().await;
        let mdir = self.mirrored_covers_dir();
        for p in store.mirrored.iter().filter(|p| p.device_id == device_id) {
            if let Some(c) = &p.cover {
                if Path::new(c).starts_with(&mdir) {
                    let _ = fs::remove_file(c);
                }
            }
        }
        store.mirrored.retain(|p| p.device_id != device_id);
        let prefix = format!("link:{device_id}:");
        store.shown_mirrored.retain(|id| !id.starts_with(&prefix));
        self.save(&store).await;
    }
}
