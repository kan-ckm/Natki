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
    // android has no shared data folder, so the app hands over its own private one
    let root = std::env::var_os("NATKI_DATA_DIR")
        .or_else(|| std::env::var_os("MOCHY_DATA_DIR"))
        .map(PathBuf::from)
        .or_else(dirs::data_dir);
    root.unwrap_or_else(|| PathBuf::from(".")).join(folder)
}

// non-destructive one-time copy from legacy Mochy data dir when Natki doesn't exist yet
pub fn migrate_legacy_dir_if_needed(old_dir: &Path, new_dir: &Path) -> bool {
    if new_dir.exists() || !old_dir.is_dir() {
        return false;
    }
    copy_dir_skip_transient(old_dir, new_dir).is_ok()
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

// the folder the library opens, the active profile's (migrating legacy Mochy data once if needed)
pub fn active_data_dir() -> PathBuf {
    static MIGRATED: OnceLock<()> = OnceLock::new();
    MIGRATED.get_or_init(|| {
        let custom_dir = std::env::var_os("NATKI_DATA_DIR").is_some()
            || std::env::var_os("MOCHY_DATA_DIR").is_some()
            || std::env::var_os("NATKI_TOUR_DIR").is_some()
            || std::env::var_os("MOCHY_TOUR_DIR").is_some();
        if !custom_dir {
            if let Some(root) = dirs::data_dir() {
                let _ = migrate_legacy_dir_if_needed(&root.join("Mochy"), &root.join("Natki"));
            }
        }
    });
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
}
