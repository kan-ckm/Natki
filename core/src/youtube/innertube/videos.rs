// the video that goes with a song

use super::*;

impl InnerTube {
    // finds the official music video id matching a song, or returns its own id when it already is a video
    pub async fn find_music_video_id(&self, song: &SongItem) -> Option<String> {
        if song.is_video() {
            return Some(song.id.clone());
        }
        let title = song.title.trim();
        if title.is_empty() {
            return None;
        }
        let artist = song.artist_names();
        let query = if artist.trim().is_empty() {
            title.to_string()
        } else {
            format!("{title} {artist}")
        };
        if let Ok(found) = self.search(&query, "videos").await {
            if let Some(id) = pick_best_music_video_id(song, &found.items) {
                return Some(id);
            }
        }
        // retry once with CJK/bracket noise tags stripped (e.g. "エミリア（CV：高橋李依）")
        let clean_title = strip_mv_noise_tags(title);
        let clean_artist = strip_mv_noise_tags(&artist);
        let clean_query = if clean_artist.trim().is_empty() {
            clean_title.clone()
        } else {
            format!("{clean_title} {clean_artist}")
        };
        if clean_query != query {
            if let Ok(found) = self.search(&clean_query, "videos").await {
                if let Some(id) = pick_best_music_video_id(song, &found.items) {
                    return Some(id);
                }
            }
        }
        // untyped YouTube items (type=None) are often music videos or anime edits; play their own video instead of failing
        fallback_self_video_id(song)
    }

    pub(super) async fn cache_video_formats(
        &self,
        response: &Json,
        client: &YouTubeClient,
        video_id: &str,
        now_unix: i64,
    ) {
        let sd = self.pick_video_stream(response, client, video_id, 480);
        let hd = self.pick_video_stream(response, client, video_id, 720);
        if sd.is_none() && hd.is_none() {
            return;
        }
        let lifetime = response
            .get("streamingData")
            .get("expiresInSeconds")
            .int()
            .unwrap_or(21_540);
        let expires_at_unix = now_unix + lifetime - 60;
        self.store_cached_video(
            video_id,
            CachedVideo {
                sd,
                hd,
                expires_at_unix,
            },
            now_unix,
        )
        .await;
    }

    pub(super) async fn store_cached_video(&self, video_id: &str, entry: CachedVideo, now_unix: i64) {
        let mut cache = self.video_cache.write().await;
        cache.retain(|_, v| v.expires_at_unix > now_unix);
        while cache.len() >= 48 {
            let Some(oldest) = cache
                .iter()
                .min_by_key(|(_, v)| v.expires_at_unix)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            cache.remove(&oldest);
        }
        cache.insert(video_id.to_string(), entry);
    }

    pub(super) async fn cached_video_stream(
        &self,
        video_id: &str,
        high_quality: bool,
        now_unix: i64,
    ) -> Option<VideoStreamInfo> {
        let mut cache = self.video_cache.write().await;
        cache.retain(|_, v| v.expires_at_unix > now_unix);
        let entry = cache.get(video_id)?;
        if high_quality {
            entry.hd.clone().or_else(|| entry.sd.clone())
        } else {
            entry.sd.clone().or_else(|| entry.hd.clone())
        }
    }

    // resolves an adaptive h.264 mp4 video stream for pure rust playback in the player cover
    pub async fn video_stream(
        &self,
        video_id: &str,
        high_quality: bool,
    ) -> Result<VideoStreamInfo, String> {
        let now_unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        if let Some(cached) = self
            .cached_video_stream(video_id, high_quality, now_unix)
            .await
        {
            return Ok(cached);
        }
        if let Some(rem) = self.bot_cooldown_remaining() {
            return Err(format!(
                "YouTube is checking this isn't a bot. Wait {}s.",
                rem.as_secs().max(1)
            ));
        }
        let max_height = if high_quality { 720 } else { 480 };
        match self.try_video_clients(video_id, max_height).await {
            Ok(info) => Ok(info),
            Err((err, partial_hits, reason_count)) => {
                let all_partial = partial_hits > 0 && partial_hits == reason_count;
                let is_bot_check = Self::is_bot_check_error(&err);
                if is_bot_check || all_partial {
                    if let Some(alt) = self.next_alternate_family() {
                        let prev = self.active_ip_family();
                        self.switch_ip_family(alt).await;
                        match self.try_video_clients(video_id, max_height).await {
                            Ok(info) => return Ok(info),
                            Err((alt_err, _, _)) => {
                                self.cool_down_ip_flips();
                                self.switch_ip_family(prev).await;
                                // Video fetches must never escalate the global audio bot_cooldown
                                if Self::is_bot_check_error(&alt_err) {
                                    return Err(alt_err);
                                }
                                if is_bot_check {
                                    return Err(err);
                                }
                                return Err(err);
                            }
                        }
                    }
                    if is_bot_check {
                        return Err(err);
                    } else if all_partial {
                        self.forget_visitors().await;
                        match self.try_video_clients(video_id, max_height).await {
                            Ok(info) => return Ok(info),
                            Err((retry_err, _, _)) => return Err(retry_err),
                        }
                    }
                }
                Err(err)
            }
        }
    }

    pub(super) async fn try_video_clients(
        &self,
        video_id: &str,
        max_height: u32,
    ) -> Result<VideoStreamInfo, (String, usize, usize)> {
        let clients = [
            YouTubeClient::VISION_OS,
            YouTubeClient::ANDROID_VR,
            YouTubeClient::IPAD_OS,
        ];
        let mut reasons = Vec::new();
        let mut partial_hits = 0usize;
        for client in &clients {
            let (response, _) = match self.player_with_retry(client, video_id).await {
                Ok(r) => r,
                Err(e) => {
                    reasons.push(format!("{}: {e}", client.name));
                    if Self::is_bot_check_error(&e) {
                        break;
                    }
                    continue;
                }
            };
            let Some(picked) = self.pick_video_stream(&response, client, video_id, max_height)
            else {
                reasons.push(format!("{}: no playable h264 format", client.name));
                continue;
            };
            self.align_ip_family_for_url(&picked.url);
            if client.needs_whole_song_probe {
                if let Err(detail) = self
                    .probe_whole_url(&picked.url, &picked.headers, picked.content_length)
                    .await
                {
                    partial_hits += 1;
                    reasons.push(format!(
                        "{}: probe failed ({}x{}, {detail})",
                        client.name, picked.width, picked.height
                    ));
                    continue;
                }
            }
            let now_unix = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs() as i64;
            self.cache_video_formats(&response, client, video_id, now_unix)
                .await;
            return Ok(picked);
        }
        Err((
            format!(
                "Couldn't find a playable H.264 video stream ({})",
                reasons.join(" | ")
            ),
            partial_hits,
            reasons.len(),
        ))
    }

    pub(super) fn pick_video_stream(
        &self,
        response: &Json,
        client: &YouTubeClient,
        video_id: &str,
        max_height: u32,
    ) -> Option<VideoStreamInfo> {
        let range_of = |obj: &Json, name: &str| -> Option<(u64, u64)> {
            let r = obj.get(name);
            let s = r.get("start").int().and_then(|v| u64::try_from(v).ok())?;
            let e = r.get("end").int().and_then(|v| u64::try_from(v).ok())?;
            (e >= s).then_some((s, e))
        };
        let formats = response.get("streamingData").get("adaptiveFormats").array();
        let mut h264: Vec<(u32, u32, &Json)> = formats
            .iter()
            .filter_map(|f| {
                let mime = f.get("mimeType").string()?;
                if !mime.starts_with("video/mp4") || !mime.contains("avc1") {
                    return None;
                }
                let _url = f.get("url").string()?;
                range_of(f, "initRange")?;
                range_of(f, "indexRange")?;
                let h = f.get("height").int().and_then(|v| u32::try_from(v).ok())?;
                let br = f
                    .get("bitrate")
                    .int()
                    .and_then(|v| u32::try_from(v).ok())
                    .unwrap_or(0);
                (h >= 240).then_some((h, br, f))
            })
            .collect();
        if h264.is_empty() {
            return None;
        }
        // prefer the sharpest stream up to max_height, falling back to the smallest available above it
        h264.sort_by_key(|(h, br, _)| (*h, *br));
        let chosen = h264
            .iter()
            .rev()
            .find(|(h, _, _)| *h <= max_height)
            .or_else(|| h264.first())?;
        let f = &chosen.2;
        let url = f.get("url").string()?;
        let width = f
            .get("width")
            .int()
            .and_then(|v| u32::try_from(v).ok())
            .unwrap_or(0);
        let height = chosen.0;
        let fps = f
            .get("fps")
            .int()
            .and_then(|v| u32::try_from(v).ok())
            .unwrap_or(30);
        let duration = f
            .get("approxDurationMs")
            .double()
            .map(|ms| ms / 1000.0)
            .or_else(|| response.get("videoDetails").get("lengthSeconds").double());
        Some(VideoStreamInfo {
            video_id: video_id.to_string(),
            url,
            headers: client.stream_headers(),
            width,
            height,
            fps,
            init_range: range_of(f, "initRange"),
            index_range: range_of(f, "indexRange"),
            content_length: f
                .get("contentLength")
                .int()
                .and_then(|v| u64::try_from(v).ok()),
            duration,
        })
    }
}
