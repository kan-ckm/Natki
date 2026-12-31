// the calls the ui makes, each a message to the backend thread that returns at once

use super::*;

impl Backend {
    pub fn home(&self) {
        let _ = self.requests.send(Request::Home);
    }

    pub fn recommend(&self, hide_explicit: bool) {
        let _ = self.requests.send(Request::Recommend { hide_explicit });
    }

    // blur softens it after scaling, fit preserves full aspect without cropping for transparent wordmarks
    pub fn image(&self, key: String, url: String, width: u32, height: u32, blur: f32, fit: bool) {
        let _ = self.requests.send(Request::Image { key, url, width, height, blur, fit });
    }

    pub fn lyrics(&self, song: SongItem, pick: LyricsPick) {
        let _ = self.requests.send(Request::Lyrics(song, pick));
    }

    // asks every enabled source, for the source picker's list
    pub fn lyrics_scan(&self, song: SongItem) {
        let _ = self.requests.send(Request::LyricsScan(song));
    }

    pub fn import_lyrics(&self, song: SongItem) {
        let _ = self.requests.send(Request::ImportLyrics(song));
    }

    pub fn import_lyrics_text(&self, song: SongItem, raw: String) {
        let _ = self.requests.send(Request::ImportLyricsText { song, raw });
    }

    pub fn import_lyrics_url(&self, song: SongItem, url: String) {
        let _ = self.requests.send(Request::ImportLyricsUrl { song, url });
    }

    pub fn remove_imported_lyrics(&self, song: SongItem) {
        let _ = self.requests.send(Request::RemoveImportedLyrics(song));
    }

    pub fn set_lyrics_offset(&self, song_id: String, offset_ms: i32) {
        let _ = self.requests.send(Request::SetLyricsOffset { song_id, offset_ms });
    }

    pub fn set_song_tuning(&self, song_id: String, tuning: Option<natki_core::library::SongTuning>) {
        let _ = self.requests.send(Request::SetSongTuning { song_id, tuning });
    }

    pub fn set_song_edit(&self, song_id: String, edit: Option<natki_core::library::SongEdit>) {
        let _ = self.requests.send(Request::SetSongEdit { song_id, edit });
    }

    pub fn mark_ai_artists(&self, entries: Vec<(String, String)>) {
        let _ = self.requests.send(Request::MarkAiArtists { entries });
    }

    pub fn unmark_ai_artist(&self, key: String) {
        let _ = self.requests.send(Request::UnmarkAiArtist { key });
    }

    pub fn analyze_audio(&self, song_id: String, source: Arc<crate::audio::stream::StreamBuffer>, codec: String, sample_rate: Option<u32>) {
        let _ = self.requests.send(Request::AnalyzeAudio { song_id, source, codec, sample_rate });
    }

    pub fn auto_sync_lyrics(&self, song_id: String, source: Arc<crate::audio::stream::StreamBuffer>, lines: Vec<natki_core::lyrics::models::LyricLine>, manual: bool) {
        let _ = self.requests.send(Request::AutoSyncLyrics { song_id, source, lines, manual });
    }

    pub fn pick_cover_image(&self, song_id: String) {
        let _ = self.requests.send(Request::PickCoverImage { song_id });
    }

    pub fn import_eq_file(&self) {
        let _ = self.requests.send(Request::ImportEqFile);
    }

    pub fn autoeq_index(&self, refresh: bool) {
        let _ = self.requests.send(Request::AutoEqIndex { refresh });
    }

    pub fn autoeq_preset(&self, entry: natki_core::autoeq::AutoEqEntry) {
        let _ = self.requests.send(Request::AutoEqPreset(entry));
    }

    pub fn canvas(&self, song: SongItem, high_quality: bool) {
        let _ = self.requests.send(Request::Canvas { song, high_quality });
    }

    pub fn collection_canvas(&self, key: String, title: String, artist: String, is_album: bool, first_song: Option<SongItem>, high_quality: bool) {
        let _ = self.requests.send(Request::CollectionCanvas { key, title, artist, is_album, first_song, high_quality });
    }

    // fresh skips the link youtube gave last time, for a retry after it stopped working
    pub fn stream(&self, song: &SongItem, high_quality: bool, fresh: bool) {
        let _ = self.requests.send(Request::Stream { song: song.clone(), high_quality, fresh });
    }

    pub fn upgrade_stream(&self, song: SongItem, main_source: Arc<crate::audio::stream::StreamBuffer>, position_secs: f64) {
        let _ = self.requests.send(Request::UpgradeStream { song, main_source, position_secs });
    }

    pub fn recover(&self) {
        let _ = self.requests.send(Request::Recover);
    }

    pub fn modules(&self) {
        let _ = self.requests.send(Request::Modules);
    }

    pub fn module_add(&self, link: String) {
        let _ = self.requests.send(Request::ModuleAdd(link));
    }

    pub fn module_pick_file(&self) {
        let _ = self.requests.send(Request::ModulePickFile);
    }

    pub fn module_save(&self, module: Module) {
        let _ = self.requests.send(Request::ModuleSave(module));
    }

    pub fn module_remove(&self, id: String) {
        let _ = self.requests.send(Request::ModuleRemove(id));
    }

    pub fn more(&self, seed: &str, continuation: Option<String>) {
        let _ = self.requests.send(Request::More { seed: seed.to_string(), continuation });
    }

    pub fn collection(&self, id: CollectionId) {
        let _ = self.requests.send(Request::Collection(id));
    }

    pub fn next(&self, song_id: &str) {
        let _ = self.requests.send(Request::Next(song_id.to_string()));
    }

    pub fn library(&self) {
        let _ = self.requests.send(Request::Library);
    }

    pub fn set_playlist_cover(&self, playlist_id: String, cover: Option<String>) {
        let _ = self.requests.send(Request::SetPlaylistCover { playlist_id, cover });
    }

    pub fn save_from_device(&self, song: SongItem) {
        let _ = self.requests.send(Request::SaveFromDevice(song));
    }

    pub fn download_song(&self, song: SongItem, high_quality: bool) {
        let _ = self.requests.send(Request::DownloadSong { song, high_quality });
    }

    pub fn download_batch(&self, songs: Vec<SongItem>, high_quality: bool) {
        let _ = self.requests.send(Request::DownloadBatch { songs, high_quality });
    }

    pub fn download_all_library(&self, high_quality: bool) {
        let _ = self.requests.send(Request::DownloadAllLibrary { high_quality });
    }

    pub fn cancel_download(&self, song_id: String) {
        let _ = self.requests.send(Request::CancelDownload(song_id));
    }

    pub fn cancel_all_downloads(&self) {
        let _ = self.requests.send(Request::CancelAllDownloads);
    }

    pub fn remove_offline(&self, song_id: String, delete_file: bool) {
        let _ = self.requests.send(Request::RemoveOffline { song_id, delete_file });
    }

    pub fn promote_offline(&self, song_id: String) {
        let _ = self.requests.send(Request::PromoteOffline(song_id));
    }

    pub fn clear_smart_downloads(&self) {
        let _ = self.requests.send(Request::ClearSmartDownloads);
    }

    pub fn run_smart_downloads_now(&self) {
        let _ = self.requests.send(Request::RunSmartDownloadsNow);
    }

    pub fn set_smart_protected(&self, song_ids: Vec<String>) {
        let _ = self.requests.send(Request::SetSmartProtected(song_ids));
    }

    pub fn verify_offline(&self) {
        let _ = self.requests.send(Request::VerifyOffline);
    }

    pub fn clear_offline(&self, delete_files: bool) {
        let _ = self.requests.send(Request::ClearOffline { delete_files });
    }

    pub fn pick_downloads_dir(&self) {
        let _ = self.requests.send(Request::PickDownloadsDir);
    }

    // a picture for a playlist that doesn't exist yet, cropped once the playlist is made
    pub fn pick_picture(&self) {
        let _ = self.requests.send(Request::PickPicture);
    }

    // asks for the list of speakers, which comes back as an outputs reply
    pub fn outputs(&self) {
        let _ = self.requests.send(Request::Outputs);
    }

    pub fn pick_playlist_cover(&self, playlist_id: String) {
        let _ = self.requests.send(Request::PickPlaylistCover { playlist_id });
    }

    pub fn playlist(&self, edit: PlaylistEdit) {
        let _ = self.requests.send(Request::Playlist(edit));
    }

    pub fn toggle_like(&self, song: SongItem) {
        let _ = self.requests.send(Request::ToggleLike(song));
    }

    // how long a finished song was really heard, for the stats here and on paired devices
    pub fn record_listen(&self, song: SongItem, started_ms: i64, listened_ms: i64) {
        let _ = self.requests.send(Request::RecordListen { song, started_ms, listened_ms });
    }

    pub fn record_play(&self, song: SongItem, at: i64) {
        let _ = self.requests.send(Request::RecordPlay { song, at });
    }

    // the song playing now, so a listen cut short by quitting is still counted at the next start
    pub fn checkpoint_listen(&self, song: SongItem, started_ms: i64, listened_ms: i64) {
        let _ = self.requests.send(Request::CheckpointListen(PendingListen { song, started_at: started_ms, listened_ms }));
    }

    pub fn save_session(&self, session: PlayerSession) {
        let _ = self.requests.send(Request::SaveSession(session));
    }

    pub fn update_settings(&self, settings: AppSettings) {
        let _ = self.requests.send(Request::UpdateSettings(settings));
    }

    pub fn storage_stats(&self) {
        let _ = self.requests.send(Request::StorageStats);
    }

    pub fn diagnose_library(&self) {
        let _ = self.requests.send(Request::DiagnoseLibrary);
    }

    pub fn repair_library(&self) {
        let _ = self.requests.send(Request::RepairLibrary);
    }

    pub fn clear_cache(&self) {
        let _ = self.requests.send(Request::ClearCache);
    }

    pub fn import_user_data(&self) {
        let _ = self.requests.send(Request::ImportUserData);
    }

    pub fn prepare_backup_export(&self) {
        let _ = self.requests.send(Request::PrepareBackupExport);
    }

    pub fn run_backup_export(&self, scope: natki_core::backup::BackupScope) {
        let _ = self.requests.send(Request::RunBackupExport { scope });
    }

    pub fn pick_backup_import(&self) {
        let _ = self.requests.send(Request::PickBackupImport);
    }

    pub fn preview_backup_path(&self, path: String) {
        let _ = self.requests.send(Request::PreviewBackupPath(path));
    }

    pub fn run_backup_import(
        &self,
        path: String,
        scope: natki_core::backup::BackupScope,
        mode: natki_core::backup::BackupMode,
    ) {
        let _ = self.requests.send(Request::RunBackupImport { path, scope, mode });
    }

    pub fn pick_music_folder(&self) {
        let _ = self.requests.send(Request::PickMusicFolder);
    }

    pub fn pick_local_files(&self) {
        let _ = self.requests.send(Request::PickLocalFiles);
    }

    pub fn scan_os_local(&self) {
        let _ = self.requests.send(Request::ScanOsLocal);
    }

    pub fn local_tracks(&self) {
        let _ = self.requests.send(Request::LocalTracks);
    }

    pub fn reorder_local(&self, track_id: String, onto_id: String) {
        let _ = self.requests.send(Request::ReorderLocal { track_id, onto_id });
    }

    pub fn remote_list(&self) {
        let _ = self.requests.send(Request::RemoteList);
    }

    pub fn remote_save(
        &self,
        account: natki_core::sources::RemoteAccount,
        secret: Option<natki_core::sources::RemoteSecretInput>,
    ) {
        let _ = self.requests.send(Request::RemoteSave { account, secret });
    }

    pub fn remote_delete(&self, account_id: String) {
        let _ = self.requests.send(Request::RemoteDelete(account_id));
    }

    pub fn remote_test(
        &self,
        account: natki_core::sources::RemoteAccount,
        secret: natki_core::sources::RemoteSecretInput,
    ) {
        let _ = self.requests.send(Request::RemoteTest { account, secret });
    }

    pub fn remote_browse(&self, account_id: String, query: String) {
        let _ = self.requests.send(Request::RemoteBrowse { account_id, query });
    }

    pub fn remote_plex_pin_start(&self, account_id: Option<String>) {
        let _ = self.requests.send(Request::RemotePlexPinStart { account_id });
    }

    pub fn remote_plex_pin_cancel(&self) {
        let _ = self.requests.send(Request::RemotePlexPinCancel);
    }

    pub fn remote_discover_dlna(&self) {
        let _ = self.requests.send(Request::RemoteDiscoverDlna);
    }

    pub fn remove_local_folder(&self, folder: String) {
        let _ = self.requests.send(Request::RemoveLocalFolder(folder));
    }

    pub fn remove_local_file(&self, file: String) {
        let _ = self.requests.send(Request::RemoveLocalFile(file));
    }

    pub fn rescan_local(&self) {
        let _ = self.requests.send(Request::RescanLocal);
    }

    pub fn link_state(&self) {
        let _ = self.requests.send(Request::LinkState);
    }

    pub fn link_open_pairing(&self) {
        let _ = self.requests.send(Request::LinkOpenPairing);
    }

    pub fn link_close_pairing(&self) {
        let _ = self.requests.send(Request::LinkClosePairing);
    }

    pub fn link_pair(&self, peer_id: Option<String>, address: Option<String>, code: String) {
        let _ = self.requests.send(Request::LinkPair { peer_id, address, code });
    }

    pub fn link_update_device(&self, id: String, patch: Value) {
        let _ = self.requests.send(Request::LinkUpdateDevice { id, patch });
    }

    pub fn link_unlink(&self, id: String) {
        let _ = self.requests.send(Request::LinkUnlink(id));
    }

    pub fn link_sync(&self, id: String) {
        let _ = self.requests.send(Request::LinkSync(id));
    }

    pub fn link_sync_profile(&self, id: String) {
        let _ = self.requests.send(Request::LinkSyncProfile(id));
    }

    pub fn link_remote_start(&self, id: String) {
        let _ = self.requests.send(Request::LinkRemoteStart(id));
    }

    pub fn link_remote_stop(&self) {
        let _ = self.requests.send(Request::LinkRemoteStop);
    }

    pub fn link_remote_watch(&self, open: bool) {
        let _ = self.requests.send(Request::LinkRemoteWatch(open));
    }

    pub fn link_remote_command(&self, action: &str, position: Option<f64>) {
        let _ = self.requests.send(Request::LinkRemoteCommand { action: action.to_string(), position, value: None });
    }

    // a button that says where it wants the phone to end up, like shuffle on or repeat off
    pub fn link_remote_set(&self, action: &str, value: Value) {
        let _ = self.requests.send(Request::LinkRemoteCommand { action: action.to_string(), position: None, value: Some(value) });
    }

    pub fn link_remote_queue(&self, action: &str, index: i64) {
        let _ = self.requests.send(Request::LinkRemoteQueue { action: action.to_string(), index });
    }

    pub fn link_remote_play(&self, songs: Vec<SongItem>, index: usize, position: f64, mode: &str, title: Option<String>) {
        let _ = self.requests.send(Request::LinkRemotePlay { songs, index, position, mode: mode.to_string(), title });
    }

    // what plays here goes over to a paired device, which this computer then steers
    pub fn link_hand_over(&self, id: String, songs: Vec<SongItem>, index: usize, position: f64) {
        let _ = self.requests.send(Request::LinkHandOver { id, songs, index, position });
    }

    pub fn link_update_player(&self, mirror: PlayerMirror) {
        let _ = self.requests.send(Request::LinkUpdatePlayer(mirror));
    }

    pub fn now_playing(&self, accounts: Accounts, listen: Listen) {
        let _ = self.requests.send(Request::NowPlaying(accounts, listen));
    }

    pub fn scrobble(&self, accounts: Accounts, listen: Listen) {
        let _ = self.requests.send(Request::Scrobble(accounts, listen));
    }

    pub fn lastfm_connect(&self, key: String, secret: String) {
        let _ = self.requests.send(Request::LastfmConnect { key, secret });
    }

    // none searches everything at once, a filter asks for one kind
    pub fn search(&self, query: &str, filter: Option<&str>, hide_explicit: bool) {
        let _ = self.requests.send(Request::Search { query: query.to_string(), filter: filter.map(str::to_string), hide_explicit });
    }

    pub fn search_more(&self, query: &str, filter: &str, token: &str, hide_explicit: bool) {
        let _ = self.requests.send(Request::SearchMore {
            query: query.to_string(),
            filter: filter.to_string(),
            token: token.to_string(),
            hide_explicit,
        });
    }

    pub fn search_suggestions(&self, query: &str, hide_explicit: bool) {
        let _ = self.requests.send(Request::SearchSuggestions { query: query.to_string(), hide_explicit });
    }

    pub fn moods(&self) {
        let _ = self.requests.send(Request::Moods);
    }

    pub fn category(&self, browse_id: &str, params: Option<&str>) {
        let _ = self.requests.send(Request::Category { browse_id: browse_id.to_string(), params: params.map(str::to_string) });
    }

    pub fn mood_covers(&self, browse_id: &str, params: Option<&str>) {
        let _ = self.requests.send(Request::MoodCovers {
            browse_id: browse_id.to_string(),
            params: params.map(str::to_string),
        });
    }

    pub fn artist(&self, id: &str) {
        let _ = self.requests.send(Request::Artist(id.to_string()));
    }

    pub fn artist_editorial(&self, id: &str, name: &str) {
        let _ = self.requests.send(Request::ArtistEditorial { id: id.to_string(), name: name.to_string() });
    }

    pub fn artist_clip(&self, id: &str, url: &str, high_quality: bool) {
        let _ = self.requests.send(Request::ArtistClip { id: id.to_string(), url: url.to_string(), high_quality });
    }

    pub fn song_about(&self, song: SongItem) {
        let _ = self.requests.send(Request::SongAbout(song));
    }

    pub fn video_stream(&self, song: SongItem, picked: Option<String>, high_quality: bool) {
        let _ = self.requests.send(Request::VideoStream { song, picked, high_quality });
    }

    pub fn save_recap_png(&self, width: u32, height: u32, pixels: Vec<u8>, filename: String) {
        let _ = self.requests.send(Request::SaveRecapPng { width, height, pixels, filename });
    }

    pub fn profile(&self, edit: ProfileEdit) {
        let _ = self.requests.send(Request::Profile(edit));
    }

    pub fn check_update(&self, previews: bool, manual: bool) {
        let _ = self.requests.send(Request::CheckUpdate { previews, manual });
    }

    pub fn download_update(&self, release: Release) {
        let _ = self.requests.send(Request::DownloadUpdate(release));
    }

    pub fn listenbrainz_check(&self, token: String) {
        let _ = self.requests.send(Request::ListenbrainzCheck(token));
    }

    // discord's status lives on its own thread, these only pass a wish along
    pub fn presence(&self, activity: Option<Activity>) {
        self.discord.set(activity);
    }

    pub fn discord_client(&self, id: String) {
        self.discord.set_client_id(id);
    }

    pub fn discord_set_enabled(&self, enabled: bool) {
        self.discord.set_enabled(enabled);
    }

    pub fn discord_reconnect(&self) {
        self.discord.reconnect();
    }

    pub fn discord_last_error(&self) -> Option<String> {
        self.discord.last_error()
    }

    pub fn discord_status(&self) -> DiscordStatus {
        self.discord.status()
    }

    // everything that's landed since the last frame
    pub fn replies(&self) -> mpsc::TryIter<'_, Reply> {
        self.replies.try_iter()
    }

    pub fn library_replies(&self) -> mpsc::TryIter<'_, LibraryReply> {
        self.library_replies.try_iter()
    }

    pub fn link_replies(&self) -> mpsc::TryIter<'_, LinkReply> {
        self.link_replies.try_iter()
    }

    pub fn mcp_commands(&self) -> mpsc::TryIter<'_, crate::mcp::McpCommand> {
        self.mcp_commands.try_iter()
    }

    pub fn mcp_restart(&self) {
        let _ = self.requests.send(Request::McpRestart);
    }

    pub fn spotify_save_config(&self, config: SpotifyConfig) {
        let _ = self.requests.send(Request::SpotifySaveConfig(config));
    }

    pub fn spotify_connect(&self) {
        let _ = self.requests.send(Request::SpotifyConnect);
    }

    pub fn spotify_disconnect(&self) {
        let _ = self.requests.send(Request::SpotifyDisconnect);
    }

    pub fn spotify_sync(&self, full: bool) {
        let _ = self.requests.send(Request::SpotifySync { full });
    }

    pub fn spotify_cancel(&self) {
        let _ = self.requests.send(Request::SpotifyCancel);
    }

    pub fn spotify_import_file(&self) {
        let _ = self.requests.send(Request::SpotifyImportFile);
    }

    pub fn spotify_import_link(&self, url: String) {
        let _ = self.requests.send(Request::SpotifyImportLink(url));
    }

    pub fn spotify_undo(&self) {
        let _ = self.requests.send(Request::SpotifyUndo);
    }

    pub fn spotify_clear_unmatched(&self) {
        let _ = self.requests.send(Request::SpotifyClearUnmatched);
    }

    pub fn spotify_candidates(&self, track: UnmatchedTrack) {
        let _ = self.requests.send(Request::SpotifyCandidates(track));
    }

    pub fn spotify_pin_match(&self, track: UnmatchedTrack, song: SongItem) {
        let _ = self.requests.send(Request::SpotifyPinMatch { track, song });
    }

    pub fn spotify_fetch_remote_playlists(&self) {
        let _ = self.requests.send(Request::SpotifyFetchRemotePlaylists);
    }

    pub fn spotify_fetch_remote_tracks(&self, collection_id: String) {
        let _ = self.requests.send(Request::SpotifyFetchRemoteTracks { collection_id });
    }

    pub fn spotify_import_artists(&self) {
        let _ = self.requests.send(Request::SpotifyImportArtists);
    }

    pub fn apple_music_save_config(&self, config: AppleMusicConfig) {
        let _ = self.requests.send(Request::AppleMusicSaveConfig(config));
    }

    pub fn apple_music_connect(&self) {
        let _ = self.requests.send(Request::AppleMusicConnect);
    }

    pub fn apple_music_connect_token(&self, token: String) {
        let _ = self.requests.send(Request::AppleMusicConnectToken(token));
    }

    pub fn apple_music_disconnect(&self) {
        let _ = self.requests.send(Request::AppleMusicDisconnect);
    }

    pub fn apple_music_sync(&self, full: bool) {
        let _ = self.requests.send(Request::AppleMusicSync { full });
    }

    pub fn apple_music_cancel(&self) {
        let _ = self.requests.send(Request::AppleMusicCancel);
    }

    pub fn apple_music_import_file(&self) {
        let _ = self.requests.send(Request::AppleMusicImportFile);
    }

    pub fn apple_music_import_link(&self, url: String) {
        let _ = self.requests.send(Request::AppleMusicImportLink(url));
    }

    pub fn apple_music_undo(&self) {
        let _ = self.requests.send(Request::AppleMusicUndo);
    }

    pub fn apple_music_clear_unmatched(&self) {
        let _ = self.requests.send(Request::AppleMusicClearUnmatched);
    }

    pub fn apple_music_candidates(&self, track: UnmatchedTrack) {
        let _ = self.requests.send(Request::AppleMusicCandidates(track));
    }

    pub fn apple_music_pin_match(&self, track: UnmatchedTrack, song: SongItem) {
        let _ = self.requests.send(Request::AppleMusicPinMatch { track, song });
    }

    pub fn apple_music_fetch_remote_playlists(&self) {
        let _ = self.requests.send(Request::AppleMusicFetchRemotePlaylists);
    }

    pub fn apple_music_fetch_remote_tracks(&self, collection_id: String) {
        let _ = self.requests.send(Request::AppleMusicFetchRemoteTracks { collection_id });
    }

    pub fn ytmusic_save_config(&self, config: YouTubeMusicConfig) {
        let _ = self.requests.send(Request::YtMusicSaveConfig(config));
    }

    pub fn ytmusic_connect(&self) {
        let _ = self.requests.send(Request::YtMusicConnect);
    }

    pub fn ytmusic_connect_cookie(&self, cookie: String) {
        let _ = self.requests.send(Request::YtMusicConnectCookie(cookie));
    }

    pub fn ytmusic_disconnect(&self) {
        let _ = self.requests.send(Request::YtMusicDisconnect);
    }

    pub fn ytmusic_sync(&self, full: bool) {
        let _ = self.requests.send(Request::YtMusicSync { full });
    }

    pub fn ytmusic_cancel(&self) {
        let _ = self.requests.send(Request::YtMusicCancel);
    }

    pub fn ytmusic_import_link(&self, url: String) {
        let _ = self.requests.send(Request::YtMusicImportLink(url));
    }

    pub fn ytmusic_undo(&self) {
        let _ = self.requests.send(Request::YtMusicUndo);
    }

    pub fn ytmusic_fetch_remote_playlists(&self) {
        let _ = self.requests.send(Request::YtMusicFetchRemotePlaylists);
    }

    pub fn ytmusic_fetch_remote_tracks(&self, collection_id: String) {
        let _ = self.requests.send(Request::YtMusicFetchRemoteTracks { collection_id });
    }

    pub fn ytmusic_import_artists(&self) {
        let _ = self.requests.send(Request::YtMusicImportArtists);
    }

    pub fn check_artist_releases(&self) {
        let _ = self.requests.send(Request::CheckArtistReleases);
    }

    pub fn reset_youtube_session(&self) {
        let _ = self.requests.send(Request::ResetYouTubeSession);
    }

    pub fn test_proxy(&self, config: ProxyConfig) {
        let _ = self.requests.send(Request::TestProxy(config));
    }

    pub fn test_potoken(&self, url: String) {
        let _ = self.requests.send(Request::TestPoToken(url));
    }
}
