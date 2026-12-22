// an album or playlist detail view with a light theme top wash, compact 1:1 cover header, and unified full-width track table

use super::shelves::Frame;
use super::{Covers, Opened};
use crate::backend::{Collection, CollectionId};
use crate::gfx::{Color, Fill, Rect, Scene};
use crate::theme::{bold, font, ACCENT, ACCENT_INK, BORDER_SUBTLE, PILL_ACTIVE, SURFACE, SURFACE_HOVER, TEXT, TEXT_SECONDARY, TEXT_TERTIARY};
use crate::transport::play_glyph;
use crate::ui::{col, div, icon, id, id_at, image, row, text, text_raw, El, Reorder, Ui};
use crate::widgets::{bounce, hover, text_field, TextFieldOpts};
use mochy_core::youtube::search::fold_phrase;
use std::collections::{HashMap, HashSet};

// unified 48px track table row (40px thumb + 4px vertical padding each side) with 2px gap => stride 50
const THUMB: f32 = 40.0;
const ROW_PAD: f32 = 4.0;
const NAME_GAP: f32 = 10.0;
const INDEX_W: f32 = 26.0;
const OFFLINE_W: f32 = 22.0;
const TIME_W: f32 = 52.0;
const MORE_W: f32 = 28.0;
const GRIP_W: f32 = 28.0;

const STRIDE: f32 = THUMB + ROW_PAD * 2.0 + 2.0;
const LIFTED: Color = Color::hex(0x2a2a2e);
const PILL_H: f32 = 34.0;
const THEME_SAMPLE: f32 = 56.0;

pub struct CollectionPage {
    pub opened: Opened,
    pub loaded: Option<Result<Collection, String>>,
    // one of your own playlists, whose songs can be dragged into a new order
    pub editable: bool,
    // compact live search filter inside this playlist or album
    pub filter: String,
}

pub enum Action {
    None,
    Play(usize),
    Shuffle,
    ToggleSave,
    DownloadAll,
    CancelDownloads,
    Back,
    Retry,
    // a song's menu, from its ••• (anchored there) or a right click (at the pointer)
    Menu(usize, bool),
}

impl CollectionPage {
    pub fn new(opened: Opened) -> Self {
        Self { opened, loaded: None, editable: false, filter: String::new() }
    }

    // reads a drag on your own playlist's rows, and a drop moves the song on the page at once so this frame already draws the new order, handing back the song and the one whose spot it took
    pub fn reorder(&mut self, ui: &mut Ui) -> (Reorder, Option<(String, String)>) {
        let count = self.collection().map_or(0, |c| c.songs.len());
        if !self.editable || count == 0 || !self.filter.trim().is_empty() {
            return (Reorder::default(), None);
        }
        let drag = ui.reorder(id("collection-rows"), count, STRIDE, |i| id_at("collection-grip", i));
        let Some((from, to, _)) = drag.dropped else { return (drag, None) };
        let Some(Ok(collection)) = self.loaded.as_mut() else { return (drag, None) };
        let moved = (collection.songs[from].id.clone(), collection.songs[to].id.clone());
        let song = collection.songs.remove(from);
        collection.songs.insert(to, song);
        (drag, Some(moved))
    }

    pub fn collection(&self) -> Option<&Collection> {
        self.loaded.as_ref().and_then(|r| r.as_ref().ok())
    }

    pub fn cover(&self) -> Option<&str> {
        self.collection().and_then(|c| c.cover.as_deref()).or(self.opened.cover.as_deref())
    }

    pub fn songs(&self) -> &[mochy_core::youtube::models::SongItem] {
        self.collection().map_or(&[], |c| c.songs.as_slice())
    }

    // subtle linear theme wash at the top of the collection view (0 backdrop blurs)
    pub fn backdrop(&self, scene: &mut Scene, covers: &mut Covers<'_>, area: Rect, theme: Color) {
        if let Some(u) = self.cover() {
            let _ = covers.get(u, THEME_SAMPLE, THEME_SAMPLE);
        }
        let wash = Rect::new(area.x, area.y, area.w, area.h.min(240.0));
        scene.fill(
            wash,
            0.0,
            Fill::Linear {
                from: (wash.x, wash.y),
                to: (wash.x, wash.bottom()),
                start: theme.with_alpha(0.20),
                end: Color::TRANSPARENT,
            },
        );
    }

    // playing is the song playing now, if any, so its row and the play pill can show it
    #[allow(clippy::too_many_arguments)]
    pub fn view<'a>(
        &'a mut self,
        ui: &mut Ui,
        covers: &mut Covers<'_>,
        frame: &Frame,
        area: Rect,
        playing: Option<&str>,
        sounding: bool,
        drag: &Reorder,
        offline_ids: &HashSet<String>,
        offline_broken: &HashSet<String>,
        offline_active: &HashMap<String, f32>,
        save_state: Option<bool>,
    ) -> (El<'a>, Action) {
        let mut action = Action::None;
        if ui.clicked(id("collection-back")) {
            action = Action::Back;
        }
        if ui.clicked(id("collection-play")) {
            action = Action::Play(0);
        }
        if ui.clicked(id("collection-shuffle")) {
            action = Action::Shuffle;
        }
        if save_state.is_some() && ui.clicked(id("collection-save")) {
            action = Action::ToggleSave;
        }
        if ui.clicked(id("collection-retry")) {
            action = Action::Retry;
        }
        if ui.clicked(id("collection-filter-clear")) {
            self.filter.clear();
        }
        let has_filter_input = self.collection().is_some_and(|c| c.songs.len() > 1);
        let search_box = if has_filter_input {
            let (field, _, _) = text_field(
                ui,
                id("collection-filter"),
                &mut self.filter,
                TextFieldOpts { placeholder: "Search in playlist...", max_len: 80, ..TextFieldOpts::default() },
            );
            let show_clear = !self.filter.is_empty();
            Some(
                row()
                    .w(210.0)
                    .h(PILL_H)
                    .gap(4.0)
                    .align_center()
                    .child(field.grow(1.0).min_w(0.0))
                    .child_if(show_clear, || {
                        row()
                            .id(id("collection-filter-clear"))
                            .size(24.0, 24.0)
                            .no_shrink()
                            .radius(12.0)
                            .center()
                            .bg(SURFACE.lerp(SURFACE_HOVER, hover(ui, id("collection-filter-clear"))))
                            .child(icon("close", 11.0, TEXT_SECONDARY))
                    }),
            )
        } else {
            None
        };
        let query_folded = fold_phrase(&self.filter);
        let songs = self.songs();
        let downloadable_count = songs.iter().filter(|s| s.source.is_none()).count();
        let done_count = songs.iter().filter(|s| offline_ids.contains(&s.id)).count();
        let active_count = songs.iter().filter(|s| offline_active.contains_key(&s.id)).count();
        let all_downloaded = downloadable_count > 0 && done_count >= downloadable_count;
        if ui.clicked(id("collection-download")) && downloadable_count > 0 {
            if active_count > 0 {
                action = Action::CancelDownloads;
            } else if !all_downloaded {
                action = Action::DownloadAll;
            }
        }
        let usable = (frame.width - frame.content_x - frame.gutter).max(240.0);
        let cover_size = if usable < 560.0 { 116.0 } else { 172.0 };
        let show_album = usable >= 720.0;
        let album_w = (usable * 0.22).clamp(130.0, 210.0);

        let (title, subtitle) = match self.collection() {
            Some(c) => (c.title.as_str(), c.subtitle.as_str()),
            None => (self.opened.title.as_str(), ""),
        };
        let eyebrow = match &self.opened.id {
            CollectionId::Album(_) => "Album",
            CollectionId::Playlist(_) => "Playlist",
        };
        let mine = self.songs().iter().any(|s| Some(s.id.as_str()) == playing);
        let sounding_here = mine && sounding;

        let back_id = id("collection-back");
        let back_lit = hover(ui, back_id);
        let back_btn = row()
            .id(back_id)
            .self_start()
            .h(32.0)
            .px(12.0)
            .gap(6.0)
            .radius(16.0)
            .align_center()
            .bg(SURFACE.lerp(SURFACE_HOVER, back_lit))
            .stroke(1.0, BORDER_SUBTLE)
            .child(icon("arrowLeft", 13.0, TEXT))
            .child(text("Back", bold(13.0, TEXT)));

        let play_id = id("collection-play");
        let play_lit = hover(ui, play_id);
        let play_press = bounce(ui, play_id, 1.0, 0.95);
        let glyph = play_glyph(ui, play_id, sounding_here, (12.0, 14.0), ACCENT_INK);
        let play = row()
            .id(play_id)
            .h(PILL_H)
            .px(16.0)
            .gap(7.0)
            .align_center()
            .radius(PILL_H * 0.5)
            .bg(ACCENT.with_alpha(0.92 + 0.08 * play_lit))
            .scale(play_press)
            .child(glyph)
            .child(text(if sounding_here { "Pause" } else { "Play" }, bold(13.0, ACCENT_INK)));

        let shuffle_id = id("collection-shuffle");
        let shuffle_lit = hover(ui, shuffle_id);
        let shuffle_press = bounce(ui, shuffle_id, 1.0, 0.94);
        let shuffle = row()
            .id(shuffle_id)
            .h(PILL_H)
            .px(14.0)
            .gap(6.0)
            .radius(PILL_H * 0.5)
            .align_center()
            .bg(SURFACE.lerp(SURFACE_HOVER, shuffle_lit))
            .stroke(1.0, BORDER_SUBTLE)
            .scale(shuffle_press)
            .child(icon("shuffle", 14.0, TEXT))
            .child(text("Shuffle", bold(13.0, TEXT)));

        let save_btn = save_state.map(|saved| {
            let save_id = id("collection-save");
            let save_lit = hover(ui, save_id);
            let save_press = bounce(ui, save_id, 1.0, 0.94);
            row()
                .id(save_id)
                .h(PILL_H)
                .px(14.0)
                .gap(6.0)
                .radius(PILL_H * 0.5)
                .align_center()
                .bg(if saved { PILL_ACTIVE } else { SURFACE.lerp(SURFACE_HOVER, save_lit) })
                .stroke(1.0, BORDER_SUBTLE)
                .scale(save_press)
                .child(icon(if saved { "heartFilled" } else { "heart" }, 13.0, if saved { ACCENT } else { TEXT }))
                .child(text(if saved { "Saved" } else { "Save" }, bold(13.0, TEXT)))
        });

        let dl_id = id("collection-download");
        let dl_lit = hover(ui, dl_id);
        let dl_press = bounce(ui, dl_id, 1.0, 0.94);
        let (dl_icon, dl_label) = if active_count > 0 {
            ("close", crate::i18n::tr(format!("Downloading ({done_count}/{downloadable_count})").into()).into_owned())
        } else if all_downloaded {
            ("check", crate::i18n::tr_str("Downloaded").to_string())
        } else {
            ("download", crate::i18n::tr_str("Download").to_string())
        };
        let dl_btn = row()
            .id(dl_id)
            .h(PILL_H)
            .px(14.0)
            .gap(6.0)
            .radius(PILL_H * 0.5)
            .align_center()
            .bg(if all_downloaded { PILL_ACTIVE } else { SURFACE.lerp(SURFACE_HOVER, dl_lit) })
            .stroke(1.0, BORDER_SUBTLE)
            .scale(dl_press)
            .child(icon(dl_icon, 13.0, if all_downloaded || active_count > 0 { ACCENT } else { TEXT }))
            .child(text(dl_label, bold(13.0, TEXT)));

        let cover_img = self.cover().and_then(|u| covers.get(u, cover_size, cover_size));
        let cover_box = match cover_img {
            Some(tex) => image(tex).size(cover_size, cover_size).no_shrink().radius(12.0).stroke(1.0, BORDER_SUBTLE),
            None => row()
                .size(cover_size, cover_size)
                .no_shrink()
                .radius(12.0)
                .center()
                .bg(SURFACE)
                .stroke(1.0, BORDER_SUBTLE)
                .child(icon("music", 32.0, TEXT_SECONDARY)),
        };

        let meta_col = col()
            .grow(1.0)
            .min_w(0.0)
            .gap(6.0)
            .child(text(eyebrow, font(12.0, TEXT_SECONDARY)))
            .child(text_raw(title, bold(28.0, TEXT).line_height(1.1).lines(2)))
            .child_if(!subtitle.is_empty(), || text_raw(subtitle, font(13.0, TEXT_SECONDARY).lines(1)))
            .child(
                row()
                    .gap(8.0)
                    .align_center()
                    .wrap()
                    .margin(6.0, 0.0, 0.0, 0.0)
                    .child(play)
                    .child(shuffle)
                    .child_opt(save_btn)
                    .child_if(downloadable_count > 0, || dl_btn)
                    .child_opt(search_box),
            );

        let hero_block_h = 32.0 + 16.0 + cover_size + 16.0;
        let hero_block = col()
            .w_full()
            .h(hero_block_h)
            .no_shrink()
            .child(back_btn.margin(0.0, 0.0, 16.0, 0.0))
            .child(row().w_full().h(cover_size).gap(20.0).align_center().child(cover_box).child(meta_col));

        let head_h = frame.top + hero_block_h + 2.0 + 30.0 + 2.0;
        let view = self.rows(ui, covers, frame, hero_block, head_h, area.h, show_album, album_w, playing, drag, &query_folded, offline_ids, offline_broken, offline_active, &mut action);
        (view, action)
    }

    #[allow(clippy::too_many_arguments)]
    fn rows<'a>(
        &'a self,
        ui: &mut Ui,
        covers: &mut Covers<'_>,
        frame: &Frame,
        hero_block: El<'a>,
        head_h: f32,
        viewport_h: f32,
        show_album: bool,
        album_w: f32,
        playing: Option<&str>,
        drag: &Reorder,
        query_folded: &str,
        offline_ids: &HashSet<String>,
        offline_broken: &HashSet<String>,
        offline_active: &HashMap<String, f32>,
        action: &mut Action,
    ) -> El<'a> {
        let list_id = id("collection-rows");
        let list = col()
            .scroll_y(list_id)
            .w_full()
            .h_full()
            .gap(2.0)
            .pad(frame.top, frame.gutter, frame.bottom, frame.content_x)
            .child(hero_block)
            .child(header(show_album, album_w, self.editable));
        match &self.loaded {
            None => {
                let block = |w: f32| div().h(12.0).w(w).radius(6.0).bg(SURFACE);
                let skeleton = move |_| {
                    row()
                        .h(THUMB + ROW_PAD * 2.0)
                        .px(6.0)
                        .gap(NAME_GAP)
                        .align_center()
                        .child(div().w(INDEX_W).no_shrink())
                        .child(div().size(THUMB, THUMB).radius(8.0).bg(SURFACE))
                        .child(block(180.0))
                };
                list.children((0..10).map(skeleton))
            }
            Some(Err(message)) => list
                .child(text_raw(crate::i18n::tr(message.as_str().into()), font(14.0, TEXT_SECONDARY)).margin(12.0, 0.0, 0.0, 0.0))
                .child(row().id(id("collection-retry")).self_start().h(34.0).px(16.0).radius(17.0).margin(10.0, 0.0, 0.0, 0.0).bg(ACCENT).child(text("Try again", bold(13.0, ACCENT_INK)))),
            Some(Ok(collection)) => {
                let is_filtered = !query_folded.is_empty();
                let visible_indices: Vec<usize> = collection
                    .songs
                    .iter()
                    .enumerate()
                    .filter(|(_, s)| song_matches_filter(s, query_folded))
                    .map(|(idx, _)| idx)
                    .collect();
                let count = visible_indices.len();
                if count == 0 && is_filtered {
                    return list.child(text("No songs match your search.", font(13.5, TEXT_SECONDARY)).margin(16.0, 0.0, 0.0, 8.0));
                }
                let stride = STRIDE;
                let scroll_y = ui.scroll_offset(list_id);
                let start = (((scroll_y - head_h) / stride).floor() as isize - 3).clamp(0, count as isize) as usize;
                let end = (((scroll_y - head_h + viewport_h) / stride).ceil() as isize + 3).clamp(start as isize, count as isize) as usize;
                let mut list = list;
                if start > 0 {
                    list = list.child(div().h((start as f32 * stride - 2.0).max(0.0)).no_shrink());
                }
                for &i in &visible_indices[start..end] {
                    let song = &collection.songs[i];
                    let me = id_at("collection-row", i);
                    let more = id_at("collection-more", i);
                    if ui.clicked(me) {
                        *action = Action::Play(i);
                    }
                    if ui.clicked(more) {
                        *action = Action::Menu(i, false);
                    }
                    if ui.context_clicked(me) || ui.context_clicked(more) {
                        *action = Action::Menu(i, true);
                    }
                    let lit = hover(ui, me).max(hover(ui, more));
                    let more_lit = hover(ui, more);
                    let current = Some(song.id.as_str()) == playing;
                    let thumb = covers.get(&song.thumbnail, THUMB, THUMB);
                    let art = div()
                        .size(THUMB, THUMB)
                        .no_shrink()
                        .radius(8.0)
                        .bg(SURFACE)
                        .clip()
                        .child_opt(thumb.map(|t| image(t).size(THUMB, THUMB)))
                        .child_if(current, || div().absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).center().bg(Color::BLACK.with_alpha(0.55)).child(icon("volume", 15.0, TEXT)));
                    let album_name = song.album.as_ref().map(|a| a.name.as_str()).filter(|n| !n.is_empty()).unwrap_or("");
                    let more_button = row()
                        .id(more)
                        .w(MORE_W)
                        .h(28.0)
                        .no_shrink()
                        .radius(8.0)
                        .center()
                        .opacity(if lit > 0.01 { lit } else { 0.35 })
                        .bg(SURFACE_HOVER.with_alpha(more_lit))
                        .child(icon("more", 14.0, TEXT_SECONDARY.lerp(TEXT, lit.max(more_lit))));
                    let mut line = row()
                        .id(me)
                        .w_full()
                        .h(THUMB + ROW_PAD * 2.0)
                        .px(6.0)
                        .gap(NAME_GAP)
                        .radius(10.0)
                        .align_center()
                        .bg(if current { PILL_ACTIVE } else { SURFACE_HOVER.with_alpha(lit) })
                        .child(row().w(INDEX_W).no_shrink().justify_center().child(text((i + 1).to_string(), font(11.5, TEXT_TERTIARY))))
                        .child(art)
                        .child(
                            col()
                                .grow(1.0)
                                .min_w(0.0)
                                .gap(2.0)
                                .child(text_raw(song.title.as_str(), font(13.5, TEXT).lines(1)))
                                .child(text(song.artist_names(), font(12.0, TEXT_SECONDARY).lines(1))),
                        )
                        .child_if(show_album, || text(album_name.to_string(), font(12.0, TEXT_SECONDARY).lines(1)).w(album_w).no_shrink())
                        .child(
                            row()
                                .w(OFFLINE_W)
                                .no_shrink()
                                .justify_center()
                                .child_opt(if offline_active.contains_key(&song.id) {
                                    Some(icon("download", 12.0, ACCENT))
                                } else if offline_broken.contains(&song.id) {
                                    Some(icon("info", 12.0, Color::hex(0xff8a80)))
                                } else if offline_ids.contains(&song.id) {
                                    Some(icon("check", 12.0, ACCENT))
                                } else {
                                    None
                                }),
                        )
                        .child(text(song.duration.map(clock).unwrap_or_default(), font(11.0, TEXT_TERTIARY).lines(1)).w(TIME_W).no_shrink())
                        .child(more_button);
                    if self.editable && !is_filtered {
                        let grip = id_at("collection-grip", i);
                        let grip_lit = hover(ui, grip);
                        line = line.child(row().id(grip).w(GRIP_W).h(28.0).no_shrink().radius(8.0).center().bg(SURFACE_HOVER.with_alpha(grip_lit)).child(icon("list", 14.0, TEXT_TERTIARY.lerp(TEXT, lit.max(grip_lit)))));
                        let shift = ui.reorder_shift(drag, i, id(&song.id), STRIDE);
                        if drag.lifts(i) {
                            line = line.bg(LIFTED).shadow(10.0, 24.0, Color::BLACK.with_alpha(0.45));
                        }
                        line = line.offset(0.0, shift);
                    }
                    list = list.child(line);
                }
                if end < count {
                    list = list.child(div().h(((count - end) as f32 * stride - 2.0).max(0.0)).no_shrink());
                }
                list
            }
        }
    }
}

// column titles aligned with the full-width track table rows
fn header<'a>(show_album: bool, album_w: f32, editable: bool) -> El<'a> {
    let label = |words: &'static str| text(words, font(11.5, TEXT_TERTIARY));
    row()
        .h(30.0)
        .no_shrink()
        .px(6.0)
        .gap(NAME_GAP)
        .align_center()
        .child(row().w(INDEX_W).no_shrink().justify_center().child(label("#")))
        .child(div().w(THUMB).no_shrink())
        .child(row().grow(1.0).min_w(0.0).child(label("Title")))
        .child_if(show_album, || row().w(album_w).no_shrink().child(label("Album")))
        .child(div().w(OFFLINE_W).no_shrink())
        .child(row().w(TIME_W).no_shrink().child(label("Time")))
        .child(div().w(MORE_W).no_shrink())
        .child_if(editable, || div().w(GRIP_W).no_shrink())
}

fn clock(seconds: i64) -> String {
    let s = seconds.max(0);
    format!("{}:{:02}", s / 60, s % 60)
}

fn song_matches_filter(song: &mochy_core::youtube::models::SongItem, query_folded: &str) -> bool {
    if query_folded.is_empty() {
        return true;
    }
    if fold_phrase(&song.title).contains(query_folded) {
        return true;
    }
    if song.artists.iter().any(|a| fold_phrase(&a.name).contains(query_folded)) {
        return true;
    }
    song.album.as_ref().is_some_and(|al| fold_phrase(&al.name).contains(query_folded))
}

#[cfg(test)]
mod tests {
    use super::*;
    use mochy_core::youtube::models::{AlbumRef, ArtistRef, SongItem};

    #[test]
    fn collection_filter_matches_diacritics_and_artists() {
        let song = SongItem {
            id: "s1".into(),
            title: "Em Của Ngày Hôm Qua".into(),
            artists: vec![ArtistRef { name: "Sơn Tùng M-TP".into(), id: None }],
            album: Some(AlbumRef { id: String::new(), name: "Tuyển Tập".into() }),
            duration: Some(230),
            thumbnail: String::new(),
            explicit: false,
            music_video_type: None,
            source: None,
        };
        assert!(song_matches_filter(&song, ""));
        assert!(song_matches_filter(&song, &fold_phrase("ngay hom qua")));
        assert!(song_matches_filter(&song, &fold_phrase("son tung")));
        assert!(song_matches_filter(&song, &fold_phrase("tuyen tap")));
        assert!(!song_matches_filter(&song, &fold_phrase("completely different")));
    }
}
