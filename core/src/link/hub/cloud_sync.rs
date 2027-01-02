// catching up through the cloud when a device is not around

use super::*;
use crate::storage::{self, WriteOptions};

impl LinkHub {
    // the phone's backup cloud, asked for now and then while it's around, so this computer can keep in step through it once they're apart
    pub(super) async fn ask_cloud(&self, id: &str, hello: &Value) {
        let Some(device) = self.store.read().await.devices.iter().find(|d| d.id == id).cloned() else { return };
        if device.kind == "tv" || device.kind == KIND || !device.mirror_library || hello.get("mirror").and_then(|v| v.as_bool()) == Some(false) {
            return;
        }
        {
            let mut state = self.cloud.lock().await;
            let asked = state.asked_at.get(id).copied().unwrap_or(0);
            if now_ms() - asked < CLOUD_ASK_GAP_MS {
                return;
            }
            state.asked_at.insert(id.to_string(), now_ms());
        }
        let Some(live) = self.live_device(id).await else { return };
        let Ok(answer) = self.signed(&self.client, format!("{}/cloud", live.base()), (&live.id, &live.key), None).send().await else { return };
        // an older phone has no such call, and one with library sharing off says no
        if !answer.status().is_success() {
            return;
        }
        let Ok(body) = answer.json::<Value>().await else { return };
        let sent = body.get("sealed").and_then(|v| v.as_str()).and_then(|sealed| cloud::open_sealed(&device.key, sealed));
        let mut state = self.cloud.lock().await;
        match sent.and_then(|v| serde_json::from_value::<cloud::CloudAccount>(v).ok()) {
            Some(mut account) => {
                account.from = device.id.clone();
                // a phone that signed in to another cloud, or to another account, starts this computer's uploads over there
                let moved = state.account.as_ref().is_none_or(|old| old.kind != account.kind || old.server_url != account.server_url || old.username != account.username || old.refresh_token != account.refresh_token);
                if moved {
                    state.head = 0;
                    state.lists.clear();
                    state.taken.clear();
                    state.upload_checked_at = 0;
                    state.fetch_checked_at = now_ms();
                }
                state.account = Some(account);
            }
            None if state.account.as_ref().is_some_and(|a| a.from == device.id) => state.account = None,
            None => return,
        }
        self.save_cloud(&state).await;
    }

    // a phone unlinked from here takes its cloud with it
    pub(super) async fn drop_cloud_from(&self, id: &str) {
        let mut state = self.cloud.lock().await;
        if state.account.as_ref().is_some_and(|a| a.from == id) {
            state.account = None;
            state.taken.remove(id);
            self.save_cloud(&state).await;
        }
    }

    pub(super) async fn save_cloud(&self, state: &CloudState) {
        let _ = self.cloud_file.save(state);
        let label = cloud_label_of(state, &self.store.read().await.devices);
        if let Ok(mut slot) = self.cloud_label.write() {
            *slot = label;
        }
        self.changed();
    }

    // on the phone's backup timer this computer's changes go up to the cloud, and the phone is caught up from its newest backup while it isn't on this wi-fi
    pub(super) async fn cloud_tick(&self) {
        let mut state = self.cloud.lock().await;
        let Some(mut account) = state.account.clone().filter(|a| a.can_sign_in()) else { return };
        let Some(key) = self.store.read().await.devices.iter().find(|d| d.id == account.from && !d.key.is_empty()).map(|d| d.key.clone()) else { return };
        let now = now_ms();
        let every = account.every_ms();
        let (auto, phone_id, phone_name) = (account.auto, account.from.clone(), account.phone.clone());
        let mut cloud = cloud::Cloud { account: &mut account, client: &self.client };

        if auto && now - state.upload_checked_at >= every {
            state.upload_checked_at = now;
            let (entries, songs, head) = self.library.journal_since(state.head).await;
            let playlists = self.library.own_playlists().await;
            let lists = playlists_mark(&playlists);
            if !entries.is_empty() || lists != state.lists {
                // only what changed since the last upload, so the phone takes each one once and in order
                let mut body = snapshot::changes_body(&entries, &songs, &[], &playlists, true);
                body["from"] = json!(self.me);
                body["head"] = json!(head);
                let name = format!("natki-computer-{}-{}.json{}", self.me, chrono::Utc::now().format("%Y%m%d-%H%M%S"), cloud::SEALED_FILE);
                let sealed = serde_json::to_vec(&body).ok().and_then(|plain| cloud::lock_file(&key, &name, &plain));
                let sent = match sealed {
                    Some(sealed) => cloud.upload(&name, sealed).await,
                    None => Err("it couldn't be locked".into()),
                };
                match sent {
                    Ok(()) => {
                        state.head = head;
                        state.lists = lists;
                        self.trim_uploads(&mut cloud).await;
                    }
                    Err(e) => eprintln!("[link] couldn't upload to the cloud: {e}"),
                }
            }
        }

        if now - state.fetch_checked_at >= every {
            state.fetch_checked_at = now;
            let device = self.store.read().await.devices.iter().find(|d| d.id == phone_id && d.mirror_library).cloned();
            if let Some(device) = device.filter(|_| !phone_name.is_empty()) {
                if self.live_device(&device.id).await.is_none() {
                    let last = state.taken.get(&device.id).cloned().unwrap_or_default();
                    match self.catch_up_from_backup(&mut cloud, &device, &phone_name, &last).await {
                        Ok(Some(taken)) => {
                            state.taken.insert(device.id.clone(), taken);
                            self.set_status(&device.id, "synced", Some("Caught up through the cloud".into())).await;
                            self.emit("library://changed", Value::Null);
                        }
                        Ok(None) => {}
                        Err(e) => eprintln!("[link] couldn't catch up from the cloud: {e}"),
                    }
                }
            }
        }

        // a renewed dropbox login is kept, so the next tick doesn't renew it again
        state.account = Some(account);
        self.save_cloud(&state).await;
    }

    // the phone's newest backup, when it's newer than the one taken last, and the name taken comes back
    pub(super) async fn catch_up_from_backup(&self, cloud: &mut cloud::Cloud<'_>, device: &PairedDevice, phone: &str, last: &str) -> Result<Option<String>, String> {
        static STAMP: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"-\d{8}-\d{6}\.zip\.sealed$").expect("backup stamp regex"));
        let prefix = format!("natki-backup-{phone}");
        let newest = cloud
            .list()
            .await?
            .into_iter()
            .filter(|f| STAMP.is_match(&f.name) && STAMP.replace(&f.name, "") == prefix && f.name.as_str() > last)
            .max_by(|a, b| a.name.cmp(&b.name));
        let Some(newest) = newest else { return Ok(None) };
        // one the phone didn't lock itself is never taken in, whoever put it there
        let zip = cloud::open_file(&device.key, &newest.name, &cloud.download(&newest).await?).ok_or("the backup wasn't locked by the phone")?;
        let device_id = device.id.clone();
        let events_since = device.events_mark.max(now_ms() - 120 * 86_400_000);
        let temp = self.library.data_dir().join(format!("cloud-{}.db", now_ms()));
        let read = tokio::task::spawn_blocking(move || {
            let db = cloud::zip_entry(&zip, "database/library.db").ok_or("the backup has no library in it")?;
            storage::write_atomic(&temp, &db, WriteOptions::PRIVATE).map_err(|e| e.to_string())?;
            let read = snapshot::read(&temp, &device_id, events_since);
            let _ = std::fs::remove_file(&temp);
            let mut out = read.map_err(|e| e.to_string())?;
            // attach any playlist cover images bundled in the phone's backup zip
            if let Some(entries) = cloud::zip_entries(&zip) {
                for pl in &mut out.playlists {
                    if pl.cover_bytes.is_some() {
                        continue;
                    }
                    if let Some((_, bytes)) = entries.iter().find(|(name, data)| {
                        let lower = name.to_ascii_lowercase();
                        let is_img = lower.ends_with(".jpg") || lower.ends_with(".jpeg") || lower.ends_with(".png") || lower.ends_with(".webp");
                        let in_covers = lower.contains("cover") || lower.contains("playlist");
                        is_img && in_covers && name.contains(&pl.id) && !data.is_empty() && data.len() <= 2 * 1024 * 1024
                    }) {
                        pl.cover_bytes = Some(bytes.clone());
                    }
                }
            }
            Ok::<_, String>(out)
        })
        .await
        .map_err(|e| e.to_string())??;
        self.take_library(device, read).await;
        Ok(Some(newest.name))
    }

    // this computer's oldest uploads past what a phone could still need go
    pub(super) async fn trim_uploads(&self, cloud: &mut cloud::Cloud<'_>) {
        let mine = format!("natki-computer-{}-", self.me);
        let Ok(files) = cloud.list().await else { return };
        let mut own: Vec<_> = files.into_iter().filter(|f| f.name.starts_with(&mine)).collect();
        own.sort_by(|a, b| b.name.cmp(&a.name));
        for old in own.iter().skip(CLOUD_KEEP) {
            let _ = cloud.delete(old).await;
        }
    }
}

// what the devices page says about the cloud, none without one
pub(super) fn cloud_label_of(state: &CloudState, devices: &[PairedDevice]) -> Option<String> {
    let account = state.account.as_ref()?;
    let kind = if account.kind == "WebDav" { "WebDAV" } else { account.kind.as_str() };
    let phone = devices.iter().find(|d| d.id == account.from).map(|d| d.name.as_str()).unwrap_or("your phone");
    Some(format!("Keeps in step with {phone} through {kind} while you're apart"))
}
