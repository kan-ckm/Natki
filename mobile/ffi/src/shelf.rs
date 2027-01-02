// one library on the phone and the computer: the app hands in what it has, and gets back what to change. nothing is kept here

use crate::accounts::MusicService;
use crate::convert::Song;
use crate::partner::{LinkCaller, LinkError, LinkPartner};
use crate::{cancellable, sign_playback_in, to_the_end, NatkiCore};
use natki_core::integrations::shared::AccountsTold;
use natki_core::integrations::sign_in::Service;
use natki_core::link::brake::Removals;
use natki_core::link::caller;
use natki_core::link::first::LyricsText;
use natki_core::link::marks::{Shelf, ShelfList};
use natki_core::link::pocket::{Belongings, Brought, Deed, Done, Hold, Pocket};
use natki_core::link::sync::{Card, CoversAsk, Play};
use natki_core::youtube::models::SongItem;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

// liked since when, nothing for a song that isn't any more
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct SharedLike {
    pub song: Song,
    pub at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct SharedList {
    pub id: String,
    pub name: String,
    pub created_at: i64,
    pub songs: Vec<Song>,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct SharedOffset {
    pub song_id: String,
    pub ms: i32,
}

// no text when a song goes without lyrics of its own again
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct SharedLyrics {
    pub song_id: String,
    pub text: Option<String>,
    pub at: i64,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct SharedPlay {
    pub song: Song,
    pub at: i64,
    pub ms: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum SharedDeed {
    Unliked,
    PutIn,
    TakenOut,
    ListChanged,
    ListGoneHere,
    ListGoneEverywhere,
    OffsetChanged,
}

// one thing done on the phone since the last sync
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct SharedDone {
    pub deed: SharedDeed,
    pub list_id: String,
    pub song_id: String,
    pub at: i64,
}

#[derive(Clone, uniffi::Record)]
pub struct SharedLibrary {
    pub likes: Vec<SharedLike>,
    pub lists: Vec<SharedList>,
    pub offsets: Vec<SharedOffset>,
    pub lyrics: Vec<SharedLyrics>,
    pub plays: Vec<SharedPlay>,
    pub done: Vec<SharedDone>,
    pub name: String,
    // in base64, empty without one
    pub photo: String,
}

#[derive(Clone, uniffi::Record)]
pub struct SharedChanges {
    // old playlist ids to the ones they go by from now on, before everything else
    pub renamed: HashMap<String, String>,
    pub likes: Vec<SharedLike>,
    pub lists: Vec<SharedList>,
    pub gone_lists: Vec<String>,
    pub offsets: Vec<SharedOffset>,
    pub lyrics: Vec<SharedLyrics>,
    pub plays: Vec<SharedPlay>,
    // only their songs and times matter
    pub gone_plays: Vec<SharedPlay>,
    // for a phone that has none, empty otherwise
    pub name: String,
    pub photo: String,
    // the computer lost its library and has to hear everything, the plays of before too
    pub again: bool,
    // to be kept in the same go as the changes, nothing when the two libraries are strangers again
    pub memory: Option<String>,
}

// what the listener says to a sync that would take much away
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum SharedRemovals {
    Ask,
    Apply,
    Keep,
}

impl From<SharedRemovals> for Removals {
    fn from(removals: SharedRemovals) -> Self {
        match removals {
            SharedRemovals::Ask => Self::Ask,
            SharedRemovals::Apply => Self::Apply,
            SharedRemovals::Keep => Self::Keep,
        }
    }
}

// so much would go, on the computer or here
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Record)]
pub struct SharedHold {
    pub on_computer: bool,
    pub likes: u32,
    pub playlists: u32,
    pub songs: u32,
}

impl From<Hold> for SharedHold {
    fn from(hold: Hold) -> Self {
        let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
        Self { on_computer: hold.on_partner, likes: count(hold.loss.likes), playlists: count(hold.loss.lists), songs: count(hold.loss.songs) }
    }
}

#[derive(Clone, uniffi::Enum)]
pub enum SharedOutcome {
    Done { changes: SharedChanges },
    // nothing was changed anywhere, it goes on once the listener has said how
    Held { hold: SharedHold },
}

// a picture for a playlist, empty when it goes back to its songs' covers
#[derive(Clone, uniffi::Record)]
pub struct SharedCover {
    pub list_id: String,
    pub tag: String,
    pub picture: Vec<u8>,
}

#[derive(Clone, uniffi::Record)]
pub struct SharedCovers {
    pub covers: Vec<SharedCover>,
    pub more: bool,
}

// what the app shows of a memory
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct SharedMemory {
    pub synced_at: i64,
    // how long the first sync can still be taken back, 0 when it can't
    pub undo_until: i64,
}

#[uniffi::export]
pub fn read_shared_memory(memory: String, me: String, partner_id: String) -> SharedMemory {
    let pocket = Pocket::open(Some(&memory), &me, &partner_id);
    SharedMemory { synced_at: pocket.synced_at(), undo_until: pocket.undo_until() }
}

impl From<SharedDeed> for Deed {
    fn from(deed: SharedDeed) -> Self {
        match deed {
            SharedDeed::Unliked => Self::Unliked,
            SharedDeed::PutIn => Self::PutIn,
            SharedDeed::TakenOut => Self::TakenOut,
            SharedDeed::ListChanged => Self::ListChanged,
            SharedDeed::ListGoneHere => Self::ListGoneHere,
            SharedDeed::ListGoneEverywhere => Self::ListGoneEverywhere,
            SharedDeed::OffsetChanged => Self::OffsetChanged,
        }
    }
}

impl From<SharedLibrary> for Belongings {
    fn from(library: SharedLibrary) -> Self {
        let mut songs: HashMap<String, SongItem> = HashMap::new();
        let mut meet = |song: Song| {
            let id = song.id.clone();
            songs.entry(id.clone()).or_insert_with(|| song.into());
            id
        };
        let shelf = Shelf {
            likes: library.likes.into_iter().filter_map(|l| Some((meet(l.song), l.at?))).collect(),
            lists: library.lists.into_iter().map(|l| ShelfList { id: l.id, name: l.name, created_at: l.created_at, songs: l.songs.into_iter().map(&mut meet).collect() }).collect(),
            offsets: library.offsets.into_iter().map(|o| (o.song_id, o.ms)).collect(),
        };
        let plays = library.plays.into_iter().map(|p| Play { song: meet(p.song), at: p.at, ms: p.ms }).collect();
        let done = library.done.into_iter().map(|d| Done { deed: d.deed.into(), list: d.list_id, song: d.song_id, at: d.at }).collect();
        let lyrics = library.lyrics.into_iter().filter_map(|l| Some(LyricsText { song: l.song_id, text: l.text?, at: l.at })).collect();
        let has_photo = !library.photo.is_empty();
        let card = Card { name: library.name, has_photo, photo: has_photo.then_some(library.photo) };
        Self { shelf, songs, done, plays, lyrics, card }
    }
}

fn changes(brought: Brought, memory: Option<String>) -> SharedChanges {
    let song = |id: &String| brought.songs.get(id).cloned().map(Song::from);
    // a song that isn't liked any more needs no more than its id
    let bare = |id: &String| Song::from(SongItem { id: id.clone(), ..SongItem::default() });
    let (kept, gone): (Vec<_>, Vec<_>) = brought.lists.iter().partition(|(_, list)| list.is_some());
    SharedChanges {
        likes: brought.likes.iter().filter_map(|(id, at)| Some(SharedLike { song: song(id).or_else(|| at.is_none().then(|| bare(id)))?, at: *at })).collect(),
        lists: kept
            .into_iter()
            .filter_map(|(_, list)| list.as_ref())
            .map(|l| SharedList { id: l.id.clone(), name: l.name.clone(), created_at: l.created_at, songs: l.songs.iter().filter_map(song).collect() })
            .collect(),
        gone_lists: gone.into_iter().map(|(id, _)| id.clone()).collect(),
        offsets: brought.offsets.iter().map(|(id, ms)| SharedOffset { song_id: id.clone(), ms: *ms }).collect(),
        lyrics: brought.lyrics.iter().map(|(id, l)| SharedLyrics { song_id: id.clone(), text: l.as_ref().map(|l| l.text.clone()), at: l.as_ref().map_or(0, |l| l.at) }).collect(),
        plays: brought.plays.iter().filter_map(|p| Some(SharedPlay { song: song(&p.song)?, at: p.at, ms: p.ms })).collect(),
        gone_plays: brought.gone_plays.iter().map(|(id, at)| SharedPlay { song: bare(id), at: *at, ms: 0 }).collect(),
        renamed: brought.renamed.into_iter().collect(),
        name: brought.card.name,
        photo: brought.card.photo.unwrap_or_default(),
        again: brought.again,
        memory,
    }
}

fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

#[derive(Clone, Debug, uniffi::Record)]
pub struct AccountsNews {
    // the computer lets sign-ins go both ways
    pub is_allowed: bool,
    // this phone is signed in to these because the computer is
    pub signed_in: Vec<MusicService>,
}

#[uniffi::export]
impl LinkCaller {
    // one call, and what to change here because of it. the memory that comes with it is only right together with those changes
    pub async fn sync(&self, partner: LinkPartner, memory: Option<String>, library: SharedLibrary, removals: SharedRemovals) -> Result<SharedOutcome, LinkError> {
        let (client, me) = self.who();
        let removals = Removals::from(removals);
        Ok(to_the_end(async move {
            let have = Belongings::from(library);
            let mut pocket = Pocket::open(memory.as_deref(), &me, &partner.id);
            let ask = pocket.ask(&have, removals, now_ms());
            let reply = caller::sync(&client, &partner.into(), &me, &ask).await?;
            Ok::<_, caller::Trouble>(match pocket.take(reply, &have, removals, now_ms()) {
                Ok(brought) => SharedOutcome::Done { changes: changes(brought, Some(pocket.memory())) },
                Err(hold) => SharedOutcome::Held { hold: hold.into() },
            })
        })
        .await??)
    }

    // pictures that changed for these playlists, each told with the tag of the one the phone has
    pub async fn covers(&self, partner: LinkPartner, have: HashMap<String, String>) -> Result<SharedCovers, LinkError> {
        let (client, me) = self.who();
        let ask = CoversAsk { have: have.into_iter().collect() };
        let reply = cancellable(async move { caller::covers(&client, &partner.into(), &me, &ask).await }).await??;
        let covers = reply.covers.iter().map(|c| SharedCover { list_id: c.list.clone(), tag: c.tag.clone(), picture: c.bytes() }).collect();
        Ok(SharedCovers { covers, more: reply.more })
    }

    // what is known about accounts at other services. playlists are all there are here now, after the sync
    pub async fn share_accounts(&self, partner: LinkPartner, core: Arc<NatkiCore>, playlists: Vec<String>, shares_sign_ins: bool) -> Result<AccountsNews, LinkError> {
        let (client, me) = self.who();
        Ok(to_the_end(async move {
            let here = playlists.into_iter().collect();
            let partner = partner.into();
            // no sign-in leaves the phone before the computer said yes to them
            let question = AccountsTold { shares_sign_ins, ..core.accounts.tell(&here, false) };
            let mut theirs = caller::accounts(&client, &partner, &me, &question).await?;
            if shares_sign_ins && theirs.shares_sign_ins {
                theirs = caller::accounts(&client, &partner, &me, &core.accounts.tell(&here, true)).await?;
            }
            let is_allowed = theirs.shares_sign_ins;
            let signed_in = core.accounts.take(theirs, &here, shares_sign_ins);
            if signed_in.contains(&Service::YouTubeMusic) {
                sign_playback_in(&core.innertube, &core.accounts, &core.plays_signed_in).await;
            }
            Ok::<_, caller::Trouble>(AccountsNews { is_allowed, signed_in: signed_in.into_iter().map(MusicService::from).collect() })
        })
        .await??)
    }

    // takes the first sync back, on the computer before anything changes here
    pub async fn undo_first_sync(&self, partner: LinkPartner, memory: String, library: SharedLibrary) -> Result<SharedChanges, LinkError> {
        let (client, me) = self.who();
        Ok(to_the_end(async move {
            let pocket = Pocket::open(Some(&memory), &me, &partner.id);
            let brought = pocket.undo(&Belongings::from(library)).ok_or(caller::Trouble::Refused)?;
            caller::undo(&client, &partner.into(), &me).await?;
            Ok::<_, caller::Trouble>(changes(brought, None))
        })
        .await??)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(id: &str) -> Song {
        Song::from(SongItem { id: id.into(), title: format!("Title {id}"), ..SongItem::default() })
    }

    #[test]
    fn what_goes_in_comes_out_with_its_songs() {
        let library = SharedLibrary {
            likes: vec![SharedLike { song: song("a"), at: Some(5) }],
            lists: vec![SharedList { id: "p".into(), name: "Rain".into(), created_at: 1, songs: vec![song("b"), song("a")] }],
            offsets: vec![SharedOffset { song_id: "a".into(), ms: 250 }],
            lyrics: vec![SharedLyrics { song_id: "a".into(), text: Some("la".into()), at: 3 }],
            plays: vec![SharedPlay { song: song("c"), at: 9, ms: 60_000 }],
            done: vec![],
            name: "Mai".into(),
            photo: String::new(),
        };
        let have = Belongings::from(library);
        assert_eq!((have.songs.len(), have.card.has_photo), (3, false));
        let list = have.shelf.lists[0].clone();
        let brought = Brought { likes: vec![("a".into(), Some(5)), ("gone".into(), None), ("never met".into(), Some(1))], lists: vec![("p".into(), Some(list)), ("q".into(), None)], songs: have.songs, ..Brought::default() };
        let out = changes(brought, None);
        assert_eq!(out.likes.iter().map(|l| (l.song.id.as_str(), l.at)).collect::<Vec<_>>(), [("a", Some(5)), ("gone", None)]);
        assert_eq!(out.lists[0].songs.iter().map(|s| s.title.as_str()).collect::<Vec<_>>(), ["Title b", "Title a"]);
        assert_eq!(out.gone_lists, ["q"]);
        assert_eq!(read_shared_memory("not a memory".into(), "me".into(), "pc".into()), SharedMemory { synced_at: 0, undo_until: 0 });
    }
}
