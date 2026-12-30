// what goes on while the window is hidden, and when to wake up next

use super::*;

impl Shell {
    // keeps the music going while the window is hidden, taking the backend's answers and the player's news with nothing drawn
    pub fn background(&mut self, time: f32) {
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        self.poll_mpris();
        #[cfg(any(target_os = "linux", windows))]
        self.poll_tray();
        #[cfg(target_os = "windows")]
        self.poll_smtc();
        let replies: Vec<Reply> = self.backend.replies().collect();
        for reply in replies {
            self.take_reply(reply);
        }
        self.take_side_replies();
        self.pump_mcp();
        self.tick_playback(time);
        self.tick_clock(time);
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        self.sync_mpris();
        #[cfg(any(target_os = "linux", windows))]
        self.sync_tray();
        #[cfg(target_os = "windows")]
        self.sync_smtc();
    }

    // the window was covered, minimised or shown again, and animated covers rest while nobody can see them
    pub fn set_hidden(&mut self, hidden: bool) {
        self.hidden = hidden;
        if hidden {
            self.pause_decoders();
        } else {
            self.images.reset_inflight();
            self.resume_foreground_media();
        }
    }

    pub fn is_hidden(&self) -> bool {
        self.hidden
    }

    pub fn set_main_hidden(&mut self, hidden: bool) {
        self.main_hidden = hidden;
        if hidden {
            self.pause_decoders();
        } else if !self.hidden && !self.restricted {
            self.resume_foreground_media();
        }
    }

    pub fn is_restricted(&self) -> bool {
        self.restricted
    }

    pub fn background_restriction(&self) -> bool {
        settings_prefs::background_restriction_enabled(&self.settings)
    }

    pub fn has_cached_images(&self) -> bool {
        self.images.has_ready() || !self.retired_images.is_empty()
    }

    // sweeps expired cover textures, retired video textures and the idle japanese dictionary
    pub fn sweep_idle(&mut self, renderer: &mut Renderer) -> bool {
        let mut freed = false;
        for id in self.retired_images.drain(..) {
            renderer.remove_image(id);
            freed = true;
        }
        freed |= self.images.sweep(renderer);
        freed |= romanize::sweep_idle();
        freed
    }

    pub fn set_restricted(&mut self, restricted: bool) {
        self.restricted = restricted;
        if restricted {
            self.pause_decoders();
        } else if !self.hidden {
            self.resume_foreground_media();
        }
    }

    // frees cover textures, video buffers and the japanese dictionary when hidden so background ram stays tiny
    pub fn enter_background(&mut self, renderer: &mut Renderer) {
        self.hidden = true;
        self.restricted = true;
        self.release_video_gpu(renderer);
        self.pending_images.clear();
        self.pending_images.shrink_to_fit();
        self.images.trim_background(renderer);
        romanize::unload_dictionary();
    }

    // trims video decoders, offscreen covers and the dictionary while unfocused so the app stays light behind other windows
    pub fn trim_unfocused(&mut self, renderer: &mut Renderer) {
        self.restricted = true;
        self.release_video_gpu(renderer);
        self.images.trim_offscreen(renderer, Duration::from_secs(5));
        romanize::unload_dictionary();
    }

    pub(super) fn pause_decoders(&self) {
        for canvas in [self.canvas.as_ref(), self.col_canvas.as_ref(), self.artist_canvas.as_ref()].into_iter().flatten() {
            canvas.set_visible(false);
        }
        if let Some(yt) = self.yt_video.as_ref() {
            yt.set_visible(false);
        }
    }

    pub(super) fn release_video_gpu(&mut self, renderer: &mut Renderer) {
        for id in self.retired_images.drain(..) {
            renderer.remove_image(id);
        }
        if let Some(c) = self.canvas.as_mut() {
            c.release_gpu(renderer);
        }
        if let Some(c) = self.col_canvas.as_mut() {
            c.release_gpu(renderer);
        }
        if let Some(c) = self.artist_canvas.as_mut() {
            c.release_gpu(renderer);
        }
        if let Some(yt) = self.yt_video.as_mut() {
            yt.release_gpu(renderer);
        }
        self.canvas_image = None;
        self.canvas_bg = None;
        self.col_canvas_image = None;
        self.artist_canvas_image = None;
        self.yt_video_image = None;
    }

    // fetches lyrics and animated media skipped while a track changed in the background
    pub(super) fn resume_foreground_media(&mut self) {
        if !self.bg_media_pending {
            return;
        }
        let Some(song) = self.current.clone() else {
            self.bg_media_pending = false;
            return;
        };
        if matches!(self.lyrics, LyricsState::Nothing) {
            self.lyrics = LyricsState::Finding;
            self.backend.lyrics(song.clone(), crate::backend::LyricsPick::Usual);
        }
        if self.restricted {
            // keep video deferred until the window is focused too
            return;
        }
        self.bg_media_pending = false;
        let hq = settings_prefs::canvas_high_quality(&self.settings);
        if settings_prefs::animated_covers_enabled(&self.settings) && self.canvas.as_ref().is_none_or(|c| c.song_id() != song.id) {
            self.backend.canvas(song.clone(), hq);
        }
        self.maybe_request_yt_video(false);
    }

    // whether hidden window ticks are needed at all, only while there's a song or timer to look after
    pub fn needs_background(&self) -> bool {
        self.current.is_some() || self.play.want_now.is_some() || self.pending_transport.is_some() || self.sleep_timer.is_running()
    }

    // how long the event loop can sleep before the next frame, zero for live animations, a timer for slow ticks, none when idle
    pub fn next_wakeup_mini(&self, time: f32) -> Option<Duration> {
        if self.pending_transport.is_some() {
            return Some(Duration::from_millis(8));
        }
        if !self.pending_images.is_empty() || self.buffering() {
            return Some(Duration::ZERO);
        }
        let synced_lyrics = matches!(&self.lyrics, LyricsState::Found(f) if f.is_synced);
        if self.mini_lyrics_open && self.playing() && synced_lyrics {
            return Some(Duration::ZERO);
        }
        let mut soonest: Option<Duration> = None;
        let mut push = |d: Duration| {
            soonest = Some(match soonest {
                Some(cur) => cur.min(d),
                None => d,
            });
        };
        if let Some(left) = mini_player::volume_hud_hide_in(self, time) {
            push(Duration::from_secs_f32(left.max(0.05)));
        }
        if self.playing() {
            push(Duration::from_millis(if self.restricted { 1000 } else { 250 }));
        }
        if self.sleep_timer.is_running() {
            push(Duration::from_millis(500));
        }
        if settings_prefs::theme_mode(&self.settings) == "native" {
            push(Duration::from_secs(2));
        }
        if let Some((_, shown)) = &self.toast {
            match shown {
                Some(since) => {
                    let left = (6.05 - (time - *since)).max(0.0);
                    push(Duration::from_secs_f32(left));
                }
                None => return Some(Duration::ZERO),
            }
        }
        soonest
    }

    // synced lyrics are on screen in the main window and moving with the song
    fn lyrics_flowing(&self) -> bool {
        let shown = if self.full_open { !self.queue_open } else { self.pane == Some(PaneTab::Lyrics) };
        shown && self.playing() && matches!(&self.lyrics, LyricsState::Found(f) if f.is_synced)
    }

    pub fn next_wakeup(&self, ui: &Ui, viewport_h: f32, time: f32) -> Option<Duration> {
        if self.pending_transport.is_some() {
            return Some(Duration::from_millis(8));
        }
        if self.restricted {
            // lyrics on a second screen are still being read, so they keep flowing at the capped rate, focus mode only shows one still line
            if self.lyrics_flowing() && !(self.full_open && self.fp_focus_mode) {
                return Some(Duration::ZERO);
            }
            // while unfocused with background restriction on, skip decorative animations and tick slowly only when playing
            if self.playing() || self.sleep_timer.is_running() || self.toast.is_some() || self.download_bar.done_at.is_some() {
                return Some(Duration::from_secs(1));
            }
            return None;
        }
        let closing_page = self.route_progress.is_none() && (self.closing_route.is_some() || (self.closing_artist.is_some() && self.route.is_none()));
        // the full player covers the island, which then stops stepping and would never report itself settled
        let island_moving = self.island.is_animating() && !self.full_open;
        if island_moving || self.onboarding.active() || self.tour.is_animating() || !self.pending_images.is_empty() || self.full_progress.is_some() || closing_page {
            return Some(Duration::ZERO);
        }
        if self.buffering() {
            return Some(Duration::ZERO);
        }
        if self.lyrics_flowing() || (self.full_open && self.yt_ambient.is_fading(time)) {
            return Some(Duration::ZERO);
        }
        let mut soonest: Option<Duration> = None;
        let mut push = |d: Duration| {
            soonest = Some(match soonest {
                Some(cur) => cur.min(d),
                None => d,
            });
        };
        if self.full_open {
            // the backdrop warp drifts gently over a 48px cover, so 30hz playing and 20hz paused look just as liquid at half the gpu cost
            if self.settings.animated_backgrounds && self.yt_video_image.is_none() {
                push(Duration::from_millis(if self.playing() { 33 } else { 50 }));
            }
            if let Some(left) = player::controls_hide_in(self, time) {
                push(Duration::from_secs_f32(left.max(0.05)));
            }
            if let Some(left) = volume::fold_in(self, time) {
                push(Duration::from_secs_f32(left));
            }
        }
        if !self.full_open && self.tab == Tab::Home && self.route.is_none() {
            if matches!(self.home.feed, Feed::Loading) {
                return Some(Duration::ZERO);
            }
            let scroll_y = ui.scroll_offset(id("home"));
            if self.home.hero.is_animating(scroll_y, viewport_h) {
                return Some(Duration::ZERO);
            }
            if let Some(secs) = self.home.hero.next_auto_turn(scroll_y, viewport_h, time) {
                push(Duration::from_secs_f32(secs.max(0.05)));
            }
        }
        if self.full_open && self.playing() && settings_prefs::player_visualizer_enabled(&self.settings) && settings_prefs::animations_enabled(&self.settings) {
            return Some(Duration::ZERO);
        }
        if self.focus_timer.running {
            push(Duration::from_secs(1));
        }
        if self.full_open && self.fp_focus_mode {
            let (_, _, sec, _) = natki_core::library::local_clock_now();
            push(Duration::from_secs((60 - sec.min(59)).max(1) as u64));
        }
        if !self.full_open && self.tab == Tab::Local && self.local.scanning {
            push(Duration::from_millis(60));
        }
        if self.playing() {
            // a 2px progress line moves less than a pixel every 250ms, so 4hz looks identical and keeps idle gpu near zero
            push(Duration::from_millis(250));
        }
        if ui.has_focus() {
            push(Duration::from_millis(500));
        }
        if self.sleep_timer.is_running() {
            push(Duration::from_millis(500));
        }
        if settings_prefs::theme_mode(&self.settings) == "native" {
            push(Duration::from_secs(2));
        }
        if let Some((_, shown)) = &self.toast {
            match shown {
                Some(since) => {
                    let left = (6.05 - (time - *since)).max(0.0);
                    push(Duration::from_secs_f32(left));
                }
                None => return Some(Duration::ZERO),
            }
        }
        if let Some(shown) = self.download_bar.done_at {
            match shown {
                Some(since) => {
                    let left = (3.55 - (time - since)).max(0.0);
                    push(Duration::from_secs_f32(left));
                }
                None => return Some(Duration::ZERO),
            }
        }
        soonest
    }
}
