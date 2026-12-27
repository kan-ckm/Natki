// ReplayGain & RFC 7845 R128 loudness metadata read from audio file tags via lofty

use lofty::config::ParseOptions;
use lofty::file::TaggedFileExt;
use lofty::probe::Probe;
use lofty::tag::{ItemKey, Tag};
use serde::{Deserialize, Serialize};
use std::path::Path;

// aligns ReplayGain's 89 dB (-18 LUFS) reference closer to modern -14 LUFS streams
pub const DEFAULT_PREAMP_DB: f32 = 3.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ReplayGainMode {
    #[default]
    Track,
    Album,
}

impl ReplayGainMode {
    pub fn from_str(s: &str) -> Self {
        if s.eq_ignore_ascii_case("album") {
            Self::Album
        } else {
            Self::Track
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Track => "track",
            Self::Album => "album",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplayGainInfo {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub track_gain_db: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub track_peak: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album_gain_db: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub album_peak: Option<f32>,
}

impl ReplayGainInfo {
    pub fn is_present(&self) -> bool {
        self.track_gain_db.is_some() || self.album_gain_db.is_some()
    }

    pub fn from_tagged(tagged: &lofty::file::TaggedFile) -> Option<Self> {
        let mut info = Self::default();
        if let Some(primary) = tagged.primary_tag() {
            read_tag(primary, &mut info);
        }
        for tag in tagged.tags() {
            if tagged
                .primary_tag()
                .is_some_and(|p| p.tag_type() == tag.tag_type())
            {
                continue;
            }
            read_tag(tag, &mut info);
        }
        info.is_present().then_some(info)
    }

    pub fn from_path(path: &Path) -> Option<Self> {
        if !path.is_file() {
            return None;
        }
        let tagged = Probe::open(path)
            .ok()?
            .options(ParseOptions::new().read_properties(false))
            .read()
            .ok()?;
        Self::from_tagged(&tagged)
    }

    // linear playback multiplier for the chosen mode, capped by peak headroom so files never clip
    pub fn linear_gain(&self, mode: ReplayGainMode, preamp_db: f32) -> Option<f32> {
        let (gain, peak) = match mode {
            ReplayGainMode::Album => {
                let g = self.album_gain_db.or(self.track_gain_db)?;
                let p = if self.album_gain_db.is_some() {
                    self.album_peak.or(self.track_peak)
                } else {
                    self.track_peak.or(self.album_peak)
                };
                (g, p)
            }
            ReplayGainMode::Track => {
                let g = self.track_gain_db.or(self.album_gain_db)?;
                let p = if self.track_gain_db.is_some() {
                    self.track_peak.or(self.album_peak)
                } else {
                    self.album_peak.or(self.track_peak)
                };
                (g, p)
            }
        };
        let mut factor = 10f32.powf((gain + preamp_db) / 20.0);
        if let Some(p) = peak.filter(|p| *p > 0.0) {
            factor = factor.min(1.0 / p);
        }
        Some(factor.clamp(0.03, 1.5))
    }

    // returns the selected gain in dB and whether track or album metadata was actually used
    pub fn selected_gain_db(&self, mode: ReplayGainMode) -> Option<(f32, ReplayGainMode)> {
        match mode {
            ReplayGainMode::Album => self
                .album_gain_db
                .map(|g| (g, ReplayGainMode::Album))
                .or_else(|| self.track_gain_db.map(|g| (g, ReplayGainMode::Track))),
            ReplayGainMode::Track => self
                .track_gain_db
                .map(|g| (g, ReplayGainMode::Track))
                .or_else(|| self.album_gain_db.map(|g| (g, ReplayGainMode::Album))),
        }
    }
}

fn read_tag(tag: &Tag, info: &mut ReplayGainInfo) {
    let mut r128_track: Option<f32> = None;
    let mut r128_album: Option<f32> = None;

    for item in tag.items() {
        let Some(raw) = item.value().text() else {
            continue;
        };
        match item.key() {
            ItemKey::ReplayGainTrackGain => {
                if info.track_gain_db.is_none() {
                    info.track_gain_db = parse_gain_db(raw);
                }
            }
            ItemKey::ReplayGainTrackPeak => {
                if info.track_peak.is_none() {
                    info.track_peak = parse_peak(raw);
                }
            }
            ItemKey::ReplayGainAlbumGain => {
                if info.album_gain_db.is_none() {
                    info.album_gain_db = parse_gain_db(raw);
                }
            }
            ItemKey::ReplayGainAlbumPeak => {
                if info.album_peak.is_none() {
                    info.album_peak = parse_peak(raw);
                }
            }
            ItemKey::R128TrackGain => {
                if r128_track.is_none() {
                    r128_track = parse_r128_gain_db(raw);
                }
            }
            ItemKey::R128AlbumGain => {
                if r128_album.is_none() {
                    r128_album = parse_r128_gain_db(raw);
                }
            }
            _ => {}
        }
    }

    if info.track_gain_db.is_none() {
        info.track_gain_db = r128_track;
    }
    if info.album_gain_db.is_none() {
        info.album_gain_db = r128_album;
    }
}

// parses ReplayGain numeric strings like "-8.89 dB", "+2.1 dB", "-7,5 dB", or "1.000000"
pub fn parse_rg_number(raw: &str) -> Option<f32> {
    let bytes = raw.as_bytes();
    let mut start = None;
    for (i, &b) in bytes.iter().enumerate() {
        let is_sign = (b == b'+' || b == b'-')
            && bytes.get(i + 1).is_some_and(|n| n.is_ascii_digit());
        if is_sign || b.is_ascii_digit() {
            start = Some(i);
            break;
        }
    }
    let start = start?;
    let mut end = start;
    if bytes[end] == b'+' || bytes[end] == b'-' {
        end += 1;
    }
    let mut seen_sep = false;
    while end < bytes.len() {
        let b = bytes[end];
        if b.is_ascii_digit() {
            end += 1;
        } else if (b == b'.' || b == b',') && !seen_sep {
            seen_sep = true;
            end += 1;
        } else {
            break;
        }
    }
    let slice = std::str::from_utf8(&bytes[start..end]).ok()?;
    let normalized = if slice.contains(',') {
        slice.replace(',', ".")
    } else {
        slice.to_string()
    };
    let val = normalized.parse::<f32>().ok()?;
    val.is_finite().then_some(val)
}

fn parse_gain_db(raw: &str) -> Option<f32> {
    let v = parse_rg_number(raw)?;
    (-30.0..=30.0).contains(&v).then_some(v)
}

fn parse_peak(raw: &str) -> Option<f32> {
    let v = parse_rg_number(raw)?;
    (0.0001..=4.0).contains(&v).then_some(v)
}

// RFC 7845 Opus/Vorbis R128 Q7.8 integer shifted from -23 LUFS reference to ReplayGain -18 LUFS
fn parse_r128_gain_db(raw: &str) -> Option<f32> {
    let q78: i32 = raw.trim().parse().ok()?;
    let db = (q78 as f32 / 256.0) + 5.0;
    (db.is_finite() && (-30.0..=30.0).contains(&db)).then_some(db)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_replaygain_numbers() {
        assert_eq!(parse_rg_number("-8.89 dB"), Some(-8.89));
        assert_eq!(parse_rg_number("+2.1 dB"), Some(2.1));
        assert_eq!(parse_rg_number("0.985000"), Some(0.985));
        assert_eq!(parse_rg_number("-7,5 dB"), Some(-7.5));
        assert_eq!(parse_rg_number("not a number"), None);
        assert_eq!(parse_rg_number("NaN"), None);
        assert_eq!(parse_rg_number("inf"), None);
        assert_eq!(parse_gain_db("-45.0 dB"), None);
        assert_eq!(parse_peak("0.0"), None);
    }

    #[test]
    fn converts_r128_q78_to_replaygain_reference() {
        // 0 Q7.8 = 0 dB relative to -23 LUFS = +5.0 dB relative to -18 LUFS
        assert_eq!(parse_r128_gain_db("0"), Some(5.0));
        // -1280 Q7.8 = -5.0 dB relative to -23 LUFS = 0.0 dB relative to -18 LUFS
        assert_eq!(parse_r128_gain_db("-1280"), Some(0.0));
        assert_eq!(parse_r128_gain_db("bad"), None);
    }

    #[test]
    fn mode_selection_and_fallback() {
        let both = ReplayGainInfo {
            track_gain_db: Some(-6.0),
            track_peak: Some(0.9),
            album_gain_db: Some(-3.0),
            album_peak: Some(1.0),
        };
        assert_eq!(both.selected_gain_db(ReplayGainMode::Track), Some((-6.0, ReplayGainMode::Track)));
        assert_eq!(both.selected_gain_db(ReplayGainMode::Album), Some((-3.0, ReplayGainMode::Album)));

        let track_only = ReplayGainInfo {
            track_gain_db: Some(-4.0),
            track_peak: None,
            album_gain_db: None,
            album_peak: None,
        };
        assert_eq!(track_only.selected_gain_db(ReplayGainMode::Album), Some((-4.0, ReplayGainMode::Track)));
        assert_eq!(ReplayGainInfo::default().linear_gain(ReplayGainMode::Track, 3.0), None);
    }

    #[test]
    fn peak_prevents_clipping_after_preamp() {
        let info = ReplayGainInfo {
            track_gain_db: Some(2.0),
            track_peak: Some(0.8),
            album_gain_db: None,
            album_peak: None,
        };
        // +2 dB + 3 dB preamp = +5 dB (~1.778), capped by 1 / 0.8 = 1.25
        let factor = info.linear_gain(ReplayGainMode::Track, DEFAULT_PREAMP_DB).unwrap();
        assert!((factor - 1.25).abs() < 1e-4, "got {factor}");
    }

    #[test]
    fn serde_backwards_compatible_with_missing_fields() {
        let empty: ReplayGainInfo = serde_json::from_str("{}").unwrap();
        assert!(!empty.is_present());
        let info = ReplayGainInfo {
            track_gain_db: Some(-5.5),
            track_peak: Some(0.95),
            album_gain_db: None,
            album_peak: None,
        };
        let json = serde_json::to_string(&info).unwrap();
        assert!(!json.contains("albumGainDb"));
        let round: ReplayGainInfo = serde_json::from_str(&json).unwrap();
        assert_eq!(round, info);
    }
}
