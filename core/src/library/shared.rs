// keeping this library and a paired phone's the same one: likes, playlists, lyrics offsets and plays

use super::*;
use crate::link::marks::{weave, Kind, Shelf, ShelfList, Turned};
use crate::link::sync::{Play, SyncAsk, SyncReply};
use std::collections::BTreeMap;

// a first sync brings this much listening over
const PLAYS_BACK_MS: i64 = 365 * DAY_MS;
// a play with no time yet may be the song that's on
const STILL_ON_MS: i64 = 3_600_000;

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
    pub(super) fn add_plays(&mut self, plays: impl IntoIterator<Item = (String, i64, i64)>) -> usize {
        let mut have: HashSet<(String, i64)> = self.events.iter().map(|e| (e.song_id.clone(), e.played_at)).collect();
        let before = have.len();
        for (id, at, play_time) in plays {
            let Some(entry) = self.songs.get_mut(&id) else { continue };
            if !have.insert((id.clone(), at)) {
                continue;
            }
            entry.play_count += 1;
            entry.last_played_at = entry.last_played_at.max(Some(at));
            self.events.push(PlayEvent { song_id: id, played_at: at, play_time });
        }
        self.events.sort_by_key(|e| e.played_at);
        if self.events.len() > MAX_EVENTS {
            let drop = self.events.len() - MAX_EVENTS;
            self.events.drain(..drop);
        }
        have.len() - before
    }

    // makes the library what the marks say, and gives back the covers nothing uses any more
    fn take_over(&mut self, turned: Turned) -> Vec<String> {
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
        let mut covers = Vec::new();
        for id in turned.lists {
            let at = self.playlists.iter().position(|p| p.id == id);
            match (self.marks.list(&id), at) {
                (Some(list), Some(at)) => {
                    let songs = weave(&self.playlists[at].song_ids, &list.songs, |id| !self.is_shared(id));
                    let here = &mut self.playlists[at];
                    here.name = list.name;
                    here.song_ids = songs;
                }
                (Some(list), None) => self.playlists.push(LocalPlaylist {
                    id,
                    name: list.name,
                    created_at: list.created_at,
                    song_ids: list.songs,
                    is_pinned: true,
                    cover: None,
                    description: None,
                    source: None,
                    extra: HashMap::new(),
                }),
                (None, Some(at)) => {
                    covers.extend(self.playlists.remove(at).cover);
                    prune_playlist_from_folders(self, &id);
                }
                (None, None) => {}
            }
        }
        covers
    }
}

impl Library {
    // a phone's side of a sync taken in, and what it hasn't heard yet; none when the library file can't be read and what's here isn't the library
    pub async fn sync_with_phone(&self, me: &str, phone: &str, ask: SyncAsk) -> Option<(SyncReply, bool)> {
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
        let turned = store.marks.take(ask.marks, phone, now);
        let unknown: Vec<String> = {
            let listed = turned.lists.iter().filter_map(|id| store.marks.list(id)).flat_map(|l| l.songs);
            let liked = turned.likes.iter().filter(|(_, at)| at.is_some()).map(|(id, _)| id.clone());
            liked.chain(listed).filter(|id| !store.songs.contains_key(id)).collect()
        };
        for id in unknown {
            store.marks.forget_song(&id);
        }
        let mut changed = turned != Turned::default();
        let covers = store.take_over(turned);
        let heard: HashSet<(String, i64)> = ask.plays.iter().map(|p| (p.song.clone(), p.at)).collect();
        changed |= store.add_plays(ask.plays.into_iter().map(|p| (p.song, p.at.min(now), p.ms))) > 0;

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
        let reply = SyncReply { epoch: store.marks.epoch().into(), head: store.marks.head(), plays_head: store.journal_seq, same_lists, marks, songs, plays };
        self.save(&store).await;
        drop(store);
        for cover in covers {
            self.remove_managed_cover(Some(&cover));
        }
        Some((reply, changed))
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
