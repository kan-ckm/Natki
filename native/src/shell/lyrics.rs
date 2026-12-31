// the phone's lyrics (LyricsGlowLine, LyricsScreen, LyricsStagger) for the right pane and the full player, with anchored scaling, a springy rise and swell per letter, a trailing agsl bloom, linger on exit and click to seek

use super::lyrics_anim::{
    backing_presence, settled_swell, split_line, sweep_head, InterludeState, KaraokeFrame, LineMotion, LineParts, WordSpan, ACTIVE_SCALE,
    BACKING_SCALE, BLOOM_LAG_CHARS, BLOOM_RADIUS_PX, BLOOM_SPAN_CHARS, BLOOM_STRENGTH, BLUR_SECS, DEFAULT_SCALE, DROP_EM,
    HELD_LIFT_EM, HELD_ZOOM, INTERLUDE_SECS, LOOK_SECS, PAST_ALPHA, PAST_SCALE, RECENTER_SECS, RESTING_ALPHA, REST_GLOW, SOFT,
    UNSUNG_ALPHA, UPCOMING_ALPHA, UPCOMING_SCALE,
};
use super::LyricsState;
use crate::gfx::{Align, Color, GlyphAt, GlyphLook, Layer, Rect, RuntimeShader};
use crate::theme::{bold, font, mono, text_secondary};
use crate::ui::{col, damped_step, div, paint, sub, text, text_raw, text_paint, Curve, El, Id, Painter, Ui};
use natki_core::lyrics::models::{LyricLine, LyricWord, Lyrics, Ruby};
use std::borrow::Cow;
use std::rc::Rc;

// lines this far from the sung one animate one by one, and further out they share one blur layer per side
const NEAR: i32 = 2;
const MAX_NEAR_BLUR: f32 = 1.15;
const MAX_FAR_BLUR: f32 = 2.4;

fn inactive_blurs(blur_step: f32, enabled: bool) -> (f32, f32) {
    if !enabled {
        return (0.0, 0.0);
    }
    ((blur_step * 0.5).min(MAX_NEAR_BLUR), blur_step.min(MAX_FAR_BLUR))
}

// after someone scrolls the lyrics themselves, they're left alone and kept sharp for this long (IdleRecenterDelayMs)
const HANDS_OFF: f32 = 3.5;

// with edge fade on, rows fade out over this share of the view at the top and this share at the bottom
const EDGE_TOP: f32 = 0.32;
const EDGE_BOTTOM: f32 = 0.46;
// never quite zero, since a fully clear box isn't laid out and would never learn where it is again
const EDGE_FLOOR: f32 = 0.002;

// rows below the sung line trail 55ms more per row (up to nine rows)
const STAGGER_PER_ROW: f32 = 0.055;
const STAGGER_ROWS: usize = 9;

// how one place shows the lyrics, its scroll view, size, spacing, blur, bloom shader and the user's preferences
pub(crate) struct LyricsLook {
    pub view: Id,
    pub size: f32,
    pub gap: f32,
    // css order, top, right, bottom, left
    pub pad: (f32, f32, f32, f32),
    // how far down the view the sung line rests
    pub follow_at: f32,
    // how much each step away from the sung line blurs, in scene units
    pub blur_step: f32,
    pub blur_enabled: bool,
    pub high_bloom: bool,
    pub romanize: bool,
    pub animations: bool,
    pub bloom_shader: Option<Rc<RuntimeShader>>,
    // rows fade out softly toward the view's top and bottom instead of running to its edges
    pub edge_fade: bool,
    // restrained mode for very small miniplayer viewports (no blur/bloom/stagger lag, gentler scale)
    pub compact: bool,
}

// the auto scroll in flight and each row's trail behind it, kept between frames
#[derive(Default)]
struct Follow {
    line: Option<usize>,
    from: f32,
    to: f32,
    start: f32,
    // how far each row trails its place, and how fast it's catching up
    lags: Vec<(f32, f32)>,
    // the scroll the rows were drawn at last frame, since their rects are a frame old
    drawn_at: f32,
    // whether someone was scrolling by hand last frame, so letting go starts a fresh glide back
    held: bool,
}

fn line_id(look: &LyricsLook, i: usize) -> Id {
    sub(look.view, 1000 + i as u64)
}

fn follow_id(look: &LyricsLook) -> Id {
    sub(look.view, 1)
}

pub(super) fn visible(lines: &[LyricLine]) -> impl Iterator<Item = &LyricLine> {
    lines.iter().filter(|l| !l.text.trim().is_empty())
}

// which line is being sung among the lines that have words, none for lyrics that aren't timed
pub(crate) fn sung_line(state: &LyricsState, position: f64) -> Option<usize> {
    let LyricsState::Found(found) = state else { return None };
    if !found.is_synced {
        return None;
    }
    Some(visible(&found.lines).enumerate().take_while(|(_, l)| l.time <= position).map(|(i, _)| i).last().unwrap_or(0))
}

// the words of the line being sung, for a one line peek at the lyrics from outside them
pub(crate) fn sung_text(state: &LyricsState, position: f64) -> Option<&str> {
    let LyricsState::Found(found) = state else { return None };
    let i = sung_line(state, position)?;
    visible(&found.lines).nth(i).map(|l| l.text.as_str())
}

// checks if the user clicked any synced lyric line so playback can jump straight to that timestamp
pub(crate) fn clicked_time(ui: &Ui, look: &LyricsLook, state: &LyricsState) -> Option<f64> {
    let LyricsState::Found(found) = state else { return None };
    if !found.is_synced {
        return None;
    }
    for (i, line) in visible(&found.lines).enumerate() {
        if ui.clicked(line_id(look, i)) {
            return Some(line.time.max(0.0));
        }
    }
    None
}

// prevents single-line snaps when view_h shrinks below ~12 lines in very small miniplayer windows
fn follow_jump_threshold(view_h: f32, font_size: f32) -> f32 {
    (view_h * 0.8).max(font_size * 12.0)
}

// glides the sung line to where the look wants it on the phone's recenter curve, rows below holding back and catching up one after another
pub(crate) fn follow(ui: &mut Ui, look: &LyricsLook, state: &LyricsState, sung: Option<usize>) {
    let rows = match state {
        LyricsState::Found(found) => visible(&found.lines).count(),
        _ => 0,
    };
    let (now, dt) = (ui.time(), ui.dt().clamp(0.0, 0.064));
    let hands_off = ui.scrolled_recently(look.view, HANDS_OFF);
    let offset = ui.scroll_offset(look.view);
    let place = sung.and_then(|s| Some((s, ui.rect(line_id(look, s))?, ui.rect(look.view)?)));
    let mut f = std::mem::take(ui.memory::<Follow>(follow_id(look)));
    if look.compact {
        f.lags.clear();
    } else {
        f.lags.resize(rows, (0.0, 0.0));
    }

    let let_go = f.held && !hands_off;
    f.held = hands_off;

    let jump_threshold = place.map_or(0.0, |(_, _, view)| follow_jump_threshold(view.h, look.size));
    let retarget_eps = if look.compact { 6.0 } else { 2.0 };
    let recenter_secs = if look.compact { 0.42 } else { RECENTER_SECS };

    if let Some((sung, line, view)) = place {
        let lag = f.lags.get(sung).map_or(0.0, |l| l.0);
        let target = (line.y - lag - view.y + f.drawn_at - view.h * look.follow_at).max(0.0);
        // a far jump snaps, but never while someone is reading elsewhere, and letting go glides back instead
        let jump = !hands_off && !let_go && (!look.animations || f.line.is_none() || (target - offset).abs() > jump_threshold);
        if f.line != Some(sung) || (target - f.to).abs() > retarget_eps || let_go {
            f.from = if jump { target } else { offset };
            f.to = target;
            f.start = now;
            f.line = Some(sung);
            if jump {
                f.lags.iter_mut().for_each(|l| *l = (0.0, 0.0));
                ui.scroll_to(look.view, target);
            }
        }
        if !hands_off {
            let u = if !look.animations { 1.0 } else { ((now - f.start) / recenter_secs).clamp(0.0, 1.0) };
            let v = f.from + (f.to - f.from) * Curve::Recenter.at(u);
            let moved = v - offset;
            // the chain trail is for stepping a line or two, a long glide back would stretch the rows apart
            let short = (f.to - f.from).abs() < jump_threshold;
            if moved.abs() > 0.01 {
                ui.scroll_to(look.view, v);
                if look.animations && short && !look.compact {
                    // rows below the sung line stay where they were for a moment, so the list follows through like a chain
                    for lag in f.lags.iter_mut().skip(sung + 1).take(STAGGER_ROWS * 2) {
                        lag.0 += moved;
                    }
                }
            }
            if u < 1.0 {
                ui.keep_moving();
            }
        }
    }

    let anchor = f.line.unwrap_or(0);
    let mut busy = false;
    for (row, (lag, v)) in f.lags.iter_mut().enumerate() {
        if *lag == 0.0 && *v == 0.0 {
            continue;
        }
        let k = row.saturating_sub(anchor).clamp(1, STAGGER_ROWS) as f32;
        let (next, next_v) = damped_step(*lag, *v, 0.0, STAGGER_PER_ROW * k, dt);
        if next.abs() < 0.3 && next_v.abs() < 4.0 {
            (*lag, *v) = (0.0, 0.0);
        } else {
            (*lag, *v) = (next, next_v);
            busy = true;
        }
    }
    if busy {
        ui.keep_moving();
    }
    f.drawn_at = ui.scroll_offset(look.view);
    *ui.memory::<Follow>(follow_id(look)) = f;
}

// now is the smoothed playhead in seconds, so the sweep moves every frame instead of stepping with the audio
pub(crate) fn view<'a>(ui: &mut Ui, state: &'a LyricsState, sung: Option<usize>, look: &LyricsLook, now: f64) -> El<'a> {
    let (t, r, b, l) = look.pad;
    let note = |words: &'static str| col().grow(1.0).pad(t, r, b, l).child(text(words, font(look.size * 0.6, text_secondary()).line_height(1.4)));
    let found = match state {
        LyricsState::Nothing => return note("Pick a song to see its lyrics here."),
        LyricsState::Finding => return note("Finding the lyrics..."),
        LyricsState::Missing => return note("There aren't any lyrics for this one yet."),
        LyricsState::Found(found) => found,
    };
    let lines: Vec<&'a LyricLine> = visible(&found.lines).collect();
    let (parts, mirrored) = split_lines(ui, look.view, found, &lines);
    let lags: Vec<f32> = ui.memory::<Follow>(follow_id(look)).lags.iter().map(|l| l.0).collect();
    let lag = |i: usize| lags.get(i).copied().unwrap_or(0.0);
    let size = look.size;
    let words = || bold(size, Color::WHITE).line_height(1.24).tracking(-0.01);
    let r_size = (size * 0.44).clamp(12.0, 22.0);
    let roman_style = || font(r_size, Color::WHITE).line_height(1.28).tracking(-0.01);
    // japanese and chinese readings sit under their own words, so they never also come as a line underneath
    let roman_text = |line: &'a LyricLine| -> Option<&'a str> {
        if !look.romanize || !line.ruby.is_empty() {
            return None;
        }
        line.sub_line.as_deref().map(str::trim).filter(|s| !s.is_empty())
    };
    // what a line shows as its main text, the line itself or its lead when a backing vocal was taken out of it
    let lead_of = |i: usize, line: &'a LyricLine| -> Cow<'a, str> {
        if parts[i].split() {
            Cow::Owned(parts[i].lead.text.clone())
        } else {
            Cow::Borrowed(line.text.as_str())
        }
    };
    let plain_line = |i: usize, line: &'a LyricLine| -> El<'a> {
        let side = side_of(line, mirrored);
        let shown = lead_of(i, line);
        if let Some(rd) = readings_for(&parts[i], size, look.romanize) {
            return read_line(shown, roomy(words(), &rd).align(side), rd);
        }
        let base = text(shown, words().align(side)).w_full().min_w(0.0);
        let mut cell = col().w_full().min_w(0.0).child(base);
        if let Some(r) = roman_text(line) {
            cell = cell.child(text_raw(r, font(r_size, Color::WHITE.with_alpha(0.66)).line_height(1.28).tracking(-0.01).align(side)).w_full().min_w(0.0).margin(6.0, 0.0, 0.0, 0.0));
        }
        cell
    };
    let list = col().scroll_y(look.view).no_scrollbar().w_full().min_w(0.0).grow(1.0).min_h(0.0).gap(look.gap).pad(t, r, b, l);

    // untimed lyrics have no sung line, so they all sit plainly
    let Some(sung) = sung else {
        let rows = lines.iter().enumerate().map(|(i, line)| col().id(line_id(look, i)).w_full().min_w(0.0).child(plain_line(i, line)).opacity(0.82));
        return list.children(rows).child(credit(found.provider_name.as_str()));
    };

    // while the user manually scrolls, hold every line sharp so they can read anywhere in the song
    let hold_sharp = ui.scrolled_recently(look.view, HANDS_OFF);
    let blur_on = look.blur_enabled && !hold_sharp && !look.compact;
    let (near_blur, far_blur) = inactive_blurs(look.blur_step, blur_on);
    let anim_dur = |d: f32| if look.animations { d } else { 0.0 };
    let dt = ui.dt().clamp(0.0, 0.064);

    let (active_scale, upcoming_scale, past_scale, default_scale) = if look.compact {
        (1.02, 0.99, 0.97, 0.98)
    } else {
        (ACTIVE_SCALE, UPCOMING_SCALE, PAST_SCALE, DEFAULT_SCALE)
    };
    let bloom_shader = if look.compact { None } else { look.bloom_shader.clone() };

    // lines past the blur's reach share one layer at the furthest blur on each side
    let make_far = |alpha: f32| {
        let c = col().w_full().min_w(0.0).gap(look.gap);
        if far_blur > 0.05 {
            c.layer(Layer::new(Rect::default()).blur(far_blur).opacity(alpha))
        } else {
            c.opacity(alpha)
        }
    };
    let (mut before, mut after) = (make_far(PAST_ALPHA), make_far(RESTING_ALPHA));
    let (mut any_before, mut any_after) = (false, false);
    let mut near = Vec::new();
    let drop = if look.compact { 0.0 } else { DROP_EM * size };
    let word_synced = found.sync_raw >= 3;

    for (i, line) in lines.iter().copied().enumerate() {
        let d = i as i32 - sung as i32;
        let me = line_id(look, i);
        let side = side_of(line, mirrored);
        let pivot_x = pivot_of(side);
        let waiting = if d > 0 { drop } else { 0.0 };
        let interlude = interlude_after(ui, look, &lines, i, now);
        let edge = edge_alpha(ui, look, me, d.abs() <= NEAR);
        let is_hovered = !look.compact && ui.hovered(me);
        let resting = |scale: f32, dy: f32| {
            let h_boost = if is_hovered { 0.25 } else { 0.0 };
            let tag = is_hovered.then(|| {
                let s = line.time.max(0.0) as u64;
                text_raw(format!("{}:{:02}", s / 60, s % 60), mono(10.5, Color::WHITE.with_alpha(0.72)).lines(1))
                    .absolute(Some(4.0), Some(0.0), None, None)
            });
            col()
                .id(me)
                .w_full()
                .min_w(0.0)
                .scale(scale)
                .pivot(pivot_x, 0.5)
                .offset(0.0, dy)
                .opacity((edge + h_boost).min(1.0))
                .child(plain_line(i, line))
                .child_opt(tag)
        };
        if d < -NEAR {
            before = before.child(resting(past_scale, lag(i)));
            any_before = true;
            continue;
        }
        if d > NEAR {
            after = after.child(resting(default_scale, lag(i) + waiting)).child_opt(interlude);
            any_after = true;
            continue;
        }

        // the phone's resting targets, scale and alpha run 600ms and blur 350ms, all on FastOutSlowIn
        let (target_alpha, target_scale, target_blur) = match d {
            0 => (1.0, active_scale, 0.0),
            1 => (UPCOMING_ALPHA, upcoming_scale, near_blur),
            -1 => (PAST_ALPHA, past_scale, near_blur),
            _ if d < 0 => (PAST_ALPHA, past_scale, far_blur),
            _ => (RESTING_ALPHA, default_scale, far_blur),
        };
        let alpha = ui.anim(sub(me, 1), target_alpha, anim_dur(LOOK_SECS), Curve::FastOutSlowIn);
        let blur = ui.anim(sub(me, 2), target_blur, anim_dur(BLUR_SECS), Curve::FastOutSlowIn);
        let scale = ui.anim(sub(me, 3), target_scale, anim_dur(LOOK_SECS), Curve::FastOutSlowIn);
        // waveAmplitude eases out over 600ms when a line finishes singing so swell and glow linger off instead of snapping
        let wave_amp = ui.anim(sub(me, 4), if d == 0 { 1.0 } else { 0.0 }, anim_dur(LOOK_SECS), Curve::FastOutSlowIn);

        let part = &parts[i];
        let line_end = line.end.or_else(|| lines.get(i + 1).map(|n| n.time)).unwrap_or(line.time + 4.0);
        // a backing vocal opens while its own words are sung, even after the main line has moved on
        let backing_pres = part.backing.as_ref().map_or(0.0, |bl| backing_presence(bl.time, bl.end.unwrap_or(line_end), now));
        let settled = (alpha - target_alpha).abs() < 0.005
            && (blur - target_blur).abs() < 0.05
            && (scale - target_scale).abs() < 0.002
            && wave_amp < 0.01
            && backing_pres < 0.01;
        if d == -NEAR && settled {
            before = before.child(resting(past_scale, lag(i)));
            any_before = true;
            continue;
        }
        if d == NEAR && settled {
            after = after.child(resting(default_scale, lag(i) + waiting)).child_opt(interlude);
            any_after = true;
            continue;
        }

        let lead_text = lead_of(i, line);
        let stay_karaoke = d == 0 || wave_amp > 0.01;
        let main_body = if stay_karaoke {
            let mem = ui.memory::<LineMotion>(sub(me, 5));
            let frame = KaraokeFrame::step(mem, &part.lead, &lead_text, now, word_synced, d == 0, wave_amp, dt, look.animations);
            if mem.busy {
                ui.keep_moving();
            }
            let rd = readings_for(part, size, look.romanize);
            let style = rd.as_ref().map_or_else(words, |rd| roomy(words(), rd));
            sung_words(lead_text, SungLook {
                    side,
                    style,
                    row_scale: scale,
                    bloom_shader: bloom_shader.clone(),
                    high_bloom: look.high_bloom,
                    glow: !look.compact,
                    readings: rd,
                }, frame).w_full().min_w(0.0)
        } else if let Some(rd) = readings_for(part, size, look.romanize) {
            read_line(lead_text, roomy(words(), &rd).align(side), rd).w_full().min_w(0.0)
        } else {
            text(lead_text, words().align(side)).w_full().min_w(0.0)
        };

        // the backing vocal sits smaller underneath, grows open from nothing as it starts, sweeps like the main line and folds away after
        let backing_el = part.backing.as_ref().filter(|_| backing_pres > 0.01).map(|bl| {
            let b_size = size * BACKING_SCALE;
            let b_side = if part.centered { Align::Center } else { side };
            let mem = ui.memory::<LineMotion>(sub(me, 6));
            let frame = KaraokeFrame::step(mem, bl, &bl.text, now, word_synced, true, backing_pres, dt, look.animations);
            if mem.busy {
                ui.keep_moving();
            }
            let body = sung_words(Cow::Owned(bl.text.clone()), SungLook {
                    side: b_side,
                    style: bold(b_size, Color::WHITE).line_height(1.2),
                    row_scale: scale,
                    bloom_shader: None,
                    high_bloom: false,
                    glow: false,
                    readings: None,
                }, frame);
            let wrap = div().w_full().margin(4.0 * backing_pres, 0.0, 0.0, 0.0).opacity(backing_pres).pivot(pivot_of(b_side), 0.0).child(body);
            // clipped only while it opens or folds, so a swelling word is never cut once it's fully there
            if backing_pres < 0.999 {
                wrap.max_h(b_size * 1.2 * 3.0 * backing_pres).clip()
            } else {
                wrap
            }
        });

        let y_shift = if stay_karaoke { lag(i) } else { lag(i) + waiting };
        // the reading under a sung line sweeps in step with it, while resting lines keep it plain
        let sub_reading = roman_text(line).map(|r| {
            if stay_karaoke {
                let rline = roman_line(line, r, line_end);
                let mem = ui.memory::<LineMotion>(sub(me, 7));
                let frame = KaraokeFrame::step(mem, &rline, r, now, word_synced, d == 0, wave_amp, dt, look.animations);
                if mem.busy {
                    ui.keep_moving();
                }
                sung_words(Cow::Borrowed(r), SungLook { side, style: roman_style(), row_scale: scale, bloom_shader: None, high_bloom: false, glow: false, readings: None }, frame).margin(6.0, 0.0, 0.0, 0.0).opacity(0.76 + 0.20 * wave_amp)
            } else {
                text_raw(r, font(r_size, Color::WHITE.with_alpha(0.66)).line_height(1.28).tracking(-0.01).align(side)).margin(6.0, 0.0, 0.0, 0.0)
            }
        });
        // every line fills the column, so a long line wraps at its edge and a side alignment has room to work
        let content = col().w_full().min_w(0.0).child(main_body).child_opt(sub_reading).child_opt(backing_el);
        let h_boost = if is_hovered { 0.22 } else { 0.0 };
        let edge = effective_edge_alpha(edge, wave_amp, hold_sharp);
        let mut row = col()
            .id(me)
            .w_full()
            .min_w(0.0)
            .scale(scale)
            .pivot(pivot_x, 0.5)
            .offset(0.0, y_shift)
            .opacity(row_opacity(alpha, edge, h_boost))
            .child(content)
            .child_opt((is_hovered && d != 0).then(|| {
                let s = line.time.max(0.0) as u64;
                text_raw(format!("{}:{:02}", s / 60, s % 60), mono(10.5, Color::WHITE.with_alpha(0.78)).lines(1))
                    .absolute(Some(4.0), Some(0.0), None, None)
            }));
        if blur > 0.05 {
            row = row.layer(Layer::new(Rect::default()).blur(blur));
        }
        near.push(row);
        if let Some(dots) = interlude {
            near.push(dots);
        }
    }
    let intro = intro_dots(ui, look, &lines, now);
    list.child_opt(intro).child_if(any_before, || before).children(near).child_if(any_after, || after).child(credit(found.provider_name.as_str()))
}

// the floor holds after a resting line's own dimness too. under it the row isn't placed, the next frame takes it for a new one at full strength, and the two alternate
fn row_opacity(alpha: f32, edge: f32, boost: f32) -> f32 {
    (alpha * edge + boost).clamp(EDGE_FLOOR, 1.0)
}

// how much a row shows where it sat last frame, eased out toward the view's edges, and a row not placed yet waits unless it's near the sung one
fn edge_alpha(ui: &Ui, look: &LyricsLook, me: Id, near: bool) -> f32 {
    if !look.edge_fade {
        return 1.0;
    }
    let (Some(view), Some(row)) = (ui.rect(look.view), ui.rect(me)) else { return if near { 1.0 } else { EDGE_FLOOR } };
    let y = (row.y + row.h * 0.5 - view.y) / view.h.max(1.0);
    let ease = |t: f32| t * t * (3.0 - 2.0 * t);
    (ease((y / EDGE_TOP).clamp(0.0, 1.0)) * ease(((1.0 - y) / EDGE_BOTTOM).clamp(0.0, 1.0))).max(EDGE_FLOOR)
}

// never fade out the actively sung line at the start/end of a song while auto-following; ease smoothly on wave_amp
fn effective_edge_alpha(raw_edge: f32, wave_amp: f32, hold_sharp: bool) -> f32 {
    if hold_sharp {
        raw_edge
    } else {
        raw_edge + (1.0 - raw_edge) * wave_amp.clamp(0.0, 1.0)
    }
}

// each line split once per set of lyrics rather than every frame, and whether the song reads right to left
#[derive(Default)]
struct SplitMemo {
    key: (usize, usize, usize),
    parts: Rc<Vec<LineParts>>,
    mirrored: bool,
}

pub(super) fn split_lines(ui: &mut Ui, view: Id, found: &Lyrics, lines: &[&LyricLine]) -> (Rc<Vec<LineParts>>, bool) {
    let words: usize = found.lines.iter().map(|l| l.words.len()).sum();
    let key = (found.lines.as_ptr() as usize, lines.len(), words);
    let memo = ui.memory::<SplitMemo>(sub(view, 3));
    if memo.key != key || memo.parts.len() != lines.len() {
        let parts = lines
            .iter()
            .enumerate()
            .map(|(i, l)| split_line(l, lines.get(i + 1).map_or(l.time + 4.0, |n| n.time)))
            .collect();
        memo.key = key;
        memo.parts = Rc::new(parts);
        memo.mirrored = right_to_left(lines);
    }
    (memo.parts.clone(), memo.mirrored)
}

// arabic, hebrew and persian lyrics read from the right edge, so their sides swap, like every other player shows them
fn right_to_left(lines: &[&LyricLine]) -> bool {
    let (mut rtl, mut letters) = (0usize, 0usize);
    for c in lines.iter().take(40).flat_map(|l| l.text.chars()).filter(|c| c.is_alphabetic()) {
        letters += 1;
        if matches!(c as u32, 0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF) {
            rtl += 1;
        }
    }
    letters > 0 && rtl * 2 > letters
}

fn credit<'a>(provider: &'a str) -> El<'a> {
    text(crate::i18n::tr(format!("Lyrics from {provider}").into()), font(12.0, text_secondary())).margin(10.0, 0.0, 0.0, 0.0)
}

// a line's side comes from the lyrics like the phone's alignmentFor, first voice left, a duet's second voice right, everyone in the middle, and right to left songs swap sides
fn side_of(line: &LyricLine, mirrored: bool) -> Align {
    let side = if line.is_group_voice {
        Align::Center
    } else if line.is_opposite_voice {
        Align::Right
    } else {
        Align::Left
    };
    match (mirrored, side) {
        (true, Align::Left) => Align::Right,
        (true, Align::Right) => Align::Left,
        _ => side,
    }
}

// lines grow from the edge they're anchored to, so a scaled line never slides off its side
fn pivot_of(side: Align) -> f32 {
    match side {
        Align::Left => 0.0,
        Align::Center => 0.5,
        Align::Right => 1.0,
    }
}

// a reading's timing, word for word when it has as many words as the line, otherwise following how far the line's own sweep has got
fn roman_line(line: &LyricLine, reading: &str, end: f64) -> LyricLine {
    let parts: Vec<String> = reading.split_whitespace().map(str::to_string).collect();
    let words = if line.words.is_empty() {
        spread(&parts, line.time, end)
    } else if parts.len() == line.words.len() {
        parts.iter().zip(&line.words).map(|(p, w)| LyricWord { text: p.clone(), start: w.start, end: w.end, space_after: true }).collect()
    } else {
        let weights: Vec<f64> = line.words.iter().map(|w| w.text.trim().chars().count().max(1) as f64).collect();
        let total: f64 = weights.iter().sum::<f64>().max(1.0);
        let time_at = |f: f64| {
            let mut acc = 0.0;
            for (w, weight) in line.words.iter().zip(&weights) {
                let share = weight / total;
                if f <= acc + share {
                    let u = ((f - acc) / share).clamp(0.0, 1.0);
                    return w.start + (w.end - w.start) * u;
                }
                acc += share;
            }
            line.words.last().map_or(end, |w| w.end)
        };
        let lens: Vec<f64> = parts.iter().map(|p| p.chars().count().max(1) as f64).collect();
        let all: f64 = lens.iter().sum::<f64>().max(1.0);
        let mut acc = 0.0;
        parts
            .iter()
            .zip(&lens)
            .map(|(p, l)| {
                let (a, b) = (acc / all, (acc + l) / all);
                acc += l;
                LyricWord { text: p.clone(), start: time_at(a), end: time_at(b), space_after: true }
            })
            .collect()
    };
    LyricLine::new(0, line.time, reading.to_string(), words, None, None, Some(end), None)
}

// words laid evenly over a stretch of time, by how many letters each has
fn spread(parts: &[String], start: f64, end: f64) -> Vec<LyricWord> {
    let lens: Vec<f64> = parts.iter().map(|p| p.chars().count().max(1) as f64).collect();
    let all: f64 = lens.iter().sum::<f64>().max(1.0);
    let span = (end - start).max(0.3);
    let mut at = start;
    parts
        .iter()
        .zip(&lens)
        .map(|(p, l)| {
            let d = span * l / all;
            at += d;
            LyricWord { text: p.clone(), start: at - d, end: at, space_after: true }
        })
        .collect()
}

// how a sung line is drawn
struct SungLook {
    side: Align,
    style: crate::gfx::TextStyle,
    row_scale: f32,
    bloom_shader: Option<Rc<RuntimeShader>>,
    high_bloom: bool,
    glow: bool,
    readings: Option<Readings>,
}

// the sung line and the one lingering out, with a springy rise and swell per letter, a thin glow behind the sweep and the phone's bloom on held notes
fn sung_words<'a>(lead: Cow<'a, str>, look: SungLook, frame: KaraokeFrame) -> El<'a> {
    let SungLook { side, style, row_scale, bloom_shader, high_bloom, glow, readings } = look;
    let style = style.align(side);
    let text_owned = lead.to_string();
    text_paint(lead, style, move |p, rect, style| {
        let size = style.size;
        // with readings each wrapped line keeps a row under it, so the words move up to the top of their line and the room is all below
        let shift = readings.as_ref().map_or(0.0, Readings::shift);
        let line_pitch = size * style.line_height;
        let dpi = p.scene.scale();
        let laid = frame.timed.then(|| p.text.layout(&text_owned, style, dpi));
        let centers = laid.as_deref().map(|l| word_centers(&frame.spans, l)).unwrap_or_default();
        let look = |g: &GlyphAt| {
            let l = glyph_look(&text_owned, &frame, size, &centers, g);
            GlyphLook { dy: l.dy - shift, ..l }
        };
        let bloom_val = (BLOOM_STRENGTH * frame.glow * frame.wave_amplitude).clamp(0.0, BLOOM_STRENGTH);
        let rest_val = if glow { REST_GLOW * frame.wave_amplitude } else { 0.0 };
        let pad = (size * 0.28).ceil();

        // one shader layer gives both glows and there's no layer at all while neither shows, the switch is invisible since both start from zero
        let glow_layer = if rest_val > 0.004 || (frame.timed && bloom_val > 0.01) {
            bloom_shader.as_ref().map(|shader| {
                let eff_scale = dpi * row_scale;
                let bounds = rect.outset(pad);
                let effect = shader
                    .effect()
                    .float2("layerSize", bounds.w * eff_scale, bounds.h * eff_scale)
                    .float("rest", rest_val)
                    .float("bloomR", BLOOM_RADIUS_PX * (size / 32.0).clamp(0.85, 1.35) * eff_scale)
                    .float("highQuality", if high_bloom { 1.0 } else { 0.0 })
                    .float("flowDir", 1.0);
                let effect = if let Some(laid) = laid.as_deref() {
                    let geom = bloom_geometry(&text_owned, &frame, laid, BloomSpace { size, pad, scale: eff_scale, lh: line_pitch, shift });
                    effect
                        .float("headX", geom.head_x)
                        .float("sweepX", geom.sweep_x)
                        .float("sweepMid", geom.sweep_mid)
                        .float("soft", geom.soft)
                        .float("pitch", geom.pitch)
                        .float("lineTop", geom.line_top)
                        .float("lineBottom", geom.line_bottom)
                        .float("lineStart", geom.line_start)
                        .float("prevTop", geom.prev_top)
                        .float("prevBottom", geom.prev_bottom)
                        .float("prevEnd", geom.prev_end)
                        .float("hasPrev", if geom.has_prev { 1.0 } else { 0.0 })
                        .float("bloom", bloom_val)
                        .float("bloomLag", BLOOM_LAG_CHARS * size * 0.52 * eff_scale)
                        .float("bloomSpan", BLOOM_SPAN_CHARS * size * 0.52 * eff_scale)
                } else {
                    // a line without word timing is lit all at once, so all of it glows
                    effect.float("allLit", 1.0)
                };
                Layer::new(bounds).shader(effect)
            })
        } else {
            None
        };

        if let Some(layer) = glow_layer {
            p.scene.push_layer(layer);
            p.scene.text_glyphs(p.text, &text_owned, rect.x, rect.y, style, look);
            p.scene.pop_layer();
        } else {
            p.scene.text_glyphs(p.text, &text_owned, rect.x, rect.y, style, look);
        }
        // each reading lights up as the sweep passes its word, the way the phone's ruby does
        if let Some(rd) = &readings {
            draw_readings(p, &text_owned, rect, style, rd, |start, end| reading_lit(&text_owned, &frame, start, end));
        }
    })
}

// the readings under one line's words, moved onto the text that's drawn, with their size and the room each wrapped line keeps for them
#[derive(Clone)]
pub(crate) struct Readings {
    tokens: Rc<[Ruby]>,
    size: f32,
    row: f32,
}

impl Readings {
    fn shift(&self) -> f32 {
        self.row * 0.5
    }
}

// a line's readings for its lead, or none to draw
fn readings_for(part: &LineParts, size: f32, on: bool) -> Option<Readings> {
    if !on || part.ruby.is_empty() {
        return None;
    }
    let reading = (size * 0.36).clamp(11.0, 20.0);
    Some(Readings { tokens: part.ruby.clone(), size: reading, row: reading * 1.2 + 2.0 })
}

// the line's own style with each wrapped line made taller by a row of readings
fn roomy(style: crate::gfx::TextStyle, rd: &Readings) -> crate::gfx::TextStyle {
    let extra = rd.row / style.size.max(1.0);
    let base = style.line_height;
    style.line_height(base + extra)
}

// a resting line with readings, its words at the top of each line and the readings dim underneath
fn read_line<'a>(shown: Cow<'a, str>, style: crate::gfx::TextStyle, rd: Readings) -> El<'a> {
    let owned = shown.to_string();
    text_paint(shown, style, move |p, rect, style| {
        let shift = rd.shift();
        let color = style.color;
        p.scene.text_glyphs(p.text, &owned, rect.x, rect.y, style, |_| GlyphLook { dy: -shift, ..GlyphLook::plain(color) });
        draw_readings(p, &owned, rect, style, &rd, |_, _| 0.0);
    })
}

// each reading centred under the characters it belongs to, kept inside the line's box, just below their baseline
fn draw_readings(p: &mut Painter<'_>, text: &str, rect: Rect, style: &crate::gfx::TextStyle, rd: &Readings, lit: impl Fn(usize, usize) -> f32) {
    let dpi = p.scene.scale();
    let laid = p.text.layout(text, style, dpi);
    let mut spots = Vec::with_capacity(rd.tokens.len());
    for token in rd.tokens.iter() {
        let mut line = None;
        let (mut lo, mut hi, mut base) = (f32::INFINITY, f32::NEG_INFINITY, 0.0f32);
        for g in laid.glyphs.iter().filter(|g| g.start >= token.start && g.start < token.end) {
            // a word that wraps keeps its reading on the line it starts on
            if *line.get_or_insert(g.line) != g.line {
                continue;
            }
            lo = lo.min(g.left);
            hi = hi.max(g.left + g.advance);
            base = g.y as f32 / dpi;
        }
        if line.is_some() && hi > lo {
            spots.push((token, lo, hi, base));
        }
    }
    for (token, lo, hi, base) in spots {
        let l = lit(token.start, token.end);
        let reading = font(rd.size, Color::WHITE.with_alpha(0.42 + 0.54 * l)).line_height(1.1).tracking(0.0);
        let w = p.text.layout(&token.text, &reading, dpi).width;
        let x = (rect.x + (lo + hi) * 0.5 - w * 0.5).clamp(rect.x, (rect.right() - w).max(rect.x));
        let y = rect.y + base - rd.shift() + style.size * 0.1;
        p.scene.text(p.text, &token.text, x, y, &reading);
    }
}

// how lit a reading is, how far the sweep has got through the letters of its word, faded with the line as it lingers out
fn reading_lit(text: &str, frame: &KaraokeFrame, start: usize, end: usize) -> f32 {
    if !frame.timed {
        return frame.wave_amplitude;
    }
    let (mut sum, mut count) = (0.0f32, 0u32);
    for (at, _) in text.get(start..end).into_iter().flat_map(str::char_indices) {
        let Some((wi, c)) = frame.locate(text, start + at) else { continue };
        let head = sweep_head(&frame.spans, wi, frame.now);
        sum += ((head + SOFT - c as f32) / (2.0 * SOFT)).clamp(0.0, 1.0);
        count += 1;
    }
    if count == 0 {
        0.0
    } else {
        sum / count as f32 * frame.wave_amplitude
    }
}

// where the glows go in the layer's own pixels, the bloom follows the head and the thin glow follows the sweep's lit edge
struct BloomGeom {
    head_x: f32,
    line_top: f32,
    line_bottom: f32,
    line_start: f32,
    prev_top: f32,
    prev_bottom: f32,
    prev_end: f32,
    has_prev: bool,
    sweep_x: f32,
    sweep_mid: f32,
    soft: f32,
    pitch: f32,
}

// the room a line of words has for its glow
struct BloomSpace {
    size: f32,
    pad: f32,
    scale: f32,
    lh: f32,
    shift: f32,
}

// lh is the distance from one wrapped line to the next, and shift how far the words were moved up inside it
fn bloom_geometry(text: &str, frame: &KaraokeFrame, laid: &crate::gfx::Laid, space: BloomSpace) -> BloomGeom {
    let BloomSpace { size, pad, scale, lh, shift } = space;
    let mut head_line = 0usize;
    let mut head_x_scene = 0.0f32;
    if let Some(w) = frame.spans.get(frame.head_word) {
        let target_char = frame.head_char_in_word.floor() as usize;
        let frac = frame.head_char_in_word - target_char as f32;
        let target_byte = text[w.start_byte..w.end_byte]
            .char_indices()
            .nth(target_char)
            .map(|(off, _)| w.start_byte + off)
            .unwrap_or(w.end_byte);
        if let Some(g) = laid.glyphs.iter().find(|g| g.start >= target_byte).or_else(|| laid.glyphs.last()) {
            head_line = g.line;
            head_x_scene = g.left + g.advance * frac;
        }
    }
    let line_bounds = |ln: usize| -> (f32, f32) {
        let mut lo = f32::INFINITY;
        let mut hi = 0.0f32;
        for g in &laid.glyphs {
            if g.line == ln {
                lo = lo.min(g.left);
                hi = hi.max(g.left + g.advance);
            }
        }
        if lo.is_finite() { (lo, hi) } else { (0.0, laid.width) }
    };
    let (cur_start, _) = line_bounds(head_line);
    let (has_prev, prev_end) = if head_line > 0 { (true, line_bounds(head_line - 1).1) } else { (false, 0.0) };
    let px = |v: f32| (v + pad) * scale;
    // the band the words fill in each wrapped line, and with readings the line is taller and the words sit at its top
    let band = size * 1.2;
    let top = |n: usize| n as f32 * lh + (lh - band) * 0.5 - shift;
    let (sweep_line, sweep_x) = sweep_edge(text, frame, laid).unwrap_or((head_line, head_x_scene));
    BloomGeom {
        sweep_x: px(sweep_x),
        sweep_mid: px(top(sweep_line) + band * 0.5),
        soft: SOFT * size * 0.52 * scale,
        pitch: lh * scale,
        head_x: px(head_x_scene),
        line_top: px(top(head_line) - band * if has_prev { 0.35 } else { 0.45 }),
        line_bottom: px(top(head_line) + band * 1.45),
        line_start: px(cur_start),
        prev_top: px(top(head_line.saturating_sub(1)) - band * 0.45),
        prev_bottom: px(top(head_line.saturating_sub(1)) + band * 1.25),
        prev_end: px(prev_end),
        has_prev,
    }
}

// the sweep's lit edge on the head word and which wrapped line it's on, past either end of the word before it starts and once it's done
fn sweep_edge(text: &str, frame: &KaraokeFrame, laid: &crate::gfx::Laid) -> Option<(usize, f32)> {
    let w = frame.spans.get(frame.head_word)?;
    let head = sweep_head(&frame.spans, frame.head_word, frame.now);
    let k = head.floor().clamp(0.0, (w.letters.max(1) - 1) as f32) as usize;
    let byte = text[w.start_byte..w.end_byte].char_indices().nth(k).map_or(w.start_byte, |(off, _)| w.start_byte + off);
    let g = laid.glyphs.iter().find(|g| g.start >= byte)?;
    Some((g.line, g.left + (head - k as f32) * g.advance))
}

// horizontal bounding center of each timed word per wrapped line, computed from laid glyphs
pub(super) fn word_centers(spans: &[WordSpan], laid: &crate::gfx::Laid) -> Vec<(usize, usize, f32)> {
    let mut bounds: Vec<(usize, usize, f32, f32)> = Vec::with_capacity(spans.len());
    for g in &laid.glyphs {
        let Some(wi) = spans.iter().rposition(|s| s.start_byte <= g.start && g.start < s.end_byte) else {
            continue;
        };
        let (lo, hi) = (g.left, g.left + g.advance);
        if let Some(entry) = bounds.iter_mut().find(|e| e.0 == wi && e.1 == g.line) {
            entry.2 = entry.2.min(lo);
            entry.3 = entry.3.max(hi);
        } else {
            bounds.push((wi, g.line, lo, hi));
        }
    }
    bounds.into_iter().map(|(wi, line, lo, hi)| (wi, line, (lo + hi) * 0.5)).collect()
}

pub(super) fn glyph_look(text: &str, frame: &KaraokeFrame, size: f32, word_centers: &[(usize, usize, f32)], g: &GlyphAt) -> GlyphLook {
    let dim = Color::WHITE.with_alpha(UNSUNG_ALPHA);
    if !frame.timed {
        // line synced lyrics, the whole line rises smoothly on a soft critically damped spring
        let dy = DROP_EM * size * (1.0 - frame.whole_rise) * frame.wave_amplitude;
        return GlyphLook { dy, ..GlyphLook::plain(Color::WHITE) };
    }
    let Some((wi, c_idx)) = frame.locate(text, g.start) else {
        return GlyphLook::plain(dim);
    };
    let w = &frame.spans[wi];
    let c = c_idx as f32;
    let head = sweep_head(&frame.spans, wi, frame.now);
    let lit = ((head + SOFT - c) / (2.0 * SOFT)).clamp(0.0, 1.0);
    let lit_end = ((head + SOFT - (c + 1.0)) / (2.0 * SOFT)).clamp(0.0, 1.0);
    let any_lit = lit > 0.001;

    let (rise, raw_swell) = frame.cells.get(w.cell_offset + c_idx).copied().unwrap_or((1.0, 0.0));
    let swell = settled_swell(raw_swell);
    let mean_swell = frame.mean_swell(wi);
    let scale = 1.0 + HELD_ZOOM * swell;
    // spread letters about each word's laid bounding center so wide and narrow glyphs keep their natural spacing
    let g_center = g.left + g.advance * 0.5;
    let word_center = word_centers
        .iter()
        .find(|&&(word_i, ln, _)| word_i == wi && ln == g.line)
        .map_or(g_center, |&(_, _, c)| c);
    let dx = (g_center - word_center) * HELD_ZOOM * mean_swell;
    let dy = DROP_EM * size * frame.wave_amplitude * (1.0 - rise) - HELD_LIFT_EM * size * swell;
    let base = GlyphLook { color: Color::WHITE, sweep: None, dx, dy, scale };
    if !any_lit {
        return GlyphLook { color: dim, ..base };
    }
    if lit >= 0.999 && lit_end >= 0.999 {
        return base;
    }
    let from = g.left + (head - SOFT - c) * g.advance;
    let to = g.left + (head + SOFT - c) * g.advance;
    GlyphLook { sweep: Some((from, to, dim)), ..base }
}

// the three dots in a long gap after line i, opening on spring and folding on the recenter curve
fn interlude_after<'a>(ui: &mut Ui, look: &LyricsLook, lines: &[&LyricLine], i: usize, now: f64) -> Option<El<'a>> {
    let line = lines[i];
    let next = lines.get(i + 1)?;
    let from = line.end.or_else(|| line.words.last().map(|w| w.end))?;
    dots(ui, look, sub(look.view, 5000 + i as u64), from, next.time, now)
}

fn intro_dots<'a>(ui: &mut Ui, look: &LyricsLook, lines: &[&LyricLine], now: f64) -> Option<El<'a>> {
    let first = lines.first()?;
    dots(ui, look, sub(look.view, 4999), 0.0, first.time, now)
}

fn dots<'a>(ui: &mut Ui, look: &LyricsLook, me: Id, from: f64, to: f64, now: f64) -> Option<El<'a>> {
    if to - from < INTERLUDE_SECS {
        return None;
    }
    let active = now >= from && now < to;
    let progress = (((now - from) / (to - from)) as f32).clamp(0.0, 1.0);
    let (ui_time, dt) = (ui.time(), ui.dt().clamp(0.0, 0.064));
    let frame = {
        let state = ui.memory::<InterludeState>(me);
        state.step(active, progress, ui_time, dt, look.animations)
    };
    if frame.busy {
        ui.keep_moving();
    }
    if frame.height_frac < 0.002 {
        return None;
    }
    let dot = look.size * 0.28;
    let bob_amp = look.size * 0.06;
    let painted = paint(move |p: &mut Painter<'_>, rect: Rect| {
        for k in 0..3 {
            let s = dot * frame.scales[k];
            if s < 0.2 {
                continue;
            }
            let cx = rect.x + dot * 0.6 + k as f32 * dot * 1.75;
            let cy = rect.y + rect.h * 0.5 + frame.bob_y[k] * bob_amp;
            if frame.glows[k] > 0.02 {
                let gs = s * (1.8 + 0.6 * frame.glows[k]);
                p.scene.soft(
                    Rect::new(cx - gs * 0.5, cy - gs * 0.5, gs, gs),
                    gs * 0.5,
                    s * 0.7,
                    Color::WHITE.with_alpha(0.32 * frame.glows[k]),
                );
            }
            p.scene.fill(Rect::new(cx - s * 0.5, cy - s * 0.5, s, s), s * 0.5, Color::WHITE.with_alpha(frame.alphas[k]));
        }
    });
    Some(div().h(look.size * 1.25 * frame.height_frac).w(dot * 6.0).child(painted.w_full().h_full()))
}

// snapshots only, spreads each line's words evenly over its time with the third word held long, so the sweep can be seen on any song
pub(crate) fn fake_word_timing(state: &mut LyricsState) {
    let LyricsState::Found(found) = state else { return };
    let times: Vec<f64> = found.lines.iter().map(|l| l.time).collect();
    for (i, line) in found.lines.iter_mut().enumerate() {
        let end = times.get(i + 1).copied().unwrap_or(line.time + 4.0).min(line.time + 6.0);
        let parts: Vec<&str> = line.text.split_whitespace().collect();
        let weights: Vec<f64> = (0..parts.len()).map(|k| if k == 2 { 3.0 } else { 1.0 }).collect();
        let total: f64 = weights.iter().sum::<f64>().max(1.0);
        let mut at = line.time;
        line.words = parts
            .iter()
            .zip(&weights)
            .map(|(word, w)| {
                let span = (end - line.time) * w / total;
                at += span;
                natki_core::lyrics::models::LyricWord { text: word.to_string(), start: at - span, end: at, space_after: true }
            })
            .collect();
        line.end = Some(end);
    }
    found.sync_raw = 3;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dim_row_past_the_edge_still_gets_placed() {
        for alpha in [UPCOMING_ALPHA, PAST_ALPHA, RESTING_ALPHA, 1.0] {
            assert!(row_opacity(alpha, EDGE_FLOOR, 0.0) > crate::ui::UNSEEN);
            assert_eq!(row_opacity(alpha, 1.0, 0.0), alpha);
        }
        assert_eq!(row_opacity(1.0, 1.0, 0.22), 1.0);
    }

    #[test]
    fn inactive_lyrics_blur_respects_crisp_cap() {
        let (near, far) = inactive_blurs(10.0, true);
        assert!(near <= MAX_NEAR_BLUR);
        assert!(far <= 3.5);
        assert_eq!(far, MAX_FAR_BLUR);
        assert_eq!(inactive_blurs(10.0, false), (0.0, 0.0));
    }

    #[test]
    fn active_line_ignores_edge_fade_while_auto_following() {
        assert_eq!(effective_edge_alpha(0.25, 1.0, false), 1.0);
        assert_eq!(effective_edge_alpha(0.25, 0.0, false), 0.25);
        assert!((effective_edge_alpha(0.2, 0.5, false) - 0.6).abs() < 0.001);
        assert_eq!(effective_edge_alpha(0.25, 1.0, true), 0.25);
    }

    #[test]
    fn follow_jump_threshold_prevents_single_line_snap_in_tiny_viewport() {
        assert!((follow_jump_threshold(56.0, 13.0) - 156.0).abs() < 0.001);
        assert!((follow_jump_threshold(400.0, 20.0) - 320.0).abs() < 0.001);
    }
}
