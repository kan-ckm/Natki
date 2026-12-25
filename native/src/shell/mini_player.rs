// single-window miniplayer with responsive Compact Bar and Square Cover layouts

use super::player::{self, clock};
use super::settings_prefs::{animations_enabled, blur_enabled, element_blur_enabled, high_bloom_enabled, romanize_enabled};
use super::{cover_fade, lyrics, Shell};
use crate::gfx::{Align, Color, Rect, Scene, TextSystem};
use crate::theme::{
    bold, font, accent, accent_ink, border_glass, border_subtle, GLASS_BLUR, GLASS_SATURATION, glass_tint, panel, panel_radius, surface,
    surface_hover, text_color, text_secondary,
};
use crate::transport::{play_glyph, skip_glyph};
use crate::ui::{col, div, icon, id, row, text_raw, El, Id, Ui};
use crate::widgets::{bounce, hover};

pub(crate) const MIN_W: f32 = 220.0;
pub(crate) const MIN_H: f32 = 80.0;
pub(crate) const MAX_W: f32 = 560.0;
pub(crate) const MAX_H: f32 = 560.0;
pub(crate) const SQUARE_MIN_H: f32 = 156.0;

const CAPSULE_BG: Color = Color::rgba(16.0 / 255.0, 16.0 / 255.0, 18.0 / 255.0, 0.78);
const VOL_HUD_SECS: f32 = 1.25;
const VOL_HUD_FADE: f32 = 0.20;
const VOL_STEP: f32 = 0.05;

pub(crate) fn is_square(_w: f32, h: f32) -> bool {
    h >= SQUARE_MIN_H
}

fn should_wheel_adjust_volume(lyrics_open: bool, square: bool) -> bool {
    !(lyrics_open && square)
}

pub(crate) fn clamp_size(w: f32, h: f32) -> (f32, f32) {
    let cw = if w.is_finite() { w.clamp(MIN_W, MAX_W) } else { super::settings_prefs::MINI_DEFAULT_BAR.0 };
    let ch = if h.is_finite() { h.clamp(MIN_H, MAX_H) } else { super::settings_prefs::MINI_DEFAULT_BAR.1 };
    (cw, ch)
}

// remaining time until the floating volume pill finishes fading out, so idle miniplayer stays at 0 FPS
pub(crate) fn volume_hud_hide_in(shell: &Shell, time: f32) -> Option<f32> {
    volume_hud_remaining(shell.mini_volume_at, time)
}

fn volume_hud_remaining(shown_at: f32, time: f32) -> Option<f32> {
    if shown_at <= 0.0 {
        return None;
    }
    let left = (VOL_HUD_SECS + VOL_HUD_FADE + 0.05) - (time - shown_at);
    (left > 0.0).then_some(left)
}

pub(super) fn clicks(shell: &mut Shell, ui: &Ui, w: f32, h: f32) {
    if ui.clicked(id("mini-play")) {
        shell.toggle_play();
    }
    if ui.clicked(id("mini-prev")) {
        shell.previous();
    }
    if ui.clicked(id("mini-next")) {
        shell.next();
    }
    if ui.clicked(id("mini-like")) {
        shell.toggle_like();
    }
    if ui.clicked(id("mini-lyrics")) {
        shell.toggle_mini_lyrics(w, h);
    }
    if ui.clicked(id("mini-pin")) {
        shell.toggle_mini_pin();
    }
    if ui.clicked(id("mini-shape")) {
        shell.toggle_mini_shape(w, h);
    }
    if ui.clicked(id("mini-expand")) {
        shell.close_mini_player(true);
    }
}

pub(super) fn draw(
    shell: &mut Shell,
    ui: &mut Ui,
    scene: &mut Scene,
    text_system: &mut TextSystem,
    w: f32,
    h: f32,
    time: f32,
    transparent: bool,
) {
    let window_hovered = ui.input.pointer.is_some_and(|(x, y)| x >= 0.0 && y >= 0.0 && x <= w && y <= h);
    let square = is_square(w, h);
    if window_hovered && should_wheel_adjust_volume(shell.mini_lyrics_open, square) {
        let scroll_y = ui.input.raw_scroll_y();
        if scroll_y.abs() > 0.01 {
            let step = (-scroll_y / 48.0) * VOL_STEP;
            let next = (shell.shown_volume() + step).clamp(0.0, 1.0);
            shell.set_mini_volume(next, time);
            shell.mini_volume_at = time;
        }
    }

    let anim = animations_enabled(&shell.settings);
    if square {
        if shell.mini_lyrics_open {
            draw_square_lyrics(shell, ui, scene, text_system, w, h, anim, transparent);
        } else {
            draw_square(shell, ui, scene, text_system, w, h, window_hovered, anim, transparent);
        }
    } else {
        draw_bar(shell, ui, scene, text_system, w, h, window_hovered, anim, transparent);
    }

    draw_volume_hud(shell, ui, scene, text_system, w, h, time, anim);
}

fn draw_bar(
    shell: &mut Shell,
    ui: &mut Ui,
    scene: &mut Scene,
    text_system: &mut TextSystem,
    w: f32,
    h: f32,
    window_hovered: bool,
    anim: bool,
    transparent: bool,
) {
    let song = shell.current.clone();
    let has_song = song.is_some();
    let liked = shell.current_liked();
    let url = song.as_ref().map_or("", |s| s.thumbnail.as_str());
    let scale = scene.scale();

    let bg = match shell.images.theme(url) {
        Some(theme) => panel().lerp(theme, 0.16),
        None => panel(),
    };
    let full = Rect::new(0.0, 0.0, w, h);
    let radius = if transparent { panel_radius() } else { 0.0 };
    scene.push_clip(full, radius);
    scene.fill(full, radius, bg);

    let art_s = (h - 38.0).clamp(40.0, 88.0);
    let cover = cover_fade::cover(ui, id("mini-bar-cover"), url, anim, |u| shell.images.get(&shell.backend, u, art_s, art_s, scale));
    let art_base = cover.stack(
        art_s,
        art_s,
        8.0,
        row()
            .radius(8.0)
            .center()
            .bg(surface())
            .stroke(1.0, border_subtle())
            .child(icon("music", 16.0, text_secondary())),
    );
    let buffering = shell.buffering();
    let breath = ui.flag(id("mini-buffering"), buffering, if anim { 0.3 } else { 0.0 });
    let pulse = 0.5 + 0.5 * (ui.time() * 4.0).sin();
    let art = div()
        .size(art_s, art_s)
        .no_shrink()
        .radius(8.0)
        .clip()
        .child(art_base)
        .child(div().absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).bg(Color::BLACK.with_alpha(breath * (0.3 + 0.25 * pulse))));

    let (title, subtitle, subtitle_color, title_color) = match &song {
        Some(s) => {
            let live_lyric = shell
                .mini_lyrics_open
                .then(|| lyrics::sung_text(&shell.lyrics, shell.lyrics_clock()))
                .flatten()
                .map(str::to_string);
            let sub = live_lyric.clone().unwrap_or_else(|| s.artist_names());
            let sub_color = if live_lyric.is_some() { accent() } else { text_secondary() };
            (s.title.clone(), sub, sub_color, text_color())
        }
        None => (
            crate::i18n::tr_str("Nothing playing").to_string(),
            crate::i18n::tr_str("Pick a song").to_string(),
            text_secondary(),
            text_secondary(),
        ),
    };

    let tools_alpha = 0.55 + 0.45 * ui.flag(id("mini-bar-tools"), window_hovered, if anim { 0.18 } else { 0.0 });
    let top_row = row()
        .w_full()
        .h(20.0)
        .px(8.0)
        .align_center()
        .justify_end()
        .gap(2.0)
        .opacity(tools_alpha)
        .child(utility_button(ui, id("mini-lyrics"), "lyrics", 20.0, shell.mini_lyrics_open, text_secondary(), text_color()))
        .child(utility_button(ui, id("mini-shape"), "grid", 20.0, false, text_secondary(), text_color()))
        .child(utility_button(ui, id("mini-pin"), "pin", 20.0, shell.mini_pinned, text_secondary(), text_color()))
        .child(utility_button(ui, id("mini-expand"), "expand", 20.0, false, text_secondary(), text_color()));

    let like_id = id("mini-like");
    let like_lit = hover(ui, like_id);
    let like_press = bounce(ui, like_id, 1.0, 0.90);
    let like_btn = row()
        .id(like_id)
        .size(28.0, 28.0)
        .radius(7.0)
        .center()
        .no_shrink()
        .bg(surface_hover().with_alpha(like_lit))
        .scale(like_press)
        .opacity(if has_song { 1.0 } else { 0.35 })
        .child(icon(
            if liked { "heartFilled" } else { "heart" },
            14.0,
            if liked { accent() } else { text_secondary().lerp(text_color(), like_lit) },
        ));

    let play_id = id("mini-play");
    let play_lit = hover(ui, play_id);
    let play_press = bounce(ui, play_id, 1.0, 0.92);
    let play_btn = row()
        .id(play_id)
        .size(32.0, 32.0)
        .radius(16.0)
        .center()
        .no_shrink()
        .bg(accent().with_alpha(0.92 + 0.08 * play_lit))
        .scale(play_press)
        .child(play_glyph(ui, play_id, shell.playing(), (12.0, 14.0), accent_ink()));

    let controls = row()
        .gap(3.0)
        .align_center()
        .no_shrink()
        .child_if(w >= 320.0, || like_btn)
        .child_if(w >= 260.0, || mini_skip_button(ui, id("mini-prev"), true, 28.0, text_secondary(), text_color(), surface_hover()))
        .child(play_btn)
        .child_if(w >= 260.0, || mini_skip_button(ui, id("mini-next"), false, 28.0, text_secondary(), text_color(), surface_hover()));

    let middle = row()
        .grow(1.0)
        .w_full()
        .px(10.0)
        .gap(10.0)
        .align_center()
        .child(art)
        .child(
            col()
                .grow(1.0)
                .w(0.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text_raw(title, bold(13.5, title_color).lines(1)))
                .child(text_raw(subtitle, font(11.5, subtitle_color).lines(1))),
        )
        .child(controls);

    let duration = shell.duration();
    let position = shell.shown_position();
    let progress = if duration > 0.0 { (position / duration) as f32 } else { 0.0 };
    let seek = id("mini-seek");
    let seek_lit = player::seek_lit(ui, seek, anim);
    let seek_row = row()
        .w_full()
        .h(12.0)
        .px(10.0)
        .align_center()
        .child(player::seek_track(seek, 12.0, 2.5, 2.0, progress, seek_lit, 0.16, 0.92));

    // root intentionally has no .id(...) so empty areas drag the OS window
    let root = col()
        .w_full()
        .h_full()
        .pad(3.0, 0.0, 3.0, 0.0)
        .child(top_row)
        .child(middle)
        .child(seek_row);
    ui.render(scene, text_system, root, full);
    scene.pop_clip();
    scene.stroke(full, radius, 1.0, border_subtle());
}

fn draw_square(
    shell: &mut Shell,
    ui: &mut Ui,
    scene: &mut Scene,
    text_system: &mut TextSystem,
    w: f32,
    h: f32,
    window_hovered: bool,
    anim: bool,
    transparent: bool,
) {
    let song = shell.current.clone();
    let has_song = song.is_some();
    let liked = shell.current_liked();
    let url = song.as_ref().map_or("", |s| s.thumbnail.as_str());
    let scale = scene.scale();
    let full = Rect::new(0.0, 0.0, w, h);
    let radius = if transparent { panel_radius() } else { 0.0 };

    scene.push_clip(full, radius);
    scene.fill(full, radius, surface());
    let cover = cover_fade::cover(ui, id("mini-sq-cover"), url, anim, |u| shell.images.get(&shell.backend, u, w, h, scale));
    let art = cover.stack(
        w,
        h,
        0.0,
        row()
            .center()
            .bg(surface())
            .child(icon("music", (w.min(h) * 0.22).clamp(28.0, 56.0), text_secondary())),
    );
    ui.render(scene, text_system, art, full);

    // permanent subtle bottom scrim so title & artist always stay legible
    let scrim_h = (h * 0.40).clamp(72.0, 148.0);
    scene.fill(Rect::new(0.0, h - scrim_h * 0.55, w, scrim_h * 0.55), 0.0, Color::BLACK.with_alpha(0.42));
    scene.fill(Rect::new(0.0, h - scrim_h, w, scrim_h * 0.45), 0.0, Color::BLACK.with_alpha(0.18));

    let seek = id("mini-seek");
    let hud_wanted = window_hovered || ui.input.down || !shell.playing() || ui.dragging(seek);
    let hud = ui.flag(
        id("mini-sq-hud"),
        hud_wanted,
        if !anim {
            0.0
        } else if hud_wanted {
            0.22
        } else {
            0.30
        },
    );

    if hud > 0.001 {
        scene.fill(full, 0.0, Color::BLACK.with_alpha(0.46 * hud));
    }

    let (title, artist) = match &song {
        Some(s) => (s.title.clone(), s.artist_names()),
        None => (crate::i18n::tr_str("Nothing playing").to_string(), crate::i18n::tr_str("Pick a song").to_string()),
    };
    let duration = shell.duration();
    let position = shell.shown_position();
    let progress = if duration > 0.0 { (position / duration) as f32 } else { 0.0 };

    if hud <= 0.01 {
        let rest_info = col()
            .w_full()
            .h_full()
            .justify_end()
            .child(
                col()
                    .w_full()
                    .pad(0.0, 12.0, 10.0, 12.0)
                    .gap(2.0)
                    .child(text_raw(title, bold(14.0, Color::WHITE).lines(1)))
                    .child(text_raw(artist, font(12.0, Color::WHITE.with_alpha(0.76)).lines(1))),
            );
        ui.render(scene, text_system, rest_info, full);
        scene.fill(Rect::new(0.0, h - 2.5, w, 2.5), 0.0, Color::WHITE.with_alpha(0.22));
        if progress > 0.001 {
            scene.fill(Rect::new(0.0, h - 2.5, (w * progress.clamp(0.0, 1.0)).max(2.5), 2.5), 0.0, Color::WHITE.with_alpha(0.94));
        }
        scene.pop_clip();
        scene.stroke(full, radius, 1.0, border_subtle());
        return;
    }

    let glass_on = blur_enabled(&shell.settings);
    let chip_bg = if glass_on { glass_tint() } else { CAPSULE_BG };

    let like_id = id("mini-like");
    let like_lit = hover(ui, like_id);
    let like_press = bounce(ui, like_id, 1.0, 0.90);
    let mut like_btn = row()
        .id(like_id)
        .size(30.0, 30.0)
        .radius(15.0)
        .center()
        .no_shrink()
        .bg(chip_bg.lerp(surface_hover(), 0.65 * like_lit))
        .stroke(1.0, border_glass())
        .scale(like_press)
        .opacity(if has_song { 1.0 } else { 0.40 })
        .child(icon(
            if liked { "heartFilled" } else { "heart" },
            14.0,
            if liked { accent() } else { Color::WHITE.with_alpha(0.84 + 0.16 * like_lit) },
        ));
    if glass_on {
        like_btn = like_btn.glass(GLASS_BLUR, GLASS_SATURATION);
    }

    let mut capsule = row()
        .gap(2.0)
        .pad(2.0, 3.0, 2.0, 3.0)
        .radius(15.0)
        .bg(chip_bg)
        .stroke(1.0, border_glass())
        .child(utility_button(ui, id("mini-lyrics"), "lyrics", 26.0, shell.mini_lyrics_open, Color::WHITE.with_alpha(0.80), Color::WHITE))
        .child(utility_button(ui, id("mini-shape"), "list", 26.0, false, Color::WHITE.with_alpha(0.80), Color::WHITE))
        .child(utility_button(ui, id("mini-pin"), "pin", 26.0, shell.mini_pinned, Color::WHITE.with_alpha(0.80), Color::WHITE))
        .child(utility_button(ui, id("mini-expand"), "expand", 26.0, false, Color::WHITE.with_alpha(0.80), Color::WHITE));
    if glass_on {
        capsule = capsule.glass(GLASS_BLUR, GLASS_SATURATION);
    }

    let top_bar = row()
        .w_full()
        .pad(10.0, 10.0, 0.0, 10.0)
        .align_center()
        .justify_between()
        .opacity(hud)
        .child(like_btn)
        .child(capsule);

    let play_id = id("mini-play");
    let play_lit = hover(ui, play_id);
    let play_press = bounce(ui, play_id, 1.04, 0.90);
    let play_btn = row()
        .id(play_id)
        .size(52.0, 52.0)
        .radius(26.0)
        .center()
        .no_shrink()
        .bg(accent().with_alpha(0.92 + 0.08 * play_lit))
        .shadow(6.0, 18.0, Color::BLACK.with_alpha(0.35 * hud))
        .scale(play_press)
        .child(play_glyph(ui, play_id, shell.playing(), (19.0, 22.0), accent_ink()));

    let prev_id = id("mini-prev");
    let next_id = id("mini-next");
    let center = row()
        .grow(1.0)
        .w_full()
        .align_center()
        .justify_center()
        .gap(14.0)
        .opacity(hud)
        .scale(0.94 + 0.06 * hud)
        .child(mini_skip_button(ui, prev_id, true, 38.0, Color::WHITE, Color::WHITE, Color::WHITE.with_alpha(0.16)))
        .child(play_btn)
        .child(mini_skip_button(ui, next_id, false, 38.0, Color::WHITE, Color::WHITE, Color::WHITE.with_alpha(0.16)));

    let seek_lit = player::seek_lit(ui, seek, anim);
    let time_pos = if has_song { clock(position) } else { "0:00".to_string() };
    let time_dur = if duration > 0.0 { clock(duration) } else { "0:00".to_string() };
    let bottom = col()
        .w_full()
        .pad(0.0, 12.0, 10.0, 12.0)
        .gap(2.0)
        .opacity(hud)
        .child(text_raw(title, bold(14.5, Color::WHITE).lines(1)))
        .child(text_raw(artist, font(12.0, Color::WHITE.with_alpha(0.78)).lines(1)))
        .child(div().w_full().pad(3.0, 0.0, 0.0, 0.0).child(player::seek_track(seek, 14.0, 3.0, 2.0, progress, seek_lit, 0.28, 0.96)))
        .child(
            row()
                .w_full()
                .justify_between()
                .child(text_raw(time_pos, font(11.0, Color::WHITE.with_alpha(0.74)).lines(1).align(Align::Left).tabular()))
                .child(text_raw(time_dur, font(11.0, Color::WHITE.with_alpha(0.74)).lines(1).align(Align::Right).tabular())),
        );

    let root = col().w_full().h_full().child(top_bar).child(center).child(bottom);
    ui.render(scene, text_system, root, full);
    scene.pop_clip();
    scene.stroke(full, radius, 1.0, border_subtle());
}

fn draw_square_lyrics(
    shell: &mut Shell,
    ui: &mut Ui,
    scene: &mut Scene,
    text_system: &mut TextSystem,
    w: f32,
    h: f32,
    anim: bool,
    transparent: bool,
) {
    let song = shell.current.clone();
    let has_song = song.is_some();
    let liked = shell.current_liked();
    let url = song.as_ref().map_or("", |s| s.thumbnail.as_str());
    let scale = scene.scale();
    let full = Rect::new(0.0, 0.0, w, h);
    let radius = if transparent { panel_radius() } else { 0.0 };

    scene.push_clip(full, radius);
    scene.fill(full, radius, panel());

    // soft cover backdrop beneath a dark veil so synced lyrics stay crisp
    let bg_cover = cover_fade::cover(ui, id("mini-sq-cover"), url, anim, |u| shell.images.get(&shell.backend, u, w, h, scale));
    let bg_art = bg_cover.stack(w, h, 0.0, div().bg(surface()));
    ui.render(scene, text_system, bg_art, full);
    let veil = match shell.images.theme(url) {
        Some(theme) => panel().lerp(theme, 0.14).with_alpha(0.86),
        None => panel().with_alpha(0.88),
    };
    scene.fill(full, radius, veil);
    scene.fill(full, radius, Color::BLACK.with_alpha(0.28));

    let glass_on = blur_enabled(&shell.settings);
    let chip_bg = if glass_on { glass_tint() } else { CAPSULE_BG };

    let thumb_cover = cover_fade::cover(ui, id("mini-lyr-thumb"), url, anim, |u| shell.images.get(&shell.backend, u, 28.0, 28.0, scale));
    let thumb = thumb_cover.stack(
        28.0,
        28.0,
        6.0,
        row().radius(6.0).center().bg(surface()).child(icon("music", 12.0, text_secondary())),
    );
    let (title, artist) = match &song {
        Some(s) => (s.title.clone(), s.artist_names()),
        None => (crate::i18n::tr_str("Nothing playing").to_string(), crate::i18n::tr_str("Pick a song").to_string()),
    };

    let mut capsule = row()
        .gap(2.0)
        .pad(2.0, 3.0, 2.0, 3.0)
        .radius(15.0)
        .bg(chip_bg)
        .stroke(1.0, border_glass())
        .child(utility_button(ui, id("mini-lyrics"), "lyrics", 24.0, true, Color::WHITE.with_alpha(0.82), Color::WHITE))
        .child(utility_button(ui, id("mini-shape"), "list", 24.0, false, Color::WHITE.with_alpha(0.82), Color::WHITE))
        .child(utility_button(ui, id("mini-pin"), "pin", 24.0, shell.mini_pinned, Color::WHITE.with_alpha(0.82), Color::WHITE))
        .child(utility_button(ui, id("mini-expand"), "expand", 24.0, false, Color::WHITE.with_alpha(0.82), Color::WHITE));
    if glass_on {
        capsule = capsule.glass(GLASS_BLUR, GLASS_SATURATION);
    }

    let header = row()
        .w_full()
        .h(46.0)
        .px(10.0)
        .gap(8.0)
        .align_center()
        .child(thumb.size(28.0, 28.0).no_shrink().radius(6.0).clip())
        .child(
            col()
                .grow(1.0)
                .w(0.0)
                .min_w(0.0)
                .gap(1.0)
                .child(text_raw(title, bold(12.5, text_color()).lines(1)))
                .child(text_raw(artist, font(11.0, text_secondary()).lines(1))),
        )
        .child(capsule);

    let look = lyrics::LyricsLook {
        view: id("mini-lyrics-scroll"),
        size: (w * 0.052).clamp(15.0, 19.5),
        gap: 9.0,
        pad: (12.0, 14.0, 16.0, 14.0),
        follow_at: 0.36,
        blur_step: 0.9,
        blur_enabled: element_blur_enabled(&shell.settings),
        high_bloom: high_bloom_enabled(&shell.settings),
        romanize: romanize_enabled(&shell.settings),
        animations: anim,
        bloom_shader: shell.lyrics_bloom.clone(),
        edge_fade: true,
    };
    if let Some(t) = lyrics::clicked_time(ui, &look, &shell.lyrics) {
        shell.seek_to_lyric(t);
    }
    let now = shell.lyrics_clock();
    let sung = lyrics::sung_line(&shell.lyrics, now);
    lyrics::follow(ui, &look, &shell.lyrics, sung);
    let lyrics_body = div()
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .child(lyrics::view(ui, &shell.lyrics, sung, &look, now));

    let duration = shell.duration();
    let position = shell.shown_position();
    let progress = if duration > 0.0 { (position / duration) as f32 } else { 0.0 };
    let seek = id("mini-seek");
    let seek_lit = player::seek_lit(ui, seek, anim);

    let like_id = id("mini-like");
    let like_lit = hover(ui, like_id);
    let like_press = bounce(ui, like_id, 1.0, 0.90);
    let like_btn = row()
        .id(like_id)
        .size(26.0, 26.0)
        .radius(7.0)
        .center()
        .no_shrink()
        .bg(surface_hover().with_alpha(like_lit))
        .scale(like_press)
        .opacity(if has_song { 1.0 } else { 0.35 })
        .child(icon(
            if liked { "heartFilled" } else { "heart" },
            13.0,
            if liked { accent() } else { text_secondary().lerp(text_color(), like_lit) },
        ));

    let play_id = id("mini-play");
    let play_lit = hover(ui, play_id);
    let play_press = bounce(ui, play_id, 1.0, 0.92);
    let play_btn = row()
        .id(play_id)
        .size(30.0, 30.0)
        .radius(15.0)
        .center()
        .no_shrink()
        .bg(accent().with_alpha(0.92 + 0.08 * play_lit))
        .scale(play_press)
        .child(play_glyph(ui, play_id, shell.playing(), (11.0, 13.0), accent_ink()));

    let time_pos = if has_song { clock(position) } else { "0:00".to_string() };
    let time_dur = if duration > 0.0 { clock(duration) } else { "0:00".to_string() };
    let footer = col()
        .w_full()
        .h(54.0)
        .px(10.0)
        .pad(2.0, 10.0, 6.0, 10.0)
        .gap(2.0)
        .child(player::seek_track(seek, 12.0, 2.5, 2.0, progress, seek_lit, 0.22, 0.94))
        .child(
            row()
                .w_full()
                .align_center()
                .justify_between()
                .child(like_btn)
                .child(
                    row()
                        .gap(4.0)
                        .align_center()
                        .child(mini_skip_button(ui, id("mini-prev"), true, 26.0, text_secondary(), text_color(), surface_hover()))
                        .child(play_btn)
                        .child(mini_skip_button(ui, id("mini-next"), false, 26.0, text_secondary(), text_color(), surface_hover())),
                )
                .child(
                    text_raw(format!("{time_pos} / {time_dur}"), font(10.5, text_secondary()).lines(1).align(Align::Right).tabular())
                        .no_shrink(),
                ),
        );

    let root = col().w_full().h_full().child(header).child(div().w_full().h(1.0).bg(border_subtle())).child(lyrics_body).child(footer);
    ui.render(scene, text_system, root, full);
    scene.pop_clip();
    scene.stroke(full, radius, 1.0, border_subtle());
}

fn draw_volume_hud(shell: &Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, w: f32, h: f32, time: f32, anim: bool) {
    let vol_on = shell.mini_volume_at > 0.0 && (time - shell.mini_volume_at) < VOL_HUD_SECS;
    let vis = ui.flag(id("mini-vol-hud"), vol_on, if anim { VOL_HUD_FADE } else { 0.0 });
    if vis <= 0.01 {
        return;
    }
    let level = shell.shown_volume().clamp(0.0, 1.0);
    let speaker = if level <= 0.001 { "mute" } else { "volume" };
    let label = format!("{}%", (level * 100.0).round() as i32);
    let pill_w = 82.0;
    let pill_h = 32.0;
    let rect = Rect::new((w - pill_w) * 0.5, (h - pill_h) * 0.5, pill_w, pill_h);
    let glass_on = blur_enabled(&shell.settings);
    let mut chip = row()
        .w_full()
        .h_full()
        .px(12.0)
        .gap(6.0)
        .center()
        .radius(pill_h * 0.5)
        .bg(if glass_on { glass_tint() } else { CAPSULE_BG })
        .stroke(1.0, border_glass())
        .shadow(6.0, 16.0, Color::BLACK.with_alpha(0.38 * vis))
        .opacity(vis)
        .child(icon(speaker, 14.0, text_color()))
        .child(text_raw(label, bold(12.5, text_color()).lines(1).tabular()));
    if glass_on {
        chip = chip.glass(GLASS_BLUR, GLASS_SATURATION);
    }
    ui.render(scene, text_system, chip, rect);
}

fn utility_button<'a>(ui: &mut Ui, me: Id, glyph: &'static str, size: f32, active: bool, fg: Color, fg_hot: Color) -> El<'a> {
    let lit = hover(ui, me);
    let press = bounce(ui, me, 1.0, 0.88);
    let color = if active { accent() } else { fg.lerp(fg_hot, lit) };
    row()
        .id(me)
        .size(size, size)
        .radius(size * 0.5)
        .center()
        .no_shrink()
        .bg(surface_hover().with_alpha(lit * if active { 1.0 } else { 0.85 }))
        .scale(press)
        .child(icon(glyph, (size * 0.50).clamp(11.0, 13.0), color))
}

fn mini_skip_button<'a>(ui: &mut Ui, me: Id, backwards: bool, size: f32, fg: Color, fg_hot: Color, hover_bg: Color) -> El<'a> {
    let lit = hover(ui, me);
    let press = bounce(ui, me, 1.0, 0.90);
    let pressed = ui.clicked(me);
    let glyph = skip_glyph(ui, me, backwards, pressed, (size * 0.52, size * 0.39), fg.lerp(fg_hot, lit));
    row()
        .id(me)
        .size(size, size)
        .radius(size * 0.5)
        .center()
        .no_shrink()
        .bg(hover_bg.with_alpha(hover_bg.a * lit))
        .scale(press)
        .child(glyph)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shape_threshold_switches_cleanly_at_square_min_h() {
        assert!(!is_square(380.0, 92.0));
        assert!(!is_square(300.0, 155.0));
        assert!(is_square(300.0, 156.0));
        assert!(is_square(300.0, 300.0));
    }

    #[test]
    fn clamp_size_bounds_and_handles_non_finite_values() {
        assert_eq!(clamp_size(100.0, 20.0), (MIN_W, MIN_H));
        assert_eq!(clamp_size(900.0, 900.0), (MAX_W, MAX_H));
        assert_eq!(clamp_size(f32::NAN, f32::INFINITY), super::super::settings_prefs::MINI_DEFAULT_BAR);
        assert_eq!(clamp_size(340.0, 280.0), (340.0, 280.0));
    }

    #[test]
    fn volume_hud_hide_in_returns_remaining_until_fade_finishes() {
        assert_eq!(volume_hud_remaining(0.0, 5.0), None);
        let rem = volume_hud_remaining(5.0, 5.5).expect("should be visible");
        assert!(rem > 0.9 && rem < 1.1);
        assert_eq!(volume_hud_remaining(5.0, 7.0), None);
    }

    #[test]
    fn wheel_volume_is_disabled_when_square_lyrics_are_open() {
        assert!(should_wheel_adjust_volume(false, false));
        assert!(should_wheel_adjust_volume(false, true));
        assert!(should_wheel_adjust_volume(true, false));
        assert!(!should_wheel_adjust_volume(true, true));
    }
}
