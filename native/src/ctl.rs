//! Linux ricing CLI (`natki ctl`) and live JSON status bridge for Waybar, Quickshell, and Polybar.

use serde_json::json;
use std::io::{self, Write};
use std::sync::{mpsc, Arc, Condvar, Mutex};
use std::time::Duration;

#[derive(Clone, Debug, PartialEq)]
pub struct CtlSnapshot {
    pub status: String,
    pub playing: bool,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub id: String,
    pub cover: String,
    pub position: f64,
    pub duration: f64,
    pub percentage: u8,
    pub volume: f32,
    pub shuffle: bool,
    pub repeat: String,
    pub liked: bool,
    pub queue_len: usize,
    pub source: String,
    // Waybar custom module compatible fields
    pub text: String,
    pub tooltip: String,
    pub class: String,
}

impl Default for CtlSnapshot {
    fn default() -> Self {
        Self::stopped()
    }
}

impl CtlSnapshot {
    pub fn stopped() -> Self {
        Self {
            status: "Stopped".into(),
            playing: false,
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            id: String::new(),
            cover: String::new(),
            position: 0.0,
            duration: 0.0,
            percentage: 0,
            volume: 1.0,
            shuffle: false,
            repeat: "off".into(),
            liked: false,
            queue_len: 0,
            source: String::new(),
            text: String::new(),
            tooltip: "Natki stopped".into(),
            class: "stopped".into(),
        }
    }

    // fills Waybar text/tooltip/class/percentage consistently from raw playback fields
    pub fn finalize(mut self) -> Self {
        let pct = if self.duration > 0.0 {
            ((self.position / self.duration) * 100.0).clamp(0.0, 100.0).round() as u8
        } else {
            0
        };
        self.percentage = pct;
        if self.title.is_empty() {
            self.status = "Stopped".into();
            self.playing = false;
            self.text.clear();
            self.tooltip = "Natki stopped".into();
            self.class = "stopped".into();
        } else {
            self.status = if self.playing { "Playing" } else { "Paused" }.into();
            self.class = if self.playing { "playing" } else { "paused" }.into();
            self.text = if self.artist.is_empty() {
                self.title.clone()
            } else {
                format!("{} — {}", self.title, self.artist)
            };
            let pos = fmt_time(self.position);
            let dur = fmt_time(self.duration);
            self.tooltip = if self.album.is_empty() {
                format!("{}\n{} · {pos} / {dur}", self.text, self.status)
            } else {
                format!("{}\n{} · {} · {pos} / {dur}", self.text, self.album, self.status)
            };
        }
        self
    }

    // compares fields that matter to status bars so sub-second redraws do not spam stdout
    fn diff_key(&self) -> (String, String, String, i64, i64, i32, bool, String, bool, usize) {
        (
            self.status.clone(),
            self.id.clone(),
            self.title.clone(),
            self.position.floor() as i64,
            self.duration.floor() as i64,
            (self.volume * 100.0).round() as i32,
            self.shuffle,
            self.repeat.clone(),
            self.liked,
            self.queue_len,
        )
    }

    pub fn to_json_line(&self) -> String {
        json!({
            "status": self.status,
            "playing": self.playing,
            "title": self.title,
            "artist": self.artist,
            "album": self.album,
            "id": self.id,
            "cover": self.cover,
            "position": self.position,
            "duration": self.duration,
            "percentage": self.percentage,
            "volume": self.volume,
            "shuffle": self.shuffle,
            "repeat": self.repeat,
            "liked": self.liked,
            "queueLen": self.queue_len,
            "source": self.source,
            "text": self.text,
            "tooltip": self.tooltip,
            "class": self.class,
        })
        .to_string()
    }
}

fn fmt_time(secs: f64) -> String {
    let total = secs.max(0.0).floor() as u64;
    format!("{}:{:02}", total / 60, total % 60)
}

#[derive(Clone, Debug, PartialEq)]
pub enum VolumeArg {
    Set(f32),
    Delta(f32),
}

#[derive(Clone, Debug, PartialEq)]
pub enum SeekArg {
    Set(f64),
    Delta(f64),
}

#[derive(Clone, Debug, PartialEq)]
pub enum CtlCommand {
    PlayPause,
    Play,
    Pause,
    Next,
    Prev,
    Stop,
    Shuffle(Option<bool>),
    Repeat(Option<String>),
    Volume(VolumeArg),
    Seek(SeekArg),
    Like,
}

impl CtlCommand {
    pub fn parse(raw: &str) -> Result<Self, String> {
        let parts: Vec<&str> = raw.split_whitespace().collect();
        let Some(&verb) = parts.first() else {
            return Err("missing command".into());
        };
        let arg = parts.get(1).copied();
        match verb.to_ascii_lowercase().as_str() {
            "play-pause" | "toggle" => Ok(Self::PlayPause),
            "play" => Ok(Self::Play),
            "pause" => Ok(Self::Pause),
            "next" => Ok(Self::Next),
            "prev" | "previous" => Ok(Self::Prev),
            "stop" => Ok(Self::Stop),
            "like" => Ok(Self::Like),
            "shuffle" => match arg.map(|s| s.to_ascii_lowercase()).as_deref() {
                None | Some("toggle") => Ok(Self::Shuffle(None)),
                Some("on") | Some("true") | Some("1") => Ok(Self::Shuffle(Some(true))),
                Some("off") | Some("false") | Some("0") => Ok(Self::Shuffle(Some(false))),
                Some(other) => Err(format!("invalid shuffle value: {other}")),
            },
            "repeat" => match arg.map(|s| s.to_ascii_lowercase()).as_deref() {
                None | Some("cycle") | Some("toggle") => Ok(Self::Repeat(None)),
                Some(m @ ("off" | "all" | "one")) => Ok(Self::Repeat(Some(m.to_string()))),
                Some(other) => Err(format!("invalid repeat value: {other}")),
            },
            "volume" | "vol" => {
                let val = arg.ok_or_else(|| "volume requires a value (0-100, +N, -N)".to_string())?;
                Ok(Self::Volume(parse_volume_arg(val)?))
            }
            "seek" => {
                let val = arg.ok_or_else(|| "seek requires seconds (e.g. 42, +10, -5)".to_string())?;
                Ok(Self::Seek(parse_seek_arg(val)?))
            }
            other => Err(format!("unknown command: {other}")),
        }
    }
}

fn parse_volume_arg(raw: &str) -> Result<VolumeArg, String> {
    let trimmed = raw.trim().trim_end_matches('%');
    if trimmed.starts_with('+') || trimmed.starts_with('-') {
        let delta: f32 = trimmed.parse().map_err(|_| format!("invalid volume delta: {raw}"))?;
        let norm = if delta.abs() > 1.0 { delta / 100.0 } else { delta };
        Ok(VolumeArg::Delta(norm))
    } else {
        let v: f32 = trimmed.parse().map_err(|_| format!("invalid volume: {raw}"))?;
        let norm = if v > 1.0 { (v / 100.0).clamp(0.0, 1.0) } else { v.clamp(0.0, 1.0) };
        Ok(VolumeArg::Set(norm))
    }
}

fn parse_seek_arg(raw: &str) -> Result<SeekArg, String> {
    let trimmed = raw.trim().trim_end_matches('s');
    if trimmed.starts_with('+') || trimmed.starts_with('-') {
        let d: f64 = trimmed.parse().map_err(|_| format!("invalid seek delta: {raw}"))?;
        Ok(SeekArg::Delta(d))
    } else {
        let s: f64 = trimmed.parse().map_err(|_| format!("invalid seek position: {raw}"))?;
        Ok(SeekArg::Set(s.max(0.0)))
    }
}

struct BridgeState {
    gen: u64,
    snapshot: CtlSnapshot,
}

#[derive(Clone)]
pub struct CtlBridge {
    state: Arc<(Mutex<BridgeState>, Condvar)>,
    cmd_tx: mpsc::Sender<CtlCommand>,
    wake: Arc<Mutex<Option<Arc<dyn Fn() + Send + Sync>>>>,
}

impl CtlBridge {
    pub fn new() -> (Self, mpsc::Receiver<CtlCommand>) {
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let bridge = Self {
            state: Arc::new((
                Mutex::new(BridgeState {
                    gen: 0,
                    snapshot: CtlSnapshot::stopped(),
                }),
                Condvar::new(),
            )),
            cmd_tx,
            wake: Arc::new(Mutex::new(None)),
        };
        (bridge, cmd_rx)
    }

    pub fn set_wake(&self, wake: Arc<dyn Fn() + Send + Sync>) {
        if let Ok(mut slot) = self.wake.lock() {
            *slot = Some(wake);
        }
    }

    pub fn publish(&self, snap: CtlSnapshot) {
        let (lock, cvar) = &*self.state;
        if let Ok(mut guard) = lock.lock() {
            if guard.snapshot.diff_key() == snap.diff_key() {
                return;
            }
            guard.snapshot = snap;
            guard.gen = guard.gen.wrapping_add(1);
            cvar.notify_all();
        }
    }

    pub fn current(&self) -> (u64, CtlSnapshot) {
        let (lock, _) = &*self.state;
        match lock.lock() {
            Ok(guard) => (guard.gen, guard.snapshot.clone()),
            Err(_) => (0, CtlSnapshot::stopped()),
        }
    }

    pub fn wait_change(&self, last_gen: u64, timeout: Duration) -> (u64, CtlSnapshot) {
        let (lock, cvar) = &*self.state;
        let Ok(guard) = lock.lock() else {
            return (last_gen, CtlSnapshot::stopped());
        };
        if guard.gen != last_gen {
            return (guard.gen, guard.snapshot.clone());
        }
        let Ok((guard, _)) = cvar.wait_timeout(guard, timeout) else {
            return (last_gen, CtlSnapshot::stopped());
        };
        (guard.gen, guard.snapshot.clone())
    }

    pub fn send_command(&self, cmd: CtlCommand) -> bool {
        let sent = self.cmd_tx.send(cmd).is_ok();
        if sent {
            if let Ok(slot) = self.wake.lock() {
                if let Some(wake) = slot.as_ref() {
                    wake();
                }
            }
        }
        sent
    }
}

pub fn run_cli(args: &[String]) -> i32 {
    let dir = natki_core::profiles::base_dir();
    if args.is_empty() || matches!(args[0].as_str(), "-h" | "--help" | "help") {
        print_help();
        return 0;
    }

    let first = args[0].as_str();
    if first == "status" {
        let watch = args.iter().any(|a| a == "--watch" || a == "-w");
        let strict = args.iter().any(|a| a == "--strict");
        if watch {
            let mut last_line = String::new();
            loop {
                let res = crate::instance::ctl_watch(&dir, |line| {
                    if line != last_line {
                        last_line = line.to_string();
                        let mut out = io::stdout().lock();
                        if writeln!(out, "{line}").is_err() || out.flush().is_err() {
                            return false;
                        }
                    }
                    true
                });
                if res.is_err() {
                    let stopped = CtlSnapshot::stopped().to_json_line();
                    if stopped != last_line {
                        last_line = stopped.clone();
                        let mut out = io::stdout().lock();
                        if writeln!(out, "{stopped}").is_err() || out.flush().is_err() {
                            return 0;
                        }
                    }
                    std::thread::sleep(Duration::from_secs(1));
                } else {
                    break;
                }
            }
            return 0;
        }
        match crate::instance::ctl_request(&dir, "status") {
            Ok(line) => {
                println!("{line}");
                0
            }
            Err(err) => {
                if strict {
                    eprintln!("{err}");
                    1
                } else {
                    println!("{}", CtlSnapshot::stopped().to_json_line());
                    0
                }
            }
        }
    } else {
        let joined = args.join(" ");
        if let Err(err) = CtlCommand::parse(&joined) {
            eprintln!("error: {err}");
            print_help();
            return 2;
        }
        match crate::instance::ctl_request(&dir, &format!("cmd {joined}")) {
            Ok(reply) => {
                println!("{reply}");
                0
            }
            Err(err) => {
                eprintln!("{err}");
                1
            }
        }
    }
}

fn print_help() {
    println!(
        "Usage: natki ctl <command>\n\
         \n\
         Commands:\n\
           status [--watch] [--strict]  Print playback state as Waybar-compatible JSON\n\
           play-pause | toggle          Toggle playback\n\
           play | pause | stop          Control playback\n\
           next | prev                  Skip track\n\
           shuffle [on|off]             Toggle or set shuffle\n\
           repeat [off|all|one]         Cycle or set repeat mode\n\
           volume <0-100|+N|-N>         Set or adjust volume\n\
           seek <sec|+N|-N>             Seek to position or adjust by seconds\n\
           like                         Toggle like on current song"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ctl_commands_and_relative_values() {
        assert_eq!(CtlCommand::parse("toggle").unwrap(), CtlCommand::PlayPause);
        assert_eq!(CtlCommand::parse("shuffle on").unwrap(), CtlCommand::Shuffle(Some(true)));
        assert_eq!(CtlCommand::parse("repeat one").unwrap(), CtlCommand::Repeat(Some("one".into())));
        assert_eq!(CtlCommand::parse("volume 65").unwrap(), CtlCommand::Volume(VolumeArg::Set(0.65)));
        assert_eq!(CtlCommand::parse("volume -10%").unwrap(), CtlCommand::Volume(VolumeArg::Delta(-0.10)));
        assert_eq!(CtlCommand::parse("seek +15s").unwrap(), CtlCommand::Seek(SeekArg::Delta(15.0)));
        assert!(CtlCommand::parse("bogus").is_err());
    }

    #[test]
    fn waybar_json_fields_and_bridge_notifications() {
        let mut s = CtlSnapshot::stopped();
        s.title = "Midnight".into();
        s.artist = "M83".into();
        s.playing = true;
        s.position = 60.0;
        s.duration = 240.0;
        let s = s.finalize();
        assert_eq!(s.status, "Playing");
        assert_eq!(s.class, "playing");
        assert_eq!(s.percentage, 25);
        assert_eq!(s.text, "Midnight — M83");

        let (bridge, _rx) = CtlBridge::new();
        let (g0, _) = bridge.current();
        bridge.publish(s.clone());
        let (g1, got) = bridge.current();
        assert_ne!(g0, g1);
        assert_eq!(got.title, "Midnight");

        // sub-second change keeps generation steady to avoid Waybar spam
        let mut same_sec = s.clone();
        same_sec.position = 60.4;
        bridge.publish(same_sec);
        assert_eq!(bridge.current().0, g1);
    }
}
