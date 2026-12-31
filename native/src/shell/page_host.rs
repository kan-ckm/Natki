// puts the open page in the window and acts on what it asks for

use super::*;

impl Shell {
    pub(super) fn page(&mut self, ui: &mut Ui, scene: &mut Scene, text: &mut TextSystem, spot: PageSpot<'_>) {
        let PageSpot { main, content_x, m, time } = spot;
        // close on back click before reading the route or artist flags so the closing transition starts on this frame
        if self.route.is_some() && ui.clicked(id("collection-back")) {
            self.close_route();
        } else if self.closing_route.is_none() && self.route.is_none() && self.artist.is_some() && ui.clicked(id("artist-back")) {
            self.close_artist();
        }
        let page_state = (self.route.is_some(), self.artist.is_some(), self.search.category.is_some());

        let anim = settings_prefs::animations_enabled(&self.settings);
        let dur = if !anim {
            0.0
        } else if self.route.is_some() {
            0.54
        } else {
            0.40
        };
        let route_open = self.route_progress.unwrap_or_else(|| ui.flag(id("route-open"), self.route.is_some(), dur));
        if route_open <= 0.001 {
            self.closing_route = None;
        }
        let has_route_layer = route_open > 0.001 && (self.route.is_some() || self.closing_route.is_some());

        // draw the underlying tab whenever no collection page covers it (or while the card morph is mid-flight)
        if !has_route_layer || route_open < 0.999 {
            let under_moving = has_route_layer && route_open < 0.999;
            if under_moving {
                let s = 1.0 - 0.024 * route_open;
                scene.push_transform(s, (main.x + main.w * 0.5, main.y + main.h * 0.5), (0.0, 0.0));
            }
            self.base_page(ui, scene, text, PageSpot { main, content_x, m, time });
            if under_moving {
                scene.pop_transform();
                scene.fill(main, 0.0, Color::BLACK.with_alpha(0.55 * route_open));
            }
        }

        if has_route_layer {
            let moving = route_open < 0.999;
            if moving {
                let fallback = Rect::new(main.x + main.w * 0.5 - 90.0, main.y + main.h * 0.5 - 90.0, 180.0, 180.0);
                let from = self.route_from.unwrap_or(fallback);
                let lerp = |a: f32, b: f32| a + (b - a) * route_open;
                let rect = Rect::new(lerp(from.x, main.x), lerp(from.y, main.y), lerp(from.w, main.w), lerp(from.h, main.h));
                let radius = 16.0 * (1.0 - route_open) + 28.0 * (std::f32::consts::PI * route_open).sin();
                let (scale, offset) = morph_transform(main, rect);
                scene.push_clip(rect, radius);
                scene.push_transform(scale, (0.0, 0.0), offset);
                scene.push_opacity((route_open * 2.8).min(1.0));
            }
            self.collection_page(ui, scene, text, main, content_x, m);
            if moving {
                scene.pop_opacity();
                scene.pop_transform();
                scene.pop_clip();
            }
        }

        // keep redrawing if drawing a page opened or closed a layer after its flag was read
        if (self.route.is_some(), self.artist.is_some(), self.search.category.is_some()) != page_state {
            ui.keep_moving();
        }
    }

    // the tab, or an artist's page grown over it from the card that opened it
    pub(super) fn base_page(&mut self, ui: &mut Ui, scene: &mut Scene, text: &mut TextSystem, spot: PageSpot<'_>) {
        let PageSpot { main, content_x, m, time } = spot;
        let anim = settings_prefs::animations_enabled(&self.settings);
        let dur = if !anim { 0.0 } else if self.artist.is_some() { 0.54 } else { 0.40 };
        let open = self.route_progress.filter(|_| self.artist.is_some()).unwrap_or_else(|| ui.flag(id("artist-open"), self.artist.is_some(), dur));
        if open <= 0.001 {
            self.closing_artist = None;
        }
        let layer = open > 0.001 && (self.artist.is_some() || self.closing_artist.is_some());
        if !layer || open < 0.999 {
            let moving = layer;
            if moving {
                scene.push_transform(1.0 - 0.024 * open, (main.x + main.w * 0.5, main.y + main.h * 0.5), (0.0, 0.0));
            }
            self.tab_page(ui, scene, text, PageSpot { main, content_x, m, time });
            if moving {
                scene.pop_transform();
                scene.fill(main, 0.0, Color::BLACK.with_alpha(0.55 * open));
            }
        }
        if !layer {
            return;
        }
        let moving = open < 0.999;
        if moving {
            let fallback = Rect::new(main.x + main.w * 0.5 - 90.0, main.y + main.h * 0.5 - 90.0, 180.0, 180.0);
            let from = self.artist_from.unwrap_or(fallback);
            let lerp = |a: f32, b: f32| a + (b - a) * open;
            let rect = Rect::new(lerp(from.x, main.x), lerp(from.y, main.y), lerp(from.w, main.w), lerp(from.h, main.h));
            let radius = from.w.min(from.h) * 0.5 * (1.0 - open) + 28.0 * (std::f32::consts::PI * open).sin();
            let (scale, offset) = morph_transform(main, rect);
            scene.push_clip(rect, radius);
            scene.push_transform(scale, (0.0, 0.0), offset);
            scene.push_opacity((open * 2.8).min(1.0));
        }
        self.artist_page(ui, scene, text, main, content_x, m);
        if moving {
            scene.pop_opacity();
            scene.pop_transform();
            scene.pop_clip();
        }
    }

    pub(super) fn page_frame(&self, main: Rect, content_x: f32, m: &Metrics) -> Frame {
        let clear = if self.mac {
            PAGE_PAD_TOP
        } else {
            (window_controls::BOTTOM - OUTER_GAP + 6.0).max(PAGE_PAD_TOP)
        };
        let has_controls = !self.mac;
        let sticky_right = sticky_bar_right_inset(main.right(), m.width, has_controls, m.gutter);
        // with the bar above, the page starts under it and is already past the window buttons
        let t = self.dock.page;
        let (under, lift) = if settings_prefs::floating_island_enabled(&self.settings) {
            (dock::HEAD_GAP + DOCK_H + 16.0, dock::HEAD_GAP + DOCK_H + 4.0)
        } else {
            (PAGE_PAD_TOP, 0.0)
        };
        Frame {
            content_x,
            gutter: m.gutter,
            sticky_right: sticky_right + (m.gutter - sticky_right) * t,
            width: main.w,
            top: clear + (under - clear) * t,
            lift: lift * t,
            bottom: 32.0,
        }
    }

    pub(super) fn artist_page(&mut self, ui: &mut Ui, scene: &mut Scene, text: &mut TextSystem, main: Rect, content_x: f32, m: &Metrics) {
        let scale = scene.scale();
        let closing = self.artist.is_none();
        let Some(view) = (if closing { self.closing_artist.take() } else { self.artist.take() }) else { return };
        scene.fill(main, 0.0, panel());
        let live = self.artist_canvas_image;
        self.artist_banner_visible = ui.scroll_offset(id("artist")) < ArtistView::hero_height(main.h, self.page_frame(main, content_x, m).lift);
        let fade_id = sub(id("artist-canvas-fade"), id(&view.id));
        let fade = ui.flag(fade_id, live.is_some(), if settings_prefs::animations_enabled(&self.settings) { 0.6 } else { 0.0 });
        let clicked_rect = ui.clicked_rect();
        let frame = self.page_frame(main, content_x, m);
        let playing_id = self.current.as_ref().map(|s| s.id.clone());
        let playback = crate::pages::PagePlayback { playing_id: playing_id.as_deref(), sounding: self.playing(), shuffle: self.shuffle };
        let animations = settings_prefs::animations_enabled(&self.settings);
        let glass = settings_prefs::blur_enabled(&self.settings);
        let followed = self.library.snapshot().is_some_and(|s| s.is_artist_followed(&view.id));
        let (action, picks) = {
            let mut covers = Covers::new(&mut self.images, &self.backend, scale);
            let (el, action) = view.view(
                ui,
                &mut covers,
                crate::pages::artist::ArtistViewArgs {
                    frame: &frame,
                    area: main,
                    live,
                    live_fade: fade,
                    playback,
                    followed,
                    animations,
                    glass,
                },
            );
            ui.render(scene, text, el, main);
            (action, covers.take())
        };
        let songs = view.songs();
        let reload = view.id.clone();
        if closing {
            self.closing_artist = Some(view);
            return;
        }
        self.artist = Some(view);
        match action {
            ArtistAction::None => {}
            ArtistAction::Back => self.close_artist(),
            ArtistAction::Retry => {
                if let Some(a) = self.artist.as_mut() {
                    a.loaded = None;
                }
                self.backend.artist(&reload);
            }
            ArtistAction::Play(list, shuffle) => {
                if list.is_empty() {
                    self.toast("Nothing here to play yet.".into());
                } else if shuffle {
                    self.play_list_shuffled(list);
                } else {
                    self.play_list(list, 0);
                }
            }
            ArtistAction::TogglePlay => self.toggle_play(),
            ArtistAction::ToggleShuffle => self.set_shuffle(!self.shuffle),
            ArtistAction::ToggleFollow => {
                if let Some(a) = &self.artist {
                    let (name, thumbnail, subscribers) = match &a.loaded {
                        Some(Ok(d)) => (
                            d.page.artist.title.clone(),
                            d.page.artist.thumbnail.clone(),
                            d.page.subscribers.clone(),
                        ),
                        _ => (a.name.clone(), None, None),
                    };
                    self.backend.playlist(PlaylistEdit::ToggleFollowArtist {
                        id: a.id.clone(),
                        name,
                        thumbnail,
                        subscribers,
                    });
                }
            }
            ArtistAction::Radio => match songs.first().cloned() {
                Some(first) => self.pick(first),
                None => self.toast("No songs available to start radio.".into()),
            },
            ArtistAction::Open(item) => {
                if let Some(opened) = crate::pages::opens(&item) {
                    self.open(opened, clicked_rect);
                }
            }
        }
        self.follow(picks, ui, clicked_rect);
    }

    // a search made it to a result, so the words are worth keeping in the history
    pub(super) fn remember_search(&mut self) {
        let q = self.search.query.trim().to_string();
        if q.is_empty() || natki_core::integrations::is_supported_music_url(&q) {
            return;
        }
        self.settings.recent_searches.retain(|s| !s.eq_ignore_ascii_case(&q));
        self.settings.recent_searches.insert(0, q);
        self.settings.recent_searches.truncate(20);
        self.backend.update_settings(self.settings.clone());
    }

    pub(super) fn tab_page(&mut self, ui: &mut Ui, scene: &mut Scene, text: &mut TextSystem, spot: PageSpot<'_>) {
        let PageSpot { main, content_x, m, time } = spot;
        let scale = scene.scale();
        let frame = self.page_frame(main, content_x, m);
        let clicked_rect = ui.clicked_rect().or_else(|| ui.input.pointer.map(|(x, y)| Rect::new(x - 84.0, y - 84.0, 168.0, 168.0)));
        match self.tab {
            Tab::Home => {
                let show_bento = settings_prefs::home_bento_enabled(&self.settings);
                let animations = settings_prefs::animations_enabled(&self.settings);
                let playing = self.playing();
                match self.home.update_hero(ui, main.h, crate::pages::home::HeroTurn {
                        current: self.current.as_ref(),
                        playing,
                        auto_turn: self.settings.hero_auto_turn,
                        animations,
                        time,
                    }) {
                    HeroAction::Play(song) => self.pick(song),
                    HeroAction::AddToQueue(song) => {
                        self.add_to_queue(song);
                        self.toast("Added to the end of the queue.".into());
                    }
                    HeroAction::TogglePlay => self.toggle_play(),
                    HeroAction::Open(opened) => self.open(opened, clicked_rect),
                    HeroAction::None => {}
                }
                let cover = self.current.as_ref().map(|s| s.thumbnail.as_str()).or_else(|| self.home.first_cover());
                self.home.backdrop(scene, main, cover.and_then(|url| self.images.theme(url)));
                let playing = self.playing();
                let mut covers = Covers::new(&mut self.images, &self.backend, scale);
                let opts = crate::pages::home::HomeViewOpts { show_bento };
                let view = self.home.view(ui, &mut covers, &frame, main.h, self.current.as_ref(), playing, time, opts);
                ui.render(scene, text, view, main);
                if self.song_drag.is_playlist_active() && self.song_drag.is_dragged_playlist_reorderable() {
                    let dragged_id = self.song_drag.dragged_playlist_id().map(str::to_string);
                    for (tid, pid) in self.home.playlist_card_targets() {
                        if dragged_id.as_deref() != Some(pid.as_str()) {
                            self.song_drag.register_target(
                                tid,
                                song_drag::DropTarget::ReorderPlaylist {
                                    onto_id: pid,
                                    tile_id: tid,
                                },
                            );
                        }
                    }
                }
                let picks = covers.take();
                self.follow(picks, ui, clicked_rect);
            }
            Tab::Library => {
                let animations = settings_prefs::animations_enabled(&self.settings);
                let glass = settings_prefs::blur_enabled(&self.settings);
                let (liked_drag, liked_moved) = self.library.reorder_liked(ui);
                if let Some((song_id, onto)) = liked_moved {
                    self.backend.playlist(PlaylistEdit::Move {
                        playlist_id: crate::backend::LOCAL_LIKED_ID.to_string(),
                        song_id,
                        onto,
                    });
                }
                let playing_id = self.current.as_ref().map(|s| s.id.clone());
                let playback = crate::pages::PagePlayback { playing_id: playing_id.as_deref(), sounding: self.playing(), shuffle: self.shuffle };
                let mut covers = Covers::new(&mut self.images, &self.backend, scale);
                let (view, action) = self.library.view(
                    ui,
                    &mut covers,
                    crate::pages::library::LibraryViewArgs {
                        frame: &frame,
                        area: main,
                        liked_drag: &liked_drag,
                        offline_ids: &self.downloads.ids,
                        offline_active: &self.downloads.active,
                        release_check_busy: self.release_check_busy,
                        playback,
                        animations,
                        glass,
                    },
                );
                ui.render(scene, text, view, main);
                let picks = covers.take();
                match action {
                    LibraryAction::Play(songs, i) => self.play_list(songs, i),
                    LibraryAction::Shuffle(songs) => self.play_list_shuffled(songs),
                    LibraryAction::TogglePlay => self.toggle_play(),
                    LibraryAction::ToggleShuffle => self.set_shuffle(!self.shuffle),
                    LibraryAction::OpenArtist { id, name } => {
                        if self.library.snapshot().is_some_and(|s| s.followed_artists.iter().any(|a| a.id == id && a.has_unseen_release)) {
                            self.backend.playlist(PlaylistEdit::MarkArtistReleaseSeen(id.clone()));
                        }
                        self.open_artist(id, name, clicked_rect);
                    }
                    LibraryAction::OpenArtistRelease { artist_id, opened } => {
                        self.backend.playlist(PlaylistEdit::MarkArtistReleaseSeen(artist_id));
                        self.open(opened, clicked_rect);
                    }
                    LibraryAction::Menu(item) => sheet::open_item(self, item, id("pointer-menu"), ui.input.pointer),
                    LibraryAction::NewPlaylist => playlist_form::open_new(self, Vec::new()),
                    LibraryAction::DownloadAllLibrary => {
                        self.backend.download_all_library(settings_prefs::high_quality_stream(&self.settings));
                    }
                    LibraryAction::DownloadSongs(songs) => {
                        self.backend.download_batch(songs, settings_prefs::high_quality_stream(&self.settings));
                    }
                    LibraryAction::CancelDownloads => self.backend.cancel_all_downloads(),
                    LibraryAction::OpenMediaServers => self.open_settings(Some("media_servers"), None),
                    LibraryAction::BrowseRemote { account_id, query } => {
                        self.library.browse_remote_server(&account_id, query, &self.backend);
                    }
                    LibraryAction::HandoffDrag(song, ptr) => {
                        self.song_drag.handoff_from_reorder(song, ptr, ui.time(), None);
                    }
                    LibraryAction::MultiSelect { songs, index, cmd, shift } => {
                        self.multi_select.handle_click("lib:songs", None, &songs, index, cmd, shift);
                    }
                    other => {
                        if let Some(opened) = self.library.handle(other, &self.backend) {
                            self.open(opened, clicked_rect);
                        }
                    }
                }
                if self.song_drag.is_song_active() {
                    if let Some(snap) = self.library.snapshot() {
                        let lib_filter = self.library.filter();
                        if lib_filter == crate::pages::library::FILTER_ALL {
                            self.song_drag.register_target(
                                id_at("lib-cat", 0),
                                song_drag::DropTarget::LibraryLiked { tile_id: id_at("lib-cat", 0) },
                            );
                        }
                        if matches!(
                            lib_filter,
                            crate::pages::library::FILTER_ALL | crate::pages::library::FILTER_PLAYLISTS
                        ) {
                            for (idx, p) in snap.playlists.iter().enumerate() {
                                if p.device_id.is_none() {
                                    let tid = id_at("lib-playlist", idx);
                                    self.song_drag.register_target(
                                        tid,
                                        song_drag::DropTarget::LibraryPlaylist {
                                            playlist_id: p.id.clone(),
                                            name: p.name.clone(),
                                            tile_id: tid,
                                        },
                                    );
                                }
                            }
                        }
                    }
                } else if self.song_drag.is_playlist_active() && self.song_drag.is_dragged_playlist_reorderable() {
                    if let Some(snap) = self.library.snapshot() {
                        let dragged_id = self.song_drag.dragged_playlist_id().map(str::to_string);
                        let lib_filter = self.library.filter();
                        if matches!(
                            lib_filter,
                            crate::pages::library::FILTER_ALL | crate::pages::library::FILTER_PLAYLISTS
                        ) {
                            for (idx, p) in snap.playlists.iter().enumerate() {
                                if p.device_id.is_none() && dragged_id.as_deref() != Some(p.id.as_str()) {
                                    let tid = id_at("lib-playlist", idx);
                                    self.song_drag.register_target(
                                        tid,
                                        song_drag::DropTarget::ReorderPlaylist {
                                            onto_id: p.id.clone(),
                                            tile_id: tid,
                                        },
                                    );
                                }
                            }
                        }
                        for (idx, saved) in snap.saved_collections.iter().enumerate() {
                            if dragged_id.as_deref() == Some(saved.id.as_str()) {
                                continue;
                            }
                            let prefix = match lib_filter {
                                crate::pages::library::FILTER_ALL => {
                                    if saved.is_pinned { "lib-saved-pin" } else { "lib-saved-all" }
                                }
                                _ => "lib-saved",
                            };
                            let tid = id_at(prefix, idx);
                            self.song_drag.register_target(
                                tid,
                                song_drag::DropTarget::ReorderPlaylist {
                                    onto_id: saved.id.clone(),
                                    tile_id: tid,
                                },
                            );
                        }
                    }
                }
                self.follow(picks, ui, clicked_rect);
            }
            Tab::Local => {
                let folders = self.settings.shared_folders.clone();
                let files = self.settings.local_files.clone();
                let playing_id = self.current.as_ref().map(|s| s.id.clone());
                let playback = crate::pages::PagePlayback { playing_id: playing_id.as_deref(), sounding: self.playing(), shuffle: self.shuffle };
                let animations = settings_prefs::animations_enabled(&self.settings);
                let glass = settings_prefs::blur_enabled(&self.settings);
                let (local_drag, local_moved) = self.local.reorder_songs(ui);
                if let Some((track_id, onto_id)) = local_moved {
                    self.backend.reorder_local(track_id, onto_id);
                    self.home.set_local_tracks(&self.local.tracks);
                }
                let (action, picks) = {
                    let mut covers = Covers::new(&mut self.images, &self.backend, scale);
                    let (view, action) = self.local.view(
                        ui,
                        &mut covers,
                        crate::pages::local::LocalViewArgs {
                            frame: &frame,
                            area: main,
                            drag: &local_drag,
                            folders: &folders,
                            files: &files,
                            playback,
                            animations,
                            glass,
                        },
                    );
                    ui.render(scene, text, view, main);
                    (action, covers.take())
                };
                match action {
                    LocalAction::None => {}
                    LocalAction::Play(songs, i) => self.play_list(songs, i),
                    LocalAction::Shuffle(songs) => self.play_list_shuffled(songs),
                    LocalAction::TogglePlay => self.toggle_play(),
                    LocalAction::ToggleShuffle => self.set_shuffle(!self.shuffle),
                    LocalAction::Menu(item) => sheet::open_item(self, item, id("pointer-menu"), ui.input.pointer),
                    LocalAction::AddFolder => self.backend.pick_music_folder(),
                    LocalAction::ImportFiles => self.backend.pick_local_files(),
                    LocalAction::ScanOs => {
                        self.local.scanning = true;
                        self.backend.scan_os_local();
                    }
                    LocalAction::Rescan => {
                        self.local.scanning = true;
                        self.backend.rescan_local();
                    }
                    LocalAction::RemoveFolder(folder) => self.backend.remove_local_folder(folder),
                    LocalAction::RemoveFile(file) => self.backend.remove_local_file(file),
                    LocalAction::HandoffDrag(song, ptr) => {
                        self.song_drag.handoff_from_reorder(song, ptr, ui.time(), None);
                    }
                    LocalAction::MultiSelect { songs, index, cmd, shift } => {
                        self.multi_select.handle_click("tab:local", None, &songs, index, cmd, shift);
                    }
                }
                self.follow(picks, ui, clicked_rect);
            }
            Tab::Search => {
                if std::mem::take(&mut self.focus_search) {
                    ui.focus(id(crate::pages::search::FIELD));
                }
                let history = self.settings.recent_searches.clone();
                let hide_explicit = self.settings.hide_explicit;
                let (actions, picks) = {
                    let mut covers = Covers::new(&mut self.images, &self.backend, scale);
                    let (view, actions) = self.search.view(ui, &mut covers, crate::pages::search::SearchViewArgs {
                            frame: &frame,
                            history: &history,
                            library: self.library.snapshot(),
                            local_tracks: &self.local.tracks,
                            hide_explicit,
                        });
                    ui.render(scene, text, view, main);
                    (actions, covers.take())
                };
                for action in actions {
                    match action {
                        SearchAction::Search { query, filter, submit } => {
                            if submit {
                                self.remember_search();
                            }
                            self.backend.search(&query, filter, hide_explicit);
                        }
                        SearchAction::LoadMore { query, filter, token } => self.backend.search_more(&query, filter, &token, hide_explicit),
                        SearchAction::Suggest(q) => self.backend.search_suggestions(&q, hide_explicit),
                        SearchAction::Moods => self.backend.moods(),
                        SearchAction::PrefetchMoodCovers { browse_id, params } => self.backend.mood_covers(&browse_id, params.as_deref()),
                        SearchAction::OpenCategory { browse_id, params, title, color } => {
                            self.backend.category(&browse_id, params.as_deref());
                            self.search.category = Some(crate::pages::search::Category { title, color, browse_id, items: None });
                        }
                        SearchAction::CloseCategory => self.search.category = None,
                        SearchAction::Forget(i) => {
                            if i < self.settings.recent_searches.len() {
                                self.settings.recent_searches.remove(i);
                                self.backend.update_settings(self.settings.clone());
                            }
                        }
                        SearchAction::ToggleSaveCollection { id, kind, title, subtitle, cover } => {
                            self.backend.playlist(PlaylistEdit::ToggleSavedCollection { id, kind, title, subtitle, cover });
                        }
                    }
                }
                if picks.any() && self.search.category.is_none() {
                    self.remember_search();
                }
                self.follow(picks, ui, clicked_rect);
            }
        }
    }

    // an album or playlist page with a subtle theme wash at the top and a full-width track table
    pub(super) fn collection_page(&mut self, ui: &mut Ui, scene: &mut Scene, text: &mut TextSystem, main: Rect, content_x: f32, m: &Metrics) {
        let scale = scene.scale();
        let is_closing = self.route.is_none();
        let Some(mut page) = (if is_closing { self.closing_route.take() } else { self.route.take() }) else { return };
        let target = page.cover().and_then(|url| self.images.theme(url)).unwrap_or(surface());
        let fade = |ui: &mut Ui, part: u64, v: f32| ui.anim(sub(id("collection-theme"), part), v, 0.6, Curve::Ease);
        let theme = Color::rgba(fade(ui, 0, target.r), fade(ui, 1, target.g), fade(ui, 2, target.b), 1.0);
        let playing_id = self.current.as_ref().map(|s| s.id.clone());
        let sounding = self.playing();
        let frame = self.page_frame(main, content_x, m);
        scene.fill(main, 0.0, panel());
        // your own playlist's songs and Liked Songs can be dragged into a new order, and a drop is saved by song id
        let animations = settings_prefs::animations_enabled(&self.settings);
        let glass = settings_prefs::blur_enabled(&self.settings);
        page.editable = matches!(&page.opened.id, CollectionId::Playlist(pid) if pid == crate::backend::LOCAL_LIKED_ID || sheet::is_yours(self, pid));
        let (drag, moved) = page.reorder(ui);
        if let (Some((song_id, onto)), CollectionId::Playlist(pid)) = (moved, &page.opened.id) {
            self.backend.playlist(PlaylistEdit::Move { playlist_id: pid.clone(), song_id, onto });
        }
        let save_state = match &page.opened.id {
            CollectionId::Album(bid) if natki_core::sources::is_remote_collection_id(bid) => None,
            CollectionId::Playlist(pid) if natki_core::sources::is_remote_collection_id(pid) => None,
            CollectionId::Album(bid) => Some(self.library.snapshot().is_some_and(|s| s.is_collection_saved(SavedCollectionKind::Album, bid))),
            CollectionId::Playlist(pid) if sheet::is_local_or_device(self, pid) => None,
            CollectionId::Playlist(pid) => Some(self.library.snapshot().is_some_and(|s| s.is_collection_saved(SavedCollectionKind::Playlist, pid))),
        };
        let save_meta = (
            page.collection().map(|c| c.title.clone()).unwrap_or_else(|| page.opened.title.clone()),
            page.collection().map(|c| c.subtitle.clone()).filter(|s| !s.trim().is_empty()),
            page.cover().map(str::to_string),
        );
        let playback = crate::pages::PagePlayback { playing_id: playing_id.as_deref(), sounding, shuffle: self.shuffle };
        let action = {
            let mut covers = Covers::new(&mut self.images, &self.backend, scale);
            page.backdrop(scene, &mut covers, main, theme);
            let (view, action) = page.view(ui, &mut covers, crate::pages::collection::CollectionViewArgs {
                    frame: &frame,
                    area: main,
                    playback,
                    drag: &drag,
                    liked_ids: &self.liked_ids,
                    offline_ids: &self.downloads.ids,
                    offline_broken: &self.downloads.broken,
                    offline_active: &self.downloads.active,
                    save_state,
                    animations,
                    glass,
                });
            ui.render(scene, text, view, main);
            action
        };
        let songs = page.songs().to_vec();
        let reload = page.opened.id.clone();
        if is_closing {
            self.closing_route = Some(page);
            return;
        }
        self.route = Some(page);
        match action {
            Action::None => {}
            Action::Back => self.close_route(),
            Action::Retry => {
                if let Some(r) = self.route.as_mut() {
                    r.loaded = None;
                }
                self.backend.collection(reload);
            }
            Action::Play(i) => self.play_list(songs, i),
            Action::PlayList(filtered_songs, i) => self.play_list(filtered_songs, i),
            Action::TogglePlay => self.toggle_play(),
            Action::Shuffle => self.play_list_shuffled(songs),
            Action::ShuffleList(filtered_songs) => self.play_list_shuffled(filtered_songs),
            Action::ToggleShuffle => self.set_shuffle(!self.shuffle),
            Action::ToggleSave => {
                let (title, subtitle, cover) = save_meta;
                let (id, kind) = match reload {
                    CollectionId::Album(bid) => (bid, SavedCollectionKind::Album),
                    CollectionId::Playlist(pid) => (pid, SavedCollectionKind::Playlist),
                };
                self.backend.playlist(PlaylistEdit::ToggleSavedCollection { id, kind, title, subtitle, cover });
            }
            Action::DownloadAll => {
                let hq = settings_prefs::high_quality_stream(&self.settings);
                self.backend.download_batch(songs, hq);
            }
            Action::CancelDownloads => {
                for song in &songs {
                    if self.downloads.is_active(&song.id) {
                        self.backend.cancel_download(song.id.clone());
                    }
                }
            }
            Action::HandoffDrag(song, ptr) => {
                self.song_drag.handoff_from_reorder(song, ptr, ui.time(), None);
            }
            Action::SaveAsPlaylist(list) => {
                playlist_form::open_new(self, list);
            }
            Action::MultiSelect { visible, index, cmd, shift } => {
                let ctx = self.active_select_context().unwrap_or_else(|| "collection".into());
                let editable_pid = match &reload {
                    CollectionId::Playlist(pid) if sheet::is_yours(self, pid) => Some(pid.clone()),
                    _ => None,
                };
                self.multi_select.handle_click(&ctx, editable_pid, &visible, index, cmd, shift);
            }
            Action::Menu(i, at_pointer) => {
                if let Some(song) = songs.get(i).cloned() {
                    sheet::open_listed(self, song, &reload, id_at("collection-more", i), if at_pointer { ui.input.pointer } else { None });
                }
            }
        }
    }
}
