// what someone is signed in with, sealed on disk with a key the system's keyring holds, so a copied file gives nothing away
// without a keyring, or on the phone, which sets no key source, it's written as it is into a file only this user can read

use crate::storage::{self, LoadState, WriteOptions};
use base64::{engine::general_purpose::STANDARD, Engine};
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM, NONCE_LEN};
use ring::rand::{SecureRandom, SystemRandom};
use serde::{de::DeserializeOwned, Serialize};
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};
use std::io;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

pub const KEY_LEN: usize = 32;
pub type Key = [u8; KEY_LEN];
// gives the key, making one the first time. it may ask the user to unlock their keyring only when told so
pub type KeySource = fn(may_ask: bool) -> Option<Key>;

const SEALED: &str = "sealed:1:";

#[derive(Default)]
struct Keyring {
    source: OnceLock<KeySource>,
    state: Mutex<KeyState>,
}

#[derive(Default)]
struct KeyState {
    key: Option<Key>,
    // a source that said no isn't asked the same way again until the app restarts
    refused_quietly: bool,
    refused_asking: bool,
}

static KEYRING: OnceLock<Keyring> = OnceLock::new();

fn keyring() -> &'static Keyring {
    KEYRING.get_or_init(Keyring::default)
}

// has to come before the first store is opened
pub fn use_key_from(source: KeySource) {
    let _ = keyring().source.set(source);
}

impl Keyring {
    fn key(&self, may_ask: bool) -> Option<Key> {
        let source = self.source.get()?;
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if state.key.is_some() || state.refused_asking || (state.refused_quietly && !may_ask) {
            return state.key;
        }
        state.key = source(may_ask);
        if state.key.is_none() {
            state.refused_quietly = true;
            state.refused_asking = may_ask;
        }
        state.key
    }
}

// the label ties a sealed text to its file and field, so it can't be moved into another one
fn seal(key: &Key, label: &str, text: &str) -> Option<String> {
    let mut nonce = [0u8; NONCE_LEN];
    SystemRandom::new().fill(&mut nonce).ok()?;
    let mut body = text.as_bytes().to_vec();
    let lock = LessSafeKey::new(UnboundKey::new(&AES_256_GCM, key).ok()?);
    lock.seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::from(label.as_bytes()), &mut body).ok()?;
    Some(format!("{SEALED}{}", STANDARD.encode([&nonce[..], &body].concat())))
}

fn open(key: &Key, label: &str, sealed: &str) -> Option<String> {
    let mut raw = STANDARD.decode(sealed.strip_prefix(SEALED)?).ok()?;
    let (nonce, body) = raw.split_at_mut_checked(NONCE_LEN)?;
    let nonce = Nonce::try_assume_unique_for_key(nonce).ok()?;
    let lock = LessSafeKey::new(UnboundKey::new(&AES_256_GCM, key).ok()?);
    let plain = lock.open_in_place(nonce, Aad::from(label.as_bytes()), body).ok()?;
    String::from_utf8(plain.to_vec()).ok()
}

fn each_object(value: &mut Value, place: &str, visit: &mut impl FnMut(&str, &mut Map<String, Value>)) {
    match value {
        Value::Object(map) => {
            visit(place, map);
            for (name, child) in map.iter_mut() {
                each_object(child, &format!("{place}/{name}"), visit);
            }
        }
        Value::Array(items) => {
            for (i, child) in items.iter_mut().enumerate() {
                // by its id where it has one, or a list that loses an entry while the keyring is shut would hand its secret to the next
                let name = child.get("id").and_then(Value::as_str).map_or_else(|| i.to_string(), str::to_string);
                each_object(child, &format!("{place}/{name}"), visit);
            }
        }
        _ => {}
    }
}

fn filled<'a>(map: &'a Map<String, Value>, field: &str) -> Option<&'a str> {
    map.get(field).and_then(Value::as_str).filter(|text| !text.is_empty())
}

// a json store where some fields, named wherever in it they are, are sealed on disk and plain in memory
pub struct SealedFile {
    path: PathBuf,
    fields: &'static [&'static str],
    keyring: &'static Keyring,
    kept: Mutex<Kept>,
}

#[derive(Default)]
struct Kept {
    // sealed texts the key wasn't there for. they go back to disk untouched, so a keyring that stays shut once costs no sign-in
    unopened: HashMap<String, Map<String, Value>>,
    // where the file on disk has secrets, to notice when one is taken away
    places: HashSet<String>,
}

impl SealedFile {
    pub fn load<T: Serialize + DeserializeOwned + Default>(path: PathBuf, fields: &'static [&'static str]) -> (Self, T) {
        Self::load_with(keyring(), path, fields)
    }

    // as if the keyring gave this key, or stayed shut
    #[cfg(all(test, feature = "desktop"))]
    pub(crate) fn load_with_key<T: Serialize + DeserializeOwned + Default>(key: Option<Key>, path: PathBuf, fields: &'static [&'static str]) -> (Self, T) {
        let ring: &'static Keyring = Box::leak(Box::default());
        let _ = ring.source.set(|_| None);
        ring.state.lock().unwrap().key = key;
        Self::load_with(ring, path, fields)
    }

    fn load_with<T: Serialize + DeserializeOwned + Default>(keyring: &'static Keyring, path: PathBuf, fields: &'static [&'static str]) -> (Self, T) {
        let (data, state): (T, _) = storage::load_json(&path, storage::salvage);
        let file = Self { path, fields, keyring, kept: Mutex::default() };
        let Ok(mut tree) = serde_json::to_value(&data) else { return (file, data) };
        let mut kept = Kept::default();
        let (mut any_sealed, mut any_plain) = (false, false);
        each_object(&mut tree, "", &mut |place, map| {
            for field in fields {
                let Some(text) = filled(map, field).map(str::to_string) else { continue };
                kept.places.insert(place.to_string());
                if !text.starts_with(SEALED) {
                    any_plain = true;
                    continue;
                }
                any_sealed = true;
                match keyring.key(true).and_then(|key| open(&key, &file.label(field), &text)) {
                    Some(plain) => {
                        map.insert(field.to_string(), Value::String(plain));
                    }
                    None => {
                        map.remove(*field);
                        kept.unopened.entry(place.to_string()).or_default().insert(field.to_string(), Value::String(text));
                    }
                }
            }
        });
        let (copy_plain, copy_left_over) = file.look_at_backup(&kept.places);
        *file.kept.lock().unwrap_or_else(|e| e.into_inner()) = kept;
        let data = if any_sealed { serde_json::from_value(tree).unwrap_or_default() } else { data };
        // written by an older version, or left in the backup by one, and only touched when the file itself read fine
        let can_seal = (any_plain || copy_plain) && keyring.key(false).is_some();
        if state == LoadState::Clean && (can_seal || copy_left_over) {
            let _ = file.save(&data).and_then(|()| file.save(&data));
        }
        (file, data)
    }

    // whether the backup has a secret in the open, and whether it has one the file itself doesn't have anymore
    fn look_at_backup(&self, places: &HashSet<String>) -> (bool, bool) {
        let Some(mut tree) = std::fs::read(storage::backup_path(&self.path)).ok().and_then(|raw| serde_json::from_slice::<Value>(&raw).ok()) else {
            return (false, false);
        };
        let (mut plain, mut left_over) = (false, false);
        each_object(&mut tree, "", &mut |place, map| {
            for text in self.fields.iter().filter_map(|field| filled(map, field)) {
                plain |= !text.starts_with(SEALED);
                left_over |= !places.contains(place);
            }
        });
        (plain, left_over)
    }

    pub fn save<T: Serialize>(&self, value: &T) -> io::Result<()> {
        let mut tree = serde_json::to_value(value)?;
        let mut kept = self.kept.lock().unwrap_or_else(|e| e.into_inner());
        let mut still_unopened = HashMap::new();
        let mut places = HashSet::new();
        each_object(&mut tree, "", &mut |place, map| {
            let mut has_new = false;
            for field in self.fields {
                let Some(text) = filled(map, field).map(str::to_string) else { continue };
                has_new = true;
                if let Some(sealed) = self.keyring.key(false).and_then(|key| seal(&key, &self.label(field), &text)) {
                    map.insert(field.to_string(), Value::String(sealed));
                }
            }
            // signing in again replaces what couldn't be opened
            if let Some(sealed) = kept.unopened.remove(place).filter(|_| !has_new) {
                map.extend(sealed.clone());
                still_unopened.insert(place.to_string(), sealed);
                has_new = true;
            }
            if has_new {
                places.insert(place.to_string());
            }
        });
        let took_one_away = kept.places.iter().any(|place| !places.contains(place));
        kept.unopened = still_unopened;
        kept.places = places;
        storage::write_json(&self.path, &tree, WriteOptions::PRIVATE_BACKED_UP)?;
        // signing out means the backup next to it forgets too
        if took_one_away {
            storage::write_json(&self.path, &tree, WriteOptions::PRIVATE_BACKED_UP)?;
        }
        Ok(())
    }

    fn label(&self, field: &str) -> String {
        format!("{}/{field}", self.path.file_name().unwrap_or_default().to_string_lossy())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;
    use std::fs;

    const FIELDS: &[&str] = &["cookie", "password"];

    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    struct Store {
        #[serde(default)]
        cookie: Option<String>,
        #[serde(default)]
        songs: u32,
        #[serde(default)]
        servers: HashMap<String, Server>,
        #[serde(default)]
        devices: Vec<Device>,
    }

    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    struct Device {
        id: String,
        #[serde(default)]
        password: String,
    }

    #[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
    struct Server {
        #[serde(default, skip_serializing_if = "String::is_empty")]
        password: String,
    }

    fn ring_with(source: Option<KeySource>) -> &'static Keyring {
        let ring = Box::leak(Box::<Keyring>::default());
        if let Some(source) = source {
            let _ = ring.source.set(source);
        }
        ring
    }

    fn unlocked() -> &'static Keyring {
        ring_with(Some(|_| Some([7; KEY_LEN])))
    }

    fn file(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("natki-secrets-{tag}-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        dir.join("Store.json")
    }

    fn signed_in() -> Store {
        let servers = HashMap::from([("a".to_string(), Server { password: "hunter2".into() })]);
        Store { cookie: Some("SAPISID=abc".into()), songs: 3, servers, devices: Vec::new() }
    }

    fn on_disk(path: &std::path::Path) -> String {
        fs::read_to_string(path).unwrap_or_default() + &fs::read_to_string(storage::backup_path(path)).unwrap_or_default()
    }

    fn tidy(path: &std::path::Path) {
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn a_text_opens_only_with_its_key_and_label() {
        let sealed = seal(&[1; KEY_LEN], "a/cookie", "SAPISID=ü").unwrap();
        assert!(!sealed.contains("SAPISID"));
        assert_ne!(sealed, seal(&[1; KEY_LEN], "a/cookie", "SAPISID=ü").unwrap());
        assert_eq!(open(&[1; KEY_LEN], "a/cookie", &sealed).as_deref(), Some("SAPISID=ü"));
        assert_eq!(open(&[2; KEY_LEN], "a/cookie", &sealed), None);
        assert_eq!(open(&[1; KEY_LEN], "b/cookie", &sealed), None);
        assert_eq!(open(&[1; KEY_LEN], "a/cookie", "sealed:1:AAAA"), None);
    }

    #[test]
    fn an_older_file_and_its_backup_are_sealed_when_opened() {
        let path = file("upgrade");
        storage::write_json(&path, &signed_in(), WriteOptions::PRIVATE_BACKED_UP).unwrap();
        storage::write_json(&path, &signed_in(), WriteOptions::PRIVATE_BACKED_UP).unwrap();
        assert!(on_disk(&path).contains("SAPISID"));

        let (_, data) = SealedFile::load_with::<Store>(unlocked(), path.clone(), FIELDS);
        assert_eq!(data, signed_in());
        let raw = on_disk(&path);
        assert!(!raw.contains("SAPISID") && !raw.contains("hunter2") && raw.contains(SEALED));
        assert_eq!(SealedFile::load_with::<Store>(unlocked(), path.clone(), FIELDS).1, signed_in());
        tidy(&path);
    }

    #[test]
    fn without_a_keyring_everything_works_as_before() {
        for source in [None, Some((|_| None) as KeySource)] {
            let path = file("plain");
            let (store, _) = SealedFile::load_with::<Store>(ring_with(source), path.clone(), FIELDS);
            store.save(&signed_in()).unwrap();
            assert!(on_disk(&path).contains("SAPISID"));
            assert_eq!(SealedFile::load_with::<Store>(ring_with(source), path.clone(), FIELDS).1, signed_in());
            tidy(&path);
        }
    }

    #[test]
    fn a_keyring_that_stays_shut_once_costs_no_sign_in() {
        let path = file("shut");
        SealedFile::load_with::<Store>(unlocked(), path.clone(), FIELDS).0.save(&signed_in()).unwrap();

        let (store, mut data) = SealedFile::load_with::<Store>(ring_with(Some(|_| None)), path.clone(), FIELDS);
        assert_eq!((data.cookie.clone(), data.songs), (None, 3));
        data.songs = 4;
        store.save(&data).unwrap();
        store.save(&data).unwrap();

        let (_, back) = SealedFile::load_with::<Store>(unlocked(), path.clone(), FIELDS);
        assert_eq!(back, Store { songs: 4, ..signed_in() });
        tidy(&path);
    }

    #[test]
    fn a_list_changed_while_shut_keeps_each_secret_with_its_owner() {
        let path = file("list");
        let device = |id: &str| Device { id: id.into(), password: format!("key of {id}") };
        let three = Store { devices: vec![device("a"), device("b"), device("c")], ..Store::default() };
        SealedFile::load_with::<Store>(unlocked(), path.clone(), FIELDS).0.save(&three).unwrap();

        let (store, mut data) = SealedFile::load_with::<Store>(ring_with(Some(|_| None)), path.clone(), FIELDS);
        assert!(data.devices.iter().all(|d| d.password.is_empty()));
        data.devices.remove(0);
        data.devices.reverse();
        store.save(&data).unwrap();

        let (_, back) = SealedFile::load_with::<Store>(unlocked(), path.clone(), FIELDS);
        assert_eq!(back.devices, [device("c"), device("b")]);
        tidy(&path);
    }

    #[test]
    fn signing_in_again_replaces_what_could_not_be_opened() {
        let path = file("again");
        SealedFile::load_with::<Store>(unlocked(), path.clone(), FIELDS).0.save(&signed_in()).unwrap();
        let other: KeySource = |_| Some([9; KEY_LEN]);
        let (store, mut data) = SealedFile::load_with::<Store>(ring_with(Some(other)), path.clone(), FIELDS);
        assert_eq!(data.cookie, None);
        data.cookie = Some("SAPISID=new".into());
        store.save(&data).unwrap();
        let (_, back) = SealedFile::load_with::<Store>(ring_with(Some(other)), path.clone(), FIELDS);
        assert_eq!(back.cookie.as_deref(), Some("SAPISID=new"));
        tidy(&path);
    }

    #[test]
    fn signing_out_leaves_nothing_in_the_backup() {
        let path = file("out");
        let (store, _) = SealedFile::load_with::<Store>(ring_with(None), path.clone(), FIELDS);
        store.save(&signed_in()).unwrap();
        store.save(&Store { songs: 3, ..Store::default() }).unwrap();
        assert!(!on_disk(&path).contains("SAPISID"));
        assert!(!on_disk(&path).contains("hunter2"));

        // and what an older version left behind goes the next time the store is opened
        fs::write(storage::backup_path(&path), serde_json::to_vec(&signed_in()).unwrap()).unwrap();
        let (_, data) = SealedFile::load_with::<Store>(ring_with(None), path.clone(), FIELDS);
        assert_eq!(data.songs, 3);
        assert!(!on_disk(&path).contains("SAPISID"));
        tidy(&path);
    }

    #[test]
    fn a_shut_keyring_is_asked_once_each_way() {
        static ASKED: Mutex<Vec<bool>> = Mutex::new(Vec::new());
        let ring = ring_with(Some(|may_ask| {
            ASKED.lock().unwrap().push(may_ask);
            None
        }));
        for may_ask in [false, false, true, true, false] {
            assert_eq!(ring.key(may_ask), None);
        }
        assert_eq!(*ASKED.lock().unwrap(), [false, true]);
    }
}
