// runtime palette, colours and measurements in one place, so every screen uses the same numbers

// the whole palette is here even where nothing native uses a colour yet
#![allow(dead_code)]

use crate::gfx::{Color, TextStyle, Weight};
use std::cell::Cell;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub bg: Color,
    pub panel: Color,
    pub surface: Color,
    pub surface_hover: Color,
    pub pill_active: Color,
    pub switch_on: Color,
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
    // new Natki default: deep obsidian surfaces with cool periwinkle accent
    pub const OBSIDIAN: Self = Self {
        bg: Color::hex(0x09090d),
        panel: Color::hex(0x111217),
        surface: Color::hex(0x191b22),
        surface_hover: Color::hex(0x232630),
        pill_active: Color::hex(0x2a2e3d),
        switch_on: Color::hex(0x2a2e3d),
        border_subtle: Color::WHITE.with_alpha(0.07),
        border_glass: Color::WHITE.with_alpha(0.11),
        text: Color::hex(0xf4f5f8),
        text_secondary: Color::WHITE.with_alpha(0.68),
        text_tertiary: Color::WHITE.with_alpha(0.52),
        accent: Color::hex(0xa7b8ff),
        accent_ink: Color::hex(0x0c0e16),
        glass_tint: Color::rgba(17.0 / 255.0, 18.0 / 255.0, 23.0 / 255.0, 0.78),
    };

    // classic neutral monochrome fallback
    pub const MONOCHROME: Self = Self {
        bg: Color::BLACK,
        panel: Color::hex(0x101012),
        surface: Color::hex(0x18181b),
        surface_hover: Color::hex(0x222226),
        pill_active: Color::hex(0x2e2e32),
        switch_on: Color::hex(0x2e2e32),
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
            switch_on: self.switch_on.lerp(other.switch_on, t),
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
            switch_on: pill_active,
            ..self
        }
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
pub fn switch_on() -> Color { palette().switch_on }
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
pub const GUTTER: f32 = PAGE_PAD_X;

pub const RAIL_X: f32 = 10.0;
pub const RAIL_W: f32 = 52.0;
pub const CONTENT_X: f32 = 88.0;
pub const CONTENT_X_RAIL_HIDDEN: f32 = 52.0;

// the quick hover and colour fades
pub const HOVER: f32 = 0.16;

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

// body text is inter semibold, scaled with size-aware tracking
pub fn font(size: f32, color: Color) -> TextStyle {
    TextStyle::new(size, Weight::SemiBold, color).tracking(default_tracking(size))
}

pub fn bold(size: f32, color: Color) -> TextStyle {
    TextStyle::new(size, Weight::Bold, color).tracking(default_tracking(size))
}

// editorial display voice for hero headings, desk greetings, and numbered shelf titles
pub fn display(size: f32, color: Color) -> TextStyle {
    TextStyle::new(size, Weight::Bold, color).display().tracking(-0.048).line_height(1.08)
}

// technical monospace voice for codecs, source badges, timestamps, and shelf indices
pub fn mono(size: f32, color: Color) -> TextStyle {
    TextStyle::new(size, Weight::SemiBold, color).mono().tracking(0.02)
}

#[cfg(test)]
mod tests {
    use super::*;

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
