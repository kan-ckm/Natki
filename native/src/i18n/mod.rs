// the app's words in vietnamese: the english text written in the code is the key, so text() swaps a &'static str as it's drawn and call sites stay as they are
// owned text (song titles, lyrics, typed words) is never looked up, so a song called "Home" stays "Home"; formatted ui lines go through tr() by hand

mod vi;

use vi::{PATTERNS_VI, VI};
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

const SYSTEM: u8 = 0;
const ENGLISH: u8 = 1;
const VIETNAMESE: u8 = 2;

static CHOICE: AtomicU8 = AtomicU8::new(SYSTEM);

// "system", "en" or "vi", from the language setting (legacy "ko" falls back to system/English)
pub fn set_choice(choice: &str) {
    let v = match choice {
        "en" => ENGLISH,
        "vi" => VIETNAMESE,
        _ => SYSTEM,
    };
    CHOICE.store(v, Ordering::Relaxed);
}

// returns ENGLISH or VIETNAMESE for the effective language (also used as a tray snapshot key)
pub fn active() -> u8 {
    match CHOICE.load(Ordering::Relaxed) {
        ENGLISH => ENGLISH,
        VIETNAMESE => VIETNAMESE,
        _ => system_lang(),
    }
}

fn system_lang() -> u8 {
    static L: OnceLock<u8> = OnceLock::new();
    *L.get_or_init(|| match sys_locale::get_locale() {
        Some(l) if l.to_ascii_lowercase().starts_with("vi") => VIETNAMESE,
        _ => ENGLISH,
    })
}

fn vi_table() -> &'static HashMap<&'static str, &'static str> {
    static T: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    T.get_or_init(|| VI.iter().copied().collect())
}

// the vietnamese for one exact english string, whatever the language setting
pub fn vi(s: &str) -> Option<&'static str> {
    vi_table().get(s).copied()
}

// what to draw for s in the app's language
pub fn tr<'a>(s: Cow<'a, str>) -> Cow<'a, str> {
    if active() != VIETNAMESE || s.is_empty() {
        return s;
    }
    if let Some(t) = vi(&s) {
        return Cow::Borrowed(t);
    }
    for (en, pat) in PATTERNS_VI {
        if let Some(out) = fill_with(en, pat, &s, vi) {
            return Cow::Owned(out);
        }
    }
    s
}

pub fn tr_str(s: &'static str) -> &'static str {
    if active() == VIETNAMESE {
        vi(s).unwrap_or(s)
    } else {
        s
    }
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
    fn table_has_no_duplicate_keys() {
        assert_eq!(vi_table().len(), VI.len());
        let pat_set: std::collections::HashSet<&str> = PATTERNS_VI.iter().map(|(k, _)| *k).collect();
        assert_eq!(pat_set.len(), PATTERNS_VI.len());
    }

    #[test]
    fn set_choice_switches_vietnamese_and_english() {
        let prev = CHOICE.load(Ordering::Relaxed);
        set_choice("vi");
        assert_eq!(active(), VIETNAMESE);
        assert_eq!(tr_str("Settings"), "Cài đặt");
        assert_eq!(tr("5 songs".into()).as_ref(), "5 bài hát");
        set_choice("en");
        assert_eq!(active(), ENGLISH);
        assert_eq!(tr_str("Settings"), "Settings");
        set_choice("ko");
        assert_eq!(active(), system_lang());
        CHOICE.store(prev, Ordering::Relaxed);
    }

    #[test]
    fn cute_toast_patterns_translate_to_vietnamese() {
        let tr_vi = |s: &str| -> String {
            if let Some(t) = vi(s) {
                return t.to_string();
            }
            for (en, pat) in PATTERNS_VI {
                if let Some(out) = fill_with(en, pat, s, vi) {
                    return out;
                }
            }
            s.to_string()
        };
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
