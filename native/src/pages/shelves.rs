// home shelves with a title and chevron on top, then videos wide, songs as a three row list, playlists tall and the rest as covers

use super::artwork::{self, Art, CoverStyle};
use super::sections::Look;
use super::Covers;
use crate::backend::LOCAL_LIKED_ID;
use crate::gfx::Color;
use crate::theme::{bold, display, font, mono, accent, accent_ink, border_glass, border_subtle, pill_active, surface, surface_hover, text_color, text_secondary, text_tertiary};
use crate::ui::{col, div, hover_droplet, icon, id_at, id_pair, image, row, text, text_raw, DropletStyle, El, Ui};
use crate::widgets::{bounce, hover};
use natki_core::library::{LibrarySnapshot, PlaylistSummary};
use natki_core::youtube::models::{FeedSection, SongItem, YTItem};

// youtube's music video kinds, plain audio tracks are atv and podcasts have their own
const VIDEO_TYPES: [&str; 3] = ["MUSIC_VIDEO_TYPE_OMV", "MUSIC_VIDEO_TYPE_UGC", "MUSIC_VIDEO_TYPE_OFFICIAL_SOURCE_MUSIC"];
const GRID_MIN_SONGS: usize = 3;
const GRID_ROWS: usize = 3;

// compact bento shelf card measurements
const COVER_CARD: f32 = 138.0;
const COVER_PAD: f32 = 6.0;
const COVER_ART: f32 = COVER_CARD - COVER_PAD * 2.0;
const VIDEO_W: f32 = 240.0;
const VIDEO_H: f32 = 135.0;
const COLLECTION_W: f32 = 168.0;
const COLLECTION_H: f32 = 206.0;
const TRACK_ROW: f32 = 48.0;
const RANK_W: f32 = 28.0;

// the seed song's or artist's cover beside a recommendation row's title, 30dp on the phone
const HEADER_COVER: f32 = 30.0;

// the browse id every genre and mood page opens with, told apart by its params
const GENRE_PAGE: &str = "FEmusic_moods_and_genres_category";

enum Kind<'s> {
    Videos(Vec<&'s SongItem>),
    Tracks(Vec<&'s SongItem>),
    Ranked(Vec<&'s SongItem>),
    Collections,
    Covers,
}

// picks a shelf layout from the row's requested look, or from its items when look is auto
fn resolve_kind(section: &FeedSection, look: Look) -> Kind<'_> {
    match look {
        Look::Auto => kind(section),
        Look::Covers => Kind::Covers,
        Look::Tracks => Kind::Tracks(section.items.iter().filter_map(YTItem::song).collect()),
        Look::Ranked => Kind::Ranked(section.items.iter().filter_map(YTItem::song).collect()),
        Look::Videos => Kind::Videos(section.items.iter().filter_map(YTItem::song).collect()),
    }
}

// how a section is drawn depends on what's in it
fn kind(section: &FeedSection) -> Kind<'_> {
    let songs: Option<Vec<&SongItem>> = section
        .items
        .iter()
        .map(|i| match i {
            YTItem::Song(s) => Some(s),
            _ => None,
        })
        .collect();
    if let Some(songs) = songs.filter(|s| !s.is_empty()) {
        if songs.iter().all(|s| is_video(s)) {
            return Kind::Videos(songs);
        }
        if songs.len() >= GRID_MIN_SONGS {
            return Kind::Tracks(songs);
        }
    }
    if !section.items.is_empty() && section.items.iter().all(|i| matches!(i, YTItem::Playlist(_))) {
        return Kind::Collections;
    }
    Kind::Covers
}

fn is_video(song: &SongItem) -> bool {
    song.music_video_type.as_deref().is_some_and(|t| VIDEO_TYPES.contains(&t))
}

// the page's measurements a shelf lines itself up with
pub struct Frame {
    pub content_x: f32,
    pub gutter: f32,
    // right padding for sticky top bars so their controls never collide with floating window buttons
    pub sticky_right: f32,
    pub width: f32,
    pub top: f32,
    // what the player bar covers at the top, pinned rows start under it
    pub lift: f32,
    pub bottom: f32,
}

// exact vertical height of a shelf, used as a fallback spacer before the real laid-out height is measured
pub fn shelf_height(section: &FeedSection, look: Look, index: usize, frame: &Frame) -> f32 {
    let label_h = if section.label.as_deref().is_some_and(|l| !l.is_empty()) { (9.5f32 * 1.25).ceil() + 1.0 } else { 0.0 };
    let cover_h = if section.thumbnail.is_some() { HEADER_COVER } else { 0.0 };
    let header_h = 8.0 + 8.0 + (label_h + (20.5f32 * 1.14).ceil()).max(cover_h);
    let usable = (frame.width - frame.content_x - frame.gutter).max(1.0);
    let body_h = match resolve_kind(section, look) {
        Kind::Videos(_) => 24.0 + VIDEO_H,
        Kind::Collections => 24.0 + COLLECTION_H,
        Kind::Covers => {
            if is_editorial_showcase(index, usable, section.items.len()) {
                24.0 + 224.0
            } else {
                24.0 + COVER_ART + COVER_PAD * 2.0 + 8.0 + (13.0f32 * 1.25).ceil() + 2.0 + (11.5f32 * 1.25).ceil()
            }
        }
        Kind::Tracks(songs) | Kind::Ranked(songs) => {
            let rows = songs.len().clamp(1, GRID_ROWS) as f32;
            18.0 + rows * TRACK_ROW + (rows - 1.0) * 6.0
        }
    };
    28.0 + header_h + body_h
}

fn is_editorial_showcase(index: usize, usable: f32, item_count: usize) -> bool {
    index == 0 && usable >= 720.0 && item_count >= 4
}

// visible slice of fixed-width items in a horizontal shelf plus exact left/right spacers so offscreen cards cost nothing
fn visible_window(scroll: f32, viewport: f32, lead: f32, item: f32, gap: f32, count: usize) -> (usize, usize, f32, f32) {
    if count == 0 {
        return (0, 0, 0.0, 0.0);
    }
    let stride = item + gap;
    let start = (((scroll - lead) / stride).floor() as isize - 1).clamp(0, count as isize) as usize;
    let end = (((scroll - lead + viewport) / stride).ceil() as isize + 1).clamp(start as isize, count as isize) as usize;
    let left = if start > 0 { (start as f32 * stride - gap).max(0.0) } else { 0.0 };
    let right = if end < count { ((count - end) as f32 * stride - gap).max(0.0) } else { 0.0 };
    (start, end, left, right)
}

// total span of `count` fixed-width cards separated by `gap`
fn content_width(count: usize, item_w: f32, gap: f32) -> f32 {
    if count == 0 {
        0.0
    } else {
        count as f32 * item_w + (count - 1) as f32 * gap
    }
}

fn track_grid_metrics(frame: &Frame) -> (f32, f32) {
    let usable = (frame.width - frame.content_x - frame.gutter).max(240.0);
    let vis_cols = if usable >= 840.0 {
        3.0
    } else if usable >= 560.0 {
        2.0
    } else {
        1.0
    };
    let col_gap = 20.0;
    let column_w = ((usable - col_gap * (vis_cols - 1.0)) / vis_cols).max(220.0);
    (column_w, col_gap)
}

pub fn shelf<'a>(
    ui: &mut Ui,
    covers: &mut Covers<'_>,
    section: &'a FeedSection,
    look: Look,
    index: usize,
    frame: &Frame,
    library: Option<&'a LibrarySnapshot>,
) -> El<'a> {
    let shelf_id = id_at("shelf", index);
    let scroll_x = ui.scroll_offset(shelf_id);
    let usable = (frame.width - frame.content_x - frame.gutter).max(1.0);
    let (body, est_w) = match resolve_kind(section, look) {
        Kind::Videos(songs) => {
            let (start, end, left, right) = visible_window(scroll_x, frame.width, frame.content_x, VIDEO_W, 16.0, songs.len());
            let cards = songs[start..end].iter().enumerate().map(|(k, s)| video_card(ui, covers, s, index, start + k));
            let el = shelf_row(index, frame)
                .gap(16.0)
                .child_if(left > 0.0, || div().w(left).h(1.0).no_shrink())
                .children(cards)
                .child_if(right > 0.0, || div().w(right).h(1.0).no_shrink());
            (el, content_width(songs.len(), VIDEO_W, 16.0))
        }
        Kind::Tracks(songs) => {
            let (column_w, col_gap) = track_grid_metrics(frame);
            let cols = songs.len().div_ceil(GRID_ROWS);
            (track_grid(ui, covers, songs, index, frame, false, scroll_x), content_width(cols, column_w, col_gap))
        }
        Kind::Ranked(songs) => {
            let (column_w, col_gap) = track_grid_metrics(frame);
            let cols = songs.len().div_ceil(GRID_ROWS);
            (track_grid(ui, covers, songs, index, frame, true, scroll_x), content_width(cols, column_w, col_gap))
        }
        Kind::Collections => {
            let (start, end, left, right) = visible_window(scroll_x, frame.width, frame.content_x, COLLECTION_W, 16.0, section.items.len());
            let cards = section.items[start..end].iter().enumerate().map(|(k, item)| collection_card(ui, covers, item, index, start + k));
            let el = shelf_row(index, frame)
                .gap(16.0)
                .child_if(left > 0.0, || div().w(left).h(1.0).no_shrink())
                .children(cards)
                .child_if(right > 0.0, || div().w(right).h(1.0).no_shrink());
            (el, content_width(section.items.len(), COLLECTION_W, 16.0))
        }
        Kind::Covers => {
            if is_editorial_showcase(index, usable, section.items.len()) {
                return col()
                    .pad(12.0, 0.0, 16.0, 0.0)
                    .child(header(ui, covers, section, index, frame, 0.0, 0.0))
                    .child(editorial_showcase(ui, covers, section, index, frame, library));
            }
            let (start, end, left, right) = visible_window(scroll_x, frame.width, frame.content_x, COVER_CARD, 16.0, section.items.len());
            let cards = section.items[start..end].iter().enumerate().map(|(k, item)| cover_card(ui, covers, item, index, start + k, library));
            let el = shelf_row(index, frame)
                .gap(16.0)
                .child_if(left > 0.0, || div().w(left).h(1.0).no_shrink())
                .children(cards)
                .child_if(right > 0.0, || div().w(right).h(1.0).no_shrink());
            (el, content_width(section.items.len(), COVER_CARD, 16.0))
        }
    };
    let measured_max = ui.scroll_max(shelf_id);
    let max_scroll = if measured_max > 0.0 { measured_max } else { (est_w - usable).max(0.0) };
    if max_scroll > 1.0 {
        let step = (usable * 0.78).max(260.0);
        if ui.clicked(id_at("shelf-prev", index)) && scroll_x > 1.0 {
            ui.nudge_scroll(shelf_id, -step);
        }
        if ui.clicked(id_at("shelf-next", index)) && scroll_x < max_scroll - 1.0 {
            ui.nudge_scroll(shelf_id, step);
        }
    }
    col().pad(12.0, 0.0, 16.0, 0.0).child(header(ui, covers, section, index, frame, scroll_x, max_scroll)).child(body)
}

// a row that scrolls sideways, starting at the page's left edge and running off the window's right
// extra vertical padding keeps 2.5D hover-lifted cards (-3px offset + scale + shadow) clear of the scroll clip box
fn shelf_row<'a>(index: usize, frame: &Frame) -> El<'a> {
    row().align_start().scroll_x(id_at("shelf", index)).pad(10.0, frame.gutter, 14.0, frame.content_x)
}

// the label and title with a chevron as one pill shaped line that lights up under the pointer when it opens more, and optional desktop arrows on the right
fn header<'a>(ui: &mut Ui, covers: &mut Covers<'_>, section: &'a FeedSection, index: usize, frame: &Frame, scroll_x: f32, max_scroll: f32) -> El<'a> {
    let me = id_at("shelf head", index);
    let more = section.more_browse_id.is_some();
    let h = if more { hover(ui, me) } else { 0.0 };
    // artist channels show round like everywhere else, songs keep a soft square
    let round = section.more_browse_id.as_deref().is_some_and(|b| b.starts_with("UC"));
    // artist rows open the artist and genre rows open the genre, other shelves' more pages can't be shown yet
    if let (true, Some(browse_id)) = (ui.clicked(me), section.more_browse_id.as_ref()) {
        if round {
            covers.artist = Some((browse_id.clone(), section.title.clone()));
        } else if browse_id == GENRE_PAGE {
            covers.category = Some((browse_id.clone(), section.more_params.clone(), section.title.clone()));
        }
    }
    let show_nav = max_scroll > 1.0;
    let seed = section.thumbnail.as_deref().and_then(|url| covers.get(url, HEADER_COVER, HEADER_COVER));
    let mut titles = col().min_w(0.0).gap(1.0);
    if let Some(label) = section.label.as_deref().filter(|l| !l.is_empty()) {
        titles = titles.child(text_raw(label.to_uppercase(), mono(9.5, accent().with_alpha(0.76)).lines(1)));
    }
    titles = titles.child(text_raw(crate::i18n::tr(section.title.as_str().into()), display(20.5, text_secondary().lerp(text_color(), 0.72 + 0.28 * h)).line_height(1.14).lines(1)));
    let nav_reserve = if show_nav { 78.0 } else { 0.0 };
    let mut head = row()
        .align_center()
        .gap(8.0)
        .pad(4.0, 10.0, 4.0, 10.0)
        .radius(10.0)
        .min_w(0.0)
        .max_w((frame.width - frame.content_x - frame.gutter + 10.0 - nav_reserve).max(120.0))
        .bg(surface_hover().with_alpha(h))
        .child_opt(seed.map(|p| image(p).size(HEADER_COVER, HEADER_COVER).radius(if round { HEADER_COVER / 2.0 } else { 6.0 })))
        .child(titles);
    if more {
        head = head.id(me).child(icon("chevron", 15.0, text_secondary().lerp(text_color(), h)).margin(0.0, 0.0, 0.0, -2.0));
    }
    let nav = show_nav.then(|| {
        let can_prev = scroll_x > 1.0;
        let can_next = scroll_x < max_scroll - 1.0;
        row()
            .gap(6.0)
            .align_center()
            .no_shrink()
            .child(shelf_nav_btn(ui, id_at("shelf-prev", index), "arrowLeft", can_prev))
            .child(shelf_nav_btn(ui, id_at("shelf-next", index), "arrowRight", can_next))
    });
    row()
        .w_full()
        .justify_between()
        .align_center()
        .gap(12.0)
        .pad(0.0, frame.gutter, 8.0, frame.content_x - 10.0)
        .child(head)
        .child_opt(nav)
}

fn shelf_nav_btn<'a>(ui: &mut Ui, me: crate::ui::Id, glyph: &'static str, enabled: bool) -> El<'a> {
    let h = if enabled { hover(ui, me) } else { 0.0 };
    let press = if enabled { bounce(ui, me, 1.0, 0.92) } else { 1.0 };
    row()
        .id(me)
        .size(30.0, 30.0)
        .radius(15.0)
        .center()
        .no_shrink()
        .bg(surface().lerp(surface_hover(), h))
        .stroke(1.0, border_subtle())
        .scale(press)
        .opacity(if enabled { 1.0 } else { 0.32 })
        .child(icon(glyph, 13.0, if enabled { text_secondary().lerp(text_color(), h) } else { text_tertiary() }))
}

// resolves local playlists and liked songs to their real artwork so home cards match the library tab
fn card_art<'a>(item: &'a YTItem, library: Option<&'a LibrarySnapshot>) -> Art<'a> {
    if let (YTItem::Playlist(p), Some(snap)) = (item, library) {
        if p.id == LOCAL_LIKED_ID {
            return artwork::liked_art(&snap.liked_songs);
        }
        if let Some(summary) = snap.playlists.iter().chain(&snap.device_playlists).find(|s| s.id == p.id) {
            return local_playlist_art(summary);
        }
    }
    artwork::item_art(item)
}

fn local_playlist_art(summary: &PlaylistSummary) -> Art<'_> {
    if let Some(raw) = summary.cover.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
        return match CoverStyle::from_key(raw) {
            Some(style) => Art::Generated {
                style,
                title: &summary.name,
                seed: &summary.id,
                artwork: summary.covers.iter().map(String::as_str).find(|c| !c.is_empty()),
            },
            None => Art::Custom(raw),
        };
    }
    artwork::summary_art(summary, None)
}

fn playlist_drag_meta<'a>(playlist_id: &str, thumbnail: Option<&'a str>, library: Option<&'a LibrarySnapshot>) -> (Option<&'a str>, bool) {
    if playlist_id == LOCAL_LIKED_ID {
        return (thumbnail, false);
    }
    if let Some(snap) = library {
        if let Some(p) = snap.playlists.iter().find(|s| s.id == playlist_id) {
            let picked = p.cover.as_deref().filter(|c| std::path::Path::new(c).is_absolute());
            let cover = picked.or_else(|| p.covers.first().map(String::as_str)).or(thumbnail);
            return (cover, p.device_id.is_none());
        }
        if let Some(c) = snap.saved_collections.iter().find(|s| s.id == playlist_id) {
            let picked = c.custom_cover.as_deref().filter(|p| std::path::Path::new(p).is_absolute());
            let cover = picked.or(c.cover.as_deref()).or(thumbnail);
            return (cover, true);
        }
    }
    (thumbnail, false)
}

// asymmetric editorial showcase for the first cover shelf: one large featured artwork on the left + compact 2x3 numbered list on the right
fn editorial_showcase<'a>(
    ui: &mut Ui,
    covers: &mut Covers<'_>,
    section: &'a FeedSection,
    shelf: usize,
    frame: &Frame,
    library: Option<&'a LibrarySnapshot>,
) -> El<'a> {
    let featured = &section.items[0];
    let feat_id = id_pair("cover", shelf, 0);
    let mut feat_reorderable = false;
    match featured {
        YTItem::Song(song) => ui.register_song_drag(feat_id, song),
        YTItem::Playlist(p) => {
            let (cover, reorderable) = playlist_drag_meta(&p.id, p.thumbnail.as_deref(), library);
            feat_reorderable = reorderable;
            ui.register_playlist_drag(feat_id, &p.id, &p.title, cover, reorderable);
        }
        _ => {}
    }
    let fh = hover(ui, feat_id);
    let fpress = bounce(ui, feat_id, 1.0, 0.985);
    if ui.clicked(feat_id) {
        covers.activate(featured);
    }
    if ui.context_clicked(feat_id) {
        covers.menu = Some(featured.clone());
    }
    let feat_w = 320.0f32;
    let feat_h = 224.0f32;
    let feat_art = artwork::artwork(covers, card_art(featured, library), artwork::Shape::Rounded(18.0), feat_w, feat_h);
    let feat_playable = matches!(featured, YTItem::Song(_) | YTItem::Album(_) | YTItem::Playlist(_));
    let feat_reorder = feat_reorderable && ui.is_playlist_drag_active() && ui.pointer_in(feat_id);
    let feat_card = div()
        .id(feat_id)
        .size(feat_w, feat_h)
        .no_shrink()
        .radius(18.0)
        .bg(surface())
        .stroke(
            if feat_reorder { 2.0 } else { 1.0 },
            if feat_reorder {
                accent()
            } else {
                border_glass().with_alpha(border_glass().a * (0.7 + 1.5 * fh))
            },
        )
        .shadow(12.0 * fh, 28.0 * fh, Color::BLACK.with_alpha(0.48 * fh))
        .scale(if feat_reorder { 1.015 } else { fpress * (1.0 + 0.012 * fh) })
        .offset(0.0, -3.0 * fh)
        .clip()
        .child(feat_art)
        .child(
            div()
                .absolute(None, Some(0.0), Some(0.0), Some(0.0))
                .h(feat_h * 0.68)
                .bg_vertical(Color::TRANSPARENT, Color::BLACK.with_alpha(0.90)),
        )
        .child(
            row()
                .absolute(Some(12.0), None, None, Some(12.0))
                .px(8.0)
                .py(3.5)
                .radius(999.0)
                .bg(Color::BLACK.with_alpha(0.56))
                .stroke(1.0, border_glass())
                .child(text_raw(
                    format!("01 · {}", crate::i18n::tr_str("Featured").to_uppercase()),
                    mono(9.5, accent()).lines(1),
                )),
        )
        .child(
            row()
                .absolute(None, Some(14.0), Some(14.0), Some(14.0))
                .align_end()
                .gap(10.0)
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(3.0)
                        .child(text_raw(featured.title(), display(20.5, text_color()).line_height(1.12).lines(2)))
                        .child(text(subtitle(featured), font(12.0, text_secondary()).lines(1))),
                )
                .child_if(feat_playable && fh > 0.01, || {
                    row()
                        .size(36.0, 36.0)
                        .radius(18.0)
                        .no_shrink()
                        .center()
                        .bg(accent())
                        .opacity(fh)
                        .offset(0.0, 4.0 * (1.0 - fh))
                        .child(icon("play", 12.0, accent_ink()).size(12.0, 14.0).margin(0.0, 0.0, 0.0, 2.0))
                }),
        );

    let rest = &section.items[1..section.items.len().min(7)];
    let usable = (frame.width - frame.content_x - frame.gutter).max(720.0);
    let two_cols = usable >= 900.0 && rest.len() >= 4;
    let right_tile = |ui: &mut Ui, covers: &mut Covers<'_>, item: &'a YTItem, idx: usize| {
        let me = id_pair("cover", shelf, idx);
        let mut is_reorderable = false;
        match item {
            YTItem::Song(song) => ui.register_song_drag(me, song),
            YTItem::Playlist(p) => {
                let (cover, reorderable) = playlist_drag_meta(&p.id, p.thumbnail.as_deref(), library);
                is_reorderable = reorderable;
                ui.register_playlist_drag(me, &p.id, &p.title, cover, reorderable);
            }
            _ => {}
        }
        let h = hover(ui, me);
        let press = bounce(ui, me, 1.0, 0.985);
        if ui.clicked(me) {
            covers.activate(item);
        }
        if ui.context_clicked(me) {
            covers.menu = Some(item.clone());
        }
        let art = artwork::artwork(covers, card_art(item, library), artwork::shape(item, 10.0), 48.0, 48.0);
        let reorder_here = is_reorderable && ui.is_playlist_drag_active() && ui.pointer_in(me);
        let mut card = row()
            .id(me)
            .w_full()
            .h(68.0)
            .no_shrink()
            .px(10.0)
            .gap(10.0)
            .radius(14.0)
            .align_center()
            .bg(if reorder_here { pill_active() } else { surface().lerp(surface_hover(), h) })
            .stroke(
                if reorder_here { 2.0 } else { 1.0 },
                if reorder_here { accent() } else { border_subtle().lerp(border_glass(), h) },
            )
            .scale(if reorder_here { 1.015 } else { press })
            .offset(0.0, -2.0 * h)
            .child(text_raw(format!("{:02}", idx + 1), mono(10.5, text_tertiary().lerp(accent(), h)).lines(1)).w(20.0).no_shrink())
            .child(art)
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(2.0)
                    .child(text_raw(item.title(), bold(13.0, text_color()).lines(1)))
                    .child(text(subtitle(item), font(11.5, text_secondary()).lines(1))),
            );
        if h > 0.01 && !reorder_here {
            card = card.shadow(6.0 * h, 18.0 * h, Color::BLACK.with_alpha(0.36 * h));
        }
        card
    };

    let mut right = col().grow(1.0).min_w(0.0).gap(10.0);
    if two_cols {
        for chunk in rest.chunks(2).enumerate() {
            let (r_idx, pair) = chunk;
            let mut r = row().w_full().gap(10.0);
            for (c_idx, item) in pair.iter().enumerate() {
                let idx = 1 + r_idx * 2 + c_idx;
                r = r.child(right_tile(ui, covers, item, idx).w(0.0).grow(1.0));
            }
            if pair.len() == 1 {
                r = r.child(div().w(0.0).grow(1.0));
            }
            right = right.child(r);
        }
    } else {
        for (k, item) in rest.iter().take(3).enumerate() {
            right = right.child(right_tile(ui, covers, item, 1 + k));
        }
    }

    row()
        .w_full()
        .align_start()
        .gap(16.0)
        .pad(10.0, frame.gutter, 14.0, frame.content_x)
        .child(feat_card)
        .child(right)
}

// a square cover with two lines under it, artists get a circle and centred words, songs and albums a play button on hover
fn cover_card<'a>(ui: &mut Ui, covers: &mut Covers<'_>, item: &'a YTItem, shelf: usize, index: usize, library: Option<&'a LibrarySnapshot>) -> El<'a> {
    let me = id_pair("cover", shelf, index);
    let mut is_reorderable = false;
    match item {
        YTItem::Song(song) => ui.register_song_drag(me, song),
        YTItem::Playlist(p) => {
            let (cover, reorderable) = playlist_drag_meta(&p.id, p.thumbnail.as_deref(), library);
            is_reorderable = reorderable;
            ui.register_playlist_drag(me, &p.id, &p.title, cover, reorderable);
        }
        _ => {}
    }
    let h = hover(ui, me);
    let press = bounce(ui, me, 1.0, 0.97);
    let round = matches!(item, YTItem::Artist(_));
    let playable = matches!(item, YTItem::Song(_) | YTItem::Album(_));
    if ui.clicked(me) {
        covers.activate(item);
    }
    if ui.context_clicked(me) {
        covers.menu = Some(item.clone());
    }
    let art = artwork::artwork(covers, card_art(item, library), artwork::shape(item, 10.0), COVER_ART, COVER_ART)
        .child_if(playable && h > 0.001, || play_button(h));
    let words = if round { col().align_center() } else { col() };
    let reorder_here = is_reorderable && ui.is_playlist_drag_active() && ui.pointer_in(me);
    let mut card = col()
        .id(me)
        .w(COVER_CARD)
        .no_shrink()
        .p(COVER_PAD)
        .radius(13.0)
        .bg(if reorder_here { pill_active() } else { surface_hover().with_alpha(h * 0.92) })
        .stroke(1.0, border_glass().with_alpha(border_glass().a * (0.28 + 1.8 * h)))
        .scale(if reorder_here { 1.02 } else { press * (1.0 + 0.015 * h) })
        .offset(0.0, -3.0 * h)
        .child(art)
        .child(
            words
                .margin(8.0, 0.0, 0.0, 0.0)
                .min_w(0.0)
                .child(text_raw(item.title(), bold(13.0, text_color()).lines(1)))
                .child(text(subtitle(item), font(11.5, text_secondary()).lines(1)).margin(2.0, 0.0, 0.0, 0.0)),
        );
    if h > 0.01 && !reorder_here {
        card = card.shadow(8.0 * h, 22.0 * h, Color::BLACK.with_alpha(0.42 * h));
    }
    if reorder_here {
        card = card.stroke(2.0, accent());
    }
    card
}

// the light round play button that settles into the corner of a cover under the pointer
fn play_button<'a>(shown: f32) -> El<'a> {
    row()
        .absolute(None, Some(8.0), Some(8.0), None)
        .size(32.0, 32.0)
        .radius(16.0)
        .center()
        .bg(accent())
        .opacity(shown)
        .offset(0.0, 4.0 * (1.0 - shown))
        .child(icon("play", 11.0, accent_ink()).size(11.0, 13.0).margin(0.0, 0.0, 0.0, 2.0))
}

// a wide card with the video's still and its words over a dark top fade
fn video_card<'a>(ui: &mut Ui, covers: &mut Covers<'_>, song: &'a SongItem, shelf: usize, index: usize) -> El<'a> {
    let me = id_pair("video", shelf, index);
    ui.register_song_drag(me, song);
    let press = bounce(ui, me, 1.0, 0.97);
    if ui.clicked(me) {
        covers.picked = Some(song.clone());
    }
    if ui.context_clicked(me) {
        covers.menu = Some(YTItem::Song(song.clone()));
    }
    let still = format!("https://i.ytimg.com/vi/{}/hq720.jpg", song.id);
    let picture = covers.get(&still, VIDEO_W, VIDEO_H);
    div()
        .id(me)
        .size(VIDEO_W, VIDEO_H)
        .no_shrink()
        .radius(12.0)
        .bg(surface())
        .stroke(1.0, border_subtle())
        .scale(press)
        .clip()
        .child_opt(picture.map(|p| image(p).absolute(Some(0.0), None, None, Some(0.0)).size(VIDEO_W, VIDEO_H)))
        .child(div().absolute(Some(0.0), Some(0.0), None, Some(0.0)).h(VIDEO_H * 0.56).bg_vertical(Color::BLACK.with_alpha(0.68), Color::TRANSPARENT))
        .child(
            col()
                .absolute(Some(12.0), Some(14.0), None, Some(14.0))
                .child(text(video_title(&song.title), bold(14.0, text_color()).line_height(1.2).lines(2)))
                .child(text(song.artist_names(), font(12.0, text_secondary()).lines(1)).margin(2.0, 0.0, 0.0, 0.0)),
        )
}

// drops the official music video tag from a title on a card that already looks like a video
fn video_title(title: &str) -> String {
    const TAGS: [&str; 12] = ["official", "video", "mv", "m/v", "lyric", "lyrics", "audio", "visualizer", "visualiser", "4k", "hd", "uhd"];
    let mut out = String::with_capacity(title.len());
    let mut rest = title;
    while let Some(start) = rest.find(['(', '[']) {
        let close = if rest[start..].starts_with('(') { ')' } else { ']' };
        let Some(len) = rest[start..].find(close) else { break };
        let group = &rest[start..=start + len];
        out.push_str(&rest[..start]);
        // whole words only, so a feat. credit in brackets stays
        let lower = group.to_lowercase();
        let tagged = lower.split(|c: char| !(c.is_alphanumeric() || c == '/')).any(|w| TAGS.contains(&w));
        if !tagged {
            out.push_str(group);
        }
        rest = &rest[start + len + 1..];
    }
    out.push_str(rest);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

// the tall collections card, the cover fills it and the words sit on a dark foot with a chevron
fn collection_card<'a>(ui: &mut Ui, covers: &mut Covers<'_>, item: &'a YTItem, shelf: usize, index: usize) -> El<'a> {
    let me = id_pair("collection", shelf, index);
    if let YTItem::Playlist(p) = item {
        ui.register_playlist_drag(me, &p.id, &p.title, p.thumbnail.as_deref(), false);
    }
    let h = hover(ui, me);
    let press = bounce(ui, me, 1.0, 0.97);
    if ui.clicked(me) {
        covers.opened = super::opens(item);
    }
    if ui.context_clicked(me) {
        covers.menu = Some(item.clone());
    }
    let picture = item.thumbnail().and_then(|url| covers.get(url, COLLECTION_W, COLLECTION_H));
    let foot = row()
        .absolute(None, Some(0.0), Some(0.0), Some(0.0))
        .align_start()
        .gap(6.0)
        .pad(44.0, 12.0, 12.0, 12.0)
        .bg_vertical(Color::TRANSPARENT, Color::BLACK.with_alpha(0.88))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(text_raw(item.title(), display(15.0, text_color()).line_height(1.16).lines(2)))
                .child(text(subtitle(item), font(11.5, text_secondary()).lines(1)).margin(2.0, 0.0, 0.0, 0.0)),
        )
        .child(icon("chevron", 14.0, text_secondary()));
    div()
        .id(me)
        .size(COLLECTION_W, COLLECTION_H)
        .no_shrink()
        .radius(14.0)
        .bg(surface())
        .stroke(1.0, border_glass().with_alpha(border_glass().a * (0.65 + 1.4 * h)))
        .shadow(10.0 * h, 26.0 * h, Color::BLACK.with_alpha(0.46 * h))
        .scale(press * (1.0 + 0.015 * h))
        .offset(0.0, -3.0 * h)
        .clip()
        .child_opt(picture.map(|p| image(p).absolute(Some(0.0), None, None, Some(0.0)).size(COLLECTION_W, COLLECTION_H)))
        .child(foot)
}

// the paged song list, responsive 1/2/3 visible columns of three compact 48px rows
fn track_grid<'a>(ui: &mut Ui, covers: &mut Covers<'_>, songs: Vec<&'a SongItem>, shelf: usize, frame: &Frame, ranked: bool, scroll_x: f32) -> El<'a> {
    let (column_w, col_gap) = track_grid_metrics(frame);
    let cols = songs.len().div_ceil(GRID_ROWS);
    let (start, end, left, right) = visible_window(scroll_x, frame.width, frame.content_x, column_w, col_gap, cols);
    let hovered_row = (start..end).find_map(|c| {
        let from = c * GRID_ROWS;
        let to = (from + GRID_ROWS).min(songs.len());
        (from..to).find_map(|idx| {
            let me = id_pair("track", shelf, idx);
            let more = id_pair("track-more", shelf, idx);
            (ui.hovered(me) || ui.hovered(more)).then_some(me)
        })
    });
    let h_drop = hover_droplet(ui, id_at("shelf-track-hover", shelf), hovered_row, None, DropletStyle::hover(10.0));
    let mut cols_wrap = row().align_start().gap(col_gap).child(h_drop.layer);
    for c in start..end {
        let from = c * GRID_ROWS;
        let to = (from + GRID_ROWS).min(songs.len());
        let mut rows = col().w(column_w).no_shrink().gap(6.0);
        for (r, song) in songs[from..to].iter().enumerate() {
            let idx = from + r;
            let rank = ranked.then_some(idx + 1);
            rows = rows.child(track_row(ui, covers, song, shelf, idx, rank, h_drop.active_drawn));
        }
        cols_wrap = cols_wrap.child(rows);
    }
    row()
        .align_start()
        .scroll_x(id_at("shelf", shelf))
        .gap(col_gap)
        .pad(4.0, frame.gutter, 6.0, frame.content_x)
        .child_if(left > 0.0, || div().w(left).h(1.0).no_shrink())
        .child(cols_wrap)
        .child_if(right > 0.0, || div().w(right).h(1.0).no_shrink())
}

fn track_row<'a>(ui: &mut Ui, covers: &mut Covers<'_>, song: &'a SongItem, shelf: usize, index: usize, rank: Option<usize>, hover_drawn: bool) -> El<'a> {
    let me = id_pair("track", shelf, index);
    ui.register_song_drag(me, song);
    let more = id_pair("track-more", shelf, index);
    let h = hover(ui, me).max(hover(ui, more));
    if ui.clicked(me) {
        covers.picked = Some(song.clone());
    }
    if ui.context_clicked(me) || ui.clicked(more) {
        covers.menu = Some(YTItem::Song(song.clone()));
    }
    let dur = song.duration.filter(|&d| d > 0).map(format_duration);
    row()
        .id(me)
        .h(TRACK_ROW)
        .px(6.0)
        .gap(10.0)
        .radius(10.0)
        .align_center()
        .bg(if hover_drawn { Color::TRANSPARENT } else { surface_hover().with_alpha(h) })
        .stroke(1.0, if hover_drawn { Color::TRANSPARENT } else { border_glass().with_alpha(border_glass().a * h) })
        .child_opt(rank.map(|n| row().w(RANK_W).no_shrink().justify_center().child(text_raw(format!("{n:02}"), mono(12.0, text_tertiary().lerp(accent(), h)).lines(1)))))
        .child(artwork::artwork(covers, artwork::song_art(song), artwork::Shape::Rounded(8.0), 40.0, 40.0))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text_raw(song.title.as_str(), font(13.5, text_color()).lines(1)))
                .child(text(song.artist_names(), font(12.0, text_secondary()).lines(1))),
        )
        .child_opt(dur.map(|d| text_raw(d, mono(10.5, text_tertiary()).lines(1)).no_shrink()))
        .child_if(h > 0.01, || {
            let m_lit = hover(ui, more);
            row()
                .id(more)
                .size(28.0, 28.0)
                .radius(8.0)
                .center()
                .no_shrink()
                .opacity(h)
                .bg(surface_hover().with_alpha(m_lit))
                .child(icon("more", 14.0, text_secondary().lerp(text_color(), m_lit)))
        })
}

fn format_duration(secs: i64) -> String {
    format!("{}:{:02}", secs / 60, secs % 60)
}

// the line under a card's title, worded for each kind of thing
fn subtitle(item: &YTItem) -> String {
    match item {
        YTItem::Song(s) => s.artist_names(),
        YTItem::Album(a) => {
            let names = a.artists.iter().map(|x| x.name.as_str()).collect::<Vec<_>>().join(", ");
            if !names.is_empty() {
                names
            } else {
                a.year.map(|y| y.to_string()).unwrap_or_else(|| "Album".into())
            }
        }
        YTItem::Artist(a) => a.subtitle.clone().unwrap_or_else(|| "Artist".into()),
        YTItem::Playlist(p) => p.author.clone().or_else(|| p.song_count_text.clone()).unwrap_or_else(|| "Playlist".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::{content_width, shelf_height, video_title, Frame, Look};
    use natki_core::youtube::models::{AlbumItem, FeedSection, YTItem};

    #[test]
    fn video_tags_come_off_titles() {
        assert_eq!(video_title("Song (Official Music Video)"), "Song");
        assert_eq!(video_title("Song [Lyric Video] (4K)"), "Song");
        assert_eq!(video_title("Song (feat. Hudson) (Official Video)"), "Song (feat. Hudson)");
        assert_eq!(video_title("夜に駆ける (Official Music Video)"), "夜に駆ける");
    }

    #[test]
    fn content_width_handles_zero_one_and_many_items() {
        assert_eq!(content_width(0, 138.0, 16.0), 0.0);
        assert_eq!(content_width(1, 138.0, 16.0), 138.0);
        assert_eq!(content_width(3, 138.0, 16.0), 446.0);
    }

    #[test]
    fn shelf_height_distinguishes_editorial_showcase_from_regular_cover_shelf() {
        let items = (0..4)
            .map(|i| {
                YTItem::Album(AlbumItem {
                    browse_id: format!("a{i}"),
                    playlist_id: None,
                    title: format!("Album {i}"),
                    artists: vec![],
                    year: Some(2025),
                    thumbnail: String::new(),
                    explicit: false,
                })
            })
            .collect();
        let section = FeedSection { title: "Fresh".into(), label: None, thumbnail: None, more_browse_id: None, more_params: None, items };
        let frame = Frame { content_x: 32.0, gutter: 32.0, sticky_right: 0.0, width: 1200.0, top: 0.0, lift: 0.0, bottom: 0.0 };
        let first = shelf_height(&section, Look::Covers, 0, &frame);
        let later = shelf_height(&section, Look::Covers, 1, &frame);
        assert!(first > later, "editorial showcase ({first}) should be taller than regular cover shelf ({later})");
    }

    #[test]
    fn shelf_height_only_makes_room_for_a_label_it_has() {
        let plain = FeedSection { title: "History".into(), label: None, thumbnail: None, more_browse_id: None, more_params: None, items: vec![] };
        let empty = FeedSection { label: Some(String::new()), ..plain.clone() };
        let labelled = FeedSection { label: Some("Similar to".into()), ..plain.clone() };
        let frame = Frame { content_x: 32.0, gutter: 32.0, sticky_right: 0.0, width: 1200.0, top: 0.0, lift: 0.0, bottom: 0.0 };
        let height = |section: &FeedSection| shelf_height(section, Look::Covers, 1, &frame);
        assert_eq!(height(&plain), height(&empty));
        assert_eq!(height(&labelled) - height(&plain), 13.0);
    }
}
