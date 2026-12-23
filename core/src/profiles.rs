// several people on one computer, each with their own library, settings and logins, kept in one shared list like the phone's profiles

use serde::{Deserialize, Serialize};
use std::fs;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub const PASSCODE_LENGTH: usize = 6;
const ROUNDS: u32 = 120_000;
const FREE_TRIES: u32 = 5;
const FIRST_WAIT_MS: i64 = 30_000;
const LONGEST_WAIT_MS: i64 = 15 * 60_000;
pub const PRIMARY: &str = "primary";

// a passcode as it's kept, never the digits, only a slow salted hash of them
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SaltedHash {
    pub salt: String,
    pub hash: String,
    pub rounds: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub created_at: i64,
    // a colour for the initials badge, picked when the profile is made
    #[serde(default)]
    pub tint: u32,
    #[serde(default)]
    pub passcode: Option<SaltedHash>,
    #[serde(default)]
    pub failed_tries: u32,
    #[serde(default)]
    pub locked_until: i64,
}

impl Profile {
    pub fn locked(&self) -> bool {
        self.passcode.is_some()
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Registry {
    pub active: String,
    pub profiles: Vec<Profile>,
}

// how a passcode try went
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Check {
    Right,
    Wrong { tries_left: u32 },
    Waiting { until_ms: i64 },
}

// the folder every profile lives under; env vars accept NATKI_* first with legacy MOCHY_* fallback
pub fn base_dir() -> PathBuf {
    let tour = std::env::var("NATKI_TOUR_DIR").is_ok() || std::env::var("MOCHY_TOUR_DIR").is_ok();
    let folder = if tour { "Natki-tour" } else { "Natki" };
    let custom_data_dir = std::env::var_os("NATKI_DATA_DIR").or_else(|| std::env::var_os("MOCHY_DATA_DIR"));
    if !tour && custom_data_dir.is_none() {
        ensure_legacy_migrated();
    }
    // android has no shared data folder, so the app hands over its own private one
    let root = custom_data_dir.map(PathBuf::from).or_else(dirs::data_dir);
    root.unwrap_or_else(|| PathBuf::from(".")).join(folder)
}

// run before instance::acquire or diag::init can create transient files under Natki/
fn ensure_legacy_migrated() {
    static MIGRATED: OnceLock<()> = OnceLock::new();
    MIGRATED.get_or_init(|| {
        let _ = migrate_legacy_default();
    });
}

// single-source migration entry point used both on first launch and by installer scripts (--migrate-legacy)
pub fn migrate_legacy_default() -> Result<Option<(PathBuf, PathBuf)>, String> {
    let custom = std::env::var_os("NATKI_TOUR_DIR").is_some()
        || std::env::var_os("MOCHY_TOUR_DIR").is_some()
        || std::env::var_os("NATKI_DATA_DIR").is_some()
        || std::env::var_os("MOCHY_DATA_DIR").is_some();
    if custom {
        return Ok(None);
    }
    let Some(root) = dirs::data_dir() else {
        return Ok(None);
    };
    let old = root.join("Mochy");
    let new = root.join("Natki");
    if !old.is_dir() || has_user_data(&new) {
        return Ok(None);
    }
    copy_dir_skip_transient(&old, &new)
        .map_err(|e| format!("failed to copy {} to {}: {e}", old.display(), new.display()))?;
    rewrite_migrated_json_paths(&old, &new);
    Ok(Some((old, new)))
}

fn has_user_data(dir: &Path) -> bool {
    const MARKERS: &[&str] = &[
        "Library.json",
        "library.json",
        "Link.json",
        "OfflineIndex.json",
        "SpotifySync.json",
        "AppleMusicSync.json",
    ];
    MARKERS.iter().any(|name| dir.join(name).is_file()) || dir.join("profiles").join("registry.json").is_file()
}

// non-destructive one-time copy from legacy Mochy data dir when Natki has no user data yet
pub fn migrate_legacy_dir_if_needed(old_dir: &Path, new_dir: &Path) -> bool {
    if !old_dir.is_dir() || has_user_data(new_dir) {
        return false;
    }
    if copy_dir_skip_transient(old_dir, new_dir).is_ok() {
        rewrite_migrated_json_paths(old_dir, new_dir);
        true
    } else {
        false
    }
}

fn rewrite_migrated_json_paths(old_dir: &Path, new_dir: &Path) {
    let mut targets = vec![new_dir.join("Library.json"), new_dir.join("OfflineIndex.json")];
    if let Ok(entries) = fs::read_dir(new_dir.join("profiles")) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                targets.push(p.join("Library.json"));
                targets.push(p.join("OfflineIndex.json"));
            }
        }
    }

    let old_native = old_dir.to_string_lossy().trim_end_matches(['/', '\\']).to_string();
    let new_native = new_dir.to_string_lossy().trim_end_matches(['/', '\\']).to_string();
    let old_slash = old_native.replace('\\', "/");
    let new_slash = new_native.replace('\\', "/");

    for path in targets {
        if !path.is_file() {
            continue;
        }
        let Ok(raw) = fs::read_to_string(&path) else {
            continue;
        };
        let Ok(mut value) = serde_json::from_str::<serde_json::Value>(&raw) else {
            continue;
        };
        if rewrite_json_value_paths(&mut value, &old_native, &new_native, &old_slash, &new_slash) {
            if let Ok(updated) = serde_json::to_string_pretty(&value) {
                let tmp = path.with_extension("json.tmp");
                let _ = fs::write(&tmp, updated).and_then(|_| fs::rename(&tmp, &path));
            }
        }
    }
}

fn replace_dir_prefix(s: &str, old_prefix: &str, new_prefix: &str) -> Option<String> {
    if old_prefix.is_empty() {
        return None;
    }
    let rest = s.strip_prefix(old_prefix)?;
    if rest.is_empty() || rest.starts_with('/') || rest.starts_with('\\') {
        Some(format!("{new_prefix}{rest}"))
    } else {
        None
    }
}

fn rewrite_json_value_paths(value: &mut serde_json::Value, old_native: &str, new_native: &str, old_slash: &str, new_slash: &str) -> bool {
    match value {
        serde_json::Value::String(s) => {
            if let Some(replaced) = replace_dir_prefix(s, old_native, new_native).or_else(|| replace_dir_prefix(s, old_slash, new_slash)) {
                *s = replaced;
                true
            } else {
                false
            }
        }
        serde_json::Value::Array(items) => {
            let mut changed = false;
            for item in items {
                changed |= rewrite_json_value_paths(item, old_native, new_native, old_slash, new_slash);
            }
            changed
        }
        serde_json::Value::Object(map) => {
            let mut changed = false;
            for v in map.values_mut() {
                changed |= rewrite_json_value_paths(v, old_native, new_native, old_slash, new_slash);
            }
            changed
        }
        _ => false,
    }
}

fn copy_dir_skip_transient(src: &Path, dst: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if matches!(
            name_str.as_ref(),
            "instance.lock" | "instance.addr" | "mochy.log" | "mochy.prev.log" | "natki.log" | "natki.prev.log"
        ) || name_str.ends_with(".tmp")
        {
            continue;
        }
        let from = entry.path();
        let to = dst.join(&name);
        if entry.file_type()?.is_dir() {
            copy_dir_skip_transient(&from, &to)?;
        } else if entry.file_type()?.is_file() {
            fs::copy(&from, &to)?;
        }
    }
    Ok(())
}

fn registry_path() -> PathBuf {
    base_dir().join("profiles").join("registry.json")
}

// where a profile's library, settings and link pairings live
pub fn data_dir(id: &str) -> PathBuf {
    if id == PRIMARY {
        base_dir()
    } else {
        base_dir().join("profiles").join(safe(id))
    }
}

fn safe(id: &str) -> String {
    id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect()
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

// the list, with the profile from before profiles existed as its first entry
pub fn load() -> Registry {
    let mut reg: Registry = fs::read_to_string(registry_path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
    if !reg.profiles.iter().any(|p| p.id == PRIMARY) {
        let name = whoami::realname().ok().and_then(|n| n.split_whitespace().next().map(str::to_string)).filter(|n| !n.is_empty()).unwrap_or_else(|| "You".into());
        reg.profiles.insert(0, Profile { id: PRIMARY.into(), name, created_at: now_ms(), tint: 0, passcode: None, failed_tries: 0, locked_until: 0 });
    }
    if !reg.profiles.iter().any(|p| p.id == reg.active) {
        reg.active = PRIMARY.into();
    }
    reg
}

pub fn save(reg: &Registry) -> Result<(), String> {
    let path = registry_path();
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|_| "Couldn't save the profiles.".to_string())?;
    }
    let json = serde_json::to_string_pretty(reg).map_err(|_| "Couldn't save the profiles.".to_string())?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, json).and_then(|_| fs::rename(&tmp, &path)).map_err(|_| "Couldn't save the profiles.".to_string())
}

// the folder the library opens, the active profile's
pub fn active_data_dir() -> PathBuf {
    let dir = data_dir(&load().active);
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn create(name: &str) -> Result<Profile, String> {
    let mut reg = load();
    let name = name.trim();
    if name.is_empty() {
        return Err("Give the profile a name first.".into());
    }
    if reg.profiles.len() >= 8 {
        return Err("That's as many profiles as one computer can hold.".into());
    }
    let id = uuid::Uuid::new_v4().to_string();
    let tint = [0xff5c8a, 0x5cc8ff, 0xffb85c, 0x7cdb8a, 0xb28cff, 0xff8a5c][reg.profiles.len() % 6];
    let profile = Profile { id, name: name.chars().take(32).collect(), created_at: now_ms(), tint, passcode: None, failed_tries: 0, locked_until: 0 };
    reg.profiles.push(profile.clone());
    save(&reg)?;
    let _ = fs::create_dir_all(data_dir(&profile.id));
    Ok(profile)
}

pub fn rename(id: &str, name: &str) -> Result<(), String> {
    let mut reg = load();
    let p = reg.profiles.iter_mut().find(|p| p.id == id).ok_or("That profile is gone.")?;
    let name = name.trim();
    if name.is_empty() {
        return Err("A profile needs a name.".into());
    }
    p.name = name.chars().take(32).collect();
    save(&reg)
}

// deletes a profile and everything in its folder, but the open one and the first one can't go
pub fn delete(id: &str) -> Result<(), String> {
    let mut reg = load();
    if id == reg.active {
        return Err("Switch to another profile before deleting this one.".into());
    }
    if id == PRIMARY {
        return Err("The first profile stays, since it holds this computer's original library.".into());
    }
    reg.profiles.retain(|p| p.id != id);
    save(&reg)?;
    let _ = fs::remove_dir_all(data_dir(id));
    Ok(())
}

// the profile to open on the next start
pub fn set_active(id: &str) -> Result<(), String> {
    let mut reg = load();
    if !reg.profiles.iter().any(|p| p.id == id) {
        return Err("That profile is gone.".into());
    }
    reg.active = id.to_string();
    save(&reg)
}

// sets or clears a passcode, slow on purpose so it runs off the ui thread
pub fn set_passcode(id: &str, passcode: Option<&str>) -> Result<(), String> {
    let hashed = match passcode {
        Some(code) => {
            if code.len() != PASSCODE_LENGTH || !code.chars().all(|c| c.is_ascii_digit()) {
                return Err("A passcode is six digits.".into());
            }
            Some(hash(code))
        }
        None => None,
    };
    let mut reg = load();
    let p = reg.profiles.iter_mut().find(|p| p.id == id).ok_or("That profile is gone.")?;
    p.passcode = hashed;
    p.failed_tries = 0;
    p.locked_until = 0;
    save(&reg)
}

// checks a passcode, counting wrong tries so a guesser has to wait longer and longer
pub fn check(id: &str, passcode: &str) -> Check {
    let mut reg = load();
    let Some(p) = reg.profiles.iter_mut().find(|p| p.id == id) else { return Check::Wrong { tries_left: 0 } };
    let now = now_ms();
    if p.locked_until > now {
        return Check::Waiting { until_ms: p.locked_until };
    }
    let Some(stored) = p.passcode.clone() else { return Check::Right };
    if matches(passcode, &stored) {
        p.failed_tries = 0;
        p.locked_until = 0;
        let _ = save(&reg);
        return Check::Right;
    }
    p.failed_tries += 1;
    let result = if p.failed_tries < FREE_TRIES {
        Check::Wrong { tries_left: FREE_TRIES - p.failed_tries }
    } else {
        // every wrong try past the free ones doubles the wait
        let over = (p.failed_tries - FREE_TRIES).min(5);
        let wait = (FIRST_WAIT_MS << over).min(LONGEST_WAIT_MS);
        p.locked_until = now + wait;
        Check::Waiting { until_ms: p.locked_until }
    };
    let _ = save(&reg);
    result
}

fn hash(secret: &str) -> SaltedHash {
    use ring::rand::SecureRandom;
    let mut salt = [0u8; 16];
    let _ = ring::rand::SystemRandom::new().fill(&mut salt);
    let mut out = [0u8; 32];
    ring::pbkdf2::derive(ring::pbkdf2::PBKDF2_HMAC_SHA256, NonZeroU32::new(ROUNDS).unwrap_or(NonZeroU32::MIN), &salt, secret.as_bytes(), &mut out);
    use base64::Engine;
    let b64 = base64::engine::general_purpose::STANDARD;
    SaltedHash { salt: b64.encode(salt), hash: b64.encode(out), rounds: ROUNDS }
}

fn matches(secret: &str, stored: &SaltedHash) -> bool {
    use base64::Engine;
    let b64 = base64::engine::general_purpose::STANDARD;
    let (Ok(salt), Ok(want)) = (b64.decode(&stored.salt), b64.decode(&stored.hash)) else { return false };
    let Some(rounds) = NonZeroU32::new(stored.rounds) else { return false };
    ring::pbkdf2::verify(ring::pbkdf2::PBKDF2_HMAC_SHA256, rounds, &salt, secret.as_bytes(), &want).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passcodes_are_hashed_and_checked() {
        let stored = hash("123456");
        assert_ne!(stored.hash, "123456");
        assert!(matches("123456", &stored));
        assert!(!matches("654321", &stored));
    }

    #[test]
    fn migrates_legacy_dir_non_destructively_and_skips_transient_files() {
        let root = std::env::temp_dir().join(format!("natki-migrate-test-{}", uuid::Uuid::new_v4()));
        let old = root.join("Mochy");
        let new = root.join("Natki");
        fs::create_dir_all(old.join("profiles")).unwrap();
        fs::write(old.join("library.json"), "{}").unwrap();
        fs::write(old.join("profiles").join("registry.json"), "{}").unwrap();
        fs::write(old.join("instance.lock"), "123").unwrap();
        fs::write(old.join("mochy.log"), "old log").unwrap();
        fs::write(old.join("partial.tmp"), "temp").unwrap();

        assert!(migrate_legacy_dir_if_needed(&old, &new));
        assert!(new.join("library.json").is_file());
        assert!(new.join("profiles").join("registry.json").is_file());
        assert!(!new.join("instance.lock").exists());
        assert!(!new.join("mochy.log").exists());
        assert!(!new.join("partial.tmp").exists());
        assert!(old.join("library.json").is_file(), "legacy dir must not be deleted");
        assert!(!migrate_legacy_dir_if_needed(&old, &new), "second run must be a no-op");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn migrates_when_target_dir_only_has_startup_lock_and_log() {
        let root = std::env::temp_dir().join(format!("natki-migrate-lock-test-{}", uuid::Uuid::new_v4()));
        let old = root.join("Mochy");
        let new = root.join("Natki");
        fs::create_dir_all(old.join("profiles")).unwrap();
        fs::write(old.join("Library.json"), "{}").unwrap();
        fs::write(old.join("profiles").join("registry.json"), r#"{"active":"primary","profiles":[]}"#).unwrap();
        fs::write(old.join("profile-avatar.jpg"), "img").unwrap();

        fs::create_dir_all(&new).unwrap();
        fs::write(new.join("instance.lock"), "").unwrap();
        fs::write(new.join("natki.log"), "boot").unwrap();

        assert!(migrate_legacy_dir_if_needed(&old, &new));
        assert!(new.join("Library.json").is_file());
        assert!(new.join("profiles").join("registry.json").is_file());
        assert!(new.join("profile-avatar.jpg").is_file());
        assert_eq!(fs::read_to_string(new.join("natki.log")).unwrap(), "boot");
        assert!(!migrate_legacy_dir_if_needed(&old, &new), "second run must be a no-op");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn rewrites_legacy_data_dir_paths_in_library_and_offline_index() {
        let root = std::env::temp_dir().join(format!("natki-migrate-paths-test-{}", uuid::Uuid::new_v4()));
        let old = root.join("Mochy");
        let new = root.join("Natki");
        let old_str = old.to_string_lossy().to_string();
        let new_str = new.to_string_lossy().to_string();
        fs::create_dir_all(old.join("profiles").join("guest-1")).unwrap();

        let library_json = serde_json::json!({
            "playlists": [
                { "cover": format!("{old_str}/playlist_covers/p1.jpg") }
            ],
            "savedCollections": [
                { "customCover": format!("{old_str}/playlist_covers/s1.jpg") }
            ],
            "settings": {
                "prefs": {
                    "profile": {
                        "avatarPath": format!("{old_str}/profile-avatar.jpg")
                    }
                }
            },
            "externalAvatar": "/tmp/other/avatar.png",
            "musicFile": "/home/user/Music/Mochy/Downloads/song.m4a",
            "similarPrefix": format!("{old_str}-extra/file.jpg")
        });
        let offline_json = serde_json::json!({
            "entries": [
                { "coverFile": format!("{old_str}/offline/covers/abc.jpg"), "path": "/home/user/Music/Mochy/Downloads/abc.m4a" }
            ]
        });
        let guest_library_json = serde_json::json!({
            "settings": {
                "prefs": {
                    "profile": {
                        "avatarPath": format!("{old_str}/profiles/guest-1/profile-avatar.png")
                    }
                }
            }
        });

        fs::write(old.join("Library.json"), serde_json::to_string(&library_json).unwrap()).unwrap();
        fs::write(old.join("OfflineIndex.json"), serde_json::to_string(&offline_json).unwrap()).unwrap();
        fs::write(old.join("profiles").join("guest-1").join("Library.json"), serde_json::to_string(&guest_library_json).unwrap()).unwrap();

        assert!(migrate_legacy_dir_if_needed(&old, &new));

        let migrated_lib: serde_json::Value = serde_json::from_str(&fs::read_to_string(new.join("Library.json")).unwrap()).unwrap();
        assert_eq!(migrated_lib["playlists"][0]["cover"], format!("{new_str}/playlist_covers/p1.jpg"));
        assert_eq!(migrated_lib["savedCollections"][0]["customCover"], format!("{new_str}/playlist_covers/s1.jpg"));
        assert_eq!(migrated_lib["settings"]["prefs"]["profile"]["avatarPath"], format!("{new_str}/profile-avatar.jpg"));
        assert_eq!(migrated_lib["externalAvatar"], "/tmp/other/avatar.png");
        assert_eq!(migrated_lib["musicFile"], "/home/user/Music/Mochy/Downloads/song.m4a");
        assert_eq!(migrated_lib["similarPrefix"], format!("{old_str}-extra/file.jpg"));

        let migrated_offline: serde_json::Value = serde_json::from_str(&fs::read_to_string(new.join("OfflineIndex.json")).unwrap()).unwrap();
        assert_eq!(migrated_offline["entries"][0]["coverFile"], format!("{new_str}/offline/covers/abc.jpg"));
        assert_eq!(migrated_offline["entries"][0]["path"], "/home/user/Music/Mochy/Downloads/abc.m4a");

        let migrated_guest: serde_json::Value = serde_json::from_str(&fs::read_to_string(new.join("profiles").join("guest-1").join("Library.json")).unwrap()).unwrap();
        assert_eq!(migrated_guest["settings"]["prefs"]["profile"]["avatarPath"], format!("{new_str}/profiles/guest-1/profile-avatar.png"));

        let _ = fs::remove_dir_all(&root);
    }
}
