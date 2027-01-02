// starts the backend thread, says what's saved already and then answers requests until the app closes

use super::*;
use natki_core::integrations::shared::Accounts;

impl Backend {
    // wake is called whenever an answer lands, so an idle window knows to draw it
    pub fn start(wake: Wake) -> Result<Self, String> {
        let failed = |e: std::io::Error| format!("Couldn't start the background worker ({e}).");
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .max_blocking_threads(6)
            .enable_all()
            .thread_name("natki-core")
            .build()
            .map_err(failed)?;
        let (requests, incoming) = tokio::sync::mpsc::unbounded_channel::<Request>();
        let (outgoing, replies) = mpsc::channel();
        let (lib_outgoing, library_replies) = mpsc::channel();
        let (link_outgoing, link_replies) = mpsc::channel();
        let (mcp_tx, mcp_commands) = mpsc::channel();
        let channels = Channels { requests: requests.clone(), outgoing, lib_outgoing, link_outgoing, mcp_tx, wake };
        std::thread::Builder::new()
            .name("natki-backend".into())
            .spawn(move || {
                runtime.block_on(async move {
                    let (ctx, settings) = channels.open().await;
                    ctx.say_whats_saved(&settings).await;
                    ctx.start_background_jobs(&settings);
                    ctx.answer(incoming).await;
                });
            })
            .map_err(failed)?;
        let discord = Discord::start(crate::shell::integrations::builtin_discord_client_id().unwrap_or_default());
        Ok(Self { requests, discord, replies, library_replies, link_replies, mcp_commands })
    }
}

struct Channels {
    requests: tokio::sync::mpsc::UnboundedSender<Request>,
    outgoing: mpsc::Sender<Reply>,
    lib_outgoing: mpsc::Sender<LibraryReply>,
    link_outgoing: mpsc::Sender<LinkReply>,
    mcp_tx: mpsc::Sender<crate::mcp::McpCommand>,
    wake: Wake,
}

impl Channels {
    async fn open(self) -> (Ctx, AppSettings) {
        let Channels { requests, outgoing, lib_outgoing, link_outgoing, mcp_tx, wake } = self;
        let innertube = InnerTube::new();
        innertube.set_builtin_potoken_provider(crate::potoken_webview::builtin_provider());
        let lyrics = LyricsService::new(innertube.clone());
        let library = Library::new();
        // before the stores with sign-ins in them are opened, and before anything can change the settings
        natki_core::secrets::use_key_from(crate::keyring::key);
        library.open_sign_ins().await;
        let (notice_out, notice_wake) = (outgoing.clone(), wake.clone());
        library.on_notice(move |notice| {
            crate::diag::log(&format!("[library] {notice:?}"));
            if notice_out.send(Reply::Toast(notice.message().into())).is_ok() {
                notice_wake();
            }
        });
        let data_dir = library.data_dir();
        let local = LocalMusic::new(&data_dir);
        let mods = Arc::new(tokio::sync::RwLock::new(modules::load(&data_dir)));
        let link = LinkHub::new(library.clone(), local.clone());
        let accounts = Accounts::open(&data_dir);
        accounts.spotify.use_player(crate::spotify_player::opener());
        link.use_accounts(accounts.clone());

        // start Natki Link in the background so pairing, mDNS, remote control and library sync stay live
        let events = LinkEvents {
            requests: requests.clone(),
            lyrics: lyrics.clone(),
            outgoing: outgoing.clone(),
            link_outgoing: link_outgoing.clone(),
            wake: wake.clone(),
        };
        link.start(env!("CARGO_PKG_VERSION"), move |event, payload| events.heard(event, payload)).await;
        link.window_shown();
        // a song the app was closed in the middle of last time counts now, and goes to the paired devices with the next sync
        library.finish_pending_listen().await;
        // phones reach this computer only once windows firewall lets this exe take calls, asked once per exe
        open_firewall(false, &link_outgoing, &wake);

        crate::webview_login::desktop::clear_all_webview_sessions(&data_dir);

        let settings = library.get_settings().await;
        let mcp_host = crate::mcp::McpHost::new(innertube.clone(), library.clone(), mcp_tx, outgoing.clone(), wake.clone());
        let ctx = Ctx {
            recommender: Recommender::new(innertube.clone()),
            mcp_host: Arc::new(tokio::sync::Mutex::new(mcp_host)),
            remote_sources: Arc::new(natki_core::sources::RemoteSources::new(data_dir.clone())),
            plex_pin: TaskSlot::default(),
            image_gate: Arc::new(Semaphore::new(12)),
            image_bytes_cache: Arc::default(),
            mood_gate: Arc::new(Semaphore::new(3)),
            release_check_lock: Arc::default(),
            offline: OfflineStore::open(&data_dir, downloads_dir_from_settings(&settings)),
            download_sem: Arc::new(Semaphore::new(MAX_CONCURRENT_DOWNLOADS)),
            active_downloads: Arc::default(),
            consecutive_dl_failures: Arc::default(),
            stream_busy: Arc::default(),
            smart_protected: Arc::default(),
            smart_failures: Arc::default(),
            smart_tasks: TaskSlot::default(),
            shared_matches: natki_core::integrations::matcher::SharedMatchCache::open(&data_dir),
            spotify: accounts.spotify,
            spotify_tasks: TaskSlot::default(),
            apple: accounts.apple,
            apple_tasks: TaskSlot::default(),
            ytmusic: accounts.youtube,
            ytmusic_tasks: TaskSlot::default(),
            innertube,
            lyrics,
            library,
            local,
            link,
            mods,
            requests,
            outgoing,
            lib_outgoing,
            link_outgoing,
            wake,
        };
        ctx.innertube.attach_session_store(&data_dir).await;
        if let Err(msg) = ctx.innertube.apply_network_config(network_config_from_settings(&settings)).await {
            crate::diag::log(&format!("network config error on startup: {msg}"));
        }
        sync_ytmusic_auth(&ctx.innertube, &ctx.ytmusic, &settings).await;
        (ctx, settings)
    }
}

// what natki link has to say, turned into messages for the ui
struct LinkEvents {
    requests: tokio::sync::mpsc::UnboundedSender<Request>,
    lyrics: Arc<LyricsService>,
    outgoing: mpsc::Sender<Reply>,
    link_outgoing: mpsc::Sender<LinkReply>,
    wake: Wake,
}

impl LinkEvents {
    fn heard(&self, event: &str, payload: Value) {
        let Self { requests, lyrics, outgoing, link_outgoing, wake } = self;
        match event {
            "link://changed" | "link://remote" | "link://controller" => {
                let _ = requests.send(Request::LinkState);
            }
            "link://paired" => {
                let _ = requests.send(Request::LinkState);
                let name = payload.get("name").and_then(|v| v.as_str()).unwrap_or_default().to_string();
                if link_outgoing.send(LinkReply::Paired { name }).is_ok() {
                    wake();
                }
            }
            "link://command" => {
                if link_outgoing.send(LinkReply::Command(payload)).is_ok() {
                    wake();
                }
            }
            "link://toast" => {
                if let Some(msg) = payload.as_str().or_else(|| payload.get("message").and_then(|v| v.as_str())) {
                    if link_outgoing.send(LinkReply::Toast(msg.to_string())).is_ok() {
                        wake();
                    }
                }
            }
            "link://accounts" => {
                let _ = requests.send(Request::AccountsArrived(payload));
            }
            "library://changed" => {
                let _ = requests.send(Request::Library);
            }
            "lyrics://changed" => {
                let lyrics_srv = lyrics.clone();
                let out = outgoing.clone();
                let wake = wake.clone();
                tokio::spawn(async move {
                    lyrics_srv.clear_all().await;
                    if out.send(Reply::LyricsSynced).is_ok() {
                        wake();
                    }
                });
            }
            "settings://changed" => {
                let _ = requests.send(Request::GetSettings);
            }
            "link://unreachable" => {
                // a phone answers this computer but can't call it: check the firewall and put it right
                let (tell, wake) = (link_outgoing.clone(), wake.clone());
                std::thread::spawn(move || {
                    let outcome = crate::firewall::ensure(true);
                    if let Some(msg) = crate::firewall::message(outcome, true) {
                        if tell.send(LinkReply::Toast(msg.into())).is_ok() {
                            wake();
                        }
                    }
                });
            }
            "link://log" => {
                if let Some(line) = payload.as_str() {
                    crate::diag::log(line);
                }
            }
            "link://synced" => {
                let ok = payload.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
                let result = if ok {
                    Ok(payload.get("message").and_then(|v| v.as_str()).unwrap_or_default().to_string())
                } else {
                    Err(payload.get("error").and_then(|v| v.as_str()).unwrap_or("Sync failed").to_string())
                };
                let _ = link_outgoing.send(LinkReply::SyncResult(result));
                let _ = requests.send(Request::LinkState);
                wake();
            }
            _ => {}
        }
    }
}

fn open_firewall(asked_by_device: bool, tell: &mpsc::Sender<LinkReply>, wake: &Wake) {
    let (tell, wake) = (tell.clone(), wake.clone());
    std::thread::spawn(move || {
        let outcome = crate::firewall::ensure(asked_by_device);
        if let Some(msg) = crate::firewall::message(outcome, asked_by_device) {
            if tell.send(LinkReply::Toast(msg.into())).is_ok() {
                wake();
            }
        }
    });
}

impl Ctx {
    async fn say_whats_saved(&self, settings: &AppSettings) {
        let playlists_marked = self
            .library
            .backfill_playlist_sources(
                &self.spotify.synced_local_playlist_ids(),
                &self.apple.synced_local_playlist_ids(),
                &self.ytmusic.synced_local_playlist_ids(),
            )
            .await;
        if playlists_marked {
            self.send_library().await;
        }
        self.mcp_host.lock().await.sync(crate::mcp::mcp_enabled(settings)).await;
        for reply in [
            Reply::Settings(settings.clone()),
            Reply::Session(self.library.get_session().await),
            Reply::LocalTracks { tracks: self.local.all().await, scanning: false },
            Reply::Remote(RemoteReply::List(self.remote_sources.list().await)),
            Reply::Offline(OfflineNews::Snapshot(self.offline.snapshot())),
            Reply::Spotify(SpotifyNews::Snapshot(self.spotify.snapshot())),
            Reply::AppleMusic(AppleMusicNews::Snapshot(self.apple.snapshot())),
            Reply::YouTubeMusic(YouTubeMusicNews::Snapshot(self.ytmusic.snapshot())),
            Reply::Storage(compute_storage(&self.library, &self.local, &self.offline).await),
        ] {
            let _ = self.outgoing.send(reply);
        }
        let _ = self.link_outgoing.send(LinkReply::State(self.link.state().await));
        (self.wake)();
    }

    // everything that goes on by itself, each kept from slowing the start down
    fn start_background_jobs(&self, settings: &AppSettings) {
        let data_dir = self.library.data_dir();
        tokio::task::spawn_blocking(move || natki_core::backup::strip_old_auto_backups(&data_dir));
        // Smart Downloads wait 45s after launch so startup/sync/first stream stay uncontended
        let ctx = self.clone();
        tokio::spawn(async move {
            tokio::time::sleep(SMART_STARTUP_DELAY).await;
            loop {
                if offline::smart_config_from_settings(&ctx.library.get_settings().await).enabled {
                    spawn_smart_cycle(&ctx.smart_downloads(), &ctx.smart_tasks).await;
                }
                tokio::time::sleep(SMART_TICK_INTERVAL).await;
            }
        });

        // Release Radar checks followed YouTube artists quietly every hour (6h cooldown per artist)
        let ctx = self.clone();
        tokio::spawn(async move {
            tokio::time::sleep(RELEASE_STARTUP_DELAY).await;
            loop {
                run_release_radar_pass(false, &ctx).await;
                tokio::time::sleep(RELEASE_TICK_INTERVAL).await;
            }
        });

        self.auto_sync_accounts();

        // reconcile offline downloads once (cleans orphan .part files and heals renames)
        let ctx = self.clone();
        tokio::spawn(async move {
            let offline = ctx.offline.clone();
            let report = tokio::task::spawn_blocking(move || offline.reconcile()).await.ok();
            if report.is_some_and(|r| r.changed()) {
                ctx.send(Reply::Offline(OfflineNews::Snapshot(ctx.offline.snapshot())));
                ctx.send(Reply::Storage(compute_storage(&ctx.library, &ctx.local, &ctx.offline).await));
            }
        });

        // rescan local music folders and imported files
        let (folders, files) = (settings.shared_folders.clone(), settings.local_files.clone());
        if !folders.is_empty() || !files.is_empty() {
            let ctx = self.clone();
            tokio::spawn(async move {
                ctx.local.rescan(folders, files).await;
                ctx.send(Reply::LocalTracks { tracks: ctx.local.all().await, scanning: false });
                let _ = ctx.requests.send(Request::LinkState);
            });
        }
    }

    // optional account syncs on startup (>= 5-minute cooldown each), a second apart so they never crowd each other
    fn auto_sync_accounts(&self) {
        if self.spotify.should_auto_sync(SpotifyStore::now_unix()) {
            let (store, svc) = (self.spotify.clone(), self.sync_services());
            auto_sync(4, &self.spotify_tasks, async move { run_spotify_account_sync(false, true, &store, &svc).await });
        }
        if self.apple.should_auto_sync(AppleMusicStore::now_unix()) {
            let (store, svc) = (self.apple.clone(), self.sync_services());
            auto_sync(5, &self.apple_tasks, async move { run_apple_account_sync(false, true, &store, &svc).await });
        }
        if self.ytmusic.should_auto_sync(YouTubeMusicStore::now_unix()) {
            let (store, svc) = (self.ytmusic.clone(), self.sync_services());
            auto_sync(6, &self.ytmusic_tasks, async move { run_ytmusic_account_sync(false, true, &store, &svc).await });
        }
    }

    async fn answer(self, mut incoming: tokio::sync::mpsc::UnboundedReceiver<Request>) {
        while let Some(request) = incoming.recv().await {
            // Apply session/network mutations sequentially before spawning any queued Request::Stream
            match request {
                Request::Recover => self.innertube.recover().await,
                Request::ResetYouTubeSession => {
                    self.innertube.reset_session().await;
                    self.toast("YouTube session reset.");
                }
                Request::UpdateSettings(settings) => self.update_settings(settings).await,
                request => {
                    let ctx = self.clone();
                    tokio::spawn(async move {
                        let reply = ctx.clone().handle(request).await;
                        ctx.notice_expired_session().await;
                        if let Some(reply) = reply {
                            ctx.send(reply);
                        }
                    });
                }
            }
        }
    }

    async fn notice_expired_session(&self) {
        if self.innertube.take_auth_expired() {
            self.ytmusic.mark_needs_reconnect();
            sync_ytmusic_auth(&self.innertube, &self.ytmusic, &self.library.get_settings().await).await;
            self.send(Reply::YouTubeMusic(YouTubeMusicNews::Snapshot(self.ytmusic.snapshot())));
            self.toast("YouTube Music session expired — fell back to guest mode.");
        }
    }

    async fn update_settings(&self, settings: AppSettings) {
        let prev = self.library.get_settings().await;
        let saved = self.library.update_settings(settings).await;
        let hub = self.link.clone();
        tokio::spawn(async move { hub.follow_settings().await });
        if saved.shared_folders != prev.shared_folders || saved.local_files != prev.local_files {
            let local_bg = self.local.clone();
            let out_bg = self.outgoing.clone();
            let link_out_bg = self.link_outgoing.clone();
            let link_bg = self.link.clone();
            let wk_bg = self.wake.clone();
            let folders = saved.shared_folders.clone();
            let files = saved.local_files.clone();
            tokio::spawn(async move {
                local_bg.rescan(folders, files).await;
                let _ = out_bg.send(Reply::LocalTracks { tracks: local_bg.all().await, scanning: false });
                let _ = link_out_bg.send(LinkReply::State(link_bg.state().await));
                wk_bg();
            });
        }
        self.mcp_host.lock().await.sync(crate::mcp::mcp_enabled(&saved)).await;
        let prev_net = network_config_from_settings(&prev);
        let next_net = network_config_from_settings(&saved);
        if prev_net != next_net {
            if let Err(msg) = self.innertube.apply_network_config(next_net).await {
                let _ = self.outgoing.send(Reply::Toast(msg));
            }
        }
        if ytmusic_auth_flags(&prev) != ytmusic_auth_flags(&saved) {
            sync_ytmusic_auth(&self.innertube, &self.ytmusic, &saved).await;
        }
        let prev_smart = offline::smart_config_from_settings(&prev);
        let next_smart = offline::smart_config_from_settings(&saved);
        if prev_smart.enabled && !next_smart.enabled {
            self.smart_tasks.cancel().await;
        } else if next_smart.enabled && next_smart != prev_smart {
            spawn_smart_cycle(&self.smart_downloads(), &self.smart_tasks).await;
        }
        if self.outgoing.send(Reply::Settings(saved)).is_ok() {
            (self.wake)();
        }
    }

    async fn handle(self, request: Request) -> Option<Reply> {
        match request {
            // these change the session itself, so the loop has already dealt with them in order
            Request::Recover | Request::ResetYouTubeSession | Request::UpdateSettings(_) => None,
            Request::Home => self.home().await,
            Request::Recommend { hide_explicit } => self.recommend(hide_explicit).await,
            Request::Image { key, url, width, height, blur, fit } => self.image(key, url, width, height, blur, fit).await,
            Request::Lyrics(song, pick) => self.lyrics(song, pick).await,
            Request::ImportLyrics(song) => self.import_lyrics(song).await,
            Request::ImportLyricsText { song, raw } => self.import_lyrics_text(song, raw).await,
            Request::ImportLyricsUrl { song, url } => self.import_lyrics_url(song, url).await,
            Request::RemoveImportedLyrics(song) => self.remove_imported_lyrics(song).await,
            Request::LyricsScan(song) => self.lyrics_scan(song).await,
            Request::SetLyricsOffset { song_id, offset_ms } => self.set_lyrics_offset(song_id, offset_ms).await,
            Request::SetSongTuning { song_id, tuning } => self.set_song_tuning(song_id, tuning).await,
            Request::SetSongEdit { song_id, edit } => self.set_song_edit(song_id, edit).await,
            Request::MarkAiArtists { entries } => self.mark_ai_artists(entries).await,
            Request::UnmarkAiArtist { key } => self.unmark_ai_artist(key).await,
            Request::AnalyzeAudio { song_id, source, codec, sample_rate } => self.analyze_audio(song_id, source, codec, sample_rate).await,
            Request::AutoSyncLyrics { song_id, source, lines, manual } => self.auto_sync_lyrics(song_id, source, lines, manual).await,
            Request::PickCoverImage { song_id } => self.pick_cover_image(song_id).await,
            Request::ImportEqFile => self.import_eq_file().await,
            Request::AutoEqIndex { refresh } => self.autoeq_index(refresh).await,
            Request::AutoEqPreset(entry) => self.autoeq_preset(entry).await,
            Request::Canvas { song, high_quality } => self.canvas(song, high_quality).await,
            Request::CollectionCanvas { key, title, artist, is_album, first_song, high_quality } => self.collection_canvas(key, title, artist, is_album, first_song, high_quality).await,
            Request::Stream { song, high_quality, fresh } => self.stream(song, high_quality, fresh).await,
            Request::UpgradeStream { song, main_source, position_secs } => self.upgrade_stream(song, main_source, position_secs).await,
            Request::TestProxy(cfg) => self.test_proxy(cfg).await,
            Request::TestPoToken(url) => self.test_po_token(url).await,
            Request::Collection(id) => self.collection(id).await,
            Request::Next(song_id) => self.next(song_id).await,
            Request::More { seed, continuation } => self.more(seed, continuation).await,
            Request::Library => self.library().await,
            Request::SetPlaylistCover { playlist_id, cover } => self.set_playlist_cover(playlist_id, cover).await,
            Request::SaveFromDevice(song) => self.save_from_device(song).await,
            Request::Outputs => self.outputs().await,
            Request::PickPicture => self.pick_picture().await,
            Request::PickPlaylistCover { playlist_id } => self.pick_playlist_cover(playlist_id).await,
            Request::Playlist(edit) => self.playlist(edit).await,
            Request::ToggleLike(song) => self.toggle_like(song).await,
            Request::RecordPlay { song, at } => self.record_play(song, at).await,
            Request::CheckpointListen(pending) => self.checkpoint_listen(pending).await,
            Request::SaveSession(session) => self.save_session(session).await,
            Request::RecordListen { song, started_ms, listened_ms } => self.record_listen(song, started_ms, listened_ms).await,
            Request::GetSettings => self.get_settings().await,
            Request::StorageStats => self.storage_stats().await,
            Request::DiagnoseLibrary => self.diagnose_library().await,
            Request::RepairLibrary => self.repair_library().await,
            Request::ClearCache => self.clear_cache().await,
            Request::DownloadSong { song, high_quality } => self.download_song(song, high_quality).await,
            Request::DownloadBatch { songs, high_quality } => self.download_batch(songs, high_quality).await,
            Request::DownloadAllLibrary { high_quality } => self.download_all_library(high_quality).await,
            Request::CancelDownload(song_id) => self.cancel_download(song_id).await,
            Request::CancelAllDownloads => self.cancel_all_downloads().await,
            Request::RemoveOffline { song_id, delete_file } => self.remove_offline(song_id, delete_file).await,
            Request::PromoteOffline(song_id) => self.promote_offline(song_id).await,
            Request::ClearSmartDownloads => self.clear_smart_downloads().await,
            Request::RunSmartDownloadsNow => self.run_smart_downloads_now().await,
            Request::SetSmartProtected(song_ids) => self.set_smart_protected(song_ids).await,
            Request::VerifyOffline => self.verify_offline().await,
            Request::ClearOffline { delete_files } => self.clear_offline(delete_files).await,
            Request::PickDownloadsDir => self.pick_downloads_dir().await,
            Request::PrepareBackupExport => self.prepare_backup_export().await,
            Request::RunBackupExport { scope } => self.run_backup_export(scope).await,
            Request::ImportUserData | Request::PickBackupImport => self.import_user_data().await,
            Request::PreviewBackupPath(path) => self.preview_backup_path(path).await,
            Request::RunBackupImport { path, scope, mode } => self.run_backup_import(path, scope, mode).await,
            Request::LocalTracks => self.local_tracks().await,
            Request::ReorderLocal { track_id, onto_id } => self.reorder_local(track_id, onto_id).await,
            Request::RemoteList => self.remote_list().await,
            Request::RemoteSave { account, secret } => self.remote_save(account, secret).await,
            Request::RemoteDelete(account_id) => self.remote_delete(account_id).await,
            Request::RemoteTest { account, secret } => self.remote_test(account, secret).await,
            Request::RemoteBrowse { account_id, query } => self.remote_browse(account_id, query).await,
            Request::RemotePlexPinCancel => self.remote_plex_pin_cancel().await,
            Request::RemotePlexPinStart { account_id } => self.remote_plex_pin_start(account_id).await,
            Request::RemoteDiscoverDlna => self.remote_discover_dlna().await,
            Request::PickMusicFolder => self.pick_music_folder().await,
            Request::PickLocalFiles => self.pick_local_files().await,
            Request::ScanOsLocal => self.scan_os_local().await,
            Request::RemoveLocalFolder(folder) => self.remove_local_folder(folder).await,
            Request::RemoveLocalFile(file) => self.remove_local_file(file).await,
            Request::RescanLocal => self.rescan_local().await,
            Request::LinkState => self.link_state().await,
            Request::AccountsArrived(news) => self.accounts_arrived(news).await,
            Request::LinkOpenPairing => self.link_open_pairing().await,
            Request::LinkClosePairing => self.link_close_pairing().await,
            Request::LinkPair { peer_id, address, code } => self.link_pair(peer_id, address, code).await,
            Request::LinkUpdateDevice { id, patch } => self.link_update_device(id, patch).await,
            Request::LinkUnlink(id) => self.link_unlink(id).await,
            Request::LinkSync(id) => self.link_sync(id).await,
            Request::LinkSyncProfile(id) => self.link_sync_profile(id).await,
            Request::LinkRemoteStart(id) => self.link_remote_start(id).await,
            Request::LinkRemoteStop => self.link_remote_stop().await,
            Request::LinkRemoteWatch(open) => self.link_remote_watch(open).await,
            Request::LinkRemoteCommand { action, position, value } => self.link_remote_command(action, position, value).await,
            Request::LinkRemoteQueue { action, index } => self.link_remote_queue(action, index).await,
            Request::LinkHandOver { id, songs, index, position } => self.link_hand_over(id, songs, index, position).await,
            Request::LinkRemotePlay { songs, index, position, mode, title } => self.link_remote_play(songs, index, position, mode, title).await,
            Request::LinkUpdatePlayer(mirror) => self.link_update_player(mirror).await,
            Request::NowPlaying(accounts, listen) => self.now_playing(accounts, listen).await,
            Request::Scrobble(accounts, listen) => self.scrobble(accounts, listen).await,
            Request::LastfmConnect { key, secret } => self.lastfm_connect(key, secret).await,
            Request::Search { query, filter, hide_explicit } => self.search(query, filter, hide_explicit).await,
            Request::SearchMore { query, filter, token, hide_explicit } => self.search_more(query, filter, token, hide_explicit).await,
            Request::SearchSuggestions { query, hide_explicit } => self.search_suggestions(query, hide_explicit).await,
            Request::Moods => self.moods().await,
            Request::Category { browse_id, params } => self.category(browse_id, params).await,
            Request::MoodCovers { browse_id, params } => self.mood_covers(browse_id, params).await,
            Request::Artist(id) => self.artist(id).await,
            Request::ArtistEditorial { id, name } => self.artist_editorial(id, name).await,
            Request::ArtistClip { id, url, high_quality } => self.artist_clip(id, url, high_quality).await,
            Request::SongAbout(song) => self.song_about(song).await,
            Request::VideoStream { song, picked, high_quality } => self.video_stream(song, picked, high_quality).await,
            Request::SaveRecapPng { width, height, pixels, filename } => self.save_recap_png(width, height, pixels, filename).await,
            Request::Modules => self.modules().await,
            Request::ModuleAdd(link) => self.module_add(link).await,
            Request::ModulePickFile => self.module_pick_file().await,
            Request::ModuleSave(module) => self.module_save(module).await,
            Request::ModuleRemove(id) => self.module_remove(id).await,
            Request::Profile(edit) => self.profile(edit).await,
            Request::CheckUpdate { previews, manual } => self.check_update(previews, manual).await,
            Request::DownloadUpdate(release) => self.download_update(release).await,
            Request::ListenbrainzCheck(token) => self.listenbrainz_check(token).await,
            Request::McpRestart => self.mcp_restart().await,
            Request::SpotifySaveConfig(cfg) => self.spotify_save_config(cfg).await,
            Request::SpotifyDisconnect => self.spotify_disconnect().await,
            Request::SpotifyCancel => self.spotify_cancel().await,
            Request::SpotifyConnect => self.spotify_connect().await,
            Request::SpotifySync { full } => self.spotify_sync(full).await,
            Request::SpotifyImportFile => self.spotify_import_file().await,
            Request::SpotifyImportLink(url) => self.spotify_import_link(url).await,
            Request::SpotifyUndo => self.spotify_undo().await,
            Request::SpotifyClearUnmatched => self.spotify_clear_unmatched().await,
            Request::SpotifyFetchRemotePlaylists => self.spotify_fetch_remote_playlists().await,
            Request::SpotifyFetchRemoteTracks { collection_id } => self.spotify_fetch_remote_tracks(collection_id).await,
            Request::SpotifyCandidates(track) => self.spotify_candidates(track).await,
            Request::SpotifyPinMatch { track, song } => self.spotify_pin_match(track, song).await,
            Request::AppleMusicSaveConfig(cfg) => self.apple_music_save_config(cfg).await,
            Request::AppleMusicDisconnect => self.apple_music_disconnect().await,
            Request::AppleMusicCancel => self.apple_music_cancel().await,
            Request::AppleMusicConnect => self.apple_music_connect().await,
            Request::AppleMusicConnectToken(raw_token) => self.apple_music_connect_token(raw_token).await,
            Request::AppleMusicSync { full } => self.apple_music_sync(full).await,
            Request::AppleMusicImportFile => self.apple_music_import_file().await,
            Request::AppleMusicImportLink(url) => self.apple_music_import_link(url).await,
            Request::AppleMusicUndo => self.apple_music_undo().await,
            Request::AppleMusicClearUnmatched => self.apple_music_clear_unmatched().await,
            Request::AppleMusicFetchRemotePlaylists => self.apple_music_fetch_remote_playlists().await,
            Request::AppleMusicFetchRemoteTracks { collection_id } => self.apple_music_fetch_remote_tracks(collection_id).await,
            Request::AppleMusicCandidates(track) => self.apple_music_candidates(track).await,
            Request::AppleMusicPinMatch { track, song } => self.apple_music_pin_match(track, song).await,
            Request::YtMusicSaveConfig(cfg) => self.yt_music_save_config(cfg).await,
            Request::YtMusicDisconnect => self.yt_music_disconnect().await,
            Request::YtMusicCancel => self.yt_music_cancel().await,
            Request::YtMusicConnect => self.yt_music_connect().await,
            Request::YtMusicConnectCookie(raw_cookie) => self.yt_music_connect_cookie(raw_cookie).await,
            Request::YtMusicSync { full } => self.yt_music_sync(full).await,
            Request::YtMusicImportLink(url) => self.yt_music_import_link(url).await,
            Request::YtMusicUndo => self.yt_music_undo().await,
            Request::YtMusicFetchRemotePlaylists => self.yt_music_fetch_remote_playlists().await,
            Request::YtMusicFetchRemoteTracks { collection_id } => self.yt_music_fetch_remote_tracks(collection_id).await,
            Request::SpotifyImportArtists => self.spotify_import_artists().await,
            Request::YtMusicImportArtists => self.yt_music_import_artists().await,
            Request::CheckArtistReleases => self.check_artist_releases().await,
        }
    }
}

fn auto_sync(after_secs: u64, tasks: &TaskSlot, sync: impl std::future::Future<Output = ()> + Send + 'static) {
    let tasks = tasks.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(after_secs)).await;
        tasks.start(sync).await;
    });
}
