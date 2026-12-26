// Short-lived hidden WebView subprocess for built-in YouTube BotGuard PoToken minting.
// Invoked as `natki-native --mint-potoken <in_json> <out_json>`. Exits immediately after
// writing the minted token (or error) so idle RAM overhead stays 0 MB.

pub const MINT_FLAG: &str = "--mint-potoken";

#[cfg(not(any(target_os = "android", target_os = "ios")))]
mod desktop {
    use super::MINT_FLAG;
    use crate::webview_login::desktop::write_handoff;
    use natki_core::youtube::client::YouTubeClient;
    use natki_core::youtube::potoken::{
        build_potoken_http_client, fetch_bg_challenge, generate_integrity_token, BgChallenge,
        BuiltinPoTokenFn, PoTokenMintResult, PoTokenMintSpec,
    };
    use serde_json::{json, Value};
    use std::fs;
    use std::sync::Arc;
    use std::time::Duration;
    use tao::dpi::LogicalSize;
    use tao::event::{Event, WindowEvent};
    use tao::event_loop::{ControlFlow, EventLoopBuilder};
    use tao::window::WindowBuilder;
    use wry::{WebContext, WebViewBuilder};

    const INIT_JS: &str = r#"
(function() {
  if (window.__natkiPotReadySent) return;
  function sendReady() {
    if (window.__natkiPotReadySent) return;
    if (!window.ipc || !window.ipc.postMessage) return;
    window.__natkiPotReadySent = true;
    window.ipc.postMessage(JSON.stringify({ kind: 'ready' }));
  }
  if (document.readyState === 'complete' || document.readyState === 'interactive') {
    sendReady();
  } else {
    document.addEventListener('DOMContentLoaded', sendReady, { once: true });
    window.addEventListener('load', sendReady, { once: true });
  }
  setTimeout(sendReady, 250);
})();
"#;

    #[derive(Debug)]
    enum WebEvent {
        Ipc(String),
        IntegrityReady(Result<(String, i64), String>),
        Timeout,
    }

    fn write_error(out_path: &str, msg: &str) {
        write_handoff(out_path, &json!({ "error": msg }));
    }

    fn phase1_js(challenge: &BgChallenge) -> Result<String, String> {
        let interp_json = serde_json::to_string(&challenge.interpreter_js)
            .map_err(|e| format!("Failed to encode interpreter JS: {e}"))?;
        let program_json = serde_json::to_string(&challenge.program)
            .map_err(|e| format!("Failed to encode BotGuard program: {e}"))?;
        let global_json = serde_json::to_string(&challenge.global_name)
            .map_err(|e| format!("Failed to encode BotGuard global name: {e}"))?;
        let ytcfg_inject = match &challenge.yt_config_json {
            Some(cfg) => {
                let cfg_str = serde_json::to_string(cfg)
                    .map_err(|e| format!("Failed to encode ytcfg JSON: {e}"))?;
                format!("window.yt = {{ config_: JSON.parse({cfg_str}) }};\n")
            }
            None => String::new(),
        };
        Ok(format!(
            r#"(async function() {{
  function post(obj) {{
    try {{
      if (window.ipc && window.ipc.postMessage) window.ipc.postMessage(JSON.stringify(obj));
    }} catch (_) {{}}
  }}
  try {{
    {ytcfg_inject}(new Function({interp_json}))();
    var vm = window[{global_json}];
    if (!vm || typeof vm.a !== 'function') {{
      throw new Error('BotGuard VM unavailable');
    }}
    var asyncSnap = null;
    var setupResolve = null;
    var setupPromise = new Promise(function(resolve, reject) {{
      setupResolve = resolve;
      setTimeout(function() {{ reject(new Error('BotGuard setup timed out')); }}, 5000);
    }});
    var noop = function() {{}};
    vm.a(
      {program_json},
      function(asyncSnapshotFn) {{
        asyncSnap = asyncSnapshotFn;
        if (setupResolve) setupResolve(asyncSnapshotFn);
      }},
      true,
      undefined,
      noop,
      [[], []],
      undefined,
      false,
      [noop, noop, noop, noop, noop]
    );
    var snapFn = await setupPromise;
    if (typeof snapFn !== 'function') {{
      throw new Error('BotGuard asyncSnapshot unavailable');
    }}
    window.__natkiWebPoSignalOutput = [];
    var snapPromise = new Promise(function(resolve, reject) {{
      setTimeout(function() {{ reject(new Error('BotGuard snapshot timed out')); }}, 5000);
      snapFn(function(response) {{ resolve(response); }}, [
        undefined,
        undefined,
        window.__natkiWebPoSignalOutput,
        undefined
      ]);
    }});
    var bgResponse = await snapPromise;
    if (typeof bgResponse !== 'string' || !bgResponse) {{
      throw new Error('BotGuard snapshot returned empty response');
    }}
    post({{ kind: 'snapshot', bgResponse: bgResponse }});
  }} catch (e) {{
    post({{ kind: 'error', message: String((e && e.message) || e) }});
  }}
}})();"#
        ))
    }

    fn phase2_js(integrity_token: &str, content_binding: &str) -> Result<String, String> {
        let it_json = serde_json::to_string(integrity_token)
            .map_err(|e| format!("Failed to encode integrity token: {e}"))?;
        let binding_json = serde_json::to_string(content_binding)
            .map_err(|e| format!("Failed to encode content binding: {e}"))?;
        Ok(format!(
            r#"(async function() {{
  function post(obj) {{
    try {{
      if (window.ipc && window.ipc.postMessage) window.ipc.postMessage(JSON.stringify(obj));
    }} catch (_) {{}}
  }}
  function b64ToU8(raw) {{
    var s = String(raw || '').replace(/-/g, '+').replace(/_/g, '/').replace(/\./g, '=');
    while (s.length % 4 !== 0) s += '=';
    var bin = atob(s);
    var out = new Uint8Array(bin.length);
    for (var i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
    return out;
  }}
  function u8ToB64Url(bytes) {{
    var bin = '';
    for (var i = 0; i < bytes.length; i++) bin += String.fromCharCode(bytes[i]);
    return btoa(bin).replace(/\+/g, '-').replace(/\//g, '_');
  }}
  try {{
    var getMinter = window.__natkiWebPoSignalOutput && window.__natkiWebPoSignalOutput[0];
    if (typeof getMinter !== 'function') {{
      throw new Error('webPoSignalOutput minter unavailable');
    }}
    var mintFn = await getMinter(b64ToU8({it_json}));
    if (typeof mintFn !== 'function') {{
      throw new Error('WebPO mint callback unavailable');
    }}
    var minted = await mintFn(new TextEncoder().encode({binding_json}));
    if (!(minted instanceof Uint8Array) || minted.length === 0) {{
      throw new Error('WebPO minter returned invalid bytes');
    }}
    post({{ kind: 'token', poToken: u8ToB64Url(minted) }});
  }} catch (e) {{
    post({{ kind: 'error', message: String((e && e.message) || e) }});
  }}
}})();"#
        ))
    }

    pub fn run_cli(in_path: &str, out_path: &str) {
        let raw_spec = match fs::read_to_string(in_path) {
            Ok(s) => s,
            Err(e) => {
                write_error(out_path, &format!("Failed to read PoToken input: {e}"));
                return;
            }
        };
        let spec: PoTokenMintSpec = match serde_json::from_str(&raw_spec) {
            Ok(s) => s,
            Err(e) => {
                write_error(out_path, &format!("Invalid PoToken input JSON: {e}"));
                return;
            }
        };
        let http = match build_potoken_http_client(spec.ip_family, spec.proxy.as_ref()) {
            Ok(c) => c,
            Err(e) => {
                write_error(out_path, &e);
                return;
            }
        };
        let rt = match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(r) => r,
            Err(e) => {
                write_error(out_path, &format!("Failed to start PoToken runtime: {e}"));
                return;
            }
        };
        let (challenge, challenge_source, homepage_err) = match rt.block_on(fetch_bg_challenge(&http)) {
            Ok(c) => {
                let src = if c.homepage_fallback_reason.is_some() {
                    "waa-fallback"
                } else {
                    "homepage"
                };
                let hp_err = c.homepage_fallback_reason.clone();
                (c, src, hp_err)
            }
            Err(e) => {
                write_error(out_path, &e);
                return;
            }
        };
        let js_phase1 = match phase1_js(&challenge) {
            Ok(j) => j,
            Err(e) => {
                write_error(out_path, &e);
                return;
            }
        };

        let event_loop = EventLoopBuilder::<WebEvent>::with_user_event().build();
        let proxy = event_loop.create_proxy();

        let window = match WindowBuilder::new()
            .with_title("Natki PoToken")
            .with_inner_size(LogicalSize::new(1.0, 1.0))
            .with_visible(false)
            .with_decorations(false)
            .build(&event_loop)
        {
            Ok(w) => w,
            Err(e) => {
                write_error(out_path, &format!("Hidden PoToken window failed: {e}"));
                return;
            }
        };

        let web_data_dir =
            std::env::temp_dir().join(format!("natki-pot-wv-{}", std::process::id()));
        let _ = fs::remove_dir_all(&web_data_dir);
        let _ = fs::create_dir_all(&web_data_dir);
        let mut web_context = WebContext::new(Some(web_data_dir.clone()));

        let ipc_proxy = proxy.clone();
        let builder = WebViewBuilder::new_with_web_context(&mut web_context)
            .with_url("https://www.youtube.com/robots.txt")
            .with_user_agent(YouTubeClient::WEB_USER_AGENT)
            .with_initialization_script(INIT_JS)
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
                let _ = fs::remove_dir_all(&web_data_dir);
                write_error(out_path, &format!("PoToken webview init failed: {e}"));
                return;
            }
        };

        let timeout_proxy = proxy.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(12));
            let _ = timeout_proxy.send_event(WebEvent::Timeout);
        });

        let out_file = out_path.to_string();
        let binding = spec.content_binding;
        let mut started_phase1 = false;
        let mut started_snapshot = false;
        let mut ttl_secs = 3600i64;
        let mut finished = false;

        event_loop.run(move |event, _, control_flow| {
            let _keep_ctx = &web_context;
            let _keep_win = &window;
            *control_flow = ControlFlow::Wait;
            match event {
                Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                    if !finished {
                        finished = true;
                        write_error(&out_file, "PoToken window closed before finishing.");
                    }
                    let _ = fs::remove_dir_all(&web_data_dir);
                    *control_flow = ControlFlow::Exit;
                }
                Event::UserEvent(WebEvent::Ipc(raw)) if !finished => {
                    let Ok(msg) = serde_json::from_str::<Value>(&raw) else { return };
                    let kind = msg.get("kind").and_then(Value::as_str).unwrap_or_default();
                    match kind {
                        "ready" if !started_phase1 => {
                            started_phase1 = true;
                            if let Err(e) = webview.evaluate_script(&js_phase1) {
                                finished = true;
                                write_error(&out_file, &format!("PoToken phase1 eval failed: {e}"));
                                let _ = fs::remove_dir_all(&web_data_dir);
                                *control_flow = ControlFlow::Exit;
                            }
                        }
                        "snapshot" if !started_snapshot => {
                            started_snapshot = true;
                            let Some(bg_resp) = msg
                                .get("bgResponse")
                                .and_then(Value::as_str)
                                .filter(|s| !s.is_empty())
                                .map(str::to_string)
                            else {
                                finished = true;
                                write_error(&out_file, "BotGuard snapshot was empty.");
                                let _ = fs::remove_dir_all(&web_data_dir);
                                *control_flow = ControlFlow::Exit;
                                return;
                            };
                            let http_bg = http.clone();
                            let it_proxy = proxy.clone();
                            std::thread::spawn(move || {
                                let res = match tokio::runtime::Builder::new_current_thread()
                                    .enable_all()
                                    .build()
                                {
                                    Ok(rt) => rt.block_on(generate_integrity_token(&http_bg, &bg_resp)),
                                    Err(e) => Err(format!("GenerateIT runtime error: {e}")),
                                };
                                let _ = it_proxy.send_event(WebEvent::IntegrityReady(res));
                            });
                        }
                        "token" => {
                            finished = true;
                            let po_token = msg
                                .get("poToken")
                                .and_then(Value::as_str)
                                .map(str::trim)
                                .unwrap_or_default()
                                .to_string();
                            if po_token.is_empty() {
                                write_error(&out_file, "Minted PoToken was empty.");
                            } else {
                                let result = PoTokenMintResult { po_token, ttl_secs };
                                if let Ok(mut val) = serde_json::to_value(&result) {
                                    if let Some(obj) = val.as_object_mut() {
                                        obj.insert("source".into(), json!(challenge_source));
                                        if let Some(ref hp_err) = homepage_err {
                                            obj.insert("homepageErr".into(), json!(hp_err));
                                        }
                                    }
                                    write_handoff(&out_file, &val);
                                } else {
                                    write_error(&out_file, "Failed to serialize PoToken result.");
                                }
                            }
                            let _ = fs::remove_dir_all(&web_data_dir);
                            *control_flow = ControlFlow::Exit;
                        }
                        "error" => {
                            finished = true;
                            let err = msg
                                .get("message")
                                .and_then(Value::as_str)
                                .unwrap_or("BotGuard WebView error.");
                            write_error(&out_file, err);
                            let _ = fs::remove_dir_all(&web_data_dir);
                            *control_flow = ControlFlow::Exit;
                        }
                        _ => {}
                    }
                }
                Event::UserEvent(WebEvent::IntegrityReady(res)) if !finished => match res {
                    Ok((it, ttl)) => {
                        ttl_secs = ttl;
                        match phase2_js(&it, &binding) {
                            Ok(js) => {
                                if let Err(e) = webview.evaluate_script(&js) {
                                    finished = true;
                                    write_error(&out_file, &format!("PoToken phase2 eval failed: {e}"));
                                    let _ = fs::remove_dir_all(&web_data_dir);
                                    *control_flow = ControlFlow::Exit;
                                }
                            }
                            Err(e) => {
                                finished = true;
                                write_error(&out_file, &e);
                                let _ = fs::remove_dir_all(&web_data_dir);
                                *control_flow = ControlFlow::Exit;
                            }
                        }
                    }
                    Err(e) => {
                        finished = true;
                        write_error(&out_file, &e);
                        let _ = fs::remove_dir_all(&web_data_dir);
                        *control_flow = ControlFlow::Exit;
                    }
                },
                Event::UserEvent(WebEvent::Timeout) if !finished => {
                    finished = true;
                    write_error(&out_file, "Built-in PoToken generation timed out.");
                    let _ = fs::remove_dir_all(&web_data_dir);
                    *control_flow = ControlFlow::Exit;
                }
                _ => {}
            }
        });
    }

    pub fn builtin_provider() -> BuiltinPoTokenFn {
        Arc::new(|spec: PoTokenMintSpec| {
            Box::pin(async move {
                let ip_label = format!("{:?}", spec.ip_family);
                let res = mint_via_subprocess(spec).await;
                match &res {
                    Ok((ok, source, hp_err)) => match hp_err {
                        Some(err) => crate::diag::log(&format!(
                            "[potoken] built-in mint ok (len={}, ttl={}s, source={source}, ip={ip_label}, homepage_err={err})",
                            ok.po_token.len(),
                            ok.ttl_secs,
                        )),
                        None => crate::diag::log(&format!(
                            "[potoken] built-in mint ok (len={}, ttl={}s, source={source}, ip={ip_label})",
                            ok.po_token.len(),
                            ok.ttl_secs,
                        )),
                    },
                    Err(err) => crate::diag::log(&format!(
                        "[potoken] built-in mint failed (ip={ip_label}): {err}"
                    )),
                }
                res.map(|(ok, _, _)| ok)
            })
        })
    }

    async fn mint_via_subprocess(
        spec: PoTokenMintSpec,
    ) -> Result<(PoTokenMintResult, String, Option<String>), String> {
        let exe = std::env::current_exe()
            .map_err(|e| format!("Couldn't locate Natki executable ({e})."))?;
        mint_via_exe_meta(&exe, spec).await
    }

    #[cfg(test)]
    pub(crate) async fn mint_via_exe(
        exe: &std::path::Path,
        spec: PoTokenMintSpec,
    ) -> Result<PoTokenMintResult, String> {
        mint_via_exe_meta(exe, spec).await.map(|(ok, _, _)| ok)
    }

    async fn mint_via_exe_meta(
        exe: &std::path::Path,
        spec: PoTokenMintSpec,
    ) -> Result<(PoTokenMintResult, String, Option<String>), String> {
        let id = natki_core::integrations::youtube_music::new_playlist_id();
        let in_path = std::env::temp_dir().join(format!("natki-pot-in-{id}.json"));
        let out_path = std::env::temp_dir().join(format!("natki-pot-out-{id}.json"));
        let _ = tokio::fs::remove_file(&out_path).await;

        let encoded = serde_json::to_value(&spec)
            .map_err(|e| format!("Failed to encode PoToken spec: {e}"))?;
        let in_str = in_path.to_string_lossy().to_string();
        write_handoff(&in_str, &encoded);

        let mut child = tokio::process::Command::new(exe)
            .arg(MINT_FLAG)
            .arg(&in_path)
            .arg(&out_path)
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| {
                let _ = fs::remove_file(&in_path);
                format!("Couldn't start built-in PoToken helper ({e}).")
            })?;

        let waited = tokio::time::timeout(Duration::from_secs(16), child.wait()).await;
        let raw = tokio::fs::read_to_string(&out_path).await.ok();
        let _ = tokio::fs::remove_file(&in_path).await;
        let _ = tokio::fs::remove_file(&out_path).await;

        match waited {
            Ok(Ok(_status)) => {}
            Ok(Err(e)) => return Err(format!("Built-in PoToken helper failed ({e}).")),
            Err(_) => {
                let _ = child.start_kill();
                return Err("Built-in PoToken helper timed out.".to_string());
            }
        }

        let Some(json_text) = raw.filter(|s| !s.trim().is_empty()) else {
            return Err("Built-in PoToken helper exited without output.".to_string());
        };
        let val: Value = serde_json::from_str(&json_text)
            .map_err(|_| "Couldn't parse built-in PoToken output.".to_string())?;
        if let Some(err) = val.get("error").and_then(Value::as_str) {
            return Err(err.to_string());
        }
        let source = val
            .get("source")
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_string();
        let homepage_err = val
            .get("homepageErr")
            .and_then(Value::as_str)
            .map(str::to_string);
        let result = serde_json::from_value::<PoTokenMintResult>(val)
            .map_err(|_| "Invalid built-in PoToken result payload.".to_string())?;
        Ok((result, source, homepage_err))
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub use desktop::{builtin_provider, run_cli};

#[cfg(any(target_os = "android", target_os = "ios"))]
pub fn run_cli(_in_path: &str, _out_path: &str) {}

#[cfg(all(test, not(any(target_os = "android", target_os = "ios"))))]
mod tests {
    use super::desktop::mint_via_exe;
    use natki_core::youtube::cipher::PlayerCipher;
    use natki_core::youtube::client::YouTubeClient;
    use natki_core::youtube::innertube::IpFamily;
    use natki_core::youtube::potoken::PoTokenMintSpec;
    use serde_json::{json, Value};
    use std::net::{IpAddr, Ipv4Addr};
    use std::path::Path;
    use std::time::Duration;

    fn extract_after_quoted<'a>(src: &'a str, key: &str) -> Option<&'a str> {
        let pos = src.find(key)?;
        let rest = &src[pos + key.len()..];
        let rest = rest.trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
        let end = rest.find('"')?;
        Some(&rest[..end])
    }

    #[tokio::test]
    #[ignore = "live end-to-end WEB_REMIX stream with built-in PoToken"]
    async fn live_builtin_potoken_enables_full_web_remix_stream() {
        let exe = Path::new("target/debug/natki-native");
        assert!(exe.exists(), "build natki-native debug binary first");
        let http = reqwest::Client::builder()
            .local_address(IpAddr::V4(Ipv4Addr::UNSPECIFIED))
            .timeout(Duration::from_secs(15))
            .build()
            .unwrap();

        let ch = natki_core::youtube::potoken::fetch_bg_challenge(&http)
            .await
            .expect("fetch_bg_challenge");
        println!(
            "challenge: homepage_ytcfg_present={} global={} prog_len={}",
            ch.yt_config_json.is_some(),
            ch.global_name,
            ch.program.len()
        );

        let sw = http
            .get("https://music.youtube.com/sw.js_data")
            .header("User-Agent", YouTubeClient::WEB_USER_AGENT)
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap();
        let sw_json: Value = serde_json::from_str(&sw[5..]).unwrap();
        let visitor_data = sw_json[0][2]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .find(|s| s.starts_with("Cgt") || s.starts_with("Cgs"))
            .unwrap()
            .to_string();

        let video_id = "RmL3g0BbR1A";
        let pot_vid = mint_via_exe(
            exe,
            PoTokenMintSpec {
                content_binding: video_id.to_string(),
                ip_family: IpFamily::V4,
                proxy: None,
            },
        )
        .await
        .expect("mint videoId poToken");
        println!(
            "pot_vid len={} ends_eq={} ttl={}",
            pot_vid.po_token.len(),
            pot_vid.po_token.ends_with('='),
            pot_vid.ttl_secs,
        );

        let html = http
            .get("https://music.youtube.com/")
            .header("User-Agent", YouTubeClient::WEB_USER_AGENT)
            .header("Accept-Language", "en-US,en;q=0.9")
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap();
        let ver = extract_after_quoted(&html, "\"INNERTUBE_CLIENT_VERSION\"")
            .unwrap()
            .to_string();
        let js_path = extract_after_quoted(&html, "\"jsUrl\"")
            .unwrap()
            .replace("\\/", "/");
        let js = http
            .get(format!("https://music.youtube.com{js_path}"))
            .header("User-Agent", YouTubeClient::WEB_USER_AGENT)
            .header("Accept-Language", "en-US,en;q=0.9")
            .send()
            .await
            .unwrap()
            .text()
            .await
            .unwrap();
        let sts: u64 = js
            .find("signatureTimestamp:")
            .or_else(|| js.find("sts:"))
            .map(|p| {
                let tail = &js[p..];
                let colon = tail.find(':').unwrap();
                let digits: String = tail[colon + 1..]
                    .chars()
                    .skip_while(|c| c.is_whitespace())
                    .take_while(|c| c.is_ascii_digit())
                    .collect();
                digits.parse().unwrap()
            })
            .unwrap();
        let cipher = PlayerCipher::from_player_js(&js);
        assert!(cipher.has_sig() && cipher.has_n(), "{}", cipher.diagnostic());

        let with_param = |raw: &str, k: &str, v: &str| {
            let mut u = reqwest::Url::parse(raw).unwrap();
            u.query_pairs_mut().append_pair(k, v);
            u.to_string()
        };
        let probe = |http: reqwest::Client, url: String, origin: String, range: Option<String>| async move {
            let mut req = http
                .get(&url)
                .header("User-Agent", YouTubeClient::WEB_USER_AGENT)
                .header("Origin", &origin)
                .header("Referer", format!("{origin}/"));
            if let Some(r) = range {
                req = req.header("Range", r);
            }
            req.send().await.unwrap().status().as_u16()
        };

        // --- WEB_REMIX with pot_vid in BOTH serviceIntegrityDimensions AND &pot= ---
        let player_body = json!({
            "videoId": video_id,
            "contentCheckOk": true,
            "racyCheckOk": true,
            "serviceIntegrityDimensions": { "poToken": pot_vid.po_token },
            "playbackContext": { "contentPlaybackContext": { "signatureTimestamp": sts } },
            "context": {
                "client": {
                    "clientName": "WEB_REMIX",
                    "clientVersion": ver,
                    "gl": "VN",
                    "hl": "en",
                    "utcOffsetMinutes": 420,
                    "visitorData": visitor_data,
                }
            }
        });
        let resp: Value = http
            .post("https://music.youtube.com/youtubei/v1/player?prettyPrint=false")
            .header("User-Agent", YouTubeClient::WEB_USER_AGENT)
            .header("Origin", "https://music.youtube.com")
            .header("X-Origin", "https://music.youtube.com")
            .header("Referer", "https://music.youtube.com/")
            .header("X-Goog-Api-Format-Version", "1")
            .header("X-YouTube-Client-Name", "67")
            .header("X-YouTube-Client-Version", &ver)
            .header("X-Goog-Visitor-Id", &visitor_data)
            .json(&player_body)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        println!("WEB_REMIX status={}", resp["playabilityStatus"]["status"]);
        if resp["playabilityStatus"]["status"] == "OK" {
            let audio_fmt = resp["streamingData"]["adaptiveFormats"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|f| {
                    f["mimeType"]
                        .as_str()
                        .is_some_and(|m| m.starts_with("audio/mp4"))
                })
                .max_by_key(|f| f["bitrate"].as_i64().unwrap_or(0))
                .unwrap();
            let cl: u64 = audio_fmt["contentLength"].as_str().unwrap().parse().unwrap();
            let base_url = cipher
                .resolve_format_url(
                    audio_fmt.get("url").and_then(Value::as_str),
                    audio_fmt.get("signatureCipher").and_then(Value::as_str),
                )
                .unwrap();
            let origin = "https://music.youtube.com".to_string();
            println!("content length = {cl}");
            let mb = 1024 * 1024u64;
            let mut offsets: Vec<(String, u64)> = vec![
                ("0".into(), 0),
                ("1MB".into(), mb),
                ("2MB".into(), 2 * mb),
                ("3MB".into(), 3 * mb),
                ("4MB".into(), 4 * mb),
                ("cl/2".into(), cl / 2),
                ("cl-1MB".into(), cl.saturating_sub(mb)),
                ("cl-64K".into(), cl.saturating_sub(65536)),
                ("cl-4K".into(), cl.saturating_sub(4096)),
                ("cl-1".into(), cl - 1),
            ];
            offsets.retain(|(_, n)| *n < cl);
            for (label, url) in [
                ("NO_POT", base_url.clone()),
                ("POT_VID", with_param(&base_url, "pot", &pot_vid.po_token)),
            ] {
                let mut row = String::new();
                for (name, n) in &offsets {
                    let s = probe(http.clone(), url.clone(), origin.clone(), Some(format!("bytes={n}-{n}"))).await;
                    row.push_str(&format!(" {name}={s}"));
                }
                println!("  WEB_REMIX {label:8}:{row}");
            }
            // whole-range request from a mid offset, to see where the body actually stops
            let url = with_param(&base_url, "pot", &pot_vid.po_token);
            let resp = http
                .get(&url)
                .header("User-Agent", YouTubeClient::WEB_USER_AGENT)
                .header("Origin", &origin)
                .header("Referer", format!("{origin}/"))
                .header("Range", format!("bytes=0-{}", cl - 1))
                .send()
                .await
                .unwrap();
            println!("  WEB_REMIX full-range request status={}", resp.status());
        }
        println!("WEB client skipped: SABR-only formats (no url/signatureCipher)");
    }
}
