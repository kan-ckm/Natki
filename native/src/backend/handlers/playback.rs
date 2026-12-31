// opening a song and what goes along with playing it

use super::super::*;

impl Ctx {
    pub(in crate::backend) async fn analyze_audio(self, song_id: String, source: Arc<crate::audio::stream::StreamBuffer>, codec: String, sample_rate: Option<u32>) -> Option<Reply> {
        let res = tokio::task::spawn_blocking(move || {
            let cancel = std::sync::atomic::AtomicBool::new(false);
            crate::audio::analyzer::analyze_buffer(source, &codec, sample_rate, &cancel)
        })
        .await
        .unwrap_or_else(|_| Err("Audio analysis stopped unexpectedly.".into()));
        Some(Reply::AudioAnalyzed { song_id, result: res })
    }

    pub(in crate::backend) async fn import_eq_file(self) -> Option<Reply> {
        let picked = crate::system::pick_file("Import Parametric EQ", "EQ profiles", &["txt"]).await;
        if let Some(path) = picked {
            let fallback_name = path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| "Imported EQ".into());
            let res = tokio::task::spawn_blocking(move || {
                let raw = std::fs::read_to_string(&path)
                    .map_err(|_| "Couldn't read that EQ file.".to_string())?;
                natki_core::autoeq::parse_apo_text(&raw, &fallback_name)
            })
            .await
            .unwrap_or_else(|_| Err("Couldn't read that EQ file.".into()));
            Some(Reply::EqImported(res))
        } else {
            None
        }
    }

    pub(in crate::backend) async fn autoeq_index(self, refresh: bool) -> Option<Reply> {
        let Ctx { innertube, library, .. } = self;
        let res = natki_core::autoeq::load_index(
            &innertube.http,
            &library.data_dir(),
            refresh,
        )
        .await;
        Some(Reply::AutoEqIndex(res))
    }

    pub(in crate::backend) async fn autoeq_preset(self, entry: natki_core::autoeq::AutoEqEntry) -> Option<Reply> {
        let Ctx { innertube, library, .. } = self;
        let res = natki_core::autoeq::fetch_preset(
            &innertube.http,
            &library.data_dir(),
            &entry,
        )
        .await;
        Some(Reply::AutoEqPreset(res))
    }

    pub(in crate::backend) async fn canvas(self, song: SongItem, high_quality: bool) -> Option<Reply> {
        let Ctx { innertube, .. } = self;
        let clip = crate::canvas::song_clip(&innertube.http, &song, high_quality).await;
        Some(Reply::Canvas { song_id: song.id, clip })
    }

    pub(in crate::backend) async fn collection_canvas(self, key: String, title: String, artist: String, is_album: bool, first_song: Option<SongItem>, high_quality: bool) -> Option<Reply> {
        let Ctx { innertube, .. } = self;
        let clip = crate::canvas::collection_clip(&innertube.http, &key, &title, &artist, is_album, first_song.as_ref(), high_quality).await;
        Some(Reply::CollectionCanvas { key, clip })
    }

    pub(in crate::backend) async fn stream(self, song: SongItem, high_quality: bool, fresh: bool) -> Option<Reply> {
        let Ctx { innertube, library, local, link, mods, offline, stream_busy, remote_sources, ytmusic, outgoing, wake, .. } = self;
        let _busy = BusyFlagGuard::new(&stream_busy);
        let song_id = song.id.clone();
        if fresh {
            innertube.invalidate_stream(&song_id).await;
        }
        let mut result = None;
        // offline-first lookup: O(1) ram check + lazy stat(), zero network requests on hit
        if song.source.is_none() || song.is_remote_server() {
            match offline.lookup_for_playback(&song_id) {
                LookupResult::Ready { entry, path } => {
                    if let Some(buffer) = StreamBuffer::from_file(path.clone()) {
                        let file_size = Some(buffer.len());
                        let replay_gain = if entry.loudness_db.is_none() {
                            tokio::task::spawn_blocking(move || ReplayGainInfo::from_path(&path))
                                .await
                                .ok()
                                .flatten()
                        } else {
                            None
                        };
                        let meta = StreamMeta {
                            provider: if song.is_remote_server() { "Offline (Server)" } else { "Offline (Natki)" }.into(),
                            codec: entry.codec,
                            mime: Some(entry.mime),
                            sample_rate: None,
                            bitrate: None,
                            loudness_db: entry.loudness_db,
                            replay_gain,
                            file_size,
                            media_id: song_id.clone(),
                            device: None,
                        };
                        result = Some(Ok(Playable {
                            buffer,
                            duration: entry.duration_secs.or_else(|| song.duration.map(|d| d as f64)),
                            loudness_db: entry.loudness_db,
                            replay_gain,
                            meta,
                        }));
                    } else {
                        offline.mark_broken(&song_id);
                        let _ = outgoing.send(Reply::Offline(OfflineNews::Snapshot(offline.snapshot())));
                        let _ = outgoing.send(Reply::Toast("Local file is unreadable. Streaming online instead.".into()));
                        wake();
                    }
                }
                LookupResult::Broken { .. } => {
                    let _ = outgoing.send(Reply::Offline(OfflineNews::Snapshot(offline.snapshot())));
                    let _ = outgoing.send(Reply::Toast("Local file is unreadable. Streaming online instead.".into()));
                    wake();
                }
                LookupResult::Missing => {
                    let off_bg = offline.clone();
                    let lib_bg = library.clone();
                    let loc_bg = local.clone();
                    let out_bg = outgoing.clone();
                    let wk_bg = wake.clone();
                    tokio::spawn(async move {
                        let off_work = off_bg.clone();
                        let rep = tokio::task::spawn_blocking(move || off_work.reconcile()).await.ok();
                        if rep.is_some_and(|r| r.changed()) {
                            let _ = out_bg.send(Reply::Offline(OfflineNews::Snapshot(off_bg.snapshot())));
                            let _ = out_bg.send(Reply::Storage(compute_storage(&lib_bg, &loc_bg, &off_bg).await));
                            wk_bg();
                        }
                    });
                }
                LookupResult::NotFound => {}
            }
        }
        if result.is_none() {
            result = linked_or_local(&link, &local, &remote_sources, &song).await;
        }
        // a module that plays songs gets the next go when preferred, and youtube plays what none of them have
        let mut tried_modules = false;
        let prefer_modules = crate::shell::settings_prefs::prefer_module_lossless(&library.get_settings().await);
        if result.is_none() && song.source.is_none() && prefer_modules {
            tried_modules = true;
            let sources: Vec<Module> = mods.read().await.iter().filter(|m| m.enabled && m.plays_songs()).cloned().collect();
            for module in &sources {
                if let Some(found) = modules::find_stream(&innertube.http, module, &track_of(&song)).await {
                    if library.get_settings().await.prefs.pointer("/advanced/showStreamSourceToast").and_then(Value::as_bool) == Some(true) {
                        let _ = outgoing.send(Reply::Toast(format!("Playing from {}.", found.module)));
                    }
                    result = Some(Ok(start_module_stream(&innertube, &song_id, found)));
                    break;
                }
            }
        }
        let mut result = match result {
            Some(r) => r.map_err(StreamFailure::other),
            None => start_stream(&innertube, &song, high_quality).await,
        };
        // Phase 3.3: fall back to enabled song modules when YouTube is rate-limiting or bot-checking
        if !tried_modules
            && matches!(&result, Err(f) if f.kind.is_bot_check() || matches!(f.kind, StreamErrorKind::RateLimited { .. }))
            && song.source.is_none()
        {
            let sources: Vec<Module> = mods.read().await.iter().filter(|m| m.enabled && m.plays_songs()).cloned().collect();
            for module in &sources {
                if let Some(found) = modules::find_stream(&innertube.http, module, &track_of(&song)).await {
                    if library.get_settings().await.prefs.pointer("/advanced/showStreamSourceToast").and_then(Value::as_bool) == Some(true) {
                        let _ = outgoing.send(Reply::Toast(format!("Playing from {}.", found.module)));
                    }
                    result = Ok(start_module_stream(&innertube, &song_id, found));
                    break;
                }
            }
        }
        if innertube.take_auth_expired() {
            ytmusic.mark_needs_reconnect();
            sync_ytmusic_auth(&innertube, &ytmusic, &library.get_settings().await).await;
            let _ = outgoing.send(Reply::YouTubeMusic(YouTubeMusicNews::Snapshot(ytmusic.snapshot())));
            if let Err(ref mut failure) = result {
                failure.kind = StreamErrorKind::AuthExpired;
                failure.message = StreamErrorKind::AuthExpired.user_message();
            } else {
                let _ = outgoing.send(Reply::Toast("YouTube Music session expired — fell back to guest mode.".into()));
            }
            wake();
        }
        Some(Reply::Stream { song_id, result })
    }

    pub(in crate::backend) async fn upgrade_stream(self, song: SongItem, main_source: Arc<crate::audio::stream::StreamBuffer>, position_secs: f64) -> Option<Reply> {
        let Ctx { innertube, library, mods, remote_sources, .. } = self;
        let song_id = song.id.clone();
        let mut upgraded = None;
        let settings_now = library.get_settings().await;
        if crate::shell::settings_prefs::self_hosted_flac_upgrade(&settings_now) && song.source.is_none() {
            if let Some((_cand, stream)) = remote_sources.find_lossless_match(&song).await {
                let client = remote_sources.stream_client(stream.allow_invalid_certs);
                let buffer = StreamBuffer::new();
                let duration = stream.duration_secs.or_else(|| song.duration.map(|d| d as f64));
                let meta = StreamMeta {
                    provider: stream.provider_label,
                    codec: stream.codec,
                    mime: stream.mime,
                    sample_rate: stream.sample_rate,
                    bitrate: stream.bitrate_kbps,
                    loudness_db: None,
                    replay_gain: stream.replay_gain,
                    file_size: stream.file_size,
                    media_id: song_id.clone(),
                    device: Some("Direct play".into()),
                };
                tokio::spawn(download_from_remote(client, stream.url, stream.headers, buffer.clone(), false));
                let copy_wait = buffer.clone();
                for _ in 0..20 {
                    if copy_wait.has_enough(256 * 1024) || copy_wait.failed() {
                        break;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                }
                if !copy_wait.failed() {
                    let align_main = main_source.clone();
                    let copy_src = buffer.clone();
                    let aligned = tokio::task::spawn_blocking(move || {
                        crate::audio::upgrade_align::align_streams(align_main, copy_src, position_secs)
                    })
                    .await
                    .ok()
                    .flatten();
                    let (lag_ms, level_db) = aligned.map_or((0, 0.0), |a| (if a.sure { a.lag_ms } else { 0 }, a.level_db));
                    let playable = Playable {
                        buffer,
                        duration,
                        loudness_db: None,
                        replay_gain: stream.replay_gain,
                        meta,
                    };
                    upgraded = Some(Reply::StreamUpgraded { song_id: song_id.clone(), playable, lag_ms, level_db });
                } else {
                    copy_wait.abandon();
                }
            }
        }
        if upgraded.is_none() && crate::shell::settings_prefs::module_lossless_mode(&settings_now) == "hotswap" {
            let sources: Vec<Module> = mods.read().await.iter().filter(|m| m.enabled && m.plays_songs()).cloned().collect();
            for module in &sources {
                if let Some(found) = modules::find_stream(&innertube.http, module, &track_of(&song)).await {
                    let playable = start_module_stream(&innertube, &song_id, found);
                    let copy_src = playable.buffer.clone();
                    let copy_wait = copy_src.clone();
                    // wait up to 4 s for initial chunks so symphonia can probe and align cleanly
                    for _ in 0..20 {
                        if copy_wait.has_enough(256 * 1024) || copy_wait.failed() {
                            break;
                        }
                        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                    }
                    if copy_wait.failed() {
                        copy_wait.abandon();
                        continue;
                    }
                    let align_main = main_source.clone();
                    let aligned = tokio::task::spawn_blocking(move || {
                        crate::audio::upgrade_align::align_streams(align_main, copy_src, position_secs)
                    })
                    .await
                    .ok()
                    .flatten();
                    let (lag_ms, level_db) = aligned.map_or((0, 0.0), |a| (if a.sure { a.lag_ms } else { 0 }, a.level_db));
                    upgraded = Some(Reply::StreamUpgraded { song_id, playable, lag_ms, level_db });
                    break;
                }
            }
        }
        upgraded
    }

    pub(in crate::backend) async fn test_proxy(self, cfg: ProxyConfig) -> Option<Reply> {
        Some(Reply::ProxyTested(InnerTube::test_proxy(&cfg).await))
    }

    pub(in crate::backend) async fn test_po_token(self, url: String) -> Option<Reply> {
        let Ctx { innertube, .. } = self;
        let res = if url.trim().is_empty() && innertube.has_builtin_potoken() {
            innertube.test_builtin_potoken().await
        } else {
            InnerTube::test_potoken_provider(&url).await
        };
        Some(Reply::PoTokenTested(res))
    }

    // youtube music's own radio for the song, the queue that plays after a single pick
    pub(in crate::backend) async fn next(self, song_id: String) -> Option<Reply> {
        let Ctx { innertube, .. } = self;
        let endpoint = WatchEndpoint {
            video_id: Some(song_id.clone()),
            playlist_id: Some(format!("RDAMVM{song_id}")),
            params: Some("wAEB".into()),
            index: None,
        };
        Some(Reply::Next { result: innertube.next(endpoint, None).await, song_id })
    }

    // the radio's next page when there is one, otherwise a fresh radio from the queue's last song
    pub(in crate::backend) async fn more(self, seed: String, continuation: Option<String>) -> Option<Reply> {
        let Ctx { innertube, .. } = self;
        let endpoint = WatchEndpoint {
            video_id: Some(seed.clone()),
            playlist_id: Some(format!("RDAMVM{seed}")),
            params: Some("wAEB".into()),
            index: None,
        };
        Some(Reply::More { result: innertube.next(endpoint, continuation).await, seed })
    }

    pub(in crate::backend) async fn outputs(self) -> Option<Reply> {
        tokio::task::spawn_blocking(crate::audio::output_devices).await.ok().map(Reply::Outputs)
    }

    pub(in crate::backend) async fn record_play(self, song: SongItem, at: i64) -> Option<Reply> {
        let Ctx { library, offline, remote_sources, .. } = self;
        if song.is_remote_server() {
            remote_sources.report_play(&song, true);
        }
        offline.touch_played(&song.id, at);
        library.record_play(song, at).await;
        None
    }

    pub(in crate::backend) async fn checkpoint_listen(self, pending: PendingListen) -> Option<Reply> {
        let Ctx { library, .. } = self;
        library.checkpoint_listen(&pending);
        None
    }

    pub(in crate::backend) async fn save_session(self, session: PlayerSession) -> Option<Reply> {
        let Ctx { library, .. } = self;
        library.save_session(session).await;
        None
    }

    pub(in crate::backend) async fn record_listen(self, song: SongItem, started_ms: i64, listened_ms: i64) -> Option<Reply> {
        let Ctx { library, .. } = self;
        library.record_listen(song, started_ms, listened_ms).await;
        None
    }

    pub(in crate::backend) async fn now_playing(self, accounts: Accounts, listen: Listen) -> Option<Reply> {
        let Ctx { innertube, .. } = self;
        scrobble::now_playing(&innertube.http, &accounts, &listen).await;
        None
    }

    pub(in crate::backend) async fn scrobble(self, accounts: Accounts, listen: Listen) -> Option<Reply> {
        let Ctx { innertube, .. } = self;
        match scrobble::scrobble(&innertube.http, &accounts, &listen).await {
            Ok(()) => None,
            Err(site) => Some(Reply::Integration(IntegrationNews::ScrobbleFailed(site))),
        }
    }

    pub(in crate::backend) async fn lastfm_connect(self, key: String, secret: String) -> Option<Reply> {
        let Ctx { innertube, .. } = self;
        Some(Reply::Integration(lastfm_sign_in(&innertube.http, &key, &secret).await))
    }

    pub(in crate::backend) async fn video_stream(self, song: SongItem, picked: Option<String>, high_quality: bool) -> Option<Reply> {
        let Ctx { innertube, .. } = self;
        let song_id = song.id.clone();
        let found = match picked {
            Some(vid) => Some(vid),
            None => innertube.find_music_video_id(&song).await,
        };
        let stream = match found {
            Some(vid) => match innertube.video_stream(&vid, high_quality).await {
                Ok(info) => {
                    crate::diag::log(&format!(
                        "[yt-video] resolved {song_id} -> {vid} ({}x{} @{}fps)",
                        info.width, info.height, info.fps
                    ));
                    Some(info)
                }
                Err(err) => {
                    crate::diag::log(&format!("[yt-video] stream failed for {song_id} (vid={vid}): {err}"));
                    None
                }
            },
            None => {
                crate::diag::log(&format!("[yt-video] no music video id found for {song_id} (type={:?})", song.music_video_type));
                None
            }
        };
        Some(Reply::VideoStream { song_id, stream })
    }

    pub(in crate::backend) async fn listenbrainz_check(self, token: String) -> Option<Reply> {
        let Ctx { innertube, .. } = self;
        Some(Reply::Integration(IntegrationNews::ListenbrainzChecked(scrobble::listenbrainz_user(&innertube.http, &token).await)))
    }
}

// last.fm sign in trades a token approved in the browser for a session, waiting up to three minutes for the approval
async fn lastfm_sign_in(http: &reqwest::Client, key: &str, secret: &str) -> IntegrationNews {
    if key.trim().is_empty() || secret.trim().is_empty() {
        return IntegrationNews::LastfmFailed("Add a Last.fm API key and secret first.".into());
    }
    let token = match scrobble::lastfm_token(http, key, secret).await {
        Ok(t) => t,
        Err(e) => return IntegrationNews::LastfmFailed(format!("Last.fm said: {e}")),
    };
    if !natki_core::integrations::open_in_browser(&scrobble::lastfm_approve_url(key, &token)) {
        return IntegrationNews::LastfmFailed("Couldn't open your browser for Last.fm.".into());
    }
    for _ in 0..60 {
        tokio::time::sleep(Duration::from_secs(3)).await;
        if let Some((user, session)) = scrobble::lastfm_session(http, key, secret, &token).await {
            return IntegrationNews::LastfmSignedIn { user, session };
        }
    }
    IntegrationNews::LastfmFailed("Last.fm wasn't approved in time. Try connecting again.".into())
}
