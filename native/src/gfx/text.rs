// text shaped by cosmic-text, with glyphs packed into our own atlas so they batch and layer with everything else

use super::geom::Color;
use cosmic_text::{fontdb, Attrs, Buffer, CacheKey, Ellipsize, EllipsizeHeightLimit, Family, FontSystem, Metrics, Shaping, SwashCache, SwashContent, Wrap};
use etagere::{size2, AtlasAllocator};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

const MASK_ATLAS: u32 = 2048;
const COLOR_ATLAS: u32 = 1024;

// layouts unused for this long are dropped regardless of frame rate
const LAYOUT_IDLE_AGE: Duration = Duration::from_secs(15);
const LAYOUT_SWEEP_EVERY: Duration = Duration::from_secs(2);
const FONT_RELEASE_EVERY: Duration = Duration::from_secs(12);
const MAX_CACHED_LAYOUTS: usize = 2048;

// every word is set at -0.04em, which is where inter gets its tight apple look
const TRACKING: f32 = -0.04;

// inter, the same typeface the phone uses, whose static 24pt optical files register under this family name in fontdb
static INTER_SEMIBOLD: &[u8] = include_bytes!("../../assets/fonts/inter_semibold.ttf");
pub(crate) static INTER_BOLD: &[u8] = include_bytes!("../../assets/fonts/inter_bold.ttf");
const INTER_FAMILY: &str = "Inter 24pt";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Weight {
    SemiBold,
    Bold,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FontRole {
    Sans,
    Display,
    Mono,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug)]
pub struct TextStyle {
    pub size: f32,
    pub weight: Weight,
    pub role: FontRole,
    pub color: Color,
    pub line_height: f32,
    pub max_width: Option<f32>,
    pub align: Align,
    // letter spacing in em, like css letter-spacing
    pub tracking: f32,
    // past this many lines the text ends in an ellipsis, and one line never wraps, like css text-overflow
    pub max_lines: Option<usize>,
    // opentype tabular numerals (tnum) so changing digits never shift surrounding layout
    pub tabular: bool,
}

impl TextStyle {
    pub fn new(size: f32, weight: Weight, color: Color) -> Self {
        Self { size, weight, role: FontRole::Sans, color, line_height: 1.25, max_width: None, align: Align::Left, tracking: TRACKING, max_lines: None, tabular: false }
    }

    pub fn display(mut self) -> Self {
        self.role = FontRole::Display;
        self
    }

    pub fn mono(mut self) -> Self {
        self.role = FontRole::Mono;
        self.tabular = true;
        self
    }

    pub fn wrap(mut self, width: f32) -> Self {
        self.max_width = Some(width);
        self
    }

    pub fn align(mut self, align: Align) -> Self {
        self.align = align;
        self
    }

    pub fn line_height(mut self, line_height: f32) -> Self {
        self.line_height = line_height;
        self
    }

    pub fn tracking(mut self, em: f32) -> Self {
        self.tracking = em;
        self
    }

    pub fn lines(mut self, lines: usize) -> Self {
        self.max_lines = Some(lines.max(1));
        self
    }

    pub fn tabular(mut self) -> Self {
        self.tabular = true;
        self
    }
}

pub(crate) struct PlacedGlyph {
    pub key: CacheKey,
    pub x: i32,
    pub y: i32,
    // the byte it starts at in the text, which wrapped line it's on, and where it sits and how far it advances in scene units
    pub start: usize,
    pub line: usize,
    pub left: f32,
    pub advance: f32,
}

pub(crate) struct Laid {
    pub glyphs: Vec<PlacedGlyph>,
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, Copy)]
pub(crate) struct GlyphSlot {
    pub color: bool,
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    pub left: i32,
    pub top: i32,
}

// pixels waiting to be copied into an atlas texture before the frame draws
pub(crate) struct Upload {
    pub color: bool,
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    pub data: Vec<u8>,
}

struct CachedLayout {
    text: String,
    laid: Rc<Laid>,
    last_used: Instant,
}

struct CachedMeasure {
    len: usize,
    size: (f32, f32),
    last_used: Instant,
}

struct CachedMinWidth {
    len: usize,
    width: f32,
    last_used: Instant,
}

pub struct TextSystem {
    fonts: FontSystem,
    // background thread loads system fallback fonts so the window opens immediately with embedded inter
    pending_fonts: Option<mpsc::Receiver<FontSystem>>,
    swash: SwashCache,
    mask_alloc: AtlasAllocator,
    color_alloc: AtlasAllocator,
    glyphs: HashMap<CacheKey, Option<GlyphSlot>>,
    masks: HashMap<u64, Option<GlyphSlot>>,
    layouts: HashMap<u64, CachedLayout>,
    measures: HashMap<u64, CachedMeasure>,
    min_widths: HashMap<u64, CachedMinWidth>,
    pub(crate) uploads: Vec<Upload>,
    // set when an atlas allocator resets so the renderer replaces the gpu texture with a clean zeroed one before uploading
    pub(crate) clear_mask: bool,
    pub(crate) clear_color: bool,
    now: Instant,
    last_sweep: Instant,
    last_font_release: Instant,
    pub shape_misses: u64,
    pub layout_hits: u64,
}

impl Default for TextSystem {
    fn default() -> Self {
        Self::new()
    }
}

impl TextSystem {
    // loads system fonts up front, for headless snapshots and tests that render immediately
    pub fn new() -> Self {
        Self::from_fonts(load_full_fonts(), None)
    }

    // opens immediately with only embedded inter while system fallback fonts (cjk, emoji) load on a background thread
    pub fn new_fast(wake: Arc<dyn Fn() + Send + Sync>) -> Self {
        let mut db = fontdb::Database::new();
        load_embedded_inter(&mut db);
        let fonts = FontSystem::new_with_locale_and_db("en-US".into(), db);
        let (tx, rx) = mpsc::channel();
        let _ = std::thread::Builder::new().name("natki-fonts".into()).spawn(move || {
            let full = load_full_fonts();
            if tx.send(full).is_ok() {
                wake();
            }
        });
        Self::from_fonts(fonts, Some(rx))
    }

    fn from_fonts(fonts: FontSystem, pending_fonts: Option<mpsc::Receiver<FontSystem>>) -> Self {
        let now = Instant::now();
        Self {
            fonts,
            pending_fonts,
            swash: SwashCache::new(),
            mask_alloc: AtlasAllocator::new(size2(MASK_ATLAS as i32, MASK_ATLAS as i32)),
            color_alloc: AtlasAllocator::new(size2(COLOR_ATLAS as i32, COLOR_ATLAS as i32)),
            glyphs: HashMap::new(),
            masks: HashMap::new(),
            layouts: HashMap::new(),
            measures: HashMap::new(),
            min_widths: HashMap::new(),
            uploads: Vec::new(),
            clear_mask: false,
            clear_color: false,
            now,
            last_sweep: now,
            last_font_release: now,
            shape_misses: 0,
            layout_hits: 0,
        }
    }

    // swaps in the full system font set once the background scan finishes, and picks chinese shapes again when the app's language changes; true when either happened
    pub fn poll_fonts(&mut self) -> bool {
        let landed = match self.pending_fonts.as_ref().map(|rx| rx.try_recv()) {
            Some(Ok(full)) => {
                self.fonts = full;
                self.pending_fonts = None;
                true
            }
            Some(Err(mpsc::TryRecvError::Empty)) => return false,
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.pending_fonts = None;
                false
            }
            None => false,
        };
        let moved = self.set_locale(crate::i18n::font_locale());
        if !landed && !moved {
            return false;
        }
        // the same text can now come from another font, so clear cached shapes and rasterized glyphs once
        self.layouts.clear();
        self.measures.clear();
        self.min_widths.clear();
        self.glyphs.clear();
        self.masks.clear();
        self.mask_alloc.clear();
        self.color_alloc.clear();
        self.clear_mask = true;
        self.clear_color = true;
        self.uploads.clear();
        self.swash = SwashCache::new();
        true
    }

    // cosmic-text only takes a locale when it starts, so it starts over on the same font list
    fn set_locale(&mut self, locale: &str) -> bool {
        if self.fonts.locale() == locale {
            return false;
        }
        let fonts = std::mem::replace(&mut self.fonts, FontSystem::new_with_locale_and_db(String::new(), fontdb::Database::new()));
        self.fonts = FontSystem::new_with_locale_and_db(locale.into(), fonts.into_locale_and_db().1);
        true
    }

    pub fn measure(&mut self, text: &str, style: &TextStyle) -> (f32, f32) {
        let key = layout_key(text, style, 1.0);
        if let Some(cached) = self.measures.get_mut(&key) {
            if cached.len == text.len() {
                cached.last_used = self.now;
                self.layout_hits += 1;
                return cached.size;
            }
        }
        let size = self.shape_metrics(text, style);
        self.measures.insert(key, CachedMeasure { len: text.len(), size, last_used: self.now });
        size
    }

    // widest word of wrapping text for css min-content, cached per whole string instead of splitting every frame
    pub fn measure_min_width(&mut self, text: &str, style: &TextStyle) -> f32 {
        let key = layout_key(text, style, 0.0);
        if let Some(cached) = self.min_widths.get_mut(&key) {
            if cached.len == text.len() {
                cached.last_used = self.now;
                self.layout_hits += 1;
                return cached.width;
            }
        }
        let mut flat = style.clone();
        flat.max_width = None;
        // japanese, chinese and korean break between any two characters like css, otherwise a line with no spaces counts as one long word and won't wrap
        let units: Vec<&str> = text.split_whitespace().flat_map(break_units).collect();
        let widest = units.into_iter().map(|unit| self.measure(unit, &flat).0).fold(0.0f32, f32::max);
        self.min_widths.insert(key, CachedMinWidth { len: text.len(), width: widest, last_used: self.now });
        widest
    }

    pub(crate) fn mask_size(&self) -> u32 {
        MASK_ATLAS
    }

    pub(crate) fn color_size(&self) -> u32 {
        COLOR_ATLAS
    }

    pub(crate) fn layout(&mut self, text: &str, style: &TextStyle, scale: f32) -> Rc<Laid> {
        let key = layout_key(text, style, scale);
        if let Some(cached) = self.layouts.get_mut(&key) {
            if cached.text == text {
                cached.last_used = self.now;
                self.layout_hits += 1;
                return cached.laid.clone();
            }
        }
        self.shape_misses += 1;
        let laid = Rc::new(self.shape(text, style, scale));
        self.layouts.insert(key, CachedLayout { text: text.to_string(), laid: laid.clone(), last_used: self.now });
        laid
    }

    // sorted (byte_offset, x) stops for every utf-8 char boundary in a single unwrapped line of text
    pub fn char_x_stops(&mut self, text: &str, style: &TextStyle) -> Vec<(usize, f32)> {
        if text.is_empty() {
            return vec![(0, 0.0)];
        }
        let mut flat = style.clone();
        flat.max_width = None;
        flat.max_lines = None;
        let laid = self.layout(text, &flat, 1.0);
        let total_w = laid.width.max(0.0);

        let mut spans: Vec<(usize, f32, f32)> = Vec::new();
        for g in &laid.glyphs {
            let l = g.left.max(0.0);
            let r = (g.left + g.advance).max(l);
            if let Some(last) = spans.iter_mut().find(|(s, _, _)| *s == g.start) {
                last.1 = last.1.min(l);
                last.2 = last.2.max(r);
            } else {
                spans.push((g.start, l, r));
            }
        }
        spans.sort_by_key(|(s, _, _)| *s);

        let mut bounds: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
        bounds.push(text.len());
        let mut stops: Vec<(usize, f32)> = Vec::with_capacity(bounds.len());

        let mut cur_x = 0.0f32;
        if spans.is_empty() {
            stops.push((0, 0.0));
            for &b in bounds.iter().skip(1) {
                let frac = b as f32 / text.len().max(1) as f32;
                let x = (total_w * frac).max(cur_x);
                cur_x = x;
                stops.push((b, x));
            }
            return stops;
        }

        let mut bi = 0usize;
        for (si, &(s_start, s_left, s_right)) in spans.iter().enumerate() {
            // boundaries before the first glyph cluster start at 0 (or previous right edge)
            while bi < bounds.len() && bounds[bi] < s_start {
                let x = cur_x.max(0.0);
                stops.push((bounds[bi], x));
                bi += 1;
            }
            let s_end = spans.get(si + 1).map_or(text.len(), |(next, _, _)| *next);
            let group_start = bi;
            while bi < bounds.len() && bounds[bi] < s_end {
                bi += 1;
            }
            let count = bi.saturating_sub(group_start);
            let left = s_left.max(cur_x);
            let right = s_right.max(left);
            if count > 0 {
                for k in 0..count {
                    let frac = k as f32 / count as f32;
                    let x = (left + (right - left) * frac).max(cur_x);
                    cur_x = x;
                    stops.push((bounds[group_start + k], x));
                }
            }
            cur_x = right.max(cur_x);
        }
        while bi < bounds.len() {
            let b = bounds[bi];
            let x = if b == text.len() { total_w.max(cur_x) } else { cur_x };
            cur_x = x;
            stops.push((b, x));
            bi += 1;
        }
        if let Some(last) = stops.last_mut() {
            if last.0 == text.len() {
                last.1 = total_w.max(last.1);
            }
        } else {
            stops.push((text.len(), total_w));
        }
        stops
    }

    // where a glyph sits in the atlas, drawn the first time it's asked for, none for blank ones like spaces
    pub(crate) fn glyph(&mut self, key: CacheKey) -> Option<GlyphSlot> {
        if let Some(slot) = self.glyphs.get(&key) {
            return *slot;
        }
        let slot = self.rasterize(key);
        self.glyphs.insert(key, slot);
        slot
    }

    // a mask of our own (an icon) kept in the glyph atlas under key, drawn by raster the first time it's asked for
    pub(crate) fn custom_mask(&mut self, key: u64, w: u32, h: u32, raster: impl FnOnce() -> Vec<u8>) -> Option<GlyphSlot> {
        if let Some(slot) = self.masks.get(&key) {
            return *slot;
        }
        let slot = if w == 0 || h == 0 {
            None
        } else {
            self.allocate(false, w, h).map(|(x, y)| {
                let data = raster();
                self.push_upload(false, x, y, w, h, &data);
                GlyphSlot { color: false, x, y, w, h, left: 0, top: 0 }
            })
        };
        self.masks.insert(key, slot);
        slot
    }

    pub fn cached_layouts(&self) -> usize {
        self.layouts.len()
    }

    pub fn has_cached_layouts(&self) -> bool {
        !self.layouts.is_empty() || !self.measures.is_empty() || !self.min_widths.is_empty()
    }

    // true when any system fallback font file (like apple color emoji, pingfang or noto cjk) is currently mmapped
    pub fn has_loaded_fonts(&self) -> bool {
        self.fonts.db().faces().any(|f| matches!(f.source, fontdb::Source::SharedFile(..)))
    }

    // sweeps idle text caches on timers too so quiet windows let go of old shapes and heavy mmapped fallback fonts
    pub fn sweep_idle(&mut self) -> bool {
        let now = Instant::now();
        self.now = now;
        let release_fonts = now.saturating_duration_since(self.last_font_release) >= FONT_RELEASE_EVERY;
        if !release_fonts && now.saturating_duration_since(self.last_sweep) < LAYOUT_SWEEP_EVERY && self.layouts.len() <= MAX_CACHED_LAYOUTS {
            return false;
        }
        self.last_sweep = now;
        let before = self.layouts.len() + self.measures.len() + self.min_widths.len();
        self.layouts.retain(|_, l| now.saturating_duration_since(l.last_used) < LAYOUT_IDLE_AGE);
        self.measures.retain(|_, m| now.saturating_duration_since(m.last_used) < LAYOUT_IDLE_AGE);
        self.min_widths.retain(|_, m| now.saturating_duration_since(m.last_used) < LAYOUT_IDLE_AGE);
        if self.layouts.len() > MAX_CACHED_LAYOUTS {
            Self::evict_oldest_half(&mut self.layouts, |v| v.last_used);
        }
        if self.measures.len() > MAX_CACHED_LAYOUTS * 2 {
            Self::evict_oldest_half(&mut self.measures, |v| v.last_used);
        }
        if self.min_widths.len() > MAX_CACHED_LAYOUTS * 2 {
            Self::evict_oldest_half(&mut self.min_widths, |v| v.last_used);
        }
        if self.layouts.is_empty() {
            self.layouts.shrink_to_fit();
        }
        if self.measures.is_empty() {
            self.measures.shrink_to_fit();
        }
        if self.min_widths.is_empty() {
            self.min_widths.shrink_to_fit();
        }
        let mut freed = self.layouts.len() + self.measures.len() + self.min_widths.len() != before;
        if release_fonts {
            self.last_font_release = now;
            if self.has_loaded_fonts() {
                // drawn glyphs remain in the gpu atlas and fontdb ids stay stable, so unmapping 60-180mb system fallback fonts is safe while focused
                self.swash = SwashCache::new();
                self.release_loaded_fonts();
                freed = true;
            }
        }
        freed
    }

    // clears shaped caches while unfocused without dropping glyphs already in the atlas
    pub fn trim_soft(&mut self) {
        self.layouts.clear();
        self.layouts.shrink_to_fit();
        self.measures.clear();
        self.measures.shrink_to_fit();
        self.min_widths.clear();
        self.min_widths.shrink_to_fit();
        self.swash = SwashCache::new();
        self.release_loaded_fonts();
    }

    fn evict_oldest_half<K: Copy + Eq + std::hash::Hash, V>(map: &mut HashMap<K, V>, last_used: impl Fn(&V) -> Instant) {
    let mut entries: Vec<(K, Instant)> = map.iter().map(|(&k, v)| (k, last_used(v))).collect();
    let drop_count = entries.len() / 2;
    if drop_count == 0 {
        return;
    }
    entries.select_nth_unstable_by_key(drop_count, |&(_, t)| t);
    for (k, _) in &entries[..drop_count] {
        map.remove(k);
    }
}

// cosmic-text keeps every font it opened while hunting for a missing glyph, sometimes all of them, so start it over on the same font list
    fn release_loaded_fonts(&mut self) {
        let fonts = std::mem::replace(&mut self.fonts, FontSystem::new_with_locale_and_db(String::new(), fontdb::Database::new()));
        let (locale, mut db) = fonts.into_locale_and_db();
        let mapped: Vec<fontdb::ID> = db.faces().filter(|f| matches!(f.source, fontdb::Source::SharedFile(..))).map(|f| f.id).collect();
        // the ids stay the same, so glyphs already in the atlas and cached layouts still point at the right fonts
        for id in mapped {
            db.make_face_data_unshared(id);
        }
        self.fonts = FontSystem::new_with_locale_and_db(locale, db);
    }

    // drops all cached shapes and rasterizer buffers while hidden so text memory stays tiny
    pub fn trim_background(&mut self) {
        self.trim_soft();
        self.glyphs.clear();
        self.glyphs.shrink_to_fit();
        self.masks.clear();
        self.masks.shrink_to_fit();
        self.mask_alloc.clear();
        self.color_alloc.clear();
        self.clear_mask = true;
        self.clear_color = true;
        self.uploads.clear();
        self.uploads.shrink_to_fit();
    }

    pub(crate) fn end_frame(&mut self) {
        let _ = self.sweep_idle();
    }

    // measures text without building a placed-glyph vec, so layout probes stay light
    fn shape_metrics(&mut self, text: &str, style: &TextStyle) -> (f32, f32) {
        self.shape_misses += 1;
        let metrics = Metrics::new(style.size, style.size * style.line_height);
        let mut buffer = Buffer::new(&mut self.fonts, metrics);
        let single = style.max_lines == Some(1);
        buffer.set_wrap(if style.max_width.is_some() && !single { Wrap::WordOrGlyph } else { Wrap::None });
        buffer.set_size(style.max_width, None);
        if let (Some(lines), Some(_)) = (style.max_lines, style.max_width) {
            buffer.set_ellipsize(Ellipsize::End(EllipsizeHeightLimit::Lines(lines)));
        }
        let attrs = text_attrs(style);
        let align = match style.align {
            Align::Left => None,
            Align::Center => Some(cosmic_text::Align::Center),
            Align::Right => Some(cosmic_text::Align::Right),
        };
        buffer.set_text(text, &attrs, Shaping::Advanced, align);
        buffer.shape_until_scroll(&mut self.fonts, false);
        let (mut width, mut height) = (0.0f32, 0.0f32);
        for run in buffer.layout_runs() {
            width = width.max(run.line_w);
            height = height.max(run.line_top + run.line_height);
        }
        (width, height)
    }

    fn shape(&mut self, text: &str, style: &TextStyle, scale: f32) -> Laid {
        let metrics = Metrics::new(style.size, style.size * style.line_height);
        let mut buffer = Buffer::new(&mut self.fonts, metrics);
        let single = style.max_lines == Some(1);
        buffer.set_wrap(if style.max_width.is_some() && !single { Wrap::WordOrGlyph } else { Wrap::None });
        buffer.set_size(style.max_width, None);
        if let (Some(lines), Some(_)) = (style.max_lines, style.max_width) {
            buffer.set_ellipsize(Ellipsize::End(EllipsizeHeightLimit::Lines(lines)));
        }
        let attrs = text_attrs(style);
        let align = match style.align {
            Align::Left => None,
            Align::Center => Some(cosmic_text::Align::Center),
            Align::Right => Some(cosmic_text::Align::Right),
        };
        buffer.set_text(text, &attrs, Shaping::Advanced, align);
        buffer.shape_until_scroll(&mut self.fonts, false);

        let mut glyphs = Vec::new();
        let (mut width, mut height) = (0.0f32, 0.0f32);
        let mut paragraph = None;
        for (line, run) in buffer.layout_runs().enumerate() {
            // with a limit on lines the space a line broke at is kept at the start of the next one, which would indent it
            let wrapped = paragraph.replace(run.line_i) == Some(run.line_i);
            let space = run.glyphs.first().filter(|g| wrapped && run.text[g.start..g.end].trim().is_empty()).map_or(0.0, |g| g.w);
            let indent = match style.align {
                Align::Left => space,
                Align::Center => space * 0.5,
                Align::Right => 0.0,
            };
            width = width.max(run.line_w);
            height = height.max(run.line_top + run.line_height);
            let baseline = (run.line_y * scale).round() as i32;
            for g in run.glyphs {
                let physical = g.physical((-indent * scale, 0.0), scale);
                glyphs.push(PlacedGlyph { key: physical.cache_key, x: physical.x, y: physical.y + baseline, start: g.start, line, left: g.x - indent, advance: g.w });
            }
        }
        Laid { glyphs, width, height }
    }

    fn rasterize(&mut self, key: CacheKey) -> Option<GlyphSlot> {
        let image = self.swash.get_image_uncached(&mut self.fonts, key)?;
        let (w, h) = (image.placement.width, image.placement.height);
        if w == 0 || h == 0 {
            return None;
        }
        let color = matches!(image.content, SwashContent::Color);
        let data = match image.content {
            SwashContent::Mask => image.data,
            // the gpu blends premultiplied, emoji come straight
            SwashContent::Color => premultiply(image.data),
            // we never ask for subpixel masks, but if one comes its first channel still reads as coverage
            SwashContent::SubpixelMask => image.data.chunks(4).map(|p| p[0]).collect(),
        };
        let (x, y) = self.allocate(color, w, h)?;
        self.push_upload(color, x, y, w, h, &data);
        Some(GlyphSlot { color, x, y, w, h, left: image.placement.left, top: image.placement.top })
    }

    // uploads each glyph with its 1px transparent border explicitly zeroed so bilinear filtering never pulls stale texels
    fn push_upload(&mut self, color: bool, x: u32, y: u32, w: u32, h: u32, src: &[u8]) {
        let bpp = if color { 4 } else { 1 };
        let data = pad_border(src, w, h, bpp);
        self.uploads.push(Upload { color, x: x - 1, y: y - 1, w: w + 2, h: h + 2, data });
    }

    // a pixel of gap around each glyph keeps bilinear reads from bleeding into its neighbour
    fn allocate(&mut self, color: bool, w: u32, h: u32) -> Option<(u32, u32)> {
        let alloc = if color { &mut self.color_alloc } else { &mut self.mask_alloc };
        let size = size2(w as i32 + 2, h as i32 + 2);
        if let Some(a) = alloc.allocate(size) {
            return Some((a.rectangle.min.x as u32 + 1, a.rectangle.min.y as u32 + 1));
        }
        // the atlas is full so it starts over, and anything already placed this frame redraws right on the next one
        alloc.clear();
        if color {
            self.clear_color = true;
        } else {
            self.clear_mask = true;
        }
        self.uploads.retain(|u| u.color != color);
        self.glyphs.retain(|_, slot| slot.is_some_and(|s| s.color != color));
        if !color {
            self.masks.clear();
        }
        let a = alloc.allocate(size)?;
        Some((a.rectangle.min.x as u32 + 1, a.rectangle.min.y as u32 + 1))
    }
}

fn pad_border(src: &[u8], w: u32, h: u32, bpp: usize) -> Vec<u8> {
    let (w, h) = (w as usize, h as usize);
    let (pw, ph) = (w + 2, h + 2);
    let mut out = vec![0u8; pw * ph * bpp];
    let row_bytes = w * bpp;
    let dst_stride = pw * bpp;
    for row in 0..h {
        let src_start = row * row_bytes;
        let Some(line) = src.get(src_start..src_start + row_bytes) else { break };
        let dst_start = (row + 1) * dst_stride + bpp;
        out[dst_start..dst_start + row_bytes].copy_from_slice(line);
    }
    out
}

// the pieces a word can break into, each cjk character alone and everything else kept together
fn break_units(word: &str) -> Vec<&str> {
    let cjk = |c: char| matches!(c as u32, 0x2E80..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF | 0xFF00..=0xFFEF);
    let mut out = Vec::new();
    let mut run_start = None;
    for (at, c) in word.char_indices() {
        if cjk(c) {
            if let Some(s) = run_start.take() {
                out.push(&word[s..at]);
            }
            out.push(&word[at..at + c.len_utf8()]);
        } else if run_start.is_none() {
            run_start = Some(at);
        }
    }
    if let Some(s) = run_start {
        out.push(&word[s..]);
    }
    out
}

fn text_attrs(style: &TextStyle) -> Attrs<'static> {
    let weight = match style.weight {
        Weight::SemiBold => cosmic_text::Weight::SEMIBOLD,
        Weight::Bold => cosmic_text::Weight::BOLD,
    };
    let family = match style.role {
        FontRole::Mono => Family::Monospace,
        FontRole::Sans | FontRole::Display => Family::Name(INTER_FAMILY),
    };
    let mut attrs = Attrs::new().family(family).weight(weight).letter_spacing(style.tracking);
    if style.tabular || style.role == FontRole::Mono {
        let mut features = cosmic_text::FontFeatures::new();
        features.enable(cosmic_text::FeatureTag::new(b"tnum"));
        attrs = attrs.font_features(features);
    }
    attrs
}

fn layout_key(text: &str, style: &TextStyle, scale: f32) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let mix = |h: &mut u64, v: u64| {
        *h = (*h ^ v).wrapping_mul(0x517c_c1b7_2722_0a95);
    };
    // hash text in 8-byte chunks, then trailing bytes, much faster than siphash on hot layout probes
    let bytes = text.as_bytes();
    let mut chunks = bytes.chunks_exact(8);
    for chunk in &mut chunks {
        mix(&mut h, u64::from_ne_bytes(chunk.try_into().unwrap()));
    }
    let mut tail = 0u64;
    for (i, &b) in chunks.remainder().iter().enumerate() {
        tail |= (b as u64) << (i * 8);
    }
    mix(&mut h, tail ^ (bytes.len() as u64).rotate_left(32));
    mix(&mut h, style.size.to_bits() as u64 | ((style.line_height.to_bits() as u64) << 32));
    mix(&mut h, style.tracking.to_bits() as u64 | ((scale.to_bits() as u64) << 32));
    mix(&mut h, style.max_width.map_or(u64::MAX, |w| w.to_bits() as u64));
    let flags = (style.weight as u64)
        | ((style.align as u64) << 2)
        | ((style.role as u64) << 4)
        | ((style.tabular as u64) << 7)
        | (style.max_lines.map_or(0, |n| n as u64 + 1) << 8);
    mix(&mut h, flags);
    h ^ (h >> 32)
}

// embeds inter straight from the binary with no heap copy and makes it the default sans family on every platform
fn load_embedded_inter(db: &mut fontdb::Database) {
    db.load_font_source(fontdb::Source::Binary(Arc::new(INTER_SEMIBOLD)));
    db.load_font_source(fontdb::Source::Binary(Arc::new(INTER_BOLD)));
    db.set_sans_serif_family(INTER_FAMILY);
}

// scans system fallback fonts while keeping bundled inter first
fn load_full_fonts() -> FontSystem {
    let mut fonts = FontSystem::new_with_fonts([
        fontdb::Source::Binary(Arc::new(INTER_SEMIBOLD)),
        fontdb::Source::Binary(Arc::new(INTER_BOLD)),
    ]);
    let db = fonts.db_mut();
    db.set_sans_serif_family(INTER_FAMILY);
    lend_bold_to_semibold(db);
    fonts
}

// the plain chinese, japanese and korean families every system falls back to, which have a bold but nothing at 600
const NO_SEMIBOLD: [&str; 9] = [
    "Noto Sans CJK TC",
    "Noto Sans CJK HK",
    "Noto Sans CJK SC",
    "Noto Sans CJK JP",
    "Noto Sans CJK KR",
    "Microsoft JhengHei UI",
    "Microsoft YaHei UI",
    "Yu Gothic",
    "Malgun Gothic",
];

// cosmic-text only falls back to a font with exactly the weight asked for, so semibold chinese came out in whichever other font had one, a serif next to inter
fn lend_bold_to_semibold(db: &mut fontdb::Database) {
    let first = |f: &fontdb::FaceInfo| f.families.first().map(|(name, _)| name.clone()).unwrap_or_default();
    let has: std::collections::HashSet<String> = db.faces().filter(|f| f.weight == fontdb::Weight::SEMIBOLD).map(first).collect();
    let lent: Vec<fontdb::FaceInfo> = db
        .faces()
        .filter(|f| f.weight == fontdb::Weight::BOLD && f.style == fontdb::Style::Normal)
        .filter(|f| NO_SEMIBOLD.contains(&first(f).as_str()) && !has.contains(&first(f)))
        .cloned()
        .collect();
    for mut face in lent {
        face.weight = fontdb::Weight::SEMIBOLD;
        db.push_face_info(face);
    }
}

fn premultiply(mut rgba: Vec<u8>) -> Vec<u8> {
    for p in rgba.chunks_mut(4) {
        let a = p[3] as u32;
        for c in &mut p[..3] {
            *c = ((*c as u32 * a + 127) / 255) as u8;
        }
    }
    rgba
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_inter_resolves_for_both_weights() {
        let mut db = fontdb::Database::new();
        load_embedded_inter(&mut db);
        for w in [fontdb::Weight::SEMIBOLD, fontdb::Weight::BOLD] {
            let query = fontdb::Query { families: &[fontdb::Family::Name(INTER_FAMILY)], weight: w, ..Default::default() };
            let id = db.query(&query).expect("bundled inter should match its family and weight");
            let face = db.face(id).expect("matched face should exist");
            assert_eq!(face.weight, w);
            assert!(face.families.iter().any(|(name, _)| name == INTER_FAMILY));
        }
        let mut ts = TextSystem::new();
        let laid = ts.layout("Natki", &TextStyle::new(16.0, Weight::Bold, Color::WHITE), 1.0);
        assert!(!laid.glyphs.is_empty());
        let font_id = laid.glyphs[0].key.font_id;
        let face = ts.fonts.db().face(font_id).expect("shaped glyph should use a loaded face");
        assert!(face.families.iter().any(|(name, _)| name == INTER_FAMILY), "expected Inter 24pt, got {:?}", face.families);
        assert_eq!(face.weight, fontdb::Weight::BOLD);
    }

    // a language switched in settings has to reshape text that was already drawn
    #[test]
    fn a_new_locale_is_taken_once() {
        let mut ts = TextSystem::new();
        ts.set_locale("zh-TW");
        assert_eq!(ts.fonts.locale(), "zh-TW");
        assert!(!ts.set_locale("zh-TW"));
        assert!(ts.set_locale("ja"));
        assert!(!ts.layout("Natki", &TextStyle::new(16.0, Weight::Bold, Color::WHITE), 1.0).glyphs.is_empty());
    }

    #[test]
    fn semibold_borrows_the_bold_of_families_without_one() {
        let face = |name: &str, weight| fontdb::FaceInfo {
            id: fontdb::ID::dummy(),
            source: fontdb::Source::Binary(Arc::new(INTER_BOLD)),
            index: 0,
            families: vec![(name.into(), fontdb::Language::English_UnitedStates)],
            post_script_name: name.into(),
            style: fontdb::Style::Normal,
            weight,
            stretch: fontdb::Stretch::Normal,
            monospaced: false,
        };
        let mut db = fontdb::Database::new();
        for (name, weight) in [
            ("Noto Sans CJK TC", fontdb::Weight::BOLD),
            ("Yu Gothic", fontdb::Weight::BOLD),
            ("Yu Gothic", fontdb::Weight::SEMIBOLD),
            ("Some Serif", fontdb::Weight::BOLD),
        ] {
            db.push_face_info(face(name, weight));
        }
        lend_bold_to_semibold(&mut db);
        let semibold: Vec<_> = db.faces().filter(|f| f.weight == fontdb::Weight::SEMIBOLD).map(|f| f.families[0].0.as_str()).collect();
        assert_eq!(semibold.len(), 2, "{semibold:?}");
        assert!(semibold.contains(&"Noto Sans CJK TC") && semibold.contains(&"Yu Gothic"));
    }

    #[test]
    fn glyph_and_mask_uploads_zero_their_one_pixel_border() {
        let mut ts = TextSystem::new();
        let slot = ts.custom_mask(42, 4, 3, || vec![255u8; 12]).expect("custom mask should allocate");
        let upload = ts.uploads.last().expect("upload should be queued");
        assert_eq!((upload.x, upload.y, upload.w, upload.h), (slot.x - 1, slot.y - 1, slot.w + 2, slot.h + 2));
        for py in 0..upload.h as usize {
            for px in 0..upload.w as usize {
                let v = upload.data[py * upload.w as usize + px];
                let border = px == 0 || py == 0 || px + 1 == upload.w as usize || py + 1 == upload.h as usize;
                assert_eq!(v, if border { 0 } else { 255 });
            }
        }
        ts.trim_background();
        assert!(ts.clear_mask);
        assert!(ts.clear_color);
        assert!(ts.uploads.is_empty());
    }

    #[test]
    fn tabular_numerals_keep_clock_widths_constant() {
        let mut ts = TextSystem::new();
        let style = TextStyle::new(11.0, Weight::SemiBold, Color::WHITE).tracking(0.0).lines(1).tabular();
        let w_narrow = ts.measure("1:11", &style).0;
        let w_wide = ts.measure("8:88", &style).0;
        let w_zero = ts.measure("0:00", &style).0;
        assert!((w_narrow - w_wide).abs() < 0.01, "expected equal tabular widths: 1:11={w_narrow}, 8:88={w_wide}");
        assert!((w_zero - w_wide).abs() < 0.01, "expected equal tabular widths: 0:00={w_zero}, 8:88={w_wide}");
        let w_10 = ts.measure("88:88", &style).0;
        let w_100 = ts.measure("888:88", &style).0;
        assert!(w_wide < 32.0, "4-char clock {w_wide} should fit in pill 32px slot");
        assert!(w_10 < 38.0, "5-char clock {w_10} should fit in pill 38px slot");
        assert!(w_100 < 46.0, "6-char clock {w_100} should fit in pill 46px slot");
    }

    #[test]
    fn font_roles_produce_distinct_layout_keys_and_shape_mono() {
        let sans = TextStyle::new(11.0, Weight::SemiBold, Color::WHITE).tracking(0.0);
        let disp = sans.clone().display();
        let mono = sans.clone().mono();
        let ks = layout_key("FLAC", &sans, 1.0);
        let kd = layout_key("FLAC", &disp, 1.0);
        let km = layout_key("FLAC", &mono, 1.0);
        assert_ne!(ks, kd);
        assert_ne!(ks, km);
        assert_ne!(kd, km);

        let mut ts = TextSystem::new();
        let laid = ts.layout("24:08", &mono, 1.0);
        assert!(!laid.glyphs.is_empty());
    }

    #[test]
    fn char_x_stops_cover_utf8_boundaries_monotonically() {
        let mut ts = TextSystem::new();
        let style = TextStyle::new(13.5, Weight::SemiBold, Color::WHITE).tracking(-0.02);
        assert_eq!(ts.char_x_stops("", &style), vec![(0, 0.0)]);

        for sample in ["hello", "hello world", "Em nói em sẽ làm đau anh"] {
            let stops = ts.char_x_stops(sample, &style);
            let expected_len = sample.chars().count() + 1;
            assert_eq!(stops.len(), expected_len, "stop count mismatch for {sample:?}");
            assert_eq!(stops.first().map(|(b, _)| *b), Some(0));
            assert_eq!(stops.last().map(|(b, _)| *b), Some(sample.len()));
            for (b, _) in &stops {
                assert!(sample.is_char_boundary(*b), "invalid utf8 boundary {b} for {sample:?}");
            }
            for pair in stops.windows(2) {
                assert!(pair[1].0 > pair[0].0, "byte offsets must strictly increase for {sample:?}");
                assert!(pair[1].1 >= pair[0].1, "x stops must be monotonic for {sample:?}");
            }
            let total = ts.measure(sample, &style).0;
            assert!(stops.last().unwrap().1 >= total - 0.5, "last stop should reach measured width for {sample:?}");
        }
    }

    #[test]
    fn wrapped_lines_start_at_the_edge() {
        let mut ts = TextSystem::new();
        let words = "Natki draws every wrapped line of a long sentence from the same left edge, however it was broken";
        for lines in 2..5 {
            let style = TextStyle::new(13.0, Weight::SemiBold, Color::WHITE).wrap(150.0).lines(lines);
            let laid = ts.layout(words, &style, 1.0);
            for line in 1..lines {
                let first = laid.glyphs.iter().find(|g| g.line == line && !words[g.start..].starts_with(' ')).unwrap();
                assert!(first.left.abs() < 0.5, "line {line} of {lines} starts at {}", first.left);
            }
        }
    }

    #[test]
    fn right_aligned_wrapping_stays_within_max_width() {
        let mut ts = TextSystem::new();
        let line = "Xin lỗi vì những lời hứa, xin lỗi vì em chẳng yêu được nữa";
        let style = TextStyle::new(36.0, Weight::Bold, Color::WHITE)
            .line_height(1.24)
            .tracking(-0.01)
            .align(Align::Right)
            .wrap(400.0);
        let laid = ts.layout(line, &style, 1.0);
        assert!(!laid.glyphs.is_empty());
        let lines = laid.glyphs.iter().map(|g| g.line).max().unwrap_or(0) + 1;
        assert!(lines >= 2, "long duet line should wrap onto multiple lines");
        for g in &laid.glyphs {
            assert!(g.left >= -1.0, "glyph at byte {} overflowed left edge: {}", g.start, g.left);
            assert!(g.left + g.advance <= 402.0, "glyph at byte {} overflowed right edge: {}", g.start, g.left + g.advance);
        }
    }
}
