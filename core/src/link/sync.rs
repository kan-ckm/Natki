// one sync in one call: the phone says what's new there and how far it has heard, and the answer is what it hasn't

use super::brake::{Loss, Removals};
use super::first::LyricsText;
use super::marks::Mark;
use super::seal;
use crate::youtube::models::SongItem;
use base64::Engine;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{Read, Write};

pub const PATH: &str = "/sync";
pub const UNDO_PATH: &str = "/sync/undo";
pub const COVERS_PATH: &str = "/sync/covers";
// accounts at other services, asked once the library is in step, since it is playlists of both that they speak of
pub const ACCOUNTS_PATH: &str = "/sync/accounts";
const LABEL: &[u8] = b"natki-sync-v1";
// far more than any library, and a stop for something that only unpacks into more
const MAX_PLAIN: u64 = 64 << 20;

// a song heard, when it started and for how long in milliseconds, 0 when nobody measured
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Play {
    #[serde(rename = "s")]
    pub song: String,
    pub at: i64,
    #[serde(default)]
    pub ms: i64,
}

// who is listening, told only so that a device without a name or a picture gets one
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Card {
    pub name: String,
    pub has_photo: bool,
    // in base64, only when the other side is without one
    #[serde(skip_serializing_if = "Option::is_none")]
    pub photo: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SyncAsk {
    // these two libraries never met before, as far as the phone knows
    pub first: bool,
    // the run of marks the counts below belong to, and another one there means they count for nothing
    pub epoch: String,
    pub since: u64,
    pub plays_since: u64,
    pub marks: Vec<Mark>,
    // what the songs above are, for a side that never met them
    pub songs: Vec<SongItem>,
    pub plays: Vec<Play>,
    // the computer's time up to which its lyrics are known
    pub lyrics_since: i64,
    pub lyrics: Vec<LyricsText>,
    // what the listener said about things that were taken away in numbers, on either side
    pub removals: Removals,
    pub card: Card,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SyncReply {
    // this much would go here, so nothing was taken over yet and the rest of the answer is empty
    #[serde(skip_serializing_if = "Option::is_none")]
    pub held: Option<Loss>,
    pub epoch: String,
    pub head: u64,
    pub plays_head: u64,
    // the phone's playlists that were here already under another id, to be renamed before the marks go in
    pub same_lists: BTreeMap<String, String>,
    pub marks: Vec<Mark>,
    pub songs: Vec<SongItem>,
    pub plays: Vec<Play>,
    pub lyrics_head: i64,
    pub lyrics: Vec<LyricsText>,
    pub card: Card,
}

// which picture the phone has for each playlist, asked on its own so that no picture can hold up the library
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CoversAsk {
    // the playlist, and the tag its picture came with or nothing
    pub have: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CoversReply {
    // only those that are others now
    pub covers: Vec<Cover>,
    // these filled one answer, and the next call brings the rest
    pub more: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Cover {
    pub list: String,
    pub tag: String,
    // in base64, or nothing when the playlist goes back to its songs' covers
    pub picture: String,
}

impl Cover {
    pub fn bytes(&self) -> Vec<u8> {
        base64::engine::general_purpose::STANDARD.decode(&self.picture).unwrap_or_default()
    }
}

pub fn lock_ask(key: &str, ask: &impl Serialize) -> Option<Vec<u8>> {
    pack(key, b"ask", ask)
}

pub fn open_ask<T: DeserializeOwned>(key: &str, body: &[u8]) -> Option<T> {
    unpack(key, b"ask", body)
}

// an answer only opens for the question it was given to, so an old one can't be played back
pub fn lock_reply(key: &str, ask: &[u8], reply: &impl Serialize) -> Option<Vec<u8>> {
    pack(key, ask.get(..seal::NONCE)?, reply)
}

pub fn open_reply<T: DeserializeOwned>(key: &str, ask: &[u8], body: &[u8]) -> Option<T> {
    unpack(key, ask.get(..seal::NONCE)?, body)
}

fn pack(key: &str, about: &[u8], value: &impl Serialize) -> Option<Vec<u8>> {
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    gz.write_all(&serde_json::to_vec(value).ok()?).ok()?;
    seal::seal(key, LABEL, about, &gz.finish().ok()?)
}

fn unpack<T: DeserializeOwned>(key: &str, about: &[u8], body: &[u8]) -> Option<T> {
    let mut plain = Vec::new();
    flate2::read::GzDecoder::new(seal::open(key, LABEL, about, body)?.as_slice()).take(MAX_PLAIN).read_to_end(&mut plain).ok()?;
    serde_json::from_slice(&plain).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_right_key_and_question_open_an_answer() {
        let ask = lock_ask("key", &SyncAsk { since: 7, ..SyncAsk::default() }).unwrap();
        assert_eq!(open_ask::<SyncAsk>("key", &ask).unwrap().since, 7);
        assert!(open_ask::<SyncAsk>("other", &ask).is_none());
        let reply = lock_reply("key", &ask, &SyncReply { head: 9, ..SyncReply::default() }).unwrap();
        assert_eq!(open_reply::<SyncReply>("key", &ask, &reply).unwrap().head, 9);
        let later = lock_ask("key", &SyncAsk::default()).unwrap();
        assert!(open_reply::<SyncReply>("key", &later, &reply).is_none());
        assert!(open_ask::<SyncAsk>("key", &reply).is_none());
        let mut touched = ask.clone();
        *touched.last_mut().unwrap() ^= 1;
        assert!(open_ask::<SyncAsk>("key", &touched).is_none());
        assert!(open_ask::<SyncAsk>("key", &[]).is_none());
    }
}
