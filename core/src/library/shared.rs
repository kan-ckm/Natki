// keeping this library and a paired phone's the same one: likes, playlists, lyrics offsets and plays

use super::*;
use crate::link::brake;
use crate::link::first::{FirstSync, LyricsText};
use crate::link::marks::{weave, Kind, Shelf, ShelfList, Turned};
use crate::link::sync::{Play, SyncAsk, SyncReply};
use crate::offline;
use std::collections::BTreeMap;

// how each phone's first sync can be taken back
const FIRST_SYNCS: &str = "Link.first-syncs.json";

// a first sync brings this much listening over
const PLAYS_BACK_MS: i64 = 365 * DAY_MS;
// a play with no time yet may be the song that's on
const STILL_ON_MS: i64 = 3_600_000;

#[derive(Default)]
pub struct PhoneSynced {
    // nothing else here counts when it was held back
    pub reply: SyncReply,
    // whether the library or the lyrics here are others now
    pub library: bool,
    // likes or playlists among it, which someone looking at the screen would notice
    pub lists: bool,
    pub lyrics: bool,
}

// the newer lyrics win, and what there was goes along in case someone wants it back
fn take_lyrics(dir: &Path, incoming: Vec<LyricsText>, now: i64) -> Vec<(String, Option<LyricsText>)> {
    let mut taken = Vec::new();
    for theirs in incoming {
        let song = theirs.song;
        let old = offline::load_lyrics(dir, &song).map(|text| LyricsText { song: song.clone(), text, at: offline::lyrics_mtime_ms(dir, &song).unwrap_or(0) });
        if old.as_ref().is_some_and(|o| o.text == theirs.text) {
            continue;
        }
        if matches!(offline::save_lyrics_if_newer(dir, &song, &theirs.text, theirs.at.min(now)), Ok(true)) {
            taken.push((song, old));
        }
    }
    taken
}

impl StoreData {
    // a song that plays from a file or another server means nothing on a phone
    fn is_shared(&self, id: &str) -> bool {
        self.songs.get(id).is_some_and(|s| s.item.source.is_none())
    }

    fn shelf_list(&self, list: &LocalPlaylist) -> ShelfList {
        let mut seen = HashSet::new();
        ShelfList {
            id: list.id.clone(),
            name: list.name.clone(),
            created_at: list.created_at,
            songs: list.song_ids.iter().filter(|id| self.is_shared(id) && seen.insert(id.as_str())).cloned().collect(),
        }
    }

    fn shelf(&self) -> Shelf {
        Shelf {
            likes: self.songs.values().filter(|s| s.item.source.is_none()).filter_map(|s| Some((s.id.clone(), s.liked_at?))).collect(),
            lists: self.playlists.iter().map(|p| self.shelf_list(p)).collect(),
            offsets: self.lyrics_offsets.iter().filter(|(id, _)| !self.songs.contains_key(*id) || self.is_shared(id)).map(|(id, ms)| (id.clone(), *ms)).collect(),
        }
    }

    // called after a playlist was changed, so the change carries the time it was made
    pub(super) fn mark_list(&mut self, id: &str) {
        if self.marks.is_off() {
            return;
        }
        if let Some(list) = self.playlists.iter().find(|p| p.id == id).map(|p| self.shelf_list(p)) {
            self.marks.see_list(&list, Library::now_ms());
        }
    }

    // plays from elsewhere, each counted once
    pub(super) fn add_plays(&mut self, plays: impl IntoIterator<Item = (String, i64, i64)>) -> Vec<(String, i64)> {
        let mut have: HashSet<(String, i64)> = self.events.iter().map(|e| (e.song_id.clone(), e.played_at)).collect();
        let mut added = Vec::new();
        for (id, at, play_time) in plays {
            let Some(entry) = self.songs.get_mut(&id) else { continue };
            if !have.insert((id.clone(), at)) {
                continue;
            }
            entry.play_count += 1;
            entry.last_played_at = entry.last_played_at.max(Some(at));
            added.push((id.clone(), at));
            self.events.push(PlayEvent { song_id: id, played_at: at, play_time });
        }
        self.events.sort_by_key(|e| e.played_at);
        if self.events.len() > MAX_EVENTS {
            let drop = self.events.len() - MAX_EVENTS;
            self.events.drain(..drop);
        }
        added
    }

    fn drop_plays(&mut self, plays: &HashSet<(String, i64)>) {
        let (gone, kept): (Vec<PlayEvent>, Vec<PlayEvent>) = std::mem::take(&mut self.events).into_iter().partition(|e| plays.contains(&(e.song_id.clone(), e.played_at)));
        self.events = kept;
        for event in gone {
            let last = self.events.iter().rev().find(|e| e.song_id == event.song_id).map(|e| e.played_at);
            if let Some(entry) = self.songs.get_mut(&event.song_id) {
                entry.play_count = entry.play_count.saturating_sub(1);
                entry.last_played_at = last;
            }
        }
    }

    // the same the other way round, for a library that goes back to what it was
    fn become_shelf(&mut self, target: Shelf) -> Vec<LocalPlaylist> {
        let now = self.shelf();
        let liked: HashMap<String, i64> = target.likes.into_iter().collect();
        let mut turned = Turned { likes: now.likes.iter().filter(|(id, _)| !liked.contains_key(id)).map(|(id, _)| (id.clone(), None)).collect(), ..Turned::default() };
        let was: HashSet<&String> = now.likes.iter().map(|(id, _)| id).collect();
        turned.likes.extend(liked.iter().filter(|(id, _)| !was.contains(id)).map(|(id, at)| (id.clone(), Some(*at))));
        turned.offsets = now.offsets.iter().filter(|(id, _)| !target.offsets.iter().any(|(t, _)| t == id)).map(|(id, _)| (id.clone(), 0)).collect();
        turned.offsets.extend(target.offsets);
        let mut lists: HashMap<String, Option<ShelfList>> = now.lists.into_iter().map(|l| (l.id, None)).collect();
        lists.extend(target.lists.into_iter().map(|l| (l.id.clone(), Some(l))));
        // one that only files of this computer are left in is someone's own by now
        for (id, list) in lists.iter_mut().filter(|(_, list)| list.is_none()) {
            let here = self.playlists.iter().find(|p| p.id == *id);
            *list = here.filter(|p| p.song_ids.iter().any(|s| !self.is_shared(s))).map(|p| ShelfList { songs: Vec::new(), ..self.shelf_list(p) });
        }
        self.take_over(turned, lists)
    }

    // makes the library what the marks say, and gives back the playlists that went
    pub(super) fn take_over(&mut self, turned: Turned, lists: HashMap<String, Option<ShelfList>>) -> Vec<LocalPlaylist> {
        for (id, liked_at) in turned.likes {
            let Some(entry) = self.songs.get_mut(&id) else { continue };
            entry.liked_at = liked_at;
            let placed = self.liked_order.iter().position(|s| *s == id);
            match (liked_at, placed) {
                (Some(_), None) if !self.liked_order.is_empty() => self.liked_order.insert(0, id),
                (None, Some(at)) => {
                    self.liked_order.remove(at);
                }
                _ => {}
            }
        }
        for (id, ms) in turned.offsets {
            match ms {
                0 => self.lyrics_offsets.remove(&id),
                _ => self.lyrics_offsets.insert(id, ms),
            };
        }
        let mut gone = Vec::new();
        for (id, list) in lists {
            let at = self.playlists.iter().position(|p| p.id == id);
            match (list, at) {
                (Some(list), at) => {
                    let at = at.unwrap_or_else(|| {
                        // one that was here before has its picture and its own files still
                        let back = self.take_deleted(&id).unwrap_or_else(|| LocalPlaylist::empty(&id, list.created_at));
                        self.playlists.push(back);
                        self.playlists.len() - 1
                    });
                    let songs = weave(&self.playlists[at].song_ids, &list.songs, |id| !self.is_shared(id));
                    let here = &mut self.playlists[at];
                    here.name = list.name;
                    here.song_ids = songs;
                }
                (None, Some(at)) => {
                    gone.push(self.playlists.remove(at));
                    prune_playlist_from_folders(self, &id);
                }
                (None, None) => {}
            }
        }
        gone
    }
}

impl Library {
    // a phone's side of a sync taken in, and what it hasn't heard yet; none when the library file can't be read and what's here isn't the library
    pub async fn sync_with_phone(&self, me: &str, phone: &str, ask: SyncAsk) -> Option<PhoneSynced> {
        let mut store = self.data.write().await;
        if self.disk().blocked {
            return None;
        }
        if store.marks.is_off() {
            let _ = storage::write_json(&self.path.with_file_name("Library.before-sync.json"), &*store, WriteOptions::PRIVATE);
        }
        let now = Self::now_ms();
        let shelf = store.shelf();
        store.marks.refresh(&shelf, me, now);
        // how far the phone has heard means nothing when the marks here started over
        let (since, plays_since) = if ask.epoch == store.marks.epoch() { (ask.since, ask.plays_since) } else { (0, 0) };

        let told: HashSet<String> = ask.songs.iter().map(|s| s.id.clone()).collect();
        for song in ask.songs {
            // a song known here is described better here, the phone only keeps its artists as one line
            if !store.songs.contains_key(&song.id) {
                Self::upsert_song(&mut store, &SongItem { source: None, ..song });
            }
        }
        let same_lists = store.marks.find_twins(&ask.marks);
        let turned = match brake::take(&mut store.marks, ask.marks, phone, ask.removals, now) {
            Ok(turned) => turned,
            Err(loss) => return Some(PhoneSynced { reply: SyncReply { held: Some(loss), ..SyncReply::default() }, ..PhoneSynced::default() }),
        };
        let StoreData { marks, songs, .. } = &mut *store;
        marks.forget_unknown(&turned, |id| songs.contains_key(id));
        let moved = turned != Turned::default();
        let mut changed = moved;
        let lists = turned.lists.iter().map(|id| (id.clone(), store.marks.list(id))).collect();
        let gone = store.take_over(turned, lists);
        let unused = store.keep_deleted(gone, now);
        let dir = self.data_dir();
        let taken_lyrics = take_lyrics(&dir, ask.lyrics, now);
        let told_lyrics: HashSet<&String> = taken_lyrics.iter().map(|(song, _)| song).collect();
        let listed = offline::list_lyrics(&dir);
        let lyrics_head = listed.iter().map(|(_, at)| *at).fold(ask.lyrics_since, i64::max);
        let fresh = listed.into_iter().filter(|(id, at)| *at > ask.lyrics_since && !told_lyrics.contains(id) && (store.is_shared(id) || !store.songs.contains_key(id)));
        let lyrics: Vec<LyricsText> = fresh.filter_map(|(song, at)| Some(LyricsText { text: offline::load_lyrics(&dir, &song)?, song, at })).collect();
        let heard: HashSet<(String, i64)> = ask.plays.iter().map(|p| (p.song.clone(), p.at)).collect();
        let added = store.add_plays(ask.plays.into_iter().map(|p| (p.song, p.at.min(now), p.ms)));
        changed |= !added.is_empty();
        let has_lyrics = !taken_lyrics.is_empty();
        let after = if ask.first { store.shelf() } else { Shelf::default() };
        self.note_first_sync(phone, ask.first, FirstSync { at: now, open: true, before: shelf, after, plays: added, lyrics: taken_lyrics });

        let marks = store.marks.since(since, phone);
        let plays: Vec<Play> = if plays_since == 0 {
            let fits = |e: &&PlayEvent| e.played_at > now - PLAYS_BACK_MS && (e.play_time > 0 || e.played_at < now - STILL_ON_MS) && store.is_shared(&e.song_id);
            let all = store.events.iter().filter(fits).map(|e| Play { song: e.song_id.clone(), at: e.played_at, ms: e.play_time });
            all.filter(|p| !heard.contains(&(p.song.clone(), p.at))).collect()
        } else {
            let own = store.journal.iter().filter(|e| e.seq > plays_since && e.kind == "play" && store.is_shared(&e.song_id));
            own.map(|e| Play { song: e.song_id.clone(), at: e.at, ms: e.play_time }).collect()
        };
        let named = marks.iter().filter(|m| m.alive && matches!(m.kind, Kind::Like | Kind::ListSong)).map(|m| &m.song);
        let songs: BTreeMap<&String, SongItem> = named
            .chain(plays.iter().map(|p| &p.song))
            .filter(|id| !told.contains(*id))
            .filter_map(|id| Some((id, store.songs.get(id)?.item.clone())))
            .collect();
        let songs = songs.into_values().collect();
        let reply = SyncReply { epoch: store.marks.epoch().into(), head: store.marks.head(), plays_head: store.journal_seq, same_lists, marks, songs, plays, lyrics_head, lyrics, ..SyncReply::default() };
        self.save(&store).await;
        drop(store);
        self.remove_covers(unused);
        Some(PhoneSynced { reply, library: changed, lists: moved, lyrics: has_lyrics })
    }

    fn first_syncs(&self) -> HashMap<String, FirstSync> {
        storage::load_json(&self.path.with_file_name(FIRST_SYNCS), |_| None).0
    }

    fn keep_first_syncs(&self, all: &HashMap<String, FirstSync>) {
        let _ = storage::write_json(&self.path.with_file_name(FIRST_SYNCS), all, WriteOptions::PRIVATE);
    }

    fn note_first_sync(&self, phone: &str, is_first: bool, now: FirstSync) {
        let mut all = self.first_syncs();
        match (is_first, all.remove(phone)) {
            (false, None) => return,
            (false, Some(known)) if !known.open => return,
            (false, Some(known)) => all.insert(phone.to_string(), FirstSync { open: false, ..known }),
            // the phone never got the answer, and the library from before that first try is the one to go back to
            (true, Some(known)) if known.open => {
                let plays = known.plays.into_iter().chain(now.plays).collect();
                let lyrics = known.lyrics.into_iter().chain(now.lyrics).collect();
                all.insert(phone.to_string(), FirstSync { before: known.before, plays, lyrics, ..now })
            }
            (true, _) => all.insert(phone.to_string(), now),
        };
        self.keep_first_syncs(&all);
    }

    pub async fn forget_first_sync(&self, phone: &str) {
        let _held = self.data.write().await;
        let mut all = self.first_syncs();
        if all.remove(phone).is_some() {
            self.keep_first_syncs(&all);
        }
    }

    // takes back what a phone's first sync brought, none when the library can't be read. nothing to take back is fine too, the phone may ask twice
    pub async fn undo_first_sync(&self, phone: &str) -> Option<()> {
        let mut store = self.data.write().await;
        if self.disk().blocked {
            return None;
        }
        let mut all = self.first_syncs();
        let Some(first) = all.remove(phone) else { return Some(()) };
        let target = first.undone(&store.shelf());
        // the other device has them still, so there is nothing to keep
        let unused = store.become_shelf(target).into_iter().filter_map(|p| p.cover).collect();
        let plays: HashSet<(String, i64)> = first.plays.into_iter().collect();
        store.drop_plays(&plays);
        // the marks tell of a library that isn't there any more, and the next sync starts like a first one
        store.marks = Default::default();
        self.save(&store).await;
        drop(store);
        let dir = self.data_dir();
        for (song, old) in first.lyrics {
            match old {
                Some(old) => drop(offline::save_lyrics(&dir, &song, &old.text)),
                None => drop(offline::remove_lyrics(&dir, &song)),
            }
        }
        self.remove_covers(unused);
        self.keep_first_syncs(&all);
        Some(())
    }

    // no phone is left to keep anything for
    pub async fn stop_sharing(&self) {
        let mut store = self.data.write().await;
        if !store.marks.is_off() {
            store.marks = Default::default();
            self.save(&store).await;
        }
    }
}
