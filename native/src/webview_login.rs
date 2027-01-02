// the short-lived window someone signs in to Spotify, Apple Music or YouTube Music in, run as
// `natki --spotify-login <handoff_json_path>`. it exits once the session is caught, so the main app never loads GTK/WebKitGTK
// what happens on the page is in natki_core::integrations::sign_in, shared with the phone

use natki_core::integrations::sign_in::Service;

pub(crate) fn flag(service: Service) -> &'static str {
    match service {
        Service::Spotify => "--spotify-login",
        Service::AppleMusic => "--apple-music-login",
        Service::YouTubeMusic => "--ytmusic-login",
    }
}

pub fn service_for(arg: &str) -> Option<Service> {
    [Service::Spotify, Service::AppleMusic, Service::YouTubeMusic].into_iter().find(|service| flag(*service) == arg)
}

pub use desktop::run_cli;

pub(crate) mod desktop {
    use natki_core::integrations::sign_in::{Service, SignIn, Step};
    use natki_core::youtube::client::YouTubeClient;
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

    // the folder a service's window keeps its cookies in
    pub(crate) fn session_key(service: Service) -> &'static str {
        match service {
            Service::Spotify => "spotify",
            Service::AppleMusic => "apple_music",
            Service::YouTubeMusic => "ytmusic",
        }
    }

    fn title(service: Service) -> &'static str {
        match service {
            Service::Spotify => "Sign in to Spotify — Natki",
            Service::AppleMusic => "Sign in to Apple Music — Natki",
            Service::YouTubeMusic => "Sign in to YouTube Music — Natki",
        }
    }

    // the page's own cookies, which the web view writes down unsealed. every sign-in starts fresh, so none are kept once it's over
    pub(crate) fn clear_webview_session(data_dir: &Path, service: Service) {
        let dir = data_dir.join("webview_sessions").join(session_key(service));
        let _ = fs::remove_dir_all(dir);
    }

    // what a sign-in that was cut short, or an older version, left behind
    pub(crate) fn clear_all_webview_sessions(data_dir: &Path) {
        let _ = fs::remove_dir_all(data_dir.join("webview_sessions"));
    }

    pub(crate) fn write_handoff(path: &str, capture: &Value) {
        let p = Path::new(path);
        let _ = natki_core::storage::write_json(p, capture, natki_core::storage::WriteOptions::PRIVATE);
    }

    fn cookies_of(webview: &WebView, urls: &[&str]) -> Vec<(String, String)> {
        let of = |url: &&str| webview.cookies_for_url(url).unwrap_or_default();
        urls.iter().flat_map(of).map(|c| (c.name().to_string(), c.value().to_string())).collect()
    }

    pub fn run_cli(service: Service, handoff_path: &str) {
        let log_name = session_key(service);
        let mut sign_in = SignIn::new(service);
        let event_loop = EventLoopBuilder::<WebEvent>::with_user_event().build();
        let proxy = event_loop.create_proxy();

        let window = match WindowBuilder::new()
            .with_title(title(service))
            .with_inner_size(LogicalSize::new(520.0, 760.0))
            .build(&event_loop)
        {
            Ok(w) => w,
            Err(e) => {
                eprintln!("{} webview window failed: {e}", log_name);
                return;
            }
        };

        let persistent_dir = natki_core::profiles::active_data_dir()
            .join("webview_sessions")
            .join(log_name);
        let (web_data_dir, is_temp) = if fs::create_dir_all(&persistent_dir).is_ok() {
            (persistent_dir, false)
        } else {
            let tmp = std::env::temp_dir().join(format!("natki-{log_name}-wv-{}", std::process::id()));
            let _ = fs::remove_dir_all(&tmp);
            let _ = fs::create_dir_all(&tmp);
            (tmp, true)
        };
        let mut web_context = WebContext::new(Some(web_data_dir.clone()));

        let ipc_proxy = proxy.clone();
        let mut builder = WebViewBuilder::new_with_web_context(&mut web_context)
            .with_url(service.start_url())
            .with_initialization_script(service.script())
            .with_ipc_handler(move |req| {
                let _ = ipc_proxy.send_event(WebEvent::Ipc(req.body().to_string()));
            });
        // google turns away browsers it doesn't know
        if service == Service::YouTubeMusic {
            builder = builder.with_user_agent(YouTubeClient::WEB_USER_AGENT);
        }
        if service != Service::Spotify {
            builder = builder.with_new_window_req_handler(move |url, _features| {
                if service.allows_popup(&url) {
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
                eprintln!("{} webview init failed: {e}", log_name);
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

        event_loop.run(move |event, _, control_flow| {
            let _keep_ctx = &web_context;
            *control_flow = ControlFlow::Wait;
            let is_over = match event {
                Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => true,
                Event::UserEvent(WebEvent::Ipc(msg)) => {
                    sign_in.heard(&msg);
                    false
                }
                Event::UserEvent(WebEvent::Tick) => match sign_in.look("", &cookies_of(&webview, sign_in.cookies_wanted())) {
                    Step::Wait => false,
                    Step::Open(url) => {
                        let _ = webview.load_url(url);
                        false
                    }
                    Step::Done => {
                        if let Ok(capture) = serde_json::to_value(sign_in.capture()) {
                            write_handoff(&out_path, &capture);
                        }
                        true
                    }
                },
                _ => false,
            };
            if is_over {
                if is_temp {
                    let _ = fs::remove_dir_all(&web_data_dir);
                }
                *control_flow = ControlFlow::Exit;
            }
        });
    }
}
