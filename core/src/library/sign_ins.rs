// the sign-ins people keep in settings, moved out of Library.json into a sealed file of their own
// the library opens before the keyring does and is written all day long, so it can't be the sealed one itself

use super::{AppSettings, Library};
use crate::secrets::SealedFile;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::path::Path;

pub(super) const FILE: &str = "SettingsSecrets.json";
const SEALED_FIELDS: &[&str] = &["text"];
// where in the preferences each one is
const SECRET_PREFS: [&str; 4] =
    ["/integrations/lastfm/secret", "/integrations/lastfm/session", "/integrations/listenbrainz/token", "/network/proxyPass"];

// an object each, so signing out of one is noticed whatever the others do
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Secret {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    text: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Kept {
    // by its place in the preferences. an empty one is there but couldn't be opened this time
    #[serde(default)]
    secrets: BTreeMap<String, Secret>,
}

pub(super) struct SignIns {
    file: SealedFile,
    kept: Kept,
    unsaved: bool,
}

impl SignIns {
    fn open(data_dir: &Path) -> Self {
        let (file, kept) = SealedFile::load(data_dir.join(FILE), SEALED_FIELDS);
        Self { file, kept, unsaved: false }
    }

    fn fill_in(&self, prefs: &mut Value) {
        for (place, secret) in &self.kept.secrets {
            if !secret.text.is_empty() && read(prefs, place).is_none() {
                write(prefs, place, &secret.text);
            }
        }
    }

    // false when they couldn't be saved here, so they have to stay where they were
    fn put_away(&mut self, prefs: &mut Value) -> bool {
        let mut next = Kept::default();
        for place in SECRET_PREFS {
            match take(prefs, place) {
                Some(text) => next.secrets.insert(place.to_string(), Secret { text }),
                None => match self.kept.secrets.get(place) {
                    Some(unopened) if unopened.text.is_empty() => next.secrets.insert(place.to_string(), unopened.clone()),
                    _ => None,
                },
            };
        }
        if self.unsaved || next != self.kept {
            self.unsaved = self.file.save(&next).is_err();
            self.kept = next;
        }
        !self.unsaved
    }
}

fn read<'a>(prefs: &'a Value, place: &str) -> Option<&'a str> {
    prefs.pointer(place).and_then(Value::as_str).filter(|text| !text.is_empty())
}

fn take(prefs: &mut Value, place: &str) -> Option<String> {
    let (parent, name) = place.rsplit_once('/')?;
    match prefs.pointer_mut(parent)?.as_object_mut()?.remove(name)? {
        Value::String(text) => Some(text).filter(|text| !text.is_empty()),
        _ => None,
    }
}

fn write(prefs: &mut Value, place: &str, text: &str) {
    let mut at = prefs;
    for name in place.split('/').skip(1) {
        if !at.is_object() {
            *at = Value::Object(Map::new());
        }
        at = &mut at[name];
    }
    *at = Value::String(text.to_string());
}

impl Library {
    // comes after the keyring is set up. sign-ins an older version left in the library move over the first time
    pub async fn open_sign_ins(&self) {
        let mut store = self.data.write().await;
        *self.sign_ins() = Some(SignIns::open(&self.data_dir()));
        if !SECRET_PREFS.iter().any(|place| read(&store.settings.prefs, place).is_some()) {
            return;
        }
        store.settings = self.without_sign_ins(self.with_sign_ins(&store.settings));
        // the second time takes them out of the backup next to it too
        self.save(&store).await;
        self.save(&store).await;
    }

    fn sign_ins(&self) -> std::sync::MutexGuard<'_, Option<SignIns>> {
        self.sign_ins.lock().unwrap_or_else(|e| e.into_inner())
    }

    // the settings as the app uses them
    pub(super) fn with_sign_ins(&self, settings: &AppSettings) -> AppSettings {
        let mut whole = settings.clone();
        if let Some(sign_ins) = self.sign_ins().as_ref() {
            sign_ins.fill_in(&mut whole.prefs);
        }
        whole
    }

    // the settings as the library's file keeps them, once the sign-ins are safe in theirs
    pub(super) fn without_sign_ins(&self, settings: AppSettings) -> AppSettings {
        let mut bare = settings.clone();
        let away = self.sign_ins().as_mut().is_some_and(|sign_ins| sign_ins.put_away(&mut bare.prefs));
        if away { bare } else { settings }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secrets::KEY_LEN;
    use serde_json::json;

    fn open_with(key: Option<[u8; KEY_LEN]>, dir: &Path) -> SignIns {
        let (file, kept) = SealedFile::load_with_key(key, dir.join(FILE), SEALED_FIELDS);
        SignIns { file, kept, unsaved: false }
    }

    #[test]
    fn a_shut_keyring_costs_no_sign_in_even_when_another_one_changes() {
        let dir = std::env::temp_dir().join(format!("natki-shut-{}", uuid::Uuid::new_v4()));
        let key = Some([7; KEY_LEN]);
        let mut prefs = json!({ "integrations": { "lastfm": { "session": "LFM" }, "listenbrainz": { "token": "LB" } } });
        assert!(open_with(key, &dir).put_away(&mut prefs));
        let raw = std::fs::read_to_string(dir.join(FILE)).unwrap();
        assert!(!raw.contains("LFM") && !raw.contains("\"LB\""));

        let mut shut = open_with(None, &dir);
        let mut prefs = json!({});
        shut.fill_in(&mut prefs);
        assert_eq!(prefs, json!({}));
        write(&mut prefs, "/network/proxyPass", "typed now");
        assert!(shut.put_away(&mut prefs));

        let mut back = json!({});
        open_with(key, &dir).fill_in(&mut back);
        assert_eq!(back, json!({ "integrations": { "lastfm": { "session": "LFM" }, "listenbrainz": { "token": "LB" } }, "network": { "proxyPass": "typed now" } }));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
