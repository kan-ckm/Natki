//! UI-thread handlers for local MCP commands on `Shell`.

use super::{RepeatMode, Shell};
use crate::mcp::{song_to_mcp_track, McpCommand};
use natki_core::mcp::{McpPage, McpState, McpTrack};
use serde_json::{json, Value};

impl Shell {
    pub(crate) fn pump_mcp(&mut self) {
        let commands: Vec<McpCommand> = self.backend.mcp_commands().collect();
        for cmd in commands {
            self.handle_mcp_command(cmd);
        }
    }

    pub(crate) fn mcp_state_snapshot(&self) -> McpState {
        let status = if let Some(remote) = self.steered() {
            if remote.playing {
                "playing"
            } else {
                "paused"
            }
        } else if self.current.is_none() {
            "stopped"
        } else if self.buffering() {
            "loading"
        } else if self.playing() {
            "playing"
        } else {
            "paused"
        };

        let track = self
            .current
            .as_ref()
            .map(|s| song_to_mcp_track(s, self.liked_ids.contains(&s.id)))
            .unwrap_or_else(|| McpTrack {
                rating: "unknown".into(),
                ..McpTrack::default()
            });

        let current_index = if self.current.is_some() && !self.queue.is_empty() {
            self.index as i64
        } else {
            -1
        };

        let volume = (self.player.volume() as f64 * 100.0).round();

        let playback_error = self.player.error().unwrap_or_default();

        McpState {
            track,
            status: status.into(),
            position_seconds: self.position(),
            current_index,
            queue_total: self.queue.len(),
            shuffle: self.shuffle,
            repeat: self.repeat.to_mcp_wire(),
            volume: volume.clamp(0.0, 100.0),
            seeking: false,
            playback_error,
        }
    }

    fn handle_mcp_command(&mut self, cmd: McpCommand) {
        let answer = |res: Result<Value, String>, tx: tokio::sync::oneshot::Sender<Result<Value, String>>| {
            let _ = tx.send(res);
        };
        let state_json = |shell: &Shell| {
            serde_json::to_value(shell.mcp_state_snapshot()).map_err(|e| e.to_string())
        };

        match cmd {
            McpCommand::NowPlaying { reply } => {
                answer(state_json(self), reply);
            }
            McpCommand::QueueList {
                offset,
                limit,
                reply,
            } => {
                let total = self.queue.len();
                let first = offset.min(total);
                let end = (first + limit).min(total);
                let items: Vec<McpTrack> = self.queue[first..end]
                    .iter()
                    .map(|s| song_to_mcp_track(s, self.liked_ids.contains(&s.id)))
                    .collect();
                let current_index = if self.current.is_some() && !self.queue.is_empty() {
                    self.index as i64
                } else {
                    -1
                };
                let page = McpPage {
                    items,
                    total,
                    offset,
                    current_index,
                    recommendations_start: -1,
                };
                answer(serde_json::to_value(page).map_err(|e| e.to_string()), reply);
            }
            McpCommand::Playback { action, reply } => {
                match action.as_str() {
                    "play" => {
                        if self.current.is_none() && !self.queue.is_empty() {
                            self.play_index(self.index.min(self.queue.len() - 1));
                        } else {
                            self.resume_or_retry();
                        }
                    }
                    "pause" => self.pause_playback(),
                    "toggle" => self.toggle_play(),
                    "next" => self.next(),
                    "previous" => self.previous(),
                    _ => {
                        answer(Err("invalid playback action".into()), reply);
                        return;
                    }
                }
                answer(state_json(self), reply);
            }
            McpCommand::PlaySong { song, reply } => {
                self.pick(song);
                answer(state_json(self), reply);
            }
            McpCommand::PlayCollection {
                songs,
                shuffle,
                reply,
            } => {
                if shuffle {
                    self.play_list_shuffled(songs);
                } else {
                    self.play_list(songs, 0);
                }
                answer(state_json(self), reply);
            }
            McpCommand::QueueAdd {
                songs,
                position,
                reply,
            } => {
                if self.queue.is_empty() && self.steered().is_none() {
                    self.play_list(songs, 0);
                } else if position == "next" {
                    for song in songs.into_iter().rev() {
                        self.play_next(song);
                    }
                } else {
                    for song in songs {
                        self.add_to_queue(song);
                    }
                }
                answer(state_json(self), reply);
            }
            McpCommand::QueueRemove { index, reply } => {
                if index >= self.queue.len() {
                    answer(Err("queue index out of range".into()), reply);
                    return;
                }
                if self.current.is_some() && index == self.index {
                    answer(Err("cannot remove the currently playing track".into()), reply);
                    return;
                }
                self.remove_from_queue(index);
                answer(state_json(self), reply);
            }
            McpCommand::QueueMove { index, to, reply } => {
                if self.current.is_none() || self.queue.is_empty() {
                    answer(Err("no active queue".into()), reply);
                    return;
                }
                let after = self.index + 1;
                if index < after || to < after || index >= self.queue.len() || to >= self.queue.len() {
                    answer(
                        Err("can only move upcoming tracks after the current index".into()),
                        reply,
                    );
                    return;
                }
                self.move_in_queue(index, to);
                answer(state_json(self), reply);
            }
            McpCommand::QueueClear { reply } => {
                if self.steered().is_some() {
                    answer(Err("cannot clear a remote phone queue".into()), reply);
                    return;
                }
                if self.current.is_some() && self.index + 1 < self.queue.len() {
                    let keep_ids: std::collections::HashSet<String> = self.queue[..=self.index]
                        .iter()
                        .map(|s| s.id.clone())
                        .collect();
                    self.queue.truncate(self.index + 1);
                    if let Some(unshuffled) = self.unshuffled.as_mut() {
                        unshuffled.retain(|s| keep_ids.contains(&s.id));
                    }
                    self.player.unqueue();
                    self.play.queued_id = None;
                    self.play.want_next = None;
                    self.queued_stream_meta = None;
                }
                answer(state_json(self), reply);
            }
            McpCommand::Seek { seconds, reply } => {
                if self.current.is_none() {
                    answer(Err("start playback before seeking".into()), reply);
                    return;
                }
                self.seek(seconds);
                answer(state_json(self), reply);
            }
            McpCommand::SetVolume { volume, reply } => {
                let norm = (volume / 100.0).clamp(0.0, 1.0) as f32;
                if self.steered().is_some() {
                    self.backend.link_remote_command("volume", Some(norm as f64));
                } else {
                    self.player.set_volume(norm);
                    self.save_volume();
                }
                answer(state_json(self), reply);
            }
            McpCommand::SetShuffle { enabled, reply } => {
                if self.steered().is_some() {
                    self.backend
                        .link_remote_command("shuffle", Some(if enabled { 1.0 } else { 0.0 }));
                } else {
                    self.set_shuffle(enabled);
                }
                answer(state_json(self), reply);
            }
            McpCommand::SetRepeat { mode, reply } => {
                let next = RepeatMode::from_mcp_wire(mode);
                if self.steered().is_some() {
                    self.backend
                        .link_remote_command("repeat", Some(next.to_link_wire() as f64));
                } else {
                    self.repeat = next;
                    self.push_player_mirror(true);
                }
                answer(state_json(self), reply);
            }
            McpCommand::Like {
                video_id,
                song_hint,
                rating,
                reply,
            } => {
                let target_song = match video_id.as_deref() {
                    Some(vid) => self
                        .queue
                        .iter()
                        .find(|s| s.id == vid)
                        .cloned()
                        .or(song_hint),
                    None => self.current.clone(),
                };
                let Some(song) = target_song else {
                    answer(Err("no track is loaded".into()), reply);
                    return;
                };
                let vid = song.id.clone();
                let want_liked = rating == "like";
                let currently_liked = self.liked_ids.contains(&vid);
                if want_liked != currently_liked {
                    if want_liked {
                        self.liked_ids.insert(vid.clone());
                    } else {
                        self.liked_ids.remove(&vid);
                    }
                    self.backend.toggle_like(song);
                }
                answer(
                    Ok(json!({
                        "video_id": vid,
                        "rating": if want_liked { "like" } else { rating.as_str() },
                    })),
                    reply,
                );
            }
            McpCommand::StartRadio { song, reply } => {
                match song {
                    Some(s) => self.pick(s),
                    None => {
                        if self.current.is_none() {
                            answer(Err("no current track for radio".into()), reply);
                            return;
                        }
                        self.start_radio();
                    }
                }
                answer(state_json(self), reply);
            }
        }
    }
}
