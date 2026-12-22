// the library tab, the phone's and the tv's together, filter chips, a listening stats card, category cards with covers peeking out, pinned playlists and the chosen list, with covers picked per playlist

use super::artwork::{self, Art, CoverChoice, CoverStyle, Shape};
use super::shelves::Frame;
use super::{Covers, Opened};
use crate::backend::{Backend, CollectionId, PlaylistEdit, LOCAL_LIKED_ID};
use crate::gfx::Color;
use crate::theme::{bold, font, ACCENT, ACCENT_INK, BORDER_GLASS, BORDER_SUBTLE, HOVER, PANEL, PILL_ACTIVE, SURFACE, SURFACE_HOVER, TEXT, TEXT_SECONDARY, TEXT_TERTIARY};
use crate::ui::{col, div, icon, id, id_at, row, sub, text, text_raw, Curve, El, Ui};
use crate::widgets::{bounce, filter_capsule, hover};
use mochy_core::library::{LibrarySnapshot, PlaylistSummary, SavedCollection, SavedCollectionKind};
use mochy_core::youtube::models::{AlbumItem, PlaylistItem, SongItem, YTItem};
use std::collections::{HashMap, HashSet};

// compact bento tile measurements
const TILE_W: f32 = 152.0;
const TILE_PAD: f32 = 6.0;
const ART_SIZE: f32 = TILE_W - TILE_PAD * 2.0;
const ART_RADIUS: f32 = 10.0;
const TILE_GAP: f32 = 12.0;

// cover picker popover measurements and dark panel colours
const PANEL_BG: Color = PANEL;
const PANEL_TILE: Color = SURFACE;
const PANEL_LIT: Color = SURFACE_HOVER;
const PICKER_PAD: f32 = 14.0;
const PREVIEW_GAP: f32 = 10.0;
const PREVIEW_SIZE: f32 = 134.0;
const PICKER_W: f32 = PICKER_PAD * 2.0 + PREVIEW_SIZE * 2.0 + PREVIEW_GAP;
const PICKER_ROW_H: f32 = 40.0;
const PICKER_EST_H: f32 = 456.0;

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
    // a right click on a song or a playlist, for its sheet
    Menu(YTItem),
    // the new playlist tile, which opens the playlist sheet
    NewPlaylist,
    OpenSpotifySync,
    DownloadAllLibrary,
    DownloadSongs(Vec<SongItem>),
    CancelDownloads,
    TogglePin(String),
    Delete(String),
    RemoveSaved { id: String, kind: SavedCollectionKind },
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

// the chips along the top, keeping "Liked" at index 2 for the rail shortcut
pub const FILTERS: [&str; 6] = ["All", "Playlists", "Liked", "Downloaded", "History", "From devices"];

#[derive(Default)]
pub struct LibraryPage {
    snapshot: Option<LibrarySnapshot>,
    offline_songs: Vec<SongItem>,
    // parsed once whenever a snapshot lands so every frame borrows from self with no allocation
    choices: Vec<Option<CoverChoice>>,
    device_choices: Vec<Option<CoverChoice>>,
    saved_choices: Vec<Option<CoverChoice>>,
    picker: Option<PickerTarget>,
    filter: usize,
    // a delete/remove waiting for its second press
    delete_armed: Option<String>,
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

    pub fn set_offline_songs(&mut self, songs: Vec<SongItem>) {
        self.offline_songs = songs;
    }

    pub fn snapshot(&self) -> Option<&LibrarySnapshot> {
        self.snapshot.as_ref()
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
            | LibraryAction::Menu(_)
            | LibraryAction::NewPlaylist
            | LibraryAction::OpenSpotifySync
            | LibraryAction::DownloadAllLibrary
            | LibraryAction::DownloadSongs(_)
            | LibraryAction::CancelDownloads => None,
        }
    }

    pub fn view<'a>(
        &'a mut self,
        ui: &mut Ui,
        covers: &mut Covers<'_>,
        frame: &Frame,
        offline_ids: &HashSet<String>,
        offline_active: &HashMap<String, f32>,
    ) -> (El<'a>, LibraryAction) {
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
        if ui.clicked(id("lib-sync-spotify")) {
            action = LibraryAction::OpenSpotifySync;
        }
        let downloading_count = offline_active.len();
        if ui.clicked(id("lib-download-all")) {
            action = if downloading_count > 0 {
                LibraryAction::CancelDownloads
            } else {
                LibraryAction::DownloadAllLibrary
            };
        }
        let this: &'a Self = self;
        let mut page = col().scroll_y(id("library")).w_full().h_full().pad(frame.top, frame.gutter, frame.bottom, frame.content_x);
        let subtitle = match &this.snapshot {
            None => "Loading your library…".to_string(),
            Some(snap) => library_summary(snap),
        };
        let dl_all_id = id("lib-download-all");
        let dl_all_lit = hover(ui, dl_all_id);
        let dl_all_press = bounce(ui, dl_all_id, 1.0, 0.96);
        let dl_all_btn = row()
            .id(dl_all_id)
            .h(38.0)
            .px(16.0)
            .gap(6.0)
            .radius(19.0)
            .align_center()
            .no_shrink()
            .bg(if downloading_count > 0 { PILL_ACTIVE } else { SURFACE.lerp(SURFACE_HOVER, dl_all_lit) })
            .stroke(1.0, BORDER_SUBTLE)
            .scale(dl_all_press)
            .child(icon(if downloading_count > 0 { "close" } else { "download" }, 13.0, if downloading_count > 0 { ACCENT } else { TEXT }))
            .child(text(
                if downloading_count > 0 {
                    format!("Cancel downloads ({downloading_count})")
                } else {
                    "Download all".to_string()
                },
                bold(13.0, TEXT),
            ));
        let new_h_id = id("lib-new-header");
        let new_h_lit = hover(ui, new_h_id);
        let new_h_press = bounce(ui, new_h_id, 1.0, 0.96);
        let header_row = col()
            .w_full()
            .gap(4.0)
            .child(text("Library", bold(26.0, TEXT)))
            .child(text(subtitle, font(13.0, TEXT_SECONDARY).lines(1)));
        let new_btn = row()
            .id(new_h_id)
            .h(38.0)
            .px(16.0)
            .gap(6.0)
            .radius(19.0)
            .align_center()
            .no_shrink()
            .bg(SURFACE.lerp(SURFACE_HOVER, new_h_lit))
            .stroke(1.0, BORDER_SUBTLE)
            .scale(new_h_press)
            .child(icon("plus", 13.0, TEXT))
            .child(text("New playlist", bold(13.0, TEXT)));
        let sp_id = id("lib-sync-spotify");
        let sp_lit = hover(ui, sp_id);
        let sp_press = bounce(ui, sp_id, 1.0, 0.96);
        let sp_btn = row()
            .id(sp_id)
            .h(38.0)
            .px(16.0)
            .gap(6.0)
            .radius(19.0)
            .align_center()
            .no_shrink()
            .bg(SURFACE.lerp(SURFACE_HOVER, sp_lit))
            .stroke(1.0, BORDER_SUBTLE)
            .scale(sp_press)
            .child(icon("update", 13.0, TEXT))
            .child(text("Sync Spotify", bold(13.0, TEXT)));
        let actions_row = row().wrap().gap(8.0).align_center().no_shrink().child(sp_btn).child(dl_all_btn).child(new_btn);
        let toolbar = row()
            .w_full()
            .wrap()
            .justify_between()
            .align_center()
            .gap(10.0)
            .margin(16.0, 0.0, 0.0, 0.0)
            .child(filter_capsule(ui, "lib-chip", &FILTERS, this.filter))
            .child(actions_row);
        page = page.child(header_row).child(toolbar);
        let Some(snap) = &this.snapshot else {
            return (div().w_full().h_full().child(page.child(skeleton_grid())), action);
        };
        let width = frame.width - frame.content_x - frame.gutter;
        match this.filter {
            0 => {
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
                        tiles = tiles.child(this.saved_tile(ui, covers, saved, i, "lib-saved-pin", "lib-saved-pin-more", &mut action));
                    }
                    page = page.child(heading("Pinned")).child(tiles);
                }
                let unpinned_saved: Vec<(usize, &SavedCollection)> = snap.saved_collections.iter().enumerate().filter(|(_, c)| !c.is_pinned).collect();
                if !unpinned_saved.is_empty() {
                    let mut tiles = row().wrap().align_start().gap(TILE_GAP);
                    for (i, saved) in unpinned_saved {
                        tiles = tiles.child(this.saved_tile(ui, covers, saved, i, "lib-saved-all", "lib-saved-all-more", &mut action));
                    }
                    page = page.child(heading("Saved")).child(tiles);
                }
                if !snap.recent_songs.is_empty() {
                    page = page.child(heading("Played lately")).child(song_list(ui, covers, &snap.recent_songs, 8, width, "lib-recent", "lib-recent-more", &mut action));
                }
            }
            1 => {
                let mut tiles = row().wrap().align_start().gap(TILE_GAP).margin(18.0, 0.0, 0.0, 0.0);
                tiles = tiles.child(liked_tile(ui, covers, snap, &mut action)).child(new_tile(ui));
                for (i, p) in snap.playlists.iter().enumerate() {
                    tiles = tiles.child(this.tile(ui, covers, p, i, &mut action));
                }
                // a device's playlists the listener chose to keep among their own, still read-only and labelled with the device
                for (i, p) in snap.device_playlists.iter().enumerate().filter(|(_, p)| p.in_my_playlists) {
                    let choice = this.device_choices.get(i).and_then(Option::as_ref);
                    tiles = tiles.child(device_tile(ui, covers, p, choice, i, &mut action));
                }
                page = page.child(tiles);
                if !snap.saved_collections.is_empty() {
                    let mut saved_tiles = row().wrap().align_start().gap(TILE_GAP);
                    for (i, saved) in snap.saved_collections.iter().enumerate() {
                        saved_tiles = saved_tiles.child(this.saved_tile(ui, covers, saved, i, "lib-saved", "lib-saved-more", &mut action));
                    }
                    page = page.child(heading("Saved")).child(saved_tiles);
                }
            }
            2 => {
                if ui.clicked(id("lib-liked-play")) && !snap.liked_songs.is_empty() {
                    action = LibraryAction::Play(snap.liked_songs.clone(), 0);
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
                let play = row()
                    .id(id("lib-liked-play"))
                    .h(34.0)
                    .px(16.0)
                    .gap(7.0)
                    .radius(17.0)
                    .align_center()
                    .bg(ACCENT)
                    .child(icon("play", 12.0, ACCENT_INK))
                    .child(text("Play all", bold(13.0, ACCENT_INK)));
                let dl_id = id("lib-liked-download");
                let dl_lit = hover(ui, dl_id);
                let dl_press = bounce(ui, dl_id, 1.0, 0.94);
                let (dl_icon, dl_label) = if active > 0 {
                    ("close", format!("Downloading ({done}/{downloadable})"))
                } else if all_done {
                    ("check", "Downloaded".to_string())
                } else {
                    ("download", "Download all".to_string())
                };
                let dl_liked = row()
                    .id(dl_id)
                    .h(34.0)
                    .px(14.0)
                    .gap(6.0)
                    .radius(17.0)
                    .align_center()
                    .bg(if all_done || active > 0 { PILL_ACTIVE } else { SURFACE.lerp(SURFACE_HOVER, dl_lit) })
                    .stroke(1.0, BORDER_SUBTLE)
                    .scale(dl_press)
                    .child(icon(dl_icon, 12.0, if all_done || active > 0 { ACCENT } else { TEXT }))
                    .child(text(dl_label, bold(13.0, TEXT)));
                let controls = row()
                    .self_start()
                    .gap(8.0)
                    .align_center()
                    .margin(18.0, 0.0, 12.0, 0.0)
                    .child(play)
                    .child_if(downloadable > 0, || dl_liked);
                page = page.child_if(!snap.liked_songs.is_empty(), || controls).child(song_list(ui, covers, &snap.liked_songs, 500, width, "lib-liked-row", "lib-liked-more", &mut action));
                if snap.liked_songs.is_empty() {
                    page = page.child(text("Songs you like show up here — or use Sync Spotify above to import your library.", font(14.0, TEXT_TERTIARY)).margin(18.0, 0.0, 0.0, 4.0));
                }
            }
            3 => {
                if ui.clicked(id("lib-offline-play")) && !this.offline_songs.is_empty() {
                    action = LibraryAction::Play(this.offline_songs.clone(), 0);
                }
                if ui.clicked(id("lib-offline-cancel")) && downloading_count > 0 {
                    action = LibraryAction::CancelDownloads;
                }
                let play = row()
                    .id(id("lib-offline-play"))
                    .h(34.0)
                    .px(16.0)
                    .gap(7.0)
                    .radius(17.0)
                    .align_center()
                    .bg(ACCENT)
                    .child(icon("play", 12.0, ACCENT_INK))
                    .child(text("Play all", bold(13.0, ACCENT_INK)));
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
                    .bg(PILL_ACTIVE.lerp(SURFACE_HOVER, cancel_lit))
                    .stroke(1.0, BORDER_SUBTLE)
                    .scale(cancel_press)
                    .child(icon("close", 12.0, ACCENT))
                    .child(text(format!("Downloading ({downloading_count}) · Cancel"), bold(13.0, TEXT)));
                let has_controls = !this.offline_songs.is_empty() || downloading_count > 0;
                let controls = row()
                    .self_start()
                    .gap(8.0)
                    .align_center()
                    .margin(18.0, 0.0, 12.0, 0.0)
                    .child_if(!this.offline_songs.is_empty(), || play)
                    .child_if(downloading_count > 0, || cancel);
                page = page
                    .child_if(has_controls, || controls)
                    .child(song_list(ui, covers, &this.offline_songs, 1000, width, "lib-offline-row", "lib-offline-more", &mut action));
                if this.offline_songs.is_empty() && downloading_count == 0 {
                    page = page.child(text("Downloaded songs show up here for offline playback. Click the download button on the player bar or any song menu.", font(14.0, TEXT_TERTIARY)).margin(18.0, 0.0, 0.0, 4.0));
                }
            }
            4 => {
                page = page.child(song_list(ui, covers, &snap.recent_songs, 200, width, "lib-history", "lib-history-more", &mut action).margin(18.0, 0.0, 0.0, 0.0));
                if snap.recent_songs.is_empty() {
                    page = page.child(text("What you play shows up here.", font(14.0, TEXT_TERTIARY)).margin(18.0, 0.0, 0.0, 4.0));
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
                    page = page.child(text("Pair your phone in Settings, Device integration, and its playlists show up here.", font(14.0, TEXT_TERTIARY)).margin(18.0, 0.0, 0.0, 4.0));
                }
            }
        }

        let active = this.active_picker();
        let open = ui.flag(id("cover-picker-open"), active.is_some(), 0.2);
        let armed = this.delete_armed.as_deref();
        let overlay = active.map(|(item, choice)| {
            let is_armed = armed == Some(item.id);
            cover_picker(ui, covers, frame, item, choice, open.max(0.01), is_armed, &mut action)
        });
        (div().w_full().h_full().child(page).child_opt(overlay), action)
    }

    fn tile<'a>(&'a self, ui: &mut Ui, covers: &mut Covers<'_>, playlist: &'a PlaylistSummary, i: usize, action: &mut LibraryAction) -> El<'a> {
        let choice = self.choices.get(i).and_then(Option::as_ref);
        let open_here = matches!(&self.picker, Some(PickerTarget::Playlist { id }) if id == &playlist.id);
        playlist_tile(ui, covers, playlist, choice, i, open_here, action)
    }

    #[allow(clippy::too_many_arguments)]
    fn saved_tile<'a>(
        &'a self,
        ui: &mut Ui,
        covers: &mut Covers<'_>,
        saved: &'a SavedCollection,
        i: usize,
        id_prefix: &'static str,
        more_prefix: &'static str,
        action: &mut LibraryAction,
    ) -> El<'a> {
        let choice = self.saved_choices.get(i).and_then(Option::as_ref);
        let open_here = matches!(
            &self.picker,
            Some(PickerTarget::Saved { id, kind, .. }) if id == &saved.id && kind == &saved.kind
        );
        saved_tile(ui, covers, saved, choice, id_prefix, more_prefix, i, open_here, action)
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
    text(words, bold(18.0, TEXT_SECONDARY)).margin(22.0, 0.0, 10.0, 0.0)
}

// compact bento recap card: plays, minutes, top artists and small stacked covers
fn stats_card<'a>(covers: &mut Covers<'_>, snap: &'a LibrarySnapshot, width: f32) -> El<'a> {
    let recap = &snap.recap;
    let hours = recap.minutes / 60;
    let time = if hours > 0 { format!("{hours}h {}m", recap.minutes % 60) } else { format!("{}m", recap.minutes) };
    let big = |value: String, label: &'static str| col().gap(2.0).child(text(value, bold(26.0, TEXT))).child(text(label, font(12.0, TEXT_SECONDARY)));
    let artists = recap.top_artists.iter().take(3).map(|a| a.name.as_str()).collect::<Vec<_>>().join(" · ");
    let mut stack = row().gap(-12.0).align_center();
    for entry in recap.top_songs.iter().take(5) {
        let art = covers.get(&entry.song.thumbnail, 52.0, 52.0);
        let tile = match art {
            Some(img) => crate::ui::image(img).size(52.0, 52.0).radius(10.0),
            None => div().size(52.0, 52.0).radius(10.0).bg(SURFACE_HOVER),
        };
        stack = stack.child(tile.stroke(2.0, SURFACE));
    }
    let wide = width > 680.0;
    let numbers = row().gap(28.0).child(big(recap.plays.to_string(), "plays")).child(big(time, "listened"));
    let words = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(8.0)
        .child(text(crate::i18n::tr(format!("{} so far", recap.month_label).into()), bold(12.0, TEXT_SECONDARY)))
        .child(numbers)
        .child_if(!artists.is_empty(), || text(crate::i18n::tr(format!("Most played: {artists}").into()), font(12.5, TEXT_SECONDARY).lines(1)));
    let body = if wide { row().w_full().gap(20.0).align_center().child(words).child(stack) } else { row().w_full().child(words) };
    col().w_full().p(16.0).radius(14.0).bg(SURFACE).stroke(1.0, BORDER_SUBTLE).child(body)
}

// 4 compact bento shortcut cards
fn category_cards<'a>(ui: &mut Ui, snap: &'a LibrarySnapshot, action: &mut LibraryAction) -> El<'a> {
    let cards: [(&'static str, &'static str, String, usize); 4] = [
        ("heartFilled", "Liked songs", song_count(snap.liked_songs.len()), 2),
        (
            "libraryFilled",
            "Playlists",
            format!("{} playlists", snap.playlists.len() + snap.device_playlists.iter().filter(|p| p.in_my_playlists).count() + snap.saved_collections.len()),
            1,
        ),
        ("clock", "Played lately", song_count(snap.recent_songs.len()), 4),
        ("phone", "From devices", format!("{} playlists", snap.device_playlists.len()), 5),
    ];
    let mut grid = row().w_full().gap(10.0).wrap();
    for (k, (glyph, title, count, filter)) in cards.into_iter().enumerate() {
        let me = id_at("lib-cat", k);
        if ui.clicked(me) {
            *action = LibraryAction::Filter(filter);
        }
        let lit = hover(ui, me);
        let press = bounce(ui, me, 1.0, 0.97);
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
                .bg(SURFACE.lerp(SURFACE_HOVER, lit))
                .stroke(1.0, BORDER_SUBTLE)
                .scale(press)
                .child(row().size(36.0, 36.0).radius(10.0).center().no_shrink().bg(SURFACE_HOVER).child(icon(glyph, 16.0, TEXT)))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(text(title, bold(14.5, TEXT).lines(1)))
                        .child(text(count, font(12.0, TEXT_SECONDARY).lines(1))),
                ),
        );
    }
    grid
}

// unified 48px track table rows with optional album column on wide viewports and ••• menu
#[allow(clippy::too_many_arguments)]
fn song_list<'a>(
    ui: &mut Ui,
    covers: &mut Covers<'_>,
    songs: &'a [SongItem],
    max: usize,
    width: f32,
    key: &'static str,
    more_key: &'static str,
    action: &mut LibraryAction,
) -> El<'a> {
    let show_album = width >= 720.0;
    let album_w = (width * 0.24).clamp(130.0, 220.0);
    let mut list = col().w_full().gap(2.0);
    for (i, song) in songs.iter().enumerate().take(max) {
        let me = id_at(key, i);
        let more = id_at(more_key, i);
        let lit = hover(ui, me).max(hover(ui, more));
        let m_lit = hover(ui, more);
        if ui.clicked(me) {
            *action = LibraryAction::Play(songs.to_vec(), i);
        }
        if ui.context_clicked(me) || ui.clicked(more) {
            *action = LibraryAction::Menu(YTItem::Song(song.clone()));
        }
        let art = match covers.get(&song.thumbnail, 40.0, 40.0) {
            Some(img) => crate::ui::image(img).size(40.0, 40.0).radius(8.0).no_shrink(),
            None => div().size(40.0, 40.0).radius(8.0).bg(SURFACE).no_shrink(),
        };
        let album_name = song.album.as_ref().map(|a| a.name.as_str()).filter(|n| !n.is_empty()).unwrap_or("");
        let dur = song.duration.filter(|&d| d > 0).map(|d| format!("{}:{:02}", d / 60, d % 60));
        list = list.child(
            row()
                .id(me)
                .w_full()
                .h(48.0)
                .px(6.0)
                .gap(10.0)
                .radius(10.0)
                .align_center()
                .bg(SURFACE_HOVER.with_alpha(lit))
                .child(row().w(26.0).no_shrink().justify_center().child(text((i + 1).to_string(), font(11.5, TEXT_TERTIARY))))
                .child(art)
                .child(col().grow(1.0).min_w(0.0).gap(2.0).child(text_raw(song.title.as_str(), font(13.5, TEXT).lines(1))).child(text(song.artist_names(), font(12.0, TEXT_SECONDARY).lines(1))))
                .child_if(show_album, || {
                    row()
                        .w(album_w)
                        .no_shrink()
                        .min_w(0.0)
                        .clip()
                        .child(text(album_name.to_string(), font(12.0, TEXT_SECONDARY).lines(1)).grow(1.0).min_w(0.0))
                })
                .child(
                    row()
                        .w(44.0)
                        .no_shrink()
                        .justify_end()
                        .child_opt(dur.map(|d| text(d, font(11.0, TEXT_TERTIARY).lines(1)).no_shrink())),
                )
                .child(
                    row()
                        .id(more)
                        .size(28.0, 28.0)
                        .radius(8.0)
                        .center()
                        .no_shrink()
                        .opacity(lit)
                        .bg(SURFACE_HOVER.with_alpha(m_lit))
                        .child(icon("more", 14.0, TEXT_SECONDARY.lerp(TEXT, m_lit))),
                ),
        );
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
        .bg(SURFACE_HOVER.with_alpha(lit))
        .scale(press)
        .child(
            col()
                .size(ART_SIZE, ART_SIZE)
                .radius(ART_RADIUS)
                .center()
                .stroke(1.0, BORDER_SUBTLE)
                .child(row().size(40.0, 40.0).radius(20.0).center().bg(SURFACE.lerp(SURFACE_HOVER, lit)).child(icon("plus", 16.0, TEXT))),
        )
        .child(text("New playlist", font(13.0, TEXT).lines(1)))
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
        .bg(SURFACE_HOVER.with_alpha(h))
        .scale(press)
        .child(art)
        .child(
            col()
                .margin(8.0, 0.0, 0.0, 0.0)
                .min_w(0.0)
                .child(text("Liked songs", font(13.0, TEXT).lines(1)))
                .child(text(song_count(snap.liked_songs.len()), font(11.5, TEXT_SECONDARY).lines(1)).margin(2.0, 0.0, 0.0, 0.0)),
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
                .map(|s| vec![mochy_core::youtube::models::ArtistRef { name: s.to_string(), id: None }])
                .unwrap_or_default(),
            year: None,
            thumbnail: saved.cover.clone().unwrap_or_default(),
            explicit: false,
        }),
    }
}

#[allow(clippy::too_many_arguments)]
fn saved_tile<'a>(
    ui: &mut Ui,
    covers: &mut Covers<'_>,
    saved: &'a SavedCollection,
    choice: Option<&'a CoverChoice>,
    id_prefix: &'static str,
    more_prefix: &'static str,
    index: usize,
    picker_here: bool,
    action: &mut LibraryAction,
) -> El<'a> {
    let me = id_at(id_prefix, index);
    let more = id_at(more_prefix, index);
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
        .stroke(0.75, Color::WHITE.with_alpha(0.14))
        .opacity(if picker_here { 1.0 } else { h })
        .scale(more_press)
        .child(icon("more", 15.0, TEXT));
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
                .bg(SURFACE)
                .stroke(1.0, BORDER_SUBTLE)
                .child(icon(if saved.kind == SavedCollectionKind::Album { "album" } else { "music" }, 28.0, TEXT_SECONDARY)),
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
        .child_if(saved.is_pinned, || icon("pin", 11.0, TEXT_SECONDARY))
        .child(icon("heartFilled", 10.0, TEXT_SECONDARY))
        .child(text(label.to_string(), font(11.5, TEXT_SECONDARY).lines(1)));
    col()
        .id(me)
        .w(TILE_W)
        .no_shrink()
        .p(TILE_PAD)
        .radius(12.0)
        .bg(SURFACE_HOVER.with_alpha(h))
        .scale(press)
        .child(art)
        .child(col().margin(8.0, 0.0, 0.0, 0.0).min_w(0.0).child(text_raw(saved.title.as_str(), font(13.0, TEXT).lines(1))).child(sub_row))
}

#[allow(clippy::too_many_arguments)]
fn playlist_tile<'a>(
    ui: &mut Ui,
    covers: &mut Covers<'_>,
    playlist: &'a PlaylistSummary,
    choice: Option<&'a CoverChoice>,
    index: usize,
    picker_here: bool,
    action: &mut LibraryAction,
) -> El<'a> {
    let me = id_at("lib-playlist", index);
    let more = id_at("lib-more", index);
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
        .stroke(0.75, Color::WHITE.with_alpha(0.14))
        .opacity(if picker_here { 1.0 } else { h })
        .scale(more_press)
        .child(icon("more", 15.0, TEXT));

    let art = div()
        .size(ART_SIZE, ART_SIZE)
        .no_shrink()
        .child(artwork::artwork(covers, artwork::summary_art(playlist, choice), Shape::Rounded(ART_RADIUS), ART_SIZE, ART_SIZE))
        .child(more_btn);

    let sub_row = row()
        .gap(5.0)
        .margin(2.0, 0.0, 0.0, 0.0)
        .child_if(playlist.is_pinned, || icon("pin", 11.0, TEXT_SECONDARY))
        .child(text(song_count(playlist.song_ids.len()), font(11.5, TEXT_SECONDARY).lines(1)));

    col()
        .id(me)
        .w(TILE_W)
        .no_shrink()
        .p(TILE_PAD)
        .radius(12.0)
        .bg(SURFACE_HOVER.with_alpha(h))
        .scale(press)
        .child(art)
        .child(col().margin(8.0, 0.0, 0.0, 0.0).min_w(0.0).child(text_raw(playlist.name.as_str(), font(13.0, TEXT).lines(1))).child(sub_row))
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
        .radius(12.0)
        .bg(SURFACE_HOVER.with_alpha(h))
        .scale(press)
        .child(art)
        .child(
            col()
                .margin(8.0, 0.0, 0.0, 0.0)
                .min_w(0.0)
                .child(text_raw(playlist.name.as_str(), font(13.0, TEXT).lines(1)))
                .child(text(detail, font(11.5, TEXT_SECONDARY).lines(1)).margin(2.0, 0.0, 0.0, 0.0)),
        )
}

#[allow(clippy::too_many_arguments)]
fn cover_picker<'a>(
    ui: &mut Ui,
    covers: &mut Covers<'_>,
    frame: &Frame,
    item: PickerItem<'a>,
    choice: Option<&'a CoverChoice>,
    open: f32,
    delete_armed: bool,
    action: &mut LibraryAction,
) -> El<'a> {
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
                .child(text(heading_label, bold(15.0, TEXT).lines(1)))
                .child(text_raw(item.title, font(12.0, TEXT_SECONDARY).lines(1)).margin(1.0, 0.0, 0.0, 0.0)),
        )
        .child(
            row()
                .id(close)
                .size(28.0, 28.0)
                .radius(14.0)
                .center()
                .bg(Color::WHITE.with_alpha(0.08 + 0.1 * close_h))
                .child(icon("close", 12.0, Color::WHITE.with_alpha(0.85))),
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
        let art = Art::Generated { style, title: item.title, seed: item.id, artwork: item.top_art };
        let preview = artwork::artwork(covers, art, Shape::Rounded(12.0), PREVIEW_SIZE, PREVIEW_SIZE)
            .stroke(if selected { 2.0 } else { 0.75 }, if selected { ACCENT } else { Color::WHITE.with_alpha(0.08) });
        grid = grid.child(
            col()
                .id(preview_id)
                .w(PREVIEW_SIZE)
                .gap(5.0)
                .scale(press)
                .child(preview)
                .child(text(style_label(style), font(11.5, if selected { TEXT } else { TEXT_SECONDARY }).lines(1))),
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
        .bg(PANEL_TILE)
        .clip()
        .child(picker_row(ui, pick_picture, "album", "Choose a picture…", using_picked))
        .child(div().h(1.0).w_full().bg(Color::WHITE.with_alpha(0.06)))
        .child(picker_row(ui, clear_cover, "music", default_label, using_default))
        .child(div().h(1.0).w_full().bg(Color::WHITE.with_alpha(0.06)))
        .child(picker_row(ui, pin, "pin", if item.is_pinned { "Unpin" } else { "Pin to the top" }, false))
        .child(div().h(1.0).w_full().bg(Color::WHITE.with_alpha(0.06)))
        .child(picker_row(ui, delete, "close", remove_label, delete_armed));

    let panel = col()
        .absolute(Some(top), None, None, Some(left))
        .w(PICKER_W)
        .p(PICKER_PAD)
        .gap(12.0)
        .radius(16.0)
        .bg(PANEL_BG)
        .stroke(1.0, BORDER_GLASS)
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
    row()
        .id(me)
        .h(PICKER_ROW_H)
        .px(12.0)
        .gap(10.0)
        .align_center()
        .bg(if active { PILL_ACTIVE } else { PANEL_LIT.with_alpha(lit) })
        .child(icon(glyph, 16.0, if active { TEXT } else { Color::WHITE.with_alpha(0.85) }))
        .child(text(label, font(13.5, TEXT)).grow(1.0).min_w(0.0))
        .child_if(active, || icon("check", 14.0, ACCENT))
}

fn skeleton_grid<'a>() -> El<'a> {
    let block = |w: f32, h: f32, r: f32| div().size(w, h).no_shrink().radius(r).bg(SURFACE);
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
    let playlists = match snap.playlists.len() + snap.device_playlists.iter().filter(|p| p.in_my_playlists).count() + snap.saved_collections.len() {
        0 => None,
        1 => Some("1 playlist".to_string()),
        n => Some(format!("{n} playlists")),
    };
    let liked = match snap.liked_songs.len() {
        0 => None,
        1 => Some("1 liked song".to_string()),
        n => Some(format!("{n} liked songs")),
    };
    match (playlists, liked) {
        (Some(p), Some(l)) => format!("{p} · {l}"),
        (Some(p), None) => p,
        (None, Some(l)) => l,
        (None, None) => "Your playlists and liked songs".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_cover_parses_styles_and_paths() {
        assert_eq!(parse_cover_choice(None), None);
        assert_eq!(parse_cover_choice(Some("   ")), None);
        assert_eq!(parse_cover_choice(Some("gt")), Some(CoverChoice::Generated(CoverStyle::GradientTop)));
        assert_eq!(parse_cover_choice(Some("bd")), Some(CoverChoice::Generated(CoverStyle::Backdrop)));
        assert_eq!(parse_cover_choice(Some("/covers/img.1.jpg")), Some(CoverChoice::Picked("/covers/img.1.jpg".into())));
    }
}
