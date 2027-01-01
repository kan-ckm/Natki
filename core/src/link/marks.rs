// what makes two libraries one: the last word said about each like, playlist, song in a playlist and lyrics offset, kept with when it was said
// a thing with no mark is a thing nobody said anything about, never one that was taken away

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ops::Bound;

// a playlist that's gone is remembered this long, for a device that stays away
const GONE_KEPT_MS: i64 = 365 * 86_400_000;
// two playlists with the same name are the same one from this much in common
const TWIN_PERCENT: usize = 80;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Like,
    // the playlist itself, its value is when it was made
    List,
    ListName,
    ListSong,
    // song ids one per line
    ListOrder,
    // milliseconds, positive shows lyrics earlier
    Offset,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mark {
    #[serde(rename = "k")]
    pub kind: Kind,
    #[serde(rename = "l", default, skip_serializing_if = "String::is_empty")]
    pub list: String,
    #[serde(rename = "s", default, skip_serializing_if = "String::is_empty")]
    pub song: String,
    #[serde(rename = "on")]
    pub alive: bool,
    #[serde(rename = "v", default, skip_serializing_if = "String::is_empty")]
    pub value: String,
    pub at: i64,
    // who said it, only to settle two words said in the same millisecond the same way everywhere
    pub by: String,
    // its place in this device's own count, which another device asks to hear on from
    #[serde(rename = "q", default, skip_serializing_if = "is_zero")]
    seq: u64,
    // the device it was heard from, which needn't be told again
    #[serde(rename = "f", default, skip_serializing_if = "String::is_empty")]
    from: String,
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

type Key = (Kind, String, String);

impl Mark {
    fn key(&self) -> Key {
        (self.kind, self.list.clone(), self.song.clone())
    }

    // every part counts, so whichever way two marks meet the same one is left
    fn beats(&self, other: &Mark) -> bool {
        (self.at, &self.by, self.alive, &self.value) > (other.at, &other.by, other.alive, &other.value)
    }
}

// a library as it stands, in the only terms a sync knows
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Shelf {
    pub likes: Vec<(String, i64)>,
    pub lists: Vec<ShelfList>,
    pub offsets: Vec<(String, i32)>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ShelfList {
    pub id: String,
    pub name: String,
    pub created_at: i64,
    pub songs: Vec<String>,
}

// what a sync changed here, for the library to take over
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Turned {
    // liked since when, or not liked any more
    pub likes: Vec<(String, Option<i64>)>,
    pub lists: BTreeSet<String>,
    pub offsets: Vec<(String, i32)>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Marks {
    // new whenever marks were lost, so the other side knows to tell everything again; empty until a phone is paired
    #[serde(default)]
    epoch: String,
    #[serde(default)]
    me: String,
    #[serde(default)]
    seq: u64,
    #[serde(default, with = "rows")]
    rows: BTreeMap<Key, Mark>,
    // another device's playlists that are one of the playlists here
    #[serde(default)]
    aliases: BTreeMap<String, String>,
    // playlists deleted on this device alone
    #[serde(default)]
    skipped: BTreeSet<String>,
}

mod rows {
    use super::{Key, Mark};
    use serde::{Deserialize, Deserializer, Serializer};
    use std::collections::BTreeMap;

    pub fn serialize<S: Serializer>(rows: &BTreeMap<Key, Mark>, s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(rows.values())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<BTreeMap<Key, Mark>, D::Error> {
        Ok(Vec::<Mark>::deserialize(d)?.into_iter().map(|m| (m.key(), m)).collect())
    }
}

impl Marks {
    // nothing is kept until there's a device to keep it for
    pub fn is_off(&self) -> bool {
        self.epoch.is_empty()
    }

    pub fn epoch(&self) -> &str {
        &self.epoch
    }

    pub fn head(&self) -> u64 {
        self.seq
    }

    // brings the marks up to the library as it stands: what's there without a mark gets one, and what has one but isn't there was lost, not taken away, so it's asked for again
    pub fn refresh(&mut self, shelf: &Shelf, me: &str, now: i64) {
        let first = self.is_off();
        if first {
            self.epoch = uuid::Uuid::new_v4().to_string();
            self.me = short(me);
        }
        self.forget_old(now);
        for (song, at) in &shelf.likes {
            match self.rows.get(&(Kind::Like, String::new(), song.clone())) {
                Some(m) if m.alive => {}
                Some(m) => {
                    let at = if *at > m.at { (*at).min(now) } else { now };
                    self.say(Kind::Like, "", song, true, "", at);
                }
                None => self.say(Kind::Like, "", song, true, "", (*at).min(now)),
            }
        }
        for list in &shelf.lists {
            self.see_list(list, if first { list.created_at.min(now) } else { now });
        }
        for (song, ms) in &shelf.offsets {
            self.see_offset(song, *ms, if first { 0 } else { now });
        }
        if self.drop_lost(shelf) {
            self.epoch = uuid::Uuid::new_v4().to_string();
        }
    }

    // one playlist as it stands after something was added, renamed or moved; what was taken out is said by gone
    pub fn see_list(&mut self, list: &ShelfList, now: i64) {
        if self.is_off() {
            return;
        }
        // deleted here alone before, and back among the others now
        self.skipped.remove(&list.id);
        // a playlist seen for the first time was filled when it was made, which any later word about it beats
        let fresh = self.get(Kind::List, &list.id, "").is_none();
        let at = if fresh { list.created_at.min(now) } else { now };
        let back = !fresh && !self.shows(&list.id);
        if fresh || back {
            self.say(Kind::List, &list.id, "", true, &list.created_at.to_string(), at);
        }
        if self.get(Kind::ListName, &list.id, "").map(|m| m.value.as_str()) != Some(list.name.as_str()) {
            self.say(Kind::ListName, &list.id, "", true, &list.name, at);
        }
        for song in &list.songs {
            if !self.get(Kind::ListSong, &list.id, song).is_some_and(|m| m.alive) {
                self.say(Kind::ListSong, &list.id, song, true, "", at);
            }
        }
        let here: HashSet<&str> = list.songs.iter().map(String::as_str).collect();
        // one that comes back after it was deleted comes back as it is, not with what it once had
        if back {
            for song in self.songs_of(&list.id).iter().filter(|s| !here.contains(s.as_str())) {
                self.taken_out(&list.id, song, at);
            }
        }
        let known: Vec<String> = self.songs_of(&list.id).into_iter().filter(|s| here.contains(s.as_str())).collect();
        if known != list.songs {
            self.say(Kind::ListOrder, &list.id, "", true, &list.songs.join("\n"), at);
        }
    }

    pub fn see_offset(&mut self, song: &str, ms: i32, now: i64) {
        if self.is_off() || self.get(Kind::Offset, "", song).map_or(0, offset_of) == ms {
            return;
        }
        self.say(Kind::Offset, "", song, true, &ms.to_string(), now);
    }

    // for a device that tells later what was done when; see_list has the rest
    pub fn put_in(&mut self, list: &str, song: &str, at: i64) {
        if self.get(Kind::List, list, "").is_some() && !self.get(Kind::ListSong, list, song).is_some_and(|m| m.alive) {
            self.say(Kind::ListSong, list, song, true, "", at);
        }
    }

    pub fn unliked(&mut self, song: &str, now: i64) {
        self.gone(Kind::Like, "", song, now);
    }

    pub fn taken_out(&mut self, list: &str, song: &str, now: i64) {
        self.gone(Kind::ListSong, list, song, now);
    }

    pub fn deleted_everywhere(&mut self, list: &str, now: i64) {
        self.gone(Kind::List, list, "", now);
    }

    // gone from this device only, and the others keep it
    pub fn deleted_here(&mut self, list: &str) {
        if self.get(Kind::List, list, "").is_some() {
            self.skipped.insert(list.to_string());
        }
    }

    fn gone(&mut self, kind: Kind, list: &str, song: &str, now: i64) {
        // nobody else has heard of a thing without a mark, so there's nothing to take back
        let Some(before) = self.get(kind, list, song) else { return };
        if before.alive || kind == Kind::List {
            let value = before.value.clone();
            self.say(kind, list, song, false, &value, now);
        }
    }

    // another device's marks, keeping the later word on each, and what that changed here
    pub fn take(&mut self, incoming: Vec<Mark>, from: &str, now: i64) -> Turned {
        let from = short(from);
        let mut turned = Turned::default();
        for mut mark in incoming {
            if let Some(known) = self.aliases.get(&mark.list) {
                mark.list = known.clone();
            }
            // a clock that runs ahead would win over everything said here until then
            mark.at = mark.at.min(now);
            if self.rows.get(&mark.key()).is_some_and(|here| !mark.beats(here)) {
                continue;
            }
            match mark.kind {
                Kind::Like => turned.likes.push((mark.song.clone(), mark.alive.then_some(mark.at))),
                Kind::Offset => turned.offsets.push((mark.song.clone(), offset_of(&mark))),
                _ => {
                    turned.lists.insert(mark.list.clone());
                }
            }
            self.seq += 1;
            mark.seq = self.seq;
            mark.from = from.clone();
            self.rows.insert(mark.key(), mark);
        }
        turned.lists.retain(|id| !self.skipped.contains(id));
        turned
    }

    // what another device took away here stays after all, and it hears of that as something new
    pub fn put_back(&mut self, before: &Marks, turned: &mut Turned, now: i64) {
        let mut likes: Vec<(i64, String)> = turned.likes.iter().filter(|(_, at)| at.is_none()).filter_map(|(song, _)| Some((before.liked_at(song)?, song.clone()))).collect();
        likes.sort();
        // one after the other, so they stay in the order they were liked
        for (song, at) in likes.iter().map(|(_, song)| song).zip(now - likes.len() as i64..) {
            self.say(Kind::Like, "", song, true, "", at);
        }
        turned.likes.retain(|(_, at)| at.is_some());
        for mut list in turned.lists.iter().filter_map(|id| before.list(id)) {
            if let Some(now) = self.list(&list.id) {
                if list.songs.iter().all(|song| now.songs.contains(song)) {
                    continue;
                }
                // back to where they stood, with what the other device put in behind them
                list.name = now.name;
                let added: Vec<String> = now.songs.into_iter().filter(|song| !list.songs.contains(song)).collect();
                list.songs.extend(added);
            }
            self.see_list(&list, now);
        }
    }

    pub fn liked_at(&self, song: &str) -> Option<i64> {
        self.get(Kind::Like, "", song).filter(|m| m.alive).map(|m| m.at)
    }

    pub fn like_count(&self) -> usize {
        self.of_list(Kind::Like, "").filter(|m| m.alive).count()
    }

    // what this device has to say from seq on, without what the asking device said itself, unless it starts over
    pub fn since(&self, seq: u64, to: &str) -> Vec<Mark> {
        let to = short(to);
        let mut out: Vec<&Mark> = self.rows.values().filter(|m| m.seq > seq && (seq == 0 || m.from != to)).collect();
        out.sort_by_key(|m| m.seq);
        out.into_iter().map(|m| Mark { seq: 0, from: String::new(), ..m.clone() }).collect()
    }

    // a playlist as all the marks together have it, none when it's deleted
    pub fn list(&self, id: &str) -> Option<ShelfList> {
        if self.skipped.contains(id) || !self.shows(id) {
            return None;
        }
        Some(ShelfList {
            id: id.to_string(),
            name: self.get(Kind::ListName, id, "").map(|m| m.value.clone()).unwrap_or_default(),
            created_at: self.get(Kind::List, id, "").and_then(|m| m.value.parse().ok()).unwrap_or(0),
            songs: self.songs_of(id),
        })
    }

    // a song that was named but never described can't be shown, and keeping its mark would look like a loss later
    pub fn forget_unknown(&mut self, turned: &Turned, is_known: impl Fn(&str) -> bool) {
        let listed = turned.lists.iter().filter_map(|id| self.list(id)).flat_map(|l| l.songs);
        let liked = turned.likes.iter().filter(|(_, at)| at.is_some()).map(|(id, _)| id.clone());
        let unknown: HashSet<String> = liked.chain(listed).filter(|id| !is_known(id)).collect();
        if !unknown.is_empty() {
            self.rows.retain(|(kind, _, s), m| !unknown.contains(s) || !m.alive || !matches!(kind, Kind::Like | Kind::ListSong));
        }
    }

    // playlists the other device made for itself that are really one of the playlists here, each of its ids with the one here
    pub fn find_twins(&mut self, incoming: &[Mark]) -> BTreeMap<String, String> {
        let theirs = Marks { rows: incoming.iter().map(|m| (m.key(), m.clone())).collect(), ..Marks::default() };
        let mut taken: BTreeSet<String> = self.aliases.values().cloned().collect();
        let (their_ids, my_ids) = (theirs.list_ids(), self.list_ids());
        taken.extend(their_ids.iter().cloned());
        for id in their_ids {
            if self.aliases.contains_key(&id) || self.get(Kind::List, &id, "").is_some() {
                continue;
            }
            let Some(list) = theirs.list(&id) else { continue };
            let twin = my_ids.iter().filter(|mine| !taken.contains(*mine)).find(|mine| self.list(mine).is_some_and(|m| is_twin(&m, &list)));
            if let Some(mine) = twin.cloned() {
                taken.insert(mine.clone());
                self.aliases.insert(id, mine);
            }
        }
        // told again every time it comes up, in case the answer that said it first never arrived
        self.aliases.iter().filter(|(theirs_id, _)| theirs.get(Kind::List, theirs_id, "").is_some()).map(|(a, b)| (a.clone(), b.clone())).collect()
    }

    // the other side of find_twins: a playlist here goes by another id from now on
    pub fn rename_list(&mut self, old: &str, new: &str) {
        let moving: Vec<Key> = self.rows.keys().filter(|(_, list, _)| list == old).cloned().collect();
        for key in moving {
            let Some(mut mark) = self.rows.remove(&key) else { continue };
            mark.list = new.to_string();
            if self.rows.get(&mark.key()).is_none_or(|there| mark.beats(there)) {
                self.rows.insert(mark.key(), mark);
            }
        }
    }

    fn get(&self, kind: Kind, list: &str, song: &str) -> Option<&Mark> {
        self.rows.get(&(kind, list.to_string(), song.to_string()))
    }

    fn say(&mut self, kind: Kind, list: &str, song: &str, alive: bool, value: &str, at: i64) {
        self.seq += 1;
        // always later than what was said before, or the other devices would hold on to that
        let at = self.get(kind, list, song).map_or(at, |before| at.max(before.at + 1));
        let mark = Mark { kind, list: list.into(), song: song.into(), alive, value: value.into(), at, by: self.me.clone(), seq: self.seq, from: String::new() };
        self.rows.insert(mark.key(), mark);
    }

    fn of_list(&self, kind: Kind, list: &str) -> impl Iterator<Item = &Mark> {
        let (list, start) = (list.to_string(), (kind, list.to_string(), String::new()));
        self.rows.range((Bound::Included(start), Bound::Unbounded)).take_while(move |((k, l, _), _)| *k == kind && *l == list).map(|(_, m)| m)
    }

    fn list_ids(&self) -> Vec<String> {
        self.rows.keys().filter(|(kind, _, _)| *kind == Kind::List).map(|(_, list, _)| list.clone()).collect()
    }

    // a deleted playlist someone went on working in afterwards stays
    fn shows(&self, list: &str) -> bool {
        let Some(own) = self.get(Kind::List, list, "") else { return false };
        own.alive || [Kind::ListName, Kind::ListSong, Kind::ListOrder].into_iter().any(|kind| self.of_list(kind, list).any(|m| m.alive && m.at > own.at))
    }

    // the last order someone made, then whatever was added since, oldest first
    fn songs_of(&self, list: &str) -> Vec<String> {
        let mut left: HashMap<&str, i64> = self.of_list(Kind::ListSong, list).filter(|m| m.alive).map(|m| (m.song.as_str(), m.at)).collect();
        let order = self.get(Kind::ListOrder, list, "").map(|m| m.value.as_str()).unwrap_or_default();
        let mut out: Vec<String> = order.split('\n').filter(|s| left.remove(s).is_some()).map(str::to_string).collect();
        let mut rest: Vec<(i64, &str)> = left.into_iter().map(|(song, at)| (at, song)).collect();
        rest.sort();
        out.extend(rest.into_iter().map(|(_, song)| song.to_string()));
        out
    }

    fn drop_lost(&mut self, shelf: &Shelf) -> bool {
        let likes: HashSet<&str> = shelf.likes.iter().map(|(s, _)| s.as_str()).collect();
        let offsets: HashSet<&str> = shelf.offsets.iter().map(|(s, _)| s.as_str()).collect();
        let lists: HashMap<&str, HashSet<&str>> = shelf.lists.iter().map(|l| (l.id.as_str(), l.songs.iter().map(String::as_str).collect())).collect();
        let hidden: HashSet<String> = self.list_ids().into_iter().filter(|id| self.skipped.contains(id) || !self.shows(id)).collect();
        let before = self.rows.len();
        self.rows.retain(|(kind, list, song), mark| match kind {
            _ if !mark.alive => true,
            Kind::Like => likes.contains(song.as_str()),
            Kind::Offset => offset_of(mark) == 0 || offsets.contains(song.as_str()),
            _ if hidden.contains(list) => true,
            Kind::ListSong => lists.get(list.as_str()).is_some_and(|songs| songs.contains(song.as_str())),
            _ => lists.contains_key(list.as_str()),
        });
        self.rows.len() != before
    }

    fn forget_old(&mut self, now: i64) {
        let old = |m: &Mark| !m.alive && now - m.at > GONE_KEPT_MS;
        let lists: HashSet<String> = self.list_ids().into_iter().filter(|id| !self.shows(id) && self.get(Kind::List, id, "").is_some_and(old)).collect();
        self.rows.retain(|(kind, list, _), m| !lists.contains(list) && (*kind == Kind::List || !old(m)));
    }
}

// a playlist's songs as shared, with the ones only this device can play left where they stood, each behind the song it followed
pub fn weave(here: &[String], shared: &[String], only_here: impl Fn(&str) -> bool) -> Vec<String> {
    let mut out = shared.to_vec();
    let mut before: Option<&String> = None;
    for song in here {
        if only_here(song) {
            let at = before.and_then(|b| out.iter().position(|s| s == b)).map_or(0, |i| i + 1);
            out.insert(at, song.clone());
            before = Some(song);
        } else if shared.contains(song) {
            before = Some(song);
        }
    }
    out
}

fn is_twin(a: &ShelfList, b: &ShelfList) -> bool {
    let name = |list: &ShelfList| list.name.trim().to_lowercase();
    if name(a) != name(b) {
        return false;
    }
    let songs: HashSet<&str> = a.songs.iter().map(String::as_str).collect();
    let both = b.songs.iter().filter(|s| songs.contains(s.as_str())).count();
    both * 100 >= a.songs.len().max(b.songs.len()) * TWIN_PERCENT
}

fn offset_of(mark: &Mark) -> i32 {
    mark.value.parse().unwrap_or(0)
}

fn short(id: &str) -> String {
    id.chars().take(8).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const PC: &str = "computer-1";
    const PHONE: &str = "phone-0001";

    fn list(id: &str, name: &str, songs: &[&str]) -> ShelfList {
        ShelfList { id: id.into(), name: name.into(), created_at: 10, songs: songs.iter().map(|s| s.to_string()).collect() }
    }

    fn shelf(likes: &[(&str, i64)], lists: Vec<ShelfList>) -> Shelf {
        Shelf { likes: likes.iter().map(|(s, at)| (s.to_string(), *at)).collect(), lists, offsets: vec![] }
    }

    fn started(shelf: &Shelf, me: &str) -> Marks {
        let mut marks = Marks::default();
        marks.refresh(shelf, me, 100);
        marks
    }

    // everything each side has, both ways, the way a first sync goes
    fn meet(a: &mut Marks, b: &mut Marks) {
        let to_b = a.since(0, PHONE);
        b.take(to_b, PC, 1_000);
        let to_a = b.since(0, PC);
        a.take(to_a, PHONE, 1_000);
    }

    fn said(marks: &Marks) -> Vec<Mark> {
        marks.rows.values().map(|m| Mark { seq: 0, from: String::new(), ..m.clone() }).collect()
    }

    #[test]
    fn two_libraries_become_one() {
        let mut pc = started(&shelf(&[("a", 1), ("b", 2)], vec![list("p", "Rain", &["a", "b"])]), PC);
        let mut phone = started(&shelf(&[("b", 5), ("c", 3)], vec![list("q", "Sun", &["c"])]), PHONE);
        meet(&mut pc, &mut phone);
        assert_eq!(said(&pc), said(&phone));
        assert_eq!(pc.list("q").unwrap().songs, ["c"]);
        assert_eq!(phone.list("p").unwrap().songs, ["a", "b"]);
    }

    #[test]
    fn songs_added_on_both_sides_all_stay_in_one_order() {
        let base = shelf(&[], vec![list("p", "Mix", &["x", "y"])]);
        let (mut pc, mut phone) = (started(&base, PC), started(&base, PHONE));
        meet(&mut pc, &mut phone);
        pc.see_list(&list("p", "Mix", &["x", "y", "b"]), 200);
        phone.see_list(&list("p", "Mix", &["a", "x", "y"]), 210);
        meet(&mut pc, &mut phone);
        assert_eq!(pc.list("p"), phone.list("p"));
        assert_eq!(pc.list("p").unwrap().songs, ["a", "x", "y", "b"]);
    }

    #[test]
    fn the_last_word_wins_and_hearing_it_twice_changes_nothing() {
        let base = shelf(&[("a", 1)], vec![]);
        let (mut pc, mut phone) = (started(&base, PC), started(&base, PHONE));
        meet(&mut pc, &mut phone);
        phone.unliked("a", 300);
        let news = phone.since(0, PC);
        assert_eq!(pc.take(news.clone(), PHONE, 1_000).likes, [("a".to_string(), None)]);
        assert_eq!(pc.take(news, PHONE, 1_000), Turned::default());
        pc.refresh(&shelf(&[("a", 400)], vec![]), PC, 400);
        let back = pc.since(0, PHONE);
        assert_eq!(phone.take(back, PC, 1_000).likes, [("a".to_string(), Some(400))]);
    }

    // a file that came back half empty must never empty the other device
    #[test]
    fn a_lost_song_is_asked_for_again_not_taken_away() {
        let full = shelf(&[("a", 1), ("b", 2)], vec![list("p", "Rain", &["a", "b"])]);
        let (mut pc, mut phone) = (started(&full, PC), started(&full, PHONE));
        meet(&mut pc, &mut phone);
        let epoch = pc.epoch().to_string();
        pc.refresh(&shelf(&[("a", 1)], vec![]), PC, 500);
        assert_ne!(pc.epoch(), epoch);
        assert!(pc.since(0, PHONE).iter().all(|m| m.alive));
        let turned = pc.take(phone.since(0, PC), PHONE, 1_000);
        assert_eq!(turned.likes, [("b".to_string(), Some(2))]);
        assert_eq!(pc.list("p").unwrap().songs, ["a", "b"]);
    }

    #[test]
    fn deleting_a_playlist_reaches_as_far_as_asked() {
        let base = shelf(&[], vec![list("p", "Rain", &["a"]), list("q", "Sun", &["b"])]);
        let (mut pc, mut phone) = (started(&base, PC), started(&base, PHONE));
        meet(&mut pc, &mut phone);
        phone.deleted_here("p");
        phone.deleted_everywhere("q", 300);
        let turned = pc.take(phone.since(0, PC), PHONE, 1_000);
        assert_eq!(turned.lists, BTreeSet::from(["q".to_string()]));
        assert!(pc.list("p").is_some() && pc.list("q").is_none());
        // and what happens to it on the computer doesn't bring it back to the phone
        pc.see_list(&list("p", "Rain", &["a", "c"]), 400);
        assert!(phone.take(pc.since(0, PHONE), PC, 1_000).lists.is_empty());
        let epoch = phone.epoch().to_string();
        phone.refresh(&shelf(&[], vec![]), PHONE, 500);
        assert_eq!(phone.epoch(), epoch);
    }

    #[test]
    fn a_playlist_worked_on_after_it_was_deleted_stays() {
        let base = shelf(&[], vec![list("p", "Rain", &["a"])]);
        let (mut pc, mut phone) = (started(&base, PC), started(&base, PHONE));
        meet(&mut pc, &mut phone);
        phone.deleted_everywhere("p", 300);
        pc.see_list(&list("p", "Rain", &["a", "b"]), 350);
        meet(&mut pc, &mut phone);
        assert_eq!(pc.list("p"), phone.list("p"));
        assert_eq!(phone.list("p").unwrap().songs, ["a", "b"]);
    }

    #[test]
    fn the_same_playlist_made_twice_becomes_one() {
        let mut pc = started(&shelf(&[], vec![list("p", "Road trip", &["a", "b", "c", "d", "e"]), list("r", "Mix", &["a"])]), PC);
        let mut phone = started(&shelf(&[], vec![list("q", "road trip ", &["b", "a", "c", "d"]), list("s", "Mix", &["z"])]), PHONE);
        let news = phone.since(0, PC);
        let same = pc.find_twins(&news);
        assert_eq!(same, BTreeMap::from([("q".to_string(), "p".to_string())]));
        pc.take(news.clone(), PHONE, 1_000);
        for (old, new) in &same {
            phone.rename_list(old, new);
        }
        phone.take(pc.since(0, PHONE), PC, 1_000);
        assert_eq!(said(&pc), said(&phone));
        assert!(pc.list("q").is_none());
        assert_eq!(pc.list("p").unwrap().songs.len(), 5);
        assert_eq!(pc.find_twins(&news), same);
    }

    #[test]
    fn a_clock_that_runs_ahead_does_not_win_forever() {
        let (mut pc, mut phone) = (started(&Shelf::default(), PC), started(&shelf(&[("a", 1)], vec![]), PHONE));
        phone.unliked("a", 9_000_000);
        pc.take(phone.since(0, PC), PHONE, 1_000);
        pc.refresh(&shelf(&[("a", 2_000)], vec![]), PC, 2_000);
        assert!(pc.get(Kind::Like, "", "a").is_some_and(|m| m.alive));
    }

    #[test]
    fn only_news_is_told_and_never_to_who_told_it() {
        let (mut pc, mut phone) = (started(&shelf(&[("a", 1)], vec![]), PC), started(&shelf(&[("b", 1)], vec![]), PHONE));
        let heard = pc.head();
        pc.take(phone.since(0, PC), PHONE, 1_000);
        assert!(pc.since(heard, PHONE).is_empty());
        assert_eq!(pc.since(heard, "tablet-01").len(), 1);
        phone.take(pc.since(0, PHONE), PC, 1_000);
        pc.see_offset("a", 250, 500);
        assert_eq!(phone.take(pc.since(heard, PHONE), PC, 1_000).offsets, [("a".to_string(), 250)]);
    }

    // three devices doing anything in any order, syncing whenever, end up with the same library
    #[test]
    fn any_order_of_edits_and_syncs_ends_the_same() {
        let ids = [PC, PHONE, "tablet-01"];
        for round in 0..300u64 {
            let mut dice = round * 7_919 + 1;
            let mut roll = |n: u64| {
                dice = dice.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                (dice >> 33) % n
            };
            let mut all: Vec<Marks> = ids.iter().map(|me| started(&Shelf::default(), me)).collect();
            for step in 0..40i64 {
                // several things happen in the same millisecond on purpose
                let now = 200 + step / 3;
                let who = roll(3) as usize;
                let (p, s) = (format!("p{}", roll(2)), format!("s{}", roll(5)));
                match roll(6) {
                    0 => all[who].unliked(&s, now),
                    1 => all[who].taken_out(&p, &s, now),
                    2 => all[who].deleted_everywhere(&p, now),
                    3 => {
                        let mut list = all[who].list(&p).unwrap_or(ShelfList { id: p, name: format!("n{}", roll(2)), created_at: now, songs: vec![] });
                        list.songs.retain(|x| *x != s);
                        let at = roll(list.songs.len() as u64 + 1) as usize;
                        list.songs.insert(at, s);
                        all[who].see_list(&list, now);
                        assert_eq!(all[who].list(&list.id).unwrap().songs, list.songs);
                    }
                    4 => all[who].see_offset(&s, roll(3) as i32 * 50, now),
                    _ => {
                        let other = (who + 1 + roll(2) as usize) % 3;
                        let news = all[who].since(0, ids[other]);
                        all[other].take(news, ids[who], 1_000);
                    }
                }
            }
            for _ in 0..2 {
                for (a, b) in [(0, 1), (1, 2), (2, 0), (1, 0), (2, 1), (0, 2)] {
                    let news = all[a].since(0, ids[b]);
                    all[b].take(news, ids[a], 1_000);
                }
            }
            assert_eq!(said(&all[0]), said(&all[1]), "round {round}");
            assert_eq!(said(&all[1]), said(&all[2]), "round {round}");
        }
    }

    #[test]
    fn marks_survive_being_saved() {
        let mut marks = started(&shelf(&[("a", 1)], vec![list("p", "Rain", &["a", "b"])]), PC);
        marks.deleted_here("p");
        let back: Marks = serde_json::from_str(&serde_json::to_string(&marks).unwrap()).unwrap();
        assert_eq!((back.rows, back.seq, back.epoch, back.skipped), (marks.rows, marks.seq, marks.epoch, marks.skipped));
    }

    #[test]
    fn files_of_this_device_keep_their_place() {
        let ids = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let here = ids(&["pc1", "a", "pc2", "b"]);
        assert_eq!(weave(&here, &ids(&["b", "a", "c"]), |s| s.starts_with("pc")), ids(&["pc1", "b", "a", "pc2", "c"]));
    }
}
