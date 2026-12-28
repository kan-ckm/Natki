// Shared short-lived WebView login subprocess scaffold used by Spotify, Apple Music, and YouTube Music sign-in.

#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub(crate) mod desktop {
    use serde_json::Value;
    use std::fs;
    use std::path::Path;
    use std::time::Duration;
    use tao::dpi::LogicalSize;
    use tao::event::{Event, WindowEvent};
    use tao::event_loop::{ControlFlow, EventLoopBuilder};
    use tao::window::WindowBuilder;
    use wry::{NewWindowResponse, WebContext, WebView, WebViewBuilder};

    #[derive(Debug)]
    enum WebEvent {
        Ipc(String),
        Tick,
    }

    pub(crate) struct WebviewLoginSpec {
        pub title: &'static str,
        pub log_name: &'static str,
        pub session_key: &'static str,
        pub temp_prefix: &'static str,
        pub start_url: &'static str,
        pub hook_js: &'static str,
        pub user_agent: Option<&'static str>,
        pub allow_popup: Option<fn(&str) -> bool>,
    }

    pub(crate) fn clear_webview_session(data_dir: &Path, service_key: &str) {
        let dir = data_dir.join("webview_sessions").join(service_key);
        let _ = fs::remove_dir_all(dir);
    }

    pub(crate) fn write_handoff(path: &str, capture: &Value) {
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

    pub(crate) fn run_webview_login<S, FIpc, FTick>(
        handoff_path: &str,
        spec: WebviewLoginSpec,
        mut state: S,
        mut on_ipc: FIpc,
        mut on_tick: FTick,
    ) where
        S: 'static,
        FIpc: FnMut(&mut S, &WebView, &str) -> Option<Value> + 'static,
        FTick: FnMut(&mut S, &WebView) -> Option<Value> + 'static,
    {
        let event_loop = EventLoopBuilder::<WebEvent>::with_user_event().build();
        let proxy = event_loop.create_proxy();

        let window = match WindowBuilder::new()
            .with_title(spec.title)
            .with_inner_size(LogicalSize::new(520.0, 760.0))
            .build(&event_loop)
        {
            Ok(w) => w,
            Err(e) => {
                eprintln!("{} webview window failed: {e}", spec.log_name);
                return;
            }
        };

        let persistent_dir = natki_core::profiles::active_data_dir()
            .join("webview_sessions")
            .join(spec.session_key);
        let (web_data_dir, is_temp) = if fs::create_dir_all(&persistent_dir).is_ok() {
            (persistent_dir, false)
        } else {
            let tmp = std::env::temp_dir().join(format!("{}-{}", spec.temp_prefix, std::process::id()));
            let _ = fs::remove_dir_all(&tmp);
            let _ = fs::create_dir_all(&tmp);
            (tmp, true)
        };
        let mut web_context = WebContext::new(Some(web_data_dir.clone()));

        let ipc_proxy = proxy.clone();
        let mut builder = WebViewBuilder::new_with_web_context(&mut web_context)
            .with_url(spec.start_url)
            .with_initialization_script(spec.hook_js)
            .with_ipc_handler(move |req| {
                let _ = ipc_proxy.send_event(WebEvent::Ipc(req.body().to_string()));
            });
        if let Some(ua) = spec.user_agent {
            builder = builder.with_user_agent(ua);
        }
        if let Some(allow_popup) = spec.allow_popup {
            builder = builder.with_new_window_req_handler(move |url, _features| {
                if allow_popup(&url) {
                    NewWindowResponse::Allow
                } else {
                    NewWindowResponse::Deny
                }
            });
        }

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
                eprintln!("{} webview init failed: {e}", spec.log_name);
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
        let mut finished = false;

        event_loop.run(move |event, _, control_flow| {
            let _keep_ctx = &web_context;
            *control_flow = ControlFlow::Wait;
            match event {
                Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                    if is_temp {
                        let _ = fs::remove_dir_all(&web_data_dir);
                    }
                    *control_flow = ControlFlow::Exit;
                }
                Event::UserEvent(WebEvent::Ipc(msg)) => {
                    if !finished {
                        if let Some(capture) = on_ipc(&mut state, &webview, &msg) {
                            finished = true;
                            write_handoff(&out_path, &capture);
                            if is_temp {
                                let _ = fs::remove_dir_all(&web_data_dir);
                            }
                            *control_flow = ControlFlow::Exit;
                        }
                    }
                }
                Event::UserEvent(WebEvent::Tick) => {
                    if finished {
                        if is_temp {
                            let _ = fs::remove_dir_all(&web_data_dir);
                        }
                        *control_flow = ControlFlow::Exit;
                        return;
                    }
                    if let Some(capture) = on_tick(&mut state, &webview) {
                        finished = true;
                        write_handoff(&out_path, &capture);
                        if is_temp {
                            let _ = fs::remove_dir_all(&web_data_dir);
                        }
                        *control_flow = ControlFlow::Exit;
                    }
                }
                _ => {}
            }
        });
    }
}
