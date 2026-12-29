// Manual offline download queue, chunked writer with verification/tagging, and storage accounting.

use super::*;

pub(super) const CONSECUTIVE_FAIL_LIMIT: usize = 3;
pub(super) const BATCH_TRACK_PACING_BASE_MS: u64 = 2400;
pub(super) const BATCH_TRACK_PACING_JITTER_MS: u64 = 1000;
pub(super) const DOWNLOAD_WRITE_BATCH: usize = 256 * 1024;
pub(super) const DOWNLOAD_PROGRESS_STEP: f32 = 0.02;
pub(super) const DOWNLOAD_PROGRESS_INTERVAL: Duration = Duration::from_millis(150);

pub(super) fn batch_download_pacing() -> Duration {
    jittered_duration(BATCH_TRACK_PACING_BASE_MS, BATCH_TRACK_PACING_JITTER_MS)
}

pub(super) async fn compute_storage(library: &Library, local: &LocalMusic, offline: &OfflineStore) -> StorageStats {
    let tracks = local.all().await;
    let local_bytes: u64 = tracks.iter().map(|t| t.bytes).sum();
    let covers_bytes = dir_bytes(&library.covers_dir());
    let (manual_tracks, manual_bytes, smart_tracks, smart_bytes) = offline.split_storage_stats();
    StorageStats {
        library_bytes: library.store_size_bytes(),
        local_bytes,
        covers_bytes,
        offline_tracks: manual_tracks + smart_tracks,
        offline_bytes: manual_bytes.saturating_add(smart_bytes),
        manual_tracks,
        manual_bytes,
        smart_tracks,
        smart_bytes,
    }
}

pub(super) fn downloads_dir_from_settings(settings: &AppSettings) -> PathBuf {
    settings
        .prefs
        .pointer("/storage/downloadsDir")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(offline::default_downloads_dir)
}


pub(super) struct PartCleanupGuard {
    pub(super) paths: Vec<PathBuf>,
    pub(super) armed: bool,
}

impl PartCleanupGuard {
    pub(super) fn new(paths: Vec<PathBuf>) -> Self {
        Self { paths, armed: true }
    }

    pub(super) fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for PartCleanupGuard {
    fn drop(&mut self) {
        if self.armed {
            for p in &self.paths {
                let _ = std::fs::remove_file(p);
            }
        }
    }
}

pub(super) struct OfflineDlDeps<'a> {
    pub(super) innertube: &'a Arc<InnerTube>,
    pub(super) remote_sources: Option<&'a Arc<natki_core::sources::RemoteSources>>,
    pub(super) offline: &'a Arc<OfflineStore>,
    pub(super) library: &'a Arc<Library>,
    pub(super) local: &'a Arc<LocalMusic>,
    pub(super) sem: &'a Arc<Semaphore>,
    pub(super) active: &'a Arc<tokio::sync::Mutex<HashMap<String, AbortHandle>>>,
    pub(super) fail_streak: &'a Arc<AtomicUsize>,
    pub(super) outgoing: &'a mpsc::Sender<Reply>,
    pub(super) wake: &'a Wake,
}

fn is_downloadable_song(song: &SongItem) -> bool {
    !song.id.is_empty()
        && (song.source.is_none()
            || (song.is_remote_server() && !natki_core::sources::is_live_remote_song(song)))
}

fn ext_and_mime_for_remote(codec: &str, mime: Option<&str>) -> (&'static str, &'static str) {
    let cl = codec.trim().to_ascii_lowercase();
    let ml = mime.unwrap_or("").to_ascii_lowercase();
    if cl == "flac" || ml.contains("flac") {
        ("flac", "audio/flac")
    } else if cl == "mp3" || ml.contains("mpeg") || ml.contains("mp3") {
        ("mp3", "audio/mpeg")
    } else if cl == "opus" || ml.contains("opus") {
        if ml.contains("webm") { ("webm", "audio/webm") } else { ("ogg", "audio/ogg") }
    } else if cl == "ogg" || cl == "vorbis" || ml.contains("ogg") {
        ("ogg", "audio/ogg")
    } else if cl == "wav" || cl == "pcm" || ml.contains("wav") {
        ("wav", "audio/wav")
    } else if cl == "aiff" || cl == "aif" || ml.contains("aiff") {
        ("aiff", "audio/aiff")
    } else {
        ("m4a", "audio/mp4")
    }
}

pub(super) async fn enqueue_offline_download(
    song: SongItem,
    high_quality: bool,
    is_batch: bool,
    deps: &OfflineDlDeps<'_>,
) -> bool {
    let OfflineDlDeps {
        innertube,
        remote_sources,
        offline,
        library,
        local,
        sem,
        active,
        fail_streak,
        outgoing,
        wake,
    } = *deps;
    if !is_downloadable_song(&song) {
        return false;
    }
    if offline.is_smart(&song.id) {
        let (off, lib, loc, out, wk) = (offline.clone(), library.clone(), local.clone(), outgoing.clone(), wake.clone());
        let sid = song.id.clone();
        tokio::spawn(async move {
            if let Ok(true) = promote_smart_song_to_manual(&sid, &off).await {
                let _ = out.send(Reply::Offline(OfflineNews::Snapshot(off.snapshot())));
                let _ = out.send(Reply::Storage(compute_storage(&lib, &loc, &off).await));
                let _ = out.send(Reply::Toast("Saved permanently to Downloads.".into()));
                wk();
            }
        });
        return false;
    }
    if offline.has_ready(&song.id) {
        return false;
    }
    let mut map = active.lock().await;
    if map.contains_key(&song.id) {
        return false;
    }
    let song_id = song.id.clone();
    let _ = outgoing.send(Reply::Offline(OfflineNews::Queued {
        song_id: song_id.clone(),
        title: song.title.clone(),
        artist: song.artist_names(),
    }));
    wake();
    let is_remote = song.is_remote_server();
    if is_remote && remote_sources.is_none() {
        return false;
    }
    let (it, rem, off, lib, loc, sem, active_map, streak_counter, out, wk) = (
        innertube.clone(),
        remote_sources.cloned(),
        offline.clone(),
        library.clone(),
        local.clone(),
        sem.clone(),
        active.clone(),
        fail_streak.clone(),
        outgoing.clone(),
        wake.clone(),
    );
    let sid = song_id.clone();
    let handle = tokio::spawn(async move {
        let spec = DownloadSpec {
            song,
            high_quality,
            is_batch,
            origin: DownloadOrigin::Manual,
            silent: false,
        };
        let res = if is_remote {
            match rem {
                Some(ref rs) => download_remote_song_to_disk(spec, rs, &off, &sem, &out, &wk).await,
                None => Err("Media server downloads unavailable.".into()),
            }
        } else {
            download_song_to_disk(spec, &it, &off, &sem, &out, &wk, None).await
        };
        active_map.lock().await.remove(&sid);
        match res {
            Ok(()) => {
                streak_counter.store(0, Ordering::Release);
                let _ = out.send(Reply::Offline(OfflineNews::Finished { song_id: sid, ok: true, message: None }));
                let _ = out.send(Reply::Offline(OfflineNews::Snapshot(off.snapshot())));
                let _ = out.send(Reply::Storage(compute_storage(&lib, &loc, &off).await));
            }
            Err(msg) => {
                crate::diag::log(&format!("offline download failed for {sid}: {msg}"));
                let _ = out.send(Reply::Offline(OfflineNews::Finished {
                    song_id: sid,
                    ok: false,
                    message: if is_batch { None } else { Some(msg.clone()) },
                }));
                if is_batch && !is_remote {
                    let bot_halt = InnerTube::is_bot_check_error(&msg);
                    let streak = streak_counter.fetch_add(1, Ordering::AcqRel) + 1;
                    if bot_halt || streak >= CONSECUTIVE_FAIL_LIMIT {
                        let cancelled_ids: Vec<String> = {
                            let mut active = active_map.lock().await;
                            active
                                .drain()
                                .map(|(id, h)| {
                                    h.abort();
                                    id
                                })
                                .collect()
                        };
                        streak_counter.store(0, Ordering::Release);
                        let message = if bot_halt {
                            "Paused downloads — YouTube is checking this isn't a bot. Wait a moment, check your VPN/network, or play Offline/Local music.".into()
                        } else {
                            format!("Paused download queue after {CONSECUTIVE_FAIL_LIMIT} consecutive errors ({msg})")
                        };
                        let _ = out.send(Reply::Offline(OfflineNews::Halted { cancelled_ids, message }));
                    }
                }
            }
        }
        wk();
    });
    map.insert(song_id, handle.abort_handle());
    true
}

pub(super) async fn flush_chunk(file: std::fs::File, buf: Vec<u8>) -> Result<std::fs::File, String> {
    tokio::task::spawn_blocking(move || {
        let mut f = file;
        f.write_all(&buf).map_err(|e| format!("Disk write failed ({e})."))?;
        Ok(f)
    })
    .await
    .map_err(|e| format!("Disk writer stopped ({e})."))?
}

pub(super) struct DownloadSpec {
    pub(super) song: SongItem,
    pub(super) high_quality: bool,
    pub(super) is_batch: bool,
    pub(super) origin: DownloadOrigin,
    pub(super) silent: bool,
}


pub(super) async fn download_song_to_disk(
    spec: DownloadSpec,
    innertube: &Arc<InnerTube>,
    offline: &Arc<OfflineStore>,
    sem: &Arc<Semaphore>,
    outgoing: &mpsc::Sender<Reply>,
    wake: &Wake,
    yield_ctl: Option<&SmartYield<'_>>,
) -> Result<(), String> {
    let DownloadSpec { song, high_quality, is_batch, origin, silent } = spec;
    let is_smart = origin == DownloadOrigin::Smart;
    let _permit = sem.clone().acquire_owned().await.map_err(|_| "Download queue closed.".to_string())?;
    if is_batch && innertube.bot_cooldown_remaining().is_some() {
        return Err("YouTube is checking this isn't a bot. Wait a moment, check your VPN/network, or play Offline/Local music.".into());
    }
    let song_id = song.id.clone();
    if !silent {
        let _ = outgoing.send(Reply::Offline(OfflineNews::Progress {
            song_id: song_id.clone(),
            fraction: 0.0,
            downloaded_bytes: 0,
            total_bytes: None,
        }));
        wake();
    }
    let (effective_id, mut info) = match resolve_youtube_stream(innertube, &song, high_quality, "offline stream rejected").await {
        Ok(res) => res,
        Err(failure) => return Err(failure.message),
    };
    if info.codec != "AAC" && info.codec != "Opus" {
        return Err("This song comes in a format that can't be downloaded yet.".into());
    }
    let is_webm = info.mime_type.as_deref().is_some_and(|m| m.to_ascii_lowercase().contains("webm"));
    let (ext, mime) = if is_webm {
        ("webm", "audio/webm")
    } else {
        ("m4a", "audio/mp4")
    };
    let (final_path, part_path) = if is_smart {
        let smart_dir = offline.smart_dir();
        offline::allocate_smart_target(&smart_dir, &song_id, ext)?
    } else {
        let downloads_dir = offline.downloads_dir();
        offline::allocate_target(&downloads_dir, &song, ext)?
    };
    let tagged_path = final_path.with_extension(format!("tagged.{ext}"));
    let mut cleanup = PartCleanupGuard::new(vec![part_path.clone(), tagged_path.clone()]);

    let part_create = part_path.clone();
    let mut file = tokio::task::spawn_blocking(move || std::fs::File::create(&part_create))
        .await
        .map_err(|e| format!("Couldn't start download ({e})."))?
        .map_err(|e| format!("Couldn't create temp file ({e})."))?;

    let mut at = 0u64;
    let mut total: Option<u64> = info.content_length.filter(|&n| n > 0);
    if !silent && total.is_some() {
        let _ = outgoing.send(Reply::Offline(OfflineNews::Progress {
            song_id: song_id.clone(),
            fraction: 0.0,
            downloaded_bytes: 0,
            total_bytes: total,
        }));
        wake();
    }
    let mut refreshes = 0usize;
    let mut stalls = 0usize;
    let mut last_frac = 0.0f32;
    let mut last_emit = Instant::now();
    let mut batch = Vec::with_capacity(DOWNLOAD_WRITE_BATCH);

    loop {
        if let Some(ctl) = yield_ctl {
            if ctl.should_yield().await {
                return Err("Smart download yielded to playback or manual download.".into());
            }
        }
        let mut response = match fetch_stream_chunk(innertube, &info, at, total).await {
            ChunkFetch::Ready(r) => r,
            ChunkFetch::AlreadyComplete => break,
            ChunkFetch::Failed(reason) => {
                if refreshes < MAX_REFRESHES && info.expires_at_unix > 0 {
                    refreshes += 1;
                    let alias = (effective_id != song_id).then_some(song_id.as_str());
                    if let Ok(fresh) = refresh_chunk_stream(innertube, &effective_id, alias, high_quality, &info, at, total).await {
                        info = fresh;
                        stalls = 0;
                        continue;
                    }
                }
                crate::diag::log(&format!(
                    "[offline] dropped {effective_id} at {at}/{total:?} (client={}, reason={reason}, stalls={stalls}, refreshes={refreshes})",
                    info.client_name.unwrap_or("unknown")
                ));
                return Err("Connection dropped while downloading.".into());
            }
        };

        let from_range = content_range_total(response.headers());
        let size = from_range.or(if at == 0 { response.content_length() } else { None });
        match (total, size) {
            (None, Some(t)) => total = Some(t),
            (Some(known), Some(t)) if known != t => return Err("Stream changed mid-download.".into()),
            _ => {}
        }

        let before = at;
        let mut cut = false;
        let mut skip = if response.status().as_u16() == 200 { at as usize } else { 0 };
        loop {
            match response.chunk().await {
                Ok(Some(bytes)) => {
                    let fresh = &bytes[skip.min(bytes.len())..];
                    skip -= skip.min(bytes.len());
                    if !fresh.is_empty() {
                        at += fresh.len() as u64;
                        batch.extend_from_slice(fresh);
                        if batch.len() >= DOWNLOAD_WRITE_BATCH {
                            let to_write = std::mem::take(&mut batch);
                            file = flush_chunk(file, to_write).await?;
                        }
                        if !silent {
                            if let Some(t) = total.filter(|&n| n > 0) {
                                let frac = (at as f64 / t as f64).clamp(0.0, 0.99) as f32;
                                if frac - last_frac >= DOWNLOAD_PROGRESS_STEP || last_emit.elapsed() >= DOWNLOAD_PROGRESS_INTERVAL {
                                    last_frac = frac;
                                    last_emit = Instant::now();
                                    let _ = outgoing.send(Reply::Offline(OfflineNews::Progress {
                                        song_id: song_id.clone(),
                                        fraction: frac,
                                        downloaded_bytes: at,
                                        total_bytes: total,
                                    }));
                                    wake();
                                }
                            }
                        }
                    }
                }
                Ok(None) => break,
                Err(_) => {
                    cut = true;
                    break;
                }
            }
        }
        if !batch.is_empty() {
            let to_write = std::mem::take(&mut batch);
            file = flush_chunk(file, to_write).await?;
        }
        if total.is_none_or(|t| at >= t) && !cut {
            break;
        }
        stalls = if at > before { 0 } else { stalls + 1 };
        if stalls >= DOWNLOAD_TRIES {
            if refreshes < MAX_REFRESHES && info.expires_at_unix > 0 {
                refreshes += 1;
                let alias = (effective_id != song_id).then_some(song_id.as_str());
                if let Ok(fresh) = refresh_chunk_stream(innertube, &effective_id, alias, high_quality, &info, at, total).await {
                    info = fresh;
                    stalls = 0;
                    continue;
                }
            }
            return Err("Download stalled repeatedly.".into());
        }
    }

    if !is_smart {
        let synced = tokio::task::spawn_blocking(move || {
            let _ = file.sync_all();
        })
        .await;
        let _ = synced;
    } else {
        drop(file);
    }

    // verify downloaded audio container with symphonia before committing or tagging
    let probe_path = part_path.clone();
    let probed_dur = tokio::task::spawn_blocking(move || crate::audio::probe_file(&probe_path))
        .await
        .map_err(|e| format!("Verification task failed ({e})."))??;

    // best-effort cover download (prefer 544px so full player art stays sharp offline)
    let cover_bytes = if !song.thumbnail.is_empty() {
        let big_url = crate::images::sized_cover(&song.thumbnail, 544);
        let mut fetched = innertube
            .http
            .get(&big_url)
            .timeout(IMAGE_TIMEOUT)
            .send()
            .await
            .ok()
            .filter(|r| r.status().is_success());
        if fetched.is_none() && big_url != song.thumbnail {
            fetched = innertube
                .http
                .get(&song.thumbnail)
                .timeout(IMAGE_TIMEOUT)
                .send()
                .await
                .ok()
                .filter(|r| r.status().is_success());
        }
        match fetched {
            Some(r) => r.bytes().await.ok().map(|b| b.to_vec()),
            None => None,
        }
    } else {
        None
    };
    let cover_file = if let Some(ref bytes) = cover_bytes {
        let cover_path = offline.cover_path_for(&song_id);
        let bytes_clone = bytes.clone();
        let saved = tokio::task::spawn_blocking(move || {
            if let Some(parent) = cover_path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            if std::fs::write(&cover_path, &bytes_clone).is_ok() {
                Some(cover_path.to_string_lossy().into_owned())
            } else {
                None
            }
        })
        .await
        .ok()
        .flatten();
        saved
    } else {
        None
    };

    // Smart Downloads skips the copy+lofty-retag+second-probe pass to stay light on disk/AV; tags are embedded only on promotion to Manual
    let mut tag_embedded = false;
    let final_move = if !is_smart && !is_webm {
        let src = part_path.clone();
        let dst = tagged_path.clone();
        let song_tag = song.clone();
        let cover_tag = cover_bytes.clone();
        let ext_owned = ext.to_string();
        let ok = tokio::task::spawn_blocking(move || {
            if std::fs::copy(&src, &dst).is_err() {
                return false;
            }
            let tagged = offline::embed_tags_safe(&dst, &song_tag, cover_tag.as_deref(), &ext_owned);
            tagged && crate::audio::probe_file(&dst).is_ok()
        })
        .await
        .unwrap_or(false);
        if ok {
            tag_embedded = true;
            tagged_path.clone()
        } else {
            let _ = std::fs::remove_file(&tagged_path);
            part_path.clone()
        }
    } else {
        part_path.clone()
    };

    let move_dst = final_path.clone();
    let src_cleanup = part_path.clone();
    let (bytes, modified_ms, inode, fingerprint) = tokio::task::spawn_blocking(move || {
        std::fs::rename(&final_move, &move_dst).map_err(|e| format!("Couldn't save file ({e})."))?;
        if final_move != src_cleanup {
            let _ = std::fs::remove_file(&src_cleanup);
        }
        let (bytes, modified_ms, inode) = offline::file_meta(&move_dst).ok_or_else(|| "Saved file disappeared.".to_string())?;
        let fingerprint = offline::file_fingerprint(&move_dst);
        Ok::<_, String>((bytes, modified_ms, inode, fingerprint))
    })
    .await
    .map_err(|e| format!("Commit task failed ({e})."))??;

    let now_ts = offline::now_ms();
    let entry = OfflineEntry {
        song,
        file_path: String::new(),
        cover_file,
        mime: mime.to_string(),
        codec: info.codec,
        bytes,
        modified_ms,
        duration_secs: probed_dur.or(info.approx_duration),
        loudness_db: info.loudness_db,
        inode,
        fingerprint,
        tag_embedded,
        status: OfflineStatus::Ready,
        high_quality,
        downloaded_at: now_ts,
        origin,
        smart_added_at: is_smart.then_some(now_ts),
        last_played_at: None,
    };
    offline.upsert(entry, &final_path)?;
    cleanup.disarm();
    // polite jittered inter-track cooldown while still holding the permit so large batches don't trip youtube's bot gate
    if is_batch && !is_smart {
        tokio::time::sleep(batch_download_pacing()).await;
    }
    Ok(())
}

// Downloads a non-live remote server track into <downloads_dir>/Servers with auth headers, probe check, cover cache, and tags
async fn download_remote_song_to_disk(
    spec: DownloadSpec,
    remote_sources: &Arc<natki_core::sources::RemoteSources>,
    offline: &Arc<OfflineStore>,
    sem: &Arc<Semaphore>,
    outgoing: &mpsc::Sender<Reply>,
    wake: &Wake,
) -> Result<(), String> {
    let DownloadSpec { song, high_quality, .. } = spec;
    let _permit = sem.clone().acquire_owned().await.map_err(|_| "Download queue closed.".to_string())?;
    let song_id = song.id.clone();
    let _ = outgoing.send(Reply::Offline(OfflineNews::Progress {
        song_id: song_id.clone(),
        fraction: 0.0,
        downloaded_bytes: 0,
        total_bytes: None,
    }));
    wake();

    let stream = remote_sources.resolve_stream(&song).await?;
    if stream.live {
        return Err("Live radio streams can't be downloaded.".into());
    }
    let (ext, mime) = ext_and_mime_for_remote(&stream.codec, stream.mime.as_deref());
    let servers_dir = offline.downloads_dir().join("Servers");
    let (final_path, part_path) = offline::allocate_target(&servers_dir, &song, ext)?;
    let tagged_path = final_path.with_extension(format!("tagged.{ext}"));
    let mut cleanup = PartCleanupGuard::new(vec![part_path.clone(), tagged_path.clone()]);

    let part_create = part_path.clone();
    let mut file = tokio::task::spawn_blocking(move || std::fs::File::create(&part_create))
        .await
        .map_err(|e| format!("Couldn't start download ({e})."))?
        .map_err(|e| format!("Couldn't create temp file ({e})."))?;

    let client = remote_sources.stream_client(stream.allow_invalid_certs);
    let mut at = 0u64;
    let mut total: Option<u64> = stream.file_size.filter(|&n| n > 0);
    let mut stalls = 0usize;
    let mut last_frac = 0.0f32;
    let mut last_emit = Instant::now();
    let mut batch = Vec::with_capacity(DOWNLOAD_WRITE_BATCH);

    loop {
        let mut req = client.get(&stream.url);
        for (k, v) in &stream.headers {
            req = req.header(k.as_str(), v.as_str());
        }
        if at > 0 || total.is_some() {
            req = req.header("Range", format!("bytes={at}-{}", at + LINK_CHUNK - 1));
        }
        let mut resp = match req.send().await {
            Ok(r) if r.status().is_success() => r,
            Ok(r) if r.status().as_u16() == 416 && at > 0 => break,
            Ok(r) => return Err(format!("Server returned HTTP {}.", r.status().as_u16())),
            Err(e) => {
                stalls += 1;
                if stalls >= DOWNLOAD_TRIES {
                    return Err(format!("Connection dropped while downloading ({e})."));
                }
                tokio::time::sleep(Duration::from_millis(450 * stalls as u64)).await;
                continue;
            }
        };
        let status = resp.status().as_u16();
        let size = content_range_total(resp.headers()).or(if at == 0 { resp.content_length() } else { None });
        if total.is_none() {
            total = size;
        }
        let before = at;
        let mut cut = false;
        let mut skip = if status == 200 { at as usize } else { 0 };
        loop {
            match resp.chunk().await {
                Ok(Some(bytes)) => {
                    let fresh = &bytes[skip.min(bytes.len())..];
                    skip -= skip.min(bytes.len());
                    if !fresh.is_empty() {
                        at += fresh.len() as u64;
                        batch.extend_from_slice(fresh);
                        if batch.len() >= DOWNLOAD_WRITE_BATCH {
                            let to_write = std::mem::take(&mut batch);
                            file = flush_chunk(file, to_write).await?;
                        }
                        if let Some(t) = total.filter(|&n| n > 0) {
                            let frac = (at as f64 / t as f64).clamp(0.0, 0.99) as f32;
                            if frac - last_frac >= DOWNLOAD_PROGRESS_STEP || last_emit.elapsed() >= DOWNLOAD_PROGRESS_INTERVAL {
                                last_frac = frac;
                                last_emit = Instant::now();
                                let _ = outgoing.send(Reply::Offline(OfflineNews::Progress {
                                    song_id: song_id.clone(),
                                    fraction: frac,
                                    downloaded_bytes: at,
                                    total_bytes: total,
                                }));
                                wake();
                            }
                        }
                    }
                }
                Ok(None) => break,
                Err(_) => {
                    cut = true;
                    break;
                }
            }
        }
        if !batch.is_empty() {
            let to_write = std::mem::take(&mut batch);
            file = flush_chunk(file, to_write).await?;
        }
        if (total.is_none_or(|t| at >= t) && !cut) || (status == 200 && total.is_none() && !cut) {
            break;
        }
        stalls = if at > before { 0 } else { stalls + 1 };
        if stalls >= DOWNLOAD_TRIES {
            return Err("Download stalled repeatedly.".into());
        }
    }

    let _ = tokio::task::spawn_blocking(move || {
        let _ = file.sync_all();
    })
    .await;

    let probe_path = part_path.clone();
    let probed_dur = tokio::task::spawn_blocking(move || crate::audio::probe_file(&probe_path))
        .await
        .map_err(|e| format!("Verification task failed ({e})."))??;

    let cover_bytes = if song.thumbnail.starts_with(natki_core::sources::REMOTE_COVER_PREFIX) {
        remote_sources.fetch_cover(&song.thumbnail).await
    } else {
        None
    };
    let cover_file = if let Some(ref bytes) = cover_bytes {
        let cover_path = offline.cover_path_for(&song_id);
        let bytes_clone = bytes.clone();
        tokio::task::spawn_blocking(move || {
            if let Some(parent) = cover_path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            if std::fs::write(&cover_path, &bytes_clone).is_ok() {
                Some(cover_path.to_string_lossy().into_owned())
            } else {
                None
            }
        })
        .await
        .ok()
        .flatten()
    } else {
        None
    };

    let mut tag_embedded = false;
    let final_move = if ext != "webm" && ext != "wav" {
        let src = part_path.clone();
        let dst = tagged_path.clone();
        let song_tag = song.clone();
        let cover_tag = cover_bytes.clone();
        let ext_owned = ext.to_string();
        let ok = tokio::task::spawn_blocking(move || {
            if std::fs::copy(&src, &dst).is_err() {
                return false;
            }
            let tagged = offline::embed_tags_safe(&dst, &song_tag, cover_tag.as_deref(), &ext_owned);
            tagged && crate::audio::probe_file(&dst).is_ok()
        })
        .await
        .unwrap_or(false);
        if ok {
            tag_embedded = true;
            tagged_path.clone()
        } else {
            let _ = std::fs::remove_file(&tagged_path);
            part_path.clone()
        }
    } else {
        part_path.clone()
    };

    let move_dst = final_path.clone();
    let src_cleanup = part_path.clone();
    let (bytes, modified_ms, inode, fingerprint) = tokio::task::spawn_blocking(move || {
        std::fs::rename(&final_move, &move_dst).map_err(|e| format!("Couldn't save file ({e})."))?;
        if final_move != src_cleanup {
            let _ = std::fs::remove_file(&src_cleanup);
        }
        let (bytes, modified_ms, inode) = offline::file_meta(&move_dst).ok_or_else(|| "Saved file disappeared.".to_string())?;
        let fingerprint = offline::file_fingerprint(&move_dst);
        Ok::<_, String>((bytes, modified_ms, inode, fingerprint))
    })
    .await
    .map_err(|e| format!("Commit task failed ({e})."))??;

    let entry = OfflineEntry {
        song,
        file_path: String::new(),
        cover_file,
        mime: mime.to_string(),
        codec: if stream.codec.is_empty() { ext.to_ascii_uppercase() } else { stream.codec },
        bytes,
        modified_ms,
        duration_secs: probed_dur.or(stream.duration_secs),
        loudness_db: None,
        inode,
        fingerprint,
        tag_embedded,
        status: OfflineStatus::Ready,
        high_quality,
        downloaded_at: offline::now_ms(),
        origin: DownloadOrigin::Manual,
        smart_added_at: None,
        last_played_at: None,
    };
    offline.upsert(entry, &final_path)?;
    cleanup.disarm();
    Ok(())
}

pub(super) fn dir_bytes(dir: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(dir) else { return 0 };
    entries
        .flatten()
        .filter_map(|e| e.metadata().ok())
        .filter(|m| m.is_file())
        .map(|m| m.len())
        .sum()
}

pub(super) fn clear_covers_cache(library: &Library) -> u64 {
    let cache = library.data_dir().join("cache");
    let freed = dir_bytes(&cache);
    let _ = std::fs::remove_dir_all(&cache);
    freed
}


