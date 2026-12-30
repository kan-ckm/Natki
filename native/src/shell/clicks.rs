// keys and clicks that belong to no page

use super::*;

impl Shell {
    // keyboard shortcuts, true when one was used
    pub fn shortcut(&mut self, key: &str, cmd: bool, alt: bool) -> bool {
        // nothing behind the who's listening screen answers the keyboard until someone's picked
        if self.profiles.gate {
            return false;
        }
        match (key, cmd, alt) {
            (",", true, false) => {
                if self.settings_ui.open {
                    self.settings_ui.close(&self.backend);
                } else {
                    self.open_settings(None, None);
                }
            }
            ("1", true, false) => self.tab = Tab::Home,
            ("2", true, false) => self.tab = Tab::Local,
            ("3", true, false) => self.tab = Tab::Library,
            ("f", true, false) => {
                self.tab = Tab::Search;
                self.focus_search = true;
                self.close_route();
                self.close_artist();
            }
            ("b", true, true) => self.sidebar_open = !self.sidebar_open,
            ("l", true, false) => self.toggle_pane(PaneTab::Lyrics),
            (" ", false, false) => self.toggle_play(),
            ("right", true, false) => self.next(),
            ("left", true, false) => self.previous(),
            ("right", false, false) if self.home_hero_accepts_arrows() => self.home.hero.step(1, self.clock_at),
            ("left", false, false) if self.home_hero_accepts_arrows() => self.home.hero.step(-1, self.clock_at),
            ("p", true, false) => {
                let next = !self.full_open && self.current.is_some();
                if next {
                    self.island.expanded = false;
                }
                self.full_open = next;
            }
            ("k", true, false) => {
                if !self.phone {
                    self.palette_ui.toggle();
                }
            }
            ("m", true, false) => {
                if !self.phone {
                    self.toggle_mini_player(false);
                }
            }
            ("media_play_pause", false, false) => self.toggle_play(),
            ("media_play", false, false) => self.resume_or_retry(),
            ("media_pause", false, false) => self.pause_playback(),
            ("media_stop", false, false) => self.stop_playback(),
            ("media_next", false, false) => self.next(),
            ("media_prev", false, false) => self.previous(),
            ("escape", false, false) => return self.step_back(),
            _ => return false,
        }
        true
    }

    pub fn mini_shortcut(&mut self, key: &str, cmd: bool, _alt: bool) -> bool {
        if self.profiles.gate {
            return false;
        }
        match (key, cmd) {
            (" ", false) => self.toggle_play(),
            ("right", true) => self.next(),
            ("left", true) => self.previous(),
            ("m", true) | ("escape", false) => self.close_mini_player(true),
            ("l", true) => {
                let (w, h) = self.mini_last_size;
                self.toggle_mini_lyrics(w, h);
            }
            ("media_play_pause", false) => self.toggle_play(),
            ("media_play", false) => self.resume_or_retry(),
            ("media_pause", false) => self.pause_playback(),
            ("media_stop", false) => self.stop_playback(),
            ("media_next", false) => self.next(),
            ("media_prev", false) => self.previous(),
            _ => return false,
        }
        true
    }

    // escape, the mouse's back button and a two finger swipe right step back one layer at a time through settings, a menu, the remote, the queue, the player, then an open page
    pub(super) fn step_back(&mut self) -> bool {
        if self.backup_ui.is_open() {
            self.backup_ui.close();
            return true;
        }
        if tour::step_back(self) {
            return true;
        }
        if self.onboarding.open {
            if self.onboarding.phone_modal != onboarding::PhoneModal::Closed {
                if self.onboarding.phone_modal == onboarding::PhoneModal::Connect {
                    self.backend.link_close_pairing();
                }
                self.onboarding.phone_modal = onboarding::PhoneModal::Closed;
            } else {
                match self.onboarding.step {
                    onboarding::Step::Welcome => self.onboarding.go(onboarding::Step::Profile, self.clock_at),
                    onboarding::Step::Profile => self.onboarding.go(onboarding::Step::Importer, self.clock_at),
                    onboarding::Step::Importer => self.onboarding.go(onboarding::Step::FirstTime, self.clock_at),
                    _ => self.onboarding.open = false,
                }
            }
        } else if self.palette_ui.open {
            self.palette_ui.close();
        } else if self.insights_ui.open {
            self.insights_ui.close();
        } else if self.update.step_back() {
        } else if self.settings_ui.open && self.settings_ui.preset_modal.is_some() {
            self.settings_ui.close_preset_modal();
        } else if self.settings_ui.open && self.phone && self.settings_ui.phone_page {
            self.settings_ui.phone_page = false;
        } else if self.settings_ui.open {
            self.settings_ui.close(&self.backend);
        } else if self.playlist_form.is_open() {
            self.playlist_form.close();
        } else if self.sheet.step_back() {
        } else if self.lyrics_menu.is_some() {
            self.lyrics_menu = None;
            self.lyrics_url_open = false;
        } else if self.queue_open {
            self.queue_open = false;
        } else if self.full_open && self.lyrics_open && self.phone {
            self.lyrics_open = false;
        } else if self.fullscreen {
            self.window_request = Some(WindowRequest::ExitFullscreen);
        } else if self.full_open {
            self.full_open = false;
        } else if self.island.expanded {
            self.island.expanded = false;
        } else if self.route.is_some() {
            self.close_route();
        } else if self.artist.is_some() {
            self.close_artist();
        } else if self.search.category.is_some() && self.tab == Tab::Search {
            self.search.category = None;
        } else if self.tab == Tab::Local && self.local.step_back() {
        } else if self.library.picker_open() {
            self.library.close_picker();
        } else {
            return false;
        }
        true
    }

    pub(super) fn handle_clicks(&mut self, ui: &mut Ui) {
        if ui.went_back() {
            self.step_back();
        }
        if ui.clicked(id("nav-home")) || ui.clicked(id("corner-logo")) {
            self.tab = Tab::Home;
            self.close_route();
            self.close_artist();
        }
        if ui.clicked(id("nav-library")) {
            self.tab = Tab::Library;
            self.close_route();
            self.close_artist();
        }
        if ui.clicked(id("nav-local")) {
            self.tab = Tab::Local;
            self.close_route();
            self.close_artist();
            self.backend.local_tracks();
        }
        if ui.clicked(id("rail-liked")) {
            self.tab = Tab::Library;
            self.close_route();
            self.close_artist();
            self.library.close_picker();
            let _ = self.library.handle(LibraryAction::Filter(crate::pages::library::FILTER_LIKED), &self.backend);
        }
        if ui.clicked(id("rail-new")) {
            playlist_form::open_new(self, Vec::new());
        }
        if ui.clicked(id("nav-search")) {
            self.tab = Tab::Search;
            self.focus_search = true;
            self.close_route();
            self.close_artist();
        }
        // the song chip opens the full player, and with nothing playing it just starts playback
        if ui.clicked(id("pill-chip")) {
            if self.current.is_some() {
                self.island.expanded = false;
                self.full_open = true;
            } else {
                self.toggle_play();
            }
        }
        if ui.clicked(id("fp-close")) {
            self.full_open = false;
            self.queue_open = false;
            self.sheet.close();
        }
        if ui.clicked(id("fp-fullscreen")) {
            self.window_request = Some(WindowRequest::ToggleFullscreen);
        }
        if ui.clicked(id("fp-mode-std")) {
            self.fp_focus_mode = false;
        }
        if ui.clicked(id("fp-mode-focus")) {
            self.fp_focus_mode = true;
        }
        if ui.clicked(id("fp-visualizer")) {
            let next = !settings_prefs::player_visualizer_enabled(&self.settings);
            settings_prefs::set_pref(&mut self.settings, &["nowPlaying", "visualizer"], serde_json::json!(next));
            self.backend.update_settings(self.settings.clone());
        }
        if ui.clicked(id("fp-like")) {
            self.toggle_like();
        }
        if ui.clicked(id("fp-download")) && self.steer.is_none() {
            self.download_current_song();
        }
        if ui.clicked(id("fp-artist-link")) {
            if let Some(artist) = self.current.as_ref().and_then(|s| s.artists.iter().find(|a| a.id.is_some())).cloned() {
                if let Some(aid) = artist.id {
                    self.full_open = false;
                    self.open_artist(aid, artist.name, None);
                }
            }
        }
        if ui.clicked(id("fp-idle-island")) {
            if self.sleep_timer.is_active() {
                sheet::open_sleep_timer(self, id("fp-idle-island"));
            } else {
                self.queue_open = true;
            }
        }
        if ui.clicked(id("fp-upnext-peek")) && self.index + 1 < self.queue.len() {
            self.play_queued(self.index + 1);
        }
        player_focus::clicks(self, ui, ui.time());
        crate::pages::insights::clicks(self, ui);
        if ui.clicked(id("fp-play")) {
            self.toggle_play();
        }
        if ui.clicked(id("fp-prev")) {
            self.previous();
        }
        if ui.clicked(id("fp-next")) {
            self.next();
        }
        if ui.clicked(id("fp-shuffle")) {
            self.set_shuffle(!self.shuffle);
            self.push_player_mirror(true);
        }
        if ui.clicked(id("fp-repeat")) {
            self.toggle_repeat();
        }
        self.handle_seek_drag(ui);
        if ui.clicked(id("fp-queue")) {
            self.queue_open = !self.queue_open;
        }
        sheet::clicks(self, ui);
        lyrics_menu::clicks(self, ui);
        window_controls::clicks(self, ui);
        if self.phone {
            phone::clicks(self, ui);
            phone_player::clicks(self, ui);
        }
        if ui.clicked(id("fpq-shuffle")) {
            self.set_shuffle(!self.shuffle);
        }
        if ui.clicked(id("fpq-repeat")) {
            self.toggle_repeat();
        }
        if let Some(i) = (0..self.queue.len()).find(|i| ui.clicked(id_at("fpq-row", *i))) {
            self.play_queued(i);
        }
        if ui.clicked(id("corner-toggle")) {
            self.sidebar_open = !self.sidebar_open;
        }
        if ui.clicked(id("rail-cmd")) && !self.phone {
            self.palette_ui.toggle();
        }
        if ui.clicked(id("rail-sync")) {
            if self.sync_page_open() {
                self.settings_ui.close(&self.backend);
            } else {
                self.open_settings(Some("integrations"), Some("sync"));
            }
        }
        if ui.clicked(id("rail-whats-new")) {
            self.settings_ui.close(&self.backend);
            if self.tour.tour_open {
                self.tour.close_tour(&mut self.settings, &self.backend);
            } else {
                self.open_tour();
            }
        }
        if ui.clicked(id("rail-settings")) {
            self.open_settings(None, None);
        }
        if ui.clicked(id("rail-profile")) {
            self.open_settings(Some("profiles"), None);
        }
        if ui.clicked(id("pill-like")) {
            self.toggle_like();
        }
        if ui.clicked(id("pill-download")) && self.steer.is_none() {
            self.download_current_song();
        }
        if ui.clicked(id("pill-mini")) && !self.phone {
            self.toggle_mini_player(false);
        }
        if ui.clicked(id("pill-expand")) && self.current.is_some() {
            self.island.expanded = false;
            self.full_open = true;
        }
        if ui.clicked(id("pill-play")) {
            self.toggle_play();
        }
        if ui.clicked(id("pill-prev")) {
            self.previous();
        }
        if ui.clicked(id("pill-next")) {
            self.next();
        }
        if let Some(i) = (0..self.queue.len()).find(|i| ui.clicked(id_at("queue-row", *i))) {
            self.play_queued(i);
        }
        if ui.clicked(id("pill-shuffle")) {
            self.set_shuffle(!self.shuffle);
        }
        if ui.clicked(id("pill-repeat")) {
            self.toggle_repeat();
        }
        if ui.clicked(id("pill-queue")) {
            self.toggle_pane(PaneTab::Queue);
        }
        if ui.clicked(id("pill-lyrics")) {
            self.toggle_pane(PaneTab::Lyrics);
        }
        if ui.clicked(id("pane-tab-queue")) {
            self.pane = Some(PaneTab::Queue);
        }
        if ui.clicked(id("pane-tab-lyrics")) {
            self.pane = Some(PaneTab::Lyrics);
        }
        if ui.clicked(id("pane-close")) || ui.clicked(id("pane-scrim")) {
            self.pane = None;
        }
        if ui.clicked(id("home-retry")) {
            self.images.clear_failed();
            self.home.set_feed(Feed::Loading);
            self.backend.home();
        }
        if ui.clicked(id("home-offline-play")) {
            let songs = self.home.playable_offline_songs();
            if !songs.is_empty() {
                self.play_list(songs, 0);
            }
        }
        if ui.clicked(id("home-offline-shuffle")) {
            let songs = self.home.playable_offline_songs();
            if !songs.is_empty() {
                self.play_list_shuffled(songs);
            }
        }
        if ui.clicked(id("home-insights-strip")) {
            self.insights_ui.open = true;
        }
        let bento_tiles = self.home.bento_tiles();
        for (i, tile) in bento_tiles.into_iter().enumerate() {
            if ui.clicked(id_at("home-bento-play", i)) || ui.clicked(id_at("home-bento-tile", i)) {
                match tile.kind {
                    crate::pages::home::BentoKind::Song(song) => self.pick(song),
                    crate::pages::home::BentoKind::Collection(cid) => {
                        let opened = Opened { id: cid, title: tile.title, cover: tile.cover };
                        self.open(opened, ui.clicked_rect());
                    }
                }
                break;
            }
        }
    }

    pub(super) fn download_current_song(&mut self) {
        if let Some(song) = self.current.clone() {
            match song.source.as_deref() {
                Some("local") => self.toast("Already stored on this computer.".into()),
                Some(s) if s.starts_with("link:") => {
                    self.backend.save_from_device(song);
                    self.toast("Copying from the phone...".into());
                }
                _ if natki_core::sources::is_live_remote_song(&song) => {
                    self.toast("Live radio streams can't be downloaded.".into());
                }
                _ if self.offline_active.contains_key(&song.id) => {
                    self.backend.cancel_download(song.id);
                }
                _ if self.offline_ids.contains(&song.id) && !self.offline_broken.contains(&song.id) => {
                    self.toast("Already saved for offline listening.".into());
                }
                _ => {
                    let hq = settings_prefs::high_quality_stream(&self.settings);
                    self.backend.download_song(song, hq);
                }
            }
        }
    }

    pub(super) fn toggle_pane(&mut self, tab: PaneTab) {
        self.pane = if self.pane == Some(tab) { None } else { Some(tab) };
    }
}
