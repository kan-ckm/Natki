// one sync in one call: the phone says what's new there and how far it has heard, and the answer is what it hasn't

use super::first::LyricsText;
use super::marks::Mark;
use super::seal;
use crate::youtube::models::SongItem;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{Read, Write};

pub const PATH: &str = "/sync";
pub const UNDO_PATH: &str = "/sync/undo";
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
    pub card: Card,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SyncReply {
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

pub fn lock_ask(key: &str, ask: &SyncAsk) -> Option<Vec<u8>> {
    pack(key, b"ask", ask)
}

pub fn open_ask(key: &str, body: &[u8]) -> Option<SyncAsk> {
    unpack(key, b"ask", body)
}

// an answer only opens for the question it was given to, so an old one can't be played back
pub fn lock_reply(key: &str, ask: &[u8], reply: &SyncReply) -> Option<Vec<u8>> {
    pack(key, ask.get(..seal::NONCE)?, reply)
}

pub fn open_reply(key: &str, ask: &[u8], body: &[u8]) -> Option<SyncReply> {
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
        assert_eq!(open_ask("key", &ask).unwrap().since, 7);
        assert!(open_ask("other", &ask).is_none());
        let reply = lock_reply("key", &ask, &SyncReply { head: 9, ..SyncReply::default() }).unwrap();
        assert_eq!(open_reply("key", &ask, &reply).unwrap().head, 9);
        let later = lock_ask("key", &SyncAsk::default()).unwrap();
        assert!(open_reply("key", &later, &reply).is_none());
        assert!(open_ask("key", &reply).is_none());
        let mut touched = ask.clone();
        *touched.last_mut().unwrap() ^= 1;
        assert!(open_ask("key", &touched).is_none());
        assert!(open_ask("key", &[]).is_none());
    }
}
