// interactive guide & help center: searchable monochrome glass overlay jumping straight to app screens and settings

use super::settings_prefs::animations_enabled;
use super::Shell;
use crate::gfx::{Color, Rect, Scene, TextSystem};
use crate::theme::{
    accent, bold, font, border_glass, border_subtle,
    panel, panel_radius, pill_active, surface, surface_hover, text_color, text_secondary,
};
use crate::ui::{col, div, icon, id, id_at, row, text, Ui};
use crate::widgets::{bounce, hover, text_field, TextFieldOpts};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum GuideTopic {
    #[default]
    QuickStart,
    AudioLab,
    BackupRecap,
    Library,
    OfflineSmart,
    MusicSync,
    Lyrics,
    Troubleshooting,
}

impl GuideTopic {
    pub(crate) const ALL: &'static [GuideTopic] = &[
        Self::QuickStart,
        Self::AudioLab,
        Self::BackupRecap,
        Self::Library,
        Self::OfflineSmart,
        Self::MusicSync,
        Self::Lyrics,
        Self::Troubleshooting,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::QuickStart => "Quick start",
            Self::AudioLab => "Audio Lab",
            Self::BackupRecap => "Backup & Recap",
            Self::Library => "Library & queue",
            Self::OfflineSmart => "Offline & Smart",
            Self::MusicSync => "Music Sync",
            Self::Lyrics => "Lyrics",
            Self::Troubleshooting => "Troubleshooting",
        }
    }

    fn icon_name(self) -> &'static str {
        match self {
            Self::QuickStart => "home",
            Self::AudioLab => "graphicEq",
            Self::BackupRecap => "chart",
            Self::Library => "library",
            Self::OfflineSmart => "download",
            Self::MusicSync => "update",
            Self::Lyrics => "lyrics",
            Self::Troubleshooting => "info",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum GuideAction {
    None,
    OpenTour,
    Spotlight(&'static str),
    ReplayOnboarding,
}

#[derive(Default)]
pub(crate) struct GuideUi {
    pub open: bool,
    pub topic: GuideTopic,
    pub search: String,
}

impl GuideUi {
    pub(crate) fn open_topic(&mut self, topic: GuideTopic) {
        self.open = true;
        self.topic = topic;
        self.search.clear();
    }

    pub(crate) fn toggle(&mut self) {
        if self.open {
            self.open = false;
        } else {
            self.open = true;
        }
    }

    pub(crate) fn close(&mut self) {
        self.open = false;
    }
}

struct GuideCard {
    topic: GuideTopic,
    glyph: &'static str,
    title: &'static str,
    body: &'static str,
    keywords: &'static str,
    cta: Option<(&'static str, GuideAction)>,
}

const CARDS: &[GuideCard] = &[
    GuideCard {
        topic: GuideTopic::QuickStart,
        glyph: "search",
        title: "Play any song instantly",
        body: "Search is built in with YouTube Music — no account needed. Click any song to play, or paste a YouTube link directly into Search.",
        keywords: "search play youtube link quick start",
        cta: Some(("Guide me", GuideAction::Spotlight("search"))),
    },
    GuideCard {
        topic: GuideTopic::QuickStart,
        glyph: "grid",
        title: "Home & Recap",
        body: "Quick-resume your playlists from Bento tiles on Home, explore the featured banner, and open Recap to view listening habits, streaks, peak hours, and export a shareable PNG card.",
        keywords: "home banner bento recap insights png export",
        cta: Some(("Guide me", GuideAction::Spotlight("recap"))),
    },
    GuideCard {
        topic: GuideTopic::QuickStart,
        glyph: "play",
        title: "Full Player, Focus mode & shortcuts",
        body: "Click the cover to open Full Player with the audio-reactive visualizer or switch to Focus mode for a clock and Pomodoro timer. Shortcuts: Space, Ctrl+K, Ctrl+F, Ctrl+L, Ctrl+P, Ctrl++/Ctrl+-/Ctrl+0, Esc.",
        keywords: "shortcut keyboard space full player focus pomodoro visualizer seek bar zoom",
        cta: None,
    },
    GuideCard {
        topic: GuideTopic::AudioLab,
        glyph: "graphicEq",
        title: "20-Band Parametric EQ & AutoEq",
        body: "Dial in up to 20 filters, import EqualizerAPO profiles, or apply offline AutoEq headphone curves right inside Audio Lab.",
        keywords: "audio lab eq parametric autoeq equalizerapo headphone filter preset",
        cta: Some(("Guide me", GuideAction::Spotlight("audiolab"))),
    },
    GuideCard {
        topic: GuideTopic::AudioLab,
        glyph: "volume",
        title: "Spatial, Volume Curve & Signal Path",
        body: "Inspect every active DSP stage live, enable BS2B crossfeed or 8D/Reverb, shape a smooth logarithmic volume curve with max-volume protection, and save named FX mixes you can search and organize.",
        keywords: "spatial crossfeed reverb 8d volume curve limiter signal path fx preset",
        cta: Some(("Guide me", GuideAction::Spotlight("audiolab_fx"))),
    },
    GuideCard {
        topic: GuideTopic::BackupRecap,
        glyph: "download",
        title: "Backup & Restore v2",
        body: "Export or import playlists, liked songs, settings, and Audio Lab presets with a full preview first. Choose Merge or Replace safely with automatic snapshots.",
        keywords: "backup restore export import preview merge replace snapshot json",
        cta: Some(("Guide me", GuideAction::Spotlight("backup"))),
    },
    GuideCard {
        topic: GuideTopic::BackupRecap,
        glyph: "chart",
        title: "Listening Recap & PNG Cards",
        body: "Review your listening vibe, top tracks, streaks, and 24-hour rhythm, then export a crisp 4:5 PNG card to share.",
        keywords: "recap insights story receipt palette theme png export share stats",
        cta: Some(("Guide me", GuideAction::Spotlight("recap"))),
    },
    GuideCard {
        topic: GuideTopic::Library,
        glyph: "library",
        title: "Organize playlists & Liked songs",
        body: "Save external albums or playlists into Library, pin favorites, filter or sort by title/artist/duration, and hold-to-drag rows to reorder.",
        keywords: "playlist liked pin sort filter drag reorder library",
        cta: Some(("Guide me", GuideAction::Spotlight("library"))),
    },
    GuideCard {
        topic: GuideTopic::Library,
        glyph: "folder",
        title: "Play local audio files",
        body: "Add music folders or individual files from your computer to play offline alongside your library with zero network requests.",
        keywords: "local files folder mp3 flac opus offline",
        cta: Some(("Guide me", GuideAction::Spotlight("local"))),
    },
    GuideCard {
        topic: GuideTopic::Library,
        glyph: "link",
        title: "Self-hosted Media Servers",
        body: "Connect OpenSubsonic (Navidrome, Gonic, LMS, Ampache), Jellyfin, or Emby in Settings to browse and stream your personal server library with direct play and synced lyrics.",
        keywords: "media server opensubsonic subsonic navidrome gonic lms ampache jellyfin emby self hosted",
        cta: Some(("Guide me", GuideAction::Spotlight("media_servers"))),
    },
    GuideCard {
        topic: GuideTopic::OfflineSmart,
        glyph: "download",
        title: "Manual offline downloads",
        body: "Click the download icon next to the heart on the player bar, or use Download all inside playlists and Library to keep tracks permanently.",
        keywords: "offline download all save manual",
        cta: Some(("Guide me", GuideAction::Spotlight("offline"))),
    },
    GuideCard {
        topic: GuideTopic::OfflineSmart,
        glyph: "download",
        title: "Smart Downloads",
        body: "Turn on Smart Downloads in Settings -> Storage to quietly cache recent and liked tracks within your song or GB cap. Promote any song with Keep permanently.",
        keywords: "smart downloads cache lru auto storage limit",
        cta: Some(("Guide me", GuideAction::Spotlight("offline"))),
    },
    GuideCard {
        topic: GuideTopic::MusicSync,
        glyph: "update",
        title: "Sync Spotify, Apple Music & YouTube Music",
        body: "Open Music Sync from the sidebar to sign in, paste a public playlist link, or import CSV/JSON/XML. Playlist covers sync automatically without replacing custom art.",
        keywords: "sync spotify apple music youtube music csv import",
        cta: Some(("Guide me", GuideAction::Spotlight("sync"))),
    },
    GuideCard {
        topic: GuideTopic::MusicSync,
        glyph: "check",
        title: "Review unmatched or low-confidence tracks",
        body: "Songs without a high-confidence match appear under Needs review with cover art, inline audio preview, and 1-click pinning so you pick the exact version.",
        keywords: "needs review unmatched low confidence preview pin",
        cta: Some(("Guide me", GuideAction::Spotlight("sync"))),
    },
    GuideCard {
        topic: GuideTopic::Lyrics,
        glyph: "lyrics",
        title: "Synced lyrics, Auto-sync & .lrc",
        body: "Open Lyrics from the bottom bar for word-by-word synced lines. Use the source menu to run Vocal Auto-sync, adjust ±0.1s offset, import a local .lrc/.txt file, or paste lyrics straight from the clipboard.",
        keywords: "lyrics lrc txt paste clipboard import synced romanize provider autosync offset",
        cta: Some(("Guide me", GuideAction::Spotlight("lyrics"))),
    },
    GuideCard {
        topic: GuideTopic::Troubleshooting,
        glyph: "swap",
        title: "Fix YouTube bot checks",
        body: "Sign in to YouTube Music for playback, pin IPv4 or IPv6 under Network & YouTube Session, add an HTTP or SOCKS5 proxy, or connect a local PoToken server for guest mode.",
        keywords: "bot check ipv4 ipv6 network proxy socks5 potoken vpn error 403 429",
        cta: Some(("Guide me", GuideAction::Spotlight("network"))),
    },
    GuideCard {
        topic: GuideTopic::Troubleshooting,
        glyph: "download",
        title: "Reset session or play offline",
        body: "Use Reset session under Settings -> Advanced to clear cached visitor IDs and stream links. While YouTube cools down, switch to downloaded tracks, local files, or an enabled source module.",
        keywords: "cooldown wait offline local bot retry blocked reset session module fallback",
        cta: Some(("Guide me", GuideAction::Spotlight("network"))),
    },
];

fn matching_cards(topic: GuideTopic, query: &str) -> Vec<&'static GuideCard> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return CARDS.iter().filter(|c| c.topic == topic).collect();
    }
    CARDS
        .iter()
        .filter(|c| {
            let title_tr = crate::i18n::tr(c.title.into()).to_lowercase();
            let body_tr = crate::i18n::tr(c.body.into()).to_lowercase();
            let topic_tr = crate::i18n::tr(c.topic.label().into()).to_lowercase();
            c.title.to_lowercase().contains(&q)
                || c.body.to_lowercase().contains(&q)
                || c.keywords.contains(&q)
                || title_tr.contains(&q)
                || body_tr.contains(&q)
                || topic_tr.contains(&q)
        })
        .collect()
}

pub(super) fn draw(
    shell: &mut Shell,
    ui: &mut Ui,
    scene: &mut Scene,
    text_system: &mut TextSystem,
    w: f32,
    h: f32,
) -> GuideAction {
    let mut action = GuideAction::None;
    if shell.guide.open && (ui.clicked(id("guide-scrim")) || ui.clicked(id("guide-close"))) {
        shell.guide.close();
    } else if shell.guide.open && ui.clicked(id("guide-whats-new")) {
        shell.guide.close();
        action = GuideAction::OpenTour;
    } else if shell.guide.open && ui.clicked(id("guide-replay")) {
        shell.guide.close();
        action = GuideAction::ReplayOnboarding;
    }

    let anim = animations_enabled(&shell.settings);
    let dur = if !anim {
        0.0
    } else if shell.guide.open {
        0.32
    } else {
        0.24
    };
    let open = ui.flag(id("guide-sheet"), shell.guide.open, dur);
    if open < 0.001 {
        return action;
    }

    let full = Rect::new(0.0, 0.0, w, h);
    scene.fill(full, 0.0, Color::BLACK.with_alpha(0.56 * open));
    ui.render(scene, text_system, div().id(id("guide-scrim")).w_full().h_full(), full);

    let panel_w = (w - 48.0).clamp(320.0, 820.0);
    let panel_h = (h - 72.0).clamp(360.0, 580.0);
    let narrow = panel_w < 660.0;

    let tour_id = id("guide-whats-new");
    let tour_h = hover(ui, tour_id);
    let tour_p = bounce(ui, tour_id, 1.0, 0.95);
    let replay_id = id("guide-replay");
    let replay_h = hover(ui, replay_id);
    let replay_p = bounce(ui, replay_id, 1.0, 0.95);
    let close_id = id("guide-close");
    let close_h = hover(ui, close_id);
    let close_p = bounce(ui, close_id, 1.0, 0.92);

    let header = row()
        .w_full()
        .no_shrink()
        .justify_between()
        .align_center()
        .gap(12.0)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text("Guide & Help", bold(20.0, text_color()).tracking(-0.02)))
                .child(text("Shortcuts, offline playback, sync, and troubleshooting", font(12.5, text_secondary()))),
        )
        .child(
            row()
                .gap(8.0)
                .align_center()
                .no_shrink()
                .child(
                    row()
                        .id(tour_id)
                        .h(32.0)
                        .px(12.0)
                        .gap(6.0)
                        .radius(16.0)
                        .align_center()
                        .bg(surface().lerp(surface_hover(), tour_h))
                        .stroke(1.0, border_subtle())
                        .scale(tour_p)
                        .child(icon("info", 13.0, text_color()))
                        .child(text("What's new", bold(12.5, text_color()))),
                )
                .child(
                    row()
                        .id(replay_id)
                        .h(32.0)
                        .px(12.0)
                        .gap(6.0)
                        .radius(16.0)
                        .align_center()
                        .bg(surface().lerp(surface_hover(), replay_h))
                        .stroke(1.0, border_subtle())
                        .scale(replay_p)
                        .child(icon("update", 13.0, text_color()))
                        .child(text("Onboarding", bold(12.5, text_color()))),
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
                ),
        );

    let (search_el, _, _) = text_field(
        ui,
        id("guide-search"),
        &mut shell.guide.search,
        TextFieldOpts {
            placeholder: "Search help topics...",
            icon: Some("search"),
            clearable: true,
            height: 36.0,
            radius: 18.0,
            ..TextFieldOpts::default()
        },
    );

    let searching = !shell.guide.search.trim().is_empty();
    let cards = matching_cards(shell.guide.topic, &shell.guide.search);

    let active_topic_id = (!searching)
        .then(|| GuideTopic::ALL.iter().position(|t| *t == shell.guide.topic))
        .flatten()
        .map(|i| id_at("guide-topic", i));
    let topic_drop = crate::ui::droplet(ui, id("guide-topic-drop"), active_topic_id, None, crate::ui::DropletStyle::subtle(10.0));
    let mut topic_list = if narrow {
        row().w_full().wrap().gap(6.0).child(topic_drop.layer)
    } else {
        col().w(184.0).no_shrink().gap(4.0).child(topic_drop.layer)
    };
    for (i, topic) in GuideTopic::ALL.iter().enumerate() {
        let tid = id_at("guide-topic", i);
        if shell.guide.open && ui.clicked(tid) {
            shell.guide.topic = *topic;
            shell.guide.search.clear();
        }
        let active = !searching && shell.guide.topic == *topic;
        let on_t = ui.active_t(tid, active);
        let lit = hover(ui, tid);
        let p = bounce(ui, tid, 1.0, 0.96);
        let fg = text_secondary().lerp(text_color(), on_t.max(lit));
        let bg = if active && !topic_drop.active_drawn {
            pill_active()
        } else if active {
            Color::TRANSPARENT
        } else {
            surface_hover().with_alpha(lit * 0.7 * (1.0 - on_t))
        };
        let item = row()
            .id(tid)
            .h(34.0)
            .px(12.0)
            .gap(8.0)
            .radius(10.0)
            .align_center()
            .bg(bg)
            .scale(p)
            .child(icon(topic.icon_name(), 14.0, fg))
            .child(text(topic.label(), bold(13.0, fg).lines(1)));
        topic_list = topic_list.child(if narrow { item } else { item.w_full() });
    }

    let mut list_col = col().w_full().gap(10.0).pad(0.0, 4.0, 4.0, 0.0);
    if cards.is_empty() {
        list_col = list_col.child(
            col()
                .w_full()
                .p(24.0)
                .radius(14.0)
                .bg(surface())
                .stroke(1.0, border_subtle())
                .align_center()
                .gap(6.0)
                .child(icon("search", 20.0, text_secondary()))
                .child(text("No help topics match that.", bold(13.5, text_color()))),
        );
    } else {
        for (i, card) in cards.iter().enumerate() {
            let mut body_col = col()
                .w_full()
                .p(16.0)
                .gap(8.0)
                .radius(14.0)
                .bg(surface())
                .stroke(1.0, border_subtle())
                .no_shrink()
                .child(
                    row()
                        .w_full()
                        .align_center()
                        .gap(10.0)
                        .child(
                            row()
                                .size(30.0, 30.0)
                                .radius(15.0)
                                .center()
                                .no_shrink()
                                .bg(surface_hover())
                                .child(icon(card.glyph, 14.0, text_color())),
                        )
                        .child(text(card.title, bold(14.5, text_color())).grow(1.0).min_w(0.0)),
                )
                .child(text(card.body, font(13.0, text_secondary()).line_height(1.42)));

            if let Some((cta_label, cta_action)) = card.cta {
                let bid = id_at("guide-cta", i);
                if shell.guide.open && ui.clicked(bid) {
                    shell.guide.close();
                    action = cta_action;
                }
                let bh = hover(ui, bid);
                let bp = bounce(ui, bid, 1.0, 0.95);
                body_col = body_col.child(
                    row().w_full().margin(4.0, 0.0, 0.0, 0.0).child(
                        row()
                            .id(bid)
                            .h(30.0)
                            .px(13.0)
                            .gap(6.0)
                            .radius(15.0)
                            .align_center()
                            .bg(surface().lerp(surface_hover(), bh))
                            .stroke(1.0, border_subtle())
                            .scale(bp)
                            .child(text(cta_label, bold(12.5, text_color()).lines(1)))
                            .child(icon("arrowRight", 12.0, accent())),
                    ),
                );
            }
            list_col = list_col.child(body_col);
        }
    }

    let scroll_area = div()
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .h_full()
        .scroll_y(id("guide-scroll"))
        .child(list_col);

    let body = if narrow {
        col().grow(1.0).min_h(0.0).w_full().gap(12.0).child(topic_list).child(scroll_area)
    } else {
        row().grow(1.0).min_h(0.0).w_full().gap(16.0).child(topic_list).child(scroll_area)
    };

    let panel = col()
        .id(id("guide-panel"))
        .w(panel_w)
        .h(panel_h)
        .p(20.0)
        .gap(14.0)
        .radius(panel_radius())
        .bg(panel())
        .stroke(1.0, border_glass())
        .shadow(24.0, 64.0, Color::BLACK.with_alpha(0.55 * open * open))
        .opacity(open)
        .scale(0.95 + 0.05 * open)
        .offset(0.0, 12.0 * (1.0 - open))
        .child(header)
        .child(search_el)
        .child(body);

    ui.render(scene, text_system, row().w_full().h_full().center().child(panel), full);
    action
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matching_cards_filters_by_topic_and_search_keywords() {
        let qs = matching_cards(GuideTopic::QuickStart, "");
        assert!(qs.iter().all(|c| c.topic == GuideTopic::QuickStart));
        assert!(!qs.is_empty());

        let ipv4 = matching_cards(GuideTopic::QuickStart, "ipv4");
        assert!(ipv4.iter().any(|c| c.topic == GuideTopic::Troubleshooting));

        let smart = matching_cards(GuideTopic::QuickStart, "smart");
        assert!(smart.iter().any(|c| c.topic == GuideTopic::OfflineSmart));

        let lyrics = matching_cards(GuideTopic::QuickStart, "lrc");
        assert!(lyrics.iter().any(|c| c.topic == GuideTopic::Lyrics));

        let autoeq = matching_cards(GuideTopic::QuickStart, "autoeq");
        assert!(autoeq.iter().any(|c| c.topic == GuideTopic::AudioLab));

        let backup = matching_cards(GuideTopic::QuickStart, "backup");
        assert!(backup.iter().any(|c| c.topic == GuideTopic::BackupRecap));

        let recap = matching_cards(GuideTopic::QuickStart, "recap");
        assert!(recap.iter().any(|c| c.topic == GuideTopic::BackupRecap));

        assert!(matching_cards(GuideTopic::QuickStart, "zzzz-no-match").is_empty());
    }
}
