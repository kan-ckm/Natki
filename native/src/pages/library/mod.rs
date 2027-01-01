// the library tab, the phone's and the tv's together, filter chips, a listening stats card, category cards with covers peeking out, pinned playlists and the chosen list, with covers picked per playlist

use super::artwork::{self, Art, CoverChoice, CoverStyle, Shape};
use super::filter_bar::{self, ListTools, SongSort, SortMenuPlace};
use super::shelves::Frame;
use super::{
    play_pause_pill, play_pause_pill_interactive, shuffle_pill, shuffle_pill_interactive,
    sticky_expanding_height, sticky_glass_layers, sticky_progress, tab_sticky_thresholds, Covers, DragOverlayArgs, Opened,
    PagePlayback, STICKY_COMPACT_H, STICKY_HEADER_H, STICKY_SUB_PAD_BOTTOM, STICKY_SUB_PAD_TOP,
    STICKY_TAB_PAD_BOTTOM, STICKY_TAB_PAD_TOP,
};
use crate::backend::{Backend, CollectionId, PlaylistEdit, LOCAL_LIKED_ID};
use crate::gfx::{Color, Rect};
use crate::theme::{bold, display, font, mono, accent, accent_ink, border_glass, border_subtle, GLASS_BLUR, GLASS_SATURATION, glass_tint, HOVER, panel, pill_active, surface, surface_hover, text_color, text_secondary, text_tertiary};
use crate::ui::{col, div, droplet, hover_droplet, icon, id, id_at, image, row, sub, text, text_raw, Curve, DropletStyle, El, HoldReorderOpts, Reorder, Spring, Ui};
use crate::widgets::{bounce, filter_capsule, hover};
use natki_core::library::{ArtistRelease, FollowedArtist, LibrarySnapshot, PlaylistSource, PlaylistSummary, SavedCollection, SavedCollectionKind};
use natki_core::sources::{RemoteAccountSummary, RemoteBrowseResult};
use natki_core::youtube::models::{AlbumItem, ArtistItem, ArtistRef, PlaylistItem, SongItem, YTItem};
use natki_core::youtube::search::fold_phrase;
use std::collections::{HashMap, HashSet};

mod filters;
mod picker;
mod servers;
mod songs;
mod tabs;
#[cfg(test)]
mod tests;
mod tiles;

use filters::*;
use picker::*;
use songs::*;
use tabs::*;
use tiles::*;
pub(crate) use tiles::{playlist_item, saved_item};

// compact bento tile measurements
const TILE_W: f32 = 152.0;
const TILE_PAD: f32 = 6.0;
const ART_SIZE: f32 = TILE_W - TILE_PAD * 2.0;
const ART_RADIUS: f32 = 10.0;
const TILE_GAP: f32 = 12.0;

// cover picker popover measurements and dark panel colours
const PICKER_PAD: f32 = 14.0;
const PREVIEW_GAP: f32 = 10.0;
const PREVIEW_SIZE: f32 = 134.0;
const PICKER_W: f32 = PICKER_PAD * 2.0 + PREVIEW_SIZE * 2.0 + PREVIEW_GAP;
const PICKER_ROW_H: f32 = 40.0;
const PICKER_EST_H: f32 = 456.0;
const SORT_MENU_W: f32 = 188.0;
const SONG_SORT_MENU_W: f32 = 196.0;

// liked-songs drag-and-drop reorder constants
const LIKED_ROW_H: f32 = 48.0;
const LIKED_STRIDE: f32 = 50.0;
const LIKED_MAX: usize = 500;
const LIKED_POCKET_EXPAND: f32 = 12.0;
const LIKED_LIFTED: Color = Color::hex(0x2a2a2e);
const LIKED_GRIP_W: f32 = 28.0;
const POCKET_STIFFNESS: f32 = 520.0;
const POCKET_DAMPING_RATIO: f32 = 0.85;
const AUTO_SCROLL_EDGE: f32 = 64.0;
const AUTO_SCROLL_SPEED: f32 = 440.0;

#[derive(Clone, Copy, Default)]
struct LikedPocketAnim {
    spring: Spring,
    was_dragging: bool,
}

// turns a stored playlist cover value into a drawn style or a picked file path
pub fn parse_cover_choice(raw: Option<&str>) -> Option<CoverChoice> {
    let value = raw?.trim();
    if value.is_empty() {
        return None;
    }
    match CoverStyle::from_key(value) {
        Some(style) => Some(CoverChoice::Generated(style)),
        None => Some(CoverChoice::Picked(value.to_string())),
    }
}

// what clicking inside the library page asked the shell to do
#[derive(Clone, Debug)]
pub enum LibraryAction {
    None,
    Open(Opened),
    OpenArtist { id: String, name: String },
    OpenArtistRelease { artist_id: String, opened: Opened },
    ToggleFollowArtist { id: String, name: String, thumbnail: Option<String> },
    CheckArtistReleases,
    MarkAllReleasesSeen,
    OpenPicker(String),
    OpenSavedPicker {
        id: String,
        kind: SavedCollectionKind,
        tile_prefix: &'static str,
        more_prefix: &'static str,
        anchor_index: usize,
    },
    ClosePicker,
    SetCover { playlist_id: String, cover: Option<String> },
    PickPicture { playlist_id: String },
    Filter(usize),
    Play(Vec<SongItem>, usize),
    Shuffle(Vec<SongItem>),
    TogglePlay,
    ToggleShuffle,
    // a right click on a song or a playlist, for its sheet
    Menu(YTItem),
    // the new playlist tile, which opens the playlist sheet
    NewPlaylist,
    DownloadAllLibrary,
    DownloadSongs(Vec<SongItem>),
    CancelDownloads,
    TogglePin(String),
    Delete(String),
    Restore(String),
    RemoveSaved { id: String, kind: SavedCollectionKind },
    OpenMediaServers,
    BrowseRemote { account_id: String, query: String },
    HandoffDrag(SongItem, (f32, f32)),
    MultiSelect { songs: Vec<SongItem>, index: usize, cmd: bool, shift: bool },
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum PickerTarget {
    Playlist { id: String },
    Saved {
        id: String,
        kind: SavedCollectionKind,
        tile_prefix: &'static str,
        more_prefix: &'static str,
        anchor_index: usize,
    },
}

struct PickerItem<'a> {
    id: &'a str,
    title: &'a str,
    top_art: Option<&'a str>,
    is_pinned: bool,
    saved_kind: Option<SavedCollectionKind>,
    anchor_more: crate::ui::Id,
    anchor_tile: crate::ui::Id,
}

// the chips along the top, with named indices so shortcuts never drift
pub const FILTER_ALL: usize = 0;
pub const FILTER_PLAYLISTS: usize = 1;
pub const FILTER_ARTISTS: usize = 2;
pub const FILTER_LIKED: usize = 3;
pub const FILTER_DOWNLOADED: usize = 4;
pub const FILTER_HISTORY: usize = 5;
pub const FILTER_DEVICES: usize = 6;
pub const FILTER_SERVERS: usize = 7;
pub const FILTERS: [&str; 8] = ["All", "Playlists", "Artists", "Liked", "Downloaded", "History", "From devices", "Servers"];


#[derive(Default)]
pub struct LibraryPage {
    snapshot: Option<LibrarySnapshot>,
    offline_songs: Vec<SongItem>,
    smart_offline_ids: HashSet<String>,
    // parsed once whenever a snapshot lands so every frame borrows from self with no allocation
    choices: Vec<Option<CoverChoice>>,
    device_choices: Vec<Option<CoverChoice>>,
    deleted_choices: Vec<Option<CoverChoice>>,
    saved_choices: Vec<Option<CoverChoice>>,
    picker: Option<PickerTarget>,
    filter: usize,
    playlists: ListTools<PlaylistFilter, PlaylistSort>,
    artists: ListTools<ArtistFilter, ArtistSort>,
    liked: ListTools<LikedSongFilter, SongSort>,
    offline: ListTools<OfflineSongFilter, SongSort>,
    history_query: String,
    remote_accounts: Vec<RemoteAccountSummary>,
    remote_active: Option<String>,
    remote_query: String,
    remote_loading: bool,
    remote_data: Option<Result<RemoteBrowseResult, String>>,
    // a delete/remove waiting for its second press
    delete_armed: Option<String>,
}

pub struct LibraryViewArgs<'a> {
    pub frame: &'a Frame,
    pub area: Rect,
    pub liked_drag: &'a Reorder,
    pub offline_ids: &'a HashSet<String>,
    pub offline_active: &'a HashMap<String, f32>,
    pub release_check_busy: bool,
    pub playback: PagePlayback<'a>,
    pub animations: bool,
    pub glass: bool,
}

struct SavedTileSpec<'a> {
    saved: &'a SavedCollection,
    index: usize,
    id_prefix: &'static str,
    more_prefix: &'static str,
}

struct SavedTileRender<'a> {
    spec: SavedTileSpec<'a>,
    choice: Option<&'a CoverChoice>,
    picker_here: bool,
}

struct SongListOpts<'a> {
    max: usize,
    width: f32,
    key: &'static str,
    more_key: &'static str,
    smart_ids: Option<&'a HashSet<String>>,
}

struct LikedListOpts<'a> {
    max: usize,
    width: f32,
    drag: &'a Reorder,
    animations: bool,
}

struct PlaylistTileArgs<'a> {
    playlist: &'a PlaylistSummary,
    choice: Option<&'a CoverChoice>,
    index: usize,
    picker_here: bool,
}

struct CoverPickerArgs<'a> {
    frame: &'a Frame,
    item: PickerItem<'a>,
    choice: Option<&'a CoverChoice>,
    open: f32,
    delete_armed: bool,
}

impl LibraryPage {
    pub fn new() -> Self {
        Self::default()
    }

    // replaces the shown library when a fresh snapshot arrives from the backend
    pub fn accept(&mut self, snapshot: LibrarySnapshot) {
        self.choices = snapshot.playlists.iter().map(|p| parse_cover_choice(p.cover.as_deref())).collect();
        let choices = |lists: &[PlaylistSummary]| lists.iter().map(|p| parse_cover_choice(p.cover.as_deref())).collect();
        self.device_choices = choices(&snapshot.device_playlists);
        self.deleted_choices = choices(&snapshot.deleted_playlists);
        self.saved_choices = snapshot.saved_collections.iter().map(|c| parse_cover_choice(c.custom_cover.as_deref())).collect();
        let still_exists = match &self.picker {
            Some(PickerTarget::Playlist { id }) => snapshot.playlists.iter().any(|p| &p.id == id),
            Some(PickerTarget::Saved { id, kind, .. }) => snapshot.saved_collections.iter().any(|c| c.kind == *kind && &c.id == id),
            None => true,
        };
        if !still_exists {
            self.picker = None;
            self.delete_armed = None;
        }
        self.snapshot = Some(snapshot);
    }

    pub fn set_offline_songs(&mut self, songs: Vec<SongItem>, smart_ids: HashSet<String>) {
        self.offline_songs = songs;
        self.smart_offline_ids = smart_ids;
    }

    pub fn set_remote_accounts(&mut self, accounts: Vec<RemoteAccountSummary>) {
        let keep = self
            .remote_active
            .as_ref()
            .is_some_and(|id| accounts.iter().any(|a| &a.account.id == id && a.account.enabled));
        if !keep {
            self.remote_active = accounts
                .iter()
                .find(|a| a.account.enabled)
                .map(|a| a.account.id.clone());
            self.remote_data = None;
            self.remote_loading = false;
        }
        self.remote_accounts = accounts;
    }

    pub fn accept_remote_browse(&mut self, account_id: String, query: String, result: Result<RemoteBrowseResult, String>) {
        if self.remote_active.as_deref() == Some(account_id.as_str()) && self.remote_query == query {
            self.remote_loading = false;
            self.remote_data = Some(result);
        }
    }

    pub fn open_remote_server(&mut self, account_id: &str, backend: &Backend) {
        self.browse_remote_server(account_id, String::new(), backend);
    }

    pub fn browse_remote_server(&mut self, account_id: &str, query: String, backend: &Backend) {
        self.filter = FILTER_SERVERS;
        self.remote_active = Some(account_id.to_string());
        self.remote_query = query.clone();
        self.remote_loading = true;
        self.remote_data = None;
        backend.remote_browse(account_id.to_string(), query);
    }

    pub fn snapshot(&self) -> Option<&LibrarySnapshot> {
        self.snapshot.as_ref()
    }

    pub fn filter(&self) -> usize {
        self.filter
    }

    pub fn set_filter(&mut self, filter: usize) {
        self.filter = filter.min(FILTERS.len() - 1);
    }

    pub fn picker_open(&self) -> bool {
        self.picker.is_some()
    }

    pub fn close_picker(&mut self) {
        self.picker = None;
        self.delete_armed = None;
    }

    // applies a library action, sending cover updates to the backend and handing back any playlist to open
    pub fn handle(&mut self, action: LibraryAction, backend: &Backend) -> Option<Opened> {
        match action {
            LibraryAction::None => None,
            LibraryAction::Open(opened) => {
                self.close_picker();
                Some(opened)
            }
            LibraryAction::OpenPicker(id) => {
                let same = matches!(&self.picker, Some(PickerTarget::Playlist { id: cur }) if cur == &id);
                self.delete_armed = None;
                self.picker = (!same).then_some(PickerTarget::Playlist { id });
                None
            }
            LibraryAction::OpenSavedPicker { id, kind, tile_prefix, more_prefix, anchor_index } => {
                let same = matches!(
                    &self.picker,
                    Some(PickerTarget::Saved { id: cur, kind: cur_kind, .. }) if cur == &id && cur_kind == &kind
                );
                self.delete_armed = None;
                self.picker = (!same).then_some(PickerTarget::Saved { id, kind, tile_prefix, more_prefix, anchor_index });
                None
            }
            LibraryAction::ClosePicker => {
                self.close_picker();
                None
            }
            LibraryAction::SetCover { playlist_id, cover } => {
                self.close_picker();
                backend.set_playlist_cover(playlist_id, cover);
                None
            }
            LibraryAction::PickPicture { playlist_id } => {
                self.close_picker();
                backend.pick_playlist_cover(playlist_id);
                None
            }
            LibraryAction::Filter(i) => {
                self.filter = i.min(FILTERS.len() - 1);
                if self.filter == FILTER_SERVERS && self.remote_data.is_none() && !self.remote_loading {
                    if let Some(acc_id) = self.remote_active.clone() {
                        self.remote_loading = true;
                        backend.remote_browse(acc_id, self.remote_query.clone());
                    }
                }
                None
            }
            LibraryAction::ToggleFollowArtist { id, name, thumbnail } => {
                backend.playlist(PlaylistEdit::ToggleFollowArtist {
                    id,
                    name,
                    thumbnail,
                    subscribers: None,
                });
                None
            }
            LibraryAction::CheckArtistReleases => {
                backend.check_artist_releases();
                None
            }
            LibraryAction::MarkAllReleasesSeen => {
                backend.playlist(PlaylistEdit::MarkAllReleasesSeen);
                None
            }
            LibraryAction::TogglePin(id) => {
                self.close_picker();
                backend.playlist(PlaylistEdit::TogglePin(id));
                None
            }
            LibraryAction::Delete(id) => {
                if self.delete_armed.as_deref() == Some(id.as_str()) {
                    self.close_picker();
                    backend.playlist(PlaylistEdit::Delete { id, everywhere: false });
                } else {
                    self.delete_armed = Some(id);
                }
                None
            }
            LibraryAction::Restore(id) => {
                backend.playlist(PlaylistEdit::Restore(id));
                None
            }
            LibraryAction::RemoveSaved { id, kind } => {
                if self.delete_armed.as_deref() == Some(id.as_str()) {
                    self.close_picker();
                    backend.playlist(PlaylistEdit::RemoveSavedCollection { id, kind });
                } else {
                    self.delete_armed = Some(id);
                }
                None
            }
            // playing and the song menu are the shell's to do
            // the shell answers these itself
            LibraryAction::Play(..)
            | LibraryAction::Shuffle(..)
            | LibraryAction::TogglePlay
            | LibraryAction::ToggleShuffle
            | LibraryAction::OpenArtist { .. }
            | LibraryAction::OpenArtistRelease { .. }
            | LibraryAction::Menu(_)
            | LibraryAction::NewPlaylist
            | LibraryAction::DownloadAllLibrary
            | LibraryAction::DownloadSongs(_)
            | LibraryAction::CancelDownloads
            | LibraryAction::OpenMediaServers
            | LibraryAction::BrowseRemote { .. }
            | LibraryAction::HandoffDrag(..)
            | LibraryAction::MultiSelect { .. } => None,
        }
    }

    // reads hold-or-grip drag for Liked Songs tab and moves the song immediately on drop
    pub fn reorder_liked(&mut self, ui: &mut Ui) -> (Reorder, Option<(String, String)>) {
        if self.filter != FILTER_LIKED || self.picker.is_some() || self.liked.sort.menu_open || !self.liked.is_default() {
            return (Reorder::default(), None);
        }
        let count = self.snapshot.as_ref().map_or(0, |s| s.liked_songs.len().min(LIKED_MAX));
        if count == 0 {
            return (Reorder::default(), None);
        }
        let list_id = id("library");
        let opts = HoldReorderOpts::default();
        let drag = ui.reorder_hold(list_id, count, LIKED_STRIDE, opts, |i| id_at("lib-liked-grip", i), |i| id_at("lib-liked-row", i));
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
        let Some(snap) = self.snapshot.as_mut() else { return (drag, None) };
        if from >= snap.liked_songs.len() || to >= snap.liked_songs.len() {
            return (drag, None);
        }
        let moved = (snap.liked_songs[from].id.clone(), snap.liked_songs[to].id.clone());
        let song = snap.liked_songs.remove(from);
        snap.liked_songs.insert(to, song);
        if from < snap.liked_ids.len() && to < snap.liked_ids.len() {
            let sid = snap.liked_ids.remove(from);
            snap.liked_ids.insert(to, sid);
        }
        (drag, Some(moved))
    }

    pub fn view<'a>(
        &'a mut self,
        ui: &mut Ui,
        covers: &mut Covers<'_>,
        args: LibraryViewArgs<'a>,
    ) -> (El<'a>, LibraryAction) {
        let LibraryViewArgs { frame, area, liked_drag, offline_ids, offline_active, release_check_busy, playback, animations, glass } = args;
        let downloading_count = offline_active.len();
        let mut out = TabOut { action: LibraryAction::None, search: None, sticky_bar: None, sticky_controls: None };
        for i in 0..FILTERS.len() {
            if ui.clicked(id_at("lib-chip", i)) {
                out.action = LibraryAction::Filter(i);
            }
        }
        if ui.clicked(id("lib-new")) || ui.clicked(id("lib-new-header")) {
            out.action = LibraryAction::NewPlaylist;
        }
        if ui.clicked(id("lib-download-all")) {
            out.action = if downloading_count > 0 { LibraryAction::CancelDownloads } else { LibraryAction::DownloadAllLibrary };
        }
        // the search fields are the one thing here that types, so they go before the page borrows the rest
        let chips = self.listen_tools(ui, offline_ids, release_check_busy, &mut out);

        let toolbar_h = remembered_height(ui, "lib-toolbar-box", "lib-toolbar-h", 30.0, 38.0);
        let bar_h = remembered_height(ui, "lib-pl-bar-box", "lib-pl-bar-h", 28.0, 34.0);
        let scroll_y = ui.scroll_offset(id("library"));
        let (tab_threshold, sub_bar_threshold) = tab_sticky_thresholds(frame.top - frame.lift);
        let reveal_span = tab_threshold.min(56.0);
        let reveal_t = sticky_progress(scroll_y, (tab_threshold - reveal_span).max(0.0), reveal_span, animations);
        let toolbar_sticky = scroll_y >= tab_threshold;
        let tab_bg_t = if toolbar_sticky { sticky_progress(scroll_y, tab_threshold, 28.0, animations) } else { 0.0 };
        let sub_bar_tab = self.filter == FILTER_PLAYLISTS || (self.filter == FILTER_ARTISTS && out.search.is_some());
        let sub_bar_sticky = sub_bar_tab && scroll_y >= sub_bar_threshold;
        let sub_bg_t = if sub_bar_sticky { sticky_progress(scroll_y, sub_bar_threshold, 28.0, animations) } else { 0.0 };

        let this: &'a Self = self;
        let mut page = col().scroll_y(id("library")).w_full().h_full().pad(frame.top, frame.gutter, frame.bottom, frame.content_x);
        let subtitle = match &this.snapshot {
            None => "Loading your library…".to_string(),
            Some(snap) => library_summary(snap),
        };
        let header_row = col()
            .w_full()
            .h(STICKY_HEADER_H)
            .no_shrink()
            .gap(4.0)
            .child(text_raw(crate::i18n::tr_str("Library"), display(28.0, text_color())))
            .child(text_raw(subtitle.clone(), mono(11.0, text_tertiary()).lines(1)));
        let toolbar = row()
            .w_full()
            .wrap()
            .justify_between()
            .align_center()
            .gap(10.0)
            .child(filter_capsule(ui, "lib-chip", &FILTERS, this.filter))
            .child(header_actions(ui, downloading_count));
        let (page_toolbar, sticky_toolbar) = if toolbar_sticky {
            (div().w_full().h(toolbar_h).no_shrink().margin(16.0, 0.0, 0.0, 0.0), Some(toolbar))
        } else {
            (div().sensor(id("lib-toolbar-box")).w_full().margin(16.0, 0.0, 0.0, 0.0).child(toolbar), None)
        };
        page = page.child(header_row).child(page_toolbar);
        let Some(snap) = &this.snapshot else {
            return (div().w_full().h_full().child(page.child(skeleton_grid())), out.action);
        };
        let width = frame.width - frame.content_x - frame.gutter;
        let cx = TabCx {
            snap,
            width,
            liked_drag,
            offline_ids,
            offline_active,
            downloading_count,
            release_check_busy,
            playback,
            animations,
            interactive_compact: reveal_t >= 0.35,
            chips,
            stuck_bar_h: sub_bar_sticky.then_some(bar_h),
        };
        page = match this.filter {
            FILTER_ALL => this.all_tab(ui, covers, &cx, page, &mut out),
            FILTER_PLAYLISTS => this.playlists_tab(ui, covers, &cx, page, &mut out),
            FILTER_ARTISTS => this.artists_tab(ui, covers, &cx, page, &mut out),
            FILTER_LIKED => this.liked_tab(ui, covers, &cx, page, &mut out),
            FILTER_DOWNLOADED => this.downloads_tab(ui, covers, &cx, page, &mut out),
            FILTER_HISTORY => this.history_tab(ui, covers, &cx, page, &mut out),
            FILTER_SERVERS => this.servers_tab(ui, covers, &cx, page, &mut out),
            _ => this.devices_tab(ui, covers, &cx, page, &mut out),
        };
        let TabOut { mut action, sticky_bar, sticky_controls, .. } = out;

        let liked_drag_overlay = if this.filter == FILTER_LIKED && this.liked.is_default() {
            build_liked_drag_overlay(ui, covers, &snap.liked_songs, DragOverlayArgs { frame, area, width, drag: liked_drag, animations, glass })
        } else {
            ui.memory::<LikedPocketAnim>(id("lib-liked-pocket-y")).was_dragging = false;
            None
        };

        let place = |tab: usize, width: f32, left: f32| SortMenuPlace {
            shown: this.filter == tab,
            width,
            area,
            fallback_pos: (frame.top + 140.0, left),
            animations,
            glass,
        };
        let right = |width: f32| (area.w - frame.gutter - width).max(8.0);
        let playlists_left = (frame.content_x + 220.0).min((area.w - SORT_MENU_W - 8.0).max(8.0));
        let sort_menus = [
            this.playlists.sort.menu(ui, id("lib-pl-sort"), &PlaylistSort::ALL, PlaylistSort::label, place(FILTER_PLAYLISTS, SORT_MENU_W, playlists_left)),
            this.artists.sort.menu(ui, id("lib-ar-sort"), &ArtistSort::ALL, ArtistSort::label, place(FILTER_ARTISTS, SORT_MENU_W, right(SORT_MENU_W))),
            this.liked.sort.menu(ui, id("lib-liked-sort"), &SongSort::ALL, SongSort::label, place(FILTER_LIKED, SONG_SORT_MENU_W, right(SONG_SORT_MENU_W))),
            this.offline.sort.menu(ui, id("lib-off-sort"), &SongSort::ALL, offline_sort_label, place(FILTER_DOWNLOADED, SONG_SORT_MENU_W, right(SONG_SORT_MENU_W))),
        ];

        let sticky_overlay = (reveal_t > 0.005).then(|| {
            let (cp_play, cp_shuf) = match sticky_controls {
                Some((p, s)) => (Some(p), Some(s)),
                None => (None, None),
            };
            let compact_row = row()
                .w_full()
                .h(STICKY_COMPACT_H)
                .no_shrink()
                .gap(10.0)
                .align_center()
                .pad(7.0, frame.sticky_right, 7.0, frame.content_x)
                .opacity(reveal_t)
                .offset(0.0, (1.0 - reveal_t) * 8.0)
                .child(text("Library", bold(15.0, text_color()).lines(1)).no_shrink())
                .child(text(subtitle, font(12.0, text_secondary()).lines(1)).grow(1.0).min_w(0.0))
                .child_opt(cp_play)
                .child_opt(cp_shuf);

            let tab_section = sticky_toolbar.map(|tb| {
                tb.no_shrink().pad(STICKY_TAB_PAD_TOP, frame.gutter, STICKY_TAB_PAD_BOTTOM, frame.content_x)
            });

            let pl_section = sticky_bar.map(|pb| {
                pb.no_shrink().pad(STICKY_SUB_PAD_TOP, frame.gutter, STICKY_SUB_PAD_BOTTOM, frame.content_x)
            });

            // ONE unified glass surface across all docked sticky rows eliminates the horizontal blur seam
            let expanding_h = sticky_expanding_height(
                frame.lift + STICKY_COMPACT_H,
                &[
                    (toolbar_sticky, toolbar_h + STICKY_TAB_PAD_TOP + STICKY_TAB_PAD_BOTTOM, tab_bg_t),
                    (sub_bar_sticky, bar_h + STICKY_SUB_PAD_TOP + STICKY_SUB_PAD_BOTTOM, sub_bg_t),
                ],
            );
            let (sticky_bg, sticky_line) = sticky_glass_layers(glass, reveal_t, expanding_h);

            col()
                .absolute(Some(0.0), Some(0.0), None, Some(0.0))
                .w_full()
                .pad(frame.lift, 0.0, 0.0, 0.0)
                .child(sticky_bg)
                .child(compact_row)
                .child_opt(tab_section)
                .child_opt(pl_section)
                .child(sticky_line)
        });

        let active = this.active_picker();
        let open = ui.flag(id("cover-picker-open"), active.is_some(), 0.2);
        let armed = this.delete_armed.as_deref();
        let overlay = active.map(|(item, choice)| {
            let is_armed = armed == Some(item.id);
            cover_picker(ui, covers, CoverPickerArgs { frame, item, choice, open: open.max(0.01), delete_armed: is_armed }, &mut action)
        });
        (
            div()
                .w_full()
                .h_full()
                .clip()
                .child(page)
                .child_opt(sticky_overlay)
                .child_opt(liked_drag_overlay)
                .children(sort_menus.into_iter().flatten())
                .child_opt(overlay),
            action,
        )
    }

    // reads the search field, chips and order of the tab that's open, and hands back the chips it offers
    fn listen_tools(&mut self, ui: &mut Ui, offline_ids: &HashSet<String>, release_check_busy: bool, out: &mut TabOut<'_>) -> Chips {
        for (tab, open) in [
            (FILTER_PLAYLISTS, &mut self.playlists.sort.menu_open),
            (FILTER_ARTISTS, &mut self.artists.sort.menu_open),
            (FILTER_LIKED, &mut self.liked.sort.menu_open),
            (FILTER_DOWNLOADED, &mut self.offline.sort.menu_open),
        ] {
            *open &= tab == self.filter;
        }
        let mut chips = Chips::default();
        let snap = self.snapshot.as_ref();
        match self.filter {
            FILTER_PLAYLISTS => {
                chips.playlists = playlist_chips(snap);
                let tools = &mut self.playlists;
                tools.listen_chips(ui, "lib-pl-filter", &chips.playlists);
                tools.sort.listen(ui, id("lib-pl-sort"), &PlaylistSort::ALL);
                if ui.clicked(id("lib-pl-empty-reset")) {
                    *tools = ListTools::default();
                }
                out.search = Some(filter_bar::search_field(ui, id("lib-pl-search"), &mut tools.query, "Filter playlists...", 210.0));
            }
            FILTER_ARTISTS => {
                let tools = &mut self.artists;
                let Some(followed) = snap.map(|s| &s.followed_artists).filter(|a| !a.is_empty()) else {
                    tools.sort.menu_open = false;
                    return chips;
                };
                chips.artists.push(ArtistFilter::All);
                if followed.iter().any(|a| a.is_pinned) {
                    chips.artists.push(ArtistFilter::Pinned);
                }
                tools.listen_chips(ui, "lib-ar-filter", &chips.artists);
                tools.sort.listen(ui, id("lib-ar-sort"), &ArtistSort::ALL);
                if ui.clicked(id("lib-ar-empty-reset")) {
                    *tools = ListTools::default();
                }
                if ui.clicked(id("lib-ar-check")) && !release_check_busy {
                    out.action = LibraryAction::CheckArtistReleases;
                }
                if ui.clicked(id("lib-ar-mark-read")) {
                    out.action = LibraryAction::MarkAllReleasesSeen;
                }
                out.search = Some(filter_bar::search_field(ui, id("lib-ar-search"), &mut tools.query, "Filter artists...", 210.0));
            }
            FILTER_LIKED => {
                let songs = snap.map_or(&[][..], |s| &s.liked_songs);
                if songs.len() > 1 {
                    let downloadable = songs.iter().filter(|t| t.source.is_none()).count();
                    let downloaded = songs.iter().filter(|t| t.source.is_none() && offline_ids.contains(&t.id)).count();
                    chips.liked.push(LikedSongFilter::All);
                    if downloadable > 0 {
                        chips.liked.push(LikedSongFilter::Downloaded);
                        if downloaded > 0 && downloaded < downloadable {
                            chips.liked.push(LikedSongFilter::NotDownloaded);
                        }
                    }
                    let tools = &mut self.liked;
                    tools.listen_chips(ui, "lib-liked-filter-chip", &chips.liked);
                    tools.sort.listen(ui, id("lib-liked-sort"), &SongSort::ALL);
                    if ui.clicked(id("lib-liked-empty-reset")) {
                        *tools = ListTools::default();
                    }
                    out.search = Some(filter_bar::search_field(ui, id("lib-liked-search"), &mut tools.query, "Search liked songs...", 210.0));
                }
            }
            FILTER_DOWNLOADED if self.offline_songs.len() > 1 => {
                chips.offline.push(OfflineSongFilter::All);
                if !self.smart_offline_ids.is_empty() {
                    chips.offline.extend([OfflineSongFilter::Manual, OfflineSongFilter::Smart]);
                }
                let tools = &mut self.offline;
                tools.listen_chips(ui, "lib-off-filter-chip", &chips.offline);
                tools.sort.listen(ui, id("lib-off-sort"), &SongSort::ALL);
                if ui.clicked(id("lib-off-empty-reset")) {
                    *tools = ListTools::default();
                }
                out.search = Some(filter_bar::search_field(ui, id("lib-off-search"), &mut tools.query, "Search downloads...", 210.0));
            }
            FILTER_HISTORY if snap.is_some_and(|s| s.recent_songs.len() > 1) => {
                out.search = Some(filter_bar::search_field(ui, id("lib-hist-search"), &mut self.history_query, "Search history...", 220.0));
            }
            _ => {}
        }
        chips
    }

    fn tile<'a>(&'a self, ui: &mut Ui, covers: &mut Covers<'_>, playlist: &'a PlaylistSummary, i: usize, action: &mut LibraryAction) -> El<'a> {
        let choice = self.choices.get(i).and_then(Option::as_ref);
        let open_here = matches!(&self.picker, Some(PickerTarget::Playlist { id }) if id == &playlist.id);
        playlist_tile(ui, covers, PlaylistTileArgs { playlist, choice, index: i, picker_here: open_here }, action)
    }

    fn saved_tile<'a>(
        &'a self,
        ui: &mut Ui,
        covers: &mut Covers<'_>,
        spec: SavedTileSpec<'a>,
        action: &mut LibraryAction,
    ) -> El<'a> {
        let choice = self.saved_choices.get(spec.index).and_then(Option::as_ref);
        let open_here = matches!(
            &self.picker,
            Some(PickerTarget::Saved { id, kind, .. }) if id == &spec.saved.id && kind == &spec.saved.kind
        );
        saved_tile(ui, covers, SavedTileRender { spec, choice, picker_here: open_here }, action)
    }

    fn active_picker(&self) -> Option<(PickerItem<'_>, Option<&CoverChoice>)> {
        let snap = self.snapshot.as_ref()?;
        match self.picker.as_ref()? {
            PickerTarget::Playlist { id } => {
                let index = snap.playlists.iter().position(|p| &p.id == id)?;
                let playlist = &snap.playlists[index];
                let choice = self.choices.get(index).and_then(Option::as_ref);
                Some((
                    PickerItem {
                        id: &playlist.id,
                        title: &playlist.name,
                        top_art: playlist.covers.first().map(String::as_str),
                        is_pinned: playlist.is_pinned,
                        saved_kind: None,
                        anchor_more: id_at("lib-more", index),
                        anchor_tile: id_at("lib-playlist", index),
                    },
                    choice,
                ))
            }
            PickerTarget::Saved { id, kind, tile_prefix, more_prefix, anchor_index } => {
                let index = snap.saved_collections.iter().position(|c| c.kind == *kind && &c.id == id)?;
                let saved = &snap.saved_collections[index];
                let choice = self.saved_choices.get(index).and_then(Option::as_ref);
                Some((
                    PickerItem {
                        id: &saved.id,
                        title: &saved.title,
                        top_art: saved.cover.as_deref(),
                        is_pinned: saved.is_pinned,
                        saved_kind: Some(saved.kind),
                        anchor_more: id_at(more_prefix, *anchor_index),
                        anchor_tile: id_at(tile_prefix, *anchor_index),
                    },
                    choice,
                ))
            }
        }
    }
}

// a bar that sticks to the top leaves the room it took behind, so nothing under it jumps
fn remembered_height(ui: &mut Ui, sensor: &str, memory: &str, real: f32, least: f32) -> f32 {
    if let Some(h) = ui.rect(id(sensor)).map(|r| r.h).filter(|&h| h >= real) {
        *ui.memory::<f32>(id(memory)) = h;
    }
    (*ui.memory::<f32>(id(memory))).max(least)
}

fn header_actions<'a>(ui: &mut Ui, downloading_count: usize) -> El<'a> {
    let dl_all_id = id("lib-download-all");
    let dl_all_lit = hover(ui, dl_all_id);
    let dl_all_t = ui.active_t(dl_all_id, downloading_count > 0);
    let dl_all_press = bounce(ui, dl_all_id, 1.0, 0.96);
    let dl_all_btn = row()
        .id(dl_all_id)
        .h(38.0)
        .px(16.0)
        .gap(6.0)
        .radius(19.0)
        .align_center()
        .no_shrink()
        .bg(surface().lerp(surface_hover(), dl_all_lit).lerp(pill_active(), dl_all_t))
        .stroke(1.0, border_subtle())
        .scale(dl_all_press)
        .child(icon(if downloading_count > 0 { "close" } else { "download" }, 13.0, text_color().lerp(accent(), dl_all_t)))
        .child(text(
            if downloading_count > 0 {
                crate::i18n::tr(format!("Cancel downloads ({downloading_count})").into()).into_owned()
            } else {
                crate::i18n::tr_str("Download all").to_string()
            },
            bold(13.0, text_color()),
        ));
    let new_h_id = id("lib-new-header");
    let new_h_lit = hover(ui, new_h_id);
    let new_h_press = bounce(ui, new_h_id, 1.0, 0.96);
    let new_btn = row()
        .id(new_h_id)
        .h(38.0)
        .px(16.0)
        .gap(6.0)
        .radius(19.0)
        .align_center()
        .no_shrink()
        .bg(surface().lerp(surface_hover(), new_h_lit))
        .stroke(1.0, border_subtle())
        .scale(new_h_press)
        .child(icon("plus", 13.0, text_color()))
        .child(text("New playlist", bold(13.0, text_color())));
    row().wrap().gap(8.0).align_center().no_shrink().child(dl_all_btn).child(new_btn)
}
