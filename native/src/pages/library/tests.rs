use super::*;

fn make_pl(id: &str, name: &str, created_at: i64, songs: usize) -> PlaylistSummary {
    PlaylistSummary {
        id: id.into(),
        name: name.into(),
        created_at,
        song_ids: (0..songs).map(|i| format!("{id}-{i}")).collect(),
        is_pinned: false,
        covers: Vec::new(),
        cover: None,
        description: None,
        device_name: None,
        device_id: None,
        in_my_playlists: false,
        source: PlaylistSource::Local,
    }
}

fn make_device_pl(id: &str, name: &str, created_at: i64, songs: usize, in_mine: bool) -> PlaylistSummary {
    PlaylistSummary {
        device_name: Some("Pixel".into()),
        device_id: Some("dev-1".into()),
        in_my_playlists: in_mine,
        source: PlaylistSource::Device,
        ..make_pl(id, name, created_at, songs)
    }
}

fn make_saved(id: &str, title: &str, saved_at: i64, pinned: bool, subtitle: Option<&str>) -> SavedCollection {
    SavedCollection {
        id: id.into(),
        kind: SavedCollectionKind::Playlist,
        title: title.into(),
        subtitle: subtitle.map(str::to_string),
        cover: None,
        is_pinned: pinned,
        custom_cover: None,
        saved_at,
    }
}

#[test]
fn stored_cover_parses_styles_and_paths() {
    assert_eq!(parse_cover_choice(None), None);
    assert_eq!(parse_cover_choice(Some("   ")), None);
    assert_eq!(parse_cover_choice(Some("gt")), Some(CoverChoice::Generated(CoverStyle::GradientTop)));
    assert_eq!(parse_cover_choice(Some("bd")), Some(CoverChoice::Generated(CoverStyle::Backdrop)));
    assert_eq!(parse_cover_choice(Some("/covers/img.1.jpg")), Some(CoverChoice::Picked("/covers/img.1.jpg".into())));
}

#[test]
fn filter_and_sort_playlists_respects_diacritics_source_and_order() {
    let playlists = vec![
        PlaylistSummary { is_pinned: true, description: Some("Đêm khuya".into()), ..make_pl("p1", "Nhạc Chill", 100, 3) },
        make_pl("p2", "Anime Mix", 300, 12),
        make_pl("p3", "Gym Hits", 200, 5),
    ];
    let devices = vec![
        make_device_pl("d1", "Phone Roadtrip", 150, 8, true),
        make_device_pl("d2", "Hidden Phone", 400, 20, false),
    ];
    let saved = vec![
        make_saved("s1", "Lofi Girl", 50, true, Some("Study")),
        make_saved("s2", "Bóng Đêm", 250, false, None),
    ];

    // diacritic-insensitive search across all sources
    let (pl, dev, sv) = filter_and_sort_playlists(&playlists, &devices, &saved, &fold_phrase("dem"), PlaylistFilter::All, PlaylistSort::Recent, false);
    assert_eq!(pl, vec![0]);
    assert!(dev.is_empty());
    assert_eq!(sv, vec![1]);

    // source filters
    let (pl, dev, sv) = filter_and_sort_playlists(&playlists, &devices, &saved, "", PlaylistFilter::Pinned, PlaylistSort::Recent, false);
    assert_eq!(pl, vec![0]);
    assert!(dev.is_empty());
    assert_eq!(sv, vec![0]);

    let (pl, dev, sv) = filter_and_sort_playlists(&playlists, &devices, &saved, "", PlaylistFilter::Devices, PlaylistSort::Recent, false);
    assert_eq!(pl, Vec::<usize>::new());
    assert_eq!(dev, vec![1, 0]); // Devices tab shows all device playlists, newest created_at first
    assert!(sv.is_empty());

    let mixed = vec![
        PlaylistSummary { source: PlaylistSource::Local, ..make_pl("loc1", "Mine", 10, 1) },
        PlaylistSummary { source: PlaylistSource::Spotify, ..make_pl("sp1", "Sp Mix", 20, 2) },
        PlaylistSummary { source: PlaylistSource::AppleMusic, ..make_pl("am1", "Am Mix", 30, 3) },
        PlaylistSummary { source: PlaylistSource::YoutubeMusic, ..make_pl("ytm1", "Ytm Mix", 40, 4) },
    ];
    let (pl, _, sv) = filter_and_sort_playlists(&mixed, &devices, &saved, "", PlaylistFilter::Local, PlaylistSort::Recent, false);
    assert_eq!(pl, vec![0]);
    assert!(sv.is_empty());
    let (pl, _, sv) = filter_and_sort_playlists(&mixed, &devices, &saved, "", PlaylistFilter::Spotify, PlaylistSort::Recent, false);
    assert_eq!(pl, vec![1]);
    assert!(sv.is_empty());
    let (pl, _, sv) = filter_and_sort_playlists(&mixed, &devices, &saved, "", PlaylistFilter::AppleMusic, PlaylistSort::Recent, false);
    assert_eq!(pl, vec![2]);
    assert!(sv.is_empty());
    let (pl, _, sv) = filter_and_sort_playlists(&mixed, &devices, &saved, "", PlaylistFilter::YoutubeMusic, PlaylistSort::Recent, false);
    assert_eq!(pl, vec![3]);
    assert_eq!(sv, vec![1, 0]);

    let mut saved_with_album = saved.clone();
    saved_with_album.push(SavedCollection { kind: SavedCollectionKind::Album, ..make_saved("alb1", "Midnights", 300, false, None) });
    let (pl, dev, sv) = filter_and_sort_playlists(&playlists, &devices, &saved_with_album, "", PlaylistFilter::Albums, PlaylistSort::Recent, false);
    assert!(pl.is_empty() && dev.is_empty());
    assert_eq!(sv, vec![2]);

    // sorts preserve original indices and reverse cleanly when desc = true
    let (pl, _, sv) = filter_and_sort_playlists(&playlists, &devices, &saved, "", PlaylistFilter::All, PlaylistSort::Recent, false);
    assert_eq!(pl, vec![1, 2, 0]);
    assert_eq!(sv, vec![1, 0]);
    let (pl_rev, _, sv_rev) = filter_and_sort_playlists(&playlists, &devices, &saved, "", PlaylistFilter::All, PlaylistSort::Recent, true);
    assert_eq!(pl_rev, vec![0, 2, 1]);
    assert_eq!(sv_rev, vec![0, 1]);

    let (pl, _, sv) = filter_and_sort_playlists(&playlists, &devices, &saved, "", PlaylistFilter::All, PlaylistSort::Name, false);
    assert_eq!(pl, vec![1, 2, 0]);
    assert_eq!(sv, vec![1, 0]);

    let (pl, _, _) = filter_and_sort_playlists(&playlists, &devices, &saved, "", PlaylistFilter::All, PlaylistSort::MostSongs, false);
    assert_eq!(pl, vec![1, 2, 0]);
}

#[test]
fn liked_and_offline_filters_separate_manual_smart_and_not_downloaded() {
    let mk = |id: &str, title: &str| SongItem {
        id: id.into(),
        title: title.into(),
        artists: Vec::new(),
        album: None,
        duration: Some(180),
        thumbnail: String::new(),
        explicit: false,
        music_video_type: None,
        source: None,
    };
    let songs = vec![mk("a", "One"), mk("b", "Two"), mk("c", "Three")];
    let offline: HashSet<String> = ["a".into(), "c".into()].into();
    let smart: HashSet<String> = ["c".into()].into();

    assert_eq!(filter_and_sort_liked(&songs, "", LikedSongFilter::Downloaded, SongSort::Custom, false, &offline), vec![0, 2]);
    assert_eq!(filter_and_sort_liked(&songs, "", LikedSongFilter::NotDownloaded, SongSort::Custom, false, &offline), vec![1]);
    assert_eq!(filter_and_sort_offline(&songs, &smart, "", OfflineSongFilter::Manual, SongSort::Custom, false), vec![0, 1]);
    assert_eq!(filter_and_sort_offline(&songs, &smart, "", OfflineSongFilter::Smart, SongSort::Custom, false), vec![2]);
}

#[test]
fn filter_and_sort_artists_handles_diacritics_pinned_and_sort_orders() {
    let mk = |id: &str, name: &str, subs: Option<&str>, pinned: bool, at: i64| FollowedArtist {
        id: id.into(),
        name: name.into(),
        thumbnail: None,
        subscribers: subs.map(str::to_string),
        is_pinned: pinned,
        followed_at: at,
        latest_release: None,
        last_checked_at: None,
        has_unseen_release: false,
    };
    let artists = vec![
        mk("UC1", "Sơn Tùng M-TP", Some("10M subscribers"), false, 100),
        mk("UC2", "Đen Vâu", Some("5M subscribers"), true, 50),
        mk("UC3", "Hoàng Dũng", None, false, 200),
    ];
    let mut plays = HashMap::new();
    plays.insert("UC1".into(), 42);
    plays.insert("UC3".into(), 10);

    // diacritic-insensitive query
    let found = filter_and_sort_artists(&artists, &plays, &fold_phrase("son tung"), ArtistFilter::All, ArtistSort::Recent, false);
    assert_eq!(found, vec![0]);

    // pinned filter
    let pinned = filter_and_sort_artists(&artists, &plays, "", ArtistFilter::Pinned, ArtistSort::Recent, false);
    assert_eq!(pinned, vec![1]);

    // recent default: pinned first, then newest followed_at
    let recent = filter_and_sort_artists(&artists, &plays, "", ArtistFilter::All, ArtistSort::Recent, false);
    assert_eq!(recent, vec![1, 2, 0]);

    // A-Z
    let by_name = filter_and_sort_artists(&artists, &plays, "", ArtistFilter::All, ArtistSort::Name, false);
    assert_eq!(by_name, vec![1, 2, 0]);

    // Most played descending (default) and ascending (desc=true)
    let most = filter_and_sort_artists(&artists, &plays, "", ArtistFilter::All, ArtistSort::MostPlayed, false);
    assert_eq!(most, vec![0, 2, 1]);
    let least = filter_and_sort_artists(&artists, &plays, "", ArtistFilter::All, ArtistSort::MostPlayed, true);
    assert_eq!(least, vec![1, 2, 0]);
}

#[test]
fn collect_artist_releases_orders_unseen_then_newest_year() {
    let mk_rel = |id: &str, year: Option<i64>, disc: i64| ArtistRelease {
        browse_id: id.into(),
        playlist_id: None,
        title: id.into(),
        year,
        cover: None,
        explicit: false,
        discovered_at: disc,
    };
    let artists = vec![
        FollowedArtist {
            id: "UC1".into(),
            name: "Old Seen".into(),
            thumbnail: None,
            subscribers: None,
            is_pinned: false,
            followed_at: 1,
            latest_release: Some(mk_rel("R1", Some(2026), 100)),
            last_checked_at: Some(100),
            has_unseen_release: false,
        },
        FollowedArtist {
            id: "UC2".into(),
            name: "New Unseen".into(),
            thumbnail: None,
            subscribers: None,
            is_pinned: false,
            followed_at: 2,
            latest_release: Some(mk_rel("R2", Some(2025), 200)),
            last_checked_at: Some(200),
            has_unseen_release: true,
        },
        FollowedArtist {
            id: "UC3".into(),
            name: "No Release".into(),
            thumbnail: None,
            subscribers: None,
            is_pinned: false,
            followed_at: 3,
            latest_release: None,
            last_checked_at: None,
            has_unseen_release: false,
        },
    ];
    let collected = collect_artist_releases(&artists, 12);
    assert_eq!(collected.len(), 2);
    assert_eq!(collected[0].1.browse_id, "R2");
    assert_eq!(collected[1].1.browse_id, "R1");
}
