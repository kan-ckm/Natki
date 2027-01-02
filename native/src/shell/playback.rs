// what's playing and what's next, picking a song, youtube's radio behind it, endless autoplay, the next song fetched early for gapless and crossfade, and what to do when a song won't play

use super::alert::{Alert, AlertAction, AlertTone};
use super::settings_prefs::{
    animated_covers_enabled, autoplay_enabled, canvas_high_quality, crossfade_secs, high_quality_stream, network_ip_version, pref_bool, pref_f32,
    replay_gain_mode, set_pref,
};
use super::{LyricsState, Shell};
use crate::backend::{Playable, StreamFailure};
use natki_core::library::PlayerSession;
use natki_core::link::RemoteView;
use natki_core::youtube::models::{NextResult, SongItem, YTItem};
use natki_core::youtube::session::StreamErrorKind;
use std::collections::HashSet;

// pressing previous this far into a song starts it over instead of going back a song
const RESTART_AFTER: f64 = 3.0;

// the next song's stream is asked for this long before the current one ends (plus the crossfade)
const PREFETCH_LEAD: f64 = 30.0;

// autoplay keeps at least this many songs waiting after the one playing
const AUTOPLAY_AHEAD: usize = 3;

// autoplay gives up after this many answers in a row brought nothing new
const AUTOPLAY_MISSES: u8 = 3;

// songs that may fail one after another before playback stops instead of skipping on, the same limit as the phone
const FAILURES_BEFORE_STOP: u8 = 3;

// from this many failures in a row it's likely the speaker or the connection and not the songs, so both start fresh
const FAILURES_BEFORE_FRESH_START: u8 = 2;

// a song still waiting on its link gets at least this long, since the backend gives up by itself a little sooner and says why
const LINK_WAIT_SECS: f32 = 40.0;

// a song that played this far proves the speaker and the connection work again
const PLAYING_AGAIN_SECS: f64 = 2.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RepeatMode {
    #[default]
    Off,
    All,
    One,
}

impl RepeatMode {
    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::All,
            Self::All => Self::One,
            Self::One => Self::Off,
        }
    }

    pub fn is_on(self) -> bool {
        self != Self::Off
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::One => "repeatOne",
            _ => "repeat",
        }
    }

    // Natki Link (RemoteView.repeat): 0 = off, 1 = one, 2 = all
    pub fn to_link_wire(self) -> i64 {
        match self {
            Self::Off => 0,
            Self::One => 1,
            Self::All => 2,
        }
    }

    pub fn from_link_wire(v: i64) -> Self {
        match v {
            1 => Self::One,
            2 => Self::All,
            _ => Self::Off,
        }
    }

    // MCP wire format: 0 = off, 1 = all (queue), 2 = one (track)
    pub fn to_mcp_wire(self) -> u8 {
        match self {
            Self::Off => 0,
            Self::All => 1,
            Self::One => 2,
        }
    }

    pub fn from_mcp_wire(v: u8) -> Self {
        match v {
            1 => Self::All,
            2 => Self::One,
            _ => Self::Off,
        }
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub fn to_mpris(self) -> crate::mpris::MprisLoop {
        // MprisLoop in mpris.rs currently supports None and Track only (dbus tests assert Playlist is rejected)
        match self {
            Self::One => crate::mpris::MprisLoop::Track,
            _ => crate::mpris::MprisLoop::None,
        }
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub fn from_mpris(mode: crate::mpris::MprisLoop) -> Self {
        match mode {
            crate::mpris::MprisLoop::Track => Self::One,
            crate::mpris::MprisLoop::None => Self::Off,
        }
    }
}

fn next_queue_index_for(repeat: RepeatMode, index: usize, queue_len: usize) -> Option<usize> {
    if repeat == RepeatMode::One || queue_len == 0 {
        return None;
    }
    if index + 1 < queue_len {
        Some(index + 1)
    } else if repeat == RepeatMode::All && queue_len > 1 {
        Some(0)
    } else {
        None
    }
}

// how often the queue and the playhead are written down while a song plays, for "Save last state"
const SESSION_SAVE_SECS: f32 = 10.0;

// youtube's radio for a song, and where its next page starts
#[derive(Clone, Default)]
pub(crate) struct Radio {
    pub seed: String,
    pub continuation: Option<String>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum TransportAction {
    Pause(f64),
    Next,
    Prev,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct PendingTransport {
    pub action: TransportAction,
    pub seq: u32,
}

// what autoplay and the stream requests are waiting on
#[derive(Default)]
pub(crate) struct PlayQueue {
    // song ids whose stream was asked for, the one to play now and the one fetched early to follow it
    pub want_now: Option<String>,
    pub want_next: Option<String>,
    // the song the player has been handed to follow on by itself
    pub queued_id: Option<String>,
    pub radio: Option<Radio>,
    pub more_pending: bool,
    // the queue ran out while more were on their way, so the first new one plays as soon as it lands
    pub resume_on_more: bool,
    pub misses: u8,
    // where the playhead last moved and when, to notice a song that silently stopped
    pub stall: Option<(f64, f32)>,
    // songs that failed one after another, back to zero once one really plays
    pub failures: u8,
    // holds online prefetch back after a YouTube bot-check without touching cached/offline/local playback
    pub bot_cooldown_until: Option<f32>,
    pub last_failure_was_bot_check: bool,
    // the song restored from last time and the second to start it from once its stream lands
    pub seek_on_load: Option<(String, f64)>,
    // what was last written down for "Save last state": song, index, queue length and paused, and when
    pub saved: Option<(String, usize, usize, bool)>,
    pub saved_at: f32,
    // the song played at double speed, only for as long as it's the one playing
    fast_song: Option<String>,
}

const DOUBLE_SPEED: f32 = 2.0;

impl PlayQueue {
    pub(crate) fn is_fast(&self, song_id: &str) -> bool {
        self.fast_song.as_deref() == Some(song_id)
    }

    fn toggle_fast(&mut self, song_id: &str) {
        self.fast_song = (!self.is_fast(song_id)).then(|| song_id.to_string());
    }

    // how fast this song plays, and the one before it loses its double speed
    pub(crate) fn speed_for(&mut self, song_id: Option<&str>, own: f32) -> f32 {
        if self.fast_song.as_deref() != song_id {
            self.fast_song = None;
        }
        if self.fast_song.is_some() { DOUBLE_SPEED } else { own }
    }
}

impl Shell {
    pub(crate) fn toggle_double_speed(&mut self) {
        if let Some(song) = &self.current {
            self.play.toggle_fast(&song.id);
            self.apply_song_tuning();
        }
    }

    // plays a song on its own (or sends it to the remote device when steering one), and youtube's radio fills the queue behind it once it arrives
    pub fn pick(&mut self, song: SongItem) {
        if let Some(name) = self.steering_remote_name() {
            self.backend.link_remote_play(vec![song], 0, 0.0, "replace", None);
            self.toast(format!("Playing on {name}."));
            return;
        }
        self.backend.next(&song.id);
        self.play.radio = Some(Radio { seed: song.id.clone(), continuation: None });
        self.play.more_pending = true;
        self.play.misses = 0;
        self.unshuffled = None;
        self.preview_song_id = None;
        self.queue = vec![song];
        self.play_index(0);
    }

    // plays a single candidate in place (e.g. Needs review preview) without wiping the queue or fetching radio
    pub(crate) fn preview_song(&mut self, song: SongItem) {
        if self.current.as_ref().is_some_and(|c| c.id == song.id) {
            self.toggle_play();
            return;
        }
        if let Some(name) = self.steering_remote_name() {
            self.backend.link_remote_play(vec![song], 0, 0.0, "replace", None);
            self.toast(format!("Playing on {name}."));
            return;
        }
        let song_id = song.id.clone();
        let at = insert_or_replace_preview(&mut self.queue, self.index, self.preview_song_id.as_deref(), song);
        self.preview_song_id = Some(song_id);
        self.play_index(at);
    }

    // the first song on the home page for snapshots and checks that want something playing, false when the feed has none
    pub fn pick_first(&mut self) -> bool {
        let crate::pages::home::Feed::Ready(page) = &self.home.feed else { return false };
        let first = page.sections.iter().flat_map(|s| s.items.iter()).find_map(|i| match i {
            YTItem::Song(s) => Some(s.clone()),
            _ => None,
        });
        match first {
            Some(song) => {
                self.pick(song);
                true
            }
            None => false,
        }
    }

    // plays a whole list from one of its songs (or hands it to the remote device when steering one)
    pub(crate) fn play_list(&mut self, songs: Vec<SongItem>, index: usize) {
        if songs.is_empty() {
            return;
        }
        if let Some(name) = self.steering_remote_name() {
            let idx = index.min(songs.len() - 1);
            self.backend.link_remote_play(songs, idx, 0.0, "replace", None);
            self.toast(format!("Playing on {name}."));
            return;
        }
        self.play_list_local(songs, index);
    }

    // plays a list starting from a random song and shuffling the rest, keeping the original order for turning shuffle off
    pub(crate) fn play_list_shuffled(&mut self, songs: Vec<SongItem>) {
        if songs.is_empty() {
            return;
        }
        let avoid = self.current.as_ref().map(|s| s.id.as_str());
        let shuffled = build_shuffled_queue(&songs, avoid, next_shuffle_seed(songs.len()));
        if let Some(name) = self.steering_remote_name() {
            self.backend.link_remote_play(shuffled, 0, 0.0, "replace", None);
            self.shuffle = true;
            self.backend.link_remote_set("shuffle", serde_json::json!(true));
            self.toast(format!("Playing on {name}."));
            return;
        }
        self.play_list_shuffled_local(songs, shuffled);
    }

    fn play_list_shuffled_local(&mut self, original: Vec<SongItem>, shuffled: Vec<SongItem>) {
        if original.is_empty() || shuffled.is_empty() {
            return;
        }
        self.play.radio = None;
        self.play.more_pending = false;
        self.play.misses = 0;
        self.unshuffled = Some(original);
        self.preview_song_id = None;
        self.shuffle = true;
        self.queue = shuffled;
        self.play_index(0);
    }

    // plays a list directly on this computer (used locally and when a paired phone steers this computer)
    pub(crate) fn play_list_local(&mut self, songs: Vec<SongItem>, index: usize) {
        if songs.is_empty() {
            return;
        }
        let keep_shuffle = pref_bool(&self.settings, &["playback", "persistentShuffle"], false);
        self.unshuffled = None;
        self.preview_song_id = None;
        if !keep_shuffle {
            self.shuffle = false;
        }
        // a list carries its own order, and autoplay seeds a radio from its last song once it runs low
        self.play.radio = None;
        self.play.more_pending = false;
        self.play.misses = 0;
        self.queue = songs;
        self.play_index(index.min(self.queue.len() - 1));
        if keep_shuffle && self.shuffle {
            self.unshuffled = Some(self.queue.clone());
            self.shuffle_rest();
        }
    }

    // the song menu's play next puts the song right after the one playing, in the shuffled order and the original one alike
    pub(crate) fn play_next(&mut self, song: SongItem) {
        // the steered phone's queue is the one on screen, so the song goes there
        if self.steer.is_some() {
            return self.backend.link_remote_play(vec![song], 0, 0.0, "next", None);
        }
        let at = (self.index + 1).min(self.queue.len());
        self.queue.insert(at, song.clone());
        if let Some(original) = self.unshuffled.as_mut() {
            original.push(song);
        }
    }

    pub(crate) fn add_to_queue(&mut self, song: SongItem) {
        if self.steer.is_some() {
            return self.backend.link_remote_play(vec![song], 0, 0.0, "queue", None);
        }
        self.queue.push(song.clone());
        if let Some(original) = self.unshuffled.as_mut() {
            original.push(song);
        }
    }

    pub(crate) fn insert_in_queue(&mut self, at: usize, song: SongItem) {
        if self.steer.is_some() {
            let after = if self.current.is_some() { self.index + 1 } else { 0 };
            let mode = if at <= after { "next" } else { "queue" };
            return self.backend.link_remote_play(vec![song], 0, 0.0, mode, None);
        }
        let after = if self.current.is_some() { (self.index + 1).min(self.queue.len()) } else { 0 };
        let clamped = at.clamp(after, self.queue.len());
        self.queue.insert(clamped, song.clone());
        if let Some(original) = self.unshuffled.as_mut() {
            original.push(song);
        }
    }

    // moves a song that's still to come to another spot after the playing one, and turning shuffle off still brings back the order it had
    pub(crate) fn move_in_queue(&mut self, from: usize, to: usize) {
        // the phone has no way to be told a new order, so its queue stays as it is
        if self.steer.is_some() {
            return;
        }
        let after = if self.current.is_some() { self.index + 1 } else { 0 };
        if from == to || from < after || to < after || from >= self.queue.len() || to >= self.queue.len() {
            return;
        }
        let song = self.queue.remove(from);
        self.queue.insert(to, song);
    }

    // forgets what already played, so the playing song sits at the top
    pub(crate) fn clear_history(&mut self) {
        if self.index == 0 || self.steer.is_some() {
            return;
        }
        let played: Vec<SongItem> = self.queue.drain(..self.index).collect();
        self.index = 0;
        if let Some(original) = self.unshuffled.as_mut() {
            for song in &played {
                if let Some(spot) = original.iter().position(|s| s.id == song.id) {
                    original.remove(spot);
                }
            }
        }
    }

    // takes a song out of what plays, the playing one stays put, and a song already fetched to fade in is dropped by prefetch_next on its own
    pub(crate) fn remove_from_queue(&mut self, at: usize) {
        if let Some(steer) = self.steer.as_ref() {
            if let Some(spot) = steer.spot(at) {
                self.backend.link_remote_queue("remove", spot);
            }
            return;
        }
        if at >= self.queue.len() || (self.current.is_some() && at == self.index) {
            return;
        }
        let gone = self.queue.remove(at);
        if self.current.is_some() && at < self.index {
            self.index -= 1;
        }
        if let Some(original) = self.unshuffled.as_mut() {
            if let Some(spot) = original.iter().position(|s| s.id == gone.id) {
                original.remove(spot);
            }
        }
    }

    // youtube's radio for the playing song takes over everything after it, and the song itself plays on undisturbed
    pub(crate) fn start_radio(&mut self) {
        let Some(song) = self.current.clone() else { return };
        if self.steer.is_some() {
            return self.pick(song);
        }
        self.backend.next(&song.id);
        self.play.radio = Some(Radio { seed: song.id.clone(), continuation: None });
        self.play.more_pending = true;
        self.play.misses = 0;
        self.unshuffled = None;
        self.queue = vec![song];
        self.index = 0;
    }

    // shuffles what's after the current song so it keeps playing, and turning it off puts the queue back in order
    pub(crate) fn set_shuffle(&mut self, on: bool) {
        if on == self.shuffle {
            return;
        }
        // the steered phone shuffles its own queue, and the button shows its answer
        if self.steer.is_some() {
            self.shuffle = on;
            return self.backend.link_remote_set("shuffle", serde_json::json!(on));
        }
        self.shuffle = on;
        if on {
            self.unshuffled = Some(self.queue.clone());
            self.shuffle_rest();
        } else if let Some(original) = self.unshuffled.take() {
            let playing = self.current.as_ref().map(|s| s.id.clone());
            self.index = original.iter().position(|s| Some(&s.id) == playing.as_ref()).unwrap_or(0);
            self.queue = original;
        }
    }

    // cycles off -> repeat queue -> repeat one, here or on the steered phone
    pub(crate) fn toggle_repeat(&mut self) {
        self.repeat = self.repeat.next();
        if self.steer.is_some() {
            return self.backend.link_remote_set("repeat", serde_json::json!(self.repeat.to_link_wire()));
        }
        self.push_player_mirror(true);
    }

    fn next_queue_index(&self) -> Option<usize> {
        next_queue_index_for(self.repeat, self.index, self.queue.len())
    }

    pub(super) fn shuffle_rest(&mut self) {
        if self.queue.len() <= self.index + 2 {
            return;
        }
        let mut seed = next_shuffle_seed(self.queue.len());
        shuffle_slice(&mut self.queue[self.index + 1..], &mut seed);
    }

    pub(crate) fn play_index(&mut self, index: usize) {
        self.start_index(index, false);
    }

    // fresh asks youtube for a new link instead of the one it gave last time, for a retry
    fn start_index(&mut self, index: usize, fresh: bool) {
        let Some(song) = self.queue.get(index).cloned() else { return };
        if self.play.seek_on_load.as_ref().is_some_and(|(id, _)| *id != song.id) {
            self.play.seek_on_load = None;
        }
        self.alerts.song_starts();
        self.index = index;
        // protect the playing song and upcoming queue tracks from Smart Downloads LRU eviction
        let protected: Vec<String> = self.queue.iter().skip(index).take(6).map(|s| s.id.clone()).collect();
        self.backend.set_smart_protected(protected);
        self.play.stall = None;
        // a song already handed to the player for the crossfade starts straight from what it has
        let promoted = !fresh && self.play.queued_id.as_deref() == Some(song.id.as_str()) && self.player.play_queued();
        if !promoted {
            self.player.stop();
            if !fresh && self.play.want_next.as_deref() == Some(song.id.as_str()) {
                // its stream is already on the way, so it plays as soon as it lands
                self.play.want_next = None;
            } else {
                self.backend.stream(&song, high_quality_stream(&self.settings), fresh);
            }
            self.play.want_now = Some(song.id.clone());
        }
        self.play.queued_id = None;
        self.begin_song(song);
    }

    // everything that follows a new song, whether it was picked or the speaker moved on to it by itself
    fn begin_song(&mut self, song: SongItem) {
        self.pending_seek = None;
        self.moving.drop_song();
        if self.window.hidden {
            self.lyrics = LyricsState::Nothing;
        } else {
            // an unfocused window can still be visible on another monitor, so fetch lyrics right away
            self.lyrics = LyricsState::Finding;
            self.backend.lyrics(song.clone(), crate::backend::LyricsPick::Usual);
        }
        if !self.window.is_awake() {
            // defer video fetches until the window comes back so background playback stays tiny
            self.window.media_pending = true;
        } else {
            self.window.media_pending = false;
            let hq = canvas_high_quality(&self.settings);
            if animated_covers_enabled(&self.settings) {
                self.backend.canvas(song.clone(), hq);
            }
            // defer YouTube video lookup until accept_stream lands so it reuses video_cache from audio /player
        }
        self.lyrics_menu.source = None;
        if let Some((done, started, heard)) = self.integrations.take_listen() {
            self.backend.record_listen(done, started, heard);
        }
        self.integrations.song_started(&song, self.clock_at);
        self.backend.record_play(song.clone(), self.integrations.started_ms());
        let mut song = song;
        self.notes.dress(&mut song);
        self.current = Some(song);
        self.apply_song_tuning();
        self.push_player_mirror(true);
    }

    pub fn toggle_play(&mut self) {
        if self.steered().is_some() {
            return self.backend.link_remote_command("toggle", None);
        }
        if matches!(self.pending_transport, Some(PendingTransport { action: TransportAction::Pause(_), .. })) {
            // second press during a pause fade pauses right away
            if let Some(PendingTransport { action: TransportAction::Pause(anchor), .. }) = self.pending_transport.take() {
                self.player.cancel_transport_fx();
                self.player.set_paused(true);
                self.player.seek(anchor);
                self.push_player_mirror(true);
            }
            return;
        }
        if self.playing() {
            self.pause_playback();
        } else {
            self.resume_or_retry();
        }
    }

    // starts playback without ever pausing it, for media keys and mpris, here or on the steered phone
    pub fn resume_or_retry(&mut self) {
        if let Some(playing) = self.steered().map(|r| r.playing) {
            if !playing {
                self.backend.link_remote_command("toggle", None);
            }
            return;
        }
        if self.current.is_none() {
            return;
        }
        self.pending_transport = None;
        // after a song failed or stopped nothing is loaded, so play tries it again
        if !self.player.has_song() && self.play.want_now.is_none() {
            self.start_index(self.index, true);
            return;
        }
        if self.player.paused() {
            self.player.set_paused(false);
            if super::settings_prefs::transport_fade_enabled(&self.settings) && self.animations_enabled() {
                let fx = super::settings_prefs::transport_effect(&self.settings);
                let ms = super::settings_prefs::transport_fade_ms(&self.settings).min(1200.0);
                self.player.trigger_transport_fade_in(fx, ms);
            } else {
                self.player.cancel_transport_fx();
            }
            self.push_player_mirror(true);
        }
    }

    // pauses without ever starting playback, for media keys and mpris, here or on the steered phone
    pub fn pause_playback(&mut self) {
        if let Some(playing) = self.steered().map(|r| r.playing) {
            if playing {
                self.backend.link_remote_command("toggle", None);
            }
            return;
        }
        if self.current.is_none() || self.player.paused() {
            return;
        }
        if let Some(PendingTransport { action: TransportAction::Pause(anchor), .. }) = self.pending_transport.take() {
            self.player.cancel_transport_fx();
            self.player.set_paused(true);
            self.player.seek(anchor);
            self.push_player_mirror(true);
            return;
        }
        if super::settings_prefs::transport_fade_enabled(&self.settings) && self.player.has_song() {
            let fx = super::settings_prefs::transport_effect(&self.settings);
            let ms = super::settings_prefs::transport_fade_ms(&self.settings);
            let anchor = self.player.position();
            let seq = self.player.trigger_transport_fade_out(fx, ms);
            self.pending_transport = Some(PendingTransport { action: TransportAction::Pause(anchor), seq });
            return;
        }
        self.player.set_paused(true);
        self.push_player_mirror(true);
    }

    // unloads the song but keeps the queue, so play starts it again from the top, and a steered phone only pauses
    pub fn stop_playback(&mut self) {
        if self.steered().is_some() {
            return self.pause_playback();
        }
        if self.current.is_none() && !self.player.has_song() && self.play.want_now.is_none() {
            return;
        }
        self.pending_transport = None;
        self.player.cancel_transport_fx();
        self.player.stop();
        self.play.want_now = None;
        self.play.want_next = None;
        self.play.queued_id = None;
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        self.clear_mpris_seek_hold();
        self.push_player_mirror(true);
    }

    // whether next has somewhere to go, a later song, wrapping queue repeat, or radio filling in after the last one
    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    pub fn can_go_next(&self) -> bool {
        self.index + 1 < self.queue.len()
            || (self.repeat == RepeatMode::All && !self.queue.is_empty())
            || (autoplay_enabled(&self.settings) && self.current.is_some())
    }

    pub fn next(&mut self) {
        if self.steered().is_some() {
            return self.backend.link_remote_command("next", None);
        }
        if matches!(self.pending_transport, Some(PendingTransport { action: TransportAction::Next, .. })) {
            self.pending_transport = None;
            self.player.cancel_transport_fx();
            self.next_immediate();
            return;
        }
        if self.playing() && self.player.has_song() && super::settings_prefs::transport_fade_enabled(&self.settings) {
            let fx = super::settings_prefs::transport_effect(&self.settings);
            let ms = super::settings_prefs::transport_fade_ms(&self.settings).min(1200.0);
            let seq = self.player.trigger_transport_fade_out(fx, ms);
            self.pending_transport = Some(PendingTransport { action: TransportAction::Next, seq });
            return;
        }
        self.next_immediate();
    }

    fn next_immediate(&mut self) {
        if self.index + 1 < self.queue.len() {
            self.play_index(self.index + 1);
        } else if self.repeat == RepeatMode::All && !self.queue.is_empty() {
            if self.queue.len() == 1 {
                self.seek_here(0.0);
            } else {
                self.play_index(0);
            }
        } else if autoplay_enabled(&self.settings) && self.current.is_some() {
            self.play.resume_on_more = true;
            self.ask_more();
        }
    }

    pub fn previous(&mut self) {
        if self.steered().is_some() {
            return self.backend.link_remote_command("previous", None);
        }
        if matches!(self.pending_transport, Some(PendingTransport { action: TransportAction::Prev, .. })) {
            self.pending_transport = None;
            self.player.cancel_transport_fx();
            self.previous_immediate();
            return;
        }
        if self.playing() && self.player.has_song() && super::settings_prefs::transport_fade_enabled(&self.settings) {
            let fx = super::settings_prefs::transport_effect(&self.settings);
            let ms = super::settings_prefs::transport_fade_ms(&self.settings).min(1200.0);
            let seq = self.player.trigger_transport_fade_out(fx, ms);
            self.pending_transport = Some(PendingTransport { action: TransportAction::Prev, seq });
            return;
        }
        self.previous_immediate();
    }

    fn previous_immediate(&mut self) {
        if self.player.position() > RESTART_AFTER || self.index == 0 {
            self.seek_here(0.0);
        } else {
            self.play_index(self.index - 1);
        }
    }

    pub fn playing(&self) -> bool {
        if let Some(remote) = self.steered() {
            return remote.playing;
        }
        self.current.is_some() && !self.player.paused() && (self.player.has_song() || self.play.want_now.is_some())
    }

    // a song picked here is still on its way, and never after a stop or while a phone is steered, or the pill would redraw every frame forever
    pub(crate) fn buffering(&self) -> bool {
        if self.current.is_none() || self.steered().is_some() || self.player.error().is_some() {
            return false;
        }
        self.player.buffering() || (!self.player.has_song() && self.play.want_now.is_some())
    }

    // the phone this computer steers, while the player shows it
    pub(crate) fn steered(&self) -> Option<&RemoteView> {
        self.steer.as_ref()?;
        self.link_state.as_ref()?.remote.as_ref()
    }

    // where the song the player shows has got to, this computer's or the steered phone's
    pub(crate) fn position(&self) -> f64 {
        if let Some(at) = self.restored_at() {
            return at;
        }
        self.steered().map_or_else(|| self.player.position(), super::steer::position)
    }

    // position shown by the seek bars and timestamps, following an active drag or a just-committed seek before audio catches up
    pub(crate) fn shown_position(&self) -> f64 {
        if let Some(drag) = self.seek_drag.as_ref() {
            return drag.at;
        }
        let song_id = self.current.as_ref().map(|s| s.id.as_str());
        if let Some(pending) = self.pending_seek.as_ref().filter(|p| p.song_id.as_deref() == song_id) {
            return pending.at;
        }
        self.position()
    }

    // handles click and drag scrubbing on both seek bars, previewing locally and committing once on release
    pub(crate) fn handle_seek_drag(&mut self, ui: &mut crate::ui::Ui) {
        let song_id = self.current.as_ref().map(|s| s.id.as_str());
        let duration = self.duration();
        let seek_ids = [crate::ui::id("fp-seek"), crate::ui::id("pill-seek"), crate::ui::id("mini-seek")];
        let pos_at = |seek_id| -> Option<f64> {
            let (r, (x, _)) = (ui.rect(seek_id)?, ui.input.pointer?);
            Some(((x - r.x) / r.w.max(1.0)).clamp(0.0, 1.0) as f64 * duration)
        };
        let active = seek_ids.into_iter().find(|&sid| ui.dragging(sid)).map(|sid| (sid, pos_at(sid)));
        let clicked = seek_ids.into_iter().find(|&sid| ui.clicked(sid)).and_then(pos_at);
        let release_pos = self.seek_drag.as_ref().and_then(|d| pos_at(d.id));
        let fallback_pos = self.position();
        let commit = advance_seek_drag(&mut self.seek_drag, song_id, duration, fallback_pos, active, release_pos, clicked);
        if self.seek_drag.is_some() {
            // a new drag supersedes any earlier pending seek so canceling never snaps to an old target
            self.pending_seek = None;
        }
        if let Some(target) = commit {
            self.seek(target);
        }
    }

    pub(crate) fn duration(&self) -> f64 {
        if !self.player.has_song() && self.steered().is_none() {
            return self.current.as_ref().and_then(|s| s.duration).map_or(0.0, |d| d as f64);
        }
        self.steered().map_or_else(|| self.player.duration(), |r| r.duration)
    }

    pub(crate) fn seek(&mut self, to: f64) {
        if self.steered().is_some() {
            let dur = self.duration();
            let target = if dur > 0.0 { to.clamp(0.0, dur) } else { to.max(0.0) };
            self.record_pending_seek(target);
            return self.backend.link_remote_command("seek", Some(target));
        }
        self.seek_here(to);
    }

    // moves this computer's own player, kept inside the song, and tells mpris so its clock jumps too
    pub(crate) fn seek_here(&mut self, to: f64) {
        let dur = self.duration();
        let target = if dur > 0.0 { to.clamp(0.0, dur) } else { to.max(0.0) };
        if !self.player.has_song() {
            // when a restored song is paused and not loaded yet, update seek_on_load directly so the bar never snaps back
            if let Some(song_id) = self.current.as_ref().map(|s| s.id.clone()) {
                set_unloaded_seek(&mut self.play.seek_on_load, &mut self.pending_seek, &song_id, target);
                self.play.saved = None;
                self.push_player_mirror(true);
            }
            return;
        }
        self.record_pending_seek(target);
        self.player.seek(target);
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        self.note_mpris_seek(target);
    }

    fn record_pending_seek(&mut self, target: f64) {
        if self.duration() <= 0.0 {
            self.pending_seek = None;
            return;
        }
        self.pending_seek = Some(PendingSeek { at: target, song_id: self.current.as_ref().map(|s| s.id.clone()), since: self.clock_at });
    }

    // a click on a queue row plays that song, here or on the steered phone
    pub(crate) fn play_queued(&mut self, row: usize) {
        match self.steer.as_ref() {
            Some(steer) => {
                if let Some(spot) = steer.spot(row) {
                    self.backend.link_remote_queue("jump", spot);
                }
            }
            None => self.play_index(row),
        }
    }

    pub(crate) fn accept_stream(&mut self, song_id: String, result: Result<Playable, StreamFailure>) {
        let listed = |shell: &Shell| shell.queue.iter().find(|s| s.id == song_id).and_then(|s| s.duration).map(|d| d as f64);
        if self.play.want_now.as_deref() == Some(song_id.as_str()) {
            self.play.want_now = None;
            match result {
                Ok(song) => {
                    let gain = crate::audio::track_gain(
                        self.settings.normalize_volume,
                        song.loudness_db,
                        song.replay_gain,
                        replay_gain_mode(&self.settings),
                    );
                    let duration = song.duration.or(listed(self)).unwrap_or(0.0);
                    self.stream_meta = Some(song.meta);
                    self.player.load(song.buffer, duration, gain);
                    // a song restored from last time carries on from the second it was left at
                    if let Some((_, at)) = self.play.seek_on_load.take_if(|(id, _)| *id == song_id) {
                        if at > 0.0 {
                            self.record_pending_seek(at);
                            self.player.seek(at);
                        }
                    }
                    // the stall clock starts over now the song is here, so the wait for its link isn't counted twice
                    self.play.stall = None;
                    // fetch video after audio lands so /player video formats cached by audio are reused with 0 extra calls
                    self.maybe_request_yt_video(false);
                    let wants_module_hotswap = super::settings_prefs::module_lossless_mode(&self.settings) == "hotswap"
                        && self.modules.list.iter().any(|m| m.enabled && m.plays_songs());
                    let wants_server_hotswap = super::settings_prefs::self_hosted_flac_upgrade(&self.settings)
                        && self
                            .settings_ui
                            .media_servers
                            .accounts
                            .iter()
                            .any(|a| a.account.enabled && a.account.kind.supports_lossless_upgrade());
                    if self.stream_meta.as_ref().is_some_and(|m| m.provider == "YouTube Music")
                        && (wants_module_hotswap || wants_server_hotswap)
                    {
                        if let (Some(cur), Some(src)) = (self.current.clone(), self.player.current_source()) {
                            self.backend.upgrade_stream(cur, src, self.position());
                        }
                    }
                }
                Err(failure) => self.playback_failed(failure),
            }
            return;
        }
        if self.play.want_next.as_deref() == Some(song_id.as_str()) {
            self.play.want_next = None;
            let still_next = self.next_queue_index().and_then(|i| self.queue.get(i)).is_some_and(|s| s.id == song_id);
            if let (Ok(song), true) = (result, still_next) {
                let gain = crate::audio::track_gain(
                    self.settings.normalize_volume,
                    song.loudness_db,
                    song.replay_gain,
                    replay_gain_mode(&self.settings),
                );
                let duration = song.duration.or(listed(self)).unwrap_or(0.0);
                self.queued_stream_meta = Some(song.meta);
                self.player.queue_next(song.buffer, duration, gain);
                self.play.queued_id = Some(song_id);
            }
        }
    }

    // the radio only replaces a queue that's still just the one song it was asked for
    pub(crate) fn accept_next(&mut self, song_id: String, result: Result<NextResult, String>) {
        self.play.more_pending = false;
        let Ok(next) = result else { return };
        if self.queue.len() != 1 || self.queue[0].id != song_id || next.items.len() < 2 {
            return;
        }
        let filter_ai = super::settings_prefs::ai_filter_enabled(&self.settings);
        let mut items: Vec<SongItem> = next
            .items
            .into_iter()
            .filter(|s| s.id == song_id || !filter_ai || !natki_core::ai_filter::looks_ai_song(s, &self.notes.ai_artists))
            .collect();
        for item in &mut items {
            self.notes.dress(item);
        }
        if items.len() < 2 {
            return;
        }
        self.play.radio = Some(Radio { seed: song_id.clone(), continuation: next.continuation.clone() });
        let at = items.iter().position(|s| s.id == song_id).or(next.current_index).unwrap_or(0);
        self.index = at.min(items.len() - 1);
        self.queue = items;
        if self.shuffle {
            self.unshuffled = Some(self.queue.clone());
            self.shuffle_rest();
        }
    }

    // more songs for autoplay, only ones not already in the queue go on the end
    pub(crate) fn accept_more(&mut self, seed: String, result: Result<NextResult, String>) {
        self.play.more_pending = false;
        let resume = std::mem::take(&mut self.play.resume_on_more);
        let next = match result {
            Ok(next) => next,
            Err(_) => {
                self.play.misses += 1;
                if resume {
                    self.player.set_paused(true);
                }
                return;
            }
        };
        let filter_ai = super::settings_prefs::ai_filter_enabled(&self.settings);
        let known: HashSet<&str> = self.queue.iter().map(|s| s.id.as_str()).collect();
        let mut fresh: Vec<SongItem> = next
            .items
            .into_iter()
            .filter(|s| !known.contains(s.id.as_str()))
            .filter(|s| !filter_ai || !natki_core::ai_filter::looks_ai_song(s, &self.notes.ai_artists))
            .collect();
        for item in &mut fresh {
            self.notes.dress(item);
        }
        // a radio page that ran dry makes the next ask start a new radio from the queue's last song
        self.play.radio = next.continuation.map(|c| Radio { seed, continuation: Some(c) });
        if fresh.is_empty() {
            self.play.misses += 1;
            if resume && self.play.misses < AUTOPLAY_MISSES {
                self.play.resume_on_more = true;
                self.ask_more();
            }
            return;
        }
        self.play.misses = 0;
        if let Some(original) = self.unshuffled.as_mut() {
            original.extend(fresh.iter().cloned());
        }
        self.queue.extend(fresh);
        if resume && self.index + 1 < self.queue.len() {
            self.play_index(self.index + 1);
        }
    }

    fn ask_more(&mut self) {
        if self.play.more_pending || self.play.misses >= AUTOPLAY_MISSES {
            return;
        }
        let (seed, continuation) = match &self.play.radio {
            Some(Radio { seed, continuation: Some(c) }) => (seed.clone(), Some(c.clone())),
            // a phone's file or one on this computer has no youtube radio, so the last youtube song in the queue seeds it
            _ => match self.queue.iter().rev().find(|s| s.source.is_none()) {
                Some(last) => (last.id.clone(), None),
                None => return,
            },
        };
        self.play.more_pending = true;
        self.backend.more(&seed, continuation);
    }

    // the audio clock moves in callback sized steps, so this one runs on the frame clock and leans gently toward it and the lyrics' sweep never stutters
    pub(crate) fn tick_clock(&mut self, now: f32) {
        let heard = self.position();
        let guess = if self.playing() { self.clock + (now - self.clock_at).clamp(0.0, 0.1) as f64 } else { heard };
        self.clock = if (guess - heard).abs() > 0.15 { heard } else { guess + (heard - guess) * 0.08 };
        self.clock_at = now;
    }

    // per-song lyrics timing offset in milliseconds, saved beside the song in the library
    pub(crate) fn song_lyrics_offset_ms(&self) -> i32 {
        self.current.as_ref().map_or(0, |s| self.notes.lyrics_offset(&s.id))
    }

    // combined global + per-song lyrics timing offset in milliseconds (positive advances lyrics earlier)
    pub(crate) fn lyrics_offset_ms(&self) -> i32 {
        self.settings.lyrics_offset_ms.saturating_add(self.song_lyrics_offset_ms())
    }

    // the playhead the lyrics view highlights at, shifted by the active timing offset
    pub(crate) fn lyrics_clock(&self) -> f64 {
        (self.clock + self.lyrics_offset_ms() as f64 / 1000.0).max(0.0)
    }

    // seeking by tapping a lyric line undoes the offset so the song lands right on that line
    pub(crate) fn seek_to_lyric(&mut self, lyric_time: f64) {
        self.seek((lyric_time - self.lyrics_offset_ms() as f64 / 1000.0).max(0.0));
    }

    // nudges the current song's lyrics offset by delta_ms, or resets it to 0 when none
    pub(crate) fn adjust_lyrics_offset(&mut self, delta_ms: Option<i32>) {
        let Some(song_id) = self.current.as_ref().map(|s| s.id.clone()) else { return };
        let next = match delta_ms {
            Some(delta) => self.song_lyrics_offset_ms().saturating_add(delta).clamp(-15_000, 15_000),
            None => 0,
        };
        self.notes.set_lyrics_offset(&song_id, next);
        self.backend.set_lyrics_offset(song_id, next);
    }

    // the player's news since the last frame, a song that finished, moved on by itself or couldn't play, and it runs while the window is hidden too
    pub(crate) fn tick_playback(&mut self, now: f32) {
        self.follow_mute();
        self.player.keep_output_alive();
        if let Some(pending) = self.pending_transport {
            if self.player.transport_done_seq().wrapping_sub(pending.seq) < (1u32 << 31) {
                self.pending_transport = None;
                match pending.action {
                    TransportAction::Pause(anchor) => {
                        self.player.set_paused(true);
                        self.player.seek(anchor);
                        self.player.cancel_transport_fx();
                        self.push_player_mirror(true);
                    }
                    TransportAction::Next => {
                        self.player.cancel_transport_fx();
                        self.next_immediate();
                    }
                    TransportAction::Prev => {
                        self.player.cancel_transport_fx();
                        self.previous_immediate();
                    }
                }
            }
        }
        self.keep_session(now);
        let song_id = self.current.as_ref().map(|s| s.id.as_str());
        let (duration, actual) = (self.duration(), self.position());
        resolve_pending_seek(&mut self.pending_seek, song_id, duration, actual, now);
        if self.sleep_timer.tick() {
            if self.steered().is_some() {
                self.backend.link_remote_command("pause", None);
            } else {
                self.player.set_paused(true);
                self.push_player_mirror(true);
            }
            self.toast("Sleep timer finished.".into());
        }
        // the steered phone plays and scrobbles for itself, and nothing here is playing meanwhile
        if self.steer.is_some() {
            return;
        }
        let loop_single = self.repeat == RepeatMode::One || (self.repeat == RepeatMode::All && self.queue.len() <= 1);
        self.player.set_crossfade(if loop_single || self.sleep_timer.is_end_of_song() { 0.0 } else { crossfade_secs(&self.settings) });
        if let Some(message) = self.player.error() {
            if self.alerts.is_new_error(&message) {
                self.playback_failed(StreamFailure::from_raw(&message));
            }
        }
        if self.player.take_switched() {
            // the crossfade (or a gapless join) carried the sound into the queued song
            let at = self.play.queued_id.take().and_then(|q| {
                self.queue
                    .iter()
                    .skip(self.index + 1)
                    .position(|s| s.id == q)
                    .map(|p| self.index + 1 + p)
                    .or_else(|| (self.repeat == RepeatMode::All && self.queue.first().is_some_and(|s| s.id == q)).then_some(0))
            });
            if let Some(at) = at {
                self.index = at;
                self.alerts.forget_error();
                self.play.stall = None;
                if let Some(meta) = self.queued_stream_meta.take() {
                    self.stream_meta = Some(meta);
                }
                if let Some(song) = self.queue.get(at).cloned() {
                    self.begin_song(song);
                }
            }
        }
        if self.player.take_ended() {
            if self.sleep_timer.take_end_of_song() {
                self.player.set_paused(true);
                self.push_player_mirror(true);
                self.toast("Sleep timer paused playback.".into());
            } else if self.repeat == RepeatMode::One {
                // instant in-ram restart with zero network traffic
                self.seek_here(0.0);
            } else if self.index + 1 < self.queue.len() {
                self.next();
            } else if self.repeat == RepeatMode::All && !self.queue.is_empty() {
                if self.queue.len() == 1 {
                    self.seek_here(0.0);
                } else {
                    self.play_index(0);
                }
            } else if autoplay_enabled(&self.settings) {
                self.play.resume_on_more = true;
                self.ask_more();
            } else {
                self.player.set_paused(true);
            }
        }
        self.prefetch_next();
        self.keep_queue_full();
        self.watch_stall(now);
        if self.play.failures > 0 && self.player.position() > PLAYING_AGAIN_SECS {
            self.play.failures = 0;
            self.play.bot_cooldown_until = None;
            self.play.last_failure_was_bot_check = false;
        }
        let (position, duration, playing) = (self.player.position(), self.player.duration(), self.playing());
        self.integrations.tick(&self.backend, &self.settings, crate::shell::integrations::Heard { song: self.current.as_ref(), position, duration, playing }, now);
    }

    // the next song's stream is fetched while this one still has a while to go, so it can fade in (or follow with no gap)
    fn prefetch_next(&mut self) {
        let next_song = self.next_queue_index().and_then(|i| self.queue.get(i)).cloned();
        let next = next_song.as_ref().map(|s| s.id.clone());
        if self.play.queued_id.is_some() && (self.sleep_timer.is_end_of_song() || self.play.queued_id != next) {
            self.player.unqueue();
            self.play.queued_id = None;
            self.queued_stream_meta = None;
        }
        let Some(next) = next else { return };
        if self.sleep_timer.is_end_of_song() || self.current.is_none() || self.steering_remote_name().is_some() {
            return;
        }
        // skip online-only prefetch while cooling down from a YouTube bot-check
        if self.play.bot_cooldown_until.is_some_and(|until| self.clock_at < until)
            && next_song.as_ref().is_some_and(|s| s.source.is_none() && !self.downloads.ids.contains(&s.id))
        {
            return;
        }
        if self.play.queued_id.is_some() || self.play.want_next.is_some() || self.play.want_now.is_some() || !self.player.has_song() {
            return;
        }
        let (position, duration) = (self.player.position(), self.player.duration());
        if duration <= 0.0 || duration - position > PREFETCH_LEAD + self.player.crossfade() as f64 {
            return;
        }
        self.play.want_next = Some(next.clone());
        if let Some(song) = next_song {
            self.backend.stream(&song, high_quality_stream(&self.settings), false);
        }
    }

    fn keep_queue_full(&mut self) {
        // skip radio autoplay requests while repeating so looped queues/tracks stay fixed and save network calls
        if self.repeat != RepeatMode::Off || !autoplay_enabled(&self.settings) || self.current.is_none() || self.steering_remote_name().is_some() {
            return;
        }
        if self.queue.len() > self.index + AUTOPLAY_AHEAD {
            return;
        }
        self.ask_more();
    }

    // a song that's meant to be playing but hasn't moved for the skip timeout counts as failed
    fn watch_stall(&mut self, now: f32) {
        // a song waiting on the sound output after a switch has its own retries, so it isn't skipped as a stuck download
        if !self.playing() || self.player.error().is_some() || self.player.output_stalled() || self.player.speaker_idle() {
            self.play.stall = None;
            return;
        }
        let timeout = pref_f32(&self.settings, &["playback", "skipTimeoutSecs"], 12.0).clamp(5.0, 60.0);
        // without this a slow answer from youtube got the song skipped before the backend could even say why
        let timeout = if self.player.has_song() { timeout } else { timeout.max(LINK_WAIT_SECS) };
        let at = self.player.position();
        match self.play.stall {
            Some((was, since)) if (at - was).abs() < 0.01 => {
                if now - since > timeout {
                    self.play.stall = None;
                    let message = if at < 0.5 { "This song took too long to start." } else { "This song stopped loading partway through." };
                    self.playback_failed(StreamFailure::from_raw(message));
                }
            }
            _ => self.play.stall = Some((at, now)),
        }
    }

    // a song that couldn't play, the popup says so and the next song starts, unless people asked otherwise or the last few failed too
    pub(crate) fn playback_failed(&mut self, failure: StreamFailure) {
        let StreamFailure { kind, message } = failure;
        let (title, song_id) = self.current.as_ref().map_or_else(|| ("This song".to_string(), String::new()), |s| (s.title.clone(), s.id.clone()));
        crate::diag::log(&format!("couldn't play {song_id} ({kind:?}): {message}"));
        self.player.stop();
        self.play.want_now = None;
        let bot_check = kind.is_bot_check() || is_bot_check_error(&message);
        self.play.last_failure_was_bot_check = bot_check;
        self.play.failures = self.play.failures.saturating_add(1);
        if bot_check || matches!(kind, StreamErrorKind::RateLimited { .. }) {
            let secs = kind.cooldown_secs().unwrap_or(45) as f32;
            self.play.bot_cooldown_until = Some(self.clock_at + secs);
        } else if self.play.failures >= FAILURES_BEFORE_FRESH_START {
            self.start_fresh();
        }
        // a run of failures or a bot-check stops here instead of skipping through the whole queue
        let in_a_row = self.play.failures >= FAILURES_BEFORE_STOP;
        let auto_skip = should_auto_skip(self.play.failures, pref_bool(&self.settings, &["playback", "disableAutoSkip"], false), &message);
        // worded in the app's language before other sentences join it, a joined text only matches as a whole
        let message = crate::i18n::tr(message.into()).into_owned();
        let actions = alert_actions_for_failure(
            &kind,
            self.accounts.ytmusic.connected,
            super::settings_prefs::yt_auth_playback(&self.settings),
        );
        if auto_skip && self.index + 1 < self.queue.len() {
            let failed = self.index;
            self.play_index(failed + 1);
            self.alerts.raise_about(failed, Alert::styled(
                AlertTone::Info,
                "next",
                format!("Skipped \u{201c}{title}\u{201d}"),
                format!("{message} Playing the next song."),
                vec![AlertAction::Retry, AlertAction::Dismiss],
            ));
        } else {
            let (tone, ic) = match kind {
                StreamErrorKind::BotCheck { .. } | StreamErrorKind::RateLimited { .. } => (AlertTone::Warn, "clock"),
                StreamErrorKind::AuthExpired | StreamErrorKind::PremiumOrAgeRestricted => (AlertTone::Warn, "lock"),
                StreamErrorKind::CdnForbidden { .. } | StreamErrorKind::GeoOrUnavailable => (AlertTone::Warn, "music"),
                StreamErrorKind::Network => (AlertTone::Warn, "info"),
                StreamErrorKind::Other => (AlertTone::Error, "music"),
            };
            let message = if in_a_row {
                format!("{message} The last few songs didn't play either, so playback stopped here instead of skipping on.")
            } else {
                message
            };
            self.alerts.raise_about(self.index, Alert::styled(tone, ic, format!("Couldn't play \u{201c}{title}\u{201d}"), message, actions));
        }
    }

    // what reopening the app used to fix, a new speaker and decoder, new connections to youtube and no song fetched early over the old ones
    fn start_fresh(&mut self) {
        self.player.reset();
        self.backend.recover();
        self.play.want_next = None;
        self.play.queued_id = None;
        self.queued_stream_meta = None;
    }

    // what the popup's buttons do for a song that failed
    pub(crate) fn alert_action(&mut self, action: AlertAction) {
        let song = self.alerts.dismiss();
        match action {
            AlertAction::Retry => {
                if let Some(i) = song.filter(|i| *i < self.queue.len()) {
                    // keep valid stream_cache and visitor state intact when retrying after a bot check
                    if !self.play.last_failure_was_bot_check {
                        self.start_fresh();
                    }
                    self.start_index(i, !self.play.last_failure_was_bot_check);
                }
            }
            AlertAction::Skip => self.next(),
            AlertAction::SignInYouTube | AlertAction::EnableYouTubePlayback => {
                self.settings_ui.open_at(super::settings_prefs::Category::Integrations, &self.backend);
                self.settings_ui.integrations.sub = Some("youtube_music");
            }
            AlertAction::SwitchIpVersion => {
                let next = if network_ip_version(&self.settings) == "v4" { "v6" } else { "v4" };
                set_pref(&mut self.settings, &["network", "ipVersion"], serde_json::json!(next));
                self.settings_ui.proxy_synced = false;
                self.backend.update_settings(self.settings.clone());
                self.play.bot_cooldown_until = None;
                self.toast(if next == "v4" { "Switched to IPv4. Retrying...".into() } else { "Switched to IPv6. Retrying...".into() });
                if let Some(i) = song.filter(|i| *i < self.queue.len()) {
                    self.start_index(i, true);
                }
            }
            AlertAction::ResetYouTubeSession => {
                self.backend.reset_youtube_session();
                self.play.bot_cooldown_until = None;
                if let Some(i) = song.filter(|i| *i < self.queue.len()) {
                    self.start_index(i, true);
                }
            }
            AlertAction::Dismiss => {}
        }
    }
}

pub(crate) fn alert_actions_for_failure(
    kind: &StreamErrorKind,
    yt_connected: bool,
    yt_auth_playback: bool,
) -> Vec<AlertAction> {
    match kind {
        StreamErrorKind::BotCheck { both_ip_blocked: true, .. } if !yt_auth_playback && yt_connected => {
            vec![AlertAction::EnableYouTubePlayback, AlertAction::Retry]
        }
        StreamErrorKind::BotCheck { both_ip_blocked: true, .. } if !yt_auth_playback => {
            vec![AlertAction::SignInYouTube, AlertAction::Retry]
        }
        StreamErrorKind::BotCheck { both_ip_blocked: false, .. } => {
            vec![AlertAction::SwitchIpVersion, AlertAction::Retry]
        }
        StreamErrorKind::BotCheck { both_ip_blocked: true, .. } => {
            vec![AlertAction::SwitchIpVersion, AlertAction::ResetYouTubeSession, AlertAction::Retry]
        }
        StreamErrorKind::AuthExpired | StreamErrorKind::PremiumOrAgeRestricted => {
            vec![AlertAction::SignInYouTube, AlertAction::Skip, AlertAction::Retry]
        }
        StreamErrorKind::RateLimited { .. } => {
            vec![AlertAction::SwitchIpVersion, AlertAction::Skip, AlertAction::Retry]
        }
        StreamErrorKind::CdnForbidden { .. } => {
            vec![AlertAction::ResetYouTubeSession, AlertAction::Skip, AlertAction::Retry]
        }
        StreamErrorKind::Network | StreamErrorKind::GeoOrUnavailable | StreamErrorKind::Other => {
            vec![AlertAction::Skip, AlertAction::Retry]
        }
    }
}

// the player's sound output errors, the ones that mean every song will fail until the speakers or headphones are sorted
impl Shell {
    // the queue from last time comes back paused on the same song and second, and play carries on from there
    pub(crate) fn restore_session(&mut self, session: Option<PlayerSession>) {
        let Some(session) = session else { return };
        if !pref_bool(&self.settings, &["playback", "rememberState"], true) || self.current.is_some() || !self.queue.is_empty() {
            return;
        }
        let Some(song) = session.queue.get(session.index).cloned() else { return };
        let at = session.position.max(0.0);
        self.play.saved = Some((song.id.clone(), session.index, session.queue.len(), true));
        self.play.saved_at = self.clock_at;
        self.play.seek_on_load = (at >= 1.0).then(|| (song.id.clone(), at));
        let mut song = song;
        self.notes.dress(&mut song);
        self.queue = session.queue;
        self.index = session.index;
        self.current = Some(song);
        self.apply_song_tuning();
        self.push_player_mirror(true);
    }

    // the second a restored song will start from while nothing is loaded yet, so the player shows where it was left
    fn restored_at(&self) -> Option<f64> {
        if self.player.has_song() || self.steered().is_some() {
            return None;
        }
        let (id, at) = self.play.seek_on_load.as_ref()?;
        self.current.as_ref().is_some_and(|s| s.id == *id).then_some(*at)
    }

    // writes the queue and the playhead down when the song or the queue changes, on pause, and every few seconds while playing
    fn keep_session(&mut self, now: f32) {
        if self.steer.is_some() || !pref_bool(&self.settings, &["playback", "rememberState"], true) {
            return;
        }
        let Some(song) = self.current.as_ref() else { return };
        let key = (song.id.clone(), self.index, self.queue.len(), !self.playing());
        let changed = self.play.saved.as_ref() != Some(&key);
        if !changed && (key.3 || now - self.play.saved_at < SESSION_SAVE_SECS) {
            return;
        }
        let session = PlayerSession { queue: self.queue.clone(), index: self.index, position: self.position(), title: Some(song.title.clone()) };
        self.play.saved = Some(key);
        self.play.saved_at = now;
        self.backend.save_session(session);
    }
}

pub(super) struct SeekDrag {
    pub(super) id: crate::ui::Id,
    pub(super) at: f64,
    song_id: Option<String>,
}

// short-lived target held after releasing/clicking seek so the bar never snaps back before decode.rs flushes
pub(super) struct PendingSeek {
    pub(super) at: f64,
    song_id: Option<String>,
    since: f32,
}

const PENDING_SEEK_HOLD_SECS: f32 = 0.75;
const PENDING_SEEK_MATCH_SECS: f64 = 0.35;

fn set_unloaded_seek(seek_on_load: &mut Option<(String, f64)>, pending_seek: &mut Option<PendingSeek>, song_id: &str, target: f64) {
    *seek_on_load = Some((song_id.to_string(), target.max(0.0)));
    *pending_seek = None;
}

fn resolve_pending_seek(state: &mut Option<PendingSeek>, song_id: Option<&str>, duration: f64, actual_pos: f64, now: f32) {
    let Some(pending) = state.as_ref() else { return };
    let elapsed = now - pending.since;
    let same_song = pending.song_id.as_deref() == song_id;
    let caught_up = (actual_pos - pending.at).abs() <= PENDING_SEEK_MATCH_SECS;
    let expired = !(0.0..PENDING_SEEK_HOLD_SECS).contains(&elapsed);
    if !same_song || duration <= 0.0 || caught_up || expired {
        *state = None;
    }
}

// pure state machine for seek-bar drag scrubbing: previews while held, commits once on release, cancels if the track changed
fn advance_seek_drag(
    state: &mut Option<SeekDrag>,
    song_id: Option<&str>,
    duration: f64,
    fallback_pos: f64,
    active: Option<(crate::ui::Id, Option<f64>)>,
    release_pos: Option<f64>,
    clicked_pos: Option<f64>,
) -> Option<f64> {
    if duration <= 0.0 {
        *state = None;
        return None;
    }
    if let Some((sid, maybe_at)) = active {
        let prev = state.as_ref().filter(|d| d.id == sid && d.song_id.as_deref() == song_id).map(|d| d.at);
        let at = maybe_at.or(prev).unwrap_or(fallback_pos).clamp(0.0, duration);
        *state = Some(SeekDrag { id: sid, at, song_id: song_id.map(str::to_owned) });
        return None;
    }
    if let Some(drag) = state.take() {
        if drag.song_id.as_deref() == song_id {
            return Some(release_pos.unwrap_or(drag.at).clamp(0.0, duration));
        }
        return None;
    }
    clicked_pos.map(|at| at.clamp(0.0, duration))
}

fn is_output_error(message: &str) -> bool {
    message.contains("sound output") || message.contains("Couldn't set up playback")
}

fn is_bot_check_error(message: &str) -> bool {
    natki_core::youtube::innertube::InnerTube::is_bot_check_error(message)
}

fn should_auto_skip(failures: u8, disable_auto_skip: bool, message: &str) -> bool {
    failures < FAILURES_BEFORE_STOP && !disable_auto_skip && !is_output_error(message) && !is_bot_check_error(message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn double_speed_ends_with_its_song() {
        let mut play = PlayQueue::default();
        play.toggle_fast("a");
        assert_eq!(play.speed_for(Some("a"), 1.25), DOUBLE_SPEED);
        assert_eq!(play.speed_for(Some("b"), 0.8), 0.8);
        // coming back to it later is a fresh start
        assert_eq!(play.speed_for(Some("a"), 1.25), 1.25);
        play.toggle_fast("a");
        play.toggle_fast("a");
        assert_eq!(play.speed_for(Some("a"), 1.25), 1.25);
    }

    #[test]
    fn should_auto_skip_stops_immediately_on_bot_check() {
        let bot_msg = "YouTube is checking this isn't a bot. Wait a moment, check your VPN/network, or play Offline/Local music.";
        assert!(!should_auto_skip(1, false, bot_msg));
        assert!(!should_auto_skip(1, false, "Sign in to confirm you're not a bot"));
        assert!(!should_auto_skip(1, false, "Couldn't set up playback"));
        assert!(should_auto_skip(1, false, "YouTube restricted direct playback for this video."));
        assert!(!should_auto_skip(1, true, "YouTube restricted direct playback for this video."));
        assert!(!should_auto_skip(FAILURES_BEFORE_STOP, false, "YouTube restricted direct playback for this video."));
    }

    #[test]
    fn seek_drag_previews_and_commits_once_on_release() {
        let sid = crate::ui::id("pill-seek");
        let mut drag = None;

        // press & drag across the bar previews without seeking yet
        assert_eq!(advance_seek_drag(&mut drag, Some("song-1"), 200.0, 10.0, Some((sid, Some(45.0))), None, None), None);
        assert_eq!(drag.as_ref().map(|d| d.at), Some(45.0));

        // dragging outside vertically keeps the bar active with the latest clamped X position
        assert_eq!(advance_seek_drag(&mut drag, Some("song-1"), 200.0, 10.0, Some((sid, Some(260.0))), None, None), None);
        assert_eq!(drag.as_ref().map(|d| d.at), Some(200.0));

        // pointer missing transiently keeps the previous preview rather than snapping back
        assert_eq!(advance_seek_drag(&mut drag, Some("song-1"), 200.0, 10.0, Some((sid, None)), None, None), None);
        assert_eq!(drag.as_ref().map(|d| d.at), Some(200.0));

        // release commits once at the latest position (even if pointer left the bar)
        assert_eq!(advance_seek_drag(&mut drag, Some("song-1"), 200.0, 10.0, None, Some(132.5), None), Some(132.5));
        assert!(drag.is_none());

        // a second tick after release must not commit again
        assert_eq!(advance_seek_drag(&mut drag, Some("song-1"), 200.0, 10.0, None, None, None), None);
    }

    #[test]
    fn mini_seek_drag_previews_and_commits_once_on_release() {
        let sid = crate::ui::id("mini-seek");
        let mut drag = None;
        assert_eq!(advance_seek_drag(&mut drag, Some("song-mini"), 180.0, 0.0, Some((sid, Some(30.0))), None, None), None);
        assert_eq!(drag.as_ref().map(|d| d.id), Some(sid));
        assert_eq!(drag.as_ref().map(|d| d.at), Some(30.0));
        assert_eq!(advance_seek_drag(&mut drag, Some("song-mini"), 180.0, 0.0, None, Some(90.0), None), Some(90.0));
        assert!(drag.is_none());
    }

    #[test]
    fn seek_drag_handles_single_frame_click_and_song_change() {
        let sid = crate::ui::id("fp-seek");
        let mut drag = None;

        // single-frame tap (pressed + released before dragging tick) still seeks
        assert_eq!(advance_seek_drag(&mut drag, Some("song-1"), 120.0, 0.0, None, None, Some(60.0)), Some(60.0));

        // changing songs mid-drag cancels the stale seek cleanly
        assert_eq!(advance_seek_drag(&mut drag, Some("song-1"), 120.0, 0.0, Some((sid, Some(90.0))), None, None), None);
        assert_eq!(advance_seek_drag(&mut drag, Some("song-2"), 180.0, 0.0, None, Some(90.0), None), None);
        assert!(drag.is_none());

        // zero duration clears any active drag without seeking
        assert_eq!(advance_seek_drag(&mut drag, Some("song-2"), 180.0, 0.0, Some((sid, Some(30.0))), None, None), None);
        assert_eq!(advance_seek_drag(&mut drag, Some("song-2"), 0.0, 0.0, None, Some(30.0), None), None);
        assert!(drag.is_none());
    }

    #[test]
    fn unloaded_restored_seek_updates_target_without_pending_snap_back() {
        let mut seek_on_load = Some(("song-1".to_string(), 120.0));
        let mut pending = Some(PendingSeek { at: 120.0, song_id: Some("song-1".to_string()), since: 1.0 });

        set_unloaded_seek(&mut seek_on_load, &mut pending, "song-1", 30.0);
        assert_eq!(seek_on_load, Some(("song-1".to_string(), 30.0)));
        assert!(pending.is_none());

        set_unloaded_seek(&mut seek_on_load, &mut pending, "song-1", 0.0);
        assert_eq!(seek_on_load, Some(("song-1".to_string(), 0.0)));
        assert!(pending.is_none());
    }

    #[test]
    fn pending_seek_holds_until_audio_catches_up() {
        let mut pending = Some(PendingSeek { at: 45.0, song_id: Some("song-1".into()), since: 10.0 });

        // old audio position right after release keeps the target held
        resolve_pending_seek(&mut pending, Some("song-1"), 200.0, 12.0, 10.05);
        assert_eq!(pending.as_ref().map(|p| p.at), Some(45.0));

        // transient overshoot while flushing still stays held
        resolve_pending_seek(&mut pending, Some("song-1"), 200.0, 57.0, 10.10);
        assert_eq!(pending.as_ref().map(|p| p.at), Some(45.0));

        // clears immediately once audio catches up close to target
        resolve_pending_seek(&mut pending, Some("song-1"), 200.0, 45.12, 10.15);
        assert!(pending.is_none());
    }

    #[test]
    fn pending_seek_clears_on_timeout_song_change_or_zero_duration() {
        // timeout expires stale seek
        let mut pending = Some(PendingSeek { at: 90.0, song_id: Some("song-1".into()), since: 5.0 });
        resolve_pending_seek(&mut pending, Some("song-1"), 200.0, 10.0, 5.0 + PENDING_SEEK_HOLD_SECS);
        assert!(pending.is_none());

        // backward clock jump also expires cleanly instead of sticking
        let mut pending = Some(PendingSeek { at: 90.0, song_id: Some("song-1".into()), since: 5.0 });
        resolve_pending_seek(&mut pending, Some("song-1"), 200.0, 10.0, 4.9);
        assert!(pending.is_none());

        // song change clears immediately
        let mut pending = Some(PendingSeek { at: 90.0, song_id: Some("song-1".into()), since: 5.0 });
        resolve_pending_seek(&mut pending, Some("song-2"), 200.0, 0.0, 5.05);
        assert!(pending.is_none());

        // zero duration clears immediately
        let mut pending = Some(PendingSeek { at: 90.0, song_id: Some("song-1".into()), since: 5.0 });
        resolve_pending_seek(&mut pending, Some("song-1"), 0.0, 0.0, 5.05);
        assert!(pending.is_none());
    }

    #[test]
    fn repeat_mode_cycles_icons_and_wire_mappings() {
        let m = RepeatMode::Off;
        assert!(!m.is_on());
        assert_eq!(m.icon(), "repeat");
        assert_eq!(m.next(), RepeatMode::All);
        assert_eq!(RepeatMode::All.next(), RepeatMode::One);
        assert_eq!(RepeatMode::One.next(), RepeatMode::Off);
        assert_eq!(RepeatMode::One.icon(), "repeatOne");
        assert!(RepeatMode::All.is_on() && RepeatMode::One.is_on());

        // Natki Link: 0 = off, 1 = one, 2 = all
        for mode in [RepeatMode::Off, RepeatMode::All, RepeatMode::One] {
            assert_eq!(RepeatMode::from_link_wire(mode.to_link_wire()), mode);
            assert_eq!(RepeatMode::from_mcp_wire(mode.to_mcp_wire()), mode);
        }
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        {
            assert_eq!(RepeatMode::from_mpris(RepeatMode::Off.to_mpris()), RepeatMode::Off);
            assert_eq!(RepeatMode::from_mpris(RepeatMode::One.to_mpris()), RepeatMode::One);
            assert_eq!(RepeatMode::All.to_mpris(), crate::mpris::MprisLoop::None);
        }
        assert_eq!(RepeatMode::One.to_link_wire(), 1);
        assert_eq!(RepeatMode::All.to_link_wire(), 2);
        assert_eq!(RepeatMode::All.to_mcp_wire(), 1);
        assert_eq!(RepeatMode::One.to_mcp_wire(), 2);
    }

    #[test]
    fn next_queue_index_respects_repeat_modes() {
        assert_eq!(next_queue_index_for(RepeatMode::Off, 0, 3), Some(1));
        assert_eq!(next_queue_index_for(RepeatMode::Off, 2, 3), None);
        assert_eq!(next_queue_index_for(RepeatMode::All, 2, 3), Some(0));
        assert_eq!(next_queue_index_for(RepeatMode::All, 0, 1), None);
        assert_eq!(next_queue_index_for(RepeatMode::One, 0, 3), None);
        assert_eq!(next_queue_index_for(RepeatMode::All, 0, 0), None);
    }

    #[test]
    fn build_shuffled_queue_preserves_songs_varies_start_and_avoids_current() {
        let make = |id: &str| SongItem {
            id: id.into(),
            title: id.into(),
            artists: vec![],
            album: None,
            duration: Some(180),
            thumbnail: String::new(),
            explicit: false,
            music_video_type: None,
            source: None,
        };
        let songs: Vec<SongItem> = (0..8).map(|i| make(&format!("s{i}"))).collect();
        assert!(build_shuffled_queue(&[], None, 42).is_empty());
        assert_eq!(build_shuffled_queue(&songs[..1], Some("s0"), 42).len(), 1);

        let mut expected: Vec<String> = songs.iter().map(|s| s.id.clone()).collect();
        expected.sort();

        let mut first_ids = std::collections::HashSet::new();
        for seed in [1u64, 7, 13, 99, 12345, 987654321] {
            let q = build_shuffled_queue(&songs, Some("s0"), seed);
            assert_eq!(q.len(), songs.len());
            assert_ne!(q[0].id, "s0");
            let mut actual: Vec<String> = q.iter().map(|s| s.id.clone()).collect();
            actual.sort();
            assert_eq!(actual, expected);
            first_ids.insert(q[0].id.clone());
        }
        assert!(first_ids.len() > 1, "shuffled start song should vary with seed");
    }

    #[test]
    fn insert_or_replace_preview_preserves_queue_and_reuses_single_slot() {
        let make = |id: &str| SongItem {
            id: id.into(),
            title: id.into(),
            artists: vec![],
            album: None,
            duration: Some(180),
            thumbnail: String::new(),
            explicit: false,
            music_video_type: None,
            source: None,
        };
        // empty queue -> push at 0
        let mut q = Vec::new();
        assert_eq!(insert_or_replace_preview(&mut q, 0, None, make("p1")), 0);
        assert_eq!(q.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), vec!["p1"]);

        // existing queue -> insert right after current without wiping upcoming songs
        let mut q = vec![make("a"), make("b"), make("c")];
        let at = insert_or_replace_preview(&mut q, 1, None, make("p1"));
        assert_eq!(at, 2);
        assert_eq!(q.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), vec!["a", "b", "p1", "c"]);

        // previewing another candidate replaces the single preview slot in-place
        let at2 = insert_or_replace_preview(&mut q, at, Some("p1"), make("p2"));
        assert_eq!(at2, 2);
        assert_eq!(q.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), vec!["a", "b", "p2", "c"]);
    }
}

pub(crate) fn insert_or_replace_preview(
    queue: &mut Vec<SongItem>,
    index: usize,
    prev_preview_id: Option<&str>,
    song: SongItem,
) -> usize {
    if queue.is_empty() {
        queue.push(song);
        return 0;
    }
    if prev_preview_id.is_some_and(|pid| queue.get(index).is_some_and(|s| s.id == pid)) {
        queue[index] = song;
        return index;
    }
    let at = (index + 1).min(queue.len());
    queue.insert(at, song);
    at
}

// a small xorshift seeded from the clock and list length; nothing here needs cryptographic randomness
fn next_shuffle_seed(len: usize) -> u64 {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0x9e37_79b9, |d| d.as_nanos() as u64);
    (nanos ^ (len as u64).wrapping_mul(0x517c_c1b7_2722_0a95)) | 1
}

fn next_xorshift(seed: &mut u64) -> u64 {
    if *seed == 0 {
        *seed = 0x9e37_79b9;
    }
    *seed ^= *seed << 13;
    *seed ^= *seed >> 7;
    *seed ^= *seed << 17;
    *seed
}

fn shuffle_slice(slice: &mut [SongItem], seed: &mut u64) {
    for i in (1..slice.len()).rev() {
        let j = (next_xorshift(seed) % (i as u64 + 1)) as usize;
        slice.swap(i, j);
    }
}

pub(crate) fn build_shuffled_queue(songs: &[SongItem], avoid_first_id: Option<&str>, mut seed: u64) -> Vec<SongItem> {
    if songs.len() <= 1 {
        return songs.to_vec();
    }
    let mut out = songs.to_vec();
    let mut start_idx = (next_xorshift(&mut seed) % out.len() as u64) as usize;
    if avoid_first_id.is_some_and(|id| out[start_idx].id == id) {
        start_idx = (start_idx + 1) % out.len();
    }
    out.swap(0, start_idx);
    shuffle_slice(&mut out[1..], &mut seed);
    out
}

#[cfg(test)]
mod phase2_alert_tests {
    use super::*;

    #[test]
    fn alert_actions_adapt_to_error_kind_and_login_state() {
        assert_eq!(
            alert_actions_for_failure(&StreamErrorKind::BotCheck { cooldown_secs: Some(45), both_ip_blocked: false }, false, false),
            vec![AlertAction::SwitchIpVersion, AlertAction::Retry]
        );
        assert_eq!(
            alert_actions_for_failure(&StreamErrorKind::BotCheck { cooldown_secs: Some(45), both_ip_blocked: true }, false, false),
            vec![AlertAction::SignInYouTube, AlertAction::Retry]
        );
        assert_eq!(
            alert_actions_for_failure(&StreamErrorKind::BotCheck { cooldown_secs: Some(45), both_ip_blocked: true }, true, false),
            vec![AlertAction::EnableYouTubePlayback, AlertAction::Retry]
        );
        assert_eq!(
            alert_actions_for_failure(&StreamErrorKind::BotCheck { cooldown_secs: Some(45), both_ip_blocked: true }, true, true),
            vec![AlertAction::SwitchIpVersion, AlertAction::ResetYouTubeSession, AlertAction::Retry]
        );
        assert_eq!(
            alert_actions_for_failure(&StreamErrorKind::AuthExpired, true, false),
            vec![AlertAction::SignInYouTube, AlertAction::Skip, AlertAction::Retry]
        );
        assert_eq!(
            alert_actions_for_failure(&StreamErrorKind::RateLimited { retry_after_secs: Some(60) }, false, false),
            vec![AlertAction::SwitchIpVersion, AlertAction::Skip, AlertAction::Retry]
        );
        assert_eq!(
            alert_actions_for_failure(&StreamErrorKind::CdnForbidden { cooldown_secs: Some(60) }, false, false),
            vec![AlertAction::ResetYouTubeSession, AlertAction::Skip, AlertAction::Retry]
        );
        assert_eq!(
            alert_actions_for_failure(&StreamErrorKind::Network, false, false),
            vec![AlertAction::Skip, AlertAction::Retry]
        );
    }
}
