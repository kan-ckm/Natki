// the docked bar or signature floating refractive transport dock with micro-VU meter, mono source badge, and waveform scrubber

use super::playback::RepeatMode;
use super::player::clock;
use super::settings_prefs::{animations_enabled, blur_enabled};
use super::{cover_fade, island, volume, Metrics, PaneTab, Shell};
use crate::gfx::{Align, Color, Rect, Scene, TextSystem};
use crate::theme::{
    bold, font, mono, accent, accent_ink, border_glass, border_subtle, DOCK_GLASS_BLUR, DOCK_GLASS_SATURATION, DOCK_H, glass_tint, panel, panel_radius, pill_active, surface,
    surface_hover, text_color, text_secondary, text_tertiary,
};
use crate::transport::{play_glyph, skip_glyph};
use crate::ui::{col, div, icon, id, paint, row, text_raw, El, Id, Painter, Ui};
use crate::widgets::{bounce, hover};

pub(super) fn draw(
    shell: &mut Shell,
    ui: &mut Ui,
    scene: &mut Scene,
    text_system: &mut TextSystem,
    rect: Rect,
    m: &Metrics,
    island_frame: Option<island::IslandFrame>,
) {
    let song = shell.current.clone();
    let has_song = song.is_some();
    let liked = shell.current_liked();
    let is_local = song.as_ref().is_some_and(|s| s.source.as_deref() == Some("local"));
    let is_downloading = song.as_ref().is_some_and(|s| shell.offline_active.contains_key(&s.id));
    let is_downloaded = song
        .as_ref()
        .is_some_and(|s| shell.offline_ids.contains(&s.id) && !shell.offline_broken.contains(&s.id));
    let floating = super::settings_prefs::floating_island_enabled(&shell.settings);
    let playing = shell.playing();
    let art_size = if floating { 46.0 } else { 44.0 };
    let art_r = if floating { 12.0 } else { 8.0 };
    let (url, scale, anim) = (song.as_ref().map_or("", |s| s.thumbnail.as_str()), scene.scale(), animations_enabled(&shell.settings));
    let cover = cover_fade::cover(ui, id("pill-cover"), url, anim, |u| shell.images.get(&shell.backend, u, art_size, art_size, scale));
    let (title, artist, title_color) = match &song {
        Some(s) => (s.title.clone(), s.artist_names(), text_color()),
        None => (crate::i18n::tr_str("Nothing playing").to_string(), crate::i18n::tr_str("Pick a song").to_string(), text_secondary()),
    };
    let source_tag = song.as_ref().map(|s| source_badge_label(s.source.as_deref()));
    let live_vu = floating && playing && anim && !shell.restricted;
    let (spec_bands, spec_bass, _) = if live_vu {
        ui.keep_moving();
        shell.player.spectrum()
    } else {
        ([0.0; crate::audio::spectrum::BANDS], 0.0, 0.0)
    };
    let art = cover.stack(
        art_size,
        art_size,
        art_r,
        row()
            .radius(art_r)
            .center()
            .bg(surface())
            .stroke(1.0, border_subtle())
            .child(icon("music", 16.0, text_secondary())),
    );

    let buffering = shell.buffering();
    let breath = ui.flag(id("pill-buffering"), buffering, 0.3);
    let pulse = 0.5 + 0.5 * (ui.time() * 4.0).sin();
    let mut art = div()
        .size(art_size, art_size)
        .no_shrink()
        .radius(art_r)
        .clip()
        .child(art)
        .child(div().absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).bg(Color::BLACK.with_alpha(breath * (0.3 + 0.25 * pulse))));
    if floating && playing {
        art = art.stroke(1.0, accent().with_alpha(0.32 + 0.28 * spec_bass.clamp(0.0, 1.0)));
    }

    let mut hovered_tip: Option<(Id, &'static str, f32)> = None;
    let mut track_tip = |ui: &Ui, me: Id, label: &'static str, lit: f32| {
        if ui.hovered(me) {
            hovered_tip = Some((me, label, lit));
        }
    };

    let chip_id = id("pill-chip");
    let chip_lit = hover(ui, chip_id);
    let chip_press = bounce(ui, chip_id, 1.0, 0.98);
    track_tip(ui, chip_id, if has_song { "Open full player & lyrics" } else { "Play music" }, chip_lit);
    let vu_bars = floating.then(|| micro_vu(spec_bands, playing && anim));
    let sub_line = row()
        .min_w(0.0)
        .gap(5.0)
        .align_center()
        .child_opt(vu_bars)
        .child(text_raw(artist, font(11.5, text_secondary()).lines(1)).min_w(0.0))
        .child_opt(source_tag.filter(|_| floating && !m.compact).map(|tag| {
            row()
                .px(4.5)
                .py(1.0)
                .radius(4.0)
                .no_shrink()
                .bg(surface().lerp(accent(), 0.08))
                .stroke(1.0, border_subtle())
                .child(text_raw(tag, mono(8.5, accent().with_alpha(0.92)).lines(1)))
        }));
    let chip = row()
        .id(chip_id)
        .min_w(0.0)
        .gap(10.0)
        .pad(4.0, 6.0, 4.0, 4.0)
        .radius(12.0)
        .align_center()
        .bg(surface_hover().with_alpha(chip_lit))
        .scale(chip_press)
        .child(art)
        .child(
            col()
                .min_w(0.0)
                .gap(2.0)
                .child(text_raw(title, bold(13.0, title_color).lines(1)))
                .child(sub_line),
        )
        .child_if(has_song && !m.compact, || icon("expand", 11.5, text_secondary().with_alpha(chip_lit * 0.85)));

    let like_id = id("pill-like");
    let like_lit = hover(ui, like_id);
    let like_press = bounce(ui, like_id, 1.0, 0.90);
    if has_song {
        track_tip(ui, like_id, if liked { "Remove from Liked" } else { "Add to Liked" }, like_lit);
    }
    let like_btn = row()
        .id(like_id)
        .size(32.0, 32.0)
        .radius(8.0)
        .center()
        .no_shrink()
        .bg(surface_hover().with_alpha(like_lit))
        .scale(like_press)
        .opacity(if has_song { 1.0 } else { 0.35 })
        .child(icon(
            if liked { "heartFilled" } else { "heart" },
            15.0,
            if liked { accent() } else { text_secondary().lerp(text_color(), like_lit) },
        ));

    let dl_id = id("pill-download");
    let dl_lit = hover(ui, dl_id);
    let dl_press = bounce(ui, dl_id, 1.0, 0.90);
    let (dl_icon, dl_tint, dl_tip) = if is_local {
        ("check", accent(), "Local file")
    } else if is_downloading {
        ("close", accent(), "Cancel download")
    } else if is_downloaded {
        ("check", accent(), "Saved offline")
    } else {
        ("download", text_secondary().lerp(text_color(), dl_lit), "Download for offline")
    };
    if has_song {
        track_tip(ui, dl_id, dl_tip, dl_lit);
    }
    let dl_btn = row()
        .id(dl_id)
        .size(32.0, 32.0)
        .radius(8.0)
        .center()
        .no_shrink()
        .bg(surface_hover().with_alpha(dl_lit))
        .scale(dl_press)
        .opacity(if has_song { 1.0 } else { 0.35 })
        .child(icon(dl_icon, 15.0, dl_tint));

    let left_actions = row().gap(4.0).align_center().no_shrink().child(like_btn).child(dl_btn);
    let tight = rect.w < 760.0;
    let compact_right = m.compact || rect.w < 960.0;
    let hide_volume = m.compact || rect.w < 700.0;
    let side_min = if hide_volume {
        136.0
    } else if compact_right {
        232.0
    } else {
        272.0
    };
    let left = row()
        .grow(1.0)
        .w(0.0)
        .min_w(if tight { 140.0 } else { side_min })
        .gap(8.0)
        .align_center()
        .child(chip)
        .child(left_actions);

    // center: transport row + seekbar with timestamps
    let shuffle_id = id("pill-shuffle");
    let (shuffle_btn, shuffle_lit) = mode_button(ui, shuffle_id, "shuffle", 28.0, shell.shuffle, false);
    track_tip(ui, shuffle_id, if shell.shuffle { "Shuffle on" } else { "Shuffle" }, shuffle_lit);

    let prev_id = id("pill-prev");
    let (prev_btn, prev_lit) = skip_button(ui, prev_id, true, 30.0);
    track_tip(ui, prev_id, "Previous", prev_lit);

    let play_id = id("pill-play");
    let play_lit = hover(ui, play_id);
    let play_press = bounce(ui, play_id, 1.0, 0.92);
    let play_sz = if island_frame.is_some() { 34.0 } else if floating { 36.0 } else { 34.0 };
    track_tip(ui, play_id, if playing { "Pause" } else { "Play" }, play_lit);
    let mut play_btn = row()
        .id(play_id)
        .size(play_sz, play_sz)
        .radius(play_sz * 0.5)
        .center()
        .no_shrink()
        .bg(accent().with_alpha(0.92 + 0.08 * play_lit))
        .scale(play_press)
        .child(play_glyph(ui, play_id, playing, (13.0, 15.0), accent_ink()));
    if floating && playing {
        play_btn = play_btn.shadow(0.0, 14.0, accent().with_alpha(0.32 + 0.18 * spec_bass.clamp(0.0, 1.0)));
    }

    let next_id = id("pill-next");
    let (next_btn, next_lit) = skip_button(ui, next_id, false, 30.0);
    track_tip(ui, next_id, "Next", next_lit);

    let repeat_id = id("pill-repeat");
    let (repeat_btn, repeat_lit) = mode_button(ui, repeat_id, shell.repeat.icon(), 28.0, shell.repeat.is_on(), false);
    let repeat_tip = match shell.repeat {
        RepeatMode::Off => "Repeat off",
        RepeatMode::All => "Repeat all",
        RepeatMode::One => "Repeat one",
    };
    track_tip(ui, repeat_id, repeat_tip, repeat_lit);

    let transport = row()
        .gap(8.0)
        .align_center()
        .no_shrink()
        .child(shuffle_btn)
        .child(prev_btn)
        .child(play_btn)
        .child(next_btn)
        .child(repeat_btn);

    let duration = shell.duration();
    let position = shell.shown_position();
    let progress = if duration > 0.0 { (position / duration) as f32 } else { 0.0 };
    let seek = id("pill-seek");
    let seek_lit = super::player::seek_lit(ui, seek, anim);
    let seed = song.as_ref().map_or("idle", |s| s.id.as_str());
    let seek_bar = if floating {
        waveform_seek(seek, seed, progress, seek_lit, spec_bass, playing && anim).grow(1.0).min_w(72.0)
    } else {
        super::player::seek_track(seek, 14.0, 3.0, 2.0, progress, seek_lit, 0.14, 0.92).grow(1.0).min_w(60.0)
    };

    let time_pos = if has_song { clock(position) } else { "0:00".to_string() };
    let time_dur = if duration > 0.0 { clock(duration) } else { "0:00".to_string() };
    // reserve fixed tabular width from duration so changing digits never shifts the seek bar horizontally
    let time_w = if duration >= 6000.0 { 48.0 } else if duration >= 600.0 { 40.0 } else { 34.0 };
    let time_style_r = if floating { mono(10.0, text_tertiary()).lines(1).align(Align::Right) } else { font(11.0, text_tertiary()).lines(1).align(Align::Right).tabular() };
    let time_style_l = if floating { mono(10.0, text_tertiary()).lines(1).align(Align::Left) } else { font(11.0, text_tertiary()).lines(1).align(Align::Left).tabular() };
    let seek_row = row()
        .w_full()
        .max_w(460.0)
        .gap(8.0)
        .align_center()
        .child(text_raw(time_pos, time_style_r).w(time_w).no_shrink())
        .child(seek_bar)
        .child(text_raw(time_dur, time_style_l).w(time_w).no_shrink());

    let center = col()
        .grow(1.25)
        .w(0.0)
        .min_w(if tight { 180.0 } else { 220.0 })
        .gap(if island_frame.is_some() { 1.0 } else { 2.0 })
        .align_center()
        .justify_center()
        .child(transport)
        .child(seek_row);

    // right: lyrics, queue, compact volume, miniplayer, fullscreen expand
    let pane_on = |tab: PaneTab| shell.pane == Some(tab);
    let lyrics_id = id("pill-lyrics");
    let lyrics_on = pane_on(PaneTab::Lyrics);
    let queue_id = id("pill-queue");
    let queue_on = pane_on(PaneTab::Queue);
    let active_pane_btn = if lyrics_on {
        Some(lyrics_id)
    } else if queue_on {
        Some(queue_id)
    } else {
        None
    };
    let pane_drop = crate::ui::droplet(ui, id("pill-pane-drop"), active_pane_btn, None, crate::ui::DropletStyle::subtle(8.0));
    let (lyrics_btn, lyrics_lit) = lyrics_button(ui, lyrics_id, lyrics_on, pane_drop.active_drawn, compact_right);
    track_tip(ui, lyrics_id, if lyrics_on { "Hide lyrics" } else { "Lyrics" }, lyrics_lit);
    let (queue_btn, queue_lit) = pane_mode_button(ui, queue_id, "queue", 30.0, queue_on, pane_drop.active_drawn);
    let queue_drop_here = shell.song_drag.is_hovering_pill_queue();
    if shell.song_drag.is_song_active() {
        shell.song_drag.register_target(queue_id, super::song_drag::DropTarget::PillQueue);
    }
    let queue_btn = if queue_drop_here {
        queue_btn.bg(pill_active()).stroke(1.5, accent()).scale(1.06)
    } else {
        queue_btn
    };
    track_tip(ui, queue_id, if queue_on { "Hide queue" } else { "Queue" }, queue_lit);
    let pane_group = row().gap(4.0).align_center().child(pane_drop.layer).child(lyrics_btn).child(queue_btn);

    let mini_id = id("pill-mini");
    let mini_lit = hover(ui, mini_id);
    let mini_press = bounce(ui, mini_id, 1.0, 0.92);
    let mini_on = shell.mini_open;
    let mini_t = ui.active_t(mini_id, mini_on);
    if !shell.phone {
        track_tip(ui, mini_id, if mini_on { "Close Miniplayer" } else { "Miniplayer" }, mini_lit);
    }
    let mini_btn = row()
        .id(mini_id)
        .size(30.0, 30.0)
        .radius(8.0)
        .center()
        .no_shrink()
        .bg(surface_hover().with_alpha(mini_lit * (1.0 - mini_t)).lerp(pill_active(), mini_t))
        .scale(mini_press)
        .child(icon("miniPlayer", 14.0, text_secondary().lerp(text_color(), mini_t.max(mini_lit))))
        .child_if(mini_t > 0.01, || {
            div()
                .absolute(None, None, Some(2.0), Some((30.0 - 3.5) * 0.5))
                .size(3.5, 3.5)
                .radius(1.75)
                .bg(accent().with_alpha(mini_t))
        });

    let expand_id = id("pill-expand");
    let expand_lit = hover(ui, expand_id);
    let expand_press = bounce(ui, expand_id, 1.0, 0.92);
    if has_song {
        track_tip(ui, expand_id, "Full screen player", expand_lit);
    }
    let expand_btn = row()
        .id(expand_id)
        .size(30.0, 30.0)
        .radius(8.0)
        .center()
        .no_shrink()
        .bg(surface_hover().with_alpha(expand_lit))
        .scale(expand_press)
        .opacity(if has_song { 1.0 } else { 0.35 })
        .child(icon("expand", 14.0, text_secondary().lerp(text_color(), expand_lit)));

    let island_btn = island_frame.map(|_| {
        let cid = id("island-chevron");
        let c_lit = hover(ui, cid);
        let c_on = shell.island.expanded;
        let c_t = ui.active_t(cid, c_on);
        let c_press = bounce(ui, cid, 1.0, 0.90);
        track_tip(ui, cid, if c_on { "Collapse island" } else { "Expand island" }, c_lit);
        let indicator = paint(move |p: &mut Painter<'_>, r: Rect| {
            let fg = text_secondary().lerp(accent(), c_t).lerp(text_color(), c_lit * (1.0 - c_t));
            // 3 compact layered dots/bar that open into a wide active pill when expanded
            let bar_w = 10.0 + 4.0 * c_t;
            let bx = r.x + (r.w - bar_w) * 0.5;
            let by = r.y + r.h * 0.5 - 1.5;
            p.scene.fill(Rect::new(bx, by + 2.5 * (1.0 - c_t) - 2.0 * c_t, bar_w, 2.2), 1.1, fg);
            let sub_w = 6.0 + 2.0 * c_t;
            let sx = r.x + (r.w - sub_w) * 0.5;
            p.scene.fill(Rect::new(sx, by - 2.5 * (1.0 - c_t) + 2.2 * c_t, sub_w, 2.0), 1.0, fg.with_alpha(fg.a * (0.65 + 0.35 * c_t)));
        })
        .size(16.0, 14.0);
        row()
            .id(cid)
            .size(28.0, 30.0)
            .radius(8.0)
            .center()
            .no_shrink()
            .bg(surface_hover().with_alpha(c_lit * (1.0 - c_t)).lerp(pill_active(), c_t))
            .scale(c_press)
            .child(indicator)
    });

    let right = row()
        .grow(1.0)
        .w(0.0)
        .min_w(if hide_volume {
            136.0
        } else if tight {
            196.0
        } else {
            side_min
        })
        .gap(4.0)
        .align_center()
        .justify_end()
        .child(pane_group)
        .child_if(!hide_volume, || volume::mini(shell, ui))
        .child_opt(island_btn)
        .child_if(!shell.phone, || mini_btn)
        .child(expand_btn);

    let glass_on = floating && blur_enabled(&shell.settings);
    let draw_rect = island_frame.map_or(rect, |f| f.rect);
    let bar_r = island_frame.map_or(if floating { (panel_radius() + 12.0).clamp(6.0, 30.0) } else { panel_radius() }, |f| f.radius);
    let bar_stroke = island_frame.map_or(
        if floating { border_glass() } else { border_subtle() },
        island::IslandFrame::border_color,
    );
    let bar_bg = if floating {
        if glass_on {
            glass_tint().lerp(accent(), 0.06)
        } else {
            panel().lerp(accent(), 0.05)
        }
    } else {
        panel()
    };

    let transport_row = if island_frame.is_some() {
        row()
            .w_full()
            .h(DOCK_H)
            .no_shrink()
            .pad(8.0, 14.0, 2.0, 14.0)
            .gap(12.0)
            .align_center()
            .child(left)
            .child(center)
            .child(right)
    } else {
        row()
            .w_full()
            .h(draw_rect.h)
            .no_shrink()
            .px(14.0)
            .gap(12.0)
            .align_center()
            .child(left)
            .child(center)
            .child(right)
    };

    let mut bar = if let Some(iframe) = island_frame {
        let bay = island::build_bay(shell, ui, iframe, scale);
        let bay_line = (iframe.bay_height > 1.0).then(|| {
            div()
                .w_full()
                .h(1.0)
                .no_shrink()
                .bg(border_subtle().with_alpha(iframe.bay_alpha * 0.9))
        });
        let grab_id = id("island-toggle");
        let grab_lit = hover(ui, grab_id);
        let grab_w = 30.0 + 12.0 * grab_lit + if shell.island.expanded { 8.0 } else { 0.0 };
        let grabber = row()
            .id(grab_id)
            .absolute(Some(2.0), Some(0.0), None, Some(0.0))
            .h(8.0)
            .justify_center()
            .align_center()
            .child(
                div()
                    .size(grab_w, 2.5)
                    .radius(1.25)
                    .bg(text_tertiary().lerp(text_color(), grab_lit * 0.7).with_alpha(0.26 + 0.50 * grab_lit)),
            );
        col()
            .id(id("pill-body"))
            .w_full()
            .h_full()
            .radius(bar_r)
            .bg(bar_bg)
            .stroke(1.0, bar_stroke)
            .clip()
            .child_opt(bay)
            .child_opt(bay_line)
            .child(transport_row)
            .child(grabber)
    } else {
        transport_row
            .id(id("pill-body"))
            .radius(bar_r)
            .bg(bar_bg)
            .stroke(1.0, bar_stroke)
            .clip()
    };
    if floating {
        bar = bar.shadow(14.0, 38.0, Color::BLACK.with_alpha(0.56));
    }
    if glass_on {
        bar = bar.refractive_glass(DOCK_GLASS_BLUR, DOCK_GLASS_SATURATION, 1.0);
    }
    ui.render(scene, text_system, bar, draw_rect);

    if !shell.settings_ui.open && !shell.sheet.is_open() && !shell.full_open {
        if let Some((tip_id, label, lit)) = hovered_tip {
            let alpha = if anim { lit } else { 1.0 };
            if alpha > 0.01 {
                if let Some(anchor) = ui.rect(tip_id) {
                    draw_tooltip(shell, ui, scene, text_system, draw_rect, anchor, label, alpha);
                }
            }
        }
    }
}

fn lyrics_button<'a>(ui: &mut Ui, me: Id, active: bool, drop_drawn: bool, compact: bool) -> (El<'a>, f32) {
    if compact {
        return pane_mode_button(ui, me, "lyrics", 30.0, active, drop_drawn);
    }
    let h = hover(ui, me);
    let on_t = ui.active_t(me, active);
    let press = bounce(ui, me, 1.0, 0.94);
    let lit = on_t.max(h);
    let fg = text_secondary().lerp(text_color(), lit);
    let bg = if active && !drop_drawn {
        pill_active()
    } else if active {
        Color::TRANSPARENT
    } else {
        surface_hover().with_alpha(h * (1.0 - on_t))
    };
    let el = row()
        .id(me)
        .h(30.0)
        .px(10.0)
        .gap(6.0)
        .radius(8.0)
        .align_center()
        .no_shrink()
        .bg(bg)
        .scale(press)
        .child(icon("lyrics", 14.0, fg))
        .child(text_raw("Lyrics", bold(12.0, fg).lines(1)));
    (el, h)
}

fn pane_mode_button<'a>(ui: &mut Ui, me: Id, name: &'static str, size: f32, active: bool, drop_drawn: bool) -> (El<'a>, f32) {
    let h = hover(ui, me);
    let on_t = ui.active_t(me, active);
    let press = bounce(ui, me, 1.0, 0.90);
    let lit = on_t.max(h);
    let bg = if active && !drop_drawn {
        pill_active()
    } else if active {
        Color::TRANSPARENT
    } else {
        surface_hover().with_alpha(h * (1.0 - on_t))
    };
    let el = row()
        .id(me)
        .size(size, size)
        .radius(8.0)
        .center()
        .no_shrink()
        .bg(bg)
        .scale(press)
        .child(icon(name, 14.0, text_secondary().lerp(text_color(), lit)));
    (el, h)
}

fn mode_button<'a>(ui: &mut Ui, me: Id, name: &'static str, size: f32, on: bool, pane: bool) -> (El<'a>, f32) {
    let h = hover(ui, me);
    let active_t = ui.active_t(me, on || pane);
    let press = bounce(ui, me, 1.0, 0.90);
    let lit = active_t.max(h);
    let idle_bg = surface_hover().with_alpha(h);
    let target_bg = if pane {
        pill_active()
    } else {
        pill_active().with_alpha(0.75 + 0.25 * h)
    };
    let bg = idle_bg.lerp(target_bg, active_t);
    let el = row()
        .id(me)
        .size(size, size)
        .radius(8.0)
        .center()
        .no_shrink()
        .bg(bg)
        .scale(press)
        .child(icon(name, 14.0, text_secondary().lerp(text_color(), lit)))
        .child_if(active_t > 0.01 && on, || {
            div()
                .absolute(None, None, Some(2.0), Some((size - 3.5) * 0.5))
                .size(3.5, 3.5)
                .radius(1.75)
                .bg(accent().with_alpha(active_t))
        });
    (el, h)
}

fn skip_button<'a>(ui: &mut Ui, me: Id, backwards: bool, size: f32) -> (El<'a>, f32) {
    let lit = hover(ui, me);
    let press = bounce(ui, me, 1.0, 0.90);
    let pressed = ui.clicked(me);
    let glyph = skip_glyph(ui, me, backwards, pressed, (16.0, 12.0), text_secondary().lerp(text_color(), lit));
    let el = row().id(me).size(size, size).radius(8.0).center().no_shrink().bg(surface_hover().with_alpha(lit)).scale(press).child(glyph);
    (el, lit)
}

fn tooltip_rect(anchor: Rect, bar: Rect, tip_w: f32, tip_h: f32) -> Rect {
    let min_x = bar.x + 8.0;
    let max_x = (bar.x + bar.w - tip_w - 8.0).max(min_x);
    let x = (anchor.x + anchor.w * 0.5 - tip_w * 0.5).clamp(min_x, max_x);
    let y = if bar.y < tip_h + 16.0 {
        bar.bottom() + 8.0
    } else {
        bar.y - tip_h - 8.0
    };
    Rect::new(x, y, tip_w, tip_h)
}

pub(super) fn source_badge_label(source: Option<&str>) -> &'static str {
    match source {
        Some("local") => "LOCAL",
        Some(s) if s.contains("opensubsonic") || s.contains("subsonic") => "SUBSONIC",
        Some(s) if s.contains("jellyfin") => "JELLYFIN",
        Some(s) if s.contains("emby") => "EMBY",
        Some(s) if s.contains("webdav") => "WEBDAV",
        Some(s) if s.contains("plex") => "PLEX",
        Some(s) if s.contains("dlna") => "DLNA",
        Some(s) if s.contains("radio") || s.contains("rss") || s.contains("podcast") => "RADIO",
        Some(s) if s.starts_with("link:") => "LINK",
        _ => "YTM",
    }
}

fn micro_vu<'a>(bands: [f32; crate::audio::spectrum::BANDS], active: bool) -> El<'a> {
    let sample = [bands[1], bands[6], bands[12], bands[18]];
    paint(move |p: &mut Painter<'_>, r: Rect| {
        let count = 4usize;
        let gap = 1.5;
        let bw = ((r.w - gap * (count - 1) as f32) / count as f32).max(1.5);
        for i in 0..count {
            let level = if active {
                (0.22 + sample[i] * 0.95).clamp(0.18, 1.0)
            } else {
                0.22
            };
            let bh = (r.h * level).max(2.0);
            let x = r.x + i as f32 * (bw + gap);
            let y = r.y + (r.h - bh) * 0.5;
            p.scene.fill(Rect::new(x, y, bw, bh), bw * 0.5, accent().with_alpha(if active { 0.88 } else { 0.42 }));
        }
    })
    .size(13.0, 10.0)
    .no_shrink()
}

// deterministic waveform scrubber hashed from song id, reactive playhead pulse when active
fn waveform_seek<'a>(me: Id, seed: &str, progress: f32, lit: f32, bass: f32, playing: bool) -> El<'a> {
    let mut hash = 0x811c_9dc5u32;
    for b in seed.bytes() {
        hash = (hash ^ b as u32).wrapping_mul(0x0100_0193);
    }
    const BARS: usize = 44;
    let mut heights = [0.4f32; BARS];
    let mut st = hash;
    for (i, h) in heights.iter_mut().enumerate() {
        st = st.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let rnd = ((st >> 16) as f32 / 65535.0).clamp(0.0, 1.0);
        let arch = 0.55 + 0.45 * ((i as f32 / (BARS - 1) as f32) * std::f32::consts::PI).sin();
        *h = (0.20 + rnd * 0.80) * arch;
    }
    let progress = progress.clamp(0.0, 1.0);
    let active_idx = (progress * BARS as f32).floor() as usize;
    let fill_col = accent();
    let idle_col = text_color().with_alpha(0.18 + 0.14 * lit);
    let bass_k = if playing { bass.clamp(0.0, 1.0) } else { 0.0 };
    paint(move |p: &mut Painter<'_>, r: Rect| {
        let gap = 2.0;
        let step = (r.w / BARS as f32).max(2.0);
        let bw = (step - gap).clamp(1.2, 3.0);
        let max_h = (r.h - 2.0).max(6.0);
        for (i, &amp) in heights.iter().enumerate() {
            let x = r.x + i as f32 * step + (step - bw) * 0.5;
            let boost = if i == active_idx && playing { 1.0 + 0.24 * bass_k } else { 1.0 };
            let bh = (max_h * amp * (0.86 + 0.14 * lit) * boost).clamp(2.5, r.h);
            let y = r.y + (r.h - bh) * 0.5;
            let frac = (i as f32 + 0.5) / BARS as f32;
            let color = if frac <= progress { fill_col } else { idle_col };
            p.scene.fill(Rect::new(x, y, bw, bh), bw * 0.5, color);
        }
        if lit > 0.01 {
            let hx = (r.x + r.w * progress).clamp(r.x + 1.0, r.right() - 1.0);
            p.scene.fill(Rect::new(hx - 1.0, r.y, 2.0, r.h), 1.0, text_color().with_alpha(0.9 * lit));
        }
    })
    .id(me)
    .h(16.0)
}

fn draw_tooltip(shell: &Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, bar: Rect, anchor: Rect, label: &'static str, alpha: f32) {
    let style = font(12.0, text_color()).lines(1);
    let (tw, th) = text_system.measure(label, &style);
    let tip_w = (tw + 20.0).ceil();
    let tip_h = (th + 10.0).ceil().max(26.0);
    let tip_rect = tooltip_rect(anchor, bar, tip_w, tip_h);
    let glass_on = blur_enabled(&shell.settings);
    let mut chip = row()
        .w_full()
        .h_full()
        .px(10.0)
        .center()
        .radius(8.0)
        .bg(if glass_on { glass_tint() } else { panel() })
        .stroke(1.0, border_glass())
        .shadow(6.0, 18.0, Color::BLACK.with_alpha(0.38 * alpha))
        .opacity(alpha)
        .child(text_raw(label, style));
    if glass_on {
        chip = chip.refractive_glass(DOCK_GLASS_BLUR, DOCK_GLASS_SATURATION, 0.65);
    }
    ui.render(scene, text_system, chip, tip_rect);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tooltip_rect_centers_and_clamps_to_bar_edges() {
        let bar = Rect::new(16.0, 620.0, 800.0, 68.0);
        let mid = tooltip_rect(Rect::new(400.0, 636.0, 32.0, 32.0), bar, 100.0, 28.0);
        assert_eq!(mid.x, 366.0);
        assert_eq!(mid.y, 584.0);

        let left = tooltip_rect(Rect::new(16.0, 636.0, 32.0, 32.0), bar, 120.0, 28.0);
        assert_eq!(left.x, 24.0);

        let right = tooltip_rect(Rect::new(784.0, 636.0, 32.0, 32.0), bar, 120.0, 28.0);
        assert_eq!(right.x, 688.0);

        let top_bar = Rect::new(8.0, 8.0, 800.0, 68.0);
        let below = tooltip_rect(Rect::new(400.0, 24.0, 32.0, 32.0), top_bar, 100.0, 28.0);
        assert_eq!(below.y, 84.0);
    }
}
