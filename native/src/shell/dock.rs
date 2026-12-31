// where the player bar rests and how it gets there: it slides along an edge, and between the edges it draws itself in to the cover,
// flies across and opens up again

use super::island::IslandFrame;
use super::{window_controls, Metrics};
use crate::gfx::Rect;
use crate::theme::{BOTTOM_BAR_H, DOCK_H, OUTER_GAP};
use crate::ui::{id, Spring, Ui};

// the floating bar's distance from the window's bottom, and from its top, level with the window buttons
const FOOT_GAP: f32 = 16.0;
pub(super) const HEAD_GAP: f32 = 12.0;
// the bar when it's only the cover
const DROP: f32 = 62.0;
// mac's own window buttons sit in the left corner
const MAC_BUTTONS: f32 = 84.0;

// what the bar has to fit into this frame
#[derive(Clone, Copy)]
pub(super) struct Room<'m> {
    pub main: Rect,
    pub m: &'m Metrics,
    pub mac: bool,
    pub floating: bool,
}

pub(super) struct Dock {
    // 0 at the bottom and 1 at the top
    rise: Spring,
    // both ends of the bar along its edge, 0 to 1. the one in front moves first, so the bar stretches on its way
    left: Spring,
    right: Spring,
    // 1 while it's drawn in to the cover
    small: Spring,
    // how far the page has made room at the top
    pub page: f32,
    placed: bool,
}

impl Default for Dock {
    fn default() -> Self {
        let zero = Spring::at(0.0);
        Self { rise: zero, left: zero, right: zero, small: zero, page: 0.0, placed: false }
    }
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn across(place: &str) -> f32 {
    match place {
        "bottom-left" => 0.0,
        "bottom-right" => 1.0,
        _ => 0.5,
    }
}

// the strip the floating bar can use at the bottom and at the top, and its width there
fn bottom_strip(main: Rect) -> (f32, f32, f32) {
    let wide = (main.w - 48.0).clamp(440.0, 880.0).min((main.w - 20.0).max(320.0)).max(320.0);
    (main.x + 18.0, (main.right() - 18.0).max(main.x + 10.0 + wide), wide)
}

fn top_strip(main: Rect, window_w: f32, mac: bool) -> (f32, f32, f32) {
    let from = if mac { (main.x + 18.0).max(MAC_BUTTONS) } else { main.x + 18.0 };
    let to = if mac { main.right() - 18.0 } else { (main.right() - 18.0).min(window_w - window_controls::LEFT_FROM_RIGHT - 12.0) };
    let wide = (to - from).clamp(320.0, 880.0);
    // the middle of the page while there's room for it, and beside the window buttons when there isn't
    let x = (main.x + (main.w - wide) * 0.5).clamp(from, (to - wide).max(from));
    (x, x + wide, wide)
}

// how much of the window's foot the floating bar keeps for itself when it rests there
pub(super) fn bottom_clear() -> f32 {
    DOCK_H + FOOT_GAP + 14.0
}

impl Dock {
    // known is false until the settings are read, so the bar starts where it was left instead of flying there
    pub fn step(&mut self, ui: &mut Ui, place: &str, known: bool, anim: bool) {
        let up = place == "top";
        let (rise, along) = (if up { 1.0 } else { 0.0 }, across(place));
        self.page = ui.flag(id("dock-page"), up, if anim && self.placed { 0.46 } else { 0.0 });
        if !self.placed || !anim {
            self.placed = known;
            (self.rise, self.left, self.right, self.small) = (Spring::at(rise), Spring::at(along), Spring::at(along), Spring::at(0.0));
            return;
        }
        let dt = ui.dt();
        let far = (rise - self.rise.x).abs();
        let small = if far > 0.22 { 1.0 } else { 0.0 };
        self.small.step(small, 300.0, 0.90, dt);
        // it draws in first and only then leaves, unless it's already on its way
        if far < 0.98 || self.small.x > 0.45 {
            self.rise.step(rise, 105.0, 0.88, dt);
        }
        let ahead = along > (self.left.x + self.right.x) * 0.5;
        let (front, back) = ((300.0, 0.84), (150.0, 0.88));
        let (l, r) = if ahead { (back, front) } else { (front, back) };
        self.left.step(along, l.0, l.1, dt);
        self.right.step(along, r.0, r.1, dt);
        if !(self.rise.settled(rise) && self.small.settled(small) && self.left.settled(along) && self.right.settled(along)) || small > 0.0 {
            ui.keep_moving();
        }
    }

    // whether what opens out of the bar opens downwards
    pub fn opens_down(&self) -> bool {
        self.rise.x > 0.5
    }

    pub fn small(&self) -> f32 {
        self.small.x.clamp(0.0, 1.0)
    }

    // the bar at its own size, and how much longer it is while it stretches
    pub fn rect(&self, room: &Room<'_>) -> (Rect, f32) {
        let (main, m) = (room.main, room.m);
        if !room.floating {
            // the full-width bar leaves by its own edge and comes in at the other
            let away = BOTTOM_BAR_H + OUTER_GAP;
            let t = self.rise.x.clamp(0.0, 1.0);
            let y = if t < 0.5 { m.height - away + away * t * 2.0 } else { OUTER_GAP - away * (1.0 - t) * 2.0 };
            let clear = if room.mac || t < 0.5 { 0.0 } else { window_controls::LEFT_FROM_RIGHT + 12.0 };
            return (Rect::new(OUTER_GAP, y, (m.width - OUTER_GAP * 2.0 - clear).max(320.0), BOTTOM_BAR_H), 0.0);
        }
        let (from, to, wide) = bottom_strip(main);
        let end = |t: f32| mix(from, to - wide, t);
        let (left, right) = (end(self.left.x), end(self.right.x) + wide);
        let low = m.height - DOCK_H - FOOT_GAP;
        let (hx, _, high_wide) = top_strip(main, m.width, room.mac);
        let t = self.rise.x;
        let w = mix(wide, high_wide, t.clamp(0.0, 1.0));
        let cx = mix((left + right) * 0.5, hx + high_wide * 0.5, t.clamp(0.0, 1.0));
        (Rect::new(cx - w * 0.5, mix(low, HEAD_GAP, t), w, DOCK_H), (right - left - wide).max(0.0))
    }

    // the frame as it's seen on the way: stretched along the edge, or drawn in around its middle
    pub fn shape(&self, mut frame: IslandFrame, longer: f32) -> IslandFrame {
        let small = self.small();
        let r = frame.rect;
        let (w, h) = (mix(r.w + longer, DROP, small), mix(r.h, DROP, small));
        frame.rect = Rect::new(r.x + (r.w - w) * 0.5, r.y + (r.h - h) * 0.5, w, h);
        frame.radius = mix(frame.radius, DROP * 0.5, small);
        frame.full_w = r.w + longer;
        frame.small = small;
        frame
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(place: &str) -> Dock {
        let up = if place == "top" { 1.0 } else { 0.0 };
        Dock { rise: Spring::at(up), left: Spring::at(across(place)), right: Spring::at(across(place)), ..Dock::default() }
    }

    #[test]
    fn the_bar_rests_inside_the_page_wherever_it_is() {
        for (w, h, x) in [(1240.0, 800.0, 60.0), (900.0, 600.0, 60.0), (1900.0, 1000.0, 216.0)] {
            let m = Metrics::new(w, h);
            let main = Rect::new(x, 0.0, w - x, h);
            for place in ["bottom", "bottom-left", "bottom-right", "top"] {
                let (r, longer) = at(place).rect(&Room { main, m: &m, mac: false, floating: true });
                assert!(r.x >= main.x && r.right() <= main.right() && longer == 0.0, "{place} at {w}: {r:?}");
                assert!(r.y >= HEAD_GAP && r.bottom() <= h - FOOT_GAP);
            }
        }
    }

    #[test]
    fn at_the_top_it_never_covers_the_window_buttons() {
        for w in [900.0, 1000.0, 1240.0, 1900.0] {
            let m = Metrics::new(w, 700.0);
            let (r, _) = at("top").rect(&Room { main: Rect::new(60.0, 0.0, w - 60.0, 700.0), m: &m, mac: false, floating: true });
            assert!(r.right() <= w - window_controls::LEFT_FROM_RIGHT, "{w}: {r:?}");
        }
    }
}
