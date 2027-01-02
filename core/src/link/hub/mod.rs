// the desktop's side of the link: who is paired, what it answers them, and keeping two computers in step

mod firewall;
mod cloud_sync;
mod copies;
mod pairing;
mod remote;
mod serve;
mod syncing;
#[cfg(test)]
mod phone_tests;
#[cfg(test)]
mod tests;

use cloud_sync::*;

use crate::integrations::shared::Accounts;
use crate::library::{AppSettings, IncomingChanges, Library, LocalPlaylist, PhoneSynced, RemoteLibrary};
use crate::local::LocalMusic;
use crate::secrets::SealedFile;
use crate::youtube::models::{AlbumRef, ArtistRef, SongItem};
use super::http::{Request, Response};
use super::caller::Trouble;
use super::{auth, base_url, caller, cloud, follow, http, mdns, snapshot, sync, LINK_PORT, PAIR_PORT, PROTOCOL};
use super::mdns::{Mdns, Peer, PAIR_SERVICE, PHONE_SERVICE};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicI64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::sync::{Mutex, RwLock};

pub const KIND: &str = "desktop";
// android puts a closed app to sleep, so a phone does the calling and is never called
const PHONE: &str = "phone";
const MAX_DEVICES: usize = 10;
// what is sealed in Link.json and in Cloud.json
const LINK_SECRETS: [&str; 1] = ["key"];
const CLOUD_SECRETS: [&str; 3] = ["password", "accessToken", "refreshToken"];
// a device that hasn't said hello for this long is closed or gone
const LIVE_FOR_MS: i64 = 70_000;
const HEARTBEAT: Duration = Duration::from_secs(20);
// a phone on screen says hello every 20 seconds, so three minutes of silence while it answers ours means it can't get through
const UNREACHABLE_AFTER_MS: i64 = 180_000;
// a library is pulled again when the phone says it changed, but not more often than this
const MIN_SYNC_GAP_MS: i64 = 90_000;
// and at least this often while both are around
const AUTO_SYNC_GAP_MS: i64 = 15 * 60_000;
const CONTROLLER_QUIET_MS: i64 = 12_000;
// a device too old to say why it refused a call is only taken as unlinked after this many refusals over this long
const OLD_STRIKES: u32 = 3;
const OLD_STRIKE_SPAN_MS: i64 = 10 * 60_000;
// a phone is asked for its backup cloud this often while it's around, so a sign-in or a new timer there reaches this computer
const CLOUD_ASK_GAP_MS: i64 = 10 * 60_000;
// how many of its own uploads this computer keeps in the cloud, enough for a phone that's been away a while to catch up in order
const CLOUD_KEEP: usize = 30;

// a copy from a phone comes over this much at a time, and a piece that won't come is tried this many times while the phone is looked for again
const COPY_PIECE: u64 = 8 << 20;
const COPY_TRIES: usize = 6;

// what to do after a device turned a hello away
enum Turned {
    Retry,
    Unlinked,
    Elsewhere,
}

// a file name ending for what the phone said the song is, m4a when it didn't say
fn extension_for(mime: &str) -> &'static str {
    match mime.split(';').next().unwrap_or_default().trim() {
        "audio/mpeg" | "audio/mp3" => "mp3",
        "audio/flac" | "audio/x-flac" => "flac",
        "audio/ogg" => "ogg",
        "audio/opus" => "opus",
        "audio/webm" => "webm",
        "audio/wav" | "audio/x-wav" => "wav",
        _ => "m4a",
    }
}

// one ranged answer written onto the end of a copy, a server that ignored the range sent the file from its start so what's already here is skipped
async fn write_piece(mut answer: reqwest::Response, file: &mut tokio::fs::File, at: &mut u64, total: &mut Option<u64>) -> Result<(), String> {
    let from_range = answer.headers().get("content-range").and_then(|v| v.to_str().ok()).and_then(|v| v.rsplit('/').next()).and_then(|t| t.parse::<u64>().ok());
    if total.is_none() {
        *total = from_range.or(answer.content_length());
    }
    let mut skip = if answer.status().as_u16() == 200 { *at } else { 0 };
    while let Ok(Some(bytes)) = answer.chunk().await {
        let drop_n = skip.min(bytes.len() as u64) as usize;
        skip -= drop_n as u64;
        let fresh = &bytes[drop_n..];
        file.write_all(fresh).await.map_err(|_| "Couldn't save the song. Check there's space on this computer.")?;
        *at += fresh.len() as u64;
    }
    Ok(())
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn yes() -> bool {
    true
}

// a device this computer is paired with, and the key is what both sides show on every call
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairedDevice {
    pub id: String,
    pub name: String,
    // empty when the keyring that seals it stayed shut
    #[serde(default)]
    pub key: String,
    pub kind: String,
    pub paired_at: i64,
    pub last_seen_at: i64,
    #[serde(default)]
    pub last_sync_at: i64,
    #[serde(default)]
    pub host: Option<String>,
    #[serde(default)]
    pub port: u16,
    // it may play, skip and change settings here, and this computer may do the same there
    #[serde(default = "yes")]
    pub remote_control: bool,
    // steering starts by itself as soon as the device turns up
    #[serde(default)]
    pub auto_control: bool,
    // it may stream this computer's song files
    #[serde(default = "yes")]
    pub stream_local: bool,
    // the two libraries are kept in step
    #[serde(default = "yes")]
    pub mirror_library: bool,
    // sign-ins to other services go both ways. only once someone here has said so, since whoever has them has the accounts
    #[serde(default)]
    pub share_accounts: bool,
    // the last of this computer's changes it has heard
    #[serde(default)]
    pub pushed_seq: u64,
    // the newest of its plays already counted here
    #[serde(default)]
    pub events_mark: i64,
}

// the same device as the window sees it, without its key
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceView {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub paired_at: i64,
    pub last_seen_at: i64,
    pub last_sync_at: i64,
    pub host: Option<String>,
    pub live: bool,
    pub remote_control: bool,
    pub auto_control: bool,
    pub stream_local: bool,
    pub mirror_library: bool,
    pub share_accounts: bool,
    pub file_count: usize,
    pub sync: Option<SyncStatus>,
    // what the device said about itself on its last hello, whether it lets this computer pull or stream
    pub they_mirror: Option<bool>,
    pub they_stream: Option<bool>,
}

impl DeviceView {
    // a phone calls this computer and can't be called, so nothing here that starts with a call is any use for it
    pub fn only_calls(&self) -> bool {
        self.kind == PHONE
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteFile {
    pub song: SongItem,
    pub bytes: u64,
    pub mime: String,
    pub local: bool,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LinkStore {
    #[serde(default)]
    device_id: String,
    #[serde(default)]
    devices: Vec<PairedDevice>,
    // what each paired device can stream here, from its last sync
    #[serde(default)]
    files: HashMap<String, Vec<RemoteFile>>,
}

#[derive(Clone, Debug)]
pub struct LiveDevice {
    pub id: String,
    pub host: String,
    pub port: u16,
    pub key: String,
    pub seen_at: i64,
    pub mirror: Option<bool>,
    pub stream: Option<bool>,
    pub rev: Option<i64>,
    pub lib: Option<String>,
    pub user: Option<String>,
    pub avatar: Option<String>,
}

impl LiveDevice {
    fn base(&self) -> String {
        base_url(&self.host, self.port)
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncStatus {
    pub phase: String,
    pub at: i64,
    pub message: Option<String>,
}

impl SyncStatus {
    // the key of a paired device is sealed, and the keyring didn't give up what opens it
    fn locked() -> Self {
        Self { phase: "failed".into(), at: now_ms(), message: Some("Unlock the system keyring, then restart Natki".into()) }
    }

    // the time on this computer's clock, hours and minutes
    pub fn clock(&self) -> String {
        chrono::DateTime::from_timestamp_millis(self.at).unwrap_or_default().with_timezone(&chrono::Local).format("%H:%M").to_string()
    }
}

// what the window's player is doing as it last said, and the position runs on from read_at while it plays
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerMirror {
    pub song: Option<SongItem>,
    pub playing: bool,
    pub position: f64,
    pub duration: f64,
    pub index: usize,
    #[serde(default)]
    pub up_next: Vec<SongItem>,
    #[serde(default)]
    pub liked: bool,
    #[serde(default)]
    pub shuffle: bool,
    // 0 is off, 1 repeats the current song, 2 repeats the whole queue (matching RemoteView.repeat)
    #[serde(default)]
    pub repeat: u8,
    // this computer's own volume, 0 to 1, so a steering phone's slider starts where it really is
    #[serde(default = "full_volume")]
    pub volume: f32,
    // the stream info cards for the song playing here, ready to show on a steering phone as they are
    #[serde(default)]
    pub stream: Option<Value>,
}

fn full_volume() -> f32 {
    1.0
}

// the backup cloud a phone handed over and how far this computer has got with it, kept in Cloud.json
#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CloudState {
    #[serde(default)]
    account: Option<cloud::CloudAccount>,
    // the last of this computer's changes already uploaded, and a sum of its playlists then
    #[serde(default)]
    head: u64,
    #[serde(default)]
    lists: String,
    #[serde(default)]
    upload_checked_at: i64,
    #[serde(default)]
    fetch_checked_at: i64,
    // the newest of each phone's backups already taken in
    #[serde(default)]
    taken: HashMap<String, String>,
    #[serde(skip)]
    asked_at: HashMap<String, i64>,
}

// the device this computer steers, and what it last said it plays
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteView {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub reachable: bool,
    pub song: Option<SongItem>,
    pub playing: bool,
    pub position: f64,
    pub duration: f64,
    pub liked: bool,
    pub up_next: Vec<(i64, SongItem)>,
    pub read_at: i64,
    pub shuffle: bool,
    // the phone's three modes, 0 is off, 1 the one song and 2 the whole queue
    pub repeat: i64,
    // the phone's media volume, 0 to 1, none from a phone too old to say
    pub volume: Option<f32>,
    // the stream info cards the phone worked out for its song, shown here as they came
    pub stream: Option<Value>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PairingView {
    pub code: String,
    pub name: String,
    pub address: Option<String>,
    pub port: u16,
    // the same as text for a qr code, for a phone to scan
    pub invite: Option<String>,
    // what opens this computer's firewall to the phone, when one is on
    pub firewall: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkStateView {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub port: u16,
    pub address: Option<String>,
    pub gateway: Option<String>,
    pub devices: Vec<DeviceView>,
    pub nearby: Vec<Peer>,
    pub pairing: Option<PairingView>,
    pub remote: Option<RemoteView>,
    pub controller: Option<String>,
    pub shared_files: usize,
    // the cloud this computer keeps in step through while a phone is away, and which phone set it up
    pub cloud: Option<String>,
}

struct Pairing {
    code: super::door::Code,
    port: u16,
    _server: http::Server,
    firewall: Option<String>,
}

// whoever hears the link's events, the link only knows their names and payloads
type EventSink = Box<dyn Fn(&str, Value) + Send + Sync>;

pub struct LinkHub {
    me: String,
    library: Arc<Library>,
    local: Arc<LocalMusic>,
    file: SealedFile,
    store: RwLock<LinkStore>,
    live: RwLock<HashMap<String, LiveDevice>>,
    server: Mutex<Option<http::Server>>,
    pairing: Mutex<Option<Pairing>>,
    mdns: Mdns,
    mirror: RwLock<(PlayerMirror, i64)>,
    window_open: AtomicBool,
    remote: RwLock<Option<RemoteView>>,
    watchers: AtomicI32,
    sync_status: RwLock<HashMap<String, SyncStatus>>,
    syncing: Mutex<HashSet<String>>,
    // devices that came back since the last heartbeat, synced at the next one
    returned: Mutex<HashSet<String>>,
    revision: AtomicI64,
    // when each paired device last called this computer, and whether "they can't reach us" was raised this run
    inbound: std::sync::Mutex<HashMap<String, i64>>,
    started_at: i64,
    unreachable_said: AtomicBool,
    controller: RwLock<Option<(String, i64)>>,
    // the steered device and the settings of this computer it last took, so only changes go after the first time
    followed: Mutex<Option<(String, serde_json::Map<String, Value>)>>,
    cloud: Mutex<CloudState>,
    cloud_file: SealedFile,
    // what the window says about the cloud, kept apart so drawing never waits on a slow upload
    cloud_label: std::sync::RwLock<Option<String>>,
    verifier: std::sync::Mutex<auth::Verifier>,
    // how far each device's clock runs ahead of this one's, learned when it turned a call away for the time
    skews: std::sync::Mutex<HashMap<String, i64>>,
    // turned away by a device too old to say why, how many times in a row and since when
    strikes: std::sync::Mutex<HashMap<String, (u32, i64)>>,
    // the device's library sum at its last good sync, to tell whether there's anything new to pull
    synced_lib: RwLock<HashMap<String, String>>,
    // last playlists fingerprint pushed to each paired device so cover/name edits sync promptly over LAN
    pushed_lists: RwLock<HashMap<String, String>>,
    // the device's monotonic revision at its last good sync (phone sends rev even when not mirror-pulling as a TV)
    synced_rev: RwLock<HashMap<String, i64>>,
    // the avatar stamp last downloaded per paired device
    synced_avatars: RwLock<HashMap<String, String>>,
    // a Natki peer found directly on the Wi-Fi/hotspot default gateway when mDNS is unavailable
    gateway_peer: RwLock<Option<Peer>>,
    // single shared http client for LAN calls, cloud sync, and long song transfers (uses read_timeout + per-request timeouts)
    client: reqwest::Client,
    // where events go, the native app's ui, set once when the link starts
    events: OnceLock<EventSink>,
    accounts: OnceLock<Accounts>,
    // devices whose wish to share sign-ins was said out loud, once each run
    accounts_asked: std::sync::Mutex<HashSet<String>>,
    // the app's own version, which the phone shows next to this computer's name
    app_version: OnceLock<&'static str>,
    name_cache: std::sync::RwLock<String>,
}

const VIRTUAL_IFACE_PREFIXES: &[&str] = &[
    "utun", "tun", "tap", "ppp", "wg", "docker", "veth", "br-", "vmnet", "vboxnet", "bridge", "awdl", "llw", "anpi", "zt", "tailscale",
    "virbr", "podman", "cni-", "flannel", "waydroid",
];

// real LAN IPv4 addresses on non-virtual interfaces, excluding Tailscale CGNAT when a private LAN IP exists
pub fn lan_ipv4_addrs() -> Vec<std::net::Ipv4Addr> {
    let Ok(ifaces) = if_addrs::get_if_addrs() else { return Vec::new() };
    let mut ranked: Vec<(u8, std::net::Ipv4Addr)> = ifaces
        .into_iter()
        .filter(|i| !i.is_loopback() && !VIRTUAL_IFACE_PREFIXES.iter().any(|v| i.name.starts_with(v)))
        .filter_map(|i| match i.ip() {
            std::net::IpAddr::V4(v4) => mdns::rank_ipv4(v4),
            _ => None,
        })
        .collect();
    ranked.sort();
    ranked.dedup();
    if ranked.iter().any(|(r, _)| *r <= 1) {
        ranked.retain(|(r, ip)| *r <= 2 && !mdns::is_cgnat_ipv4(*ip));
    }
    ranked.into_iter().map(|(_, ip)| ip).collect()
}

// parses Linux /proc/net/route for the best non-virtual default IPv4 gateway (mobile hotspot phone IP!)
#[cfg(any(target_os = "linux", test))]
pub(crate) fn parse_proc_net_route_gateway(route_table: &str) -> Option<std::net::Ipv4Addr> {
    let mut best: Option<(u8, std::net::Ipv4Addr)> = None;
    for line in route_table.lines().skip(1) {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() < 4 {
            continue;
        }
        let (iface, dest, gw_hex, flags_hex) = (cols[0], cols[1], cols[2], cols[3]);
        if dest != "00000000" || VIRTUAL_IFACE_PREFIXES.iter().any(|v| iface.starts_with(v)) {
            continue;
        }
        let Ok(flags) = u32::from_str_radix(flags_hex, 16) else { continue };
        // RTF_UP (0x1) | RTF_GATEWAY (0x2)
        if flags & 0x3 != 0x3 {
            continue;
        }
        let Ok(raw) = u32::from_str_radix(gw_hex, 16) else { continue };
        if raw == 0 {
            continue;
        }
        let ip = std::net::Ipv4Addr::from(raw.to_ne_bytes());
        if let Some((rank, ip)) = mdns::rank_ipv4(ip) {
            if rank <= 1 && best.is_none_or(|b| (rank, ip) < b) {
                best = Some((rank, ip));
            }
        }
    }
    best.map(|(_, ip)| ip)
}

// the Wi-Fi / mobile hotspot router IP (on phone hotspot this is the phone itself)
pub fn gateway_address() -> Option<String> {
    #[cfg(target_os = "linux")]
    {
        if let Ok(table) = std::fs::read_to_string("/proc/net/route") {
            return parse_proc_net_route_gateway(&table).map(|ip| ip.to_string());
        }
    }
    None
}

// this computer's address on the wi-fi, for a network that hides devices from each other
pub fn local_address() -> Option<String> {
    lan_ipv4_addrs().into_iter().next().map(|ip| ip.to_string())
}

fn pref_get<'a>(root: &'a Value, path: &[&str]) -> Option<&'a Value> {
    let mut cur = root;
    for &key in path {
        cur = cur.get(key)?;
    }
    Some(cur)
}

fn pref_set(settings: &mut AppSettings, path: &[&str], value: Value) {
    if !settings.prefs.is_object() {
        settings.prefs = json!({});
    }
    let mut cur = &mut settings.prefs;
    for &key in &path[..path.len().saturating_sub(1)] {
        if !cur.get(key).is_some_and(Value::is_object) {
            cur[key] = json!({});
        }
        cur = &mut cur[key];
    }
    if let Some(&last) = path.last() {
        cur[last] = value;
    }
}

fn effective_profile_name(settings: &AppSettings) -> String {
    let from_prefs = pref_get(&settings.prefs, &["profile", "name"])
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    match from_prefs {
        Some(n) => n.to_string(),
        None => settings.profile_name.trim().to_string(),
    }
}

fn avatar_mime_from_bytes(bytes: &[u8]) -> (&'static str, &'static str) {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        ("image/png", "png")
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        ("image/webp", "webp")
    } else {
        ("image/jpeg", "jpg")
    }
}

fn avatar_file_info(settings: &AppSettings) -> Option<(PathBuf, String)> {
    let raw = pref_get(&settings.prefs, &["profile", "avatarPath"])
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    let path = PathBuf::from(raw);
    let meta = std::fs::metadata(&path).ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > 10 * 1024 * 1024 {
        return None;
    }
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis())
        .unwrap_or(0);
    Some((path, format!("{}:{}", meta.len(), mtime)))
}

const LINK_EQ_FREQS: [f32; 6] = [60.0, 230.0, 910.0, 3600.0, 7500.0, 14000.0];
const LINK_EQ_TYPES: [&str; 6] = ["LSC", "PK", "PK", "PK", "PK", "HSC"];
const LINK_EQ_PRESETS: &[(&str, &str, [f32; 6])] = &[
    ("flat", "Flat", [0.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
    ("bass", "Bass nya mendat mendut", [5.5, 3.0, 0.0, -0.5, 0.5, 1.0]),
    ("vocal", "Vocal", [-1.5, 0.5, 3.5, 4.0, 1.5, -0.5]),
    ("warm", "Warm", [3.0, 2.5, 0.5, -1.5, -2.0, -2.5]),
    ("bright", "Bright", [-1.0, 0.0, 1.0, 2.5, 4.0, 4.5]),
    ("vshape", "V-Shape", [4.5, 1.5, -2.5, -1.0, 2.5, 4.5]),
    ("late", "Late Night", [-3.5, 1.0, 2.0, 1.5, -1.0, -3.0]),
];

fn computer_name() -> String {
    #[cfg(target_os = "macos")]
    {
        if let Ok(out) = std::process::Command::new("scutil").args(["--get", "ComputerName"]).output() {
            let name = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if out.status.success() && !name.is_empty() {
                return name;
            }
        }
    }
    whoami::devicename()
        .ok()
        .filter(|n| !n.trim().is_empty())
        .or_else(|| whoami::hostname().ok())
        .unwrap_or_else(|| "Computer".into())
}

fn host_label(id: &str) -> String {
    format!("natki-{}", id.chars().filter(|c| c.is_ascii_alphanumeric()).take(8).collect::<String>())
}

// where a device loads this computer's covers from, each link signed for it since an image loader sends no headers of ours
pub struct ArtLinks {
    base: String,
    device: String,
    key: String,
}

impl ArtLinks {
    fn link(&self, art_id: &str) -> String {
        let path = format!("/art/{}", art_id);
        let signed = auth::signed_query(&self.device, &self.key, &path, now_ms() + auth::LINK_GOOD_FOR_MS);
        format!("{}{}?{}", self.base, path, signed)
    }
}

// a song as the phone hands it over, enough to show it and to find it on youtube
pub fn song_to_wire(song: &SongItem, art: Option<&ArtLinks>) -> Value {
    let thumbnail = if let Some(id) = song.thumbnail.strip_prefix("local-art:") {
        art.map(|a| Value::String(a.link(id))).unwrap_or(Value::Null)
    } else if song.thumbnail.is_empty() || song.thumbnail.starts_with("link-art:") {
        // a phone's own cover is only a marker here, and the phone shows its file's picture itself
        Value::Null
    } else {
        Value::String(song.thumbnail.clone())
    };
    json!({
        "id": song.id,
        "title": song.title,
        "duration": song.duration.unwrap_or(-1),
        "thumbnailUrl": thumbnail,
        "explicit": song.explicit,
        "artists": song.artists.iter().map(|a| json!({ "id": a.id, "name": a.name })).collect::<Vec<_>>(),
        "album": song.album.as_ref().map(|a| json!({ "id": a.id, "title": a.name })),
    })
}

pub fn song_from_wire(value: &Value) -> Option<SongItem> {
    let id = value.get("id")?.as_str()?.to_string();
    if id.is_empty() {
        return None;
    }
    let text = |v: Option<&Value>| v.and_then(|v| v.as_str()).filter(|s| !s.is_empty() && *s != "null").map(str::to_string);
    Some(SongItem {
        title: text(value.get("title")).unwrap_or_default(),
        artists: value
            .get("artists")
            .and_then(|a| a.as_array())
            .map(|list| {
                list.iter()
                    .map(|a| ArtistRef { name: text(a.get("name")).unwrap_or_default(), id: text(a.get("id")) })
                    .collect()
            })
            .unwrap_or_default(),
        album: value.get("album").and_then(|a| {
            Some(AlbumRef { name: text(a.get("title"))?, id: text(a.get("id")).unwrap_or_default() })
        }),
        duration: value.get("duration").and_then(|d| d.as_i64()).filter(|d| *d > 0),
        thumbnail: text(value.get("thumbnailUrl")).filter(|u| u.starts_with("http")).unwrap_or_default(),
        explicit: value.get("explicit").and_then(|e| e.as_bool()).unwrap_or(false),
        music_video_type: None,
        source: None,
        id,
    })
}

impl LinkHub {
    // the stores the app has open, a second one of the same file would write over the first
    pub fn use_accounts(&self, accounts: Accounts) {
        let _ = self.accounts.set(accounts);
    }

    pub fn new(library: Arc<Library>, local: Arc<LocalMusic>) -> Arc<Self> {
        let (file, mut store) = SealedFile::load::<LinkStore>(library.data_dir().join("Link.json"), &LINK_SECRETS);
        if store.device_id.is_empty() {
            store.device_id = uuid::Uuid::new_v4().to_string();
            let _ = file.save(&store);
        }
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(4))
            .read_timeout(Duration::from_secs(30))
            .pool_max_idle_per_host(4)
            .no_proxy()
            .build()
            .unwrap_or_default();
        let (cloud_file, cloud_state) = SealedFile::load::<CloudState>(library.data_dir().join("Cloud.json"), &CLOUD_SECRETS);
        let cloud_label = std::sync::RwLock::new(cloud_label_of(&cloud_state, &store.devices));
        Arc::new(Self {
            me: store.device_id.clone(),
            library,
            local,
            sync_status: RwLock::new(store.devices.iter().filter(|d| d.key.is_empty()).map(|d| (d.id.clone(), SyncStatus::locked())).collect()),
            file,
            store: RwLock::new(store),
            live: RwLock::new(HashMap::new()),
            server: Mutex::new(None),
            pairing: Mutex::new(None),
            mdns: Mdns::new(),
            mirror: RwLock::new((PlayerMirror::default(), 0)),
            window_open: AtomicBool::new(false),
            remote: RwLock::new(None),
            watchers: AtomicI32::new(0),
            syncing: Mutex::new(HashSet::new()),
            revision: AtomicI64::new(now_ms()),
            inbound: std::sync::Mutex::new(HashMap::new()),
            started_at: now_ms(),
            unreachable_said: AtomicBool::new(false),
            controller: RwLock::new(None),
            followed: Mutex::new(None),
            cloud: Mutex::new(cloud_state),
            cloud_file,
            cloud_label,
            verifier: std::sync::Mutex::new(auth::Verifier::default()),
            skews: std::sync::Mutex::new(HashMap::new()),
            returned: Mutex::new(HashSet::new()),
            strikes: std::sync::Mutex::new(HashMap::new()),
            synced_lib: RwLock::new(HashMap::new()),
            pushed_lists: RwLock::new(HashMap::new()),
            synced_rev: RwLock::new(HashMap::new()),
            synced_avatars: RwLock::new(HashMap::new()),
            gateway_peer: RwLock::new(None),
            client,
            events: OnceLock::new(),
            accounts: OnceLock::new(),
            accounts_asked: std::sync::Mutex::new(HashSet::new()),
            app_version: OnceLock::new(),
            name_cache: std::sync::RwLock::new(computer_name()),
        })
    }

    pub fn id(&self) -> &str {
        &self.me
    }

    pub async fn name(&self) -> String {
        let custom = self.library.get_settings().await.device_name;
        if !custom.trim().is_empty() {
            return custom.trim().to_string();
        }
        self.name_cache.read().unwrap().clone()
    }

    fn emit(&self, event: &str, payload: Value) {
        if let Some(events) = self.events.get() {
            events(event, payload);
        }
    }

    fn changed(&self) {
        self.emit("link://changed", Value::Null);
    }

    // a line for the app's log file; eprintln goes nowhere in a windows gui build
    fn note(&self, line: impl Into<String>) {
        self.emit("link://log", Value::String(format!("[link] {}", line.into())));
    }

    // brings the link up, the server, the wi-fi watch, the hello loop and the remote's poll, and its events go to emit
    pub async fn start(self: &Arc<Self>, app_version: &'static str, emit: impl Fn(&str, Value) + Send + Sync + 'static) {
        let _ = self.app_version.set(app_version);
        let _ = self.events.set(Box::new(emit));
        let hub = self.clone();
        self.mdns.watch(PAIR_SERVICE, move || hub.changed());
        let hub = self.clone();
        self.mdns.watch(PHONE_SERVICE, move || hub.changed());
        self.ensure_server().await;
        self.refresh_advert().await;

        let hub = self.clone();
        tokio::spawn(async move {
            // a first look soon after launch, then on a steady beat
            tokio::time::sleep(Duration::from_secs(2)).await;
            loop {
                hub.heartbeat().await;
                tokio::time::sleep(HEARTBEAT).await;
            }
        });
        let hub = self.clone();
        tokio::spawn(async move {
            // a couple of minutes first, so a phone on this wi-fi has said hello and isn't looked for in the cloud
            tokio::time::sleep(Duration::from_secs(120)).await;
            loop {
                hub.cloud_tick().await;
                tokio::time::sleep(Duration::from_secs(60)).await;
            }
        });
        let hub = self.clone();
        tokio::spawn(async move {
            loop {
                let fast = hub.watchers.load(Ordering::Relaxed) > 0;
                if hub.remote.read().await.is_some() {
                    hub.poll_remote().await;
                }
                tokio::time::sleep(Duration::from_millis(if fast { 1000 } else { 5000 })).await;
            }
        });
    }

    pub fn window_shown(&self) {
        self.window_open.store(true, Ordering::Relaxed);
    }

    async fn save(&self) {
        let store = self.store.read().await;
        let _ = self.file.save(&*store);
    }

    async fn port(&self) -> u16 {
        self.server.lock().await.as_ref().map(|s| s.port).unwrap_or(0)
    }

    async fn ensure_server(self: &Arc<Self>) -> u16 {
        let mut slot = self.server.lock().await;
        if let Some(server) = slot.as_ref() {
            return server.port;
        }
        let hub = self.clone();
        let handler: http::Handler = Arc::new(move |req| {
            let hub = hub.clone();
            Box::pin(async move { hub.route(req).await })
        });
        match http::Server::start(LINK_PORT, handler).await {
            Ok(server) => {
                let port = server.port;
                if port != LINK_PORT {
                    self.note(format!("port {LINK_PORT} was unavailable, link server on {port} instead"));
                } else {
                    self.note(format!("link server listening on 0.0.0.0:{port}, lan address {:?}", local_address()));
                }
                *slot = Some(server);
                port
            }
            Err(e) => {
                self.note(format!("couldn't start the link server: {e}"));
                0
            }
        }
    }

    // the wi-fi advert is up while any device is paired, the same as the phone keeps its own
    async fn refresh_advert(&self) {
        let any = !self.store.read().await.devices.is_empty();
        let port = self.port().await;
        if any && port > 0 {
            let name = self.name().await;
            let addrs = lan_ipv4_addrs();
            self.mdns.advertise(
                PHONE_SERVICE,
                &format!("Natki {}", name),
                &host_label(&self.me),
                port,
                &addrs,
                &[(mdns::ATTR_ID, &self.me), (mdns::ATTR_NAME, &name), (mdns::ATTR_KIND, KIND)],
            );
        } else {
            self.mdns.withdraw(PHONE_SERVICE);
        }
    }

    // state for the window

    pub async fn state(&self) -> LinkStateView {
        let now = now_ms();
        let store = self.store.read().await;
        let live = self.live.read().await;
        let sync = self.sync_status.read().await;
        let devices = store
            .devices
            .iter()
            .map(|d| {
                let l = live.get(&d.id).filter(|l| now - l.seen_at < LIVE_FOR_MS);
                DeviceView {
                    id: d.id.clone(),
                    name: d.name.clone(),
                    kind: d.kind.clone(),
                    paired_at: d.paired_at,
                    last_seen_at: d.last_seen_at,
                    last_sync_at: d.last_sync_at,
                    host: l.map(|l| l.host.clone()).or_else(|| d.host.clone()),
                    live: l.is_some(),
                    remote_control: d.remote_control,
                    auto_control: d.auto_control,
                    stream_local: d.stream_local,
                    mirror_library: d.mirror_library,
                    share_accounts: d.share_accounts,
                    file_count: store.files.get(&d.id).map(|f| f.len()).unwrap_or(0),
                    sync: sync.get(&d.id).cloned(),
                    they_mirror: l.and_then(|l| l.mirror),
                    they_stream: l.and_then(|l| l.stream),
                }
            })
            .collect();
        let paired: HashSet<&str> = store.devices.iter().map(|d| d.id.as_str()).collect();
        let mut nearby: Vec<Peer> = self
            .mdns
            .peers(PAIR_SERVICE)
            .into_iter()
            .filter(|p| p.id != self.me && !paired.contains(p.id.as_str()))
            .collect();
        if let Some(gw) = self.gateway_peer.read().await.clone() {
            if !gw.id.is_empty() && gw.id != self.me && !paired.contains(gw.id.as_str()) && !nearby.iter().any(|p| p.id == gw.id) {
                nearby.push(gw);
            }
        }
        let name = self.name().await;
        let pairing = self.pairing.lock().await.as_ref().map(|p| self.pairing_view(p, name.clone()));
        let controller = self
            .controller
            .read()
            .await
            .as_ref()
            .filter(|(_, at)| now - at < CONTROLLER_QUIET_MS)
            .map(|(n, _)| n.clone());
        LinkStateView {
            id: self.me.clone(),
            name,
            kind: KIND.into(),
            port: self.port().await,
            address: local_address(),
            gateway: gateway_address(),
            devices,
            nearby,
            pairing,
            remote: self.remote.read().await.clone(),
            controller,
            shared_files: self.local.len().await,
            cloud: self.cloud_label.read().ok().and_then(|l| l.clone()),
        }
    }

    pub async fn files(&self, device_id: &str) -> Vec<RemoteFile> {
        self.store.read().await.files.get(device_id).cloned().unwrap_or_default()
    }

    pub async fn all_files(&self) -> Vec<(String, String, Vec<RemoteFile>)> {
        let store = self.store.read().await;
        store
            .devices
            .iter()
            .filter_map(|d| store.files.get(&d.id).map(|f| (d.id.clone(), d.name.clone(), f.clone())))
            .filter(|(_, _, f)| !f.is_empty())
            .collect()
    }

    // the player mirror

    pub async fn update_player(&self, mirror: PlayerMirror) {
        self.window_shown();
        *self.mirror.write().await = (mirror, now_ms());
    }

    async fn now_json(&self, art: Option<&ArtLinks>) -> Value {
        let (mirror, read_at) = self.mirror.read().await.clone();
        let moved = if mirror.playing { (now_ms() - read_at) as f64 / 1000.0 } else { 0.0 };
        let position = if mirror.duration > 0.0 { (mirror.position + moved).min(mirror.duration) } else { mirror.position + moved };
        let up_next: Vec<Value> = mirror
            .up_next
            .iter()
            .take(25)
            .enumerate()
            .map(|(i, s)| json!({ "index": mirror.index + 1 + i, "song": song_to_wire(s, art) }))
            .collect();
        let mut out = json!({
            "playing": mirror.playing,
            "position": (position.max(0.0) * 1000.0) as i64,
            "duration": (mirror.duration.max(0.0) * 1000.0) as i64,
            "index": mirror.index,
            "upNext": up_next,
            "liked": mirror.liked,
            "shuffle": mirror.shuffle,
            "repeat": mirror.repeat,
            "volume": mirror.volume,
            "style": "FLAGSHIP",
            "styles": [],
        });
        if let Some(song) = &mirror.song {
            out["song"] = song_to_wire(song, art);
        }
        if let Some(stream) = &mirror.stream {
            out["stream"] = stream.clone();
        }
        out
    }

    // the server

    // the paired device that signed this call, none when the signature doesn't check out against any key
    async fn device_for(&self, req: &Request) -> Result<PairedDevice, auth::Refusal> {
        let store = self.store.read().await;
        let key_of = |id: &str| store.devices.iter().find(|d| d.id == id).map(|d| d.key.clone());
        let id = self.verifier.lock().map_err(|_| auth::Refusal::Signature)?.verify(req, key_of)?;
        store.devices.iter().find(|d| d.id == id).cloned().ok_or(auth::Refusal::Unknown)
    }

    // a call to a paired device signed with the key both sides worked out at pairing, on its clock, a post when there's a body
    fn signed(&self, client: &reqwest::Client, url: String, (id, key): (&str, &str), body: Option<&Value>) -> reqwest::RequestBuilder {
        let bytes = body.map(|b| serde_json::to_vec(b).unwrap_or_default());
        let method = if bytes.is_some() { "POST" } else { "GET" };
        let skew = self.skews.lock().ok().and_then(|s| s.get(id).copied()).unwrap_or(0);
        let header = auth::header(&self.me, key, method, &url, bytes.as_deref().unwrap_or_default(), skew);
        let request = match bytes {
            Some(b) => client.post(url).header("Content-Type", "application/json; charset=utf-8").body(b),
            None => client.get(url),
        };
        request.header(auth::HEADER, header)
    }

    pub fn bump(&self) {
        self.revision.fetch_add(1, Ordering::Relaxed);
    }

    // devices

    async fn seen(&self, id: &str) {
        let now = now_ms();
        if let Ok(mut inbound) = self.inbound.lock() {
            inbound.insert(id.to_string(), now);
        }
        let mut store = self.store.write().await;
        if let Some(d) = store.devices.iter_mut().find(|d| d.id == id) {
            // written at most once a minute, a phone calls every few seconds while it's steering
            if now - d.last_seen_at < 60_000 {
                return;
            }
            d.last_seen_at = now;
        }
        drop(store);
        self.save().await;
    }

    async fn mark_live(&self, id: &str, host: &str, port: u16, hello: Option<&Value>) {
        let key = match self.store.read().await.devices.iter().find(|d| d.id == id) {
            Some(d) => d.key.clone(),
            None => return,
        };
        let was_around = self.live.read().await.get(id).map(|l| now_ms() - l.seen_at < LIVE_FOR_MS).unwrap_or(false);
        if !was_around {
            self.note(format!("{id} came around at {host}:{port}"));
        }
        let previous = self.live.read().await.get(id).cloned();
        let live = LiveDevice {
            id: id.to_string(),
            host: host.to_string(),
            port,
            key,
            seen_at: now_ms(),
            mirror: hello.and_then(|h| h.get("mirror")).and_then(|v| v.as_bool()).or(previous.as_ref().and_then(|p| p.mirror)),
            stream: hello.and_then(|h| h.get("stream")).and_then(|v| v.as_bool()).or(previous.as_ref().and_then(|p| p.stream)),
            rev: hello.and_then(|h| h.get("rev")).and_then(|v| v.as_i64()).or(previous.as_ref().and_then(|p| p.rev)),
            lib: hello.and_then(|h| h.get("lib")).and_then(|v| v.as_str()).map(str::to_string).or_else(|| previous.as_ref().and_then(|p| p.lib.clone())),
            user: hello
                .and_then(|h| h.get("user").or_else(|| h.get("userName")))
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .or_else(|| previous.as_ref().and_then(|p| p.user.clone())),
            avatar: hello
                .and_then(|h| h.get("avatar"))
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .or_else(|| previous.and_then(|p| p.avatar)),
        };
        self.live.write().await.insert(id.to_string(), live);
        let mut moved = false;
        {
            let mut store = self.store.write().await;
            if let Some(d) = store.devices.iter_mut().find(|d| d.id == id) {
                if d.host.as_deref() != Some(host) || d.port != port {
                    d.host = Some(host.to_string());
                    d.port = port;
                    moved = true;
                }
            }
        }
        if moved {
            self.save().await;
        }
        if !was_around {
            // every time the device comes back, its library and this one's catch up at the next heartbeat
            self.returned.lock().await.insert(id.to_string());
            self.changed();
            self.on_arrival(id).await;
        }
    }

    // a device that just turned up is taken over when it asked for that and nothing else is steered
    async fn on_arrival(&self, id: &str) {
        if self.remote.read().await.is_some() {
            return;
        }
        let device = self.store.read().await.devices.iter().find(|d| d.id == id).cloned();
        if let Some(d) = device.filter(|d| d.auto_control && d.remote_control) {
            let _ = self.remote_start(&d.id).await;
            self.emit("link://toast", json!({ "message": format!("Controlling {}", d.name) }));
        }
    }

    pub async fn live_device(&self, id: &str) -> Option<LiveDevice> {
        self.live.read().await.get(id).filter(|l| now_ms() - l.seen_at < LIVE_FOR_MS).cloned()
    }

    pub async fn update_device(&self, id: &str, patch: Value) -> bool {
        let mut store = self.store.write().await;
        let Some(d) = store.devices.iter_mut().find(|d| d.id == id) else { return false };
        if let Some(v) = patch.get("remoteControl").and_then(|v| v.as_bool()) {
            d.remote_control = v;
            if !v {
                d.auto_control = false;
            }
        }
        if let Some(v) = patch.get("autoControl").and_then(|v| v.as_bool()) {
            d.auto_control = v && d.remote_control;
        }
        if let Some(v) = patch.get("streamLocal").and_then(|v| v.as_bool()) {
            d.stream_local = v;
        }
        if let Some(v) = patch.get("mirrorLibrary").and_then(|v| v.as_bool()) {
            d.mirror_library = v;
        }
        if let Some(v) = patch.get("shareAccounts").and_then(|v| v.as_bool()) {
            d.share_accounts = v;
        }
        if let Some(v) = patch.get("name").and_then(|v| v.as_str()).filter(|v| !v.trim().is_empty()) {
            d.name = v.trim().to_string();
        }
        let steering_lost = !d.remote_control;
        let id = d.id.clone();
        drop(store);
        self.save().await;
        if steering_lost && self.remote.read().await.as_ref().map(|r| r.id == id).unwrap_or(false) {
            self.remote_stop().await;
        }
        self.changed();
        true
    }

    // a phone hears about it straight away, and this side forgets the device either way
    pub async fn unlink(&self, id: &str) {
        if let Some(live) = self.live_device(id).await {
            let _ = self.signed(&self.client, format!("{}/unlink", live.base()), (&live.id, &live.key), Some(&json!({}))).send().await;
        }
        self.forget(id).await;
    }

    async fn forget(&self, id: &str) {
        self.live.write().await.remove(id);
        {
            let mut store = self.store.write().await;
            store.devices.retain(|d| d.id != id);
            store.files.remove(id);
        }
        self.save().await;
        self.library.forget_device(id).await;
        self.library.forget_first_sync(id).await;
        if !self.store.read().await.devices.iter().any(|d| d.kind == PHONE) {
            self.library.stop_sharing().await;
        }
        self.drop_cloud_from(id).await;
        if self.remote.read().await.as_ref().map(|r| r.id == id).unwrap_or(false) {
            self.remote_stop().await;
        }
        self.refresh_advert().await;
        self.changed();
        self.emit("library://changed", Value::Null);
    }

    // pairing

    // a device on a wi-fi that hides devices from each other is asked directly at the address its pairing screen shows
    async fn peer_at(&self, address: &str) -> Result<Peer, String> {
        let door = caller::knock(&self.client, address).await.map_err(|trouble| match trouble {
            Trouble::BadAddress => "That address doesn't look right".to_string(),
            _ => format!("Nothing answered at {}", address.trim()),
        })?;
        Ok(Peer { id: door.id, name: door.name, host: door.host, port: door.port, kind: door.kind })
    }

    // heartbeat

    async fn heartbeat(self: &Arc<Self>) {
        let ids: Vec<(String, String)> = self.store.read().await.devices.iter().map(|d| (d.id.clone(), d.kind.clone())).collect();
        for (id, kind) in ids {
            // a tv says hello to its phone, never the other way round
            if kind == "tv" || kind == PHONE {
                continue;
            }
            let hub = self.clone();
            tokio::spawn(async move {
                if let Some(hello) = hub.hello(&id).await {
                    hub.check_reachable(&id);
                    hub.maybe_sync(&id, &hello).await;
                    hub.ask_cloud(&id, &hello).await;
                }
            });
        }
    }

    // this computer reaches the device, but the device hasn't reached this computer in a while: on windows that's
    // nearly always the firewall turning its calls away, so the app is told once per run to check and repair it
    fn check_reachable(&self, id: &str) {
        let now = now_ms();
        if now - self.started_at < UNREACHABLE_AFTER_MS || self.unreachable_said.load(Ordering::Relaxed) {
            return;
        }
        let last_in = self.inbound.lock().ok().and_then(|m| m.get(id).copied()).unwrap_or(self.started_at);
        if now - last_in >= UNREACHABLE_AFTER_MS && !self.unreachable_said.swap(true, Ordering::Relaxed) {
            self.note(format!("{id} answers this computer but hasn't called it in {}s", (now - last_in) / 1000));
            self.emit("link://unreachable", json!({ "id": id, "port": LINK_PORT }));
        }
    }

    // true when the device answered, and if it moved to another address or never said where it was it's found by its id
    async fn hello(&self, id: &str) -> Option<Value> {
        let device = self.store.read().await.devices.iter().find(|d| d.id == id && !d.key.is_empty()).cloned()?;
        let my_port = self.port().await;
        let port_hint = if device.port > 0 { device.port } else { LINK_PORT };
        let mut targets: Vec<(String, u16)> = Vec::new();
        if let Some(host) = &device.host {
            targets.push((host.clone(), port_hint));
        }
        if let Some(found) = self.mdns.find(PHONE_SERVICE, id) {
            if !targets.iter().any(|(h, p)| *h == found.host && *p == found.port) {
                targets.push((found.host, found.port));
            }
        }
        if let Some(gw) = gateway_address() {
            if !targets.iter().any(|(h, p)| *h == gw && *p == port_hint) {
                targets.push((gw, port_hint));
            }
        }
        for (host, port) in targets {
            let url = format!("{}/hello?port={}&kind={}", base_url(&host, port), my_port, KIND);
            // a clock found to be off is put right and asked once more straight away
            for _ in 0..2 {
                match self.signed(&self.client, url.clone(), (&device.id, &device.key), None).timeout(Duration::from_secs(6)).send().await {
                    Ok(r) if r.status().as_u16() == 200 => {
                        if let Ok(mut strikes) = self.strikes.lock() {
                            strikes.remove(id);
                        }
                        let hello: Value = r.json().await.unwrap_or(Value::Null);
                        self.mark_live(id, &host, port, Some(&hello)).await;
                        return Some(hello);
                    }
                    Ok(r) if r.status().as_u16() == 401 => match self.refused(&device, &r) {
                        Turned::Retry => continue,
                        Turned::Unlinked => {
                            self.forget(id).await;
                            self.emit("link://toast", json!({ "message": format!("{} unlinked this computer", device.name) }));
                            return None;
                        }
                        Turned::Elsewhere => break,
                    },
                    Ok(r) => {
                        self.note(format!("hello to {} at {host}:{port} answered {}", device.id, r.status()));
                        break;
                    }
                    Err(e) => {
                        self.note(format!("hello to {} at {host}:{port} failed: {e}", device.id));
                        break;
                    }
                }
            }
        }
        let was = self.live_device(id).await.is_some();
        if !was {
            // it already counted as away, nothing new to say
            return None;
        }
        self.changed();
        None
    }

    // what a 401 means, only the paired device itself saying it doesn't know this computer unpairs, anything else at that address is someone else or a passing problem
    fn refused(&self, device: &PairedDevice, answer: &reqwest::Response) -> Turned {
        let header = |name: &str| answer.headers().get(name).and_then(|v| v.to_str().ok()).map(str::to_string);
        let Some(by) = header(auth::REFUSED_BY) else { return self.strike(&device.id) };
        if by != device.id {
            // the address now belongs to another device, so it's looked for by its id instead
            return Turned::Elsewhere;
        }
        match header(auth::REFUSED_FOR).as_deref() {
            Some("unknown") => Turned::Unlinked,
            Some("clock") => {
                let Some(there) = header(auth::REFUSED_AT).and_then(|t| t.parse::<i64>().ok()) else { return Turned::Elsewhere };
                if let Ok(mut skews) = self.skews.lock() {
                    skews.insert(device.id.clone(), there - now_ms());
                }
                Turned::Retry
            }
            _ => Turned::Elsewhere,
        }
    }

    // a device too old to say why it turned a call away only counts as unlinked after three in a row over ten minutes, never from one
    fn strike(&self, id: &str) -> Turned {
        let Ok(mut strikes) = self.strikes.lock() else { return Turned::Elsewhere };
        let now = now_ms();
        let (count, since) = strikes.entry(id.to_string()).or_insert((0, now));
        *count += 1;
        if *count >= OLD_STRIKES && now - *since >= OLD_STRIKE_SPAN_MS {
            strikes.remove(id);
            return Turned::Unlinked;
        }
        Turned::Elsewhere
    }

    // steering another device

    // this computer's settings win on the device it steers, all of them the first time and then only what changed since it last took them
    pub async fn follow_settings(&self) {
        let Some(target) = self.remote.read().await.as_ref().filter(|r| r.reachable).map(|r| r.id.clone()) else { return };
        let now = follow::values(&self.library.get_settings().await);
        let mut landed = self.followed.lock().await;
        let send = match landed.as_ref().filter(|(id, _)| *id == target) {
            Some((_, before)) => follow::changed(&now, before),
            None => now.clone(),
        };
        if send.is_empty() {
            return;
        }
        // noted even when it didn't go, or an older phone that can't take a set would be asked every second, and coming back sends it all again
        let _ = self.remote_call("/settings", Some(json!({ "values": send }))).await;
        *landed = Some((target, now));
    }
}

// keeping in step through the backup cloud while a phone is away


// a short sum of this computer's playlists, so one renamed, reordered or recoved is uploaded even with no likes or plays since
fn playlists_mark(playlists: &[(LocalPlaylist, Vec<SongItem>)]) -> String {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for (list, songs) in playlists {
        list.id.hash(&mut hasher);
        list.name.hash(&mut hasher);
        list.cover.hash(&mut hasher);
        list.description.hash(&mut hasher);
        for song in songs {
            song.id.hash(&mut hasher);
        }
    }
    format!("{:x}", hasher.finish())
}

impl Drop for LinkHub {
    fn drop(&mut self) {
        self.mdns.withdraw(PHONE_SERVICE);
        self.mdns.withdraw(PAIR_SERVICE);
    }
}
