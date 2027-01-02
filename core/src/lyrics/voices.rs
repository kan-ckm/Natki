// the lead and the voices behind it, which are sung over each other and drawn apart

use super::models::{LyricLine, LyricWord, Ruby};
use std::rc::Rc;

// a line split the phone's way (splitBackingVocal), anything in brackets is the backing vocal sung smaller underneath, each part keeping its own timed words
#[derive(Clone, Debug)]
pub struct LineParts {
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

pub fn split_line(line: &LyricLine, end: f64) -> LineParts {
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
