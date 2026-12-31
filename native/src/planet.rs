// the natki planet, drawn cell by cell so it stays crisp at any size. its ring is a seek bar: lit up to the moon, dim after it

use std::cell::RefCell;
use std::rc::Rc;

use crate::gfx::{Color, Rect, Scene};

// how much of the ring the still mark has played
pub const REST: f32 = 0.71;
// the user picked this look by eye, so the grid, the ring and the moon stay as they were in that picture
const CELLS: usize = 32;
// d is a dark rim that shows on the planet only, v the moon's own shade
const MOON: [&[u8; 7]; 7] = [b".ddddd.", b"ddwwwdd", b"dwwwwwd", b"dwwwwvd", b"dwwwvvd", b"ddwvvdd", b".ddddd."];
// the ring's lean, up to the right
const LEAN: f32 = -0.36;

// sunset over deep blue, top to bottom
const BANDS: [Color; 5] = [Color::hex(0xffd23f), Color::hex(0xff8a2b), Color::hex(0xff3b4e), Color::hex(0xff4fa3), Color::hex(0x3d7bff)];
const PLAYED: Color = Color::WHITE;
const AHEAD: Color = Color::hex(0x565fae);
const BEHIND: Color = Color::hex(0x333972);
const MOON_SHADE: Color = Color::hex(0xc3caf5);
const GAP: Color = Color::hex(0x0b0d1a);
pub const GLOW: Color = Color::hex(0xb04ca8);
pub const STAR: Color = Color::hex(0xcdd3ff);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    // how much of the ring is played, 0 to 1
    pub part: f32,
    // seconds, for the clouds. they lie still at None
    pub drift: Option<f32>,
    // on its opening lap, how many halves of the ring the moon has come: across the front, round the back, then the
    // front again. None once it has settled
    pub turn: Option<f32>,
}

impl Look {
    pub const STILL: Self = Self { part: REST, drift: None, turn: None };

    // the opening lap, t from 0 to 1, coming to rest part of the way along the front
    pub fn lap(t: f32, part: f32, drift: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        Self { part, drift: Some(drift), turn: (t < 1.0).then_some(t * (2.0 + part)) }
    }
}

struct Shape {
    mid: f32,
    globe: f32,
    ring: (f32, f32),
    thick: f32,
}

impl Shape {
    fn full() -> Self {
        let n = CELLS as f32;
        Self { mid: n * 0.5, globe: n * 0.2625, ring: (n * 0.425, n * 0.1375), thick: n * 0.033 }
    }

    // the moon's middle in cells, part of the way along the ring's near side or, from left to right too, its far side
    fn moon(&self, part: f32, far: bool) -> (f32, f32) {
        let k = part.clamp(0.0, 1.0) * 2.0 - 1.0;
        let v = (1.0 - k * k).sqrt() * self.ring.1;
        let (u, v) = (k * self.ring.0, if far { -v } else { v });
        let (sin, cos) = LEAN.sin_cos();
        (self.mid + u * cos - v * sin, self.mid + u * sin + v * cos)
    }

    fn cell(&self, x: usize, y: usize, look: Look) -> Option<Color> {
        let (dx, dy) = (x as f32 + 0.5 - self.mid, y as f32 + 0.5 - self.mid);
        let on_globe = dx.hypot(dy) < self.globe;
        let (at, far) = match look.turn {
            Some(t) if t >= 2.0 => (t - 2.0, false),
            Some(t) if t >= 1.0 => (2.0 - t, true),
            Some(t) => (t, false),
            None => (look.part, false),
        };
        if let Some(c) = self.moon_cell(x, y, at, far).filter(|c| !far || (!on_globe && *c != GAP)) {
            return Some(c);
        }
        let (sin, cos) = LEAN.sin_cos();
        let (u, v) = (dx * cos + dy * sin, -dx * sin + dy * cos);
        let (rx, ry) = self.ring;
        let e = (u / rx).hypot(v / ry);
        let off = (e - 1.0).abs() * rx.min(ry * (1.0 + (u / rx).abs() * 1.6));
        let near = v >= 0.0;
        if off < self.thick && (near || !on_globe) {
            let along = (u / rx + 1.0) * 0.5;
            let dim = if near { AHEAD } else { BEHIND };
            return Some(match look.turn {
                // the first time round everything the moon has passed stays lit
                Some(t) if t < 2.0 && (if near { along } else { 2.0 - along }) < t => PLAYED,
                Some(t) if t < 2.0 => dim,
                // the second time across, the rest of the ring dims to how it stays
                Some(t) if !near || along >= t - 2.0 => PLAYED.lerp(dim, ((t - 2.0) / look.part.max(0.01)).min(1.0)),
                None if !near || along >= look.part => dim,
                _ => PLAYED,
            });
        }
        if !on_globe {
            return None;
        }
        // clouds crawl along the bands while it's alive
        let sway = look.drift.map_or(0.0, |t| (u * 0.55 + t * 0.9).sin() * 0.55 + (u * 0.23 - t * 0.5).sin() * 0.45);
        let band = (((v + sway) / self.globe + 1.0) * 0.5 * BANDS.len() as f32).clamp(0.0, BANDS.len() as f32 - 1.0) as usize;
        let mut dark = 0.45 * ((dx * 0.6 + dy * 0.5) / self.globe).max(0.0);
        // the ring's shadow, just above it
        if near && e < 1.0 && off < self.thick + 1.0 {
            dark = dark.max(0.42);
        }
        Some(BANDS[band].lerp(Color::BLACK, dark))
    }

    fn moon_cell(&self, x: usize, y: usize, part: f32, far: bool) -> Option<Color> {
        let (mx, my) = self.moon(part, far);
        // it steps from cell to cell, so its outline never changes on the way
        let (i, j) = (x as i32 - mx.round() as i32 + 3, y as i32 - my.round() as i32 + 3);
        let look = MOON.get(usize::try_from(j).ok()?)?.get(usize::try_from(i).ok()?)?;
        let (dx, dy) = (x as f32 + 0.5 - self.mid, y as f32 + 0.5 - self.mid);
        match look {
            b'w' => Some(PLAYED),
            b'v' => Some(MOON_SHADE),
            b'd' if dx.hypot(dy) < self.globe + 1.2 => Some(GAP),
            _ => None,
        }
    }
}

// the planet as straight argb32 in network byte order, which is what the tray asks for. trays are tiny, so the two empty
// cells at either side are left off, and sizes that are a multiple of 14 keep the cells whole
#[cfg(target_os = "linux")]
pub fn argb(side: usize) -> Vec<u8> {
    let (wide, off) = (side + side / 14 * 2, side / 14);
    let pixels = sampled(wide, Look::STILL);
    let byte = |v: f32| (v * 255.0).round() as u8;
    (0..side * side).map(|i| pixels[(i / side + off) * wide + i % side + off]).flat_map(|c| [byte(c.a), byte(c.r), byte(c.g), byte(c.b)]).collect()
}

// the picture at any size in pixels, each one the mix of the cells under it. with whole pixels to a cell that's the
// cells themselves, and between those it stays even where rounding would make some cells twice as wide as others
fn sampled(side: usize, look: Look) -> Vec<Color> {
    let shape = Shape::full();
    let cells: Vec<Option<Color>> = (0..CELLS * CELLS).map(|i| shape.cell(i % CELLS, i / CELLS, look)).collect();
    let step = CELLS as f32 / side as f32;
    // which cells a pixel covers along one side and how much of it each takes
    let spans: Vec<Vec<(usize, f32)>> = (0..side)
        .map(|i| {
            let (from, to) = (i as f32 * step, (i + 1) as f32 * step);
            (from as usize..CELLS).take_while(|c| (*c as f32) < to - 1e-4).map(|c| (c, (to.min(c as f32 + 1.0) - from.max(c as f32)) / step)).filter(|(_, part)| *part > 1e-3).collect()
        })
        .collect();
    (0..side * side)
        .map(|i| {
            let mut sum = [0.0f32; 4];
            for &(y, tall) in &spans[i / side] {
                for &(x, wide) in &spans[i % side] {
                    if let Some(c) = cells[y * CELLS + x] {
                        let part = tall * wide;
                        for (to, v) in sum.iter_mut().zip([c.r, c.g, c.b, 1.0]) {
                            *to += v * part;
                        }
                    }
                }
            }
            let [r, g, b, a] = sum;
            if a < 0.004 { Color::TRANSPARENT } else { Color::rgba(r / a, g / a, b / a, a.min(1.0)) }
        })
        .collect()
}

// a side of whole pixels a cell, no larger than asked
pub fn whole_cells(side: f32) -> f32 {
    (side / CELLS as f32).floor().max(1.0) * CELLS as f32
}

// where the moon is in a planet drawn in this box
pub fn moon_at(at: Rect, part: f32) -> (f32, f32) {
    let (x, y) = Shape::full().moon(part, false);
    (at.x + x / CELLS as f32 * at.w, at.y + y / CELLS as f32 * at.h)
}

thread_local! {
    // the still mark sits in every frame, so its last few sizes are kept
    static STILLS: RefCell<Vec<(usize, Rc<Vec<Color>>)>> = const { RefCell::new(Vec::new()) };
}

fn still(side: usize) -> Rc<Vec<Color>> {
    STILLS.with_borrow_mut(|kept| {
        if let Some((_, pixels)) = kept.iter().find(|(of, _)| *of == side) {
            return pixels.clone();
        }
        let pixels = Rc::new(sampled(side, Look::STILL));
        if kept.len() >= 6 {
            kept.remove(0);
        }
        kept.push((side, pixels.clone()));
        pixels
    })
}

pub fn draw(scene: &mut Scene, at: Rect, look: Look, alpha: f32) {
    if alpha < 0.004 || at.w < 1.0 {
        return;
    }
    let scale = scene.scale().max(0.1);
    let px = (at.w * scale).round().max(1.0) as usize;
    // up to a few pixels a cell the uneven rounding shows, past that it's lost in the size
    if px < CELLS * 3 {
        let pixels = if look == Look::STILL { still(px) } else { Rc::new(sampled(px, look)) };
        let (left, top) = ((at.x * scale).round(), (at.y * scale).round());
        runs(px, |x, y| Some(pixels[y * px + x]).filter(|c| c.a > 0.0), |x, y, n, c| {
            scene.fill(Rect::new((left + x as f32) / scale, (top + y as f32) / scale, n as f32 / scale, 1.0 / scale), 0.0, c.with_alpha(c.a * alpha));
        });
        return;
    }
    let shape = Shape::full();
    // cell edges land on whole screen pixels, or neighbours would show a seam
    let edge = |from: f32, size: f32, i: usize| ((from + size * i as f32 / CELLS as f32) * scale).round() / scale;
    runs(CELLS, |x, y| shape.cell(x, y, look), |x, y, n, c| {
        let (left, right, top, bottom) = (edge(at.x, at.w, x), edge(at.x, at.w, x + n), edge(at.y, at.h, y), edge(at.y, at.h, y + 1));
        scene.fill(Rect::new(left, top, right - left, bottom - top), 0.0, c.with_alpha(alpha));
    });
}

// neighbours of one colour in a row are painted as one
fn runs(n: usize, cell: impl Fn(usize, usize) -> Option<Color>, mut paint: impl FnMut(usize, usize, usize, Color)) {
    for y in 0..n {
        let mut x = 0;
        while x < n {
            let (color, from) = (cell(x, y), x);
            while x < n && cell(x, y) == color {
                x += 1;
            }
            if let Some(c) = color {
                paint(from, y, x - from, c);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count(shape: &Shape, part: f32, want: Color) -> usize {
        let look = Look { part, ..Look::STILL };
        (0..CELLS * CELLS).filter(|i| shape.cell(i % CELLS, i / CELLS, look) == Some(want)).count()
    }

    #[test]
    fn more_of_the_ring_lights_up_as_it_plays() {
        let shape = Shape::full();
        let ahead = [0.1, 0.4, 0.7, 1.0].map(|part| count(&shape, part, AHEAD));
        assert!(ahead.windows(2).all(|w| w[0] > w[1]), "{ahead:?}");
    }

    #[test]
    fn nothing_is_cut_off_at_the_edges() {
        let shape = Shape::full();
        let whole = MOON.iter().flat_map(|row| row.iter()).filter(|c| matches!(c, b'w' | b'v')).count();
        for (part, far) in [0.0, 0.25, REST, 1.0].into_iter().flat_map(|part| [(part, false), (part, true)]) {
            // the moon comes near the sides at both ends of the song and still has all its cells
            let moon = (0..CELLS * CELLS).filter(|i| matches!(shape.moon_cell(i % CELLS, i / CELLS, part, far), Some(c) if c != GAP)).count();
            assert_eq!(moon, whole, "at {part}");
            let look = Look { part, ..Look::STILL };
            assert!((0..CELLS).all(|x| shape.cell(x, 0, look).is_none() && shape.cell(x, CELLS - 1, look).is_none()));
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_tray_gets_the_colours_and_clear_corners() {
        for side in [28, 42, 56, 112] {
            let data = argb(side);
            assert_eq!(data.len(), side * side * 4);
            assert_eq!(data[..4], [0, 0, 0, 0]);
            let has = |rgb: [u8; 3]| data.chunks_exact(4).any(|px| px[0] == 255 && px[1..] == rgb);
            assert!(has([0xff, 0xd2, 0x3f]) && has([255, 255, 255]) && has([0xff, 0x8a, 0x2b]), "at {side}");
        }
    }

    #[test]
    fn every_size_in_the_app_is_the_same_picture() {
        let shape = Shape::full();
        let cells = |i: usize| shape.cell(i % CELLS, i / CELLS, Look::STILL);
        let whole = sampled(CELLS, Look::STILL);
        assert!((0..CELLS * CELLS).all(|i| match cells(i) {
            Some(c) => (c.r - whole[i].r).abs() + (c.g - whole[i].g).abs() + (c.b - whole[i].b).abs() < 1e-3 && whole[i].a > 0.999,
            None => whole[i].a == 0.0,
        }));
        // between whole cells it covers as much as it should, no more and no less
        let covered = |side: usize| sampled(side, Look::STILL).iter().map(|c| c.a).sum::<f32>() / (side * side) as f32;
        for side in [24, 40, 44, 48, 60, 72] {
            assert!((covered(side) - covered(CELLS)).abs() < 1e-3, "at {side}");
        }
    }

    #[test]
    fn the_opening_lap_lights_the_whole_ring_and_ends_at_rest() {
        let shape = Shape::full();
        let dim = |turn: f32| {
            let look = Look { turn: Some(turn), ..Look::STILL };
            (0..CELLS * CELLS).filter(|i| matches!(shape.cell(i % CELLS, i / CELLS, look), Some(c) if c == AHEAD || c == BEHIND)).count()
        };
        let left = [0.0, 0.6, 1.2, 1.6, 1.999].map(dim);
        // while the moon is behind the planet there is nothing more to see lit
        assert!(left.windows(2).all(|w| w[0] >= w[1]) && left[0] > left[2] && left[2] > left[4] && left[4] == 0, "{left:?}");
        // no jump from the last moment of the lap to the mark it settles into
        let end = Look { turn: Some(2.0 + REST), ..Look::STILL };
        for i in 0..CELLS * CELLS {
            let [a, b] = [end, Look::STILL].map(|look| shape.cell(i % CELLS, i / CELLS, look).map(|c| [c.r, c.g, c.b].map(|v| (v * 255.0).round())));
            assert_eq!(a, b, "at {i}");
        }
        assert_eq!(Look::lap(1.0, REST, 0.0).turn, None);
    }

    #[test]
    fn the_moon_runs_left_to_right_along_the_ring() {
        let at = Rect::new(0.0, 0.0, 320.0, 320.0);
        let xs = [0.0, 0.3, REST, 1.0].map(|part| moon_at(at, part).0);
        assert!(xs.windows(2).all(|w| w[0] < w[1]) && xs[0] > 0.0 && xs[3] < 320.0, "{xs:?}");
    }
}
