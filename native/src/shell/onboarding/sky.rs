// the night the first run happens under: the launch logo's planet, which moves aside for each step and flies into the app's corner at the end

use crate::gfx::{Color, Fill, Rect, Scene};
use crate::planet::{self, Look};
use crate::shell::launch_splash;
use crate::ui::{Curve, Spring, Ui};

const STARS: u32 = 64;

// where the planet is headed and how much of its ring is played
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Pose {
    pub at: Rect,
    pub part: f32,
    pub alpha: f32,
}

pub(super) struct Sky {
    // the planet's middle and side
    at: [Spring; 3],
    part: Spring,
    alpha: f32,
    // how far the pointer has pushed it aside
    push: [f32; 2],
    // where it was when the app was asked for
    left_from: Option<Rect>,
    placed: bool,
    // seconds into the moon's opening lap, None when there is none or it's over
    lap: Option<f32>,
}

impl Default for Sky {
    fn default() -> Self {
        Self { at: [Spring::at(0.0); 3], part: Spring::at(0.0), alpha: 0.0, push: [0.0; 2], left_from: None, placed: false, lap: None }
    }
}

fn boxed(cx: f32, cy: f32, side: f32) -> Rect {
    Rect::new(cx - side * 0.5, cy - side * 0.5, side, side)
}

impl Sky {
    // free is false while the planet still holds the launch logo's place
    pub fn step(&mut self, ui: &mut Ui, (w, h): (f32, f32), want: &Pose, anim: bool, free: bool) {
        let to = [want.at.x + want.at.w * 0.5, want.at.y + want.at.h * 0.5, want.at.w];
        if !self.placed || !anim {
            self.at = to.map(Spring::at);
            self.part = Spring::at(want.part);
            self.alpha = want.alpha;
            if anim && !free {
                let logo = launch_splash::logo_box(w, h);
                self.at = [logo.x + logo.w * 0.5, logo.y + logo.h * 0.5, logo.w].map(Spring::at);
                self.lap = Some(0.0);
                self.alpha = 1.0;
            }
            self.placed = true;
        }
        if !anim {
            return;
        }
        let dt = ui.dt().min(0.05);
        if free {
            for (spring, end) in self.at.iter_mut().zip(to) {
                spring.step(end, 58.0, 0.92, dt);
            }
        }
        self.part.step(want.part, 46.0, 0.95, dt);
        self.lap = self.lap.map(|t| t + dt).filter(|t| *t < launch_splash::LAP_SECS);
        let pull = 1.0 - (-7.0 * dt).exp();
        self.alpha += (want.alpha - self.alpha) * pull;
        let toward = ui.input.pointer.map_or([0.0; 2], |(x, y)| [x / w - 0.5, y / h - 0.5]);
        for (push, end) in self.push.iter_mut().zip(toward) {
            *push += (end - *push) * pull * 0.5;
        }
        ui.keep_drifting();
    }

    fn planet(&self) -> Rect {
        let [cx, cy, side] = self.at.map(|s| s.x);
        boxed(cx - self.push[0] * side * 0.05, cy - self.push[1] * side * 0.05, side)
    }

    // a box over the moon and its dark rim, for what stands in its place
    pub fn moon(&self) -> Rect {
        let at = self.planet();
        let (x, y) = planet::moon_at(at, self.part.x);
        boxed(x, y, at.w * 0.25)
    }

    fn look(&self, time: f32, anim: bool) -> Look {
        match self.lap {
            Some(t) if anim => Look::lap(Curve::Ease.at(t / launch_splash::LAP_SECS), self.part.x, time),
            _ => Look { part: self.part.x, drift: anim.then_some(time), turn: None },
        }
    }

    // the glow and the stars, words is where the step's text is
    pub fn draw(&self, scene: &mut Scene, (w, h): (f32, f32), time: f32, anim: bool, words: Rect) {
        let at = self.planet();
        let (cx, cy) = (at.x + at.w * 0.5, at.y + at.h * 0.5);
        let glow = Fill::Radial { center: (cx, cy), radius: (at.w * 0.72, at.w * 0.60), inner: planet::GLOW.with_alpha(0.20 * self.alpha), outer: Color::TRANSPARENT, eased: true };
        scene.fill(Rect::new(0.0, 0.0, w, h), 0.0, glow);
        stars(scene, (w, h), self.push, time, anim, words);
    }

    pub fn draw_planet(&self, scene: &mut Scene, time: f32, anim: bool) {
        planet::draw(scene, self.planet(), self.look(time, anim), self.alpha);
    }

    // the way into the corner of the app, t from 0 to 1
    pub fn draw_leaving(&mut self, scene: &mut Scene, corner: Rect, t: f32, time: f32) {
        let from = *self.left_from.get_or_insert(boxed(self.at[0].x, self.at[1].x, self.at[2].x));
        let k = Curve::Ios.at(t.clamp(0.0, 1.0));
        let mix = |a: f32, b: f32| a + (b - a) * k;
        let at = Rect::new(mix(from.x, corner.x), mix(from.y, corner.y), mix(from.w, corner.w), mix(from.h, corner.h));
        let look = Look { part: mix(self.part.x, planet::REST), drift: (k < 0.9).then_some(time), turn: None };
        planet::draw(scene, at, look, mix(self.alpha, 1.0));
    }
}

// square stars, each on its own slow blink, the near ones moving a little with the pointer. none stand among the words,
// where one would read as a full stop
fn stars(scene: &mut Scene, (w, h): (f32, f32), push: [f32; 2], time: f32, anim: bool, words: Rect) {
    let scale = scene.scale().max(0.1);
    for i in 0..STARS {
        let roll = |salt: u32| {
            let mut x = (i + 1).wrapping_mul(0x9e37_79b9) ^ salt.wrapping_mul(0x85eb_ca6b);
            x = (x ^ (x >> 15)).wrapping_mul(0x2c1b_3c6d);
            x = (x ^ (x >> 12)).wrapping_mul(0x297a_2d39);
            (x ^ (x >> 15)) as f32 / u32::MAX as f32
        };
        let near = roll(3);
        let side = if near > 0.86 { 5.0 } else if near > 0.5 { 3.0 } else { 2.0 };
        let blink = if anim { (time * (0.35 + roll(4)) + roll(5) * 6.3).sin() } else { 0.4 };
        // whole steps of light, like the rest of the picture
        let light = 0.20 + 0.16 * ((blink * 1.5 + 1.5).floor()) * (0.4 + 0.6 * near);
        let snap = |v: f32| (v * scale).round() / scale;
        let (x, y) = (snap(roll(1) * w - push[0] * 14.0 * near), snap(roll(2) * h - push[1] * 14.0 * near));
        if words.contains(x, y) {
            continue;
        }
        scene.fill(Rect::new(x, y, side, side), 0.0, planet::STAR.with_alpha(light));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_lands_exactly_on_the_corner_mark() {
        let mut scene = Scene::new();
        scene.begin(1240.0, 800.0, 1.0);
        let mut sky = Sky { at: [900.0, 400.0, 640.0].map(Spring::at), alpha: 1.0, ..Sky::default() };
        let corner = Rect::new(29.0, 29.0, 22.0, 22.0);
        sky.draw_leaving(&mut scene, corner, 0.0, 0.0);
        assert_eq!(sky.left_from, Some(Rect::new(580.0, 80.0, 640.0, 640.0)));
        // wherever it was heading since, it leaves from where it was seen
        sky.at = [0.0; 3].map(Spring::at);
        sky.draw_leaving(&mut scene, corner, 1.0, 0.0);
        assert_eq!(sky.left_from, Some(Rect::new(580.0, 80.0, 640.0, 640.0)));
    }
}
