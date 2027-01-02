// keeping the libraries, lyrics and profile of paired devices the same

use super::*;
use crate::storage::{self, WriteOptions};
use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;

// a picture bigger than this stays where it is
const MOST_PHOTO: usize = 2 << 20;

impl LinkHub {
    // a like or a playlist edit comes over within a heartbeat, while plays alone wait for the longer gap
    pub(super) async fn maybe_sync(&self, id: &str, hello: &Value) {
        let Some(device) = self.store.read().await.devices.iter().find(|d| d.id == id).cloned() else { return };
        if !device.mirror_library || hello.get("mirror").and_then(|v| v.as_bool()) == Some(false) {
            return;
        }
        let since = now_ms() - device.last_sync_at;
        let head = self.library.journal_head().await;
        let lib_changed = {
            let marks = self.synced_lib.read().await;
            let mark = marks.get(id).cloned();
            hello.get("lib").and_then(|v| v.as_str()).map(|l| Some(l.to_string()) != mark).unwrap_or(false)
        };
        let playlists_now = playlists_mark(&self.library.own_playlists().await);
        let lists_changed = self.pushed_lists.read().await.get(id).is_some_and(|prev| *prev != playlists_now);
        let rev_changed = {
            let marks = self.synced_rev.read().await;
            let mark = marks.get(id).copied();
            hello.get("rev").and_then(|v| v.as_i64()).map(|r| Some(r) != mark).unwrap_or(false)
        };
        let ours = head > device.pushed_seq || lists_changed;
        let came_back = self.returned.lock().await.remove(id);
        if came_back || device.last_sync_at == 0 || since > AUTO_SYNC_GAP_MS || ((lib_changed || rev_changed || ours) && since > MIN_SYNC_GAP_MS) {
            let _ = self.sync(id).await;
        }
    }

    // sync

    pub(super) async fn set_status(&self, id: &str, phase: &str, message: Option<String>) {
        self.sync_status.write().await.insert(id.to_string(), SyncStatus { phase: phase.into(), at: now_ms(), message });
        self.changed();
    }

    // sends what happened here, then takes the device's library and its list of song files, as far as each side allows
    pub async fn sync(&self, id: &str) -> Result<String, String> {
        {
            let mut busy = self.syncing.lock().await;
            if !busy.insert(id.to_string()) {
                return Err("Already syncing".into());
            }
        }
        let result = self.sync_inner(id).await;
        self.syncing.lock().await.remove(id);
        match &result {
            Ok(summary) => {
                if let Some(live) = self.live_device(id).await {
                    if let Some(lib) = live.lib {
                        self.synced_lib.write().await.insert(id.to_string(), lib);
                    }
                    if let Some(rev) = live.rev {
                        self.synced_rev.write().await.insert(id.to_string(), rev);
                    }
                }
                self.set_status(id, "synced", (!summary.is_empty()).then(|| summary.clone())).await;
                self.emit("library://changed", Value::Null);
            }
            Err(e) => self.set_status(id, "failed", Some(e.clone())).await,
        }
        result
    }

    pub(super) async fn sync_inner(&self, id: &str) -> Result<String, String> {
        let device = self.store.read().await.devices.iter().find(|d| d.id == id).cloned().ok_or("Not paired")?;
        if device.kind == PHONE {
            return Err(format!("{} syncs by itself when it's on this Wi-Fi", device.name));
        }
        let mut live = match self.live_device(id).await {
            Some(l) => l,
            None => {
                self.hello(id).await;
                self.live_device(id).await.ok_or_else(|| format!("{} isn't around", device.name))?
            }
        };
        if live.rev.is_none() && self.hello(id).await.is_some() {
            if let Some(refreshed) = self.live_device(id).await {
                live = refreshed;
            }
        }
        self.set_status(id, "syncing", None).await;
        let base = live.base();
        let mut summary = Vec::new();
        self.sync_profile_from_peer(id, &base, &live.key, live.user.as_deref(), live.avatar.as_deref(), false).await;

        if device.mirror_library {
            // push first, so what was liked here is already there when its library comes back
            let (entries, songs, head) = self.library.journal_since(device.pushed_seq).await;
            let first = device.last_sync_at == 0;
            let extra = if first { self.library.all_liked().await } else { Vec::new() };
            let playlists = self.library.own_playlists().await;
            let list_mark = playlists_mark(&playlists);
            if !entries.is_empty() || !extra.is_empty() || !playlists.is_empty() {
                let body = snapshot::changes_body(&entries, &songs, &extra, &playlists, device.kind != KIND);
                let sent = self.signed(&self.client, format!("{}/changes", base), (&live.id, &live.key), Some(&body)).send().await;
                match sent {
                    Ok(r) if r.status().is_success() => {
                        self.pushed_lists.write().await.insert(id.to_string(), list_mark);
                        summary.push(format!("sent {} changes", entries.len() + extra.len()));
                    }
                    Ok(r) if r.status().as_u16() == 403 => {}
                    _ => return Err(format!("Couldn't send changes to {}", device.name)),
                }
            }
            self.with_device(id, |d| d.pushed_seq = head).await;

            let r = self.signed(&self.client, format!("{}/library.json", base), (&live.id, &live.key), None).timeout(Duration::from_secs(180)).send().await.map_err(|e| e.to_string())?;
            let remote = if r.status().as_u16() == 403 {
                None
            } else {
                let v: Value = r.json().await.map_err(|e| e.to_string())?;
                Some(snapshot::read_json(&v, id))
            };
            if let Some(mut remote) = remote {
                // fetch any phone-local custom playlist cover images over LAN so they stay cached offline too
                for pl in &mut remote.playlists {
                    if pl.cover_bytes.is_none() && pl.cover.as_deref().is_some_and(|c| c.starts_with("link-playlist-art:")) {
                        for ep in [format!("/playlist-cover/{}", pl.id), format!("/cover/playlist/{}", pl.id)] {
                            if let Ok(resp) = self.signed(&self.client, format!("{}{}", base, ep), (&live.id, &live.key), None).send().await {
                                if resp.status().is_success() {
                                    if let Ok(bytes) = resp.bytes().await {
                                        if !bytes.is_empty() && bytes.len() <= 2 * 1024 * 1024 {
                                            pl.cover_bytes = Some(bytes.to_vec());
                                            break;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                let (songs, liked, lists) = self.take_library(&device, remote).await;
                summary.push(format!("{} likes, {} playlists", liked, lists));
                self.pull_files(id, &base, &live.key, Some(&songs)).await;
            } else {
                self.pull_files(id, &base, &live.key, None).await;
            }
            let synced_lyrics = self.sync_lyrics_with_peer(id, &base, &live.key).await;
            if synced_lyrics > 0 {
                summary.push(format!("{synced_lyrics} lyrics"));
            }
        } else {
            self.pull_files(id, &base, &live.key, None).await;
        }

        self.with_device(id, |d| d.last_sync_at = now_ms()).await;
        self.prune_journal().await;
        Ok(summary.join(", "))
    }

    pub(super) async fn sync_lyrics_with_peer(&self, id: &str, base: &str, key: &str) -> usize {
        let Ok(resp) = self
            .signed(&self.client, format!("{}/lyrics", base), (id, key), None)
            .timeout(Duration::from_secs(15))
            .send()
            .await
        else {
            return 0;
        };
        if !resp.status().is_success() {
            return 0;
        }
        let Ok(remote_list) = resp.json::<Vec<Value>>().await else {
            return 0;
        };
        let mut remote_map: HashMap<String, i64> = HashMap::new();
        for entry in remote_list {
            if let Some(song_id) = entry.get("songId").and_then(|v| v.as_str()) {
                let updated = entry.get("updatedAt").and_then(|v| v.as_i64()).unwrap_or(0);
                remote_map.insert(song_id.to_string(), updated);
            }
        }

        let data_dir = self.library.data_dir();
        let local_map: HashMap<String, i64> = crate::offline::list_lyrics(&data_dir).into_iter().collect();

        let mut pulled = 0usize;
        for (song_id, remote_ms) in &remote_map {
            let need_pull = local_map
                .get(song_id)
                .is_none_or(|&local_ms| *remote_ms > local_ms + 1000);
            if !need_pull {
                continue;
            }
            let Ok(r) = self
                .signed(&self.client, format!("{}/lyrics/{}", base, song_id), (id, key), None)
                .timeout(Duration::from_secs(15))
                .send()
                .await
            else {
                continue;
            };
            if !r.status().is_success() {
                continue;
            }
            let header_ms = r
                .headers()
                .get("x-natki-updated-at")
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.parse::<i64>().ok())
                .unwrap_or(*remote_ms);
            if let Ok(text) = r.text().await {
                if matches!(crate::offline::save_lyrics_if_newer(&data_dir, song_id, &text, header_ms), Ok(true)) {
                    pulled += 1;
                }
            }
        }

        let mut push_batch: Vec<Value> = Vec::new();
        let mut push_bytes = 0usize;
        for (song_id, local_ms) in &local_map {
            let need_push = remote_map
                .get(song_id)
                .is_none_or(|&remote_ms| *local_ms > remote_ms + 1000);
            if !need_push {
                continue;
            }
            let Some(raw) = crate::offline::load_lyrics(&data_dir, song_id) else {
                continue;
            };
            if !push_batch.is_empty() && (push_batch.len() >= 50 || push_bytes + raw.len() > 700 * 1024) {
                let body = json!({ "items": std::mem::take(&mut push_batch) });
                push_bytes = 0;
                let _ = self
                    .signed(&self.client, format!("{}/lyrics", base), (id, key), Some(&body))
                    .timeout(Duration::from_secs(20))
                    .send()
                    .await;
            }
            push_bytes += raw.len();
            push_batch.push(json!({ "songId": song_id, "raw": raw, "updatedAt": *local_ms }));
        }
        if !push_batch.is_empty() {
            let body = json!({ "items": push_batch });
            let _ = self
                .signed(&self.client, format!("{}/lyrics", base), (id, key), Some(&body))
                .timeout(Duration::from_secs(20))
                .send()
                .await;
        }

        if pulled > 0 {
            self.emit("lyrics://changed", Value::Null);
        }
        pulled
    }

    // a phone's library folded into this one, over the wi-fi or out of its cloud backup, its plays counted only once
    pub(super) async fn take_library(&self, device: &PairedDevice, mut remote: RemoteLibrary) -> (HashMap<String, SongItem>, usize, usize) {
        // the phone's copies of this computer's own playlists aren't brought back as if they were the phone's
        let echo = format!("pc:{}:", self.id());
        remote.playlists.retain(|p| !p.id.starts_with(&echo));
        // on the clock the device writes its own plays with, so the next read asks only for what came after it
        let newest = remote.events_mark.unwrap_or(device.events_mark);
        let songs = remote.songs.clone();
        let liked = remote.liked.len();
        let lists = remote.playlists.len();
        self.library.apply_remote(&device.id, &device.name, remote, device.last_sync_at).await;
        self.with_device(&device.id, |d| d.events_mark = d.events_mark.max(newest)).await;
        (songs, liked, lists)
    }

    pub(super) async fn with_device(&self, id: &str, change: impl FnOnce(&mut PairedDevice)) {
        {
            let mut store = self.store.write().await;
            if let Some(d) = store.devices.iter_mut().find(|d| d.id == id) {
                change(d);
            }
        }
        self.save().await;
    }

    pub(super) async fn prune_journal(&self) {
        let store = self.store.read().await;
        let lowest = store.devices.iter().filter(|d| d.mirror_library && d.kind != "tv").map(|d| d.pushed_seq).min();
        drop(store);
        // what hasn't gone up to the cloud yet stays too, while this computer uploads there
        let uploaded = {
            let state = self.cloud.lock().await;
            state.account.as_ref().filter(|a| a.auto).map(|_| state.head)
        };
        let lowest = match (lowest, uploaded) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        if let Some(lowest) = lowest {
            self.library.prune_journal(lowest).await;
        }
    }

    // pulls the paired phone's username and profile photo so onboarding and Profiles reflect the phone profile
    pub async fn sync_profile_from_device(&self, id: &str) -> Result<(), String> {
        let device = self.store.read().await.devices.iter().find(|d| d.id == id).cloned().ok_or("Not paired")?;
        if self.live_device(id).await.and_then(|l| l.user).is_none() {
            self.hello(id).await;
        }
        let live = self.live_device(id).await.ok_or_else(|| format!("{} isn't around", device.name))?;
        self.sync_profile_from_peer(id, &live.base(), &live.key, live.user.as_deref(), live.avatar.as_deref(), true).await;
        Ok(())
    }

    pub(super) async fn sync_profile_from_peer(&self, id: &str, base: &str, key: &str, user: Option<&str>, avatar_stamp: Option<&str>, force: bool) {
        let mut settings = self.library.get_settings().await;
        let mut changed = false;

        let stamp = avatar_stamp.map(str::trim).filter(|s| !s.is_empty());
        let cached_stamp = self.synced_avatars.read().await.get(id).cloned();
        let has_local_avatar = avatar_file_info(&settings).is_some();
        let should_fetch_avatar = stamp.is_some_and(|st| force || cached_stamp.as_deref() != Some(st) || !has_local_avatar);

        if should_fetch_avatar {
            if let Ok(r) = self.signed(&self.client, format!("{}/avatar", base), (id, key), None).send().await {
                if r.status().is_success() {
                    if let Ok(bytes) = r.bytes().await {
                        if !bytes.is_empty() && bytes.len() <= 10 * 1024 * 1024 {
                            let (_, ext) = avatar_mime_from_bytes(&bytes);
                            let dest = self.library.data_dir().join(format!("profile-avatar.{ext}"));
                            if tokio::fs::write(&dest, &bytes).await.is_ok() {
                                if let Some(st) = stamp {
                                    self.synced_avatars.write().await.insert(id.to_string(), st.to_string());
                                }
                                let dest_str = dest.to_string_lossy().into_owned();
                                let cur_avatar = pref_get(&settings.prefs, &["profile", "avatarPath"])
                                    .and_then(Value::as_str)
                                    .unwrap_or("")
                                    .trim()
                                    .to_string();
                                let can_overwrite_avatar = force
                                    || cur_avatar.is_empty()
                                    || !PathBuf::from(&cur_avatar).exists()
                                    || pref_get(&settings.prefs, &["profile", "avatarSynced"]).and_then(Value::as_bool) == Some(true)
                                    || PathBuf::from(&cur_avatar)
                                        .file_name()
                                        .and_then(|n| n.to_str())
                                        .is_some_and(|n| n.starts_with("profile-avatar."));
                                if can_overwrite_avatar && cur_avatar != dest_str {
                                    pref_set(&mut settings, &["profile", "avatarPath"], Value::String(dest_str));
                                    pref_set(&mut settings, &["profile", "avatarSynced"], json!(true));
                                    changed = true;
                                }
                            }
                        }
                    }
                }
            }
        }

        if let Some(u) = user.map(str::trim).filter(|s| !s.is_empty()) {
            let cur_name = effective_profile_name(&settings);
            let synced_from_same = pref_get(&settings.prefs, &["profile", "syncedFrom"]).and_then(Value::as_str) == Some(id);
            if pref_get(&settings.prefs, &["profile", "phoneName"]).and_then(Value::as_str) != Some(u) {
                pref_set(&mut settings, &["profile", "phoneName"], Value::String(u.to_string()));
                changed = true;
            }
            if force || cur_name.is_empty() || (synced_from_same && cur_name != u) {
                settings.profile_name = u.to_string();
                pref_set(&mut settings, &["profile", "name"], Value::String(u.to_string()));
                pref_set(&mut settings, &["profile", "syncedFrom"], Value::String(id.to_string()));
                changed = true;
            }
        }

        if changed {
            let saved = self.library.update_settings(settings).await;
            self.emit("settings://changed", serde_json::to_value(saved).unwrap_or(Value::Null));
        }
    }

    // whatever a phone knows about who is listening fills what is blank here, and what is blank there is told. nothing is ever replaced
    pub(super) async fn swap_cards(&self, theirs: sync::Card) -> sync::Card {
        let mut settings = self.library.get_settings().await;
        let mut changed = false;
        let name = theirs.name.trim();
        if effective_profile_name(&settings).is_empty() && !name.is_empty() {
            settings.profile_name = name.to_string();
            pref_set(&mut settings, &["profile", "name"], json!(name));
            changed = true;
        }
        let photo = theirs.photo.and_then(|text| BASE64.decode(text).ok()).filter(|bytes| !bytes.is_empty() && bytes.len() <= MOST_PHOTO);
        if let (None, Some(bytes)) = (avatar_file_info(&settings), photo) {
            let path = self.library.data_dir().join(format!("profile-avatar.{}", avatar_mime_from_bytes(&bytes).1));
            if storage::write_atomic(&path, &bytes, WriteOptions::PLAIN).is_ok() {
                pref_set(&mut settings, &["profile", "avatarPath"], json!(path.to_string_lossy()));
                pref_set(&mut settings, &["profile", "avatarSynced"], json!(true));
                changed = true;
            }
        }
        let mine = avatar_file_info(&settings).map(|(path, _)| path);
        let photo = mine.as_ref().filter(|_| !theirs.has_photo).and_then(|path| std::fs::read(path).ok()).filter(|bytes| bytes.len() <= MOST_PHOTO);
        let card = sync::Card {
            name: if name.is_empty() { effective_profile_name(&settings) } else { String::new() },
            has_photo: mine.is_some(),
            photo: photo.map(|bytes| BASE64.encode(bytes)),
        };
        if changed {
            let saved = self.library.update_settings(settings).await;
            self.emit("settings://changed", serde_json::to_value(saved).unwrap_or(Value::Null));
        }
        card
    }
}
