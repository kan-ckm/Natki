// the media servers tab, one connected server at a time with a search over it

use super::*;
use crate::widgets::{text_field, TextFieldOpts};

impl LibraryPage {
    pub(super) fn servers_tab<'a>(&'a self, ui: &mut Ui, covers: &mut Covers<'_>, cx: &TabCx<'a>, mut page: El<'a>, out: &mut TabOut<'a>) -> El<'a> {
        let &TabCx { width, .. } = cx;
        let mut next_browse: Option<(String, String)> = None;
        let enabled_accounts: Vec<&RemoteAccountSummary> =
            self.remote_accounts.iter().filter(|a| a.account.enabled).collect();
        if enabled_accounts.is_empty() {
            let add_id = id("lib-srv-add");
            if ui.clicked(add_id) {
                out.action = LibraryAction::OpenMediaServers;
            }
            let ah = hover(ui, add_id);
            let ap = bounce(ui, add_id, 1.0, 0.95);
            page = page.child(
                col()
                    .w_full()
                    .pad(28.0, 22.0, 28.0, 22.0)
                    .gap(10.0)
                    .margin(18.0, 0.0, 0.0, 0.0)
                    .radius(16.0)
                    .bg(surface())
                    .stroke(1.0, border_subtle())
                    .align_center()
                    .child(icon("link", 24.0, text_tertiary()))
                    .child(text("No media servers connected", bold(15.0, text_color())))
                    .child(text("Connect OpenSubsonic, Jellyfin, Emby, WebDAV, Plex, DLNA, or Radio & Podcasts in Settings.", font(12.5, text_secondary())))
                    .child(
                        row()
                            .id(add_id)
                            .h(34.0)
                            .px(16.0)
                            .radius(999.0)
                            .center()
                            .bg(accent().with_alpha(0.92 + 0.08 * ah))
                            .scale(ap)
                            .child(text("Add media server", bold(12.5, accent_ink()).lines(1))),
                    ),
            );
        } else {
            let active_id = self
                .remote_active
                .clone()
                .or_else(|| enabled_accounts.first().map(|a| a.account.id.clone()))
                .unwrap_or_default();
            let active_drop_id = enabled_accounts
                .iter()
                .position(|a| a.account.id == active_id)
                .map(|i| id_at("lib-srv-tab", i));
            let srv_drop = droplet(ui, id("lib-srv-drop"), active_drop_id, None, DropletStyle::pill(999.0));
            let mut switcher = row().gap(6.0).wrap().align_center().child(srv_drop.layer);
            for (i, acc) in enabled_accounts.iter().enumerate() {
                let tid = id_at("lib-srv-tab", i);
                let is_act = acc.account.id == active_id;
                if ui.clicked(tid) && !is_act {
                    next_browse = Some((acc.account.id.clone(), String::new()));
                }
                let act_t = ui.active_t(tid, is_act);
                let th = hover(ui, tid);
                let bg = if is_act && !srv_drop.active_drawn {
                    pill_active()
                } else if is_act {
                    Color::TRANSPARENT
                } else {
                    surface_hover().with_alpha(0.5 + 0.4 * th)
                };
                switcher = switcher.child(
                    row()
                        .id(tid)
                        .h(30.0)
                        .px(12.0)
                        .gap(6.0)
                        .radius(999.0)
                        .align_center()
                        .bg(bg)
                        .child(icon("link", 12.0, text_secondary().lerp(text_color(), act_t)))
                        .child(text_raw(acc.account.name.clone(), bold(12.0, text_secondary().lerp(text_color(), act_t.max(th * 0.6))).lines(1))),
                );
            }
            let cfg_id = id("lib-srv-settings");
            if ui.clicked(cfg_id) {
                out.action = LibraryAction::OpenMediaServers;
            }
            let cfgh = hover(ui, cfg_id);
            let ref_id = id("lib-srv-refresh");
            let refh = hover(ui, ref_id);
            if ui.clicked(ref_id) {
                next_browse = Some((active_id.clone(), self.remote_query.clone()));
            }
            let search_q_clone = self.remote_query.clone();
            let search_box = row()
                .grow(1.0)
                .min_w(160.0)
                .max_w(320.0)
                .child({
                    let mut buf = {
                        let mem = ui.memory::<String>(id("lib-srv-query-buf"));
                        if mem.is_empty() && !search_q_clone.is_empty() {
                            *mem = search_q_clone.clone();
                        }
                        mem.clone()
                    };
                    let (el, edited, submitted) = text_field(
                        ui,
                        id("lib-srv-search"),
                        &mut buf,
                        TextFieldOpts {
                            placeholder: "Search server library",
                            max_len: 80,
                            icon: Some("search"),
                            height: 34.0,
                            radius: 17.0,
                            font_size: 12.5,
                            ..TextFieldOpts::default()
                        },
                    );
                    if edited {
                        *ui.memory::<String>(id("lib-srv-query-buf")) = buf.clone();
                    }
                    if submitted {
                        next_browse = Some((active_id.clone(), buf));
                    }
                    el
                });
            page = page.child(
                row()
                    .w_full()
                    .wrap()
                    .align_center()
                    .justify_between()
                    .gap(10.0)
                    .margin(16.0, 0.0, 12.0, 0.0)
                    .child(switcher)
                    .child(
                        row()
                            .gap(6.0)
                            .align_center()
                            .child(search_box)
                            .child(
                                row()
                                    .id(ref_id)
                                    .h(34.0)
                                    .px(12.0)
                                    .radius(17.0)
                                    .center()
                                    .bg(surface().lerp(surface_hover(), refh))
                                    .stroke(1.0, border_subtle())
                                    .child(text(if self.remote_loading { "Loading..." } else { "Refresh" }, bold(12.0, text_color()).lines(1))),
                            )
                            .child(
                                row()
                                    .id(cfg_id)
                                    .size(34.0, 34.0)
                                    .radius(17.0)
                                    .center()
                                    .bg(surface().lerp(surface_hover(), cfgh))
                                    .stroke(1.0, border_subtle())
                                    .child(icon("settings", 14.0, text_secondary().lerp(text_color(), cfgh))),
                            ),
                    ),
            );
            if let Some(next_req) = next_browse {
                out.action = LibraryAction::BrowseRemote { account_id: next_req.0, query: next_req.1 };
            }
            match &self.remote_data {
                None if self.remote_loading => {
                    page = page.child(text("Loading server library…", font(13.5, text_tertiary())).margin(12.0, 0.0, 0.0, 4.0));
                }
                None => {
                    page = page.child(text("Choose a server or click Refresh to browse.", font(13.5, text_tertiary())).margin(12.0, 0.0, 0.0, 4.0));
                }
                Some(Err(err)) => {
                    page = page.child(text_raw(err.clone(), font(13.5, text_secondary())).margin(12.0, 0.0, 0.0, 4.0));
                }
                Some(Ok(data)) => {
                    if !data.albums.is_empty() {
                        let mut alb_grid = row().wrap().align_start().gap(TILE_GAP);
                        for (i, alb) in data.albums.iter().enumerate() {
                            let tid = id_at("lib-srv-alb", i);
                            if ui.clicked(tid) {
                                out.action = LibraryAction::Open(Opened {
                                    id: CollectionId::Album(alb.browse_id.clone()),
                                    title: alb.title.clone(),
                                    cover: (!alb.thumbnail.is_empty()).then(|| alb.thumbnail.clone()),
                                });
                            }
                            let ah = hover(ui, tid);
                            let art = if let Some(img) = covers.get(&alb.thumbnail, ART_SIZE, ART_SIZE) {
                                image(img).size(ART_SIZE, ART_SIZE).radius(ART_RADIUS)
                            } else {
                                row().size(ART_SIZE, ART_SIZE).radius(ART_RADIUS).center().bg(panel()).child(icon("album", 28.0, text_tertiary()))
                            };
                            let sub_txt = alb.artists.first().map(|a| a.name.as_str()).unwrap_or("Album");
                            alb_grid = alb_grid.child(
                                col()
                                    .id(tid)
                                    .w(TILE_W)
                                    .pad(TILE_PAD, TILE_PAD, 10.0, TILE_PAD)
                                    .gap(6.0)
                                    .radius(14.0)
                                    .bg(surface().lerp(surface_hover(), ah))
                                    .stroke(1.0, border_subtle())
                                    .child(art)
                                    .child(text_raw(alb.title.clone(), bold(13.0, text_color()).lines(1)))
                                    .child(text_raw(sub_txt.to_string(), font(11.5, text_secondary()).lines(1))),
                            );
                        }
                        page = page
                            .child(text("Albums", bold(16.0, text_color())).margin(8.0, 0.0, 10.0, 4.0))
                            .child(alb_grid);
                    }
                    if !data.playlists.is_empty() {
                        let mut pl_grid = row().wrap().align_start().gap(TILE_GAP);
                        for (i, pl) in data.playlists.iter().enumerate() {
                            let tid = id_at("lib-srv-pl", i);
                            if ui.clicked(tid) {
                                out.action = LibraryAction::Open(Opened {
                                    id: CollectionId::Playlist(pl.id.clone()),
                                    title: pl.title.clone(),
                                    cover: pl.thumbnail.clone(),
                                });
                            }
                            let ph = hover(ui, tid);
                            let art = if let Some(img) = pl.thumbnail.as_deref().and_then(|u| covers.get(u, ART_SIZE, ART_SIZE)) {
                                image(img).size(ART_SIZE, ART_SIZE).radius(ART_RADIUS)
                            } else {
                                row().size(ART_SIZE, ART_SIZE).radius(ART_RADIUS).center().bg(panel()).child(icon("playlistPlay", 28.0, text_tertiary()))
                            };
                            pl_grid = pl_grid.child(
                                col()
                                    .id(tid)
                                    .w(TILE_W)
                                    .pad(TILE_PAD, TILE_PAD, 10.0, TILE_PAD)
                                    .gap(6.0)
                                    .radius(14.0)
                                    .bg(surface().lerp(surface_hover(), ph))
                                    .stroke(1.0, border_subtle())
                                    .child(art)
                                    .child(text_raw(pl.title.clone(), bold(13.0, text_color()).lines(1)))
                                    .child(text_raw(pl.song_count_text.clone().unwrap_or_else(|| "Playlist".into()), font(11.5, text_secondary()).lines(1))),
                            );
                        }
                        page = page
                            .child(text("Playlists", bold(16.0, text_color())).margin(18.0, 0.0, 10.0, 4.0))
                            .child(pl_grid);
                    }
                    if !data.songs.is_empty() {
                        let all_idx: Vec<usize> = (0..data.songs.len()).collect();
                        page = page
                            .child(text("Tracks", bold(16.0, text_color())).margin(18.0, 0.0, 8.0, 4.0))
                            .child(song_list_indexed(ui, covers, &data.songs, &all_idx, SongListOpts { max: 100, width, key: "lib-srv-song", more_key: "lib-srv-song-more", smart_ids: None }, &mut out.action));
                    }
                    if data.albums.is_empty() && data.playlists.is_empty() && data.songs.is_empty() {
                        page = page.child(text("No items found on this server.", font(14.0, text_tertiary())).margin(18.0, 0.0, 0.0, 4.0));
                    }
                }
            }
        }
        page
    }
}
