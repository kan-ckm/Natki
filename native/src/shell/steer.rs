// while this computer steers a phone, its own player shows the phone's song, queue and lyrics and every control goes to the phone, and this computer's queue waits aside until it stops

use super::{LyricsState, RepeatMode, Shell};
use crate::backend::LyricsPick;
use natki_core::link::RemoteView;
use natki_core::youtube::models::SongItem;
use std::time::{SystemTime, UNIX_EPOCH};

// this computer's own queue, set aside while the player shows the phone's
pub(crate) struct Steer {
    queue: Vec<SongItem>,
    index: usize,
    current: Option<SongItem>,
    unshuffled: Option<Vec<SongItem>>,
    shuffle: bool,
    repeat: RepeatMode,
    // the phone's own queue spot behind each song shown after the playing one, for jumping and removing
    spots: Vec<i64>,
}

impl Steer {
    // the phone's queue spot for a row the player shows, the playing song is row 0
    pub fn spot(&self, row: usize) -> Option<i64> {
        row.checked_sub(1).and_then(|i| self.spots.get(i).copied())
    }
}

// starts, follows or ends showing the phone, called whenever the link's state comes in
pub(super) fn follow(shell: &mut Shell) {
    let remote = shell.link_state.as_ref().and_then(|s| s.remote.clone());
    match (remote, shell.steer.is_some()) {
        (Some(r), false) => {
            begin(shell);
            show(shell, &r);
        }
        (Some(r), true) => show(shell, &r),
        (None, true) => end(shell),
        (None, false) => {}
    }
}

// sets this computer's queue aside, quiets its speaker and asks the phone for news every second
fn begin(shell: &mut Shell) {
    shell.player.set_paused(true);
    shell.steer = Some(Steer {
        queue: std::mem::take(&mut shell.queue),
        index: shell.index,
        current: shell.current.take(),
        unshuffled: shell.unshuffled.take(),
        shuffle: shell.shuffle,
        repeat: shell.repeat,
        spots: Vec::new(),
    });
    shell.backend.link_remote_watch(true);
}

// the phone's song becomes the player's, with what plays after it, and a new song brings its lyrics
fn show(shell: &mut Shell, remote: &RemoteView) {
    let changed = shell.current.as_ref().map(|s| &s.id) != remote.song.as_ref().map(|s| &s.id);
    let Some(steer) = shell.steer.as_mut() else { return };
    steer.spots = remote.up_next.iter().map(|(spot, _)| *spot).collect();
    // the shuffle and repeat buttons light up the way the phone has them
    shell.shuffle = remote.shuffle;
    shell.repeat = RepeatMode::from_link_wire(remote.repeat);
    shell.queue = remote.song.iter().cloned().chain(remote.up_next.iter().map(|(_, s)| s.clone())).collect();
    shell.index = 0;
    if !changed {
        return;
    }
    shell.current = remote.song.clone();
    match remote.song.clone() {
        Some(song) => {
            shell.lyrics = LyricsState::Finding;
            shell.lyrics_menu.source = None;
            shell.backend.lyrics(song, LyricsPick::Usual);
        }
        None => shell.lyrics = LyricsState::Nothing,
    }
}

// this computer's own queue comes back as it was, paused, so nothing starts playing by surprise
fn end(shell: &mut Shell) {
    let Some(steer) = shell.steer.take() else { return };
    shell.queue = steer.queue;
    shell.index = steer.index;
    shell.unshuffled = steer.unshuffled;
    shell.shuffle = steer.shuffle;
    shell.repeat = steer.repeat;
    shell.current = steer.current;
    shell.backend.link_remote_watch(false);
    match shell.current.clone() {
        Some(song) => {
            shell.lyrics = LyricsState::Finding;
            shell.backend.lyrics(song, LyricsPick::Usual);
        }
        None => shell.lyrics = LyricsState::Nothing,
    }
}

// the phone's position runs on from when it last said, while it plays
pub(super) fn position(remote: &RemoteView) -> f64 {
    if !remote.playing {
        return remote.position;
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
    let ran = (now - remote.read_at).max(0) as f64 / 1000.0;
    let at = remote.position + ran;
    if remote.duration > 0.0 { at.min(remote.duration) } else { at }
}
