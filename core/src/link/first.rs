// two libraries that met for the first time, and the way back: what came from the other one goes again, and whatever was done since stays

use super::marks::{Shelf, ShelfList};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

// imported lyrics as a sync carries them
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LyricsText {
    #[serde(rename = "s")]
    pub song: String,
    pub text: String,
    pub at: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FirstSync {
    pub at: i64,
    // nobody said yet that the answer got there, so the same first sync may come again
    pub open: bool,
    pub before: Shelf,
    pub after: Shelf,
    pub plays: Vec<(String, i64)>,
    // the songs that got other lyrics, each with the ones it had
    pub lyrics: Vec<(String, Option<LyricsText>)>,
}

impl FirstSync {
    // the library as it is now without what that sync did to it
    pub fn undone(&self, now: &Shelf) -> Shelf {
        let (had, got): (HashMap<_, _>, HashMap<_, _>) = (self.before.likes.iter().cloned().collect(), self.after.likes.iter().cloned().collect());
        let mut likes: Vec<(String, i64)> = now.likes.iter().filter(|(song, at)| had.contains_key(song) || got.get(song) != Some(at)).cloned().collect();
        likes.extend(missing(&self.before.likes, &self.after.likes, &now.likes));

        let (had, got): (HashMap<_, _>, HashMap<_, _>) = (self.before.offsets.iter().cloned().collect(), self.after.offsets.iter().cloned().collect());
        let mut offsets: Vec<(String, i32)> = Vec::new();
        for (song, ms) in &now.offsets {
            // changed again since, or never touched by it
            let keep = if got.get(song) == Some(ms) { had.get(song).copied() } else { Some(*ms) };
            offsets.extend(keep.map(|ms| (song.clone(), ms)));
        }
        offsets.extend(missing(&self.before.offsets, &self.after.offsets, &now.offsets));

        let find = |lists: &[ShelfList], id: &str| lists.iter().find(|l| l.id == id).cloned();
        let mut lists: Vec<ShelfList> = now.lists.iter().filter_map(|list| without(list, find(&self.before.lists, &list.id), find(&self.after.lists, &list.id))).collect();
        let gone = |l: &&ShelfList| find(&self.after.lists, &l.id).is_none() && find(&now.lists, &l.id).is_none();
        lists.extend(self.before.lists.iter().filter(gone).cloned());
        Shelf { likes, lists, offsets }
    }
}

// what the sync took away and nobody put back
fn missing<T: Copy>(before: &[(String, T)], after: &[(String, T)], now: &[(String, T)]) -> Vec<(String, T)> {
    let has = |rows: &[(String, T)], song: &str| rows.iter().any(|(s, _)| s == song);
    before.iter().filter(|(song, _)| !has(after, song) && !has(now, song)).cloned().collect()
}

fn without(now: &ShelfList, before: Option<ShelfList>, after: Option<ShelfList>) -> Option<ShelfList> {
    let Some(after) = after else { return Some(now.clone()) };
    let met: HashSet<&String> = after.songs.iter().collect();
    let here: HashSet<&String> = now.songs.iter().collect();
    let since = now.songs.iter().filter(|s| !met.contains(s));
    let Some(before) = before else {
        // it came over, but someone has gone on with it here
        let songs: Vec<String> = since.cloned().collect();
        return (!songs.is_empty()).then(|| ShelfList { songs, ..now.clone() });
    };
    let old: HashSet<&String> = before.songs.iter().collect();
    let kept = before.songs.iter().filter(|s| here.contains(s) || !met.contains(s));
    let songs = kept.chain(since.filter(|s| !old.contains(s))).cloned().collect();
    let name = if now.name == after.name { before.name.clone() } else { now.name.clone() };
    Some(ShelfList { id: now.id.clone(), name, created_at: before.created_at, songs })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(id: &str, name: &str, songs: &[&str]) -> ShelfList {
        ShelfList { id: id.into(), name: name.into(), created_at: 1, songs: songs.iter().map(|s| s.to_string()).collect() }
    }

    fn likes(rows: &[(&str, i64)]) -> Vec<(String, i64)> {
        rows.iter().map(|(s, at)| (s.to_string(), *at)).collect()
    }

    #[test]
    fn taking_it_back_leaves_the_library_as_it_was() {
        let before = Shelf { likes: likes(&[("a", 1), ("gone", 2)]), lists: vec![list("p", "Rain", &["b", "a"]), list("lost", "Old", &["a"])], offsets: vec![("a".into(), 50)] };
        let after = Shelf { likes: likes(&[("a", 1), ("c", 3)]), lists: vec![list("p", "rain", &["a", "b", "c"]), list("new", "Sun", &["c"])], offsets: vec![("a".into(), 90), ("c".into(), 10)] };
        let first = FirstSync { before: before.clone(), after: after.clone(), ..FirstSync::default() };
        assert_eq!(first.undone(&after), before);
    }

    #[test]
    fn what_was_done_since_stays() {
        let before = Shelf { likes: likes(&[("a", 1)]), lists: vec![list("p", "Rain", &["a", "b"])], ..Shelf::default() };
        let after = Shelf { likes: likes(&[("a", 1), ("c", 3), ("d", 3)]), lists: vec![list("p", "Rain", &["a", "b", "c"]), list("new", "Sun", &["c"]), list("other", "Sky", &["c"])], ..Shelf::default() };
        let now = Shelf {
            // c was let go and liked again, e is new
            likes: likes(&[("a", 1), ("c", 9), ("d", 3), ("e", 9)]),
            lists: vec![list("p", "Storm", &["x", "b", "c"]), list("new", "Sun", &["c", "x"]), list("other", "Sky", &["c"]), list("mine", "Mine", &["a"])],
            ..Shelf::default()
        };
        let back = FirstSync { before, after, ..FirstSync::default() }.undone(&now);
        assert_eq!(back.likes, likes(&[("a", 1), ("c", 9), ("e", 9)]));
        assert_eq!(back.lists, [list("p", "Storm", &["b", "x"]), list("new", "Sun", &["x"]), list("mine", "Mine", &["a"])]);
    }
}
