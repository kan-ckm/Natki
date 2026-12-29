// single-window miniplayer with responsive Compact Bar and Square Cover layouts

use super::player::{self, clock};
use super::settings_prefs::{animations_enabled, blur_enabled, element_blur_enabled, high_bloom_enabled, romanize_enabled};
use super::{cover_fade, lyrics, Shell};
use crate::gfx::{Align, Color, Fill, Rect, Scene, TextSystem};
use crate::theme::{
    bold, font, mono, accent, accent_ink, border_glass, border_subtle, DOCK_GLASS_BLUR, DOCK_GLASS_SATURATION, glass_tint, panel, panel_radius, surface,
    surface_hover, text_color, text_secondary,
};
use crate::transport::{play_glyph, skip_glyph};
use crate::ui::{col, div, droplet, icon, id, id_at, image, row, sub, text, text_raw, DropletStyle, El, Id, Ui};
use crate::widgets::{bounce, hover};

pub(crate) const MIN_W: f32 = 220.0;
pub(crate) const MIN_H: f32 = 68.0;
pub(crate) const MAX_W: f32 = 560.0;
pub(crate) const MAX_H: f32 = 560.0;
pub(crate) const SQUARE_MIN_H: f32 = 156.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum MiniTab {
    #[default]
    Lyrics,
    Queue,
}

const CAPSULE_BG: Color = Color::rgba(16.0 / 255.0, 16.0 / 255.0, 18.0 / 255.0, 0.78);
const LYRICS_OPEN_SECS: f32 = 0.50;
const LYRICS_CLOSE_SECS: f32 = 0.38;
const VOL_HUD_SECS: f32 = 1.25;
const VOL_HUD_FADE: f32 = 0.20;
const VOL_STEP: f32 = 0.05;

fn capsule_reserve_width(btn_size: f32, show_shape: bool) -> f32 {
    let count = if show_shape { 5.0 } else { 4.0 };
    // right margin + buttons + inter-button gaps + capsule px + gap to title text
    10.0 + count * btn_size + (count - 1.0) * 2.0 + 6.0 + 8.0
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct LayerOffsets {
    sheet_y: f32,
    header_dy: f32,
    capsule_dy: f32,
    body_dy: f32,
    body_alpha: f32,
    footer_dy: f32,
}

// synchronized bottom-up kinematics for the rising lyrics curtain, header/body/footer, and top-right option capsule
fn lyrics_layer_offsets(h: f32, lyr_t: f32, hud: f32) -> LayerOffsets {
    let t = lyr_t.clamp(0.0, 1.0);
    let inv = 1.0 - t;
    let body_travel = (h * 0.30).clamp(36.0, 96.0);
    LayerOffsets {
        sheet_y: h * inv,
        header_dy: inv * 26.0,
        capsule_dy: inv * (18.0 * (1.0 - hud.clamp(0.0, 1.0)) + 6.0),
        body_dy: inv * body_travel,
        body_alpha: ((t - 0.10) / 0.90).clamp(0.0, 1.0),
        footer_dy: inv * 24.0,
    }
}

// pre-composites black@black_alpha over veil so the feathered curtain edge never shows an alpha-doubling band
fn composite_curtain(veil: Color, black_alpha: f32) -> Color {
    let a = black_alpha + veil.a * (1.0 - black_alpha);
    if a <= 0.0001 {
        return Color::TRANSPARENT;
    }
    let scale = veil.a * (1.0 - black_alpha) / a;
    Color::rgba(veil.r * scale, veil.g * scale, veil.b * scale, a)
}

pub(crate) fn is_square(_w: f32, h: f32) -> bool {
    h >= SQUARE_MIN_H
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct MiniLyricsMetrics {
    compact: bool,
    size: f32,
    gap: f32,
    pad: (f32, f32, f32, f32),
    follow_at: f32,
    edge_fade: bool,
}

fn mini_lyrics_metrics(w: f32, h: f32) -> MiniLyricsMetrics {
    let body_h = (h - 46.0 - 54.0).max(0.0);
    let compact = w < 268.0 || body_h < 132.0;
    if !compact {
        let size = (w * 0.052).clamp(15.0, 19.5);
        let pad_right = (size * 1.15).max(20.0);
        let pad_bottom = (h * 0.32).clamp(48.0, 110.0);
        return MiniLyricsMetrics {
            compact: false,
            size,
            gap: 9.0,
            pad: (16.0, pad_right, pad_bottom, 14.0),
            follow_at: 0.36,
            edge_fade: true,
        };
    }
    let size = (w.min(body_h * 2.1) * 0.058).clamp(12.5, 15.0);
    let gap = (body_h * 0.055).clamp(5.0, 8.0);
    let pad_top = (body_h * 0.10).clamp(6.0, 12.0);
    let pad_right = (size * 1.05).max(14.0);
    let pad_bottom = (body_h * 0.30).clamp(16.0, 48.0);
    let follow_at = if body_h < 90.0 { 0.16 } else { 0.24 };
    MiniLyricsMetrics {
        compact: true,
        size,
        gap,
        pad: (pad_top, pad_right, pad_bottom, 10.0),
        follow_at,
        edge_fade: body_h >= 105.0,
    }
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
    if ui.clicked(id("mini-queue")) {
        shell.toggle_mini_queue(w, h);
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
    let panel_open = shell.mini_lyrics_open || shell.mini_queue_open;
    if window_hovered && should_wheel_adjust_volume(panel_open, square) {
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
        draw_square(shell, ui, scene, text_system, w, h, window_hovered, anim, transparent);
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

    let compact_h = h <= 80.0;
    let art_s = (h - if compact_h { 32.0 } else { 38.0 }).clamp(34.0, 84.0);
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

    let top_h = if compact_h { 18.0 } else { 20.0 };
    let tools_alpha = 0.55 + 0.45 * ui.flag(id("mini-bar-tools"), window_hovered, if anim { 0.18 } else { 0.0 });
    let top_row = row()
        .w_full()
        .h(top_h)
        .px(if compact_h { 6.0 } else { 8.0 })
        .align_center()
        .justify_end()
        .gap(2.0)
        .opacity(tools_alpha)
        .child(utility_button(ui, id("mini-lyrics"), "lyrics", top_h, shell.mini_lyrics_open, text_secondary(), text_color()))
        .child(utility_button(ui, id("mini-queue"), "queue", top_h, shell.mini_queue_open, text_secondary(), text_color()))
        .child(utility_button(ui, id("mini-shape"), "grid", top_h, false, text_secondary(), text_color()))
        .child(utility_button(ui, id("mini-pin"), "pin", top_h, shell.mini_pinned, text_secondary(), text_color()))
        .child(utility_button(ui, id("mini-expand"), "expand", top_h, false, text_secondary(), text_color()));

    let like_s = if compact_h { 24.0 } else { 28.0 };
    let like_id = id("mini-like");
    let like_lit = hover(ui, like_id);
    let like_press = bounce(ui, like_id, 1.0, 0.90);
    let like_btn = row()
        .id(like_id)
        .size(like_s, like_s)
        .radius(7.0)
        .center()
        .no_shrink()
        .bg(surface_hover().with_alpha(like_lit))
        .scale(like_press)
        .opacity(if has_song { 1.0 } else { 0.35 })
        .child(icon(
            if liked { "heartFilled" } else { "heart" },
            if compact_h { 13.0 } else { 14.0 },
            if liked { accent() } else { text_secondary().lerp(text_color(), like_lit) },
        ));

    let play_s = if compact_h { 28.0 } else { 32.0 };
    let play_id = id("mini-play");
    let play_lit = hover(ui, play_id);
    let play_press = bounce(ui, play_id, 1.0, 0.92);
    let play_btn = row()
        .id(play_id)
        .size(play_s, play_s)
        .radius(play_s * 0.5)
        .center()
        .no_shrink()
        .bg(accent().with_alpha(0.92 + 0.08 * play_lit))
        .scale(play_press)
        .child(play_glyph(ui, play_id, shell.playing(), if compact_h { (10.5, 12.5) } else { (12.0, 14.0) }, accent_ink()));

    let skip_s = if compact_h { 24.0 } else { 28.0 };
    let controls = row()
        .gap(if compact_h { 2.0 } else { 3.0 })
        .align_center()
        .no_shrink()
        .child_if(w >= 296.0, || like_btn)
        .child_if(w >= 250.0, || mini_skip_button(ui, id("mini-prev"), true, skip_s, text_secondary(), text_color(), surface_hover()))
        .child(play_btn)
        .child_if(w >= 250.0, || mini_skip_button(ui, id("mini-next"), false, skip_s, text_secondary(), text_color(), surface_hover()));

    let middle = row()
        .grow(1.0)
        .w_full()
        .px(if compact_h { 8.0 } else { 10.0 })
        .gap(if compact_h { 8.0 } else { 10.0 })
        .align_center()
        .child(art)
        .child(
            col()
                .grow(1.0)
                .w(0.0)
                .min_w(0.0)
                .gap(if compact_h { 1.0 } else { 2.0 })
                .child(text_raw(title, bold(if compact_h { 12.5 } else { 13.5 }, title_color).lines(1)))
                .child(text_raw(subtitle, font(if compact_h { 11.0 } else { 11.5 }, subtitle_color).lines(1))),
        )
        .child(controls);

    let duration = shell.duration();
    let position = shell.shown_position();
    let progress = if duration > 0.0 { (position / duration) as f32 } else { 0.0 };
    let seek = id("mini-seek");
    let seek_lit = player::seek_lit(ui, seek, anim);
    let seek_h = if compact_h { 10.0 } else { 12.0 };
    let seek_row = row()
        .w_full()
        .h(seek_h)
        .px(if compact_h { 8.0 } else { 10.0 })
        .align_center()
        .child(player::seek_track(seek, seek_h, 2.5, 2.0, progress, seek_lit, 0.16, 0.92));

    let root_pad = if compact_h { 2.0 } else { 3.0 };
    // root intentionally has no .id(...) so empty areas drag the OS window
    let root = col()
        .w_full()
        .h_full()
        .pad(root_pad, 0.0, root_pad, 0.0)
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
    let compact_sq = w < 268.0 || h < 268.0;

    let panel_open = shell.mini_lyrics_open || shell.mini_queue_open;
    let lyr_dur = if !anim {
        0.0
    } else if panel_open {
        LYRICS_OPEN_SECS
    } else {
        LYRICS_CLOSE_SECS
    };
    let lyr_t = ui.flag(id("mini-lyrics-open"), panel_open, lyr_dur);
    let cover_alpha = 1.0 - lyr_t;
    let live_cover = lyr_t < 0.5;

    let seek_id = id("mini-seek");
    let hud_wanted = window_hovered || ui.input.down || !shell.playing() || ui.dragging(seek_id);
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
    let offsets = lyrics_layer_offsets(h, lyr_t, hud);

    let (title, artist) = match &song {
        Some(s) => (s.title.clone(), s.artist_names()),
        None => (crate::i18n::tr_str("Nothing playing").to_string(), crate::i18n::tr_str("Pick a song").to_string()),
    };
    let duration = shell.duration();
    let position = shell.shown_position();
    let progress = if duration > 0.0 { (position / duration) as f32 } else { 0.0 };
    let time_pos = if has_song { clock(position) } else { "0:00".to_string() };
    let time_dur = if duration > 0.0 { clock(duration) } else { "0:00".to_string() };

    let glass_on = blur_enabled(&shell.settings);
    let chip_bg = if glass_on { glass_tint() } else { CAPSULE_BG };

    scene.push_clip(full, radius);
    scene.fill(full, radius, surface());

    // Layer 0: full-bleed cover art shared by both cover and lyrics states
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

    // Layer 1a: permanent cover bottom scrim + interactive HUD dimming, faded away as lyrics open
    if cover_alpha > 0.001 {
        let scrim_h = (h * 0.40).clamp(72.0, 148.0);
        scene.fill(Rect::new(0.0, h - scrim_h * 0.55, w, scrim_h * 0.55), 0.0, Color::BLACK.with_alpha(0.42 * cover_alpha));
        scene.fill(Rect::new(0.0, h - scrim_h, w, scrim_h * 0.45), 0.0, Color::BLACK.with_alpha(0.18 * cover_alpha));
        if hud > 0.001 {
            scene.fill(full, 0.0, Color::BLACK.with_alpha(0.46 * hud * cover_alpha));
        }
    }

    // Layer 2: cover resting info and interactive cover controls
    let rest_alpha = (1.0 - hud) * cover_alpha;
    if rest_alpha > 0.01 {
        let rest_info = col()
            .w_full()
            .h_full()
            .justify_end()
            .opacity(rest_alpha)
            .offset(0.0, 10.0 * lyr_t)
            .child(
                col()
                    .w_full()
                    .pad(0.0, 12.0, 10.0, 12.0)
                    .gap(2.0)
                    .child(text_raw(title.clone(), bold(if compact_sq { 13.5 } else { 14.0 }, Color::WHITE).lines(1)))
                    .child(text_raw(artist.clone(), font(if compact_sq { 11.5 } else { 12.0 }, Color::WHITE.with_alpha(0.76)).lines(1))),
            );
        ui.render(scene, text_system, rest_info, full);
        scene.fill(Rect::new(0.0, h - 2.5, w, 2.5), 0.0, Color::WHITE.with_alpha(0.22 * rest_alpha));
        if progress > 0.001 {
            scene.fill(Rect::new(0.0, h - 2.5, (w * progress.clamp(0.0, 1.0)).max(2.5), 2.5), 0.0, Color::WHITE.with_alpha(0.94 * rest_alpha));
        }
    }

    let cover_hud_alpha = hud * cover_alpha;
    if cover_hud_alpha > 0.01 {
        // distinct visual-only IDs while fading out so two live controls never share an Id in one frame
        let like_c = if live_cover { id("mini-like") } else { sub(id("mini-like"), 99) };
        let play_c = if live_cover { id("mini-play") } else { sub(id("mini-play"), 99) };
        let prev_c = if live_cover { id("mini-prev") } else { sub(id("mini-prev"), 99) };
        let next_c = if live_cover { id("mini-next") } else { sub(id("mini-next"), 99) };
        let seek_c = if live_cover { seek_id } else { sub(seek_id, 99) };

        let like_s = if compact_sq { 28.0 } else { 30.0 };
        let like_lit = hover(ui, like_c);
        let like_press = bounce(ui, like_c, 1.0, 0.90);
        let mut like_btn = row()
            .id(like_c)
            .size(like_s, like_s)
            .radius(like_s * 0.5)
            .center()
            .no_shrink()
            .bg(chip_bg.lerp(surface_hover(), 0.65 * like_lit))
            .stroke(1.0, border_glass())
            .scale(like_press)
            .opacity(if has_song { 1.0 } else { 0.40 })
            .child(icon(
                if liked { "heartFilled" } else { "heart" },
                if compact_sq { 13.0 } else { 14.0 },
                if liked { accent() } else { Color::WHITE.with_alpha(0.84 + 0.16 * like_lit) },
            ));
        if glass_on {
            like_btn = like_btn.refractive_glass(DOCK_GLASS_BLUR, DOCK_GLASS_SATURATION, 0.78);
        }

        // share the exact 46px header centerline with the top-right capsule while hovering the cover
        let top_left = row().w_full().h(46.0).px(10.0).align_center().offset(0.0, offsets.capsule_dy).child(like_btn);

        let play_s = if compact_sq { 44.0 } else { 52.0 };
        let play_lit = hover(ui, play_c);
        let play_press = bounce(ui, play_c, 1.04, 0.90);
        let play_btn = row()
            .id(play_c)
            .size(play_s, play_s)
            .radius(play_s * 0.5)
            .center()
            .no_shrink()
            .bg(accent().with_alpha(0.92 + 0.08 * play_lit))
            .shadow(6.0, 18.0, Color::BLACK.with_alpha(0.35 * cover_hud_alpha))
            .scale(play_press)
            .child(play_glyph(ui, play_c, shell.playing(), if compact_sq { (16.0, 19.0) } else { (19.0, 22.0) }, accent_ink()));

        let skip_s = if compact_sq { 34.0 } else { 38.0 };
        let center = row()
            .grow(1.0)
            .w_full()
            .align_center()
            .justify_center()
            .gap(if compact_sq { 10.0 } else { 14.0 })
            .scale(0.94 + 0.06 * hud)
            .child(mini_skip_button(ui, prev_c, true, skip_s, Color::WHITE, Color::WHITE, Color::WHITE.with_alpha(0.16)))
            .child(play_btn)
            .child(mini_skip_button(ui, next_c, false, skip_s, Color::WHITE, Color::WHITE, Color::WHITE.with_alpha(0.16)));

        let seek_lit = player::seek_lit(ui, seek_c, anim);
        let bottom = col()
            .w_full()
            .pad(0.0, 12.0, 10.0, 12.0)
            .gap(2.0)
            .child(text_raw(title.clone(), bold(if compact_sq { 13.5 } else { 14.5 }, Color::WHITE).lines(1)))
            .child(text_raw(artist.clone(), font(if compact_sq { 11.5 } else { 12.0 }, Color::WHITE.with_alpha(0.78)).lines(1)))
            .child(div().w_full().pad(3.0, 0.0, 0.0, 0.0).child(player::seek_track(seek_c, 14.0, 3.0, 2.0, progress, seek_lit, 0.28, 0.96)))
            .child(
                row()
                    .w_full()
                    .justify_between()
                    .child(text_raw(time_pos.clone(), mono(10.5, Color::WHITE.with_alpha(0.74)).lines(1).align(Align::Left)))
                    .child(text_raw(time_dur.clone(), mono(10.5, Color::WHITE.with_alpha(0.74)).lines(1).align(Align::Right))),
            );

        let cover_hud = col().w_full().h_full().opacity(cover_hud_alpha).offset(0.0, 14.0 * lyr_t).child(top_left).child(center).child(bottom);
        ui.render(scene, text_system, cover_hud, full);
    }

    // Layer 1b: rising dark lyrics curtain sweeping up from the bottom edge
    if lyr_t > 0.001 {
        let veil = match shell.images.theme(url) {
            Some(theme) => panel().lerp(theme, 0.14).with_alpha(0.86),
            None => panel().with_alpha(0.88),
        };
        let curtain = composite_curtain(veil, 0.28);
        let sy = offsets.sheet_y.max(0.0);
        let top_r = 20.0 * (1.0 - lyr_t);
        let feather = 28.0_f32.min(h * 0.22) * (1.0 - lyr_t);
        // extend past bottom by top_r so only the top corners round while clipped by `full`
        let curtain_clip = Rect::new(0.0, sy, w, (h - sy) + top_r);
        scene.push_clip(curtain_clip, top_r);
        if feather > 0.5 {
            scene.fill(
                Rect::new(0.0, sy, w, feather + 1.0),
                0.0,
                Fill::Linear {
                    from: (0.0, sy),
                    to: (0.0, sy + feather + 1.0),
                    start: curtain.with_alpha(0.0),
                    end: curtain,
                },
            );
            let solid_y = sy + feather;
            if solid_y < h {
                scene.fill(Rect::new(0.0, solid_y, w, (h - solid_y) + top_r), 0.0, curtain);
            }
        } else {
            scene.fill(curtain_clip, 0.0, curtain);
        }
        if lyr_t > 0.02 && lyr_t < 0.98 {
            let sheen = (lyr_t * (1.0 - lyr_t) * 4.0).clamp(0.0, 1.0);
            scene.fill(Rect::new(0.0, sy, w, 1.0), 0.0, Color::WHITE.with_alpha(0.08 * sheen));
        }
        scene.pop_clip();
    }

    let btn_size = if w < 268.0 { 23.0 - 1.0 * lyr_t } else { 26.0 - 2.0 * lyr_t };
    let show_shape = w >= 230.0;

    // Layer 3: drawer header, scrollable body (lyrics or queue), and footer rising in lockstep with the dark curtain
    if lyr_t > 0.01 {
        let like_l = if !live_cover { id("mini-like") } else { sub(id("mini-like"), 98) };
        let play_l = if !live_cover { id("mini-play") } else { sub(id("mini-play"), 98) };
        let prev_l = if !live_cover { id("mini-prev") } else { sub(id("mini-prev"), 98) };
        let next_l = if !live_cover { id("mini-next") } else { sub(id("mini-next"), 98) };
        let seek_l = if !live_cover { seek_id } else { sub(seek_id, 98) };

        let thumb_cover = cover_fade::cover(ui, id("mini-lyr-thumb"), url, anim, |u| shell.images.get(&shell.backend, u, 28.0, 28.0, scale));
        let thumb = thumb_cover.stack(
            28.0,
            28.0,
            6.0,
            row().radius(6.0).center().bg(surface()).child(icon("music", 12.0, text_secondary())),
        );
        // reserve exact right space for the floating top-right capsule so titles never collide
        let capsule_reserve = capsule_reserve_width(btn_size, show_shape);
        let header = col()
            .w_full()
            .opacity(lyr_t)
            .offset(0.0, offsets.header_dy)
            .child(
                row()
                    .w_full()
                    .h(46.0)
                    .pad(0.0, capsule_reserve, 0.0, 10.0)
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
                    ),
            )
            .child(div().w_full().h(1.0).bg(border_subtle()));

        let drawer_body = match shell.mini_last_tab {
            MiniTab::Lyrics => {
                let m = mini_lyrics_metrics(w, h);
                let look = lyrics::LyricsLook {
                    view: id("mini-lyrics-scroll"),
                    size: m.size,
                    gap: m.gap,
                    pad: m.pad,
                    follow_at: m.follow_at,
                    blur_step: 0.9,
                    blur_enabled: !m.compact && element_blur_enabled(&shell.settings),
                    high_bloom: high_bloom_enabled(&shell.settings),
                    romanize: romanize_enabled(&shell.settings),
                    animations: anim,
                    bloom_shader: (!m.compact).then(|| shell.lyrics_bloom.clone()).flatten(),
                    edge_fade: m.edge_fade,
                    compact: m.compact,
                };
                if !live_cover {
                    if let Some(t) = lyrics::clicked_time(ui, &look, &shell.lyrics) {
                        shell.seek_to_lyric(t);
                    }
                }
                let now = shell.lyrics_clock();
                let sung = lyrics::sung_line(&shell.lyrics, now);
                lyrics::follow(ui, &look, &shell.lyrics, sung);
                lyrics::view(ui, &shell.lyrics, sung, &look, now)
            }
            MiniTab::Queue => {
                if !live_cover {
                    if let Some(i) = (shell.index + 1..shell.queue.len()).take(50).find(|i| ui.clicked(id_at("mini-queue-row", *i))) {
                        shell.play_queued(i);
                    }
                }
                let upcoming: Vec<(usize, natki_core::youtube::models::SongItem)> =
                    shell.queue.iter().cloned().enumerate().skip(shell.index + 1).take(50).collect();
                let mut list = col().scroll_y(id("mini-queue-scroll")).grow(1.0).min_h(0.0).w_full().pad(6.0, 10.0, 8.0, 10.0).gap(2.0);
                if upcoming.is_empty() {
                    let msg = if has_song { "Finding what plays next..." } else { "Pick a song" };
                    list = list.child(text(msg, font(12.0, text_secondary()).line_height(1.4)).pad(6.0, 4.0, 0.0, 4.0));
                } else {
                    list = list.child(text("Up next", bold(11.0, text_secondary())).pad(2.0, 4.0, 4.0, 4.0));
                    for (i, next) in upcoming {
                        let me = id_at("mini-queue-row", i);
                        let h_row = hover(ui, me);
                        let art = match shell.covers(scale).get(&next.thumbnail, 32.0, 32.0) {
                            Some(c) => image(c).size(32.0, 32.0).radius(6.0),
                            None => row().size(32.0, 32.0).no_shrink().radius(6.0).center().bg(surface()).child(icon("music", 12.0, text_secondary())),
                        };
                        let artist_line = next.artist_names();
                        let r = row()
                            .id(me)
                            .p(5.0)
                            .radius(8.0)
                            .gap(8.0)
                            .align_center()
                            .bg(Color::WHITE.with_alpha(0.08 * h_row))
                            .child(art)
                            .child(
                                col()
                                    .grow(1.0)
                                    .w(0.0)
                                    .min_w(0.0)
                                    .gap(1.0)
                                    .child(text_raw(next.title, bold(12.0, text_color()).lines(1)))
                                    .child(text_raw(artist_line, font(10.5, text_secondary()).lines(1))),
                            );
                        list = list.child(r);
                    }
                }
                list
            }
        };
        let body_slot = div()
            .grow(1.0)
            .min_h(0.0)
            .w_full()
            .opacity(offsets.body_alpha)
            .offset(0.0, offsets.body_dy)
            .child(drawer_body);

        let seek_lit = player::seek_lit(ui, seek_l, anim);
        let like_lit = hover(ui, like_l);
        let like_press = bounce(ui, like_l, 1.0, 0.90);
        let like_btn = row()
            .id(like_l)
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

        let play_lit = hover(ui, play_l);
        let play_press = bounce(ui, play_l, 1.0, 0.92);
        let play_btn = row()
            .id(play_l)
            .size(30.0, 30.0)
            .radius(15.0)
            .center()
            .no_shrink()
            .bg(accent().with_alpha(0.92 + 0.08 * play_lit))
            .scale(play_press)
            .child(play_glyph(ui, play_l, shell.playing(), (11.0, 13.0), accent_ink()));

        let footer = col()
            .w_full()
            .h(54.0)
            .pad(2.0, 10.0, 6.0, 10.0)
            .gap(2.0)
            .opacity(lyr_t)
            .offset(0.0, offsets.footer_dy)
            .child(player::seek_track(seek_l, 12.0, 2.5, 2.0, progress, seek_lit, 0.22, 0.94))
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
                            .child(mini_skip_button(ui, prev_l, true, 26.0, text_secondary(), text_color(), surface_hover()))
                            .child(play_btn)
                            .child(mini_skip_button(ui, next_l, false, 26.0, text_secondary(), text_color(), surface_hover())),
                    )
                    .child(
                        text_raw(format!("{time_pos} / {time_dur}"), font(10.5, text_secondary()).lines(1).align(Align::Right).tabular())
                            .no_shrink(),
                    ),
            );

        let lyrics_root = col().w_full().h_full().child(header).child(body_slot).child(footer);
        ui.render(scene, text_system, lyrics_root, full);
    }

    // Layer 4: single continuous top-right option capsule anchored to the 46px header strip
    let capsule_alpha = hud.max(lyr_t);
    if capsule_alpha > 0.01 {
        let icon_fg = Color::WHITE.with_alpha(0.80 + 0.02 * lyr_t);
        let active_mini_tab_btn = if shell.mini_lyrics_open {
            Some(id("mini-lyrics"))
        } else if shell.mini_queue_open {
            Some(id("mini-queue"))
        } else {
            None
        };
        let tab_drop = droplet(ui, id("mini-tab-drop"), active_mini_tab_btn, None, DropletStyle::subtle(btn_size * 0.5));
        let tab_pair = row()
            .gap(2.0)
            .align_center()
            .child(tab_drop.layer)
            .child(tab_utility_button(ui, id("mini-lyrics"), "lyrics", btn_size, shell.mini_lyrics_open, tab_drop.active_drawn, icon_fg, Color::WHITE))
            .child(tab_utility_button(ui, id("mini-queue"), "queue", btn_size, shell.mini_queue_open, tab_drop.active_drawn, icon_fg, Color::WHITE));
        let mut capsule = row()
            .gap(2.0)
            .pad(2.0, 3.0, 2.0, 3.0)
            .radius(btn_size * 0.5 + 2.0)
            .bg(chip_bg)
            .stroke(1.0, border_glass())
            .child(tab_pair)
            .child_if(show_shape, || utility_button(ui, id("mini-shape"), "swap", btn_size, false, icon_fg, Color::WHITE))
            .child(utility_button(ui, id("mini-pin"), "pin", btn_size, shell.mini_pinned, icon_fg, Color::WHITE))
            .child(utility_button(ui, id("mini-expand"), "expand", btn_size, false, icon_fg, Color::WHITE));
        if glass_on {
            capsule = capsule.refractive_glass(DOCK_GLASS_BLUR, DOCK_GLASS_SATURATION, 0.78);
        }
        // wrap in a full-height column so ui.render doesn't stretch the row and center it vertically
        let capsule_overlay = col().w_full().h_full().child(
            row()
                .w_full()
                .h(46.0)
                .px(10.0)
                .justify_end()
                .align_center()
                .opacity(capsule_alpha)
                .offset(0.0, offsets.capsule_dy)
                .child(capsule),
        );
        ui.render(scene, text_system, capsule_overlay, full);
    }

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
        .child(text_raw(label, mono(12.0, text_color()).lines(1)));
    if glass_on {
        chip = chip.refractive_glass(DOCK_GLASS_BLUR, DOCK_GLASS_SATURATION, 0.78);
    }
    ui.render(scene, text_system, chip, rect);
}

fn tab_utility_button<'a>(ui: &mut Ui, me: Id, glyph: &'static str, size: f32, active: bool, drop_drawn: bool, fg: Color, fg_hot: Color) -> El<'a> {
    let lit = hover(ui, me);
    let act_t = ui.active_t(me, active);
    let press = bounce(ui, me, 1.0, 0.88);
    let color = fg.lerp(fg_hot, lit).lerp(accent(), act_t);
    let bg = if active && !drop_drawn {
        surface_hover().with_alpha(0.85)
    } else if active {
        Color::TRANSPARENT
    } else {
        surface_hover().with_alpha(lit * 0.85 * (1.0 - act_t))
    };
    row()
        .id(me)
        .size(size, size)
        .radius(size * 0.5)
        .center()
        .no_shrink()
        .bg(bg)
        .scale(press)
        .child(icon(glyph, (size * 0.50).clamp(11.0, 13.0), color))
}

fn utility_button<'a>(ui: &mut Ui, me: Id, glyph: &'static str, size: f32, active: bool, fg: Color, fg_hot: Color) -> El<'a> {
    let lit = hover(ui, me);
    let act_t = ui.active_t(me, active);
    let press = bounce(ui, me, 1.0, 0.88);
    let color = fg.lerp(fg_hot, lit).lerp(accent(), act_t);
    row()
        .id(me)
        .size(size, size)
        .radius(size * 0.5)
        .center()
        .no_shrink()
        .bg(surface_hover().with_alpha(lit * (0.85 + 0.15 * act_t)))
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
        assert!(!is_square(304.0, 74.0));
        assert!(!is_square(300.0, 155.0));
        assert!(is_square(300.0, 156.0));
        assert!(is_square(240.0, 240.0));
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

    #[test]
    fn lyrics_layer_offsets_rise_monotonically_and_settle_at_zero() {
        let start = lyrics_layer_offsets(300.0, 0.0, 0.0);
        let mid = lyrics_layer_offsets(300.0, 0.5, 0.0);
        let end = lyrics_layer_offsets(300.0, 1.0, 0.0);

        assert_eq!(start.sheet_y, 300.0);
        assert!(mid.sheet_y < start.sheet_y && end.sheet_y == 0.0);
        assert!(start.header_dy > mid.header_dy && mid.header_dy > end.header_dy && end.header_dy == 0.0);
        assert!(start.capsule_dy > mid.capsule_dy && mid.capsule_dy > end.capsule_dy && end.capsule_dy == 0.0);
        assert!(start.body_dy > mid.body_dy && mid.body_dy > end.body_dy && end.body_dy == 0.0);
        assert!(start.footer_dy > mid.footer_dy && mid.footer_dy > end.footer_dy && end.footer_dy == 0.0);
        assert_eq!(start.body_alpha, 0.0);
        assert!(mid.body_alpha > 0.0 && mid.body_alpha < 1.0);
        assert_eq!(end.body_alpha, 1.0);

        // hovered cover reduces capsule travel but keeps continuous upward glide with zero endpoint offset
        let hovered_start = lyrics_layer_offsets(300.0, 0.0, 1.0);
        let hovered_end = lyrics_layer_offsets(300.0, 1.0, 1.0);
        assert!(hovered_start.capsule_dy > 0.0 && hovered_start.capsule_dy < start.capsule_dy);
        assert_eq!(hovered_end.capsule_dy, 0.0);
    }

    #[test]
    fn composite_curtain_matches_two_stacked_fills() {
        let veil = Color::rgba(0.20, 0.30, 0.40, 0.86);
        let out = composite_curtain(veil, 0.28);
        let expected_a = 0.28 + 0.86 * (1.0 - 0.28);
        assert!((out.a - expected_a).abs() < 1e-5);
        assert!(out.r < veil.r && out.g < veil.g && out.b < veil.b);
    }

    #[test]
    fn capsule_reserve_width_scales_with_shape_button() {
        let r4 = capsule_reserve_width(24.0, false);
        let r5 = capsule_reserve_width(24.0, true);
        assert!(r5 > r4);
        assert!((r5 - r4 - 26.0).abs() < 1e-4);
        assert!(r4 > 4.0 * 24.0 + 18.0);
        assert!(r5 > 5.0 * 24.0 + 20.0);
    }

    #[test]
    fn mini_lyrics_metrics_switches_to_compact_only_for_small_windows() {
        let tiny = mini_lyrics_metrics(220.0, 156.0);
        assert!(tiny.compact);
        assert!(!tiny.edge_fade);
        assert!(tiny.pad.2 <= 48.0);
        assert!(tiny.size >= 12.5 && tiny.size <= 15.0);

        let narrow = mini_lyrics_metrics(250.0, 180.0);
        assert!(narrow.compact);

        let normal = mini_lyrics_metrics(300.0, 300.0);
        assert!(!normal.compact);
        assert!(normal.edge_fade);
        assert!((normal.size - (300.0 * 0.052)).abs() < 1e-4);
        assert_eq!(normal.follow_at, 0.36);
    }
}
