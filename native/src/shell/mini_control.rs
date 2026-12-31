// opening, shaping and closing the mini player

use super::*;

// the floating mini player: what it shows, and the size it had as a bar and as a square
pub(crate) struct MiniWindow {
    pub(crate) open: bool,
    pub(crate) pinned: bool,
    pub(crate) lyrics_open: bool,
    pub(crate) queue_open: bool,
    pub(crate) last_tab: mini_player::MiniTab,
    pub(crate) last_size: (f32, f32),
    last_bar_size: (f32, f32),
    last_square_size: (f32, f32),
    // when the volume was last changed over it, the level shows for a moment after
    pub(crate) volume_at: f32,
}

impl Default for MiniWindow {
    fn default() -> Self {
        Self {
            open: false,
            pinned: true,
            lyrics_open: false,
            queue_open: false,
            last_tab: mini_player::MiniTab::Lyrics,
            last_size: settings_prefs::MINI_DEFAULT_BAR,
            last_bar_size: settings_prefs::MINI_DEFAULT_BAR,
            last_square_size: settings_prefs::MINI_DEFAULT_SQUARE,
            volume_at: 0.0,
        }
    }
}

impl MiniWindow {
    pub(super) fn remember(&mut self, size: (f32, f32)) {
        self.last_size = size;
        if mini_player::is_square(size.0, size.1) {
            self.last_square_size = size;
        } else {
            self.last_bar_size = size;
        }
    }

    // lyrics and the queue share one panel, so opening either closes the other
    pub(super) fn show_lyrics(&mut self, on: bool) {
        self.lyrics_open = on;
        if on {
            self.queue_open = false;
            self.last_tab = mini_player::MiniTab::Lyrics;
        }
    }

    fn show_queue(&mut self, on: bool) {
        self.queue_open = on;
        if on {
            self.lyrics_open = false;
            self.last_tab = mini_player::MiniTab::Queue;
        }
    }

    // from bar to square or back, to the size it last had in that shape
    fn flip_shape(&mut self, cur: (f32, f32)) -> (f32, f32) {
        let cur = mini_player::clamp_size(cur.0, cur.1);
        let next = if mini_player::is_square(cur.0, cur.1) {
            self.last_square_size = cur;
            self.queue_open = false;
            self.last_bar_size
        } else {
            self.last_bar_size = cur;
            self.last_square_size
        };
        self.last_size = mini_player::clamp_size(next.0, next.1);
        self.last_size
    }

    // the panel doesn't fit in a bar, so a bar grows into a square. none when there's room already
    fn make_room(&mut self, cur: (f32, f32)) -> Option<(f32, f32)> {
        if mini_player::is_square(cur.0, cur.1) {
            return None;
        }
        self.last_bar_size = mini_player::clamp_size(cur.0, cur.1);
        let (w, h) = self.last_square_size;
        let (min_w, min_h) = settings_prefs::MINI_DEFAULT_SQUARE;
        self.last_size = mini_player::clamp_size(w.max(min_w), h.max(min_h));
        Some(self.last_size)
    }
}

impl Shell {
    pub fn open_mini_player(&mut self) {
        if self.mini.open {
            return;
        }
        let (width, height) = mini_player::clamp_size(self.mini.last_size.0, self.mini.last_size.1);
        self.mini.volume_at = 0.0;
        self.window.request = Some(WindowRequest::OpenMiniPlayer {
            width: width.round() as u32,
            height: height.round() as u32,
            pinned: self.mini.pinned,
        });
    }

    pub fn close_mini_player(&mut self, focus_main: bool) {
        if !self.mini.open {
            return;
        }
        self.mini.volume_at = 0.0;
        settings_prefs::set_mini_player_size(&mut self.settings, self.mini.last_size.0, self.mini.last_size.1);
        self.backend.update_settings(self.settings.clone());
        self.window.request = Some(WindowRequest::CloseMiniPlayer { focus_main });
    }

    pub fn on_mini_closed(&mut self) {
        self.mini.open = false;
        self.mini.volume_at = 0.0;
        settings_prefs::set_mini_player_size(&mut self.settings, self.mini.last_size.0, self.mini.last_size.1);
        self.backend.update_settings(self.settings.clone());
    }

    pub fn toggle_mini_player(&mut self, focus_main: bool) {
        if self.mini.open {
            self.close_mini_player(focus_main);
        } else {
            self.open_mini_player();
        }
    }

    pub fn toggle_mini_pin(&mut self) {
        self.mini.pinned = !self.mini.pinned;
        settings_prefs::set_mini_player_pinned(&mut self.settings, self.mini.pinned);
        self.backend.update_settings(self.settings.clone());
        self.window.request = Some(WindowRequest::SetMiniPinned(self.mini.pinned));
        if self.window.wayland && self.mini.pinned {
            self.toast("Wayland: pin 'Natki Mini' via your compositor rules.".into());
        }
    }

    pub fn toggle_mini_shape(&mut self, cur_w: f32, cur_h: f32) {
        let target = self.mini.flip_shape((cur_w, cur_h));
        self.resize_mini(target);
        self.backend.update_settings(self.settings.clone());
    }

    pub fn toggle_mini_lyrics(&mut self, cur_w: f32, cur_h: f32) {
        self.mini.show_lyrics(!self.mini.lyrics_open);
        settings_prefs::set_mini_player_lyrics(&mut self.settings, self.mini.lyrics_open);
        if self.mini.lyrics_open {
            if let Some(target) = self.mini.make_room((cur_w, cur_h)) {
                self.resize_mini(target);
            }
        }
        self.backend.update_settings(self.settings.clone());
    }

    pub fn toggle_mini_queue(&mut self, cur_w: f32, cur_h: f32) {
        self.mini.show_queue(!self.mini.queue_open);
        if self.mini.queue_open {
            settings_prefs::set_mini_player_lyrics(&mut self.settings, false);
            if let Some(target) = self.mini.make_room((cur_w, cur_h)) {
                self.resize_mini(target);
            }
            self.backend.update_settings(self.settings.clone());
        }
    }

    pub fn remember_mini_size(&mut self, w: f32, h: f32) {
        self.mini.remember(mini_player::clamp_size(w, h));
    }

    // asks the window for a new size and notes it in the settings, which the caller saves
    fn resize_mini(&mut self, (w, h): (f32, f32)) {
        settings_prefs::set_mini_player_size(&mut self.settings, w, h);
        self.window.request = Some(WindowRequest::ResizeMiniPlayer { width: w.round() as u32, height: h.round() as u32 });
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

#[cfg(test)]
mod tests {
    use super::*;

    const BAR: (f32, f32) = (400.0, 90.0);
    const SQUARE: (f32, f32) = (380.0, 420.0);

    #[test]
    fn each_shape_comes_back_at_the_size_it_was_left() {
        assert!(!mini_player::is_square(BAR.0, BAR.1) && mini_player::is_square(SQUARE.0, SQUARE.1));
        let (bar, square) = (mini_player::clamp_size(BAR.0, BAR.1), mini_player::clamp_size(SQUARE.0, SQUARE.1));
        let mut mini = MiniWindow::default();
        mini.remember(square);
        mini.remember(bar);
        assert_eq!(mini.last_size, bar);
        assert_eq!(mini.flip_shape(bar), square);
        assert_eq!(mini.flip_shape(square), bar);
    }

    #[test]
    fn opening_a_panel_closes_the_other_and_grows_only_a_bar() {
        let mut mini = MiniWindow::default();
        mini.show_queue(true);
        mini.show_lyrics(true);
        assert!(mini.lyrics_open && !mini.queue_open);
        mini.show_queue(true);
        assert!(mini.queue_open && !mini.lyrics_open);
        assert!(mini.make_room(SQUARE).is_none());
        let grown = mini.make_room(BAR).expect("a bar has no room for the panel");
        assert!(mini_player::is_square(grown.0, grown.1));
        assert_eq!(mini.last_size, grown);
    }
}
