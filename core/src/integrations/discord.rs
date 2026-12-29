// discord rich presence through the discord app's local socket, no login, and discord shows listening to on the profile while it runs

use serde_json::{json, Value};
use std::io::{Read, Write};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

// how long between tries to find the discord app when it isn't running
const RETRY: Duration = Duration::from_secs(15);

// one status as discord takes it, and images are links that discord fetches itself
#[derive(Clone, Debug, PartialEq)]
pub struct Activity {
    // 2 means listening to and 0 means playing
    pub kind: u8,
    pub details: Option<String>,
    pub state: Option<String>,
    pub large_image: Option<String>,
    pub large_text: Option<String>,
    pub small_image: Option<String>,
    pub small_text: Option<String>,
    pub start_ms: Option<i64>,
    pub end_ms: Option<i64>,
    pub buttons: Vec<(String, String)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiscordStatus {
    Off,
    Looking,
    Connected,
}

enum Msg {
    Set(Option<Activity>),
    ClientId(String),
    Enabled(bool),
    Reconnect,
}

// the handle the app keeps, the socket lives on its own thread so a slow discord never holds up anything else
pub struct Discord {
    tx: Sender<Msg>,
    status: Arc<AtomicU8>,
    last_error: Arc<Mutex<Option<String>>>,
}

impl Discord {
    pub fn start(client_id: String) -> Self {
        let (tx, rx) = mpsc::channel();
        let status = Arc::new(AtomicU8::new(0));
        let last_error = Arc::new(Mutex::new(None));
        let shared = status.clone();
        let err_shared = last_error.clone();
        let _ = std::thread::Builder::new()
            .name("natki-discord".into())
            .spawn(move || run(rx, client_id, shared, err_shared));
        Self { tx, status, last_error }
    }

    // none clears the status
    pub fn set(&self, activity: Option<Activity>) {
        let _ = self.tx.send(Msg::Set(activity));
    }

    pub fn set_client_id(&self, id: String) {
        let _ = self.tx.send(Msg::ClientId(id));
    }

    pub fn set_enabled(&self, enabled: bool) {
        let _ = self.tx.send(Msg::Enabled(enabled));
    }

    pub fn reconnect(&self) {
        let _ = self.tx.send(Msg::Reconnect);
    }

    pub fn last_error(&self) -> Option<String> {
        self.last_error.lock().ok().and_then(|g| g.clone())
    }

    pub fn status(&self) -> DiscordStatus {
        match self.status.load(Ordering::Acquire) {
            2 => DiscordStatus::Connected,
            1 => DiscordStatus::Looking,
            _ => DiscordStatus::Off,
        }
    }
}

fn set_error(slot: &Arc<Mutex<Option<String>>>, msg: Option<String>) {
    if let Ok(mut g) = slot.lock() {
        *g = msg;
    }
}

pub fn extract_ipc_error(v: &Value) -> Option<String> {
    if v.get("evt").and_then(Value::as_str) != Some("ERROR") {
        return None;
    }
    let msg = v
        .pointer("/data/message")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let code = v.pointer("/data/code").and_then(Value::as_i64);
    match (msg, code) {
        (Some(m), Some(c)) => Some(format!("{m} ({c})")),
        (Some(m), None) => Some(m.to_string()),
        (None, Some(c)) => Some(format!("Discord IPC error ({c})")),
        (None, None) => Some("Discord returned an error.".into()),
    }
}

fn run(rx: Receiver<Msg>, mut client_id: String, status: Arc<AtomicU8>, last_error: Arc<Mutex<Option<String>>>) {
    let mut enabled = true;
    let mut wanted: Option<Activity> = None;
    let mut sent: Option<Option<Activity>> = None;
    let mut pipe: Option<Pipe> = None;
    let mut tried: Option<Instant> = None;
    loop {
        match rx.recv_timeout(Duration::from_secs(5)) {
            Ok(Msg::Set(a)) => wanted = a,
            Ok(Msg::ClientId(id)) => {
                if id != client_id {
                    client_id = id;
                    pipe = None;
                    sent = None;
                    tried = None;
                    set_error(&last_error, None);
                }
            }
            Ok(Msg::Enabled(on)) => {
                if on != enabled {
                    enabled = on;
                    if !enabled {
                        pipe = None;
                        sent = None;
                        set_error(&last_error, None);
                    } else {
                        tried = None;
                    }
                }
            }
            Ok(Msg::Reconnect) => {
                pipe = None;
                sent = None;
                tried = None;
                set_error(&last_error, None);
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        // only the newest wish matters
        while let Ok(m) = rx.try_recv() {
            match m {
                Msg::Set(a) => wanted = a,
                Msg::ClientId(id) => {
                    if id != client_id {
                        client_id = id;
                        pipe = None;
                        sent = None;
                        tried = None;
                        set_error(&last_error, None);
                    }
                }
                Msg::Enabled(on) => {
                    if on != enabled {
                        enabled = on;
                        if !enabled {
                            pipe = None;
                            sent = None;
                            set_error(&last_error, None);
                        } else {
                            tried = None;
                        }
                    }
                }
                Msg::Reconnect => {
                    pipe = None;
                    sent = None;
                    tried = None;
                    set_error(&last_error, None);
                }
            }
        }
        if !enabled || client_id.trim().is_empty() {
            status.store(0, Ordering::Release);
            pipe = None;
            sent = None;
            continue;
        }
        if pipe.is_none() {
            if tried.is_some_and(|t| t.elapsed() < RETRY) {
                continue;
            }
            tried = Some(Instant::now());
            status.store(1, Ordering::Release);
            match connect(&client_id) {
                Ok(p) => {
                    pipe = Some(p);
                    sent = None;
                    set_error(&last_error, None);
                }
                Err(err) => {
                    set_error(&last_error, err);
                    continue;
                }
            }
        }
        let Some(p) = pipe.as_mut() else { continue };
        status.store(2, Ordering::Release);
        if sent.as_ref() == Some(&wanted) {
            continue;
        }
        let payload = json!({
            "cmd": "SET_ACTIVITY",
            "args": { "pid": std::process::id(), "activity": wanted.as_ref().map(activity_json).unwrap_or(Value::Null) },
            "nonce": uuid::Uuid::new_v4().to_string(),
        });
        match p.send(1, &payload).and_then(|_| p.receive()) {
            Ok(resp) => {
                if let Some(err) = extract_ipc_error(&resp) {
                    set_error(&last_error, Some(err));
                } else {
                    set_error(&last_error, None);
                }
                sent = Some(wanted.clone());
            }
            Err(_) => {
                // discord went away, so the next pass looks for it again
                pipe = None;
                tried = None;
                status.store(1, Ordering::Release);
            }
        }
    }
}

fn activity_json(a: &Activity) -> Value {
    let mut v = json!({ "type": a.kind, "instance": false });
    if let Some(d) = &a.details {
        v["details"] = json!(d);
    }
    if let Some(s) = &a.state {
        v["state"] = json!(s);
    }
    if a.start_ms.is_some() || a.end_ms.is_some() {
        let mut t = json!({});
        if let Some(s) = a.start_ms {
            t["start"] = json!(s);
        }
        if let Some(e) = a.end_ms {
            t["end"] = json!(e);
        }
        v["timestamps"] = t;
    }
    if let Some(large) = &a.large_image {
        let mut assets = json!({ "large_image": large });
        if let Some(t) = &a.large_text {
            assets["large_text"] = json!(t);
        }
        // discord only shows the small picture next to a big one
        if let Some(small) = &a.small_image {
            assets["small_image"] = json!(small);
            if let Some(t) = &a.small_text {
                assets["small_text"] = json!(t);
            }
        }
        v["assets"] = assets;
    }
    if !a.buttons.is_empty() {
        v["buttons"] = Value::Array(a.buttons.iter().take(2).map(|(label, url)| json!({ "label": label, "url": url })).collect());
    }
    v
}

// discord's lines, empty ones are left off, one letter is padded since discord turns those down, and long ones are cut at its limit
pub fn line(text: &str, max: usize) -> Option<String> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let count = text.chars().count();
    match count {
        0 => None,
        1 => Some(format!("{text}\u{2800}")),
        n if n > max => Some(format!("{}\u{2026}", text.chars().take(max - 1).collect::<String>().trim_end())),
        _ => Some(text),
    }
}

// fills the placeholders people can put in any line
pub fn fill(template: &str, title: &str, artist: &str, album: &str) -> String {
    template.replace("{name}", title).replace("{artist}", artist).replace("{album}", album).replace("{app}", "Natki")
}

#[cfg(unix)]
type Stream = std::os::unix::net::UnixStream;
#[cfg(windows)]
type Stream = std::fs::File;

struct Pipe {
    stream: Stream,
}

impl Pipe {
    fn send(&mut self, op: u32, payload: &Value) -> std::io::Result<()> {
        let body = payload.to_string().into_bytes();
        let mut frame = Vec::with_capacity(8 + body.len());
        frame.extend_from_slice(&op.to_le_bytes());
        frame.extend_from_slice(&(body.len() as u32).to_le_bytes());
        frame.extend_from_slice(&body);
        self.stream.write_all(&frame)?;
        self.stream.flush()
    }

    fn receive(&mut self) -> std::io::Result<Value> {
        let mut head = [0u8; 8];
        self.stream.read_exact(&mut head)?;
        let len = u32::from_le_bytes([head[4], head[5], head[6], head[7]]) as usize;
        if len > 1 << 20 {
            return Err(std::io::Error::other("discord sent too much"));
        }
        let mut body = vec![0u8; len];
        self.stream.read_exact(&mut body)?;
        Ok(serde_json::from_slice(&body).unwrap_or(Value::Null))
    }
}

// the discord app listens on discord-ipc-0 to 9, in the temp folder on mac and linux and as a named pipe on windows
fn connect(client_id: &str) -> Result<Pipe, Option<String>> {
    let mut last_err: Option<String> = None;
    for path in socket_paths() {
        let Some(stream) = open(&path) else { continue };
        let mut pipe = Pipe { stream };
        if let Err(e) = pipe.send(0, &json!({ "v": 1, "client_id": client_id })) {
            last_err = Some(format!("Couldn't talk to Discord ({e})."));
            continue;
        }
        match pipe.receive() {
            Ok(v) if v.get("evt").and_then(Value::as_str) == Some("READY") => return Ok(pipe),
            Ok(v) => {
                if let Some(err) = extract_ipc_error(&v) {
                    last_err = Some(err);
                } else {
                    last_err = Some("Discord rejected the Application ID.".into());
                }
            }
            Err(e) => {
                last_err = Some(format!("Discord handshake failed ({e})."));
            }
        }
    }
    Err(last_err)
}

#[cfg(unix)]
fn socket_paths() -> Vec<std::path::PathBuf> {
    let mut dirs: Vec<std::path::PathBuf> = Vec::new();
    for var in ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"] {
        if let Ok(v) = std::env::var(var) {
            let p = std::path::PathBuf::from(v);
            if !dirs.contains(&p) {
                dirs.push(p);
            }
        }
    }
    let tmp = std::path::PathBuf::from("/tmp");
    if !dirs.contains(&tmp) {
        dirs.push(tmp);
    }
    // flatpak, snap, and alternative discord clients keep their socket one folder down
    let subs = [
        "",
        "app/com.discordapp.Discord",
        "app/com.discordapp.DiscordCanary",
        "app/com.discordapp.DiscordPTB",
        "app/dev.vencord.Vesktop",
        "app/io.github.equicord.equibop",
        "app/com.legcord.Legcord",
        "app/xyz.armcord.ArmCord",
        "snap.discord",
        "snap.discord-canary",
        "snap.discord-ptb",
        ".flatpak/dev.vencord.Vesktop/xdg-run",
    ];
    let mut all = Vec::new();
    for d in dirs {
        for sub in subs {
            for i in 0..10 {
                let p = if sub.is_empty() {
                    d.join(format!("discord-ipc-{i}"))
                } else {
                    d.join(sub).join(format!("discord-ipc-{i}"))
                };
                if !all.contains(&p) {
                    all.push(p);
                }
            }
        }
    }
    all
}

#[cfg(windows)]
fn socket_paths() -> Vec<std::path::PathBuf> {
    (0..10).map(|i| std::path::PathBuf::from(format!(r"\\.\pipe\discord-ipc-{i}"))).collect()
}

#[cfg(unix)]
fn open(path: &std::path::Path) -> Option<Stream> {
    let s = std::os::unix::net::UnixStream::connect(path).ok()?;
    let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = s.set_write_timeout(Some(Duration::from_secs(5)));
    Some(s)
}

#[cfg(windows)]
fn open(path: &std::path::Path) -> Option<Stream> {
    std::fs::OpenOptions::new().read(true).write(true).open(path).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_follow_discords_rules() {
        assert_eq!(line("  ", 128), None);
        assert_eq!(line("a", 128).unwrap().chars().count(), 2);
        assert_eq!(line(&"x".repeat(200), 128).unwrap().chars().count(), 128);
        assert_eq!(fill("{artist} on {app}", "Song", "Someone", ""), "Someone on Natki");
    }

    #[test]
    fn extracts_ipc_errors_from_discord_responses() {
        assert_eq!(extract_ipc_error(&json!({ "evt": "READY" })), None);
        assert_eq!(
            extract_ipc_error(&json!({ "evt": "ERROR", "data": { "code": 4000, "message": "Invalid Client ID" } })).as_deref(),
            Some("Invalid Client ID (4000)")
        );
        assert_eq!(
            extract_ipc_error(&json!({ "evt": "ERROR", "data": { "message": "Rate limited" } })).as_deref(),
            Some("Rate limited")
        );
    }

    #[cfg(unix)]
    #[test]
    fn socket_paths_include_native_flatpak_and_vesktop_without_duplicates() {
        let paths = socket_paths();
        let unique: std::collections::HashSet<_> = paths.iter().collect();
        assert_eq!(paths.len(), unique.len());
        assert!(paths.iter().any(|p| p.ends_with("discord-ipc-0")));
        assert!(paths.iter().any(|p| p.ends_with("app/com.discordapp.Discord/discord-ipc-0")));
        assert!(paths.iter().any(|p| p.ends_with("app/dev.vencord.Vesktop/discord-ipc-0")));
    }
}
