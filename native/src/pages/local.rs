// the local tab: in-place audio indexed from watched folders, individual files, or a whole-OS scan, played straight from disk with zero copying

use super::shelves::Frame;
use super::{
    play_pause_pill, play_pause_pill_interactive, shuffle_pill, shuffle_pill_interactive,
    sticky_expanding_height, sticky_glass_layers, sticky_progress, tab_sticky_thresholds, Covers, PagePlayback,
    STICKY_COMPACT_H, STICKY_HEADER_H, STICKY_SUB_PAD_BOTTOM, STICKY_SUB_PAD_TOP, STICKY_TAB_PAD_BOTTOM,
    STICKY_TAB_PAD_TOP,
};
use crate::gfx::{Color, Rect};
use crate::theme::{bold, display, font, mono, accent, accent_ink, border_glass, border_subtle, GLASS_BLUR, GLASS_SATURATION, glass_tint, panel, pill_active, surface, surface_hover, text_color, text_secondary, text_tertiary};
use crate::ui::{col, div, hover_droplet, icon, id, id_at, image, row, sub, text, text_raw, DropletStyle, El, HoldReorderOpts, Reorder, Spring, Ui};
use crate::widgets::{bounce, filter_capsule, hover, text_field, TextFieldOpts};
use natki_core::local::LocalTrack;
use natki_core::youtube::models::{SongItem, YTItem};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

const FILTERS: [&str; 4] = ["All songs", "Albums", "Artists", "Folders"];

const TILE_W: f32 = 152.0;
const TILE_PAD: f32 = 6.0;
const ART_SIZE: f32 = TILE_W - TILE_PAD * 2.0;
const ART_RADIUS: f32 = 10.0;
const TILE_GAP: f32 = 12.0;

const MENU_W: f32 = 276.0;

const LOCAL_ROW_H: f32 = 48.0;
const LOCAL_STRIDE: f32 = 50.0;
const LOCAL_GRIP_W: f32 = 28.0;
const LOCAL_POCKET_EXPAND: f32 = 12.0;
const POCKET_STIFFNESS: f32 = 520.0;
const POCKET_DAMPING_RATIO: f32 = 0.86;
const AUTO_SCROLL_EDGE: f32 = 76.0;
const AUTO_SCROLL_SPEED: f32 = 520.0;

#[derive(Clone, Copy, Default)]
struct LocalPocketAnim {
    spring: Spring,
    was_dragging: bool,
}

#[derive(Clone, Debug)]
pub enum LocalAction {
    None,
    Play(Vec<SongItem>, usize),
    Shuffle(Vec<SongItem>),
    TogglePlay,
    ToggleShuffle,
    Menu(YTItem),
    AddFolder,
    ImportFiles,
    ScanOs,
    Rescan,
    RemoveFolder(String),
    RemoveFile(String),
    HandoffDrag(SongItem, (f32, f32)),
    MultiSelect { songs: Vec<SongItem>, index: usize, cmd: bool, shift: bool },
}

#[derive(Default)]
pub struct LocalPage {
    pub tracks: Vec<LocalTrack>,
    pub scanning: bool,
    pub filter: usize,
    pub search: String,
    pub menu_open: bool,
    pub selected_album: Option<String>,
    pub selected_artist: Option<String>,
    content_at: f32,
    content_fresh: bool,
}

pub struct LocalViewArgs<'a> {
    pub frame: &'a Frame,
    pub area: Rect,
    pub drag: &'a Reorder,
    pub folders: &'a [String],
    pub files: &'a [String],
    pub playback: PagePlayback<'a>,
    pub animations: bool,
    pub glass: bool,
}

struct TrackListOpts<'a> {
    indices: &'a [usize],
    playing_id: Option<&'a str>,
    usable: f32,
    key: &'static str,
    more_key: &'static str,
    reorder: Option<&'a Reorder>,
    animations: bool,
}

struct DetailViewArgs<'a> {
    name: &'a str,
    playback: PagePlayback<'a>,
    usable: f32,
    sticky_on: bool,
    sticky_t: f32,
    frame: &'a Frame,
    glass: bool,
}

struct StickyBarOpts<'a> {
    back_label: &'static str,
    title: &'a str,
    sounding: bool,
    shuffle: bool,
    alpha: f32,
    frame: &'a Frame,
    glass: bool,
}

impl LocalPage {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn accept(&mut self, tracks: Vec<LocalTrack>, scanning: bool) {
        let changed = self.tracks.len() != tracks.len() || self.scanning != scanning;
        self.tracks = tracks;
        self.scanning = scanning;
        if changed {
            self.content_fresh = true;
        }
        if let Some(album) = &self.selected_album {
            if !self.tracks.iter().any(|t| album_label(t) == album.as_str()) {
                self.selected_album = None;
            }
        }
        if let Some(artist) = &self.selected_artist {
            if !self.tracks.iter().any(|t| artist_label(t) == artist.as_str()) {
                self.selected_artist = None;
            }
        }
    }

    pub fn step_back(&mut self) -> bool {
        if self.menu_open {
            self.menu_open = false;
            true
        } else if self.selected_album.is_some() {
            self.selected_album = None;
            true
        } else if self.selected_artist.is_some() {
            self.selected_artist = None;
            true
        } else {
            false
        }
    }

    pub fn can_reorder(&self) -> bool {
        self.filter == 0
            && !self.menu_open
            && self.selected_album.is_none()
            && self.selected_artist.is_none()
            && self.search.trim().is_empty()
            && !self.tracks.is_empty()
    }

    // reads hold-or-grip drag for Local -> All songs and moves the track immediately on drop
    pub fn reorder_songs(&mut self, ui: &mut Ui) -> (Reorder, Option<(String, String)>) {
        if !self.can_reorder() {
            return (Reorder::default(), None);
        }
        let count = self.tracks.len();
        let list_id = id("local-page");
        let opts = HoldReorderOpts::default();
        let drag = ui.reorder_hold(list_id, count, LOCAL_STRIDE, opts, |i| id_at("local-song-grip", i), |i| id_at("local-song", i));
        if drag.dragging.is_some() {
            if let (Some(list_rect), Some((_, py))) = (ui.rect(list_id), drag.pointer) {
                let dt = ui.dt();
                let top_inset = if ui.scroll_offset(list_id) > 64.0 { 92.0 } else { 0.0 };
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
        if from >= self.tracks.len() || to >= self.tracks.len() || from == to {
            return (drag, None);
        }
        let moved = (self.tracks[from].id.clone(), self.tracks[to].id.clone());
        let track = self.tracks.remove(from);
        self.tracks.insert(to, track);
        (drag, Some(moved))
    }

    pub fn view<'a>(
        &'a mut self,
        ui: &mut Ui,
        covers: &mut Covers<'_>,
        args: LocalViewArgs<'_>,
    ) -> (El<'a>, LocalAction) {
        let LocalViewArgs { frame, area, drag, folders, files, playback, animations, glass } = args;
        let playing_id = playback.playing_id;
        let mut action = LocalAction::None;

        // handle clicks before borrowing self immutably for the layout tree
        if ui.clicked(id("local-plus")) {
            self.menu_open = !self.menu_open;
        }
        if self.menu_open && ui.clicked(id("local-plus-scrim")) {
            self.menu_open = false;
        }
        if ui.clicked(id("local-act-folder")) || ui.clicked(id("local-empty-folder")) || ui.clicked(id("local-folders-add")) {
            self.menu_open = false;
            action = LocalAction::AddFolder;
        }
        if ui.clicked(id("local-act-files")) || ui.clicked(id("local-empty-files")) || ui.clicked(id("local-folders-files")) {
            self.menu_open = false;
            action = LocalAction::ImportFiles;
        }
        if ui.clicked(id("local-act-scan-os")) || ui.clicked(id("local-empty-scan")) || ui.clicked(id("local-folders-scan")) {
            self.menu_open = false;
            action = LocalAction::ScanOs;
        }
        if ui.clicked(id("local-act-rescan")) || ui.clicked(id("local-folders-rescan")) {
            self.menu_open = false;
            action = LocalAction::Rescan;
        }
        for i in 0..FILTERS.len() {
            if ui.clicked(id_at("local-chip", i)) {
                self.filter = i;
                self.selected_album = None;
                self.selected_artist = None;
                self.content_fresh = true;
            }
        }
        if ui.clicked(id("local-sub-back")) || ui.clicked(id("local-sticky-back")) {
            self.selected_album = None;
            self.selected_artist = None;
            self.content_fresh = true;
        }

        if self.content_fresh {
            self.content_at = ui.time();
            self.content_fresh = false;
        }
        let fade = fade_in(ui, self.content_at, 0.22);

        // search filter input (borrows &mut self.search before immutable borrow of self)
        let (filter_box, edited, _) = text_field(
            ui,
            id("local-filter"),
            &mut self.search,
            TextFieldOpts {
                placeholder: "Filter local songs, artists, albums, or format",
                max_len: 120,
                font_size: 13.5,
                height: 38.0,
                radius: 19.0,
                px: 14.0,
                icon_size: 14.0,
                border: true,
                tracking: 0.0,
                icon: Some("search"),
                clearable: true,
                bg: Some(surface()),
                ..TextFieldOpts::default()
            },
        );
        if edited {
            self.content_at = ui.time();
        }

        let query = self.search.trim().to_ascii_lowercase();
        let filtered_indices: Vec<usize> = self
            .tracks
            .iter()
            .enumerate()
            .filter(|(_, t)| matches_query(t, &query))
            .map(|(i, _)| i)
            .collect();
        let list_mine = playing_id.is_some_and(|pid| filtered_indices.iter().any(|&i| self.tracks[i].id == pid));

        if (ui.clicked(id("local-play-all")) || ui.clicked(id("local-sticky-play"))) && !filtered_indices.is_empty() {
            if list_mine {
                action = LocalAction::TogglePlay;
            } else {
                let songs: Vec<SongItem> = filtered_indices.iter().map(|&i| self.tracks[i].song()).collect();
                action = LocalAction::Play(songs, 0);
            }
        }
        if (ui.clicked(id("local-shuffle-all")) || ui.clicked(id("local-sticky-shuffle"))) && !filtered_indices.is_empty() {
            if list_mine {
                action = LocalAction::ToggleShuffle;
            } else {
                let songs: Vec<SongItem> = filtered_indices.iter().map(|&i| self.tracks[i].song()).collect();
                action = LocalAction::Shuffle(songs);
            }
        }

        // detect album/artist drilldown clicks
        let mut open_album: Option<String> = None;
        let mut open_artist: Option<String> = None;

        let tracks = &self.tracks;
        let filter = self.filter;
        let scanning = self.scanning;
        let menu_open = self.menu_open;
        let selected_album = self.selected_album.clone();
        let selected_artist = self.selected_artist.clone();

        // header with prominent '+' button
        let subtitle = if scanning {
            if tracks.is_empty() {
                crate::i18n::tr_str("Scanning for local audio…").to_string()
            } else {
                crate::i18n::tr(format!("Scanning… · {} found so far", crate::i18n::song_count(tracks.len())).into()).into_owned()
            }
        } else if tracks.is_empty() {
            crate::i18n::tr_str("Play audio straight from disk without copying files.").to_string()
        } else {
            let mut parts = vec![crate::i18n::song_count(tracks.len())];
            if !folders.is_empty() {
                parts.push(count_label(folders.len(), "folder", "folders"));
            }
            if !files.is_empty() {
                parts.push(count_label(files.len(), "file", "files"));
            }
            parts.push(crate::i18n::tr_str("Played in place").to_string());
            parts.join(" · ")
        };

        let usable = (frame.width - frame.content_x - frame.gutter).max(240.0);
        let plus_id = id("local-plus");
        let plus_lit = hover(ui, plus_id);
        let plus_press = bounce(ui, plus_id, 1.0, 0.95);
        let plus_btn = row()
            .id(plus_id)
            .h(38.0)
            .px(16.0)
            .gap(6.0)
            .radius(19.0)
            .align_center()
            .no_shrink()
            .bg(if menu_open { accent() } else { surface().lerp(surface_hover(), plus_lit) })
            .stroke(1.0, border_subtle())
            .scale(plus_press)
            .child(icon(if menu_open { "close" } else { "plus" }, 13.0, if menu_open { accent_ink() } else { text_color() }))
            .child(text(if menu_open { "Close" } else { "Add" }, bold(13.0, if menu_open { accent_ink() } else { text_color() })));

        let scan_pulse = if scanning {
            ui.keep_moving();
            0.55 + 0.45 * (ui.time() * 3.4).sin().abs()
        } else {
            1.0
        };

        if let Some(h) = ui.rect(id("local-filterbar-box")).map(|r| r.h).filter(|&h| h >= 30.0) {
            *ui.memory::<f32>(id("local-filterbar-h")) = h;
        }
        let cached_filterbar_h = (*ui.memory::<f32>(id("local-filterbar-h"))).max(38.0);
        if let Some(h) = ui.rect(id("local-toolbar-box")).map(|r| r.h).filter(|&h| h >= 30.0) {
            *ui.memory::<f32>(id("local-toolbar-h")) = h;
        }
        let cached_toolbar_h = (*ui.memory::<f32>(id("local-toolbar-h"))).max(38.0);

        let scroll_y = ui.scroll_offset(id("local-page"));
        let detail_title = match filter {
            1 => selected_album.as_deref(),
            2 => selected_artist.as_deref(),
            _ => None,
        };
        let in_detail = detail_title.is_some();
        let (tab_threshold, toolbar_threshold) = tab_sticky_thresholds(frame.top - frame.lift);
        let reveal_span = tab_threshold.min(56.0);
        let reveal_t = if !in_detail {
            sticky_progress(scroll_y, (tab_threshold - reveal_span).max(0.0), reveal_span, animations)
        } else {
            0.0
        };
        let tab_sticky = !in_detail && scroll_y >= tab_threshold;
        let tab_bg_t = if tab_sticky { sticky_progress(scroll_y, tab_threshold, 28.0, animations) } else { 0.0 };
        let show_toolbar = !tracks.is_empty() && filter != 3 && !in_detail;
        let toolbar_sticky = show_toolbar && scroll_y >= toolbar_threshold;
        let toolbar_bg_t = if toolbar_sticky { sticky_progress(scroll_y, toolbar_threshold, 28.0, animations) } else { 0.0 };
        let detail_t = if in_detail { sticky_progress(scroll_y, frame.top - frame.lift + 112.0, 56.0, animations) } else { 0.0 };
        let detail_sticky_on = detail_t > 0.005;

        let header = col()
            .w_full()
            .h(STICKY_HEADER_H)
            .no_shrink()
            .gap(4.0)
            .child(text_raw(crate::i18n::tr_str("Local"), display(28.0, text_color())))
            .child(text_raw(subtitle.clone(), mono(11.0, text_tertiary().with_alpha(text_tertiary().a * scan_pulse)).lines(1)));
        let filter_bar = row()
            .w_full()
            .wrap()
            .justify_between()
            .align_center()
            .gap(10.0)
            .child(filter_capsule(ui, "local-chip", &FILTERS, filter))
            .child(plus_btn);
        let (page_filter_bar, sticky_filter_bar) = if tab_sticky {
            (div().w_full().h(cached_filterbar_h).no_shrink().margin(16.0, 0.0, 0.0, 0.0), Some(filter_bar))
        } else {
            (div().sensor(id("local-filterbar-box")).w_full().margin(16.0, 0.0, 0.0, 0.0).child(filter_bar), None)
        };

        let mut page = col()
            .scroll_y(id("local-page"))
            .w_full()
            .h_full()
            .pad(frame.top, frame.gutter, frame.bottom, frame.content_x)
            .child(header)
            .child(page_filter_bar);

        let mut sticky_toolbar: Option<El<'a>> = None;
        let mut sticky_overlay: Option<El<'a>> = None;

        // show filter pill + play/shuffle controls when tracks exist and not on the Folders tab
        if show_toolbar {
            let sounding_here = list_mine && playback.sounding;
            let shuffle_here = list_mine && playback.shuffle;
            let toolbar = row()
                .w_full()
                .wrap()
                .align_center()
                .gap(10.0)
                .child(div().grow(1.0).min_w(220.0).max_w(440.0).child(filter_box))
                .child(play_pause_pill(ui, id(if toolbar_sticky { "local-sticky-play" } else { "local-play-all" }), sounding_here, if list_mine { "Play" } else { "Play all" }, 36.0))
                .child(shuffle_pill(ui, id(if toolbar_sticky { "local-sticky-shuffle" } else { "local-shuffle-all" }), shuffle_here, 36.0));
            if toolbar_sticky {
                // exact-height spacer keeps id("local-filter") mounted in only one place with zero jump or IME loss
                page = page.child(div().w_full().h(cached_toolbar_h).no_shrink().margin(14.0, 0.0, 0.0, 0.0));
                sticky_toolbar = Some(toolbar);
            } else {
                page = page.child(div().sensor(id("local-toolbar-box")).w_full().margin(14.0, 0.0, 0.0, 0.0).child(toolbar));
            }
        }

        if !in_detail && reveal_t > 0.005 {
            let compact_row = row()
                .w_full()
                .h(STICKY_COMPACT_H)
                .no_shrink()
                .gap(10.0)
                .align_center()
                .pad(7.0, frame.sticky_right, 7.0, frame.content_x)
                .opacity(reveal_t)
                .offset(0.0, (1.0 - reveal_t) * 8.0)
                .child(text("Local", bold(15.0, text_color()).lines(1)).no_shrink())
                .child(text(subtitle, font(12.0, text_secondary().with_alpha(text_secondary().a * scan_pulse)).lines(1)).grow(1.0).min_w(0.0));

            let tab_section = sticky_filter_bar.map(|fb| {
                fb.no_shrink().pad(STICKY_TAB_PAD_TOP, frame.gutter, STICKY_TAB_PAD_BOTTOM, frame.content_x)
            });

            let toolbar_section = sticky_toolbar.map(|tb| {
                tb.no_shrink().pad(STICKY_SUB_PAD_TOP, frame.gutter, STICKY_SUB_PAD_BOTTOM, frame.content_x)
            });

            // ONE unified glass surface across all docked sticky rows eliminates the horizontal blur seam
            let expanding_h = sticky_expanding_height(
                frame.lift + STICKY_COMPACT_H,
                &[
                    (tab_sticky, cached_filterbar_h + STICKY_TAB_PAD_TOP + STICKY_TAB_PAD_BOTTOM, tab_bg_t),
                    (toolbar_sticky, cached_toolbar_h + STICKY_SUB_PAD_TOP + STICKY_SUB_PAD_BOTTOM, toolbar_bg_t),
                ],
            );
            let (sticky_bg, sticky_line) = sticky_glass_layers(glass, reveal_t, expanding_h);

            sticky_overlay = Some(
                col()
                    .absolute(Some(0.0), Some(0.0), None, Some(0.0))
                    .w_full()
                    .pad(frame.lift, 0.0, 0.0, 0.0)
                    .child(sticky_bg)
                    .child(compact_row)
                    .child_opt(tab_section)
                    .child_opt(toolbar_section)
                    .child(sticky_line),
            );
        }

        let reorder_here = filter == 0 && !menu_open && selected_album.is_none() && selected_artist.is_none() && query.is_empty();
        // body content
        let body = if filter == 3 {
            folders_view(ui, tracks, folders, files, &mut action)
        } else if tracks.is_empty() {
            empty_state(ui, scanning)
        } else {
            match filter {
                0 => {
                    if filtered_indices.is_empty() {
                        col()
                            .margin(24.0, 0.0, 0.0, 4.0)
                            .child(text(crate::i18n::tr(format!("No local songs match \"{}\".", self.search.trim()).into()), font(14.0, text_tertiary())))
                    } else {
                        track_list(
                            ui,
                            covers,
                            tracks,
                            TrackListOpts {
                                indices: &filtered_indices,
                                playing_id,
                                usable,
                                key: "local-song",
                                more_key: "local-song-more",
                                reorder: reorder_here.then_some(drag),
                                animations,
                            },
                            &mut action,
                        )
                    }
                }
                1 => {
                    if let Some(album_name) = selected_album.as_deref() {
                        let (el, detail_bar) = album_detail(ui, covers, tracks, DetailViewArgs { name: album_name, playback, usable, sticky_on: detail_sticky_on, sticky_t: detail_t, frame, glass }, &mut action);
                        sticky_overlay = detail_bar;
                        el
                    } else {
                        albums_grid(ui, covers, tracks, &filtered_indices, &mut open_album, &mut action)
                    }
                }
                _ => {
                    if let Some(artist_name) = selected_artist.as_deref() {
                        let (el, detail_bar) = artist_detail(ui, covers, tracks, DetailViewArgs { name: artist_name, playback, usable, sticky_on: detail_sticky_on, sticky_t: detail_t, frame, glass }, &mut action);
                        sticky_overlay = detail_bar;
                        el
                    } else {
                        artists_list(ui, covers, tracks, &filtered_indices, &mut open_artist)
                    }
                }
            }
        };

        page = page.child(body.margin(20.0, 0.0, 0.0, 0.0).opacity(fade).offset(0.0, (1.0 - fade) * 6.0));

        // apply drilldown selections after building the view
        if let Some(a) = open_album {
            self.selected_album = Some(a);
            self.content_fresh = true;
            ui.keep_moving();
        }
        if let Some(a) = open_artist {
            self.selected_artist = Some(a);
            self.content_fresh = true;
            ui.keep_moving();
        }

        // animated '+' popover menu overlay
        let menu_t = ui.flag(id("local-menu-open"), menu_open, 0.18);
        let overlay = (menu_t > 0.005).then(|| {
            let anchor = ui.rect(id("local-plus"));
            let right_x = anchor
                .map(|r| (r.right() - MENU_W).max(16.0))
                .unwrap_or_else(|| (frame.width - frame.gutter - MENU_W).max(16.0));
            let top_y = anchor.map(|r| r.bottom() + 10.0).unwrap_or(148.0);
            plus_menu(ui, right_x, top_y, menu_t, scanning)
        });

        let drag_overlay = if reorder_here {
            build_local_drag_overlay(ui, covers, tracks, super::DragOverlayArgs { frame, area, width: usable, drag, animations, glass })
        } else {
            let pocket = ui.memory::<LocalPocketAnim>(id("local-pocket-y"));
            pocket.was_dragging = false;
            None
        };

        (div().w_full().h_full().child(page).child_opt(sticky_overlay).child_opt(drag_overlay).child_opt(overlay), action)
    }
}

fn fade_in(ui: &mut Ui, since: f32, dur: f32) -> f32 {
    if dur <= 0.0 {
        return 1.0;
    }
    let raw = ((ui.time() - since) / dur).clamp(0.0, 1.0);
    if raw < 1.0 {
        ui.keep_moving();
    }
    let inv = 1.0 - raw;
    1.0 - inv * inv * inv
}

fn plus_menu<'a>(ui: &mut Ui, x: f32, y: f32, open: f32, scanning: bool) -> El<'a> {
    let item = |ui: &mut Ui, me: crate::ui::Id, glyph: &'static str, title: &'static str, sub_line: &'static str, disabled: bool| {
        let lit = if disabled { 0.0 } else { hover(ui, me) };
        row()
            .id(me)
            .w_full()
            .gap(12.0)
            .px(12.0)
            .py(10.0)
            .radius(10.0)
            .align_center()
            .bg(surface_hover().with_alpha(lit))
            .opacity(if disabled { 0.5 } else { 1.0 })
            .child(
                row()
                    .size(32.0, 32.0)
                    .radius(10.0)
                    .center()
                    .no_shrink()
                    .bg(surface())
                    .stroke(1.0, border_subtle())
                    .child(icon(glyph, 15.0, text_color())),
            )
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(2.0)
                    .child(text(title, font(13.5, text_color()).lines(1)))
                    .child(text(sub_line, font(11.5, text_secondary()).lines(1))),
            )
    };

    let card = col()
        .absolute(Some(y), None, None, Some(x))
        .w(MENU_W)
        .p(8.0)
        .gap(2.0)
        .radius(16.0)
        .bg(panel())
        .stroke(1.0, border_glass())
        .shadow(16.0, 42.0, Color::BLACK.with_alpha(0.58))
        .opacity(open)
        .scale(0.95 + 0.05 * open)
        .offset(0.0, (1.0 - open) * -8.0)
        .child(item(ui, id("local-act-folder"), "folder", "Add folder", "Index a folder in place without copying", false))
        .child(item(ui, id("local-act-files"), "music", "Import songs", "Pick audio files directly without copying", false))
        .child(item(
            ui,
            id("local-act-scan-os"),
            "search",
            if scanning { "Scanning computer…" } else { "Scan whole OS" },
            "Discover music folders automatically",
            scanning,
        ))
        .child(div().w_full().h(1.0).margin(4.0, 10.0, 4.0, 10.0).bg(border_subtle()))
        .child(item(ui, id("local-act-rescan"), "update", "Rescan library", "Refresh tags and new files", scanning));

    div()
        .absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .child(div().id(id("local-plus-scrim")).absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0)))
        .child(card)
}

fn empty_state<'a>(ui: &mut Ui, scanning: bool) -> El<'a> {
    let pill = |ui: &mut Ui, me: crate::ui::Id, glyph: &'static str, label: &'static str, primary: bool| {
        let lit = hover(ui, me);
        let press = bounce(ui, me, 1.0, 0.96);
        row()
            .id(me)
            .gap(7.0)
            .px(16.0)
            .h(36.0)
            .radius(18.0)
            .align_center()
            .bg(if primary { accent() } else { surface_hover().with_alpha(0.75 + 0.25 * lit) })
            .stroke(if primary { 0.0 } else { 1.0 }, if primary { Color::TRANSPARENT } else { border_subtle() })
            .scale(press)
            .child(icon(glyph, 14.0, if primary { accent_ink() } else { text_color() }))
            .child(text(label, bold(13.0, if primary { accent_ink() } else { text_color() })))
    };

    row().w_full().justify_center().child(
        col()
            .w_full()
            .max_w(520.0)
            .p(24.0)
            .gap(14.0)
            .radius(16.0)
            .bg(surface())
            .stroke(1.0, border_subtle())
            .child(
                row()
                    .size(44.0, 44.0)
                    .radius(12.0)
                    .center()
                    .bg(surface_hover())
                    .stroke(1.0, border_subtle())
                    .child(icon("folderFilled", 20.0, text_color())),
            )
            .child(
                col()
                    .gap(6.0)
                    .child(text(
                        if scanning { "Scanning your computer for audio…" } else { "Your local music lives here" },
                        bold(20.0, text_color()),
                    ))
                    .child(text(
                        "Add a folder, pick audio files, or scan your whole computer. Natki indexes and streams FLAC, MP3, M4A, ALAC, WAV, OGG, and Opus straight from where they live without copying.",
                        font(13.5, text_secondary()).lines(4),
                    )),
            )
            .child(
                row()
                    .w_full()
                    .wrap()
                    .gap(8.0)
                    .margin(4.0, 0.0, 0.0, 0.0)
                    .child(pill(ui, id("local-empty-folder"), "folder", "Add folder", true))
                    .child(pill(ui, id("local-empty-files"), "music", "Import songs", false))
                    .child(pill(ui, id("local-empty-scan"), "search", "Scan whole OS", false)),
            ),
    )
}

fn track_list<'a>(
    ui: &mut Ui,
    covers: &mut Covers<'_>,
    tracks: &[LocalTrack],
    opts: TrackListOpts<'_>,
    action: &mut LocalAction,
) -> El<'a> {
    let TrackListOpts { indices, playing_id, usable, key, more_key, reorder, animations } = opts;
    let show_album = usable >= 720.0;
    let album_w = (usable * 0.22).clamp(120.0, 210.0);
    let dragging_now = reorder.is_some_and(|d| d.dragging.is_some());
    let suppress_click = reorder.is_some_and(|d| d.suppresses_click());
    let lift_t = ui.flag(id("local-drag-lift"), dragging_now, if animations { 0.22 } else { 0.0 });
    let list_sensor = sub(id(key), 77);
    let (start, end, top_h, bot_h) = super::virtual_row_range(ui.rect(id("local-page")), ui.rect(list_sensor), indices.len(), LOCAL_ROW_H, 2.0, 8);
    let hovered_row = (!dragging_now)
        .then(|| {
            (start..end).find_map(|pos| {
                let me = id_at(key, pos);
                let grip_hit = reorder.is_some() && ui.hovered(id_at("local-song-grip", pos));
                (ui.hovered(me) || ui.hovered(id_at(more_key, pos)) || grip_hit).then_some(me)
            })
        })
        .flatten();
    let h_drop = hover_droplet(ui, sub(id(key), 78), hovered_row, None, DropletStyle::hover(10.0));
    let mut list = col().sensor(list_sensor).w_full().gap(2.0).child(h_drop.layer);
    if top_h > 0.0 {
        list = list.child(div().w_full().h(top_h).no_shrink());
    }
    for (pos, &idx) in indices[start..end].iter().enumerate().map(|(k, idx)| (start + k, idx)) {
        let track = &tracks[idx];
        if let Some(drag) = reorder {
            if drag.lifts(pos) {
                let _ = ui.reorder_spring_shift(drag, pos, id(&track.id), LOCAL_STRIDE, LOCAL_POCKET_EXPAND * lift_t, animations);
                list = list.child(div().w_full().h(LOCAL_ROW_H).no_shrink());
                continue;
            }
        }
        let me = id_at(key, pos);
        let more = id_at(more_key, pos);
        let grip = id_at("local-song-grip", pos);
        let grip_lit = if reorder.is_some() { hover(ui, grip) } else { 0.0 };
        let lit = hover(ui, me).max(hover(ui, more)).max(grip_lit);
        let m_lit = hover(ui, more);
        if reorder.is_none() {
            ui.register_song_drag(me, &track.song());
        }
        if ui.clicked(me) && !suppress_click {
            let queue: Vec<SongItem> = indices.iter().map(|&i| tracks[i].song()).collect();
            if ui.input.cmd || ui.input.shift {
                *action = LocalAction::MultiSelect {
                    songs: queue,
                    index: pos,
                    cmd: ui.input.cmd,
                    shift: ui.input.shift,
                };
            } else {
                *action = LocalAction::Play(queue, pos);
            }
        }
        if (ui.context_clicked(me) || ui.clicked(more)) && !suppress_click {
            *action = LocalAction::Menu(YTItem::Song(track.song()));
        }
        let active = playing_id == Some(track.id.as_str());
        let art = if track.has_art {
            covers.get(&format!("local-art:{}", track.id), 40.0, 40.0)
        } else {
            None
        };
        let thumb = match art {
            Some(img) => image(img).size(40.0, 40.0).radius(8.0).no_shrink(),
            None => row()
                .size(40.0, 40.0)
                .radius(8.0)
                .center()
                .no_shrink()
                .bg(surface())
                .child(icon("music", 16.0, text_secondary())),
        };
        let thumb = div()
            .size(40.0, 40.0)
            .radius(8.0)
            .no_shrink()
            .clip()
            .child(thumb)
            .child_if(active, || div().absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).center().bg(Color::BLACK.with_alpha(0.55)).child(icon("volume", 15.0, text_color())));

        let artist_str = if track.artist.is_empty() { parent_folder_name(&track.path) } else { track.artist.clone() };
        let sub_text = if !show_album && !track.album.is_empty() {
            format!("{artist_str} · {}", track.album)
        } else {
            artist_str
        };
        let quality = track.quality();
        let dur = format_duration(track.duration);

        let selected = ui.is_song_selected(&track.id);
        let act_t = ui.active_t(me, active);
        let hold_p = reorder.and_then(|d| d.holding).and_then(|(h_idx, p)| (h_idx == pos).then_some(p));
        let idx_el = if selected {
            row().w(26.0).no_shrink().justify_center().child(icon("check", 13.0, accent()))
        } else {
            row().w(26.0).no_shrink().justify_center().child(text(format!("{:02}", pos + 1), mono(11.0, text_tertiary())))
        };
        let mut line = row()
            .id(me)
            .w_full()
            .h(LOCAL_ROW_H)
            .no_shrink()
            .px(6.0)
            .gap(10.0)
            .radius(10.0)
            .align_center()
            .bg(if let Some(p) = hold_p {
                surface_hover().with_alpha((0.55 + 0.35 * p).min(1.0))
            } else if selected {
                pill_active()
            } else if act_t > 0.01 {
                pill_active().with_alpha(act_t)
            } else if h_drop.active_drawn {
                Color::TRANSPARENT
            } else {
                surface_hover().with_alpha(lit)
            })
            .stroke(
                1.0,
                if !selected && hold_p.is_none() && act_t <= 0.01 && !h_drop.active_drawn {
                    border_glass().with_alpha(border_glass().a * lit)
                } else {
                    Color::TRANSPARENT
                },
            )
            .child(idx_el)
            .child(thumb)
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(2.0)
                    .child(text(track.title.clone(), font(13.5, text_color()).lines(1)))
                    .child(text(sub_text, font(12.0, text_secondary()).lines(1))),
            )
            .child_if(show_album, || text(track.album.clone(), font(12.0, text_secondary()).lines(1)).w(album_w).no_shrink())
            .child(
                row()
                    .px(7.0)
                    .py(2.0)
                    .radius(999.0)
                    .no_shrink()
                    .bg(surface())
                    .stroke(1.0, border_subtle())
                    .child(text(quality, mono(10.0, text_secondary()).lines(1))),
            )
            .child(text(dur, mono(11.5, text_tertiary()).lines(1)).no_shrink())
            .child_if(lit > 0.01 || reorder.is_some(), || {
                row()
                    .id(more)
                    .size(28.0, 28.0)
                    .radius(8.0)
                    .center()
                    .no_shrink()
                    .opacity(if lit > 0.01 { lit } else { 0.35 })
                    .bg(surface_hover().with_alpha(m_lit))
                    .child(icon("more", 14.0, text_secondary().lerp(text_color(), m_lit)))
            })
            .child_if(reorder.is_some(), || {
                row()
                    .id(grip)
                    .w(LOCAL_GRIP_W)
                    .h(28.0)
                    .no_shrink()
                    .radius(8.0)
                    .center()
                    .bg(surface_hover().with_alpha(grip_lit))
                    .child(icon("list", 14.0, text_tertiary().lerp(text_color(), lit.max(grip_lit))))
            });
        if let Some(p) = hold_p {
            line = line.stroke(1.0, border_glass().with_alpha(0.5 * p)).scale(1.0 - 0.012 * p);
        }
        if let Some(drag) = reorder {
            let shift = ui.reorder_spring_shift(drag, pos, id(&track.id), LOCAL_STRIDE, LOCAL_POCKET_EXPAND * lift_t, animations);
            if let Some((from, to, _)) = drag.dragging {
                let vis = if from < to && pos > from && pos <= to {
                    pos - 1
                } else if from > to && pos >= to && pos < from {
                    pos + 1
                } else {
                    pos
                };
                if vis.abs_diff(to) == 1 {
                    line = line.scale(1.0 - 0.008 * lift_t).opacity(1.0 - 0.14 * lift_t);
                }
            }
            line = line.offset(0.0, shift);
        }
        list = list.child(line);
    }
    if bot_h > 0.0 {
        list = list.child(div().w_full().h(bot_h).no_shrink());
    }
    if let Some(drag) = reorder {
        if let (Some((from, _, _)), Some(ptr)) = (drag.dragging, drag.pointer) {
            if drag.drag_dx.abs() > 70.0 && !ui.pointer_in(id("local-page")) {
                if let Some(&t_idx) = indices.get(from) {
                    if let Some(track) = tracks.get(t_idx) {
                        *action = LocalAction::HandoffDrag(track.song(), ptr);
                    }
                }
            }
        }
    }
    list
}

fn build_local_drag_overlay<'a>(ui: &mut Ui, covers: &mut Covers<'_>, tracks: &[LocalTrack], args: super::DragOverlayArgs<'_>) -> Option<El<'a>> {
    let super::DragOverlayArgs { frame, area, width, drag, animations, glass } = args;
    let Some((from, to, _)) = drag.dragging else {
        let pocket = ui.memory::<LocalPocketAnim>(id("local-pocket-y"));
        pocket.was_dragging = false;
        return None;
    };
    let track = tracks.get(from)?;
    let anchor_y = drag.grab_row_y.map(|y| y - area.y)?;
    let target_y = anchor_y + (to as f32 - from as f32) * LOCAL_STRIDE - drag.scroll_delta;
    let dt = ui.dt();
    let mut pocket = *ui.memory::<LocalPocketAnim>(id("local-pocket-y"));
    if !pocket.was_dragging || !animations {
        pocket.spring = Spring::at(target_y);
    } else {
        pocket.spring.step(target_y, POCKET_STIFFNESS, POCKET_DAMPING_RATIO, dt);
        if !pocket.spring.settled(target_y) {
            ui.keep_moving();
        }
    }
    pocket.was_dragging = true;
    let py_slot = pocket.spring.x;
    *ui.memory::<LocalPocketAnim>(id("local-pocket-y")) = pocket;

    let lift_t = ui.flag(id("local-drag-lift"), true, if animations { 0.22 } else { 0.0 });
    let row_x = frame.content_x;
    let row_w = width.max(120.0);
    let pocket_h = LOCAL_ROW_H + LOCAL_POCKET_EXPAND * lift_t;
    let pocket_top = py_slot - LOCAL_POCKET_EXPAND * 0.5 * lift_t;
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
        .bg(surface_hover().with_alpha(lift_t))
        .stroke(1.0, border_glass().with_alpha(0.5 * lift_t))
        .child(rail);

    let show_album = width >= 720.0;
    let album_w = (width * 0.22).clamp(120.0, 210.0);
    let card_y = (anchor_y + drag.pointer_dy).clamp(0.0, (area.h - LOCAL_ROW_H).max(0.0));
    let sway_x = (drag.drag_dx * 0.10).clamp(-10.0, 10.0);
    let art = if track.has_art {
        covers.get(&format!("local-art:{}", track.id), 40.0, 40.0)
    } else {
        None
    };
    let thumb = match art {
        Some(img) => image(img).size(40.0, 40.0).radius(8.0).no_shrink(),
        None => row()
            .size(40.0, 40.0)
            .radius(8.0)
            .center()
            .no_shrink()
            .bg(surface())
            .child(icon("music", 16.0, text_secondary())),
    };
    let artist_str = if track.artist.is_empty() { parent_folder_name(&track.path) } else { track.artist.clone() };
    let quality = track.quality();
    let dur = format_duration(track.duration);
    let mut card = row()
        .absolute(Some(card_y), None, None, Some(row_x + sway_x))
        .w(row_w)
        .h(LOCAL_ROW_H)
        .px(6.0)
        .gap(10.0)
        .radius(12.0)
        .align_center()
        .bg(if glass { glass_tint() } else { panel() })
        .stroke(1.0, border_glass())
        .scale(1.0 + 0.015 * lift_t)
        .shadow(14.0 * lift_t, 32.0 * lift_t, Color::BLACK.with_alpha(0.55 * lift_t))
        .child(row().w(26.0).no_shrink().justify_center().child(text(format!("{:02}", to + 1), mono(11.0, accent()))))
        .child(thumb)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text(track.title.clone(), bold(13.5, text_color()).lines(1)))
                .child(text(artist_str.clone(), font(12.0, text_secondary()).lines(1))),
        )
        .child_if(show_album, || text(track.album.clone(), font(12.0, text_secondary()).lines(1)).w(album_w).no_shrink())
        .child(
            row()
                .px(7.0)
                .py(2.0)
                .radius(999.0)
                .no_shrink()
                .bg(surface())
                .stroke(1.0, border_subtle())
                .child(text(quality, mono(10.0, text_secondary()).lines(1))),
        )
        .child(text(dur, mono(11.5, text_tertiary()).lines(1)).no_shrink())
        .child(div().size(28.0, 28.0).no_shrink())
        .child(row().w(LOCAL_GRIP_W).h(28.0).no_shrink().center().child(icon("list", 14.0, text_color())));
    if glass {
        card = card.glass(GLASS_BLUR, GLASS_SATURATION);
    }

    let chip = drag.pointer.map(|(px, py)| {
        let label = if artist_str.is_empty() { track.title.clone() } else { format!("{} • {}", track.title, artist_str) };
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
            .bg(if glass { glass_tint() } else { panel() })
            .stroke(1.0, border_glass())
            .shadow(8.0, 20.0, Color::BLACK.with_alpha(0.5 * lift_t))
            .scale(0.92 + 0.08 * lift_t)
            .opacity(lift_t)
            .child(icon("music", 11.5, accent()))
            .child(text_raw(label, bold(12.0, text_color()).lines(1)));
        if glass {
            pill = pill.glass(GLASS_BLUR, GLASS_SATURATION);
        }
        pill
    });

    Some(
        div()
            .absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .child(pocket_box)
            .child(card)
            .child_opt(chip),
    )
}

fn albums_grid<'a>(
    ui: &mut Ui,
    covers: &mut Covers<'_>,
    tracks: &[LocalTrack],
    indices: &[usize],
    open_album: &mut Option<String>,
    action: &mut LocalAction,
) -> El<'a> {
    let mut grouped: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for &idx in indices {
        grouped.entry(album_label(&tracks[idx]).to_string()).or_default().push(idx);
    }
    if grouped.is_empty() {
        return col().child(text("No matching local albums.", font(14.0, text_tertiary())));
    }
    let mut tiles = row().w_full().wrap().align_start().gap(TILE_GAP);
    for (i, (album, mut members)) in grouped.into_iter().enumerate() {
        members.sort_by_key(|&idx| (tracks[idx].track.unwrap_or(u32::MAX), tracks[idx].title.to_ascii_lowercase()));
        let me = id_at("local-album", i);
        if ui.clicked(me) {
            *open_album = Some(album.clone());
        }
        if ui.context_clicked(me) {
            let songs: Vec<SongItem> = members.iter().map(|&idx| tracks[idx].song()).collect();
            *action = LocalAction::Play(songs, 0);
        }
        let lit = hover(ui, me);
        let press = bounce(ui, me, 1.0, 0.97);
        let art_id = members.iter().find(|&&idx| tracks[idx].has_art).map(|&idx| format!("local-art:{}", tracks[idx].id));
        let art = art_id.as_deref().and_then(|u| covers.get(u, ART_SIZE, ART_SIZE));
        let cover = match art {
            Some(img) => image(img).size(ART_SIZE, ART_SIZE).radius(ART_RADIUS),
            None => row()
                .size(ART_SIZE, ART_SIZE)
                .radius(ART_RADIUS)
                .center()
                .bg(surface())
                .child(icon("album", 36.0, text_tertiary())),
        };
        let artist = members
            .first()
            .map(|&idx| artist_label(&tracks[idx]))
            .unwrap_or_else(|| crate::i18n::tr_str("Unknown Artist"));
        tiles = tiles.child(
            col()
                .id(me)
                .w(TILE_W)
                .no_shrink()
                .p(TILE_PAD)
                .gap(8.0)
                .radius(12.0)
                .bg(surface_hover().with_alpha(lit))
                .scale(press)
                .child(cover)
                .child(
                    col()
                        .w_full()
                        .gap(2.0)
                        .child(text(album, font(13.0, text_color()).lines(1)))
                        .child(text(format!("{artist} · {}", crate::i18n::song_count(members.len())), font(11.5, text_secondary()).lines(1))),
                ),
        );
    }
    tiles
}

fn album_detail<'a>(
    ui: &mut Ui,
    covers: &mut Covers<'_>,
    tracks: &[LocalTrack],
    args: DetailViewArgs<'_>,
    action: &mut LocalAction,
) -> (El<'a>, Option<El<'a>>) {
    let DetailViewArgs { name: album_name, playback, usable, sticky_on, sticky_t, frame, glass } = args;
    let mut members: Vec<usize> = tracks
        .iter()
        .enumerate()
        .filter(|(_, t)| album_label(t) == album_name)
        .map(|(i, _)| i)
        .collect();
    members.sort_by_key(|&idx| (tracks[idx].track.unwrap_or(u32::MAX), tracks[idx].title.to_ascii_lowercase()));

    let mine = playback.playing_id.is_some_and(|pid| members.iter().any(|&i| tracks[i].id == pid));
    let sounding_here = mine && playback.sounding;
    let shuffle_here = mine && playback.shuffle;

    if (ui.clicked(id("local-detail-play")) || ui.clicked(id("local-sticky-detail-play"))) && !members.is_empty() {
        if mine {
            *action = LocalAction::TogglePlay;
        } else {
            let songs: Vec<SongItem> = members.iter().map(|&i| tracks[i].song()).collect();
            *action = LocalAction::Play(songs, 0);
        }
    }
    if (ui.clicked(id("local-detail-shuffle")) || ui.clicked(id("local-sticky-detail-shuffle"))) && !members.is_empty() {
        if mine {
            *action = LocalAction::ToggleShuffle;
        } else {
            let songs: Vec<SongItem> = members.iter().map(|&i| tracks[i].song()).collect();
            *action = LocalAction::Shuffle(songs);
        }
    }

    let art_id = members.iter().find(|&&idx| tracks[idx].has_art).map(|&idx| format!("local-art:{}", tracks[idx].id));
    let cover = match art_id.as_deref().and_then(|u| covers.get(u, 112.0, 112.0)) {
        Some(img) => image(img).size(112.0, 112.0).radius(12.0).no_shrink(),
        None => row()
            .size(112.0, 112.0)
            .radius(12.0)
            .center()
            .no_shrink()
            .bg(surface())
            .stroke(1.0, border_subtle())
            .child(icon("album", 32.0, text_tertiary())),
    };
    let artist = members.first().map(|&i| artist_label(&tracks[i])).unwrap_or("Unknown Artist");

    let sticky = sticky_on.then(|| detail_sticky_bar(ui, StickyBarOpts { back_label: "Albums", title: album_name, sounding: sounding_here, shuffle: shuffle_here, alpha: sticky_t, frame, glass }));
    let body = col()
        .w_full()
        .gap(16.0)
        .child(back_pill(ui, "Albums"))
        .child(
            row()
                .w_full()
                .gap(18.0)
                .align_center()
                .child(cover)
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(6.0)
                        .child(text(album_name.to_string(), bold(24.0, text_color()).lines(2)))
                        .child(text(format!("{artist} · {}", crate::i18n::song_count(members.len())), font(13.0, text_secondary())))
                        .child(detail_actions(ui, sounding_here, shuffle_here).margin(4.0, 0.0, 0.0, 0.0)),
                ),
        )
        .child(track_list(ui, covers, tracks, TrackListOpts { indices: &members, playing_id: playback.playing_id, usable, key: "local-album-song", more_key: "local-album-more", reorder: None, animations: false }, action));
    (body, sticky)
}

fn artists_list<'a>(
    ui: &mut Ui,
    covers: &mut Covers<'_>,
    tracks: &[LocalTrack],
    indices: &[usize],
    open_artist: &mut Option<String>,
) -> El<'a> {
    let mut grouped: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for &idx in indices {
        grouped.entry(artist_label(&tracks[idx]).to_string()).or_default().push(idx);
    }
    if grouped.is_empty() {
        return col().child(text("No matching local artists.", font(14.0, text_tertiary())));
    }
    let mut list = col().w_full().gap(4.0);
    for (i, (artist, members)) in grouped.into_iter().enumerate() {
        let me = id_at("local-artist", i);
        if ui.clicked(me) {
            *open_artist = Some(artist.clone());
        }
        let lit = hover(ui, me);
        let albums: BTreeSet<&str> = members.iter().map(|&idx| album_label(&tracks[idx])).collect();
        let art_id = members.iter().find(|&&idx| tracks[idx].has_art).map(|&idx| format!("local-art:{}", tracks[idx].id));
        let avatar = match art_id.as_deref().and_then(|u| covers.get(u, 48.0, 48.0)) {
            Some(img) => image(img).size(48.0, 48.0).radius(24.0).no_shrink(),
            None => row()
                .size(48.0, 48.0)
                .radius(24.0)
                .center()
                .no_shrink()
                .bg(surface())
                .child(icon("artist", 18.0, text_secondary())),
        };
        list = list.child(
            row()
                .id(me)
                .w_full()
                .gap(12.0)
                .px(8.0)
                .py(7.0)
                .radius(10.0)
                .align_center()
                .bg(surface_hover().with_alpha(lit))
                .child(avatar)
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(text(artist, font(13.5, text_color()).lines(1)))
                        .child(text(
                            format!("{} · {}", crate::i18n::song_count(members.len()), count_label(albums.len(), "album", "albums")),
                            font(12.0, text_secondary()).lines(1),
                        )),
                )
                .child(icon("chevron", 14.0, text_tertiary())),
        );
    }
    list
}

fn artist_detail<'a>(
    ui: &mut Ui,
    covers: &mut Covers<'_>,
    tracks: &[LocalTrack],
    args: DetailViewArgs<'_>,
    action: &mut LocalAction,
) -> (El<'a>, Option<El<'a>>) {
    let DetailViewArgs { name: artist_name, playback, usable, sticky_on, sticky_t, frame, glass } = args;
    let members: Vec<usize> = tracks
        .iter()
        .enumerate()
        .filter(|(_, t)| artist_label(t) == artist_name)
        .map(|(i, _)| i)
        .collect();

    let mine = playback.playing_id.is_some_and(|pid| members.iter().any(|&i| tracks[i].id == pid));
    let sounding_here = mine && playback.sounding;
    let shuffle_here = mine && playback.shuffle;

    if (ui.clicked(id("local-detail-play")) || ui.clicked(id("local-sticky-detail-play"))) && !members.is_empty() {
        if mine {
            *action = LocalAction::TogglePlay;
        } else {
            let songs: Vec<SongItem> = members.iter().map(|&i| tracks[i].song()).collect();
            *action = LocalAction::Play(songs, 0);
        }
    }
    if (ui.clicked(id("local-detail-shuffle")) || ui.clicked(id("local-sticky-detail-shuffle"))) && !members.is_empty() {
        if mine {
            *action = LocalAction::ToggleShuffle;
        } else {
            let songs: Vec<SongItem> = members.iter().map(|&i| tracks[i].song()).collect();
            *action = LocalAction::Shuffle(songs);
        }
    }

    let sticky = sticky_on.then(|| detail_sticky_bar(ui, StickyBarOpts { back_label: "Artists", title: artist_name, sounding: sounding_here, shuffle: shuffle_here, alpha: sticky_t, frame, glass }));
    let body = col()
        .w_full()
        .gap(16.0)
        .child(back_pill(ui, "Artists"))
        .child(
            col()
                .gap(6.0)
                .child(text(artist_name.to_string(), bold(24.0, text_color()).lines(2)))
                .child(text(crate::i18n::song_count(members.len()), font(13.0, text_secondary())))
                .child(detail_actions(ui, sounding_here, shuffle_here).margin(4.0, 0.0, 0.0, 0.0)),
        )
        .child(track_list(ui, covers, tracks, TrackListOpts { indices: &members, playing_id: playback.playing_id, usable, key: "local-artist-song", more_key: "local-artist-more", reorder: None, animations: false }, action));
    (body, sticky)
}

fn folders_view<'a>(
    ui: &mut Ui,
    tracks: &[LocalTrack],
    folders: &[String],
    files: &[String],
    action: &mut LocalAction,
) -> El<'a> {
    let pill = |ui: &mut Ui, me: crate::ui::Id, glyph: &'static str, label: &'static str, primary: bool| {
        let lit = hover(ui, me);
        let press = bounce(ui, me, 1.0, 0.96);
        row()
            .id(me)
            .gap(7.0)
            .px(15.0)
            .h(34.0)
            .radius(17.0)
            .align_center()
            .bg(if primary { accent() } else { surface().lerp(surface_hover(), lit) })
            .stroke(if primary { 0.0 } else { 1.0 }, if primary { Color::TRANSPARENT } else { border_subtle() })
            .scale(press)
            .child(icon(glyph, 13.0, if primary { accent_ink() } else { text_color() }))
            .child(text(label, bold(13.0, if primary { accent_ink() } else { text_color() })))
    };

    let mut folder_card = col().w_full().radius(14.0).bg(surface()).stroke(1.0, border_subtle()).clip();
    if folders.is_empty() {
        folder_card = folder_card.child(
            text("No watched folders yet. Click Add folder or Scan whole OS to index your music in place.", font(13.0, text_secondary())).p(16.0),
        );
    } else {
        for (i, folder) in folders.iter().enumerate() {
            let rm_id = id_at("local-rm-folder", i);
            if ui.clicked(rm_id) {
                *action = LocalAction::RemoveFolder(folder.clone());
            }
            if i > 0 {
                folder_card = folder_card.child(div().w_full().h(1.0).bg(border_subtle()));
            }
            let count = tracks.iter().filter(|t| Path::new(&t.path).starts_with(Path::new(folder))).count();
            let rm_lit = hover(ui, rm_id);
            folder_card = folder_card.child(
                row()
                    .w_full()
                    .px(16.0)
                    .py(12.0)
                    .gap(12.0)
                    .align_center()
                    .child(
                        row()
                            .size(34.0, 34.0)
                            .radius(17.0)
                            .center()
                            .no_shrink()
                            .bg(surface_hover())
                            .child(icon("folder", 15.0, text_color())),
                    )
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(text(folder_display_name(folder), bold(13.5, text_color()).lines(1)))
                            .child(text(format!("{folder} · {}", crate::i18n::song_count(count)), font(11.5, text_secondary()).lines(1))),
                    )
                    .child(
                        row()
                            .id(rm_id)
                            .px(13.0)
                            .h(30.0)
                            .radius(15.0)
                            .center()
                            .no_shrink()
                            .bg(Color::rgba(0.95, 0.35, 0.35, 0.14 + 0.10 * rm_lit))
                            .child(text("Remove", bold(12.0, Color::rgba(1.0, 0.62, 0.62, 1.0)))),
                    ),
            );
        }
    }

    let mut out = col()
        .w_full()
        .gap(16.0)
        .child(
            row()
                .w_full()
                .wrap()
                .gap(10.0)
                .child(pill(ui, id("local-folders-add"), "folder", "Add folder", true))
                .child(pill(ui, id("local-folders-files"), "music", "Import songs", false))
                .child(pill(ui, id("local-folders-scan"), "search", "Scan whole OS", false))
                .child(pill(ui, id("local-folders-rescan"), "update", "Rescan", false)),
        )
        .child(text("Watched folders", display(18.0, text_color()).tracking(-0.02)).margin(6.0, 0.0, 0.0, 2.0))
        .child(folder_card);

    if !files.is_empty() {
        let mut files_card = col().w_full().radius(14.0).bg(surface()).stroke(1.0, border_subtle()).clip();
        for (i, file) in files.iter().enumerate() {
            let rm_id = id_at("local-rm-file", i);
            if ui.clicked(rm_id) {
                *action = LocalAction::RemoveFile(file.clone());
            }
            if i > 0 {
                files_card = files_card.child(div().w_full().h(1.0).bg(border_subtle()));
            }
            let rm_lit = hover(ui, rm_id);
            files_card = files_card.child(
                row()
                    .w_full()
                    .px(16.0)
                    .py(12.0)
                    .gap(12.0)
                    .align_center()
                    .child(
                        row()
                            .size(34.0, 34.0)
                            .radius(17.0)
                            .center()
                            .no_shrink()
                            .bg(surface_hover())
                            .child(icon("music", 15.0, text_color())),
                    )
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(text(folder_display_name(file), bold(13.5, text_color()).lines(1)))
                            .child(text(file.clone(), font(11.5, text_secondary()).lines(1))),
                    )
                    .child(
                        row()
                            .id(rm_id)
                            .px(13.0)
                            .h(30.0)
                            .radius(15.0)
                            .center()
                            .no_shrink()
                            .bg(Color::rgba(0.95, 0.35, 0.35, 0.14 + 0.10 * rm_lit))
                            .child(text("Remove", bold(12.0, Color::rgba(1.0, 0.62, 0.62, 1.0)))),
                    ),
            );
        }
        out = out
            .child(text("Imported files", display(18.0, text_color()).tracking(-0.02)).margin(10.0, 0.0, 0.0, 2.0))
            .child(files_card);
    }

    out
}

fn back_pill<'a>(ui: &mut Ui, label: &'static str) -> El<'a> {
    let me = id("local-sub-back");
    let lit = hover(ui, me);
    row()
        .id(me)
        .self_start()
        .h(32.0)
        .px(12.0)
        .gap(6.0)
        .radius(16.0)
        .align_center()
        .bg(surface().lerp(surface_hover(), lit))
        .stroke(1.0, border_subtle())
        .child(icon("arrowLeft", 13.0, text_color()))
        .child(text(label, bold(13.0, text_color())))
}

fn detail_actions<'a>(ui: &mut Ui, sounding: bool, shuffle: bool) -> El<'a> {
    row()
        .gap(8.0)
        .align_center()
        .child(play_pause_pill(ui, id("local-detail-play"), sounding, "Play", 34.0))
        .child(shuffle_pill(ui, id("local-detail-shuffle"), shuffle, 34.0))
}

fn detail_sticky_bar<'a>(ui: &mut Ui, opts: StickyBarOpts<'_>) -> El<'a> {
    let StickyBarOpts { back_label, title, sounding, shuffle, alpha, frame, glass } = opts;
    let interactive = alpha >= 0.35;
    let sback_id = id("local-sticky-back");
    let lit = if interactive { hover(ui, sback_id) } else { 0.0 };
    let press = if interactive { bounce(ui, sback_id, 1.0, 0.94) } else { 1.0 };
    let mut sback = row()
        .h(30.0)
        .px(10.0)
        .gap(5.0)
        .no_shrink()
        .radius(15.0)
        .align_center()
        .bg(surface().lerp(surface_hover(), lit))
        .stroke(1.0, border_subtle())
        .scale(press)
        .child(icon("arrowLeft", 12.5, text_color()))
        .child(text(back_label, bold(12.5, text_color())));
    if interactive {
        sback = sback.id(sback_id);
    }
    let splay = play_pause_pill_interactive(ui, interactive.then(|| id("local-sticky-detail-play")), sounding, "Play", 30.0);
    let sshuffle = shuffle_pill_interactive(ui, interactive.then(|| id("local-sticky-detail-shuffle")), shuffle, 30.0);
    let mut bg = div()
        .absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .bg(if glass { glass_tint() } else { panel() })
        .opacity(alpha);
    if glass {
        bg = bg.glass(GLASS_BLUR, GLASS_SATURATION);
    }
    col()
        .absolute(Some(0.0), Some(0.0), None, Some(0.0))
        .w_full()
        .pad(frame.lift, 0.0, 0.0, 0.0)
        .child(bg)
        .child(
            row()
                .w_full()
                .h(44.0)
                .gap(10.0)
                .align_center()
                .pad(4.0, frame.sticky_right, 8.0, frame.content_x)
                .opacity(alpha)
                .offset(0.0, (1.0 - alpha) * 8.0)
                .child(sback)
                .child(text(title.to_string(), bold(15.0, text_color()).lines(1)).grow(1.0).min_w(0.0))
                .child(splay)
                .child(sshuffle),
        )
        .child(div().w_full().h(1.0).no_shrink().bg(border_subtle()).opacity(alpha))
}

fn matches_query(track: &LocalTrack, q: &str) -> bool {
    if q.is_empty() {
        return true;
    }
    track.title.to_ascii_lowercase().contains(q)
        || track.artist.to_ascii_lowercase().contains(q)
        || track.album.to_ascii_lowercase().contains(q)
        || track.format.to_ascii_lowercase().contains(q)
        || track.path.to_ascii_lowercase().contains(q)
}

fn album_label(t: &LocalTrack) -> &str {
    if t.album.trim().is_empty() { crate::i18n::tr_str("Singles & Unknown Album") } else { t.album.as_str() }
}

fn artist_label(t: &LocalTrack) -> &str {
    if t.artist.trim().is_empty() { crate::i18n::tr_str("Unknown Artist") } else { t.artist.as_str() }
}

fn folder_display_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(path)
        .to_string()
}

fn parent_folder_name(path: &str) -> String {
    Path::new(path)
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|s| s.to_str())
        .unwrap_or("Local file")
        .to_string()
}

fn count_label(n: usize, singular: &str, plural: &str) -> String {
    let words = if n == 1 { format!("1 {singular}") } else { format!("{n} {plural}") };
    crate::i18n::tr(words.into()).into_owned()
}

fn format_duration(secs: i64) -> String {
    if secs <= 0 {
        return "—".to_string();
    }
    let m = secs / 60;
    let s = secs % 60;
    format!("{m}:{s:02}")
}
