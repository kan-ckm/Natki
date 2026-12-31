// the toolkit on top of the engine, who's under the pointer, what's animating, what scrolled, and flexbox layout

// the shell uses part of the toolkit so far, and the pages being ported will use the rest

mod anim;
mod drag;
pub mod droplet;
mod icons;
mod input;
mod layout;

pub use anim::{damped_step, Curve, Spring};
pub use drag::{HoldReorderOpts, Reorder};
pub use droplet::{droplet, hover_droplet, DropletStyle};
#[cfg(windows)]
pub use icons::icon_mask;
pub use icons::Icons;
pub use input::{Input, TextOp};
pub use layout::{col, div, icon, image, paint, row, text, text_paint, text_raw, El, IntoText, Painter};

use crate::gfx::{Rect, Scene, TextSystem};
use std::any::Any;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;
use unicode_normalization::char::is_combining_mark;

pub type Id = u64;

// at or under this opacity a box draws nothing, takes no clicks and isn't placed, so ui.rect loses it
pub(crate) const UNSEEN: f32 = 0.001;

#[inline]
fn hash_str(name: &str) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let bytes = name.as_bytes();
    let mut chunks = bytes.chunks_exact(8);
    for chunk in &mut chunks {
        h = (h ^ u64::from_ne_bytes(chunk.try_into().unwrap())).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
    for &b in chunks.remainder() {
        h = (h ^ b as u64).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
    h ^ (bytes.len() as u64).rotate_left(32)
}

#[inline]
pub fn id(name: &str) -> Id {
    let h = hash_str(name);
    h ^ (h >> 32)
}

#[inline]
pub fn id_at(name: &str, index: usize) -> Id {
    let h = (hash_str(name) ^ index as u64).wrapping_mul(0x517c_c1b7_2722_0a95);
    h ^ (h >> 32)
}

#[inline]
pub fn id_pair(name: &str, a: usize, b: usize) -> Id {
    let h = (hash_str(name) ^ a as u64).wrapping_mul(0x517c_c1b7_2722_0a95);
    let h = (h ^ b as u64).wrapping_mul(0x517c_c1b7_2722_0a95);
    h ^ (h >> 32)
}

// a second id from the same box, so one element can run several animations (a hover fade and a press bounce) without them sharing a key
pub fn sub(base: Id, part: u64) -> Id {
    base.wrapping_mul(0x9e37_79b9_7f4a_7c15).wrapping_add(part)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Axis {
    X,
    Y,
}

// a box from the last frame that can take the pointer, in paint order so the last one is on top, and scroll views say which way they move
#[derive(Clone, Copy, Debug)]
pub(crate) struct Hit {
    pub id: Id,
    // the part that can be pointed at, after clipping, and where the whole box is
    pub rect: Rect,
    pub full: Rect,
    pub scroll: Option<Axis>,
    pub passive: bool,
    // where the boxes inside this one stop in the paint order, so something floating above it isn't taken for a part of it
    pub end: usize,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Scroll {
    pub offset: f32,
    pub target: f32,
    pub max: f32,
    // the scrollbar from the last frame, where its track runs and how tall its thumb is, for dragging
    pub bar_top: f32,
    pub bar_len: f32,
    pub thumb: f32,
    // how lit the scrollbar is, brighter under the pointer, while dragged and just after scrolling
    pub glow: f32,
}

// the scrollbar of a scroll view takes the pointer under an id of its own
pub(crate) fn scrollbar_id(scroll: Id) -> Id {
    sub(scroll, 0x5c_0b_a7)
}

// where a thumb grabbed at grab (its distance from the thumb's top) sits for a pointer at y, as a scroll offset
pub(crate) fn offset_for_thumb(s: &Scroll, y: f32, grab: f32) -> f32 {
    let room = (s.bar_len - s.thumb).max(1.0);
    (((y - grab) - s.bar_top) / room).clamp(0.0, 1.0) * s.max
}

// how far two fingers travel sideways to go back, and the pause that ends one swipe
const SWIPE_BACK: f32 = 110.0;
const SWIPE_PAUSE: f32 = 0.25;

// how far a swipe travels before it picks sideways or up and down for good
const AXIS_SLOP: f32 = 4.0;

#[derive(Default, Debug)]
pub(crate) struct TextFieldLayout {
    pub text_x: f32,
    pub text_w: f32,
    pub scroll_x: f32,
    pub stops: Vec<(usize, f32)>,
}

#[derive(Clone, Copy, Debug, Default)]
struct TextEditState {
    cursor: usize,
    anchor: Option<usize>,
    blink_reset: f32,
}

#[derive(Clone, Debug)]
pub enum DragItem {
    Song(natki_core::youtube::models::SongItem),
    Playlist { id: String, name: String, cover: Option<String>, reorderable: bool },
    Folder { id: String, name: String, count: usize },
}

pub struct Ui {
    pub input: Input,
    pub icons: Icons,
    hits: Vec<Hit>,
    next_hits: Vec<Hit>,
    hot: Option<Id>,
    active: Option<Id>,
    clicked: Option<Id>,
    focused: Option<Id>,
    text_state: TextEditState,
    text_dragging: bool,
    // what a right click landed on this frame
    context: Option<Id>,
    // a sideways two finger swipe nothing else took, how far it's gone, when it last moved, and whether it already went back
    swipe: f32,
    swipe_at: f32,
    swipe_spent: bool,
    went_back: bool,
    // the way the current trackpad swipe or finger picked, when it last moved, and what it travelled before picking
    swipe_axis: Option<Axis>,
    swipe_axis_at: f32,
    swipe_undecided: (f32, f32),
    anims: anim::Anims,
    scrolls: HashMap<Id, Scroll>,
    // a scrollbar being dragged, its scroll view and where on the thumb it was grabbed
    dragging_bar: Option<(Id, f32)>,
    // when each scroll view last moved under the wheel, so things that scroll on their own can stay out of the way
    wheeled: HashMap<Id, f32>,
    engine: layout::Engine,
    // small bits of state an element keeps between frames, like a button's spring
    memory: HashMap<Id, (u64, Box<dyn Any>)>,
    suppress_clicks: bool,
    song_drag_active: bool,
    playlist_drag_active: bool,
    folder_drag_active: bool,
    selected_song_ids: HashSet<String>,
    drag_items_prev: Vec<(Id, DragItem)>,
    drag_items_next: Vec<(Id, DragItem)>,
    frame_id: u64,
    time: f32,
    dt: f32,
    moving: bool,
    drifting: bool,
    pub animations: bool,
}

impl Default for Ui {
    fn default() -> Self {
        Self::new()
    }
}

impl Ui {
    pub fn new() -> Self {
        Self {
            input: Input::default(),
            icons: Icons::new(),
            hits: Vec::new(),
            next_hits: Vec::new(),
            hot: None,
            active: None,
            clicked: None,
            focused: None,
            text_state: TextEditState::default(),
            text_dragging: false,
            context: None,
            swipe: 0.0,
            swipe_at: 0.0,
            swipe_spent: false,
            went_back: false,
            swipe_axis: None,
            swipe_axis_at: 0.0,
            swipe_undecided: (0.0, 0.0),
            anims: anim::Anims::default(),
            scrolls: HashMap::new(),
            dragging_bar: None,
            wheeled: HashMap::new(),
            engine: layout::Engine::default(),
            memory: HashMap::new(),
            suppress_clicks: false,
            song_drag_active: false,
            playlist_drag_active: false,
            folder_drag_active: false,
            selected_song_ids: HashSet::new(),
            drag_items_prev: Vec::new(),
            drag_items_next: Vec::new(),
            frame_id: 0,
            time: 0.0,
            dt: 1.0 / 60.0,
            moving: false,
            drifting: false,
            animations: true,
        }
    }

    // reads the pointer against last frame's boxes, so whatever was drawn on top decides hover and clicks
    pub fn begin(&mut self, time: f32, dt: f32) {
        self.frame_id = self.frame_id.wrapping_add(1);
        self.time = time;
        self.dt = dt;
        self.moving = false;
        self.drifting = false;
        self.suppress_clicks = false;
        std::mem::swap(&mut self.drag_items_prev, &mut self.drag_items_next);
        self.drag_items_next.clear();
        let pointer = self.input.pointer;
        let under = |scroll: Option<Axis>| -> Option<Id> {
            let (x, y) = pointer?;
            self.hits
                .iter()
                .rev()
                .find(|h| h.scroll == scroll && (scroll.is_some() || !h.passive) && h.rect.contains(x, y))
                .map(|h| h.id)
        };
        self.hot = under(None);
        let rows = under(Some(Axis::X));
        let pages = under(Some(Axis::Y));

        self.clicked = None;
        self.context = if self.input.secondary { self.hot } else { None };
        self.went_back = self.input.back;
        self.lock_swipe_axis(time);
        self.track_swipe(time, rows);
        if self.input.pressed {
            self.active = self.hot;
            if self.focused.is_some() && self.hot != self.focused {
                self.focused = None;
                self.text_state = TextEditState::default();
                self.text_dragging = false;
                self.input.preedit.clear();
            }
        }
        if self.input.released {
            if self.active.is_some() && self.active == self.hot {
                self.clicked = self.active;
            }
            self.active = None;
        }

        // trackpad swipes apply directly so scrolling tracks the fingers one to one with no rubber band lag
        for (target, delta) in [(rows, self.input.scroll_x_direct), (pages, self.input.scroll_direct)] {
            if delta == 0.0 {
                continue;
            }
            if let Some(id) = target {
                if let Some(s) = self.scrolls.get_mut(&id) {
                    let next = (s.offset + delta).clamp(0.0, s.max);
                    s.offset = next;
                    s.target = next;
                    self.wheeled.insert(id, time);
                }
            }
        }
        // notched mouse wheels move the target and glide smoothly toward it
        for (target, delta) in [(rows, self.input.wheel_x), (pages, self.input.wheel)] {
            if delta == 0.0 {
                continue;
            }
            if let Some(id) = target {
                if let Some(s) = self.scrolls.get_mut(&id) {
                    s.target = (s.target + delta).clamp(0.0, s.max);
                    self.wheeled.insert(id, time);
                }
            }
        }
        // a scrollbar's thumb follows the pointer while held, and a press on its track jumps the thumb under it
        if self.input.pressed {
            if let (Some(hot), Some((_, y))) = (self.hot, pointer) {
                if let Some((&scroll, s)) = self.scrolls.iter().find(|(id, _)| scrollbar_id(**id) == hot) {
                    let thumb_top = s.bar_top + (s.bar_len - s.thumb).max(0.0) * if s.max > 0.0 { s.offset / s.max } else { 0.0 };
                    let grab = if y >= thumb_top && y <= thumb_top + s.thumb { y - thumb_top } else { s.thumb * 0.5 };
                    self.dragging_bar = Some((scroll, grab));
                }
            }
        }
        if !self.input.down {
            self.dragging_bar = None;
        }
        if let (Some((scroll, grab)), Some((_, y))) = (self.dragging_bar, pointer) {
            if let Some(s) = self.scrolls.get_mut(&scroll) {
                let at = offset_for_thumb(s, y, grab);
                s.offset = at;
                s.target = at;
                self.wheeled.insert(scroll, time);
                self.moving = true;
            }
        }
        // lit under the pointer or while dragged, and for a moment after the view scrolls, then it fades back
        for (id, s) in self.scrolls.iter_mut() {
            let bar = scrollbar_id(*id);
            let recent = self.wheeled.get(id).is_some_and(|at| time - at < 0.9);
            let want = if self.hot == Some(bar) || self.dragging_bar.is_some_and(|(d, _)| d == *id) { 1.0 } else if recent { 0.6 } else { 0.0 };
            let next = s.glow + (want - s.glow) * (1.0 - (-dt * 10.0).exp());
            if (next - s.glow).abs() > 0.002 {
                self.moving = true;
            }
            s.glow = next;
        }

        // each scroll view eases toward where a wheel or auto-follow asked
        let follow = 1.0 - (-dt * 18.0).exp();
        for s in self.scrolls.values_mut() {
            if (s.target - s.offset).abs() < 0.05 {
                s.offset = s.target;
            } else {
                s.offset += (s.target - s.offset) * follow;
                self.moving = true;
            }
        }
    }

    // seconds since the app started, for things that move on their own like a breathing cover
    pub fn time(&self) -> f32 {
        self.time
    }

    // seconds since the last frame
    pub fn dt(&self) -> f32 {
        self.dt
    }

    // counts frames, so something can tell it wasn't drawn on the one before
    pub fn frame(&self) -> u64 {
        self.frame_id
    }

    // something drawn by hand is still moving, so another frame is wanted
    pub fn keep_moving(&mut self) {
        self.moving = true;
    }

    // a decoration plays along with the song on its own, so another frame is wanted but not at every refresh of a fast screen
    pub fn keep_drifting(&mut self) {
        self.drifting = true;
    }

    // true when a scroll, a spring or a transition moved this frame and has to follow the screen's full rate
    pub fn needs_full_rate(&self) -> bool {
        self.moving
    }

    // a value this element keeps from frame to frame, made fresh the first time it's asked for
    pub fn memory<T: Default + 'static>(&mut self, id: Id) -> &mut T {
        let frame = self.frame_id;
        let slot = self.memory.entry(id).or_insert_with(|| (frame, Box::new(T::default())));
        slot.0 = frame;
        if !slot.1.is::<T>() {
            slot.1 = Box::new(T::default());
        }
        slot.1.downcast_mut::<T>().expect("just made the right kind")
    }

    pub fn hovered(&self, id: Id) -> bool {
        self.hot == Some(id)
    }

    pub fn pressed(&self, id: Id) -> bool {
        self.active == Some(id) && self.hot == Some(id)
    }

    // true while this box was pressed and the pointer is still held down, even after dragging outside it
    pub fn dragging(&self, id: Id) -> bool {
        self.active == Some(id) && self.input.down
    }

    pub fn clicked(&self, id: Id) -> bool {
        !self.suppress_clicks && self.clicked == Some(id)
    }

    pub fn suppress_clicks(&mut self) {
        self.suppress_clicks = true;
    }

    pub fn is_dragging_scrollbar(&self) -> bool {
        self.dragging_bar.is_some()
    }

    pub fn is_text_dragging(&self) -> bool {
        self.text_dragging
    }

    pub fn is_song_drag_active(&self) -> bool {
        self.song_drag_active
    }

    pub fn set_song_drag_active(&mut self, active: bool) {
        self.song_drag_active = active;
    }

    pub fn is_playlist_drag_active(&self) -> bool {
        self.playlist_drag_active
    }

    pub fn set_playlist_drag_active(&mut self, active: bool) {
        self.playlist_drag_active = active;
    }

    pub fn set_folder_drag_active(&mut self, active: bool) {
        self.folder_drag_active = active;
    }

    pub fn set_selected_song_ids(&mut self, ids: HashSet<String>) {
        self.selected_song_ids = ids;
    }

    pub fn is_song_selected(&self, song_id: &str) -> bool {
        !self.selected_song_ids.is_empty() && self.selected_song_ids.contains(song_id)
    }

    pub fn register_song_drag(&mut self, id: Id, song: &natki_core::youtube::models::SongItem) {
        self.drag_items_next.push((id, DragItem::Song(song.clone())));
    }

    pub fn register_playlist_drag(&mut self, id: Id, playlist_id: &str, name: &str, cover: Option<&str>, reorderable: bool) {
        self.drag_items_next.push((
            id,
            DragItem::Playlist {
                id: playlist_id.to_string(),
                name: name.to_string(),
                cover: cover.map(str::to_string),
                reorderable,
            },
        ));
    }

    pub fn register_folder_drag(&mut self, id: Id, folder_id: &str, name: &str, count: usize) {
        self.drag_items_next.push((
            id,
            DragItem::Folder {
                id: folder_id.to_string(),
                name: name.to_string(),
                count,
            },
        ));
    }

    // the song or playlist a press picks up, the pressed box itself or the row or card it sits inside, never one covered by the player bar or a menu
    pub fn drag_item_under_pointer(&self) -> Option<(Id, DragItem)> {
        let (x, y) = self.input.pointer?;
        let takes = |h: &Hit| !h.passive && h.scroll.is_none() && h.rect.contains(x, y);
        let top = self.hits.iter().rposition(takes)?;
        self.hits[..=top]
            .iter()
            .rev()
            .filter(|h| h.end > top && takes(h))
            .find_map(|h| self.drag_items_prev.iter().rev().find(|(id, _)| *id == h.id).cloned())
    }

    // the screen box of whatever element was clicked this frame, so detail pages can grow right out of the tapped card
    pub fn clicked_rect(&self) -> Option<Rect> {
        self.clicked.and_then(|id| self.rect(id))
    }

    pub fn focus(&mut self, id: Id) {
        if self.focused != Some(id) {
            self.input.preedit.clear();
            self.text_state = TextEditState { cursor: usize::MAX, anchor: None, blink_reset: self.time };
            self.text_dragging = false;
        }
        self.focused = Some(id);
    }

    pub fn blur(&mut self) {
        self.focused = None;
        self.text_state = TextEditState::default();
        self.text_dragging = false;
        self.input.preedit.clear();
    }

    pub fn is_focused(&self, id: Id) -> bool {
        self.focused == Some(id)
    }

    pub fn has_focus(&self) -> bool {
        self.focused.is_some()
    }

    pub fn focused_rect(&self) -> Option<Rect> {
        self.focused.and_then(|id| self.rect(id))
    }

    pub fn ime_preedit(&self) -> &str {
        &self.input.preedit
    }

    pub fn clear_preedit(&mut self) {
        self.input.preedit.clear();
    }

    pub(crate) fn text_field_layout(&mut self, id: Id) -> Rc<RefCell<TextFieldLayout>> {
        self.memory::<Rc<RefCell<TextFieldLayout>>>(sub(id, 78)).clone()
    }

    pub(crate) fn text_cursor(&self, id: Id, value: &str) -> usize {
        if self.focused == Some(id) {
            clamp_to_boundary(value, self.text_state.cursor)
        } else {
            value.len()
        }
    }

    pub(crate) fn text_selection(&self, id: Id, value: &str) -> Option<Range<usize>> {
        if self.focused != Some(id) {
            return None;
        }
        selection_range(value, self.text_state.cursor, self.text_state.anchor)
    }

    pub(crate) fn text_blink_since(&self, id: Id) -> f32 {
        if self.focused == Some(id) {
            (self.time - self.text_state.blink_reset).max(0.0)
        } else {
            0.0
        }
    }

    // focus, caret positioning, selection edits and enter for a one line text field, giving back whether it changed and whether it was submitted
    pub fn edit_text(&mut self, id: Id, value: &mut String, max_len: usize, digits_only: bool) -> (bool, bool) {
        let layout_cell = self.text_field_layout(id);
        let hit_pos = |px: f32, val: &str| -> usize {
            let layout = layout_cell.borrow();
            if layout.stops.is_empty() {
                return val.len();
            }
            let local_x = px - layout.text_x + layout.scroll_x;
            cursor_from_x(&layout.stops, local_x)
        };

        if self.active == Some(id) && self.input.pressed {
            if self.focused != Some(id) {
                self.input.preedit.clear();
            }
            self.focused = Some(id);
            let pos = self.input.pointer.map_or(value.len(), |(px, _)| hit_pos(px, value));
            let pos = clamp_to_boundary(value, pos);
            self.text_state = TextEditState { cursor: pos, anchor: Some(pos), blink_reset: self.time };
            self.text_dragging = true;
        }
        if self.focused != Some(id) {
            return (false, false);
        }
        if self.text_dragging && self.active == Some(id) && self.input.down && !self.input.pressed {
            if let Some((px, _)) = self.input.pointer {
                let pos = clamp_to_boundary(value, hit_pos(px, value));
                if pos != self.text_state.cursor {
                    self.text_state.cursor = pos;
                    self.text_state.blink_reset = self.time;
                }
            }
        }
        if !self.input.down && self.text_dragging {
            self.text_dragging = false;
            if self.text_state.anchor == Some(self.text_state.cursor) {
                self.text_state.anchor = None;
            }
        }
        if self.input.escape {
            self.blur();
            return (false, false);
        }

        self.text_state.cursor = clamp_to_boundary(value, self.text_state.cursor);
        self.text_state.anchor = self.text_state.anchor.map(|a| clamp_to_boundary(value, a));
        if self.text_state.anchor == Some(self.text_state.cursor) && !self.text_dragging {
            self.text_state.anchor = None;
        }

        if self.input.select_all {
            if let Some(r) = select_all_range(value) {
                self.text_state.anchor = Some(r.start);
                self.text_state.cursor = r.end;
            } else {
                self.text_state.anchor = None;
                self.text_state.cursor = 0;
            }
            self.text_state.blink_reset = self.time;
        }

        let mut changed = false;
        let mut cursor = self.text_state.cursor;
        let mut anchor = self.text_state.anchor;

        if self.input.copy || self.input.cut {
            if let Some(range) = selection_range(value, cursor, anchor) {
                let copied = crate::system::copy_text(value[range.clone()].to_string());
                if self.input.cut && copied {
                    let (edited, next_cursor) = apply_text_edit(value, range, "", max_len.max(value.len()), false);
                    changed |= edited != *value;
                    *value = edited;
                    cursor = next_cursor;
                    anchor = None;
                    self.text_state.blink_reset = self.time;
                }
            }
        }

        let ops = std::mem::take(&mut self.input.text_ops);
        if !ops.is_empty() {
            if apply_text_ops(value, &mut cursor, &mut anchor, &ops, max_len, digits_only) {
                changed = true;
            }
            self.text_state.blink_reset = self.time;
        }
        if self.input.paste {
            if let Some(text) = crate::system::paste_text() {
                let range = selection_range(value, cursor, anchor).unwrap_or(cursor..cursor);
                let (edited, next_cursor) = apply_text_edit(value, range, &text, max_len, digits_only);
                changed |= edited != *value;
                *value = edited;
                cursor = next_cursor;
                anchor = None;
                self.text_state.blink_reset = self.time;
            }
        }

        self.text_state.cursor = clamp_to_boundary(value, cursor);
        self.text_state.anchor = anchor
            .map(|a| clamp_to_boundary(value, a))
            .filter(|&a| self.text_dragging || a != self.text_state.cursor);

        let submitted = self.input.enter;
        (changed, submitted)
    }

    // a right click, two-finger click or ctrl-click on this
    pub fn context_clicked(&self, id: Id) -> bool {
        self.context == Some(id)
    }

    // the mouse's back button, or two fingers swiped right across something that couldn't scroll that way
    pub fn went_back(&self) -> bool {
        self.went_back
    }

    // a swipe is never perfectly straight, so it keeps to the way it started, otherwise the page drifts while a shelf slides
    fn lock_swipe_axis(&mut self, time: f32) {
        let (dx, dy) = (self.input.scroll_x_direct, self.input.scroll_direct);
        if dx == 0.0 && dy == 0.0 {
            return;
        }
        if time - self.swipe_axis_at > SWIPE_PAUSE {
            self.swipe_axis = None;
            self.swipe_undecided = (0.0, 0.0);
        }
        self.swipe_axis_at = time;
        let axis = match self.swipe_axis {
            Some(axis) => axis,
            None => {
                let (x, y) = (self.swipe_undecided.0 + dx, self.swipe_undecided.1 + dy);
                if x.abs().max(y.abs()) < AXIS_SLOP {
                    self.swipe_undecided = (x, y);
                    (self.input.scroll_x_direct, self.input.scroll_direct) = (0.0, 0.0);
                    return;
                }
                // the few points held back while deciding still count, so nothing feels lost
                (self.input.scroll_x_direct, self.input.scroll_direct) = (x, y);
                self.swipe_undecided = (0.0, 0.0);
                *self.swipe_axis.insert(if x.abs() > y.abs() { Axis::X } else { Axis::Y })
            }
        };
        match axis {
            Axis::X => self.input.scroll_direct = 0.0,
            Axis::Y => self.input.scroll_x_direct = 0.0,
        }
    }

    // the trackpad's sideways swipes that no shelf could use add up into a back gesture, once per swipe
    fn track_swipe(&mut self, time: f32, rows: Option<Id>) {
        let (dx, dy) = if self.input.swipe_x != 0.0 || self.input.swipe_y != 0.0 {
            (self.input.swipe_x, self.input.swipe_y)
        } else {
            (self.input.scroll_x_direct, self.input.scroll_direct)
        };
        if time - self.swipe_at > SWIPE_PAUSE {
            self.swipe = 0.0;
            self.swipe_spent = false;
        }
        if dx == 0.0 || dx.abs() < dy.abs() * 1.5 {
            return;
        }
        self.swipe_at = time;
        let taken = rows.and_then(|id| self.scrolls.get(&id)).is_some_and(|s| (dx < 0.0 && s.offset > 0.5) || (dx > 0.0 && s.offset < s.max - 0.5));
        if taken {
            self.swipe = 0.0;
            return;
        }
        self.swipe += dx;
        // fingers moving right scroll content toward its start, which comes in as a negative delta
        if !self.swipe_spent && self.swipe < -SWIPE_BACK {
            self.swipe_spent = true;
            self.went_back = true;
        }
    }

    // checks coordinates directly against interactive boxes so quick clicks in the top strip never read stale hover
    pub fn over_interactive_at(&self, x: f32, y: f32) -> bool {
        self.hits.iter().rev().any(|h| h.scroll.is_none() && !h.passive && h.rect.contains(x, y))
    }

    // checks whether coordinates sit over any of the given chrome controls
    pub fn over_any_of(&self, x: f32, y: f32, ids: &[Id]) -> bool {
        self.hits.iter().rev().any(|h| h.scroll.is_none() && ids.contains(&h.id) && h.rect.contains(x, y))
    }

    // where a box with this id was drawn last frame, whole and unclipped
    pub fn rect(&self, id: Id) -> Option<Rect> {
        self.hits.iter().rev().find(|h| h.id == id).map(|h| h.full)
    }

    // whether the pointer sits anywhere inside this box's visible rect, even over its children
    pub fn pointer_in(&self, id: Id) -> bool {
        let Some((x, y)) = self.input.pointer else { return false };
        self.hits.iter().rev().find(|h| h.id == id).is_some_and(|h| h.rect.contains(x, y))
    }

    // how far a scroll view has scrolled so far
    pub fn scroll_offset(&self, id: Id) -> f32 {
        self.scrolls.get(&id).map_or(0.0, |s| s.offset)
    }

    // how far a scroll view can scroll past zero
    pub fn scroll_max(&self, id: Id) -> f32 {
        self.scrolls.get(&id).map_or(0.0, |s| s.max)
    }

    // moves a scroll view's target by delta and lets it glide there, like the wheel does
    pub fn nudge_scroll(&mut self, id: Id, delta: f32) {
        if let Some(s) = self.scrolls.get_mut(&id) {
            let next = (s.target + delta).clamp(0.0, s.max);
            if (next - s.offset).abs() > 0.05 {
                self.moving = true;
            }
            s.target = next;
        }
    }

    // whether someone moved this scroll view themselves in the last few seconds
    pub fn scrolled_recently(&self, id: Id, seconds: f32) -> bool {
        self.wheeled.get(&id).is_some_and(|t| self.time - t < seconds)
    }

    // jumps a scroll view straight to y (clamped once its content is known), for snapshots and restoring a page
    pub fn scroll_to(&mut self, id: Id, y: f32) {
        let s = self.scrolls.entry(id).or_default();
        s.target = y.clamp(0.0, s.max);
        s.offset = s.target;
    }

    pub fn anim(&mut self, id: Id, target: f32, duration: f32, curve: Curve) -> f32 {
        let (value, moving) = self.anims.get_stepped(id, target, duration, curve, self.time, self.dt);
        self.moving |= moving;
        value
    }

    // 0 to 1 and back as on flips, on the ios curve
    pub fn flag(&mut self, id: Id, on: bool, duration: f32) -> f32 {
        self.anim(id, if on { 1.0 } else { 0.0 }, duration, Curve::Ios)
    }

    // smooth active-state fade synced with droplet travel time, respecting the animations setting
    pub fn active_t(&mut self, id: Id, on: bool) -> f32 {
        self.flag(sub(id, 30), on, if self.animations { 0.26 } else { 0.0 })
    }

    // scroll views drawn until this is cleared get room to scroll their end above whatever floats below y
    pub fn set_floating_foot(&mut self, y: Option<f32>) {
        self.engine.foot = y;
    }

    pub fn render(&mut self, scene: &mut Scene, text: &mut TextSystem, root: El<'_>, rect: Rect) {
        let mut painter = Painter { scene, text, icons: &self.icons };
        self.engine.run(root, rect, &mut painter, &mut self.next_hits, &mut self.scrolls);
    }

    // true while something is still moving and needs another frame
    pub fn end(&mut self) -> bool {
        std::mem::swap(&mut self.hits, &mut self.next_hits);
        self.next_hits.clear();
        self.input.end_frame();
        self.anims.end_frame();
        if self.frame_id.is_multiple_of(120) || self.memory.len() > 256 {
            let now = self.frame_id;
            self.memory.retain(|_, (seen, _)| now.wrapping_sub(*seen) <= 120);
        }
        if self.wheeled.len() > 64 {
            let now = self.time;
            self.wheeled.retain(|_, at| now - *at < 60.0);
        }
        if self.scrolls.len() > 64 {
            self.scrolls.retain(|_, s| s.offset > 0.0 || s.target > 0.0);
        }
        self.moving || self.drifting
    }

    // drops transient ui state and layout slabs while hidden without losing scroll positions
    pub fn trim_background(&mut self) {
        self.hits.clear();
        self.hits.shrink_to_fit();
        self.next_hits.clear();
        self.next_hits.shrink_to_fit();
        self.memory.clear();
        self.memory.shrink_to_fit();
        self.wheeled.clear();
        self.wheeled.shrink_to_fit();
        self.anims.trim_background();
        self.engine.trim_background();
        self.icons.trim_background();
    }
}

fn clamp_to_boundary(value: &str, idx: usize) -> usize {
    let mut i = idx.min(value.len());
    while i > 0 && !value.is_char_boundary(i) {
        i -= 1;
    }
    i
}

fn selection_range(value: &str, cursor: usize, anchor: Option<usize>) -> Option<Range<usize>> {
    let a = clamp_to_boundary(value, anchor?);
    let c = clamp_to_boundary(value, cursor);
    (a != c).then(|| a.min(c)..a.max(c))
}

fn select_all_range(value: &str) -> Option<Range<usize>> {
    (!value.is_empty()).then_some(0..value.len())
}

// maps a local horizontal x offset onto the closest utf-8 char boundary using precomputed midpoint thresholds
pub(crate) fn cursor_from_x(stops: &[(usize, f32)], x: f32) -> usize {
    let Some(&(first_b, _)) = stops.first() else { return 0 };
    if x <= stops[0].1 {
        return first_b;
    }
    for pair in stops.windows(2) {
        let (b0, x0) = pair[0];
        let (b1, x1) = pair[1];
        if x < x1 {
            let mid = (x0 + x1) * 0.5;
            return if x < mid { b0 } else { b1 };
        }
    }
    stops.last().map_or(first_b, |(b, _)| *b)
}

pub(crate) fn x_for_cursor(stops: &[(usize, f32)], cursor: usize) -> f32 {
    if stops.is_empty() {
        return 0.0;
    }
    for &(b, x) in stops {
        if b == cursor {
            return x;
        }
        if b > cursor {
            return x;
        }
    }
    stops.last().map_or(0.0, |(_, x)| *x)
}

fn prev_grapheme(value: &str, cursor: usize) -> usize {
    let end = clamp_to_boundary(value, cursor);
    let mut iter = value[..end].char_indices().rev();
    let Some((mut start, ch)) = iter.next() else { return 0 };
    if is_combining_mark(ch) {
        for (i, c) in iter {
            start = i;
            if !is_combining_mark(c) {
                break;
            }
        }
    }
    start
}

fn next_grapheme(value: &str, cursor: usize) -> usize {
    let start = clamp_to_boundary(value, cursor);
    let mut iter = value[start..].char_indices();
    let Some((_, first)) = iter.next() else { return value.len() };
    let mut end = start + first.len_utf8();
    for (rel, c) in iter {
        if !is_combining_mark(c) {
            break;
        }
        end = start + rel + c.len_utf8();
    }
    end
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || is_combining_mark(c)
}

fn prev_word(value: &str, cursor: usize) -> usize {
    let end = clamp_to_boundary(value, cursor);
    let mut iter = value[..end].char_indices().rev().peekable();
    while let Some(&(_, c)) = iter.peek() {
        if is_word_char(c) {
            break;
        }
        iter.next();
    }
    let mut pos = end;
    for (i, c) in iter {
        if !is_word_char(c) {
            break;
        }
        pos = i;
    }
    pos
}

fn next_word(value: &str, cursor: usize) -> usize {
    let start = clamp_to_boundary(value, cursor);
    let mut iter = value[start..].char_indices().peekable();
    while let Some(&(_, c)) = iter.peek() {
        if is_word_char(c) {
            break;
        }
        iter.next();
    }
    for (rel, c) in iter {
        if !is_word_char(c) {
            return start + rel;
        }
    }
    value.len()
}

fn apply_text_edit(
    value: &str,
    range: Range<usize>,
    inserted: &str,
    max_len: usize,
    digits_only: bool,
) -> (String, usize) {
    let start = clamp_to_boundary(value, range.start.min(range.end));
    let end = clamp_to_boundary(value, range.start.max(range.end));
    let prefix = &value[..start];
    let suffix = &value[end..];
    let available = max_len.saturating_sub(prefix.chars().count() + suffix.chars().count());
    let insertion: String = inserted
        .chars()
        .filter(|ch| !ch.is_control() && (!digits_only || ch.is_ascii_digit()))
        .take(available)
        .collect();
    let next_cursor = prefix.len() + insertion.len();
    (format!("{prefix}{insertion}{suffix}"), next_cursor)
}

fn apply_move(cursor: &mut usize, anchor: &mut Option<usize>, target: usize, extend: bool) {
    if extend {
        if anchor.is_none() {
            *anchor = Some(*cursor);
        }
        *cursor = target;
        if *anchor == Some(*cursor) {
            *anchor = None;
        }
    } else {
        *cursor = target;
        *anchor = None;
    }
}

fn apply_text_ops(
    value: &mut String,
    cursor: &mut usize,
    anchor: &mut Option<usize>,
    ops: &[TextOp],
    max_len: usize,
    digits_only: bool,
) -> bool {
    let mut changed = false;
    for op in ops {
        *cursor = clamp_to_boundary(value, *cursor);
        *anchor = anchor.map(|a| clamp_to_boundary(value, a));
        let sel = selection_range(value, *cursor, *anchor);
        match op {
            TextOp::MoveLeft { word, extend } => {
                if !extend {
                    if let Some(r) = sel {
                        *cursor = r.start;
                        *anchor = None;
                        continue;
                    }
                }
                let target = if *word { prev_word(value, *cursor) } else { prev_grapheme(value, *cursor) };
                apply_move(cursor, anchor, target, *extend);
            }
            TextOp::MoveRight { word, extend } => {
                if !extend {
                    if let Some(r) = sel {
                        *cursor = r.end;
                        *anchor = None;
                        continue;
                    }
                }
                let target = if *word { next_word(value, *cursor) } else { next_grapheme(value, *cursor) };
                apply_move(cursor, anchor, target, *extend);
            }
            TextOp::MoveHome { extend } => {
                apply_move(cursor, anchor, 0, *extend);
            }
            TextOp::MoveEnd { extend } => {
                let end = value.len();
                apply_move(cursor, anchor, end, *extend);
            }
            TextOp::Backspace { word } => {
                let range = sel.unwrap_or_else(|| {
                    let start = if *word { prev_word(value, *cursor) } else { prev_grapheme(value, *cursor) };
                    start..*cursor
                });
                let (edited, next_cursor) = apply_text_edit(value, range, "", max_len.max(value.len()), false);
                if edited != *value {
                    *value = edited;
                    changed = true;
                }
                *cursor = next_cursor;
                *anchor = None;
            }
            TextOp::Delete { word } => {
                let range = sel.unwrap_or_else(|| {
                    let end = if *word { next_word(value, *cursor) } else { next_grapheme(value, *cursor) };
                    *cursor..end
                });
                let (edited, next_cursor) = apply_text_edit(value, range, "", max_len.max(value.len()), false);
                if edited != *value {
                    *value = edited;
                    changed = true;
                }
                *cursor = next_cursor;
                *anchor = None;
            }
            TextOp::Insert(text) => {
                let range = sel.unwrap_or(*cursor..*cursor);
                let (edited, next_cursor) = apply_text_edit(value, range, text, max_len, digits_only);
                if edited != *value {
                    *value = edited;
                    changed = true;
                }
                *cursor = next_cursor;
                *anchor = None;
            }
        }
    }
    changed
}

#[cfg(test)]
fn backspaced_text(value: &str, selected: Option<Range<usize>>) -> String {
    let range = selected.unwrap_or_else(|| prev_grapheme(value, value.len())..value.len());
    apply_text_edit(value, range, "", usize::MAX, false).0
}

#[cfg(test)]
mod tests {
    #[test]
    fn dragging_the_thumb_maps_its_travel_onto_the_scroll() {
        // a 400 tall track with a 100 tall thumb leaves 300 to travel, over 1000 of scroll
        let s = Scroll { max: 1000.0, bar_top: 50.0, bar_len: 400.0, thumb: 100.0, ..Scroll::default() };
        assert_eq!(super::offset_for_thumb(&s, 50.0, 0.0), 0.0);
        assert_eq!(super::offset_for_thumb(&s, 200.0, 0.0), 500.0);
        assert_eq!(super::offset_for_thumb(&s, 350.0, 0.0), 1000.0);
        // grabbed 40 down the thumb, the thumb's top is 40 above the pointer
        assert_eq!(super::offset_for_thumb(&s, 240.0, 40.0), 500.0);
        // past either end it stops there
        assert_eq!(super::offset_for_thumb(&s, -100.0, 0.0), 0.0);
        assert_eq!(super::offset_for_thumb(&s, 9_000.0, 0.0), 1000.0);
        assert_ne!(super::scrollbar_id(7), 7);
    }

    use super::*;

    #[test]
    fn typing_replaces_selected_text() {
        assert_eq!(apply_text_edit("hello", 1..4, "i", 80, false), ("hio".to_string(), 2));
    }

    #[test]
    fn empty_insertion_deletes_selected_text() {
        assert_eq!(apply_text_edit("hello", 1..4, "", 80, false), ("ho".to_string(), 1));
    }

    #[test]
    fn paste_replaces_selected_text() {
        assert_eq!(
            apply_text_edit("search", 0..6, "music", 80, false),
            ("music".to_string(), 5)
        );
    }

    #[test]
    fn selecting_all_empty_text_has_no_range() {
        assert_eq!(select_all_range(""), None);
    }

    #[test]
    fn selection_ranges_are_utf8_safe() {
        let value = "café 🎵";
        let selection = select_all_range(value).unwrap();
        assert_eq!(selection, 0..value.len());
        assert_eq!(apply_text_edit(value, selection, "曲", 80, false), ("曲".to_string(), "曲".len()));
    }

    #[test]
    fn smoothed_trackpad_swipes_still_trigger_back_and_mouse_wheels_do_not() {
        let mut ui = Ui::new();
        // mouse wheel alone sets smoothed wheel without swipe deltas
        ui.input.scrolled(-120.0, 0.0, false);
        ui.begin(0.1, 0.016);
        assert!(!ui.went_back());
        ui.end();

        // smoothed linux trackpad events keep unscaled swipe deltas for back navigation
        ui.input.swiped(-120.0, 0.0);
        ui.input.scrolled(-300.0, 0.0, false);
        ui.begin(0.2, 0.016);
        assert!(ui.went_back());
        ui.end();
    }

    #[test]
    fn drifting_wants_a_frame_but_not_the_full_rate() {
        let mut ui = Ui::new();
        ui.begin(0.0, 0.016);
        ui.keep_drifting();
        assert!(ui.end());
        assert!(!ui.needs_full_rate());
        ui.begin(0.016, 0.016);
        ui.keep_drifting();
        ui.keep_moving();
        assert!(ui.end());
        assert!(ui.needs_full_rate());
        ui.begin(0.032, 0.016);
        assert!(!ui.end());
    }

    #[test]
    fn nudge_scroll_clamps_and_marks_moving() {
        let mut ui = Ui::new();
        let me = id("test-shelf");
        ui.scrolls.insert(me, Scroll { offset: 0.0, target: 0.0, max: 300.0, ..Scroll::default() });
        assert_eq!(ui.scroll_max(me), 300.0);
        ui.moving = false;
        ui.nudge_scroll(me, 500.0);
        assert_eq!(ui.scrolls[&me].target, 300.0);
        assert!(ui.moving);
        ui.nudge_scroll(me, -999.0);
        assert_eq!(ui.scrolls[&me].target, 0.0);
    }

    #[test]
    fn a_press_on_something_floating_over_a_card_never_picks_the_card_up() {
        let (card, more, bar, seek) = (id("card"), id("card-more"), id("bar"), id("seek"));
        let mut ui = Ui::new();
        let mut scene = Scene::new();
        let mut text = TextSystem::new();
        ui.register_playlist_drag(card, "PL1", "W/N Radio", None, false);
        // a card with a button inside, and a player bar painted afterwards over the card's lower half
        let page = div().child(div().id(card).size(200.0, 200.0).child(div().id(more).size(30.0, 30.0)));
        ui.render(&mut scene, &mut text, page, Rect::new(0.0, 0.0, 200.0, 200.0));
        let player = div().id(bar).child(div().id(seek).size(200.0, 20.0));
        ui.render(&mut scene, &mut text, player, Rect::new(0.0, 100.0, 200.0, 100.0));
        ui.end();

        let mut picked = |x: f32, y: f32| {
            ui.input.pointer = Some((x, y));
            // the item list swaps every frame, so it's told again like a page does
            ui.register_playlist_drag(card, "PL1", "W/N Radio", None, false);
            ui.begin(0.0, 0.016);
            assert!(ui.pointer_in(card));
            ui.drag_item_under_pointer().map(|(id, _)| id)
        };
        assert_eq!(picked(100.0, 60.0), Some(card));
        assert_eq!(picked(10.0, 10.0), Some(card), "a button inside the card still drags it");
        assert_eq!(picked(100.0, 110.0), None, "the seek line covers the card");
        assert_eq!(picked(100.0, 160.0), None, "so does the empty part of the bar");
    }

    #[test]
    fn interleaved_text_ops_preserve_vietnamese_ime_order() {
        let mut value = String::new();
        let mut cursor = 0;
        let mut anchor = None;
        let ops = vec![
            TextOp::Insert("vie".into()),
            TextOp::Backspace { word: false },
            TextOp::Insert("êt".into()),
            TextOp::Backspace { word: false },
            TextOp::Backspace { word: false },
            TextOp::Insert("ệt".into()),
        ];
        assert!(apply_text_ops(&mut value, &mut cursor, &mut anchor, &ops, 80, false));
        assert_eq!(value, "việt");
        assert_eq!(cursor, value.len());
    }

    #[test]
    fn backspaced_text_removes_nfd_combining_marks_together() {
        let nfd = "vi\u{0065}\u{0302}\u{0323}";
        assert_eq!(backspaced_text(nfd, None), "vi");
        assert_eq!(backspaced_text("tiếng", None), "tiến");
    }

    #[test]
    fn selection_insert_then_backspace_in_same_frame() {
        let mut value = "hello".to_string();
        let mut cursor = 5;
        let mut anchor = Some(0);
        let ops = vec![TextOp::Insert("ab".into()), TextOp::Backspace { word: false }];
        assert!(apply_text_ops(&mut value, &mut cursor, &mut anchor, &ops, 80, false));
        assert_eq!(value, "a");
        assert_eq!(cursor, 1);
        assert!(anchor.is_none());
    }

    #[test]
    fn middle_cursor_navigation_delete_word_and_selection_edits() {
        let mut value = "em nói đau".to_string();
        let mut cursor = value.len();
        let mut anchor = None;

        // move left by word then delete previous word ("nói")
        apply_text_ops(
            &mut value,
            &mut cursor,
            &mut anchor,
            &[TextOp::MoveLeft { word: true, extend: false }, TextOp::Backspace { word: true }],
            80,
            false,
        );
        assert_eq!(value, "em đau");

        // move home, forward one word, insert Vietnamese word in the middle
        apply_text_ops(
            &mut value,
            &mut cursor,
            &mut anchor,
            &[
                TextOp::MoveHome { extend: false },
                TextOp::MoveRight { word: true, extend: false },
                TextOp::Insert(" rất".into()),
            ],
            80,
            false,
        );
        assert_eq!(value, "em rất đau");

        // forward delete removes the next space, then shift+end selects tail and replaces it
        apply_text_ops(
            &mut value,
            &mut cursor,
            &mut anchor,
            &[
                TextOp::Delete { word: false },
                TextOp::MoveEnd { extend: true },
                TextOp::Insert(" vui".into()),
            ],
            80,
            false,
        );
        assert_eq!(value, "em rất vui");

        // IME interleaved backspace + insert in the middle of the string
        apply_text_ops(
            &mut value,
            &mut cursor,
            &mut anchor,
            &[
                TextOp::MoveLeft { word: true, extend: false },
                TextOp::MoveLeft { word: false, extend: false },
                TextOp::Backspace { word: false },
                TextOp::Insert("ất".into()),
            ],
            80,
            false,
        );
        assert_eq!(value, "em rấất vui");

        // midpoint hit testing
        let stops = vec![(0, 0.0), (1, 10.0), (2, 20.0), (3, 30.0)];
        assert_eq!(cursor_from_x(&stops, -5.0), 0);
        assert_eq!(cursor_from_x(&stops, 4.9), 0);
        assert_eq!(cursor_from_x(&stops, 5.1), 1);
        assert_eq!(cursor_from_x(&stops, 24.0), 2);
        assert_eq!(cursor_from_x(&stops, 26.0), 3);
        assert_eq!(cursor_from_x(&stops, 99.0), 3);
    }
}
