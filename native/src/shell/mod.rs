// the app's frame, the corner nav, sidebar rail, the page, the floating pill and the right pane, or on an iphone the page under a mini player and tabs

mod alert;
mod audiolab_pictures;
pub(crate) mod backup_sheet;
mod command_palette;
mod cover_fade;
mod devices;
mod download_bar;
pub(crate) mod integrations;
mod island;
mod launch_splash;
mod lyrics;
mod lyrics_anim;
mod lyrics_menu;
mod mcp;
mod mini_player;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod mpris_bridge;
mod music_sync;
mod onboarding;
mod pane;
mod phone;
mod phone_player;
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
pub use phone::Insets;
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

pub(crate) struct ThemeState {
    loader: crate::native_theme::NativeThemeLoader,
    from: crate::theme::Palette,
    current: crate::theme::Palette,
    target: crate::theme::Palette,
    anim_start: f32,
    anim_dur: f32,
    pub native_loaded: bool,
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
            native_loaded: false,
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
    // the iphone layout, the page full screen with a mini player and tabs at its foot, and the screen edges the system keeps
    pub phone: bool,
    pub insets: Insets,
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
    // the iphone layout, and how much of the screen's top and foot the status bar and home bar keep
    pub phone: bool,
    pub safe_top: f32,
    pub safe_bottom: f32,
}

impl Metrics {
    fn new(width: f32, height: f32, _mac: bool, phone: bool, insets: Insets) -> Self {
        if phone {
            return Self {
                width,
                height,
                pane_w: width,
                pane_beside: false,
                gutter: phone::GUTTER,
                compact: true,
                rail_allowed: false,
                phone: true,
                safe_top: insets.top,
                safe_bottom: insets.bottom,
            };
        }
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
            phone: false,
            safe_top: 0.0,
            safe_bottom: 0.0,
        }
    }
}

impl Shell {
    pub fn new(_gpu: &Gpu, _renderer: &mut Renderer, wake: Wake) -> Result<Self, String> {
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
            phone: cfg!(target_os = "ios"),
            insets: Insets::default(),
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
        self.onboarding.launch(&self.settings);
    }

    pub fn open_onboarding(&mut self, step: Option<&str>, modal: Option<&str>) {
        let s = step.and_then(onboarding::Step::from_str).unwrap_or(onboarding::Step::Splash);
        let m = modal.and_then(onboarding::PhoneModal::from_str).unwrap_or(onboarding::PhoneModal::Closed);
        self.onboarding.launch_at(s, m, &self.settings);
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
            self.onboarding.launch(&self.settings);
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

    fn tick_theme(&mut self, ui: &mut Ui, time: f32) {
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
        if settings_prefs::cover_accent_enabled(&self.settings) && mode != "monochrome" {
            if let Some(url) = self.current.as_ref().map(|s| s.thumbnail.as_str()).filter(|u| !u.is_empty()) {
                if let Some(cover) = self.images.theme(url) {
                    desired = desired.with_cover_accent(cover);
                }
            }
        }
        let anim = settings_prefs::animations_enabled(&self.settings);
        if !self.theme.initialized {
            self.theme.initialized = true;
            self.theme.from = desired;
            self.theme.current = desired;
            self.theme.target = desired;
            self.theme.anim_dur = 0.0;
        } else if desired != self.theme.target {
            self.theme.from = self.theme.current;
            self.theme.target = desired;
            self.theme.anim_start = time;
            self.theme.anim_dur = if anim { 0.45 } else { 0.0 };
        }
        if self.theme.anim_dur > 0.0 {
            let raw = ((time - self.theme.anim_start) / self.theme.anim_dur).clamp(0.0, 1.0);
            let t = Curve::Ease.at(raw);
            self.theme.current = self.theme.from.lerp(self.theme.target, t);
            if raw < 1.0 {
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

    pub fn open_mini_player(&mut self) {
        if self.phone || self.mini_open {
            return;
        }
        let (width, height) = mini_player::clamp_size(self.mini_last_size.0, self.mini_last_size.1);
        self.mini_volume_at = 0.0;
        self.window_request = Some(WindowRequest::OpenMiniPlayer {
            width: width.round() as u32,
            height: height.round() as u32,
            pinned: self.mini_pinned,
        });
    }

    pub fn close_mini_player(&mut self, focus_main: bool) {
        if !self.mini_open {
            return;
        }
        self.mini_volume_at = 0.0;
        settings_prefs::set_mini_player_size(&mut self.settings, self.mini_last_size.0, self.mini_last_size.1);
        self.backend.update_settings(self.settings.clone());
        self.window_request = Some(WindowRequest::CloseMiniPlayer { focus_main });
    }

    pub fn on_mini_closed(&mut self) {
        self.mini_open = false;
        self.mini_volume_at = 0.0;
        settings_prefs::set_mini_player_size(&mut self.settings, self.mini_last_size.0, self.mini_last_size.1);
        self.backend.update_settings(self.settings.clone());
    }

    pub fn toggle_mini_player(&mut self, focus_main: bool) {
        if self.mini_open {
            self.close_mini_player(focus_main);
        } else {
            self.open_mini_player();
        }
    }

    pub fn toggle_mini_pin(&mut self) {
        self.mini_pinned = !self.mini_pinned;
        settings_prefs::set_mini_player_pinned(&mut self.settings, self.mini_pinned);
        self.backend.update_settings(self.settings.clone());
        self.window_request = Some(WindowRequest::SetMiniPinned(self.mini_pinned));
        if self.wayland && self.mini_pinned {
            self.toast("Wayland: pin 'Natki Mini' via your compositor rules.".into());
        }
    }

    pub fn toggle_mini_shape(&mut self, cur_w: f32, cur_h: f32) {
        let cur = mini_player::clamp_size(cur_w, cur_h);
        let (next_w, next_h) = if mini_player::is_square(cur.0, cur.1) {
            self.mini_last_square_size = cur;
            self.mini_queue_open = false;
            self.mini_last_bar_size
        } else {
            self.mini_last_bar_size = cur;
            self.mini_last_square_size
        };
        let target = mini_player::clamp_size(next_w, next_h);
        self.mini_last_size = target;
        settings_prefs::set_mini_player_size(&mut self.settings, target.0, target.1);
        self.backend.update_settings(self.settings.clone());
        self.window_request = Some(WindowRequest::ResizeMiniPlayer {
            width: target.0.round() as u32,
            height: target.1.round() as u32,
        });
    }

    pub fn toggle_mini_lyrics(&mut self, cur_w: f32, cur_h: f32) {
        self.mini_lyrics_open = !self.mini_lyrics_open;
        if self.mini_lyrics_open {
            self.mini_queue_open = false;
            self.mini_last_tab = mini_player::MiniTab::Lyrics;
        }
        settings_prefs::set_mini_player_lyrics(&mut self.settings, self.mini_lyrics_open);
        if self.mini_lyrics_open && !mini_player::is_square(cur_w, cur_h) {
            self.mini_last_bar_size = mini_player::clamp_size(cur_w, cur_h);
            let target = mini_player::clamp_size(
                self.mini_last_square_size.0.max(settings_prefs::MINI_DEFAULT_SQUARE.0),
                self.mini_last_square_size.1.max(settings_prefs::MINI_DEFAULT_SQUARE.1),
            );
            self.mini_last_size = target;
            settings_prefs::set_mini_player_size(&mut self.settings, target.0, target.1);
            self.window_request = Some(WindowRequest::ResizeMiniPlayer {
                width: target.0.round() as u32,
                height: target.1.round() as u32,
            });
        }
        self.backend.update_settings(self.settings.clone());
    }

    pub fn toggle_mini_queue(&mut self, cur_w: f32, cur_h: f32) {
        self.mini_queue_open = !self.mini_queue_open;
        if self.mini_queue_open {
            self.mini_lyrics_open = false;
            settings_prefs::set_mini_player_lyrics(&mut self.settings, false);
            self.mini_last_tab = mini_player::MiniTab::Queue;
            if !mini_player::is_square(cur_w, cur_h) {
                self.mini_last_bar_size = mini_player::clamp_size(cur_w, cur_h);
                let target = mini_player::clamp_size(
                    self.mini_last_square_size.0.max(settings_prefs::MINI_DEFAULT_SQUARE.0),
                    self.mini_last_square_size.1.max(settings_prefs::MINI_DEFAULT_SQUARE.1),
                );
                self.mini_last_size = target;
                settings_prefs::set_mini_player_size(&mut self.settings, target.0, target.1);
                self.window_request = Some(WindowRequest::ResizeMiniPlayer {
                    width: target.0.round() as u32,
                    height: target.1.round() as u32,
                });
            }
            self.backend.update_settings(self.settings.clone());
        }
    }

    pub fn remember_mini_size(&mut self, w: f32, h: f32) {
        let clamped = mini_player::clamp_size(w, h);
        self.mini_last_size = clamped;
        if mini_player::is_square(clamped.0, clamped.1) {
            self.mini_last_square_size = clamped;
        } else {
            self.mini_last_bar_size = clamped;
        }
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

    // takes in whatever the backend finished since the last frame, capping gpu texture uploads per frame when max_uploads is above 0
    pub fn pump(&mut self, gpu: &Gpu, renderer: &mut Renderer) {
        self.pump_budget(gpu, renderer, 6);
    }

    pub fn pump_all(&mut self, gpu: &Gpu, renderer: &mut Renderer) {
        self.pump_budget(gpu, renderer, usize::MAX);
    }

    fn pump_budget(&mut self, gpu: &Gpu, renderer: &mut Renderer, max_uploads: usize) {
        for id in self.retired_images.drain(..) {
            renderer.remove_image(id);
        }
        self.onboarding.sync_resources(gpu, renderer);
        self.profiles.sync_resources(gpu, renderer, &self.settings);
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        self.poll_mpris();
        #[cfg(any(target_os = "linux", windows))]
        self.poll_tray();
        #[cfg(target_os = "windows")]
        self.poll_smtc();
        // compile the full player's warp and lyrics bloom shaders only once they're actually needed
        if self.warp.is_none() && (self.full_open || self.full_progress.is_some()) {
            if let Ok(shader) = renderer.shader(gpu, include_str!("../shaders/warp.agsl")) {
                self.warp = Some(shader);
            }
        }
        if self.lyrics_bloom.is_none()
            && (self.full_open || self.full_progress.is_some() || self.pane == Some(PaneTab::Lyrics) || (self.mini_open && self.mini_lyrics_open))
        {
            if let Ok(shader) = renderer.shader(gpu, include_str!("../shaders/lyrics_bloom.agsl")) {
                self.lyrics_bloom = Some(shader);
            }
        }
        let mut replies: Vec<Reply> = std::mem::take(&mut self.deferred);
        replies.extend(self.backend.replies());
        for reply in replies {
            match reply {
                Reply::Canvas { song_id, clip } => {
                    if self.current.as_ref().is_some_and(|s| s.id == song_id) && settings_prefs::animated_covers_enabled(&self.settings) {
                        if let Some(old) = self.canvas.take() {
                            old.dispose(renderer);
                            self.canvas_image = None;
                            self.canvas_bg = None;
                        }
                        if let Some(path) = clip {
                            let hq = settings_prefs::canvas_high_quality(&self.settings);
                            self.canvas = Some(crate::canvas::CanvasPlayer::start(song_id, path, hq, self.wake.clone()));
                        }
                    }
                }
                Reply::CollectionCanvas { key, clip } => {
                    let matches_route = self.route.as_ref().is_some_and(|p| format!("{:?}", p.opened.id) == key);
                    if matches_route && settings_prefs::animated_covers_enabled(&self.settings) {
                        if let Some(old) = self.col_canvas.take() {
                            old.dispose(renderer);
                            self.col_canvas_image = None;
                        }
                        if let Some(path) = clip {
                            let hq = settings_prefs::canvas_high_quality(&self.settings);
                            self.col_canvas = Some(crate::canvas::CanvasPlayer::start(key, path, hq, self.wake.clone()));
                        }
                    }
                }
                Reply::ArtistClip { id, clip } => {
                    if self.artist.as_ref().is_some_and(|a| a.id == id) && settings_prefs::animated_covers_enabled(&self.settings) {
                        if let Some(old) = self.artist_canvas.take() {
                            old.dispose(renderer);
                        }
                        self.artist_canvas_image = None;
                        if let Some(path) = clip {
                            let (bw, bh) = if settings_prefs::canvas_high_quality(&self.settings) { crate::canvas::BANNER_HQ } else { crate::canvas::BANNER_LQ };
                            self.artist_canvas = Some(crate::canvas::CanvasPlayer::start_sized(id, path, bw, bh, self.wake.clone()));
                        }
                    }
                }
                Reply::VideoStream { song_id, stream } => {
                    if self.current.as_ref().is_some_and(|s| s.id == song_id) && settings_prefs::yt_video_enabled(&self.settings) {
                        if let Some(old) = self.yt_video.take() {
                            old.dispose(renderer);
                            self.yt_video_image = None;
                        }
                        self.yt_ambient.reset();
                        if let Some(info) = stream {
                            let hq = settings_prefs::canvas_high_quality(&self.settings);
                            self.yt_video = Some(crate::video::YoutubeVideoPlayer::start(
                                song_id,
                                info,
                                hq,
                                self.position(),
                                !self.playing(),
                                self.wake.clone(),
                            ));
                        }
                    }
                }
                other => self.take_reply(other),
            }
        }
        // the artist's banner moves only while their page and hero are on screen
        let artist_showing = !self.main_hidden
            && settings_prefs::animated_covers_enabled(&self.settings)
            && self.artist.as_ref().is_some_and(|a| self.artist_canvas.as_ref().is_some_and(|c| c.song_id() == a.id));
        if !artist_showing {
            if let Some(old) = self.artist_canvas.take() {
                old.dispose(renderer);
                self.artist_canvas_image = None;
            }
        } else if let Some(c) = self.artist_canvas.as_mut() {
            let visible = !self.hidden && !self.restricted && !self.full_open && self.route.is_none() && self.artist_banner_visible;
            c.set_visible(visible);
            if visible {
                self.artist_canvas_image = c.upload(gpu, renderer);
            }
        }
        let mut uploaded = 0;
        while uploaded < max_uploads {
            let Some((key, pixels)) = self.pending_images.pop_front() else { break };
            self.images.accept(gpu, renderer, key, pixels);
            uploaded += 1;
        }
        // manage synced youtube music video playback and edge color adaptation when enabled in the player menu
        let yt_pos = self.position();
        let yt_paused = !self.playing();
        let want_yt = !self.main_hidden
            && settings_prefs::yt_video_enabled(&self.settings)
            && self.current.as_ref().is_some_and(|s| self.yt_video.as_ref().is_some_and(|v| v.song_id() == s.id));
        if !want_yt {
            if let Some(old) = self.yt_video.take() {
                old.dispose(renderer);
                self.yt_video_image = None;
                self.yt_ambient.reset();
            }
        } else if let Some(yt) = self.yt_video.as_mut() {
            let showing = (self.full_open || self.full_progress.is_some()) && !self.hidden && !self.restricted;
            yt.sync_clock(yt_pos, yt_paused);
            yt.set_visible(showing);
            if showing {
                self.yt_video_image = yt.upload(gpu, renderer);
                if let Some(edges) = yt.take_edges() {
                    self.yt_ambient.follow(edges, self.clock_at);
                }
            }
        }
        // stop animated cover if disabled or song changed, otherwise upload its newest decoded frame in place
        let want_canvas = !self.main_hidden
            && settings_prefs::animated_covers_enabled(&self.settings)
            && self.current.as_ref().is_some_and(|s| self.canvas.as_ref().is_some_and(|c| c.song_id() == s.id));
        if !want_canvas {
            if let Some(old) = self.canvas.take() {
                old.dispose(renderer);
                self.canvas_image = None;
                self.canvas_bg = None;
            }
        } else if let Some(canvas) = self.canvas.as_mut() {
            // rest the animated cover while a youtube video is actively drawing frames over it
            let showing = (self.full_open || self.full_progress.is_some()) && !self.hidden && !self.restricted && self.yt_video_image.is_none();
            let behind = settings_prefs::canvas_background_enabled(&self.settings);
            canvas.set_visible(showing);
            canvas.set_background(showing && behind);
            if showing {
                self.canvas_image = canvas.upload(gpu, renderer);
                self.canvas_bg = if behind { canvas.upload_bg(gpu, renderer) } else { None };
            }
        }
        // manage the album/playlist page's animated canvas lifecycle (auto-stops when leaving the page)
        let want_col_canvas = !self.main_hidden
            && settings_prefs::animated_covers_enabled(&self.settings)
            && !self.full_open
            && self.route.as_ref().is_some_and(|r| self.col_canvas.as_ref().is_some_and(|c| c.song_id() == format!("{:?}", r.opened.id)));
        if !want_col_canvas {
            if let Some(old) = self.col_canvas.take() {
                old.dispose(renderer);
                self.col_canvas_image = None;
            }
        } else if let Some(c) = self.col_canvas.as_mut() {
            let visible = !self.hidden && !self.restricted;
            c.set_visible(visible);
            if visible {
                self.col_canvas_image = c.upload(gpu, renderer);
            }
        }
        self.take_side_replies();
        self.pump_mcp();
    }

    // one answer from the backend that doesn't need the gpu, the ones that do wait for the next drawn frame
    fn take_reply(&mut self, reply: Reply) {
        match reply {
            Reply::Home(Ok(page)) => {
                self.home.set_feed(Feed::Ready(page));
                // asked for once the feed is in, so the settings are known by then
                self.backend.recommend(self.settings.hide_explicit);
            }
            Reply::Recommended(kind, rows) => self.home.set_recommended(kind, rows),
            Reply::ArtistVideos { live, music } => self.home.set_artist_videos(live, music),
            Reply::Home(Err(e)) => {
                eprintln!("home feed failed: {e}");
                self.home.set_feed(Feed::Failed);
            }
            Reply::Image { key, pixels } => {
                // drop decoded bitmaps that land while hidden and clear their Loading slot so covers re-fetch cleanly
                if self.hidden {
                    self.images.cancel_loading(&key);
                } else {
                    const MAX_PENDING_IMAGES: usize = 256;
                    while self.pending_images.len() >= MAX_PENDING_IMAGES {
                        if let Some((evicted_key, _)) = self.pending_images.pop_front() {
                            self.images.cancel_loading(&evicted_key);
                        }
                    }
                    self.pending_images.push_back((key, pixels));
                }
            }
            Reply::Lyrics { song_id, lyrics, picked } => {
                self.lyrics_url_busy = false;
                if self.current.as_ref().is_some_and(|s| s.id == song_id) {
                    self.lyrics = lyrics.map_or(LyricsState::Missing, LyricsState::Found);
                    self.lyrics_source = picked;
                    // auto-sync lyrics offset once per Music Video when offset is still 0
                    if settings_prefs::sync_lyrics_to_video(&self.settings) && self.song_lyrics_offset_ms() == 0 {
                        let is_mv = self.current.as_ref().is_some_and(|s| {
                            s.music_video_type.as_deref().is_some_and(|t| {
                                matches!(t, "MUSIC_VIDEO_TYPE_OMV" | "MUSIC_VIDEO_TYPE_UGC" | "MUSIC_VIDEO_TYPE_OFFICIAL_SOURCE_MUSIC")
                            })
                        }) || self.song_edits.get(&song_id).and_then(|e| e.video_id.as_ref()).is_some();
                        if is_mv {
                            if let LyricsState::Found(ref l) = self.lyrics {
                                if l.is_synced && self.mv_synced_songs.insert(song_id.clone()) {
                                    if let Some(src) = self.player.current_source() {
                                        self.lyrics_auto_sync = Some((song_id.clone(), lyrics_menu::AutoSyncState::Running));
                                        self.backend.auto_sync_lyrics(song_id, src, l.lines.clone(), false);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            Reply::LyricsSynced => {
                if self.lyrics_source.is_none() {
                    if let Some(song) = self.current.clone() {
                        self.backend.lyrics(song, crate::backend::LyricsPick::Usual);
                    }
                }
            }
            Reply::LyricsScan { song_id, found, module_found, recovered } => {
                self.lyrics_scanning = false;
                let same_song = self.current.as_ref().is_some_and(|s| s.id == song_id);
                self.lyrics_found = Some((song_id, found, module_found));
                // If Automatic previously came up empty (e.g. transient network hiccup), display what the scan just found.
                if same_song && self.lyrics_source.is_none() && matches!(self.lyrics, LyricsState::Missing) {
                    if let Some(lyrics) = recovered {
                        self.lyrics = LyricsState::Found(lyrics);
                    }
                }
            }
            Reply::EqImported(res) | Reply::AutoEqPreset(res) => match res {
                Ok(eq) => settings_audiolab::apply_parametric_eq(self, eq),
                Err(msg) => self.toast(msg),
            },
            Reply::AutoEqIndex(res) => {
                self.settings_ui.autoeq_loading = false;
                match res {
                    Ok(models) => self.settings_ui.autoeq_models = Some(models),
                    Err(msg) => self.toast(msg),
                }
            }
            Reply::AudioAnalyzed { song_id, result } => {
                let state = match result {
                    Ok(report) => song_details::AnalysisState::Done(report),
                    Err(msg) => song_details::AnalysisState::Error(msg),
                };
                self.audio_analysis = Some((song_id, state));
            }
            Reply::LyricsAutoSynced { song_id, manual, result } => match result {
                Ok(res) => {
                    if !manual && (!res.sure || res.offset_ms.abs() < 120) {
                        if self.lyrics_auto_sync.as_ref().is_some_and(|(sid, _)| sid == &song_id) {
                            self.lyrics_auto_sync = None;
                        }
                    } else {
                        let off = res.offset_ms;
                        let prev = self.lyrics_offsets.get(&song_id).copied().unwrap_or(0);
                        self.prev_lyrics_offset = Some((song_id.clone(), prev));
                        self.lyrics_auto_sync = Some((song_id.clone(), lyrics_menu::AutoSyncState::Done(res.clone())));
                        self.lyrics_offsets.insert(song_id.clone(), off);
                        self.backend.set_lyrics_offset(song_id, off);
                        let drift_note = match res.drift_ms {
                            Some(d) => format!(" · drift {:+.0}ms", d),
                            None => String::new(),
                        };
                        let tag = if res.sure { "Auto-synced:" } else { "Estimated offset:" };
                        self.toast(format!("{tag} {:+.2}s ({}% confidence{drift_note})", off as f32 / 1000.0, (res.confidence * 100.0).round() as i32));
                    }
                }
                Err(msg) => {
                    if manual {
                        self.lyrics_auto_sync = Some((song_id, lyrics_menu::AutoSyncState::Error));
                        self.toast(msg);
                    } else if self.lyrics_auto_sync.as_ref().is_some_and(|(sid, _)| sid == &song_id) {
                        self.lyrics_auto_sync = None;
                    }
                }
            },
            Reply::PickedCoverImage { song_id, path } => {
                if self.song_edit_ui.song_id.as_deref() == Some(song_id.as_str()) {
                    self.song_edit_ui.cover = path.to_string_lossy().into_owned();
                }
            }
            Reply::Stream { song_id, result } => self.accept_stream(song_id, result),
            Reply::StreamUpgraded { song_id, playable, lag_ms, level_db } => {
                if self.current.as_ref().is_some_and(|s| s.id == song_id) {
                    let base = crate::audio::track_gain(
                        self.settings.normalize_volume,
                        playable.loudness_db,
                        playable.replay_gain,
                        settings_prefs::replay_gain_mode(&self.settings),
                    );
                    let gain = base * 10f32.powf((-level_db).clamp(-6.0, 6.0) / 20.0);
                    let duration = playable
                        .duration
                        .or_else(|| self.current.as_ref().and_then(|s| s.duration).map(|d| d as f64))
                        .unwrap_or(0.0);
                    let codec = playable.meta.codec.clone();
                    self.player.hot_swap(playable.buffer, gain, lag_ms as f64 / 1000.0, duration);
                    self.stream_meta = Some(playable.meta);
                    let msg = if lag_ms != 0 {
                        format!("Upgraded to {codec} ({lag_ms:+}ms aligned).")
                    } else {
                        format!("Upgraded to {codec}.")
                    };
                    self.toast(msg);
                } else {
                    playable.buffer.abandon();
                }
            }
            Reply::Next { song_id, result } => self.accept_next(song_id, result),
            Reply::More { seed, result } => self.accept_more(seed, result),
            Reply::Collection { id, result } => {
                sheet::collection_arrived(self, &id, result.as_ref().ok().map(|c| c.songs.clone()));
                if let Some(page) = self.route.as_mut().filter(|p| p.opened.id == id) {
                    if let Ok(col_data) = &result {
                        if settings_prefs::animated_covers_enabled(&self.settings) {
                            let key = format!("{:?}", id);
                            let is_album = matches!(id, CollectionId::Album(_));
                            let first = col_data.songs.first().cloned();
                            let hq = settings_prefs::canvas_high_quality(&self.settings);
                            self.backend.collection_canvas(key, col_data.title.clone(), col_data.subtitle.clone(), is_album, first, hq);
                        }
                    }
                    page.loaded = Some(result);
                }
            }
            Reply::Settings(s) => {
                let was_yt = settings_prefs::yt_video_enabled(&self.settings);
                let was_canvas = settings_prefs::animated_covers_enabled(&self.settings);
                let was_hq = settings_prefs::canvas_high_quality(&self.settings);
                self.settings = s.clone();
                self.settings_ui.devices.device_name_synced = false;
                self.onboarding.sync_profile_from_settings(&s);
                self.apply_settings();
                self.refresh_greeting();
                self.settings_loaded = true;
                self.maybe_auto_launch_onboarding();
                self.maybe_auto_launch_tour();
                // if a controlling phone toggled video or cover quality remotely, start or refresh the stream right away
                let now_yt = settings_prefs::yt_video_enabled(&self.settings);
                let now_canvas = settings_prefs::animated_covers_enabled(&self.settings);
                let now_hq = settings_prefs::canvas_high_quality(&self.settings);
                if let Some(song) = self.current.clone() {
                    if now_yt && (!was_yt || now_hq != was_hq) {
                        self.maybe_request_yt_video(now_hq != was_hq || !was_yt);
                    }
                    if now_canvas && (!was_canvas || now_hq != was_hq) {
                        self.backend.canvas(song, now_hq);
                    }
                }
                #[cfg(target_os = "linux")]
                self.sync_top_bar_pref_once();
                self.maybe_check_update();
            }
            Reply::Storage(stats) => self.storage = stats,
            Reply::LibraryDoctor(report) => {
                self.settings_ui.doctor_busy = false;
                self.settings_ui.doctor_report = Some(report);
            }
            Reply::LibraryDoctorFixed(report) => {
                self.settings_ui.doctor_busy = false;
                let fixed = report.total_issues();
                self.settings_ui.doctor_report = Some(natki_core::library::LibraryDoctorReport::default());
                if fixed > 0 {
                    self.toast(format!("Cleaned {fixed} library issues."));
                } else {
                    self.toast("Library is already clean.".into());
                }
            }
            Reply::BackupExportReady(summary) => self.backup_ui.open_export(summary),
            Reply::BackupImportReady(res) => match res {
                Ok(preview) => self.backup_ui.open_import(preview),
                Err(err) => self.toast(err),
            },
            Reply::BackupFinished { is_import, result } => {
                self.backup_ui.set_busy(false);
                match result {
                    Ok(msg) => {
                        if !msg.is_empty() {
                            self.backup_ui.close();
                            self.toast(msg);
                            if is_import {
                                self.apply_settings();
                            }
                        }
                    }
                    Err(err) => self.toast(err),
                }
            }
            Reply::AutoBackups(list) => self.backup_ui.auto_backups = list,
            Reply::Session(session) => self.restore_session(session),
            Reply::LocalTracks { tracks, scanning } => {
                self.home.set_local_tracks(&tracks);
                self.local.accept(tracks, scanning);
            }
            Reply::Remote(rem) => match rem {
                crate::backend::RemoteReply::List(list) => {
                    self.settings_ui.media_servers.loaded = true;
                    self.settings_ui.media_servers.accounts = list.clone();
                    self.library.set_remote_accounts(list);
                }
                crate::backend::RemoteReply::Saved(res) => {
                    self.settings_ui.media_servers.saving = false;
                    match res {
                        Ok(_) => {
                            self.settings_ui.media_servers.close_form();
                            self.toast("Server saved.".into());
                        }
                        Err(err) => self.toast(err),
                    }
                }
                crate::backend::RemoteReply::Removed(res) => match res {
                    Ok(_) => {
                        self.settings_ui.media_servers.close_form();
                        self.toast("Server removed.".into());
                    }
                    Err(err) => self.toast(err),
                },
                crate::backend::RemoteReply::Tested(res) => {
                    self.settings_ui.media_servers.testing = false;
                    self.settings_ui.media_servers.test_result = Some(res);
                }
                crate::backend::RemoteReply::Browsed { account_id, query, result } => {
                    self.library.accept_remote_browse(account_id, query, result);
                }
                crate::backend::RemoteReply::PlexPinStarted(res) => match res {
                    Ok(pin) => {
                        self.settings_ui.media_servers.plex_pin = Some(pin);
                        self.settings_ui.media_servers.plex_signing_in = true;
                        self.settings_ui.media_servers.plex_error = None;
                        self.toast("Browser opened for Plex sign-in.".into());
                    }
                    Err(err) => {
                        self.settings_ui.media_servers.plex_signing_in = false;
                        self.settings_ui.media_servers.plex_pin = None;
                        self.settings_ui.media_servers.plex_error = Some(err.clone());
                        self.toast(err);
                    }
                },
                crate::backend::RemoteReply::PlexPinAuthorized(res) => {
                    self.settings_ui.media_servers.plex_signing_in = false;
                    self.settings_ui.media_servers.plex_pin = None;
                    match res {
                        Ok(poll) => {
                            if let Some(tok) = poll.token {
                                self.settings_ui.media_servers.access_token = tok;
                                self.settings_ui.media_servers.auth_mode = settings_sources::AuthMode::ApiKey;
                            }
                            self.settings_ui.media_servers.plex_servers = poll.servers.clone();
                            if self.settings_ui.media_servers.base_url.trim().is_empty() {
                                if let Some(first) = poll.servers.first() {
                                    self.settings_ui.media_servers.base_url = first.base_url.clone();
                                    if self.settings_ui.media_servers.name.trim().is_empty() {
                                        self.settings_ui.media_servers.name = first.name.clone();
                                    }
                                }
                            }
                            self.toast("Plex account connected.".into());
                        }
                        Err(err) => {
                            self.settings_ui.media_servers.plex_error = Some(err.clone());
                            self.toast(err);
                        }
                    }
                }
                crate::backend::RemoteReply::DlnaDiscovered(found) => {
                    self.settings_ui.media_servers.dlna_scanning = false;
                    self.settings_ui.media_servers.dlna_scanned = true;
                    self.settings_ui.media_servers.dlna_found = found;
                }
            },
            Reply::Offline(news) => match news {
                crate::backend::OfflineNews::Snapshot(snap) => {
                    use natki_core::offline::{DownloadOrigin, OfflineStatus};
                    self.offline_dir = snap.downloads_dir;
                    self.offline_ids = snap.entries.iter().filter(|e| e.status == OfflineStatus::Ready).map(|e| e.song.id.clone()).collect();
                    self.smart_offline_ids = snap
                        .entries
                        .iter()
                        .filter(|e| e.status == OfflineStatus::Ready && e.origin == DownloadOrigin::Smart)
                        .map(|e| e.song.id.clone())
                        .collect();
                    self.offline_broken = snap.entries.iter().filter(|e| e.status == OfflineStatus::Broken).map(|e| e.song.id.clone()).collect();
                    for id in &self.offline_ids {
                        self.offline_active.remove(id);
                    }
                    let songs: Vec<SongItem> = snap.entries.into_iter().filter(|e| e.status == OfflineStatus::Ready).map(|e| e.song).collect();
                    self.home.set_offline_songs(songs.clone(), self.smart_offline_ids.clone());
                    self.library.set_offline_songs(songs, self.smart_offline_ids.clone());
                    self.images.clear_failed();
                }
                crate::backend::OfflineNews::Queued { song_id, title, artist } => {
                    self.offline_active.entry(song_id.clone()).or_insert(0.0);
                    self.download_bar.on_queued(song_id, title, artist);
                }
                crate::backend::OfflineNews::Progress { song_id, fraction, downloaded_bytes, total_bytes } => {
                    self.offline_active.insert(song_id.clone(), fraction);
                    self.download_bar.on_progress(&song_id, fraction, downloaded_bytes, total_bytes);
                }
                crate::backend::OfflineNews::Finished { song_id, ok, message } => {
                    self.offline_active.remove(&song_id);
                    self.download_bar.on_finished(&song_id, ok);
                    if let Some(msg) = message {
                        self.toast(msg);
                    }
                }
                crate::backend::OfflineNews::Halted { cancelled_ids, message } => {
                    for id in &cancelled_ids {
                        self.offline_active.remove(id);
                    }
                    self.download_bar.on_halted(&cancelled_ids);
                    self.toast(message);
                }
            },
            Reply::Outputs(list) => self.accept_outputs(list),
            Reply::PickedPicture(path) => self.playlist_form.picked(path),
            Reply::Toast(msg) => {
                self.lyrics_url_busy = false;
                self.modules.adding = false;
                self.toast(msg);
            }
            Reply::Integration(news) => settings_integrations::accept(self, news),
            Reply::Spotify(news) => settings_integrations::accept_spotify(self, news),
            Reply::AppleMusic(news) => settings_integrations::accept_apple_music(self, news),
            Reply::YouTubeMusic(news) => settings_integrations::accept_ytmusic(self, news),
            Reply::ProxyTested(res) => {
                self.settings_ui.proxy_testing = false;
                self.settings_ui.proxy_status = Some(res);
            }
            Reply::PoTokenTested(res) => {
                self.settings_ui.potoken_testing = false;
                self.settings_ui.potoken_status = Some(res);
            }
            Reply::Update(news) => self.accept_update(news),
            Reply::Profiles(news) => self.accept_profiles(news),
            Reply::Modules(list) => {
                let sig = |items: &[natki_core::modules::Module]| -> Vec<(String, std::collections::BTreeMap<String, String>)> {
                    items
                        .iter()
                        .filter(|m| m.enabled && m.has_lyrics())
                        .map(|m| (m.id.clone(), m.values.clone()))
                        .collect()
                };
                let was_loaded = self.modules.loaded;
                let prev_sig = sig(&self.modules.list);
                let next_sig = sig(&list);
                self.modules.adding = false;
                self.modules.loaded = true;
                self.modules.list = list;
                if was_loaded && prev_sig != next_sig {
                    self.lyrics_found = None;
                    let picked_gone = matches!(&self.lyrics_source, Some(LyricsSource::Module(id)) if !next_sig.iter().any(|(mid, _)| mid == id));
                    if self.lyrics_source.is_none() || picked_gone {
                        if let Some(song) = self.current.clone() {
                            self.lyrics = LyricsState::Finding;
                            self.lyrics_source = None;
                            self.backend.lyrics(song, crate::backend::LyricsPick::Auto);
                        }
                    }
                }
            }
            Reply::McpStatus(status) => {
                self.mcp_status = status;
            }
            Reply::Search { query, filter, result } => self.search.accept(query, filter, result),
            Reply::SearchMore { query, filter, result } => self.search.accept_more(query, filter, result),
            Reply::SearchSuggestions { query, suggestions } => self.search.accept_suggestions(query, suggestions),
            Reply::Moods(result) => self.search.moods = Some(result),
            Reply::Category { browse_id, result } => self.search.accept_category(browse_id, result),
            Reply::MoodCovers { browse_id, params, covers } => self.search.accept_mood_covers(browse_id, params, covers),
            Reply::Artist { id, result } => {
                sheet::artist_arrived(self, &id, result.as_ref().ok().map(|d| crate::pages::artist::artist_songs(&d.page)));
                if let Ok(data) = &result {
                    if self.library.snapshot().is_some_and(|s| s.is_artist_followed(&id)) {
                        self.backend.playlist(PlaylistEdit::RefreshFollowedArtist {
                            id: id.clone(),
                            name: Some(data.page.artist.title.clone()),
                            thumbnail: data.page.artist.thumbnail.clone(),
                            subscribers: data.page.subscribers.clone(),
                            latest_release: data.page.latest_release().cloned(),
                        });
                    }
                }
                if let Some(view) = self.artist.as_mut().filter(|a| a.id == id) {
                    if let Ok(data) = &result {
                        view.name = data.page.artist.title.clone();
                    }
                    view.loaded = Some(result);
                    let already_playing = self.artist_canvas.as_ref().is_some_and(|c| c.song_id() == id);
                    if !already_playing {
                        if let (Some(url), true) = (view.video().map(str::to_string), settings_prefs::animated_covers_enabled(&self.settings)) {
                            self.backend.artist_clip(&id, &url, settings_prefs::canvas_high_quality(&self.settings));
                        }
                    }
                }
            }
            Reply::ArtistEditorial { id, apple } => {
                if let Some(view) = self.artist.as_mut().filter(|a| a.id == id) {
                    if apple.is_some() {
                        view.apple = apple;
                    }
                    let already_playing = self.artist_canvas.as_ref().is_some_and(|c| c.song_id() == id);
                    if !already_playing {
                        if let (Some(url), true) = (view.video().map(str::to_string), settings_prefs::animated_covers_enabled(&self.settings)) {
                            self.backend.artist_clip(&id, &url, settings_prefs::canvas_high_quality(&self.settings));
                        }
                    }
                }
            }
            Reply::ReleaseCheckBusy(busy) => self.release_check_busy = busy,
            Reply::SongAbout { song_id, about } => self.song_about.accept(&song_id, about),
            gpu @ (Reply::Canvas { .. } | Reply::CollectionCanvas { .. } | Reply::ArtistClip { .. } | Reply::VideoStream { .. }) => {
                // keep only the newest pending gpu reply of each kind while hidden
                self.deferred.retain(|prev| std::mem::discriminant(prev) != std::mem::discriminant(&gpu));
                self.deferred.push(gpu);
            }
        }
    }

    // the library and Natki Link come on channels of their own
    pub(crate) fn apply_song_tuning(&mut self) {
        let tuning = self
            .current
            .as_ref()
            .and_then(|s| self.song_tunings.get(&s.id))
            .cloned()
            .unwrap_or_default();
        self.player.set_tempo_pitch(tuning.speed, tuning.pitch_semitones);
        self.player.set_eq(settings_prefs::build_eq_settings_for(
            &self.settings,
            tuning.eq_preset_id.as_deref(),
        ));
    }

    pub(crate) fn set_song_tuning(&mut self, song_id: String, tuning: Option<natki_core::library::SongTuning>) {
        let normalized = tuning.map(natki_core::library::SongTuning::clamped).filter(|t| !t.is_default());
        match &normalized {
            Some(t) => {
                self.song_tunings.insert(song_id.clone(), t.clone());
            }
            None => {
                self.song_tunings.remove(&song_id);
            }
        }
        self.backend.set_song_tuning(song_id.clone(), normalized);
        if self.current.as_ref().is_some_and(|s| s.id == song_id) {
            self.apply_song_tuning();
        }
    }

    pub(crate) fn set_song_edit(&mut self, song_id: String, edit: Option<natki_core::library::SongEdit>) {
        let normalized = edit.map(natki_core::library::SongEdit::normalized).filter(|e| !e.is_empty());
        match &normalized {
            Some(e) => {
                self.song_edits.insert(song_id.clone(), e.clone());
                if let Some(ref mut cur) = self.current {
                    if cur.id == song_id {
                        e.apply_to(cur);
                    }
                }
                for q in &mut self.queue {
                    if q.id == song_id {
                        e.apply_to(q);
                    }
                }
            }
            None => {
                self.song_edits.remove(&song_id);
            }
        }
        self.backend.set_song_edit(song_id.clone(), normalized);
        if self.current.as_ref().is_some_and(|s| s.id == song_id) {
            self.yt_video_asked = None;
            self.yt_video = None;
            self.yt_video_image = None;
            self.maybe_request_yt_video(true);
        }
    }

    fn take_side_replies(&mut self) {
        let library: Vec<LibraryReply> = self.backend.library_replies().collect();
        for reply in library {
            match reply {
                LibraryReply::Snapshot(snapshot) => {
                    self.liked_ids = snapshot.liked_ids.iter().cloned().collect();
                    self.lyrics_offsets = snapshot.lyrics_offsets.clone();
                    self.song_tunings = snapshot.song_tunings.clone();
                    self.song_edits = snapshot.song_edits.clone();
                    self.ai_artists = snapshot.ai_artists.clone();
                    self.home.set_ai_filter(settings_prefs::ai_filter_enabled(&self.settings), self.ai_artists.clone());
                    if let Some(ref mut cur) = self.current {
                        if let Some(edit) = self.song_edits.get(&cur.id) {
                            edit.apply_to(cur);
                        }
                    }
                    for q in &mut self.queue {
                        if let Some(edit) = self.song_edits.get(&q.id) {
                            edit.apply_to(q);
                        }
                    }
                    self.apply_song_tuning();
                    // cross-view sync: refresh an already-open local playlist or Liked Songs page when the library changes
                    if let Some(CollectionId::Playlist(pid)) = self.route.as_ref().map(|r| &r.opened.id) {
                        if pid == crate::backend::LOCAL_LIKED_ID || snapshot.playlists.iter().any(|p| p.id == *pid) {
                            self.backend.collection(CollectionId::Playlist(pid.clone()));
                        }
                    }
                    self.home.set_library(snapshot.clone());
                    self.library_empty = Some(snapshot.liked_songs.is_empty() && snapshot.playlists.is_empty() && snapshot.recent_songs.is_empty() && snapshot.saved_collections.is_empty());
                    self.library.accept(snapshot);
                    self.maybe_auto_launch_onboarding();
                    self.maybe_auto_launch_tour();
                }
                LibraryReply::CoverError(message) => self.toast(message),
            }
        }
        let link_events: Vec<LinkReply> = self.backend.link_replies().collect();
        for ev in link_events {
            match ev {
                LinkReply::State(state) => {
                    self.link_state = Some(state);
                    steer::follow(self);
                }
                LinkReply::Command(cmd) => remote::handle_command(self, cmd),
                LinkReply::Toast(msg) | LinkReply::RemoteError(msg) => self.toast(msg),
                LinkReply::PairResult(Ok(dev)) => {
                    self.onboarding.on_paired(dev.id.clone(), &self.backend);
                    self.settings_ui.devices.on_paired(dev.name.clone());
                    self.toast(format!("Paired with {}.", dev.name));
                }
                LinkReply::PairResult(Err(err)) => {
                    self.settings_ui.devices.pair_note = Some((err.clone(), true));
                    self.onboarding.pair_note = Some((err, true));
                }
                LinkReply::PairingResult(Err(err)) => {
                    self.settings_ui.devices.pair_note = Some((err.clone(), true));
                    self.onboarding.pair_note = Some((err, true));
                }
                LinkReply::PairingResult(Ok(_)) => {}
                LinkReply::Paired { id, name } => {
                    // the phone typed the code: leave the code screens, the same as when this computer started it
                    self.onboarding.on_paired(id, &self.backend);
                    if self.settings_ui.devices.is_pairing() {
                        self.backend.link_close_pairing();
                        self.settings_ui.devices.on_paired(if name.is_empty() { "your device".into() } else { name });
                    }
                }
                LinkReply::SyncResult { id, result } => {
                    self.onboarding.on_synced(&id);
                    match result {
                        Ok(msg) if msg.is_empty() => {}
                        // onboarding's first sync may already be running, and saying so there only confuses
                        Err(err) if err.contains("Already syncing") && self.onboarding.active() => {}
                        Ok(msg) | Err(msg) => self.toast(msg),
                    }
                }
            }
        }
    }

    // keeps the music going while the window is hidden, taking the backend's answers and the player's news with nothing drawn
    pub fn background(&mut self, time: f32) {
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        self.poll_mpris();
        #[cfg(any(target_os = "linux", windows))]
        self.poll_tray();
        #[cfg(target_os = "windows")]
        self.poll_smtc();
        let replies: Vec<Reply> = self.backend.replies().collect();
        for reply in replies {
            self.take_reply(reply);
        }
        self.take_side_replies();
        self.pump_mcp();
        self.tick_playback(time);
        self.tick_clock(time);
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        self.sync_mpris();
        #[cfg(any(target_os = "linux", windows))]
        self.sync_tray();
        #[cfg(target_os = "windows")]
        self.sync_smtc();
    }

    // the window was covered, minimised or shown again, and animated covers rest while nobody can see them
    pub fn set_hidden(&mut self, hidden: bool) {
        self.hidden = hidden;
        if hidden {
            self.pause_decoders();
        } else {
            self.images.reset_inflight();
            self.resume_foreground_media();
        }
    }

    pub fn is_hidden(&self) -> bool {
        self.hidden
    }

    pub fn set_main_hidden(&mut self, hidden: bool) {
        self.main_hidden = hidden;
        if hidden {
            self.pause_decoders();
        } else if !self.hidden && !self.restricted {
            self.resume_foreground_media();
        }
    }

    pub fn is_restricted(&self) -> bool {
        self.restricted
    }

    pub fn background_restriction(&self) -> bool {
        settings_prefs::background_restriction_enabled(&self.settings)
    }

    pub fn has_cached_images(&self) -> bool {
        self.images.has_ready() || !self.retired_images.is_empty()
    }

    // sweeps expired cover textures, retired video textures and the idle japanese dictionary
    pub fn sweep_idle(&mut self, renderer: &mut Renderer) -> bool {
        let mut freed = false;
        for id in self.retired_images.drain(..) {
            renderer.remove_image(id);
            freed = true;
        }
        freed |= self.images.sweep(renderer);
        freed |= romanize::sweep_idle();
        freed
    }

    pub fn set_restricted(&mut self, restricted: bool) {
        self.restricted = restricted;
        if restricted {
            self.pause_decoders();
        } else if !self.hidden {
            self.resume_foreground_media();
        }
    }

    // frees cover textures, video buffers and the japanese dictionary when hidden so background ram stays tiny
    pub fn enter_background(&mut self, renderer: &mut Renderer) {
        self.hidden = true;
        self.restricted = true;
        self.release_video_gpu(renderer);
        self.pending_images.clear();
        self.pending_images.shrink_to_fit();
        self.images.trim_background(renderer);
        romanize::unload_dictionary();
    }

    // trims video decoders, offscreen covers and the dictionary while unfocused so the app stays light behind other windows
    pub fn trim_unfocused(&mut self, renderer: &mut Renderer) {
        self.restricted = true;
        self.release_video_gpu(renderer);
        self.images.trim_offscreen(renderer, Duration::from_secs(5));
        romanize::unload_dictionary();
    }

    fn pause_decoders(&self) {
        for canvas in [self.canvas.as_ref(), self.col_canvas.as_ref(), self.artist_canvas.as_ref()].into_iter().flatten() {
            canvas.set_visible(false);
        }
        if let Some(yt) = self.yt_video.as_ref() {
            yt.set_visible(false);
        }
    }

    fn release_video_gpu(&mut self, renderer: &mut Renderer) {
        for id in self.retired_images.drain(..) {
            renderer.remove_image(id);
        }
        if let Some(c) = self.canvas.as_mut() {
            c.release_gpu(renderer);
        }
        if let Some(c) = self.col_canvas.as_mut() {
            c.release_gpu(renderer);
        }
        if let Some(c) = self.artist_canvas.as_mut() {
            c.release_gpu(renderer);
        }
        if let Some(yt) = self.yt_video.as_mut() {
            yt.release_gpu(renderer);
        }
        self.canvas_image = None;
        self.canvas_bg = None;
        self.col_canvas_image = None;
        self.artist_canvas_image = None;
        self.yt_video_image = None;
    }

    // fetches lyrics and animated media skipped while a track changed in the background
    fn resume_foreground_media(&mut self) {
        if !self.bg_media_pending {
            return;
        }
        let Some(song) = self.current.clone() else {
            self.bg_media_pending = false;
            return;
        };
        if matches!(self.lyrics, LyricsState::Nothing) {
            self.lyrics = LyricsState::Finding;
            self.backend.lyrics(song.clone(), crate::backend::LyricsPick::Usual);
        }
        if self.restricted {
            // keep video deferred until the window is focused too
            return;
        }
        self.bg_media_pending = false;
        let hq = settings_prefs::canvas_high_quality(&self.settings);
        if settings_prefs::animated_covers_enabled(&self.settings) && self.canvas.as_ref().is_none_or(|c| c.song_id() != song.id) {
            self.backend.canvas(song.clone(), hq);
        }
        self.maybe_request_yt_video(false);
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

    // whether hidden window ticks are needed at all, only while there's a song or timer to look after
    pub fn needs_background(&self) -> bool {
        self.current.is_some() || self.play.want_now.is_some() || self.pending_transport.is_some() || self.sleep_timer.is_running()
    }

    // how long the event loop can sleep before the next frame, zero for live animations, a timer for slow ticks, none when idle
    pub fn next_wakeup_mini(&self, time: f32) -> Option<Duration> {
        if self.pending_transport.is_some() {
            return Some(Duration::from_millis(8));
        }
        if !self.pending_images.is_empty() || self.buffering() {
            return Some(Duration::ZERO);
        }
        let synced_lyrics = matches!(&self.lyrics, LyricsState::Found(f) if f.is_synced);
        if self.mini_lyrics_open && self.playing() && synced_lyrics {
            return Some(Duration::ZERO);
        }
        let mut soonest: Option<Duration> = None;
        let mut push = |d: Duration| {
            soonest = Some(match soonest {
                Some(cur) => cur.min(d),
                None => d,
            });
        };
        if let Some(left) = mini_player::volume_hud_hide_in(self, time) {
            push(Duration::from_secs_f32(left.max(0.05)));
        }
        if self.playing() {
            push(Duration::from_millis(if self.restricted { 1000 } else { 250 }));
        }
        if self.sleep_timer.is_running() {
            push(Duration::from_millis(500));
        }
        if settings_prefs::theme_mode(&self.settings) == "native" {
            push(Duration::from_secs(2));
        }
        if let Some((_, shown)) = &self.toast {
            match shown {
                Some(since) => {
                    let left = (6.05 - (time - *since)).max(0.0);
                    push(Duration::from_secs_f32(left));
                }
                None => return Some(Duration::ZERO),
            }
        }
        soonest
    }

    pub fn next_wakeup(&self, ui: &Ui, viewport_h: f32, time: f32) -> Option<Duration> {
        if self.pending_transport.is_some() {
            return Some(Duration::from_millis(8));
        }
        if self.restricted {
            // while unfocused with background restriction on, skip decorative animations and tick slowly only when playing
            if self.playing() || self.sleep_timer.is_running() || self.toast.is_some() || self.download_bar.done_at.is_some() {
                return Some(Duration::from_secs(1));
            }
            return None;
        }
        let closing_page = self.route_progress.is_none() && (self.closing_route.is_some() || (self.closing_artist.is_some() && self.route.is_none()));
        if self.island.is_animating() || self.onboarding.active() || self.tour.is_animating() || !self.pending_images.is_empty() || self.full_progress.is_some() || closing_page {
            return Some(Duration::ZERO);
        }
        if self.buffering() {
            return Some(Duration::ZERO);
        }
        let synced_lyrics = matches!(&self.lyrics, LyricsState::Found(f) if f.is_synced);
        // the phone's player only moves its lyrics while they're the view showing
        let lyrics_shown = !self.queue_open && (!self.phone || self.lyrics_open);
        if self.full_open {
            if (self.playing() && lyrics_shown && synced_lyrics) || self.yt_ambient.is_fading(time) {
                return Some(Duration::ZERO);
            }
        } else if self.playing() && self.pane == Some(PaneTab::Lyrics) && synced_lyrics {
            return Some(Duration::ZERO);
        }
        let mut soonest: Option<Duration> = None;
        let mut push = |d: Duration| {
            soonest = Some(match soonest {
                Some(cur) => cur.min(d),
                None => d,
            });
        };
        if self.full_open {
            // the backdrop warp drifts gently over a 48px cover, so 30hz playing and 20hz paused look just as liquid at half the gpu cost
            if self.settings.animated_backgrounds && self.yt_video_image.is_none() {
                push(Duration::from_millis(if self.playing() { 33 } else { 50 }));
            }
            if let Some(left) = player::controls_hide_in(self, time) {
                push(Duration::from_secs_f32(left.max(0.05)));
            }
            if let Some(left) = volume::fold_in(self, time) {
                push(Duration::from_secs_f32(left));
            }
        }
        if !self.full_open && self.tab == Tab::Home && self.route.is_none() {
            if matches!(self.home.feed, Feed::Loading) {
                return Some(Duration::ZERO);
            }
            let scroll_y = ui.scroll_offset(id("home"));
            if self.home.hero.is_animating(scroll_y, viewport_h) {
                return Some(Duration::ZERO);
            }
            if let Some(secs) = self.home.hero.next_auto_turn(scroll_y, viewport_h, time) {
                push(Duration::from_secs_f32(secs.max(0.05)));
            }
        }
        if self.full_open && self.playing() && settings_prefs::player_visualizer_enabled(&self.settings) && settings_prefs::animations_enabled(&self.settings) {
            return Some(Duration::ZERO);
        }
        if self.focus_timer.running {
            push(Duration::from_secs(1));
        }
        if self.full_open && self.fp_focus_mode {
            let (_, _, sec, _) = natki_core::library::local_clock_now();
            push(Duration::from_secs((60 - sec.min(59)).max(1) as u64));
        }
        if !self.full_open && self.tab == Tab::Local && self.local.scanning {
            push(Duration::from_millis(60));
        }
        if self.playing() {
            // a 2px progress line moves less than a pixel every 250ms, so 4hz looks identical and keeps idle gpu near zero
            push(Duration::from_millis(250));
        }
        if ui.has_focus() {
            push(Duration::from_millis(500));
        }
        if self.sleep_timer.is_running() {
            push(Duration::from_millis(500));
        }
        if settings_prefs::theme_mode(&self.settings) == "native" {
            push(Duration::from_secs(2));
        }
        if let Some((_, shown)) = &self.toast {
            match shown {
                Some(since) => {
                    let left = (6.05 - (time - *since)).max(0.0);
                    push(Duration::from_secs_f32(left));
                }
                None => return Some(Duration::ZERO),
            }
        }
        if let Some(shown) = self.download_bar.done_at {
            match shown {
                Some(since) => {
                    let left = (3.55 - (time - since)).max(0.0);
                    push(Duration::from_secs_f32(left));
                }
                None => return Some(Duration::ZERO),
            }
        }
        soonest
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

    pub fn fake_word_timing(&mut self) {
        lyrics::fake_word_timing(&mut self.lyrics);
    }

    pub fn feed_ready(&self) -> bool {
        matches!(self.home.feed, Feed::Ready(_))
    }

    pub fn set_hero(&mut self, index: usize, time: f32) {
        self.home.hero.go_to(index, time);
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

    // the first album or playlist on the home page, for snapshots of that page
    pub fn open_first(&mut self) -> bool {
        let Feed::Ready(page) = &self.home.feed else { return false };
        let first = page.sections.iter().flat_map(|s| s.items.iter()).find_map(crate::pages::opens);
        match first {
            Some(opened) => {
                self.open(opened, None);
                true
            }
            None => false,
        }
    }

    // plays the open album or playlist from its first song, for snapshots when the home page has no songs of its own
    pub fn play_route(&mut self) -> bool {
        let songs = self.route.as_ref().map(|r| r.songs().to_vec()).unwrap_or_default();
        if songs.is_empty() {
            return false;
        }
        self.play_list(songs, 0);
        true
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

    // snapshots only, types a search so the results page can be looked at
    // one of the library's playlists opened on its page, for snapshots
    pub fn snapshot_open_playlist(&mut self, id: &str) {
        let title = self.library.snapshot().and_then(|s| s.playlists.iter().chain(&s.device_playlists).find(|p| p.id == id).map(|p| p.name.clone())).unwrap_or_default();
        self.open(crate::pages::Opened { id: CollectionId::Playlist(id.to_string()), title, cover: None }, None);
        self.route_progress = Some(1.0);
    }

    // the library on one of its tabs, for snapshots
    pub fn snapshot_library_filter(&mut self, filter: usize) {
        let _ = self.library.handle(LibraryAction::Filter(filter), &self.backend);
    }

    pub fn snapshot_search(&mut self, query: &str) {
        self.tab = Tab::Search;
        self.search.query = query.to_string();
        self.search.loading = true;
        self.backend.search(query, None, self.settings.hide_explicit);
    }

    // snapshots only, plays the first song the search found
    pub fn snapshot_play_result(&mut self) -> bool {
        let found = match &self.search.results {
            Some(Ok(r)) => r.top.iter().chain(r.sections.iter().flat_map(|s| s.items.iter())).find_map(|i| match i {
                natki_core::youtube::models::YTItem::Song(s) => Some(s.clone()),
                _ => None,
            }),
            _ => None,
        };
        found.map(|song| self.pick(song)).is_some()
    }

    // snapshots only, opens the first artist the search found
    pub fn snapshot_open_artist(&mut self) -> bool {
        let found = match &self.search.results {
            Some(Ok(r)) => r.top.iter().chain(r.sections.iter().flat_map(|s| s.items.iter())).find_map(|i| match i {
                natki_core::youtube::models::YTItem::Artist(a) => Some((a.id.clone(), a.title.clone())),
                _ => None,
            }),
            _ => None,
        };
        match found {
            Some((id, name)) => {
                self.open_artist(id, name, None);
                self.route_progress = Some(1.0);
                true
            }
            None => false,
        }
    }

    pub fn frame_mini(&mut self, ui: &mut Ui, scene: &mut Scene, text: &mut TextSystem, time: f32, transparent: bool) {
        ui.animations = self.animations_enabled();
        self.tick_theme(ui, time);
        self.tick_playback(time);
        self.tick_clock(time);
        if ui.went_back() {
            self.close_mini_player(true);
        }
        mini_player::clicks(self, ui, scene.width(), scene.height());
        self.handle_seek_drag(ui);
        if self.pending_seek.is_some() {
            ui.keep_moving();
        }
        scene.background = if transparent { Color::TRANSPARENT } else { bg() };
        mini_player::draw(self, ui, scene, text, scene.width(), scene.height(), time, transparent);
        let toast_bounds = Rect::new(0.0, 0.0, scene.width(), scene.height());
        toast::draw(self, ui, scene, text, toast_bounds, scene.height(), time);
        profiles::draw_gate(self, ui, scene, text, scene.width(), scene.height());
        self.push_player_mirror(false);
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        self.sync_mpris();
        #[cfg(any(target_os = "linux", windows))]
        self.sync_tray();
        #[cfg(target_os = "windows")]
        self.sync_smtc();
    }

    pub fn frame(&mut self, ui: &mut Ui, scene: &mut Scene, text: &mut TextSystem, time: f32) {
        ui.animations = self.animations_enabled();
        self.tick_theme(ui, time);
        let m = Metrics::new(scene.width(), scene.height(), self.mac, self.phone, self.insets);
        self.tick_playback(time);
        self.tick_clock(time);
        let want_lab_spec = self.settings_ui.open
            && self.settings_ui.category == settings_prefs::Category::AudioLab
            && self.playing()
            && ui.animations
            && !self.restricted;
        let want_tune_spec = self.sheet.is_song_tuning() && self.playing() && ui.animations && !self.restricted;
        let floating_check = !self.phone && settings_prefs::floating_island_enabled(&self.settings);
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
        let floating = !m.phone && settings_prefs::floating_island_enabled(&self.settings);
        let bar_pos = settings_prefs::player_bar_position(&self.settings);
        let bar_top = !m.phone && bar_pos == "top";
        let seamless = floating && !bar_top && !m.phone;
        let rail_t = ui.flag(id("rail"), self.sidebar_open && m.rail_allowed, if anim { 0.24 } else { 0.0 });
        let rail_w = RAIL_W_COMPACT + (RAIL_W_EXPANDED - RAIL_W_COMPACT) * rail_t;
        let pane = ui.flag(id("pane"), self.pane.is_some(), if !anim { 0.0 } else if self.pane.is_some() { 0.36 } else { 0.28 });
        if let Some(tab) = self.pane {
            self.shown_pane = tab;
        }
        let body_y = if seamless {
            0.0
        } else if bar_top {
            OUTER_GAP + BOTTOM_BAR_H + OUTER_GAP
        } else {
            OUTER_GAP
        };
        let body_h = if seamless {
            m.height
        } else if bar_top {
            (m.height - body_y - OUTER_GAP).max(200.0)
        } else if floating {
            (m.height - OUTER_GAP * 2.0).max(200.0)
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
        let main = if m.phone {
            Rect::new(0.0, 0.0, m.width, m.height)
        } else {
            Rect::new(main_x, body_y, main_w, body_h)
        };
        let right_pane_rect = if m.pane_beside {
            Rect::new(main.right() + if seamless { 0.0 } else { OUTER_GAP }, body_y, m.pane_w, body_h)
        } else {
            Rect::new(m.width - if seamless { 0.0 } else { OUTER_GAP } - m.pane_w * pane, body_y, m.pane_w, body_h)
        };
        let bottom_bar_rect = if bar_top {
            let right_clear = if !self.mac { window_controls::LEFT_FROM_RIGHT + 12.0 } else { 0.0 };
            let avail_w = (m.width - OUTER_GAP * 2.0 - right_clear).max(320.0);
            if floating {
                let island_w = (avail_w - 24.0).clamp(440.0, 920.0).min(avail_w);
                Rect::new(OUTER_GAP + (avail_w - island_w) * 0.5, OUTER_GAP, island_w, DOCK_H)
            } else {
                Rect::new(OUTER_GAP, OUTER_GAP, avail_w, BOTTOM_BAR_H)
            }
        } else if floating {
            let island_w = (main_w - 48.0).clamp(440.0, 880.0).min((main_w - 20.0).max(320.0)).max(320.0);
            let x = match bar_pos {
                "bottom-left" => main.x + 18.0,
                "bottom-right" => (main.right() - island_w - 18.0).max(main.x + 10.0),
                _ => main.x + (main.w - island_w) * 0.5,
            };
            Rect::new(x, m.height - DOCK_H - 16.0, island_w, DOCK_H)
        } else {
            Rect::new(OUTER_GAP, m.height - BOTTOM_BAR_H - OUTER_GAP, (m.width - OUTER_GAP * 2.0).max(320.0), BOTTOM_BAR_H)
        };
        let full = ui.flag(id("full-player"), self.full_open, if self.full_open { player::OPEN_SECS } else { player::CLOSE_SECS });
        let full = self.full_progress.unwrap_or(full);

        let island_on = island::is_active(self, &m, floating, bar_top);
        let mut island_frame: Option<island::IslandFrame> = None;
        if island_on {
            island::handle_clicks(self, ui, time);
            let anim = settings_prefs::animations_enabled(&self.settings);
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
                    base_rect: bottom_bar_rect,
                    main,
                },
            ));
        }
        let dock_top_y = island_frame.map_or(bottom_bar_rect.y, |f| f.rect.y);

        scene.background = if self.main_transparent { bg().with_alpha(0.84) } else { bg() };
        if !self.onboarding.covers_app() {
            // once the player covers everything, nothing under it is drawn at all
            if m.phone {
                if full < 0.999 || phone_player::pulled(ui) > 0.0 {
                    self.phone_page(ui, scene, text, main, &m, time);
                }
            } else if full < 0.999 {
                let main_r = if seamless { 0.0 } else { panel_radius() };
                scene.fill(main, main_r, if seamless { bg() } else { panel() });
                scene.push_clip(main, main_r);
                if floating && !bar_top {
                    ui.set_floating_foot(Some(bottom_bar_rect.y - 14.0));
                }
                self.page(ui, scene, text, main, PAGE_PAD_X, &m, time);
                if floating && !bar_top {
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
                pill::draw(self, ui, scene, text, bottom_bar_rect, &m, island_frame);
                self.pill_rect = Some(bottom_bar_rect);
                if !m.pane_beside && pane > 0.001 {
                    pane::draw(self, ui, scene, text, &m, right_pane_rect, pane, seamless);
                }
            }
            if full > 0.001 {
                let from = self.pill_rect.unwrap_or(bottom_bar_rect);
                player::draw(self, ui, scene, text, m.width, m.height, full, from, time);
            }
            if !self.full_open && !self.onboarding.active() {
                let dl_bounds = if m.phone {
                    Rect::new(main.x, main.y, main.w, (phone::foot_top(self, &m) - main.y).max(0.0))
                } else if floating && !bar_top {
                    Rect::new(main.x, main.y, main.w, (dock_top_y - main.y - 8.0).max(0.0))
                } else {
                    main
                };
                download_bar::draw(self, ui, scene, text, dl_bounds, time);
            }
            sheet::draw(self, ui, scene, text, m.width, m.height, scene.scale());
            playlist_form::draw(self, ui, scene, text, m.width, m.height, scene.scale());
            lyrics_menu::draw(self, ui, scene, text, m.width, m.height);
            remote::draw(self, ui, scene, text);
            if !m.phone {
                settings::draw(self, ui, scene, text, m.width, m.height);
                crate::pages::insights::draw(self, ui, scene, text, m.width, m.height, time);
                command_palette::draw(self, ui, scene, text, m.width, m.height);
            }
        }
        onboarding::draw(self, ui, scene, text, m.width, m.height, time);
        backup_sheet::draw(self, ui, scene, text, m.width, m.height);
        update::draw_sheet(self, ui, scene, text, m.width, m.height);
        tour::draw(self, ui, scene, text, m.width, m.height, time);
        alert::draw(self, ui, scene, text, m.width, m.height);
        // on a phone the toast floats over the mini player, on desktop just above the bottom player bar
        let toast_at = match (m.phone, self.full_open, bar_top) {
            (true, true, _) => m.safe_top + 120.0,
            (true, false, _) => phone::foot_top(self, &m) + 12.0,
            (false, true, _) | (false, false, true) => m.height - 12.0,
            (false, false, false) => bottom_bar_rect.y + 12.0,
        };
        let toast_bounds = if m.phone { main } else { Rect::new(0.0, 0.0, m.width, m.height) };
        if !m.phone {
            if !island_on {
                let ms_bottom = if self.full_open || bar_top {
                    24.0
                } else {
                    (m.height - bottom_bar_rect.y + 14.0).max(24.0)
                };
                multi_select::draw_bar(self, ui, scene, text, m.width, m.height, ms_bottom);
            }
            song_drag::finish_frame(self, ui, scene, text, m.width, m.height, time);
        }
        self.publish_ctl_snapshot();
        if !island_on {
            toast::draw(self, ui, scene, text, toast_bounds, toast_at, time);
        }
        profiles::draw_gate(self, ui, scene, text, m.width, m.height);
        let fallback_logo = if m.phone {
            Rect::new(18.0, 18.0, 22.0, 22.0)
        } else {
            let top_pad = if self.mac { 36.0 } else { 12.0 };
            Rect::new(rail_rect.x + (rail_rect.w - 22.0) * 0.5, rail_rect.y + top_pad + 5.0, 22.0, 22.0)
        };
        launch_splash::draw(self, ui, scene, text, m.width, m.height, time, fallback_logo);
        window_controls::draw(self, ui, scene, text, m.width);
        self.push_player_mirror(false);
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        self.sync_mpris();
        #[cfg(any(target_os = "linux", windows))]
        self.sync_tray();
        #[cfg(target_os = "windows")]
        self.sync_smtc();
    }

    // the iphone's page with settings over it when they're open, and the mini player and tabs floating over both
    fn phone_page(&mut self, ui: &mut Ui, scene: &mut Scene, text: &mut TextSystem, main: Rect, m: &Metrics, time: f32) {
        ui.set_floating_foot(Some(phone::foot_top(self, m)));
        if !self.settings_ui.phone_covers {
            scene.push_clip(main, 0.0);
            self.page(ui, scene, text, main, phone::GUTTER, m, time);
            scene.pop_clip();
        }
        settings::draw(self, ui, scene, text, m.width, m.height);
        ui.set_floating_foot(None);
        phone::draw(self, ui, scene, text, m);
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
    fn step_back(&mut self) -> bool {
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

    fn handle_clicks(&mut self, ui: &mut Ui) {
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

    fn download_current_song(&mut self) {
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

    fn toggle_pane(&mut self, tab: PaneTab) {
        self.pane = if self.pane == Some(tab) { None } else { Some(tab) };
    }

    #[allow(clippy::too_many_arguments)]
    fn page(&mut self, ui: &mut Ui, scene: &mut Scene, text: &mut TextSystem, main: Rect, content_x: f32, m: &Metrics, time: f32) {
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
            self.base_page(ui, scene, text, main, content_x, m, time);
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
    #[allow(clippy::too_many_arguments)]
    fn base_page(&mut self, ui: &mut Ui, scene: &mut Scene, text: &mut TextSystem, main: Rect, content_x: f32, m: &Metrics, time: f32) {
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
            self.tab_page(ui, scene, text, main, content_x, m, time);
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

    fn page_frame(&self, main: Rect, content_x: f32, m: &Metrics) -> Frame {
        let top = if m.phone {
            m.safe_top + 12.0
        } else if self.mac {
            PAGE_PAD_TOP
        } else {
            (window_controls::BOTTOM - OUTER_GAP + 6.0).max(PAGE_PAD_TOP)
        };
        let has_controls = !m.phone && !self.mac && !crate::system::MOBILE;
        let sticky_right = sticky_bar_right_inset(main.right(), m.width, has_controls, m.gutter);
        let bottom = if m.phone { 132.0 } else { 32.0 };
        Frame { content_x, gutter: m.gutter, sticky_right, width: main.w, top, bottom }
    }

    fn artist_page(&mut self, ui: &mut Ui, scene: &mut Scene, text: &mut TextSystem, main: Rect, content_x: f32, m: &Metrics) {
        let scale = scene.scale();
        let closing = self.artist.is_none();
        let Some(view) = (if closing { self.closing_artist.take() } else { self.artist.take() }) else { return };
        scene.fill(main, 0.0, if m.phone { Color::BLACK } else { panel() });
        let live = self.artist_canvas_image;
        self.artist_banner_visible = ui.scroll_offset(id("artist")) < ArtistView::hero_height(main.h);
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
    fn remember_search(&mut self) {
        let q = self.search.query.trim().to_string();
        if q.is_empty() || natki_core::integrations::is_supported_music_url(&q) {
            return;
        }
        self.settings.recent_searches.retain(|s| !s.eq_ignore_ascii_case(&q));
        self.settings.recent_searches.insert(0, q);
        self.settings.recent_searches.truncate(20);
        self.backend.update_settings(self.settings.clone());
    }

    #[allow(clippy::too_many_arguments)]
    fn tab_page(&mut self, ui: &mut Ui, scene: &mut Scene, text: &mut TextSystem, main: Rect, content_x: f32, m: &Metrics, time: f32) {
        let scale = scene.scale();
        let frame = self.page_frame(main, content_x, m);
        let clicked_rect = ui.clicked_rect().or_else(|| ui.input.pointer.map(|(x, y)| Rect::new(x - 84.0, y - 84.0, 168.0, 168.0)));
        match self.tab {
            Tab::Home => {
                let show_bento = settings_prefs::home_bento_enabled(&self.settings);
                let animations = settings_prefs::animations_enabled(&self.settings);
                let playing = self.playing();
                match self.home.update_hero(ui, main.h, self.current.as_ref(), playing, self.settings.hero_auto_turn, animations, time) {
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
                let (liked_drag, liked_moved) = self.library.reorder_liked(ui, animations);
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
                        offline_ids: &self.offline_ids,
                        offline_active: &self.offline_active,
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
                let (local_drag, local_moved) = self.local.reorder_songs(ui, animations);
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
                    let (view, actions) = self.search.view(ui, &mut covers, &frame, &history, self.library.snapshot(), &self.local.tracks, hide_explicit);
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
    fn collection_page(&mut self, ui: &mut Ui, scene: &mut Scene, text: &mut TextSystem, main: Rect, content_x: f32, m: &Metrics) {
        let scale = scene.scale();
        let is_closing = self.route.is_none();
        let Some(mut page) = (if is_closing { self.closing_route.take() } else { self.route.take() }) else { return };
        let target = page.cover().and_then(|url| self.images.theme(url)).unwrap_or(surface());
        let fade = |ui: &mut Ui, part: u64, v: f32| ui.anim(sub(id("collection-theme"), part), v, 0.6, Curve::Ease);
        let theme = Color::rgba(fade(ui, 0, target.r), fade(ui, 1, target.g), fade(ui, 2, target.b), 1.0);
        let playing_id = self.current.as_ref().map(|s| s.id.clone());
        let sounding = self.playing();
        let frame = self.page_frame(main, content_x, m);
        scene.fill(main, 0.0, if m.phone { Color::BLACK } else { panel() });
        // your own playlist's songs and Liked Songs can be dragged into a new order, and a drop is saved by song id
        let animations = settings_prefs::animations_enabled(&self.settings);
        let glass = settings_prefs::blur_enabled(&self.settings);
        page.editable = matches!(&page.opened.id, CollectionId::Playlist(pid) if pid == crate::backend::LOCAL_LIKED_ID || sheet::is_yours(self, pid));
        let (drag, moved) = page.reorder(ui, animations);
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
            let (view, action) = page.view(
                ui,
                &mut covers,
                &frame,
                main,
                playback,
                &drag,
                &self.liked_ids,
                &self.offline_ids,
                &self.offline_broken,
                &self.offline_active,
                save_state,
                animations,
                glass,
            );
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
                    if self.offline_active.contains_key(&song.id) {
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

// maps main into the morphing card rect without adding a spurious main.x/main.y shift when main is inset by the sidebar
impl Shell {
    pub fn set_ctl(&mut self, bridge: crate::ctl::CtlBridge, rx: std::sync::mpsc::Receiver<crate::ctl::CtlCommand>) {
        self.ctl = Some((bridge, rx));
    }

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

    fn drain_ctl_commands(&mut self) {
        let mut cmds = Vec::new();
        if let Some((_, rx)) = self.ctl.as_ref() {
            while let Ok(cmd) = rx.try_recv() {
                cmds.push(cmd);
            }
        }
        for cmd in cmds {
            self.apply_ctl_command(cmd);
        }
    }

    fn apply_ctl_command(&mut self, cmd: crate::ctl::CtlCommand) {
        use crate::ctl::{CtlCommand, SeekArg, VolumeArg};
        match cmd {
            CtlCommand::PlayPause => self.toggle_play(),
            CtlCommand::Play => {
                if !self.playing() {
                    self.toggle_play();
                }
            }
            CtlCommand::Pause => {
                if self.playing() {
                    self.toggle_play();
                }
            }
            CtlCommand::Next => self.next(),
            CtlCommand::Prev => self.previous(),
            CtlCommand::Stop => {
                if self.playing() {
                    self.toggle_play();
                }
            }
            CtlCommand::Shuffle(opt) => self.set_shuffle(opt.unwrap_or(!self.shuffle)),
            CtlCommand::Repeat(opt) => match opt.as_deref() {
                None => self.toggle_repeat(),
                Some("off") => {
                    self.repeat = RepeatMode::Off;
                    self.push_player_mirror(true);
                }
                Some("all") => {
                    self.repeat = RepeatMode::All;
                    self.push_player_mirror(true);
                }
                Some("one") => {
                    self.repeat = RepeatMode::One;
                    self.push_player_mirror(true);
                }
                _ => {}
            },
            CtlCommand::Volume(arg) => {
                let target = match arg {
                    VolumeArg::Set(v) => v,
                    VolumeArg::Delta(d) => self.player.volume() + d,
                }
                .clamp(0.0, 1.0);
                self.player.set_volume(target);
            }
            CtlCommand::Seek(arg) => {
                let dur = self.player.duration().max(0.0);
                let target = match arg {
                    SeekArg::Set(s) => s,
                    SeekArg::Delta(d) => self.clock + d,
                }
                .clamp(0.0, if dur > 0.0 { dur } else { f64::MAX });
                self.seek(target);
            }
            CtlCommand::Like => {
                if let Some(song) = self.current.clone() {
                    self.backend.toggle_like(song);
                }
            }
        }
    }

    fn publish_ctl_snapshot(&self) {
        let Some((bridge, _)) = self.ctl.as_ref() else { return };
        let snap = if let Some(song) = &self.current {
            let liked = self.liked_ids.contains(&song.id);
            let repeat = match self.repeat {
                RepeatMode::Off => "off",
                RepeatMode::All => "all",
                RepeatMode::One => "one",
            };
            crate::ctl::CtlSnapshot {
                status: String::new(),
                playing: self.playing(),
                title: song.title.clone(),
                artist: song.artist_names(),
                album: song.album.as_ref().map(|a| a.name.clone()).unwrap_or_default(),
                id: song.id.clone(),
                cover: song.thumbnail.clone(),
                position: self.clock.max(0.0),
                duration: self.player.duration().max(0.0),
                percentage: 0,
                volume: self.player.volume(),
                shuffle: self.shuffle,
                repeat: repeat.into(),
                liked,
                queue_len: self.queue.len(),
                source: song.source.clone().unwrap_or_else(|| "youtube".into()),
                text: String::new(),
                tooltip: String::new(),
                class: String::new(),
            }
            .finalize()
        } else {
            let mut s = crate::ctl::CtlSnapshot::stopped();
            s.volume = self.player.volume();
            s.shuffle = self.shuffle;
            s.repeat = match self.repeat {
                RepeatMode::Off => "off",
                RepeatMode::All => "all",
                RepeatMode::One => "one",
            }
            .into();
            s
        };
        bridge.publish(snap);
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
mod tests {
    use super::*;

    #[test]
    fn sticky_bar_right_inset_clears_window_controls_only_when_overlapping() {
        // right pane closed: main reaches win_w - OUTER_GAP (8px) under the floating controls pill
        let inset = sticky_bar_right_inset(1280.0 - OUTER_GAP, 1280.0, true, 24.0);
        assert!(1280.0 - OUTER_GAP - inset <= 1280.0 - window_controls::LEFT_FROM_RIGHT - 12.0);
        // right pane open: main ends far left of the pill, so normal gutter applies
        assert_eq!(sticky_bar_right_inset(860.0, 1280.0, true, 24.0), 24.0);
        // macOS / mobile have no top-right floating pill
        assert_eq!(sticky_bar_right_inset(1272.0, 1280.0, false, 24.0), 24.0);
    }

    #[test]
    fn morph_transform_aligns_inset_main_at_both_ends() {
        let main = Rect::new(220.0, 12.0, 1600.0, 960.0);
        let from = Rect::new(260.0, 200.0, 150.0, 150.0);

        let (end_scale, end_offset) = morph_transform(main, main);
        assert!((end_scale - 1.0).abs() < 1e-5);
        assert!(end_offset.0.abs() < 1e-3 && end_offset.1.abs() < 1e-3);

        let (start_scale, start_offset) = morph_transform(main, from);
        let main_cx = main.x + main.w * 0.5;
        let main_cy = main.y + main.h * 0.5;
        let mapped_cx = main_cx * start_scale + start_offset.0;
        let mapped_cy = main_cy * start_scale + start_offset.1;
        assert!((mapped_cx - (from.x + from.w * 0.5)).abs() < 1e-3);
        assert!((mapped_cy - (from.y + from.h * 0.5)).abs() < 1e-3);
    }
}
