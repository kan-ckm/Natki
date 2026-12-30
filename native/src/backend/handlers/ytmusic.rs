// the youtube music account, which also signs playback in

use super::super::*;

impl Ctx {
    pub(in crate::backend) async fn yt_music_save_config(self, cfg: YouTubeMusicConfig) -> Option<Reply> {
        let Ctx { ytmusic, .. } = self;
        ytmusic.save_config(cfg);
        Some(Reply::YouTubeMusic(YouTubeMusicNews::Snapshot(ytmusic.snapshot())))
    }

    pub(in crate::backend) async fn yt_music_disconnect(self) -> Option<Reply> {
        self.ytmusic_tasks.cancel().await;
        self.ytmusic.disconnect();
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        crate::webview_login::desktop::clear_webview_session(&self.library.data_dir(), "ytmusic");
        sync_ytmusic_auth(&self.innertube, &self.ytmusic, &self.library.get_settings().await).await;
        self.yt_music_connecting(false);
        Some(Reply::Toast("Disconnected YouTube Music.".into()))
    }

    pub(in crate::backend) async fn yt_music_cancel(self) -> Option<Reply> {
        self.ytmusic_tasks.cancel().await;
        self.send(Reply::YouTubeMusic(YouTubeMusicNews::Connecting(false)));
        Some(Reply::YouTubeMusic(YouTubeMusicNews::Finished {
            ok: false,
            message: "YouTube Music sync cancelled.".into(),
        }))
    }

    fn yt_music_connecting(&self, on: bool) {
        self.send(Reply::YouTubeMusic(YouTubeMusicNews::Connecting(on)));
        self.send(Reply::YouTubeMusic(YouTubeMusicNews::Snapshot(self.ytmusic.snapshot())));
    }

    // playback asks as the signed-in listener from here on
    async fn yt_music_signed_in(&self, result: Result<String, String>) {
        match result {
            Ok(name) => {
                sync_ytmusic_auth(&self.innertube, &self.ytmusic, &self.library.get_settings().await).await;
                self.toast(format!("YouTube Music connected as {name}."));
            }
            Err(msg) => {
                crate::diag::log(&format!("ytmusic connect failed: {msg}"));
                self.toast(msg);
            }
        }
        self.yt_music_connecting(false);
    }

    pub(in crate::backend) async fn yt_music_connect(self) -> Option<Reply> {
        self.yt_music_connecting(true);
        let ctx = self.clone();
        self.ytmusic_tasks
            .replace(async move {
                let result = ytmusic_webview_connect(&ctx.innertube.yt_http(), &ctx.ytmusic, &ctx.outgoing, &ctx.wake).await;
                ctx.yt_music_signed_in(result).await;
            })
            .await;
        None
    }

    pub(in crate::backend) async fn yt_music_connect_cookie(self, raw_cookie: String) -> Option<Reply> {
        if let Err(msg) = self.ytmusic.set_manual_cookie(raw_cookie) {
            return Some(Reply::Toast(msg));
        }
        self.yt_music_connecting(true);
        let ctx = self.clone();
        self.ytmusic_tasks
            .replace(async move {
                let http = ctx.innertube.yt_http();
                let result = youtube_music::verify_session(&http, &ctx.ytmusic).await;
                if result.is_ok() {
                    let playlists = youtube_music::fetch_playlists_session(&http, &ctx.ytmusic).await;
                    if let Ok(list) = &playlists {
                        ctx.ytmusic.set_cached_playlists(list.clone());
                    }
                    ctx.send(Reply::YouTubeMusic(YouTubeMusicNews::RemotePlaylists(playlists)));
                }
                ctx.yt_music_signed_in(result).await;
            })
            .await;
        None
    }

    pub(in crate::backend) async fn yt_music_sync(self, full: bool) -> Option<Reply> {
        let (store, svc) = (self.ytmusic.clone(), self.sync_services());
        let started = self.ytmusic_tasks.start(async move { run_ytmusic_account_sync(full, false, &store, &svc).await }).await;
        (!started).then(|| Reply::Toast(YTMUSIC_BUSY.into()))
    }

    pub(in crate::backend) async fn yt_music_import_link(self, url: String) -> Option<Reply> {
        let url = url.trim().to_string();
        if url.is_empty() {
            return Some(Reply::Toast("Paste a YouTube Music playlist link first.".into()));
        }
        let (store, svc) = (self.ytmusic.clone(), self.sync_services());
        let started = self.ytmusic_tasks.start(async move { import_ytmusic_playlist(&url, &store, &svc).await }).await;
        (!started).then(|| Reply::Toast(YTMUSIC_BUSY.into()))
    }

    pub(in crate::backend) async fn yt_music_undo(self) -> Option<Reply> {
        let Ctx { library, ytmusic, outgoing, lib_outgoing, .. } = self;
        if let Some(batch) = ytmusic.take_undo() {
            let reverted = library
                .undo_spotify_sync(&batch.liked_ids, &batch.created_playlist_ids, &batch.added_to_playlists)
                .await;
            let _ = lib_outgoing.send(LibraryReply::Snapshot(library.snapshot().await));
            let _ = outgoing.send(Reply::YouTubeMusic(YouTubeMusicNews::Snapshot(ytmusic.snapshot())));
            Some(Reply::Toast(format!("Undid last YouTube Music sync ({reverted} items reverted).")))
        } else {
            Some(Reply::Toast("Nothing to undo.".into()))
        }
    }

    pub(in crate::backend) async fn yt_music_fetch_remote_playlists(self) -> Option<Reply> {
        let Ctx { innertube, ytmusic, outgoing, .. } = self;
        let res = youtube_music::fetch_playlists_session(&innertube.yt_http(), &ytmusic).await;
        if let Ok(ref list) = res {
            ytmusic.set_cached_playlists(list.clone());
        }
        let _ = outgoing.send(Reply::YouTubeMusic(YouTubeMusicNews::Snapshot(ytmusic.snapshot())));
        Some(Reply::YouTubeMusic(YouTubeMusicNews::RemotePlaylists(res)))
    }

    pub(in crate::backend) async fn yt_music_fetch_remote_tracks(self, collection_id: String) -> Option<Reply> {
        let Ctx { innertube, ytmusic, outgoing, .. } = self;
        let yt_http = innertube.yt_http();
        let res = if collection_id == youtube_music::LIKED_COLLECTION_ID {
            youtube_music::fetch_liked_songs_session(&yt_http, &ytmusic).await
        } else {
            youtube_music::fetch_playlist_tracks_session(&yt_http, &ytmusic, &collection_id).await
        };
        let result = res.map(|songs| {
            if collection_id != youtube_music::LIKED_COLLECTION_ID {
                ytmusic.update_playlist_track_count(&collection_id, songs.len());
            }
            songs.iter().map(youtube_music::song_to_picker_track).collect()
        });
        let _ = outgoing.send(Reply::YouTubeMusic(YouTubeMusicNews::Snapshot(ytmusic.snapshot())));
        Some(Reply::YouTubeMusic(YouTubeMusicNews::RemoteTracks { collection_id, result }))
    }

    pub(in crate::backend) async fn yt_music_import_artists(self) -> Option<Reply> {
        let svc = self.sync_services();
        let Ctx { ytmusic, .. } = self;
        let ytm_bg = ytmusic.clone();
        tokio::spawn(async move {
            run_ytmusic_artist_import(&ytm_bg, &svc).await;
        });
        None
    }
}

const YTMUSIC_BUSY: &str = "A YouTube Music sync is already running.";

async fn import_ytmusic_playlist(url: &str, store: &YouTubeMusicStore, svc: &SyncServices) {
    let _ = svc.outgoing.send(Reply::YouTubeMusic(YouTubeMusicNews::Progress {
        stage: "Fetching YouTube Music playlist...".into(),
        done: 0,
        total: 0,
        matched: 0,
        unmatched: 0,
    }));
    (svc.wake)();
    match youtube_music::fetch_public_playlist(&svc.innertube, url).await {
        Ok((title, cover_url, songs)) => {
            let source_key = format!("link:ytm:{url}");
            let lib_snap = svc.library.snapshot().await;
            let existing = store.playlist_entry(&source_key);
            let existing_local = existing.as_ref().and_then(|e| {
                lib_snap.playlists.iter().find(|p| p.id == e.local_playlist_id).cloned()
            });
            let pid = existing_local
                .as_ref()
                .map(|p| p.id.clone())
                .unwrap_or_else(youtube_music::new_playlist_id);
            let mut undo = UndoBatch::default();
            if existing_local.is_none() {
                svc.library
                    .create_playlist_with_source(
                        pid.clone(),
                        title.clone(),
                        Some("Imported from YouTube Music".into()),
                        None,
                        Some(natki_core::library::PlaylistSource::YoutubeMusic),
                    )
                    .await;
                undo.created_playlist_ids.push(pid.clone());
            }
            let added_ids = svc.library.add_all_to_playlist_returning_new(songs.clone(), &pid).await;
            let new_set: std::collections::HashSet<&str> = added_ids.iter().map(String::as_str).collect();
            let newly_added: Vec<SongItem> =
                songs.iter().filter(|s| new_set.contains(s.id.as_str())).cloned().collect();
            if existing_local.is_some() && !added_ids.is_empty() {
                undo.added_to_playlists.push((pid.clone(), added_ids));
            }
            let synced_cover = sync_playlist_cover(
                &svc.innertube.http,
                &svc.library,
                &pid,
                cover_url.as_deref(),
                existing_local.as_ref().and_then(|p| p.cover.as_deref()),
                existing.as_ref().and_then(|e| e.cover_url.as_deref()),
            )
            .await;
            store.put_playlist(SyncedYtMusicPlaylist {
                playlist_id: source_key,
                local_playlist_id: pid,
                name: title.clone(),
                snapshot_id: String::new(),
                cover_url: synced_cover,
                last_synced_at: YouTubeMusicStore::now_unix(),
            });
            let count = songs.len();
            let auto_dl = store.config().auto_download_synced;
            store.record_sync_result(newly_added.len(), Some(undo), YouTubeMusicStore::now_unix());
            let _ = svc.lib_outgoing.send(LibraryReply::Snapshot(svc.library.snapshot().await));
            let _ = svc.outgoing.send(Reply::YouTubeMusic(YouTubeMusicNews::Snapshot(store.snapshot())));
            (svc.wake)();
            if auto_dl {
                maybe_auto_download_songs(newly_added, &svc).await;
            }
            let _ = svc.outgoing.send(Reply::YouTubeMusic(YouTubeMusicNews::Finished {
                ok: true,
                message: format!("Imported {count} songs from \u{201c}{title}\u{201d}."),
            }));
            (svc.wake)();
        }
        Err(msg) => {
            let _ = svc.outgoing.send(Reply::YouTubeMusic(YouTubeMusicNews::Finished { ok: false, message: msg }));
            (svc.wake)();
        }
    }
}
