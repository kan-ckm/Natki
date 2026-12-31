// the app's frame, the corner nav, sidebar rail, the page, the floating pill and the right pane

mod about;
mod clicks;
mod lifecycle;
mod mini_control;
mod page_host;
mod remote_ctl;
mod replies;
mod snapshot;

mod alert;
mod audiolab_pictures;
pub(crate) mod backup_sheet;
mod command_palette;
mod cover_fade;
mod devices;
mod dock;
mod download_bar;
pub(crate) mod integrations;
mod island;
mod launch_splash;
mod lyrics;
mod lyrics_anim;
mod lyrics_peek;
mod lyrics_menu;
mod mcp;
mod mini_player;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod mpris_bridge;
mod music_sync;
mod onboarding;
mod pane;
mod pill;
mod play_on;
mod playback;
pub use playback::RepeatMode;
mod profiles;
mod player;
mod player_focus;
mod player_square;
mod queue;
mod remote;
pub(crate) mod hangul;
pub(crate) mod romanize;
mod settings;
mod settings_audiolab;
#[cfg(target_os = "windows")]
mod smtc_bridge;
mod settings_integrations;
mod settings_modules;
mod settings_sources;
pub(crate) mod settings_prefs;
mod playlist_form;
mod multi_select;
mod sheet;
mod song_drag;
mod sleep_timer;
mod song_details;
mod song_edit;
mod song_tuning;
mod steer;
pub(crate) mod tour;
mod rail;
mod toast;
mod transition_picture;
#[cfg(any(target_os = "linux", windows))]
mod tray_bridge;
mod update;
mod volume;
mod window_controls;
pub use window_controls::WindowRequest;
pub(crate) use mini_player::{MAX_H as MINI_MAX_H, MAX_W as MINI_MAX_W, MIN_H as MINI_MIN_H, MIN_W as MINI_MIN_W};

use crate::audio::Player;
use crate::backend::{Backend, CollectionId, LibraryReply, LinkReply, LyricsSource, Pixels, PlaylistEdit, Reply, StorageStats, Wake};
use alert::Alert;
use integrations::Integrations;
use natki_core::library::SavedCollectionKind;
use natki_core::lyrics::models::LyricsProvider;
use playback::PlayQueue;
use crate::gfx::{Color, Gpu, Rect, Renderer, RuntimeShader, Scene, TextSystem};
use crate::images::Images;
use crate::pages::collection::{Action, CollectionPage};
use crate::pages::hero::HeroAction;
use crate::pages::home::{Feed, Home};
use crate::pages::library::{LibraryAction, LibraryPage};
use crate::pages::local::{LocalAction, LocalPage};
use crate::pages::shelves::Frame;
use crate::pages::artist::{ArtistAction, ArtistView};
use crate::pages::search::{SearchAction, SearchPage};
use crate::pages::{Covers, Opened, Picks};
use crate::theme::{
    bg, border_subtle, BOTTOM_BAR_H, DOCK_H, OUTER_GAP, PAGE_PAD_TOP, PAGE_PAD_X, panel, panel_radius, RAIL_W_COMPACT, RAIL_W_EXPANDED, RIGHT_PANE_W, surface,
};
use crate::ui::{id, id_at, sub, Curve, Id, Ui};
use natki_core::library::AppSettings;
use natki_core::link::LinkStateView;
use natki_core::lyrics::models::Lyrics;
use natki_core::youtube::models::SongItem;
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Home,
    Library,
    Local,
    Search,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PaneTab {
    Queue,
    Lyrics,
}

// how long a song keeps the colour of the one before while its own cover loads
const COVER_WAIT_SECS: f32 = 4.0;

pub(crate) struct ThemeState {
    loader: crate::native_theme::NativeThemeLoader,
    from: crate::theme::Palette,
    current: crate::theme::Palette,
    target: crate::theme::Palette,
    anim_start: f32,
    anim_dur: f32,
    // how long the ground takes to follow the accent, longer for a song than for a look that was picked
    ground_dur: f32,
    // the last cover's colour and when the song it belonged to went, held while the next cover is on its way
    cover: Option<crate::gfx::Color>,
    cover_missing_since: Option<f32>,
    mode: &'static str,
    pub native_loaded: bool,
    // whether settings or the command palette was up last frame
    asked: bool,
    initialized: bool,
}

impl Default for ThemeState {
    fn default() -> Self {
        Self {
            loader: crate::native_theme::NativeThemeLoader::default(),
            from: crate::theme::Palette::DEFAULT,
            current: crate::theme::Palette::DEFAULT,
            target: crate::theme::Palette::DEFAULT,
            anim_start: 0.0,
            anim_dur: 0.0,
            ground_dur: 0.0,
            cover: None,
            cover_missing_since: None,
            mode: "",
            native_loaded: false,
            asked: false,
            initialized: false,
        }
    }
}

// a genre opened from a home row has no tile colour to carry over, so it gets the tiles' plain grey
const GENRE_GREY: Color = Color::hex(0x333333);

pub struct Shell {
    pub tab: Tab,
    pub sidebar_open: bool,
    pub pane: Option<PaneTab>,
    pub shuffle: bool,
    pub repeat: RepeatMode,
    pub mac: bool,
    // what the custom window buttons asked the window to do, and whether it's maximised or fullscreen
    pub window_request: Option<WindowRequest>,
    pub maximized: bool,
    pub fullscreen: bool,
    // the window is covered or minimised, so nothing on screen needs moving pictures
    hidden: bool,
    // true while the main window itself is hidden/minimized (even if the floating miniplayer is still open)
    main_hidden: bool,
    // background restriction is active so decorative animations and decoders rest until the window is back
    restricted: bool,
    // a track changed while hidden or restricted, so lyrics and animated covers load when the window comes back
    bg_media_pending: bool,
    // gpu texture ids retired while the renderer was not in scope
    retired_images: Vec<crate::gfx::ImageId>,
    // the pane's tab while it slides shut, so its content doesn't vanish halfway out
    shown_pane: PaneTab,
    // the song playing (or loading), what's queued around it, and where it sits in that queue
    current: Option<SongItem>,
    queue: Vec<SongItem>,
    index: usize,
    lyrics: LyricsState,
    pub player: Player,
    // the last playback error already shown, so the same one isn't raised every frame
    reported: Option<String>,
    // stream requests, the song queued for crossfade, and autoplay's radio
    pub(crate) play: PlayQueue,
    // a popup over everything (a song that couldn't play, an update), the copy it fades out with, and the song it's about
    pub(crate) alert: Option<Alert>,
    alert_shown: Option<Alert>,
    alert_song: Option<usize>,
    // discord and the scrobble sites
    pub(crate) integrations: Integrations,
    pub(crate) update: update::UpdateState,
    pub(crate) profiles: profiles::ProfilesUi,
    pub(crate) modules: settings_modules::ModulesUi,
    pub(crate) mcp_status: natki_core::mcp::McpStatus,
    pub(crate) mcp_advanced: bool,
    pub(crate) spotify: natki_core::integrations::spotify::SpotifySnapshot,
    pub(crate) spotify_progress: Option<SpotifyProgress>,
    pub(crate) apple_music: natki_core::integrations::apple_music::AppleMusicSnapshot,
    pub(crate) apple_music_progress: Option<SpotifyProgress>,
    pub(crate) ytmusic: natki_core::integrations::youtube_music::YouTubeMusicSnapshot,
    pub(crate) ytmusic_progress: Option<SpotifyProgress>,
    // the lyrics source people picked for this song (none is automatic), and which sources have lyrics for it
    pub(crate) lyrics_source: Option<LyricsSource>,
    pub(crate) lyrics_found: Option<(String, Vec<(LyricsProvider, i32)>, Vec<(String, i32)>)>,
    lyrics_scanning: bool,
    // the lyrics source picker, the button it opened from, and that button kept while the picker fades out
    lyrics_menu: Option<Id>,
    lyrics_menu_shown: Id,
    pub(crate) lyrics_url_open: bool,
    pub(crate) lyrics_url_input: String,
    pub(crate) lyrics_url_busy: bool,
    // per-song lyrics timing offsets in milliseconds, mirrored from the library snapshot
    pub(crate) lyrics_offsets: HashMap<String, i32>,
    pub(crate) prev_lyrics_offset: Option<(String, i32)>,
    pub(crate) mv_synced_songs: std::collections::HashSet<String>,
    pub(crate) song_tunings: HashMap<String, natki_core::library::SongTuning>,
    pub(crate) song_edits: HashMap<String, natki_core::library::SongEdit>,
    pub(crate) ai_artists: HashMap<String, String>,
    pub(crate) audio_analysis: Option<(String, song_details::AnalysisState)>,
    pub(crate) lyrics_auto_sync: Option<(String, lyrics_menu::AutoSyncState)>,
    pub(crate) song_edit_ui: song_edit::SongEditDraft,
    pub(crate) pending_transport: Option<playback::PendingTransport>,
    // replies that need the gpu, kept until the window draws again
    deferred: Vec<Reply>,
    // a message for the toast, when it first showed, and the last shown copy for smooth fade-out
    toast: Option<(toast::ToastItem, Option<f32>)>,
    toast_shown: Option<toast::ToastItem>,
    // the full player and the queue over it, and on a phone the lyrics that take the cover's place
    pub full_open: bool,
    pub queue_open: bool,
    pub lyrics_open: bool,
    // single-window floating miniplayer state and remembered bar/square dimensions
    pub mini_open: bool,
    pub mini_pinned: bool,
    pub mini_lyrics_open: bool,
    pub mini_queue_open: bool,
    pub(crate) mini_last_tab: mini_player::MiniTab,
    pub wayland: bool,
    pub main_transparent: bool,
    pub(crate) cards: crate::gfx::Cards,
    mini_last_size: (f32, f32),
    mini_last_bar_size: (f32, f32),
    mini_last_square_size: (f32, f32),
    pub(crate) mini_volume_at: f32,
    pub(crate) palette_ui: command_palette::CommandPaletteUi,
    pub(crate) insights_ui: crate::pages::insights::InsightsUi,
    pub(crate) backup_ui: backup_sheet::BackupSheetUi,
    pub(crate) pending_recap_export: bool,
    pub(crate) pending_external_drag: Option<crate::external_drag::ExternalDragPayload>,
    pub(crate) fp_focus_mode: bool,
    pub(crate) focus_timer: player_focus::FocusTimer,
    pub(crate) visualizer: player_focus::VisualizerState,
    pub(crate) theme: ThemeState,
    // the sheet every menu opens in, what it's about and where it opened from
    pub sheet: sheet::SheetState,
    pub(crate) song_drag: song_drag::SongDrag,
    pub(crate) multi_select: multi_select::MultiSelect,
    pub(crate) island: island::IslandState,
    pub(crate) rail_folders: rail::RailFolderUi,
    ctl: Option<(crate::ctl::CtlBridge, std::sync::mpsc::Receiver<crate::ctl::CtlCommand>)>,
    // cached song about data for the shared song details menu pages
    pub song_about: song_details::SongAboutCache,
    // countdown state for the sleep timer inside the shared menu
    pub sleep_timer: sleep_timer::SleepTimer,
    play_on: play_on::PlayOnUi,
    // container and provider metadata for the playing audio stream and the prefetched next one
    pub stream_meta: Option<crate::backend::StreamMeta>,
    pub queued_stream_meta: Option<crate::backend::StreamMeta>,
    // the phone's sheet for making a playlist or changing one of yours
    pub playlist_form: playlist_form::PlaylistForm,
    // this computer's own queue set aside while the player shows the phone it steers
    pub steer: Option<steer::Steer>,
    // the steered phone's own settings, shown at the top of the settings window
    // the playhead the lyrics follow, smoothed onto the frame clock, and when it was last worked out
    clock: f64,
    clock_at: f32,
    // pins the player's opening to one point, for snapshots of the animation
    pub full_progress: Option<f32>,
    // where the pill was last drawn, which is where the full player grows from
    pill_rect: Option<Rect>,
    dock: dock::Dock,
    // the queue as it was before shuffle, so turning shuffle off puts it back
    unshuffled: Option<Vec<SongItem>>,
    // single reusable slot for inline previews (e.g. Needs review candidates) so previewing never wipes the queue
    preview_song_id: Option<String>,
    // an album or playlist page open over the tab, its closing copy while shrinking back, and the card rect it grew from
    pub route: Option<CollectionPage>,
    closing_route: Option<CollectionPage>,
    route_from: Option<Rect>,
    pub route_progress: Option<f32>,
    // compiled lazily when the full player or lyrics first open so startup doesn't pay for them
    warp: Option<Rc<RuntimeShader>>,
    pub(crate) lyrics_bloom: Option<Rc<RuntimeShader>>,
    // live animated cover streams (full player + open album/playlist page)
    canvas: Option<crate::canvas::CanvasPlayer>,
    pub(crate) canvas_image: Option<crate::gfx::ImageId>,
    // a small blurred copy of the canvas's newest frame, mirrored to the right of the cover behind the player
    pub(crate) canvas_bg: Option<crate::gfx::ImageId>,
    // live youtube music video synced to the audio playhead and its eased edge colors for the player backdrop
    yt_video: Option<crate::video::YoutubeVideoPlayer>,
    pub(crate) yt_video_image: Option<crate::gfx::ImageId>,
    yt_video_asked: Option<(String, bool)>,
    yt_ambient: player::VideoAmbient,
    col_canvas: Option<crate::canvas::CanvasPlayer>,
    col_canvas_image: Option<crate::gfx::ImageId>,
    pub(crate) wake: Wake,
    // the full player's controls hide after a while of no movement during playback and come back on hover or move
    pub(crate) fp_last_pointer: Option<(f32, f32)>,
    pub(crate) fp_controls_at: f32,
    // the full player's volume speaker and whether it's open into a slider
    volume: volume::VolumeUi,
    // active seek bar drag, previewed locally and committed once on release
    seek_drag: Option<playback::SeekDrag>,
    // short-lived seek target kept on screen until the audio thread's position catches up
    pending_seek: Option<playback::PendingSeek>,
    // decoded covers waiting to upload to the gpu, dripped a few per frame so bursts never hitch
    pending_images: VecDeque<(String, Option<Pixels>)>,
    // shared settings, storage stats and Natki Link state
    pub settings: AppSettings,
    pub storage: StorageStats,
    pub link_state: Option<LinkStateView>,
    pub(crate) settings_ui: settings::SettingsUi,
    pub(crate) onboarding: onboarding::OnboardingUi,
    pub(crate) tour: tour::TourUi,
    pub(crate) launch_splash: launch_splash::LaunchSplash,
    settings_loaded: bool,
    library_empty: Option<bool>,
    liked_ids: HashSet<String>,
    pub(crate) offline_ids: HashSet<String>,
    pub(crate) smart_offline_ids: HashSet<String>,
    pub(crate) offline_broken: HashSet<String>,
    pub(crate) offline_active: std::collections::HashMap<String, f32>,
    pub(crate) offline_dir: String,
    pub(crate) offline_clear_armed: bool,
    pub(crate) smart_clear_armed: bool,
    pub(crate) download_bar: download_bar::DownloadBarState,
    mirror_pushed_at: f32,
    mirror_sig: u64,
    home: Home,
    pub(crate) library: LibraryPage,
    pub(crate) local: LocalPage,
    pub(crate) search: SearchPage,
    // the search field takes the keyboard the next time the search page draws
    focus_search: bool,
    // an artist's page over the tab (albums open over it), its closing copy, where it grew from, and its moving banner
    pub(crate) artist: Option<ArtistView>,
    closing_artist: Option<ArtistView>,
    artist_from: Option<Rect>,
    artist_canvas: Option<crate::canvas::CanvasPlayer>,
    artist_canvas_image: Option<crate::gfx::ImageId>,
    artist_banner_visible: bool,
    release_check_busy: bool,
    pub(crate) backend: Backend,
    pub(crate) images: Images,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    mpris: mpris_bridge::MprisState,
    #[cfg(target_os = "windows")]
    smtc: smtc_bridge::SmtcState,
    #[cfg(any(target_os = "linux", windows))]
    tray: tray_bridge::TrayState,
}

#[derive(Clone)]
pub(crate) struct SpotifyProgress {
    pub stage: String,
    pub done: usize,
    pub total: usize,
    pub matched: usize,
    pub unmatched: usize,
}

pub(crate) enum LyricsState {
    Nothing,
    Finding,
    Found(Lyrics),
    Missing,
}

// the stylesheet's breakpoints, worked out for this window size
pub(crate) struct Metrics {
    pub width: f32,
    pub height: f32,
    pub pane_w: f32,
    // wide windows push the page over for the pane, and below 860 it slides over the page with a scrim
    pub pane_beside: bool,
    pub gutter: f32,
    pub compact: bool,
    // below 560 the rail stays away whatever the toggle says
    pub rail_allowed: bool,
}

impl Metrics {
    fn new(width: f32, height: f32) -> Self {
        let pane_beside = width > 960.0;
        let pane_w = if width <= 960.0 { 328.0f32.min(width * 0.88) } else { RIGHT_PANE_W };
        Self {
            width,
            height,
            pane_w,
            pane_beside,
            gutter: PAGE_PAD_X,
            compact: width <= 760.0,
            rail_allowed: width >= 560.0,
        }
    }
}

// the whole window at one moment
#[derive(Clone, Copy)]
pub(crate) struct WindowNow {
    pub(crate) w: f32,
    pub(crate) h: f32,
    pub(crate) time: f32,
}

// where the page goes in the window this frame
#[derive(Clone, Copy)]
struct PageSpot<'s> {
    main: Rect,
    content_x: f32,
    m: &'s Metrics,
    time: f32,
}

impl Shell {
    pub fn new(gpu: &Gpu, _renderer: &mut Renderer, wake: Wake) -> Result<Self, String> {
        let backend = Backend::start(wake.clone())?;
        backend.home();
        backend.library();
        backend.local_tracks();
        Ok(Self {
            tab: Tab::Home,
            sidebar_open: false,
            pane: None,
            shuffle: false,
            repeat: RepeatMode::Off,
            mac: cfg!(target_os = "macos"),
            window_request: None,
            maximized: false,
            fullscreen: false,
            hidden: false,
            main_hidden: false,
            restricted: false,
            bg_media_pending: false,
            retired_images: Vec::new(),
            shown_pane: PaneTab::Lyrics,
            current: None,
            queue: Vec::new(),
            index: 0,
            lyrics: LyricsState::Nothing,
            player: Player::new(),
            reported: None,
            play: PlayQueue::default(),
            alert: None,
            alert_shown: None,
            alert_song: None,
            integrations: Integrations::default(),
            update: update::UpdateState::default(),
            modules: settings_modules::ModulesUi::default(),
            mcp_status: natki_core::mcp::McpStatus::default(),
            mcp_advanced: false,
            spotify: natki_core::integrations::spotify::SpotifySnapshot::default(),
            spotify_progress: None,
            apple_music: natki_core::integrations::apple_music::AppleMusicSnapshot::default(),
            apple_music_progress: None,
            ytmusic: natki_core::integrations::youtube_music::YouTubeMusicSnapshot::default(),
            ytmusic_progress: None,
            profiles: {
                let mut p = profiles::ProfilesUi::default();
                p.load();
                p
            },
            lyrics_source: None,
            lyrics_found: None,
            lyrics_scanning: false,
            lyrics_menu: None,
            lyrics_menu_shown: id("fp-lyrics-src"),
            lyrics_url_open: false,
            lyrics_url_input: String::new(),
            lyrics_url_busy: false,
            lyrics_offsets: HashMap::new(),
            prev_lyrics_offset: None,
            mv_synced_songs: std::collections::HashSet::new(),
            song_tunings: HashMap::new(),
            song_edits: HashMap::new(),
            ai_artists: HashMap::new(),
            audio_analysis: None,
            lyrics_auto_sync: None,
            song_edit_ui: song_edit::SongEditDraft::default(),
            pending_transport: None,
            deferred: Vec::new(),
            toast: None,
            toast_shown: None,
            full_open: false,
            queue_open: false,
            lyrics_open: false,
            mini_open: false,
            mini_pinned: true,
            mini_lyrics_open: false,
            mini_queue_open: false,
            mini_last_tab: mini_player::MiniTab::Lyrics,
            wayland: false,
            main_transparent: false,
            cards: crate::gfx::Cards::new(gpu),
            mini_last_size: settings_prefs::MINI_DEFAULT_BAR,
            mini_last_bar_size: settings_prefs::MINI_DEFAULT_BAR,
            mini_last_square_size: settings_prefs::MINI_DEFAULT_SQUARE,
            mini_volume_at: 0.0,
            palette_ui: command_palette::CommandPaletteUi::default(),
            insights_ui: crate::pages::insights::InsightsUi::default(),
            backup_ui: backup_sheet::BackupSheetUi::default(),
            pending_recap_export: false,
            pending_external_drag: None,
            fp_focus_mode: false,
            focus_timer: player_focus::FocusTimer::default(),
            visualizer: player_focus::VisualizerState::default(),
            theme: ThemeState::default(),
            sheet: sheet::SheetState::default(),
            song_drag: song_drag::SongDrag::default(),
            multi_select: multi_select::MultiSelect::default(),
            rail_folders: rail::RailFolderUi::default(),
            ctl: None,
            song_about: song_details::SongAboutCache::default(),
            sleep_timer: sleep_timer::SleepTimer::default(),
            play_on: play_on::PlayOnUi::default(),
            stream_meta: None,
            queued_stream_meta: None,
            playlist_form: playlist_form::PlaylistForm::default(),
            steer: None,
            clock: 0.0,
            clock_at: 0.0,
            full_progress: None,
            pill_rect: None,
            dock: dock::Dock::default(),
            island: island::IslandState::default(),
            unshuffled: None,
            preview_song_id: None,
            route: None,
            closing_route: None,
            route_from: None,
            route_progress: None,
            warp: None,
            lyrics_bloom: None,
            canvas: None,
            canvas_image: None,
            canvas_bg: None,
            yt_video: None,
            yt_video_image: None,
            yt_video_asked: None,
            yt_ambient: player::VideoAmbient::default(),
            col_canvas: None,
            col_canvas_image: None,
            wake,
            fp_last_pointer: None,
            fp_controls_at: 0.0,
            volume: volume::VolumeUi::default(),
            seek_drag: None,
            pending_seek: None,
            pending_images: VecDeque::new(),
            settings: AppSettings::default(),
            storage: StorageStats::default(),
            link_state: None,
            settings_ui: settings::SettingsUi::default(),
            onboarding: onboarding::OnboardingUi::default(),
            tour: tour::TourUi::default(),
            launch_splash: launch_splash::LaunchSplash::new(),
            settings_loaded: false,
            library_empty: None,
            liked_ids: HashSet::new(),
            offline_ids: HashSet::new(),
            smart_offline_ids: HashSet::new(),
            offline_broken: HashSet::new(),
            offline_active: std::collections::HashMap::new(),
            offline_dir: String::new(),
            offline_clear_armed: false,
            smart_clear_armed: false,
            download_bar: download_bar::DownloadBarState::default(),
            mirror_pushed_at: -10.0,
            mirror_sig: 0,
            home: Home::new(),
            library: LibraryPage::new(),
            local: LocalPage::new(),
            search: SearchPage::default(),
            focus_search: false,
            artist: None,
            closing_artist: None,
            artist_from: None,
            artist_canvas: None,
            artist_canvas_image: None,
            artist_banner_visible: true,
            release_check_busy: false,
            backend,
            images: Images::default(),
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            mpris: mpris_bridge::MprisState::default(),
            #[cfg(target_os = "windows")]
            smtc: smtc_bridge::SmtcState::default(),
            #[cfg(any(target_os = "linux", windows))]
            tray: tray_bridge::TrayState::default(),
        })
    }

    pub(crate) fn any_sync_active(&self) -> bool {
        self.spotify_progress.is_some() || self.apple_music_progress.is_some() || self.ytmusic_progress.is_some()
    }

    pub(crate) fn sync_page_open(&self) -> bool {
        self.settings_ui.open
            && self.settings_ui.category == settings_prefs::Category::Integrations
            && self.settings_ui.integrations.sub == Some("sync")
    }

    pub fn open_settings(&mut self, cat: Option<&str>, sub: Option<&str>) {
        let target = cat.and_then(settings_prefs::Category::from_str).unwrap_or(self.settings_ui.category);
        self.settings_ui.open_at(target, &self.backend);
        if let Some(s) = sub {
            match (target, s) {
                (settings_prefs::Category::AudioLab, "eq") => self.settings_ui.audio_lab_sub = Some("eq"),
                (settings_prefs::Category::AudioLab, "quality") => self.settings_ui.audio_lab_sub = Some("quality"),
                (settings_prefs::Category::AudioLab, "transition") => self.settings_ui.audio_lab_sub = Some("transition"),
                (settings_prefs::Category::Devices, "add") => {
                    self.settings_ui.devices.sub = devices::DevicesSub::Add;
                    self.backend.link_open_pairing();
                }
                (settings_prefs::Category::MediaServers, "add") => self.settings_ui.media_servers.open_new(),
                (settings_prefs::Category::Integrations, "sync") => {
                    self.settings_ui.integrations.sub = Some("sync");
                }
                (settings_prefs::Category::Integrations, "spotify") => {
                    self.settings_ui.integrations.sub = Some("sync");
                    self.settings_ui.integrations.sync_service = settings_integrations::SyncService::Spotify;
                }
                (settings_prefs::Category::Integrations, "apple_music") => {
                    self.settings_ui.integrations.sub = Some("sync");
                    self.settings_ui.integrations.sync_service = settings_integrations::SyncService::AppleMusic;
                }
                (settings_prefs::Category::Integrations, "youtube_music") => {
                    self.settings_ui.integrations.sub = Some("sync");
                    self.settings_ui.integrations.sync_service = settings_integrations::SyncService::YouTubeMusic;
                }
                (settings_prefs::Category::Integrations, "discord") => self.settings_ui.integrations.sub = Some("discord"),
                (settings_prefs::Category::Integrations, "lastfm") => self.settings_ui.integrations.sub = Some("lastfm"),
                (settings_prefs::Category::Integrations, "listenbrainz") => self.settings_ui.integrations.sub = Some("listenbrainz"),
                (settings_prefs::Category::Integrations, "mcp") => self.settings_ui.integrations.sub = Some("mcp"),
                _ => {}
            }
        }
    }

    pub fn launch_onboarding(&mut self) {
        let native = self.native_theme_found();
        self.onboarding.launch(&self.settings, native);
    }

    // the desktop's own colours, read once so the first run knows whether to offer them
    fn native_theme_found(&mut self) -> bool {
        self.theme.loader.poll(settings_prefs::native_theme_path(&self.settings), true).is_some()
    }

    // offered where it would do something, and kept in sight while it's the one picked
    pub(crate) fn offers_native_theme(&self) -> bool {
        self.theme.loader.loaded || settings_prefs::theme_mode(&self.settings) == "native"
    }

    pub fn open_onboarding(&mut self, step: Option<&str>, modal: Option<&str>) {
        let s = step.and_then(onboarding::Step::from_str).unwrap_or(onboarding::Step::Hello);
        let m = modal.and_then(onboarding::PhoneModal::from_str).unwrap_or(onboarding::PhoneModal::Closed);
        let native = self.native_theme_found();
        self.onboarding.launch_at(s, m, &self.settings, native);
    }

    pub fn open_tour(&mut self) {
        self.tour.open_tour(self.clock_at);
    }

    fn maybe_auto_launch_tour(&mut self) {
        if self.tour.auto_checked || self.tour.is_open() || self.onboarding.open || !self.settings_loaded {
            return;
        }
        let Some(empty) = self.library_empty else { return };
        self.tour.auto_checked = true;
        let eligible = settings_prefs::onboarding_completed(&self.settings) || !empty;
        if eligible && settings_prefs::tour_seen_version(&self.settings) < settings_prefs::CURRENT_TOUR_VERSION {
            self.tour.open_tour(self.clock_at);
        }
    }

    fn maybe_auto_launch_onboarding(&mut self) {
        if self.onboarding.auto_checked || self.onboarding.open || !self.settings_loaded {
            return;
        }
        let Some(empty) = self.library_empty else { return };
        self.onboarding.auto_checked = true;
        if empty && !settings_prefs::onboarding_completed(&self.settings) {
            settings_prefs::set_newcomer_defaults(&mut self.settings);
            self.backend.update_settings(self.settings.clone());
            self.launch_onboarding();
        }
    }

    pub(crate) fn apply_settings(&mut self) {
        crate::i18n::set_choice(settings_prefs::language(&self.settings));
        romanize::HANGUL.store(settings_prefs::hangul_readings(&self.settings), std::sync::atomic::Ordering::Relaxed);
        self.player.set_eq(settings_prefs::build_eq_settings(&self.settings));
        self.player.set_crossfade(settings_prefs::crossfade_secs(&self.settings));
        self.player.set_skip_silence(settings_prefs::skip_silence_enabled(&self.settings));
        self.player.set_loudness(settings_prefs::loudness_params(&self.settings));
        self.player.set_spatial(settings_prefs::spatial_params(&self.settings));
        self.player.set_reverb(settings_prefs::reverb_params(&self.settings));
        self.player.set_eight_d(settings_prefs::eight_d_params(&self.settings));
        self.player.set_volume_curve(settings_prefs::volume_curve_params(&self.settings));
        self.home.set_ai_filter(settings_prefs::ai_filter_enabled(&self.settings), self.ai_artists.clone());
        self.apply_song_tuning();
        self.player.set_output(play_on::picked_output(self));
        self.backend.discord_set_enabled(settings_prefs::pref_bool(&self.settings, &["integrations", "discord", "enabled"], true));
        self.backend.discord_client(integrations::resolve_discord_client_id(&self.settings));
        self.restore_volume();
        crate::theme::set_panel_radius(settings_prefs::panel_radius(&self.settings));
        if !self.mini_open {
            let size = settings_prefs::mini_player_size(&self.settings);
            self.mini_last_size = size;
            if mini_player::is_square(size.0, size.1) {
                self.mini_last_square_size = size;
            } else {
                self.mini_last_bar_size = size;
            }
            self.mini_pinned = settings_prefs::mini_player_pinned(&self.settings);
            self.mini_lyrics_open = settings_prefs::mini_player_lyrics(&self.settings);
            if self.mini_lyrics_open {
                self.mini_queue_open = false;
                self.mini_last_tab = mini_player::MiniTab::Lyrics;
            }
        }
    }

    // the playing cover's colour. between songs the last one stays, or every skip would flash through the plain look
    fn cover_color(&mut self, time: f32) -> Option<crate::gfx::Color> {
        let url = self.current.as_ref().map(|s| s.thumbnail.as_str()).filter(|u| !u.is_empty());
        let theme = &mut self.theme;
        match url.map(|u| self.images.theme(u)) {
            Some(Some(found)) => {
                theme.cover = Some(found);
                theme.cover_missing_since = None;
            }
            // a cover that never comes doesn't leave another song's colour behind for good
            Some(None) if time - *theme.cover_missing_since.get_or_insert(time) < COVER_WAIT_SECS => {}
            _ => theme.cover = None,
        }
        theme.cover
    }

    fn tick_theme(&mut self, ui: &mut Ui, time: f32) {
        // the places that offer the desktop's own colours look for them once as they open
        let asked = self.settings_ui.open || self.palette_ui.open;
        if asked && !self.theme.asked {
            self.native_theme_found();
        }
        self.theme.asked = asked;
        let mode = settings_prefs::theme_mode(&self.settings);
        let mut desired = match mode {
            "native" => {
                let custom = settings_prefs::native_theme_path(&self.settings);
                let found = self.theme.loader.poll(custom, false);
                self.theme.native_loaded = self.theme.loader.loaded;
                found.unwrap_or(crate::theme::Palette::OBSIDIAN)
            }
            "monochrome" => {
                self.theme.native_loaded = false;
                crate::theme::Palette::MONOCHROME
            }
            _ => {
                self.theme.native_loaded = false;
                crate::theme::Palette::OBSIDIAN
            }
        };
        let picked = self.theme.mode != mode;
        self.theme.mode = mode;
        if let Some(cover) = self.cover_color(time).filter(|_| settings_prefs::follows_cover(&self.settings)) {
            desired = if mode == "cover" { desired.with_cover(cover) } else { desired.with_cover_accent(cover) };
        }
        let anim = settings_prefs::animations_enabled(&self.settings);
        // nothing fades in from a look that was never picked, before the settings are read
        if !self.theme.initialized || !self.settings_loaded {
            self.theme.initialized = self.settings_loaded;
            self.theme.from = desired;
            self.theme.current = desired;
            self.theme.target = desired;
            self.theme.anim_dur = 0.0;
        } else if desired != self.theme.target {
            self.theme.from = self.theme.current;
            self.theme.target = desired;
            self.theme.anim_start = time;
            // a new song's colour reaches the buttons first and then seeps into the rest
            (self.theme.anim_dur, self.theme.ground_dur) = match (anim, picked) {
                (false, _) => (0.0, 0.0),
                (true, true) => (0.45, 0.45),
                (true, false) => (0.60, 1.20),
            };
        }
        if self.theme.anim_dur > 0.0 {
            let age = time - self.theme.anim_start;
            let part = |secs: f32| Curve::Ease.at((age / secs).clamp(0.0, 1.0));
            self.theme.current = self.theme.from.cross(self.theme.target, part(self.theme.ground_dur), part(self.theme.anim_dur));
            if age < self.theme.ground_dur {
                ui.keep_moving();
            } else {
                self.theme.anim_dur = 0.0;
                self.theme.current = self.theme.target;
            }
        } else {
            self.theme.current = self.theme.target;
        }
        crate::theme::set_palette(self.theme.current);
        crate::theme::set_panel_radius(settings_prefs::panel_radius(&self.settings));
    }

    pub fn animations_enabled(&self) -> bool {
        settings_prefs::animations_enabled(&self.settings)
    }

    pub(crate) fn current_liked(&self) -> bool {
        if let Some(remote) = self.steered() {
            return remote.liked;
        }
        self.current.as_ref().is_some_and(|s| self.liked_ids.contains(&s.id))
    }

    pub(crate) fn toggle_like(&mut self) {
        let Some(song) = self.current.clone().filter(|_| self.steer.is_none()) else { return };
        if !self.liked_ids.remove(&song.id) {
            self.liked_ids.insert(song.id.clone());
        }
        self.backend.toggle_like(song);
    }

    pub(crate) fn steering_remote_name(&self) -> Option<String> {
        self.link_state.as_ref().and_then(|s| s.remote.as_ref()).map(|r| r.name.clone())
    }

    pub(crate) fn push_player_mirror(&mut self, force: bool) {
        // while the player shows the steered phone, what it shows isn't this computer's to tell anyone
        if self.steer.is_some() {
            return;
        }
        let now = self.clock_at;
        let song_id = self.current.as_ref().map(|s| s.id.as_str()).unwrap_or("");
        let mut sig = (self.playing() as u64) ^ ((self.index as u64) << 2) ^ ((self.queue.len() as u64) << 16) ^ ((self.current_liked() as u64) << 1) ^ (((self.player.volume() * 100.0).round() as u64) << 40);
        for b in song_id.bytes() {
            sig = (sig ^ b as u64).wrapping_mul(0x517c_c1b7_2722_0a95);
        }
        let changed = sig != self.mirror_sig;
        let interval = if changed { 0.25 } else if self.playing() { 5.0 } else { 30.0 };
        if force || (now - self.mirror_pushed_at) >= interval {
            self.mirror_sig = sig;
            self.mirror_pushed_at = now;
            self.backend.link_update_player(remote::build_mirror(self));
        }
    }

    pub(crate) fn player_showing(&self) -> bool {
        self.full_open || self.full_progress.is_some()
    }

    // an open player whose song is ready and hasn't been asked about yet gets its video
    pub(super) fn want_video_for_open_player(&mut self) {
        let Some(song) = self.current.as_ref() else { return };
        let asked = self.yt_video_asked.as_ref().is_some_and(|(id, _)| *id == song.id);
        let kept_off = self.song_edits.get(&song.id).is_some_and(|e| e.no_video);
        if self.player_showing() && !asked && !kept_off && self.play.want_now.is_none() && self.stream_meta.is_some() {
            self.maybe_request_yt_video(false);
        }
    }

    // deduplicates video stream requests per (song_id, high_quality) so alt-tab/settings never spam /player
    pub(crate) fn maybe_request_yt_video(&mut self, force: bool) {
        if !settings_prefs::yt_video_enabled(&self.settings) {
            return;
        }
        if self.hidden || self.restricted {
            self.bg_media_pending = true;
            return;
        }
        // nobody sees a video while the player is closed, so it's asked for once the player opens
        if !force && !self.player_showing() {
            return;
        }
        let Some(mut song) = self.current.clone() else { return };
        if let Some(edit) = self.song_edits.get(&song.id) {
            if edit.no_video {
                self.yt_video = None;
                self.yt_video_image = None;
                return;
            }
            if let Some(ref vid) = edit.video_id {
                song.id = vid.clone();
            }
        }
        let hq = settings_prefs::canvas_high_quality(&self.settings);
        if !force {
            if self.yt_video.as_ref().is_some_and(|v| v.song_id() == song.id) {
                return;
            }
            if self.yt_video_asked.as_ref() == Some(&(song.id.clone(), hq)) {
                return;
            }
        }
        self.yt_video_asked = Some((song.id.clone(), hq));
        self.backend.video_stream(song, hq);
    }

    pub(crate) fn take_pending_recap_export(&mut self) -> Option<crate::pages::insights::InsightsPeriod> {
        if self.pending_recap_export {
            self.pending_recap_export = false;
            Some(self.insights_ui.period)
        } else {
            None
        }
    }

    pub(crate) fn request_external_drag(&mut self, payload: crate::external_drag::ExternalDragPayload) {
        self.pending_external_drag = Some(payload);
    }

    pub(crate) fn take_pending_external_drag(&mut self) -> Option<crate::external_drag::ExternalDragPayload> {
        self.pending_external_drag.take()
    }

    pub(crate) fn finish_external_drag(
        &mut self,
        payload: crate::external_drag::ExternalDragPayload,
        outcome: crate::external_drag::ExternalDragOutcome,
    ) {
        use crate::external_drag::ExternalDragOutcome;
        match outcome {
            #[cfg(windows)]
            ExternalDragOutcome::Dropped => {
                if payload.is_batch {
                    self.multi_select.clear();
                }
                let msg = if payload.is_playlist {
                    "Playlist link dropped."
                } else if payload.is_batch {
                    "Song links dropped."
                } else {
                    "Song link dropped."
                };
                self.toast(msg.into());
            }
            ExternalDragOutcome::FallbackCopy => {
                let _ = crate::system::copy_text(payload.text);
                if payload.is_batch {
                    self.multi_select.clear();
                }
                let msg = if payload.is_playlist {
                    "Playlist link copied — paste in any app."
                } else if payload.is_batch {
                    "Song links copied — paste in any app."
                } else {
                    "Song link copied — paste in any app."
                };
                self.toast(msg.into());
            }
            #[cfg(windows)]
            ExternalDragOutcome::Cancelled => {}
        }
    }

    // true while something the screen needs is still on its way, like the feed or covers it asked for
    pub fn waiting(&self) -> bool {
        matches!(self.home.feed, Feed::Loading) || self.images.loading() > 0 || !self.pending_images.is_empty() || matches!(self.lyrics, LyricsState::Finding)
    }

    pub fn open_menu_for_current(&mut self) {
        if let Some(song) = self.current.clone() {
            sheet::open(self, sheet::Target::Song { song, playlist: None, queued: None }, id("fp-more"), None);
        }
    }

    pub fn end_frame(&mut self, renderer: &mut Renderer) {
        self.images.end_frame(renderer);
        // picked up from the next frame, so a change in settings shows right away
        renderer.blur_quality = settings_prefs::blur_quality(&self.settings);
    }

    // what pill.rs and pane.rs ask for covers through
    pub(crate) fn covers(&mut self, scale: f32) -> Covers<'_> {
        Covers::new(&mut self.images, &self.backend, scale)
    }

    // opens an album or playlist page over the current tab, morphing smoothly out of the clicked card's rect
    pub fn open(&mut self, opened: Opened, from: Option<Rect>) {
        self.backend.collection(opened.id.clone());
        self.closing_route = None;
        self.route_from = from;
        self.route = Some(CollectionPage::new(opened));
    }

    // an artist's page over whatever tab is showing, and an album page open on top of it goes away first
    pub(crate) fn open_artist(&mut self, id: String, name: String, from: Option<Rect>) {
        if id.trim().is_empty() {
            self.toast("This artist doesn't have a page on YouTube Music.".into());
            return;
        }
        self.close_route();
        self.full_open = false;
        self.backend.artist(&id);
        if !name.trim().is_empty() {
            self.backend.artist_editorial(&id, &name);
        }
        self.closing_artist = None;
        self.artist_from = from;
        self.artist = Some(ArtistView::new(id, name));
    }

    pub(crate) fn close_artist(&mut self) {
        if let Some(view) = self.artist.take() {
            self.closing_artist = Some(view);
        }
    }

    // what someone asked for on a page, a song to play, an album to open, an artist or a song's menu
    fn follow(&mut self, picks: Picks, ui: &Ui, from: Option<Rect>) {
        if let Some(song) = picks.picked {
            self.pick(song);
        }
        if let Some(opened) = picks.opened {
            self.open(opened, from);
        }
        if let Some((id, name)) = picks.artist {
            self.open_artist(id, name, from);
        }
        if let Some((browse_id, params, title)) = picks.category {
            self.open_category(browse_id, params, title);
        }
        if let Some(item) = picks.menu {
            sheet::open_item(self, item, id("pointer-menu"), ui.input.pointer);
        }
    }

    pub fn close_route(&mut self) {
        if let Some(page) = self.route.take() {
            self.closing_route = Some(page);
        }
    }

    // a genre row's header on home opens that genre the way its tile in search does
    fn open_category(&mut self, browse_id: String, params: Option<String>, title: String) {
        self.tab = Tab::Search;
        self.close_route();
        self.close_artist();
        self.backend.category(&browse_id, params.as_deref());
        self.search.category = Some(crate::pages::search::Category { title, color: GENRE_GREY, browse_id, items: None });
    }

    pub fn route_waiting(&self) -> bool {
        self.route.as_ref().is_some_and(|r| r.loaded.is_none()) || self.artist.as_ref().is_some_and(|a| a.loaded.is_none()) || self.search.loading
    }

    pub fn frame(&mut self, ui: &mut Ui, scene: &mut Scene, text: &mut TextSystem, time: f32) {
        ui.animations = self.animations_enabled();
        self.tick_theme(ui, time);
        let m = Metrics::new(scene.width(), scene.height());
        self.tick_playback(time);
        self.tick_clock(time);
        let want_lab_spec = self.settings_ui.open
            && self.settings_ui.category == settings_prefs::Category::AudioLab
            && self.playing()
            && ui.animations
            && !self.restricted;
        let want_tune_spec = self.sheet.is_song_tuning() && self.playing() && ui.animations && !self.restricted;
        let floating_check = settings_prefs::floating_island_enabled(&self.settings);
        let want_dock_spec = floating_check && self.playing() && ui.animations && !self.restricted;
        if !self.full_open {
            self.player.set_spectrum_enabled(want_lab_spec || want_tune_spec || want_dock_spec);
        }
        if let Some(done) = self.focus_timer.tick(time) {
            if done.pause_music && self.playing() {
                self.toggle_play();
            }
            let msg = if done.was_break {
                "Break finished. Ready to focus?"
            } else {
                "Focus session complete! Take a short break."
            };
            self.toast(msg.into());
        }
        let drag_blocked = self.profiles.gate
            || self.onboarding.covers_app()
            || self.settings_ui.open
            || self.palette_ui.open
            || self.sheet.is_open()
            || self.playlist_form.is_open()
            || self.backup_ui.is_open()
            || self.insights_ui.open
            || self.full_open;
        if ui.input.escape && self.multi_select.is_active() && !self.sheet.is_open() && !self.palette_ui.open && !self.settings_ui.open {
            self.multi_select.clear();
        }
        let sel_ctx = self.active_select_context();
        self.multi_select.sync_context(sel_ctx.as_deref());
        ui.set_selected_song_ids(self.multi_select.ids_set());
        self.drain_ctl_commands();
        self.song_drag.begin_frame(ui, drag_blocked);
        self.handle_clicks(ui);
        if self.pending_seek.is_some() {
            // keep polling frames even while paused until the decoder confirms or expires the pending seek
            ui.keep_moving();
        }
        if let Some(action) = alert::clicked(self, ui) {
            self.alert_action(action);
        }
        let anim = settings_prefs::animations_enabled(&self.settings);
        let floating = settings_prefs::floating_island_enabled(&self.settings);
        self.dock.step(ui, settings_prefs::player_bar_position(&self.settings), self.settings_loaded, anim);
        // the floating bar lies over the page at either edge, only the full-width one takes its own strip of the window
        let seamless = floating;
        let page_down = self.dock.page;
        let rail_t = ui.flag(id("rail"), self.sidebar_open && m.rail_allowed, if anim { 0.24 } else { 0.0 });
        let rail_w = RAIL_W_COMPACT + (RAIL_W_EXPANDED - RAIL_W_COMPACT) * rail_t;
        let pane = ui.flag(id("pane"), self.pane.is_some(), if !anim { 0.0 } else if self.pane.is_some() { 0.36 } else { 0.28 });
        if let Some(tab) = self.pane {
            self.shown_pane = tab;
        }
        let body_y = if seamless {
            0.0
        } else {
            OUTER_GAP + (BOTTOM_BAR_H + OUTER_GAP) * page_down
        };
        let body_h = if seamless {
            m.height
        } else {
            (m.height - BOTTOM_BAR_H - OUTER_GAP * 3.0).max(200.0)
        };
        let rail_rect = Rect::new(if seamless { 0.0 } else { OUTER_GAP }, body_y, rail_w, body_h);
        let pane_w_active = if m.pane_beside { m.pane_w * pane } else { 0.0 };
        let pane_gap = if !seamless && pane_w_active > 0.5 { OUTER_GAP } else { 0.0 };
        let main_x = if m.rail_allowed {
            rail_rect.right() + if seamless { 0.0 } else { OUTER_GAP }
        } else if seamless {
            0.0
        } else {
            OUTER_GAP
        };
        let main_w = (m.width - main_x - if seamless { 0.0 } else { OUTER_GAP } - pane_w_active - pane_gap).max(320.0);
        let main = Rect::new(main_x, body_y, main_w, body_h);
        let right_pane_rect = if m.pane_beside {
            Rect::new(main.right() + if seamless { 0.0 } else { OUTER_GAP }, body_y, m.pane_w, body_h)
        } else {
            Rect::new(m.width - if seamless { 0.0 } else { OUTER_GAP } - m.pane_w * pane, body_y, m.pane_w, body_h)
        };
        let (bar_rect, longer) = self.dock.rect(&dock::Room { main, m: &m, mac: self.mac, floating });
        let full = ui.flag(id("full-player"), self.full_open, if self.full_open { player::OPEN_SECS } else { player::CLOSE_SECS });
        let full = self.full_progress.unwrap_or(full);

        let island_on = island::is_active(self, floating);
        let mut island_frame: Option<island::IslandFrame> = None;
        if island_on {
            island::handle_clicks(self, ui, time);
            let playing = self.playing();
            let restricted = self.restricted;
            let has_toast = self.toast.is_some();
            let has_multi = self.multi_select.is_active();
            let song_id = self.current.as_ref().map(|s| s.id.as_str());
            island_frame = Some(self.island.step(
                ui,
                island::IslandInputs {
                    anim,
                    restricted,
                    has_toast,
                    has_multi,
                    song_id,
                    playing,
                    rows: settings_prefs::island_rows(&self.settings),
                    upcoming: self.queue.len().saturating_sub(self.index + 1),
                    base_rect: bar_rect,
                    main,
                    down: self.dock.opens_down(),
                },
            ));
            island_frame = island_frame.map(|f| self.dock.shape(f, longer));
        }
        let down = self.dock.opens_down();
        // what floats beside the bar keeps clear of it on whichever side it opens to
        let bar_edge = island_frame.map_or(if down { bar_rect.bottom() } else { bar_rect.y }, |f| if down { f.rect.bottom() } else { f.rect.y });

        scene.background = if self.main_transparent { bg().with_alpha(0.84) } else { bg() };
        if !self.onboarding.covers_app() {
            // once the player covers everything, nothing under it is drawn at all
            if full < 0.999 {
                let main_r = if seamless { 0.0 } else { panel_radius() };
                scene.fill(main, main_r, if seamless { bg() } else { panel() });
                scene.push_clip(main, main_r);
                if floating {
                    let clear = m.height - dock::bottom_clear();
                    ui.set_floating_foot(Some(clear + (m.height - clear) * page_down));
                }
                self.page(ui, scene, text, PageSpot { main, content_x: PAGE_PAD_X, m: &m, time });
                if floating {
                    ui.set_floating_foot(None);
                }
                scene.pop_clip();
                if !seamless {
                    scene.stroke(main, panel_radius(), 1.0, border_subtle());
                }
                if m.rail_allowed {
                    rail::sidebar(self, ui, scene, text, rail_rect, rail_t, seamless);
                }
                if m.pane_beside && pane > 0.001 {
                    pane::draw(self, ui, scene, text, &m, right_pane_rect, pane, seamless);
                }
                pill::draw(self, ui, scene, text, bar_rect, &m, island_frame);
                self.pill_rect = Some(bar_rect);
                if !m.pane_beside && pane > 0.001 {
                    pane::draw(self, ui, scene, text, &m, right_pane_rect, pane, seamless);
                }
            }
            if full > 0.001 {
                let from = self.pill_rect.unwrap_or(bar_rect);
                player::draw(self, ui, scene, text, m.width, m.height, full, from, time);
            }
            if !self.full_open && !self.onboarding.active() {
                let dl_bounds = if floating {
                    let foot = if down { m.height } else { bar_edge };
                    Rect::new(main.x, main.y, main.w, (foot - main.y - 8.0).max(0.0))
                } else {
                    main
                };
                download_bar::draw(self, ui, scene, text, dl_bounds, time);
            }
            sheet::draw(self, ui, scene, text, m.width, m.height, scene.scale());
            playlist_form::draw(self, ui, scene, text, m.width, m.height, scene.scale());
            lyrics_menu::draw(self, ui, scene, text, m.width, m.height);
            remote::draw(self, ui, scene, text);
            settings::draw(self, ui, scene, text, m.width, m.height);
            crate::pages::insights::draw(self, ui, scene, text, m.width, m.height, time);
            command_palette::draw(self, ui, scene, text, m.width, m.height);
        }
        onboarding::draw(self, ui, scene, text, WindowNow { w: m.width, h: m.height, time });
        backup_sheet::draw(self, ui, scene, text, m.width, m.height);
        update::draw_sheet(self, ui, scene, text, m.width, m.height);
        tour::draw(self, ui, scene, text, m.width, m.height, time);
        alert::draw(self, ui, scene, text, m.width, m.height);
        // the toast floats just above the bottom player bar
        let toast_at = if self.full_open || down { m.height - 12.0 } else { bar_rect.y + 12.0 };
        let toast_bounds = Rect::new(0.0, 0.0, m.width, m.height);
        if !island_on {
            let ms_bottom = if self.full_open || down {
                24.0
            } else {
                (m.height - bar_rect.y + 14.0).max(24.0)
            };
            multi_select::draw_bar(self, ui, scene, text, m.width, m.height, ms_bottom);
        }
        song_drag::finish_frame(self, ui, scene, text, m.width, m.height, time);
        self.publish_ctl_snapshot();
        if !island_on {
            toast::draw(self, ui, scene, text, toast_bounds, toast_at, time);
        }
        profiles::draw_gate(self, ui, scene, text, m.width, m.height);
        let top_pad = if self.mac { 36.0 } else { 12.0 };
        let fallback_logo = Rect::new(rail_rect.x + (rail_rect.w - rail::MARK) * 0.5, rail_rect.y + top_pad + 21.0 - rail::MARK * 0.5, rail::MARK, rail::MARK);
        launch_splash::draw(self, ui, scene, text, WindowNow { w: m.width, h: m.height, time }, fallback_logo);
        window_controls::draw(self, ui, scene, text, m.width);
        self.push_player_mirror(false);
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        self.sync_mpris();
        #[cfg(any(target_os = "linux", windows))]
        self.sync_tray();
        #[cfg(target_os = "windows")]
        self.sync_smtc();
    }

    fn home_hero_accepts_arrows(&self) -> bool {
        self.tab == Tab::Home
            && !self.full_open
            && self.route.is_none()
            && self.artist.is_none()
            && !self.settings_ui.open
            && !self.palette_ui.open
            && !self.insights_ui.open
            && !self.backup_ui.is_open()
            && !self.onboarding.open
            && !self.sheet.is_open()
    }

    pub fn ui_zoom(&self) -> f32 {
        settings_prefs::ui_zoom(&self.settings)
    }

    pub fn step_ui_zoom(&mut self, delta: f32) -> bool {
        let cur = self.ui_zoom();
        let target = ((cur + delta) * 10.0).round() / 10.0;
        let next = settings_prefs::set_ui_zoom(&mut self.settings, target);
        if (next - cur).abs() > 0.001 {
            self.backend.update_settings(self.settings.clone());
        }
        self.toast(format!("Zoom: {}%", (next * 100.0).round() as i32));
        true
    }

    pub fn reset_ui_zoom(&mut self) -> bool {
        let cur = self.ui_zoom();
        let next = settings_prefs::set_ui_zoom(&mut self.settings, settings_prefs::UI_ZOOM_DEFAULT);
        if (next - cur).abs() > 0.001 {
            self.backend.update_settings(self.settings.clone());
        }
        self.toast("Zoom reset to 100%.".into());
        true
    }
}

// maps main into the morphing card rect without adding a spurious main.x/main.y shift when main is inset by the sidebar
impl Shell {
    fn active_select_context(&self) -> Option<String> {
        if let Some(route) = &self.route {
            return match &route.opened.id {
                CollectionId::Album(id) => Some(format!("alb:{id}")),
                CollectionId::Playlist(id) => Some(format!("pl:{id}")),
            };
        }
        match self.tab {
            Tab::Library => Some("lib:songs".into()),
            Tab::Local => Some("tab:local".into()),
            _ => None,
        }
    }
}

fn morph_transform(main: Rect, rect: Rect) -> (f32, (f32, f32)) {
    let scale = (rect.w / main.w.max(1.0)).max(rect.h / main.h.max(1.0));
    let offset = (
        rect.x - main.x * scale + (rect.w - main.w * scale) * 0.5,
        rect.y - main.y * scale + (rect.h - main.h * scale) * 0.5,
    );
    (scale, offset)
}

// reserves room on the right of a sticky top row only when the main area actually reaches under the window controls pill
fn sticky_bar_right_inset(main_right: f32, win_w: f32, has_controls: bool, gutter: f32) -> f32 {
    if !has_controls {
        return gutter;
    }
    let capsule_left = win_w - window_controls::LEFT_FROM_RIGHT;
    let clearance = (main_right - (capsule_left - 12.0)).max(0.0);
    gutter.max(clearance)
}

#[cfg(test)]
#[path = "shell_tests.rs"]
mod tests;
