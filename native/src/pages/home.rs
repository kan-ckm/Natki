// the home page, a frameless full-bleed ambient hero banner and home shelves dissolving cleanly into PANEL

use super::artwork::CoverStyle;
use super::hero::{Hero, HeroAction, Personal};
use super::liked_heart_cover;
use super::sections::{self, Kind, Look, Own, Row};
use super::shelves::{self, Frame};
use super::Covers;
use crate::backend::{CollectionId, LOCAL_LIKED_ID};
use crate::gfx::{Color, Rect, Scene};
use crate::theme::{bold, font, accent, accent_ink, bg, border_glass, border_subtle, panel, pill_active, surface, surface_hover, text_color, text_secondary, text_tertiary};
use crate::ui::{col, div, droplet, icon, id, id_at, image, row, text, text_raw, DropletStyle, El, Ui};
use crate::widgets::{bounce, hover};
use natki_core::library::{LibrarySnapshot, PlaylistSummary, SavedCollectionKind};
use natki_core::local::LocalTrack;
use natki_core::recommend::RowKind;
use natki_core::youtube::models::{FeedSection, HomePage, PlaylistItem, SongItem, YTItem};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug)]
pub struct HomeViewOpts {
    pub show_guide: bool,
    pub zen: bool,
    pub show_bento: bool,
}

#[derive(Clone, Debug)]
pub enum BentoKind {
    Collection(CollectionId),
    Song(SongItem),
}

#[derive(Clone, Debug)]
pub struct BentoTile {
    pub key: String,
    pub title: String,
    pub subtitle: String,
    pub cover: Option<String>,
    pub is_liked: bool,
    pub kind: BentoKind,
}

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
    zen_rows: Vec<Row>,
    ai_filter: bool,
    ai_artists: HashMap<String, String>,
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
            zen_rows: Vec::new(),
            ai_filter: false,
            ai_artists: HashMap::new(),
        }
    }

    pub fn set_ai_filter(&mut self, enabled: bool, marked: HashMap<String, String>) {
        if self.ai_filter == enabled && self.ai_artists == marked {
            return;
        }
        self.ai_filter = enabled;
        self.ai_artists = marked;
        self.rebuild_rows();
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
        self.rebuild_zen_rows();
    }

    fn rebuild_rows(&mut self) {
        let Feed::Ready(page) = &self.feed else {
            self.rows.clear();
            self.rows_built = false;
            self.rebuild_zen_rows();
            return;
        };
        let mut rows = arrange_rows(&page.sections, self.library.as_ref(), &self.recommended);
        if self.ai_filter {
            let marked = &self.ai_artists;
            for r in &mut rows {
                if matches!(r.kind, Kind::Feed(_)) {
                    r.section.items.retain(|item| !natki_core::ai_filter::looks_ai_item(item, marked));
                }
            }
            rows.retain(|r| !matches!(r.kind, Kind::Feed(_)) || !r.section.items.is_empty());
        }
        self.rows = rows;
        self.rows_built = true;
        self.rebuild_zen_rows();
    }

    fn rebuild_zen_rows(&mut self) {
        let mut out: Vec<Row> = self
            .rows
            .iter()
            .filter(|r| matches!(r.kind, Kind::RecentlyPlayed | Kind::Pinned | Kind::YourPlaylists))
            .cloned()
            .collect();
        if out.is_empty() {
            if let Some(snap) = &self.library {
                let your_playlists: Vec<YTItem> = snap
                    .playlists
                    .iter()
                    .chain(&snap.device_playlists)
                    .map(|p| YTItem::Playlist(playlist_card(p)))
                    .collect();
                if !your_playlists.is_empty() {
                    out.push(Row {
                        kind: Kind::YourPlaylists,
                        look: Look::Covers,
                        section: FeedSection {
                            title: "Your playlists".into(),
                            label: None,
                            thumbnail: None,
                            more_browse_id: None,
                            more_params: None,
                            items: your_playlists,
                        },
                    });
                }
            }
        }
        for row in &self.offline_rows {
            if matches!(row.section.title.as_str(), "Downloaded" | "Local music") {
                out.push(row.clone());
            }
        }
        self.zen_rows = out;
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
    pub fn bento_tiles(&self) -> Vec<BentoTile> {
        const MAX_TILES: usize = 6;
        let mut out = Vec::with_capacity(MAX_TILES);
        let mut seen = HashSet::new();
        let mut push = |tile: BentoTile| {
            if out.len() < MAX_TILES && seen.insert(tile.key.clone()) {
                out.push(tile);
            }
        };

        if let Some(snap) = &self.library {
            if !snap.liked_songs.is_empty() {
                push(BentoTile {
                    key: format!("col:{LOCAL_LIKED_ID}"),
                    title: crate::i18n::tr_str("Liked songs").to_string(),
                    subtitle: song_count(snap.liked_songs.len()),
                    cover: None,
                    is_liked: true,
                    kind: BentoKind::Collection(CollectionId::Playlist(LOCAL_LIKED_ID.to_string())),
                });
            }
            for pl in snap.playlists.iter().filter(|p| p.is_pinned) {
                let card = playlist_card(pl);
                push(BentoTile {
                    key: format!("col:{}", pl.id),
                    title: pl.name.clone(),
                    subtitle: song_count(pl.song_ids.len()),
                    cover: card.thumbnail,
                    is_liked: false,
                    kind: BentoKind::Collection(CollectionId::Playlist(pl.id.clone())),
                });
            }
            for saved in &snap.saved_collections {
                let cid = match saved.kind {
                    SavedCollectionKind::Album => CollectionId::Album(saved.id.clone()),
                    SavedCollectionKind::Playlist => CollectionId::Playlist(saved.id.clone()),
                };
                push(BentoTile {
                    key: format!("saved:{}:{}", match saved.kind { SavedCollectionKind::Album => "a", SavedCollectionKind::Playlist => "p" }, saved.id),
                    title: saved.title.clone(),
                    subtitle: saved.subtitle.clone().unwrap_or_else(|| {
                        crate::i18n::tr_str(match saved.kind {
                            SavedCollectionKind::Album => "Album",
                            SavedCollectionKind::Playlist => "Playlist",
                        })
                        .to_string()
                    }),
                    cover: saved.custom_cover.clone().or_else(|| saved.cover.clone()),
                    is_liked: false,
                    kind: BentoKind::Collection(cid),
                });
            }
            for pl in snap.playlists.iter().filter(|p| !p.is_pinned && !p.song_ids.is_empty()) {
                let card = playlist_card(pl);
                push(BentoTile {
                    key: format!("col:{}", pl.id),
                    title: pl.name.clone(),
                    subtitle: song_count(pl.song_ids.len()),
                    cover: card.thumbnail,
                    is_liked: false,
                    kind: BentoKind::Collection(CollectionId::Playlist(pl.id.clone())),
                });
            }
            for song in &snap.recent_songs {
                push(BentoTile {
                    key: format!("song:{}", song.id),
                    title: song.title.clone(),
                    subtitle: song.artist_names(),
                    cover: (!song.thumbnail.is_empty()).then(|| song.thumbnail.clone()),
                    is_liked: false,
                    kind: BentoKind::Song(song.clone()),
                });
            }
        }
        for song in self.offline_songs.iter().chain(self.local_songs.iter()) {
            push(BentoTile {
                key: format!("song:{}", song.id),
                title: song.title.clone(),
                subtitle: song.artist_names(),
                cover: (!song.thumbnail.is_empty()).then(|| song.thumbnail.clone()),
                is_liked: false,
                kind: BentoKind::Song(song.clone()),
            });
        }
        out
    }

    pub fn view<'a>(&'a self, ui: &mut Ui, covers: &mut Covers<'_>, frame: &Frame, viewport_h: f32, current: Option<&SongItem>, playing: bool, time: f32, opts: HomeViewOpts) -> El<'a> {
        let scroll_y = ui.scroll_offset(id("home"));
        let page = col().scroll_y(id("home")).w_full().h_full().pad(0.0, 0.0, frame.bottom, 0.0);
        let greeting_text = self.hero_greeting();
        let desk_bar = personal_desk_bar(ui, frame, &greeting_text, self.library.as_ref(), opts.zen);
        let tiles = if opts.show_bento { self.bento_tiles() } else { Vec::new() };
        let bento = (!tiles.is_empty()).then(|| bento_grid(ui, covers, frame, &tiles));
        let insights_strip = self
            .library
            .as_ref()
            .filter(|lib| lib.insights.month.plays > 0 || lib.insights.all_time.plays > 0)
            .map(|lib| mini_insights_strip(ui, frame, &lib.insights));

        if opts.zen {
            let mut body = page.child(desk_bar).child_opt(bento).child_opt(insights_strip);
            for (i, row) in self.zen_rows.iter().enumerate() {
                body = body.child(shelves::shelf(ui, covers, &row.section, row.look, i, frame, self.library.as_ref()));
            }
            if self.zen_rows.is_empty() && tiles.is_empty() {
                body = body.child(
                    col()
                        .pad(18.0, frame.gutter, 0.0, frame.content_x)
                        .gap(6.0)
                        .child(text("Zen mode is quiet for now", bold(16.0, text_color())))
                        .child(text("Like songs, create playlists, or add local music to fill your personal desk.", font(13.0, text_secondary()))),
                );
            }
            return body;
        }

        match &self.feed {
            Feed::Loading => {
                let hero_h = Hero::height(viewport_h);
                let base_bg = if crate::system::MOBILE { bg() } else { panel() };
                page.child(desk_bar)
                    .child_opt(bento)
                    .child_opt(insights_strip)
                    .child(div().w_full().h(hero_h).no_shrink().bg_vertical(surface(), base_bg))
                    .children((0..3).map(|i| skeleton_shelf(i, frame)))
            }
            Feed::Failed => {
                if self.offline_songs.is_empty() && self.local_songs.is_empty() {
                    page.child(desk_bar).child_opt(bento).child_opt(insights_strip).child(failed(ui, frame))
                } else {
                    let mut body = page
                        .child(desk_bar)
                        .child_opt(bento)
                        .child_opt(insights_strip)
                        .child(offline_banner(ui, frame, self.offline_songs.len(), self.smart_offline_ids.len(), self.local_songs.len()));
                    for (i, row) in self.offline_rows.iter().enumerate() {
                        body = body.child(shelves::shelf(ui, covers, &row.section, row.look, i, frame, self.library.as_ref()));
                    }
                    body
                }
            }
            Feed::Ready(home) => {
                let top_est = frame.top
                    + 58.0
                    + if tiles.is_empty() { 0.0 } else { ((tiles.len().div_ceil(3) as f32) * 68.0) + 12.0 }
                    + if insights_strip.is_some() { 52.0 } else { 0.0 };
                let hero_h = Hero::height(viewport_h);
                let hero = self.hero.view(ui, covers, frame, viewport_h, scroll_y, current, playing, time);
                // only build shelves overlapping the viewport plus a generous overscan, replacing far ones with exact-height spacers
                let vis_top = scroll_y - 360.0;
                let vis_bot = scroll_y + viewport_h + 360.0;
                let mut y = top_est + hero_h;
                let guide_el = opts.show_guide.then(|| {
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
                page.child(desk_bar)
                    .child_opt(bento)
                    .child_opt(insights_strip)
                    .child(hero)
                    .child_opt(guide_el)
                    .child(body)
            }
        }
    }

    fn hero_greeting(&self) -> String {
        greeting()
    }
}

fn personal_desk_bar<'a>(ui: &mut Ui, frame: &Frame, greeting_text: &str, library: Option<&LibrarySnapshot>, zen: bool) -> El<'a> {
    let subline = match library.map(|l| &l.insights) {
        Some(ins) if ins.today_minutes > 0 && ins.streak_days > 0 => crate::i18n::tr(
            format!("{} min today · {}d streak", ins.today_minutes, ins.streak_days).into(),
        )
        .into_owned(),
        Some(ins) if ins.today_minutes > 0 => {
            crate::i18n::tr(format!("{} min today", ins.today_minutes).into()).into_owned()
        }
        Some(ins) if ins.streak_days > 0 => {
            crate::i18n::tr(format!("{}d streak", ins.streak_days).into()).into_owned()
        }
        _ => crate::i18n::tr_str("Your personal music desk").to_string(),
    };

    let desk_id = id("home-mode-desk");
    let zen_id = id("home-mode-zen");
    let active_mode = if zen { zen_id } else { desk_id };
    let mode_drop = droplet(ui, id("home-mode-drop"), Some(active_mode), None, DropletStyle::subtle(999.0));
    let mode_btn = |ui: &mut Ui, me: crate::ui::Id, label: &'static str, on: bool| {
        let on_t = ui.active_t(me, on);
        let h = hover(ui, me);
        let press = bounce(ui, me, 1.0, 0.95);
        let bg_btn = if on && !mode_drop.active_drawn {
            pill_active()
        } else if on {
            Color::TRANSPARENT
        } else {
            surface_hover().with_alpha(h * (1.0 - on_t))
        };
        row()
            .id(me)
            .h(26.0)
            .px(11.0)
            .radius(999.0)
            .center()
            .bg(bg_btn)
            .scale(press)
            .child(text(label, bold(11.5, text_secondary().lerp(text_color(), on_t)).lines(1)))
    };

    let recap_id = id("home-open-insights");
    let recap_lit = hover(ui, recap_id);
    let recap_press = bounce(ui, recap_id, 1.0, 0.94);
    let recap_label = match library.map(|l| l.insights.week.minutes) {
        Some(m) if m > 0 => format!("{m}m"),
        _ => crate::i18n::tr_str("Recap").to_string(),
    };

    row()
        .w_full()
        .pad(frame.top + 8.0, frame.gutter.max(frame.sticky_right + 12.0), 8.0, frame.content_x)
        .gap(12.0)
        .align_center()
        .justify_between()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(text_raw(greeting_text.to_string(), bold(18.0, text_color()).lines(1)))
                .child(text_raw(subline, font(11.5, text_tertiary()).lines(1))),
        )
        .child(
            row()
                .gap(8.0)
                .align_center()
                .no_shrink()
                .child(
                    row()
                        .p(3.0)
                        .gap(2.0)
                        .radius(999.0)
                        .bg(surface())
                        .stroke(1.0, border_subtle())
                        .child(mode_drop.layer)
                        .child(mode_btn(ui, desk_id, "Desk", !zen))
                        .child(mode_btn(ui, zen_id, "Zen", zen)),
                )
                .child(
                    row()
                        .id(recap_id)
                        .h(32.0)
                        .px(12.0)
                        .gap(6.0)
                        .radius(999.0)
                        .align_center()
                        .bg(surface().lerp(surface_hover(), recap_lit))
                        .stroke(1.0, border_subtle())
                        .scale(recap_press)
                        .child(icon("chart", 13.0, accent()))
                        .child(text_raw(recap_label, bold(12.0, text_color()).tabular().lines(1))),
                ),
        )
}

fn bento_grid<'a>(ui: &mut Ui, covers: &mut Covers<'_>, frame: &Frame, tiles: &[BentoTile]) -> El<'a> {
    let mut grid = row().w_full().wrap().gap(8.0);
    for (i, tile) in tiles.iter().enumerate() {
        let me = id_at("home-bento-tile", i);
        let play_id = id_at("home-bento-play", i);
        let h_tile = hover(ui, me);
        let h_play = hover(ui, play_id);
        let tile_hot = h_tile.max(h_play);
        let press = bounce(ui, me, 1.0, 0.985);
        let play_press = bounce(ui, play_id, 1.05, 0.90);

        let art = if tile.is_liked {
            liked_heart_cover(44.0, 8.0)
        } else if let Some(img) = tile.cover.as_deref().and_then(|u| covers.get(u, 44.0, 44.0)) {
            image(img).size(44.0, 44.0).radius(8.0)
        } else {
            row().size(44.0, 44.0).radius(8.0).no_shrink().center().bg(panel()).child(icon("music", 16.0, text_tertiary()))
        };

        grid = grid.child(
            row()
                .id(me)
                .w(0.0)
                .grow(1.0)
                .min_w(210.0)
                .h(60.0)
                .pad(8.0, 12.0, 8.0, 8.0)
                .gap(10.0)
                .radius(12.0)
                .align_center()
                .bg(surface().lerp(surface_hover(), tile_hot))
                .stroke(1.0, border_subtle().lerp(border_glass(), tile_hot))
                .scale(press)
                .child(art)
                .child(
                    col()
                        .grow(1.0)
                        .w(0.0)
                        .min_w(0.0)
                        .gap(1.0)
                        .child(text_raw(tile.title.clone(), bold(12.5, text_color()).lines(1)))
                        .child(text_raw(tile.subtitle.clone(), font(11.0, text_secondary()).lines(1))),
                )
                .child(
                    row()
                        .id(play_id)
                        .size(30.0, 30.0)
                        .radius(15.0)
                        .center()
                        .no_shrink()
                        .bg(accent())
                        .opacity(tile_hot.clamp(0.0, 1.0))
                        .offset(0.0, (1.0 - tile_hot) * 3.0)
                        .scale(play_press)
                        .child(icon("play", 11.0, accent_ink())),
                ),
        );
    }
    div().w_full().pad(2.0, frame.gutter, 10.0, frame.content_x).child(grid)
}

fn mini_insights_strip<'a>(ui: &mut Ui, frame: &Frame, ins: &natki_core::library::ListeningInsights) -> El<'a> {
    let me = id("home-insights-strip");
    let h = hover(ui, me);
    let press = bounce(ui, me, 1.0, 0.99);
    let week = &ins.week;
    let peak = week.peak_hour.map_or_else(|| "—".to_string(), |hr| format!("{hr:02}:00"));
    let top_artist = week
        .top_artists
        .first()
        .or_else(|| ins.month.top_artists.first())
        .map_or("—", |a| a.name.as_str());

    let chip = |label: &'static str, value: String| {
        row()
            .gap(4.0)
            .align_center()
            .child(text(label, font(11.5, text_tertiary()).lines(1)))
            .child(text_raw(value, bold(12.0, text_color()).tabular().lines(1)))
    };

    div().w_full().pad(0.0, frame.gutter, 12.0, frame.content_x).child(
        row()
            .id(me)
            .w_full()
            .min_h(40.0)
            .px(14.0)
            .py(8.0)
            .gap(14.0)
            .wrap()
            .radius(12.0)
            .align_center()
            .justify_between()
            .bg(panel().lerp(surface(), h))
            .stroke(1.0, border_subtle())
            .scale(press)
            .child(
                row()
                    .gap(14.0)
                    .wrap()
                    .align_center()
                    .child(icon("chart", 14.0, accent()))
                    .child(chip("This week", format!("{}m · {}", week.minutes, week.plays)))
                    .child(chip("Streak", format!("{}d", ins.streak_days)))
                    .child(chip("Peak", peak))
                    .child(chip("Top artist", top_artist.to_string())),
            )
            .child(
                row()
                    .gap(4.0)
                    .align_center()
                    .no_shrink()
                    .child(text("View recap", bold(11.5, accent()).lines(1)))
                    .child(icon("chevron", 10.0, accent())),
            ),
    )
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
            song_tunings: std::collections::HashMap::new(),
            song_edits: std::collections::HashMap::new(),
            ai_artists: std::collections::HashMap::new(),
            saved_collections: vec![],
            insights: Default::default(),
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
            replay_gain: None,
            genre: None,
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
            song_tunings: std::collections::HashMap::new(),
            song_edits: std::collections::HashMap::new(),
            ai_artists: std::collections::HashMap::new(),
            saved_collections: vec![],
            insights: Default::default(),
        };
        home.set_library(snap);
        home.set_offline_songs(vec![song("off1")], HashSet::new());
        home.set_local_tracks(&[local_track]);

        let titles: Vec<&str> = home.offline_rows.iter().map(|r| r.section.title.as_str()).collect();
        assert_eq!(titles, vec!["Ready offline", "Downloaded", "Local music", "Your playlists"]);
        assert_eq!(home.offline_rows[3].section.items.len(), 1);
        assert_eq!(home.playable_offline_songs().len(), 2);
    }

    #[test]
    fn bento_tiles_prioritizes_liked_and_pinned_and_zen_filters_online_rows() {
        let mut home = Home::new();
        let snap = LibrarySnapshot {
            liked_ids: vec!["l1".into()],
            liked_songs: vec![song("l1")],
            recent_songs: vec![song("r1"), song("r2")],
            playlists: vec![
                PlaylistSummary { id: "p_pin".into(), name: "Focus".into(), created_at: 1, song_ids: vec!["r1".into()], is_pinned: true, covers: vec![], cover: None, description: None, device_name: None, device_id: None, in_my_playlists: false, source: natki_core::library::PlaylistSource::Local },
                PlaylistSummary { id: "p_norm".into(), name: "Late".into(), created_at: 2, song_ids: vec!["r2".into()], is_pinned: false, covers: vec![], cover: None, description: None, device_name: None, device_id: None, in_my_playlists: false, source: natki_core::library::PlaylistSource::Local },
            ],
            on_repeat: None,
            forgotten_favorites: vec![],
            gacha_pool: vec![],
            recap: MonthRecap { month_label: "DECEMBER".into(), plays: 0, minutes: 0, top_songs: vec![], top_artists: vec![] },
            device_playlists: vec![],
            lyrics_offsets: std::collections::HashMap::new(),
            song_tunings: std::collections::HashMap::new(),
            song_edits: std::collections::HashMap::new(),
            ai_artists: std::collections::HashMap::new(),
            saved_collections: vec![],
            insights: Default::default(),
        };
        home.set_library(snap);
        home.set_feed(Feed::Ready(HomePage {
            chips: vec![],
            sections: vec![FeedSection { title: "Quick picks".into(), label: None, thumbnail: None, more_browse_id: None, more_params: None, items: vec![YTItem::Song(song("y1"))] }],
            continuation: None,
        }));

        let tiles = home.bento_tiles();
        assert!(tiles[0].is_liked);
        assert_eq!(tiles[1].title, "Focus");
        assert!(tiles.len() <= 6);

        let zen = &home.zen_rows;
        assert!(zen.iter().all(|r| !matches!(r.kind, Kind::Feed(_))));
        assert!(zen.iter().any(|r| r.kind == Kind::Pinned));
    }
}
