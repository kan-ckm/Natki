// the home page, a frameless full-bleed ambient hero banner and home shelves dissolving cleanly into PANEL

use super::artwork::CoverStyle;
use super::hero::{Hero, HeroAction, Personal};
use super::sections::{self, Kind, Look, Own, Row};
use super::shelves::{self, Frame};
use super::Covers;
use crate::backend::LOCAL_LIKED_ID;
use crate::gfx::{Color, Rect, Scene};
use crate::theme::{bold, font, accent, accent_ink, bg, border_subtle, panel, surface, surface_hover, text_color, text_secondary};
use crate::ui::{col, div, icon, id, row, text, El, Ui};
use crate::widgets::{bounce, hover};
use natki_core::library::{LibrarySnapshot, PlaylistSummary};
use natki_core::local::LocalTrack;
use natki_core::recommend::RowKind;
use natki_core::youtube::models::{FeedSection, HomePage, PlaylistItem, SongItem, YTItem};
use std::collections::{HashMap, HashSet};

pub enum Feed {
    Loading,
    Ready(HomePage),
    Failed,
}

pub struct Home {
    pub feed: Feed,
    pub hero: Hero,
    library: Option<LibrarySnapshot>,
    recommended: Recommended,
    offline_songs: Vec<SongItem>,
    offline_ids: HashSet<String>,
    smart_offline_ids: HashSet<String>,
    local_songs: Vec<SongItem>,
    // built once when the feed, library, offline/local tracks or recommendations change, never inside a frame
    rows: Vec<Row>,
    rows_built: bool,
    offline_rows: Vec<Row>,
}

// home's recommendation rows by kind as they arrive, put in the phone's order, and the video rows from the artists played most
#[derive(Default)]
struct Recommended {
    by_kind: HashMap<RowKind, Vec<FeedSection>>,
    categories: Vec<FeedSection>,
    // every row for the carousel, new releases from your artists first, then what grew from your songs, your genres and your artists
    picks: Vec<FeedSection>,
    live_shows: Vec<SongItem>,
    music_videos: Vec<SongItem>,
}

impl Home {
    pub fn new() -> Self {
        Self {
            feed: Feed::Loading,
            hero: Hero::new(greeting()),
            library: None,
            recommended: Recommended::default(),
            offline_songs: Vec::new(),
            offline_ids: HashSet::new(),
            smart_offline_ids: HashSet::new(),
            local_songs: Vec::new(),
            rows: Vec::new(),
            rows_built: false,
            offline_rows: Vec::new(),
        }
    }

    pub fn set_offline_songs(&mut self, songs: Vec<SongItem>, smart_ids: HashSet<String>) {
        self.offline_ids = songs.iter().map(|s| s.id.clone()).collect();
        self.smart_offline_ids = smart_ids;
        self.offline_songs = songs;
        self.rebuild_offline_rows();
    }

    pub fn set_local_tracks(&mut self, tracks: &[LocalTrack]) {
        self.local_songs = tracks.iter().map(LocalTrack::song).collect();
        self.rebuild_offline_rows();
    }

    pub fn playable_offline_songs(&self) -> Vec<SongItem> {
        let mut seen = HashSet::new();
        let mut out = Vec::with_capacity(self.offline_songs.len() + self.local_songs.len());
        for song in self.offline_songs.iter().chain(self.local_songs.iter()) {
            if seen.insert(song.id.clone()) {
                out.push(song.clone());
            }
        }
        out
    }

    // one kind of recommendation row landed, and an empty one is a failed request so the rows already shown stay
    pub fn set_recommended(&mut self, kind: RowKind, rows: Vec<FeedSection>) {
        if rows.is_empty() {
            return;
        }
        let r = &mut self.recommended;
        r.by_kind.insert(kind, rows);
        let of = |kind| r.by_kind.get(&kind).map_or(&[][..], Vec::as_slice);
        r.categories = sections::categories(of(RowKind::BecauseYouLike), of(RowKind::MoreLike), of(RowKind::YourGenre), of(RowKind::NewFromArtists), of(RowKind::NewGenre));
        let order = [RowKind::NewFromArtists, RowKind::BecauseYouLike, RowKind::YourGenre, RowKind::MoreLike, RowKind::NewGenre];
        r.picks = order.iter().flat_map(|&k| of(k).iter().cloned()).collect();
        self.rebuild_rows();
    }

    pub fn set_artist_videos(&mut self, live: Vec<SongItem>, music: Vec<SongItem>) {
        if !live.is_empty() {
            self.recommended.live_shows = live;
        }
        if !music.is_empty() {
            self.recommended.music_videos = music;
        }
        self.rebuild_rows();
    }

    // updates the hero greeting when the user sets a profile name in onboarding
    pub fn set_greeting_name(&mut self, name: &str) {
        let trimmed = name.trim();
        let next = if trimmed.is_empty() { greeting() } else { format!("Hello, {trimmed}") };
        self.hero.set_greeting(next);
    }

    // stores a new feed state and rebuilds the ordered rows once
    #[allow(dead_code)]
    pub fn set_feed(&mut self, feed: Feed) {
        self.feed = feed;
        self.rebuild_rows();
    }

    // stores a fresh library snapshot and rebuilds the ordered rows once
    #[allow(dead_code)]
    pub fn set_library(&mut self, snapshot: LibrarySnapshot) {
        self.library = Some(snapshot);
        self.rebuild_rows();
        self.rebuild_offline_rows();
    }

    fn rebuild_offline_rows(&mut self) {
        let mut rows = Vec::new();
        let mut ready_items = Vec::new();
        if let Some(snap) = &self.library {
            let offline_liked = snap.liked_songs.iter().filter(|s| self.offline_ids.contains(&s.id)).count();
            if offline_liked > 0 {
                ready_items.push(YTItem::Playlist(PlaylistItem {
                    id: LOCAL_LIKED_ID.to_string(),
                    title: "Liked songs".into(),
                    author: None,
                    song_count_text: Some(format!("{offline_liked} offline")),
                    thumbnail: snap
                        .liked_songs
                        .iter()
                        .find(|s| self.offline_ids.contains(&s.id) && !s.thumbnail.is_empty())
                        .map(|s| s.thumbnail.clone()),
                }));
            }
            for song in &snap.recent_songs {
                if self.offline_ids.contains(&song.id) || song.source.as_deref() == Some("local") {
                    ready_items.push(YTItem::Song(song.clone()));
                    if ready_items.len() >= 13 {
                        break;
                    }
                }
            }
        }
        if !ready_items.is_empty() {
            rows.push(Row {
                kind: Kind::RecentlyPlayed,
                look: Look::Covers,
                section: FeedSection {
                    title: "Ready offline".into(),
                    label: None,
                    thumbnail: None,
                    more_browse_id: None,
                    more_params: None,
                    items: ready_items,
                },
            });
        }
        if !self.offline_songs.is_empty() {
            rows.push(Row {
                kind: Kind::Feed(0),
                look: Look::Tracks,
                section: FeedSection {
                    title: "Downloaded".into(),
                    label: None,
                    thumbnail: None,
                    more_browse_id: None,
                    more_params: None,
                    items: self.offline_songs.iter().take(24).cloned().map(YTItem::Song).collect(),
                },
            });
        }
        if !self.local_songs.is_empty() {
            rows.push(Row {
                kind: Kind::Feed(1),
                look: Look::Tracks,
                section: FeedSection {
                    title: "Local music".into(),
                    label: None,
                    thumbnail: None,
                    more_browse_id: None,
                    more_params: None,
                    items: self.local_songs.iter().take(24).cloned().map(YTItem::Song).collect(),
                },
            });
        }
        if let Some(snap) = &self.library {
            let offline_playlists: Vec<YTItem> = snap
                .playlists
                .iter()
                .filter(|p| p.song_ids.iter().any(|sid| self.offline_ids.contains(sid)))
                .map(|p| YTItem::Playlist(playlist_card(p)))
                .collect();
            if !offline_playlists.is_empty() {
                rows.push(Row {
                    kind: Kind::YourPlaylists,
                    look: Look::Covers,
                    section: FeedSection {
                        title: "Your playlists".into(),
                        label: None,
                        thumbnail: None,
                        more_browse_id: None,
                        more_params: None,
                        items: offline_playlists,
                    },
                });
            }
        }
        self.offline_rows = rows;
    }

    fn rebuild_rows(&mut self) {
        let Feed::Ready(page) = &self.feed else {
            self.rows.clear();
            self.rows_built = false;
            return;
        };
        self.rows = arrange_rows(&page.sections, self.library.as_ref(), &self.recommended);
        self.rows_built = true;
    }

    // the first cover on the page, which colours the wash until something's picked
    pub fn first_cover(&self) -> Option<&str> {
        if let Some(url) = self.hero.active_cover() {
            return Some(url);
        }
        match &self.feed {
            Feed::Ready(page) => page.sections.iter().flat_map(|s| s.items.iter()).find_map(|i| i.thumbnail()),
            Feed::Failed => self
                .offline_songs
                .first()
                .or_else(|| self.local_songs.first())
                .map(|s| s.thumbnail.as_str())
                .filter(|u| !u.is_empty()),
            Feed::Loading => None,
        }
    }

    // updates the hero carousel cards, transitions, gacha spin, and swipe/click input
    pub fn update_hero(&mut self, ui: &Ui, viewport_h: f32, current: Option<&SongItem>, playing: bool, time: f32) -> HeroAction {
        let page = match &self.feed {
            Feed::Ready(p) => Some(p),
            _ => None,
        };
        let personal = match &self.library {
            Some(lib) => Personal { recent: lib.recent_songs.first().or(lib.on_repeat.as_ref()), gacha: &lib.gacha_pool, picks: &self.recommended.picks },
            None => Personal { picks: &self.recommended.picks, ..Personal::default() },
        };
        self.hero.sync(page, current, personal, time);
        let scroll_y = ui.scroll_offset(id("home"));
        let scroll_p = (scroll_y / Hero::height(viewport_h).max(1.0)).clamp(0.0, 1.0);
        self.hero.update(ui, current, playing, scroll_p, time)
    }

    // the frameless hero banner owns the full-bleed ambient backdrop and dissolve into PANEL
    pub fn backdrop(&self, _scene: &mut Scene, _area: Rect, _tint: Option<Color>) {}

    #[allow(clippy::too_many_arguments)]
    pub fn view<'a>(&'a self, ui: &mut Ui, covers: &mut Covers<'_>, frame: &Frame, viewport_h: f32, current: Option<&SongItem>, playing: bool, time: f32, show_guide: bool) -> El<'a> {
        let scroll_y = ui.scroll_offset(id("home"));
        let page = col().scroll_y(id("home")).w_full().h_full().pad(0.0, 0.0, frame.bottom, 0.0);
        match &self.feed {
            Feed::Loading => {
                let hero_h = Hero::height(viewport_h);
                let base_bg = if crate::system::MOBILE { bg() } else { panel() };
                page.child(div().w_full().h(hero_h).no_shrink().bg_vertical(surface(), base_bg))
                    .children((0..3).map(|i| skeleton_shelf(i, frame)))
            }
            Feed::Failed => {
                if self.offline_songs.is_empty() && self.local_songs.is_empty() {
                    page.child(failed(ui, frame))
                } else {
                    let mut body = page.child(offline_banner(ui, frame, self.offline_songs.len(), self.smart_offline_ids.len(), self.local_songs.len()));
                    for (i, row) in self.offline_rows.iter().enumerate() {
                        body = body.child(shelves::shelf(ui, covers, &row.section, row.look, i, frame, self.library.as_ref()));
                    }
                    body
                }
            }
            Feed::Ready(home) => {
                let hero_h = Hero::height(viewport_h);
                let hero = self.hero.view(ui, covers, frame, viewport_h, scroll_y, current, playing, time);
                // only build shelves overlapping the viewport plus a generous overscan, replacing far ones with exact-height spacers
                let vis_top = scroll_y - 360.0;
                let vis_bot = scroll_y + viewport_h + 360.0;
                let mut y = hero_h;
                let guide_el = show_guide.then(|| {
                    const QUICK_START_EST_H: f32 = 210.0;
                    y += QUICK_START_EST_H;
                    quick_start_card(ui, frame, current.is_some())
                });
                let mut body = col();
                if self.rows_built {
                    for (i, row) in self.rows.iter().enumerate() {
                        let h = shelves::shelf_height(&row.section, row.look);
                        if y + h >= vis_top && y <= vis_bot {
                            body = body.child(shelves::shelf(ui, covers, &row.section, row.look, i, frame, self.library.as_ref()));
                        } else {
                            body = body.child(div().w_full().h(h).no_shrink());
                        }
                        y += h;
                    }
                } else {
                    for (i, s) in home.sections.iter().enumerate() {
                        let h = shelves::shelf_height(s, Look::Auto);
                        if y + h >= vis_top && y <= vis_bot {
                            body = body.child(shelves::shelf(ui, covers, s, Look::Auto, i, frame, self.library.as_ref()));
                        } else {
                            body = body.child(div().w_full().h(h).no_shrink());
                        }
                        y += h;
                    }
                }
                page.child(hero).child_opt(guide_el).child(body)
            }
        }
    }
}

// compact 4-card quick start guide shown for new users or when toggled from the sidebar
fn quick_start_card<'a>(ui: &mut Ui, frame: &Frame, has_song: bool) -> El<'a> {
    let full_id = id("home-guide-full");
    let full_lit = hover(ui, full_id);
    let full_press = bounce(ui, full_id, 1.0, 0.95);
    let dismiss_id = id("home-guide-dismiss");
    let dismiss_lit = hover(ui, dismiss_id);
    let dismiss_press = bounce(ui, dismiss_id, 1.0, 0.90);
    let header = row()
        .w_full()
        .justify_between()
        .align_center()
        .gap(12.0)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text("Quick start", bold(16.5, text_color())))
                .child(text("Four essentials to get the most out of Natki", font(12.5, text_secondary()))),
        )
        .child(
            row()
                .gap(6.0)
                .align_center()
                .no_shrink()
                .child(
                    row()
                        .id(full_id)
                        .h(28.0)
                        .px(10.0)
                        .gap(5.0)
                        .radius(14.0)
                        .align_center()
                        .bg(surface_hover().with_alpha(0.55 + 0.45 * full_lit))
                        .stroke(1.0, border_subtle())
                        .scale(full_press)
                        .child(text("Full guide", bold(12.0, text_color())))
                        .child(icon("arrowRight", 11.0, text_secondary().lerp(text_color(), full_lit))),
                )
                .child(
                    row()
                        .id(dismiss_id)
                        .size(28.0, 28.0)
                        .radius(8.0)
                        .center()
                        .no_shrink()
                        .bg(surface_hover().with_alpha(dismiss_lit))
                        .scale(dismiss_press)
                        .child(icon("close", 13.0, text_secondary().lerp(text_color(), dismiss_lit))),
                ),
        );

    let tiles = row()
        .w_full()
        .wrap()
        .gap(10.0)
        .child(guide_tile(
            ui,
            "home-guide-search",
            "search",
            "Play anything",
            "YouTube Music is built in — no account needed. Search any song to play.",
            "Open Search",
        ))
        .child(guide_tile(
            ui,
            "home-guide-lyrics",
            "lyrics",
            "Lyrics & full screen",
            "Click Lyrics on the bottom bar for synced lyrics, or click the cover for full screen.",
            if has_song { "Open Lyrics" } else { "Search a song" },
        ))
        .child(guide_tile(
            ui,
            "home-guide-spotify",
            "update",
            "Sync from Spotify",
            "Import Liked Songs & playlists via 1-click sign-in, public link, or CSV.",
            "Open Spotify Sync",
        ))
        .child(guide_tile(
            ui,
            "home-guide-offline",
            "download",
            "Download offline",
            "Click the download icon next to the heart on the player bar, or Download all in Library.",
            "Open Downloads",
        ));

    div().w_full().pad(16.0, frame.gutter, 6.0, frame.content_x).child(
        col()
            .w_full()
            .p(16.0)
            .gap(14.0)
            .radius(16.0)
            .bg(surface())
            .stroke(1.0, border_subtle())
            .child(header)
            .child(tiles),
    )
}

fn guide_tile<'a>(ui: &mut Ui, key: &'static str, glyph: &'static str, title: &'static str, desc: &'static str, cta: &'static str) -> El<'a> {
    let me = id(key);
    let h = hover(ui, me);
    let press = bounce(ui, me, 1.0, 0.98);
    col()
        .id(me)
        .w(0.0)
        .grow(1.0)
        .min_w(205.0)
        .p(14.0)
        .gap(6.0)
        .radius(12.0)
        .bg(panel().lerp(surface_hover(), h))
        .stroke(1.0, border_subtle())
        .scale(press)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .align_center()
                .child(row().size(28.0, 28.0).radius(8.0).center().no_shrink().bg(surface_hover()).child(icon(glyph, 14.0, text_color())))
                .child(text(title, bold(13.5, text_color()).lines(1)).min_w(0.0)),
        )
        .child(text(desc, font(12.0, text_secondary()).line_height(1.4)))
        .child(
            row()
                .gap(4.0)
                .align_center()
                .margin(4.0, 0.0, 0.0, 0.0)
                .child(text(cta, bold(12.0, accent())))
                .child(icon("chevron", 11.0, accent())),
        )
}

// a shelf's shape in plain blocks while the real one is on its way
fn skeleton_shelf<'a>(index: usize, frame: &Frame) -> El<'a> {
    let block = |w: f32, h: f32| div().size(w, h).no_shrink().radius(6.0).bg(surface());
    let mut cards = row().align_start().gap(16.0).pad(2.0, 0.0, 6.0, frame.content_x).clip();
    for _ in 0..8 {
        cards = cards.child(col().gap(8.0).p(6.0).child(block(126.0, 126.0).radius(10.0)).child(block(104.0, 12.0)).child(block(68.0, 10.0)));
    }
    col()
        .pad(12.0, 0.0, 16.0, 0.0)
        .opacity(1.0 - index as f32 * 0.25)
        .child(block(150.0, 18.0).margin(4.0, 0.0, 10.0, frame.content_x))
        .child(cards)
}

// said plainly, with a way to try again
fn failed<'a>(ui: &mut Ui, frame: &Frame) -> El<'a> {
    let retry = id("home-retry");
    let press = bounce(ui, retry, 1.04, 0.94);
    col()
        .gap(8.0)
        .pad(frame.top + 12.0, frame.gutter, 0.0, frame.content_x)
        .child(text("Couldn't load your home.", bold(20.0, text_color())))
        .child(text("Check your connection and try again.", font(14.0, text_secondary())))
        .child(row().id(retry).self_start().h(34.0).px(18.0).radius(17.0).margin(8.0, 0.0, 0.0, 0.0).bg(accent()).scale(press).child(text("Try again", bold(13.0, accent_ink()))))
}

// offline home header with quick play/shuffle controls for downloaded and local songs plus retry
fn offline_banner<'a>(ui: &mut Ui, frame: &Frame, downloaded: usize, smart: usize, local: usize) -> El<'a> {
    let play_id = id("home-offline-play");
    let play_press = bounce(ui, play_id, 1.03, 0.95);
    let shuffle_id = id("home-offline-shuffle");
    let shuffle_lit = hover(ui, shuffle_id);
    let shuffle_press = bounce(ui, shuffle_id, 1.03, 0.95);
    let retry_id = id("home-retry");
    let retry_lit = hover(ui, retry_id);
    let retry_press = bounce(ui, retry_id, 1.03, 0.95);

    let mut summary = crate::i18n::tr(
        match (downloaded, local) {
            (d, 0) => format!("{d} downloaded {} ready to play", if d == 1 { "song" } else { "songs" }),
            (0, l) => format!("{l} local {} ready to play", if l == 1 { "file" } else { "files" }),
            (d, l) => format!(
                "{d} downloaded {} · {l} local {} ready to play",
                if d == 1 { "song" } else { "songs" },
                if l == 1 { "file" } else { "files" }
            ),
        }
        .into(),
    )
    .into_owned();
    if smart > 0 {
        summary.push_str(&format!(" · {smart} {}", crate::i18n::tr_str("Smart")));
    }

    let play_btn = row()
        .id(play_id)
        .h(34.0)
        .px(16.0)
        .gap(7.0)
        .radius(17.0)
        .align_center()
        .bg(accent())
        .scale(play_press)
        .child(icon("play", 12.0, accent_ink()))
        .child(text("Play offline", bold(13.0, accent_ink())));

    let shuffle_btn = row()
        .id(shuffle_id)
        .h(34.0)
        .px(14.0)
        .gap(6.0)
        .radius(17.0)
        .align_center()
        .bg(surface().lerp(surface_hover(), shuffle_lit))
        .stroke(1.0, border_subtle())
        .scale(shuffle_press)
        .child(icon("shuffle", 13.0, text_color()))
        .child(text("Shuffle", bold(13.0, text_color())));

    let retry_btn = row()
        .id(retry_id)
        .h(34.0)
        .px(14.0)
        .gap(6.0)
        .radius(17.0)
        .align_center()
        .bg(surface().lerp(surface_hover(), retry_lit))
        .stroke(1.0, border_subtle())
        .scale(retry_press)
        .child(text("Try again", bold(13.0, text_color())));

    col()
        .gap(6.0)
        .pad(frame.top + 12.0, frame.gutter, 14.0, frame.content_x)
        .child(text("Offline mode", bold(22.0, text_color())))
        .child(text(summary, font(13.0, text_secondary())))
        .child(row().wrap().gap(8.0).align_center().margin(8.0, 0.0, 0.0, 0.0).child(play_btn).child(shuffle_btn).child(retry_btn))
}

// says hello with the name from this computer's account, or a plain welcome when there's no name
fn greeting() -> String {
    let name = whoami::realname().ok().and_then(|n| n.split_whitespace().next().map(str::to_string)).unwrap_or_default();
    if name.is_empty() {
        "Welcome back".into()
    } else {
        format!("Hello, {name}")
    }
}

// fills the own sections from the library snapshot and the recommendations, and orders every home row the phone's way
fn arrange_rows(feed: &[FeedSection], library: Option<&LibrarySnapshot>, picked: &Recommended) -> Vec<Row> {
    let recommended = Own { categories: &picked.categories, live_shows: &picked.live_shows, music_videos: &picked.music_videos, ..Own::default() };
    let Some(snap) = library else {
        return sections::arrange(feed, &recommended);
    };
    let liked = (!snap.liked_songs.is_empty()).then(|| PlaylistItem {
        id: LOCAL_LIKED_ID.to_string(),
        title: "Liked songs".into(),
        author: None,
        song_count_text: Some(song_count(snap.liked_songs.len())),
        thumbnail: snap.liked_songs.first().map(|s| s.thumbnail.clone()).filter(|u| !u.is_empty()),
    });
    let pinned: Vec<YTItem> = snap.playlists.iter().filter(|p| p.is_pinned).map(|p| YTItem::Playlist(playlist_card(p))).collect();
    let most_played: Vec<SongItem> = snap.recap.top_songs.iter().map(|e| e.song.clone()).collect();
    let your_playlists: Vec<YTItem> = snap.playlists.iter().chain(&snap.device_playlists).map(|p| YTItem::Playlist(playlist_card(p))).collect();
    let own = Own {
        recent_songs: &snap.recent_songs,
        liked: liked.as_ref(),
        pinned: &pinned,
        most_played: &most_played,
        // the phone's history is the same recent plays, shown as a track list
        history: &snap.recent_songs,
        your_playlists: &your_playlists,
        forgotten: &snap.forgotten_favorites,
        ..recommended
    };
    sections::arrange(feed, &own)
}

fn playlist_card(summary: &PlaylistSummary) -> PlaylistItem {
    let picked = summary
        .cover
        .as_deref()
        .map(str::trim)
        .filter(|c| !c.is_empty() && CoverStyle::from_key(c).is_none())
        .map(str::to_string);
    PlaylistItem {
        id: summary.id.clone(),
        title: summary.name.clone(),
        author: summary.device_name.clone(),
        song_count_text: Some(song_count(summary.song_ids.len())),
        thumbnail: picked.or_else(|| summary.covers.first().cloned()),
    }
}

fn song_count(count: usize) -> String {
    let words = match count {
        0 => "No songs yet".into(),
        1 => "1 song".into(),
        n => format!("{n} songs"),
    };
    crate::i18n::tr(words.into()).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pages::sections::Kind;
    use natki_core::library::{MonthRecap, TopSongEntry};

    fn song(id: &str) -> SongItem {
        SongItem { id: id.into(), title: id.into(), artists: vec![], album: None, duration: None, thumbnail: format!("https://covers/{id}"), explicit: false, music_video_type: None, source: None }
    }

    #[test]
    fn library_snapshot_feeds_home_rows_in_phone_order() {
        let snap = LibrarySnapshot {
            liked_ids: vec!["l1".into()],
            liked_songs: vec![song("l1")],
            recent_songs: vec![song("r1")],
            playlists: vec![
                PlaylistSummary { id: "p1".into(), name: "Gym".into(), created_at: 1, song_ids: vec!["r1".into()], is_pinned: true, covers: vec!["https://covers/r1".into()], cover: Some("bl".into()), description: None, device_name: None, device_id: None, in_my_playlists: false, source: natki_core::library::PlaylistSource::Local },
                PlaylistSummary { id: "p2".into(), name: "Chill".into(), created_at: 2, song_ids: vec![], is_pinned: false, covers: vec![], cover: None, description: None, device_name: None, device_id: None, in_my_playlists: false, source: natki_core::library::PlaylistSource::Local },
            ],
            on_repeat: None,
            forgotten_favorites: vec![song("f1")],
            gacha_pool: vec![],
            recap: MonthRecap { month_label: "NOVEMBER".into(), plays: 5, minutes: 15, top_songs: vec![TopSongEntry { song: song("m1"), plays: 5 }], top_artists: vec![] },
            device_playlists: vec![],
            lyrics_offsets: std::collections::HashMap::new(),
            saved_collections: vec![],
        };
        let feed = vec![FeedSection { title: "Quick picks".into(), label: None, thumbnail: None, more_browse_id: None, more_params: None, items: vec![YTItem::Song(song("y1"))] }];
        let rows = arrange_rows(&feed, Some(&snap), &Recommended::default());
        let summary: Vec<(Kind, Look)> = rows.iter().map(|r| (r.kind, r.look)).collect();
        assert_eq!(
            summary,
            vec![
                (Kind::RecentlyPlayed, Look::Covers),
                (Kind::Pinned, Look::Covers),
                (Kind::MostPlayed, Look::Ranked),
                (Kind::History, Look::Tracks),
                (Kind::YourPlaylists, Look::Covers),
                (Kind::DontForget, Look::Tracks),
                (Kind::Feed(0), Look::Auto),
            ]
        );
    }

    #[test]
    fn offline_home_builds_playable_shelves() {
        let mut home = Home::new();
        let mut local_song = song("loc1");
        local_song.source = Some("local".into());
        let local_track = LocalTrack {
            id: "loc1".into(),
            path: "/tmp/loc1.flac".into(),
            title: "Local Track".into(),
            artist: "Local Artist".into(),
            album: String::new(),
            duration: 180,
            track: None,
            mime: "audio/flac".into(),
            format: "FLAC".into(),
            bytes: 1024,
            modified: 0,
            sample_rate: Some(44_100),
            bit_depth: Some(16),
            has_art: false,
        };
        let snap = LibrarySnapshot {
            liked_ids: vec!["off1".into()],
            liked_songs: vec![song("off1")],
            recent_songs: vec![song("off1"), song("online_only"), local_song],
            playlists: vec![
                PlaylistSummary { id: "p_ok".into(), name: "Offline Mix".into(), created_at: 1, song_ids: vec!["off1".into()], is_pinned: false, covers: vec![], cover: None, description: None, device_name: None, device_id: None, in_my_playlists: false, source: natki_core::library::PlaylistSource::Local },
                PlaylistSummary { id: "p_empty".into(), name: "Online Only".into(), created_at: 2, song_ids: vec!["online_only".into()], is_pinned: false, covers: vec![], cover: None, description: None, device_name: None, device_id: None, in_my_playlists: false, source: natki_core::library::PlaylistSource::Local },
            ],
            on_repeat: None,
            forgotten_favorites: vec![],
            gacha_pool: vec![],
            recap: MonthRecap { month_label: "DECEMBER".into(), plays: 0, minutes: 0, top_songs: vec![], top_artists: vec![] },
            device_playlists: vec![],
            lyrics_offsets: std::collections::HashMap::new(),
            saved_collections: vec![],
        };
        home.set_library(snap);
        home.set_offline_songs(vec![song("off1")], HashSet::new());
        home.set_local_tracks(&[local_track]);

        let titles: Vec<&str> = home.offline_rows.iter().map(|r| r.section.title.as_str()).collect();
        assert_eq!(titles, vec!["Ready offline", "Downloaded", "Local music", "Your playlists"]);
        assert_eq!(home.offline_rows[3].section.items.len(), 1);
        assert_eq!(home.playable_offline_songs().len(), 2);
    }
}
