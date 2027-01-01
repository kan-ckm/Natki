// the natki planet, drawn cell by cell so it stays crisp at any size. its wavy ring is a seek bar: lit up to the note that
// rides on it and purple after it, and a second, smaller note follows round the back

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::LazyLock;

use crate::gfx::{Color, Rect, Scene};

// how much of the ring the still mark has played
pub const REST: f32 = 0.34;
// enough for the notes to read as notes and for every step of the picture it was made from
const CELLS: usize = 96;
// the whole way round, the front is 0 to 1 from left to right and the back 1 to 2 from right to left
const ROUND: f32 = 2.0;
// how far ahead of the big note the small one is
const SMALL_AHEAD: f32 = 0.80;
const RING_HALF: f32 = 3.3;
const GLOBE: (f32, f32, f32) = (48.3, 47.9, 29.6);

// hot at the top, through pink, to deep blue
const BANDS: [Color; 9] = [
    Color::hex(0xffd246),
    Color::hex(0xffb145),
    Color::hex(0xfd8b2a),
    Color::hex(0xfd6229),
    Color::hex(0xf0354d),
    Color::hex(0xe8388d),
    Color::hex(0xe838dc),
    Color::hex(0x7b38e8),
    Color::hex(0x383ae8),
];
const PLAYED: Color = Color::hex(0xbbbeff);
const AHEAD: Color = Color::hex(0xb92fff);
const BACK_LEFT: Color = Color::hex(0x69b9ff);
const BACK_RIGHT: Color = Color::hex(0xff699b);
// the ring before the opening lap has reached it
const UNLIT: Color = Color::hex(0x363b78);
const UNLIT_BACK: Color = Color::hex(0x23274f);
const NOTE: Color = Color::hex(0xe6ffff);
const BIG_INK: Color = Color::hex(0x2f2b66);
const SMALL_INK: Color = Color::hex(0x662b35);
pub const GLOW: Color = Color::hex(0xb04ca8);
pub const STAR: Color = Color::hex(0xcdd3ff);
pub const SPARKLE: Color = Color::hex(0xffe4b2);

const BIG: [&[u8; 16]; 15] = [
    b"......#####.....",
    b"..###########...",
    b"..##o##########.",
    b".##ooooooooo###.",
    b"####o#o####o####",
    b"######o####o####",
    b"######o####o####",
    b"######o####o####",
    b"######o####o####",
    b"####ooo##ooo####",
    b"###oooo#oooo####",
    b"###oooo#oooo###.",
    b"####oo###oo####.",
    b"..############..",
    b".....######.....",
];
const SMALL: [&[u8; 12]; 13] = [
    b"...######...",
    b".#########..",
    b".#####ooo##.",
    b".#####oooo##",
    b"######o#####",
    b"######o##o##",
    b"##o###o#ooo#",
    b"##o###o##o##",
    b"##oo##o####.",
    b".##oooo####.",
    b".###oo#####.",
    b"..########..",
    b"...#####....",
];

// the middle of the ring, its front from left to right and its back from right to left
const FRONT: [(f32, f32); 15] = [
    (9.8, 51.9), (11.3, 56.3), (16.6, 59.3), (24.9, 58.2), (35.0, 54.0), (40.9, 50.5), (46.9, 49.1), (53.3, 51.2),
    (60.0, 56.7), (65.2, 61.8), (70.0, 65.7), (76.7, 68.0), (83.1, 65.7), (86.1, 61.8), (86.8, 56.9),
];
const BACK: [(f32, f32); 11] = [
    (86.8, 56.9), (86.4, 51.2), (83.1, 45.7), (78.1, 42.5), (71.7, 40.7), (48.7, 38.8), (28.6, 40.7), (22.6, 42.1),
    (16.6, 42.7), (11.8, 46.2), (9.8, 51.9),
];

// which band a place on the globe is in, fitted to the picture: one light from the top left, another from under the
// ring. the numbers go with 1, y, y2, y3, x, xy, xy2, x2, x2y, x3
const OVER: [f32; 10] = [3.659, 4.666, 1.283, 0.494, 1.109, -0.820, -1.836, 3.548, -0.828, -0.334];
const UNDER: [f32; 10] = [7.058, -20.906, 46.05, -23.49, 4.321, -10.498, 6.097, 9.018, -6.635, 0.541];

struct Sparkle {
    at: (f32, f32),
    arms: (f32, f32),
    // where on the ring the big note is when this one comes out
    from: f32,
}

const SPARKLES: [Sparkle; 5] = [
    Sparkle { at: (68.5, 69.5), arms: (6.5, 10.5), from: 0.76 },
    Sparkle { at: (88.5, 58.5), arms: (3.5, 5.5), from: 1.0 },
    Sparkle { at: (77.5, 34.5), arms: (2.5, 3.5), from: 1.23 },
    Sparkle { at: (25.5, 42.5), arms: (4.5, 6.5), from: 1.77 },
    Sparkle { at: (8.5, 54.5), arms: (2.5, 3.5), from: 0.02 },
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    // how much of the ring is played, 0 to 1
    pub part: f32,
    // where on the ring the big note is, past 1 it's round the back and past 2 on its next lap
    pub note: f32,
    // seconds, for the clouds and the sparkles. they lie still at None
    pub drift: Option<f32>,
    // how much of its one opening lap is done. None once it has settled
    pub opening: Option<f32>,
}

impl Look {
    pub const STILL: Self = Self { part: REST, note: REST, drift: None, opening: None };

    // the opening lap, t from 0 to 1: the notes set off from where they stay, go round once and colour the ring behind them
    pub fn lap(t: f32, part: f32, drift: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        Self { part, note: part + ROUND * t, drift: Some(drift), opening: (t < 1.0).then_some(t) }
    }

    // whether the opening lap has come past this place
    fn reached(&self, place: f32) -> bool {
        self.opening.is_none_or(|t| (place - self.part).rem_euclid(ROUND) <= ROUND * t)
    }
}

// what a cell holds, worked out once: where along the ring it is and which band of the globe
#[derive(Clone, Copy, Default)]
struct Cell {
    front: Option<f32>,
    back: Option<f32>,
    band: Option<f32>,
    // the top row of the ring's front, which catches the light
    rim: bool,
}

struct Shape {
    cells: Vec<Cell>,
    front: Vec<(f32, f32)>,
    back: Vec<(f32, f32)>,
}

static SHAPE: LazyLock<Shape> = LazyLock::new(Shape::new);

// evenly spaced places along a smooth line through these points. before and after are its neighbours past both ends
fn line(points: &[(f32, f32)], before: (f32, f32), after: (f32, f32)) -> Vec<(f32, f32)> {
    const FINE: usize = 24;
    const PLACES: usize = 160;
    let all: Vec<_> = std::iter::once(before).chain(points.iter().copied()).chain([after]).collect();
    let mut fine = Vec::new();
    for w in all.windows(4) {
        for i in 0..FINE {
            let t = i as f32 / FINE as f32;
            let mix = |a: f32, b: f32, c: f32, d: f32| 0.5 * (2.0 * b + (c - a) * t + (2.0 * a - 5.0 * b + 4.0 * c - d) * t * t + (3.0 * b - a - 3.0 * c + d) * t * t * t);
            fine.push((mix(w[0].0, w[1].0, w[2].0, w[3].0), mix(w[0].1, w[1].1, w[2].1, w[3].1)));
        }
    }
    fine.extend(points.last());
    let mut far = vec![0.0f32];
    for w in fine.windows(2) {
        far.push(far[far.len() - 1] + (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1));
    }
    let whole = far[far.len() - 1];
    let mut k = 0;
    (0..=PLACES)
        .map(|i| {
            let want = whole * i as f32 / PLACES as f32;
            while k + 2 < fine.len() && far[k + 1] < want {
                k += 1;
            }
            let t = ((want - far[k]) / (far[k + 1] - far[k]).max(1e-6)).clamp(0.0, 1.0);
            (fine[k].0 + (fine[k + 1].0 - fine[k].0) * t, fine[k].1 + (fine[k + 1].1 - fine[k].1) * t)
        })
        .collect()
}

// how far along a line the nearest place is, when this cell is on the ring
fn along(line: &[(f32, f32)], x: f32, y: f32) -> Option<f32> {
    let far = |p: &(f32, f32)| (p.0 - x).hypot(p.1 - y);
    let (i, p) = line.iter().enumerate().min_by(|a, b| far(a.1).total_cmp(&far(b.1)))?;
    (far(p) < RING_HALF).then(|| i as f32 / (line.len() - 1) as f32)
}

impl Shape {
    fn new() -> Self {
        let front = line(&FRONT, BACK[BACK.len() - 2], BACK[1]);
        let back = line(&BACK, FRONT[FRONT.len() - 2], FRONT[1]);
        let mut cells: Vec<Cell> = (0..CELLS * CELLS)
            .map(|i| {
                let (x, y) = ((i % CELLS) as f32 + 0.5, (i / CELLS) as f32 + 0.5);
                let on_globe = (x - GLOBE.0).hypot(y - GLOBE.1) < GLOBE.2;
                let band = on_globe.then(|| {
                    let over = front.iter().min_by(|a, b| (a.0 - x).abs().total_cmp(&(b.0 - x).abs())).is_some_and(|p| y < p.1);
                    let (u, v) = ((x - 48.0) / 30.0, (y - 48.0) / 30.0);
                    let terms = [1.0, v, v * v, v * v * v, u, u * v, u * v * v, u * u, u * u * v, u * u * u];
                    terms.iter().zip(if over { OVER } else { UNDER }).map(|(a, b)| a * b).sum()
                });
                Cell { front: along(&front, x, y), back: along(&back, x, y).filter(|_| !on_globe), band, rim: false }
            })
            .collect();
        for i in CELLS..cells.len() {
            cells[i].rim = cells[i].front.is_some_and(|t| t < 0.8) && cells[i - CELLS].front.is_none();
        }
        Self { cells, front, back }
    }

    // a note's middle in cells, and whether it's round the back
    fn note(&self, place: f32) -> ((f32, f32), bool) {
        let place = place.rem_euclid(ROUND);
        let far = place >= 1.0;
        let line = if far { &self.back } else { &self.front };
        let at = (place - if far { 1.0 } else { 0.0 }) * (line.len() - 1) as f32;
        let i = (at as usize).min(line.len() - 2);
        let t = at - i as f32;
        ((line[i].0 + (line[i + 1].0 - line[i].0) * t, line[i].1 + (line[i + 1].1 - line[i].1) * t), far)
    }

    // the whole picture, row by row
    fn picture(&self, look: Look) -> Vec<Option<Color>> {
        let mut out: Vec<Option<Color>> = self.cells.iter().enumerate().map(|(i, c)| ring_or_globe(*c, i, look)).collect();
        for (n, star) in SPARKLES.iter().enumerate().filter(|(_, s)| look.reached(s.from)) {
            // each on its own slow blink, never quite gone
            let size = look.drift.map_or(1.0, |t| 0.78 + 0.22 * (t * (1.1 + 0.23 * n as f32) + n as f32 * 1.9).sin());
            let (rx, ry) = (star.arms.0 * size, star.arms.1 * size);
            for (i, cell) in out.iter_mut().enumerate() {
                let (dx, dy) = ((i % CELLS) as f32 + 0.5 - star.at.0, (i / CELLS) as f32 + 0.5 - star.at.1);
                if dx.abs() < rx && dy.abs() < ry && (dx.abs() / rx).sqrt() + (dy.abs() / ry).sqrt() < 1.06 {
                    *cell = Some(SPARKLE);
                }
            }
        }
        self.stamp(&mut out, look.note + SMALL_AHEAD, &SMALL, SMALL_INK);
        self.stamp(&mut out, look.note, &BIG, BIG_INK);
        out
    }

    // it steps from cell to cell, so its outline never changes on the way
    fn stamp<const W: usize>(&self, out: &mut [Option<Color>], place: f32, note: &[&[u8; W]], ink: Color) {
        let ((cx, cy), far) = self.note(place);
        let (left, top) = ((cx - W as f32 * 0.5).round() as i32, (cy - note.len() as f32 * 0.5).round() as i32);
        for (j, row) in note.iter().enumerate() {
            for (i, look) in row.iter().enumerate().filter(|(_, c)| **c != b'.') {
                let (x, y) = (left + i as i32, top + j as i32);
                let n = CELLS as i32;
                if !(0..n).contains(&x) || !(0..n).contains(&y) {
                    continue;
                }
                let at = (y * n + x) as usize;
                if !(far && self.cells[at].band.is_some()) {
                    out[at] = Some(if *look == b'o' { ink } else { NOTE });
                }
            }
        }
    }
}

fn ring_or_globe(cell: Cell, i: usize, look: Look) -> Option<Color> {
    let (x, y) = ((i % CELLS) as f32, (i / CELLS) as f32);
    if let Some(t) = cell.front {
        return Some(match look.reached(t) {
            false => UNLIT,
            // the light wraps round both ends, as on the picture
            true if t > 0.95 => BACK_RIGHT,
            true if t < look.part || cell.rim => PLAYED,
            true => AHEAD,
        });
    }
    if let Some(band) = cell.band {
        // clouds crawl along the bands while it's alive
        let sway = look.drift.map_or(0.0, |t| (x * 0.11 + y * 0.05 + t * 0.7).sin() * 0.16 + (x * 0.05 - t * 0.45).sin() * 0.12);
        return Some(BANDS[(band + sway).clamp(0.0, BANDS.len() as f32 - 1.0) as usize]);
    }
    cell.back.map(|t| match look.reached(1.0 + t) {
        false => UNLIT_BACK,
        true if t > 0.84 && x < 12.0 => PLAYED,
        true if t > 0.5 => BACK_LEFT,
        true => BACK_RIGHT,
    })
}

// the planet as straight argb32 in network byte order, which is what the tray asks for. trays are tiny, so the
// empty cells at either side are left off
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
    let cells = SHAPE.picture(look);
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

// where the big note is in a planet drawn in this box
pub fn note_at(at: Rect, place: f32) -> (f32, f32) {
    let ((x, y), _) = SHAPE.note(place);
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
    // standing still, uneven rounding shows up to a few pixels a cell. moving, it's lost as soon as every cell has a pixel
    if px < if look == Look::STILL { CELLS * 3 } else { CELLS } && px % CELLS != 0 {
        let pixels = if look == Look::STILL { still(px) } else { Rc::new(sampled(px, look)) };
        let (left, top) = ((at.x * scale).round(), (at.y * scale).round());
        runs(px, |x, y| Some(pixels[y * px + x]).filter(|c| c.a > 0.0), |x, y, n, c| {
            scene.fill(Rect::new((left + x as f32) / scale, (top + y as f32) / scale, n as f32 / scale, 1.0 / scale), 0.0, c.with_alpha(c.a * alpha));
        });
        return;
    }
    let cells = SHAPE.picture(look);
    // cell edges land on whole screen pixels, or neighbours would show a seam
    let edge = |from: f32, size: f32, i: usize| ((from + size * i as f32 / CELLS as f32) * scale).round() / scale;
    runs(CELLS, |x, y| cells[y * CELLS + x], |x, y, n, c| {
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

    fn count(look: Look, want: Color) -> usize {
        SHAPE.picture(look).into_iter().filter(|c| *c == Some(want)).count()
    }

    #[test]
    fn more_of_the_ring_lights_up_as_it_plays() {
        // the note is kept in one place, or it would hide a different piece of the ring each time
        let lit = [0.1, 0.4, 0.7, 0.9].map(|part| count(Look { part, ..Look::STILL }, PLAYED));
        assert!(lit.windows(2).all(|w| w[0] < w[1]), "{lit:?}");
    }

    #[test]
    fn nothing_is_cut_off_at_the_edges() {
        for i in 0..40 {
            let note = i as f32 * 0.05;
            let all = SHAPE.picture(Look { note, ..Look::STILL });
            assert!((0..CELLS).all(|x| all[x].is_none() && all[(CELLS - 1) * CELLS + x].is_none()));
            let ((x, y), far) = SHAPE.note(note);
            assert!(x - 8.0 >= 0.0 && x + 8.0 <= CELLS as f32 && y > 8.0, "at {note}: {x}, {y}");
            // at the front the big note always has all its cells
            if !far {
                let whole = BIG.iter().flat_map(|row| row.iter()).filter(|c| **c == b'o').count();
                assert_eq!(all.iter().filter(|c| **c == Some(BIG_INK)).count(), whole, "at {note}");
            }
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_tray_gets_the_colours_and_clear_corners() {
        for side in [28, 42, 56, 112] {
            let data = argb(side);
            assert_eq!(data.len(), side * side * 4);
            assert_eq!(data[..4], [0, 0, 0, 0]);
            let has = |c: Color| {
                let rgb = [c.r, c.g, c.b].map(|v| (v * 255.0).round() as u8);
                data.chunks_exact(4).any(|px| px[0] == 255 && px[1..] == rgb)
            };
            assert!(has(BANDS[0]) && has(NOTE) && has(AHEAD), "at {side}");
        }
    }

    #[test]
    fn every_size_in_the_app_is_the_same_picture() {
        let cells = SHAPE.picture(Look::STILL);
        let whole = sampled(CELLS, Look::STILL);
        assert!((0..CELLS * CELLS).all(|i| match cells[i] {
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
    fn the_opening_lap_goes_round_once_and_ends_at_rest() {
        // the ring by itself, the notes cover a different piece of it each time
        let unlit = |t: f32| {
            let look = Look::lap(t, REST, 0.0);
            SHAPE.cells.iter().enumerate().filter(|(i, c)| matches!(ring_or_globe(**c, *i, look), Some(c) if c == UNLIT || c == UNLIT_BACK)).count()
        };
        let left = [0.0, 0.25, 0.5, 0.75, 1.0].map(unlit);
        assert!(left.windows(2).all(|w| w[0] > w[1]) && left[4] == 0, "{left:?}");
        let (start, end) = (SHAPE.note(Look::lap(0.0, REST, 0.0).note), SHAPE.note(Look::lap(1.0, REST, 0.0).note));
        assert!((start.0 .0 - end.0 .0).abs() < 0.01 && start.1 == end.1);
        // no jump from the last moment of the lap to the mark it settles into
        let still = Look { drift: None, ..Look::lap(1.0, REST, 0.0) };
        assert!(SHAPE.picture(still) == SHAPE.picture(Look::STILL));
    }

    #[test]
    fn the_note_runs_left_to_right_and_comes_back_behind() {
        let at = Rect::new(0.0, 0.0, 320.0, 320.0);
        let xs = [0.0, 0.3, 0.6, 1.0, 1.5, 1.9].map(|place| note_at(at, place).0);
        assert!(xs[..4].windows(2).all(|w| w[0] < w[1]) && xs[3..].windows(2).all(|w| w[0] > w[1]), "{xs:?}");
    }
}
