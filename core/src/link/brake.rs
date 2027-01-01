// a sync that would take a lot away waits until someone said that it should

use super::marks::{Mark, Marks, Turned};
use serde::{Deserialize, Serialize};

// fewer than these go without a word. a playlist that went can be had back for a while, a like can't
const MANY_LISTS: usize = 3;
const MANY_SONGS: usize = 50;
const MANY_LIKES: usize = 20;
// and likes only when they are this much of all there are
const LIKES_PERCENT: usize = 25;

// what to do with the things the other device took away
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Removals {
    // take away a few, and ask about many
    #[default]
    Ask,
    Apply,
    // keep them all, and give them back to the device that took them away
    Keep,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Loss {
    pub likes: usize,
    pub lists: usize,
    // out of playlists that stay
    pub songs: usize,
}

impl Loss {
    fn between(before: &Marks, after: &Marks, turned: &Turned) -> Self {
        let likes = turned.likes.iter().filter(|(song, at)| at.is_none() && before.liked_at(song).is_some()).count();
        let (mut lists, mut songs) = (0, 0);
        for had in turned.lists.iter().filter_map(|id| before.list(id)) {
            match after.list(&had.id) {
                None => lists += 1,
                Some(has) => songs += had.songs.iter().filter(|song| !has.songs.contains(song)).count(),
            }
        }
        Self { likes, lists, songs }
    }

    fn is_a_lot(&self, liked: usize) -> bool {
        self.lists >= MANY_LISTS || self.songs >= MANY_SONGS || (self.likes >= MANY_LIKES && self.likes * 100 >= liked * LIKES_PERCENT)
    }
}

// another device's marks, and what they changed here. a loss means that nothing was taken over, because somebody has to decide first
pub fn take(marks: &mut Marks, incoming: Vec<Mark>, from: &str, removals: Removals, now: i64) -> Result<Turned, Loss> {
    if removals == Removals::Apply || incoming.iter().all(|m| m.alive) {
        return Ok(marks.take(incoming, from, now));
    }
    let before = marks.clone();
    let mut turned = marks.take(incoming, from, now);
    if removals == Removals::Keep {
        marks.put_back(&before, &mut turned, now);
        return Ok(turned);
    }
    let loss = Loss::between(&before, marks, &turned);
    if loss.is_a_lot(before.like_count()) {
        *marks = before;
        return Err(loss);
    }
    Ok(turned)
}

#[cfg(test)]
mod tests {
    use super::super::marks::{Shelf, ShelfList};
    use super::*;

    fn shelf(likes: usize, lists: usize, songs: usize) -> Shelf {
        let ids = |n: usize| (0..n).map(|i| format!("s{i}")).collect::<Vec<_>>();
        Shelf {
            likes: ids(likes).into_iter().zip(1..).collect(),
            lists: (0..lists).map(|n| ShelfList { id: format!("p{n}"), name: format!("List {n}"), created_at: 1, songs: ids(songs) }).collect(),
            offsets: vec![],
        }
    }

    // the same library on two devices, and the marks of the first after something was done to it
    fn after(shelf: &Shelf, act: impl Fn(&mut Marks)) -> (Marks, Vec<Mark>) {
        let (mut here, mut there) = (Marks::default(), Marks::default());
        here.refresh(shelf, "here", 100);
        there.refresh(shelf, "there", 100);
        here.take(there.since(0, "here"), "there", 100);
        there.take(here.since(0, "there"), "here", 100);
        let heard = there.head();
        act(&mut there);
        (here, there.since(heard, "here"))
    }

    #[test]
    fn a_few_go_and_many_are_asked_about() {
        let unlike = |n: usize| move |m: &mut Marks| (0..n).for_each(|i| m.unliked(&format!("s{i}"), 200));
        let drop_lists = |n: usize| move |m: &mut Marks| (0..n).for_each(|i| m.deleted_everywhere(&format!("p{i}"), 200));
        let held = |likes: usize, lists: usize, songs: usize, act: &dyn Fn(&mut Marks)| {
            let (mut here, news) = after(&shelf(likes, lists, songs), act);
            take(&mut here, news, "there", Removals::Ask, 300).err()
        };
        assert_eq!(held(30, 0, 0, &unlike(19)), None);
        assert_eq!(held(30, 0, 0, &unlike(20)), Some(Loss { likes: 20, ..Loss::default() }));
        // twenty out of a few hundred is somebody tidying up
        assert_eq!(held(300, 0, 0, &unlike(20)), None);
        assert_eq!(held(0, 5, 2, &drop_lists(2)), None);
        assert_eq!(held(0, 5, 2, &drop_lists(3)), Some(Loss { lists: 3, ..Loss::default() }));
        assert_eq!(held(0, 1, 60, &|m| (0..50).for_each(|i| m.taken_out("p0", &format!("s{i}"), 200))), Some(Loss { songs: 50, ..Loss::default() }));
    }

    #[test]
    fn nothing_changes_while_somebody_has_to_decide() {
        let (mut here, news) = after(&shelf(0, 4, 2), |m| (0..4).for_each(|i| m.deleted_everywhere(&format!("p{i}"), 200)));
        let head = here.head();
        assert!(take(&mut here, news.clone(), "there", Removals::Ask, 300).is_err());
        assert_eq!((here.head(), here.list("p0").is_some()), (head, true));
        assert_eq!(take(&mut here, news, "there", Removals::Apply, 300).unwrap().lists.len(), 4);
        assert!(here.list("p0").is_none());
    }

    #[test]
    fn what_is_kept_goes_back_to_the_other_device() {
        let all = shelf(3, 2, 3);
        let (mut here, mut there) = (Marks::default(), Marks::default());
        here.refresh(&all, "here", 100);
        there.take(here.since(0, "there"), "here", 100);
        there.unliked("s2", 200);
        there.unliked("s0", 200);
        there.deleted_everywhere("p0", 200);
        there.taken_out("p1", "s1", 200);
        let head = here.head();
        let turned = take(&mut here, there.since(0, "here"), "there", Removals::Keep, 300).unwrap();
        assert!(turned.likes.is_empty());
        there.take(here.since(head, "there"), "here", 400);
        for marks in [&here, &there] {
            assert_eq!(marks.list("p0").unwrap().songs, ["s0", "s1", "s2"]);
            assert_eq!(marks.list("p1").unwrap().songs, ["s0", "s1", "s2"]);
            assert!(marks.liked_at("s0") < marks.liked_at("s2"), "in the order they were liked");
        }
    }
}
