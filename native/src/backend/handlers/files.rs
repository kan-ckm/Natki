// local music folders, backups and pictures saved to disk

use super::super::*;

impl Ctx {
    pub(in crate::backend) async fn prepare_backup_export(self) -> Option<Reply> {
        let Ctx { library, mods, .. } = self;
        let mod_count = mods.read().await.len();
        let summary = library.backup_summary(mod_count).await;
        Some(Reply::BackupExportReady(summary))
    }

    pub(in crate::backend) async fn run_backup_export(self, scope: natki_core::backup::BackupScope) -> Option<Reply> {
        run_backup_export(&self, scope).await;
        None
    }

    pub(in crate::backend) async fn import_user_data(self) -> Option<Reply> {
        pick_backup_import(&self).await;
        None
    }

    pub(in crate::backend) async fn preview_backup_path(self, path: String) -> Option<Reply> {
        let Ctx { outgoing, wake, .. } = self;
        let _ = outgoing.send(Reply::BackupImportReady(read_backup_preview(&path)));
        wake();
        None
    }

    pub(in crate::backend) async fn run_backup_import(self, path: String, scope: natki_core::backup::BackupScope, mode: natki_core::backup::BackupMode) -> Option<Reply> {
        run_backup_import(&self, path, scope, mode).await;
        None
    }

    pub(in crate::backend) async fn local_tracks(self) -> Option<Reply> {
        let Ctx { local, .. } = self;
        Some(Reply::LocalTracks { tracks: local.all().await, scanning: false })
    }

    pub(in crate::backend) async fn reorder_local(self, track_id: String, onto_id: String) -> Option<Reply> {
        let Ctx { local, outgoing, wake, .. } = self;
        let tracks = local.reorder(&track_id, &onto_id).await;
        let _ = outgoing.send(Reply::LocalTracks { tracks, scanning: false });
        wake();
        None
    }

    pub(in crate::backend) async fn pick_music_folder(self) -> Option<Reply> {
        let Ctx { library, local, link, offline, outgoing, link_outgoing, wake, .. } = self;
        if let Some(folder) = crate::system::pick_folder("Add a music folder").await {
            let path = folder.to_string_lossy().into_owned();
            let mut s = library.get_settings().await;
            if !s.shared_folders.contains(&path) {
                s.shared_folders.push(path);
                let saved = library.update_settings(s).await;
                let _ = outgoing.send(Reply::Settings(saved.clone()));
                let _ = outgoing.send(Reply::LocalTracks { tracks: local.all().await, scanning: true });
                wake();
                let count = local.rescan(saved.shared_folders.clone(), saved.local_files.clone()).await;
                let _ = outgoing.send(Reply::LocalTracks { tracks: local.all().await, scanning: false });
                let _ = outgoing.send(Reply::Storage(compute_storage(&library, &local, &offline).await));
                let _ = link_outgoing.send(LinkReply::State(link.state().await));
                let _ = outgoing.send(Reply::Toast(format!("Indexed {count} local tracks.")));
                wake();
            }
        }
        None
    }

    pub(in crate::backend) async fn pick_local_files(self) -> Option<Reply> {
        let Ctx { library, local, link, offline, outgoing, link_outgoing, wake, .. } = self;
        let picked = crate::system::pick_files("Import audio files (plays straight from disk)", "Audio files", natki_core::local::AUDIO).await;
        if !picked.is_empty() {
            let mut s = library.get_settings().await;
            let mut added = 0usize;
            for p in picked {
                let path = p.to_string_lossy().into_owned();
                if !s.local_files.contains(&path) {
                    s.local_files.push(path);
                    added += 1;
                }
            }
            if added > 0 {
                let saved = library.update_settings(s).await;
                let _ = outgoing.send(Reply::Settings(saved.clone()));
                let _ = outgoing.send(Reply::LocalTracks { tracks: local.all().await, scanning: true });
                wake();
                local.rescan(saved.shared_folders.clone(), saved.local_files.clone()).await;
                let _ = outgoing.send(Reply::LocalTracks { tracks: local.all().await, scanning: false });
                let _ = outgoing.send(Reply::Storage(compute_storage(&library, &local, &offline).await));
                let _ = link_outgoing.send(LinkReply::State(link.state().await));
                let msg = if added == 1 { "Imported 1 song in-place.".into() } else { format!("Imported {added} songs in-place.") };
                let _ = outgoing.send(Reply::Toast(msg));
                wake();
            }
        }
        None
    }

    pub(in crate::backend) async fn scan_os_local(self) -> Option<Reply> {
        let Ctx { library, local, link, offline, outgoing, link_outgoing, wake, .. } = self;
        let _ = outgoing.send(Reply::LocalTracks { tracks: local.all().await, scanning: true });
        let _ = outgoing.send(Reply::Toast("Scanning your device for music...".into()));
        wake();
        let mut s = library.get_settings().await;
        let (found_folders, count) = local.scan_os(s.shared_folders.clone(), s.local_files.clone()).await;
        let mut new_folders = 0usize;
        for f in found_folders {
            if !s.shared_folders.contains(&f) {
                s.shared_folders.push(f);
                new_folders += 1;
            }
        }
        if new_folders > 0 {
            let saved = library.update_settings(s).await;
            let _ = outgoing.send(Reply::Settings(saved));
        }
        let _ = outgoing.send(Reply::LocalTracks { tracks: local.all().await, scanning: false });
        let _ = outgoing.send(Reply::Storage(compute_storage(&library, &local, &offline).await));
        let _ = link_outgoing.send(LinkReply::State(link.state().await));
        Some(Reply::Toast(format!("Found {count} local songs.")))
    }

    pub(in crate::backend) async fn remove_local_folder(self, folder: String) -> Option<Reply> {
        let Ctx { library, local, link, offline, outgoing, link_outgoing, wake, .. } = self;
        let mut s = library.get_settings().await;
        s.shared_folders.retain(|f| f != &folder);
        let saved = library.update_settings(s).await;
        let _ = outgoing.send(Reply::Settings(saved.clone()));
        local.rescan(saved.shared_folders.clone(), saved.local_files.clone()).await;
        let _ = outgoing.send(Reply::LocalTracks { tracks: local.all().await, scanning: false });
        let _ = outgoing.send(Reply::Storage(compute_storage(&library, &local, &offline).await));
        let _ = link_outgoing.send(LinkReply::State(link.state().await));
        wake();
        None
    }

    pub(in crate::backend) async fn remove_local_file(self, file: String) -> Option<Reply> {
        let Ctx { library, local, link, offline, outgoing, link_outgoing, wake, .. } = self;
        let mut s = library.get_settings().await;
        s.local_files.retain(|f| f != &file);
        let saved = library.update_settings(s).await;
        let _ = outgoing.send(Reply::Settings(saved.clone()));
        local.rescan(saved.shared_folders.clone(), saved.local_files.clone()).await;
        let _ = outgoing.send(Reply::LocalTracks { tracks: local.all().await, scanning: false });
        let _ = outgoing.send(Reply::Storage(compute_storage(&library, &local, &offline).await));
        let _ = link_outgoing.send(LinkReply::State(link.state().await));
        wake();
        None
    }

    pub(in crate::backend) async fn rescan_local(self) -> Option<Reply> {
        let Ctx { library, local, link, offline, outgoing, link_outgoing, wake, .. } = self;
        let s = library.get_settings().await;
        let _ = outgoing.send(Reply::LocalTracks { tracks: local.all().await, scanning: true });
        wake();
        let count = local.rescan(s.shared_folders, s.local_files).await;
        let _ = outgoing.send(Reply::LocalTracks { tracks: local.all().await, scanning: false });
        let _ = link_outgoing.send(LinkReply::State(link.state().await));
        let _ = outgoing.send(Reply::Storage(compute_storage(&library, &local, &offline).await));
        let tracks_now = local.all().await;
        let genre_pairs: Vec<(String, String)> = tracks_now
            .into_iter()
            .filter_map(|t| t.genre.map(|g| (t.id, g)))
            .collect();
        library.record_song_genres(genre_pairs).await;
        Some(Reply::Toast(format!("Indexed {count} local tracks.")))
    }

    pub(in crate::backend) async fn save_recap_png(self, width: u32, height: u32, pixels: Vec<u8>, filename: String) -> Option<Reply> {
        let picked = crate::system::save_file("Export Recap Card", &filename, "PNG Image", &["png"]).await;
        if let Some(mut path) = picked {
            if path.extension().and_then(|e| e.to_str()).is_none_or(|e| !e.eq_ignore_ascii_case("png")) {
                path.set_extension("png");
            }
            let saved = tokio::task::spawn_blocking(move || {
                image::save_buffer(&path, &pixels, width, height, image::ColorType::Rgba8)
            })
            .await;
            match saved {
                Ok(Ok(())) => Some(Reply::Toast("Saved recap card PNG.".into())),
                _ => Some(Reply::Toast("Couldn't save recap card PNG.".into())),
            }
        } else {
            None
        }
    }
}
