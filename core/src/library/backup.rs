// the library as one file to keep, look into and bring back

use super::*;

impl Library {
    pub async fn export_json(&self) -> Result<String, String> {
        self.export_backup(crate::backup::BackupScope::all(), &[]).await
    }

    pub async fn import_json(&self, raw: &str) -> Result<LibrarySnapshot, String> {
        let scope = crate::backup::BackupScope {
            keep_machine_prefs: false,
            ..crate::backup::BackupScope::all()
        };
        let (snap, _) = self.import_backup(raw, scope, crate::backup::BackupMode::Replace).await?;
        Ok(snap)
    }

    pub async fn backup_summary(&self, modules_count: usize) -> crate::backup::BackupSummary {
        let store = self.data.read().await;
        let all_lyrics = crate::offline::load_all_lyrics(&self.data_dir());
        let mut custom_covers = 0usize;
        let mut cover_bytes = 0usize;
        for p in &store.playlists {
            if let Some(len) = p.cover.as_deref().and_then(local_cover_len) {
                custom_covers += 1;
                cover_bytes += len;
            }
        }
        for c in &store.saved_collections {
            if let Some(len) = c.custom_cover.as_deref().and_then(local_cover_len) {
                custom_covers += 1;
                cover_bytes += len;
            }
        }
        for e in store.song_edits.values() {
            if let Some(len) = e.cover.as_deref().and_then(local_cover_len) {
                custom_covers += 1;
                cover_bytes += len;
            }
        }
        let lyrics_bytes: usize = all_lyrics.values().map(|(raw, _)| raw.len()).sum();
        let base_bytes = serde_json::to_vec(&*store).map(|v| v.len()).unwrap_or(0);
        let b64_overhead = cover_bytes.saturating_mul(4) / 3;
        let mod_estimate = modules_count.saturating_mul(600);
        let mut summary = summarize_store(&store, all_lyrics.len(), modules_count, custom_covers, true);
        summary.estimated_bytes = base_bytes + lyrics_bytes + b64_overhead + mod_estimate + 512;
        summary
    }

    pub async fn export_backup(
        &self,
        scope: crate::backup::BackupScope,
        modules: &[crate::modules::Module],
    ) -> Result<String, String> {
        let store = self.data.read().await;
        let mut filtered = StoreData::default();
        let mut playlist_cover_data = serde_json::Map::new();
        let mut song_edit_cover_data = serde_json::Map::new();
        let mut imported_lyrics = serde_json::Map::new();

        if scope.library {
            filtered.playlists = store.playlists.clone();
            filtered.saved_collections = store.saved_collections.clone();
            filtered.playlist_folders = store.playlist_folders.clone();
            filtered.followed_artists = store.followed_artists.clone();
            filtered.liked_order = store.liked_order.clone();
            let mut keep_ids: HashSet<&str> = HashSet::new();
            for p in &store.playlists {
                for sid in &p.song_ids {
                    keep_ids.insert(sid.as_str());
                }
                if let Some(uri) = p.cover.as_deref().and_then(cover_as_data_uri) {
                    playlist_cover_data.insert(p.id.clone(), serde_json::Value::String(uri));
                }
            }
            for c in &store.saved_collections {
                if let Some(uri) = c.custom_cover.as_deref().and_then(cover_as_data_uri) {
                    playlist_cover_data.insert(c.id.clone(), serde_json::Value::String(uri));
                }
            }
            for (id, s) in &store.songs {
                if s.liked_at.is_some() || keep_ids.contains(id.as_str()) {
                    let mut copy = s.clone();
                    if !scope.history {
                        copy.play_count = 0;
                        copy.last_played_at = None;
                        copy.listened_ms = 0;
                    }
                    filtered.songs.insert(id.clone(), copy);
                }
            }
        }

        if scope.history {
            filtered.events = store.events.clone();
            filtered.skips = store.skips.clone();
            filtered.song_genres = store.song_genres.clone();
            let mut event_ids: HashSet<&str> = HashSet::new();
            for ev in &store.events {
                event_ids.insert(ev.song_id.as_str());
            }
            for (id, s) in &store.songs {
                if s.play_count > 0 || s.last_played_at.is_some() || s.listened_ms > 0 || event_ids.contains(id.as_str()) {
                    if let Some(existing) = filtered.songs.get_mut(id) {
                        existing.play_count = s.play_count;
                        existing.last_played_at = s.last_played_at;
                        existing.listened_ms = s.listened_ms;
                    } else {
                        let mut copy = s.clone();
                        if !scope.library {
                            copy.liked_at = None;
                        }
                        filtered.songs.insert(id.clone(), copy);
                    }
                }
            }
        }

        if scope.per_song {
            filtered.song_tunings = store.song_tunings.clone();
            filtered.song_edits = store.song_edits.clone();
            filtered.lyrics_offsets = store.lyrics_offsets.clone();
            filtered.ai_artists = store.ai_artists.clone();
            for (song_id, edit) in &store.song_edits {
                if let Some(uri) = edit.cover.as_deref().and_then(cover_as_data_uri) {
                    song_edit_cover_data.insert(song_id.clone(), serde_json::Value::String(uri));
                }
            }
            for (song_id, (raw, _)) in crate::offline::load_all_lyrics(&self.data_dir()) {
                imported_lyrics.insert(song_id, serde_json::Value::String(raw));
            }
        }

        if scope.settings {
            filtered.settings = crate::backup::sanitize_settings_for_export(&store.settings);
        }

        let custom_covers = playlist_cover_data.len() + song_edit_cover_data.len();
        let exported_modules = if scope.modules { modules.len() } else { 0 };
        let mut summary = summarize_store(
            &filtered,
            imported_lyrics.len(),
            exported_modules,
            custom_covers,
            scope.settings,
        );

        let mut value = serde_json::to_value(&filtered).map_err(|e| e.to_string())?;
        if let Some(obj) = value.as_object_mut() {
            if !scope.settings {
                obj.remove("settings");
            }
            if !playlist_cover_data.is_empty() {
                obj.insert("playlistCoverData".into(), serde_json::Value::Object(playlist_cover_data));
            }
            if !song_edit_cover_data.is_empty() {
                obj.insert("songEditCoverData".into(), serde_json::Value::Object(song_edit_cover_data));
            }
            if !imported_lyrics.is_empty() {
                obj.insert("importedLyrics".into(), serde_json::Value::Object(imported_lyrics));
            }
            if scope.modules && !modules.is_empty() {
                if let Ok(arr) = serde_json::to_value(modules) {
                    obj.insert("modules".into(), arr);
                }
            }
            obj.insert("backupFormat".into(), serde_json::Value::String(crate::backup::BACKUP_FORMAT_TAG.into()));
            obj.insert("schemaVersion".into(), serde_json::json!(crate::backup::BACKUP_SCHEMA_VERSION));
            obj.insert("appVersion".into(), serde_json::Value::String(env!("CARGO_PKG_VERSION").into()));
            obj.insert("exportedAt".into(), serde_json::json!(Self::now_ms()));
            if !store.settings.device_name.trim().is_empty() {
                obj.insert("deviceName".into(), serde_json::Value::String(store.settings.device_name.clone()));
            }
            if let Ok(inc) = serde_json::to_value(scope) {
                obj.insert("included".into(), inc);
            }
            let est = serde_json::to_vec(&*obj).map(|v| v.len()).unwrap_or(0);
            summary.estimated_bytes = est;
            if let Ok(sum_val) = serde_json::to_value(&summary) {
                obj.insert("summary".into(), sum_val);
            }
        }
        serde_json::to_string_pretty(&value).map_err(|e| e.to_string())
    }

    pub fn preview_backup(
        raw: &str,
        file_name: String,
        file_path: String,
    ) -> Result<crate::backup::BackupPreview, String> {
        let value: serde_json::Value =
            serde_json::from_str(raw).map_err(|e| format!("Invalid backup file: {e}"))?;
        let obj = value
            .as_object()
            .ok_or_else(|| "Invalid backup file: expected a JSON object.".to_string())?;
        const KNOWN_KEYS: &[&str] = &[
            "schemaVersion",
            "backupFormat",
            "songs",
            "playlists",
            "events",
            "settings",
            "savedCollections",
            "followedArtists",
            "songTunings",
            "songEdits",
            "lyricsOffsets",
            "importedLyrics",
            "modules",
        ];
        if !KNOWN_KEYS.iter().any(|k| obj.contains_key(*k)) {
            return Err("This JSON file does not look like a Natki backup.".into());
        }
        let schema_version = obj
            .get("schemaVersion")
            .and_then(|v| v.as_u64())
            .map(|v| v as u32)
            .unwrap_or(1);
        let app_version = obj
            .get("appVersion")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let exported_at = obj.get("exportedAt").and_then(|v| v.as_i64());
        let device_name = obj
            .get("deviceName")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let has_settings = obj.contains_key("settings");
        let imported_lyrics = obj
            .get("importedLyrics")
            .and_then(|v| v.as_object())
            .map_or(0, |m| m.len());
        let modules_count = obj
            .get("modules")
            .and_then(|v| v.as_array())
            .map_or(0, |a| a.len());
        let custom_covers = obj
            .get("playlistCoverData")
            .and_then(|v| v.as_object())
            .map_or(0, |m| m.len())
            + obj
                .get("songEditCoverData")
                .and_then(|v| v.as_object())
                .map_or(0, |m| m.len());

        let parsed: StoreData =
            serde_json::from_value(value.clone()).map_err(|e| format!("Invalid backup file: {e}"))?;
        let mut summary = summarize_store(&parsed, imported_lyrics, modules_count, custom_covers, has_settings);
        summary.estimated_bytes = raw.len();

        let mut available = summary.available_scope();
        if let Some(inc_val) = obj.get("included") {
            if let Ok(inc) = serde_json::from_value::<crate::backup::BackupScope>(inc_val.clone()) {
                available = available.intersect(&inc);
            }
        }
        Ok(crate::backup::BackupPreview {
            file_name,
            file_path,
            schema_version,
            app_version,
            exported_at,
            device_name,
            summary,
            available,
            raw_bytes: raw.len(),
        })
    }

    pub async fn import_backup(
        &self,
        raw: &str,
        scope: crate::backup::BackupScope,
        mode: crate::backup::BackupMode,
    ) -> Result<(LibrarySnapshot, crate::backup::BackupSummary), String> {
        let preview = Self::preview_backup(raw, String::new(), String::new())?;
        let mut parsed: StoreData =
            serde_json::from_str(raw).map_err(|e| format!("Invalid backup file: {e}"))?;

        // best-effort local safety snapshot before modifying any data
        if let Ok(snap_json) = self.export_backup(crate::backup::BackupScope::all(), &[]).await {
            let _ = crate::backup::write_auto_backup(&self.data_dir(), "pre-import", &snap_json);
        }

        let dir = self.data_dir();
        let covers_dir = self.covers_dir();

        if scope.library {
            if let Some(serde_json::Value::Object(map)) = parsed.extra.remove("playlistCoverData") {
                let _ = fs::create_dir_all(&covers_dir);
                for p in &mut parsed.playlists {
                    if let Some(dest) = restore_cover_entry(&covers_dir, "img", &p.id, map.get(&p.id)) {
                        p.cover = Some(dest);
                    }
                }
                for c in &mut parsed.saved_collections {
                    if let Some(dest) = restore_cover_entry(&covers_dir, "img", &c.id, map.get(&c.id)) {
                        c.custom_cover = Some(dest);
                    }
                }
            }
        }

        if scope.per_song {
            if let Some(serde_json::Value::Object(map)) = parsed.extra.remove("songEditCoverData") {
                let _ = fs::create_dir_all(&covers_dir);
                for (song_id, edit) in &mut parsed.song_edits {
                    if let Some(dest) = restore_cover_entry(&covers_dir, "song_edit", song_id, map.get(song_id)) {
                        edit.cover = Some(dest);
                    }
                }
            }
            if let Some(serde_json::Value::Object(lyrics_map)) = parsed.extra.remove("importedLyrics") {
                for (song_id, value) in lyrics_map {
                    if let Some(text) = value.as_str() {
                        let should_write = matches!(mode, crate::backup::BackupMode::Replace)
                            || crate::offline::load_lyrics(&dir, &song_id).is_none();
                        if should_write {
                            let _ = crate::offline::save_lyrics(&dir, &song_id, text);
                        }
                    }
                }
            }
        }

        {
            let mut store = self.data.write().await;

            if scope.library {
                let playlist_song_ids: HashSet<String> = parsed
                    .playlists
                    .iter()
                    .flat_map(|p| p.song_ids.iter().cloned())
                    .collect();
                match mode {
                    crate::backup::BackupMode::Replace => {
                        for s in store.songs.values_mut() {
                            s.liked_at = None;
                        }
                        for (id, inc) in &parsed.songs {
                            if inc.liked_at.is_some() || playlist_song_ids.contains(id) {
                                if let Some(existing) = store.songs.get_mut(id) {
                                    existing.item = inc.item.clone();
                                    existing.liked_at = inc.liked_at;
                                    if scope.history {
                                        existing.play_count = inc.play_count;
                                        existing.last_played_at = inc.last_played_at;
                                        existing.listened_ms = inc.listened_ms;
                                    }
                                } else {
                                    let mut copy = inc.clone();
                                    if !scope.history {
                                        copy.play_count = 0;
                                        copy.last_played_at = None;
                                        copy.listened_ms = 0;
                                    }
                                    store.songs.insert(id.clone(), copy);
                                }
                            }
                        }
                        store.playlists = parsed.playlists.clone();
                        store.saved_collections = parsed.saved_collections.clone();
                        store.playlist_folders = parsed.playlist_folders.clone();
                        store.followed_artists = parsed.followed_artists.clone();
                        store.liked_order = parsed.liked_order.clone();
                    }
                    crate::backup::BackupMode::Merge => {
                        for (id, inc) in &parsed.songs {
                            if inc.liked_at.is_some() || playlist_song_ids.contains(id) {
                                if let Some(existing) = store.songs.get_mut(id) {
                                    if existing.liked_at.is_none() {
                                        existing.liked_at = inc.liked_at;
                                    }
                                } else {
                                    let mut copy = inc.clone();
                                    if !scope.history {
                                        copy.play_count = 0;
                                        copy.last_played_at = None;
                                        copy.listened_ms = 0;
                                    }
                                    store.songs.insert(id.clone(), copy);
                                }
                            }
                        }
                        if !parsed.liked_order.is_empty() {
                            if store.liked_order.is_empty() {
                                store.liked_order = ordered_liked_ids(&store);
                            }
                            let mut seen: HashSet<String> = store.liked_order.iter().cloned().collect();
                            for id in &parsed.liked_order {
                                if seen.insert(id.clone()) {
                                    store.liked_order.push(id.clone());
                                }
                            }
                        }
                        for inc_pl in &parsed.playlists {
                            if let Some(existing) = store.playlists.iter_mut().find(|p| p.id == inc_pl.id) {
                                let mut seen: HashSet<String> = existing.song_ids.iter().cloned().collect();
                                for sid in &inc_pl.song_ids {
                                    if seen.insert(sid.clone()) {
                                        existing.song_ids.push(sid.clone());
                                    }
                                }
                                if existing.cover.is_none() && inc_pl.cover.is_some() {
                                    existing.cover = inc_pl.cover.clone();
                                }
                                if existing.description.is_none() && inc_pl.description.is_some() {
                                    existing.description = inc_pl.description.clone();
                                }
                            } else {
                                store.playlists.push(inc_pl.clone());
                            }
                        }
                        let mut seen_saved: HashSet<String> = store.saved_collections.iter().map(|c| c.id.clone()).collect();
                        for inc_col in &parsed.saved_collections {
                            if seen_saved.insert(inc_col.id.clone()) {
                                store.saved_collections.push(inc_col.clone());
                            }
                        }
                        let mut assigned_in_folders: HashSet<String> = store
                            .playlist_folders
                            .iter()
                            .flat_map(|f| f.playlist_ids.iter().cloned())
                            .collect();
                        for inc_folder in &parsed.playlist_folders {
                            let unassigned: Vec<String> = inc_folder
                                .playlist_ids
                                .iter()
                                .filter(|pid| assigned_in_folders.insert((*pid).clone()))
                                .cloned()
                                .collect();
                            if let Some(existing) = store.playlist_folders.iter_mut().find(|f| f.id == inc_folder.id) {
                                existing.playlist_ids.extend(unassigned);
                            } else if !unassigned.is_empty() || inc_folder.playlist_ids.is_empty() {
                                store.playlist_folders.push(PlaylistFolder {
                                    id: inc_folder.id.clone(),
                                    name: inc_folder.name.clone(),
                                    playlist_ids: unassigned,
                                    collapsed: inc_folder.collapsed,
                                });
                            }
                        }
                        let mut seen_artists: HashSet<String> = store.followed_artists.iter().map(|a| a.id.clone()).collect();
                        for inc_artist in &parsed.followed_artists {
                            if seen_artists.insert(inc_artist.id.clone()) {
                                store.followed_artists.push(inc_artist.clone());
                            }
                        }
                    }
                }
            }

            if scope.history {
                match mode {
                    crate::backup::BackupMode::Replace => {
                        if !scope.library {
                            for s in store.songs.values_mut() {
                                s.play_count = 0;
                                s.last_played_at = None;
                                s.listened_ms = 0;
                            }
                        }
                        for (id, inc) in &parsed.songs {
                            if inc.play_count > 0 || inc.last_played_at.is_some() || inc.listened_ms > 0 {
                                if let Some(existing) = store.songs.get_mut(id) {
                                    existing.play_count = inc.play_count;
                                    existing.last_played_at = inc.last_played_at;
                                    existing.listened_ms = inc.listened_ms;
                                } else {
                                    let mut copy = inc.clone();
                                    if !scope.library {
                                        copy.liked_at = None;
                                    }
                                    store.songs.insert(id.clone(), copy);
                                }
                            }
                        }
                        store.events = parsed.events.clone();
                        store.skips = parsed.skips.clone();
                        store.song_genres = parsed.song_genres.clone();
                    }
                    crate::backup::BackupMode::Merge => {
                        for (id, inc) in &parsed.songs {
                            if inc.play_count > 0 || inc.last_played_at.is_some() || inc.listened_ms > 0 {
                                if let Some(existing) = store.songs.get_mut(id) {
                                    existing.play_count = existing.play_count.max(inc.play_count);
                                    existing.last_played_at = existing.last_played_at.max(inc.last_played_at);
                                    existing.listened_ms = existing.listened_ms.max(inc.listened_ms);
                                } else {
                                    let mut copy = inc.clone();
                                    if !scope.library {
                                        copy.liked_at = None;
                                    }
                                    store.songs.insert(id.clone(), copy);
                                }
                            }
                        }
                        let mut seen_events: HashSet<(String, i64)> =
                            store.events.iter().map(|e| (e.song_id.clone(), e.played_at)).collect();
                        for ev in &parsed.events {
                            if seen_events.insert((ev.song_id.clone(), ev.played_at)) {
                                store.events.push(ev.clone());
                            }
                        }
                        store.events.sort_by_key(|e| e.played_at);
                        if store.events.len() > MAX_EVENTS {
                            let drop = store.events.len() - MAX_EVENTS;
                            store.events.drain(..drop);
                        }
                        let mut seen_skips: HashSet<(String, i64)> =
                            store.skips.iter().map(|s| (s.song_id.clone(), s.at)).collect();
                        for sk in &parsed.skips {
                            if seen_skips.insert((sk.song_id.clone(), sk.at)) {
                                store.skips.push(sk.clone());
                            }
                        }
                        store.skips.sort_by_key(|s| s.at);
                        if store.skips.len() > MAX_SKIPS {
                            let drop = store.skips.len() - MAX_SKIPS;
                            store.skips.drain(..drop);
                        }
                        for (k, v) in &parsed.song_genres {
                            store.song_genres.entry(k.clone()).or_insert_with(|| v.clone());
                        }
                    }
                }
            }

            if scope.per_song {
                match mode {
                    crate::backup::BackupMode::Replace => {
                        store.song_tunings = parsed.song_tunings;
                        store.song_edits = parsed.song_edits;
                        store.lyrics_offsets = parsed.lyrics_offsets;
                        store.ai_artists = parsed.ai_artists;
                    }
                    crate::backup::BackupMode::Merge => {
                        for (k, v) in parsed.song_tunings {
                            store.song_tunings.entry(k).or_insert(v);
                        }
                        for (k, v) in parsed.song_edits {
                            store.song_edits.entry(k).or_insert(v);
                        }
                        for (k, v) in parsed.lyrics_offsets {
                            store.lyrics_offsets.entry(k).or_insert(v);
                        }
                        for (k, v) in parsed.ai_artists {
                            store.ai_artists.entry(k).or_insert(v);
                        }
                    }
                }
            }

            if scope.settings && preview.summary.has_settings {
                let mut next = parsed.settings;
                let current = self.with_sign_ins(&store.settings);
                if scope.keep_machine_prefs {
                    crate::backup::preserve_machine_prefs(&mut next, &current);
                }
                crate::backup::keep_sign_ins(&mut next, &current);
                store.settings = self.without_sign_ins(next);
            }

            self.save(&store).await;
        }
        Ok((self.snapshot().await, preview.summary))
    }
}

pub(super) fn restore_cover_entry(
    covers_dir: &Path,
    prefix: &str,
    key: &str,
    uri_val: Option<&serde_json::Value>,
) -> Option<String> {
    let uri = uri_val.and_then(|v| v.as_str())?;
    let (bytes, ext) = decode_data_uri(uri)?;
    let safe: String = key.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    let dest = covers_dir.join(format!("{prefix}.{safe}.restored.{ext}"));
    fs::write(&dest, &bytes).ok()?;
    Some(dest.to_string_lossy().into_owned())
}

pub(super) fn summarize_store(
    store: &StoreData,
    imported_lyrics: usize,
    modules: usize,
    custom_covers: usize,
    has_settings: bool,
) -> crate::backup::BackupSummary {
    let liked_songs = store.songs.values().filter(|s| s.liked_at.is_some()).count();
    let event_ms: i64 = store.events.iter().map(|e| e.play_time.max(0)).sum();
    let song_ms: i64 = store.songs.values().map(|s| s.listened_ms.max(0)).sum();
    let listened_ms = if event_ms > 0 { event_ms } else { song_ms };
    crate::backup::BackupSummary {
        liked_songs,
        playlists: store.playlists.len(),
        saved_collections: store.saved_collections.len(),
        playlist_folders: store.playlist_folders.len(),
        followed_artists: store.followed_artists.len(),
        play_events: store.events.len(),
        listening_minutes: (listened_ms / 60_000) as usize,
        song_tunings: store.song_tunings.len(),
        song_edits: store.song_edits.len(),
        lyrics_offsets: store.lyrics_offsets.len(),
        imported_lyrics,
        ai_artists: store.ai_artists.len(),
        modules,
        has_settings,
        custom_covers,
        estimated_bytes: 0,
    }
}
