// everything a request handler can reach, cheap to clone since each part is shared

use super::*;
use std::future::Future;

pub(super) type ActiveDownloads = Arc<tokio::sync::Mutex<HashMap<String, AbortHandle>>>;

#[derive(Clone)]
pub(super) struct Ctx {
    pub(super) innertube: Arc<InnerTube>,
    pub(super) lyrics: Arc<LyricsService>,
    pub(super) recommender: Arc<Recommender>,
    pub(super) library: Arc<Library>,
    pub(super) local: Arc<LocalMusic>,
    pub(super) link: Arc<LinkHub>,
    pub(super) mods: Arc<tokio::sync::RwLock<Vec<Module>>>,
    pub(super) mcp_host: Arc<tokio::sync::Mutex<crate::mcp::McpHost>>,
    pub(super) remote_sources: Arc<natki_core::sources::RemoteSources>,
    pub(super) plex_pin: TaskSlot,
    // caps concurrent cover decodes so startup shelves stay snappy without piling up huge bitmaps in ram
    pub(super) image_gate: Arc<Semaphore>,
    pub(super) image_bytes_cache: Arc<std::sync::Mutex<ImageBytesCache>>,
    // caps concurrent mood category cover prefetches to avoid YouTube rate-limiting
    pub(super) mood_gate: Arc<Semaphore>,
    pub(super) release_check_lock: Arc<tokio::sync::Mutex<()>>,

    pub(super) offline: Arc<OfflineStore>,
    pub(super) download_sem: Arc<Semaphore>,
    pub(super) active_downloads: ActiveDownloads,
    pub(super) consecutive_dl_failures: Arc<AtomicUsize>,
    pub(super) stream_busy: Arc<AtomicBool>,
    pub(super) smart_protected: Arc<std::sync::RwLock<HashSet<String>>>,
    pub(super) smart_failures: Arc<tokio::sync::Mutex<HashMap<String, (u8, Instant)>>>,
    pub(super) smart_tasks: TaskSlot,

    pub(super) shared_matches: natki_core::integrations::matcher::SharedMatchCache,
    pub(super) spotify: SpotifyStore,
    pub(super) spotify_tasks: TaskSlot,
    pub(super) apple: AppleMusicStore,
    pub(super) apple_tasks: TaskSlot,
    pub(super) ytmusic: Arc<YouTubeMusicStore>,
    pub(super) ytmusic_tasks: TaskSlot,

    // asks for something else once a handler or a background job is done
    pub(super) requests: tokio::sync::mpsc::UnboundedSender<Request>,
    pub(super) outgoing: mpsc::Sender<Reply>,
    pub(super) lib_outgoing: mpsc::Sender<LibraryReply>,
    pub(super) link_outgoing: mpsc::Sender<LinkReply>,
    pub(super) wake: Wake,
}

impl Ctx {
    pub(super) fn send(&self, reply: Reply) {
        if self.outgoing.send(reply).is_ok() {
            (self.wake)();
        }
    }

    pub(super) fn toast(&self, message: impl Into<String>) {
        self.send(Reply::Toast(message.into()));
    }

    pub(super) async fn send_library(&self) {
        if self.lib_outgoing.send(LibraryReply::Snapshot(self.library.snapshot().await)).is_ok() {
            (self.wake)();
        }
    }

    pub(super) fn sync_services(&self) -> SyncServices {
        SyncServices {
            innertube: self.innertube.clone(),
            library: self.library.clone(),
            local: self.local.clone(),
            offline: self.offline.clone(),
            download_sem: self.download_sem.clone(),
            active_downloads: self.active_downloads.clone(),
            fail_streak: self.consecutive_dl_failures.clone(),
            shared_matches: self.shared_matches.clone(),
            outgoing: self.outgoing.clone(),
            lib_outgoing: self.lib_outgoing.clone(),
            wake: self.wake.clone(),
        }
    }

    pub(super) fn smart_downloads(&self) -> SmartContext {
        SmartContext {
            innertube: self.innertube.clone(),
            library: self.library.clone(),
            local: self.local.clone(),
            offline: self.offline.clone(),
            download_sem: self.download_sem.clone(),
            manual_active: self.active_downloads.clone(),
            stream_busy: self.stream_busy.clone(),
            protected: self.smart_protected.clone(),
            failures: self.smart_failures.clone(),
            outgoing: self.outgoing.clone(),
            wake: self.wake.clone(),
        }
    }

    pub(super) fn downloads(&self) -> OfflineDlDeps<'_> {
        OfflineDlDeps {
            innertube: &self.innertube,
            remote_sources: Some(&self.remote_sources),
            offline: &self.offline,
            library: &self.library,
            local: &self.local,
            sem: &self.download_sem,
            active: &self.active_downloads,
            fail_streak: &self.consecutive_dl_failures,
            outgoing: &self.outgoing,
            wake: &self.wake,
        }
    }
}

// one background job at a time, which can be cancelled while it runs
#[derive(Clone, Default)]
pub(super) struct TaskSlot {
    running: Arc<tokio::sync::Mutex<()>>,
    active: Arc<tokio::sync::Mutex<Option<AbortHandle>>>,
}

impl TaskSlot {
    pub(super) async fn cancel(&self) {
        if let Some(job) = self.active.lock().await.take() {
            job.abort();
        }
    }

    // false when the one before it is still going
    pub(super) async fn start(&self, job: impl Future<Output = ()> + Send + 'static) -> bool {
        let Ok(running) = self.running.clone().try_lock_owned() else { return false };
        self.spawn(async move {
            let _running = running;
            job.await;
        })
        .await;
        true
    }

    // drops whatever was going on for this one
    pub(super) async fn replace(&self, job: impl Future<Output = ()> + Send + 'static) {
        self.cancel().await;
        self.spawn(job).await;
    }

    async fn spawn(&self, job: impl Future<Output = ()> + Send + 'static) {
        // held until the handle is in place, so a job that's over at once can't be put down as running
        let mut active = self.active.lock().await;
        let done = self.active.clone();
        let handle = tokio::spawn(async move {
            job.await;
            *done.lock().await = None;
        });
        *active = Some(handle.abort_handle());
    }
}
