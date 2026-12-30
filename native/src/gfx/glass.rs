// glass buttons sitting next to each other blur nearly the same patch, so a row of them can share one blur

use super::blur;
use super::geom::Rect;
use super::scene::{Backdrop, BackdropBlur, Cmd, Scene};

// how much else may be drawn between two buttons before looking further isn't worth it
const MAX_BETWEEN: usize = 64;

// the patch of the surface a gaussian glass reads, none for the kinds that never share
pub(crate) fn source_area(b: &Backdrop, surface: Rect, scale: f32) -> Option<Rect> {
    let BackdropBlur::Gaussian(radius) = b.blur else { return None };
    let area = b.rect.scaled(scale).outset(blur::reach(radius * scale)).intersect(&surface).snapped_out();
    (!area.is_empty()).then_some(area)
}

// the later glasses that can use the blur made for the one at this command, and the patch that covers them all
pub(crate) fn sharing(scene: &Scene, at: usize, surface: Rect) -> Option<(Rect, Vec<usize>)> {
    let Cmd::Backdrop(first) = scene.cmds[at] else { return None };
    let (lead, scale) = (&scene.backdrops[first], scene.scale);
    if lead.shader.is_some() {
        return None;
    }
    let mut patch = source_area(lead, surface, scale)?;
    let mut apart = patch.w * patch.h;
    let mut faces = vec![lead.rect.scaled(scale).snapped_out()];
    let (mut with, mut between) = (Vec::new(), Vec::new());
    for cmd in &scene.cmds[at + 1..] {
        match cmd {
            // what a button draws on its own face barely reaches the next one, anything else would be missing from a shared blur
            Cmd::Quads { start, end, .. } => {
                for q in &scene.quads[*start as usize..*end as usize] {
                    let shown = Rect::new(q.rect[0], q.rect[1], q.rect[2], q.rect[3]).intersect(&Rect::from_edges(q.clip[0], q.clip[1], q.clip[2], q.clip[3]));
                    if !shown.is_empty() && !faces.iter().any(|f| holds(f, &shown)) {
                        between.push(shown);
                    }
                }
            }
            Cmd::Backdrop(i) => {
                let b = &scene.backdrops[*i];
                let face = b.rect.scaled(scale).snapped_out();
                let area = source_area(b, surface, scale).filter(|_| b.opacity > 0.001 && b.shader.is_none() && b.blur == lead.blur);
                let joined = area.map(|a| (a, cover(&patch, &a)));
                match joined {
                    Some((a, all))
                        if all.w * all.h <= apart + a.w * a.h
                            && !between.iter().any(|r| !r.intersect(&a).is_empty())
                            && !faces.iter().any(|f| !f.intersect(&face).is_empty()) =>
                    {
                        patch = all;
                        apart += a.w * a.h;
                        faces.push(face);
                        with.push(*i);
                    }
                    _ => between.push(face),
                }
            }
            Cmd::PushLayer(_) | Cmd::PopLayer | Cmd::ShaderFill(_) => break,
        }
        if between.len() > MAX_BETWEEN {
            break;
        }
    }
    (!with.is_empty()).then_some((patch, with))
}

fn holds(outer: &Rect, r: &Rect) -> bool {
    r.x >= outer.x && r.y >= outer.y && r.right() <= outer.right() && r.bottom() <= outer.bottom()
}

fn cover(a: &Rect, b: &Rect) -> Rect {
    Rect::from_edges(a.x.min(b.x), a.y.min(b.y), a.right().max(b.right()), a.bottom().max(b.bottom()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gfx::Color;

    const WIN: Rect = Rect::new(0.0, 0.0, 1000.0, 800.0);

    fn scene(draw: impl FnOnce(&mut Scene)) -> Scene {
        let mut s = Scene::new();
        s.begin(1000.0, 800.0, 1.0);
        draw(&mut s);
        s.finish();
        s
    }

    fn button(s: &mut Scene, x: f32, blur: f32) {
        let r = Rect::new(x, 24.0, 36.0, 36.0);
        s.backdrop(Backdrop::blur(r, blur));
        s.fill(r, 18.0, Color::rgba(1.0, 1.0, 1.0, 0.1));
    }

    fn first_glass(s: &Scene) -> usize {
        s.cmds.iter().position(|c| matches!(c, Cmd::Backdrop(_))).unwrap()
    }

    #[test]
    fn neighbours_share_one_blur() {
        let s = scene(|s| (0..3).for_each(|i| button(s, 24.0 + 46.0 * i as f32, 28.0)));
        let (patch, with) = sharing(&s, first_glass(&s), WIN).unwrap();
        assert_eq!(with, vec![1, 2]);
        assert!(s.backdrops.iter().all(|b| holds(&patch, &source_area(b, WIN, 1.0).unwrap())));
    }

    #[test]
    fn far_or_different_glass_stays_on_its_own() {
        let far = scene(|s| [24.0, 800.0].into_iter().for_each(|x| button(s, x, 28.0)));
        assert!(sharing(&far, first_glass(&far), WIN).is_none());
        let other = scene(|s| [(24.0, 28.0), (70.0, 18.0)].into_iter().for_each(|(x, b)| button(s, x, b)));
        assert!(sharing(&other, first_glass(&other), WIN).is_none());
    }

    #[test]
    fn something_drawn_under_the_next_button_keeps_it_out() {
        let s = scene(|s| {
            button(s, 24.0, 28.0);
            s.fill(Rect::new(60.0, 0.0, 200.0, 200.0), 0.0, Color::WHITE);
            button(s, 70.0, 28.0);
        });
        assert!(sharing(&s, first_glass(&s), WIN).is_none());
    }
}
