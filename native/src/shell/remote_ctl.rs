// commands from the natki command line and the state it reads

use super::*;

impl Shell {
    pub fn set_ctl(&mut self, bridge: crate::ctl::CtlBridge, rx: std::sync::mpsc::Receiver<crate::ctl::CtlCommand>) {
        self.ctl = Some((bridge, rx));
    }

    pub(super) fn drain_ctl_commands(&mut self) {
        let mut cmds = Vec::new();
        if let Some((_, rx)) = self.ctl.as_ref() {
            while let Ok(cmd) = rx.try_recv() {
                cmds.push(cmd);
            }
        }
        for cmd in cmds {
            self.apply_ctl_command(cmd);
        }
    }

    pub(super) fn apply_ctl_command(&mut self, cmd: crate::ctl::CtlCommand) {
        use crate::ctl::{CtlCommand, SeekArg, VolumeArg};
        match cmd {
            CtlCommand::PlayPause => self.toggle_play(),
            CtlCommand::Play => {
                if !self.playing() {
                    self.toggle_play();
                }
            }
            CtlCommand::Pause => {
                if self.playing() {
                    self.toggle_play();
                }
            }
            CtlCommand::Next => self.next(),
            CtlCommand::Prev => self.previous(),
            CtlCommand::Stop => {
                if self.playing() {
                    self.toggle_play();
                }
            }
            CtlCommand::Shuffle(opt) => self.set_shuffle(opt.unwrap_or(!self.shuffle)),
            CtlCommand::Repeat(opt) => match opt.as_deref() {
                None => self.toggle_repeat(),
                Some("off") => {
                    self.repeat = RepeatMode::Off;
                    self.push_player_mirror(true);
                }
                Some("all") => {
                    self.repeat = RepeatMode::All;
                    self.push_player_mirror(true);
                }
                Some("one") => {
                    self.repeat = RepeatMode::One;
                    self.push_player_mirror(true);
                }
                _ => {}
            },
            CtlCommand::Volume(arg) => {
                let target = match arg {
                    VolumeArg::Set(v) => v,
                    VolumeArg::Delta(d) => self.player.volume() + d,
                }
                .clamp(0.0, 1.0);
                self.player.set_volume(target);
            }
            CtlCommand::Seek(arg) => {
                let dur = self.player.duration().max(0.0);
                let target = match arg {
                    SeekArg::Set(s) => s,
                    SeekArg::Delta(d) => self.clock + d,
                }
                .clamp(0.0, if dur > 0.0 { dur } else { f64::MAX });
                self.seek(target);
            }
            CtlCommand::Like => {
                if let Some(song) = self.current.clone() {
                    self.backend.toggle_like(song);
                }
            }
        }
    }

    pub(super) fn publish_ctl_snapshot(&self) {
        let Some((bridge, _)) = self.ctl.as_ref() else { return };
        let snap = if let Some(song) = &self.current {
            let liked = self.liked_ids.contains(&song.id);
            let repeat = match self.repeat {
                RepeatMode::Off => "off",
                RepeatMode::All => "all",
                RepeatMode::One => "one",
            };
            crate::ctl::CtlSnapshot {
                status: String::new(),
                playing: self.playing(),
                title: song.title.clone(),
                artist: song.artist_names(),
                album: song.album.as_ref().map(|a| a.name.clone()).unwrap_or_default(),
                id: song.id.clone(),
                cover: song.thumbnail.clone(),
                position: self.clock.max(0.0),
                duration: self.player.duration().max(0.0),
                percentage: 0,
                volume: self.player.volume(),
                shuffle: self.shuffle,
                repeat: repeat.into(),
                liked,
                queue_len: self.queue.len(),
                source: song.source.clone().unwrap_or_else(|| "youtube".into()),
                text: String::new(),
                tooltip: String::new(),
                class: String::new(),
            }
            .finalize()
        } else {
            let mut s = crate::ctl::CtlSnapshot::stopped();
            s.volume = self.player.volume();
            s.shuffle = self.shuffle;
            s.repeat = match self.repeat {
                RepeatMode::Off => "off",
                RepeatMode::All => "all",
                RepeatMode::One => "one",
            }
            .into();
            s
        };
        bridge.publish(snap);
    }
}
