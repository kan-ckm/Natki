// opening, shaping and closing the mini player

use super::*;

impl Shell {
    pub fn open_mini_player(&mut self) {
        if self.phone || self.mini_open {
            return;
        }
        let (width, height) = mini_player::clamp_size(self.mini_last_size.0, self.mini_last_size.1);
        self.mini_volume_at = 0.0;
        self.window_request = Some(WindowRequest::OpenMiniPlayer {
            width: width.round() as u32,
            height: height.round() as u32,
            pinned: self.mini_pinned,
        });
    }

    pub fn close_mini_player(&mut self, focus_main: bool) {
        if !self.mini_open {
            return;
        }
        self.mini_volume_at = 0.0;
        settings_prefs::set_mini_player_size(&mut self.settings, self.mini_last_size.0, self.mini_last_size.1);
        self.backend.update_settings(self.settings.clone());
        self.window_request = Some(WindowRequest::CloseMiniPlayer { focus_main });
    }

    pub fn on_mini_closed(&mut self) {
        self.mini_open = false;
        self.mini_volume_at = 0.0;
        settings_prefs::set_mini_player_size(&mut self.settings, self.mini_last_size.0, self.mini_last_size.1);
        self.backend.update_settings(self.settings.clone());
    }

    pub fn toggle_mini_player(&mut self, focus_main: bool) {
        if self.mini_open {
            self.close_mini_player(focus_main);
        } else {
            self.open_mini_player();
        }
    }

    pub fn toggle_mini_pin(&mut self) {
        self.mini_pinned = !self.mini_pinned;
        settings_prefs::set_mini_player_pinned(&mut self.settings, self.mini_pinned);
        self.backend.update_settings(self.settings.clone());
        self.window_request = Some(WindowRequest::SetMiniPinned(self.mini_pinned));
        if self.wayland && self.mini_pinned {
            self.toast("Wayland: pin 'Natki Mini' via your compositor rules.".into());
        }
    }

    pub fn toggle_mini_shape(&mut self, cur_w: f32, cur_h: f32) {
        let cur = mini_player::clamp_size(cur_w, cur_h);
        let (next_w, next_h) = if mini_player::is_square(cur.0, cur.1) {
            self.mini_last_square_size = cur;
            self.mini_queue_open = false;
            self.mini_last_bar_size
        } else {
            self.mini_last_bar_size = cur;
            self.mini_last_square_size
        };
        let target = mini_player::clamp_size(next_w, next_h);
        self.mini_last_size = target;
        settings_prefs::set_mini_player_size(&mut self.settings, target.0, target.1);
        self.backend.update_settings(self.settings.clone());
        self.window_request = Some(WindowRequest::ResizeMiniPlayer {
            width: target.0.round() as u32,
            height: target.1.round() as u32,
        });
    }

    pub fn toggle_mini_lyrics(&mut self, cur_w: f32, cur_h: f32) {
        self.mini_lyrics_open = !self.mini_lyrics_open;
        if self.mini_lyrics_open {
            self.mini_queue_open = false;
            self.mini_last_tab = mini_player::MiniTab::Lyrics;
        }
        settings_prefs::set_mini_player_lyrics(&mut self.settings, self.mini_lyrics_open);
        if self.mini_lyrics_open && !mini_player::is_square(cur_w, cur_h) {
            self.mini_last_bar_size = mini_player::clamp_size(cur_w, cur_h);
            let target = mini_player::clamp_size(
                self.mini_last_square_size.0.max(settings_prefs::MINI_DEFAULT_SQUARE.0),
                self.mini_last_square_size.1.max(settings_prefs::MINI_DEFAULT_SQUARE.1),
            );
            self.mini_last_size = target;
            settings_prefs::set_mini_player_size(&mut self.settings, target.0, target.1);
            self.window_request = Some(WindowRequest::ResizeMiniPlayer {
                width: target.0.round() as u32,
                height: target.1.round() as u32,
            });
        }
        self.backend.update_settings(self.settings.clone());
    }

    pub fn toggle_mini_queue(&mut self, cur_w: f32, cur_h: f32) {
        self.mini_queue_open = !self.mini_queue_open;
        if self.mini_queue_open {
            self.mini_lyrics_open = false;
            settings_prefs::set_mini_player_lyrics(&mut self.settings, false);
            self.mini_last_tab = mini_player::MiniTab::Queue;
            if !mini_player::is_square(cur_w, cur_h) {
                self.mini_last_bar_size = mini_player::clamp_size(cur_w, cur_h);
                let target = mini_player::clamp_size(
                    self.mini_last_square_size.0.max(settings_prefs::MINI_DEFAULT_SQUARE.0),
                    self.mini_last_square_size.1.max(settings_prefs::MINI_DEFAULT_SQUARE.1),
                );
                self.mini_last_size = target;
                settings_prefs::set_mini_player_size(&mut self.settings, target.0, target.1);
                self.window_request = Some(WindowRequest::ResizeMiniPlayer {
                    width: target.0.round() as u32,
                    height: target.1.round() as u32,
                });
            }
            self.backend.update_settings(self.settings.clone());
        }
    }

    pub fn remember_mini_size(&mut self, w: f32, h: f32) {
        let clamped = mini_player::clamp_size(w, h);
        self.mini_last_size = clamped;
        if mini_player::is_square(clamped.0, clamped.1) {
            self.mini_last_square_size = clamped;
        } else {
            self.mini_last_bar_size = clamped;
        }
    }

    pub fn frame_mini(&mut self, ui: &mut Ui, scene: &mut Scene, text: &mut TextSystem, time: f32, transparent: bool) {
        ui.animations = self.animations_enabled();
        self.tick_theme(ui, time);
        self.tick_playback(time);
        self.tick_clock(time);
        if ui.went_back() {
            self.close_mini_player(true);
        }
        mini_player::clicks(self, ui, scene.width(), scene.height());
        self.handle_seek_drag(ui);
        if self.pending_seek.is_some() {
            ui.keep_moving();
        }
        scene.background = if transparent { Color::TRANSPARENT } else { bg() };
        mini_player::draw(self, ui, scene, text, scene.width(), scene.height(), time, transparent);
        let toast_bounds = Rect::new(0.0, 0.0, scene.width(), scene.height());
        toast::draw(self, ui, scene, text, toast_bounds, scene.height(), time);
        profiles::draw_gate(self, ui, scene, text, scene.width(), scene.height());
        self.push_player_mirror(false);
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        self.sync_mpris();
        #[cfg(any(target_os = "linux", windows))]
        self.sync_tray();
        #[cfg(target_os = "windows")]
        self.sync_smtc();
    }
}
