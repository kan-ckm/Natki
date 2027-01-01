use super::*;

#[test]
fn only_an_early_leave_counts_as_a_skip() {
    let song = |secs: i64| SongItem {
        id: "s".into(),
        title: "Song".into(),
        artists: vec![],
        album: None,
        duration: Some(secs),
        thumbnail: String::new(),
        explicit: false,
        music_video_type: None,
        source: None,
    };
    assert!(is_skip(&song(200), 8_000));
    assert!(!is_skip(&song(200), 100));
    assert!(!is_skip(&song(200), 45_000));
    assert!(!is_skip(&song(30), 8_000));
    assert!(!is_skip(&song(50), 28_000));
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mochy-lib-test-{tag}-{}", Uuid::new_v4()));
    let _ = fs::create_dir_all(&dir);
    dir
}

#[tokio::test]
async fn a_device_playlist_stays_in_my_playlists_across_syncs() {
    let dir = temp_dir("shown-mirrored");
    let path = dir.join("Library.json");
    let lib = Library::open(path.clone());
    let song = SongItem {
        id: "s1".into(),
        title: "Song".into(),
        artists: vec![],
        album: None,
        duration: Some(180),
        thumbnail: String::new(),
        explicit: false,
        music_video_type: None,
        source: None,
    };
    let remote = || RemoteLibrary {
        songs: HashMap::from([("s1".to_string(), song.clone())]),
        playlists: vec![RemotePlaylist { id: "gym".into(), name: "Gym".into(), song_ids: vec!["s1".into()], cover: None, description: None, cover_bytes: None }],
        ..RemoteLibrary::default()
    };
    lib.apply_remote("phone", "Pixel", remote(), 0).await;
    let id = "link:phone:gym";
    assert!(!lib.snapshot().await.device_playlists[0].in_my_playlists);

    assert!(lib.toggle_in_my_playlists(id).await);
    lib.apply_remote("phone", "Pixel", remote(), 1).await;
    assert!(lib.snapshot().await.device_playlists[0].in_my_playlists, "a sync replaces the mirrors but keeps the choice");
    assert!(Library::open(path.clone()).snapshot().await.device_playlists[0].in_my_playlists, "the choice is saved");

    assert!(!lib.toggle_in_my_playlists(id).await);
    assert!(!lib.snapshot().await.device_playlists[0].in_my_playlists);

    lib.toggle_in_my_playlists(id).await;
    lib.forget_device("phone").await;
    lib.apply_remote("phone", "Pixel", remote(), 2).await;
    assert!(!lib.snapshot().await.device_playlists[0].in_my_playlists, "unpairing clears the device's choices");
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn old_library_without_cover_loads_and_preserves_unknown_fields() {
    let dir = temp_dir("compat");
    let path = dir.join("Library.json");
    let legacy = serde_json::json!({
        "playlists": [{
            "id": "p1",
            "name": "Late night",
            "createdAt": 100,
            "songIds": [],
            "isPinned": true,
            "futureTag": "keep-me"
        }],
        "futureTopLevel": 42
    });
    fs::write(&path, serde_json::to_string_pretty(&legacy).unwrap()).unwrap();

    let lib = Library::open(path.clone());
    let snap = lib.snapshot().await;
    assert_eq!(snap.playlists.len(), 1);
    assert_eq!(snap.playlists[0].cover, None);

    assert!(lib.set_playlist_cover("p1", Some("bl".into())).await);
    let reloaded = Library::open(path.clone());
    let snap2 = reloaded.snapshot().await;
    assert_eq!(snap2.playlists[0].cover.as_deref(), Some("bl"));

    let saved: serde_json::Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(saved["futureTopLevel"], 42);
    assert_eq!(saved["playlists"][0]["futureTag"], "keep-me");
    assert_eq!(saved["playlists"][0]["cover"], "bl");

    let _ = fs::remove_dir_all(&dir);
}

fn heard(lib: &Library) -> Arc<std::sync::Mutex<Vec<LibraryNotice>>> {
    let notices = Arc::new(std::sync::Mutex::new(Vec::new()));
    let sink = notices.clone();
    lib.on_notice(move |n| sink.lock().unwrap().push(n));
    notices
}

#[tokio::test]
async fn damaged_library_is_restored_and_never_overwritten_by_an_empty_one() {
    let dir = temp_dir("damaged");
    let path = dir.join("Library.json");
    let lib = Library::open(path.clone());
    assert!(heard(&lib).lock().unwrap().is_empty(), "a first start says nothing");
    lib.create_playlist("p1".into(), "First".into(), None, None).await;
    lib.create_playlist("p2".into(), "Second".into(), None, None).await;
    fs::write(&path, b"{\"playlists\":[{\"id\"").unwrap();

    let lib = Library::open(path.clone());
    assert_eq!(*heard(&lib).lock().unwrap(), vec![LibraryNotice::RestoredBackup]);
    assert_eq!(lib.snapshot().await.playlists.len(), 1);
    lib.create_playlist("p3".into(), "Third".into(), None, None).await;
    let again = Library::open(path.clone());
    assert!(heard(&again).lock().unwrap().is_empty());
    assert_eq!(again.snapshot().await.playlists.len(), 2);
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn an_entry_from_a_newer_version_does_not_wipe_the_library() {
    let dir = temp_dir("newer");
    let path = dir.join("Library.json");
    let raw = r#"{"playlists":[{"id":"p1","name":"Mine","createdAt":1,"songIds":[],"isPinned":false}],"savedCollections":[{"kind":"podcast","id":"x"}],"futureTopLevel":42}"#;
    fs::write(&path, raw).unwrap();
    let lib = Library::open(path.clone());
    assert_eq!(*heard(&lib).lock().unwrap(), vec![LibraryNotice::PartlyRead]);
    lib.create_playlist("p2".into(), "Second".into(), None, None).await;
    let saved: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(saved["playlists"].as_array().unwrap().len(), 2);
    assert_eq!(saved["futureTopLevel"], 42);
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn failed_saves_are_told_once_and_not_undone_by_a_reload() {
    let dir = temp_dir("fails");
    let path = dir.join("Library.json");
    let lib = Library::open(path.clone());
    lib.create_playlist("p1".into(), "First".into(), None, None).await;
    let notices = heard(&lib);
    // a folder where the temp file goes makes every save fail, for root too
    let in_the_way = dir.join("Library.json.tmp");
    fs::create_dir_all(&in_the_way).unwrap();
    lib.create_playlist("p2".into(), "Second".into(), None, None).await;
    lib.create_playlist("p3".into(), "Third".into(), None, None).await;
    lib.reload().await;
    assert_eq!(lib.snapshot().await.playlists.len(), 3);
    assert_eq!(*notices.lock().unwrap(), vec![LibraryNotice::SaveFailed]);
    fs::remove_dir(&in_the_way).unwrap();
    lib.create_playlist("p4".into(), "Fourth".into(), None, None).await;
    assert_eq!(Library::open(path.clone()).snapshot().await.playlists.len(), 4);
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn unreadable_library_is_left_alone() {
    let dir = temp_dir("unreadable");
    let path = dir.join("Library.json");
    fs::create_dir_all(&path).unwrap();
    let lib = Library::open(path.clone());
    assert_eq!(*heard(&lib).lock().unwrap(), vec![LibraryNotice::Unreadable]);
    lib.create_playlist("p1".into(), "First".into(), None, None).await;
    lib.reload().await;
    assert_eq!(lib.snapshot().await.playlists.len(), 1, "it still works until the app closes");
    assert!(path.is_dir());
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn reload_picks_up_what_another_app_saved() {
    let dir = temp_dir("reload");
    let path = dir.join("Library.json");
    let (here, there) = (Library::open(path.clone()), Library::open(path.clone()));
    there.create_playlist("p1".into(), "Elsewhere".into(), None, None).await;
    here.reload().await;
    assert_eq!(here.snapshot().await.playlists.len(), 1);
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn clearing_or_replacing_cover_cleans_up_managed_file() {
    let dir = temp_dir("cleanup");
    let path = dir.join("Library.json");
    let lib = Library::open(path.clone());
    let created = lib.create_playlist(new_playlist_id(), "Road trip".into(), None, None).await;

    let covers = lib.covers_dir();
    fs::create_dir_all(&covers).unwrap();
    let first = covers.join("img.first.jpg");
    let second = covers.join("img.second.jpg");
    fs::write(&first, b"a").unwrap();
    fs::write(&second, b"b").unwrap();

    assert!(lib.set_playlist_cover(&created.id, Some(first.to_string_lossy().into_owned())).await);
    assert!(first.exists());

    assert!(lib.set_playlist_cover(&created.id, Some(second.to_string_lossy().into_owned())).await);
    assert!(!first.exists());
    assert!(second.exists());

    assert!(lib.set_playlist_cover(&created.id, None).await);
    assert!(!second.exists());
    let saved: serde_json::Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert!(saved["playlists"][0].get("cover").is_none());

    let _ = fs::remove_dir_all(&dir);
}

fn yt_song(id: &str, secs: i64) -> SongItem {
    SongItem {
        id: id.into(),
        title: format!("Song {id}"),
        artists: vec![],
        album: None,
        duration: Some(secs),
        thumbnail: String::new(),
        explicit: false,
        music_video_type: None,
        source: None,
    }
}

#[tokio::test]
async fn a_listen_goes_out_at_the_moment_its_play_was_counted() {
    let dir = temp_dir("listen");
    let lib = Library::open(dir.join("Library.json"));
    let at = Library::now_ms() - 120_000;
    lib.record_play(yt_song("a", 200), at).await;
    lib.record_listen(yt_song("a", 200), at, 95_000).await;
    // a checkpoint that lost the race with the song's end doesn't count it twice
    lib.record_listen(yt_song("a", 200), at, 95_000).await;
    let (entries, _, _) = lib.journal_since(0).await;
    assert_eq!(entries.len(), 1);
    assert_eq!((entries[0].at, entries[0].play_time), (at, 95_000));
    let store = lib.data.read().await;
    assert_eq!(store.events.len(), 1);
    assert_eq!(store.events[0].play_time, 95_000);
    assert_eq!(store.songs["a"].listened_ms, 95_000);
    drop(store);
    // the same play coming back from the phone is the one already here
    let remote = RemoteLibrary { events: vec![("a".into(), at, 95_000)], ..Default::default() };
    lib.apply_remote("phone", "Phone", remote, 1).await;
    assert_eq!(lib.data.read().await.events.len(), 1);
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn a_song_cut_off_by_quitting_is_counted_next_time() {
    let dir = temp_dir("pending");
    let path = dir.join("Library.json");
    let at = Library::now_ms() - 60_000;
    {
        let lib = Library::open(path.clone());
        lib.record_play(yt_song("b", 240), at).await;
        lib.checkpoint_listen(&PendingListen { song: yt_song("b", 240), started_at: at, listened_ms: 60_000 });
    }
    let lib = Library::open(path);
    lib.finish_pending_listen().await;
    let (entries, _, _) = lib.journal_since(0).await;
    assert_eq!(entries.len(), 1);
    assert_eq!((entries[0].song_id.as_str(), entries[0].at, entries[0].play_time), ("b", at, 60_000));
    assert!(!dir.join("PendingListen.json").exists());
    // nothing left over to count again
    lib.finish_pending_listen().await;
    assert_eq!(lib.journal_since(0).await.0.len(), 1);
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn the_recap_counts_time_really_heard() {
    let dir = temp_dir("recap");
    let lib = Library::open(dir.join("Library.json"));
    let now = Library::now_ms();
    let remote = RemoteLibrary {
        songs: [("c".to_string(), yt_song("c", 300)), ("d".to_string(), yt_song("d", 180))].into_iter().collect(),
        // one play heard for two minutes, one with no time said, which falls back to the song's three minutes
        events: vec![("c".into(), now - 1_000, 120_000), ("d".into(), now - 2_000, 0)],
        ..Default::default()
    };
    lib.apply_remote("phone", "Phone", remote, 0).await;
    let recap = lib.snapshot().await.recap;
    // start of month could fall between the two, only check when both are in it
    if recap.plays == 2 {
        assert_eq!(recap.minutes, 5);
    }
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn all_library_songs_deduplicates_and_skips_local() {
    let dir = temp_dir("all-songs");
    let lib = Library::open(dir.join("Library.json"));
    let mut local = yt_song("local1", 180);
    local.source = Some("local".into());
    let mut linked = yt_song("link1", 180);
    linked.source = Some("link:phone".into());
    let s1 = yt_song("s1", 180);
    let s2 = yt_song("s2", 200);
    let s3 = yt_song("s3", 210);
    {
        let mut store = lib.data.write().await;
        store.songs.insert("s1".into(), LibrarySong { id: "s1".into(), item: s1.clone(), liked_at: Some(20), last_played_at: None, play_count: 0, listened_ms: 0 });
        store.songs.insert("s2".into(), LibrarySong { id: "s2".into(), item: s2.clone(), liked_at: Some(10), last_played_at: None, play_count: 0, listened_ms: 0 });
        store.songs.insert("s3".into(), LibrarySong { id: "s3".into(), item: s3.clone(), liked_at: None, last_played_at: None, play_count: 0, listened_ms: 0 });
        store.songs.insert("local1".into(), LibrarySong { id: "local1".into(), item: local, liked_at: Some(30), last_played_at: None, play_count: 0, listened_ms: 0 });
        store.songs.insert("link1".into(), LibrarySong { id: "link1".into(), item: linked, liked_at: None, last_played_at: None, play_count: 0, listened_ms: 0 });
        store.playlists.push(LocalPlaylist {
            id: "pl1".into(),
            name: "Test".into(),
            created_at: 1,
            song_ids: vec!["s1".into(), "s3".into(), "link1".into(), "s2".into()],
            is_pinned: false,
            cover: None,
            description: None,
            source: None,
            extra: HashMap::new(),
        });
    }
    let ids: Vec<String> = lib.all_library_songs().await.into_iter().map(|s| s.id).collect();
    assert_eq!(ids, vec!["s1", "s2", "s3"]);
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn like_songs_batch_and_undo_are_idempotent() {
    let dir = temp_dir("spotify-batch-undo");
    let lib = Library::open(dir.join("Library.json"));
    let s1 = yt_song("sp1", 180);
    let s2 = yt_song("sp2", 200);
    let s3 = yt_song("sp3", 210);
    let existing = yt_song("existing", 190);

    lib.toggle_like(existing.clone()).await;
    let existing_liked_at = lib.data.read().await.songs["existing"].liked_at;

    let first = lib.like_songs_batch(vec![s1.clone(), s2.clone()]).await;
    assert_eq!(first, vec!["sp1", "sp2"]);
    let sp1_liked_at = lib.data.read().await.songs["sp1"].liked_at;

    // liking again keeps original timestamp and only reports newly-liked songs
    let second = lib.like_songs_batch(vec![s1.clone(), s3.clone()]).await;
    assert_eq!(second, vec!["sp3"]);
    assert_eq!(lib.data.read().await.songs["sp1"].liked_at, sp1_liked_at);

    lib.create_playlist("user-pl".into(), "User PL".into(), None, None).await;
    let added_existing = lib.add_all_to_playlist_returning_new(vec![existing.clone(), s3.clone()], "user-pl").await;
    assert_eq!(added_existing, vec!["existing", "sp3"]);
    lib.create_playlist("sp-pl".into(), "Spotify PL".into(), None, None).await;
    let added_sp = lib.add_all_to_playlist_returning_new(vec![s1.clone(), s2.clone()], "sp-pl").await;
    assert_eq!(added_sp, vec!["sp1", "sp2"]);

    let reverted = lib
        .undo_spotify_sync(&second, &["sp-pl".into()], &[("user-pl".into(), vec!["sp3".into()])])
        .await;
    assert_eq!(reverted, 3);
    assert_eq!(lib.data.read().await.songs["existing"].liked_at, existing_liked_at);
    assert!(lib.is_liked("sp1").await);
    assert!(!lib.is_liked("sp3").await);
    let snap = lib.snapshot().await;
    assert_eq!(snap.playlists.len(), 1);
    assert_eq!(snap.playlists[0].id, "user-pl");
    assert_eq!(snap.playlists[0].song_ids, vec!["existing"]);
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn saved_collections_toggle_order_and_persist() {
    let dir = temp_dir("saved-collections");
    let path = dir.join("Library.json");
    let lib = Library::open(path.clone());

    assert!(lib
        .toggle_saved_collection(
            "PL1".into(),
            SavedCollectionKind::Playlist,
            "Late Night".into(),
            Some("YouTube Music".into()),
            Some("https://cover/pl1".into()),
        )
        .await);
    // ensure strictly later saved_at so ordering assertion is deterministic
    tokio::time::sleep(std::time::Duration::from_millis(2)).await;
    assert!(lib
        .toggle_saved_collection(
            "MPREb_1".into(),
            SavedCollectionKind::Album,
            "After Hours".into(),
            Some("The Weeknd · 2020".into()),
            Some("  ".into()),
        )
        .await);

    let reopened = Library::open(path);
    let snap = reopened.snapshot().await;
    assert_eq!(snap.saved_collections.len(), 2);
    assert_eq!(snap.saved_collections[0].id, "MPREb_1");
    assert_eq!(snap.saved_collections[0].cover, None);
    assert_eq!(snap.saved_collections[1].id, "PL1");
    assert!(snap.is_collection_saved(SavedCollectionKind::Playlist, "PL1"));
    assert!(snap.is_collection_saved(SavedCollectionKind::Album, "MPREb_1"));
    assert!(!snap.is_collection_saved(SavedCollectionKind::Playlist, "MPREb_1"));

    // local playlists are never duplicated as saved external collections
    reopened.create_playlist("local-pl".into(), "Mine".into(), None, None).await;
    assert!(!reopened
        .toggle_saved_collection("local-pl".into(), SavedCollectionKind::Playlist, "Mine".into(), None, None)
        .await);

    // saved collections support pinning and custom cover styles/paths
    assert!(reopened.set_playlist_cover("PL1", Some("bl".into())).await);
    reopened.toggle_pin("PL1").await;
    assert_eq!(reopened.saved_custom_cover(SavedCollectionKind::Playlist, "PL1").await.as_deref(), Some("bl"));
    let snap = Library::open(dir.join("Library.json")).snapshot().await;
    let pl1 = snap.saved_collections.iter().find(|c| c.id == "PL1").unwrap();
    assert!(pl1.is_pinned);
    assert_eq!(pl1.custom_cover.as_deref(), Some("bl"));

    // toggling or removing cleans up cleanly
    assert!(!reopened
        .toggle_saved_collection("PL1".into(), SavedCollectionKind::Playlist, "Late Night".into(), None, None)
        .await);
    assert!(reopened.remove_saved_collection(SavedCollectionKind::Album, "MPREb_1").await);
    assert!(!reopened.remove_saved_collection(SavedCollectionKind::Album, "MPREb_1").await);
    let snap = reopened.snapshot().await;
    assert!(snap.saved_collections.is_empty());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn legacy_library_json_without_saved_collections_deserializes() {
    let legacy = r#"{"songs":{},"playlists":[],"events":[]}"#;
    let parsed: StoreData = serde_json::from_str(legacy).unwrap();
    assert!(parsed.saved_collections.is_empty());
    assert!(parsed.followed_artists.is_empty());
    assert!(parsed.liked_order.is_empty());
}

#[tokio::test]
async fn followed_artists_toggle_pin_refresh_and_persist() {
    let dir = std::env::temp_dir().join(format!("natki-follow-artist-{}", uuid::Uuid::new_v4()));
    let path = dir.join("Library.json");
    let lib = Library::open(path.clone());

    assert!(
        !lib.toggle_follow_artist("  ".into(), "Empty".into(), None, None).await
    );
    assert!(
        lib.toggle_follow_artist(
            "UC111".into(),
            "Artist One".into(),
            Some("https://img/1".into()),
            Some("1M subscribers".into()),
        )
        .await
    );
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    assert!(
        lib.toggle_follow_artist("UC222".into(), "Artist Two".into(), None, None).await
    );

    let snap = lib.snapshot().await;
    assert_eq!(snap.followed_artists.len(), 2);
    assert!(snap.is_artist_followed("UC111"));
    assert_eq!(snap.followed_artists[0].id, "UC222");

    assert_eq!(lib.toggle_pin_artist("UC111").await, Some(true));
    let changed = lib
        .update_followed_artist_meta(
            "UC111",
            Some("Artist One Updated".into()),
            None,
            Some("2M subscribers".into()),
        )
        .await;
    assert!(changed);
    assert!(
        !lib.update_followed_artist_meta(
            "UC111",
            Some("Artist One Updated".into()),
            None,
            Some("2M subscribers".into()),
        )
        .await
    );
    assert!(
        !lib.update_followed_artist_meta("UC999", Some("Ghost".into()), None, None).await
    );

    let reopened = Library::open(path);
    let snap2 = reopened.snapshot().await;
    assert_eq!(snap2.followed_artists[0].id, "UC111");
    assert!(snap2.followed_artists[0].is_pinned);
    assert_eq!(snap2.followed_artists[0].name, "Artist One Updated");
    assert_eq!(snap2.followed_artists[0].thumbnail.as_deref(), Some("https://img/1"));
    assert_eq!(snap2.followed_artists[0].subscribers.as_deref(), Some("2M subscribers"));

    assert!(
        !reopened.toggle_follow_artist("UC111".into(), "Artist One Updated".into(), None, None).await
    );
    assert!(!reopened.snapshot().await.is_artist_followed("UC111"));

    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn listening_prioritizes_followed_artists_in_top_artists() {
    let dir = std::env::temp_dir().join(format!("natki-follow-listen-{}", uuid::Uuid::new_v4()));
    let lib = Library::open(dir.join("Library.json"));

    lib.toggle_follow_artist("UCfollow1".into(), "Followed One".into(), None, None).await;
    lib.toggle_follow_artist("UCfollow2".into(), "Followed Pinned".into(), None, None).await;
    lib.toggle_pin_artist("UCfollow2").await;

    let listen = lib.listening().await;
    assert_eq!(listen.top_artists.len(), 2);
    assert_eq!(listen.top_artists[0].0, "UCfollow2");
    assert_eq!(listen.top_artists[0].2, 6);
    assert_eq!(listen.top_artists[1].0, "UCfollow1");
    assert_eq!(listen.top_artists[1].2, 4);

    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn backup_v2_roundtrips_followed_artists_merge_and_replace() {
    let dir1 = std::env::temp_dir().join(format!("natki-bk-fa-1-{}", uuid::Uuid::new_v4()));
    let dir2 = std::env::temp_dir().join(format!("natki-bk-fa-2-{}", uuid::Uuid::new_v4()));
    let lib1 = Library::open(dir1.join("Library.json"));
    let lib2 = Library::open(dir2.join("Library.json"));

    lib1.toggle_follow_artist("UCa".into(), "Alpha".into(), None, None).await;
    lib1.toggle_follow_artist("UCb".into(), "Beta".into(), None, None).await;
    lib1.create_playlist("pf1".into(), "One".into(), None, None).await;
    lib1.create_playlist("pf2".into(), "Two".into(), None, None).await;
    lib1.create_folder("f_night".into(), "Night".into(), vec!["pf1".into(), "pf2".into()]).await;
    let exported = lib1.export_backup(crate::backup::BackupScope::all(), &[]).await.unwrap();
    let preview = Library::preview_backup(&exported, "b.json".into(), "/b.json".into()).unwrap();
    assert_eq!(preview.summary.followed_artists, 2);
    assert_eq!(preview.summary.playlist_folders, 1);
    assert!(preview.available.library);

    lib2.toggle_follow_artist("UCb".into(), "Beta Existing".into(), None, None).await;
    lib2.toggle_follow_artist("UCc".into(), "Gamma".into(), None, None).await;
    lib2.create_playlist("pf1".into(), "One".into(), None, None).await;
    lib2.create_folder("f_local".into(), "Local Vibe".into(), vec!["pf1".into()]).await;
    let (merged, _) = lib2
        .import_backup(&exported, crate::backup::BackupScope::all(), crate::backup::BackupMode::Merge)
        .await
        .unwrap();
    assert_eq!(merged.followed_artists.len(), 3);
    let beta = merged.followed_artists.iter().find(|a| a.id == "UCb").unwrap();
    assert_eq!(beta.name, "Beta Existing");
    assert_eq!(merged.playlist_folders.len(), 2);
    // pf1 stays in existing f_local; incoming f_night gets only unassigned pf2
    assert_eq!(
        merged.playlist_folders.iter().find(|f| f.id == "f_night").unwrap().playlist_ids,
        vec!["pf2"]
    );

    let (replaced, _) = lib2
        .import_backup(&exported, crate::backup::BackupScope::all(), crate::backup::BackupMode::Replace)
        .await
        .unwrap();
    assert_eq!(replaced.followed_artists.len(), 2);
    assert!(!replaced.is_artist_followed("UCc"));
    assert_eq!(replaced.playlist_folders.len(), 1);
    assert_eq!(replaced.playlist_folders[0].id, "f_night");
    assert_eq!(replaced.playlist_folders[0].playlist_ids, vec!["pf1", "pf2"]);

    let _ = fs::remove_dir_all(&dir1);
    let _ = fs::remove_dir_all(&dir2);
}

#[tokio::test]
async fn release_radar_baseline_new_release_seen_and_batch_follow() {
    let dir = std::env::temp_dir().join(format!("natki-release-radar-{}", uuid::Uuid::new_v4()));
    let lib = Library::open(dir.join("Library.json"));

    let added = lib
        .follow_artists_batch(vec![
            ("UCa".into(), "Alpha".into(), Some("https://img/a".into()), None),
            ("UCa".into(), "Alpha Dup".into(), None, None),
            ("  ".into(), "Empty".into(), None, None),
            ("UCb".into(), "Beta".into(), None, None),
        ])
        .await;
    assert_eq!(added, 2);

    let due = lib.due_release_check_artists(60_000, 10).await;
    assert_eq!(due.len(), 2);

    // First discovery sets a quiet baseline (not marked unseen)
    let rel1 = ArtistRelease {
        browse_id: "MPRE1".into(),
        playlist_id: None,
        title: "First Album".into(),
        year: Some(2025),
        cover: None,
        explicit: false,
        discovered_at: 100,
    };
    let (changed, newly_unseen) = lib.record_artist_release("UCa", Some(rel1), false).await;
    assert!(changed && !newly_unseen);
    assert_eq!(lib.snapshot().await.unseen_release_count(), 0);
    // Recently checked artist drops out of due list
    assert_eq!(lib.due_release_check_artists(60_000, 10).await.len(), 1);

    // New browse_id triggers unseen flag
    let rel2 = ArtistRelease {
        browse_id: "MPRE2".into(),
        playlist_id: None,
        title: "Brand New Single".into(),
        year: Some(2026),
        cover: Some("https://img/new".into()),
        explicit: false,
        discovered_at: 200,
    };
    let (changed, newly_unseen) = lib.record_artist_release("UCa", Some(rel2), false).await;
    assert!(changed && newly_unseen);
    let snap = lib.snapshot().await;
    assert_eq!(snap.unseen_release_count(), 1);
    assert_eq!(snap.followed_artists[0].id, "UCa");

    // Mark seen clears flag
    assert!(lib.mark_artist_release_seen("UCa").await);
    assert!(!lib.mark_artist_release_seen("UCa").await);
    assert_eq!(lib.snapshot().await.unseen_release_count(), 0);

    // Second unseen release cleared by mark_all_releases_seen
    let rel3 = ArtistRelease {
        browse_id: "MPRE3".into(),
        playlist_id: None,
        title: "Another Drop".into(),
        year: Some(2026),
        cover: None,
        explicit: false,
        discovered_at: 300,
    };
    let (_, newly_unseen) = lib.record_artist_release("UCa", Some(rel3), false).await;
    assert!(newly_unseen);
    assert!(lib.mark_all_releases_seen().await);
    assert_eq!(lib.snapshot().await.unseen_release_count(), 0);

    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn playlist_folders_crud_reorder_ungroup_and_prune() {
    let dir = std::env::temp_dir().join(format!("natki-pl-folders-{}", uuid::Uuid::new_v4()));
    let path = dir.join("Library.json");
    let lib = Library::open(path.clone());

    lib.create_playlist("p1".into(), "Chill".into(), None, None).await;
    lib.create_playlist("p2".into(), "Lo-fi".into(), None, None).await;
    lib.create_playlist("p3".into(), "Gym".into(), None, None).await;

    assert!(lib.create_folder("f1".into(), "Night Vibe".into(), vec!["p1".into()]).await);
    assert!(lib.create_folder("f2".into(), "Workout".into(), vec!["p3".into()]).await);
    assert!(!lib.create_folder("f3".into(), "   ".into(), vec![]).await);

    // move p2 into f1 before p1
    assert!(lib.move_playlist_to_folder("p2", Some("f1"), Some("p1"), false).await);
    assert_eq!(lib.snapshot().await.playlist_folders[0].playlist_ids, vec!["p2", "p1"]);

    // collapse + rename + reorder folders
    assert!(lib.toggle_folder_collapsed("f1").await);
    assert!(lib.rename_folder("f1", "Midnight".into()).await);
    assert!(lib.move_folder("f2", "f1").await);

    // persist across reopen
    let reopened = Library::open(path);
    let snap = reopened.snapshot().await;
    assert_eq!(snap.playlist_folders.iter().map(|f| f.id.as_str()).collect::<Vec<_>>(), vec!["f2", "f1"]);
    assert_eq!(snap.playlist_folders[1].name, "Midnight");
    assert!(snap.playlist_folders[1].collapsed);

    // moving p3 out of f2 into collapsed f1 expands f1 and auto-removes emptied f2 (Discord behavior)
    assert!(reopened.move_playlist_to_folder("p3", Some("f1"), None, false).await);
    let snap = reopened.snapshot().await;
    assert_eq!(snap.playlist_folders.len(), 1);
    assert!(!snap.playlist_folders[0].collapsed);
    assert_eq!(snap.playlist_folders[0].playlist_ids, vec!["p2", "p1", "p3"]);

    // reorder inside folder with after=true
    assert!(reopened.move_playlist_to_folder("p2", Some("f1"), Some("p3"), true).await);
    assert_eq!(reopened.snapshot().await.playlist_folders[0].playlist_ids, vec!["p1", "p3", "p2"]);

    // drag out to root removes it from folder without deleting playlist
    assert!(reopened.move_playlist_to_folder("p2", None, None, false).await);
    assert_eq!(reopened.snapshot().await.playlist_folders[0].playlist_ids, vec!["p1", "p3"]);
    assert_eq!(reopened.snapshot().await.playlists.len(), 3);

    // deleting playlist prunes it from folder
    reopened.delete_playlist("p1", true).await;
    assert_eq!(reopened.snapshot().await.playlist_folders[0].playlist_ids, vec!["p3"]);

    // deleting folder ungroups without deleting playlists
    assert!(reopened.delete_folder("f1").await);
    assert!(reopened.snapshot().await.playlists.iter().any(|p| p.id == "p3"));
    assert!(!reopened.snapshot().await.playlist_folders.iter().any(|f| f.id == "f1"));

    // Discord-style direct grouping of two playlists into a new folder
    assert!(reopened.group_playlists_into_folder("fg".into(), "Vibe".into(), "p2".into(), "p3".into()).await);
    assert!(!reopened.group_playlists_into_folder("fg2".into(), "Bad".into(), "p2".into(), "p2".into()).await);
    let snap = reopened.snapshot().await;
    assert_eq!(snap.playlist_folders.len(), 1);
    assert_eq!(snap.playlist_folders[0].playlist_ids, vec!["p2", "p3"]);

    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn add_all_report_skips_exact_and_normalized_duplicates() {
    let dir = std::env::temp_dir().join(format!("natki-dedupe-{}", uuid::Uuid::new_v4()));
    let lib = Library::open(dir.join("Library.json"));
    lib.create_playlist("p1".into(), "Mix".into(), None, None).await;
    let mk = |id: &str, title: &str, artist: &str| SongItem {
        id: id.into(),
        title: title.into(),
        artists: vec![crate::youtube::models::ArtistRef { name: artist.into(), id: None }],
        album: None,
        duration: Some(180),
        thumbnail: String::new(),
        explicit: false,
        music_video_type: None,
        source: None,
    };
    let r1 = lib.add_all_to_playlist_report(vec![mk("id1", "Night Drive", "M83")], "p1").await;
    assert_eq!(r1, AddToPlaylistReport { added: 1, skipped_duplicates: 0 });
    let r2 = lib
        .add_all_to_playlist_report(
            vec![
                mk("id1", "Night Drive", "M83"),
                mk("id2", "  night   drive ", "m83"),
                mk("id3", "Midnight City", "M83"),
            ],
            "p1",
        )
        .await;
    assert_eq!(r2, AddToPlaylistReport { added: 1, skipped_duplicates: 2 });
    assert_eq!(lib.snapshot().await.playlists[0].song_ids, vec!["id1", "id3"]);
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn library_doctor_detects_and_repairs_all_issue_kinds() {
    let dir = std::env::temp_dir().join(format!("natki-doctor-{}", uuid::Uuid::new_v4()));
    let lib = Library::open(dir.join("Library.json"));
    lib.create_playlist("p1".into(), "Mix".into(), None, None).await;
    let song = |id: &str, title: &str, artist: &str| SongItem {
        id: id.into(),
        title: title.into(),
        artists: vec![crate::youtube::models::ArtistRef { name: artist.into(), id: None }],
        album: None,
        duration: Some(180),
        thumbnail: String::new(),
        explicit: false,
        music_video_type: None,
        source: None,
    };
    {
        let mut store = lib.data.write().await;
        Library::upsert_song(&mut store, &song("a1", "Echo", "Nova"));
        Library::upsert_song(&mut store, &song("a2", "  echo ", "NOVA"));
        let p = store.playlists.iter_mut().find(|p| p.id == "p1").unwrap();
        p.song_ids = vec!["a1".into(), "a1".into(), "a2".into(), "missing-id".into()];
        store.liked_order = vec!["missing-like".into()];
        store.settings.local_files = vec!["/nonexistent/natki/missing.flac".into()];
        store.playlist_folders.push(PlaylistFolder {
            id: "empty-f".into(),
            name: "Ghost".into(),
            playlist_ids: vec!["no-such-pl".into()],
            collapsed: false,
        });
        lib.save(&store).await;
    }

    let before = lib.diagnose_library().await;
    assert_eq!(before.duplicate_entries, 2);
    assert_eq!(before.affected_playlists, 1);
    assert_eq!(before.dangling_song_refs, 2);
    assert_eq!(before.missing_local_files, 1);
    assert_eq!(before.empty_folders, 1);
    assert!(before.total_issues() > 0);

    let fixed = lib.repair_library().await;
    assert_eq!(fixed, before);
    let after = lib.diagnose_library().await;
    assert_eq!(after.total_issues(), 0);
    let snap = lib.snapshot().await;
    assert_eq!(snap.playlists[0].song_ids, vec!["a1"]);
    assert!(snap.playlist_folders.is_empty());
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn smart_playlists_compute_all_five_rules_accurately() {
    let dir = std::env::temp_dir().join(format!("natki-smart-pl-{}", uuid::Uuid::new_v4()));
    let lib = Library::open(dir.join("Library.json"));
    let mk = |id: &str, title: &str| SongItem {
        id: id.into(),
        title: title.into(),
        artists: vec![],
        album: None,
        duration: Some(180),
        thumbnail: String::new(),
        explicit: false,
        music_video_type: None,
        source: None,
    };
    let s1 = mk("s1", "Alpha");
    let s2 = mk("s2", "Beta");
    let s3 = mk("s3", "Gamma");
    let mut flac = mk("l1", "Studio FLAC");
    flac.source = Some("local".into());

    lib.toggle_like(s1.clone()).await;
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    lib.toggle_like(s2.clone()).await;
    {
        let mut store = lib.data.write().await;
        Library::upsert_song(&mut store, &s3);
        lib.save(&store).await;
    }
    let now = Library::now_ms();
    lib.record_play(s1.clone(), now - 10_000).await;
    lib.record_listen(s1.clone(), now - 10_000, 120_000).await;
    lib.record_play(s1.clone(), now - 5_000).await;
    lib.record_listen(s1.clone(), now - 5_000, 120_000).await;
    lib.record_play(s2.clone(), now).await;
    lib.record_listen(s2.clone(), now, 120_000).await;

    let recent = lib.smart_playlist_songs(SmartPlaylistKind::RecentlyAdded, &HashSet::new(), &[]).await;
    assert_eq!(recent.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), vec!["s2", "s1"]);

    let top = lib.smart_playlist_songs(SmartPlaylistKind::TopThisMonth, &HashSet::new(), &[]).await;
    assert_eq!(top.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), vec!["s1", "s2"]);

    let never = lib.smart_playlist_songs(SmartPlaylistKind::NeverPlayed, &HashSet::new(), &[]).await;
    assert_eq!(never.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), vec!["s3"]);

    let lossless = lib.smart_playlist_songs(SmartPlaylistKind::LosslessLocal, &HashSet::new(), std::slice::from_ref(&flac)).await;
    assert_eq!(lossless.len(), 1);
    assert_eq!(lossless[0].id, "l1");

    let mut off = HashSet::new();
    off.insert("s2".into());
    let offline = lib.smart_playlist_songs(SmartPlaylistKind::OfflineReady, &off, &[]).await;
    assert_eq!(offline.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), vec!["s2"]);

    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn move_in_liked_persists_custom_order_and_puts_new_likes_on_top() {
    let dir = std::env::temp_dir().join(format!("mochy-liked-order-{}", uuid::Uuid::new_v4()));
    let path = dir.join("Library.json");
    let lib = Library::open(path.clone());

    let mk = |id: &str| SongItem {
        id: id.into(),
        title: format!("Song {id}"),
        artists: vec![],
        album: None,
        duration: Some(120),
        thumbnail: String::new(),
        explicit: false,
        music_video_type: None,
        source: None,
    };

    // explicit timestamps via toggle_like in sequence
    lib.toggle_like(mk("a")).await;
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    lib.toggle_like(mk("b")).await;
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    lib.toggle_like(mk("c")).await;
    assert_eq!(lib.snapshot().await.liked_ids, vec!["c", "b", "a"]);

    // drag "a" onto "c" (top)
    lib.move_in_liked("a", "c").await;
    assert_eq!(lib.snapshot().await.liked_ids, vec!["a", "c", "b"]);

    // persists across reopen
    let reopened = Library::open(path);
    assert_eq!(reopened.snapshot().await.liked_ids, vec!["a", "c", "b"]);

    // newly liked song lands on top of custom order
    reopened.toggle_like(mk("d")).await;
    assert_eq!(reopened.snapshot().await.liked_ids, vec!["d", "a", "c", "b"]);

    // unliking drops it from custom order cleanly
    reopened.toggle_like(mk("c")).await;
    assert_eq!(reopened.snapshot().await.liked_ids, vec!["d", "a", "b"]);

    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn move_playlist_reorders_own_and_saved_separately_and_persists() {
    let dir = std::env::temp_dir().join(format!("natki-pl-order-{}", uuid::Uuid::new_v4()));
    let path = dir.join("Library.json");
    let lib = Library::open(path.clone());

    lib.create_playlist("p1".into(), "One".into(), None, None).await;
    lib.create_playlist("p2".into(), "Two".into(), None, None).await;
    lib.create_playlist("p3".into(), "Three".into(), None, None).await;
    lib.toggle_saved_collection("s1".into(), SavedCollectionKind::Playlist, "Saved 1".into(), None, None).await;
    lib.toggle_saved_collection("s2".into(), SavedCollectionKind::Playlist, "Saved 2".into(), None, None).await;

    assert!(lib.move_playlist("p3", "p1").await);
    assert_eq!(
        lib.snapshot().await.playlists.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
        vec!["p3", "p1", "p2"]
    );

    // cross-group move is ignored
    assert!(!lib.move_playlist("p1", "s1").await);
    // moving onto self is ignored
    assert!(!lib.move_playlist("p1", "p1").await);

    assert!(lib.move_playlist("s2", "s1").await);
    assert_eq!(
        lib.snapshot().await.saved_collections.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
        vec!["s2", "s1"]
    );

    let reopened = Library::open(path);
    assert_eq!(
        reopened.snapshot().await.playlists.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
        vec!["p3", "p1", "p2"]
    );
    assert_eq!(
        reopened.snapshot().await.saved_collections.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
        vec!["s2", "s1"]
    );

    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn export_and_import_json_roundtrips_imported_lyrics() {
    let root = std::env::temp_dir().join(format!(
        "natki-lib-lyrics-rt-{}",
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
    ));
    let src_dir = root.join("src");
    let dst_dir = root.join("dst");
    fs::create_dir_all(&src_dir).unwrap();
    fs::create_dir_all(&dst_dir).unwrap();

    let src = Library::open(src_dir.join("Library.json"));
    crate::offline::save_lyrics(&src_dir, "song42", "[00:02.00]Synced line\n").unwrap();
    let exported = src.export_json().await.unwrap();
    assert!(exported.contains("\"importedLyrics\""));

    let dst = Library::open(dst_dir.join("Library.json"));
    dst.import_json(&exported).await.unwrap();
    assert_eq!(
        crate::offline::load_lyrics(&dst_dir, "song42").as_deref(),
        Some("[00:02.00]Synced line\n")
    );
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn set_song_tuning_persists_clamps_and_clears_default() {
    let root = std::env::temp_dir().join(format!(
        "natki-lib-song-tuning-{}",
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
    ));
    fs::create_dir_all(&root).unwrap();
    let lib = Library::open(root.join("Library.json"));

    lib.set_song_tuning(
        "s1",
        Some(SongTuning {
            speed: 3.5,
            pitch_semitones: -20.0,
            eq_preset_id: Some("  vocal  ".into()),
        }),
    )
    .await;
    let snap = lib.snapshot().await;
    let t = snap.song_tunings.get("s1").expect("tuning saved");
    assert_eq!(t.speed, 2.0);
    assert_eq!(t.pitch_semitones, -12.0);
    assert_eq!(t.eq_preset_id.as_deref(), Some("vocal"));

    let json = lib.export_json().await.unwrap();
    assert!(json.contains("\"songTunings\""));

    lib.set_song_tuning("s1", Some(SongTuning::default())).await;
    assert!(!lib.snapshot().await.song_tunings.contains_key("s1"));
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn song_edit_and_ai_artists_persist_and_apply() {
    let root = std::env::temp_dir().join(format!(
        "natki-lib-edit-ai-{}",
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
    ));
    fs::create_dir_all(&root).unwrap();
    let lib = Library::open(root.join("Library.json"));

    let edit = SongEdit {
        title: Some("  Fixed Title ".into()),
        artist: Some("Custom Artist".into()),
        album: Some("".into()),
        cover: Some("file:///tmp/cover.png".into()),
        video_id: Some("vid123".into()),
        no_video: true,
    };
    lib.set_song_edit("s1", Some(edit)).await;
    assert_eq!(lib.mark_ai_artists(vec![("UC1".into(), "Bot Band".into())]).await, 1);
    assert_eq!(lib.mark_ai_artists(vec![("UC1".into(), "Bot Band".into())]).await, 0);

    let snap = lib.snapshot().await;
    let saved = snap.song_edits.get("s1").expect("edit saved");
    assert_eq!(saved.title.as_deref(), Some("Fixed Title"));
    assert_eq!(saved.album, None);
    assert_eq!(saved.video_id, None);
    assert!(saved.no_video);
    assert_eq!(snap.ai_artists.get("UC1").map(String::as_str), Some("Bot Band"));

    let mut song = yt_song("s1", 180);
    saved.apply_to(&mut song);
    assert_eq!(song.title, "Fixed Title");
    assert_eq!(song.artist_names(), "Custom Artist");
    assert_eq!(song.thumbnail, "file:///tmp/cover.png");

    let json = lib.export_json().await.unwrap();
    assert!(json.contains("\"songEdits\""));
    assert!(json.contains("\"aiArtists\""));

    lib.set_song_edit("s1", Some(SongEdit::default())).await;
    lib.unmark_ai_artist("UC1").await;
    let snap2 = lib.snapshot().await;
    assert!(!snap2.song_edits.contains_key("s1"));
    assert!(!snap2.ai_artists.contains_key("UC1"));
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn backup_v2_selective_export_preview_and_song_edit_cover_roundtrip() {
    let root = std::env::temp_dir().join(format!(
        "natki-bk-v2-sel-{}",
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
    ));
    let src_dir = root.join("src");
    let dst_dir = root.join("dst");
    fs::create_dir_all(&src_dir).unwrap();
    fs::create_dir_all(&dst_dir).unwrap();
    let cover_path = src_dir.join("edit_cover.png");
    fs::write(&cover_path, [137u8, 80, 78, 71, 13, 10, 26, 10, 1, 2, 3, 4]).unwrap();

    let src = Library::open(src_dir.join("Library.json"));
    src.toggle_like(yt_song("s1", 180)).await;
    src.create_playlist("p1".into(), "Mix".into(), None, None).await;
    src.set_song_edit(
        "s1",
        Some(SongEdit {
            title: Some("Edited".into()),
            cover: Some(cover_path.to_string_lossy().into_owned()),
            ..SongEdit::default()
        }),
    )
    .await;
    let mut st = src.get_settings().await;
    st.prefs = serde_json::json!({
        "network": { "proxyPass": "topsecret" },
        "integrations": { "lastfm": { "session": "topsecret" }, "listenbrainz": { "token": "topsecret" } },
        "appearance": { "blur": false }
    });
    src.update_settings(st).await;

    let scope = crate::backup::BackupScope {
        library: false,
        history: false,
        per_song: true,
        settings: true,
        modules: false,
        keep_machine_prefs: true,
    };
    let raw = src.export_backup(scope, &[]).await.unwrap();
    assert!(!raw.contains("topsecret"));
    assert!(raw.contains("\"songEditCoverData\""));

    let preview = Library::preview_backup(&raw, "bk.json".into(), "/tmp/bk.json".into()).unwrap();
    assert_eq!(preview.schema_version, 2);
    assert!(!preview.available.library);
    assert!(preview.available.per_song);
    assert!(preview.available.settings);
    assert_eq!(preview.summary.song_edits, 1);

    let dst = Library::open(dst_dir.join("Library.json"));
    dst.import_backup(&raw, preview.available, crate::backup::BackupMode::Replace)
        .await
        .unwrap();
    let snap = dst.snapshot().await;
    let edit = snap.song_edits.get("s1").unwrap();
    assert_eq!(edit.title.as_deref(), Some("Edited"));
    assert!(edit.cover.as_deref().is_some_and(|p| Path::new(p).is_file()));
    assert!(!crate::backup::list_auto_backups(&dst_dir).is_empty());
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn backup_merge_preserves_existing_and_machine_prefs() {
    let root = std::env::temp_dir().join(format!(
        "natki-bk-merge-{}",
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
    ));
    let src_dir = root.join("src");
    let dst_dir = root.join("dst");
    fs::create_dir_all(&src_dir).unwrap();
    fs::create_dir_all(&dst_dir).unwrap();

    let src = Library::open(src_dir.join("Library.json"));
    src.toggle_like(yt_song("s_new", 180)).await;
    src.create_playlist("p_shared".into(), "Shared".into(), None, None).await;
    src.add_all_to_playlist(vec![yt_song("s_new", 180)], "p_shared").await;
    src.record_play(yt_song("s_new", 180), 1_700_000_001_000).await;
    let mut src_st = src.get_settings().await;
    src_st.shared_folders = vec!["/src/music".into()];
    src_st.prefs = serde_json::json!({ "playback": { "outputDevice": "src-dac" }, "appearance": { "blur": false } });
    src.update_settings(src_st).await;
    let raw = src.export_backup(crate::backup::BackupScope::all(), &[]).await.unwrap();

    let dst = Library::open(dst_dir.join("Library.json"));
    dst.toggle_like(yt_song("s_old", 180)).await;
    dst.create_playlist("p_shared".into(), "Shared".into(), None, None).await;
    dst.add_all_to_playlist(vec![yt_song("s_old", 180)], "p_shared").await;
    dst.record_play(yt_song("s_old", 180), 1_700_000_002_000).await;
    let mut dst_st = dst.get_settings().await;
    dst_st.shared_folders = vec!["/dst/music".into()];
    dst_st.prefs = serde_json::json!({ "playback": { "outputDevice": "dst-spkr" } });
    dst.update_settings(dst_st).await;

    let scope = crate::backup::BackupScope::all();
    dst.import_backup(&raw, scope, crate::backup::BackupMode::Merge).await.unwrap();
    let snap1 = dst.snapshot().await;
    assert!(snap1.liked_ids.contains(&"s_old".to_string()));
    assert!(snap1.liked_ids.contains(&"s_new".to_string()));
    let pl = snap1.playlists.iter().find(|p| p.id == "p_shared").unwrap();
    assert_eq!(pl.song_ids.len(), 2);
    let events_after_first = dst.data.read().await.events.len();
    assert_eq!(events_after_first, 2);

    // re-importing same backup must not duplicate events
    dst.import_backup(&raw, scope, crate::backup::BackupMode::Merge).await.unwrap();
    assert_eq!(dst.data.read().await.events.len(), 2);

    let after_st = dst.get_settings().await;
    assert_eq!(after_st.shared_folders, vec!["/dst/music"]);
    assert_eq!(after_st.prefs.pointer("/playback/outputDevice").and_then(|v| v.as_str()), Some("dst-spkr"));
    assert_eq!(after_st.prefs.pointer("/appearance/blur").and_then(|v| v.as_bool()), Some(false));
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn backup_v1_legacy_previews_and_rejects_unrelated_json() {
    let legacy = r#"{"songs":{"a":{"id":"a","item":{"id":"a","title":"T","artists":[],"album":null,"duration":100,"thumbnail":"","explicit":false},"likedAt":1,"lastPlayedAt":null,"playCount":0}},"playlists":[],"events":[]}"#;
    let preview = Library::preview_backup(legacy, "old.json".into(), "/old.json".into()).unwrap();
    assert_eq!(preview.schema_version, 1);
    assert_eq!(preview.summary.liked_songs, 1);
    assert!(!preview.summary.has_settings);
    assert!(preview.available.library);
    assert!(!preview.available.settings);
    assert!(Library::preview_backup("{}", "bad.json".into(), "/bad.json".into()).is_err());
}

#[tokio::test]
async fn playlist_source_persists_infers_and_backfills() {
    let root = std::env::temp_dir().join(format!(
        "natki-lib-pl-src-{}",
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
    ));
    fs::create_dir_all(&root).unwrap();
    let lib = Library::open(root.join("Library.json"));
    lib.create_playlist("local1".into(), "Mine".into(), None, None).await;
    lib.create_playlist("sp-desc".into(), "Old Sp".into(), Some("Synced from Spotify".into()), None).await;
    lib.create_playlist("am-desc".into(), "Old Am".into(), Some("Imported from Apple Music".into()), None).await;
    lib.create_playlist("ytm-123".into(), "Old Ytm".into(), None, None).await;
    lib.create_playlist("sp-map".into(), "Mapped Sp".into(), None, None).await;
    lib.create_playlist_with_source("sp-exp".into(), "Explicit Sp".into(), None, None, Some(PlaylistSource::Spotify)).await;

    let snap = lib.snapshot().await;
    let src_of = |id: &str| snap.playlists.iter().find(|p| p.id == id).unwrap().source;
    assert_eq!(src_of("local1"), PlaylistSource::Local);
    assert_eq!(src_of("sp-desc"), PlaylistSource::Spotify);
    assert_eq!(src_of("am-desc"), PlaylistSource::AppleMusic);
    assert_eq!(src_of("ytm-123"), PlaylistSource::YoutubeMusic);
    assert_eq!(src_of("sp-map"), PlaylistSource::Local);
    assert_eq!(src_of("sp-exp"), PlaylistSource::Spotify);

    let sp_ids: HashSet<String> = ["sp-map".to_string()].into_iter().collect();
    let changed = lib.backfill_playlist_sources(&sp_ids, &HashSet::new(), &HashSet::new()).await;
    assert!(changed);
    let snap2 = lib.snapshot().await;
    assert_eq!(snap2.playlists.iter().find(|p| p.id == "sp-map").unwrap().source, PlaylistSource::Spotify);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn compute_insights_tracks_periods_streak_hours_and_artist_cover() {
    let now_ms = Local
        .with_ymd_and_hms(2026, 12, 26, 22, 15, 0)
        .single()
        .unwrap()
        .timestamp_millis();
    let day_ms = 86_400_000i64;

    let make_song = |id: &str, artist: &str, thumb: &str| SongItem {
        id: id.into(),
        title: id.into(),
        artists: vec![crate::youtube::models::ArtistRef { name: artist.into(), id: Some(format!("ar_{artist}")) }],
        album: None,
        duration: Some(180),
        thumbnail: thumb.into(),
        explicit: false,
        music_video_type: None,
        source: None,
    };
    let mut store = StoreData::default();
    store.songs.insert(
        "s1".into(),
        LibrarySong { id: "s1".into(), item: make_song("s1", "Artist A", "https://img/a"), liked_at: None, last_played_at: Some(now_ms), play_count: 3, listened_ms: 0 },
    );
    store.songs.insert(
        "s2".into(),
        LibrarySong { id: "s2".into(), item: make_song("s2", "Artist B", "https://img/b"), liked_at: None, last_played_at: Some(now_ms - 10 * day_ms), play_count: 1, listened_ms: 0 },
    );
    store.events.push(PlayEvent { song_id: "s1".into(), played_at: now_ms - 60_000, play_time: 120_000 });
    store.events.push(PlayEvent { song_id: "s1".into(), played_at: now_ms - day_ms, play_time: 180_000 });
    store.events.push(PlayEvent { song_id: "s1".into(), played_at: now_ms - 2 * day_ms, play_time: 180_000 });
    store.events.push(PlayEvent { song_id: "s2".into(), played_at: now_ms - 12 * day_ms, play_time: 240_000 });
    store.events.push(PlayEvent { song_id: "s2".into(), played_at: now_ms - 45 * day_ms, play_time: 300_000 });
    store.skips.push(Skip { song_id: "s2".into(), artists: vec!["Artist B".into()], at: now_ms - 2 * day_ms });

    let ins = compute_insights(&store, now_ms);
    assert_eq!(ins.streak_days, 3);
    assert_eq!(ins.active_days_30d, 4);
    assert_eq!(ins.today_minutes, 2);
    assert_eq!(ins.week.plays, 3);
    assert_eq!(ins.week.skips, 1);
    assert_eq!(ins.week.peak_hour, Some(22));
    assert_eq!(ins.week.hourly[22], 3);
    assert_eq!(ins.week.top_artists[0].cover.as_deref(), Some("https://img/a"));
    assert_eq!(ins.month.plays, 4);
    assert_eq!(ins.all_time.plays, 5);
    assert_eq!(ins.all_time.unique_songs, 2);
    assert_eq!(ins.all_time.unique_artists, 2);

    // real genre tags override heuristic buckets
    store.song_genres.insert("s1".into(), "Synthwave".into());
    let ins_g = compute_insights(&store, now_ms);
    assert_eq!(ins_g.week.top_genres[0].name, "Synthwave");
}

#[test]
fn preferences_can_be_read_before_the_library_opens() {
    let dir = std::env::temp_dir().join(format!("natki-peek-{}", Uuid::new_v4()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("Library.json");
    assert!(prefs_in(&path).is_none());
    let mut data = StoreData::default();
    data.settings.prefs = serde_json::json!({ "behavior": { "lowPowerGpu": true } });
    storage::write_json(&path, &data, WriteOptions::default()).unwrap();
    assert_eq!(prefs_in(&path), Some(data.settings.prefs.clone()));
    // a file cut short falls back to the copy next to it, the way the library does
    fs::rename(&path, storage::backup_path(&path)).unwrap();
    fs::write(&path, b"{\"settings\":").unwrap();
    assert_eq!(prefs_in(&path), Some(data.settings.prefs));
    fs::remove_dir_all(&dir).unwrap();
}

fn signed_in_prefs() -> serde_json::Value {
    serde_json::json!({
        "integrations": { "lastfm": { "session": "LFM-SESSION", "user": "me" }, "listenbrainz": { "token": "LB-TOKEN", "user": "me" } },
        "network": { "proxyHostPort": "a:1", "proxyPass": "PROXY-PASS" }
    })
}

// the library's file and the backup next to it
fn library_on_disk(dir: &Path) -> String {
    ["Library.json", "Library.json.bak"].iter().filter_map(|name| fs::read_to_string(dir.join(name)).ok()).collect()
}

const SIGN_INS: [&str; 3] = ["LFM-SESSION", "LB-TOKEN", "PROXY-PASS"];

#[tokio::test]
async fn sign_ins_move_out_of_an_older_library_and_stay_signed_in() {
    let dir = std::env::temp_dir().join(format!("natki-signins-{}", Uuid::new_v4()));
    fs::create_dir_all(&dir).unwrap();
    // as 2.12.2 left it
    let old = Library::open(dir.join("Library.json"));
    old.toggle_like(yt_song("s1", 180)).await;
    old.update_settings(AppSettings { prefs: signed_in_prefs(), ..AppSettings::default() }).await;
    old.toggle_like(yt_song("s2", 180)).await;
    assert!(SIGN_INS.iter().all(|s| library_on_disk(&dir).contains(s)));

    let lib = Library::open(dir.join("Library.json"));
    lib.open_sign_ins().await;
    assert_eq!(lib.get_settings().await.prefs, signed_in_prefs());
    assert!(SIGN_INS.iter().all(|s| !library_on_disk(&dir).contains(s)));

    // the next start, and a change to another setting
    let lib = Library::open(dir.join("Library.json"));
    lib.open_sign_ins().await;
    let mut settings = lib.get_settings().await;
    assert_eq!(settings.prefs, signed_in_prefs());
    settings.hide_explicit = !settings.hide_explicit;
    lib.update_settings(settings).await;
    assert_eq!(lib.get_settings().await.prefs, signed_in_prefs());
    assert_eq!(lib.snapshot().await.liked_ids.len(), 2);
    assert!(SIGN_INS.iter().all(|s| !library_on_disk(&dir).contains(s)));
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn signing_out_forgets_only_that_account() {
    let dir = std::env::temp_dir().join(format!("natki-signout-{}", Uuid::new_v4()));
    fs::create_dir_all(&dir).unwrap();
    let lib = Library::open(dir.join("Library.json"));
    lib.open_sign_ins().await;
    let mut settings = lib.update_settings(AppSettings { prefs: signed_in_prefs(), ..AppSettings::default() }).await;
    settings.prefs["integrations"]["listenbrainz"]["token"] = serde_json::json!("");
    lib.update_settings(settings).await;

    let everything: String = fs::read_dir(&dir).unwrap().flatten().filter_map(|f| fs::read_to_string(f.path()).ok()).collect();
    assert!(!everything.contains("LB-TOKEN"));
    let again = Library::open(dir.join("Library.json"));
    again.open_sign_ins().await;
    let prefs = again.get_settings().await.prefs;
    assert!(prefs.pointer("/integrations/listenbrainz/token").is_none());
    assert_eq!(prefs.pointer("/integrations/lastfm/session").and_then(|v| v.as_str()), Some("LFM-SESSION"));
    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn a_backup_neither_takes_nor_changes_the_sealed_sign_ins() {
    let dir = std::env::temp_dir().join(format!("natki-signbk-{}", Uuid::new_v4()));
    fs::create_dir_all(&dir).unwrap();
    let lib = Library::open(dir.join("Library.json"));
    lib.open_sign_ins().await;
    lib.update_settings(AppSettings { prefs: signed_in_prefs(), ..AppSettings::default() }).await;
    let scope = crate::backup::BackupScope::all();
    let raw = lib.export_backup(scope, &[]).await.unwrap();
    assert!(SIGN_INS.iter().all(|s| !raw.contains(s)));
    lib.import_backup(&raw, scope, crate::backup::BackupMode::Replace).await.unwrap();
    assert_eq!(lib.get_settings().await.prefs, signed_in_prefs());
    assert!(SIGN_INS.iter().all(|s| !library_on_disk(&dir).contains(s)));

    // another proxy never gets this one's password
    let elsewhere = raw.replace("a:1", "b:1");
    let scope = crate::backup::BackupScope { keep_machine_prefs: false, ..scope };
    lib.import_backup(&elsewhere, scope, crate::backup::BackupMode::Replace).await.unwrap();
    assert!(lib.get_settings().await.prefs.pointer("/network/proxyPass").is_none());
    let _ = fs::remove_dir_all(&dir);
}
