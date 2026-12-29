// tweens that pick up from wherever they are when their target changes

use super::Id;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Curve {
    // apple's push and sheet curve, a soft start that glides a long way into place
    Ios,
    // css ease, for colour and hover fades
    Ease,
    Linear,
    // compose's FastOutSlowInEasing, used by the phone's lyrics for scale, alpha, blur and wave linger
    FastOutSlowIn,
    // the phone's lyric recenter (LyricsSmoothRecenterEasing), eases off its line then settles long and soft
    Recenter,
}

impl Curve {
    pub fn at(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Curve::Ios => cubic_bezier(0.32, 0.72, 0.0, 1.0, t),
            Curve::Ease => cubic_bezier(0.25, 0.1, 0.25, 1.0, t),
            Curve::Linear => t,
            Curve::FastOutSlowIn => cubic_bezier(0.4, 0.0, 0.2, 1.0, t),
            Curve::Recenter => cubic_bezier(0.42, 0.0, 0.16, 1.0, t),
        }
    }
}

// exact analytical critically damped spring step, matching the phone's per-letter and row-stagger springs
pub fn damped_step(x: f32, v: f32, target: f32, tau: f32, dt: f32) -> (f32, f32) {
    if tau <= 0.0 || dt <= 0.0 {
        return (target, 0.0);
    }
    let omega = 1.0 / tau;
    let e = (-omega * dt).exp();
    let diff = x - target;
    let tmp = (v + omega * diff) * dt;
    let next = target + (diff + tmp) * e;
    let next_v = (v - omega * tmp) * e;
    (next, next_v)
}

struct Tween {
    from: f32,
    to: f32,
    start: f32,
    duration: f32,
    curve: Curve,
    seen: bool,
}

impl Tween {
    fn value(&self, now: f32) -> f32 {
        if self.duration <= 0.0 {
            return self.to;
        }
        let t = (now - self.start) / self.duration;
        self.from + (self.to - self.from) * self.curve.at(t)
    }
}

// a damped spring with mass one, for motion that overshoots and settles like the phone's
#[derive(Clone, Copy, Debug, Default)]
pub struct Spring {
    pub x: f32,
    pub v: f32,
}

impl Spring {
    pub const fn at(x: f32) -> Self {
        Self { x, v: 0.0 }
    }

    // stepped in small slices so a slow frame can't throw it off, and ratio is the damping ratio
    pub fn step(&mut self, target: f32, stiffness: f32, ratio: f32, dt: f32) {
        let damping = 2.0 * ratio * stiffness.sqrt();
        let mut left = dt.min(0.05);
        while left > 0.0 {
            let h = left.min(1.0 / 240.0);
            self.v += (-stiffness * (self.x - target) - damping * self.v) * h;
            self.x += self.v * h;
            left -= h;
        }
        if self.settled(target) {
            *self = Spring::at(target);
        }
    }

    pub fn settled(&self, target: f32) -> bool {
        (self.x - target).abs() < 0.0008 && self.v.abs() < 0.01
    }
}

#[derive(Default)]
pub(crate) struct Anims {
    tweens: HashMap<Id, Tween>,
}

impl Anims {
    // the value for id this frame, and whether it's still on its way
    pub fn get(&mut self, id: Id, target: f32, duration: f32, curve: Curve, now: f32) -> (f32, bool) {
        let tween = self.tweens.entry(id).or_insert(Tween { from: target, to: target, start: now, duration, curve, seen: true });
        if tween.to != target {
            let current = tween.value(now);
            *tween = Tween { from: current, to: target, start: now, duration, curve, seen: true };
        }
        tween.seen = true;
        (tween.value(now), now < tween.start + tween.duration)
    }

    // advances a newly flipped tween by one frame immediately to eliminate dead input-to-visual latency
    pub fn get_stepped(&mut self, id: Id, target: f32, duration: f32, curve: Curve, now: f32, dt: f32) -> (f32, bool) {
        let tween = self.tweens.entry(id).or_insert(Tween { from: target, to: target, start: now, duration, curve, seen: true });
        if tween.to != target {
            let current = tween.value(now);
            let lead = if duration > 0.0 { dt.clamp(0.0, (duration * 0.25).min(1.0 / 30.0)) } else { 0.0 };
            *tween = Tween { from: current, to: target, start: now - lead, duration, curve, seen: true };
        }
        tween.seen = true;
        (tween.value(now), now < tween.start + tween.duration)
    }

    // anything nobody asked about this frame is gone from screen, so it starts fresh if it comes back
    pub fn end_frame(&mut self) {
        self.tweens.retain(|_, t| std::mem::take(&mut t.seen));
    }

    pub fn trim_background(&mut self) {
        self.tweens.clear();
        self.tweens.shrink_to_fit();
    }
}

// css cubic-bezier(x1, y1, x2, y2) at progress x, with newton steps on x(t) then y(t)
fn cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    let bez = |a: f32, b: f32, t: f32| {
        let u = 1.0 - t;
        3.0 * u * u * t * a + 3.0 * u * t * t * b + t * t * t
    };
    let slope = |a: f32, b: f32, t: f32| {
        let u = 1.0 - t;
        3.0 * u * u * a + 6.0 * u * t * (b - a) + 3.0 * t * t * (1.0 - b)
    };
    let mut t = x;
    for _ in 0..8 {
        let err = bez(x1, x2, t) - x;
        let d = slope(x1, x2, t);
        if err.abs() < 1e-5 || d.abs() < 1e-6 {
            break;
        }
        t = (t - err / d).clamp(0.0, 1.0);
    }
    bez(y1, y2, t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curves_start_and_end_in_place() {
        for c in [Curve::Ios, Curve::Ease, Curve::Linear] {
            assert!(c.at(0.0).abs() < 1e-4);
            assert!((c.at(1.0) - 1.0).abs() < 1e-4);
        }
        // the ios curve is most of the way there by the middle
        assert!(Curve::Ios.at(0.5) > 0.85);
    }

    #[test]
    fn a_new_target_starts_from_where_it_is() {
        let mut a = Anims::default();
        assert_eq!(a.get(1, 0.0, 1.0, Curve::Linear, 0.0).0, 0.0);
        assert_eq!(a.get(1, 1.0, 1.0, Curve::Linear, 0.0).0, 0.0);
        let (mid, moving) = a.get(1, 1.0, 1.0, Curve::Linear, 0.5);
        assert!((mid - 0.5).abs() < 1e-4 && moving);
        let (back, _) = a.get(1, 0.0, 1.0, Curve::Linear, 0.5);
        assert!((back - 0.5).abs() < 1e-4);
    }

    #[test]
    fn stepped_tween_advances_on_first_frame() {
        let mut a = Anims::default();
        assert_eq!(a.get_stepped(7, 0.0, 0.2, Curve::Linear, 0.0, 1.0 / 60.0).0, 0.0);
        let (first, moving) = a.get_stepped(7, 1.0, 0.2, Curve::Linear, 0.0, 1.0 / 60.0);
        assert!(first > 0.0 && first < 0.2 && moving, "expected immediate advance on first frame, got {first}");
    }
}
