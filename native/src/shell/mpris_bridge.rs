// the shell's side of the media controls, mpris on linux and applescript on macos, turning their commands into playback and keeping what they show in step

use std::time::{Duration, Instant};

#[cfg(target_os = "linux")]
use super::WindowRequest;
use super::{RepeatMode, Shell};
use crate::mpris::{estimated_position_secs, MprisCommand, MprisPlayback, MprisService, MprisSnapshot, MprisTrack};

// how far the reported position may drift from mpris's own clock before it hears the real one
const DRIFT: f64 = 0.4;
// how often a playing song's position is sent anyway, so the clock never wanders far
const REFRESH: Duration = Duration::from_secs(5);
// a seek waits for the player this long before mpris goes back to the player's own position
const SEEK_HOLD: Duration = Duration::from_secs(2);

#[derive(Default)]
pub(crate) struct MprisState {
    service: Option<MprisService>,
    // bumped whenever the position jumps, so mpris sends its seeked signal
    seek_seq: u64,
    // where a seek was asked to land, shown until the player catches up so the bar doesn't snap back
    seek_hold: Option<(f64, Instant)>,
    last_sent: Option<MprisSnapshot>,
}

impl Shell {
    pub fn start_mpris(&mut self) {
        self.mpris.service = Some(MprisService::start(self.wake.clone()));
        self.sync_mpris();
    }

    pub(crate) fn note_mpris_seek(&mut self, target: f64) {
        self.mpris.seek_seq = self.mpris.seek_seq.wrapping_add(1);
        self.mpris.seek_hold = Some((target, Instant::now()));
    }

    pub(crate) fn clear_mpris_seek_hold(&mut self) {
        self.mpris.seek_hold = None;
    }

    // runs what the desktop's media controls asked for since the last frame
    pub(crate) fn poll_mpris(&mut self) {
        let Some(service) = self.mpris.service.as_mut() else { return };
        let cmds: Vec<MprisCommand> = service.poll_commands().collect();
        for cmd in cmds {
            match cmd {
                // raise goes through the tray's show, which also brings back a window hidden to the tray
                #[cfg(target_os = "linux")]
                MprisCommand::Raise => self.window_request = Some(WindowRequest::Show),
                #[cfg(target_os = "linux")]
                MprisCommand::Quit => self.window_request = Some(WindowRequest::Quit),
                _ if self.profiles.gate => {}
                MprisCommand::Play => self.resume_or_retry(),
                MprisCommand::Pause => self.pause_playback(),
                MprisCommand::PlayPause => self.toggle_play(),
                MprisCommand::Stop => self.stop_playback(),
                MprisCommand::Next => self.next(),
                MprisCommand::Previous => self.previous(),
                MprisCommand::SeekOffset(offset) => {
                    let dur = self.player.duration();
                    let target = self.mpris_position() + offset;
                    if dur > 0.0 && target >= dur {
                        self.next();
                    } else {
                        self.seek(target.max(0.0));
                    }
                }
                MprisCommand::SeekTo(pos) => self.seek(pos),
                MprisCommand::SetLoop(mode) => {
                    self.repeat = RepeatMode::from_mpris(mode);
                    self.push_player_mirror(true);
                }
                MprisCommand::SetShuffle(on) => {
                    self.set_shuffle(on);
                    self.push_player_mirror(true);
                }
                MprisCommand::SetVolume(vol) => {
                    self.player.set_volume(vol.clamp(0.0, 1.0) as f32);
                    self.save_volume();
                }
            }
        }
    }

    // sends mpris the player's state, only when something it shows changed or its clock drifted
    pub(crate) fn sync_mpris(&mut self) {
        if self.mpris.service.is_none() {
            return;
        }
        let now = Instant::now();
        let snapshot = self.mpris_snapshot(now);
        if !should_publish(self.mpris.last_sent.as_ref(), &snapshot, now) {
            return;
        }
        self.mpris.last_sent = Some(snapshot.clone());
        if let Some(service) = &self.mpris.service {
            service.publish(snapshot);
        }
    }

    fn mpris_position(&self) -> f64 {
        self.mpris.seek_hold.map_or_else(|| self.player.position().max(0.0), |(target, _)| target)
    }

    // the position to report, holding a fresh seek's target and noticing jumps mpris should hear about
    fn resolve_mpris_position(&mut self, song_id: Option<&str>, playback: MprisPlayback, now: Instant) -> f64 {
        let prev_id = self.mpris.last_sent.as_ref().and_then(|s| s.track.as_ref()).map(|t| t.id.as_str());
        if song_id != prev_id {
            self.mpris.seek_hold = None;
        }
        if playback == MprisPlayback::Stopped && song_id.is_none() {
            self.mpris.seek_hold = None;
            return 0.0;
        }
        let actual = self.player.position().max(0.0);
        if let Some((target, at)) = self.mpris.seek_hold {
            if (actual - target).abs() <= 1.2 || at.elapsed() > SEEK_HOLD {
                self.mpris.seek_hold = None;
                return actual;
            }
            return target;
        }
        if let Some(prev) = &self.mpris.last_sent {
            let same_track = prev.track.as_ref().map(|t| t.id.as_str()) == song_id;
            if same_track && playback != MprisPlayback::Stopped && (actual - estimated_position_secs(prev, now)).abs() > 1.5 {
                self.mpris.seek_seq = self.mpris.seek_seq.wrapping_add(1);
            }
        }
        actual
    }

    fn mpris_snapshot(&mut self, now: Instant) -> MprisSnapshot {
        let has_track = self.current.is_some();
        let playback = if !has_track || (!self.player.has_song() && self.play.want_now.is_none()) {
            MprisPlayback::Stopped
        } else if self.playing() {
            MprisPlayback::Playing
        } else {
            MprisPlayback::Paused
        };
        let clock_running = playback == MprisPlayback::Playing && self.player.has_song() && !self.player.buffering();
        let song_id = self.current.as_ref().map(|s| s.id.clone());
        let position_secs = self.resolve_mpris_position(song_id.as_deref(), playback, now);
        let player_dur = self.player.duration();
        let track = self.current.as_ref().map(|s| MprisTrack {
            id: s.id.clone(),
            title: s.title.clone(),
            artists: s.artists.iter().map(|a| a.name.trim()).filter(|n| !n.is_empty()).map(str::to_string).collect(),
            album: s.album.as_ref().map(|a| a.name.clone()).unwrap_or_default(),
            art_url: s.thumbnail.clone(),
            duration_secs: if player_dur.is_finite() && player_dur > 0.0 { Some(player_dur) } else { s.duration.filter(|d| *d > 0).map(|d| d as f64) },
        });
        MprisSnapshot {
            playback,
            clock_running,
            track,
            position_secs,
            measured_at: now,
            seek_seq: self.mpris.seek_seq,
            loop_mode: self.repeat.to_mpris(),
            shuffle: self.shuffle,
            volume: self.player.volume() as f64,
            can_next: self.can_go_next(),
            can_prev: has_track,
            can_play: has_track,
            can_pause: has_track && playback != MprisPlayback::Stopped,
            can_seek: has_track && self.player.has_song() && player_dur > 0.0,
            can_control: !self.profiles.gate,
        }
    }
}

// true when mpris would show something different, or its own clock has drifted from the player's
fn should_publish(last_sent: Option<&MprisSnapshot>, next: &MprisSnapshot, now: Instant) -> bool {
    let Some(prev) = last_sent else { return true };
    let same_fields = prev.playback == next.playback
        && prev.clock_running == next.clock_running
        && prev.track == next.track
        && prev.seek_seq == next.seek_seq
        && prev.loop_mode == next.loop_mode
        && prev.shuffle == next.shuffle
        && (prev.volume - next.volume).abs() <= 1e-4
        && prev.can_next == next.can_next
        && prev.can_prev == next.can_prev
        && prev.can_play == next.can_play
        && prev.can_pause == next.can_pause
        && prev.can_seek == next.can_seek
        && prev.can_control == next.can_control;
    if !same_fields {
        return true;
    }
    (next.position_secs - estimated_position_secs(prev, now)).abs() > DRIFT || (next.clock_running && now.saturating_duration_since(prev.measured_at) >= REFRESH)
}
