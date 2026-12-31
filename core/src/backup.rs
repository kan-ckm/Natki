// portable v2 backup schema, selective scope/merge modes, machine-pref safeguard, and rotating auto-snapshots

use crate::library::AppSettings;
use crate::modules::Module;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::fs;
use std::path::{Path, PathBuf};

pub const BACKUP_SCHEMA_VERSION: u32 = 2;
pub const BACKUP_FORMAT_TAG: &str = "natki-backup-v2";
pub const MAX_AUTO_BACKUPS: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupScope {
    pub library: bool,
    pub history: bool,
    pub per_song: bool,
    pub settings: bool,
    pub modules: bool,
    pub keep_machine_prefs: bool,
}

impl Default for BackupScope {
    fn default() -> Self {
        Self::all()
    }
}

impl BackupScope {
    pub const fn all() -> Self {
        Self {
            library: true,
            history: true,
            per_song: true,
            settings: true,
            modules: true,
            keep_machine_prefs: true,
        }
    }

    pub const fn none() -> Self {
        Self {
            library: false,
            history: false,
            per_song: false,
            settings: false,
            modules: false,
            keep_machine_prefs: true,
        }
    }

    pub const fn any_selected(&self) -> bool {
        self.library || self.history || self.per_song || self.settings || self.modules
    }

    pub const fn selected_count(&self) -> usize {
        self.library as usize
            + self.history as usize
            + self.per_song as usize
            + self.settings as usize
            + self.modules as usize
    }

    pub fn intersect(&self, other: &Self) -> Self {
        Self {
            library: self.library && other.library,
            history: self.history && other.history,
            per_song: self.per_song && other.per_song,
            settings: self.settings && other.settings,
            modules: self.modules && other.modules,
            keep_machine_prefs: self.keep_machine_prefs,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BackupMode {
    #[default]
    Merge,
    Replace,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupSummary {
    pub liked_songs: usize,
    pub playlists: usize,
    pub saved_collections: usize,
    #[serde(default)]
    pub playlist_folders: usize,
    #[serde(default)]
    pub followed_artists: usize,
    pub play_events: usize,
    pub listening_minutes: usize,
    pub song_tunings: usize,
    pub song_edits: usize,
    pub lyrics_offsets: usize,
    pub imported_lyrics: usize,
    pub ai_artists: usize,
    pub modules: usize,
    pub has_settings: bool,
    pub custom_covers: usize,
    pub estimated_bytes: usize,
}

impl BackupSummary {
    pub fn available_scope(&self) -> BackupScope {
        BackupScope {
            library: self.liked_songs + self.playlists + self.saved_collections + self.playlist_folders + self.followed_artists > 0,
            history: self.play_events > 0 || self.listening_minutes > 0,
            per_song: self.song_tunings + self.song_edits + self.lyrics_offsets + self.imported_lyrics + self.ai_artists > 0,
            settings: self.has_settings,
            modules: self.modules > 0,
            keep_machine_prefs: true,
        }
    }

    pub fn per_song_count(&self) -> usize {
        self.song_tunings + self.song_edits + self.lyrics_offsets + self.imported_lyrics + self.ai_artists
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackupPreview {
    pub file_name: String,
    pub file_path: String,
    pub schema_version: u32,
    pub app_version: Option<String>,
    pub exported_at: Option<i64>,
    pub device_name: Option<String>,
    pub summary: BackupSummary,
    pub available: BackupScope,
    pub raw_bytes: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AutoBackupEntry {
    pub file_name: String,
    pub path: String,
    pub created_at: i64,
    pub bytes: u64,
    pub reason: String,
}

// the accounts kept in settings. they go as a whole, so nobody looks signed in by name without being so
const SETTINGS_ACCOUNTS: [&str; 2] = ["lastfm", "listenbrainz"];

fn strip_sign_ins(prefs: &mut Value) {
    if let Some(net) = prefs.get_mut("network").and_then(Value::as_object_mut) {
        net.remove("proxyPass");
    }
    if let Some(integrations) = prefs.get_mut("integrations").and_then(Value::as_object_mut) {
        for account in SETTINGS_ACCOUNTS {
            integrations.remove(account);
        }
    }
}

// a backup is a plain file people pass around, so nothing that signs in goes into it
pub fn sanitize_settings_for_export(settings: &AppSettings) -> AppSettings {
    let mut clean = settings.clone();
    strip_sign_ins(&mut clean.prefs);
    clean
}

// restoring settings neither signs anyone out nor signs them in as whoever made the backup
pub fn keep_sign_ins(incoming: &mut AppSettings, current: &AppSettings) {
    strip_sign_ins(&mut incoming.prefs);
    for account in SETTINGS_ACCOUNTS {
        let here = current.prefs.pointer(&format!("/integrations/{account}")).cloned();
        set_nested_value(&mut incoming.prefs, "integrations", account, here);
    }
    // the password is only ever sent to the proxy it was typed for
    let same = |path: &str| incoming.prefs.pointer(path) == current.prefs.pointer(path);
    if same("/network/proxyHostPort") && same("/network/proxyUser") {
        let pass = current.prefs.pointer("/network/proxyPass").cloned();
        set_nested_value(&mut incoming.prefs, "network", "proxyPass", pass);
    }
}

// up to 2.12.1 the snapshots taken before an import had the accounts in them
pub fn strip_old_auto_backups(data_dir: &Path) {
    for entry in list_auto_backups(data_dir) {
        let path = Path::new(&entry.path);
        let Ok(raw) = fs::read_to_string(path) else { continue };
        if !SETTINGS_ACCOUNTS.iter().any(|account| raw.contains(&format!("\"{account}\""))) {
            continue;
        }
        let Ok(mut backup) = serde_json::from_str::<Value>(&raw) else { continue };
        let Some(prefs) = backup.pointer_mut("/settings/prefs") else { continue };
        let before = prefs.clone();
        strip_sign_ins(prefs);
        if *prefs != before {
            let _ = crate::storage::write_json(path, &backup, crate::storage::WriteOptions::PRIVATE);
        }
    }
}

// keeps hardware- and machine-specific fields from the current host when restoring settings
pub fn preserve_machine_prefs(incoming: &mut AppSettings, current: &AppSettings) {
    incoming.shared_folders = current.shared_folders.clone();
    incoming.local_files = current.local_files.clone();
    incoming.device_name = current.device_name.clone();

    let cur_output = current.prefs.pointer("/playback/outputDevice").cloned();
    set_nested_value(&mut incoming.prefs, "playback", "outputDevice", cur_output);

    let cur_theme_path = current.prefs.pointer("/appearance/nativeThemePath").cloned();
    set_nested_value(&mut incoming.prefs, "appearance", "nativeThemePath", cur_theme_path);

    let cur_ui_zoom = current.prefs.pointer("/appearance/uiZoom").cloned();
    set_nested_value(&mut incoming.prefs, "appearance", "uiZoom", cur_ui_zoom);

    if !incoming.prefs.is_object() {
        incoming.prefs = Value::Object(Map::new());
    }
    if let Some(obj) = incoming.prefs.as_object_mut() {
        match current.prefs.get("network").cloned() {
            Some(net) => {
                obj.insert("network".into(), net);
            }
            None => {
                obj.remove("network");
            }
        }
    }
}

fn set_nested_value(root: &mut Value, section: &str, key: &str, value: Option<Value>) {
    match value {
        Some(v) => {
            if !root.is_object() {
                *root = Value::Object(Map::new());
            }
            if let Some(obj) = root.as_object_mut() {
                let entry = obj.entry(section.to_string()).or_insert_with(|| Value::Object(Map::new()));
                if !entry.is_object() {
                    *entry = Value::Object(Map::new());
                }
                if let Some(sub) = entry.as_object_mut() {
                    sub.insert(key.to_string(), v);
                }
            }
        }
        None => {
            if let Some(sub) = root.get_mut(section).and_then(Value::as_object_mut) {
                sub.remove(key);
            }
        }
    }
}

pub fn auto_backups_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("auto_backups")
}

fn parse_auto_filename(file_name: &str) -> Option<(i64, String)> {
    let stem = file_name.strip_suffix(".json")?;
    let rest = stem.strip_prefix("auto-backup-")?;
    let (ts_str, reason_raw) = rest.split_once('-').unwrap_or((rest, "snapshot"));
    let ts = ts_str.parse::<i64>().ok()?;
    let reason = match reason_raw {
        "pre-import" => "Pre-import".into(),
        "" | "snapshot" => "Snapshot".into(),
        other => other.replace('-', " "),
    };
    Some((ts, reason))
}

pub fn list_auto_backups(data_dir: &Path) -> Vec<AutoBackupEntry> {
    let dir = auto_backups_dir(data_dir);
    let Ok(rd) = fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut entries = Vec::new();
    for item in rd.flatten() {
        let path = item.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let Ok(meta) = item.metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let file_name = item.file_name().to_string_lossy().into_owned();
        let (created_at, reason) = parse_auto_filename(&file_name).unwrap_or_else(|| {
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as i64)
                .unwrap_or(0);
            (mtime, "Snapshot".into())
        });
        entries.push(AutoBackupEntry {
            file_name,
            path: path.to_string_lossy().into_owned(),
            created_at,
            bytes: meta.len(),
            reason,
        });
    }
    entries.sort_by(|a, b| b.created_at.cmp(&a.created_at).then_with(|| b.file_name.cmp(&a.file_name)));
    entries
}

pub fn write_auto_backup(data_dir: &Path, reason: &str, json: &str) -> Result<AutoBackupEntry, String> {
    let dir = auto_backups_dir(data_dir);
    let now_ms = chrono::Utc::now().timestamp_millis();
    let slug: String = reason
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
        .collect();
    let slug = slug.trim_matches('-');
    let slug = if slug.is_empty() { "snapshot" } else { slug };
    let file_name = format!("auto-backup-{now_ms}-{slug}.json");
    let dest = dir.join(&file_name);
    crate::storage::write_atomic(&dest, json.as_bytes(), crate::storage::WriteOptions::PRIVATE).map_err(|e| format!("Couldn't write auto-backup: {e}"))?;

    let all = list_auto_backups(data_dir);
    for old in all.into_iter().skip(MAX_AUTO_BACKUPS) {
        let _ = fs::remove_file(&old.path);
    }

    let (_, parsed_reason) = parse_auto_filename(&file_name).unwrap_or((now_ms, "Snapshot".into()));
    Ok(AutoBackupEntry {
        file_name,
        path: dest.to_string_lossy().into_owned(),
        created_at: now_ms,
        bytes: json.len() as u64,
        reason: parsed_reason,
    })
}

pub fn backup_default_filename() -> String {
    format!("natki-backup-{}.json", chrono::Local::now().format("%Y%m%d"))
}

pub fn format_local_time(ms: i64) -> String {
    use chrono::TimeZone;
    if ms <= 0 {
        return String::new();
    }
    chrono::Local
        .timestamp_millis_opt(ms)
        .single()
        .map(|dt| dt.format("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_default()
}

pub fn parse_backup_modules(raw: &str) -> Vec<Module> {
    let Ok(val) = serde_json::from_str::<Value>(raw) else {
        return Vec::new();
    };
    let Some(arr) = val.get("modules").and_then(Value::as_array) else {
        return Vec::new();
    };
    arr.iter().filter_map(|item| serde_json::from_value::<Module>(item.clone()).ok()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn sanitize_and_preserve_machine_prefs_protect_host_values() {
        let mut exported = AppSettings::default();
        exported.prefs = json!({
            "playback": { "outputDevice": "usb-dac-A" },
            "appearance": { "nativeThemePath": "/a/colors.json", "uiZoom": 1.3, "blur": true },
            "network": { "ipVersion": "ipv4", "proxyPass": "secret123" }
        });
        exported.shared_folders = vec!["/music-a".into()];
        exported.local_files = vec!["/song-a.flac".into()];
        exported.device_name = "Box A".into();

        let clean = sanitize_settings_for_export(&exported);
        assert!(clean.prefs.pointer("/network/proxyPass").is_none());
        assert_eq!(clean.prefs.pointer("/network/ipVersion").and_then(Value::as_str), Some("ipv4"));

        let mut host = AppSettings::default();
        host.shared_folders = vec!["/music-b".into()];
        host.local_files = vec!["/song-b.flac".into()];
        host.device_name = "Box B".into();
        host.prefs = json!({
            "playback": { "outputDevice": "hdmi-B" },
            "appearance": { "nativeThemePath": "/b/colors.json", "uiZoom": 1.0 },
            "network": { "ipVersion": "auto", "proxyPass": "host-pass" }
        });

        let mut incoming = clean;
        preserve_machine_prefs(&mut incoming, &host);
        assert_eq!(incoming.shared_folders, vec!["/music-b"]);
        assert_eq!(incoming.local_files, vec!["/song-b.flac"]);
        assert_eq!(incoming.device_name, "Box B");
        assert_eq!(incoming.prefs.pointer("/playback/outputDevice").and_then(Value::as_str), Some("hdmi-B"));
        assert_eq!(incoming.prefs.pointer("/appearance/nativeThemePath").and_then(Value::as_str), Some("/b/colors.json"));
        assert_eq!(incoming.prefs.pointer("/appearance/uiZoom").and_then(Value::as_f64), Some(1.0));
        assert_eq!(incoming.prefs.pointer("/network/proxyPass").and_then(Value::as_str), Some("host-pass"));
        assert_eq!(incoming.prefs.pointer("/appearance/blur").and_then(Value::as_bool), Some(true));
    }

    fn signed_in(user: &str) -> AppSettings {
        let prefs = json!({
            "integrations": {
                "discord": { "enabled": true },
                "lastfm": { "key": "k", "secret": "LFM-SECRET", "session": "LFM-SESSION", "user": user },
                "listenbrainz": { "token": "LB-TOKEN", "user": user }
            },
            "network": { "proxyHostPort": "a:1", "proxyUser": "u", "proxyPass": "PROXY-PASS" }
        });
        AppSettings { prefs, ..AppSettings::default() }
    }

    const SECRETS: [&str; 4] = ["LFM-SECRET", "LFM-SESSION", "LB-TOKEN", "PROXY-PASS"];

    #[test]
    fn nothing_that_signs_in_leaves_in_a_backup() {
        let clean = serde_json::to_string(&sanitize_settings_for_export(&signed_in("me"))).unwrap();
        assert!(SECRETS.iter().all(|s| !clean.contains(s)) && !clean.contains("\"me\""));
        assert!(clean.contains("discord"));
    }

    #[test]
    fn restoring_keeps_who_is_signed_in_here() {
        // one made by an older version still has its owner's accounts in it
        let mut incoming = signed_in("someone else");
        incoming.prefs["network"]["proxyHostPort"] = json!("elsewhere:1");
        keep_sign_ins(&mut incoming, &signed_in("me"));
        assert_eq!(incoming.prefs["integrations"], signed_in("me").prefs["integrations"]);
        assert!(incoming.prefs.pointer("/network/proxyPass").is_none(), "the password went to another proxy");

        let mut same_proxy = sanitize_settings_for_export(&signed_in("me"));
        keep_sign_ins(&mut same_proxy, &signed_in("me"));
        assert_eq!(same_proxy.prefs, signed_in("me").prefs);

        let mut signed_out = signed_in("someone else");
        keep_sign_ins(&mut signed_out, &AppSettings::default());
        assert!(signed_out.prefs.pointer("/integrations/lastfm").is_none());
    }

    #[test]
    fn snapshots_from_older_versions_lose_their_accounts() {
        let dir = std::env::temp_dir().join(format!("natki-autobk-old-{}", uuid::Uuid::new_v4()));
        let old = json!({ "songs": { "a": 1 }, "settings": signed_in("me") }).to_string();
        let entry = write_auto_backup(&dir, "pre-import", &old).unwrap();
        strip_old_auto_backups(&dir);
        let now = fs::read_to_string(&entry.path).unwrap();
        assert!(SECRETS.iter().all(|s| !now.contains(s)));
        assert_eq!(serde_json::from_str::<Value>(&now).unwrap()["songs"]["a"], 1);
        assert_eq!(list_auto_backups(&dir)[0].created_at, entry.created_at);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn auto_backups_rotate_to_max_five() {
        let dir = std::env::temp_dir().join(format!(
            "natki-autobk-test-{}",
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let _ = fs::create_dir_all(&dir);
        for i in 0..7 {
            let _ = write_auto_backup(&dir, "pre-import", &format!("{{\"n\":{i}}}")).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let listed = list_auto_backups(&dir);
        assert_eq!(listed.len(), MAX_AUTO_BACKUPS);
        assert!(listed.windows(2).all(|w| w[0].created_at >= w[1].created_at));
        assert!(listed.iter().all(|e| e.reason == "Pre-import"));
        let _ = fs::remove_dir_all(&dir);
    }
}
