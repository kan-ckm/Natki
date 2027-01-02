// songs kept on this computer, by hand and by smart downloads

use super::super::*;

impl Ctx {
    pub(in crate::backend) async fn save_from_device(self, song: SongItem) -> Option<Reply> {
        let Ctx { library, link, outgoing, link_outgoing, .. } = self;
        let device = song.source.as_deref().and_then(|s| s.strip_prefix("link:")).unwrap_or_default().to_string();
        let note = link.save_file(&device, &song).await.unwrap_or_else(|e| e);
        // the music folder may have just been made and added, and the shell's copy of the settings has to know
        let _ = outgoing.send(Reply::Settings(library.get_settings().await));
        let _ = link_outgoing.send(LinkReply::State(link.state().await));
        Some(Reply::Toast(note))
    }

    pub(in crate::backend) async fn storage_stats(self) -> Option<Reply> {
        let Ctx { library, local, offline, outgoing, .. } = self;
        let _ = outgoing.send(Reply::AutoBackups(natki_core::backup::list_auto_backups(&library.data_dir())));
        Some(Reply::Storage(compute_storage(&library, &local, &offline).await))
    }

    pub(in crate::backend) async fn clear_cache(self) -> Option<Reply> {
        let Ctx { library, local, offline, outgoing, .. } = self;
        let cleared = clear_covers_cache(&library);
        let stats = compute_storage(&library, &local, &offline).await;
        let _ = outgoing.send(Reply::Storage(stats));
        Some(Reply::Toast(if cleared > 0 {
            format!("Cleared cached files ({} freed).", format_bytes(cleared))
        } else {
            "Cache is already clean.".into()
        }))
    }

    pub(in crate::backend) async fn download_song(self, song: SongItem, high_quality: bool) -> Option<Reply> {
        let ctx = self.clone();
        let deps = ctx.downloads();
        let Ctx { consecutive_dl_failures, .. } = self;
        consecutive_dl_failures.store(0, Ordering::Release);
        let _ = enqueue_offline_download(song, high_quality, false, &deps).await;
        None
    }

    pub(in crate::backend) async fn download_batch(self, songs: Vec<SongItem>, high_quality: bool) -> Option<Reply> {
        let ctx = self.clone();
        let deps = ctx.downloads();
        let Ctx { consecutive_dl_failures, .. } = self;
        consecutive_dl_failures.store(0, Ordering::Release);
        let is_batch = songs.len() > 1;
        let mut queued = 0usize;
        for song in songs {
            if enqueue_offline_download(song, high_quality, is_batch, &deps).await {
                queued += 1;
            }
        }
        if queued == 0 {
            Some(Reply::Toast("All songs are already downloaded or downloading.".into()))
        } else {
            None
        }
    }

    pub(in crate::backend) async fn download_all_library(self, high_quality: bool) -> Option<Reply> {
        let ctx = self.clone();
        let deps = ctx.downloads();
        let Ctx { library, consecutive_dl_failures, .. } = self;
        let songs = library.all_library_songs().await;
        if songs.is_empty() {
            Some(Reply::Toast("No downloadable songs in your library yet.".into()))
        } else {
            consecutive_dl_failures.store(0, Ordering::Release);
            let is_batch = songs.len() > 1;
            let mut queued = 0usize;
            for song in songs {
                if enqueue_offline_download(song, high_quality, is_batch, &deps).await {
                    queued += 1;
                }
            }
            if queued == 0 {
                Some(Reply::Toast("All library songs are already downloaded or downloading.".into()))
            } else {
                None
            }
        }
    }

    pub(in crate::backend) async fn cancel_download(self, song_id: String) -> Option<Reply> {
        let Ctx { active_downloads, outgoing, wake, .. } = self;
        let aborted = {
            let mut active = active_downloads.lock().await;
            active.remove(&song_id).map(|h| h.abort()).is_some()
        };
        if aborted {
            let _ = outgoing.send(Reply::Offline(OfflineNews::Halted {
                cancelled_ids: vec![song_id],
                message: "Download cancelled.".into(),
            }));
            wake();
        }
        None
    }

    pub(in crate::backend) async fn cancel_all_downloads(self) -> Option<Reply> {
        let Ctx { active_downloads, .. } = self;
        let cancelled_ids: Vec<String> = {
            let mut active = active_downloads.lock().await;
            active.drain().map(|(id, h)| {
                h.abort();
                id
            }).collect()
        };
        Some(Reply::Offline(OfflineNews::Halted { cancelled_ids, message: "Cancelled active downloads.".into() }))
    }

    pub(in crate::backend) async fn remove_offline(self, song_id: String, delete_file: bool) -> Option<Reply> {
        let Ctx { library, local, offline, outgoing, .. } = self;
        let removed = offline.remove(&song_id, delete_file);
        if removed.is_some() {
            offline.smart_memory.note_removed(&song_id, offline::now_ms());
        }
        let _ = outgoing.send(Reply::Offline(OfflineNews::Snapshot(offline.snapshot())));
        let _ = outgoing.send(Reply::Storage(compute_storage(&library, &local, &offline).await));
        if removed.is_some() {
            Some(Reply::Toast(if delete_file { "Removed downloaded file.".into() } else { "Removed from offline index.".into() }))
        } else {
            None
        }
    }

    pub(in crate::backend) async fn promote_offline(self, song_id: String) -> Option<Reply> {
        let Ctx { library, local, offline, outgoing, .. } = self;
        match promote_smart_song_to_manual(&song_id, &offline).await {
            Ok(true) => {
                let _ = outgoing.send(Reply::Offline(OfflineNews::Snapshot(offline.snapshot())));
                let _ = outgoing.send(Reply::Storage(compute_storage(&library, &local, &offline).await));
                Some(Reply::Toast("Saved permanently to Downloads.".into()))
            }
            Ok(false) => None,
            Err(msg) => Some(Reply::Toast(msg)),
        }
    }

    pub(in crate::backend) async fn clear_smart_downloads(self) -> Option<Reply> {
        let Ctx { library, local, offline, smart_tasks, outgoing, .. } = self;
        smart_tasks.cancel().await;
        let off_work = offline.clone();
        let (count, freed) = tokio::task::spawn_blocking(move || off_work.clear_smart())
            .await
            .unwrap_or((0, 0));
        let _ = outgoing.send(Reply::Offline(OfflineNews::Snapshot(offline.snapshot())));
        let _ = outgoing.send(Reply::Storage(compute_storage(&library, &local, &offline).await));
        Some(Reply::Toast(if count > 0 {
            format!("Cleared {count} smart downloads ({} freed).", format_bytes(freed))
        } else {
            "No smart downloads to clear.".into()
        }))
    }

    pub(in crate::backend) async fn run_smart_downloads_now(self) -> Option<Reply> {
        let sctx = self.smart_downloads();
        let Ctx { library, smart_tasks, .. } = self;
        if offline::smart_config_from_settings(&library.get_settings().await).enabled {
            spawn_smart_cycle(&sctx, &smart_tasks).await;
            Some(Reply::Toast("Updating Smart Downloads in the background.".into()))
        } else {
            None
        }
    }

    pub(in crate::backend) async fn set_smart_protected(self, song_ids: Vec<String>) -> Option<Reply> {
        let Ctx { smart_protected, .. } = self;
        if let Ok(mut guard) = smart_protected.write() {
            *guard = song_ids.into_iter().collect();
        }
        None
    }

    pub(in crate::backend) async fn verify_offline(self) -> Option<Reply> {
        let Ctx { library, local, offline, outgoing, .. } = self;
        let off_work = offline.clone();
        let rep = tokio::task::spawn_blocking(move || off_work.reconcile()).await.unwrap_or_default();
        let _ = outgoing.send(Reply::Offline(OfflineNews::Snapshot(offline.snapshot())));
        let _ = outgoing.send(Reply::Storage(compute_storage(&library, &local, &offline).await));
        let msg = if rep.changed() && rep.broken == 0 {
            // a message that says "damaged" is shown as an error
            format!("Verified downloads: {} healed, {} updated, {} removed.", rep.healed, rep.updated, rep.removed)
        } else if rep.changed() {
            format!("Verified downloads: {} healed, {} updated, {} removed, {} damaged.", rep.healed, rep.updated, rep.removed, rep.broken)
        } else {
            "All downloads look good.".into()
        };
        Some(Reply::Toast(msg))
    }

    pub(in crate::backend) async fn clear_offline(self, delete_files: bool) -> Option<Reply> {
        let Ctx { library, local, offline, active_downloads, smart_tasks, outgoing, .. } = self;
        smart_tasks.cancel().await;
        {
            let mut active = active_downloads.lock().await;
            for (_, h) in active.drain() {
                h.abort();
            }
        }
        let (count, freed) = offline.clear_all(delete_files);
        let _ = outgoing.send(Reply::Offline(OfflineNews::Snapshot(offline.snapshot())));
        let _ = outgoing.send(Reply::Storage(compute_storage(&library, &local, &offline).await));
        Some(Reply::Toast(if count > 0 {
            format!("Cleared {count} downloads ({} freed).", format_bytes(freed))
        } else {
            "No offline downloads to clear.".into()
        }))
    }

    pub(in crate::backend) async fn pick_downloads_dir(self) -> Option<Reply> {
        let Ctx { library, local, offline, outgoing, wake, .. } = self;
        if let Some(folder) = crate::system::pick_folder("Choose downloads folder").await {
            let path = folder.to_string_lossy().into_owned();
            offline.set_downloads_dir(folder);
            let mut s = library.get_settings().await;
            set_json_path(&mut s.prefs, &["storage", "downloadsDir"], json!(path));
            let saved = library.update_settings(s).await;
            let _ = outgoing.send(Reply::Settings(saved));
            let _ = outgoing.send(Reply::Offline(OfflineNews::Snapshot(offline.snapshot())));
            let _ = outgoing.send(Reply::Storage(compute_storage(&library, &local, &offline).await));
            let _ = outgoing.send(Reply::Toast("Updated offline downloads folder.".into()));
            wake();
        }
        None
    }
}
