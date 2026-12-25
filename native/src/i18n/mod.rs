// the app's words in korean and vietnamese: the english text written in the code is the key, so text() swaps a &'static str as it's drawn and call sites stay as they are
// owned text (song titles, lyrics, typed words) is never looked up, so a song called "Home" stays "Home"; formatted ui lines go through tr() by hand

mod ko;
mod vi;

use ko::{KO, PATTERNS};
use vi::{PATTERNS_VI, VI};
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

const SYSTEM: u8 = 0;
const ENGLISH: u8 = 1;
const KOREAN: u8 = 2;
const VIETNAMESE: u8 = 3;

static CHOICE: AtomicU8 = AtomicU8::new(SYSTEM);

// "system", "en", "ko" or "vi", from the language setting
pub fn set_choice(choice: &str) {
    let v = match choice {
        "en" => ENGLISH,
        "ko" => KOREAN,
        "vi" => VIETNAMESE,
        _ => SYSTEM,
    };
    CHOICE.store(v, Ordering::Relaxed);
}

// returns ENGLISH, KOREAN or VIETNAMESE for the effective language (also used as a tray snapshot key)
pub fn active() -> u8 {
    match CHOICE.load(Ordering::Relaxed) {
        ENGLISH => ENGLISH,
        KOREAN => KOREAN,
        VIETNAMESE => VIETNAMESE,
        _ => system_lang(),
    }
}

pub fn korean() -> bool {
    active() == KOREAN
}

fn system_lang() -> u8 {
    static L: OnceLock<u8> = OnceLock::new();
    *L.get_or_init(|| match sys_locale::get_locale() {
        Some(l) if l.to_ascii_lowercase().starts_with("ko") => KOREAN,
        Some(l) if l.to_ascii_lowercase().starts_with("vi") => VIETNAMESE,
        _ => ENGLISH,
    })
}

fn table() -> &'static HashMap<&'static str, &'static str> {
    static T: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    T.get_or_init(|| KO.iter().copied().collect())
}

fn vi_table() -> &'static HashMap<&'static str, &'static str> {
    static T: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    T.get_or_init(|| VI.iter().copied().collect())
}

// the korean for one exact english string, whatever the language setting
pub fn ko(s: &str) -> Option<&'static str> {
    table().get(s).copied()
}

// the vietnamese for one exact english string, whatever the language setting
pub fn vi(s: &str) -> Option<&'static str> {
    vi_table().get(s).copied()
}

// what to draw for s in the app's language
pub fn tr<'a>(s: Cow<'a, str>) -> Cow<'a, str> {
    let lang = active();
    if lang == ENGLISH || s.is_empty() {
        return s;
    }
    let (lookup, patterns): (fn(&str) -> Option<&'static str>, &[(&str, &str)]) = if lang == VIETNAMESE {
        (vi, PATTERNS_VI)
    } else {
        (ko, PATTERNS)
    };
    if let Some(t) = lookup(&s) {
        return Cow::Borrowed(t);
    }
    for (en, pat) in patterns {
        if let Some(out) = fill_with(en, pat, &s, lookup) {
            return Cow::Owned(out);
        }
    }
    s
}

pub fn tr_str(s: &'static str) -> &'static str {
    match active() {
        KOREAN => ko(s).unwrap_or(s),
        VIETNAMESE => vi(s).unwrap_or(s),
        _ => s,
    }
}

// matches s against an english pattern and writes the translated one: {} is any text and {n} only a number, while in the target {} takes the holes in order and {0} {1} pick one
#[cfg(test)]
fn fill(en: &str, target_pat: &str, s: &str) -> Option<String> {
    fill_with(en, target_pat, s, ko)
}

fn fill_with(en: &str, target_pat: &str, s: &str, lookup: fn(&str) -> Option<&'static str>) -> Option<String> {
    let mut pieces = Vec::new();
    let mut numeric = Vec::new();
    let mut pat = en;
    while let Some(open) = pat.find('{') {
        let close = open + pat[open..].find('}')?;
        pieces.push(&pat[..open]);
        numeric.push(&pat[open + 1..close] == "n");
        pat = &pat[close + 1..];
    }
    pieces.push(pat);
    let mut rest = s.strip_prefix(pieces[0])?;
    let mut caps = Vec::with_capacity(numeric.len());
    for (i, part) in pieces.iter().enumerate().skip(1) {
        let at = if i == pieces.len() - 1 {
            if !rest.ends_with(part) {
                return None;
            }
            rest.len() - part.len()
        } else {
            rest.find(part)?
        };
        let cap = &rest[..at];
        if cap.is_empty() || (numeric[i - 1] && !cap.chars().all(|c| c.is_ascii_digit() || c == ',' || c == '.')) {
            return None;
        }
        // a hole holding a ui word (a playlist called "Liked songs") reads in the active language too
        caps.push(lookup(cap).unwrap_or(cap));
        rest = &rest[at + part.len()..];
    }
    let mut out = String::with_capacity(target_pat.len() + s.len());
    let mut next = 0;
    let mut pat = target_pat;
    while let Some(open) = pat.find('{') {
        let close = open + pat[open..].find('}')?;
        out.push_str(&pat[..open]);
        let inner = &pat[open + 1..close];
        let cap = if inner.is_empty() {
            next += 1;
            caps.get(next - 1)?
        } else {
            caps.get(inner.parse::<usize>().ok()?)?
        };
        out.push_str(cap);
        pat = &pat[close + 1..];
    }
    out.push_str(pat);
    Some(out)
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_patterns_in_korean_order() {
        assert_eq!(fill("{n} songs", "{}곡", "12 songs").as_deref(), Some("12곡"));
        assert_eq!(fill("Added {n} songs to {}.", "{1}에 {0}곡을 추가했어요.", "Added 3 songs to Liked songs.").as_deref(), Some("좋아요 표시한 곡에 3곡을 추가했어요."));
        // a shelf called "Love songs" isn't a count
        assert_eq!(fill("{n} songs", "{}곡", "Love songs"), None);
        assert_eq!(fill("Playing on {}.", "{}에서 재생 중이에요.", "Playing on"), None);
        assert_eq!(fill("Hello, {}", "안녕하세요, {}님", "Hello, "), None);
    }

    #[test]
    fn fills_patterns_in_vietnamese_order() {
        assert_eq!(fill_with("{n} songs", "{} bài hát", "12 songs", vi).as_deref(), Some("12 bài hát"));
        assert_eq!(
            fill_with("Added {n} songs to {}.", "Đã thêm {0} bài hát vào {1}.", "Added 3 songs to Liked songs.", vi).as_deref(),
            Some("Đã thêm 3 bài hát vào Bài hát đã thích.")
        );
        assert_eq!(
            fill_with("Downloading {n}/{n} · {n} failed", "Đang tải {}/{} · {} lỗi", "Downloading 2/5 · 1 failed", vi).as_deref(),
            Some("Đang tải 2/5 · 1 lỗi")
        );
        assert_eq!(fill_with("{n} songs", "{} bài hát", "Love songs", vi), None);
    }

    #[test]
    fn table_has_no_duplicate_keys() {
        assert_eq!(table().len(), KO.len());
        assert_eq!(vi_table().len(), VI.len());
    }

    #[test]
    fn vietnamese_covers_all_korean_keys_and_patterns() {
        for (k, _) in KO {
            assert!(vi_table().contains_key(k), "missing Vietnamese translation for key: {k:?}");
        }
        for (en, _) in PATTERNS {
            assert!(PATTERNS_VI.iter().any(|(p, _)| p == en), "missing Vietnamese pattern for: {en:?}");
        }
    }

    #[test]
    fn set_choice_switches_vietnamese_and_english() {
        let prev = CHOICE.load(Ordering::Relaxed);
        set_choice("vi");
        assert_eq!(active(), VIETNAMESE);
        assert!(!korean());
        assert_eq!(tr_str("Settings"), "Cài đặt");
        assert_eq!(tr("5 songs".into()).as_ref(), "5 bài hát");
        set_choice("en");
        assert_eq!(active(), ENGLISH);
        assert_eq!(tr_str("Settings"), "Settings");
        CHOICE.store(prev, Ordering::Relaxed);
    }
}
