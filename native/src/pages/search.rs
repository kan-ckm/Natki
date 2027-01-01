// search page with live suggestions, instant library hits, spell corrections, filter chips and pagination

use super::artwork::{self, CoverChoice};
use super::library::parse_cover_choice;
use super::shelves::Frame;
use super::Covers;
use crate::backend::{SearchOutcome, LOCAL_LIKED_ID};
use crate::gfx::{Color, Fill, Rect};
use crate::theme::{bold, display, font, mono, accent, accent_ink, border_glass, border_subtle, pill_active, surface, surface_hover, text_color, text_secondary, text_tertiary};
use crate::ui::{col, div, hover_droplet, icon, id, id_at, paint, row, sub, text, text_raw, Curve, DropletStyle, El, Painter, Ui};
use crate::widgets::{bounce, filter_capsule, hover, text_field, TextFieldOpts};
use natki_core::library::{LibrarySnapshot, PlaylistSummary, SavedCollection, SavedCollectionKind};
use natki_core::local::LocalTrack;
use natki_core::youtube::models::{AlbumItem, MoodSection, PlaylistItem, SearchSuggestions, SongItem, YTItem};
use natki_core::youtube::search::{fold_phrase, search_words};
use std::collections::{HashMap, HashSet};

pub const FIELD: &str = "search-field";

// short settle delays so autocomplete feels instant while full search avoids wasted requests
const SETTLE: f32 = 0.28;
const SUGGEST_SETTLE: f32 = 0.14;
const SECTION_PREVIEW_LIMIT: usize = 5;

pub const FILTERS: [(&str, Option<&str>); 6] = [
    ("All", None),
    ("Songs", Some("songs")),
    ("Videos", Some("videos")),
    ("Albums", Some("albums")),
    ("Artists", Some("artists")),
    ("Playlists", Some("playlists")),
];
const FILTER_LABELS: [&str; 6] = ["All", "Songs", "Videos", "Albums", "Artists", "Playlists"];

// a category opened from the genre cards, shown as a page of its playlists
pub struct Category {
    pub title: String,
    pub color: Color,
    pub browse_id: String,
    pub items: Option<Result<Vec<YTItem>, String>>,
}

#[derive(Clone, PartialEq, Eq)]
struct LibraryCacheKey {
    query: String,
    filter: usize,
    hide_explicit: bool,
    counts: (usize, usize, usize, usize, usize, usize),
}

#[derive(Default)]
pub struct SearchPage {
    pub query: String,
    // which query and filter the current results belong to
    pub shown: Option<(String, usize)>,
    pub results: Option<Result<SearchOutcome, String>>,
    pub loading: bool,
    pub loading_more: bool,
    pub filter: usize,
    pub moods: Option<Result<Vec<MoodSection>, String>>,
    pub moods_asked: bool,
    mood_covers: HashMap<(String, Option<String>), Vec<String>>,
    mood_covers_requested: HashSet<(String, Option<String>)>,
    pub category: Option<Category>,
    pub suggestions: Option<(String, SearchSuggestions)>,
    typed_at: f32,
    last_asked: Option<(String, usize)>,
    suggest_asked: String,
    library_hits: Vec<YTItem>,
    library_key: Option<LibraryCacheKey>,
    // timestamps driving soft fade-ins when switching between browse/search and when fresh content lands
    was_searching: bool,
    mode_at: f32,
    results_at: f32,
    results_fresh: bool,
    suggestions_at: f32,
    suggestions_fresh: bool,
    moods_at: f32,
    moods_fresh: bool,
    category_at: f32,
    category_fresh: bool,
}

pub enum SearchAction {
    Search { query: String, filter: Option<&'static str>, submit: bool },
    LoadMore { query: String, filter: &'static str, token: String },
    Suggest(String),
    Moods,
    PrefetchMoodCovers { browse_id: String, params: Option<String> },
    OpenCategory { browse_id: String, params: Option<String>, title: String, color: Color },
    CloseCategory,
    Forget(usize),
    ToggleSaveCollection {
        id: String,
        kind: SavedCollectionKind,
        title: String,
        subtitle: Option<String>,
        cover: Option<String>,
    },
}

// everything the search page draws from besides itself
pub struct SearchViewArgs<'s, 'a> {
    pub frame: &'s Frame,
    pub history: &'a [String],
    pub library: Option<&'s LibrarySnapshot>,
    pub local_tracks: &'s [LocalTrack],
    pub hide_explicit: bool,
}

// the results as they are asked for and faded in
struct ResultsLook<'s> {
    width: f32,
    query: &'s str,
    mode_fade: f32,
}

impl SearchPage {
    pub fn accept(&mut self, query: String, filter: Option<String>, result: Result<SearchOutcome, String>) {
        let index = FILTERS.iter().position(|(_, f)| f.map(str::to_string) == filter).unwrap_or(0);
        if self.query.trim() == query && self.filter == index {
            self.loading = false;
            self.loading_more = false;
            self.shown = Some((query, index));
            self.results = Some(result);
            self.results_fresh = true;
        }
    }

    pub fn accept_more(&mut self, query: String, filter: String, result: Result<(Vec<YTItem>, Option<String>), String>) {
        let index = FILTERS.iter().position(|(_, f)| *f == Some(filter.as_str())).unwrap_or(0);
        if self.query.trim() != query || self.filter != index {
            return;
        }
        self.loading_more = false;
        if let (Ok((more, next)), Some(Ok(found))) = (result, self.results.as_mut()) {
            let mut seen: HashSet<String> = found.items.iter().map(YTItem::id).collect();
            for item in more {
                if seen.insert(item.id()) {
                    found.items.push(item);
                }
            }
            found.continuation = next;
        }
    }

    pub fn accept_suggestions(&mut self, query: String, suggestions: SearchSuggestions) {
        let current = self.query.trim();
        if current.is_empty() {
            return;
        }
        let fresh = current.eq_ignore_ascii_case(&query)
            || current.to_lowercase().starts_with(&query.to_lowercase())
            || query.to_lowercase().starts_with(&current.to_lowercase());
        if fresh {
            self.suggestions = Some((query, suggestions));
            self.suggestions_fresh = true;
        }
    }

    pub fn accept_category(&mut self, browse_id: String, result: Result<Vec<YTItem>, String>) {
        if let Some(c) = self.category.as_mut().filter(|c| c.browse_id == browse_id) {
            c.items = Some(result);
            self.category_fresh = true;
        }
    }

    pub fn accept_mood_covers(&mut self, browse_id: String, params: Option<String>, covers: Vec<String>) {
        self.mood_covers.insert((browse_id, params), covers);
    }

    fn prefetch_visible_moods(&mut self, ui: &Ui, frame: &Frame, has_history: bool, actions: &mut Vec<SearchAction>) {
        let Some(Ok(sections)) = &self.moods else { return; };
        let usable = (frame.width - frame.content_x - frame.gutter).max(240.0);
        let cols = if usable >= 920.0 { 4 } else if usable >= 640.0 { 3 } else { 2 };
        let scroll_y = ui.scroll_offset(id("search"));
        let view_h = ui.rect(id("search")).map_or(720.0, |r| r.h);
        let vis_top = scroll_y - 120.0;
        let vis_bot = scroll_y + view_h + 260.0;
        let mut y = frame.top + 34.0 + 16.0 + 42.0 + 16.0 + if has_history { 76.0 } else { 0.0 };
        for (sec_idx, section) in sections.iter().take(3).enumerate() {
            if sec_idx > 0 {
                y += 22.0;
            }
            y += 32.0;
            for chunk in section.items.chunks(cols) {
                let row_top = y;
                let row_bot = y + 84.0;
                if row_bot >= vis_top && row_top <= vis_bot {
                    for item in chunk {
                        if item.browse_id.is_empty() {
                            continue;
                        }
                        let key = (item.browse_id.clone(), item.params.clone());
                        if !self.mood_covers.contains_key(&key) && self.mood_covers_requested.insert(key.clone()) {
                            actions.push(SearchAction::PrefetchMoodCovers { browse_id: key.0, params: key.1 });
                        }
                    }
                }
                y += 94.0;
            }
        }
    }

    pub fn view<'a>(&'a mut self, ui: &mut Ui, covers: &mut Covers<'_>, args: SearchViewArgs<'_, 'a>) -> (El<'a>, Vec<SearchAction>) {
        let SearchViewArgs { frame, history, library, local_tracks, hide_explicit } = args;
        let mut actions = Vec::new();
        if !self.moods_asked {
            self.moods_asked = true;
            actions.push(SearchAction::Moods);
        }
        let now = ui.time();
        if self.moods.is_some() && !self.moods_fresh {
            self.moods_fresh = true;
            self.moods_at = now;
        }
        if self.category.is_some() {
            if self.category_fresh || self.category_at <= 0.0 {
                self.category_fresh = false;
                self.category_at = now;
            }
            if ui.clicked(id("search-category-back")) {
                self.category_at = 0.0;
                actions.push(SearchAction::CloseCategory);
            }
            let this: &'a Self = self;
            return (this.category_view(ui, covers, frame), actions);
        }
        self.category_at = 0.0;

        let (field, changed, submitted) = text_field(
            ui,
            id(FIELD),
            &mut self.query,
            TextFieldOpts {
                placeholder: "Songs, artists, albums, playlists, or a YouTube link",
                max_len: 160,
                icon: Some("search"),
                clearable: true,
                height: 42.0,
                radius: 21.0,
                px: 16.0,
                icon_size: 16.0,
                border: true,
                font_size: 14.5,
                bg: Some(surface()),
                ..TextFieldOpts::default()
            },
        );
        if changed {
            self.typed_at = now;
        }

        let mut forced_submit = submitted;
        self.handle_interactive_clicks(ui, history, now, &mut forced_submit, &mut actions);

        let query = self.query.trim().to_string();
        let searching = !query.is_empty();
        if searching != self.was_searching {
            self.was_searching = searching;
            self.mode_at = now;
        }
        if self.results_fresh {
            self.results_fresh = false;
            self.results_at = now;
        }
        if self.suggestions_fresh {
            self.suggestions_fresh = false;
            self.suggestions_at = now;
        }
        if query.is_empty() {
            self.shown = None;
            self.results = None;
            self.loading = false;
            self.loading_more = false;
            self.last_asked = None;
            self.suggestions = None;
            self.suggest_asked.clear();
            self.library_hits.clear();
            self.library_key = None;
        } else {
            self.refresh_library_hits(&query, library, local_tracks, hide_explicit);
            let is_url = natki_core::integrations::is_supported_music_url(&query);
            if !is_url && query.chars().count() >= 2 && self.suggest_asked != query {
                if now - self.typed_at > SUGGEST_SETTLE {
                    self.suggest_asked = query.clone();
                    actions.push(SearchAction::Suggest(query.clone()));
                } else {
                    ui.keep_moving();
                }
            }
            let wanted = (query.clone(), self.filter);
            let settled = is_url || now - self.typed_at > SETTLE;
            let already_sent = self.loading && self.last_asked.as_ref() == Some(&wanted);
            if (forced_submit || settled) && self.shown.as_ref() != Some(&wanted) && !already_sent {
                self.loading = true;
                self.loading_more = false;
                self.last_asked = Some(wanted);
                actions.push(SearchAction::Search {
                    query: query.clone(),
                    filter: FILTERS[self.filter].1,
                    submit: forced_submit,
                });
            } else if !settled && self.shown.as_ref() != Some(&wanted) {
                ui.keep_moving();
            }
        }

        if query.is_empty() && self.category.is_none() {
            self.prefetch_visible_moods(ui, frame, !history.is_empty(), &mut actions);
        }

        let this: &'a Self = self;
        let usable = (frame.width - frame.content_x - frame.gutter).max(240.0);
        let title = text_raw(crate::i18n::tr_str("Search"), display(28.0, text_color()));
        let search_bar = div().w_full().max_w(560.0).child(field);
        let mut body = col().w_full().gap(16.0).child(title).child(search_bar);
        let mode_fade = fade_progress(ui, this.mode_at, 0.22);
        if query.is_empty() {
            let cats_fade = fade_progress(ui, this.moods_at, 0.26) * mode_fade;
            if !history.is_empty() {
                body = body.child(history_chips(ui, history).opacity(mode_fade));
            }
            body = body.child(this.categories(ui, covers, usable, &mut actions).opacity(cats_fade).offset(0.0, 6.0 * (1.0 - cats_fade)));
        } else {
            let sug_fade = fade_progress(ui, this.suggestions_at.max(this.mode_at), 0.22) * mode_fade;
            if let Some(chips) = suggestion_chips(ui, &this.suggestions) {
                body = body.child(chips.opacity(sug_fade));
            }
            body = body
                .child(filter_capsule(ui, "search-chip", &FILTER_LABELS, this.filter).opacity(mode_fade))
                .child(this.results_view(ui, covers, ResultsLook { width: usable, query: &query, mode_fade }, library, &mut actions));
        }
        let page = col().scroll_y(id("search")).w_full().h_full().pad(frame.top, frame.gutter, frame.bottom, frame.content_x).child(body);
        (page, actions)
    }

    // processes clicks on history, suggestions, spell corrections, chips, see all and load more before layout borrows self
    fn handle_interactive_clicks(&mut self, ui: &mut Ui, history: &[String], now: f32, forced_submit: &mut bool, actions: &mut Vec<SearchAction>) {
        for (i, item) in history.iter().enumerate() {
            if ui.clicked(id_at("search-history", i)) {
                self.query = item.clone();
                self.typed_at = now - SETTLE;
                self.suggest_asked = item.trim().to_string();
                *forced_submit = true;
                ui.blur();
            }
            if ui.clicked(id_at("search-forget", i)) {
                actions.push(SearchAction::Forget(i));
            }
        }

        if let Some((_, sug)) = &self.suggestions {
            let picked = sug.queries.iter().take(6).enumerate().find_map(|(i, q)| ui.clicked(id_at("search-suggest", i)).then(|| q.clone()));
            if let Some(q) = picked {
                self.query = q.clone();
                self.typed_at = now - SETTLE;
                self.suggest_asked = q.trim().to_string();
                *forced_submit = true;
                ui.blur();
            }
        }

        if ui.clicked(id("search-correction")) {
            let corrected = self.results.as_ref().and_then(|r| r.as_ref().ok()).and_then(|found| {
                found.corrected_query.clone().or_else(|| found.did_you_mean.clone())
            });
            if let Some(next_q) = corrected {
                self.query = next_q.clone();
                self.typed_at = now - SETTLE;
                self.suggest_asked = next_q.trim().to_string();
                *forced_submit = true;
                ui.blur();
            }
        }

        for i in 0..FILTERS.len() {
            let via_chip = ui.clicked(id_at("search-chip", i));
            let via_see_all = i > 0 && ui.clicked(id_at("search-see-all", i));
            if (via_chip || via_see_all) && self.filter != i {
                self.filter = i;
                self.loading_more = false;
                self.typed_at = now - SETTLE;
            }
        }

        if self.filter > 0 && !self.loading_more && ui.clicked(id("search-load-more")) {
            if let (Some(Ok(found)), Some(filter_key)) = (&self.results, FILTERS[self.filter].1) {
                if let Some(token) = found.continuation.clone() {
                    let q = self.query.trim().to_string();
                    if !q.is_empty() {
                        self.loading_more = true;
                        actions.push(SearchAction::LoadMore { query: q, filter: filter_key, token });
                    }
                }
            }
        }
    }

    fn refresh_library_hits(&mut self, query: &str, library: Option<&LibrarySnapshot>, local_tracks: &[LocalTrack], hide_explicit: bool) {
        let counts = match library {
            Some(snap) => (
                snap.liked_ids.len(),
                snap.recent_songs.len(),
                snap.playlists.len(),
                snap.device_playlists.len(),
                snap.saved_collections.len(),
                local_tracks.len(),
            ),
            None if !local_tracks.is_empty() => (0, 0, 0, 0, 0, local_tracks.len()),
            None => {
                self.library_hits.clear();
                self.library_key = None;
                return;
            }
        };
        let key = LibraryCacheKey {
            query: query.to_string(),
            filter: self.filter,
            hide_explicit,
            counts,
        };
        if self.library_key.as_ref() == Some(&key) {
            return;
        }
        self.library_hits = match_library(library, local_tracks, query, self.filter, hide_explicit);
        self.library_key = Some(key);
    }

    fn results_view<'a>(&'a self, ui: &mut Ui, covers: &mut Covers<'_>, look: ResultsLook<'_>, library: Option<&LibrarySnapshot>, actions: &mut Vec<SearchAction>) -> El<'a> {
        let ResultsLook { width, query, mode_fade } = look;
        let mut list = col().w(width).gap(4.0);
        let loading_dim = ui.flag(id("search-loading-dim"), self.loading, 0.22);
        let arrive = fade_progress(ui, self.results_at, 0.24);
        let top_id = self
            .results
            .as_ref()
            .and_then(|r| r.as_ref().ok())
            .and_then(|f| f.top.as_ref())
            .map(YTItem::id);

        match &self.results {
            None => {
                if !self.library_hits.is_empty() {
                    list = list.child(self.library_block(ui, covers, None, library, actions));
                }
                if let Some((_, sug)) = &self.suggestions {
                    if !sug.items.is_empty() {
                        list = list.child(text("Instant matches", bold(16.0, text_secondary())).margin(8.0, 0.0, 4.0, 2.0));
                        let hovered = (0..sug.items.len().min(5)).find_map(|i| {
                            let me = id_at("search-instant", i);
                            (ui.hovered(me) || ui.hovered(id_at("search-instant-more", i)) || ui.hovered(sub(me, 9))).then_some(me)
                        });
                        let h_drop = hover_droplet(ui, id("search-instant-hover"), hovered, None, DropletStyle::hover(10.0));
                        let mut group = col().w_full().gap(2.0).child(h_drop.layer);
                        for (i, item) in sug.items.iter().take(5).enumerate() {
                            group = group.child(result_row(ui, covers, ResultRow {
                                    item,
                                    me: id_at("search-instant", i),
                                    more: id_at("search-instant-more", i),
                                    library,
                                    hover_drawn: h_drop.active_drawn,
                                }, actions));
                        }
                        list = list.child(group);
                    }
                }
                let pulse = 0.55 + 0.35 * (ui.time() * 3.2).sin().abs();
                ui.keep_moving();
                return list
                    .child(text("Searching...", font(13.5, text_secondary())).opacity(pulse).margin(8.0, 0.0, 0.0, 2.0))
                    .opacity(mode_fade)
                    .offset(0.0, 6.0 * (1.0 - mode_fade));
            }
            Some(Err(message)) => {
                if !self.library_hits.is_empty() {
                    list = list.child(self.library_block(ui, covers, None, library, actions));
                }
                let alpha = mode_fade * arrive;
                return list
                    .child(text(crate::i18n::tr(message.clone().into()), font(13.5, text_secondary())).margin(8.0, 0.0, 0.0, 2.0))
                    .opacity(alpha)
                    .offset(0.0, 6.0 * (1.0 - alpha));
            }
            Some(Ok(found)) => {
                if let Some(banner) = correction_banner(ui, query, found) {
                    list = list.child(banner.margin(0.0, 0.0, 8.0, 2.0));
                }
                let mut index = 0usize;
                let mut skip_section = None;
                let songs_idx = (self.filter == 0 && width >= 760.0)
                    .then(|| found.sections.iter().position(|s| s.title == "Songs" && !s.items.is_empty()))
                    .flatten();
                if let (Some(top), Some(si)) = (&found.top, songs_idx) {
                    skip_section = Some(si);
                    let songs_sec = &found.sections[si];
                    let left = col()
                        .grow(38.0)
                        .w(0.0)
                        .min_w(250.0)
                        .gap(8.0)
                        .child(text("Top result", bold(16.0, text_secondary())))
                        .child(top_card(ui, covers, top, library, actions));
                    let mut right = col()
                        .grow(62.0)
                        .w(0.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(section_header(ui, &songs_sec.title, songs_sec.items.len() > 4));
                    let song_count = songs_sec.items.len().min(4);
                    let hovered = (0..song_count).find_map(|k| {
                        let me = id_at("search-row", index + k);
                        (ui.hovered(me) || ui.hovered(id_at("search-more", index + k)) || ui.hovered(sub(me, 9))).then_some(me)
                    });
                    let h_drop = hover_droplet(ui, id("search-top-songs-hover"), hovered, None, DropletStyle::hover(10.0));
                    let mut group = col().w_full().gap(2.0).child(h_drop.layer);
                    for item in songs_sec.items.iter().take(4) {
                        group = group.child(result_row(ui, covers, ResultRow { item, me: id_at("search-row", index), more: id_at("search-more", index), library, hover_drawn: h_drop.active_drawn }, actions));
                        index += 1;
                    }
                    right = right.child(group);
                    list = list.child(row().w_full().gap(16.0).align_start().margin(0.0, 0.0, 10.0, 0.0).child(left).child(right));
                } else if let Some(top) = &found.top {
                    list = list.child(top_card(ui, covers, top, library, actions).margin(0.0, 0.0, 10.0, 0.0));
                }
                if !self.library_hits.is_empty() {
                    let lib_block = self.library_block(ui, covers, top_id.as_deref(), library, actions);
                    list = list.child(lib_block);
                }
                for (si, section) in found.sections.iter().enumerate() {
                    if skip_section == Some(si) || section.items.is_empty() {
                        continue;
                    }
                    list = list.child(section_header(ui, &section.title, section.items.len() > SECTION_PREVIEW_LIMIT));
                    let count = section.items.len().min(SECTION_PREVIEW_LIMIT);
                    let hovered = (0..count).find_map(|k| {
                        let me = id_at("search-row", index + k);
                        (ui.hovered(me) || ui.hovered(id_at("search-more", index + k)) || ui.hovered(sub(me, 9))).then_some(me)
                    });
                    let h_drop = hover_droplet(ui, id_at("search-sec-hover", si), hovered, None, DropletStyle::hover(10.0));
                    let mut group = col().w_full().gap(2.0).child(h_drop.layer);
                    for item in section.items.iter().take(SECTION_PREVIEW_LIMIT) {
                        group = group.child(result_row(ui, covers, ResultRow { item, me: id_at("search-row", index), more: id_at("search-more", index), library, hover_drawn: h_drop.active_drawn }, actions));
                        index += 1;
                    }
                    list = list.child(group);
                }
                if !found.items.is_empty() {
                    let hovered = (0..found.items.len()).find_map(|k| {
                        let me = id_at("search-row", index + k);
                        (ui.hovered(me) || ui.hovered(id_at("search-more", index + k)) || ui.hovered(sub(me, 9))).then_some(me)
                    });
                    let h_drop = hover_droplet(ui, id("search-items-hover"), hovered, None, DropletStyle::hover(10.0));
                    let mut group = col().w_full().gap(2.0).child(h_drop.layer);
                    for item in &found.items {
                        group = group.child(result_row(ui, covers, ResultRow { item, me: id_at("search-row", index), more: id_at("search-more", index), library, hover_drawn: h_drop.active_drawn }, actions));
                        index += 1;
                    }
                    list = list.child(group);
                }
                if self.filter > 0 && found.continuation.is_some() {
                    list = list.child(load_more_button(ui, self.loading_more).margin(12.0, 0.0, 0.0, 0.0));
                }
                if index == 0 && found.top.is_none() && self.library_hits.is_empty() {
                    list = list.child(text("Nothing came up. Try other words.", font(14.0, text_secondary())));
                }
            }
        }
        let appear = mode_fade * arrive;
        list.opacity(appear * (1.0 - 0.42 * loading_dim)).offset(0.0, 6.0 * (1.0 - appear))
    }

    fn library_block<'a>(
        &'a self,
        ui: &mut Ui,
        covers: &mut Covers<'_>,
        skip_id: Option<&str>,
        library: Option<&LibrarySnapshot>,
        actions: &mut Vec<SearchAction>,
    ) -> El<'a> {
        let items: Vec<&YTItem> = self
            .library_hits
            .iter()
            .filter(|item| skip_id != Some(item.id().as_str()))
            .collect();
        if items.is_empty() {
            return col();
        }
        let mut block = col().w_full().gap(4.0).child(
            row()
                .gap(7.0)
                .align_center()
                .margin(6.0, 0.0, 4.0, 4.0)
                .child(icon("library", 14.0, text_secondary()))
                .child(text("From your library", bold(16.0, text_secondary()))),
        );
        let hovered = (0..items.len()).find_map(|i| {
            let me = id_at("search-lib", i);
            (ui.hovered(me) || ui.hovered(id_at("search-lib-more", i)) || ui.hovered(sub(me, 9))).then_some(me)
        });
        let h_drop = hover_droplet(ui, id("search-lib-hover"), hovered, None, DropletStyle::hover(10.0));
        let mut group = col().w_full().gap(2.0).child(h_drop.layer);
        for (i, item) in items.into_iter().enumerate() {
            group = group.child(result_row(ui, covers, ResultRow { item, me: id_at("search-lib", i), more: id_at("search-lib-more", i), library, hover_drawn: h_drop.active_drawn }, actions));
        }
        block = block.child(group);
        block.margin(0.0, 0.0, 8.0, 0.0)
    }

    // moods and genres, responsive matte bento grid with desaturated dark washes, 3px accent bar, and overlapping right-corner covers
    fn categories<'a>(&self, ui: &mut Ui, covers: &mut Covers<'_>, usable: f32, actions: &mut Vec<SearchAction>) -> El<'a> {
        let Some(Ok(sections)) = &self.moods else {
            let line = if matches!(self.moods, Some(Err(_))) { "Couldn't load the categories." } else { "" };
            return col().child(text(line, font(14.0, text_secondary())));
        };
        let cols = if usable >= 920.0 { 4 } else if usable >= 640.0 { 3 } else { 2 };
        let card_w = (usable - 12.0 * (cols as f32 - 1.0)) / cols as f32;
        let compact_card = card_w < 190.0;
        let right_pad = if compact_card { 60.0 } else { 96.0 };
        let title_max_w = (card_w - 16.0 - right_pad).max(60.0);
        let mut grid = col().w_full().gap(22.0);
        let mut n = 0usize;
        for section in sections.iter().take(3) {
            let mut rows = col().w_full().gap(10.0).child(text(section.title.clone(), bold(16.0, text_secondary())));
            for chunk in section.items.chunks(cols) {
                let mut r = row().w_full().gap(12.0);
                for item in chunk {
                    let me = id_at("search-mood", n);
                    n += 1;
                    let raw = item.stripe_color.map(|c| Color::hex((c & 0xff_ffff) as u32)).unwrap_or(surface_hover());
                    let muted = desaturate_dark(raw);
                    if ui.clicked(me) {
                        actions.push(SearchAction::OpenCategory {
                            browse_id: item.browse_id.clone(),
                            params: item.params.clone(),
                            title: item.title.clone(),
                            color: raw,
                        });
                    }
                    let lit = hover(ui, me);
                    let press = bounce(ui, me, 1.0, 0.97);
                    let bar = raw.with_alpha(0.75 + 0.25 * lit);
                    let urls = self.mood_covers.get(&(item.browse_id.clone(), item.params.clone()));
                    let front_img = urls.and_then(|v| v.first()).and_then(|u| covers.get(u, 60.0, 60.0));
                    let back_img = if !compact_card {
                        urls.and_then(|v| v.get(1)).and_then(|u| covers.get(u, 54.0, 54.0))
                    } else {
                        None
                    };
                    let back_fade = ui.flag(sub(me, 11), back_img.is_some(), 0.24);
                    let front_fade = ui.flag(sub(me, 12), front_img.is_some(), 0.24);

                    let card = div()
                        .id(me)
                        .grow(1.0)
                        .w(0.0)
                        .min_w(0.0)
                        .h(84.0)
                        .radius(14.0)
                        .stroke(1.0, border_subtle())
                        .clip()
                        .scale(press)
                        .child(
                            paint(move |p: &mut Painter<'_>, rect: Rect| {
                                let start = muted.lerp(surface_hover(), 0.25 * lit);
                                let end = surface().lerp(surface_hover(), 0.35 * lit);
                                p.scene.fill(
                                    rect,
                                    14.0,
                                    Fill::Linear { from: (rect.x, rect.y), to: (rect.right(), rect.y), start, end },
                                );
                                p.scene.fill(Rect::new(rect.x, rect.y, 3.0, rect.h), 0.0, bar);
                                if back_img.is_some() || front_img.is_some() {
                                    p.scene.push_clip(rect, 14.0);
                                    if let Some(tex) = back_img.filter(|_| back_fade > 0.005) {
                                        let back_rect = Rect::new(rect.right() - 86.0 - 3.0 * lit, rect.y + 9.0 - 1.0 * lit, 54.0, 54.0);
                                        p.scene.soft(back_rect.translate(0.0, 3.0), 10.0, 8.0, Color::BLACK.with_alpha(0.32 * back_fade));
                                        p.scene.image(tex, back_rect, 10.0, back_fade);
                                        p.scene.fill(back_rect, 10.0, Color::BLACK.with_alpha(0.15 * back_fade));
                                        p.scene.stroke(back_rect, 10.0, 1.0, border_glass().with_alpha(border_glass().a * back_fade));
                                    }
                                    if let Some(tex) = front_img.filter(|_| front_fade > 0.005) {
                                        let (sz, rx, ry) = if compact_card {
                                            (50.0, rect.right() - 48.0, rect.y + 34.0)
                                        } else {
                                            (60.0, rect.right() - 56.0, rect.y + 28.0)
                                        };
                                        let front_rect = Rect::new(rx - 2.0 * lit, ry - 2.0 * lit, sz, sz);
                                        p.scene.soft(front_rect.translate(-2.0, 4.0), 10.0, 12.0, Color::BLACK.with_alpha(0.45 * front_fade));
                                        p.scene.image(tex, front_rect, 10.0, front_fade);
                                        p.scene.stroke(front_rect, 10.0, 1.0, border_glass().with_alpha(border_glass().a * front_fade));
                                    }
                                    p.scene.pop_clip();
                                }
                            })
                            .absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0)),
                        )
                        .child(text(item.title.clone(), bold(14.5, text_color()).lines(2)).max_w(title_max_w).absolute(Some(14.0), Some(right_pad), None, Some(16.0)));
                    r = r.child(card);
                }
                for _ in chunk.len()..cols {
                    r = r.child(div().grow(1.0).w(0.0));
                }
                rows = rows.child(r);
            }
            grid = grid.child(rows);
        }
        grid
    }

    // a category page of playlists under a soft wash of its colour
    fn category_view<'a>(&'a self, ui: &mut Ui, covers: &mut Covers<'_>, frame: &Frame) -> El<'a> {
        let Some(cat) = &self.category else { return col() };
        let color = desaturate_dark(cat.color);
        let wash = paint(move |p: &mut Painter<'_>, r: Rect| {
            p.scene.fill(r, 0.0, Fill::Linear { from: (0.0, r.y), to: (0.0, r.bottom()), start: color.with_alpha(0.32), end: Color::TRANSPARENT });
        })
        .absolute(Some(0.0), Some(0.0), None, Some(0.0))
        .h(200.0);
        let back_me = id("search-category-back");
        let lit = hover(ui, back_me);
        let back = row()
            .id(back_me)
            .self_start()
            .h(32.0)
            .px(12.0)
            .gap(6.0)
            .radius(16.0)
            .align_center()
            .bg(surface().lerp(surface_hover(), lit))
            .stroke(1.0, border_subtle())
            .child(icon("arrowLeft", 14.0, text_color()))
            .child(text("Search", bold(13.0, text_color())));
        let mut body = col().w_full().gap(16.0).child(back).child(text(cat.title.clone(), bold(28.0, text_color())));
        match &cat.items {
            None => body = body.child(text("Opening...", font(14.0, text_secondary()))),
            Some(Err(message)) => body = body.child(text(crate::i18n::tr(message.clone().into()), font(14.0, text_secondary()))),
            Some(Ok(items)) => {
                let usable = (frame.width - frame.content_x - frame.gutter).max(200.0);
                let per_row = ((usable + 14.0) / (156.0 + 14.0)).floor().max(2.0) as usize;
                let card_w = (usable - 14.0 * (per_row as f32 - 1.0)) / per_row as f32;
                let mut grid = col().w_full().gap(18.0);
                for (r, chunk) in items.chunks(per_row).enumerate() {
                    let mut line = row().w_full().gap(14.0).align_start();
                    for (k, item) in chunk.iter().enumerate() {
                        line = line.child(grid_card(ui, covers, item, r * per_row + k, card_w));
                    }
                    grid = grid.child(line);
                }
                body = body.child(grid);
            }
        }
        let cat_fade = fade_progress(ui, self.category_at, 0.24);
        col()
            .scroll_y(id("search-category"))
            .w_full()
            .h_full()
            .child(wash.opacity(cat_fade))
            .child(col().w_full().pad(frame.top, frame.gutter, frame.bottom, frame.content_x).child(body).opacity(cat_fade).offset(0.0, 6.0 * (1.0 - cat_fade)))
    }
}

// smooth 0..1 fade-in progress driven from a start timestamp, keeping frames ticking until settled
fn fade_progress(ui: &mut Ui, since: f32, dur: f32) -> f32 {
    if since <= 0.0 || dur <= 0.0 {
        return 1.0;
    }
    let u = ((ui.time() - since) / dur).clamp(0.0, 1.0);
    if u < 1.0 {
        ui.keep_moving();
    }
    Curve::FastOutSlowIn.at(u)
}

fn section_filter_index(title: &str) -> Option<usize> {
    match title {
        "Songs" => Some(1),
        "Videos" => Some(2),
        "Albums" => Some(3),
        "Artists" => Some(4),
        "Playlists" => Some(5),
        _ => None,
    }
}

fn section_header<'a>(ui: &mut Ui, title: &str, has_more: bool) -> El<'a> {
    let chip = section_filter_index(title);
    let mut header = row()
        .w_full()
        .align_center()
        .margin(14.0, 0.0, 4.0, 4.0)
        .child(text(title.to_string(), bold(17.0, text_secondary())).grow(1.0).min_w(0.0));
    if let Some(chip_idx) = chip {
        let me = id_at("search-see-all", chip_idx);
        let lit = hover(ui, me);
        let label = if has_more { "See all" } else { "More" };
        header = header.child(
            row()
                .id(me)
                .gap(4.0)
                .px(10.0)
                .py(5.0)
                .radius(999.0)
                .align_center()
                .bg(surface_hover().with_alpha(lit))
                .child(text(label, bold(12.5, text_secondary().lerp(text_color(), lit))))
                .child(icon("chevron", 11.0, text_secondary().lerp(text_color(), lit))),
        );
    }
    header
}

fn correction_banner<'a>(ui: &mut Ui, query: &str, found: &SearchOutcome) -> Option<El<'a>> {
    let (prefix, target) = if let Some(c) = found.corrected_query.as_deref().filter(|c| !c.eq_ignore_ascii_case(query)) {
        ("Showing results for", c)
    } else if let Some(d) = found.did_you_mean.as_deref().filter(|d| !d.eq_ignore_ascii_case(query)) {
        ("Did you mean", d)
    } else {
        return None;
    };
    let me = id("search-correction");
    let lit = hover(ui, me);
    Some(
        row()
            .gap(8.0)
            .align_center()
            .child(text(prefix, font(13.5, text_secondary())))
            .child(
                row()
                    .id(me)
                    .px(12.0)
                    .py(5.0)
                    .radius(999.0)
                    .bg(surface().lerp(surface_hover(), lit))
                    .stroke(1.0, border_subtle())
                    .child(text(target.to_string(), bold(13.5, text_color()))),
            ),
    )
}

fn load_more_button<'a>(ui: &mut Ui, loading: bool) -> El<'a> {
    let me = id("search-load-more");
    let lit = hover(ui, me);
    let press = bounce(ui, me, 1.0, 0.97);
    row()
        .id(me)
        .self_start()
        .h(34.0)
        .px(16.0)
        .radius(17.0)
        .center()
        .bg(surface().lerp(surface_hover(), lit))
        .stroke(1.0, border_subtle())
        .scale(press)
        .opacity(if loading { 0.6 } else { 1.0 })
        .child(text(if loading { "Loading more..." } else { "Load more" }, bold(13.0, text_color())))
}

fn suggestion_chips<'a>(ui: &mut Ui, suggestions: &'a Option<(String, SearchSuggestions)>) -> Option<El<'a>> {
    let (_, sug) = suggestions.as_ref()?;
    if sug.queries.is_empty() {
        return None;
    }
    let mut chips = row().w_full().wrap().gap(8.0);
    for (i, q) in sug.queries.iter().take(6).enumerate() {
        let me = id_at("search-suggest", i);
        let lit = hover(ui, me);
        let press = bounce(ui, me, 1.0, 0.96);
        chips = chips.child(
            row()
                .id(me)
                .h(30.0)
                .px(12.0)
                .gap(6.0)
                .radius(15.0)
                .align_center()
                .bg(surface().lerp(surface_hover(), lit))
                .stroke(1.0, border_subtle())
                .scale(press)
                .child(icon("search", 12.0, text_secondary()))
                .child(text_raw(q.as_str(), font(12.5, text_color()).lines(1))),
        );
    }
    Some(chips)
}

fn history_chips<'a>(ui: &mut Ui, history: &'a [String]) -> El<'a> {
    let mut wrap = row().w_full().wrap().gap(8.0);
    for (i, item) in history.iter().enumerate().take(12) {
        let me = id_at("search-history", i);
        let forget = id_at("search-forget", i);
        let lit = hover(ui, me).max(hover(ui, forget));
        let f_lit = hover(ui, forget);
        wrap = wrap.child(
            row()
                .h(32.0)
                .pad(0.0, 6.0, 0.0, 12.0)
                .gap(6.0)
                .radius(16.0)
                .align_center()
                .bg(surface().lerp(surface_hover(), lit))
                .stroke(1.0, border_subtle())
                .child(
                    row()
                        .id(me)
                        .gap(6.0)
                        .align_center()
                        .child(icon("clock", 12.0, text_secondary()))
                        .child(text_raw(item.as_str(), font(12.5, text_color()).lines(1))),
                )
                .child(
                    row()
                        .id(forget)
                        .size(20.0, 20.0)
                        .radius(10.0)
                        .center()
                        .bg(surface_hover().with_alpha(f_lit))
                        .child(icon("close", 10.0, text_secondary().lerp(text_color(), f_lit))),
                ),
        );
    }
    col().w_full().gap(8.0).child(text("Recent searches", bold(13.5, text_secondary()))).child(wrap)
}

fn desaturate_dark(c: Color) -> Color {
    let max = c.r.max(c.g).max(c.b);
    let min = c.r.min(c.g).min(c.b);
    let mut l = (max + min) * 0.5;
    let d = max - min;
    let (h, mut s) = if d < 1e-5 {
        (0.0, 0.0)
    } else {
        let s = if l > 0.5 { d / (2.0 - max - min).max(1e-5) } else { d / (max + min).max(1e-5) };
        let h = if (max - c.r).abs() < 1e-5 {
            ((c.g - c.b) / d + if c.g < c.b { 6.0 } else { 0.0 }) / 6.0
        } else if (max - c.g).abs() < 1e-5 {
            ((c.b - c.r) / d + 2.0) / 6.0
        } else {
            ((c.r - c.g) / d + 4.0) / 6.0
        };
        (h, s)
    };
    s = s.min(0.32);
    l = l.clamp(0.10, 0.22);
    let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let p = 2.0 * l - q;
    let hue = |t: f32| {
        let t = t.rem_euclid(1.0);
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    Color::rgba(hue(h + 1.0 / 3.0), hue(h), hue(h - 1.0 / 3.0), 1.0)
}

// returns save metadata and current bookmark state for external YouTube Music playlists and albums
fn save_target(item: &YTItem, library: Option<&LibrarySnapshot>) -> Option<(SavedCollectionKind, String, String, Option<String>, Option<String>, bool)> {
    match item {
        YTItem::Playlist(p) => {
            if p.id == LOCAL_LIKED_ID {
                return None;
            }
            if let Some(snap) = library {
                if snap.playlists.iter().chain(&snap.device_playlists).any(|l| l.id == p.id) {
                    return None;
                }
            }
            let saved = library.is_some_and(|s| s.is_collection_saved(SavedCollectionKind::Playlist, &p.id));
            Some((
                SavedCollectionKind::Playlist,
                p.id.clone(),
                p.title.clone(),
                p.author.clone().or_else(|| p.song_count_text.clone()),
                p.thumbnail.clone(),
                saved,
            ))
        }
        YTItem::Album(a) => {
            let saved = library.is_some_and(|s| s.is_collection_saved(SavedCollectionKind::Album, &a.browse_id));
            let artists = a.artists.iter().map(|ar| ar.name.as_str()).collect::<Vec<_>>().join(", ");
            let subtitle = match (artists.is_empty(), a.year) {
                (false, Some(y)) => Some(format!("{artists} · {y}")),
                (false, None) => Some(artists),
                (true, Some(y)) => Some(y.to_string()),
                (true, None) => None,
            };
            Some((
                SavedCollectionKind::Album,
                a.browse_id.clone(),
                a.title.clone(),
                subtitle,
                (!a.thumbnail.is_empty()).then(|| a.thumbnail.clone()),
                saved,
            ))
        }
        _ => None,
    }
}

// compact card for the best answer with kind badge, explicit pill and accent play button
fn top_card<'a>(
    ui: &mut Ui,
    covers: &mut Covers<'_>,
    item: &'a YTItem,
    library: Option<&LibrarySnapshot>,
    actions: &mut Vec<SearchAction>,
) -> El<'a> {
    let me = id("search-top");
    match item {
        YTItem::Song(song) => ui.register_song_drag(me, song),
        YTItem::Playlist(p) => ui.register_playlist_drag(me, &p.id, &p.title, p.thumbnail.as_deref(), false),
        _ => {}
    }
    let play = sub(me, 4);
    let save_id = sub(me, 5);
    let save_info = save_target(item, library);
    let lit = hover(ui, me).max(hover(ui, play)).max(if save_info.is_some() { hover(ui, save_id) } else { 0.0 });
    if ui.clicked(me) || ui.clicked(play) {
        covers.activate(item);
    }
    if ui.context_clicked(me) {
        covers.menu = Some(item.clone());
    }
    let save_btn = save_info.map(|(kind, cid, title, subtitle, cover, saved)| {
        let s_lit = hover(ui, save_id);
        let s_on = ui.active_t(sub(save_id, 1), saved);
        let s_press = bounce(ui, save_id, 1.0, 0.9);
        if ui.clicked(save_id) {
            actions.push(SearchAction::ToggleSaveCollection { id: cid, kind, title, subtitle, cover });
        }
        row()
            .id(save_id)
            .size(34.0, 34.0)
            .radius(17.0)
            .center()
            .no_shrink()
            .bg(surface_hover().with_alpha(s_lit).lerp(pill_active(), s_on))
            .stroke(1.0, border_subtle())
            .scale(s_press)
            .child(icon(if saved { "heartFilled" } else { "heart" }, 15.0, text_secondary().lerp(text_color(), s_lit).lerp(accent(), s_on)))
    });
    let round = matches!(item, YTItem::Artist(_));
    let art = artwork::artwork(covers, artwork::item_art(item), artwork::shape(item, 12.0), 88.0, 88.0);
    let kind = item_kind(item);
    let explicit = item_explicit(item);
    let sub_line = item_top_subtitle(item);
    let meta = row()
        .gap(6.0)
        .align_center()
        .child(row().px(8.0).py(2.0).radius(999.0).no_shrink().bg(surface_hover()).stroke(1.0, border_subtle()).child(text(kind, mono(10.0, text_secondary()))))
        .child_if(explicit, explicit_badge)
        .child(text(sub_line, font(12.5, text_secondary()).lines(1)).min_w(0.0));
    let words = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(5.0)
        .child(text(item_title(item), bold(20.0, text_color()).lines(2)))
        .child(meta);
    let plays = !round;
    let play_lit = hover(ui, play);
    row()
        .id(me)
        .w_full()
        .p(16.0)
        .gap(12.0)
        .radius(16.0)
        .align_center()
        .bg(surface().lerp(surface_hover(), lit))
        .stroke(1.0, border_subtle())
        .child(art)
        .child(words)
        .child_opt(save_btn)
        .child_if(plays, || {
            row()
                .id(play)
                .size(40.0, 40.0)
                .radius(20.0)
                .center()
                .no_shrink()
                .bg(accent().with_alpha(0.92 + 0.08 * play_lit))
                .child(icon("play", 15.0, accent_ink()).margin(0.0, 0.0, 0.0, 2.0))
        })
}

// one result, with the ids its row and its menu button go by
struct ResultRow<'s, 'a> {
    item: &'a YTItem,
    me: crate::ui::Id,
    more: crate::ui::Id,
    library: Option<&'s LibrarySnapshot>,
    hover_drawn: bool,
}

fn result_row<'a>(ui: &mut Ui, covers: &mut Covers<'_>, found: ResultRow<'_, 'a>, actions: &mut Vec<SearchAction>) -> El<'a> {
    let ResultRow { item, me, more, library, hover_drawn } = found;
    let save_id = sub(me, 9);
    match item {
        YTItem::Song(song) => ui.register_song_drag(me, song),
        YTItem::Playlist(p) => ui.register_playlist_drag(me, &p.id, &p.title, p.thumbnail.as_deref(), false),
        _ => {}
    }
    let save_info = save_target(item, library);
    let save_lit = if save_info.is_some() { hover(ui, save_id) } else { 0.0 };
    let lit = hover(ui, me).max(hover(ui, more)).max(save_lit);
    let m_lit = hover(ui, more);
    if ui.clicked(me) {
        covers.activate(item);
    }
    if ui.context_clicked(me) || ui.clicked(more) {
        covers.menu = Some(item.clone());
    }
    let save_btn = save_info.and_then(|(kind, cid, title, subtitle, cover, saved)| {
        let s_press = bounce(ui, save_id, 1.0, 0.88);
        if ui.clicked(save_id) {
            actions.push(SearchAction::ToggleSaveCollection { id: cid, kind, title, subtitle, cover });
        }
        (saved || lit > 0.01).then(|| {
            row()
                .id(save_id)
                .size(28.0, 28.0)
                .radius(8.0)
                .center()
                .no_shrink()
                .opacity(if saved { 1.0 } else { lit })
                .bg(surface_hover().with_alpha(save_lit))
                .scale(s_press)
                .child(icon(
                    if saved { "heartFilled" } else { "heart" },
                    14.0,
                    if saved { accent() } else { text_secondary().lerp(text_color(), save_lit) },
                ))
        })
    });
    let art = artwork::artwork(covers, artwork::item_art(item), artwork::shape(item, 8.0), 40.0, 40.0);
    let explicit = item_explicit(item);
    let duration = item_duration(item);
    let sub_row = row()
        .gap(6.0)
        .align_center()
        .child_if(explicit, explicit_badge)
        .child(text(item_subtitle(item), font(12.0, text_secondary()).lines(1)).grow(1.0).min_w(0.0));
    row()
        .id(me)
        .w_full()
        .h(48.0)
        .px(6.0)
        .gap(10.0)
        .radius(10.0)
        .align_center()
        .bg(if hover_drawn { Color::TRANSPARENT } else { surface_hover().with_alpha(lit) })
        .stroke(1.0, if hover_drawn { Color::TRANSPARENT } else { border_glass().with_alpha(border_glass().a * lit) })
        .child(art)
        .child(col().grow(1.0).min_w(0.0).gap(2.0).child(text(item_title(item), font(13.5, text_color()).lines(1))).child(sub_row))
        .child_opt(duration.map(|d| text(d, mono(11.5, text_tertiary()).lines(1)).no_shrink()))
        .child_opt(save_btn)
        .child_if(lit > 0.01, || {
            row()
                .id(more)
                .size(28.0, 28.0)
                .radius(8.0)
                .center()
                .no_shrink()
                .opacity(lit)
                .bg(surface_hover().with_alpha(m_lit))
                .child(icon("more", 14.0, text_secondary().lerp(text_color(), m_lit)))
        })
}

fn explicit_badge<'a>() -> El<'a> {
    row()
        .size(16.0, 16.0)
        .radius(4.0)
        .center()
        .no_shrink()
        .bg(surface_hover())
        .stroke(1.0, border_subtle())
        .child(text("E", mono(10.0, text_secondary())))
}

// a card in a category grid with cover on top and title underneath
fn grid_card<'a>(ui: &mut Ui, covers: &mut Covers<'_>, item: &'a YTItem, index: usize, w: f32) -> El<'a> {
    let me = id_at("search-grid", index);
    match item {
        YTItem::Song(song) => ui.register_song_drag(me, song),
        YTItem::Playlist(p) => ui.register_playlist_drag(me, &p.id, &p.title, p.thumbnail.as_deref(), false),
        _ => {}
    }
    let lit = hover(ui, me);
    let press = bounce(ui, me, 1.0, 0.97);
    if ui.clicked(me) {
        covers.activate(item);
    }
    if ui.context_clicked(me) {
        covers.menu = Some(item.clone());
    }
    let art = artwork::artwork(covers, artwork::item_art(item), artwork::shape(item, 10.0), w - 12.0, w - 12.0);
    col()
        .id(me)
        .w(w)
        .no_shrink()
        .p(6.0)
        .gap(8.0)
        .radius(12.0)
        .bg(surface_hover().with_alpha(lit))
        .scale(press)
        .child(art)
        .child(text(item_title(item), font(13.0, text_color()).lines(2)))
        .child(text(item_subtitle(item), font(11.5, text_secondary()).lines(1)))
}

fn item_kind(item: &YTItem) -> &'static str {
    match item {
        YTItem::Song(s) if s.is_video() => "Video",
        YTItem::Song(_) => "Song",
        YTItem::Album(_) => "Album",
        YTItem::Artist(_) => "Artist",
        YTItem::Playlist(_) => "Playlist",
    }
}

fn item_explicit(item: &YTItem) -> bool {
    match item {
        YTItem::Song(s) => s.explicit,
        YTItem::Album(a) => a.explicit,
        _ => false,
    }
}

fn item_duration(item: &YTItem) -> Option<String> {
    match item {
        YTItem::Song(s) => s.duration.filter(|&d| d > 0).map(format_duration),
        _ => None,
    }
}

fn format_duration(secs: i64) -> String {
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

fn item_title(item: &YTItem) -> String {
    match item {
        YTItem::Song(s) => s.title.clone(),
        YTItem::Album(a) => a.title.clone(),
        YTItem::Artist(a) => a.title.clone(),
        YTItem::Playlist(p) => p.title.clone(),
    }
}

fn item_top_subtitle(item: &YTItem) -> String {
    match item {
        YTItem::Song(s) => {
            let mut parts = Vec::new();
            let names = s.artist_names();
            if !names.is_empty() {
                parts.push(names);
            }
            if let Some(album) = &s.album {
                if !album.name.is_empty() && !album.name.eq_ignore_ascii_case(&s.title) {
                    parts.push(album.name.clone());
                }
            }
            if let Some(dur) = s.duration.filter(|&d| d > 0) {
                parts.push(format_duration(dur));
            }
            parts.join(" · ")
        }
        YTItem::Artist(a) => strip_leading_kind(a.subtitle.as_deref().unwrap_or(""), "Artist"),
        other => item_subtitle(other),
    }
}

fn strip_leading_kind(sub: &str, kind: &str) -> String {
    for sep in [" · ", " • ", " - "] {
        let prefix = format!("{kind}{sep}");
        if let Some(rest) = sub.strip_prefix(&prefix) {
            return rest.to_string();
        }
    }
    if sub.eq_ignore_ascii_case(kind) {
        String::new()
    } else {
        sub.to_string()
    }
}

fn item_subtitle(item: &YTItem) -> String {
    match item {
        YTItem::Song(s) => {
            let names = s.artist_names();
            let album = s.album.as_ref().map(|a| a.name.as_str()).filter(|a| !a.is_empty() && !a.eq_ignore_ascii_case(&s.title));
            match (!names.is_empty(), album) {
                (true, Some(alb)) => format!("{names} · {alb}"),
                (true, None) => names,
                (false, Some(alb)) => alb.to_string(),
                (false, None) if s.is_video() => "Video".into(),
                (false, None) => "Song".into(),
            }
        }
        YTItem::Album(a) => {
            let names = a.artists.iter().map(|x| x.name.as_str()).collect::<Vec<_>>().join(", ");
            match a.year {
                Some(y) if !names.is_empty() => format!("{names} · {y}"),
                Some(y) => y.to_string(),
                None => names,
            }
        }
        YTItem::Artist(a) => a.subtitle.clone().unwrap_or_else(|| "Artist".into()),
        YTItem::Playlist(p) => match (&p.author, &p.song_count_text) {
            (Some(a), Some(c)) if !a.is_empty() && !c.is_empty() => format!("{a} · {c}"),
            (Some(a), _) if !a.is_empty() => a.clone(),
            (_, Some(c)) if !c.is_empty() => c.clone(),
            _ => "Playlist".into(),
        },
    }
}

// instant accent folded search across liked songs, listening history, playlists and local audio
fn match_library(snap: Option<&LibrarySnapshot>, local_tracks: &[LocalTrack], query: &str, filter: usize, hide_explicit: bool) -> Vec<YTItem> {
    if natki_core::integrations::is_supported_music_url(query) {
        return Vec::new();
    }
    let q_phrase = fold_phrase(query);
    let q_words = search_words(query);
    if q_phrase.is_empty() || q_words.is_empty() {
        return Vec::new();
    }

    let want_songs = matches!(filter, 0 | 1 | 2);
    let want_playlists = matches!(filter, 0 | 5);
    let mut scored: Vec<(i32, YTItem)> = Vec::new();

    if want_songs {
        let mut seen: HashSet<String> = HashSet::new();
        if let Some(snap) = snap {
            let liked: HashSet<&str> = snap.liked_ids.iter().map(String::as_str).collect();
            let pool = snap
                .liked_songs
                .iter()
                .chain(snap.recent_songs.iter())
                .chain(snap.forgotten_favorites.iter())
                .chain(snap.gacha_pool.iter());
            for song in pool {
                if !seen.insert(song.id.clone()) {
                    continue;
                }
                if hide_explicit && song.explicit {
                    continue;
                }
                if filter == 1 && song.is_video() {
                    continue;
                }
                if filter == 2 && !song.is_video() {
                    continue;
                }
                if let Some(score) = score_library_song(song, &q_phrase, &q_words, liked.contains(song.id.as_str())) {
                    scored.push((score, YTItem::Song(song.clone())));
                }
            }
        }
        if filter != 2 {
            for track in local_tracks {
                if !seen.insert(track.id.clone()) {
                    continue;
                }
                let song = track.song();
                if let Some(score) = score_library_song(&song, &q_phrase, &q_words, false) {
                    scored.push((score + 10, YTItem::Song(song)));
                }
            }
        }
    }

    if want_playlists {
        if let Some(snap) = snap {
            for pl in snap.playlists.iter().chain(snap.device_playlists.iter()) {
                if let Some(score) = score_library_playlist(pl, &q_phrase, &q_words) {
                    scored.push((score, playlist_summary_to_item(pl)));
                }
            }
        }
    }

    if let Some(snap) = snap {
        for saved in &snap.saved_collections {
            let matches_filter = match saved.kind {
                SavedCollectionKind::Playlist => matches!(filter, 0 | 5),
                SavedCollectionKind::Album => matches!(filter, 0 | 3),
            };
            if matches_filter {
                if let Some(score) = score_saved_collection(saved, &q_phrase, &q_words) {
                    scored.push((score, saved_collection_to_item(saved)));
                }
            }
        }
    }

    scored.sort_by(|a, b| b.0.cmp(&a.0));
    scored.into_iter().take(4).map(|(_, item)| item).collect()
}

fn words_match(haystack: &str, words: &[String]) -> bool {
    let tokens: Vec<&str> = haystack.split_whitespace().collect();
    words.iter().all(|w| {
        tokens.iter().any(|t| t.starts_with(w.as_str())) || (words.len() == 1 && w.chars().count() >= 3 && haystack.contains(w.as_str()))
    })
}

fn score_library_song(song: &SongItem, q_phrase: &str, q_words: &[String], is_liked: bool) -> Option<i32> {
    let title_p = fold_phrase(&song.title);
    let artist_p = fold_phrase(&song.artist_names());
    let album_p = song.album.as_ref().map(|a| fold_phrase(&a.name)).unwrap_or_default();
    let haystack = format!("{title_p} {artist_p} {album_p}");
    if !words_match(&haystack, q_words) {
        return None;
    }
    let mut score = 40;
    if title_p == q_phrase {
        score += 200;
    } else if title_p.starts_with(q_phrase) {
        score += 120;
    } else if title_p.contains(q_phrase) {
        score += 80;
    }
    if artist_p == q_phrase || artist_p.starts_with(q_phrase) {
        score += 70;
    } else if !artist_p.is_empty() && artist_p.contains(q_phrase) {
        score += 35;
    }
    if is_liked {
        score += 30;
    }
    Some(score)
}

fn score_library_playlist(pl: &PlaylistSummary, q_phrase: &str, q_words: &[String]) -> Option<i32> {
    let name_p = fold_phrase(&pl.name);
    let desc_p = pl.description.as_deref().map(fold_phrase).unwrap_or_default();
    let haystack = format!("{name_p} {desc_p}");
    if !words_match(&haystack, q_words) {
        return None;
    }
    let mut score = 30;
    if name_p == q_phrase {
        score += 200;
    } else if name_p.starts_with(q_phrase) {
        score += 120;
    } else if name_p.contains(q_phrase) {
        score += 80;
    }
    if pl.is_pinned {
        score += 25;
    }
    Some(score)
}

fn score_saved_collection(saved: &SavedCollection, q_phrase: &str, q_words: &[String]) -> Option<i32> {
    let title_p = fold_phrase(&saved.title);
    let sub_p = saved.subtitle.as_deref().map(fold_phrase).unwrap_or_default();
    let haystack = format!("{title_p} {sub_p}");
    if !words_match(&haystack, q_words) {
        return None;
    }
    let mut score = 25;
    if title_p == q_phrase {
        score += 200;
    } else if title_p.starts_with(q_phrase) {
        score += 120;
    } else if title_p.contains(q_phrase) {
        score += 80;
    }
    if !sub_p.is_empty() && sub_p.contains(q_phrase) {
        score += 35;
    }
    Some(score)
}

fn saved_collection_to_item(saved: &SavedCollection) -> YTItem {
    match saved.kind {
        SavedCollectionKind::Playlist => YTItem::Playlist(PlaylistItem {
            id: saved.id.clone(),
            title: saved.title.clone(),
            author: saved.subtitle.clone().or_else(|| Some("Saved playlist".into())),
            song_count_text: None,
            thumbnail: saved.cover.clone(),
        }),
        SavedCollectionKind::Album => YTItem::Album(AlbumItem {
            browse_id: saved.id.clone(),
            playlist_id: None,
            title: saved.title.clone(),
            artists: saved
                .subtitle
                .as_deref()
                .map(|s| vec![natki_core::youtube::models::ArtistRef { name: s.to_string(), id: None }])
                .unwrap_or_default(),
            year: None,
            thumbnail: saved.cover.clone().unwrap_or_default(),
            explicit: false,
        }),
    }
}

fn playlist_summary_to_item(pl: &PlaylistSummary) -> YTItem {
    let picked_cover = pl.cover.as_deref().and_then(|c| match parse_cover_choice(Some(c)) {
        Some(CoverChoice::Picked(path)) => Some(path),
        _ => None,
    });
    let count = pl.song_ids.len();
    let count_text = if count == 1 { "1 song".to_string() } else { format!("{count} songs") };
    YTItem::Playlist(PlaylistItem {
        id: pl.id.clone(),
        title: pl.name.clone(),
        author: pl.device_name.clone().or_else(|| Some("Your playlist".into())),
        song_count_text: Some(count_text),
        thumbnail: picked_cover.or_else(|| pl.covers.first().cloned()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use natki_core::library::MonthRecap;
    use natki_core::youtube::models::{AlbumRef, ArtistRef};

    fn sample_song(id: &str, title: &str, artist: &str, explicit: bool) -> SongItem {
        SongItem {
            id: id.into(),
            title: title.into(),
            artists: vec![ArtistRef { name: artist.into(), id: None }],
            album: Some(AlbumRef { name: "After Hours".into(), id: "MPREb_1".into() }),
            duration: Some(200),
            thumbnail: String::new(),
            explicit,
            music_video_type: Some("MUSIC_VIDEO_TYPE_ATV".into()),
            source: None,
        }
    }

    fn sample_snapshot() -> LibrarySnapshot {
        LibrarySnapshot {
            liked_ids: vec!["s1".into(), "s2".into()],
            liked_songs: vec![
                sample_song("s1", "Crazy In Love", "Beyoncé", false),
                sample_song("s2", "Explicit Track", "The Weeknd", true),
            ],
            recent_songs: vec![sample_song("s3", "Blinding Lights", "The Weeknd", false)],
            playlists: vec![PlaylistSummary {
                id: "pl1".into(),
                name: "Late Night Drive".into(),
                created_at: 0,
                song_ids: vec!["s1".into(), "s3".into()],
                is_pinned: true,
                covers: vec![],
                cover: Some("gt".into()),
                description: Some("synthwave and pop".into()),
                device_name: None,
                device_id: None,
                in_my_playlists: false,
                source: natki_core::library::PlaylistSource::Local,
            }],
            deleted_playlists: vec![],
            on_repeat: None,
            forgotten_favorites: vec![],
            gacha_pool: vec![],
            recap: MonthRecap { month_label: String::new(), plays: 0, minutes: 0, top_songs: vec![], top_artists: vec![] },
            device_playlists: vec![],
            lyrics_offsets: std::collections::HashMap::new(),
            song_tunings: std::collections::HashMap::new(),
            song_edits: std::collections::HashMap::new(),
            ai_artists: std::collections::HashMap::new(),
            saved_collections: vec![],
            playlist_folders: vec![],
            followed_artists: vec![],
            insights: Default::default(),
        }
    }

    #[test]
    fn match_library_finds_accented_songs_playlists_and_hides_explicit() {
        let snap = sample_snapshot();
        let hits = match_library(Some(&snap), &[], "beyonce", 0, false);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].title(), "Crazy In Love");

        let explicit_hidden = match_library(Some(&snap), &[], "weeknd", 0, true);
        assert_eq!(explicit_hidden.len(), 1);
        assert_eq!(explicit_hidden[0].title(), "Blinding Lights");

        let pl_hits = match_library(Some(&snap), &[], "late night", 5, false);
        assert_eq!(pl_hits.len(), 1);
        assert_eq!(pl_hits[0].title(), "Late Night Drive");

        assert!(match_library(Some(&snap), &[], "beyonce", 4, false).is_empty());

        let local = vec![LocalTrack {
            id: "pc01".into(),
            path: "/music/nujabes.flac".into(),
            title: "Aruarian Dance".into(),
            artist: "Nujabes".into(),
            album: "Samurai Champloo".into(),
            duration: 250,
            track: Some(1),
            mime: "audio/flac".into(),
            format: "FLAC".into(),
            bytes: 20_000_000,
            modified: 0,
            sample_rate: Some(44100),
            bit_depth: Some(16),
            has_art: false,
            replay_gain: None,
            genre: None,
        }];
        let local_hits = match_library(Some(&snap), &local, "aruarian", 0, false);
        assert_eq!(local_hits.len(), 1);
        assert_eq!(local_hits[0].title(), "Aruarian Dance");
    }

    #[test]
    fn accept_more_dedups_items_and_updates_token() {
        let mut page = SearchPage::default();
        page.query = "weeknd".into();
        page.filter = 1;
        page.loading_more = true;
        page.results = Some(Ok(SearchOutcome {
            items: vec![YTItem::Song(sample_song("s1", "Blinding Lights", "The Weeknd", false))],
            continuation: Some("tok1".into()),
            ..SearchOutcome::default()
        }));
        page.accept_more(
            "weeknd".into(),
            "songs".into(),
            Ok((
                vec![
                    YTItem::Song(sample_song("s1", "Blinding Lights", "The Weeknd", false)),
                    YTItem::Song(sample_song("s2", "Starboy", "The Weeknd", false)),
                ],
                Some("tok2".into()),
            )),
        );
        assert!(!page.loading_more);
        let outcome = page.results.as_ref().unwrap().as_ref().unwrap();
        assert_eq!(outcome.items.len(), 2);
        assert_eq!(outcome.continuation.as_deref(), Some("tok2"));
    }

    #[test]
    fn match_library_finds_saved_playlists_and_albums() {
        let mut snap = sample_snapshot();
        snap.saved_collections = vec![
            SavedCollection {
                id: "PLsaved1".into(),
                kind: SavedCollectionKind::Playlist,
                title: "Rainy Jazz".into(),
                subtitle: Some("YouTube Music".into()),
                cover: None,
                is_pinned: false,
                custom_cover: None,
                saved_at: 2,
            },
            SavedCollection {
                id: "MPREb_saved".into(),
                kind: SavedCollectionKind::Album,
                title: "Midnight City".into(),
                subtitle: Some("M83 · 2011".into()),
                cover: None,
                is_pinned: false,
                custom_cover: None,
                saved_at: 1,
            },
        ];
        assert_eq!(match_library(Some(&snap), &[], "rainy", 0, false).len(), 1);
        assert_eq!(match_library(Some(&snap), &[], "rainy", 5, false).len(), 1);
        assert!(match_library(Some(&snap), &[], "rainy", 3, false).is_empty());

        let albums = match_library(Some(&snap), &[], "midnight", 3, false);
        assert_eq!(albums.len(), 1);
        assert!(matches!(albums[0], YTItem::Album(_)));
        assert!(match_library(Some(&snap), &[], "midnight", 5, false).is_empty());
    }

    #[test]
    fn section_filter_index_maps_all_known_sections() {
        assert_eq!(section_filter_index("Songs"), Some(1));
        assert_eq!(section_filter_index("Videos"), Some(2));
        assert_eq!(section_filter_index("Albums"), Some(3));
        assert_eq!(section_filter_index("Artists"), Some(4));
        assert_eq!(section_filter_index("Playlists"), Some(5));
        assert_eq!(section_filter_index("Other"), None);
    }
}
