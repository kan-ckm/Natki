// the sheet every menu shares, the phone's song menu look (YouTubeSongMenu.kt), big cards up top and groups of rows under, rising from the button or pointer that opened it

use super::settings_prefs::{animated_covers_enabled, blur_enabled, canvas_high_quality, high_quality_stream, pref_bool, set_pref, yt_video_enabled};
use super::Shell;
use crate::backend::{CollectionId, PlaylistEdit, LOCAL_LIKED_ID};
use crate::gfx::{Color, Rect, Scene, TextSystem};
use crate::pages::Opened;
use crate::theme::{accent, accent_ink, bold, border_glass, font, glass_tint, mono, panel as theme_panel, panel_radius, surface, surface_hover, text_color, text_secondary, text_tertiary, DOCK_GLASS_BLUR, DOCK_GLASS_SATURATION};
use crate::ui::{col, div, icon, id, id_at, row, sub, text, El, Id, Ui};
use crate::widgets::{bounce, hover};
use natki_core::library::SavedCollectionKind;
use natki_core::youtube::models::{AlbumItem, PlaylistItem, SongItem, YTItem};
use serde_json::json;

const DANGER: Color = Color::hex(0xff8a80);

// fixed sizes, so the panel's height is known before it's laid out and it can sit right on its button
const WIDTH: f32 = 290.0;
const PAD: f32 = 10.0;
const GAP: f32 = 8.0;
const CARD_H: f32 = 74.0;
const ROW_H: f32 = 40.0;
const HEAD_H: f32 = 40.0;
const NOTE_H: f32 = 40.0;

// what a sheet is about
#[derive(Clone, Debug)]
pub(crate) enum Target {
    // a song, with the playlist of yours or the queue spot it was opened from so it can be taken out of there
    Song { song: SongItem, playlist: Option<String>, queued: Option<usize> },
    Album(AlbumItem),
    Playlist(PlaylistItem),
    // a playlist living here, editable when it was made on this computer rather than mirrored from a phone or the liked songs
    Own { id: String, name: String, editable: bool },
    Artist { id: String, name: String, thumbnail: Option<String> },
    // collapsible Zen Browser-style sidebar folder grouping playlists
    Folder { id: String, name: String },
    // multi-selected batch of songs opened directly to the playlist picker
    Batch(Vec<SongItem>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Download,
    KeepPermanently,
    PlayNext,
    AddToPlaylist,
    Share,
    ViewAlbum,
    ViewArtist,
    StartRadio,
    AddToQueue,
    Play,
    Shuffle,
    RemoveFromPlaylist,
    RemoveFromQueue,
    Edit,
    Pin,
    Delete,
    SongDetails,
    Tune,
    EditSong,
    ToggleAiArtist,
    ToggleYtVideo,
    ToggleHqCovers,
    DoubleSpeed,
    SleepTimer,
    Output,
    InMyPlaylists,
    ToggleSave,
    ToggleFollow,
    MoveToFolder,
    RemoveFromFolder,
    RenameFolder,
    UngroupFolder,
}

// one card or row, what it does, its icon and its words
#[derive(Clone, Copy)]
struct Item(Act, &'static str, &'static str);

// what the sheet shows, its actions or one of the sub views that open in the same panel
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Page {
    #[default]
    Actions,
    Playlists,
    Folders,
    Delete,
    SongDetails,
    AboutSong,
    AboutSource,
    StreamInfo,
    SongTuning,
    SongEdit,
    SleepTimer,
    Output,
}

// what to do with a list of songs once they're here
#[derive(Clone, Debug)]
enum Then {
    Play,
    Shuffle,
    PlayNext,
    AddToQueue,
    Radio,
    AddTo(String, String),
    NewPlaylist,
}

// whose songs a sheet is waiting on
#[derive(Clone, Debug, PartialEq, Eq)]
enum Waiting {
    Collection(CollectionId),
    Artist(String),
}

#[derive(Default)]
pub(crate) struct SheetState {
    open: bool,
    // kept after it closes, so the sheet fades out showing what it showed
    target: Option<Target>,
    page: Page,
    // true when a sub view was entered from the actions page so back returns there instead of closing
    return_to_actions: bool,
    anchor: Id,
    at: Option<(f32, f32)>,
    // a play, shuffle or add that's waiting for an album's, playlist's or artist's songs to arrive
    pending: Option<(Waiting, Then)>,
}

impl SheetState {
    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn is_song_tuning(&self) -> bool {
        self.open && self.page == Page::SongTuning
    }

    pub fn close(&mut self) {
        self.open = false;
    }

    pub(super) fn set_page(&mut self, page: Page) {
        self.page = page;
    }

    // steps back one nested page inside the same panel before closing the sheet
    pub fn step_back(&mut self) -> bool {
        if !self.open {
            return false;
        }
        match self.page {
            Page::AboutSource => self.page = Page::AboutSong,
            Page::AboutSong | Page::StreamInfo => self.page = Page::SongDetails,
            Page::SongDetails | Page::SongTuning | Page::SongEdit | Page::SleepTimer | Page::Output if self.return_to_actions => self.page = Page::Actions,
            Page::Delete if !self.return_to_actions => self.open = false,
            Page::Playlists | Page::Delete => self.page = Page::Actions,
            _ => self.open = false,
        }
        true
    }
}

// opens a sheet beside the button it came from, or at the pointer for a right click
pub(super) fn open(shell: &mut Shell, target: Target, anchor: Id, at: Option<(f32, f32)>) {
    let s = &mut shell.sheet;
    s.open = true;
    s.target = Some(target);
    s.page = Page::Actions;
    s.return_to_actions = true;
    s.anchor = anchor;
    s.at = at;
}

// asks where a playlist should go, straight from the library page
pub(super) fn open_delete(shell: &mut Shell, playlist_id: String, at: Option<(f32, f32)>) {
    let name = shell.library.snapshot().and_then(|s| s.playlists.iter().find(|p| p.id == playlist_id)).map(|p| p.name.clone()).unwrap_or_default();
    open(shell, Target::Own { id: playlist_id, name, editable: true }, id("pointer-menu"), at);
    shell.sheet.page = Page::Delete;
    shell.sheet.return_to_actions = false;
}

// opens song details right over the title and artist text in the same menu panel style
pub(super) fn open_song_details(shell: &mut Shell, song: SongItem, anchor: Id) {
    shell.lyrics_menu.button = None;
    shell.song_about.prepare(&song);
    shell.backend.song_about(song.clone());
    let s = &mut shell.sheet;
    s.open = true;
    s.target = Some(Target::Song { song, playlist: None, queued: None });
    s.page = Page::SongDetails;
    s.return_to_actions = false;
    s.anchor = anchor;
    s.at = None;
}

// opens the sleep timer right over its badge in the same menu panel style
pub(super) fn open_sleep_timer(shell: &mut Shell, anchor: Id) {
    let Some(song) = shell.current.clone() else { return };
    shell.lyrics_menu.button = None;
    let s = &mut shell.sheet;
    s.open = true;
    s.target = Some(Target::Song { song, playlist: None, queued: None });
    s.page = Page::SleepTimer;
    s.return_to_actions = false;
    s.anchor = anchor;
    s.at = None;
}

// a right click on a sidebar playlist folder header
pub(super) fn open_folder(shell: &mut Shell, folder_id: String, name: String, anchor: Id) {
    open(shell, Target::Folder { id: folder_id, name }, anchor, None);
}

// opens the playlist picker directly for a multi-selected batch of songs
pub(super) fn open_batch_playlists(shell: &mut Shell, songs: Vec<SongItem>, anchor: Id) {
    if songs.is_empty() {
        return;
    }
    shell.lyrics_menu.button = None;
    let s = &mut shell.sheet;
    s.open = true;
    s.target = Some(Target::Batch(songs));
    s.page = Page::Playlists;
    s.return_to_actions = false;
    s.anchor = anchor;
    s.at = None;
}

// a right click on any card or row, songs, albums, playlists and artists each get their own sheet
pub(super) fn open_item(shell: &mut Shell, item: YTItem, anchor: Id, at: Option<(f32, f32)>) {
    let target = match item {
        YTItem::Song(song) => Target::Song { song, playlist: None, queued: None },
        YTItem::Album(album) => Target::Album(album),
        YTItem::Artist(artist) => Target::Artist { id: artist.id, name: artist.title, thumbnail: artist.thumbnail },
        YTItem::Playlist(p) => match own_playlist(shell, &p.id) {
            Some(editable) => Target::Own { id: p.id, name: p.title, editable },
            None => Target::Playlist(p),
        },
    };
    open(shell, target, anchor, at);
}

// a song in an open album or playlist, and in one of yours it can be taken out from here
pub(super) fn open_listed(shell: &mut Shell, song: SongItem, list: &CollectionId, anchor: Id, at: Option<(f32, f32)>) {
    let playlist = match list {
        CollectionId::Playlist(pid) if own_playlist(shell, pid) == Some(true) => Some(pid.clone()),
        _ => None,
    };
    open(shell, Target::Song { song, playlist, queued: None }, anchor, at);
}

// a song in the queue, which can be taken out of it from here
pub(super) fn open_queued(shell: &mut Shell, song: SongItem, spot: usize, anchor: Id, at: Option<(f32, f32)>) {
    open(shell, Target::Song { song, playlist: None, queued: Some(spot) }, anchor, at);
}

// one of the playlists made on this computer, the ones you can change
pub(super) fn is_yours(shell: &Shell, playlist_id: &str) -> bool {
    own_playlist(shell, playlist_id) == Some(true)
}

// whether a playlist lives here, and if so whether it can be changed
fn own_playlist(shell: &Shell, playlist_id: &str) -> Option<bool> {
    if playlist_id == LOCAL_LIKED_ID {
        return Some(false);
    }
    let snap = shell.library.snapshot()?;
    let found = snap.playlists.iter().chain(&snap.device_playlists).find(|p| p.id == playlist_id)?;
    Some(found.device_id.is_none())
}

pub(super) fn is_local_or_device(shell: &Shell, playlist_id: &str) -> bool {
    own_playlist(shell, playlist_id).is_some()
}

fn is_saved_collection(shell: &Shell, kind: SavedCollectionKind, id: &str) -> bool {
    shell.library.snapshot().is_some_and(|s| s.is_collection_saved(kind, id))
}

// the cards and groups of rows each kind of sheet shows, in the phone's order
fn layout(shell: &Shell, target: &Target) -> ([Item; 2], Vec<Vec<Item>>) {
    let play = [Item(Act::Play, "play", "Play"), Item(Act::Shuffle, "shuffle", "Shuffle")];
    let lists = [Item(Act::PlayNext, "playlistPlay", "Play next"), Item(Act::AddToQueue, "queueMusic", "Add to queue"), Item(Act::AddToPlaylist, "playlistAdd", "Add to a playlist")];
    match target {
        Target::Song { song, playlist, queued } => {
            let from_player = shell.sheet.anchor == id("fp-more");
            let mut groups = vec![
                vec![Item(Act::AddToPlaylist, "playlistAdd", "Add to a playlist"), Item(Act::Share, "share", "Share"), Item(Act::ViewAlbum, "album", "View album"), Item(Act::ViewArtist, "artist", "View artist")],
                vec![Item(Act::StartRadio, "radio", "Start radio"), Item(Act::AddToQueue, "queueMusic", "Add to queue")],
            ];
            let ai_marked = song
                .artists
                .iter()
                .any(|a| natki_core::ai_filter::is_artist_marked(a.id.as_deref(), &a.name, &shell.notes.ai_artists));
            let ai_label = if ai_marked { "Unmark AI artist" } else { "Mark artist as AI" };
            if from_player {
                let mut tools = vec![
                    Item(Act::SongDetails, "info", "Song details"),
                    Item(Act::Tune, "volume", "Tune song"),
                    Item(Act::EditSong, "edit", "Edit song"),
                    Item(Act::ToggleAiArtist, "close", ai_label),
                    Item(Act::ToggleYtVideo, "play", "YouTube video"),
                    Item(Act::ToggleHqCovers, "album", "High quality covers"),
                    Item(Act::SleepTimer, "clock", "Sleep timer"),
                    Item(Act::Output, "volume", "Device output"),
                ];
                // another device has no such speed to ask for
                if shell.steered().is_none() {
                    tools.insert(1, Item(Act::DoubleSpeed, "speed", "Double speed"));
                }
                groups.push(tools);
            } else {
                groups.push(vec![
                    Item(Act::Tune, "volume", "Tune song"),
                    Item(Act::EditSong, "edit", "Edit song"),
                    Item(Act::ToggleAiArtist, "close", ai_label),
                ]);
            }
            let mut take_out = Vec::new();
            if playlist.is_some() {
                take_out.push(Item(Act::RemoveFromPlaylist, "trash", "Remove from this playlist"));
            }
            // the playing song can't leave the queue from under itself
            if queued.is_some_and(|i| i != shell.index) {
                take_out.push(Item(Act::RemoveFromQueue, "minusCircle", "Remove from queue"));
            }
            if !take_out.is_empty() {
                groups.push(take_out);
            }
            if shell.downloads.smart_ids.contains(&song.id) && !shell.downloads.broken.contains(&song.id) {
                groups.push(vec![Item(Act::KeepPermanently, "pin", "Keep permanently")]);
            }
            let (dl_icon, download) = match song.source.as_deref() {
                Some(s) if s.starts_with("link:") => ("download", "Copy to this computer"),
                Some("local") => ("check", "Already on computer"),
                _ if natki_core::sources::is_live_remote_song(song) => ("radio", "Live stream"),
                _ if shell.downloads.is_active(&song.id) => ("close", "Cancel download"),
                _ if shell.downloads.broken.contains(&song.id) => ("download", "Re-download"),
                _ if shell.downloads.ids.contains(&song.id) => ("trash", "Remove download"),
                _ => ("download", "Download"),
            };
            ([Item(Act::Download, dl_icon, download), Item(Act::PlayNext, "playlistPlay", "Play next")], groups)
        }
        Target::Album(album) => {
            let saved = is_saved_collection(shell, SavedCollectionKind::Album, &album.browse_id);
            let mut more = vec![
                Item(Act::ToggleSave, if saved { "heartFilled" } else { "heart" }, if saved { "Remove from library" } else { "Save to library" }),
                Item(Act::Share, "share", "Share"),
            ];
            if album.artists.iter().any(|a| a.id.is_some()) {
                more.push(Item(Act::ViewArtist, "artist", "View artist"));
            }
            (play, vec![lists.to_vec(), more])
        }
        Target::Playlist(p) => {
            let saved = is_saved_collection(shell, SavedCollectionKind::Playlist, &p.id);
            let mut rows = vec![
                Item(Act::ToggleSave, if saved { "heartFilled" } else { "heart" }, if saved { "Remove from library" } else { "Save to library" }),
                Item(Act::StartRadio, "radio", "Start radio"),
                Item(Act::Share, "share", "Share"),
            ];
            if saved {
                rows.push(Item(Act::MoveToFolder, "folder", "Move to folder"));
                if folder_containing(shell, &p.id).is_some() {
                    rows.push(Item(Act::RemoveFromFolder, "minusCircle", "Remove from folder"));
                }
            }
            (play, vec![lists.to_vec(), rows])
        }
        Target::Own { id, editable, .. } => {
            let mut groups = vec![lists.to_vec()];
            if *editable {
                let pinned = shell.library.snapshot().is_some_and(|s| s.playlists.iter().any(|p| p.id == *id && p.is_pinned));
                let mut rows = vec![
                    Item(Act::Edit, "list", "Edit"),
                    Item(Act::Pin, "pin", if pinned { "Unpin" } else { "Pin" }),
                    Item(Act::MoveToFolder, "folder", "Move to folder"),
                ];
                if folder_containing(shell, id).is_some() {
                    rows.push(Item(Act::RemoveFromFolder, "minusCircle", "Remove from folder"));
                }
                rows.push(Item(Act::Delete, "trash", "Delete"));
                groups.push(rows);
            } else if let Some(shown) = shell.library.snapshot().and_then(|s| s.device_playlists.iter().find(|p| p.id == *id).map(|p| p.in_my_playlists)) {
                // a device's playlist can't be changed here, but it can sit among your own
                groups.push(vec![if shown {
                    Item(Act::InMyPlaylists, "close", "Hide from my playlists")
                } else {
                    Item(Act::InMyPlaylists, "playlistAdd", "Show in my playlists")
                }]);
            }
            (play, groups)
        }
        Target::Folder { .. } | Target::Batch(_) => (
            [Item(Act::RenameFolder, "edit", "Rename folder"), Item(Act::UngroupFolder, "minusCircle", "Ungroup folder")],
            Vec::new(),
        ),
        Target::Artist { id, .. } => {
            let snap = shell.library.snapshot();
            let followed = snap.is_some_and(|s| s.is_artist_followed(id));
            let pinned = snap.is_some_and(|s| s.followed_artists.iter().any(|a| a.id == *id && a.is_pinned));
            let mut rows = vec![Item(Act::ToggleFollow, if followed { "check" } else { "plus" }, if followed { "Unfollow" } else { "Follow" })];
            if followed {
                rows.push(Item(Act::Pin, "pin", if pinned { "Unpin" } else { "Pin" }));
            }
            rows.push(Item(Act::Share, "share", "Share"));
            ([Item(Act::Shuffle, "shuffle", "Shuffle"), Item(Act::StartRadio, "radio", "Start radio")], vec![rows])
        }
    }
}

fn act_id(act: Act) -> Id {
    id_at("sheet-act", act as usize)
}

// what the sheet's clicks do, most put it away
pub(super) fn clicks(shell: &mut Shell, ui: &Ui) {
    if ui.clicked(id("fp-more")) {
        match shell.current.clone().filter(|_| !(shell.sheet.open && shell.sheet.anchor == id("fp-more"))) {
            Some(song) => open(shell, Target::Song { song, playlist: None, queued: None }, id("fp-more"), None),
            None => shell.sheet.open = false,
        }
        return;
    }
    if ui.clicked(id("fp-song-info")) {
        match shell.current.clone().filter(|_| !(shell.sheet.open && shell.sheet.anchor == id("fp-song-info"))) {
            Some(song) => open_song_details(shell, song, id("fp-song-info")),
            None => shell.sheet.open = false,
        }
        return;
    }
    if ui.clicked(id("fp-sleep-badge")) {
        if shell.sheet.open && shell.sheet.anchor == id("fp-sleep-badge") {
            shell.sheet.open = false;
        } else {
            open_sleep_timer(shell, id("fp-sleep-badge"));
        }
        return;
    }
    if !shell.sheet.open {
        return;
    }
    if ui.clicked(id("sheet-scrim")) {
        shell.sheet.open = false;
        return;
    }
    let Some(target) = shell.sheet.target.clone() else { return };
    match shell.sheet.page {
        Page::Actions => action_clicks(shell, ui, target),
        Page::Playlists => playlist_clicks(shell, ui, target),
        Page::Folders => folder_clicks(shell, ui, target),
        Page::Delete => delete_clicks(shell, ui, target),
        page @ (Page::SongDetails | Page::AboutSong | Page::AboutSource | Page::StreamInfo) => {
            if let Target::Song { song, .. } = target {
                super::song_details::clicks(shell, ui, page, &song);
            }
        }
        Page::SongTuning => {
            if let Target::Song { song, .. } = target {
                super::song_tuning::clicks(shell, ui, &song);
            }
        }
        Page::SongEdit => {
            if let Target::Song { song, .. } = target {
                super::song_edit::clicks(shell, ui, &song);
            }
        }
        Page::SleepTimer => super::sleep_timer::clicks(shell, ui),
        Page::Output => super::play_on::clicks(shell, ui),
    }
}

fn action_clicks(shell: &mut Shell, ui: &Ui, target: Target) {
    let (cards, groups) = layout(shell, &target);
    let Some(act) = cards.iter().chain(groups.iter().flatten()).map(|i| i.0).find(|a| ui.clicked(act_id(*a))) else { return };
    // these open a sub view in the same anchored panel instead of creating a new sheet
    let next_page = match act {
        Act::AddToPlaylist => Some(Page::Playlists),
        Act::MoveToFolder => Some(Page::Folders),
        Act::Delete => Some(Page::Delete),
        Act::SongDetails => Some(Page::SongDetails),
        Act::Tune => Some(Page::SongTuning),
        Act::EditSong => Some(Page::SongEdit),
        Act::SleepTimer => Some(Page::SleepTimer),
        Act::Output => Some(Page::Output),
        _ => None,
    };
    if let Some(page) = next_page {
        if page == Page::SongDetails {
            if let Target::Song { song, .. } = &target {
                shell.song_about.prepare(song);
                shell.backend.song_about(song.clone());
            }
        }
        shell.sheet.return_to_actions = true;
        shell.sheet.page = page;
        return;
    }
    // these keep the sheet open while flipping a player toggle in place
    if matches!(act, Act::DoubleSpeed | Act::ToggleYtVideo | Act::ToggleHqCovers) {
        match act {
            Act::DoubleSpeed => shell.toggle_double_speed(),
            Act::ToggleYtVideo => {
                let was = pref_bool(&shell.settings, &["nowPlaying", "ytVideoBackground"], false);
                set_pref(&mut shell.settings, &["nowPlaying", "ytVideoBackground"], json!(!was));
                shell.backend.update_settings(shell.settings.clone());
                if yt_video_enabled(&shell.settings) {
                    shell.maybe_request_yt_video(true);
                    shell.toast("YouTube video enabled.".into());
                } else {
                    shell.toast("YouTube video turned off.".into());
                }
            }
            Act::ToggleHqCovers => {
                let was = pref_bool(&shell.settings, &["nowPlaying", "canvasBestQuality"], true);
                set_pref(&mut shell.settings, &["nowPlaying", "canvasBestQuality"], json!(!was));
                shell.backend.update_settings(shell.settings.clone());
                let hq = canvas_high_quality(&shell.settings);
                if let Some(song) = shell.current.clone() {
                    if animated_covers_enabled(&shell.settings) {
                        shell.backend.canvas(song.clone(), hq);
                    }
                    if yt_video_enabled(&shell.settings) {
                        shell.maybe_request_yt_video(true);
                    }
                }
            }
            _ => {}
        }
        return;
    }
    shell.sheet.open = false;
    match (act, &target) {
        (Act::Download, Target::Song { song, .. }) => match song.source.as_deref() {
            Some(s) if s.starts_with("link:") => {
                shell.backend.save_from_device(song.clone());
                shell.toast("Copying from the phone...".into());
            }
            Some("local") => shell.toast("Already stored on this computer.".into()),
            _ if natki_core::sources::is_live_remote_song(song) => {
                shell.toast("Live radio streams can't be downloaded.".into());
            }
            _ if shell.downloads.is_active(&song.id) => {
                shell.backend.cancel_download(song.id.clone());
            }
            _ if shell.downloads.has(&song.id) => {
                shell.backend.remove_offline(song.id.clone(), true);
            }
            _ => {
                let hq = high_quality_stream(&shell.settings);
                shell.backend.download_song(song.clone(), hq);
            }
        },
        (Act::KeepPermanently, Target::Song { song, .. }) => {
            shell.backend.promote_offline(song.id.clone());
        }
        (Act::PlayNext, Target::Song { song, .. }) => {
            let again = shell.current.as_ref().is_some_and(|c| c.id == song.id);
            shell.play_next(song.clone());
            shell.toast(if again { "Queued to replay next." } else { "Added to play next." }.into());
        }
        (Act::AddToQueue, Target::Song { song, .. }) => {
            shell.add_to_queue(song.clone());
            shell.toast("Added to the end of the queue.".into());
        }
        (Act::StartRadio, Target::Song { song, .. }) => {
            // the playing song keeps going with its radio behind it, and any other song starts its own
            if shell.current.as_ref().is_some_and(|c| c.id == song.id) {
                shell.start_radio();
            } else {
                shell.pick(song.clone());
            }
            shell.toast("Starting radio from this song.".into());
        }
        (Act::Share, _) => share(shell, &target),
        (Act::ViewAlbum, Target::Song { song, .. }) => match song.album.clone() {
            Some(album) => {
                shell.full_open = false;
                shell.open(Opened { id: CollectionId::Album(album.id), title: album.name, cover: Some(song.thumbnail.clone()) }, ui.clicked_rect());
            }
            None => shell.toast("This song isn't part of an album.".into()),
        },
        (Act::ViewArtist, _) => {
            let artists = match &target {
                Target::Song { song, .. } => song.artists.clone(),
                Target::Album(album) => album.artists.clone(),
                _ => Vec::new(),
            };
            match artists.into_iter().find(|a| a.id.is_some()) {
                Some(a) => {
                    shell.full_open = false;
                    shell.open_artist(a.id.unwrap_or_default(), a.name, ui.clicked_rect());
                }
                None => shell.toast("This artist doesn't have a page on YouTube Music.".into()),
            }
        }
        (Act::RemoveFromPlaylist, Target::Song { song, playlist: Some(playlist_id), .. }) => {
            shell.backend.playlist(PlaylistEdit::Remove { song_id: song.id.clone(), playlist_id: playlist_id.clone() });
        }
        (Act::RemoveFromQueue, Target::Song { song, queued: Some(at), .. }) => {
            // the queue may have moved on since the sheet opened, so the song is found again by id
            let still_there = shell.queue.get(*at).is_some_and(|s| s.id == song.id);
            let spot = if still_there { Some(*at) } else { shell.queue.iter().enumerate().skip(shell.index + 1).find(|(_, s)| s.id == song.id).map(|(i, _)| i) };
            if let Some(spot) = spot {
                shell.remove_from_queue(spot);
                shell.toast("Taken out of the queue.".into());
            }
        }
        (Act::Pin, Target::Own { id, .. }) => shell.backend.playlist(PlaylistEdit::TogglePin(id.clone())),
        (Act::Pin, Target::Artist { id, .. }) => shell.backend.playlist(PlaylistEdit::TogglePinArtist(id.clone())),
        (Act::ToggleFollow, Target::Artist { id, name, thumbnail }) => shell.backend.playlist(PlaylistEdit::ToggleFollowArtist {
            id: id.clone(),
            name: name.clone(),
            thumbnail: thumbnail.clone(),
            subscribers: None,
        }),
        (Act::InMyPlaylists, Target::Own { id, .. }) => shell.backend.playlist(PlaylistEdit::ToggleInMine(id.clone())),
        (Act::ToggleSave, Target::Playlist(p)) => shell.backend.playlist(PlaylistEdit::ToggleSavedCollection {
            id: p.id.clone(),
            kind: SavedCollectionKind::Playlist,
            title: p.title.clone(),
            subtitle: p.author.clone().or_else(|| p.song_count_text.clone()),
            cover: p.thumbnail.clone(),
        }),
        (Act::ToggleSave, Target::Album(album)) => {
            let artists = album.artists.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", ");
            let subtitle = match (artists.is_empty(), album.year) {
                (false, Some(y)) => Some(format!("{artists} · {y}")),
                (false, None) => Some(artists),
                (true, Some(y)) => Some(y.to_string()),
                (true, None) => None,
            };
            shell.backend.playlist(PlaylistEdit::ToggleSavedCollection {
                id: album.browse_id.clone(),
                kind: SavedCollectionKind::Album,
                title: album.title.clone(),
                subtitle,
                cover: (!album.thumbnail.is_empty()).then(|| album.thumbnail.clone()),
            });
        }
        (Act::Edit, Target::Own { id, .. }) => super::playlist_form::open_edit(shell, id),
        (Act::RemoveFromFolder, Target::Own { id, .. }) => {
            shell.backend.playlist(PlaylistEdit::MovePlaylistToFolder {
                playlist_id: id.clone(),
                folder_id: None,
                onto: None,
                after: false,
            });
        }
        (Act::RemoveFromFolder, Target::Playlist(p)) => {
            shell.backend.playlist(PlaylistEdit::MovePlaylistToFolder {
                playlist_id: p.id.clone(),
                folder_id: None,
                onto: None,
                after: false,
            });
        }
        (Act::RenameFolder, Target::Folder { id, name }) => {
            shell.sidebar_open = true;
            shell.rail_folders.start_rename(id.clone(), name.clone());
        }
        (Act::UngroupFolder, Target::Folder { id, .. }) => {
            shell.backend.playlist(PlaylistEdit::DeleteFolder(id.clone()));
        }
        (Act::Play, _) => with_songs(shell, &target, Then::Play),
        (Act::Shuffle, _) => with_songs(shell, &target, Then::Shuffle),
        (Act::PlayNext, _) => with_songs(shell, &target, Then::PlayNext),
        (Act::AddToQueue, _) => with_songs(shell, &target, Then::AddToQueue),
        (Act::StartRadio, _) => with_songs(shell, &target, Then::Radio),
        (Act::ToggleAiArtist, Target::Song { song, .. }) => {
            let entries: Vec<(String, String)> = song
                .artists
                .iter()
                .map(|a| (natki_core::ai_filter::artist_mark_key(a.id.as_deref(), &a.name), a.name.clone()))
                .collect();
            let already = song
                .artists
                .iter()
                .any(|a| natki_core::ai_filter::is_artist_marked(a.id.as_deref(), &a.name, &shell.notes.ai_artists));
            if already {
                for (key, _) in entries {
                    shell.backend.unmark_ai_artist(key);
                }
                shell.toast("Removed artist from AI filter.".into());
            } else if !entries.is_empty() {
                shell.backend.mark_ai_artists(entries);
            }
        }
        _ => {}
    }
}

// the picker's clicks, back, a new playlist made with these songs, or one of yours
fn playlist_clicks(shell: &mut Shell, ui: &Ui, target: Target) {
    if ui.clicked(id("sheet-back")) {
        if matches!(target, Target::Batch(_)) {
            shell.sheet.open = false;
        } else {
            shell.sheet.page = Page::Actions;
        }
        return;
    }
    if ui.clicked(id("sheet-create")) {
        shell.sheet.open = false;
        with_songs(shell, &target, Then::NewPlaylist);
        return;
    }
    let lists = writable_playlists(shell, &target);
    if let Some((pid, pname)) = lists.into_iter().enumerate().find(|(i, _)| ui.clicked(id_at("sheet-list", *i))).map(|(_, l)| l) {
        shell.sheet.open = false;
        with_songs(shell, &target, Then::AddTo(pid, pname));
    }
}

fn target_playlist_id(target: &Target) -> Option<String> {
    match target {
        Target::Own { id, .. } => Some(id.clone()),
        Target::Playlist(p) => Some(p.id.clone()),
        _ => None,
    }
}

fn folder_containing(shell: &Shell, playlist_id: &str) -> Option<String> {
    shell
        .library
        .snapshot()?
        .playlist_folders
        .iter()
        .find(|f| f.playlist_ids.iter().any(|id| id == playlist_id))
        .map(|f| f.id.clone())
}

fn folder_clicks(shell: &mut Shell, ui: &Ui, target: Target) {
    if ui.clicked(id("sheet-back")) {
        if matches!(target, Target::Batch(_)) {
            shell.sheet.open = false;
        } else {
            shell.sheet.page = Page::Actions;
        }
        return;
    }
    let Some(pid) = target_playlist_id(&target) else { return };
    if ui.clicked(id("sheet-folder-new")) {
        shell.sheet.open = false;
        shell.sidebar_open = true;
        shell.rail_folders.start_create(Some(pid));
        return;
    }
    let folders: Vec<String> = shell
        .library
        .snapshot()
        .map(|s| s.playlist_folders.iter().map(|f| f.id.clone()).collect())
        .unwrap_or_default();
    if let Some(fid) = folders.into_iter().enumerate().find(|(i, _)| ui.clicked(id_at("sheet-folder", *i))).map(|(_, f)| f) {
        shell.sheet.open = false;
        shell.backend.playlist(PlaylistEdit::MovePlaylistToFolder {
            playlist_id: pid,
            folder_id: Some(fid),
            onto: None,
            after: false,
        });
    }
}

fn delete_clicks(shell: &mut Shell, ui: &Ui, target: Target) {
    if ui.clicked(id("sheet-back")) || ui.clicked(id("sheet-cancel")) {
        shell.sheet.open = shell.sheet.return_to_actions;
        shell.sheet.page = Page::Actions;
        return;
    }
    let everywhere = ui.clicked(id("sheet-everywhere"));
    if let (true, Target::Own { id: playlist_id, .. }) = (everywhere || ui.clicked(id("sheet-confirm")), &target) {
        shell.sheet.open = false;
        shell.backend.playlist(PlaylistEdit::Delete { id: playlist_id.clone(), everywhere });
    }
}

// the playlists made on this computer, leaving out the one the sheet is about (the ones mirrored from a phone can't take new songs here)
fn writable_playlists(shell: &Shell, target: &Target) -> Vec<(String, String)> {
    let skip = match target {
        Target::Own { id, .. } => Some(id.as_str()),
        _ => None,
    };
    let Some(snap) = shell.library.snapshot() else { return Vec::new() };
    snap.playlists.iter().filter(|p| p.device_id.is_none() && Some(p.id.as_str()) != skip).map(|p| (p.id.clone(), p.name.clone())).collect()
}

fn share(shell: &mut Shell, target: &Target) {
    let link = match target {
        Target::Song { song, .. } => format!("https://music.youtube.com/watch?v={}", song.id),
        Target::Album(album) => match &album.playlist_id {
            Some(list) => format!("https://music.youtube.com/playlist?list={list}"),
            None => format!("https://music.youtube.com/browse/{}", album.browse_id),
        },
        Target::Playlist(p) => format!("https://music.youtube.com/playlist?list={}", p.id.strip_prefix("VL").unwrap_or(&p.id)),
        Target::Artist { id, .. } => format!("https://music.youtube.com/channel/{id}"),
        Target::Own { .. } | Target::Folder { .. } | Target::Batch(_) => return shell.toast("Playlists on this computer don't have a link to share yet.".into()),
    };
    let copied = crate::system::copy_text(link);
    shell.toast(if copied { "Link copied." } else { "Couldn't copy link. Try again." }.into());
}

// does then with the target's songs, straight away for a song or a collection that's already open, otherwise once they've loaded
fn with_songs(shell: &mut Shell, target: &Target, then: Then) {
    let waiting = match target {
        Target::Song { song, .. } => return finish(shell, vec![song.clone()], then),
        Target::Album(album) => Waiting::Collection(CollectionId::Album(album.browse_id.clone())),
        Target::Playlist(p) => Waiting::Collection(CollectionId::Playlist(p.id.clone())),
        Target::Own { id, .. } => Waiting::Collection(CollectionId::Playlist(id.clone())),
        Target::Artist { id, .. } => Waiting::Artist(id.clone()),
        Target::Folder { .. } => return,
        Target::Batch(songs) => return finish(shell, songs.clone(), then),
    };
    if let Waiting::Collection(cid) = &waiting {
        let open = shell.pages.collection.get().filter(|r| r.opened.id == *cid).and_then(|r| r.loaded.as_ref()).and_then(|l| l.as_ref().ok());
        if let Some(songs) = open.map(|c| c.songs.clone()) {
            return finish(shell, songs, then);
        }
    }
    match &waiting {
        Waiting::Collection(cid) => shell.backend.collection(cid.clone()),
        Waiting::Artist(artist_id) => shell.backend.artist(artist_id),
    }
    shell.sheet.pending = Some((waiting, then));
}

// an album's or playlist's songs came in, and a sheet may be waiting on them
pub(super) fn collection_arrived(shell: &mut Shell, cid: &CollectionId, songs: Option<Vec<SongItem>>) {
    arrived(shell, &Waiting::Collection(cid.clone()), songs);
}

pub(super) fn artist_arrived(shell: &mut Shell, artist_id: &str, songs: Option<Vec<SongItem>>) {
    arrived(shell, &Waiting::Artist(artist_id.to_string()), songs);
}

fn arrived(shell: &mut Shell, what: &Waiting, songs: Option<Vec<SongItem>>) {
    if shell.sheet.pending.as_ref().is_none_or(|(w, _)| w != what) {
        return;
    }
    let Some((_, then)) = shell.sheet.pending.take() else { return };
    match songs {
        Some(songs) => finish(shell, songs, then),
        None => shell.toast("Couldn't load the songs. Check your connection and try again.".into()),
    }
}

fn finish(shell: &mut Shell, songs: Vec<SongItem>, then: Then) {
    let Some(first) = songs.first().cloned() else {
        return shell.toast("Nothing here to play yet.".into());
    };
    let count = songs.len();
    match then {
        Then::Play => shell.play_list(songs, 0),
        Then::Shuffle => shell.play_list_shuffled(songs),
        Then::PlayNext => {
            // each one goes straight after the playing song, so going backwards keeps them in order
            for song in songs.into_iter().rev() {
                shell.play_next(song);
            }
            shell.toast(if count == 1 { "Added to play next.".into() } else { format!("{count} songs will play next.") });
        }
        Then::AddToQueue => {
            for song in songs {
                shell.add_to_queue(song);
            }
            shell.toast(if count == 1 { "Added to the end of the queue.".into() } else { format!("Added {count} songs to the queue.") });
        }
        Then::Radio => {
            shell.pick(first);
            shell.toast("Starting radio.".into());
        }
        Then::AddTo(playlist_id, name) => shell.backend.playlist(PlaylistEdit::AddAll { songs, playlist_id, name }),
        Then::NewPlaylist => super::playlist_form::open_new(shell, songs),
    }
}

// under its button (or the pointer) when there's room, above it otherwise, left aligned for left side anchors and right aligned for right side anchors
pub(super) fn place(ui: &Ui, anchor: Id, at: Option<(f32, f32)>, w: f32, h: f32, width: f32, ph: f32) -> (Rect, f32) {
    let anchor = match at {
        Some((x, y)) => Rect::new(x + width, y, 0.0, 0.0),
        None => ui.rect(anchor).unwrap_or(Rect::new(w - 64.0, h - 128.0, 36.0, 36.0)),
    };
    let below = anchor.bottom() + 8.0 + ph <= h - 16.0;
    let y = if below { anchor.bottom() + 8.0 } else { (anchor.y - 10.0 - ph).max(16.0) };
    let x = if at.is_none() && anchor.x + anchor.w * 0.5 < w * 0.5 { anchor.x } else { anchor.right() - width };
    let rect = Rect::new(x.clamp(16.0, (w - width - 16.0).max(16.0)), y, width, ph);
    (rect, if below { -1.0 } else { 1.0 })
}

// the sheet's own card, frosted glassmorphism on floating overlay sheets
pub(super) fn panel<'a>(me: Id, open: f32, rise: f32, width: f32, ph: f32, pad: f32, glass: bool) -> El<'a> {
    let mut el = col()
        .id(me)
        .w_full()
        .h_full()
        .p(pad)
        .gap(GAP)
        .radius((panel_radius() + 4.0).clamp(6.0, 24.0))
        .bg(if glass { glass_tint() } else { theme_panel() })
        .stroke(1.0, border_glass())
        .shadow(16.0, 40.0, Color::BLACK.with_alpha(0.45 * open * open))
        .opacity(open)
        .scale(0.94 + 0.06 * open)
        .offset(width * 0.03 * (1.0 - open), rise * ph * 0.04 * (1.0 - open));
    if glass {
        el = el.refractive_glass(DOCK_GLASS_BLUR, DOCK_GLASS_SATURATION, 0.85);
    }
    el
}

// a light dim, and a click anywhere outside puts the sheet away
pub(super) fn scrim(ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, me: Id, open: f32, w: f32, h: f32) {
    let full = Rect::new(0.0, 0.0, w, h);
    scene.fill(full, 0.0, Color::BLACK.with_alpha(0.3 * open));
    ui.render(scene, text_system, div().id(me).w_full().h_full(), full);
}

pub(super) fn draw(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, w: f32, h: f32, scale: f32) {
    let showing = shell.sheet.open;
    let open = ui.flag(id("sheet"), showing, if showing { 0.32 } else { 0.22 });
    if open < 0.001 {
        return;
    }
    let Some(target) = shell.sheet.target.clone() else { return };
    let page = shell.sheet.page;
    let show_back = shell.sheet.return_to_actions;
    let anchor = shell.sheet.anchor;
    let at = shell.sheet.at;
    scrim(ui, scene, text_system, id("sheet-scrim"), open, w, h);
    let width = match page {
        Page::Actions | Page::Playlists | Page::Folders | Page::Delete => WIDTH,
        Page::SongDetails | Page::AboutSource | Page::SongTuning | Page::SongEdit | Page::SleepTimer | Page::Output => 320.0,
        Page::AboutSong | Page::StreamInfo => 360.0,
    }
    .min((w - 32.0).max(260.0));
    let (body, ph) = match page {
        Page::Actions => actions(shell, ui, &target),
        Page::Playlists => playlists(shell, ui, &target),
        Page::Folders => folders_page(shell, ui, &target),
        Page::Delete => confirm_delete(ui, &target, shell.shares_playlists()),
        Page::SongDetails | Page::AboutSong | Page::AboutSource | Page::StreamInfo => match &target {
            Target::Song { song, .. } => super::song_details::build(shell, ui, page, song, show_back, scale),
            _ => (Vec::new(), 120.0),
        },
        Page::SongTuning => match &target {
            Target::Song { song, .. } => super::song_tuning::build(shell, ui, song),
            _ => (Vec::new(), 120.0),
        },
        Page::SongEdit => match &target {
            Target::Song { song, .. } => super::song_edit::build(shell, ui, song),
            _ => (Vec::new(), 120.0),
        },
        Page::SleepTimer => super::sleep_timer::build(shell, ui, show_back),
        Page::Output => super::play_on::build(shell, ui, show_back),
    };
    let clamped = ph.min((h - 32.0).max(240.0));
    let (rect, rise) = place(ui, anchor, at, w, h, width, clamped);
    let scrollable = ph > clamped || matches!(page, Page::AboutSong | Page::StreamInfo | Page::SongDetails | Page::SongTuning | Page::SongEdit | Page::SleepTimer);
    let inner = if scrollable {
        col().scroll_y(id("sheet-scroll")).w_full().grow(1.0).min_h(0.0).gap(GAP).children(body)
    } else {
        col().w_full().gap(GAP).children(body)
    };
    let sheet = panel(id("sheet-panel"), open, rise, width, clamped, PAD, blur_enabled(&shell.settings)).child(inner);
    ui.render(scene, text_system, sheet, rect);
}

fn actions<'a>(shell: &Shell, ui: &mut Ui, target: &Target) -> (Vec<El<'a>>, f32) {
    let (cards, groups) = layout(shell, target);
    let rows: usize = groups.iter().map(Vec::len).sum();
    let ph = PAD * 2.0 + CARD_H + GAP * groups.len() as f32 + ROW_H * rows as f32;
    let mut body = vec![cards.iter().fold(row().gap(GAP), |r, item| r.child(card(ui, *item)))];
    for group in &groups {
        body.push(group.iter().fold(col().radius((panel_radius() + 2.0).clamp(4.0, 20.0)).bg(surface()).clip(), |list, item| list.child(menu_row(shell, ui, *item))));
    }
    (body, ph)
}

// the playlist picker, a new one made from these songs up top, then yours
fn playlists<'a>(shell: &mut Shell, ui: &mut Ui, target: &Target) -> (Vec<El<'a>>, f32) {
    let lists = writable_playlists(shell, target);
    let list_h = (lists.len() as f32 * ROW_H).min(ROW_H * 7.0);
    let ph = PAD * 2.0 + HEAD_H + GAP + ROW_H + if lists.is_empty() { 0.0 } else { GAP + list_h };
    let create = id("sheet-create");
    let create_lit = hover(ui, create);
    let new_row = row()
        .id(create)
        .h(ROW_H)
        .px(14.0)
        .gap(12.0)
        .radius(16.0)
        .align_center()
        .bg(surface().lerp(surface_hover(), create_lit))
        .child(icon("plus", 15.0, text_color()))
        .child(text("New playlist", bold(13.5, text_color())));
    let mut body = vec![head(ui, "Add to a playlist"), new_row];
    if !lists.is_empty() {
        let mut list = col().scroll_y(id("sheet-lists")).h(list_h).radius(16.0).bg(surface()).clip();
        for (i, (_, name)) in lists.into_iter().enumerate() {
            let me = id_at("sheet-list", i);
            let lit = hover(ui, me);
            list = list.child(
                row()
                    .id(me)
                    .h(ROW_H)
                    .px(14.0)
                    .gap(12.0)
                    .align_center()
                    .bg(surface_hover().with_alpha(lit))
                    .child(icon("playlistAdd", 15.0, text_secondary().lerp(text_color(), lit)))
                    .child(text(name, font(13.5, text_color()).lines(1)).grow(1.0).min_w(0.0)),
            );
        }
        body.push(list);
    }
    (body, ph)
}

fn folders_page<'a>(shell: &Shell, ui: &mut Ui, target: &Target) -> (Vec<El<'a>>, f32) {
    let pid = target_playlist_id(target).unwrap_or_default();
    let current = folder_containing(shell, &pid);
    let folders: Vec<(String, String)> = shell
        .library
        .snapshot()
        .map(|s| s.playlist_folders.iter().map(|f| (f.id.clone(), f.name.clone())).collect())
        .unwrap_or_default();
    let list_h = (folders.len() as f32 * ROW_H).min(ROW_H * 7.0);
    let ph = PAD * 2.0 + HEAD_H + GAP + ROW_H + if folders.is_empty() { 0.0 } else { GAP + list_h };
    let create = id("sheet-folder-new");
    let create_lit = hover(ui, create);
    let new_row = row()
        .id(create)
        .h(ROW_H)
        .px(14.0)
        .gap(12.0)
        .radius(16.0)
        .align_center()
        .bg(surface().lerp(surface_hover(), create_lit))
        .child(icon("plus", 15.0, text_color()))
        .child(text("New folder...", bold(13.5, text_color())));
    let mut body = vec![head(ui, "Move to folder"), new_row];
    if !folders.is_empty() {
        let mut list = col().scroll_y(id("sheet-folders")).h(list_h).radius(16.0).bg(surface()).clip();
        for (i, (fid, name)) in folders.into_iter().enumerate() {
            let me = id_at("sheet-folder", i);
            let lit = hover(ui, me);
            let is_here = current.as_deref() == Some(fid.as_str());
            list = list.child(
                row()
                    .id(me)
                    .h(ROW_H)
                    .px(14.0)
                    .gap(12.0)
                    .align_center()
                    .bg(surface_hover().with_alpha(lit))
                    .child(icon(if is_here { "folderFilled" } else { "folder" }, 15.0, if is_here { accent() } else { text_secondary().lerp(text_color(), lit) }))
                    .child(text(name, font(13.5, text_color()).lines(1)).grow(1.0).min_w(0.0))
                    .child_if(is_here, || icon("check", 14.0, accent())),
            );
        }
        body.push(list);
    }
    (body, ph)
}

fn confirm_delete<'a>(ui: &mut Ui, target: &Target, is_shared: bool) -> (Vec<El<'a>>, f32) {
    let ph = PAD * 2.0 + HEAD_H + GAP + NOTE_H + (GAP + ROW_H) * if is_shared { 3.0 } else { 2.0 };
    let name = match target {
        Target::Own { name, .. } => name.clone(),
        _ => String::new(),
    };
    let note = text(crate::i18n::tr(format!("\u{201c}{name}\u{201d} will be gone from this computer. Its songs stay in your library.").into()), font(13.0, text_secondary()).line_height(1.35)).w_full().h(NOTE_H).px(4.0);
    let mut body = vec![head(ui, "Delete this playlist?"), note, wide_button(ui, id("sheet-confirm"), if is_shared { "Only on this computer" } else { "Delete" }, true, true)];
    if is_shared {
        body.push(wide_button(ui, id("sheet-everywhere"), "On all devices", true, true));
    }
    body.push(wide_button(ui, id("sheet-cancel"), "Keep it", true, false));
    (body, ph)
}

// a back button and the form's title
pub(super) fn head<'a>(ui: &mut Ui, title: &'static str) -> El<'a> {
    let back = id("sheet-back");
    let lit = hover(ui, back);
    row()
        .h(HEAD_H)
        .gap(10.0)
        .align_center()
        .child(row().id(back).size(32.0, 32.0).radius(16.0).center().bg(surface().lerp(surface_hover(), lit)).child(icon("arrowLeft", 14.0, text_color())))
        .child(text(title, bold(14.5, text_color())))
}

fn wide_button<'a>(ui: &mut Ui, me: Id, label: &'static str, ready: bool, danger: bool) -> El<'a> {
    let lit = if ready { hover(ui, me) } else { 0.0 };
    let press = bounce(ui, me, 1.0, 0.97);
    let (bg, fg) = match (ready, danger) {
        (false, _) => (surface(), text_tertiary()),
        (true, true) => (Color::rgba(1.0, 0.35, 0.35, 0.16 + 0.08 * lit), DANGER),
        (true, false) => (surface().lerp(surface_hover(), lit), text_color()),
    };
    row().id(me).h(ROW_H).radius(14.0).center().bg(bg).scale(press).child(text(label, bold(13.5, fg)))
}

// a big card with its icon up top and its name along the bottom
fn card<'a>(ui: &mut Ui, Item(act, glyph, name): Item) -> El<'a> {
    let me = act_id(act);
    let lit = hover(ui, me);
    let press = bounce(ui, me, 1.0, 0.95);
    col()
        .id(me)
        .grow(1.0)
        .h(CARD_H)
        .p(13.0)
        .radius(16.0)
        .justify_between()
        .bg(surface().lerp(surface_hover(), lit))
        .scale(press)
        .child(icon(glyph, 18.0, text_color()))
        .child(text(name, bold(13.5, text_color())))
}

fn menu_row<'a>(shell: &Shell, ui: &mut Ui, Item(act, glyph, name): Item) -> El<'a> {
    let me = act_id(act);
    let lit = hover(ui, me);
    let tint = if matches!(act, Act::Delete) { DANGER } else { text_color() };
    let badge: Option<(String, bool)> = match act {
        Act::ToggleYtVideo => {
            let on = yt_video_enabled(&shell.settings);
            Some((if on { "On".into() } else { "Off".into() }, on))
        }
        Act::ToggleHqCovers => {
            let hq = canvas_high_quality(&shell.settings);
            Some((if hq { "Best".into() } else { "Light".into() }, hq))
        }
        Act::DoubleSpeed => {
            let on = shell.current.as_ref().is_some_and(|s| shell.play.is_fast(&s.id));
            Some((if on { "On".into() } else { "Off".into() }, on))
        }
        Act::SleepTimer => shell.sleep_timer.badge().map(|b| (b, true)),
        _ => None,
    };
    let mut line = row()
        .id(me)
        .h(ROW_H)
        .px(14.0)
        .gap(12.0)
        .align_center()
        .bg(surface_hover().with_alpha(lit))
        .child(icon(glyph, 16.0, tint.with_alpha(0.85)))
        .child(text(name, font(13.5, tint)).grow(1.0).min_w(0.0));
    if let Some((label, active)) = badge {
        let act_t = ui.active_t(sub(me, 9), active);
        line = line.child(
            row()
                .px(8.0)
                .py(3.0)
                .radius(999.0)
                .no_shrink()
                .bg(surface_hover().lerp(accent(), act_t))
                .child(text(crate::i18n::tr(label.into()), mono(10.5, text_secondary().lerp(accent_ink(), act_t)))),
        );
    }
    line
}
