// a phone and a computer over a real connection on this machine, pairing and keeping one library

use super::caller::{self, Door, Partner};
use super::marks::{Marks, Shelf, ShelfList};
use super::sync::{Play, SyncAsk, SyncReply};
use super::*;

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
    *hub.pairing.lock().await = Some(Pairing { code: "123456".into(), port, _server: server });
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

// a phone's library and how far it has heard, kept the way the app will
struct Pocket {
    partner: Partner,
    marks: Marks,
    shelf: Shelf,
    plays: Vec<Play>,
    last: SyncReply,
}

impl Pocket {
    fn new(partner: Partner, likes: &[(&str, i64)], lists: &[(&str, &str, &[&str])]) -> Self {
        let mut shelf = Shelf { likes: likes.iter().map(|(s, at)| (s.to_string(), *at)).collect(), ..Shelf::default() };
        for (id, name, songs) in lists {
            shelf.lists.push(ShelfList { id: id.to_string(), name: name.to_string(), created_at: 50, songs: songs.iter().map(|s| s.to_string()).collect() });
        }
        Self { partner, marks: Marks::default(), shelf, plays: vec![], last: SyncReply::default() }
    }

    async fn sync(&mut self, client: &reqwest::Client) -> Result<(), Trouble> {
        let now = now_ms();
        self.marks.refresh(&self.shelf, PHONE_ID, now);
        let marks = self.marks.since(0, &self.partner.id);
        let songs = marks.iter().filter(|m| m.alive && !m.song.is_empty()).map(|m| song(&m.song, &["One, Two"])).collect();
        let ask = SyncAsk { epoch: self.last.epoch.clone(), since: self.last.head, plays_since: self.last.plays_head, marks, songs, plays: self.plays.clone() };
        let reply = caller::sync(client, &self.partner, PHONE_ID, &ask).await?;
        for (old, new) in &reply.same_lists {
            self.marks.rename_list(old, new);
            self.shelf.lists.iter_mut().filter(|l| l.id == *old).for_each(|l| l.id = new.clone());
        }
        let turned = self.marks.take(reply.marks.clone(), &self.partner.id, now);
        for (id, at) in turned.likes {
            self.shelf.likes.retain(|(s, _)| *s != id);
            self.shelf.likes.extend(at.map(|at| (id, at)));
        }
        for id in turned.lists {
            self.shelf.lists.retain(|l| l.id != id);
            self.shelf.lists.extend(self.marks.list(&id));
        }
        self.last = reply;
        Ok(())
    }

    fn songs(&self, list: &str) -> Vec<String> {
        self.shelf.lists.iter().find(|l| l.id == list).map(|l| l.songs.clone()).unwrap_or_default()
    }

    fn likes(&self) -> Vec<&str> {
        let mut out: Vec<&str> = self.shelf.likes.iter().map(|(s, _)| s.as_str()).collect();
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

    let mut phone = Pocket::new(desk.pair().await, &[("c", 20)], &[("there", "Sun", &["c", "a"]), ("twin", "rain", &["a", "b"])]);
    phone.plays = vec![Play { song: "c".into(), at: heard + 5, ms: 60_000 }];
    phone.sync(&desk.hub.client).await.unwrap();

    // one rain instead of two, and the file stays on the computer
    assert_eq!(phone.last.same_lists.get("twin").map(String::as_str), Some("here"));
    assert_eq!(phone.likes(), ["a", "c"]);
    assert_eq!((phone.songs("here"), phone.songs("there")), (vec!["a".into(), "b".into()], vec!["c".into(), "a".into()]));
    assert_eq!(phone.last.plays, [Play { song: "b".into(), at: heard, ms: 90_000 }]);
    assert!(phone.last.songs.iter().all(|s| s.source.is_none()));
    assert_eq!(desk.playlist("here").await.unwrap(), ["a", file.id.as_str(), "b"]);
    assert_eq!(desk.playlist("there").await.unwrap(), ["c", "a"]);
    assert!(desk.library.is_liked("c").await && desk.library.is_liked(&file.id).await);
    // a song this computer knows keeps its own artists
    assert_eq!(desk.library.song("a").await.unwrap().artists[0].name, "Ann");
    assert!(desk.dir.join("Library.before-sync.json").exists());

    // told again, the same play still counts once, and there's nothing left to say
    phone.sync(&desk.hub.client).await.unwrap();
    assert!(phone.last.marks.is_empty() && phone.last.plays.is_empty() && phone.last.songs.is_empty());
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
    let mut phone = Pocket::new(desk.pair().await, &[], &[]);
    phone.sync(&desk.hub.client).await.unwrap();

    desk.library.remove_from_playlist("a", "p").await;
    desk.library.add_all_to_playlist(vec![song("d", &[])], "p").await;
    desk.library.toggle_like(song("a", &[])).await;
    phone.shelf.likes.push(("b".into(), now_ms()));
    let p = phone.shelf.lists.iter_mut().find(|l| l.id == "p").unwrap();
    p.songs.push("e".into());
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

// the worst that can happen to a file mustn't reach the other device
#[tokio::test]
async fn a_computer_that_lost_its_library_gets_it_back() {
    let desk = desk().await;
    desk.library.toggle_like(song("a", &[])).await;
    desk.library.create_playlist("p".into(), "Rain".into(), None, None).await;
    desk.library.add_all_to_playlist(vec![song("a", &[]), song("b", &[])], "p").await;
    let partner = desk.pair().await;
    let mut phone = Pocket::new(partner, &[("c", 20)], &[]);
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
    let mut phone = Pocket::new(desk.pair().await, &[], &[]);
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
