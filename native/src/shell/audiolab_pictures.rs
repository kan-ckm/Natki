// vivid procedural visual stages for Audio Lab and Tune Song (restrained dark glassmorphism, 0 FPS when off/idle/!anim)

use crate::audio::eq::{curve_db, EqSettings};
use crate::audio::limiter::LoudnessParams;
use crate::audio::reverb::{EightDParams, ReverbParams};
use crate::audio::spatial::SpatialParams;
use crate::audio::spectrum::BANDS;
use crate::audio::transport_fx::TransportEffect;
use crate::gfx::{Color, Rect};
use crate::theme::{accent, bg, border_subtle, panel, text_color, text_secondary, text_tertiary};
use crate::ui::{div, paint, Curve, El, Id, Painter, Ui};
use std::f32::consts::{PI, TAU};

#[derive(Clone, Copy)]
pub(crate) struct StageCtx {
    pub anim: bool,
    pub playing: bool,
    pub level: f32,
    pub bass: f32,
    pub spectrum: [f32; BANDS],
    pub time: f32,
}

pub(crate) fn stage_frame<'a>(h: f32, active: bool, child: El<'a>) -> El<'a> {
    let stage_bg = bg().lerp(panel(), 0.36);
    let edge = if active { accent().with_alpha(0.32) } else { border_subtle() };
    div()
        .w_full()
        .h(h)
        .radius(14.0)
        .bg(stage_bg)
        .stroke(1.0, edge)
        .clip()
        .child(child.w_full().h_full())
}

fn draw_line_seg(scene: &mut crate::gfx::Scene, x0: f32, y0: f32, x1: f32, y1: f32, r: f32, blur: f32, c: Color) {
    let dist = (x1 - x0).hypot(y1 - y0).max(0.01);
    let steps = ((dist / 1.8).ceil() as usize).clamp(1, 24);
    for s in 0..=steps {
        let t = s as f32 / steps as f32;
        let cx = x0 + (x1 - x0) * t;
        let cy = y0 + (y1 - y0) * t;
        scene.soft(Rect::new(cx - r, cy - r, r * 2.0, r * 2.0), r, blur, c);
    }
}

fn draw_ring(scene: &mut crate::gfx::Scene, cx: f32, cy: f32, radius: f32, thick: f32, c: Color, segs: usize, dashed: bool) {
    if !dashed {
        scene.stroke(
            Rect::new(cx - radius, cy - radius, radius * 2.0, radius * 2.0),
            radius,
            (thick * 1.45).max(1.1),
            c,
        );
        return;
    }
    let count = segs.max(4);
    let step = TAU / count as f32;
    let dash = step * 0.55;
    for i in 0..count {
        let a0 = i as f32 * step;
        draw_arc(scene, cx, cy, radius, a0, a0 + dash, thick, 0.35, c, 8);
    }
}

fn draw_arc(scene: &mut crate::gfx::Scene, cx: f32, cy: f32, radius: f32, start_ang: f32, end_ang: f32, thick: f32, blur: f32, c: Color, segs: usize) {
    let arc_len = radius * (end_ang - start_ang).abs();
    let step_px = (thick * 0.55).clamp(0.55, 0.9);
    let steps = ((arc_len / step_px).ceil() as usize).clamp(segs.max(16), 240);
    let feather = blur.clamp(0.25, 0.55);
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let tip = (t * 6.0).min((1.0 - t) * 6.0).clamp(0.0, 1.0);
        let a = start_ang + (end_ang - start_ang) * t;
        let x = cx + a.cos() * radius;
        let y = cy + a.sin() * radius;
        scene.soft(Rect::new(x - thick, y - thick, thick * 2.0, thick * 2.0), thick, feather, c.with_alpha(c.a * tip));
    }
}

fn eq_freq_u(freq: f32) -> f32 {
    ((freq.max(20.0) / 20.0).ln() / 1000.0f32.ln()).clamp(0.0, 1.0)
}

// 1. Upgraded Parametric EQ stage with live 24-band spectrum ghost bars behind the curve
pub(crate) fn eq_stage_picture<'a>(ui: &mut Ui, eq: EqSettings, ctx: StageCtx, detailed: bool) -> El<'a> {
    if ctx.anim && eq.enabled && ctx.playing {
        ui.keep_moving();
    }
    paint(move |p: &mut Painter<'_>, r: Rect| {
        let mid_y = r.y + r.h * 0.5;
        let pad_x = if detailed { 6.0 } else { 4.0 };
        let pad_y = if detailed { 8.0 } else { 6.0 };
        let w = (r.w - pad_x * 2.0).max(1.0);
        let h = (r.h - pad_y * 2.0).max(1.0);
        let ox = r.x + pad_x;
        let oy = r.y + pad_y;
        let my = oy + h * 0.5;

        if detailed {
            for frac in [0.25, 0.75] {
                p.scene.fill(Rect::new(ox, oy + h * frac, w, 1.0), 0.0, border_subtle().with_alpha(0.35));
            }
            for freq in [60.0f32, 230.0, 910.0, 3600.0, 14000.0] {
                let gx = ox + eq_freq_u(freq) * w;
                p.scene.fill(Rect::new(gx, oy, 1.0, h), 0.0, border_subtle().with_alpha(0.35));
            }
        }
        p.scene.fill(Rect::new(ox, my, w, 1.0), 0.0, text_tertiary().with_alpha(0.28));

        // subtle live spectrum ghost bars behind the curve while audio is playing
        if ctx.playing && ctx.level > 0.005 {
            let gap = 2.0;
            let bw = ((w - gap * (BANDS - 1) as f32) / BANDS as f32).max(1.5);
            let bar_col = if eq.enabled { accent().with_alpha(0.16) } else { text_secondary().with_alpha(0.12) };
            for (i, &mag) in ctx.spectrum.iter().enumerate() {
                let bh = (mag.clamp(0.0, 1.0) * h * 0.85).max(1.5);
                let bx = ox + i as f32 * (bw + gap);
                p.scene.fill(Rect::new(bx, oy + h - bh, bw, bh), bw * 0.4, bar_col);
            }
        }

        let samples = if detailed { 140 } else { 52 };
        let col_main = if eq.enabled { accent() } else { text_tertiary() };
        let flat_eq = EqSettings { preamp_db: 0.0, ..eq.clone() };
        let at_u = |u: f32| -> (f32, f32) {
            let freq = 20.0 * 1000.0f32.powf(u);
            let db = if eq.enabled { curve_db(&flat_eq, freq, 48_000.0).clamp(-15.0, 15.0) } else { 0.0 };
            (ox + u * w, my - (db / 16.0) * (h * 0.46))
        };
        let pts: Vec<(f32, f32)> = (0..samples).map(|i| at_u(i as f32 / (samples - 1) as f32)).collect();
        if detailed {
            let col_w = (w / (samples - 1) as f32) + 0.6;
            for &(x, y) in &pts {
                let dist = (y - my).abs();
                if dist > 0.6 {
                    p.scene.fill(Rect::new(x - col_w * 0.5, y.min(my), col_w, dist), 0.0, col_main.with_alpha(0.09));
                }
            }
        }
        let stroke_r = if detailed { 1.45 } else { 1.1 };
        if detailed && eq.enabled {
            for pair in pts.windows(2) {
                draw_line_seg(p.scene, pair[0].0, pair[0].1, pair[1].0, pair[1].1, stroke_r * 2.2, 3.0, accent().with_alpha(0.14));
            }
        }
        for pair in pts.windows(2) {
            draw_line_seg(p.scene, pair[0].0, pair[0].1, pair[1].0, pair[1].1, stroke_r, 0.45, col_main);
        }
        if detailed {
            for b in &eq.bands {
                if !b.enabled {
                    continue;
                }
                let (nx, ny) = at_u(eq_freq_u(b.freq));
                if eq.enabled {
                    p.scene.fill(Rect::new(nx - 5.0, ny - 5.0, 10.0, 10.0), 5.0, accent().with_alpha(0.22));
                    p.scene.fill(Rect::new(nx - 2.8, ny - 2.8, 5.6, 5.6), 2.8, accent());
                } else {
                    p.scene.fill(Rect::new(nx - 2.0, ny - 2.0, 4.0, 4.0), 2.0, text_tertiary());
                }
            }
        }
        let _ = mid_y;
    })
}

// 2. Loudness compressor & peak limiter mirrored waveform stage
pub(crate) fn loudness_picture<'a>(ui: &mut Ui, id: Id, params: LoudnessParams, ctx: StageCtx) -> El<'a> {
    let on_t = ui.anim(id, if params.enabled { 1.0 } else { 0.0 }, if ctx.anim { 0.30 } else { 0.0 }, Curve::Ios);
    let comp_t = ui.anim(crate::ui::sub(id, 1), params.compression, if ctx.anim { 0.20 } else { 0.0 }, Curve::Ios);
    let boost_t = ui.anim(crate::ui::sub(id, 2), params.boost_db / 6.0, if ctx.anim { 0.20 } else { 0.0 }, Curve::Ios);
    if ctx.anim && params.enabled && ctx.playing {
        ui.keep_moving();
    }
    paint(move |p: &mut Painter<'_>, r: Rect| {
        let cy = r.y + r.h * 0.5;
        let ceil = r.h * 0.38;
        let pad_x = 12.0;
        let span = (r.w - pad_x * 2.0).max(1.0);

        // peak limiter ceiling lines (-0.1 dBFS)
        let dash: f32 = 6.0;
        let gap = 5.0;
        let mut dx = r.x + pad_x;
        let ceil_col = accent().with_alpha(0.22 + 0.38 * on_t);
        while dx < r.right() - pad_x {
            let dw = dash.min(r.right() - pad_x - dx);
            p.scene.fill(Rect::new(dx, cy - ceil, dw, 1.0), 0.5, ceil_col);
            p.scene.fill(Rect::new(dx, cy + ceil, dw, 1.0), 0.5, ceil_col);
            dx += dash + gap;
        }

        let bars = 32usize;
        let step = span / bars as f32;
        let bw = (step * 0.58).max(2.0);
        let phase = if ctx.playing && params.enabled { ctx.time * 4.2 } else { 0.0 };
        let drive = if ctx.playing { (0.45 + ctx.level * 0.95).clamp(0.45, 1.25) } else { 0.85 };

        for i in 0..bars {
            let u = i as f32 / (bars - 1) as f32;
            let raw = (0.14 + 0.78 * ((u * 9.3 + phase).sin().abs().powf(1.5) * 0.65 + (u * 21.0 - phase * 0.7).cos().abs() * 0.35)) * drive;
            let lifted = (raw + (1.0 - raw) * 0.58 * comp_t * on_t) * (1.0 + 0.25 * boost_t * on_t);
            let clipped = lifted > 1.0;
            let shown = lifted.min(1.0);
            let bh = (shown * ceil * 2.0).max(3.0);
            let x = r.x + pad_x + i as f32 * step + (step - bw) * 0.5;
            let bar_col = if clipped && on_t > 0.1 {
                accent().with_alpha(0.95)
            } else {
                text_secondary().lerp(text_color(), on_t * 0.65).with_alpha(0.42 + 0.44 * shown)
            };
            p.scene.fill(Rect::new(x, cy - bh * 0.5, bw, bh), bw * 0.45, bar_col);
        }
    })
}

// 3. Spatial & Crossfeed top-down listener stage
pub(crate) fn spatial_picture<'a>(ui: &mut Ui, id: Id, params: SpatialParams, ctx: StageCtx) -> El<'a> {
    let active = !params.is_neutral();
    let on_t = ui.anim(id, if active { 1.0 } else { 0.0 }, if ctx.anim { 0.30 } else { 0.0 }, Curve::Ios);
    let cf_t = ui.anim(crate::ui::sub(id, 1), if params.crossfeed_enabled { 1.0 } else { 0.0 }, if ctx.anim { 0.28 } else { 0.0 }, Curve::Ios);
    let width_t = ui.anim(
        crate::ui::sub(id, 2),
        if params.mono { 0.0 } else { (params.width * 0.5).clamp(0.0, 1.0) },
        if ctx.anim { 0.28 } else { 0.0 },
        Curve::Ios,
    );
    if ctx.anim && active && ctx.playing {
        ui.keep_moving();
    }
    paint(move |p: &mut Painter<'_>, r: Rect| {
        let cx = r.x + r.w * 0.5;
        let cy = r.y + r.h * 0.58;
        let head_r = (r.h * 0.17).clamp(8.0, 15.0);
        let stage_r = (r.w * 0.36).min(r.h * 0.42);

        // mono-bass center pulse
        if params.mono_bass_hz >= 40.0 {
            let pulse = 1.0 + ctx.bass * 0.22;
            p.scene.soft(
                Rect::new(cx - head_r * 1.6 * pulse, cy - head_r * 1.6 * pulse, head_r * 3.2 * pulse, head_r * 3.2 * pulse),
                head_r * 1.6 * pulse,
                8.0,
                accent().with_alpha(0.14 + 0.14 * ctx.bass),
            );
        }

        // virtual speaker spread angle driven by stereo width (0 = centered mono)
        let angle = (width_t * 1.05).max(0.02);
        let l_ang = -PI * 0.5 - angle;
        let r_ang = -PI * 0.5 + angle;
        let lx = cx + l_ang.cos() * stage_r * 1.35;
        let ly = cy + l_ang.sin() * stage_r * 0.92;
        let rx = cx + r_ang.cos() * stage_r * 1.35;
        let ry = cy + r_ang.sin() * stage_r * 0.92;

        let l_gain = ((1.0 - params.balance) * 0.5).clamp(0.15, 1.0);
        let r_gain = ((1.0 + params.balance) * 0.5).clamp(0.15, 1.0);

        let ear_l = (cx - head_r * 1.15, cy);
        let ear_r = (cx + head_r * 1.15, cy);

        // faint direct sound paths
        draw_line_seg(p.scene, lx, ly, ear_l.0, ear_l.1, 0.9, 0.4, text_secondary().with_alpha(0.18 + 0.32 * l_gain));
        draw_line_seg(p.scene, rx, ry, ear_r.0, ear_r.1, 0.9, 0.4, text_secondary().with_alpha(0.18 + 0.32 * r_gain));

        // animated crossfeed arcs feeding each ear with the opposite speaker
        if cf_t > 0.02 {
            let flow = if ctx.playing { ctx.time * 1.2 } else { 0.0 };
            let feed_strength = (params.crossfeed_mix * (params.crossfeed_feed_db / 12.0)).clamp(0.25, 1.0) * cf_t;
            for k in 0..3 {
                let u = (flow + k as f32 / 3.0) % 1.0;
                let a_x = lx + (ear_r.0 - lx) * u;
                let a_y = ly + (ear_r.1 - ly) * u - (u * PI).sin() * head_r * 0.45;
                p.scene.soft(Rect::new(a_x - 2.2, a_y - 2.2, 4.4, 4.4), 2.2, 0.8, accent().with_alpha(0.75 * feed_strength));

                let b_x = rx + (ear_l.0 - rx) * u;
                let b_y = ry + (ear_l.1 - ry) * u - (u * PI).sin() * head_r * 0.45;
                p.scene.soft(Rect::new(b_x - 2.2, b_y - 2.2, 4.4, 4.4), 2.2, 0.8, accent().with_alpha(0.75 * feed_strength));
            }
        }

        // speaker dots
        let dot_r = 4.2 + ctx.level * 1.8 * on_t;
        p.scene.fill(Rect::new(lx - dot_r, ly - dot_r, dot_r * 2.0, dot_r * 2.0), dot_r, accent().with_alpha(0.35 + 0.65 * l_gain));
        p.scene.fill(Rect::new(rx - dot_r, ry - dot_r, dot_r * 2.0, dot_r * 2.0), dot_r, accent().with_alpha(0.35 + 0.65 * r_gain));

        // top-down head & ear cups
        draw_ring(p.scene, cx, cy, head_r, 1.05, text_color().with_alpha(0.65 + 0.25 * on_t), 28, false);
        p.scene.fill(Rect::new(ear_l.0 - 2.5, ear_l.1 - head_r * 0.45, 4.5, head_r * 0.9), 2.2, text_color().with_alpha(0.72));
        p.scene.fill(Rect::new(ear_r.0 - 2.0, ear_r.1 - head_r * 0.45, 4.5, head_r * 0.9), 2.2, text_color().with_alpha(0.72));
    })
}

// 4. Reverb acoustic room stage (minimal circular driver -> smooth circular wavefront arcs -> reflective wall)
pub(crate) fn reverb_picture<'a>(ui: &mut Ui, id: Id, params: ReverbParams, ctx: StageCtx) -> El<'a> {
    let on_t = ui.anim(id, if params.enabled { 1.0 } else { 0.0 }, if ctx.anim { 0.30 } else { 0.0 }, Curve::Ios);
    let room_t = ui.anim(crate::ui::sub(id, 1), params.room_size, if ctx.anim { 0.30 } else { 0.0 }, Curve::Ios);
    if ctx.anim && params.enabled && ctx.playing {
        ui.keep_moving();
    }
    paint(move |p: &mut Painter<'_>, r: Rect| {
        let cy = r.y + r.h * 0.5;
        let spk_x = r.x + r.w * 0.14;
        let wall_x = r.x + r.w * (0.54 + 0.36 * room_t);
        let span = (wall_x - spk_x).max(16.0);
        let speed = span * 0.72;
        let base_t = if ctx.playing && params.enabled { ctx.time } else { 0.65 };

        // subtle floor baseline marking room depth
        p.scene.fill(Rect::new(spk_x, cy + r.h * 0.34, (wall_x - spk_x).max(1.0), 1.0), 0.5, border_subtle().with_alpha(0.55));

        let mut wall_flash = 0.0f32;
        let refl_gain = (0.38 + 0.52 * params.room_size) * (1.0 - 0.45 * params.damping);
        let max_arc_r = (r.h * 0.58).max(18.0);
        for k in 0..4 {
            let phase = ((base_t * 0.55) + k as f32 * 0.25) % 1.0;
            let dist = phase * span * 1.9;
            let fade = (-phase * 1.8).exp();
            if dist <= span {
                // outgoing smooth convex circular wavefront centered on the emitter
                let rad = (dist).max(8.0).min(span + 4.0);
                let half_ang = (0.62 - (rad / max_arc_r) * 0.12).clamp(0.32, 0.62);
                let alpha = (0.82 * fade * (0.45 + 0.55 * on_t)).clamp(0.0, 0.90);
                if alpha > 0.04 && spk_x + rad <= wall_x + 2.0 {
                    draw_arc(
                        p.scene,
                        spk_x,
                        cy,
                        rad,
                        -half_ang,
                        half_ang,
                        1.05,
                        0.45 + params.damping * 0.65,
                        text_color().with_alpha(alpha),
                        16,
                    );
                }
            } else if on_t > 0.05 {
                // smooth concave reflection arc bouncing off the reflective wall back toward the listener
                let back_dist = dist - span;
                if back_dist < span * 0.14 {
                    wall_flash = wall_flash.max((1.0 - back_dist / (span * 0.14)) * on_t);
                }
                let rad = back_dist.max(8.0);
                let half_ang = (0.58 - (rad / max_arc_r) * 0.10).clamp(0.28, 0.58);
                let alpha = (refl_gain * fade * on_t * (0.45 + 0.55 * params.mix)).clamp(0.0, 0.85);
                if alpha > 0.04 && wall_x - rad >= r.x + 2.0 {
                    draw_arc(
                        p.scene,
                        wall_x,
                        cy,
                        rad,
                        PI - half_ang,
                        PI + half_ang,
                        1.05,
                        0.6 + params.damping * 0.9,
                        accent().with_alpha(alpha),
                        16,
                    );
                }
            }
        }
        let _ = speed;

        // reflective acoustic wall
        let wh = r.h * 0.68;
        let wall_col = text_color()
            .lerp(accent(), (wall_flash * 0.85).min(1.0))
            .with_alpha((0.26 + 0.44 * on_t + wall_flash * 0.28).min(1.0));
        p.scene.fill(Rect::new(wall_x - 1.5, cy - wh * 0.5, 3.0, wh), 1.5, wall_col);

        // minimal circular acoustic driver (enclosure ring + breathing diaphragm)
        let outer_r = (r.h * 0.14).clamp(7.0, 10.5);
        let core_r = (outer_r * (0.38 + 0.14 * ctx.bass * on_t)).max(2.6);
        p.scene.fill(Rect::new(spk_x - outer_r, cy - outer_r, outer_r * 2.0, outer_r * 2.0), outer_r, panel());
        draw_ring(p.scene, spk_x, cy, outer_r, 1.0, text_color().with_alpha(0.75 + 0.2 * on_t), 22, false);
        p.scene.soft(Rect::new(spk_x - core_r, cy - core_r, core_r * 2.0, core_r * 2.0), core_r, 1.0, text_color().lerp(accent(), on_t * 0.65));
    })
}

// 5. 8D Audio concentric orbit radar stage
pub(crate) fn eight_d_picture<'a>(ui: &mut Ui, id: Id, params: EightDParams, ctx: StageCtx) -> El<'a> {
    let on_t = ui.anim(id, if params.enabled { 1.0 } else { 0.0 }, if ctx.anim { 0.30 } else { 0.0 }, Curve::Ios);
    if ctx.anim && params.enabled {
        ui.keep_moving();
    }
    paint(move |p: &mut Painter<'_>, r: Rect| {
        let cx = r.x + r.w * 0.5;
        let cy = r.y + r.h * 0.5;
        let max_r = (r.w * 0.34).min(r.h * 0.42).max(10.0);
        for ring in 1..=3 {
            draw_ring(p.scene, cx, cy, max_r * (ring as f32 / 3.0), 0.75, border_subtle().with_alpha(0.65), 28, false);
        }
        p.scene.fill(Rect::new(cx - max_r, cy - 0.5, max_r * 2.0, 1.0), 0.0, border_subtle().with_alpha(0.45));
        p.scene.fill(Rect::new(cx - 0.5, cy - max_r, 1.0, max_r * 2.0), 0.0, border_subtle().with_alpha(0.45));

        let orbit_r = max_r * (0.28 + 0.70 * params.depth);
        let angle = if params.enabled && ctx.anim {
            ctx.time * TAU * params.speed_hz - PI * 0.5
        } else {
            -PI * 0.35
        };

        // fading motion trail behind orbiting source
        if on_t > 0.05 {
            for t in 1..=8 {
                let ta = angle - t as f32 * 0.14;
                let tx = cx + ta.cos() * orbit_r;
                let ty = cy + ta.sin() * orbit_r;
                let fade = (1.0 - t as f32 / 9.0) * 0.45 * on_t;
                let dr = 3.2 * (1.0 - t as f32 * 0.08);
                p.scene.soft(Rect::new(tx - dr, ty - dr, dr * 2.0, dr * 2.0), dr, 0.8, accent().with_alpha(fade));
            }
        }
        let sx = cx + angle.cos() * orbit_r;
        let sy = cy + angle.sin() * orbit_r;
        draw_line_seg(p.scene, cx, cy, sx, sy, 0.8, 0.3, text_secondary().with_alpha(0.18 + 0.25 * on_t));
        p.scene.soft(Rect::new(sx - 6.0, sy - 6.0, 12.0, 12.0), 6.0, 3.0, accent().with_alpha(0.28 * on_t));
        p.scene.fill(Rect::new(sx - 4.0, sy - 4.0, 8.0, 8.0), 4.0, text_secondary().lerp(accent(), on_t));

        // center headphones mark
        let hr = (max_r * 0.22).max(5.0);
        draw_ring(p.scene, cx, cy, hr * 0.85, 1.1, text_color().with_alpha(0.88), 16, false);
        p.scene.fill(Rect::new(cx - hr - 1.5, cy - 2.0, 3.0, hr * 0.9), 1.5, text_color());
        p.scene.fill(Rect::new(cx + hr - 1.5, cy - 2.0, 3.0, hr * 0.9), 1.5, text_color());
    })
}

fn smooth(x: f32) -> f32 {
    let t = x.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn fx_curve_y(effect: TransportEffect, u: f32, plain: f32) -> f32 {
    let t = u.clamp(0.0, 1.0);
    let bump = |at: f32, w: f32| -> f32 {
        let d = (u - at) / w;
        (-d * d).exp()
    };
    match effect {
        TransportEffect::Off => plain,
        TransportEffect::Echo => {
            let after = (u - 0.55).max(0.0);
            plain - if u > 0.55 { 0.24 * (-3.2 * after).exp() * (after * 9.0 * PI).sin().abs() } else { 0.0 }
        }
        TransportEffect::Rewind => plain - 0.22 * bump(0.42, 0.16),
        TransportEffect::TapeStop => t * t * t,
        TransportEffect::FarAway => 0.35 * smooth(u * 2.2) + 0.65 * smooth((u - 0.2) / 1.1),
        TransportEffect::ReverbWash => plain * 0.78 + 0.22 * smooth((u - 0.3) / 1.2),
        TransportEffect::FilterSweep => plain - 0.18 * bump(0.36, 0.10),
    }
}

// 6. Transport Pause/Skip Fade Curve stage (primary fade + accent layered effect curve + riding playhead)
pub(crate) fn transport_fade_picture<'a>(
    ui: &mut Ui,
    id: Id,
    enabled: bool,
    length_ms: f32,
    effect: TransportEffect,
    ctx: StageCtx,
) -> El<'a> {
    let on_t = ui.anim(id, if enabled { 1.0 } else { 0.0 }, if ctx.anim { 0.30 } else { 0.0 }, Curve::Ios);
    let fx_t = ui.anim(
        crate::ui::sub(id, 1),
        if enabled && effect != TransportEffect::Off { 1.0 } else { 0.0 },
        if ctx.anim { 0.30 } else { 0.0 },
        Curve::Ios,
    );
    let span_t = ui.anim(
        crate::ui::sub(id, 2),
        (0.28 + 0.52 * ((length_ms - 300.0) / 2700.0)).clamp(0.22, 0.85),
        if ctx.anim { 0.24 } else { 0.0 },
        Curve::Ios,
    );
    if ctx.anim && enabled {
        ui.keep_moving();
    }
    paint(move |p: &mut Painter<'_>, r: Rect| {
        let left = r.x + 16.0;
        let right = r.right() - 16.0;
        let w = (right - left).max(1.0);
        let top = r.y + r.h * 0.26;
        let bottom = r.y + r.h * 0.74;
        let fade_w = w * span_t;
        let fade_start = left + (w - fade_w) * 0.48;
        let u_of = |x: f32| (x - fade_start) / fade_w.max(1.0);
        let plain_at = |x: f32| -> f32 {
            let u = u_of(x);
            let s = smooth(u);
            let step = if u >= 0.5 { 1.0 } else { 0.0 };
            on_t * s + (1.0 - on_t) * step
        };
        let y_of = |lv: f32| top + (bottom - top) * lv;

        let segs = 60usize;
        let nudge_x = 6.0 * fx_t;
        let nudge_y = -8.0 * fx_t;

        if fx_t > 0.02 {
            let mut prev = None;
            let fx_col = accent().with_alpha(fx_t);
            for i in 0..=segs {
                let x = left + w * (i as f32 / segs as f32);
                let y = y_of(fx_curve_y(effect, u_of(x), plain_at(x)));
                if let Some((px, py)) = prev {
                    draw_line_seg(p.scene, px + nudge_x, py + nudge_y, x + nudge_x, y + nudge_y, 1.15, 0.45, fx_col);
                }
                prev = Some((x, y));
            }
        }

        let mut prev = None;
        for i in 0..=segs {
            let x = left + w * (i as f32 / segs as f32);
            let y = y_of(plain_at(x));
            if let Some((px, py)) = prev {
                draw_line_seg(p.scene, px, py, x, y, 1.25, 0.4, text_color().with_alpha(0.92));
            }
            prev = Some((x, y));
        }

        if enabled && ctx.anim {
            let loop_s = 1.6 + (length_ms / 1000.0).min(3.0) * 0.35;
            let frac = (ctx.time % loop_s) / loop_s;
            let px = left + w * frac;
            let py = y_of(plain_at(px));
            p.scene.fill(Rect::new(px - 0.5, top - 10.0, 1.0, bottom - top + 20.0), 0.0, text_secondary().with_alpha(0.22));
            p.scene.fill(Rect::new(px - 3.2, py - 3.2, 6.4, 6.4), 3.2, text_color());
            if fx_t > 0.05 {
                let fy = y_of(fx_curve_y(effect, u_of(px), plain_at(px)));
                p.scene.fill(Rect::new(px + nudge_x - 2.6, fy + nudge_y - 2.6, 5.2, 5.2), 2.6, accent());
            }
        }
    })
}

// 8. Volume Curve response stage (linear dashed reference, limit ceiling, 9 fine steps, power curve, live volume dot)
pub(crate) fn volume_curve_picture<'a>(
    ui: &mut Ui,
    id: Id,
    params: crate::audio::VolumeCurveParams,
    volume: f32,
    ctx: StageCtx,
) -> El<'a> {
    let exp_target = if params.enabled { params.exponent } else { crate::audio::VolumeCurveParams::USUAL };
    let lim_target = if params.enabled { params.limit } else { 1.0 };
    let exp_t = ui.anim(id, exp_target, if ctx.anim { 0.26 } else { 0.0 }, Curve::Ios);
    let lim_t = ui.anim(crate::ui::sub(id, 1), lim_target, if ctx.anim { 0.24 } else { 0.0 }, Curve::Ios);
    let vol_t = ui.anim(crate::ui::sub(id, 2), volume.clamp(0.0, 1.0), if ctx.anim { 0.18 } else { 0.0 }, Curve::Ios);
    if ctx.anim && params.enabled && ctx.playing {
        ui.keep_moving();
    }
    paint(move |p: &mut Painter<'_>, r: Rect| {
        let px = 14.0;
        let py = 12.0;
        let pw = (r.w - px * 2.0).max(1.0);
        let ph = (r.h - py * 2.0).max(1.0);
        let left = r.x + px;
        let top = r.y + py;
        let bottom = top + ph;
        let at = |u: f32| -> (f32, f32) {
            let v = u.clamp(0.0, 1.0);
            (left + v * pw, bottom - lim_t * v.powf(exp_t.max(1.0)) * ph)
        };

        // dashed linear reference
        let segs = 16usize;
        for i in 0..segs {
            if i % 2 == 1 {
                continue;
            }
            let u0 = i as f32 / segs as f32;
            let u1 = (i + 1) as f32 / segs as f32;
            draw_line_seg(p.scene, left + u0 * pw, bottom - u0 * ph, left + u1 * pw, bottom - u1 * ph, 0.7, 0.2, text_tertiary().with_alpha(0.32));
        }

        // ceiling line when max volume limit < 100%
        if lim_t < 0.995 {
            let cy = bottom - lim_t * ph;
            let mut dx = left;
            while dx < left + pw {
                let dw = 5.0f32.min(left + pw - dx);
                p.scene.fill(Rect::new(dx, cy, dw, 1.0), 0.5, accent().with_alpha(0.45));
                dx += 9.0;
            }
        }

        // filled area under curve + 9 equal slider-step ticks
        let col_curve = if params.enabled { accent() } else { text_secondary() };
        let steps = 48usize;
        let cw = (pw / steps as f32) + 0.6;
        for i in 0..=steps {
            let (x, y) = at(i as f32 / steps as f32);
            let bh = (bottom - y).max(0.0);
            if bh > 0.5 {
                p.scene.fill(Rect::new(x - cw * 0.5, y, cw, bh), 0.0, col_curve.with_alpha(0.11));
            }
        }
        for i in 1..10 {
            let (tx, ty) = at(i as f32 / 10.0);
            p.scene.fill(Rect::new(tx - 0.5, ty, 1.0, (bottom - ty).max(0.0)), 0.0, text_secondary().with_alpha(0.22));
        }
        let mut prev = at(0.0);
        for i in 1..=steps {
            let pt = at(i as f32 / steps as f32);
            draw_line_seg(p.scene, prev.0, prev.1, pt.0, pt.1, 1.35, 0.4, col_curve);
            prev = pt;
        }

        // glowing marker at current volume slider position
        let (dx, dy) = at(vol_t);
        let pulse = 1.0 + ctx.bass * 0.35;
        p.scene.soft(Rect::new(dx - 8.5 * pulse, dy - 8.5 * pulse, 17.0 * pulse, 17.0 * pulse), 8.5 * pulse, 4.0, col_curve.with_alpha(0.28));
        p.scene.fill(Rect::new(dx - 4.0, dy - 4.0, 8.0, 8.0), 4.0, text_color());
    })
}

// 7. Speed & Pitch spinning vinyl + wave spacing stage (used in Tune song sheet)
pub(crate) fn speed_pitch_picture<'a>(ui: &mut Ui, id: Id, speed: f32, pitch_st: f32, ctx: StageCtx) -> El<'a> {
    let spd_t = ui.anim(id, speed, if ctx.anim { 0.25 } else { 0.0 }, Curve::Ios);
    let pit_ratio = 2.0f32.powf(pitch_st / 12.0);
    let pit_t = ui.anim(crate::ui::sub(id, 1), pit_ratio, if ctx.anim { 0.25 } else { 0.0 }, Curve::Ios);
    let tuned = (speed - 1.0).abs() > 0.01 || pitch_st.abs() > 0.05;
    if ctx.anim && (ctx.playing || tuned) {
        ui.keep_moving();
    }
    paint(move |p: &mut Painter<'_>, r: Rect| {
        let cy = r.y + r.h * 0.5;
        let disc_r = (r.h * 0.36).clamp(16.0, 32.0);
        let cx = r.x + disc_r + 16.0;

        // vinyl disc & grooves
        p.scene.fill(Rect::new(cx - disc_r, cy - disc_r, disc_r * 2.0, disc_r * 2.0), disc_r, Color::hex(0x16161a));
        for g in [0.58f32, 0.72, 0.86] {
            draw_ring(p.scene, cx, cy, disc_r * g, 0.55, text_tertiary().with_alpha(0.22), 22, false);
        }
        let spin = if ctx.anim && (ctx.playing || tuned) { ctx.time * 2.6 * spd_t } else { 0.6 };
        let lbl_r = disc_r * 0.32;
        p.scene.fill(Rect::new(cx - lbl_r, cy - lbl_r, lbl_r * 2.0, lbl_r * 2.0), lbl_r, accent().with_alpha(0.9));
        let mark_x = cx + spin.cos() * (lbl_r * 0.55);
        let mark_y = cy + spin.sin() * (lbl_r * 0.55);
        p.scene.fill(Rect::new(mark_x - 2.0, mark_y - 2.0, 4.0, 4.0), 2.0, bg());
        p.scene.fill(Rect::new(cx - 2.0, cy - 2.0, 4.0, 4.0), 2.0, bg());

        // pitch sine wave on right
        let left = cx + disc_r + 18.0;
        let right = r.right() - 14.0;
        let span = (right - left).max(1.0);
        let amp = r.h * (0.20 + 0.14 * ctx.level.clamp(0.0, 1.0));
        let cycles = 2.4 * pit_t;
        let phase = if ctx.anim && (ctx.playing || tuned) { ctx.time * 3.8 * spd_t } else { 0.0 };
        let segs = 48usize;
        let mut prev = None;
        for i in 0..=segs {
            let u = i as f32 / segs as f32;
            let env = (u * PI).sin();
            let x = left + span * u;
            let y = cy + (u * cycles * TAU - phase).sin() * amp * env;
            if let Some((px, py)) = prev {
                draw_line_seg(p.scene, px, py, x, y, 1.25, 0.45, text_color().lerp(accent(), if tuned { 0.55 } else { 0.15 }));
            }
            prev = Some((x, y));
        }
    })
}
