// the cards and tiles the library is made of

use super::*;

pub(super) fn heading<'a>(words: &'static str) -> El<'a> {
    text(words, bold(18.0, text_secondary())).margin(22.0, 0.0, 10.0, 0.0)
}

pub(super) fn source_heading<'a>(glyph: &'static str, words: &'static str) -> El<'a> {
    row()
        .gap(7.0)
        .align_center()
        .margin(22.0, 0.0, 10.0, 0.0)
        .child(icon(glyph, 16.0, text_secondary()))
        .child(text(words, bold(18.0, text_secondary())))
}

// compact bento recap card: plays, minutes, top artists and small stacked covers
pub(super) fn stats_card<'a>(covers: &mut Covers<'_>, snap: &'a LibrarySnapshot, width: f32) -> El<'a> {
    let recap = &snap.recap;
    let hours = recap.minutes / 60;
    let time = if hours > 0 { format!("{hours}h {}m", recap.minutes % 60) } else { format!("{}m", recap.minutes) };
    let big = |value: String, label: &'static str| col().gap(2.0).child(text(value, bold(26.0, text_color()))).child(text(label, font(12.0, text_secondary())));
    let artists = recap.top_artists.iter().take(3).map(|a| a.name.as_str()).collect::<Vec<_>>().join(" · ");
    let mut stack = row().gap(-12.0).align_center();
    for entry in recap.top_songs.iter().take(5) {
        let art = covers.get(&entry.song.thumbnail, 52.0, 52.0);
        let tile = match art {
            Some(img) => crate::ui::image(img).size(52.0, 52.0).radius(10.0),
            None => div().size(52.0, 52.0).radius(10.0).bg(surface_hover()),
        };
        stack = stack.child(tile.stroke(2.0, surface()));
    }
    let wide = width > 680.0;
    let numbers = row().gap(28.0).child(big(recap.plays.to_string(), "plays")).child(big(time, "listened"));
    let words = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(8.0)
        .child(text(crate::i18n::tr(format!("{} so far", recap.month_label).into()), bold(12.0, text_secondary())))
        .child(numbers)
        .child_if(!artists.is_empty(), || text(crate::i18n::tr(format!("Most played: {artists}").into()), font(12.5, text_secondary()).lines(1)));
    let body = if wide { row().w_full().gap(20.0).align_center().child(words).child(stack) } else { row().w_full().child(words) };
    col().w_full().p(16.0).radius(14.0).bg(surface()).stroke(1.0, border_subtle()).child(body)
}

// compact bento shortcut cards
pub(super) fn category_cards<'a>(ui: &mut Ui, snap: &'a LibrarySnapshot, action: &mut LibraryAction) -> El<'a> {
    let artist_text = match snap.followed_artists.len() {
        0 => crate::i18n::tr_str("No artists yet").to_string(),
        1 => crate::i18n::tr_str("1 artist").to_string(),
        n => crate::i18n::tr(format!("{n} artists").into()).into_owned(),
    };
    let mut cards: Vec<(&'static str, &'static str, String, usize)> = vec![
        ("heartFilled", "Liked songs", crate::i18n::song_count(snap.liked_songs.len()), FILTER_LIKED),
        (
            "libraryFilled",
            "Playlists",
            playlist_count(snap.playlists.len() + snap.device_playlists.iter().filter(|p| p.in_my_playlists).count() + snap.saved_collections.len()),
            FILTER_PLAYLISTS,
        ),
        ("artist", "Artists", artist_text, FILTER_ARTISTS),
        ("clock", "Played lately", crate::i18n::song_count(snap.recent_songs.len()), FILTER_HISTORY),
    ];
    if !snap.device_playlists.is_empty() {
        cards.push(("phone", "From devices", playlist_count(snap.device_playlists.len()), FILTER_DEVICES));
    }
    let unseen_artists = snap.unseen_release_count();
    let mut grid = row().w_full().gap(10.0).wrap();
    for (k, (glyph, title, count, filter)) in cards.into_iter().enumerate() {
        let me = id_at("lib-cat", k);
        if ui.clicked(me) {
            *action = LibraryAction::Filter(filter);
        }
        let lit = hover(ui, me);
        let press = bounce(ui, me, 1.0, 0.97);
        let drop_here = ui.is_song_drag_active() && k == 0 && ui.pointer_in(me);
        let has_dot = filter == FILTER_ARTISTS && unseen_artists > 0;
        let icon_box = row()
            .size(36.0, 36.0)
            .radius(10.0)
            .center()
            .no_shrink()
            .bg(surface_hover())
            .child(icon(glyph, 16.0, text_color()))
            .child_if(has_dot, || {
                div()
                    .absolute(Some(-2.0), Some(-2.0), None, None)
                    .size(9.0, 9.0)
                    .radius(4.5)
                    .bg(accent())
                    .stroke(1.5, surface())
            });
        grid = grid.child(
            row()
                .id(me)
                .w(0.0)
                .grow(1.0)
                .min_w(160.0)
                .h(76.0)
                .px(14.0)
                .gap(12.0)
                .align_center()
                .radius(14.0)
                .bg(if drop_here { pill_active() } else { surface().lerp(surface_hover(), lit) })
                .stroke(if drop_here { 2.0 } else { 1.0 }, if drop_here { accent() } else { border_subtle() })
                .scale(if drop_here { 1.03 } else { press })
                .child(icon_box)
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(text(title, bold(14.5, text_color()).lines(1)))
                        .child(text(count, font(12.0, text_secondary()).lines(1))),
                ),
        );
    }
    grid
}

// unified 48px track table rows with optional album column on wide viewports and ••• menu

pub(super) fn new_tile<'a>(ui: &mut Ui) -> El<'a> {
    let me = id("lib-new");
    let lit = hover(ui, me);
    let press = bounce(ui, me, 1.0, 0.97);
    col()
        .id(me)
        .w(TILE_W)
        .no_shrink()
        .p(TILE_PAD)
        .gap(8.0)
        .radius(12.0)
        .bg(surface_hover().with_alpha(lit))
        .scale(press)
        .child(
            col()
                .size(ART_SIZE, ART_SIZE)
                .radius(ART_RADIUS)
                .center()
                .stroke(1.0, border_subtle())
                .child(row().size(40.0, 40.0).radius(20.0).center().bg(surface().lerp(surface_hover(), lit)).child(icon("plus", 16.0, text_color()))),
        )
        .child(text("New playlist", font(13.0, text_color()).lines(1)))
}

pub(super) fn liked_tile<'a>(ui: &mut Ui, covers: &mut Covers<'_>, snap: &'a LibrarySnapshot, action: &mut LibraryAction) -> El<'a> {
    let me = id("lib-liked");
    let h = hover(ui, me);
    let press = bounce(ui, me, 1.0, 0.97);
    if ui.context_clicked(me) {
        *action = LibraryAction::Menu(playlist_item(LOCAL_LIKED_ID, "Liked songs"));
    }
    if ui.clicked(me) {
        let cover = snap.liked_songs.first().map(|s| s.thumbnail.clone()).filter(|u| !u.is_empty());
        *action = LibraryAction::Open(Opened {
            id: CollectionId::Playlist(LOCAL_LIKED_ID.to_string()),
            title: "Liked songs".into(),
            cover,
        });
    }
    let art = artwork::artwork(covers, artwork::liked_art(&snap.liked_songs), Shape::Rounded(ART_RADIUS), ART_SIZE, ART_SIZE);
    col()
        .id(me)
        .w(TILE_W)
        .no_shrink()
        .p(TILE_PAD)
        .radius(12.0)
        .bg(surface_hover().with_alpha(h))
        .scale(press)
        .child(art)
        .child(
            col()
                .margin(8.0, 0.0, 0.0, 0.0)
                .min_w(0.0)
                .child(text("Liked songs", font(13.0, text_color()).lines(1)))
                .child(text(crate::i18n::song_count(snap.liked_songs.len()), font(11.5, text_secondary()).lines(1)).margin(2.0, 0.0, 0.0, 0.0)),
        )
}

// a playlist of yours as an item, which is all its sheet needs to know
pub(crate) fn playlist_item(id: &str, name: &str) -> YTItem {
    YTItem::Playlist(PlaylistItem { id: id.to_string(), title: name.to_string(), author: None, song_count_text: None, thumbnail: None })
}

// a saved external playlist or album as an item, for its context menu sheet in Library and Sidebar
pub(crate) fn saved_item(saved: &SavedCollection) -> YTItem {
    match saved.kind {
        SavedCollectionKind::Playlist => YTItem::Playlist(PlaylistItem {
            id: saved.id.clone(),
            title: saved.title.clone(),
            author: saved.subtitle.clone(),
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

pub(super) fn saved_tile<'a>(
    ui: &mut Ui,
    covers: &mut Covers<'_>,
    render: SavedTileRender<'a>,
    action: &mut LibraryAction,
) -> El<'a> {
    let SavedTileRender { spec: SavedTileSpec { saved, index, id_prefix, more_prefix }, choice, picker_here } = render;
    let me = id_at(id_prefix, index);
    let more = id_at(more_prefix, index);
    let drag_cover = match choice {
        Some(CoverChoice::Picked(path)) => Some(path.as_str()),
        _ => saved.cover.as_deref(),
    };
    ui.register_playlist_drag(me, &saved.id, &saved.title, drag_cover, true);
    let over = ui.pointer_in(me) || picker_here;
    let h = ui.anim(sub(me, 2), if over { 1.0 } else { 0.0 }, HOVER, Curve::Ease);
    let press = bounce(ui, me, 1.0, 0.97);
    let more_h = hover(ui, more);
    let more_press = bounce(ui, more, 1.06, 0.9);
    if ui.context_clicked(me) {
        *action = LibraryAction::Menu(saved_item(saved));
    }
    if ui.clicked(more) {
        *action = LibraryAction::OpenSavedPicker {
            id: saved.id.clone(),
            kind: saved.kind,
            tile_prefix: id_prefix,
            more_prefix,
            anchor_index: index,
        };
    } else if ui.clicked(me) {
        let cid = match saved.kind {
            SavedCollectionKind::Playlist => CollectionId::Playlist(saved.id.clone()),
            SavedCollectionKind::Album => CollectionId::Album(saved.id.clone()),
        };
        let cover = match choice {
            Some(CoverChoice::Picked(path)) => Some(path.clone()),
            _ => saved.cover.clone(),
        };
        *action = LibraryAction::Open(Opened { id: cid, title: saved.title.clone(), cover });
    }
    let more_btn = row()
        .id(more)
        .absolute(Some(8.0), Some(8.0), None, None)
        .size(30.0, 30.0)
        .radius(15.0)
        .center()
        .bg(Color::BLACK.with_alpha(0.56 + 0.24 * more_h))
        .stroke(0.75, border_glass())
        .opacity(if picker_here { 1.0 } else { h })
        .scale(more_press)
        .child(icon("more", 15.0, text_color()));
    let face = match choice {
        Some(CoverChoice::Generated(style)) => artwork::artwork(
            covers,
            Art::Generated { style: *style, title: &saved.title, seed: &saved.id, artwork: saved.cover.as_deref() },
            Shape::Rounded(ART_RADIUS),
            ART_SIZE,
            ART_SIZE,
        ),
        Some(CoverChoice::Picked(path)) => artwork::artwork(covers, Art::Custom(path), Shape::Rounded(ART_RADIUS), ART_SIZE, ART_SIZE),
        None => match saved.cover.as_deref().and_then(|u| covers.get(u, ART_SIZE, ART_SIZE)) {
            Some(img) => crate::ui::image(img).size(ART_SIZE, ART_SIZE).radius(ART_RADIUS),
            None => row()
                .size(ART_SIZE, ART_SIZE)
                .radius(ART_RADIUS)
                .center()
                .bg(surface())
                .stroke(1.0, border_subtle())
                .child(icon(if saved.kind == SavedCollectionKind::Album { "album" } else { "music" }, 28.0, text_secondary())),
        },
    };
    let art = div().size(ART_SIZE, ART_SIZE).no_shrink().child(face).child(more_btn);
    let label = saved
        .subtitle
        .as_deref()
        .unwrap_or(if saved.kind == SavedCollectionKind::Album { "Album" } else { "Playlist" });
    let sub_row = row()
        .gap(5.0)
        .align_center()
        .margin(2.0, 0.0, 0.0, 0.0)
        .child_if(saved.is_pinned, || icon("pin", 11.0, text_secondary()))
        .child(icon("youtubeMusic", 11.0, text_secondary()))
        .child(text(label.to_string(), font(11.5, text_secondary()).lines(1)));
    let reorder_here = ui.is_playlist_drag_active() && ui.pointer_in(me);
    let mut tile = col()
        .id(me)
        .w(TILE_W)
        .no_shrink()
        .p(TILE_PAD)
        .radius(13.0)
        .bg(if reorder_here { pill_active() } else { surface_hover().with_alpha(h * 0.92) })
        .stroke(1.0, border_glass().with_alpha(border_glass().a * (0.28 + 1.8 * h)))
        .scale(if reorder_here { 1.02 } else { press * (1.0 + 0.015 * h) })
        .offset(0.0, -3.0 * h)
        .child(art)
        .child(col().margin(8.0, 0.0, 0.0, 0.0).min_w(0.0).child(text_raw(saved.title.as_str(), bold(13.0, text_color()).lines(1))).child(sub_row));
    if h > 0.01 && !reorder_here {
        tile = tile.shadow(8.0 * h, 22.0 * h, Color::BLACK.with_alpha(0.42 * h));
    }
    if reorder_here {
        tile = tile.stroke(2.0, accent());
    }
    tile
}

pub(super) fn playlist_tile<'a>(
    ui: &mut Ui,
    covers: &mut Covers<'_>,
    args: PlaylistTileArgs<'a>,
    action: &mut LibraryAction,
) -> El<'a> {
    let PlaylistTileArgs { playlist, choice, index, picker_here } = args;
    let me = id_at("lib-playlist", index);
    let more = id_at("lib-more", index);
    let drag_cover = match choice {
        Some(CoverChoice::Picked(path)) => Some(path.as_str()),
        _ => playlist.covers.first().map(String::as_str),
    };
    ui.register_playlist_drag(me, &playlist.id, &playlist.name, drag_cover, playlist.device_id.is_none());
    // pointer_in keeps the tile lit while the cursor moves onto its corner menu button
    let over = ui.pointer_in(me) || picker_here;
    let h = ui.anim(sub(me, 2), if over { 1.0 } else { 0.0 }, HOVER, Curve::Ease);
    let press = bounce(ui, me, 1.0, 0.97);
    let more_h = hover(ui, more);
    let more_press = bounce(ui, more, 1.06, 0.9);

    if ui.context_clicked(me) {
        *action = LibraryAction::Menu(playlist_item(&playlist.id, &playlist.name));
    }
    if ui.clicked(more) {
        *action = LibraryAction::OpenPicker(playlist.id.clone());
    } else if ui.clicked(me) {
        let cover = match choice {
            Some(CoverChoice::Picked(path)) => Some(path.clone()),
            _ => playlist.covers.first().cloned(),
        };
        *action = LibraryAction::Open(Opened {
            id: CollectionId::Playlist(playlist.id.clone()),
            title: playlist.name.clone(),
            cover,
        });
    }

    let more_btn = row()
        .id(more)
        .absolute(Some(8.0), Some(8.0), None, None)
        .size(30.0, 30.0)
        .radius(15.0)
        .center()
        .bg(Color::BLACK.with_alpha(0.56 + 0.24 * more_h))
        .stroke(0.75, border_glass())
        .opacity(if picker_here { 1.0 } else { h })
        .scale(more_press)
        .child(icon("more", 15.0, text_color()));

    let art = div()
        .size(ART_SIZE, ART_SIZE)
        .no_shrink()
        .child(artwork::artwork(covers, artwork::summary_art(playlist, choice), Shape::Rounded(ART_RADIUS), ART_SIZE, ART_SIZE))
        .child(more_btn);

    let source_icon = match playlist.source {
        PlaylistSource::Spotify => Some("spotify"),
        PlaylistSource::AppleMusic => Some("appleMusic"),
        PlaylistSource::YoutubeMusic => Some("youtubeMusic"),
        PlaylistSource::Device => Some("phone"),
        PlaylistSource::Local => None,
    };
    let sub_label = if playlist.source == PlaylistSource::Local {
        crate::i18n::song_count(playlist.song_ids.len())
    } else {
        format!("{} · {}", playlist.source.label(), crate::i18n::song_count(playlist.song_ids.len()))
    };
    let sub_row = row()
        .gap(5.0)
        .align_center()
        .margin(2.0, 0.0, 0.0, 0.0)
        .child_if(playlist.is_pinned, || icon("pin", 11.0, text_secondary()))
        .child_opt(source_icon.map(|g| icon(g, 11.0, text_secondary())))
        .child(text(sub_label, font(11.5, text_secondary()).lines(1)));

    let drop_here = (ui.is_song_drag_active() || ui.is_playlist_drag_active()) && playlist.device_id.is_none() && ui.pointer_in(me);
    let mut tile = col()
        .id(me)
        .w(TILE_W)
        .no_shrink()
        .p(TILE_PAD)
        .radius(13.0)
        .bg(if drop_here { pill_active() } else { surface_hover().with_alpha(h * 0.92) })
        .stroke(1.0, border_glass().with_alpha(border_glass().a * (0.28 + 1.8 * h)))
        .scale(if drop_here { 1.03 } else { press * (1.0 + 0.015 * h) })
        .offset(0.0, -3.0 * h)
        .child(art)
        .child(col().margin(8.0, 0.0, 0.0, 0.0).min_w(0.0).child(text_raw(playlist.name.as_str(), bold(13.0, text_color()).lines(1))).child(sub_row));
    if h > 0.01 && !drop_here {
        tile = tile.shadow(8.0 * h, 22.0 * h, Color::BLACK.with_alpha(0.42 * h));
    }
    if drop_here {
        tile = tile.stroke(2.0, accent());
    }
    tile
}

pub(super) fn device_tile<'a>(ui: &mut Ui, covers: &mut Covers<'_>, playlist: &'a PlaylistSummary, choice: Option<&'a CoverChoice>, index: usize, action: &mut LibraryAction) -> El<'a> {
    let me = id_at("lib-device-playlist", index);
    if ui.context_clicked(me) {
        *action = LibraryAction::Menu(playlist_item(&playlist.id, &playlist.name));
    }
    if ui.clicked(me) {
        let cover = match choice {
            Some(CoverChoice::Picked(path)) => Some(path.clone()),
            _ => playlist.covers.first().cloned(),
        };
        *action = LibraryAction::Open(Opened {
            id: CollectionId::Playlist(playlist.id.clone()),
            title: playlist.name.clone(),
            cover,
        });
    }
    let art = artwork::artwork(covers, artwork::summary_art(playlist, choice), Shape::Rounded(ART_RADIUS), ART_SIZE, ART_SIZE);
    let detail = match playlist.device_name.as_deref() {
        Some(device) => format!("{device} · {}", crate::i18n::song_count(playlist.song_ids.len())),
        None => crate::i18n::song_count(playlist.song_ids.len()),
    };
    plain_tile(ui, me, art, &playlist.name, text(detail, font(11.5, text_secondary()).lines(1)))
}

// a playlist that went, and one click brings it back
pub(super) fn deleted_tile<'a>(ui: &mut Ui, covers: &mut Covers<'_>, playlist: &'a PlaylistSummary, choice: Option<&'a CoverChoice>, index: usize, action: &mut LibraryAction) -> El<'a> {
    let me = id_at("lib-deleted-playlist", index);
    if ui.clicked(me) {
        *action = LibraryAction::Restore(playlist.id.clone());
    }
    let lit = hover(ui, me);
    let art = artwork::artwork(covers, artwork::summary_art(playlist, choice), Shape::Rounded(ART_RADIUS), ART_SIZE, ART_SIZE).opacity(0.45 + 0.55 * lit);
    let bring_back = row().gap(5.0).align_center().child(icon("undo", 11.5, text_secondary())).child(text("Restore", font(11.5, text_secondary()).lines(1)));
    plain_tile(ui, me, art, &playlist.name, bring_back)
}

fn plain_tile<'a>(ui: &mut Ui, me: crate::ui::Id, art: El<'a>, name: &'a str, detail: El<'a>) -> El<'a> {
    let h = hover(ui, me);
    let press = bounce(ui, me, 1.0, 0.97);
    col()
        .id(me)
        .w(TILE_W)
        .no_shrink()
        .p(TILE_PAD)
        .radius(13.0)
        .bg(surface_hover().with_alpha(h * 0.92))
        .stroke(1.0, border_glass().with_alpha(border_glass().a * (0.28 + 1.8 * h)))
        .shadow(8.0 * h, 22.0 * h, Color::BLACK.with_alpha(0.42 * h))
        .scale(press * (1.0 + 0.015 * h))
        .offset(0.0, -3.0 * h)
        .child(art)
        .child(col().margin(8.0, 0.0, 0.0, 0.0).min_w(0.0).child(text_raw(name, bold(13.0, text_color()).lines(1))).child(detail.margin(2.0, 0.0, 0.0, 0.0)))
}

pub(super) fn skeleton_grid<'a>() -> El<'a> {
    let block = |w: f32, h: f32, r: f32| div().size(w, h).no_shrink().radius(r).bg(surface());
    let mut grid = row().wrap().align_start().gap(TILE_GAP).margin(22.0, 0.0, 0.0, 0.0);
    for _ in 0..6 {
        grid = grid.child(
            col()
                .w(TILE_W)
                .p(TILE_PAD)
                .gap(8.0)
                .child(block(ART_SIZE, ART_SIZE, ART_RADIUS))
                .child(block(112.0, 12.0, 6.0))
                .child(block(68.0, 10.0, 5.0)),
        );
    }
    grid
}

fn playlist_count(count: usize) -> String {
    if count == 1 {
        crate::i18n::tr_str("1 playlist").into()
    } else {
        crate::i18n::tr(format!("{count} playlists").into()).into_owned()
    }
}

pub(super) fn library_summary(snap: &LibrarySnapshot) -> String {
    let mut parts: Vec<String> = Vec::with_capacity(3);
    match snap.playlists.len() + snap.device_playlists.iter().filter(|p| p.in_my_playlists).count() + snap.saved_collections.len() {
        0 => {}
        n => parts.push(playlist_count(n)),
    }
    match snap.followed_artists.len() {
        0 => {}
        1 => parts.push(crate::i18n::tr_str("1 artist").to_string()),
        n => parts.push(crate::i18n::tr(format!("{n} artists").into()).into_owned()),
    }
    match snap.liked_songs.len() {
        0 => {}
        1 => parts.push(crate::i18n::tr_str("1 liked song").to_string()),
        n => parts.push(crate::i18n::tr(format!("{n} liked songs").into()).into_owned()),
    }
    if parts.is_empty() {
        crate::i18n::tr_str("Your playlists and liked songs").to_string()
    } else {
        parts.join(" · ")
    }
}

// a followed artist and the ids their tile goes by
pub(super) struct ArtistTile<'a> {
    pub(super) artist: &'a FollowedArtist,
    pub(super) plays: usize,
    pub(super) index: usize,
    pub(super) id_prefix: &'static str,
    pub(super) more_prefix: &'static str,
}

pub(super) fn artist_tile<'a>(ui: &mut Ui, covers: &mut Covers<'_>, tile: ArtistTile<'a>, action: &mut LibraryAction) -> El<'a> {
    let ArtistTile { artist, plays, index, id_prefix, more_prefix } = tile;
    let me = id_at(id_prefix, index);
    let more = id_at(more_prefix, index);
    let over = ui.pointer_in(me);
    let h = ui.anim(sub(me, 2), if over { 1.0 } else { 0.0 }, HOVER, Curve::Ease);
    let press = bounce(ui, me, 1.0, 0.97);
    let more_h = hover(ui, more);
    let more_press = bounce(ui, more, 1.06, 0.9);
    let item = YTItem::Artist(ArtistItem {
        id: artist.id.clone(),
        title: artist.name.clone(),
        thumbnail: artist.thumbnail.clone(),
        subtitle: artist.subscribers.clone(),
    });
    if ui.context_clicked(me) || ui.clicked(more) {
        *action = LibraryAction::Menu(item);
    } else if ui.clicked(me) {
        *action = LibraryAction::OpenArtist {
            id: artist.id.clone(),
            name: artist.name.clone(),
        };
    }
    let radius = ART_SIZE * 0.5;
    let face = match artist.thumbnail.as_deref().and_then(|u| covers.get(u, ART_SIZE, ART_SIZE)) {
        Some(img) => crate::ui::image(img).size(ART_SIZE, ART_SIZE).radius(radius).stroke(1.0, border_subtle()),
        None => row()
            .size(ART_SIZE, ART_SIZE)
            .radius(radius)
            .center()
            .bg(surface())
            .stroke(1.0, border_subtle())
            .child(icon("artist", 34.0, text_secondary())),
    };
    let more_btn = row()
        .id(more)
        .absolute(Some(6.0), Some(6.0), None, None)
        .size(28.0, 28.0)
        .radius(14.0)
        .center()
        .bg(Color::BLACK.with_alpha(0.56 + 0.24 * more_h))
        .stroke(0.75, border_glass())
        .opacity(h)
        .scale(more_press)
        .child(icon("more", 14.0, text_color()));
    let avatar = div()
        .size(ART_SIZE, ART_SIZE)
        .no_shrink()
        .child(face)
        .child(more_btn)
        .child_if(artist.has_unseen_release && artist.latest_release.is_some(), || {
            div()
                .absolute(None, Some(8.0), Some(8.0), None)
                .size(11.0, 11.0)
                .radius(5.5)
                .bg(accent())
                .stroke(2.0, panel())
        });
    let sub_text = if let Some(subs) = artist.subscribers.as_deref().filter(|s| !s.is_empty()) {
        subs.to_string()
    } else if plays > 0 {
        crate::i18n::tr(format!("{plays} plays").into()).into_owned()
    } else {
        crate::i18n::tr_str("Artist").to_string()
    };
    let sub_row = row()
        .gap(4.0)
        .align_center()
        .justify_center()
        .child_if(artist.is_pinned, || icon("pin", 10.5, accent()))
        .child(text(sub_text, font(11.5, text_secondary()).lines(1)));
    col()
        .id(me)
        .w(TILE_W)
        .no_shrink()
        .p(TILE_PAD)
        .radius(12.0)
        .align_center()
        .bg(surface_hover().with_alpha(h))
        .scale(press)
        .child(avatar)
        .child(
            col()
                .w_full()
                .align_center()
                .margin(8.0, 0.0, 2.0, 0.0)
                .gap(2.0)
                .min_w(0.0)
                .child(text_raw(artist.name.as_str(), font(13.0, text_color()).lines(1)))
                .child(sub_row),
        )
}

pub(super) fn collect_artist_releases(artists: &[FollowedArtist], limit: usize) -> Vec<(&FollowedArtist, &ArtistRelease)> {
    let mut out: Vec<(&FollowedArtist, &ArtistRelease)> = artists
        .iter()
        .filter_map(|a| a.latest_release.as_ref().map(|r| (a, r)))
        .collect();
    out.sort_by(|(aa, ra), (ab, rb)| {
        ab.has_unseen_release
            .cmp(&aa.has_unseen_release)
            .then_with(|| rb.year.unwrap_or(0).cmp(&ra.year.unwrap_or(0)))
            .then_with(|| rb.discovered_at.cmp(&ra.discovered_at))
    });
    out.truncate(limit);
    out
}

pub(super) fn release_tile<'a>(
    ui: &mut Ui,
    covers: &mut Covers<'_>,
    artist: &'a FollowedArtist,
    rel: &'a ArtistRelease,
    index: usize,
    action: &mut LibraryAction,
) -> El<'a> {
    let me = id_at("lib-ar-rel", index);
    let over = ui.pointer_in(me);
    let h = ui.anim(sub(me, 2), if over { 1.0 } else { 0.0 }, HOVER, Curve::Ease);
    let press = bounce(ui, me, 1.0, 0.97);
    let album_item = AlbumItem {
        browse_id: rel.browse_id.clone(),
        playlist_id: rel.playlist_id.clone(),
        title: rel.title.clone(),
        artists: vec![ArtistRef { name: artist.name.clone(), id: Some(artist.id.clone()) }],
        year: rel.year,
        thumbnail: rel.cover.clone().unwrap_or_default(),
        explicit: rel.explicit,
    };
    if ui.context_clicked(me) {
        *action = LibraryAction::Menu(YTItem::Album(album_item));
    } else if ui.clicked(me) {
        *action = LibraryAction::OpenArtistRelease {
            artist_id: artist.id.clone(),
            opened: Opened {
                id: CollectionId::Album(rel.browse_id.clone()),
                title: rel.title.clone(),
                cover: rel.cover.clone(),
            },
        };
    }
    let face = match rel.cover.as_deref().and_then(|u| covers.get(u, ART_SIZE, ART_SIZE)) {
        Some(img) => crate::ui::image(img).size(ART_SIZE, ART_SIZE).radius(ART_RADIUS).stroke(1.0, border_subtle()),
        None => row()
            .size(ART_SIZE, ART_SIZE)
            .radius(ART_RADIUS)
            .center()
            .bg(surface())
            .stroke(1.0, border_subtle())
            .child(icon("album", 30.0, text_secondary())),
    };
    let art = div()
        .size(ART_SIZE, ART_SIZE)
        .no_shrink()
        .child(face)
        .child_if(artist.has_unseen_release, || {
            div()
                .absolute(Some(8.0), Some(8.0), None, None)
                .size(10.0, 10.0)
                .radius(5.0)
                .bg(accent())
                .stroke(1.5, panel())
        });
    let sub_text = match rel.year {
        Some(y) => format!("{} · {y}", artist.name),
        None => artist.name.clone(),
    };
    col()
        .id(me)
        .w(TILE_W)
        .no_shrink()
        .p(TILE_PAD)
        .radius(12.0)
        .bg(surface_hover().with_alpha(h))
        .scale(press)
        .child(art)
        .child(
            col()
                .w_full()
                .margin(8.0, 0.0, 2.0, 0.0)
                .gap(2.0)
                .min_w(0.0)
                .child(text_raw(rel.title.as_str(), font(13.0, text_color()).lines(1)))
                .child(text_raw(sub_text, font(11.5, text_secondary()).lines(1))),
        )
}

pub(super) fn artists_empty_state<'a>(
    ui: &mut Ui,
    covers: &mut Covers<'_>,
    snap: &'a LibrarySnapshot,
    action: &mut LibraryAction,
) -> El<'a> {
    let mut wrap = col()
        .w_full()
        .margin(24.0, 0.0, 0.0, 0.0)
        .gap(16.0)
        .child(
            col()
                .gap(6.0)
                .child(text("No followed artists yet", bold(17.0, text_color())))
                .child(text("Follow artists to keep them here and shape your recommendations.", font(13.5, text_secondary()))),
        );
    let suggested: Vec<&natki_core::library::TopArtistEntry> = snap
        .insights
        .all_time
        .top_artists
        .iter()
        .filter(|a| a.id.as_deref().is_some_and(|id| id.starts_with("UC")))
        .take(6)
        .collect();
    if !suggested.is_empty() {
        let mut list = col().w_full().gap(6.0);
        for (i, entry) in suggested.into_iter().enumerate() {
            let Some(artist_id) = entry.id.as_deref() else { continue };
            let open_id = id_at("lib-ar-sug", i);
            let btn_id = id_at("lib-ar-sug-follow", i);
            if ui.clicked(btn_id) {
                *action = LibraryAction::ToggleFollowArtist {
                    id: artist_id.to_string(),
                    name: entry.name.clone(),
                    thumbnail: entry.cover.clone(),
                };
            } else if ui.clicked(open_id) {
                *action = LibraryAction::OpenArtist {
                    id: artist_id.to_string(),
                    name: entry.name.clone(),
                };
            }
            let lit = hover(ui, open_id);
            let b_lit = hover(ui, btn_id);
            let b_press = bounce(ui, btn_id, 1.0, 0.95);
            let avatar = match entry.cover.as_deref().and_then(|u| covers.get(u, 44.0, 44.0)) {
                Some(img) => crate::ui::image(img).size(44.0, 44.0).radius(22.0).no_shrink().stroke(1.0, border_subtle()),
                None => row().size(44.0, 44.0).radius(22.0).no_shrink().center().bg(surface_hover()).child(icon("artist", 18.0, text_secondary())),
            };
            let plays_label = crate::i18n::tr(format!("{} plays", entry.plays).into()).into_owned();
            let follow_btn = row()
                .id(btn_id)
                .h(30.0)
                .px(12.0)
                .gap(5.0)
                .radius(15.0)
                .align_center()
                .no_shrink()
                .bg(surface().lerp(surface_hover(), b_lit))
                .stroke(1.0, border_subtle())
                .scale(b_press)
                .child(icon("plus", 12.0, text_color()))
                .child(text("Follow", bold(12.0, text_color())));
            list = list.child(
                row()
                    .id(open_id)
                    .w_full()
                    .h(60.0)
                    .px(10.0)
                    .gap(12.0)
                    .radius(12.0)
                    .align_center()
                    .bg(surface().lerp(surface_hover(), lit))
                    .stroke(1.0, border_subtle())
                    .child(avatar)
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(text_raw(entry.name.as_str(), bold(13.5, text_color()).lines(1)))
                            .child(text(plays_label, font(12.0, text_secondary()).lines(1))),
                    )
                    .child(follow_btn),
            );
        }
        wrap = wrap.child(text("Suggested from your listening", bold(15.0, text_secondary())).margin(6.0, 0.0, 0.0, 0.0)).child(list);
    }
    wrap
}
