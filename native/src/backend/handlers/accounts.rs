// the spotify and apple music accounts, which sync the same way behind their own sign-ins

use super::super::*;

impl Ctx {
    fn spotify_account(&self) -> SyncStore {
        SyncStore::Spotify(self.spotify.clone())
    }

    fn apple_account(&self) -> SyncStore {
        SyncStore::AppleMusic(self.apple.clone())
    }

    fn account_tasks(&self, store: &SyncStore) -> &TaskSlot {
        match store {
            SyncStore::Spotify(_) => &self.spotify_tasks,
            SyncStore::AppleMusic(_) => &self.apple_tasks,
        }
    }

    fn account_connecting(&self, store: &SyncStore, on: bool) {
        self.send(store.connecting(on));
        self.send(store.snapshot());
    }

    // signed in here because someone did so on a paired phone
    pub(in crate::backend) async fn accounts_arrived(self, news: Value) -> Option<Reply> {
        sync_ytmusic_auth(&self.innertube, &self.ytmusic, &self.library.get_settings().await).await;
        self.send(Reply::Spotify(SpotifyNews::Snapshot(self.spotify.snapshot())));
        self.send(Reply::AppleMusic(AppleMusicNews::Snapshot(self.apple.snapshot())));
        self.send(Reply::YouTubeMusic(YouTubeMusicNews::Snapshot(self.ytmusic.snapshot())));
        let device = news.get("device").and_then(Value::as_str).unwrap_or_default();
        for service in news.get("services").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
            self.toast(format!("Signed in to {service} from {device}."));
        }
        None
    }

    async fn account_disconnect(&self, store: &SyncStore) -> Option<Reply> {
        self.account_tasks(store).cancel().await;
        store.disconnect();
        crate::webview_login::desktop::clear_webview_session(&self.library.data_dir(), store.service());
        self.account_connecting(store, false);
        Some(Reply::Toast(format!("Disconnected {}.", store.name())))
    }

    async fn account_cancel(&self, store: &SyncStore) -> Option<Reply> {
        self.account_tasks(store).cancel().await;
        self.send(store.connecting(false));
        Some(store.finished(false, format!("{} sync cancelled.", store.name())))
    }

    fn account_signed_in(&self, store: &SyncStore, result: Result<String, String>) {
        self.account_connecting(store, false);
        self.toast(match result {
            Ok(name) => format!("{} connected as {name}.", store.name()),
            Err(msg) => msg,
        });
    }

    async fn account_connect(&self, store: &SyncStore) -> Option<Reply> {
        self.account_tasks(store).cancel().await;
        self.account_connecting(store, true);
        let (ctx, account) = (self.clone(), store.clone());
        self.account_tasks(store)
            .replace(async move {
                let http = &ctx.innertube.http;
                let result = match &account {
                    SyncStore::Spotify(s) => spotify_webview_connect(http, s, &ctx.outgoing, &ctx.wake).await,
                    SyncStore::AppleMusic(s) => apple_webview_connect(http, s, &ctx.outgoing, &ctx.wake).await,
                };
                ctx.account_signed_in(&account, result);
            })
            .await;
        None
    }

    async fn account_sync(&self, store: &SyncStore, full: bool) -> Option<Reply> {
        let (account, svc) = (store.clone(), self.sync_services());
        let sync = async move {
            match &account {
                SyncStore::Spotify(s) => run_spotify_account_sync(full, false, s, &svc).await,
                SyncStore::AppleMusic(s) => run_apple_account_sync(full, false, s, &svc).await,
            }
        };
        let started = self.account_tasks(store).start(sync).await;
        (!started).then(|| Reply::Toast(store.busy_message().into()))
    }

    async fn account_import_file(&self, store: &SyncStore) -> Option<Reply> {
        let path = match store {
            SyncStore::Spotify(_) => crate::system::pick_file("Import Spotify CSV or JSON", "Spotify export", &["csv", "json"]).await?,
            SyncStore::AppleMusic(_) => crate::system::pick_file("Import Apple Music XML, CSV, or JSON", "Apple Music export", &["xml", "csv", "json"]).await?,
        };
        let raw = match tokio::fs::read_to_string(&path).await {
            Ok(raw) => raw,
            Err(e) => return Some(Reply::Toast(format!("Couldn't read file ({e})."))),
        };
        let filename = path.file_name().and_then(|s| s.to_str());
        let (parsed, tag) = match store {
            SyncStore::Spotify(_) => (spotify::parse_import_file(&raw, filename.unwrap_or("import.csv")), ""),
            SyncStore::AppleMusic(_) => (apple_music::parse_import_file(&raw, filename.unwrap_or("library.xml")), "am:"),
        };
        let (title, tracks, as_liked) = match parsed {
            Ok(parsed) => parsed,
            Err(msg) => return Some(Reply::Toast(msg)),
        };
        let item = SyncListImport { source_key: format!("file:{tag}{title}"), title, cover_url: None, tracks, as_liked };
        let (account, svc) = (store.clone(), self.sync_services());
        let started = self.account_tasks(store).start(async move { run_sync_list_import(item, &account, &svc).await }).await;
        (!started).then(|| Reply::Toast(store.busy_message().into()))
    }

    async fn account_import_link(&self, store: &SyncStore, url: String) -> Option<Reply> {
        let url = url.trim().to_string();
        if url.is_empty() {
            return Some(Reply::Toast(match store {
                SyncStore::Spotify(_) => "Paste a Spotify playlist, album, or track link first.".into(),
                SyncStore::AppleMusic(_) => "Paste an Apple Music playlist, album, or song link first.".into(),
            }));
        }
        let (account, svc) = (store.clone(), self.sync_services());
        let started = self.account_tasks(store).start(async move { import_public_link(&url, &account, &svc).await }).await;
        (!started).then(|| Reply::Toast(store.busy_message().into()))
    }

    async fn account_undo(&self, store: &SyncStore) -> Option<Reply> {
        let Some(batch) = store.take_undo() else {
            return Some(Reply::Toast("Nothing to undo.".into()));
        };
        let reverted = self
            .library
            .undo_spotify_sync(&batch.liked_ids, &batch.created_playlist_ids, &batch.added_to_playlists)
            .await;
        self.send_library().await;
        self.send(store.snapshot());
        Some(Reply::Toast(format!("Undid last {} sync ({reverted} items reverted).", store.name())))
    }

    fn account_clear_unmatched(&self, store: &SyncStore) -> Option<Reply> {
        store.clear_unmatched();
        Some(store.snapshot())
    }

    // the song the listener picked themselves takes the place of the one matched for them
    async fn account_pin_match(&self, store: &SyncStore, track: UnmatchedTrack, song: SongItem) -> Option<Reply> {
        let probe = SpotifyTrack {
            source_id: track.source_id.clone(),
            title: track.title,
            artist: track.artist,
            album: track.album,
            duration_ms: track.duration_ms,
            added_at_ms: None,
            isrc: track.isrc,
            cover_url: track.cover_url,
        };
        store.pin_match(track.source_id, song.clone());
        self.shared_matches.pin(&probe, song.clone());
        if let Some(old_id) = track.matched_video_id.filter(|id| *id != song.id) {
            match &track.target_playlist_id {
                Some(playlist) => {
                    self.library.remove_from_playlist(&old_id, playlist).await;
                }
                None => {
                    self.library.undo_spotify_sync(&[old_id], &[], &[]).await;
                }
            }
        }
        match &track.target_playlist_id {
            Some(playlist) => {
                self.library.add_all_to_playlist(vec![song.clone()], playlist).await;
            }
            None => {
                self.library.like_songs_batch(vec![song.clone()]).await;
            }
        }
        if store.auto_download_enabled() {
            let high_quality = self.library.get_settings().await.high_quality_audio;
            let _ = enqueue_offline_download(song, high_quality, false, &self.downloads()).await;
        }
        self.send_library().await;
        self.send(store.snapshot());
        Some(Reply::Toast("Pinned selected version.".into()))
    }

    pub(in crate::backend) async fn spotify_save_config(self, cfg: SpotifyConfig) -> Option<Reply> {
        let Ctx { spotify, .. } = self;
        spotify.save_config(cfg);
        Some(Reply::Spotify(SpotifyNews::Snapshot(spotify.snapshot())))
    }

    pub(in crate::backend) async fn spotify_disconnect(self) -> Option<Reply> {
        self.account_disconnect(&self.spotify_account()).await
    }

    pub(in crate::backend) async fn spotify_cancel(self) -> Option<Reply> {
        self.account_cancel(&self.spotify_account()).await
    }

    pub(in crate::backend) async fn spotify_undo(self) -> Option<Reply> {
        self.account_undo(&self.spotify_account()).await
    }

    pub(in crate::backend) async fn spotify_clear_unmatched(self) -> Option<Reply> {
        self.account_clear_unmatched(&self.spotify_account())
    }

    pub(in crate::backend) async fn spotify_sync(self, full: bool) -> Option<Reply> {
        self.account_sync(&self.spotify_account(), full).await
    }

    pub(in crate::backend) async fn spotify_import_file(self) -> Option<Reply> {
        self.account_import_file(&self.spotify_account()).await
    }

    pub(in crate::backend) async fn spotify_import_link(self, url: String) -> Option<Reply> {
        self.account_import_link(&self.spotify_account(), url).await
    }

    pub(in crate::backend) async fn spotify_pin_match(self, track: UnmatchedTrack, song: SongItem) -> Option<Reply> {
        self.account_pin_match(&self.spotify_account(), track, song).await
    }

    pub(in crate::backend) async fn spotify_connect(self) -> Option<Reply> {
        self.account_connect(&self.spotify_account()).await
    }

    pub(in crate::backend) async fn spotify_fetch_remote_playlists(self) -> Option<Reply> {
        let Ctx { innertube, spotify, outgoing, .. } = self;
        let res = spotify::fetch_playlists_session(&innertube.http, &spotify).await;
        if let Ok(ref list) = res {
            spotify.set_cached_playlists(list.clone());
            let _ = outgoing.send(Reply::Spotify(SpotifyNews::Snapshot(spotify.snapshot())));
        }
        Some(Reply::Spotify(SpotifyNews::RemotePlaylists(res)))
    }

    pub(in crate::backend) async fn spotify_fetch_remote_tracks(self, collection_id: String) -> Option<Reply> {
        let Ctx { innertube, spotify, .. } = self;
        let result = if collection_id == spotify::LIKED_COLLECTION_ID {
            let empty = std::collections::HashSet::new();
            spotify::fetch_liked_tracks_session(&innertube.http, &spotify, &empty, false).await
        } else {
            spotify::fetch_playlist_tracks_session(&innertube.http, &spotify, &collection_id).await
        };
        Some(Reply::Spotify(SpotifyNews::RemoteTracks { collection_id, result }))
    }

    pub(in crate::backend) async fn spotify_candidates(self, track: UnmatchedTrack) -> Option<Reply> {
        let Ctx { innertube, .. } = self;
        let source_id = track.source_id.clone();
        let candidates = spotify::find_candidates(&innertube, &track).await;
        Some(Reply::Spotify(SpotifyNews::Candidates { source_id, candidates }))
    }

    pub(in crate::backend) async fn spotify_import_artists(self) -> Option<Reply> {
        let svc = self.sync_services();
        let Ctx { spotify, .. } = self;
        let sp_bg = spotify.clone();
        tokio::spawn(async move {
            run_spotify_artist_import(&sp_bg, &svc).await;
        });
        None
    }

    pub(in crate::backend) async fn apple_music_save_config(self, cfg: AppleMusicConfig) -> Option<Reply> {
        let Ctx { apple, .. } = self;
        apple.save_config(cfg);
        Some(Reply::AppleMusic(AppleMusicNews::Snapshot(apple.snapshot())))
    }

    pub(in crate::backend) async fn apple_music_disconnect(self) -> Option<Reply> {
        self.account_disconnect(&self.apple_account()).await
    }

    pub(in crate::backend) async fn apple_music_cancel(self) -> Option<Reply> {
        self.account_cancel(&self.apple_account()).await
    }

    pub(in crate::backend) async fn apple_music_undo(self) -> Option<Reply> {
        self.account_undo(&self.apple_account()).await
    }

    pub(in crate::backend) async fn apple_music_clear_unmatched(self) -> Option<Reply> {
        self.account_clear_unmatched(&self.apple_account())
    }

    pub(in crate::backend) async fn apple_music_sync(self, full: bool) -> Option<Reply> {
        self.account_sync(&self.apple_account(), full).await
    }

    pub(in crate::backend) async fn apple_music_import_file(self) -> Option<Reply> {
        self.account_import_file(&self.apple_account()).await
    }

    pub(in crate::backend) async fn apple_music_import_link(self, url: String) -> Option<Reply> {
        self.account_import_link(&self.apple_account(), url).await
    }

    pub(in crate::backend) async fn apple_music_pin_match(self, track: UnmatchedTrack, song: SongItem) -> Option<Reply> {
        self.account_pin_match(&self.apple_account(), track, song).await
    }

    pub(in crate::backend) async fn apple_music_connect(self) -> Option<Reply> {
        self.account_connect(&self.apple_account()).await
    }

    pub(in crate::backend) async fn apple_music_connect_token(self, raw_token: String) -> Option<Reply> {
        if let Err(msg) = self.apple.set_manual_token(raw_token) {
            return Some(Reply::Toast(msg));
        }
        self.account_connecting(&self.apple_account(), true);
        let ctx = self.clone();
        self.apple_tasks
            .replace(async move {
                let http = &ctx.innertube.http;
                let result = apple_music::verify_session(http, &ctx.apple).await;
                if result.is_ok() {
                    let playlists = apple_music::fetch_playlists_session(http, &ctx.apple).await;
                    if let Ok(list) = &playlists {
                        ctx.apple.set_cached_playlists(list.clone());
                    }
                    ctx.send(Reply::AppleMusic(AppleMusicNews::RemotePlaylists(playlists)));
                }
                ctx.account_signed_in(&ctx.apple_account(), result);
            })
            .await;
        None
    }

    pub(in crate::backend) async fn apple_music_fetch_remote_playlists(self) -> Option<Reply> {
        let Ctx { innertube, apple, outgoing, .. } = self;
        let res = apple_music::fetch_playlists_session(&innertube.http, &apple).await;
        if let Ok(ref list) = res {
            apple.set_cached_playlists(list.clone());
        }
        let _ = outgoing.send(Reply::AppleMusic(AppleMusicNews::Snapshot(apple.snapshot())));
        Some(Reply::AppleMusic(AppleMusicNews::RemotePlaylists(res)))
    }

    pub(in crate::backend) async fn apple_music_fetch_remote_tracks(self, collection_id: String) -> Option<Reply> {
        let Ctx { innertube, apple, outgoing, .. } = self;
        let result = if collection_id == apple_music::LIBRARY_SONGS_COLLECTION_ID {
            let empty = std::collections::HashSet::new();
            apple_music::fetch_library_songs_session(&innertube.http, &apple, &empty, false).await
        } else {
            apple_music::fetch_playlist_tracks_session(&innertube.http, &apple, &collection_id).await
        };
        let _ = outgoing.send(Reply::AppleMusic(AppleMusicNews::Snapshot(apple.snapshot())));
        Some(Reply::AppleMusic(AppleMusicNews::RemoteTracks { collection_id, result }))
    }

    pub(in crate::backend) async fn apple_music_candidates(self, track: UnmatchedTrack) -> Option<Reply> {
        let Ctx { innertube, .. } = self;
        let source_id = track.source_id.clone();
        let candidates = apple_music::find_candidates(&innertube, &track).await;
        Some(Reply::AppleMusic(AppleMusicNews::Candidates { source_id, candidates }))
    }
}

async fn import_public_link(url: &str, store: &SyncStore, svc: &SyncServices) {
    store.emit_progress(svc, format!("Fetching {} link...", store.name()), 0, 0, 0, 0);
    let http = &svc.innertube.http;
    let found = match store {
        SyncStore::Spotify(_) => spotify::fetch_public_link(http, url)
            .await
            .map(|(kind, title, cover, tracks)| (kind == SpotifyLinkKind::Track, format!("link:{url}"), title, cover, tracks)),
        SyncStore::AppleMusic(s) => apple_music::fetch_public_link(http, s, url)
            .await
            .map(|(kind, title, cover, tracks)| (kind == AppleMusicLinkKind::Song, format!("link:am:{url}"), title, cover, tracks)),
    };
    match found {
        Ok((as_liked, source_key, title, cover_url, tracks)) => {
            run_sync_list_import(SyncListImport { source_key, title, cover_url, tracks, as_liked }, store, svc).await;
        }
        Err(msg) => store.emit_finished(svc, false, msg),
    }
}
