// what the ui asks the backend for and what comes back

use super::*;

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
    ArtistEditorial { id: String, apple: Option<natki_core::moving_covers::ArtistEditorial> },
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
    pub apple: Option<natki_core::moving_covers::ArtistEditorial>,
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
    // everywhere takes it from the paired phones too
    Delete { id: String, everywhere: bool },
    // a deleted one back from among those that are still kept
    Restore(String),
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
pub enum LibraryReply {
    Snapshot(LibrarySnapshot),
    CoverError(String),
}

// Natki Link and remote playback events coming back from the background hub
pub enum LinkReply {
    State(LinkStateView),
    Command(Value),
    Toast(String),
    PairResult(Result<DeviceView, String>),
    PairingResult(Result<PairingView, String>),
    SyncResult(Result<String, String>),
    RemoteError(String),
    // a device finished pairing with this computer, whichever side started it
    Paired { name: String },
}

pub(super) enum Request {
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
    // a paired phone brought sign-ins: {device, services}
    AccountsArrived(Value),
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
    // picked is a video chosen for this song by hand, otherwise the song's own is looked for
    VideoStream { song: SongItem, picked: Option<String>, high_quality: bool },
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
