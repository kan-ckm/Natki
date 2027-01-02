// a phone and a computer over a real connection on this machine, pairing and keeping one library

use super::caller::{self, Door, Partner};
use crate::link::brake::{Loss, Removals};
use crate::link::first::LyricsText;
use crate::link::marks::ShelfList;
use crate::link::pocket::{Belongings, Brought, Deed, Done, Hold, Pocket};
use super::sync::{Play, SyncAsk, SyncReply};
use super::*;
use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;

const PHONE_ID: &str = "0f9e8d7c-phone";

fn song(id: &str, artists: &[&str]) -> SongItem {
    SongItem {
        id: id.into(),
        title: format!("Title {id}"),
        artists: artists.iter().map(|name| ArtistRef { name: name.to_string(), id: None }).collect(),
        ..SongItem::default()
    }
}

struct Desk {
    hub: Arc<LinkHub>,
    library: Arc<Library>,
    door: Door,
    dir: PathBuf,
}

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

// a computer with its pairing screen open on ports nobody else uses
async fn desk() -> Desk {
    let dir = std::env::temp_dir().join(format!("natki-link-test-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let library = Library::open(dir.join("Library.json"));
    let hub = LinkHub::new(library.clone(), LocalMusic::new(&dir));
    let to_hub = hub.clone();
    *hub.server.lock().await = Some(http::Server::start(0, Arc::new(move |req| Box::pin(to_hub.clone().route(req)))).await.unwrap());
    let to_door = hub.clone();
    let server = http::Server::start(0, Arc::new(move |req| Box::pin(to_door.clone().door(req)))).await.unwrap();
    let port = server.port;
    *hub.pairing.lock().await = Some(Pairing { code: "123456".into(), port, _server: server, firewall: None });
    let door = caller::knock(&hub.client, &format!("127.0.0.1:{port}")).await.unwrap();
    Desk { hub, library, door, dir }
}

impl Desk {
    async fn pair(&self) -> Partner {
        let code = self.hub.pairing.lock().await.as_ref().unwrap().code.text().to_string();
        caller::pair(&self.hub.client, &self.door, &code, PHONE_ID, json!({ "phoneName": "Pocket", "kind": "phone" })).await.unwrap()
    }

    async fn playlist(&self, id: &str) -> Option<Vec<String>> {
        self.library.own_playlists().await.into_iter().find(|(p, _)| p.id == id).map(|(p, _)| p.song_ids)
    }
}

// a phone as the app is one: a library, a list of what was done to it, and what it was told to remember
struct Phone {
    partner: Partner,
    have: Belongings,
    memory: Option<String>,
    last: Brought,
    asked: SyncAsk,
    removals: Removals,
    held: Option<Hold>,
}

impl Phone {
    fn new(partner: Partner, likes: &[(&str, i64)], lists: &[(&str, &str, &[&str])]) -> Self {
        let mut phone = Self { partner, have: Belongings::default(), memory: None, last: Brought::default(), asked: SyncAsk::default(), removals: Removals::Ask, held: None };
        phone.have.shelf.likes = likes.iter().map(|(s, at)| (s.to_string(), *at)).collect();
        for (id, name, songs) in lists {
            phone.have.shelf.lists.push(ShelfList { id: id.to_string(), name: name.to_string(), created_at: 50, songs: songs.iter().map(|s| s.to_string()).collect() });
        }
        phone.meet_songs();
        phone
    }

    fn meet_songs(&mut self) {
        let shelf = &self.have.shelf;
        let ids: Vec<String> = shelf.likes.iter().map(|(s, _)| s.clone()).chain(shelf.lists.iter().flat_map(|l| l.songs.clone())).chain(self.have.plays.iter().map(|p| p.song.clone())).collect();
        for id in ids {
            self.have.songs.entry(id.clone()).or_insert_with(|| song(&id, &["One, Two"]));
        }
    }

    fn did(&mut self, deed: Deed, list: &str, song: &str) {
        self.have.done.push(Done { deed, list: list.into(), song: song.into(), at: now_ms() });
    }

    async fn send(&mut self, client: &reqwest::Client) -> Result<(Pocket, SyncReply), Trouble> {
        self.meet_songs();
        let mut pocket = Pocket::open(self.memory.as_deref(), PHONE_ID, &self.partner.id);
        self.asked = pocket.ask(&self.have, self.removals, now_ms());
        let reply = caller::sync(client, &self.partner, PHONE_ID, &self.asked).await?;
        Ok((pocket, reply))
    }

    async fn sync(&mut self, client: &reqwest::Client) -> Result<(), Trouble> {
        loop {
            let (mut pocket, reply) = self.send(client).await?;
            let brought = match pocket.take(reply, &self.have, self.removals, now_ms()) {
                Ok(brought) => brought,
                Err(hold) => {
                    self.held = Some(hold);
                    return Ok(());
                }
            };
            self.memory = Some(pocket.memory());
            self.apply(brought);
            if !self.last.again {
                return Ok(());
            }
        }
    }

    async fn undo(&mut self, client: &reqwest::Client) -> Result<(), Trouble> {
        caller::undo(client, &self.partner, PHONE_ID).await?;
        let brought = Pocket::open(self.memory.as_deref(), PHONE_ID, &self.partner.id).undo(&self.have).unwrap();
        self.memory = None;
        self.apply(brought);
        Ok(())
    }

    fn apply(&mut self, brought: Brought) {
        let Belongings { shelf, lyrics, .. } = &mut self.have;
        for list in &mut shelf.lists {
            if let Some(new) = brought.renamed.get(&list.id) {
                list.id = new.clone();
            }
        }
        for (id, at) in &brought.likes {
            shelf.likes.retain(|(s, _)| s != id);
            shelf.likes.extend(at.map(|at| (id.clone(), at)));
        }
        for (id, list) in &brought.lists {
            shelf.lists.retain(|l| l.id != *id);
            shelf.lists.extend(list.clone());
        }
        for (id, ms) in &brought.offsets {
            shelf.offsets.retain(|(s, _)| s != id);
            shelf.offsets.extend((*ms != 0).then(|| (id.clone(), *ms)));
        }
        for (id, text) in &brought.lyrics {
            lyrics.retain(|l| l.song != *id);
            lyrics.extend(text.clone());
        }
        self.have.songs.extend(brought.songs.clone());
        // the app sends each play once
        self.have.plays.clear();
        self.have.done.clear();
        self.last = brought;
    }

    fn songs(&self, list: &str) -> Vec<String> {
        self.have.shelf.lists.iter().find(|l| l.id == list).map(|l| l.songs.clone()).unwrap_or_default()
    }

    fn likes(&self) -> Vec<&str> {
        let mut out: Vec<&str> = self.have.shelf.likes.iter().map(|(s, _)| s.as_str()).collect();
        out.sort();
        out
    }
}

#[tokio::test]
async fn pairing_takes_the_code_on_the_screen() {
    let desk = desk().await;
    assert_eq!((desk.door.id.as_str(), desk.door.kind.as_str()), (desk.hub.id(), KIND));
    let wrong = caller::pair(&desk.hub.client, &desk.door, "000000", PHONE_ID, json!({ "kind": "phone" })).await;
    assert_eq!(wrong, Err(Trouble::WrongCode));
    let partner = desk.pair().await;
    let kept = desk.hub.store.read().await.devices[0].clone();
    assert_eq!((kept.id.as_str(), kept.name.as_str(), kept.kind.as_str()), (PHONE_ID, "Pocket", "phone"));
    assert_eq!(kept.key, partner.key);
    assert!(caller::hello(&desk.hub.client, &partner, PHONE_ID).await.is_ok());
    // the code was used up
    let again = caller::pair(&desk.hub.client, &desk.door, "123456", "another", json!({ "kind": "phone" })).await;
    assert_eq!(again, Err(Trouble::WrongCode));
    desk.hub.close_pairing().await;
    assert_eq!(caller::knock(&desk.hub.client, &format!("127.0.0.1:{}", desk.door.port)).await, Err(Trouble::Away));
}

#[tokio::test]
async fn a_first_sync_keeps_everything_from_both_sides() {
    let desk = desk().await;
    let file = SongItem { source: Some("local".into()), ..song("pc0000000000000001", &["Me"]) };
    desk.library.toggle_like(song("a", &["Ann"])).await;
    desk.library.toggle_like(file.clone()).await;
    desk.library.create_playlist("here".into(), "Rain".into(), None, None).await;
    desk.library.add_all_to_playlist(vec![song("a", &["Ann"]), file.clone(), song("b", &["Ben"])], "here").await;
    desk.library.record_play(song("a", &["Ann"]), 1_000).await;
    let heard = now_ms() - 86_400_000;
    desk.library.record_play(song("b", &["Ben"]), heard).await;
    desk.library.record_listen(song("b", &["Ben"]), heard, 90_000).await;

    let mut phone = Phone::new(desk.pair().await, &[("c", 20)], &[("there", "Sun", &["c", "a"]), ("twin", "rain", &["a", "b"])]);
    phone.have.plays = vec![Play { song: "c".into(), at: heard + 5, ms: 60_000 }];
    phone.sync(&desk.hub.client).await.unwrap();

    // one rain instead of two, and the file stays on the computer
    assert_eq!(phone.last.renamed.get("twin").map(String::as_str), Some("here"));
    assert_eq!(phone.likes(), ["a", "c"]);
    assert_eq!((phone.songs("here"), phone.songs("there")), (vec!["a".into(), "b".into()], vec!["c".into(), "a".into()]));
    assert_eq!(phone.last.plays, [Play { song: "b".into(), at: heard, ms: 90_000 }]);
    assert!(phone.last.songs.values().all(|s| s.source.is_none()));
    assert_eq!(desk.playlist("here").await.unwrap(), ["a", file.id.as_str(), "b"]);
    assert_eq!(desk.playlist("there").await.unwrap(), ["c", "a"]);
    assert!(desk.library.is_liked("c").await && desk.library.is_liked(&file.id).await);
    // a song this computer knows keeps its own artists
    assert_eq!(desk.library.song("a").await.unwrap().artists[0].name, "Ann");
    assert!(desk.dir.join("Library.before-sync.json").exists());

    // told again, the same play still counts once, and there's nothing left to say
    phone.have.plays = vec![Play { song: "c".into(), at: heard + 5, ms: 60_000 }];
    phone.sync(&desk.hub.client).await.unwrap();
    assert!(phone.asked.marks.is_empty(), "{:?}", phone.asked.marks);
    assert_eq!(phone.last, Brought { songs: phone.last.songs.clone(), card: phone.last.card.clone(), ..Brought::default() });
    assert_eq!(desk.library.snapshot().await.recent_songs.iter().filter(|s| s.id == "c").count(), 1);
}

#[tokio::test]
async fn changes_go_both_ways_and_deleting_goes_as_far_as_asked() {
    let desk = desk().await;
    for id in ["p", "q"] {
        desk.library.create_playlist(id.into(), format!("List {id}"), None, None).await;
        desk.library.add_all_to_playlist(vec![song("a", &[]), song("b", &[])], id).await;
    }
    desk.library.toggle_like(song("a", &[])).await;
    let mut phone = Phone::new(desk.pair().await, &[], &[]);
    phone.sync(&desk.hub.client).await.unwrap();

    desk.library.remove_from_playlist("a", "p").await;
    desk.library.add_all_to_playlist(vec![song("d", &[])], "p").await;
    desk.library.toggle_like(song("a", &[])).await;
    phone.have.shelf.likes.push(("b".into(), now_ms()));
    let p = phone.have.shelf.lists.iter_mut().find(|l| l.id == "p").unwrap();
    p.songs.push("e".into());
    phone.did(Deed::PutIn, "p", "e");
    phone.sync(&desk.hub.client).await.unwrap();
    assert_eq!(desk.playlist("p").await.unwrap(), phone.songs("p"));
    assert_eq!(phone.songs("p").iter().collect::<HashSet<_>>(), ["b".to_string(), "d".into(), "e".into()].iter().collect());
    assert_eq!(phone.likes(), ["b"]);
    assert!(desk.library.is_liked("b").await && !desk.library.is_liked("a").await);

    desk.library.delete_playlist("p", false).await;
    desk.library.delete_playlist("q", true).await;
    phone.sync(&desk.hub.client).await.unwrap();
    assert!(!phone.songs("p").is_empty() && phone.songs("q").is_empty());
    assert!(desk.playlist("p").await.is_none() && desk.playlist("q").await.is_none());
}

#[tokio::test]
async fn what_was_done_on_the_phone_counts_from_when_it_was_done() {
    let desk = desk().await;
    for id in ["p", "here", "gone"] {
        desk.library.create_playlist(id.into(), format!("List {id}"), None, None).await;
        desk.library.add_all_to_playlist(vec![song("a", &[]), song("b", &[])], id).await;
    }
    desk.library.toggle_like(song("a", &[])).await;
    let mut phone = Phone::new(desk.pair().await, &[], &[]);
    phone.sync(&desk.hub.client).await.unwrap();

    // on the way, with the computer out of reach: a is let go and taken out, and two playlists are deleted
    phone.have.shelf.likes.clear();
    phone.did(Deed::Unliked, "", "a");
    phone.have.shelf.lists.retain(|l| l.id == "p");
    phone.have.shelf.lists[0].songs = vec!["b".into()];
    phone.did(Deed::TakenOut, "p", "a");
    phone.did(Deed::ListGoneHere, "here", "");
    phone.did(Deed::ListGoneEverywhere, "gone", "");
    tokio::time::sleep(Duration::from_millis(5)).await;
    // and at home a later word about one of them
    desk.library.toggle_like(song("a", &[])).await;
    desk.library.toggle_like(song("a", &[])).await;
    phone.sync(&desk.hub.client).await.unwrap();
    assert_eq!(phone.likes(), ["a"]);
    assert_eq!(desk.playlist("p").await.unwrap(), ["b"]);
    assert!(desk.playlist("here").await.is_some() && desk.playlist("gone").await.is_none());
    assert!(phone.songs("here").is_empty());
    phone.sync(&desk.hub.client).await.unwrap();
    assert!(phone.songs("here").is_empty(), "deleted only here, it isn't sent again");
}

const PHOTO: &[u8] = b"\xff\xd8 a picture";

#[tokio::test]
async fn lyrics_and_whoever_listens_come_along() {
    let desk = desk().await;
    let (old, new) = ("[00:01.00]Old\n", "[00:01.00]New\n");
    desk.library.toggle_like(song("a", &[])).await;
    crate::offline::save_lyrics(&desk.dir, "a", old).unwrap();
    crate::offline::save_lyrics(&desk.dir, "b", old).unwrap();
    let mut phone = Phone::new(desk.pair().await, &[], &[]);
    phone.have.lyrics = vec![
        LyricsText { song: "b".into(), text: new.into(), at: now_ms() + 60_000 },
        LyricsText { song: "c".into(), text: new.into(), at: 5 },
    ];
    phone.have.shelf.offsets = vec![("c".into(), 250)];
    phone.have.card = sync::Card { name: "Mai".into(), has_photo: true, photo: Some(BASE64.encode(PHOTO)) };
    // the clock here is ahead, and a word from the future is one from now
    tokio::time::sleep(Duration::from_millis(1_100)).await;
    phone.sync(&desk.hub.client).await.unwrap();
    let text = |id: &str| crate::offline::load_lyrics(&desk.dir, id);
    assert_eq!((text("a").as_deref(), text("b").as_deref(), text("c").as_deref()), (Some(old), Some(new), Some(new)));
    assert_eq!(phone.last.lyrics.iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>(), ["a"]);
    assert_eq!(desk.library.snapshot().await.lyrics_offsets.get("c"), Some(&250));
    let settings = desk.library.get_settings().await;
    assert_eq!(effective_profile_name(&settings), "Mai");
    assert_eq!(std::fs::read(avatar_file_info(&settings).unwrap().0).unwrap(), PHOTO);

    // nothing is told twice, and another name doesn't replace the one there is
    phone.have.card = sync::Card { name: "Lan".into(), has_photo: false, photo: None };
    phone.sync(&desk.hub.client).await.unwrap();
    assert!(phone.asked.lyrics.is_empty() && phone.last.lyrics.is_empty());
    assert_eq!(effective_profile_name(&desk.library.get_settings().await), "Mai");
    assert_eq!(phone.last.card.photo.as_deref(), Some(BASE64.encode(PHOTO).as_str()));
}

#[tokio::test]
async fn a_first_sync_can_be_taken_back_on_both_sides() {
    let desk = desk().await;
    desk.library.toggle_like(song("a", &[])).await;
    desk.library.create_playlist("here".into(), "Rain".into(), None, None).await;
    desk.library.add_all_to_playlist(vec![song("b", &[]), song("a", &[])], "here").await;
    crate::offline::save_lyrics(&desk.dir, "a", "[00:01.00]Old\n").unwrap();
    let mut phone = Phone::new(desk.pair().await, &[("c", 20)], &[("twin", "rain", &["a", "b"]), ("there", "Sun", &["c"])]);
    phone.have.plays = vec![Play { song: "c".into(), at: 1_000, ms: 60_000 }];
    phone.have.lyrics = vec![LyricsText { song: "c".into(), text: "[00:01.00]Mine\n".into(), at: 5 }];

    // the first answer gets lost, and it is asked again
    phone.send(&desk.hub.client).await.unwrap();
    phone.sync(&desk.hub.client).await.unwrap();
    assert!(desk.library.is_liked("c").await && desk.playlist("there").await.is_some());
    assert_eq!(phone.likes(), ["a", "c"]);

    // someone goes on listening before it is taken back
    desk.library.toggle_like(song("z", &[])).await;
    phone.have.shelf.likes.push(("y".into(), now_ms()));
    phone.undo(&desk.hub.client).await.unwrap();
    assert_eq!(phone.likes(), ["c", "y"]);
    assert_eq!((phone.songs("here"), phone.songs("there")), (vec!["a".to_string(), "b".into()], vec!["c".to_string()]));
    assert_eq!(phone.have.lyrics.iter().map(|l| l.song.as_str()).collect::<Vec<_>>(), ["c"]);
    assert!(!desk.library.is_liked("c").await && desk.library.is_liked("a").await && desk.library.is_liked("z").await);
    assert_eq!(desk.playlist("here").await.unwrap(), ["b", "a"]);
    assert!(desk.playlist("there").await.is_none());
    assert!(crate::offline::load_lyrics(&desk.dir, "c").is_none() && crate::offline::load_lyrics(&desk.dir, "a").is_some());
    assert!(desk.library.snapshot().await.recent_songs.iter().all(|s| s.id != "c"));
    // asked twice it's still fine
    caller::undo(&desk.hub.client, &phone.partner, PHONE_ID).await.unwrap();

    // and the next one is a first one again
    phone.sync(&desk.hub.client).await.unwrap();
    assert!(phone.asked.first && desk.library.is_liked("y").await);
}

// the worst that can happen to a file mustn't reach the other device
#[tokio::test]
async fn a_computer_that_lost_its_library_gets_it_back() {
    let desk = desk().await;
    desk.library.toggle_like(song("a", &[])).await;
    desk.library.create_playlist("p".into(), "Rain".into(), None, None).await;
    desk.library.add_all_to_playlist(vec![song("a", &[]), song("b", &[])], "p").await;
    let partner = desk.pair().await;
    let mut phone = Phone::new(partner, &[("c", 20)], &[]);
    phone.sync(&desk.hub.client).await.unwrap();

    let path = desk.dir.join("Library.json");
    let mut file: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    file["playlists"] = json!([]);
    file["songs"] = json!({});
    std::fs::write(&path, serde_json::to_vec(&file).unwrap()).unwrap();
    desk.library.reload().await;
    assert!(!desk.library.is_liked("a").await);

    phone.sync(&desk.hub.client).await.unwrap();
    assert_eq!(phone.likes(), ["a", "c"]);
    assert_eq!(phone.songs("p"), ["a", "b"]);
    assert!(desk.library.is_liked("a").await && desk.library.is_liked("c").await);
    assert_eq!(desk.playlist("p").await.unwrap(), ["a", "b"]);
}

#[tokio::test]
async fn sharing_can_be_switched_off_and_ends_with_the_pairing() {
    let desk = desk().await;
    desk.library.toggle_like(song("a", &[])).await;
    let mut phone = Phone::new(desk.pair().await, &[], &[]);
    desk.hub.update_device(PHONE_ID, json!({ "mirrorLibrary": false })).await;
    assert_eq!(phone.sync(&desk.hub.client).await, Err(Trouble::Off));
    desk.hub.update_device(PHONE_ID, json!({ "mirrorLibrary": true })).await;
    phone.sync(&desk.hub.client).await.unwrap();
    caller::unlink(&desk.hub.client, &phone.partner, PHONE_ID).await.unwrap();
    assert!(desk.hub.store.read().await.devices.is_empty());
    assert_eq!(phone.sync(&desk.hub.client).await, Err(Trouble::NotPaired));
    assert!(!std::fs::read_to_string(desk.dir.join("Library.json")).unwrap().contains("\"marks\""));
    assert!(desk.library.is_liked("a").await);
}

// someone else may be at the address by now, and can't pass for the computer
#[tokio::test]
async fn a_stranger_at_the_address_changes_nothing() {
    for answer in [|| Response::ok(), || Response::status(401, "")] {
        let server = http::Server::start(0, Arc::new(move |_| Box::pin(async move { answer() }))).await.unwrap();
        let partner = Partner { id: "pc".into(), name: "PC".into(), kind: KIND.into(), host: "127.0.0.1".into(), port: server.port, key: "k".into() };
        assert_eq!(caller::sync(&reqwest::Client::new(), &partner, PHONE_ID, &SyncAsk::default()).await.err(), Some(Trouble::Away));
    }
}

#[tokio::test]
async fn a_wrong_clock_is_put_right_by_itself() {
    let there = now_ms() + 3 * 3_600_000;
    let server = http::Server::start(
        0,
        Arc::new(move |req| {
            Box::pin(async move {
                let at: i64 = req.header(auth::HEADER).and_then(|h| h.split(' ').nth(2)).and_then(|t| t.parse().ok()).unwrap_or(0);
                if (at - there).abs() < 60_000 {
                    return Response::json(&json!({ "name": "Desk" }));
                }
                Response::status(401, "").with_header(auth::REFUSED_BY, "pc").with_header(auth::REFUSED_FOR, "clock").with_header(auth::REFUSED_AT, &there.to_string())
            })
        }),
    )
    .await
    .unwrap();
    let partner = Partner { id: "pc".into(), name: "PC".into(), kind: KIND.into(), host: "127.0.0.1".into(), port: server.port, key: "k".into() };
    assert_eq!(caller::hello(&reqwest::Client::new(), &partner, PHONE_ID).await, Ok("Desk".to_string()));
}

// two computers still pair and sync the way they did
#[tokio::test]
async fn two_computers_keep_in_step() {
    let (one, two) = (desk().await, desk().await);
    one.library.toggle_like(song("a", &["Ann"])).await;
    two.library.toggle_like(song("b", &["Ben"])).await;
    let address = format!("127.0.0.1:{}", one.door.port);
    let wrong = two.hub.pair(None, Some(address.clone()), "000000".into()).await;
    assert!(wrong.is_err_and(|e| e.contains("didn't match")));
    two.hub.pair(None, Some(address), "123456".into()).await.unwrap();
    for _ in 0..50 {
        if one.library.is_liked("b").await && two.library.is_liked("a").await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("the two never met");
}

// the code can be on the phone too, and after that it is the phone that calls again
#[tokio::test]
async fn a_code_typed_on_the_computer_pairs_the_same_way() {
    use crate::link::door::{Doorway, Me, News};
    let desk = desk().await;
    let mut phone = Doorway::open_at(0, Me { id: PHONE_ID.into(), name: "Pocket".into(), kind: PHONE }).await.unwrap();
    let Some(News::Code(code)) = phone.news.recv().await else { panic!("no code") };
    let view = desk.hub.pair(None, Some(format!("127.0.0.1:{}", phone.server.port)), code).await.unwrap();
    assert!(view.only_calls() && !view.live);
    let Some(News::Paired(partner)) = phone.news.recv().await else { panic!("not paired") };
    drop(phone);
    assert_eq!((partner.id.as_str(), partner.kind.as_str()), (desk.hub.id(), KIND));
    // the computer said where it takes calls
    caller::hello(&desk.hub.client, &partner, PHONE_ID).await.unwrap();
    assert!(desk.hub.state().await.devices[0].live);
}

// whatever the two do to their libraries in between, each sync leaves them the same
#[tokio::test]
async fn any_mix_of_changes_ends_in_one_library() {
    let desk = desk().await;
    let mut phone = Phone::new(desk.pair().await, &[], &[]);
    phone.removals = Removals::Apply;
    phone.sync(&desk.hub.client).await.unwrap();
    let mut dice = 7u64;
    let mut roll = |sides: u64| {
        dice = dice.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (dice >> 33) % sides
    };
    for round in 0..60 {
        for _ in 0..roll(5) {
            let (id, list) = (format!("s{}", roll(6)), format!("l{}", roll(3)));
            match roll(5) {
                0 | 1 => drop(desk.library.toggle_like(song(&id, &[])).await),
                2 if desk.playlist(&list).await.is_none() => drop(desk.library.create_playlist(list.clone(), format!("PC {list}{round}"), None, None).await),
                2 => {
                    desk.library.delete_playlist(&list, true).await;
                    if roll(3) == 0 {
                        desk.library.restore_playlist(&list).await;
                    }
                }
                3 => desk.library.remove_from_playlist(&id, &list).await,
                _ => drop(desk.library.add_all_to_playlist(vec![song(&id, &[])], &list).await),
            }
        }
        for _ in 0..roll(5) {
            let (id, list) = (format!("s{}", roll(6)), format!("l{}", roll(3)));
            let at = phone.have.shelf.lists.iter().position(|l| l.id == list);
            match (roll(4), at) {
                (0, _) if phone.likes().contains(&id.as_str()) => {
                    phone.have.shelf.likes.retain(|(s, _)| *s != id);
                    phone.did(Deed::Unliked, "", &id);
                }
                (0, _) => phone.have.shelf.likes.push((id, now_ms())),
                (1, Some(at)) => {
                    phone.have.shelf.lists.remove(at);
                    phone.did(Deed::ListGoneEverywhere, &list, "");
                }
                (1, None) => {
                    phone.have.shelf.lists.push(ShelfList { id: list.clone(), name: format!("Phone {list}{round}"), created_at: now_ms(), songs: vec![] });
                    phone.did(Deed::ListChanged, &list, "");
                }
                (2, Some(at)) if phone.have.shelf.lists[at].songs.contains(&id) => {
                    phone.have.shelf.lists[at].songs.retain(|s| *s != id);
                    phone.did(Deed::TakenOut, &list, &id);
                }
                (3, Some(at)) if !phone.have.shelf.lists[at].songs.contains(&id) => {
                    phone.have.shelf.lists[at].songs.push(id.clone());
                    phone.did(Deed::PutIn, &list, &id);
                }
                _ => {}
            }
        }
        phone.sync(&desk.hub.client).await.unwrap();
        let mut liked = Vec::new();
        for id in (0..6).map(|n| format!("s{n}")) {
            if desk.library.is_liked(&id).await {
                liked.push(id);
            }
        }
        assert_eq!(phone.likes(), liked, "round {round}");
        for id in ["l0", "l1", "l2"] {
            let there = desk.library.own_playlists().await.into_iter().find(|(p, _)| p.id == id).map(|(p, _)| (p.name, p.song_ids));
            let here = phone.have.shelf.lists.iter().find(|l| l.id == id).map(|l| (l.name.clone(), l.songs.clone()));
            assert_eq!(here, there, "round {round}");
        }
    }
}

#[tokio::test]
async fn a_playlist_takes_its_picture_along() {
    let desk = desk().await;
    let partner = desk.pair().await;
    std::fs::create_dir_all(desk.library.covers_dir()).unwrap();
    let pictures: Vec<String> = ["one", "two", "three"].iter().map(|name| desk.library.covers_dir().join(format!("{name}.jpg")).to_string_lossy().into_owned()).collect();
    for (at, path) in pictures.iter().enumerate() {
        // two of them fill an answer
        std::fs::write(path, vec![at as u8; 1 << 20]).unwrap();
        desk.library.create_playlist(format!("p{at}"), "Rain".into(), None, Some(path.clone())).await;
    }
    desk.library.create_playlist("drawn".into(), "Sun".into(), None, Some("gt".into())).await;
    let mut have: std::collections::BTreeMap<String, String> = ["p0", "p1", "p2", "drawn", "only on the phone"].iter().map(|id| (id.to_string(), String::new())).collect();

    let ask = |have: &std::collections::BTreeMap<String, String>| super::sync::CoversAsk { have: have.clone() };
    let mut got = Vec::new();
    loop {
        let reply = caller::covers(&desk.hub.client, &partner, PHONE_ID, &ask(&have)).await.unwrap();
        have.extend(reply.covers.iter().map(|c| (c.list.clone(), c.tag.clone())));
        got.extend(reply.covers);
        if !reply.more {
            break;
        }
    }
    assert_eq!(got.iter().map(|c| c.list.as_str()).collect::<Vec<_>>(), ["p0", "p1", "p2"]);
    assert_eq!(got[2].bytes(), vec![2; 1 << 20]);
    assert!(caller::covers(&desk.hub.client, &partner, PHONE_ID, &ask(&have)).await.unwrap().covers.is_empty());

    // back to its songs' covers
    desk.library.set_playlist_cover("p1", None).await;
    let reply = caller::covers(&desk.hub.client, &partner, PHONE_ID, &ask(&have)).await.unwrap();
    assert_eq!(reply.covers, [super::sync::Cover { list: "p1".into(), ..Default::default() }]);
}

#[tokio::test]
async fn accounts_wait_for_a_yes_on_the_computer_and_lists_do_not() {
    use crate::integrations::shared::Accounts;
    use crate::integrations::spotify::{SyncedPlaylist, WebSessionCapture};
    let desk = desk().await;
    let partner = desk.pair().await;
    let (here, pocket) = (Accounts::open(&desk.dir), Accounts::open(&desk.dir.join("phone")));
    let told = Arc::new(std::sync::Mutex::new(Vec::new()));
    let heard = told.clone();
    let _ = desk.hub.events.set(Box::new(move |event: &str, payload: Value| heard.lock().unwrap().push((event.to_string(), payload))));
    let playlists: HashSet<String> = ["rain".to_string()].into();
    assert!(matches!(caller::accounts(&desk.hub.client, &partner, PHONE_ID, &pocket.tell(&playlists, true)).await, Err(Trouble::TooOld)), "one without accounts");
    desk.hub.use_accounts(here.clone());
    desk.library.create_playlist("rain".into(), "Rain".into(), None, None).await;
    here.spotify.put_playlist(SyncedPlaylist { spotify_id: "s".into(), local_playlist_id: "rain".into(), last_synced_at: 5, ..Default::default() });
    pocket.spotify.set_web_session(WebSessionCapture { sp_dc: Some("x".repeat(20)), ..Default::default() }, Some("Mai".into()));

    for _ in 0..2 {
        let reply = caller::accounts(&desk.hub.client, &partner, PHONE_ID, &pocket.tell(&playlists, true)).await.unwrap();
        assert!(!reply.shares_sign_ins);
        assert!(pocket.take(reply, &playlists, true).is_empty());
    }
    assert!(!here.spotify.snapshot().connected);
    assert_eq!(pocket.spotify.playlist_entry("s").unwrap().local_playlist_id, "rain");
    let said = |event: &str| told.lock().unwrap().iter().filter(|(e, _)| e == event).count();
    assert_eq!((said("link://toast"), said("link://accounts")), (1, 0), "asked for once");

    desk.hub.update_device(PHONE_ID, json!({ "shareAccounts": true })).await;
    let reply = caller::accounts(&desk.hub.client, &partner, PHONE_ID, &pocket.tell(&playlists, true)).await.unwrap();
    assert!(reply.shares_sign_ins);
    assert_eq!(here.spotify.snapshot().display_name.as_deref(), Some("Mai"));
    assert_eq!(said("link://accounts"), 1);
    // a phone that doesn't share its own is not told ours
    let reply = caller::accounts(&desk.hub.client, &partner, PHONE_ID, &pocket.tell(&playlists, false)).await.unwrap();
    assert!(reply.spotify.signed_in.is_none());
}

// three playlists are too many to lose without a word
const THREE: [(&str, &str, &[&str]); 3] = [("p", "Rain", &["a", "b"]), ("q", "Sun", &["b"]), ("r", "Snow", &["c"])];

async fn shared_lists(desk: &Desk) -> Phone {
    let mut phone = Phone::new(desk.pair().await, &[("a", 5)], &THREE);
    phone.sync(&desk.hub.client).await.unwrap();
    phone
}

fn drop_all(phone: &mut Phone) {
    for (id, ..) in THREE {
        phone.have.shelf.lists.retain(|l| l.id != id);
        phone.did(Deed::ListGoneEverywhere, id, "");
    }
}

#[tokio::test]
async fn many_things_deleted_on_the_phone_wait_for_a_word() {
    let desk = desk().await;
    let client = desk.hub.client.clone();
    let mut phone = shared_lists(&desk).await;
    drop_all(&mut phone);
    phone.sync(&client).await.unwrap();
    assert_eq!(phone.held, Some(Hold { on_partner: true, loss: Loss { lists: 3, ..Loss::default() } }));
    assert!(desk.playlist("p").await.is_some());

    phone.removals = Removals::Keep;
    phone.sync(&client).await.unwrap();
    assert_eq!(phone.have.shelf.lists.len(), 3);
    assert_eq!(desk.playlist("p").await.unwrap(), ["a", "b"]);

    drop_all(&mut phone);
    phone.removals = Removals::Apply;
    phone.sync(&client).await.unwrap();
    assert_eq!((desk.playlist("p").await, phone.have.shelf.lists.len()), (None, 0));
}

#[tokio::test]
async fn many_things_deleted_on_the_computer_wait_for_a_word() {
    let desk = desk().await;
    let client = desk.hub.client.clone();
    let mut phone = shared_lists(&desk).await;
    for (id, ..) in THREE {
        desk.library.delete_playlist(id, true).await;
    }
    phone.sync(&client).await.unwrap();
    assert_eq!(phone.held, Some(Hold { on_partner: false, loss: Loss { lists: 3, ..Loss::default() } }));
    assert_eq!(phone.have.shelf.lists.len(), 3);

    phone.removals = Removals::Keep;
    phone.sync(&client).await.unwrap();
    // what the phone kept is told with the next one
    phone.removals = Removals::Ask;
    phone.sync(&client).await.unwrap();
    assert_eq!((desk.playlist("p").await.unwrap(), phone.have.shelf.lists.len()), (vec!["a".to_string(), "b".to_string()], 3));
}

#[tokio::test]
async fn a_deleted_playlist_comes_back_on_both() {
    let desk = desk().await;
    let client = desk.hub.client.clone();
    let mut phone = shared_lists(&desk).await;
    // the phone's own doing is kept here too
    phone.have.shelf.lists.retain(|l| l.id != "p");
    phone.did(Deed::ListGoneEverywhere, "p", "");
    phone.sync(&client).await.unwrap();
    assert_eq!(desk.library.snapshot().await.deleted_playlists.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), ["p"]);
    assert_eq!(desk.library.restore_playlist("p").await.as_deref(), Some("Rain"));
    assert!(desk.library.snapshot().await.deleted_playlists.is_empty());
    phone.sync(&client).await.unwrap();
    assert_eq!(phone.have.shelf.lists.iter().find(|l| l.id == "p").unwrap().songs, ["a", "b"]);

    // one that went from the computer alone comes back the way the phone has it by now
    desk.library.delete_playlist("q", false).await;
    let list = phone.have.shelf.lists.iter_mut().find(|l| l.id == "q").unwrap();
    list.songs.push("a".into());
    phone.did(Deed::PutIn, "q", "a");
    phone.sync(&client).await.unwrap();
    assert_eq!(desk.playlist("q").await, None);
    desk.library.restore_playlist("q").await;
    assert_eq!(desk.playlist("q").await.unwrap(), ["b", "a"]);
    phone.sync(&client).await.unwrap();
    assert!(!phone.last.again);
    assert_eq!(phone.have.shelf.lists.iter().find(|l| l.id == "q").unwrap().songs, ["b", "a"]);

    // the same on the phone
    phone.have.shelf.lists.retain(|l| l.id != "r");
    phone.did(Deed::ListGoneHere, "r", "");
    phone.sync(&client).await.unwrap();
    desk.library.add_all_to_playlist(vec![song("a", &[])], "r").await;
    phone.have.shelf.lists.push(ShelfList { id: "r".into(), name: "Snow".into(), created_at: 50, songs: vec!["c".into()] });
    phone.did(Deed::ListChanged, "r", "");
    phone.sync(&client).await.unwrap();
    assert_eq!(phone.have.shelf.lists.iter().find(|l| l.id == "r").unwrap().songs, ["c", "a"]);
    assert_eq!(desk.playlist("r").await.unwrap(), ["c", "a"]);
}

const KEY: crate::secrets::Key = [7; crate::secrets::KEY_LEN];

#[tokio::test]
async fn an_older_link_file_is_sealed_and_a_shut_keyring_costs_no_pairing() {
    let desk = desk().await;
    let partner = desk.pair().await;
    let path = desk.dir.join("Link.json");
    let on_disk = || std::fs::read_to_string(&path).unwrap() + &std::fs::read_to_string(crate::storage::backup_path(&path)).unwrap();
    assert!(on_disk().contains(&partner.key), "this desk has no keyring, like every version before");

    let (_, store) = SealedFile::load_with_key::<LinkStore>(Some(KEY), path.clone(), &LINK_SECRETS);
    assert_eq!(store.devices[0].key, partner.key);
    assert!(!on_disk().contains(&partner.key));

    let (file, store) = SealedFile::load_with_key::<LinkStore>(None, path.clone(), &LINK_SECRETS);
    assert_eq!((store.devices[0].id.as_str(), store.devices[0].key.as_str()), (PHONE_ID, ""));
    file.save(&store).unwrap();
    assert_eq!(SealedFile::load_with_key::<LinkStore>(Some(KEY), path.clone(), &LINK_SECRETS).1.devices[0].key, partner.key);
}

#[tokio::test]
async fn a_device_whose_key_is_locked_away_stays_and_lets_nobody_in() {
    let desk = desk().await;
    let partner = desk.pair().await;
    // no keyring in this process, so a sealed key is one that can't be opened
    let (file, store) = SealedFile::load_with_key::<LinkStore>(Some(KEY), desk.dir.join("Link.json"), &LINK_SECRETS);
    file.save(&store).unwrap();
    let hub = LinkHub::new(desk.library.clone(), LocalMusic::new(&desk.dir));
    let to_hub = hub.clone();
    let server = http::Server::start(0, Arc::new(move |req| Box::pin(to_hub.clone().route(req)))).await.unwrap();

    let view = hub.state().await.devices.remove(0);
    assert_eq!(view.id, PHONE_ID);
    assert!(view.sync.unwrap().message.unwrap().contains("keyring"));
    for key in [String::new(), partner.key.clone()] {
        let caller = Partner { key, port: server.port, ..partner.clone() };
        assert!(caller::hello(&hub.client, &caller, PHONE_ID).await.is_err());
    }
    assert_eq!(hub.store.read().await.devices.len(), 1);
}

#[test]
fn a_cloud_sign_in_is_sealed() {
    let dir = std::env::temp_dir().join(format!("natki-cloud-test-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("Cloud.json");
    let account = cloud::CloudAccount {
        kind: "WebDav".into(),
        password: "open sesame".into(),
        access_token: "short lived".into(),
        refresh_token: "long lived".into(),
        ..Default::default()
    };
    let state = CloudState { account: Some(account), head: 5, ..CloudState::default() };
    let (file, _) = SealedFile::load_with_key::<CloudState>(Some(KEY), path.clone(), &CLOUD_SECRETS);
    file.save(&state).unwrap();
    let raw = std::fs::read_to_string(&path).unwrap();
    assert!(!["open sesame", "short lived", "long lived"].iter().any(|secret| raw.contains(secret)));
    let (_, shut) = SealedFile::load_with_key::<CloudState>(None, path.clone(), &CLOUD_SECRETS);
    assert!(shut.head == 5 && !shut.account.unwrap().can_sign_in());
    let (_, back) = SealedFile::load_with_key::<CloudState>(Some(KEY), path, &CLOUD_SECRETS);
    assert_eq!(back.account.unwrap().refresh_token, "long lived");
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn the_cloud_only_gets_what_it_cannot_read() {
    let desk = desk().await;
    let partner = desk.pair().await;
    desk.library.toggle_like(song("a", &["Ann"])).await;
    // a cloud that keeps whatever it's given and lists it
    type Kept = Arc<std::sync::Mutex<std::collections::BTreeMap<String, Vec<u8>>>>;
    let kept = Kept::default();
    let (to_kept, stamp) = (kept.clone(), chrono::Utc::now().format("%Y%m%d-%H%M%S"));
    let server = http::Server::start(0, Arc::new(move |req| {
        let kept = to_kept.clone();
        Box::pin(async move {
            let name = req.path.rsplit('/').next().unwrap_or_default().to_string();
            let mut kept = kept.lock().unwrap();
            match req.method.as_str() {
                "PUT" => {
                    kept.insert(name, req.body.clone());
                    Response::status(201, "")
                }
                "PROPFIND" => {
                    let files: String = kept.keys().map(|n| format!("<d:response><d:href>/Natki%20Backups/{n}</d:href></d:response>")).collect();
                    Response { status: 207, ..Response::bytes(format!("<d:multistatus xmlns:d=\"DAV:\">{files}</d:multistatus>").into_bytes(), "application/xml") }
                }
                "GET" => kept.get(&name).map_or_else(|| Response::status(404, ""), |body| Response::bytes(body.clone(), "application/octet-stream")),
                _ => Response::status(201, ""),
            }
        })
    })).await.unwrap();
    let mut account = cloud::CloudAccount {
        kind: "WebDav".into(),
        server_url: format!("http://127.0.0.1:{}/", server.port),
        password: "open sesame".into(),
        auto: true,
        phone: "pocket".into(),
        from: PHONE_ID.into(),
        ..Default::default()
    };
    desk.hub.cloud.lock().await.account = Some(account.clone());
    desk.hub.cloud_tick().await;
    let (name, body) = kept.lock().unwrap().iter().next().map(|(n, b)| (n.clone(), b.clone())).expect("an upload");
    assert!(name.starts_with("natki-computer-") && name.ends_with(cloud::SEALED_FILE));
    assert!(!String::from_utf8_lossy(&body).contains("Title a"));
    let opened = cloud::open_file(&partner.key, &name, &body).unwrap();
    assert!(String::from_utf8_lossy(&opened).contains("Title a"));

    // a backup somebody else put there isn't taken in
    kept.lock().unwrap().insert(format!("natki-backup-pocket-{stamp}.zip{}", cloud::SEALED_FILE), b"PK not from the phone".to_vec());
    let device = desk.hub.store.read().await.devices[0].clone();
    let mut cloud = cloud::Cloud { account: &mut account, client: &desk.hub.client };
    let taken = desk.hub.catch_up_from_backup(&mut cloud, &device, "pocket", "").await;
    assert_eq!(taken, Err("the backup wasn't locked by the phone".into()));
}
