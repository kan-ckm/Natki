// links only the phone's player opens, opus before aac, and the hls version when the direct link stops after its first megabyte

use super::*;

static RE_HLS_URI: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"URI="(http[^"]+)""#).expect("hls uri regex"));
static RE_HLS_SIZE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"RESOLUTION=(\d+)x(\d+)").expect("hls size regex"));
static RE_HLS_GROUP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"GROUP-ID="(\d+)""#).expect("hls group regex"));

// the best sounding format, or one near 96 kbps to spare mobile data
pub(super) fn pick_format<'a>(audio: &[&'a Json], high_quality: bool) -> Option<&'a Json> {
    let bitrate = |f: &Json| f.get("bitrate").int().unwrap_or(0);
    let is_opus = |f: &Json| f.get("mimeType").string().is_some_and(|m| m.contains("opus"));
    if high_quality {
        // at nearly the same bitrate opus sounds better
        audio.iter().copied().max_by_key(|f| bitrate(f) + if is_opus(f) { 4_000 } else { 0 })
    } else {
        audio.iter().copied().min_by_key(|f| (bitrate(f) - 96_000).abs())
    }
}

// the audio only playlist out of a master, never the variants with video, which would spend data on frames nobody sees
fn pick_hls_audio(master: &str, high_quality: bool) -> Option<String> {
    let audio = master
        .lines()
        .filter(|l| l.starts_with("#EXT-X-MEDIA:") && l.contains("TYPE=AUDIO"))
        .filter_map(|l| {
            let url = RE_HLS_URI.captures(l)?[1].to_string();
            // named after the itag, 233 is the low one and 234 the high one
            let itag: u32 = RE_HLS_GROUP.captures(l).and_then(|c| c[1].parse().ok()).unwrap_or(0);
            Some((itag, url))
        });
    let picked = if high_quality { audio.max_by_key(|(itag, _)| *itag) } else { audio.min_by_key(|(itag, _)| *itag) };
    picked.map(|(_, url)| url)
}

// the sharpest h.264 playlist up to max_height, or the smallest above it. it has no sound, that is a playlist of its own
fn pick_hls_video(master: &str, max_height: u32) -> Option<(u32, u32, String)> {
    let mut sizes: Vec<(u32, u32, String)> = Vec::new();
    let mut lines = master.lines();
    while let Some(line) = lines.next() {
        if !line.starts_with("#EXT-X-STREAM-INF:") || !line.contains("avc1") || !line.contains("AUDIO=") {
            continue;
        }
        let Some(size) = RE_HLS_SIZE.captures(line) else { continue };
        let (Ok(width), Ok(height)) = (size[1].parse(), size[2].parse()) else { continue };
        if let Some(url) = lines.next().filter(|url| url.starts_with("http")) {
            sizes.push((width, height, url.to_string()));
        }
    }
    sizes.retain(|(_, height, _)| *height >= 240);
    sizes.sort_by_key(|(_, height, _)| *height);
    let fits = sizes.iter().rposition(|(_, height, _)| *height <= max_height).unwrap_or(0);
    (fits < sizes.len()).then(|| sizes.swap_remove(fits))
}

// the last piece of the song in an audio playlist
fn last_hls_piece(playlist: &str, playlist_url: &str) -> Option<String> {
    let piece = playlist.lines().map(str::trim).rfind(|l| !l.is_empty() && !l.starts_with('#'))?;
    Some(url::Url::parse(playlist_url).ok()?.join(piece).ok()?.to_string())
}

impl InnerTube {
    // nothing when youtube offers no hls version, an error when it does but refuses to serve the song through it.
    // over a refused ip family the playlists still open and only the pieces give 403, so one of those is asked for too
    pub(super) async fn hls_stream(
        &self,
        response: &Json,
        client: &YouTubeClient,
        high_quality: bool,
        now_unix: i64,
    ) -> Result<Option<StreamInfo>, String> {
        if matches!(self.player, Player::Desktop) {
            return Ok(None);
        }
        let streaming = response.get("streamingData");
        let Some(master_url) = streaming.get("hlsManifestUrl").string() else {
            return Ok(None);
        };
        let headers = client.stream_headers();
        let master = self.hls_playlist(&master_url, &headers).await?;
        let Some(url) = pick_hls_audio(&master, high_quality) else {
            return Ok(None);
        };
        self.probe_hls(&url, &headers).await?;
        let seconds = response.get("videoDetails").get("lengthSeconds").string().and_then(|s| s.parse().ok());
        Ok(Some(StreamInfo {
            url,
            proxy_url: String::new(),
            headers,
            codec: "AAC".to_string(),
            sample_rate: None,
            bitrate: None,
            loudness_db: streams::loudness_of(response),
            expires_at_unix: now_unix + streaming.get("expiresInSeconds").int().unwrap_or(21_540) - 60,
            is_hls: true,
            approx_duration: seconds,
            format_label: "AAC HLS".to_string(),
            content_length: None,
            mime_type: Some("application/x-mpegURL".to_string()),
            patched_init: None,
            client_name: Some(client.name),
        }))
    }

    // the video without its sound for a phone whose direct link stops early, kept for when the song is opened again
    pub(super) async fn hls_video(
        &self,
        response: &Json,
        client: &YouTubeClient,
        video_id: &str,
        max_height: u32,
        now_unix: i64,
    ) -> Result<Option<VideoStreamInfo>, String> {
        if matches!(self.player, Player::Desktop) {
            return Ok(None);
        }
        let streaming = response.get("streamingData");
        let Some(master_url) = streaming.get("hlsManifestUrl").string() else {
            return Ok(None);
        };
        let headers = client.stream_headers();
        let master = self.hls_playlist(&master_url, &headers).await?;
        let Some((width, height, url)) = pick_hls_video(&master, max_height) else {
            return Ok(None);
        };
        self.probe_hls(&url, &headers).await?;
        let info = VideoStreamInfo {
            video_id: video_id.to_string(),
            url,
            headers,
            width,
            height,
            fps: 30,
            init_range: None,
            index_range: None,
            content_length: None,
            duration: response.get("videoDetails").get("lengthSeconds").double(),
            is_hls: true,
        };
        let expires_at_unix = now_unix + streaming.get("expiresInSeconds").int().unwrap_or(21_540) - 60;
        // in the one quality it was asked for, the other would be another two requests
        let (sd, hd) = if max_height > 480 { (None, Some(info.clone())) } else { (Some(info.clone()), None) };
        self.store_cached_video(video_id, CachedVideo { sd, hd, expires_at_unix }, now_unix).await;
        Ok(Some(info))
    }

    async fn probe_hls(&self, url: &str, headers: &HashMap<String, String>) -> Result<(), String> {
        let playlist = self.hls_playlist(url, headers).await?;
        let piece = last_hls_piece(&playlist, url).ok_or("hls playlist is empty")?;
        self.probe_byte_range(&piece, headers, 0, false).await.map_err(|e| format!("hls {e}"))
    }

    async fn hls_playlist(&self, url: &str, headers: &HashMap<String, String>) -> Result<String, String> {
        let (active, bound) = self.align_ip_family_for_url(url);
        let mut req = self.stream_http_for_url(url).get(url).timeout(Duration::from_secs(10));
        for (k, v) in headers {
            req = req.header(k, v);
        }
        let answer = self.exchange(req, bound.unwrap_or(active)).await.map_err(|e| format!("hls playlist net={e}"))?;
        if answer.status != 200 {
            return Err(format!("hls playlist HTTP {}", answer.status));
        }
        Ok(String::from_utf8_lossy(&answer.body).into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MASTER: &str = r#"#EXTM3U
#EXT-X-MEDIA:URI="https://m.example/itag/233/a.m3u8",TYPE=AUDIO,GROUP-ID="233",NAME="Default",DEFAULT=YES
#EXT-X-MEDIA:URI="https://m.example/itag/234/b.m3u8",TYPE=AUDIO,GROUP-ID="234",NAME="Default",DEFAULT=YES
#EXT-X-STREAM-INF:BANDWIDTH=1000000,CODECS="avc1.4D401E,mp4a.40.2",AUDIO="234"
https://m.example/video.m3u8"#;

    #[test]
    fn hls_gives_the_audio_only_playlist_for_the_quality() {
        assert_eq!(pick_hls_audio(MASTER, true).as_deref(), Some("https://m.example/itag/234/b.m3u8"));
        assert_eq!(pick_hls_audio(MASTER, false).as_deref(), Some("https://m.example/itag/233/a.m3u8"));
        let video_only: Vec<&str> = MASTER.lines().filter(|l| !l.contains("TYPE=AUDIO")).collect();
        assert_eq!(pick_hls_audio(&video_only.join("\n"), true), None);
    }

    #[test]
    fn hls_gives_the_sharpest_silent_h264_that_fits() {
        let master = r#"#EXTM3U
#EXT-X-STREAM-INF:BANDWIDTH=3,CODECS="avc1.4D401F,mp4a.40.2",RESOLUTION=1280x720,AUDIO="234"
https://m.example/720.m3u8
#EXT-X-STREAM-INF:BANDWIDTH=2,CODECS="avc1.4D401E,mp4a.40.2",RESOLUTION=854x480,AUDIO="234"
https://m.example/480.m3u8
#EXT-X-STREAM-INF:BANDWIDTH=1,CODECS="avc1.4D400C,mp4a.40.5",RESOLUTION=256x144,AUDIO="233"
https://m.example/144.m3u8
#EXT-X-STREAM-INF:BANDWIDTH=2,CODECS="vp09.00.30.08,mp4a.40.2",RESOLUTION=640x480,AUDIO="234"
https://m.example/vp9.m3u8
#EXT-X-STREAM-INF:BANDWIDTH=2,CODECS="avc1.4D401E,mp4a.40.2",RESOLUTION=640x470
https://m.example/with-sound.m3u8"#;
        let pick = |max| pick_hls_video(master, max).map(|(_, _, url)| url);
        assert_eq!(pick(480).as_deref(), Some("https://m.example/480.m3u8"));
        assert_eq!(pick(720).as_deref(), Some("https://m.example/720.m3u8"));
        assert_eq!(pick(360).as_deref(), Some("https://m.example/480.m3u8"));
        assert_eq!(pick_hls_video("#EXTM3U", 480), None);
    }

    fn player_answer() -> Value {
        json!({ "streamingData": { "adaptiveFormats": [
            { "itag": 140, "mimeType": "audio/mp4; codecs=\"mp4a.40.2\"", "bitrate": 130_000, "url": "https://r.example/140" },
            { "itag": 250, "mimeType": "audio/webm; codecs=\"opus\"", "bitrate": 70_000, "url": "https://r.example/250" },
            { "itag": 251, "mimeType": "audio/webm; codecs=\"opus\"", "bitrate": 128_000, "url": "https://r.example/251" },
        ] } })
    }

    #[test]
    fn the_phone_takes_opus_and_the_desktop_keeps_aac() {
        let answer = Json::from_str(&player_answer().to_string()).unwrap();
        let pick = |tube: &InnerTube, high| {
            tube.pick_stream_candidate(&answer, &YouTubeClient::VISION_OS, high, None, "v", 0, false, None)
                .and_then(|c| c.direct_url)
                .unwrap()
        };
        let phone = InnerTube::for_phone(Arc::new(|_| Box::pin(async { Err("nothing is sent here".to_string()) })));
        assert_eq!(pick(&phone, true), "https://r.example/251");
        assert_eq!(pick(&phone, false), "https://r.example/250");
        assert_eq!(pick(&InnerTube::new(), true), "https://r.example/140");
    }

    #[test]
    fn the_last_piece_of_a_song_is_found_in_its_playlist() {
        let full = "#EXTM3U\n#EXTINF:5,\nhttps://p.example/1.ts\n#EXTINF:5,\nhttps://p.example/2.ts\n#EXT-X-ENDLIST\n";
        assert_eq!(last_hls_piece(full, "https://m.example/a/b.m3u8").as_deref(), Some("https://p.example/2.ts"));
        assert_eq!(last_hls_piece("#EXTM3U\n2.ts", "https://m.example/a/b.m3u8").as_deref(), Some("https://m.example/a/2.ts"));
        assert_eq!(last_hls_piece("#EXTM3U\n#EXT-X-ENDLIST", "https://m.example/a/b.m3u8"), None);
    }

    #[derive(Clone, Copy, PartialEq)]
    enum OverV6 {
        BotCheck,
        // playlists open, but every piece of the song gives 403
        RefusedPieces,
    }

    // a youtube that cuts every direct link short and lets no song through over ipv6
    fn youtube_without_v6(over_v6: OverV6) -> (Arc<InnerTube>, Arc<std::sync::Mutex<Vec<ApiRequest>>>) {
        let asked = Arc::new(std::sync::Mutex::new(Vec::new()));
        let log = asked.clone();
        let send: SendFn = Arc::new(move |request: ApiRequest| {
            log.lock().unwrap().push(request.clone());
            Box::pin(async move {
                let family = if request.family == IpFamily::V4 { IpFamily::V4 } else { IpFamily::V6 };
                let (status, body) = if request.url.contains("/player") {
                    let refused = family == IpFamily::V6 && over_v6 == OverV6::BotCheck;
                    let mut answer = player_answer();
                    answer["streamingData"]["hlsManifestUrl"] = json!("https://m.example/master.m3u8");
                    answer["playabilityStatus"] = if refused {
                        json!({ "status": "LOGIN_REQUIRED", "reason": "Sign in to confirm you’re not a bot" })
                    } else {
                        json!({ "status": "OK" })
                    };
                    (200, answer.to_string())
                } else if request.url.ends_with("master.m3u8") {
                    (200, MASTER.to_string())
                } else if request.url.ends_with("b.m3u8") {
                    (200, "#EXTM3U\n#EXTINF:5,\nhttps://p.example/last.ts\n#EXT-X-ENDLIST".to_string())
                } else if request.url.ends_with("last.ts") && family == IpFamily::V4 {
                    (206, "x".to_string())
                } else if request.url.contains("visitor_id") {
                    (200, json!({ "responseContext": { "visitorData": "visitor" } }).to_string())
                } else {
                    (403, String::new())
                };
                Ok(ApiAnswer { status, body: body.into_bytes(), family: Some(family), ..Default::default() })
            })
        });
        (InnerTube::for_phone(send), asked)
    }

    #[tokio::test]
    async fn a_phone_gets_past_a_bot_check_and_a_cut_off_link() {
        let (phone, asked) = youtube_without_v6(OverV6::BotCheck);
        let info = phone.stream("song", true).await.unwrap();
        assert!(info.is_hls);
        assert_eq!(info.url, "https://m.example/itag/234/b.m3u8");
        assert_eq!(phone.current_ip_family_label(), "V4");
        assert_eq!(asked.lock().unwrap().iter().filter(|r| r.url.contains("/player")).count(), 2);
    }

    #[tokio::test]
    async fn a_phone_leaves_an_ip_family_that_refuses_the_song_itself() {
        let (phone, asked) = youtube_without_v6(OverV6::RefusedPieces);
        let info = phone.stream("song", true).await.unwrap();
        assert!(info.is_hls);
        assert_eq!(phone.current_ip_family_label(), "V4");
        // the next song goes straight to where this one played
        asked.lock().unwrap().clear();
        phone.stream("another song", true).await.unwrap();
        assert!(asked.lock().unwrap().iter().all(|r| r.family == IpFamily::V4));
    }

    #[tokio::test]
    async fn reopening_the_app_starts_over_the_ip_family_that_played() {
        let dir = std::env::temp_dir().join(format!("natki-ip-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let (phone, _) = youtube_without_v6(OverV6::RefusedPieces);
        phone.attach_session_store(&dir).await;
        phone.stream("song", true).await.unwrap();

        let (reopened, asked) = youtube_without_v6(OverV6::RefusedPieces);
        reopened.attach_session_store(&dir).await;
        reopened.stream("song", true).await.unwrap();
        assert!(asked.lock().unwrap().iter().all(|r| r.family == IpFamily::V4));

        // a family someone chose is left alone
        let (chosen, _) = youtube_without_v6(OverV6::RefusedPieces);
        chosen.apply_network_config(YouTubeNetworkConfig { ip_family: IpFamily::V6, ..Default::default() }).await.unwrap();
        chosen.attach_session_store(&dir).await;
        assert_eq!(chosen.current_ip_family_label(), "V6");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn a_phone_kept_on_a_refused_ip_family_says_so_instead_of_giving_a_dead_link() {
        let (phone, _) = youtube_without_v6(OverV6::RefusedPieces);
        phone.apply_network_config(YouTubeNetworkConfig { ip_family: IpFamily::V6, ..Default::default() }).await.unwrap();
        assert!(phone.stream("song", true).await.is_err());
    }

    #[test]
    fn hls_links_name_their_address_in_the_path() {
        let v4 = "https://manifest.googlevideo.com/api/manifest/hls_playlist/expire/1/ip/203.0.113.7/id/x";
        let v6 = "https://manifest.googlevideo.com/api/manifest/hls_playlist/ip/2001%3Adb8%3A%3A1/id/x";
        assert_eq!(InnerTube::url_bound_ip_family(v4), Some(IpFamily::V4));
        assert_eq!(InnerTube::url_bound_ip_family(v6), Some(IpFamily::V6));
    }

    // the phone knows no types, so only youtube's card tells a video from a cover that stands still
    #[tokio::test]
    async fn a_phone_asks_what_a_song_is_before_showing_its_own_video() {
        let asked = Arc::new(std::sync::Mutex::new(Vec::new()));
        let log = asked.clone();
        let send: SendFn = Arc::new(move |request: ApiRequest| {
            log.lock().unwrap().push(request.url.clone());
            Box::pin(async move {
                let card = |title: &str, by: &str| json!({ "title": title, "author_name": by }).to_string();
                let body = if request.url.contains("v=videovideo1") {
                    card("Rick Astley - Never Gonna Give You Up (Official Video)", "Rick Astley")
                } else if request.url.contains("v=covercover1") {
                    card("Never Gonna Give You Up", "Rick Astley - Topic")
                } else {
                    json!({}).to_string()
                };
                Ok(ApiAnswer { status: 200, body: body.into_bytes(), ..Default::default() })
            })
        });
        let phone = InnerTube::for_phone(send);
        let song = |id: &str| SongItem {
            id: id.into(),
            title: "Never Gonna Give You Up".into(),
            artists: vec![ArtistRef { name: "Rick Astley".into(), id: None }],
            ..Default::default()
        };
        assert_eq!(phone.find_music_video_id(&song("videovideo1")).await.as_deref(), Some("videovideo1"));
        assert_eq!(asked.lock().unwrap().len(), 1);
        assert_eq!(phone.find_music_video_id(&song("covercover1")).await, None);
    }
}
