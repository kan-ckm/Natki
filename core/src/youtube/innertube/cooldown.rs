// how long to leave youtube alone after it refuses

use super::*;

impl InnerTube {
    pub fn is_bot_check_error(err: &str) -> bool {
        let lower = err.to_ascii_lowercase();
        lower.contains("not a bot") || lower.contains("checking this isn't a bot")
    }

    pub fn url_bound_ip_family(stream_url: &str) -> Option<IpFamily> {
        let parsed = url::Url::parse(stream_url).ok()?;
        // hls links carry the same fields in their path, /ip/1.2.3.4/
        let in_path = || {
            let mut parts = parsed.path_segments()?;
            parts.find(|p| *p == "ip")?;
            Some(parts.next()?.replace("%3A", ":").replace("%3a", ":"))
        };
        let ip_str = parsed
            .query_pairs()
            .find_map(|(k, v)| (k == "ip").then(|| v.into_owned()))
            .or_else(in_path)?;
        match ip_str.parse::<IpAddr>().ok()? {
            IpAddr::V4(_) => Some(IpFamily::V4),
            IpAddr::V6(_) => Some(IpFamily::V6),
        }
    }

    pub fn bot_cooldown_remaining(&self) -> Option<Duration> {
        let guard = self.bot_cooldown.lock().ok()?;
        let until = guard.until?;
        until
            .checked_duration_since(std::time::Instant::now())
            .filter(|d| !d.is_zero())
    }

    pub fn take_last_retry_after(&self) -> Option<u64> {
        self.last_retry_after.lock().ok().and_then(|mut g| g.take())
    }

    pub fn record_bot_check(&self) -> Duration {
        let retry_after = self.take_last_retry_after();
        let mut guard = self.bot_cooldown.lock().unwrap_or_else(|e| e.into_inner());
        let fallback = BOT_COOLDOWN_SECS[guard.strikes.min(BOT_COOLDOWN_SECS.len() - 1)];
        let wait = Duration::from_secs(retry_after.unwrap_or(fallback));
        guard.strikes = guard.strikes.saturating_add(1);
        guard.until = Some(std::time::Instant::now() + wait);
        wait
    }

    pub(super) fn record_bot_check_error(&self, err: String) -> String {
        let wait = self.record_bot_check().as_secs().max(1);
        if err.to_ascii_lowercase().contains("wait ") {
            err
        } else {
            format!("{err} (Wait {wait}s.)")
        }
    }

    pub(super) fn auth_bot_cooldown_remaining(&self) -> Option<Duration> {
        let guard = self.auth_bot_cooldown.lock().ok()?;
        let until = guard.until?;
        until
            .checked_duration_since(std::time::Instant::now())
            .filter(|d| !d.is_zero())
    }

    pub(super) fn record_auth_bot_check(&self) -> Duration {
        let retry_after = self.take_last_retry_after();
        let mut guard = self
            .auth_bot_cooldown
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let fallback = BOT_COOLDOWN_SECS[guard.strikes.min(BOT_COOLDOWN_SECS.len() - 1)];
        let wait = Duration::from_secs(retry_after.unwrap_or(fallback));
        guard.strikes = guard.strikes.saturating_add(1);
        guard.until = Some(std::time::Instant::now() + wait);
        wait
    }

    pub(super) fn clear_auth_bot_cooldown(&self) {
        if let Ok(mut guard) = self.auth_bot_cooldown.lock() {
            guard.until = None;
            guard.strikes = 0;
        }
    }

    pub fn clear_bot_cooldown(&self) {
        if let Ok(mut guard) = self.bot_cooldown.lock() {
            guard.until = None;
            guard.strikes = 0;
        }
        self.clear_auth_bot_cooldown();
        self.both_ip_families_blocked.store(false, Ordering::Release);
    }

    pub fn both_ip_families_blocked(&self) -> bool {
        self.both_ip_families_blocked.load(Ordering::Acquire)
    }

    pub fn current_ip_family_label(&self) -> &'static str {
        match self.active_ip_family() {
            IpFamily::Auto => "Auto",
            IpFamily::V4 => "V4",
            IpFamily::V6 => "V6",
        }
    }

    pub fn take_last_web_config_diag(&self) -> Option<String> {
        self.last_web_config_diag
            .lock()
            .ok()
            .and_then(|mut g| g.take())
    }

    pub(super) fn set_web_config_diag(&self, line: String) {
        if let Ok(mut guard) = self.last_web_config_diag.lock() {
            *guard = Some(line);
        }
    }

    pub(super) fn has_auth_playback(&self) -> bool {
        self.auth
            .read()
            .map(|a| a.use_for_playback && a.has_cookie())
            .unwrap_or(false)
    }

    pub(super) fn stream_short_circuit_cooldown(&self) -> Option<Duration> {
        if self.has_auth_playback() {
            self.auth_bot_cooldown_remaining()
        } else {
            self.bot_cooldown_remaining()
        }
    }

    pub(super) fn finalize_try_error(&self, video_id: &str, err: ClientTryError) -> String {
        if err.should_record_auth_bot_cooldown() {
            let wait = self.record_auth_bot_check().as_secs().max(1);
            if err.should_record_anon_bot_cooldown() {
                let _ = self.record_bot_check();
            }
            if err.message.to_ascii_lowercase().contains("wait ") {
                err.message
            } else {
                format!("{} (Wait {wait}s.)", err.message)
            }
        } else if err.should_record_anon_bot_cooldown() {
            self.record_bot_check_error(err.message)
        } else if err.partial_hits > 0 {
            self.record_partial_stream(video_id);
            err.user_facing_error()
        } else {
            err.user_facing_error()
        }
    }

    pub fn partial_stream_cooldown_remaining(&self, video_id: &str) -> Option<Duration> {
        let now = std::time::Instant::now();
        let mut guard = self.partial_stream_cooldowns.lock().ok()?;
        guard.retain(|_, until| *until > now);
        guard
            .get(video_id)
            .and_then(|until| until.checked_duration_since(now))
            .filter(|d| !d.is_zero())
    }

    pub fn record_partial_stream(&self, video_id: &str) -> Duration {
        let now = std::time::Instant::now();
        let wait = Duration::from_secs(PARTIAL_STREAM_COOLDOWN_SECS);
        let mut guard = self
            .partial_stream_cooldowns
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        guard.retain(|_, until| *until > now);
        while guard.len() >= 128 {
            let Some(oldest) = guard
                .iter()
                .min_by_key(|(_, until)| *until)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            guard.remove(&oldest);
        }
        guard.insert(video_id.to_string(), now + wait);
        wait
    }

    pub fn clear_partial_stream_cooldown(&self, video_id: &str) {
        if let Ok(mut guard) = self.partial_stream_cooldowns.lock() {
            guard.remove(video_id);
        }
    }
}
