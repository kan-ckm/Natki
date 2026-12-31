// who youtube takes the app for, visitor ids, sign-in and po tokens

use super::*;

impl InnerTube {
    pub async fn attach_session_store(&self, data_dir: &Path) {
        let path = data_dir.join(SESSION_STORE_FILE);
        let now_unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        if let Some(saved) = load_persisted_session(&path, now_unix) {
            if saved.over_ipv4 {
                self.start_over_ipv4();
            }
            if let Some(vd) = saved.visitor_data {
                *self.visitor_data.write().await = Some(vd);
            }
            let mut own = self.own_visitor_ids.write().await;
            for (k, v) in saved.own_visitor_ids {
                if let Some(static_name) = match k.as_str() {
                    "VISIONOS" => Some(YouTubeClient::VISION_OS.name),
                    "ANDROID_VR" => Some(YouTubeClient::ANDROID_VR.name),
                    "IOS" => Some(YouTubeClient::IPAD_OS.name),
                    "WEB_REMIX" => Some(YouTubeClient::WEB_REMIX.name),
                    "WEB" => Some(YouTubeClient::WEB.name),
                    _ => None,
                } {
                    own.insert(static_name, v);
                }
            }
        }
        if let Ok(mut guard) = self.session_store_path.write() {
            *guard = Some(path);
        }
    }

    pub(super) async fn persist_visitor_state(&self) {
        let path = self.session_store_path.read().ok().and_then(|g| g.clone());
        let Some(path) = path else { return };
        let visitor_data = self.visitor_data.read().await.clone();
        let own_visitor_ids: HashMap<String, String> = self
            .own_visitor_ids
            .read()
            .await
            .iter()
            .map(|(k, v)| ((*k).to_string(), v.clone()))
            .collect();
        let updated_at_unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        let session = PersistedYouTubeSession {
            visitor_data,
            own_visitor_ids,
            over_ipv4: self.chose_ipv4_by_itself(),
            updated_at_unix,
        };
        let _ = save_persisted_session(&path, &session);
    }

    pub async fn set_session_auth(&self, auth: YouTubeSessionAuth) {
        let changed = {
            let mut guard = self.auth.write().unwrap_or_else(|e| e.into_inner());
            if *guard == auth {
                false
            } else {
                *guard = auth;
                true
            }
        };
        if changed {
            self.auth_expired.store(false, Ordering::Release);
            self.clear_bot_cooldown();
            if let Ok(mut guard) = self.builtin_potoken_fail_until.lock() {
                *guard = None;
            }
            self.stream_cache.write().await.clear();
            self.video_cache.write().await.clear();
            *self.web_config.write().await = None;
        }
    }

    pub fn take_auth_expired(&self) -> bool {
        self.auth_expired.swap(false, Ordering::AcqRel)
    }

    pub fn current_locale(&self) -> YouTubeLocale {
        self.locale
            .read()
            .map(|g| g.clone())
            .unwrap_or_else(|_| YouTubeLocale::default_us())
    }

    // why a song is refused is read out of the player's answer, and in another language a bot check looks like any refusal
    pub(super) fn locale_for(&self, endpoint: &str) -> YouTubeLocale {
        let mut locale = self.current_locale();
        if endpoint == "player" {
            locale.hl = "en".to_string();
        }
        locale
    }

    pub fn set_locale(&self, locale: YouTubeLocale) {
        if let Ok(mut guard) = self.locale.write() {
            *guard = locale;
        }
    }

    pub fn set_builtin_potoken_provider(&self, provider: BuiltinPoTokenFn) {
        if let Ok(mut guard) = self.builtin_potoken.write() {
            *guard = Some(provider);
        }
    }

    pub fn has_builtin_potoken(&self) -> bool {
        self.builtin_potoken
            .read()
            .map(|g| g.is_some())
            .unwrap_or(false)
    }

    pub(super) fn effective_potoken_ip_family(&self) -> IpFamily {
        let active = self.active_ip_family();
        if active != IpFamily::Auto {
            return active;
        }
        self.ip_family
            .lock()
            .ok()
            .and_then(|g| g.last_player_family)
            .unwrap_or(IpFamily::Auto)
    }

    pub async fn test_builtin_potoken(&self) -> Result<u64, String> {
        let provider = self
            .builtin_potoken
            .read()
            .ok()
            .and_then(|g| g.clone())
            .ok_or_else(|| "Built-in PoToken is not available on this platform.".to_string())?;
        let auth = self.auth.read().map(|a| a.clone()).unwrap_or_default();
        let binding = if auth.use_for_playback && auth.has_cookie() {
            auth.data_sync_id
                .as_deref()
                .and_then(normalize_data_sync_id)
                .or_else(|| auth.visitor_data.clone().filter(|s| !s.is_empty()))
        } else {
            None
        };
        let effective_binding = match binding {
            Some(b) => b,
            None => self
                .ensure_visitor_data()
                .await
                .unwrap_or_else(|| "natki-test-binding".to_string()),
        };
        let spec = PoTokenMintSpec {
            content_binding: effective_binding.clone(),
            ip_family: self.effective_potoken_ip_family(),
            proxy: self.current_proxy_config(),
        };
        let started = std::time::Instant::now();
        let minted = provider(spec).await?;
        let po_token = minted.po_token.trim().to_string();
        if po_token.is_empty() {
            return Err("Built-in PoToken returned an empty token.".to_string());
        }
        let now_unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        if let Ok(mut guard) = self.builtin_potoken_fail_until.lock() {
            *guard = None;
        }
        *self.potoken_cache.write().await = Some(CachedPoToken {
            po_token,
            visitor_data: None,
            content_binding: Some(effective_binding),
            expires_at_unix: now_unix + minted.ttl_secs.clamp(300, 3600).saturating_sub(60),
        });
        Ok(started.elapsed().as_millis() as u64)
    }

    pub async fn warm_builtin_potoken(&self) {
        let has_external = self
            .network
            .read()
            .map(|n| n.effective_potoken_url().is_some())
            .unwrap_or(false);
        if has_external || !self.has_builtin_potoken() {
            return;
        }
        let auth = self.auth.read().map(|a| a.clone()).unwrap_or_default();
        if !(auth.use_for_playback && auth.has_cookie()) {
            return;
        }
        let binding = auth
            .data_sync_id
            .as_deref()
            .and_then(normalize_data_sync_id)
            .or_else(|| auth.visitor_data.clone().filter(|s| !s.is_empty()));
        let effective = match binding {
            Some(b) => Some(b),
            None => self.ensure_visitor_data().await,
        };
        let _ = self.fetch_potoken(effective.as_deref()).await;
    }

    pub(super) async fn fetch_potoken(&self, content_binding: Option<&str>) -> Option<(String, Option<String>)> {
        let binding = content_binding.map(str::trim).filter(|s| !s.is_empty());
        let now_unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        if let Some(cached) = self.potoken_cache.read().await.as_ref() {
            if cached.content_binding.as_deref() == binding && now_unix < cached.expires_at_unix {
                return Some((cached.po_token.clone(), cached.visitor_data.clone()));
            }
        }

        // Deduplicate concurrent mints so simultaneous requests share one freshly minted token
        let _mint_guard = self.potoken_mint_lock.lock().await;
        let now_unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        if let Some(cached) = self.potoken_cache.read().await.as_ref() {
            if cached.content_binding.as_deref() == binding && now_unix < cached.expires_at_unix {
                return Some((cached.po_token.clone(), cached.visitor_data.clone()));
            }
        }

        // Path A: External PoToken server URL configured by the user
        let external_endpoint = self.network.read().ok().and_then(|n| {
            n.effective_potoken_url()
                .and_then(|u| parse_potoken_endpoint(u).ok())
        });
        if let Some(endpoint) = external_endpoint {
            // Request a session-scoped token bound to data_sync_id when signed in
            let body = match binding {
                Some(b) => json!({ "content_binding": b }),
                None => json!({}),
            };
            // Talk directly to the local PoToken endpoint rather than routing loopback traffic through an external proxy
            let resp = self
                .http
                .post(&endpoint)
                .timeout(Duration::from_secs(6))
                .json(&body)
                .send()
                .await
                .ok()?;
            if !resp.status().is_success() {
                return None;
            }
            let payload: Value = resp.json().await.ok()?;
            let po_token = payload
                .get("poToken")
                .or_else(|| payload.get("po_token"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())?
                .to_string();
            let visitor_data = payload
                .get("visitorData")
                .or_else(|| payload.get("visitor_data"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            *self.potoken_cache.write().await = Some(CachedPoToken {
                po_token: po_token.clone(),
                visitor_data: visitor_data.clone(),
                content_binding: binding.map(str::to_string),
                expires_at_unix: now_unix + POTOKEN_TTL_SECS,
            });
            return Some((po_token, visitor_data));
        }

        // Path B: Built-in BotGuard WebView PoToken provider
        let provider = self.builtin_potoken.read().ok().and_then(|g| g.clone())?;
        if self
            .builtin_potoken_fail_until
            .lock()
            .ok()
            .and_then(|g| *g)
            .is_some_and(|until| until > std::time::Instant::now())
        {
            return None;
        }
        let effective_binding = match binding {
            Some(b) => b.to_string(),
            None => self.ensure_visitor_data().await?,
        };
        let spec = PoTokenMintSpec {
            content_binding: effective_binding,
            ip_family: self.effective_potoken_ip_family(),
            proxy: self.current_proxy_config(),
        };
        match provider(spec).await {
            Ok(res) if !res.po_token.trim().is_empty() => {
                let po_token = res.po_token.trim().to_string();
                if let Ok(mut guard) = self.builtin_potoken_fail_until.lock() {
                    *guard = None;
                }
                let ttl = res.ttl_secs.clamp(300, 3600).saturating_sub(60);
                *self.potoken_cache.write().await = Some(CachedPoToken {
                    po_token: po_token.clone(),
                    visitor_data: None,
                    content_binding: binding.map(str::to_string),
                    expires_at_unix: now_unix + ttl,
                });
                Some((po_token, None))
            }
            _ => {
                if let Ok(mut guard) = self.builtin_potoken_fail_until.lock() {
                    *guard = Some(
                        std::time::Instant::now()
                            + Duration::from_secs(BUILTIN_POTOKEN_FAIL_COOLDOWN_SECS),
                    );
                }
                None
            }
        }
    }

    pub async fn test_potoken_provider(raw_url: &str) -> Result<u64, String> {
        let endpoint = parse_potoken_endpoint(raw_url)?;
        let client = Client::builder()
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(8))
            .build()
            .map_err(|e| format!("Invalid client configuration: {e}"))?;
        let started = std::time::Instant::now();
        let resp = client
            .post(&endpoint)
            .json(&json!({}))
            .send()
            .await
            .map_err(|e| format!("PoToken server unreachable: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!(
                "PoToken server returned HTTP {}.",
                resp.status().as_u16()
            ));
        }
        let payload: Value = resp
            .json()
            .await
            .map_err(|_| "PoToken response was not valid JSON.".to_string())?;
        let has_token = payload
            .get("poToken")
            .or_else(|| payload.get("po_token"))
            .and_then(Value::as_str)
            .is_some_and(|s| !s.trim().is_empty());
        if !has_token {
            return Err("Response did not include a poToken field.".to_string());
        }
        Ok(started.elapsed().as_millis() as u64)
    }

    // what reopening the app gives playback, new connections, a new visitor id and no remembered song links
    pub async fn recover(&self) {
        let proxy = self.current_proxy_config();
        self.rebuild_all_yt_clients(self.active_ip_family(), proxy.as_ref());
        self.reset_visitor_data().await;
        self.own_visitor_ids.write().await.clear();
        self.stream_cache.write().await.clear();
        self.video_cache.write().await.clear();
        if let Ok(mut pref) = self.preferred_stream_client.lock() {
            *pref = None;
        }
        if let Ok(mut guard) = self.partial_stream_cooldowns.lock() {
            guard.clear();
        }
        self.persist_visitor_state().await;
    }

    pub async fn reset_session(&self) {
        *self.potoken_cache.write().await = None;
        if let Ok(mut guard) = self.builtin_potoken_fail_until.lock() {
            *guard = None;
        }
        self.recover().await;
        self.clear_bot_cooldown();
        if let Some(path) = self.session_store_path.read().ok().and_then(|g| g.clone()) {
            let _ = std::fs::remove_file(path);
        }
    }

    pub async fn ensure_visitor_data(&self) -> Option<String> {
        if let Some(existing) = self.visitor_data.read().await.clone() {
            return Some(existing);
        }
        let fetched = self.fetch_visitor_data().await;
        if let Some(ref val) = fetched {
            *self.visitor_data.write().await = Some(val.clone());
            self.persist_visitor_state().await;
        }
        fetched
    }

    pub async fn reset_visitor_data(&self) {
        *self.visitor_data.write().await = None;
    }

    pub(super) async fn fetch_visitor_data(&self) -> Option<String> {
        let request = self
            .play_http()
            .get("https://music.youtube.com/sw.js_data")
            .header("User-Agent", YouTubeClient::WEB_USER_AGENT)
            .timeout(Duration::from_secs(5));
        let answer = self.exchange(request, self.active_ip_family()).await.ok()?;
        // the first characters only keep browsers from running it as a script
        let json = Json::from_slice(answer.body.get(5..)?).ok()?;
        json.at(0)
            .at(2)
            .array()
            .into_iter()
            .filter_map(|v| v.string())
            .find(|s| s.starts_with("Cgt") || s.starts_with("Cgs"))
    }

    pub(super) async fn try_visitor_for(&self, client: &YouTubeClient) -> Result<Option<String>, String> {
        if !client.own_visitor_id {
            return Ok(self.ensure_visitor_data().await);
        }
        if let Some(existing) = self.own_visitor_ids.read().await.get(client.name).cloned() {
            return Ok(Some(existing));
        }
        let _guard = self.visitor_mint_lock.lock().await;
        if let Some(existing) = self.own_visitor_ids.read().await.get(client.name).cloned() {
            return Ok(Some(existing));
        }
        let body = json!({ "context": client.context(None) });
        let answer = match self
            .post_inner(&self.play_http(), "visitor_id", client, body, &[], None)
            .await
        {
            Ok(a) => a,
            Err(err) => {
                if Self::is_transport_network_error(&err) {
                    return Err(err);
                }
                return Ok(None);
            }
        };
        let Some(visitor) = answer.get("responseContext").get("visitorData").string() else {
            return Ok(None);
        };
        self.own_visitor_ids
            .write()
            .await
            .insert(client.name, visitor.clone());
        self.persist_visitor_state().await;
        Ok(Some(visitor))
    }

    pub(super) async fn visitor_for(&self, client: &YouTubeClient) -> Option<String> {
        self.try_visitor_for(client).await.ok().flatten()
    }

    pub(super) async fn reset_visitor_for(&self, client: &YouTubeClient) {
        if client.own_visitor_id {
            self.own_visitor_ids.write().await.remove(client.name);
        } else {
            self.reset_visitor_data().await;
        }
    }

    pub(super) fn should_attach_auth(
        client: &YouTubeClient,
        endpoint: &str,
        auth: &YouTubeSessionAuth,
    ) -> bool {
        // Never attach browser cookies to native mobile/VR clients
        if !client.send_origin_headers || !auth.has_cookie() {
            return false;
        }
        match endpoint {
            "player" => auth.use_for_playback,
            "visitor_id" => false,
            _ => auth.use_for_browse,
        }
    }
}
