// Third-party music sync workers (Spotify, Apple Music, YouTube Music), shared pacing/matching, and playlist cover sync.

use super::*;

pub(super) const SYNC_MATCH_PACING_BASE_MS: u64 = 420;
pub(super) const SYNC_MATCH_PACING_JITTER_MS: u64 = 220;
pub(super) const SYNC_BACKOFF_SECS: [u64; 3] = [3, 8, 20];
pub(super) const SYNC_FLUSH_EVERY: usize = 12;
pub(super) const SPOTIFY_ERROR_LIMIT: usize = 5;
pub(super) const SPOTIFY_PROGRESS_INTERVAL: Duration = Duration::from_millis(150);

pub(super) fn sync_pacing_delay(step: usize) -> Duration {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as u64)
        .unwrap_or(0);
    let mix = nanos.wrapping_add((step as u64).wrapping_mul(73));
    Duration::from_millis(SYNC_MATCH_PACING_BASE_MS + (mix % SYNC_MATCH_PACING_JITTER_MS))
}

// opens a service's own sign-in page in a window of its own and hands back the session it caught
async fn sign_in_window(service: &str, flag: &str, session_key: &str) -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| format!("Couldn't locate Natki executable ({e})."))?;
    let handoff = std::env::temp_dir().join(format!("natki-login-{}.json", spotify::new_playlist_id()));
    let _ = tokio::fs::remove_file(&handoff).await;

    // kill_on_drop ensures cancelling the sign-in task closes the child WebView window immediately
    let mut child = tokio::process::Command::new(exe)
        .arg(flag)
        .arg(&handoff)
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("Couldn't open {service} sign-in window ({e})."))?;
    let status = child.wait().await.map_err(|e| format!("{service} sign-in window failed ({e})."))?;

    crate::webview_login::desktop::clear_webview_session(&natki_core::profiles::active_data_dir(), session_key);

    let raw = tokio::fs::read_to_string(&handoff).await.ok();
    let _ = tokio::fs::remove_file(&handoff).await;
    raw.filter(|s| !s.trim().is_empty()).ok_or_else(|| {
        if status.success() {
            format!("{service} sign-in closed before finishing.")
        } else {
            format!("{service} sign-in window exited unexpectedly.")
        }
    })
}

pub(super) async fn spotify_webview_connect(
    http: &reqwest::Client,
    store: &SpotifyStore,
    outgoing: &mpsc::Sender<Reply>,
    wake: &Wake,
) -> Result<String, String> {
    let json = sign_in_window("Spotify", crate::spotify_webview::LOGIN_FLAG, "spotify").await?;
    let capture: spotify::WebSessionCapture = serde_json::from_str(&json).map_err(|_| "Couldn't read captured Spotify session.".to_string())?;
    if capture.sp_dc.is_none() && capture.access_token.is_none() {
        return Err("No Spotify session was captured. Please try signing in again.".into());
    }
    store.set_web_session(capture, None);
    // flip UI to signed-in immediately as soon as the sign-in window closes, before network profile verification
    let _ = outgoing.send(Reply::Spotify(SpotifyNews::Connecting(false)));
    let _ = outgoing.send(Reply::Spotify(SpotifyNews::Snapshot(store.snapshot())));
    wake();

    let name = spotify::verify_web_session(http, store).await?;
    // warm missing Pathfinder hashes and cache playlists once right after sign-in
    let _ = spotify::discover_pathfinder_queries_from_web(http, store).await;
    let playlists = spotify::fetch_playlists_session(http, store).await;
    if let Ok(ref list) = playlists {
        store.set_cached_playlists(list.clone());
        let _ = outgoing.send(Reply::Spotify(SpotifyNews::Snapshot(store.snapshot())));
    }
    let _ = outgoing.send(Reply::Spotify(SpotifyNews::RemotePlaylists(playlists)));
    wake();
    Ok(name)
}


#[derive(Clone)]
pub(super) struct SyncServices {
    pub(super) innertube: Arc<InnerTube>,
    pub(super) library: Arc<Library>,
    pub(super) local: Arc<LocalMusic>,
    pub(super) offline: Arc<OfflineStore>,
    pub(super) download_sem: Arc<Semaphore>,
    pub(super) active_downloads: Arc<tokio::sync::Mutex<HashMap<String, AbortHandle>>>,
    pub(super) fail_streak: Arc<AtomicUsize>,
    pub(super) shared_matches: natki_core::integrations::matcher::SharedMatchCache,
    pub(super) outgoing: mpsc::Sender<Reply>,
    pub(super) lib_outgoing: mpsc::Sender<LibraryReply>,
    pub(super) wake: Wake,
}

#[derive(Clone)]
pub(super) enum SyncStore {
    Spotify(SpotifyStore),
    AppleMusic(AppleMusicStore),
}

impl SyncStore {
    pub(super) fn name(&self) -> &'static str {
        match self {
            Self::Spotify(_) => "Spotify",
            Self::AppleMusic(_) => "Apple Music",
        }
    }

    // the folder its sign-in window keeps cookies in
    pub(super) fn session_key(&self) -> &'static str {
        match self {
            Self::Spotify(_) => "spotify",
            Self::AppleMusic(_) => "apple_music",
        }
    }

    pub(super) fn busy_message(&self) -> &'static str {
        match self {
            Self::Spotify(_) => "A Spotify sync is already running.",
            Self::AppleMusic(_) => "An Apple Music sync is already running.",
        }
    }

    pub(super) fn disconnect(&self) {
        match self {
            Self::Spotify(s) => s.disconnect(),
            Self::AppleMusic(s) => s.disconnect(),
        }
    }

    pub(super) fn clear_unmatched(&self) {
        match self {
            Self::Spotify(s) => s.clear_unmatched(),
            Self::AppleMusic(s) => s.clear_unmatched(),
        }
    }

    pub(super) fn take_undo(&self) -> Option<UndoBatch> {
        match self {
            Self::Spotify(s) => s.take_undo(),
            Self::AppleMusic(s) => s.take_undo(),
        }
    }

    pub(super) fn pin_match(&self, source_id: String, song: SongItem) {
        match self {
            Self::Spotify(s) => s.pin_match(source_id, song),
            Self::AppleMusic(s) => s.pin_match(source_id, song),
        }
    }

    pub(super) fn snapshot(&self) -> Reply {
        match self {
            Self::Spotify(s) => Reply::Spotify(SpotifyNews::Snapshot(s.snapshot())),
            Self::AppleMusic(s) => Reply::AppleMusic(AppleMusicNews::Snapshot(s.snapshot())),
        }
    }

    pub(super) fn connecting(&self, on: bool) -> Reply {
        match self {
            Self::Spotify(_) => Reply::Spotify(SpotifyNews::Connecting(on)),
            Self::AppleMusic(_) => Reply::AppleMusic(AppleMusicNews::Connecting(on)),
        }
    }

    pub(super) fn finished(&self, ok: bool, message: String) -> Reply {
        match self {
            Self::Spotify(_) => Reply::Spotify(SpotifyNews::Finished { ok, message }),
            Self::AppleMusic(_) => Reply::AppleMusic(AppleMusicNews::Finished { ok, message }),
        }
    }

    pub(super) fn log_label(&self) -> &'static str {
        match self {
            Self::Spotify(_) => "spotify",
            Self::AppleMusic(_) => "apple music",
        }
    }

    pub(super) fn liked_stage(&self) -> &'static str {
        match self {
            Self::Spotify(_) => "Matching liked songs...",
            Self::AppleMusic(_) => "Matching library songs...",
        }
    }

    pub(super) fn imported_desc(&self) -> &'static str {
        match self {
            Self::Spotify(_) => "Imported from Spotify",
            Self::AppleMusic(_) => "Imported from Apple Music",
        }
    }

    pub(super) fn playlist_source(&self) -> natki_core::library::PlaylistSource {
        match self {
            Self::Spotify(_) => natki_core::library::PlaylistSource::Spotify,
            Self::AppleMusic(_) => natki_core::library::PlaylistSource::AppleMusic,
        }
    }

    pub(super) fn new_playlist_id(&self) -> String {
        match self {
            Self::Spotify(_) => spotify::new_playlist_id(),
            Self::AppleMusic(_) => apple_music::new_playlist_id(),
        }
    }

    pub(super) fn auto_download_enabled(&self) -> bool {
        match self {
            Self::Spotify(s) => s.config().auto_download_synced,
            Self::AppleMusic(s) => s.config().auto_download_synced,
        }
    }

    pub(super) fn existing_local_playlist_id(&self, source_key: &str) -> Option<String> {
        match self {
            Self::Spotify(s) => s.playlist_entry(source_key).map(|e| e.local_playlist_id),
            Self::AppleMusic(s) => s.playlist_entry(source_key).map(|e| e.local_playlist_id),
        }
    }

    pub(super) fn put_playlist(&self, remote_id: String, local_id: String, name: String, snapshot_id: String, cover_url: Option<String>) {
        match self {
            Self::Spotify(s) => s.put_playlist(SyncedPlaylist {
                spotify_id: remote_id,
                local_playlist_id: local_id,
                name,
                snapshot_id,
                cover_url,
                last_synced_at: SpotifyStore::now_unix(),
            }),
            Self::AppleMusic(s) => s.put_playlist(SyncedApplePlaylist {
                apple_id: remote_id,
                local_playlist_id: local_id,
                name,
                snapshot_id,
                cover_url,
                last_synced_at: AppleMusicStore::now_unix(),
            }),
        }
    }

    pub(super) fn existing_cover_url(&self, source_key: &str) -> Option<String> {
        match self {
            Self::Spotify(s) => s.playlist_entry(source_key).and_then(|e| e.cover_url),
            Self::AppleMusic(s) => s.playlist_entry(source_key).and_then(|e| e.cover_url),
        }
    }

    pub(super) fn record_sync_result(&self, unmatched: Vec<UnmatchedTrack>, undo: Option<UndoBatch>) {
        match self {
            Self::Spotify(s) => s.record_sync_result(unmatched, undo, SpotifyStore::now_unix()),
            Self::AppleMusic(s) => s.record_sync_result(unmatched, undo, AppleMusicStore::now_unix()),
        }
    }

    pub(super) fn emit_progress(&self, svc: &SyncServices, stage: String, done: usize, total: usize, matched: usize, unmatched: usize) {
        let reply = match self {
            Self::Spotify(_) => Reply::Spotify(SpotifyNews::Progress { stage, done, total, matched, unmatched }),
            Self::AppleMusic(_) => Reply::AppleMusic(AppleMusicNews::Progress { stage, done, total, matched, unmatched }),
        };
        let _ = svc.outgoing.send(reply);
        (svc.wake)();
    }

    pub(super) fn emit_snapshot(&self, svc: &SyncServices) {
        let _ = svc.outgoing.send(self.snapshot());
    }

    pub(super) fn emit_finished(&self, svc: &SyncServices, ok: bool, message: String) {
        let _ = svc.outgoing.send(self.finished(ok, message));
        (svc.wake)();
    }

    pub(super) fn get_match(&self, source_id: &str) -> Option<spotify::MatchedTrack> {
        match self {
            Self::Spotify(s) => s.get_match(source_id),
            Self::AppleMusic(s) => s.get_match(source_id),
        }
    }

    pub(super) fn put_match_deferred(&self, source_id: String, matched: spotify::MatchedTrack) {
        match self {
            Self::Spotify(s) => s.put_match_deferred(source_id, matched),
            Self::AppleMusic(s) => s.put_match_deferred(source_id, matched),
        }
    }

    pub(super) fn flush(&self) {
        match self {
            Self::Spotify(s) => s.flush(),
            Self::AppleMusic(s) => s.flush(),
        }
    }
}

pub(super) async fn match_sync_tracks(
    stage: &str,
    tracks: Vec<SpotifyTrack>,
    target_playlist_id: Option<String>,
    store: &SyncStore,
    svc: &SyncServices,
) -> (Vec<SongItem>, Vec<UnmatchedTrack>, bool) {
    let total = tracks.len();
    if total == 0 {
        return (Vec::new(), Vec::new(), false);
    }

    let mut matched = Vec::new();
    let mut unmatched = Vec::new();
    let mut done = 0usize;
    let mut matched_count = 0usize;
    let mut unmatched_count = 0usize;
    let mut error_streak = 0usize;
    let mut dirty_matches = 0usize;
    let mut halted = false;
    let mut last_emit = Instant::now() - SPOTIFY_PROGRESS_INTERVAL;

    'tracks: for track in tracks {
        // Tier 1: per-service cache with 0ms self-healing sanity validation
        if let Some(hit) = store.get_match(&track.source_id) {
            if natki_core::integrations::matcher::is_valid_cached_match(&track, &hit) {
                error_streak = 0;
                matched_count += 1;
                matched.push(hit.song);
                done += 1;
                if done == total || last_emit.elapsed() >= SPOTIFY_PROGRESS_INTERVAL {
                    last_emit = Instant::now();
                    store.emit_progress(svc, stage.to_string(), done, total, matched_count, unmatched_count);
                }
                continue;
            }
        }

        // Tier 1b: shared cross-platform cache (Spotify <-> Apple Music <-> YTM ATV)
        if let Some(hit) = svc.shared_matches.get(&track) {
            error_streak = 0;
            store.put_match_deferred(track.source_id.clone(), hit.clone());
            dirty_matches += 1;
            if dirty_matches >= SYNC_FLUSH_EVERY {
                store.flush();
                dirty_matches = 0;
            }
            matched_count += 1;
            matched.push(hit.song);
            done += 1;
            if done == total || last_emit.elapsed() >= SPOTIFY_PROGRESS_INTERVAL {
                last_emit = Instant::now();
                store.emit_progress(svc, stage.to_string(), done, total, matched_count, unmatched_count);
            }
            continue;
        }

        let mut backoff_attempt = 0usize;
        loop {
            match natki_core::integrations::matcher::match_track_detailed(&svc.innertube, &track).await {
                Ok(Some(outcome)) => {
                    let m = outcome.matched;
                    error_streak = 0;
                    store.put_match_deferred(track.source_id.clone(), m.clone());
                    svc.shared_matches.put_deferred(&track, m.clone());
                    dirty_matches += 1;
                    if dirty_matches >= SYNC_FLUSH_EVERY {
                        store.flush();
                        svc.shared_matches.flush();
                        dirty_matches = 0;
                    }
                    let summary = format!("{} — {}", m.song.title, m.song.artist_names());
                    matched_count += 1;
                    matched.push(m.song);
                    if let Some(reason) = outcome.review_reason {
                        unmatched_count += 1;
                        unmatched.push(UnmatchedTrack {
                            source_id: track.source_id.clone(),
                            title: track.title.clone(),
                            artist: track.artist.clone(),
                            album: track.album.clone(),
                            duration_ms: track.duration_ms,
                            reason,
                            target_playlist_id: target_playlist_id.clone(),
                            cover_url: track.cover_url.clone(),
                            isrc: track.isrc.clone(),
                            matched_video_id: Some(m.video_id.clone()),
                            matched_summary: Some(summary),
                            confidence: Some(m.confidence),
                        });
                    }
                    done += 1;
                    if done < total {
                        tokio::time::sleep(sync_pacing_delay(done)).await;
                    }
                    break;
                }
                Ok(None) => {
                    error_streak = 0;
                    unmatched_count += 1;
                    unmatched.push(UnmatchedTrack {
                        source_id: track.source_id.clone(),
                        title: track.title.clone(),
                        artist: track.artist.clone(),
                        album: track.album.clone(),
                        duration_ms: track.duration_ms,
                        reason: "No close match found on YouTube Music".into(),
                        target_playlist_id: target_playlist_id.clone(),
                        cover_url: track.cover_url.clone(),
                        isrc: track.isrc.clone(),
                        matched_video_id: None,
                        matched_summary: None,
                        confidence: None,
                    });
                    done += 1;
                    if done < total {
                        tokio::time::sleep(sync_pacing_delay(done)).await;
                    }
                    break;
                }
                Err(err) => {
                    let detail = svc.innertube.take_last_http_error();
                    match detail {
                        Some(d) => crate::diag::log(&format!("{} match failed for '{}': {err} | {d}", store.log_label(), track.title)),
                        None => crate::diag::log(&format!("{} match failed for '{}': {err}", store.log_label(), track.title)),
                    }
                    if InnerTube::is_rate_limit_or_block_error(&err) {
                        if dirty_matches > 0 {
                            store.flush();
                            svc.shared_matches.flush();
                            dirty_matches = 0;
                        }
                        if backoff_attempt < SYNC_BACKOFF_SECS.len() {
                            let wait_secs = SYNC_BACKOFF_SECS[backoff_attempt];
                            crate::diag::log(&format!(
                                "{} rate-limited/blocked on '{}', backing off {wait_secs}s (attempt {}/{})",
                                store.log_label(),
                                track.title,
                                backoff_attempt + 1,
                                SYNC_BACKOFF_SECS.len()
                            ));
                            store.emit_progress(
                                svc,
                                format!("{stage} (waiting {wait_secs}s\u{2026})"),
                                done,
                                total,
                                matched_count,
                                unmatched_count,
                            );
                            last_emit = Instant::now();
                            tokio::time::sleep(Duration::from_secs(wait_secs)).await;
                            backoff_attempt += 1;
                            continue;
                        }
                        crate::diag::log(&format!(
                            "{} sync paused after repeated YouTube 403/429 blocks ({matched_count} matched saved)",
                            store.log_label()
                        ));
                        halted = true;
                        break 'tracks;
                    }

                    unmatched_count += 1;
                    error_streak += 1;
                    unmatched.push(UnmatchedTrack {
                        source_id: track.source_id.clone(),
                        title: track.title.clone(),
                        artist: track.artist.clone(),
                        album: track.album.clone(),
                        duration_ms: track.duration_ms,
                        reason: "YouTube search error — try again later".into(),
                        target_playlist_id: target_playlist_id.clone(),
                        cover_url: track.cover_url.clone(),
                        isrc: track.isrc.clone(),
                        matched_video_id: None,
                        matched_summary: None,
                        confidence: None,
                    });
                    done += 1;
                    if error_streak >= SPOTIFY_ERROR_LIMIT {
                        halted = true;
                        break 'tracks;
                    }
                    if done < total {
                        tokio::time::sleep(sync_pacing_delay(done)).await;
                    }
                    break;
                }
            }
        }

        if done == total || last_emit.elapsed() >= SPOTIFY_PROGRESS_INTERVAL {
            last_emit = Instant::now();
            store.emit_progress(svc, stage.to_string(), done, total, matched_count, unmatched_count);
        }
    }

    if dirty_matches > 0 {
        store.flush();
        svc.shared_matches.flush();
    }
    if halted {
        store.emit_progress(svc, stage.to_string(), done, total, matched_count, unmatched_count);
    }
    (matched, unmatched, halted)
}

pub(super) async fn maybe_auto_download_songs(songs: Vec<SongItem>, svc: &SyncServices) {
    if songs.is_empty() {
        return;
    }
    let hq = svc.library.get_settings().await.high_quality_audio;
    let is_batch = songs.len() > 1;
    let deps = OfflineDlDeps {
        innertube: &svc.innertube,
        remote_sources: None,
        offline: &svc.offline,
        library: &svc.library,
        local: &svc.local,
        sem: &svc.download_sem,
        active: &svc.active_downloads,
        fail_streak: &svc.fail_streak,
        outgoing: &svc.outgoing,
        wake: &svc.wake,
    };
    for song in songs {
        let _ = enqueue_offline_download(song, hq, is_batch, &deps).await;
    }
}

pub(super) async fn maybe_auto_download_synced(songs: Vec<SongItem>, store: &SyncStore, svc: &SyncServices) {
    if !store.auto_download_enabled() {
        return;
    }
    maybe_auto_download_songs(songs, svc).await;
}

pub(super) struct SyncListImport {
    pub(super) source_key: String,
    pub(super) title: String,
    pub(super) cover_url: Option<String>,
    pub(super) tracks: Vec<SpotifyTrack>,
    pub(super) as_liked: bool,
}

pub(super) async fn run_sync_list_import(item: SyncListImport, store: &SyncStore, svc: &SyncServices) {
    let SyncListImport { source_key, title, cover_url, tracks, as_liked } = item;
    let total = tracks.len();
    let stage = if as_liked { store.liked_stage().to_string() } else { format!("Matching {title}...") };
    store.emit_progress(svc, stage.clone(), 0, total, 0, 0);

    let existing_pl = if as_liked {
        None
    } else {
        let snap = svc.library.snapshot().await;
        store
            .existing_local_playlist_id(&source_key)
            .and_then(|id| snap.playlists.iter().find(|p| p.id == id).cloned())
    };
    let target_pl = if as_liked {
        None
    } else {
        Some(existing_pl.as_ref().map(|p| p.id.clone()).unwrap_or_else(|| store.new_playlist_id()))
    };

    let (matched_songs, unmatched, halted) = match_sync_tracks(&stage, tracks, target_pl.clone(), store, svc).await;

    let mut undo = UndoBatch::default();
    let mut newly_added_songs: Vec<SongItem> = Vec::new();
    if !matched_songs.is_empty() {
        if as_liked {
            let new_ids = svc.library.like_songs_batch(matched_songs.clone()).await;
            let new_set: std::collections::HashSet<&str> = new_ids.iter().map(String::as_str).collect();
            newly_added_songs.extend(matched_songs.iter().filter(|s| new_set.contains(s.id.as_str())).cloned());
            undo.liked_ids = new_ids;
        } else if let Some(pid) = target_pl {
            let created = existing_pl.is_none();
            if created {
                svc.library
                    .create_playlist_with_source(
                        pid.clone(),
                        title.clone(),
                        Some(store.imported_desc().into()),
                        None,
                        Some(store.playlist_source()),
                    )
                    .await;
                undo.created_playlist_ids.push(pid.clone());
            }
            let added_ids = svc.library.add_all_to_playlist_returning_new(matched_songs.clone(), &pid).await;
            let new_set: std::collections::HashSet<&str> = added_ids.iter().map(String::as_str).collect();
            newly_added_songs.extend(matched_songs.iter().filter(|s| new_set.contains(s.id.as_str())).cloned());
            if !created && !added_ids.is_empty() {
                undo.added_to_playlists.push((pid.clone(), added_ids));
            }
            let synced_cover = sync_playlist_cover(
                &svc.innertube.http,
                &svc.library,
                &pid,
                cover_url.as_deref(),
                existing_pl.as_ref().and_then(|p| p.cover.as_deref()),
                store.existing_cover_url(&source_key).as_deref(),
            )
            .await;
            store.put_playlist(source_key, pid, title.clone(), String::new(), synced_cover);
        }
        let _ = svc.lib_outgoing.send(LibraryReply::Snapshot(svc.library.snapshot().await));
    }

    let matched_n = matched_songs.len();
    let unmatched_n = unmatched.len();
    store.record_sync_result(unmatched, Some(undo));
    store.emit_snapshot(svc);

    maybe_auto_download_synced(newly_added_songs, store, svc).await;

    let msg = if halted {
        format!("Paused by YouTube rate-limit. Saved {matched_n} matched songs — wait 1–2 min and import again to continue ({unmatched_n} unmatched).")
    } else if unmatched_n == 0 {
        format!("Imported {matched_n} songs from \u{201c}{title}\u{201d}.")
    } else {
        format!("Imported {matched_n} of {total} songs from \u{201c}{title}\u{201d} ({unmatched_n} unmatched).")
    };
    store.emit_finished(svc, !halted, msg);
}

pub(super) async fn run_spotify_account_sync(full: bool, silent_if_empty: bool, store: &SpotifyStore, svc: &SyncServices) {
    let sync_store = SyncStore::Spotify(store.clone());
    let cfg = store.config();
    if !silent_if_empty {
        sync_store.emit_progress(svc, "Fetching Spotify library...".into(), 0, 0, 0, 0);
    }

    if let Err(msg) = spotify::ensure_session_token(&svc.innertube.http, store).await {
        sync_store.emit_snapshot(svc);
        sync_store.emit_finished(svc, false, msg);
        return;
    }

    let mut undo = UndoBatch::default();
    let mut all_unmatched = Vec::new();
    let mut newly_added_songs: Vec<SongItem> = Vec::new();
    let mut total_matched = 0usize;
    let mut playlists_updated = 0usize;
    let mut halted = false;

    if cfg.sync_liked {
        let known = store.known_source_ids();
        match spotify::fetch_liked_tracks_session(&svc.innertube.http, store, &known, !full).await {
            Ok(tracks) => {
                let tracks: Vec<SpotifyTrack> = tracks.into_iter().filter(|t| !cfg.is_track_excluded(&t.source_id)).collect();
                if !tracks.is_empty() {
                    let (matched, miss, stop) = match_sync_tracks(sync_store.liked_stage(), tracks, None, &sync_store, svc).await;
                    halted |= stop;
                    total_matched += matched.len();
                    all_unmatched.extend(miss);
                    if !matched.is_empty() {
                        let new_ids = svc.library.like_songs_batch(matched.clone()).await;
                        let new_set: std::collections::HashSet<&str> = new_ids.iter().map(String::as_str).collect();
                        newly_added_songs.extend(matched.into_iter().filter(|s| new_set.contains(s.id.as_str())));
                        let has_new = !new_ids.is_empty();
                        undo.liked_ids = new_ids;
                        // publish immediately so Liked Songs updates live across Library, Home, and any open view
                        if has_new {
                            let _ = svc.lib_outgoing.send(LibraryReply::Snapshot(svc.library.snapshot().await));
                            (svc.wake)();
                        }
                    }
                }
            }
            Err(msg) => {
                sync_store.emit_finished(svc, false, msg);
                return;
            }
        }
    }

    if cfg.sync_playlists && !halted {
        match spotify::fetch_playlists_session(&svc.innertube.http, store).await {
            Ok(playlists) => {
                store.set_cached_playlists(playlists.clone());
                sync_store.emit_snapshot(svc);
                (svc.wake)();
                let lib_snap = svc.library.snapshot().await;
                for pl in playlists {
                    if halted {
                        break;
                    }
                    if !cfg.is_playlist_selected(&pl.id) {
                        continue;
                    }
                    let existing = store.playlist_entry(&pl.id);
                    let existing_local = existing
                        .as_ref()
                        .and_then(|e| lib_snap.playlists.iter().find(|lp| lp.id == e.local_playlist_id).cloned());
                    let existing_local_alive = existing_local.is_some();
                    // skip unchanged playlists completely (0 track requests, 0 YouTube searches), while still backfilling missing covers
                    if !full && existing_local_alive && existing.as_ref().is_some_and(|e| !pl.snapshot_id.is_empty() && e.snapshot_id == pl.snapshot_id) {
                        let e = existing.as_ref().unwrap();
                        let prev_cover = e.cover_url.clone();
                        let updated_cover = sync_playlist_cover(
                            &svc.innertube.http,
                            &svc.library,
                            &e.local_playlist_id,
                            pl.cover_url.as_deref(),
                            existing_local.as_ref().and_then(|p| p.cover.as_deref()),
                            prev_cover.as_deref(),
                        )
                        .await;
                        if updated_cover != prev_cover {
                            sync_store.put_playlist(e.spotify_id.clone(), e.local_playlist_id.clone(), e.name.clone(), e.snapshot_id.clone(), updated_cover);
                            let _ = svc.lib_outgoing.send(LibraryReply::Snapshot(svc.library.snapshot().await));
                            (svc.wake)();
                        }
                        continue;
                    }
                    let Ok(tracks) = spotify::fetch_playlist_tracks_session(&svc.innertube.http, store, &pl.id).await else {
                        continue;
                    };
                    let tracks: Vec<SpotifyTrack> = tracks.into_iter().filter(|t| !cfg.is_track_excluded(&t.source_id)).collect();
                    if tracks.is_empty() {
                        continue;
                    }
                    let local_id = if existing_local_alive {
                        existing.as_ref().unwrap().local_playlist_id.clone()
                    } else {
                        spotify::new_playlist_id()
                    };
                    let stage = format!("Matching {}...", pl.name);
                    let (matched, miss, stop) = match_sync_tracks(&stage, tracks, Some(local_id.clone()), &sync_store, svc).await;
                    halted |= stop;
                    total_matched += matched.len();
                    all_unmatched.extend(miss);
                    if !matched.is_empty() {
                        if !existing_local_alive {
                            svc.library
                                .create_playlist_with_source(
                                    local_id.clone(),
                                    pl.name.clone(),
                                    Some("Synced from Spotify".into()),
                                    None,
                                    Some(natki_core::library::PlaylistSource::Spotify),
                                )
                                .await;
                            undo.created_playlist_ids.push(local_id.clone());
                        }
                        let added_ids = svc.library.add_all_to_playlist_returning_new(matched.clone(), &local_id).await;
                        let new_set: std::collections::HashSet<&str> = added_ids.iter().map(String::as_str).collect();
                        newly_added_songs.extend(matched.into_iter().filter(|s| new_set.contains(s.id.as_str())));
                        if existing_local_alive && !added_ids.is_empty() {
                            undo.added_to_playlists.push((local_id.clone(), added_ids));
                        }
                        let synced_cover = sync_playlist_cover(
                            &svc.innertube.http,
                            &svc.library,
                            &local_id,
                            pl.cover_url.as_deref(),
                            existing_local.as_ref().and_then(|p| p.cover.as_deref()),
                            existing.as_ref().and_then(|e| e.cover_url.as_deref()),
                        )
                        .await;
                        sync_store.put_playlist(pl.id, local_id, pl.name, pl.snapshot_id, synced_cover);
                        playlists_updated += 1;
                        // publish each playlist right after saving so users can play it immediately while remaining playlists sync
                        let _ = svc.lib_outgoing.send(LibraryReply::Snapshot(svc.library.snapshot().await));
                        (svc.wake)();
                    }
                }
            }
            Err(msg) => {
                sync_store.emit_finished(svc, false, msg);
                return;
            }
        }
    }

    let added_total = newly_added_songs.len();
    svc.shared_matches.flush();
    let unmatched_n = all_unmatched.len();
    if added_total > 0 || !undo.created_playlist_ids.is_empty() {
        let _ = svc.lib_outgoing.send(LibraryReply::Snapshot(svc.library.snapshot().await));
    }
    sync_store.record_sync_result(all_unmatched, Some(undo));
    sync_store.emit_snapshot(svc);

    maybe_auto_download_synced(newly_added_songs, &sync_store, svc).await;

    if silent_if_empty && added_total == 0 && unmatched_n == 0 {
        return;
    }
    let msg = if halted {
        format!("Spotify sync paused by YouTube. Saved {total_matched} matched songs — wait 1–2 min and sync again to continue ({unmatched_n} unmatched).")
    } else if added_total == 0 && playlists_updated == 0 {
        format!("Spotify is up to date ({total_matched} checked, {unmatched_n} unmatched).")
    } else {
        format!("Synced Spotify: {added_total} new songs, {playlists_updated} playlists updated, {unmatched_n} unmatched.")
    };
    sync_store.emit_finished(svc, !halted, msg);
}

pub(super) async fn apple_webview_connect(
    http: &reqwest::Client,
    store: &AppleMusicStore,
    outgoing: &mpsc::Sender<Reply>,
    wake: &Wake,
) -> Result<String, String> {
    let json = sign_in_window("Apple Music", crate::apple_music_webview::LOGIN_FLAG, "apple_music").await?;
    let capture: apple_music::AppleSessionCapture = serde_json::from_str(&json).map_err(|_| "Couldn't read captured Apple Music session.".to_string())?;
    if capture.music_user_token.as_deref().is_none_or(|t| t.trim().len() < 16) {
        return Err("No Apple Music session was captured. Please try signing in again.".into());
    }
    store.set_web_session(capture, None);
    let _ = outgoing.send(Reply::AppleMusic(AppleMusicNews::Connecting(false)));
    let _ = outgoing.send(Reply::AppleMusic(AppleMusicNews::Snapshot(store.snapshot())));
    wake();

    let name = apple_music::verify_session(http, store).await?;
    let playlists = apple_music::fetch_playlists_session(http, store).await;
    if let Ok(ref list) = playlists {
        store.set_cached_playlists(list.clone());
        let _ = outgoing.send(Reply::AppleMusic(AppleMusicNews::Snapshot(store.snapshot())));
    }
    let _ = outgoing.send(Reply::AppleMusic(AppleMusicNews::RemotePlaylists(playlists)));
    wake();
    Ok(name)
}

pub(super) async fn run_apple_account_sync(full: bool, silent_if_empty: bool, store: &AppleMusicStore, svc: &SyncServices) {
    let sync_store = SyncStore::AppleMusic(store.clone());
    let cfg = store.config();
    if !silent_if_empty {
        sync_store.emit_progress(svc, "Fetching Apple Music library...".into(), 0, 0, 0, 0);
    }

    let mut undo = UndoBatch::default();
    let mut all_unmatched = Vec::new();
    let mut newly_added_songs: Vec<SongItem> = Vec::new();
    let mut total_matched = 0usize;
    let mut playlists_updated = 0usize;
    let mut halted = false;

    if cfg.sync_library_songs {
        let known = store.known_source_ids();
        match apple_music::fetch_library_songs_session(&svc.innertube.http, store, &known, !full).await {
            Ok(tracks) => {
                let tracks: Vec<AppleMusicTrack> = tracks.into_iter().filter(|t| !cfg.is_track_excluded(&t.source_id)).collect();
                if !tracks.is_empty() {
                    let (matched, miss, stop) = match_sync_tracks(sync_store.liked_stage(), tracks, None, &sync_store, svc).await;
                    halted |= stop;
                    total_matched += matched.len();
                    all_unmatched.extend(miss);
                    if !matched.is_empty() {
                        let new_ids = svc.library.like_songs_batch(matched.clone()).await;
                        let new_set: std::collections::HashSet<&str> = new_ids.iter().map(String::as_str).collect();
                        newly_added_songs.extend(matched.into_iter().filter(|s| new_set.contains(s.id.as_str())));
                        let has_new = !new_ids.is_empty();
                        undo.liked_ids = new_ids;
                        if has_new {
                            let _ = svc.lib_outgoing.send(LibraryReply::Snapshot(svc.library.snapshot().await));
                            (svc.wake)();
                        }
                    }
                }
            }
            Err(msg) => {
                sync_store.emit_snapshot(svc);
                sync_store.emit_finished(svc, false, msg);
                return;
            }
        }
    }

    if cfg.sync_playlists && !halted {
        match apple_music::fetch_playlists_session(&svc.innertube.http, store).await {
            Ok(playlists) => {
                store.set_cached_playlists(playlists.clone());
                sync_store.emit_snapshot(svc);
                (svc.wake)();
                let lib_snap = svc.library.snapshot().await;
                for pl in playlists {
                    if halted {
                        break;
                    }
                    if !cfg.is_playlist_selected(&pl.id) {
                        continue;
                    }
                    let existing = store.playlist_entry(&pl.id);
                    let existing_local = existing
                        .as_ref()
                        .and_then(|e| lib_snap.playlists.iter().find(|lp| lp.id == e.local_playlist_id).cloned());
                    let existing_local_alive = existing_local.is_some();
                    if !full && existing_local_alive && existing.as_ref().is_some_and(|e| !pl.snapshot_id.is_empty() && e.snapshot_id == pl.snapshot_id) {
                        let e = existing.as_ref().unwrap();
                        let prev_cover = e.cover_url.clone();
                        let updated_cover = sync_playlist_cover(
                            &svc.innertube.http,
                            &svc.library,
                            &e.local_playlist_id,
                            pl.cover_url.as_deref(),
                            existing_local.as_ref().and_then(|p| p.cover.as_deref()),
                            prev_cover.as_deref(),
                        )
                        .await;
                        if updated_cover != prev_cover {
                            sync_store.put_playlist(e.apple_id.clone(), e.local_playlist_id.clone(), e.name.clone(), e.snapshot_id.clone(), updated_cover);
                            let _ = svc.lib_outgoing.send(LibraryReply::Snapshot(svc.library.snapshot().await));
                            (svc.wake)();
                        }
                        continue;
                    }
                    let Ok(tracks) = apple_music::fetch_playlist_tracks_session(&svc.innertube.http, store, &pl.id).await else {
                        continue;
                    };
                    let tracks: Vec<AppleMusicTrack> = tracks.into_iter().filter(|t| !cfg.is_track_excluded(&t.source_id)).collect();
                    if tracks.is_empty() {
                        continue;
                    }
                    let local_id = if existing_local_alive {
                        existing.as_ref().unwrap().local_playlist_id.clone()
                    } else {
                        apple_music::new_playlist_id()
                    };
                    let stage = format!("Matching {}...", pl.name);
                    let (matched, miss, stop) = match_sync_tracks(&stage, tracks, Some(local_id.clone()), &sync_store, svc).await;
                    halted |= stop;
                    total_matched += matched.len();
                    all_unmatched.extend(miss);
                    if !matched.is_empty() {
                        if !existing_local_alive {
                            svc.library
                                .create_playlist_with_source(
                                    local_id.clone(),
                                    pl.name.clone(),
                                    Some("Synced from Apple Music".into()),
                                    None,
                                    Some(natki_core::library::PlaylistSource::AppleMusic),
                                )
                                .await;
                            undo.created_playlist_ids.push(local_id.clone());
                        }
                        let added_ids = svc.library.add_all_to_playlist_returning_new(matched.clone(), &local_id).await;
                        let new_set: std::collections::HashSet<&str> = added_ids.iter().map(String::as_str).collect();
                        newly_added_songs.extend(matched.into_iter().filter(|s| new_set.contains(s.id.as_str())));
                        if existing_local_alive && !added_ids.is_empty() {
                            undo.added_to_playlists.push((local_id.clone(), added_ids));
                        }
                        let synced_cover = sync_playlist_cover(
                            &svc.innertube.http,
                            &svc.library,
                            &local_id,
                            pl.cover_url.as_deref(),
                            existing_local.as_ref().and_then(|p| p.cover.as_deref()),
                            existing.as_ref().and_then(|e| e.cover_url.as_deref()),
                        )
                        .await;
                        sync_store.put_playlist(pl.id, local_id, pl.name, pl.snapshot_id, synced_cover);
                        playlists_updated += 1;
                        let _ = svc.lib_outgoing.send(LibraryReply::Snapshot(svc.library.snapshot().await));
                        sync_store.emit_snapshot(svc);
                        (svc.wake)();
                    }
                }
            }
            Err(msg) => {
                sync_store.emit_snapshot(svc);
                sync_store.emit_finished(svc, false, msg);
                return;
            }
        }
    }

    let added_total = newly_added_songs.len();
    svc.shared_matches.flush();
    let unmatched_n = all_unmatched.len();
    if added_total > 0 || !undo.created_playlist_ids.is_empty() {
        let _ = svc.lib_outgoing.send(LibraryReply::Snapshot(svc.library.snapshot().await));
    }
    sync_store.record_sync_result(all_unmatched, Some(undo));
    sync_store.emit_snapshot(svc);

    maybe_auto_download_synced(newly_added_songs, &sync_store, svc).await;

    if silent_if_empty && added_total == 0 && unmatched_n == 0 {
        return;
    }
    let msg = if halted {
        format!("Apple Music sync paused by YouTube. Saved {total_matched} matched songs — wait 1–2 min and sync again to continue ({unmatched_n} unmatched).")
    } else if added_total == 0 && playlists_updated == 0 {
        format!("Apple Music is up to date ({total_matched} checked, {unmatched_n} unmatched).")
    } else {
        format!("Synced Apple Music: {added_total} new songs, {playlists_updated} playlists updated, {unmatched_n} unmatched.")
    };
    sync_store.emit_finished(svc, !halted, msg);
}

pub(super) async fn ytmusic_webview_connect(
    http: &reqwest::Client,
    store: &YouTubeMusicStore,
    outgoing: &mpsc::Sender<Reply>,
    wake: &Wake,
) -> Result<String, String> {
    let json = sign_in_window("YouTube Music", crate::ytmusic_webview::LOGIN_FLAG, "ytmusic").await?;
    let capture: youtube_music::YtMusicSessionCapture = serde_json::from_str(&json).map_err(|_| "Couldn't read captured YouTube Music session.".to_string())?;
    if capture.cookie.as_deref().is_none_or(|c| youtube_music::extract_sapisid(c).is_none()) {
        return Err("No YouTube Music session was captured. Please try signing in again.".into());
    }
    store.set_web_session(capture, None);
    let _ = outgoing.send(Reply::YouTubeMusic(YouTubeMusicNews::Connecting(false)));
    let _ = outgoing.send(Reply::YouTubeMusic(YouTubeMusicNews::Snapshot(store.snapshot())));
    wake();

    let name = youtube_music::verify_session(http, store).await?;
    let playlists = youtube_music::fetch_playlists_session(http, store).await;
    if let Ok(ref list) = playlists {
        store.set_cached_playlists(list.clone());
        let _ = outgoing.send(Reply::YouTubeMusic(YouTubeMusicNews::Snapshot(store.snapshot())));
    }
    let _ = outgoing.send(Reply::YouTubeMusic(YouTubeMusicNews::RemotePlaylists(playlists)));
    wake();
    Ok(name)
}

pub(super) async fn run_ytmusic_account_sync(full: bool, silent_if_empty: bool, store: &YouTubeMusicStore, svc: &SyncServices) {
    let cfg = store.config();
    let emit_prog = |stage: String, done: usize, total: usize, matched: usize| {
        let _ = svc.outgoing.send(Reply::YouTubeMusic(YouTubeMusicNews::Progress {
            stage,
            done,
            total,
            matched,
            unmatched: 0,
        }));
        (svc.wake)();
    };
    if !silent_if_empty {
        emit_prog("Fetching YouTube Music library...".into(), 0, 0, 0);
    }

    let mut undo = UndoBatch::default();
    let mut newly_added_songs: Vec<SongItem> = Vec::new();
    let mut total_checked = 0usize;
    let mut playlists_updated = 0usize;
    let mut covers_updated = 0usize;

    if cfg.sync_liked {
        if !silent_if_empty {
            emit_prog("Syncing liked songs...".into(), 0, 0, total_checked);
        }
        match youtube_music::fetch_liked_songs_session(&svc.innertube.http, store).await {
            Ok(songs) => {
                let songs: Vec<SongItem> = songs
                    .into_iter()
                    .filter(|s| !cfg.is_track_excluded(&format!("ytm:{}", s.id)))
                    .collect();
                total_checked += songs.len();
                if !songs.is_empty() {
                    for s in &songs {
                        svc.shared_matches.seed_ytm_song(s);
                    }
                    let new_ids = svc.library.like_songs_batch(songs.clone()).await;
                    let new_set: std::collections::HashSet<&str> = new_ids.iter().map(String::as_str).collect();
                    newly_added_songs.extend(songs.into_iter().filter(|s| new_set.contains(s.id.as_str())));
                    let has_new = !new_ids.is_empty();
                    undo.liked_ids = new_ids;
                    if has_new {
                        let _ = svc.lib_outgoing.send(LibraryReply::Snapshot(svc.library.snapshot().await));
                        (svc.wake)();
                    }
                }
            }
            Err(msg) => {
                let _ = svc.outgoing.send(Reply::YouTubeMusic(YouTubeMusicNews::Snapshot(store.snapshot())));
                let _ = svc.outgoing.send(Reply::YouTubeMusic(YouTubeMusicNews::Finished { ok: false, message: msg }));
                (svc.wake)();
                return;
            }
        }
    }

    if cfg.sync_playlists {
        match youtube_music::fetch_playlists_session(&svc.innertube.http, store).await {
            Ok(playlists) => {
                store.set_cached_playlists(playlists.clone());
                let _ = svc.outgoing.send(Reply::YouTubeMusic(YouTubeMusicNews::Snapshot(store.snapshot())));
                (svc.wake)();
                let lib_snap = svc.library.snapshot().await;
                let selected: Vec<_> = playlists.into_iter().filter(|pl| cfg.is_playlist_selected(&pl.id)).collect();
                let pl_total = selected.len();
                for (idx, pl) in selected.into_iter().enumerate() {
                    let existing = store.playlist_entry(&pl.id);
                    let existing_local = existing
                        .as_ref()
                        .and_then(|e| lib_snap.playlists.iter().find(|lp| lp.id == e.local_playlist_id).cloned());
                    let existing_local_alive = existing_local.is_some();
                    if !full && existing_local_alive && existing.as_ref().is_some_and(|e| !pl.snapshot_id.is_empty() && e.snapshot_id == pl.snapshot_id) {
                        let e = existing.as_ref().unwrap();
                        let prev_cover = e.cover_url.clone();
                        let updated_cover = sync_playlist_cover(
                            &svc.innertube.http,
                            &svc.library,
                            &e.local_playlist_id,
                            pl.cover_url.as_deref(),
                            existing_local.as_ref().and_then(|p| p.cover.as_deref()),
                            prev_cover.as_deref(),
                        )
                        .await;
                        if updated_cover != prev_cover {
                            store.put_playlist(SyncedYtMusicPlaylist {
                                cover_url: updated_cover,
                                last_synced_at: YouTubeMusicStore::now_unix(),
                                ..e.clone()
                            });
                            covers_updated += 1;
                            let _ = svc.lib_outgoing.send(LibraryReply::Snapshot(svc.library.snapshot().await));
                            (svc.wake)();
                        }
                        emit_prog(format!("Checking {}...", pl.name), idx + 1, pl_total, total_checked);
                        continue;
                    }
                    emit_prog(format!("Syncing {}...", pl.name), idx, pl_total, total_checked);
                    let Ok(songs) = youtube_music::fetch_playlist_tracks_session(&svc.innertube.http, store, &pl.id).await else {
                        continue;
                    };
                    let songs: Vec<SongItem> = songs
                        .into_iter()
                        .filter(|s| !cfg.is_track_excluded(&format!("ytm:{}", s.id)))
                        .collect();
                    if songs.is_empty() {
                        continue;
                    }
                    if !songs.is_empty() {
                        for s in &songs {
                            svc.shared_matches.seed_ytm_song(s);
                        }
                    }
                    total_checked += songs.len();
                    let local_id = if existing_local_alive {
                        existing.as_ref().unwrap().local_playlist_id.clone()
                    } else {
                        youtube_music::new_playlist_id()
                    };
                    if !existing_local_alive {
                        svc.library
                            .create_playlist_with_source(
                                local_id.clone(),
                                pl.name.clone(),
                                Some("Synced from YouTube Music".into()),
                                None,
                                Some(natki_core::library::PlaylistSource::YoutubeMusic),
                            )
                            .await;
                        undo.created_playlist_ids.push(local_id.clone());
                    }
                    let added_ids = svc.library.add_all_to_playlist_returning_new(songs.clone(), &local_id).await;
                    let new_set: std::collections::HashSet<&str> = added_ids.iter().map(String::as_str).collect();
                    newly_added_songs.extend(songs.into_iter().filter(|s| new_set.contains(s.id.as_str())));
                    if existing_local_alive && !added_ids.is_empty() {
                        undo.added_to_playlists.push((local_id.clone(), added_ids));
                    }
                    let synced_cover = sync_playlist_cover(
                        &svc.innertube.http,
                        &svc.library,
                        &local_id,
                        pl.cover_url.as_deref(),
                        existing_local.as_ref().and_then(|p| p.cover.as_deref()),
                        existing.as_ref().and_then(|e| e.cover_url.as_deref()),
                    )
                    .await;
                    store.put_playlist(SyncedYtMusicPlaylist {
                        playlist_id: pl.id,
                        local_playlist_id: local_id,
                        name: pl.name,
                        snapshot_id: pl.snapshot_id,
                        cover_url: synced_cover,
                        last_synced_at: YouTubeMusicStore::now_unix(),
                    });
                    playlists_updated += 1;
                    let _ = svc.lib_outgoing.send(LibraryReply::Snapshot(svc.library.snapshot().await));
                    let _ = svc.outgoing.send(Reply::YouTubeMusic(YouTubeMusicNews::Snapshot(store.snapshot())));
                    emit_prog("Syncing YouTube Music playlists...".into(), idx + 1, pl_total, total_checked);
                }
            }
            Err(msg) => {
                let _ = svc.outgoing.send(Reply::YouTubeMusic(YouTubeMusicNews::Snapshot(store.snapshot())));
                let _ = svc.outgoing.send(Reply::YouTubeMusic(YouTubeMusicNews::Finished { ok: false, message: msg }));
                (svc.wake)();
                return;
            }
        }
    }

    let added_total = newly_added_songs.len();
    svc.shared_matches.flush();
    if added_total > 0 || covers_updated > 0 || !undo.created_playlist_ids.is_empty() {
        let _ = svc.lib_outgoing.send(LibraryReply::Snapshot(svc.library.snapshot().await));
    }
    store.record_sync_result(added_total, Some(undo), YouTubeMusicStore::now_unix());
    let _ = svc.outgoing.send(Reply::YouTubeMusic(YouTubeMusicNews::Snapshot(store.snapshot())));
    (svc.wake)();

    if cfg.auto_download_synced {
        maybe_auto_download_songs(newly_added_songs, svc).await;
    }

    if silent_if_empty && added_total == 0 && covers_updated == 0 {
        return;
    }
    let msg = if added_total == 0 && playlists_updated == 0 && covers_updated == 0 {
        format!("YouTube Music is up to date ({total_checked} checked).")
    } else {
        format!("Synced YouTube Music: {added_total} new songs, {playlists_updated} playlists updated.")
    };
    let _ = svc.outgoing.send(Reply::YouTubeMusic(YouTubeMusicNews::Finished { ok: true, message: msg }));
    (svc.wake)();
}


// upgrades Apple Music's picker thumbnail URL to match the 720px square cover target
pub(super) fn upgrade_sync_cover_url(url: &str) -> String {
    if url.contains("mzstatic.com/") && url.contains("/256x256cc.jpg") {
        url.replace("/256x256cc.jpg", "/720x720cc.jpg")
    } else {
        url.to_string()
    }
}

// applies a synced cover only when the playlist has none yet or already uses a managed sync.* cover
pub(super) fn should_apply_synced_cover(
    covers_dir: &Path,
    existing_local_cover: Option<&str>,
    previous_synced_url: Option<&str>,
    new_url: &str,
) -> bool {
    let trimmed = new_url.trim();
    if !(trimmed.starts_with("https://") || trimmed.starts_with("http://")) {
        return false;
    }
    let Some(existing) = existing_local_cover.map(str::trim).filter(|s| !s.is_empty()) else {
        return true;
    };
    let path = Path::new(existing);
    let is_managed_sync = path.parent() == Some(covers_dir)
        && path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("sync."));
    if !is_managed_sync {
        return false;
    }
    previous_synced_url.map(str::trim) != Some(trimmed) || !path.exists()
}

pub(super) const MAX_SYNC_COVER_BYTES: usize = 10 * 1024 * 1024;

pub(super) async fn sync_playlist_cover(
    http: &reqwest::Client,
    library: &Library,
    local_id: &str,
    cover_url: Option<&str>,
    existing_local_cover: Option<&str>,
    previous_synced_url: Option<&str>,
) -> Option<String> {
    let Some(raw_url) = cover_url.map(str::trim).filter(|s| !s.is_empty()) else {
        return previous_synced_url.map(str::to_string);
    };
    let covers_dir = library.covers_dir();
    if !should_apply_synced_cover(&covers_dir, existing_local_cover, previous_synced_url, raw_url) {
        return previous_synced_url.map(str::to_string);
    }
    let fetch_url = upgrade_sync_cover_url(raw_url);
    let resp = match http.get(&fetch_url).timeout(Duration::from_secs(15)).send().await {
        Ok(r) if r.status().is_success() => r,
        Ok(r) => {
            crate::diag::log(&format!("playlist cover download failed ({}) for {local_id}", r.status().as_u16()));
            return previous_synced_url.map(str::to_string);
        }
        Err(e) => {
            crate::diag::log(&format!("playlist cover download error for {local_id}: {e}"));
            return previous_synced_url.map(str::to_string);
        }
    };
    if resp.content_length().is_some_and(|len| len > MAX_SYNC_COVER_BYTES as u64) {
        return previous_synced_url.map(str::to_string);
    }
    let Ok(bytes) = resp.bytes().await else {
        return previous_synced_url.map(str::to_string);
    };
    if bytes.is_empty() || bytes.len() > MAX_SYNC_COVER_BYTES {
        return previous_synced_url.map(str::to_string);
    }
    let pid = local_id.to_string();
    let dir_for_save = covers_dir.clone();
    let saved = tokio::task::spawn_blocking(move || save_cover_bytes(&dir_for_save, &pid, "sync", &bytes))
        .await
        .ok()
        .and_then(Result::ok);
    let Some(path) = saved else {
        return previous_synced_url.map(str::to_string);
    };
    library.set_playlist_cover(local_id, Some(path)).await;
    Some(raw_url.to_string())
}

pub(super) const RELEASE_STARTUP_DELAY: Duration = Duration::from_secs(20);
pub(super) const RELEASE_TICK_INTERVAL: Duration = Duration::from_secs(3600);
const RELEASE_AUTO_COOLDOWN_MS: i64 = 6 * 60 * 60 * 1000;
const RELEASE_AUTO_BATCH: usize = 12;
const RELEASE_MANUAL_BATCH: usize = 24;
const RELEASE_PACING_BASE_MS: u64 = 650;
const RELEASE_PACING_JITTER_MS: u64 = 350;

fn release_pacing_delay(step: usize) -> Duration {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as u64)
        .unwrap_or(0);
    let mix = nanos.wrapping_add((step as u64).wrapping_mul(97));
    Duration::from_millis(RELEASE_PACING_BASE_MS + (mix % RELEASE_PACING_JITTER_MS))
}

pub(super) async fn run_release_radar_pass(manual: bool, ctx: &Ctx) {
    let Ctx { innertube, library, release_check_lock, outgoing, lib_outgoing, wake, .. } = ctx;
    let Ok(_guard) = release_check_lock.try_lock() else {
        return;
    };
    if innertube.bot_cooldown_remaining().is_some() {
        if manual {
            let _ = outgoing.send(Reply::Toast("YouTube is rate-limiting right now. Try again later.".into()));
            wake();
        }
        return;
    }
    let cooldown = if manual { 0 } else { RELEASE_AUTO_COOLDOWN_MS };
    let limit = if manual { RELEASE_MANUAL_BATCH } else { RELEASE_AUTO_BATCH };
    let due = library.due_release_check_artists(cooldown, limit).await;
    if due.is_empty() {
        if manual {
            let has_any = !library.snapshot().await.followed_artists.is_empty();
            let msg = if has_any {
                "All followed artists are up to date."
            } else {
                "Follow artists first to check for new releases."
            };
            let _ = outgoing.send(Reply::Toast(msg.into()));
            wake();
        }
        return;
    }

    if manual {
        let _ = outgoing.send(Reply::ReleaseCheckBusy(true));
        wake();
    }

    let mut any_changed = false;
    let mut new_artists: Vec<String> = Vec::new();
    for (idx, artist) in due.iter().enumerate() {
        if idx > 0 {
            tokio::time::sleep(release_pacing_delay(idx)).await;
        }
        if innertube.bot_cooldown_remaining().is_some() {
            if manual {
                let _ = outgoing.send(Reply::Toast("YouTube is rate-limiting right now. Try again later.".into()));
            }
            break;
        }
        match innertube.artist(&artist.id).await {
            Ok(page) => {
                let meta_changed = library
                    .update_followed_artist_meta(
                        &artist.id,
                        Some(page.artist.title.clone()),
                        page.artist.thumbnail.clone(),
                        page.subscribers.clone(),
                    )
                    .await;
                let rel = page
                    .latest_release()
                    .map(|a| ArtistRelease::from_album(a, Library::now_ms()));
                let (rel_changed, newly_unseen) = library.record_artist_release(&artist.id, rel, false).await;
                if meta_changed || rel_changed {
                    any_changed = true;
                }
                if newly_unseen {
                    new_artists.push(artist.name.clone());
                }
            }
            Err(err) => {
                if InnerTube::is_bot_check_error(&err) {
                    crate::diag::log("[release-radar] stopped early on bot check");
                    if manual {
                        let _ = outgoing.send(Reply::Toast("YouTube is rate-limiting right now. Try again later.".into()));
                    }
                    break;
                }
                crate::diag::log(&format!("[release-radar] {} failed: {err}", artist.id));
            }
        }
    }

    if any_changed {
        let _ = lib_outgoing.send(LibraryReply::Snapshot(library.snapshot().await));
    }
    if manual {
        let _ = outgoing.send(Reply::ReleaseCheckBusy(false));
    }
    if new_artists.len() == 1 {
        let _ = outgoing.send(Reply::Toast(format!("New release from {}.", new_artists[0])));
    } else if new_artists.len() > 1 {
        let _ = outgoing.send(Reply::Toast(format!("{} new releases from artists you follow.", new_artists.len())));
    } else if manual {
        let _ = outgoing.send(Reply::Toast("All followed artists are up to date.".into()));
    }
    wake();
}

pub(super) async fn run_ytmusic_artist_import(store: &YouTubeMusicStore, svc: &SyncServices) {
    let _ = svc.outgoing.send(Reply::YouTubeMusic(YouTubeMusicNews::ImportingArtists(true)));
    (svc.wake)();
    let res = youtube_music::fetch_subscribed_artists_session(&svc.innertube.yt_http(), store).await;
    match res {
        Ok(list) => {
            let total = list.len();
            let batch: Vec<(String, String, Option<String>, Option<String>)> = list
                .into_iter()
                .map(|a| (a.id, a.title, a.thumbnail, a.subtitle))
                .collect();
            let added = svc.library.follow_artists_batch(batch).await;
            if added > 0 {
                let _ = svc.lib_outgoing.send(LibraryReply::Snapshot(svc.library.snapshot().await));
            }
            let msg = if total == 0 {
                "No subscribed artists found on YouTube Music.".to_string()
            } else if added == 0 {
                format!("All {total} YouTube Music artists are already followed.")
            } else if added == 1 {
                "Imported 1 artist from YouTube Music.".to_string()
            } else {
                format!("Imported {added} artists from YouTube Music.")
            };
            let _ = svc.outgoing.send(Reply::Toast(msg));
        }
        Err(err) => {
            let _ = svc.outgoing.send(Reply::Toast(err));
        }
    }
    let _ = svc.outgoing.send(Reply::YouTubeMusic(YouTubeMusicNews::ImportingArtists(false)));
    (svc.wake)();
}

fn pick_best_yt_artist(
    items: &[YTItem],
    target_name: &str,
    fallback_cover: Option<&str>,
) -> Option<(String, String, Option<String>, Option<String>)> {
    let target_folded = natki_core::youtube::search::fold_phrase(target_name);
    let mut best: Option<(i32, &natki_core::youtube::models::ArtistItem)> = None;
    for item in items {
        let YTItem::Artist(a) = item else { continue };
        if !a.id.starts_with("UC") {
            continue;
        }
        let cand_folded = natki_core::youtube::search::fold_phrase(&a.title);
        let score = if !target_folded.is_empty() && cand_folded == target_folded {
            3
        } else if !target_folded.is_empty()
            && (cand_folded.contains(&target_folded) || target_folded.contains(&cand_folded))
        {
            2
        } else {
            1
        };
        if best.is_none_or(|(bs, _)| score > bs) {
            best = Some((score, a));
        }
    }
    best.map(|(_, a)| {
        let thumb = a
            .thumbnail
            .clone()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| fallback_cover.map(str::to_string));
        (a.id.clone(), a.title.clone(), thumb, a.subtitle.clone())
    })
}

pub(super) async fn run_spotify_artist_import(store: &SpotifyStore, svc: &SyncServices) {
    let _ = svc.outgoing.send(Reply::Spotify(SpotifyNews::ImportingArtists(true)));
    (svc.wake)();
    let res = spotify::fetch_followed_artists_session(&svc.innertube.http, store).await;
    match res {
        Ok(list) => {
            let total = list.len();
            if total == 0 {
                let _ = svc.outgoing.send(Reply::Toast("No followed artists found on Spotify.".into()));
                let _ = svc.outgoing.send(Reply::Spotify(SpotifyNews::ImportingArtists(false)));
                (svc.wake)();
                return;
            }
            let existing_names: HashSet<String> = svc
                .library
                .snapshot()
                .await
                .followed_artists
                .into_iter()
                .map(|a| natki_core::youtube::search::fold_phrase(&a.name))
                .collect();
            let mut batch: Vec<(String, String, Option<String>, Option<String>)> = Vec::new();
            let mut step = 0usize;
            for sp_artist in &list {
                let folded = natki_core::youtube::search::fold_phrase(&sp_artist.name);
                if !folded.is_empty() && existing_names.contains(&folded) {
                    continue;
                }
                if step > 0 {
                    tokio::time::sleep(sync_pacing_delay(step)).await;
                }
                step += 1;
                if svc.innertube.bot_cooldown_remaining().is_some() {
                    crate::diag::log("[spotify-artists] stopped early on bot cooldown");
                    break;
                }
                match svc.innertube.search(&sp_artist.name, "artists").await {
                    Ok(found) => {
                        if let Some(matched) = pick_best_yt_artist(
                            &found.items,
                            &sp_artist.name,
                            sp_artist.cover_url.as_deref(),
                        ) {
                            batch.push(matched);
                        }
                    }
                    Err(err) => {
                        if InnerTube::is_bot_check_error(&err) {
                            crate::diag::log("[spotify-artists] stopped early on bot check");
                            break;
                        }
                        crate::diag::log(&format!("[spotify-artists] search failed for {}: {err}", sp_artist.name));
                    }
                }
            }
            let added = svc.library.follow_artists_batch(batch).await;
            if added > 0 {
                let _ = svc.lib_outgoing.send(LibraryReply::Snapshot(svc.library.snapshot().await));
            }
            let msg = if added == 0 {
                format!("All {total} Spotify artists are already followed.")
            } else if added == 1 {
                "Imported 1 artist from Spotify.".to_string()
            } else {
                format!("Imported {added} artists from Spotify.")
            };
            let _ = svc.outgoing.send(Reply::Toast(msg));
        }
        Err(err) => {
            let _ = svc.outgoing.send(Reply::Toast(err));
        }
    }
    let _ = svc.outgoing.send(Reply::Spotify(SpotifyNews::ImportingArtists(false)));
    (svc.wake)();
}

