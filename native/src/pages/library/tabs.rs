// what each chip of the library shows

use super::*;

// what a tab reads while it draws
pub(super) struct TabCx<'a> {
    pub(super) snap: &'a LibrarySnapshot,
    pub(super) width: f32,
    pub(super) liked_drag: &'a Reorder,
    pub(super) offline_ids: &'a HashSet<String>,
    pub(super) offline_active: &'a HashMap<String, f32>,
    pub(super) downloading_count: usize,
    pub(super) release_check_busy: bool,
    pub(super) playback: PagePlayback<'a>,
    pub(super) animations: bool,
    // the small controls in the bar up top only take presses once they can be seen
    pub(super) interactive_compact: bool,
    pub(super) chips: Chips,
    // the bar with the filters is stuck to the top, so the page keeps this much room where it was
    pub(super) stuck_bar_h: Option<f32>,
}

// what a tab hands back besides its own rows
pub(super) struct TabOut<'a> {
    pub(super) action: LibraryAction,
    pub(super) search: Option<El<'a>>,
    pub(super) sticky_bar: Option<El<'a>>,
    pub(super) sticky_controls: Option<(El<'a>, El<'a>)>,
}

// the chips each tab offers, which depend on what the library holds
#[derive(Default)]
pub(super) struct Chips {
    pub(super) playlists: Vec<PlaylistFilter>,
    pub(super) artists: Vec<ArtistFilter>,
    pub(super) liked: Vec<LikedSongFilter>,
    pub(super) offline: Vec<OfflineSongFilter>,
}

// the play and shuffle buttons over a list of songs, and the small ones in the bar up top
struct SongControls {
    play: &'static str,
    sticky_play: &'static str,
    shuffle: &'static str,
    sticky_shuffle: &'static str,
}

const LIKED_CONTROLS: SongControls =
    SongControls { play: "lib-liked-play", sticky_play: "lib-sticky-liked-play", shuffle: "lib-liked-shuffle", sticky_shuffle: "lib-sticky-liked-shuffle" };
const OFFLINE_CONTROLS: SongControls = SongControls {
    play: "lib-offline-play",
    sticky_play: "lib-sticky-offline-play",
    shuffle: "lib-offline-shuffle",
    sticky_shuffle: "lib-sticky-offline-shuffle",
};

impl SongControls {
    fn show<'a>(&self, ui: &mut Ui, cx: &TabCx<'_>, songs: &[SongItem], visible: &[usize], out: &mut TabOut<'a>) -> (El<'a>, El<'a>) {
        let mine = cx.playback.playing_id.is_some_and(|pid| visible.iter().any(|&i| songs[i].id == pid));
        let sounding_here = mine && cx.playback.sounding;
        let shuffle_here = mine && cx.playback.shuffle;
        let shown = || visible.iter().map(|&i| songs[i].clone()).collect::<Vec<_>>();
        if !visible.is_empty() {
            if ui.clicked(id(self.play)) || ui.clicked(id(self.sticky_play)) {
                out.action = if mine { LibraryAction::TogglePlay } else { LibraryAction::Play(shown(), 0) };
            }
            if ui.clicked(id(self.shuffle)) || ui.clicked(id(self.sticky_shuffle)) {
                out.action = if mine { LibraryAction::ToggleShuffle } else { LibraryAction::Shuffle(shown()) };
            }
        }
        let label = if mine { "Play" } else { "Play all" };
        if !visible.is_empty() {
            let presses = cx.interactive_compact;
            out.sticky_controls = Some((
                play_pause_pill_interactive(ui, presses.then(|| id(self.sticky_play)), sounding_here, label, 30.0),
                shuffle_pill_interactive(ui, presses.then(|| id(self.sticky_shuffle)), shuffle_here, 30.0),
            ));
        }
        (play_pause_pill(ui, id(self.play), sounding_here, label, 34.0), shuffle_pill(ui, id(self.shuffle), shuffle_here, 34.0))
    }
}

// the bar with the filters, stuck to the top or in its place on the page
fn place_bar<'a>(page: El<'a>, bar: El<'a>, cx: &TabCx<'_>, out: &mut TabOut<'a>) -> El<'a> {
    match cx.stuck_bar_h {
        Some(h) => {
            out.sticky_bar = Some(bar);
            page.child(div().w_full().h(h).no_shrink().margin(14.0, 0.0, 0.0, 0.0))
        }
        None => page.child(div().sensor(id("lib-pl-bar-box")).w_full().margin(14.0, 0.0, 0.0, 0.0).child(bar)),
    }
}

// a chip row is only worth its room when there's something to choose from
fn chips<'a, F: Copy + PartialEq>(ui: &mut Ui, drop: &str, prefix: &'static str, offered: &[F], on: F, label: impl Fn(F) -> &'static str) -> Option<El<'a>> {
    let labels: Vec<&'static str> = offered.iter().map(|&o| label(o)).collect();
    let active = offered.iter().position(|&o| o == on);
    (labels.len() > 1).then(|| filter_bar::filter_chips(ui, id(drop), prefix, &labels, active))
}

fn bar<'a>(search: El<'a>, chips: Option<El<'a>>, count: Option<El<'a>>) -> El<'a> {
    row().w_full().wrap().align_center().gap(8.0).child(search).child_opt(chips).child(div().grow(1.0)).child_opt(count)
}

// one block of tiles, by where each one sits in the library
#[derive(Default)]
struct TileGroup {
    heading: Option<(&'static str, &'static str)>,
    liked: bool,
    new: bool,
    playlists: Vec<usize>,
    devices: Vec<usize>,
    saved: Vec<usize>,
}

impl TileGroup {
    fn is_empty(&self) -> bool {
        !self.liked && !self.new && self.playlists.is_empty() && self.devices.is_empty() && self.saved.is_empty()
    }
}

impl LibraryPage {
    pub(super) fn all_tab<'a>(&'a self, ui: &mut Ui, covers: &mut Covers<'_>, cx: &TabCx<'a>, mut page: El<'a>, out: &mut TabOut<'a>) -> El<'a> {
        let &TabCx { snap, width, .. } = cx;
        page = page.child(stats_card(covers, snap, width).margin(18.0, 0.0, 0.0, 0.0));
        page = page.child(category_cards(ui, snap, &mut out.action).margin(12.0, 0.0, 0.0, 0.0));
        let pinned: Vec<(usize, &PlaylistSummary)> = snap.playlists.iter().enumerate().filter(|(_, p)| p.is_pinned).collect();
        let pinned_saved: Vec<(usize, &SavedCollection)> = snap.saved_collections.iter().enumerate().filter(|(_, c)| c.is_pinned).collect();
        if !pinned.is_empty() || !pinned_saved.is_empty() {
            let mut tiles = row().wrap().align_start().gap(TILE_GAP);
            for (i, p) in pinned.into_iter().take(12) {
                tiles = tiles.child(self.tile(ui, covers, p, i, &mut out.action));
            }
            for (i, saved) in pinned_saved.into_iter().take(12) {
                tiles = tiles.child(self.saved_tile(ui, covers, SavedTileSpec { saved, index: i, id_prefix: "lib-saved-pin", more_prefix: "lib-saved-pin-more" }, &mut out.action));
            }
            page = page.child(heading("Pinned")).child(tiles);
        }
        if !snap.followed_artists.is_empty() {
            let play_counts = artist_play_counts(snap);
            let see_all_id = id("lib-following-see-all");
            if ui.clicked(see_all_id) {
                out.action = LibraryAction::Filter(FILTER_ARTISTS);
            }
            let sa_lit = hover(ui, see_all_id);
            let section_head = row()
                .w_full()
                .align_center()
                .justify_between()
                .margin(22.0, 0.0, 10.0, 0.0)
                .child(text("Following", bold(18.0, text_secondary())))
                .child_if(snap.followed_artists.len() > 12, || {
                    row()
                        .id(see_all_id)
                        .h(26.0)
                        .px(10.0)
                        .radius(13.0)
                        .center()
                        .bg(surface().lerp(surface_hover(), sa_lit))
                        .stroke(1.0, border_subtle())
                        .child(text("See all", font(11.5, text_secondary().lerp(text_color(), sa_lit))))
                });
            let mut tiles = row().wrap().align_start().gap(TILE_GAP);
            for (i, artist) in snap.followed_artists.iter().take(12).enumerate() {
                let plays = play_counts.get(&artist.id).copied().or_else(|| play_counts.get(&artist.name.to_lowercase()).copied()).unwrap_or(0);
                tiles = tiles.child(artist_tile(ui, covers, ArtistTile { artist, plays, index: i, id_prefix: "lib-follow-all", more_prefix: "lib-follow-all-more" }, &mut out.action));
            }
            page = page.child(section_head).child(tiles);
        }
        let unpinned_saved: Vec<(usize, &SavedCollection)> = snap.saved_collections.iter().enumerate().filter(|(_, c)| !c.is_pinned).collect();
        if !unpinned_saved.is_empty() {
            let mut tiles = row().wrap().align_start().gap(TILE_GAP);
            for (i, saved) in unpinned_saved {
                tiles = tiles.child(self.saved_tile(ui, covers, SavedTileSpec { saved, index: i, id_prefix: "lib-saved-all", more_prefix: "lib-saved-all-more" }, &mut out.action));
            }
            page = page.child(heading("Saved")).child(tiles);
        }
        if !snap.recent_songs.is_empty() {
            let recent_idx: Vec<usize> = (0..snap.recent_songs.len().min(8)).collect();
            page = page.child(heading("Played lately")).child(song_list_indexed(ui, covers, &snap.recent_songs, &recent_idx, SongListOpts { max: 8, width, key: "lib-recent", more_key: "lib-recent-more", smart_ids: None }, &mut out.action));
        }
        page
    }

    pub(super) fn playlists_tab<'a>(&'a self, ui: &mut Ui, covers: &mut Covers<'_>, cx: &TabCx<'a>, mut page: El<'a>, out: &mut TabOut<'a>) -> El<'a> {
        let &TabCx { snap, .. } = cx;
        let tools = &self.playlists;
        let query_folded = fold_phrase(&tools.query);
        let (pl_indices, dev_indices, saved_indices) = filter_and_sort_playlists(
            &snap.playlists,
            &snap.device_playlists,
            &snap.saved_collections,
            &query_folded,
            tools.filter,
            tools.sort.by,
            tools.sort.desc,
        );
        let total = match tools.filter {
            PlaylistFilter::Devices => snap.device_playlists.len(),
            _ => snap.playlists.len() + snap.device_playlists.iter().filter(|p| p.in_my_playlists).count() + snap.saved_collections.len(),
        };
        let shown = pl_indices.len() + dev_indices.len() + saved_indices.len();
        if let Some(search) = out.search.take() {
            let chips = chips(ui, "lib-pl-filter-drop", "lib-pl-filter", &cx.chips.playlists, tools.filter, PlaylistFilter::label);
            let count = filter_bar::count_badge(ui, id("lib-pl-count"), shown, total);
            let sort_pill = tools.sort.pill(ui, id("lib-pl-sort"), tools.sort.by.label());
            page = place_bar(page, bar(search, chips, count).child(sort_pill), cx, out);
        }

        let everything = tools.filter == PlaylistFilter::All;
        let show_liked = everything && query_folded.is_empty();
        let show_new = matches!(tools.filter, PlaylistFilter::All | PlaylistFilter::Local) && query_folded.is_empty();
        if show_liked {
            page = page.child(heading("Smart playlists")).child(smart_playlists(ui, &mut out.action));
        }

        // everything together goes under a heading per source, and one source on its own goes in one block
        let from = |source: PlaylistSource| pl_indices.iter().copied().filter(|&i| snap.playlists[i].source == source).collect::<Vec<_>>();
        let saved = |kind: SavedCollectionKind| saved_indices.iter().copied().filter(|&i| snap.saved_collections[i].kind == kind).collect::<Vec<_>>();
        let groups = if everything {
            vec![
                TileGroup { heading: Some(("music", "Local")), liked: show_liked, new: show_new, playlists: from(PlaylistSource::Local), ..TileGroup::default() },
                TileGroup {
                    heading: Some(("youtubeMusic", "YouTube Music")),
                    playlists: from(PlaylistSource::YoutubeMusic),
                    saved: saved(SavedCollectionKind::Playlist),
                    ..TileGroup::default()
                },
                TileGroup { heading: Some(("spotify", "Spotify")), playlists: from(PlaylistSource::Spotify), ..TileGroup::default() },
                TileGroup { heading: Some(("appleMusic", "Apple Music")), playlists: from(PlaylistSource::AppleMusic), ..TileGroup::default() },
                TileGroup { heading: Some(("phone", "From devices")), devices: dev_indices, ..TileGroup::default() },
            ]
        } else {
            vec![TileGroup { new: show_new, playlists: pl_indices, devices: dev_indices, saved: saved_indices.clone(), ..TileGroup::default() }]
        };
        let groups: Vec<TileGroup> = groups.into_iter().filter(|g| !g.is_empty()).collect();
        let many = groups.len() >= 2;
        let mut any = false;
        for group in groups {
            let heading = group.heading.filter(|_| many);
            page = page.child_opt(heading.map(|(glyph, words)| source_heading(glyph, words))).child(self.tiles(ui, covers, snap, group, &mut out.action).margin(if heading.is_none() && !any { 16.0 } else { 0.0 }, 0.0, 0.0, 0.0));
            any = true;
        }
        if everything {
            let albums = TileGroup { saved: saved(SavedCollectionKind::Album), ..TileGroup::default() };
            if !albums.is_empty() {
                page = page.child_opt(any.then(|| source_heading("album", "Albums"))).child(self.tiles(ui, covers, snap, albums, &mut out.action).margin(if any { 0.0 } else { 16.0 }, 0.0, 0.0, 0.0));
                any = true;
            }
        }
        if everything && query_folded.is_empty() && !snap.deleted_playlists.is_empty() {
            let mut tiles = row().wrap().align_start().gap(TILE_GAP);
            for (i, playlist) in snap.deleted_playlists.iter().enumerate() {
                let choice = self.deleted_choices.get(i).and_then(Option::as_ref);
                tiles = tiles.child(deleted_tile(ui, covers, playlist, choice, i, &mut out.action));
            }
            page = page.child(source_heading("trash", "Deleted in the last 30 days")).child(tiles);
        }
        if !any && saved_indices_empty_check(&snap.saved_collections, &query_folded, tools.filter) {
            page = page.child(filter_bar::no_matches(ui, id("lib-pl-empty-reset"), "No playlists match your filter.").margin(20.0, 0.0, 0.0, 4.0));
        }
        page
    }

    fn tiles<'a>(&'a self, ui: &mut Ui, covers: &mut Covers<'_>, snap: &'a LibrarySnapshot, group: TileGroup, action: &mut LibraryAction) -> El<'a> {
        let mut tiles = row().wrap().align_start().gap(TILE_GAP);
        if group.liked {
            tiles = tiles.child(liked_tile(ui, covers, snap, action));
        }
        if group.new {
            tiles = tiles.child(new_tile(ui));
        }
        for i in group.playlists {
            tiles = tiles.child(self.tile(ui, covers, &snap.playlists[i], i, action));
        }
        for i in group.devices {
            let choice = self.device_choices.get(i).and_then(Option::as_ref);
            tiles = tiles.child(device_tile(ui, covers, &snap.device_playlists[i], choice, i, action));
        }
        for i in group.saved {
            tiles = tiles.child(self.saved_tile(ui, covers, SavedTileSpec { saved: &snap.saved_collections[i], index: i, id_prefix: "lib-saved", more_prefix: "lib-saved-more" }, action));
        }
        tiles
    }

    pub(super) fn artists_tab<'a>(&'a self, ui: &mut Ui, covers: &mut Covers<'_>, cx: &TabCx<'a>, mut page: El<'a>, out: &mut TabOut<'a>) -> El<'a> {
        let &TabCx { snap, release_check_busy, .. } = cx;
        let tools = &self.artists;
        if snap.followed_artists.is_empty() {
            return page.child(artists_empty_state(ui, covers, snap, &mut out.action));
        }
        let query_folded = fold_phrase(&tools.query);
        let play_counts = artist_play_counts(snap);
        let artist_indices = filter_and_sort_artists(
            &snap.followed_artists,
            &play_counts,
            &query_folded,
            tools.filter,
            tools.sort.by,
            tools.sort.desc,
        );
        if let Some(search) = out.search.take() {
            let chips = chips(ui, "lib-ar-filter-drop", "lib-ar-filter", &cx.chips.artists, tools.filter, ArtistFilter::label);
            let count = filter_bar::count_badge(ui, id("lib-ar-count"), artist_indices.len(), snap.followed_artists.len());
            let sort_pill = tools.sort.pill(ui, id("lib-ar-sort"), tools.sort.by.label());
            let check_id = id("lib-ar-check");
            let check_lit = hover(ui, check_id);
            let check_t = ui.active_t(check_id, release_check_busy);
            let check_press = bounce(ui, check_id, 1.0, 0.95);
            let check_pill = row()
                .id(check_id)
                .h(32.0)
                .px(12.0)
                .gap(6.0)
                .radius(16.0)
                .align_center()
                .no_shrink()
                .bg(surface().lerp(surface_hover(), check_lit).lerp(pill_active(), check_t))
                .stroke(1.0, border_subtle())
                .scale(check_press)
                .child(icon("update", 12.5, text_color().lerp(accent(), check_t)))
                .child(text(if release_check_busy { "Checking..." } else { "Check releases" }, font(12.5, text_color()).lines(1)));
            page = place_bar(page, bar(search, chips, count).child(check_pill).child(sort_pill), cx, out);
        }
        if artist_indices.is_empty() {
            page = page.child(filter_bar::no_matches(ui, id("lib-ar-empty-reset"), "No artists match your filter.").margin(20.0, 0.0, 0.0, 4.0));
        } else {
            if query_folded.is_empty() && tools.filter == ArtistFilter::All {
                let releases = collect_artist_releases(&snap.followed_artists, 12);
                if !releases.is_empty() {
                    let unseen_total = snap.unseen_release_count();
                    let mark_id = id("lib-ar-mark-read");
                    let mark_lit = hover(ui, mark_id);
                    let rel_header = row()
                        .w_full()
                        .align_center()
                        .justify_between()
                        .margin(20.0, 0.0, 10.0, 0.0)
                        .child(
                            row()
                                .gap(8.0)
                                .align_center()
                                .child(text("New releases", bold(18.0, text_secondary())))
                                .child_if(unseen_total > 0, || {
                                    row()
                                        .h(20.0)
                                        .px(7.0)
                                        .radius(10.0)
                                        .center()
                                        .bg(accent())
                                        .child(text_raw(unseen_total.to_string(), bold(10.5, crate::theme::accent_ink())))
                                }),
                        )
                        .child_if(unseen_total > 0, || {
                            row()
                                .id(mark_id)
                                .h(26.0)
                                .px(10.0)
                                .radius(13.0)
                                .center()
                                .bg(surface().lerp(surface_hover(), mark_lit))
                                .stroke(1.0, border_subtle())
                                .child(text("Mark all read", font(11.5, text_secondary().lerp(text_color(), mark_lit))))
                        });
                    let mut rel_tiles = row().wrap().align_start().gap(TILE_GAP);
                    for (k, (artist, rel)) in releases.into_iter().enumerate() {
                        rel_tiles = rel_tiles.child(release_tile(ui, covers, artist, rel, k, &mut out.action));
                    }
                    page = page.child(rel_header).child(rel_tiles).child(heading("Following"));
                }
            }
            let mut tiles = row().wrap().align_start().gap(TILE_GAP).margin(if query_folded.is_empty() && tools.filter == ArtistFilter::All && snap.followed_artists.iter().any(|a| a.latest_release.is_some()) { 0.0 } else { 16.0 }, 0.0, 0.0, 0.0);
            for i in artist_indices {
                let artist = &snap.followed_artists[i];
                let plays = play_counts.get(&artist.id).copied().or_else(|| play_counts.get(&artist.name.to_lowercase()).copied()).unwrap_or(0);
                tiles = tiles.child(artist_tile(ui, covers, ArtistTile { artist, plays, index: i, id_prefix: "lib-ar", more_prefix: "lib-ar-more" }, &mut out.action));
            }
            page = page.child(tiles);
        }
        page
    }

    pub(super) fn liked_tab<'a>(&'a self, ui: &mut Ui, covers: &mut Covers<'_>, cx: &TabCx<'a>, mut page: El<'a>, out: &mut TabOut<'a>) -> El<'a> {
        let &TabCx { snap, width, offline_ids, offline_active, animations, liked_drag, .. } = cx;
        let tools = &self.liked;
        let query_folded = fold_phrase(&tools.query);
        let liked_filtered = !tools.is_default();
        let visible_liked_idx = filter_and_sort_liked(&snap.liked_songs, &query_folded, tools.filter, tools.sort.by, tools.sort.desc, offline_ids);
        let (play, shuffle) = LIKED_CONTROLS.show(ui, cx, &snap.liked_songs, &visible_liked_idx, out);
        let downloadable = snap.liked_songs.iter().filter(|s| s.source.is_none()).count();
        let done = snap.liked_songs.iter().filter(|s| offline_ids.contains(&s.id)).count();
        let active = snap.liked_songs.iter().filter(|s| offline_active.contains_key(&s.id)).count();
        let all_done = downloadable > 0 && done >= downloadable;
        if ui.clicked(id("lib-liked-download")) && downloadable > 0 {
            if active > 0 {
                out.action = LibraryAction::CancelDownloads;
            } else if !all_done {
                out.action = LibraryAction::DownloadSongs(snap.liked_songs.clone());
            }
        }
        let dl_id = id("lib-liked-download");
        let dl_lit = hover(ui, dl_id);
        let dl_press = bounce(ui, dl_id, 1.0, 0.94);
        let (dl_icon, dl_label) = if active > 0 {
            ("close", crate::i18n::tr(format!("Downloading ({done}/{downloadable})").into()).into_owned())
        } else if all_done {
            ("check", crate::i18n::tr_str("Downloaded").to_string())
        } else {
            ("download", crate::i18n::tr_str("Download all").to_string())
        };
        let dl_on_t = ui.active_t(dl_id, all_done || active > 0);
        let dl_liked = row()
            .id(dl_id)
            .h(34.0)
            .px(14.0)
            .gap(6.0)
            .radius(17.0)
            .align_center()
            .bg(surface().lerp(surface_hover(), dl_lit).lerp(pill_active(), dl_on_t))
            .stroke(1.0, border_subtle())
            .scale(dl_press)
            .child(icon(dl_icon, 12.0, text_color().lerp(accent(), dl_on_t)))
            .child(text(dl_label, bold(13.0, text_color())));
        let controls = row()
            .self_start()
            .gap(8.0)
            .align_center()
            .margin(18.0, 0.0, 12.0, 0.0)
            .child(play)
            .child(shuffle)
            .child_if(downloadable > 0, || dl_liked);
        page = page.child_if(!snap.liked_songs.is_empty(), || controls);
        if let Some(search) = out.search.take() {
            let chips = chips(ui, "lib-liked-filter-drop", "lib-liked-filter-chip", &cx.chips.liked, tools.filter, LikedSongFilter::label);
            let count = filter_bar::count_badge(ui, id("lib-liked-count"), visible_liked_idx.len(), snap.liked_songs.len());
            let sort_pill = tools.sort.pill(ui, id("lib-liked-sort"), tools.sort.by.label());
            page = page.child(bar(search, chips, count).margin(0.0, 0.0, 10.0, 0.0).child(sort_pill));
        }
        if !liked_filtered {
            page = page.child(liked_song_list(ui, covers, &snap.liked_songs, LikedListOpts { max: LIKED_MAX, width, drag: liked_drag, animations }, &mut out.action));
        } else if visible_liked_idx.is_empty() {
            page = page.child(filter_bar::no_matches(ui, id("lib-liked-empty-reset"), "No songs match your filter.").margin(14.0, 0.0, 0.0, 4.0));
        } else {
            page = page.child(song_list_indexed(ui, covers, &snap.liked_songs, &visible_liked_idx, SongListOpts { max: LIKED_MAX, width, key: "lib-liked-filtered", more_key: "lib-liked-fmore", smart_ids: Some(&self.smart_offline_ids) }, &mut out.action));
        }
        if snap.liked_songs.is_empty() {
            page = page.child(text("Songs you like show up here.", font(14.0, text_tertiary())).margin(18.0, 0.0, 0.0, 4.0));
        }
        page
    }

    pub(super) fn downloads_tab<'a>(&'a self, ui: &mut Ui, covers: &mut Covers<'_>, cx: &TabCx<'a>, mut page: El<'a>, out: &mut TabOut<'a>) -> El<'a> {
        let &TabCx { width, downloading_count, .. } = cx;
        let tools = &self.offline;
        let query_folded = fold_phrase(&tools.query);
        let visible_off_idx = filter_and_sort_offline(&self.offline_songs, &self.smart_offline_ids, &query_folded, tools.filter, tools.sort.by, tools.sort.desc);
        let (play, shuffle) = OFFLINE_CONTROLS.show(ui, cx, &self.offline_songs, &visible_off_idx, out);
        if ui.clicked(id("lib-offline-cancel")) && downloading_count > 0 {
            out.action = LibraryAction::CancelDownloads;
        }
        let cancel_id = id("lib-offline-cancel");
        let cancel_lit = hover(ui, cancel_id);
        let cancel_press = bounce(ui, cancel_id, 1.0, 0.94);
        let cancel = row()
            .id(cancel_id)
            .h(34.0)
            .px(14.0)
            .gap(6.0)
            .radius(17.0)
            .align_center()
            .bg(pill_active().lerp(surface_hover(), cancel_lit))
            .stroke(1.0, border_subtle())
            .scale(cancel_press)
            .child(icon("close", 12.0, accent()))
            .child(text(crate::i18n::tr(format!("Downloading ({downloading_count}) · Cancel").into()).into_owned(), bold(13.0, text_color())));
        let has_controls = !self.offline_songs.is_empty() || downloading_count > 0;
        let controls = row()
            .self_start()
            .gap(8.0)
            .align_center()
            .margin(18.0, 0.0, 12.0, 0.0)
            .child_if(!visible_off_idx.is_empty(), || play)
            .child_if(!visible_off_idx.is_empty(), || shuffle)
            .child_if(downloading_count > 0, || cancel);
        page = page.child_if(has_controls, || controls);
        if let Some(search) = out.search.take() {
            let chips = chips(ui, "lib-off-filter-drop", "lib-off-filter-chip", &cx.chips.offline, tools.filter, OfflineSongFilter::label);
            let count = filter_bar::count_badge(ui, id("lib-off-count"), visible_off_idx.len(), self.offline_songs.len());
            let sort_pill = tools.sort.pill(ui, id("lib-off-sort"), offline_sort_label(tools.sort.by));
            page = page.child(bar(search, chips, count).margin(0.0, 0.0, 10.0, 0.0).child(sort_pill));
        }
        if !self.offline_songs.is_empty() && visible_off_idx.is_empty() {
            page = page.child(filter_bar::no_matches(ui, id("lib-off-empty-reset"), "No songs match your filter.").margin(14.0, 0.0, 0.0, 4.0));
        } else {
            page = page.child(song_list_indexed(ui, covers, &self.offline_songs, &visible_off_idx, SongListOpts { max: 1000, width, key: "lib-offline-row", more_key: "lib-offline-more", smart_ids: Some(&self.smart_offline_ids) }, &mut out.action));
        }
        if self.offline_songs.is_empty() && downloading_count == 0 {
            page = page.child(text("Downloaded songs show up here for offline playback. Click the download button on the player bar or any song menu.", font(14.0, text_tertiary())).margin(18.0, 0.0, 0.0, 4.0));
        }
        page
    }

    pub(super) fn history_tab<'a>(&'a self, ui: &mut Ui, covers: &mut Covers<'_>, cx: &TabCx<'a>, mut page: El<'a>, out: &mut TabOut<'a>) -> El<'a> {
        let &TabCx { snap, width, .. } = cx;
        let query_folded = fold_phrase(&self.history_query);
        let visible_hist_idx: Vec<usize> = snap
            .recent_songs
            .iter()
            .enumerate()
            .filter(|(_, s)| filter_bar::song_matches_query(s, &query_folded))
            .map(|(i, _)| i)
            .collect();
        if let Some(search) = out.search.take() {
            let count = filter_bar::count_badge(ui, id("lib-hist-count"), visible_hist_idx.len(), snap.recent_songs.len());
            page = page.child(
                row()
                    .w_full()
                    .align_center()
                    .gap(8.0)
                    .margin(16.0, 0.0, 10.0, 0.0)
                    .child(search)
                    .child(div().grow(1.0))
                    .child_opt(count),
            );
        }
        if !snap.recent_songs.is_empty() && visible_hist_idx.is_empty() {
            page = page.child(text("No songs match your filter.", font(14.0, text_tertiary())).margin(14.0, 0.0, 0.0, 4.0));
        } else {
            page = page.child(song_list_indexed(ui, covers, &snap.recent_songs, &visible_hist_idx, SongListOpts { max: 200, width, key: "lib-history", more_key: "lib-history-more", smart_ids: None }, &mut out.action).margin(if query_folded.is_empty() && snap.recent_songs.len() <= 1 { 18.0 } else { 0.0 }, 0.0, 0.0, 0.0));
        }
        if snap.recent_songs.is_empty() {
            page = page.child(text("What you play shows up here.", font(14.0, text_tertiary())).margin(18.0, 0.0, 0.0, 4.0));
        }
        page
    }

    pub(super) fn devices_tab<'a>(&'a self, ui: &mut Ui, covers: &mut Covers<'_>, cx: &TabCx<'a>, mut page: El<'a>, out: &mut TabOut<'a>) -> El<'a> {
        let &TabCx { snap, .. } = cx;
        let mut remote = row().wrap().align_start().gap(TILE_GAP).margin(18.0, 0.0, 0.0, 0.0);
        for (i, playlist) in snap.device_playlists.iter().enumerate() {
            let choice = self.device_choices.get(i).and_then(Option::as_ref);
            remote = remote.child(device_tile(ui, covers, playlist, choice, i, &mut out.action));
        }
        page = page.child(remote);
        if snap.device_playlists.is_empty() {
            page = page.child(text("Pair your phone in Settings, Device integration, and its playlists show up here.", font(14.0, text_tertiary())).margin(18.0, 0.0, 0.0, 4.0));
        }
        page
    }
}

pub(super) fn offline_sort_label(sort: SongSort) -> &'static str {
    sort.label_with_default("Recent")
}

fn smart_playlists<'a>(ui: &mut Ui, action: &mut LibraryAction) -> El<'a> {
    let mut smart_row = row().wrap().align_start().gap(10.0);
    for (idx, kind) in natki_core::library::SmartPlaylistKind::ALL.into_iter().enumerate() {
        let me = id_at("lib-smart-pl", idx);
        let h = hover(ui, me);
        let press = bounce(ui, me, 1.0, 0.97);
        if ui.clicked(me) {
            *action = LibraryAction::Open(Opened {
                id: CollectionId::Playlist(kind.id().to_string()),
                title: crate::i18n::tr_str(kind.title()).to_string(),
                cover: None,
            });
        }
        smart_row = smart_row.child(
            row()
                .id(me)
                .w(228.0)
                .h(64.0)
                .no_shrink()
                .px(12.0)
                .gap(10.0)
                .radius(14.0)
                .align_center()
                .bg(surface().lerp(surface_hover(), h))
                .stroke(1.0, border_subtle().lerp(border_glass(), h))
                .shadow(8.0 * h, 20.0 * h, Color::BLACK.with_alpha(0.38 * h))
                .scale(press)
                .offset(0.0, -2.5 * h)
                .child(
                    row()
                        .size(36.0, 36.0)
                        .radius(10.0)
                        .center()
                        .no_shrink()
                        .bg(surface_hover().lerp(accent().with_alpha(0.18), h))
                        .child(icon(kind.icon(), 16.0, text_color().lerp(accent(), h))),
                )
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            row()
                                .gap(6.0)
                                .align_center()
                                .min_w(0.0)
                                .child(text(kind.title(), bold(12.5, text_color()).lines(1)).min_w(0.0))
                                .child(text_raw(crate::i18n::tr_str("Auto").to_uppercase(), mono(8.5, accent().with_alpha(0.85)).lines(1)).no_shrink()),
                        )
                        .child(text(kind.subtitle(), font(10.5, text_secondary()).lines(1))),
                ),
        );
    }
    smart_row
}
