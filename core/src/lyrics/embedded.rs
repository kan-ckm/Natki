// reads lyrics embedded directly inside audio tags (ID3v2 SYLT/USLT/TXXX, Vorbis LYRICS, MP4 ©lyr) without decoding audio

use lofty::config::ParseOptions;
use lofty::file::{AudioFile, FileType, TaggedFileExt};
use lofty::id3::v2::{Frame, SynchronizedTextFrame, TimestampFormat};
use lofty::mpeg::MpegFile;
use lofty::probe::Probe;
use lofty::tag::{ItemKey, Tag};
use regex::Regex;
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::sync::LazyLock;

static LRC_TS_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[\d{1,2}:\d{2}(?:[.:]\d{1,3})?\]").unwrap());

const LYRIC_KEYS: &[&str] = &[
    "LYRICS",
    "UNSYNCEDLYRICS",
    "UNSYNCED LYRICS",
    "SYNCEDLYRICS",
    "SYNCLYRICS",
    "LYRICS_SYNCED",
];

fn is_lyric_key(key: &str) -> bool {
    let upper = key.trim().to_ascii_uppercase();
    LYRIC_KEYS.contains(&upper.as_str())
}

// returns synced lyrics over plain text when the file carries embedded lyrics
pub fn extract_embedded_lyrics(path: &Path) -> Option<String> {
    if !path.is_file() {
        return None;
    }
    let mut candidates = Vec::new();
    let mut is_mpeg = false;

    if let Ok(tagged) = Probe::open(path)
        .and_then(|p| Ok(p.options(ParseOptions::new().read_properties(false)).read()))
        .and_then(|r| r)
    {
        is_mpeg = tagged.file_type() == FileType::Mpeg;
        if let Some(primary) = tagged.primary_tag() {
            collect_from_tag(primary, &mut candidates);
        }
        for tag in tagged.tags() {
            if tagged
                .primary_tag()
                .is_some_and(|p| p.tag_type() == tag.tag_type())
            {
                continue;
            }
            collect_from_tag(tag, &mut candidates);
        }
    }

    // lofty's generic Tag discards unmapped TXXX frames (e.g. TXXX:SYNCEDLYRICS) and keeps SYLT as raw binary
    if is_mpeg || has_id3_header(path) {
        if let Ok(mut file) = File::open(path) {
            if let Ok(mpeg) = MpegFile::read_from(&mut file, ParseOptions::new().read_properties(false)) {
                if let Some(id3v2) = mpeg.id3v2() {
                    for frame in id3v2 {
                        match frame {
                            Frame::Binary(bin)
                                if matches!(bin.id().as_str(), "SYLT" | "SLT") =>
                            {
                                if let Ok(sylt) =
                                    SynchronizedTextFrame::parse(&bin.data, bin.flags())
                                {
                                    if sylt.timestamp_format == TimestampFormat::MS {
                                        if let Some(lrc) = sylt_to_lrc(&sylt.content) {
                                            candidates.push(lrc);
                                        }
                                    }
                                }
                            }
                            Frame::UserText(txxx) if is_lyric_key(&txxx.description) => {
                                candidates.push(txxx.content.to_string());
                            }
                            Frame::UnsynchronizedText(uslt) => {
                                candidates.push(uslt.content.to_string());
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
    }

    pick_best_embedded(candidates)
}

fn has_id3_header(path: &Path) -> bool {
    let Ok(mut file) = File::open(path) else {
        return false;
    };
    let mut head = [0u8; 3];
    file.read_exact(&mut head).is_ok() && &head == b"ID3"
}

fn collect_from_tag(tag: &Tag, out: &mut Vec<String>) {
    for item in tag.items() {
        if matches!(item.key(), ItemKey::Lyrics | ItemKey::UnsyncLyrics) {
            if let Some(text) = item.value().text() {
                out.push(text.to_string());
            }
        }
    }
}

fn sylt_to_lrc(entries: &[(u32, String)]) -> Option<String> {
    if entries.is_empty() {
        return None;
    }
    let breaks_mark_lines = entries
        .iter()
        .any(|(_, text)| text.starts_with('\n') || text.starts_with('\r'));
    let mut lines: Vec<(u32, String)> = Vec::new();
    for (ms, text) in entries {
        let starts_line = !breaks_mark_lines
            || lines.is_empty()
            || text.starts_with('\n')
            || text.starts_with('\r');
        if starts_line {
            let clean = if breaks_mark_lines {
                text.trim_start_matches(['\r', '\n'])
            } else {
                text.trim()
            };
            lines.push((*ms, clean.to_string()));
        } else if let Some(last) = lines.last_mut() {
            last.1.push_str(text);
        }
    }
    let rendered: Vec<String> = lines
        .into_iter()
        .filter_map(|(ms, text)| {
            let trimmed = text.trim();
            (!trimmed.is_empty()).then(|| {
                let mins = ms / 60_000;
                let secs = (ms / 1000) % 60;
                let centis = (ms % 1000) / 10;
                format!("[{mins:02}:{secs:02}.{centis:02}]{trimmed}")
            })
        })
        .collect();
    (!rendered.is_empty()).then(|| rendered.join("\n"))
}

fn pick_best_embedded(candidates: Vec<String>) -> Option<String> {
    let cleaned: Vec<String> = candidates
        .into_iter()
        .map(|s| {
            s.replace("\r\n", "\n")
                .replace('\r', "\n")
                .trim_matches(|c: char| c == '\0' || c.is_whitespace())
                .to_string()
        })
        .filter(|s| !s.is_empty())
        .collect();
    cleaned
        .iter()
        .find(|s| LRC_TS_RE.is_match(s))
        .cloned()
        .or_else(|| cleaned.into_iter().next())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lyrics::models::{LyricsProvider, LyricsSync};
    use crate::lyrics::parser::LyricsParser;
    use lofty::config::WriteOptions;
    use lofty::id3::v2::{
        BinaryFrame, FrameId, Id3v2Tag, SyncTextContentType, UnsynchronizedTextFrame,
    };
    use lofty::tag::TagExt;
    use lofty::TextEncoding;
    use std::borrow::Cow;
    use std::io::Write;

    #[test]
    fn sylt_to_lrc_handles_lines_and_newline_chunks() {
        let lines = vec![
            (12_340, "First line".to_string()),
            (16_000, "Second line".to_string()),
        ];
        assert_eq!(
            sylt_to_lrc(&lines).as_deref(),
            Some("[00:12.34]First line\n[00:16.00]Second line")
        );

        let chunks = vec![
            (1_000, "Hello ".to_string()),
            (1_500, "world".to_string()),
            (3_200, "\nNext ".to_string()),
            (3_700, "line".to_string()),
        ];
        assert_eq!(
            sylt_to_lrc(&chunks).as_deref(),
            Some("[00:01.00]Hello world\n[00:03.20]Next line")
        );
    }

    #[test]
    fn pick_best_prefers_synced_and_strips_control_chars() {
        let picked = pick_best_embedded(vec![
            "Plain line\r\nSecond line\0".to_string(),
            "\0[00:05.00]Synced line\r\n[00:10.00]More\0".to_string(),
        ]);
        assert_eq!(picked.as_deref(), Some("[00:05.00]Synced line\n[00:10.00]More"));
        assert_eq!(pick_best_embedded(vec!["  \0\r\n  ".to_string()]), None);
    }

    #[test]
    fn missing_file_returns_none() {
        assert_eq!(extract_embedded_lyrics(Path::new("/nonexistent/natki_missing.mp3")), None);
    }

    #[test]
    fn extracts_id3v2_sylt_over_uslt_and_parses_as_synced() {
        let tmp = std::env::temp_dir().join(format!("natki_embedded_lyrics_{}.mp3", std::process::id()));
        {
            let mut f = File::create(&tmp).unwrap();
            // minimal silent MPEG1 Layer3 frame bytes so lofty recognizes it as an MP3 file
            f.write_all(&[0xFF, 0xFB, 0x90, 0x00]).unwrap();
            f.write_all(&[0u8; 414]).unwrap();
        }
        let mut tag = Id3v2Tag::new();
        tag.insert(Frame::UnsynchronizedText(UnsynchronizedTextFrame::new(
            TextEncoding::UTF8,
            *b"eng",
            "",
            "Plain fallback line\nAnother plain line",
        )));
        let sylt = SynchronizedTextFrame::new(
            TextEncoding::UTF8,
            *b"eng",
            TimestampFormat::MS,
            SyncTextContentType::Lyrics,
            None,
            vec![
                (1_500, "First synced line".into()),
                (4_250, "Second synced line".into()),
            ],
        );
        let sylt_bytes = sylt.as_bytes(WriteOptions::default()).unwrap();
        tag.insert(Frame::Binary(BinaryFrame::new(
            FrameId::Valid(Cow::Borrowed("SYLT")),
            sylt_bytes,
        )));
        tag.save_to_path(&tmp, WriteOptions::default()).unwrap();

        let raw = extract_embedded_lyrics(&tmp);
        let _ = std::fs::remove_file(&tmp);
        let raw = raw.expect("expected embedded lyrics from ID3v2 SYLT");
        let parsed = LyricsParser::parse(&raw, LyricsProvider::Module).expect("expected valid LRC");
        assert_eq!(parsed.sync, LyricsSync::Line);
        assert_eq!(parsed.lines.len(), 2);
        assert_eq!(parsed.lines[0].text, "First synced line");
        assert_eq!(parsed.lines[1].text, "Second synced line");
    }
}
