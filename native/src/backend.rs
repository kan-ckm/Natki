// the core crate on a tokio thread of its own, the ui asks for things and picks up the answers between frames without ever waiting on the network

use crate::audio::stream::StreamBuffer;
use natki_core::integrations::apple_music::{self, AppleMusicConfig, AppleMusicLinkKind, AppleMusicPlaylistMeta, AppleMusicSnapshot, AppleMusicStore, AppleMusicTrack, SyncedApplePlaylist};
use natki_core::integrations::discord::{Activity, Discord, DiscordStatus};
use natki_core::integrations::scrobble::{self, Accounts, Listen};
use natki_core::integrations::spotify::{self, SpotifyConfig, SpotifyLinkKind, SpotifyPlaylistMeta, SpotifySnapshot, SpotifyStore, SpotifyTrack, SyncedPlaylist, UndoBatch, UnmatchedTrack};
use natki_core::integrations::youtube_music::{self, SyncedYtMusicPlaylist, YouTubeMusicConfig, YouTubeMusicSnapshot, YouTubeMusicStore, YtMusicPlaylistMeta};
use natki_core::library::{AppSettings, Library, LibrarySnapshot, PendingListen, PlayerSession, SavedCollectionKind};
use natki_core::modules::{self, Module};
use natki_core::offline::{self, DownloadOrigin, LookupResult, OfflineEntry, OfflineSnapshot, OfflineStatus, OfflineStore, SMART_BATCH_CAP};
use natki_core::profiles::{self, Check, Registry};
use natki_core::updater::{self, Prepared, Release};
use natki_core::link::{DeviceView, LinkHub, LinkStateView, PairingView, PlayerMirror};
use natki_core::local::LocalMusic;
use natki_core::lyrics::models::{Lyrics, LyricsProvider, LyricsQuery, IMPORTED_LYRICS_NAME, LOCAL_LYRICS_NAME};
use natki_core::lyrics::service::LyricsService;
use natki_core::recommend::{self, Recommender, RowKind, Taste};
use natki_core::youtube::innertube::InnerTube;
use natki_core::youtube::models::{ArtistPage, FeedSection, HomePage, MoodSection, NextResult, SearchSuggestions, SongItem, StreamInfo, WatchEndpoint, YTItem};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::Semaphore;
use tokio::task::AbortHandle;

// id for the local liked songs collection when opened from home or the library tab
#[allow(dead_code)]
pub const LOCAL_LIKED_ID: &str = "local:liked";

// picked covers are cropped to a 720px square like the phone's export size
const PICKED_COVER_SIZE: u32 = 720;
const PICKED_COVER_QUALITY: u8 = 92;

// songs download a megabyte at a time because youtube slows down long open ended reads
const DOWNLOAD_CHUNK: u64 = 1 << 20;
const DOWNLOAD_TRIES: usize = 3;
// how many times a song's link is swapped for a fresh one before giving up on it
const MAX_REFRESHES: usize = 3;
// a phone's song comes over in bigger pieces since the wi-fi has no youtube throttle, and a dropped piece is tried this many times while the phone is looked for again
const LINK_CHUNK: u64 = 4 << 20;
const LINK_TRIES: usize = 6;
const STREAM_TIMEOUT: Duration = Duration::from_secs(25);
const IMAGE_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_CONCURRENT_DOWNLOADS: usize = 1;
const CONSECUTIVE_FAIL_LIMIT: usize = 3;
const BATCH_TRACK_PACING_BASE_MS: u64 = 2400;
const BATCH_TRACK_PACING_JITTER_MS: u64 = 1000;
const SMART_PACING_BASE_MS: u64 = 8_000;
const SMART_PACING_JITTER_MS: u64 = 7_000;
const SMART_STARTUP_DELAY: Duration = Duration::from_secs(45);
const SMART_TICK_INTERVAL: Duration = Duration::from_secs(15 * 60);
const SMART_FAILURE_COOLDOWN: Duration = Duration::from_secs(24 * 3600);

fn jittered_duration(base_ms: u64, jitter_ms: u64) -> Duration {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as u64)
        .unwrap_or(0);
    Duration::from_millis(base_ms + (nanos % jitter_ms.max(1)))
}

fn batch_download_pacing() -> Duration {
    jittered_duration(BATCH_TRACK_PACING_BASE_MS, BATCH_TRACK_PACING_JITTER_MS)
}

fn smart_download_pacing() -> Duration {
    jittered_duration(SMART_PACING_BASE_MS, SMART_PACING_JITTER_MS)
}
const DOWNLOAD_WRITE_BATCH: usize = 256 * 1024;
const DOWNLOAD_PROGRESS_STEP: f32 = 0.02;
const DOWNLOAD_PROGRESS_INTERVAL: Duration = Duration::from_millis(150);

// pixels ready for the gpu, premultiplied rgba plus colour stats worked out off the main thread
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub grid: Vec<f32>,
    pub glare: Option<f32>,
    pub theme: Option<[f32; 3]>,
}

// where the playing audio stream comes from and its container metadata for the stream info sheet
#[derive(Clone, Debug, Default)]
pub struct StreamMeta {
    pub provider: String,
    pub codec: String,
    pub mime: Option<String>,
    pub sample_rate: Option<i64>,
    pub bitrate: Option<i64>,
    pub loudness_db: Option<f64>,
    pub file_size: Option<u64>,
    pub media_id: String,
    // the paired phone a song streams from, named in the stream info
    pub device: Option<String>,
}

// a song ready to play, with its bytes arriving in the background and what youtube says about it
pub struct Playable {
    pub buffer: Arc<StreamBuffer>,
    pub duration: Option<f64>,
    pub loudness_db: Option<f64>,
    pub meta: StreamMeta,
}

// an album or a playlist, the way their page shows it
#[derive(Clone)]
pub struct Collection {
    pub title: String,
    pub subtitle: String,
    pub cover: Option<String>,
    pub songs: Vec<SongItem>,
}

// which album or playlist to open, the id is youtube's browse id for albums and the playlist id for playlists
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CollectionId {
    Album(String),
    Playlist(String),
}

// storage numbers shown in settings -> storage
#[derive(Clone, Copy, Debug, Default)]
pub struct StorageStats {
    pub library_bytes: u64,
    pub local_bytes: u64,
    pub covers_bytes: u64,
    pub offline_tracks: usize,
    pub offline_bytes: u64,
    pub manual_tracks: usize,
    pub manual_bytes: u64,
    pub smart_tracks: usize,
    pub smart_bytes: u64,
}

pub enum Reply {
    // the queue, song and second left playing last time, sent once at startup
    Session(Option<PlayerSession>),
    Home(Result<HomePage, String>),
    // one kind of home's recommendation rows, sent as soon as it's ready rather than waiting on the slowest
    Recommended(RowKind, Vec<FeedSection>),
    // a picture picked for the playlist sheet's cover
    PickedPicture(PathBuf),
    // live shows and music videos off the pages of the artists played most
    ArtistVideos { live: Vec<SongItem>, music: Vec<SongItem> },
    Collection { id: CollectionId, result: Result<Collection, String> },
    Image { key: String, pixels: Option<Pixels> },
    // the lyrics found, and every source that answered, for the source picker
    Lyrics { song_id: String, lyrics: Option<Lyrics>, picked: Option<LyricsSource> },
    // which sources have lyrics for a song and how well timed they are (3 word, 2 line, 1 plain)
    LyricsScan { song_id: String, found: Vec<(LyricsProvider, i32)>, module_found: Vec<(String, i32)>, recovered: Option<Lyrics> },
    Canvas { song_id: String, clip: Option<PathBuf> },
    CollectionCanvas { key: String, clip: Option<PathBuf> },
    Stream { song_id: String, result: Result<Playable, String> },
    Next { song_id: String, result: Result<NextResult, String> },
    // more songs for autoplay, carrying on the radio that seed started
    More { seed: String, result: Result<NextResult, String> },
    Settings(AppSettings),
    Storage(StorageStats),
    Toast(String),
    // every speaker this computer has, for the device output page
    Outputs(Vec<crate::audio::OutputChoice>),
    Integration(IntegrationNews),
    Spotify(SpotifyNews),
    AppleMusic(AppleMusicNews),
    YouTubeMusic(YouTubeMusicNews),
    Update(UpdateNews),
    Search { query: String, filter: Option<String>, result: Result<SearchOutcome, String> },
    SearchMore { query: String, filter: String, result: Result<(Vec<YTItem>, Option<String>), String> },
    SearchSuggestions { query: String, suggestions: SearchSuggestions },
    Moods(Result<Vec<MoodSection>, String>),
    Category { browse_id: String, result: Result<Vec<YTItem>, String> },
    MoodCovers { browse_id: String, params: Option<String>, covers: Vec<String> },
    Artist { id: String, result: Result<ArtistData, String> },
    ArtistEditorial { id: String, apple: Option<crate::canvas::ArtistEditorial> },
    Profiles(ProfileNews),
    Modules(Vec<Module>),
    McpStatus(natki_core::mcp::McpStatus),
    ArtistClip { id: String, clip: Option<PathBuf> },
    SongAbout { song_id: String, about: natki_core::song_about::SongAbout },
    VideoStream { song_id: String, stream: Option<natki_core::youtube::models::VideoStreamInfo> },
    LocalTracks { tracks: Vec<natki_core::local::LocalTrack>, scanning: bool },
    Offline(OfflineNews),
}

// updates from the offline download queue and index
pub enum OfflineNews {
    Snapshot(OfflineSnapshot),
    Queued { song_id: String, title: String, artist: String },
    Progress { song_id: String, fraction: f32, downloaded_bytes: u64, total_bytes: Option<u64> },
    Finished { song_id: String, ok: bool, message: Option<String> },
    Halted { cancelled_ids: Vec<String>, message: String },
}

// what came back from the profile list, either the list after a change, a passcode check, or a problem
pub enum ProfileNews {
    Changed(Registry),
    Checked { id: String, result: Check },
    Failed(String),
}

// changes to the profile list, passcodes are hashed slowly on purpose so all of it runs off the ui thread
pub enum ProfileEdit {
    Create(String),
    Rename { id: String, name: String },
    Delete(String),
    Passcode { id: String, code: Option<String> },
    Check { id: String, code: String },
}

// what a search found, the top answer and sections for all, or one flat list with continuation for a filter
#[derive(Clone, Default)]
pub struct SearchOutcome {
    pub top: Option<YTItem>,
    pub sections: Vec<FeedSection>,
    pub items: Vec<YTItem>,
    pub corrected_query: Option<String>,
    pub did_you_mean: Option<String>,
    pub continuation: Option<String>,
}

// an artist's page from youtube, with apple music's banner, bio and moving picture when it has them
#[derive(Clone)]
pub struct ArtistData {
    pub page: ArtistPage,
    pub apple: Option<crate::canvas::ArtistEditorial>,
}

// what github said about updates, and how a download is going
pub enum UpdateNews {
    Available(Release),
    UpToDate { manual: bool },
    CheckFailed { message: String, manual: bool },
    Progress(f32),
    Ready(Prepared),
    Failed(String),
}

// what came back from the scrobble sites and their sign-ins
pub enum IntegrationNews {
    LastfmSignedIn { user: String, session: String },
    LastfmFailed(String),
    ListenbrainzChecked(Result<String, String>),
    ScrobbleFailed(String),
}

// updates from the Spotify sync worker and OAuth PKCE flow
pub enum SpotifyNews {
    Snapshot(SpotifySnapshot),
    Connecting(bool),
    Progress { stage: String, done: usize, total: usize, matched: usize, unmatched: usize },
    Finished { ok: bool, message: String },
    Candidates { source_id: String, candidates: Vec<SongItem> },
    RemotePlaylists(Result<Vec<SpotifyPlaylistMeta>, String>),
    RemoteTracks { collection_id: String, result: Result<Vec<SpotifyTrack>, String> },
}

// updates from the Apple Music sync worker and WebView sign-in flow
pub enum AppleMusicNews {
    Snapshot(AppleMusicSnapshot),
    Connecting(bool),
    Progress { stage: String, done: usize, total: usize, matched: usize, unmatched: usize },
    Finished { ok: bool, message: String },
    Candidates { source_id: String, candidates: Vec<SongItem> },
    RemotePlaylists(Result<Vec<AppleMusicPlaylistMeta>, String>),
    RemoteTracks { collection_id: String, result: Result<Vec<AppleMusicTrack>, String> },
}

// updates from the YouTube Music sync worker and WebView sign-in flow
pub enum YouTubeMusicNews {
    Snapshot(YouTubeMusicSnapshot),
    Connecting(bool),
    Progress { stage: String, done: usize, total: usize, matched: usize, unmatched: usize },
    Finished { ok: bool, message: String },
    RemotePlaylists(Result<Vec<YtMusicPlaylistMeta>, String>),
    RemoteTracks { collection_id: String, result: Result<Vec<SpotifyTrack>, String> },
}

// changes to the playlists made on this computer
pub enum PlaylistEdit {
    // songs into one of yours, one from a song's sheet or a whole album or playlist
    AddAll { songs: Vec<SongItem>, playlist_id: String, name: String },
    Remove { song_id: String, playlist_id: String },
    // a song dragged onto another's spot in one of yours
    Move { playlist_id: String, song_id: String, onto: String },
    // a new playlist of yours, with its cover and the songs it was made for already in it
    Create { id: String, name: String, description: Option<String>, cover: Option<CoverPick>, songs: Vec<SongItem> },
    // a new name and description, and a new cover when one was picked
    Edit { id: String, name: String, description: Option<String>, cover: Option<CoverPick> },
    Delete(String),
    TogglePin(String),
    // a device's playlist shown among your own playlists and in the sidebar, or taken back out
    ToggleInMine(String),
    // bookmark or unbookmark an external YouTube Music playlist or album
    ToggleSavedCollection {
        id: String,
        kind: SavedCollectionKind,
        title: String,
        subtitle: Option<String>,
        cover: Option<String>,
    },
    RemoveSavedCollection {
        id: String,
        kind: SavedCollectionKind,
    },
}

// a playlist cover chosen in its sheet, one of the drawn styles by its key, or a picture on disk still to be cropped
#[derive(Clone, Debug)]
pub enum CoverPick {
    Style(String),
    Picture(PathBuf),
}

// a specific lyrics source selected by the user (built-in provider or enabled module id)
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LyricsSource {
    Provider(LyricsProvider),
    Module(String),
}

// which lyrics to fetch, the usual (a remembered pick or the best source), a fresh automatic search, or one source in particular
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LyricsPick {
    Usual,
    Auto,
    Provider(LyricsProvider),
    Module(String),
}

impl LyricsPick {
    pub fn from_source(source: Option<&LyricsSource>) -> Self {
        match source {
            None => Self::Usual,
            Some(LyricsSource::Provider(p)) => Self::Provider(*p),
            Some(LyricsSource::Module(id)) => Self::Module(id.clone()),
        }
    }
}

// library answers travel on their own channel so the shell can read them alongside network replies
#[allow(dead_code)]
pub enum LibraryReply {
    Snapshot(LibrarySnapshot),
    CoverError(String),
}

// Natki Link and remote playback events coming back from the background hub
#[allow(dead_code)]
pub enum LinkReply {
    State(LinkStateView),
    Command(Value),
    Toast(String),
    PairResult(Result<DeviceView, String>),
    PairingResult(Result<PairingView, String>),
    SyncResult { id: String, result: Result<String, String> },
    RemoteError(String),
    // a device finished pairing with this computer, whichever side started it
    Paired { id: String, name: String },
}

enum Request {
    Home,
    Recommend { hide_explicit: bool },
    Image { key: String, url: String, width: u32, height: u32, blur: f32, fit: bool },
    Lyrics(SongItem, LyricsPick),
    LyricsScan(SongItem),
    ImportLyrics(SongItem),
    RemoveImportedLyrics(SongItem),
    SetLyricsOffset { song_id: String, offset_ms: i32 },
    Canvas { song: SongItem, high_quality: bool },
    CollectionCanvas { key: String, title: String, artist: String, is_album: bool, first_song: Option<SongItem>, high_quality: bool },
    Stream { song: SongItem, high_quality: bool, fresh: bool },
    // songs keep failing, so playback's connections and youtube session start over
    Recover,
    Next(String),
    More { seed: String, continuation: Option<String> },
    Collection(CollectionId),
    Library,
    SetPlaylistCover { playlist_id: String, cover: Option<String> },
    PickPlaylistCover { playlist_id: String },
    PickPicture,
    Outputs,
    // a song living on a paired phone, copied into this computer's music folder
    SaveFromDevice(SongItem),
    DownloadSong { song: SongItem, high_quality: bool },
    DownloadBatch { songs: Vec<SongItem>, high_quality: bool },
    DownloadAllLibrary { high_quality: bool },
    CancelDownload(String),
    CancelAllDownloads,
    RemoveOffline { song_id: String, delete_file: bool },
    PromoteOffline(String),
    ClearSmartDownloads,
    RunSmartDownloadsNow,
    SetSmartProtected(Vec<String>),
    VerifyOffline,
    ClearOffline { delete_files: bool },
    PickDownloadsDir,
    ToggleLike(SongItem),
    Playlist(PlaylistEdit),
    RecordPlay { song: SongItem, at: i64 },
    SaveSession(PlayerSession),
    RecordListen { song: SongItem, started_ms: i64, listened_ms: i64 },
    CheckpointListen(PendingListen),
    GetSettings,
    UpdateSettings(AppSettings),
    StorageStats,
    ClearCache,
    ExportUserData,
    ImportUserData,
    PickMusicFolder,
    PickLocalFiles,
    ScanOsLocal,
    LocalTracks,
    RemoveLocalFolder(String),
    RemoveLocalFile(String),
    RescanLocal,
    LinkState,
    LinkOpenPairing,
    LinkClosePairing,
    LinkPair { peer_id: Option<String>, address: Option<String>, code: String },
    LinkUpdateDevice { id: String, patch: Value },
    LinkUnlink(String),
    LinkSync(String),
    LinkSyncProfile(String),
    LinkRemoteStart(String),
    LinkRemoteStop,
    LinkRemoteWatch(bool),
    LinkRemoteCommand { action: String, position: Option<f64>, value: Option<Value> },
    LinkRemoteQueue { action: String, index: i64 },
    LinkRemotePlay { songs: Vec<SongItem>, index: usize, position: f64, mode: String, title: Option<String> },
    LinkHandOver { id: String, songs: Vec<SongItem>, index: usize, position: f64 },
    LinkUpdatePlayer(PlayerMirror),
    NowPlaying(Accounts, Listen),
    Scrobble(Accounts, Listen),
    LastfmConnect { key: String, secret: String },
    ListenbrainzCheck(String),
    CheckUpdate { previews: bool, manual: bool },
    Search { query: String, filter: Option<String>, hide_explicit: bool },
    SearchMore { query: String, filter: String, token: String, hide_explicit: bool },
    SearchSuggestions { query: String, hide_explicit: bool },
    Moods,
    Category { browse_id: String, params: Option<String> },
    MoodCovers { browse_id: String, params: Option<String> },
    Artist(String),
    ArtistEditorial { id: String, name: String },
    Profile(ProfileEdit),
    Modules,
    ModuleAdd(String),
    ModulePickFile,
    ModuleSave(Module),
    ModuleRemove(String),
    ArtistClip { id: String, url: String, high_quality: bool },
    SongAbout(SongItem),
    VideoStream { song: SongItem, high_quality: bool },
    DownloadUpdate(Release),
    McpRestart,
    SpotifySaveConfig(SpotifyConfig),
    SpotifyConnect,
    SpotifyDisconnect,
    SpotifySync { full: bool },
    SpotifyCancel,
    SpotifyImportFile,
    SpotifyImportLink(String),
    SpotifyUndo,
    SpotifyClearUnmatched,
    SpotifyCandidates(UnmatchedTrack),
    SpotifyPinMatch { track: UnmatchedTrack, song: SongItem },
    SpotifyFetchRemotePlaylists,
    SpotifyFetchRemoteTracks { collection_id: String },
    AppleMusicSaveConfig(AppleMusicConfig),
    AppleMusicConnect,
    AppleMusicConnectToken(String),
    AppleMusicDisconnect,
    AppleMusicSync { full: bool },
    AppleMusicCancel,
    AppleMusicImportFile,
    AppleMusicImportLink(String),
    AppleMusicUndo,
    AppleMusicClearUnmatched,
    AppleMusicCandidates(UnmatchedTrack),
    AppleMusicPinMatch { track: UnmatchedTrack, song: SongItem },
    AppleMusicFetchRemotePlaylists,
    AppleMusicFetchRemoteTracks { collection_id: String },
    YtMusicSaveConfig(YouTubeMusicConfig),
    YtMusicConnect,
    YtMusicConnectCookie(String),
    YtMusicDisconnect,
    YtMusicSync { full: bool },
    YtMusicCancel,
    YtMusicImportLink(String),
    YtMusicUndo,
    YtMusicFetchRemotePlaylists,
    YtMusicFetchRemoteTracks { collection_id: String },
}

pub type Wake = Arc<dyn Fn() + Send + Sync>;

pub struct Backend {
    requests: tokio::sync::mpsc::UnboundedSender<Request>,
    discord: Discord,
    replies: mpsc::Receiver<Reply>,
    library_replies: mpsc::Receiver<LibraryReply>,
    link_replies: mpsc::Receiver<LinkReply>,
    mcp_commands: mpsc::Receiver<crate::mcp::McpCommand>,
}

impl Backend {
    // wake is called whenever an answer lands, so an idle window knows to draw it
    pub fn start(wake: Wake) -> Result<Self, String> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .max_blocking_threads(6)
            .enable_all()
            .thread_name("natki-core")
            .build()
            .map_err(|e| format!("Couldn't start the background worker ({e})."))?;
        let (requests, mut incoming) = tokio::sync::mpsc::unbounded_channel::<Request>();
        let (outgoing, replies) = mpsc::channel();
        let (lib_outgoing, library_replies) = mpsc::channel();
        let (link_outgoing, link_replies) = mpsc::channel();
        let (mcp_tx, mcp_commands) = mpsc::channel();
        let req_loop = requests.clone();
        std::thread::Builder::new()
            .name("natki-backend".into())
            .spawn(move || {
                runtime.block_on(async move {
                    let innertube = InnerTube::new();
                    let lyrics = LyricsService::new(innertube.clone());
                    let recommender = Recommender::new(innertube.clone());
                    let library = Library::new();
                    let local = LocalMusic::new(&library.data_dir());
                    let mods = Arc::new(tokio::sync::RwLock::new(modules::load(&library.data_dir())));
                    let link = LinkHub::new(library.clone(), local.clone());
                    // caps concurrent cover decodes so startup shelves never pile up dozens of decoded bitmaps in ram
                    let image_gate = Arc::new(tokio::sync::Semaphore::new(4));
                    // caps concurrent mood category cover prefetches to avoid YouTube rate-limiting
                    let mood_gate = Arc::new(tokio::sync::Semaphore::new(3));

                    // start Natki Link in the background so pairing, mDNS, remote control and library sync stay live
                    let ev_link = link_outgoing.clone();
                    let ev_wake = wake.clone();
                    let ev_req = req_loop.clone();
                    let ev_lib = lib_outgoing.clone();
                    let lib_for_ev = library.clone();
                    link.start(env!("CARGO_PKG_VERSION"), move |event, payload| {
                        match event {
                            "link://changed" | "link://remote" | "link://controller" => {
                                let _ = ev_req.send(Request::LinkState);
                            }
                            "link://paired" => {
                                let _ = ev_req.send(Request::LinkState);
                                let id = payload.get("id").and_then(|v| v.as_str()).unwrap_or_default().to_string();
                                let name = payload.get("name").and_then(|v| v.as_str()).unwrap_or_default().to_string();
                                if !id.is_empty() && ev_link.send(LinkReply::Paired { id, name }).is_ok() {
                                    ev_wake();
                                }
                            }
                            "link://command" => {
                                if ev_link.send(LinkReply::Command(payload)).is_ok() {
                                    ev_wake();
                                }
                            }
                            "link://toast" => {
                                if let Some(msg) = payload.as_str().or_else(|| payload.get("message").and_then(|v| v.as_str())) {
                                    if ev_link.send(LinkReply::Toast(msg.to_string())).is_ok() {
                                        ev_wake();
                                    }
                                }
                            }
                            "library://changed" => {
                                let _ = ev_req.send(Request::Library);
                            }
                            "settings://changed" => {
                                let _ = ev_req.send(Request::GetSettings);
                            }
                            "link://unreachable" => {
                                // a phone answers this computer but can't call it: check the firewall and put it right
                                let (tell, wake) = (ev_link.clone(), ev_wake.clone());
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
                                if let Some(id) = payload.get("id").and_then(|v| v.as_str()).map(str::to_string) {
                                    let ok = payload.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
                                    let result = if ok {
                                        Ok(payload.get("message").and_then(|v| v.as_str()).unwrap_or_default().to_string())
                                    } else {
                                        Err(payload.get("error").and_then(|v| v.as_str()).unwrap_or("Sync failed").to_string())
                                    };
                                    let _ = ev_link.send(LinkReply::SyncResult { id, result });
                                    let _ = ev_req.send(Request::LinkState);
                                    ev_wake();
                                }
                            }
                            _ => {}
                        }
                        let _ = (&ev_lib, &lib_for_ev);
                    })
                    .await;
                    link.window_shown();
                    // a song the app was closed in the middle of last time counts now, and goes to the paired devices with the next sync
                    library.finish_pending_listen().await;

                    // phones reach this computer only once windows firewall lets this exe take calls, asked once per exe
                    {
                        let (tell, wake) = (link_outgoing.clone(), wake.clone());
                        std::thread::spawn(move || {
                            let outcome = crate::firewall::ensure(false);
                            if let Some(msg) = crate::firewall::message(outcome, false) {
                                if tell.send(LinkReply::Toast(msg.into())).is_ok() {
                                    wake();
                                }
                            }
                        });
                    }

                    // send initial settings and link state right away
                    let initial_settings = library.get_settings().await;
                    let downloads_dir = downloads_dir_from_settings(&initial_settings);
                    let offline = OfflineStore::open(&library.data_dir(), downloads_dir);
                    let download_sem = Arc::new(Semaphore::new(MAX_CONCURRENT_DOWNLOADS));
                    let active_downloads: Arc<tokio::sync::Mutex<HashMap<String, AbortHandle>>> = Arc::new(tokio::sync::Mutex::new(HashMap::new()));
                    let consecutive_dl_failures = Arc::new(AtomicUsize::new(0));
                    let stream_busy = Arc::new(AtomicBool::new(false));
                    let smart_protected: Arc<std::sync::RwLock<HashSet<String>>> = Arc::new(std::sync::RwLock::new(HashSet::new()));
                    let smart_failures: Arc<tokio::sync::Mutex<HashMap<String, (u8, Instant)>>> = Arc::new(tokio::sync::Mutex::new(HashMap::new()));
                    let smart_lock = Arc::new(tokio::sync::Mutex::new(()));
                    let smart_active: Arc<tokio::sync::Mutex<Option<AbortHandle>>> = Arc::new(tokio::sync::Mutex::new(None));
                    let spotify = SpotifyStore::open(&library.data_dir());
                    let spotify_sync_lock = Arc::new(tokio::sync::Mutex::new(()));
                    let spotify_active: Arc<tokio::sync::Mutex<Option<AbortHandle>>> = Arc::new(tokio::sync::Mutex::new(None));
                    let apple = AppleMusicStore::open(&library.data_dir());
                    let apple_sync_lock = Arc::new(tokio::sync::Mutex::new(()));
                    let apple_active: Arc<tokio::sync::Mutex<Option<AbortHandle>>> = Arc::new(tokio::sync::Mutex::new(None));
                    let ytmusic = YouTubeMusicStore::open(&library.data_dir());
                    let ytmusic_sync_lock = Arc::new(tokio::sync::Mutex::new(()));
                    let ytmusic_active: Arc<tokio::sync::Mutex<Option<AbortHandle>>> = Arc::new(tokio::sync::Mutex::new(None));
                    let mcp_host = Arc::new(tokio::sync::Mutex::new(crate::mcp::McpHost::new(
                        innertube.clone(),
                        library.clone(),
                        mcp_tx.clone(),
                        outgoing.clone(),
                        wake.clone(),
                    )));
                    mcp_host.lock().await.sync(crate::mcp::mcp_enabled(&initial_settings)).await;
                    let _ = outgoing.send(Reply::Settings(initial_settings.clone()));
                    let _ = outgoing.send(Reply::Session(library.get_session().await));
                    let _ = outgoing.send(Reply::LocalTracks { tracks: local.all().await, scanning: false });
                    let _ = outgoing.send(Reply::Offline(OfflineNews::Snapshot(offline.snapshot())));
                    let _ = outgoing.send(Reply::Spotify(SpotifyNews::Snapshot(spotify.snapshot())));
                    let _ = outgoing.send(Reply::AppleMusic(AppleMusicNews::Snapshot(apple.snapshot())));
                    let _ = outgoing.send(Reply::YouTubeMusic(YouTubeMusicNews::Snapshot(ytmusic.snapshot())));
                    let _ = outgoing.send(Reply::Storage(compute_storage(&library, &local, &offline).await));
                    let _ = link_outgoing.send(LinkReply::State(link.state().await));
                    wake();

                    // background Smart Downloads scheduler: waits 45s after launch so startup/sync/first stream stay uncontended
                    {
                        let sctx = SmartContext {
                            innertube: innertube.clone(),
                            library: library.clone(),
                            local: local.clone(),
                            offline: offline.clone(),
                            download_sem: download_sem.clone(),
                            manual_active: active_downloads.clone(),
                            stream_busy: stream_busy.clone(),
                            protected: smart_protected.clone(),
                            failures: smart_failures.clone(),
                            outgoing: outgoing.clone(),
                            wake: wake.clone(),
                        };
                        let lock_bg = smart_lock.clone();
                        let act_bg = smart_active.clone();
                        tokio::spawn(async move {
                            tokio::time::sleep(SMART_STARTUP_DELAY).await;
                            loop {
                                if offline::smart_config_from_settings(&sctx.library.get_settings().await).enabled {
                                    spawn_smart_cycle(&sctx, &lock_bg, &act_bg).await;
                                }
                                tokio::time::sleep(SMART_TICK_INTERVAL).await;
                            }
                        });
                    }

                    // optional auto-sync on startup (4s delay, >= 5-minute cooldown, never blocks startup)
                    if spotify.should_auto_sync(SpotifyStore::now_unix()) {
                        let sp_bg = spotify.clone();
                        let lock_bg = spotify_sync_lock.clone();
                        let act_bg = spotify_active.clone();
                        let act_bg_clear = act_bg.clone();
                        let svc = SyncServices {
                            innertube: innertube.clone(),
                            library: library.clone(),
                            local: local.clone(),
                            offline: offline.clone(),
                            download_sem: download_sem.clone(),
                            active_downloads: active_downloads.clone(),
                            fail_streak: consecutive_dl_failures.clone(),
                            outgoing: outgoing.clone(),
                            lib_outgoing: lib_outgoing.clone(),
                            wake: wake.clone(),
                        };
                        tokio::spawn(async move {
                            tokio::time::sleep(Duration::from_secs(4)).await;
                            let Ok(guard) = lock_bg.try_lock_owned() else { return };
                            let handle = tokio::spawn(async move {
                                let _guard = guard;
                                run_spotify_account_sync(false, true, &sp_bg, &svc).await;
                                *act_bg_clear.lock().await = None;
                            });
                            *act_bg.lock().await = Some(handle.abort_handle());
                        });
                    }

                    // optional Apple Music auto-sync on startup (5s delay, >= 5-minute cooldown, never blocks startup)
                    if apple.should_auto_sync(AppleMusicStore::now_unix()) {
                        let am_bg = apple.clone();
                        let lock_bg = apple_sync_lock.clone();
                        let act_bg = apple_active.clone();
                        let act_bg_clear = act_bg.clone();
                        let svc = SyncServices {
                            innertube: innertube.clone(),
                            library: library.clone(),
                            local: local.clone(),
                            offline: offline.clone(),
                            download_sem: download_sem.clone(),
                            active_downloads: active_downloads.clone(),
                            fail_streak: consecutive_dl_failures.clone(),
                            outgoing: outgoing.clone(),
                            lib_outgoing: lib_outgoing.clone(),
                            wake: wake.clone(),
                        };
                        tokio::spawn(async move {
                            tokio::time::sleep(Duration::from_secs(5)).await;
                            let Ok(guard) = lock_bg.try_lock_owned() else { return };
                            let handle = tokio::spawn(async move {
                                let _guard = guard;
                                run_apple_account_sync(false, true, &am_bg, &svc).await;
                                *act_bg_clear.lock().await = None;
                            });
                            *act_bg.lock().await = Some(handle.abort_handle());
                        });
                    }

                    // optional YouTube Music auto-sync on startup (6s delay, >= 5-minute cooldown, never blocks startup)
                    if ytmusic.should_auto_sync(YouTubeMusicStore::now_unix()) {
                        let ytm_bg = ytmusic.clone();
                        let lock_bg = ytmusic_sync_lock.clone();
                        let act_bg = ytmusic_active.clone();
                        let act_bg_clear = act_bg.clone();
                        let svc = SyncServices {
                            innertube: innertube.clone(),
                            library: library.clone(),
                            local: local.clone(),
                            offline: offline.clone(),
                            download_sem: download_sem.clone(),
                            active_downloads: active_downloads.clone(),
                            fail_streak: consecutive_dl_failures.clone(),
                            outgoing: outgoing.clone(),
                            lib_outgoing: lib_outgoing.clone(),
                            wake: wake.clone(),
                        };
                        tokio::spawn(async move {
                            tokio::time::sleep(Duration::from_secs(6)).await;
                            let Ok(guard) = lock_bg.try_lock_owned() else { return };
                            let handle = tokio::spawn(async move {
                                let _guard = guard;
                                run_ytmusic_account_sync(false, true, &ytm_bg, &svc).await;
                                *act_bg_clear.lock().await = None;
                            });
                            *act_bg.lock().await = Some(handle.abort_handle());
                        });
                    }

                    // reconcile offline downloads once in the background without blocking startup (cleans orphan .part files and heals renames)
                    {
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

                    // rescan local music folders and imported files in the background without blocking startup
                    {
                        let local_bg = local.clone();
                        let folders = initial_settings.shared_folders.clone();
                        let files = initial_settings.local_files.clone();
                        let out_bg = outgoing.clone();
                        let wk_bg = wake.clone();
                        let req_bg = req_loop.clone();
                        tokio::spawn(async move {
                            if !folders.is_empty() || !files.is_empty() {
                                local_bg.rescan(folders, files).await;
                                let _ = out_bg.send(Reply::LocalTracks { tracks: local_bg.all().await, scanning: false });
                                wk_bg();
                                let _ = req_bg.send(Request::LinkState);
                            }
                        });
                    }

                    while let Some(request) = incoming.recv().await {
                        let mods = mods.clone();
                        let recommender = recommender.clone();
                        let image_gate = image_gate.clone();
                        let mood_gate = mood_gate.clone();
                        let mcp_host = mcp_host.clone();
                        let offline = offline.clone();
                        let download_sem = download_sem.clone();
                        let active_downloads = active_downloads.clone();
                        let consecutive_dl_failures = consecutive_dl_failures.clone();
                        let stream_busy = stream_busy.clone();
                        let smart_protected = smart_protected.clone();
                        let smart_failures = smart_failures.clone();
                        let smart_lock = smart_lock.clone();
                        let smart_active = smart_active.clone();
                        let spotify = spotify.clone();
                        let spotify_sync_lock = spotify_sync_lock.clone();
                        let spotify_active = spotify_active.clone();
                        let apple = apple.clone();
                        let apple_sync_lock = apple_sync_lock.clone();
                        let apple_active = apple_active.clone();
                        let ytmusic = ytmusic.clone();
                        let ytmusic_sync_lock = ytmusic_sync_lock.clone();
                        let ytmusic_active = ytmusic_active.clone();
                        let (innertube, lyrics, library, local, link, outgoing, lib_outgoing, link_outgoing, wake) = (
                            innertube.clone(),
                            lyrics.clone(),
                            library.clone(),
                            local.clone(),
                            link.clone(),
                            outgoing.clone(),
                            lib_outgoing.clone(),
                            link_outgoing.clone(),
                            wake.clone(),
                        );
                        tokio::spawn(async move {
                            let reply = match request {
                                Request::Home => Some(Reply::Home(innertube.home(None).await)),
                                Request::Recommend { hide_explicit } => {
                                    recommend(&recommender, &library, hide_explicit, &outgoing, &wake).await;
                                    None
                                }
                                Request::Image { key, url, width, height, blur, fit } => {
                                    let _permit = image_gate.acquire_owned().await.ok();
                                    let pixels = match own_art(&link, &local, &url).await {
                                        Some(Some(bytes)) => tokio::task::spawn_blocking(move || cover_pixels(&bytes, width, height, blur, false, fit)).await.ok().flatten(),
                                        Some(None) => None,
                                        None => {
                                            let from_offline = if offline.has_cover_url(&url) {
                                                let off_img = offline.clone();
                                                let url_for_off = url.clone();
                                                tokio::task::spawn_blocking(move || {
                                                    let bytes = off_img.cover_bytes_for_url(&url_for_off)?;
                                                    let is_ytimg = url_for_off.contains("i.ytimg.com/");
                                                    cover_pixels(&bytes, width, height, blur, is_ytimg && !fit, fit)
                                                })
                                                .await
                                                .ok()
                                                .flatten()
                                            } else {
                                                None
                                            };
                                            match from_offline {
                                                Some(p) => Some(p),
                                                None => fetch_image(&innertube, url, width, height, blur, fit).await,
                                            }
                                        }
                                    };
                                    Some(Reply::Image { key, pixels })
                                }
                                Request::Lyrics(song, pick) => {
                                    let song_id = song.id.clone();
                                    let query = LyricsQuery::from_song(&song, None, None);
                                    let (mut best, picked) = match pick {
                                        LyricsPick::Provider(p) => {
                                            let found = lyrics.all_candidates(query, &[p]).await.into_iter().next().map(|c| c.lyrics);
                                            if let Some(l) = found.clone() {
                                                lyrics.choose(l, &song_id).await;
                                            }
                                            (found, Some(LyricsSource::Provider(p)))
                                        }
                                        LyricsPick::Module(mid) => {
                                            let module = mods
                                                .read()
                                                .await
                                                .iter()
                                                .find(|m| m.id == mid && m.enabled && m.has_lyrics())
                                                .cloned();
                                            let found = match module {
                                                Some(m) => modules::lyrics(&innertube.http, &m, &track_of(&song)).await,
                                                None => None,
                                            };
                                            if let Some(l) = found.clone() {
                                                lyrics.choose(l, &song_id).await;
                                            }
                                            (found, Some(LyricsSource::Module(mid)))
                                        }
                                        LyricsPick::Auto | LyricsPick::Usual => {
                                            if matches!(pick, LyricsPick::Auto) {
                                                lyrics.forget(&song_id).await;
                                            }
                                            (resolve_auto_lyrics(&song, true, &innertube, &library, &local, &lyrics, &mods).await, None)
                                        }
                                    };
                                    if let Some(ref mut found) = best {
                                        romanize_lyrics(found).await;
                                    }
                                    Some(Reply::Lyrics { song_id, lyrics: best, picked })
                                }
                                Request::ImportLyrics(song) => {
                                    let picked = crate::system::pick_file("Import lyrics", "Lyrics files", &["lrc", "txt"]).await;
                                    if let Some(path) = picked {
                                        let song_id = song.id.clone();
                                        let title = song.title.clone();
                                        let data_dir = library.data_dir();
                                        let res = tokio::task::spawn_blocking(move || {
                                            let len = std::fs::metadata(&path).map_err(|_| "Couldn't read that lyrics file.".to_string())?.len();
                                            if len > offline::MAX_LYRICS_BYTES as u64 {
                                                return Err("That lyrics file is too large.".to_string());
                                            }
                                            let raw = std::fs::read_to_string(&path).map_err(|_| "Couldn't read that lyrics file.".to_string())?;
                                            let mut parsed = natki_core::lyrics::parser::LyricsParser::parse(&raw, LyricsProvider::Module)
                                                .filter(|l| !l.lines.is_empty())
                                                .ok_or_else(|| "That lyrics file is empty.".to_string())?;
                                            offline::save_lyrics(&data_dir, &song_id, &raw)?;
                                            parsed.provider_name = IMPORTED_LYRICS_NAME.into();
                                            Ok(parsed)
                                        })
                                        .await
                                        .unwrap_or_else(|_| Err("Couldn't read that lyrics file.".to_string()));
                                        match res {
                                            Ok(mut found) => {
                                                lyrics.forget(&song.id).await;
                                                romanize_lyrics(&mut found).await;
                                                let _ = outgoing.send(Reply::Toast(format!("Imported lyrics for {title}.")));
                                                Some(Reply::Lyrics { song_id: song.id, lyrics: Some(found), picked: None })
                                            }
                                            Err(message) => Some(Reply::Toast(message)),
                                        }
                                    } else {
                                        None
                                    }
                                }
                                Request::RemoveImportedLyrics(song) => {
                                    let song_id = song.id.clone();
                                    let removed = offline::remove_lyrics(&library.data_dir(), &song_id);
                                    if removed {
                                        let _ = outgoing.send(Reply::Toast("Removed imported lyrics.".into()));
                                    }
                                    lyrics.forget(&song_id).await;
                                    let mut best = resolve_auto_lyrics(&song, false, &innertube, &library, &local, &lyrics, &mods).await;
                                    if let Some(ref mut found) = best {
                                        romanize_lyrics(found).await;
                                    }
                                    Some(Reply::Lyrics { song_id, lyrics: best, picked: None })
                                }
                                Request::LyricsScan(song) => {
                                    let song_id = song.id.clone();
                                    let settings = library.get_settings().await;
                                    let providers = settings.ordered_enabled_providers();
                                    let order_first = settings.prefs.pointer("/nowPlaying/lyricsOrderOverride").and_then(Value::as_bool).unwrap_or(false);
                                    let query = LyricsQuery::from_song(&song, None, None);
                                    let lyric_mods: Vec<Module> = mods
                                        .read()
                                        .await
                                        .iter()
                                        .filter(|m| m.enabled && m.has_lyrics())
                                        .cloned()
                                        .collect();
                                    let mod_task = async {
                                        let track = track_of(&song);
                                        let mut out = Vec::new();
                                        for m in lyric_mods {
                                            if let Some(l) = modules::lyrics(&innertube.http, &m, &track).await {
                                                out.push((m.id, l));
                                            }
                                        }
                                        out
                                    };
                                    let (all, mod_hits) = tokio::join!(
                                        lyrics.all_candidates(query.clone(), &providers),
                                        mod_task,
                                    );
                                    let found = all.iter().map(|c| (c.provider, c.lyrics.sync_raw)).collect();
                                    let module_found = mod_hits.iter().map(|(id, l)| (id.clone(), l.sync_raw)).collect();
                                    let mut recovered = mod_hits
                                        .into_iter()
                                        .next()
                                        .map(|(_, l)| l)
                                        .or_else(|| LyricsService::pick_best(&all, &query, providers.len(), order_first).map(|c| c.lyrics));
                                    if let Some(ref mut l) = recovered {
                                        romanize_lyrics(l).await;
                                    }
                                    Some(Reply::LyricsScan { song_id, found, module_found, recovered })
                                }
                                Request::SetLyricsOffset { song_id, offset_ms } => {
                                    library.set_lyrics_offset(&song_id, offset_ms).await;
                                    if lib_outgoing.send(LibraryReply::Snapshot(library.snapshot().await)).is_ok() {
                                        wake();
                                    }
                                    None
                                }
                                Request::Canvas { song, high_quality } => {
                                    let clip = crate::canvas::song_clip(&innertube.http, &song, high_quality).await;
                                    Some(Reply::Canvas { song_id: song.id, clip })
                                }
                                Request::CollectionCanvas { key, title, artist, is_album, first_song, high_quality } => {
                                    let clip = crate::canvas::collection_clip(&innertube.http, &key, &title, &artist, is_album, first_song.as_ref(), high_quality).await;
                                    Some(Reply::CollectionCanvas { key, clip })
                                }
                                Request::Stream { song, high_quality, fresh } => {
                                    let _busy = BusyFlagGuard::new(&stream_busy);
                                    let song_id = song.id.clone();
                                    if fresh {
                                        innertube.invalidate_stream(&song_id).await;
                                    }
                                    let mut result = linked_or_local(&link, &local, &song).await;
                                    // offline-first lookup: O(1) ram check + lazy stat(), zero network requests on hit
                                    if result.is_none() && song.source.is_none() {
                                        match offline.lookup_for_playback(&song_id) {
                                            LookupResult::Ready { entry, path } => {
                                                if let Some(buffer) = StreamBuffer::from_file(path) {
                                                    let file_size = Some(buffer.len());
                                                    let meta = StreamMeta {
                                                        provider: "Offline (Natki)".into(),
                                                        codec: entry.codec,
                                                        mime: Some(entry.mime),
                                                        sample_rate: None,
                                                        bitrate: None,
                                                        loudness_db: entry.loudness_db,
                                                        file_size,
                                                        media_id: song_id.clone(),
                                                        device: None,
                                                    };
                                                    result = Some(Ok(Playable {
                                                        buffer,
                                                        duration: entry.duration_secs.or_else(|| song.duration.map(|d| d as f64)),
                                                        loudness_db: entry.loudness_db,
                                                        meta,
                                                    }));
                                                } else {
                                                    offline.mark_broken(&song_id);
                                                    let _ = outgoing.send(Reply::Offline(OfflineNews::Snapshot(offline.snapshot())));
                                                    let _ = outgoing.send(Reply::Toast("Local file is damaged — streaming online instead.".into()));
                                                    wake();
                                                }
                                            }
                                            LookupResult::Broken { .. } => {
                                                let _ = outgoing.send(Reply::Offline(OfflineNews::Snapshot(offline.snapshot())));
                                                let _ = outgoing.send(Reply::Toast("Local file is damaged — streaming online instead.".into()));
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
                                    // a module that plays songs gets the next go, and youtube plays what none of them have
                                    if result.is_none() && song.source.is_none() {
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
                                    let result = match result {
                                        Some(r) => r,
                                        None => start_stream(&innertube, &song, high_quality).await,
                                    };
                                    Some(Reply::Stream { song_id, result })
                                }
                                Request::Recover => {
                                    innertube.recover().await;
                                    None
                                }
                                Request::Collection(id) => {
                                    let result = load_collection(&innertube, &library, &id).await;
                                    Some(Reply::Collection { id, result })
                                }
                                // youtube music's own radio for the song, the queue that plays after a single pick
                                Request::Next(song_id) => {
                                    let endpoint = WatchEndpoint {
                                        video_id: Some(song_id.clone()),
                                        playlist_id: Some(format!("RDAMVM{song_id}")),
                                        params: Some("wAEB".into()),
                                        index: None,
                                    };
                                    Some(Reply::Next { result: innertube.next(endpoint, None).await, song_id })
                                }
                                // the radio's next page when there is one, otherwise a fresh radio from the queue's last song
                                Request::More { seed, continuation } => {
                                    let endpoint = WatchEndpoint {
                                        video_id: Some(seed.clone()),
                                        playlist_id: Some(format!("RDAMVM{seed}")),
                                        params: Some("wAEB".into()),
                                        index: None,
                                    };
                                    Some(Reply::More { result: innertube.next(endpoint, continuation).await, seed })
                                }
                                Request::Library => {
                                    library.reload().await;
                                    if lib_outgoing.send(LibraryReply::Snapshot(library.snapshot().await)).is_ok() {
                                        wake();
                                    }
                                    None
                                }
                                Request::SetPlaylistCover { playlist_id, cover } => {
                                    library.reload().await;
                                    library.set_playlist_cover(&playlist_id, cover).await;
                                    if lib_outgoing.send(LibraryReply::Snapshot(library.snapshot().await)).is_ok() {
                                        wake();
                                    }
                                    None
                                }
                                Request::SaveFromDevice(song) => {
                                    let device = song.source.as_deref().and_then(|s| s.strip_prefix("link:")).unwrap_or_default().to_string();
                                    let note = link.save_file(&device, &song).await.unwrap_or_else(|e| e);
                                    // the music folder may have just been made and added, and the shell's copy of the settings has to know
                                    let _ = outgoing.send(Reply::Settings(library.get_settings().await));
                                    let _ = link_outgoing.send(LinkReply::State(link.state().await));
                                    Some(Reply::Toast(note))
                                }
                                Request::Outputs => tokio::task::spawn_blocking(crate::audio::output_devices).await.ok().map(Reply::Outputs),
                                Request::PickPicture => {
                                    let picked = crate::system::pick_file("Choose a playlist cover", "Pictures", &["png", "jpg", "jpeg", "webp"]).await;
                                    picked.map(Reply::PickedPicture)
                                }
                                Request::PickPlaylistCover { playlist_id } => {
                                    pick_and_save_cover(&library, &playlist_id, &lib_outgoing, &wake).await;
                                    None
                                }
                                Request::Playlist(edit) => {
                                    let note = match edit {
                                        PlaylistEdit::AddAll { songs, playlist_id, name } => {
                                            let count = songs.len();
                                            library.add_all_to_playlist(songs, &playlist_id).await;
                                            Some(if count == 1 { format!("Added to {name}.") } else { format!("Added {count} songs to {name}.") })
                                        }
                                        PlaylistEdit::Remove { song_id, playlist_id } => {
                                            library.remove_from_playlist(&song_id, &playlist_id).await;
                                            Some("Taken out of the playlist.".to_string())
                                        }
                                        PlaylistEdit::Move { playlist_id, song_id, onto } => {
                                            if playlist_id == LOCAL_LIKED_ID {
                                                library.move_in_liked(&song_id, &onto).await;
                                            } else {
                                                library.move_in_playlist(&playlist_id, &song_id, &onto).await;
                                            }
                                            None
                                        }
                                        PlaylistEdit::Edit { id, name, description, cover } => {
                                            library.edit_playlist(&id, name, description).await;
                                            match cover {
                                                Some(pick) => apply_cover(&library, &id, pick).await,
                                                None => None,
                                            }
                                        }
                                        PlaylistEdit::Create { id, name, description, cover, songs } => {
                                            library.create_playlist(id.clone(), name.clone(), description, None).await;
                                            if !songs.is_empty() {
                                                library.add_all_to_playlist(songs, &id).await;
                                            }
                                            let trouble = match cover {
                                                Some(pick) => apply_cover(&library, &id, pick).await,
                                                None => None,
                                            };
                                            trouble.or_else(|| Some(format!("Made \u{201c}{name}\u{201d}.")))
                                        }
                                        PlaylistEdit::Delete(id) => {
                                            library.delete_playlist(&id).await;
                                            Some("Playlist deleted.".to_string())
                                        }
                                        PlaylistEdit::TogglePin(id) => {
                                            library.toggle_pin(&id).await;
                                            None
                                        }
                                        PlaylistEdit::ToggleInMine(id) => Some(if library.toggle_in_my_playlists(&id).await {
                                            "Added to your playlists.".to_string()
                                        } else {
                                            "Removed from your playlists. It stays in From devices.".to_string()
                                        }),
                                        PlaylistEdit::ToggleSavedCollection { id, kind, title, subtitle, cover } => {
                                            let saved = library.toggle_saved_collection(id, kind, title, subtitle, cover).await;
                                            let noun = match kind {
                                                SavedCollectionKind::Album => "album",
                                                SavedCollectionKind::Playlist => "playlist",
                                            };
                                            Some(if saved {
                                                format!("Saved {noun} to your library.")
                                            } else {
                                                format!("Removed {noun} from your library.")
                                            })
                                        }
                                        PlaylistEdit::RemoveSavedCollection { id, kind } => {
                                            let removed = library.remove_saved_collection(kind, &id).await;
                                            removed.then(|| "Removed from your library.".to_string())
                                        }
                                    };
                                    if lib_outgoing.send(LibraryReply::Snapshot(library.snapshot().await)).is_ok() {
                                        wake();
                                    }
                                    note.map(Reply::Toast)
                                }
                                Request::ToggleLike(song) => {
                                    library.toggle_like(song).await;
                                    if lib_outgoing.send(LibraryReply::Snapshot(library.snapshot().await)).is_ok() {
                                        wake();
                                    }
                                    None
                                }
                                Request::RecordPlay { song, at } => {
                                    offline.touch_played(&song.id, at);
                                    library.record_play(song, at).await;
                                    None
                                }
                                Request::CheckpointListen(pending) => {
                                    library.checkpoint_listen(&pending);
                                    None
                                }
                                Request::SaveSession(session) => {
                                    library.save_session(session).await;
                                    None
                                }
                                Request::RecordListen { song, started_ms, listened_ms } => {
                                    library.record_listen(song, started_ms, listened_ms).await;
                                    None
                                }
                                Request::GetSettings => Some(Reply::Settings(library.get_settings().await)),
                                Request::UpdateSettings(settings) => {
                                    let prev = library.get_settings().await;
                                    let saved = library.update_settings(settings).await;
                                    // a phone this computer steers takes the change too, without holding up the save
                                    let hub = link.clone();
                                    tokio::spawn(async move { hub.follow_settings().await });
                                    if saved.shared_folders != prev.shared_folders || saved.local_files != prev.local_files {
                                        local.rescan(saved.shared_folders.clone(), saved.local_files.clone()).await;
                                        let _ = outgoing.send(Reply::LocalTracks { tracks: local.all().await, scanning: false });
                                        let _ = link_outgoing.send(LinkReply::State(link.state().await));
                                    }
                                    mcp_host.lock().await.sync(crate::mcp::mcp_enabled(&saved)).await;
                                    let prev_smart = offline::smart_config_from_settings(&prev);
                                    let next_smart = offline::smart_config_from_settings(&saved);
                                    if prev_smart.enabled && !next_smart.enabled {
                                        if let Some(h) = smart_active.lock().await.take() {
                                            h.abort();
                                        }
                                    } else if next_smart.enabled && next_smart != prev_smart {
                                        let sctx = SmartContext {
                                            innertube: innertube.clone(),
                                            library: library.clone(),
                                            local: local.clone(),
                                            offline: offline.clone(),
                                            download_sem: download_sem.clone(),
                                            manual_active: active_downloads.clone(),
                                            stream_busy: stream_busy.clone(),
                                            protected: smart_protected.clone(),
                                            failures: smart_failures.clone(),
                                            outgoing: outgoing.clone(),
                                            wake: wake.clone(),
                                        };
                                        spawn_smart_cycle(&sctx, &smart_lock, &smart_active).await;
                                    }
                                    Some(Reply::Settings(saved))
                                }
                                Request::StorageStats => Some(Reply::Storage(compute_storage(&library, &local, &offline).await)),
                                Request::ClearCache => {
                                    let cleared = clear_covers_cache(&library);
                                    let stats = compute_storage(&library, &local, &offline).await;
                                    let _ = outgoing.send(Reply::Storage(stats));
                                    Some(Reply::Toast(if cleared > 0 {
                                        format!("Cleared cached files ({} freed).", format_bytes(cleared))
                                    } else {
                                        "Cache is already clean.".into()
                                    }))
                                }
                                Request::DownloadSong { song, high_quality } => {
                                    consecutive_dl_failures.store(0, Ordering::Release);
                                    let _ = enqueue_offline_download(
                                        song,
                                        high_quality,
                                        false,
                                        &innertube,
                                        &offline,
                                        &library,
                                        &local,
                                        &download_sem,
                                        &active_downloads,
                                        &consecutive_dl_failures,
                                        &outgoing,
                                        &wake,
                                    )
                                    .await;
                                    None
                                }
                                Request::DownloadBatch { songs, high_quality } => {
                                    consecutive_dl_failures.store(0, Ordering::Release);
                                    let is_batch = songs.len() > 1;
                                    let mut queued = 0usize;
                                    for song in songs {
                                        if enqueue_offline_download(
                                            song,
                                            high_quality,
                                            is_batch,
                                            &innertube,
                                            &offline,
                                            &library,
                                            &local,
                                            &download_sem,
                                            &active_downloads,
                                            &consecutive_dl_failures,
                                            &outgoing,
                                            &wake,
                                        )
                                        .await
                                        {
                                            queued += 1;
                                        }
                                    }
                                    if queued == 0 {
                                        Some(Reply::Toast("All songs are already downloaded or downloading.".into()))
                                    } else {
                                        None
                                    }
                                }
                                Request::DownloadAllLibrary { high_quality } => {
                                    let songs = library.all_library_songs().await;
                                    if songs.is_empty() {
                                        Some(Reply::Toast("No downloadable songs in your library yet.".into()))
                                    } else {
                                        consecutive_dl_failures.store(0, Ordering::Release);
                                        let is_batch = songs.len() > 1;
                                        let mut queued = 0usize;
                                        for song in songs {
                                            if enqueue_offline_download(
                                                song,
                                                high_quality,
                                                is_batch,
                                                &innertube,
                                                &offline,
                                                &library,
                                                &local,
                                                &download_sem,
                                                &active_downloads,
                                                &consecutive_dl_failures,
                                                &outgoing,
                                                &wake,
                                            )
                                            .await
                                            {
                                                queued += 1;
                                            }
                                        }
                                        if queued == 0 {
                                            Some(Reply::Toast("All library songs are already downloaded or downloading.".into()))
                                        } else {
                                            None
                                        }
                                    }
                                }
                                Request::CancelDownload(song_id) => {
                                    let aborted = {
                                        let mut active = active_downloads.lock().await;
                                        active.remove(&song_id).map(|h| h.abort()).is_some()
                                    };
                                    if aborted {
                                        let _ = outgoing.send(Reply::Offline(OfflineNews::Finished {
                                            song_id,
                                            ok: false,
                                            message: Some("Download cancelled.".into()),
                                        }));
                                        wake();
                                    }
                                    None
                                }
                                Request::CancelAllDownloads => {
                                    let cancelled: Vec<String> = {
                                        let mut active = active_downloads.lock().await;
                                        active.drain().map(|(id, h)| {
                                            h.abort();
                                            id
                                        }).collect()
                                    };
                                    for song_id in cancelled {
                                        let _ = outgoing.send(Reply::Offline(OfflineNews::Finished {
                                            song_id,
                                            ok: false,
                                            message: None,
                                        }));
                                    }
                                    Some(Reply::Toast("Cancelled active downloads.".into()))
                                }
                                Request::RemoveOffline { song_id, delete_file } => {
                                    let removed = offline.remove(&song_id, delete_file);
                                    let _ = outgoing.send(Reply::Offline(OfflineNews::Snapshot(offline.snapshot())));
                                    let _ = outgoing.send(Reply::Storage(compute_storage(&library, &local, &offline).await));
                                    if removed.is_some() {
                                        Some(Reply::Toast(if delete_file { "Removed downloaded file.".into() } else { "Removed from offline index.".into() }))
                                    } else {
                                        None
                                    }
                                }
                                Request::PromoteOffline(song_id) => {
                                    match promote_smart_song_to_manual(&song_id, &offline).await {
                                        Ok(true) => {
                                            let _ = outgoing.send(Reply::Offline(OfflineNews::Snapshot(offline.snapshot())));
                                            let _ = outgoing.send(Reply::Storage(compute_storage(&library, &local, &offline).await));
                                            Some(Reply::Toast("Saved permanently to Downloads.".into()))
                                        }
                                        Ok(false) => None,
                                        Err(msg) => Some(Reply::Toast(msg)),
                                    }
                                }
                                Request::ClearSmartDownloads => {
                                    if let Some(h) = smart_active.lock().await.take() {
                                        h.abort();
                                    }
                                    let off_work = offline.clone();
                                    let (count, freed) = tokio::task::spawn_blocking(move || off_work.clear_smart())
                                        .await
                                        .unwrap_or((0, 0));
                                    let _ = outgoing.send(Reply::Offline(OfflineNews::Snapshot(offline.snapshot())));
                                    let _ = outgoing.send(Reply::Storage(compute_storage(&library, &local, &offline).await));
                                    Some(Reply::Toast(if count > 0 {
                                        format!("Cleared {count} smart downloads ({} freed).", format_bytes(freed))
                                    } else {
                                        "No smart downloads to clear.".into()
                                    }))
                                }
                                Request::RunSmartDownloadsNow => {
                                    if offline::smart_config_from_settings(&library.get_settings().await).enabled {
                                        let sctx = SmartContext {
                                            innertube: innertube.clone(),
                                            library: library.clone(),
                                            local: local.clone(),
                                            offline: offline.clone(),
                                            download_sem: download_sem.clone(),
                                            manual_active: active_downloads.clone(),
                                            stream_busy: stream_busy.clone(),
                                            protected: smart_protected.clone(),
                                            failures: smart_failures.clone(),
                                            outgoing: outgoing.clone(),
                                            wake: wake.clone(),
                                        };
                                        spawn_smart_cycle(&sctx, &smart_lock, &smart_active).await;
                                        Some(Reply::Toast("Updating Smart Downloads in the background.".into()))
                                    } else {
                                        None
                                    }
                                }
                                Request::SetSmartProtected(song_ids) => {
                                    if let Ok(mut guard) = smart_protected.write() {
                                        *guard = song_ids.into_iter().collect();
                                    }
                                    None
                                }
                                Request::VerifyOffline => {
                                    let off_work = offline.clone();
                                    let rep = tokio::task::spawn_blocking(move || off_work.reconcile()).await.unwrap_or_default();
                                    let _ = outgoing.send(Reply::Offline(OfflineNews::Snapshot(offline.snapshot())));
                                    let _ = outgoing.send(Reply::Storage(compute_storage(&library, &local, &offline).await));
                                    let msg = if rep.changed() {
                                        format!("Verified downloads: {} healed, {} updated, {} removed, {} damaged.", rep.healed, rep.updated, rep.removed, rep.broken)
                                    } else {
                                        "All downloads look good.".into()
                                    };
                                    Some(Reply::Toast(msg))
                                }
                                Request::ClearOffline { delete_files } => {
                                    if let Some(h) = smart_active.lock().await.take() {
                                        h.abort();
                                    }
                                    {
                                        let mut active = active_downloads.lock().await;
                                        for (_, h) in active.drain() {
                                            h.abort();
                                        }
                                    }
                                    let (count, freed) = offline.clear_all(delete_files);
                                    let _ = outgoing.send(Reply::Offline(OfflineNews::Snapshot(offline.snapshot())));
                                    let _ = outgoing.send(Reply::Storage(compute_storage(&library, &local, &offline).await));
                                    Some(Reply::Toast(if count > 0 {
                                        format!("Cleared {count} downloads ({} freed).", format_bytes(freed))
                                    } else {
                                        "No offline downloads to clear.".into()
                                    }))
                                }
                                Request::PickDownloadsDir => {
                                    if let Some(folder) = crate::system::pick_folder("Choose downloads folder").await {
                                        let path = folder.to_string_lossy().into_owned();
                                        offline.set_downloads_dir(folder);
                                        let mut s = library.get_settings().await;
                                        set_json_path(&mut s.prefs, &["storage", "downloadsDir"], json!(path));
                                        let saved = library.update_settings(s).await;
                                        let _ = outgoing.send(Reply::Settings(saved));
                                        let _ = outgoing.send(Reply::Offline(OfflineNews::Snapshot(offline.snapshot())));
                                        let _ = outgoing.send(Reply::Storage(compute_storage(&library, &local, &offline).await));
                                        let _ = outgoing.send(Reply::Toast("Updated offline downloads folder.".into()));
                                        wake();
                                    }
                                    None
                                }
                                Request::ExportUserData => {
                                    export_user_data(&library, &outgoing, &wake).await;
                                    None
                                }
                                Request::ImportUserData => {
                                    import_user_data(&library, &outgoing, &lib_outgoing, &wake).await;
                                    None
                                }
                                Request::LocalTracks => Some(Reply::LocalTracks { tracks: local.all().await, scanning: false }),
                                Request::PickMusicFolder => {
                                    if let Some(folder) = crate::system::pick_folder("Add a music folder").await {
                                        let path = folder.to_string_lossy().into_owned();
                                        let mut s = library.get_settings().await;
                                        if !s.shared_folders.contains(&path) {
                                            s.shared_folders.push(path);
                                            let saved = library.update_settings(s).await;
                                            let _ = outgoing.send(Reply::Settings(saved.clone()));
                                            let _ = outgoing.send(Reply::LocalTracks { tracks: local.all().await, scanning: true });
                                            wake();
                                            let count = local.rescan(saved.shared_folders.clone(), saved.local_files.clone()).await;
                                            let _ = outgoing.send(Reply::LocalTracks { tracks: local.all().await, scanning: false });
                                            let _ = outgoing.send(Reply::Storage(compute_storage(&library, &local, &offline).await));
                                            let _ = link_outgoing.send(LinkReply::State(link.state().await));
                                            let _ = outgoing.send(Reply::Toast(format!("Indexed {count} local tracks.")));
                                            wake();
                                        }
                                    }
                                    None
                                }
                                Request::PickLocalFiles => {
                                    let picked = crate::system::pick_files("Import audio files (plays straight from disk)", "Audio files", natki_core::local::AUDIO).await;
                                    if !picked.is_empty() {
                                        let mut s = library.get_settings().await;
                                        let mut added = 0usize;
                                        for p in picked {
                                            let path = p.to_string_lossy().into_owned();
                                            if !s.local_files.contains(&path) {
                                                s.local_files.push(path);
                                                added += 1;
                                            }
                                        }
                                        if added > 0 {
                                            let saved = library.update_settings(s).await;
                                            let _ = outgoing.send(Reply::Settings(saved.clone()));
                                            let _ = outgoing.send(Reply::LocalTracks { tracks: local.all().await, scanning: true });
                                            wake();
                                            local.rescan(saved.shared_folders.clone(), saved.local_files.clone()).await;
                                            let _ = outgoing.send(Reply::LocalTracks { tracks: local.all().await, scanning: false });
                                            let _ = outgoing.send(Reply::Storage(compute_storage(&library, &local, &offline).await));
                                            let _ = link_outgoing.send(LinkReply::State(link.state().await));
                                            let msg = if added == 1 { "Imported 1 song in-place.".into() } else { format!("Imported {added} songs in-place.") };
                                            let _ = outgoing.send(Reply::Toast(msg));
                                            wake();
                                        }
                                    }
                                    None
                                }
                                Request::ScanOsLocal => {
                                    let _ = outgoing.send(Reply::LocalTracks { tracks: local.all().await, scanning: true });
                                    let _ = outgoing.send(Reply::Toast("Scanning your device for music...".into()));
                                    wake();
                                    let mut s = library.get_settings().await;
                                    let (found_folders, count) = local.scan_os(s.shared_folders.clone(), s.local_files.clone()).await;
                                    let mut new_folders = 0usize;
                                    for f in found_folders {
                                        if !s.shared_folders.contains(&f) {
                                            s.shared_folders.push(f);
                                            new_folders += 1;
                                        }
                                    }
                                    if new_folders > 0 {
                                        let saved = library.update_settings(s).await;
                                        let _ = outgoing.send(Reply::Settings(saved));
                                    }
                                    let _ = outgoing.send(Reply::LocalTracks { tracks: local.all().await, scanning: false });
                                    let _ = outgoing.send(Reply::Storage(compute_storage(&library, &local, &offline).await));
                                    let _ = link_outgoing.send(LinkReply::State(link.state().await));
                                    Some(Reply::Toast(format!("Found {count} local songs.")))
                                }
                                Request::RemoveLocalFolder(folder) => {
                                    let mut s = library.get_settings().await;
                                    s.shared_folders.retain(|f| f != &folder);
                                    let saved = library.update_settings(s).await;
                                    let _ = outgoing.send(Reply::Settings(saved.clone()));
                                    local.rescan(saved.shared_folders.clone(), saved.local_files.clone()).await;
                                    let _ = outgoing.send(Reply::LocalTracks { tracks: local.all().await, scanning: false });
                                    let _ = outgoing.send(Reply::Storage(compute_storage(&library, &local, &offline).await));
                                    let _ = link_outgoing.send(LinkReply::State(link.state().await));
                                    wake();
                                    None
                                }
                                Request::RemoveLocalFile(file) => {
                                    let mut s = library.get_settings().await;
                                    s.local_files.retain(|f| f != &file);
                                    let saved = library.update_settings(s).await;
                                    let _ = outgoing.send(Reply::Settings(saved.clone()));
                                    local.rescan(saved.shared_folders.clone(), saved.local_files.clone()).await;
                                    let _ = outgoing.send(Reply::LocalTracks { tracks: local.all().await, scanning: false });
                                    let _ = outgoing.send(Reply::Storage(compute_storage(&library, &local, &offline).await));
                                    let _ = link_outgoing.send(LinkReply::State(link.state().await));
                                    wake();
                                    None
                                }
                                Request::RescanLocal => {
                                    let s = library.get_settings().await;
                                    let _ = outgoing.send(Reply::LocalTracks { tracks: local.all().await, scanning: true });
                                    wake();
                                    let count = local.rescan(s.shared_folders, s.local_files).await;
                                    let _ = outgoing.send(Reply::LocalTracks { tracks: local.all().await, scanning: false });
                                    let _ = link_outgoing.send(LinkReply::State(link.state().await));
                                    let _ = outgoing.send(Reply::Storage(compute_storage(&library, &local, &offline).await));
                                    Some(Reply::Toast(format!("Indexed {count} local tracks.")))
                                }
                                Request::LinkState => {
                                    if link_outgoing.send(LinkReply::State(link.state().await)).is_ok() {
                                        wake();
                                    }
                                    None
                                }
                                Request::LinkOpenPairing => {
                                    let res = link.open_pairing().await;
                                    let _ = link_outgoing.send(LinkReply::PairingResult(res));
                                    let _ = link_outgoing.send(LinkReply::State(link.state().await));
                                    wake();
                                    None
                                }
                                Request::LinkClosePairing => {
                                    link.close_pairing().await;
                                    if link_outgoing.send(LinkReply::State(link.state().await)).is_ok() {
                                        wake();
                                    }
                                    None
                                }
                                Request::LinkPair { peer_id, address, code } => {
                                    let res = link.pair(peer_id, address, code).await;
                                    let _ = link_outgoing.send(LinkReply::PairResult(res));
                                    let _ = link_outgoing.send(LinkReply::State(link.state().await));
                                    wake();
                                    None
                                }
                                Request::LinkUpdateDevice { id, patch } => {
                                    link.update_device(&id, patch).await;
                                    if link_outgoing.send(LinkReply::State(link.state().await)).is_ok() {
                                        wake();
                                    }
                                    None
                                }
                                Request::LinkUnlink(id) => {
                                    link.unlink(&id).await;
                                    if link_outgoing.send(LinkReply::State(link.state().await)).is_ok() {
                                        wake();
                                    }
                                    None
                                }
                                Request::LinkSync(id) => {
                                    let result = link.sync(&id).await;
                                    let _ = link_outgoing.send(LinkReply::SyncResult { id, result });
                                    let _ = link_outgoing.send(LinkReply::State(link.state().await));
                                    let _ = lib_outgoing.send(LibraryReply::Snapshot(library.snapshot().await));
                                    wake();
                                    None
                                }
                                Request::LinkSyncProfile(id) => {
                                    let _ = link.sync_profile_from_device(&id).await;
                                    let _ = link_outgoing.send(LinkReply::State(link.state().await));
                                    wake();
                                    None
                                }
                                Request::LinkRemoteStart(id) => {
                                    if let Err(e) = link.remote_start(&id).await {
                                        let _ = link_outgoing.send(LinkReply::RemoteError(e));
                                    }
                                    let _ = link_outgoing.send(LinkReply::State(link.state().await));
                                    wake();
                                    None
                                }
                                Request::LinkRemoteStop => {
                                    link.remote_stop().await;
                                    if link_outgoing.send(LinkReply::State(link.state().await)).is_ok() {
                                        wake();
                                    }
                                    None
                                }
                                Request::LinkRemoteWatch(open) => {
                                    link.remote_watch(open);
                                    if open {
                                        link.poll_remote().await;
                                        if link_outgoing.send(LinkReply::State(link.state().await)).is_ok() {
                                            wake();
                                        }
                                    }
                                    None
                                }
                                Request::LinkRemoteCommand { action, position, value } => {
                                    let mut body = json!({ "action": action });
                                    if let Some(pos) = position {
                                        body["position"] = json!((pos * 1000.0).round() as i64);
                                    }
                                    if let Some(value) = value {
                                        body["value"] = value;
                                    }
                                    if let Err(e) = link.remote_call("/control", Some(body)).await {
                                        let _ = link_outgoing.send(LinkReply::RemoteError(e));
                                    }
                                    link.poll_remote().await;
                                    if link_outgoing.send(LinkReply::State(link.state().await)).is_ok() {
                                        wake();
                                    }
                                    None
                                }
                                Request::LinkRemoteQueue { action, index } => {
                                    let path = if action == "remove" { "/remove" } else { "/jump" };
                                    if let Err(e) = link.remote_call(path, Some(json!({ "index": index }))).await {
                                        let _ = link_outgoing.send(LinkReply::RemoteError(e));
                                    }
                                    link.poll_remote().await;
                                    if link_outgoing.send(LinkReply::State(link.state().await)).is_ok() {
                                        wake();
                                    }
                                    None
                                }
                                Request::LinkHandOver { id, songs, index, position } => {
                                    if let Err(e) = link.hand_over(&id, songs, index, position).await {
                                        let _ = link_outgoing.send(LinkReply::RemoteError(e));
                                    }
                                    if link_outgoing.send(LinkReply::State(link.state().await)).is_ok() {
                                        wake();
                                    }
                                    None
                                }
                                Request::LinkRemotePlay { songs, index, position, mode, title } => {
                                    if let Err(e) = link.remote_play(songs, index, position, &mode, title).await {
                                        let _ = link_outgoing.send(LinkReply::RemoteError(e));
                                    }
                                    link.poll_remote().await;
                                    if link_outgoing.send(LinkReply::State(link.state().await)).is_ok() {
                                        wake();
                                    }
                                    None
                                }
                                Request::LinkUpdatePlayer(mirror) => {
                                    link.update_player(mirror).await;
                                    None
                                }
                                Request::NowPlaying(accounts, listen) => {
                                    scrobble::now_playing(&innertube.http, &accounts, &listen).await;
                                    None
                                }
                                Request::Scrobble(accounts, listen) => match scrobble::scrobble(&innertube.http, &accounts, &listen).await {
                                    Ok(()) => None,
                                    Err(site) => Some(Reply::Integration(IntegrationNews::ScrobbleFailed(site))),
                                },
                                Request::LastfmConnect { key, secret } => Some(Reply::Integration(lastfm_sign_in(&innertube.http, &key, &secret).await)),
                                Request::Search { query, filter, hide_explicit } => {
                                    let result = match filter.as_deref() {
                                        None => innertube.search_summary(&query).await.map(|s| {
                                            let top = s.top.filter(|item| !hide_explicit || !is_explicit_item(item));
                                            let sections = s
                                                .sections
                                                .into_iter()
                                                .filter_map(|mut sec| {
                                                    sec.items = strip_explicit(sec.items, hide_explicit);
                                                    (!sec.items.is_empty()).then_some(sec)
                                                })
                                                .collect();
                                            SearchOutcome {
                                                top,
                                                sections,
                                                items: Vec::new(),
                                                corrected_query: s.corrected_query,
                                                did_you_mean: s.did_you_mean,
                                                continuation: None,
                                            }
                                        }),
                                        Some(f) => innertube.search(&query, f).await.map(|r| SearchOutcome {
                                            items: strip_explicit(r.items, hide_explicit),
                                            continuation: r.continuation,
                                            ..SearchOutcome::default()
                                        }),
                                    };
                                    Some(Reply::Search { query, filter, result: result.map_err(|_| "Couldn't search right now. Check your connection and try again.".to_string()) })
                                }
                                Request::SearchMore { query, filter, token, hide_explicit } => {
                                    let result = innertube
                                        .search_continuation(&token)
                                        .await
                                        .map(|r| (strip_explicit(r.items, hide_explicit), r.continuation))
                                        .map_err(|_| "Couldn't load more results right now.".to_string());
                                    Some(Reply::SearchMore { query, filter, result })
                                }
                                Request::SearchSuggestions { query, hide_explicit } => match innertube.search_suggestions(&query).await {
                                    Ok(mut suggestions) => {
                                        suggestions.items = strip_explicit(suggestions.items, hide_explicit);
                                        Some(Reply::SearchSuggestions { query, suggestions })
                                    }
                                    Err(_) => None,
                                },
                                Request::Moods => Some(Reply::Moods(innertube.moods_and_genres().await.map_err(|_| "Couldn't load the categories.".to_string()))),
                                Request::Category { browse_id, params } => {
                                    let result = innertube.browse_section(&browse_id, params.as_deref()).await.map_err(|_| "Couldn't open this category. Try again.".to_string());
                                    Some(Reply::Category { browse_id, result })
                                }
                                Request::MoodCovers { browse_id, params } => {
                                    let _permit = mood_gate.acquire_owned().await.ok();
                                    let covers = match innertube.browse_section(&browse_id, params.as_deref()).await {
                                        Ok(items) => pick_mood_covers(&items),
                                        Err(_) => Vec::new(),
                                    };
                                    Some(Reply::MoodCovers { browse_id, params, covers })
                                }
                                Request::Artist(id) => {
                                    let result = match innertube.artist(&id).await {
                                        Ok(page) => {
                                            // publish apple music editorial immediately for logo, still and bio before any fallback video lookup
                                            let http = innertube.http.clone();
                                            let artist_name = page.artist.title.clone();
                                            let top_songs = crate::pages::artist::artist_songs(&page);
                                            let out = outgoing.clone();
                                            let wk = wake.clone();
                                            let aid = id.clone();
                                            tokio::spawn(async move {
                                                let mut apple = crate::canvas::lookup_artist_editorial(&http, &artist_name).await;
                                                if apple.is_some() && out.send(Reply::ArtistEditorial { id: aid.clone(), apple: apple.clone() }).is_ok() {
                                                    wk();
                                                }
                                                let has_video = apple.as_ref().and_then(|a| a.preferred_video()).is_some();
                                                if !has_video {
                                                    if let Some(fb) = crate::canvas::lookup_artist_fallback_video(&http, &artist_name, &top_songs).await {
                                                        apple.get_or_insert_with(Default::default).video = Some(fb);
                                                        if out.send(Reply::ArtistEditorial { id: aid, apple }).is_ok() {
                                                            wk();
                                                        }
                                                    }
                                                }
                                            });
                                            Ok(ArtistData { page, apple: None })
                                        }
                                        Err(_) => Err("Couldn't open this artist. Check your connection and try again.".to_string()),
                                    };
                                    Some(Reply::Artist { id, result })
                                }
                                Request::ArtistEditorial { id, name } => {
                                    let apple = crate::canvas::lookup_artist_editorial(&innertube.http, &name).await;
                                    apple.map(|a| Reply::ArtistEditorial { id, apple: Some(a) })
                                }
                                Request::ArtistClip { id, url, high_quality } => {
                                    let tier = if high_quality { "hq" } else { "lq" };
                                    let side = if high_quality { 1080 } else { 540 };
                                    let clip = crate::canvas::save_clip(&innertube.http, format!("{tier}_artist_{id}"), url, side, 28).await;
                                    Some(Reply::ArtistClip { id, clip })
                                }
                                Request::SongAbout(song) => {
                                    let song_id = song.id.clone();
                                    let out = outgoing.clone();
                                    let wk = wake.clone();
                                    natki_core::song_about::load(&innertube, &song, move |about| {
                                        if out.send(Reply::SongAbout { song_id: song_id.clone(), about }).is_ok() {
                                            wk();
                                        }
                                    })
                                    .await;
                                    None
                                }
                                Request::VideoStream { song, high_quality } => {
                                    let song_id = song.id.clone();
                                    let stream = match innertube.find_music_video_id(&song).await {
                                        Some(vid) => innertube.video_stream(&vid, high_quality).await.ok(),
                                        None => None,
                                    };
                                    Some(Reply::VideoStream { song_id, stream })
                                }
                                Request::Modules => Some(Reply::Modules(mods.read().await.clone())),
                                Request::ModuleAdd(link) => match modules::fetch(&innertube.http, &library.data_dir(), &link).await {
                                    Ok(module) => {
                                        let mut list = mods.write().await;
                                        let name = module.name.clone();
                                        for old in list.iter().filter(|m| m.id == module.id && m.dir != module.dir) {
                                            modules::remove_files(old);
                                        }
                                        list.retain(|m| m.id != module.id);
                                        list.push(module);
                                        let _ = modules::save(&library.data_dir(), &list);
                                        let _ = outgoing.send(Reply::Toast(format!("Added {name}.")));
                                        Some(Reply::Modules(list.clone()))
                                    }
                                    Err(message) => Some(Reply::Toast(message)),
                                },
                                Request::ModulePickFile => {
                                    let picked = crate::system::pick_file("Import a module", "Module archives", &["zip", "natki", "mochy", "json"]).await;
                                    if let Some(path) = picked {
                                        let data_dir = library.data_dir();
                                        let res = tokio::task::spawn_blocking(move || modules::install_file(&data_dir, &path))
                                            .await
                                            .unwrap_or_else(|_| Err("Couldn't read that module.".into()));
                                        match res {
                                            Ok(module) => {
                                                let mut list = mods.write().await;
                                                let name = module.name.clone();
                                                for old in list.iter().filter(|m| m.id == module.id && m.dir != module.dir) {
                                                    modules::remove_files(old);
                                                }
                                                list.retain(|m| m.id != module.id);
                                                list.push(module);
                                                let _ = modules::save(&library.data_dir(), &list);
                                                let _ = outgoing.send(Reply::Toast(format!("Added {name}.")));
                                                Some(Reply::Modules(list.clone()))
                                            }
                                            Err(message) => Some(Reply::Toast(message)),
                                        }
                                    } else {
                                        Some(Reply::Modules(mods.read().await.clone()))
                                    }
                                }
                                Request::ModuleSave(module) => {
                                    let mut list = mods.write().await;
                                    if let Some(slot) = list.iter_mut().find(|m| m.id == module.id) {
                                        *slot = module;
                                    }
                                    let _ = modules::save(&library.data_dir(), &list);
                                    Some(Reply::Modules(list.clone()))
                                }
                                Request::ModuleRemove(id) => {
                                    let mut list = mods.write().await;
                                    for removed in list.iter().filter(|m| m.id == id) {
                                        modules::remove_files(removed);
                                    }
                                    list.retain(|m| m.id != id);
                                    let _ = modules::save(&library.data_dir(), &list);
                                    Some(Reply::Modules(list.clone()))
                                }
                                Request::Profile(edit) => {
                                    let news = tokio::task::spawn_blocking(move || match edit {
                                        ProfileEdit::Create(name) => profiles::create(&name).map(|_| ProfileNews::Changed(profiles::load())).unwrap_or_else(ProfileNews::Failed),
                                        ProfileEdit::Rename { id, name } => profiles::rename(&id, &name).map(|_| ProfileNews::Changed(profiles::load())).unwrap_or_else(ProfileNews::Failed),
                                        ProfileEdit::Delete(id) => profiles::delete(&id).map(|_| ProfileNews::Changed(profiles::load())).unwrap_or_else(ProfileNews::Failed),
                                        ProfileEdit::Passcode { id, code } => profiles::set_passcode(&id, code.as_deref()).map(|_| ProfileNews::Changed(profiles::load())).unwrap_or_else(ProfileNews::Failed),
                                        ProfileEdit::Check { id, code } => ProfileNews::Checked { result: profiles::check(&id, &code), id },
                                    })
                                    .await
                                    .unwrap_or_else(|_| ProfileNews::Failed("Something went wrong with the profiles. Try again.".into()));
                                    Some(Reply::Profiles(news))
                                }
                                Request::CheckUpdate { previews, manual } => {
                                    let news = match updater::check(&innertube.http, env!("CARGO_PKG_VERSION"), previews).await {
                                        Ok(Some(release)) => UpdateNews::Available(release),
                                        Ok(None) => UpdateNews::UpToDate { manual },
                                        Err(message) => UpdateNews::CheckFailed { message, manual },
                                    };
                                    Some(Reply::Update(news))
                                }
                                Request::DownloadUpdate(release) => {
                                    // progress goes out every couple of percent so the settings card moves without flooding the ui
                                    let last = std::sync::atomic::AtomicU32::new(0);
                                    let (tx, wk) = (outgoing.clone(), wake.clone());
                                    let result = updater::download(&innertube.http, &release, |p| {
                                        let step = (p * 50.0) as u32;
                                        if last.swap(step, std::sync::atomic::Ordering::Relaxed) != step && tx.send(Reply::Update(UpdateNews::Progress(p))).is_ok() {
                                            wk();
                                        }
                                    })
                                    .await;
                                    Some(Reply::Update(match result {
                                        Ok(prepared) => UpdateNews::Ready(prepared),
                                        Err(message) => UpdateNews::Failed(message),
                                    }))
                                }
                                Request::ListenbrainzCheck(token) => {
                                    Some(Reply::Integration(IntegrationNews::ListenbrainzChecked(scrobble::listenbrainz_user(&innertube.http, &token).await)))
                                }
                                Request::McpRestart => {
                                    let current = library.get_settings().await;
                                    mcp_host.lock().await.stop();
                                    mcp_host.lock().await.sync(crate::mcp::mcp_enabled(&current)).await;
                                    None
                                }
                                Request::SpotifySaveConfig(cfg) => {
                                    spotify.save_config(cfg);
                                    Some(Reply::Spotify(SpotifyNews::Snapshot(spotify.snapshot())))
                                }
                                Request::SpotifyDisconnect => {
                                    if let Some(h) = spotify_active.lock().await.take() {
                                        h.abort();
                                    }
                                    spotify.disconnect();
                                    let _ = outgoing.send(Reply::Spotify(SpotifyNews::Connecting(false)));
                                    let _ = outgoing.send(Reply::Spotify(SpotifyNews::Snapshot(spotify.snapshot())));
                                    Some(Reply::Toast("Disconnected Spotify.".into()))
                                }
                                Request::SpotifyCancel => {
                                    if let Some(h) = spotify_active.lock().await.take() {
                                        h.abort();
                                    }
                                    let _ = outgoing.send(Reply::Spotify(SpotifyNews::Connecting(false)));
                                    Some(Reply::Spotify(SpotifyNews::Finished {
                                        ok: false,
                                        message: "Spotify sync cancelled.".into(),
                                    }))
                                }
                                Request::SpotifyConnect => {
                                    if let Some(old) = spotify_active.lock().await.take() {
                                        old.abort();
                                    }
                                    let _ = outgoing.send(Reply::Spotify(SpotifyNews::Connecting(true)));
                                    let _ = outgoing.send(Reply::Spotify(SpotifyNews::Snapshot(spotify.snapshot())));
                                    wake();

                                    let sp_c = spotify.clone();
                                    let it_c = innertube.clone();
                                    let out_c = outgoing.clone();
                                    let wk_c = wake.clone();
                                    let act_c = spotify_active.clone();
                                    let handle = tokio::spawn(async move {
                                        let res = spotify_webview_connect(&it_c.http, &sp_c, &out_c, &wk_c).await;
                                        *act_c.lock().await = None;
                                        let _ = out_c.send(Reply::Spotify(SpotifyNews::Connecting(false)));
                                        let _ = out_c.send(Reply::Spotify(SpotifyNews::Snapshot(sp_c.snapshot())));
                                        match res {
                                            Ok(name) => {
                                                let _ = out_c.send(Reply::Toast(format!("Spotify connected as {name}.")));
                                            }
                                            Err(msg) => {
                                                let _ = out_c.send(Reply::Toast(msg));
                                            }
                                        }
                                        wk_c();
                                    });
                                    *spotify_active.lock().await = Some(handle.abort_handle());
                                    None
                                }
                                Request::SpotifySync { full } => {
                                    let Ok(guard) = spotify_sync_lock.clone().try_lock_owned() else {
                                        return;
                                    };
                                    let act_c = spotify_active.clone();
                                    let sp_c = spotify.clone();
                                    let svc = SyncServices {
                                        innertube: innertube.clone(),
                                        library: library.clone(),
                                        local: local.clone(),
                                        offline: offline.clone(),
                                        download_sem: download_sem.clone(),
                                        active_downloads: active_downloads.clone(),
                                        fail_streak: consecutive_dl_failures.clone(),
                                        outgoing: outgoing.clone(),
                                        lib_outgoing: lib_outgoing.clone(),
                                        wake: wake.clone(),
                                    };
                                    let act_clear = act_c.clone();
                                    let handle = tokio::spawn(async move {
                                        let _guard = guard;
                                        run_spotify_account_sync(full, false, &sp_c, &svc).await;
                                        *act_clear.lock().await = None;
                                    });
                                    *act_c.lock().await = Some(handle.abort_handle());
                                    None
                                }
                                Request::SpotifyImportFile => {
                                    let picked = crate::system::pick_file("Import Spotify CSV or JSON", "Spotify export", &["csv", "json"]).await;
                                    let Some(path) = picked else {
                                        return;
                                    };
                                    let raw = match tokio::fs::read_to_string(&path).await {
                                        Ok(s) => s,
                                        Err(e) => {
                                            let _ = outgoing.send(Reply::Toast(format!("Couldn't read file ({e}).")));
                                            wake();
                                            return;
                                        }
                                    };
                                    let filename = path.file_name().and_then(|s| s.to_str()).unwrap_or("import.csv");
                                    let (name, tracks, is_liked) = match spotify::parse_import_file(&raw, filename) {
                                        Ok(parsed) => parsed,
                                        Err(msg) => {
                                            let _ = outgoing.send(Reply::Toast(msg));
                                            wake();
                                            return;
                                        }
                                    };
                                    let Ok(guard) = spotify_sync_lock.clone().try_lock_owned() else {
                                        let _ = outgoing.send(Reply::Toast("A Spotify sync is already running.".into()));
                                        wake();
                                        return;
                                    };
                                    let act_c = spotify_active.clone();
                                    let act_clear = act_c.clone();
                                    let store_c = SyncStore::Spotify(spotify.clone());
                                    let svc = SyncServices {
                                        innertube: innertube.clone(),
                                        library: library.clone(),
                                        local: local.clone(),
                                        offline: offline.clone(),
                                        download_sem: download_sem.clone(),
                                        active_downloads: active_downloads.clone(),
                                        fail_streak: consecutive_dl_failures.clone(),
                                        outgoing: outgoing.clone(),
                                        lib_outgoing: lib_outgoing.clone(),
                                        wake: wake.clone(),
                                    };
                                    let handle = tokio::spawn(async move {
                                        let _guard = guard;
                                        let source_key = format!("file:{}", name);
                                        run_sync_list_import(
                                            SyncListImport { source_key, title: name, cover_url: None, tracks, as_liked: is_liked },
                                            &store_c,
                                            &svc,
                                        )
                                        .await;
                                        *act_clear.lock().await = None;
                                    });
                                    *act_c.lock().await = Some(handle.abort_handle());
                                    None
                                }
                                Request::SpotifyImportLink(url) => {
                                    let trimmed = url.trim().to_string();
                                    if trimmed.is_empty() {
                                        Some(Reply::Toast("Paste a Spotify playlist, album, or track link first.".into()))
                                    } else {
                                        let Ok(guard) = spotify_sync_lock.clone().try_lock_owned() else {
                                            let _ = outgoing.send(Reply::Toast("A Spotify sync is already running.".into()));
                                            wake();
                                            return;
                                        };
                                        let act_c = spotify_active.clone();
                                        let act_clear = act_c.clone();
                                        let store_c = SyncStore::Spotify(spotify.clone());
                                        let svc = SyncServices {
                                            innertube: innertube.clone(),
                                            library: library.clone(),
                                            local: local.clone(),
                                            offline: offline.clone(),
                                            download_sem: download_sem.clone(),
                                            active_downloads: active_downloads.clone(),
                                            fail_streak: consecutive_dl_failures.clone(),
                                            outgoing: outgoing.clone(),
                                            lib_outgoing: lib_outgoing.clone(),
                                            wake: wake.clone(),
                                        };
                                        let handle = tokio::spawn(async move {
                                            let _guard = guard;
                                            store_c.emit_progress(&svc, "Fetching Spotify link...".into(), 0, 0, 0, 0);
                                            match spotify::fetch_public_link(&svc.innertube.http, &trimmed).await {
                                                Ok((kind, title, cover_url, tracks)) => {
                                                    let as_liked = kind == SpotifyLinkKind::Track;
                                                    let source_key = format!("link:{trimmed}");
                                                    run_sync_list_import(
                                                        SyncListImport { source_key, title, cover_url, tracks, as_liked },
                                                        &store_c,
                                                        &svc,
                                                    )
                                                    .await;
                                                }
                                                Err(msg) => store_c.emit_finished(&svc, false, msg),
                                            }
                                            *act_clear.lock().await = None;
                                        });
                                        *act_c.lock().await = Some(handle.abort_handle());
                                        None
                                    }
                                }
                                Request::SpotifyUndo => {
                                    if let Some(batch) = spotify.take_undo() {
                                        let reverted = library
                                            .undo_spotify_sync(&batch.liked_ids, &batch.created_playlist_ids, &batch.added_to_playlists)
                                            .await;
                                        let _ = lib_outgoing.send(LibraryReply::Snapshot(library.snapshot().await));
                                        let _ = outgoing.send(Reply::Spotify(SpotifyNews::Snapshot(spotify.snapshot())));
                                        Some(Reply::Toast(format!("Undid last Spotify sync ({reverted} items reverted).")))
                                    } else {
                                        Some(Reply::Toast("Nothing to undo.".into()))
                                    }
                                }
                                Request::SpotifyClearUnmatched => {
                                    spotify.clear_unmatched();
                                    Some(Reply::Spotify(SpotifyNews::Snapshot(spotify.snapshot())))
                                }
                                Request::SpotifyFetchRemotePlaylists => {
                                    let res = spotify::fetch_playlists_session(&innertube.http, &spotify).await;
                                    if let Ok(ref list) = res {
                                        spotify.set_cached_playlists(list.clone());
                                        let _ = outgoing.send(Reply::Spotify(SpotifyNews::Snapshot(spotify.snapshot())));
                                    }
                                    Some(Reply::Spotify(SpotifyNews::RemotePlaylists(res)))
                                }
                                Request::SpotifyFetchRemoteTracks { collection_id } => {
                                    let result = if collection_id == spotify::LIKED_COLLECTION_ID {
                                        let empty = std::collections::HashSet::new();
                                        spotify::fetch_liked_tracks_session(&innertube.http, &spotify, &empty, false).await
                                    } else {
                                        spotify::fetch_playlist_tracks_session(&innertube.http, &spotify, &collection_id).await
                                    };
                                    Some(Reply::Spotify(SpotifyNews::RemoteTracks { collection_id, result }))
                                }
                                Request::SpotifyCandidates(track) => {
                                    let source_id = track.source_id.clone();
                                    let candidates = spotify::find_candidates(&innertube, &track).await;
                                    Some(Reply::Spotify(SpotifyNews::Candidates { source_id, candidates }))
                                }
                                Request::SpotifyPinMatch { track, song } => {
                                    spotify.pin_match(track.source_id, song.clone());
                                    if let Some(pid) = track.target_playlist_id {
                                        library.add_all_to_playlist(vec![song.clone()], &pid).await;
                                    } else {
                                        library.like_songs_batch(vec![song.clone()]).await;
                                    }
                                    if spotify.config().auto_download_synced {
                                        let hq = library.get_settings().await.high_quality_audio;
                                        let _ = enqueue_offline_download(
                                            song,
                                            hq,
                                            false,
                                            &innertube,
                                            &offline,
                                            &library,
                                            &local,
                                            &download_sem,
                                            &active_downloads,
                                            &consecutive_dl_failures,
                                            &outgoing,
                                            &wake,
                                        )
                                        .await;
                                    }
                                    let _ = lib_outgoing.send(LibraryReply::Snapshot(library.snapshot().await));
                                    let _ = outgoing.send(Reply::Spotify(SpotifyNews::Snapshot(spotify.snapshot())));
                                    Some(Reply::Toast("Pinned chosen version.".into()))
                                }
                                Request::AppleMusicSaveConfig(cfg) => {
                                    apple.save_config(cfg);
                                    Some(Reply::AppleMusic(AppleMusicNews::Snapshot(apple.snapshot())))
                                }
                                Request::AppleMusicDisconnect => {
                                    if let Some(h) = apple_active.lock().await.take() {
                                        h.abort();
                                    }
                                    apple.disconnect();
                                    let _ = outgoing.send(Reply::AppleMusic(AppleMusicNews::Connecting(false)));
                                    let _ = outgoing.send(Reply::AppleMusic(AppleMusicNews::Snapshot(apple.snapshot())));
                                    Some(Reply::Toast("Disconnected Apple Music.".into()))
                                }
                                Request::AppleMusicCancel => {
                                    if let Some(h) = apple_active.lock().await.take() {
                                        h.abort();
                                    }
                                    let _ = outgoing.send(Reply::AppleMusic(AppleMusicNews::Connecting(false)));
                                    Some(Reply::AppleMusic(AppleMusicNews::Finished {
                                        ok: false,
                                        message: "Apple Music sync cancelled.".into(),
                                    }))
                                }
                                Request::AppleMusicConnect => {
                                    if let Some(old) = apple_active.lock().await.take() {
                                        old.abort();
                                    }
                                    let _ = outgoing.send(Reply::AppleMusic(AppleMusicNews::Connecting(true)));
                                    let _ = outgoing.send(Reply::AppleMusic(AppleMusicNews::Snapshot(apple.snapshot())));
                                    wake();

                                    let am_c = apple.clone();
                                    let it_c = innertube.clone();
                                    let out_c = outgoing.clone();
                                    let wk_c = wake.clone();
                                    let act_c = apple_active.clone();
                                    let handle = tokio::spawn(async move {
                                        let res = apple_webview_connect(&it_c.http, &am_c, &out_c, &wk_c).await;
                                        *act_c.lock().await = None;
                                        let _ = out_c.send(Reply::AppleMusic(AppleMusicNews::Connecting(false)));
                                        let _ = out_c.send(Reply::AppleMusic(AppleMusicNews::Snapshot(am_c.snapshot())));
                                        match res {
                                            Ok(name) => {
                                                let _ = out_c.send(Reply::Toast(format!("Apple Music connected as {name}.")));
                                            }
                                            Err(msg) => {
                                                let _ = out_c.send(Reply::Toast(msg));
                                            }
                                        }
                                        wk_c();
                                    });
                                    *apple_active.lock().await = Some(handle.abort_handle());
                                    None
                                }
                                Request::AppleMusicConnectToken(raw_token) => {
                                    if let Err(msg) = apple.set_manual_token(raw_token) {
                                        Some(Reply::Toast(msg))
                                    } else {
                                        let _ = outgoing.send(Reply::AppleMusic(AppleMusicNews::Connecting(true)));
                                        let _ = outgoing.send(Reply::AppleMusic(AppleMusicNews::Snapshot(apple.snapshot())));
                                        wake();
                                        let am_c = apple.clone();
                                        let it_c = innertube.clone();
                                        let out_c = outgoing.clone();
                                        let wk_c = wake.clone();
                                        let act_c = apple_active.clone();
                                        let handle = tokio::spawn(async move {
                                            let res = apple_music::verify_session(&it_c.http, &am_c).await;
                                            if res.is_ok() {
                                                let playlists = apple_music::fetch_playlists_session(&it_c.http, &am_c).await;
                                                if let Ok(ref list) = playlists {
                                                    am_c.set_cached_playlists(list.clone());
                                                }
                                                let _ = out_c.send(Reply::AppleMusic(AppleMusicNews::RemotePlaylists(playlists)));
                                            }
                                            *act_c.lock().await = None;
                                            let _ = out_c.send(Reply::AppleMusic(AppleMusicNews::Connecting(false)));
                                            let _ = out_c.send(Reply::AppleMusic(AppleMusicNews::Snapshot(am_c.snapshot())));
                                            match res {
                                                Ok(name) => {
                                                    let _ = out_c.send(Reply::Toast(format!("Apple Music connected as {name}.")));
                                                }
                                                Err(msg) => {
                                                    let _ = out_c.send(Reply::Toast(msg));
                                                }
                                            }
                                            wk_c();
                                        });
                                        *apple_active.lock().await = Some(handle.abort_handle());
                                        None
                                    }
                                }
                                Request::AppleMusicSync { full } => {
                                    let Ok(guard) = apple_sync_lock.clone().try_lock_owned() else {
                                        return;
                                    };
                                    let act_c = apple_active.clone();
                                    let am_c = apple.clone();
                                    let svc = SyncServices {
                                        innertube: innertube.clone(),
                                        library: library.clone(),
                                        local: local.clone(),
                                        offline: offline.clone(),
                                        download_sem: download_sem.clone(),
                                        active_downloads: active_downloads.clone(),
                                        fail_streak: consecutive_dl_failures.clone(),
                                        outgoing: outgoing.clone(),
                                        lib_outgoing: lib_outgoing.clone(),
                                        wake: wake.clone(),
                                    };
                                    let act_clear = act_c.clone();
                                    let handle = tokio::spawn(async move {
                                        let _guard = guard;
                                        run_apple_account_sync(full, false, &am_c, &svc).await;
                                        *act_clear.lock().await = None;
                                    });
                                    *act_c.lock().await = Some(handle.abort_handle());
                                    None
                                }
                                Request::AppleMusicImportFile => {
                                    let picked = crate::system::pick_file("Import Apple Music XML, CSV, or JSON", "Apple Music export", &["xml", "csv", "json"]).await;
                                    let Some(path) = picked else {
                                        return;
                                    };
                                    let raw = match tokio::fs::read_to_string(&path).await {
                                        Ok(s) => s,
                                        Err(e) => {
                                            let _ = outgoing.send(Reply::Toast(format!("Couldn't read file ({e}).")));
                                            wake();
                                            return;
                                        }
                                    };
                                    let filename = path.file_name().and_then(|s| s.to_str()).unwrap_or("library.xml");
                                    let (name, tracks, as_liked) = match apple_music::parse_import_file(&raw, filename) {
                                        Ok(parsed) => parsed,
                                        Err(msg) => {
                                            let _ = outgoing.send(Reply::Toast(msg));
                                            wake();
                                            return;
                                        }
                                    };
                                    let Ok(guard) = apple_sync_lock.clone().try_lock_owned() else {
                                        let _ = outgoing.send(Reply::Toast("An Apple Music sync is already running.".into()));
                                        wake();
                                        return;
                                    };
                                    let act_c = apple_active.clone();
                                    let act_clear = act_c.clone();
                                    let store_c = SyncStore::AppleMusic(apple.clone());
                                    let svc = SyncServices {
                                        innertube: innertube.clone(),
                                        library: library.clone(),
                                        local: local.clone(),
                                        offline: offline.clone(),
                                        download_sem: download_sem.clone(),
                                        active_downloads: active_downloads.clone(),
                                        fail_streak: consecutive_dl_failures.clone(),
                                        outgoing: outgoing.clone(),
                                        lib_outgoing: lib_outgoing.clone(),
                                        wake: wake.clone(),
                                    };
                                    let handle = tokio::spawn(async move {
                                        let _guard = guard;
                                        let source_key = format!("file:am:{name}");
                                        run_sync_list_import(
                                            SyncListImport { source_key, title: name, cover_url: None, tracks, as_liked },
                                            &store_c,
                                            &svc,
                                        )
                                        .await;
                                        *act_clear.lock().await = None;
                                    });
                                    *act_c.lock().await = Some(handle.abort_handle());
                                    None
                                }
                                Request::AppleMusicImportLink(url) => {
                                    let trimmed = url.trim().to_string();
                                    if trimmed.is_empty() {
                                        Some(Reply::Toast("Paste an Apple Music playlist, album, or song link first.".into()))
                                    } else {
                                        let Ok(guard) = apple_sync_lock.clone().try_lock_owned() else {
                                            let _ = outgoing.send(Reply::Toast("An Apple Music sync is already running.".into()));
                                            wake();
                                            return;
                                        };
                                        let act_c = apple_active.clone();
                                        let act_clear = act_c.clone();
                                        let am_for_link = apple.clone();
                                        let store_c = SyncStore::AppleMusic(apple.clone());
                                        let svc = SyncServices {
                                            innertube: innertube.clone(),
                                            library: library.clone(),
                                            local: local.clone(),
                                            offline: offline.clone(),
                                            download_sem: download_sem.clone(),
                                            active_downloads: active_downloads.clone(),
                                            fail_streak: consecutive_dl_failures.clone(),
                                            outgoing: outgoing.clone(),
                                            lib_outgoing: lib_outgoing.clone(),
                                            wake: wake.clone(),
                                        };
                                        let handle = tokio::spawn(async move {
                                            let _guard = guard;
                                            store_c.emit_progress(&svc, "Fetching Apple Music link...".into(), 0, 0, 0, 0);
                                            match apple_music::fetch_public_link(&svc.innertube.http, &am_for_link, &trimmed).await {
                                                Ok((kind, title, cover_url, tracks)) => {
                                                    let as_liked = kind == AppleMusicLinkKind::Song;
                                                    let source_key = format!("link:am:{trimmed}");
                                                    run_sync_list_import(
                                                        SyncListImport { source_key, title, cover_url, tracks, as_liked },
                                                        &store_c,
                                                        &svc,
                                                    )
                                                    .await;
                                                }
                                                Err(msg) => store_c.emit_finished(&svc, false, msg),
                                            }
                                            *act_clear.lock().await = None;
                                        });
                                        *act_c.lock().await = Some(handle.abort_handle());
                                        None
                                    }
                                }
                                Request::AppleMusicUndo => {
                                    if let Some(batch) = apple.take_undo() {
                                        let reverted = library
                                            .undo_spotify_sync(&batch.liked_ids, &batch.created_playlist_ids, &batch.added_to_playlists)
                                            .await;
                                        let _ = lib_outgoing.send(LibraryReply::Snapshot(library.snapshot().await));
                                        let _ = outgoing.send(Reply::AppleMusic(AppleMusicNews::Snapshot(apple.snapshot())));
                                        Some(Reply::Toast(format!("Undid last Apple Music sync ({reverted} items reverted).")))
                                    } else {
                                        Some(Reply::Toast("Nothing to undo.".into()))
                                    }
                                }
                                Request::AppleMusicClearUnmatched => {
                                    apple.clear_unmatched();
                                    Some(Reply::AppleMusic(AppleMusicNews::Snapshot(apple.snapshot())))
                                }
                                Request::AppleMusicFetchRemotePlaylists => {
                                    let res = apple_music::fetch_playlists_session(&innertube.http, &apple).await;
                                    if let Ok(ref list) = res {
                                        apple.set_cached_playlists(list.clone());
                                    }
                                    let _ = outgoing.send(Reply::AppleMusic(AppleMusicNews::Snapshot(apple.snapshot())));
                                    Some(Reply::AppleMusic(AppleMusicNews::RemotePlaylists(res)))
                                }
                                Request::AppleMusicFetchRemoteTracks { collection_id } => {
                                    let result = if collection_id == apple_music::LIBRARY_SONGS_COLLECTION_ID {
                                        let empty = std::collections::HashSet::new();
                                        apple_music::fetch_library_songs_session(&innertube.http, &apple, &empty, false).await
                                    } else {
                                        apple_music::fetch_playlist_tracks_session(&innertube.http, &apple, &collection_id).await
                                    };
                                    let _ = outgoing.send(Reply::AppleMusic(AppleMusicNews::Snapshot(apple.snapshot())));
                                    Some(Reply::AppleMusic(AppleMusicNews::RemoteTracks { collection_id, result }))
                                }
                                Request::AppleMusicCandidates(track) => {
                                    let source_id = track.source_id.clone();
                                    let candidates = apple_music::find_candidates(&innertube, &track).await;
                                    Some(Reply::AppleMusic(AppleMusicNews::Candidates { source_id, candidates }))
                                }
                                Request::AppleMusicPinMatch { track, song } => {
                                    apple.pin_match(track.source_id, song.clone());
                                    if let Some(pid) = track.target_playlist_id {
                                        library.add_all_to_playlist(vec![song.clone()], &pid).await;
                                    } else {
                                        library.like_songs_batch(vec![song.clone()]).await;
                                    }
                                    if apple.config().auto_download_synced {
                                        let hq = library.get_settings().await.high_quality_audio;
                                        let _ = enqueue_offline_download(
                                            song,
                                            hq,
                                            false,
                                            &innertube,
                                            &offline,
                                            &library,
                                            &local,
                                            &download_sem,
                                            &active_downloads,
                                            &consecutive_dl_failures,
                                            &outgoing,
                                            &wake,
                                        )
                                        .await;
                                    }
                                    let _ = lib_outgoing.send(LibraryReply::Snapshot(library.snapshot().await));
                                    let _ = outgoing.send(Reply::AppleMusic(AppleMusicNews::Snapshot(apple.snapshot())));
                                    Some(Reply::Toast("Pinned chosen version.".into()))
                                }
                                Request::YtMusicSaveConfig(cfg) => {
                                    ytmusic.save_config(cfg);
                                    Some(Reply::YouTubeMusic(YouTubeMusicNews::Snapshot(ytmusic.snapshot())))
                                }
                                Request::YtMusicDisconnect => {
                                    if let Some(h) = ytmusic_active.lock().await.take() {
                                        h.abort();
                                    }
                                    ytmusic.disconnect();
                                    let _ = outgoing.send(Reply::YouTubeMusic(YouTubeMusicNews::Connecting(false)));
                                    let _ = outgoing.send(Reply::YouTubeMusic(YouTubeMusicNews::Snapshot(ytmusic.snapshot())));
                                    Some(Reply::Toast("Disconnected YouTube Music.".into()))
                                }
                                Request::YtMusicCancel => {
                                    if let Some(h) = ytmusic_active.lock().await.take() {
                                        h.abort();
                                    }
                                    let _ = outgoing.send(Reply::YouTubeMusic(YouTubeMusicNews::Connecting(false)));
                                    Some(Reply::YouTubeMusic(YouTubeMusicNews::Finished {
                                        ok: false,
                                        message: "YouTube Music sync cancelled.".into(),
                                    }))
                                }
                                Request::YtMusicConnect => {
                                    let act_c = ytmusic_active.clone();
                                    let act_clear = act_c.clone();
                                    let ytm_c = ytmusic.clone();
                                    let out_c = outgoing.clone();
                                    let http_c = innertube.http.clone();
                                    let wake_c = wake.clone();
                                    let _ = outgoing.send(Reply::YouTubeMusic(YouTubeMusicNews::Connecting(true)));
                                    let _ = outgoing.send(Reply::YouTubeMusic(YouTubeMusicNews::Snapshot(ytmusic.snapshot())));
                                    let handle = tokio::spawn(async move {
                                        match ytmusic_webview_connect(&http_c, &ytm_c, &out_c, &wake_c).await {
                                            Ok(name) => {
                                                let _ = out_c.send(Reply::Toast(format!("YouTube Music connected as {name}.")));
                                            }
                                            Err(msg) => {
                                                crate::diag::log(&format!("ytmusic connect failed: {msg}"));
                                                let _ = out_c.send(Reply::Toast(msg));
                                            }
                                        }
                                        let _ = out_c.send(Reply::YouTubeMusic(YouTubeMusicNews::Connecting(false)));
                                        let _ = out_c.send(Reply::YouTubeMusic(YouTubeMusicNews::Snapshot(ytm_c.snapshot())));
                                        wake_c();
                                        *act_clear.lock().await = None;
                                    });
                                    *act_c.lock().await = Some(handle.abort_handle());
                                    None
                                }
                                Request::YtMusicConnectCookie(raw_cookie) => {
                                    if let Err(msg) = ytmusic.set_manual_cookie(raw_cookie) {
                                        Some(Reply::Toast(msg))
                                    } else {
                                        let ytm_c = ytmusic.clone();
                                        let out_c = outgoing.clone();
                                        let http_c = innertube.http.clone();
                                        let wake_c = wake.clone();
                                        let _ = outgoing.send(Reply::YouTubeMusic(YouTubeMusicNews::Connecting(true)));
                                        let _ = outgoing.send(Reply::YouTubeMusic(YouTubeMusicNews::Snapshot(ytmusic.snapshot())));
                                        tokio::spawn(async move {
                                            match youtube_music::verify_session(&http_c, &ytm_c).await {
                                                Ok(name) => {
                                                    let playlists = youtube_music::fetch_playlists_session(&http_c, &ytm_c).await;
                                                    if let Ok(ref list) = playlists {
                                                        ytm_c.set_cached_playlists(list.clone());
                                                    }
                                                    let _ = out_c.send(Reply::YouTubeMusic(YouTubeMusicNews::RemotePlaylists(playlists)));
                                                    let _ = out_c.send(Reply::Toast(format!("YouTube Music connected as {name}.")));
                                                }
                                                Err(msg) => {
                                                    let _ = out_c.send(Reply::Toast(msg));
                                                }
                                            }
                                            let _ = out_c.send(Reply::YouTubeMusic(YouTubeMusicNews::Connecting(false)));
                                            let _ = out_c.send(Reply::YouTubeMusic(YouTubeMusicNews::Snapshot(ytm_c.snapshot())));
                                            wake_c();
                                        });
                                        None
                                    }
                                }
                                Request::YtMusicSync { full } => {
                                    let Ok(guard) = ytmusic_sync_lock.clone().try_lock_owned() else {
                                        let _ = outgoing.send(Reply::Toast("A YouTube Music sync is already running.".into()));
                                        wake();
                                        return;
                                    };
                                    let act_c = ytmusic_active.clone();
                                    let act_clear = act_c.clone();
                                    let ytm_c = ytmusic.clone();
                                    let svc = SyncServices {
                                        innertube: innertube.clone(),
                                        library: library.clone(),
                                        local: local.clone(),
                                        offline: offline.clone(),
                                        download_sem: download_sem.clone(),
                                        active_downloads: active_downloads.clone(),
                                        fail_streak: consecutive_dl_failures.clone(),
                                        outgoing: outgoing.clone(),
                                        lib_outgoing: lib_outgoing.clone(),
                                        wake: wake.clone(),
                                    };
                                    let handle = tokio::spawn(async move {
                                        let _guard = guard;
                                        run_ytmusic_account_sync(full, false, &ytm_c, &svc).await;
                                        *act_clear.lock().await = None;
                                    });
                                    *act_c.lock().await = Some(handle.abort_handle());
                                    None
                                }
                                Request::YtMusicImportLink(url) => {
                                    let trimmed = url.trim().to_string();
                                    if trimmed.is_empty() {
                                        Some(Reply::Toast("Paste a YouTube Music playlist link first.".into()))
                                    } else {
                                        let Ok(guard) = ytmusic_sync_lock.clone().try_lock_owned() else {
                                            let _ = outgoing.send(Reply::Toast("A YouTube Music sync is already running.".into()));
                                            wake();
                                            return;
                                        };
                                        let act_c = ytmusic_active.clone();
                                        let act_clear = act_c.clone();
                                        let ytm_c = ytmusic.clone();
                                        let svc = SyncServices {
                                            innertube: innertube.clone(),
                                            library: library.clone(),
                                            local: local.clone(),
                                            offline: offline.clone(),
                                            download_sem: download_sem.clone(),
                                            active_downloads: active_downloads.clone(),
                                            fail_streak: consecutive_dl_failures.clone(),
                                            outgoing: outgoing.clone(),
                                            lib_outgoing: lib_outgoing.clone(),
                                            wake: wake.clone(),
                                        };
                                        let handle = tokio::spawn(async move {
                                            let _guard = guard;
                                            let _ = svc.outgoing.send(Reply::YouTubeMusic(YouTubeMusicNews::Progress {
                                                stage: "Fetching YouTube Music playlist...".into(),
                                                done: 0,
                                                total: 0,
                                                matched: 0,
                                                unmatched: 0,
                                            }));
                                            (svc.wake)();
                                            match youtube_music::fetch_public_playlist(&svc.innertube, &trimmed).await {
                                                Ok((title, cover_url, songs)) => {
                                                    let source_key = format!("link:ytm:{trimmed}");
                                                    let lib_snap = svc.library.snapshot().await;
                                                    let existing = ytm_c.playlist_entry(&source_key);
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
                                                            .create_playlist(pid.clone(), title.clone(), Some("Imported from YouTube Music".into()), None)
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
                                                    ytm_c.put_playlist(SyncedYtMusicPlaylist {
                                                        playlist_id: source_key,
                                                        local_playlist_id: pid,
                                                        name: title.clone(),
                                                        snapshot_id: String::new(),
                                                        cover_url: synced_cover,
                                                        last_synced_at: YouTubeMusicStore::now_unix(),
                                                    });
                                                    let count = songs.len();
                                                    let auto_dl = ytm_c.config().auto_download_synced;
                                                    ytm_c.record_sync_result(newly_added.len(), Some(undo), YouTubeMusicStore::now_unix());
                                                    let _ = svc.lib_outgoing.send(LibraryReply::Snapshot(svc.library.snapshot().await));
                                                    let _ = svc.outgoing.send(Reply::YouTubeMusic(YouTubeMusicNews::Snapshot(ytm_c.snapshot())));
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
                                            *act_clear.lock().await = None;
                                        });
                                        *act_c.lock().await = Some(handle.abort_handle());
                                        None
                                    }
                                }
                                Request::YtMusicUndo => {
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
                                Request::YtMusicFetchRemotePlaylists => {
                                    let res = youtube_music::fetch_playlists_session(&innertube.http, &ytmusic).await;
                                    if let Ok(ref list) = res {
                                        ytmusic.set_cached_playlists(list.clone());
                                    }
                                    let _ = outgoing.send(Reply::YouTubeMusic(YouTubeMusicNews::Snapshot(ytmusic.snapshot())));
                                    Some(Reply::YouTubeMusic(YouTubeMusicNews::RemotePlaylists(res)))
                                }
                                Request::YtMusicFetchRemoteTracks { collection_id } => {
                                    let res = if collection_id == youtube_music::LIKED_COLLECTION_ID {
                                        youtube_music::fetch_liked_songs_session(&innertube.http, &ytmusic).await
                                    } else {
                                        youtube_music::fetch_playlist_tracks_session(&innertube.http, &ytmusic, &collection_id).await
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
                            };
                            if let Some(reply) = reply {
                                if outgoing.send(reply).is_ok() {
                                    wake();
                                }
                            }
                        });
                    }
                });
            })
            .map_err(|e| format!("Couldn't start the background worker ({e})."))?;
        let discord = Discord::start(option_env!("DISCORD_CLIENT_ID").unwrap_or_default().to_string());
        Ok(Self { requests, discord, replies, library_replies, link_replies, mcp_commands })
    }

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

    pub fn remove_imported_lyrics(&self, song: SongItem) {
        let _ = self.requests.send(Request::RemoveImportedLyrics(song));
    }

    pub fn set_lyrics_offset(&self, song_id: String, offset_ms: i32) {
        let _ = self.requests.send(Request::SetLyricsOffset { song_id, offset_ms });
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

    pub fn clear_cache(&self) {
        let _ = self.requests.send(Request::ClearCache);
    }

    pub fn export_user_data(&self) {
        let _ = self.requests.send(Request::ExportUserData);
    }

    pub fn import_user_data(&self) {
        let _ = self.requests.send(Request::ImportUserData);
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

    pub fn video_stream(&self, song: SongItem, high_quality: bool) {
        let _ = self.requests.send(Request::VideoStream { song, high_quality });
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
}

const SYNC_MATCH_PACING_BASE_MS: u64 = 420;
const SYNC_MATCH_PACING_JITTER_MS: u64 = 220;
const SYNC_BACKOFF_SECS: [u64; 3] = [3, 8, 20];
const SYNC_FLUSH_EVERY: usize = 12;
const SPOTIFY_ERROR_LIMIT: usize = 5;
const SPOTIFY_PROGRESS_INTERVAL: Duration = Duration::from_millis(150);

fn sync_pacing_delay(step: usize) -> Duration {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as u64)
        .unwrap_or(0);
    let mix = nanos.wrapping_add((step as u64).wrapping_mul(73));
    Duration::from_millis(SYNC_MATCH_PACING_BASE_MS + (mix % SYNC_MATCH_PACING_JITTER_MS))
}

async fn spotify_webview_connect(
    http: &reqwest::Client,
    store: &SpotifyStore,
    outgoing: &mpsc::Sender<Reply>,
    wake: &Wake,
) -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| format!("Couldn't locate Natki executable ({e})."))?;
    let handoff = std::env::temp_dir().join(format!("natki-sp-login-{}.json", spotify::new_playlist_id()));
    let _ = tokio::fs::remove_file(&handoff).await;

    // kill_on_drop ensures cancelling the sign-in task closes the child WebView window immediately
    let mut child = tokio::process::Command::new(exe)
        .arg(crate::spotify_webview::LOGIN_FLAG)
        .arg(&handoff)
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("Couldn't open Spotify sign-in window ({e})."))?;

    let status = child
        .wait()
        .await
        .map_err(|e| format!("Spotify sign-in window failed ({e})."))?;

    let raw = tokio::fs::read_to_string(&handoff).await.ok();
    let _ = tokio::fs::remove_file(&handoff).await;

    let Some(json) = raw.filter(|s| !s.trim().is_empty()) else {
        return Err(if status.success() {
            "Spotify sign-in closed before finishing.".into()
        } else {
            "Spotify sign-in window exited unexpectedly.".into()
        });
    };

    let capture: spotify::WebSessionCapture =
        serde_json::from_str(&json).map_err(|_| "Couldn't read captured Spotify session.".to_string())?;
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

async fn romanize_lyrics(found: &mut Lyrics) {
    let hangul = crate::shell::romanize::HANGUL.load(std::sync::atomic::Ordering::Relaxed);
    crate::shell::romanize::populate_romanisation(found, hangul, crate::i18n::korean()).await;
}

// resolves lyrics in priority order: imported .lrc -> local sidecar .lrc -> enabled lyrics modules -> built-in providers
async fn resolve_auto_lyrics(
    song: &SongItem,
    include_imported: bool,
    innertube: &Arc<InnerTube>,
    library: &Arc<Library>,
    local: &Arc<LocalMusic>,
    lyrics: &Arc<LyricsService>,
    mods: &Arc<tokio::sync::RwLock<Vec<Module>>>,
) -> Option<Lyrics> {
    let song_id = &song.id;
    let mut from_override = if include_imported {
        offline::load_lyrics(&library.data_dir(), song_id).and_then(|lrc| {
            let mut parsed = natki_core::lyrics::parser::LyricsParser::parse(&lrc, LyricsProvider::Module)?;
            parsed.provider_name = IMPORTED_LYRICS_NAME.into();
            Some(parsed)
        })
    } else {
        None
    };
    if from_override.is_none() && song.source.as_deref() == Some("local") {
        if let Some(lrc) = local.sidecar_lyrics(song_id).await {
            if let Some(mut parsed) = natki_core::lyrics::parser::LyricsParser::parse(&lrc, LyricsProvider::Module) {
                parsed.provider_name = LOCAL_LYRICS_NAME.into();
                from_override = Some(parsed);
            }
        }
    }
    if from_override.is_none() {
        let lyric_mods: Vec<Module> = mods
            .read()
            .await
            .iter()
            .filter(|m| m.enabled && m.has_lyrics())
            .cloned()
            .collect();
        let track = track_of(song);
        for module in &lyric_mods {
            if let Some(found) = modules::lyrics(&innertube.http, module, &track).await {
                from_override = Some(found);
                break;
            }
        }
    }
    match from_override {
        Some(found) => Some(found),
        None => {
            let settings = library.get_settings().await;
            let providers = settings.ordered_enabled_providers();
            let order_first = settings.prefs.pointer("/nowPlaying/lyricsOrderOverride").and_then(Value::as_bool).unwrap_or(false);
            let query = LyricsQuery::from_song(song, None, None);
            lyrics.lyrics(query, &providers, order_first).await.best
        }
    }
}

#[derive(Clone)]
struct SyncServices {
    innertube: Arc<InnerTube>,
    library: Arc<Library>,
    local: Arc<LocalMusic>,
    offline: Arc<OfflineStore>,
    download_sem: Arc<Semaphore>,
    active_downloads: Arc<tokio::sync::Mutex<HashMap<String, AbortHandle>>>,
    fail_streak: Arc<AtomicUsize>,
    outgoing: mpsc::Sender<Reply>,
    lib_outgoing: mpsc::Sender<LibraryReply>,
    wake: Wake,
}

#[derive(Clone)]
enum SyncStore {
    Spotify(SpotifyStore),
    AppleMusic(AppleMusicStore),
}

impl SyncStore {
    fn log_label(&self) -> &'static str {
        match self {
            Self::Spotify(_) => "spotify",
            Self::AppleMusic(_) => "apple music",
        }
    }

    fn liked_stage(&self) -> &'static str {
        match self {
            Self::Spotify(_) => "Matching liked songs...",
            Self::AppleMusic(_) => "Matching library songs...",
        }
    }

    fn imported_desc(&self) -> &'static str {
        match self {
            Self::Spotify(_) => "Imported from Spotify",
            Self::AppleMusic(_) => "Imported from Apple Music",
        }
    }

    fn new_playlist_id(&self) -> String {
        match self {
            Self::Spotify(_) => spotify::new_playlist_id(),
            Self::AppleMusic(_) => apple_music::new_playlist_id(),
        }
    }

    fn auto_download_enabled(&self) -> bool {
        match self {
            Self::Spotify(s) => s.config().auto_download_synced,
            Self::AppleMusic(s) => s.config().auto_download_synced,
        }
    }

    fn existing_local_playlist_id(&self, source_key: &str) -> Option<String> {
        match self {
            Self::Spotify(s) => s.playlist_entry(source_key).map(|e| e.local_playlist_id),
            Self::AppleMusic(s) => s.playlist_entry(source_key).map(|e| e.local_playlist_id),
        }
    }

    fn put_playlist(&self, remote_id: String, local_id: String, name: String, snapshot_id: String, cover_url: Option<String>) {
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

    fn existing_cover_url(&self, source_key: &str) -> Option<String> {
        match self {
            Self::Spotify(s) => s.playlist_entry(source_key).and_then(|e| e.cover_url),
            Self::AppleMusic(s) => s.playlist_entry(source_key).and_then(|e| e.cover_url),
        }
    }

    fn record_sync_result(&self, unmatched: Vec<UnmatchedTrack>, undo: Option<UndoBatch>) {
        match self {
            Self::Spotify(s) => s.record_sync_result(unmatched, undo, SpotifyStore::now_unix()),
            Self::AppleMusic(s) => s.record_sync_result(unmatched, undo, AppleMusicStore::now_unix()),
        }
    }

    fn emit_progress(&self, svc: &SyncServices, stage: String, done: usize, total: usize, matched: usize, unmatched: usize) {
        let reply = match self {
            Self::Spotify(_) => Reply::Spotify(SpotifyNews::Progress { stage, done, total, matched, unmatched }),
            Self::AppleMusic(_) => Reply::AppleMusic(AppleMusicNews::Progress { stage, done, total, matched, unmatched }),
        };
        let _ = svc.outgoing.send(reply);
        (svc.wake)();
    }

    fn emit_snapshot(&self, svc: &SyncServices) {
        let reply = match self {
            Self::Spotify(s) => Reply::Spotify(SpotifyNews::Snapshot(s.snapshot())),
            Self::AppleMusic(s) => Reply::AppleMusic(AppleMusicNews::Snapshot(s.snapshot())),
        };
        let _ = svc.outgoing.send(reply);
    }

    fn emit_finished(&self, svc: &SyncServices, ok: bool, message: String) {
        let reply = match self {
            Self::Spotify(_) => Reply::Spotify(SpotifyNews::Finished { ok, message }),
            Self::AppleMusic(_) => Reply::AppleMusic(AppleMusicNews::Finished { ok, message }),
        };
        let _ = svc.outgoing.send(reply);
        (svc.wake)();
    }

    fn get_match(&self, source_id: &str) -> Option<spotify::MatchedTrack> {
        match self {
            Self::Spotify(s) => s.get_match(source_id),
            Self::AppleMusic(s) => s.get_match(source_id),
        }
    }

    fn put_match_deferred(&self, source_id: String, matched: spotify::MatchedTrack) {
        match self {
            Self::Spotify(s) => s.put_match_deferred(source_id, matched),
            Self::AppleMusic(s) => s.put_match_deferred(source_id, matched),
        }
    }

    fn flush(&self) {
        match self {
            Self::Spotify(s) => s.flush(),
            Self::AppleMusic(s) => s.flush(),
        }
    }
}

async fn match_sync_tracks(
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
        // Tier 1 cache hits skip pacing and network completely
        if let Some(hit) = store.get_match(&track.source_id) {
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

        let mut backoff_attempt = 0usize;
        loop {
            match spotify::match_track_uncached(&svc.innertube, &track).await {
                Ok(Some(m)) => {
                    error_streak = 0;
                    let low_conf = !m.pinned && m.confidence < spotify::LOW_CONFIDENCE_THRESHOLD;
                    store.put_match_deferred(track.source_id.clone(), m.clone());
                    dirty_matches += 1;
                    if dirty_matches >= SYNC_FLUSH_EVERY {
                        store.flush();
                        dirty_matches = 0;
                    }
                    matched_count += 1;
                    matched.push(m.song);
                    if low_conf {
                        unmatched_count += 1;
                        unmatched.push(UnmatchedTrack {
                            source_id: track.source_id.clone(),
                            title: track.title.clone(),
                            artist: track.artist.clone(),
                            album: track.album.clone(),
                            duration_ms: track.duration_ms,
                            reason: "Low confidence match — verify version".into(),
                            target_playlist_id: target_playlist_id.clone(),
                            cover_url: track.cover_url.clone(),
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
    }
    if halted {
        store.emit_progress(svc, stage.to_string(), done, total, matched_count, unmatched_count);
    }
    (matched, unmatched, halted)
}

async fn maybe_auto_download_songs(songs: Vec<SongItem>, svc: &SyncServices) {
    if songs.is_empty() {
        return;
    }
    let hq = svc.library.get_settings().await.high_quality_audio;
    let is_batch = songs.len() > 1;
    for song in songs {
        let _ = enqueue_offline_download(
            song,
            hq,
            is_batch,
            &svc.innertube,
            &svc.offline,
            &svc.library,
            &svc.local,
            &svc.download_sem,
            &svc.active_downloads,
            &svc.fail_streak,
            &svc.outgoing,
            &svc.wake,
        )
        .await;
    }
}

async fn maybe_auto_download_synced(songs: Vec<SongItem>, store: &SyncStore, svc: &SyncServices) {
    if !store.auto_download_enabled() {
        return;
    }
    maybe_auto_download_songs(songs, svc).await;
}

struct SyncListImport {
    source_key: String,
    title: String,
    cover_url: Option<String>,
    tracks: Vec<SpotifyTrack>,
    as_liked: bool,
}

async fn run_sync_list_import(item: SyncListImport, store: &SyncStore, svc: &SyncServices) {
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
                svc.library.create_playlist(pid.clone(), title.clone(), Some(store.imported_desc().into()), None).await;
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

async fn run_spotify_account_sync(full: bool, silent_if_empty: bool, store: &SpotifyStore, svc: &SyncServices) {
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
                            svc.library.create_playlist(local_id.clone(), pl.name.clone(), Some("Synced from Spotify".into()), None).await;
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

async fn apple_webview_connect(
    http: &reqwest::Client,
    store: &AppleMusicStore,
    outgoing: &mpsc::Sender<Reply>,
    wake: &Wake,
) -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| format!("Couldn't locate Natki executable ({e})."))?;
    let handoff = std::env::temp_dir().join(format!("natki-am-login-{}.json", apple_music::new_playlist_id()));
    let _ = tokio::fs::remove_file(&handoff).await;

    let mut child = tokio::process::Command::new(exe)
        .arg(crate::apple_music_webview::LOGIN_FLAG)
        .arg(&handoff)
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("Couldn't open Apple Music sign-in window ({e})."))?;

    let status = child
        .wait()
        .await
        .map_err(|e| format!("Apple Music sign-in window failed ({e})."))?;

    let raw = tokio::fs::read_to_string(&handoff).await.ok();
    let _ = tokio::fs::remove_file(&handoff).await;

    let Some(json) = raw.filter(|s| !s.trim().is_empty()) else {
        return Err(if status.success() {
            "Apple Music sign-in closed before finishing.".into()
        } else {
            "Apple Music sign-in window exited unexpectedly.".into()
        });
    };

    let capture: apple_music::AppleSessionCapture =
        serde_json::from_str(&json).map_err(|_| "Couldn't read captured Apple Music session.".to_string())?;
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

async fn run_apple_account_sync(full: bool, silent_if_empty: bool, store: &AppleMusicStore, svc: &SyncServices) {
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
                            svc.library.create_playlist(local_id.clone(), pl.name.clone(), Some("Synced from Apple Music".into()), None).await;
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

async fn ytmusic_webview_connect(
    http: &reqwest::Client,
    store: &YouTubeMusicStore,
    outgoing: &mpsc::Sender<Reply>,
    wake: &Wake,
) -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|e| format!("Couldn't locate Natki executable ({e})."))?;
    let handoff = std::env::temp_dir().join(format!("natki-ytm-login-{}.json", youtube_music::new_playlist_id()));
    let _ = tokio::fs::remove_file(&handoff).await;

    let mut child = tokio::process::Command::new(exe)
        .arg(crate::ytmusic_webview::LOGIN_FLAG)
        .arg(&handoff)
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("Couldn't open YouTube Music sign-in window ({e})."))?;

    let status = child
        .wait()
        .await
        .map_err(|e| format!("YouTube Music sign-in window failed ({e})."))?;

    let raw = tokio::fs::read_to_string(&handoff).await.ok();
    let _ = tokio::fs::remove_file(&handoff).await;

    let Some(json) = raw.filter(|s| !s.trim().is_empty()) else {
        return Err(if status.success() {
            "YouTube Music sign-in closed before finishing.".into()
        } else {
            "YouTube Music sign-in window exited unexpectedly.".into()
        });
    };

    let capture: youtube_music::YtMusicSessionCapture =
        serde_json::from_str(&json).map_err(|_| "Couldn't read captured YouTube Music session.".to_string())?;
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

async fn run_ytmusic_account_sync(full: bool, silent_if_empty: bool, store: &YouTubeMusicStore, svc: &SyncServices) {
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
                    total_checked += songs.len();
                    let local_id = if existing_local_alive {
                        existing.as_ref().unwrap().local_playlist_id.clone()
                    } else {
                        youtube_music::new_playlist_id()
                    };
                    if !existing_local_alive {
                        svc.library
                            .create_playlist(local_id.clone(), pl.name.clone(), Some("Synced from YouTube Music".into()), None)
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

async fn load_collection(innertube: &InnerTube, library: &Library, id: &CollectionId) -> Result<Collection, String> {
    let sorry = |_| "Couldn't open this. Check your connection and try again.".to_string();
    match id {
        CollectionId::Album(browse_id) => {
            let page = innertube.album(browse_id).await.map_err(sorry)?;
            let artists = page.album.artists.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", ");
            let subtitle = match (artists.is_empty(), page.album.year) {
                (false, Some(y)) => format!("{artists} · {y}"),
                (false, None) => artists,
                (true, Some(y)) => y.to_string(),
                (true, None) => "Album".into(),
            };
            let picked = library.saved_custom_cover(SavedCollectionKind::Album, browse_id).await.filter(|c| local_image_path(c).is_some());
            Ok(Collection { title: page.album.title, subtitle, cover: picked.or(Some(page.album.thumbnail)), songs: page.songs })
        }
        CollectionId::Playlist(playlist_id) => {
            if playlist_id == LOCAL_LIKED_ID {
                library.reload().await;
                let snap = library.snapshot().await;
                let cover = snap.liked_songs.first().map(|s| s.thumbnail.clone()).filter(|u| !u.is_empty());
                let subtitle = song_count_label(snap.liked_songs.len());
                return Ok(Collection { title: "Liked songs".into(), subtitle, cover, songs: snap.liked_songs });
            }
            if let Some((title, cover_choice, description, songs)) = library.playlist_songs(playlist_id).await {
                let picked = cover_choice.filter(|c| local_image_path(c).is_some() || c.starts_with("http://") || c.starts_with("https://") || c.starts_with("link-playlist-art:"));
                let cover = picked.or_else(|| songs.first().map(|s| s.thumbnail.clone()).filter(|u| !u.is_empty()));
                // what it's about leads, the way the phone puts the description under the title
                let count = song_count_label(songs.len());
                let subtitle = match description {
                    Some(about) => format!("{about} \u{b7} {count}"),
                    None => count,
                };
                return Ok(Collection { title, subtitle, cover, songs });
            }
            let page = innertube.playlist(playlist_id).await.map_err(sorry)?;
            let subtitle = page.playlist.author.clone().or(page.playlist.song_count_text.clone()).unwrap_or_else(|| "Playlist".into());
            let picked = library.saved_custom_cover(SavedCollectionKind::Playlist, playlist_id).await.filter(|c| local_image_path(c).is_some());
            Ok(Collection { title: page.playlist.title, subtitle, cover: picked.or(page.playlist.thumbnail), songs: page.songs })
        }
    }
}

fn song_count_label(count: usize) -> String {
    let words = match count {
        0 => "No songs yet".into(),
        1 => "1 song".into(),
        n => format!("{n} songs"),
    };
    crate::i18n::tr(words.into()).into_owned()
}

// asks the user for a picture, crops it to a 720px square in playlist_covers, and updates the library
async fn pick_and_save_cover(library: &Library, playlist_id: &str, out: &mpsc::Sender<LibraryReply>, wake: &Wake) {
    let Some(source) = crate::system::pick_file("Choose a playlist cover", "Pictures", &["png", "jpg", "jpeg", "webp"]).await else { return };
    let covers_dir = library.covers_dir();
    let pid = playlist_id.to_string();
    let saved = tokio::task::spawn_blocking(move || save_picked_cover(&covers_dir, &pid, &source))
        .await
        .unwrap_or_else(|_| Err("Couldn't save that picture. Try again.".into()));
    match saved {
        Ok(path) => {
            library.reload().await;
            library.set_playlist_cover(playlist_id, Some(path)).await;
            if out.send(LibraryReply::Snapshot(library.snapshot().await)).is_ok() {
                wake();
            }
        }
        Err(message) => {
            if out.send(LibraryReply::CoverError(message)).is_ok() {
                wake();
            }
        }
    }
}

// sets a chosen cover, cropping and saving a picked picture first, and hands back what to tell the listener if the picture didn't work
async fn apply_cover(library: &Library, playlist_id: &str, pick: CoverPick) -> Option<String> {
    let cover = match pick {
        CoverPick::Style(key) => key,
        CoverPick::Picture(source) => {
            let (covers_dir, pid) = (library.covers_dir(), playlist_id.to_string());
            let saved = tokio::task::spawn_blocking(move || save_picked_cover(&covers_dir, &pid, &source)).await;
            match saved.unwrap_or_else(|_| Err("Couldn't save that picture. Try again.".into())) {
                Ok(path) => path,
                Err(message) => return Some(message),
            }
        }
    };
    library.set_playlist_cover(playlist_id, Some(cover)).await;
    None
}

// center-crops a picked image to a 720px square jpeg under playlist_covers, matching the phone's export size
pub fn save_picked_cover(covers_dir: &Path, playlist_id: &str, source: &Path) -> Result<String, String> {
    let bytes = std::fs::read(source).map_err(|_| "Couldn't read that picture.".to_string())?;
    save_cover_bytes(covers_dir, playlist_id, "img", &bytes)
}

pub fn save_cover_bytes(covers_dir: &Path, playlist_id: &str, prefix: &str, bytes: &[u8]) -> Result<String, String> {
    let decoded = image::load_from_memory(bytes).map_err(|_| "Couldn't open that picture. Try a PNG, JPEG, or WebP image.".to_string())?;
    let square = decoded.resize_to_fill(PICKED_COVER_SIZE, PICKED_COVER_SIZE, image::imageops::FilterType::Lanczos3).to_rgb8();
    std::fs::create_dir_all(covers_dir).map_err(|_| "Couldn't create the covers folder.".to_string())?;
    let safe_id: String = playlist_id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' }).collect();
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let dest = covers_dir.join(format!("{prefix}.{safe_id}.{stamp}.jpg"));
    let mut out = std::fs::File::create(&dest).map_err(|_| "Couldn't save that picture.".to_string())?;
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, PICKED_COVER_QUALITY);
    encoder.encode_image(&square).map_err(|_| "Couldn't save that picture.".to_string())?;
    Ok(dest.to_string_lossy().into_owned())
}

// upgrades Apple Music's picker thumbnail URL to match the 720px square cover target
fn upgrade_sync_cover_url(url: &str) -> String {
    if url.contains("mzstatic.com/") && url.contains("/256x256cc.jpg") {
        url.replace("/256x256cc.jpg", "/720x720cc.jpg")
    } else {
        url.to_string()
    }
}

// applies a synced cover only when the playlist has none yet or already uses a managed sync.* cover
fn should_apply_synced_cover(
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

const MAX_SYNC_COVER_BYTES: usize = 10 * 1024 * 1024;

async fn sync_playlist_cover(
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

async fn compute_storage(library: &Library, local: &LocalMusic, offline: &OfflineStore) -> StorageStats {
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

fn downloads_dir_from_settings(settings: &AppSettings) -> PathBuf {
    settings
        .prefs
        .pointer("/storage/downloadsDir")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(offline::default_downloads_dir)
}

fn set_json_path(root: &mut Value, path: &[&str], value: Value) {
    if !root.is_object() {
        *root = json!({});
    }
    let mut cur = root;
    for key in &path[..path.len() - 1] {
        cur = cur.as_object_mut().unwrap().entry((*key).to_string()).or_insert_with(|| json!({}));
        if !cur.is_object() {
            *cur = json!({});
        }
    }
    cur.as_object_mut().unwrap().insert(path[path.len() - 1].to_string(), value);
}

// removes leftover .part / .tagged.m4a files if a download task errors out or is aborted mid-flight
struct PartCleanupGuard {
    paths: Vec<PathBuf>,
    armed: bool,
}

impl PartCleanupGuard {
    fn new(paths: Vec<PathBuf>) -> Self {
        Self { paths, armed: true }
    }

    fn disarm(&mut self) {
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

#[allow(clippy::too_many_arguments)]
async fn enqueue_offline_download(
    song: SongItem,
    high_quality: bool,
    is_batch: bool,
    innertube: &Arc<InnerTube>,
    offline: &Arc<OfflineStore>,
    library: &Arc<Library>,
    local: &Arc<LocalMusic>,
    sem: &Arc<Semaphore>,
    active: &Arc<tokio::sync::Mutex<HashMap<String, AbortHandle>>>,
    fail_streak: &Arc<AtomicUsize>,
    outgoing: &mpsc::Sender<Reply>,
    wake: &Wake,
) -> bool {
    if song.id.is_empty() || song.source.is_some() {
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
    let (it, off, lib, loc, sem, active_map, streak_counter, out, wk) = (
        innertube.clone(),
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
        let res = download_song_to_disk(spec, &it, &off, &sem, &out, &wk, None).await;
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
                if is_batch {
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

async fn flush_chunk(file: std::fs::File, buf: Vec<u8>) -> Result<std::fs::File, String> {
    tokio::task::spawn_blocking(move || {
        let mut f = file;
        f.write_all(&buf).map_err(|e| format!("Disk write failed ({e})."))?;
        Ok(f)
    })
    .await
    .map_err(|e| format!("Disk writer stopped ({e})."))?
}

struct BusyFlagGuard<'a>(&'a AtomicBool);

impl<'a> BusyFlagGuard<'a> {
    fn new(flag: &'a AtomicBool) -> Self {
        flag.store(true, Ordering::Release);
        Self(flag)
    }
}

impl Drop for BusyFlagGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

struct DownloadSpec {
    song: SongItem,
    high_quality: bool,
    is_batch: bool,
    origin: DownloadOrigin,
    silent: bool,
}

#[derive(Clone)]
struct SmartYield<'a> {
    manual_active: &'a Arc<tokio::sync::Mutex<HashMap<String, AbortHandle>>>,
    stream_busy: &'a Arc<AtomicBool>,
}

impl SmartYield<'_> {
    async fn should_yield(&self) -> bool {
        self.stream_busy.load(Ordering::Acquire) || !self.manual_active.lock().await.is_empty()
    }
}

#[derive(Clone)]
struct SmartContext {
    innertube: Arc<InnerTube>,
    library: Arc<Library>,
    local: Arc<LocalMusic>,
    offline: Arc<OfflineStore>,
    download_sem: Arc<Semaphore>,
    manual_active: Arc<tokio::sync::Mutex<HashMap<String, AbortHandle>>>,
    stream_busy: Arc<AtomicBool>,
    protected: Arc<std::sync::RwLock<HashSet<String>>>,
    failures: Arc<tokio::sync::Mutex<HashMap<String, (u8, Instant)>>>,
    outgoing: mpsc::Sender<Reply>,
    wake: Wake,
}

async fn spawn_smart_cycle(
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

async fn promote_smart_song_to_manual(song_id: &str, offline: &Arc<OfflineStore>) -> Result<bool, String> {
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

async fn run_smart_download_cycle(ctx: SmartContext) {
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

async fn download_song_to_disk(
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
        Err(msg) => return Err(msg),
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
        let http = innertube.play_http();
        let mut fetched = None;
        for attempt in 0..DOWNLOAD_TRIES {
            let mut request = http
                .get(&info.url)
                .header("Range", format!("bytes={}-{}", at, at + DOWNLOAD_CHUNK - 1))
                .timeout(Duration::from_secs(20));
            for (k, v) in &info.headers {
                request = request.header(k, v);
            }
            match request.send().await.and_then(|r| r.error_for_status()) {
                Ok(r) => {
                    fetched = Some(r);
                    break;
                }
                Err(_) => tokio::time::sleep(Duration::from_millis(300 * (attempt as u64 + 1))).await,
            }
        }
        let Some(mut response) = fetched else {
            if refreshes < MAX_REFRESHES && info.expires_at_unix > 0 {
                refreshes += 1;
                innertube.invalidate_stream(&effective_id).await;
                if effective_id != song_id {
                    innertube.invalidate_stream(&song_id).await;
                }
                if let Ok(Ok(fresh)) = tokio::time::timeout(STREAM_TIMEOUT, innertube.stream(&effective_id, high_quality)).await {
                    if fresh.codec == info.codec {
                        info = fresh;
                        continue;
                    }
                }
            }
            return Err("Connection dropped while downloading.".into());
        };

        let from_range = response
            .headers()
            .get("content-range")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.rsplit('/').next())
            .and_then(|t| t.parse::<u64>().ok());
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
        if stalls > DOWNLOAD_TRIES {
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

fn dir_bytes(dir: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(dir) else { return 0 };
    entries
        .flatten()
        .filter_map(|e| e.metadata().ok())
        .filter(|m| m.is_file())
        .map(|m| m.len())
        .sum()
}

fn clear_covers_cache(library: &Library) -> u64 {
    let cache = library.data_dir().join("cache");
    let freed = dir_bytes(&cache);
    let _ = std::fs::remove_dir_all(&cache);
    freed
}

// every recommendation row at once, each kind sent home the moment it lands, with the artist pages fetched once for all the rows that use them
async fn recommend(recommender: &Recommender, library: &Library, hide_explicit: bool, out: &mpsc::Sender<Reply>, wake: &Wake) {
    let send = |reply: Reply| {
        if out.send(reply).is_ok() {
            wake();
        }
    };
    let taste = Taste::new(&library.listening().await);
    let songs = async {
        send(Reply::Recommended(RowKind::BecauseYouLike, recommender.because_you_like(&taste, hide_explicit).await));
    };
    let genres = async {
        let (yours, fresh) = recommender.genres(&taste, hide_explicit).await;
        send(Reply::Recommended(RowKind::YourGenre, yours));
        send(Reply::Recommended(RowKind::NewGenre, fresh));
    };
    let artists = async {
        let pages = recommender.artist_pages(&taste).await;
        let (live, music) = recommend::artist_videos(&pages, hide_explicit);
        send(Reply::ArtistVideos { live, music });
        send(Reply::Recommended(RowKind::NewFromArtists, recommend::new_from_artists(&pages, hide_explicit).into_iter().collect()));
        send(Reply::Recommended(RowKind::MoreLike, recommender.more_like(&taste, &pages, hide_explicit).await));
    };
    tokio::join!(songs, genres, artists);
}

async fn export_user_data(library: &Library, out: &mpsc::Sender<Reply>, wake: &Wake) {
    let Some(file) = crate::system::save_file("Export Natki backup", "natki-backup.json", "JSON", &["json"]).await else { return };
    let msg = match library.export_json().await {
        Ok(json) => match std::fs::write(&file, json) {
            Ok(()) => "Exported your library and settings.".into(),
            Err(_) => "Couldn't write the backup file.".into(),
        },
        Err(e) => format!("Couldn't export your data ({e})."),
    };
    if out.send(Reply::Toast(msg)).is_ok() {
        wake();
    }
}

async fn import_user_data(library: &Library, out: &mpsc::Sender<Reply>, lib_out: &mpsc::Sender<LibraryReply>, wake: &Wake) {
    let Some(file) = crate::system::pick_file("Import Natki backup", "JSON", &["json"]).await else { return };
    let msg = match std::fs::read_to_string(&file) {
        Ok(raw) => match library.import_json(&raw).await {
            Ok(snap) => {
                let _ = lib_out.send(LibraryReply::Snapshot(snap));
                let _ = out.send(Reply::Settings(library.get_settings().await));
                "Imported your backup.".into()
            }
            Err(e) => format!("Couldn't import that backup ({e})."),
        },
        Err(_) => "Couldn't read that file.".into(),
    };
    if out.send(Reply::Toast(msg)).is_ok() {
        wake();
    }
}

pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

// what a module is asked about, the song's name, its first artist, album and length
fn track_of(song: &SongItem) -> modules::Track {
    modules::Track {
        title: song.title.clone(),
        artist: song.artists.first().map(|a| a.name.clone()).unwrap_or_default(),
        album: song.album.as_ref().map(|a| a.name.clone()),
        duration_secs: song.duration,
    }
}

// a song living on a paired phone plays from the phone over the wi-fi, and a file on this computer straight from the disk, while anything else is youtube's
async fn linked_or_local(link: &Arc<LinkHub>, local: &LocalMusic, song: &SongItem) -> Option<Result<Playable, String>> {
    let source = song.source.as_deref()?;
    let duration = song.duration.map(|d| d as f64);
    if let Some(device_id) = source.strip_prefix("link:") {
        return Some(start_device_stream(link, device_id, song, duration).await);
    }
    if source != "local" {
        return None;
    }
    let Some(track) = local.get(&song.id).await else {
        return Some(Err("Couldn't find this song's file on this computer any more.".into()));
    };
    let ext = Path::new(&track.path).extension().and_then(|e| e.to_str()).unwrap_or("").to_uppercase();
    let Some(buffer) = StreamBuffer::from_file(PathBuf::from(&track.path)) else {
        return Some(Err("Couldn't find this song's file on this computer any more.".into()));
    };
    let file_size = Some(buffer.len());
    let meta = StreamMeta {
        provider: "Local file".into(),
        codec: if ext.is_empty() { "FILE".into() } else { track.quality() },
        mime: Some(track.mime.clone()),
        sample_rate: track.sample_rate.map(i64::from),
        bitrate: None,
        loudness_db: None,
        file_size,
        media_id: song.id.clone(),
        device: None,
    };
    Some(Ok(Playable { buffer, duration, loudness_db: None, meta }))
}

// a song living on a paired phone, found again first when it moved, then downloaded over the wi-fi and never asked of youtube
async fn start_device_stream(link: &Arc<LinkHub>, device_id: &str, song: &SongItem, duration: Option<f64>) -> Result<Playable, String> {
    let path = format!("/file/{}", song.id);
    let away = "This song lives on a phone that isn't around right now. Open Natki there and try again.";
    let url = link.reach_file(device_id, &path, false).await.ok_or(away)?;
    let file = link.file_of(device_id, &song.id).await;
    let mime = file.as_ref().map(|f| f.mime.clone()).filter(|m| !m.is_empty());
    let meta = StreamMeta {
        provider: "Natki Link".into(),
        // left empty so the stream info names what the decoder really found, a phone's mime can't tell aac from alac
        codec: String::new(),
        mime,
        file_size: file.as_ref().map(|f| f.bytes).filter(|b| *b > 0),
        media_id: song.id.clone(),
        device: link.device_name(device_id).await,
        ..StreamMeta::default()
    };
    let buffer = StreamBuffer::new();
    tokio::spawn(download_from_device(link.clone(), device_id.to_string(), path, url, buffer.clone()));
    Ok(Playable { buffer, duration, loudness_db: None, meta })
}

// a module's stream downloads the same way as youtube's, it just never asks youtube for a fresh link
fn start_module_stream(innertube: &Arc<InnerTube>, song_id: &str, found: modules::Found) -> Playable {
    let provider = if found.module.is_empty() { "Module".into() } else { found.module.clone() };
    let codec = if found.format.is_empty() { "MODULE".into() } else { found.format.to_uppercase() };
    let info = StreamInfo {
        url: found.url,
        proxy_url: String::new(),
        headers: Default::default(),
        codec: codec.clone(),
        sample_rate: None,
        bitrate: None,
        loudness_db: None,
        expires_at_unix: 0,
        is_hls: false,
        approx_duration: None,
        format_label: String::new(),
        content_length: None,
        mime_type: None,
        patched_init: None,
    };
    let buffer = StreamBuffer::new();
    tokio::spawn(download(innertube.clone(), song_id.to_string(), false, info, buffer.clone()));
    let meta = StreamMeta { provider, codec, media_id: song_id.to_string(), ..StreamMeta::default() };
    Playable { buffer, duration: None, loudness_db: None, meta }
}

fn extract_wait_secs(reason: &str) -> Option<u64> {
    let idx = reason.find("Wait ")?;
    let rest = &reason[idx + 5..];
    let digits_len = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digits_len == 0 || !rest[digits_len..].starts_with('s') {
        return None;
    }
    rest[..digits_len].parse().ok()
}

// turns youtube's reason into a plain sentence, so a dropped connection isn't blamed on youtube
fn classify_stream_error(reason: &str) -> String {
    let lower = reason.to_lowercase();
    // the bot check is youtube doubting this computer for a while, not this song needing an account
    if InnerTube::is_bot_check_error(reason) {
        if let Some(secs) = extract_wait_secs(reason) {
            return format!("YouTube is checking this isn't a bot. Wait {secs}s, check your VPN/network, or play Offline/Local music.");
        }
        return "YouTube is checking this isn't a bot. Wait a moment, check your VPN/network, or play Offline/Local music.".into();
    }
    if lower.contains("only served the start of this song recently") {
        if let Some(secs) = extract_wait_secs(reason) {
            return format!("YouTube only served the start of this song. Wait {secs}s and try again.");
        }
    }
    if lower.contains("sign in") || lower.contains("age") || lower.contains("login_required") {
        return "YouTube wants you signed in to play this one, so it was skipped.".into();
    }
    if lower.contains("network error") || lower.contains("dns") || lower.contains("timed out") {
        return "Couldn't reach YouTube. Check your connection and try again.".into();
    }
    if lower.contains("not available") || lower.contains("unplayable") {
        return "YouTube restricted direct playback for this video, and no matching audio track was found.".into();
    }
    "YouTube wouldn't hand over this song. Try again in a moment.".into()
}

fn is_unavailable_for_fallback(reason: &str) -> bool {
    let lower = reason.to_lowercase();
    if lower.contains("network error")
        || lower.contains("dns")
        || lower.contains("timed out")
        || InnerTube::is_bot_check_error(reason)
        || lower.contains("only served the start of this song recently")
        || lower.contains("login_required")
        || lower.contains("sign in")
        || lower.contains("age")
    {
        return false;
    }
    lower.contains("not available")
        || lower.contains("unplayable")
        || lower.contains("no playable stream")
        || lower.contains("only serves the start")
}

fn strip_decorative_brackets(title: &str) -> String {
    let mut out = String::with_capacity(title.len());
    let mut depth_paren = 0usize;
    let mut depth_bracket = 0usize;
    for ch in title.chars() {
        match ch {
            '(' => depth_paren += 1,
            ')' => depth_paren = depth_paren.saturating_sub(1),
            '[' => depth_bracket += 1,
            ']' => depth_bracket = depth_bracket.saturating_sub(1),
            _ if depth_paren == 0 && depth_bracket == 0 => out.push(ch),
            _ => {}
        }
    }
    let cleaned = out.split_whitespace().collect::<Vec<_>>().join(" ");
    if cleaned.is_empty() {
        title.trim().to_string()
    } else {
        cleaned
    }
}

fn pick_fallback_candidates(original: &SongItem, items: &[YTItem]) -> Vec<String> {
    use natki_core::youtube::search::{fold_phrase, has_whole_word, SYNC_VERSION_WORDS};

    let orig_title = fold_phrase(&strip_decorative_brackets(&original.title));
    if orig_title.is_empty() {
        return Vec::new();
    }
    let orig_title_full = fold_phrase(&original.title);
    let orig_artists: Vec<String> = original
        .artists
        .iter()
        .map(|a| fold_phrase(&a.name))
        .filter(|a| !a.is_empty())
        .collect();

    let mut scored: Vec<(i32, String)> = Vec::new();
    for item in items {
        let YTItem::Song(cand) = item else { continue };
        if cand.id.is_empty() || cand.id == original.id {
            continue;
        }
        let cand_title_raw = fold_phrase(&cand.title);
        let cand_title = fold_phrase(&strip_decorative_brackets(&cand.title));
        if cand_title.is_empty() {
            continue;
        }
        // reject altered versions unless the original title already asked for them
        if SYNC_VERSION_WORDS.iter().any(|w| has_whole_word(&cand_title_raw, w) && !has_whole_word(&orig_title_full, w)) {
            continue;
        }

        let mut score = if cand_title == orig_title {
            120
        } else if cand_title.contains(&orig_title) || orig_title.contains(&cand_title) {
            let short = cand_title.len().min(orig_title.len());
            let long = cand_title.len().max(orig_title.len()).max(1);
            if short * 100 / long < 60 {
                continue;
            }
            60
        } else {
            continue;
        };

        if !orig_artists.is_empty() {
            let cand_artists: Vec<String> = cand
                .artists
                .iter()
                .map(|a| fold_phrase(&a.name))
                .filter(|a| !a.is_empty())
                .collect();
            let artist_match = orig_artists.iter().any(|oa| {
                cand_artists.iter().any(|ca| ca == oa || ca.contains(oa.as_str()) || oa.contains(ca.as_str()))
                    || cand_title_raw.contains(oa.as_str())
            });
            if !artist_match {
                continue;
            }
            score += 90;
        }

        if let (Some(a), Some(b)) = (original.duration.filter(|&d| d > 0), cand.duration.filter(|&d| d > 0)) {
            let diff = (a - b).abs();
            if diff <= 5 {
                score += 60;
            } else if diff <= 15 {
                score += 30;
            } else if diff > 25 {
                continue;
            }
        }

        if !cand.is_video() {
            score += 40;
        }
        scored.push((score, cand.id.clone()));
    }

    scored.sort_by(|a, b| b.0.cmp(&a.0));
    let mut out = Vec::new();
    for (_, id) in scored {
        if !out.contains(&id) {
            out.push(id);
            if out.len() >= 2 {
                break;
            }
        }
    }
    out
}

async fn resolve_youtube_stream(
    innertube: &Arc<InnerTube>,
    song: &SongItem,
    high_quality: bool,
    log_prefix: &str,
) -> Result<(String, StreamInfo), String> {
    let asked = tokio::time::timeout(STREAM_TIMEOUT, innertube.stream(&song.id, high_quality)).await;
    let reason = match asked {
        Ok(Ok(info)) => return Ok((song.id.clone(), info)),
        Ok(Err(reason)) => {
            crate::diag::log(&format!("{log_prefix} for {}: {reason}", song.id));
            reason
        }
        Err(_) => {
            crate::diag::log(&format!("{log_prefix} for {}: youtube didn't answer within {} seconds", song.id, STREAM_TIMEOUT.as_secs()));
            return Err("YouTube took too long to answer. Check your connection and try again.".into());
        }
    };

    if is_unavailable_for_fallback(&reason) && !song.title.trim().is_empty() {
        let base_title = strip_decorative_brackets(&song.title);
        let artist = song.artist_names();
        let query = if artist.is_empty() {
            base_title
        } else {
            format!("{base_title} {artist}")
        };
        if let Ok(Ok(found)) = tokio::time::timeout(Duration::from_secs(10), innertube.search(&query, "songs")).await {
            for cand_id in pick_fallback_candidates(song, &found.items) {
                if let Ok(Ok(info)) = tokio::time::timeout(STREAM_TIMEOUT, innertube.stream(&cand_id, high_quality)).await {
                    innertube.cache_stream_alias(&song.id, info.clone()).await;
                    crate::diag::log(&format!("stream fallback for {} ({}) -> {}", song.id, song.title, cand_id));
                    return Ok((cand_id, info));
                }
            }
        }
    }

    Err(classify_stream_error(&reason))
}

// asks youtube where the song lives and starts downloading it, answering as soon as the first bytes can
async fn start_stream(innertube: &Arc<InnerTube>, song: &SongItem, high_quality: bool) -> Result<Playable, String> {
    // youtube's player answer sometimes never comes, and past this saying so beats a song that silently never starts
    let (effective_id, info) = resolve_youtube_stream(innertube, song, high_quality, "no link").await?;
    if info.codec != "AAC" && info.codec != "Opus" {
        return Err("This song comes in a format the app can't play yet.".into());
    }
    let buffer = StreamBuffer::new();
    let (duration, loudness_db) = (info.approx_duration, info.loudness_db);
    let meta = StreamMeta {
        provider: "YouTube Music".into(),
        codec: info.codec.clone(),
        mime: info.mime_type.clone(),
        sample_rate: info.sample_rate,
        bitrate: info.bitrate,
        loudness_db: info.loudness_db,
        file_size: info.content_length,
        media_id: effective_id.clone(),
        device: None,
    };
    tokio::spawn(download(innertube.clone(), effective_id, high_quality, info, buffer.clone()));
    Ok(Playable { buffer, duration, loudness_db, meta })
}

// the whole song a chunk at a time into the buffer the decoder reads from, a link that stops working is swapped for a fresh one and the download carries on from the same byte
async fn download(innertube: Arc<InnerTube>, song_id: String, high_quality: bool, mut info: StreamInfo, buffer: Arc<StreamBuffer>) {
    let mut at = 0u64;
    let mut total: Option<u64> = None;
    let mut refreshes = 0;
    let mut stalls = 0;
    loop {
        if unwanted(&buffer) {
            buffer.finish(false);
            return;
        }
        // asked for each piece, so a song still downloading moves onto the new connections once playback starts fresh
        let http = innertube.play_http();
        let mut fetched = None;
        for attempt in 0..DOWNLOAD_TRIES {
            let mut request = http.get(&info.url).header("Range", format!("bytes={}-{}", at, at + DOWNLOAD_CHUNK - 1)).timeout(Duration::from_secs(20));
            for (k, v) in &info.headers {
                request = request.header(k, v);
            }
            match request.send().await.and_then(|r| r.error_for_status()) {
                Ok(r) => {
                    fetched = Some(r);
                    break;
                }
                Err(_) => tokio::time::sleep(Duration::from_millis(300 * (attempt as u64 + 1))).await,
            }
        }
        let Some(response) = fetched else {
            // the link probably ran out, so a fresh one for the same format picks up where this stopped, and a module's link has no expiry so youtube isn't asked about it
            if refreshes < MAX_REFRESHES && info.expires_at_unix > 0 {
                refreshes += 1;
                innertube.invalidate_stream(&song_id).await;
                if let Ok(Ok(fresh)) = tokio::time::timeout(STREAM_TIMEOUT, innertube.stream(&song_id, high_quality)).await {
                    if fresh.codec == info.codec {
                        info = fresh;
                        continue;
                    }
                }
            }
            buffer.finish(false);
            return;
        };
        let before = at;
        match take_answer(response, &buffer, &mut at, &mut total).await {
            Taken::Finished => return buffer.finish(true),
            Taken::Stop => return buffer.finish(false),
            Taken::More => {}
        }
        // a connection that keeps dropping without moving forward is given up on
        stalls = if at > before { 0 } else { stalls + 1 };
        if stalls > DOWNLOAD_TRIES {
            buffer.finish(false);
            return;
        }
    }
}

// nothing will ever read this song, the player let go of it or skipped past it
fn unwanted(buffer: &Arc<StreamBuffer>) -> bool {
    Arc::strong_count(buffer) == 1 || buffer.dropped()
}

// how one ranged answer went, the whole song is here, more is still to come, or the download has to stop
enum Taken {
    Finished,
    More,
    Stop,
}

// pours one ranged answer into the buffer from where the download got to
async fn take_answer(mut response: reqwest::Response, buffer: &Arc<StreamBuffer>, at: &mut u64, total: &mut Option<u64>) -> Taken {
    // the content range header says the whole size, and a plain 200 means the server sent everything at once
    let from_range = response.headers().get("content-range").and_then(|v| v.to_str().ok()).and_then(|v| v.rsplit('/').next()).and_then(|t| t.parse::<u64>().ok());
    let size = from_range.or(if *at == 0 { response.content_length() } else { None });
    match (*total, size) {
        (None, Some(t)) => {
            *total = Some(t);
            buffer.set_total(t);
        }
        // a fresh link to a different file would splice two songs together, so it's better to stop
        (Some(known), Some(t)) if known != t => return Taken::Stop,
        _ => {}
    }
    let mut cut = false;
    // a server that ignored the range sent the song from its start, so what's already here is skipped
    let mut skip = if response.status().as_u16() == 200 { *at as usize } else { 0 };
    loop {
        if unwanted(buffer) {
            return Taken::Stop;
        }
        match response.chunk().await {
            Ok(Some(bytes)) => {
                let fresh = &bytes[skip.min(bytes.len())..];
                skip -= skip.min(bytes.len());
                *at += fresh.len() as u64;
                buffer.push(fresh);
            }
            Ok(None) => break,
            Err(_) => {
                cut = true;
                break;
            }
        }
    }
    if total.is_none_or(|t| *at >= t) && !cut {
        Taken::Finished
    } else {
        Taken::More
    }
}

// a phone's song a few megabytes at a time, and a dropped piece looks for the phone again and carries on from the same byte
async fn download_from_device(link: Arc<LinkHub>, device_id: String, path: String, mut url: String, buffer: Arc<StreamBuffer>) {
    let client = link.stream_client().clone();
    let mut at = 0u64;
    let mut total: Option<u64> = None;
    let mut misses = 0usize;
    loop {
        if unwanted(&buffer) {
            return buffer.finish(false);
        }
        let asked = client.get(&url).header("Range", format!("bytes={}-{}", at, at + LINK_CHUNK - 1)).timeout(Duration::from_secs(30)).send().await;
        let response = match asked {
            Ok(r) if r.status().is_success() => Some(r),
            // sharing switched off or the file gone, so asking again won't help
            Ok(r) if matches!(r.status().as_u16(), 403 | 404 | 416) => return buffer.finish(false),
            _ => None,
        };
        let before = at;
        if let Some(response) = response {
            match take_answer(response, &buffer, &mut at, &mut total).await {
                Taken::Finished => return buffer.finish(true),
                Taken::Stop => return buffer.finish(false),
                Taken::More => {}
            }
        }
        misses = if at > before { 0 } else { misses + 1 };
        if misses > LINK_TRIES {
            return buffer.finish(false);
        }
        if misses > 0 {
            tokio::time::sleep(Duration::from_millis(500 * misses as u64)).await;
            // the phone may have moved to another address, or the wi-fi blinked, so it's said hello to again and the link signed fresh
            if let Some(fresh) = link.reach_file(&device_id, &path, misses >= 2).await {
                url = fresh;
            }
        }
    }
}

// a cover kept inside a song file on this computer or on a paired phone, none for a web url, and an empty answer when the file has no picture or the phone is away
async fn own_art(link: &LinkHub, local: &LocalMusic, url: &str) -> Option<Option<Vec<u8>>> {
    if let Some(id) = url.strip_prefix("local-art:") {
        return Some(local.art(id).await.map(|(bytes, _)| bytes));
    }
    if let Some(rest) = url.strip_prefix("link-playlist-art:") {
        let (device, pid) = rest.split_once(':')?;
        for ep in [format!("/playlist-cover/{pid}"), format!("/cover/playlist/{pid}")] {
            let Some(signed) = link.file_url(device, &ep).await else { return Some(None) };
            if let Some(answer) = link.stream_client().get(signed).timeout(IMAGE_TIMEOUT).send().await.ok().and_then(|r| r.error_for_status().ok()) {
                if let Ok(bytes) = answer.bytes().await {
                    if !bytes.is_empty() {
                        return Some(Some(bytes.to_vec()));
                    }
                }
            }
        }
        return Some(None);
    }
    let (device, song) = url.strip_prefix("link-art:")?.split_once(':')?;
    let Some(signed) = link.file_url(device, &format!("/cover/{song}")).await else { return Some(None) };
    let answer = link.stream_client().get(signed).timeout(IMAGE_TIMEOUT).send().await.ok().and_then(|r| r.error_for_status().ok());
    let Some(answer) = answer else { return Some(None) };
    Some(answer.bytes().await.ok().map(|b| b.to_vec()))
}

async fn fetch_image(innertube: &InnerTube, url: String, width: u32, height: u32, blur: f32, fit: bool) -> Option<Pixels> {
    if let Some(path) = local_image_path(&url) {
        return tokio::task::spawn_blocking(move || {
            let bytes = std::fs::read(&path).ok()?;
            cover_pixels(&bytes, width, height, blur, false, fit)
        })
        .await
        .ok()?;
    }
    let is_ytimg = url.contains("i.ytimg.com/");
    let bytes = match fetch_bytes(innertube, &url).await {
        Some(bytes) => bytes,
        // not every video has a big still, so a missing one falls back to the small one that always exists
        None if url.contains("/maxresdefault.jpg") => fetch_bytes(innertube, &url.replace("/maxresdefault.jpg", "/hqdefault.jpg")).await?,
        None => return None,
    };
    tokio::task::spawn_blocking(move || cover_pixels(&bytes, width, height, blur, is_ytimg && !fit, fit)).await.ok()?
}

// recognizes picked cover files on disk (plain paths or file uris) without touching network urls
fn local_image_path(url: &str) -> Option<PathBuf> {
    if url.starts_with("http://") || url.starts_with("https://") {
        return None;
    }
    if let Some(rest) = url.strip_prefix("file://") {
        return (!rest.is_empty()).then(|| PathBuf::from(rest));
    }
    let path = Path::new(url);
    path.is_absolute().then(|| path.to_path_buf())
}

// a cover that never answers would sit loading forever, so past the timeout it's given up on like any failed one
async fn fetch_bytes(innertube: &InnerTube, url: &str) -> Option<Vec<u8>> {
    let response = innertube.http.get(url).timeout(IMAGE_TIMEOUT).send().await.ok()?.error_for_status().ok()?;
    Some(response.bytes().await.ok()?.to_vec())
}

// decoded, cropped to fill covers or aspect fitted for transparent wordmarks, analysed and premultiplied off the main thread
fn cover_pixels(bytes: &[u8], width: u32, height: u32, blur: f32, trim: bool, fit: bool) -> Option<Pixels> {
    let decoded = image::load_from_memory(bytes).ok()?;
    let image = if trim { trim_letterbox(decoded) } else { decoded };
    let (tw, th) = (width.max(1), height.max(1));
    let mut filled = if !fit && image.width() == tw && image.height() == th {
        image.into_rgba8()
    } else if fit {
        if image.width() == tw && image.height() == th {
            image.into_rgba8()
        } else {
            image.resize(tw, th, image::imageops::FilterType::Lanczos3).into_rgba8()
        }
    } else {
        image.resize_to_fill(tw, th, image::imageops::FilterType::CatmullRom).into_rgba8()
    };
    if blur > 0.0 {
        filled = image::imageops::blur(&filled, blur);
    }
    let (w, h) = (filled.width(), filled.height());
    let mut rgba = filled.into_raw();
    let sharp = blur <= 0.0;
    let grid = if fit { Vec::new() } else { crate::images::compute_grid(w, h, &rgba) };
    let glare = (sharp && !fit).then(|| crate::images::compute_glare(w, h, &rgba));
    let theme = (sharp && !fit && w == h).then(|| crate::images::compute_theme_rgb(w, h, &rgba));
    // premultiply in place on this worker thread so the main thread only calls write_texture
    for p in rgba.chunks_exact_mut(4) {
        let a = p[3] as u32;
        if a < 255 {
            p[0] = ((p[0] as u32 * a + 127) / 255) as u8;
            p[1] = ((p[1] as u32 * a + 127) / 255) as u8;
            p[2] = ((p[2] as u32 * a + 127) / 255) as u8;
        }
    }
    Some(Pixels { width: w, height: h, rgba, grid, glare, theme })
}

// video stills come 4 by 3 with black bars over and under the picture, cut off so a crop never shows them
fn trim_letterbox(image: image::DynamicImage) -> image::DynamicImage {
    let gray = image.to_luma8();
    let (w, h) = gray.dimensions();
    let dark = |y: u32| (0..w).step_by(4).all(|x| gray.get_pixel(x, y)[0] < 20);
    let top = (0..h / 4).take_while(|&y| dark(y)).count() as u32;
    let bottom = (0..h / 4).take_while(|&y| dark(h - 1 - y)).count() as u32;
    // both bars or neither, so a cover that's simply dark along one edge keeps it
    if top < 4 || bottom < 4 {
        return image;
    }
    image.crop_imm(0, top, w, h - top - bottom)
}

fn is_explicit_item(item: &YTItem) -> bool {
    match item {
        YTItem::Song(s) => s.explicit,
        YTItem::Album(a) => a.explicit,
        _ => false,
    }
}

fn strip_explicit(items: Vec<YTItem>, hide: bool) -> Vec<YTItem> {
    if !hide {
        return items;
    }
    items.into_iter().filter(|i| !is_explicit_item(i)).collect()
}

// picks up to 2 unique non-empty cover URLs from a mood category, prioritising playlists and songs first
fn pick_mood_covers(items: &[YTItem]) -> Vec<String> {
    fn push_unique(out: &mut Vec<String>, url: Option<&str>) {
        if out.len() >= 2 {
            return;
        }
        if let Some(u) = url.map(str::trim).filter(|s| !s.is_empty()) {
            if !out.iter().any(|existing| existing == u) {
                out.push(u.to_string());
            }
        }
    }
    let mut out: Vec<String> = Vec::with_capacity(2);
    for item in items {
        if matches!(item, YTItem::Playlist(_) | YTItem::Song(_)) {
            push_unique(&mut out, item.thumbnail());
        }
        if out.len() >= 2 {
            return out;
        }
    }
    for item in items {
        if !matches!(item, YTItem::Playlist(_) | YTItem::Song(_)) {
            push_unique(&mut out, item.thumbnail());
        }
        if out.len() >= 2 {
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_image_paths_stay_separate_from_urls() {
        let abs = std::env::temp_dir().join("cover.jpg");
        assert_eq!(local_image_path("https://example.com/a.jpg"), None);
        assert_eq!(local_image_path("http://example.com/a.jpg"), None);
        assert_eq!(local_image_path("gt"), None);
        assert_eq!(local_image_path(abs.to_str().unwrap()), Some(abs));
        assert_eq!(local_image_path("file:///tmp/cover.jpg"), Some(PathBuf::from("/tmp/cover.jpg")));
    }

    #[test]
    fn picked_cover_crops_to_720_square() {
        let dir = std::env::temp_dir().join(format!("natki-cover-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let src = dir.join("wide.png");
        let img = image::RgbImage::from_pixel(400, 200, image::Rgb([180, 60, 120]));
        img.save(&src).unwrap();

        let saved = save_picked_cover(&dir.join("playlist_covers"), "pl.1", &src).unwrap();
        let bytes = std::fs::read(&saved).unwrap();
        let out = image::load_from_memory(&bytes).unwrap();
        assert_eq!((out.width(), out.height()), (720, 720));

        let px = cover_pixels(&bytes, 160, 160, 0.0, false, false).unwrap();
        assert_eq!((px.width, px.height), (160, 160));
        let fit_px = cover_pixels(&bytes, 160, 160, 0.0, false, true).unwrap();
        assert_eq!((fit_px.width, fit_px.height), (160, 160));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stream_error_messages_distinguish_network_from_youtube() {
        assert_eq!(
            classify_stream_error("VISIONOS: Network error: error sending request"),
            "Couldn't reach YouTube. Check your connection and try again."
        );
        assert_eq!(
            classify_stream_error("VISIONOS: LOGIN_REQUIRED"),
            "YouTube wants you signed in to play this one, so it was skipped."
        );
        assert_eq!(
            classify_stream_error("VISIONOS: only serves the start of the song"),
            "YouTube wouldn't hand over this song. Try again in a moment."
        );
        assert_eq!(
            classify_stream_error("VISIONOS: This video is not available | IOS: only serves the start of the song"),
            "YouTube restricted direct playback for this video, and no matching audio track was found."
        );
        assert_eq!(
            classify_stream_error("YouTube is checking this isn't a bot. Wait 24s."),
            "YouTube is checking this isn't a bot. Wait 24s, check your VPN/network, or play Offline/Local music."
        );
        assert_eq!(
            classify_stream_error("YouTube only served the start of this song recently. Wait 55s."),
            "YouTube only served the start of this song. Wait 55s and try again."
        );
    }

    #[test]
    fn fallback_trigger_skips_network_and_auth_errors() {
        assert!(is_unavailable_for_fallback("VISIONOS: This video is not available | IOS: only serves the start of the song"));
        assert!(is_unavailable_for_fallback("VISIONOS: UNPLAYABLE"));
        assert!(is_unavailable_for_fallback("VISIONOS: no playable stream found"));
        assert!(!is_unavailable_for_fallback("VISIONOS: Network error: dns error"));
        assert!(!is_unavailable_for_fallback("VISIONOS: timed out"));
        assert!(!is_unavailable_for_fallback("VISIONOS: Sign in to confirm you're not a bot"));
        assert!(!is_unavailable_for_fallback("YouTube is checking this isn't a bot. Wait 24s."));
        assert!(!is_unavailable_for_fallback("YouTube only served the start of this song recently. Wait 55s."));
        assert!(!is_unavailable_for_fallback("VISIONOS: LOGIN_REQUIRED"));
        assert!(!is_unavailable_for_fallback("IOS: This video may be inappropriate for some users (age)"));
    }

    #[test]
    fn pick_fallback_candidates_matches_audio_companion_and_rejects_mismatches() {
        use natki_core::youtube::models::ArtistRef;
        let song = |id: &str, title: &str, artist: &str, duration: i64, video_type: &str| SongItem {
            id: id.into(),
            title: title.into(),
            artists: vec![ArtistRef { name: artist.into(), id: None }],
            album: None,
            duration: Some(duration),
            thumbnail: String::new(),
            explicit: false,
            music_video_type: Some(video_type.into()),
            source: None,
        };
        let original = song("vOreqez4v9Y", "Forget", "Pogo", 168, "MUSIC_VIDEO_TYPE_OMV");
        let items = vec![
            YTItem::Song(song("vOreqez4v9Y", "Forget", "Pogo", 168, "MUSIC_VIDEO_TYPE_OMV")),
            YTItem::Song(song("CSnF5xMwXwU", "forget卡点舞", "Other", 102, "MUSIC_VIDEO_TYPE_UGC")),
            YTItem::Song(song("fTlgFj5Oc-8", "Forget (Slowed + Reverb)", "Pogo", 166, "MUSIC_VIDEO_TYPE_UGC")),
            YTItem::Song(song("long1", "Forget", "Pogo", 207, "MUSIC_VIDEO_TYPE_ATV")),
            YTItem::Song(song("6Ye21MruxfI", "Forget", "Pogo", 165, "MUSIC_VIDEO_TYPE_ATV")),
        ];
        assert_eq!(pick_fallback_candidates(&original, &items), vec!["6Ye21MruxfI".to_string()]);
    }

    #[test]
    fn pick_mood_covers_prioritizes_playlists_and_songs_with_dedupe() {
        use natki_core::youtube::models::{AlbumItem, PlaylistItem};
        let album = YTItem::Album(AlbumItem {
            browse_id: "a1".into(),
            playlist_id: None,
            title: "Album".into(),
            artists: vec![],
            year: None,
            thumbnail: "https://example.com/album.jpg".into(),
            explicit: false,
        });
        let empty_pl = YTItem::Playlist(PlaylistItem {
            id: "p0".into(),
            title: "Empty".into(),
            author: None,
            song_count_text: None,
            thumbnail: Some("   ".into()),
        });
        let song1 = YTItem::Song(SongItem {
            id: "s1".into(),
            title: "Song 1".into(),
            artists: vec![],
            album: None,
            duration: None,
            thumbnail: "https://example.com/1.jpg".into(),
            explicit: false,
            music_video_type: None,
            source: None,
        });
        let dup_pl = YTItem::Playlist(PlaylistItem {
            id: "p1".into(),
            title: "Dup".into(),
            author: None,
            song_count_text: None,
            thumbnail: Some("https://example.com/1.jpg".into()),
        });
        let pl2 = YTItem::Playlist(PlaylistItem {
            id: "p2".into(),
            title: "Playlist 2".into(),
            author: None,
            song_count_text: None,
            thumbnail: Some("https://example.com/2.jpg".into()),
        });
        let picks = pick_mood_covers(&[album.clone(), empty_pl, song1, dup_pl, pl2]);
        assert_eq!(picks, vec!["https://example.com/1.jpg", "https://example.com/2.jpg"]);

        let fallback = pick_mood_covers(&[album]);
        assert_eq!(fallback, vec!["https://example.com/album.jpg"]);
    }

    #[test]
    fn sync_pacing_delay_stays_within_jitter_bounds() {
        let min = Duration::from_millis(SYNC_MATCH_PACING_BASE_MS);
        let max = Duration::from_millis(SYNC_MATCH_PACING_BASE_MS + SYNC_MATCH_PACING_JITTER_MS);
        for step in 0..64 {
            let d = sync_pacing_delay(step);
            assert!(d >= min && d < max, "step {step} produced {d:?}");
        }
    }

    #[test]
    fn should_apply_synced_cover_protects_manual_covers() {
        let dir = std::env::temp_dir().join(format!("natki-sync-cover-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let sync_file = dir.join("sync.pl1.123.jpg");
        let img_file = dir.join("img.pl1.456.jpg");
        std::fs::write(&sync_file, b"ok").unwrap();
        std::fs::write(&img_file, b"ok").unwrap();

        let sync_str = sync_file.to_string_lossy().into_owned();
        let img_str = img_file.to_string_lossy().into_owned();

        // Missing or empty local cover always accepts a valid HTTP URL
        assert!(should_apply_synced_cover(&dir, None, None, "https://example.com/a.jpg"));
        assert!(should_apply_synced_cover(&dir, Some("  "), None, "https://example.com/a.jpg"));
        // Invalid URL is always rejected
        assert!(!should_apply_synced_cover(&dir, None, None, "ftp://example.com/a.jpg"));
        // Managed sync.* cover updates only when URL changes or file is missing
        assert!(!should_apply_synced_cover(&dir, Some(&sync_str), Some("https://example.com/a.jpg"), "https://example.com/a.jpg"));
        assert!(should_apply_synced_cover(&dir, Some(&sync_str), Some("https://example.com/a.jpg"), "https://example.com/b.jpg"));
        let missing_sync = dir.join("sync.pl1.gone.jpg").to_string_lossy().into_owned();
        assert!(should_apply_synced_cover(&dir, Some(&missing_sync), Some("https://example.com/a.jpg"), "https://example.com/a.jpg"));
        // User-picked img.* photo and generated style keys are never overwritten
        assert!(!should_apply_synced_cover(&dir, Some(&img_str), Some("https://example.com/a.jpg"), "https://example.com/b.jpg"));
        assert!(!should_apply_synced_cover(&dir, Some("bl"), Some("https://example.com/a.jpg"), "https://example.com/b.jpg"));

        // Apple Music picker URL upgrades cleanly to 720px
        assert_eq!(
            upgrade_sync_cover_url("https://is1-ssl.mzstatic.com/image/thumb/abc/256x256cc.jpg"),
            "https://is1-ssl.mzstatic.com/image/thumb/abc/720x720cc.jpg"
        );
        assert_eq!(
            upgrade_sync_cover_url("https://i.scdn.co/image/cover"),
            "https://i.scdn.co/image/cover"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn batch_download_pacing_stays_within_bounds() {
        let min = Duration::from_millis(BATCH_TRACK_PACING_BASE_MS);
        let max = Duration::from_millis(BATCH_TRACK_PACING_BASE_MS + BATCH_TRACK_PACING_JITTER_MS);
        for _ in 0..32 {
            let d = batch_download_pacing();
            assert!(d >= min && d < max, "unexpected pacing {d:?}");
        }
    }

    #[test]
    fn smart_download_pacing_stays_within_bounds() {
        let min = Duration::from_millis(SMART_PACING_BASE_MS);
        let max = Duration::from_millis(SMART_PACING_BASE_MS + SMART_PACING_JITTER_MS);
        for _ in 0..32 {
            let d = smart_download_pacing();
            assert!(d >= min && d < max, "unexpected smart pacing {d:?}");
        }
    }
}
