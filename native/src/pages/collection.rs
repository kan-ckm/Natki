// an album or playlist detail view with a light theme top wash, compact 1:1 cover header, and unified full-width track table

use super::filter_bar::{self, SongSort, SortMenuSpec};
use super::shelves::Frame;
use super::{liked_heart_cover, play_pause_pill, play_pause_pill_interactive, shuffle_pill, shuffle_pill_interactive, sticky_expanding_height, sticky_glass_layers, sticky_progress, Covers, Opened, PagePlayback};
use crate::backend::{Collection, CollectionId};
use crate::gfx::{Color, Fill, Rect, Scene};
use crate::theme::{bold, display, font, mono, accent, accent_ink, border_glass, border_subtle, DOCK_GLASS_BLUR, DOCK_GLASS_SATURATION, glass_tint, pill_active, surface, surface_hover, text_color, text_secondary, text_tertiary};
use crate::ui::{col, div, hover_droplet, icon, id, id_at, image, row, sub, text, text_raw, DropletStyle, El, HoldReorderOpts, Reorder, Spring, Ui};
use crate::widgets::{bounce, hover, text_field, TextFieldOpts};
use natki_core::youtube::models::SongItem;
use natki_core::youtube::search::fold_phrase;
use std::collections::{HashMap, HashSet};

// unified 48px track table row (40px thumb + 4px vertical padding each side) with 2px gap => stride 50
const THUMB: f32 = 40.0;
const ROW_PAD: f32 = 4.0;
const NAME_GAP: f32 = 10.0;
const INDEX_W: f32 = 26.0;
const OFFLINE_W: f32 = 22.0;
const TIME_W: f32 = 76.0;
const MORE_W: f32 = 28.0;
const GRIP_W: f32 = 28.0;

const STRIDE: f32 = THUMB + ROW_PAD * 2.0 + 2.0;
const LIFTED: Color = Color::hex(0x2a2a2e);
const PILL_H: f32 = 34.0;
const COMPACT_BAR_H: f32 = 44.0;
const STICKY_REVEAL_SPAN: f32 = 72.0;
const FILTER_BAR_H: f32 = 38.0;
const TABLE_PAD_TOP: f32 = 6.0;
const TABLE_PAD_BOTTOM: f32 = 4.0;
const THEME_SAMPLE: f32 = 56.0;
const POCKET_EXPAND: f32 = 12.0;
const POCKET_STIFFNESS: f32 = 520.0;
const POCKET_DAMPING_RATIO: f32 = 0.85;
const AUTO_SCROLL_EDGE: f32 = 64.0;
const AUTO_SCROLL_SPEED: f32 = 440.0;
const SORT_MENU_W: f32 = 196.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SongFilter {
    #[default]
    All,
    Liked,
    Downloaded,
    NotDownloaded,
    Local,
}

impl SongFilter {
    fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Liked => "Liked",
            Self::Downloaded => "Downloaded",
            Self::NotDownloaded => "Not downloaded",
            Self::Local => "Local",
        }
    }
}

#[derive(Clone, Copy, Default)]
struct PocketAnim {
    spring: Spring,
    was_dragging: bool,
}

pub struct CollectionPage {
    pub opened: Opened,
    pub loaded: Option<Result<Collection, String>>,
    // one of your own playlists, whose songs can be dragged into a new order
    pub editable: bool,
    // compact live search filter inside this playlist or album
    pub filter: String,
    pub song_filter: SongFilter,
    pub sort: SongSort,
    pub sort_desc: bool,
    pub sort_menu_open: bool,
}

#[derive(Debug, PartialEq)]
pub enum Action {
    None,
    Play(usize),
    PlayList(Vec<SongItem>, usize),
    TogglePlay,
    Shuffle,
    ShuffleList(Vec<SongItem>),
    ToggleShuffle,
    ToggleSave,
    DownloadAll,
    CancelDownloads,
    Back,
    Retry,
    // a song's menu, from its ••• (anchored there) or a right click (at the pointer)
    Menu(usize, bool),
    HandoffDrag(SongItem, (f32, f32)),
    SaveAsPlaylist(Vec<SongItem>),
    MultiSelect { visible: Vec<SongItem>, index: usize, cmd: bool, shift: bool },
}

impl CollectionPage {
    pub fn new(opened: Opened) -> Self {
        Self {
            opened,
            loaded: None,
            editable: false,
            filter: String::new(),
            song_filter: SongFilter::All,
            sort: SongSort::Custom,
            sort_desc: false,
            sort_menu_open: false,
        }
    }

    pub fn is_filtered_or_sorted(&self) -> bool {
        !self.filter.trim().is_empty() || self.song_filter != SongFilter::All || self.sort != SongSort::Custom || self.sort_desc
    }

    // reads a hold-or-grip drag on your own playlist's rows, auto-scrolls near viewport edges, and moves the song immediately on drop
    pub fn reorder(&mut self, ui: &mut Ui, animations: bool) -> (Reorder, Option<(String, String)>) {
        let count = self.collection().map_or(0, |c| c.songs.len());
        if !self.editable || count == 0 || self.is_filtered_or_sorted() || self.sort_menu_open {
            return (Reorder::default(), None);
        }
        let list_id = id("collection-rows");
        let opts = HoldReorderOpts { animations, ..HoldReorderOpts::default() };
        let drag = ui.reorder_hold(list_id, count, STRIDE, opts, |i| id_at("collection-grip", i), |i| id_at("collection-row", i));
        if drag.dragging.is_some() {
            if let (Some(list_rect), Some((_, py))) = (ui.rect(list_id), drag.pointer) {
                let dt = ui.dt();
                let top_inset = if ui.scroll_offset(list_id) > 120.0 { 124.0 } else { 0.0 };
                if py < list_rect.y + top_inset + AUTO_SCROLL_EDGE {
                    let f = ((list_rect.y + top_inset + AUTO_SCROLL_EDGE - py) / AUTO_SCROLL_EDGE).clamp(0.0, 1.0);
                    ui.nudge_scroll(list_id, -AUTO_SCROLL_SPEED * f * dt);
                } else if py > list_rect.bottom() - AUTO_SCROLL_EDGE {
                    let f = ((py - (list_rect.bottom() - AUTO_SCROLL_EDGE)) / AUTO_SCROLL_EDGE).clamp(0.0, 1.0);
                    ui.nudge_scroll(list_id, AUTO_SCROLL_SPEED * f * dt);
                }
            }
        }
        let Some((from, to, _)) = drag.dropped else { return (drag, None) };
        let Some(Ok(collection)) = self.loaded.as_mut() else { return (drag, None) };
        let moved = (collection.songs[from].id.clone(), collection.songs[to].id.clone());
        let song = collection.songs.remove(from);
        collection.songs.insert(to, song);
        (drag, Some(moved))
    }

    pub fn collection(&self) -> Option<&Collection> {
        self.loaded.as_ref().and_then(|r| r.as_ref().ok())
    }

    pub fn is_liked_songs(&self) -> bool {
        matches!(&self.opened.id, CollectionId::Playlist(pid) if pid == crate::backend::LOCAL_LIKED_ID)
    }

    pub fn cover(&self) -> Option<&str> {
        if self.is_liked_songs() {
            return None;
        }
        self.collection().and_then(|c| c.cover.as_deref()).or(self.opened.cover.as_deref())
    }

    pub fn songs(&self) -> &[SongItem] {
        self.collection().map_or(&[], |c| c.songs.as_slice())
    }

    // subtle linear theme wash at the top of the collection view (0 backdrop blurs)
    pub fn backdrop(&self, scene: &mut Scene, covers: &mut Covers<'_>, area: Rect, theme: Color) {
        if let Some(u) = self.cover() {
            let _ = covers.get(u, THEME_SAMPLE, THEME_SAMPLE);
        }
        let wash = Rect::new(area.x, area.y, area.w, area.h.min(300.0));
        scene.fill(
            wash,
            0.0,
            Fill::Linear {
                from: (wash.x, wash.y),
                to: (wash.x, wash.bottom()),
                start: theme.with_alpha(0.24),
                end: Color::TRANSPARENT,
            },
        );
    }

    // playback carries the live queue state so the hero and sticky pills reflect play/pause and shuffle accurately
    #[allow(clippy::too_many_arguments)]
    pub fn view<'a>(
        &'a mut self,
        ui: &mut Ui,
        covers: &mut Covers<'_>,
        frame: &Frame,
        area: Rect,
        playback: PagePlayback<'_>,
        drag: &Reorder,
        liked_ids: &HashSet<String>,
        offline_ids: &HashSet<String>,
        offline_broken: &HashSet<String>,
        offline_active: &HashMap<String, f32>,
        save_state: Option<bool>,
        animations: bool,
        glass: bool,
    ) -> (El<'a>, Action) {
        let mut action = Action::None;
        if ui.clicked(id("collection-back")) || ui.clicked(id("collection-sticky-back")) {
            action = Action::Back;
        }
        if save_state.is_some() && ui.clicked(id("collection-save")) {
            action = Action::ToggleSave;
        }
        if ui.clicked(id("collection-retry")) {
            action = Action::Retry;
        }
        if ui.clicked(id("collection-empty-reset")) {
            self.filter.clear();
            self.song_filter = SongFilter::All;
            self.sort = SongSort::Custom;
            self.sort_desc = false;
            self.sort_menu_open = false;
        }
        if ui.clicked(id("collection-sort")) {
            self.sort_menu_open = !self.sort_menu_open;
        } else if self.sort_menu_open {
            if ui.clicked(id("collection-sort-asc")) {
                self.sort_desc = false;
            } else if ui.clicked(id("collection-sort-desc")) {
                self.sort_desc = true;
            } else if let Some(k) = (0..SongSort::ALL.len()).find(|&k| ui.clicked(id_at("collection-sort-opt", k))) {
                let picked = SongSort::ALL[k];
                if picked == self.sort {
                    self.sort_desc = !self.sort_desc;
                } else {
                    self.sort = picked;
                    self.sort_desc = false;
                    self.sort_menu_open = false;
                }
            } else if ui.input.escape || (ui.input.pressed && !ui.pointer_in(id("collection-sort-menu")) && !ui.pointer_in(id("collection-sort"))) {
                self.sort_menu_open = false;
            }
        }

        let (downloadable_count, done_count, active_count, all_downloaded, has_local, song_count) = {
            let songs = self.songs();
            let dl = songs
                .iter()
                .filter(|s| s.source.is_none() || (s.is_remote_server() && !natki_core::sources::is_live_remote_song(s)))
                .count();
            let done = songs.iter().filter(|s| offline_ids.contains(&s.id)).count();
            let active = songs.iter().filter(|s| offline_active.contains_key(&s.id)).count();
            let local = songs.iter().any(|s| s.source.is_some());
            (dl, done, active, dl > 0 && done >= dl, local, songs.len())
        };

        let mut filter_options = vec![SongFilter::All];
        if !self.is_liked_songs() {
            filter_options.push(SongFilter::Liked);
        }
        if downloadable_count > 0 {
            filter_options.push(SongFilter::Downloaded);
            if done_count > 0 && done_count < downloadable_count {
                filter_options.push(SongFilter::NotDownloaded);
            }
        }
        if has_local {
            filter_options.push(SongFilter::Local);
        }
        for (k, &opt) in filter_options.iter().enumerate() {
            if ui.clicked(id_at("collection-filter-chip", k)) {
                self.song_filter = if self.song_filter == opt { SongFilter::All } else { opt };
            }
        }
        if !filter_options.contains(&self.song_filter) {
            self.song_filter = SongFilter::All;
        }

        let has_filter_bar = song_count > 1;
        let search_field = if has_filter_bar {
            let (field, _, _) = text_field(
                ui,
                id("collection-filter"),
                &mut self.filter,
                TextFieldOpts {
                    placeholder: "Search in playlist...",
                    max_len: 80,
                    height: 32.0,
                    radius: 16.0,
                    px: 12.0,
                    icon_size: 13.0,
                    icon: Some("search"),
                    clearable: false,
                    ..TextFieldOpts::default()
                },
            );
            Some(field.w(210.0).no_shrink())
        } else {
            None
        };

        let songs = self.songs();
        let query_folded = fold_phrase(&self.filter);
        let is_filtered_or_sorted = self.is_filtered_or_sorted();
        let total_count = songs.len();
        let visible_indices = visible_song_indices(songs, &query_folded, self.song_filter, self.sort, self.sort_desc, liked_ids, offline_ids);
        let shown_count = visible_indices.len();
        let visible_mine = playback.playing_id.is_some_and(|pid| visible_indices.iter().any(|&idx| songs[idx].id == pid));

        if ui.clicked(id("collection-play")) || ui.clicked(id("collection-sticky-play")) {
            action = resolve_play_action(songs, &visible_indices, is_filtered_or_sorted, visible_mine);
        }
        if ui.clicked(id("collection-shuffle")) || ui.clicked(id("collection-sticky-shuffle")) {
            action = resolve_shuffle_action(songs, &visible_indices, is_filtered_or_sorted, visible_mine);
        }

        let filter_bar = search_field.map(|search| {
            let chip_labels: Vec<&'static str> = filter_options.iter().map(|o| o.label()).collect();
            let active_chip = filter_options.iter().position(|&opt| opt == self.song_filter);
            let chips = filter_bar::filter_chips(ui, id("col-filter-drop"), "collection-filter-chip", &chip_labels, active_chip);
            let count = filter_bar::count_badge(ui, id("col-filter-count"), shown_count, total_count);
            let sort_pill = filter_bar::sort_pill(
                ui,
                id("collection-sort"),
                self.sort.label(),
                self.sort != SongSort::Custom || self.sort_desc,
                self.sort_desc,
                self.sort_menu_open,
            );
            row()
                .w_full()
                .h(FILTER_BAR_H)
                .no_shrink()
                .gap(8.0)
                .align_center()
                .child(search)
                .child(chips)
                .child(div().grow(1.0))
                .child_opt(count)
                .child(sort_pill)
        });
        if (ui.clicked(id("collection-download")) || ui.clicked(id("collection-sticky-download"))) && downloadable_count > 0 {
            if active_count > 0 {
                action = Action::CancelDownloads;
            } else if !all_downloaded {
                action = Action::DownloadAll;
            }
        }
        let usable = (frame.width - frame.content_x - frame.gutter).max(240.0);
        let cover_size = if usable < 560.0 { 116.0 } else { 172.0 };
        let show_album = usable >= 720.0;
        let album_w = (usable * 0.22).clamp(130.0, 210.0);

        let (title, subtitle) = match self.collection() {
            Some(c) => (c.title.as_str(), c.subtitle.as_str()),
            None => (self.opened.title.as_str(), ""),
        };
        let eyebrow = match &self.opened.id {
            CollectionId::Album(_) => "Album",
            CollectionId::Playlist(_) => "Playlist",
        };
        let is_liked = self.is_liked_songs();
        let sounding_here = visible_mine && playback.sounding;
        let shuffle_here = visible_mine && playback.shuffle;

        let back_id = id("collection-back");
        let back_lit = hover(ui, back_id);
        let back_btn = row()
            .id(back_id)
            .self_start()
            .h(32.0)
            .px(12.0)
            .gap(6.0)
            .radius(16.0)
            .align_center()
            .bg(surface().lerp(surface_hover(), back_lit))
            .stroke(1.0, border_subtle())
            .child(icon("arrowLeft", 13.0, text_color()))
            .child(text("Back", bold(13.0, text_color())));

        let play = play_pause_pill(ui, id("collection-play"), sounding_here, "Play", PILL_H);
        let shuffle = shuffle_pill(ui, id("collection-shuffle"), shuffle_here, PILL_H);

        let save_btn = save_state.map(|saved| {
            let save_id = id("collection-save");
            let save_lit = hover(ui, save_id);
            let save_t = ui.active_t(save_id, saved);
            let save_press = bounce(ui, save_id, 1.0, 0.94);
            row()
                .id(save_id)
                .h(PILL_H)
                .px(14.0)
                .gap(6.0)
                .radius(PILL_H * 0.5)
                .align_center()
                .bg(surface().lerp(surface_hover(), save_lit).lerp(pill_active(), save_t))
                .stroke(1.0, border_subtle())
                .scale(save_press)
                .child(icon(if saved { "heartFilled" } else { "heart" }, 13.0, text_color().lerp(accent(), save_t)))
                .child(text(if saved { "Saved" } else { "Save" }, bold(13.0, text_color())))
        });

        let dl_id = id("collection-download");
        let dl_lit = hover(ui, dl_id);
        let dl_press = bounce(ui, dl_id, 1.0, 0.94);
        let (dl_icon, dl_label) = if active_count > 0 {
            ("close", crate::i18n::tr(format!("Downloading ({done_count}/{downloadable_count})").into()).into_owned())
        } else if all_downloaded {
            ("check", crate::i18n::tr_str("Downloaded").to_string())
        } else {
            ("download", crate::i18n::tr_str("Download").to_string())
        };
        let dl_t = ui.active_t(dl_id, all_downloaded);
        let dl_icon_t = ui.active_t(sub(dl_id, 31), all_downloaded || active_count > 0);
        let dl_btn = row()
            .id(dl_id)
            .h(PILL_H)
            .px(14.0)
            .gap(6.0)
            .radius(PILL_H * 0.5)
            .align_center()
            .bg(surface().lerp(surface_hover(), dl_lit).lerp(pill_active(), dl_t))
            .stroke(1.0, border_subtle())
            .scale(dl_press)
            .child(icon(dl_icon, 13.0, text_color().lerp(accent(), dl_icon_t)))
            .child(text(dl_label, bold(13.0, text_color())));

        let cover_img = self.cover().and_then(|u| covers.get(u, cover_size, cover_size));
        let cover_box = if is_liked {
            div()
                .size(cover_size, cover_size)
                .no_shrink()
                .radius(16.0)
                .shadow(16.0, 42.0, Color::BLACK.with_alpha(0.50))
                .child(liked_heart_cover(cover_size, 16.0))
        } else {
            match cover_img {
                Some(tex) => image(tex)
                    .size(cover_size, cover_size)
                    .no_shrink()
                    .radius(16.0)
                    .stroke(1.0, border_glass())
                    .shadow(16.0, 42.0, Color::BLACK.with_alpha(0.50)),
                None => row()
                    .size(cover_size, cover_size)
                    .no_shrink()
                    .radius(16.0)
                    .center()
                    .bg(surface())
                    .stroke(1.0, border_glass())
                    .shadow(16.0, 42.0, Color::BLACK.with_alpha(0.42))
                    .child(icon("music", 32.0, text_secondary())),
            }
        };

        let mini_cover = if is_liked {
            liked_heart_cover(32.0, 7.0)
        } else {
            match self.cover().and_then(|u| covers.get(u, 32.0, 32.0)) {
                Some(tex) => image(tex).size(32.0, 32.0).no_shrink().radius(7.0).stroke(1.0, border_subtle()),
                None => row()
                    .size(32.0, 32.0)
                    .no_shrink()
                    .radius(7.0)
                    .center()
                    .bg(surface())
                    .stroke(1.0, border_subtle())
                    .child(icon("music", 14.0, text_secondary())),
            }
        };

        let is_smart = matches!(&self.opened.id, CollectionId::Playlist(pid) if pid.starts_with(natki_core::library::SMART_PLAYLIST_PREFIX));
        let save_smart_btn = (is_smart && !songs.is_empty()).then(|| {
            let sid = id("collection-save-smart");
            let slit = hover(ui, sid);
            let spress = bounce(ui, sid, 1.0, 0.94);
            if ui.clicked(sid) {
                action = Action::SaveAsPlaylist(songs.to_vec());
            }
            row()
                .id(sid)
                .h(PILL_H)
                .px(14.0)
                .gap(6.0)
                .radius(PILL_H * 0.5)
                .align_center()
                .bg(surface().lerp(surface_hover(), slit))
                .stroke(1.0, border_subtle())
                .scale(spress)
                .child(icon("playlistAdd", 13.0, text_color()))
                .child(text("Save as playlist", bold(13.0, text_color())))
        });

        let meta_eyebrow = if is_smart {
            "Smart playlist"
        } else if is_liked {
            "Liked songs"
        } else {
            eyebrow
        };
        let meta_col = col()
            .grow(1.0)
            .min_w(0.0)
            .gap(6.0)
            .child(text_raw(crate::i18n::tr_str(meta_eyebrow).to_uppercase(), mono(10.0, accent().with_alpha(0.88)).lines(1)))
            .child(text_raw(title, display(32.0, text_color()).line_height(1.06).lines(2)))
            .child_if(!subtitle.is_empty(), || text_raw(subtitle, mono(11.0, text_secondary()).lines(1)))
            .child(
                row()
                    .gap(8.0)
                    .align_center()
                    .wrap()
                    .margin(6.0, 0.0, 0.0, 0.0)
                    .child(play)
                    .child(shuffle)
                    .child_opt(save_btn)
                    .child_opt(save_smart_btn)
                    .child_if(downloadable_count > 0, || dl_btn),
            );

        let hero_block_h = 32.0 + 16.0 + cover_size + 16.0;
        let hero_block = col()
            .w_full()
            .h(hero_block_h)
            .no_shrink()
            .child(back_btn.margin(0.0, 0.0, 16.0, 0.0))
            .child(row().w_full().h(cover_size).gap(20.0).align_center().child(cover_box).child(meta_col));

        let scroll_y = ui.scroll_offset(id("collection-rows"));
        // match list's exact filter_bar top (frame.top + hero_block_h + 2.0 gap) so handoff lands at y = COMPACT_BAR_H + TABLE_PAD_TOP with 0px jump
        let sticky_threshold = (frame.top + hero_block_h + 2.0 - (COMPACT_BAR_H + TABLE_PAD_TOP)).max(40.0);
        let loaded_ok = matches!(self.loaded, Some(Ok(_)));
        let sticky_on = loaded_ok && scroll_y >= sticky_threshold;
        let reveal_t = if loaded_ok { sticky_progress(scroll_y, sticky_threshold - STICKY_REVEAL_SPAN, STICKY_REVEAL_SPAN, animations) } else { 0.0 };
        let table_bg_t = if sticky_on { sticky_progress(scroll_y, sticky_threshold, 28.0, animations) } else { 0.0 };
        let can_reorder = self.editable && !is_filtered_or_sorted;

        let (list_filter_bar, sticky_filter_bar) = if sticky_on {
            (has_filter_bar.then(|| div().w_full().h(FILTER_BAR_H).no_shrink()), filter_bar)
        } else {
            (filter_bar, None)
        };
        let list_header = if sticky_on {
            div().w_full().h(30.0).no_shrink()
        } else {
            header(show_album, album_w, can_reorder)
        };

        let sticky_overlay = (reveal_t > 0.005).then(|| {
            let interactive = reveal_t >= 0.35;
            let sback_id = id("collection-sticky-back");
            let sback_lit = if interactive { hover(ui, sback_id) } else { 0.0 };
            let sback_press = if interactive { bounce(ui, sback_id, 1.0, 0.94) } else { 1.0 };
            let mut sback = row()
                .size(30.0, 30.0)
                .no_shrink()
                .radius(15.0)
                .center()
                .bg(surface().lerp(surface_hover(), sback_lit))
                .stroke(1.0, border_subtle())
                .scale(sback_press)
                .child(icon("arrowLeft", 13.0, text_color()));
            if interactive {
                sback = sback.id(sback_id);
            }

            let sdl_btn = (downloadable_count > 0 && usable >= 640.0).then(|| {
                let sdl_id = id("collection-sticky-download");
                let sdl_lit = if interactive { hover(ui, sdl_id) } else { 0.0 };
                let sdl_press = if interactive { bounce(ui, sdl_id, 1.0, 0.94) } else { 1.0 };
                let sdl_t = if interactive { ui.active_t(sdl_id, all_downloaded) } else if all_downloaded { 1.0 } else { 0.0 };
                let sdl_icon_t = if interactive { ui.active_t(sub(sdl_id, 31), all_downloaded || active_count > 0) } else if all_downloaded || active_count > 0 { 1.0 } else { 0.0 };
                let mut btn = row()
                    .size(30.0, 30.0)
                    .no_shrink()
                    .radius(15.0)
                    .center()
                    .bg(surface().lerp(surface_hover(), sdl_lit).lerp(pill_active(), sdl_t))
                    .stroke(1.0, border_subtle())
                    .scale(sdl_press)
                    .child(icon(dl_icon, 13.0, text_color().lerp(accent(), sdl_icon_t)));
                if interactive {
                    btn = btn.id(sdl_id);
                }
                btn
            });

            let splay = play_pause_pill_interactive(ui, interactive.then(|| id("collection-sticky-play")), sounding_here, "Play", 30.0);
            let sshuffle = shuffle_pill_interactive(ui, interactive.then(|| id("collection-sticky-shuffle")), shuffle_here, 30.0);

            let compact_row = row()
                .w_full()
                .h(COMPACT_BAR_H)
                .no_shrink()
                .gap(10.0)
                .align_center()
                .pad(7.0, frame.sticky_right, 7.0, frame.content_x)
                .opacity(reveal_t)
                .offset(0.0, (1.0 - reveal_t) * 8.0)
                .child(sback)
                .child(mini_cover)
                .child(text_raw(title, bold(15.0, text_color()).lines(1)).grow(1.0).min_w(0.0))
                .child(splay)
                .child(sshuffle)
                .child_opt(sdl_btn);

            let table_section = sticky_on.then(|| {
                col()
                    .w_full()
                    .no_shrink()
                    .gap(2.0)
                    .pad(TABLE_PAD_TOP, frame.gutter, TABLE_PAD_BOTTOM, frame.content_x)
                    .child_opt(sticky_filter_bar)
                    .child(header(show_album, album_w, can_reorder))
            });

            // ONE unified glass surface across compact header + docked table header eliminates the horizontal blur seam
            let table_sec_h = TABLE_PAD_TOP + (if has_filter_bar { FILTER_BAR_H + 2.0 } else { 0.0 }) + 30.0 + TABLE_PAD_BOTTOM;
            let expanding_h = sticky_expanding_height(COMPACT_BAR_H, &[(sticky_on, table_sec_h, table_bg_t)]);
            let (sticky_bg, sticky_line) = sticky_glass_layers(glass, reveal_t, expanding_h);

            col()
                .absolute(Some(0.0), Some(0.0), None, Some(0.0))
                .w_full()
                .child(sticky_bg)
                .child(compact_row)
                .child_opt(table_section)
                .child(sticky_line)
        });

        let filter_bar_extra = if has_filter_bar { FILTER_BAR_H + 2.0 } else { 0.0 };
        let head_h = frame.top + hero_block_h + 2.0 + filter_bar_extra + 30.0 + 2.0;
        let view = self.rows(
            ui,
            covers,
            frame,
            area,
            hero_block,
            list_filter_bar,
            list_header,
            sticky_overlay,
            head_h,
            show_album,
            album_w,
            playback.playing_id,
            drag,
            visible_indices,
            is_filtered_or_sorted,
            offline_ids,
            offline_broken,
            offline_active,
            animations,
            glass,
            &mut action,
        );
        (view, action)
    }

    #[allow(clippy::too_many_arguments)]
    fn rows<'a>(
        &'a self,
        ui: &mut Ui,
        covers: &mut Covers<'_>,
        frame: &Frame,
        area: Rect,
        hero_block: El<'a>,
        filter_bar: Option<El<'a>>,
        table_header: El<'a>,
        sticky_overlay: Option<El<'a>>,
        head_h: f32,
        show_album: bool,
        album_w: f32,
        playing: Option<&str>,
        drag: &Reorder,
        visible_indices: Vec<usize>,
        is_filtered_or_sorted: bool,
        offline_ids: &HashSet<String>,
        offline_broken: &HashSet<String>,
        offline_active: &HashMap<String, f32>,
        animations: bool,
        glass: bool,
        action: &mut Action,
    ) -> El<'a> {
        let list_id = id("collection-rows");
        let can_reorder = self.editable && !is_filtered_or_sorted;
        let list = col()
            .scroll_y(list_id)
            .w_full()
            .h_full()
            .gap(2.0)
            .pad(frame.top, frame.gutter, frame.bottom, frame.content_x)
            .child(hero_block)
            .child_opt(filter_bar)
            .child(table_header);
        match &self.loaded {
            None => {
                let block = |w: f32| div().h(12.0).w(w).radius(6.0).bg(surface());
                let skeleton = move |_| {
                    row()
                        .h(THUMB + ROW_PAD * 2.0)
                        .px(6.0)
                        .gap(NAME_GAP)
                        .align_center()
                        .child(div().w(INDEX_W).no_shrink())
                        .child(div().size(THUMB, THUMB).radius(8.0).bg(surface()))
                        .child(block(180.0))
                };
                div().w_full().h_full().child(list.children((0..10).map(skeleton)))
            }
            Some(Err(message)) => div().w_full().h_full().child(
                list.child(text_raw(crate::i18n::tr(message.as_str().into()), font(14.0, text_secondary())).margin(12.0, 0.0, 0.0, 0.0))
                    .child(row().id(id("collection-retry")).self_start().h(34.0).px(16.0).radius(17.0).margin(10.0, 0.0, 0.0, 0.0).bg(accent()).child(text("Try again", bold(13.0, accent_ink())))),
            ),
            Some(Ok(collection)) => {
                let count = visible_indices.len();
                if count == 0 && is_filtered_or_sorted {
                    let empty_reset = id("collection-empty-reset");
                    let er_lit = hover(ui, empty_reset);
                    return div().w_full().h_full().child(
                        list.child(
                            row()
                                .gap(10.0)
                                .align_center()
                                .margin(16.0, 0.0, 0.0, 8.0)
                                .child(text("No songs match your filters.", font(13.5, text_secondary())))
                                .child(
                                    row()
                                        .id(empty_reset)
                                        .h(28.0)
                                        .px(12.0)
                                        .radius(14.0)
                                        .center()
                                        .no_shrink()
                                        .bg(surface().lerp(surface_hover(), er_lit))
                                        .stroke(1.0, border_subtle())
                                        .child(text("Show all", bold(12.0, text_color()))),
                                ),
                        ),
                    );
                }
                let stride = STRIDE;
                let row_h = THUMB + ROW_PAD * 2.0;
                let scroll_y = ui.scroll_offset(list_id);
                let start = (((scroll_y - head_h) / stride).floor() as isize - 3).clamp(0, count as isize) as usize;
                let end = (((scroll_y - head_h + area.h) / stride).ceil() as isize + 3).clamp(start as isize, count as isize) as usize;

                let lift_t = ui.flag(id("collection-drag-lift"), can_reorder && drag.dragging.is_some(), if animations { 0.22 } else { 0.0 });
                let pocket_y = if can_reorder {
                    if let Some((from, to, _)) = drag.dragging {
                        let anchor_y = drag.grab_row_y.map(|y| y - area.y).unwrap_or_else(|| head_h + from as f32 * stride - scroll_y);
                        let target_y = anchor_y + (to as f32 - from as f32) * stride - drag.scroll_delta;
                        let dt = ui.dt();
                        let mut pocket = *ui.memory::<PocketAnim>(id("collection-pocket-y"));
                        if !pocket.was_dragging || !animations {
                            pocket.spring = Spring::at(target_y);
                        } else {
                            pocket.spring.step(target_y, POCKET_STIFFNESS, POCKET_DAMPING_RATIO, dt);
                            if !pocket.spring.settled(target_y) {
                                ui.keep_moving();
                            }
                        }
                        pocket.was_dragging = true;
                        let x = pocket.spring.x;
                        *ui.memory::<PocketAnim>(id("collection-pocket-y")) = pocket;
                        Some(x)
                    } else {
                        let pocket = ui.memory::<PocketAnim>(id("collection-pocket-y"));
                        pocket.was_dragging = false;
                        None
                    }
                } else {
                    None
                };

                let hovered_row = (!can_reorder || drag.dragging.is_none()).then(|| {
                    visible_indices[start..end].iter().find_map(|&i| {
                        let me = id_at("collection-row", i);
                        let over_grip = can_reorder && ui.hovered(id_at("collection-grip", i));
                        (ui.hovered(me) || ui.hovered(id_at("collection-more", i)) || over_grip).then_some(me)
                    })
                }).flatten();
                let h_drop = hover_droplet(ui, id("collection-hover-drop"), hovered_row, None, DropletStyle::hover(10.0));
                let mut rows_box = col().w_full().gap(2.0).child(h_drop.layer);
                if start > 0 {
                    rows_box = rows_box.child(div().h((start as f32 * stride - 2.0).max(0.0)).no_shrink());
                }
                for (offset_idx, &i) in visible_indices[start..end].iter().enumerate() {
                    let vis_pos = start + offset_idx;
                    let song = &collection.songs[i];
                    if can_reorder && drag.lifts(i) {
                        let _ = ui.reorder_spring_shift(drag, i, id(&song.id), STRIDE, POCKET_EXPAND * lift_t, animations);
                        rows_box = rows_box.child(div().w_full().h(row_h).no_shrink());
                        continue;
                    }
                    let me = id_at("collection-row", i);
                    let more = id_at("collection-more", i);
                    if !can_reorder {
                        ui.register_song_drag(me, song);
                    }
                    if ui.clicked(me) && !drag.suppresses_click() {
                        if ui.input.cmd || ui.input.shift {
                            let visible = visible_indices.iter().map(|&idx| collection.songs[idx].clone()).collect();
                            *action = Action::MultiSelect {
                                visible,
                                index: vis_pos,
                                cmd: ui.input.cmd,
                                shift: ui.input.shift,
                            };
                        } else if is_filtered_or_sorted {
                            let queue = visible_indices.iter().map(|&idx| collection.songs[idx].clone()).collect();
                            *action = Action::PlayList(queue, vis_pos);
                        } else {
                            *action = Action::Play(i);
                        }
                    }
                    if ui.clicked(more) && !drag.suppresses_click() {
                        *action = Action::Menu(i, false);
                    }
                    if (ui.context_clicked(me) || ui.context_clicked(more)) && !drag.suppresses_click() {
                        *action = Action::Menu(i, true);
                    }
                    let lit = hover(ui, me).max(hover(ui, more));
                    let more_lit = hover(ui, more);
                    let current = Some(song.id.as_str()) == playing;
                    let selected = ui.is_song_selected(&song.id);
                    let thumb = covers.get(&song.thumbnail, THUMB, THUMB);
                    let art = div()
                        .size(THUMB, THUMB)
                        .no_shrink()
                        .radius(8.0)
                        .bg(surface())
                        .clip()
                        .child_opt(thumb.map(|t| image(t).size(THUMB, THUMB)))
                        .child_if(current, || div().absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).center().bg(Color::BLACK.with_alpha(0.55)).child(icon("volume", 15.0, text_color())));
                    let album_name = song.album.as_ref().map(|a| a.name.as_str()).filter(|n| !n.is_empty()).unwrap_or("");
                    let more_button = row()
                        .id(more)
                        .w(MORE_W)
                        .h(28.0)
                        .no_shrink()
                        .radius(8.0)
                        .center()
                        .opacity(if lit > 0.01 { lit } else { 0.35 })
                        .bg(surface_hover().with_alpha(more_lit))
                        .child(icon("more", 14.0, text_secondary().lerp(text_color(), lit.max(more_lit))));
                    let hold_p = if can_reorder { drag.holding.and_then(|(idx, p)| (idx == i).then_some(p)) } else { None };
                    let row_bg = if let Some(p) = hold_p {
                        surface_hover().with_alpha((0.55 + 0.35 * p).min(1.0))
                    } else if selected || current {
                        pill_active()
                    } else if h_drop.active_drawn {
                        Color::TRANSPARENT
                    } else {
                        surface_hover().with_alpha(lit)
                    };
                    let row_stroke = if hold_p.is_none() && !selected && !current && !h_drop.active_drawn {
                        border_glass().with_alpha(border_glass().a * lit)
                    } else {
                        Color::TRANSPARENT
                    };
                    let idx_cell = if selected {
                        row().w(INDEX_W).no_shrink().justify_center().child(icon("check", 13.0, accent()))
                    } else {
                        row().w(INDEX_W).no_shrink().justify_center().child(text_raw(format!("{:02}", vis_pos + 1), mono(11.0, text_tertiary().lerp(accent(), if current { 1.0 } else { lit })).lines(1)))
                    };
                    let mut line = row()
                        .id(me)
                        .w_full()
                        .h(row_h)
                        .no_shrink()
                        .px(6.0)
                        .gap(NAME_GAP)
                        .radius(10.0)
                        .align_center()
                        .bg(row_bg)
                        .stroke(1.0, row_stroke)
                        .child(idx_cell)
                        .child(art)
                        .child(
                            col()
                                .grow(1.0)
                                .min_w(0.0)
                                .gap(2.0)
                                .child(
                                    row()
                                        .gap(6.0)
                                        .align_center()
                                        .min_w(0.0)
                                        .child_if(current, || div().size(5.0, 5.0).radius(2.5).no_shrink().bg(accent()))
                                        .child(text_raw(song.title.as_str(), if current { bold(13.5, accent()) } else { font(13.5, text_color()) }.lines(1)).min_w(0.0)),
                                )
                                .child(text(song.artist_names(), font(12.0, text_secondary()).lines(1))),
                        )
                        .child_if(show_album, || text(album_name.to_string(), font(12.0, text_secondary()).lines(1)).w(album_w).no_shrink())
                        .child(
                            row()
                                .w(OFFLINE_W)
                                .no_shrink()
                                .justify_center()
                                .child_opt(if offline_active.contains_key(&song.id) {
                                    Some(icon("download", 12.0, accent()))
                                } else if offline_broken.contains(&song.id) {
                                    Some(icon("info", 12.0, Color::hex(0xff8a80)))
                                } else if offline_ids.contains(&song.id) {
                                    Some(icon("check", 12.0, accent()))
                                } else {
                                    None
                                }),
                        )
                        .child(row().w(TIME_W).no_shrink().justify_end().child(text_raw(song.duration.map(clock).unwrap_or_default(), mono(11.0, text_tertiary()).lines(1))))
                        .child(more_button);
                    if let Some(p) = hold_p {
                        line = line.stroke(1.0, border_glass().with_alpha(0.5 * p)).scale(1.0 - 0.012 * p);
                    }
                    if can_reorder {
                        let grip = id_at("collection-grip", i);
                        let grip_lit = hover(ui, grip);
                        line = line.child(row().id(grip).w(GRIP_W).h(28.0).no_shrink().radius(8.0).center().bg(surface_hover().with_alpha(grip_lit)).child(icon("list", 14.0, text_tertiary().lerp(text_color(), lit.max(grip_lit)))));
                        let shift = ui.reorder_spring_shift(drag, i, id(&song.id), STRIDE, POCKET_EXPAND * lift_t, animations);
                        if let Some((from, to, _)) = drag.dragging {
                            let vis = if from < to && i > from && i <= to {
                                i - 1
                            } else if from > to && i >= to && i < from {
                                i + 1
                            } else {
                                i
                            };
                            if vis.abs_diff(to) == 1 {
                                line = line.scale(1.0 - 0.008 * lift_t).opacity(1.0 - 0.14 * lift_t);
                            }
                        }
                        line = line.offset(0.0, shift);
                    }
                    rows_box = rows_box.child(line);
                }
                if end < count {
                    rows_box = rows_box.child(div().h(((count - end) as f32 * stride - 2.0).max(0.0)).no_shrink());
                }
                let list = list.child(rows_box);

                if can_reorder {
                    if let (Some((from, _, _)), Some(ptr)) = (drag.dragging, drag.pointer) {
                        if drag.drag_dx.abs() > 70.0 && !ui.pointer_in(id("collection")) {
                            if let Some(song) = collection.songs.get(from).cloned() {
                                *action = Action::HandoffDrag(song, ptr);
                            }
                        }
                    }
                }
                let drag_overlay = if can_reorder {
                    if let (Some((from, to, _)), Some(py_slot)) = (drag.dragging, pocket_y) {
                        collection.songs.get(from).map(|song| {
                            let row_x = frame.content_x;
                            let row_w = (area.w - frame.content_x - frame.gutter).max(120.0);
                            let pocket_h = row_h + POCKET_EXPAND * lift_t;
                            let pocket_top = py_slot - POCKET_EXPAND * 0.5 * lift_t;
                            let rail_top = if to <= from { 0.0 } else { (pocket_h - 2.5).max(0.0) };
                            let rail = row()
                                .absolute(Some(rail_top), Some(0.0), None, Some(0.0))
                                .h(2.5)
                                .align_center()
                                .child(div().size(7.0, 7.0).no_shrink().radius(3.5).bg(accent().with_alpha(0.95 * lift_t)))
                                .child(div().grow(1.0).h(2.5).radius(1.25).bg(accent().with_alpha(0.95 * lift_t)));
                            let pocket_box = div()
                                .absolute(Some(pocket_top), None, None, Some(row_x))
                                .w(row_w)
                                .h(pocket_h)
                                .radius(12.0)
                                .bg(Color::WHITE.with_alpha(0.04 * lift_t))
                                .stroke(1.0, border_glass().with_alpha(0.5 * lift_t))
                                .child(rail);

                            let anchor_y = drag.grab_row_y.map(|y| y - area.y).unwrap_or_else(|| head_h + from as f32 * stride - scroll_y);
                            let card_y = (anchor_y + drag.pointer_dy).clamp(0.0, (area.h - row_h).max(0.0));
                            let sway_x = (drag.drag_dx * 0.10).clamp(-10.0, 10.0);
                            let thumb = covers.get(&song.thumbnail, THUMB, THUMB);
                            let art = div()
                                .size(THUMB, THUMB)
                                .no_shrink()
                                .radius(8.0)
                                .bg(surface())
                                .clip()
                                .child_opt(thumb.map(|t| image(t).size(THUMB, THUMB)));
                            let album_name = song.album.as_ref().map(|a| a.name.as_str()).filter(|n| !n.is_empty()).unwrap_or("");
                            let mut card = row()
                                .absolute(Some(card_y), None, None, Some(row_x + sway_x))
                                .w(row_w)
                                .h(row_h)
                                .px(6.0)
                                .gap(NAME_GAP)
                                .radius(12.0)
                                .align_center()
                                .bg(if glass { glass_tint() } else { LIFTED })
                                .stroke(1.0, border_glass())
                                .scale(1.0 + 0.015 * lift_t)
                                .shadow(14.0 * lift_t, 32.0 * lift_t, Color::BLACK.with_alpha(0.55 * lift_t))
                                .child(row().w(INDEX_W).no_shrink().justify_center().child(text((to + 1).to_string(), bold(11.5, accent()))))
                                .child(art)
                                .child(
                                    col()
                                        .grow(1.0)
                                        .min_w(0.0)
                                        .gap(2.0)
                                        .child(text_raw(song.title.as_str(), bold(13.5, text_color()).lines(1)))
                                        .child(text(song.artist_names(), font(12.0, text_secondary()).lines(1))),
                                )
                                .child_if(show_album, || text(album_name.to_string(), font(12.0, text_secondary()).lines(1)).w(album_w).no_shrink())
                                .child(
                                    row()
                                        .w(OFFLINE_W)
                                        .no_shrink()
                                        .justify_center()
                                        .child_opt(offline_ids.contains(&song.id).then(|| icon("check", 12.0, accent()))),
                                )
                                .child(row().w(TIME_W).no_shrink().justify_end().child(text_raw(song.duration.map(clock).unwrap_or_default(), mono(11.0, text_tertiary()).lines(1))))
                                .child(div().w(MORE_W).no_shrink())
                                .child(row().w(GRIP_W).h(28.0).no_shrink().center().child(icon("list", 14.0, text_color())));
                            if glass {
                                card = card.refractive_glass(DOCK_GLASS_BLUR, DOCK_GLASS_SATURATION, 0.75);
                            }

                            let chip = drag.pointer.map(|(px, py)| {
                                let artist = song.artist_names();
                                let label = if artist.is_empty() { song.title.clone() } else { format!("{} • {}", song.title, artist) };
                                let chip_x = (px - area.x + 16.0).clamp(row_x, (area.w - 260.0).max(row_x));
                                let chip_y = (py - area.y - 38.0).clamp(8.0, (area.h - 36.0).max(8.0));
                                let mut pill = row()
                                    .absolute(Some(chip_y), None, None, Some(chip_x))
                                    .max_w(260.0)
                                    .h(28.0)
                                    .px(12.0)
                                    .gap(6.0)
                                    .radius(14.0)
                                    .align_center()
                                    .bg(if glass { glass_tint() } else { LIFTED })
                                    .stroke(1.0, border_glass())
                                    .shadow(8.0, 20.0, Color::BLACK.with_alpha(0.5 * lift_t))
                                    .scale(0.92 + 0.08 * lift_t)
                                    .opacity(lift_t)
                                    .child(icon("music", 11.5, accent()))
                                    .child(text_raw(label, bold(12.0, text_color()).lines(1)));
                                if glass {
                                    pill = pill.refractive_glass(DOCK_GLASS_BLUR, DOCK_GLASS_SATURATION, 0.75);
                                }
                                pill
                            });

                            div()
                                .absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                                .child(pocket_box)
                                .child(card)
                                .child_opt(chip)
                        })
                    } else {
                        None
                    }
                } else {
                    None
                };

                let sort_labels: Vec<&'static str> = SongSort::ALL.iter().map(|o| o.label()).collect();
                let active_sort_idx = SongSort::ALL.iter().position(|&o| o == self.sort).unwrap_or(0);
                let sort_menu = filter_bar::sort_popover(
                    ui,
                    SortMenuSpec {
                        menu_id: id("collection-sort-menu"),
                        trigger_id: id("collection-sort"),
                        open_flag_id: id("collection-sort-menu-open"),
                        drop_id: id("collection-sort-drop"),
                        dir_drop_id: id("collection-sort-dir-drop"),
                        opt_prefix: "collection-sort-opt",
                        asc_id: id("collection-sort-asc"),
                        desc_id: id("collection-sort-desc"),
                        options: &sort_labels,
                        active_idx: active_sort_idx,
                        desc: self.sort_desc,
                        open: self.sort_menu_open,
                        width: SORT_MENU_W,
                        area,
                        fallback_pos: (frame.top + 80.0, (area.w - frame.gutter - SORT_MENU_W).max(8.0)),
                        animations,
                        glass,
                    },
                );

                div().w_full().h_full().clip().child(list).child_opt(sticky_overlay).child_opt(drag_overlay).child_opt(sort_menu)
            }
        }
    }
}

// column titles aligned with the full-width track table rows
fn header<'a>(show_album: bool, album_w: f32, editable: bool) -> El<'a> {
    let label = |words: &'static str| text_raw(crate::i18n::tr_str(words).to_uppercase(), mono(10.0, text_tertiary()).lines(1));
    row()
        .h(30.0)
        .no_shrink()
        .px(6.0)
        .gap(NAME_GAP)
        .align_center()
        .child(row().w(INDEX_W).no_shrink().justify_center().child(label("#")))
        .child(div().w(THUMB).no_shrink())
        .child(row().grow(1.0).min_w(0.0).child(label("Title")))
        .child_if(show_album, || row().w(album_w).no_shrink().child(label("Album")))
        .child(div().w(OFFLINE_W).no_shrink())
        .child(row().w(TIME_W).no_shrink().justify_end().child(label("Time")))
        .child(div().w(MORE_W).no_shrink())
        .child_if(editable, || div().w(GRIP_W).no_shrink())
}

fn clock(seconds: i64) -> String {
    let s = seconds.max(0);
    format!("{}:{:02}", s / 60, s % 60)
}

fn visible_song_indices(
    songs: &[SongItem],
    query_folded: &str,
    song_filter: SongFilter,
    sort: SongSort,
    sort_desc: bool,
    liked_ids: &HashSet<String>,
    offline_ids: &HashSet<String>,
) -> Vec<usize> {
    let mut indices: Vec<usize> = songs
        .iter()
        .enumerate()
        .filter(|(_, s)| {
            filter_bar::song_matches_query(s, query_folded)
                && match song_filter {
                    SongFilter::All => true,
                    SongFilter::Liked => liked_ids.contains(&s.id),
                    SongFilter::Downloaded => offline_ids.contains(&s.id),
                    SongFilter::NotDownloaded => {
                        (s.source.is_none() || (s.is_remote_server() && !natki_core::sources::is_live_remote_song(s)))
                            && !offline_ids.contains(&s.id)
                    }
                    SongFilter::Local => s.source.is_some(),
                }
        })
        .map(|(i, _)| i)
        .collect();
    filter_bar::sort_song_indices(songs, &mut indices, sort, sort_desc);
    indices
}

fn resolve_play_action(songs: &[SongItem], visible_indices: &[usize], is_filtered_or_sorted: bool, visible_mine: bool) -> Action {
    if visible_mine {
        Action::TogglePlay
    } else if visible_indices.is_empty() {
        Action::None
    } else if is_filtered_or_sorted {
        Action::PlayList(visible_indices.iter().map(|&idx| songs[idx].clone()).collect(), 0)
    } else {
        Action::Play(0)
    }
}

fn resolve_shuffle_action(songs: &[SongItem], visible_indices: &[usize], is_filtered_or_sorted: bool, visible_mine: bool) -> Action {
    if visible_mine {
        Action::ToggleShuffle
    } else if visible_indices.is_empty() {
        Action::None
    } else if is_filtered_or_sorted {
        Action::ShuffleList(visible_indices.iter().map(|&idx| songs[idx].clone()).collect())
    } else {
        Action::Shuffle
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use natki_core::youtube::models::{AlbumRef, ArtistRef};

    fn make_song(id: &str, title: &str, artist: &str, duration: Option<i64>, local: bool) -> SongItem {
        SongItem {
            id: id.into(),
            title: title.into(),
            artists: vec![ArtistRef { name: artist.into(), id: None }],
            album: Some(AlbumRef { id: String::new(), name: "Tuyển Tập".into() }),
            duration,
            thumbnail: String::new(),
            explicit: false,
            music_video_type: None,
            source: local.then(|| "local".to_string()),
        }
    }

    #[test]
    fn collection_filter_matches_diacritics_and_artists() {
        let song = make_song("s1", "Em Của Ngày Hôm Qua", "Sơn Tùng M-TP", Some(230), false);
        assert!(filter_bar::song_matches_query(&song, ""));
        assert!(filter_bar::song_matches_query(&song, &fold_phrase("ngay hom qua")));
        assert!(filter_bar::song_matches_query(&song, &fold_phrase("son tung")));
        assert!(filter_bar::song_matches_query(&song, &fold_phrase("tuyen tap")));
        assert!(!filter_bar::song_matches_query(&song, &fold_phrase("completely different")));
    }

    #[test]
    fn visible_song_indices_filters_by_liked_downloaded_local_and_query() {
        let songs = vec![
            make_song("a", "Zebra", "Beta", Some(200), false),
            make_song("b", "Alpha", "Alpha", Some(120), true),
            make_song("c", "Middle", "Gamma", Some(300), false),
        ];
        let liked: HashSet<String> = ["a".into(), "c".into()].into();
        let offline: HashSet<String> = ["c".into()].into();

        assert_eq!(visible_song_indices(&songs, "", SongFilter::All, SongSort::Custom, false, &liked, &offline), vec![0, 1, 2]);
        assert_eq!(visible_song_indices(&songs, "", SongFilter::Liked, SongSort::Custom, false, &liked, &offline), vec![0, 2]);
        assert_eq!(visible_song_indices(&songs, "", SongFilter::Downloaded, SongSort::Custom, false, &liked, &offline), vec![2]);
        assert_eq!(visible_song_indices(&songs, "", SongFilter::NotDownloaded, SongSort::Custom, false, &liked, &offline), vec![0]);
        assert_eq!(visible_song_indices(&songs, "", SongFilter::Local, SongSort::Custom, false, &liked, &offline), vec![1]);
        assert_eq!(visible_song_indices(&songs, &fold_phrase("mid"), SongFilter::Liked, SongSort::Custom, false, &liked, &offline), vec![2]);
    }

    #[test]
    fn visible_song_indices_sorts_by_title_artist_album_and_duration() {
        let mut songs = vec![
            make_song("a", "Zebra", "Gamma", Some(200), false),
            make_song("b", "Alpha", "Beta", None, false),
            make_song("c", "Middle", "Alpha", Some(120), false),
        ];
        songs[0].album = Some(AlbumRef { id: String::new(), name: "Zed".into() });
        songs[1].album = None;
        songs[2].album = Some(AlbumRef { id: String::new(), name: "Ace".into() });
        let empty = HashSet::new();

        assert_eq!(visible_song_indices(&songs, "", SongFilter::All, SongSort::Title, false, &empty, &empty), vec![1, 2, 0]);
        assert_eq!(visible_song_indices(&songs, "", SongFilter::All, SongSort::Title, true, &empty, &empty), vec![0, 2, 1]);
        assert_eq!(visible_song_indices(&songs, "", SongFilter::All, SongSort::Artist, false, &empty, &empty), vec![2, 1, 0]);
        assert_eq!(visible_song_indices(&songs, "", SongFilter::All, SongSort::Album, false, &empty, &empty), vec![2, 0, 1]);
        assert_eq!(visible_song_indices(&songs, "", SongFilter::All, SongSort::Duration, false, &empty, &empty), vec![2, 0, 1]);
        assert_eq!(visible_song_indices(&songs, "", SongFilter::All, SongSort::Duration, true, &empty, &empty), vec![0, 2, 1]);
    }

    #[test]
    fn liked_songs_uses_heart_cover_without_song_thumbnail() {
        let mut page = CollectionPage::new(Opened {
            id: CollectionId::Playlist(crate::backend::LOCAL_LIKED_ID.to_string()),
            title: "Liked songs".into(),
            cover: Some("https://example.com/song1.jpg".into()),
        });
        assert!(page.is_liked_songs());
        assert_eq!(page.cover(), None);

        page.loaded = Some(Ok(Collection {
            title: "Liked songs".into(),
            subtitle: "1 song".into(),
            cover: Some("https://example.com/song1.jpg".into()),
            songs: vec![make_song("a", "nuts", "trip", Some(80), false)],
        }));
        assert_eq!(page.cover(), None);

        let regular = CollectionPage::new(Opened {
            id: CollectionId::Playlist("PL123".into()),
            title: "My Playlist".into(),
            cover: Some("https://example.com/playlist.jpg".into()),
        });
        assert!(!regular.is_liked_songs());
        assert_eq!(regular.cover(), Some("https://example.com/playlist.jpg"));
    }

    #[test]
    fn collection_play_and_shuffle_toggle_when_playing_inside_visible_list() {
        let songs = vec![
            make_song("a", "One", "Art", Some(120), false),
            make_song("b", "Two", "Art", Some(150), false),
            make_song("c", "Three", "Art", Some(180), false),
        ];

        assert_eq!(resolve_play_action(&songs, &[0, 1, 2], false, true), Action::TogglePlay);
        assert_eq!(resolve_shuffle_action(&songs, &[0, 1, 2], false, true), Action::ToggleShuffle);
        assert_eq!(resolve_play_action(&songs, &[0, 1, 2], false, false), Action::Play(0));
        assert_eq!(resolve_shuffle_action(&songs, &[0, 1, 2], false, false), Action::Shuffle);

        match resolve_play_action(&songs, &[2, 0], true, false) {
            Action::PlayList(list, 0) => assert_eq!(list.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), vec!["c", "a"]),
            other => panic!("expected PlayList, got {other:?}"),
        }
        match resolve_shuffle_action(&songs, &[2, 0], true, false) {
            Action::ShuffleList(list) => assert_eq!(list.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), vec!["c", "a"]),
            other => panic!("expected ShuffleList, got {other:?}"),
        }
        assert_eq!(resolve_play_action(&songs, &[], true, false), Action::None);
        assert_eq!(resolve_shuffle_action(&songs, &[], true, false), Action::None);
    }
}
