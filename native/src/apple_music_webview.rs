// Short-lived embedded WebView subprocess for 1-click Apple Music sign-in (0 MB permanent RAM).
// Invoked as `natki --apple-music-login <handoff_json_path>`. Exits immediately after capturing
// `media-user-token`, developer token, and storefront so the main app never loads GTK/WebKitGTK.

pub const LOGIN_FLAG: &str = "--apple-music-login";

#[cfg(not(any(target_os = "android", target_os = "ios")))]
mod desktop {
    use crate::webview_login::desktop::{run_webview_login, WebviewLoginSpec};
    use natki_core::integrations::apple_music::AppleSessionCapture;
    use serde_json::Value;
    use std::time::{Duration, Instant};

    const START_URL: &str = "https://music.apple.com/login";

    // hooks only music.apple.com so idmsa.apple.com sign-in and 2FA remain completely untouched
    const HOOK_JS: &str = r#"
(function() {
  if (location.hostname !== 'music.apple.com') return;
  if (window.__natkiAppleHooked) return;
  window.__natkiAppleHooked = true;
  var seen = {};

  function send(payload) {
    try {
      if (window.ipc && window.ipc.postMessage) {
        window.ipc.postMessage(JSON.stringify(payload));
      }
    } catch (e) {}
  }

  function report(kind, value) {
    try {
      value = String(value || '').trim();
      if (!value) return;
      var k = kind + '|' + value;
      if (seen[k]) return;
      seen[k] = 1;
      send({ kind: kind, value: value });
    } catch (e) {}
  }

  function reportHeader(name, value) {
    try {
      name = String(name || '').toLowerCase();
      value = String(value || '').trim();
      if (!value) return;
      if (name === 'media-user-token' || name === 'music-user-token') {
        if (value.length >= 16) report('user_token', value);
      } else if (name === 'authorization') {
        var m = value.match(/^Bearer\s+(eyJ[A-Za-z0-9._-]+)$/i);
        if (m && m[1].length >= 60) report('dev_token', m[1]);
      }
    } catch (e) {}
  }

  function scanHeaders(headers) {
    try {
      if (!headers) return;
      if (typeof Headers !== 'undefined' && headers instanceof Headers) {
        headers.forEach(function(v, k) { reportHeader(k, v); });
      } else if (Array.isArray(headers)) {
        headers.forEach(function(pair) { reportHeader(pair[0], pair[1]); });
      } else if (typeof headers === 'object') {
        Object.keys(headers).forEach(function(k) { reportHeader(k, headers[k]); });
      }
    } catch (e) {}
  }

  function scanState() {
    try {
      if (window.MusicKit && typeof window.MusicKit.getInstance === 'function') {
        var mk = window.MusicKit.getInstance();
        if (mk) {
          if (mk.musicUserToken && mk.musicUserToken.length >= 16) report('user_token', mk.musicUserToken);
          if (mk.developerToken && mk.developerToken.length >= 60) report('dev_token', mk.developerToken);
          if (mk.storefrontId) report('storefront', mk.storefrontId);
        }
      }
    } catch (e) {}
    try {
      var cookies = String(document.cookie || '').split(';');
      for (var i = 0; i < cookies.length; i++) {
        var c = cookies[i].trim();
        if (c.indexOf('media-user-token=') === 0) {
          var v = decodeURIComponent(c.slice('media-user-token='.length)).trim();
          if (v.length >= 16) report('user_token', v);
        }
      }
    } catch (e) {}
  }

  try {
    var origFetch = window.fetch;
    if (origFetch) {
      window.fetch = function(input, init) {
        try {
          if (input && typeof input === 'object' && input.headers) scanHeaders(input.headers);
          if (init && init.headers) scanHeaders(init.headers);
        } catch (e) {}
        return origFetch.apply(this, arguments);
      };
    }
  } catch (e) {}

  try {
    var origSet = XMLHttpRequest.prototype.setRequestHeader;
    XMLHttpRequest.prototype.setRequestHeader = function(n, v) {
      reportHeader(n, v);
      return origSet.apply(this, arguments);
    };
  } catch (e) {}

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', scanState);
  } else {
    scanState();
  }
  window.addEventListener('load', scanState);
  setInterval(scanState, 800);
})();
"#;

    #[derive(Default)]
    struct CaptureState {
        capture: AppleSessionCapture,
        token_at: Option<Instant>,
    }

    impl CaptureState {
        fn record_user_token(&mut self, token: String) {
            let trimmed = token.trim().to_string();
            if trimmed.len() >= 16 && self.capture.music_user_token.is_none() {
                self.capture.music_user_token = Some(trimmed);
                self.token_at = Some(Instant::now());
            }
        }

        fn ingest_ipc(&mut self, raw: &str) {
            let Ok(v) = serde_json::from_str::<Value>(raw) else { return };
            let kind = v.get("kind").and_then(Value::as_str).unwrap_or_default();
            let val = v.get("value").and_then(Value::as_str).unwrap_or_default().trim();
            if val.is_empty() {
                return;
            }
            match kind {
                "user_token" => self.record_user_token(val.to_string()),
                "dev_token" => {
                    if val.matches('.').count() == 2 && val.len() >= 60 {
                        self.capture.developer_token = Some(val.to_string());
                    }
                }
                "storefront" => {
                    self.capture.storefront = Some(val.to_lowercase());
                }
                _ => {}
            }
        }

        fn is_ready_to_finish(&self) -> bool {
            let Some(since) = self.token_at else {
                return false;
            };
            self.capture.developer_token.is_some() || since.elapsed() >= Duration::from_millis(2500)
        }
    }

    fn is_allowed_popup_url(raw: &str) -> bool {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed == "about:blank" {
            return true;
        }
        let rest = trimmed
            .strip_prefix("https://")
            .or_else(|| trimmed.strip_prefix("http://"))
            .unwrap_or("");
        if rest.is_empty() {
            return false;
        }
        let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
        let host = authority
            .rsplit('@')
            .next()
            .unwrap_or("")
            .split(':')
            .next()
            .unwrap_or("")
            .to_lowercase();
        host == "apple.com" || host.ends_with(".apple.com") || host == "icloud.com" || host.ends_with(".icloud.com")
    }


    pub fn run_cli(handoff_path: &str) {
        run_webview_login(
            handoff_path,
            WebviewLoginSpec {
                title: "Sign in to Apple Music — Natki",
                log_name: "apple music",
                session_key: "apple_music",
                temp_prefix: "natki-am-wv",
                start_url: START_URL,
                hook_js: HOOK_JS,
                user_agent: None,
                allow_popup: Some(is_allowed_popup_url),
            },
            CaptureState::default(),
            |state, _webview, msg| {
                state.ingest_ipc(msg);
                state.is_ready_to_finish().then(|| serde_json::to_value(&state.capture).ok()).flatten()
            },
            |state, webview| {
                if state.capture.music_user_token.is_none() {
                    for origin in ["https://music.apple.com", "https://amp-api.music.apple.com"] {
                        if let Ok(cookies) = webview.cookies_for_url(origin) {
                            for c in cookies {
                                if c.name() == "media-user-token" && c.value().len() >= 16 {
                                    state.record_user_token(c.value().to_string());
                                    break;
                                }
                            }
                        }
                        if state.capture.music_user_token.is_some() {
                            break;
                        }
                    }
                }
                state.is_ready_to_finish().then(|| serde_json::to_value(&state.capture).ok()).flatten()
            },
        );
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub use desktop::run_cli;

#[cfg(any(target_os = "android", target_os = "ios"))]
pub fn run_cli(_handoff_path: &str) {}
