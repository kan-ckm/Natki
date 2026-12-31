// Unified 3-tab Music Sync UI (Spotify / Apple Music / YouTube Music), picker drawers, and Needs review cards.

use super::settings::{action_pill, back_button, card_group, light_badge, page_title, row_divider, section_title, toggle_row, toggle_row_note};
use super::settings_integrations::{clock, SyncPickerUi, SyncService};
use super::Shell;
use crate::backend::{AppleMusicNews, Backend, SpotifyNews, YouTubeMusicNews};
use crate::gfx::{Color, Rect};
use crate::theme::{bold, font, accent, accent_ink, border_glass, border_subtle, pill_active, surface, surface_hover, text_color, text_secondary, text_tertiary};
use crate::transport::play_glyph;
use crate::ui::{col, div, droplet, icon, id, id_at, image, paint, row, text, DropletStyle, El, Painter, Ui};
use crate::widgets::{bounce, hover, text_field, TextFieldOpts};
use natki_core::integrations::apple_music::LIBRARY_SONGS_COLLECTION_ID;
use natki_core::integrations::spotify::{SpotifyTrack, LIKED_COLLECTION_ID};
use natki_core::integrations::youtube_music::LIKED_COLLECTION_ID as YTM_LIKED_COLLECTION_ID;
use natki_core::youtube::models::SongItem;
use natki_core::youtube::search::fold_phrase;

struct SyncPickerSpec {
    refresh_id: &'static str,
    all_id: &'static str,
    none_id: &'static str,
    pl_search_id: &'static str,
    pl_scroll_id: &'static str,
    primary_row_id: &'static str,
    primary_sel_id: &'static str,
    primary_exp_id: &'static str,
    pl_row_prefix: &'static str,
    pl_sel_prefix: &'static str,
    pl_exp_prefix: &'static str,
    track_search_id: &'static str,
    track_scroll_id: &'static str,
    tracks_all_id: &'static str,
    tracks_none_id: &'static str,
    track_row_prefix: &'static str,
    unmatched_clear_id: &'static str,
    unmatched_search_id: &'static str,
    unmatched_scroll_id: &'static str,
    unmatched_pick_prefix: &'static str,
    unmatched_pin_prefix: &'static str,
    unmatched_play_prefix: &'static str,
    unmatched_art_prefix: &'static str,
    primary_collection_id: &'static str,
    primary_title: &'static str,
    placeholder_icon: &'static str,
    loading_msg: &'static str,
    empty_msg: &'static str,
}

const SPOTIFY_PICKER_SPEC: SyncPickerSpec = SyncPickerSpec {
    refresh_id: "sp-pl-refresh",
    all_id: "sp-pl-all",
    none_id: "sp-pl-none",
    pl_search_id: "sp-pl-search",
    pl_scroll_id: "sp-pl-scroll",
    primary_row_id: "sp-row-liked",
    primary_sel_id: "sp-sel-liked",
    primary_exp_id: "sp-exp-liked",
    pl_row_prefix: "sp-row-pl",
    pl_sel_prefix: "sp-sel-pl",
    pl_exp_prefix: "sp-exp-pl",
    track_search_id: "sp-track-search",
    track_scroll_id: "sp-track-scroll",
    tracks_all_id: "sp-tracks-all",
    tracks_none_id: "sp-tracks-none",
    track_row_prefix: "sp-trk",
    unmatched_clear_id: "sp-clear-unmatched",
    unmatched_search_id: "sp-unmatched-search",
    unmatched_scroll_id: "sp-unmatched-scroll",
    unmatched_pick_prefix: "sp-pick",
    unmatched_pin_prefix: "sp-pin",
    unmatched_play_prefix: "sp-unmatched-play",
    unmatched_art_prefix: "sp-unmatched-art",
    primary_collection_id: LIKED_COLLECTION_ID,
    primary_title: "Liked Songs",
    placeholder_icon: "spotify",
    loading_msg: "Loading Spotify playlists...",
    empty_msg: "No playlists cached yet. Click Refresh to load your Spotify library.",
};

const APPLE_PICKER_SPEC: SyncPickerSpec = SyncPickerSpec {
    refresh_id: "am-pl-refresh",
    all_id: "am-pl-all",
    none_id: "am-pl-none",
    pl_search_id: "am-pl-search",
    pl_scroll_id: "am-pl-scroll",
    primary_row_id: "am-row-lib",
    primary_sel_id: "am-sel-lib",
    primary_exp_id: "am-exp-lib",
    pl_row_prefix: "am-row-pl",
    pl_sel_prefix: "am-sel-pl",
    pl_exp_prefix: "am-exp-pl",
    track_search_id: "am-track-search",
    track_scroll_id: "am-track-scroll",
    tracks_all_id: "am-tracks-all",
    tracks_none_id: "am-tracks-none",
    track_row_prefix: "am-trk",
    unmatched_clear_id: "am-clear-unmatched",
    unmatched_search_id: "am-unmatched-search",
    unmatched_scroll_id: "am-unmatched-scroll",
    unmatched_pick_prefix: "am-pick",
    unmatched_pin_prefix: "am-pin",
    unmatched_play_prefix: "am-unmatched-play",
    unmatched_art_prefix: "am-unmatched-art",
    primary_collection_id: LIBRARY_SONGS_COLLECTION_ID,
    primary_title: "Library Songs",
    placeholder_icon: "appleMusic",
    loading_msg: "Loading Apple Music playlists...",
    empty_msg: "No playlists cached yet. Click Refresh to load your Apple Music library.",
};

const YTMUSIC_PICKER_SPEC: SyncPickerSpec = SyncPickerSpec {
    refresh_id: "ytm-pl-refresh",
    all_id: "ytm-pl-all",
    none_id: "ytm-pl-none",
    pl_search_id: "ytm-pl-search",
    pl_scroll_id: "ytm-pl-scroll",
    primary_row_id: "ytm-row-liked",
    primary_sel_id: "ytm-sel-liked",
    primary_exp_id: "ytm-exp-liked",
    pl_row_prefix: "ytm-row-pl",
    pl_sel_prefix: "ytm-sel-pl",
    pl_exp_prefix: "ytm-exp-pl",
    track_search_id: "ytm-track-search",
    track_scroll_id: "ytm-track-scroll",
    tracks_all_id: "ytm-tracks-all",
    tracks_none_id: "ytm-tracks-none",
    track_row_prefix: "ytm-trk",
    unmatched_clear_id: "ytm-clear-unmatched",
    unmatched_search_id: "ytm-unmatched-search",
    unmatched_scroll_id: "ytm-unmatched-scroll",
    unmatched_pick_prefix: "ytm-pick",
    unmatched_pin_prefix: "ytm-pin",
    unmatched_play_prefix: "ytm-unmatched-play",
    unmatched_art_prefix: "ytm-unmatched-art",
    primary_collection_id: YTM_LIKED_COLLECTION_ID,
    primary_title: "Liked Songs",
    placeholder_icon: "youtubeMusic",
    loading_msg: "Loading YouTube Music playlists...",
    empty_msg: "No playlists cached yet. Click Refresh to load your YouTube Music library.",
};

struct SyncPickerItem {
    id: String,
    name: String,
    tracks_total: usize,
    cover_url: Option<String>,
}

enum PickerAction {
    RefreshPlaylists,
    FetchTracks(String),
    SaveConfig {
        sync_primary: bool,
        selected_playlists: Option<Vec<String>>,
        excluded_tracks: Vec<String>,
    },
}

enum UnmatchedAction {
    ClearAll,
    FetchCandidates(natki_core::integrations::spotify::UnmatchedTrack),
    Preview(SongItem),
    TogglePlay,
    Pin {
        track: natki_core::integrations::spotify::UnmatchedTrack,
        song: SongItem,
    },
}

fn cover_thumb<'a>(
    images: &mut crate::images::Images,
    backend: &Backend,
    url: Option<&str>,
    size: f32,
    radius: f32,
    fallback_icon: &'static str,
) -> El<'a> {
    let cover = url
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|u| images.get(backend, u, size, size, 2.0));
    match cover {
        Some(img) => image(img).size(size, size).no_shrink().radius(radius).clip(),
        None => row()
            .size(size, size)
            .no_shrink()
            .radius(radius)
            .center()
            .bg(Color::WHITE.with_alpha(0.08))
            .child(icon(fallback_icon, (size * 0.42).round(), text_tertiary())),
    }
}

fn check_box<'a>(act_t: f32) -> El<'a> {
    row()
        .size(20.0, 20.0)
        .no_shrink()
        .radius(6.0)
        .center()
        .bg(surface().lerp(accent(), act_t))
        .stroke(1.0, border_glass().lerp(accent(), act_t))
        .child_if(act_t > 0.01, || icon("check", 12.0, accent_ink().with_alpha(act_t)))
}

fn sync_cta_label(primary_selected: bool, primary_title: &str, selected_playlists: usize) -> String {
    match (primary_selected, selected_playlists) {
        (false, 0) => crate::i18n::tr_str("Select at least 1 item to sync").to_string(),
        (true, 0) => {
            if primary_title == "Library Songs" {
                crate::i18n::tr_str("Sync Library Songs").to_string()
            } else {
                crate::i18n::tr_str("Sync Liked Songs").to_string()
            }
        }
        (false, 1) => crate::i18n::tr_str("Sync 1 playlist").to_string(),
        (false, n) => crate::i18n::tr(format!("Sync {n} playlists").into()).into_owned(),
        (true, 1) => {
            if primary_title == "Library Songs" {
                crate::i18n::tr_str("Sync Library Songs & 1 playlist").to_string()
            } else {
                crate::i18n::tr_str("Sync Liked Songs & 1 playlist").to_string()
            }
        }
        (true, n) => {
            if primary_title == "Library Songs" {
                crate::i18n::tr(format!("Sync Library Songs & {n} playlists").into()).into_owned()
            } else {
                crate::i18n::tr(format!("Sync Liked Songs & {n} playlists").into()).into_owned()
            }
        }
    }
}

fn toggle_playlist_selected(selected_playlists: &mut Option<Vec<String>>, pl_id: &str, all_ids: &[String]) {
    match selected_playlists {
        None => {
            *selected_playlists = Some(all_ids.iter().filter(|id| id.as_str() != pl_id).cloned().collect());
        }
        Some(list) => {
            if let Some(pos) = list.iter().position(|id| id == pl_id) {
                list.remove(pos);
            } else {
                list.push(pl_id.to_string());
            }
        }
    }
}

fn toggle_track_excluded(excluded: &mut Vec<String>, source_id: &str) {
    if let Some(pos) = excluded.iter().position(|x| x == source_id) {
        excluded.remove(pos);
    } else {
        excluded.push(source_id.to_string());
    }
}

fn sync_picker_card<'a>(
    spec: &SyncPickerSpec,
    state: &mut SyncPickerUi,
    images: &mut crate::images::Images,
    backend: &Backend,
    ui: &mut Ui,
    mut sync_primary: bool,
    mut selected_playlists: Option<Vec<String>>,
    mut excluded_tracks: Vec<String>,
    pls: &[SyncPickerItem],
) -> (El<'a>, Vec<PickerAction>) {
    let mut actions = Vec::new();
    let mut cfg_dirty = false;

    // never auto-fetch on page/app open — load from cache and only hit the remote API on explicit Refresh
    if ui.clicked(id(spec.refresh_id)) && !state.playlists_loading {
        state.playlists_loading = true;
        actions.push(PickerAction::RefreshPlaylists);
    }
    if ui.clicked(id(spec.all_id)) {
        sync_primary = true;
        selected_playlists = None;
        cfg_dirty = true;
    }
    if ui.clicked(id(spec.none_id)) {
        sync_primary = false;
        selected_playlists = Some(Vec::new());
        cfg_dirty = true;
    }
    if ui.clicked(id(spec.primary_sel_id)) || ui.clicked(id(spec.primary_row_id)) {
        sync_primary = !sync_primary;
        cfg_dirty = true;
    }
    if ui.clicked(id(spec.primary_exp_id)) {
        let was_open = state.expanded.as_deref() == Some(spec.primary_collection_id);
        state.track_search.clear();
        if was_open {
            state.expanded = None;
        } else {
            state.expanded = Some(spec.primary_collection_id.to_string());
            if !state.remote_tracks.contains_key(spec.primary_collection_id) {
                state.tracks_loading = Some(spec.primary_collection_id.to_string());
                actions.push(PickerAction::FetchTracks(spec.primary_collection_id.to_string()));
            }
        }
    }

    let all_ids: Vec<String> = pls.iter().map(|p| p.id.clone()).collect();
    let is_selected = |sel: &Option<Vec<String>>, pid: &str| sel.as_ref().is_none_or(|ids| ids.iter().any(|x| x == pid));
    let selected_count = (if sync_primary { 1 } else { 0 })
        + pls.iter().filter(|p| is_selected(&selected_playlists, &p.id)).count();

    let header = row()
        .w_full()
        .justify_between()
        .align_center()
        .gap(8.0)
        .wrap()
        .child(text(crate::i18n::tr(format!("{selected_count} selected").into()), bold(13.5, text_color())))
        .child(
            row()
                .gap(6.0)
                .child(action_pill(ui, id(spec.all_id), "All", false, false))
                .child(action_pill(ui, id(spec.none_id), "None", false, false))
                .child(action_pill(ui, id(spec.refresh_id), if state.playlists_loading { "Loading..." } else { "Refresh" }, false, false)),
        );

    let mut card = card_group().pad(14.0, 14.0, 14.0, 14.0).gap(8.0).child(header);

    if pls.len() > 4 {
        let (pl_search_el, _, _) = text_field(
            ui,
            id(spec.pl_search_id),
            &mut state.playlist_search,
            TextFieldOpts { placeholder: "Search playlists...", max_len: 80, ..TextFieldOpts::default() },
        );
        card = card.child(pl_search_el);
    }

    // Keep header & search pinned; scroll Liked Songs + playlists inside their own bounded box
    let mut list_box = col()
        .w_full()
        .max_h(340.0)
        .scroll_y(id(spec.pl_scroll_id))
        .gap(6.0)
        .pad(0.0, 14.0, 0.0, 0.0);

    // primary library row (Liked Songs / Library Songs) + optional expanded track drawer
    let primary_open = state.expanded.as_deref() == Some(spec.primary_collection_id);
    let primary_excl = state
        .remote_tracks
        .get(spec.primary_collection_id)
        .map(|ts| ts.iter().filter(|t| excluded_tracks.iter().any(|x| x == &t.source_id)).count())
        .unwrap_or(0);
    let primary_sub = if primary_excl > 0 {
        crate::i18n::tr(format!("Saved library \u{b7} {primary_excl} skipped").into()).into_owned()
    } else {
        crate::i18n::tr_str("Saved library").to_string()
    };
    let primary_row_id = id(spec.primary_row_id);
    let primary_h = hover(ui, primary_row_id);
    let primary_t = ui.active_t(primary_row_id, sync_primary);
    let primary_art = row()
        .size(44.0, 44.0)
        .no_shrink()
        .radius(10.0)
        .center()
        .bg(surface().lerp(pill_active(), 0.65 * primary_t).lerp(surface_hover(), 0.25 * primary_h))
        .child(icon("heart", 18.0, text_secondary().lerp(accent(), primary_t)));
    list_box = list_box.child(
        row()
            .w_full()
            .no_shrink()
            .pad(6.0, 8.0, 6.0, 8.0)
            .gap(10.0)
            .radius(12.0)
            .align_center()
            .bg(surface().lerp(pill_active(), 0.45 * primary_t).lerp(surface_hover(), 0.35 * primary_h))
            .stroke(1.0, border_subtle().lerp(accent().with_alpha(0.35), primary_t))
            .child(
                // clicking anywhere on the left zone toggles selection; the Tracks button sits as a sibling
                row()
                    .id(primary_row_id)
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(10.0)
                    .align_center()
                    .child(check_box(primary_t))
                    .child(primary_art)
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(text(spec.primary_title, bold(13.5, if sync_primary { text_color() } else { text_secondary() })))
                            .child(text(primary_sub, font(11.5, text_secondary()))),
                    ),
            )
            .child(action_pill(ui, id(spec.primary_exp_id), if primary_open { "Hide" } else { "Tracks" }, false, false)),
    );
    if primary_open {
        let (drawer, updated) = sync_track_drawer(spec, state, images, backend, ui, spec.primary_collection_id, &mut excluded_tracks);
        if updated {
            cfg_dirty = true;
        }
        list_box = list_box.child(drawer.no_shrink());
    }

    let q_pl = fold_phrase(&state.playlist_search);
    let visible_pls: Vec<(usize, &SyncPickerItem)> = pls
        .iter()
        .enumerate()
        .filter(|(_, pl)| q_pl.is_empty() || fold_phrase(&pl.name).contains(&q_pl))
        .collect();

    if state.playlists_loading && pls.is_empty() {
        list_box = list_box.child(text(spec.loading_msg, font(12.0, text_tertiary())));
    } else if pls.is_empty() {
        list_box = list_box.child(text(spec.empty_msg, font(12.0, text_tertiary())));
    } else if visible_pls.is_empty() {
        list_box = list_box.child(text("No playlists match your search.", font(12.0, text_tertiary())));
    } else {
        for (i, pl) in visible_pls {
            if ui.clicked(id_at(spec.pl_sel_prefix, i)) || ui.clicked(id_at(spec.pl_row_prefix, i)) {
                toggle_playlist_selected(&mut selected_playlists, &pl.id, &all_ids);
                cfg_dirty = true;
            }
            if ui.clicked(id_at(spec.pl_exp_prefix, i)) {
                let was_open = state.expanded.as_deref() == Some(pl.id.as_str());
                state.track_search.clear();
                if was_open {
                    state.expanded = None;
                } else {
                    state.expanded = Some(pl.id.clone());
                    if !state.remote_tracks.contains_key(&pl.id) {
                        state.tracks_loading = Some(pl.id.clone());
                        actions.push(PickerAction::FetchTracks(pl.id.clone()));
                    }
                }
            }
            let selected = is_selected(&selected_playlists, &pl.id);
            let is_open = state.expanded.as_deref() == Some(pl.id.as_str());
            let row_h = hover(ui, id_at(spec.pl_row_prefix, i));
            let excl = state
                .remote_tracks
                .get(&pl.id)
                .map(|ts| ts.iter().filter(|t| excluded_tracks.iter().any(|x| x == &t.source_id)).count())
                .unwrap_or(0);
            let meta = if excl > 0 {
                crate::i18n::tr(format!("{} songs \u{b7} {excl} skipped", pl.tracks_total).into()).into_owned()
            } else {
                crate::i18n::tr(format!("{} songs", pl.tracks_total).into()).into_owned()
            };
            let pl_row_id = id_at(spec.pl_row_prefix, i);
            let sel_t = ui.active_t(pl_row_id, selected);
            let art = cover_thumb(images, backend, pl.cover_url.as_deref(), 44.0, 10.0, spec.placeholder_icon);
            list_box = list_box.child(
                row()
                    .w_full()
                    .no_shrink()
                    .pad(6.0, 8.0, 6.0, 8.0)
                    .gap(10.0)
                    .radius(12.0)
                    .align_center()
                    .bg(surface().lerp(pill_active(), 0.45 * sel_t).lerp(surface_hover(), 0.35 * row_h))
                    .stroke(1.0, border_subtle().lerp(accent().with_alpha(0.35), sel_t))
                    .child(
                        row()
                            .id(pl_row_id)
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(10.0)
                            .align_center()
                            .child(check_box(sel_t))
                            .child(art)
                            .child(
                                col()
                                    .grow(1.0)
                                    .min_w(0.0)
                                    .gap(2.0)
                                    .child(text(pl.name.clone(), bold(13.0, if selected { text_color() } else { text_secondary() }).lines(1)))
                                    .child(text(meta, font(11.5, text_secondary()).lines(1))),
                            ),
                    )
                    .child(action_pill(ui, id_at(spec.pl_exp_prefix, i), if is_open { "Hide" } else { "Tracks" }, false, false)),
            );
            if is_open {
                let (drawer, updated) = sync_track_drawer(spec, state, images, backend, ui, &pl.id, &mut excluded_tracks);
                if updated {
                    cfg_dirty = true;
                }
                list_box = list_box.child(drawer.no_shrink());
            }
        }
    }
    card = card.child(list_box);

    if cfg_dirty {
        actions.push(PickerAction::SaveConfig {
            sync_primary,
            selected_playlists,
            excluded_tracks,
        });
    }
    (card, actions)
}

fn sync_track_drawer<'a>(
    spec: &SyncPickerSpec,
    state: &mut SyncPickerUi,
    images: &mut crate::images::Images,
    backend: &Backend,
    ui: &mut Ui,
    collection_id: &str,
    excluded_tracks: &mut Vec<String>,
) -> (El<'a>, bool) {
    let mut drawer = col()
        .w_full()
        .p(10.0)
        .gap(8.0)
        .radius(12.0)
        .bg(Color::WHITE.with_alpha(0.04));

    if state.tracks_loading.as_deref() == Some(collection_id) {
        return (drawer.child(text("Loading tracks...", font(12.0, text_tertiary()))), false);
    }
    let Some(all_tracks) = state.remote_tracks.get(collection_id).cloned() else {
        return (drawer.child(text("No tracks found.", font(12.0, text_tertiary()))), false);
    };

    let (search_el, _, _) = text_field(
        ui,
        id(spec.track_search_id),
        &mut state.track_search,
        TextFieldOpts { placeholder: "Search songs in this playlist...", max_len: 80, ..TextFieldOpts::default() },
    );
    let q = fold_phrase(&state.track_search);
    let filtered: Vec<SpotifyTrack> = if q.is_empty() {
        all_tracks
    } else {
        all_tracks
            .into_iter()
            .filter(|t| fold_phrase(&t.title).contains(&q) || fold_phrase(&t.artist).contains(&q))
            .collect()
    };

    let mut changed = false;
    if ui.clicked(id(spec.tracks_all_id)) {
        let ids: std::collections::HashSet<&str> = filtered.iter().map(|t| t.source_id.as_str()).collect();
        let before = excluded_tracks.len();
        excluded_tracks.retain(|id| !ids.contains(id.as_str()));
        changed |= excluded_tracks.len() != before;
    }
    if ui.clicked(id(spec.tracks_none_id)) {
        for t in &filtered {
            if !excluded_tracks.iter().any(|x| x == &t.source_id) {
                excluded_tracks.push(t.source_id.clone());
                changed = true;
            }
        }
    }

    drawer = drawer.child(
        row()
            .w_full()
            .gap(8.0)
            .align_center()
            .wrap()
            .child(search_el.grow(1.0).min_w(180.0))
            .child(action_pill(ui, id(spec.tracks_all_id), "Check all", false, false))
            .child(action_pill(ui, id(spec.tracks_none_id), "Uncheck all", false, false)),
    );

    if filtered.is_empty() {
        return (drawer.child(text("No songs match your search.", font(12.0, text_tertiary()))), changed);
    }

    let limit = 250usize;
    let mut rows_box = col()
        .w_full()
        .max_h(260.0)
        .scroll_y(id(spec.track_scroll_id))
        .gap(4.0)
        .pad(0.0, 14.0, 0.0, 0.0);
    for (j, tr) in filtered.iter().take(limit).enumerate() {
        if ui.clicked(id_at(spec.track_row_prefix, j)) {
            toggle_track_excluded(excluded_tracks, &tr.source_id);
            changed = true;
        }
        let tr_id = id_at(spec.track_row_prefix, j);
        let checked = !excluded_tracks.iter().any(|x| x == &tr.source_id);
        let check_t = ui.active_t(tr_id, checked);
        let row_h = hover(ui, tr_id);
        let dur = if tr.duration_ms > 0 { clock(tr.duration_ms as f64 / 1000.0) } else { String::new() };
        let art = cover_thumb(images, backend, tr.cover_url.as_deref(), 32.0, 6.0, "music");
        rows_box = rows_box.child(
            row()
                .id(tr_id)
                .w_full()
                .no_shrink()
                .pad(5.0, 6.0, 5.0, 6.0)
                .radius(8.0)
                .gap(8.0)
                .align_center()
                .bg(surface_hover().with_alpha(0.35 * row_h))
                .child(check_box(check_t))
                .child(art)
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .child(text(tr.title.clone(), font(12.5, text_tertiary().lerp(text_color(), check_t)).lines(1)))
                        .child(text(tr.artist.clone(), font(11.0, text_secondary()).lines(1))),
                )
                .child_if(!dur.is_empty(), || text(dur, font(11.0, text_tertiary()))),
        );
    }
    drawer = drawer.child(rows_box);
    if filtered.len() > limit {
        drawer = drawer.child(text(
            crate::i18n::tr(format!("Showing {limit} of {} songs — search above to filter.", filtered.len()).into()),
            font(11.0, text_tertiary()),
        ));
    }
    (drawer, changed)
}

fn sync_unmatched_card<'a>(
    spec: &SyncPickerSpec,
    state: &mut SyncPickerUi,
    images: &mut crate::images::Images,
    backend: &Backend,
    ui: &mut Ui,
    playback: crate::pages::PagePlayback<'_>,
    unmatched: &[natki_core::integrations::spotify::UnmatchedTrack],
) -> (El<'a>, Option<UnmatchedAction>) {
    let mut action = None;
    if ui.clicked(id(spec.unmatched_clear_id)) {
        state.clear_candidates();
        state.unmatched_search.clear();
        action = Some(UnmatchedAction::ClearAll);
    }
    let mut list = card_group().pad(14.0, 14.0, 14.0, 14.0).gap(10.0).child(
        row()
            .justify_between()
            .align_center()
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(2.0)
                    .child(text(crate::i18n::tr(format!("{} songs need review", unmatched.len()).into()), bold(13.5, text_color())))
                    .child(text("Choose the matching version on YouTube Music.", font(11.5, text_secondary()))),
            )
            .child(action_pill(ui, id(spec.unmatched_clear_id), "Clear", false, false)),
    );

    if unmatched.len() > 6 {
        let (search_el, _, _) = text_field(
            ui,
            id(spec.unmatched_search_id),
            &mut state.unmatched_search,
            TextFieldOpts { placeholder: "Search unmatched songs...", max_len: 80, ..TextFieldOpts::default() },
        );
        list = list.child(search_el);
    }

    let q = fold_phrase(&state.unmatched_search);
    let visible: Vec<(usize, &natki_core::integrations::spotify::UnmatchedTrack)> = unmatched
        .iter()
        .enumerate()
        .filter(|(_, tr)| q.is_empty() || fold_phrase(&tr.title).contains(&q) || fold_phrase(&tr.artist).contains(&q))
        .collect();

    if visible.is_empty() {
        return (list.child(text("No unmatched songs match your search.", font(12.0, text_tertiary()))), action);
    }

    let mut scroll_box = col()
        .w_full()
        .max_h(380.0)
        .scroll_y(id(spec.unmatched_scroll_id))
        .gap(8.0)
        .pad(0.0, 14.0, 0.0, 0.0);

    for (pos, (i, tr)) in visible.into_iter().enumerate() {
        let expanded = state.candidates_for.as_deref() == Some(tr.source_id.as_str());
        if ui.clicked(id_at(spec.unmatched_pick_prefix, i)) {
            if expanded && !state.candidates_loading {
                state.clear_candidates();
            } else {
                state.candidates_for = Some(tr.source_id.clone());
                state.candidates.clear();
                state.candidates_loading = true;
                action = Some(UnmatchedAction::FetchCandidates(tr.clone()));
            }
        }
        let expanded = state.candidates_for.as_deref() == Some(tr.source_id.as_str());
        let art = cover_thumb(images, backend, tr.cover_url.as_deref(), 40.0, 8.0, "music");
        let mut item = col().w_full().no_shrink().gap(6.0).child(
            row()
                .w_full()
                .gap(10.0)
                .align_center()
                .child(art)
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(text(tr.title.clone(), bold(13.0, text_color()).lines(1)))
                        .child(text(
                            format!("{} \u{b7} {}", tr.artist, crate::i18n::tr(tr.reason.as_str().into())),
                            font(11.5, text_secondary()).lines(1),
                        ))
                        .child_if(tr.matched_summary.is_some(), || {
                            let summary = tr.matched_summary.as_deref().unwrap_or_default();
                            text(
                                crate::i18n::tr(format!("Auto-matched: {summary}").into()).into_owned(),
                                font(11.0, text_tertiary()).lines(1),
                            )
                        }),
                )
                .child(action_pill(ui, id_at(spec.unmatched_pick_prefix, i), "Choose version", false, false)),
        );
        if expanded {
            if state.candidates_loading {
                item = item.child(text("Searching YouTube Music...", font(11.5, text_tertiary())));
            } else {
                let cands: Vec<SongItem> = state.candidates.iter().take(5).cloned().collect();
                if cands.is_empty() {
                    item = item.child(text("No candidates found.", font(11.5, text_tertiary())));
                } else {
                    for (j, song) in cands.iter().enumerate() {
                        let play_id = id_at(spec.unmatched_play_prefix, j);
                        let art_id = id_at(spec.unmatched_art_prefix, j);
                        let is_current = playback.playing_id == Some(song.id.as_str());
                        let is_sounding = is_current && playback.sounding;
                        if ui.clicked(play_id) || ui.clicked(art_id) {
                            action = Some(if is_current {
                                UnmatchedAction::TogglePlay
                            } else {
                                UnmatchedAction::Preview(song.clone())
                            });
                        }
                        if ui.clicked(id_at(spec.unmatched_pin_prefix, j)) {
                            action = Some(UnmatchedAction::Pin { track: tr.clone(), song: song.clone() });
                            state.clear_candidates();
                        }
                        let dur = song.duration.map(|d| clock(d as f64)).unwrap_or_default();
                        let play_lit = hover(ui, play_id);
                        let art_lit = hover(ui, art_id);
                        let play_press = bounce(ui, play_id, 1.0, 0.92);
                        let raw_art = cover_thumb(images, backend, (!song.thumbnail.is_empty()).then_some(song.thumbnail.as_str()), 40.0, 8.0, "music");
                        let cand_art = div()
                            .id(art_id)
                            .size(40.0, 40.0)
                            .no_shrink()
                            .radius(8.0)
                            .clip()
                            .child(raw_art)
                            .child_if(is_current || art_lit > 0.01, || {
                                div()
                                    .absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                                    .center()
                                    .bg(Color::BLACK.with_alpha(if is_current { 0.55 } else { 0.45 * art_lit }))
                                    .child(icon(if is_sounding { "volume" } else if is_current { "pause" } else { "play" }, 14.0, text_color()))
                            });
                        let play_btn = row()
                            .id(play_id)
                            .size(30.0, 30.0)
                            .no_shrink()
                            .radius(15.0)
                            .center()
                            .bg(if is_sounding { accent().with_alpha(0.92 + 0.08 * play_lit) } else { surface().lerp(surface_hover(), play_lit) })
                            .stroke(if is_sounding { 0.0 } else { 1.0 }, if is_sounding { Color::TRANSPARENT } else { border_subtle() })
                            .scale(play_press)
                            .child(play_glyph(ui, play_id, is_sounding, (11.0, 12.5), if is_sounding { accent_ink() } else { text_color() }));
                        item = item.child(
                            row()
                                .w_full()
                                .no_shrink()
                                .px(10.0)
                                .py(6.0)
                                .radius(10.0)
                                .bg(if is_current { pill_active() } else { Color::WHITE.with_alpha(0.06) })
                                .stroke(if is_current { 1.0 } else { 0.0 }, if is_current { border_glass() } else { Color::TRANSPARENT })
                                .gap(10.0)
                                .align_center()
                                .child(cand_art)
                                .child(
                                    col()
                                        .grow(1.0)
                                        .min_w(0.0)
                                        .child(text(song.title.clone(), font(12.5, text_color()).lines(1)))
                                        .child(text(format!("{} \u{b7} {dur}", song.artist_names()), font(11.0, text_secondary()).lines(1))),
                                )
                                .child(play_btn)
                                .child(action_pill(ui, id_at(spec.unmatched_pin_prefix, j), "Pin", false, true)),
                        );
                    }
                }
            }
        }
        if pos > 0 {
            scroll_box = scroll_box.child(row_divider());
        }
        scroll_box = scroll_box.child(item);
    }
    list = list.child(scroll_box);
    (list, action)
}

fn primary_cta_pill<'a>(ui: &mut Ui, me: crate::ui::Id, label: String, enabled: bool) -> El<'a> {
    let h = if enabled { hover(ui, me) } else { 0.0 };
    row()
        .id(me)
        .w_full()
        .h(44.0)
        .px(18.0)
        .radius(22.0)
        .center()
        .bg(if enabled { accent().with_alpha(0.92 + 0.08 * h) } else { surface_hover().with_alpha(0.6) })
        .stroke(1.0, if enabled { Color::TRANSPARENT } else { border_subtle() })
        .child(text(label, bold(13.5, if enabled { accent_ink() } else { text_tertiary() }).lines(1)))
}

fn sync_service_tabs<'a>(shell: &mut Shell, ui: &mut Ui) -> El<'a> {
    for svc in SyncService::ALL {
        if ui.clicked(id(svc.tab_id())) {
            shell.settings_ui.integrations.sync_service = svc;
        }
    }
    let active = shell.settings_ui.integrations.sync_service;
    let svc_drop = droplet(ui, id("sync-svc-drop"), Some(id(active.tab_id())), None, DropletStyle::accent(10.0));
    let mut bar = row()
        .w_full()
        .p(4.0)
        .gap(4.0)
        .radius(14.0)
        .bg(surface())
        .stroke(1.0, border_subtle())
        .child(svc_drop.layer);

    for svc in SyncService::ALL {
        let is_active = svc == active;
        let is_live = match svc {
            SyncService::Spotify => shell.accounts.spotify.connected || shell.accounts.spotify_progress.is_some(),
            SyncService::AppleMusic => shell.accounts.apple_music.connected || shell.accounts.apple_music_progress.is_some(),
            SyncService::YouTubeMusic => shell.accounts.ytmusic.connected || shell.accounts.ytmusic_progress.is_some(),
        };
        let me = id(svc.tab_id());
        let act_t = ui.active_t(me, is_active);
        let h = hover(ui, me);
        let bg = if is_active && !svc_drop.active_drawn {
            accent()
        } else if is_active {
            Color::TRANSPARENT
        } else {
            surface_hover().with_alpha(h * (1.0 - act_t))
        };
        let fg = text_secondary().lerp(text_color(), h).lerp(accent_ink(), act_t);
        let dot_color = accent().lerp(accent_ink().with_alpha(0.65), act_t);
        bar = bar.child(
            row()
                .id(me)
                .grow(1.0)
                .min_w(0.0)
                .h(34.0)
                .px(10.0)
                .gap(6.0)
                .radius(10.0)
                .center()
                .bg(bg)
                .child(icon(svc.icon_name(), 13.0, fg))
                .child(text(svc.title(), if is_active { bold(12.5, fg) } else { font(12.5, fg) }.lines(1)))
                .child_if(is_live, || div().size(5.0, 5.0).radius(2.5).no_shrink().bg(dot_color)),
        );
    }
    bar
}

pub(super) fn sync_page<'a>(shell: &mut Shell, ui: &mut Ui) -> El<'a> {
    let svc = shell.settings_ui.integrations.sync_service;
    let tabs = sync_service_tabs(shell, ui);

    let (
        spec,
        connected,
        needs_reconnect,
        display_name,
        has_undo,
        synced_count,
        playlist_count,
        sync_primary,
        selected_playlists,
        excluded_tracks,
        auto_sync,
        auto_dl,
        cached_items,
        unmatched,
        progress,
    ) = match svc {
        SyncService::Spotify => {
            let s = &shell.accounts.spotify;
            let items = s
                .cached_playlists
                .iter()
                .map(|p| SyncPickerItem {
                    id: p.id.clone(),
                    name: p.name.clone(),
                    tracks_total: p.tracks_total,
                    cover_url: p.cover_url.clone(),
                })
                .collect::<Vec<_>>();
            (
                &SPOTIFY_PICKER_SPEC,
                s.connected,
                s.needs_reconnect,
                s.display_name.clone(),
                s.has_undo,
                s.matched_count,
                s.playlist_count,
                s.config.sync_liked,
                s.config.selected_playlists.clone(),
                s.config.excluded_tracks.clone(),
                s.config.auto_sync_on_start,
                s.config.auto_download_synced,
                items,
                s.unmatched.clone(),
                shell.accounts.spotify_progress.clone(),
            )
        }
        SyncService::AppleMusic => {
            let s = &shell.accounts.apple_music;
            let items = s
                .cached_playlists
                .iter()
                .map(|p| SyncPickerItem {
                    id: p.id.clone(),
                    name: p.name.clone(),
                    tracks_total: p.tracks_total,
                    cover_url: p.cover_url.clone(),
                })
                .collect::<Vec<_>>();
            (
                &APPLE_PICKER_SPEC,
                s.connected,
                s.needs_reconnect,
                s.display_name.clone(),
                s.has_undo,
                s.matched_count,
                s.playlist_count,
                s.config.sync_library_songs,
                s.config.selected_playlists.clone(),
                s.config.excluded_tracks.clone(),
                s.config.auto_sync_on_start,
                s.config.auto_download_synced,
                items,
                s.unmatched.clone(),
                shell.accounts.apple_music_progress.clone(),
            )
        }
        SyncService::YouTubeMusic => {
            let s = &shell.accounts.ytmusic;
            let items = s
                .cached_playlists
                .iter()
                .map(|p| SyncPickerItem {
                    id: p.id.clone(),
                    name: p.name.clone(),
                    tracks_total: p.tracks_total,
                    cover_url: p.cover_url.clone(),
                })
                .collect::<Vec<_>>();
            (
                &YTMUSIC_PICKER_SPEC,
                s.connected,
                s.needs_reconnect,
                s.display_name.clone(),
                s.has_undo,
                s.synced_song_count,
                s.playlist_count,
                s.config.sync_liked,
                s.config.selected_playlists.clone(),
                s.config.excluded_tracks.clone(),
                s.config.auto_sync_on_start,
                s.config.auto_download_synced,
                items,
                Vec::new(),
                shell.accounts.ytmusic_progress.clone(),
            )
        }
    };

    let busy = progress.is_some();

    // Handle top-level button clicks before borrowing the service's SyncPickerUi
    if ui.clicked(id("sync-banner-lib")) {
        match svc {
            SyncService::Spotify => shell.settings_ui.integrations.spotify.last_banner = None,
            SyncService::AppleMusic => shell.settings_ui.integrations.apple.last_banner = None,
            SyncService::YouTubeMusic => shell.settings_ui.integrations.ytmusic.last_banner = None,
        }
        shell.settings_ui.close(&shell.backend);
        shell.tab = super::Tab::Library;
        shell.close_route();
        shell.close_artist();
    }
    if ui.clicked(id("sync-banner-dismiss")) {
        match svc {
            SyncService::Spotify => shell.settings_ui.integrations.spotify.last_banner = None,
            SyncService::AppleMusic => shell.settings_ui.integrations.apple.last_banner = None,
            SyncService::YouTubeMusic => shell.settings_ui.integrations.ytmusic.last_banner = None,
        }
    }

    let mut page = col()
        .w_full()
        .gap(12.0)
        .child(back_button(ui, id("int-back"), "Integrations"))
        .child(page_title("Music Sync"))
        .child(tabs);

    // Inline result banner after a sync completes
    let banner = match svc {
        SyncService::Spotify => shell.settings_ui.integrations.spotify.last_banner.clone(),
        SyncService::AppleMusic => shell.settings_ui.integrations.apple.last_banner.clone(),
        SyncService::YouTubeMusic => shell.settings_ui.integrations.ytmusic.last_banner.clone(),
    };
    if let Some((_ok, msg)) = banner {
        page = page.child(
            row()
                .w_full()
                .pad(10.0, 12.0, 10.0, 12.0)
                .gap(10.0)
                .radius(14.0)
                .align_center()
                .bg(Color::WHITE.with_alpha(0.07))
                .stroke(1.0, Color::WHITE.with_alpha(0.16))
                .child(text(msg, font(12.5, text_color()).line_height(1.35)).grow(1.0).min_w(0.0))
                .child(action_pill(ui, id("sync-banner-lib"), "Open Library", false, true))
                .child(
                    row()
                        .id(id("sync-banner-dismiss"))
                        .size(28.0, 28.0)
                        .radius(14.0)
                        .center()
                        .no_shrink()
                        .bg(surface_hover().with_alpha(hover(ui, id("sync-banner-dismiss"))))
                        .child(icon("close", 13.0, text_secondary())),
                ),
        );
    }

    if !connected {
        let connecting = match svc {
            SyncService::Spotify => shell.settings_ui.integrations.spotify.connecting,
            SyncService::AppleMusic => shell.settings_ui.integrations.apple.connecting,
            SyncService::YouTubeMusic => shell.settings_ui.integrations.ytmusic.connecting,
        };
        if ui.clicked(id("sync-hero-connect")) && !connecting {
            match svc {
                SyncService::Spotify => {
                    shell.settings_ui.integrations.spotify.connecting = true;
                    shell.backend.spotify_connect();
                }
                SyncService::AppleMusic => {
                    shell.settings_ui.integrations.apple.connecting = true;
                    shell.backend.apple_music_connect();
                }
                SyncService::YouTubeMusic => {
                    shell.settings_ui.integrations.ytmusic.connecting = true;
                    shell.backend.ytmusic_connect();
                }
            }
        }
        if ui.clicked(id("sync-hero-cancel")) {
            match svc {
                SyncService::Spotify => shell.backend.spotify_cancel(),
                SyncService::AppleMusic => shell.backend.apple_music_cancel(),
                SyncService::YouTubeMusic => shell.backend.ytmusic_cancel(),
            }
        }

        let mut hero = card_group()
            .pad(20.0, 20.0, 20.0, 20.0)
            .gap(14.0)
            .child(
                row()
                    .w_full()
                    .gap(14.0)
                    .align_center()
                    .child(
                        row()
                            .size(44.0, 44.0)
                            .no_shrink()
                            .radius(12.0)
                            .center()
                            .bg(surface_hover())
                            .stroke(1.0, border_subtle())
                            .child(icon(svc.icon_name(), 20.0, text_color())),
                    )
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(3.0)
                            .child(text(
                                if needs_reconnect { "Session expired — sign in again" } else { svc.connect_title() },
                                bold(16.0, text_color()),
                            ))
                            .child(text("Bring your liked songs and playlists into Natki.", font(12.5, text_secondary()).line_height(1.4))),
                    ),
            );

        if connecting {
            hero = hero.child(
                row()
                    .gap(8.0)
                    .wrap()
                    .child(action_pill(ui, id("sync-hero-connect"), "Waiting for sign-in...", false, true))
                    .child(action_pill(ui, id("sync-hero-cancel"), "Cancel", true, false)),
            );
        } else {
            hero = hero.child(primary_cta_pill(ui, id("sync-hero-connect"), crate::i18n::tr_str(svc.sign_in_label()).to_string(), true));
        }

        if svc == SyncService::YouTubeMusic {
            hero = hero.child(text("Natki isn't made or approved by YouTube, and signing in is optional. Use it at your own risk.", font(12.0, text_tertiary()).line_height(1.4)));
        }

        // Collapsible manual token/cookie fallback (hidden by default so new users only see 1 CTA)
        match svc {
            SyncService::Spotify => {}
            SyncService::AppleMusic => {
                let open = shell.settings_ui.integrations.apple_show_token_box;
                if ui.clicked(id("am-toggle-token")) {
                    shell.settings_ui.integrations.apple_show_token_box = !open;
                }
                let toggle_h = hover(ui, id("am-toggle-token"));
                hero = hero.child(
                    row()
                        .id(id("am-toggle-token"))
                        .py(2.0)
                        .child(text(
                            if open { "Show less" } else { "Having trouble signing in? Use browser token" },
                            font(12.0, text_tertiary().lerp(text_color(), toggle_h)),
                        )),
                );
                if open {
                    let (tok_field, _, tok_submitted) = text_field(
                        ui,
                        id("am-token"),
                        &mut shell.settings_ui.integrations.apple_token_input,
                        TextFieldOpts { placeholder: "Paste media-user-token cookie", max_len: 512, ..TextFieldOpts::default() },
                    );
                    if (ui.clicked(id("am-token-save")) || tok_submitted) && !connecting {
                        let tok = shell.settings_ui.integrations.apple_token_input.trim().to_string();
                        if tok.is_empty() {
                            shell.toast("Paste your Apple Music media-user-token first.".into());
                        } else {
                            shell.backend.apple_music_connect_token(tok);
                            shell.settings_ui.integrations.apple_token_input.clear();
                        }
                    }
                    hero = hero.child(
                        row()
                            .w_full()
                            .gap(8.0)
                            .align_center()
                            .child(tok_field.grow(1.0).min_w(140.0))
                            .child(action_pill(ui, id("am-token-save"), "Connect token", false, true)),
                    );
                }
            }
            SyncService::YouTubeMusic => {
                let open = shell.settings_ui.integrations.ytmusic_show_cookie_box;
                if ui.clicked(id("ytm-toggle-cookie")) {
                    shell.settings_ui.integrations.ytmusic_show_cookie_box = !open;
                }
                let toggle_h = hover(ui, id("ytm-toggle-cookie"));
                hero = hero.child(
                    row()
                        .id(id("ytm-toggle-cookie"))
                        .py(2.0)
                        .child(text(
                            if open { "Show less" } else { "Having trouble signing in? Use browser cookie" },
                            font(12.0, text_tertiary().lerp(text_color(), toggle_h)),
                        )),
                );
                if open {
                    let (cookie_field, _, cookie_submitted) = text_field(
                        ui,
                        id("ytm-cookie"),
                        &mut shell.settings_ui.integrations.ytmusic_cookie_input,
                        TextFieldOpts { placeholder: "Paste Cookie header from music.youtube.com", max_len: 8192, ..TextFieldOpts::default() },
                    );
                    if (ui.clicked(id("ytm-cookie-save")) || cookie_submitted) && !connecting {
                        let cookie = shell.settings_ui.integrations.ytmusic_cookie_input.trim().to_string();
                        if cookie.is_empty() {
                            shell.toast("Paste your YouTube Music Cookie header first.".into());
                        } else {
                            shell.backend.ytmusic_connect_cookie(cookie);
                            shell.settings_ui.integrations.ytmusic_cookie_input.clear();
                        }
                    }
                    hero = hero.child(
                        row()
                            .w_full()
                            .gap(8.0)
                            .align_center()
                            .child(cookie_field.grow(1.0).min_w(140.0))
                            .child(action_pill(ui, id("ytm-cookie-save"), "Connect cookie", false, true)),
                    );
                }
            }
        }

        page = page.child(hero);

        // Clean progress bar if a quick import is running while disconnected
        if let Some(ref prog) = progress {
            page = page.child(sync_progress_card(ui, prog));
        }

        if let Some(section) = render_unmatched_section(shell, ui, svc, spec, &unmatched) {
            page = page.child(section_title("Needs review")).child(section);
        }

        page = page
            .child(section_title("Import without signing in"))
            .child(sync_quick_import_card(shell, ui, svc, busy));
        return page;
    }

    // --- State B: Connected (1. Account Header -> 2. Picker -> 3. Sync CTA -> 4. Quick import) ---
    if ui.clicked(id("sync-more-btn")) {
        match svc {
            SyncService::Spotify => shell.settings_ui.integrations.spotify.more_open = !shell.settings_ui.integrations.spotify.more_open,
            SyncService::AppleMusic => shell.settings_ui.integrations.apple.more_open = !shell.settings_ui.integrations.apple.more_open,
            SyncService::YouTubeMusic => shell.settings_ui.integrations.ytmusic.more_open = !shell.settings_ui.integrations.ytmusic.more_open,
        }
    }
    if ui.clicked(id("sync-disconnect")) {
        match svc {
            SyncService::Spotify => shell.backend.spotify_disconnect(),
            SyncService::AppleMusic => shell.backend.apple_music_disconnect(),
            SyncService::YouTubeMusic => shell.backend.ytmusic_disconnect(),
        }
    }
    if ui.clicked(id("sync-undo")) {
        match svc {
            SyncService::Spotify => shell.backend.spotify_undo(),
            SyncService::AppleMusic => shell.backend.apple_music_undo(),
            SyncService::YouTubeMusic => shell.backend.ytmusic_undo(),
        }
    }
    if ui.clicked(id("sync-rescan")) && !busy {
        match svc {
            SyncService::Spotify => shell.backend.spotify_sync(true),
            SyncService::AppleMusic => shell.backend.apple_music_sync(true),
            SyncService::YouTubeMusic => shell.backend.ytmusic_sync(true),
        }
    }

    let more_open = match svc {
        SyncService::Spotify => shell.settings_ui.integrations.spotify.more_open,
        SyncService::AppleMusic => shell.settings_ui.integrations.apple.more_open,
        SyncService::YouTubeMusic => shell.settings_ui.integrations.ytmusic.more_open,
    };
    let who = display_name.as_deref().unwrap_or(crate::i18n::tr_str(svc.default_user()));
    let stats_line = if synced_count == 0 && playlist_count == 0 {
        crate::i18n::tr_str("No songs synced yet").to_string()
    } else {
        crate::i18n::tr(format!("{synced_count} songs \u{b7} {playlist_count} playlists synced").into()).into_owned()
    };
    let more_btn_h = hover(ui, id("sync-more-btn"));
    let mut account_card = card_group().pad(14.0, 14.0, 14.0, 14.0).gap(10.0).child(
        row()
            .w_full()
            .gap(12.0)
            .align_center()
            .child(light_badge("check"))
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(2.0)
                    .child(text(crate::i18n::tr(format!("Signed in as {who}").into()), bold(14.0, text_color()).lines(1)))
                    .child(text(stats_line, font(12.0, text_secondary()).lines(1))),
            )
            .child(
                row()
                    .id(id("sync-more-btn"))
                    .size(32.0, 32.0)
                    .radius(16.0)
                    .center()
                    .no_shrink()
                    .bg(if more_open { Color::WHITE.with_alpha(0.14) } else { surface_hover().with_alpha(more_btn_h) })
                    .child(icon("more", 15.0, text_color())),
            ),
    );
    if more_open {
        account_card = account_card.child(row_divider()).child(
            row()
                .w_full()
                .gap(8.0)
                .wrap()
                .child_if(!busy, || action_pill(ui, id("sync-rescan"), "Rescan from scratch", false, false))
                .child_if(has_undo, || action_pill(ui, id("sync-undo"), "Undo last sync", false, false))
                .child(action_pill(ui, id("sync-disconnect"), "Disconnect", true, false)),
        );
    }

    page = page.child(account_card);

    if svc == SyncService::YouTubeMusic {
        let use_playback = super::settings_prefs::yt_auth_playback(&shell.settings);
        let use_browse = super::settings_prefs::yt_auth_browse(&shell.settings);
        let caution = ("YouTube could limit an account that plays songs this way. A spare one is safer.", text_secondary());
        let (r_play, f_play) = toggle_row_note(ui, id("ytm-auth-playback"), None, "Use account for playback", caution, use_playback);
        if f_play {
            super::settings_prefs::set_pref(&mut shell.settings, &["ytmusic", "useAuthForPlayback"], serde_json::json!(!use_playback));
            shell.backend.update_settings(shell.settings.clone());
        }
        let (r_browse, f_browse) = toggle_row(ui, id("ytm-auth-browse"), None, "Use account for Home & Browse", use_browse);
        if f_browse {
            super::settings_prefs::set_pref(&mut shell.settings, &["ytmusic", "useAuthForBrowse"], serde_json::json!(!use_browse));
            shell.backend.update_settings(shell.settings.clone());
        }
        page = page.child(card_group().child(r_play).child(row_divider()).child(r_browse));
    }

    // Step 1: Picker (choose playlists & liked songs first)
    let (picker, actions) = match svc {
        SyncService::Spotify => sync_picker_card(
            spec,
            &mut shell.settings_ui.integrations.spotify,
            &mut shell.images,
            &shell.backend,
            ui,
            sync_primary,
            selected_playlists.clone(),
            excluded_tracks.clone(),
            &cached_items,
        ),
        SyncService::AppleMusic => sync_picker_card(
            spec,
            &mut shell.settings_ui.integrations.apple,
            &mut shell.images,
            &shell.backend,
            ui,
            sync_primary,
            selected_playlists.clone(),
            excluded_tracks.clone(),
            &cached_items,
        ),
        SyncService::YouTubeMusic => sync_picker_card(
            spec,
            &mut shell.settings_ui.integrations.ytmusic,
            &mut shell.images,
            &shell.backend,
            ui,
            sync_primary,
            selected_playlists.clone(),
            excluded_tracks.clone(),
            &cached_items,
        ),
    };
    for act in actions {
        match (svc, act) {
            (SyncService::Spotify, PickerAction::RefreshPlaylists) => shell.backend.spotify_fetch_remote_playlists(),
            (SyncService::Spotify, PickerAction::FetchTracks(cid)) => shell.backend.spotify_fetch_remote_tracks(cid),
            (SyncService::Spotify, PickerAction::SaveConfig { sync_primary, selected_playlists, excluded_tracks }) => {
                shell.accounts.spotify.config.sync_liked = sync_primary;
                shell.accounts.spotify.config.selected_playlists = selected_playlists;
                shell.accounts.spotify.config.excluded_tracks = excluded_tracks;
                shell.backend.spotify_save_config(shell.accounts.spotify.config.clone());
            }
            (SyncService::AppleMusic, PickerAction::RefreshPlaylists) => shell.backend.apple_music_fetch_remote_playlists(),
            (SyncService::AppleMusic, PickerAction::FetchTracks(cid)) => shell.backend.apple_music_fetch_remote_tracks(cid),
            (SyncService::AppleMusic, PickerAction::SaveConfig { sync_primary, selected_playlists, excluded_tracks }) => {
                shell.accounts.apple_music.config.sync_library_songs = sync_primary;
                shell.accounts.apple_music.config.selected_playlists = selected_playlists;
                shell.accounts.apple_music.config.excluded_tracks = excluded_tracks;
                shell.backend.apple_music_save_config(shell.accounts.apple_music.config.clone());
            }
            (SyncService::YouTubeMusic, PickerAction::RefreshPlaylists) => shell.backend.ytmusic_fetch_remote_playlists(),
            (SyncService::YouTubeMusic, PickerAction::FetchTracks(cid)) => shell.backend.ytmusic_fetch_remote_tracks(cid),
            (SyncService::YouTubeMusic, PickerAction::SaveConfig { sync_primary, selected_playlists, excluded_tracks }) => {
                shell.accounts.ytmusic.config.sync_liked = sync_primary;
                shell.accounts.ytmusic.config.selected_playlists = selected_playlists;
                shell.accounts.ytmusic.config.excluded_tracks = excluded_tracks;
                shell.backend.ytmusic_save_config(shell.accounts.ytmusic.config.clone());
            }
        }
    }
    page = page.child(section_title("What to sync")).child(picker);

    // Step 2: Primary Action Bar (right below picker!)
    let selected_pl_count = cached_items
        .iter()
        .filter(|p| selected_playlists.as_ref().is_none_or(|ids| ids.iter().any(|x| x == &p.id)))
        .count();
    let can_sync = sync_primary || selected_pl_count > 0;
    if let Some(ref prog) = progress {
        if ui.clicked(id("sync-cancel-active")) {
            match svc {
                SyncService::Spotify => shell.backend.spotify_cancel(),
                SyncService::AppleMusic => shell.backend.apple_music_cancel(),
                SyncService::YouTubeMusic => shell.backend.ytmusic_cancel(),
            }
        }
        page = page.child(sync_progress_card(ui, prog));
    } else {
        if ui.clicked(id("sync-primary-cta")) && can_sync {
            match svc {
                SyncService::Spotify => {
                    shell.accounts.spotify.config.sync_playlists = selected_pl_count > 0;
                    shell.backend.spotify_save_config(shell.accounts.spotify.config.clone());
                    shell.backend.spotify_sync(false);
                }
                SyncService::AppleMusic => {
                    shell.accounts.apple_music.config.sync_playlists = selected_pl_count > 0;
                    shell.backend.apple_music_save_config(shell.accounts.apple_music.config.clone());
                    shell.backend.apple_music_sync(false);
                }
                SyncService::YouTubeMusic => {
                    shell.accounts.ytmusic.config.sync_playlists = selected_pl_count > 0;
                    shell.backend.ytmusic_save_config(shell.accounts.ytmusic.config.clone());
                    shell.backend.ytmusic_sync(false);
                }
            }
        }
        let cta_label = sync_cta_label(sync_primary, spec.primary_title, selected_pl_count);
        page = page.child(primary_cta_pill(ui, id("sync-primary-cta"), cta_label, can_sync));
    }

    // Minimal 2-toggle options (redundant Sync Liked / Sync Playlists toggles removed!)
    let (r_auto, f_auto) = toggle_row(ui, id("sync-opt-auto"), Some("update"), "Auto-sync on startup", auto_sync);
    let (r_dl, f_dl) = toggle_row(ui, id("sync-opt-dl"), Some("download"), "Auto-download synced songs", auto_dl);
    if f_auto || f_dl {
        match svc {
            SyncService::Spotify => {
                if f_auto {
                    shell.accounts.spotify.config.auto_sync_on_start = !auto_sync;
                }
                if f_dl {
                    shell.accounts.spotify.config.auto_download_synced = !auto_dl;
                }
                shell.backend.spotify_save_config(shell.accounts.spotify.config.clone());
            }
            SyncService::AppleMusic => {
                if f_auto {
                    shell.accounts.apple_music.config.auto_sync_on_start = !auto_sync;
                }
                if f_dl {
                    shell.accounts.apple_music.config.auto_download_synced = !auto_dl;
                }
                shell.backend.apple_music_save_config(shell.accounts.apple_music.config.clone());
            }
            SyncService::YouTubeMusic => {
                if f_auto {
                    shell.accounts.ytmusic.config.auto_sync_on_start = !auto_sync;
                }
                if f_dl {
                    shell.accounts.ytmusic.config.auto_download_synced = !auto_dl;
                }
                shell.backend.ytmusic_save_config(shell.accounts.ytmusic.config.clone());
            }
        }
    }
    page = page.child(card_group().child(r_auto).child(row_divider()).child(r_dl));

    if matches!(svc, SyncService::Spotify | SyncService::YouTubeMusic) {
        let importing_artists = match svc {
            SyncService::Spotify => shell.settings_ui.integrations.spotify.importing_artists,
            SyncService::YouTubeMusic => shell.settings_ui.integrations.ytmusic.importing_artists,
            SyncService::AppleMusic => false,
        };
        if ui.clicked(id("sync-import-artists")) && !importing_artists {
            match svc {
                SyncService::Spotify => shell.backend.spotify_import_artists(),
                SyncService::YouTubeMusic => shell.backend.ytmusic_import_artists(),
                SyncService::AppleMusic => {}
            }
        }
        let imp_row = row()
            .w_full()
            .min_h(52.0)
            .pad(10.0, 14.0, 10.0, 14.0)
            .gap(12.0)
            .align_center()
            .child(icon("artist", 16.0, text_secondary()))
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(2.0)
                    .child(text("Followed artists", bold(13.5, text_color()).lines(1)))
                    .child(text("Import artists you follow into Library → Artists", font(12.0, text_secondary()).lines(1))),
            )
            .child(action_pill(
                ui,
                id("sync-import-artists"),
                if importing_artists { "Importing..." } else { "Import artists" },
                false,
                importing_artists,
            ));
        page = page.child(card_group().child(imp_row));
    }

    // Step 3: Needs review (only when unmatched items exist)
    if let Some(list) = render_unmatched_section(shell, ui, svc, spec, &unmatched) {
        page = page.child(section_title("Needs review")).child(list);
    }

    page.child(section_title("Quick import"))
        .child(sync_quick_import_card(shell, ui, svc, busy))
}

fn render_unmatched_section<'a>(
    shell: &mut Shell,
    ui: &mut Ui,
    svc: SyncService,
    spec: &SyncPickerSpec,
    unmatched: &[natki_core::integrations::spotify::UnmatchedTrack],
) -> Option<El<'a>> {
    if unmatched.is_empty() || svc == SyncService::YouTubeMusic {
        return None;
    }
    let playing_id = shell.current.as_ref().map(|s| s.id.clone());
    let playback = crate::pages::PagePlayback { playing_id: playing_id.as_deref(), sounding: shell.playing(), shuffle: shell.shuffle };
    let (list, action) = match svc {
        SyncService::Spotify => sync_unmatched_card(spec, &mut shell.settings_ui.integrations.spotify, &mut shell.images, &shell.backend, ui, playback, unmatched),
        SyncService::AppleMusic => sync_unmatched_card(spec, &mut shell.settings_ui.integrations.apple, &mut shell.images, &shell.backend, ui, playback, unmatched),
        SyncService::YouTubeMusic => unreachable!(),
    };
    if let Some(act) = action {
        match (svc, act) {
            (_, UnmatchedAction::Preview(song)) => shell.preview_song(song),
            (_, UnmatchedAction::TogglePlay) => shell.toggle_play(),
            (SyncService::Spotify, UnmatchedAction::ClearAll) => shell.backend.spotify_clear_unmatched(),
            (SyncService::Spotify, UnmatchedAction::FetchCandidates(tr)) => shell.backend.spotify_candidates(tr),
            (SyncService::Spotify, UnmatchedAction::Pin { track, song }) => shell.backend.spotify_pin_match(track, song),
            (SyncService::AppleMusic, UnmatchedAction::ClearAll) => shell.backend.apple_music_clear_unmatched(),
            (SyncService::AppleMusic, UnmatchedAction::FetchCandidates(tr)) => shell.backend.apple_music_candidates(tr),
            (SyncService::AppleMusic, UnmatchedAction::Pin { track, song }) => shell.backend.apple_music_pin_match(track, song),
            (SyncService::YouTubeMusic, _) => {}
        }
    }
    Some(list)
}

fn sync_progress_card<'a>(ui: &mut Ui, prog: &super::accounts::SyncProgress) -> El<'a> {
    let frac = if prog.total > 0 { (prog.done as f32 / prog.total as f32).clamp(0.0, 1.0) } else { 0.0 };
    let detail = if prog.total > 0 && prog.unmatched > 0 {
        crate::i18n::tr(format!("{}/{} \u{b7} {} matched \u{b7} {} unmatched", prog.done, prog.total, prog.matched, prog.unmatched).into()).into_owned()
    } else if prog.total > 0 {
        crate::i18n::tr(format!("{}/{}", prog.done, prog.total).into()).into_owned()
    } else {
        crate::i18n::tr_str("Working...").to_string()
    };
    card_group()
        .pad(14.0, 14.0, 14.0, 14.0)
        .gap(10.0)
        .child(row().justify_between().align_center().child(text(prog.stage.clone(), bold(13.5, text_color()).lines(1))).child(text(detail, font(12.0, text_secondary()))))
        .child(
            paint(move |p: &mut Painter<'_>, r: Rect| {
                p.scene.fill(Rect::new(r.x, r.y, r.w, 4.0), 2.0, surface_hover());
                p.scene.fill(Rect::new(r.x, r.y, r.w * frac, 4.0), 2.0, accent());
            })
            .w_full()
            .h(4.0),
        )
        .child(row().child(action_pill(ui, id("sync-cancel-active"), "Cancel", true, false)))
}

fn sync_quick_import_card<'a>(shell: &mut Shell, ui: &mut Ui, svc: SyncService, busy: bool) -> El<'a> {
    let (link_field, _, link_submitted) = match svc {
        SyncService::Spotify => text_field(
            ui,
            id("sp-link"),
            &mut shell.settings_ui.integrations.spotify.link,
            TextFieldOpts { placeholder: svc.link_placeholder(), max_len: 300, ..TextFieldOpts::default() },
        ),
        SyncService::AppleMusic => text_field(
            ui,
            id("am-link"),
            &mut shell.settings_ui.integrations.apple.link,
            TextFieldOpts { placeholder: svc.link_placeholder(), max_len: 300, ..TextFieldOpts::default() },
        ),
        SyncService::YouTubeMusic => text_field(
            ui,
            id("ytm-link"),
            &mut shell.settings_ui.integrations.ytmusic.link,
            TextFieldOpts { placeholder: svc.link_placeholder(), max_len: 300, ..TextFieldOpts::default() },
        ),
    };
    if (ui.clicked(id("sync-import-link")) || link_submitted) && !busy {
        let link = match svc {
            SyncService::Spotify => shell.settings_ui.integrations.spotify.link.trim().to_string(),
            SyncService::AppleMusic => shell.settings_ui.integrations.apple.link.trim().to_string(),
            SyncService::YouTubeMusic => shell.settings_ui.integrations.ytmusic.link.trim().to_string(),
        };
        if link.is_empty() {
            match svc {
                SyncService::Spotify => shell.toast("Paste a Spotify link first.".into()),
                SyncService::AppleMusic => shell.toast("Paste an Apple Music link first.".into()),
                SyncService::YouTubeMusic => shell.toast("Paste a YouTube Music playlist link first.".into()),
            }
        } else {
            match svc {
                SyncService::Spotify => {
                    shell.backend.spotify_import_link(link);
                    shell.settings_ui.integrations.spotify.link.clear();
                }
                SyncService::AppleMusic => {
                    shell.backend.apple_music_import_link(link);
                    shell.settings_ui.integrations.apple.link.clear();
                }
                SyncService::YouTubeMusic => {
                    shell.backend.ytmusic_import_link(link);
                    shell.settings_ui.integrations.ytmusic.link.clear();
                }
            }
        }
    }
    if ui.clicked(id("sync-import-file")) && !busy {
        match svc {
            SyncService::Spotify => shell.backend.spotify_import_file(),
            SyncService::AppleMusic => shell.backend.apple_music_import_file(),
            SyncService::YouTubeMusic => {}
        }
    }

    let mut card = card_group().pad(14.0, 14.0, 14.0, 14.0).gap(10.0).child(
        row()
            .w_full()
            .gap(8.0)
            .align_center()
            .child(link_field.grow(1.0).min_w(140.0))
            .child(action_pill(ui, id("sync-import-link"), "Import", false, false)),
    );
    if let Some(file_label) = svc.file_import_label() {
        card = card.child(row().child(action_pill(ui, id("sync-import-file"), file_label, false, false)));
    }
    card
}

pub(super) fn accept_spotify(shell: &mut Shell, news: SpotifyNews) {
    match news {
        SpotifyNews::Snapshot(snap) => {
            if !snap.connected {
                shell.settings_ui.integrations.spotify.clear_remote();
            }
            shell.accounts.spotify = snap;
        }
        SpotifyNews::Connecting(waiting) => {
            shell.settings_ui.integrations.spotify.connecting = waiting;
        }
        SpotifyNews::Progress { stage, done, total, matched, unmatched } => {
            shell.accounts.spotify_progress = Some(super::accounts::SyncProgress { stage, done, total, matched, unmatched });
        }
        SpotifyNews::Finished { ok, message } => {
            shell.accounts.spotify_progress = None;
            shell.settings_ui.integrations.spotify.last_banner = Some((ok, message.clone()));
            if !ok {
                crate::diag::log(&format!("spotify sync finished with error: {message}"));
            }
            shell.toast(message);
        }
        SpotifyNews::Candidates { source_id, candidates } => {
            let sp = &mut shell.settings_ui.integrations.spotify;
            if sp.candidates_for.as_deref() == Some(source_id.as_str()) {
                sp.candidates = candidates;
                sp.candidates_loading = false;
            }
        }
        SpotifyNews::RemotePlaylists(res) => {
            shell.settings_ui.integrations.spotify.playlists_loading = false;
            match res {
                Ok(list) => shell.accounts.spotify.cached_playlists = list,
                Err(msg) => shell.toast(msg),
            }
        }
        SpotifyNews::RemoteTracks { collection_id, result } => {
            let sp = &mut shell.settings_ui.integrations.spotify;
            if sp.tracks_loading.as_deref() == Some(collection_id.as_str()) {
                sp.tracks_loading = None;
            }
            match result {
                Ok(tracks) => {
                    sp.remote_tracks.insert(collection_id, tracks);
                }
                Err(msg) => shell.toast(msg),
            }
        }
        SpotifyNews::ImportingArtists(waiting) => {
            shell.settings_ui.integrations.spotify.importing_artists = waiting;
        }
    }
}

pub(super) fn accept_apple_music(shell: &mut Shell, news: AppleMusicNews) {
    match news {
        AppleMusicNews::Snapshot(snap) => {
            if !snap.connected {
                shell.settings_ui.integrations.apple.clear_remote();
            }
            shell.accounts.apple_music = snap;
        }
        AppleMusicNews::Connecting(waiting) => {
            shell.settings_ui.integrations.apple.connecting = waiting;
        }
        AppleMusicNews::Progress { stage, done, total, matched, unmatched } => {
            shell.accounts.apple_music_progress = Some(super::accounts::SyncProgress { stage, done, total, matched, unmatched });
        }
        AppleMusicNews::Finished { ok, message } => {
            shell.accounts.apple_music_progress = None;
            shell.settings_ui.integrations.apple.last_banner = Some((ok, message.clone()));
            if !ok {
                crate::diag::log(&format!("apple music sync finished with error: {message}"));
            }
            shell.toast(message);
        }
        AppleMusicNews::Candidates { source_id, candidates } => {
            let am = &mut shell.settings_ui.integrations.apple;
            if am.candidates_for.as_deref() == Some(source_id.as_str()) {
                am.candidates = candidates;
                am.candidates_loading = false;
            }
        }
        AppleMusicNews::RemotePlaylists(res) => {
            shell.settings_ui.integrations.apple.playlists_loading = false;
            match res {
                Ok(list) => shell.accounts.apple_music.cached_playlists = list,
                Err(msg) => shell.toast(msg),
            }
        }
        AppleMusicNews::RemoteTracks { collection_id, result } => {
            let am = &mut shell.settings_ui.integrations.apple;
            if am.tracks_loading.as_deref() == Some(collection_id.as_str()) {
                am.tracks_loading = None;
            }
            match result {
                Ok(tracks) => {
                    am.remote_tracks.insert(collection_id, tracks);
                }
                Err(msg) => shell.toast(msg),
            }
        }
    }
}

pub(super) fn accept_ytmusic(shell: &mut Shell, news: YouTubeMusicNews) {
    match news {
        YouTubeMusicNews::Snapshot(snap) => {
            if !snap.connected {
                shell.settings_ui.integrations.ytmusic.clear_remote();
            }
            shell.accounts.ytmusic = snap;
        }
        YouTubeMusicNews::Connecting(waiting) => {
            shell.settings_ui.integrations.ytmusic.connecting = waiting;
        }
        YouTubeMusicNews::Progress { stage, done, total, matched, unmatched } => {
            shell.accounts.ytmusic_progress = Some(super::accounts::SyncProgress { stage, done, total, matched, unmatched });
        }
        YouTubeMusicNews::Finished { ok, message } => {
            shell.accounts.ytmusic_progress = None;
            shell.settings_ui.integrations.ytmusic.last_banner = Some((ok, message.clone()));
            if !ok {
                crate::diag::log(&format!("ytmusic sync finished with error: {message}"));
            }
            shell.toast(message);
        }
        YouTubeMusicNews::RemotePlaylists(res) => {
            shell.settings_ui.integrations.ytmusic.playlists_loading = false;
            match res {
                Ok(list) => shell.accounts.ytmusic.cached_playlists = list,
                Err(msg) => shell.toast(msg),
            }
        }
        YouTubeMusicNews::RemoteTracks { collection_id, result } => {
            let ytm = &mut shell.settings_ui.integrations.ytmusic;
            if ytm.tracks_loading.as_deref() == Some(collection_id.as_str()) {
                ytm.tracks_loading = None;
            }
            match result {
                Ok(tracks) => {
                    ytm.remote_tracks.insert(collection_id, tracks);
                }
                Err(msg) => shell.toast(msg),
            }
        }
        YouTubeMusicNews::ImportingArtists(waiting) => {
            shell.settings_ui.integrations.ytmusic.importing_artists = waiting;
        }
    }
}

// what the sign-ins answered, saved into settings

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sync_cta_label_covers_all_selection_combinations() {
        assert_eq!(sync_cta_label(false, "Liked Songs", 0), "Select at least 1 item to sync");
        assert_eq!(sync_cta_label(true, "Liked Songs", 0), "Sync Liked Songs");
        assert_eq!(sync_cta_label(true, "Library Songs", 0), "Sync Library Songs");
        assert_eq!(sync_cta_label(false, "Liked Songs", 1), "Sync 1 playlist");
        assert_eq!(sync_cta_label(false, "Liked Songs", 3), "Sync 3 playlists");
        assert_eq!(sync_cta_label(true, "Liked Songs", 1), "Sync Liked Songs & 1 playlist");
        assert_eq!(sync_cta_label(true, "Liked Songs", 2), "Sync Liked Songs & 2 playlists");
        assert_eq!(sync_cta_label(true, "Library Songs", 1), "Sync Library Songs & 1 playlist");
        assert_eq!(sync_cta_label(true, "Library Songs", 4), "Sync Library Songs & 4 playlists");
    }

    #[test]
    fn sync_service_tabs_have_unique_ids_and_titles() {
        let ids: std::collections::HashSet<&str> = SyncService::ALL.iter().map(|s| s.tab_id()).collect();
        let titles: std::collections::HashSet<&str> = SyncService::ALL.iter().map(|s| s.title()).collect();
        assert_eq!(ids.len(), 3);
        assert_eq!(titles.len(), 3);
        assert_eq!(SyncService::default(), SyncService::Spotify);
    }
}
