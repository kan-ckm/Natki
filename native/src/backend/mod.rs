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
use natki_core::youtube::session::{classify_stream_error_kind, describe_reqwest_error, ProxyConfig, ProxyScheme, StreamErrorKind, YouTubeNetworkConfig};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::Semaphore;
use tokio::task::AbortHandle;

mod backup_io;
mod boot;
mod client;
mod collection;
mod ctx;
mod handlers;
mod images;
mod lyrics_pick;
mod messages;
mod network;
mod offline_dl;
mod search;
mod smart_dl;
mod stream;
mod sync;
#[cfg(test)]
mod tests;

pub use backup_io::format_bytes;
use backup_io::{pick_backup_import, read_backup_preview, run_backup_export, run_backup_import};
use collection::*;
use ctx::*;
use images::*;
use lyrics_pick::*;
pub use messages::*;
use network::*;
use offline_dl::*;
use search::*;
use smart_dl::*;
use stream::*;
use sync::*;

// id for the local liked songs collection when opened from home or the library tab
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

fn jittered_duration(base_ms: u64, jitter_ms: u64) -> Duration {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as u64)
        .unwrap_or(0);
    Duration::from_millis(base_ms + (nanos % jitter_ms.max(1)))
}

pub struct Backend {
    requests: tokio::sync::mpsc::UnboundedSender<Request>,
    discord: Discord,
    replies: mpsc::Receiver<Reply>,
    library_replies: mpsc::Receiver<LibraryReply>,
    link_replies: mpsc::Receiver<LinkReply>,
    mcp_commands: mpsc::Receiver<crate::mcp::McpCommand>,
}
