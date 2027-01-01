// finding a song a link that plays, one client after another

use super::*;

// how far the song is from the loudness youtube evens everything out to
pub(super) fn loudness_of(response: &Json) -> Option<f64> {
    response.get("playerConfig").get("audioConfig").get("loudnessDb").double()
}

impl InnerTube {
    pub async fn stream(
        &self,
        video_id: &str,
        prefer_high_quality: bool,
    ) -> Result<StreamInfo, String> {
        self.stream_with_quality(video_id, prefer_high_quality, None)
            .await
    }

    pub async fn stream_with_quality(
        &self,
        video_id: &str,
        prefer_high_quality: bool,
        quality: Option<&str>,
    ) -> Result<StreamInfo, String> {
        let now_unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        if let Some(cached) = self.stream_cache.read().await.get(video_id).cloned() {
            if cached.expires_at_unix > now_unix {
                return Ok(cached);
            }
        }

        if let Some(rem) = self.stream_short_circuit_cooldown() {
            let _ = self.take_last_playability();
            return Err(format!(
                "YouTube is checking this isn't a bot. Wait {}s.",
                rem.as_secs().max(1)
            ));
        }
        if let Some(rem) = self.partial_stream_cooldown_remaining(video_id) {
            let _ = self.take_last_playability();
            return Err(format!(
                "YouTube only served the start of this song recently. Wait {}s.",
                rem.as_secs().max(1)
            ));
        }

        // Clear stale refusal diagnostics from any earlier track before probing this one
        let _ = self.take_last_playability();
        let port = self.get_proxy_port().await;
        self.with_recovery(video_id, || {
            self.try_stream_clients(video_id, prefer_high_quality, quality, port, now_unix)
        })
            .await
    }

    // runs a round over the clients, and when it fails for a reason another connection or visitor can fix, another one that way
    pub(super) async fn with_recovery<F, Fut>(&self, video_id: &str, attempt: F) -> Result<StreamInfo, String>
    where
        F: Fn() -> Fut,
        Fut: std::future::Future<Output = Result<StreamInfo, ClientTryError>>,
    {
        let started = std::time::Instant::now();
        let err = match attempt().await {
            Ok(info) => return Ok(info),
            Err(err) => err,
        };
        if err.half_served() {
            return self.recover_half_served(video_id, err, attempt).await;
        }
        if err.has_bot_check() {
            return self.recover_from_refusal(video_id, err, attempt).await;
        }
        if !err.network_error {
            return Err(err.user_facing_error());
        }
        let Some(alt) = self.next_alternate_family_for_network() else {
            return Err(err.user_facing_error());
        };
        let prev = self.active_ip_family();
        self.connect_over(alt).await;
        if let Ok(info) = attempt().await {
            return Ok(info);
        }
        if let Ok(mut guard) = self.ip_family.lock() {
            guard.network_flip_cooldown_until =
                Some(std::time::Instant::now() + Duration::from_secs(NETWORK_FLIP_COOLDOWN_SECS));
        }
        self.connect_over(prev).await;
        if started.elapsed() >= NETWORK_RETRY_BUDGET {
            return Err(err.user_facing_error());
        }
        // the first round may have stopped early for the other family, so this one asks every client
        attempt()
            .await
            .map_err(|retry_err| self.finalize_try_error(video_id, retry_err))
    }

    // about one new visitor in three gets half songs whatever the ip family, and some networks get nothing else over one
    // family. so one bad round proves little, and the other family gets a few visitors before it's given up on
    async fn recover_half_served<F, Fut>(&self, video_id: &str, err: ClientTryError, attempt: F) -> Result<StreamInfo, String>
    where
        F: Fn() -> Fut,
        Fut: std::future::Future<Output = Result<StreamInfo, ClientTryError>>,
    {
        let started = std::time::Instant::now();
        let here = self.active_ip_family();
        let mut other = self.next_alternate_family();
        let rounds = match other {
            None => vec![here],
            Some(alt) if self.plays_over_current_family() => vec![here, here, alt],
            Some(alt) => vec![alt; 3],
        };
        let mut last = err;
        // a round here closes the list, for when the other family turns out not to work at all
        for family in rounds.into_iter().chain([here]) {
            if started.elapsed() >= NETWORK_RETRY_BUDGET {
                break;
            }
            let family = if family == here || other.is_some() { family } else { here };
            if family == self.active_ip_family() {
                self.forget_visitors().await;
            } else {
                self.switch_ip_family(family).await;
            }
            let failed = match attempt().await {
                Ok(info) => return Ok(info),
                Err(failed) => failed,
            };
            self.append_playability_detail(&format!("then over {}: {}", self.current_ip_family_label(), failed.message));
            if family == here {
                last = failed;
                if !last.half_served() {
                    break;
                }
            } else if !failed.half_served() {
                // no way through or a bot check there, neither of which a new visitor helps with
                self.cool_down_ip_flips();
                other = None;
            }
        }
        if self.active_ip_family() != here {
            self.switch_ip_family(here).await;
        }
        Err(self.finalize_try_error(video_id, last))
    }

    pub(super) async fn recover_from_refusal<F, Fut>(
        &self,
        video_id: &str,
        err: ClientTryError,
        attempt: F,
    ) -> Result<StreamInfo, String>
    where
        F: Fn() -> Fut,
        Fut: std::future::Future<Output = Result<StreamInfo, ClientTryError>>,
    {
        if let Some(alt) = self.next_alternate_family() {
            let prev = self.active_ip_family();
            self.switch_ip_family(alt).await;
            let alt_err = match attempt().await {
                Ok(info) => return Ok(info),
                Err(alt_err) => alt_err,
            };
            self.cool_down_ip_flips();
            // revert so single-stack networks stay on their working family
            self.switch_ip_family(prev).await;
            if err.has_bot_check() && alt_err.has_bot_check() {
                self.both_ip_families_blocked.store(true, Ordering::Release);
            }
            if !err.should_record_bot_cooldown() && alt_err.partial_hits > 0 {
                self.record_partial_stream(video_id);
                return Err(alt_err.user_facing_error());
            }
        } else if err.partial_hits > 0 {
            // Single-stack network or flip on cooldown: one fresh visitor retry before cooling down
            self.forget_visitors().await;
            return attempt().await.map_err(|retry_err| self.finalize_try_error(video_id, retry_err));
        }
        Err(self.finalize_try_error(video_id, err))
    }

    pub(super) fn stream_client_order(&self) -> Vec<YouTubeClient> {
        let has_auth_playback = self
            .auth
            .read()
            .map(|a| a.use_for_playback && a.has_cookie())
            .unwrap_or(false);
        let has_external_potoken = self
            .network
            .read()
            .map(|n| n.effective_potoken_url().is_some())
            .unwrap_or(false);
        let has_builtin = self.has_builtin_potoken();
        let mut clients = Vec::with_capacity(4);
        if has_auth_playback && (has_external_potoken || has_builtin) {
            clients.push(YouTubeClient::WEB_REMIX);
            clients.push(YouTubeClient::VISION_OS);
            clients.push(YouTubeClient::ANDROID_VR);
        } else if has_auth_playback || has_external_potoken {
            clients.push(YouTubeClient::VISION_OS);
            clients.push(YouTubeClient::WEB_REMIX);
            clients.push(YouTubeClient::ANDROID_VR);
        } else if has_builtin {
            clients.push(YouTubeClient::VISION_OS);
            clients.push(YouTubeClient::ANDROID_VR);
            clients.push(YouTubeClient::WEB_REMIX);
        } else {
            clients.push(YouTubeClient::VISION_OS);
            clients.push(YouTubeClient::ANDROID_VR);
        }
        clients.push(YouTubeClient::IPAD_OS);
        if let Some(pref) = self.preferred_stream_client.lock().ok().and_then(|g| *g) {
            if let Some(idx) = clients.iter().position(|c| c.name == pref) {
                if idx > 0 {
                    let chosen = clients.remove(idx);
                    clients.insert(0, chosen);
                }
            }
        }
        clients
    }

    pub(super) fn stream_client_order_demoting(&self, demote: Option<&str>) -> Vec<YouTubeClient> {
        let mut clients = self.stream_client_order();
        if let Some(name) = demote {
            if let Some(idx) = clients.iter().position(|c| c.name == name) {
                if idx + 1 < clients.len() {
                    let chosen = clients.remove(idx);
                    clients.push(chosen);
                }
            }
        }
        clients
    }

    pub(super) async fn cache_stream_entry(&self, video_id: &str, info: &StreamInfo, now_unix: i64) {
        // prune expired links and cap the cache so long sessions never pile up stream entries
        let mut cache = self.stream_cache.write().await;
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
        cache.insert(video_id.to_string(), info.clone());
    }

    // replaces a dropped mid-song stream by demoting the failing client and verifying a byte near EOF before returning
    pub async fn refresh_stream_after_drop(
        &self,
        video_id: &str,
        prefer_high_quality: bool,
        failed_client: Option<&str>,
        at_byte: u64,
        expected_total: Option<u64>,
        expected_codec: &str,
    ) -> Result<StreamInfo, String> {
        // Clear stale refusal diagnostics before refreshing so later songs never inherit them
        let _ = self.take_last_playability();
        self.invalidate_stream(video_id).await;
        if let Some(name) = failed_client {
            if let Ok(mut pref) = self.preferred_stream_client.lock() {
                if *pref == Some(name) {
                    *pref = None;
                }
            }
        }
        if let Some(rem) = self.stream_short_circuit_cooldown() {
            return Err(format!(
                "YouTube is checking this isn't a bot. Wait {}s.",
                rem.as_secs().max(1)
            ));
        }

        let now_unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        let port = self.get_proxy_port().await;
        let target = RefreshTarget {
            failed_client,
            at_byte,
            expected_total,
            expected_codec,
        };

        self.with_recovery(video_id, || {
            self.try_refresh_clients(video_id, prefer_high_quality, &target, port, now_unix)
        })
            .await
    }

    pub(super) fn client_cooldown_remaining(&self, with_auth: bool) -> Option<Duration> {
        if with_auth {
            self.auth_bot_cooldown_remaining()
        } else {
            self.bot_cooldown_remaining()
        }
    }

    // remembers the client that worked and everything its answer is good for
    pub(super) async fn accept_stream(
        &self,
        video_id: &str,
        client: &YouTubeClient,
        with_auth: bool,
        response: &Json,
        info: &StreamInfo,
        now_unix: i64,
    ) {
        if let Ok(mut pref) = self.preferred_stream_client.lock() {
            *pref = Some(client.name);
        }
        if let Some(family) = Self::url_bound_ip_family(&info.url) {
            if let Ok(mut guard) = self.ip_family.lock() {
                guard.played_over = Some(family);
            }
        }
        // reuse adaptive h.264 video formats from the same /player response so opening video costs 0 extra requests
        // where the song itself needed hls its direct links stop early, and those of the video do too
        if !info.is_hls {
            self.cache_video_formats(response, client, video_id, now_unix)
                .await;
        }
        self.cache_stream_entry(video_id, info, now_unix).await;
        self.both_ip_families_blocked
            .store(false, Ordering::Release);
        if with_auth {
            self.clear_auth_bot_cooldown();
        } else {
            self.clear_bot_cooldown();
        }
        self.clear_partial_stream_cooldown(video_id);
    }

    pub(super) async fn try_refresh_clients(
        &self,
        video_id: &str,
        prefer_high_quality: bool,
        target: &RefreshTarget<'_>,
        port: u16,
        now_unix: i64,
    ) -> Result<StreamInfo, ClientTryError> {
        let mut tally = ClientTally::default();
        let clients = self.stream_client_order_demoting(target.failed_client);
        let auth_playback = self.has_auth_playback();
        let match_req = StreamMatch {
            expected_total: target.expected_total,
            expected_codec: Some(target.expected_codec),
        };

        for (idx, client) in clients.iter().enumerate() {
            if tally.skips(client) {
                continue;
            }
            let is_auth_client = auth_playback && client.send_origin_headers;
            if let Some(rem) = self.client_cooldown_remaining(is_auth_client) {
                tally.failed(
                    client,
                    &format!(
                        "YouTube is checking this isn't a bot. Wait {}s.",
                        rem.as_secs().max(1)
                    ),
                );
                continue;
            }
            let (response, po_token) = match self.player_with_retry(client, video_id).await {
                Ok(r) => r,
                Err(reason) => {
                    let other_network_ready = self.next_alternate_family_for_network().is_some();
                    let left = &clients[idx + 1..];
                    if tally.refused(client, is_auth_client, &reason, left, other_network_ready) {
                        break;
                    }
                    continue;
                }
            };

            let picked = self
                .pick_stream_async(
                    &response,
                    client,
                    prefer_high_quality,
                    None,
                    video_id,
                    port,
                    Some(match_req),
                    po_token.as_deref(),
                )
                .await;
            let (info, size, _init_end) = match picked {
                Ok(Some(stream)) => stream,
                Ok(None) => {
                    tally.failed(client, "no matching stream found");
                    continue;
                }
                Err(detail) => {
                    self.append_playability_detail(&detail);
                    tally.failed(client, &detail);
                    continue;
                }
            };

            let (probe_byte, accept_416) = match target.expected_total.or(size) {
                Some(s) if s > 1 => (s - 1, false),
                _ => {
                    let probe = target.at_byte.max(2 * 1024 * 1024);
                    (probe, target.at_byte < 2 * 1024 * 1024)
                }
            };
            if let Err(detail) = self
                .probe_byte_range(&info.url, &info.headers, probe_byte, accept_416)
                .await
            {
                tally.only_partial(client, &format!("refresh probe failed ({detail})"));
                continue;
            }

            self.accept_stream(video_id, client, is_auth_client, &response, &info, now_unix)
                .await;
            return Ok(info);
        }

        Err(tally.into_error("Couldn't refresh this song's stream."))
    }

    pub(super) async fn try_stream_clients(
        &self,
        video_id: &str,
        prefer_high_quality: bool,
        quality: Option<&str>,
        port: u16,
        now_unix: i64,
    ) -> Result<StreamInfo, ClientTryError> {
        let mut tally = ClientTally::default();
        let clients = self.stream_client_order();
        let auth_playback = self.has_auth_playback();

        for (idx, client) in clients.iter().enumerate() {
            if tally.skips(client) {
                continue;
            }
            let is_auth_client = auth_playback && client.send_origin_headers;
            if let Some(rem) = self.client_cooldown_remaining(is_auth_client) {
                tally.failed(
                    client,
                    &format!(
                        "YouTube is checking this isn't a bot. Wait {}s.",
                        rem.as_secs().max(1)
                    ),
                );
                continue;
            }
            let (response, po_token) = match self.player_with_retry(client, video_id).await {
                Ok(r) => r,
                Err(reason) => {
                    let other_network_ready = self.next_alternate_family_for_network().is_some();
                    let left = &clients[idx + 1..];
                    if tally.refused(client, is_auth_client, &reason, left, other_network_ready) {
                        break;
                    }
                    continue;
                }
            };

            let picked = self
                .pick_stream_async(
                    &response,
                    client,
                    prefer_high_quality,
                    quality,
                    video_id,
                    port,
                    None,
                    po_token.as_deref(),
                )
                .await;
            let (info, size, _init_end) = match picked {
                Ok(Some(stream)) => stream,
                Ok(None) => {
                    // say why: formats may arrive as signatureCipher or SABR-only, which this client can't open
                    let sd = response.get("streamingData");
                    let fmts = sd.get("adaptiveFormats").array();
                    let with_url = fmts
                        .iter()
                        .filter(|f| f.get("url").string().is_some())
                        .count();
                    let ciphered = fmts
                        .iter()
                        .filter(|f| {
                            f.get("signatureCipher").string().is_some()
                                || f.get("cipher").string().is_some()
                        })
                        .count();
                    let sabr = sd.get("serverAbrStreamingUrl").string().is_some();
                    self.append_playability_detail(&format!(
                        "{} ok but formats={} url={with_url} cipher={ciphered} sabr={sabr}",
                        client.name,
                        fmts.len()
                    ));
                    match self.hls_stream(&response, client, prefer_high_quality, now_unix).await {
                        Ok(Some(info)) => {
                            self.accept_stream(video_id, client, is_auth_client, &response, &info, now_unix)
                                .await;
                            return Ok(info);
                        }
                        Ok(None) => tally.failed(client, "no playable stream found"),
                        Err(detail) => tally.only_partial(client, &detail),
                    }
                    continue;
                }
                Err(detail) => {
                    self.append_playability_detail(&detail);
                    tally.failed(client, &detail);
                    continue;
                }
            };
            if client.needs_whole_song_probe {
                if let Err(mut detail) = self.serves_whole_song(&info, size).await {
                    match self.hls_stream(&response, client, prefer_high_quality, now_unix).await {
                        Ok(Some(info)) => {
                            self.accept_stream(video_id, client, is_auth_client, &response, &info, now_unix)
                                .await;
                            return Ok(info);
                        }
                        Ok(None) => {}
                        Err(refused) => detail = format!("{detail}, {refused}"),
                    }
                    tally.only_partial(
                        client,
                        &format!("only serves the start of the song ({detail})"),
                    );
                    continue;
                }
            }
            // Align local socket IP family with the accepted URL's ip= after probing succeeds
            self.align_ip_family_for_url(&info.url);
            self.accept_stream(video_id, client, is_auth_client, &response, &info, now_unix)
                .await;
            return Ok(info);
        }

        Err(tally.into_error("Couldn't play this song."))
    }

    // caches a working fallback stream under the original video id to skip repeated lookups this session
    pub async fn cache_stream_alias(&self, video_id: &str, info: StreamInfo) {
        let now_unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        let mut cache = self.stream_cache.write().await;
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
        cache.insert(video_id.to_string(), info);
    }

    pub async fn cached_stream(&self, video_id: &str) -> Option<StreamInfo> {
        self.stream_cache.read().await.get(video_id).cloned()
    }

    pub async fn invalidate_stream(&self, video_id: &str) {
        self.stream_cache.write().await.remove(video_id);
    }

    pub async fn stream_cache_len(&self) -> usize {
        self.stream_cache.read().await.len()
    }

    pub async fn clear_stream_cache(&self) -> usize {
        let mut guard = self.stream_cache.write().await;
        let n = guard.len();
        guard.clear();
        n
    }

    // one client's player answer; never immediately retry or re-mint visitor_id on bot checks
    pub(super) async fn player_with_retry(
        &self,
        client: &YouTubeClient,
        video_id: &str,
    ) -> Result<(Json, Option<String>), String> {
        let auth = self.auth.read().map(|a| a.clone()).unwrap_or_default();
        let used_auth = Self::should_attach_auth(client, "player", &auth);
        let answer = self.player(client, video_id).await;
        if let Err(ref reason) = answer {
            let lower = reason.to_lowercase();
            if lower.contains("login_required") && !Self::is_bot_check_error(reason) {
                if used_auth {
                    // Single-video LOGIN_REQUIRED (age-gate or bot check) can happen with valid cookies;
                    // retry guest without marking the entire YouTube Music session expired.
                    let visitor = self.try_visitor_for(client).await?;
                    let body = json!({
                        "videoId": video_id,
                        "contentCheckOk": true,
                        "racyCheckOk": true,
                    });
                    let fallback = self
                        .post_inner_with_auth(&self.play_http(), "player", client, body, &[], AskAs { visitor: visitor.as_deref(), auth: None })
                        .await?;
                    let playability = fallback.get("playabilityStatus");
                    let status = playability
                        .get("status")
                        .string()
                        .unwrap_or_else(|| "UNKNOWN".to_string());
                    if status != "OK" {
                        return Err(playability.get("reason").string().unwrap_or(status));
                    }
                    return Ok((fallback, None));
                }
                self.reset_visitor_for(client).await;
                return self.player(client, video_id).await;
            }
        }
        answer
    }

    // one client's player answer, or youtube's reason when it won't play the song for that client
    pub(super) async fn player(
        &self,
        client: &YouTubeClient,
        video_id: &str,
    ) -> Result<(Json, Option<String>), String> {
        let mut body = json!({
            "videoId": video_id,
            "contentCheckOk": true,
            "racyCheckOk": true,
        });
        let mut used_po_token: Option<String> = None;
        if client.send_origin_headers {
            let auth = self.auth.read().map(|a| a.clone()).unwrap_or_default();
            let used_auth = Self::should_attach_auth(client, "player", &auth);
            let has_external = self
                .network
                .read()
                .map(|n| n.effective_potoken_url().is_some())
                .unwrap_or(false);
            let content_binding = if used_auth {
                match auth
                    .data_sync_id
                    .as_deref()
                    .and_then(normalize_data_sync_id)
                    .or_else(|| auth.visitor_data.clone().filter(|s| !s.is_empty()))
                {
                    Some(b) => Some(b),
                    None => self.visitor_for(client).await,
                }
            } else if !has_external && self.has_builtin_potoken() {
                self.visitor_for(client).await
            } else {
                None
            };
            if let Some((po_token, vd)) = self.fetch_potoken(content_binding.as_deref()).await {
                body["serviceIntegrityDimensions"] = json!({ "poToken": po_token });
                used_po_token = Some(po_token);
                if !used_auth {
                    if let Some(visitor) = vd {
                        *self.visitor_data.write().await = Some(visitor);
                    }
                }
            }
        }

        if client.name == YouTubeClient::WEB_REMIX.name {
            // the web player always names the signature timestamp of the script it runs, and a player answer without it is refused
            if let Some(sts) = self.web_player_config().await.signature_timestamp {
                body["playbackContext"] =
                    json!({ "contentPlaybackContext": { "signatureTimestamp": sts } });
            }
        }
        let response = self
            .post_with(&self.play_http(), "player", client, body, &[])
            .await?;
        let playability = response.get("playabilityStatus");
        let status = playability
            .get("status")
            .string()
            .unwrap_or_else(|| "UNKNOWN".to_string());
        if status != "OK" {
            let reason = playability.get("reason").string();
            let subreason = playability
                .get("errorScreen")
                .get("playerErrorMessageRenderer")
                .get("subreason")
                .get("simpleText")
                .string();
            let auth_sent = self
                .auth
                .read()
                .map(|a| Self::should_attach_auth(client, "player", &a))
                .unwrap_or(false);
            if let Ok(mut guard) = self.last_playability.lock() {
                let family = self.ip_family.lock().ok().and_then(|g| g.last_player_family);
                let line = format!(
                    "{} over={family:?} status={status} reason={reason:?} subreason={subreason:?} auth={auth_sent}",
                    client.name
                );
                // every client tried for one song, kept short so refusals from songs that played anyway never pile up
                match guard.as_mut().filter(|prev| prev.len() < 600) {
                    Some(prev) => {
                        prev.push_str(" | ");
                        prev.push_str(&line);
                    }
                    None => *guard = Some(line),
                }
            }
            return Err(reason.unwrap_or(status));
        }
        Ok((response, used_po_token))
    }

    pub(super) fn align_ip_family_for_url(&self, url: &str) -> (IpFamily, Option<IpFamily>) {
        let active = self.active_ip_family();
        let bound = Self::url_bound_ip_family(url);
        let pinned = self
            .ip_family
            .lock()
            .map(|g| g.pinned)
            .unwrap_or(IpFamily::Auto);
        if pinned == IpFamily::Auto
            && active == IpFamily::Auto
            && self.current_proxy_config().is_none()
        {
            if let Some(b) = bound {
                self.rebuild_playback_clients(b);
                if let Ok(mut guard) = self.ip_family.lock() {
                    guard.last_player_family = Some(b);
                }
            }
        }
        (active, bound)
    }

    // ipad links answer 403 past their first megabyte, and webkit then plays silence until the song's full length
    pub(super) async fn serves_whole_song(&self, info: &StreamInfo, size: Option<u64>) -> Result<(), String> {
        self.probe_whole_url(&info.url, &info.headers, size).await
    }

    // aligns the CDN probe client with the URL-bound IP family and verifies bytes past the first megabyte
    pub(super) async fn probe_whole_url(
        &self,
        url: &str,
        headers: &HashMap<String, String>,
        size: Option<u64>,
    ) -> Result<(), String> {
        // without a size, ask well past that first megabyte, where a song shorter than that answers 416
        let (byte, size_known) = match size {
            Some(s) if s > 1 => (s - 1, true),
            _ => (2 * 1024 * 1024, false),
        };
        self.probe_byte_range(url, headers, byte, !size_known).await
    }

    pub(super) async fn probe_byte_range(
        &self,
        url: &str,
        headers: &HashMap<String, String>,
        byte: u64,
        accept_416: bool,
    ) -> Result<(), String> {
        let (active, bound) = self.align_ip_family_for_url(url);
        let mut req = self
            .stream_http_for_url(url)
            .get(url)
            .header("Range", format!("bytes={}-{}", byte, byte))
            .timeout(Duration::from_secs(8));
        for (k, v) in headers {
            req = req.header(k, v);
        }
        match self.exchange(req, bound.unwrap_or(active)).await {
            Ok(answer) => {
                let status = answer.status;
                if (200..300).contains(&status) || (accept_416 && status == 416) {
                    Ok(())
                } else {
                    Err(format!("HTTP {status} bound={bound:?} active={active:?}"))
                }
            }
            Err(e) => Err(format!("net={e} bound={bound:?} active={active:?}")),
        }
    }

    #[cfg(feature = "desktop")]
    // lazily fetch and cache the patched fMP4 init segment only when the local HTTP proxy serves a stream
    pub async fn ensure_patched_init(&self, video_id: &str, info: &StreamInfo) -> Option<Vec<u8>> {
        if let Some(ref cached) = info.patched_init {
            return Some(cached.clone());
        }
        let patched = self.fetch_patched_init(info, None).await?;
        if let Some(entry) = self.stream_cache.write().await.get_mut(video_id) {
            entry.patched_init = Some(patched.clone());
        }
        Some(patched)
    }

    #[cfg(feature = "desktop")]
    // fetch the fMP4 init segment (ftyp + moov) and zero its header durations so CoreMedia doesn't double-count them
    pub(super) async fn fetch_patched_init(
        &self,
        info: &StreamInfo,
        init_end: Option<u64>,
    ) -> Option<Vec<u8>> {
        if info.codec != "AAC" {
            return None;
        }
        let end = init_end
            .filter(|&e| (32..=65_535).contains(&e))
            .unwrap_or(4095);
        let mut req = self
            .play_http()
            .get(&info.url)
            .header("Range", format!("bytes=0-{}", end))
            .timeout(Duration::from_secs(8));
        for (k, v) in &info.headers {
            req = req.header(k, v);
        }
        let resp = req.send().await.ok()?;
        let status = resp.status().as_u16();
        if status != 200 && status != 206 {
            return None;
        }
        if status == 206 {
            let cr = resp.headers().get("content-range")?.to_str().ok()?;
            if !cr.trim().starts_with("bytes 0-") {
                return None;
            }
        }
        let mut buf = resp.bytes().await.ok()?.to_vec();
        let moov_end = proxy::patch_fmp4_init(&mut buf)?;
        buf.truncate(moov_end);
        Some(buf)
    }

    pub(super) fn pick_stream_candidate(
        &self,
        response: &Json,
        client: &YouTubeClient,
        prefer_high_quality: bool,
        quality: Option<&str>,
        video_id: &str,
        proxy_port: u16,
        allow_cipher: bool,
        match_req: Option<StreamMatch<'_>>,
    ) -> Option<StreamCandidate> {
        let streaming = response.get("streamingData");
        let lifetime = streaming.get("expiresInSeconds").int().unwrap_or(21_540);
        let now_unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        let expires_at_unix = now_unix + lifetime - 60;
        let loudness = loudness_of(response);

        let mut audio: Vec<&Json> = streaming
            .get("adaptiveFormats")
            .array()
            .iter()
            .filter(|f| {
                let mime = f.get("mimeType").string().unwrap_or_default();
                let has_direct_url = f.get("url").string().is_some();
                let has_cipher = f.get("signatureCipher").string().is_some()
                    || f.get("cipher").string().is_some();
                if !supported_audio_mime(&mime)
                    || (!has_direct_url && !(allow_cipher && has_cipher))
                {
                    return false;
                }
                if let Some(req) = match_req {
                    if let Some(codec) = req.expected_codec {
                        let is_mp4 = mime.starts_with("audio/mp4");
                        let codec_ok = match codec {
                            "AAC" => is_mp4,
                            "Opus" => !is_mp4,
                            _ => false,
                        };
                        if !codec_ok {
                            return false;
                        }
                    }
                    if let Some(known) = req.expected_total {
                        let cl = f
                            .get("contentLength")
                            .int()
                            .and_then(|n| u64::try_from(n).ok());
                        if cl != Some(known) {
                            return false;
                        }
                    }
                }
                true
            })
            .collect();

        // aac in mp4 wins whenever there is one, and webm opus is only the fallback for a client that offers no mp4
        audio.sort_by_key(|f| {
            let is_mp4 = f
                .get("mimeType")
                .string()
                .unwrap_or_default()
                .starts_with("audio/mp4");
            let bitrate = f.get("bitrate").int().unwrap_or(0);
            (if is_mp4 { 1 } else { 0 }, bitrate)
        });

        let tier = quality.unwrap_or(if prefer_high_quality { "high" } else { "low" });
        let format: &Json = match tier {
            _ if matches!(self.player, Player::Phone(_)) => phone::pick_format(&audio, prefer_high_quality),
            "low" => audio
                .iter()
                .copied()
                .filter(|f| {
                    f.get("mimeType")
                        .string()
                        .unwrap_or_default()
                        .starts_with("audio/mp4")
                })
                .min_by_key(|f| f.get("bitrate").int().unwrap_or(i64::MAX))
                .or_else(|| audio.first().copied()),
            "medium" => {
                let mp4s: Vec<&Json> = audio
                    .iter()
                    .copied()
                    .filter(|f| {
                        f.get("mimeType")
                            .string()
                            .unwrap_or_default()
                            .starts_with("audio/mp4")
                    })
                    .collect();
                mp4s.iter()
                    .rev()
                    .copied()
                    .find(|f| f.get("bitrate").int().unwrap_or(0) <= 145_000)
                    .or_else(|| mp4s.first().copied())
                    .or_else(|| audio.first().copied())
            }
            _ => {
                if prefer_high_quality || tier == "high" || tier == "auto" {
                    audio.last().copied()
                } else {
                    audio
                        .iter()
                        .copied()
                        .find(|f| {
                            f.get("mimeType")
                                .string()
                                .unwrap_or_default()
                                .starts_with("audio/mp4")
                        })
                        .or_else(|| audio.first().copied())
                }
            }
        }?;

        let direct_url = format.get("url").string();
        let cipher_param = if allow_cipher && direct_url.is_none() {
            format
                .get("signatureCipher")
                .string()
                .or_else(|| format.get("cipher").string())
        } else {
            None
        };
        if direct_url.is_none() && cipher_param.is_none() {
            return None;
        }
        let mime = format.get("mimeType").string().unwrap_or_default();
        let codec = if mime.starts_with("audio/mp4") {
            "AAC".to_string()
        } else {
            "Opus".to_string()
        };
        let sample_rate = format.get("audioSampleRate").int();
        let format_label = match sample_rate {
            Some(sr) => format!("{} · {:.1} kHz", codec, (sr as f64) / 1000.0),
            None => codec.clone(),
        };
        let proxy_url = format!("http://127.0.0.1:{}/stream/{}", proxy_port, video_id);

        let size = format
            .get("contentLength")
            .int()
            .and_then(|n| u64::try_from(n).ok());
        let info = StreamInfo {
            url: direct_url.clone().unwrap_or_default(),
            proxy_url,
            headers: client.stream_headers(),
            codec,
            sample_rate,
            bitrate: format.get("bitrate").int(),
            loudness_db: format.get("loudnessDb").double().or(loudness),
            expires_at_unix,
            is_hls: false,
            approx_duration: format
                .get("approxDurationMs")
                .double()
                .map(|ms| ms / 1000.0),
            format_label,
            content_length: size,
            mime_type: (!mime.is_empty()).then_some(mime),
            patched_init: None,
            client_name: Some(client.name),
        };
        let init_end = format
            .get("initRange")
            .get("end")
            .int()
            .and_then(|n| u64::try_from(n).ok());
        Some(StreamCandidate {
            info,
            size,
            init_end,
            direct_url,
            cipher_param,
        })
    }

    #[cfg(test)]
    pub(super) fn pick_stream_matching(
        &self,
        response: &Json,
        client: &YouTubeClient,
        prefer_high_quality: bool,
        quality: Option<&str>,
        video_id: &str,
        proxy_port: u16,
        match_req: Option<StreamMatch<'_>>,
    ) -> Option<(StreamInfo, Option<u64>, Option<u64>)> {
        let candidate = self.pick_stream_candidate(
            response,
            client,
            prefer_high_quality,
            quality,
            video_id,
            proxy_port,
            false,
            match_req,
        )?;
        let url = candidate.direct_url?;
        let mut info = candidate.info;
        info.url = url;
        Some((info, candidate.size, candidate.init_end))
    }

    // description text off youtube's player metadata for the song about sheet
    pub async fn media_description(&self, video_id: &str) -> Option<String> {
        let response = self
            .post(
                "player",
                &YouTubeClient::WEB_REMIX,
                json!({ "videoId": video_id, "contentCheckOk": true, "racyCheckOk": true }),
                &[],
            )
            .await
            .ok()?;
        let desc = response
            .get("videoDetails")
            .get("shortDescription")
            .string()?;
        let trimmed = desc.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_string())
    }
}
