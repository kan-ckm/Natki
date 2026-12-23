// windows' system media controls

use std::ffi::c_void;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use souvlaki::{MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig};

use crate::backend::Wake;

// what the media controls should show for the current song
pub struct Track<'a> {
    pub title: &'a str,
    pub artist: &'a str,
    pub album: &'a str,
    pub cover: &'a str,
    pub duration: Option<Duration>,
}

// the state windows extrapolates the progress bar from
pub enum Playback {
    Stopped,
    Paused(f64),
    Playing(f64),
}

pub struct SmtcService {
    controls: MediaControls,
    events: Arc<Mutex<Vec<MediaControlEvent>>>,
}

impl SmtcService {
    pub fn start(hwnd: *mut c_void, wake: Wake) -> Option<Self> {
        let config = PlatformConfig {
            dbus_name: "natki",
            display_name: "Natki",
            hwnd: Some(hwnd),
        };
        let mut controls = MediaControls::new(config).ok()?;
        let events: Arc<Mutex<Vec<MediaControlEvent>>> = Arc::default();
        let queue = events.clone();
        controls
            .attach(move |event| {
                if let Ok(mut queue) = queue.lock() {
                    queue.push(event);
                }
                wake();
            })
            .ok()?;
        Some(Self { controls, events })
    }

    // takes what windows asked for since the last frame
    pub fn events(&self) -> Vec<MediaControlEvent> {
        self.events.lock().map(|mut queue| std::mem::take(&mut *queue)).unwrap_or_default()
    }

    pub fn set_metadata(&mut self, track: Track<'_>) {
        let metadata = MediaMetadata {
            title: Some(track.title),
            artist: Some(track.artist),
            album: Some(track.album),
            // only a real url is worth a thumbnail fetch, an empty one fails the whole update
            cover_url: (!track.cover.is_empty()).then_some(track.cover),
            duration: track.duration,
        };
        if self.controls.set_metadata(metadata.clone()).is_err() {
            // a cover windows can't fetch shouldn't cost the title, artist and album
            let _ = self.controls.set_metadata(MediaMetadata { cover_url: None, ..metadata });
        }
    }

    pub fn set_playback(&mut self, playback: Playback) {
        let position = |secs: f64| Some(MediaPosition(Duration::from_secs_f64(secs.max(0.0))));
        let state = match playback {
            Playback::Stopped => MediaPlayback::Stopped,
            Playback::Paused(secs) => MediaPlayback::Paused { progress: position(secs) },
            Playback::Playing(secs) => MediaPlayback::Playing { progress: position(secs) },
        };
        let _ = self.controls.set_playback(state);
    }
}
