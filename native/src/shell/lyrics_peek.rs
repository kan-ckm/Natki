// one sung line on its own for focus mode, the next line rising in letter after letter while the one before lifts away

use super::lyrics::{glyph_look, split_lines, sung_line, visible, word_centers};
use super::lyrics_anim::{KaraokeFrame, LineMotion, LineParts, INTERLUDE_SECS};
use super::LyricsState;
use crate::gfx::{Align, Color, GlyphLook, Layer, Rect, TextStyle, TextSystem};
use crate::theme::bold;
use crate::ui::{div, sub, text_paint, Curve, El, Id, Ui};
use natki_core::lyrics::models::LyricLine;

const SIZE: f32 = 21.0;
// a long line is set smaller to stay whole, down to this
const SIZE_MIN: f32 = 13.0;
const SLOT_H: f32 = 34.0;
// taken back from the gaps around the slot, so a low window still has room for the clock
const SLOT_TUCK: f32 = 6.0;
const LETTER_SECS: f32 = 0.46;
// how much later the far end of a line starts than its near end
const SPREAD_SECS: f32 = 0.30;
const LEAVE_SECS: f32 = 0.30;
const IN_SECS: f32 = LETTER_SECS + SPREAD_SECS;
// in ems, how far a line travels on its way in, and on its way out so it clears the one arriving
const RISE: f32 = 0.62;
const LIFT: f32 = 0.95;
// room around a line, since a blurred one is cut at its own box
const ROOM: f32 = 24.0;
const SOFT_BLUR: f32 = 3.5;
// a line shows this long before its first word, and rests this long after its last one when a gap follows
const EARLY: f64 = 0.35;
const REST: f64 = 0.9;

pub(crate) struct PeekLook {
    pub id: Id,
    pub width: f32,
    pub animations: bool,
    pub blur: bool,
}

// which line is up, and the one still on its way out
#[derive(Clone, Copy, Default)]
struct Peek {
    // tells one song's lines from the next one's
    song: (usize, usize),
    line: Option<usize>,
    since: f32,
    leaving: Option<(usize, f32)>,
}

impl Peek {
    fn follow(&mut self, song: (usize, usize), line: Option<usize>, time: f32) {
        if self.song != song {
            *self = Self { song, ..Self::default() };
        }
        if self.line != line {
            self.leaving = self.line.map(|i| (i, time));
            self.line = line;
            self.since = time;
        }
        self.leaving = self.leaving.filter(|(_, at)| time - at < LEAVE_SECS);
    }
}

// the line to show, none before the singing starts and none through a long gap
fn shown_line(lines: &[&LyricLine], sung: usize, now: f64) -> Option<usize> {
    let line = lines.get(sung)?;
    if now < line.time - EARLY {
        return None;
    }
    let end = line.end.or_else(|| line.words.last().map(|w| w.end));
    let next = lines.get(sung + 1).map(|n| n.time);
    let resting = match (end, next) {
        (Some(end), Some(next)) => next - end >= INTERLUDE_SECS && now > end + REST,
        (Some(end), None) => now > end + REST,
        _ => false,
    };
    (!resting).then_some(sung)
}

#[derive(Clone, Copy)]
enum Phase {
    // seconds since it came
    In(f32),
    // 0 to 1 on its way out
    Out(f32),
}

// the slot keeps its height for as long as a song has timed lyrics, so nothing around it moves between lines
pub(crate) fn draw<'a>(ui: &mut Ui, text: &mut TextSystem, state: &LyricsState, look: &PeekLook, now: f64) -> Option<El<'a>> {
    let wanted = match state {
        LyricsState::Found(found) => found.is_synced,
        LyricsState::Finding => true,
        _ => false,
    };
    let open = ui.flag(look.id, wanted, if look.animations { 0.40 } else { 0.0 });
    if open < 0.002 {
        return None;
    }
    let mut slot = div().w(look.width).h(SLOT_H * open).margin(-SLOT_TUCK, 0.0, -SLOT_TUCK, 0.0).no_shrink();
    let LyricsState::Found(found) = state else { return Some(slot) };
    let Some(sung) = sung_line(state, now) else { return Some(slot) };
    let lines: Vec<&LyricLine> = visible(&found.lines).collect();
    let (parts, mirrored) = split_lines(ui, look.id, found, &lines);

    let time = ui.time();
    let peek = ui.memory::<Peek>(sub(look.id, 1));
    peek.follow((found.lines.as_ptr() as usize, lines.len()), shown_line(&lines, sung, now), time);
    let Peek { line, since, leaving, .. } = *peek;

    let timed = found.sync_raw >= 3;
    let leaving = leaving.filter(|_| look.animations).map(|(i, at)| (i, Phase::Out(((time - at) / LEAVE_SECS).clamp(0.0, 1.0))));
    let coming = line.map(|i| (i, Phase::In(if look.animations { time - since } else { IN_SECS })));
    if leaving.is_some() || matches!(coming, Some((_, Phase::In(t))) if t < IN_SECS) {
        ui.keep_moving();
    }
    for (i, phase) in [leaving, coming].into_iter().flatten() {
        let Some(part) = parts.get(i) else { continue };
        let me = sub(look.id, 10 + i as u64);
        slot = slot.child(line_el(ui, text, part, Line { me, look, now, timed, mirrored, phase }));
    }
    Some(slot)
}

struct Line<'l> {
    me: Id,
    look: &'l PeekLook,
    now: f64,
    timed: bool,
    mirrored: bool,
    phase: Phase,
}

fn line_el<'a>(ui: &mut Ui, text: &mut TextSystem, part: &LineParts, line: Line<'_>) -> El<'a> {
    let Line { me, look, now, timed, mirrored, phase } = line;
    let words = part.lead.text.clone();
    let style = |size: f32| bold(size, Color::WHITE).line_height(1.3).tracking(-0.01).align(Align::Center).lines(1);
    let natural = text.measure(&words, &style(SIZE)).0;
    let size = fitted(natural, look.width);

    let dt = ui.dt().clamp(0.0, 0.064);
    let mem = ui.memory::<LineMotion>(me);
    let frame = KaraokeFrame::step(mem, &part.lead, &words, now, timed, true, 1.0, dt, look.animations);
    if mem.busy {
        ui.keep_moving();
    }

    let (blur, opacity) = match phase {
        Phase::In(t) => (1.0 - Curve::Ios.at((t / LETTER_SECS).clamp(0.0, 1.0)), 1.0),
        Phase::Out(q) => (q, 1.0 - Curve::Ease.at(q)),
    };
    let own = words.clone();
    let body = text_paint(words, style(size), move |p, rect: Rect, style: &TextStyle| {
        let laid = p.text.layout(&own, style, p.scene.scale());
        let centers = word_centers(&frame.spans, &laid);
        let (left, right) = laid.glyphs.iter().fold((f32::MAX, f32::MIN), |(l, r), g| (l.min(g.left), r.max(g.left + g.advance)));
        p.scene.text_glyphs(p.text, &own, rect.x, rect.y, style, |g| {
            let base = glyph_look(&own, &frame, size, &centers, g);
            let across = ((g.left - left) / (right - left).max(1.0)).clamp(0.0, 1.0);
            let (seen, dy) = match phase {
                Phase::In(t) => {
                    let e = arrived(t, if mirrored { 1.0 - across } else { across });
                    (e, (1.0 - e) * RISE)
                }
                Phase::Out(q) => (1.0, -Curve::Ease.at(q) * LIFT),
            };
            let faded = |c: Color| c.with_alpha(c.a * seen);
            GlyphLook { color: faded(base.color), sweep: base.sweep.map(|(from, to, c)| (from, to, faded(c))), dy: base.dy + dy * size, ..base }
        });
    });
    let mut el = div().absolute(Some(-ROOM), None, None, Some(0.0)).w(look.width).pad(ROOM, 0.0, ROOM, 0.0).opacity(opacity).child(body.w_full());
    let radius = SOFT_BLUR * blur;
    if look.blur && radius > 0.05 {
        el = el.layer(Layer::new(Rect::default()).blur(radius));
    }
    el
}

fn fitted(natural: f32, width: f32) -> f32 {
    // a hair under, so rounding never costs the last word
    (SIZE * (width * 0.985 / natural.max(1.0)).min(1.0)).max(SIZE_MIN)
}

// how far in a letter is, given how far along the line it stands
fn arrived(t: f32, across: f32) -> f32 {
    Curve::Ios.at(((t - across * SPREAD_SECS) / LETTER_SECS).clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(time: f64, end: Option<f64>) -> LyricLine {
        LyricLine::new(0, time, "la la".to_string(), Vec::new(), None, None, end, None)
    }

    #[test]
    fn a_line_waits_for_its_time_and_clears_out_in_a_long_gap() {
        let (a, b, c) = (line(10.0, Some(12.0)), line(13.0, Some(15.0)), line(30.0, None));
        let lines = [&a, &b, &c];
        assert_eq!(shown_line(&lines, 0, 5.0), None);
        assert_eq!(shown_line(&lines, 0, 9.9), Some(0));
        // the next one follows closely, so this one stays up until then
        assert_eq!(shown_line(&lines, 0, 12.95), Some(0));
        assert_eq!(shown_line(&lines, 1, 15.5), Some(1));
        assert_eq!(shown_line(&lines, 1, 20.0), None);
        // nothing says when it ends, so it stays
        assert_eq!(shown_line(&lines, 2, 90.0), Some(2));
    }

    #[test]
    fn the_old_line_leaves_once_and_never_crosses_into_another_song() {
        let mut p = Peek::default();
        p.follow((1, 4), Some(0), 1.0);
        assert!(p.leaving.is_none());
        p.follow((1, 4), Some(1), 3.0);
        assert_eq!((p.line, p.leaving.map(|l| l.0)), (Some(1), Some(0)));
        p.follow((1, 4), Some(1), 3.01 + LEAVE_SECS);
        assert!(p.leaving.is_none());
        p.follow((2, 9), Some(0), 5.0);
        assert!(p.leaving.is_none());
        assert_eq!(p.since, 5.0);
    }

    #[test]
    fn letters_arrive_in_order_and_long_lines_shrink_to_fit() {
        assert_eq!(arrived(0.0, 0.0), 0.0);
        assert!(arrived(0.2, 0.0) > arrived(0.2, 1.0));
        assert!(arrived(IN_SECS, 1.0) > 0.999);
        assert_eq!(fitted(100.0, 600.0), SIZE);
        assert!(fitted(700.0, 600.0) < SIZE);
        assert_eq!(fitted(9000.0, 600.0), SIZE_MIN);
    }
}
