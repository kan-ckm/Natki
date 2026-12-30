// the song rows in the library, with the liked songs moved around by hand

use super::*;

pub(super) fn liked_song_list<'a>(
    ui: &mut Ui,
    covers: &mut Covers<'_>,
    songs: &'a [SongItem],
    opts: LikedListOpts<'_>,
    action: &mut LibraryAction,
) -> El<'a> {
    let LikedListOpts { max, width, drag, animations } = opts;
    let show_album = width >= 720.0;
    let album_w = (width * 0.24).clamp(130.0, 220.0);
    let lift_t = ui.flag(id("lib-liked-drag-lift"), drag.dragging.is_some(), if animations { 0.22 } else { 0.0 });
    let total = songs.len().min(max);
    let list_sensor = id("lib-liked-list-box");
    let (start, end, top_h, bot_h) = super::super::virtual_row_range(ui.rect(id("library")), ui.rect(list_sensor), total, LIKED_ROW_H, 2.0, 8);
    let hovered_row = (drag.dragging.is_none()).then(|| {
        (start..end).find_map(|i| {
            let me = id_at("lib-liked-row", i);
            (ui.hovered(me) || ui.hovered(id_at("lib-liked-more", i)) || ui.hovered(id_at("lib-liked-grip", i))).then_some(me)
        })
    }).flatten();
    let h_drop = hover_droplet(ui, id("lib-liked-hover-drop"), hovered_row, None, DropletStyle::hover(10.0));
    let mut list = col().sensor(list_sensor).w_full().gap(2.0).child(h_drop.layer);
    if top_h > 0.0 {
        list = list.child(div().w_full().h(top_h).no_shrink());
    }
    for (i, song) in songs[start..end].iter().enumerate().map(|(k, s)| (start + k, s)) {
        if drag.lifts(i) {
            let _ = ui.reorder_spring_shift(drag, i, id(&song.id), LIKED_STRIDE, LIKED_POCKET_EXPAND * lift_t, animations);
            list = list.child(div().w_full().h(LIKED_ROW_H).no_shrink());
            continue;
        }
        let me = id_at("lib-liked-row", i);
        let more = id_at("lib-liked-more", i);
        let grip = id_at("lib-liked-grip", i);
        let lit = hover(ui, me).max(hover(ui, more)).max(hover(ui, grip));
        let m_lit = hover(ui, more);
        let grip_lit = hover(ui, grip);
        if ui.clicked(me) && !drag.suppresses_click() {
            if ui.input.cmd || ui.input.shift {
                *action = LibraryAction::MultiSelect {
                    songs: songs.to_vec(),
                    index: i,
                    cmd: ui.input.cmd,
                    shift: ui.input.shift,
                };
            } else {
                *action = LibraryAction::Play(songs.to_vec(), i);
            }
        }
        if (ui.context_clicked(me) || ui.clicked(more)) && !drag.suppresses_click() {
            *action = LibraryAction::Menu(YTItem::Song(song.clone()));
        }
        let selected = ui.is_song_selected(&song.id);
        let art = match covers.get(&song.thumbnail, 40.0, 40.0) {
            Some(img) => crate::ui::image(img).size(40.0, 40.0).radius(8.0).no_shrink(),
            None => div().size(40.0, 40.0).radius(8.0).bg(surface()).no_shrink(),
        };
        let album_name = song.album.as_ref().map(|a| a.name.as_str()).filter(|n| !n.is_empty()).unwrap_or("");
        let dur = song.duration.filter(|&d| d > 0).map(|d| format!("{}:{:02}", d / 60, d % 60));
        let hold_p = drag.holding.and_then(|(idx, p)| (idx == i).then_some(p));
        let row_bg = if let Some(p) = hold_p {
            surface_hover().with_alpha((0.55 + 0.35 * p).min(1.0))
        } else if selected {
            pill_active()
        } else if h_drop.active_drawn {
            Color::TRANSPARENT
        } else {
            surface_hover().with_alpha(lit)
        };
        let row_stroke = if !selected && hold_p.is_none() && !h_drop.active_drawn {
            border_glass().with_alpha(border_glass().a * lit)
        } else {
            Color::TRANSPARENT
        };
        let idx_el = if selected {
            row().w(26.0).no_shrink().justify_center().child(icon("check", 13.0, accent()))
        } else {
            row().w(26.0).no_shrink().justify_center().child(text(format!("{:02}", i + 1), mono(11.0, text_tertiary())))
        };
        let mut line = row()
            .id(me)
            .w_full()
            .h(LIKED_ROW_H)
            .no_shrink()
            .px(6.0)
            .gap(10.0)
            .radius(10.0)
            .align_center()
            .bg(row_bg)
            .stroke(1.0, row_stroke)
            .child(idx_el)
            .child(art)
            .child(col().grow(1.0).min_w(0.0).gap(2.0).child(text_raw(song.title.as_str(), font(13.5, text_color()).lines(1))).child(text(song.artist_names(), font(12.0, text_secondary()).lines(1))))
            .child_if(show_album, || {
                row()
                    .w(album_w)
                    .no_shrink()
                    .min_w(0.0)
                    .clip()
                    .child(text(album_name.to_string(), font(12.0, text_secondary()).lines(1)).grow(1.0).min_w(0.0))
            })
            .child(
                row()
                    .w(44.0)
                    .no_shrink()
                    .justify_end()
                    .child_opt(dur.map(|d| text(d, mono(11.5, text_tertiary()).lines(1)).no_shrink())),
            )
            .child(
                row()
                    .id(more)
                    .size(28.0, 28.0)
                    .radius(8.0)
                    .center()
                    .no_shrink()
                    .opacity(if lit > 0.01 { lit } else { 0.35 })
                    .bg(surface_hover().with_alpha(m_lit))
                    .child(icon("more", 14.0, text_secondary().lerp(text_color(), m_lit))),
            )
            .child(
                row()
                    .id(grip)
                    .w(LIKED_GRIP_W)
                    .h(28.0)
                    .no_shrink()
                    .radius(8.0)
                    .center()
                    .bg(surface_hover().with_alpha(grip_lit))
                    .child(icon("list", 14.0, text_tertiary().lerp(text_color(), lit.max(grip_lit)))),
            );
        if let Some(p) = hold_p {
            line = line.stroke(1.0, border_glass().with_alpha(0.5 * p)).scale(1.0 - 0.012 * p);
        }
        let shift = ui.reorder_spring_shift(drag, i, id(&song.id), LIKED_STRIDE, LIKED_POCKET_EXPAND * lift_t, animations);
        if let Some((from, to, _)) = drag.dragging {
            let vis = if from < to && i > from && i <= to {
                i - 1
            } else if from > to && i >= to && i < from {
                i + 1
            } else {
                i
            };
            if vis.abs_diff(to) == 1 {
                line = line.scale(1.0 - 0.008 * lift_t).opacity(1.0 - 0.14 * lift_t);
            }
        }
        list = list.child(line.offset(0.0, shift));
    }
    if bot_h > 0.0 {
        list = list.child(div().w_full().h(bot_h).no_shrink());
    }
    if let (Some((from, _, _)), Some(ptr)) = (drag.dragging, drag.pointer) {
        if drag.drag_dx.abs() > 70.0 && !ui.pointer_in(id("library")) {
            if let Some(song) = songs.get(from).cloned() {
                *action = LibraryAction::HandoffDrag(song, ptr);
            }
        }
    }
    list
}

pub(super) fn build_liked_drag_overlay<'a>(
    ui: &mut Ui,
    covers: &mut Covers<'_>,
    songs: &'a [SongItem],
    args: DragOverlayArgs<'_>,
) -> Option<El<'a>> {
    let DragOverlayArgs { frame, area, width, drag, animations, glass } = args;
    let Some((from, to, _)) = drag.dragging else {
        let pocket = ui.memory::<LikedPocketAnim>(id("lib-liked-pocket-y"));
        pocket.was_dragging = false;
        return None;
    };
    let song = songs.get(from)?;
    let anchor_y = drag.grab_row_y.map(|y| y - area.y)?;
    let target_y = anchor_y + (to as f32 - from as f32) * LIKED_STRIDE - drag.scroll_delta;
    let dt = ui.dt();
    let mut pocket = *ui.memory::<LikedPocketAnim>(id("lib-liked-pocket-y"));
    if !pocket.was_dragging || !animations {
        pocket.spring = Spring::at(target_y);
    } else {
        pocket.spring.step(target_y, POCKET_STIFFNESS, POCKET_DAMPING_RATIO, dt);
        if !pocket.spring.settled(target_y) {
            ui.keep_moving();
        }
    }
    pocket.was_dragging = true;
    let py_slot = pocket.spring.x;
    *ui.memory::<LikedPocketAnim>(id("lib-liked-pocket-y")) = pocket;

    let lift_t = ui.flag(id("lib-liked-drag-lift"), true, if animations { 0.22 } else { 0.0 });
    let row_x = frame.content_x;
    let row_w = width.max(120.0);
    let pocket_h = LIKED_ROW_H + LIKED_POCKET_EXPAND * lift_t;
    let pocket_top = py_slot - LIKED_POCKET_EXPAND * 0.5 * lift_t;
    let rail_top = if to <= from { 0.0 } else { (pocket_h - 2.5).max(0.0) };
    let rail = row()
        .absolute(Some(rail_top), Some(0.0), None, Some(0.0))
        .h(2.5)
        .align_center()
        .child(div().size(7.0, 7.0).no_shrink().radius(3.5).bg(accent().with_alpha(0.95 * lift_t)))
        .child(div().grow(1.0).h(2.5).radius(1.25).bg(accent().with_alpha(0.95 * lift_t)));
    let pocket_box = div()
        .absolute(Some(pocket_top), None, None, Some(row_x))
        .w(row_w)
        .h(pocket_h)
        .radius(12.0)
        .bg(surface_hover().with_alpha(lift_t))
        .stroke(1.0, border_glass().with_alpha(0.5 * lift_t))
        .child(rail);

    let show_album = width >= 720.0;
    let album_w = (width * 0.24).clamp(130.0, 220.0);
    let card_y = (anchor_y + drag.pointer_dy).clamp(0.0, (area.h - LIKED_ROW_H).max(0.0));
    let sway_x = (drag.drag_dx * 0.10).clamp(-10.0, 10.0);
    let art = match covers.get(&song.thumbnail, 40.0, 40.0) {
        Some(img) => crate::ui::image(img).size(40.0, 40.0).radius(8.0).no_shrink(),
        None => div().size(40.0, 40.0).radius(8.0).bg(surface()).no_shrink(),
    };
    let album_name = song.album.as_ref().map(|a| a.name.as_str()).filter(|n| !n.is_empty()).unwrap_or("");
    let dur = song.duration.filter(|&d| d > 0).map(|d| format!("{}:{:02}", d / 60, d % 60));
    let mut card = row()
        .absolute(Some(card_y), None, None, Some(row_x + sway_x))
        .w(row_w)
        .h(LIKED_ROW_H)
        .px(6.0)
        .gap(10.0)
        .radius(12.0)
        .align_center()
        .bg(if glass { glass_tint() } else { LIKED_LIFTED })
        .stroke(1.0, border_glass())
        .scale(1.0 + 0.015 * lift_t)
        .shadow(14.0 * lift_t, 32.0 * lift_t, Color::BLACK.with_alpha(0.55 * lift_t))
        .child(row().w(26.0).no_shrink().justify_center().child(text((to + 1).to_string(), bold(11.5, accent()))))
        .child(art)
        .child(col().grow(1.0).min_w(0.0).gap(2.0).child(text_raw(song.title.as_str(), bold(13.5, text_color()).lines(1))).child(text(song.artist_names(), font(12.0, text_secondary()).lines(1))))
        .child_if(show_album, || {
            row()
                .w(album_w)
                .no_shrink()
                .min_w(0.0)
                .clip()
                .child(text(album_name.to_string(), font(12.0, text_secondary()).lines(1)).grow(1.0).min_w(0.0))
        })
        .child(
            row()
                .w(44.0)
                .no_shrink()
                .justify_end()
                .child_opt(dur.map(|d| text(d, font(11.0, text_tertiary()).lines(1)).no_shrink())),
        )
        .child(div().size(28.0, 28.0).no_shrink())
        .child(row().w(LIKED_GRIP_W).h(28.0).no_shrink().center().child(icon("list", 14.0, text_color())));
    if glass {
        card = card.glass(GLASS_BLUR, GLASS_SATURATION);
    }

    let chip = drag.pointer.map(|(px, py)| {
        let artist = song.artist_names();
        let label = if artist.is_empty() { song.title.clone() } else { format!("{} • {}", song.title, artist) };
        let chip_x = (px - area.x + 16.0).clamp(row_x, (area.w - 260.0).max(row_x));
        let chip_y = (py - area.y - 38.0).clamp(8.0, (area.h - 36.0).max(8.0));
        let mut pill = row()
            .absolute(Some(chip_y), None, None, Some(chip_x))
            .max_w(260.0)
            .h(28.0)
            .px(12.0)
            .gap(6.0)
            .radius(14.0)
            .align_center()
            .bg(if glass { glass_tint() } else { LIKED_LIFTED })
            .stroke(1.0, border_glass())
            .shadow(8.0, 20.0, Color::BLACK.with_alpha(0.5 * lift_t))
            .scale(0.92 + 0.08 * lift_t)
            .opacity(lift_t)
            .child(icon("music", 11.5, accent()))
            .child(text_raw(label, bold(12.0, text_color()).lines(1)));
        if glass {
            pill = pill.glass(GLASS_BLUR, GLASS_SATURATION);
        }
        pill
    });

    Some(
        div()
            .absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .child(pocket_box)
            .child(card)
            .child_opt(chip),
    )
}

pub(super) fn song_list_indexed<'a>(
    ui: &mut Ui,
    covers: &mut Covers<'_>,
    songs: &'a [SongItem],
    indices: &[usize],
    opts: SongListOpts<'_>,
    action: &mut LibraryAction,
) -> El<'a> {
    let SongListOpts { max, width, key, more_key, smart_ids } = opts;
    let show_album = width >= 720.0;
    let album_w = (width * 0.24).clamp(130.0, 220.0);
    let total = indices.len().min(max);
    let list_sensor = sub(id(key), 77);
    let (start, end, top_h, bot_h) = super::super::virtual_row_range(ui.rect(id("library")), ui.rect(list_sensor), total, 48.0, 2.0, 8);
    let hovered_row = (start..end).find_map(|pos| {
        let me = id_at(key, pos);
        (ui.hovered(me) || ui.hovered(id_at(more_key, pos))).then_some(me)
    });
    let h_drop = hover_droplet(ui, sub(id(key), 78), hovered_row, None, DropletStyle::hover(10.0));
    let mut list = col().sensor(list_sensor).w_full().gap(2.0).child(h_drop.layer);
    if top_h > 0.0 {
        list = list.child(div().w_full().h(top_h).no_shrink());
    }
    for (pos, &orig_idx) in indices[start..end].iter().enumerate().map(|(k, idx)| (start + k, idx)) {
        let song = &songs[orig_idx];
        let me = id_at(key, pos);
        let more = id_at(more_key, pos);
        ui.register_song_drag(me, song);
        let lit = hover(ui, me).max(hover(ui, more));
        let m_lit = hover(ui, more);
        if ui.clicked(me) {
            let queue: Vec<SongItem> = indices.iter().map(|&i| songs[i].clone()).collect();
            if ui.input.cmd || ui.input.shift {
                *action = LibraryAction::MultiSelect {
                    songs: queue,
                    index: pos,
                    cmd: ui.input.cmd,
                    shift: ui.input.shift,
                };
            } else {
                *action = LibraryAction::Play(queue, pos);
            }
        }
        if ui.context_clicked(me) || ui.clicked(more) {
            *action = LibraryAction::Menu(YTItem::Song(song.clone()));
        }
        let selected = ui.is_song_selected(&song.id);
        let art = match covers.get(&song.thumbnail, 40.0, 40.0) {
            Some(img) => crate::ui::image(img).size(40.0, 40.0).radius(8.0).no_shrink(),
            None => div().size(40.0, 40.0).radius(8.0).bg(surface()).no_shrink(),
        };
        let album_name = song.album.as_ref().map(|a| a.name.as_str()).filter(|n| !n.is_empty()).unwrap_or("");
        let dur = song.duration.filter(|&d| d > 0).map(|d| format!("{}:{:02}", d / 60, d % 60));
        let idx_el = if selected {
            row().w(26.0).no_shrink().justify_center().child(icon("check", 13.0, accent()))
        } else {
            row().w(26.0).no_shrink().justify_center().child(text(format!("{:02}", pos + 1), mono(11.0, text_tertiary())))
        };
        list = list.child(
            row()
                .id(me)
                .w_full()
                .h(48.0)
                .no_shrink()
                .px(6.0)
                .gap(10.0)
                .radius(10.0)
                .align_center()
                .bg(if selected {
                    pill_active()
                } else if h_drop.active_drawn {
                    Color::TRANSPARENT
                } else {
                    surface_hover().with_alpha(lit)
                })
                .stroke(1.0, if !selected && !h_drop.active_drawn { border_glass().with_alpha(border_glass().a * lit) } else { Color::TRANSPARENT })
                .child(idx_el)
                .child(art)
                .child(col().grow(1.0).min_w(0.0).gap(2.0).child(text_raw(song.title.as_str(), font(13.5, text_color()).lines(1))).child(text(song.artist_names(), font(12.0, text_secondary()).lines(1))))
                .child_if(show_album, || {
                    row()
                        .w(album_w)
                        .no_shrink()
                        .min_w(0.0)
                        .clip()
                        .child(text(album_name.to_string(), font(12.0, text_secondary()).lines(1)).grow(1.0).min_w(0.0))
                })
                .child_if(smart_ids.is_some_and(|set| set.contains(&song.id)), || {
                    row()
                        .h(20.0)
                        .px(7.0)
                        .radius(10.0)
                        .no_shrink()
                        .center()
                        .bg(surface())
                        .stroke(1.0, border_subtle())
                        .child(text("Smart", font(10.0, text_secondary()).lines(1)))
                })
                .child(
                    row()
                        .w(44.0)
                        .no_shrink()
                        .justify_end()
                        .child_opt(dur.map(|d| text(d, mono(11.5, text_tertiary()).lines(1)).no_shrink())),
                )
                .child(
                    row()
                        .id(more)
                        .size(28.0, 28.0)
                        .radius(8.0)
                        .center()
                        .no_shrink()
                        .opacity(lit)
                        .bg(surface_hover().with_alpha(m_lit))
                        .child(icon("more", 14.0, text_secondary().lerp(text_color(), m_lit))),
                ),
        );
    }
    if bot_h > 0.0 {
        list = list.child(div().w_full().h(bot_h).no_shrink());
    }
    list
}

// the first tile of the playlists grid, a name to type and a button to make it
// a dashed tile with a plus that opens the sheet for making a playlist, like the phone's
