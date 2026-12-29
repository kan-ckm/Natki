// unified cross-surface drag and drop controller for songs and playlists:
// - drag songs from any list into sidebar playlists / Liked / New playlist
// - dwell-hover on sidebar Library to auto-open Library while keeping the song drag alive
// - dwell-hover or drop on Queue pill, and insert at exact slots inside Queue
// - drag playlists to reorder within Sidebar or Library (never nested into another playlist)
// - drag songs or playlists outside the window to copy the share link

use super::{playlist_form, PaneTab, Shell, Tab};
use crate::backend::{PlaylistEdit, LOCAL_LIKED_ID};
use crate::gfx::{Color, Rect, Scene, TextSystem};
use crate::theme::{
    accent, bold, border_glass, border_subtle, font, panel, surface, surface_hover, text_color,
    text_secondary,
};
use crate::ui::{col, icon, id, image, row, text_raw, DragItem, Id, Ui};
use natki_core::youtube::models::SongItem;

const DRAG_THRESHOLD: f32 = 7.0;
const DWELL_LIBRARY_SECS: f32 = 0.42;
const DWELL_QUEUE_SECS: f32 = 0.38;
const DWELL_FOLDER_SECS: f32 = 0.42;
const CARD_W: f32 = 248.0;
const CARD_H: f32 = 58.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SidebarDropVisual {
    None,
    SongInside,
    GroupFolder,
    InsertAbove,
    InsertBelow,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum DropTarget {
    RailLiked,
    RailPlaylist { playlist_id: String, name: String, tile_id: Id },
    RailNewPlaylist,
    RailNavLibrary,
    LibraryLiked { tile_id: Id },
    LibraryPlaylist { playlist_id: String, name: String, tile_id: Id },
    PillQueue,
    QueueSlot { insert_at: usize, is_next: bool },
    ReorderPlaylist { onto_id: String, tile_id: Id },
    FolderHeader { folder_id: String, name: String, tile_id: Id, collapsed: bool },
    SidebarPlaylistSlot { onto_id: String, folder_id: Option<String>, after: bool, tile_id: Id },
    GroupIntoNewFolder { with_id: String, tile_id: Id },
    ReorderFolder { onto_folder_id: String, tile_id: Id },
    OutsideWindow,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum DwellKind {
    Library,
    Queue,
    Folder(String),
}

#[derive(Clone, Debug)]
struct PendingDrag {
    item: DragItem,
    start: (f32, f32),
}

#[derive(Clone, Debug)]
struct ActiveDrag {
    item: DragItem,
    extra_songs: Vec<SongItem>,
    pointer: (f32, f32),
    last_inside: (f32, f32),
    target: Option<DropTarget>,
    dwell_kind: Option<DwellKind>,
    dwell_since: f32,
    copied_outside: bool,
    from_queue: Option<usize>,
}

#[derive(Default)]
pub(crate) struct SongDrag {
    pending: Option<PendingDrag>,
    active: Option<ActiveDrag>,
    // targets registered during the current frame for hit-testing on the next/current drop resolution
    frame_targets: Vec<(Id, DropTarget)>,
    queue_slot: Option<DropTarget>,
}

pub(crate) fn song_share_link(song: &SongItem) -> String {
    if song.source.is_none() {
        format!("https://music.youtube.com/watch?v={}", song.id)
    } else {
        let artists = song.artist_names();
        if artists.is_empty() {
            song.title.clone()
        } else {
            format!("{} — {}", song.title, artists)
        }
    }
}

pub(crate) fn playlist_share_link(playlist_id: &str, name: &str) -> String {
    let raw = playlist_id.strip_prefix("VL").unwrap_or(playlist_id);
    if raw.starts_with("PL") || raw.starts_with("OLAK") || raw.starts_with("RD") {
        format!("https://music.youtube.com/playlist?list={raw}")
    } else {
        name.to_string()
    }
}

pub(crate) fn build_external_payload(
    item: &DragItem,
    extra_songs: &[SongItem],
) -> Option<crate::external_drag::ExternalDragPayload> {
    match item {
        DragItem::Song(song) => {
            if extra_songs.is_empty() {
                let text = song_share_link(song);
                let url = text.starts_with("http").then(|| text.clone());
                Some(crate::external_drag::ExternalDragPayload {
                    text,
                    url,
                    is_playlist: false,
                    is_batch: false,
                })
            } else {
                let mut links = Vec::with_capacity(1 + extra_songs.len());
                links.push(song_share_link(song));
                for s in extra_songs {
                    links.push(song_share_link(s));
                }
                Some(crate::external_drag::ExternalDragPayload {
                    text: links.join("\n"),
                    url: None,
                    is_playlist: false,
                    is_batch: true,
                })
            }
        }
        DragItem::Playlist { id, name, .. } => {
            let text = playlist_share_link(id, name);
            let url = text.starts_with("http").then(|| text.clone());
            Some(crate::external_drag::ExternalDragPayload {
                text,
                url,
                is_playlist: true,
                is_batch: false,
            })
        }
        DragItem::Folder { .. } => None,
    }
}

impl SongDrag {
    pub fn is_active(&self) -> bool {
        self.active.is_some()
    }

    pub fn is_song_active(&self) -> bool {
        matches!(self.active.as_ref().map(|a| &a.item), Some(DragItem::Song(_)))
    }

    pub fn is_playlist_active(&self) -> bool {
        matches!(self.active.as_ref().map(|a| &a.item), Some(DragItem::Playlist { .. }))
    }

    pub fn is_folder_active(&self) -> bool {
        matches!(self.active.as_ref().map(|a| &a.item), Some(DragItem::Folder { .. }))
    }

    pub fn dragged_playlist_id(&self) -> Option<&str> {
        match self.active.as_ref().map(|a| &a.item) {
            Some(DragItem::Playlist { id, .. }) => Some(id.as_str()),
            _ => None,
        }
    }

    pub fn dragged_folder_id(&self) -> Option<&str> {
        match self.active.as_ref().map(|a| &a.item) {
            Some(DragItem::Folder { id, .. }) => Some(id.as_str()),
            _ => None,
        }
    }

    pub fn is_dragged_playlist_reorderable(&self) -> bool {
        matches!(self.active.as_ref().map(|a| &a.item), Some(DragItem::Playlist { reorderable: true, .. }))
    }

    pub fn is_target_id(&self, tid: Id) -> bool {
        match self.active.as_ref().and_then(|a| a.target.as_ref()) {
            Some(DropTarget::RailLiked) => tid == id("rail-liked"),
            Some(DropTarget::RailNewPlaylist) => tid == id("rail-new"),
            Some(DropTarget::RailNavLibrary) => tid == id("nav-library"),
            Some(DropTarget::PillQueue) => tid == id("pill-queue"),
            Some(DropTarget::RailPlaylist { tile_id, .. })
            | Some(DropTarget::LibraryLiked { tile_id })
            | Some(DropTarget::LibraryPlaylist { tile_id, .. })
            | Some(DropTarget::ReorderPlaylist { tile_id, .. })
            | Some(DropTarget::FolderHeader { tile_id, .. })
            | Some(DropTarget::SidebarPlaylistSlot { tile_id, .. })
            | Some(DropTarget::GroupIntoNewFolder { tile_id, .. })
            | Some(DropTarget::ReorderFolder { tile_id, .. }) => *tile_id == tid,
            _ => false,
        }
    }

    pub fn sidebar_drop_visual(&self, tid: Id) -> SidebarDropVisual {
        match self.active.as_ref().and_then(|a| a.target.as_ref()) {
            Some(DropTarget::RailPlaylist { tile_id, .. }) if *tile_id == tid => SidebarDropVisual::SongInside,
            Some(DropTarget::GroupIntoNewFolder { tile_id, .. }) if *tile_id == tid => SidebarDropVisual::GroupFolder,
            Some(DropTarget::SidebarPlaylistSlot { tile_id, after: false, .. }) if *tile_id == tid => SidebarDropVisual::InsertAbove,
            Some(DropTarget::SidebarPlaylistSlot { tile_id, after: true, .. }) if *tile_id == tid => SidebarDropVisual::InsertBelow,
            _ => SidebarDropVisual::None,
        }
    }

    pub fn folder_dwell_progress(&self, folder_id: &str, now: f32) -> f32 {
        let Some(a) = &self.active else { return 0.0 };
        match &a.dwell_kind {
            Some(DwellKind::Folder(fid)) if fid == folder_id => ((now - a.dwell_since) / DWELL_FOLDER_SECS).clamp(0.0, 1.0),
            _ => 0.0,
        }
    }

    pub fn is_hovering_pill_queue(&self) -> bool {
        self.is_target_id(id("pill-queue"))
    }

    pub fn library_dwell_progress(&self, now: f32) -> f32 {
        let Some(a) = &self.active else { return 0.0 };
        if a.dwell_kind != Some(DwellKind::Library) {
            return 0.0;
        }
        ((now - a.dwell_since) / DWELL_LIBRARY_SECS).clamp(0.0, 1.0)
    }

    pub fn queue_dwell_progress(&self, now: f32) -> f32 {
        let Some(a) = &self.active else { return 0.0 };
        if a.dwell_kind != Some(DwellKind::Queue) {
            return 0.0;
        }
        ((now - a.dwell_since) / DWELL_QUEUE_SECS).clamp(0.0, 1.0)
    }

    pub fn register_target(&mut self, tile_id: Id, target: DropTarget) {
        self.frame_targets.push((tile_id, target));
    }

    pub fn register_queue_slot(&mut self, insert_at: usize, is_next: bool) {
        self.queue_slot = Some(DropTarget::QueueSlot { insert_at, is_next });
    }

    pub fn clear_frame_targets(&mut self) {
        self.frame_targets.clear();
        self.queue_slot = None;
    }

    // seamless handoff when a row lifted by reorder_hold is dragged horizontally out of its list
    pub fn handoff_from_reorder(
        &mut self,
        song: SongItem,
        pointer: (f32, f32),
        _time: f32,
        from_queue: Option<usize>,
    ) {
        self.pending = None;
        self.active = Some(ActiveDrag {
            item: DragItem::Song(song),
            extra_songs: Vec::new(),
            pointer,
            last_inside: pointer,
            target: None,
            dwell_kind: None,
            dwell_since: 0.0,
            copied_outside: false,
            from_queue,
        });
    }

    pub fn begin_frame(&mut self, ui: &mut Ui, blocked: bool) {
        self.clear_frame_targets();
        if crate::system::MOBILE || blocked {
            if blocked {
                self.pending = None;
                self.active = None;
            }
            ui.set_song_drag_active(false);
            ui.set_playlist_drag_active(false);
            ui.set_folder_drag_active(false);
            return;
        }
        if self.active.is_none() && ui.input.pressed && !ui.is_dragging_scrollbar() && !ui.is_text_dragging() {
            if let (Some((_id, item)), Some(pos)) = (ui.drag_item_under_pointer(), ui.input.pointer) {
                self.pending = Some(PendingDrag { item, start: pos });
            }
        }
        if let Some(p) = &self.pending {
            if !ui.input.down {
                self.pending = None;
            } else if ui.is_dragging_scrollbar() || ui.is_text_dragging() {
                self.pending = None;
            } else if let Some(pos) = ui.input.pointer {
                if (pos.0 - p.start.0).hypot(pos.1 - p.start.1) > DRAG_THRESHOLD {
                    let item = p.item.clone();
                    self.pending = None;
                    self.active = Some(ActiveDrag {
                        item,
                        extra_songs: Vec::new(),
                        pointer: pos,
                        last_inside: pos,
                        target: None,
                        dwell_kind: None,
                        dwell_since: 0.0,
                        copied_outside: false,
                        from_queue: None,
                    });
                }
            }
        }
        if let Some(a) = self.active.as_mut() {
            if let Some(pos) = ui.input.pointer {
                a.pointer = pos;
                if !ui.input.pointer_outside {
                    a.last_inside = pos;
                }
            }
            let is_song = matches!(a.item, DragItem::Song(_));
            let is_playlist = matches!(a.item, DragItem::Playlist { .. });
            let is_folder = matches!(a.item, DragItem::Folder { .. });
            ui.suppress_clicks();
            ui.set_song_drag_active(is_song);
            ui.set_playlist_drag_active(is_playlist);
            ui.set_folder_drag_active(is_folder);
            ui.keep_moving();
        } else {
            ui.set_song_drag_active(false);
            ui.set_playlist_drag_active(false);
            ui.set_folder_drag_active(false);
        }
    }
}

fn target_allowed(item: &DragItem, target: &DropTarget) -> bool {
    match item {
        DragItem::Song(_) => match target {
            DropTarget::ReorderPlaylist { .. }
            | DropTarget::SidebarPlaylistSlot { .. }
            | DropTarget::GroupIntoNewFolder { .. }
            | DropTarget::ReorderFolder { .. } => false,
            DropTarget::FolderHeader { collapsed, .. } => *collapsed,
            _ => true,
        },
        DragItem::Playlist { id, reorderable, .. } => match target {
            DropTarget::OutsideWindow => true,
            DropTarget::ReorderPlaylist { onto_id, .. }
            | DropTarget::SidebarPlaylistSlot { onto_id, .. } => *reorderable && onto_id != id,
            DropTarget::GroupIntoNewFolder { with_id, .. } => *reorderable && with_id != id,
            DropTarget::FolderHeader { .. } => *reorderable,
            _ => false,
        },
        DragItem::Folder { id, .. } => match target {
            DropTarget::ReorderFolder { onto_folder_id, .. } => onto_folder_id != id,
            _ => false,
        },
    }
}

// resolves hover targets, runs dwell auto-navigation, executes drop on release, and renders the floating drag card
pub(super) fn finish_frame(
    shell: &mut Shell,
    ui: &mut Ui,
    scene: &mut Scene,
    text_system: &mut TextSystem,
    width: f32,
    height: f32,
    time: f32,
) {
    if shell.song_drag.active.is_none() {
        return;
    }

    let mut extra_to_attach: Option<Vec<SongItem>> = None;
    if let Some(a) = shell.song_drag.active.as_ref() {
        if a.extra_songs.is_empty() && shell.multi_select.len() > 1 {
            if let DragItem::Song(s) = &a.item {
                if shell.multi_select.contains(&s.id) {
                    extra_to_attach = Some(shell.multi_select.selected_songs());
                }
            }
        }
    }
    if let Some(batch) = extra_to_attach {
        if let Some(a) = shell.song_drag.active.as_mut() {
            if let DragItem::Song(s) = &a.item {
                a.extra_songs = batch.into_iter().filter(|x| x.id != s.id).collect();
            }
        }
    }

    let is_song = shell.song_drag.is_song_active();
    let is_folder = shell.song_drag.is_folder_active();
    let outside = !is_folder && (ui.input.pointer_outside || ui.input.pointer.is_none());
    let outside_far = !is_folder
        && (ui.input.pointer.is_none()
            || ui.input.pointer.is_some_and(|(px, py)| px < -8.0 || py < -8.0 || px > width + 8.0 || py > height + 8.0));
    if crate::external_drag::NATIVE_EXTERNAL_DRAG && outside_far {
        if let Some(drag) = shell.song_drag.active.take() {
            ui.suppress_clicks();
            ui.set_song_drag_active(false);
            ui.set_playlist_drag_active(false);
            ui.set_folder_drag_active(false);
            if let Some(payload) = build_external_payload(&drag.item, &drag.extra_songs) {
                shell.request_external_drag(payload);
            }
            return;
        }
    }
    let ptr = ui.input.pointer;
    let resolved = if outside {
        Some(DropTarget::OutsideWindow)
    } else if is_song && shell.song_drag.queue_slot.is_some() {
        shell.song_drag.queue_slot.clone()
    } else if let Some((px, py)) = ptr {
        let active_item = shell.song_drag.active.as_ref().map(|a| &a.item);
        // prefer last registered (topmost) matching hit rect that is valid for this item kind
        shell.song_drag.frame_targets.iter().rev().find_map(|(tid, target)| {
            let allowed = active_item.is_some_and(|item| target_allowed(item, target));
            if !allowed {
                return None;
            }
            ui.rect(*tid).filter(|r| r.contains(px, py)).map(|_| target.clone())
        })
    } else {
        None
    };

    let mut do_open_library = false;
    let mut do_open_queue = false;
    let mut do_expand_folder: Option<String> = None;
    let mut copy_now: Option<String> = None;

    if let Some(a) = shell.song_drag.active.as_mut() {
        a.target = resolved.clone();
        if matches!(resolved, Some(DropTarget::OutsideWindow)) && !a.copied_outside {
            if let Some(payload) = build_external_payload(&a.item, &a.extra_songs) {
                a.copied_outside = true;
                copy_now = Some(payload.text);
            }
        }

        // dwell auto-navigation for Library, Queue, and collapsed sidebar folders
        let want_dwell = match &resolved {
            Some(DropTarget::RailNavLibrary)
                if matches!(a.item, DragItem::Song(_))
                    && (shell.tab != Tab::Library || shell.route.is_some() || shell.artist.is_some() || shell.settings_ui.open) =>
            {
                Some(DwellKind::Library)
            }
            Some(DropTarget::PillQueue) if matches!(a.item, DragItem::Song(_)) && shell.pane != Some(PaneTab::Queue) => {
                Some(DwellKind::Queue)
            }
            Some(DropTarget::FolderHeader { folder_id, collapsed: true, .. })
                if matches!(a.item, DragItem::Song(_) | DragItem::Playlist { reorderable: true, .. }) =>
            {
                Some(DwellKind::Folder(folder_id.clone()))
            }
            _ => None,
        };
        if want_dwell != a.dwell_kind {
            a.dwell_kind = want_dwell;
            a.dwell_since = time;
        }
        if let Some(kind) = a.dwell_kind.clone() {
            ui.keep_moving();
            let elapsed = time - a.dwell_since;
            match kind {
                DwellKind::Library if elapsed >= DWELL_LIBRARY_SECS => {
                    do_open_library = true;
                    a.dwell_kind = None;
                }
                DwellKind::Queue if elapsed >= DWELL_QUEUE_SECS => {
                    do_open_queue = true;
                    a.dwell_kind = None;
                }
                DwellKind::Folder(fid) if elapsed >= DWELL_FOLDER_SECS => {
                    do_expand_folder = Some(fid);
                    a.dwell_kind = None;
                }
                _ => {}
            }
        }
    }

    if let Some(link) = copy_now {
        let _ = crate::system::copy_text(link);
    }
    if do_open_library {
        shell.settings_ui.close(&shell.backend);
        shell.tab = Tab::Library;
        shell.close_route();
        shell.close_artist();
        shell.library.set_filter(crate::pages::library::FILTER_PLAYLISTS);
        shell.backend.library();
    }
    if do_open_queue {
        shell.pane = Some(PaneTab::Queue);
    }
    if let Some(fid) = do_expand_folder {
        shell.backend.playlist(PlaylistEdit::SetFolderCollapsed { id: fid, collapsed: false });
    }

    // finalize drop on mouse release or focus loss while dragging outside
    if !ui.input.down || ui.input.released || ui.input.focus_lost {
        ui.suppress_clicks();
        ui.set_song_drag_active(false);
        ui.set_playlist_drag_active(false);
        ui.set_folder_drag_active(false);
        if let Some(dropped) = shell.song_drag.active.take() {
            execute_drop(shell, dropped);
        }
        return;
    }

    draw_overlay(shell, ui, scene, text_system, width, height, time);
}

fn execute_drop(shell: &mut Shell, dropped: ActiveDrag) {
    let ActiveDrag { item, extra_songs, target, from_queue, copied_outside, .. } = dropped;
    let Some(target) = target else { return };
    if !target_allowed(&item, &target) {
        return;
    }
    match item {
        DragItem::Song(song) => {
            let mut songs = Vec::with_capacity(1 + extra_songs.len());
            let is_batch = !extra_songs.is_empty();
            songs.push(song.clone());
            songs.extend(extra_songs);
            let count = songs.len();
            match target {
                DropTarget::RailLiked | DropTarget::LibraryLiked { .. } => {
                    shell.backend.playlist(PlaylistEdit::AddAll {
                        songs,
                        playlist_id: LOCAL_LIKED_ID.to_string(),
                        name: "Liked songs".to_string(),
                    });
                    if is_batch {
                        shell.multi_select.clear();
                    }
                }
                DropTarget::RailPlaylist { playlist_id, name, .. }
                | DropTarget::LibraryPlaylist { playlist_id, name, .. } => {
                    shell.backend.playlist(PlaylistEdit::AddAll {
                        songs,
                        playlist_id,
                        name,
                    });
                    if is_batch {
                        shell.multi_select.clear();
                    }
                }
                DropTarget::RailNewPlaylist => {
                    playlist_form::open_new(shell, songs);
                    if is_batch {
                        shell.multi_select.clear();
                    }
                }
                DropTarget::PillQueue => {
                    if from_queue.is_none() {
                        for s in songs {
                            shell.add_to_queue(s);
                        }
                        shell.toast(if count == 1 {
                            "Added to the end of the queue.".into()
                        } else {
                            format!("Added {count} songs to the queue.")
                        });
                        if is_batch {
                            shell.multi_select.clear();
                        }
                    }
                }
                DropTarget::QueueSlot { insert_at, is_next, .. } => {
                    if let Some(from) = from_queue {
                        let to = if insert_at > from { insert_at.saturating_sub(1) } else { insert_at };
                        shell.move_in_queue(from, to);
                    } else {
                        for (offset, s) in songs.into_iter().enumerate() {
                            shell.insert_in_queue(insert_at + offset, s);
                        }
                        shell.toast(if count == 1 {
                            if is_next { "Added to play next." } else { "Added to queue." }.into()
                        } else {
                            format!("Added {count} songs to the queue.")
                        });
                        if is_batch {
                            shell.multi_select.clear();
                        }
                    }
                }
                DropTarget::OutsideWindow => {
                    if !copied_outside {
                        let text = if is_batch {
                            songs.iter().map(song_share_link).collect::<Vec<_>>().join("\n")
                        } else {
                            song_share_link(&song)
                        };
                        let _ = crate::system::copy_text(text);
                    }
                    if is_batch {
                        shell.multi_select.clear();
                        shell.toast("Song links copied — paste in any app.".into());
                    } else {
                        shell.toast("Song link copied — paste in any app.".into());
                    }
                }
                DropTarget::RailNavLibrary
                | DropTarget::ReorderPlaylist { .. }
                | DropTarget::FolderHeader { .. }
                | DropTarget::SidebarPlaylistSlot { .. }
                | DropTarget::GroupIntoNewFolder { .. }
                | DropTarget::ReorderFolder { .. } => {}
            }
        }
        DragItem::Playlist { id: playlist_id, name, .. } => match target {
            DropTarget::ReorderPlaylist { onto_id, .. } => {
                shell.backend.playlist(PlaylistEdit::MovePlaylist { playlist_id, onto: onto_id });
            }
            DropTarget::FolderHeader { folder_id, .. } => {
                shell.backend.playlist(PlaylistEdit::MovePlaylistToFolder {
                    playlist_id,
                    folder_id: Some(folder_id),
                    onto: None,
                    after: false,
                });
            }
            DropTarget::SidebarPlaylistSlot { onto_id, folder_id, after, .. } => {
                shell.backend.playlist(PlaylistEdit::MovePlaylistToFolder {
                    playlist_id,
                    folder_id,
                    onto: Some(onto_id),
                    after,
                });
            }
            DropTarget::GroupIntoNewFolder { with_id, .. } => {
                let folder_id = natki_core::library::new_playlist_id();
                let next_num = shell.library.snapshot().map(|s| s.playlist_folders.len() + 1).unwrap_or(1);
                let default_name = format!("Folder {next_num}");
                shell.backend.playlist(PlaylistEdit::GroupPlaylistsIntoFolder {
                    id: folder_id.clone(),
                    name: default_name.clone(),
                    first_id: with_id,
                    second_id: playlist_id,
                });
                if shell.sidebar_open {
                    shell.rail_folders.start_rename(folder_id, default_name);
                }
            }
            DropTarget::OutsideWindow => {
                if !copied_outside {
                    let _ = crate::system::copy_text(playlist_share_link(&playlist_id, &name));
                }
                shell.toast("Playlist link copied — paste in any app.".into());
            }
            _ => {}
        },
        DragItem::Folder { id: folder_id, .. } => {
            if let DropTarget::ReorderFolder { onto_folder_id, .. } = target {
                shell.backend.playlist(PlaylistEdit::MoveFolder {
                    folder_id,
                    onto: onto_folder_id,
                });
            }
        }
    }
}

fn status_badge_label(
    item: &DragItem,
    target: Option<&DropTarget>,
    lib_dwell: f32,
    q_dwell: f32,
    folder_dwell: f32,
) -> (Option<&'static str>, String, bool) {
    match target {
        Some(DropTarget::RailLiked | DropTarget::LibraryLiked { .. }) => {
            (Some("heartFilled"), crate::i18n::tr_str("Add to Liked songs").to_string(), true)
        }
        Some(DropTarget::RailPlaylist { name, .. } | DropTarget::LibraryPlaylist { name, .. }) => {
            let label = crate::i18n::tr(format!("Add to {name}").into()).into_owned();
            (Some("plus"), label, true)
        }
        Some(DropTarget::RailNewPlaylist) => {
            (Some("plus"), crate::i18n::tr_str("Create new playlist").to_string(), true)
        }
        Some(DropTarget::RailNavLibrary) if lib_dwell > 0.0 => {
            (Some("library"), crate::i18n::tr_str("Opening Library...").to_string(), true)
        }
        Some(DropTarget::PillQueue) => {
            let msg = if q_dwell > 0.02 { "Opening Queue..." } else { "Add to queue" };
            (Some("queue"), crate::i18n::tr_str(msg).to_string(), true)
        }
        Some(DropTarget::QueueSlot { is_next, .. }) => {
            let msg = if *is_next { "Play next" } else { "Insert in queue" };
            (Some("queue"), crate::i18n::tr_str(msg).to_string(), true)
        }
        Some(DropTarget::FolderHeader { name, .. }) => {
            if matches!(item, DragItem::Song(_)) || folder_dwell > 0.02 && matches!(item, DragItem::Song(_)) {
                (Some("folder"), crate::i18n::tr_str("Opening folder...").to_string(), true)
            } else {
                let label = crate::i18n::tr(format!("Move to {name}").into()).into_owned();
                (Some("folder"), label, true)
            }
        }
        Some(DropTarget::GroupIntoNewFolder { .. }) => {
            (Some("folder"), crate::i18n::tr_str("Group into folder").to_string(), true)
        }
        Some(DropTarget::ReorderPlaylist { .. })
        | Some(DropTarget::SidebarPlaylistSlot { .. })
        | Some(DropTarget::ReorderFolder { .. }) => {
            (Some("list"), crate::i18n::tr_str("Move here").to_string(), true)
        }
        Some(DropTarget::OutsideWindow) => {
            (Some("share"), crate::i18n::tr_str("Link copied · Paste in any app").to_string(), true)
        }
        _ => (None, String::new(), false),
    }
}

fn draw_overlay(
    shell: &mut Shell,
    ui: &mut Ui,
    scene: &mut Scene,
    text_system: &mut TextSystem,
    width: f32,
    height: f32,
    time: f32,
) {
    let Some(a) = shell.song_drag.active.as_ref() else { return };
    let item = a.item.clone();
    let target = a.target.clone();
    let outside = matches!(target, Some(DropTarget::OutsideWindow));
    let anchor = if outside { a.last_inside } else { a.pointer };
    let lib_dwell = shell.song_drag.library_dwell_progress(time);
    let q_dwell = shell.song_drag.queue_dwell_progress(time);
    let f_dwell = match &target {
        Some(DropTarget::FolderHeader { folder_id, .. }) => shell.song_drag.folder_dwell_progress(folder_id, time),
        _ => 0.0,
    };

    let (badge_icon, badge_text, has_target) = status_badge_label(&item, target.as_ref(), lib_dwell, q_dwell, f_dwell);
    let total_h = if has_target { CARD_H + 26.0 } else { CARD_H };
    let x = (anchor.0 + 14.0).clamp(10.0, (width - CARD_W - 10.0).max(10.0));
    let y = (anchor.1 - total_h * 0.45).clamp(10.0, (height - total_h - 10.0).max(10.0));

    let extra_count = a.extra_songs.len();
    let (title, subtitle, thumb_url, fallback_icon) = match &item {
        DragItem::Song(song) => {
            let sub = if extra_count > 0 {
                let more = crate::i18n::tr(format!("+{extra_count} more").into()).into_owned();
                format!("{} · {more}", song.artist_names())
            } else {
                song.artist_names()
            };
            (song.title.clone(), sub, song.thumbnail.as_str(), "music")
        }
        DragItem::Playlist { name, cover, .. } => (
            name.clone(),
            crate::i18n::tr_str("Playlist").to_string(),
            cover.as_deref().unwrap_or(""),
            "list",
        ),
        DragItem::Folder { name, count, .. } => {
            let sub_text = if *count == 1 {
                crate::i18n::tr_str("1 playlist").to_string()
            } else {
                crate::i18n::tr(format!("{count} playlists").into()).into_owned()
            };
            (name.clone(), sub_text, "", "folder")
        }
    };
    let art = (!thumb_url.is_empty())
        .then(|| shell.images.get(&shell.backend, thumb_url, 38.0, 38.0, scene.scale()))
        .flatten();
    let thumb = match art {
        Some(img) => image(img).size(38.0, 38.0).radius(8.0).no_shrink(),
        None => row()
            .size(38.0, 38.0)
            .radius(8.0)
            .center()
            .no_shrink()
            .bg(surface())
            .child(icon(fallback_icon, 15.0, text_secondary())),
    };

    let card = col()
        .w(CARD_W)
        .pad(8.0, 10.0, 8.0, 8.0)
        .gap(6.0)
        .radius(14.0)
        .bg(panel().lerp(surface_hover(), 0.42))
        .stroke(1.25, if has_target { accent().with_alpha(0.75) } else { border_glass() })
        .shadow(10.0, 26.0, Color::BLACK.with_alpha(0.45))
        .child(
            row()
                .w_full()
                .gap(10.0)
                .align_center()
                .child(thumb)
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(1.0)
                        .child(text_raw(title, bold(12.5, text_color()).lines(1)))
                        .child(text_raw(subtitle, font(11.0, text_secondary()).lines(1))),
                ),
        )
        .child_if(has_target, || {
            row()
                .w_full()
                .px(8.0)
                .py(4.0)
                .gap(6.0)
                .radius(8.0)
                .align_center()
                .bg(surface().lerp(accent(), 0.16))
                .stroke(0.75, border_subtle())
                .child_opt(badge_icon.map(|g| icon(g, 11.5, accent())))
                .child(text_raw(badge_text, bold(11.0, text_color()).lines(1)).grow(1.0).min_w(0.0))
        });

    ui.render(scene, text_system, card, Rect::new(x, y, CARD_W, total_h));
}

#[cfg(test)]
mod tests {
    use super::*;
    use natki_core::youtube::models::ArtistRef;

    #[test]
    fn share_link_formats_youtube_and_non_youtube_songs() {
        let mk = |source: Option<&str>| SongItem {
            id: "dQw4w9WgXcQ".into(),
            title: "Midnight".into(),
            artists: vec![ArtistRef { name: "M83".into(), id: None }],
            album: None,
            duration: Some(240),
            thumbnail: String::new(),
            explicit: false,
            music_video_type: None,
            source: source.map(str::to_string),
        };
        assert_eq!(song_share_link(&mk(None)), "https://music.youtube.com/watch?v=dQw4w9WgXcQ");
        assert_eq!(song_share_link(&mk(Some("local"))), "Midnight — M83");
        assert_eq!(song_share_link(&mk(Some("sub:srv1"))), "Midnight — M83");
    }

    #[test]
    fn dwell_progress_clamps_between_zero_and_one() {
        let mut sd = SongDrag::default();
        sd.handoff_from_reorder(
            SongItem {
                id: "s1".into(),
                title: "Song".into(),
                artists: Vec::new(),
                album: None,
                duration: None,
                thumbnail: String::new(),
                explicit: false,
                music_video_type: None,
                source: None,
            },
            (10.0, 10.0),
            0.0,
            None,
        );
        if let Some(a) = sd.active.as_mut() {
            a.dwell_kind = Some(DwellKind::Library);
            a.dwell_since = 1.0;
        }
        assert!((sd.library_dwell_progress(1.21) - 0.5).abs() < 0.01);
        assert_eq!(sd.library_dwell_progress(2.0), 1.0);
        assert_eq!(sd.queue_dwell_progress(1.5), 0.0);
        assert!(sd.is_song_active());
        assert!(!sd.is_playlist_active());
    }

    #[test]
    fn playlist_share_link_and_target_isolation() {
        assert_eq!(
            playlist_share_link("VLPLabc123", "Mix"),
            "https://music.youtube.com/playlist?list=PLabc123"
        );
        assert_eq!(
            playlist_share_link("OLAK5uy_xyz", "Album"),
            "https://music.youtube.com/playlist?list=OLAK5uy_xyz"
        );
        assert_eq!(playlist_share_link("local-uuid-1", "Late Night"), "Late Night");

        let pl = DragItem::Playlist {
            id: "p1".into(),
            name: "One".into(),
            cover: None,
            reorderable: true,
        };
        assert!(!target_allowed(&pl, &DropTarget::RailLiked));
        assert!(!target_allowed(&pl, &DropTarget::RailNewPlaylist));
        assert!(!target_allowed(&pl, &DropTarget::RailNavLibrary));
        assert!(!target_allowed(&pl, &DropTarget::PillQueue));
        assert!(!target_allowed(&pl, &DropTarget::QueueSlot { insert_at: 0, is_next: true }));
        assert!(!target_allowed(&pl, &DropTarget::RailPlaylist { playlist_id: "p2".into(), name: "Two".into(), tile_id: id("x") }));
        assert!(!target_allowed(&pl, &DropTarget::LibraryPlaylist { playlist_id: "p2".into(), name: "Two".into(), tile_id: id("x") }));
        assert!(!target_allowed(&pl, &DropTarget::ReorderPlaylist { onto_id: "p1".into(), tile_id: id("x") }));
        assert!(target_allowed(&pl, &DropTarget::ReorderPlaylist { onto_id: "p2".into(), tile_id: id("x") }));
        assert!(target_allowed(&pl, &DropTarget::FolderHeader { folder_id: "f1".into(), name: "Vibe".into(), tile_id: id("f"), collapsed: true }));
        assert!(target_allowed(&pl, &DropTarget::SidebarPlaylistSlot { onto_id: "p2".into(), folder_id: Some("f1".into()), after: false, tile_id: id("x") }));
        assert!(!target_allowed(&pl, &DropTarget::SidebarPlaylistSlot { onto_id: "p1".into(), folder_id: Some("f1".into()), after: true, tile_id: id("x") }));
        assert!(target_allowed(&pl, &DropTarget::GroupIntoNewFolder { with_id: "p2".into(), tile_id: id("x") }));
        assert!(!target_allowed(&pl, &DropTarget::GroupIntoNewFolder { with_id: "p1".into(), tile_id: id("x") }));
        assert!(!target_allowed(&pl, &DropTarget::ReorderFolder { onto_folder_id: "f1".into(), tile_id: id("f") }));
        assert!(target_allowed(&pl, &DropTarget::OutsideWindow));

        let folder = DragItem::Folder { id: "f1".into(), name: "Vibe".into(), count: 2 };
        assert!(!target_allowed(&folder, &DropTarget::OutsideWindow));
        assert!(!target_allowed(&folder, &DropTarget::FolderHeader { folder_id: "f2".into(), name: "Gym".into(), tile_id: id("f2"), collapsed: false }));
        assert!(!target_allowed(&folder, &DropTarget::GroupIntoNewFolder { with_id: "p2".into(), tile_id: id("x") }));
        assert!(!target_allowed(&folder, &DropTarget::ReorderFolder { onto_folder_id: "f1".into(), tile_id: id("f1") }));
        assert!(target_allowed(&folder, &DropTarget::ReorderFolder { onto_folder_id: "f2".into(), tile_id: id("f2") }));

        let song = DragItem::Song(SongItem {
            id: "s1".into(),
            title: "Song".into(),
            artists: Vec::new(),
            album: None,
            duration: None,
            thumbnail: String::new(),
            explicit: false,
            music_video_type: None,
            source: None,
        });
        assert!(target_allowed(&song, &DropTarget::FolderHeader { folder_id: "f1".into(), name: "Vibe".into(), tile_id: id("f1"), collapsed: true }));
        assert!(!target_allowed(&song, &DropTarget::FolderHeader { folder_id: "f1".into(), name: "Vibe".into(), tile_id: id("f1"), collapsed: false }));
        assert!(!target_allowed(&song, &DropTarget::SidebarPlaylistSlot { onto_id: "p1".into(), folder_id: None, after: false, tile_id: id("p1") }));
        assert!(!target_allowed(&song, &DropTarget::GroupIntoNewFolder { with_id: "p1".into(), tile_id: id("p1") }));
        assert!(!target_allowed(&song, &DropTarget::ReorderFolder { onto_folder_id: "f1".into(), tile_id: id("f1") }));

        let mut sd = SongDrag::default();
        sd.active = Some(ActiveDrag {
            item: pl.clone(),
            extra_songs: Vec::new(),
            pointer: (0.0, 0.0),
            last_inside: (0.0, 0.0),
            target: Some(DropTarget::GroupIntoNewFolder { with_id: "p2".into(), tile_id: id("t1") }),
            dwell_kind: None,
            dwell_since: 0.0,
            copied_outside: false,
            from_queue: None,
        });
        assert_eq!(sd.sidebar_drop_visual(id("t1")), SidebarDropVisual::GroupFolder);
        assert_eq!(sd.sidebar_drop_visual(id("t2")), SidebarDropVisual::None);
    }
}
