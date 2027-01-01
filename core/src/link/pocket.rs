// the phone's half of a sync. it keeps nothing itself: the app hands in what the phone has and what it was told to remember, and stores both again in one go

use super::brake::{self, Loss, Removals};
use super::first::{FirstSync, LyricsText};
use super::marks::{Kind, Marks, Shelf, ShelfList};
use super::sync::{Card, Play, SyncAsk, SyncReply};
use crate::youtube::models::SongItem;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

// how long the first sync can be taken back
const UNDO_MS: i64 = 86_400_000;

// one thing done on the phone since the last sync
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deed {
    Unliked,
    PutIn,
    TakenOut,
    // renamed, moved around in, or made
    ListChanged,
    ListGoneHere,
    ListGoneEverywhere,
    OffsetChanged,
}

#[derive(Clone, Debug)]
pub struct Done {
    pub deed: Deed,
    pub list: String,
    pub song: String,
    pub at: i64,
}

#[derive(Clone, Debug, Default)]
pub struct Belongings {
    pub shelf: Shelf,
    pub songs: HashMap<String, SongItem>,
    // since the last sync, oldest first
    pub done: Vec<Done>,
    pub plays: Vec<Play>,
    pub lyrics: Vec<LyricsText>,
    pub card: Card,
}

// what has to change on the phone
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Brought {
    // playlists that go by the computer's id from now on, before anything below
    pub renamed: BTreeMap<String, String>,
    // liked since when, or not any more
    pub likes: Vec<(String, Option<i64>)>,
    // as it is now, or gone
    pub lists: Vec<(String, Option<ShelfList>)>,
    pub offsets: Vec<(String, i32)>,
    // other lyrics for a song, or none
    pub lyrics: Vec<(String, Option<LyricsText>)>,
    pub plays: Vec<Play>,
    pub gone_plays: Vec<(String, i64)>,
    pub songs: HashMap<String, SongItem>,
    pub card: Card,
    // the computer started over, so it has to hear everything once more
    pub again: bool,
}

// somebody has to say first whether all this should go, and until then neither library changes because of it
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hold {
    pub on_partner: bool,
    pub loss: Loss,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Pocket {
    me: String,
    partner: String,
    marks: Marks,
    // how much of the marks here the computer has heard
    told: u64,
    // the computer's own count, and how far into it this phone has heard
    epoch: String,
    heard: u64,
    plays_heard: u64,
    lyrics_heard: i64,
    // the lyrics both sides have, each with the time it had here
    lyrics: BTreeMap<String, i64>,
    photo_wanted: bool,
    synced_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    first: Option<FirstSync>,
}

impl Pocket {
    // what was remembered for another computer, or came here from another phone's backup, counts for nothing
    pub fn open(memory: Option<&str>, me: &str, partner: &str) -> Self {
        let kept: Option<Self> = memory.and_then(|text| serde_json::from_str(text).ok());
        kept.filter(|p| p.me == me && p.partner == partner).unwrap_or_else(|| Self { me: me.into(), partner: partner.into(), ..Self::default() })
    }

    pub fn memory(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    pub fn synced_at(&self) -> i64 {
        self.synced_at
    }

    // until when the first sync can be taken back, 0 when it can't
    pub fn undo_until(&self) -> i64 {
        self.first.as_ref().map_or(0, |f| f.at + UNDO_MS)
    }

    pub fn ask(&mut self, have: &Belongings, removals: Removals, now: i64) -> SyncAsk {
        let first = self.marks.is_off();
        if !first {
            self.replay(have, now);
        }
        let before = self.marks.epoch().to_string();
        self.marks.refresh(&have.shelf, &self.me, now);
        if !first && self.marks.epoch() != before {
            // something was lost here, and the computer has to tell it again
            self.epoch.clear();
        }
        let marks = self.marks.since(self.told, &self.partner);
        let liked_or_listed = marks.iter().filter(|m| m.alive && matches!(m.kind, Kind::Like | Kind::ListSong)).map(|m| &m.song);
        let named: HashSet<&String> = liked_or_listed.chain(have.plays.iter().map(|p| &p.song)).collect();
        let songs = named.into_iter().filter_map(|id| have.songs.get(id).cloned()).collect();
        let lyrics_since = if self.epoch.is_empty() { 0 } else { self.lyrics_heard };
        let photo = have.card.photo.clone().filter(|_| first || self.photo_wanted);
        SyncAsk {
            first: self.synced_at == 0,
            epoch: self.epoch.clone(),
            since: self.heard,
            plays_since: self.plays_heard,
            marks,
            songs,
            plays: have.plays.clone(),
            lyrics_since,
            lyrics: have.lyrics.iter().filter(|l| self.lyrics.get(&l.song) != Some(&l.at)).cloned().collect(),
            removals,
            card: Card { photo, ..have.card.clone() },
        }
    }

    // each thing carries the time it was done, however long ago the last sync was
    fn replay(&mut self, have: &Belongings, now: i64) {
        let mut changed: BTreeMap<&String, i64> = BTreeMap::new();
        for done in &have.done {
            let at = done.at.min(now);
            match done.deed {
                Deed::Unliked => self.marks.unliked(&done.song, at),
                Deed::PutIn => self.marks.put_in(&done.list, &done.song, at),
                Deed::TakenOut => self.marks.taken_out(&done.list, &done.song, at),
                Deed::ListChanged => {}
                Deed::ListGoneHere => self.marks.deleted_here(&done.list),
                Deed::ListGoneEverywhere => self.marks.deleted_everywhere(&done.list, at),
                Deed::OffsetChanged => {
                    let ms = have.shelf.offsets.iter().find(|(song, _)| *song == done.song).map_or(0, |(_, ms)| *ms);
                    self.marks.see_offset(&done.song, ms, at);
                }
            }
            if matches!(done.deed, Deed::PutIn | Deed::TakenOut | Deed::ListChanged) {
                changed.insert(&done.list, at);
            }
        }
        for list in &have.shelf.lists {
            if let Some(at) = changed.get(&list.id) {
                self.marks.see_list(list, *at);
            }
        }
    }

    pub fn take(&mut self, reply: SyncReply, have: &Belongings, removals: Removals, now: i64) -> Result<Brought, Hold> {
        if let Some(loss) = reply.held {
            return Err(Hold { on_partner: true, loss });
        }
        let mut before = have.shelf.clone();
        let mut renamed = BTreeMap::new();
        for (old, new) in reply.same_lists {
            if let Some(list) = before.lists.iter_mut().find(|l| l.id == old) {
                list.id = new.clone();
                self.marks.rename_list(&old, &new);
                renamed.insert(old, new);
            }
        }
        let mut songs: HashMap<String, SongItem> = reply.songs.into_iter().map(|s| (s.id.clone(), s)).collect();
        // a song this phone has keeps its own words here
        songs.extend(have.songs.iter().map(|(id, song)| (id.clone(), song.clone())));
        let said = self.marks.head();
        let turned = brake::take(&mut self.marks, reply.marks, &self.partner, removals, now).map_err(|loss| Hold { on_partner: false, loss })?;
        self.marks.forget_unknown(&turned, |id| songs.contains_key(id));

        let likes: Vec<_> = turned.likes.into_iter().filter(|(id, at)| at.is_none() || songs.contains_key(id)).collect();
        let lists: Vec<_> = turned.lists.into_iter().map(|id| (id.clone(), self.marks.list(&id))).collect();
        let ours: HashMap<&String, &LyricsText> = have.lyrics.iter().map(|l| (&l.song, l)).collect();
        let newer = |l: &LyricsText| ours.get(&l.song).is_none_or(|mine| l.at > mine.at && l.text != mine.text);
        let lyrics: Vec<_> = reply.lyrics.into_iter().filter(newer).collect();
        let plays: Vec<_> = reply.plays.into_iter().filter(|p| songs.contains_key(&p.song)).collect();

        self.lyrics = have.lyrics.iter().chain(&lyrics).map(|l| (l.song.clone(), l.at)).collect();
        if self.synced_at == 0 {
            let after = after(&before, &likes, &lists, &turned.offsets);
            let old_lyrics = lyrics.iter().map(|l| (l.song.clone(), ours.get(&l.song).map(|mine| (*mine).clone()))).collect();
            let plays = plays.iter().map(|p| (p.song.clone(), p.at)).collect();
            self.first = Some(FirstSync { at: now, open: false, before, after, plays, lyrics: old_lyrics });
        } else if self.undo_until() < now {
            self.first = None;
        }
        let again = !self.epoch.is_empty() && self.epoch != reply.epoch;
        self.told = match removals {
            _ if again => 0,
            // what was kept here has yet to be said there
            Removals::Keep => said,
            _ => self.marks.head(),
        };
        self.epoch = reply.epoch;
        self.heard = reply.head;
        self.plays_heard = reply.plays_head;
        self.lyrics_heard = reply.lyrics_head;
        self.photo_wanted = have.card.has_photo && !reply.card.has_photo;
        self.synced_at = now;
        Ok(Brought {
            renamed,
            likes,
            lists,
            offsets: turned.offsets,
            lyrics: lyrics.into_iter().map(|l| (l.song.clone(), Some(l))).collect(),
            plays,
            gone_plays: Vec::new(),
            songs,
            card: reply.card,
            again,
        })
    }

    // what takes the phone back to before the first sync, with everything done since
    pub fn undo(&self, have: &Belongings) -> Option<Brought> {
        let first = self.first.as_ref()?;
        let (now, target) = (&have.shelf, first.undone(&have.shelf));
        let wanted: HashMap<&String, i64> = target.likes.iter().map(|(s, at)| (s, *at)).collect();
        let here: HashMap<&String, i64> = now.likes.iter().map(|(s, at)| (s, *at)).collect();
        let mut likes: Vec<(String, Option<i64>)> = now.likes.iter().filter(|(s, _)| !wanted.contains_key(s)).map(|(s, _)| (s.clone(), None)).collect();
        likes.extend(target.likes.iter().filter(|(s, _)| !here.contains_key(s)).map(|(s, at)| (s.clone(), Some(*at))));
        let mut lists: Vec<(String, Option<ShelfList>)> = now.lists.iter().filter(|l| !target.lists.iter().any(|t| t.id == l.id)).map(|l| (l.id.clone(), None)).collect();
        lists.extend(target.lists.iter().filter(|t| !now.lists.contains(t)).map(|t| (t.id.clone(), Some(t.clone()))));
        let mut offsets: Vec<(String, i32)> = now.offsets.iter().filter(|(s, _)| !target.offsets.iter().any(|(t, _)| t == s)).map(|(s, _)| (s.clone(), 0)).collect();
        offsets.extend(target.offsets.iter().filter(|t| !now.offsets.contains(t)).cloned());
        // lyrics changed again since are someone's own work
        let untouched = |song: &String| have.lyrics.iter().find(|l| l.song == *song).is_some_and(|l| self.lyrics.get(song) == Some(&l.at));
        Some(Brought {
            likes,
            lists,
            offsets,
            lyrics: first.lyrics.iter().filter(|(song, _)| untouched(song)).cloned().collect(),
            gone_plays: first.plays.clone(),
            songs: have.songs.clone(),
            ..Brought::default()
        })
    }
}

fn after(before: &Shelf, likes: &[(String, Option<i64>)], lists: &[(String, Option<ShelfList>)], offsets: &[(String, i32)]) -> Shelf {
    let mut shelf = before.clone();
    let turned: HashSet<&String> = likes.iter().map(|(song, _)| song).collect();
    shelf.likes.retain(|(song, _)| !turned.contains(song));
    shelf.likes.extend(likes.iter().filter_map(|(song, at)| Some((song.clone(), (*at)?))));
    shelf.lists.retain(|l| !lists.iter().any(|(id, _)| *id == l.id));
    shelf.lists.extend(lists.iter().filter_map(|(_, list)| list.clone()));
    shelf.offsets.retain(|(song, _)| !offsets.iter().any(|(s, _)| s == song));
    shelf.offsets.extend(offsets.iter().filter(|(_, ms)| *ms != 0).cloned());
    shelf
}
