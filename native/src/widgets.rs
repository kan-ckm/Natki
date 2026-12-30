// the small pieces every screen shares, like button feel, icon buttons, toggle switches, sliders and text fields

use crate::gfx::{Color, Rect};
use crate::theme::{accent, accent_ink, bold, border_glass, border_subtle, font, panel, pill_active, surface, surface_hover, text_color, text_secondary, text_tertiary, HOVER};
use crate::ui::{div, droplet, icon, id, id_at, paint, row, sub, text, x_for_cursor, Curve, DropletStyle, El, Id, Ui};

// buttons grow a little under the pointer and shrink a little while held
pub fn bounce(ui: &mut Ui, me: Id, hover: f32, press: f32) -> f32 {
    let target = if ui.pressed(me) {
        press
    } else if ui.hovered(me) {
        hover
    } else {
        1.0
    };
    ui.anim(sub(me, 1), target, 0.3, Curve::Ios)
}

// 0 to 1 as the pointer comes onto the box, over a quick hover fade
pub fn hover(ui: &mut Ui, me: Id) -> f32 {
    let on = ui.hovered(me);
    let dur = if ui.animations { HOVER } else { 0.0 };
    ui.anim(sub(me, 2), if on { 1.0 } else { 0.0 }, dur, Curve::Ease)
}

// the natki mark in its own colours. its svg only holds the light tones, so tinting it like an icon turns the face
// dark on a pale surface and stains it with the accent, the shape behind keeps the dark parts dark anywhere
pub fn logo<'a>(size: f32, alpha: f32) -> El<'a> {
    div()
        .size(size, size)
        .no_shrink()
        .child(icon("natkiShape", size, Color::hex(0x09090d).with_alpha(alpha)).absolute(Some(0.0), None, None, Some(0.0)))
        .child(icon("natki", size, Color::WHITE.with_alpha(0.94 * alpha)).absolute(Some(0.0), None, None, Some(0.0)))
}

pub fn coming_soon_pill<'a>() -> El<'a> {
    row()
        .px(9.0)
        .py(3.0)
        .radius(999.0)
        .bg(pill_active())
        .stroke(1.0, border_subtle())
        .no_shrink()
        .child(text("Coming soon", bold(11.0, text_tertiary()).lines(1)))
}

// a round icon button, dim at rest and white under the pointer with a faint disc behind it
pub fn icon_button<'a>(ui: &mut Ui, me: Id, name: &'static str, glyph: (f32, f32), size: f32, rest: f32) -> El<'a> {
    let h = hover(ui, me);
    let press = bounce(ui, me, 1.0, 0.88);
    row()
        .id(me)
        .size(size, size)
        .radius(size * 0.5)
        .center()
        .no_shrink()
        .bg(surface_hover().with_alpha(h))
        .scale(press)
        .child(icon(name, glyph.0, text_color().with_alpha(rest + (1.0 - rest) * h)).size(glyph.0, glyph.1))
}

// an ios style pill switch, 44 by 26, themed to the active palette accent when enabled
pub fn toggle_switch<'a>(ui: &mut Ui, me: Id, on: bool) -> El<'a> {
    let dur = if ui.animations { 0.26 } else { 0.0 };
    let t = ui.flag(sub(me, 10), on, dur);
    let track = surface_hover().lerp(accent(), t);
    let knob = text_secondary().lerp(text_color(), 0.55).lerp(accent_ink(), t);
    let thumb = div()
        .size(20.0, 20.0)
        .radius(10.0)
        .bg(knob)
        .shadow(1.0, 4.0, Color::BLACK.with_alpha(0.28))
        .absolute(Some(3.0), None, None, Some(3.0 + 18.0 * t));
    div()
        .size(44.0, 26.0)
        .radius(13.0)
        .no_shrink()
        .bg(track)
        .stroke(1.0, border_subtle().with_alpha(border_subtle().a * (1.0 - t)))
        .child(thumb)
}

// a horizontal slider that gives back its element, plus the new value while it's dragged or clicked
pub fn slider<'a>(ui: &mut Ui, me: Id, value: f32, min: f32, max: f32, step: f32) -> (El<'a>, Option<f32>) {
    let mut updated = None;
    let span = (max - min).max(1e-6);
    if ui.dragging(me) || ui.clicked(me) {
        if let (Some(r), Some((px, _))) = (ui.rect(me), ui.input.pointer) {
            let frac = ((px - (r.x + 8.0)) / (r.w - 16.0).max(1.0)).clamp(0.0, 1.0);
            let mut v = min + frac * span;
            if step > 0.0 {
                v = (v / step).round() * step;
            }
            v = v.clamp(min, max);
            if (v - value).abs() > 1e-4 {
                updated = Some(v);
            }
        }
    }
    let shown = updated.unwrap_or(value);
    let frac = ((shown - min) / span).clamp(0.0, 1.0);
    let h = hover(ui, me);
    let active = if ui.dragging(me) { 1.0 } else { h };
    let track = div()
        .absolute(Some(10.0), Some(8.0), None, Some(8.0))
        .h(4.0)
        .radius(2.0)
        .bg(surface_hover())
        .clip()
        .child(div().absolute(Some(0.0), None, Some(0.0), Some(0.0)).w_pct(frac).bg(accent()));
    // thumb positioned via an invisible spacer so percentage placement matches the track cleanly
    let thumb_size = 16.0 + 2.0 * active;
    let thumb_wrap = div()
        .absolute(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .pad(0.0, 8.0, 0.0, 8.0)
        .child(
            row()
                .w_full()
                .h_full()
                .align_center()
                .child(div().w_pct(frac).h(1.0))
                .child(
                    div()
                        .size(thumb_size, thumb_size)
                        .radius(thumb_size * 0.5)
                        .no_shrink()
                        .offset(-thumb_size * 0.5, 0.0)
                        .bg(accent().lerp(text_color(), 0.25))
                        .shadow(2.0, 6.0, Color::BLACK.with_alpha(0.42)),
                ),
        );
    let el = div().id(me).w_full().h(24.0).child(track).child(thumb_wrap);
    (el, updated)
}

#[derive(Clone, Copy)]
pub struct TextFieldOpts<'a> {
    pub placeholder: &'a str,
    pub max_len: usize,
    pub digits_only: bool,
    pub font_size: f32,
    pub height: f32,
    pub radius: f32,
    pub px: f32,
    pub icon_size: f32,
    pub border: bool,
    pub tracking: f32,
    pub icon: Option<&'static str>,
    pub clearable: bool,
    pub masked: bool,
    pub bg: Option<Color>,
}

impl<'a> Default for TextFieldOpts<'a> {
    fn default() -> Self {
        Self {
            placeholder: "",
            max_len: 80,
            digits_only: false,
            font_size: 13.5,
            height: 40.0,
            radius: 20.0,
            px: 14.0,
            icon_size: 14.0,
            border: true,
            tracking: -0.02,
            icon: None,
            clearable: false,
            masked: false,
            bg: None,
        }
    }
}

// a one line pill shaped text field
pub fn text_field<'a>(ui: &mut Ui, me: Id, value: &mut String, opts: TextFieldOpts<'_>) -> (El<'a>, bool, bool) {
    let clear_id = sub(me, 77);
    let mut cleared = false;
    if opts.clearable && ui.clicked(clear_id) {
        value.clear();
        ui.clear_preedit();
        ui.focus(me);
        cleared = true;
    }
    let (edited, submitted) = ui.edit_text(me, value, opts.max_len, opts.digits_only);
    let focused = ui.is_focused(me);
    let preedit = if focused { ui.ime_preedit().to_string() } else { String::new() };
    let focus_t = ui.flag(sub(me, 11), focused, 0.18);
    let cursor = ui.text_cursor(me, value);
    let selection = ui.text_selection(me, value);
    let layout_cell = ui.text_field_layout(me);
    let h = hover(ui, me);
    let bg = match opts.bg {
        Some(c) => Color::rgba(
            (c.r + 0.04 * focus_t + 0.02 * h * (1.0 - focus_t)).min(1.0),
            (c.g + 0.04 * focus_t + 0.02 * h * (1.0 - focus_t)).min(1.0),
            (c.b + 0.04 * focus_t + 0.02 * h * (1.0 - focus_t)).min(1.0),
            (c.a + 0.05 * focus_t + 0.025 * h * (1.0 - focus_t)).min(1.0),
        ),
        None => surface().lerp(surface_hover(), (0.45 * h * (1.0 - focus_t) + 0.75 * focus_t).min(1.0)),
    };
    let caret_on = focused && preedit.is_empty() && (((ui.text_blink_since(me) * 2.0) as i32) % 2 == 0);
    let has_preedit = !preedit.is_empty();
    let masked = opts.masked;
    let value_owned = value.clone();
    let display_owned = if masked {
        "•".repeat(value_owned.chars().count())
    } else {
        value_owned.clone()
    };
    let placeholder_owned = if value_owned.is_empty() && preedit.is_empty() {
        crate::i18n::tr(opts.placeholder.into()).into_owned()
    } else {
        String::new()
    };
    let fg = text_color();
    let sel_bg = accent().with_alpha(0.32);
    let placeholder_fg = text_tertiary().lerp(text_secondary(), focus_t);
    let font_size = opts.font_size;
    let tracking = opts.tracking;

    let content = paint(move |p, rect| {
        let unwrapped = font(font_size, fg).tracking(tracking);
        let line_h = p.text.measure("Ag", &unwrapped).1.max(font_size * 1.2);
        let text_y = rect.y + (rect.h - line_h) * 0.5;
        let caret_h = (font_size * 1.18).min(rect.h - 6.0).max(10.0);
        let caret_y = rect.y + (rect.h - caret_h) * 0.5;

        let stops = if display_owned.is_empty() {
            vec![(0, 0.0)]
        } else if masked {
            let raw_stops = p.text.char_x_stops(&display_owned, &unwrapped);
            let orig_bytes: Vec<usize> = value_owned
                .char_indices()
                .map(|(b, _)| b)
                .chain(std::iter::once(value_owned.len()))
                .collect();
            raw_stops
                .into_iter()
                .zip(orig_bytes)
                .map(|((_, x), orig_b)| (orig_b, x))
                .collect()
        } else {
            p.text.char_x_stops(&display_owned, &unwrapped)
        };
        let total_w = stops.last().map_or(0.0, |(_, x)| *x);

        let mut scroll_x = if focused { layout_cell.borrow().scroll_x } else { 0.0 };
        if !focused {
            scroll_x = 0.0;
        } else {
            let max_scroll = (total_w - rect.w + 4.0).max(0.0);
            let focus_x = if preedit.is_empty() {
                x_for_cursor(&stops, cursor)
            } else {
                let range = selection.clone().unwrap_or(cursor..cursor);
                let prefix = if masked { "•".repeat(value_owned[..range.start].chars().count()) } else { value_owned[..range.start].to_string() };
                let suffix = if masked { "•".repeat(value_owned[range.end..].chars().count()) } else { value_owned[range.end..].to_string() };
                let combined = format!("{prefix}{preedit}{suffix}");
                let pre_stops = p.text.char_x_stops(&combined, &unwrapped);
                x_for_cursor(&pre_stops, prefix.len() + preedit.len())
            };
            let max_pre_scroll = if preedit.is_empty() {
                max_scroll
            } else {
                let range = selection.clone().unwrap_or(cursor..cursor);
                let prefix = if masked { "•".repeat(value_owned[..range.start].chars().count()) } else { value_owned[..range.start].to_string() };
                let suffix = if masked { "•".repeat(value_owned[range.end..].chars().count()) } else { value_owned[range.end..].to_string() };
                let combined = format!("{prefix}{preedit}{suffix}");
                let pre_w = p.text.measure(&combined, &unwrapped).0;
                (pre_w - rect.w + 4.0).max(0.0)
            };
            if focus_x < scroll_x + 2.0 {
                scroll_x = (focus_x - 2.0).max(0.0);
            } else if focus_x > scroll_x + rect.w - 4.0 {
                scroll_x = focus_x - rect.w + 4.0;
            }
            scroll_x = scroll_x.clamp(0.0, max_pre_scroll);
        }

        {
            let mut layout = layout_cell.borrow_mut();
            layout.text_x = rect.x;
            layout.text_w = rect.w;
            layout.scroll_x = scroll_x;
            layout.stops = stops.clone();
        }

        p.scene.push_clip(rect, 0.0);
        if !preedit.is_empty() {
            let range = selection.clone().unwrap_or(cursor..cursor);
            let prefix = if masked { "•".repeat(value_owned[..range.start].chars().count()) } else { value_owned[..range.start].to_string() };
            let suffix = if masked { "•".repeat(value_owned[range.end..].chars().count()) } else { value_owned[range.end..].to_string() };
            let combined = format!("{prefix}{preedit}{suffix}");
            let pre_stops = p.text.char_x_stops(&combined, &unwrapped);
            let px0 = rect.x + x_for_cursor(&pre_stops, prefix.len()) - scroll_x;
            let px1 = rect.x + x_for_cursor(&pre_stops, prefix.len() + preedit.len()) - scroll_x;
            p.scene.text(p.text, &combined, rect.x - scroll_x, text_y, &unwrapped);
            p.scene.fill(Rect::new(px0, text_y + line_h - 1.5, (px1 - px0).max(1.0), 1.5), 0.0, fg.with_alpha(0.65));
        } else if value_owned.is_empty() {
            let ph_style = font(font_size, placeholder_fg).tracking(0.0).lines(1).wrap(rect.w + 0.01);
            p.scene.text(p.text, &placeholder_owned, rect.x, text_y, &ph_style);
            if caret_on {
                p.scene.fill(Rect::new(rect.x, caret_y, 1.5, caret_h), 0.75, fg);
            }
        } else {
            if let Some(sel) = &selection {
                let x0 = rect.x + x_for_cursor(&stops, sel.start) - scroll_x;
                let x1 = rect.x + x_for_cursor(&stops, sel.end) - scroll_x;
                if x1 > x0 {
                    p.scene.fill(Rect::new(x0, caret_y - 1.0, x1 - x0, caret_h + 2.0), 3.0, sel_bg);
                }
            }
            if focused {
                p.scene.text(p.text, &display_owned, rect.x - scroll_x, text_y, &unwrapped);
            } else {
                let elided = unwrapped.clone().lines(1).wrap(rect.w + 0.01);
                p.scene.text(p.text, &display_owned, rect.x, text_y, &elided);
            }
            if caret_on && selection.is_none() {
                let caret_x = (rect.x + x_for_cursor(&stops, cursor) - scroll_x).clamp(rect.x, (rect.right() - 1.5).max(rect.x));
                p.scene.fill(Rect::new(caret_x, caret_y, 1.5, caret_h), 0.75, fg);
            }
        }
        p.scene.pop_clip();
    })
    .grow(1.0)
    .min_w(0.0)
    .h_full();
    let mut field = row()
        .id(me)
        .w_full()
        .h(opts.height)
        .radius(opts.radius)
        .px(opts.px)
        .gap(10.0)
        .align_center()
        .bg(bg);
    if opts.border {
        field = field.stroke(1.0, border_subtle().lerp(border_glass(), focus_t));
    }
    if let Some(ic) = opts.icon {
        field = field.child(icon(ic, opts.icon_size, text_tertiary().lerp(text_color(), 0.45 * focus_t)));
    }
    field = field.child(content);
    if opts.clearable && (!value.is_empty() || has_preedit) {
        field = field.child(icon_button(ui, clear_id, "close", (11.0, 11.0), 22.0, 0.7));
    }
    (field, edited || cleared, submitted)
}

// grouped single-row capsule filter bar with a sliding liquid droplet active indicator
pub fn filter_capsule<'a>(ui: &mut Ui, prefix: &'static str, labels: &[&'static str], active: usize) -> El<'a> {
    let active_id = (active < labels.len()).then(|| id_at(prefix, active));
    let drop = droplet(ui, id(prefix), active_id, None, DropletStyle::subtle(999.0));
    let mut strip = row()
        .self_start()
        .wrap()
        .p(4.0)
        .gap(4.0)
        .radius(999.0)
        .bg(panel())
        .stroke(1.0, border_subtle())
        .child(drop.layer);
    for (i, label) in labels.iter().enumerate() {
        let me = id_at(prefix, i);
        let on = i == active;
        let on_t = ui.active_t(me, on);
        let lit = hover(ui, me);
        let press = bounce(ui, me, 1.0, 0.97);
        let bg = if on && !drop.active_drawn {
            pill_active()
        } else if on {
            Color::TRANSPARENT
        } else {
            surface_hover().with_alpha(lit * (1.0 - on_t))
        };
        strip = strip.child(
            row()
                .id(me)
                .h(30.0)
                .px(14.0)
                .radius(999.0)
                .center()
                .no_shrink()
                .bg(bg)
                .scale(press)
                .child(text(*label, bold(13.0, text_secondary().lerp(text_color(), on_t.max(lit * 0.5))))),
        );
    }
    strip
}
