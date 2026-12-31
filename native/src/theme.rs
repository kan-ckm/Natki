// runtime palette, colours and measurements in one place, so every screen uses the same numbers

use crate::gfx::{Color, TextStyle, Weight};
use std::cell::Cell;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub bg: Color,
    pub panel: Color,
    pub surface: Color,
    pub surface_hover: Color,
    pub pill_active: Color,
    pub border_subtle: Color,
    pub border_glass: Color,
    pub text: Color,
    pub text_secondary: Color,
    pub text_tertiary: Color,
    pub accent: Color,
    pub accent_ink: Color,
    pub glass_tint: Color,
}

impl Palette {
    // the default, dark volcanic glass with a clear blue in it so it can't be mistaken for monochrome
    pub const OBSIDIAN: Self = Self {
        bg: Color::hex(0x090b13),
        panel: Color::hex(0x111422),
        surface: Color::hex(0x191d2e),
        surface_hover: Color::hex(0x292f47),
        pill_active: Color::hex(0x2b324d),
        border_subtle: Color::WHITE.with_alpha(0.07),
        border_glass: Color::WHITE.with_alpha(0.11),
        text: Color::hex(0xf4f5f8),
        text_secondary: Color::WHITE.with_alpha(0.68),
        text_tertiary: Color::WHITE.with_alpha(0.52),
        accent: Color::hex(0xa7b8ff),
        accent_ink: Color::hex(0x0c0e16),
        glass_tint: Color::rgba(17.0 / 255.0, 20.0 / 255.0, 34.0 / 255.0, 0.78),
    };

    // classic neutral monochrome fallback
    pub const MONOCHROME: Self = Self {
        bg: Color::BLACK,
        panel: Color::hex(0x101012),
        surface: Color::hex(0x18181b),
        surface_hover: Color::hex(0x28282e),
        pill_active: Color::hex(0x2e2e32),
        border_subtle: Color::WHITE.with_alpha(0.06),
        border_glass: Color::WHITE.with_alpha(0.08),
        text: Color::WHITE,
        text_secondary: Color::WHITE.with_alpha(0.68),
        text_tertiary: Color::WHITE.with_alpha(0.52),
        accent: Color::hex(0xe4e4e7),
        accent_ink: Color::hex(0x09090b),
        glass_tint: Color::rgba(16.0 / 255.0, 16.0 / 255.0, 18.0 / 255.0, 0.80),
    };

    pub const DEFAULT: Self = Self::OBSIDIAN;

    pub fn lerp(self, other: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        Self {
            bg: self.bg.lerp(other.bg, t),
            panel: self.panel.lerp(other.panel, t),
            surface: self.surface.lerp(other.surface, t),
            surface_hover: self.surface_hover.lerp(other.surface_hover, t),
            pill_active: self.pill_active.lerp(other.pill_active, t),
            border_subtle: self.border_subtle.lerp(other.border_subtle, t),
            border_glass: self.border_glass.lerp(other.border_glass, t),
            text: self.text.lerp(other.text, t),
            text_secondary: self.text_secondary.lerp(other.text_secondary, t),
            text_tertiary: self.text_tertiary.lerp(other.text_tertiary, t),
            accent: self.accent.lerp(other.accent, t),
            accent_ink: self.accent_ink.lerp(other.accent_ink, t),
            glass_tint: self.glass_tint.lerp(other.glass_tint, t),
        }
    }

    // lifts cover art hue/saturation into a high-contrast dark-UI accent without muddying surfaces
    pub fn with_cover_accent(self, cover: Color) -> Self {
        let (h, s, _l) = rgb_to_hsl(cover.r, cover.g, cover.b);
        let ns = if s < 0.08 { s } else { s.clamp(0.35, 0.68) };
        let nl = 0.74;
        let (r, g, b) = hsl_to_rgb(h, ns, nl);
        let accent = Color::rgba(r, g, b, 1.0);
        let pill_active = self.pill_active.lerp(accent, 0.16);
        Self {
            accent,
            accent_ink: Color::hex(0x0c0e16),
            pill_active,
            ..self
        }
    }

    // the whole app dyed in the cover's hue, each part as dark as it was so text reads the same on every cover.
    // a grey cover makes it grey
    pub fn with_cover(self, cover: Color) -> Self {
        let (hue, sat, _) = rgb_to_hsl(cover.r, cover.g, cover.b);
        let strength = (sat / 0.25).min(1.0);
        let dye = |c: Color, most: f32| {
            let (_, _, light) = rgb_to_hsl(c.r, c.g, c.b);
            let (r, g, b) = hsl_to_rgb(hue, most * strength, light);
            // yellow and green look brighter than blue at the same lightness, so it's evened out by eye
            let seen = |r: f32, g: f32, b: f32| 0.2126 * r.powf(2.2) + 0.7152 * g.powf(2.2) + 0.0722 * b.powf(2.2);
            let even = (seen(c.r, c.g, c.b) / seen(r, g, b).max(1e-6)).powf(1.0 / 2.2);
            Color::rgba((r * even).min(1.0), (g * even).min(1.0), (b * even).min(1.0), c.a)
        };
        Self {
            bg: dye(self.bg, 0.40),
            panel: dye(self.panel, 0.36),
            surface: dye(self.surface, 0.33),
            surface_hover: dye(self.surface_hover, 0.31),
            // a step darker, for the accent mixed into it below
            pill_active: dye(self.pill_active.lerp(Color::BLACK, 0.15), 0.34),
            glass_tint: dye(self.glass_tint, 0.36),
            ..self
        }
        .with_cover_accent(cover)
    }

    // between two palettes with the accent and what lies under it each on its own way
    pub fn cross(self, other: Self, ground: f32, accent: f32) -> Self {
        let lead = self.lerp(other, accent);
        Self { accent: lead.accent, accent_ink: lead.accent_ink, ..self.lerp(other, ground) }
    }
}

fn rgb_to_hsl(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let (r, g, b) = (r.clamp(0.0, 1.0), g.clamp(0.0, 1.0), b.clamp(0.0, 1.0));
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) * 0.5;
    let d = max - min;
    if d < 1e-5 {
        return (0.0, 0.0, l);
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs()).max(1e-5);
    let h = if (max - r).abs() < 1e-5 {
        ((g - b) / d).rem_euclid(6.0)
    } else if (max - g).abs() < 1e-5 {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    } * 60.0;
    (h, s.clamp(0.0, 1.0), l)
}

fn hsl_to_rgb(h: f32, s: f32, l: f32) -> (f32, f32, f32) {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0).rem_euclid(2.0) - 1.0).abs());
    let (r1, g1, b1) = match ((h.rem_euclid(360.0)) as u32) / 60 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c * 0.5;
    ((r1 + m).clamp(0.0, 1.0), (g1 + m).clamp(0.0, 1.0), (b1 + m).clamp(0.0, 1.0))
}

thread_local! {
    static PALETTE: Cell<Palette> = const { Cell::new(Palette::OBSIDIAN) };
    static PANEL_RAD: Cell<f32> = const { Cell::new(14.0) };
}

pub fn palette() -> Palette {
    PALETTE.with(Cell::get)
}

pub fn set_palette(p: Palette) {
    PALETTE.with(|cell| cell.set(p));
}

pub fn panel_radius() -> f32 {
    PANEL_RAD.with(Cell::get)
}

pub fn set_panel_radius(r: f32) {
    PANEL_RAD.with(|cell| cell.set(r.clamp(0.0, 22.0)));
}

#[inline]
pub fn bg() -> Color { palette().bg }
#[inline]
pub fn panel() -> Color { palette().panel }
#[inline]
pub fn surface() -> Color { palette().surface }
#[inline]
pub fn surface_hover() -> Color { palette().surface_hover }
#[inline]
pub fn pill_active() -> Color { palette().pill_active }
#[inline]
pub fn border_subtle() -> Color { palette().border_subtle }
#[inline]
pub fn border_glass() -> Color { palette().border_glass }
#[inline]
pub fn text_color() -> Color { palette().text }
#[inline]
pub fn text_secondary() -> Color { palette().text_secondary }
#[inline]
pub fn text_tertiary() -> Color { palette().text_tertiary }
#[inline]
pub fn accent() -> Color { palette().accent }
#[inline]
pub fn accent_ink() -> Color { palette().accent_ink }
#[inline]
pub fn glass_tint() -> Color { palette().glass_tint }

// tier-1 surface frosted glass
pub const GLASS_BLUR: f32 = 18.0;
pub const GLASS_SATURATION: f32 = 1.2;

// tier-2 floating control glass with stronger optical blur & curved-edge refraction
pub const DOCK_GLASS_BLUR: f32 = 28.0;
pub const DOCK_GLASS_SATURATION: f32 = 1.45;

// 3-pane / seamless shell measurements
pub const OUTER_GAP: f32 = 8.0;
pub const PANEL_RADIUS: f32 = 14.0;
pub const RAIL_W_COMPACT: f32 = 60.0;
pub const RAIL_W_EXPANDED: f32 = 216.0;
pub const BOTTOM_BAR_H: f32 = 68.0;
pub const DOCK_H: f32 = 74.0;
pub const RIGHT_PANE_W: f32 = 328.0;
pub const PAGE_PAD_X: f32 = 24.0;
pub const PAGE_PAD_TOP: f32 = 20.0;

// the quick hover and colour fades
pub const HOVER: f32 = 0.18;

// size-aware tracking keeps small Vietnamese diacritics legible while keeping display titles tight
fn default_tracking(size: f32) -> f32 {
    if size <= 14.0 {
        0.0
    } else if size < 22.0 {
        -0.015
    } else {
        -0.035
    }
}

// listeners found the small text hard to read, so it's drawn a step larger than asked: a full pixel up to 14, less and
// less up to 20, and titles stay as they are. nothing is drawn under SMALLEST
const SMALLEST: f32 = 10.5;
fn readable(size: f32) -> f32 {
    (size + ((20.0 - size) / 6.0).clamp(0.0, 1.0)).max(SMALLEST)
}

// body text is inter semibold, scaled with size-aware tracking
pub fn font(size: f32, color: Color) -> TextStyle {
    let size = readable(size);
    TextStyle::new(size, Weight::SemiBold, color).tracking(default_tracking(size))
}

pub fn bold(size: f32, color: Color) -> TextStyle {
    let size = readable(size);
    TextStyle::new(size, Weight::Bold, color).tracking(default_tracking(size))
}

// exactly the size asked for, for words that belong to a picture and shrink with it
pub fn drawn(size: f32, weight: Weight, color: Color) -> TextStyle {
    TextStyle::new(size, weight, color).tracking(default_tracking(size))
}

// editorial display voice for hero headings, desk greetings, and numbered shelf titles
pub fn display(size: f32, color: Color) -> TextStyle {
    TextStyle::new(readable(size), Weight::Bold, color).display().tracking(-0.048).line_height(1.08)
}

// technical monospace voice for codecs, source badges, timestamps, and shelf indices
pub fn mono(size: f32, color: Color) -> TextStyle {
    TextStyle::new(readable(size), Weight::SemiBold, color).mono().tracking(0.02)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_text_grows_and_titles_do_not() {
        assert_eq!(readable(8.5), SMALLEST);
        assert_eq!(readable(12.0), 13.0);
        assert_eq!(readable(28.0), 28.0);
        // a larger size asked for never comes out smaller
        let sizes: Vec<f32> = (16..60).map(|n| readable(n as f32 * 0.5)).collect();
        assert!(sizes.windows(2).all(|w| w[0] <= w[1]));
    }

    #[test]
    fn palette_lerp_endpoints_and_midpoint() {
        let a = Palette::OBSIDIAN;
        let b = Palette::MONOCHROME;
        assert_eq!(a.lerp(b, 0.0), a);
        assert_eq!(a.lerp(b, 1.0), b);
        let mid = a.lerp(b, 0.5);
        assert!((mid.bg.r - (a.bg.r + b.bg.r) * 0.5).abs() < 1e-4);
        assert!((mid.accent.b - (a.accent.b + b.accent.b) * 0.5).abs() < 1e-4);
    }

    // the two dark looks were once a few steps apart and picking one seemed to do nothing
    #[test]
    fn obsidian_reads_blue_next_to_monochrome() {
        let blue = |c: Color| (c.b - c.r) * 255.0;
        let (a, b) = (Palette::OBSIDIAN, Palette::MONOCHROME);
        for (o, m) in [(a.bg, b.bg), (a.panel, b.panel), (a.surface, b.surface), (a.pill_active, b.pill_active)] {
            assert!(blue(o) - blue(m) >= 9.5, "{o:?} is too close to {m:?}");
        }
    }

    #[test]
    fn any_cover_dyes_the_app_and_text_still_reads() {
        let light = |c: Color| {
            let lin = |v: f32| if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
            0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b)
        };
        let contrast = |a: Color, b: Color| (light(a).max(light(b)) + 0.05) / (light(a).min(light(b)) + 0.05);
        for hue in (0..360).step_by(15) {
            let (r, g, b) = hsl_to_rgb(hue as f32, 0.8, 0.3);
            let p = Palette::OBSIDIAN.with_cover(Color::rgba(r, g, b, 1.0));
            for under in [p.bg, p.panel, p.surface, p.surface_hover, p.pill_active] {
                let soft = under.lerp(Color::WHITE, p.text_secondary.a);
                assert!(contrast(p.text, under) > 7.0 && contrast(soft, under) > 4.5, "hue {hue} on {under:?}");
                // on the picked pill the accent only colours an icon, which needs 3 and not 4.5
                let least = if under == p.pill_active { 3.0 } else { 4.5 };
                assert!(contrast(p.accent, under) > least, "accent at hue {hue} on {under:?}");
            }
            assert!(contrast(p.accent, p.accent_ink) > 4.5, "ink at hue {hue}");
        }
        let grey = Palette::OBSIDIAN.with_cover(Color::hex(0x444444));
        assert!((grey.bg.r - grey.bg.b).abs() < 1e-3 && (grey.surface.r - grey.surface.b).abs() < 1e-3);
    }

    #[test]
    fn cover_accent_keeps_high_contrast_lightness_and_tints_pill() {
        let dark_red = Color::hex(0x3a0508);
        let p = Palette::OBSIDIAN.with_cover_accent(dark_red);
        let (_h, s, l) = rgb_to_hsl(p.accent.r, p.accent.g, p.accent.b);
        assert!((0.67..=0.81).contains(&l), "expected legible lightness, got {l}");
        assert!((0.34..=0.69).contains(&s), "expected balanced saturation, got {s}");
        assert_eq!(p.accent_ink, Color::hex(0x0c0e16));
        assert_ne!(p.pill_active, Palette::OBSIDIAN.pill_active);
    }
}
