// Shared zero-dependency offline romanization and script folding for lyrics display and cross-script track matching.

use crate::lyrics::models::Ruby;

// Revised romanization of Korean via Unicode Hangul syllable decomposition.
pub fn romanize_hangul(text: &str) -> String {
    const INITIAL: [&str; 19] = ["g", "kk", "n", "d", "tt", "r", "m", "b", "pp", "s", "ss", "", "j", "jj", "ch", "k", "t", "p", "h"];
    const MEDIAL: [&str; 21] = [
        "a", "ae", "ya", "yae", "eo", "e", "yeo", "ye", "o", "wa", "wae", "oe", "yo", "u", "wo", "we", "wi", "yu", "eu", "ui", "i",
    ];
    const FINAL: [&str; 28] = [
        "", "k", "k", "k", "n", "n", "n", "t", "l", "k", "m", "p", "l", "l", "p", "l", "m", "p", "p", "t", "t", "ng", "t", "t", "k", "t", "p", "t",
    ];

    let mut out = String::with_capacity(text.len() * 2);
    for ch in text.chars() {
        let u = ch as u32;
        if (0xAC00..=0xD7A3).contains(&u) {
            let idx = (u - 0xAC00) as usize;
            let ini = idx / (21 * 28);
            let med = (idx / 28) % 21;
            let fin = idx % 28;
            out.push_str(INITIAL[ini]);
            out.push_str(MEDIAL[med]);
            out.push_str(FINAL[fin]);
        } else {
            out.push(ch);
        }
    }
    out
}

// Hepburn romanisation for Hiragana and Katakana (handles digraphs, small tsu gemination, and long vowel marks).
pub fn romanize_kana(text: &str) -> String {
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

// Cyrillic to Latin transliteration preserving ASCII letter case.
pub fn romanize_cyrillic(text: &str) -> String {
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

// Folds common Traditional Chinese and Japanese Shinjitai music characters to a canonical form.
pub fn fold_cjk_variants(text: &str) -> String {
    text.chars()
        .map(|ch| match ch {
            '愛' => '爱', '夢' => '梦', '風' => '风', '樂' => '乐', '聲' => '声',
            '時' => '时', '間' => '间', '見' => '见', '聽' => '听', '說' => '说',
            '開' => '开', '關' => '关', '門' => '门', '雲' => '云', '國' => '国',
            '長' => '长', '飛' => '飞', '點' => '点', '頭' => '头', '體' => '体',
            '會' => '会', '來' => '来', '後' => '后', '裡' => '里', '為' => '为',
            '與' => '与', '無' => '无', '從' => '从', '對' => '对', '學' => '学',
            '書' => '书', '畫' => '画', '寫' => '写', '紅' => '红', '藍' => '蓝',
            '綠' => '绿', '黃' => '黄', '黒' => '黑', '邊' => '边', '過' => '过',
            '還' => '还', '這' => '这', '個' => '个', '們' => '们', '嗎' => '吗',
            '麼' => '么', '萬' => '万', '億' => '亿', '東' => '东', '亞' => '亚',
            '臺' => '台', '灣' => '湾', '廣' => '广', '陳' => '陈', '張' => '张',
            '楊' => '杨', '趙' => '赵', '鄧' => '邓', '鄭' => '郑', '謝' => '谢',
            '許' => '许', '葉' => '叶', '蘇' => '苏', '盧' => '卢', '羅' => '罗',
            '劉' => '刘', '孫' => '孙', '馬' => '马', '鐘' => '钟', '魚' => '鱼',
            '鳥' => '鸟', '龍' => '龙', '鳳' => '凤', '櫻' | '桜' => '樱',
            '戀' => '恋', '淚' | '涙' => '泪', '駅' => '驿', '劍' | '剣' => '剑',
            '藥' | '薬' => '药', '響' => '响', '惡' | '悪' => '恶',
            '戰' | '戦' => '战', '殘' | '残' => '残', '鐵' | '鉄' => '铁',
            '銀' => '银', '鏡' => '镜', '鍵' => '键', '離' => '离', '難' => '难',
            '霧' => '雾', '陽' => '阳', '陰' => '阴', '際' => '际', '隨' => '随',
            '隱' => '隐', '願' => '愿', '顏' | '顔' => '颜', '飄' => '飘',
            '飲' => '饮', '餘' => '余', '鳴' => '鸣', '華' => '华', '電' => '电',
            '車' => '车', '氣' => '气', '發' => '发', '覺' => '觉', '遠' => '远',
            '靜' => '静', '歌' => '歌',
            other => other,
        })
        .collect()
}

pub fn has_non_latin_script(text: &str) -> bool {
    text.chars().any(|c| {
        matches!(
            c as u32,
            0x0400..=0x04FF | // Cyrillic
            0x3040..=0x30FF | // Hiragana & Katakana
            0x3400..=0x4DBF | // CJK Extension A
            0x4E00..=0x9FFF | // CJK Unified Ideographs
            0xAC00..=0xD7AF | // Hangul Syllables
            0xF900..=0xFAFF   // CJK Compatibility Ideographs
        )
    })
}

// Applies offline script transliteration and CJK variant folding for cross-script matching.
pub fn transliterate_for_matching(text: &str) -> String {
    let hangul = romanize_hangul(text);
    let kana = romanize_kana(&hangul);
    let cyr = romanize_cyrillic(&kana);
    fold_cjk_variants(&cyr)
}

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

pub fn is_han(c: char) -> bool {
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

// every chinese character of a line as pinyin, without its tone
pub fn pinyin_ruby(text: &str) -> Vec<Ruby> {
    use pinyin::ToPinyin;
    text.char_indices()
        .filter(|(_, c)| is_han(*c))
        .filter_map(|(at, c)| c.to_pinyin().map(|p| Ruby { start: at, end: at + c.len_utf8(), text: p.plain().to_string() }))
        .collect()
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

// how a line sounds in latin letters, without a dictionary. japanese kanji can't be read without one, so a line with any gets none
pub fn read_line(text: &str, script: Script) -> Option<String> {
    match script {
        Script::Chinese => {
            let ruby = pinyin_ruby(text);
            (!ruby.is_empty()).then(|| reading_line(text, &ruby))
        }
        Script::Japanese if text.chars().any(is_han) => None,
        _ => romanize_offline(text, script),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transliterates_hangul_kana_cyrillic_and_folds_cjk() {
        assert_eq!(romanize_hangul("사랑해"), "saranghae");
        assert_eq!(romanize_kana("ダーリン もう"), "daarin mou");
        assert_eq!(romanize_cyrillic("Привет"), "Privet");
        assert_eq!(fold_cjk_variants("告白氣球"), "告白气球");
        assert_eq!(fold_cjk_variants("殘酷天使"), "残酷天使");
        assert_eq!(fold_cjk_variants("櫻"), fold_cjk_variants("桜"));
        assert!(has_non_latin_script("アイドル"));
        assert!(has_non_latin_script("Кино"));
        assert!(!has_non_latin_script("Nơi Này Có Anh"));
        assert_eq!(transliterate_for_matching("ヨアソビ"), "yoasobi");
    }

    #[test]
    fn a_line_is_read_only_as_far_as_it_can_be() {
        assert_eq!(read_line("我 love 你", Script::Chinese).as_deref(), Some("wo love ni"));
        assert_eq!(read_line("사랑해", Script::Korean).as_deref(), Some("saranghae"));
        assert_eq!(read_line("もう", Script::Japanese).as_deref(), Some("mou"));
        assert_eq!(read_line("夜に駆ける", Script::Japanese), None);
        assert_eq!(read_line("Hello", Script::Korean), None);
    }
}
