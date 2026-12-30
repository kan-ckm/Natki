// blurred layers whose content didn't change since the last frame, held so resting lyrics aren't drawn and blurred again every time something else moves

use super::geom::Rect;
use super::pool::{tex_bytes, Pool, PoolTex};
use super::scene::{Cmd, Layer, Quad, QuadTex, Scene};
use std::time::Instant;

// a picture is only worth holding once it came back within this many frames, and is let go after missing as many. the miniplayer takes every other one
const FRESH: u64 = 3;
const MAX_BYTES: usize = 24 * 1024 * 1024;

pub(crate) struct Kept {
    key: u64,
    pub tex: PoolTex,
    pub area: [f32; 4],
    pub scene: Rect,
    used: u64,
}

// a blur drawn this frame that takes its texture out of the pool once the frame is on its way
pub(crate) struct Adopt {
    pub key: u64,
    pub pool_index: usize,
    pub area: [f32; 4],
    pub scene: Rect,
}

#[derive(Default)]
pub(crate) struct Keeper {
    pub items: Vec<Kept>,
    pub adopting: Vec<Adopt>,
    seen: Vec<(u64, u64)>,
    frame: u64,
}

impl Keeper {
    pub fn find(&mut self, key: u64) -> Option<usize> {
        let i = self.items.iter().position(|k| k.key == key)?;
        self.items[i].used = self.frame;
        self.items[i].tex.last_used = Instant::now();
        Some(i)
    }

    // notes the picture was drawn, true when it also was a moment ago and there's room to hold it
    pub fn worth_keeping(&mut self, key: u64, bytes: usize) -> bool {
        let again = match self.seen.iter_mut().find(|(k, _)| *k == key) {
            Some((_, at)) => {
                *at = self.frame;
                true
            }
            None => {
                self.seen.push((key, self.frame));
                false
            }
        };
        let held: usize = self.items.iter().map(|k| tex_bytes(&k.tex)).sum();
        again && held + bytes <= MAX_BYTES && self.adopting.iter().all(|a| a.key != key)
    }

    // call once the frame is submitted, before the pool closes its own frame
    pub fn end_frame(&mut self, pool: &mut Pool) {
        let frame = self.frame;
        let mut i = 0;
        while i < self.items.len() {
            if frame - self.items[i].used >= FRESH {
                pool.give(self.items.swap_remove(i).tex);
            } else {
                i += 1;
            }
        }
        // taken from the highest index down, so the ones still waiting keep theirs
        self.adopting.sort_by_key(|a| std::cmp::Reverse(a.pool_index));
        for a in self.adopting.drain(..) {
            self.items.push(Kept { key: a.key, tex: pool.take(a.pool_index), area: a.area, scene: a.scene, used: frame });
        }
        self.seen.retain(|(_, at)| frame - at < FRESH);
        self.frame += 1;
    }

    // hands everything back, for the pool to free on its own terms
    pub fn release(&mut self, pool: &mut Pool) {
        for k in self.items.drain(..) {
            pool.give(k.tex);
        }
        self.seen.clear();
    }

    pub fn idle(&self, now: Instant) -> bool {
        !self.items.is_empty() && self.items.iter().all(|k| k.tex.is_idle(now))
    }
}

// everything that decides how a blurred layer looks before it's laid down, none when it holds more than plain shapes and text
pub(crate) fn layer_key(scene: &Scene, from: usize, layer: &Layer, area: Rect, salt: u64) -> Option<u64> {
    if layer.shader.is_some() || layer.blur * scene.scale <= 0.5 {
        return None;
    }
    let mut h = Fold(salt);
    for v in [area.x, area.y, area.w, area.h, layer.blur, scene.scale] {
        h.add(v.to_bits());
    }
    for cmd in &scene.cmds[from + 1..] {
        match cmd {
            Cmd::PopLayer => return Some(h.0),
            // an image's slot can be given to another picture, so its id doesn't say what it shows
            Cmd::Quads { tex: QuadTex::Image(_), .. } => return None,
            Cmd::Quads { start, end, tex } => {
                h.add(end - start);
                h.add(matches!(tex, QuadTex::GlyphMask) as u32 + 2 * matches!(tex, QuadTex::GlyphColor) as u32);
                let quads: &[Quad] = &scene.quads[*start as usize..*end as usize];
                bytemuck::cast_slice::<Quad, u32>(quads).iter().for_each(|w| h.add(*w));
            }
            Cmd::PushLayer(_) | Cmd::Backdrop(_) | Cmd::ShaderFill(_) => return None,
        }
    }
    None
}

// a cheap multiply and rotate hash, since this runs over every glyph of the lyrics each frame
struct Fold(u64);

impl Fold {
    fn add(&mut self, w: u32) {
        self.0 = (self.0.rotate_left(23) ^ w as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    }
}
