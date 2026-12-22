// Short-lived embedded WebView subprocess for 1-click Apple Music sign-in (0 MB permanent RAM).
// Invoked as `mochy --apple-music-login <handoff_json_path>`. Exits immediately after capturing
// `media-user-token`, developer token, and storefront so the main app never loads GTK/WebKitGTK.

pub const LOGIN_FLAG: &str = "--apple-music-login";

#[cfg(not(any(target_os = "android", target_os = "ios")))]
mod desktop {
    use mochy_core::integrations::apple_music::AppleSessionCapture;
    use serde_json::Value;
    use std::fs;
    use std::path::Path;
    use std::time::{Duration, Instant};
    use tao::dpi::LogicalSize;
    use tao::event::{Event, WindowEvent};
    use tao::event_loop::{ControlFlow, EventLoopBuilder};
    use tao::window::WindowBuilder;
    use wry::{NewWindowResponse, WebContext, WebViewBuilder};

    const START_URL: &str = "https://music.apple.com/login";

    #[derive(Debug)]
    enum WebEvent {
        Ipc(String),
        Tick,
    }

    // hooks only music.apple.com so idmsa.apple.com sign-in and 2FA remain completely untouched
    const HOOK_JS: &str = r#"
(function() {
  if (location.hostname !== 'music.apple.com') return;
  if (window.__mochyAppleHooked) return;
  window.__mochyAppleHooked = true;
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

    fn write_handoff(path: &str, capture: &AppleSessionCapture) {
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
            .with_title("Sign in to Apple Music — Mochy")
            .with_inner_size(LogicalSize::new(520.0, 760.0))
            .build(&event_loop)
        {
            Ok(w) => w,
            Err(e) => {
                eprintln!("apple music webview window failed: {e}");
                return;
            }
        };

        let web_data_dir = std::env::temp_dir().join(format!("mochy-am-wv-{}", std::process::id()));
        let _ = fs::remove_dir_all(&web_data_dir);
        let _ = fs::create_dir_all(&web_data_dir);
        let mut web_context = WebContext::new(Some(web_data_dir.clone()));

        let ipc_proxy = proxy.clone();
        let builder = WebViewBuilder::new_with_web_context(&mut web_context)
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
                eprintln!("apple music webview init failed: {e}");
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
                    if !finished && state.is_ready_to_finish() {
                        finished = true;
                        write_handoff(&out_path, &state.capture);
                        let _ = fs::remove_dir_all(&web_data_dir);
                        *control_flow = ControlFlow::Exit;
                    }
                }
                Event::UserEvent(WebEvent::Tick) => {
                    if finished {
                        let _ = fs::remove_dir_all(&web_data_dir);
                        *control_flow = ControlFlow::Exit;
                        return;
                    }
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
                    if state.is_ready_to_finish() {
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
pub use desktop::run_cli;

#[cfg(any(target_os = "android", target_os = "ios"))]
pub fn run_cli(_handoff_path: &str) {}
