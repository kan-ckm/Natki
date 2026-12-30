// the one place files of the user's own data are written and read back, so a crash, a full disk or a damaged file never costs them that data

use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{json, Map, Value};
use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

// windows refuses to touch a file an antivirus or indexer has open for a moment
const RETRY_BACKOFF_MS: [u64; 3] = [25, 50, 100];

#[derive(Clone, Copy, Debug, Default)]
pub struct WriteOptions {
    // readable by this user only, for tokens and pairing keys
    pub private: bool,
    // keeps the version being replaced next to it as `.bak`
    pub keep_backup: bool,
}

impl WriteOptions {
    pub const PLAIN: Self = Self { private: false, keep_backup: false };
    pub const BACKED_UP: Self = Self { private: false, keep_backup: true };
    pub const PRIVATE: Self = Self { private: true, keep_backup: false };
    pub const PRIVATE_BACKED_UP: Self = Self { private: true, keep_backup: true };
}

// how reading a store went, which decides what the user is told and whether saving is safe
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadState {
    // nothing was ever saved here
    Missing,
    Clean,
    // some entries didn't fit this version and were left out, with the whole original kept at `original`
    Salvaged { original: PathBuf },
    // the file was damaged or gone, so the last good copy took its place
    FromBackup,
    // damaged with no copy to fall back on, and the damaged file is kept at `original`
    Lost { original: PathBuf },
    // there is a file but it can't be read or set aside, so writing would destroy the only copy
    Blocked,
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(suffix);
    path.with_file_name(name)
}

pub fn backup_path(path: &Path) -> PathBuf {
    with_suffix(path, ".bak")
}

fn with_retries<T>(mut attempt: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let mut result = attempt();
    for wait_ms in RETRY_BACKOFF_MS {
        match &result {
            Err(e) if e.kind() != ErrorKind::NotFound => {
                std::thread::sleep(Duration::from_millis(wait_ms));
                result = attempt();
            }
            _ => break,
        }
    }
    result
}

fn create(path: &Path, private: bool) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    if private {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        let file = options.mode(0o600).open(path)?;
        // mode only counts for a new file, and an interrupted write may have left one behind
        file.set_permissions(fs::Permissions::from_mode(0o600))?;
        return Ok(file);
    }
    #[cfg(not(unix))]
    let _ = private;
    options.open(path)
}

// a hard link costs nothing however big the store is, and file systems without them get a real copy
fn refresh_backup(path: &Path) {
    let staged = with_suffix(path, ".bak.tmp");
    let _ = fs::remove_file(&staged);
    if fs::hard_link(path, &staged).is_ok() || fs::copy(path, &staged).is_ok() {
        let _ = fs::rename(&staged, backup_path(path));
    }
}

// swaps the new contents in as a whole, so a reader or a power cut sees either the old file or the new one
pub fn write_atomic(path: &Path, bytes: &[u8], options: WriteOptions) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = with_suffix(path, ".tmp");
    let written = create(&tmp, options.private)
        .and_then(|mut file| {
            file.write_all(bytes)?;
            // without this the rename can reach the disk before the contents do
            file.sync_all()
        })
        .and_then(|_| {
            if options.keep_backup && path.exists() {
                refresh_backup(path);
            }
            with_retries(|| fs::rename(&tmp, path))
        });
    if written.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    written
}

pub fn write_json<T: Serialize + ?Sized>(path: &Path, value: &T, options: WriteOptions) -> io::Result<()> {
    write_atomic(path, &serde_json::to_vec(value)?, options)
}

// keeps every part of a store that still makes sense, dropping single entries rather than the list or map they're in
pub fn salvage<T: DeserializeOwned + Serialize + Default>(raw: &Value) -> Option<T> {
    let fields = raw.as_object()?;
    let defaults = serde_json::to_value(T::default()).ok()?;
    let fits = |key: &str, value: Value| serde_json::from_value::<T>(overlay(&defaults, key, value)).is_ok();
    let mut kept = defaults.as_object().cloned().unwrap_or_default();
    for (key, value) in fields {
        if fits(key, value.clone()) {
            kept.insert(key.clone(), value.clone());
            continue;
        }
        match value {
            Value::Array(items) => {
                let good = items.iter().filter(|item| fits(key, json!([item]))).cloned().collect();
                kept.insert(key.clone(), Value::Array(good));
            }
            Value::Object(entries) => {
                let base = defaults.get(key).and_then(Value::as_object).cloned().unwrap_or_default();
                let mut good = base.clone();
                for (name, entry) in entries {
                    let mut probe = base.clone();
                    probe.insert(name.clone(), entry.clone());
                    if fits(key, Value::Object(probe)) {
                        good.insert(name.clone(), entry.clone());
                    }
                }
                kept.insert(key.clone(), Value::Object(good));
            }
            _ => {}
        }
    }
    serde_json::from_value(Value::Object(kept)).ok()
}

fn overlay(defaults: &Value, key: &str, value: Value) -> Value {
    let mut all: Map<String, Value> = defaults.as_object().cloned().unwrap_or_default();
    all.insert(key.to_string(), value);
    Value::Object(all)
}

// a name of its own each time, so a second accident can't overwrite what the first one left to recover
fn aside_path(path: &Path) -> PathBuf {
    with_suffix(path, &format!(".corrupt-{}", chrono::Utc::now().timestamp_millis()))
}

fn load_backup<T: DeserializeOwned>(path: &Path, recover: impl Fn(&Value) -> Option<T>) -> Option<T> {
    let raw = fs::read(backup_path(path)).ok()?;
    serde_json::from_slice(&raw).ok().or_else(|| recover(&serde_json::from_slice(&raw).ok()?))
}

// reads a store strictly, then entry by entry, then from its `.bak`, and never leaves the only copy of anything to be overwritten
pub fn load_json<T: DeserializeOwned + Default>(path: &Path, recover: impl Fn(&Value) -> Option<T>) -> (T, LoadState) {
    let raw = match with_retries(|| fs::read(path)) {
        Ok(raw) => raw,
        Err(e) if e.kind() == ErrorKind::NotFound => {
            return match load_backup(path, recover) {
                Some(data) => (data, LoadState::FromBackup),
                None => (T::default(), LoadState::Missing),
            };
        }
        Err(_) => return (load_backup(path, recover).unwrap_or_default(), LoadState::Blocked),
    };
    if let Ok(data) = serde_json::from_slice(&raw) {
        return (data, LoadState::Clean);
    }
    let original = aside_path(path);
    if let Some(data) = serde_json::from_slice::<Value>(&raw).ok().and_then(|v| recover(&v)) {
        // the file stays where it is too, since it's still the best copy until the next save
        return match fs::copy(path, &original) {
            Ok(_) => (data, LoadState::Salvaged { original }),
            Err(_) => (data, LoadState::Blocked),
        };
    }
    // moved rather than copied, or the next save would push it over the good `.bak`
    let moved = with_retries(|| fs::rename(path, &original)).is_ok();
    match (load_backup(path, recover), moved) {
        (Some(data), true) => (data, LoadState::FromBackup),
        (None, true) => (T::default(), LoadState::Lost { original }),
        (data, false) => (data.unwrap_or_default(), LoadState::Blocked),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;
    use std::collections::HashMap;

    #[derive(Debug, Serialize, Deserialize, PartialEq)]
    struct Settings {
        loud: bool,
        name: String,
    }

    impl Default for Settings {
        fn default() -> Self {
            Self { loud: true, name: "default".into() }
        }
    }

    #[derive(Debug, Default, Serialize, Deserialize, PartialEq)]
    struct Store {
        #[serde(default)]
        counts: HashMap<String, u32>,
        #[serde(default)]
        list: Vec<u32>,
        #[serde(default)]
        settings: Settings,
        #[serde(flatten)]
        extra: HashMap<String, Value>,
    }

    fn temp_file(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("natki-storage-{tag}-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        dir.join("Store.json")
    }

    fn cleanup(path: &Path) {
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    fn load(path: &Path) -> (Store, LoadState) {
        load_json(path, salvage)
    }

    fn with_list(list: Vec<u32>) -> Store {
        Store { list, ..Store::default() }
    }

    #[test]
    fn backup_always_holds_the_version_before() {
        let path = temp_file("backup");
        for n in 1..=3 {
            write_json(&path, &with_list(vec![n]), WriteOptions::BACKED_UP).unwrap();
        }
        assert_eq!(load(&path), (with_list(vec![3]), LoadState::Clean));
        let bak: Store = serde_json::from_slice(&fs::read(backup_path(&path)).unwrap()).unwrap();
        assert_eq!(bak.list, vec![2]);
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 2, "no temp files stay behind");
        cleanup(&path);
    }

    #[test]
    fn truncated_file_comes_back_from_backup_and_survives_the_next_saves() {
        let path = temp_file("truncated");
        write_json(&path, &with_list(vec![1]), WriteOptions::BACKED_UP).unwrap();
        write_json(&path, &with_list(vec![1, 2]), WriteOptions::BACKED_UP).unwrap();
        fs::write(&path, b"{\"list\":[1,2").unwrap();

        let (data, state) = load(&path);
        assert_eq!((data.list.clone(), state), (vec![1], LoadState::FromBackup));
        // until something is saved, a second start finds the same good copy
        assert_eq!(load(&path).1, LoadState::FromBackup);
        write_json(&path, &data, WriteOptions::BACKED_UP).unwrap();
        assert_eq!(load(&path), (with_list(vec![1]), LoadState::Clean));
        cleanup(&path);
    }

    #[test]
    fn damaged_file_without_backup_is_kept() {
        let path = temp_file("lost");
        fs::write(&path, b"\xff\xfenot json").unwrap();
        let (data, state) = load(&path);
        assert_eq!(data, Store::default());
        let LoadState::Lost { original } = state else { panic!("expected the file to be set aside") };
        write_json(&path, &data, WriteOptions::BACKED_UP).unwrap();
        assert_eq!(fs::read(original).unwrap(), b"\xff\xfenot json");
        cleanup(&path);
    }

    #[test]
    fn one_bad_entry_never_costs_the_rest() {
        let path = temp_file("salvage");
        let raw = r#"{"counts":{"a":1,"b":"new kind"},"list":[1,"x",3],"settings":{"loud":"very","name":"mine"},"future":7}"#;
        fs::write(&path, raw).unwrap();
        let (data, state) = load(&path);
        assert_eq!(data.counts, HashMap::from([("a".to_string(), 1)]));
        assert_eq!(data.list, vec![1, 3]);
        assert_eq!(data.settings, Settings { loud: true, name: "mine".into() });
        assert_eq!(data.extra["future"], 7);
        let LoadState::Salvaged { original } = state else { panic!("expected a salvaged store") };
        assert_eq!(fs::read_to_string(original).unwrap(), raw);
        cleanup(&path);
    }

    #[test]
    fn missing_is_not_an_error_and_unreadable_blocks_saving() {
        let path = temp_file("blocked");
        assert_eq!(load(&path).1, LoadState::Missing);
        // a folder in the file's place is something no user can lose data from, yet reading it fails the same way
        fs::create_dir_all(&path).unwrap();
        assert_eq!(load(&path).1, LoadState::Blocked);
        cleanup(&path);
    }

    #[cfg(unix)]
    #[test]
    fn private_files_are_never_readable_by_others() {
        use std::os::unix::fs::PermissionsExt;
        let path = temp_file("private");
        fs::write(with_suffix(&path, ".tmp"), b"left over").unwrap();
        for _ in 0..2 {
            write_json(&path, &Store::default(), WriteOptions::PRIVATE_BACKED_UP).unwrap();
        }
        for file in [path.clone(), backup_path(&path)] {
            assert_eq!(fs::metadata(file).unwrap().permissions().mode() & 0o777, 0o600);
        }
        cleanup(&path);
    }
}
