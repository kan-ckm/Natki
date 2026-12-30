use super::*;

#[test]
fn local_image_paths_stay_separate_from_urls() {
    let abs = std::env::temp_dir().join("cover.jpg");
    assert_eq!(local_image_path("https://example.com/a.jpg"), None);
    assert_eq!(local_image_path("http://example.com/a.jpg"), None);
    assert_eq!(local_image_path("gt"), None);
    assert_eq!(local_image_path(abs.to_str().unwrap()), Some(abs));
    assert_eq!(local_image_path("file:///tmp/cover.jpg"), Some(PathBuf::from("/tmp/cover.jpg")));
}

#[test]
fn picked_cover_crops_to_720_square() {
    let dir = std::env::temp_dir().join(format!("natki-cover-test-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let src = dir.join("wide.png");
    let img = image::RgbImage::from_pixel(400, 200, image::Rgb([180, 60, 120]));
    img.save(&src).unwrap();

    let saved = save_picked_cover(&dir.join("playlist_covers"), "pl.1", &src).unwrap();
    let bytes = std::fs::read(&saved).unwrap();
    let out = image::load_from_memory(&bytes).unwrap();
    assert_eq!((out.width(), out.height()), (720, 720));

    let px = cover_pixels(&bytes, 160, 160, 0.0, false, false).unwrap();
    assert_eq!((px.width, px.height), (160, 160));
    let fit_px = cover_pixels(&bytes, 160, 160, 0.0, false, true).unwrap();
    assert_eq!((fit_px.width, fit_px.height), (160, 160));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn stream_error_messages_distinguish_network_from_youtube() {
    assert_eq!(
        classify_stream_error_kind("VISIONOS: Network error: error sending request").user_message(),
        "Unable to reach YouTube. Check your connection and try again."
    );
    assert_eq!(
        classify_stream_error_kind("VISIONOS: LOGIN_REQUIRED").user_message(),
        "Sign in required on YouTube for this track. Skipped."
    );
    assert_eq!(
        classify_stream_error_kind("VISIONOS: only serves the start of the song"),
        StreamErrorKind::CdnForbidden { cooldown_secs: None }
    );
    assert_eq!(
        classify_stream_error_kind("VISIONOS: This video is not available | IOS: only serves the start of the song").user_message(),
        "This YouTube video is unavailable and no audio match was found."
    );
    assert_eq!(
        classify_stream_error_kind("YouTube is checking this isn't a bot. Wait 24s."),
        StreamErrorKind::BotCheck { cooldown_secs: Some(24), both_ip_blocked: false }
    );
    assert_eq!(
        classify_stream_error_kind("YouTube only served the start of this song recently. Wait 55s.").user_message(),
        "YouTube only returned the start of this song. Wait 55s and try again."
    );
}

#[test]
fn fallback_trigger_skips_network_and_auth_errors() {
    assert!(is_unavailable_for_fallback("VISIONOS: This video is not available | IOS: only serves the start of the song"));
    assert!(is_unavailable_for_fallback("VISIONOS: UNPLAYABLE"));
    assert!(is_unavailable_for_fallback("VISIONOS: no playable stream found"));
    assert!(!is_unavailable_for_fallback("VISIONOS: Network error: dns error"));
    assert!(!is_unavailable_for_fallback("VISIONOS: timed out"));
    assert!(!is_unavailable_for_fallback("VISIONOS: Sign in to confirm you're not a bot"));
    assert!(!is_unavailable_for_fallback("YouTube is checking this isn't a bot. Wait 24s."));
    assert!(!is_unavailable_for_fallback("YouTube only served the start of this song recently. Wait 55s."));
    assert!(!is_unavailable_for_fallback("VISIONOS: LOGIN_REQUIRED"));
    assert!(!is_unavailable_for_fallback("IOS: This video may be inappropriate for some users (age)"));
}

#[test]
fn pick_fallback_candidates_matches_audio_companion_and_rejects_mismatches() {
    use natki_core::youtube::models::ArtistRef;
    let song = |id: &str, title: &str, artist: &str, duration: i64, video_type: &str| SongItem {
        id: id.into(),
        title: title.into(),
        artists: vec![ArtistRef { name: artist.into(), id: None }],
        album: None,
        duration: Some(duration),
        thumbnail: String::new(),
        explicit: false,
        music_video_type: Some(video_type.into()),
        source: None,
    };
    let original = song("vOreqez4v9Y", "Forget", "Pogo", 168, "MUSIC_VIDEO_TYPE_OMV");
    let items = vec![
        YTItem::Song(song("vOreqez4v9Y", "Forget", "Pogo", 168, "MUSIC_VIDEO_TYPE_OMV")),
        YTItem::Song(song("CSnF5xMwXwU", "forget卡点舞", "Other", 102, "MUSIC_VIDEO_TYPE_UGC")),
        YTItem::Song(song("fTlgFj5Oc-8", "Forget (Slowed + Reverb)", "Pogo", 166, "MUSIC_VIDEO_TYPE_UGC")),
        YTItem::Song(song("long1", "Forget", "Pogo", 207, "MUSIC_VIDEO_TYPE_ATV")),
        YTItem::Song(song("6Ye21MruxfI", "Forget", "Pogo", 165, "MUSIC_VIDEO_TYPE_ATV")),
    ];
    assert_eq!(pick_fallback_candidates(&original, &items), vec!["6Ye21MruxfI".to_string()]);
}

#[test]
fn pick_mood_covers_prioritizes_playlists_and_songs_with_dedupe() {
    use natki_core::youtube::models::{AlbumItem, PlaylistItem};
    let album = YTItem::Album(AlbumItem {
        browse_id: "a1".into(),
        playlist_id: None,
        title: "Album".into(),
        artists: vec![],
        year: None,
        thumbnail: "https://example.com/album.jpg".into(),
        explicit: false,
    });
    let empty_pl = YTItem::Playlist(PlaylistItem {
        id: "p0".into(),
        title: "Empty".into(),
        author: None,
        song_count_text: None,
        thumbnail: Some("   ".into()),
    });
    let song1 = YTItem::Song(SongItem {
        id: "s1".into(),
        title: "Song 1".into(),
        artists: vec![],
        album: None,
        duration: None,
        thumbnail: "https://example.com/1.jpg".into(),
        explicit: false,
        music_video_type: None,
        source: None,
    });
    let dup_pl = YTItem::Playlist(PlaylistItem {
        id: "p1".into(),
        title: "Dup".into(),
        author: None,
        song_count_text: None,
        thumbnail: Some("https://example.com/1.jpg".into()),
    });
    let pl2 = YTItem::Playlist(PlaylistItem {
        id: "p2".into(),
        title: "Playlist 2".into(),
        author: None,
        song_count_text: None,
        thumbnail: Some("https://example.com/2.jpg".into()),
    });
    let picks = pick_mood_covers(&[album.clone(), empty_pl, song1, dup_pl, pl2]);
    assert_eq!(picks, vec!["https://example.com/1.jpg", "https://example.com/2.jpg"]);

    let fallback = pick_mood_covers(&[album]);
    assert_eq!(fallback, vec!["https://example.com/album.jpg"]);
}

#[test]
fn sync_pacing_delay_stays_within_jitter_bounds() {
    let min = Duration::from_millis(SYNC_MATCH_PACING_BASE_MS);
    let max = Duration::from_millis(SYNC_MATCH_PACING_BASE_MS + SYNC_MATCH_PACING_JITTER_MS);
    for step in 0..64 {
        let d = sync_pacing_delay(step);
        assert!(d >= min && d < max, "step {step} produced {d:?}");
    }
}

#[test]
fn should_apply_synced_cover_protects_manual_covers() {
    let dir = std::env::temp_dir().join(format!("natki-sync-cover-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let sync_file = dir.join("sync.pl1.123.jpg");
    let img_file = dir.join("img.pl1.456.jpg");
    std::fs::write(&sync_file, b"ok").unwrap();
    std::fs::write(&img_file, b"ok").unwrap();

    let sync_str = sync_file.to_string_lossy().into_owned();
    let img_str = img_file.to_string_lossy().into_owned();

    // Missing or empty local cover always accepts a valid HTTP URL
    assert!(should_apply_synced_cover(&dir, None, None, "https://example.com/a.jpg"));
    assert!(should_apply_synced_cover(&dir, Some("  "), None, "https://example.com/a.jpg"));
    // Invalid URL is always rejected
    assert!(!should_apply_synced_cover(&dir, None, None, "ftp://example.com/a.jpg"));
    // Managed sync.* cover updates only when URL changes or file is missing
    assert!(!should_apply_synced_cover(&dir, Some(&sync_str), Some("https://example.com/a.jpg"), "https://example.com/a.jpg"));
    assert!(should_apply_synced_cover(&dir, Some(&sync_str), Some("https://example.com/a.jpg"), "https://example.com/b.jpg"));
    let missing_sync = dir.join("sync.pl1.gone.jpg").to_string_lossy().into_owned();
    assert!(should_apply_synced_cover(&dir, Some(&missing_sync), Some("https://example.com/a.jpg"), "https://example.com/a.jpg"));
    // User-picked img.* photo and generated style keys are never overwritten
    assert!(!should_apply_synced_cover(&dir, Some(&img_str), Some("https://example.com/a.jpg"), "https://example.com/b.jpg"));
    assert!(!should_apply_synced_cover(&dir, Some("bl"), Some("https://example.com/a.jpg"), "https://example.com/b.jpg"));

    // Apple Music picker URL upgrades cleanly to 720px
    assert_eq!(
        upgrade_sync_cover_url("https://is1-ssl.mzstatic.com/image/thumb/abc/256x256cc.jpg"),
        "https://is1-ssl.mzstatic.com/image/thumb/abc/720x720cc.jpg"
    );
    assert_eq!(
        upgrade_sync_cover_url("https://i.scdn.co/image/cover"),
        "https://i.scdn.co/image/cover"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn batch_download_pacing_stays_within_bounds() {
    let min = Duration::from_millis(BATCH_TRACK_PACING_BASE_MS);
    let max = Duration::from_millis(BATCH_TRACK_PACING_BASE_MS + BATCH_TRACK_PACING_JITTER_MS);
    for _ in 0..32 {
        let d = batch_download_pacing();
        assert!(d >= min && d < max, "unexpected pacing {d:?}");
    }
}

#[test]
fn smart_download_pacing_stays_within_bounds() {
    let min = Duration::from_millis(SMART_PACING_BASE_MS);
    let max = Duration::from_millis(SMART_PACING_BASE_MS + SMART_PACING_JITTER_MS);
    for _ in 0..32 {
        let d = smart_download_pacing();
        assert!(d >= min && d < max, "unexpected smart pacing {d:?}");
    }
}

#[test]
fn content_range_total_parses_partial_and_416_headers() {
    let mut h = reqwest::header::HeaderMap::new();
    assert_eq!(content_range_total(&h), None);

    h.insert("content-range", "bytes 0-1048575/4194304".parse().unwrap());
    assert_eq!(content_range_total(&h), Some(4_194_304));

    h.insert("content-range", "bytes */3456789".parse().unwrap());
    assert_eq!(content_range_total(&h), Some(3_456_789));

    h.insert("content-range", "bytes 0-100/*".parse().unwrap());
    assert_eq!(content_range_total(&h), None);
}

#[test]
fn refreshable_chunk_status_flags_403_404_410_only() {
    use reqwest::StatusCode;
    assert!(is_refreshable_chunk_status(StatusCode::FORBIDDEN));
    assert!(is_refreshable_chunk_status(StatusCode::NOT_FOUND));
    assert!(is_refreshable_chunk_status(StatusCode::GONE));
    assert!(!is_refreshable_chunk_status(StatusCode::INTERNAL_SERVER_ERROR));
    assert!(!is_refreshable_chunk_status(StatusCode::TOO_MANY_REQUESTS));
    assert!(!is_refreshable_chunk_status(StatusCode::RANGE_NOT_SATISFIABLE));
}
