// spotify's player in a window nobody sees, for a new token once the old one ran out. run as `natki --spotify-renew <handoff_json_path>`
// with the cookie on stdin, and over within seconds. nothing of it is written to disk but the tokens, for the app to pick up
// what is listened for is in natki_core::integrations::sign_in, shared with the phone

use crate::webview_login::desktop::write_handoff;
use natki_core::integrations::sign_in::{Renewal, Renewed, Service};
use natki_core::integrations::spotify::{new_playlist_id, OpenPlayerFn, WebSessionCapture};
use serde_json::{json, Value};
use std::io::Read;
use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;
use tao::dpi::LogicalSize;
use tao::event::Event;
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::window::WindowBuilder;
use tokio::io::AsyncWriteExt;
use wry::cookie::Cookie;
use wry::WebViewBuilder;

pub const RENEW_FLAG: &str = "--spotify-renew";

enum WebEvent {
    Ipc(String),
    Tick,
}

pub fn run_cli(out_path: &str) {
    if let Err(why) = show(out_path) {
        write_handoff(out_path, &json!({ "error": why }));
    }
}

fn show(out_path: &str) -> Result<(), String> {
    let mut sp_dc = String::new();
    std::io::stdin().read_to_string(&mut sp_dc).map_err(|e| e.to_string())?;
    let cookie = Cookie::parse(Renewal::cookie(sp_dc.trim())).map_err(|e| e.to_string())?;

    let event_loop = EventLoopBuilder::<WebEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    let window = WindowBuilder::new()
        .with_title("Natki")
        .with_inner_size(LogicalSize::new(1024.0, 720.0))
        .with_visible(false)
        .with_decorations(false)
        .build(&event_loop)
        .map_err(|e| e.to_string())?;
    let ipc_proxy = proxy.clone();
    let builder = WebViewBuilder::new().with_incognito(true).with_initialization_script(Service::Spotify.script()).with_ipc_handler(move |req| {
        let _ = ipc_proxy.send_event(WebEvent::Ipc(req.body().to_string()));
    });
    #[cfg(target_os = "linux")]
    let webview = {
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        builder.build_gtk(window.default_vbox().ok_or("Missing GTK vbox")?)
    };
    #[cfg(not(target_os = "linux"))]
    let webview = builder.build(&window);
    let webview = webview.map_err(|e| e.to_string())?;
    webview.set_cookie(&cookie).map_err(|e| e.to_string())?;
    webview.load_url(Renewal::URL).map_err(|e| e.to_string())?;

    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_millis(500));
        if proxy.send_event(WebEvent::Tick).is_err() {
            break;
        }
    });
    let out_path = out_path.to_string();
    let mut renewal = Renewal::default();
    event_loop.run(move |event, _, control_flow| {
        let _keep = (&window, &webview);
        *control_flow = ControlFlow::Wait;
        match event {
            Event::UserEvent(WebEvent::Ipc(message)) => renewal.heard(&message),
            Event::UserEvent(WebEvent::Tick) => {
                let Some(end) = renewal.look() else { return };
                let said = match end {
                    Ok(Renewed::Session(session)) => json!({ "session": session }),
                    Ok(Renewed::SignedOut) => json!({ "signedOut": true }),
                    Err(why) => json!({ "error": why }),
                };
                write_handoff(&out_path, &said);
                *control_flow = ControlFlow::Exit;
            }
            _ => {}
        }
    });
}

pub(crate) fn opener() -> OpenPlayerFn {
    Arc::new(|sp_dc| {
        Box::pin(async move {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let end = renew(&exe, &sp_dc).await;
            crate::diag::log(&match &end {
                Ok(Renewed::Session(_)) => "[spotify] new token".to_string(),
                Ok(Renewed::SignedOut) => "[spotify] the sign-in is over".to_string(),
                Err(why) => format!("[spotify] no new token: {why}"),
            });
            end
        })
    })
}

async fn renew(exe: &Path, sp_dc: &str) -> Result<Renewed, String> {
    let handoff = std::env::temp_dir().join(format!("natki-renew-{}.json", new_playlist_id()));
    let mut child = tokio::process::Command::new(exe)
        .arg(RENEW_FLAG)
        .arg(&handoff)
        .stdin(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| e.to_string())?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(sp_dc.as_bytes()).await.map_err(|e| e.to_string())?;
    }
    let waited = tokio::time::timeout(Duration::from_secs(40), child.wait()).await;
    let raw = tokio::fs::read_to_string(&handoff).await;
    let _ = tokio::fs::remove_file(&handoff).await;
    waited.map_err(|_| "the window took too long")?.map_err(|e| e.to_string())?;
    read(&raw.map_err(|_| "the window closed early")?)
}

fn read(raw: &str) -> Result<Renewed, String> {
    let mut said: Value = serde_json::from_str(raw).map_err(|e| e.to_string())?;
    if said["signedOut"] == true {
        return Ok(Renewed::SignedOut);
    }
    let session = serde_json::from_value::<WebSessionCapture>(said["session"].take()).ok().filter(|s| s.access_token.is_some());
    session.map(|s| Renewed::Session(Box::new(s))).ok_or_else(|| said["error"].as_str().unwrap_or("no token").to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_window_says_is_read_back() {
        assert!(matches!(read(r#"{"signedOut":true}"#), Ok(Renewed::SignedOut)));
        assert!(matches!(read(r#"{"session":{"accessToken":"t"}}"#), Ok(Renewed::Session(s)) if s.access_token.as_deref() == Some("t")));
        assert_eq!(read(r#"{"error":"no page"}"#).err().as_deref(), Some("no page"));
        assert!(read("{}").is_err());
    }

    // needs a display and a built natki. spotify has never seen this cookie, so its player says that nobody is signed in
    #[tokio::test]
    #[ignore]
    async fn live_an_unknown_cookie_is_told_apart_from_no_answer() {
        let exe = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/debug/natki-native");
        let end = renew(&exe, &"x".repeat(40)).await;
        assert!(matches!(end, Ok(Renewed::SignedOut)), "{:?}", end.err());
    }
}
