// spring-driven liquid droplet active indicator that glides between options with leading/trailing stretch and gentle pinch

use super::{div, paint, sub, El, Id, Ui};
use crate::gfx::{Color, Fill, Rect};
use crate::theme::{accent, border_glass, border_subtle, pill_active, surface_hover};
use crate::ui::Spring;

#[derive(Clone, Copy)]
struct SpringProfile {
    lead_stiff: f32,
    lead_ratio: f32,
    trail_stiff: f32,
    trail_ratio: f32,
    base_stiff: f32,
    base_ratio: f32,
    presence_stiff: f32,
    presence_ratio: f32,
    bloom_on_first: bool,
}

const ACTIVE_PROFILE: SpringProfile = SpringProfile {
    lead_stiff: 460.0,
    lead_ratio: 0.80,
    trail_stiff: 220.0,
    trail_ratio: 0.85,
    base_stiff: 300.0,
    base_ratio: 0.85,
    presence_stiff: 360.0,
    presence_ratio: 0.88,
    bloom_on_first: false,
};

const HOVER_PROFILE: SpringProfile = SpringProfile {
    lead_stiff: 720.0,
    lead_ratio: 0.88,
    trail_stiff: 460.0,
    trail_ratio: 0.88,
    base_stiff: 540.0,
    base_ratio: 0.88,
    presence_stiff: 540.0,
    presence_ratio: 0.90,
    bloom_on_first: true,
};

#[derive(Clone, Copy, Debug)]
pub struct DropletStyle {
    pub radius: f32,
    pub fill: Color,
    pub stroke: Option<Color>,
    pub gloss: f32,
}

impl DropletStyle {
    // elevated pill with subtle hairline, ideal for sidebar categories and filter chips
    pub fn pill(radius: f32) -> Self {
        Self { radius, fill: pill_active(), stroke: Some(border_subtle()), gloss: 1.0 }
    }

    // borderless droplet for tight capsules, rails, and tab pills
    pub fn subtle(radius: f32) -> Self {
        Self { radius, fill: pill_active(), stroke: None, gloss: 0.85 }
    }

    // accent-filled droplet for theme/preset/segmented selectors
    pub fn accent(radius: f32) -> Self {
        Self { radius, fill: accent(), stroke: None, gloss: 1.0 }
    }

    // crisp subtle highlight that glides smoothly between hovered track rows
    pub fn hover(radius: f32) -> Self {
        Self { radius, fill: surface_hover(), stroke: Some(border_glass()), gloss: 0.35 }
    }
}

pub struct Droplet {
    // false only on cold frame 1 before item rects exist, letting the active item paint its static bg with zero flash
    pub active_drawn: bool,
    // absolute background layer to insert as the first child of the group container
    pub layer: El<'static>,
}

#[derive(Clone, Copy, Debug, Default)]
struct DropletState {
    left: Spring,
    top: Spring,
    right: Spring,
    bottom: Spring,
    presence: Spring,
    initialized: bool,
    gliding: bool,
    last_active: Option<Id>,
    prev_scroll_y: f32,
    target_l: f32,
    target_t: f32,
    target_w: f32,
    target_h: f32,
}

fn edge_settled(s: &Spring, target: f32) -> bool {
    (s.x - target).abs() < 0.25 && s.v.abs() < 1.0
}

fn step_droplet_with(
    state: &mut DropletState,
    target: Option<(f32, f32, f32, f32)>,
    active_changed: bool,
    dt: f32,
    anim: bool,
    p: SpringProfile,
) -> (Option<Rect>, f32, f32, bool) {
    let mut moving = false;
    match target {
        Some((tx, ty, tw, th)) => {
            let (tl, tt, tr, tb) = (tx, ty, tx + tw, ty + th);
            state.target_l = tx;
            state.target_t = ty;
            state.target_w = tw;
            state.target_h = th;

            if !state.initialized || !anim {
                state.left = Spring::at(tl);
                state.top = Spring::at(tt);
                state.right = Spring::at(tr);
                state.bottom = Spring::at(tb);
                state.initialized = true;
                state.gliding = false;
                if anim && p.bloom_on_first {
                    state.presence = Spring::at(0.0);
                    state.presence.step(1.0, p.presence_stiff, p.presence_ratio, dt);
                    if !state.presence.settled(1.0) {
                        moving = true;
                    }
                } else {
                    state.presence = Spring::at(1.0);
                }
            } else if state.presence.x <= 0.01 && active_changed {
                // re-appearing from None: snap edges to new item and bloom presence smoothly
                state.left = Spring::at(tl);
                state.top = Spring::at(tt);
                state.right = Spring::at(tr);
                state.bottom = Spring::at(tb);
                state.gliding = false;
                state.presence.step(1.0, p.presence_stiff, p.presence_ratio, dt);
                if !state.presence.settled(1.0) {
                    moving = true;
                }
            } else if !active_changed && !state.gliding {
                // snap directly when layout shifts (sidebar expand / resize) without changing selection
                state.left = Spring::at(tl);
                state.top = Spring::at(tt);
                state.right = Spring::at(tr);
                state.bottom = Spring::at(tb);
                state.presence.step(1.0, p.presence_stiff, p.presence_ratio, dt);
                if !state.presence.settled(1.0) {
                    moving = true;
                }
            } else {
                state.gliding = true;
                let dx = (tl + tr) * 0.5 - (state.left.x + state.right.x) * 0.5;
                let (l_k, l_r, r_k, r_r) = if dx > 0.5 {
                    (p.trail_stiff, p.trail_ratio, p.lead_stiff, p.lead_ratio)
                } else if dx < -0.5 {
                    (p.lead_stiff, p.lead_ratio, p.trail_stiff, p.trail_ratio)
                } else {
                    (p.base_stiff, p.base_ratio, p.base_stiff, p.base_ratio)
                };
                let dy = (tt + tb) * 0.5 - (state.top.x + state.bottom.x) * 0.5;
                let (t_k, t_r, b_k, b_r) = if dy > 0.5 {
                    (p.trail_stiff, p.trail_ratio, p.lead_stiff, p.lead_ratio)
                } else if dy < -0.5 {
                    (p.lead_stiff, p.lead_ratio, p.trail_stiff, p.trail_ratio)
                } else {
                    (p.base_stiff, p.base_ratio, p.base_stiff, p.base_ratio)
                };
                state.left.step(tl, l_k, l_r, dt);
                state.right.step(tr, r_k, r_r, dt);
                state.top.step(tt, t_k, t_r, dt);
                state.bottom.step(tb, b_k, b_r, dt);
                state.presence.step(1.0, p.presence_stiff, p.presence_ratio, dt);

                if edge_settled(&state.left, tl)
                    && edge_settled(&state.right, tr)
                    && edge_settled(&state.top, tt)
                    && edge_settled(&state.bottom, tb)
                {
                    state.left = Spring::at(tl);
                    state.right = Spring::at(tr);
                    state.top = Spring::at(tt);
                    state.bottom = Spring::at(tb);
                    state.gliding = false;
                } else {
                    moving = true;
                }
                if !state.presence.settled(1.0) {
                    moving = true;
                }
            }

            let alpha = state.presence.x.clamp(0.0, 1.0);
            let cur_w = (state.right.x - state.left.x).max(1.0);
            let cur_h = (state.bottom.x - state.top.x).max(1.0);
            let stretch_x = ((cur_w - tw).max(0.0) / tw.max(24.0)).clamp(0.0, 1.0);
            let stretch_y = ((cur_h - th).max(0.0) / th.max(24.0)).clamp(0.0, 1.0);
            // volume-preserving pinch perpendicular to travel
            let pinch_y = (cur_h * 0.14 * stretch_x).min(cur_h * 0.22);
            let pinch_x = (cur_w * 0.09 * stretch_y).min(cur_w * 0.16);
            let mut l = state.left.x + pinch_x;
            let mut t = state.top.x + pinch_y;
            let mut w = (cur_w - pinch_x * 2.0).max(1.0);
            let mut h = (cur_h - pinch_y * 2.0).max(1.0);
            if alpha < 0.999 {
                let s = 0.92 + 0.08 * alpha;
                let (cx, cy) = (l + w * 0.5, t + h * 0.5);
                w *= s;
                h *= s;
                l = cx - w * 0.5;
                t = cy - h * 0.5;
            }
            let flow = (stretch_x + stretch_y).clamp(0.0, 1.0);
            (Some(Rect::new(l, t, w, h)), alpha, flow, moving)
        }
        None => {
            if !anim {
                state.presence = Spring::at(0.0);
                state.gliding = false;
                return (None, 0.0, 0.0, false);
            }
            if !state.initialized {
                return (None, 0.0, 0.0, false);
            }
            state.presence.step(0.0, p.presence_stiff, p.presence_ratio, dt);
            let alpha = state.presence.x.clamp(0.0, 1.0);
            if state.presence.settled(0.0) || alpha <= 0.01 {
                state.presence = Spring::at(0.0);
                state.gliding = false;
                return (None, 0.0, 0.0, false);
            }
            let cur_w = (state.right.x - state.left.x).max(1.0);
            let cur_h = (state.bottom.x - state.top.x).max(1.0);
            let s = 0.92 + 0.08 * alpha;
            let (cx, cy) = (state.left.x + cur_w * 0.5, state.top.x + cur_h * 0.5);
            let (w, h) = (cur_w * s, cur_h * s);
            (Some(Rect::new(cx - w * 0.5, cy - h * 0.5, w, h)), alpha, 0.0, true)
        }
    }
}

#[cfg(test)]
fn step_droplet(
    state: &mut DropletState,
    target: Option<(f32, f32, f32, f32)>,
    active_changed: bool,
    dt: f32,
    anim: bool,
) -> (Option<Rect>, f32, f32, bool) {
    step_droplet_with(state, target, active_changed, dt, anim, ACTIVE_PROFILE)
}

pub fn droplet(ui: &mut Ui, group_id: Id, active: Option<Id>, scroll_id: Option<Id>, style: DropletStyle) -> Droplet {
    droplet_inner(ui, group_id, active, scroll_id, style, ACTIVE_PROFILE)
}

// spring-driven gliding hover pill for vertical song lists, sharing the active droplet's spring engine
pub fn hover_droplet(ui: &mut Ui, group_id: Id, hovered: Option<Id>, scroll_id: Option<Id>, style: DropletStyle) -> Droplet {
    droplet_inner(ui, group_id, hovered, scroll_id, style, HOVER_PROFILE)
}

fn droplet_inner(ui: &mut Ui, group_id: Id, active: Option<Id>, scroll_id: Option<Id>, style: DropletStyle, profile: SpringProfile) -> Droplet {
    let origin_id = sub(group_id, 0xD208);
    let mem_id = sub(group_id, 0xD209);
    let cur_scroll = scroll_id.map_or(0.0, |sid| ui.scroll_offset(sid));
    let origin_rect = ui.rect(origin_id);
    let item_rect = active.and_then(|aid| ui.rect(aid));
    let dt = ui.dt();
    let anim = ui.animations;

    let mut state = *ui.memory::<DropletState>(mem_id);
    let active_changed = active != state.last_active;

    let target = match (active, origin_rect, item_rect) {
        (Some(_), Some(origin), Some(item)) => Some((item.x - origin.x, (item.y - origin.y) + state.prev_scroll_y, item.w, item.h)),
        (Some(_), Some(_), None) if state.initialized && state.last_active == active => {
            // active item scrolled off-screen inside a scroll view: keep its last known local rect
            Some((state.target_l, state.target_t, state.target_w, state.target_h))
        }
        (Some(_), _, _) => {
            // cold frame 1 before rects exist: request one follow-up frame and let item draw static bg
            ui.keep_moving();
            state.prev_scroll_y = cur_scroll;
            *ui.memory::<DropletState>(mem_id) = state;
            return Droplet {
                active_drawn: false,
                layer: div().absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).sensor(origin_id),
            };
        }
        (None, _, _) => None,
    };

    state.prev_scroll_y = cur_scroll;
    state.last_active = active;
    let (drawn_local, alpha, flow, moving) = step_droplet_with(&mut state, target, active_changed, dt, anim, profile);
    *ui.memory::<DropletState>(mem_id) = state;
    if moving {
        ui.keep_moving();
    }

    let active_drawn = drawn_local.is_some() && alpha > 0.01;
    let layer = paint(move |p, origin| {
        let Some(local) = drawn_local else { return };
        if alpha <= 0.01 {
            return;
        }
        let r_rect = Rect::new(origin.x + local.x, origin.y + local.y - cur_scroll, local.w, local.h);
        let r = style.radius.min(r_rect.w * 0.5).min(r_rect.h * 0.5);
        p.scene.fill(r_rect, r, style.fill.with_alpha(style.fill.a * alpha));
        if style.gloss > 0.0 {
            let sheen_a = (0.02 + 0.09 * flow) * style.gloss * alpha;
            p.scene.fill(
                r_rect,
                r,
                Fill::Linear {
                    from: (r_rect.x, r_rect.y),
                    to: (r_rect.x, r_rect.y + r_rect.h * 0.58),
                    start: Color::WHITE.with_alpha(sheen_a),
                    end: Color::TRANSPARENT,
                },
            );
        }
        if style.stroke.is_some() || flow > 0.01 {
            let base = style.stroke.unwrap_or(Color::TRANSPARENT);
            let glow = border_glass().lerp(accent().with_alpha(0.42), 0.35 * flow);
            let rim = base.lerp(glow, flow.clamp(0.0, 1.0));
            p.scene.stroke(r_rect, r, 1.0, rim.with_alpha(rim.a * alpha));
        }
    })
    .absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
    .sensor(origin_id);

    Droplet { active_drawn, layer }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn horizontal_glide_stretches_width_pinches_height_and_settles() {
        let mut s = DropletState::default();
        let (r0, a0, _, m0) = step_droplet(&mut s, Some((0.0, 0.0, 60.0, 30.0)), true, 1.0 / 60.0, true);
        assert_eq!(r0.unwrap().w, 60.0);
        assert_eq!(a0, 1.0);
        assert!(!m0);

        // jump right to a distant pill
        let mut max_w = 0.0_f32;
        let mut min_h = 100.0_f32;
        for i in 0..60 {
            let (r, _, _, _) = step_droplet(&mut s, Some((180.0, 0.0, 60.0, 30.0)), i == 0, 1.0 / 60.0, true);
            let rect = r.unwrap();
            max_w = max_w.max(rect.w);
            min_h = min_h.min(rect.h);
        }
        assert!(max_w > 75.0, "expected liquid horizontal stretch, got {max_w}");
        assert!(min_h < 29.0, "expected perpendicular height pinch, got {min_h}");

        let (end, alpha, flow, moving) = step_droplet(&mut s, Some((180.0, 0.0, 60.0, 30.0)), false, 1.0 / 60.0, true);
        let end = end.unwrap();
        assert!((end.x - 180.0).abs() < 0.3 && (end.w - 60.0).abs() < 0.3 && (end.h - 30.0).abs() < 0.3);
        assert!((alpha - 1.0).abs() < 0.01);
        assert!(flow < 0.01);
        assert!(!moving);
    }

    #[test]
    fn vertical_glide_stretches_height_pinches_width_and_settles() {
        let mut s = DropletState::default();
        for _ in 0..40 {
            step_droplet(&mut s, Some((0.0, 0.0, 160.0, 36.0)), false, 1.0 / 60.0, true);
        }
        let mut max_h = 0.0_f32;
        let mut min_w = 200.0_f32;
        for i in 0..60 {
            let (r, _, _, _) = step_droplet(&mut s, Some((0.0, 160.0, 160.0, 36.0)), i == 0, 1.0 / 60.0, true);
            let rect = r.unwrap();
            max_h = max_h.max(rect.h);
            min_w = min_w.min(rect.w);
        }
        assert!(max_h > 48.0, "expected liquid vertical stretch, got {max_h}");
        assert!(min_w < 158.0, "expected perpendicular width pinch, got {min_w}");
        let (end, _, _, moving) = step_droplet(&mut s, Some((0.0, 160.0, 160.0, 36.0)), false, 1.0 / 60.0, true);
        let end = end.unwrap();
        assert!((end.y - 160.0).abs() < 0.3 && (end.h - 36.0).abs() < 0.3);
        assert!(!moving);
    }

    #[test]
    fn hover_droplet_blooms_in_place_glides_and_settles() {
        let mut s = DropletState::default();
        let (r0, a0, _, m0) = step_droplet_with(&mut s, Some((0.0, 200.0, 500.0, 48.0)), true, 1.0 / 60.0, true, HOVER_PROFILE);
        let first = r0.unwrap();
        assert!((first.y + first.h * 0.5 - 224.0).abs() < 0.5, "should bloom centered on hovered row, got {first:?}");
        assert!(a0 > 0.0 && a0 < 1.0 && m0);

        let (mid, _, _, m_mid) = step_droplet_with(&mut s, Some((0.0, 300.0, 500.0, 48.0)), true, 1.0 / 60.0, true, HOVER_PROFILE);
        let mid_r = mid.unwrap();
        assert!(mid_r.y > 200.0 && mid_r.y < 300.0 && m_mid, "should glide smoothly toward new row, got {mid_r:?}");

        for _ in 0..80 {
            step_droplet_with(&mut s, None, false, 1.0 / 60.0, true, HOVER_PROFILE);
        }
        let (gone, a_gone, _, m_gone) = step_droplet_with(&mut s, None, false, 1.0 / 60.0, true, HOVER_PROFILE);
        assert!(gone.is_none() && a_gone == 0.0 && !m_gone);
    }

    #[test]
    fn disabled_animations_snap_immediately() {
        let mut s = DropletState::default();
        let (r, alpha, flow, moving) = step_droplet(&mut s, Some((100.0, 20.0, 80.0, 32.0)), true, 1.0 / 60.0, false);
        let rect = r.unwrap();
        assert_eq!(rect, Rect::new(100.0, 20.0, 80.0, 32.0));
        assert_eq!(alpha, 1.0);
        assert_eq!(flow, 0.0);
        assert!(!moving);
    }

    #[test]
    fn clearing_active_dissolves_and_stops() {
        let mut s = DropletState::default();
        step_droplet(&mut s, Some((10.0, 10.0, 80.0, 32.0)), true, 1.0 / 60.0, false);
        let (mid, alpha_mid, _, moving_mid) = step_droplet(&mut s, None, true, 1.0 / 60.0, true);
        assert!(mid.is_some() && alpha_mid < 1.0 && alpha_mid > 0.0 && moving_mid);
        for _ in 0..60 {
            step_droplet(&mut s, None, false, 1.0 / 60.0, true);
        }
        let (end, alpha_end, _, moving_end) = step_droplet(&mut s, None, false, 1.0 / 60.0, true);
        assert!(end.is_none());
        assert_eq!(alpha_end, 0.0);
        assert!(!moving_end);

        // selecting a new item after dissolving blooms smoothly back in from zero
        let (_, alpha_bloom, _, moving_bloom) = step_droplet(&mut s, Some((120.0, 10.0, 80.0, 32.0)), true, 1.0 / 60.0, true);
        assert!(alpha_bloom > 0.0 && alpha_bloom < 1.0 && moving_bloom);
    }
}
