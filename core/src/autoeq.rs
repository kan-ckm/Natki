// EqualizerAPO / AutoEq parametric EQ parser and offline-cached AutoEq headphone database

use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::{Duration, SystemTime};

pub const MAX_EQ_BANDS: usize = 20;

const AUTOEQ_RESULTS_BASE: &str =
    "https://raw.githubusercontent.com/jaakkopasanen/AutoEq/master/results";
const INDEX_TTL: Duration = Duration::from_secs(7 * 24 * 60 * 60);
const MAX_EQ_FILE_BYTES: usize = 256 * 1024;

static PREAMP_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)Preamp:\s*([-+]?\d+(?:[.,]\d+)?)\s*dB").unwrap()
});
static FC_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\bFc\s+([-+]?\d+(?:[.,]\d+)?)\s*(?:Hz)?").unwrap()
});
static GAIN_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\bGain\s+([-+]?\d+(?:[.,]\d+)?)\s*(?:dB)?").unwrap()
});
static Q_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\bQ\s+([-+]?\d+(?:[.,]\d+)?)").unwrap()
});

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EqFilterKind {
    PK,
    LSC,
    HSC,
    LPQ,
    HPQ,
}

impl EqFilterKind {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_uppercase().as_str() {
            "PK" | "PEQ" | "PEAK" => Some(Self::PK),
            "LSC" | "LS" | "LSCQ" | "LOWSHELF" => Some(Self::LSC),
            "HSC" | "HS" | "HSCQ" | "HIGHSHELF" => Some(Self::HSC),
            "LPQ" | "LP" | "LOWPASS" => Some(Self::LPQ),
            "HPQ" | "HP" | "HIGHPASS" => Some(Self::HPQ),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::PK => "PK",
            Self::LSC => "LSC",
            Self::HSC => "HSC",
            Self::LPQ => "LPQ",
            Self::HPQ => "HPQ",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EqBand {
    pub kind: EqFilterKind,
    pub freq: f32,
    pub gain_db: f32,
    pub q: f32,
    pub enabled: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParametricEq {
    pub name: String,
    pub preamp_db: f32,
    pub bands: Vec<EqBand>,
}

fn parse_dec(s: &str) -> Option<f32> {
    let val = if s.contains(',') {
        s.replace(',', ".").parse::<f32>().ok()?
    } else {
        s.parse::<f32>().ok()?
    };
    val.is_finite().then_some(val)
}

fn parse_filter_kind_in_line(line: &str) -> Option<EqFilterKind> {
    for tok in line.split_whitespace() {
        if let Some(k) = EqFilterKind::parse(tok) {
            return Some(k);
        }
    }
    None
}

// parses EqualizerAPO / AutoEq .txt profiles (up to MAX_EQ_BANDS enabled filters)
pub fn parse_apo_text(text: &str, default_name: &str) -> Result<ParametricEq, String> {
    if text.len() > MAX_EQ_FILE_BYTES {
        return Err("That EQ file is too large.".into());
    }
    let mut preamp_db = 0.0f32;
    let mut bands = Vec::new();
    let mut name = default_name.trim().to_string();

    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(caps) = PREAMP_RE.captures(line) {
            if let Some(v) = parse_dec(&caps[1]) {
                preamp_db = v.clamp(-30.0, 30.0);
            }
            continue;
        }
        if line.len() >= 6 && line[..6].eq_ignore_ascii_case("Filter") {
            let tokens: Vec<&str> = line.split_whitespace().collect();
            let is_off = tokens.iter().any(|t| t.eq_ignore_ascii_case("OFF"));
            let is_on = tokens.iter().any(|t| t.eq_ignore_ascii_case("ON"));
            if is_off || !is_on {
                continue;
            }
            let Some(kind) = parse_filter_kind_in_line(line) else {
                continue;
            };
            let Some(freq) = FC_RE.captures(line).and_then(|c| parse_dec(&c[1])) else {
                continue;
            };
            let gain_db = GAIN_RE
                .captures(line)
                .and_then(|c| parse_dec(&c[1]))
                .unwrap_or(0.0);
            let q = Q_RE
                .captures(line)
                .and_then(|c| parse_dec(&c[1]))
                .unwrap_or(if matches!(kind, EqFilterKind::LSC | EqFilterKind::HSC | EqFilterKind::LPQ | EqFilterKind::HPQ) {
                    0.71
                } else {
                    1.41
                });
            if matches!(kind, EqFilterKind::PK | EqFilterKind::LSC | EqFilterKind::HSC)
                && GAIN_RE.captures(line).is_none()
            {
                continue;
            }
            if bands.len() < MAX_EQ_BANDS {
                bands.push(EqBand {
                    kind,
                    freq: freq.clamp(10.0, 24_000.0),
                    gain_db: gain_db.clamp(-24.0, 24.0),
                    q: q.clamp(0.1, 20.0),
                    enabled: true,
                });
            }
            continue;
        }
        if name.is_empty() {
            if let Some((k, v)) = line.split_once(':') {
                if k.trim().eq_ignore_ascii_case("Name") && !v.trim().is_empty() {
                    name = v.trim().to_string();
                }
            }
        }
    }

    if bands.is_empty() {
        return Err("No valid EqualizerAPO filter bands found in that file.".into());
    }
    if name.is_empty() {
        name = "Imported EQ".into();
    }
    Ok(ParametricEq {
        name,
        preamp_db,
        bands,
    })
}

pub fn to_apo_text(eq: &ParametricEq) -> String {
    let mut out = String::new();
    out.push_str(&format!("Preamp: {:.1} dB\n", eq.preamp_db));
    for (idx, b) in eq.bands.iter().enumerate() {
        let state = if b.enabled { "ON" } else { "OFF" };
        if matches!(b.kind, EqFilterKind::LPQ | EqFilterKind::HPQ) {
            out.push_str(&format!(
                "Filter {}: {state} {} Fc {:.0} Hz Q {:.2}\n",
                idx + 1,
                b.kind.as_str(),
                b.freq,
                b.q
            ));
        } else {
            out.push_str(&format!(
                "Filter {}: {state} {} Fc {:.0} Hz Gain {:.1} dB Q {:.2}\n",
                idx + 1,
                b.kind.as_str(),
                b.freq,
                b.gain_db,
                b.q
            ));
        }
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeadphoneForm {
    OverEar,
    InEar,
    Earbud,
}

impl HeadphoneForm {
    pub fn label(self) -> &'static str {
        match self {
            Self::OverEar => "Over-ear",
            Self::InEar => "In-ear",
            Self::Earbud => "Earbud",
        }
    }
}

#[derive(Clone, Debug)]
pub struct AutoEqEntry {
    pub name: String,
    pub source: String,
    pub rig: Option<String>,
    pub path: String,
    pub form: HeadphoneForm,
}

impl AutoEqEntry {
    pub fn source_label(&self) -> String {
        match &self.rig {
            Some(rig) => format!("{} · {rig}", self.source),
            None => self.source.clone(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct AutoEqModel {
    pub name: String,
    pub entries: Vec<AutoEqEntry>,
    pub search_key: String,
    pub compact_key: String,
    pub form: HeadphoneForm,
}

fn autoeq_dir(data_dir: &Path) -> PathBuf {
    let dir = data_dir.join("autoeq");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn fnv1a_hex(input: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in input.as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

fn normalize_key(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut space = true;
    for ch in text.chars() {
        if ch.is_alphanumeric() {
            for lc in ch.to_lowercase() {
                out.push(lc);
            }
            space = false;
        } else if !space {
            out.push(' ');
            space = true;
        }
    }
    out.trim_end().to_string()
}

// decodes %XX escapes back to UTF-8 while keeping literal '+' intact
pub(crate) fn percent_decode(text: &str) -> String {
    if !text.contains('%') {
        return text.to_string();
    }
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex_str) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex_str, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn percent_encode_segment(segment: &str) -> String {
    let mut out = String::with_capacity(segment.len());
    for b in segment.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub fn parse_index(text: &str) -> Vec<AutoEqModel> {
    let mut grouped: HashMap<String, Vec<AutoEqEntry>> = HashMap::new();
    for line in text.lines() {
        if !line.starts_with("- [") {
            continue;
        }
        let Some(name_end) = line.find("](./") else {
            continue;
        };
        let Some(path_rel_end) = line[name_end..].find(") by ") else {
            continue;
        };
        let path_end = name_end + path_rel_end;
        let name = line[3..name_end].to_string();
        let path = percent_decode(&line[name_end + 4..path_end]);
        let by = line[path_end + 5..].trim();
        let (source, rig) = match by.find(" on ") {
            Some(pos) => (by[..pos].to_string(), Some(by[pos + 4..].to_string())),
            None => (by.to_string(), None),
        };
        let rig_folder = path
            .split('/')
            .nth(1)
            .unwrap_or("")
            .to_ascii_lowercase();
        let form = if rig_folder.contains("earbud") {
            HeadphoneForm::Earbud
        } else if rig_folder.contains("in-ear") {
            HeadphoneForm::InEar
        } else {
            HeadphoneForm::OverEar
        };
        grouped
            .entry(name.clone())
            .or_default()
            .push(AutoEqEntry {
                name,
                source,
                rig,
                path,
                form,
            });
    }

    let mut models: Vec<AutoEqModel> = grouped
        .into_iter()
        .map(|(name, entries)| {
            let search_key = normalize_key(&name);
            let compact_key = search_key.replace(' ', "");
            let form = entries[0].form;
            AutoEqModel {
                name,
                entries,
                search_key,
                compact_key,
                form,
            }
        })
        .collect();
    models.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    models
}

pub fn search_models(all: &[AutoEqModel], query: &str, limit: usize) -> Vec<AutoEqModel> {
    let q = normalize_key(query);
    if q.is_empty() {
        return all.iter().take(limit).cloned().collect();
    }
    let words: Vec<&str> = q.split(' ').filter(|w| !w.is_empty()).collect();
    let compact = q.replace(' ', "");
    let mut hits: Vec<(u8, &AutoEqModel)> = all
        .iter()
        .filter_map(|m| {
            let matched = words.iter().all(|w| m.search_key.contains(w))
                || m.compact_key.contains(&compact);
            if !matched {
                return None;
            }
            let rank = if m.search_key.starts_with(&q) || m.compact_key.starts_with(&compact) {
                0
            } else {
                1
            };
            Some((rank, m))
        })
        .collect();
    hits.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.name.to_lowercase().cmp(&b.1.name.to_lowercase())));
    hits.into_iter().take(limit).map(|(_, m)| m.clone()).collect()
}

pub async fn load_index(
    http: &reqwest::Client,
    data_dir: &Path,
    force_refresh: bool,
) -> Result<Vec<AutoEqModel>, String> {
    let file = autoeq_dir(data_dir).join("INDEX.md");
    let stale = match std::fs::metadata(&file).and_then(|m| m.modified()) {
        Ok(mtime) => SystemTime::now().duration_since(mtime).unwrap_or(INDEX_TTL) >= INDEX_TTL,
        Err(_) => true,
    };

    let text = if force_refresh || stale {
        let url = format!("{AUTOEQ_RESULTS_BASE}/INDEX.md");
        match fetch_text(http, &url).await {
            Ok(body) => {
                let _ = std::fs::write(&file, &body);
                body
            }
            Err(err) => std::fs::read_to_string(&file).map_err(|_| err)?,
        }
    } else {
        std::fs::read_to_string(&file).map_err(|_| "Couldn't read cached AutoEq index.".to_string())?
    };

    let models = parse_index(&text);
    if models.is_empty() {
        return Err("AutoEq index was empty or unreadable.".into());
    }
    Ok(models)
}

pub async fn fetch_preset(
    http: &reqwest::Client,
    data_dir: &Path,
    entry: &AutoEqEntry,
) -> Result<ParametricEq, String> {
    let dir = autoeq_dir(data_dir);
    let cache_file = dir.join(format!("{}.txt", fnv1a_hex(&entry.path)));
    let raw = if let Ok(cached) = std::fs::read_to_string(&cache_file) {
        if !cached.trim().is_empty() {
            cached
        } else {
            download_and_cache_preset(http, &cache_file, entry).await?
        }
    } else {
        download_and_cache_preset(http, &cache_file, entry).await?
    };
    let name = format!("{} ({})", entry.name, entry.source);
    parse_apo_text(&raw, &name)
}

async fn download_and_cache_preset(
    http: &reqwest::Client,
    cache_file: &Path,
    entry: &AutoEqEntry,
) -> Result<String, String> {
    let folder = entry.path.rsplit('/').next().unwrap_or(&entry.name);
    let encoded_path = entry
        .path
        .split('/')
        .map(percent_encode_segment)
        .collect::<Vec<_>>()
        .join("/");
    let filename = percent_encode_segment(&format!("{folder} ParametricEQ.txt"));
    let url = format!("{AUTOEQ_RESULTS_BASE}/{encoded_path}/{filename}");
    let body = fetch_text(http, &url).await?;
    let _ = std::fs::write(cache_file, &body);
    Ok(body)
}

async fn fetch_text(http: &reqwest::Client, url: &str) -> Result<String, String> {
    let resp = http
        .get(url)
        .timeout(Duration::from_secs(20))
        .header("User-Agent", "Natki")
        .send()
        .await
        .map_err(|_| "Couldn't reach the AutoEq database.".to_string())?;
    if !resp.status().is_success() {
        return Err(format!("AutoEq returned HTTP {}.", resp.status().as_u16()));
    }
    resp.text()
        .await
        .map_err(|_| "Couldn't read the AutoEq response.".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_apo_filters_skips_off_handles_comma_and_caps_at_20() {
        let txt = "\
Preamp: -6,2 dB
Filter 1: ON LSC Fc 105 Hz Gain 4.5 dB Q 0.70
Filter 2: ON PK Fc 1000 Hz Gain -3,0 dB Q 2.10
Filter 3: OFF PK Fc 2500 Hz Gain 5.0 dB Q 1.50
Filter 4: ON HSC Fc 10000 Hz Gain 2.0 dB Q 0.71
Filter 5: ON LPQ Fc 18000 Hz Q 0.707
Filter 6: ON HPQ Fc 25 Hz Q 0.707
";
        let eq = parse_apo_text(txt, "Test Cans").unwrap();
        assert_eq!(eq.name, "Test Cans");
        assert!((eq.preamp_db + 6.2).abs() < 1e-4);
        assert_eq!(eq.bands.len(), 5);
        assert_eq!(eq.bands[0].kind, EqFilterKind::LSC);
        assert!((eq.bands[1].gain_db + 3.0).abs() < 1e-4);
        assert_eq!(eq.bands[3].kind, EqFilterKind::LPQ);
        assert_eq!(eq.bands[4].kind, EqFilterKind::HPQ);

        let apo = to_apo_text(&eq);
        let round = parse_apo_text(&apo, "Test Cans").unwrap();
        assert_eq!(round.bands.len(), eq.bands.len());
        assert_eq!(round.bands[0].kind, EqFilterKind::LSC);

        let mut many = String::from("Preamp: 0 dB\n");
        for i in 1..=25 {
            many.push_str(&format!("Filter {i}: ON PK Fc {} Hz Gain 1.0 dB Q 1.4\n", 40 + i * 200));
        }
        let capped = parse_apo_text(&many, "Many").unwrap();
        assert_eq!(capped.bands.len(), MAX_EQ_BANDS);
        assert!(parse_apo_text("Preamp: 0 dB\nFilter 1: OFF PK Fc 100 Hz Gain 1 dB Q 1", "").is_err());
    }

    #[test]
    fn parses_autoeq_index_and_matches_compact_queries() {
        let index = "\
- [Sony WH-1000XM5](./oratory1990/over-ear/Sony%20WH-1000XM5) by oratory1990 on Harman over-ear 2018
- [Moondrop Blessing 2+](./crinacle/in-ear/Moondrop%20Blessing%202+) by crinacle on GRAS 43AG-7 in-ear
- [Yincrow X6](./rtings/earbud/Yincrow%20X6) by rtings
";
        let models = parse_index(index);
        assert_eq!(models.len(), 3);
        let hits = search_models(&models, "wh1000", 10);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].name, "Sony WH-1000XM5");
        assert_eq!(hits[0].form, HeadphoneForm::OverEar);
        assert_eq!(hits[0].entries[0].path, "oratory1990/over-ear/Sony WH-1000XM5");

        let iem = search_models(&models, "blessing", 10);
        assert_eq!(iem[0].form, HeadphoneForm::InEar);
        assert!(iem[0].entries[0].path.ends_with("2+"));

        let bud = search_models(&models, "yincrow", 10);
        assert_eq!(bud[0].form, HeadphoneForm::Earbud);
        assert_eq!(bud[0].entries[0].rig, None);
    }
}
