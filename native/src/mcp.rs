//! Native backend MCP dispatcher, rate limiters, search cache, and track resolution.

use crate::backend::{Reply, Wake};
use natki_core::library::{AppSettings, Library};
use natki_core::mcp::tools::{
    decode_args, is_valid_collection_id, is_valid_video_id, McpItems, McpTrack,
};
use natki_core::mcp::{Limiter, McpHandler, McpServer, McpStatus};
use natki_core::youtube::innertube::InnerTube;
use natki_core::youtube::models::{SongItem, WatchEndpoint, YTItem};
use serde_json::Value;
use std::collections::{HashMap, VecDeque};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};
use tokio::sync::{oneshot, Mutex};

pub enum McpCommand {
    NowPlaying {
        reply: oneshot::Sender<Result<Value, String>>,
    },
    QueueList {
        offset: usize,
        limit: usize,
        reply: oneshot::Sender<Result<Value, String>>,
    },
    Playback {
        action: String,
        reply: oneshot::Sender<Result<Value, String>>,
    },
    PlaySong {
        song: SongItem,
        reply: oneshot::Sender<Result<Value, String>>,
    },
    PlayCollection {
        songs: Vec<SongItem>,
        shuffle: bool,
        reply: oneshot::Sender<Result<Value, String>>,
    },
    QueueAdd {
        songs: Vec<SongItem>,
        position: String,
        reply: oneshot::Sender<Result<Value, String>>,
    },
    QueueRemove {
        index: usize,
        reply: oneshot::Sender<Result<Value, String>>,
    },
    QueueMove {
        index: usize,
        to: usize,
        reply: oneshot::Sender<Result<Value, String>>,
    },
    QueueClear {
        reply: oneshot::Sender<Result<Value, String>>,
    },
    Seek {
        seconds: f64,
        reply: oneshot::Sender<Result<Value, String>>,
    },
    SetVolume {
        volume: f64,
        reply: oneshot::Sender<Result<Value, String>>,
    },
    SetShuffle {
        enabled: bool,
        reply: oneshot::Sender<Result<Value, String>>,
    },
    SetRepeat {
        mode: u8,
        reply: oneshot::Sender<Result<Value, String>>,
    },
    Like {
        video_id: Option<String>,
        song_hint: Option<SongItem>,
        rating: String,
        reply: oneshot::Sender<Result<Value, String>>,
    },
    StartRadio {
        song: Option<SongItem>,
        reply: oneshot::Sender<Result<Value, String>>,
    },
}

pub fn mcp_enabled(settings: &AppSettings) -> bool {
    settings
        .prefs
        .pointer("/integrations/mcp/enabled")
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

#[derive(Default)]
struct SearchCache {
    order: VecDeque<String>,
    songs: HashMap<String, SongItem>,
}

impl SearchCache {
    fn insert_songs(&mut self, items: impl IntoIterator<Item = SongItem>) {
        for song in items {
            if !self.songs.contains_key(&song.id) {
                self.order.push_back(song.id.clone());
            }
            self.songs.insert(song.id.clone(), song);
            while self.order.len() > 200 {
                if let Some(old) = self.order.pop_front() {
                    self.songs.remove(&old);
                }
            }
        }
    }

    fn get(&self, id: &str) -> Option<SongItem> {
        self.songs.get(id).cloned()
    }
}

#[derive(Default)]
struct Limiters {
    local: Limiter,
    search: Limiter,
    skip: Limiter,
    collection: Limiter,
    rating: Limiter,
    queue_add: Limiter,
}

impl Limiters {
    fn check(&mut self, name: &str, count: usize) -> Option<Duration> {
        let now = Instant::now();
        let wait = match name {
            "now_playing" | "queue_list" => Duration::ZERO,
            "search" => self.search.allow_after(now, 10, Duration::from_secs(6), 1),
            "play_collection" => self.collection.allow_after(now, 10, Duration::from_secs(3), 1),
            "next_or_previous" | "play_track" | "start_radio" => {
                self.skip.allow_after(now, 20, Duration::from_secs(2), 1)
            }
            "like" => self.rating.allow_after(now, 10, Duration::from_secs(1), 1),
            "queue_add" => self.queue_add.allow_after(now, 30, Duration::ZERO, count),
            _ => self.local.allow_after(now, 120, Duration::ZERO, 1),
        };
        (!wait.is_zero()).then_some(wait)
    }
}

fn wait_message(wait: Duration) -> String {
    let secs = wait.as_secs_f64().ceil().max(1.0) as u64;
    format!("rate limit reached; wait {secs} second(s) and retry once")
}

pub struct McpHost {
    innertube: Arc<InnerTube>,
    library: Arc<Library>,
    cmd_tx: mpsc::Sender<McpCommand>,
    outgoing: mpsc::Sender<Reply>,
    wake: Wake,
    cache: Arc<Mutex<SearchCache>>,
    limiters: Arc<Mutex<Limiters>>,
    server: Option<McpServer>,
}

impl McpHost {
    pub fn new(
        innertube: Arc<InnerTube>,
        library: Arc<Library>,
        cmd_tx: mpsc::Sender<McpCommand>,
        outgoing: mpsc::Sender<Reply>,
        wake: Wake,
    ) -> Self {
        Self {
            innertube,
            library,
            cmd_tx,
            outgoing,
            wake,
            cache: Arc::new(Mutex::new(SearchCache::default())),
            limiters: Arc::new(Mutex::new(Limiters::default())),
            server: None,
        }
    }

    pub async fn sync(&mut self, enabled: bool) {
        if !enabled {
            self.stop();
            return;
        }
        if let Some(srv) = &self.server {
            let st = srv.status();
            if st.listening && st.failure.is_empty() {
                let _ = self.outgoing.send(Reply::McpStatus(st));
                (self.wake)();
                return;
            }
        }
        self.stop();

        let innertube = self.innertube.clone();
        let library = self.library.clone();
        let cmd_tx = self.cmd_tx.clone();
        let wake = self.wake.clone();
        let cache = self.cache.clone();
        let limiters = self.limiters.clone();

        let handler: McpHandler = Arc::new(move |name, args| {
            let innertube = innertube.clone();
            let library = library.clone();
            let cmd_tx = cmd_tx.clone();
            let wake = wake.clone();
            let cache = cache.clone();
            let limiters = limiters.clone();
            Box::pin(async move {
                handle_mcp_call(McpServices { innertube: &innertube, library: &library, cmd_tx: &cmd_tx, wake: &wake, cache: &cache, limiters: &limiters }, &name, &args)
                .await
            })
        });

        let out_cb = self.outgoing.clone();
        let wake_cb = self.wake.clone();
        let on_change = Arc::new(move |status: McpStatus| {
            let _ = out_cb.send(Reply::McpStatus(status));
            wake_cb();
        });

        match McpServer::start(handler, on_change).await {
            Ok(srv) => {
                let _ = self.outgoing.send(Reply::McpStatus(srv.status()));
                (self.wake)();
                self.server = Some(srv);
            }
            Err(err) => {
                let _ = self.outgoing.send(Reply::McpStatus(McpStatus {
                    listening: false,
                    failure: err,
                    ..McpStatus::default()
                }));
                (self.wake)();
            }
        }
    }

    pub fn stop(&mut self) {
        if let Some(srv) = self.server.take() {
            srv.close();
            let _ = self.outgoing.send(Reply::McpStatus(McpStatus::default()));
            (self.wake)();
        }
    }
}

async fn send_ui(
    cmd_tx: &mpsc::Sender<McpCommand>,
    wake: &Wake,
    make: impl FnOnce(oneshot::Sender<Result<Value, String>>) -> McpCommand,
) -> Result<Value, String> {
    let (tx, rx) = oneshot::channel();
    cmd_tx
        .send(make(tx))
        .map_err(|_| "Natki is closing".to_string())?;
    wake();
    tokio::time::timeout(Duration::from_secs(10), rx)
        .await
        .map_err(|_| "Natki did not respond in time".to_string())?
        .map_err(|_| "Natki is closing".to_string())?
}

async fn check_limit(
    limiters: &Arc<Mutex<Limiters>>,
    bucket: &str,
    count: usize,
) -> Result<(), String> {
    let wait = {
        let mut guard = limiters.lock().await;
        guard.check(bucket, count)
    };
    if let Some(w) = wait {
        return Err(wait_message(w));
    }
    Ok(())
}

async fn resolve_song(
    innertube: &InnerTube,
    library: &Library,
    cache: &Arc<Mutex<SearchCache>>,
    video_id: &str,
) -> SongItem {
    if let Some(cached) = cache.lock().await.get(video_id) {
        return cached;
    }
    let snap = library.snapshot().await;
    if let Some(found) = snap
        .recent_songs
        .iter()
        .chain(snap.liked_songs.iter())
        .find(|s| s.id == video_id)
        .cloned()
    {
        return found;
    }
    if let Ok(next) = innertube.next(WatchEndpoint::radio(video_id), None).await {
        cache.lock().await.insert_songs(next.items.iter().cloned());
        if let Some(found) = next.items.into_iter().find(|s| s.id == video_id) {
            return found;
        }
    }
    SongItem {
        id: video_id.to_string(),
        title: video_id.to_string(),
        artists: Vec::new(),
        album: None,
        duration: None,
        thumbnail: format!("https://i.ytimg.com/vi/{video_id}/hqdefault.jpg"),
        explicit: false,
        music_video_type: None,
        source: None,
    }
}

async fn resolve_collection(
    innertube: &InnerTube,
    collection_id: &str,
) -> Result<Vec<SongItem>, String> {
    if collection_id.starts_with("MPR") || collection_id.starts_with("OL") {
        let page = innertube.album(collection_id).await?;
        if page.songs.is_empty() {
            return Err("that album has no playable tracks".into());
        }
        return Ok(page.songs);
    }
    if collection_id.starts_with("UC") {
        let page = innertube.artist(collection_id).await?;
        let songs = crate::pages::artist::artist_songs(&page);
        if songs.is_empty() {
            return Err("that artist has no playable tracks".into());
        }
        return Ok(songs);
    }
    let page = innertube.playlist(collection_id).await?;
    if page.songs.is_empty() {
        return Err("that playlist has no playable tracks".into());
    }
    Ok(page.songs)
}

fn format_duration(secs: Option<i64>) -> String {
    let Some(s) = secs.filter(|&v| v > 0) else {
        return String::new();
    };
    let h = s / 3600;
    let m = (s % 3600) / 60;
    let sec = s % 60;
    if h > 0 {
        format!("{h}:{m:02}:{sec:02}")
    } else {
        format!("{m}:{sec:02}")
    }
}

fn clip(text: &str) -> String {
    text.chars().take(200).collect()
}

pub fn song_to_mcp_track(song: &SongItem, liked: bool) -> McpTrack {
    McpTrack {
        video_id: clip(&song.id),
        collection_id: String::new(),
        subtitle: clip(&song.artist_names()),
        title: clip(&song.title),
        artists: clip(&song.artist_names()),
        album: clip(song.album.as_ref().map(|a| a.name.as_str()).unwrap_or("")),
        duration: format_duration(song.duration),
        kind: if song.is_video() { "video" } else { "song" }.into(),
        rating: if liked { "like" } else { "none" }.into(),
    }
}

fn yt_item_to_mcp_track(item: &YTItem, liked_ids: &[String]) -> McpTrack {
    match item {
        YTItem::Song(s) => song_to_mcp_track(s, liked_ids.iter().any(|id| id == &s.id)),
        YTItem::Album(a) => {
            let artists = a
                .artists
                .iter()
                .map(|ar| ar.name.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            McpTrack {
                video_id: String::new(),
                collection_id: clip(&a.browse_id),
                subtitle: clip(&artists),
                title: clip(&a.title),
                artists: clip(&artists),
                album: clip(&a.title),
                duration: a.year.map(|y| y.to_string()).unwrap_or_default(),
                kind: "album".into(),
                rating: "unknown".into(),
            }
        }
        YTItem::Playlist(p) => McpTrack {
            video_id: String::new(),
            collection_id: clip(&p.id),
            subtitle: clip(p.author.as_deref().or(p.song_count_text.as_deref()).unwrap_or("")),
            title: clip(&p.title),
            artists: clip(p.author.as_deref().unwrap_or("")),
            album: String::new(),
            duration: String::new(),
            kind: "playlist".into(),
            rating: "unknown".into(),
        },
        YTItem::Artist(a) => McpTrack {
            video_id: String::new(),
            collection_id: clip(&a.id),
            subtitle: clip(a.subtitle.as_deref().unwrap_or("")),
            title: clip(&a.title),
            artists: clip(&a.title),
            album: String::new(),
            duration: String::new(),
            kind: "artist".into(),
            rating: "unknown".into(),
        },
    }
}

fn opt_str(v: &Value, key: &str) -> Result<Option<String>, String> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(format!("invalid argument: {key}")),
    }
}

fn req_str(v: &Value, key: &str) -> Result<String, String> {
    opt_str(v, key)?.ok_or_else(|| format!("missing argument: {key}"))
}

fn opt_bool(v: &Value, key: &str) -> Result<Option<bool>, String> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(_) => Err(format!("invalid argument: {key}")),
    }
}

fn req_usize(v: &Value, key: &str) -> Result<usize, String> {
    match v.get(key) {
        Some(Value::Number(n)) => n
            .as_u64()
            .and_then(|x| usize::try_from(x).ok())
            .ok_or_else(|| format!("invalid argument: {key}")),
        None | Some(Value::Null) => Err(format!("missing argument: {key}")),
        Some(_) => Err(format!("invalid argument: {key}")),
    }
}

fn opt_usize(v: &Value, key: &str) -> Result<Option<usize>, String> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => n
            .as_u64()
            .and_then(|x| usize::try_from(x).ok())
            .map(Some)
            .ok_or_else(|| format!("invalid argument: {key}")),
        Some(_) => Err(format!("invalid argument: {key}")),
    }
}

fn req_f64(v: &Value, key: &str) -> Result<f64, String> {
    match v.get(key) {
        Some(Value::Number(n)) => n
            .as_f64()
            .filter(|x| x.is_finite())
            .ok_or_else(|| format!("invalid argument: {key}")),
        None | Some(Value::Null) => Err(format!("missing argument: {key}")),
        Some(_) => Err(format!("invalid argument: {key}")),
    }
}

// what a tool call can reach
struct McpServices<'s> {
    innertube: &'s InnerTube,
    library: &'s Library,
    cmd_tx: &'s mpsc::Sender<McpCommand>,
    wake: &'s Wake,
    cache: &'s Arc<Mutex<SearchCache>>,
    limiters: &'s Arc<Mutex<Limiters>>,
}

async fn handle_mcp_call(services: McpServices<'_>, name: &str, args: &Value) -> Result<Value, String> {
    let McpServices { innertube, library, cmd_tx, wake, cache, limiters } = services;
    let obj: Value = decode_args(name, args)?;
    match name {
        "now_playing" => send_ui(cmd_tx, wake, |reply| McpCommand::NowPlaying { reply }).await,
        "queue_list" => {
            let offset = opt_usize(&obj, "offset")?.unwrap_or(0);
            let limit = opt_usize(&obj, "limit")?.unwrap_or(20);
            if !(1..=50).contains(&limit) {
                return Err("use an offset of at least 0 and a limit from 1 to 50".into());
            }
            send_ui(cmd_tx, wake, |reply| McpCommand::QueueList {
                offset,
                limit,
                reply,
            })
            .await
        }
        "search" => {
            let query_owned = req_str(&obj, "query")?;
            let query = query_owned.trim();
            if query.is_empty() || query.chars().count() > 200 {
                return Err("search query must be 1 to 200 characters".into());
            }
            let kind = opt_str(&obj, "kind")?.unwrap_or_else(|| "songs".into());
            if !matches!(
                kind.as_str(),
                "songs" | "videos" | "albums" | "playlists" | "artists" | "all"
            ) {
                return Err("invalid search kind".into());
            }
            check_limit(limiters, "search", 1).await?;

            let result = innertube.search(query, &kind).await?;
            let items_raw: Vec<YTItem> = result.items.into_iter().take(10).collect();
            let songs: Vec<SongItem> = items_raw
                .iter()
                .filter_map(|item| item.song().cloned())
                .collect();
            cache.lock().await.insert_songs(songs);
            let liked_ids = library.snapshot().await.liked_ids;
            let items: Vec<McpTrack> = items_raw
                .iter()
                .map(|i| yt_item_to_mcp_track(i, &liked_ids))
                .collect();
            serde_json::to_value(McpItems { items }).map_err(|e| e.to_string())
        }
        "playback" => {
            let action = req_str(&obj, "action")?;
            let bucket = match action.as_str() {
                "play" | "pause" | "toggle" => "local",
                "next" | "previous" => "next_or_previous",
                _ => return Err("action must be play, pause, toggle, next, or previous".into()),
            };
            check_limit(limiters, bucket, 1).await?;
            send_ui(cmd_tx, wake, |reply| McpCommand::Playback { action, reply }).await
        }
        "play_now" => {
            let video_id = opt_str(&obj, "video_id")?;
            let collection_id = opt_str(&obj, "collection_id")?;
            let shuffle = opt_bool(&obj, "shuffle")?;
            match (video_id, collection_id, shuffle) {
                (Some(vid), None, None) => {
                    if !is_valid_video_id(&vid) {
                        return Err("invalid video_id".into());
                    }
                    check_limit(limiters, "play_track", 1).await?;
                    let song = resolve_song(innertube, library, cache, &vid).await;
                    send_ui(cmd_tx, wake, |reply| McpCommand::PlaySong { song, reply }).await
                }
                (None, Some(cid), shuf) => {
                    if !is_valid_collection_id(&cid) {
                        return Err("invalid collection_id".into());
                    }
                    check_limit(limiters, "play_collection", 1).await?;
                    let songs = resolve_collection(innertube, &cid).await?;
                    cache.lock().await.insert_songs(songs.iter().cloned());
                    send_ui(cmd_tx, wake, |reply| McpCommand::PlayCollection {
                        songs,
                        shuffle: shuf.unwrap_or(false),
                        reply,
                    })
                    .await
                }
                _ => Err("pass either video_id, or collection_id with optional shuffle".into()),
            }
        }
        "queue_add" => {
            let Some(arr) = obj.get("video_ids").and_then(Value::as_array) else {
                return Err("invalid argument: video_ids".into());
            };
            let video_ids: Vec<String> = arr
                .iter()
                .map(|v| {
                    v.as_str()
                        .map(str::to_string)
                        .ok_or_else(|| "invalid argument: video_ids".to_string())
                })
                .collect::<Result<Vec<_>, _>>()?;
            let position = req_str(&obj, "position")?;
            if video_ids.is_empty() || video_ids.len() > 10 {
                return Err("pass 1 to 10 video IDs".into());
            }
            if !matches!(position.as_str(), "next" | "end") {
                return Err("position must be next or end".into());
            }
            for vid in &video_ids {
                if !is_valid_video_id(vid) {
                    return Err(format!("invalid video_id: {vid}"));
                }
            }
            check_limit(limiters, "queue_add", video_ids.len()).await?;
            let mut songs = Vec::with_capacity(video_ids.len());
            for vid in &video_ids {
                songs.push(resolve_song(innertube, library, cache, vid).await);
            }
            send_ui(cmd_tx, wake, |reply| McpCommand::QueueAdd {
                songs,
                position,
                reply,
            })
            .await
        }
        "queue_remove" => {
            let index = req_usize(&obj, "index")?;
            check_limit(limiters, "local", 1).await?;
            send_ui(cmd_tx, wake, |reply| McpCommand::QueueRemove { index, reply }).await
        }
        "queue_move" => {
            let index = req_usize(&obj, "index")?;
            let to = req_usize(&obj, "to")?;
            check_limit(limiters, "local", 1).await?;
            send_ui(cmd_tx, wake, |reply| McpCommand::QueueMove {
                index,
                to,
                reply,
            })
            .await
        }
        "queue_clear" => {
            let confirm = opt_bool(&obj, "confirm")?.unwrap_or(false);
            if !confirm {
                return Err(natki_core::mcp::CONFIRM_CLEAR.into());
            }
            check_limit(limiters, "local", 1).await?;
            send_ui(cmd_tx, wake, |reply| McpCommand::QueueClear { reply }).await
        }
        "seek" => {
            let seconds = req_f64(&obj, "seconds")?;
            if !(0.0..=86400.0).contains(&seconds) {
                return Err("seconds must be between 0 and 86400".into());
            }
            check_limit(limiters, "local", 1).await?;
            send_ui(cmd_tx, wake, |reply| McpCommand::Seek { seconds, reply }).await
        }
        "set_volume" => {
            let volume = req_f64(&obj, "volume")?;
            if !(0.0..=100.0).contains(&volume) {
                return Err("volume must be between 0 and 100".into());
            }
            check_limit(limiters, "local", 1).await?;
            send_ui(cmd_tx, wake, |reply| McpCommand::SetVolume { volume, reply }).await
        }
        "set_shuffle" => {
            let enabled = opt_bool(&obj, "enabled")?
                .ok_or_else(|| "missing argument: enabled".to_string())?;
            check_limit(limiters, "local", 1).await?;
            send_ui(cmd_tx, wake, |reply| McpCommand::SetShuffle { enabled, reply }).await
        }
        "set_repeat" => {
            let mode_u = req_usize(&obj, "mode")?;
            if mode_u > 2 {
                return Err("repeat mode must be 0, 1, or 2".into());
            }
            check_limit(limiters, "local", 1).await?;
            send_ui(cmd_tx, wake, |reply| McpCommand::SetRepeat {
                mode: mode_u as u8,
                reply,
            })
            .await
        }
        "like" => {
            let video_id = opt_str(&obj, "video_id")?;
            let rating = req_str(&obj, "rating")?;
            if !matches!(rating.as_str(), "like" | "dislike" | "none") {
                return Err("rating must be like, dislike, or none".into());
            }
            if let Some(vid) = &video_id {
                if !is_valid_video_id(vid) {
                    return Err("invalid video_id".into());
                }
            }
            check_limit(limiters, "like", 1).await?;
            let hint = match &video_id {
                Some(vid) => Some(resolve_song(innertube, library, cache, vid).await),
                None => None,
            };
            send_ui(cmd_tx, wake, |reply| McpCommand::Like {
                video_id,
                song_hint: hint,
                rating,
                reply,
            })
            .await
        }
        "start_radio" => {
            let video_id = opt_str(&obj, "video_id")?;
            if let Some(vid) = &video_id {
                if !is_valid_video_id(vid) {
                    return Err("invalid video_id".into());
                }
            }
            check_limit(limiters, "start_radio", 1).await?;
            let song = match &video_id {
                Some(vid) => Some(resolve_song(innertube, library, cache, vid).await),
                None => None,
            };
            send_ui(cmd_tx, wake, |reply| McpCommand::StartRadio { song, reply }).await
        }
        _ => Err("unknown tool; use tools/list".into()),
    }
}

pub fn run_cli_bridge() -> Result<(), String> {
    natki_core::mcp::serve_stdio_sync(env!("CARGO_PKG_VERSION"), None)
}
