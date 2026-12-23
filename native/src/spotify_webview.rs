// Short-lived embedded WebView subprocess for 1-click Spotify sign-in (no API key, 0 MB permanent RAM).
// Invoked as `natki --spotify-login <handoff_json_path>`. Exits immediately after capturing `sp_dc`,
// bearer `accessToken`, `client-token`, and Pathfinder query hashes so the main app never loads GTK/WebKitGTK.

pub const LOGIN_FLAG: &str = "--spotify-login";

#[cfg(not(any(target_os = "android", target_os = "ios")))]
mod desktop {
    use natki_core::integrations::spotify::{SavedPathfinderQuery, WebSessionCapture};
    use serde_json::Value;
    use std::collections::HashSet;
    use std::fs;
    use std::path::Path;
    use std::time::{Duration, Instant};
    use tao::dpi::LogicalSize;
    use tao::event::{Event, WindowEvent};
    use tao::event_loop::{ControlFlow, EventLoopBuilder};
    use tao::window::WindowBuilder;
    use wry::{WebContext, WebViewBuilder};

    const START_URL: &str = "https://accounts.spotify.com/login?continue=https%3A%2F%2Fopen.spotify.com%2F";
    const LIKED_URL: &str = "https://open.spotify.com/collection/tracks";

    #[derive(Debug)]
    enum WebEvent {
        Ipc(String),
        Tick,
    }

    // adapted from realidkroo/Mochy-Music CaptureWebView.kt: intercepts headers, tokens, inline scripts, and Pathfinder hashes
    const HOOK_JS: &str = r#"
(function() {
  // leave accounts.spotify.com and challenge.spotify.com completely untouched so anti-bot checks and sign-in work natively
  if (location.hostname !== 'open.spotify.com') return;
  if (window.__natkiHooked) return;
  window.__natkiHooked = true;
  var wanted = { 'authorization': 1, 'client-token': 1, 'app-platform': 1, 'spotify-app-version': 1 };
  var seen = {};
  var seenCount = 0;

  function send(payload) {
    try {
      if (window.ipc && window.ipc.postMessage) {
        window.ipc.postMessage(JSON.stringify(payload));
      }
    } catch (e) {}
  }

  function reportHeader(name, value, url) {
    try {
      name = String(name || '').toLowerCase();
      if (!wanted[name] || !value) return;
      var k = name + '|' + value;
      if (seen[k]) return;
      if (seenCount > 400) { seen = {}; seenCount = 0; }
      seen[k] = 1; seenCount++;
      send({ kind: 'header', name: name, value: String(value), url: String(url || location.href) });
    } catch (e) {}
  }

  function reportTokenResponse(url, text) {
    try {
      url = String(url || '');
      if (!text || text.charAt(0) !== '{') return;
      if (url.indexOf('/api/token') >= 0 || url.indexOf('/get_access_token') >= 0) {
        var parsed = JSON.parse(text);
        if (parsed && (parsed.accessToken || parsed.clientId)) {
          send({
            kind: 'token',
            token: parsed.accessToken || null,
            anonymous: typeof parsed.isAnonymous === 'boolean' ? parsed.isAnonymous : null,
            clientId: parsed.clientId || null
          });
        }
      } else if (url.indexOf('/clienttoken') >= 0) {
        var ct = JSON.parse(text);
        var granted = ct && ct.granted_token && ct.granted_token.token;
        if (granted) send({ kind: 'header', name: 'client-token', value: String(granted), url: url });
      }
    } catch (e) {}
  }

  function reportQuery(url, body) {
    try {
      url = String(url || '');
      if (url.indexOf('/pathfinder/') < 0) return;
      var addr = new URL(url, location.href);
      var name, hash, post;
      if (typeof body === 'string' && body.charAt(0) === '{') {
        var parsed = JSON.parse(body);
        name = parsed.operationName;
        hash = parsed.extensions && parsed.extensions.persistedQuery && parsed.extensions.persistedQuery.sha256Hash;
        post = true;
      } else {
        name = addr.searchParams.get('operationName');
        var ext = JSON.parse(addr.searchParams.get('extensions') || '{}');
        hash = ext.persistedQuery && ext.persistedQuery.sha256Hash;
        post = false;
      }
      if (!name || !hash) return;
      addr.search = '';
      var k = 'q|' + name + '|' + hash;
      if (seen[k]) return;
      seen[k] = 1; seenCount++;
      send({ kind: 'query', name: name, hash: hash, url: addr.toString(), post: post });
    } catch (e) {}
  }

  function scanHeaders(headers, url) {
    try {
      if (!headers) return;
      if (typeof Headers !== 'undefined' && headers instanceof Headers) {
        headers.forEach(function(v, k) { reportHeader(k, v, url); });
      } else if (Array.isArray(headers)) {
        headers.forEach(function(pair) { reportHeader(pair[0], pair[1], url); });
      } else if (typeof headers === 'object') {
        Object.keys(headers).forEach(function(k) { reportHeader(k, headers[k], url); });
      }
    } catch (e) {}
  }

  function scanInlineScripts() {
    try {
      var sessionEl = document.getElementById('session');
      if (sessionEl && sessionEl.textContent) {
        var s = JSON.parse(sessionEl.textContent);
        if (s && (s.accessToken || s.clientId)) {
          send({
            kind: 'token',
            token: s.accessToken || null,
            anonymous: typeof s.isAnonymous === 'boolean' ? s.isAnonymous : null,
            clientId: s.clientId || null
          });
        }
      }
    } catch (e) {}
    try {
      var cfgEl = document.getElementById('appServerConfig');
      if (cfgEl && cfgEl.textContent) {
        var decoded = atob(cfgEl.textContent.trim());
        var cfg = JSON.parse(decoded);
        if (cfg && cfg.clientVersion) {
          send({ kind: 'version', value: String(cfg.clientVersion) });
        }
      }
    } catch (e) {}
    try {
      if (location.href.indexOf('open.spotify.com') >= 0) {
        send({ kind: 'page', url: location.href });
      }
    } catch (e) {}
    scanBundles();
  }

  // scans spotify's web player js chunks for library, liked songs, playlist and profile persisted query hashes
  function scanBundles() {
    try {
      if (window.__natkiQueriesDone || window.__natkiScanning) return;
      var scanned = window.__natkiScanned = window.__natkiScanned || {};
      var known = window.__natkiFoundQueries = window.__natkiFoundQueries || {};
      var sources = [];
      [].forEach.call(document.scripts, function(s) { if (s.src) sources.push(s.src); });
      (performance.getEntriesByType('resource') || []).forEach(function(e) { sources.push(e.name); });
      sources = sources.filter(function(src, i) {
        return /spotifycdn\.com\/.*\.js(?:[?#]|$)/.test(src) && !scanned[src] && sources.indexOf(src) === i;
      });
      if (!sources.length) return;
      window.__natkiScanning = true;
      var names = 'libraryV\\d+|fetchLibraryTracks|fetchPlaylistContents|fetchPlaylist|fetchPlaylistWithGatedEntityRelations|profileAttributes';
      var tuple = new RegExp('["\'](' + names + ')["\']\\s*,\\s*["\']query["\']\\s*,\\s*["\']([0-9a-f]{64})["\']', 'g');
      var obj = new RegExp('(?:operationName|name)\\s*:\\s*["\'](' + names + ')["\'][^}]{0,220}?(?:sha256Hash|hash)\\s*:\\s*["\']([0-9a-f]{64})["\']', 'g');
      Promise.all(sources.slice(0, 24).map(function(src) {
        scanned[src] = true;
        return fetch(src).then(function(r) { return r.text(); }).then(function(text) {
          var m;
          while ((m = tuple.exec(text))) {
            known[m[1]] = m[2];
            send({ kind: 'query', name: m[1], hash: m[2], url: 'https://api-partner.spotify.com/pathfinder/v2/query', post: true });
          }
          while ((m = obj.exec(text))) {
            if (!known[m[1]]) {
              known[m[1]] = m[2];
              send({ kind: 'query', name: m[1], hash: m[2], url: 'https://api-partner.spotify.com/pathfinder/v2/query', post: true });
            }
          }
        }).catch(function() {});
      })).then(function() {
        var hasLib = Object.keys(known).some(function(k) { return /^libraryV\d+$/.test(k); });
        var hasLiked = !!known.fetchLibraryTracks;
        var hasPl = !!(known.fetchPlaylistContents || known.fetchPlaylist || known.fetchPlaylistWithGatedEntityRelations);
        if (hasLib && hasLiked && hasPl) window.__natkiQueriesDone = true;
        window.__natkiScanning = false;
      });
    } catch (e) {
      window.__natkiScanning = false;
    }
  }

  function isInteresting(url) {
    url = String(url || '');
    return url.indexOf('/api/token') >= 0 || url.indexOf('/get_access_token') >= 0 || url.indexOf('/clienttoken') >= 0;
  }

  try {
    var origFetch = window.fetch;
    if (origFetch) {
      window.fetch = function(input, init) {
        var url = '';
        try {
          url = (typeof input === 'string') ? input : (input && input.url) || '';
          if (input && typeof input === 'object' && input.headers) scanHeaders(input.headers, url);
          if (init && init.headers) scanHeaders(init.headers, url);
          if (init && typeof init.body === 'string') {
            reportQuery(url, init.body);
          } else if (url.indexOf('/pathfinder/') >= 0 && input && typeof input === 'object' && typeof input.clone === 'function') {
            input.clone().text().then(function(t) { reportQuery(url, t); }).catch(function() { reportQuery(url, null); });
          } else {
            reportQuery(url, init && init.body);
          }
        } catch (e) {}
        var p = origFetch.apply(this, arguments);
        if (isInteresting(url)) {
          try {
            p.then(function(res) {
              if (res && typeof res.clone === 'function') {
                res.clone().text().then(function(t) { reportTokenResponse(url, t); }).catch(function() {});
              }
            }).catch(function() {});
          } catch (e) {}
        }
        return p;
      };
    }
  } catch (e) {}

  try {
    var origOpen = XMLHttpRequest.prototype.open;
    var origSet = XMLHttpRequest.prototype.setRequestHeader;
    var origSend = XMLHttpRequest.prototype.send;
    XMLHttpRequest.prototype.open = function(m, u) {
      try { this.__natkiUrl = u; } catch (e) {}
      return origOpen.apply(this, arguments);
    };
    XMLHttpRequest.prototype.setRequestHeader = function(n, v) {
      reportHeader(n, v, this.__natkiUrl);
      return origSet.apply(this, arguments);
    };
    XMLHttpRequest.prototype.send = function(body) {
      var xhr = this;
      reportQuery(xhr.__natkiUrl, body);
      if (isInteresting(xhr.__natkiUrl)) {
        try {
          xhr.addEventListener('load', function() {
            try { reportTokenResponse(xhr.__natkiUrl, xhr.responseText); } catch (e) {}
          });
        } catch (e) {}
      }
      return origSend.apply(this, arguments);
    };
  } catch (e) {}

  // prevent Widevine DRM prompts from breaking open.spotify.com inside WebKitGTK
  try {
    var origAccess = navigator.requestMediaKeySystemAccess;
    if (origAccess) {
      navigator.requestMediaKeySystemAccess = function(ks, cfgs) {
        return origAccess.apply(navigator, arguments).catch(function(err) {
          if (!cfgs || !cfgs.length) throw err;
          return {
            keySystem: ks,
            getConfiguration: function() { return cfgs[0]; },
            createMediaKeys: function() { return Promise.reject(err); }
          };
        });
      };
    }
  } catch (e) {}

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', scanInlineScripts);
  } else {
    scanInlineScripts();
  }
  window.addEventListener('load', scanInlineScripts);
  setInterval(scanInlineScripts, 1200);
})();
"#;

    #[derive(Default)]
    struct CaptureState {
        capture: WebSessionCapture,
        anon_tokens: HashSet<String>,
        verified_token: bool,
        on_web_player: bool,
        loaded_liked: bool,
        logged_in_at: Option<Instant>,
    }

    impl CaptureState {
        fn ingest_ipc(&mut self, raw: &str) {
            let Ok(v) = serde_json::from_str::<Value>(raw) else { return };
            match v.get("kind").and_then(Value::as_str).unwrap_or_default() {
                "page" => {
                    if v.get("url").and_then(Value::as_str).is_some_and(|u| u.contains("open.spotify.com")) {
                        self.on_web_player = true;
                    }
                }
                "version" => {
                    if let Some(ver) = v.get("value").and_then(Value::as_str).filter(|s| !s.is_empty()) {
                        self.capture.client_version = Some(ver.to_string());
                    }
                }
                "token" => {
                    if let Some(cid) = v.get("clientId").and_then(Value::as_str).filter(|s| !s.is_empty()) {
                        self.capture.client_id = Some(cid.to_string());
                    }
                    let anon = v.get("anonymous").and_then(Value::as_bool);
                    if let Some(tok) = v.get("token").and_then(Value::as_str).filter(|s| s.len() >= 20) {
                        if anon == Some(true) {
                            self.anon_tokens.insert(tok.to_string());
                            if self.capture.access_token.as_deref() == Some(tok) {
                                self.capture.access_token = None;
                            }
                        } else {
                            self.anon_tokens.remove(tok);
                            self.capture.access_token = Some(tok.to_string());
                            if anon == Some(false) {
                                self.verified_token = true;
                            }
                        }
                    }
                }
                "header" => {
                    let name = v.get("name").and_then(Value::as_str).unwrap_or_default().to_lowercase();
                    let value = v.get("value").and_then(Value::as_str).unwrap_or_default().trim();
                    if value.is_empty() {
                        return;
                    }
                    match name.as_str() {
                        "authorization" => {
                            if let Some(tok) = value.strip_prefix("Bearer ").or_else(|| value.strip_prefix("bearer ")).map(str::trim) {
                                if tok.len() >= 20 && !self.anon_tokens.contains(tok) {
                                    self.capture.access_token = Some(tok.to_string());
                                }
                            }
                        }
                        "client-token" => self.capture.client_token = Some(value.to_string()),
                        "app-platform" => self.capture.app_platform = Some(value.to_string()),
                        "spotify-app-version" => self.capture.app_version = Some(value.to_string()),
                        _ => {}
                    }
                }
                "query" => {
                    let Some(name) = v.get("name").and_then(Value::as_str).filter(|s| !s.is_empty()) else { return };
                    let Some(hash) = v.get("hash").and_then(Value::as_str).filter(|s| !s.is_empty()) else { return };
                    let url = v
                        .get("url")
                        .and_then(Value::as_str)
                        .filter(|s| s.starts_with("https://"))
                        .unwrap_or("https://api-partner.spotify.com/pathfinder/v2/query")
                        .to_string();
                    let post = v.get("post").and_then(Value::as_bool).unwrap_or(true);
                    self.capture.pathfinder_queries.insert(
                        name.to_string(),
                        SavedPathfinderQuery { name: name.to_string(), hash: hash.to_string(), url, post },
                    );
                }
                _ => {}
            }
        }

        fn has_library_query(&self) -> bool {
            self.capture.pathfinder_queries.keys().any(|k| k.starts_with("libraryV"))
        }

        fn has_liked_query(&self) -> bool {
            self.capture
                .pathfinder_queries
                .keys()
                .any(|k| k == "fetchLibraryTracks" || k.contains("LibraryTracks") || k.contains("LikedSongs"))
        }

        fn has_playlist_query(&self) -> bool {
            self.capture
                .pathfinder_queries
                .keys()
                .any(|k| k.starts_with("fetchPlaylist") && !k.contains("Metadata"))
        }

        fn is_logged_in(&self) -> bool {
            (self.verified_token && self.capture.access_token.is_some())
                || (self.capture.sp_dc.is_some() && self.on_web_player)
        }

        fn is_complete(&self) -> bool {
            self.capture.sp_dc.is_some()
                && self.capture.access_token.is_some()
                && self.capture.client_token.is_some()
                && self.has_library_query()
                && self.has_liked_query()
                && self.has_playlist_query()
        }
    }

    fn write_handoff(path: &str, capture: &WebSessionCapture) {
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
            .with_title("Sign in to Spotify — Natki")
            .with_inner_size(LogicalSize::new(520.0, 760.0))
            .build(&event_loop)
        {
            Ok(w) => w,
            Err(e) => {
                eprintln!("spotify webview window failed: {e}");
                return;
            }
        };

        let web_data_dir = std::env::temp_dir().join(format!("natki-sp-wv-{}", std::process::id()));
        let _ = fs::remove_dir_all(&web_data_dir);
        let _ = fs::create_dir_all(&web_data_dir);
        let mut web_context = WebContext::new(Some(web_data_dir.clone()));

        let ipc_proxy = proxy.clone();
        let builder = WebViewBuilder::new_with_web_context(&mut web_context)
            .with_url(START_URL)
            .with_initialization_script(HOOK_JS)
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
                eprintln!("spotify webview init failed: {e}");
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
                    if state.is_logged_in() && state.logged_in_at.is_none() {
                        state.logged_in_at = Some(Instant::now());
                    }
                    if !finished && state.is_complete() {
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
                    // pull HttpOnly sp_dc cookie directly from WebView cookie store
                    if state.capture.sp_dc.is_none() {
                        if let Ok(cookies) = webview.cookies_for_url("https://open.spotify.com") {
                            for c in cookies {
                                if c.name() == "sp_dc" && c.value().len() >= 16 {
                                    state.capture.sp_dc = Some(c.value().to_string());
                                    break;
                                }
                            }
                        }
                    }
                    if state.is_logged_in() && state.logged_in_at.is_none() {
                        state.logged_in_at = Some(Instant::now());
                    }
                    if let Some(since) = state.logged_in_at {
                        let elapsed = since.elapsed();
                        // give bundle scanning time first; only visit /collection/tracks if fetchLibraryTracks is still missing
                        if !state.loaded_liked && !state.has_liked_query() && elapsed >= Duration::from_millis(4500) {
                            state.loaded_liked = true;
                            let _ = webview.load_url(LIKED_URL);
                        }
                        if state.is_complete() || (elapsed >= Duration::from_secs(12) && (state.capture.sp_dc.is_some() || state.capture.access_token.is_some())) {
                            finished = true;
                            write_handoff(&out_path, &state.capture);
                            let _ = fs::remove_dir_all(&web_data_dir);
                            *control_flow = ControlFlow::Exit;
                        }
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
