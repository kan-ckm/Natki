// Golden Benchmark Suite (65+ realistic hard cases) guarding matcher weights against regressions.

use super::*;
use crate::youtube::models::{AlbumRef, ArtistRef};
use std::fs;

fn sample_song(id: &str, title: &str, artist: &str, album: Option<&str>, duration: i64, mv_type: Option<&str>) -> SongItem {
    SongItem {
        id: id.into(),
        title: title.into(),
        artists: vec![ArtistRef { name: artist.into(), id: None }],
        album: album.map(|a| AlbumRef { id: String::new(), name: a.into() }),
        duration: Some(duration),
        thumbnail: String::new(),
        explicit: false,
        music_video_type: mv_type.map(str::to_string),
        source: None,
    }
}

fn official_song(id: &str, title: &str, artist: &str, album: Option<&str>, duration: i64, mv_type: Option<&str>) -> SongItem {
    SongItem {
        id: id.into(),
        title: title.into(),
        artists: vec![ArtistRef { name: artist.into(), id: Some("UC_official".into()) }],
        album: album.map(|a| AlbumRef { id: String::new(), name: a.into() }),
        duration: Some(duration),
        thumbnail: String::new(),
        explicit: false,
        music_video_type: mv_type.map(str::to_string),
        source: None,
    }
}

fn trk(title: &str, artist: &str, album: &str, duration_ms: i64, isrc: Option<&str>) -> SpotifyTrack {
    SpotifyTrack {
        source_id: format!("src:{title}:{artist}"),
        title: title.into(),
        artist: artist.into(),
        album: album.into(),
        duration_ms,
        added_at_ms: None,
        isrc: isrc.map(str::to_string),
        cover_url: None,
    }
}

#[test]
fn scorer_prefers_atv_over_ugc_and_penalizes_wrong_versions() {
    let track = trk("Alive", "Pearl Jam", "Ten", 340_000, None);
    let atv = sample_song("a1", "Alive", "Pearl Jam", Some("Ten"), 340, Some("MUSIC_VIDEO_TYPE_ATV"));
    let ugc = sample_song("u1", "Alive", "Pearl Jam", Some("Ten"), 340, Some("MUSIC_VIDEO_TYPE_UGC"));
    let remix = sample_song("r1", "Alive (Remix)", "Pearl Jam", Some("Ten"), 340, Some("MUSIC_VIDEO_TYPE_ATV"));
    let live_album = sample_song("l1", "Alive", "Pearl Jam", Some("MTV Unplugged Live"), 340, Some("MUSIC_VIDEO_TYPE_ATV"));
    let wrong_artist = sample_song("w1", "Alive", "Completely Different", Some("Other"), 340, Some("MUSIC_VIDEO_TYPE_ATV"));

    let s_atv = score_candidate(&track, &atv);
    let s_ugc = score_candidate(&track, &ugc);
    let s_remix = score_candidate(&track, &remix);
    let s_live = score_candidate(&track, &live_album);
    let s_wrong = score_candidate(&track, &wrong_artist);

    assert!(s_atv > 0.95, "expected high ATV score for Alive, got {s_atv}");
    assert!(s_atv > s_ugc, "ATV should beat UGC");
    assert!(s_remix < s_atv - 0.25, "Remix should be penalized");
    assert!(s_live < s_atv - 0.25, "Live album should be penalized");
    assert!(s_wrong < 0.50, "Wrong artist should fail threshold, got {s_wrong}");
}

#[test]
fn scorer_handles_cjk_bilingual_brackets_and_slowed_reverb() {
    assert!(token_similarity("希望雨能下不停", "希望雨能下不停 完整版") >= 0.70);

    let bilingual = trk("【漫步香港1999】｜Wandering in Hong Kong", "xingying", "", 195_000, None);
    let cand = sample_song("yt1", "Wandering in Hong Kong", "xingying", None, 195, Some("MUSIC_VIDEO_TYPE_ATV"));
    assert!(score_candidate(&bilingual, &cand) >= ACCEPT_SONGS_PRIMARY);

    let slowed = trk("want u - slowed + reverb", "noevdv", "", 160_000, None);
    let yt_slowed = sample_song("yt2", "want u (slowed)", "noevdv", None, 160, Some("MUSIC_VIDEO_TYPE_ATV"));
    assert!(score_candidate(&slowed, &yt_slowed) >= ACCEPT_SONGS_PRIMARY);
}

#[test]
fn scorer_rejects_short_substrings_wrong_primary_artist_and_variants() {
    let short_track = trk("Run", "Joji", "", 195_000, None);
    let wrong_long = sample_song("yt_runaway", "Runaway", "Joji", None, 195, Some("MUSIC_VIDEO_TYPE_ATV"));
    assert!(score_candidate(&short_track, &wrong_long) < ACCEPT_SONGS_PRIMARY);

    let guest_mismatch = trk("Midnight", "Artist A, Guest B", "", 200_000, None);
    let only_guest = sample_song("yt_guest", "Midnight", "Guest B", None, 200, Some("MUSIC_VIDEO_TYPE_ATV"));
    let right_primary = sample_song("yt_prim", "Midnight", "Artist A", None, 200, Some("MUSIC_VIDEO_TYPE_ATV"));
    assert!(score_candidate(&guest_mismatch, &right_primary) > score_candidate(&guest_mismatch, &only_guest) + 0.10);

    for variant_title in [
        "Run (Vietsub)",
        "Run (Reaction)",
        "Run (Cover)",
        "Run (Live)",
        "Run (Remix)",
        "Run (Teaser)",
    ] {
        let cand = sample_song("yt_v", variant_title, "Joji", None, 195, Some("MUSIC_VIDEO_TYPE_ATV"));
        assert!(score_candidate(&short_track, &cand) < ACCEPT_SONGS_PRIMARY, "expected {variant_title} to be rejected");
    }

    let ugc_bad_dur = sample_song("yt_ugc", "Run", "Joji", None, 230, Some("MUSIC_VIDEO_TYPE_UGC"));
    assert!(score_candidate(&short_track, &ugc_bad_dur) < ACCEPT_VIDEOS);
}

#[test]
fn golden_past_lives_never_matches_dame_tu_cosita() {
    let past_lives = trk("Past Lives", "sapientdream & Slushii", "Past Lives - Single", 153_103, Some("QZNWZ2300001"));
    assert_eq!(primary_artist(&past_lives.artist), "sapientdream");

    let dame = YTItem::Song(sample_song("n7W2OCNbESE", "Dame Tu Cosita", "El Chombo - Topic", Some("Dame Tu Cosita"), 152, Some("MUSIC_VIDEO_TYPE_ATV")));
    let other1 = YTItem::Song(sample_song("x1", "Random Viral Hit", "Other - Topic", None, 153, Some("MUSIC_VIDEO_TYPE_ATV")));
    let other2 = YTItem::Song(sample_song("x2", "Another Track", "Someone - Topic", None, 153, Some("MUSIC_VIDEO_TYPE_ATV")));
    let other3 = YTItem::Song(sample_song("x3", "Third Unrelated", "Nobody - Topic", None, 152, Some("MUSIC_VIDEO_TYPE_ATV")));
    let real_past_lives = YTItem::Song(sample_song("pl_real", "Past Lives", "sapientdream", Some("Past Lives"), 153, Some("MUSIC_VIDEO_TYPE_ATV")));

    // Poisoned ISRC feed with > 3 items and zero overlap must discard Dame Tu Cosita completely
    let (verified, tentative) = evaluate_isrc_results(&past_lives, &[dame.clone(), other1, other2, other3]);
    assert!(verified.is_none(), "unrelated ISRC feed must never verify");
    assert!(tentative.is_none(), "unrelated >3 item ISRC feed must never become tentative");

    // When real track is present alongside Dame Tu Cosita, ensemble picks real Past Lives
    let (winner, bd) = select_ensemble_winner(&past_lives, &[(&[dame, real_past_lives], false)]).unwrap();
    assert_eq!(winner.id, "pl_real");
    assert!(bd.score >= 0.90, "got {}", bd.score);
}

#[test]
fn golden_multi_artist_connectors_and_non_splitting_names() {
    assert_eq!(primary_artist("sapientdream & Slushii"), "sapientdream");
    assert_eq!(primary_artist("Billie Eilish × Khalid"), "Billie Eilish");
    assert_eq!(primary_artist("Aimer ・ Vaundy"), "Aimer");
    assert_eq!(primary_artist("Sơn Tùng M-TP x Snoop Dogg"), "Sơn Tùng M-TP");
    assert_eq!(primary_artist("Calvin Harris with Dua Lipa"), "Calvin Harris");
    assert_eq!(primary_artist("Drake feat. 21 Savage"), "Drake");
    assert_eq!(primary_artist("Drake ft. 21 Savage"), "Drake");
    assert_eq!(primary_artist("EXO"), "EXO");
    assert_eq!(primary_artist("xxxtentacion"), "xxxtentacion");
    assert_eq!(primary_artist("Max"), "Max");
    assert_eq!(primary_artist("Rex Orange County"), "Rex Orange County");

    // Band names with '&' keep full-string match at 1.0
    let band = trk("Sun & Moon", "Above & Beyond", "Group Therapy", 320_000, None);
    let band_cand = sample_song("ab1", "Sun & Moon", "Above & Beyond", Some("Group Therapy"), 320, Some("MUSIC_VIDEO_TYPE_ATV"));
    assert!(evaluate_candidate(&band, &band_cand).artist_sim >= 0.99);

    let sg = trk("The Sound of Silence", "Simon & Garfunkel", "", 185_000, None);
    let sg_cand = sample_song("sg1", "The Sound of Silence", "Simon & Garfunkel", None, 185, Some("MUSIC_VIDEO_TYPE_ATV"));
    assert!(evaluate_candidate(&sg, &sg_cand).artist_sim >= 0.99);

    // Embedded feat. in title matches collaborator
    let feat_title = trk("Peaches (feat. Daniel Caesar & Giveon)", "Justin Bieber", "Justice", 198_000, None);
    let feat_cand = sample_song("jb1", "Peaches", "Justin Bieber, Daniel Caesar, Giveon", Some("Justice"), 198, Some("MUSIC_VIDEO_TYPE_ATV"));
    assert!(score_candidate(&feat_title, &feat_cand) >= 0.95);

    // Topic / Official / VEVO suffixes stripped cleanly
    let vevo_cand = sample_song("v1", "Sun & Moon", "Above & Beyond - Topic", None, 320, Some("MUSIC_VIDEO_TYPE_ATV"));
    assert!(evaluate_candidate(&band, &vevo_cand).artist_sim >= 0.99);
    assert!(evaluate_candidate(&band, &vevo_cand).is_official_channel);
}

#[test]
fn golden_en_vi_version_traps_and_equivalences() {
    let base = trk("Nơi Này Có Anh", "Sơn Tùng M-TP", "", 260_000, None);
    let reject_variants = [
        "Nơi Này Có Anh (Remix)",
        "Nơi Này Có Anh (Vinahouse)",
        "Nơi Này Có Anh (Bản Phối)",
        "Nơi Này Có Anh (Nonstop)",
        "Nơi Này Có Anh (Live)",
        "Nơi Này Có Anh (Hát Live)",
        "Nơi Này Có Anh (Trực Tiếp)",
        "Nơi Này Có Anh (Acoustic)",
        "Nơi Này Có Anh (Đệm Đàn)",
        "Nơi Này Có Anh (Instrumental)",
        "Nơi Này Có Anh (Nhạc Không Lời)",
        "Nơi Này Có Anh (Karaoke)",
        "Nơi Này Có Anh (Tone Nam)",
        "Nơi Này Có Anh (Tone Nữ)",
        "Nơi Này Có Anh (Slowed)",
        "Nơi Này Có Anh (Bản Chậm)",
        "Nơi Này Có Anh (Sped Up)",
        "Nơi Này Có Anh (Tua Nhanh)",
        "Nơi Này Có Anh (Nightcore)",
        "Nơi Này Có Anh (Lofi)",
        "Nơi Này Có Anh (Cover)",
        "Nơi Này Có Anh (Vietsub)",
        "Nơi Này Có Anh (Reaction)",
        "Nơi Này Có Anh (Teaser)",
        "Nơi Này Có Anh (8D)",
        "Nơi Này Có Anh (1 Hour)",
    ];
    for title in reject_variants {
        let cand = sample_song("bad", title, "Sơn Tùng M-TP", None, 260, Some("MUSIC_VIDEO_TYPE_ATV"));
        let bd = evaluate_candidate(&base, &cand);
        assert!(!bd.version_conflicts.is_empty(), "expected conflict for '{title}'");
        assert!(bd.score < ACCEPT_SONGS_PRIMARY, "expected '{title}' < accept bar, got {}", bd.score);
    }

    // EN <-> VI equivalent version pairs must match with zero version conflicts
    let equiv_pairs = [
        ("Track (Instrumental)", "Track (Nhạc Không Lời)"),
        ("Track (Live)", "Track (Hát Live)"),
        ("Track (Slowed)", "Track (Bản Chậm)"),
        ("Track (Sped Up)", "Track (Tua Nhanh)"),
        ("Track (Remix)", "Track (Bản Phối)"),
        ("Track (Acoustic)", "Track (Đệm Đàn)"),
        ("Track (Radio Edit)", "Track"),
    ];
    for (src_t, yt_t) in equiv_pairs {
        let t = trk(src_t, "Artist", "", 200_000, None);
        let c = sample_song("ok", yt_t, "Artist", None, 200, Some("MUSIC_VIDEO_TYPE_ATV"));
        let bd = evaluate_candidate(&t, &c);
        assert!(bd.version_conflicts.is_empty(), "unexpected conflict for '{src_t}' vs '{yt_t}': {:?}", bd.version_conflicts);
        assert!(bd.score >= ACCEPT_SONGS_PRIMARY, "expected '{src_t}' vs '{yt_t}' >= accept, got {}", bd.score);
    }
}

#[test]
fn golden_cross_script_matching_hangul_kana_cjk_cyrillic_vietnamese() {
    let cases = [
        // Korean Hangul <-> Romaji
        ("밤양갱", "비비", "Bam Yang Gang", "Bibi"),
        ("사랑해", "아이유", "Saranghae", "Aiyu"),
        ("사랑", "태연", "Sarang", "Taeyeon"),
        // Japanese Kana <-> Romaji
        ("アイドル", "ヨアソビ", "Aidoru", "YOASOBI"),
        ("うっせぇわ", "Ado", "Usseewa", "Ado"),
        ("レモン", "Kenshi Yonezu", "Lemon", "Kenshi Yonezu"),
        // Bilingual slash / pipe
        ("アイドル / Idol", "YOASOBI", "Idol", "YOASOBI"),
        // Traditional <-> Simplified / Shinjitai CJK
        ("告白氣球", "周杰倫", "告白气球", "周杰伦"),
        ("殘酷天使", "高橋洋子", "残酷天使", "高桥洋子"),
        ("晴天", "周杰倫", "晴天", "周杰伦"),
        ("稻香", "周杰倫", "稻香", "周杰伦"),
        // Cyrillic <-> Latin
        ("Судно", "Молчат Дома", "Sudno", "Molchat Doma"),
        ("Группа крови", "Кино", "Gruppa krovi", "Kino"),
        // Vietnamese with <-> without diacritics
        ("Nơi Này Có Anh", "Sơn Tùng M-TP", "Noi Nay Co Anh", "Son Tung M-TP"),
        ("Lạc Trôi", "Sơn Tùng M-TP", "Lac Troi", "Son Tung M-TP"),
        ("Đi Về Nhà", "Đen Vâu", "Di Ve Nha", "Den Vau"),
    ];
    for (st, sa, ct, ca) in cases {
        let t = trk(st, sa, "", 210_000, None);
        let c = sample_song("cs", ct, ca, None, 210, Some("MUSIC_VIDEO_TYPE_ATV"));
        let bd = evaluate_candidate(&t, &c);
        assert!(
            bd.title_sim >= 0.70,
            "cross-script title_sim too low for '{st}' vs '{ct}': {}",
            bd.title_sim
        );
        assert!(
            bd.score >= ACCEPT_SONGS_PRIMARY,
            "cross-script score too low for '{st} - {sa}' vs '{ct} - {ca}': {} (t={} a={})",
            bd.score, bd.title_sim, bd.artist_sim
        );
    }
}

#[test]
fn golden_official_channel_and_asymmetric_mv_duration_tolerance() {
    let song = trk("Blinding Lights", "The Weeknd", "After Hours", 200_000, None);
    let atv = official_song("atv", "Blinding Lights", "The Weeknd", Some("After Hours"), 200, Some("MUSIC_VIDEO_TYPE_ATV"));
    let omv_intro = official_song("omv", "Blinding Lights (Official Video)", "The Weeknd", None, 245, Some("MUSIC_VIDEO_TYPE_OMV"));
    let omv_short_cut = official_song("cut", "Blinding Lights (Official Video)", "The Weeknd", None, 170, Some("MUSIC_VIDEO_TYPE_OMV"));
    let ugc_fan = sample_song("ugc", "Blinding Lights", "Lyrics Channel 4K", None, 245, Some("MUSIC_VIDEO_TYPE_UGC"));

    let s_atv = evaluate_candidate(&song, &atv).score;
    let s_omv_intro = evaluate_candidate(&song, &omv_intro).score;
    let s_omv_cut = evaluate_candidate(&song, &omv_short_cut).score;
    let s_ugc = evaluate_candidate(&song, &ugc_fan).score;

    assert!(s_atv > s_omv_intro, "ATV should beat OMV with intro ({s_atv} vs {s_omv_intro})");
    assert!(s_omv_intro >= ACCEPT_VIDEOS, "strong official OMV +45s intro should pass ({s_omv_intro})");
    assert!(s_omv_cut < ACCEPT_VIDEOS, "shortened -30s cut must be rejected ({s_omv_cut})");
    assert!(s_ugc < ACCEPT_FALLBACK_BEST, "re-uploader lyrics UGC channel must be heavily penalized ({s_ugc})");
}

#[test]
fn golden_isrc_gate_ensemble_consensus_and_short_title_traps() {
    // 1. Corroborated ISRC ATV within ±4s fast-accepts at >= 0.92
    let t = trk("Past Lives", "sapientdream & Slushii", "Past Lives", 153_103, Some("QZNWZ2300001"));
    let isrc_ok = YTItem::Song(sample_song("real", "Past Lives", "sapientdream", None, 156, Some("MUSIC_VIDEO_TYPE_ATV")));
    let (ver, tent) = evaluate_isrc_results(&t, &[isrc_ok]);
    assert!(tent.is_none());
    let (s, bd) = ver.expect("corroborated ISRC ±3s ATV should verify");
    assert_eq!(s.id, "real");
    assert!(bd.score >= 0.92 && bd.isrc_matched);

    // 2. Tiny <= 3 item untranslatable ISRC ATV ±3s becomes tentative low-confidence fallback (< 0.74)
    let jp = trk("未知の歌", "謎の歌手", "", 200_000, Some("JPXXX2400001"));
    let alien_atv = YTItem::Song(sample_song("alien", "Completely Different Script", "Other Label", None, 202, Some("MUSIC_VIDEO_TYPE_ATV")));
    let (ver2, tent2) = evaluate_isrc_results(&jp, &[alien_atv]);
    assert!(ver2.is_none());
    let (_, tbd) = tent2.expect("small <= 3 item ISRC ATV within ±3s should stay tentative");
    assert!(tbd.tentative_isrc_only);
    assert!(tbd.score < LOW_CONFIDENCE_THRESHOLD);
    assert_eq!(review_reason(&tbd), "ISRC matched with different title — verify version");

    // 3. Consensus across queries resolves close ties
    let tie_track = trk("Stay", "The Kid LAROI & Justin Bieber", "", 141_000, None);
    let cand_a = YTItem::Song(sample_song("cand_a", "Stay", "The Kid LAROI", None, 141, Some("MUSIC_VIDEO_TYPE_ATV")));
    let cand_b = YTItem::Song(sample_song("cand_b", "Stay", "The Kid LAROI", None, 141, Some("MUSIC_VIDEO_TYPE_ATV")));
    let (winner, _) = select_ensemble_winner(&tie_track, &[(&[cand_a.clone(), cand_b], false), (&[cand_a], true)]).unwrap();
    assert_eq!(winner.id, "cand_a");

    // 4. Short title trap: "Stay" must not match "Stay With Me"
    let stay_with_me = sample_song("swm", "Stay With Me", "Sam Smith", None, 141, Some("MUSIC_VIDEO_TYPE_ATV"));
    assert!(score_candidate(&tie_track, &stay_with_me) < ACCEPT_FALLBACK_BEST);

    // 5. build_search_queries adds romanized query for non-Latin songs without duplicates
    let kr_track = trk("밤양갱", "비비", "Bam Yang Gang", 147_000, None);
    let qs = build_search_queries(&kr_track);
    assert!(qs.len() >= 3);
    assert!(qs.iter().any(|(q, f)| *f == "songs" && q.to_ascii_lowercase().contains("bamyanggaeng")));
}

#[test]
fn another_song_by_the_same_artist_is_doubted_and_a_translated_title_is_not() {
    let theme = trk("dark souls 3 lofi (main theme)", "tills chills", "", 181_103, None);
    let majula = official_song("majula", "majula (dark souls lofi)", "tills chills", Some("majula (dark souls lofi)"), 176, Some("MUSIC_VIDEO_TYPE_ATV"));
    let right = official_song("right", "dark souls lofi ~ dark souls III main menu theme", "tills chills", None, 182, Some("MUSIC_VIDEO_TYPE_UGC"));
    let doubted = evaluate_candidate(&theme, &majula);
    assert!(has_weak_title(&doubted), "{doubted:?}");
    assert!(outcome_from_pair(majula.clone(), doubted, Vec::new()).review_reason.is_some());
    let items = [YTItem::Song(majula), YTItem::Song(right)];
    assert_eq!(select_ensemble_winner(&theme, &[(&items, false)]).unwrap().0.id, "right");

    let song = trk("満ちてゆく", "Fujii Kaze", "", 315_000, None);
    let translated = official_song("kaze", "満ちてゆく - Michi Teyu Ku (Overflowing)", "Fujii Kaze", None, 316, Some("MUSIC_VIDEO_TYPE_ATV"));
    let bd = evaluate_candidate(&song, &translated);
    assert!(outcome_from_pair(translated, bd, Vec::new()).review_reason.is_none());
}

#[test]
fn golden_shared_match_cache_and_self_healing_poisoned_entries() {
    let dir = std::env::temp_dir().join(format!("natki-shared-cache-{}", uuid::Uuid::new_v4()));
    let cache = SharedMatchCache::open(&dir);

    let sp_track = trk("Past Lives", "sapientdream & Slushii", "Past Lives", 153_103, Some("QZNWZ2300001"));
    let am_track = SpotifyTrack { source_id: "am:1756182857".into(), ..sp_track.clone() };
    let dame_song = sample_song("n7W2OCNbESE", "Dame Tu Cosita", "El Chombo - Topic", None, 152, Some("MUSIC_VIDEO_TYPE_ATV"));
    let real_song = sample_song("pl_good", "Past Lives", "sapientdream", None, 153, Some("MUSIC_VIDEO_TYPE_ATV"));

    // Poisoned non-pinned entry must be rejected on read (self-healing)
    let poisoned = make_matched(dame_song.clone(), 0.85);
    assert!(!is_valid_cached_match(&am_track, &poisoned));
    cache.put_deferred(&sp_track, poisoned);
    assert!(cache.get(&am_track).is_none());

    // Valid match stored by Spotify is immediately reused by Apple Music via ISRC/fingerprint
    cache.put_deferred(&sp_track, make_matched(real_song.clone(), 0.96));
    cache.flush();

    let reopened = SharedMatchCache::open(&dir);
    let hit = reopened.get(&am_track).expect("shared cache should hit across platforms");
    assert_eq!(hit.video_id, "pl_good");

    // User pin always wins and survives even if it picks an unexpected track
    reopened.pin(&am_track, dame_song.clone());
    assert!(is_valid_cached_match(&am_track, &reopened.get(&am_track).unwrap()));
    reopened.put_deferred(&sp_track, make_matched(real_song.clone(), 0.99));
    assert_eq!(reopened.get(&am_track).unwrap().video_id, "n7W2OCNbESE");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn golden_65_case_accuracy_gate() {
    // Additional realistic accept/reject pairs bringing the Golden Benchmark Suite past 65+ cases.
    let accept_cases: &[(&str, &str, i64, &str, &str, i64)] = &[
        ("Midnight City", "M83", 243_000, "Midnight City", "M83 - Topic", 243),
        ("As It Was", "Harry Styles", 167_000, "As It Was (Official Audio)", "Harry Styles", 167),
        ("Bohemian Rhapsody", "Queen", 354_000, "Bohemian Rhapsody - Remastered 2011", "Queen Official", 355),
        ("Smells Like Teen Spirit", "Nirvana", 301_000, "Smells Like Teen Spirit (Album Version)", "Nirvana", 301),
        ("Chúng Ta Của Hiện Tại", "Sơn Tùng M-TP", 301_000, "Chung Ta Cua Hien Tai", "Son Tung M-TP", 302),
        ("Có Chắc Yêu Là Đây", "Sơn Tùng M-TP", 215_000, "Co Chac Yeu La Day", "Son Tung M-TP Official", 215),
        ("Bước Qua Nhau", "Vũ.", 257_000, "Buoc Qua Nhau", "Vu. - Topic", 257),
        ("Nàng Thơ", "Hoàng Dũng", 254_000, "Nang Tho (Official Audio)", "Hoang Dung", 254),
        ("Bình Yên", "Vũ. & Binz", 220_000, "Binh Yen", "Vu.", 220),
        ("See Tình", "Hoàng Thùy Linh", 185_000, "See Tinh", "Hoang Thuy Linh", 185),
        ("Đưa Nhau Đi Trốn", "Đen feat. Linh Cáo", 244_000, "Dua Nhau Di Tron", "Den, Linh Cao", 244),
        ("夜に駆ける", "YOASOBI", 261_000, "夜に駆ける", "YOASOBI", 261),
        ("怪獣の花唄", "Vaundy", 224_000, "怪獣の花唄", "Vaundy - Topic", 224),
        ("First Love", "宇多田ヒカル", 257_000, "First Love", "Utada Hikaru", 257),
        ("Seven", "Jungkook feat. Latto", 184_000, "Seven (Explicit Ver.)", "Jung Kook, Latto", 184),
        ("Attention", "NewJeans", 180_000, "Attention", "NewJeans - Topic", 180),
        ("Hype Boy", "NewJeans", 179_000, "Hype Boy", "NewJeans", 179),
        ("Ditto", "NewJeans", 185_000, "Ditto", "NewJeans", 185),
        ("Cruel Summer", "Taylor Swift", 178_000, "Cruel Summer", "Taylor Swift - Topic", 178),
        ("Starboy", "The Weeknd feat. Daft Punk", 230_000, "Starboy", "The Weeknd, Daft Punk", 230),
        ("One Kiss", "Calvin Harris & Dua Lipa", 214_000, "One Kiss", "Calvin Harris, Dua Lipa", 214),
        ("Senorita", "Shawn Mendes & Camila Cabello", 191_000, "Señorita", "Shawn Mendes, Camila Cabello", 191),
        ("River Flows in You", "Yiruma", 188_000, "River Flows In You", "Yiruma - Topic", 189),
        ("Dusk Till Dawn", "ZAYN ft. Sia", 239_000, "Dusk Till Dawn (Radio Edit)", "ZAYN, Sia", 239),
        ("Hotel California", "Eagles", 391_000, "Hotel California (2013 Remaster)", "Eagles", 391),
    ];
    for (st, sa, sdur, ct, ca, cdur) in accept_cases {
        let t = trk(st, sa, "", *sdur, None);
        let c = sample_song("ok", ct, ca, None, *cdur, Some("MUSIC_VIDEO_TYPE_ATV"));
        let bd = evaluate_candidate(&t, &c);
        assert!(
            bd.score >= ACCEPT_SONGS_PRIMARY,
            "expected accept for '{st} - {sa}' vs '{ct} - {ca}', got {} (t={} a={})",
            bd.score, bd.title_sim, bd.artist_sim
        );
    }

    let reject_cases: &[(&str, &str, i64, &str, &str, i64)] = &[
        ("Midnight City", "M83", 243_000, "Midnight City (Live at Hollywood Bowl)", "M83", 243),
        ("As It Was", "Harry Styles", 167_000, "As It Was (Sped Up)", "Harry Styles", 140),
        ("See Tình", "Hoàng Thùy Linh", 185_000, "See Tình (Vinahouse Remix)", "DJ Nonstop", 240),
        ("Nàng Thơ", "Hoàng Dũng", 254_000, "Nàng Thơ (Karaoke Tone Nam)", "Karaoke Beat", 254),
        ("Bước Qua Nhau", "Vũ.", 257_000, "Bước Qua Nhau (Nhạc Không Lời)", "Vũ.", 257),
        ("Cruel Summer", "Taylor Swift", 178_000, "Cruel Summer (Taylor Swift Cover)", "Random Singer", 178),
        ("Starboy", "The Weeknd", 230_000, "Starboy (8D Audio)", "8D Tunes", 230),
        ("Ditto", "NewJeans", 185_000, "Ditto (Dance Practice)", "NewJeans", 185),
        ("Hype Boy", "NewJeans", 179_000, "Hype Boy (Teaser)", "HYBE", 40),
        ("Attention", "NewJeans", 180_000, "Attention", "Charlie Puth", 208),
        ("Past Lives", "sapientdream & Slushii", 153_103, "Past Lives", "BØRNS", 254),
        ("Lạc Trôi", "Sơn Tùng M-TP", 233_000, "Lạc Trôi (Vietsub)", "Lyrics Channel", 233),
        ("Hotel California", "Eagles", 391_000, "Hotel California (Acoustic)", "Eagles", 420),
        ("First Love", "Utada Hikaru", 257_000, "First Love (1 Hour)", "Loop Music", 3600),
        ("River Flows in You", "Yiruma", 188_000, "River Flows in You (Guitar Version)", "Guitar Covers", 188),
    ];
    for (st, sa, sdur, ct, ca, cdur) in reject_cases {
        let t = trk(st, sa, "", *sdur, None);
        let c = sample_song("bad", ct, ca, None, *cdur, Some("MUSIC_VIDEO_TYPE_ATV"));
        let bd = evaluate_candidate(&t, &c);
        assert!(
            bd.score < ACCEPT_SONGS_PRIMARY,
            "expected reject for '{st} - {sa}' vs '{ct} - {ca}', got {} (conflicts={:?})",
            bd.score, bd.version_conflicts
        );
    }
}
