// the full player, the cover (or a live animated one) either melting edge to edge into the warped wash or sitting as a square card, roomy lyrics with romanisation, shuffle and repeat, and controls that hide themselves

use super::cover_fade;
use super::player_focus;
use super::player_square::{self, Card};
use super::settings_prefs::{animations_enabled, blur_enabled, element_blur_enabled, floating_island_enabled, high_bloom_enabled, player_visualizer_enabled, pref_bool, romanize_enabled, square_player};
use super::{lyrics, queue, volume, Shell};
use crate::gfx::{Backdrop, Color, Edge, Fill, ImageId, Layer, Mask, Rect, Scene, TextSystem};
use crate::theme::{bold, display, font, mono, accent, accent_ink, border_glass, border_subtle, glass_tint, surface, surface_hover, text_color, text_secondary, DOCK_GLASS_BLUR, DOCK_GLASS_SATURATION, HOVER};
use crate::transport::{play_glyph, skip_glyph};
use crate::ui::{col, div, droplet, icon, id, paint, row, sub, text, text_raw, Curve, DropletStyle, El, Id, Painter, Ui};
use crate::video::VideoEdgeColors;
use crate::widgets::{bounce, hover};
use std::f32::consts::PI;

// edge colors drift calmly over this duration and ignore tiny frame to frame changes like the phone's video mode
const VIDEO_AMBIENT_FADE_SECS: f32 = 1.4;
const VIDEO_AMBIENT_MIN_CHANGE: f32 = 0.04;
const VIDEO_AMBIENT_DEFAULT: Color = Color::hex(0x141416);

// eased edge colors sampled from the playing youtube video so the player backdrop adapts calmly without moving
pub(super) struct VideoAmbient {
    last_raw: Option<VideoEdgeColors>,
    from_left: Color,
    from_right: Color,
    from_bottom: Color,
    to_left: Color,
    to_right: Color,
    to_bottom: Color,
    start: f32,
}

impl Default for VideoAmbient {
    fn default() -> Self {
        Self {
            last_raw: None,
            from_left: VIDEO_AMBIENT_DEFAULT,
            from_right: VIDEO_AMBIENT_DEFAULT,
            from_bottom: VIDEO_AMBIENT_DEFAULT,
            to_left: VIDEO_AMBIENT_DEFAULT,
            to_right: VIDEO_AMBIENT_DEFAULT,
            to_bottom: VIDEO_AMBIENT_DEFAULT,
            start: 0.0,
        }
    }
}

impl VideoAmbient {
    pub(super) fn reset(&mut self) {
        *self = Self::default();
    }

    pub(super) fn follow(&mut self, next: VideoEdgeColors, time: f32) {
        if let Some(prev) = self.last_raw {
            if rgb_dist(prev.left, next.left) < VIDEO_AMBIENT_MIN_CHANGE
                && rgb_dist(prev.right, next.right) < VIDEO_AMBIENT_MIN_CHANGE
                && rgb_dist(prev.bottom, next.bottom) < VIDEO_AMBIENT_MIN_CHANGE
            {
                return;
            }
        }
        let (cur_l, cur_r, cur_b) = self.colors(time);
        self.last_raw = Some(next);
        self.from_left = cur_l;
        self.from_right = cur_r;
        self.from_bottom = cur_b;
        self.to_left = tone_edge(next.left, 0.22, 0.86);
        self.to_right = tone_edge(next.right, 0.19, 0.80);
        self.to_bottom = tone_edge(next.bottom, 0.17, 0.82);
        self.start = time;
    }

    pub(super) fn is_fading(&self, time: f32) -> bool {
        self.last_raw.is_some() && VIDEO_AMBIENT_FADE_SECS > 0.0 && (time - self.start) < VIDEO_AMBIENT_FADE_SECS
    }

    pub(super) fn colors(&self, time: f32) -> (Color, Color, Color) {
        let t = if VIDEO_AMBIENT_FADE_SECS <= 0.0 {
            1.0
        } else {
            Curve::FastOutSlowIn.at(((time - self.start) / VIDEO_AMBIENT_FADE_SECS).clamp(0.0, 1.0))
        };
        (
            self.from_left.lerp(self.to_left, t),
            self.from_right.lerp(self.to_right, t),
            self.from_bottom.lerp(self.to_bottom, t),
        )
    }
}

fn rgb_dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    (a[0] - b[0]).abs().max((a[1] - b[1]).abs()).max((a[2] - b[2]).abs())
}

// keeps the video edge hue while holding lightness calm so white lyrics and controls always read cleanly
fn tone_edge(rgb: [f32; 3], max_lightness: f32, sat_scale: f32) -> Color {
    let (r, g, b) = (rgb[0].clamp(0.0, 1.0), rgb[1].clamp(0.0, 1.0), rgb[2].clamp(0.0, 1.0));
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) * 0.5;
    let d = max - min;
    let s = if d < 1e-5 { 0.0 } else { d / (1.0 - (2.0 * l - 1.0).abs()) };
    let h = if d < 1e-5 {
        0.0
    } else if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    } * 60.0;
    let s = (s * sat_scale).clamp(0.0, 0.72);
    let l = l.clamp(0.06, max_lightness);
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0).rem_euclid(2.0) - 1.0).abs());
    let (r1, g1, b1) = match h as u32 / 60 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c * 0.5;
    Color::rgba(r1 + m, g1 + m, b1 + m, 1.0)
}

pub(super) const OPEN_SECS: f32 = 0.62;
pub(super) const CLOSE_SECS: f32 = 0.48;

// the cover takes this much of the width, its last stretch fading and blurring into the wash
const COVER_FRAC: f32 = 0.475;
const DISSOLVE: f32 = 280.0;

// the phone's backdrop, the soft cover warped over the screen at 1.6x so its edges never show, under a 22% shade
pub(super) const WARP_ZOOM: f32 = 1.6;
pub(super) const WARP_SHADE: f32 = 0.22;

// an animated cover's blurred copy, flipped across the cover's right edge and gone by 85% of the way across (HorizontalCoverReflection)
const MIRROR_STRENGTH: f32 = 0.9;
const MIRROR_FADE_END: f32 = 0.85;

// the lyrics column starts here, with generous right padding inside so 1.06x active scale and blur never clip a glyph
pub(super) const LYRICS_FROM: f32 = 0.545;

// the phone's landscape shades (FlagshipLandscape.kt), 22% more black from the dissolve on and up to 26% more again when the cover is white
const PANEL_SHADE: f32 = 0.22;
const GLARE_SHADE: f32 = 0.26;
const TITLE_GLARE: f32 = 0.30;

// seconds after leaving the player controls area while playing before the buttons tuck away and the seek bar settles down
const CONTROLS_IDLE_SECS: f32 = 1.6;

// the bottom right stack's room, tall enough for the sleep badge, the open volume pill and the three buttons under it
const CORNER_HEIGHT: f32 = 360.0;

// tells the event loop when the player controls should wake up to auto-hide
pub(super) fn controls_hide_in(shell: &Shell, time: f32) -> Option<f32> {
    if !shell.playing()
        || shell.queue_open
        || shell.sheet.is_open()
        || shell.lyrics_menu.is_some()
        || shell.settings_ui.open
        || shell.full_progress.is_some()
        || shell.fp_controls_at <= 0.0
    {
        return None;
    }
    let left = CONTROLS_IDLE_SECS - (time - shell.fp_controls_at);
    (left > 0.0).then_some(left)
}

// what both cover looks read from the top of the frame
#[derive(Clone, Copy)]
pub(super) struct Stage<'a> {
    pub w: f32,
    pub h: f32,
    pub url: &'a str,
    pub song: Id,
    pub anim: bool,
    pub yt_active: bool,
    pub yt_fade: f32,
    pub edge_left: Color,
    pub edge_bottom: Color,
    pub controls_vis: f32,
}

// grows from the pill's own rectangle to the whole window, the panel rounds out mid flight and lands square with the content scaling along
pub(super) fn draw(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, w: f32, h: f32, open: f32, from: Rect, time: f32) {
    let full = Rect::new(0.0, 0.0, w, h);
    let moving = open < 0.999;
    if moving {
        scene.fill(full, 0.0, Color::BLACK.with_alpha(0.6 * open));
        let lerp = |a: f32, b: f32| a + (b - a) * open;
        let rect = Rect::new(lerp(from.x, 0.0), lerp(from.y, 0.0), lerp(from.w, w), lerp(from.h, h));
        let radius = from.h * 0.5 * (1.0 - open) + 34.0 * (PI * open).sin();
        let scale = (rect.w / w).max(rect.h / h);
        let offset = (rect.x + (rect.w - w * scale) * 0.5, rect.y + (rect.h - h * scale) * 0.5);
        scene.push_clip(rect, radius);
        scene.push_transform(scale, (0.0, 0.0), offset);
        scene.push_opacity((open * 3.0).min(1.0));
    }
    content(shell, ui, scene, text_system, w, h, time);
    if moving {
        scene.pop_opacity();
        scene.pop_transform();
        scene.pop_clip();
    }
}

fn content(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, w: f32, h: f32, time: f32) {
    let s = scene.scale();
    let full = Rect::new(0.0, 0.0, w, h);
    let url = shell.current.as_ref().map(|song| song.thumbnail.clone()).unwrap_or_default();
    let anim = animations_enabled(&shell.settings);

    // auto-hide transport buttons until hovered over the bottom-left player area (or paused/menu open), gliding the title & seek bar down cleanly when hidden
    let cw = w * COVER_FRAC;
    let square = square_player(&shell.settings);
    let card = Card::new(w, h);
    let pointer = ui.input.pointer;
    shell.fp_last_pointer = pointer;
    let hovering_player = pointer.is_some_and(|(x, y)| if square { card.near_info(x, y) } else { x < cw && y > h * 0.62 });
    let hovering_corners = pointer.is_some_and(|(x, y)| {
        (x > w - 220.0 && y > h - 240.0)
            || (x > w - 220.0 && y < 100.0)
            || (x < 148.0 && y < 100.0)
    });
    let keep_shown = hovering_player
        || ui.input.down
        || !shell.playing()
        || shell.queue_open
        || shell.sheet.is_open()
        || shell.lyrics_menu.is_some()
        || shell.settings_ui.open
        || shell.full_progress.is_some();
    if keep_shown || shell.fp_controls_at <= 0.0 {
        shell.fp_controls_at = time;
    }
    let controls_wanted = keep_shown || (time - shell.fp_controls_at) < CONTROLS_IDLE_SECS;
    let controls_vis = ui.anim(
        id("fp-controls-vis"),
        if controls_wanted { 1.0 } else { 0.0 },
        if !anim { 0.0 } else if controls_wanted { 0.30 } else { 0.48 },
        if controls_wanted { Curve::Ios } else { Curve::FastOutSlowIn },
    );
    let corner_wanted = controls_wanted || hovering_corners || volume::is_open(shell);
    let corner_vis = ui.anim(
        id("fp-corners-vis"),
        if corner_wanted { 1.0 } else { 0.0 },
        if !anim { 0.0 } else if corner_wanted { 0.24 } else { 0.45 },
        if corner_wanted { Curve::Ios } else { Curve::FastOutSlowIn },
    );

    let song = id(shell.current.as_ref().map(|s| s.id.as_str()).unwrap_or(""));
    let yt_active = shell.yt_video_image.is_some();
    let yt_fade = ui.flag(sub(id("fp-yt-bg-fade"), song), yt_active, if anim { 0.55 } else { 0.0 });
    let (edge_left, edge_right, edge_bottom) = shell.yt_ambient.colors(time);

    // step lock-free audio-reactive visualizer tap (zero CPU when off/paused/restricted)
    let vis_pref = player_visualizer_enabled(&shell.settings);
    let want_vis = shell.full_open && shell.playing() && vis_pref && anim && !shell.restricted;
    shell.player.set_spectrum_enabled(want_vis);
    let raw_spec = if want_vis { shell.player.spectrum() } else { ([0.0; crate::audio::spectrum::BANDS], 0.0, 0.0) };
    if shell.visualizer.step(raw_spec, shell.playing(), vis_pref && anim && !shell.restricted, ui.dt()) {
        ui.keep_drifting();
    }

    // album and animated cover wash runs when youtube video isn't fully covering the backdrop
    if yt_fade < 0.999 {
        wash(shell, ui, scene, super::WindowNow { w, h, time }, &url, anim);
        scene.fill(full, 0.0, Color::BLACK.with_alpha(WARP_SHADE));
    }
    // youtube video uses calm edge colors sampled from the live video instead of a moving cover warp
    if yt_fade > 0.001 {
        scene.fill(
            full,
            0.0,
            Fill::Linear {
                from: (0.0, 0.0),
                to: (w, 0.0),
                start: edge_left.with_alpha(yt_fade),
                end: edge_right.with_alpha(yt_fade),
            },
        );
        scene.fill(
            Rect::new(0.0, h * 0.42, w, h * 0.58),
            0.0,
            Fill::Linear {
                from: (0.0, h * 0.42),
                to: (0.0, h),
                start: Color::TRANSPARENT,
                end: edge_bottom.with_alpha(0.65 * yt_fade),
            },
        );
    }

    let stage = Stage { w, h, url: &url, song, anim, yt_active, yt_fade, edge_left, edge_bottom, controls_vis };
    let queue_column_allowed = !shell.fp_focus_mode;
    if shell.fp_focus_mode {
        player_focus::draw(shell, ui, scene, text_system, &stage);
    } else if square {
        player_square::draw(shell, ui, scene, text_system, &stage, &card);
    } else {
        dissolve_column(shell, ui, scene, text_system, &stage);
    }

    // the right side, big airy lyrics with romanisation, or the queue when it's toggled
    let swap = ui.flag(id("fp-queue-open"), shell.queue_open, if anim { 0.3 } else { 0.0 });
    let base_x = w * LYRICS_FROM;
    let base_w = (w - base_x - 20.0).max(200.0);
    let scale_pref = (shell.settings.lyrics_size as f32).clamp(0.8, 1.35);
    let size = ((w * 0.032).min(base_w * 0.078).clamp(24.0, 52.0) * scale_pref).clamp(22.0, 60.0);
    // symmetric horizontal padding keeps both left-aligned and right-aligned duet lines clear of the clip box at 1.06x active scale
    let pad_left = (base_w * 0.09).max(size * 1.15).max(48.0);
    let pad_right = (base_w * 0.10).max(size * 1.45).max(58.0);
    let extra_left = (pad_left - 16.0).max(0.0);
    let lyric_x = (base_x - extra_left).max(w * 0.485);
    let column = Rect::new(lyric_x, 0.0, (w - lyric_x - 16.0).max(200.0), h);
    if queue_column_allowed && swap < 0.999 {
        let look = lyrics::LyricsLook {
            view: id("fp-lyrics"),
            size,
            gap: size * 0.78,
            pad: (h * 0.20, pad_right, h * 0.54, pad_left),
            follow_at: if square { 0.42 } else { 0.34 },
            blur_step: size * 0.055,
            blur_enabled: shell.settings.lyrics_blur && element_blur_enabled(&shell.settings),
            high_bloom: high_bloom_enabled(&shell.settings),
            romanize: romanize_enabled(&shell.settings),
            animations: anim,
            bloom_shader: shell.lyrics_bloom.clone(),
            edge_fade: square,
            compact: false,
        };
        if let Some(t) = lyrics::clicked_time(ui, &look, &shell.lyrics) {
            shell.seek_to_lyric(t);
        }
        let now = shell.lyrics_clock();
        let sung = lyrics::sung_line(&shell.lyrics, now);
        lyrics::follow(ui, &look, &shell.lyrics, sung);
        let words = col().w_full().h_full().opacity(1.0 - swap).offset(0.0, -16.0 * swap).child(lyrics::view(ui, &shell.lyrics, sung, &look, now));
        ui.render(scene, text_system, words, column);
    }
    if queue_column_allowed && swap > 0.001 {
        let list = queue::view(shell, ui, s, h * 0.14, 150.0);
        ui.render(scene, text_system, col().w_full().h_full().opacity(swap).offset(0.0, 16.0 * (1.0 - swap)).child(list), column);
    }

    // close, fullscreen, Standard/Focus droplet toggle, and visualizer sitting top-left on Windows/Linux (top-right on macOS)
    let corner_alpha = if shell.fp_focus_mode { 0.55 + 0.45 * corner_vis } else { 0.28 + 0.72 * corner_vis };
    let glass_on = blur_enabled(&shell.settings);
    let close = top_disc(ui, id("fp-close"), "close", false, glass_on);
    let vis_btn = top_disc(ui, id("fp-visualizer"), "graphicEq", vis_pref, glass_on);
    let std_id = id("fp-mode-std");
    let foc_id = id("fp-mode-focus");
    let active_mode = if shell.fp_focus_mode { foc_id } else { std_id };
    let mode_drop = droplet(ui, id("fp-mode-drop"), Some(active_mode), None, DropletStyle::accent(999.0));
    let mode_pill = |ui: &mut Ui, me: Id, label: &'static str, on: bool| {
        let on_t = ui.active_t(me, on);
        let lit = hover(ui, me);
        let press = bounce(ui, me, 1.0, 0.95);
        let bg_btn = if on && !mode_drop.active_drawn {
            accent()
        } else if on {
            Color::TRANSPARENT
        } else {
            surface_hover().with_alpha(lit * (1.0 - on_t))
        };
        row()
            .id(me)
            .h(28.0)
            .px(11.0)
            .radius(999.0)
            .center()
            .bg(bg_btn)
            .scale(press)
            .child(text(label, bold(11.5, text_secondary().lerp(accent_ink(), on_t)).lines(1)))
    };
    let mut mode_capsule = row()
        .h(36.0)
        .p(4.0)
        .gap(2.0)
        .radius(18.0)
        .align_center()
        .bg(if glass_on { glass_tint() } else { surface() })
        .stroke(1.0, border_glass())
        .child(mode_drop.layer)
        .child(mode_pill(ui, std_id, "Standard", !shell.fp_focus_mode))
        .child(mode_pill(ui, foc_id, "Focus", shell.fp_focus_mode));
    if glass_on {
        mode_capsule = mode_capsule.refractive_glass(DOCK_GLASS_BLUR, DOCK_GLASS_SATURATION, 0.80);
    }
    let _ = border_subtle();
    if shell.mac {
        let top_bar = row()
            .gap(10.0)
            .align_center()
            .opacity(corner_alpha)
            .child(mode_capsule)
            .child(vis_btn)
            .child(top_disc(ui, id("fp-fullscreen"), "expand", shell.fullscreen, glass_on))
            .child(close);
        ui.render(scene, text_system, top_bar, Rect::new(w - 310.0 - 24.0, 24.0, 310.0, 36.0));
    } else {
        let top_bar = row()
            .gap(10.0)
            .align_center()
            .opacity(corner_alpha)
            .child(close)
            .child(top_disc(ui, id("fp-fullscreen"), "expand", shell.fullscreen, glass_on))
            .child(vis_btn)
            .child(mode_capsule);
        ui.render(scene, text_system, top_bar, Rect::new(24.0, 24.0, 310.0, 36.0));
    }

    // subtle mini-island status pill at bottom-center while controls are auto-hidden
    if !shell.fp_focus_mode && !shell.queue_open && controls_vis < 0.96 {
        let idle_a = (1.0 - controls_vis).clamp(0.0, 1.0);
        let sleep_badge = shell.sleep_timer.badge();
        let next_title = (shell.index + 1 < shell.queue.len()).then(|| shell.queue[shell.index + 1].title.clone());
        let label = match (sleep_badge, next_title) {
            (Some(b), _) => Some(("clock", b)),
            (None, Some(t)) => Some(("queueMusic", format!("{}: {t}", crate::i18n::tr_str("Up next")))),
            (None, None) => None,
        };
        if let Some((ic, words)) = label {
            let pid = id("fp-idle-island");
            let ph = hover(ui, pid);
            let mut pill = row()
                .id(pid)
                .h(30.0)
                .px(12.0)
                .gap(7.0)
                .max_w(300.0)
                .radius(15.0)
                .align_center()
                .bg(if glass_on { glass_tint() } else { surface() }.lerp(surface_hover(), ph * 0.6))
                .stroke(1.0, border_glass())
                .opacity(idle_a * (0.72 + 0.28 * ph))
                .child(icon(ic, 12.0, accent()))
                .child(text_raw(words, mono(10.5, text_color()).lines(1)));
            if glass_on {
                pill = pill.refractive_glass(DOCK_GLASS_BLUR, DOCK_GLASS_SATURATION, 0.72);
            }
            ui.render(scene, text_system, row().justify_center().child(pill), Rect::new((w - 320.0) * 0.5, h - 46.0, 320.0, 30.0));
        }
    }

    // while a phone is steered the speaker moves the phone's volume, and hides for an older phone that doesn't say its volume
    let speaker = shell.steered().is_none_or(|r| r.volume.is_some()).then(|| volume::control(shell, ui, anim));
    let corner = corner_buttons(shell, ui, speaker, glass_on).opacity(corner_alpha);
    ui.render(scene, text_system, corner, Rect::new(w - 220.0, h - 24.0 - CORNER_HEIGHT, 196.0, CORNER_HEIGHT));
}

// the edge to edge look, the cover filling its side and melting into the wash with a reflection under it and the song over its foot
fn dissolve_column(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, text_system: &mut TextSystem, stage: &Stage) {
    let Stage { w, h, url, song, anim, yt_active, yt_fade, edge_left, edge_bottom, controls_vis } = *stage;
    let (s, cw) = (scene.scale(), w * COVER_FRAC);
    // the artwork column, a sharp square cover (or live video) dissolving smoothly into the backdrop
    let glare = shell.images.glare(url);
    let still = cover_fade::cover(ui, id("fp-cover"), url, anim, |u| shell.images.get(&shell.backend, u, cw, cw, s));
    let live_canvas = shell.yt_video_image.or(shell.canvas_image);
    let canvas_fade = ui.flag(sub(id("fp-canvas-fade"), song), live_canvas.is_some(), if anim { 0.45 } else { 0.0 });
    let sq = cw.min(h * 0.74);
    if yt_fade < 0.999 {
        if let Some(soft) = shell.canvas_bg {
            draw_mirror(scene, soft, cw, sq, w, h, MIRROR_STRENGTH * canvas_fade * (1.0 - yt_fade));
        }
    }

    if live_canvas.is_some() || !still.is_empty() {
        let col_rect = Rect::new(0.0, 0.0, cw, h);
        let overlap = (sq * 0.14).clamp(48.0, 88.0);
        let top_rect = Rect::new(0.0, 0.0, cw, sq);
        let bot_y = (sq - overlap).max(0.0);
        let bot_rect = Rect::new(0.0, bot_y, cw, h - bot_y);

        scene.push_layer(Layer::new(col_rect).mask(Mask::linear((cw - DISSOLVE, 0.0), (cw, 0.0), 1.0, 0.0).eased()));

        // below youtube video, melt into its calm bottom edge color instead of a moving blurred reflection
        if yt_active {
            scene.fill(
                bot_rect,
                0.0,
                Fill::Linear {
                    from: (0.0, bot_rect.y),
                    to: (0.0, h),
                    start: edge_bottom,
                    end: edge_left.lerp(edge_bottom, 0.55),
                },
            );
        } else {
            scene.push_layer(Layer::new(bot_rect).blur(32.0));
            let flipped = [0.0, 1.0, 1.0, 0.22];
            match live_canvas {
                Some(cv) => scene.image_uv(cv, bot_rect, flipped, 0.0, 1.0),
                None => still.draw_uv(scene, bot_rect, flipped, 0.0, 1.0),
            }
            scene.pop_layer();
        }

        // the sharp square cover or video on top, its bottom edge eased gently into what's below
        scene.push_layer(Layer::new(top_rect).mask(Mask::linear((0.0, sq - overlap), (0.0, sq), 1.0, 0.0).eased()));
        if canvas_fade < 0.999 {
            still.draw(scene, top_rect, 0.0, 1.0);
        }
        if let Some(cv) = live_canvas {
            if canvas_fade > 0.001 {
                scene.image(cv, top_rect, 0.0, canvas_fade);
            }
        }
        scene.pop_layer();

        // progressive blur across the lower transition so artwork dissolves silkily behind the controls
        let seam_h = (sq * 0.30).clamp(96.0, 175.0);
        if !yt_active {
            let prog_y = (sq - seam_h).max(0.0);
            let prog_rect = Rect::new(0.0, prog_y, cw, h - prog_y);
            scene.backdrop(Backdrop::progressive(prog_rect, 38.0, Edge::Bottom).ramp(0.62));
        }

        // subtle readability shade over the lower controls region
        let foot = Rect::new(0.0, (sq - seam_h * 0.5).max(0.0), cw, h - (sq - seam_h * 0.5).max(0.0));
        scene.fill(
            foot,
            0.0,
            Fill::Linear { from: (0.0, foot.y), to: (0.0, h), start: Color::TRANSPARENT, end: Color::BLACK.with_alpha(if yt_active { 0.44 } else { 0.56 }) },
        );
        if !yt_active && glare > 0.004 {
            let dark = Color::BLACK.with_alpha(TITLE_GLARE * glare);
            scene.fill(foot, 0.0, Fill::Linear { from: (0.0, foot.y), to: (0.0, h * 0.72), start: Color::TRANSPARENT, end: dark });
        }
        scene.pop_layer();

        // soft right edge progressive blur melting the cover into the lyrics backdrop
        if !yt_active {
            let band = Backdrop::progressive(Rect::new(cw - DISSOLVE - 50.0, 0.0, DISSOLVE + 110.0, h), 54.0, Edge::Right);
            scene.backdrop(band.mask(Mask::linear((cw, 0.0), (cw + 60.0, 0.0), 1.0, 0.0)));
        }
    }

    // the panel shade and the glare guard as one gradient, clear where the dissolve starts and held from the cover's edge to the window's
    let cover_panel = 1.0 - (1.0 - PANEL_SHADE) * (1.0 - GLARE_SHADE * glare);
    let panel = cover_panel * (1.0 - yt_fade) + 0.12 * yt_fade;
    let from = cw - DISSOLVE;
    scene.fill(Rect::new(from, 0.0, w - from, h), 0.0, Fill::Linear { from: (from, 0.0), to: (cw, 0.0), start: Color::TRANSPARENT, end: Color::BLACK.with_alpha(panel) });

    let info = info_block(shell, ui, cw, h, controls_vis);
    ui.render(scene, text_system, info, Rect::new(0.0, 0.0, cw, h));
}

// the soft cover warped over the whole window, the last song's wash staying underneath while the new one fades in over it
pub(super) fn wash(shell: &mut Shell, ui: &mut Ui, scene: &mut Scene, stage: super::WindowNow, url: &str, anim: bool) {
    let super::WindowNow { w, h, time } = stage;
    let full = Rect::new(0.0, 0.0, w, h);
    let s = scene.scale();
    let soft = cover_fade::cover(ui, id("fp-wash"), url, anim, |u| shell.images.soft(&shell.backend, u));
    let Some(warp_shader) = shell.warp.as_ref() else {
        scene.fill(full, 0.0, Color::hex(0x141414));
        return;
    };
    if soft.gap() > 0.001 {
        scene.fill(full, 0.0, Color::hex(0x141414));
    }
    let warp_t = if shell.settings.animated_backgrounds { time } else { 0.0 };
    // two quarter size passes only while a skip fades, one the rest of the time
    for (soft, alpha) in [soft.under, soft.over].into_iter().flatten() {
        let warp = warp_shader.effect().float2("resolution", w * s, h * s).float("time", warp_t).float("zoom", WARP_ZOOM).image_stretched("image", soft);
        scene.push_opacity(alpha);
        scene.shader_scaled(full, warp, 0.25);
        scene.pop_opacity();
    }
}

// round frosted glass disc over full-player backdrop
fn top_disc<'a>(ui: &mut Ui, me: Id, glyph: &'static str, active: bool, glass_on: bool) -> El<'a> {
    let lit = hover(ui, me);
    let act_t = ui.active_t(me, active);
    let press = bounce(ui, me, 1.0, 0.92);
    let idle_bg = if glass_on {
        glass_tint().lerp(Color::WHITE, 0.08 * lit)
    } else {
        surface().lerp(surface_hover(), lit)
    };
    let bg = idle_bg.lerp(accent(), act_t);
    let fg = text_color().lerp(accent_ink(), act_t);
    let mut disc = row()
        .id(me)
        .size(36.0, 36.0)
        .radius(18.0)
        .center()
        .no_shrink()
        .bg(bg)
        .stroke(1.0, border_glass().with_alpha(border_glass().a * (1.0 - act_t)))
        .scale(press)
        .child(icon(glyph, 15.0, fg));
    if glass_on && act_t < 0.99 {
        disc = disc.refractive_glass(DOCK_GLASS_BLUR, DOCK_GLASS_SATURATION, 0.80);
    }
    disc
}

// the moving cover's soft copy flipped across the cover's right edge, laid out like the column (square over a flipped stretch), one ramped quad each and no layer
fn draw_mirror(scene: &mut Scene, soft: ImageId, cw: f32, sq: f32, w: f32, h: f32, alpha: f32) {
    if alpha <= 0.002 {
        return;
    }
    // the fold sits where the cover starts to dissolve, so the cover fades out over its own reflection
    let x0 = cw - DISSOLVE;
    let reach = cw.min((w - x0) * MIRROR_FADE_END);
    let fade = Some(((x0 + reach, 0.0), (x0, 0.0)));
    scene.image_uv_ramped(soft, Rect::new(x0, 0.0, cw, sq), [1.0, 0.0, 0.0, 1.0], alpha, [fade, None]);
    scene.image_uv_ramped(soft, Rect::new(x0, sq, cw, h - sq), [1.0, 1.0, 0.0, 0.22], alpha, [fade, None]);
}

// shared inline Like + Download circular glass buttons for both dissolve and square full player modes
pub(super) fn action_discs<'a>(shell: &Shell, ui: &mut Ui, glass_on: bool) -> El<'a> {
    let song = shell.current.as_ref();
    let has_song = song.is_some();
    let liked = shell.current_liked();
    let is_local = song.is_some_and(|s| s.source.as_deref() == Some("local"));
    let is_downloading = song.is_some_and(|s| shell.offline_active.contains_key(&s.id));
    let is_downloaded = song.is_some_and(|s| shell.offline_ids.contains(&s.id) && !shell.offline_broken.contains(&s.id));

    let like_id = id("fp-like");
    let like_lit = hover(ui, like_id);
    let like_t = ui.active_t(like_id, liked);
    let like_press = bounce(ui, like_id, 1.0, 0.88);
    let mut like_btn = row()
        .id(like_id)
        .size(34.0, 34.0)
        .radius(17.0)
        .center()
        .no_shrink()
        .bg(if glass_on { glass_tint() } else { Color::WHITE.with_alpha(0.08) }.lerp(surface_hover(), like_lit * 0.8))
        .stroke(1.0, border_glass().lerp(accent().with_alpha(0.5), like_t))
        .scale(like_press)
        .opacity(if has_song { 1.0 } else { 0.35 })
        .child(icon(
            if liked { "heartFilled" } else { "heart" },
            15.0,
            if liked { accent() } else { Color::WHITE.with_alpha(0.76 + 0.22 * like_lit) },
        ));
    if glass_on {
        like_btn = like_btn.refractive_glass(DOCK_GLASS_BLUR, DOCK_GLASS_SATURATION, 0.70);
    }

    let dl_id = id("fp-download");
    let dl_lit = hover(ui, dl_id);
    let dl_press = bounce(ui, dl_id, 1.0, 0.88);
    let (dl_icon, dl_active) = if is_local || is_downloaded {
        ("check", true)
    } else if is_downloading {
        ("close", true)
    } else {
        ("download", false)
    };
    let mut dl_btn = row()
        .id(dl_id)
        .size(34.0, 34.0)
        .radius(17.0)
        .center()
        .no_shrink()
        .bg(if glass_on { glass_tint() } else { Color::WHITE.with_alpha(0.08) }.lerp(surface_hover(), dl_lit * 0.8))
        .stroke(1.0, border_glass().lerp(accent().with_alpha(0.45), if dl_active { 0.8 } else { 0.0 }))
        .scale(dl_press)
        .opacity(if has_song { 1.0 } else { 0.35 })
        .child(icon(
            dl_icon,
            15.0,
            if dl_active { accent() } else { Color::WHITE.with_alpha(0.76 + 0.22 * dl_lit) },
        ));
    if glass_on {
        dl_btn = dl_btn.refractive_glass(DOCK_GLASS_BLUR, DOCK_GLASS_SATURATION, 0.70);
    }
    row().gap(8.0).align_center().no_shrink().child(like_btn).child(dl_btn)
}

fn dsp_badges(shell: &Shell) -> Vec<&'static str> {
    let mut out = Vec::new();
    if pref_bool(&shell.settings, &["audioLab", "eq", "enabled"], false) {
        out.push("EQ");
    }
    if pref_bool(&shell.settings, &["audioLab", "spatial", "crossfeedEnabled"], false) {
        out.push("SPATIAL");
    }
    if pref_bool(&shell.settings, &["audioLab", "reverb", "enabled"], false) {
        out.push("REVERB");
    }
    if pref_bool(&shell.settings, &["audioLab", "eightD", "enabled"], false) {
        out.push("8D");
    }
    out
}

// song title (2-line hierarchy), clickable artist/album, inline Like & Download, progress bar with hover timestamp, and auto-hiding transport
fn info_block<'a>(shell: &mut Shell, ui: &mut Ui, cw: f32, h: f32, controls_vis: f32) -> El<'a> {
    let song = shell.current.clone();
    let glass_on = blur_enabled(&shell.settings);
    let source_tag = song.as_ref().map(|s| {
        let base = super::pill::source_badge_label(s.source.as_deref());
        match shell.stream_meta.as_ref() {
            Some(m) if !m.codec.is_empty() && s.source.as_deref() == Some("local") => format!("{base} · {}", m.codec.to_uppercase()),
            Some(m) if !m.codec.is_empty() => format!("{base} · {}", m.codec.to_uppercase()),
            _ => base.to_string(),
        }
    });
    let dsp_list = dsp_badges(shell);
    let (title, from, has_artist_link) = match &song {
        Some(s) => {
            let album = s.album.as_ref().map(|a| a.name.clone()).unwrap_or_default();
            let artists = s.artist_names();
            let sub_line = if album.is_empty() { artists } else { format!("{artists} · {album}") };
            let linked = s.artists.iter().any(|a| a.id.is_some());
            (s.title.clone(), sub_line, linked)
        }
        None => (crate::i18n::tr_str("Nothing playing").to_string(), crate::i18n::tr_str("Pick a song").to_string(), false),
    };
    let pad_x = (cw * 0.11).clamp(36.0, 96.0);
    let title_size = (cw * 0.042).clamp(22.0, 34.0);
    let (position, duration) = (shell.shown_position(), shell.duration());

    let line = seek_line(shell, ui, SEEK_H);
    let times = time_row(position, duration);

    // move both title/seek and transport down in lockstep so the seek bar can never overlap the buttons mid-transition
    let idle_settle = 58.0 * (1.0 - controls_vis);
    let transport_alpha = (controls_vis * controls_vis).clamp(0.0, 1.0);
    let transport = transport_row(shell, ui).margin(8.0, 0.0, 0.0, 0.0).opacity(transport_alpha).offset(0.0, idle_settle + 10.0 * (1.0 - controls_vis));

    let info_id = id("fp-song-info");
    let info_lit = if song.is_some() { hover(ui, info_id) } else { 0.0 };
    let info_press = if song.is_some() { bounce(ui, info_id, 1.0, 0.985) } else { 1.0 };
    let artist_id = id("fp-artist-link");
    let artist_lit = if has_artist_link { hover(ui, artist_id) } else { 0.0 };
    let vis_bars = shell.visualizer.bars;
    let vis_energy = shell.visualizer.energy();
    let vis_strip = (player_visualizer_enabled(&shell.settings) && vis_energy > 0.005).then(|| {
        paint(move |p: &mut Painter<'_>, r: Rect| {
            let dummy = player_focus::VisualizerState { bars: vis_bars, bass: 0.0, vocal: 0.0 };
            dummy.draw_strip(p.scene, r, 0.78, true);
        })
        .w(180.0)
        .h(18.0)
        .margin(0.0, 0.0, 8.0, 0.0)
    });

    let up_next_peek = (!shell.queue_open && shell.index + 1 < shell.queue.len() && controls_vis > 0.05).then(|| {
        let next_song = &shell.queue[shell.index + 1];
        let pid = id("fp-upnext-peek");
        let ph = hover(ui, pid);
        row()
            .id(pid)
            .h(22.0)
            .px(8.0)
            .gap(5.0)
            .max_w(190.0)
            .radius(999.0)
            .align_center()
            .no_shrink()
            .bg(Color::WHITE.with_alpha(0.08 + 0.08 * ph))
            .stroke(1.0, Color::WHITE.with_alpha(0.14))
            .opacity(controls_vis)
            .child(icon("queueMusic", 10.0, accent()))
            .child(text_raw(next_song.title.clone(), mono(9.5, Color::WHITE.with_alpha(0.84)).lines(1)))
    });

    let mut meta_row = row().w_full().gap(6.0).align_center().justify_between().margin(0.0, 0.0, 8.0, 0.0);
    let mut badges = row().gap(5.0).align_center().min_w(0.0);
    if let Some(tag) = source_tag {
        badges = badges.child(
            row()
                .px(8.0)
                .py(2.5)
                .radius(999.0)
                .no_shrink()
                .bg(Color::WHITE.with_alpha(0.10))
                .stroke(1.0, Color::WHITE.with_alpha(0.16))
                .child(text_raw(tag, mono(9.5, Color::WHITE.with_alpha(0.88)).lines(1))),
        );
    }
    for d in dsp_list {
        badges = badges.child(
            row()
                .px(6.5)
                .py(2.5)
                .radius(999.0)
                .no_shrink()
                .bg(accent().with_alpha(0.18))
                .stroke(1.0, accent().with_alpha(0.45))
                .child(text_raw(d, mono(9.0, accent()).lines(1))),
        );
    }
    meta_row = meta_row.child(badges).child_opt(up_next_peek);

    let title_block = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(3.0)
        .child(
            div()
                .id(info_id)
                .w_full()
                .pad(3.0, 8.0, 3.0, 8.0)
                .margin(-3.0, -8.0, -1.0, -8.0)
                .radius(10.0)
                .bg(Color::WHITE.with_alpha(0.09 * info_lit))
                .scale(info_press)
                .child(text(title, display(title_size, text_color()).lines(2)).w_full()),
        )
        .child(
            div()
                .id(artist_id)
                .w_full()
                .min_w(0.0)
                .child(text(
                    from,
                    font(14.5, Color::WHITE.with_alpha(0.68 + 0.28 * artist_lit)).lines(1),
                )),
        );

    let header_row = row()
        .w_full()
        .gap(12.0)
        .align_center()
        .child(title_block)
        .child(action_discs(shell, ui, glass_on).opacity(0.45 + 0.55 * controls_vis));

    col()
        .w_full()
        .h_full()
        .justify_end()
        .pad(0.0, pad_x, h * 0.055, pad_x)
        .child(
            col()
                .w_full()
                .offset(0.0, idle_settle)
                .child_opt(vis_strip)
                .child(meta_row)
                .child(header_row)
                .child(line.margin(14.0, 0.0, 0.0, 0.0))
                .child(times.margin(4.0, 0.0, 0.0, 0.0)),
        )
        .child(transport)
}

// shared seek bar track with hover/drag thickening and a circular thumb knob that is never clipped
pub(super) fn seek_track<'a>(seek: Id, height: f32, base_thick: f32, bump_thick: f32, progress: f32, lit: f32, track_alpha: f32, fill_alpha: f32) -> El<'a> {
    let frac = progress.clamp(0.0, 1.0);
    let thick = base_thick + bump_thick * lit;
    let bar = paint(move |p: &mut Painter<'_>, r: Rect| {
        let y = r.y + (r.h - thick) * 0.5;
        let rad = thick * 0.5;
        p.scene.fill(Rect::new(r.x, y, r.w, thick), rad, Color::WHITE.with_alpha(track_alpha));
        if frac > 0.001 {
            let fw = (r.w * frac).max(thick).min(r.w);
            p.scene.fill(Rect::new(r.x, y, fw, thick), rad, Color::WHITE.with_alpha(fill_alpha));
        }
        if lit > 0.02 {
            let thumb_r = 5.5 * lit;
            let cx = (r.x + r.w * frac).clamp(r.x + thumb_r, r.right() - thumb_r);
            let cy = r.y + r.h * 0.5;
            p.scene.fill(Rect::new(cx - thumb_r, cy - thumb_r, thumb_r * 2.0, thumb_r * 2.0), thumb_r, Color::WHITE);
        }
    })
    .w_full()
    .h_full();
    div().id(seek).h(height).w_full().child(bar)
}

// smooth hover/drag emphasis for seek tracks so quick clicks and releasing outside never snap abruptly
pub(super) fn seek_lit(ui: &mut Ui, seek: Id, anim: bool) -> f32 {
    let engaged = ui.hovered(seek) || ui.dragging(seek);
    ui.anim(sub(seek, 2), if engaged { 1.0 } else { 0.0 }, if anim { HOVER } else { 0.0 }, Curve::Ease)
}

// how tall the full player's own seek line is
pub(super) const SEEK_H: f32 = 26.0;

// how a seek wave is drawn in one place, pulse is how hard the bar at the playhead beats with the bass
pub(super) struct WaveLook {
    pub height: f32,
    pub idle: Color,
    // the colour of what has played
    pub sung: Color,
    pub lit: f32,
    pub pulse: f32,
}

// a wide bar gets more bars instead of fatter gaps, about this far apart
const WAVE_BARS: usize = 44;
const WAVE_STEP: f32 = 6.2;

fn wave_bars(width: f32) -> usize {
    ((width / WAVE_STEP).round() as usize).max(WAVE_BARS)
}

// a song's own silhouette, always the same for the same id, low at both ends
fn wave_height(seed: u32, i: usize, bars: usize) -> f32 {
    let mut x = seed ^ (i as u32).wrapping_mul(0x9e37_79b9);
    x = (x ^ (x >> 16)).wrapping_mul(0x7feb_352d);
    x = (x ^ (x >> 15)).wrapping_mul(0x846c_a68b);
    let rnd = ((x ^ (x >> 16)) >> 16) as f32 / 65535.0;
    let arch = 0.55 + 0.45 * (i as f32 / (bars - 1).max(1) as f32 * PI).sin();
    (0.28 + rnd * 0.72) * arch
}

fn song_seed(song: &str) -> u32 {
    song.bytes().fold(0x811c_9dc5u32, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193))
}

// the song as a waveform to scrub through, the same one in the dock and the full player
pub(super) fn seek_wave<'a>(seek: Id, song: &str, progress: f32, look: WaveLook) -> El<'a> {
    let seed = song_seed(song);
    let progress = progress.clamp(0.0, 1.0);
    let WaveLook { height, idle, sung, lit, pulse } = look;
    paint(move |p: &mut Painter<'_>, r: Rect| {
        let bars = wave_bars(r.w);
        let step = r.w / bars as f32;
        let bw = (step - 2.0).clamp(1.2, 3.0 + (height - 16.0).max(0.0) * 0.06);
        let max_h = (r.h - 2.0).max(6.0);
        let head = progress * bars as f32;
        for i in 0..bars {
            // the bar under the playhead fills up as it passes instead of flipping colour
            let filled = (head - i as f32).clamp(0.0, 1.0);
            let beat = if filled > 0.0 && filled < 1.0 { 1.0 + 0.24 * pulse.clamp(0.0, 1.0) } else { 1.0 };
            let bh = (max_h * wave_height(seed, i, bars) * (0.86 + 0.14 * lit) * beat).clamp(2.5, r.h);
            let x = r.x + i as f32 * step + (step - bw) * 0.5;
            p.scene.fill(Rect::new(x, r.y + (r.h - bh) * 0.5, bw, bh), bw * 0.5, idle.lerp(sung, filled));
        }
        if lit > 0.01 {
            let hx = (r.x + r.w * progress).clamp(r.x + 1.0, r.right() - 1.0);
            p.scene.fill(Rect::new(hx - 1.0, r.y, 2.0, r.h), 1.0, text_color().with_alpha(0.9 * lit));
        }
    })
    .id(seek)
    .h(height)
}

// the full player's seek line, a wave when the dock under it shows one, with the time under the pointer in a pill over it
pub(super) fn seek_line<'a>(shell: &Shell, ui: &mut Ui, height: f32) -> El<'a> {
    let (position, duration) = (shell.shown_position(), shell.duration());
    let progress = if duration > 0.0 { (position / duration) as f32 } else { 0.0 };
    let seek = id("fp-seek");
    let lit = seek_lit(ui, seek, animations_enabled(&shell.settings));
    let bar = if floating_island_enabled(&shell.settings) {
        let look = WaveLook { height, idle: Color::WHITE.with_alpha(0.26 + 0.12 * lit), sung: accent(), lit, pulse: shell.visualizer.bass };
        seek_wave(seek, shell.current.as_ref().map_or("idle", |s| s.id.as_str()), progress, look).w_full()
    } else {
        seek_track(seek, 16.0, 4.0, 2.0, progress, lit, 0.28, 1.0)
    };
    let preview = (lit > 0.05 && duration > 0.0)
        .then(|| {
            let r = ui.rect(seek)?;
            let (px, _) = ui.input.pointer?;
            let frac = ((px - r.x) / r.w.max(1.0)).clamp(0.0, 1.0);
            let label = clock(frac as f64 * duration);
            let x = (frac * r.w - 22.0).clamp(0.0, (r.w - 44.0).max(0.0));
            Some(
                row()
                    .absolute(Some(-24.0), None, None, Some(x))
                    .h(19.0)
                    .w(44.0)
                    .radius(999.0)
                    .center()
                    .bg(Color::BLACK.with_alpha(0.72 * lit))
                    .stroke(1.0, Color::WHITE.with_alpha(0.18 * lit))
                    .opacity(lit)
                    .child(text_raw(label, mono(9.5, Color::WHITE).lines(1))),
            )
        })
        .flatten();
    div().w_full().child(bar).child_opt(preview)
}

// how far in the song is and how long it runs, at either end of the seek line
pub(super) fn time_row<'a>(position: f64, duration: f64) -> El<'a> {
    row()
        .justify_between()
        .child(text_raw(clock(position), mono(12.0, Color::WHITE.with_alpha(0.76)).lines(1)))
        .child(text_raw(clock(duration), mono(12.0, Color::WHITE.with_alpha(0.76)).lines(1)))
}

// shuffle, previous, play, next and repeat in one row, the shell answers their clicks by id
pub(super) fn transport_row<'a>(shell: &Shell, ui: &mut Ui) -> El<'a> {
    let shuf_btn = mode_pill_button(ui, id("fp-shuffle"), "shuffle", shell.shuffle);
    let rep_btn = mode_pill_button(ui, id("fp-repeat"), shell.repeat.icon(), shell.repeat.is_on());

    let prev_id = id("fp-prev");
    let next_id = id("fp-next");
    let play_id = id("fp-play");
    let (went_back, went_on) = (ui.clicked(prev_id), ui.clicked(next_id));
    let prev_glyph = skip_glyph(ui, prev_id, true, went_back, (24.0, 17.0), Color::WHITE);
    let prev = round_button(ui, prev_id, prev_glyph, 44.0);
    let next_glyph = skip_glyph(ui, next_id, false, went_on, (24.0, 17.0), Color::WHITE);
    let next = round_button(ui, next_id, next_glyph, 44.0);
    let play_glyph = play_glyph(ui, play_id, shell.playing(), (20.0, 24.0), Color::WHITE);
    let play = round_button(ui, play_id, play_glyph, 54.0);
    row().justify_center().align_center().gap(18.0).child(shuf_btn).child(prev).child(play).child(next).child(rep_btn)
}

// shuffle and repeat beside prev and next, no disc at rest, a soft disc on hover and a bright icon with a dot when on
pub(super) fn mode_pill_button<'a>(ui: &mut Ui, me: Id, name: &'static str, on: bool) -> El<'a> {
    let h = hover(ui, me);
    let on_t = ui.active_t(me, on);
    let press = bounce(ui, me, 1.08, 0.88);
    let fg = Color::WHITE.with_alpha(0.56 + 0.42 * h).lerp(accent(), on_t);
    row()
        .id(me)
        .size(38.0, 38.0)
        .radius(19.0)
        .center()
        .no_shrink()
        .bg(Color::WHITE.with_alpha(0.11 * h * (1.0 - on_t) + (0.14 + 0.08 * h) * on_t))
        .scale(press)
        .child(icon(name, 17.0, fg))
        .child(div().absolute(None, None, Some(3.0), Some(17.0)).size(4.0, 4.0).radius(2.0).bg(accent()).opacity(on_t))
}

// a transport glyph on a disc that lights under the pointer and gives under a press
pub(super) fn round_button<'a>(ui: &mut Ui, me: Id, glyph: El<'a>, size: f32) -> El<'a> {
    let lit = hover(ui, me);
    let press = bounce(ui, me, 1.05, 0.90);
    row().id(me).size(size, size).radius(size * 0.5).center().no_shrink().bg(Color::WHITE.with_alpha(0.13 * lit)).scale(press).child(glyph)
}

// uniform bottom-right vertical glass dock (Volume, Lyrics, More, Queue) with frosted left hover tooltips
fn corner_buttons<'a>(shell: &Shell, ui: &mut Ui, speaker: Option<El<'a>>, glass_on: bool) -> El<'a> {
    let more = id("fp-more");
    let queue = id("fp-queue");
    let source = id("fp-lyrics-src");
    let disc = |ui: &mut Ui, me, name: &'static str, label: &'static str, on: bool| {
        let lit = hover(ui, me);
        let on_t = ui.active_t(me, on);
        let press = bounce(ui, me, 1.0, 0.92);
        let idle_bg = if glass_on {
            glass_tint().lerp(Color::WHITE, 0.08 * lit)
        } else {
            surface().lerp(surface_hover(), lit)
        };
        let bg = idle_bg.lerp(accent(), on_t);
        let mut el = row()
            .id(me)
            .size(36.0, 36.0)
            .radius(18.0)
            .center()
            .no_shrink()
            .bg(bg)
            .stroke(1.0, border_glass().with_alpha(border_glass().a * (1.0 - on_t)))
            .scale(press)
            .child(icon(name, 15.0, text_color().lerp(accent_ink(), on_t)));
        if glass_on && on_t < 0.99 {
            el = el.refractive_glass(DOCK_GLASS_BLUR, DOCK_GLASS_SATURATION, 0.80);
        }
        let tip = (lit > 0.02).then(|| {
            let mut chip = row()
                .h(24.0)
                .px(9.0)
                .radius(8.0)
                .center()
                .no_shrink()
                .bg(if glass_on { glass_tint() } else { surface() })
                .stroke(1.0, border_glass())
                .opacity(lit)
                .child(text(label, font(11.5, text_color()).lines(1)));
            if glass_on {
                chip = chip.refractive_glass(DOCK_GLASS_BLUR, DOCK_GLASS_SATURATION, 0.72);
            }
            chip
        });
        row().gap(8.0).align_center().child_opt(tip).child(el)
    };
    let sleep_badge = shell.sleep_timer.badge();
    let sleep_id = id("fp-sleep-badge");
    let sleep_lit = hover(ui, sleep_id);
    let mut buttons = col()
        .w_full()
        .h_full()
        .justify_end()
        .align_end()
        .gap(10.0);
    if let Some(badge) = sleep_badge {
        buttons = buttons.child(
            row()
                .id(sleep_id)
                .h(30.0)
                .px(11.0)
                .gap(6.0)
                .radius(15.0)
                .align_center()
                .bg(Color::WHITE.with_alpha(0.20 + 0.12 * sleep_lit))
                .child(icon("clock", 13.0, Color::WHITE))
                .child(text_raw(badge, mono(11.0, Color::WHITE))),
        );
    }
    if let Some(speaker) = speaker {
        buttons = buttons.child(speaker);
    }
    buttons
        .child(disc(ui, source, "lyrics", "Lyrics", shell.lyrics_menu.is_some()))
        .child(disc(ui, more, "more", "More", shell.sheet.is_open()))
        .child(disc(ui, queue, "queue", "Queue", shell.queue_open))
}

// seconds the way the player shows them, like 3 07
pub(super) fn clock(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}
