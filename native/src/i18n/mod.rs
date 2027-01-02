// the app's words in other languages: the english text written in the code is the key, so text() swaps a &'static str as it's drawn and call sites stay as they are
// owned text (song titles, lyrics, typed words) is never looked up, so a song called "Home" stays "Home"; formatted ui lines go through tr() by hand

mod de;
mod vi;
mod zh_hant;

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

const SYSTEM: u8 = 0;
const ENGLISH: u8 = 1;
const VIETNAMESE: u8 = 2;
const GERMAN: u8 = 3;
const CHINESE: u8 = 4;

// what the language setting saves and the name each language gives itself, in the order of the numbers above
pub const CHOICES: [(&str, &str); 5] = [("system", "System"), ("en", "English"), ("vi", "Tiếng Việt"), ("de", "Deutsch"), ("zh-Hant", "繁體中文")];

static CHOICE: AtomicU8 = AtomicU8::new(SYSTEM);

struct Table {
    words: &'static [(&'static str, &'static str)],
    patterns: &'static [(&'static str, &'static str)],
    by_key: OnceLock<HashMap<&'static str, &'static str>>,
}

impl Table {
    const fn new(words: &'static [(&'static str, &'static str)], patterns: &'static [(&'static str, &'static str)]) -> Self {
        Self { words, patterns, by_key: OnceLock::new() }
    }

    fn word(&self, s: &str) -> Option<&'static str> {
        self.by_key.get_or_init(|| self.words.iter().copied().collect()).get(s).copied()
    }

    fn line(&self, s: &str) -> Option<Cow<'static, str>> {
        if let Some(t) = self.word(s) {
            return Some(Cow::Borrowed(t));
        }
        self.patterns.iter().find_map(|(en, pat)| fill_with(en, pat, s, |w| self.word(w))).map(Cow::Owned)
    }
}

static VI: Table = Table::new(vi::VI, vi::PATTERNS_VI);
static DE: Table = Table::new(de::DE, de::PATTERNS_DE);
static ZH_HANT: Table = Table::new(zh_hant::ZH_HANT, zh_hant::PATTERNS_ZH_HANT);

fn table(lang: u8) -> Option<&'static Table> {
    match lang {
        VIETNAMESE => Some(&VI),
        GERMAN => Some(&DE),
        CHINESE => Some(&ZH_HANT),
        _ => None,
    }
}

// one of CHOICES; anything else, like the korean older versions had, follows the computer
pub fn set_choice(choice: &str) {
    let v = CHOICES.iter().position(|(saved, _)| *saved == choice).map_or(SYSTEM, |i| i as u8);
    CHOICE.store(v, Ordering::Relaxed);
}

// the language in use, never SYSTEM (also used as a tray snapshot key)
pub fn active() -> u8 {
    match CHOICE.load(Ordering::Relaxed) {
        SYSTEM => {
            static L: OnceLock<u8> = OnceLock::new();
            *L.get_or_init(|| lang_of(system_locale()))
        }
        chosen => chosen,
    }
}

fn system_locale() -> &'static str {
    static L: OnceLock<String> = OnceLock::new();
    L.get_or_init(|| sys_locale::get_locale().unwrap_or_else(|| "en-US".into()))
}

// simplified chinese readers get english, since the traditional words aren't the ones they use
fn lang_of(locale: &str) -> u8 {
    let locale = locale.to_ascii_lowercase().replace('_', "-");
    let mut parts = locale.split('-');
    match parts.next() {
        Some("vi") => VIETNAMESE,
        Some("de") => GERMAN,
        Some("zh") if parts.clone().any(|p| p == "hant") || (!parts.clone().any(|p| p == "hans") && parts.any(|p| matches!(p, "tw" | "hk" | "mo"))) => CHINESE,
        _ => ENGLISH,
    }
}

// the locale fonts are picked by: chinese characters share codes across regions, and only this tells the font which shapes to draw
pub fn font_locale() -> &'static str {
    font_locale_for(active(), system_locale())
}

fn font_locale_for(lang: u8, system: &'static str) -> &'static str {
    if lang == CHINESE && system != "zh-HK" {
        "zh-TW"
    } else {
        system
    }
}

// the vietnamese for one exact english string, whatever the language setting
pub fn vi(s: &str) -> Option<&'static str> {
    VI.word(s)
}

// what to draw for s in the app's language
pub fn tr<'a>(s: Cow<'a, str>) -> Cow<'a, str> {
    if s.is_empty() {
        return s;
    }
    table(active()).and_then(|t| t.line(&s)).unwrap_or(s)
}

pub fn tr_str(s: &'static str) -> &'static str {
    table(active()).and_then(|t| t.word(s)).unwrap_or(s)
}

// how many songs a list holds, worded the same on every page
pub fn song_count(count: usize) -> String {
    match count {
        0 => tr_str("No songs yet").into(),
        1 => tr_str("1 song").into(),
        n => tr(format!("{n} songs").into()).into_owned(),
    }
}

fn fill_with(en: &str, target_pat: &str, s: &str, lookup: impl Fn(&str) -> Option<&'static str>) -> Option<String> {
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
        // a hole holding a ui word (a playlist called "Liked songs") reads in the active language too, but a name in quotes stays as it's written
        let quoted = pieces[i - 1].ends_with('\u{201c}');
        caps.push(lookup(cap).filter(|_| !quoted).unwrap_or(cap));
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
    fn fills_patterns_in_vietnamese_order() {
        assert_eq!(fill_with("{n} songs", "{} bài hát", "12 songs", vi).as_deref(), Some("12 bài hát"));
        assert_eq!(
            fill_with("Added {n} songs to {}.", "Đã thêm {0} bài vào {1}.", "Added 3 songs to Liked songs.", vi).as_deref(),
            Some("Đã thêm 3 bài vào Bài đã thích.")
        );
        assert_eq!(
            fill_with("Downloading {n}/{n} · {n} failed", "Đang tải {}/{} · {} lỗi", "Downloading 2/5 · 1 failed", vi).as_deref(),
            Some("Đang tải 2/5 · 1 lỗi")
        );
        assert_eq!(fill_with("{n} songs", "{} bài hát", "Love songs", vi), None);
    }

    #[test]
    fn broad_patterns_leave_the_closer_ones_alone() {
        assert_eq!(VI.line("Syncing library with Pixel...").as_deref(), Some("Đang đồng bộ thư viện với Pixel..."));
        assert_eq!(VI.line("Syncing Mưa đêm...").as_deref(), Some("Đang đồng bộ Mưa đêm..."));
        assert_eq!(VI.line("Spotify is up to date (12 checked, 3 unmatched).").as_deref(), Some("Spotify đã đồng bộ mới nhất (đã kiểm tra 12, 3 bài chưa khớp)."));
    }

    #[test]
    fn a_greeting_keeps_the_name_it_is_for() {
        for (t, said) in [
            (&VI, ["Chào buổi sáng, Kan", "Chào buổi chiều, Kan", "Chào buổi tối, Kan", "Đêm rồi, Kan"]),
            (&DE, ["Guten Morgen, Kan", "Guten Tag, Kan", "Guten Abend, Kan", "Schon spät, Kan"]),
            (&ZH_HANT, ["早安，Kan", "午安，Kan", "晚安，Kan", "夜深了，Kan"]),
        ] {
            for (hello, said) in ["Good morning", "Good afternoon", "Good evening", "It's late"].into_iter().zip(said) {
                assert_eq!(t.line(&format!("{hello}, Kan")).as_deref(), Some(said));
                assert_eq!(t.word(hello), said.strip_suffix(", Kan").or(said.strip_suffix("，Kan")));
            }
        }
    }

    #[test]
    fn a_song_named_like_a_ui_word_keeps_its_name() {
        assert!(VI.word("Home").is_some());
        assert_eq!(VI.line("Downloaded \u{201c}Home\u{201d}.").as_deref(), Some("Đã tải xuống “Home”."));
    }

    #[test]
    fn tables_have_no_duplicate_keys() {
        for t in [&VI, &DE, &ZH_HANT] {
            t.word("Home");
            assert_eq!(t.by_key.get().unwrap().len(), t.words.len());
            let patterns: std::collections::HashSet<&str> = t.patterns.iter().map(|(k, _)| *k).collect();
            assert_eq!(patterns.len(), t.patterns.len());
        }
    }

    // a hole left out of a translation drops a number or a name, and an extra one makes the whole line fall back to english
    #[test]
    fn every_pattern_fills_all_its_holes() {
        for (name, t) in [("vi", &VI), ("de", &DE), ("zh-Hant", &ZH_HANT)] {
            for (en, pat) in t.patterns {
                let holes = en.matches('{').count();
                let mut line = en.replace("{n}", "7");
                for i in 0..line.matches("{}").count() {
                    line = line.replacen("{}", &format!("\u{27e6}{i}\u{27e7}"), 1);
                }
                let out = fill_with(en, pat, &line, |_| None).unwrap_or_else(|| panic!("{name}: {pat}"));
                assert_eq!(pat.matches('{').count(), holes, "{name}: {pat}");
                assert!(!out.contains('{') && line.matches('\u{27e6}').count() == out.matches('\u{27e6}').count(), "{name}: {out}");
            }
        }
    }

    #[test]
    fn set_choice_switches_languages() {
        let prev = CHOICE.load(Ordering::Relaxed);
        for (choice, lang, word, songs) in [
            ("vi", VIETNAMESE, "Cài đặt", "5 bài hát"),
            ("de", GERMAN, "Einstellungen", "5 Songs"),
            ("zh-Hant", CHINESE, "設定", "5 首歌曲"),
            ("en", ENGLISH, "Settings", "5 songs"),
        ] {
            set_choice(choice);
            assert_eq!(active(), lang);
            assert_eq!(tr_str("Settings"), word);
            assert_eq!(tr("5 songs".into()), songs);
            assert_eq!(tr("A song nobody translated".into()), "A song nobody translated");
        }
        set_choice("ko");
        assert_eq!(active(), lang_of(system_locale()));
        CHOICE.store(prev, Ordering::Relaxed);
    }

    #[test]
    fn the_computers_language_picks_ours() {
        for (locale, lang) in [
            ("vi-VN", VIETNAMESE),
            ("de-AT", GERMAN),
            ("zh-TW", CHINESE),
            ("zh_HK", CHINESE),
            ("zh-Hant-TW", CHINESE),
            ("zh-CN", ENGLISH),
            ("zh-Hans-HK", ENGLISH),
            ("ko-KR", ENGLISH),
        ] {
            assert_eq!(lang_of(locale), lang, "{locale}");
        }
    }

    #[test]
    fn chinese_shapes_follow_the_app_language() {
        assert_eq!(font_locale_for(CHINESE, "vi-VN"), "zh-TW");
        assert_eq!(font_locale_for(CHINESE, "zh-HK"), "zh-HK");
        assert_eq!(font_locale_for(GERMAN, "ja"), "ja");
    }

    #[test]
    fn names_move_to_where_each_language_wants_them() {
        assert_eq!(DE.line("Added 3 songs to Liked songs.").as_deref(), Some("3 Songs zu Lieblingssongs hinzugefügt."));
        assert_eq!(ZH_HANT.line("Added 3 songs to Liked songs.").as_deref(), Some("已將 3 首歌曲加入「喜歡的歌曲」。"));
        assert_eq!(ZH_HANT.line("Showing 5 of 90 songs — search above to filter.").as_deref(), Some("顯示 90 首歌曲中的 5 首 — 可在上方搜尋篩選。"));
    }

    #[test]
    fn cute_toast_patterns_translate_to_vietnamese() {
        let tr_vi = |s: &str| VI.line(s).unwrap_or(Cow::Owned(s.to_string())).into_owned();
        assert_eq!(tr_vi("Auto-synced: +0.50s (85% confidence)"), "Đã căn lời: +0.50s (tin cậy 85%)");
        assert_eq!(tr_vi("Estimated offset: -0.25s (62% confidence · drift -280ms)"), "Ước lượng độ trễ: -0.25s (tin cậy 62% · lệch -280ms)");
        assert_eq!(tr_vi("Upgraded to FLAC (+45ms aligned)."), "Đã nâng lên FLAC (khớp +45ms).");
        assert_eq!(tr_vi("Upgraded to FLAC."), "Đã nâng lên FLAC.");
        assert_eq!(tr_vi("Applied EQ: Sony WH-1000XM5"), "Đã áp dụng EQ: Sony WH-1000XM5");
        assert_eq!(tr_vi("Applied FX: Night drive"), "Đã áp dụng hiệu ứng: Night drive");
        assert_eq!(tr_vi("Cleared 12 downloads (1.2 GB freed)."), "Đã xóa 12 bài đã tải (giải phóng 1.2 GB).");
        assert_eq!(tr_vi("Cleared 3 smart downloads (40 MB freed)."), "Đã xóa 3 bài tải thông minh (giải phóng 40 MB).");
        assert_eq!(tr_vi("YouTube Music connected as Lan."), "Đã kết nối YouTube Music với Lan.");
        assert_eq!(tr_vi("Removed downloaded file."), "Đã xóa tệp đã tải.");
        assert_eq!(tr_vi("Could not match lyrics to vocals."), "Không thể khớp lời với giọng hát.");
        assert_eq!(tr_vi("Backup exported."), "Đã xuất bản sao lưu.");
        assert_eq!(tr_vi("Found 12 local songs."), "Tìm thấy 12 bài nhạc trên máy.");
        assert_eq!(tr_vi("Following Sơn Tùng M-TP."), "Đã theo dõi Sơn Tùng M-TP.");
        assert_eq!(tr_vi("Unfollowed Sơn Tùng M-TP."), "Đã bỏ theo dõi Sơn Tùng M-TP.");
        assert_eq!(tr_vi("3 artists"), "3 nghệ sĩ");
        assert_eq!(tr_vi("12 plays"), "12 lượt nghe");
        assert_eq!(tr_vi("New release from Sơn Tùng M-TP."), "Phát hành mới từ Sơn Tùng M-TP.");
        assert_eq!(tr_vi("3 new releases from artists you follow."), "3 phát hành mới từ nghệ sĩ bạn theo dõi.");
        assert_eq!(tr_vi("Imported 5 artists from YouTube Music."), "Đã nhập 5 nghệ sĩ từ YouTube Music.");
        assert_eq!(tr_vi("Imported 2 artists from Spotify."), "Đã nhập 2 nghệ sĩ từ Spotify.");
    }
}
