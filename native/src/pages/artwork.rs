// what picture each thing is drawn with and how it's cut, after the phone's Items.kt, LikedCover.kt and PlaylistCovers.kt

// the pages pick these up as they're ported, so some sit unused for now
#![allow(dead_code)]

use super::Covers;
use crate::gfx::{Color, Fill, Rect};
use crate::theme::{bold, surface};
use crate::ui::{col, div, icon, image, paint, text_raw, El, Painter};
use natki_core::library::PlaylistSummary;
use natki_core::youtube::models::{SongItem, YTItem};

// a playlist's grid takes its first four songs, like the phone's preview of positions 0 to 3
const QUARTERS: usize = 4;

// the note on an empty tile is a third of it and the liked heart two fifths, as on the phone
const NOTE_SHARE: f32 = 1.0 / 3.0;
const HEART_SHARE: f32 = 0.4;

// covers read only for their colours are asked for this small, since just their 4 by 4 grid gets used
const SWATCH: f32 = 24.0;

// images.rs darks its colour grid by a fifth for the ambient wash, and this undoes that before reading colours
const GRID_DIM: f32 = 0.8;

// liked songs before anything's liked or while its covers load, the four colours from the design
const LIKED_DEFAULT: [u32; QUARTERS] = [0x6e3f73, 0x9b6a80, 0x8c3b3e, 0x6b7438];

// where each liked colour glows from, just inside its corner so the four run into each other
const LIKED_ANCHORS: [(f32, f32); QUARTERS] = [(0.1, 0.08), (0.94, 0.14), (0.06, 0.9), (0.92, 0.94)];

// a drawn cover's title is near black on the light gradients and white on the dark backdrop
const INK_DARK: Color = Color::hex(0x0b0b0c);

// the playlist page's collapsed bar, a 17 rounded pill with a 9 rounded little cover, unless it's the capsule
const PILL_RADIUS: f32 = 17.0;
const MINI_RADIUS: f32 = 9.0;

// how a picture is cut
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    // a rounded square, the radius in scene units
    Rounded(f32),
    // a circle for artists everywhere and for the little cover in a capsule bar
    Round,
}

impl Shape {
    pub fn radius(self, w: f32, h: f32) -> f32 {
        match self {
            Shape::Rounded(r) => r,
            Shape::Round => w.min(h) * 0.5,
        }
    }
}

// the four covers the phone draws for a playlist from its title and its top song's colours (PlaylistCoverStyle)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoverStyle {
    GradientTop,
    GradientBottom,
    Bloom,
    Backdrop,
}

impl CoverStyle {
    pub const ALL: [CoverStyle; 4] = [CoverStyle::GradientTop, CoverStyle::GradientBottom, CoverStyle::Bloom, CoverStyle::Backdrop];

    // the phone's short keys, so a choice saved by either app reads the same in the other
    pub fn key(self) -> &'static str {
        match self {
            CoverStyle::GradientTop => "gt",
            CoverStyle::GradientBottom => "gb",
            CoverStyle::Bloom => "bl",
            CoverStyle::Backdrop => "bd",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.key() == key)
    }
}

// what someone chose for a playlist of their own, a drawn style or a picture they picked
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CoverChoice {
    Generated(CoverStyle),
    Picked(String),
}

// a new playlist starts on the top gradient, like the phone's create sheet
impl Default for CoverChoice {
    fn default() -> Self {
        CoverChoice::Generated(CoverStyle::GradientTop)
    }
}

// the picture something gets, it only borrows its links so working it out every frame allocates nothing
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Art<'s> {
    // one picture filling the shape, a song, album, artist or youtube playlist's own
    Picture(&'s str),
    // a picture someone picked for their playlist, kept as a file on this computer
    Custom(&'s str),
    // two to four song covers in a two by two grid, for a playlist of your own with nothing chosen
    Mosaic([Option<&'s str>; QUARTERS]),
    // drawn from the title and the top song's colours rather than stored as a picture
    Generated { style: CoverStyle, title: &'s str, seed: &'s str, artwork: Option<&'s str> },
    // liked songs, the colours of the last four liked covers blended corner to corner under a heart
    Liked([Option<&'s str>; QUARTERS]),
    // nothing to show, so the surface colour and a music note
    Placeholder,
}

impl<'s> Art<'s> {
    // the one picture that stands for this art, for the wash's colours and the page it opens to start on
    pub fn lead(self) -> Option<&'s str> {
        match self {
            Art::Picture(url) | Art::Custom(url) => Some(url),
            Art::Mosaic(urls) | Art::Liked(urls) => urls[0],
            Art::Generated { artwork, .. } => artwork,
            Art::Placeholder => None,
        }
    }
}

// the playlist page's three looks, picked in the phone's settings (PlaylistStyle)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PageStyle {
    #[default]
    Flow,
    Classic,
    Minimal,
}

// what the playlist page does with its cover, flow puts it in a band behind the list, classic frames it and minimal leaves it out
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageCover {
    pub band: bool,
    pub framed: bool,
    pub capsule: bool,
}

impl PageCover {
    // the collapsed bar's little cover, a circle in the capsule and a rounded square otherwise
    pub fn mini(self) -> Shape {
        if self.capsule {
            Shape::Round
        } else {
            Shape::Rounded(MINI_RADIUS)
        }
    }

    pub fn pill_radius(self, h: f32) -> f32 {
        if self.capsule {
            h * 0.5
        } else {
            PILL_RADIUS
        }
    }
}

// the phone's PlaylistDetailScaffold rules, generated pages (library lists, mixes) have no cover of their own and always get the capsule
pub fn page_cover(style: PageStyle, show_cover: bool, generated_page: bool) -> PageCover {
    PageCover {
        band: show_cover && (generated_page || style == PageStyle::Flow),
        framed: show_cover && !generated_page && style == PageStyle::Classic,
        capsule: generated_page || (show_cover && style == PageStyle::Minimal),
    }
}

// a youtube item's own picture, and artists get the same picture cut round by shape
pub fn item_art(item: &YTItem) -> Art<'_> {
    picture(item.thumbnail())
}

pub fn song_art(song: &SongItem) -> Art<'_> {
    picture(Some(&song.thumbnail))
}

// artists are round everywhere on the phone (home cards, search, the library's artist lists), the rest rounded squares
pub fn shape(item: &YTItem, radius: f32) -> Shape {
    if matches!(item, YTItem::Artist(_)) {
        Shape::Round
    } else {
        Shape::Rounded(radius)
    }
}

// a playlist of your own, what you chose wins, otherwise its first songs' covers (Playlist.kt's thumbnails)
pub fn playlist_art<'s>(choice: Option<&'s CoverChoice>, title: &'s str, id: &'s str, covers: &'s [String]) -> Art<'s> {
    let mut found = covers.iter().map(String::as_str).filter(|c| !c.is_empty());
    match choice {
        Some(CoverChoice::Picked(path)) => Art::Custom(path),
        Some(CoverChoice::Generated(style)) => Art::Generated { style: *style, title, seed: id, artwork: found.next() },
        None => grid_of(found),
    }
}

// the library's playlist summary already carries its first four songs' covers
pub fn summary_art<'s>(summary: &'s PlaylistSummary, choice: Option<&'s CoverChoice>) -> Art<'s> {
    playlist_art(choice, &summary.name, &summary.id, &summary.covers)
}

// liked songs newest first, the way the library hands them over
pub fn liked_art(liked: &[SongItem]) -> Art<'_> {
    let mut urls = [None; QUARTERS];
    for (slot, song) in urls.iter_mut().zip(liked.iter().filter(|s| !s.thumbnail.is_empty())) {
        *slot = Some(song.thumbnail.as_str());
    }
    Art::Liked(urls)
}

fn picture(url: Option<&str>) -> Art<'_> {
    match url.filter(|u| !u.is_empty()) {
        Some(url) => Art::Picture(url),
        None => Art::Placeholder,
    }
}

// none is the placeholder and one fills the tile, two or three still make the grid with their empty quarters plain like PlaylistThumbnail does
fn grid_of<'s>(covers: impl Iterator<Item = &'s str>) -> Art<'s> {
    let mut quarters = [None; QUARTERS];
    for (slot, url) in quarters.iter_mut().zip(covers) {
        *slot = Some(url);
    }
    match quarters {
        [None, ..] => Art::Placeholder,
        [Some(one), None, ..] => Art::Picture(one),
        _ => Art::Mosaic(quarters),
    }
}

// the art at w by h cut to its shape, sitting on the surface colour until its pictures land, and covers come cropped to fill so any box works
pub fn artwork<'a>(covers: &mut Covers<'_>, art: Art<'a>, shape: Shape, w: f32, h: f32) -> El<'a> {
    let tile = div().size(w, h).no_shrink().radius(shape.radius(w, h)).bg(surface()).clip();
    match art {
        Art::Picture(url) | Art::Custom(url) => tile.child_opt(covers.get(url, w, h).map(|p| image(p).size(w, h))),
        Art::Mosaic(quarters) => tile.children(quarters.into_iter().enumerate().map(|(i, url)| quarter(covers, url, i, w * 0.5, h * 0.5))),
        Art::Generated { .. } => generated(covers, tile, art, w, h),
        Art::Liked(urls) => liked(covers, tile, urls, w, h),
        Art::Placeholder => tile.center().child(note(w.min(h) * NOTE_SHARE)),
    }
}

// one quarter of the grid in the phone's order, top left, top right, bottom left, bottom right
fn quarter<'a>(covers: &mut Covers<'_>, url: Option<&str>, index: usize, w: f32, h: f32) -> El<'a> {
    let (top, left) = ((index / 2) as f32 * h, (index % 2) as f32 * w);
    let cell = div().absolute(Some(top), None, None, Some(left)).size(w, h);
    match url.and_then(|u| covers.get(u, w, h)) {
        Some(p) => cell.child(image(p).size(w, h)),
        None => cell.center().child(note(w.min(h) * NOTE_SHARE)),
    }
}

// dim, so it reads as nothing here rather than as a cover
fn note<'a>(size: f32) -> El<'a> {
    icon("music", size, Color::WHITE.with_alpha(0.6))
}

// liked songs' drawn cover, no picture of its own, just gradients from its songs' colours and a white heart
fn liked<'a>(covers: &mut Covers<'_>, tile: El<'a>, urls: [Option<&str>; QUARTERS], w: f32, h: f32) -> El<'a> {
    let colors = liked_colors(urls.map(|u| u.and_then(|u| swatch(covers, u))));
    let glow = paint(move |p, rect| paint_liked(p, rect, colors)).absolute(Some(0.0), None, None, Some(0.0)).size(w, h);
    tile.center().child(glow).child(icon("heart", w.min(h) * HEART_SHARE, Color::WHITE))
}

// their average under everything so no corner is bare, a glow out of each corner, and a soft dark rim that keeps the heart on top
fn paint_liked(p: &mut Painter<'_>, rect: Rect, colors: [Color; QUARTERS]) {
    p.scene.fill(rect, 0.0, average(&colors));
    let reach = rect.w.max(rect.h) * 0.9;
    for (color, (ax, ay)) in colors.into_iter().zip(LIKED_ANCHORS) {
        let center = (rect.x + rect.w * ax, rect.y + rect.h * ay);
        p.scene.fill(rect, 0.0, Fill::Radial { center, radius: (reach, reach), inner: color, outer: color.with_alpha(0.0), eased: true });
    }
    let rim = rect.w.max(rect.h) * 0.78;
    let middle = (rect.x + rect.w * 0.5, rect.y + rect.h * 0.5);
    p.scene.fill(rect, 0.0, Fill::Radial { center: middle, radius: (rim, rim), inner: Color::TRANSPARENT, outer: Color::BLACK.with_alpha(0.22), eased: false });
}

// the phone saves these as pictures, here they're drawn live from the same recipe so a rename or a new top song shows straight away
fn generated<'a>(covers: &mut Covers<'_>, tile: El<'a>, art: Art<'a>, w: f32, h: f32) -> El<'a> {
    let Art::Generated { style, title, seed, artwork } = art else { return tile };
    let colors = artwork.and_then(|url| swatch(covers, url)).map(Palette::from_color).unwrap_or_else(|| Palette::seeded(seed));
    let s = w.min(h);
    let (tile, ink) = match style {
        CoverStyle::Backdrop => (backdrop(covers, tile, colors, artwork, w, h), Color::WHITE),
        CoverStyle::Bloom => (gradient(tile, colors, w, h).child(bloom(colors.accent, s, w, h, false)).child(bloom(colors.accent, s, w, h, true)), INK_DARK),
        _ => (gradient(tile, colors, w, h), INK_DARK),
    };
    let title = title.trim();
    tile.child_if(!title.is_empty(), || cover_title(title, s, style == CoverStyle::GradientTop, ink))
}

// light in the top left corner to deep in the bottom right, the phone's middle stop is close enough to halfway that two stops do
fn gradient<'a>(tile: El<'a>, colors: Palette, w: f32, h: f32) -> El<'a> {
    let (light, deep) = (colors.light, colors.deep);
    let wash = paint(move |p, rect| p.scene.fill(rect, 0.0, Fill::Linear { from: (rect.x, rect.y), to: (rect.right(), rect.bottom()), start: light, end: deep }));
    tile.child(wash.absolute(Some(0.0), None, None, Some(0.0)).size(w, h))
}

// one of bloom's two big circles, centred on the middle of the left or right edge so they meet in the middle
fn bloom<'a>(accent: Color, s: f32, w: f32, h: f32, right: bool) -> El<'a> {
    let r = s * 0.56;
    let left = if right { w - r } else { -r };
    div()
        .absolute(Some(h * 0.5 - r), None, None, Some(left))
        .size(r * 2.0, r * 2.0)
        .radius(r)
        .bg_vertical(accent.lerp(Color::WHITE, 0.12), accent.lerp(Color::BLACK, 0.18))
}

// the top song's cover blurred and darkened under a fade to near black, or the palette's glows when there's no song yet
fn backdrop<'a>(covers: &mut Covers<'_>, tile: El<'a>, colors: Palette, artwork: Option<&str>, w: f32, h: f32) -> El<'a> {
    let full = |el: El<'a>| el.absolute(Some(0.0), None, None, Some(0.0)).size(w, h);
    let tile = tile.bg(colors.dark);
    let tile = match artwork.and_then(|url| covers.images.soft(covers.backend, url)) {
        // the phone's colour filter takes the picture down to about three fifths, which a black veil does without touching the image
        Some(soft) => tile.child(full(image(soft))).child(full(div().bg(Color::BLACK.with_alpha(0.38)))),
        None => {
            let spots = [(0.2, 0.25, colors.accent), (0.85, 0.4, colors.deep), (0.45, 0.95, colors.mid)];
            tile.child(full(paint(move |p, rect| {
                let reach = rect.w.max(rect.h) * 0.8;
                for (x, y, c) in spots {
                    let center = (rect.x + rect.w * x, rect.y + rect.h * y);
                    p.scene.fill(rect, 0.0, Fill::Radial { center, radius: (reach, reach), inner: c.with_alpha(0.78), outer: c.with_alpha(0.0), eased: false });
                }
            })))
        }
    };
    tile.child(full(div().bg_vertical(Color::BLACK.with_alpha(0.2), colors.dark.with_alpha(0.9))))
}

// the title at the top or the foot, up to three lines, sized with the cover the way the phone's 720 pixel picture is
fn cover_title<'a>(title: &'a str, s: f32, at_top: bool, ink: Color) -> El<'a> {
    let inset = s * 0.09;
    let (top, bottom) = if at_top { (Some(inset), None) } else { (None, Some(inset)) };
    col().absolute(top, None, bottom, Some(inset)).w(s * 0.78).child(text_raw(title, bold(s * 0.108, ink).tracking(-0.045).line_height(1.18).lines(3)))
}

// a drawn cover's colours, all one hue, light to deep is the gradient, accent the bloom and dark the backdrop's base (CoverPalette)
#[derive(Clone, Copy, Debug, PartialEq)]
struct Palette {
    light: Color,
    mid: Color,
    deep: Color,
    accent: Color,
    dark: Color,
}

impl Palette {
    // grey art stays grey, anything else is held between washed out and garish
    fn from_color(color: Color) -> Self {
        let (hue, sat, _) = hsl(color);
        let sat = if sat < 0.12 { sat } else { sat.clamp(0.38, 0.8) };
        let tone = |s: f32, l: f32| from_hsl(hue, s.clamp(0.0, 1.0), l);
        Self { light: tone(sat * 0.55, 0.94), mid: tone(sat * 0.75, 0.76), deep: tone(sat, 0.52), accent: tone(sat, 0.44), dark: tone(sat * 0.55, 0.07) }
    }

    // no song to take colours from yet, so a steady hue from the playlist's id, the very one the phone picks
    fn seeded(seed: &str) -> Self {
        let hue = (java_hash(seed) & 0x7fff_ffff) % 360;
        Self::from_color(from_hsl(hue as f32, 0.62, 0.5))
    }
}

// java's string hash over utf-16, so a playlist gets the same colour here as on the phone
fn java_hash(s: &str) -> i32 {
    s.encode_utf16().fold(0i32, |h, c| h.wrapping_mul(31).wrapping_add(c as i32))
}

// a cover's most telling colour from its 4 by 4 grid, asking for a small copy first when it hasn't been seen yet
fn swatch(covers: &mut Covers<'_>, url: &str) -> Option<Color> {
    if let Some(color) = covers.images.grid(url).and_then(vibrant) {
        return Some(color);
    }
    let _ = covers.get(url, SWATCH, SWATCH);
    None
}

// the cell leaning most to real colour and away from near black and white, scored the way LikedCoverColors scores swatches
fn vibrant(grid: &[f32]) -> Option<Color> {
    let score = |c: Color| {
        let (_, s, l) = hsl(c);
        (0.35 + s) * (1.15 - (l - 0.45).abs() * 1.6).max(0.1)
    };
    grid.chunks_exact(4)
        .map(|c| Color::rgba((c[0] / GRID_DIM).min(1.0), (c[1] / GRID_DIM).min(1.0), (c[2] / GRID_DIM).min(1.0), 1.0))
        .max_by(|a, b| score(*a).total_cmp(&score(*b)))
}

// the colours that were read, toned, with shades of them filling in when fewer than four could be read
fn liked_colors(read: [Option<Color>; QUARTERS]) -> [Color; QUARTERS] {
    let mut found = [Color::BLACK; QUARTERS];
    let mut n = 0;
    for c in read.into_iter().flatten() {
        found[n] = tone(c);
        n += 1;
    }
    if n == 0 {
        return LIKED_DEFAULT.map(Color::hex);
    }
    std::array::from_fn(|i| if i < n { found[i] } else { shade(found[i % n], if i % 2 == 0 { -0.08 } else { 0.07 }) })
}

// keeps the hue and evens out the rest so no cover shouts over the others, and a grey cover stays grey instead of turning red
fn tone(c: Color) -> Color {
    let (h, s, l) = hsl(c);
    let s = if s >= 0.08 { s.clamp(0.2, 0.58) } else { s };
    from_hsl(h, s, l.clamp(0.28, 0.5))
}

fn shade(c: Color, by: f32) -> Color {
    let (h, s, l) = hsl(c);
    from_hsl(h, s, (l + by).clamp(0.2, 0.58))
}

fn average(colors: &[Color; QUARTERS]) -> Color {
    let n = QUARTERS as f32;
    let sum = colors.iter().fold((0.0, 0.0, 0.0), |(r, g, b), c| (r + c.r, g + c.g, b + c.b));
    Color::rgba(sum.0 / n, sum.1 / n, sum.2 / n, 1.0)
}

// hue in degrees, saturation and lightness 0 to 1, the way android's ColorUtils works them out
fn hsl(c: Color) -> (f32, f32, f32) {
    let (max, min) = (c.r.max(c.g).max(c.b), c.r.min(c.g).min(c.b));
    let l = (max + min) * 0.5;
    let d = max - min;
    if d < 1e-5 {
        return (0.0, 0.0, l);
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs());
    let h = if max == c.r {
        ((c.g - c.b) / d).rem_euclid(6.0)
    } else if max == c.g {
        (c.b - c.r) / d + 2.0
    } else {
        (c.r - c.g) / d + 4.0
    };
    (h * 60.0, s, l)
}

fn from_hsl(h: f32, s: f32, l: f32) -> Color {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0).rem_euclid(2.0) - 1.0).abs());
    let m = l - c * 0.5;
    let (r, g, b) = match (h.rem_euclid(360.0) / 60.0) as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    Color::rgba(r + m, g + m, b + m, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use natki_core::youtube::models::{ArtistItem, PlaylistItem};

    fn covers(urls: &[&str]) -> Vec<String> {
        urls.iter().map(|u| u.to_string()).collect()
    }

    #[test]
    fn a_playlist_with_nothing_chosen_shows_its_songs() {
        assert_eq!(playlist_art(None, "Mix", "p", &covers(&[])), Art::Placeholder);
        assert_eq!(playlist_art(None, "Mix", "p", &covers(&["", "a"])), Art::Picture("a"));
        assert_eq!(playlist_art(None, "Mix", "p", &covers(&["a", "b"])), Art::Mosaic([Some("a"), Some("b"), None, None]));
        assert_eq!(playlist_art(None, "Mix", "p", &covers(&["a", "b", "c", "d", "e"])), Art::Mosaic([Some("a"), Some("b"), Some("c"), Some("d")]));
    }

    #[test]
    fn a_chosen_cover_wins_over_the_songs() {
        let songs = covers(&["a", "b"]);
        let picked = CoverChoice::Picked("/covers/p.webp".into());
        assert_eq!(playlist_art(Some(&picked), "Mix", "p", &songs), Art::Custom("/covers/p.webp"));
        let drawn = CoverChoice::Generated(CoverStyle::Bloom);
        let art = playlist_art(Some(&drawn), "Mix", "p", &songs);
        assert_eq!(art, Art::Generated { style: CoverStyle::Bloom, title: "Mix", seed: "p", artwork: Some("a") });
        assert_eq!(art.lead(), Some("a"));
    }

    #[test]
    fn artists_are_round_and_the_rest_rounded() {
        let artist = YTItem::Artist(ArtistItem { id: "a".into(), title: "A".into(), thumbnail: None, subtitle: None });
        let playlist = YTItem::Playlist(PlaylistItem { id: "p".into(), title: "P".into(), author: None, song_count_text: None, thumbnail: Some("t".into()) });
        assert_eq!(shape(&artist, 12.0), Shape::Round);
        assert_eq!(shape(&playlist, 12.0), Shape::Rounded(12.0));
        assert_eq!(Shape::Round.radius(138.0, 120.0), 60.0);
        assert_eq!(item_art(&artist), Art::Placeholder);
        assert_eq!(item_art(&playlist), Art::Picture("t"));
    }

    #[test]
    fn style_keys_match_the_phone() {
        for style in CoverStyle::ALL {
            assert_eq!(CoverStyle::from_key(style.key()), Some(style));
        }
        assert_eq!(CoverStyle::from_key("gt"), Some(CoverStyle::GradientTop));
        assert_eq!(CoverChoice::default(), CoverChoice::Generated(CoverStyle::GradientTop));
    }

    #[test]
    fn seeded_colours_follow_javas_hash() {
        assert_eq!(java_hash("abc"), 96354);
        assert_eq!(java_hash("polygenelubricants"), i32::MIN);
        let (hue, _, _) = hsl(Palette::seeded("abc").deep);
        assert!((hue - 234.0).abs() < 1.0, "{hue}");
    }

    #[test]
    fn grey_art_makes_a_grey_palette() {
        let p = Palette::from_color(Color::rgba(0.5, 0.5, 0.5, 1.0));
        assert!(hsl(p.deep).1 < 0.12);
        let p = Palette::from_color(Color::rgba(0.9, 0.1, 0.1, 1.0));
        assert!((hsl(p.deep).1 - 0.8).abs() < 0.01 && (hsl(p.light).2 - 0.94).abs() < 0.01);
    }

    #[test]
    fn hsl_goes_there_and_back() {
        for c in [Color::rgba(0.2, 0.6, 0.4, 1.0), Color::rgba(0.9, 0.3, 0.7, 1.0), Color::rgba(0.1, 0.1, 0.8, 1.0)] {
            let (h, s, l) = hsl(c);
            let back = from_hsl(h, s, l);
            assert!((back.r - c.r).abs() < 1e-4 && (back.g - c.g).abs() < 1e-4 && (back.b - c.b).abs() < 1e-4, "{c:?} {back:?}");
        }
    }

    #[test]
    fn liked_fills_in_what_it_couldnt_read() {
        assert_eq!(liked_colors([None; 4]), LIKED_DEFAULT.map(Color::hex));
        let red = Color::rgba(0.9, 0.1, 0.1, 1.0);
        let colors = liked_colors([None, Some(red), None, None]);
        assert_eq!(colors[0], tone(red));
        for c in &colors[1..] {
            let l = hsl(*c).2;
            assert!((0.2..=0.58).contains(&l) && *c != colors[0]);
        }
    }

    #[test]
    fn the_liveliest_cell_is_picked() {
        let mut grid = [0.4f32, 0.4, 0.4, 1.0].repeat(16);
        grid[20..24].copy_from_slice(&[0.7, 0.1, 0.1, 1.0]);
        let c = vibrant(&grid).unwrap();
        assert!(c.r > 0.8 && c.g < 0.2, "{c:?}");
    }

    #[test]
    fn page_styles_place_the_cover_like_the_phone() {
        assert_eq!(page_cover(PageStyle::Flow, true, false), PageCover { band: true, framed: false, capsule: false });
        assert_eq!(page_cover(PageStyle::Classic, true, false), PageCover { band: false, framed: true, capsule: false });
        assert_eq!(page_cover(PageStyle::Minimal, true, false), PageCover { band: false, framed: false, capsule: true });
        let generated = page_cover(PageStyle::Classic, false, true);
        assert!(generated.capsule && !generated.band && !generated.framed);
        assert_eq!(generated.mini(), Shape::Round);
        assert_eq!(page_cover(PageStyle::Flow, true, false).mini(), Shape::Rounded(MINI_RADIUS));
    }
}
