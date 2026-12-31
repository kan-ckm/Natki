// takes in what the backend answers

use super::*;

impl Shell {
    // takes in whatever the backend finished since the last frame, capping gpu texture uploads per frame when max_uploads is above 0
    pub fn pump(&mut self, gpu: &Gpu, renderer: &mut Renderer) {
        self.pump_budget(gpu, renderer, 6);
    }

    pub fn pump_all(&mut self, gpu: &Gpu, renderer: &mut Renderer) {
        self.pump_budget(gpu, renderer, usize::MAX);
    }

    pub(super) fn pump_budget(&mut self, gpu: &Gpu, renderer: &mut Renderer, max_uploads: usize) {
        for id in self.retired_images.drain(..) {
            renderer.remove_image(id);
        }
        self.onboarding.sync_resources(gpu, renderer);
        self.profiles.sync_resources(gpu, renderer, &self.settings);
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        self.poll_mpris();
        #[cfg(any(target_os = "linux", windows))]
        self.poll_tray();
        #[cfg(target_os = "windows")]
        self.poll_smtc();
        // compile the full player's warp and lyrics bloom shaders only once they're actually needed
        if self.warp.is_none() && (self.full_open || self.full_progress.is_some()) {
            if let Ok(shader) = renderer.shader(gpu, include_str!("../shaders/warp.agsl")) {
                self.warp = Some(shader);
            }
        }
        if self.lyrics_bloom.is_none()
            && (self.full_open || self.full_progress.is_some() || self.pane == Some(PaneTab::Lyrics) || (self.mini_open && self.mini_lyrics_open))
        {
            if let Ok(shader) = renderer.shader(gpu, include_str!("../shaders/lyrics_bloom.agsl")) {
                self.lyrics_bloom = Some(shader);
            }
        }
        let mut replies: Vec<Reply> = std::mem::take(&mut self.deferred);
        replies.extend(self.backend.replies());
        for reply in replies {
            match reply {
                Reply::Canvas { song_id, clip } => {
                    if self.current.as_ref().is_some_and(|s| s.id == song_id) && settings_prefs::animated_covers_enabled(&self.settings) {
                        if let Some(old) = self.canvas.take() {
                            old.dispose(renderer);
                            self.canvas_image = None;
                            self.canvas_bg = None;
                        }
                        if let Some(path) = clip {
                            let hq = settings_prefs::canvas_high_quality(&self.settings);
                            self.canvas = Some(crate::canvas::CanvasPlayer::start(song_id, path, hq, self.wake.clone()));
                        }
                    }
                }
                Reply::CollectionCanvas { key, clip } => {
                    let matches_route = self.route.as_ref().is_some_and(|p| format!("{:?}", p.opened.id) == key);
                    if matches_route && settings_prefs::animated_covers_enabled(&self.settings) {
                        if let Some(old) = self.col_canvas.take() {
                            old.dispose(renderer);
                            self.col_canvas_image = None;
                        }
                        if let Some(path) = clip {
                            let hq = settings_prefs::canvas_high_quality(&self.settings);
                            self.col_canvas = Some(crate::canvas::CanvasPlayer::start(key, path, hq, self.wake.clone()));
                        }
                    }
                }
                Reply::ArtistClip { id, clip } => {
                    if self.artist.as_ref().is_some_and(|a| a.id == id) && settings_prefs::animated_covers_enabled(&self.settings) {
                        if let Some(old) = self.artist_canvas.take() {
                            old.dispose(renderer);
                        }
                        self.artist_canvas_image = None;
                        if let Some(path) = clip {
                            let (bw, bh) = if settings_prefs::canvas_high_quality(&self.settings) { crate::canvas::BANNER_HQ } else { crate::canvas::BANNER_LQ };
                            self.artist_canvas = Some(crate::canvas::CanvasPlayer::start_sized(id, path, bw, bh, self.wake.clone()));
                        }
                    }
                }
                Reply::VideoStream { song_id, stream } => {
                    if self.current.as_ref().is_some_and(|s| s.id == song_id) && settings_prefs::yt_video_enabled(&self.settings) {
                        if let Some(old) = self.yt_video.take() {
                            old.dispose(renderer);
                            self.yt_video_image = None;
                        }
                        self.yt_ambient.reset();
                        if let Some(info) = stream {
                            let hq = settings_prefs::canvas_high_quality(&self.settings);
                            self.yt_video = Some(crate::video::YoutubeVideoPlayer::start(
                                song_id,
                                info,
                                hq,
                                self.position(),
                                !self.playing(),
                                self.wake.clone(),
                            ));
                        }
                    }
                }
                other => self.take_reply(other),
            }
        }
        // the artist's banner moves only while their page and hero are on screen
        let artist_showing = !self.main_hidden
            && settings_prefs::animated_covers_enabled(&self.settings)
            && self.artist.as_ref().is_some_and(|a| self.artist_canvas.as_ref().is_some_and(|c| c.song_id() == a.id));
        if !artist_showing {
            if let Some(old) = self.artist_canvas.take() {
                old.dispose(renderer);
                self.artist_canvas_image = None;
            }
        } else if let Some(c) = self.artist_canvas.as_mut() {
            let visible = !self.hidden && !self.restricted && !self.full_open && self.route.is_none() && self.artist_banner_visible;
            c.set_visible(visible);
            if visible {
                self.artist_canvas_image = c.upload(gpu, renderer);
            }
        }
        let mut uploaded = 0;
        while uploaded < max_uploads {
            let Some((key, pixels)) = self.pending_images.pop_front() else { break };
            self.images.accept(gpu, renderer, key, pixels);
            uploaded += 1;
        }
        // manage synced youtube music video playback and edge color adaptation when enabled in the player menu
        self.want_video_for_open_player();
        let player_up = self.player_showing();
        let yt_pos = self.position();
        let yt_paused = !self.playing();
        let want_yt = !self.main_hidden
            && settings_prefs::yt_video_enabled(&self.settings)
            && self.current.as_ref().is_some_and(|s| self.yt_video.as_ref().is_some_and(|v| v.song_id() == s.id));
        if !want_yt {
            if let Some(old) = self.yt_video.take() {
                old.dispose(renderer);
                self.yt_video_image = None;
                self.yt_ambient.reset();
            }
        } else if let Some(yt) = self.yt_video.as_mut() {
            let showing = player_up && !self.hidden && !self.restricted;
            yt.sync_clock(yt_pos, yt_paused);
            yt.set_visible(showing);
            if showing {
                self.yt_video_image = yt.upload(gpu, renderer);
                if let Some(edges) = yt.take_edges() {
                    self.yt_ambient.follow(edges, self.clock_at);
                }
            }
        }
        // stop animated cover if disabled or song changed, otherwise upload its newest decoded frame in place
        let want_canvas = !self.main_hidden
            && settings_prefs::animated_covers_enabled(&self.settings)
            && self.current.as_ref().is_some_and(|s| self.canvas.as_ref().is_some_and(|c| c.song_id() == s.id));
        if !want_canvas {
            if let Some(old) = self.canvas.take() {
                old.dispose(renderer);
                self.canvas_image = None;
                self.canvas_bg = None;
            }
        } else if let Some(canvas) = self.canvas.as_mut() {
            // rest the animated cover while a youtube video is actively drawing frames over it
            let showing = (self.full_open || self.full_progress.is_some()) && !self.hidden && !self.restricted && self.yt_video_image.is_none();
            let behind = settings_prefs::canvas_background_enabled(&self.settings);
            canvas.set_visible(showing);
            canvas.set_background(showing && behind);
            if showing {
                self.canvas_image = canvas.upload(gpu, renderer);
                self.canvas_bg = if behind { canvas.upload_bg(gpu, renderer) } else { None };
            }
        }
        // manage the album/playlist page's animated canvas lifecycle (auto-stops when leaving the page)
        let want_col_canvas = !self.main_hidden
            && settings_prefs::animated_covers_enabled(&self.settings)
            && !self.full_open
            && self.route.as_ref().is_some_and(|r| self.col_canvas.as_ref().is_some_and(|c| c.song_id() == format!("{:?}", r.opened.id)));
        if !want_col_canvas {
            if let Some(old) = self.col_canvas.take() {
                old.dispose(renderer);
                self.col_canvas_image = None;
            }
        } else if let Some(c) = self.col_canvas.as_mut() {
            let visible = !self.hidden && !self.restricted;
            c.set_visible(visible);
            if visible {
                self.col_canvas_image = c.upload(gpu, renderer);
            }
        }
        self.take_side_replies();
        self.pump_mcp();
    }

    // one answer from the backend that doesn't need the gpu, the ones that do wait for the next drawn frame
    pub(super) fn take_reply(&mut self, reply: Reply) {
        match reply {
            Reply::Home(Ok(page)) => {
                self.home.set_feed(Feed::Ready(page));
                // asked for once the feed is in, so the settings are known by then
                self.backend.recommend(self.settings.hide_explicit);
            }
            Reply::Recommended(kind, rows) => self.home.set_recommended(kind, rows),
            Reply::ArtistVideos { live, music } => self.home.set_artist_videos(live, music),
            Reply::Home(Err(e)) => {
                eprintln!("home feed failed: {e}");
                self.home.set_feed(Feed::Failed);
            }
            Reply::Image { key, pixels } => {
                // drop decoded bitmaps that land while hidden and clear their Loading slot so covers re-fetch cleanly
                if self.hidden {
                    self.images.cancel_loading(&key);
                } else {
                    const MAX_PENDING_IMAGES: usize = 256;
                    while self.pending_images.len() >= MAX_PENDING_IMAGES {
                        if let Some((evicted_key, _)) = self.pending_images.pop_front() {
                            self.images.cancel_loading(&evicted_key);
                        }
                    }
                    self.pending_images.push_back((key, pixels));
                }
            }
            Reply::Lyrics { song_id, lyrics, picked } => {
                self.lyrics_url_busy = false;
                if self.current.as_ref().is_some_and(|s| s.id == song_id) {
                    self.lyrics = lyrics.map_or(LyricsState::Missing, LyricsState::Found);
                    self.lyrics_source = picked;
                    // auto-sync lyrics offset once per Music Video when offset is still 0
                    if settings_prefs::sync_lyrics_to_video(&self.settings) && self.song_lyrics_offset_ms() == 0 {
                        let is_mv = self.current.as_ref().is_some_and(|s| {
                            s.music_video_type.as_deref().is_some_and(|t| {
                                matches!(t, "MUSIC_VIDEO_TYPE_OMV" | "MUSIC_VIDEO_TYPE_UGC" | "MUSIC_VIDEO_TYPE_OFFICIAL_SOURCE_MUSIC")
                            })
                        }) || self.song_edits.get(&song_id).and_then(|e| e.video_id.as_ref()).is_some();
                        if is_mv {
                            if let LyricsState::Found(ref l) = self.lyrics {
                                if l.is_synced && self.mv_synced_songs.insert(song_id.clone()) {
                                    if let Some(src) = self.player.current_source() {
                                        self.lyrics_auto_sync = Some((song_id.clone(), lyrics_menu::AutoSyncState::Running));
                                        self.backend.auto_sync_lyrics(song_id, src, l.lines.clone(), false);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            Reply::LyricsSynced => {
                if self.lyrics_source.is_none() {
                    if let Some(song) = self.current.clone() {
                        self.backend.lyrics(song, crate::backend::LyricsPick::Usual);
                    }
                }
            }
            Reply::LyricsScan { song_id, found, module_found, recovered } => {
                self.lyrics_scanning = false;
                let same_song = self.current.as_ref().is_some_and(|s| s.id == song_id);
                self.lyrics_found = Some((song_id, found, module_found));
                // If Automatic previously came up empty (e.g. transient network hiccup), display what the scan just found.
                if same_song && self.lyrics_source.is_none() && matches!(self.lyrics, LyricsState::Missing) {
                    if let Some(lyrics) = recovered {
                        self.lyrics = LyricsState::Found(lyrics);
                    }
                }
            }
            Reply::EqImported(res) | Reply::AutoEqPreset(res) => match res {
                Ok(eq) => settings_audiolab::apply_parametric_eq(self, eq),
                Err(msg) => self.toast(msg),
            },
            Reply::AutoEqIndex(res) => {
                self.settings_ui.autoeq_loading = false;
                match res {
                    Ok(models) => self.settings_ui.autoeq_models = Some(models),
                    Err(msg) => self.toast(msg),
                }
            }
            Reply::AudioAnalyzed { song_id, result } => {
                let state = match result {
                    Ok(report) => song_details::AnalysisState::Done(report),
                    Err(msg) => song_details::AnalysisState::Error(msg),
                };
                self.audio_analysis = Some((song_id, state));
            }
            Reply::LyricsAutoSynced { song_id, manual, result } => match result {
                Ok(res) => {
                    if !manual && (!res.sure || res.offset_ms.abs() < 120) {
                        if self.lyrics_auto_sync.as_ref().is_some_and(|(sid, _)| sid == &song_id) {
                            self.lyrics_auto_sync = None;
                        }
                    } else {
                        let off = res.offset_ms;
                        let prev = self.lyrics_offsets.get(&song_id).copied().unwrap_or(0);
                        self.prev_lyrics_offset = Some((song_id.clone(), prev));
                        self.lyrics_auto_sync = Some((song_id.clone(), lyrics_menu::AutoSyncState::Done(res.clone())));
                        self.lyrics_offsets.insert(song_id.clone(), off);
                        self.backend.set_lyrics_offset(song_id, off);
                        let drift_note = match res.drift_ms {
                            Some(d) => format!(" · drift {:+.0}ms", d),
                            None => String::new(),
                        };
                        let tag = if res.sure { "Auto-synced:" } else { "Estimated offset:" };
                        self.toast(format!("{tag} {:+.2}s ({}% confidence{drift_note})", off as f32 / 1000.0, (res.confidence * 100.0).round() as i32));
                    }
                }
                Err(msg) => {
                    if manual {
                        self.lyrics_auto_sync = Some((song_id, lyrics_menu::AutoSyncState::Error));
                        self.toast(msg);
                    } else if self.lyrics_auto_sync.as_ref().is_some_and(|(sid, _)| sid == &song_id) {
                        self.lyrics_auto_sync = None;
                    }
                }
            },
            Reply::PickedCoverImage { song_id, path } => {
                if self.song_edit_ui.song_id.as_deref() == Some(song_id.as_str()) {
                    self.song_edit_ui.cover = path.to_string_lossy().into_owned();
                }
            }
            Reply::Stream { song_id, result } => self.accept_stream(song_id, result),
            Reply::StreamUpgraded { song_id, playable, lag_ms, level_db } => {
                if self.current.as_ref().is_some_and(|s| s.id == song_id) {
                    let base = crate::audio::track_gain(
                        self.settings.normalize_volume,
                        playable.loudness_db,
                        playable.replay_gain,
                        settings_prefs::replay_gain_mode(&self.settings),
                    );
                    let gain = base * 10f32.powf((-level_db).clamp(-6.0, 6.0) / 20.0);
                    let duration = playable
                        .duration
                        .or_else(|| self.current.as_ref().and_then(|s| s.duration).map(|d| d as f64))
                        .unwrap_or(0.0);
                    let codec = playable.meta.codec.clone();
                    self.player.hot_swap(playable.buffer, gain, lag_ms as f64 / 1000.0, duration);
                    self.stream_meta = Some(playable.meta);
                    let msg = if lag_ms != 0 {
                        format!("Upgraded to {codec} ({lag_ms:+}ms aligned).")
                    } else {
                        format!("Upgraded to {codec}.")
                    };
                    self.toast(msg);
                } else {
                    playable.buffer.abandon();
                }
            }
            Reply::Next { song_id, result } => self.accept_next(song_id, result),
            Reply::More { seed, result } => self.accept_more(seed, result),
            Reply::Collection { id, result } => {
                sheet::collection_arrived(self, &id, result.as_ref().ok().map(|c| c.songs.clone()));
                if let Some(page) = self.route.as_mut().filter(|p| p.opened.id == id) {
                    if let Ok(col_data) = &result {
                        if settings_prefs::animated_covers_enabled(&self.settings) {
                            let key = format!("{:?}", id);
                            let is_album = matches!(id, CollectionId::Album(_));
                            let first = col_data.songs.first().cloned();
                            let hq = settings_prefs::canvas_high_quality(&self.settings);
                            self.backend.collection_canvas(key, col_data.title.clone(), col_data.subtitle.clone(), is_album, first, hq);
                        }
                    }
                    page.loaded = Some(result);
                }
            }
            Reply::Settings(s) => {
                let was_yt = settings_prefs::yt_video_enabled(&self.settings);
                let was_canvas = settings_prefs::animated_covers_enabled(&self.settings);
                let was_hq = settings_prefs::canvas_high_quality(&self.settings);
                self.settings = s.clone();
                self.settings_ui.devices.device_name_synced = false;
                self.onboarding.sync_profile_from_settings(&s);
                self.apply_settings();
                self.refresh_greeting();
                self.settings_loaded = true;
                self.maybe_auto_launch_onboarding();
                self.maybe_auto_launch_tour();
                // if a controlling phone toggled video or cover quality remotely, start or refresh the stream right away
                let now_yt = settings_prefs::yt_video_enabled(&self.settings);
                let now_canvas = settings_prefs::animated_covers_enabled(&self.settings);
                let now_hq = settings_prefs::canvas_high_quality(&self.settings);
                if let Some(song) = self.current.clone() {
                    if now_yt && (!was_yt || now_hq != was_hq) {
                        self.maybe_request_yt_video(now_hq != was_hq || !was_yt);
                    }
                    if now_canvas && (!was_canvas || now_hq != was_hq) {
                        self.backend.canvas(song, now_hq);
                    }
                }
                #[cfg(target_os = "linux")]
                self.sync_top_bar_pref_once();
                self.maybe_check_update();
            }
            Reply::Storage(stats) => self.storage = stats,
            Reply::LibraryDoctor(report) => {
                self.settings_ui.doctor_busy = false;
                self.settings_ui.doctor_report = Some(report);
            }
            Reply::LibraryDoctorFixed(report) => {
                self.settings_ui.doctor_busy = false;
                let fixed = report.total_issues();
                self.settings_ui.doctor_report = Some(natki_core::library::LibraryDoctorReport::default());
                if fixed > 0 {
                    self.toast(format!("Cleaned {fixed} library issues."));
                } else {
                    self.toast("Library is already clean.".into());
                }
            }
            Reply::BackupExportReady(summary) => self.backup_ui.open_export(summary),
            Reply::BackupImportReady(res) => match res {
                Ok(preview) => self.backup_ui.open_import(preview),
                Err(err) => self.toast(err),
            },
            Reply::BackupFinished { is_import, result } => {
                self.backup_ui.set_busy(false);
                match result {
                    Ok(msg) => {
                        if !msg.is_empty() {
                            self.backup_ui.close();
                            self.toast(msg);
                            if is_import {
                                self.apply_settings();
                            }
                        }
                    }
                    Err(err) => self.toast(err),
                }
            }
            Reply::AutoBackups(list) => self.backup_ui.auto_backups = list,
            Reply::Session(session) => self.restore_session(session),
            Reply::LocalTracks { tracks, scanning } => {
                self.home.set_local_tracks(&tracks);
                self.local.accept(tracks, scanning);
            }
            Reply::Remote(rem) => match rem {
                crate::backend::RemoteReply::List(list) => {
                    self.settings_ui.media_servers.loaded = true;
                    self.settings_ui.media_servers.accounts = list.clone();
                    self.library.set_remote_accounts(list);
                }
                crate::backend::RemoteReply::Saved(res) => {
                    self.settings_ui.media_servers.saving = false;
                    match res {
                        Ok(_) => {
                            self.settings_ui.media_servers.close_form();
                            self.toast("Server saved.".into());
                        }
                        Err(err) => self.toast(err),
                    }
                }
                crate::backend::RemoteReply::Removed(res) => match res {
                    Ok(_) => {
                        self.settings_ui.media_servers.close_form();
                        self.toast("Server removed.".into());
                    }
                    Err(err) => self.toast(err),
                },
                crate::backend::RemoteReply::Tested(res) => {
                    self.settings_ui.media_servers.testing = false;
                    self.settings_ui.media_servers.test_result = Some(res);
                }
                crate::backend::RemoteReply::Browsed { account_id, query, result } => {
                    self.library.accept_remote_browse(account_id, query, result);
                }
                crate::backend::RemoteReply::PlexPinStarted(res) => match res {
                    Ok(pin) => {
                        self.settings_ui.media_servers.plex_pin = Some(pin);
                        self.settings_ui.media_servers.plex_signing_in = true;
                        self.settings_ui.media_servers.plex_error = None;
                        self.toast("Browser opened for Plex sign-in.".into());
                    }
                    Err(err) => {
                        self.settings_ui.media_servers.plex_signing_in = false;
                        self.settings_ui.media_servers.plex_pin = None;
                        self.settings_ui.media_servers.plex_error = Some(err.clone());
                        self.toast(err);
                    }
                },
                crate::backend::RemoteReply::PlexPinAuthorized(res) => {
                    self.settings_ui.media_servers.plex_signing_in = false;
                    self.settings_ui.media_servers.plex_pin = None;
                    match res {
                        Ok(poll) => {
                            if let Some(tok) = poll.token {
                                self.settings_ui.media_servers.access_token = tok;
                                self.settings_ui.media_servers.auth_mode = settings_sources::AuthMode::ApiKey;
                            }
                            self.settings_ui.media_servers.plex_servers = poll.servers.clone();
                            if self.settings_ui.media_servers.base_url.trim().is_empty() {
                                if let Some(first) = poll.servers.first() {
                                    self.settings_ui.media_servers.base_url = first.base_url.clone();
                                    if self.settings_ui.media_servers.name.trim().is_empty() {
                                        self.settings_ui.media_servers.name = first.name.clone();
                                    }
                                }
                            }
                            self.toast("Plex account connected.".into());
                        }
                        Err(err) => {
                            self.settings_ui.media_servers.plex_error = Some(err.clone());
                            self.toast(err);
                        }
                    }
                }
                crate::backend::RemoteReply::DlnaDiscovered(found) => {
                    self.settings_ui.media_servers.dlna_scanning = false;
                    self.settings_ui.media_servers.dlna_scanned = true;
                    self.settings_ui.media_servers.dlna_found = found;
                }
            },
            Reply::Offline(news) => match news {
                crate::backend::OfflineNews::Snapshot(snap) => {
                    use natki_core::offline::{DownloadOrigin, OfflineStatus};
                    self.offline_dir = snap.downloads_dir;
                    self.offline_ids = snap.entries.iter().filter(|e| e.status == OfflineStatus::Ready).map(|e| e.song.id.clone()).collect();
                    self.smart_offline_ids = snap
                        .entries
                        .iter()
                        .filter(|e| e.status == OfflineStatus::Ready && e.origin == DownloadOrigin::Smart)
                        .map(|e| e.song.id.clone())
                        .collect();
                    self.offline_broken = snap.entries.iter().filter(|e| e.status == OfflineStatus::Broken).map(|e| e.song.id.clone()).collect();
                    for id in &self.offline_ids {
                        self.offline_active.remove(id);
                    }
                    let songs: Vec<SongItem> = snap.entries.into_iter().filter(|e| e.status == OfflineStatus::Ready).map(|e| e.song).collect();
                    self.home.set_offline_songs(songs.clone(), self.smart_offline_ids.clone());
                    self.library.set_offline_songs(songs, self.smart_offline_ids.clone());
                    self.images.clear_failed();
                }
                crate::backend::OfflineNews::Queued { song_id, title, artist } => {
                    self.offline_active.entry(song_id.clone()).or_insert(0.0);
                    self.download_bar.on_queued(song_id, title, artist);
                }
                crate::backend::OfflineNews::Progress { song_id, fraction, downloaded_bytes, total_bytes } => {
                    self.offline_active.insert(song_id.clone(), fraction);
                    self.download_bar.on_progress(&song_id, fraction, downloaded_bytes, total_bytes);
                }
                crate::backend::OfflineNews::Finished { song_id, ok, message } => {
                    self.offline_active.remove(&song_id);
                    self.download_bar.on_finished(&song_id, ok);
                    if let Some(msg) = message {
                        self.toast(msg);
                    }
                }
                crate::backend::OfflineNews::Halted { cancelled_ids, message } => {
                    for id in &cancelled_ids {
                        self.offline_active.remove(id);
                    }
                    self.download_bar.on_halted(&cancelled_ids);
                    self.toast(message);
                }
            },
            Reply::Outputs(list) => self.accept_outputs(list),
            Reply::PickedPicture(path) => self.playlist_form.picked(path),
            Reply::Toast(msg) => {
                self.lyrics_url_busy = false;
                self.modules.adding = false;
                self.toast(msg);
            }
            Reply::Integration(news) => settings_integrations::accept(self, news),
            Reply::Spotify(news) => settings_integrations::accept_spotify(self, news),
            Reply::AppleMusic(news) => settings_integrations::accept_apple_music(self, news),
            Reply::YouTubeMusic(news) => settings_integrations::accept_ytmusic(self, news),
            Reply::ProxyTested(res) => {
                self.settings_ui.proxy_testing = false;
                self.settings_ui.proxy_status = Some(res);
            }
            Reply::PoTokenTested(res) => {
                self.settings_ui.potoken_testing = false;
                self.settings_ui.potoken_status = Some(res);
            }
            Reply::Update(news) => self.accept_update(news),
            Reply::Profiles(news) => self.accept_profiles(news),
            Reply::Modules(list) => {
                let sig = |items: &[natki_core::modules::Module]| -> Vec<(String, std::collections::BTreeMap<String, String>)> {
                    items
                        .iter()
                        .filter(|m| m.enabled && m.has_lyrics())
                        .map(|m| (m.id.clone(), m.values.clone()))
                        .collect()
                };
                let was_loaded = self.modules.loaded;
                let prev_sig = sig(&self.modules.list);
                let next_sig = sig(&list);
                self.modules.adding = false;
                self.modules.loaded = true;
                self.modules.list = list;
                if was_loaded && prev_sig != next_sig {
                    self.lyrics_found = None;
                    let picked_gone = matches!(&self.lyrics_source, Some(LyricsSource::Module(id)) if !next_sig.iter().any(|(mid, _)| mid == id));
                    if self.lyrics_source.is_none() || picked_gone {
                        if let Some(song) = self.current.clone() {
                            self.lyrics = LyricsState::Finding;
                            self.lyrics_source = None;
                            self.backend.lyrics(song, crate::backend::LyricsPick::Auto);
                        }
                    }
                }
            }
            Reply::McpStatus(status) => {
                self.mcp_status = status;
            }
            Reply::Search { query, filter, result } => self.search.accept(query, filter, result),
            Reply::SearchMore { query, filter, result } => self.search.accept_more(query, filter, result),
            Reply::SearchSuggestions { query, suggestions } => self.search.accept_suggestions(query, suggestions),
            Reply::Moods(result) => self.search.moods = Some(result),
            Reply::Category { browse_id, result } => self.search.accept_category(browse_id, result),
            Reply::MoodCovers { browse_id, params, covers } => self.search.accept_mood_covers(browse_id, params, covers),
            Reply::Artist { id, result } => {
                sheet::artist_arrived(self, &id, result.as_ref().ok().map(|d| crate::pages::artist::artist_songs(&d.page)));
                if let Ok(data) = &result {
                    if self.library.snapshot().is_some_and(|s| s.is_artist_followed(&id)) {
                        self.backend.playlist(PlaylistEdit::RefreshFollowedArtist {
                            id: id.clone(),
                            name: Some(data.page.artist.title.clone()),
                            thumbnail: data.page.artist.thumbnail.clone(),
                            subscribers: data.page.subscribers.clone(),
                            latest_release: data.page.latest_release().cloned(),
                        });
                    }
                }
                if let Some(view) = self.artist.as_mut().filter(|a| a.id == id) {
                    if let Ok(data) = &result {
                        view.name = data.page.artist.title.clone();
                    }
                    view.loaded = Some(result);
                    let already_playing = self.artist_canvas.as_ref().is_some_and(|c| c.song_id() == id);
                    if !already_playing {
                        if let (Some(url), true) = (view.video().map(str::to_string), settings_prefs::animated_covers_enabled(&self.settings)) {
                            self.backend.artist_clip(&id, &url, settings_prefs::canvas_high_quality(&self.settings));
                        }
                    }
                }
            }
            Reply::ArtistEditorial { id, apple } => {
                if let Some(view) = self.artist.as_mut().filter(|a| a.id == id) {
                    if apple.is_some() {
                        view.apple = apple;
                    }
                    let already_playing = self.artist_canvas.as_ref().is_some_and(|c| c.song_id() == id);
                    if !already_playing {
                        if let (Some(url), true) = (view.video().map(str::to_string), settings_prefs::animated_covers_enabled(&self.settings)) {
                            self.backend.artist_clip(&id, &url, settings_prefs::canvas_high_quality(&self.settings));
                        }
                    }
                }
            }
            Reply::ReleaseCheckBusy(busy) => self.release_check_busy = busy,
            Reply::SongAbout { song_id, about } => self.song_about.accept(&song_id, about),
            gpu @ (Reply::Canvas { .. } | Reply::CollectionCanvas { .. } | Reply::ArtistClip { .. } | Reply::VideoStream { .. }) => {
                // keep only the newest pending gpu reply of each kind while hidden
                self.deferred.retain(|prev| std::mem::discriminant(prev) != std::mem::discriminant(&gpu));
                self.deferred.push(gpu);
            }
        }
    }

    // the library and Natki Link come on channels of their own
    pub(crate) fn apply_song_tuning(&mut self) {
        let tuning = self
            .current
            .as_ref()
            .and_then(|s| self.song_tunings.get(&s.id))
            .cloned()
            .unwrap_or_default();
        self.player.set_tempo_pitch(tuning.speed, tuning.pitch_semitones);
        self.player.set_eq(settings_prefs::build_eq_settings_for(
            &self.settings,
            tuning.eq_preset_id.as_deref(),
        ));
    }

    pub(crate) fn set_song_tuning(&mut self, song_id: String, tuning: Option<natki_core::library::SongTuning>) {
        let normalized = tuning.map(natki_core::library::SongTuning::clamped).filter(|t| !t.is_default());
        match &normalized {
            Some(t) => {
                self.song_tunings.insert(song_id.clone(), t.clone());
            }
            None => {
                self.song_tunings.remove(&song_id);
            }
        }
        self.backend.set_song_tuning(song_id.clone(), normalized);
        if self.current.as_ref().is_some_and(|s| s.id == song_id) {
            self.apply_song_tuning();
        }
    }

    pub(crate) fn set_song_edit(&mut self, song_id: String, edit: Option<natki_core::library::SongEdit>) {
        let normalized = edit.map(natki_core::library::SongEdit::normalized).filter(|e| !e.is_empty());
        match &normalized {
            Some(e) => {
                self.song_edits.insert(song_id.clone(), e.clone());
                if let Some(ref mut cur) = self.current {
                    if cur.id == song_id {
                        e.apply_to(cur);
                    }
                }
                for q in &mut self.queue {
                    if q.id == song_id {
                        e.apply_to(q);
                    }
                }
            }
            None => {
                self.song_edits.remove(&song_id);
            }
        }
        self.backend.set_song_edit(song_id.clone(), normalized);
        if self.current.as_ref().is_some_and(|s| s.id == song_id) {
            self.yt_video_asked = None;
            self.yt_video = None;
            self.yt_video_image = None;
            self.maybe_request_yt_video(true);
        }
    }

    pub(super) fn take_side_replies(&mut self) {
        let library: Vec<LibraryReply> = self.backend.library_replies().collect();
        for reply in library {
            match reply {
                LibraryReply::Snapshot(snapshot) => {
                    self.liked_ids = snapshot.liked_ids.iter().cloned().collect();
                    self.lyrics_offsets = snapshot.lyrics_offsets.clone();
                    self.song_tunings = snapshot.song_tunings.clone();
                    self.song_edits = snapshot.song_edits.clone();
                    self.ai_artists = snapshot.ai_artists.clone();
                    self.home.set_ai_filter(settings_prefs::ai_filter_enabled(&self.settings), self.ai_artists.clone());
                    if let Some(ref mut cur) = self.current {
                        if let Some(edit) = self.song_edits.get(&cur.id) {
                            edit.apply_to(cur);
                        }
                    }
                    for q in &mut self.queue {
                        if let Some(edit) = self.song_edits.get(&q.id) {
                            edit.apply_to(q);
                        }
                    }
                    self.apply_song_tuning();
                    // cross-view sync: refresh an already-open local playlist or Liked Songs page when the library changes
                    if let Some(CollectionId::Playlist(pid)) = self.route.as_ref().map(|r| &r.opened.id) {
                        if pid == crate::backend::LOCAL_LIKED_ID || snapshot.playlists.iter().any(|p| p.id == *pid) {
                            self.backend.collection(CollectionId::Playlist(pid.clone()));
                        }
                    }
                    self.home.set_library(snapshot.clone());
                    self.library_empty = Some(snapshot.liked_songs.is_empty() && snapshot.playlists.is_empty() && snapshot.recent_songs.is_empty() && snapshot.saved_collections.is_empty());
                    self.library.accept(snapshot);
                    self.maybe_auto_launch_onboarding();
                    self.maybe_auto_launch_tour();
                }
                LibraryReply::CoverError(message) => self.toast(message),
            }
        }
        let link_events: Vec<LinkReply> = self.backend.link_replies().collect();
        for ev in link_events {
            match ev {
                LinkReply::State(state) => {
                    self.link_state = Some(state);
                    steer::follow(self);
                }
                LinkReply::Command(cmd) => remote::handle_command(self, cmd),
                LinkReply::Toast(msg) | LinkReply::RemoteError(msg) => self.toast(msg),
                LinkReply::PairResult(Ok(dev)) => {
                    self.onboarding.on_paired(dev.id.clone(), &self.backend);
                    self.settings_ui.devices.on_paired(dev.name.clone());
                    self.toast(format!("Paired with {}.", dev.name));
                }
                LinkReply::PairResult(Err(err)) => {
                    self.settings_ui.devices.pair_note = Some((err.clone(), true));
                    self.onboarding.pair_note = Some((err, true));
                }
                LinkReply::PairingResult(Err(err)) => {
                    self.settings_ui.devices.pair_note = Some((err.clone(), true));
                    self.onboarding.pair_note = Some((err, true));
                }
                LinkReply::PairingResult(Ok(_)) => {}
                LinkReply::Paired { id, name } => {
                    // the phone typed the code: leave the code screens, the same as when this computer started it
                    self.onboarding.on_paired(id, &self.backend);
                    if self.settings_ui.devices.is_pairing() {
                        self.backend.link_close_pairing();
                        self.settings_ui.devices.on_paired(if name.is_empty() { "your device".into() } else { name });
                    }
                }
                LinkReply::SyncResult { id, result } => {
                    self.onboarding.on_synced(&id);
                    match result {
                        Ok(msg) if msg.is_empty() => {}
                        // onboarding's first sync may already be running, and saying so there only confuses
                        Err(err) if err.contains("Already syncing") && self.onboarding.active() => {}
                        Ok(msg) | Err(msg) => self.toast(msg),
                    }
                }
            }
        }
    }
}
