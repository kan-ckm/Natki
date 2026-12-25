// Short-lived embedded WebView subprocess for 1-click YouTube Music sign-in (0 MB permanent RAM).
// Invoked as `natki --ytmusic-login <handoff_json_path>`. Exits immediately after capturing
// Google session cookies (including HttpOnly SID/SAPISID) for music.youtube.com.

pub const LOGIN_FLAG: &str = "--ytmusic-login";

#[cfg(not(any(target_os = "android", target_os = "ios")))]
mod desktop {
    use natki_core::integrations::youtube_music::{extract_sapisid, YtMusicSessionCapture};
    use natki_core::youtube::client::YouTubeClient;
    use serde_json::Value;
    use std::fs;
    use std::path::Path;
    use std::time::{Duration, Instant};
    use tao::dpi::LogicalSize;
    use tao::event::{Event, WindowEvent};
    use tao::event_loop::{ControlFlow, EventLoopBuilder};
    use tao::window::WindowBuilder;
    use wry::{NewWindowResponse, WebContext, WebViewBuilder};

    const START_URL: &str =
        "https://accounts.google.com/ServiceLogin?ltmpl=music&service=youtube&continue=https%3A%2F%2Fmusic.youtube.com%2F";

    #[derive(Debug)]
    enum WebEvent {
        Ipc(String),
        Tick,
    }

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

    fn write_handoff(path: &str, capture: &YtMusicSessionCapture) {
        let p = Path::new(path);
        if let Some(parent) = p.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let Ok(bytes) = serde_json::to_vec(capture) else { return };
        let tmp = p.with_extension("json.tmp");
        if fs::write(&tmp, bytes).is_ok() {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
            }
            let _ = fs::rename(&tmp, p);
        }
    }

    pub fn run_cli(handoff_path: &str) {
        let event_loop = EventLoopBuilder::<WebEvent>::with_user_event().build();
        let proxy = event_loop.create_proxy();

        let window = match WindowBuilder::new()
            .with_title("Sign in to YouTube Music — Natki")
            .with_inner_size(LogicalSize::new(520.0, 760.0))
            .build(&event_loop)
        {
            Ok(w) => w,
            Err(e) => {
                eprintln!("ytmusic webview window failed: {e}");
                return;
            }
        };

        let web_data_dir = std::env::temp_dir().join(format!("natki-ytm-wv-{}", std::process::id()));
        let _ = fs::remove_dir_all(&web_data_dir);
        let _ = fs::create_dir_all(&web_data_dir);
        let mut web_context = WebContext::new(Some(web_data_dir.clone()));

        let ipc_proxy = proxy.clone();
        let builder = WebViewBuilder::new_with_web_context(&mut web_context)
            .with_user_agent(YouTubeClient::WEB_USER_AGENT)
            .with_url(START_URL)
            .with_initialization_script(HOOK_JS)
            .with_new_window_req_handler(|url, _features| {
                if is_allowed_popup_url(&url) {
                    NewWindowResponse::Allow
                } else {
                    NewWindowResponse::Deny
                }
            })
            .with_ipc_handler(move |req| {
                let _ = ipc_proxy.send_event(WebEvent::Ipc(req.body().to_string()));
            });

        #[cfg(target_os = "linux")]
        let webview_res = {
            use tao::platform::unix::WindowExtUnix;
            use wry::WebViewBuilderExtUnix;
            match window.default_vbox() {
                Some(vbox) => builder.build_gtk(vbox).map_err(|e| e.to_string()),
                None => Err("Missing GTK vbox".to_string()),
            }
        };
        #[cfg(not(target_os = "linux"))]
        let webview_res = builder.build(&window).map_err(|e| e.to_string());

        let webview = match webview_res {
            Ok(wv) => wv,
            Err(e) => {
                eprintln!("ytmusic webview init failed: {e}");
                return;
            }
        };

        let tick_proxy = proxy.clone();
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_millis(500));
            if tick_proxy.send_event(WebEvent::Tick).is_err() {
                break;
            }
        });

        let out_path = handoff_path.to_string();
        let mut state = CaptureState::default();
        let mut finished = false;

        event_loop.run(move |event, _, control_flow| {
            let _keep_ctx = &web_context;
            *control_flow = ControlFlow::Wait;
            match event {
                Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                    let _ = fs::remove_dir_all(&web_data_dir);
                    *control_flow = ControlFlow::Exit;
                }
                Event::UserEvent(WebEvent::Ipc(msg)) => {
                    state.ingest_ipc(&msg);
                }
                Event::UserEvent(WebEvent::Tick) => {
                    if finished {
                        let _ = fs::remove_dir_all(&web_data_dir);
                        *control_flow = ControlFlow::Exit;
                        return;
                    }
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
                    if !finished && state.is_complete() {
                        finished = true;
                        write_handoff(&out_path, &state.capture);
                        let _ = fs::remove_dir_all(&web_data_dir);
                        *control_flow = ControlFlow::Exit;
                    }
                }
                _ => {}
            }
        });
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn run_cli(handoff_path: &str) {
    desktop::run_cli(handoff_path);
}

#[cfg(any(target_os = "android", target_os = "ios"))]
pub fn run_cli(_handoff_path: &str) {}
