// the linux media controls over d-bus, so the desktop's media widget, media keys and other apps can see and steer playback

use std::collections::HashMap;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Instant;

use tokio::sync::{mpsc, watch};
use zbus::fdo;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{ObjectPath, OwnedValue, Str, Value};

use super::{estimated_position_secs, MprisCommand, MprisLoop, MprisPlayback, MprisSnapshot, MprisTrack};

const MPRIS_BUS_NAME: &str = "org.mpris.MediaPlayer2.natki";
const MPRIS_OBJECT_PATH: &str = "/org/mpris/MediaPlayer2";
const TRACK_PATH_PREFIX: &str = "/org/natki/Natki/track/";

impl MprisPlayback {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Playing => "Playing",
            Self::Paused => "Paused",
            Self::Stopped => "Stopped",
        }
    }
}

impl MprisLoop {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Track => "Track",
        }
    }

    pub fn parse(value: &str) -> Result<Self, fdo::Error> {
        match value {
            "None" => Ok(Self::None),
            "Track" => Ok(Self::Track),
            "Playlist" => Err(fdo::Error::NotSupported(
                "playlist loop is not supported".into(),
            )),
            _ => Err(fdo::Error::InvalidArgs(format!(
                "invalid loop status: {value}"
            ))),
        }
    }
}

pub struct MprisService {
    cmd_rx: mpsc::UnboundedReceiver<MprisCommand>,
    state_tx: Option<watch::Sender<MprisSnapshot>>,
    thread: Option<JoinHandle<()>>,
}

impl MprisService {
    pub fn start(wake: Arc<dyn Fn() + Send + Sync>) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
        let (state_tx, state_rx) = watch::channel(MprisSnapshot::default());
        let thread = std::thread::Builder::new()
            .name("natki-mpris".into())
            .spawn(move || {
                let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                else {
                    return;
                };
                rt.block_on(run_mpris(cmd_tx, state_rx, wake));
            })
            .ok();
        Self {
            cmd_rx,
            state_tx: Some(state_tx),
            thread,
        }
    }

    pub fn poll_commands(&mut self) -> impl Iterator<Item = MprisCommand> + '_ {
        std::iter::from_fn(move || self.cmd_rx.try_recv().ok())
    }

    pub fn publish(&self, snapshot: MprisSnapshot) {
        if let Some(tx) = &self.state_tx {
            let _ = tx.send(snapshot);
        }
    }
}

impl Drop for MprisService {
    fn drop(&mut self) {
        // drop the watch sender first so the background loop exits promptly before join
        self.state_tx.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[derive(Clone)]
struct RootInterface {
    cmd_tx: mpsc::UnboundedSender<MprisCommand>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl RootInterface {
    fn send(&self, cmd: MprisCommand) {
        if self.cmd_tx.send(cmd).is_ok() {
            (self.wake)();
        }
    }
}

#[zbus::interface(name = "org.mpris.MediaPlayer2")]
impl RootInterface {
    async fn raise(&self) {
        self.send(MprisCommand::Raise);
    }

    async fn quit(&self) {
        self.send(MprisCommand::Quit);
    }

    #[zbus(property(emits_changed_signal = "const"))]
    async fn can_quit(&self) -> bool {
        true
    }

    #[zbus(property(emits_changed_signal = "const"))]
    async fn fullscreen(&self) -> bool {
        false
    }

    #[zbus(property(emits_changed_signal = "const"))]
    async fn can_set_fullscreen(&self) -> bool {
        false
    }

    #[zbus(property(emits_changed_signal = "const"))]
    async fn can_raise(&self) -> bool {
        true
    }

    #[zbus(property(emits_changed_signal = "const"))]
    async fn has_track_list(&self) -> bool {
        false
    }

    #[zbus(property(emits_changed_signal = "const"))]
    async fn identity(&self) -> &'static str {
        "Natki"
    }

    #[zbus(property(emits_changed_signal = "const"))]
    async fn desktop_entry(&self) -> &'static str {
        "natki"
    }

    #[zbus(property(emits_changed_signal = "const"))]
    async fn supported_uri_schemes(&self) -> Vec<String> {
        Vec::new()
    }

    #[zbus(property(emits_changed_signal = "const"))]
    async fn supported_mime_types(&self) -> Vec<String> {
        Vec::new()
    }
}

#[derive(Clone)]
struct PlayerInterface {
    snapshot: MprisSnapshot,
    cmd_tx: mpsc::UnboundedSender<MprisCommand>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl PlayerInterface {
    fn send(&self, cmd: MprisCommand) {
        if self.cmd_tx.send(cmd).is_ok() {
            (self.wake)();
        }
    }
}

#[zbus::interface(name = "org.mpris.MediaPlayer2.Player")]
impl PlayerInterface {
    async fn next(&self) {
        if self.snapshot.can_control && self.snapshot.can_next {
            self.send(MprisCommand::Next);
        }
    }

    async fn previous(&self) {
        if self.snapshot.can_control && self.snapshot.can_prev {
            self.send(MprisCommand::Previous);
        }
    }

    async fn pause(&self) {
        if self.snapshot.can_control && self.snapshot.can_pause {
            self.send(MprisCommand::Pause);
        }
    }

    async fn play_pause(&self) {
        if self.snapshot.can_control && (self.snapshot.can_play || self.snapshot.can_pause) {
            self.send(MprisCommand::PlayPause);
        }
    }

    async fn stop(&self) {
        if self.snapshot.can_control {
            self.send(MprisCommand::Stop);
        }
    }

    async fn play(&self) {
        if self.snapshot.can_control && self.snapshot.can_play {
            self.send(MprisCommand::Play);
        }
    }

    async fn seek(&self, offset: i64) {
        if self.snapshot.can_control && self.snapshot.can_seek {
            self.send(MprisCommand::SeekOffset(micros_to_secs(offset)));
        }
    }

    async fn set_position(&self, track_id: ObjectPath<'_>, position: i64) {
        if !self.snapshot.can_control || !self.snapshot.can_seek || position < 0 {
            return;
        }
        let Some(track) = &self.snapshot.track else {
            return;
        };
        if track_id.as_str() != track_object_path(&track.id) {
            return;
        }
        if let Some(len_secs) = track.duration_secs {
            if position > secs_to_micros(len_secs) {
                return;
            }
        }
        self.send(MprisCommand::SeekTo(micros_to_secs(position)));
    }

    async fn open_uri(&self, _uri: &str) -> fdo::Result<()> {
        Err(fdo::Error::NotSupported(
            "opening external URIs is not supported".into(),
        ))
    }

    #[zbus(signal)]
    async fn seeked(emitter: &SignalEmitter<'_>, position: i64) -> zbus::Result<()>;

    #[zbus(property)]
    async fn playback_status(&self) -> &'static str {
        self.snapshot.playback.as_str()
    }

    #[zbus(property)]
    async fn loop_status(&self) -> &'static str {
        self.snapshot.loop_mode.as_str()
    }

    #[zbus(property)]
    async fn set_loop_status(&mut self, value: &str) -> fdo::Result<()> {
        if !self.snapshot.can_control {
            return Err(fdo::Error::NotSupported(
                "player control is currently locked".into(),
            ));
        }
        let mode = MprisLoop::parse(value)?;
        self.snapshot.loop_mode = mode;
        self.send(MprisCommand::SetLoop(mode));
        Ok(())
    }

    #[zbus(property)]
    async fn rate(&self) -> f64 {
        1.0
    }

    #[zbus(property)]
    async fn set_rate(&self, value: f64) -> fdo::Result<()> {
        if (value - 1.0).abs() > f64::EPSILON {
            return Err(fdo::Error::InvalidArgs(
                "variable playback rate is not supported".into(),
            ));
        }
        Ok(())
    }

    #[zbus(property)]
    async fn shuffle(&self) -> bool {
        self.snapshot.shuffle
    }

    #[zbus(property)]
    async fn set_shuffle(&mut self, value: bool) -> fdo::Result<()> {
        if !self.snapshot.can_control {
            return Err(fdo::Error::NotSupported(
                "player control is currently locked".into(),
            ));
        }
        self.snapshot.shuffle = value;
        self.send(MprisCommand::SetShuffle(value));
        Ok(())
    }

    #[zbus(property)]
    async fn metadata(&self) -> HashMap<String, OwnedValue> {
        self.snapshot
            .track
            .as_ref()
            .map(build_metadata)
            .unwrap_or_default()
    }

    #[zbus(property)]
    async fn volume(&self) -> f64 {
        self.snapshot.volume
    }

    #[zbus(property)]
    async fn set_volume(&mut self, value: f64) -> fdo::Result<()> {
        if !self.snapshot.can_control {
            return Err(fdo::Error::NotSupported(
                "player control is currently locked".into(),
            ));
        }
        if !value.is_finite() {
            return Err(fdo::Error::InvalidArgs("volume must be finite".into()));
        }
        let clamped = value.clamp(0.0, 1.0);
        self.snapshot.volume = clamped;
        self.send(MprisCommand::SetVolume(clamped));
        Ok(())
    }

    #[zbus(property(emits_changed_signal = "false"))]
    async fn position(&self) -> i64 {
        secs_to_micros(estimated_position_secs(&self.snapshot, Instant::now()))
    }

    #[zbus(property(emits_changed_signal = "const"))]
    async fn minimum_rate(&self) -> f64 {
        1.0
    }

    #[zbus(property(emits_changed_signal = "const"))]
    async fn maximum_rate(&self) -> f64 {
        1.0
    }

    #[zbus(property)]
    async fn can_go_next(&self) -> bool {
        self.snapshot.can_next
    }

    #[zbus(property)]
    async fn can_go_previous(&self) -> bool {
        self.snapshot.can_prev
    }

    #[zbus(property)]
    async fn can_play(&self) -> bool {
        self.snapshot.can_play
    }

    #[zbus(property)]
    async fn can_pause(&self) -> bool {
        self.snapshot.can_pause
    }

    #[zbus(property)]
    async fn can_seek(&self) -> bool {
        self.snapshot.can_seek
    }

    #[zbus(property)]
    async fn can_control(&self) -> bool {
        self.snapshot.can_control
    }
}

async fn run_mpris(
    cmd_tx: mpsc::UnboundedSender<MprisCommand>,
    mut state_rx: watch::Receiver<MprisSnapshot>,
    wake: Arc<dyn Fn() + Send + Sync>,
) {
    let initial = state_rx.borrow_and_update().clone();
    let root = RootInterface {
        cmd_tx: cmd_tx.clone(),
        wake: wake.clone(),
    };
    let player = PlayerInterface {
        snapshot: initial,
        cmd_tx,
        wake,
    };
    let Some(conn) = connect_mpris(root, player).await else {
        return;
    };
    let Ok(iface_ref) = conn
        .object_server()
        .interface::<_, PlayerInterface>(MPRIS_OBJECT_PATH)
        .await
    else {
        return;
    };

    while state_rx.changed().await.is_ok() {
        let next = state_rx.borrow_and_update().clone();
        emit_changes(&iface_ref, &next).await;
    }
}

async fn connect_mpris(root: RootInterface, player: PlayerInterface) -> Option<zbus::Connection> {
    if let Ok(conn) = build_connection(MPRIS_BUS_NAME, root.clone(), player.clone()).await {
        return Some(conn);
    }
    // fall back to an instance-qualified name when another natki process owns the primary one
    let fallback_name = format!("{MPRIS_BUS_NAME}.instance{}", std::process::id());
    build_connection(&fallback_name, root, player).await.ok()
}

async fn build_connection(
    name: &str,
    root: RootInterface,
    player: PlayerInterface,
) -> zbus::Result<zbus::Connection> {
    zbus::conn::Builder::session()?.name(name)?.serve_at(MPRIS_OBJECT_PATH, root)?.serve_at(MPRIS_OBJECT_PATH, player)?.build().await
}

async fn emit_changes(
    iface_ref: &zbus::object_server::InterfaceRef<PlayerInterface>,
    next: &MprisSnapshot,
) {
    let sig = iface_ref.signal_emitter();
    let mut iface = iface_ref.get_mut().await;
    let prev = iface.snapshot.clone();
    iface.snapshot = next.clone();

    if prev.playback != next.playback {
        let _ = iface.playback_status_changed(sig).await;
    }
    if prev.loop_mode != next.loop_mode {
        let _ = iface.loop_status_changed(sig).await;
    }
    if prev.shuffle != next.shuffle {
        let _ = iface.shuffle_changed(sig).await;
    }
    if (prev.volume - next.volume).abs() > 1e-4 {
        let _ = iface.volume_changed(sig).await;
    }
    if prev.track != next.track {
        let _ = iface.metadata_changed(sig).await;
    }
    if prev.can_next != next.can_next {
        let _ = iface.can_go_next_changed(sig).await;
    }
    if prev.can_prev != next.can_prev {
        let _ = iface.can_go_previous_changed(sig).await;
    }
    if prev.can_play != next.can_play {
        let _ = iface.can_play_changed(sig).await;
    }
    if prev.can_pause != next.can_pause {
        let _ = iface.can_pause_changed(sig).await;
    }
    if prev.can_seek != next.can_seek {
        let _ = iface.can_seek_changed(sig).await;
    }
    if prev.can_control != next.can_control {
        let _ = iface.can_control_changed(sig).await;
    }
    if prev.seek_seq != next.seek_seq {
        let _ = PlayerInterface::seeked(sig, secs_to_micros(next.position_secs)).await;
    }
}

pub fn build_metadata(track: &MprisTrack) -> HashMap<String, OwnedValue> {
    let mut map = HashMap::new();
    let path_str = track_object_path(&track.id);
    if let Ok(path) = ObjectPath::try_from(path_str) {
        map.insert("mpris:trackid".to_string(), OwnedValue::from(path));
    }
    if let Some(len) = track.duration_secs.filter(|d| d.is_finite() && *d > 0.0) {
        map.insert(
            "mpris:length".to_string(),
            OwnedValue::from(secs_to_micros(len)),
        );
    }
    if let Some(art_url) = format_art_url(&track.art_url) {
        map.insert(
            "mpris:artUrl".to_string(),
            OwnedValue::from(Str::from(art_url)),
        );
    }
    if !track.title.is_empty() {
        map.insert(
            "xesam:title".to_string(),
            OwnedValue::from(Str::from(track.title.clone())),
        );
    }
    if !track.artists.is_empty() {
        if let Ok(artists) = OwnedValue::try_from(Value::new(track.artists.clone())) {
            map.insert("xesam:artist".to_string(), artists);
        }
    }
    if !track.album.is_empty() {
        map.insert(
            "xesam:album".to_string(),
            OwnedValue::from(Str::from(track.album.clone())),
        );
    }
    map
}

pub fn track_object_path(song_id: &str) -> String {
    let mut out = String::from(TRACK_PATH_PREFIX);
    if song_id.is_empty() {
        out.push_str("unknown");
        return out;
    }
    // encode non-alphanumeric bytes because youtube video ids contain hyphens that violate d-bus paths
    for byte in song_id.bytes() {
        match byte {
            b'_' => out.push_str("__"),
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' => out.push(byte as char),
            other => out.push_str(&format!("_{other:02x}")),
        }
    }
    out
}

pub fn format_art_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with("http://")
        || trimmed.starts_with("https://")
        || trimmed.starts_with("file://")
    {
        return Some(trimmed.to_string());
    }
    if trimmed.starts_with('/') {
        return Some(format!("file://{trimmed}"));
    }
    None
}

pub fn secs_to_micros(seconds: f64) -> i64 {
    if !seconds.is_finite() {
        return 0;
    }
    let clamped = seconds.clamp(-9_000_000_000.0, 9_000_000_000.0);
    (clamped * 1_000_000.0).round() as i64
}

pub fn micros_to_secs(micros: i64) -> f64 {
    micros as f64 / 1_000_000.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn track_object_path_encodes_hyphens_and_specials() {
        let p = track_object_path("dQw4w9WgXcQ-1_a");
        assert_eq!(p, "/org/natki/Natki/track/dQw4w9WgXcQ_2d1__a");
        assert!(ObjectPath::try_from(p.as_str()).is_ok());

        let empty = track_object_path("");
        assert_eq!(empty, "/org/natki/Natki/track/unknown");
        assert!(ObjectPath::try_from(empty.as_str()).is_ok());
    }

    #[test]
    fn format_art_url_normalizes_schemes_and_paths() {
        assert_eq!(
            format_art_url("https://lh3.googleusercontent.com/abc"),
            Some("https://lh3.googleusercontent.com/abc".to_string())
        );
        assert_eq!(
            format_art_url("file:///tmp/cover.png"),
            Some("file:///tmp/cover.png".to_string())
        );
        assert_eq!(
            format_art_url("/home/user/.cache/natki/cover.png"),
            Some("file:///home/user/.cache/natki/cover.png".to_string())
        );
        assert_eq!(format_art_url("   "), None);
        assert_eq!(format_art_url("relative/cover.png"), None);
    }

    #[test]
    fn loop_mode_roundtrip() {
        for mode in [MprisLoop::None, MprisLoop::Track] {
            assert_eq!(MprisLoop::parse(mode.as_str()), Ok(mode));
        }
        assert!(matches!(
            MprisLoop::parse("Playlist"),
            Err(fdo::Error::NotSupported(_))
        ));
        assert!(matches!(
            MprisLoop::parse("Invalid"),
            Err(fdo::Error::InvalidArgs(_))
        ));
    }

    #[test]
    fn estimated_position_interpolates_only_when_clock_running() {
        let t0 = Instant::now();
        let t1 = t0 + Duration::from_millis(2500);
        let playing = MprisSnapshot {
            position_secs: 10.0,
            measured_at: t0,
            clock_running: true,
            ..Default::default()
        };
        let paused = MprisSnapshot {
            clock_running: false,
            ..playing.clone()
        };
        let negative = MprisSnapshot {
            position_secs: -1.0,
            ..paused.clone()
        };
        assert_eq!(secs_to_micros(estimated_position_secs(&playing, t1)), 12_500_000);
        assert_eq!(secs_to_micros(estimated_position_secs(&paused, t1)), 10_000_000);
        assert_eq!(secs_to_micros(estimated_position_secs(&negative, t1)), 0);
    }

    #[test]
    fn metadata_contains_required_mpris_fields() {
        let track = MprisTrack {
            id: "abc-123".into(),
            title: "Song Title".into(),
            artists: vec!["Artist A".into(), "Artist B".into()],
            album: "Album Name".into(),
            art_url: "https://example.com/art.jpg".into(),
            duration_secs: Some(185.5),
        };
        let meta = build_metadata(&track);
        assert!(meta.contains_key("mpris:trackid"));
        assert!(meta.contains_key("mpris:length"));
        assert!(meta.contains_key("mpris:artUrl"));
        assert!(meta.contains_key("xesam:title"));
        assert!(meta.contains_key("xesam:artist"));
        assert!(meta.contains_key("xesam:album"));
    }
}
