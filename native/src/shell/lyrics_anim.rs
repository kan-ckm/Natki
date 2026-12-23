// the phone's lyric motion maths (LyricsGlowLine.kt and LyricsInterludeDots.kt), springs, envelopes, held notes, backing vocals and interlude dots

use crate::ui::{damped_step, Curve, Spring};
use natki_core::lyrics::models::{LyricLine, LyricWord, Ruby};
use std::rc::Rc;

// resting scale and alpha per line state, matching restingScaleOf / restingAlphaOf
pub(crate) const ACTIVE_SCALE: f32 = 1.06;
pub(crate) const UPCOMING_SCALE: f32 = 0.98;
pub(crate) const PAST_SCALE: f32 = 0.93;
pub(crate) const DEFAULT_SCALE: f32 = 0.95;

pub(crate) const UPCOMING_ALPHA: f32 = 0.48;
pub(crate) const PAST_ALPHA: f32 = 0.34;
pub(crate) const RESTING_ALPHA: f32 = 0.42;
pub(crate) const UNSUNG_ALPHA: f32 = 0.58;

// alpha, scale and wave linger run 600ms, blur runs 350ms and the recenter runs 950ms
pub(crate) const LOOK_SECS: f32 = 0.60;
pub(crate) const BLUR_SECS: f32 = 0.35;
pub(crate) const RECENTER_SECS: f32 = 0.95;

// per-letter spring follow constants and word motion shape
pub(crate) const DROP_EM: f32 = 0.094;
pub(crate) const RISE_DONE_AT: f32 = 0.85;
pub(crate) const LETTER_SHARE: f32 = 0.55;
pub(crate) const LETTER_LEAD: f32 = 0.50;
pub(crate) const LETTER_SPAN: f32 = 2.50;
pub(crate) const SOFT: f32 = 0.60;
const RISE_FOLLOW_SEC: f32 = 0.08;
const SWELL_FOLLOW_SEC: f32 = 0.20;

// spaces between adjacent words share part of a letter's time so the sweep glides smoothly across boundaries
const SPACE_TIME_WEIGHT: f32 = 0.40;
const NO_GAP_SEC: f64 = 0.03;

// held note detection, where cjk and hangul glyphs are whole syllables and weigh more per character
const SYLLABLE_GLYPH_WEIGHT: usize = 3;
const FAST_SEC_PER_CHAR: f64 = 0.10;
const SLOW_SEC_PER_CHAR: f64 = 0.34;
const GLOW_ATTACK: f32 = 0.35;
const GLOW_RELEASE: f32 = 0.30;
const SWELL_ATTACK: f32 = 0.20;
const SWELL_RELEASE: f32 = 0.12;
const SWELL_LEAD: f32 = 0.35;
const SWELL_SPAN: f32 = 1.40;
pub(crate) const HELD_ZOOM: f32 = 0.075;
pub(crate) const HELD_LIFT_EM: f32 = 0.08;
pub(crate) const BLOOM_STRENGTH: f32 = 0.85;
pub(crate) const BLOOM_RADIUS_PX: f32 = 3.5;
pub(crate) const BLOOM_LAG_CHARS: f32 = 1.6;
pub(crate) const BLOOM_SPAN_CHARS: f32 = 3.5;
// the thin glow on letters already sung, drawn by the same few taps as the bloom so it hugs the letters instead of spreading
pub(crate) const REST_GLOW: f32 = 0.20;

// backing vocals in brackets sit smaller underneath and fold open and shut on a smoothstep
pub(crate) const BACKING_SCALE: f32 = 21.0 / 32.0;
const BACKING_LEAD_IN: f64 = 0.35;
const BACKING_TAIL: f64 = 0.60;

// whole-line spring for line-synced lyrics without word timing
const WHOLE_LINE_STIFFNESS: f32 = 50.0;
const WHOLE_LINE_DAMPING: f32 = 1.0;

// interlude dots open on a gentle spring, pop in staggered with a bounce, and collapse on the recenter curve
pub(crate) const INTERLUDE_SECS: f64 = 4.0;
const INTERLUDE_OPEN_STIFFNESS: f32 = 200.0;
const DOT_STAGGER_SECS: f32 = 0.07;
const DOT_POP_STIFFNESS: f32 = 260.0;
const DOT_POP_DAMPING: f32 = 0.55;
const DOT_FADE_FRAC: f32 = 0.55;
const DOT_BOB_PERIOD: f32 = 2.6;
const DOT_BOB_PHASE: f32 = 0.9;
const DOT_FLARE_DECAY: f32 = 0.9;
const DOT_FINALE_FRAC: f32 = 0.88;

#[inline]
pub(crate) fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

// each timed word mapped onto its byte span inside the line's text
#[derive(Clone, Debug)]
pub(crate) struct WordSpan {
    pub start_byte: usize,
    pub end_byte: usize,
    pub letters: usize,
    pub weighted_len: usize,
    pub cell_offset: usize,
    pub start: f64,
    pub end: f64,
    // true when the next word starts right away so the trailing space gets a fraction of this word's sweep
    pub glide_space: bool,
}

// one letter cell's spring state across frames
#[derive(Clone, Copy, Default)]
pub(crate) struct CellSpring {
    pub rise: f32,
    pub rise_v: f32,
    pub swell: f32,
    pub swell_v: f32,
}

// per-line animation memory kept in ui.memory so letters spring smoothly and glow trails off cleanly
#[derive(Default)]
pub(crate) struct LineMotion {
    pub signature: u64,
    pub cells: Vec<CellSpring>,
    pub glow_now: f32,
    pub whole_rise: Spring,
    pub initialized: bool,
    // true if any cell spring or glow tail is still settling and needs another frame
    pub busy: bool,
}

// snapshot computed once per frame for a karaoke line, queried for every glyph and for the bloom shader
pub(crate) struct KaraokeFrame {
    pub spans: Vec<WordSpan>,
    pub now: f64,
    pub timed: bool,
    pub wave_amplitude: f32,
    pub glow: f32,
    // head position in character units along the whole line (and which word it sits in)
    pub head_word: usize,
    pub head_char_in_word: f32,
    pub whole_rise: f32,
    pub cells: Vec<(f32, f32)>,
}

impl KaraokeFrame {
    pub(crate) fn step(
        mem: &mut LineMotion,
        line: &LyricLine,
        text: &str,
        now: f64,
        word_synced: bool,
        active: bool,
        wave_amplitude: f32,
        dt: f32,
        animate: bool,
    ) -> Self {
        let timed = word_synced && !line.words.is_empty();
        let spans = if timed { build_spans(text, line) } else { Vec::new() };
        let total_cells: usize = spans.iter().map(|s| s.letters.max(1)).sum();
        let sig = line_signature(text, line.time, total_cells);
        if mem.signature != sig {
            mem.signature = sig;
            mem.cells.clear();
            mem.cells.resize(total_cells, CellSpring::default());
            mem.glow_now = 0.0;
            mem.whole_rise = Spring::at(if active { 1.0 } else { 0.0 });
            mem.initialized = false;
        }
        if mem.cells.len() != total_cells {
            mem.cells.resize(total_cells, CellSpring::default());
        }

        // whole-line spring for line-synced lyrics without word timing
        let whole_target = if active { 1.0 } else { 0.0 };
        if !animate || !mem.initialized {
            mem.whole_rise = Spring::at(whole_target);
        } else {
            mem.whole_rise.step(whole_target, WHOLE_LINE_STIFFNESS, WHOLE_LINE_DAMPING, dt);
        }

        let mut busy = !mem.whole_rise.settled(whole_target);
        let mut head_word = 0usize;
        let mut head_char_in_word = 0.0f32;
        let mut next_glow = 0.0f32;

        if timed {
            for (wi, w) in spans.iter().enumerate() {
                let letters = w.letters.max(1) as f32;
                let p = word_progress(&spans, wi, now);
                let head = -SOFT + p * (letters + 2.0 * SOFT);
                if now >= w.start {
                    head_word = wi;
                    head_char_in_word = head.clamp(0.0, letters);
                }

                let hold = held_weight(w.start, w.end, w.weighted_len);
                let glow_env = if hold > 0.0 {
                    hold * note_envelope(w.start, w.end, now, GLOW_ATTACK, GLOW_RELEASE)
                } else {
                    0.0
                };
                next_glow = next_glow.max(glow_env);

                let swell_env = if hold > 0.0 {
                    hold * note_envelope(w.start, w.end, now, SWELL_ATTACK, SWELL_RELEASE) * wave_amplitude
                } else {
                    0.0
                };
                let word_rise = (p / RISE_DONE_AT).clamp(0.0, 1.0);

                for c_idx in 0..w.letters.max(1) {
                    let c = c_idx as f32;
                    let letter_rise = ((head - c + LETTER_LEAD) / LETTER_SPAN).clamp(0.0, 1.0);
                    let target_rise = smoothstep(word_rise * (1.0 - LETTER_SHARE) + letter_rise * LETTER_SHARE);
                    let target_swell = swell_env * smoothstep((head - c + SWELL_LEAD) / SWELL_SPAN);

                    let cell = &mut mem.cells[w.cell_offset + c_idx];
                    if !animate || !mem.initialized {
                        cell.rise = target_rise;
                        cell.rise_v = 0.0;
                        cell.swell = target_swell;
                        cell.swell_v = 0.0;
                    } else {
                        let (r, rv) = damped_step(cell.rise, cell.rise_v, target_rise, RISE_FOLLOW_SEC, dt);
                        let (s, sv) = damped_step(cell.swell, cell.swell_v, target_swell, SWELL_FOLLOW_SEC, dt);
                        cell.rise = if (r - target_rise).abs() < 0.0005 && rv.abs() < 0.005 { target_rise } else { r };
                        cell.rise_v = if cell.rise == target_rise { 0.0 } else { rv };
                        cell.swell = if (s - target_swell).abs() < 0.0005 && sv.abs() < 0.005 { target_swell } else { s };
                        cell.swell_v = if cell.swell == target_swell { 0.0 } else { sv };
                        if cell.rise != target_rise || cell.swell != target_swell {
                            busy = true;
                        }
                    }
                }
            }
            // glow rises immediately with the held note and decays with an exponential tail (12% per 60hz frame)
            if !animate || next_glow >= mem.glow_now {
                mem.glow_now = next_glow;
            } else {
                let k = 1.0 - (1.0 - 0.12f32).powf((dt * 60.0).clamp(0.1, 4.0));
                mem.glow_now += (next_glow - mem.glow_now) * k;
                if mem.glow_now < 0.002 {
                    mem.glow_now = 0.0;
                } else {
                    busy = true;
                }
            }
        } else {
            mem.glow_now = 0.0;
        }

        mem.initialized = true;
        mem.busy = busy;
        let cells = mem.cells.iter().map(|c| (c.rise, c.swell)).collect();
        Self {
            spans,
            now,
            timed,
            wave_amplitude,
            glow: mem.glow_now,
            head_word,
            head_char_in_word,
            whole_rise: mem.whole_rise.x,
            cells,
        }
    }

    // locate which word and character index a byte offset belongs to
    pub(crate) fn locate(&self, text: &str, byte: usize) -> Option<(usize, usize)> {
        let i = self.spans.iter().rposition(|s| s.start_byte <= byte)?;
        let w = &self.spans[i];
        if byte >= w.end_byte {
            return Some((i, w.letters.saturating_sub(1)));
        }
        let c = text[w.start_byte..byte].chars().count().min(w.letters.saturating_sub(1));
        Some((i, c))
    }

    // mean swell of a word so every letter in that word spreads evenly about the word's centre
    pub(crate) fn mean_swell(&self, word_idx: usize) -> f32 {
        let Some(w) = self.spans.get(word_idx) else { return 0.0 };
        let count = w.letters.max(1);
        let sum: f32 = (0..count).map(|k| settled_swell(self.cells[w.cell_offset + k].1)).sum();
        sum / count as f32
    }
}

#[inline]
pub(crate) fn settled_swell(swell: f32) -> f32 {
    if swell < 0.002 { 0.0 } else { swell }
}

// progress 0..1 across word i, smoothing across word-boundary spaces the way LyricsGlowLine does
pub(crate) fn word_progress(spans: &[WordSpan], i: usize, now: f64) -> f32 {
    let w = &spans[i];
    if now <= w.start {
        return 0.0;
    }
    let span = (w.end - w.start).max(0.01);
    if now >= w.end {
        // if there is a gap before the next word, we stay at 1.0 (the space eases separately)
        return 1.0;
    }
    let raw = ((now - w.start) / span) as f32;
    if w.glide_space && w.letters > 0 {
        let total = w.letters as f32 + SPACE_TIME_WEIGHT;
        ((raw * total) / w.letters as f32).clamp(0.0, 1.0)
    } else {
        raw.clamp(0.0, 1.0)
    }
}

// where word i's sweep edge is in its letters, from just before the first to just past the last so the soft edge fully clears both ends
pub(crate) fn sweep_head(spans: &[WordSpan], i: usize, now: f64) -> f32 {
    let letters = spans[i].letters.max(1) as f32;
    -SOFT + word_progress(spans, i, now) * (letters + 2.0 * SOFT)
}

// how strongly a word qualifies as a held note based on seconds per weighted syllable/character
pub(crate) fn held_weight(start: f64, end: f64, weighted_len: usize) -> f32 {
    let span = (end - start).max(0.0);
    let len = weighted_len.max(1) as f64;
    let sec_per_char = span / len;
    smoothstep(((sec_per_char - FAST_SEC_PER_CHAR) / (SLOW_SEC_PER_CHAR - FAST_SEC_PER_CHAR)) as f32)
}

// attack-hold-release envelope used separately for glow (softer) and swell (squarer)
pub(crate) fn note_envelope(start: f64, end: f64, now: f64, attack: f32, release: f32) -> f32 {
    if end <= start || now < start || now > end {
        return 0.0;
    }
    let p = ((now - start) / (end - start)) as f32;
    let a = if attack > 0.0 { p / attack } else { 1.0 };
    let r = if release > 0.0 { (1.0 - p) / release } else { 1.0 };
    smoothstep(a.min(r).clamp(0.0, 1.0))
}

fn is_syllable_glyph(c: char) -> bool {
    let u = c as u32;
    (0x3040..=0x30FF).contains(&u)
        || (0x4E00..=0x9FFF).contains(&u)
        || (0x3400..=0x4DBF).contains(&u)
        || (0xAC00..=0xD7AF).contains(&u)
}

fn weighted_char_len(s: &str) -> usize {
    s.chars().map(|c| if is_syllable_glyph(c) { SYLLABLE_GLYPH_WEIGHT } else { 1 }).sum()
}

pub(crate) fn build_spans(text: &str, line: &LyricLine) -> Vec<WordSpan> {
    let mut at = 0usize;
    let mut cell_offset = 0usize;
    let mut out = Vec::with_capacity(line.words.len());
    for (idx, word) in line.words.iter().enumerate() {
        let w = word.text.trim();
        let (start_byte, end_byte, letters, weighted_len) = match text[at..].find(w).filter(|_| !w.is_empty()) {
            Some(found) => {
                let s = at + found;
                let e = s + w.len();
                at = e;
                (s, e, w.chars().count(), weighted_char_len(w))
            }
            None => (at, at, 0, 0),
        };
        let glide_space = line.words.get(idx + 1).is_some_and(|next| (next.start - word.end).abs() <= NO_GAP_SEC);
        out.push(WordSpan {
            start_byte,
            end_byte,
            letters,
            weighted_len,
            cell_offset,
            start: word.start,
            end: word.end,
            glide_space,
        });
        cell_offset += letters.max(1);
    }
    out
}

fn line_signature(text: &str, time: f64, cells: usize) -> u64 {
    let mut h = (time.to_bits()).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ (cells as u64);
    for b in text.as_bytes() {
        h = (h ^ *b as u64).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
    h
}

// a line split the phone's way (splitBackingVocal), anything in brackets is the backing vocal sung smaller underneath, each part keeping its own timed words
#[derive(Clone, Debug)]
pub(crate) struct LineParts {
    // the lead as its own line (its words, its time), and the backing vocal as one when there is any
    pub lead: LyricLine,
    pub backing: Option<LyricLine>,
    // a ttml background line sits in the middle like the phone's, and a bracketed one keeps its line's side
    pub centered: bool,
    // the lead's readings, moved onto the lead's own text
    pub ruby: Rc<[Ruby]>,
    // the original byte each character of the lead came from, empty when nothing was taken out
    pub origin: Vec<(usize, usize)>,
}

impl LineParts {
    pub fn split(&self) -> bool {
        !self.origin.is_empty()
    }
}

// the readings of the original line that land wholly on the lead, at the lead's own bytes
fn rebase(line: &LyricLine, origin: &[(usize, usize)]) -> Rc<[Ruby]> {
    let lead_at = |orig: usize| origin.iter().find(|(_, o)| *o == orig).map(|(l, _)| *l);
    line.ruby
        .iter()
        .filter_map(|r| {
            let start = lead_at(r.start)?;
            let (last, c) = line.text.get(r.start..r.end)?.char_indices().last()?;
            let end = lead_at(r.start + last)? + c.len_utf8();
            Some(Ruby { start, end, text: r.text.clone() })
        })
        .collect()
}

fn is_open(c: char) -> bool {
    matches!(c, '(' | '[' | '\u{ff08}')
}

fn is_close(c: char) -> bool {
    matches!(c, ')' | ']' | '\u{ff09}')
}

pub(crate) fn split_line(line: &LyricLine, end: f64) -> LineParts {
    let text = line.text.as_str();
    let untouched = || LineParts { lead: line.clone(), backing: None, centered: false, ruby: line.ruby.as_slice().into(), origin: Vec::new() };
    // a ttml background vocal comes as its own timed line already
    if let Some(b) = line.backing.as_ref().filter(|b| !b.text.trim().is_empty()) {
        let b_end = b.words.last().map(|w| w.end).or(line.end).unwrap_or(end);
        let backing = LyricLine::new(line.id, b.time, b.text.clone(), b.words.clone(), None, None, Some(b_end), None);
        return LineParts { backing: Some(backing), centered: true, ..untouched() };
    }
    if !text.chars().any(is_open) {
        return untouched();
    }
    let mut in_bracket = vec![false; text.len()];
    let (mut depth, mut lead, mut origin, mut backing) = (0i32, String::new(), Vec::new(), String::new());
    for (at, ch) in text.char_indices() {
        let bracketed = depth > 0 || is_open(ch);
        if is_open(ch) {
            depth += 1;
        } else if is_close(ch) && depth > 0 {
            depth -= 1;
            if depth == 0 {
                backing.push(' ');
            }
        } else if depth > 0 {
            backing.push(ch);
        } else if !(ch.is_whitespace() && (lead.is_empty() || lead.ends_with(' '))) {
            // the spaces a bracket leaves behind fold into one, and the lead's ends are trimmed
            origin.push((lead.len(), at));
            lead.push(if ch.is_whitespace() { ' ' } else { ch });
        }
        if bracketed {
            in_bracket[at..at + ch.len_utf8()].iter_mut().for_each(|b| *b = true);
        }
    }
    let backing = backing.split_whitespace().collect::<Vec<_>>().join(" ");
    if depth != 0 || backing.is_empty() {
        return untouched();
    }
    while lead.ends_with(' ') {
        lead.pop();
        origin.pop();
    }
    // each timed word goes with the part it sits in, its brackets taken off so the sweep finds it in the text it draws
    let (mut lead_words, mut backing_words) = (Vec::new(), Vec::new());
    let mut from = 0;
    for w in &line.words {
        let t = w.text.trim();
        let Some(found) = (!t.is_empty()).then(|| text[from..].find(t)).flatten() else { continue };
        let start = from + found;
        from = start + t.len();
        let bare: String = w.text.chars().filter(|c| !is_open(*c) && !is_close(*c)).collect();
        if bare.trim().is_empty() {
            continue;
        }
        let word = LyricWord { text: bare, ..w.clone() };
        if in_bracket[start] {
            backing_words.push(word);
        } else {
            lead_words.push(word);
        }
    }
    let line_end = line.end.unwrap_or(end);
    let b_time = backing_words.first().map_or(line.time, |w| w.start);
    let b_end = backing_words.last().map_or(line_end, |w| w.end);
    let lead_line = LyricLine::new(line.id, line.time, lead, lead_words, line.agent.clone(), None, line.end, None);
    let backing_line = LyricLine::new(line.id, b_time, backing, backing_words, line.agent.clone(), None, Some(b_end), None);
    let ruby = rebase(line, &origin);
    LineParts { lead: lead_line, backing: Some(backing_line), centered: false, ruby, origin }
}

// how open a backing vocal line is from 0 to 1, opening 0.35s ahead and lingering 0.6s after
pub(crate) fn backing_presence(start: f64, end: f64, now: f64) -> f32 {
    if now < start - BACKING_LEAD_IN || now > end + BACKING_TAIL {
        return 0.0;
    }
    if now < start {
        smoothstep(((now - (start - BACKING_LEAD_IN)) / BACKING_LEAD_IN) as f32)
    } else if now > end {
        1.0 - smoothstep(((now - end) / BACKING_TAIL) as f32)
    } else {
        1.0
    }
}

// one interlude gap's dot state, the same as LyricsInterludeDots.kt
#[derive(Default)]
pub(crate) struct InterludeState {
    pub was_active: bool,
    pub active_since: f32,
    pub closed_since: f32,
    pub close_start_height: f32,
    pub height_spring: Spring,
    pub height: f32,
    pub dot_pops: [Spring; 3],
    pub dot_lit_at: [Option<f32>; 3],
    pub last_progress: f32,
}

pub(crate) struct InterludeFrame {
    pub height_frac: f32,
    pub scales: [f32; 3],
    pub alphas: [f32; 3],
    pub bob_y: [f32; 3],
    pub glows: [f32; 3],
    pub busy: bool,
}

impl InterludeState {
    pub(crate) fn step(&mut self, active: bool, progress: f32, ui_time: f32, dt: f32, animate: bool) -> InterludeFrame {
        if active && !self.was_active {
            self.active_since = ui_time;
            self.dot_lit_at = [None; 3];
        } else if !active && self.was_active {
            self.closed_since = ui_time;
            self.close_start_height = self.height;
        }
        self.was_active = active;
        if active {
            self.last_progress = progress;
        }

        let mut busy = active;
        // height opens on a non-bouncy low-stiffness spring and closes on the 950ms recenter curve
        if !animate {
            self.height = if active { 1.0 } else { 0.0 };
            self.height_spring = Spring::at(self.height);
        } else if active {
            self.height_spring.step(1.0, INTERLUDE_OPEN_STIFFNESS, 1.0, dt);
            self.height = self.height_spring.x.clamp(0.0, 1.0);
            if !self.height_spring.settled(1.0) {
                busy = true;
            }
        } else if self.close_start_height > 0.001 {
            let u = ((ui_time - self.closed_since) / RECENTER_SECS).clamp(0.0, 1.0);
            self.height = self.close_start_height * (1.0 - Curve::Recenter.at(u));
            self.height_spring = Spring::at(self.height);
            if u < 1.0 {
                busy = true;
            } else {
                self.close_start_height = 0.0;
                self.height = 0.0;
            }
        } else {
            self.height = 0.0;
        }

        let p = if active { progress } else { self.last_progress };
        let close_dot_u = if active { 0.0 } else { ((ui_time - self.closed_since) / (RECENTER_SECS * 0.5)).clamp(0.0, 1.0) };
        let finale = if active && p > DOT_FINALE_FRAC {
            let f = ((p - DOT_FINALE_FRAC) / (1.0 - DOT_FINALE_FRAC)).clamp(0.0, 1.0);
            (std::f32::consts::PI * f).sin() * 0.7
        } else {
            0.0
        };

        let mut scales = [0.0f32; 3];
        let mut alphas = [0.0f32; 3];
        let mut bob_y = [0.0f32; 3];
        let mut glows = [0.0f32; 3];

        for k in 0..3 {
            // staggered bouncy spring pop on open, smooth shrink on close
            let pop = if !animate {
                if active { 1.0 } else { 0.0 }
            } else if active {
                let elapsed = ui_time - self.active_since;
                let target = if elapsed >= k as f32 * DOT_STAGGER_SECS { 1.0 } else { 0.0 };
                self.dot_pops[k].step(target, DOT_POP_STIFFNESS, DOT_POP_DAMPING, dt);
                if !self.dot_pops[k].settled(target) {
                    busy = true;
                }
                self.dot_pops[k].x.max(0.0)
            } else {
                let shrink = 1.0 - Curve::FastOutSlowIn.at(close_dot_u);
                self.dot_pops[k] = Spring::at(shrink);
                if close_dot_u < 1.0 {
                    busy = true;
                }
                shrink
            };

            let seg_start = k as f32 / 3.0;
            let seg_len = 1.0 / 3.0;
            let fill = smoothstep(((p - seg_start) / (seg_len * DOT_FADE_FRAC)).clamp(0.0, 1.0));
            if active && fill > 0.85 && self.dot_lit_at[k].is_none() {
                self.dot_lit_at[k] = Some(ui_time);
            }
            let flare = self.dot_lit_at[k].map_or(0.0, |t0| (-(ui_time - t0).max(0.0) / DOT_FLARE_DECAY).exp());
            let glow = (flare * 0.55 + finale).min(1.0) * pop;

            scales[k] = pop * (0.82 + 0.18 * fill);
            alphas[k] = (0.30 + 0.70 * fill) * pop.min(1.0);
            bob_y[k] = if animate {
                ((ui_time * std::f32::consts::TAU / DOT_BOB_PERIOD) + k as f32 * DOT_BOB_PHASE).sin() * pop.min(1.0)
            } else {
                0.0
            };
            glows[k] = glow;
        }

        InterludeFrame { height_frac: self.height, scales, alphas, bob_y, glows, busy }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn held_weight_respects_cjk_syllables() {
        // a 0.4s 1-char latin word is slow enough to swell, while a 0.4s 3-char latin word is fast
        assert!(held_weight(0.0, 0.4, 1) > 0.9);
        assert!(held_weight(0.0, 0.4, 4) < 0.05);
        // a single cjk syllable counts as 3 units so brief syllables don't over-swell
        assert_eq!(weighted_char_len("愛"), 3);
        assert_eq!(weighted_char_len("abc"), 3);
    }

    #[test]
    fn backing_vocal_splits_cleanly() {
        let parts = |text: &str| {
            let p = split_line(&LyricLine::new(0, 0.0, text.to_string(), Vec::new(), None, None, None, None), 4.0);
            (p.lead.text, p.backing.map(|b| b.text))
        };
        assert_eq!(parts("Hold on (hold on)"), ("Hold on".to_string(), Some("hold on".to_string())));
        assert_eq!(parts("Solo line"), ("Solo line".to_string(), None));
    }

    #[test]
    fn interlude_dots_open_bounce_and_collapse_smoothly() {
        let mut st = InterludeState::default();
        let mut peak_pop = 0.0f32;
        for step in 0..80 {
            let t = step as f32 * (1.0 / 60.0);
            let _ = st.step(true, t / 4.0, t, 1.0 / 60.0, true);
            peak_pop = peak_pop.max(st.dot_pops[0].x);
        }
        // bouncy dot pop overshoots 1.0 before settling
        assert!(peak_pop > 1.05, "expected bouncy overshoot, got {peak_pop}");
        // collapsing over RECENTER_SECS starts at 1.0, glides partway at mid-curve, and lands cleanly at 0
        let _ = st.step(false, 1.0, 1.5, 1.0 / 60.0, true);
        let f_mid = st.step(false, 1.0, 1.95, 1.0 / 60.0, true);
        assert!(f_mid.height_frac > 0.05 && f_mid.height_frac < 0.95, "got {}", f_mid.height_frac);
        let f_end = st.step(false, 1.0, 3.0, 1.0 / 60.0, true);
        assert!(f_end.height_frac <= 0.001);
    }

    #[test]
    fn lyrics_bloom_shader_transpiles() {
        let out = crate::gfx::agsl_check(include_str!("../shaders/lyrics_bloom.agsl"));
        assert!(out.is_ok(), "lyrics_bloom.agsl failed: {out:?}");
    }

    #[test]
    fn glow_decays_gradually_after_held_note_ends() {
        let mut mem = LineMotion::default();
        let line = LyricLine::new(
            0,
            0.0,
            "stay".into(),
            vec![natki_core::lyrics::models::LyricWord { text: "stay".into(), start: 0.0, end: 2.0, space_after: false }],
            None,
            None,
            Some(2.0),
            None,
        );
        let mid = KaraokeFrame::step(&mut mem, &line, "stay", 1.0, true, true, 1.0, 1.0 / 60.0, true);
        assert!(mid.glow > 0.8);
        // right after the note ends, glow lingers instead of snapping to zero
        let after = KaraokeFrame::step(&mut mem, &line, "stay", 2.05, true, false, 0.8, 1.0 / 60.0, true);
        assert!(after.glow > 0.5 && after.glow < mid.glow);
    }
}
