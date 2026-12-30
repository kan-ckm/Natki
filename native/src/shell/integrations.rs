// follows the song for discord and the scrobble sites, now playing once it starts, a scrobble once enough was heard, and discord's status kept in step

use super::settings_prefs::{pref_bool, pref_f32, pref_str};
use crate::backend::Backend;
use natki_core::integrations::discord::{fill, line, Activity};
use natki_core::integrations::scrobble::{Accounts, Listen, LASTFM_KEY, LASTFM_SECRET};
use natki_core::library::AppSettings;
use natki_core::youtube::models::SongItem;
use std::time::{SystemTime, UNIX_EPOCH};

// last.fm's own rule, a song must be longer than 30 seconds and counts once half of it (or four minutes) was heard
const SHORTEST: f64 = 30.0;
const LONGEST_WAIT: f64 = 240.0;

// discord is told at most this often, plus on every song, pause or seek
const PRESENCE_EVERY: f32 = 15.0;

// seconds heard between saves of the song playing now
const CHECKPOINT_EVERY: f64 = 30.0;

pub(crate) const GITHUB_URL: &str = "https://github.com/kan-ckm/Natki";

#[derive(Default)]
pub(crate) struct Integrations {
    song_id: Option<String>,
    // the song being listened to, kept so its real listening time can be saved when it ends
    song: Option<SongItem>,
    listened: f64,
    last_tick: f32,
    started_unix: i64,
    // the same start in milliseconds, which the play counted here and the listen sent to paired devices both carry
    started_ms: i64,
    // how much had been heard when the listen was last written down
    checkpointed: f64,
    now_sent: bool,
    scrobbled: bool,
    // what discord was last told, and when, so it's only told again when something changed
    presence: Option<(String, bool, i64)>,
    presence_at: f32,
    pub last_error: Option<String>,
}

fn unix_now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

fn unix_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

// the song playing right now and how far in it is
#[derive(Clone, Copy)]
pub struct Heard<'s> {
    pub song: Option<&'s SongItem>,
    pub position: f64,
    pub duration: f64,
    pub playing: bool,
}

impl Integrations {
    // the song that just ended, when it was started and how long it was really heard
    pub fn take_listen(&mut self) -> Option<(SongItem, i64, i64)> {
        let song = self.song.take()?;
        Some((song, self.started_ms, (self.listened * 1000.0) as i64))
    }

    pub fn started_ms(&self) -> i64 {
        self.started_ms
    }

    pub fn song_started(&mut self, song: &SongItem, now: f32) {
        self.song_id = Some(song.id.clone());
        self.song = Some(song.clone());
        self.listened = 0.0;
        self.last_tick = now;
        self.started_ms = unix_ms();
        self.started_unix = self.started_ms / 1000;
        self.checkpointed = 0.0;
        self.now_sent = false;
        self.scrobbled = false;
        self.presence = None;
    }

    pub fn tick(&mut self, backend: &Backend, settings: &AppSettings, heard: Heard<'_>, now: f32) {
        let Heard { song, position, duration, playing } = heard;
        let dt = (now - self.last_tick).clamp(0.0, 1.0) as f64;
        self.last_tick = now;
        if playing {
            self.listened += dt;
        }
        // written down every half a minute heard, so closing the app mid song still counts it next time
        if self.listened - self.checkpointed >= CHECKPOINT_EVERY {
            if let Some(song) = &self.song {
                self.checkpointed = self.listened;
                backend.checkpoint_listen(song.clone(), self.started_ms, (self.listened * 1000.0) as i64);
            }
        }
        if let Some(song) = song.filter(|s| self.song_id.as_deref() == Some(s.id.as_str())) {
            self.scrobble(backend, settings, song, position, duration, playing);
        }
        self.presence(backend, settings, Heard { song, position, duration, playing }, now);
    }

    fn scrobble(&mut self, backend: &Backend, settings: &AppSettings, song: &SongItem, position: f64, duration: f64, playing: bool) {
        let accounts = accounts(settings);
        if !scrobbling_on(settings) || (!accounts.lastfm_ready() && !accounts.listenbrainz_ready()) {
            return;
        }
        let length = if duration > 0.0 { duration } else { song.duration.unwrap_or(0) as f64 };
        if playing && !self.now_sent && position > 1.0 {
            self.now_sent = true;
            backend.now_playing(accounts.clone(), listen(song, length, self.started_unix));
        }
        let share = pref_f32(settings, &["integrations", "scrobbleAt"], 0.5).clamp(0.3, 1.0) as f64;
        let needed = (length * share).min(LONGEST_WAIT);
        if !self.scrobbled && length > SHORTEST && self.listened >= needed {
            self.scrobbled = true;
            backend.scrobble(accounts, listen(song, length, self.started_unix));
        }
    }

    fn presence(&mut self, backend: &Backend, settings: &AppSettings, heard: Heard<'_>, now: f32) {
        let Heard { song, position, duration, playing } = heard;
        let on = pref_bool(settings, &["integrations", "discord", "enabled"], true);
        let clear_on_pause = pref_bool(settings, &["integrations", "discord", "clearOnPause"], false);
        let wanted = song.filter(|_| on && (playing || !clear_on_pause));
        let Some(song) = wanted else {
            if self.presence.take().is_some() || now - self.presence_at > PRESENCE_EVERY * 4.0 {
                self.presence_at = now;
                backend.presence(None);
            }
            return;
        };
        let start = unix_now() - position as i64;
        // a seek moves the start by more than a couple of seconds, the playhead's own drift doesn't count
        let same = self.presence.as_ref().is_some_and(|(id, was_playing, at)| *id == song.id && *was_playing == playing && (at - start).abs() <= 2);
        if same && now - self.presence_at < PRESENCE_EVERY {
            return;
        }
        self.presence = Some((song.id.clone(), playing, start));
        self.presence_at = now;
        backend.discord_set_enabled(on);
        backend.discord_client(resolve_discord_client_id(settings));
        backend.presence(Some(activity(settings, song, position, duration, playing)));
    }
}

// discord's status for a song, the same one the settings page previews
pub(crate) fn activity(settings: &AppSettings, song: &SongItem, position: f64, duration: f64, playing: bool) -> Activity {
    let artist = song.artist_names();
    let album = song.album.as_ref().map(|a| a.name.clone()).unwrap_or_default();
    let text = |key: &str, default: &str, max: usize| line(&fill(pref_str(settings, &["integrations", "discord", key], default), &song.title, &artist, &album), max);
    let listening = pref_str(settings, &["integrations", "discord", "kind"], "listening") != "playing";
    let length = if duration > 0.0 { duration } else { song.duration.unwrap_or(0) as f64 };
    let (start_ms, end_ms) = if playing && length > 0.0 {
        let start = unix_ms() - (position * 1000.0) as i64;
        (Some(start), listening.then_some(start + (length * 1000.0) as i64))
    } else {
        (None, None)
    };
    let mut buttons = Vec::new();
    if pref_bool(settings, &["integrations", "discord", "buttons"], true) {
        if song.source.is_none() {
            buttons.push(("Listen on YouTube Music".to_string(), format!("https://music.youtube.com/watch?v={}", song.id)));
        }
        buttons.push(("Get Natki".to_string(), GITHUB_URL.to_string()));
    }
    let cover = song.thumbnail.trim();
    Activity {
        kind: if listening { 2 } else { 0 },
        details: text("details", "{name}", 128),
        state: text("state", "{artist}", 128),
        large_image: (cover.starts_with("https://")).then(|| cover.to_string()),
        large_text: text("largeText", "{album}", 128),
        small_image: None,
        small_text: None,
        start_ms,
        end_ms,
        buttons,
    }
}

pub(crate) fn scrobbling_on(settings: &AppSettings) -> bool {
    pref_bool(settings, &["integrations", "scrobble"], true)
}

pub(crate) fn builtin_discord_client_id() -> Option<String> {
    std::env::var("DISCORD_CLIENT_ID")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| option_env!("DISCORD_CLIENT_ID").map(str::trim).filter(|s| !s.is_empty()).map(str::to_string))
}

pub(crate) fn resolve_discord_client_id(settings: &AppSettings) -> String {
    let custom = pref_str(settings, &["integrations", "discord", "clientId"], "").trim();
    if !custom.is_empty() {
        custom.to_string()
    } else {
        builtin_discord_client_id().unwrap_or_default()
    }
}

pub(crate) fn is_valid_discord_client_id(id: &str) -> bool {
    let s = id.trim();
    (17..=22).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit())
}

// the accounts as settings keep them, with the build's own last.fm key when nobody added one
pub(crate) fn accounts(settings: &AppSettings) -> Accounts {
    let own = |k: &str| pref_str(settings, &["integrations", "lastfm", k], "").trim().to_string();
    let key = Some(own("key")).filter(|k| !k.is_empty()).or_else(|| LASTFM_KEY.map(str::to_string)).unwrap_or_default();
    let secret = Some(own("secret")).filter(|k| !k.is_empty()).or_else(|| LASTFM_SECRET.map(str::to_string)).unwrap_or_default();
    Accounts {
        lastfm_key: key,
        lastfm_secret: secret,
        lastfm_session: own("session"),
        listenbrainz_token: pref_str(settings, &["integrations", "listenbrainz", "token"], "").trim().to_string(),
    }
}

fn listen(song: &SongItem, length: f64, started: i64) -> Listen {
    Listen {
        title: song.title.clone(),
        artist: song.artists.first().map(|a| a.name.clone()).unwrap_or_else(|| song.artist_names()),
        album: song.album.as_ref().map(|a| a.name.clone()),
        duration_secs: (length > 0.0).then_some(length as i64),
        started_at: started,
        video_id: (song.source.is_none()).then(|| song.id.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use natki_core::youtube::models::ArtistRef;

    #[test]
    fn validates_discord_client_ids() {
        assert!(is_valid_discord_client_id("123456789012345678"));
        assert!(is_valid_discord_client_id("12345678901234567890"));
        assert!(!is_valid_discord_client_id("12345"));
        assert!(!is_valid_discord_client_id("12345678901234567a"));
        assert!(!is_valid_discord_client_id(""));
    }

    #[test]
    fn local_and_remote_songs_omit_youtube_button() {
        let settings = AppSettings::default();
        let mk = |source: Option<&str>| SongItem {
            id: "track-1".into(),
            title: "Test Track".into(),
            artists: vec![ArtistRef { name: "Artist".into(), id: None }],
            album: None,
            duration: Some(180),
            thumbnail: String::new(),
            explicit: false,
            music_video_type: None,
            source: source.map(str::to_string),
        };
        let yt = activity(&settings, &mk(None), 10.0, 180.0, true);
        assert_eq!(yt.buttons.len(), 2);
        let local = activity(&settings, &mk(Some("local")), 10.0, 180.0, true);
        assert_eq!(local.buttons.len(), 1);
        assert_eq!(local.buttons[0].0, "Get Natki");
        let remote = activity(&settings, &mk(Some("sub:s1")), 10.0, 180.0, true);
        assert_eq!(remote.buttons.len(), 1);
    }
}
