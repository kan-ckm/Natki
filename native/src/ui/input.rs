// what the pointer did since the last frame, fed in from the window's events

// an ordered keyboard edit event inside a text field, keeping interleaved backspaces and inserts intact for Vietnamese IMEs
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextOp {
    Insert(String),
    Backspace { word: bool },
    Delete { word: bool },
    MoveLeft { word: bool, extend: bool },
    MoveRight { word: bool, extend: bool },
    MoveHome { extend: bool },
    MoveEnd { extend: bool },
}

#[derive(Default, Debug)]
pub struct Input {
    // where the pointer is in scene units, none while it's outside the window
    pub pointer: Option<(f32, f32)>,
    pub pointer_outside: bool,
    pub focus_lost: bool,
    pub cmd: bool,
    pub shift: bool,
    pub down: bool,
    // a finger is on the glass, even while it scrolls rather than presses
    pub touching: bool,
    // went down or came up since the last frame, and both at once is a quick click between frames
    pub pressed: bool,
    pub released: bool,
    // scene units to scroll right and down by, pixel for trackpads (one to one) and wheel for mice (smoothed)
    pub wheel_x: f32,
    pub wheel: f32,
    pub scroll_x_direct: f32,
    pub scroll_direct: f32,
    // unscaled pixel deltas from a trackpad, so swipe-back only reads gestures and keeps its physical travel
    pub swipe_x: f32,
    pub swipe_y: f32,
    // a right click (or a two-finger click, or ctrl-click on a mac) since the last frame, for menus
    pub secondary: bool,
    // the mouse's own back button since the last frame
    pub back: bool,
    // keyboard input since the last frame, used when a text field has focus
    pub text_ops: Vec<TextOp>,
    // active IME composition text (persists across frames until Commit, Disabled, empty Preedit, or blur)
    pub preedit: String,
    pub enter: bool,
    pub escape: bool,
    pub paste: bool,
    pub select_all: bool,
    pub copy: bool,
    pub cut: bool,
}

impl Input {
    pub fn moved(&mut self, x: f32, y: f32) {
        self.pointer = Some((x, y));
    }

    pub fn left(&mut self) {
        self.pointer = None;
        self.pointer_outside = true;
    }

    pub fn button(&mut self, down: bool) {
        if down && !self.down {
            self.pressed = true;
        }
        if !down && self.down {
            self.released = true;
        }
        self.down = down;
        if !down {
            self.pointer_outside = false;
        }
    }

    pub fn scrolled(&mut self, dx: f32, dy: f32, direct: bool) {
        if direct {
            self.scroll_x_direct += dx;
            self.scroll_direct += dy;
        } else {
            self.wheel_x += dx;
            self.wheel += dy;
        }
    }

    pub fn swiped(&mut self, dx: f32, dy: f32) {
        self.swipe_x += dx;
        self.swipe_y += dy;
    }

    // combined horizontal scroll delta this frame, for gestures like turning the hero
    pub fn raw_scroll_x(&self) -> f32 {
        self.scroll_x_direct + self.wheel_x
    }

    pub fn push_text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        if let Some(TextOp::Insert(buf)) = self.text_ops.last_mut() {
            buf.push_str(text);
        } else {
            self.text_ops.push(TextOp::Insert(text.to_string()));
        }
    }

    pub fn push_backspace(&mut self) {
        self.text_ops.push(TextOp::Backspace { word: false });
    }

    pub fn push_op(&mut self, op: TextOp) {
        self.text_ops.push(op);
    }

    pub fn has_preedit(&self) -> bool {
        !self.preedit.is_empty()
    }

    pub fn raw_scroll_y(&self) -> f32 {
        self.scroll_direct + self.wheel
    }

    pub(crate) fn end_frame(&mut self) {
        self.secondary = false;
        self.back = false;
        self.pressed = false;
        self.released = false;
        self.wheel_x = 0.0;
        self.wheel = 0.0;
        self.scroll_x_direct = 0.0;
        self.scroll_direct = 0.0;
        self.swipe_x = 0.0;
        self.swipe_y = 0.0;
        self.text_ops.clear();
        self.enter = false;
        self.escape = false;
        self.paste = false;
        self.select_all = false;
        self.copy = false;
        self.cut = false;
        self.focus_lost = false;
    }
}
