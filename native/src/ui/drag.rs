// dragging a row up or down a list to put it somewhere else, the row follows the pointer and the rows it passes slide out of its way

use super::{sub, Curve, Id, Spring, Ui};

// how far the pointer travels before a press on a grip counts as a drag
const DRAG_SLOP: f32 = 4.0;

// how long a row takes to slide out of the dragged one's way, and to settle once it's dropped
const MAKE_ROOM: f32 = 0.18;

// spring physics for dynamic-stack reorder pockets
const STACK_STIFFNESS: f32 = 420.0;
const STACK_DAMPING_RATIO: f32 = 0.82;

// the grip held down, which row it belongs to, and where the pointer and the list were when it went down
#[derive(Clone, Copy)]
struct Held {
    from: usize,
    start_y: f32,
    start_scroll: f32,
    moved: bool,
}

#[derive(Clone, Copy)]
struct HoldState {
    from: usize,
    start_x: f32,
    start_y: f32,
    start_scroll: f32,
    grab_row_y: Option<f32>,
    pressed_at: f32,
    from_grip: bool,
    lifted: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct HoldReorderOpts {
    pub hold_secs: f32,
    pub hold_slop: f32,
    pub drag_slop: f32,
    pub animations: bool,
}

impl Default for HoldReorderOpts {
    fn default() -> Self {
        Self { hold_secs: 0.22, hold_slop: 8.0, drag_slop: DRAG_SLOP, animations: true }
    }
}

// one list's drag this frame
#[derive(Clone, Copy, Default)]
pub struct Reorder {
    // the row being dragged, where it would land now, and how far it has moved
    pub dragging: Option<(usize, usize, f32)>,
    // a drag that just ended somewhere new, from, to, and how far it had moved when it was let go
    pub dropped: Option<(usize, usize, f32)>,
    // row currently being held before lift threshold elapses, and progress 0..=1
    pub holding: Option<(usize, f32)>,
    // horizontal pointer travel from drag start, for subtle left/right sway
    pub drag_dx: f32,
    // live pointer position while dragging
    pub pointer: Option<(f32, f32)>,
    // measured window Y of row `from` when grab/lift anchored, for pixel-exact overlay placement
    pub grab_row_y: Option<f32>,
    // pure screen-space vertical pointer travel from lift start (without scroll delta)
    pub pointer_dy: f32,
    // scroll delta since lift start so the drop pocket tracks scrolling accurately
    pub scroll_delta: f32,
    // true while dragging and on the release frame so clicks don't trigger playback
    pub suppress_click: bool,
}

impl Ui {
    // reads the drag for one list, where row i is pulled by its grip and every row sits pitch below the last
    pub fn reorder(&mut self, list: Id, count: usize, pitch: f32, grip: impl Fn(usize) -> Id) -> Reorder {
        let memory = sub(list, 0xd7a9);
        let mut held = *self.memory::<Option<Held>>(memory);
        let pointer_y = self.input.pointer.map(|p| p.1);
        if held.is_none() && self.input.pressed {
            if let (Some(i), Some(y)) = ((0..count).find(|&i| self.hot == Some(grip(i))), pointer_y) {
                held = Some(Held { from: i, start_y: y, start_scroll: self.scroll_offset(list), moved: false });
            }
        }
        let mut out = Reorder::default();
        if let Some(h) = held.as_mut() {
            // scrolling the list while dragging carries the row along with the content
            let dy = pointer_y.unwrap_or(h.start_y) - h.start_y + self.scroll_offset(list) - h.start_scroll;
            h.moved |= dy.abs() > DRAG_SLOP;
            let to = (h.from as f32 + dy / pitch).round().clamp(0.0, count.saturating_sub(1) as f32) as usize;
            if self.input.down && h.from < count {
                out.dragging = h.moved.then_some((h.from, to, dy));
                self.moving = true;
            } else {
                if h.moved && to != h.from && h.from < count {
                    out.dropped = Some((h.from, to, dy));
                }
                held = None;
            }
        }
        *self.memory::<Option<Held>>(memory) = held;
        out
    }

    // reads drag-to-reorder where grabbing the grip starts immediately past drag_slop and holding anywhere on the row lifts after hold_secs
    pub fn reorder_hold(
        &mut self,
        list: Id,
        count: usize,
        pitch: f32,
        opts: HoldReorderOpts,
        grip: impl Fn(usize) -> Id,
        row: impl Fn(usize) -> Id,
    ) -> Reorder {
        let memory = sub(list, 0xd7aa);
        let mut held = *self.memory::<Option<HoldState>>(memory);
        let pointer = self.input.pointer;
        if held.is_none() && self.input.pressed {
            if let Some((px, py)) = pointer {
                let picked = (0..count)
                    .find(|&i| self.hot == Some(grip(i)))
                    .map(|i| (i, true))
                    .or_else(|| (0..count).find(|&i| self.hot == Some(row(i))).map(|i| (i, false)));
                if let Some((from, from_grip)) = picked {
                    held = Some(HoldState {
                        from,
                        start_x: px,
                        start_y: py,
                        start_scroll: self.scroll_offset(list),
                        grab_row_y: self.rect(row(from)).map(|r| r.y),
                        pressed_at: self.time,
                        from_grip,
                        lifted: false,
                    });
                }
            }
        }
        let mut out = Reorder::default();
        if let Some(h) = held.as_mut() {
            let (px, py) = pointer.unwrap_or((h.start_x, h.start_y));
            let dx = px - h.start_x;
            let scroll = self.scroll_offset(list);
            let scroll_delta = scroll - h.start_scroll;
            let dy = py - h.start_y + scroll_delta;

            let mut cancel = false;
            if !h.lifted {
                if h.from_grip {
                    if dy.abs() > opts.drag_slop {
                        h.lifted = true;
                    }
                } else if dx.hypot(py - h.start_y) > opts.hold_slop || scroll_delta.abs() > 2.0 {
                    cancel = true;
                } else {
                    let elapsed = (self.time - h.pressed_at).max(0.0);
                    if elapsed >= opts.hold_secs {
                        h.lifted = true;
                        // re-anchor at lift so the floating card never jumps on the first drag frame
                        h.start_x = px;
                        h.start_y = py;
                        h.start_scroll = scroll;
                        if let Some(r) = self.rect(row(h.from)) {
                            h.grab_row_y = Some(r.y);
                        }
                    } else if self.input.down {
                        let progress = if opts.hold_secs > 0.001 { (elapsed / opts.hold_secs).clamp(0.0, 1.0) } else { 1.0 };
                        out.holding = Some((h.from, progress));
                        self.moving = true;
                    }
                }
            }

            if cancel {
                held = None;
            } else if self.input.down && h.from < count {
                if h.lifted {
                    let pointer_dy = py - h.start_y;
                    let scroll_delta = scroll - h.start_scroll;
                    let drag_dy = pointer_dy + scroll_delta;
                    let drag_dx = px - h.start_x;
                    let to = (h.from as f32 + drag_dy / pitch).round().clamp(0.0, count.saturating_sub(1) as f32) as usize;
                    out.dragging = Some((h.from, to, drag_dy));
                    out.drag_dx = drag_dx;
                    out.pointer = pointer;
                    out.grab_row_y = h.grab_row_y;
                    out.pointer_dy = pointer_dy;
                    out.scroll_delta = scroll_delta;
                    out.suppress_click = true;
                    self.moving = true;
                }
            } else {
                if h.lifted && h.from < count {
                    let drag_dy = py - h.start_y + scroll - h.start_scroll;
                    let to = (h.from as f32 + drag_dy / pitch).round().clamp(0.0, count.saturating_sub(1) as f32) as usize;
                    out.suppress_click = true;
                    if to != h.from {
                        out.dropped = Some((h.from, to, drag_dy));
                    }
                }
                held = None;
            }
        }
        *self.memory::<Option<HoldState>>(memory) = held;
        out
    }

    // how far row i should sit from its place this frame, keyed by the row's own identity so the slide carries over when the list reorders under it
    pub fn reorder_shift(&mut self, drag: &Reorder, i: usize, key: Id, pitch: f32) -> f32 {
        let anim = sub(key, 0x5_41f7);
        if let Some((from, to, dy)) = drag.dragging {
            if i == from {
                return self.anim(anim, dy, 0.0, Curve::Ease);
            }
            let room = match () {
                _ if from < to && i > from && i <= to => -pitch,
                _ if from > to && i >= to && i < from => pitch,
                _ => 0.0,
            };
            return self.anim(anim, room, MAKE_ROOM, Curve::Ease);
        }
        if let Some((from, to, dy)) = drag.dropped {
            // the list has already moved, so the others are where they were drawn and the dropped row eases the last bit into its spot
            let left = if i == to { dy - (to as f32 - from as f32) * pitch } else { 0.0 };
            return self.anim(anim, left, 0.0, Curve::Ease);
        }
        self.anim(anim, 0.0, MAKE_ROOM, Curve::Ease)
    }

    // spring-driven row displacement with a dynamic pocket that expands around the drop slot
    pub fn reorder_spring_shift(&mut self, drag: &Reorder, i: usize, key: Id, pitch: f32, pocket_expand: f32, animations: bool) -> f32 {
        let anim = sub(key, 0x5_41f8);
        let mut spring = *self.memory::<Spring>(anim);
        let out = if let Some((from, to, dy)) = drag.dragging {
            if i == from {
                spring = Spring::at(dy);
                dy
            } else {
                let (base, vis) = if from < to && i > from && i <= to {
                    (-pitch, i - 1)
                } else if from > to && i >= to && i < from {
                    (pitch, i + 1)
                } else {
                    (0.0, i)
                };
                let pocket = if vis < to {
                    -pocket_expand * 0.5
                } else if vis > to {
                    pocket_expand * 0.5
                } else {
                    0.0
                };
                let target = base + pocket;
                if !animations {
                    spring = Spring::at(target);
                    target
                } else {
                    spring.step(target, STACK_STIFFNESS, STACK_DAMPING_RATIO, self.dt);
                    if !spring.settled(target) {
                        self.moving = true;
                    }
                    spring.x
                }
            }
        } else if let Some((from, to, dy)) = drag.dropped {
            // list has already moved; shift spring origin to match last frame's screen Y
            if i == to {
                spring = Spring::at(dy - (to as f32 - from as f32) * pitch);
            } else if from < to && i >= from && i < to {
                spring.x += pitch;
            } else if from > to && i > to && i <= from {
                spring.x -= pitch;
            }
            if !animations {
                spring = Spring::at(0.0);
                0.0
            } else {
                if !spring.settled(0.0) {
                    spring.step(0.0, STACK_STIFFNESS, STACK_DAMPING_RATIO, self.dt);
                    if !spring.settled(0.0) {
                        self.moving = true;
                    }
                }
                spring.x
            }
        } else if !animations {
            spring = Spring::at(0.0);
            0.0
        } else {
            if !spring.settled(0.0) {
                spring.step(0.0, STACK_STIFFNESS, STACK_DAMPING_RATIO, self.dt);
                if !spring.settled(0.0) {
                    self.moving = true;
                }
            }
            spring.x
        };
        *self.memory::<Spring>(anim) = spring;
        out
    }
}

impl Reorder {
    // whether row i is the one being dragged right now, to lift it above the others
    pub fn lifts(&self, i: usize) -> bool {
        self.dragging.is_some_and(|(from, _, _)| from == i)
    }

    // whether row clicks should be ignored this frame because a drag is active or just ended
    pub fn suppresses_click(&self) -> bool {
        self.dragging.is_some() || self.suppress_click
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gfx::Rect;
    use crate::ui::{id, id_at, Hit};

    fn setup_ui(count: usize, pitch: f32) -> Ui {
        let mut ui = Ui::new();
        for i in 0..count {
            let y = i as f32 * pitch;
            let row_rect = Rect::new(0.0, y, 300.0, pitch);
            let grip_rect = Rect::new(270.0, y, 30.0, pitch);
            ui.hits.push(Hit { id: id_at("row", i), rect: row_rect, full: row_rect, scroll: None, passive: false });
            ui.hits.push(Hit { id: id_at("grip", i), rect: grip_rect, full: grip_rect, scroll: None, passive: false });
        }
        ui
    }

    #[test]
    fn hold_activates_only_after_hold_secs_and_suppresses_click() {
        let list = id("list");
        let opts = HoldReorderOpts { hold_secs: 0.22, hold_slop: 8.0, drag_slop: 4.0, animations: true };
        let mut ui = setup_ui(5, 50.0);

        // press down on row 1 body (not grip)
        ui.input.pointer = Some((50.0, 75.0));
        ui.input.pressed = true;
        ui.input.down = true;
        ui.begin(1.00, 1.0 / 60.0);
        let r0 = ui.reorder_hold(list, 5, 50.0, opts, |i| id_at("grip", i), |i| id_at("row", i));
        assert!(r0.dragging.is_none());
        assert_eq!(r0.holding.map(|(i, _)| i), Some(1));
        assert!(ui.end());

        // still before hold_secs
        ui.begin(1.15, 0.15);
        let r1 = ui.reorder_hold(list, 5, 50.0, opts, |i| id_at("grip", i), |i| id_at("row", i));
        assert!(r1.dragging.is_none());
        assert!(r1.holding.is_some_and(|(i, p)| i == 1 && p > 0.6 && p < 0.8));
        assert!(ui.end());

        // crosses hold_secs -> lifts at dy = 0 anchored to row 1's rect (y = 50.0)
        ui.begin(1.23, 0.08);
        let r2 = ui.reorder_hold(list, 5, 50.0, opts, |i| id_at("grip", i), |i| id_at("row", i));
        assert_eq!(r2.dragging, Some((1, 1, 0.0)));
        assert_eq!(r2.grab_row_y, Some(50.0));
        assert_eq!(r2.pointer_dy, 0.0);
        assert_eq!(r2.scroll_delta, 0.0);
        assert!(r2.suppresses_click());
        assert!(ui.end());

        // release on the same row -> no drop, click still suppressed
        ui.input.down = false;
        ui.input.released = true;
        ui.begin(1.25, 0.02);
        let r3 = ui.reorder_hold(list, 5, 50.0, opts, |i| id_at("grip", i), |i| id_at("row", i));
        assert!(r3.dropped.is_none());
        assert!(r3.suppresses_click());
    }

    #[test]
    fn grip_drag_starts_immediately_past_slop() {
        let list = id("list");
        let opts = HoldReorderOpts::default();
        let mut ui = setup_ui(5, 50.0);

        ui.input.pointer = Some((285.0, 75.0));
        ui.input.pressed = true;
        ui.input.down = true;
        ui.begin(0.0, 1.0 / 60.0);
        let r0 = ui.reorder_hold(list, 5, 50.0, opts, |i| id_at("grip", i), |i| id_at("row", i));
        assert!(r0.dragging.is_none());
        ui.end();

        // move 60px down within 16ms (< hold_secs) on grip
        ui.input.pointer = Some((285.0, 135.0));
        ui.begin(0.016, 1.0 / 60.0);
        let r1 = ui.reorder_hold(list, 5, 50.0, opts, |i| id_at("grip", i), |i| id_at("row", i));
        assert_eq!(r1.dragging, Some((1, 2, 60.0)));
        assert!(r1.suppresses_click());
    }

    #[test]
    fn spring_shift_expands_dynamic_pocket_and_preserves_continuity_on_drop() {
        let pitch = 50.0;
        let pocket = 14.0;
        let keys: Vec<Id> = (0..5).map(|i| id_at("song", i)).collect();

        // Case 1: dragging down (1 -> 3)
        let mut ui = Ui::new();
        let drag = Reorder { dragging: Some((1, 3, 100.0)), ..Default::default() };
        let mut last_screen_y = [0.0f32; 5];
        for _ in 0..80 {
            ui.begin(ui.time() + 1.0 / 60.0, 1.0 / 60.0);
            for i in 0..5 {
                let s = ui.reorder_spring_shift(&drag, i, keys[i], pitch, pocket, true);
                last_screen_y[i] = i as f32 * pitch + s;
            }
            ui.end();
        }
        assert!((last_screen_y[0] - (-7.0)).abs() < 0.2);
        assert!((last_screen_y[2] - 43.0).abs() < 0.2);
        assert!((last_screen_y[3] - 93.0).abs() < 0.2);
        assert!((last_screen_y[4] - 207.0).abs() < 0.2);

        // drop: list reordered [0, 2, 3, 1, 4]
        let reordered = [keys[0], keys[2], keys[3], keys[1], keys[4]];
        let old_for_new = [0, 2, 3, 1, 4];
        let drop = Reorder { dropped: Some((1, 3, 100.0)), ..Default::default() };
        ui.begin(ui.time() + 1.0 / 60.0, 1.0 / 60.0);
        for new_i in 0..5 {
            let s = ui.reorder_spring_shift(&drop, new_i, reordered[new_i], pitch, pocket, true);
            let screen_y = new_i as f32 * pitch + s;
            let expected = last_screen_y[old_for_new[new_i]];
            assert!((screen_y - expected).abs() < 1.5, "new_i={new_i} got {screen_y} expected {expected}");
        }
        ui.end();

        // settles cleanly back to 0.0 and stops requesting frames
        let idle = Reorder::default();
        for _ in 0..80 {
            ui.begin(ui.time() + 1.0 / 60.0, 1.0 / 60.0);
            for (new_i, &k) in reordered.iter().enumerate() {
                let _ = ui.reorder_spring_shift(&idle, new_i, k, pitch, pocket, true);
            }
            ui.end();
        }
        ui.begin(ui.time() + 1.0 / 60.0, 1.0 / 60.0);
        for (new_i, &k) in reordered.iter().enumerate() {
            assert_eq!(ui.reorder_spring_shift(&idle, new_i, k, pitch, pocket, true), 0.0);
        }
        assert!(!ui.end());

        // animations=false snaps immediately
        let mut snap_ui = Ui::new();
        snap_ui.begin(0.0, 1.0 / 60.0);
        let s = snap_ui.reorder_spring_shift(&drag, 2, keys[2], pitch, pocket, false);
        assert_eq!(s, -pitch - pocket * 0.5);
        assert!(!snap_ui.end());

        // Case 2: dragging up (3 -> 1) continuity
        let mut ui2 = Ui::new();
        let drag_up = Reorder { dragging: Some((3, 1, -100.0)), ..Default::default() };
        let mut up_y = [0.0f32; 5];
        for _ in 0..80 {
            ui2.begin(ui2.time() + 1.0 / 60.0, 1.0 / 60.0);
            for i in 0..5 {
                let s = ui2.reorder_spring_shift(&drag_up, i, keys[i], pitch, pocket, true);
                up_y[i] = i as f32 * pitch + s;
            }
            ui2.end();
        }
        let reordered_up = [keys[0], keys[3], keys[1], keys[2], keys[4]];
        let old_for_up = [0, 3, 1, 2, 4];
        let drop_up = Reorder { dropped: Some((3, 1, -100.0)), ..Default::default() };
        ui2.begin(ui2.time() + 1.0 / 60.0, 1.0 / 60.0);
        for new_i in 0..5 {
            let s = ui2.reorder_spring_shift(&drop_up, new_i, reordered_up[new_i], pitch, pocket, true);
            let screen_y = new_i as f32 * pitch + s;
            let expected = up_y[old_for_up[new_i]];
            assert!((screen_y - expected).abs() < 1.5, "up new_i={new_i} got {screen_y} expected {expected}");
        }
    }
}
