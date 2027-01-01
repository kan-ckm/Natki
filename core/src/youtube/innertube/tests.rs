    use super::*;

    #[test]
    fn classifies_rate_limit_and_block_errors() {
        assert!(InnerTube::is_rate_limit_or_block_error(
            "YouTube answered with an error (403)."
        ));
        assert!(InnerTube::is_rate_limit_or_block_error(
            "YouTube answered with an error (429)."
        ));
        assert!(InnerTube::is_rate_limit_or_block_error(
            "HTTP Too Many Requests"
        ));
        assert!(InnerTube::is_rate_limit_or_block_error(
            "Sign in to confirm you're not a bot"
        ));
        assert!(!InnerTube::is_rate_limit_or_block_error(
            "YouTube answered with an error (500)."
        ));
        assert!(!InnerTube::is_rate_limit_or_block_error(
            "Network error: timeout"
        ));
    }

    #[test]
    fn formats_http_error_detail_as_bounded_single_line() {
        let mut long_body = b"{\n  \"error\": \"quota\texceeded\",\n  \"msg\": \"".to_vec();
        long_body.extend(std::iter::repeat_n(b'x', 600));
        let detail = format_http_error_detail("search", "WEB_REMIX", 403, Some("120"), &long_body);
        assert!(detail.starts_with("search [WEB_REMIX] HTTP 403 (Retry-After: 120): { \"error\": \"quota exceeded\", \"msg\": \""));
        assert!(!detail.contains('\n'));
        assert!(!detail.contains('\t'));
        assert!(detail.len() < 470);

        let empty = format_http_error_detail("search", "WEB_REMIX", 429, None, b"   \n\t ");
        assert_eq!(empty, "search [WEB_REMIX] HTTP 429");
    }

    #[test]
    fn detects_bot_check_errors_and_escalates_cooldown() {
        assert!(InnerTube::is_bot_check_error(
            "Sign in to confirm you're not a bot"
        ));
        assert!(InnerTube::is_bot_check_error(
            "YouTube is checking this isn't a bot. Wait a moment."
        ));
        assert!(!InnerTube::is_bot_check_error(
            "YouTube answered with an error (403)."
        ));
        assert!(!InnerTube::is_bot_check_error("Network error: timed out"));

        let it = InnerTube::new();
        assert!(it.bot_cooldown_remaining().is_none());
        assert_eq!(it.record_bot_check(), Duration::from_secs(45));
        assert!(it.bot_cooldown_remaining().is_some());
        assert_eq!(it.record_bot_check(), Duration::from_secs(90));
        assert_eq!(it.record_bot_check(), Duration::from_secs(180));
        assert_eq!(it.record_bot_check(), Duration::from_secs(180));
        it.clear_bot_cooldown();
        assert!(it.bot_cooldown_remaining().is_none());
    }

    #[tokio::test]
    async fn stream_with_quality_short_circuits_during_bot_cooldown_without_escalating() {
        let it = InnerTube::new();
        it.record_bot_check();
        let before = it.bot_cooldown_remaining().expect("cooldown active");

        let err = it
            .stream_with_quality("dQw4w9WgXcQ", false, None)
            .await
            .expect_err("must short-circuit during cooldown");
        assert!(
            InnerTube::is_bot_check_error(&err),
            "unexpected error: {err}"
        );
        assert!(err.contains("Wait "));

        // must not bump cooldown from 45s -> 90s while merely short-circuiting
        let after = it.bot_cooldown_remaining().expect("cooldown still active");
        assert!(after <= before + Duration::from_secs(1));
    }

    #[tokio::test]
    async fn stream_with_quality_short_circuits_during_partial_stream_cooldown() {
        let it = InnerTube::new();
        let id = "8SpA_EOgi9E";
        assert_eq!(
            it.record_partial_stream(id),
            Duration::from_secs(PARTIAL_STREAM_COOLDOWN_SECS)
        );

        let err = it
            .stream_with_quality(id, false, None)
            .await
            .expect_err("must short-circuit during partial-stream cooldown");
        assert!(
            err.contains("only served the start of this song recently"),
            "unexpected error: {err}"
        );
        assert!(err.contains("Wait "));

        it.clear_partial_stream_cooldown(id);
        assert!(it.partial_stream_cooldown_remaining(id).is_none());
    }

    #[tokio::test]
    async fn ip_family_flips_bidirectionally_and_respects_cooldown() {
        let it = InnerTube::new();
        assert_eq!(it.active_ip_family(), IpFamily::Auto);
        assert_eq!(it.next_alternate_family(), None);

        if let Ok(mut guard) = it.ip_family.lock() {
            guard.last_player_family = Some(IpFamily::V6);
        }
        assert_eq!(it.next_alternate_family(), Some(IpFamily::V4));

        it.switch_ip_family(IpFamily::V4).await;
        assert_eq!(it.active_ip_family(), IpFamily::V4);
        assert_eq!(it.next_alternate_family(), Some(IpFamily::V6));

        it.recover().await;
        assert_eq!(it.active_ip_family(), IpFamily::V4);

        if let Ok(mut guard) = it.ip_family.lock() {
            guard.flip_cooldown_until = Some(std::time::Instant::now() + Duration::from_secs(60));
        }
        assert_eq!(it.next_alternate_family(), None);

        if let Ok(mut guard) = it.ip_family.lock() {
            guard.flip_cooldown_until = None;
        }
        assert_eq!(it.next_alternate_family(), Some(IpFamily::V6));
    }

    #[test]
    fn ranking_videos_prefers_omv_and_rejects_noise() {
        let mk = |id: &str, title: &str, artist: &str, dur: i64, mvt: Option<&str>| SongItem {
            id: id.into(),
            title: title.into(),
            artists: vec![ArtistRef {
                name: artist.into(),
                id: None,
            }],
            album: None,
            duration: Some(dur),
            thumbnail: String::new(),
            explicit: false,
            music_video_type: mvt.map(str::to_string),
            source: None,
        };
        let song = mk(
            "atv1",
            "Blinding Lights",
            "The Weeknd",
            200,
            Some("MUSIC_VIDEO_TYPE_ATV"),
        );
        let items = vec![
            YTItem::Song(mk(
                "teaser1",
                "Blinding Lights (Official Teaser)",
                "The Weeknd",
                35,
                Some("MUSIC_VIDEO_TYPE_OMV"),
            )),
            YTItem::Song(mk(
                "lyric1",
                "Blinding Lights (Official Lyric Video)",
                "The Weeknd",
                200,
                Some("MUSIC_VIDEO_TYPE_UGC"),
            )),
            YTItem::Song(mk(
                "live1",
                "Blinding Lights (Live)",
                "The Weeknd",
                210,
                Some("MUSIC_VIDEO_TYPE_OMV"),
            )),
            YTItem::Song(mk(
                "wrong1",
                "Blinding Lights",
                "Random Cover Band",
                200,
                Some("MUSIC_VIDEO_TYPE_OMV"),
            )),
            YTItem::Song(mk(
                "mv1",
                "The Weeknd - Blinding Lights (Official Music Video)",
                "TheWeekndVEVO",
                208,
                Some("MUSIC_VIDEO_TYPE_OMV"),
            )),
        ];
        assert_eq!(
            rank_music_videos(&song, &items).first().map(String::as_str),
            Some("mv1")
        );

        let only_noise = vec![
            YTItem::Song(mk(
                "react1",
                "Blinding Lights (Reaction)",
                "Some Reactor",
                600,
                Some("MUSIC_VIDEO_TYPE_UGC"),
            )),
            YTItem::Song(mk(
                "cover1",
                "Blinding Lights (Cover)",
                "The Weeknd",
                200,
                Some("MUSIC_VIDEO_TYPE_UGC"),
            )),
        ];
        assert!(rank_music_videos(&song, &only_noise).is_empty());
    }

    #[test]
    fn a_strangers_upload_is_never_the_songs_video() {
        let mk = |id: &str, title: &str, channel: &str, dur: i64, kind: &str| {
            YTItem::Song(SongItem {
                id: id.into(),
                title: title.into(),
                artists: vec![ArtistRef { name: channel.into(), id: None }],
                album: None,
                duration: Some(dur),
                thumbnail: String::new(),
                explicit: false,
                music_video_type: Some(kind.into()),
                source: None,
            })
        };
        let song = mk("zPOMR2tenHE", "Bad Apple!!", "nomico", 316, "MUSIC_VIDEO_TYPE_ATV").song().unwrap().clone();
        // someone playing the song on their own gear, with the singer's name in the title and nearly the same length
        let fan = mk("fan", "Alstroemeria Records ft. nomico - Bad Apple!! (SC-8850)", "Abstract 64", 314, "MUSIC_VIDEO_TYPE_UGC");
        assert!(rank_music_videos(&song, std::slice::from_ref(&fan)).is_empty());
        // a label's official upload under its own name still counts, and so does the artist's own channel
        let label = mk("label", "nomico - Bad Apple!!", "Some Label", 316, "MUSIC_VIDEO_TYPE_OMV");
        assert_eq!(rank_music_videos(&song, &[fan.clone(), label]), ["label"]);
        let own = mk("own", "Bad Apple!!", "nomico", 316, "MUSIC_VIDEO_TYPE_UGC");
        assert_eq!(rank_music_videos(&song, &[fan, own]), ["own"]);
    }

    #[test]
    fn the_name_on_youtube_tells_a_real_video_from_a_mislabelled_one() {
        let song = SongItem {
            id: "HfpR4tAmI7E".into(),
            title: "Love Me Not".into(),
            artists: vec![ArtistRef { name: "Ravyn Lenae".into(), id: None }],
            album: None,
            duration: Some(214),
            thumbnail: String::new(),
            explicit: false,
            music_video_type: Some("MUSIC_VIDEO_TYPE_ATV".into()),
            source: None,
        };
        let posted = |id: &str, title: &str, channel: &str| (id.to_string(), Some(PostedAs { title: title.into(), channel: channel.into() }));
        // youtube music gives both the same title, singer and official mark
        let lyrics = || posted("lyrics", "Love Me Not - Ravyn Lenae (Lyrics)", "HyperTunes");
        let real = posted("real", "Ravyn Lenae - Love Me Not (Official Music Video)", "Ravyn Lenae");
        assert_eq!(pick_real(&song, vec![lyrics(), real]).as_deref(), Some("real"));
        assert_eq!(pick_real(&song, vec![lyrics()]), None);
        assert_eq!(pick_real(&song, vec![posted("still", "Ravyn Lenae - Love Me Not", "Minimal Sounds")]), None);
        assert_eq!(pick_real(&song, vec![posted("label", "Ravyn Lenae - Love Me Not (Official Video)", "Atlantic"), posted("vevo", "Love Me Not", "RavynLenaeVEVO")]).as_deref(), Some("vevo"));
        assert_eq!(pick_real(&song, vec![posted("label", "Ravyn Lenae - Love Me Not | OFFICIAL MV", "Atlantic")]).as_deref(), Some("label"));
        // another song by someone whose name only starts the same, and the same song without the singing
        assert_eq!(pick_real(&song, vec![posted("other", "RAVYN LENAE NATURE - LOVE ME (OFFICIAL MUSIC VIDEO)", "RavynLenaeNatureVEVO")]), None);
        assert_eq!(pick_real(&song, vec![posted("bare", "Love Me Not Instrumental", "Ravyn Lenae")]), None);
        assert_eq!(pick_real(&song, vec![posted("sequel", "Ravyn Lenae - Love Me Not 2.0 (Official Music Video)", "Ravyn Lenae")]), None);
        let remix = SongItem { title: "Love Me Not (Opium Remix)".into(), ..song.clone() };
        assert_eq!(pick_real(&remix, vec![posted("plain", "Ravyn Lenae - Love Me Not (Official Music Video)", "Ravyn Lenae")]), None);
        assert_eq!(pick_real(&remix, vec![posted("remix", "Ravyn Lenae - Love Me Not (Opium Remix)", "Ravyn Lenae")]).as_deref(), Some("remix"));
        // no word from youtube
        assert_eq!(pick_real(&song, vec![lyrics(), ("quiet".into(), None)]).as_deref(), Some("quiet"));
    }

    #[test]
    fn strip_mv_noise_tags_handles_cjk_brackets_and_untyped_video_fallback() {
        assert_eq!(strip_mv_noise_tags("エミリア（CV：高橋李依）"), "エミリア");
        assert_eq!(
            strip_mv_noise_tags("Stay Alive「Regain」[Official]"),
            "Stay Alive"
        );
        assert!(is_youtube_video_id("yEnJ57zM12A"));
        assert!(!is_youtube_video_id("local:12345"));

        let untyped = SongItem {
            id: "yEnJ57zM12A".into(),
            title: "Stay Alive ~Regain~".into(),
            artists: vec![],
            album: None,
            duration: Some(294),
            thumbnail: String::new(),
            explicit: false,
            music_video_type: None,
            source: None,
        };
        assert_eq!(
            fallback_self_video_id(&untyped).as_deref(),
            Some("yEnJ57zM12A")
        );

        let local_same_len = SongItem {
            id: "local_12345".into(),
            source: Some("local".into()),
            ..untyped.clone()
        };
        assert!(fallback_self_video_id(&local_same_len).is_none());

        let atv = SongItem {
            music_video_type: Some("MUSIC_VIDEO_TYPE_ATV".into()),
            ..untyped
        };
        assert!(fallback_self_video_id(&atv).is_none());
    }

    #[tokio::test]
    async fn video_cache_serves_sd_hd_and_evicts_expired() {
        let it = InnerTube::new();
        let make = |h: u32| VideoStreamInfo {
            video_id: "vid12345678".into(),
            url: format!("https://example.com/{h}.mp4"),
            headers: HashMap::new(),
            width: if h == 720 { 1280 } else { 854 },
            height: h,
            fps: 30,
            init_range: Some((0, 700)),
            index_range: Some((701, 1400)),
            content_length: Some(1_000_000),
            duration: Some(180.0),
            is_hls: false,
        };
        it.store_cached_video(
            "vid12345678",
            CachedVideo {
                sd: Some(make(480)),
                hd: Some(make(720)),
                expires_at_unix: 200,
            },
            100,
        )
        .await;
        assert_eq!(
            it.cached_video_stream("vid12345678", false, 150)
                .await
                .unwrap()
                .height,
            480
        );
        assert_eq!(
            it.cached_video_stream("vid12345678", true, 150)
                .await
                .unwrap()
                .height,
            720
        );
        assert!(it
            .cached_video_stream("vid12345678", true, 200)
            .await
            .is_none());
    }

    // a real song's link before and after playback starts fresh, the second asked anew and served over the new connections
    #[tokio::test]
    #[ignore]
    async fn live_stream_link_after_a_fresh_start() {
        let innertube = InnerTube::new();
        let id = "dQw4w9WgXcQ";
        innertube
            .stream(id, false)
            .await
            .expect("a link before starting fresh");
        assert!(innertube.cached_stream(id).await.is_some());
        innertube.recover().await;
        assert!(innertube.cached_stream(id).await.is_none());
        let info = innertube
            .stream(id, false)
            .await
            .expect("a link after starting fresh");
        let mut first_bytes = innertube
            .play_http()
            .get(&info.url)
            .header("Range", "bytes=0-1023");
        for (k, v) in &info.headers {
            first_bytes = first_bytes.header(k, v);
        }
        let answer = first_bytes.send().await.expect("the song's first bytes");
        assert_eq!(answer.status().as_u16(), 206);
    }

    #[tokio::test]
    #[ignore]
    async fn live_stream_auto_flips_ip_family_on_bot_check() {
        let innertube = InnerTube::new();
        let id = std::env::var("NATKI_LIVE_VIDEO_ID").unwrap_or_else(|_| "398aoauysgk".to_string());
        let before = innertube.active_ip_family();
        let info = innertube
            .stream(&id, false)
            .await
            .expect("stream after auto ip flip");
        let after = innertube.active_ip_family();
        let mut req = innertube
            .stream_http()
            .get(&info.url)
            .header("Range", "bytes=0-1023");
        for (k, v) in &info.headers {
            req = req.header(k, v);
        }
        let resp = req.send().await.expect("first bytes");
        println!(
            "video={id} before={before:?} after={after:?} remote={:?} codec={} status={}",
            resp.remote_addr(),
            info.codec,
            resp.status().as_u16()
        );
        assert_eq!(resp.status().as_u16(), 206);
    }

    #[test]
    fn songs_are_asked_for_in_english_and_pages_in_the_listeners_language() {
        let tube = InnerTube::new();
        tube.set_locale(YouTubeLocale::parse("vi_VN", 420));
        let player = tube.locale_for("player");
        assert_eq!((player.hl.as_str(), player.gl.as_str()), ("en", "VN"));
        assert_eq!(tube.locale_for("browse").hl, "vi");
    }

    #[test]
    fn url_bound_ip_family_parses_v4_v6_and_missing() {
        assert_eq!(
            InnerTube::url_bound_ip_family(
                "https://rr1.googlevideo.com/videoplayback?expire=1&ip=203.0.113.5&itag=140"
            ),
            Some(IpFamily::V4)
        );
        assert_eq!(
            InnerTube::url_bound_ip_family(
                "https://rr1.googlevideo.com/videoplayback?ip=2405%3A4802%3A1234%3A%3A1&itag=140"
            ),
            Some(IpFamily::V6)
        );
        assert_eq!(
            InnerTube::url_bound_ip_family("https://rr1.googlevideo.com/videoplayback?itag=140"),
            None
        );
    }

    #[test]
    fn auth_headers_never_attach_to_native_clients() {
        let auth = YouTubeSessionAuth {
            cookie: Some("SID=abc; SAPISID=xyz".into()),
            use_for_playback: true,
            use_for_browse: true,
            ..YouTubeSessionAuth::default()
        };
        assert!(!InnerTube::should_attach_auth(
            &YouTubeClient::VISION_OS,
            "player",
            &auth
        ));
        assert!(!InnerTube::should_attach_auth(
            &YouTubeClient::IPAD_OS,
            "player",
            &auth
        ));
        assert!(InnerTube::should_attach_auth(
            &YouTubeClient::WEB_REMIX,
            "player",
            &auth
        ));
        assert!(InnerTube::should_attach_auth(
            &YouTubeClient::WEB_REMIX,
            "browse",
            &auth
        ));
        assert!(!InnerTube::should_attach_auth(
            &YouTubeClient::WEB_REMIX,
            "visitor_id",
            &auth
        ));

        let playback_only = YouTubeSessionAuth {
            use_for_browse: false,
            ..auth
        };
        assert!(InnerTube::should_attach_auth(
            &YouTubeClient::WEB_REMIX,
            "player",
            &playback_only
        ));
        assert!(!InnerTube::should_attach_auth(
            &YouTubeClient::WEB_REMIX,
            "browse",
            &playback_only
        ));
    }

    #[tokio::test]
    async fn pinned_ip_family_disables_auto_flip() {
        let it = InnerTube::new();
        it.apply_network_config(YouTubeNetworkConfig {
            ip_family: IpFamily::V4,
            proxy: None,
            potoken_url: None,
        })
        .await
        .unwrap();
        assert_eq!(it.active_ip_family(), IpFamily::V4);
        assert_eq!(it.next_alternate_family(), None);
    }

    #[test]
    fn stream_client_order_includes_android_vr_and_honors_preferred() {
        let it = InnerTube::new();
        let order: Vec<&str> = it
            .stream_client_order()
            .into_iter()
            .map(|c| c.name)
            .collect();
        assert_eq!(order, vec!["VISIONOS", "ANDROID_VR", "IOS"]);

        *it.preferred_stream_client.lock().unwrap() = Some("ANDROID_VR");
        let order2: Vec<&str> = it
            .stream_client_order()
            .into_iter()
            .map(|c| c.name)
            .collect();
        assert_eq!(order2, vec!["ANDROID_VR", "VISIONOS", "IOS"]);
    }

    #[tokio::test]
    async fn potoken_url_enables_web_remix_in_guest_stream_order() {
        let it = InnerTube::new();
        it.apply_network_config(YouTubeNetworkConfig {
            ip_family: IpFamily::Auto,
            proxy: None,
            potoken_url: Some("http://127.0.0.1:4416".into()),
        })
        .await
        .unwrap();
        let order: Vec<&str> = it
            .stream_client_order()
            .into_iter()
            .map(|c| c.name)
            .collect();
        assert_eq!(order, vec!["VISIONOS", "WEB_REMIX", "ANDROID_VR", "IOS"]);
    }

    #[test]
    fn web_page_parsing_reads_live_version_player_path_and_signature_timestamp() {
        let html = r#"..."INNERTUBE_CLIENT_VERSION":"1.20261213.16.00","x":1,"jsUrl":"\/s\/player\/e03ac44d\/player_es6.vflset\/en_US\/base.js"..."#;
        let (version, js) = parse_web_page(html);
        assert_eq!(version.as_deref(), Some("1.20261213.16.00"));
        assert_eq!(
            js.as_deref(),
            Some("/s/player/e03ac44d/player_es6.vflset/en_US/base.js")
        );

        assert_eq!(
            parse_signature_timestamp("var a={signatureTimestamp:20802,b:1}"),
            Some(20802)
        );
        assert_eq!(parse_signature_timestamp("sts:20802"), Some(20802));
        assert_eq!(parse_signature_timestamp("no timestamp here"), None);
        assert_eq!(parse_web_page("<html></html>"), (None, None));
    }

    #[test]
    fn stream_client_order_demoting_moves_failed_client_to_back() {
        let it = InnerTube::new();
        let order: Vec<&str> = it
            .stream_client_order_demoting(Some("VISIONOS"))
            .into_iter()
            .map(|c| c.name)
            .collect();
        assert_eq!(order, vec!["ANDROID_VR", "IOS", "VISIONOS"]);

        let unchanged: Vec<&str> = it
            .stream_client_order_demoting(Some("MISSING"))
            .into_iter()
            .map(|c| c.name)
            .collect();
        assert_eq!(unchanged, vec!["VISIONOS", "ANDROID_VR", "IOS"]);
    }

    #[tokio::test]
    async fn stream_http_for_url_handles_v4_v6_and_proxy() {
        let it = InnerTube::new();
        let _ = it.stream_http_for_url(
            "https://rr1.googlevideo.com/videoplayback?ip=203.0.113.5&itag=140",
        );
        let _ = it.stream_http_for_url(
            "https://rr1.googlevideo.com/videoplayback?ip=2405%3A4802%3A1234%3A%3A1&itag=140",
        );
        let _ = it.stream_http_for_url("https://rr1.googlevideo.com/videoplayback?itag=140");

        // With an active proxy, stream_http_for_url falls back to the proxied client cleanly.
        it.apply_network_config(YouTubeNetworkConfig {
            ip_family: IpFamily::Auto,
            proxy: Some(ProxyConfig {
                enabled: true,
                scheme: crate::youtube::session::ProxyScheme::Http,
                host_port: "127.0.0.1:8888".into(),
                username: String::new(),
                password: String::new(),
            }),
            potoken_url: None,
        })
        .await
        .unwrap();
        let _ = it.stream_http_for_url(
            "https://rr1.googlevideo.com/videoplayback?ip=203.0.113.5&itag=140",
        );
    }

    #[test]
    fn pick_stream_matching_prefers_exact_content_length_and_codec() {
        let it = InnerTube::new();
        let raw = r#"{
            "streamingData": {
                "expiresInSeconds": "21600",
                "adaptiveFormats": [
                    {
                        "url": "https://rr1.googlevideo.com/aac-small",
                        "mimeType": "audio/mp4; codecs=\"mp4a.40.2\"",
                        "bitrate": 128000,
                        "contentLength": "3000000",
                        "audioSampleRate": "44100"
                    },
                    {
                        "url": "https://rr1.googlevideo.com/aac-big",
                        "mimeType": "audio/mp4; codecs=\"mp4a.40.2\"",
                        "bitrate": 256000,
                        "contentLength": "5000000",
                        "audioSampleRate": "44100"
                    },
                    {
                        "url": "https://rr1.googlevideo.com/opus",
                        "mimeType": "audio/webm; codecs=\"opus\"",
                        "bitrate": 160000,
                        "contentLength": "3000000",
                        "audioSampleRate": "48000"
                    }
                ]
            }
        }"#;
        let json = Json::from_str(raw).expect("valid json");

        let (aac, size, _) = it
            .pick_stream_matching(
                &json,
                &YouTubeClient::ANDROID_VR,
                true,
                None,
                "vid1",
                0,
                Some(StreamMatch {
                    expected_total: Some(3_000_000),
                    expected_codec: Some("AAC"),
                }),
            )
            .expect("matching AAC stream");
        assert_eq!(aac.url, "https://rr1.googlevideo.com/aac-small");
        assert_eq!(aac.codec, "AAC");
        assert_eq!(aac.client_name, Some("ANDROID_VR"));
        assert_eq!(size, Some(3_000_000));

        let (opus, _, _) = it
            .pick_stream_matching(
                &json,
                &YouTubeClient::VISION_OS,
                true,
                None,
                "vid1",
                0,
                Some(StreamMatch {
                    expected_total: Some(3_000_000),
                    expected_codec: Some("Opus"),
                }),
            )
            .expect("matching Opus stream");
        assert_eq!(opus.url, "https://rr1.googlevideo.com/opus");
        assert_eq!(opus.codec, "Opus");
        assert_eq!(opus.client_name, Some("VISIONOS"));

        assert!(it
            .pick_stream_matching(
                &json,
                &YouTubeClient::VISION_OS,
                true,
                None,
                "vid1",
                0,
                Some(StreamMatch {
                    expected_total: Some(9_999_999),
                    expected_codec: Some("AAC"),
                }),
            )
            .is_none());
    }

    #[cfg(feature = "desktop")]
    #[tokio::test]
    async fn web_remix_resolves_ciphered_stream_and_n_parameter() {
        let it = InnerTube::new();
        let cipher = Arc::new(PlayerCipher::from_player_js(
            r#"
var helpers={reverse:function(a){a.reverse();},drop:function(a){a.splice(0,1);}};
var sigFn=function(a){a=a.split("");helpers.reverse(a);helpers.drop(a);return a.join("");};
function wire(a,c){a.set("alr","yes");c&&(c=sigFn(decodeURIComponent(c)));}
var nTransform=function(a){return a.split("").reverse().join("")+"_ok";};
function nWire(a){var b;if((b=a.get("n"))&&(b=nTransform(b),a.set("n",b))){}}
"#,
        ));
        assert!(cipher.has_sig());
        assert!(cipher.has_n());
        *it.web_config.write().await = Some(CachedWebConfig {
            config: WebPlayerConfig::default(),
            cipher: Some(cipher),
            valid_until: std::time::Instant::now() + Duration::from_secs(60),
        });

        let response = Json::from_str(
            r#"{
                "streamingData": {
                    "adaptiveFormats": [{
                        "signatureCipher": "s=12345&sp=sig&url=https%3A%2F%2Frr1.googlevideo.com%2Fvideoplayback%3Fitag%3D140%26n%3Dabcd",
                        "mimeType": "audio/mp4; codecs=\"mp4a.40.2\"",
                        "bitrate": 128000,
                        "contentLength": "3000000"
                    }]
                }
            }"#,
        )
        .expect("valid player response");
        let (stream, _, _) = it
            .pick_stream_async(
                &response,
                &YouTubeClient::WEB_REMIX,
                true,
                None,
                "vid1",
                0,
                None,
                None,
            )
            .await
            .expect("cipher decode")
            .expect("ciphered stream");
        let resolved = url::Url::parse(&stream.url).expect("resolved stream URL");
        let query: HashMap<_, _> = resolved.query_pairs().into_owned().collect();
        assert_eq!(query.get("sig").map(String::as_str), Some("4321"));
        assert_eq!(query.get("n").map(String::as_str), Some("dcba_ok"));
    }

    #[tokio::test]
    async fn network_or_auth_change_clears_bot_cooldown() {
        let it = InnerTube::new();
        it.record_bot_check();
        assert!(it.bot_cooldown_remaining().is_some());

        it.apply_network_config(YouTubeNetworkConfig {
            ip_family: IpFamily::V4,
            proxy: None,
            potoken_url: None,
        })
        .await
        .unwrap();
        assert!(it.bot_cooldown_remaining().is_none());

        it.record_bot_check();
        assert!(it.bot_cooldown_remaining().is_some());

        it.set_session_auth(YouTubeSessionAuth {
            cookie: Some("SID=a; SAPISID=b".into()),
            use_for_playback: true,
            ..YouTubeSessionAuth::default()
        })
        .await;
        assert!(it.bot_cooldown_remaining().is_none());
    }

    #[test]
    fn record_bot_check_error_appends_wait_seconds() {
        let it = InnerTube::new();
        let e1 = it.record_bot_check_error("VISIONOS: Sign in to confirm you’re not a bot".into());
        assert_eq!(
            crate::youtube::session::classify_stream_error_kind(&e1),
            crate::youtube::session::StreamErrorKind::BotCheck {
                cooldown_secs: Some(45),
                both_ip_blocked: false,
            }
        );
        let e2 = it.record_bot_check_error("VISIONOS: Sign in to confirm you're not a bot".into());
        assert_eq!(
            crate::youtube::session::classify_stream_error_kind(&e2),
            crate::youtube::session::StreamErrorKind::BotCheck {
                cooldown_secs: Some(90),
                both_ip_blocked: false,
            }
        );
    }

    #[test]
    fn normalize_data_sync_id_and_append_pot_work() {
        assert_eq!(
            normalize_data_sync_id("12345||67890"),
            Some("12345".to_string())
        );
        assert_eq!(normalize_data_sync_id("  abc  "), Some("abc".to_string()));
        assert_eq!(normalize_data_sync_id("   "), None);
        assert_eq!(normalize_data_sync_id("||rest"), None);

        let base = "https://rr1.googlevideo.com/videoplayback?itag=140&n=abc";
        let with_pot = append_pot_query_param(base, "my_pot_123");
        let parsed = url::Url::parse(&with_pot).unwrap();
        let map: HashMap<_, _> = parsed.query_pairs().into_owned().collect();
        assert_eq!(map.get("pot").map(String::as_str), Some("my_pot_123"));
        // Preserves existing pot param
        let existing = "https://rr1.googlevideo.com/videoplayback?itag=140&pot=already";
        assert_eq!(append_pot_query_param(existing, "new_pot"), existing);
    }

    #[tokio::test]
    async fn auth_and_potoken_put_web_remix_first() {
        let it = InnerTube::new();
        it.set_session_auth(YouTubeSessionAuth {
            cookie: Some("SID=a; SAPISID=b".into()),
            use_for_playback: true,
            ..YouTubeSessionAuth::default()
        })
        .await;
        it.apply_network_config(YouTubeNetworkConfig {
            ip_family: IpFamily::Auto,
            proxy: None,
            potoken_url: Some("http://127.0.0.1:4416".into()),
        })
        .await
        .unwrap();
        let order: Vec<&str> = it
            .stream_client_order()
            .into_iter()
            .map(|c| c.name)
            .collect();
        assert_eq!(order, vec!["WEB_REMIX", "VISIONOS", "ANDROID_VR", "IOS"]);
    }

    #[test]
    fn mixed_bot_check_and_partial_403_does_not_trigger_bot_cooldown() {
        let err = ClientTryError {
            message: "VISIONOS: Sign in to confirm you're not a bot | WEB_REMIX: only serves the start of the song (HTTP 403)".into(),
            partial_message: Some("WEB_REMIX: only serves the start of the song (HTTP 403)".into()),
            partial_hits: 1,
            anon_bot_check_hits: 1,
            auth_bot_check_hits: 0,
            network_error: false,
        };
        assert!(err.has_bot_check());
        assert!(!err.should_record_bot_cooldown());
        let facing = err.user_facing_error();
        assert!(!InnerTube::is_bot_check_error(&facing));
        assert!(facing.contains("HTTP 403"));
    }

    #[tokio::test]
    async fn anon_bot_cooldown_does_not_short_circuit_signed_in_playback() {
        let it = InnerTube::new();
        it.record_bot_check();
        assert!(it.stream_short_circuit_cooldown().is_some());

        it.set_session_auth(YouTubeSessionAuth {
            cookie: Some("SID=a; SAPISID=b".into()),
            use_for_playback: true,
            ..YouTubeSessionAuth::default()
        })
        .await;
        // set_session_auth clears cooldowns, so re-record an anonymous bot-check
        it.record_bot_check();
        assert!(it.bot_cooldown_remaining().is_some());
        assert!(it.auth_bot_cooldown_remaining().is_none());
        assert!(it.stream_short_circuit_cooldown().is_none());

        it.record_auth_bot_check();
        assert!(it.stream_short_circuit_cooldown().is_some());

        it.clear_bot_cooldown();
        assert!(it.bot_cooldown_remaining().is_none());
        assert!(it.auth_bot_cooldown_remaining().is_none());
        assert!(it.stream_short_circuit_cooldown().is_none());
    }

    #[tokio::test]
    async fn finalize_try_error_scopes_cooldown_to_anon_vs_auth_and_clears_stale_playability() {
        let it = InnerTube::new();

        let partial_err = ClientTryError {
            message: "VISIONOS: only serves the start of the song (HTTP 403)".into(),
            partial_message: Some("VISIONOS: only serves the start of the song (HTTP 403)".into()),
            partial_hits: 1,
            anon_bot_check_hits: 0,
            auth_bot_check_hits: 0,
            network_error: false,
        };
        let msg = it.finalize_try_error("AS4niFBHyDY", partial_err);
        assert!(msg.contains("HTTP 403"));
        assert!(it.bot_cooldown_remaining().is_none());
        assert!(it.auth_bot_cooldown_remaining().is_none());
        assert!(it.partial_stream_cooldown_remaining("AS4niFBHyDY").is_some());

        let anon_err = ClientTryError {
            message: "ANDROID_VR: Sign in to confirm you're not a bot".into(),
            partial_message: None,
            partial_hits: 0,
            anon_bot_check_hits: 1,
            auth_bot_check_hits: 0,
            network_error: false,
        };
        let msg = it.finalize_try_error("VJhN9D4SM_c", anon_err);
        assert!(msg.contains("Wait "));
        assert!(it.bot_cooldown_remaining().is_some());
        assert!(it.auth_bot_cooldown_remaining().is_none());

        // Simulate stale playability from an earlier song, then hit early cooldown return
        if let Ok(mut guard) = it.last_playability.lock() {
            *guard = Some("WEB_REMIX status=UNPLAYABLE reason=Some(\"Video unavailable\")".into());
        }
        let err = it
            .stream_with_quality("VJhN9D4SM_c", false, None)
            .await
            .expect_err("guest should short-circuit on anon bot cooldown");
        assert!(InnerTube::is_bot_check_error(&err));
        assert!(it.take_last_playability().is_none());

        it.clear_bot_cooldown();
        let auth_err = ClientTryError {
            message: "WEB_REMIX: Sign in to confirm you're not a bot".into(),
            partial_message: None,
            partial_hits: 0,
            anon_bot_check_hits: 0,
            auth_bot_check_hits: 1,
            network_error: false,
        };
        let msg = it.finalize_try_error("VJhN9D4SM_c", auth_err);
        assert!(msg.contains("Wait "));
        assert!(it.auth_bot_cooldown_remaining().is_some());
        assert!(it.bot_cooldown_remaining().is_none());
    }

    #[tokio::test]
    async fn builtin_potoken_provider_caches_deduplicates_and_puts_signed_in_web_remix_first() {
        use crate::youtube::potoken::PoTokenMintResult;
        use std::sync::atomic::AtomicUsize;

        let calls = Arc::new(AtomicUsize::new(0));
        let calls_ref = calls.clone();
        let it = InnerTube::new();
        it.set_builtin_potoken_provider(Arc::new(move |spec| {
            let calls_ref = calls_ref.clone();
            Box::pin(async move {
                let n = calls_ref.fetch_add(1, Ordering::SeqCst) + 1;
                tokio::time::sleep(Duration::from_millis(20)).await;
                Ok(PoTokenMintResult {
                    po_token: format!("pot_{n}_{}", spec.content_binding),
                    ttl_secs: 3600,
                })
            })
        }));

        assert!(it.has_builtin_potoken());
        let guest_order: Vec<&str> = it
            .stream_client_order()
            .into_iter()
            .map(|c| c.name)
            .collect();
        assert_eq!(guest_order, vec!["VISIONOS", "ANDROID_VR", "WEB_REMIX", "IOS"]);

        it.set_session_auth(YouTubeSessionAuth {
            cookie: Some("SID=a; SAPISID=b".into()),
            use_for_playback: true,
            ..YouTubeSessionAuth::default()
        })
        .await;
        let auth_order: Vec<&str> = it
            .stream_client_order()
            .into_iter()
            .map(|c| c.name)
            .collect();
        assert_eq!(auth_order, vec!["WEB_REMIX", "VISIONOS", "ANDROID_VR", "IOS"]);

        let (a, b) = tokio::join!(
            it.fetch_potoken(Some("bind_1")),
            it.fetch_potoken(Some("bind_1"))
        );
        assert_eq!(a.as_ref().map(|x| x.0.as_str()), Some("pot_1_bind_1"));
        assert_eq!(b.as_ref().map(|x| x.0.as_str()), Some("pot_1_bind_1"));
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        // Third call hits cache
        let c = it.fetch_potoken(Some("bind_1")).await;
        assert_eq!(c.as_ref().map(|x| x.0.as_str()), Some("pot_1_bind_1"));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn builtin_potoken_failure_sets_cooldown_and_resets_on_session_reset() {
        use std::sync::atomic::AtomicUsize;

        let calls = Arc::new(AtomicUsize::new(0));
        let calls_ref = calls.clone();
        let it = InnerTube::new();
        it.set_builtin_potoken_provider(Arc::new(move |_| {
            let calls_ref = calls_ref.clone();
            Box::pin(async move {
                calls_ref.fetch_add(1, Ordering::SeqCst);
                Err("simulated failure".to_string())
            })
        }));

        assert!(it.fetch_potoken(Some("bind_fail")).await.is_none());
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        // Immediate retry is suppressed by cooldown
        assert!(it.fetch_potoken(Some("bind_fail")).await.is_none());
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        it.reset_session().await;
        assert!(it.fetch_potoken(Some("bind_fail")).await.is_none());
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn network_fallback_family_and_error_prefix_behave_correctly() {
        let it = InnerTube::new();
        assert!(InnerTube::is_transport_network_error("Network error: timed out"));
        assert!(!InnerTube::is_transport_network_error("YouTube answered with an error (403)."));
        assert_eq!(it.next_alternate_family_for_network(), Some(IpFamily::V4));

        if let Ok(mut guard) = it.ip_family.lock() {
            guard.network_flip_cooldown_until =
                Some(std::time::Instant::now() + Duration::from_secs(60));
        }
        assert_eq!(it.next_alternate_family_for_network(), None);

        if let Ok(mut guard) = it.ip_family.lock() {
            guard.network_flip_cooldown_until = None;
            guard.pinned = IpFamily::V6;
            guard.active = IpFamily::V6;
        }
        assert_eq!(it.next_alternate_family_for_network(), None);
    }

    const TIMED_OUT: &str = "Network error: timed out: operation timed out";
    const RESET: &str = "Network error: connect failed: connection reset by peer";

    fn song_stream(url: &str) -> StreamInfo {
        serde_json::from_value(json!({
            "url": url, "proxyUrl": url, "headers": {}, "codec": "mp4a",
            "expiresAtUnix": 0, "isHls": false, "formatLabel": "AAC",
        }))
        .expect("stream info")
    }

    fn failure(reason: &str) -> ClientTryError {
        let mut tally = ClientTally::default();
        tally.refused(&YouTubeClient::VISION_OS, false, reason, &[], false);
        tally.into_error("nothing")
    }

    // answers each round in turn and keeps the ip family every one of them ran over
    async fn recover_with(
        it: &InnerTube,
        answers: Vec<Result<StreamInfo, ClientTryError>>,
    ) -> (Result<StreamInfo, String>, Vec<IpFamily>) {
        let answers = std::sync::Mutex::new(answers.into_iter());
        let families = std::sync::Mutex::new(Vec::new());
        let result = it
            .with_recovery("song", || {
                families.lock().unwrap().push(it.active_ip_family());
                let answer = answers.lock().unwrap().next().expect("one round too many");
                async move { answer }
            })
            .await;
        assert_eq!(answers.lock().unwrap().len(), 0, "every round was needed");
        (result, families.into_inner().unwrap())
    }

    #[test]
    fn one_dropped_connection_never_stops_the_other_clients() {
        let clients = [
            YouTubeClient::VISION_OS,
            YouTubeClient::ANDROID_VR,
            YouTubeClient::IPAD_OS,
        ];
        for other_network_ready in [true, false] {
            let mut tally = ClientTally::default();
            assert!(!tally.refused(&clients[0], false, RESET, &clients[1..], other_network_ready));
            assert!(clients[1..].iter().all(|c| !tally.skips(c)));
            assert!(tally.into_error("nothing").network_error);
        }
    }

    #[test]
    fn a_timed_out_host_is_skipped_but_the_other_host_is_still_asked() {
        let clients = [
            YouTubeClient::VISION_OS,
            YouTubeClient::ANDROID_VR,
            YouTubeClient::IPAD_OS,
        ];
        // behind a proxy, on a chosen ip family or right after a flip there's no other network to go to
        let mut tally = ClientTally::default();
        assert!(!tally.refused(&clients[0], false, TIMED_OUT, &clients[1..], false));
        assert!(tally.skips(&clients[1]), "the same host would time out again");
        assert!(!tally.skips(&clients[2]));

        let mut tally = ClientTally::default();
        assert!(tally.refused(&clients[0], false, TIMED_OUT, &clients[1..], true));
    }

    #[tokio::test]
    async fn network_errors_try_the_other_family_then_come_back_for_a_full_round() {
        let it = InnerTube::new();
        *it.visitor_data.write().await = Some("visitor".into());
        let (result, families) = recover_with(
            &it,
            vec![Err(failure(RESET)), Err(failure(RESET)), Ok(song_stream("https://a"))],
        )
        .await;
        assert_eq!(result.unwrap().url, "https://a");
        assert_eq!(families, vec![IpFamily::Auto, IpFamily::V4, IpFamily::Auto]);
        assert_eq!(it.visitor_data.read().await.as_deref(), Some("visitor"));

        // the flip is on cooldown now, and the bot check one isn't touched by it
        assert_eq!(it.next_alternate_family_for_network(), None);
        it.ip_family.lock().unwrap().last_player_family = Some(IpFamily::V6);
        assert_eq!(it.next_alternate_family(), Some(IpFamily::V4));
        let (result, families) = recover_with(&it, vec![Err(failure(RESET))]).await;
        assert!(result.unwrap_err().contains("connection reset"));
        assert_eq!(families, vec![IpFamily::Auto]);
    }

    #[tokio::test]
    async fn network_error_stays_on_the_family_that_worked() {
        let it = InnerTube::new();
        let (result, _) = recover_with(
            &it,
            vec![Err(failure(TIMED_OUT)), Ok(song_stream("https://b"))],
        )
        .await;
        assert!(result.is_ok());
        assert_eq!(it.active_ip_family(), IpFamily::V4);
    }

    #[tokio::test]
    async fn bot_check_on_both_families_starts_the_cooldown() {
        let it = InnerTube::new();
        it.ip_family.lock().unwrap().last_player_family = Some(IpFamily::V6);
        let bot = "YouTube is checking this isn't a bot.";
        let (result, families) =
            recover_with(&it, vec![Err(failure(bot)), Err(failure(bot))]).await;
        assert!(result.unwrap_err().contains("Wait "));
        assert_eq!(families, vec![IpFamily::Auto, IpFamily::V4]);
        assert!(it.both_ip_families_blocked.load(Ordering::Acquire));
        assert!(it.bot_cooldown_remaining().is_some());
        assert_eq!(it.next_alternate_family(), None);
    }

    #[tokio::test]
    async fn half_served_song_gets_one_round_with_a_new_visitor() {
        let it = InnerTube::new();
        *it.visitor_data.write().await = Some("visitor".into());
        let mut tally = ClientTally::default();
        tally.only_partial(&YouTubeClient::VISION_OS, "only serves the start");
        let (result, _) = recover_with(
            &it,
            vec![Err(tally.into_error("nothing")), Ok(song_stream("https://c"))],
        )
        .await;
        assert!(result.is_ok());
        assert_eq!(*it.visitor_data.read().await, None);
    }

    fn half_song() -> ClientTryError {
        let mut tally = ClientTally::default();
        tally.only_partial(&YouTubeClient::VISION_OS, "only serves the start");
        tally.into_error("nothing")
    }

    #[tokio::test]
    async fn a_half_served_song_gets_several_visitors_on_the_other_family() {
        let it = InnerTube::new();
        it.ip_family.lock().unwrap().last_player_family = Some(IpFamily::V6);
        let (result, families) =
            recover_with(&it, vec![Err(half_song()), Err(half_song()), Ok(song_stream("https://d"))]).await;
        assert!(result.is_ok());
        assert_eq!(families, vec![IpFamily::Auto, IpFamily::V4, IpFamily::V4]);
        // the songs after it start out where this one played
        assert_eq!(it.active_ip_family(), IpFamily::V4);
    }

    #[tokio::test]
    async fn bad_luck_with_one_song_never_locks_the_next_ones_out_of_the_other_family() {
        let it = InnerTube::new();
        it.ip_family.lock().unwrap().last_player_family = Some(IpFamily::V6);
        let (result, families) = recover_with(&it, (0..5).map(|_| Err(half_song())).collect()).await;
        assert!(result.is_err());
        assert_eq!(families, vec![IpFamily::Auto, IpFamily::V4, IpFamily::V4, IpFamily::V4, IpFamily::Auto]);
        it.ip_family.lock().unwrap().last_player_family = Some(IpFamily::V6);
        assert_eq!(it.next_alternate_family(), Some(IpFamily::V4));
    }

    #[tokio::test]
    async fn a_family_that_plays_songs_is_not_left_over_one_bad_visitor() {
        let it = InnerTube::new();
        it.switch_ip_family(IpFamily::V4).await;
        it.ip_family.lock().unwrap().played_over = Some(IpFamily::V4);
        let (result, families) = recover_with(&it, vec![Err(half_song()), Ok(song_stream("https://e"))]).await;
        assert!(result.is_ok());
        assert_eq!(families, vec![IpFamily::V4, IpFamily::V4]);
    }

    #[tokio::test]
    async fn a_family_with_no_way_through_is_dropped_at_once() {
        let it = InnerTube::new();
        it.ip_family.lock().unwrap().last_player_family = Some(IpFamily::V6);
        let (result, families) =
            recover_with(&it, vec![Err(half_song()), Err(failure(RESET)), Ok(song_stream("https://f"))]).await;
        assert!(result.is_ok());
        assert_eq!(families, vec![IpFamily::Auto, IpFamily::V4, IpFamily::Auto]);
        it.ip_family.lock().unwrap().last_player_family = Some(IpFamily::V6);
        assert_eq!(it.next_alternate_family(), None);
    }

    #[tokio::test]
    async fn a_chosen_ip_version_is_kept_and_only_the_visitor_changes() {
        let it = InnerTube::new();
        it.apply_network_config(YouTubeNetworkConfig { ip_family: IpFamily::V4, ..Default::default() }).await.unwrap();
        let (result, families) =
            recover_with(&it, vec![Err(half_song()), Err(half_song()), Ok(song_stream("https://g"))]).await;
        assert!(result.is_ok());
        assert_eq!(families, vec![IpFamily::V4; 3]);
    }
