// the element tree a frame is described in, laid out with taffy (real css flexbox) and painted into the scene

use super::icons::Icons;
use super::{scrollbar_id, Axis, Hit, Id, Scroll};
use crate::gfx::{Backdrop, Color, Fill, ImageId, Layer, Rect, Scene, TextStyle, TextSystem};
use std::borrow::Cow;
use std::collections::HashMap;
use taffy::prelude::*;
use taffy::{compute_leaf_layout, Overflow, Point};

// what painting code is handed, the scene, the text system and the icons
pub struct Painter<'p> {
    pub scene: &'p mut Scene,
    pub text: &'p mut TextSystem,
    pub icons: &'p Icons,
}

type PaintFn<'a> = Box<dyn FnOnce(&mut Painter<'_>, Rect) + 'a>;
type TextPaintFn<'a> = Box<dyn FnOnce(&mut Painter<'_>, Rect, &TextStyle) + 'a>;

enum Content<'a> {
    None,
    Text(Cow<'a, str>, TextStyle),
    Icon(&'static str, Color),
    Image(ImageId),
    Paint(PaintFn<'a>),
    // text laid out and measured like any other, then drawn by its own code (the lyrics, a glyph at a time)
    TextPaint(Cow<'a, str>, TextStyle, TextPaintFn<'a>),
}

#[derive(Clone, Copy)]
struct Look {
    fill: Option<Fill>,
    vertical: Option<(Color, Color)>,
    radius: f32,
    stroke: Option<(f32, Color)>,
    glass: Option<(f32, f32, f32)>,
    shadow: Option<(f32, f32, Color)>,
    opacity: f32,
    scale: f32,
    pivot: (f32, f32),
    offset: (f32, f32),
    clip: bool,
}

impl Default for Look {
    fn default() -> Self {
        Self { fill: None, vertical: None, radius: 0.0, stroke: None, glass: None, shadow: None, opacity: 1.0, scale: 1.0, pivot: (0.5, 0.5), offset: (0.0, 0.0), clip: false }
    }
}

// one box with its flexbox style, how it looks, what's inside, and whether it can be hovered, clicked or scrolled
pub struct El<'a> {
    style: Style,
    look: Look,
    content: Content<'a>,
    children: Vec<El<'a>>,
    id: Option<Id>,
    passive: bool,
    scroll: Option<(Id, Axis)>,
    // a vertical scroll view shows a scrollbar unless it scrolls itself or has no room for one
    scrollbar: bool,
    // room kept clear above and below the scrollbar, for a page whose top band is covered by a fade or a header
    bar_clear: (f32, f32),
    layer: Option<Layer>,
}

// every box is relatively positioned, so an absolute child sits against its own parent
pub fn div<'a>() -> El<'a> {
    let style = Style { position: Position::Relative, ..Style::default() };
    El { style, look: Look::default(), content: Content::None, children: Vec::new(), id: None, passive: false, scroll: None, scrollbar: true, bar_clear: (0.0, 0.0), layer: None }
}

// a row with its children centred across it, the way nearly every row is set up
pub fn row<'a>() -> El<'a> {
    div().flex_row().align_center()
}

pub fn col<'a>() -> El<'a> {
    div().flex_col()
}

// what text() takes: a &'static str is the app's own copy and reads in the app's language, owned or borrowed text (titles, lyrics, typing) shows as it is
pub trait IntoText<'a> {
    fn into_text(self) -> Cow<'a, str>;
}

impl<'a> IntoText<'a> for &'static str {
    fn into_text(self) -> Cow<'a, str> {
        Cow::Borrowed(crate::i18n::tr_str(self))
    }
}

impl<'a> IntoText<'a> for String {
    fn into_text(self) -> Cow<'a, str> {
        Cow::Owned(self)
    }
}

impl<'a> IntoText<'a> for &'a String {
    fn into_text(self) -> Cow<'a, str> {
        Cow::Borrowed(self)
    }
}

impl<'a> IntoText<'a> for Cow<'a, str> {
    fn into_text(self) -> Cow<'a, str> {
        self
    }
}

// wraps to its box like css text, and style.lines(1) keeps it on one line ending in an ellipsis instead
pub fn text<'a>(s: impl IntoText<'a>, style: TextStyle) -> El<'a> {
    El { content: Content::Text(s.into_text(), style), ..div() }
}

pub fn icon<'a>(name: &'static str, size: f32, color: Color) -> El<'a> {
    El { content: Content::Icon(name, color), ..div() }.size(size, size).no_shrink()
}

pub fn image<'a>(id: ImageId) -> El<'a> {
    El { content: Content::Image(id), ..div() }.no_shrink()
}

// content shown as it is, never looked up for a translation: titles, names, lyrics
pub fn text_raw<'a>(s: impl Into<Cow<'a, str>>, style: TextStyle) -> El<'a> {
    El { content: Content::Text(s.into(), style), ..div() }
}

// a box painted by hand, for the things flexbox can't describe (blur layers, shaders, glows)
pub fn paint<'a>(f: impl FnOnce(&mut Painter<'_>, Rect) + 'a) -> El<'a> {
    El { content: Content::Paint(Box::new(f)), ..div() }
}

// text that wraps and sizes like text(), but f draws it, handed the box and the style with the width it was wrapped at
pub fn text_paint<'a>(s: impl Into<Cow<'a, str>>, style: TextStyle, f: impl FnOnce(&mut Painter<'_>, Rect, &TextStyle) + 'a) -> El<'a> {
    El { content: Content::TextPaint(s.into(), style, Box::new(f)), ..div() }
}

impl<'a> El<'a> {
    pub fn w(mut self, w: f32) -> Self {
        self.style.size.width = length(w);
        self
    }

    pub fn h(mut self, h: f32) -> Self {
        self.style.size.height = length(h);
        self
    }

    pub fn size(self, w: f32, h: f32) -> Self {
        self.w(w).h(h)
    }

    // a fraction of the parent's width, like a css width of 40%
    pub fn w_pct(mut self, fraction: f32) -> Self {
        self.style.size.width = percent(fraction);
        self
    }

    pub fn w_full(mut self) -> Self {
        self.style.size.width = percent(1.0);
        self
    }

    pub fn h_full(mut self) -> Self {
        self.style.size.height = percent(1.0);
        self
    }

    pub fn min_w(mut self, w: f32) -> Self {
        self.style.min_size.width = length(w);
        self
    }

    pub fn max_w(mut self, w: f32) -> Self {
        self.style.max_size.width = length(w);
        self
    }

    pub fn min_h(mut self, h: f32) -> Self {
        self.style.min_size.height = length(h);
        self
    }

    pub fn max_h(mut self, h: f32) -> Self {
        self.style.max_size.height = length(h);
        self
    }

    pub fn grow(mut self, g: f32) -> Self {
        self.style.flex_grow = g;
        self
    }

    pub fn no_shrink(mut self) -> Self {
        self.style.flex_shrink = 0.0;
        self
    }

    pub fn p(self, all: f32) -> Self {
        self.pad(all, all, all, all)
    }

    pub fn px(mut self, x: f32) -> Self {
        self.style.padding.left = length(x);
        self.style.padding.right = length(x);
        self
    }

    pub fn py(mut self, y: f32) -> Self {
        self.style.padding.top = length(y);
        self.style.padding.bottom = length(y);
        self
    }

    // css order, top, right, bottom, left
    pub fn pad(mut self, top: f32, right: f32, bottom: f32, left: f32) -> Self {
        self.style.padding = taffy::Rect { top: length(top), right: length(right), bottom: length(bottom), left: length(left) };
        self
    }

    pub fn margin(mut self, top: f32, right: f32, bottom: f32, left: f32) -> Self {
        self.style.margin = taffy::Rect { top: length(top), right: length(right), bottom: length(bottom), left: length(left) };
        self
    }

    pub fn gap(mut self, g: f32) -> Self {
        self.style.gap = Size { width: length(g), height: length(g) };
        self
    }

    pub fn flex_row(mut self) -> Self {
        self.style.flex_direction = FlexDirection::Row;
        self
    }

    pub fn flex_col(mut self) -> Self {
        self.style.flex_direction = FlexDirection::Column;
        self
    }

    pub fn wrap(mut self) -> Self {
        self.style.flex_wrap = FlexWrap::Wrap;
        self
    }

    pub fn align_center(mut self) -> Self {
        self.style.align_items = AlignItems::CENTER;
        self
    }

    pub fn align_start(mut self) -> Self {
        self.style.align_items = AlignItems::FLEX_START;
        self
    }

    pub fn justify_center(mut self) -> Self {
        self.style.justify_content = JustifyContent::CENTER;
        self
    }

    pub fn justify_end(mut self) -> Self {
        self.style.justify_content = JustifyContent::FLEX_END;
        self
    }

    pub fn align_end(mut self) -> Self {
        self.style.align_items = AlignItems::FLEX_END;
        self
    }

    pub fn justify_between(mut self) -> Self {
        self.style.justify_content = JustifyContent::SPACE_BETWEEN;
        self
    }

    // keeps its own width in a column instead of stretching across it, like css fit-content
    pub fn self_start(mut self) -> Self {
        self.style.align_self = Some(AlignSelf::FLEX_START);
        self
    }

    pub fn center(self) -> Self {
        self.align_center().justify_center()
    }

    // taken out of the flow and placed against its parent's edges like css absolute, and none leaves that edge free
    pub fn absolute(mut self, top: Option<f32>, right: Option<f32>, bottom: Option<f32>, left: Option<f32>) -> Self {
        let edge = |v: Option<f32>| v.map(length).unwrap_or(auto());
        self.style.position = Position::Absolute;
        self.style.inset = taffy::Rect { top: edge(top), right: edge(right), bottom: edge(bottom), left: edge(left) };
        self
    }

    pub fn bg(mut self, fill: impl Into<Fill>) -> Self {
        self.look.fill = Some(fill.into());
        self
    }

    // a top-to-bottom gradient across this box, wherever it ends up
    pub fn bg_vertical(mut self, top: Color, bottom: Color) -> Self {
        self.look.vertical = Some((top, bottom));
        self
    }

    pub fn radius(mut self, r: f32) -> Self {
        self.look.radius = r;
        self
    }

    pub fn stroke(mut self, width: f32, color: Color) -> Self {
        self.look.stroke = Some((width, color));
        self
    }

    // glass, what's behind blurred by radius and saturated, under this box's own fill
    pub fn glass(mut self, blur: f32, saturation: f32) -> Self {
        self.look.glass = Some((blur, saturation, 0.0));
        self
    }

    // tier-2 liquid glass with curved-edge optical refraction, subtle chromatic rim, and top Fresnel lip
    pub fn refractive_glass(mut self, blur: f32, saturation: f32, refract: f32) -> Self {
        self.look.glass = Some((blur, saturation, refract.max(0.0)));
        self
    }

    // a css box-shadow with no spread, a soft copy of the shape moved dy down and blurred wide
    pub fn shadow(mut self, dy: f32, blur: f32, color: Color) -> Self {
        self.look.shadow = Some((dy, blur, color));
        self
    }

    pub fn opacity(mut self, o: f32) -> Self {
        self.look.opacity = o;
        self
    }

    // a css transform, scaled about its pivot (centre by default) and moved after layout so nothing around it shifts
    pub fn scale(mut self, s: f32) -> Self {
        self.look.scale = s;
        self
    }

    // where scale anchors inside the box (0..1 on each axis, matching compose transformorigin)
    pub fn pivot(mut self, x: f32, y: f32) -> Self {
        self.look.pivot = (x, y);
        self
    }

    pub fn offset(mut self, dx: f32, dy: f32) -> Self {
        self.look.offset = (dx, dy);
        self
    }

    pub fn clip(mut self) -> Self {
        self.look.clip = true;
        self
    }

    // draws this box and everything in it into its own layer first (blur, glow, an agsl effect), and the layer's bounds become the box
    pub fn layer(mut self, layer: Layer) -> Self {
        self.layer = Some(layer);
        self
    }

    pub fn id(mut self, id: Id) -> Self {
        self.id = Some(id);
        self.passive = false;
        self
    }

    // tracks pointer bounds without capturing clicks or blocking window dragging
    pub fn sensor(mut self, id: Id) -> Self {
        self.id = Some(id);
        self.passive = true;
        self
    }

    // scrolls its children up and down, the wheel landing on whichever scroll view is under the pointer
    pub fn scroll_y(mut self, id: Id) -> Self {
        self.scroll = Some((id, Axis::Y));
        self.style.overflow = Point { x: Overflow::Hidden, y: Overflow::Scroll };
        self.style.scrollbar_width = 0.0;
        self.look.clip = true;
        self
    }

    // keeps a vertical scroll view's scrollbar hidden, for lyrics that follow the song and the narrow rail
    pub fn no_scrollbar(mut self) -> Self {
        self.scrollbar = false;
        self
    }

    // scrolls its children sideways like a shelf row, moved by trackpad swipes or shift with the wheel
    pub fn scroll_x(mut self, id: Id) -> Self {
        self.scroll = Some((id, Axis::X));
        self.style.overflow = Point { x: Overflow::Scroll, y: Overflow::Hidden };
        self.style.scrollbar_width = 0.0;
        self.look.clip = true;
        self
    }

    pub fn child(mut self, el: El<'a>) -> Self {
        self.children.push(el);
        self
    }

    pub fn child_if(self, on: bool, el: impl FnOnce() -> El<'a>) -> Self {
        if on {
            self.child(el())
        } else {
            self
        }
    }

    pub fn child_opt(self, el: Option<El<'a>>) -> Self {
        match el {
            Some(el) => self.child(el),
            None => self,
        }
    }

    pub fn children(mut self, els: impl IntoIterator<Item = El<'a>>) -> Self {
        self.children.extend(els);
        self
    }
}

// what the pointer can land on and scroll, filled in while the frame is painted
struct Reach<'s> {
    hits: &'s mut Vec<Hit>,
    scrolls: &'s mut HashMap<Id, Scroll>,
}

pub(crate) struct Engine {
    tree: TaffyTree<usize>,
    // where the phone's floating mini player and tabs begin, so a scroll view running under them can scroll its end clear
    pub foot: Option<f32>,
}

impl Default for Engine {
    // layout stays fractional like css, since rounded boxes made text paint at a width a hair off the one it was wrapped at
    fn default() -> Self {
        let mut tree = TaffyTree::new();
        tree.disable_rounding();
        Self { tree, foot: None }
    }
}

impl Engine {
    // replaces the taffy tree while hidden so its internal slabs go back to the allocator
    pub fn trim_background(&mut self) {
        let mut tree = TaffyTree::new();
        tree.disable_rounding();
        self.tree = tree;
    }

    // lays root out to fill rect and paints it, recording what can be hovered, clicked and scrolled
    pub fn run(&mut self, mut root: El<'_>, rect: Rect, p: &mut Painter<'_>, hits: &mut Vec<Hit>, scrolls: &mut HashMap<Id, Scroll>) {
        self.tree.clear();
        root.style.size = Size { width: length(rect.w), height: length(rect.h) };
        let mut texts: Vec<(&str, &TextStyle)> = Vec::with_capacity(64);
        let Ok(node) = build(&mut self.tree, &root, &mut texts) else { return };
        let available = Size { width: AvailableSpace::Definite(rect.w), height: AvailableSpace::Definite(rect.h) };
        let text = &mut *p.text;
        // taffy hands every leaf to us, its own leaf layout applies the box's sizes and padding and only asks us how big the text is
        let measured = self.tree.compute_layout_with_measure(node, available, |input, _, context, style| {
            let content = |known: Size<Option<f32>>, space: Size<AvailableSpace>| match context.as_deref() {
                Some(&i) => measure_text(text, texts[i].0, texts[i].1, known, space),
                None => Size::ZERO,
            };
            compute_leaf_layout(input, style, |_, _| 0.0, content)
        });
        if measured.is_err() {
            return;
        }
        let everything = Rect::new(-1.0e6, -1.0e6, 2.0e6, 2.0e6);
        self.paint(root, node, (rect.x, rect.y), everything, p, &mut Reach { hits, scrolls });
    }

    // how far a scroll view can move, plus room for its end to clear the floating foot when it runs under it
    fn scroll_reach(&self, layout: &taffy::Layout, rect: Rect, axis: Axis) -> f32 {
        if axis == Axis::X {
            return layout.scroll_width();
        }
        let cover = self.foot.map_or(0.0, |y| rect.bottom() - y);
        if cover <= 0.0 || layout.scrollable_overflow_rect.is_reversed().y {
            return layout.scroll_height();
        }
        let reach = layout.scrollable_overflow_rect.bottom() - layout.size.height + layout.border.top + layout.border.bottom;
        (reach + cover).max(0.0)
    }

    fn paint(&self, el: El<'_>, node: NodeId, origin: (f32, f32), clip: Rect, p: &mut Painter<'_>, reach: &mut Reach<'_>) {
        let Ok(layout) = self.tree.layout(node) else { return };
        let rect = Rect::new(origin.0 + layout.location.x, origin.1 + layout.location.y, layout.size.width, layout.size.height);
        let look = el.look;
        let placed = rect.translate(look.offset.0, look.offset.1);
        let visible = placed.intersect(&clip);
        // generous margin for drop shadows, hover scales and layer blurs when deciding if this box is offscreen
        let margin = look.shadow.map_or(0.0, |(dy, blur, _)| dy.abs() + blur) + if look.scale > 1.0 { rect.w.max(rect.h) * (look.scale - 1.0) * 0.5 } else { 0.0 } + 8.0;
        let on_screen = !placed.outset(margin).intersect(&clip).is_empty();
        // fully transparent subtrees draw nothing and take no clicks
        if look.opacity <= super::UNSEEN {
            return;
        }
        // a clipped box completely outside the viewport hides its whole subtree, so offscreen shelves and cards cost almost nothing
        if look.clip && !on_screen && el.scroll.is_none() && el.id.is_none() {
            return;
        }
        if look.clip && !on_screen && el.scroll.is_some() {
            // keep scroll bounds fresh even if scrolled off, without painting any children inside
            if let Some((id, axis)) = el.scroll {
                let state = reach.scrolls.entry(id).or_default();
                state.max = self.scroll_reach(layout, rect, axis);
                state.target = state.target.min(state.max);
                state.offset = state.offset.min(state.max);
            }
            return;
        }

        let draw_self = on_screen && look.opacity > super::UNSEEN;
        let moved = draw_self && (look.scale != 1.0 || look.offset != (0.0, 0.0));
        if moved {
            p.scene.push_transform(look.scale, (rect.x + rect.w * look.pivot.0, rect.y + rect.h * look.pivot.1), look.offset);
        }
        if draw_self && look.opacity < 1.0 {
            p.scene.push_opacity(look.opacity);
        }
        let layered = draw_self && el.layer.is_some();
        if let (true, Some(mut layer)) = (draw_self, el.layer) {
            layer.bounds = rect;
            p.scene.push_layer(layer);
        }

        if draw_self {
            paint_look(p.scene, &look, rect);
            match el.content {
                Content::None => {}
                Content::Text(s, mut style) => {
                    // drawn at exactly the width it was wrapped at during layout, so it breaks in the same places
                    style.max_width = Some(rect.w + 0.01);
                    p.scene.text(p.text, &s, rect.x, rect.y, &style);
                }
                Content::Icon(name, color) => p.icons.draw(p.scene, p.text, name, rect, color),
                Content::Image(id) => p.scene.image(id, rect, look.radius, 1.0),
                Content::Paint(f) => f(p, rect),
                Content::TextPaint(_, mut style, f) => {
                    style.max_width = Some(rect.w + 0.01);
                    f(p, rect, &style);
                }
            }
        }

        let first_hit = reach.hits.len();
        if let Some(id) = el.id {
            reach.hits.push(Hit { id, rect: visible, full: placed, scroll: None, passive: el.passive, end: first_hit + 1 });
        }
        let mut child_origin = (rect.x, rect.y);
        if let Some((id, axis)) = el.scroll {
            let state = reach.scrolls.entry(id).or_default();
            state.max = self.scroll_reach(layout, rect, axis);
            state.target = state.target.min(state.max);
            state.offset = state.offset.min(state.max);
            match axis {
                Axis::Y => child_origin.1 -= state.offset,
                Axis::X => child_origin.0 -= state.offset,
            }
            let end = reach.hits.len() + 1;
            reach.hits.push(Hit { id, rect: visible, full: placed, scroll: Some(axis), passive: true, end });
        }
        let inner_clip = if look.clip { visible } else { clip };
        if !look.clip || !visible.is_empty() {
            if draw_self && look.clip {
                p.scene.push_clip(rect, look.radius);
            }
            for (i, child) in el.children.into_iter().enumerate() {
                if let Ok(child_node) = self.tree.child_at_index(node, i) {
                    self.paint(child, child_node, child_origin, inner_clip, p, reach);
                }
            }
            if draw_self && look.clip {
                p.scene.pop_clip();
            }
        }
        // a vertical scroll view that has somewhere to go shows a scrollbar along its right edge, on top of its content
        if let (true, Some((id, Axis::Y))) = (draw_self && el.scrollbar && !visible.is_empty(), el.scroll) {
            if let Some(state) = reach.scrolls.get_mut(&id) {
                paint_scrollbar(p, reach.hits, id, state, rect, visible, el.bar_clear);
            }
        }
        if el.id.is_some() {
            reach.hits[first_hit].end = reach.hits.len();
        }
        if layered {
            p.scene.pop_layer();
        }
        if draw_self && look.opacity < 1.0 {
            p.scene.pop_opacity();
        }
        if moved {
            p.scene.pop_transform();
        }
    }
}

// the bar's shape: a thin pill at rest that widens under the pointer, inset from the view's edge
const BAR_INSET: f32 = 4.0;
const BAR_REST: f32 = 3.0;
const BAR_WIDE: f32 = 6.0;
// the strip that takes the pointer, wider than the bar so it's easy to catch
const BAR_HIT: f32 = 14.0;
const THUMB_MIN: f32 = 32.0;

fn paint_scrollbar(p: &mut Painter<'_>, hits: &mut Vec<Hit>, id: Id, state: &mut Scroll, rect: Rect, visible: Rect, clear: (f32, f32)) {
    let top = rect.y + BAR_INSET + clear.0;
    let len = (rect.h - BAR_INSET * 2.0 - clear.0 - clear.1).max(0.0);
    if state.max < 1.0 || len < THUMB_MIN * 2.0 {
        state.bar_len = 0.0;
        return;
    }
    let thumb = (len * rect.h / (rect.h + state.max)).clamp(THUMB_MIN, len);
    let thumb_y = top + (len - thumb) * (state.offset / state.max).clamp(0.0, 1.0);
    state.bar_top = top;
    state.bar_len = len;
    state.thumb = thumb;

    let glow = state.glow.clamp(0.0, 1.0);
    let w = BAR_REST + (BAR_WIDE - BAR_REST) * glow;
    let right = rect.x + rect.w - BAR_INSET;
    // the track only shows once the bar is lit, the thumb always shows faintly so it's clear the page scrolls
    if glow > 0.01 {
        p.scene.fill(Rect::new(right - w, top, w, len), w * 0.5, crate::gfx::Color::WHITE.with_alpha(0.06 * glow));
    }
    p.scene.fill(Rect::new(right - w, thumb_y, w, thumb), w * 0.5, crate::gfx::Color::WHITE.with_alpha(0.3 + 0.3 * glow));

    let strip = Rect::new(rect.x + rect.w - BAR_HIT, top, BAR_HIT, len).intersect(&visible);
    if !strip.is_empty() {
        let end = hits.len() + 1;
        hits.push(Hit { id: scrollbar_id(id), rect: strip, full: strip, scroll: None, passive: false, end });
    }
}

fn build<'e>(tree: &mut TaffyTree<usize>, el: &'e El<'_>, texts: &mut Vec<(&'e str, &'e TextStyle)>) -> taffy::TaffyResult<NodeId> {
    if let Content::Text(s, style) | Content::TextPaint(s, style, _) = &el.content {
        texts.push((s, style));
        return tree.new_leaf_with_context(el.style.clone(), texts.len() - 1);
    }
    let mut children = Vec::with_capacity(el.children.len());
    for child in &el.children {
        children.push(build(tree, child, texts)?);
    }
    tree.new_with_children(el.style.clone(), &children)
}

// how big a piece of text wants to be, one line text can shrink to nothing (it ellipsizes) and wrapping text fills the width it's given
fn measure_text(text: &mut TextSystem, s: &str, style: &TextStyle, known: Size<Option<f32>>, space: Size<AvailableSpace>) -> Size<f32> {
    let available = match space.width {
        AvailableSpace::Definite(w) => Some(w),
        AvailableSpace::MinContent => Some(0.0),
        AvailableSpace::MaxContent => None,
    };
    let limit = known.width.or(available);
    let mut style = style.clone();
    // css min-content for wrapping text, its widest word, cached per whole string in the text system
    if known.width.is_none() && matches!(space.width, AvailableSpace::MinContent) && style.max_lines != Some(1) {
        let widest = text.measure_min_width(s, &style);
        let line = style.size * style.line_height;
        return Size { width: widest.ceil(), height: known.height.unwrap_or(line.ceil()) };
    }
    let (w, h) = if style.max_lines == Some(1) {
        style.max_width = None;
        let (natural, h) = text.measure(s, &style);
        (limit.map_or(natural, |l| natural.min(l)), h)
    } else {
        style.max_width = limit.map(|l| l.max(1.0));
        text.measure(s, &style)
    };
    Size { width: known.width.unwrap_or(w.ceil()), height: known.height.unwrap_or(h.ceil()) }
}

// a box's own look under its content, shadow, glass, fill and border
fn paint_look(scene: &mut Scene, look: &Look, rect: Rect) {
    if let Some((dy, blur, color)) = look.shadow {
        scene.soft(rect.translate(0.0, dy), look.radius, blur * 0.5, color);
    }
    if let Some((blur, saturation, refract)) = look.glass {
        scene.backdrop(Backdrop::blur(rect, blur).radius(look.radius).saturation(saturation).refract(refract));
    }
    if let Some(fill) = look.fill {
        scene.fill(rect, look.radius, fill);
    }
    if let Some((start, end)) = look.vertical {
        scene.fill(rect, look.radius, Fill::Linear { from: (rect.x, rect.y), to: (rect.x, rect.bottom()), start, end });
    }
    if let Some((width, color)) = look.stroke {
        scene.stroke(rect, look.radius, width, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lay_out(mut root: El<'_>, w: f32, h: f32) -> (TaffyTree<usize>, NodeId) {
        root.style.size = Size { width: length(w), height: length(h) };
        let mut tree: TaffyTree<usize> = TaffyTree::new();
        let mut texts = Vec::new();
        let node = build(&mut tree, &root, &mut texts).unwrap();
        let space = Size { width: AvailableSpace::Definite(w), height: AvailableSpace::Definite(h) };
        tree.compute_layout_with_measure(node, space, |input, _, _, style| compute_leaf_layout(input, style, |_, _| 0.0, |_, _| Size::ZERO)).unwrap();
        (tree, node)
    }

    #[test]
    fn absolute_children_sit_against_their_own_parent() {
        // the pill's progress bar, inset 20 from the pill's sides rather than the full width row the pill is centred in
        let pill = row().h(46.0).child(div().size(300.0, 30.0)).child(
            div().absolute(None, Some(20.0), Some(0.0), Some(20.0)).h(2.0).child(div().absolute(Some(0.0), None, Some(0.0), Some(0.0)).w_pct(0.5)),
        );
        let (tree, root) = lay_out(row().justify_center().child(pill), 900.0, 46.0);
        let pill = tree.children(root).unwrap()[0];
        let bar = tree.children(pill).unwrap()[1];
        let fill = tree.children(bar).unwrap()[0];
        assert_eq!(tree.layout(bar).unwrap().size.width, 300.0 - 40.0);
        assert_eq!(tree.layout(fill).unwrap().size.width, 130.0);
    }

    #[test]
    fn leaves_keep_the_size_they_were_given() {
        let (tree, root) = lay_out(col().child(div().size(168.0, 168.0)), 400.0, 400.0);
        let card = tree.children(root).unwrap()[0];
        assert_eq!(tree.layout(card).unwrap().size, Size { width: 168.0, height: 168.0 });
    }
}
