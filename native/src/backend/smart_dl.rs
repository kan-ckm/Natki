// Smart Downloads background worker (Mode A: LRU under song/GB cap, skip-aware, silent & yielding).

use super::*;

pub(super) const SMART_PACING_BASE_MS: u64 = 8_000;
pub(super) const SMART_PACING_JITTER_MS: u64 = 7_000;
pub(super) const SMART_STARTUP_DELAY: Duration = Duration::from_secs(45);
pub(super) const SMART_TICK_INTERVAL: Duration = Duration::from_secs(15 * 60);
pub(super) const SMART_FAILURE_COOLDOWN: Duration = Duration::from_secs(24 * 3600);

pub(super) fn smart_download_pacing() -> Duration {
    jittered_duration(SMART_PACING_BASE_MS, SMART_PACING_JITTER_MS)
}

pub(super) struct BusyFlagGuard<'a>(pub(super) &'a AtomicBool);

impl<'a> BusyFlagGuard<'a> {
    pub(super) fn new(flag: &'a AtomicBool) -> Self {
        flag.store(true, Ordering::Release);
        Self(flag)
    }
}

impl Drop for BusyFlagGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}


#[derive(Clone)]
pub(super) struct SmartYield<'a> {
    pub(super) manual_active: &'a Arc<tokio::sync::Mutex<HashMap<String, AbortHandle>>>,
    pub(super) stream_busy: &'a Arc<AtomicBool>,
}

impl SmartYield<'_> {
    pub(super) async fn should_yield(&self) -> bool {
        self.stream_busy.load(Ordering::Acquire) || !self.manual_active.lock().await.is_empty()
    }
}

#[derive(Clone)]
pub(super) struct SmartContext {
    pub(super) innertube: Arc<InnerTube>,
    pub(super) library: Arc<Library>,
    pub(super) local: Arc<LocalMusic>,
    pub(super) offline: Arc<OfflineStore>,
    pub(super) download_sem: Arc<Semaphore>,
    pub(super) manual_active: Arc<tokio::sync::Mutex<HashMap<String, AbortHandle>>>,
    pub(super) stream_busy: Arc<AtomicBool>,
    pub(super) protected: Arc<std::sync::RwLock<HashSet<String>>>,
    pub(super) failures: Arc<tokio::sync::Mutex<HashMap<String, (u8, Instant)>>>,
    pub(super) outgoing: mpsc::Sender<Reply>,
    pub(super) wake: Wake,
}

pub(super) async fn spawn_smart_cycle(
    ctx: &SmartContext,
    lock: &Arc<tokio::sync::Mutex<()>>,
    active: &Arc<tokio::sync::Mutex<Option<AbortHandle>>>,
) {
    let Ok(guard) = lock.clone().try_lock_owned() else { return };
    let ctx_run = ctx.clone();
    let act_clear = active.clone();
    let handle = tokio::spawn(async move {
        let _guard = guard;
        run_smart_download_cycle(ctx_run).await;
        *act_clear.lock().await = None;
    });
    *active.lock().await = Some(handle.abort_handle());
}

pub(super) async fn promote_smart_song_to_manual(song_id: &str, offline: &Arc<OfflineStore>) -> Result<bool, String> {
    let Some(entry) = offline.entry(song_id) else {
        return Ok(false);
    };
    if entry.origin != DownloadOrigin::Smart {
        return Ok(false);
    }
    let Some(src_path) = offline.entry_path(song_id) else {
        return Ok(false);
    };
    let downloads_dir = offline.downloads_dir();
    let ext = src_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("m4a")
        .to_ascii_lowercase();
    let cover_bytes = entry
        .cover_file
        .as_deref()
        .and_then(|p| std::fs::read(p).ok());
    let song = entry.song;
    let off = offline.clone();
    let sid = song_id.to_string();
    tokio::task::spawn_blocking(move || {
        let (final_path, _) = offline::allocate_target(&downloads_dir, &song, &ext)?;
        let tagged_path = final_path.with_extension(format!("tagged.{ext}"));
        let mut tag_embedded = false;
        let move_src = if ext != "webm" && std::fs::copy(&src_path, &tagged_path).is_ok() {
            let ok = offline::embed_tags_safe(&tagged_path, &song, cover_bytes.as_deref(), &ext)
                && crate::audio::probe_file(&tagged_path).is_ok();
            if ok {
                tag_embedded = true;
                tagged_path.clone()
            } else {
                let _ = std::fs::remove_file(&tagged_path);
                src_path.clone()
            }
        } else {
            src_path.clone()
        };
        if std::fs::rename(&move_src, &final_path).is_err() {
            std::fs::copy(&move_src, &final_path).map_err(|e| format!("Couldn't move file to Downloads ({e})."))?;
            let _ = std::fs::remove_file(&move_src);
        }
        if move_src != src_path {
            let _ = std::fs::remove_file(&src_path);
        }
        off.promote_to_manual(&sid, &final_path, tag_embedded)
    })
    .await
    .map_err(|e| format!("Promote task failed ({e})."))?
}

pub(super) async fn run_smart_download_cycle(ctx: SmartContext) {
    let config = offline::smart_config_from_settings(&ctx.library.get_settings().await);
    if !config.enabled
        || ctx.innertube.bot_cooldown_remaining().is_some()
        || !ctx.manual_active.lock().await.is_empty()
    {
        return;
    }

    let listening = ctx.library.listening().await;
    let local_tracks = ctx.local.all().await;
    let local_keys = offline::smart::local_track_keys(&local_tracks);
    let protected = ctx.protected.read().map(|g| g.clone()).unwrap_or_default();
    let now = offline::now_ms();

    // Step A: if user lowered caps below current Smart usage, evict excess gently in one batch
    let snap = ctx.offline.snapshot();
    let excess = offline::smart::plan_smart_evictions(&snap.entries, &config, &listening, &protected, 0, 0, now);
    if !excess.is_empty() {
        let off_work = ctx.offline.clone();
        let (removed, _) = tokio::task::spawn_blocking(move || off_work.remove_many(&excess, true))
            .await
            .unwrap_or((0, 0));
        if removed > 0 {
            let _ = ctx.outgoing.send(Reply::Offline(OfflineNews::Snapshot(ctx.offline.snapshot())));
            let _ = ctx.outgoing.send(Reply::Storage(compute_storage(&ctx.library, &ctx.local, &ctx.offline).await));
            (ctx.wake)();
        }
    }

    // prune expired per-track failure cooldowns
    let blocked_ids: HashSet<String> = {
        let mut guard = ctx.failures.lock().await;
        guard.retain(|_, (_, at)| at.elapsed() < SMART_FAILURE_COOLDOWN);
        guard.iter().filter(|(_, (count, _))| *count >= 2).map(|(id, _)| id.clone()).collect()
    };
    let existing_ids: HashSet<String> = ctx.offline.snapshot().entries.into_iter().map(|e| e.song.id).collect();
    let candidates = offline::smart::select_smart_candidates(
        &config,
        &listening,
        &local_keys,
        &existing_ids,
        &blocked_ids,
        now,
        SMART_BATCH_CAP,
    );
    if candidates.is_empty() {
        return;
    }

    let yield_ctl = SmartYield { manual_active: &ctx.manual_active, stream_busy: &ctx.stream_busy };
    for (idx, song) in candidates.into_iter().enumerate() {
        let live_cfg = offline::smart_config_from_settings(&ctx.library.get_settings().await);
        if !live_cfg.enabled || ctx.innertube.bot_cooldown_remaining().is_some() || yield_ctl.should_yield().await {
            break;
        }
        let sid = song.id.clone();
        if ctx.offline.has_ready(&sid) {
            continue;
        }

        // Mode A: only evict lowest-retention Smart entries when adding this track would cross a configured cap
        let cur_entries = ctx.offline.snapshot().entries;
        let cur_protected = ctx.protected.read().map(|g| g.clone()).unwrap_or_default();
        let to_evict = offline::smart::plan_smart_evictions(
            &cur_entries,
            &live_cfg,
            &listening,
            &cur_protected,
            1,
            offline::smart::ESTIMATED_TRACK_BYTES,
            offline::now_ms(),
        );
        if !to_evict.is_empty() {
            let off_work = ctx.offline.clone();
            let _ = tokio::task::spawn_blocking(move || off_work.remove_many(&to_evict, true)).await;
        }

        let spec = DownloadSpec {
            song,
            high_quality: false,
            is_batch: true,
            origin: DownloadOrigin::Smart,
            silent: true,
        };
        match download_song_to_disk(spec, &ctx.innertube, &ctx.offline, &ctx.download_sem, &ctx.outgoing, &ctx.wake, Some(&yield_ctl)).await {
            Ok(()) => {
                ctx.failures.lock().await.remove(&sid);
                let _ = ctx.outgoing.send(Reply::Offline(OfflineNews::Snapshot(ctx.offline.snapshot())));
                let _ = ctx.outgoing.send(Reply::Storage(compute_storage(&ctx.library, &ctx.local, &ctx.offline).await));
                (ctx.wake)();
                if idx + 1 < SMART_BATCH_CAP {
                    tokio::time::sleep(smart_download_pacing()).await;
                }
            }
            Err(msg) => {
                crate::diag::log(&format!("smart download skipped for {sid}: {msg}"));
                if InnerTube::is_bot_check_error(&msg) || InnerTube::is_rate_limit_or_block_error(&msg) {
                    break;
                }
                let mut guard = ctx.failures.lock().await;
                let entry = guard.entry(sid).or_insert((0, Instant::now()));
                entry.0 = entry.0.saturating_add(1);
                entry.1 = Instant::now();
            }
        }
    }
}

