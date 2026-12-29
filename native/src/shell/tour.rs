// reusable data-driven Feature Tour (A) and Contextual Spotlight coachmarks (D)
// future releases or features only add declarative specs to TOUR_SLIDES / SPOTLIGHT_DECKS or call start_custom_spotlight

use super::audiolab_pictures::stage_frame;
use super::lyrics_menu;
use super::settings_prefs::{animations_enabled, mark_tour_seen};
use super::{PaneTab, Shell, Tab};
use crate::backend::Backend;
use crate::gfx::{Color, Rect, Scene, TextSystem};
use crate::theme::{accent, accent_ink, bold, border_glass, border_subtle, font, panel, panel_radius, pill_active, surface, surface_hover, text_color, text_secondary, text_tertiary};
use crate::ui::{col, div, droplet, icon, id, id_at, paint, row, sub, text, text_raw, Curve, DropletStyle, El, Id, Painter, Spring, TextOp, Ui};
use crate::widgets::{bounce, hover};
use natki_core::library::AppSettings;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SpotlightTarget {
    Named(&'static str),
}

impl SpotlightTarget {
    pub(crate) fn resolve(self) -> Id {
        match self {
            Self::Named(name) => id(name),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TourRoute {
    Settings { cat: &'static str, sub: Option<&'static str> },
    Insights,
    Tab(Tab),
    Lyrics,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TourStage {
    DragFolders,
    SmartMulti,
    MediaServers,
    LibraryDoctor,
    DesktopCli,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct SpotlightStep {
    pub target: SpotlightTarget,
    pub fallback: Option<SpotlightTarget>,
    pub scroll_in_settings: bool,
    pub open_lyrics_menu: bool,
    pub glyph: &'static str,
    pub title: &'static str,
    pub body: &'static str,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct SpotlightDeck {
    pub id: &'static str,
    pub route: TourRoute,
    pub steps: &'static [SpotlightStep],
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct TourSlideSpec {
    pub id: &'static str,
    pub badge: &'static str,
    pub title: &'static str,
    pub body: &'static str,
    pub stage: TourStage,
    pub spotlight_deck: &'static str,
}

pub(crate) const TOUR_SLIDES: &[TourSlideSpec] = &[
    TourSlideSpec {
        id: "drag_folders",
        badge: "Organize",
        title: "Drag, Drop & Playlist Folders",
        body: "Drag songs into sidebar playlists or hover Library to drop inside, reorder Queue and Home playlists, drag tracks or playlists out to share links, and group playlists into collapsible folders.",
        stage: TourStage::DragFolders,
        spotlight_deck: "library",
    },
    TourSlideSpec {
        id: "smart_multi",
        badge: "Library",
        title: "Smart Playlists & Multi-Select",
        body: "Browse 5 auto-updating Smart Playlists, save the current Queue as a playlist, and use Ctrl+Click or Shift+Click to queue, download, drag, or edit songs in bulk.",
        stage: TourStage::SmartMulti,
        spotlight_deck: "library",
    },
    TourSlideSpec {
        id: "self_hosted_plus",
        badge: "Sources",
        title: "WebDAV, Plex, DLNA & Radio",
        body: "Connect WebDAV folders, Plex servers, LAN DLNA/UPnP devices, and Internet Radio or Podcast RSS feeds with automatic FLAC upgrade and offline caching for remote tracks.",
        stage: TourStage::MediaServers,
        spotlight_deck: "media_servers",
    },
    TourSlideSpec {
        id: "doctor_backup",
        badge: "Safety",
        title: "Library Doctor & Folder Backups",
        body: "Skip duplicate songs when adding to playlists, scan and repair duplicates, broken links, or empty folders with Library Doctor, and keep playlist folders intact in Backup v2.",
        stage: TourStage::LibraryDoctor,
        spotlight_deck: "doctor",
    },
    TourSlideSpec {
        id: "ctl_discord",
        badge: "Desktop",
        title: "Linux CLI, Discord & Audio Reset",
        body: "Stream Waybar or Quickshell JSON with natki ctl status --watch and control playback from scripts, share Discord Rich Presence automatically, or reset Audio Lab in two clicks.",
        stage: TourStage::DesktopCli,
        spotlight_deck: "desktop_ctl",
    },
];

const DECK_AUDIOLAB: &[SpotlightStep] = &[
    SpotlightStep {
        target: SpotlightTarget::Named("alab-signal-path"),
        fallback: None,
        scroll_in_settings: true,
        open_lyrics_menu: false,
        glyph: "graphicEq",
        title: "Live Signal Path",
        body: "Track every active audio stage from source codec to output limiter. Active dots stay in your theme accent.",
    },
    SpotlightStep {
        target: SpotlightTarget::Named("alab-open-eq"),
        fallback: None,
        scroll_in_settings: true,
        open_lyrics_menu: false,
        glyph: "graphicEq",
        title: "20-Band EQ & AutoEq",
        body: "Tune up to 20 parametric filters, import EqualizerAPO files, or search offline AutoEq profiles.",
    },
    SpotlightStep {
        target: SpotlightTarget::Named("alab-loud-card"),
        fallback: Some(SpotlightTarget::Named("alab-signal-path")),
        scroll_in_settings: true,
        open_lyrics_menu: false,
        glyph: "volume",
        title: "Headroom, Limiter & Compressor",
        body: "Look-ahead -0.1 dBFS peak limiter stops clipping, and the night compressor lifts quiet details cleanly.",
    },
    SpotlightStep {
        target: SpotlightTarget::Named("alab-open-volume"),
        fallback: Some(SpotlightTarget::Named("alab-loud-card")),
        scroll_in_settings: true,
        open_lyrics_menu: false,
        glyph: "volume",
        title: "Volume Curve & Protection",
        body: "Use a logarithmic curve for finer low-volume steps and cap max volume to protect your ears.",
    },
    SpotlightStep {
        target: SpotlightTarget::Named("alab-open-quality"),
        fallback: Some(SpotlightTarget::Named("alab-signal-path")),
        scroll_in_settings: true,
        open_lyrics_menu: false,
        glyph: "download",
        title: "Audio Quality & Lossless Upgrade",
        body: "Choose bitrate or let Natki smoothly hot-swap to lossless from enabled modules mid-song.",
    },
];

const DECK_AUDIOLAB_FX: &[SpotlightStep] = &[
    SpotlightStep {
        target: SpotlightTarget::Named("alab-open-spatial"),
        fallback: Some(SpotlightTarget::Named("alab-signal-path")),
        scroll_in_settings: true,
        open_lyrics_menu: false,
        glyph: "radio",
        title: "Spatial & BS2B Crossfeed",
        body: "Make headphones sound wider and less fatiguing with BS2B crossfeed, stereo width, balance, and mono bass.",
    },
    SpotlightStep {
        target: SpotlightTarget::Named("alab-open-reverb"),
        fallback: Some(SpotlightTarget::Named("alab-signal-path")),
        scroll_in_settings: true,
        open_lyrics_menu: false,
        glyph: "music",
        title: "Reverb & 8D Audio",
        body: "Add studio or concert hall acoustics, or turn on gentle 8D orbiting audio.",
    },
    SpotlightStep {
        target: SpotlightTarget::Named("alab-open-transition"),
        fallback: Some(SpotlightTarget::Named("alab-signal-path")),
        scroll_in_settings: true,
        open_lyrics_menu: false,
        glyph: "shuffle",
        title: "Transitions & Transport FX",
        body: "Choose Gapless or Crossfade between tracks, plus Echo, Rewind, Tape Stop, or Filter Sweep when pausing.",
    },
    SpotlightStep {
        target: SpotlightTarget::Named("alab-fx-save"),
        fallback: Some(SpotlightTarget::Named("alab-signal-path")),
        scroll_in_settings: true,
        open_lyrics_menu: false,
        glyph: "list",
        title: "Named FX Mixes & Manager",
        body: "Save custom mixes with your own name, or open the preset popover to search, rename, and delete mixes anytime.",
    },
];

const DECK_BACKUP: &[SpotlightStep] = &[
    SpotlightStep {
        target: SpotlightTarget::Named("st-export"),
        fallback: None,
        scroll_in_settings: true,
        open_lyrics_menu: false,
        glyph: "download",
        title: "Selective Backup Export",
        body: "Preview and pick exactly which sections to pack—library, playlists, likes, settings, or Audio Lab.",
    },
    SpotlightStep {
        target: SpotlightTarget::Named("st-import"),
        fallback: None,
        scroll_in_settings: true,
        open_lyrics_menu: false,
        glyph: "update",
        title: "Safe Merge or Replace",
        body: "Review backup contents before restoring. Merge keeps your existing music safe alongside imported items.",
    },
    SpotlightStep {
        target: SpotlightTarget::Named("st-smart-on"),
        fallback: None,
        scroll_in_settings: true,
        open_lyrics_menu: false,
        glyph: "download",
        title: "Smart Downloads & Snapshots",
        body: "Keep recent tracks cached automatically within your cap while Natki keeps recent backup snapshots.",
    },
];

const DECK_RECAP: &[SpotlightStep] = &[
    SpotlightStep {
        target: SpotlightTarget::Named("ins-hero-card"),
        fallback: None,
        scroll_in_settings: false,
        open_lyrics_menu: false,
        glyph: "chart",
        title: "2.5D Listening Recap",
        body: "See your listening vibe, streak, top song, and 24-hour rhythm across 7 days, 30 days, or all time.",
    },
    SpotlightStep {
        target: SpotlightTarget::Named("ins-export-png"),
        fallback: Some(SpotlightTarget::Named("ins-hero-card")),
        scroll_in_settings: false,
        open_lyrics_menu: false,
        glyph: "share",
        title: "Export Shareable PNG",
        body: "Save a crisp 4:5 Recap card right to disk with one click.",
    },
];

const DECK_LYRICS: &[SpotlightStep] = &[
    SpotlightStep {
        target: SpotlightTarget::Named("pane-lyrics-src"),
        fallback: Some(SpotlightTarget::Named("fp-lyrics-src")),
        scroll_in_settings: false,
        open_lyrics_menu: false,
        glyph: "lyrics",
        title: "Lyrics Sources & .lrc Import",
        body: "Pick providers, paste lyrics straight from the clipboard, or import a local .lrc / .txt file.",
    },
    SpotlightStep {
        target: SpotlightTarget::Named("lm-autosync"),
        fallback: Some(SpotlightTarget::Named("pane-lyrics-src")),
        scroll_in_settings: false,
        open_lyrics_menu: true,
        glyph: "graphicEq",
        title: "Vocal Auto-Sync & Offset",
        body: "Tap Auto-sync to align lyrics to the vocals, or fine-tune with ±0.1s / ±0.5s and Undo.",
    },
];

const DECK_SEARCH: &[SpotlightStep] = &[SpotlightStep {
    target: SpotlightTarget::Named("search-field"),
    fallback: None,
    scroll_in_settings: false,
    open_lyrics_menu: false,
    glyph: "search",
    title: "Instant Search & Paste Links",
    body: "Search any song, artist, or album — or paste a YouTube Music link straight here to play.",
}];

const DECK_LIBRARY: &[SpotlightStep] = &[
    SpotlightStep {
        target: SpotlightTarget::Named("lib-new-header"),
        fallback: Some(SpotlightTarget::Named("lib-new")),
        scroll_in_settings: false,
        open_lyrics_menu: false,
        glyph: "plus",
        title: "Create & Organize Playlists",
        body: "Build playlists, pin favorites, and hold-to-drag rows to reorder your collection.",
    },
    SpotlightStep {
        target: SpotlightTarget::Named("lib-pl-search"),
        fallback: Some(SpotlightTarget::Named("lib-liked-search")),
        scroll_in_settings: false,
        open_lyrics_menu: false,
        glyph: "search",
        title: "Instant Filter & Sort",
        body: "Filter playlists or Liked songs instantly by title, artist, or duration.",
    },
];

const DECK_LOCAL: &[SpotlightStep] = &[SpotlightStep {
    target: SpotlightTarget::Named("local-plus"),
    fallback: Some(SpotlightTarget::Named("local-empty-folder")),
    scroll_in_settings: false,
    open_lyrics_menu: false,
    glyph: "folder",
    title: "Add Local Folders or Files",
    body: "Index MP3, FLAC, or Opus folders from this PC to play offline with zero network calls.",
}];

const DECK_OFFLINE: &[SpotlightStep] = &[
    SpotlightStep {
        target: SpotlightTarget::Named("st-smart-on"),
        fallback: None,
        scroll_in_settings: true,
        open_lyrics_menu: false,
        glyph: "download",
        title: "Smart Downloads",
        body: "Quietly cache recent and liked songs within your song or storage cap.",
    },
    SpotlightStep {
        target: SpotlightTarget::Named("st-dl-all"),
        fallback: Some(SpotlightTarget::Named("st-smart-on")),
        scroll_in_settings: true,
        open_lyrics_menu: false,
        glyph: "download",
        title: "Permanent Offline Library",
        body: "Download your entire library or promote any song with Keep permanently.",
    },
];

const DECK_SYNC: &[SpotlightStep] = &[
    SpotlightStep {
        target: SpotlightTarget::Named("sync-hero-connect"),
        fallback: Some(SpotlightTarget::Named("sync-primary-cta")),
        scroll_in_settings: true,
        open_lyrics_menu: false,
        glyph: "update",
        title: "Connect Music Services",
        body: "Sign in to Spotify, Apple Music, or YouTube Music to keep playlists and likes in sync.",
    },
    SpotlightStep {
        target: SpotlightTarget::Named("sync-import-link"),
        fallback: Some(SpotlightTarget::Named("sync-import-file")),
        scroll_in_settings: true,
        open_lyrics_menu: false,
        glyph: "link",
        title: "Import Links & Files",
        body: "Paste a public playlist link or import CSV, JSON, or XML exports anytime.",
    },
];

const DECK_NETWORK: &[SpotlightStep] = &[
    SpotlightStep {
        target: SpotlightTarget::Named("adv-proxy-tog"),
        fallback: None,
        scroll_in_settings: true,
        open_lyrics_menu: false,
        glyph: "swap",
        title: "Proxy & Network Routing",
        body: "Configure HTTP/SOCKS5 proxy, IPv4/IPv6 preference, or a local PoToken server if YouTube checks pop up.",
    },
    SpotlightStep {
        target: SpotlightTarget::Named("adv-yt-reset"),
        fallback: Some(SpotlightTarget::Named("adv-proxy-tog")),
        scroll_in_settings: true,
        open_lyrics_menu: false,
        glyph: "update",
        title: "Reset YouTube Session",
        body: "Clear cached visitor IDs and stream links when you need a fresh playback session.",
    },
];

const DECK_MEDIA_SERVERS: &[SpotlightStep] = &[SpotlightStep {
    target: SpotlightTarget::Named("ms-add-btn"),
    fallback: Some(SpotlightTarget::Named("sp-card")),
    scroll_in_settings: true,
    open_lyrics_menu: false,
    glyph: "link",
    title: "Add a Self-Hosted Server",
    body: "Connect OpenSubsonic, Jellyfin, Emby, WebDAV, Plex, DLNA, or Radio & Podcasts. Credentials stay isolated in RemoteSecrets.json.",
}];

const DECK_DOCTOR: &[SpotlightStep] = &[SpotlightStep {
    target: SpotlightTarget::Named("st-doctor-scan"),
    fallback: Some(SpotlightTarget::Named("st-export")),
    scroll_in_settings: true,
    open_lyrics_menu: false,
    glyph: "check",
    title: "Library Doctor & Folder Backups",
    body: "Scan and repair duplicate entries, broken links, or empty folders, and back up playlist folders in Backup v2.",
}];

const DECK_DESKTOP_CTL: &[SpotlightStep] = &[SpotlightStep {
    target: SpotlightTarget::Named("int-open-discord"),
    fallback: Some(SpotlightTarget::Named("sp-card")),
    scroll_in_settings: true,
    open_lyrics_menu: false,
    glyph: "share",
    title: "Discord RPC & Linux CLI",
    body: "Show live listening status on Discord automatically, or query and control Natki from Waybar with natki ctl.",
}];

const DECK_HERO_ZOOM: &[SpotlightStep] = &[
    SpotlightStep {
        target: SpotlightTarget::Named("home-hero"),
        fallback: Some(SpotlightTarget::Named("home-open-insights")),
        scroll_in_settings: false,
        open_lyrics_menu: false,
        glyph: "home",
        title: "Smart Contextual Hero",
        body: "Swipe or press ← / → to browse contextual cards, filter Quick Mix, add songs to the queue, and zoom anytime with Ctrl++ / Ctrl+- / Ctrl+0.",
    },
    SpotlightStep {
        target: SpotlightTarget::Named("home-open-insights"),
        fallback: Some(SpotlightTarget::Named("home-hero")),
        scroll_in_settings: false,
        open_lyrics_menu: false,
        glyph: "chart",
        title: "Recap & Listening Insights",
        body: "Open your 2.5D listening overview, streak, and 24-hour rhythm — or export a 4:5 PNG card.",
    },
];

const DECK_ARTISTS: &[SpotlightStep] = &[SpotlightStep {
    target: SpotlightTarget::Named("lib-new-header"),
    fallback: Some(SpotlightTarget::Named("lib-new")),
    scroll_in_settings: false,
    open_lyrics_menu: false,
    glyph: "artist",
    title: "Library → Artists & Releases",
    body: "Switch to the Artists tab to browse followed artists, pin favorites, and run Check releases for new albums and singles.",
}];

pub(crate) const SPOTLIGHT_DECKS: &[SpotlightDeck] = &[
    SpotlightDeck { id: "media_servers", route: TourRoute::Settings { cat: "media_servers", sub: None }, steps: DECK_MEDIA_SERVERS },
    SpotlightDeck { id: "doctor", route: TourRoute::Settings { cat: "storage", sub: None }, steps: DECK_DOCTOR },
    SpotlightDeck { id: "desktop_ctl", route: TourRoute::Settings { cat: "integrations", sub: Some("discord") }, steps: DECK_DESKTOP_CTL },
    SpotlightDeck { id: "hero_zoom", route: TourRoute::Tab(Tab::Home), steps: DECK_HERO_ZOOM },
    SpotlightDeck { id: "artists", route: TourRoute::Tab(Tab::Library), steps: DECK_ARTISTS },
    SpotlightDeck { id: "audiolab", route: TourRoute::Settings { cat: "audio", sub: None }, steps: DECK_AUDIOLAB },
    SpotlightDeck { id: "audiolab_fx", route: TourRoute::Settings { cat: "audio", sub: None }, steps: DECK_AUDIOLAB_FX },
    SpotlightDeck { id: "backup", route: TourRoute::Settings { cat: "storage", sub: None }, steps: DECK_BACKUP },
    SpotlightDeck { id: "recap", route: TourRoute::Insights, steps: DECK_RECAP },
    SpotlightDeck { id: "lyrics", route: TourRoute::Lyrics, steps: DECK_LYRICS },
    SpotlightDeck { id: "search", route: TourRoute::Tab(Tab::Search), steps: DECK_SEARCH },
    SpotlightDeck { id: "library", route: TourRoute::Tab(Tab::Library), steps: DECK_LIBRARY },
    SpotlightDeck { id: "local", route: TourRoute::Tab(Tab::Local), steps: DECK_LOCAL },
    SpotlightDeck { id: "offline", route: TourRoute::Settings { cat: "storage", sub: None }, steps: DECK_OFFLINE },
    SpotlightDeck { id: "sync", route: TourRoute::Settings { cat: "integrations", sub: Some("sync") }, steps: DECK_SYNC },
    SpotlightDeck { id: "network", route: TourRoute::Settings { cat: "advanced", sub: None }, steps: DECK_NETWORK },
];

pub(crate) fn find_deck(name: &str) -> Option<&'static SpotlightDeck> {
    SPOTLIGHT_DECKS.iter().find(|d| d.id == name)
}

#[allow(dead_code)]
pub(crate) fn deck_ids() -> Vec<&'static str> {
    SPOTLIGHT_DECKS.iter().map(|d| d.id).collect()
}

struct ActiveSpotlight {
    steps: Vec<SpotlightStep>,
    index: usize,
    cutout_x: Spring,
    cutout_y: Spring,
    cutout_w: Spring,
    cutout_h: Spring,
    has_cutout: bool,
    opened_lyrics_for_step: Option<usize>,
}

impl ActiveSpotlight {
    fn new(steps: Vec<SpotlightStep>) -> Self {
        Self {
            steps,
            index: 0,
            cutout_x: Spring::at(0.0),
            cutout_y: Spring::at(0.0),
            cutout_w: Spring::at(0.0),
            cutout_h: Spring::at(0.0),
            has_cutout: false,
            opened_lyrics_for_step: None,
        }
    }

    fn current(&self) -> Option<&SpotlightStep> {
        self.steps.get(self.index)
    }

    fn next(&mut self) -> bool {
        if self.index + 1 < self.steps.len() {
            self.index += 1;
            true
        } else {
            false
        }
    }

    fn prev(&mut self) -> bool {
        if self.index > 0 {
            self.index -= 1;
            true
        } else {
            false
        }
    }
}

#[derive(Default)]
pub(crate) struct TourUi {
    pub(crate) tour_open: bool,
    pub(crate) slide: usize,
    slide_dir: f32,
    slide_at: f32,
    spotlight: Option<ActiveSpotlight>,
    last_spot: Option<(SpotlightStep, usize, usize, Option<Rect>)>,
    pub(crate) auto_checked: bool,
}

impl TourUi {
    pub(crate) fn open_tour(&mut self, time: f32) {
        self.spotlight = None;
        self.tour_open = true;
        self.slide = 0;
        self.slide_dir = 1.0;
        self.slide_at = time;
    }

    pub(crate) fn close_tour(&mut self, settings: &mut AppSettings, backend: &Backend) {
        if self.tour_open {
            self.tour_open = false;
            mark_tour_seen(settings);
            backend.update_settings(settings.clone());
        }
    }

    pub(crate) fn start_custom_spotlight(&mut self, steps: Vec<SpotlightStep>) {
        if steps.is_empty() {
            return;
        }
        self.tour_open = false;
        self.spotlight = Some(ActiveSpotlight::new(steps));
    }

    pub(crate) fn close_spotlight(&mut self) {
        self.spotlight = None;
    }

    pub(crate) fn is_open(&self) -> bool {
        self.tour_open || self.spotlight.is_some()
    }

    pub(crate) fn is_animating(&self) -> bool {
        self.tour_open || self.spotlight.is_some()
    }
}

pub(crate) fn step_back(shell: &mut Shell) -> bool {
    if shell.tour.spotlight.is_some() {
        shell.tour.close_spotlight();
        shell.lyrics_menu = None;
        return true;
    }
    if shell.tour.tour_open {
        shell.tour.close_tour(&mut shell.settings, &shell.backend);
        return true;
    }
    false
}

pub(crate) fn start_deck_by_id(shell: &mut Shell, deck_id: &str) -> bool {
    let Some(deck) = find_deck(deck_id) else {
        return false;
    };
    if shell.tour.tour_open {
        shell.tour.close_tour(&mut shell.settings, &shell.backend);
    }
    shell.guide.close();

    match deck.route {
        TourRoute::Settings { cat, sub } => {
            shell.insights_ui.close();
            shell.open_settings(Some(cat), sub);
        }
        TourRoute::Insights => {
            shell.settings_ui.close(&shell.backend);
            shell.insights_ui.open = true;
        }
        TourRoute::Tab(tab) => {
            shell.settings_ui.close(&shell.backend);
            shell.insights_ui.close();
            shell.tab = tab;
            if tab == Tab::Search {
                shell.focus_search = true;
            }
            shell.close_route();
            shell.close_artist();
        }
        TourRoute::Lyrics => {
            shell.settings_ui.close(&shell.backend);
            shell.insights_ui.close();
            if shell.current.is_some() {
                shell.pane = Some(PaneTab::Lyrics);
            } else {
                shell.tab = Tab::Search;
                shell.focus_search = true;
                shell.close_route();
                shell.close_artist();
                shell.toast("Play a song first, then open Lyrics to try Auto-sync.".into());
                shell.tour.start_custom_spotlight(DECK_SEARCH.to_vec());
                return true;
            }
        }
    }

    shell.tour.start_custom_spotlight(deck.steps.to_vec());
    true
}

pub(super) fn draw(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, w: f32, h: f32, time: f32) {
    draw_tour(shell, ui, scene, text_system, w, h, time);
    draw_spotlight(shell, ui, scene, text_system, w, h, time);
}

fn draw_tour(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, w: f32, h: f32, time: f32) {
    let slide_count = TOUR_SLIDES.len();
    if shell.tour.tour_open {
        let cur_idx = shell.tour.slide.min(slide_count.saturating_sub(1));
        let is_last = cur_idx + 1 >= slide_count;
        let key_prev = ui.input.text_ops.iter().any(|op| matches!(op, TextOp::MoveLeft { .. }));
        let key_next = ui.input.text_ops.iter().any(|op| matches!(op, TextOp::MoveRight { .. }));

        if ui.clicked(id("tour-scrim")) || ui.clicked(id("tour-close")) || ui.clicked(id("tour-skip")) {
            shell.tour.close_tour(&mut shell.settings, &shell.backend);
        } else if ui.clicked(id("tour-guide-me")) {
            let deck = TOUR_SLIDES[cur_idx].spotlight_deck;
            start_deck_by_id(shell, deck);
        } else if ui.clicked(id("tour-next")) {
            if is_last {
                shell.tour.close_tour(&mut shell.settings, &shell.backend);
            } else {
                shell.tour.slide = cur_idx + 1;
                shell.tour.slide_dir = 1.0;
                shell.tour.slide_at = time;
            }
        } else if key_next && !is_last {
            shell.tour.slide = cur_idx + 1;
            shell.tour.slide_dir = 1.0;
            shell.tour.slide_at = time;
        } else if key_prev && cur_idx > 0 {
            shell.tour.slide = cur_idx - 1;
            shell.tour.slide_dir = -1.0;
            shell.tour.slide_at = time;
        } else {
            for i in 0..slide_count {
                if ui.clicked(id_at("tour-dot", i)) && i != cur_idx {
                    shell.tour.slide_dir = if i > cur_idx { 1.0 } else { -1.0 };
                    shell.tour.slide = i;
                    shell.tour.slide_at = time;
                    break;
                }
            }
        }
    }

    let anim = animations_enabled(&shell.settings);
    let dur = if !anim {
        0.0
    } else if shell.tour.tour_open {
        0.32
    } else {
        0.22
    };
    let open = ui.flag(id("tour-modal"), shell.tour.tour_open, dur);
    if open < 0.001 {
        return;
    }

    let cur_idx = shell.tour.slide.min(slide_count.saturating_sub(1));
    let spec = &TOUR_SLIDES[cur_idx];
    let is_last = cur_idx + 1 >= slide_count;

    let full = Rect::new(0.0, 0.0, w, h);
    scene.fill(full, 0.0, Color::BLACK.with_alpha(0.58 * open));
    ui.render(scene, text_system, div().id(id("tour-scrim")).w_full().h_full(), full);

    let panel_w = (w - 48.0).clamp(360.0, 740.0);
    let panel_h = (h - 60.0).clamp(470.0, 580.0);
    let slide_age = (time - shell.tour.slide_at).max(0.0);
    let slide_e = if anim { Curve::Ios.at((slide_age / 0.34).clamp(0.0, 1.0)) } else { 1.0 };
    if anim && shell.tour.tour_open {
        ui.keep_moving();
    }

    let close_id = id("tour-close");
    let close_h = hover(ui, close_id);
    let close_p = bounce(ui, close_id, 1.0, 0.92);
    let counter = format!("{} / {}", cur_idx + 1, slide_count);

    let header = row()
        .w_full()
        .no_shrink()
        .justify_between()
        .align_center()
        .gap(10.0)
        .child(
            row()
                .gap(8.0)
                .align_center()
                .child(
                    row()
                        .h(24.0)
                        .px(10.0)
                        .gap(5.0)
                        .radius(999.0)
                        .align_center()
                        .bg(pill_active())
                        .stroke(1.0, border_subtle())
                        .child(icon("natki", 11.0, text_secondary()))
                        .child(text(spec.badge, bold(11.5, text_secondary()))),
                )
                .child(text(counter, bold(12.0, text_secondary()))),
        )
        .child(
            row()
                .id(close_id)
                .size(32.0, 32.0)
                .radius(16.0)
                .center()
                .bg(surface().lerp(surface_hover(), close_h))
                .stroke(1.0, border_subtle())
                .scale(close_p)
                .child(icon("close", 14.0, text_color())),
        );

    let stage = div()
        .id(sub(id("tour-stage"), id(spec.id)))
        .w_full()
        .h(236.0)
        .no_shrink()
        .opacity(slide_e)
        .offset(shell.tour.slide_dir * 18.0 * (1.0 - slide_e), 0.0)
        .child(draw_stage(spec.stage, time, anim));

    let copy = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(8.0)
        .justify_center()
        .opacity(slide_e)
        .offset(shell.tour.slide_dir * 12.0 * (1.0 - slide_e), 0.0)
        .child(text(spec.title, bold(21.0, text_color()).tracking(-0.025)))
        .child(text(spec.body, font(13.5, text_secondary()).line_height(1.45)));

    let active_dot_id = Some(id_at("tour-dot", cur_idx));
    let dot_drop = droplet(ui, id("tour-dot-drop"), active_dot_id, None, DropletStyle::accent(999.0));
    let mut dots = row().gap(6.0).align_center().child(dot_drop.layer);
    for i in 0..slide_count {
        let did = id_at("tour-dot", i);
        let active = i == cur_idx;
        let dot_t = ui.active_t(sub(did, 1), active);
        let dh = hover(ui, did);
        let bg = if active && !dot_drop.active_drawn {
            accent()
        } else if active {
            Color::TRANSPARENT
        } else {
            text_tertiary().with_alpha(0.45 + 0.35 * dh)
        };
        dots = dots.child(
            div()
                .id(did)
                .w(8.0 + 14.0 * dot_t)
                .h(8.0)
                .radius(999.0)
                .bg(bg),
        );
    }

    let skip_id = id("tour-skip");
    let skip_h = hover(ui, skip_id);
    let skip_p = bounce(ui, skip_id, 1.0, 0.95);
    let guide_id = id("tour-guide-me");
    let guide_h = hover(ui, guide_id);
    let guide_p = bounce(ui, guide_id, 1.02, 0.95);
    let next_id = id("tour-next");
    let next_h = hover(ui, next_id);
    let next_p = bounce(ui, next_id, 1.02, 0.95);

    let footer = row()
        .w_full()
        .no_shrink()
        .justify_between()
        .align_center()
        .gap(12.0)
        .child(dots)
        .child(
            row()
                .gap(8.0)
                .align_center()
                .no_shrink()
                .child_if(!is_last, || {
                    row()
                        .id(skip_id)
                        .h(34.0)
                        .px(12.0)
                        .radius(17.0)
                        .center()
                        .bg(surface_hover().with_alpha(skip_h * 0.7))
                        .scale(skip_p)
                        .child(text("Skip", bold(12.5, text_secondary().lerp(text_color(), skip_h))))
                })
                .child(
                    row()
                        .id(guide_id)
                        .h(34.0)
                        .px(14.0)
                        .gap(6.0)
                        .radius(17.0)
                        .align_center()
                        .bg(accent().with_alpha(0.90 + 0.10 * guide_h))
                        .scale(guide_p)
                        .child(text("Guide me", bold(12.5, accent_ink())))
                        .child(icon("arrowRight", 12.0, accent_ink())),
                )
                .child(
                    row()
                        .id(next_id)
                        .h(34.0)
                        .px(14.0)
                        .radius(17.0)
                        .center()
                        .bg(surface().lerp(surface_hover(), next_h))
                        .stroke(1.0, border_subtle())
                        .scale(next_p)
                        .child(text(if is_last { "Done" } else { "Continue" }, bold(12.5, text_color()))),
                ),
        );

    let card = col()
        .id(id("tour-panel"))
        .w(panel_w)
        .h(panel_h)
        .p(22.0)
        .gap(16.0)
        .radius(panel_radius())
        .bg(panel())
        .stroke(1.0, border_glass())
        .shadow(24.0, 64.0, Color::BLACK.with_alpha(0.55 * open * open))
        .opacity(open)
        .scale(0.95 + 0.05 * open)
        .offset(0.0, 14.0 * (1.0 - open))
        .child(header)
        .child(stage)
        .child(copy)
        .child(footer);

    ui.render(scene, text_system, row().w_full().h_full().center().child(card), full);
}

fn draw_stage<'a>(stage: TourStage, time: f32, anim: bool) -> El<'a> {
    let inner = match stage {
        TourStage::DragFolders => {
            let t = if anim { time } else { 0.8 };
            let lift = if anim { (t * 2.2).sin() * 2.5 } else { -1.5 };
            let pulse = if anim { 0.65 + 0.35 * (t * 2.6).sin() } else { 1.0 };

            let left = col()
                .grow(1.1)
                .min_w(0.0)
                .h_full()
                .p(12.0)
                .gap(8.0)
                .radius(14.0)
                .bg(surface())
                .stroke(1.0, border_subtle())
                .justify_center()
                .child(
                    row()
                        .w_full()
                        .h(46.0)
                        .px(10.0)
                        .gap(9.0)
                        .radius(11.0)
                        .align_center()
                        .bg(pill_active().lerp(surface(), 0.25))
                        .stroke(1.0, border_glass())
                        .child(
                            col()
                                .size(30.0, 30.0)
                                .p(3.0)
                                .gap(2.0)
                                .radius(8.0)
                                .no_shrink()
                                .bg(panel())
                                .child(
                                    row()
                                        .grow(1.0)
                                        .gap(2.0)
                                        .child(div().grow(1.0).h_full().radius(3.0).bg(accent().with_alpha(0.65)))
                                        .child(div().grow(1.0).h_full().radius(3.0).bg(text_tertiary().with_alpha(0.35))),
                                )
                                .child(
                                    row()
                                        .grow(1.0)
                                        .gap(2.0)
                                        .child(div().grow(1.0).h_full().radius(3.0).bg(text_tertiary().with_alpha(0.28)))
                                        .child(div().grow(1.0).h_full().radius(3.0).bg(accent().with_alpha(0.38))),
                                ),
                        )
                        .child(
                            col()
                                .grow(1.0)
                                .min_w(0.0)
                                .gap(1.0)
                                .child(text("Vibe folder", bold(12.0, text_color()).lines(1)))
                                .child(text_raw("4 playlists", font(10.5, text_secondary()).lines(1))),
                        )
                        .child(icon("chevronDown", 12.0, text_secondary())),
                )
                .child(
                    row()
                        .w_full()
                        .h(36.0)
                        .px(10.0)
                        .gap(8.0)
                        .radius(10.0)
                        .align_center()
                        .bg(panel())
                        .stroke(1.0, border_subtle())
                        .child(icon("list", 12.0, text_secondary()))
                        .child(text("Hover Library to drop", font(11.0, text_secondary()).lines(1))),
                )
                .child(
                    row()
                        .w_full()
                        .h(36.0)
                        .px(10.0)
                        .gap(8.0)
                        .radius(10.0)
                        .align_center()
                        .bg(panel())
                        .stroke(1.0, border_subtle())
                        .child(icon("music", 12.0, text_secondary()))
                        .child(text("Home & Queue drag", font(11.0, text_secondary()).lines(1))),
                );

            let rail = paint(move |p: &mut Painter<'_>, r: Rect| {
                let cy = r.y + r.h * 0.5;
                p.scene.fill(Rect::new(r.x + 2.0, cy - 1.0, (r.w - 4.0).max(2.0), 2.0), 1.0, border_subtle());
                for k in 0..2 {
                    let u = if anim { (t * 0.72 + k as f32 * 0.5) % 1.0 } else { 0.35 + k as f32 * 0.35 };
                    let x = r.x + 4.0 + (r.w - 8.0).max(2.0) * u;
                    let a = (1.0 - (u - 0.5).abs() * 1.9).clamp(0.18, 1.0);
                    p.scene.soft(Rect::new(x - 3.5, cy - 3.5, 7.0, 7.0), 3.5, 2.0, accent().with_alpha(0.90 * a));
                }
            })
            .w_full()
            .h_full();

            let right = col()
                .grow(1.1)
                .min_w(0.0)
                .h_full()
                .p(14.0)
                .gap(10.0)
                .radius(14.0)
                .bg(surface())
                .stroke(1.0, accent().with_alpha(0.32 * pulse))
                .justify_center()
                .child(
                    row()
                        .w_full()
                        .p(10.0)
                        .gap(9.0)
                        .radius(12.0)
                        .align_center()
                        .bg(pill_active())
                        .stroke(1.0, border_glass())
                        .offset(0.0, lift)
                        .child(
                            row()
                                .size(30.0, 30.0)
                                .radius(8.0)
                                .center()
                                .no_shrink()
                                .bg(accent().with_alpha(0.18))
                                .child(icon("music", 14.0, accent())),
                        )
                        .child(
                            col()
                                .grow(1.0)
                                .min_w(0.0)
                                .gap(1.0)
                                .child(text_raw("Late Night Mix", bold(12.0, text_color()).lines(1)))
                                .child(text_raw("+3 more", font(10.5, accent()).lines(1))),
                        ),
                )
                .child(
                    row()
                        .w_full()
                        .h(38.0)
                        .px(11.0)
                        .gap(8.0)
                        .radius(10.0)
                        .align_center()
                        .bg(panel())
                        .stroke(1.0, accent().with_alpha(0.45 * pulse))
                        .child(icon("plus", 12.0, accent()))
                        .child(text("Queue", bold(11.5, text_color()))),
                );

            row()
                .w_full()
                .h_full()
                .p(12.0)
                .gap(10.0)
                .align_center()
                .child(left)
                .child(div().w(34.0).h_full().no_shrink().child(rail))
                .child(right)
        }
        TourStage::SmartMulti => {
            let t = if anim { time } else { 0.8 };
            let items = [("Recently added", "clock"), ("Top this month", "chart"), ("Lossless & FLAC", "graphicEq")];
            let active_idx = if anim { ((t * 0.55) as usize) % items.len() } else { 0 };
            let mut left = col().grow(1.15).min_w(0.0).h_full().justify_center().gap(7.0);
            for (i, (label, glyph)) in items.iter().enumerate() {
                let on = i == active_idx;
                left = left.child(
                    row()
                        .w_full()
                        .h(44.0)
                        .px(11.0)
                        .gap(9.0)
                        .radius(11.0)
                        .align_center()
                        .bg(surface())
                        .stroke(1.0, if on { accent().with_alpha(0.50) } else { border_subtle() })
                        .child(
                            row()
                                .size(26.0, 26.0)
                                .radius(8.0)
                                .center()
                                .no_shrink()
                                .bg(if on { accent().with_alpha(0.18) } else { pill_active() })
                                .child(icon(glyph, 12.0, if on { accent() } else { text_secondary() })),
                        )
                        .child(text(*label, bold(12.0, if on { text_color() } else { text_secondary() }).lines(1))),
                );
            }

            let right = col()
                .grow(1.1)
                .min_w(0.0)
                .h_full()
                .p(14.0)
                .gap(10.0)
                .radius(14.0)
                .bg(surface())
                .stroke(1.0, border_glass())
                .justify_between()
                .child(
                    col()
                        .gap(6.0)
                        .child(
                            row()
                                .w_full()
                                .h(30.0)
                                .px(9.0)
                                .gap(7.0)
                                .radius(8.0)
                                .align_center()
                                .bg(pill_active())
                                .child(icon("check", 11.0, accent()))
                                .child(text_raw("Midnight Echoes", font(11.0, text_color()).lines(1))),
                        )
                        .child(
                            row()
                                .w_full()
                                .h(30.0)
                                .px(9.0)
                                .gap(7.0)
                                .radius(8.0)
                                .align_center()
                                .bg(pill_active())
                                .child(icon("check", 11.0, accent()))
                                .child(text_raw("Silver Horizon", font(11.0, text_color()).lines(1))),
                        )
                        .child(
                            row()
                                .w_full()
                                .h(30.0)
                                .px(9.0)
                                .gap(7.0)
                                .radius(8.0)
                                .align_center()
                                .bg(panel())
                                .stroke(1.0, border_subtle())
                                .child(icon("list", 11.0, text_secondary()))
                                .child(text("Save queue as playlist", font(11.0, text_secondary()).lines(1))),
                        ),
                )
                .child(
                    row()
                        .w_full()
                        .h(34.0)
                        .px(10.0)
                        .gap(6.0)
                        .radius(999.0)
                        .align_center()
                        .justify_between()
                        .bg(panel())
                        .stroke(1.0, border_glass())
                        .child(text("3 selected", bold(10.5, text_color())))
                        .child(
                            row()
                                .gap(5.0)
                                .align_center()
                                .child(
                                    row()
                                        .px(8.0)
                                        .py(3.0)
                                        .radius(999.0)
                                        .bg(accent())
                                        .child(text("Queue", bold(10.0, accent_ink()))),
                                )
                                .child(
                                    row()
                                        .px(8.0)
                                        .py(3.0)
                                        .radius(999.0)
                                        .bg(pill_active())
                                        .child(text("Download", bold(10.0, text_secondary()))),
                                ),
                        ),
                );

            row().w_full().h_full().p(12.0).gap(12.0).align_center().child(left).child(right)
        }
        TourStage::MediaServers => {
            let t = if anim { time } else { 1.1 };
            let servers = [("WebDAV", "PROPFIND"), ("Plex", "Media server"), ("DLNA · Radio", "LAN · RSS")];
            let active_idx = if anim { ((t * 0.55) as usize) % servers.len() } else { 0 };
            let mut left = col().grow(1.15).min_w(0.0).h_full().justify_center().gap(8.0);
            for (i, (name, sub_lbl)) in servers.iter().enumerate() {
                let on = i == active_idx;
                let pulse = if on && anim { 0.72 + 0.28 * (t * 2.8).sin() } else { 1.0 };
                left = left.child(
                    row()
                        .w_full()
                        .h(44.0)
                        .px(11.0)
                        .gap(9.0)
                        .radius(11.0)
                        .align_center()
                        .bg(surface())
                        .stroke(1.0, if on { accent().with_alpha(0.55 * pulse) } else { border_subtle() })
                        .child(
                            div()
                                .size(8.0, 8.0)
                                .radius(4.0)
                                .no_shrink()
                                .bg(if on { accent() } else { text_tertiary().with_alpha(0.45) }),
                        )
                        .child(
                            col()
                                .grow(1.0)
                                .min_w(0.0)
                                .gap(1.0)
                                .child(text_raw((*name).to_string(), bold(12.0, if on { text_color() } else { text_secondary() }).lines(1)))
                                .child(text_raw((*sub_lbl).to_string(), font(10.5, text_tertiary()).lines(1))),
                        )
                        .child_if(on, || {
                            row()
                                .px(6.0)
                                .py(2.0)
                                .radius(999.0)
                                .bg(pill_active())
                                .child(text("Direct play", bold(9.5, accent())))
                        }),
                );
            }

            let rail = paint(move |p: &mut Painter<'_>, r: Rect| {
                let cy = r.y + r.h * 0.5;
                p.scene.fill(Rect::new(r.x + 2.0, cy - 1.0, (r.w - 4.0).max(2.0), 2.0), 1.0, border_subtle());
                for k in 0..3 {
                    let u = if anim { (t * 0.78 + k as f32 * 0.33) % 1.0 } else { 0.25 + k as f32 * 0.25 };
                    let x = r.x + 4.0 + (r.w - 8.0).max(2.0) * u;
                    let a = (1.0 - (u - 0.5).abs() * 1.9).clamp(0.18, 1.0);
                    p.scene.soft(Rect::new(x - 4.0, cy - 4.0, 8.0, 8.0), 4.0, 2.5, accent().with_alpha(0.90 * a));
                }
            })
            .w_full()
            .h_full();

            let bars = paint(move |p: &mut Painter<'_>, r: Rect| {
                let count = 14usize;
                let gap = 3.5;
                let bw = ((r.w - gap * (count - 1) as f32) / count as f32).max(2.0);
                for i in 0..count {
                    let u = i as f32 / count as f32;
                    let wave = ((t * 3.1 + u * 6.0).sin() * 0.5 + 0.5) * 0.72 + 0.2;
                    let bh = (r.h - 4.0) * wave;
                    let x = r.x + i as f32 * (bw + gap);
                    p.scene.fill(
                        Rect::new(x, r.y + r.h - bh, bw, bh),
                        bw * 0.4,
                        accent().with_alpha(0.35 + 0.55 * wave),
                    );
                }
            })
            .w_full()
            .h_full();

            let right = col()
                .grow(1.1)
                .min_w(0.0)
                .h_full()
                .p(14.0)
                .gap(10.0)
                .radius(14.0)
                .bg(surface())
                .stroke(1.0, accent().with_alpha(0.32))
                .justify_between()
                .child(
                    row()
                        .w_full()
                        .align_center()
                        .justify_between()
                        .child(
                            row()
                                .gap(7.0)
                                .align_center()
                                .child(icon("natki", 15.0, accent()))
                                .child(text_raw("FLAC", bold(11.5, text_color()))),
                        )
                        .child(
                            row()
                                .px(7.0)
                                .py(2.0)
                                .gap(4.0)
                                .radius(999.0)
                                .align_center()
                                .bg(pill_active())
                                .stroke(1.0, border_subtle())
                                .child(icon("download", 9.5, text_secondary()))
                                .child(text("Offline cache", bold(9.5, text_secondary()))),
                        ),
                )
                .child(div().grow(1.0).w_full().min_h(0.0).child(bars))
                .child(
                    row()
                        .w_full()
                        .align_center()
                        .justify_between()
                        .child(text("Synced lyrics", font(11.0, text_secondary())))
                        .child(icon("check", 12.0, accent())),
                );

            row()
                .w_full()
                .h_full()
                .p(12.0)
                .gap(10.0)
                .align_center()
                .child(left)
                .child(div().w(44.0).h_full().no_shrink().child(rail))
                .child(right)
        }
        TourStage::LibraryDoctor => {
            let t = if anim { time } else { 1.4 };
            let checks = [("Duplicates", "0"), ("Broken refs", "0"), ("Empty folders", "0")];
            let mut left = col().grow(1.15).min_w(0.0).h_full().justify_center().gap(8.0);
            for (i, (label, count)) in checks.iter().enumerate() {
                let phase = ((t * 0.6) - i as f32 * 0.25).rem_euclid(2.2);
                let check_t = if phase < 0.2 {
                    0.0
                } else if phase < 0.5 {
                    Curve::Ios.at((phase - 0.2) / 0.3)
                } else if phase < 1.65 {
                    1.0
                } else if phase < 1.95 {
                    1.0 - Curve::Ios.at((phase - 1.65) / 0.3)
                } else {
                    0.0
                };
                left = left.child(
                    row()
                        .w_full()
                        .h(40.0)
                        .px(11.0)
                        .gap(9.0)
                        .radius(10.0)
                        .align_center()
                        .justify_between()
                        .bg(surface())
                        .stroke(1.0, border_subtle().lerp(accent().with_alpha(0.38), check_t))
                        .child(
                            row()
                                .gap(8.0)
                                .align_center()
                                .child(
                                    row()
                                        .size(18.0, 18.0)
                                        .radius(9.0)
                                        .center()
                                        .no_shrink()
                                        .bg(pill_active().lerp(accent(), check_t))
                                        .child_if(check_t > 0.5, || icon("check", 10.0, accent_ink())),
                                )
                                .child(text(*label, bold(12.0, text_secondary().lerp(text_color(), check_t)).lines(1))),
                        )
                        .child(text_raw((*count).to_string(), bold(11.5, text_tertiary()).tabular())),
                );
            }

            let right = col()
                .grow(1.0)
                .min_w(0.0)
                .h_full()
                .p(14.0)
                .gap(12.0)
                .radius(14.0)
                .bg(surface())
                .stroke(1.0, accent().with_alpha(0.35))
                .justify_between()
                .child(
                    row()
                        .gap(10.0)
                        .align_center()
                        .child(
                            row()
                                .size(34.0, 34.0)
                                .radius(10.0)
                                .center()
                                .no_shrink()
                                .bg(accent().with_alpha(0.16))
                                .child(icon("download", 16.0, accent())),
                        )
                        .child(
                            col()
                                .grow(1.0)
                                .min_w(0.0)
                                .gap(2.0)
                                .child(text_raw("natki-backup.json", bold(12.0, text_color()).lines(1)))
                                .child(text("Backup v2 · Folders", font(11.0, text_secondary()).lines(1))),
                        ),
                )
                .child(
                    col()
                        .gap(8.0)
                        .child(div().w_full().h(5.0).radius(2.5).bg(pill_active()).child(div().w_pct(0.84).h(5.0).radius(2.5).bg(accent())))
                        .child(
                            row()
                                .gap(6.0)
                                .child(row().px(10.0).py(4.0).radius(999.0).bg(accent()).child(text("Merge", bold(11.0, accent_ink()))))
                                .child(row().px(10.0).py(4.0).radius(999.0).bg(pill_active()).child(text("Replace", bold(11.0, text_secondary())))),
                        ),
                );

            row().w_full().h_full().p(12.0).gap(12.0).align_center().child(left).child(right)
        }
        TourStage::DesktopCli => {
            let t = if anim { time } else { 0.8 };
            let pct = if anim { (32.0 + ((t * 0.45).sin() * 0.5 + 0.5) * 48.0).round() as u32 } else { 54 };
            let json_line = format!("{{\"class\":\"playing\",\"percentage\":{pct}}}");

            let cli_card = col()
                .grow(1.25)
                .min_w(0.0)
                .h_full()
                .p(14.0)
                .gap(10.0)
                .radius(14.0)
                .bg(surface())
                .stroke(1.0, border_glass())
                .justify_between()
                .child(
                    row()
                        .w_full()
                        .align_center()
                        .justify_between()
                        .child(text_raw("natki ctl status --watch", bold(11.5, text_color()).lines(1)))
                        .child(
                            row()
                                .px(7.0)
                                .py(2.0)
                                .radius(999.0)
                                .bg(pill_active())
                                .child(text("Waybar JSON", bold(9.5, accent()))),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .p(10.0)
                        .radius(10.0)
                        .bg(panel())
                        .stroke(1.0, border_subtle())
                        .child(text_raw(json_line, font(11.0, text_secondary()).tabular().lines(1))),
                )
                .child(
                    div()
                        .w_full()
                        .h(5.0)
                        .radius(2.5)
                        .bg(pill_active())
                        .child(div().w_pct(pct as f32 / 100.0).h(5.0).radius(2.5).bg(accent())),
                );

            let side = col()
                .grow(0.95)
                .min_w(0.0)
                .h_full()
                .justify_center()
                .gap(10.0)
                .child(
                    row()
                        .w_full()
                        .p(12.0)
                        .gap(9.0)
                        .radius(12.0)
                        .align_center()
                        .bg(surface())
                        .stroke(1.0, accent().with_alpha(0.32))
                        .child(
                            div()
                                .size(8.0, 8.0)
                                .radius(4.0)
                                .no_shrink()
                                .bg(accent()),
                        )
                        .child(
                            col()
                                .grow(1.0)
                                .min_w(0.0)
                                .gap(1.0)
                                .child(text("Discord", bold(12.0, text_color()).lines(1)))
                                .child(text("Rich Presence active", font(10.5, text_secondary()).lines(1))),
                        ),
                )
                .child(
                    row()
                        .w_full()
                        .p(12.0)
                        .gap(9.0)
                        .radius(12.0)
                        .align_center()
                        .bg(surface())
                        .stroke(1.0, border_subtle())
                        .child(icon("update", 14.0, text_secondary()))
                        .child(text("Reset Audio Lab", bold(12.0, text_color()).lines(1))),
                );

            row().w_full().h_full().p(12.0).gap(12.0).align_center().child(cli_card).child(side)
        }
    };
    stage_frame(236.0, true, inner)
}

fn draw_spotlight(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, w: f32, h: f32, time: f32) {
    // handle spotlight clicks/keys before computing open flag so close starts fading on this frame with zero flash
    if let Some(spot) = shell.tour.spotlight.as_mut() {
        let step_count = spot.steps.len();
        let idx = spot.index.min(step_count.saturating_sub(1));
        let key_prev = ui.input.text_ops.iter().any(|op| matches!(op, TextOp::MoveLeft { .. }));
        let key_next = ui.input.text_ops.iter().any(|op| matches!(op, TextOp::MoveRight { .. }));
        if ui.clicked(id("spot-close"))
            || ui.clicked(id("spot-scrim-t"))
            || ui.clicked(id("spot-scrim-b"))
            || ui.clicked(id("spot-scrim-l"))
            || ui.clicked(id("spot-scrim-r"))
        {
            shell.tour.close_spotlight();
            shell.lyrics_menu = None;
        } else if ui.clicked(id("spot-prev")) || key_prev {
            spot.prev();
        } else if ui.clicked(id("spot-next")) || key_next {
            if !spot.next() {
                shell.tour.close_spotlight();
                shell.lyrics_menu = None;
            }
        } else {
            for i in 0..step_count {
                if ui.clicked(id_at("spot-dot", i)) && i != idx {
                    spot.index = i;
                    break;
                }
            }
        }
    }

    let anim = animations_enabled(&shell.settings);
    let dur = if !anim {
        0.0
    } else if shell.tour.spotlight.is_some() {
        0.28
    } else {
        0.20
    };
    let open = ui.flag(id("spot-open"), shell.tour.spotlight.is_some(), dur);
    if open < 0.001 {
        if shell.tour.spotlight.is_none() {
            shell.tour.last_spot = None;
        }
        return;
    }

    let interactive = shell.tour.spotlight.is_some();
    let (step, idx, step_count, active_cutout) = if let Some(spot) = shell.tour.spotlight.as_mut() {
        let step_count = spot.steps.len();
        let idx = spot.index.min(step_count.saturating_sub(1));
        let Some(&step) = spot.current() else {
            return;
        };

        // auto-open lyrics menu when a spotlight step points inside it
        if step.open_lyrics_menu && shell.lyrics_menu.is_none() && shell.current.is_some() && spot.opened_lyrics_for_step != Some(idx) {
            spot.opened_lyrics_for_step = Some(idx);
            lyrics_menu::open(shell, id("pane-lyrics-src"));
        }

        let Some(spot) = shell.tour.spotlight.as_mut() else {
            return;
        };

        // locate target widget
        let raw_target = ui
            .rect(step.target.resolve())
            .or_else(|| step.fallback.and_then(|f| ui.rect(f.resolve())));

        let mut padded_rect: Option<Rect> = None;
        if let Some(tr) = raw_target {
            let target_visible = if step.scroll_in_settings && shell.settings_ui.open {
                let scroll_id = id_at("sp-pane", shell.settings_ui.category as usize);
                if let Some(vp) = ui.rect(scroll_id) {
                    if tr.y + tr.h > vp.y + vp.h - 36.0 {
                        let delta = (tr.y + tr.h) - (vp.y + vp.h - 68.0);
                        ui.nudge_scroll(scroll_id, delta);
                    } else if tr.y < vp.y + 36.0 {
                        let delta = tr.y - (vp.y + 68.0);
                        ui.nudge_scroll(scroll_id, delta);
                    }
                    tr.y + tr.h > vp.y + 8.0 && tr.y < vp.y + vp.h - 8.0 && tr.w > 4.0 && tr.h > 4.0
                } else {
                    tr.w > 4.0 && tr.h > 4.0 && tr.y + tr.h > 0.0 && tr.y < h
                }
            } else {
                tr.w > 4.0 && tr.h > 4.0 && tr.y + tr.h > 0.0 && tr.y < h && tr.x + tr.w > 0.0 && tr.x < w
            };

            if target_visible {
                let pad = 8.0;
                let cx = (tr.x - pad).clamp(8.0, (w - 24.0).max(8.0));
                let cy = (tr.y - pad).clamp(8.0, (h - 24.0).max(8.0));
                let cw = (tr.w + pad * 2.0).clamp(24.0, (w - cx - 8.0).max(24.0));
                let ch = (tr.h + pad * 2.0).clamp(24.0, (h - cy - 8.0).max(24.0));
                padded_rect = Some(Rect::new(cx, cy, cw, ch));
            }
        }

        let dt = ui.dt().min(0.05);
        let mut active_cutout = None;
        if let Some(target) = padded_rect {
            if !anim || !spot.has_cutout {
                spot.cutout_x = Spring::at(target.x);
                spot.cutout_y = Spring::at(target.y);
                spot.cutout_w = Spring::at(target.w);
                spot.cutout_h = Spring::at(target.h);
                spot.has_cutout = true;
            } else {
                spot.cutout_x.step(target.x, 260.0, 0.86, dt);
                spot.cutout_y.step(target.y, 260.0, 0.86, dt);
                spot.cutout_w.step(target.w, 260.0, 0.86, dt);
                spot.cutout_h.step(target.h, 260.0, 0.86, dt);
                if !spot.cutout_x.settled(target.x)
                    || !spot.cutout_y.settled(target.y)
                    || !spot.cutout_w.settled(target.w)
                    || !spot.cutout_h.settled(target.h)
                {
                    ui.keep_moving();
                }
            }
            active_cutout = Some(Rect::new(spot.cutout_x.x, spot.cutout_y.x, spot.cutout_w.x.max(20.0), spot.cutout_h.x.max(20.0)));
        } else {
            spot.has_cutout = false;
        }
        shell.tour.last_spot = Some((step, idx, step_count, active_cutout));
        (step, idx, step_count, active_cutout)
    } else if let Some(last) = shell.tour.last_spot {
        last
    } else {
        return;
    };
    let _ = interactive;

    let scrim_col = Color::BLACK.with_alpha(0.56 * open);
    if let Some(c) = active_cutout {
        let top = Rect::new(0.0, 0.0, w, c.y.max(0.0));
        let bot_y = (c.y + c.h).min(h);
        let bot = Rect::new(0.0, bot_y, w, (h - bot_y).max(0.0));
        let left = Rect::new(0.0, c.y, c.x.max(0.0), c.h);
        let right_x = (c.x + c.w).min(w);
        let right = Rect::new(right_x, c.y, (w - right_x).max(0.0), c.h);
        for (sid, r) in [
            (id("spot-scrim-t"), top),
            (id("spot-scrim-b"), bot),
            (id("spot-scrim-l"), left),
            (id("spot-scrim-r"), right),
        ] {
            if r.w > 0.5 && r.h > 0.5 {
                scene.fill(r, 0.0, scrim_col);
                ui.render(scene, text_system, div().id(sid).w_full().h_full(), r);
            }
        }
        let pulse = if anim { 0.55 + 0.45 * (time * 3.0).sin() } else { 0.85 };
        scene.soft(c, 16.0, 12.0, accent().with_alpha(0.24 * open * pulse));
        scene.stroke(c, 16.0, 2.0, accent().with_alpha(0.88 * open));
    } else {
        let full = Rect::new(0.0, 0.0, w, h);
        scene.fill(full, 0.0, scrim_col);
        ui.render(scene, text_system, div().id(id("spot-scrim-t")).w_full().h_full(), full);
    }

    // smart popover placement around cutout
    let card_w = 336.0f32.min((w - 32.0).max(260.0));
    let card_h = 178.0f32;
    let margin = 16.0;
    let gap = 14.0;
    let (card_x, card_y) = if let Some(c) = active_cutout {
        let center_x = (c.x + c.w * 0.5 - card_w * 0.5).clamp(margin, (w - card_w - margin).max(margin));
        let center_y = (c.y + c.h * 0.5 - card_h * 0.5).clamp(margin, (h - card_h - margin).max(margin));
        if c.y + c.h + gap + card_h <= h - margin {
            (center_x, c.y + c.h + gap)
        } else if c.y - gap - card_h >= margin {
            (center_x, c.y - gap - card_h)
        } else if c.x + c.w + gap + card_w <= w - margin {
            (c.x + c.w + gap, center_y)
        } else if c.x - gap - card_w >= margin {
            (c.x - gap - card_w, center_y)
        } else {
            ((w - card_w) * 0.5, (h - card_h) * 0.5)
        }
    } else {
        ((w - card_w) * 0.5, (h - card_h) * 0.5)
    };
    let card_rect = Rect::new(
        card_x.clamp(margin, (w - card_w - margin).max(margin)),
        card_y.clamp(margin, (h - card_h - margin).max(margin)),
        card_w,
        card_h,
    );

    let close_id = id("spot-close");
    let close_h = hover(ui, close_id);
    let close_p = bounce(ui, close_id, 1.0, 0.92);
    let prev_id = id("spot-prev");
    let prev_h = hover(ui, prev_id);
    let prev_p = bounce(ui, prev_id, 1.0, 0.95);
    let next_id = id("spot-next");
    let next_h = hover(ui, next_id);
    let next_p = bounce(ui, next_id, 1.02, 0.95);
    let is_last = idx + 1 >= step_count;

    let active_dot = Some(id_at("spot-dot", idx));
    let dot_drop = droplet(ui, id("spot-dot-drop"), active_dot, None, DropletStyle::accent(999.0));
    let mut dots = row().gap(5.0).align_center().child(dot_drop.layer);
    for i in 0..step_count {
        let did = id_at("spot-dot", i);
        let active = i == idx;
        let dot_t = ui.active_t(sub(did, 1), active);
        let bg = if active && !dot_drop.active_drawn {
            accent()
        } else if active {
            Color::TRANSPARENT
        } else {
            text_tertiary().with_alpha(0.45)
        };
        dots = dots.child(div().id(did).w(6.0 + 10.0 * dot_t).h(6.0).radius(999.0).bg(bg));
    }

    let card = col()
        .id(id("spot-card"))
        .w_full()
        .h_full()
        .p(16.0)
        .gap(10.0)
        .radius(panel_radius())
        .bg(panel())
        .stroke(1.0, border_glass())
        .shadow(18.0, 48.0, Color::BLACK.with_alpha(0.55 * open * open))
        .opacity(open)
        .scale(0.96 + 0.04 * open)
        .child(
            row()
                .w_full()
                .no_shrink()
                .align_center()
                .gap(9.0)
                .child(
                    row()
                        .size(28.0, 28.0)
                        .radius(14.0)
                        .center()
                        .no_shrink()
                        .bg(accent().with_alpha(0.16))
                        .child(icon(step.glyph, 13.0, accent())),
                )
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .child(text(step.title, bold(13.5, text_color()).lines(1)))
                        .child(text(format!("{} / {}", idx + 1, step_count), font(11.0, text_tertiary()))),
                )
                .child(
                    row()
                        .id(close_id)
                        .size(26.0, 26.0)
                        .radius(13.0)
                        .center()
                        .no_shrink()
                        .bg(surface().lerp(surface_hover(), close_h))
                        .stroke(1.0, border_subtle())
                        .scale(close_p)
                        .child(icon("close", 12.0, text_color())),
                ),
        )
        .child(
            text(step.body, font(12.5, text_secondary()).line_height(1.42))
                .grow(1.0)
                .min_h(0.0),
        )
        .child(
            row()
                .w_full()
                .no_shrink()
                .justify_between()
                .align_center()
                .gap(8.0)
                .child(dots)
                .child(
                    row()
                        .gap(6.0)
                        .align_center()
                        .no_shrink()
                        .child_if(idx > 0, || {
                            row()
                                .id(prev_id)
                                .h(28.0)
                                .px(11.0)
                                .radius(14.0)
                                .center()
                                .bg(surface().lerp(surface_hover(), prev_h))
                                .stroke(1.0, border_subtle())
                                .scale(prev_p)
                                .child(text("Back", bold(11.5, text_secondary().lerp(text_color(), prev_h))))
                        })
                        .child(
                            row()
                                .id(next_id)
                                .h(28.0)
                                .px(13.0)
                                .radius(14.0)
                                .center()
                                .bg(accent().with_alpha(0.90 + 0.10 * next_h))
                                .scale(next_p)
                                .child(text(if is_last { "Got it" } else { "Continue" }, bold(11.5, accent_ink()))),
                        ),
                ),
        );

    ui.render(scene, text_system, card, card_rect);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_tour_slides_reference_valid_spotlight_decks() {
        for slide in TOUR_SLIDES {
            let deck = find_deck(slide.spotlight_deck);
            assert!(deck.is_some(), "missing spotlight deck '{}' for slide '{}'", slide.spotlight_deck, slide.id);
            assert!(!deck.unwrap().steps.is_empty());
        }
    }

    #[test]
    fn find_deck_resolves_every_registered_deck_and_rejects_unknown() {
        let ids = deck_ids();
        assert!(ids.len() >= 10);
        for name in ids {
            assert!(find_deck(name).is_some());
        }
        assert!(find_deck("does-not-exist").is_none());
    }

    #[test]
    fn tour_and_spotlight_navigation_clamps_and_closes_cleanly() {
        let mut ui = TourUi::default();
        assert!(!ui.is_open());

        ui.open_tour(1.0);
        assert!(ui.tour_open);
        assert_eq!(ui.slide, 0);

        ui.start_custom_spotlight(DECK_AUDIOLAB.to_vec());
        assert!(!ui.tour_open);
        let spot = ui.spotlight.as_mut().unwrap();
        assert!(!spot.prev());
        while spot.next() {}
        assert_eq!(spot.index, DECK_AUDIOLAB.len() - 1);
        assert!(spot.prev());
        ui.close_spotlight();
        assert!(!ui.is_open());
    }
}
