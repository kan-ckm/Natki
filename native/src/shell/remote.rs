// the link's side of the player, what this computer tells a phone that steers it, what it does when told, and the little pill saying a phone is in the loop

use super::devices::DevicesSub;
use super::settings_prefs::{blur_enabled, canvas_high_quality, set_pref, yt_video_enabled};
use super::Shell;
use crate::gfx::{Color, Rect, Scene, TextSystem};
use crate::theme::{border_glass, GLASS_BLUR, GLASS_SATURATION, glass_tint, OUTER_GAP};
use crate::ui::{div, icon, id, row, Ui};
use crate::widgets::{bounce, hover};
use natki_core::link::PlayerMirror;
use natki_core::youtube::models::SongItem;

const LIVE_DOT: Color = Color::hex(0x4ade80);
const AWAY_DOT: Color = Color::hex(0xff5c5c);
// one press of a steering phone's volume key, the same step the phone takes for itself
const VOLUME_STEP: f32 = 0.1;

// builds a PlayerMirror snapshot of local playback to broadcast to paired controllers
pub(super) fn build_mirror(shell: &Shell) -> PlayerMirror {
    let up_next: Vec<SongItem> = shell.queue.iter().skip(shell.index + 1).take(15).cloned().collect();
    PlayerMirror {
        song: shell.current.clone(),
        playing: shell.playing(),
        position: shell.player.position(),
        duration: shell.player.duration(),
        index: shell.index,
        up_next,
        liked: shell.current_liked(),
        shuffle: shell.shuffle,
        repeat: shell.repeat.to_link_wire() as u8,
        volume: shell.player.volume(),
        stream: super::song_details::stream_wire(shell),
    }
}

// runs a link command a paired phone sent to steer this computer
pub(super) fn handle_command(shell: &mut Shell, cmd: serde_json::Value) {
    let kind = cmd.get("type").and_then(|v| v.as_str()).unwrap_or_default();
    let from = cmd.get("from").and_then(|v| v.as_str()).unwrap_or("Paired device");
    match kind {
        "play" => {
            let songs: Vec<SongItem> = cmd
                .get("songs")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default();
            if songs.is_empty() {
                return;
            }
            let index = cmd.get("index").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            let pos = cmd.get("position").and_then(|v| v.as_f64()).unwrap_or(0.0);
            shell.play_list_local(songs, index);
            if pos > 0.5 {
                shell.seek_here(pos);
            }
            shell.toast(format!("Playing from {from}."));
        }
        "next" => {
            let songs: Vec<SongItem> = cmd
                .get("songs")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default();
            for s in songs.into_iter().rev() {
                shell.play_next(s);
            }
        }
        "queue" => {
            let songs: Vec<SongItem> = cmd
                .get("songs")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default();
            for s in songs {
                shell.add_to_queue(s);
            }
        }
        "jump" => {
            if let Some(i) = cmd.get("index").and_then(|v| v.as_i64()) {
                if i >= 0 && (i as usize) < shell.queue.len() {
                    shell.play_index(i as usize);
                }
            }
        }
        "remove" => {
            if let Some(i) = cmd.get("index").and_then(|v| v.as_i64()) {
                let idx = i as usize;
                if i >= 0 && idx < shell.queue.len() && idx != shell.index {
                    shell.queue.remove(idx);
                    if idx < shell.index {
                        shell.index -= 1;
                    }
                }
            }
        }
        "control" => control(shell, &cmd),
        _ => {}
    }
    shell.push_player_mirror(true);
}

// a button pressed on the phone, done to this computer's own player whatever it shows
fn control(shell: &mut Shell, cmd: &serde_json::Value) {
    let value = cmd.get("value");
    match cmd.get("action").and_then(|v| v.as_str()).unwrap_or_default() {
        "toggle" => shell.toggle_play(),
        "play" => {
            if shell.current.is_some() {
                shell.player.set_paused(false);
            }
        }
        "pause" => shell.player.set_paused(true),
        "next" => shell.next(),
        "previous" => shell.previous(),
        "seek" => {
            if let Some(pos) = cmd.get("position").and_then(|v| v.as_f64()) {
                shell.seek_here(pos);
            }
        }
        // a phone that says which way it wants the heart only flips it when it isn't that way yet
        "like" => {
            if let Some(song) = shell.current.clone() {
                let liked = shell.liked_ids.contains(&song.id);
                if value.and_then(|v| v.as_bool()).map_or(true, |wanted| wanted != liked) {
                    shell.backend.toggle_like(song);
                }
            }
        }
        "shuffle" => {
            let on = value.and_then(|v| v.as_bool()).unwrap_or(!shell.shuffle);
            shell.set_shuffle(on);
        }
        // 0 = off, 1 = repeat current song, 2 = repeat queue (cycles when no value is given)
        "repeat" => shell.repeat = value.and_then(|v| v.as_i64()).map_or_else(|| shell.repeat.next(), super::RepeatMode::from_link_wire),
        // "see video" tapped on the controlling phone shows or hides the youtube video here too
        "video" => {
            let on = value.and_then(|v| v.as_bool()).unwrap_or(!yt_video_enabled(&shell.settings));
            set_pref(&mut shell.settings, &["nowPlaying", "ytVideoBackground"], serde_json::json!(on));
            shell.backend.update_settings(shell.settings.clone());
            if on && yt_video_enabled(&shell.settings) {
                if let Some(song) = shell.current.clone() {
                    shell.backend.video_stream(song, canvas_high_quality(&shell.settings));
                    shell.full_open = true;
                }
            }
        }
        "radio" => {
            if shell.current.is_some() {
                shell.start_radio();
            }
        }
        // the phone's slider says where the volume should end up, and its volume keys move it a step
        "volume" => {
            if let Some(level) = value.and_then(|v| v.as_f64()).filter(|v| (0.0..=1.0).contains(v)) {
                shell.player.set_volume(level as f32);
                shell.save_volume();
            }
        }
        "volume_up" => nudge_volume(shell, VOLUME_STEP),
        "volume_down" => nudge_volume(shell, -VOLUME_STEP),
        "sleep_timer" => {
            if let Some(obj) = value.and_then(|v| v.as_object()) {
                if obj.get("clear").and_then(|v| v.as_bool()) == Some(true) {
                    shell.sleep_timer.clear();
                } else if obj.get("endOfSong").and_then(|v| v.as_bool()) == Some(true) {
                    shell.sleep_timer.start_end_of_song();
                } else if let Some(secs) = obj.get("seconds").and_then(|v| v.as_u64()).filter(|&s| s > 0) {
                    shell.sleep_timer.start_seconds(secs);
                }
            }
        }
        _ => {}
    }
}

fn nudge_volume(shell: &mut Shell, step: f32) {
    shell.player.set_volume((shell.player.volume() + step).clamp(0.0, 1.0));
    shell.save_volume();
}

// a small pill beside the player pill while a phone and this computer steer one another, the phone's icon and a green or red light, and a click opens that phone
pub(super) fn draw(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem) {
    let state = shell.link_state.as_ref();
    let remote = state.and_then(|s| s.remote.as_ref()).map(|r| (Some(r.id.clone()), r.reachable));
    let controlled = state.and_then(|s| s.controller.as_ref()).map(|_| (None, true));
    let Some((device, live)) = remote.or(controlled) else { return };
    if shell.full_open {
        return;
    }
    let Some(pill) = shell.pill_rect else { return };

    let me = id("steer-pill");
    if ui.clicked(me) {
        shell.open_settings(Some("devices"), None);
        if let Some(device) = device {
            shell.settings_ui.devices.sub = DevicesSub::Detail(device);
        }
    }
    let glass_on = blur_enabled(&shell.settings);
    let lit = hover(ui, me);
    let mut chip = row()
        .id(me)
        .h(30.0)
        .pad(0.0, 10.0, 0.0, 11.0)
        .gap(7.0)
        .radius(15.0)
        .align_center()
        .bg(if glass_on { glass_tint().lerp(Color::WHITE, 0.06 * lit) } else { Color::hex(0x1c1c1e).lerp(Color::hex(0x2a2a2c), lit) })
        .stroke(1.0, border_glass())
        .shadow(8.0, 22.0, Color::BLACK.with_alpha(0.4))
        .scale(bounce(ui, me, 1.0, 0.94))
        .child(icon("phone", 13.0, Color::WHITE))
        .child(div().size(7.0, 7.0).radius(3.5).no_shrink().bg(if live { LIVE_DOT } else { AWAY_DOT }));
    if glass_on {
        chip = chip.glass(GLASS_BLUR, GLASS_SATURATION);
    }
    let x = (pill.right() - 64.0).max(OUTER_GAP);
    let y = (pill.y - 38.0).max(OUTER_GAP);
    ui.render(scene, text_system, row().child(chip), Rect::new(x, y, 60.0, 30.0));
}
