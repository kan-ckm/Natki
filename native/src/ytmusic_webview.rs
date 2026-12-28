// Short-lived embedded WebView subprocess for 1-click YouTube Music sign-in (0 MB permanent RAM).
// Invoked as `natki --ytmusic-login <handoff_json_path>`. Exits immediately after capturing
// Google session cookies (including HttpOnly SID/SAPISID) for music.youtube.com.

pub const LOGIN_FLAG: &str = "--ytmusic-login";

#[cfg(not(any(target_os = "android", target_os = "ios")))]
mod desktop {
    use crate::webview_login::desktop::{run_webview_login, WebviewLoginSpec};
    use natki_core::integrations::youtube_music::{extract_sapisid, YtMusicSessionCapture};
    use natki_core::youtube::client::YouTubeClient;
    use serde_json::Value;
    use std::time::{Duration, Instant};

    const START_URL: &str =
        "https://accounts.google.com/ServiceLogin?ltmpl=music&service=youtube&continue=https%3A%2F%2Fmusic.youtube.com%2F";

    // Runs strictly on music.youtube.com so accounts.google.com sign-in and 2FA remain untouched.
    const HOOK_JS: &str = r#"
(function() {
  if (location.hostname !== 'music.youtube.com') return;
  if (window.__natkiYtmHooked) return;
  window.__natkiYtmHooked = true;
  var sent = {};

  function report(kind, value) {
    try {
      value = String(value || '').trim();
      if (!value) return;
      var k = kind + '|' + value;
      if (sent[k]) return;
      sent[k] = 1;
      if (window.ipc && window.ipc.postMessage) {
        window.ipc.postMessage(JSON.stringify({ kind: kind, value: value }));
      }
    } catch (e) {}
  }

  function scanConfig() {
    try {
      report('page', location.href);
      if (window.ytcfg && typeof window.ytcfg.get === 'function') {
        var idx = window.ytcfg.get('SESSION_INDEX');
        if (idx !== undefined && idx !== null && String(idx) !== '') {
          report('auth_user', String(idx));
        }
        var vd = window.ytcfg.get('VISITOR_DATA');
        if (typeof vd === 'string' && vd.length > 8) {
          report('visitor_data', vd);
        }
        var dsid = window.ytcfg.get('DATASYNC_ID');
        if (typeof dsid === 'string' && dsid.length > 2) {
          report('data_sync_id', dsid);
        }
        var pid = window.ytcfg.get('DELEGATED_SESSION_ID');
        if (typeof pid === 'string' && pid.length > 2) {
          report('page_id', pid);
        }
        var loggedIn = window.ytcfg.get('LOGGED_IN');
        if (loggedIn === true) {
          report('logged_in', '1');
        }
      }
    } catch (e) {}
  }

  try {
    var origSet = XMLHttpRequest.prototype.setRequestHeader;
    XMLHttpRequest.prototype.setRequestHeader = function(n, v) {
      try {
        if (String(n || '').toLowerCase() === 'x-goog-authuser') {
          report('auth_user', String(v || ''));
        }
      } catch (e) {}
      return origSet.apply(this, arguments);
    };
  } catch (e) {}

  try {
    var origFetch = window.fetch;
    if (origFetch) {
      window.fetch = function(input, init) {
        try {
          var headers = (init && init.headers) || (input && input.headers);
          if (headers) {
            if (typeof Headers !== 'undefined' && headers instanceof Headers) {
              var au = headers.get('x-goog-authuser');
              if (au) report('auth_user', au);
            } else if (typeof headers === 'object') {
              Object.keys(headers).forEach(function(k) {
                if (k.toLowerCase() === 'x-goog-authuser') report('auth_user', headers[k]);
              });
            }
          }
        } catch (e) {}
        return origFetch.apply(this, arguments);
      };
    }
  } catch (e) {}

  scanConfig();
  document.addEventListener('DOMContentLoaded', scanConfig);
  window.addEventListener('load', scanConfig);
  setInterval(scanConfig, 800);
})();
"#;

    #[derive(Default)]
    struct CaptureState {
        capture: YtMusicSessionCapture,
        on_music_home: bool,
        ytcfg_logged_in: bool,
        cookie_captured_at: Option<Instant>,
    }

    impl CaptureState {
        fn ingest_ipc(&mut self, raw: &str) {
            let Ok(v) = serde_json::from_str::<Value>(raw) else { return };
            let kind = v.get("kind").and_then(Value::as_str).unwrap_or_default();
            let val = v.get("value").and_then(Value::as_str).unwrap_or_default().trim();
            match kind {
                "page" if val.contains("music.youtube.com") => {
                    self.on_music_home = true;
                }
                "auth_user" if !val.is_empty() => {
                    self.capture.auth_user = Some(val.to_string());
                }
                "visitor_data" if val.len() > 8 => {
                    self.capture.visitor_data = Some(val.to_string());
                }
                "data_sync_id" if val.len() > 2 => {
                    self.capture.data_sync_id = Some(val.to_string());
                }
                "page_id" if val.len() > 2 => {
                    self.capture.page_id = Some(val.to_string());
                }
                "logged_in" if val == "1" => {
                    self.ytcfg_logged_in = true;
                }
                _ => {}
            }
        }

        fn is_complete(&self) -> bool {
            let Some(since) = self.cookie_captured_at else {
                return false;
            };
            let has_meta = self.capture.auth_user.is_some() && self.capture.visitor_data.is_some();
            has_meta || since.elapsed() >= Duration::from_millis(1200)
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
        host == "google.com"
            || host.ends_with(".google.com")
            || host == "youtube.com"
            || host.ends_with(".youtube.com")
            || host == "googleusercontent.com"
            || host.ends_with(".googleusercontent.com")
    }

    fn has_session_cookie(cookie_header: &str) -> bool {
        let has_sid = cookie_header.split(';').any(|part| {
            let Some((name, val)) = part.trim().split_once('=') else { return false };
            let name = name.trim();
            !val.trim().is_empty()
                && matches!(name, "SID" | "__Secure-3PSID" | "__Secure-1PSID" | "LOGIN_INFO")
        });
        has_sid && extract_sapisid(cookie_header).is_some()
    }

    pub fn run_cli(handoff_path: &str) {
        run_webview_login(
            handoff_path,
            WebviewLoginSpec {
                title: "Sign in to YouTube Music — Natki",
                log_name: "ytmusic",
                session_key: "ytmusic",
                temp_prefix: "natki-ytm-wv",
                start_url: START_URL,
                hook_js: HOOK_JS,
                user_agent: Some(YouTubeClient::WEB_USER_AGENT),
                allow_popup: Some(is_allowed_popup_url),
            },
            CaptureState::default(),
            |state, _webview, msg| {
                state.ingest_ipc(msg);
                None
            },
            |state, webview| {
                if state.on_music_home || state.ytcfg_logged_in {
                    if let Ok(cookies) = webview.cookies_for_url("https://music.youtube.com") {
                        let header = cookies
                            .iter()
                            .map(|c| format!("{}={}", c.name(), c.value()))
                            .collect::<Vec<_>>()
                            .join("; ");
                        if has_session_cookie(&header) {
                            state.capture.cookie = Some(header);
                            if state.cookie_captured_at.is_none() {
                                state.cookie_captured_at = Some(Instant::now());
                            }
                        }
                    }
                }
                state.is_complete().then(|| serde_json::to_value(&state.capture).ok()).flatten()
            },
        );
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn run_cli(handoff_path: &str) {
    desktop::run_cli(handoff_path);
}

#[cfg(any(target_os = "android", target_os = "ios"))]
pub fn run_cli(_handoff_path: &str) {}
