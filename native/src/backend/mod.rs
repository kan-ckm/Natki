// the core crate on a tokio thread of its own, the ui asks for things and picks up the answers between frames without ever waiting on the network

use crate::audio::stream::StreamBuffer;
use natki_core::integrations::apple_music::{self, AppleMusicConfig, AppleMusicLinkKind, AppleMusicPlaylistMeta, AppleMusicSnapshot, AppleMusicStore, AppleMusicTrack, SyncedApplePlaylist};
use natki_core::integrations::discord::{Activity, Discord, DiscordStatus};
use natki_core::integrations::scrobble::{self, Accounts, Listen};
use natki_core::integrations::spotify::{self, SpotifyConfig, SpotifyLinkKind, SpotifyPlaylistMeta, SpotifySnapshot, SpotifyStore, SpotifyTrack, SyncedPlaylist, UndoBatch, UnmatchedTrack};
use natki_core::integrations::youtube_music::{self, SyncedYtMusicPlaylist, YouTubeMusicConfig, YouTubeMusicSnapshot, YouTubeMusicStore, YtMusicPlaylistMeta};
use natki_core::library::{AppSettings, ArtistRelease, Library, LibrarySnapshot, PendingListen, PlayerSession, SavedCollectionKind};
use natki_core::modules::{self, Module};
use natki_core::offline::{self, DownloadOrigin, LookupResult, OfflineEntry, OfflineSnapshot, OfflineStatus, OfflineStore, SMART_BATCH_CAP};
use natki_core::profiles::{self, Check, Registry};
use natki_core::updater::{self, Prepared, Release};
use natki_core::link::{DeviceView, LinkHub, LinkStateView, PairingView, PlayerMirror};
use natki_core::local::LocalMusic;
use natki_core::lyrics::models::{Lyrics, LyricsProvider, LyricsQuery, EMBEDDED_LYRICS_NAME, IMPORTED_LYRICS_NAME, LOCAL_LYRICS_NAME};
use natki_core::replaygain::ReplayGainInfo;
use natki_core::lyrics::service::LyricsService;
use natki_core::recommend::{self, Recommender, RowKind, Taste};
use natki_core::youtube::innertube::{InnerTube, IpFamily};
use natki_core::youtube::models::{AlbumItem, ArtistPage, FeedSection, HomePage, MoodSection, NextResult, SearchSuggestions, SongItem, StreamInfo, WatchEndpoint, YTItem};
use natki_core::youtube::session::{classify_stream_error_kind, ProxyConfig, ProxyScheme, StreamErrorKind, YouTubeNetworkConfig};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::Semaphore;
use tokio::task::AbortHandle;

mod offline_dl;
mod smart_dl;
mod sync;

use offline_dl::*;
use smart_dl::*;
use sync::*;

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
const IMAGE_TIMEOUT: Duration = Duration::from_secs(10);
const IMAGE_BYTES_CACHE_MAX_ENTRIES: usize = 64;
const IMAGE_BYTES_CACHE_MAX_BYTES: usize = 8 * 1024 * 1024;
const MAX_CONCURRENT_DOWNLOADS: usize = 1;

#[derive(Default)]
struct ImageBytesCache {
    entries: HashMap<String, Vec<u8>>,
    order: std::collections::VecDeque<String>,
    total_bytes: usize,
}

impl ImageBytesCache {
    fn get(&self, url: &str) -> Option<Vec<u8>> {
        self.entries.get(url).cloned()
    }

    fn insert(&mut self, url: String, bytes: Vec<u8>) {
        let len = bytes.len();
        if len == 0 || len > IMAGE_BYTES_CACHE_MAX_BYTES / 2 {
            return;
        }
        if let Some(prev) = self.entries.remove(&url) {
            self.total_bytes = self.total_bytes.saturating_sub(prev.len());
            self.order.retain(|k| k != &url);
        }
        while self.entries.len() >= IMAGE_BYTES_CACHE_MAX_ENTRIES
            || self.total_bytes.saturating_add(len) > IMAGE_BYTES_CACHE_MAX_BYTES
        {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            if let Some(removed) = self.entries.remove(&oldest) {
                self.total_bytes = self.total_bytes.saturating_sub(removed.len());
            }
        }
        self.total_bytes = self.total_bytes.saturating_add(len);
        self.order.push_back(url.clone());
        self.entries.insert(url, bytes);
    }
}
fn jittered_duration(base_ms: u64, jitter_ms: u64) -> Duration {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as u64)
        .unwrap_or(0);
    Duration::from_millis(base_ms + (nanos % jitter_ms.max(1)))
}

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
    pub replay_gain: Option<ReplayGainInfo>,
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
    pub replay_gain: Option<ReplayGainInfo>,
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

#[derive(Clone, Debug)]
pub struct StreamFailure {
    pub kind: StreamErrorKind,
    pub message: String,
}

impl StreamFailure {
    pub fn from_raw(raw: &str) -> Self {
        let kind = classify_stream_error_kind(raw);
        let message = match kind {
            StreamErrorKind::Other if !raw.trim().is_empty() => raw.to_string(),
            _ => kind.user_message(),
        };
        Self { kind, message }
    }

    pub fn from_kind(kind: StreamErrorKind) -> Self {
        let message = kind.user_message();
        Self { kind, message }
    }

    pub fn other(msg: impl Into<String>) -> Self {
        Self { kind: StreamErrorKind::Other, message: msg.into() }
    }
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
    // peer devices synced newer imported lyrics into offline/lyrics/
    LyricsSynced,
    // which sources have lyrics for a song and how well timed they are (3 word, 2 line, 1 plain)
    LyricsScan { song_id: String, found: Vec<(LyricsProvider, i32)>, module_found: Vec<(String, i32)>, recovered: Option<Lyrics> },
    EqImported(Result<natki_core::autoeq::ParametricEq, String>),
    AutoEqIndex(Result<Vec<natki_core::autoeq::AutoEqModel>, String>),
    AutoEqPreset(Result<natki_core::autoeq::ParametricEq, String>),
    AudioAnalyzed { song_id: String, result: Result<crate::audio::analyzer::AudioAnalysisReport, String> },
    LyricsAutoSynced { song_id: String, manual: bool, result: Result<crate::audio::vocal_sync::AutoSyncResult, String> },
    PickedCoverImage { song_id: String, path: PathBuf },
    Canvas { song_id: String, clip: Option<PathBuf> },
    CollectionCanvas { key: String, clip: Option<PathBuf> },
    Stream { song_id: String, result: Result<Playable, StreamFailure> },
    StreamUpgraded { song_id: String, playable: Playable, lag_ms: i32, level_db: f32 },
    Next { song_id: String, result: Result<NextResult, String> },
    // more songs for autoplay, carrying on the radio that seed started
    More { seed: String, result: Result<NextResult, String> },
    Settings(AppSettings),
    ProxyTested(Result<u64, String>),
    PoTokenTested(Result<u64, String>),
    Storage(StorageStats),
    LibraryDoctor(natki_core::library::LibraryDoctorReport),
    LibraryDoctorFixed(natki_core::library::LibraryDoctorReport),
    BackupExportReady(natki_core::backup::BackupSummary),
    BackupImportReady(Result<natki_core::backup::BackupPreview, String>),
    BackupFinished { is_import: bool, result: Result<String, String> },
    AutoBackups(Vec<natki_core::backup::AutoBackupEntry>),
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
    ReleaseCheckBusy(bool),
    Profiles(ProfileNews),
    Modules(Vec<Module>),
    McpStatus(natki_core::mcp::McpStatus),
    ArtistClip { id: String, clip: Option<PathBuf> },
    SongAbout { song_id: String, about: natki_core::song_about::SongAbout },
    VideoStream { song_id: String, stream: Option<natki_core::youtube::models::VideoStreamInfo> },
    LocalTracks { tracks: Vec<natki_core::local::LocalTrack>, scanning: bool },
    Offline(OfflineNews),
    Remote(RemoteReply),
}

pub enum RemoteReply {
    List(Vec<natki_core::sources::RemoteAccountSummary>),
    Saved(Result<natki_core::sources::RemoteAccountSummary, String>),
    Removed(Result<String, String>),
    Tested(Result<natki_core::sources::RemoteTestResult, String>),
    Browsed {
        account_id: String,
        query: String,
        result: Result<natki_core::sources::RemoteBrowseResult, String>,
    },
    PlexPinStarted(Result<natki_core::sources::PlexPinStart, String>),
    PlexPinAuthorized(Result<natki_core::sources::PlexPinPoll, String>),
    DlnaDiscovered(Vec<natki_core::sources::DiscoveredServer>),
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
    ImportingArtists(bool),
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
    ImportingArtists(bool),
}

// changes to the playlists made on this computer
pub enum PlaylistEdit {
    // songs into one of yours, one from a song's sheet or a whole album or playlist
    AddAll { songs: Vec<SongItem>, playlist_id: String, name: String },
    Remove { song_id: String, playlist_id: String },
    // a song dragged onto another's spot in one of yours
    Move { playlist_id: String, song_id: String, onto: String },
    // a playlist dragged onto another playlist's spot to change order
    MovePlaylist { playlist_id: String, onto: String },
    // Zen Browser-style collapsible sidebar folders grouping playlists
    CreateFolder { id: String, name: String, playlist_ids: Vec<String> },
    RenameFolder { id: String, name: String },
    DeleteFolder(String),
    ToggleFolderCollapsed(String),
    SetFolderCollapsed { id: String, collapsed: bool },
    MovePlaylistToFolder { playlist_id: String, folder_id: Option<String>, onto: Option<String>, after: bool },
    GroupPlaylistsIntoFolder { id: String, name: String, first_id: String, second_id: String },
    MoveFolder { folder_id: String, onto: String },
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
    ToggleFollowArtist {
        id: String,
        name: String,
        thumbnail: Option<String>,
        subscribers: Option<String>,
    },
    TogglePinArtist(String),
    RefreshFollowedArtist {
        id: String,
        name: Option<String>,
        thumbnail: Option<String>,
        subscribers: Option<String>,
        latest_release: Option<AlbumItem>,
    },
    MarkArtistReleaseSeen(String),
    MarkAllReleasesSeen,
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
    ImportLyricsText { song: SongItem, raw: String },
    ImportLyricsUrl { song: SongItem, url: String },
    RemoveImportedLyrics(SongItem),
    SetLyricsOffset { song_id: String, offset_ms: i32 },
    SetSongTuning { song_id: String, tuning: Option<natki_core::library::SongTuning> },
    SetSongEdit { song_id: String, edit: Option<natki_core::library::SongEdit> },
    MarkAiArtists { entries: Vec<(String, String)> },
    UnmarkAiArtist { key: String },
    AnalyzeAudio { song_id: String, source: Arc<crate::audio::stream::StreamBuffer>, codec: String, sample_rate: Option<u32> },
    AutoSyncLyrics { song_id: String, source: Arc<crate::audio::stream::StreamBuffer>, lines: Vec<natki_core::lyrics::models::LyricLine>, manual: bool },
    PickCoverImage { song_id: String },
    ImportEqFile,
    AutoEqIndex { refresh: bool },
    AutoEqPreset(natki_core::autoeq::AutoEqEntry),
    Canvas { song: SongItem, high_quality: bool },
    CollectionCanvas { key: String, title: String, artist: String, is_album: bool, first_song: Option<SongItem>, high_quality: bool },
    Stream { song: SongItem, high_quality: bool, fresh: bool },
    UpgradeStream { song: SongItem, main_source: Arc<crate::audio::stream::StreamBuffer>, position_secs: f64 },
    // songs keep failing, so playback's connections and youtube session start over
    Recover,
    ResetYouTubeSession,
    TestProxy(ProxyConfig),
    TestPoToken(String),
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
    DiagnoseLibrary,
    RepairLibrary,
    ClearCache,
    ImportUserData,
    PrepareBackupExport,
    RunBackupExport { scope: natki_core::backup::BackupScope },
    PickBackupImport,
    PreviewBackupPath(String),
    RunBackupImport { path: String, scope: natki_core::backup::BackupScope, mode: natki_core::backup::BackupMode },
    PickMusicFolder,
    PickLocalFiles,
    ScanOsLocal,
    LocalTracks,
    ReorderLocal { track_id: String, onto_id: String },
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
    SaveRecapPng { width: u32, height: u32, pixels: Vec<u8>, filename: String },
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
    SpotifyImportArtists,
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
    YtMusicImportArtists,
    CheckArtistReleases,
    RemoteList,
    RemoteSave {
        account: natki_core::sources::RemoteAccount,
        secret: Option<natki_core::sources::RemoteSecretInput>,
    },
    RemoteDelete(String),
    RemoteTest {
        account: natki_core::sources::RemoteAccount,
        secret: natki_core::sources::RemoteSecretInput,
    },
    RemoteBrowse {
        account_id: String,
        query: String,
    },
    RemotePlexPinStart {
        account_id: Option<String>,
    },
    RemotePlexPinCancel,
    RemoteDiscoverDlna,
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
                    #[cfg(not(any(target_os = "android", target_os = "ios")))]
                    innertube.set_builtin_potoken_provider(crate::potoken_webview::builtin_provider());
                    let lyrics = LyricsService::new(innertube.clone());
                    let recommender = Recommender::new(innertube.clone());
                    let library = Library::new();
                    let local = LocalMusic::new(&library.data_dir());
                    let mods = Arc::new(tokio::sync::RwLock::new(modules::load(&library.data_dir())));
                    let link = LinkHub::new(library.clone(), local.clone());
                    // caps concurrent cover decodes so startup shelves stay snappy without piling up huge bitmaps in ram
                    let image_gate = Arc::new(tokio::sync::Semaphore::new(12));
                    let image_bytes_cache = Arc::new(std::sync::Mutex::new(ImageBytesCache::default()));
                    // caps concurrent mood category cover prefetches to avoid YouTube rate-limiting
                    let mood_gate = Arc::new(tokio::sync::Semaphore::new(3));

                    // start Natki Link in the background so pairing, mDNS, remote control and library sync stay live
                    let ev_link = link_outgoing.clone();
                    let ev_wake = wake.clone();
                    let ev_req = req_loop.clone();
                    let ev_lib = lib_outgoing.clone();
                    let ev_lyrics = lyrics.clone();
                    let ev_out = outgoing.clone();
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
                            "lyrics://changed" => {
                                let lyrics_srv = ev_lyrics.clone();
                                let out = ev_out.clone();
                                let wake = ev_wake.clone();
                                tokio::spawn(async move {
                                    lyrics_srv.clear_all().await;
                                    if out.send(Reply::LyricsSynced).is_ok() {
                                        wake();
                                    }
                                });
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
                    let release_check_lock = Arc::new(tokio::sync::Mutex::new(()));
                    let remote_sources = Arc::new(natki_core::sources::RemoteSources::new(library.data_dir()));
                    let plex_pin_abort: Arc<tokio::sync::Mutex<Option<AbortHandle>>> = Arc::new(tokio::sync::Mutex::new(None));
                    let spotify = SpotifyStore::open(&library.data_dir());
                    let shared_matches = natki_core::integrations::matcher::SharedMatchCache::open(&library.data_dir());
                    let spotify_sync_lock = Arc::new(tokio::sync::Mutex::new(()));
                    let spotify_active: Arc<tokio::sync::Mutex<Option<AbortHandle>>> = Arc::new(tokio::sync::Mutex::new(None));
                    let apple = AppleMusicStore::open(&library.data_dir());
                    let apple_sync_lock = Arc::new(tokio::sync::Mutex::new(()));
                    let apple_active: Arc<tokio::sync::Mutex<Option<AbortHandle>>> = Arc::new(tokio::sync::Mutex::new(None));
                    let ytmusic = YouTubeMusicStore::open(&library.data_dir());
                    let ytmusic_sync_lock = Arc::new(tokio::sync::Mutex::new(()));
                    let ytmusic_active: Arc<tokio::sync::Mutex<Option<AbortHandle>>> = Arc::new(tokio::sync::Mutex::new(None));
                    innertube.attach_session_store(&library.data_dir()).await;
                    if let Err(msg) = innertube.apply_network_config(network_config_from_settings(&initial_settings)).await {
                        crate::diag::log(&format!("network config error on startup: {msg}"));
                    }
                    sync_ytmusic_auth(&innertube, &ytmusic, &initial_settings).await;
                    if library
                        .backfill_playlist_sources(
                            &spotify.synced_local_playlist_ids(),
                            &apple.synced_local_playlist_ids(),
                            &ytmusic.synced_local_playlist_ids(),
                        )
                        .await
                    {
                        let _ = lib_outgoing.send(LibraryReply::Snapshot(library.snapshot().await));
                    }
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
                    let _ = outgoing.send(Reply::Remote(RemoteReply::List(remote_sources.list().await)));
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

                    // background Release Radar scheduler: checks followed YouTube artists quietly every hour (6h cooldown per artist)
                    {
                        let r_lock = release_check_lock.clone();
                        let r_innertube = innertube.clone();
                        let r_library = library.clone();
                        let r_out = outgoing.clone();
                        let r_lib_out = lib_outgoing.clone();
                        let r_wake = wake.clone();
                        tokio::spawn(async move {
                            tokio::time::sleep(RELEASE_STARTUP_DELAY).await;
                            loop {
                                run_release_radar_pass(
                                    false,
                                    &r_lock,
                                    &r_innertube,
                                    &r_library,
                                    &r_out,
                                    &r_lib_out,
                                    &r_wake,
                                )
                                .await;
                                tokio::time::sleep(RELEASE_TICK_INTERVAL).await;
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
                            shared_matches: shared_matches.clone(),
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
                            shared_matches: shared_matches.clone(),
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
                            shared_matches: shared_matches.clone(),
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
                        // Apply session/network mutations sequentially before spawning any queued Request::Stream
                        let request = match request {
                            Request::Recover => {
                                innertube.recover().await;
                                continue;
                            }
                            Request::ResetYouTubeSession => {
                                innertube.reset_session().await;
                                if outgoing.send(Reply::Toast("YouTube session reset.".into())).is_ok() {
                                    wake();
                                }
                                continue;
                            }
                            Request::UpdateSettings(settings) => {
                                let prev = library.get_settings().await;
                                let saved = library.update_settings(settings).await;
                                let hub = link.clone();
                                tokio::spawn(async move { hub.follow_settings().await });
                                if saved.shared_folders != prev.shared_folders || saved.local_files != prev.local_files {
                                    let local_bg = local.clone();
                                    let out_bg = outgoing.clone();
                                    let link_out_bg = link_outgoing.clone();
                                    let link_bg = link.clone();
                                    let wk_bg = wake.clone();
                                    let folders = saved.shared_folders.clone();
                                    let files = saved.local_files.clone();
                                    tokio::spawn(async move {
                                        local_bg.rescan(folders, files).await;
                                        let _ = out_bg.send(Reply::LocalTracks { tracks: local_bg.all().await, scanning: false });
                                        let _ = link_out_bg.send(LinkReply::State(link_bg.state().await));
                                        wk_bg();
                                    });
                                }
                                mcp_host.lock().await.sync(crate::mcp::mcp_enabled(&saved)).await;
                                let prev_net = network_config_from_settings(&prev);
                                let next_net = network_config_from_settings(&saved);
                                if prev_net != next_net {
                                    if let Err(msg) = innertube.apply_network_config(next_net).await {
                                        let _ = outgoing.send(Reply::Toast(msg));
                                    }
                                }
                                if ytmusic_auth_flags(&prev) != ytmusic_auth_flags(&saved) {
                                    sync_ytmusic_auth(&innertube, &ytmusic, &saved).await;
                                }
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
                                if outgoing.send(Reply::Settings(saved)).is_ok() {
                                    wake();
                                }
                                continue;
                            }
                            other => other,
                        };

                        let mods = mods.clone();
                        let recommender = recommender.clone();
                        let image_gate = image_gate.clone();
                        let image_bytes_cache = image_bytes_cache.clone();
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
                        let release_check_lock = release_check_lock.clone();
                        let remote_sources = remote_sources.clone();
                        let plex_pin_abort = plex_pin_abort.clone();
                        let spotify = spotify.clone();
                        let shared_matches = shared_matches.clone();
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
                                    let pixels = match own_art(&link, &local, &remote_sources, &url).await {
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
                                                None => fetch_image(&innertube, &image_bytes_cache, url, width, height, blur, fit).await,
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
                                            let deps = LyricsDeps {
                                                innertube: &innertube,
                                                library: &library,
                                                local: &local,
                                                offline: &offline,
                                                remote: &remote_sources,
                                                lyrics: &lyrics,
                                                mods: &mods,
                                            };
                                            (resolve_auto_lyrics(&song, true, &deps).await, None)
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
                                        let data_dir = library.data_dir();
                                        let res = tokio::task::spawn_blocking(move || {
                                            let len = std::fs::metadata(&path).map_err(|_| "Couldn't read that lyrics file.".to_string())?.len();
                                            if len > offline::MAX_LYRICS_BYTES as u64 {
                                                return Err("That lyrics file is too large.".to_string());
                                            }
                                            let raw = std::fs::read_to_string(&path).map_err(|_| "Couldn't read that lyrics file.".to_string())?;
                                            offline::import_lyrics_raw(&data_dir, &song_id, &raw)
                                        })
                                        .await
                                        .unwrap_or_else(|_| Err("Couldn't read that lyrics file.".to_string()));
                                        finish_imported_lyrics(song, res, &lyrics, &link, &outgoing).await
                                    } else {
                                        None
                                    }
                                }
                                Request::ImportLyricsText { song, raw } => {
                                    let song_id = song.id.clone();
                                    let data_dir = library.data_dir();
                                    let res = tokio::task::spawn_blocking(move || offline::import_lyrics_raw(&data_dir, &song_id, &raw))
                                        .await
                                        .unwrap_or_else(|_| Err("Couldn't save those lyrics.".to_string()));
                                    finish_imported_lyrics(song, res, &lyrics, &link, &outgoing).await
                                }
                                Request::ImportLyricsUrl { song, url } => {
                                    let song_id = song.id.clone();
                                    let fetched = offline::fetch_lyrics_url(&innertube.http, &url).await;
                                    let res = match fetched {
                                        Ok(raw) => {
                                            let data_dir = library.data_dir();
                                            let sid = song_id.clone();
                                            tokio::task::spawn_blocking(move || offline::import_lyrics_raw(&data_dir, &sid, &raw))
                                                .await
                                                .unwrap_or_else(|_| Err("Couldn't save those lyrics.".to_string()))
                                        }
                                        Err(e) => Err(e),
                                    };
                                    finish_imported_lyrics(song, res, &lyrics, &link, &outgoing).await
                                }
                                Request::RemoveImportedLyrics(song) => {
                                    let song_id = song.id.clone();
                                    let removed = offline::remove_lyrics(&library.data_dir(), &song_id);
                                    if removed {
                                        link.bump();
                                        let _ = outgoing.send(Reply::Toast("Removed imported lyrics.".into()));
                                    }
                                    lyrics.forget(&song_id).await;
                                    let deps = LyricsDeps {
                                        innertube: &innertube,
                                        library: &library,
                                        local: &local,
                                        offline: &offline,
                                        remote: &remote_sources,
                                        lyrics: &lyrics,
                                        mods: &mods,
                                    };
                                    let mut best = resolve_auto_lyrics(&song, false, &deps).await;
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
                                Request::SetSongTuning { song_id, tuning } => {
                                    library.set_song_tuning(&song_id, tuning).await;
                                    if lib_outgoing.send(LibraryReply::Snapshot(library.snapshot().await)).is_ok() {
                                        wake();
                                    }
                                    None
                                }
                                Request::SetSongEdit { song_id, edit } => {
                                    library.set_song_edit(&song_id, edit).await;
                                    if lib_outgoing.send(LibraryReply::Snapshot(library.snapshot().await)).is_ok() {
                                        wake();
                                    }
                                    None
                                }
                                Request::MarkAiArtists { entries } => {
                                    let added = library.mark_ai_artists(entries).await;
                                    if lib_outgoing.send(LibraryReply::Snapshot(library.snapshot().await)).is_ok() {
                                        wake();
                                    }
                                    if added > 0 {
                                        Some(Reply::Toast("Marked artist as AI-generated.".into()))
                                    } else {
                                        None
                                    }
                                }
                                Request::UnmarkAiArtist { key } => {
                                    library.unmark_ai_artist(&key).await;
                                    if lib_outgoing.send(LibraryReply::Snapshot(library.snapshot().await)).is_ok() {
                                        wake();
                                    }
                                    None
                                }
                                Request::AnalyzeAudio { song_id, source, codec, sample_rate } => {
                                    let res = tokio::task::spawn_blocking(move || {
                                        let cancel = std::sync::atomic::AtomicBool::new(false);
                                        crate::audio::analyzer::analyze_buffer(source, &codec, sample_rate, &cancel)
                                    })
                                    .await
                                    .unwrap_or_else(|_| Err("Audio analysis stopped unexpectedly.".into()));
                                    Some(Reply::AudioAnalyzed { song_id, result: res })
                                }
                                Request::AutoSyncLyrics { song_id, source, lines, manual } => {
                                    // wait up to 6s for the stream buffer to fill so auto-sync doesn't analyze an empty 0:00 buffer
                                    for _ in 0..30 {
                                        if source.has_enough(768 * 1024) || source.failed() || source.dropped() {
                                            break;
                                        }
                                        tokio::time::sleep(Duration::from_millis(200)).await;
                                    }
                                    if source.dropped() {
                                        None
                                    } else {
                                        let res = tokio::task::spawn_blocking(move || {
                                            let cancel = std::sync::atomic::AtomicBool::new(false);
                                            crate::audio::vocal_sync::auto_sync_buffer(source, &lines, &cancel)
                                        })
                                        .await
                                        .unwrap_or_else(|_| Err("Lyrics auto-sync stopped unexpectedly.".into()));
                                        Some(Reply::LyricsAutoSynced { song_id, manual, result: res })
                                    }
                                }
                                Request::PickCoverImage { song_id } => {
                                    let picked = crate::system::pick_file("Choose cover image", "Images", &["png", "jpg", "jpeg", "webp"]).await;
                                    picked.map(|path| Reply::PickedCoverImage { song_id, path })
                                }
                                Request::ImportEqFile => {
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
                                Request::AutoEqIndex { refresh } => {
                                    let res = natki_core::autoeq::load_index(
                                        &innertube.http,
                                        &library.data_dir(),
                                        refresh,
                                    )
                                    .await;
                                    Some(Reply::AutoEqIndex(res))
                                }
                                Request::AutoEqPreset(entry) => {
                                    let res = natki_core::autoeq::fetch_preset(
                                        &innertube.http,
                                        &library.data_dir(),
                                        &entry,
                                    )
                                    .await;
                                    Some(Reply::AutoEqPreset(res))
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
                                Request::UpgradeStream { song, main_source, position_secs } => {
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
                                Request::Recover | Request::ResetYouTubeSession | Request::UpdateSettings(_) => unreachable!(),
                                Request::TestProxy(cfg) => {
                                    Some(Reply::ProxyTested(InnerTube::test_proxy(&cfg).await))
                                }
                                Request::TestPoToken(url) => {
                                    let res = if url.trim().is_empty() && innertube.has_builtin_potoken() {
                                        innertube.test_builtin_potoken().await
                                    } else {
                                        InnerTube::test_potoken_provider(&url).await
                                    };
                                    Some(Reply::PoTokenTested(res))
                                }
                                Request::Collection(id) => {
                                    let result = load_collection(&innertube, &library, &remote_sources, &local, &offline, &id).await;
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
                                    let (emit, note) = match edit {
                                        PlaylistEdit::AddAll { songs, playlist_id, name } => {
                                            let count = songs.len();
                                            if playlist_id == LOCAL_LIKED_ID {
                                                library.like_songs_batch(songs).await;
                                                (true, Some(if count == 1 { format!("Added to {name}.") } else { format!("Added {count} songs to {name}.") }))
                                            } else {
                                                let rep = library.add_all_to_playlist_report(songs, &playlist_id).await;
                                                let note = if rep.added == 0 && rep.skipped_duplicates > 0 {
                                                    if count == 1 {
                                                        format!("Already in {name}.")
                                                    } else {
                                                        format!("All songs are already in {name}.")
                                                    }
                                                } else if rep.skipped_duplicates > 0 {
                                                    format!("Added {} to {name} ({} duplicates skipped).", rep.added, rep.skipped_duplicates)
                                                } else if rep.added == 1 {
                                                    format!("Added to {name}.")
                                                } else {
                                                    format!("Added {} songs to {name}.", rep.added)
                                                };
                                                (rep.added > 0, Some(note))
                                            }
                                        }
                                        PlaylistEdit::Remove { song_id, playlist_id } => {
                                            library.remove_from_playlist(&song_id, &playlist_id).await;
                                            (true, Some("Taken out of the playlist.".to_string()))
                                        }
                                        PlaylistEdit::Move { playlist_id, song_id, onto } => {
                                            if playlist_id == LOCAL_LIKED_ID {
                                                library.move_in_liked(&song_id, &onto).await;
                                            } else {
                                                library.move_in_playlist(&playlist_id, &song_id, &onto).await;
                                            }
                                            (true, None)
                                        }
                                        PlaylistEdit::MovePlaylist { playlist_id, onto } => {
                                            let moved = library.move_playlist(&playlist_id, &onto).await;
                                            (moved, None)
                                        }
                                        PlaylistEdit::CreateFolder { id, name, playlist_ids } => {
                                            let created = library.create_folder(id, name, playlist_ids).await;
                                            (created, created.then(|| "Folder created.".to_string()))
                                        }
                                        PlaylistEdit::RenameFolder { id, name } => {
                                            let renamed = library.rename_folder(&id, name).await;
                                            (renamed, renamed.then(|| "Folder renamed.".to_string()))
                                        }
                                        PlaylistEdit::DeleteFolder(id) => {
                                            let deleted = library.delete_folder(&id).await;
                                            (deleted, deleted.then(|| "Folder ungrouped.".to_string()))
                                        }
                                        PlaylistEdit::ToggleFolderCollapsed(id) => {
                                            (library.toggle_folder_collapsed(&id).await, None)
                                        }
                                        PlaylistEdit::SetFolderCollapsed { id, collapsed } => {
                                            (library.set_folder_collapsed(&id, collapsed).await, None)
                                        }
                                        PlaylistEdit::MovePlaylistToFolder { playlist_id, folder_id, onto, after } => {
                                            let moved = library.move_playlist_to_folder(&playlist_id, folder_id.as_deref(), onto.as_deref(), after).await;
                                            (moved, None)
                                        }
                                        PlaylistEdit::GroupPlaylistsIntoFolder { id, name, first_id, second_id } => {
                                            let created = library.group_playlists_into_folder(id, name, first_id, second_id).await;
                                            (created, created.then(|| "Folder created.".to_string()))
                                        }
                                        PlaylistEdit::MoveFolder { folder_id, onto } => {
                                            (library.move_folder(&folder_id, &onto).await, None)
                                        }
                                        PlaylistEdit::Edit { id, name, description, cover } => {
                                            library.edit_playlist(&id, name, description).await;
                                            let trouble = match cover {
                                                Some(pick) => apply_cover(&library, &id, pick).await,
                                                None => None,
                                            };
                                            (true, trouble)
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
                                            (true, trouble.or_else(|| Some(format!("Made \u{201c}{name}\u{201d}."))))
                                        }
                                        PlaylistEdit::Delete(id) => {
                                            library.delete_playlist(&id).await;
                                            (true, Some("Playlist deleted.".to_string()))
                                        }
                                        PlaylistEdit::TogglePin(id) => {
                                            library.toggle_pin(&id).await;
                                            (true, None)
                                        }
                                        PlaylistEdit::ToggleInMine(id) => (true, Some(if library.toggle_in_my_playlists(&id).await {
                                            "Added to your playlists.".to_string()
                                        } else {
                                            "Removed from your playlists. It stays in From devices.".to_string()
                                        })),
                                        PlaylistEdit::ToggleSavedCollection { id, kind, title, subtitle, cover } => {
                                            let saved = library.toggle_saved_collection(id, kind, title, subtitle, cover).await;
                                            let noun = match kind {
                                                SavedCollectionKind::Album => "album",
                                                SavedCollectionKind::Playlist => "playlist",
                                            };
                                            (true, Some(if saved {
                                                format!("Saved {noun} to your library.")
                                            } else {
                                                format!("Removed {noun} from your library.")
                                            }))
                                        }
                                        PlaylistEdit::RemoveSavedCollection { id, kind } => {
                                            let removed = library.remove_saved_collection(kind, &id).await;
                                            (true, removed.then(|| "Removed from your library.".to_string()))
                                        }
                                        PlaylistEdit::ToggleFollowArtist { id, name, thumbnail, subscribers } => {
                                            let label = if name.trim().is_empty() { "artist".to_string() } else { name.trim().to_string() };
                                            let followed = library.toggle_follow_artist(id, name, thumbnail, subscribers).await;
                                            (true, Some(if followed {
                                                format!("Following {label}.")
                                            } else {
                                                format!("Unfollowed {label}.")
                                            }))
                                        }
                                        PlaylistEdit::TogglePinArtist(id) => {
                                            let note = library.toggle_pin_artist(&id).await.map(|pinned| {
                                                if pinned { "Pinned artist." } else { "Unpinned artist." }.to_string()
                                            });
                                            (note.is_some(), note)
                                        }
                                        PlaylistEdit::RefreshFollowedArtist { id, name, thumbnail, subscribers, latest_release } => {
                                            let meta_changed = library.update_followed_artist_meta(&id, name, thumbnail, subscribers).await;
                                            let rel_changed = if let Some(album) = latest_release {
                                                let rel = ArtistRelease::from_album(&album, Library::now_ms());
                                                library.record_artist_release(&id, Some(rel), true).await.0
                                            } else {
                                                library.mark_artist_release_seen(&id).await
                                            };
                                            (meta_changed || rel_changed, None)
                                        }
                                        PlaylistEdit::MarkArtistReleaseSeen(id) => {
                                            (library.mark_artist_release_seen(&id).await, None)
                                        }
                                        PlaylistEdit::MarkAllReleasesSeen => {
                                            (library.mark_all_releases_seen().await, None)
                                        }
                                    };
                                    if emit && lib_outgoing.send(LibraryReply::Snapshot(library.snapshot().await)).is_ok() {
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
                                    if song.is_remote_server() {
                                        remote_sources.report_play(&song, true);
                                    }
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
                                Request::StorageStats => {
                                    let _ = outgoing.send(Reply::AutoBackups(natki_core::backup::list_auto_backups(&library.data_dir())));
                                    Some(Reply::Storage(compute_storage(&library, &local, &offline).await))
                                }
                                Request::DiagnoseLibrary => {
                                    Some(Reply::LibraryDoctor(library.diagnose_library().await))
                                }
                                Request::RepairLibrary => {
                                    let report = library.repair_library().await;
                                    let snap = library.snapshot().await;
                                    let _ = lib_outgoing.send(LibraryReply::Snapshot(snap));
                                    Some(Reply::LibraryDoctorFixed(report))
                                }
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
                                    let deps = OfflineDlDeps {
                                        innertube: &innertube,
                                        remote_sources: Some(&remote_sources),
                                        offline: &offline,
                                        library: &library,
                                        local: &local,
                                        sem: &download_sem,
                                        active: &active_downloads,
                                        fail_streak: &consecutive_dl_failures,
                                        outgoing: &outgoing,
                                        wake: &wake,
                                    };
                                    let _ = enqueue_offline_download(song, high_quality, false, &deps).await;
                                    None
                                }
                                Request::DownloadBatch { songs, high_quality } => {
                                    consecutive_dl_failures.store(0, Ordering::Release);
                                    let is_batch = songs.len() > 1;
                                    let deps = OfflineDlDeps {
                                        innertube: &innertube,
                                        remote_sources: Some(&remote_sources),
                                        offline: &offline,
                                        library: &library,
                                        local: &local,
                                        sem: &download_sem,
                                        active: &active_downloads,
                                        fail_streak: &consecutive_dl_failures,
                                        outgoing: &outgoing,
                                        wake: &wake,
                                    };
                                    let mut queued = 0usize;
                                    for song in songs {
                                        if enqueue_offline_download(song, high_quality, is_batch, &deps).await {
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
                                        let deps = OfflineDlDeps {
                                            innertube: &innertube,
                                            remote_sources: Some(&remote_sources),
                                            offline: &offline,
                                            library: &library,
                                            local: &local,
                                            sem: &download_sem,
                                            active: &active_downloads,
                                            fail_streak: &consecutive_dl_failures,
                                            outgoing: &outgoing,
                                            wake: &wake,
                                        };
                                        let mut queued = 0usize;
                                        for song in songs {
                                            if enqueue_offline_download(song, high_quality, is_batch, &deps).await {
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
                                Request::PrepareBackupExport => {
                                    let mod_count = mods.read().await.len();
                                    let summary = library.backup_summary(mod_count).await;
                                    Some(Reply::BackupExportReady(summary))
                                }
                                Request::RunBackupExport { scope } => {
                                    run_backup_export(&library, &mods, scope, &outgoing, &wake).await;
                                    None
                                }
                                Request::ImportUserData | Request::PickBackupImport => {
                                    pick_backup_import(&outgoing, &wake).await;
                                    None
                                }
                                Request::PreviewBackupPath(path) => {
                                    let _ = outgoing.send(Reply::BackupImportReady(read_backup_preview(&path)));
                                    wake();
                                    None
                                }
                                Request::RunBackupImport { path, scope, mode } => {
                                    run_backup_import(&library, &mods, path, scope, mode, &outgoing, &lib_outgoing, &wake).await;
                                    None
                                }
                                Request::LocalTracks => Some(Reply::LocalTracks { tracks: local.all().await, scanning: false }),
                                Request::ReorderLocal { track_id, onto_id } => {
                                    let tracks = local.reorder(&track_id, &onto_id).await;
                                    let _ = outgoing.send(Reply::LocalTracks { tracks, scanning: false });
                                    wake();
                                    None
                                }
                                Request::RemoteList => Some(Reply::Remote(RemoteReply::List(remote_sources.list().await))),
                                Request::RemoteSave { account, secret } => {
                                    let res = remote_sources.upsert(account, secret).await;
                                    if res.is_ok() {
                                        let _ = outgoing.send(Reply::Remote(RemoteReply::List(remote_sources.list().await)));
                                    }
                                    Some(Reply::Remote(RemoteReply::Saved(res)))
                                }
                                Request::RemoteDelete(account_id) => {
                                    let res = remote_sources.remove(&account_id).await.map(|_| account_id);
                                    if res.is_ok() {
                                        let _ = outgoing.send(Reply::Remote(RemoteReply::List(remote_sources.list().await)));
                                    }
                                    Some(Reply::Remote(RemoteReply::Removed(res)))
                                }
                                Request::RemoteTest { account, secret } => {
                                    let res = remote_sources.test_connection(account, secret).await;
                                    Some(Reply::Remote(RemoteReply::Tested(res)))
                                }
                                Request::RemoteBrowse { account_id, query } => {
                                    let q = query.trim();
                                    let result = remote_sources.browse(&account_id, (!q.is_empty()).then_some(q)).await;
                                    Some(Reply::Remote(RemoteReply::Browsed { account_id, query, result }))
                                }
                                Request::RemotePlexPinCancel => {
                                    if let Some(h) = plex_pin_abort.lock().await.take() {
                                        h.abort();
                                    }
                                    None
                                }
                                Request::RemotePlexPinStart { account_id } => {
                                    if let Some(h) = plex_pin_abort.lock().await.take() {
                                        h.abort();
                                    }
                                    let res = remote_sources.start_plex_pin(account_id.as_deref()).await;
                                    match res {
                                        Ok(pin) => {
                                            let _ = natki_core::integrations::open_in_browser(&pin.auth_url);
                                            let _ = outgoing.send(Reply::Remote(RemoteReply::PlexPinStarted(Ok(pin.clone()))));
                                            wake();
                                            let rs = remote_sources.clone();
                                            let out = outgoing.clone();
                                            let wk = wake.clone();
                                            let slot = plex_pin_abort.clone();
                                            let handle = tokio::spawn(async move {
                                                let mut finished = false;
                                                for _ in 0..60 {
                                                    tokio::time::sleep(Duration::from_millis(2500)).await;
                                                    match rs.poll_plex_pin(pin.id, &pin.device_id).await {
                                                        Ok(poll) if poll.token.is_some() => {
                                                            let _ = out.send(Reply::Remote(RemoteReply::PlexPinAuthorized(Ok(poll))));
                                                            wk();
                                                            finished = true;
                                                            break;
                                                        }
                                                        Ok(_) => {}
                                                        Err(err) => {
                                                            let _ = out.send(Reply::Remote(RemoteReply::PlexPinAuthorized(Err(err))));
                                                            wk();
                                                            finished = true;
                                                            break;
                                                        }
                                                    }
                                                }
                                                if !finished {
                                                    let _ = out.send(Reply::Remote(RemoteReply::PlexPinAuthorized(Err("Plex sign-in timed out.".into()))));
                                                    wk();
                                                }
                                                slot.lock().await.take();
                                            });
                                            *plex_pin_abort.lock().await = Some(handle.abort_handle());
                                            None
                                        }
                                        Err(err) => Some(Reply::Remote(RemoteReply::PlexPinStarted(Err(err)))),
                                    }
                                }
                                Request::RemoteDiscoverDlna => {
                                    let found = remote_sources.discover_dlna_lan().await;
                                    Some(Reply::Remote(RemoteReply::DlnaDiscovered(found)))
                                }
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
                                    let tracks_now = local.all().await;
                                    let genre_pairs: Vec<(String, String)> = tracks_now
                                        .into_iter()
                                        .filter_map(|t| t.genre.map(|g| (t.id, g)))
                                        .collect();
                                    library.record_song_genres(genre_pairs).await;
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
                                        None => {
                                            let trimmed_q = query.trim();
                                            let am_link = apple_music::parse_apple_music_url(trimmed_q);
                                            let is_sp_short = trimmed_q.contains("spoti.fi/") || trimmed_q.contains("spotify.link/");
                                            let sp_link = spotify::parse_spotify_link(trimmed_q);
                                            if let Some((kind, _, _)) = am_link {
                                                if kind != AppleMusicLinkKind::Song {
                                                    Err("Use Settings → Music Sync → Quick import for playlists and albums.".to_string())
                                                } else {
                                                    match apple_music::fetch_public_link(&innertube.http, &apple, trimmed_q).await {
                                                        Ok((_, _, _, tracks)) if !tracks.is_empty() => {
                                                            resolve_external_song_search(&innertube, &shared_matches, &tracks[0], hide_explicit).await
                                                        }
                                                        Ok(_) => Err("Couldn't find that track at the pasted link.".to_string()),
                                                        Err(e) => Err(e),
                                                    }
                                                }
                                            } else if sp_link.is_some() || is_sp_short {
                                                if matches!(sp_link, Some((k, _)) if k != SpotifyLinkKind::Track) {
                                                    Err("Use Settings → Music Sync → Quick import for playlists and albums.".to_string())
                                                } else {
                                                    match spotify::fetch_public_link(&innertube.http, trimmed_q).await {
                                                        Ok((kind, _, _, tracks)) if kind == SpotifyLinkKind::Track && !tracks.is_empty() => {
                                                            resolve_external_song_search(&innertube, &shared_matches, &tracks[0], hide_explicit).await
                                                        }
                                                        Ok((kind, _, _, _)) if kind != SpotifyLinkKind::Track => {
                                                            Err("Use Settings → Music Sync → Quick import for playlists and albums.".to_string())
                                                        }
                                                        Ok(_) => Err("Couldn't find that track at the pasted link.".to_string()),
                                                        Err(e) => Err(e),
                                                    }
                                                }
                                            } else {
                                                innertube.search_summary(&query).await.map(|s| {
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
                                                })
                                                .map_err(|_| "Couldn't search right now. Check your connection and try again.".to_string())
                                            }
                                        }
                                        Some(f) => innertube.search(&query, f).await.map(|r| SearchOutcome {
                                            items: strip_explicit(r.items, hide_explicit),
                                            continuation: r.continuation,
                                            ..SearchOutcome::default()
                                        })
                                        .map_err(|_| "Couldn't search right now. Check your connection and try again.".to_string()),
                                    };
                                    Some(Reply::Search { query, filter, result })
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
                                    let lib_for_genre = library.clone();
                                    let rt_handle = tokio::runtime::Handle::current();
                                    natki_core::song_about::load(&innertube, &song, move |about| {
                                        if let Some(first_genre) = about.genre.as_deref().map(str::trim).filter(|g| !g.is_empty()).map(str::to_string) {
                                            let lib = lib_for_genre.clone();
                                            let sid = song_id.clone();
                                            rt_handle.spawn(async move {
                                                lib.record_song_genres(vec![(sid, first_genre)]).await;
                                            });
                                        }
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
                                Request::SaveRecapPng { width, height, pixels, filename } => {
                                    let picked = crate::system::save_file("Export Recap Card", &filename, "PNG Image", &["png"]).await;
                                    if let Some(mut path) = picked {
                                        if path.extension().and_then(|e| e.to_str()).is_none_or(|e| !e.eq_ignore_ascii_case("png")) {
                                            path.set_extension("png");
                                        }
                                        let saved = tokio::task::spawn_blocking(move || {
                                            image::save_buffer(&path, &pixels, width, height, image::ColorType::Rgba8)
                                        })
                                        .await;
                                        match saved {
                                            Ok(Ok(())) => Some(Reply::Toast("Saved recap card PNG.".into())),
                                            _ => Some(Reply::Toast("Couldn't save recap card PNG.".into())),
                                        }
                                    } else {
                                        None
                                    }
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
                                    #[cfg(not(any(target_os = "android", target_os = "ios")))]
                                    crate::webview_login::desktop::clear_webview_session(&library.data_dir(), "spotify");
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
                            shared_matches: shared_matches.clone(),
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
                            shared_matches: shared_matches.clone(),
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
                            shared_matches: shared_matches.clone(),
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
                                    let probe = SpotifyTrack {
                                        source_id: track.source_id.clone(),
                                        title: track.title.clone(),
                                        artist: track.artist.clone(),
                                        album: track.album.clone(),
                                        duration_ms: track.duration_ms,
                                        added_at_ms: None,
                                        isrc: track.isrc.clone(),
                                        cover_url: track.cover_url.clone(),
                                    };
                                    spotify.pin_match(track.source_id, song.clone());
                                    shared_matches.pin(&probe, song.clone());
                                    if let Some(old_id) = track.matched_video_id.as_deref().filter(|id| *id != song.id) {
                                        if let Some(ref pid) = track.target_playlist_id {
                                            library.remove_from_playlist(old_id, pid).await;
                                        } else {
                                            library.undo_spotify_sync(&[old_id.to_string()], &[], &[]).await;
                                        }
                                    }
                                    if let Some(pid) = track.target_playlist_id {
                                        library.add_all_to_playlist(vec![song.clone()], &pid).await;
                                    } else {
                                        library.like_songs_batch(vec![song.clone()]).await;
                                    }
                                    if spotify.config().auto_download_synced {
                                        let hq = library.get_settings().await.high_quality_audio;
                                        let deps = OfflineDlDeps {
                                            innertube: &innertube,
                                            remote_sources: None,
                                            offline: &offline,
                                            library: &library,
                                            local: &local,
                                            sem: &download_sem,
                                            active: &active_downloads,
                                            fail_streak: &consecutive_dl_failures,
                                            outgoing: &outgoing,
                                            wake: &wake,
                                        };
                                        let _ = enqueue_offline_download(song, hq, false, &deps).await;
                                    }
                                    let _ = lib_outgoing.send(LibraryReply::Snapshot(library.snapshot().await));
                                    let _ = outgoing.send(Reply::Spotify(SpotifyNews::Snapshot(spotify.snapshot())));
                                    Some(Reply::Toast("Pinned selected version.".into()))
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
                                    #[cfg(not(any(target_os = "android", target_os = "ios")))]
                                    crate::webview_login::desktop::clear_webview_session(&library.data_dir(), "apple_music");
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
                            shared_matches: shared_matches.clone(),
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
                            shared_matches: shared_matches.clone(),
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
                            shared_matches: shared_matches.clone(),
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
                                    let probe = SpotifyTrack {
                                        source_id: track.source_id.clone(),
                                        title: track.title.clone(),
                                        artist: track.artist.clone(),
                                        album: track.album.clone(),
                                        duration_ms: track.duration_ms,
                                        added_at_ms: None,
                                        isrc: track.isrc.clone(),
                                        cover_url: track.cover_url.clone(),
                                    };
                                    apple.pin_match(track.source_id, song.clone());
                                    shared_matches.pin(&probe, song.clone());
                                    if let Some(old_id) = track.matched_video_id.as_deref().filter(|id| *id != song.id) {
                                        if let Some(ref pid) = track.target_playlist_id {
                                            library.remove_from_playlist(old_id, pid).await;
                                        } else {
                                            library.undo_spotify_sync(&[old_id.to_string()], &[], &[]).await;
                                        }
                                    }
                                    if let Some(pid) = track.target_playlist_id {
                                        library.add_all_to_playlist(vec![song.clone()], &pid).await;
                                    } else {
                                        library.like_songs_batch(vec![song.clone()]).await;
                                    }
                                    if apple.config().auto_download_synced {
                                        let hq = library.get_settings().await.high_quality_audio;
                                        let deps = OfflineDlDeps {
                                            innertube: &innertube,
                                            remote_sources: None,
                                            offline: &offline,
                                            library: &library,
                                            local: &local,
                                            sem: &download_sem,
                                            active: &active_downloads,
                                            fail_streak: &consecutive_dl_failures,
                                            outgoing: &outgoing,
                                            wake: &wake,
                                        };
                                        let _ = enqueue_offline_download(song, hq, false, &deps).await;
                                    }
                                    let _ = lib_outgoing.send(LibraryReply::Snapshot(library.snapshot().await));
                                    let _ = outgoing.send(Reply::AppleMusic(AppleMusicNews::Snapshot(apple.snapshot())));
                                    Some(Reply::Toast("Pinned selected version.".into()))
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
                                    #[cfg(not(any(target_os = "android", target_os = "ios")))]
                                    crate::webview_login::desktop::clear_webview_session(&library.data_dir(), "ytmusic");
                                    sync_ytmusic_auth(&innertube, &ytmusic, &library.get_settings().await).await;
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
                                    let it_c = innertube.clone();
                                    let lib_c = library.clone();
                                    let out_c = outgoing.clone();
                                    let http_c = innertube.yt_http();
                                    let wake_c = wake.clone();
                                    let _ = outgoing.send(Reply::YouTubeMusic(YouTubeMusicNews::Connecting(true)));
                                    let _ = outgoing.send(Reply::YouTubeMusic(YouTubeMusicNews::Snapshot(ytmusic.snapshot())));
                                    let handle = tokio::spawn(async move {
                                        match ytmusic_webview_connect(&http_c, &ytm_c, &out_c, &wake_c).await {
                                            Ok(name) => {
                                                let settings = lib_c.get_settings().await;
                                                sync_ytmusic_auth(&it_c, &ytm_c, &settings).await;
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
                                        let it_c = innertube.clone();
                                        let lib_c = library.clone();
                                        let out_c = outgoing.clone();
                                        let http_c = innertube.yt_http();
                                        let wake_c = wake.clone();
                                        let _ = outgoing.send(Reply::YouTubeMusic(YouTubeMusicNews::Connecting(true)));
                                        let _ = outgoing.send(Reply::YouTubeMusic(YouTubeMusicNews::Snapshot(ytmusic.snapshot())));
                                        tokio::spawn(async move {
                                            match youtube_music::verify_session(&http_c, &ytm_c).await {
                                                Ok(name) => {
                                                    let settings = lib_c.get_settings().await;
                                                    sync_ytmusic_auth(&it_c, &ytm_c, &settings).await;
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
                            shared_matches: shared_matches.clone(),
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
                            shared_matches: shared_matches.clone(),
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
                                                            .create_playlist_with_source(
                                                                pid.clone(),
                                                                title.clone(),
                                                                Some("Imported from YouTube Music".into()),
                                                                None,
                                                                Some(natki_core::library::PlaylistSource::YoutubeMusic),
                                                            )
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
                                    let res = youtube_music::fetch_playlists_session(&innertube.yt_http(), &ytmusic).await;
                                    if let Ok(ref list) = res {
                                        ytmusic.set_cached_playlists(list.clone());
                                    }
                                    let _ = outgoing.send(Reply::YouTubeMusic(YouTubeMusicNews::Snapshot(ytmusic.snapshot())));
                                    Some(Reply::YouTubeMusic(YouTubeMusicNews::RemotePlaylists(res)))
                                }
                                Request::YtMusicFetchRemoteTracks { collection_id } => {
                                    let yt_http = innertube.yt_http();
                                    let res = if collection_id == youtube_music::LIKED_COLLECTION_ID {
                                        youtube_music::fetch_liked_songs_session(&yt_http, &ytmusic).await
                                    } else {
                                        youtube_music::fetch_playlist_tracks_session(&yt_http, &ytmusic, &collection_id).await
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
                                Request::SpotifyImportArtists => {
                                    let sp_bg = spotify.clone();
                                    let svc = SyncServices {
                                        innertube: innertube.clone(),
                                        library: library.clone(),
                                        local: local.clone(),
                                        offline: offline.clone(),
                                        download_sem: download_sem.clone(),
                                        active_downloads: active_downloads.clone(),
                                        fail_streak: consecutive_dl_failures.clone(),
                            shared_matches: shared_matches.clone(),
                                        outgoing: outgoing.clone(),
                                        lib_outgoing: lib_outgoing.clone(),
                                        wake: wake.clone(),
                                    };
                                    tokio::spawn(async move {
                                        run_spotify_artist_import(&sp_bg, &svc).await;
                                    });
                                    None
                                }
                                Request::YtMusicImportArtists => {
                                    let ytm_bg = ytmusic.clone();
                                    let svc = SyncServices {
                                        innertube: innertube.clone(),
                                        library: library.clone(),
                                        local: local.clone(),
                                        offline: offline.clone(),
                                        download_sem: download_sem.clone(),
                                        active_downloads: active_downloads.clone(),
                                        fail_streak: consecutive_dl_failures.clone(),
                            shared_matches: shared_matches.clone(),
                                        outgoing: outgoing.clone(),
                                        lib_outgoing: lib_outgoing.clone(),
                                        wake: wake.clone(),
                                    };
                                    tokio::spawn(async move {
                                        run_ytmusic_artist_import(&ytm_bg, &svc).await;
                                    });
                                    None
                                }
                                Request::CheckArtistReleases => {
                                    run_release_radar_pass(
                                        true,
                                        &release_check_lock,
                                        &innertube,
                                        &library,
                                        &outgoing,
                                        &lib_outgoing,
                                        &wake,
                                    )
                                    .await;
                                    None
                                }
                            };
                            if innertube.take_auth_expired() {
                                ytmusic.mark_needs_reconnect();
                                sync_ytmusic_auth(&innertube, &ytmusic, &library.get_settings().await).await;
                                let _ = outgoing.send(Reply::YouTubeMusic(YouTubeMusicNews::Snapshot(ytmusic.snapshot())));
                                let _ = outgoing.send(Reply::Toast("YouTube Music session expired — fell back to guest mode.".into()));
                                wake();
                            }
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
        let discord = Discord::start(crate::shell::integrations::builtin_discord_client_id().unwrap_or_default());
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

    pub fn video_stream(&self, song: SongItem, high_quality: bool) {
        let _ = self.requests.send(Request::VideoStream { song, high_quality });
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

fn network_config_from_settings(s: &AppSettings) -> YouTubeNetworkConfig {
    let ip_family = match s
        .prefs
        .pointer("/network/ipVersion")
        .and_then(Value::as_str)
        .unwrap_or("auto")
    {
        "v4" => IpFamily::V4,
        "v6" => IpFamily::V6,
        _ => IpFamily::Auto,
    };
    let enabled = s.prefs.pointer("/network/proxyEnabled").and_then(Value::as_bool).unwrap_or(false);
    let scheme = match s
        .prefs
        .pointer("/network/proxyScheme")
        .and_then(Value::as_str)
        .unwrap_or("http")
    {
        "socks5" => ProxyScheme::Socks5,
        _ => ProxyScheme::Http,
    };
    let host_port = s
        .prefs
        .pointer("/network/proxyHostPort")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let username = s
        .prefs
        .pointer("/network/proxyUser")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let password = s
        .prefs
        .pointer("/network/proxyPass")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let proxy = if enabled && !host_port.trim().is_empty() {
        Some(ProxyConfig { enabled, scheme, host_port, username, password })
    } else {
        None
    };
    let potoken_url = s
        .prefs
        .pointer("/network/potokenUrl")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|u| !u.is_empty())
        .map(str::to_string);
    YouTubeNetworkConfig { ip_family, proxy, potoken_url }
}

fn ytmusic_auth_flags(s: &AppSettings) -> (bool, bool) {
    let playback = s
        .prefs
        .pointer("/ytmusic/useAuthForPlayback")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let browse = s
        .prefs
        .pointer("/ytmusic/useAuthForBrowse")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    (playback, browse)
}

async fn sync_ytmusic_auth(innertube: &Arc<InnerTube>, ytmusic: &YouTubeMusicStore, settings: &AppSettings) {
    let (use_playback, use_browse) = ytmusic_auth_flags(settings);
    let auth = ytmusic.to_session_auth(use_playback, use_browse);
    let should_warm = auth.use_for_playback && auth.has_cookie();
    innertube.set_session_auth(auth).await;
    if should_warm {
        let it_warm = innertube.clone();
        tokio::spawn(async move {
            it_warm.warm_builtin_potoken().await;
        });
    }
}

async fn finish_imported_lyrics(
    song: SongItem,
    res: Result<Lyrics, String>,
    lyrics: &LyricsService,
    link: &LinkHub,
    outgoing: &mpsc::Sender<Reply>,
) -> Option<Reply> {
    match res {
        Ok(mut found) => {
            let title = song.title.clone();
            lyrics.forget(&song.id).await;
            romanize_lyrics(&mut found).await;
            link.bump();
            let _ = outgoing.send(Reply::Toast(format!("Imported lyrics for {title}.")));
            Some(Reply::Lyrics { song_id: song.id, lyrics: Some(found), picked: None })
        }
        Err(message) => Some(Reply::Toast(message)),
    }
}

async fn romanize_lyrics(found: &mut Lyrics) {
    let hangul = crate::shell::romanize::HANGUL.load(std::sync::atomic::Ordering::Relaxed);
    crate::shell::romanize::populate_romanisation(found, hangul, false).await;
}

struct LyricsDeps<'a> {
    innertube: &'a Arc<InnerTube>,
    library: &'a Arc<Library>,
    local: &'a Arc<LocalMusic>,
    offline: &'a Arc<offline::OfflineStore>,
    remote: &'a Arc<natki_core::sources::RemoteSources>,
    lyrics: &'a Arc<LyricsService>,
    mods: &'a Arc<tokio::sync::RwLock<Vec<Module>>>,
}

// resolves lyrics in priority order: imported .lrc -> local sidecar .lrc -> embedded tags -> enabled lyrics modules -> built-in providers
async fn resolve_auto_lyrics(song: &SongItem, include_imported: bool, deps: &LyricsDeps<'_>) -> Option<Lyrics> {
    let song_id = &song.id;
    let mut from_override = if include_imported {
        offline::load_lyrics(&deps.library.data_dir(), song_id).and_then(|lrc| {
            let mut parsed = natki_core::lyrics::parser::LyricsParser::parse(&lrc, LyricsProvider::Module)?;
            parsed.provider_name = IMPORTED_LYRICS_NAME.into();
            Some(parsed)
        })
    } else {
        None
    };
    if from_override.is_none() && song.source.as_deref() == Some("local") {
        if let Some(lrc) = deps.local.sidecar_lyrics(song_id).await {
            if let Some(mut parsed) = natki_core::lyrics::parser::LyricsParser::parse(&lrc, LyricsProvider::Module) {
                parsed.provider_name = LOCAL_LYRICS_NAME.into();
                from_override = Some(parsed);
            }
        }
    }
    if from_override.is_none() && song.is_remote_server() {
        if let Some(raw) = deps.remote.fetch_lyrics(song).await {
            if let Some(mut parsed) = natki_core::lyrics::parser::LyricsParser::parse(&raw, LyricsProvider::Module) {
                parsed.provider_name = "Media server".into();
                from_override = Some(parsed);
            }
        }
    }
    if from_override.is_none() {
        let embedded_path = if song.source.as_deref() == Some("local") {
            deps.local.get(song_id).await.map(|t| PathBuf::from(t.path))
        } else if song.source.is_none() || song.is_remote_server() {
            match deps.offline.lookup_for_playback(song_id) {
                LookupResult::Ready { path, .. } => Some(path),
                _ => None,
            }
        } else {
            None
        };
        if let Some(path) = embedded_path {
            if let Some(raw) = tokio::task::spawn_blocking(move || natki_core::lyrics::embedded::extract_embedded_lyrics(&path))
                .await
                .ok()
                .flatten()
            {
                if let Some(mut parsed) = natki_core::lyrics::parser::LyricsParser::parse(&raw, LyricsProvider::Module) {
                    parsed.provider_name = EMBEDDED_LYRICS_NAME.into();
                    from_override = Some(parsed);
                }
            }
        }
    }
    if from_override.is_none() {
        let lyric_mods: Vec<Module> = deps
            .mods
            .read()
            .await
            .iter()
            .filter(|m| m.enabled && m.has_lyrics())
            .cloned()
            .collect();
        let track = track_of(song);
        for module in &lyric_mods {
            if let Some(found) = modules::lyrics(&deps.innertube.http, module, &track).await {
                from_override = Some(found);
                break;
            }
        }
    }
    match from_override {
        Some(found) => Some(found),
        None => {
            let settings = deps.library.get_settings().await;
            let providers = settings.ordered_enabled_providers();
            let order_first = settings.prefs.pointer("/nowPlaying/lyricsOrderOverride").and_then(Value::as_bool).unwrap_or(false);
            let query = LyricsQuery::from_song(song, None, None);
            deps.lyrics.lyrics(query, &providers, order_first).await.best
        }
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

async fn load_collection(
    innertube: &InnerTube,
    library: &Library,
    remote_sources: &natki_core::sources::RemoteSources,
    local: &natki_core::local::LocalMusic,
    offline: &natki_core::offline::OfflineStore,
    id: &CollectionId,
) -> Result<Collection, String> {
    let sorry = |_| "Couldn't open this. Check your connection and try again.".to_string();
    match id {
        CollectionId::Album(browse_id) => {
            if let Some((account_id, item_id)) = natki_core::sources::parse_remote_collection_id(browse_id) {
                let col = remote_sources.album_tracks(account_id, item_id).await?;
                return Ok(Collection { title: col.title, subtitle: col.subtitle, cover: col.cover, songs: col.songs });
            }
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
            if let Some((account_id, item_id)) = natki_core::sources::parse_remote_collection_id(playlist_id) {
                let col = remote_sources.playlist_tracks(account_id, item_id).await?;
                return Ok(Collection { title: col.title, subtitle: col.subtitle, cover: col.cover, songs: col.songs });
            }
            if playlist_id == LOCAL_LIKED_ID {
                library.reload().await;
                let snap = library.snapshot().await;
                let cover = snap.liked_songs.first().map(|s| s.thumbnail.clone()).filter(|u| !u.is_empty());
                let subtitle = song_count_label(snap.liked_songs.len());
                return Ok(Collection { title: "Liked songs".into(), subtitle, cover, songs: snap.liked_songs });
            }
            if let Some(kind) = natki_core::library::SmartPlaylistKind::from_id(playlist_id) {
                let offline_ids: std::collections::HashSet<String> = offline
                    .snapshot()
                    .entries
                    .into_iter()
                    .filter(|e| e.status == natki_core::offline::OfflineStatus::Ready)
                    .map(|e| e.song.id)
                    .collect();
                let local_lossless: Vec<SongItem> = local
                    .all()
                    .await
                    .into_iter()
                    .filter(|t| {
                        let fmt = t.format.to_ascii_uppercase();
                        matches!(fmt.as_str(), "FLAC" | "ALAC" | "WAV" | "AIFF" | "WV" | "APE" | "DSD" | "DSF" | "DFF")
                    })
                    .map(|t| t.song())
                    .collect();
                let songs = library.smart_playlist_songs(kind, &offline_ids, &local_lossless).await;
                let cover = songs.first().map(|s| s.thumbnail.clone()).filter(|u| !u.is_empty());
                let subtitle = format!("{} · {}", crate::i18n::tr_str(kind.subtitle()), song_count_label(songs.len()));
                return Ok(Collection {
                    title: crate::i18n::tr_str(kind.title()).to_string(),
                    subtitle,
                    cover,
                    songs,
                });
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

async fn run_backup_export(
    library: &Library,
    mods: &Arc<tokio::sync::RwLock<Vec<Module>>>,
    scope: natki_core::backup::BackupScope,
    out: &mpsc::Sender<Reply>,
    wake: &Wake,
) {
    let default_name = natki_core::backup::backup_default_filename();
    let Some(file) = crate::system::save_file("Export Natki backup", &default_name, "JSON", &["json"]).await else {
        let _ = out.send(Reply::BackupFinished { is_import: false, result: Ok(String::new()) });
        wake();
        return;
    };
    let mod_list = if scope.modules {
        mods.read().await.clone()
    } else {
        Vec::new()
    };
    let result = match library.export_backup(scope, &mod_list).await {
        Ok(json) => {
            let tmp = file.with_extension("json.tmp");
            match std::fs::write(&tmp, &json).and_then(|_| std::fs::rename(&tmp, &file)) {
                Ok(()) => Ok("Backup exported.".into()),
                Err(_) => {
                    let _ = std::fs::remove_file(&tmp);
                    Err("Couldn't write the backup file.".into())
                }
            }
        }
        Err(e) => Err(format!("Couldn't export your backup ({e}).")),
    };
    let _ = out.send(Reply::BackupFinished { is_import: false, result });
    wake();
}

fn read_backup_preview(path: &str) -> Result<natki_core::backup::BackupPreview, String> {
    let raw = std::fs::read_to_string(path).map_err(|_| "Couldn't read that file.".to_string())?;
    let file_name = std::path::Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "natki-backup.json".into());
    Library::preview_backup(&raw, file_name, path.to_string())
}

async fn pick_backup_import(out: &mpsc::Sender<Reply>, wake: &Wake) {
    let Some(file) = crate::system::pick_file("Import Natki backup", "JSON", &["json"]).await else { return };
    let path = file.to_string_lossy().into_owned();
    let _ = out.send(Reply::BackupImportReady(read_backup_preview(&path)));
    wake();
}

async fn run_backup_import(
    library: &Library,
    mods: &Arc<tokio::sync::RwLock<Vec<Module>>>,
    path: String,
    scope: natki_core::backup::BackupScope,
    mode: natki_core::backup::BackupMode,
    out: &mpsc::Sender<Reply>,
    lib_out: &mpsc::Sender<LibraryReply>,
    wake: &Wake,
) {
    let raw = match std::fs::read_to_string(&path) {
        Ok(r) => r,
        Err(_) => {
            let _ = out.send(Reply::BackupFinished { is_import: true, result: Err("Couldn't read that file.".into()) });
            wake();
            return;
        }
    };
    let result = match library.import_backup(&raw, scope, mode).await {
        Ok((snap, _summary)) => {
            if scope.modules {
                let incoming = natki_core::backup::parse_backup_modules(&raw);
                if !incoming.is_empty() || matches!(mode, natki_core::backup::BackupMode::Replace) {
                    let updated = {
                        let mut guard = mods.write().await;
                        match mode {
                            natki_core::backup::BackupMode::Replace => {
                                *guard = incoming;
                            }
                            natki_core::backup::BackupMode::Merge => {
                                for m in incoming {
                                    if !guard.iter().any(|existing| existing.id == m.id) {
                                        guard.push(m);
                                    }
                                }
                            }
                        }
                        guard.clone()
                    };
                    let _ = modules::save(&library.data_dir(), &updated);
                    let _ = out.send(Reply::Modules(updated));
                }
            }
            let _ = lib_out.send(LibraryReply::Snapshot(snap));
            let _ = out.send(Reply::Settings(library.get_settings().await));
            let _ = out.send(Reply::AutoBackups(natki_core::backup::list_auto_backups(&library.data_dir())));
            let msg = match mode {
                natki_core::backup::BackupMode::Merge => "Backup merged. Safety snapshot saved.",
                natki_core::backup::BackupMode::Replace => "Backup restored. Safety snapshot saved.",
            };
            Ok(msg.into())
        }
        Err(e) => Err(format!("Couldn't import that backup ({e}).")),
    };
    let _ = out.send(Reply::BackupFinished { is_import: true, result });
    wake();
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

// a song living on a paired phone, local disk, or a self-hosted media server; anything else goes to youtube
async fn linked_or_local(
    link: &Arc<LinkHub>,
    local: &LocalMusic,
    remote_sources: &Arc<natki_core::sources::RemoteSources>,
    song: &SongItem,
) -> Option<Result<Playable, String>> {
    let source = song.source.as_deref()?;
    let duration = song.duration.map(|d| d as f64);
    if let Some(device_id) = source.strip_prefix("link:") {
        return Some(start_device_stream(link, device_id, song, duration).await);
    }
    if natki_core::sources::parse_source_tag(source).is_some() {
        return Some(start_remote_server_stream(remote_sources, song, duration).await);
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
    let replay_gain = match track.replay_gain {
        Some(rg) => Some(rg),
        None => {
            let p = PathBuf::from(&track.path);
            tokio::task::spawn_blocking(move || ReplayGainInfo::from_path(&p))
                .await
                .ok()
                .flatten()
        }
    };
    let meta = StreamMeta {
        provider: "Local file".into(),
        codec: if ext.is_empty() { "FILE".into() } else { track.quality() },
        mime: Some(track.mime.clone()),
        sample_rate: track.sample_rate.map(i64::from),
        bitrate: None,
        loudness_db: None,
        replay_gain,
        file_size,
        media_id: song.id.clone(),
        device: None,
    };
    Some(Ok(Playable { buffer, duration, loudness_db: None, replay_gain, meta }))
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
    Ok(Playable { buffer, duration, loudness_db: None, replay_gain: None, meta })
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
        client_name: None,
    };
    let buffer = StreamBuffer::new();
    tokio::spawn(download(innertube.clone(), song_id.to_string(), false, info, buffer.clone()));
    let meta = StreamMeta { provider, codec, media_id: song_id.to_string(), ..StreamMeta::default() };
    Playable { buffer, duration: None, loudness_db: None, replay_gain: None, meta }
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
) -> Result<(String, StreamInfo), StreamFailure> {
    let asked = tokio::time::timeout(STREAM_TIMEOUT, innertube.stream(&song.id, high_quality)).await;
    if let Some(diag) = innertube.take_last_web_config_diag() {
        crate::diag::log(&format!("[cipher] {diag}"));
    }
    let reason = match asked {
        Ok(Ok(info)) => {
            let client = info.client_name.unwrap_or("unknown");
            let ip = InnerTube::url_bound_ip_family(&info.url)
                .map(|f| match f {
                    natki_core::youtube::innertube::IpFamily::Auto => "Auto",
                    natki_core::youtube::innertube::IpFamily::V4 => "V4",
                    natki_core::youtube::innertube::IpFamily::V6 => "V6",
                })
                .unwrap_or_else(|| innertube.current_ip_family_label());
            let has_pot = info.url.contains("pot=");
            crate::diag::log(&format!(
                "[stream] ok {} via {client} (codec={}, ip={ip}, pot={has_pot})",
                song.id, info.codec
            ));
            return Ok((song.id.clone(), info));
        }
        Ok(Err(reason)) => {
            crate::diag::log(&format!(
                "{log_prefix} for {} (ip={}): {reason}",
                song.id,
                innertube.current_ip_family_label()
            ));
            // the refused answers' status and sub reason say far more than the one line the user sees
            if let Some(detail) = innertube.take_last_playability() {
                crate::diag::log(&format!("{log_prefix} detail for {}: {detail}", song.id));
            }
            reason
        }
        Err(_) => {
            crate::diag::log(&format!(
                "{log_prefix} for {} (ip={}): youtube didn't answer within {} seconds",
                song.id,
                innertube.current_ip_family_label(),
                STREAM_TIMEOUT.as_secs()
            ));
            return Err(StreamFailure::from_kind(StreamErrorKind::Network));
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

    let kind = match classify_stream_error_kind(&reason) {
        StreamErrorKind::BotCheck { cooldown_secs, .. } => StreamErrorKind::BotCheck {
            cooldown_secs,
            both_ip_blocked: innertube.both_ip_families_blocked(),
        },
        other => other,
    };
    Err(StreamFailure::from_kind(kind))
}

// asks youtube where the song lives and starts downloading it, answering as soon as the first bytes can
async fn start_stream(innertube: &Arc<InnerTube>, song: &SongItem, high_quality: bool) -> Result<Playable, StreamFailure> {
    // youtube's player answer sometimes never comes, and past this saying so beats a song that silently never starts
    let (effective_id, info) = resolve_youtube_stream(innertube, song, high_quality, "no link").await?;
    if info.codec != "AAC" && info.codec != "Opus" {
        return Err(StreamFailure::other("This song comes in a format the app can't play yet."));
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
        replay_gain: None,
        file_size: info.content_length,
        media_id: effective_id.clone(),
        device: None,
    };
    tokio::spawn(download(innertube.clone(), effective_id, high_quality, info, buffer.clone()));
    Ok(Playable { buffer, duration, loudness_db, replay_gain: None, meta })
}

pub(super) fn content_range_total(headers: &reqwest::header::HeaderMap) -> Option<u64> {
    headers
        .get("content-range")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.rsplit('/').next())
        .and_then(|t| t.trim().parse::<u64>().ok())
}

pub(super) fn is_refreshable_chunk_status(status: reqwest::StatusCode) -> bool {
    matches!(
        status,
        reqwest::StatusCode::FORBIDDEN
            | reqwest::StatusCode::NOT_FOUND
            | reqwest::StatusCode::GONE
    )
}

pub(super) enum ChunkFetch {
    Ready(reqwest::Response),
    AlreadyComplete,
    Failed(String),
}

pub(super) async fn fetch_stream_chunk(
    innertube: &InnerTube,
    info: &StreamInfo,
    at: u64,
    total: Option<u64>,
) -> ChunkFetch {
    // use the read-timeout-only client pinned to the URL's IP family so slow chunks aren't killed at 20s and concurrent prefetches can't break in-flight streams
    let http = innertube.stream_http_for_url(&info.url);
    let mut last_err = String::new();
    for attempt in 0..DOWNLOAD_TRIES {
        let mut request = http
            .get(&info.url)
            .header("Range", format!("bytes={}-{}", at, at + DOWNLOAD_CHUNK - 1));
        for (k, v) in &info.headers {
            request = request.header(k, v);
        }
        match request.send().await {
            Ok(resp) => {
                let status = resp.status();
                if status.is_success() {
                    return ChunkFetch::Ready(resp);
                }
                if status == reqwest::StatusCode::RANGE_NOT_SATISFIABLE && at > 0 {
                    let remote_total = content_range_total(resp.headers()).or(total);
                    if remote_total.is_some_and(|t| at >= t) {
                        return ChunkFetch::AlreadyComplete;
                    }
                }
                last_err = format!("HTTP {}", status.as_u16());
                if is_refreshable_chunk_status(status) {
                    return ChunkFetch::Failed(last_err);
                }
            }
            Err(e) => {
                last_err = e.to_string();
            }
        }
        if attempt + 1 < DOWNLOAD_TRIES {
            tokio::time::sleep(Duration::from_millis(300 * (attempt as u64 + 1))).await;
        }
    }
    ChunkFetch::Failed(if last_err.is_empty() { "unknown error".into() } else { last_err })
}

pub(super) async fn refresh_chunk_stream(
    innertube: &InnerTube,
    song_id: &str,
    alias_id: Option<&str>,
    high_quality: bool,
    info: &StreamInfo,
    at: u64,
    total: Option<u64>,
) -> Result<StreamInfo, String> {
    if info.expires_at_unix <= 0 {
        return Err("static stream has no refreshable source".into());
    }
    if let Some(alias) = alias_id.filter(|&a| a != song_id) {
        innertube.invalidate_stream(alias).await;
    }
    match tokio::time::timeout(
        STREAM_TIMEOUT,
        innertube.refresh_stream_after_drop(
            song_id,
            high_quality,
            info.client_name,
            at,
            total,
            &info.codec,
        ),
    )
    .await
    {
        Ok(res) => res,
        Err(_) => Err(format!("refresh timed out after {}s", STREAM_TIMEOUT.as_secs())),
    }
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
        let response = match fetch_stream_chunk(&innertube, &info, at, total).await {
            ChunkFetch::Ready(r) => r,
            ChunkFetch::AlreadyComplete => return buffer.finish(true),
            ChunkFetch::Failed(reason) => {
                // the link probably ran out or started returning 403 mid-song; demote its client and pick up at the same byte
                if refreshes < MAX_REFRESHES && info.expires_at_unix > 0 {
                    refreshes += 1;
                    let from_client = info.client_name.unwrap_or("unknown");
                    crate::diag::log(&format!(
                        "[stream] refreshing {song_id} at {at}/{total:?} ({from_client}, {reason}, attempt {refreshes}/{MAX_REFRESHES})"
                    ));
                    match refresh_chunk_stream(&innertube, &song_id, None, high_quality, &info, at, total).await {
                        Ok(fresh) => {
                            crate::diag::log(&format!(
                                "[stream] refreshed {song_id} -> {} (codec={}, at={at})",
                                fresh.client_name.unwrap_or("unknown"),
                                fresh.codec
                            ));
                            info = fresh;
                            stalls = 0;
                            continue;
                        }
                        Err(e) => {
                            crate::diag::log(&format!(
                                "[stream] refresh failed for {song_id} at {at}/{total:?}: {e}"
                            ));
                        }
                    }
                }
                crate::diag::log(&format!(
                    "[stream] dropped {song_id} at {at}/{total:?} (client={}, codec={}, reason={reason}, stalls={stalls}, refreshes={refreshes})",
                    info.client_name.unwrap_or("unknown"),
                    info.codec
                ));
                buffer.finish(false);
                return;
            }
        };
        let before = at;
        match take_answer(response, &buffer, &mut at, &mut total).await {
            Taken::Finished => return buffer.finish(true),
            Taken::Unwanted => return buffer.finish(false),
            Taken::SizeMismatch { expected, got } => {
                crate::diag::log(&format!(
                    "[stream] size mismatch for {song_id} at {at}: expected={expected} got={got} (client={})",
                    info.client_name.unwrap_or("unknown")
                ));
                return buffer.finish(false);
            }
            Taken::More { cut_err } => {
                // a connection that keeps dropping without moving forward tries a fresh client before giving up
                stalls = if at > before { 0 } else { stalls + 1 };
                if stalls >= DOWNLOAD_TRIES {
                    if refreshes < MAX_REFRESHES && info.expires_at_unix > 0 {
                        refreshes += 1;
                        let why = cut_err.as_deref().unwrap_or("no forward progress");
                        crate::diag::log(&format!(
                            "[stream] stalled {song_id} at {at}/{total:?} ({why}, client={}, refresh {refreshes}/{MAX_REFRESHES})",
                            info.client_name.unwrap_or("unknown")
                        ));
                        match refresh_chunk_stream(&innertube, &song_id, None, high_quality, &info, at, total).await {
                            Ok(fresh) => {
                                crate::diag::log(&format!(
                                    "[stream] refreshed after stall {song_id} -> {} (at={at})",
                                    fresh.client_name.unwrap_or("unknown")
                                ));
                                info = fresh;
                                stalls = 0;
                                continue;
                            }
                            Err(e) => {
                                crate::diag::log(&format!(
                                    "[stream] stall refresh failed for {song_id} at {at}/{total:?}: {e}"
                                ));
                            }
                        }
                    }
                    crate::diag::log(&format!(
                        "[stream] giving up on {song_id} at {at}/{total:?} (client={}, codec={}, stalls={stalls}, refreshes={refreshes}, err={})",
                        info.client_name.unwrap_or("unknown"),
                        info.codec,
                        cut_err.as_deref().unwrap_or("stalled")
                    ));
                    buffer.finish(false);
                    return;
                }
            }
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
    More { cut_err: Option<String> },
    Unwanted,
    SizeMismatch { expected: u64, got: u64 },
}

// pours one ranged answer into the buffer from where the download got to
async fn take_answer(mut response: reqwest::Response, buffer: &Arc<StreamBuffer>, at: &mut u64, total: &mut Option<u64>) -> Taken {
    // the content range header says the whole size, and a plain 200 means the server sent everything at once
    let from_range = content_range_total(response.headers());
    let size = from_range.or(if *at == 0 { response.content_length() } else { None });
    match (*total, size) {
        (None, Some(t)) => {
            *total = Some(t);
            buffer.set_total(t);
        }
        // a fresh link to a different file would splice two songs together, so it's better to stop
        (Some(known), Some(t)) if known != t => return Taken::SizeMismatch { expected: known, got: t },
        _ => {}
    }
    let mut cut_err = None;
    // a server that ignored the range sent the song from its start, so what's already here is skipped
    let mut skip = if response.status().as_u16() == 200 { *at as usize } else { 0 };
    loop {
        if unwanted(buffer) {
            return Taken::Unwanted;
        }
        match response.chunk().await {
            Ok(Some(bytes)) => {
                let fresh = &bytes[skip.min(bytes.len())..];
                skip -= skip.min(bytes.len());
                *at += fresh.len() as u64;
                buffer.push(fresh);
            }
            Ok(None) => break,
            Err(e) => {
                cut_err = Some(e.to_string());
                break;
            }
        }
    }
    if total.is_none_or(|t| *at >= t) && cut_err.is_none() {
        Taken::Finished
    } else {
        Taken::More { cut_err }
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
                Taken::Unwanted | Taken::SizeMismatch { .. } => return buffer.finish(false),
                Taken::More { .. } => {}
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

async fn start_remote_server_stream(
    remote_sources: &Arc<natki_core::sources::RemoteSources>,
    song: &SongItem,
    duration: Option<f64>,
) -> Result<Playable, String> {
    let stream = remote_sources.resolve_stream(song).await?;
    let client = remote_sources.stream_client(stream.allow_invalid_certs);
    let buffer = if stream.live { StreamBuffer::new_live() } else { StreamBuffer::new() };
    let mode_label = if stream.live {
        "Live stream"
    } else if stream.transcoded {
        "Transcoded"
    } else {
        "Direct play"
    };
    let meta = StreamMeta {
        provider: stream.provider_label,
        codec: stream.codec,
        mime: stream.mime,
        sample_rate: stream.sample_rate,
        bitrate: stream.bitrate_kbps,
        loudness_db: None,
        replay_gain: stream.replay_gain,
        file_size: stream.file_size,
        media_id: song.id.clone(),
        device: Some(mode_label.into()),
    };
    remote_sources.report_play(song, false);
    tokio::spawn(download_from_remote(client, stream.url, stream.headers, buffer.clone(), stream.live));
    Ok(Playable {
        buffer,
        duration: if stream.live { None } else { stream.duration_secs.or(duration) },
        loudness_db: None,
        replay_gain: stream.replay_gain,
        meta,
    })
}

// downloads audio from remote servers using auth headers; skips Range requests for live radio streams
async fn download_from_remote(
    client: reqwest::Client,
    url: String,
    headers: Vec<(String, String)>,
    buffer: Arc<StreamBuffer>,
    live: bool,
) {
    let mut at = 0u64;
    let mut total: Option<u64> = None;
    let mut misses = 0usize;
    loop {
        if unwanted(&buffer) {
            return buffer.finish(false);
        }
        let mut req = client.get(&url);
        for (k, v) in &headers {
            req = req.header(k.as_str(), v.as_str());
        }
        if !live && (at > 0 || total.is_some()) {
            req = req.header("Range", format!("bytes={at}-{}", at + LINK_CHUNK - 1));
        }
        let response = match req.send().await {
            Ok(r) if r.status().is_success() => Some(r),
            Ok(r) if matches!(r.status().as_u16(), 401 | 403 | 404 | 416) => {
                crate::diag::log(&format!("[remote] stream HTTP {}", r.status().as_u16()));
                return buffer.finish(r.status().as_u16() == 416 && at > 0);
            }
            Ok(r) => {
                crate::diag::log(&format!("[remote] transient HTTP {}", r.status().as_u16()));
                None
            }
            Err(e) => {
                crate::diag::log(&format!("[remote] stream error: {e}"));
                None
            }
        };
        let before = at;
        if let Some(response) = response {
            let status = response.status().as_u16();
            match take_answer(response, &buffer, &mut at, &mut total).await {
                Taken::Finished => return buffer.finish(true),
                Taken::Unwanted | Taken::SizeMismatch { .. } => return buffer.finish(false),
                Taken::More { cut_err } => {
                    if status == 200 && total.is_none() && cut_err.is_none() {
                        return buffer.finish(true);
                    }
                }
            }
        }
        misses = if at > before { 0 } else { misses + 1 };
        if misses > LINK_TRIES {
            return buffer.finish(false);
        }
        if misses > 0 {
            tokio::time::sleep(Duration::from_millis(450 * misses as u64)).await;
        }
    }
}

// a cover kept inside a song file on this computer, on a paired phone, or on a remote media server
async fn own_art(
    link: &LinkHub,
    local: &LocalMusic,
    remote_sources: &natki_core::sources::RemoteSources,
    url: &str,
) -> Option<Option<Vec<u8>>> {
    if url.starts_with(natki_core::sources::REMOTE_COVER_PREFIX) {
        return Some(remote_sources.fetch_cover(url).await);
    }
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

fn image_fallback_urls(url: &str) -> Vec<String> {
    let mut out = vec![url.to_string()];
    let (base, query) = url.split_once('?').unwrap_or((url, ""));
    if base.contains("i.ytimg.com/vi/") || base.contains("i.ytimg.com/vi_webp/") {
        let normalized = base.replace("i.ytimg.com/vi_webp/", "i.ytimg.com/vi/");
        if normalized.ends_with("/maxresdefault.jpg") || normalized.ends_with("/hq720.jpg") {
            if let Some(cut) = normalized.rfind('/') {
                let prefix = &normalized[..cut];
                for file in ["sddefault.jpg", "hqdefault.jpg", "mqdefault.jpg"] {
                    let cand = format!("{prefix}/{file}");
                    if !out.contains(&cand) {
                        out.push(cand);
                    }
                }
            }
        }
    } else if query.is_empty()
        && (base.contains("googleusercontent.com") || base.contains("ggpht.com"))
    {
        if let Some(cut) = base.rfind('=') {
            let suffix = &base[cut + 1..];
            if (suffix.starts_with('w') || suffix.starts_with('s')) && suffix != "w544-h544-l90-rj" {
                let cand = format!("{}=w544-h544-l90-rj", &base[..cut]);
                if !out.contains(&cand) {
                    out.push(cand);
                }
            }
        }
    }
    out
}

async fn fetch_image(
    innertube: &InnerTube,
    cache: &ImageBytesCacheHandle,
    url: String,
    width: u32,
    height: u32,
    blur: f32,
    fit: bool,
) -> Option<Pixels> {
    if let Some(path) = local_image_path(&url) {
        return tokio::task::spawn_blocking(move || {
            let bytes = std::fs::read(&path).ok()?;
            cover_pixels(&bytes, width, height, blur, false, fit)
        })
        .await
        .ok()?;
    }
    let is_ytimg = url.contains("i.ytimg.com/");
    let cached = cache.lock().ok().and_then(|c| c.get(&url));
    let bytes = match cached {
        Some(bytes) => bytes,
        None => {
            let mut found = None;
            for cand in image_fallback_urls(&url) {
                if let Some(hit) = cache.lock().ok().and_then(|c| c.get(&cand)) {
                    found = Some(hit);
                    break;
                }
                if let Some(bytes) = fetch_bytes(innertube, &cand).await {
                    if let Ok(mut c) = cache.lock() {
                        c.insert(url.clone(), bytes.clone());
                    }
                    found = Some(bytes);
                    break;
                }
            }
            match found {
                Some(b) => b,
                None => {
                    crate::diag::log(&format!("[cover] failed {url}"));
                    return None;
                }
            }
        }
    };
    tokio::task::spawn_blocking(move || cover_pixels(&bytes, width, height, blur, is_ytimg && !fit, fit)).await.ok()?
}

type ImageBytesCacheHandle = Arc<std::sync::Mutex<ImageBytesCache>>;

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

async fn try_fetch_image_bytes(client: &reqwest::Client, url: &str) -> (Option<Vec<u8>>, bool) {
    let sent = client
        .get(url)
        .header("User-Agent", natki_core::youtube::client::YouTubeClient::WEB_USER_AGENT)
        .header("Accept", "image/avif,image/webp,image/jpeg,image/*;q=0.8")
        .timeout(IMAGE_TIMEOUT)
        .send()
        .await;
    match sent {
        Ok(resp) => {
            let status = resp.status();
            if status.is_success() {
                match resp.bytes().await {
                    Ok(b) if !b.is_empty() => (Some(b.to_vec()), false),
                    _ => (None, true),
                }
            } else {
                let retryable = status.as_u16() == 429 || status.is_server_error();
                (None, retryable)
            }
        }
        Err(_) => (None, true),
    }
}

// retries once (preferring IPv4 on Auto dual-stack networks) so stalled IPv6 routes don't drop covers
async fn fetch_bytes(innertube: &InnerTube, url: &str) -> Option<Vec<u8>> {
    let primary = innertube.image_http();
    let (bytes, retryable) = try_fetch_image_bytes(&primary, url).await;
    if bytes.is_some() {
        return bytes;
    }
    if !retryable {
        return None;
    }
    if let Some(v4) = innertube.image_http_v4() {
        return try_fetch_image_bytes(&v4, url).await.0;
    }
    tokio::time::sleep(Duration::from_millis(150)).await;
    try_fetch_image_bytes(&primary, url).await.0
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

async fn resolve_external_song_search(
    innertube: &InnerTube,
    shared_matches: &natki_core::integrations::matcher::SharedMatchCache,
    track: &SpotifyTrack,
    hide_explicit: bool,
) -> Result<SearchOutcome, String> {
    let (top_song, mut alts) = match shared_matches.get(track) {
        Some(hit) => {
            let probe = spotify::UnmatchedTrack {
                source_id: track.source_id.clone(),
                title: track.title.clone(),
                artist: track.artist.clone(),
                album: track.album.clone(),
                duration_ms: track.duration_ms,
                reason: String::new(),
                target_playlist_id: None,
                cover_url: track.cover_url.clone(),
                isrc: track.isrc.clone(),
                matched_video_id: None,
                matched_summary: None,
                confidence: None,
            };
            let found_alts = natki_core::integrations::matcher::find_candidates(innertube, &probe).await;
            (Some(hit.song), found_alts)
        }
        None => match natki_core::integrations::matcher::match_track_detailed(innertube, track).await? {
            Some(o) => (Some(o.matched.song), o.alternatives),
            None => (None, Vec::new()),
        },
    };
    if let Some(ref best) = top_song {
        alts.retain(|s| s.id != best.id);
    }
    let top = top_song.map(YTItem::Song).filter(|item| !hide_explicit || !is_explicit_item(item));
    let alt_items = strip_explicit(alts.into_iter().map(YTItem::Song).collect(), hide_explicit);
    let sections = if alt_items.is_empty() {
        Vec::new()
    } else {
        vec![natki_core::youtube::models::FeedSection {
            title: "Matching versions".into(),
            label: None,
            thumbnail: None,
            more_browse_id: None,
            more_params: None,
            items: alt_items,
        }]
    };
    Ok(SearchOutcome { top, sections, ..SearchOutcome::default() })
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
            classify_stream_error_kind("VISIONOS: Network error: error sending request").user_message(),
            "Unable to reach YouTube. Check your connection and try again."
        );
        assert_eq!(
            classify_stream_error_kind("VISIONOS: LOGIN_REQUIRED").user_message(),
            "Sign in required on YouTube for this track. Skipped."
        );
        assert_eq!(
            classify_stream_error_kind("VISIONOS: only serves the start of the song"),
            StreamErrorKind::CdnForbidden { cooldown_secs: None }
        );
        assert_eq!(
            classify_stream_error_kind("VISIONOS: This video is not available | IOS: only serves the start of the song").user_message(),
            "This YouTube video is unavailable and no audio match was found."
        );
        assert_eq!(
            classify_stream_error_kind("YouTube is checking this isn't a bot. Wait 24s."),
            StreamErrorKind::BotCheck { cooldown_secs: Some(24), both_ip_blocked: false }
        );
        assert_eq!(
            classify_stream_error_kind("YouTube only served the start of this song recently. Wait 55s.").user_message(),
            "YouTube only returned the start of this song. Wait 55s and try again."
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

    #[test]
    fn content_range_total_parses_partial_and_416_headers() {
        let mut h = reqwest::header::HeaderMap::new();
        assert_eq!(content_range_total(&h), None);

        h.insert("content-range", "bytes 0-1048575/4194304".parse().unwrap());
        assert_eq!(content_range_total(&h), Some(4_194_304));

        h.insert("content-range", "bytes */3456789".parse().unwrap());
        assert_eq!(content_range_total(&h), Some(3_456_789));

        h.insert("content-range", "bytes 0-100/*".parse().unwrap());
        assert_eq!(content_range_total(&h), None);
    }

    #[test]
    fn refreshable_chunk_status_flags_403_404_410_only() {
        use reqwest::StatusCode;
        assert!(is_refreshable_chunk_status(StatusCode::FORBIDDEN));
        assert!(is_refreshable_chunk_status(StatusCode::NOT_FOUND));
        assert!(is_refreshable_chunk_status(StatusCode::GONE));
        assert!(!is_refreshable_chunk_status(StatusCode::INTERNAL_SERVER_ERROR));
        assert!(!is_refreshable_chunk_status(StatusCode::TOO_MANY_REQUESTS));
        assert!(!is_refreshable_chunk_status(StatusCode::RANGE_NOT_SATISFIABLE));
    }
}