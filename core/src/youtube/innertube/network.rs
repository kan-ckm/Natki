// the http clients, the proxy and which ip family they go out over

use super::*;

impl InnerTube {
    pub fn is_rate_limit_or_block_error(err: &str) -> bool {
        if err.contains("(403)") || err.contains("(429)") {
            return true;
        }
        let lower = err.to_ascii_lowercase();
        lower.contains("too many requests") || Self::is_bot_check_error(err)
    }

    pub(super) fn build_image_http_client(
        family: IpFamily,
        proxy: Option<&ProxyConfig>,
    ) -> reqwest::Result<Client> {
        let mut builder = Client::builder()
            .connect_timeout(Duration::from_secs(6))
            .timeout(Duration::from_secs(10))
            .pool_max_idle_per_host(12);
        let parsed_proxy = proxy.and_then(|p| p.to_reqwest_proxy().ok().flatten());
        if let Some(p) = parsed_proxy {
            builder = builder.proxy(p);
        } else {
            match family {
                IpFamily::Auto => {}
                IpFamily::V4 => builder = builder.local_address(IpAddr::V4(Ipv4Addr::UNSPECIFIED)),
                IpFamily::V6 => builder = builder.local_address(IpAddr::V6(Ipv6Addr::UNSPECIFIED)),
            }
        }
        builder.build()
    }

    pub(super) fn build_http_client(
        family: IpFamily,
        proxy: Option<&ProxyConfig>,
        read_timeout_only: bool,
        pool_idle: usize,
    ) -> reqwest::Result<Client> {
        let mut builder = Client::builder()
            .connect_timeout(Duration::from_secs(7))
            .pool_max_idle_per_host(pool_idle);
        if read_timeout_only {
            builder = builder.read_timeout(Duration::from_secs(30));
        } else {
            builder = builder.timeout(Duration::from_secs(30));
        }
        let parsed_proxy = proxy.and_then(|p| p.to_reqwest_proxy().ok().flatten());
        if let Some(p) = parsed_proxy {
            builder = builder.proxy(p);
        } else {
            // Only pin local address when connecting directly so loopback proxies still work cleanly
            match family {
                IpFamily::Auto => {}
                IpFamily::V4 => builder = builder.local_address(IpAddr::V4(Ipv4Addr::UNSPECIFIED)),
                IpFamily::V6 => builder = builder.local_address(IpAddr::V6(Ipv6Addr::UNSPECIFIED)),
            }
        }
        builder.build()
    }

    pub(super) fn current_proxy_config(&self) -> Option<ProxyConfig> {
        self.network
            .read()
            .ok()
            .and_then(|n| n.effective_proxy().cloned())
    }

    pub(super) fn active_ip_family(&self) -> IpFamily {
        self.ip_family
            .lock()
            .map(|g| {
                if g.pinned != IpFamily::Auto {
                    g.pinned
                } else {
                    g.active
                }
            })
            .unwrap_or(IpFamily::Auto)
    }

    // automatic, and moved to ipv4 because ipv6 didn't work out
    pub(super) fn chose_ipv4_by_itself(&self) -> bool {
        self.ip_family.lock().is_ok_and(|g| g.pinned == IpFamily::Auto && g.active == IpFamily::V4)
    }

    // begins where the last run ended up, a family or proxy someone chose comes first
    pub(super) fn start_over_ipv4(&self) {
        if self.current_proxy_config().is_some() {
            return;
        }
        match self.ip_family.lock() {
            Ok(mut guard) if guard.pinned == IpFamily::Auto => guard.active = IpFamily::V4,
            _ => return,
        }
        self.rebuild_all_yt_clients(IpFamily::V4, None);
    }

    pub(super) fn rebuild_all_yt_clients(&self, family: IpFamily, proxy: Option<&ProxyConfig>) {
        if let Ok(fresh_yt) = Self::build_http_client(family, proxy, false, 4) {
            if let Ok(mut client) = self.yt_http.write() {
                *client = fresh_yt;
            }
        }
        if let Ok(fresh_img) = Self::build_image_http_client(family, proxy) {
            if let Ok(mut client) = self.image_http.write() {
                *client = fresh_img;
            }
        }
        if let Ok(fresh_img_v4) = Self::build_image_http_client(IpFamily::V4, proxy) {
            if let Ok(mut client) = self.image_http_v4.write() {
                *client = fresh_img_v4;
            }
        }
        if let Ok(fresh) = Self::build_http_client(family, proxy, false, 2) {
            if let Ok(mut client) = self.playback.write() {
                *client = fresh;
            }
        }
        if let Ok(fresh_stream) = Self::build_http_client(family, proxy, true, 2) {
            if let Ok(mut client) = self.stream_http.write() {
                *client = fresh_stream;
            }
        }
        if let Ok(fresh_v4) = Self::build_http_client(IpFamily::V4, proxy, true, 2) {
            if let Ok(mut client) = self.stream_http_v4.write() {
                *client = fresh_v4;
            }
        }
        if let Ok(fresh_v6) = Self::build_http_client(IpFamily::V6, proxy, true, 2) {
            if let Ok(mut client) = self.stream_http_v6.write() {
                *client = fresh_v6;
            }
        }
    }

    pub(super) fn rebuild_playback_clients(&self, family: IpFamily) {
        let proxy = self.current_proxy_config();
        if let Ok(fresh) = Self::build_http_client(family, proxy.as_ref(), false, 2) {
            if let Ok(mut client) = self.playback.write() {
                *client = fresh;
            }
        }
        if let Ok(fresh_stream) = Self::build_http_client(family, proxy.as_ref(), true, 2) {
            if let Ok(mut client) = self.stream_http.write() {
                *client = fresh_stream;
            }
        }
        if let Ok(fresh_v4) = Self::build_http_client(IpFamily::V4, proxy.as_ref(), true, 2) {
            if let Ok(mut client) = self.stream_http_v4.write() {
                *client = fresh_v4;
            }
        }
        if let Ok(fresh_v6) = Self::build_http_client(IpFamily::V6, proxy.as_ref(), true, 2) {
            if let Ok(mut client) = self.stream_http_v6.write() {
                *client = fresh_v6;
            }
        }
    }

    pub(super) fn next_alternate_family(&self) -> Option<IpFamily> {
        let now = std::time::Instant::now();
        let guard = self.ip_family.lock().ok()?;
        if guard.pinned != IpFamily::Auto || self.current_proxy_config().is_some() {
            return None;
        }
        if guard.flip_cooldown_until.is_some_and(|until| until > now) {
            return None;
        }
        let current = guard.last_player_family.or(match guard.active {
            IpFamily::V4 => Some(IpFamily::V4),
            IpFamily::V6 => Some(IpFamily::V6),
            IpFamily::Auto => None,
        })?;
        Some(match current {
            IpFamily::V6 => IpFamily::V4,
            IpFamily::V4 => IpFamily::V6,
            IpFamily::Auto => return None,
        })
    }

    pub(super) fn next_alternate_family_for_network(&self) -> Option<IpFamily> {
        let now = std::time::Instant::now();
        let guard = self.ip_family.lock().ok()?;
        if guard.pinned != IpFamily::Auto || self.current_proxy_config().is_some() {
            return None;
        }
        if guard
            .network_flip_cooldown_until
            .is_some_and(|until| until > now) {
            return None;
        }
        Some(match guard.active {
            IpFamily::Auto => IpFamily::V4,
            IpFamily::V4 => IpFamily::V6,
            IpFamily::V6 => IpFamily::V4,
        })
    }

    pub(super) fn is_transport_network_error(reason: &str) -> bool {
        reason.starts_with("Network error:")
    }

    pub(super) fn is_network_timeout(reason: &str) -> bool {
        reason.starts_with("Network error: timed out")
    }

    // moves every connection to the other ip family, along with the stream links, which only work from the ip they were made for
    pub(super) async fn connect_over(&self, family: IpFamily) {
        if let Ok(mut guard) = self.ip_family.lock() {
            guard.active = family;
            guard.last_player_family = None;
        }
        let proxy = self.current_proxy_config();
        self.rebuild_all_yt_clients(family, proxy.as_ref());
        self.stream_cache.write().await.clear();
    }

    // the same with a new visitor too, for when youtube has turned this one away
    pub(super) async fn switch_ip_family(&self, family: IpFamily) {
        self.connect_over(family).await;
        self.forget_visitors().await;
        self.persist_visitor_state().await;
    }

    pub(super) async fn forget_visitors(&self) {
        self.reset_visitor_data().await;
        self.own_visitor_ids.write().await.clear();
    }

    // whether songs have played over the family in use, so a refusal there is more likely the visitor's bad luck
    pub(super) fn plays_over_current_family(&self) -> bool {
        self.ip_family.lock().is_ok_and(|g| {
            let current = if g.active == IpFamily::Auto { g.last_player_family } else { Some(g.active) };
            current.is_some() && g.played_over == current
        })
    }

    pub(super) fn cool_down_ip_flips(&self) {
        if let Ok(mut guard) = self.ip_family.lock() {
            guard.flip_cooldown_until =
                Some(std::time::Instant::now() + Duration::from_secs(IP_FLIP_COOLDOWN_SECS));
        }
    }

    // sends a request over our own client, or hands it to the phone app
    pub(super) async fn exchange(&self, request: reqwest::RequestBuilder, family: IpFamily) -> Result<ApiAnswer, String> {
        let failed = |e: reqwest::Error| describe_reqwest_error(&e);
        if let Player::Phone(send) = &self.player {
            let request = request.build().map_err(failed)?;
            let headers = request
                .headers()
                .iter()
                .filter_map(|(k, v)| Some((k.as_str().to_string(), v.to_str().ok()?.to_string())))
                .collect();
            return send(ApiRequest {
                method: request.method().to_string(),
                url: request.url().to_string(),
                headers,
                body: request.body().and_then(|b| b.as_bytes()).unwrap_or_default().to_vec(),
                family,
                timeout: request.timeout().copied().unwrap_or(Duration::from_secs(30)),
            })
            .await;
        }
        let response = request.send().await.map_err(failed)?;
        Ok(ApiAnswer {
            status: response.status().as_u16(),
            retry_after: response.headers().get(reqwest::header::RETRY_AFTER).and_then(|v| v.to_str().ok()).map(str::to_string),
            family: response.remote_addr().map(|a| if a.is_ipv6() { IpFamily::V6 } else { IpFamily::V4 }),
            body: response.bytes().await.map_err(failed)?.to_vec(),
        })
    }

    pub fn yt_http(&self) -> Client {
        match self.yt_http.read() {
            Ok(client) => client.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    pub fn image_http(&self) -> Client {
        match self.image_http.read() {
            Ok(client) => client.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    // IPv4 fallback client for cover images on Auto dual-stack networks where IPv6 stalls or drops
    pub fn image_http_v4(&self) -> Option<Client> {
        if self.active_ip_family() != IpFamily::Auto || self.current_proxy_config().is_some() {
            return None;
        }
        Some(match self.image_http_v4.read() {
            Ok(client) => client.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        })
    }

    // what playback asks youtube through right now, a clone is only a handle to the shared connections
    pub fn play_http(&self) -> Client {
        match self.playback.read() {
            Ok(client) => client.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    pub fn stream_http(&self) -> Client {
        match self.stream_http.read() {
            Ok(client) => client.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    // pins chunk downloads to the IP family signed into the CDN URL so concurrent prefetches cannot break an in-flight stream
    pub fn stream_http_for_url(&self, url: &str) -> Client {
        if self.current_proxy_config().is_none() {
            match Self::url_bound_ip_family(url) {
                Some(IpFamily::V4) => {
                    return match self.stream_http_v4.read() {
                        Ok(client) => client.clone(),
                        Err(poisoned) => poisoned.into_inner().clone(),
                    };
                }
                Some(IpFamily::V6) => {
                    return match self.stream_http_v6.read() {
                        Ok(client) => client.clone(),
                        Err(poisoned) => poisoned.into_inner().clone(),
                    };
                }
                Some(IpFamily::Auto) | None => {}
            }
        }
        self.stream_http()
    }

    pub async fn apply_network_config(&self, cfg: YouTubeNetworkConfig) -> Result<(), String> {
        if let Some(p) = cfg.effective_proxy() {
            let _ = p.to_reqwest_proxy()?;
        }
        if let Some(url) = cfg.effective_potoken_url() {
            let _ = parse_potoken_endpoint(url)?;
        }
        let (changed, proxy_changed, pot_changed) = {
            let mut guard = self.network.write().unwrap_or_else(|e| e.into_inner());
            if *guard == cfg {
                (false, false, false)
            } else {
                let p_changed = guard.effective_proxy() != cfg.effective_proxy();
                let pot_chg = guard.effective_potoken_url() != cfg.effective_potoken_url();
                *guard = cfg.clone();
                (true, p_changed, pot_chg)
            }
        };
        if !changed {
            return Ok(());
        }
        if pot_changed {
            *self.potoken_cache.write().await = None;
        }
        if let Ok(mut guard) = self.builtin_potoken_fail_until.lock() {
            *guard = None;
        }
        if let Ok(mut ip) = self.ip_family.lock() {
            ip.pinned = cfg.ip_family;
            ip.active = cfg.ip_family;
            ip.last_player_family = None;
            ip.played_over = None;
            ip.flip_cooldown_until = None;
            ip.network_flip_cooldown_until = None;
        }
        self.clear_bot_cooldown();
        if let Ok(mut guard) = self.partial_stream_cooldowns.lock() {
            guard.clear();
        }
        self.rebuild_all_yt_clients(cfg.ip_family, cfg.effective_proxy());
        self.stream_cache.write().await.clear();
        self.video_cache.write().await.clear();
        // Rotate guest visitor ids when changing exit proxy so sessions are never mixed across IPs
        let has_cookie = self.auth.read().map(|a| a.has_cookie()).unwrap_or(false);
        if proxy_changed && !has_cookie {
            self.reset_visitor_data().await;
            self.own_visitor_ids.write().await.clear();
            self.persist_visitor_state().await;
        }
        Ok(())
    }

    pub async fn test_proxy(cfg: &ProxyConfig) -> Result<u64, String> {
        let proxy = cfg
            .to_reqwest_proxy()?
            .ok_or_else(|| "Enter a proxy host:port first.".to_string())?;
        let client = Client::builder()
            .proxy(proxy)
            .connect_timeout(Duration::from_secs(8))
            .timeout(Duration::from_secs(10))
            .build()
            .map_err(|e| format!("Invalid proxy configuration: {e}"))?;
        let started = std::time::Instant::now();
        let resp = client
            .get("https://connectivitycheck.gstatic.com/generate_204")
            .send()
            .await
            .map_err(|e| format!("Proxy unreachable: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("Proxy returned HTTP {}.", resp.status().as_u16()));
        }
        Ok(started.elapsed().as_millis() as u64)
    }

    pub async fn set_proxy_port(&self, port: u16) {
        *self.proxy_port.write().await = port;
    }

    pub async fn get_proxy_port(&self) -> u16 {
        *self.proxy_port.read().await
    }
}
