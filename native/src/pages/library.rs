// the library tab, the phone's and the tv's together, filter chips, a listening stats card, category cards with covers peeking out, pinned playlists and the chosen list, with covers picked per playlist

use super::artwork::{self, Art, CoverChoice, CoverStyle, Shape};
use super::filter_bar::{self, SongSort, SortMenuSpec};
use super::shelves::Frame;
use super::{
    play_pause_pill, play_pause_pill_interactive, shuffle_pill, shuffle_pill_interactive,
    sticky_expanding_height, sticky_glass_layers, sticky_progress, tab_sticky_thresholds, Covers, Opened,
    PagePlayback, STICKY_COMPACT_H, STICKY_HEADER_H, STICKY_SUB_PAD_BOTTOM, STICKY_SUB_PAD_TOP,
    STICKY_TAB_PAD_BOTTOM, STICKY_TAB_PAD_TOP,
};
use crate::backend::{Backend, CollectionId, PlaylistEdit, LOCAL_LIKED_ID};
use crate::gfx::{Color, Rect};
use crate::theme::{bold, display, font, mono, accent, accent_ink, border_glass, border_subtle, GLASS_BLUR, GLASS_SATURATION, glass_tint, HOVER, panel, pill_active, surface, surface_hover, text_color, text_secondary, text_tertiary};
use crate::ui::{col, div, droplet, hover_droplet, icon, id, id_at, image, row, sub, text, text_raw, Curve, DropletStyle, El, HoldReorderOpts, Reorder, Spring, Ui};
use crate::widgets::{bounce, filter_capsule, hover, text_field, TextFieldOpts};
use natki_core::library::{ArtistRelease, FollowedArtist, LibrarySnapshot, PlaylistSource, PlaylistSummary, SavedCollection, SavedCollectionKind};
use natki_core::sources::{RemoteAccountSummary, RemoteBrowseResult};
use natki_core::youtube::models::{AlbumItem, ArtistItem, ArtistRef, PlaylistItem, SongItem, YTItem};
use natki_core::youtube::search::fold_phrase;
use std::collections::{HashMap, HashSet};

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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ArtistFilter {
    #[default]
    All,
    Pinned,
}

impl ArtistFilter {
    fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Pinned => "Pinned",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ArtistSort {
    #[default]
    Recent,
    Name,
    MostPlayed,
}

impl ArtistSort {
    pub const ALL: [Self; 3] = [Self::Recent, Self::Name, Self::MostPlayed];

    pub fn label(self) -> &'static str {
        match self {
            Self::Recent => "Recent",
            Self::Name => "A–Z",
            Self::MostPlayed => "Most played",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlaylistFilter {
    #[default]
    All,
    Local,
    YoutubeMusic,
    Spotify,
    AppleMusic,
    Devices,
    Pinned,
    Albums,
}

impl PlaylistFilter {
    fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Local => "Local",
            Self::YoutubeMusic => "YouTube Music",
            Self::Spotify => "Spotify",
            Self::AppleMusic => "Apple Music",
            Self::Devices => "From devices",
            Self::Pinned => "Pinned",
            Self::Albums => "Albums",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LikedSongFilter {
    #[default]
    All,
    Downloaded,
    NotDownloaded,
}

impl LikedSongFilter {
    fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Downloaded => "Downloaded",
            Self::NotDownloaded => "Not downloaded",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OfflineSongFilter {
    #[default]
    All,
    Manual,
    Smart,
}

impl OfflineSongFilter {
    fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Manual => "Manual",
            Self::Smart => "Smart",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlaylistSort {
    #[default]
    Recent,
    Name,
    MostSongs,
}

impl PlaylistSort {
    pub const ALL: [Self; 3] = [Self::Recent, Self::Name, Self::MostSongs];

    pub fn label(self) -> &'static str {
        match self {
            Self::Recent => "Recent",
            Self::Name => "A–Z",
            Self::MostSongs => "Most songs",
        }
    }
}

#[derive(Default)]
pub struct LibraryPage {
    snapshot: Option<LibrarySnapshot>,
    offline_songs: Vec<SongItem>,
    smart_offline_ids: HashSet<String>,
    // parsed once whenever a snapshot lands so every frame borrows from self with no allocation
    choices: Vec<Option<CoverChoice>>,
    device_choices: Vec<Option<CoverChoice>>,
    saved_choices: Vec<Option<CoverChoice>>,
    picker: Option<PickerTarget>,
    filter: usize,
    playlist_query: String,
    playlist_filter: PlaylistFilter,
    playlist_sort: PlaylistSort,
    playlist_sort_desc: bool,
    playlist_sort_menu_open: bool,
    artist_query: String,
    artist_filter: ArtistFilter,
    artist_sort: ArtistSort,
    artist_sort_desc: bool,
    artist_sort_menu_open: bool,
    liked_query: String,
    liked_filter: LikedSongFilter,
    liked_sort: SongSort,
    liked_sort_desc: bool,
    liked_sort_menu_open: bool,
    offline_query: String,
    offline_filter: OfflineSongFilter,
    offline_sort: SongSort,
    offline_sort_desc: bool,
    offline_sort_menu_open: bool,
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

struct DragOverlayArgs<'a> {
    frame: &'a Frame,
    area: Rect,
    width: f32,
    drag: &'a Reorder,
    animations: bool,
    glass: bool,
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
        self.device_choices = snapshot.device_playlists.iter().map(|p| parse_cover_choice(p.cover.as_deref())).collect();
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
                if self.filter != FILTER_PLAYLISTS {
                    self.playlist_sort_menu_open = false;
                }
                if self.filter != FILTER_ARTISTS {
                    self.artist_sort_menu_open = false;
                }
                if self.filter != FILTER_LIKED {
                    self.liked_sort_menu_open = false;
                }
                if self.filter != FILTER_DOWNLOADED {
                    self.offline_sort_menu_open = false;
                }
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
                    backend.playlist(PlaylistEdit::Delete(id));
                } else {
                    self.delete_armed = Some(id);
                }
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

    fn liked_is_filtered_or_sorted(&self) -> bool {
        !self.liked_query.trim().is_empty() || self.liked_filter != LikedSongFilter::All || self.liked_sort != SongSort::Custom || self.liked_sort_desc
    }

    // reads hold-or-grip drag for Liked Songs tab and moves the song immediately on drop
    pub fn reorder_liked(&mut self, ui: &mut Ui, animations: bool) -> (Reorder, Option<(String, String)>) {
        if self.filter != FILTER_LIKED || self.picker.is_some() || self.playlist_sort_menu_open || self.artist_sort_menu_open || self.liked_sort_menu_open || self.liked_is_filtered_or_sorted() {
            return (Reorder::default(), None);
        }
        let count = self.snapshot.as_ref().map_or(0, |s| s.liked_songs.len().min(LIKED_MAX));
        if count == 0 {
            return (Reorder::default(), None);
        }
        let list_id = id("library");
        let opts = HoldReorderOpts { animations, ..HoldReorderOpts::default() };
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
        let mut action = LibraryAction::None;
        for i in 0..FILTERS.len() {
            if ui.clicked(id_at("lib-chip", i)) {
                action = LibraryAction::Filter(i);
            }
        }
        // the new playlist field is the one thing here that types, so it goes before the page borrows the rest
        if ui.clicked(id("lib-new")) || ui.clicked(id("lib-new-header")) {
            action = LibraryAction::NewPlaylist;
        }
        let downloading_count = offline_active.len();
        if ui.clicked(id("lib-download-all")) {
            action = if downloading_count > 0 {
                LibraryAction::CancelDownloads
            } else {
                LibraryAction::DownloadAllLibrary
            };
        }
        let has_local = self
            .snapshot
            .as_ref()
            .is_some_and(|s| s.playlists.iter().any(|p| p.source == PlaylistSource::Local));
        let has_ytm = self.snapshot.as_ref().is_some_and(|s| {
            s.playlists.iter().any(|p| p.source == PlaylistSource::YoutubeMusic)
                || s.saved_collections.iter().any(|c| c.kind == SavedCollectionKind::Playlist)
        });
        let has_spotify = self
            .snapshot
            .as_ref()
            .is_some_and(|s| s.playlists.iter().any(|p| p.source == PlaylistSource::Spotify));
        let has_apple = self
            .snapshot
            .as_ref()
            .is_some_and(|s| s.playlists.iter().any(|p| p.source == PlaylistSource::AppleMusic));
        let has_devices = self.snapshot.as_ref().is_some_and(|s| !s.device_playlists.is_empty());
        let has_pinned = self
            .snapshot
            .as_ref()
            .is_some_and(|s| s.playlists.iter().any(|p| p.is_pinned) || s.saved_collections.iter().any(|c| c.is_pinned));
        let has_albums = self
            .snapshot
            .as_ref()
            .is_some_and(|s| s.saved_collections.iter().any(|c| c.kind == SavedCollectionKind::Album));
        let mut playlist_filter_options = vec![PlaylistFilter::All];
        if has_local || self.snapshot.as_ref().is_some_and(|s| !s.playlists.is_empty()) {
            playlist_filter_options.push(PlaylistFilter::Local);
        }
        if has_ytm {
            playlist_filter_options.push(PlaylistFilter::YoutubeMusic);
        }
        if has_spotify {
            playlist_filter_options.push(PlaylistFilter::Spotify);
        }
        if has_apple {
            playlist_filter_options.push(PlaylistFilter::AppleMusic);
        }
        if has_devices {
            playlist_filter_options.push(PlaylistFilter::Devices);
        }
        if has_pinned {
            playlist_filter_options.push(PlaylistFilter::Pinned);
        }
        if has_albums {
            playlist_filter_options.push(PlaylistFilter::Albums);
        }

        let mut playlist_search_el = None;
        let mut artist_search_el = None;
        let mut artist_filter_opts: Vec<ArtistFilter> = Vec::new();
        let mut liked_search_el = None;
        let mut liked_filter_opts: Vec<LikedSongFilter> = Vec::new();
        let mut offline_search_el = None;
        let mut offline_filter_opts: Vec<OfflineSongFilter> = Vec::new();
        let mut history_search_el = None;

        if self.filter == FILTER_PLAYLISTS {
            self.artist_sort_menu_open = false;
            self.liked_sort_menu_open = false;
            self.offline_sort_menu_open = false;
            for (k, &opt) in playlist_filter_options.iter().enumerate() {
                if ui.clicked(id_at("lib-pl-filter", k)) {
                    self.playlist_filter = if self.playlist_filter == opt { PlaylistFilter::All } else { opt };
                }
            }
            if !playlist_filter_options.contains(&self.playlist_filter) {
                self.playlist_filter = PlaylistFilter::All;
            }
            if ui.clicked(id("lib-pl-sort")) {
                self.playlist_sort_menu_open = !self.playlist_sort_menu_open;
            } else if self.playlist_sort_menu_open {
                if ui.clicked(id("lib-pl-sort-asc")) {
                    self.playlist_sort_desc = false;
                } else if ui.clicked(id("lib-pl-sort-desc")) {
                    self.playlist_sort_desc = true;
                } else if let Some(k) = (0..PlaylistSort::ALL.len()).find(|&k| ui.clicked(id_at("lib-pl-sort-opt", k))) {
                    let picked = PlaylistSort::ALL[k];
                    if picked == self.playlist_sort {
                        self.playlist_sort_desc = !self.playlist_sort_desc;
                    } else {
                        self.playlist_sort = picked;
                        self.playlist_sort_desc = false;
                        self.playlist_sort_menu_open = false;
                    }
                } else if ui.input.escape || (ui.input.pressed && !ui.pointer_in(id("lib-pl-sort-menu")) && !ui.pointer_in(id("lib-pl-sort"))) {
                    self.playlist_sort_menu_open = false;
                }
            }
            if ui.clicked(id("lib-pl-empty-reset")) {
                self.playlist_query.clear();
                self.playlist_filter = PlaylistFilter::All;
                self.playlist_sort = PlaylistSort::Recent;
                self.playlist_sort_desc = false;
                self.playlist_sort_menu_open = false;
            }
            let (field, _, _) = text_field(
                ui,
                id("lib-pl-search"),
                &mut self.playlist_query,
                TextFieldOpts {
                    placeholder: "Filter playlists...",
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
            playlist_search_el = Some(field.w(210.0).no_shrink());
        } else if self.filter == FILTER_ARTISTS {
            self.playlist_sort_menu_open = false;
            self.liked_sort_menu_open = false;
            self.offline_sort_menu_open = false;
            let has_artists = self.snapshot.as_ref().is_some_and(|s| !s.followed_artists.is_empty());
            if has_artists {
                let any_pinned = self.snapshot.as_ref().is_some_and(|s| s.followed_artists.iter().any(|a| a.is_pinned));
                artist_filter_opts.push(ArtistFilter::All);
                if any_pinned {
                    artist_filter_opts.push(ArtistFilter::Pinned);
                }
                for (k, &opt) in artist_filter_opts.iter().enumerate() {
                    if ui.clicked(id_at("lib-ar-filter", k)) {
                        self.artist_filter = if self.artist_filter == opt { ArtistFilter::All } else { opt };
                    }
                }
                if !artist_filter_opts.contains(&self.artist_filter) {
                    self.artist_filter = ArtistFilter::All;
                }
                if ui.clicked(id("lib-ar-sort")) {
                    self.artist_sort_menu_open = !self.artist_sort_menu_open;
                } else if self.artist_sort_menu_open {
                    if ui.clicked(id("lib-ar-sort-asc")) {
                        self.artist_sort_desc = false;
                    } else if ui.clicked(id("lib-ar-sort-desc")) {
                        self.artist_sort_desc = true;
                    } else if let Some(k) = (0..ArtistSort::ALL.len()).find(|&k| ui.clicked(id_at("lib-ar-sort-opt", k))) {
                        let picked = ArtistSort::ALL[k];
                        if picked == self.artist_sort {
                            self.artist_sort_desc = !self.artist_sort_desc;
                        } else {
                            self.artist_sort = picked;
                            self.artist_sort_desc = false;
                            self.artist_sort_menu_open = false;
                        }
                    } else if ui.input.escape || (ui.input.pressed && !ui.pointer_in(id("lib-ar-sort-menu")) && !ui.pointer_in(id("lib-ar-sort"))) {
                        self.artist_sort_menu_open = false;
                    }
                }
                if ui.clicked(id("lib-ar-empty-reset")) {
                    self.artist_query.clear();
                    self.artist_filter = ArtistFilter::All;
                    self.artist_sort = ArtistSort::Recent;
                    self.artist_sort_desc = false;
                    self.artist_sort_menu_open = false;
                }
                if ui.clicked(id("lib-ar-check")) && !release_check_busy {
                    action = LibraryAction::CheckArtistReleases;
                }
                if ui.clicked(id("lib-ar-mark-read")) {
                    action = LibraryAction::MarkAllReleasesSeen;
                }
                let (field, _, _) = text_field(
                    ui,
                    id("lib-ar-search"),
                    &mut self.artist_query,
                    TextFieldOpts {
                        placeholder: "Filter artists...",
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
                artist_search_el = Some(field.w(210.0).no_shrink());
            } else {
                self.artist_sort_menu_open = false;
            }
        } else if self.filter == FILTER_LIKED {
            self.playlist_sort_menu_open = false;
            self.artist_sort_menu_open = false;
            self.offline_sort_menu_open = false;
            let liked_total = self.snapshot.as_ref().map_or(0, |s| s.liked_songs.len());
            if liked_total > 1 {
                let dl_count = self.snapshot.as_ref().map_or(0, |s| s.liked_songs.iter().filter(|t| t.source.is_none() && offline_ids.contains(&t.id)).count());
                let downloadable_liked = self.snapshot.as_ref().map_or(0, |s| s.liked_songs.iter().filter(|t| t.source.is_none()).count());
                liked_filter_opts.push(LikedSongFilter::All);
                if downloadable_liked > 0 {
                    liked_filter_opts.push(LikedSongFilter::Downloaded);
                    if dl_count > 0 && dl_count < downloadable_liked {
                        liked_filter_opts.push(LikedSongFilter::NotDownloaded);
                    }
                }
                for (k, &opt) in liked_filter_opts.iter().enumerate() {
                    if ui.clicked(id_at("lib-liked-filter-chip", k)) {
                        self.liked_filter = if self.liked_filter == opt { LikedSongFilter::All } else { opt };
                    }
                }
                if !liked_filter_opts.contains(&self.liked_filter) {
                    self.liked_filter = LikedSongFilter::All;
                }
                if ui.clicked(id("lib-liked-sort")) {
                    self.liked_sort_menu_open = !self.liked_sort_menu_open;
                } else if self.liked_sort_menu_open {
                    if ui.clicked(id("lib-liked-sort-asc")) {
                        self.liked_sort_desc = false;
                    } else if ui.clicked(id("lib-liked-sort-desc")) {
                        self.liked_sort_desc = true;
                    } else if let Some(k) = (0..SongSort::ALL.len()).find(|&k| ui.clicked(id_at("lib-liked-sort-opt", k))) {
                        let picked = SongSort::ALL[k];
                        if picked == self.liked_sort {
                            self.liked_sort_desc = !self.liked_sort_desc;
                        } else {
                            self.liked_sort = picked;
                            self.liked_sort_desc = false;
                            self.liked_sort_menu_open = false;
                        }
                    } else if ui.input.escape || (ui.input.pressed && !ui.pointer_in(id("lib-liked-sort-menu")) && !ui.pointer_in(id("lib-liked-sort"))) {
                        self.liked_sort_menu_open = false;
                    }
                }
                if ui.clicked(id("lib-liked-empty-reset")) {
                    self.liked_query.clear();
                    self.liked_filter = LikedSongFilter::All;
                    self.liked_sort = SongSort::Custom;
                    self.liked_sort_desc = false;
                    self.liked_sort_menu_open = false;
                }
                let (field, _, _) = text_field(
                    ui,
                    id("lib-liked-search"),
                    &mut self.liked_query,
                    TextFieldOpts {
                        placeholder: "Search liked songs...",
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
                liked_search_el = Some(field.w(210.0).no_shrink());
            }
        } else if self.filter == FILTER_DOWNLOADED {
            self.playlist_sort_menu_open = false;
            self.artist_sort_menu_open = false;
            self.liked_sort_menu_open = false;
            if self.offline_songs.len() > 1 {
                offline_filter_opts.push(OfflineSongFilter::All);
                if !self.smart_offline_ids.is_empty() {
                    offline_filter_opts.push(OfflineSongFilter::Manual);
                    offline_filter_opts.push(OfflineSongFilter::Smart);
                }
                for (k, &opt) in offline_filter_opts.iter().enumerate() {
                    if ui.clicked(id_at("lib-off-filter-chip", k)) {
                        self.offline_filter = if self.offline_filter == opt { OfflineSongFilter::All } else { opt };
                    }
                }
                if !offline_filter_opts.contains(&self.offline_filter) {
                    self.offline_filter = OfflineSongFilter::All;
                }
                if ui.clicked(id("lib-off-sort")) {
                    self.offline_sort_menu_open = !self.offline_sort_menu_open;
                } else if self.offline_sort_menu_open {
                    if ui.clicked(id("lib-off-sort-asc")) {
                        self.offline_sort_desc = false;
                    } else if ui.clicked(id("lib-off-sort-desc")) {
                        self.offline_sort_desc = true;
                    } else if let Some(k) = (0..SongSort::ALL.len()).find(|&k| ui.clicked(id_at("lib-off-sort-opt", k))) {
                        let picked = SongSort::ALL[k];
                        if picked == self.offline_sort {
                            self.offline_sort_desc = !self.offline_sort_desc;
                        } else {
                            self.offline_sort = picked;
                            self.offline_sort_desc = false;
                            self.offline_sort_menu_open = false;
                        }
                    } else if ui.input.escape || (ui.input.pressed && !ui.pointer_in(id("lib-off-sort-menu")) && !ui.pointer_in(id("lib-off-sort"))) {
                        self.offline_sort_menu_open = false;
                    }
                }
                if ui.clicked(id("lib-off-empty-reset")) {
                    self.offline_query.clear();
                    self.offline_filter = OfflineSongFilter::All;
                    self.offline_sort = SongSort::Custom;
                    self.offline_sort_desc = false;
                    self.offline_sort_menu_open = false;
                }
                let (field, _, _) = text_field(
                    ui,
                    id("lib-off-search"),
                    &mut self.offline_query,
                    TextFieldOpts {
                        placeholder: "Search downloads...",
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
                offline_search_el = Some(field.w(210.0).no_shrink());
            }
        } else if self.filter == FILTER_HISTORY {
            self.playlist_sort_menu_open = false;
            self.artist_sort_menu_open = false;
            self.liked_sort_menu_open = false;
            self.offline_sort_menu_open = false;
            if self.snapshot.as_ref().is_some_and(|s| s.recent_songs.len() > 1) {
                let (field, _, _) = text_field(
                    ui,
                    id("lib-hist-search"),
                    &mut self.history_query,
                    TextFieldOpts {
                        placeholder: "Search history...",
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
                history_search_el = Some(field.w(220.0).no_shrink());
            }
        } else {
            self.playlist_sort_menu_open = false;
            self.artist_sort_menu_open = false;
            self.liked_sort_menu_open = false;
            self.offline_sort_menu_open = false;
        }
        if let Some(h) = ui.rect(id("lib-toolbar-box")).map(|r| r.h).filter(|&h| h >= 30.0) {
            *ui.memory::<f32>(id("lib-toolbar-h")) = h;
        }
        let cached_toolbar_h = (*ui.memory::<f32>(id("lib-toolbar-h"))).max(38.0);
        if let Some(h) = ui.rect(id("lib-pl-bar-box")).map(|r| r.h).filter(|&h| h >= 28.0) {
            *ui.memory::<f32>(id("lib-pl-bar-h")) = h;
        }
        let cached_pl_bar_h = (*ui.memory::<f32>(id("lib-pl-bar-h"))).max(34.0);

        let scroll_y = ui.scroll_offset(id("library"));
        let (tab_threshold, sub_bar_threshold) = tab_sticky_thresholds(frame.top);
        let reveal_span = tab_threshold.min(56.0);
        let reveal_t = sticky_progress(scroll_y, (tab_threshold - reveal_span).max(0.0), reveal_span, animations);
        let toolbar_sticky = scroll_y >= tab_threshold;
        let tab_bg_t = if toolbar_sticky { sticky_progress(scroll_y, tab_threshold, 28.0, animations) } else { 0.0 };
        let sub_bar_tab = self.filter == FILTER_PLAYLISTS || (self.filter == FILTER_ARTISTS && artist_search_el.is_some());
        let sub_bar_sticky = sub_bar_tab && scroll_y >= sub_bar_threshold;
        let sub_bg_t = if sub_bar_sticky { sticky_progress(scroll_y, sub_bar_threshold, 28.0, animations) } else { 0.0 };

        let this: &'a Self = self;
        let mut page = col().scroll_y(id("library")).w_full().h_full().pad(frame.top, frame.gutter, frame.bottom, frame.content_x);
        let subtitle = match &this.snapshot {
            None => "Loading your library…".to_string(),
            Some(snap) => library_summary(snap),
        };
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
        let header_row = col()
            .w_full()
            .h(STICKY_HEADER_H)
            .no_shrink()
            .gap(4.0)
            .child(text_raw(crate::i18n::tr_str("Library"), display(28.0, text_color())))
            .child(text_raw(subtitle.clone(), mono(11.0, text_tertiary()).lines(1)));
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
        let actions_row = row().wrap().gap(8.0).align_center().no_shrink().child(dl_all_btn).child(new_btn);
        let toolbar = row()
            .w_full()
            .wrap()
            .justify_between()
            .align_center()
            .gap(10.0)
            .child(filter_capsule(ui, "lib-chip", &FILTERS, this.filter))
            .child(actions_row);
        let (page_toolbar, sticky_toolbar) = if toolbar_sticky {
            (div().w_full().h(cached_toolbar_h).no_shrink().margin(16.0, 0.0, 0.0, 0.0), Some(toolbar))
        } else {
            (div().sensor(id("lib-toolbar-box")).w_full().margin(16.0, 0.0, 0.0, 0.0).child(toolbar), None)
        };
        page = page.child(header_row).child(page_toolbar);
        let Some(snap) = &this.snapshot else {
            return (div().w_full().h_full().child(page.child(skeleton_grid())), action);
        };
        let mut sticky_pl_bar: Option<El<'a>> = None;
        let mut sticky_compact_controls: Option<(El<'a>, El<'a>)> = None;
        let interactive_compact = reveal_t >= 0.35;
        let width = frame.width - frame.content_x - frame.gutter;
        match this.filter {
            FILTER_ALL => {
                page = page.child(stats_card(covers, snap, width).margin(18.0, 0.0, 0.0, 0.0));
                page = page.child(category_cards(ui, snap, &mut action).margin(12.0, 0.0, 0.0, 0.0));
                let pinned: Vec<(usize, &PlaylistSummary)> = snap.playlists.iter().enumerate().filter(|(_, p)| p.is_pinned).collect();
                let pinned_saved: Vec<(usize, &SavedCollection)> = snap.saved_collections.iter().enumerate().filter(|(_, c)| c.is_pinned).collect();
                if !pinned.is_empty() || !pinned_saved.is_empty() {
                    let mut tiles = row().wrap().align_start().gap(TILE_GAP);
                    for (i, p) in pinned.into_iter().take(12) {
                        tiles = tiles.child(this.tile(ui, covers, p, i, &mut action));
                    }
                    for (i, saved) in pinned_saved.into_iter().take(12) {
                        tiles = tiles.child(this.saved_tile(ui, covers, SavedTileSpec { saved, index: i, id_prefix: "lib-saved-pin", more_prefix: "lib-saved-pin-more" }, &mut action));
                    }
                    page = page.child(heading("Pinned")).child(tiles);
                }
                if !snap.followed_artists.is_empty() {
                    let play_counts = artist_play_counts(snap);
                    let see_all_id = id("lib-following-see-all");
                    if ui.clicked(see_all_id) {
                        action = LibraryAction::Filter(FILTER_ARTISTS);
                    }
                    let sa_lit = hover(ui, see_all_id);
                    let section_head = row()
                        .w_full()
                        .align_center()
                        .justify_between()
                        .margin(22.0, 0.0, 10.0, 0.0)
                        .child(text("Following", bold(18.0, text_secondary())))
                        .child_if(snap.followed_artists.len() > 12, || {
                            row()
                                .id(see_all_id)
                                .h(26.0)
                                .px(10.0)
                                .radius(13.0)
                                .center()
                                .bg(surface().lerp(surface_hover(), sa_lit))
                                .stroke(1.0, border_subtle())
                                .child(text("See all", font(11.5, text_secondary().lerp(text_color(), sa_lit))))
                        });
                    let mut tiles = row().wrap().align_start().gap(TILE_GAP);
                    for (i, artist) in snap.followed_artists.iter().take(12).enumerate() {
                        let plays = play_counts.get(&artist.id).copied().or_else(|| play_counts.get(&artist.name.to_lowercase()).copied()).unwrap_or(0);
                        tiles = tiles.child(artist_tile(ui, covers, artist, plays, i, "lib-follow-all", "lib-follow-all-more", &mut action));
                    }
                    page = page.child(section_head).child(tiles);
                }
                let unpinned_saved: Vec<(usize, &SavedCollection)> = snap.saved_collections.iter().enumerate().filter(|(_, c)| !c.is_pinned).collect();
                if !unpinned_saved.is_empty() {
                    let mut tiles = row().wrap().align_start().gap(TILE_GAP);
                    for (i, saved) in unpinned_saved {
                        tiles = tiles.child(this.saved_tile(ui, covers, SavedTileSpec { saved, index: i, id_prefix: "lib-saved-all", more_prefix: "lib-saved-all-more" }, &mut action));
                    }
                    page = page.child(heading("Saved")).child(tiles);
                }
                if !snap.recent_songs.is_empty() {
                    let recent_idx: Vec<usize> = (0..snap.recent_songs.len().min(8)).collect();
                    page = page.child(heading("Played lately")).child(song_list_indexed(ui, covers, &snap.recent_songs, &recent_idx, SongListOpts { max: 8, width, key: "lib-recent", more_key: "lib-recent-more", smart_ids: None }, &mut action));
                }
            }
            FILTER_PLAYLISTS => {
                let query_folded = fold_phrase(&this.playlist_query);
                let (pl_indices, dev_indices, saved_indices) = filter_and_sort_playlists(
                    &snap.playlists,
                    &snap.device_playlists,
                    &snap.saved_collections,
                    &query_folded,
                    this.playlist_filter,
                    this.playlist_sort,
                    this.playlist_sort_desc,
                );
                let total_pl = match this.playlist_filter {
                    PlaylistFilter::Devices => snap.device_playlists.len(),
                    _ => {
                        snap.playlists.len()
                            + snap.device_playlists.iter().filter(|p| p.in_my_playlists).count()
                            + snap.saved_collections.len()
                    }
                };
                let shown_pl = pl_indices.len() + dev_indices.len() + saved_indices.len();
                if let Some(search) = playlist_search_el {
                    let chip_labels: Vec<&'static str> = playlist_filter_options.iter().map(|o| o.label()).collect();
                    let active_chip = playlist_filter_options.iter().position(|&opt| opt == this.playlist_filter);
                    let chips = filter_bar::filter_chips(ui, id("lib-pl-filter-drop"), "lib-pl-filter", &chip_labels, active_chip);
                    let count = filter_bar::count_badge(ui, id("lib-pl-count"), shown_pl, total_pl);
                    let sort_pill = filter_bar::sort_pill(
                        ui,
                        id("lib-pl-sort"),
                        this.playlist_sort.label(),
                        this.playlist_sort != PlaylistSort::Recent || this.playlist_sort_desc,
                        this.playlist_sort_desc,
                        this.playlist_sort_menu_open,
                    );
                    let bar = row()
                        .w_full()
                        .wrap()
                        .align_center()
                        .gap(8.0)
                        .child(search)
                        .child(chips)
                        .child(div().grow(1.0))
                        .child_opt(count)
                        .child(sort_pill);
                    if sub_bar_sticky {
                        page = page.child(div().w_full().h(cached_pl_bar_h).no_shrink().margin(14.0, 0.0, 0.0, 0.0));
                        sticky_pl_bar = Some(bar);
                    } else {
                        page = page.child(div().sensor(id("lib-pl-bar-box")).w_full().margin(14.0, 0.0, 0.0, 0.0).child(bar));
                    }
                }

                let show_liked = this.playlist_filter == PlaylistFilter::All && query_folded.is_empty();
                let show_new = matches!(this.playlist_filter, PlaylistFilter::All | PlaylistFilter::Local) && query_folded.is_empty();
                let mut any_rendered = false;

                if this.playlist_filter == PlaylistFilter::All {
                    if query_folded.is_empty() {
                        let mut smart_row = row().wrap().align_start().gap(10.0);
                        for (idx, kind) in natki_core::library::SmartPlaylistKind::ALL.into_iter().enumerate() {
                            let me = id_at("lib-smart-pl", idx);
                            let h = hover(ui, me);
                            let press = bounce(ui, me, 1.0, 0.97);
                            if ui.clicked(me) {
                                action = LibraryAction::Open(Opened {
                                    id: CollectionId::Playlist(kind.id().to_string()),
                                    title: crate::i18n::tr_str(kind.title()).to_string(),
                                    cover: None,
                                });
                            }
                            smart_row = smart_row.child(
                                row()
                                    .id(me)
                                    .w(228.0)
                                    .h(64.0)
                                    .no_shrink()
                                    .px(12.0)
                                    .gap(10.0)
                                    .radius(14.0)
                                    .align_center()
                                    .bg(surface().lerp(surface_hover(), h))
                                    .stroke(1.0, border_subtle().lerp(border_glass(), h))
                                    .shadow(8.0 * h, 20.0 * h, Color::BLACK.with_alpha(0.38 * h))
                                    .scale(press)
                                    .offset(0.0, -2.5 * h)
                                    .child(
                                        row()
                                            .size(36.0, 36.0)
                                            .radius(10.0)
                                            .center()
                                            .no_shrink()
                                            .bg(surface_hover().lerp(accent().with_alpha(0.18), h))
                                            .child(icon(kind.icon(), 16.0, text_color().lerp(accent(), h))),
                                    )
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
                                                    .child(text(kind.title(), bold(12.5, text_color()).lines(1)).min_w(0.0))
                                                    .child(text_raw(crate::i18n::tr_str("Auto").to_uppercase(), mono(8.5, accent().with_alpha(0.85)).lines(1)).no_shrink()),
                                            )
                                            .child(text(kind.subtitle(), font(10.5, text_secondary()).lines(1))),
                                    ),
                            );
                        }
                        page = page.child(heading("Smart playlists")).child(smart_row);
                    }
                    let local_idx: Vec<usize> = pl_indices.iter().copied().filter(|&i| snap.playlists[i].source == PlaylistSource::Local).collect();
                    let ytm_idx: Vec<usize> = pl_indices.iter().copied().filter(|&i| snap.playlists[i].source == PlaylistSource::YoutubeMusic).collect();
                    let sp_idx: Vec<usize> = pl_indices.iter().copied().filter(|&i| snap.playlists[i].source == PlaylistSource::Spotify).collect();
                    let am_idx: Vec<usize> = pl_indices.iter().copied().filter(|&i| snap.playlists[i].source == PlaylistSource::AppleMusic).collect();
                    let saved_pl_idx: Vec<usize> = saved_indices.iter().copied().filter(|&i| snap.saved_collections[i].kind == SavedCollectionKind::Playlist).collect();
                    let saved_alb_idx: Vec<usize> = saved_indices.iter().copied().filter(|&i| snap.saved_collections[i].kind == SavedCollectionKind::Album).collect();

                    let has_local_grp = show_liked || show_new || !local_idx.is_empty();
                    let has_ytm_grp = !ytm_idx.is_empty() || !saved_pl_idx.is_empty();
                    let has_sp_grp = !sp_idx.is_empty();
                    let has_am_grp = !am_idx.is_empty();
                    let has_dev_grp = !dev_indices.is_empty();
                    let group_count = usize::from(has_local_grp)
                        + usize::from(has_ytm_grp)
                        + usize::from(has_sp_grp)
                        + usize::from(has_am_grp)
                        + usize::from(has_dev_grp);
                    let show_group_headers = group_count >= 2;

                    if has_local_grp {
                        let mut tiles = row().wrap().align_start().gap(TILE_GAP);
                        if show_liked {
                            tiles = tiles.child(liked_tile(ui, covers, snap, &mut action));
                        }
                        if show_new {
                            tiles = tiles.child(new_tile(ui));
                        }
                        for i in local_idx {
                            tiles = tiles.child(this.tile(ui, covers, &snap.playlists[i], i, &mut action));
                        }
                        if show_group_headers {
                            page = page.child(source_heading("music", "Local")).child(tiles);
                        } else {
                            page = page.child(tiles.margin(16.0, 0.0, 0.0, 0.0));
                        }
                        any_rendered = true;
                    }
                    if has_ytm_grp {
                        let mut tiles = row().wrap().align_start().gap(TILE_GAP);
                        for i in ytm_idx {
                            tiles = tiles.child(this.tile(ui, covers, &snap.playlists[i], i, &mut action));
                        }
                        for i in saved_pl_idx {
                            tiles = tiles.child(this.saved_tile(ui, covers, SavedTileSpec { saved: &snap.saved_collections[i], index: i, id_prefix: "lib-saved", more_prefix: "lib-saved-more" }, &mut action));
                        }
                        if show_group_headers {
                            page = page.child(source_heading("youtubeMusic", "YouTube Music")).child(tiles);
                        } else {
                            page = page.child(tiles.margin(if any_rendered { 0.0 } else { 16.0 }, 0.0, 0.0, 0.0));
                        }
                        any_rendered = true;
                    }
                    if has_sp_grp {
                        let mut tiles = row().wrap().align_start().gap(TILE_GAP);
                        for i in sp_idx {
                            tiles = tiles.child(this.tile(ui, covers, &snap.playlists[i], i, &mut action));
                        }
                        if show_group_headers {
                            page = page.child(source_heading("spotify", "Spotify")).child(tiles);
                        } else {
                            page = page.child(tiles.margin(if any_rendered { 0.0 } else { 16.0 }, 0.0, 0.0, 0.0));
                        }
                        any_rendered = true;
                    }
                    if has_am_grp {
                        let mut tiles = row().wrap().align_start().gap(TILE_GAP);
                        for i in am_idx {
                            tiles = tiles.child(this.tile(ui, covers, &snap.playlists[i], i, &mut action));
                        }
                        if show_group_headers {
                            page = page.child(source_heading("appleMusic", "Apple Music")).child(tiles);
                        } else {
                            page = page.child(tiles.margin(if any_rendered { 0.0 } else { 16.0 }, 0.0, 0.0, 0.0));
                        }
                        any_rendered = true;
                    }
                    if has_dev_grp {
                        let mut tiles = row().wrap().align_start().gap(TILE_GAP);
                        for i in dev_indices {
                            let choice = this.device_choices.get(i).and_then(Option::as_ref);
                            tiles = tiles.child(device_tile(ui, covers, &snap.device_playlists[i], choice, i, &mut action));
                        }
                        if show_group_headers {
                            page = page.child(source_heading("phone", "From devices")).child(tiles);
                        } else {
                            page = page.child(tiles.margin(if any_rendered { 0.0 } else { 16.0 }, 0.0, 0.0, 0.0));
                        }
                        any_rendered = true;
                    }
                    if !saved_alb_idx.is_empty() {
                        let mut alb_tiles = row().wrap().align_start().gap(TILE_GAP);
                        for i in saved_alb_idx {
                            alb_tiles = alb_tiles.child(this.saved_tile(ui, covers, SavedTileSpec { saved: &snap.saved_collections[i], index: i, id_prefix: "lib-saved", more_prefix: "lib-saved-more" }, &mut action));
                        }
                        if any_rendered {
                            page = page.child(source_heading("album", "Albums")).child(alb_tiles);
                        } else {
                            page = page.child(alb_tiles.margin(16.0, 0.0, 0.0, 0.0));
                        }
                        any_rendered = true;
                    }
                } else {
                    let has_main_tiles = show_liked || show_new || !pl_indices.is_empty() || !dev_indices.is_empty() || !saved_indices.is_empty();
                    if has_main_tiles {
                        let mut tiles = row().wrap().align_start().gap(TILE_GAP).margin(16.0, 0.0, 0.0, 0.0);
                        if show_new {
                            tiles = tiles.child(new_tile(ui));
                        }
                        for i in pl_indices {
                            tiles = tiles.child(this.tile(ui, covers, &snap.playlists[i], i, &mut action));
                        }
                        for i in dev_indices {
                            let choice = this.device_choices.get(i).and_then(Option::as_ref);
                            tiles = tiles.child(device_tile(ui, covers, &snap.device_playlists[i], choice, i, &mut action));
                        }
                        for i in saved_indices {
                            tiles = tiles.child(this.saved_tile(ui, covers, SavedTileSpec { saved: &snap.saved_collections[i], index: i, id_prefix: "lib-saved", more_prefix: "lib-saved-more" }, &mut action));
                        }
                        page = page.child(tiles);
                        any_rendered = true;
                    }
                }
                if !any_rendered && saved_indices_empty_check(&snap.saved_collections, &query_folded, this.playlist_filter) {
                    let empty_clear_id = id("lib-pl-empty-reset");
                    let empty_clear_lit = hover(ui, empty_clear_id);
                    page = page.child(
                        row()
                            .gap(10.0)
                            .align_center()
                            .margin(20.0, 0.0, 0.0, 4.0)
                            .child(text("No playlists match your filter.", font(14.0, text_tertiary())))
                            .child(
                                row()
                                    .id(empty_clear_id)
                                    .h(28.0)
                                    .px(12.0)
                                    .radius(14.0)
                                    .center()
                                    .no_shrink()
                                    .bg(surface().lerp(surface_hover(), empty_clear_lit))
                                    .stroke(1.0, border_subtle())
                                    .child(text("Show all", bold(12.0, text_color()))),
                            ),
                    );
                }
            }
            FILTER_ARTISTS => {
                if snap.followed_artists.is_empty() {
                    page = page.child(artists_empty_state(ui, covers, snap, &mut action));
                } else {
                    let query_folded = fold_phrase(&this.artist_query);
                    let play_counts = artist_play_counts(snap);
                    let artist_indices = filter_and_sort_artists(
                        &snap.followed_artists,
                        &play_counts,
                        &query_folded,
                        this.artist_filter,
                        this.artist_sort,
                        this.artist_sort_desc,
                    );
                    if let Some(search) = artist_search_el {
                        let chip_labels: Vec<&'static str> = artist_filter_opts.iter().map(|o| o.label()).collect();
                        let active_chip = artist_filter_opts.iter().position(|&opt| opt == this.artist_filter);
                        let chips = (chip_labels.len() > 1).then(|| filter_bar::filter_chips(ui, id("lib-ar-filter-drop"), "lib-ar-filter", &chip_labels, active_chip));
                        let count = filter_bar::count_badge(ui, id("lib-ar-count"), artist_indices.len(), snap.followed_artists.len());
                        let sort_pill = filter_bar::sort_pill(
                            ui,
                            id("lib-ar-sort"),
                            this.artist_sort.label(),
                            this.artist_sort != ArtistSort::Recent || this.artist_sort_desc,
                            this.artist_sort_desc,
                            this.artist_sort_menu_open,
                        );
                        let check_id = id("lib-ar-check");
                        let check_lit = hover(ui, check_id);
                        let check_t = ui.active_t(check_id, release_check_busy);
                        let check_press = bounce(ui, check_id, 1.0, 0.95);
                        let check_pill = row()
                            .id(check_id)
                            .h(32.0)
                            .px(12.0)
                            .gap(6.0)
                            .radius(16.0)
                            .align_center()
                            .no_shrink()
                            .bg(surface().lerp(surface_hover(), check_lit).lerp(pill_active(), check_t))
                            .stroke(1.0, border_subtle())
                            .scale(check_press)
                            .child(icon("update", 12.5, text_color().lerp(accent(), check_t)))
                            .child(text(if release_check_busy { "Checking..." } else { "Check releases" }, font(12.5, text_color()).lines(1)));
                        let bar = row()
                            .w_full()
                            .wrap()
                            .align_center()
                            .gap(8.0)
                            .child(search)
                            .child_opt(chips)
                            .child(div().grow(1.0))
                            .child_opt(count)
                            .child(check_pill)
                            .child(sort_pill);
                        if sub_bar_sticky {
                            page = page.child(div().w_full().h(cached_pl_bar_h).no_shrink().margin(14.0, 0.0, 0.0, 0.0));
                            sticky_pl_bar = Some(bar);
                        } else {
                            page = page.child(div().sensor(id("lib-pl-bar-box")).w_full().margin(14.0, 0.0, 0.0, 0.0).child(bar));
                        }
                    }
                    if artist_indices.is_empty() {
                        let empty_clear_id = id("lib-ar-empty-reset");
                        let empty_clear_lit = hover(ui, empty_clear_id);
                        page = page.child(
                            row()
                                .gap(10.0)
                                .align_center()
                                .margin(20.0, 0.0, 0.0, 4.0)
                                .child(text("No artists match your filter.", font(14.0, text_tertiary())))
                                .child(
                                    row()
                                        .id(empty_clear_id)
                                        .h(28.0)
                                        .px(12.0)
                                        .radius(14.0)
                                        .center()
                                        .no_shrink()
                                        .bg(surface().lerp(surface_hover(), empty_clear_lit))
                                        .stroke(1.0, border_subtle())
                                        .child(text("Show all", bold(12.0, text_color()))),
                                ),
                        );
                    } else {
                        if query_folded.is_empty() && this.artist_filter == ArtistFilter::All {
                            let releases = collect_artist_releases(&snap.followed_artists, 12);
                            if !releases.is_empty() {
                                let unseen_total = snap.unseen_release_count();
                                let mark_id = id("lib-ar-mark-read");
                                let mark_lit = hover(ui, mark_id);
                                let rel_header = row()
                                    .w_full()
                                    .align_center()
                                    .justify_between()
                                    .margin(20.0, 0.0, 10.0, 0.0)
                                    .child(
                                        row()
                                            .gap(8.0)
                                            .align_center()
                                            .child(text("New releases", bold(18.0, text_secondary())))
                                            .child_if(unseen_total > 0, || {
                                                row()
                                                    .h(20.0)
                                                    .px(7.0)
                                                    .radius(10.0)
                                                    .center()
                                                    .bg(accent())
                                                    .child(text_raw(unseen_total.to_string(), bold(10.5, crate::theme::accent_ink())))
                                            }),
                                    )
                                    .child_if(unseen_total > 0, || {
                                        row()
                                            .id(mark_id)
                                            .h(26.0)
                                            .px(10.0)
                                            .radius(13.0)
                                            .center()
                                            .bg(surface().lerp(surface_hover(), mark_lit))
                                            .stroke(1.0, border_subtle())
                                            .child(text("Mark all read", font(11.5, text_secondary().lerp(text_color(), mark_lit))))
                                    });
                                let mut rel_tiles = row().wrap().align_start().gap(TILE_GAP);
                                for (k, (artist, rel)) in releases.into_iter().enumerate() {
                                    rel_tiles = rel_tiles.child(release_tile(ui, covers, artist, rel, k, &mut action));
                                }
                                page = page.child(rel_header).child(rel_tiles).child(heading("Following"));
                            }
                        }
                        let mut tiles = row().wrap().align_start().gap(TILE_GAP).margin(if query_folded.is_empty() && this.artist_filter == ArtistFilter::All && snap.followed_artists.iter().any(|a| a.latest_release.is_some()) { 0.0 } else { 16.0 }, 0.0, 0.0, 0.0);
                        for i in artist_indices {
                            let artist = &snap.followed_artists[i];
                            let plays = play_counts.get(&artist.id).copied().or_else(|| play_counts.get(&artist.name.to_lowercase()).copied()).unwrap_or(0);
                            tiles = tiles.child(artist_tile(ui, covers, artist, plays, i, "lib-ar", "lib-ar-more", &mut action));
                        }
                        page = page.child(tiles);
                    }
                }
            }
            FILTER_LIKED => {
                let query_folded = fold_phrase(&this.liked_query);
                let liked_filtered = this.liked_is_filtered_or_sorted();
                let visible_liked_idx = filter_and_sort_liked(&snap.liked_songs, &query_folded, this.liked_filter, this.liked_sort, this.liked_sort_desc, offline_ids);
                let mine = playback.playing_id.is_some_and(|pid| visible_liked_idx.iter().any(|&i| snap.liked_songs[i].id == pid));
                let sounding_here = mine && playback.sounding;
                let shuffle_here = mine && playback.shuffle;
                if (ui.clicked(id("lib-liked-play")) || ui.clicked(id("lib-sticky-liked-play"))) && !visible_liked_idx.is_empty() {
                    action = if mine {
                        LibraryAction::TogglePlay
                    } else {
                        LibraryAction::Play(visible_liked_idx.iter().map(|&i| snap.liked_songs[i].clone()).collect(), 0)
                    };
                }
                if (ui.clicked(id("lib-liked-shuffle")) || ui.clicked(id("lib-sticky-liked-shuffle"))) && !visible_liked_idx.is_empty() {
                    action = if mine {
                        LibraryAction::ToggleShuffle
                    } else {
                        LibraryAction::Shuffle(visible_liked_idx.iter().map(|&i| snap.liked_songs[i].clone()).collect())
                    };
                }
                if !visible_liked_idx.is_empty() {
                    sticky_compact_controls = Some((
                        play_pause_pill_interactive(ui, interactive_compact.then(|| id("lib-sticky-liked-play")), sounding_here, if mine { "Play" } else { "Play all" }, 30.0),
                        shuffle_pill_interactive(ui, interactive_compact.then(|| id("lib-sticky-liked-shuffle")), shuffle_here, 30.0),
                    ));
                }
                let downloadable = snap.liked_songs.iter().filter(|s| s.source.is_none()).count();
                let done = snap.liked_songs.iter().filter(|s| offline_ids.contains(&s.id)).count();
                let active = snap.liked_songs.iter().filter(|s| offline_active.contains_key(&s.id)).count();
                let all_done = downloadable > 0 && done >= downloadable;
                if ui.clicked(id("lib-liked-download")) && downloadable > 0 {
                    if active > 0 {
                        action = LibraryAction::CancelDownloads;
                    } else if !all_done {
                        action = LibraryAction::DownloadSongs(snap.liked_songs.clone());
                    }
                }
                let play = play_pause_pill(ui, id("lib-liked-play"), sounding_here, if mine { "Play" } else { "Play all" }, 34.0);
                let shuffle = shuffle_pill(ui, id("lib-liked-shuffle"), shuffle_here, 34.0);
                let dl_id = id("lib-liked-download");
                let dl_lit = hover(ui, dl_id);
                let dl_press = bounce(ui, dl_id, 1.0, 0.94);
                let (dl_icon, dl_label) = if active > 0 {
                    ("close", crate::i18n::tr(format!("Downloading ({done}/{downloadable})").into()).into_owned())
                } else if all_done {
                    ("check", crate::i18n::tr_str("Downloaded").to_string())
                } else {
                    ("download", crate::i18n::tr_str("Download all").to_string())
                };
                let dl_on_t = ui.active_t(dl_id, all_done || active > 0);
                let dl_liked = row()
                    .id(dl_id)
                    .h(34.0)
                    .px(14.0)
                    .gap(6.0)
                    .radius(17.0)
                    .align_center()
                    .bg(surface().lerp(surface_hover(), dl_lit).lerp(pill_active(), dl_on_t))
                    .stroke(1.0, border_subtle())
                    .scale(dl_press)
                    .child(icon(dl_icon, 12.0, text_color().lerp(accent(), dl_on_t)))
                    .child(text(dl_label, bold(13.0, text_color())));
                let controls = row()
                    .self_start()
                    .gap(8.0)
                    .align_center()
                    .margin(18.0, 0.0, 12.0, 0.0)
                    .child(play)
                    .child(shuffle)
                    .child_if(downloadable > 0, || dl_liked);
                page = page.child_if(!snap.liked_songs.is_empty(), || controls);
                if let Some(search) = liked_search_el {
                    let chip_labels: Vec<&'static str> = liked_filter_opts.iter().map(|o| o.label()).collect();
                    let active_chip = liked_filter_opts.iter().position(|&opt| opt == this.liked_filter);
                    let chips = (chip_labels.len() > 1).then(|| filter_bar::filter_chips(ui, id("lib-liked-filter-drop"), "lib-liked-filter-chip", &chip_labels, active_chip));
                    let count = filter_bar::count_badge(ui, id("lib-liked-count"), visible_liked_idx.len(), snap.liked_songs.len());
                    let sort_pill = filter_bar::sort_pill(
                        ui,
                        id("lib-liked-sort"),
                        this.liked_sort.label(),
                        this.liked_sort != SongSort::Custom || this.liked_sort_desc,
                        this.liked_sort_desc,
                        this.liked_sort_menu_open,
                    );
                    page = page.child(
                        row()
                            .w_full()
                            .wrap()
                            .align_center()
                            .gap(8.0)
                            .margin(0.0, 0.0, 10.0, 0.0)
                            .child(search)
                            .child_opt(chips)
                            .child(div().grow(1.0))
                            .child_opt(count)
                            .child(sort_pill),
                    );
                }
                if !liked_filtered {
                    page = page.child(liked_song_list(ui, covers, &snap.liked_songs, LikedListOpts { max: LIKED_MAX, width, drag: liked_drag, animations }, &mut action));
                } else if visible_liked_idx.is_empty() {
                    let empty_reset = id("lib-liked-empty-reset");
                    let er_lit = hover(ui, empty_reset);
                    page = page.child(
                        row()
                            .gap(10.0)
                            .align_center()
                            .margin(14.0, 0.0, 0.0, 4.0)
                            .child(text("No songs match your filter.", font(14.0, text_tertiary())))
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
                    );
                } else {
                    page = page.child(song_list_indexed(ui, covers, &snap.liked_songs, &visible_liked_idx, SongListOpts { max: LIKED_MAX, width, key: "lib-liked-filtered", more_key: "lib-liked-fmore", smart_ids: Some(&this.smart_offline_ids) }, &mut action));
                }
                if snap.liked_songs.is_empty() {
                    page = page.child(text("Songs you like show up here.", font(14.0, text_tertiary())).margin(18.0, 0.0, 0.0, 4.0));
                }
            }
            FILTER_DOWNLOADED => {
                let query_folded = fold_phrase(&this.offline_query);
                let visible_off_idx = filter_and_sort_offline(&this.offline_songs, &this.smart_offline_ids, &query_folded, this.offline_filter, this.offline_sort, this.offline_sort_desc);
                let mine = playback.playing_id.is_some_and(|pid| visible_off_idx.iter().any(|&i| this.offline_songs[i].id == pid));
                let sounding_here = mine && playback.sounding;
                let shuffle_here = mine && playback.shuffle;
                if (ui.clicked(id("lib-offline-play")) || ui.clicked(id("lib-sticky-offline-play"))) && !visible_off_idx.is_empty() {
                    action = if mine {
                        LibraryAction::TogglePlay
                    } else {
                        LibraryAction::Play(visible_off_idx.iter().map(|&i| this.offline_songs[i].clone()).collect(), 0)
                    };
                }
                if (ui.clicked(id("lib-offline-shuffle")) || ui.clicked(id("lib-sticky-offline-shuffle"))) && !visible_off_idx.is_empty() {
                    action = if mine {
                        LibraryAction::ToggleShuffle
                    } else {
                        LibraryAction::Shuffle(visible_off_idx.iter().map(|&i| this.offline_songs[i].clone()).collect())
                    };
                }
                if !visible_off_idx.is_empty() {
                    sticky_compact_controls = Some((
                        play_pause_pill_interactive(ui, interactive_compact.then(|| id("lib-sticky-offline-play")), sounding_here, if mine { "Play" } else { "Play all" }, 30.0),
                        shuffle_pill_interactive(ui, interactive_compact.then(|| id("lib-sticky-offline-shuffle")), shuffle_here, 30.0),
                    ));
                }
                if ui.clicked(id("lib-offline-cancel")) && downloading_count > 0 {
                    action = LibraryAction::CancelDownloads;
                }
                let play = play_pause_pill(ui, id("lib-offline-play"), sounding_here, if mine { "Play" } else { "Play all" }, 34.0);
                let shuffle = shuffle_pill(ui, id("lib-offline-shuffle"), shuffle_here, 34.0);
                let cancel_id = id("lib-offline-cancel");
                let cancel_lit = hover(ui, cancel_id);
                let cancel_press = bounce(ui, cancel_id, 1.0, 0.94);
                let cancel = row()
                    .id(cancel_id)
                    .h(34.0)
                    .px(14.0)
                    .gap(6.0)
                    .radius(17.0)
                    .align_center()
                    .bg(pill_active().lerp(surface_hover(), cancel_lit))
                    .stroke(1.0, border_subtle())
                    .scale(cancel_press)
                    .child(icon("close", 12.0, accent()))
                    .child(text(crate::i18n::tr(format!("Downloading ({downloading_count}) · Cancel").into()).into_owned(), bold(13.0, text_color())));
                let has_controls = !this.offline_songs.is_empty() || downloading_count > 0;
                let controls = row()
                    .self_start()
                    .gap(8.0)
                    .align_center()
                    .margin(18.0, 0.0, 12.0, 0.0)
                    .child_if(!visible_off_idx.is_empty(), || play)
                    .child_if(!visible_off_idx.is_empty(), || shuffle)
                    .child_if(downloading_count > 0, || cancel);
                page = page.child_if(has_controls, || controls);
                if let Some(search) = offline_search_el {
                    let chip_labels: Vec<&'static str> = offline_filter_opts.iter().map(|o| o.label()).collect();
                    let active_chip = offline_filter_opts.iter().position(|&opt| opt == this.offline_filter);
                    let chips = (chip_labels.len() > 1).then(|| filter_bar::filter_chips(ui, id("lib-off-filter-drop"), "lib-off-filter-chip", &chip_labels, active_chip));
                    let count = filter_bar::count_badge(ui, id("lib-off-count"), visible_off_idx.len(), this.offline_songs.len());
                    let sort_pill = filter_bar::sort_pill(
                        ui,
                        id("lib-off-sort"),
                        this.offline_sort.label_with_default("Recent"),
                        this.offline_sort != SongSort::Custom || this.offline_sort_desc,
                        this.offline_sort_desc,
                        this.offline_sort_menu_open,
                    );
                    page = page.child(
                        row()
                            .w_full()
                            .wrap()
                            .align_center()
                            .gap(8.0)
                            .margin(0.0, 0.0, 10.0, 0.0)
                            .child(search)
                            .child_opt(chips)
                            .child(div().grow(1.0))
                            .child_opt(count)
                            .child(sort_pill),
                    );
                }
                if !this.offline_songs.is_empty() && visible_off_idx.is_empty() {
                    let empty_reset = id("lib-off-empty-reset");
                    let er_lit = hover(ui, empty_reset);
                    page = page.child(
                        row()
                            .gap(10.0)
                            .align_center()
                            .margin(14.0, 0.0, 0.0, 4.0)
                            .child(text("No songs match your filter.", font(14.0, text_tertiary())))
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
                    );
                } else {
                    page = page.child(song_list_indexed(ui, covers, &this.offline_songs, &visible_off_idx, SongListOpts { max: 1000, width, key: "lib-offline-row", more_key: "lib-offline-more", smart_ids: Some(&this.smart_offline_ids) }, &mut action));
                }
                if this.offline_songs.is_empty() && downloading_count == 0 {
                    page = page.child(text("Downloaded songs show up here for offline playback. Click the download button on the player bar or any song menu.", font(14.0, text_tertiary())).margin(18.0, 0.0, 0.0, 4.0));
                }
            }
            FILTER_HISTORY => {
                let query_folded = fold_phrase(&this.history_query);
                let visible_hist_idx: Vec<usize> = snap
                    .recent_songs
                    .iter()
                    .enumerate()
                    .filter(|(_, s)| filter_bar::song_matches_query(s, &query_folded))
                    .map(|(i, _)| i)
                    .collect();
                if let Some(search) = history_search_el {
                    let count = filter_bar::count_badge(ui, id("lib-hist-count"), visible_hist_idx.len(), snap.recent_songs.len());
                    page = page.child(
                        row()
                            .w_full()
                            .align_center()
                            .gap(8.0)
                            .margin(16.0, 0.0, 10.0, 0.0)
                            .child(search)
                            .child(div().grow(1.0))
                            .child_opt(count),
                    );
                }
                if !snap.recent_songs.is_empty() && visible_hist_idx.is_empty() {
                    page = page.child(text("No songs match your filter.", font(14.0, text_tertiary())).margin(14.0, 0.0, 0.0, 4.0));
                } else {
                    page = page.child(song_list_indexed(ui, covers, &snap.recent_songs, &visible_hist_idx, SongListOpts { max: 200, width, key: "lib-history", more_key: "lib-history-more", smart_ids: None }, &mut action).margin(if query_folded.is_empty() && snap.recent_songs.len() <= 1 { 18.0 } else { 0.0 }, 0.0, 0.0, 0.0));
                }
                if snap.recent_songs.is_empty() {
                    page = page.child(text("What you play shows up here.", font(14.0, text_tertiary())).margin(18.0, 0.0, 0.0, 4.0));
                }
            }
            FILTER_SERVERS => {
                let mut next_browse: Option<(String, String)> = None;
                let enabled_accounts: Vec<&RemoteAccountSummary> =
                    this.remote_accounts.iter().filter(|a| a.account.enabled).collect();
                if enabled_accounts.is_empty() {
                    let add_id = id("lib-srv-add");
                    if ui.clicked(add_id) {
                        action = LibraryAction::OpenMediaServers;
                    }
                    let ah = hover(ui, add_id);
                    let ap = bounce(ui, add_id, 1.0, 0.95);
                    page = page.child(
                        col()
                            .w_full()
                            .pad(28.0, 22.0, 28.0, 22.0)
                            .gap(10.0)
                            .margin(18.0, 0.0, 0.0, 0.0)
                            .radius(16.0)
                            .bg(surface())
                            .stroke(1.0, border_subtle())
                            .align_center()
                            .child(icon("link", 24.0, text_tertiary()))
                            .child(text("No media servers connected", bold(15.0, text_color())))
                            .child(text("Connect OpenSubsonic, Jellyfin, Emby, WebDAV, Plex, DLNA, or Radio & Podcasts in Settings.", font(12.5, text_secondary())))
                            .child(
                                row()
                                    .id(add_id)
                                    .h(34.0)
                                    .px(16.0)
                                    .radius(999.0)
                                    .center()
                                    .bg(accent().with_alpha(0.92 + 0.08 * ah))
                                    .scale(ap)
                                    .child(text("Add media server", bold(12.5, accent_ink()).lines(1))),
                            ),
                    );
                } else {
                    let active_id = this
                        .remote_active
                        .clone()
                        .or_else(|| enabled_accounts.first().map(|a| a.account.id.clone()))
                        .unwrap_or_default();
                    let active_drop_id = enabled_accounts
                        .iter()
                        .position(|a| a.account.id == active_id)
                        .map(|i| id_at("lib-srv-tab", i));
                    let srv_drop = droplet(ui, id("lib-srv-drop"), active_drop_id, None, DropletStyle::pill(999.0));
                    let mut switcher = row().gap(6.0).wrap().align_center().child(srv_drop.layer);
                    for (i, acc) in enabled_accounts.iter().enumerate() {
                        let tid = id_at("lib-srv-tab", i);
                        let is_act = acc.account.id == active_id;
                        if ui.clicked(tid) && !is_act {
                            next_browse = Some((acc.account.id.clone(), String::new()));
                        }
                        let act_t = ui.active_t(tid, is_act);
                        let th = hover(ui, tid);
                        let bg = if is_act && !srv_drop.active_drawn {
                            pill_active()
                        } else if is_act {
                            Color::TRANSPARENT
                        } else {
                            surface_hover().with_alpha(0.5 + 0.4 * th)
                        };
                        switcher = switcher.child(
                            row()
                                .id(tid)
                                .h(30.0)
                                .px(12.0)
                                .gap(6.0)
                                .radius(999.0)
                                .align_center()
                                .bg(bg)
                                .child(icon("link", 12.0, text_secondary().lerp(text_color(), act_t)))
                                .child(text_raw(acc.account.name.clone(), bold(12.0, text_secondary().lerp(text_color(), act_t.max(th * 0.6))).lines(1))),
                        );
                    }
                    let cfg_id = id("lib-srv-settings");
                    if ui.clicked(cfg_id) {
                        action = LibraryAction::OpenMediaServers;
                    }
                    let cfgh = hover(ui, cfg_id);
                    let ref_id = id("lib-srv-refresh");
                    let refh = hover(ui, ref_id);
                    if ui.clicked(ref_id) {
                        next_browse = Some((active_id.clone(), this.remote_query.clone()));
                    }
                    let search_q_clone = this.remote_query.clone();
                    let search_box = row()
                        .grow(1.0)
                        .min_w(160.0)
                        .max_w(320.0)
                        .child({
                            let mut buf = {
                                let mem = ui.memory::<String>(id("lib-srv-query-buf"));
                                if mem.is_empty() && !search_q_clone.is_empty() {
                                    *mem = search_q_clone.clone();
                                }
                                mem.clone()
                            };
                            let (el, edited, submitted) = text_field(
                                ui,
                                id("lib-srv-search"),
                                &mut buf,
                                TextFieldOpts {
                                    placeholder: "Search server library",
                                    max_len: 80,
                                    icon: Some("search"),
                                    height: 34.0,
                                    radius: 17.0,
                                    font_size: 12.5,
                                    ..TextFieldOpts::default()
                                },
                            );
                            if edited {
                                *ui.memory::<String>(id("lib-srv-query-buf")) = buf.clone();
                            }
                            if submitted {
                                next_browse = Some((active_id.clone(), buf));
                            }
                            el
                        });
                    page = page.child(
                        row()
                            .w_full()
                            .wrap()
                            .align_center()
                            .justify_between()
                            .gap(10.0)
                            .margin(16.0, 0.0, 12.0, 0.0)
                            .child(switcher)
                            .child(
                                row()
                                    .gap(6.0)
                                    .align_center()
                                    .child(search_box)
                                    .child(
                                        row()
                                            .id(ref_id)
                                            .h(34.0)
                                            .px(12.0)
                                            .radius(17.0)
                                            .center()
                                            .bg(surface().lerp(surface_hover(), refh))
                                            .stroke(1.0, border_subtle())
                                            .child(text(if this.remote_loading { "Loading..." } else { "Refresh" }, bold(12.0, text_color()).lines(1))),
                                    )
                                    .child(
                                        row()
                                            .id(cfg_id)
                                            .size(34.0, 34.0)
                                            .radius(17.0)
                                            .center()
                                            .bg(surface().lerp(surface_hover(), cfgh))
                                            .stroke(1.0, border_subtle())
                                            .child(icon("settings", 14.0, text_secondary().lerp(text_color(), cfgh))),
                                    ),
                            ),
                    );
                    if let Some(next_req) = next_browse {
                        action = LibraryAction::BrowseRemote { account_id: next_req.0, query: next_req.1 };
                    }
                    match &this.remote_data {
                        None if this.remote_loading => {
                            page = page.child(text("Loading server library…", font(13.5, text_tertiary())).margin(12.0, 0.0, 0.0, 4.0));
                        }
                        None => {
                            page = page.child(text("Choose a server or click Refresh to browse.", font(13.5, text_tertiary())).margin(12.0, 0.0, 0.0, 4.0));
                        }
                        Some(Err(err)) => {
                            page = page.child(text_raw(err.clone(), font(13.5, text_secondary())).margin(12.0, 0.0, 0.0, 4.0));
                        }
                        Some(Ok(data)) => {
                            if !data.albums.is_empty() {
                                let mut alb_grid = row().wrap().align_start().gap(TILE_GAP);
                                for (i, alb) in data.albums.iter().enumerate() {
                                    let tid = id_at("lib-srv-alb", i);
                                    if ui.clicked(tid) {
                                        action = LibraryAction::Open(Opened {
                                            id: CollectionId::Album(alb.browse_id.clone()),
                                            title: alb.title.clone(),
                                            cover: (!alb.thumbnail.is_empty()).then(|| alb.thumbnail.clone()),
                                        });
                                    }
                                    let ah = hover(ui, tid);
                                    let art = if let Some(img) = covers.get(&alb.thumbnail, ART_SIZE, ART_SIZE) {
                                        image(img).size(ART_SIZE, ART_SIZE).radius(ART_RADIUS)
                                    } else {
                                        row().size(ART_SIZE, ART_SIZE).radius(ART_RADIUS).center().bg(panel()).child(icon("album", 28.0, text_tertiary()))
                                    };
                                    let sub_txt = alb.artists.first().map(|a| a.name.as_str()).unwrap_or("Album");
                                    alb_grid = alb_grid.child(
                                        col()
                                            .id(tid)
                                            .w(TILE_W)
                                            .pad(TILE_PAD, TILE_PAD, 10.0, TILE_PAD)
                                            .gap(6.0)
                                            .radius(14.0)
                                            .bg(surface().lerp(surface_hover(), ah))
                                            .stroke(1.0, border_subtle())
                                            .child(art)
                                            .child(text_raw(alb.title.clone(), bold(13.0, text_color()).lines(1)))
                                            .child(text_raw(sub_txt.to_string(), font(11.5, text_secondary()).lines(1))),
                                    );
                                }
                                page = page
                                    .child(text("Albums", bold(16.0, text_color())).margin(8.0, 0.0, 10.0, 4.0))
                                    .child(alb_grid);
                            }
                            if !data.playlists.is_empty() {
                                let mut pl_grid = row().wrap().align_start().gap(TILE_GAP);
                                for (i, pl) in data.playlists.iter().enumerate() {
                                    let tid = id_at("lib-srv-pl", i);
                                    if ui.clicked(tid) {
                                        action = LibraryAction::Open(Opened {
                                            id: CollectionId::Playlist(pl.id.clone()),
                                            title: pl.title.clone(),
                                            cover: pl.thumbnail.clone(),
                                        });
                                    }
                                    let ph = hover(ui, tid);
                                    let art = if let Some(img) = pl.thumbnail.as_deref().and_then(|u| covers.get(u, ART_SIZE, ART_SIZE)) {
                                        image(img).size(ART_SIZE, ART_SIZE).radius(ART_RADIUS)
                                    } else {
                                        row().size(ART_SIZE, ART_SIZE).radius(ART_RADIUS).center().bg(panel()).child(icon("playlistPlay", 28.0, text_tertiary()))
                                    };
                                    pl_grid = pl_grid.child(
                                        col()
                                            .id(tid)
                                            .w(TILE_W)
                                            .pad(TILE_PAD, TILE_PAD, 10.0, TILE_PAD)
                                            .gap(6.0)
                                            .radius(14.0)
                                            .bg(surface().lerp(surface_hover(), ph))
                                            .stroke(1.0, border_subtle())
                                            .child(art)
                                            .child(text_raw(pl.title.clone(), bold(13.0, text_color()).lines(1)))
                                            .child(text_raw(pl.song_count_text.clone().unwrap_or_else(|| "Playlist".into()), font(11.5, text_secondary()).lines(1))),
                                    );
                                }
                                page = page
                                    .child(text("Playlists", bold(16.0, text_color())).margin(18.0, 0.0, 10.0, 4.0))
                                    .child(pl_grid);
                            }
                            if !data.songs.is_empty() {
                                let all_idx: Vec<usize> = (0..data.songs.len()).collect();
                                page = page
                                    .child(text("Tracks", bold(16.0, text_color())).margin(18.0, 0.0, 8.0, 4.0))
                                    .child(song_list_indexed(ui, covers, &data.songs, &all_idx, SongListOpts { max: 100, width, key: "lib-srv-song", more_key: "lib-srv-song-more", smart_ids: None }, &mut action));
                            }
                            if data.albums.is_empty() && data.playlists.is_empty() && data.songs.is_empty() {
                                page = page.child(text("No items found on this server.", font(14.0, text_tertiary())).margin(18.0, 0.0, 0.0, 4.0));
                            }
                        }
                    }
                }
            }
            _ => {
                let mut remote = row().wrap().align_start().gap(TILE_GAP).margin(18.0, 0.0, 0.0, 0.0);
                for (i, playlist) in snap.device_playlists.iter().enumerate() {
                    let choice = this.device_choices.get(i).and_then(Option::as_ref);
                    remote = remote.child(device_tile(ui, covers, playlist, choice, i, &mut action));
                }
                page = page.child(remote);
                if snap.device_playlists.is_empty() {
                    page = page.child(text("Pair your phone in Settings, Device integration, and its playlists show up here.", font(14.0, text_tertiary())).margin(18.0, 0.0, 0.0, 4.0));
                }
            }
        }

        let liked_drag_overlay = if this.filter == FILTER_LIKED && !this.liked_is_filtered_or_sorted() {
            build_liked_drag_overlay(ui, covers, &snap.liked_songs, DragOverlayArgs { frame, area, width, drag: liked_drag, animations, glass })
        } else {
            let pocket = ui.memory::<LikedPocketAnim>(id("lib-liked-pocket-y"));
            pocket.was_dragging = false;
            None
        };

        let pl_sort_labels: Vec<&'static str> = PlaylistSort::ALL.iter().map(|o| o.label()).collect();
        let pl_sort_idx = PlaylistSort::ALL.iter().position(|&o| o == this.playlist_sort).unwrap_or(0);
        let pl_sort_menu = filter_bar::sort_popover(
            ui,
            SortMenuSpec {
                menu_id: id("lib-pl-sort-menu"),
                trigger_id: id("lib-pl-sort"),
                open_flag_id: id("lib-pl-sort-menu-open"),
                drop_id: id("lib-pl-sort-drop"),
                dir_drop_id: id("lib-pl-sort-dir-drop"),
                opt_prefix: "lib-pl-sort-opt",
                asc_id: id("lib-pl-sort-asc"),
                desc_id: id("lib-pl-sort-desc"),
                options: &pl_sort_labels,
                active_idx: pl_sort_idx,
                desc: this.playlist_sort_desc,
                open: this.filter == FILTER_PLAYLISTS && this.playlist_sort_menu_open,
                width: SORT_MENU_W,
                area,
                fallback_pos: (frame.top + 140.0, (frame.content_x + 220.0).min((area.w - SORT_MENU_W - 8.0).max(8.0))),
                animations,
                glass,
            },
        );
        let ar_sort_labels: Vec<&'static str> = ArtistSort::ALL.iter().map(|o| o.label()).collect();
        let ar_sort_idx = ArtistSort::ALL.iter().position(|&o| o == this.artist_sort).unwrap_or(0);
        let ar_sort_menu = filter_bar::sort_popover(
            ui,
            SortMenuSpec {
                menu_id: id("lib-ar-sort-menu"),
                trigger_id: id("lib-ar-sort"),
                open_flag_id: id("lib-ar-sort-menu-open"),
                drop_id: id("lib-ar-sort-drop"),
                dir_drop_id: id("lib-ar-sort-dir-drop"),
                opt_prefix: "lib-ar-sort-opt",
                asc_id: id("lib-ar-sort-asc"),
                desc_id: id("lib-ar-sort-desc"),
                options: &ar_sort_labels,
                active_idx: ar_sort_idx,
                desc: this.artist_sort_desc,
                open: this.filter == FILTER_ARTISTS && this.artist_sort_menu_open,
                width: SORT_MENU_W,
                area,
                fallback_pos: (frame.top + 140.0, (area.w - frame.gutter - SORT_MENU_W).max(8.0)),
                animations,
                glass,
            },
        );
        let liked_sort_labels: Vec<&'static str> = SongSort::ALL.iter().map(|o| o.label()).collect();
        let liked_sort_idx = SongSort::ALL.iter().position(|&o| o == this.liked_sort).unwrap_or(0);
        let liked_sort_menu = filter_bar::sort_popover(
            ui,
            SortMenuSpec {
                menu_id: id("lib-liked-sort-menu"),
                trigger_id: id("lib-liked-sort"),
                open_flag_id: id("lib-liked-sort-menu-open"),
                drop_id: id("lib-liked-sort-drop"),
                dir_drop_id: id("lib-liked-sort-dir-drop"),
                opt_prefix: "lib-liked-sort-opt",
                asc_id: id("lib-liked-sort-asc"),
                desc_id: id("lib-liked-sort-desc"),
                options: &liked_sort_labels,
                active_idx: liked_sort_idx,
                desc: this.liked_sort_desc,
                open: this.filter == FILTER_LIKED && this.liked_sort_menu_open,
                width: 196.0,
                area,
                fallback_pos: (frame.top + 140.0, (area.w - frame.gutter - 196.0).max(8.0)),
                animations,
                glass,
            },
        );
        let off_sort_labels: Vec<&'static str> = SongSort::ALL.iter().map(|o| o.label_with_default("Recent")).collect();
        let off_sort_idx = SongSort::ALL.iter().position(|&o| o == this.offline_sort).unwrap_or(0);
        let offline_sort_menu = filter_bar::sort_popover(
            ui,
            SortMenuSpec {
                menu_id: id("lib-off-sort-menu"),
                trigger_id: id("lib-off-sort"),
                open_flag_id: id("lib-off-sort-menu-open"),
                drop_id: id("lib-off-sort-drop"),
                dir_drop_id: id("lib-off-sort-dir-drop"),
                opt_prefix: "lib-off-sort-opt",
                asc_id: id("lib-off-sort-asc"),
                desc_id: id("lib-off-sort-desc"),
                options: &off_sort_labels,
                active_idx: off_sort_idx,
                desc: this.offline_sort_desc,
                open: this.filter == FILTER_DOWNLOADED && this.offline_sort_menu_open,
                width: 196.0,
                area,
                fallback_pos: (frame.top + 140.0, (area.w - frame.gutter - 196.0).max(8.0)),
                animations,
                glass,
            },
        );

        let sticky_overlay = (reveal_t > 0.005).then(|| {
            let (cp_play, cp_shuf) = match sticky_compact_controls {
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

            let pl_section = sticky_pl_bar.map(|pb| {
                pb.no_shrink().pad(STICKY_SUB_PAD_TOP, frame.gutter, STICKY_SUB_PAD_BOTTOM, frame.content_x)
            });

            // ONE unified glass surface across all docked sticky rows eliminates the horizontal blur seam
            let expanding_h = sticky_expanding_height(
                STICKY_COMPACT_H,
                &[
                    (toolbar_sticky, cached_toolbar_h + STICKY_TAB_PAD_TOP + STICKY_TAB_PAD_BOTTOM, tab_bg_t),
                    (sub_bar_sticky, cached_pl_bar_h + STICKY_SUB_PAD_TOP + STICKY_SUB_PAD_BOTTOM, sub_bg_t),
                ],
            );
            let (sticky_bg, sticky_line) = sticky_glass_layers(glass, reveal_t, expanding_h);

            col()
                .absolute(Some(0.0), Some(0.0), None, Some(0.0))
                .w_full()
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
                .child_opt(pl_sort_menu)
                .child_opt(ar_sort_menu)
                .child_opt(liked_sort_menu)
                .child_opt(offline_sort_menu)
                .child_opt(overlay),
            action,
        )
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

fn heading<'a>(words: &'static str) -> El<'a> {
    text(words, bold(18.0, text_secondary())).margin(22.0, 0.0, 10.0, 0.0)
}

fn source_heading<'a>(glyph: &'static str, words: &'static str) -> El<'a> {
    row()
        .gap(7.0)
        .align_center()
        .margin(22.0, 0.0, 10.0, 0.0)
        .child(icon(glyph, 16.0, text_secondary()))
        .child(text(words, bold(18.0, text_secondary())))
}

// compact bento recap card: plays, minutes, top artists and small stacked covers
fn stats_card<'a>(covers: &mut Covers<'_>, snap: &'a LibrarySnapshot, width: f32) -> El<'a> {
    let recap = &snap.recap;
    let hours = recap.minutes / 60;
    let time = if hours > 0 { format!("{hours}h {}m", recap.minutes % 60) } else { format!("{}m", recap.minutes) };
    let big = |value: String, label: &'static str| col().gap(2.0).child(text(value, bold(26.0, text_color()))).child(text(label, font(12.0, text_secondary())));
    let artists = recap.top_artists.iter().take(3).map(|a| a.name.as_str()).collect::<Vec<_>>().join(" · ");
    let mut stack = row().gap(-12.0).align_center();
    for entry in recap.top_songs.iter().take(5) {
        let art = covers.get(&entry.song.thumbnail, 52.0, 52.0);
        let tile = match art {
            Some(img) => crate::ui::image(img).size(52.0, 52.0).radius(10.0),
            None => div().size(52.0, 52.0).radius(10.0).bg(surface_hover()),
        };
        stack = stack.child(tile.stroke(2.0, surface()));
    }
    let wide = width > 680.0;
    let numbers = row().gap(28.0).child(big(recap.plays.to_string(), "plays")).child(big(time, "listened"));
    let words = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(8.0)
        .child(text(crate::i18n::tr(format!("{} so far", recap.month_label).into()), bold(12.0, text_secondary())))
        .child(numbers)
        .child_if(!artists.is_empty(), || text(crate::i18n::tr(format!("Most played: {artists}").into()), font(12.5, text_secondary()).lines(1)));
    let body = if wide { row().w_full().gap(20.0).align_center().child(words).child(stack) } else { row().w_full().child(words) };
    col().w_full().p(16.0).radius(14.0).bg(surface()).stroke(1.0, border_subtle()).child(body)
}

// compact bento shortcut cards
fn category_cards<'a>(ui: &mut Ui, snap: &'a LibrarySnapshot, action: &mut LibraryAction) -> El<'a> {
    let artist_text = match snap.followed_artists.len() {
        0 => crate::i18n::tr_str("No artists yet").to_string(),
        1 => crate::i18n::tr_str("1 artist").to_string(),
        n => crate::i18n::tr(format!("{n} artists").into()).into_owned(),
    };
    let mut cards: Vec<(&'static str, &'static str, String, usize)> = vec![
        ("heartFilled", "Liked songs", song_count(snap.liked_songs.len()), FILTER_LIKED),
        (
            "libraryFilled",
            "Playlists",
            format!("{} playlists", snap.playlists.len() + snap.device_playlists.iter().filter(|p| p.in_my_playlists).count() + snap.saved_collections.len()),
            FILTER_PLAYLISTS,
        ),
        ("artist", "Artists", artist_text, FILTER_ARTISTS),
        ("clock", "Played lately", song_count(snap.recent_songs.len()), FILTER_HISTORY),
    ];
    if !snap.device_playlists.is_empty() {
        cards.push(("phone", "From devices", format!("{} playlists", snap.device_playlists.len()), FILTER_DEVICES));
    }
    let unseen_artists = snap.unseen_release_count();
    let mut grid = row().w_full().gap(10.0).wrap();
    for (k, (glyph, title, count, filter)) in cards.into_iter().enumerate() {
        let me = id_at("lib-cat", k);
        if ui.clicked(me) {
            *action = LibraryAction::Filter(filter);
        }
        let lit = hover(ui, me);
        let press = bounce(ui, me, 1.0, 0.97);
        let drop_here = ui.is_song_drag_active() && k == 0 && ui.pointer_in(me);
        let has_dot = filter == FILTER_ARTISTS && unseen_artists > 0;
        let icon_box = row()
            .size(36.0, 36.0)
            .radius(10.0)
            .center()
            .no_shrink()
            .bg(surface_hover())
            .child(icon(glyph, 16.0, text_color()))
            .child_if(has_dot, || {
                div()
                    .absolute(Some(-2.0), Some(-2.0), None, None)
                    .size(9.0, 9.0)
                    .radius(4.5)
                    .bg(accent())
                    .stroke(1.5, surface())
            });
        grid = grid.child(
            row()
                .id(me)
                .w(0.0)
                .grow(1.0)
                .min_w(160.0)
                .h(76.0)
                .px(14.0)
                .gap(12.0)
                .align_center()
                .radius(14.0)
                .bg(if drop_here { pill_active() } else { surface().lerp(surface_hover(), lit) })
                .stroke(if drop_here { 2.0 } else { 1.0 }, if drop_here { accent() } else { border_subtle() })
                .scale(if drop_here { 1.03 } else { press })
                .child(icon_box)
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(text(title, bold(14.5, text_color()).lines(1)))
                        .child(text(count, font(12.0, text_secondary()).lines(1))),
                ),
        );
    }
    grid
}

// unified 48px track table rows with optional album column on wide viewports and ••• menu
fn liked_song_list<'a>(
    ui: &mut Ui,
    covers: &mut Covers<'_>,
    songs: &'a [SongItem],
    opts: LikedListOpts<'_>,
    action: &mut LibraryAction,
) -> El<'a> {
    let LikedListOpts { max, width, drag, animations } = opts;
    let show_album = width >= 720.0;
    let album_w = (width * 0.24).clamp(130.0, 220.0);
    let lift_t = ui.flag(id("lib-liked-drag-lift"), drag.dragging.is_some(), if animations { 0.22 } else { 0.0 });
    let total = songs.len().min(max);
    let list_sensor = id("lib-liked-list-box");
    let (start, end, top_h, bot_h) = super::virtual_row_range(ui.rect(id("library")), ui.rect(list_sensor), total, LIKED_ROW_H, 2.0, 8);
    let hovered_row = (drag.dragging.is_none()).then(|| {
        (start..end).find_map(|i| {
            let me = id_at("lib-liked-row", i);
            (ui.hovered(me) || ui.hovered(id_at("lib-liked-more", i)) || ui.hovered(id_at("lib-liked-grip", i))).then_some(me)
        })
    }).flatten();
    let h_drop = hover_droplet(ui, id("lib-liked-hover-drop"), hovered_row, None, DropletStyle::hover(10.0));
    let mut list = col().sensor(list_sensor).w_full().gap(2.0).child(h_drop.layer);
    if top_h > 0.0 {
        list = list.child(div().w_full().h(top_h).no_shrink());
    }
    for (i, song) in songs[start..end].iter().enumerate().map(|(k, s)| (start + k, s)) {
        if drag.lifts(i) {
            let _ = ui.reorder_spring_shift(drag, i, id(&song.id), LIKED_STRIDE, LIKED_POCKET_EXPAND * lift_t, animations);
            list = list.child(div().w_full().h(LIKED_ROW_H).no_shrink());
            continue;
        }
        let me = id_at("lib-liked-row", i);
        let more = id_at("lib-liked-more", i);
        let grip = id_at("lib-liked-grip", i);
        let lit = hover(ui, me).max(hover(ui, more)).max(hover(ui, grip));
        let m_lit = hover(ui, more);
        let grip_lit = hover(ui, grip);
        if ui.clicked(me) && !drag.suppresses_click() {
            if ui.input.cmd || ui.input.shift {
                *action = LibraryAction::MultiSelect {
                    songs: songs.to_vec(),
                    index: i,
                    cmd: ui.input.cmd,
                    shift: ui.input.shift,
                };
            } else {
                *action = LibraryAction::Play(songs.to_vec(), i);
            }
        }
        if (ui.context_clicked(me) || ui.clicked(more)) && !drag.suppresses_click() {
            *action = LibraryAction::Menu(YTItem::Song(song.clone()));
        }
        let selected = ui.is_song_selected(&song.id);
        let art = match covers.get(&song.thumbnail, 40.0, 40.0) {
            Some(img) => crate::ui::image(img).size(40.0, 40.0).radius(8.0).no_shrink(),
            None => div().size(40.0, 40.0).radius(8.0).bg(surface()).no_shrink(),
        };
        let album_name = song.album.as_ref().map(|a| a.name.as_str()).filter(|n| !n.is_empty()).unwrap_or("");
        let dur = song.duration.filter(|&d| d > 0).map(|d| format!("{}:{:02}", d / 60, d % 60));
        let hold_p = drag.holding.and_then(|(idx, p)| (idx == i).then_some(p));
        let row_bg = if let Some(p) = hold_p {
            surface_hover().with_alpha((0.55 + 0.35 * p).min(1.0))
        } else if selected {
            pill_active()
        } else if h_drop.active_drawn {
            Color::TRANSPARENT
        } else {
            surface_hover().with_alpha(lit)
        };
        let row_stroke = if !selected && hold_p.is_none() && !h_drop.active_drawn {
            border_glass().with_alpha(border_glass().a * lit)
        } else {
            Color::TRANSPARENT
        };
        let idx_el = if selected {
            row().w(26.0).no_shrink().justify_center().child(icon("check", 13.0, accent()))
        } else {
            row().w(26.0).no_shrink().justify_center().child(text(format!("{:02}", i + 1), mono(11.0, text_tertiary())))
        };
        let mut line = row()
            .id(me)
            .w_full()
            .h(LIKED_ROW_H)
            .no_shrink()
            .px(6.0)
            .gap(10.0)
            .radius(10.0)
            .align_center()
            .bg(row_bg)
            .stroke(1.0, row_stroke)
            .child(idx_el)
            .child(art)
            .child(col().grow(1.0).min_w(0.0).gap(2.0).child(text_raw(song.title.as_str(), font(13.5, text_color()).lines(1))).child(text(song.artist_names(), font(12.0, text_secondary()).lines(1))))
            .child_if(show_album, || {
                row()
                    .w(album_w)
                    .no_shrink()
                    .min_w(0.0)
                    .clip()
                    .child(text(album_name.to_string(), font(12.0, text_secondary()).lines(1)).grow(1.0).min_w(0.0))
            })
            .child(
                row()
                    .w(44.0)
                    .no_shrink()
                    .justify_end()
                    .child_opt(dur.map(|d| text(d, mono(11.5, text_tertiary()).lines(1)).no_shrink())),
            )
            .child(
                row()
                    .id(more)
                    .size(28.0, 28.0)
                    .radius(8.0)
                    .center()
                    .no_shrink()
                    .opacity(if lit > 0.01 { lit } else { 0.35 })
                    .bg(surface_hover().with_alpha(m_lit))
                    .child(icon("more", 14.0, text_secondary().lerp(text_color(), m_lit))),
            )
            .child(
                row()
                    .id(grip)
                    .w(LIKED_GRIP_W)
                    .h(28.0)
                    .no_shrink()
                    .radius(8.0)
                    .center()
                    .bg(surface_hover().with_alpha(grip_lit))
                    .child(icon("list", 14.0, text_tertiary().lerp(text_color(), lit.max(grip_lit)))),
            );
        if let Some(p) = hold_p {
            line = line.stroke(1.0, border_glass().with_alpha(0.5 * p)).scale(1.0 - 0.012 * p);
        }
        let shift = ui.reorder_spring_shift(drag, i, id(&song.id), LIKED_STRIDE, LIKED_POCKET_EXPAND * lift_t, animations);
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
        list = list.child(line.offset(0.0, shift));
    }
    if bot_h > 0.0 {
        list = list.child(div().w_full().h(bot_h).no_shrink());
    }
    if let (Some((from, _, _)), Some(ptr)) = (drag.dragging, drag.pointer) {
        if drag.drag_dx.abs() > 70.0 && !ui.pointer_in(id("library")) {
            if let Some(song) = songs.get(from).cloned() {
                *action = LibraryAction::HandoffDrag(song, ptr);
            }
        }
    }
    list
}

fn build_liked_drag_overlay<'a>(
    ui: &mut Ui,
    covers: &mut Covers<'_>,
    songs: &'a [SongItem],
    args: DragOverlayArgs<'_>,
) -> Option<El<'a>> {
    let DragOverlayArgs { frame, area, width, drag, animations, glass } = args;
    let Some((from, to, _)) = drag.dragging else {
        let pocket = ui.memory::<LikedPocketAnim>(id("lib-liked-pocket-y"));
        pocket.was_dragging = false;
        return None;
    };
    let song = songs.get(from)?;
    let anchor_y = drag.grab_row_y.map(|y| y - area.y)?;
    let target_y = anchor_y + (to as f32 - from as f32) * LIKED_STRIDE - drag.scroll_delta;
    let dt = ui.dt();
    let mut pocket = *ui.memory::<LikedPocketAnim>(id("lib-liked-pocket-y"));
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
    *ui.memory::<LikedPocketAnim>(id("lib-liked-pocket-y")) = pocket;

    let lift_t = ui.flag(id("lib-liked-drag-lift"), true, if animations { 0.22 } else { 0.0 });
    let row_x = frame.content_x;
    let row_w = width.max(120.0);
    let pocket_h = LIKED_ROW_H + LIKED_POCKET_EXPAND * lift_t;
    let pocket_top = py_slot - LIKED_POCKET_EXPAND * 0.5 * lift_t;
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
    let album_w = (width * 0.24).clamp(130.0, 220.0);
    let card_y = (anchor_y + drag.pointer_dy).clamp(0.0, (area.h - LIKED_ROW_H).max(0.0));
    let sway_x = (drag.drag_dx * 0.10).clamp(-10.0, 10.0);
    let art = match covers.get(&song.thumbnail, 40.0, 40.0) {
        Some(img) => crate::ui::image(img).size(40.0, 40.0).radius(8.0).no_shrink(),
        None => div().size(40.0, 40.0).radius(8.0).bg(surface()).no_shrink(),
    };
    let album_name = song.album.as_ref().map(|a| a.name.as_str()).filter(|n| !n.is_empty()).unwrap_or("");
    let dur = song.duration.filter(|&d| d > 0).map(|d| format!("{}:{:02}", d / 60, d % 60));
    let mut card = row()
        .absolute(Some(card_y), None, None, Some(row_x + sway_x))
        .w(row_w)
        .h(LIKED_ROW_H)
        .px(6.0)
        .gap(10.0)
        .radius(12.0)
        .align_center()
        .bg(if glass { glass_tint() } else { LIKED_LIFTED })
        .stroke(1.0, border_glass())
        .scale(1.0 + 0.015 * lift_t)
        .shadow(14.0 * lift_t, 32.0 * lift_t, Color::BLACK.with_alpha(0.55 * lift_t))
        .child(row().w(26.0).no_shrink().justify_center().child(text((to + 1).to_string(), bold(11.5, accent()))))
        .child(art)
        .child(col().grow(1.0).min_w(0.0).gap(2.0).child(text_raw(song.title.as_str(), bold(13.5, text_color()).lines(1))).child(text(song.artist_names(), font(12.0, text_secondary()).lines(1))))
        .child_if(show_album, || {
            row()
                .w(album_w)
                .no_shrink()
                .min_w(0.0)
                .clip()
                .child(text(album_name.to_string(), font(12.0, text_secondary()).lines(1)).grow(1.0).min_w(0.0))
        })
        .child(
            row()
                .w(44.0)
                .no_shrink()
                .justify_end()
                .child_opt(dur.map(|d| text(d, font(11.0, text_tertiary()).lines(1)).no_shrink())),
        )
        .child(div().size(28.0, 28.0).no_shrink())
        .child(row().w(LIKED_GRIP_W).h(28.0).no_shrink().center().child(icon("list", 14.0, text_color())));
    if glass {
        card = card.glass(GLASS_BLUR, GLASS_SATURATION);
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
            .bg(if glass { glass_tint() } else { LIKED_LIFTED })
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

fn song_list_indexed<'a>(
    ui: &mut Ui,
    covers: &mut Covers<'_>,
    songs: &'a [SongItem],
    indices: &[usize],
    opts: SongListOpts<'_>,
    action: &mut LibraryAction,
) -> El<'a> {
    let SongListOpts { max, width, key, more_key, smart_ids } = opts;
    let show_album = width >= 720.0;
    let album_w = (width * 0.24).clamp(130.0, 220.0);
    let total = indices.len().min(max);
    let list_sensor = sub(id(key), 77);
    let (start, end, top_h, bot_h) = super::virtual_row_range(ui.rect(id("library")), ui.rect(list_sensor), total, 48.0, 2.0, 8);
    let hovered_row = (start..end).find_map(|pos| {
        let me = id_at(key, pos);
        (ui.hovered(me) || ui.hovered(id_at(more_key, pos))).then_some(me)
    });
    let h_drop = hover_droplet(ui, sub(id(key), 78), hovered_row, None, DropletStyle::hover(10.0));
    let mut list = col().sensor(list_sensor).w_full().gap(2.0).child(h_drop.layer);
    if top_h > 0.0 {
        list = list.child(div().w_full().h(top_h).no_shrink());
    }
    for (pos, &orig_idx) in indices[start..end].iter().enumerate().map(|(k, idx)| (start + k, idx)) {
        let song = &songs[orig_idx];
        let me = id_at(key, pos);
        let more = id_at(more_key, pos);
        ui.register_song_drag(me, song);
        let lit = hover(ui, me).max(hover(ui, more));
        let m_lit = hover(ui, more);
        if ui.clicked(me) {
            let queue: Vec<SongItem> = indices.iter().map(|&i| songs[i].clone()).collect();
            if ui.input.cmd || ui.input.shift {
                *action = LibraryAction::MultiSelect {
                    songs: queue,
                    index: pos,
                    cmd: ui.input.cmd,
                    shift: ui.input.shift,
                };
            } else {
                *action = LibraryAction::Play(queue, pos);
            }
        }
        if ui.context_clicked(me) || ui.clicked(more) {
            *action = LibraryAction::Menu(YTItem::Song(song.clone()));
        }
        let selected = ui.is_song_selected(&song.id);
        let art = match covers.get(&song.thumbnail, 40.0, 40.0) {
            Some(img) => crate::ui::image(img).size(40.0, 40.0).radius(8.0).no_shrink(),
            None => div().size(40.0, 40.0).radius(8.0).bg(surface()).no_shrink(),
        };
        let album_name = song.album.as_ref().map(|a| a.name.as_str()).filter(|n| !n.is_empty()).unwrap_or("");
        let dur = song.duration.filter(|&d| d > 0).map(|d| format!("{}:{:02}", d / 60, d % 60));
        let idx_el = if selected {
            row().w(26.0).no_shrink().justify_center().child(icon("check", 13.0, accent()))
        } else {
            row().w(26.0).no_shrink().justify_center().child(text(format!("{:02}", pos + 1), mono(11.0, text_tertiary())))
        };
        list = list.child(
            row()
                .id(me)
                .w_full()
                .h(48.0)
                .no_shrink()
                .px(6.0)
                .gap(10.0)
                .radius(10.0)
                .align_center()
                .bg(if selected {
                    pill_active()
                } else if h_drop.active_drawn {
                    Color::TRANSPARENT
                } else {
                    surface_hover().with_alpha(lit)
                })
                .stroke(1.0, if !selected && !h_drop.active_drawn { border_glass().with_alpha(border_glass().a * lit) } else { Color::TRANSPARENT })
                .child(idx_el)
                .child(art)
                .child(col().grow(1.0).min_w(0.0).gap(2.0).child(text_raw(song.title.as_str(), font(13.5, text_color()).lines(1))).child(text(song.artist_names(), font(12.0, text_secondary()).lines(1))))
                .child_if(show_album, || {
                    row()
                        .w(album_w)
                        .no_shrink()
                        .min_w(0.0)
                        .clip()
                        .child(text(album_name.to_string(), font(12.0, text_secondary()).lines(1)).grow(1.0).min_w(0.0))
                })
                .child_if(smart_ids.is_some_and(|set| set.contains(&song.id)), || {
                    row()
                        .h(20.0)
                        .px(7.0)
                        .radius(10.0)
                        .no_shrink()
                        .center()
                        .bg(surface())
                        .stroke(1.0, border_subtle())
                        .child(text("Smart", font(10.0, text_secondary()).lines(1)))
                })
                .child(
                    row()
                        .w(44.0)
                        .no_shrink()
                        .justify_end()
                        .child_opt(dur.map(|d| text(d, mono(11.5, text_tertiary()).lines(1)).no_shrink())),
                )
                .child(
                    row()
                        .id(more)
                        .size(28.0, 28.0)
                        .radius(8.0)
                        .center()
                        .no_shrink()
                        .opacity(lit)
                        .bg(surface_hover().with_alpha(m_lit))
                        .child(icon("more", 14.0, text_secondary().lerp(text_color(), m_lit))),
                ),
        );
    }
    if bot_h > 0.0 {
        list = list.child(div().w_full().h(bot_h).no_shrink());
    }
    list
}

// the first tile of the playlists grid, a name to type and a button to make it
// a dashed tile with a plus that opens the sheet for making a playlist, like the phone's
fn new_tile<'a>(ui: &mut Ui) -> El<'a> {
    let me = id("lib-new");
    let lit = hover(ui, me);
    let press = bounce(ui, me, 1.0, 0.97);
    col()
        .id(me)
        .w(TILE_W)
        .no_shrink()
        .p(TILE_PAD)
        .gap(8.0)
        .radius(12.0)
        .bg(surface_hover().with_alpha(lit))
        .scale(press)
        .child(
            col()
                .size(ART_SIZE, ART_SIZE)
                .radius(ART_RADIUS)
                .center()
                .stroke(1.0, border_subtle())
                .child(row().size(40.0, 40.0).radius(20.0).center().bg(surface().lerp(surface_hover(), lit)).child(icon("plus", 16.0, text_color()))),
        )
        .child(text("New playlist", font(13.0, text_color()).lines(1)))
}

fn liked_tile<'a>(ui: &mut Ui, covers: &mut Covers<'_>, snap: &'a LibrarySnapshot, action: &mut LibraryAction) -> El<'a> {
    let me = id("lib-liked");
    let h = hover(ui, me);
    let press = bounce(ui, me, 1.0, 0.97);
    if ui.context_clicked(me) {
        *action = LibraryAction::Menu(playlist_item(LOCAL_LIKED_ID, "Liked songs"));
    }
    if ui.clicked(me) {
        let cover = snap.liked_songs.first().map(|s| s.thumbnail.clone()).filter(|u| !u.is_empty());
        *action = LibraryAction::Open(Opened {
            id: CollectionId::Playlist(LOCAL_LIKED_ID.to_string()),
            title: "Liked songs".into(),
            cover,
        });
    }
    let art = artwork::artwork(covers, artwork::liked_art(&snap.liked_songs), Shape::Rounded(ART_RADIUS), ART_SIZE, ART_SIZE);
    col()
        .id(me)
        .w(TILE_W)
        .no_shrink()
        .p(TILE_PAD)
        .radius(12.0)
        .bg(surface_hover().with_alpha(h))
        .scale(press)
        .child(art)
        .child(
            col()
                .margin(8.0, 0.0, 0.0, 0.0)
                .min_w(0.0)
                .child(text("Liked songs", font(13.0, text_color()).lines(1)))
                .child(text(song_count(snap.liked_songs.len()), font(11.5, text_secondary()).lines(1)).margin(2.0, 0.0, 0.0, 0.0)),
        )
}

// a playlist of yours as an item, which is all its sheet needs to know
pub(crate) fn playlist_item(id: &str, name: &str) -> YTItem {
    YTItem::Playlist(PlaylistItem { id: id.to_string(), title: name.to_string(), author: None, song_count_text: None, thumbnail: None })
}

// a saved external playlist or album as an item, for its context menu sheet in Library and Sidebar
pub(crate) fn saved_item(saved: &SavedCollection) -> YTItem {
    match saved.kind {
        SavedCollectionKind::Playlist => YTItem::Playlist(PlaylistItem {
            id: saved.id.clone(),
            title: saved.title.clone(),
            author: saved.subtitle.clone(),
            song_count_text: None,
            thumbnail: saved.cover.clone(),
        }),
        SavedCollectionKind::Album => YTItem::Album(AlbumItem {
            browse_id: saved.id.clone(),
            playlist_id: None,
            title: saved.title.clone(),
            artists: saved
                .subtitle
                .as_deref()
                .map(|s| vec![natki_core::youtube::models::ArtistRef { name: s.to_string(), id: None }])
                .unwrap_or_default(),
            year: None,
            thumbnail: saved.cover.clone().unwrap_or_default(),
            explicit: false,
        }),
    }
}

fn saved_tile<'a>(
    ui: &mut Ui,
    covers: &mut Covers<'_>,
    render: SavedTileRender<'a>,
    action: &mut LibraryAction,
) -> El<'a> {
    let SavedTileRender { spec: SavedTileSpec { saved, index, id_prefix, more_prefix }, choice, picker_here } = render;
    let me = id_at(id_prefix, index);
    let more = id_at(more_prefix, index);
    let drag_cover = match choice {
        Some(CoverChoice::Picked(path)) => Some(path.as_str()),
        _ => saved.cover.as_deref(),
    };
    ui.register_playlist_drag(me, &saved.id, &saved.title, drag_cover, true);
    let over = ui.pointer_in(me) || picker_here;
    let h = ui.anim(sub(me, 2), if over { 1.0 } else { 0.0 }, HOVER, Curve::Ease);
    let press = bounce(ui, me, 1.0, 0.97);
    let more_h = hover(ui, more);
    let more_press = bounce(ui, more, 1.06, 0.9);
    if ui.context_clicked(me) {
        *action = LibraryAction::Menu(saved_item(saved));
    }
    if ui.clicked(more) {
        *action = LibraryAction::OpenSavedPicker {
            id: saved.id.clone(),
            kind: saved.kind,
            tile_prefix: id_prefix,
            more_prefix,
            anchor_index: index,
        };
    } else if ui.clicked(me) {
        let cid = match saved.kind {
            SavedCollectionKind::Playlist => CollectionId::Playlist(saved.id.clone()),
            SavedCollectionKind::Album => CollectionId::Album(saved.id.clone()),
        };
        let cover = match choice {
            Some(CoverChoice::Picked(path)) => Some(path.clone()),
            _ => saved.cover.clone(),
        };
        *action = LibraryAction::Open(Opened { id: cid, title: saved.title.clone(), cover });
    }
    let more_btn = row()
        .id(more)
        .absolute(Some(8.0), Some(8.0), None, None)
        .size(30.0, 30.0)
        .radius(15.0)
        .center()
        .bg(Color::BLACK.with_alpha(0.56 + 0.24 * more_h))
        .stroke(0.75, border_glass())
        .opacity(if picker_here { 1.0 } else { h })
        .scale(more_press)
        .child(icon("more", 15.0, text_color()));
    let face = match choice {
        Some(CoverChoice::Generated(style)) => artwork::artwork(
            covers,
            Art::Generated { style: *style, title: &saved.title, seed: &saved.id, artwork: saved.cover.as_deref() },
            Shape::Rounded(ART_RADIUS),
            ART_SIZE,
            ART_SIZE,
        ),
        Some(CoverChoice::Picked(path)) => artwork::artwork(covers, Art::Custom(path), Shape::Rounded(ART_RADIUS), ART_SIZE, ART_SIZE),
        None => match saved.cover.as_deref().and_then(|u| covers.get(u, ART_SIZE, ART_SIZE)) {
            Some(img) => crate::ui::image(img).size(ART_SIZE, ART_SIZE).radius(ART_RADIUS),
            None => row()
                .size(ART_SIZE, ART_SIZE)
                .radius(ART_RADIUS)
                .center()
                .bg(surface())
                .stroke(1.0, border_subtle())
                .child(icon(if saved.kind == SavedCollectionKind::Album { "album" } else { "music" }, 28.0, text_secondary())),
        },
    };
    let art = div().size(ART_SIZE, ART_SIZE).no_shrink().child(face).child(more_btn);
    let label = saved
        .subtitle
        .as_deref()
        .unwrap_or(if saved.kind == SavedCollectionKind::Album { "Album" } else { "Playlist" });
    let sub_row = row()
        .gap(5.0)
        .align_center()
        .margin(2.0, 0.0, 0.0, 0.0)
        .child_if(saved.is_pinned, || icon("pin", 11.0, text_secondary()))
        .child(icon("youtubeMusic", 11.0, text_secondary()))
        .child(text(label.to_string(), font(11.5, text_secondary()).lines(1)));
    let reorder_here = ui.is_playlist_drag_active() && ui.pointer_in(me);
    let mut tile = col()
        .id(me)
        .w(TILE_W)
        .no_shrink()
        .p(TILE_PAD)
        .radius(13.0)
        .bg(if reorder_here { pill_active() } else { surface_hover().with_alpha(h * 0.92) })
        .stroke(1.0, border_glass().with_alpha(border_glass().a * (0.28 + 1.8 * h)))
        .scale(if reorder_here { 1.02 } else { press * (1.0 + 0.015 * h) })
        .offset(0.0, -3.0 * h)
        .child(art)
        .child(col().margin(8.0, 0.0, 0.0, 0.0).min_w(0.0).child(text_raw(saved.title.as_str(), bold(13.0, text_color()).lines(1))).child(sub_row));
    if h > 0.01 && !reorder_here {
        tile = tile.shadow(8.0 * h, 22.0 * h, Color::BLACK.with_alpha(0.42 * h));
    }
    if reorder_here {
        tile = tile.stroke(2.0, accent());
    }
    tile
}

fn playlist_tile<'a>(
    ui: &mut Ui,
    covers: &mut Covers<'_>,
    args: PlaylistTileArgs<'a>,
    action: &mut LibraryAction,
) -> El<'a> {
    let PlaylistTileArgs { playlist, choice, index, picker_here } = args;
    let me = id_at("lib-playlist", index);
    let more = id_at("lib-more", index);
    let drag_cover = match choice {
        Some(CoverChoice::Picked(path)) => Some(path.as_str()),
        _ => playlist.covers.first().map(String::as_str),
    };
    ui.register_playlist_drag(me, &playlist.id, &playlist.name, drag_cover, playlist.device_id.is_none());
    // pointer_in keeps the tile lit while the cursor moves onto its corner menu button
    let over = ui.pointer_in(me) || picker_here;
    let h = ui.anim(sub(me, 2), if over { 1.0 } else { 0.0 }, HOVER, Curve::Ease);
    let press = bounce(ui, me, 1.0, 0.97);
    let more_h = hover(ui, more);
    let more_press = bounce(ui, more, 1.06, 0.9);

    if ui.context_clicked(me) {
        *action = LibraryAction::Menu(playlist_item(&playlist.id, &playlist.name));
    }
    if ui.clicked(more) {
        *action = LibraryAction::OpenPicker(playlist.id.clone());
    } else if ui.clicked(me) {
        let cover = match choice {
            Some(CoverChoice::Picked(path)) => Some(path.clone()),
            _ => playlist.covers.first().cloned(),
        };
        *action = LibraryAction::Open(Opened {
            id: CollectionId::Playlist(playlist.id.clone()),
            title: playlist.name.clone(),
            cover,
        });
    }

    let more_btn = row()
        .id(more)
        .absolute(Some(8.0), Some(8.0), None, None)
        .size(30.0, 30.0)
        .radius(15.0)
        .center()
        .bg(Color::BLACK.with_alpha(0.56 + 0.24 * more_h))
        .stroke(0.75, border_glass())
        .opacity(if picker_here { 1.0 } else { h })
        .scale(more_press)
        .child(icon("more", 15.0, text_color()));

    let art = div()
        .size(ART_SIZE, ART_SIZE)
        .no_shrink()
        .child(artwork::artwork(covers, artwork::summary_art(playlist, choice), Shape::Rounded(ART_RADIUS), ART_SIZE, ART_SIZE))
        .child(more_btn);

    let source_icon = match playlist.source {
        PlaylistSource::Spotify => Some("spotify"),
        PlaylistSource::AppleMusic => Some("appleMusic"),
        PlaylistSource::YoutubeMusic => Some("youtubeMusic"),
        PlaylistSource::Device => Some("phone"),
        PlaylistSource::Local => None,
    };
    let sub_label = if playlist.source == PlaylistSource::Local {
        song_count(playlist.song_ids.len())
    } else {
        format!("{} · {}", playlist.source.label(), song_count(playlist.song_ids.len()))
    };
    let sub_row = row()
        .gap(5.0)
        .align_center()
        .margin(2.0, 0.0, 0.0, 0.0)
        .child_if(playlist.is_pinned, || icon("pin", 11.0, text_secondary()))
        .child_opt(source_icon.map(|g| icon(g, 11.0, text_secondary())))
        .child(text(sub_label, font(11.5, text_secondary()).lines(1)));

    let drop_here = (ui.is_song_drag_active() || ui.is_playlist_drag_active()) && playlist.device_id.is_none() && ui.pointer_in(me);
    let mut tile = col()
        .id(me)
        .w(TILE_W)
        .no_shrink()
        .p(TILE_PAD)
        .radius(13.0)
        .bg(if drop_here { pill_active() } else { surface_hover().with_alpha(h * 0.92) })
        .stroke(1.0, border_glass().with_alpha(border_glass().a * (0.28 + 1.8 * h)))
        .scale(if drop_here { 1.03 } else { press * (1.0 + 0.015 * h) })
        .offset(0.0, -3.0 * h)
        .child(art)
        .child(col().margin(8.0, 0.0, 0.0, 0.0).min_w(0.0).child(text_raw(playlist.name.as_str(), bold(13.0, text_color()).lines(1))).child(sub_row));
    if h > 0.01 && !drop_here {
        tile = tile.shadow(8.0 * h, 22.0 * h, Color::BLACK.with_alpha(0.42 * h));
    }
    if drop_here {
        tile = tile.stroke(2.0, accent());
    }
    tile
}

fn device_tile<'a>(ui: &mut Ui, covers: &mut Covers<'_>, playlist: &'a PlaylistSummary, choice: Option<&'a CoverChoice>, index: usize, action: &mut LibraryAction) -> El<'a> {
    let me = id_at("lib-device-playlist", index);
    if ui.context_clicked(me) {
        *action = LibraryAction::Menu(playlist_item(&playlist.id, &playlist.name));
    }
    let h = hover(ui, me);
    let press = bounce(ui, me, 1.0, 0.97);
    if ui.clicked(me) {
        let cover = match choice {
            Some(CoverChoice::Picked(path)) => Some(path.clone()),
            _ => playlist.covers.first().cloned(),
        };
        *action = LibraryAction::Open(Opened {
            id: CollectionId::Playlist(playlist.id.clone()),
            title: playlist.name.clone(),
            cover,
        });
    }
    let art = artwork::artwork(covers, artwork::summary_art(playlist, choice), Shape::Rounded(ART_RADIUS), ART_SIZE, ART_SIZE);
    let detail = match playlist.device_name.as_deref() {
        Some(device) => format!("{device} · {}", song_count(playlist.song_ids.len())),
        None => song_count(playlist.song_ids.len()),
    };
    col()
        .id(me)
        .w(TILE_W)
        .no_shrink()
        .p(TILE_PAD)
        .radius(13.0)
        .bg(surface_hover().with_alpha(h * 0.92))
        .stroke(1.0, border_glass().with_alpha(border_glass().a * (0.28 + 1.8 * h)))
        .shadow(8.0 * h, 22.0 * h, Color::BLACK.with_alpha(0.42 * h))
        .scale(press * (1.0 + 0.015 * h))
        .offset(0.0, -3.0 * h)
        .child(art)
        .child(
            col()
                .margin(8.0, 0.0, 0.0, 0.0)
                .min_w(0.0)
                .child(text_raw(playlist.name.as_str(), bold(13.0, text_color()).lines(1)))
                .child(text(detail, font(11.5, text_secondary()).lines(1)).margin(2.0, 0.0, 0.0, 0.0)),
        )
}

fn cover_picker<'a>(
    ui: &mut Ui,
    covers: &mut Covers<'_>,
    args: CoverPickerArgs<'a>,
    action: &mut LibraryAction,
) -> El<'a> {
    let CoverPickerArgs { frame, item, choice, open, delete_armed } = args;
    let pin = id("cover-picker-pin");
    let delete = id("cover-picker-delete");
    if ui.clicked(pin) {
        *action = LibraryAction::TogglePin(item.id.to_string());
    }
    if ui.clicked(delete) {
        *action = match item.saved_kind {
            Some(kind) => LibraryAction::RemoveSaved { id: item.id.to_string(), kind },
            None => LibraryAction::Delete(item.id.to_string()),
        };
    }
    let scrim = id("cover-picker-scrim");
    let close = id("cover-picker-close");
    let pick_picture = id("cover-picker-file");
    let clear_cover = id("cover-picker-clear");

    if ui.clicked(scrim) || ui.clicked(close) {
        *action = LibraryAction::ClosePicker;
    }
    if ui.clicked(pick_picture) {
        *action = LibraryAction::PickPicture { playlist_id: item.id.to_string() };
    }
    if ui.clicked(clear_cover) {
        *action = LibraryAction::SetCover { playlist_id: item.id.to_string(), cover: None };
    }

    let anchor = ui.rect(item.anchor_more).or_else(|| ui.rect(item.anchor_tile));
    let bounds = ui.rect(id("library"));
    let view_w = bounds.map_or(frame.width, |r| r.w);
    let view_h = bounds.map_or(720.0, |r| r.h);
    let (left, top) = match anchor {
        Some(r) => {
            let x = (r.right() - PICKER_W).clamp(16.0, (view_w - PICKER_W - 16.0).max(16.0));
            let y = (r.bottom() + 8.0).clamp(84.0, (view_h - PICKER_EST_H - 20.0).max(84.0));
            (x, y)
        }
        None => (((view_w - PICKER_W) * 0.5).max(16.0), 120.0),
    };

    let heading_label = match item.saved_kind {
        Some(SavedCollectionKind::Album) => "Album cover",
        _ => "Playlist cover",
    };
    let close_h = hover(ui, close);
    let head = row()
        .justify_between()
        .gap(8.0)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(text(heading_label, bold(15.0, text_color()).lines(1)))
                .child(text_raw(item.title, font(12.0, text_secondary()).lines(1)).margin(1.0, 0.0, 0.0, 0.0)),
        )
        .child(
            row()
                .id(close)
                .size(28.0, 28.0)
                .radius(14.0)
                .center()
                .bg(surface().lerp(surface_hover(), close_h))
                .child(icon("close", 12.0, text_secondary().lerp(text_color(), close_h))),
        );

    let mut grid = row().wrap().gap(PREVIEW_GAP);
    for (s_idx, style) in CoverStyle::ALL.into_iter().enumerate() {
        let preview_id = id_at("cover-style", s_idx);
        let selected = matches!(choice, Some(CoverChoice::Generated(s)) if *s == style);
        let press = bounce(ui, preview_id, 1.02, 0.96);
        if ui.clicked(preview_id) {
            *action = LibraryAction::SetCover {
                playlist_id: item.id.to_string(),
                cover: Some(style.key().to_string()),
            };
        }
        let sel_t = ui.active_t(preview_id, selected);
        let art = Art::Generated { style, title: item.title, seed: item.id, artwork: item.top_art };
        let preview = artwork::artwork(covers, art, Shape::Rounded(12.0), PREVIEW_SIZE, PREVIEW_SIZE)
            .stroke(0.75 + 1.25 * sel_t, border_subtle().lerp(accent(), sel_t));
        grid = grid.child(
            col()
                .id(preview_id)
                .w(PREVIEW_SIZE)
                .gap(5.0)
                .scale(press)
                .child(preview)
                .child(text(style_label(style), font(11.5, text_secondary().lerp(text_color(), sel_t)).lines(1))),
        );
    }

    let using_picked = matches!(choice, Some(CoverChoice::Picked(_)));
    let using_default = choice.is_none();
    let default_label = if item.saved_kind.is_some() { "Use original cover" } else { "Use the songs' covers" };
    let remove_label = match (item.saved_kind, delete_armed) {
        (Some(_), true) => "Press again to remove",
        (Some(_), false) => "Remove from library",
        (None, true) => "Press again to delete",
        (None, false) => "Delete playlist",
    };
    let actions = col()
        .radius(14.0)
        .bg(surface())
        .clip()
        .child(picker_row(ui, pick_picture, "album", "Choose a picture…", using_picked))
        .child(div().h(1.0).w_full().bg(border_subtle()))
        .child(picker_row(ui, clear_cover, "music", default_label, using_default))
        .child(div().h(1.0).w_full().bg(border_subtle()))
        .child(picker_row(ui, pin, "pin", if item.is_pinned { "Unpin" } else { "Pin to the top" }, false))
        .child(div().h(1.0).w_full().bg(border_subtle()))
        .child(picker_row(ui, delete, "close", remove_label, delete_armed));

    let panel = col()
        .absolute(Some(top), None, None, Some(left))
        .w(PICKER_W)
        .p(PICKER_PAD)
        .gap(12.0)
        .radius(16.0)
        .bg(panel())
        .stroke(1.0, border_glass())
        .shadow(16.0, 40.0, Color::BLACK.with_alpha(0.5))
        .opacity(open)
        .scale(0.95 + 0.05 * open)
        .child(head)
        .child(grid)
        .child(actions);

    div()
        .absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .child(div().id(scrim).absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).bg(Color::BLACK.with_alpha(0.32 * open)))
        .child(panel)
}

fn picker_row<'a>(ui: &mut Ui, me: crate::ui::Id, glyph: &'static str, label: &'static str, active: bool) -> El<'a> {
    let lit = hover(ui, me);
    let act_t = ui.active_t(me, active);
    row()
        .id(me)
        .h(PICKER_ROW_H)
        .px(12.0)
        .gap(10.0)
        .align_center()
        .bg(surface_hover().with_alpha(lit).lerp(pill_active(), act_t))
        .child(icon(glyph, 16.0, text_secondary().lerp(text_color(), act_t.max(lit))))
        .child(text(label, font(13.5, text_color())).grow(1.0).min_w(0.0))
        .child_if(act_t > 0.01, || icon("check", 14.0, accent().with_alpha(act_t)))
}

fn skeleton_grid<'a>() -> El<'a> {
    let block = |w: f32, h: f32, r: f32| div().size(w, h).no_shrink().radius(r).bg(surface());
    let mut grid = row().wrap().align_start().gap(TILE_GAP).margin(22.0, 0.0, 0.0, 0.0);
    for _ in 0..6 {
        grid = grid.child(
            col()
                .w(TILE_W)
                .p(TILE_PAD)
                .gap(8.0)
                .child(block(ART_SIZE, ART_SIZE, ART_RADIUS))
                .child(block(112.0, 12.0, 6.0))
                .child(block(68.0, 10.0, 5.0)),
        );
    }
    grid
}

fn style_label(style: CoverStyle) -> &'static str {
    match style {
        CoverStyle::GradientTop => "Gradient",
        CoverStyle::GradientBottom => "Title below",
        CoverStyle::Bloom => "Bloom",
        CoverStyle::Backdrop => "Backdrop",
    }
}

fn song_count(count: usize) -> String {
    match count {
        0 => "No songs yet".into(),
        1 => "1 song".into(),
        n => format!("{n} songs"),
    }
}

fn library_summary(snap: &LibrarySnapshot) -> String {
    let mut parts: Vec<String> = Vec::with_capacity(3);
    match snap.playlists.len() + snap.device_playlists.iter().filter(|p| p.in_my_playlists).count() + snap.saved_collections.len() {
        0 => {}
        1 => parts.push(crate::i18n::tr_str("1 playlist").to_string()),
        n => parts.push(crate::i18n::tr(format!("{n} playlists").into()).into_owned()),
    }
    match snap.followed_artists.len() {
        0 => {}
        1 => parts.push(crate::i18n::tr_str("1 artist").to_string()),
        n => parts.push(crate::i18n::tr(format!("{n} artists").into()).into_owned()),
    }
    match snap.liked_songs.len() {
        0 => {}
        1 => parts.push(crate::i18n::tr_str("1 liked song").to_string()),
        n => parts.push(crate::i18n::tr(format!("{n} liked songs").into()).into_owned()),
    }
    if parts.is_empty() {
        crate::i18n::tr_str("Your playlists and liked songs").to_string()
    } else {
        parts.join(" · ")
    }
}

fn artist_play_counts(snap: &LibrarySnapshot) -> HashMap<String, usize> {
    let mut map = HashMap::new();
    for entry in &snap.insights.all_time.top_artists {
        if let Some(id) = entry.id.as_deref().filter(|s| !s.is_empty()) {
            map.insert(id.to_string(), entry.plays);
        }
        map.entry(entry.name.to_lowercase()).or_insert(entry.plays);
    }
    map
}

fn filter_and_sort_artists(
    artists: &[FollowedArtist],
    play_counts: &HashMap<String, usize>,
    query_folded: &str,
    filter: ArtistFilter,
    sort: ArtistSort,
    desc: bool,
) -> Vec<usize> {
    let mut indices: Vec<usize> = artists
        .iter()
        .enumerate()
        .filter(|(_, a)| {
            if filter == ArtistFilter::Pinned && !a.is_pinned {
                return false;
            }
            if query_folded.is_empty() {
                return true;
            }
            fold_phrase(&a.name).contains(query_folded)
                || a.subscribers.as_deref().is_some_and(|s| fold_phrase(s).contains(query_folded))
        })
        .map(|(i, _)| i)
        .collect();
    let plays_of = |a: &FollowedArtist| {
        play_counts
            .get(&a.id)
            .copied()
            .or_else(|| play_counts.get(&a.name.to_lowercase()).copied())
            .unwrap_or(0)
    };
    match sort {
        ArtistSort::Recent => {
            indices.sort_by(|&a, &b| {
                let (aa, ab) = (&artists[a], &artists[b]);
                if desc {
                    aa.followed_at.cmp(&ab.followed_at).then_with(|| aa.name.cmp(&ab.name))
                } else {
                    ab.is_pinned
                        .cmp(&aa.is_pinned)
                        .then_with(|| ab.followed_at.cmp(&aa.followed_at))
                        .then_with(|| aa.name.cmp(&ab.name))
                }
            });
        }
        ArtistSort::Name => {
            indices.sort_by(|&a, &b| {
                let ord = fold_phrase(&artists[a].name).cmp(&fold_phrase(&artists[b].name));
                if desc { ord.reverse() } else { ord }
            });
        }
        ArtistSort::MostPlayed => {
            indices.sort_by(|&a, &b| {
                let ord = plays_of(&artists[b]).cmp(&plays_of(&artists[a])).then_with(|| fold_phrase(&artists[a].name).cmp(&fold_phrase(&artists[b].name)));
                if desc { ord.reverse() } else { ord }
            });
        }
    }
    indices
}

#[allow(clippy::too_many_arguments)]
fn artist_tile<'a>(
    ui: &mut Ui,
    covers: &mut Covers<'_>,
    artist: &'a FollowedArtist,
    plays: usize,
    index: usize,
    id_prefix: &'static str,
    more_prefix: &'static str,
    action: &mut LibraryAction,
) -> El<'a> {
    let me = id_at(id_prefix, index);
    let more = id_at(more_prefix, index);
    let over = ui.pointer_in(me);
    let h = ui.anim(sub(me, 2), if over { 1.0 } else { 0.0 }, HOVER, Curve::Ease);
    let press = bounce(ui, me, 1.0, 0.97);
    let more_h = hover(ui, more);
    let more_press = bounce(ui, more, 1.06, 0.9);
    let item = YTItem::Artist(ArtistItem {
        id: artist.id.clone(),
        title: artist.name.clone(),
        thumbnail: artist.thumbnail.clone(),
        subtitle: artist.subscribers.clone(),
    });
    if ui.context_clicked(me) || ui.clicked(more) {
        *action = LibraryAction::Menu(item);
    } else if ui.clicked(me) {
        *action = LibraryAction::OpenArtist {
            id: artist.id.clone(),
            name: artist.name.clone(),
        };
    }
    let radius = ART_SIZE * 0.5;
    let face = match artist.thumbnail.as_deref().and_then(|u| covers.get(u, ART_SIZE, ART_SIZE)) {
        Some(img) => crate::ui::image(img).size(ART_SIZE, ART_SIZE).radius(radius).stroke(1.0, border_subtle()),
        None => row()
            .size(ART_SIZE, ART_SIZE)
            .radius(radius)
            .center()
            .bg(surface())
            .stroke(1.0, border_subtle())
            .child(icon("artist", 34.0, text_secondary())),
    };
    let more_btn = row()
        .id(more)
        .absolute(Some(6.0), Some(6.0), None, None)
        .size(28.0, 28.0)
        .radius(14.0)
        .center()
        .bg(Color::BLACK.with_alpha(0.56 + 0.24 * more_h))
        .stroke(0.75, border_glass())
        .opacity(h)
        .scale(more_press)
        .child(icon("more", 14.0, text_color()));
    let avatar = div()
        .size(ART_SIZE, ART_SIZE)
        .no_shrink()
        .child(face)
        .child(more_btn)
        .child_if(artist.has_unseen_release && artist.latest_release.is_some(), || {
            div()
                .absolute(None, Some(8.0), Some(8.0), None)
                .size(11.0, 11.0)
                .radius(5.5)
                .bg(accent())
                .stroke(2.0, panel())
        });
    let sub_text = if let Some(subs) = artist.subscribers.as_deref().filter(|s| !s.is_empty()) {
        subs.to_string()
    } else if plays > 0 {
        crate::i18n::tr(format!("{plays} plays").into()).into_owned()
    } else {
        crate::i18n::tr_str("Artist").to_string()
    };
    let sub_row = row()
        .gap(4.0)
        .align_center()
        .justify_center()
        .child_if(artist.is_pinned, || icon("pin", 10.5, accent()))
        .child(text(sub_text, font(11.5, text_secondary()).lines(1)));
    col()
        .id(me)
        .w(TILE_W)
        .no_shrink()
        .p(TILE_PAD)
        .radius(12.0)
        .align_center()
        .bg(surface_hover().with_alpha(h))
        .scale(press)
        .child(avatar)
        .child(
            col()
                .w_full()
                .align_center()
                .margin(8.0, 0.0, 2.0, 0.0)
                .gap(2.0)
                .min_w(0.0)
                .child(text_raw(artist.name.as_str(), font(13.0, text_color()).lines(1)))
                .child(sub_row),
        )
}

fn collect_artist_releases(artists: &[FollowedArtist], limit: usize) -> Vec<(&FollowedArtist, &ArtistRelease)> {
    let mut out: Vec<(&FollowedArtist, &ArtistRelease)> = artists
        .iter()
        .filter_map(|a| a.latest_release.as_ref().map(|r| (a, r)))
        .collect();
    out.sort_by(|(aa, ra), (ab, rb)| {
        ab.has_unseen_release
            .cmp(&aa.has_unseen_release)
            .then_with(|| rb.year.unwrap_or(0).cmp(&ra.year.unwrap_or(0)))
            .then_with(|| rb.discovered_at.cmp(&ra.discovered_at))
    });
    out.truncate(limit);
    out
}

fn release_tile<'a>(
    ui: &mut Ui,
    covers: &mut Covers<'_>,
    artist: &'a FollowedArtist,
    rel: &'a ArtistRelease,
    index: usize,
    action: &mut LibraryAction,
) -> El<'a> {
    let me = id_at("lib-ar-rel", index);
    let over = ui.pointer_in(me);
    let h = ui.anim(sub(me, 2), if over { 1.0 } else { 0.0 }, HOVER, Curve::Ease);
    let press = bounce(ui, me, 1.0, 0.97);
    let album_item = AlbumItem {
        browse_id: rel.browse_id.clone(),
        playlist_id: rel.playlist_id.clone(),
        title: rel.title.clone(),
        artists: vec![ArtistRef { name: artist.name.clone(), id: Some(artist.id.clone()) }],
        year: rel.year,
        thumbnail: rel.cover.clone().unwrap_or_default(),
        explicit: rel.explicit,
    };
    if ui.context_clicked(me) {
        *action = LibraryAction::Menu(YTItem::Album(album_item));
    } else if ui.clicked(me) {
        *action = LibraryAction::OpenArtistRelease {
            artist_id: artist.id.clone(),
            opened: Opened {
                id: CollectionId::Album(rel.browse_id.clone()),
                title: rel.title.clone(),
                cover: rel.cover.clone(),
            },
        };
    }
    let face = match rel.cover.as_deref().and_then(|u| covers.get(u, ART_SIZE, ART_SIZE)) {
        Some(img) => crate::ui::image(img).size(ART_SIZE, ART_SIZE).radius(ART_RADIUS).stroke(1.0, border_subtle()),
        None => row()
            .size(ART_SIZE, ART_SIZE)
            .radius(ART_RADIUS)
            .center()
            .bg(surface())
            .stroke(1.0, border_subtle())
            .child(icon("album", 30.0, text_secondary())),
    };
    let art = div()
        .size(ART_SIZE, ART_SIZE)
        .no_shrink()
        .child(face)
        .child_if(artist.has_unseen_release, || {
            div()
                .absolute(Some(8.0), Some(8.0), None, None)
                .size(10.0, 10.0)
                .radius(5.0)
                .bg(accent())
                .stroke(1.5, panel())
        });
    let sub_text = match rel.year {
        Some(y) => format!("{} · {y}", artist.name),
        None => artist.name.clone(),
    };
    col()
        .id(me)
        .w(TILE_W)
        .no_shrink()
        .p(TILE_PAD)
        .radius(12.0)
        .bg(surface_hover().with_alpha(h))
        .scale(press)
        .child(art)
        .child(
            col()
                .w_full()
                .margin(8.0, 0.0, 2.0, 0.0)
                .gap(2.0)
                .min_w(0.0)
                .child(text_raw(rel.title.as_str(), font(13.0, text_color()).lines(1)))
                .child(text_raw(sub_text, font(11.5, text_secondary()).lines(1))),
        )
}

fn artists_empty_state<'a>(
    ui: &mut Ui,
    covers: &mut Covers<'_>,
    snap: &'a LibrarySnapshot,
    action: &mut LibraryAction,
) -> El<'a> {
    let mut wrap = col()
        .w_full()
        .margin(24.0, 0.0, 0.0, 0.0)
        .gap(16.0)
        .child(
            col()
                .gap(6.0)
                .child(text("No followed artists yet", bold(17.0, text_color())))
                .child(text("Follow artists to keep them here and shape your recommendations.", font(13.5, text_secondary()))),
        );
    let suggested: Vec<&natki_core::library::TopArtistEntry> = snap
        .insights
        .all_time
        .top_artists
        .iter()
        .filter(|a| a.id.as_deref().is_some_and(|id| id.starts_with("UC")))
        .take(6)
        .collect();
    if !suggested.is_empty() {
        let mut list = col().w_full().gap(6.0);
        for (i, entry) in suggested.into_iter().enumerate() {
            let Some(artist_id) = entry.id.as_deref() else { continue };
            let open_id = id_at("lib-ar-sug", i);
            let btn_id = id_at("lib-ar-sug-follow", i);
            if ui.clicked(btn_id) {
                *action = LibraryAction::ToggleFollowArtist {
                    id: artist_id.to_string(),
                    name: entry.name.clone(),
                    thumbnail: entry.cover.clone(),
                };
            } else if ui.clicked(open_id) {
                *action = LibraryAction::OpenArtist {
                    id: artist_id.to_string(),
                    name: entry.name.clone(),
                };
            }
            let lit = hover(ui, open_id);
            let b_lit = hover(ui, btn_id);
            let b_press = bounce(ui, btn_id, 1.0, 0.95);
            let avatar = match entry.cover.as_deref().and_then(|u| covers.get(u, 44.0, 44.0)) {
                Some(img) => crate::ui::image(img).size(44.0, 44.0).radius(22.0).no_shrink().stroke(1.0, border_subtle()),
                None => row().size(44.0, 44.0).radius(22.0).no_shrink().center().bg(surface_hover()).child(icon("artist", 18.0, text_secondary())),
            };
            let plays_label = crate::i18n::tr(format!("{} plays", entry.plays).into()).into_owned();
            let follow_btn = row()
                .id(btn_id)
                .h(30.0)
                .px(12.0)
                .gap(5.0)
                .radius(15.0)
                .align_center()
                .no_shrink()
                .bg(surface().lerp(surface_hover(), b_lit))
                .stroke(1.0, border_subtle())
                .scale(b_press)
                .child(icon("plus", 12.0, text_color()))
                .child(text("Follow", bold(12.0, text_color())));
            list = list.child(
                row()
                    .id(open_id)
                    .w_full()
                    .h(60.0)
                    .px(10.0)
                    .gap(12.0)
                    .radius(12.0)
                    .align_center()
                    .bg(surface().lerp(surface_hover(), lit))
                    .stroke(1.0, border_subtle())
                    .child(avatar)
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(text_raw(entry.name.as_str(), bold(13.5, text_color()).lines(1)))
                            .child(text(plays_label, font(12.0, text_secondary()).lines(1))),
                    )
                    .child(follow_btn),
            );
        }
        wrap = wrap.child(text("Suggested from your listening", bold(15.0, text_secondary())).margin(6.0, 0.0, 0.0, 0.0)).child(list);
    }
    wrap
}

fn playlist_matches_query(p: &PlaylistSummary, query_folded: &str) -> bool {
    if query_folded.is_empty() {
        return true;
    }
    if fold_phrase(&p.name).contains(query_folded) {
        return true;
    }
    if p.description.as_deref().is_some_and(|d| fold_phrase(d).contains(query_folded)) {
        return true;
    }
    p.device_name.as_deref().is_some_and(|d| fold_phrase(d).contains(query_folded))
}

fn saved_matches_query(s: &SavedCollection, query_folded: &str) -> bool {
    if query_folded.is_empty() {
        return true;
    }
    if fold_phrase(&s.title).contains(query_folded) {
        return true;
    }
    s.subtitle.as_deref().is_some_and(|sub| fold_phrase(sub).contains(query_folded))
}

fn saved_indices_empty_check(saved: &[SavedCollection], query_folded: &str, filter: PlaylistFilter) -> bool {
    let (_, _, saved_idx) = filter_and_sort_playlists(&[], &[], saved, query_folded, filter, PlaylistSort::Recent, false);
    saved_idx.is_empty()
}

fn filter_and_sort_liked(
    songs: &[SongItem],
    query_folded: &str,
    filter: LikedSongFilter,
    sort: SongSort,
    desc: bool,
    offline_ids: &HashSet<String>,
) -> Vec<usize> {
    let mut indices: Vec<usize> = songs
        .iter()
        .enumerate()
        .filter(|(_, s)| {
            filter_bar::song_matches_query(s, query_folded)
                && match filter {
                    LikedSongFilter::All => true,
                    LikedSongFilter::Downloaded => offline_ids.contains(&s.id),
                    LikedSongFilter::NotDownloaded => s.source.is_none() && !offline_ids.contains(&s.id),
                }
        })
        .map(|(i, _)| i)
        .collect();
    filter_bar::sort_song_indices(songs, &mut indices, sort, desc);
    indices
}

fn filter_and_sort_offline(
    songs: &[SongItem],
    smart_ids: &HashSet<String>,
    query_folded: &str,
    filter: OfflineSongFilter,
    sort: SongSort,
    desc: bool,
) -> Vec<usize> {
    let mut indices: Vec<usize> = songs
        .iter()
        .enumerate()
        .filter(|(_, s)| {
            filter_bar::song_matches_query(s, query_folded)
                && match filter {
                    OfflineSongFilter::All => true,
                    OfflineSongFilter::Manual => !smart_ids.contains(&s.id),
                    OfflineSongFilter::Smart => smart_ids.contains(&s.id),
                }
        })
        .map(|(i, _)| i)
        .collect();
    filter_bar::sort_song_indices(songs, &mut indices, sort, desc);
    indices
}

fn filter_and_sort_playlists(
    playlists: &[PlaylistSummary],
    device_playlists: &[PlaylistSummary],
    saved_collections: &[SavedCollection],
    query_folded: &str,
    filter: PlaylistFilter,
    sort: PlaylistSort,
    desc: bool,
) -> (Vec<usize>, Vec<usize>, Vec<usize>) {
    let mut pl_idx: Vec<usize> = match filter {
        PlaylistFilter::All => playlists.iter().enumerate().filter(|(_, p)| playlist_matches_query(p, query_folded)).map(|(i, _)| i).collect(),
        PlaylistFilter::Local => playlists.iter().enumerate().filter(|(_, p)| p.source == PlaylistSource::Local && playlist_matches_query(p, query_folded)).map(|(i, _)| i).collect(),
        PlaylistFilter::YoutubeMusic => playlists.iter().enumerate().filter(|(_, p)| p.source == PlaylistSource::YoutubeMusic && playlist_matches_query(p, query_folded)).map(|(i, _)| i).collect(),
        PlaylistFilter::Spotify => playlists.iter().enumerate().filter(|(_, p)| p.source == PlaylistSource::Spotify && playlist_matches_query(p, query_folded)).map(|(i, _)| i).collect(),
        PlaylistFilter::AppleMusic => playlists.iter().enumerate().filter(|(_, p)| p.source == PlaylistSource::AppleMusic && playlist_matches_query(p, query_folded)).map(|(i, _)| i).collect(),
        PlaylistFilter::Pinned => playlists.iter().enumerate().filter(|(_, p)| p.is_pinned && playlist_matches_query(p, query_folded)).map(|(i, _)| i).collect(),
        PlaylistFilter::Albums | PlaylistFilter::Devices => Vec::new(),
    };
    let mut dev_idx: Vec<usize> = match filter {
        PlaylistFilter::All => device_playlists.iter().enumerate().filter(|(_, p)| p.in_my_playlists && playlist_matches_query(p, query_folded)).map(|(i, _)| i).collect(),
        PlaylistFilter::Devices => device_playlists.iter().enumerate().filter(|(_, p)| playlist_matches_query(p, query_folded)).map(|(i, _)| i).collect(),
        PlaylistFilter::Local | PlaylistFilter::YoutubeMusic | PlaylistFilter::Spotify | PlaylistFilter::AppleMusic | PlaylistFilter::Pinned | PlaylistFilter::Albums => Vec::new(),
    };
    let mut saved_idx: Vec<usize> = match filter {
        PlaylistFilter::All => saved_collections.iter().enumerate().filter(|(_, c)| saved_matches_query(c, query_folded)).map(|(i, _)| i).collect(),
        PlaylistFilter::YoutubeMusic => saved_collections
            .iter()
            .enumerate()
            .filter(|(_, c)| c.kind == SavedCollectionKind::Playlist && saved_matches_query(c, query_folded))
            .map(|(i, _)| i)
            .collect(),
        PlaylistFilter::Albums => saved_collections
            .iter()
            .enumerate()
            .filter(|(_, c)| c.kind == SavedCollectionKind::Album && saved_matches_query(c, query_folded))
            .map(|(i, _)| i)
            .collect(),
        PlaylistFilter::Pinned => saved_collections.iter().enumerate().filter(|(_, c)| c.is_pinned && saved_matches_query(c, query_folded)).map(|(i, _)| i).collect(),
        PlaylistFilter::Local | PlaylistFilter::Spotify | PlaylistFilter::AppleMusic | PlaylistFilter::Devices => Vec::new(),
    };

    let sort_summaries = |indices: &mut Vec<usize>, list: &[PlaylistSummary]| {
        match sort {
            PlaylistSort::Recent => indices.sort_by(|&a, &b| list[b].created_at.cmp(&list[a].created_at)),
            PlaylistSort::Name => indices.sort_by(|&a, &b| fold_phrase(&list[a].name).cmp(&fold_phrase(&list[b].name))),
            PlaylistSort::MostSongs => indices.sort_by(|&a, &b| {
                list[b]
                    .song_ids
                    .len()
                    .cmp(&list[a].song_ids.len())
                    .then_with(|| fold_phrase(&list[a].name).cmp(&fold_phrase(&list[b].name)))
            }),
        }
        if desc {
            indices.reverse();
        }
    };
    sort_summaries(&mut pl_idx, playlists);
    sort_summaries(&mut dev_idx, device_playlists);

    match sort {
        PlaylistSort::Recent => saved_idx.sort_by(|&a, &b| saved_collections[b].saved_at.cmp(&saved_collections[a].saved_at)),
        PlaylistSort::Name | PlaylistSort::MostSongs => {
            saved_idx.sort_by(|&a, &b| fold_phrase(&saved_collections[a].title).cmp(&fold_phrase(&saved_collections[b].title)))
        }
    }
    if desc {
        saved_idx.reverse();
    }

    (pl_idx, dev_idx, saved_idx)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_pl(id: &str, name: &str, created_at: i64, songs: usize, pinned: bool, desc: Option<&str>, device: Option<&str>, in_mine: bool) -> PlaylistSummary {
        make_pl_src(id, name, created_at, songs, pinned, desc, device, in_mine, if device.is_some() { PlaylistSource::Device } else { PlaylistSource::Local })
    }

    #[allow(clippy::too_many_arguments)]
    fn make_pl_src(
        id: &str,
        name: &str,
        created_at: i64,
        songs: usize,
        pinned: bool,
        desc: Option<&str>,
        device: Option<&str>,
        in_mine: bool,
        source: PlaylistSource,
    ) -> PlaylistSummary {
        PlaylistSummary {
            id: id.into(),
            name: name.into(),
            created_at,
            song_ids: (0..songs).map(|i| format!("{id}-{i}")).collect(),
            is_pinned: pinned,
            covers: Vec::new(),
            cover: None,
            description: desc.map(str::to_string),
            device_name: device.map(str::to_string),
            device_id: device.map(|_| "dev-1".into()),
            in_my_playlists: in_mine,
            source,
        }
    }

    fn make_saved(id: &str, title: &str, saved_at: i64, pinned: bool, subtitle: Option<&str>) -> SavedCollection {
        SavedCollection {
            id: id.into(),
            kind: SavedCollectionKind::Playlist,
            title: title.into(),
            subtitle: subtitle.map(str::to_string),
            cover: None,
            is_pinned: pinned,
            custom_cover: None,
            saved_at,
        }
    }

    #[test]
    fn stored_cover_parses_styles_and_paths() {
        assert_eq!(parse_cover_choice(None), None);
        assert_eq!(parse_cover_choice(Some("   ")), None);
        assert_eq!(parse_cover_choice(Some("gt")), Some(CoverChoice::Generated(CoverStyle::GradientTop)));
        assert_eq!(parse_cover_choice(Some("bd")), Some(CoverChoice::Generated(CoverStyle::Backdrop)));
        assert_eq!(parse_cover_choice(Some("/covers/img.1.jpg")), Some(CoverChoice::Picked("/covers/img.1.jpg".into())));
    }

    #[test]
    fn filter_and_sort_playlists_respects_diacritics_source_and_order() {
        let playlists = vec![
            make_pl("p1", "Nhạc Chill", 100, 3, true, Some("Đêm khuya"), None, false),
            make_pl("p2", "Anime Mix", 300, 12, false, None, None, false),
            make_pl("p3", "Gym Hits", 200, 5, false, None, None, false),
        ];
        let devices = vec![
            make_pl("d1", "Phone Roadtrip", 150, 8, false, None, Some("Pixel"), true),
            make_pl("d2", "Hidden Phone", 400, 20, false, None, Some("Pixel"), false),
        ];
        let saved = vec![
            make_saved("s1", "Lofi Girl", 50, true, Some("Study")),
            make_saved("s2", "Bóng Đêm", 250, false, None),
        ];

        // diacritic-insensitive search across all sources
        let (pl, dev, sv) = filter_and_sort_playlists(&playlists, &devices, &saved, &fold_phrase("dem"), PlaylistFilter::All, PlaylistSort::Recent, false);
        assert_eq!(pl, vec![0]);
        assert!(dev.is_empty());
        assert_eq!(sv, vec![1]);

        // source filters
        let (pl, dev, sv) = filter_and_sort_playlists(&playlists, &devices, &saved, "", PlaylistFilter::Pinned, PlaylistSort::Recent, false);
        assert_eq!(pl, vec![0]);
        assert!(dev.is_empty());
        assert_eq!(sv, vec![0]);

        let (pl, dev, sv) = filter_and_sort_playlists(&playlists, &devices, &saved, "", PlaylistFilter::Devices, PlaylistSort::Recent, false);
        assert_eq!(pl, Vec::<usize>::new());
        assert_eq!(dev, vec![1, 0]); // Devices tab shows all device playlists, newest created_at first
        assert!(sv.is_empty());

        let mixed = vec![
            make_pl_src("loc1", "Mine", 10, 1, false, None, None, false, PlaylistSource::Local),
            make_pl_src("sp1", "Sp Mix", 20, 2, false, None, None, false, PlaylistSource::Spotify),
            make_pl_src("am1", "Am Mix", 30, 3, false, None, None, false, PlaylistSource::AppleMusic),
            make_pl_src("ytm1", "Ytm Mix", 40, 4, false, None, None, false, PlaylistSource::YoutubeMusic),
        ];
        let (pl, _, sv) = filter_and_sort_playlists(&mixed, &devices, &saved, "", PlaylistFilter::Local, PlaylistSort::Recent, false);
        assert_eq!(pl, vec![0]);
        assert!(sv.is_empty());
        let (pl, _, sv) = filter_and_sort_playlists(&mixed, &devices, &saved, "", PlaylistFilter::Spotify, PlaylistSort::Recent, false);
        assert_eq!(pl, vec![1]);
        assert!(sv.is_empty());
        let (pl, _, sv) = filter_and_sort_playlists(&mixed, &devices, &saved, "", PlaylistFilter::AppleMusic, PlaylistSort::Recent, false);
        assert_eq!(pl, vec![2]);
        assert!(sv.is_empty());
        let (pl, _, sv) = filter_and_sort_playlists(&mixed, &devices, &saved, "", PlaylistFilter::YoutubeMusic, PlaylistSort::Recent, false);
        assert_eq!(pl, vec![3]);
        assert_eq!(sv, vec![1, 0]);

        let mut saved_with_album = saved.clone();
        saved_with_album.push(SavedCollection { kind: SavedCollectionKind::Album, ..make_saved("alb1", "Midnights", 300, false, None) });
        let (pl, dev, sv) = filter_and_sort_playlists(&playlists, &devices, &saved_with_album, "", PlaylistFilter::Albums, PlaylistSort::Recent, false);
        assert!(pl.is_empty() && dev.is_empty());
        assert_eq!(sv, vec![2]);

        // sorts preserve original indices and reverse cleanly when desc = true
        let (pl, _, sv) = filter_and_sort_playlists(&playlists, &devices, &saved, "", PlaylistFilter::All, PlaylistSort::Recent, false);
        assert_eq!(pl, vec![1, 2, 0]);
        assert_eq!(sv, vec![1, 0]);
        let (pl_rev, _, sv_rev) = filter_and_sort_playlists(&playlists, &devices, &saved, "", PlaylistFilter::All, PlaylistSort::Recent, true);
        assert_eq!(pl_rev, vec![0, 2, 1]);
        assert_eq!(sv_rev, vec![0, 1]);

        let (pl, _, sv) = filter_and_sort_playlists(&playlists, &devices, &saved, "", PlaylistFilter::All, PlaylistSort::Name, false);
        assert_eq!(pl, vec![1, 2, 0]);
        assert_eq!(sv, vec![1, 0]);

        let (pl, _, _) = filter_and_sort_playlists(&playlists, &devices, &saved, "", PlaylistFilter::All, PlaylistSort::MostSongs, false);
        assert_eq!(pl, vec![1, 2, 0]);
    }

    #[test]
    fn liked_and_offline_filters_separate_manual_smart_and_not_downloaded() {
        let mk = |id: &str, title: &str| SongItem {
            id: id.into(),
            title: title.into(),
            artists: Vec::new(),
            album: None,
            duration: Some(180),
            thumbnail: String::new(),
            explicit: false,
            music_video_type: None,
            source: None,
        };
        let songs = vec![mk("a", "One"), mk("b", "Two"), mk("c", "Three")];
        let offline: HashSet<String> = ["a".into(), "c".into()].into();
        let smart: HashSet<String> = ["c".into()].into();

        assert_eq!(filter_and_sort_liked(&songs, "", LikedSongFilter::Downloaded, SongSort::Custom, false, &offline), vec![0, 2]);
        assert_eq!(filter_and_sort_liked(&songs, "", LikedSongFilter::NotDownloaded, SongSort::Custom, false, &offline), vec![1]);
        assert_eq!(filter_and_sort_offline(&songs, &smart, "", OfflineSongFilter::Manual, SongSort::Custom, false), vec![0, 1]);
        assert_eq!(filter_and_sort_offline(&songs, &smart, "", OfflineSongFilter::Smart, SongSort::Custom, false), vec![2]);
    }

    #[test]
    fn filter_and_sort_artists_handles_diacritics_pinned_and_sort_orders() {
        let mk = |id: &str, name: &str, subs: Option<&str>, pinned: bool, at: i64| FollowedArtist {
            id: id.into(),
            name: name.into(),
            thumbnail: None,
            subscribers: subs.map(str::to_string),
            is_pinned: pinned,
            followed_at: at,
            latest_release: None,
            last_checked_at: None,
            has_unseen_release: false,
        };
        let artists = vec![
            mk("UC1", "Sơn Tùng M-TP", Some("10M subscribers"), false, 100),
            mk("UC2", "Đen Vâu", Some("5M subscribers"), true, 50),
            mk("UC3", "Hoàng Dũng", None, false, 200),
        ];
        let mut plays = HashMap::new();
        plays.insert("UC1".into(), 42);
        plays.insert("UC3".into(), 10);

        // diacritic-insensitive query
        let found = filter_and_sort_artists(&artists, &plays, &fold_phrase("son tung"), ArtistFilter::All, ArtistSort::Recent, false);
        assert_eq!(found, vec![0]);

        // pinned filter
        let pinned = filter_and_sort_artists(&artists, &plays, "", ArtistFilter::Pinned, ArtistSort::Recent, false);
        assert_eq!(pinned, vec![1]);

        // recent default: pinned first, then newest followed_at
        let recent = filter_and_sort_artists(&artists, &plays, "", ArtistFilter::All, ArtistSort::Recent, false);
        assert_eq!(recent, vec![1, 2, 0]);

        // A-Z
        let by_name = filter_and_sort_artists(&artists, &plays, "", ArtistFilter::All, ArtistSort::Name, false);
        assert_eq!(by_name, vec![1, 2, 0]);

        // Most played descending (default) and ascending (desc=true)
        let most = filter_and_sort_artists(&artists, &plays, "", ArtistFilter::All, ArtistSort::MostPlayed, false);
        assert_eq!(most, vec![0, 2, 1]);
        let least = filter_and_sort_artists(&artists, &plays, "", ArtistFilter::All, ArtistSort::MostPlayed, true);
        assert_eq!(least, vec![1, 2, 0]);
    }

    #[test]
    fn collect_artist_releases_orders_unseen_then_newest_year() {
        let mk_rel = |id: &str, year: Option<i64>, disc: i64| ArtistRelease {
            browse_id: id.into(),
            playlist_id: None,
            title: id.into(),
            year,
            cover: None,
            explicit: false,
            discovered_at: disc,
        };
        let artists = vec![
            FollowedArtist {
                id: "UC1".into(),
                name: "Old Seen".into(),
                thumbnail: None,
                subscribers: None,
                is_pinned: false,
                followed_at: 1,
                latest_release: Some(mk_rel("R1", Some(2026), 100)),
                last_checked_at: Some(100),
                has_unseen_release: false,
            },
            FollowedArtist {
                id: "UC2".into(),
                name: "New Unseen".into(),
                thumbnail: None,
                subscribers: None,
                is_pinned: false,
                followed_at: 2,
                latest_release: Some(mk_rel("R2", Some(2025), 200)),
                last_checked_at: Some(200),
                has_unseen_release: true,
            },
            FollowedArtist {
                id: "UC3".into(),
                name: "No Release".into(),
                thumbnail: None,
                subscribers: None,
                is_pinned: false,
                followed_at: 3,
                latest_release: None,
                last_checked_at: None,
                has_unseen_release: false,
            },
        ];
        let collected = collect_artist_releases(&artists, 12);
        assert_eq!(collected.len(), 2);
        assert_eq!(collected[0].1.browse_id, "R2");
        assert_eq!(collected[1].1.browse_id, "R1");
    }
}
