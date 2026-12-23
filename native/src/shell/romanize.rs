// lyric readings, all offline, japanese with the phone's ipadic dictionary and chinese as pinyin both as ruby under each word, hangul and cyrillic spelled out as a line underneath

use lindera::dictionary::load_dictionary;
use lindera::mode::Mode;
use lindera::segmenter::Segmenter;
use natki_core::lyrics::models::{Lyrics, Ruby};
use std::borrow::Cow;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Script {
    Latin,
    Japanese,
    Korean,
    Chinese,
    Cyrillic,
}

// detects the dominant non-latin script across the whole song so a kanji-only line in a japanese song isn't read as chinese
pub fn detect_script(lines: &[String]) -> Script {
    let (mut kana, mut hangul, mut han, mut cyrillic) = (0usize, 0usize, 0usize, 0usize);
    for line in lines {
        for c in line.chars() {
            let u = c as u32;
            if (0x3040..=0x30FF).contains(&u) {
                kana += 1;
            } else if (0xAC00..=0xD7A3).contains(&u) {
                hangul += 1;
            } else if (0x4E00..=0x9FFF).contains(&u) || (0x3400..=0x4DBF).contains(&u) {
                han += 1;
            } else if (0x0400..=0x04FF).contains(&u) {
                cyrillic += 1;
            }
        }
    }
    if kana >= 3 {
        Script::Japanese
    } else if hangul >= 3 {
        Script::Korean
    } else if han >= 3 {
        Script::Chinese
    } else if cyrillic >= 3 {
        Script::Cyrillic
    } else {
        Script::Latin
    }
}

fn is_kana(c: char) -> bool {
    matches!(c as u32, 0x3040..=0x30FF | 0x31F0..=0x31FF)
}

fn is_han(c: char) -> bool {
    matches!(c as u32, 0x4E00..=0x9FFF | 0x3400..=0x4DBF | 0xF900..=0xFAFF)
}

// fast offline romanisation for hangul, kana and cyrillic, none if the line is already latin or comes out unchanged
pub fn romanize_offline(text: &str, script: Script) -> Option<String> {
    let out = match script {
        Script::Korean => romanize_hangul(text),
        Script::Japanese => romanize_kana(text),
        Script::Cyrillic => romanize_cyrillic(text),
        _ => return None,
    };
    let trimmed = out.trim();
    if trimmed.is_empty() || trimmed == text.trim() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

// japanese and chinese readings in hangul, set by the shell from its settings so a lyrics load never reads a setting that hasn't reached the disk yet
pub static HANGUL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

// every line's reading offline the way the phone gives them (LyricsReadings.kt), japanese and chinese as ruby under each word and other scripts as a line underneath
// hangul: japanese and chinese readings written in hangul (how they sound) instead of romaji and pinyin
// korean_app: the app speaks korean, so korean lyrics get no romanised line
pub async fn populate_romanisation(lyrics: &mut Lyrics, hangul: bool, korean_app: bool) {
    let texts: Vec<String> = lyrics.lines.iter().map(|l| l.text.clone()).collect();
    let script = detect_script(&texts);
    match script {
        Script::Latin => {}
        Script::Japanese | Script::Chinese => {
            // the dictionary is big and the lookups are cpu work, so they stay off the async workers
            let rubies = tokio::task::spawn_blocking(move || texts.iter().map(|t| ruby_with(t, script, hangul)).collect::<Vec<_>>()).await.unwrap_or_default();
            for (line, mut ruby) in lyrics.lines.iter_mut().zip(rubies) {
                if ruby.is_empty() {
                    continue;
                }
                if hangul {
                    ruby = fold_codas(ruby);
                    for token in ruby.iter_mut() {
                        token.text = if script == Script::Japanese { super::hangul::from_romaji(&token.text) } else { super::hangul::from_pinyin(&token.text) };
                    }
                }
                line.sub_line = Some(reading_line(&line.text, &ruby));
                line.ruby = ruby;
            }
        }
        // someone using the app in korean reads hangul already, a romanised line under it is only clutter
        Script::Korean if korean_app => {
            for line in lyrics.lines.iter_mut() {
                line.sub_line = None;
            }
        }
        _ => {
            // a provider's own romanisation (ttml x-roman) is kept, the rest are worked out here
            for line in lyrics.lines.iter_mut().filter(|l| l.sub_line.as_deref().is_none_or(|s| s.trim().is_empty())) {
                line.sub_line = romanize_offline(&line.text, script);
            }
        }
    }
}

// the dictionary splits たんだ into た|ん|だ, so a reading with no vowel (ん as n, a small っ) joins the word right before it and becomes its final consonant instead of a lone 응
fn fold_codas(ruby: Vec<Ruby>) -> Vec<Ruby> {
    let mut out: Vec<Ruby> = Vec::with_capacity(ruby.len());
    for token in ruby {
        let vowelless = !token.text.chars().any(|c| matches!(c, 'a' | 'i' | 'u' | 'e' | 'o'));
        match out.last_mut() {
            Some(prev) if vowelless && prev.end == token.start => {
                prev.text.push_str(&token.text);
                prev.end = token.end;
            }
            _ => out.push(token),
        }
    }
    out
}

// one line's readings, japanese words from the ipadic dictionary and chinese characters as pinyin
#[cfg(test)]
pub fn ruby_for(text: &str, script: Script) -> Vec<Ruby> {
    ruby_with(text, script, false)
}

// spoken: japanese as it's said rather than spelled (the particle は as wa, long vowels as a dash), for the hangul readings
pub fn ruby_with(text: &str, script: Script, spoken: bool) -> Vec<Ruby> {
    match script {
        Script::Japanese => japanese_ruby(text, spoken),
        Script::Chinese => {
            use pinyin::ToPinyin;
            text.char_indices()
                .filter(|(_, c)| is_han(*c))
                .filter_map(|(at, c)| c.to_pinyin().map(|p| Ruby { start: at, end: at + c.len_utf8(), text: p.plain().to_string() }))
                .collect()
        }
        _ => Vec::new(),
    }
}

// the line read out, each word with a reading swapped for it and anything else (latin words) kept as it is
pub fn reading_line(text: &str, ruby: &[Ruby]) -> String {
    let mut out = String::new();
    let mut at = 0;
    for token in ruby {
        if token.start > at {
            out.push_str(&text[at..token.start.min(text.len())]);
        }
        if !out.is_empty() && !out.ends_with(char::is_whitespace) {
            out.push(' ');
        }
        out.push_str(&token.text);
        at = at.max(token.end);
    }
    if at < text.len() {
        out.push_str(&text[at..]);
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

// the ipadic dictionary (~35-50mb) is kept only while recently used so idle sessions and background windows release its memory
const DICT_IDLE_TTL: Duration = Duration::from_secs(30);
static SEGMENTER: Mutex<Option<(Arc<Segmenter>, Instant)>> = Mutex::new(None);
static SEGMENTER_FAILED: AtomicBool = AtomicBool::new(false);

fn segmenter() -> Option<Arc<Segmenter>> {
    if SEGMENTER_FAILED.load(Ordering::Relaxed) {
        return None;
    }
    let now = Instant::now();
    let mut slot = SEGMENTER.lock().ok()?;
    if let Some((seg, last_used)) = slot.as_mut() {
        *last_used = now;
        return Some(seg.clone());
    }
    match load_dictionary("embedded://ipadic").ok().map(|d| Arc::new(Segmenter::new(Mode::Normal, d, None))) {
        Some(seg) => {
            *slot = Some((seg.clone(), now));
            Some(seg)
        }
        None => {
            SEGMENTER_FAILED.store(true, Ordering::Relaxed);
            None
        }
    }
}

pub fn is_loaded() -> bool {
    SEGMENTER.lock().map(|s| s.is_some()).unwrap_or(false)
}

// unloads the japanese dictionary if it has been idle for a while, returning true when freed
pub fn sweep_idle() -> bool {
    let Ok(mut slot) = SEGMENTER.lock() else { return false };
    let expired = slot.as_ref().is_some_and(|(_, last_used)| last_used.elapsed() >= DICT_IDLE_TTL);
    if expired {
        *slot = None;
        return true;
    }
    false
}

// frees the japanese dictionary while the app sits in the background and reloads it lazily next time
pub fn unload_dictionary() {
    if let Ok(mut slot) = SEGMENTER.lock() {
        *slot = None;
    }
}

// a word's katakana reading from the dictionary, an unknown kana word reads as written and an unknown kanji word is read a character at a time
fn reading_of(seg: &Segmenter, surface: &str, reading: Option<&str>) -> Option<String> {
    if let Some(r) = reading.filter(|r| !r.is_empty() && *r != "*") {
        return Some(r.to_string());
    }
    if !surface.chars().any(is_han) {
        return surface.chars().any(is_kana).then(|| surface.to_string());
    }
    let mut out = String::new();
    for c in surface.chars() {
        let alone = if is_han(c) {
            let one = c.to_string();
            seg.segment(Cow::Owned(one)).ok().and_then(|mut t| t.first_mut().and_then(|t| t.get_detail(7).filter(|r| *r != "*").map(str::to_string)))
        } else {
            None
        };
        match alone {
            Some(r) => out.push_str(&r),
            None => out.push(c),
        }
    }
    Some(out)
}

// the line as the dictionary should see it, with look-alike characters swapped for real kanji and the spaces between timed words taken out, each character remembering where it came from
fn readable(text: &str) -> (String, Vec<(usize, usize, usize)>) {
    use unicode_normalization::UnicodeNormalization;
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let japanese = |c: char| is_kana(c) || is_han(c) || matches!(c as u32, 0x2E80..=0x2FDF);
    let mut clean = String::with_capacity(text.len());
    // for each piece of the clean text, where it starts in it and the original bytes it came from
    let mut origin = Vec::with_capacity(chars.len());
    for (i, &(at, c)) in chars.iter().enumerate() {
        if c.is_whitespace() {
            let before = chars[..i].iter().rev().find(|(_, x)| !x.is_whitespace()).map(|(_, x)| *x);
            let after = chars[i + 1..].iter().find(|(_, x)| !x.is_whitespace()).map(|(_, x)| *x);
            if before.is_some_and(japanese) && after.is_some_and(japanese) {
                continue;
            }
        }
        origin.push((clean.len(), at, at + c.len_utf8()));
        clean.extend(std::iter::once(c).nfkc());
    }
    (clean, origin)
}

fn japanese_ruby(text: &str, spoken: bool) -> Vec<Ruby> {
    let Some(seg) = segmenter() else { return Vec::new() };
    let (clean, origin) = readable(text);
    // the original bytes a stretch of the clean text came from
    let back = |start: usize, end: usize| -> Option<(usize, usize)> {
        let first = origin.iter().rev().find(|(c, _, _)| *c <= start)?;
        let last = origin.iter().rev().find(|(c, _, _)| *c < end)?;
        Some((first.1, last.2))
    };
    let Ok(mut tokens) = seg.segment(Cow::Borrowed(clean.as_str())) else { return Vec::new() };
    // readings first, so a small tsu ending one word can double the first sound of the next
    let readings: Vec<Option<String>> = tokens
        .iter_mut()
        .map(|t| {
            let surface = t.surface.to_string();
            let said = if spoken { t.get_detail(8).filter(|p| !p.is_empty() && *p != "*").map(str::to_string) } else { None };
            let reading = said.or_else(|| t.get_detail(7).map(str::to_string));
            reading_of(&seg, &surface, reading.as_deref()).map(|r| if spoken { r.replace('ー', "-") } else { r })
        })
        .collect();
    tokens
        .iter()
        .enumerate()
        .filter_map(|(i, t)| {
            let surface = clean.get(t.byte_start..t.byte_end)?;
            // latin words in japanese lyrics are readable already
            if !surface.chars().any(|c| is_kana(c) || is_han(c)) {
                return None;
            }
            let reading = readings[i].as_deref()?;
            let next = readings.get(i + 1).and_then(|r| r.as_deref());
            let roman = kana_romaji(reading, next);
            let (start, end) = back(t.byte_start, t.byte_end)?;
            (!roman.trim().is_empty() && roman.is_ascii()).then(|| Ruby { start, end, text: roman })
        })
        .collect()
}

// a word's reading in romaji, a small tsu at its end doubles the next word's first consonant so わかっ+て reads wakat+te
fn kana_romaji(reading: &str, next: Option<&str>) -> String {
    let trimmed = reading.trim_end_matches(['ッ', 'っ']);
    let mut roman = romanize_kana(trimmed);
    if trimmed.len() < reading.len() {
        let after = next.map(romanize_kana).unwrap_or_default();
        match after.chars().next() {
            Some(c) if after.starts_with("ch") => roman.push(if c == 'c' { 't' } else { c }),
            Some(c) if c.is_ascii_alphabetic() && !"aiueon".contains(c) => roman.push(c),
            _ => {}
        }
    }
    roman.to_lowercase()
}

// revised romanization of korean via unicode hangul syllable decomposition
fn romanize_hangul(text: &str) -> String {
    const INITIAL: [&str; 19] = ["g", "kk", "n", "d", "tt", "r", "m", "b", "pp", "s", "ss", "", "j", "jj", "ch", "k", "t", "p", "h"];
    const MEDIAL: [&str; 21] = [
        "a", "ae", "ya", "yae", "eo", "e", "yeo", "ye", "o", "wa", "wae", "oe", "yo", "u", "wo", "we", "wi", "yu", "eu", "ui", "i",
    ];
    const FINAL: [&str; 28] = [
        "", "k", "k", "k", "n", "n", "n", "t", "l", "k", "m", "p", "l", "l", "p", "l", "m", "p", "p", "t", "t", "ng", "t", "t", "k", "t", "p", "t",
    ];

    let mut out = String::with_capacity(text.len() * 2);
    let mut prev_hangul = false;
    for ch in text.chars() {
        let u = ch as u32;
        if (0xAC00..=0xD7A3).contains(&u) {
            let idx = (u - 0xAC00) as usize;
            let ini = idx / (21 * 28);
            let med = (idx / 28) % 21;
            let fin = idx % 28;
            if prev_hangul && INITIAL[ini].is_empty() && !out.ends_with(['a', 'e', 'i', 'o', 'u']) {
                // vowel-initial syllable after consonant flows naturally
            }
            out.push_str(INITIAL[ini]);
            out.push_str(MEDIAL[med]);
            out.push_str(FINAL[fin]);
            prev_hangul = true;
        } else {
            out.push(ch);
            prev_hangul = false;
        }
    }
    out
}

// hepburn romanisation for hiragana and katakana (handles digraphs, small tsu gemination, and long vowel marks)
fn romanize_kana(text: &str) -> String {
    // normalize katakana to hiragana so one table handles both scripts
    let chars: Vec<char> = text
        .chars()
        .map(|c| {
            let u = c as u32;
            if (0x30A1..=0x30F6).contains(&u) {
                char::from_u32(u - 0x60).unwrap_or(c)
            } else {
                c
            }
        })
        .collect();

    let mut out = String::with_capacity(text.len() * 2);
    let mut i = 0;
    let mut geminate = false;
    while i < chars.len() {
        let c = chars[i];
        if c == 'っ' {
            geminate = true;
            i += 1;
            continue;
        }
        if c == 'ー' {
            if let Some(last) = out.chars().last() {
                if matches!(last, 'a' | 'i' | 'u' | 'e' | 'o') {
                    out.push(last);
                }
            }
            i += 1;
            continue;
        }
        let next = chars.get(i + 1).copied();
        let pair = next.and_then(|n| kana_digraph(c, n));
        let rom = if let Some(p) = pair {
            i += 2;
            Some(p)
        } else {
            i += 1;
            kana_single(c)
        };
        if let Some(s) = rom {
            if geminate {
                if let Some(first) = s.chars().next() {
                    if first.is_ascii_alphabetic() {
                        out.push(if s.starts_with("ch") { 't' } else { first });
                    }
                }
                geminate = false;
            }
            out.push_str(s);
        } else {
            geminate = false;
            out.push(c);
        }
    }
    out
}

fn kana_digraph(a: char, b: char) -> Option<&'static str> {
    Some(match (a, b) {
        ('き', 'ゃ') => "kya", ('き', 'ゅ') => "kyu", ('き', 'ょ') => "kyo",
        ('し', 'ゃ') => "sha", ('し', 'ゅ') => "shu", ('し', 'ょ') => "sho",
        ('ち', 'ゃ') => "cha", ('ち', 'ゅ') => "chu", ('ち', 'ょ') => "cho",
        ('に', 'ゃ') => "nya", ('に', 'ゅ') => "nyu", ('に', 'ょ') => "nyo",
        ('ひ', 'ゃ') => "hya", ('ひ', 'ゅ') => "hyu", ('ひ', 'ょ') => "hyo",
        ('み', 'ゃ') => "mya", ('み', 'ゅ') => "myu", ('み', 'ょ') => "myo",
        ('り', 'ゃ') => "rya", ('り', 'ゅ') => "ryu", ('り', 'ょ') => "ryo",
        ('ぎ', 'ゃ') => "gya", ('ぎ', 'ゅ') => "gyu", ('ぎ', 'ょ') => "gyo",
        ('じ', 'ゃ') => "ja",  ('じ', 'ゅ') => "ju",  ('じ', 'ょ') => "jo",
        ('び', 'ゃ') => "bya", ('び', 'ゅ') => "byu", ('び', 'ょ') => "byo",
        ('ぴ', 'ゃ') => "pya", ('ぴ', 'ゅ') => "pyu", ('ぴ', 'ょ') => "pyo",
        ('ふ', 'ぁ') => "fa",  ('ふ', 'ぃ') => "fi",  ('ふ', 'ぇ') => "fe", ('ふ', 'ぉ') => "fo",
        ('て', 'ぃ') => "ti",  ('で', 'ぃ') => "di",  ('ゔ', 'ぁ') => "va", ('ゔ', 'ぃ') => "vi",
        _ => return None,
    })
}

fn kana_single(c: char) -> Option<&'static str> {
    Some(match c {
        'あ' | 'ぁ' => "a",  'い' | 'ぃ' => "i",  'う' | 'ぅ' => "u",  'え' | 'ぇ' => "e",  'お' | 'ぉ' => "o",
        'か' => "ka", 'き' => "ki", 'く' => "ku", 'け' => "ke", 'こ' => "ko",
        'さ' => "sa", 'し' => "shi",'す' => "su", 'せ' => "se", 'そ' => "so",
        'た' => "ta", 'ち' => "chi",'つ' => "tsu",'て' => "te", 'と' => "to",
        'な' => "na", 'に' => "ni", 'ぬ' => "nu", 'ね' => "ne", 'の' => "no",
        'は' => "ha", 'ひ' => "hi", 'ふ' => "fu", 'へ' => "he", 'ほ' => "ho",
        'ま' => "ma", 'み' => "mi", 'む' => "mu", 'め' => "me", 'も' => "mo",
        'や' | 'ゃ' => "ya", 'ゆ' | 'ゅ' => "yu", 'よ' | 'ょ' => "yo",
        'ら' => "ra", 'り' => "ri", 'る' => "ru", 'れ' => "re", 'ろ' => "ro",
        'わ' | 'ゎ' => "wa", 'ゐ' => "wi", 'ゑ' => "we", 'を' => "wo", 'ん' => "n",
        'が' => "ga", 'ぎ' => "gi", 'ぐ' => "gu", 'げ' => "ge", 'ご' => "go",
        'ざ' => "za", 'じ' => "ji", 'ず' => "zu", 'ぜ' => "ze", 'ぞ' => "zo",
        'だ' => "da", 'ぢ' => "ji", 'づ' => "zu", 'で' => "de", 'ど' => "do",
        'ば' => "ba", 'び' => "bi", 'ぶ' => "bu", 'べ' => "be", 'ぼ' => "bo",
        'ぱ' => "pa", 'ぴ' => "pi", 'ぷ' => "pu", 'ぺ' => "pe", 'ぽ' => "po",
        'ゔ' => "vu",
        _ => return None,
    })
}

fn romanize_cyrillic(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 2);
    for c in text.chars() {
        let lower = c.to_lowercase().next().unwrap_or(c);
        let upper = c.is_uppercase();
        let mapped = match lower {
            'а' => Some("a"),  'б' => Some("b"),  'в' => Some("v"),  'г' => Some("g"),  'д' => Some("d"),
            'е' => Some("e"),  'ё' => Some("yo"), 'ж' => Some("zh"), 'з' => Some("z"),  'и' => Some("i"),
            'й' => Some("y"),  'к' => Some("k"),  'л' => Some("l"),  'м' => Some("m"),  'н' => Some("n"),
            'о' => Some("o"),  'п' => Some("p"),  'р' => Some("r"),  'с' => Some("s"),  'т' => Some("t"),
            'у' => Some("u"),  'ф' => Some("f"),  'х' => Some("kh"), 'ц' => Some("ts"), 'ч' => Some("ch"),
            'ш' => Some("sh"), 'щ' => Some("shch"), 'ъ' => Some(""), 'ы' => Some("y"),  'ь' => Some(""),
            'э' => Some("e"),  'ю' => Some("yu"), 'я' => Some("ya"), 'і' => Some("i"),  'ї' => Some("yi"),
            'є' => Some("ye"), 'ґ' => Some("g"),
            _ => None,
        };
        match mapped {
            Some(s) if upper && !s.is_empty() => {
                let mut chs = s.chars();
                if let Some(first) = chs.next() {
                    out.push(first.to_ascii_uppercase());
                    out.push_str(chs.as_str());
                }
            }
            Some(s) => out.push_str(s),
            None => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn korean_lyrics_skip_romanisation_in_a_korean_app() {
        use natki_core::lyrics::models::{LyricLine, LyricsProvider, LyricsSync};
        let lyrics = || {
            let lines = ["사랑해 너를", "보고 싶어 오늘도", "너만 생각해"]
                .iter()
                .enumerate()
                .map(|(i, t)| LyricLine::new(i, i as f64, t.to_string(), Vec::new(), None, None, None, None))
                .collect();
            Lyrics::new(lines, LyricsSync::Line, LyricsProvider::BetterLyrics)
        };
        let mut ko = lyrics();
        pollster::block_on(populate_romanisation(&mut ko, true, true));
        assert!(ko.lines.iter().all(|l| l.sub_line.is_none()));
        let mut en = lyrics();
        pollster::block_on(populate_romanisation(&mut en, true, false));
        assert_eq!(en.lines[0].sub_line.as_deref(), Some("saranghae neoreul"));
    }

    #[test]
    fn lone_n_joins_the_syllable_before() {
        let r = |start, end, text: &str| Ruby { start, end, text: text.into() };
        let folded = fold_codas(vec![r(0, 3, "ta"), r(3, 6, "n"), r(6, 9, "da")]);
        let read: Vec<String> = folded.iter().map(|t| super::super::hangul::from_romaji(&t.text)).collect();
        assert_eq!(read, ["탄", "다"]);
        assert_eq!((folded[0].start, folded[0].end), (0, 6));
    }

    #[test]
    fn romanizes_hangul_and_kana_cleanly() {
        assert_eq!(romanize_offline("사랑해", Script::Korean).as_deref(), Some("saranghae"));
        assert_eq!(romanize_offline("ダーリン もう", Script::Japanese).as_deref(), Some("daarin mou"));
        assert_eq!(romanize_offline("Привет", Script::Cyrillic).as_deref(), Some("Privet"));
    }

    #[test]
    fn kanji_get_their_readings_word_by_word() {
        let line = "君はほんとにわかってないよ";
        let ruby = ruby_for(line, Script::Japanese);
        assert!(!ruby.is_empty());
        // 君 is read, not left as it is
        assert_eq!(&line[ruby[0].start..ruby[0].end], "君");
        assert_eq!(ruby[0].text, "kimi");
        let read = reading_line(line, &ruby);
        assert!(read.is_ascii(), "every character got a reading: {read}");
        assert!(read.contains("wakat"), "a small tsu doubles the next sound: {read}");
    }

    #[test]
    fn spaced_words_and_look_alike_kanji_still_read() {
        // the spaces between timed words and the radical look-alikes some providers send
        let line = "沈 む ように";
        let ruby = ruby_for(line, Script::Japanese);
        assert_eq!(&line[ruby[0].start..ruby[0].end], "沈 む");
        assert_eq!(ruby[0].text, "shizumu");
        // the look-alikes are read like the kanji they stand for, on the characters as they're drawn
        let pair = "⼆⼈ だけの";
        let ruby = ruby_for(pair, Script::Japanese);
        assert_eq!(&pair[ruby[0].start..ruby[0].end], "⼆");
        assert!(reading_line(pair, &ruby).is_ascii());
        let all = "全 てが";
        assert!(reading_line(all, &ruby_for(all, Script::Japanese)).starts_with("subete"));
    }

    #[test]
    fn chinese_gets_pinyin_per_character() {
        let ruby = ruby_for("我爱你", Script::Chinese);
        assert_eq!(ruby.iter().map(|r| r.text.as_str()).collect::<Vec<_>>(), ["wo", "ai", "ni"]);
    }

    #[test]
    fn detects_japanese_even_with_kanji() {
        let lines = vec!["ダーリンもう離さないで".to_string(), "味気ない世界も悪くない".to_string()];
        assert_eq!(detect_script(&lines), Script::Japanese);
    }
}
