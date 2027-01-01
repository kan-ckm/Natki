// typed access to AppSettings and its shared prefs json, so saved settings keep the same shape they always had

use crate::audio::eq::{Band, BandKind, EqSettings};
use crate::gfx::BlurQuality;
use natki_core::library::AppSettings;
use serde_json::{json, Value};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Category {
    AudioLab,
    Playback,
    NowPlaying,
    Behavior,
    Appearance,
    Storage,
    Devices,
    Integrations,
    MediaServers,
    Companion,
    Modules,
    Profiles,
    Local,
    Advanced,
    About,
}

impl Category {
    pub(crate) const ALL: [Category; 15] = [
        Category::AudioLab,
        Category::Playback,
        Category::NowPlaying,
        Category::Behavior,
        Category::Appearance,
        Category::Integrations,
        Category::MediaServers,
        Category::Companion,
        Category::Modules,
        Category::Storage,
        Category::Devices,
        Category::Profiles,
        Category::Local,
        Category::Advanced,
        Category::About,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::AudioLab => "Audio Lab",
            Self::Playback => "Playback",
            Self::NowPlaying => "Now playing",
            Self::Behavior => "App behaviour",
            Self::Appearance => "Customisation",
            Self::Storage => "Storage",
            Self::Devices => "Device integration",
            Self::Integrations => "Integrations",
            Self::MediaServers => "Media servers",
            Self::Companion => "Companion",
            Self::Modules => "Modules",
            Self::Profiles => "Profiles",
            Self::Local => "Local music",
            Self::Advanced => "Advanced",
            Self::About => "About",
        }
    }

    pub(crate) fn icon(self) -> &'static str {
        match self {
            Self::AudioLab => "volume",
            Self::Playback => "play",
            Self::NowPlaying => "lyrics",
            Self::Behavior => "pointer",
            Self::Appearance => "grid",
            Self::Storage => "download",
            Self::Devices => "swap",
            Self::Integrations => "share",
            Self::MediaServers => "link",
            Self::Companion => "artist",
            Self::Modules => "flask",
            Self::Profiles => "artist",
            Self::Local => "music",
            Self::Advanced => "settings",
            Self::About => "info",
        }
    }

    pub(crate) fn from_str(s: &str) -> Option<Self> {
        match s {
            "audiolab" | "audio" => Some(Self::AudioLab),
            "playback" => Some(Self::Playback),
            "nowplaying" | "lyrics" => Some(Self::NowPlaying),
            "behavior" | "behaviour" => Some(Self::Behavior),
            "appearance" | "customisation" => Some(Self::Appearance),
            "storage" => Some(Self::Storage),
            "devices" | "link" => Some(Self::Devices),
            "integrations" | "discord" | "scrobble" | "lastfm" | "sync" | "spotify" | "apple" | "apple_music" | "applemusic" | "youtube" | "ytmusic" | "youtube_music" | "ytm" => Some(Self::Integrations),
            "servers" | "media_servers" | "mediaservers" | "subsonic" | "opensubsonic" | "navidrome" | "jellyfin" | "emby" => Some(Self::MediaServers),
            "companion" | "pet" | "vrm" | "ai" => Some(Self::Companion),
            "modules" | "module" => Some(Self::Modules),
            "profiles" | "profile" => Some(Self::Profiles),
            "local" => Some(Self::Local),
            "advanced" => Some(Self::Advanced),
            "about" | "updates" => Some(Self::About),
            _ => None,
        }
    }
}

pub(crate) const COVER_ACCENT_TITLE: &str = "Living cover accent";

pub(crate) struct SearchEntry {
    pub title: &'static str,
    pub keywords: &'static str,
    pub cat: Category,
    pub sub: Option<&'static str>,
}

pub(crate) const SEARCH_INDEX: &[SearchEntry] = &[
    SearchEntry { title: "Equalizer", keywords: "eq bands presets preamp parametric", cat: Category::AudioLab, sub: Some("eq") },
    SearchEntry { title: "AutoEq", keywords: "autoeq headphone iem target curve eq profile import", cat: Category::AudioLab, sub: Some("eq") },
    SearchEntry { title: "Import EQ", keywords: "apo equalizerapo parametric txt import eq", cat: Category::AudioLab, sub: Some("eq") },
    SearchEntry { title: "Loudness compressor", keywords: "loudness compressor dynamic range limiter night boost headroom", cat: Category::AudioLab, sub: Some("eq") },
    SearchEntry { title: "Spatial & Utility", keywords: "spatial crossfeed stereo mono balance width phase swap bass", cat: Category::AudioLab, sub: Some("spatial") },
    SearchEntry { title: "Crossfeed", keywords: "bs2b headphone crossfeed meier chu moy spatial", cat: Category::AudioLab, sub: Some("spatial") },
    SearchEntry { title: "Mono audio", keywords: "mono fold down stereo one ear utility", cat: Category::AudioLab, sub: Some("spatial") },
    SearchEntry { title: "Balance", keywords: "pan left right channel balance utility", cat: Category::AudioLab, sub: Some("spatial") },
    SearchEntry { title: "Stereo width", keywords: "width mid side stereo bass mono", cat: Category::AudioLab, sub: Some("spatial") },
    SearchEntry { title: "Reverb & 8D", keywords: "reverb room hall plate 8d audio spatial orbit binaural", cat: Category::AudioLab, sub: Some("reverb") },
    SearchEntry { title: "Volume curve", keywords: "volume curve logarithmic taper max limit ear protection", cat: Category::AudioLab, sub: Some("volume") },
    SearchEntry { title: "Pause & skip transitions", keywords: "pause skip fade vinyl turntable tape stop transition", cat: Category::AudioLab, sub: Some("transition") },
    SearchEntry { title: "FX presets", keywords: "fx preset chain save load audio lab", cat: Category::AudioLab, sub: None },
    SearchEntry { title: "Module lossless", keywords: "lossless module flac hotswap upgrade auto", cat: Category::AudioLab, sub: Some("quality") },
    SearchEntry { title: "Audio Quality", keywords: "bitrate auto high low stream", cat: Category::AudioLab, sub: Some("quality") },
    SearchEntry { title: "Even out songs", keywords: "normalize loudness volume", cat: Category::Playback, sub: None },
    SearchEntry { title: "ReplayGain mode", keywords: "replaygain track album loudness local flac", cat: Category::Playback, sub: None },
    SearchEntry { title: "Pause when muted", keywords: "mute pause", cat: Category::Playback, sub: None },
    SearchEntry { title: "Save last state", keywords: "remember queue restart", cat: Category::Playback, sub: None },
    SearchEntry { title: "Keep shuffle on", keywords: "persistent shuffle", cat: Category::Playback, sub: None },
    SearchEntry { title: "Skip silence", keywords: "trim quiet", cat: Category::Playback, sub: None },
    SearchEntry { title: "Autoplay", keywords: "endless radio infinite continue", cat: Category::Playback, sub: None },
    SearchEntry { title: "Crossfade", keywords: "transition gapless fade blend mix", cat: Category::Playback, sub: None },
    SearchEntry { title: "Don't skip on failure", keywords: "error stop next recovery", cat: Category::Playback, sub: None },
    SearchEntry { title: "Skip timeout", keywords: "wait seconds stuck slow recovery", cat: Category::Playback, sub: None },
    SearchEntry { title: "Lyrics source", keywords: "provider auto apple musixmatch lrclib", cat: Category::NowPlaying, sub: None },
    SearchEntry { title: "Player style", keywords: "square cover edge full player look lyrics fade", cat: Category::NowPlaying, sub: None },
    SearchEntry { title: "Discord", keywords: "rich presence status rpc", cat: Category::Integrations, sub: Some("discord") },
    SearchEntry { title: "Music Sync", keywords: "sync import spotify apple youtube music playlist đồng bộ", cat: Category::Integrations, sub: Some("sync") },
    SearchEntry { title: "Spotify", keywords: "sync import playlist liked spotify đồng bộ", cat: Category::Integrations, sub: Some("spotify") },
    SearchEntry { title: "Apple Music", keywords: "sync import playlist library xml csv apple music đồng bộ", cat: Category::Integrations, sub: Some("apple_music") },
    SearchEntry { title: "YouTube Music", keywords: "sync import playlist liked youtube music ytmusic đồng bộ", cat: Category::Integrations, sub: Some("youtube_music") },
    SearchEntry { title: "Media servers", keywords: "opensubsonic subsonic navidrome gonic lms ampache funkwhale jellyfin emby self hosted server", cat: Category::MediaServers, sub: None },
    SearchEntry { title: "Last.fm", keywords: "scrobble lastfm audioscrobbler", cat: Category::Integrations, sub: Some("lastfm") },
    SearchEntry { title: "ListenBrainz", keywords: "scrobble listenbrainz", cat: Category::Integrations, sub: Some("listenbrainz") },
    SearchEntry { title: "Modules", keywords: "addon plugin extension source lyrics", cat: Category::Modules, sub: None },
    SearchEntry { title: "Profiles", keywords: "account people passcode password lock switch", cat: Category::Profiles, sub: None },
    SearchEntry { title: "Updates", keywords: "update version github release", cat: Category::About, sub: None },
    SearchEntry { title: "About", keywords: "version about website source code licence license credits mochy report bug problem help phiên bản báo lỗi giấy phép", cat: Category::About, sub: None },
    SearchEntry { title: "Lyrics text size", keywords: "scale size font", cat: Category::NowPlaying, sub: None },
    SearchEntry { title: "Lyrics timing offset", keywords: "delay early late sync", cat: Category::NowPlaying, sub: None },
    SearchEntry { title: "Romanise lyrics", keywords: "romaji korean hangul pinyin", cat: Category::NowPlaying, sub: None },
    SearchEntry { title: "Hangul pronunciation", keywords: "korean hangul pronunciation japanese chinese 한글 발음", cat: Category::NowPlaying, sub: None },
    SearchEntry { title: "Apple Music animated covers", keywords: "animated covers apple music tidal motion canvas moving background mirror", cat: Category::NowPlaying, sub: None },
    SearchEntry { title: "High quality animated covers", keywords: "sharpest best quality hd animated covers motion canvas", cat: Category::NowPlaying, sub: None },
    SearchEntry { title: "YouTube video background", keywords: "youtube video music video cover mv", cat: Category::NowPlaying, sub: None },
    SearchEntry { title: "Audio-reactive visualizer", keywords: "visualizer spectrum fft eq bars glow audio reactive", cat: Category::NowPlaying, sub: None },
    SearchEntry { title: "Auto-sync MV lyrics", keywords: "music video mv lyrics sync offset auto", cat: Category::NowPlaying, sub: None },
    SearchEntry { title: "Distance blur", keywords: "lyrics blur soft sections", cat: Category::NowPlaying, sub: None },
    SearchEntry { title: "High quality bloom", keywords: "glow bloom lyrics", cat: Category::NowPlaying, sub: None },
    SearchEntry { title: "Data saver", keywords: "bandwidth low", cat: Category::Behavior, sub: None },
    SearchEntry { title: "Language", keywords: "language english vietnamese tiếng việt ngon ngu ngôn ngữ german deutsch sprache chinese traditional 繁體中文 語言", cat: Category::Behavior, sub: None },
    SearchEntry { title: "Background restriction", keywords: "background ram memory battery sleep light low power", cat: Category::Behavior, sub: None },
    SearchEntry { title: "Use the built-in GPU", keywords: "gpu graphics card battery laptop integrated nvidia amd intel power", cat: Category::Behavior, sub: None },
    SearchEntry { title: "Hide explicit songs", keywords: "explicit filter home", cat: Category::Behavior, sub: None },
    SearchEntry { title: "Filter AI-generated music", keywords: "ai filter generated slop music home radio", cat: Category::Behavior, sub: None },
    #[cfg(target_os = "linux")]
    SearchEntry { title: "Keep playing in tray when closed", keywords: "tray close background minimize indicator", cat: Category::Behavior, sub: None },
    #[cfg(target_os = "linux")]
    SearchEntry { title: "Show playback buttons in top bar", keywords: "tray panel gnome top bar pill buttons controls", cat: Category::Behavior, sub: None },
    //some olaceholder for corner sadius
    SearchEntry { title: "Theme", keywords: "cover colors obsidian native matugen monochrome black white palette dotfiles quickshell hyprland material you colors.json", cat: Category::Appearance, sub: None },
    SearchEntry { title: COVER_ACCENT_TITLE, keywords: "dynamic accent album artwork color", cat: Category::Appearance, sub: None },
    SearchEntry { title: "Floating player island", keywords: "dock bottom bar glass island", cat: Category::Appearance, sub: None },
    SearchEntry { title: "Up next songs shown", keywords: "queue island dock list count rows scroll", cat: Category::Appearance, sub: None },
    SearchEntry { title: "Player bar position", keywords: "bottom left right top dock position", cat: Category::Appearance, sub: None },
    SearchEntry { title: "Panel rounding", keywords: "corner radius panel bento", cat: Category::Appearance, sub: None },
    SearchEntry { title: "Interface zoom", keywords: "zoom scale dpi size font bigger smaller ctrl plus minus 0", cat: Category::Appearance, sub: None },
    SearchEntry { title: "Auto-advance Home hero", keywords: "hero carousel", cat: Category::Appearance, sub: None },
    SearchEntry { title: "Quick Resume Bento", keywords: "bento quick resume pinned home desk", cat: Category::Appearance, sub: None },
    SearchEntry { title: "Animated ambient backdrop", keywords: "background colors", cat: Category::Appearance, sub: None },
    SearchEntry { title: "Blur", keywords: "glass frosted", cat: Category::Appearance, sub: None },
    SearchEntry { title: "Blur quality", keywords: "blur ultra low high gpu smooth blocky", cat: Category::Appearance, sub: None },
    SearchEntry { title: "Animations", keywords: "motion springs", cat: Category::Appearance, sub: None },
    SearchEntry { title: "Storage & backups", keywords: "cache export import json", cat: Category::Storage, sub: None },
    SearchEntry { title: "Backup & restore", keywords: "backup export import restore snapshot merge replace preview", cat: Category::Storage, sub: None },
    SearchEntry { title: "Library Doctor", keywords: "repair check broken missing files diagnose", cat: Category::Storage, sub: None },
    SearchEntry { title: "Smart downloads", keywords: "offline auto cache lru liked recent limit", cat: Category::Storage, sub: None },
    SearchEntry { title: "Companion", keywords: "pet 3d vrm avatar ai chat", cat: Category::Companion, sub: None },
    SearchEntry { title: "Device integration", keywords: "phone pair remote sync", cat: Category::Devices, sub: None },
    SearchEntry { title: "Local music folders", keywords: "flac mp3 m4a local", cat: Category::Local, sub: None },
    SearchEntry { title: "Show where songs play from", keywords: "stream source toast origin", cat: Category::Advanced, sub: None },
    SearchEntry { title: "Use my source order", keywords: "lyrics provider order priority custom sort override", cat: Category::Advanced, sub: None },
    SearchEntry { title: "IP version", keywords: "ipv4 ipv6 auto network stack bot check youtube", cat: Category::Advanced, sub: None },
    SearchEntry { title: "Proxy", keywords: "http socks5 proxy network bypass bot youtube", cat: Category::Advanced, sub: None },
    SearchEntry { title: "PoToken server", keywords: "potoken bgutil botguard youtube guest network", cat: Category::Advanced, sub: None },
    SearchEntry { title: "Reset YouTube session", keywords: "visitor id bot check clear youtube session", cat: Category::Advanced, sub: None },
    SearchEntry { title: "Use account for playback", keywords: "youtube music cookie login auth playback bot check", cat: Category::Integrations, sub: Some("youtube_music") },
    SearchEntry { title: "First-user onboarding", keywords: "welcome setup intro wizard", cat: Category::About, sub: None },
];

#[derive(Clone, Copy)]
pub(crate) struct EqPreset {
    pub id: &'static str,
    pub name: &'static str,
    pub gains: [f32; 6],
}

// the default 6 band equalizer layout
pub(crate) const EQ_FREQS: [f32; 6] = [60.0, 230.0, 910.0, 3600.0, 7500.0, 14000.0];
pub(crate) const EQ_TYPES: [&str; 6] = ["LSC", "PK", "PK", "PK", "PK", "HSC"];

pub(crate) const EQ_PRESETS: &[EqPreset] = &[
    EqPreset { id: "flat", name: "Flat", gains: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    EqPreset { id: "bass", name: "Bass nya mendat mendut", gains: [5.5, 3.0, 0.0, -0.5, 0.5, 1.0] },
    EqPreset { id: "vocal", name: "Vocal", gains: [-1.5, 0.5, 3.5, 4.0, 1.5, -0.5] },
    EqPreset { id: "warm", name: "Warm", gains: [3.0, 2.5, 0.5, -1.5, -2.0, -2.5] },
    EqPreset { id: "bright", name: "Bright", gains: [-1.0, 0.0, 1.0, 2.5, 4.0, 4.5] },
    EqPreset { id: "vshape", name: "V-Shape", gains: [4.5, 1.5, -2.5, -1.0, 2.5, 4.5] },
    EqPreset { id: "late", name: "Late Night", gains: [-3.5, 1.0, 2.0, 1.5, -1.0, -3.0] },
];

pub(crate) fn pref_bool(settings: &AppSettings, path: &[&str], default: bool) -> bool {
    dig(&settings.prefs, path).and_then(Value::as_bool).unwrap_or(default)
}

pub(crate) fn pref_f32(settings: &AppSettings, path: &[&str], default: f32) -> f32 {
    dig(&settings.prefs, path).and_then(Value::as_f64).map(|v| v as f32).unwrap_or(default)
}

pub(crate) fn pref_str<'a>(settings: &'a AppSettings, path: &[&str], default: &'a str) -> &'a str {
    dig(&settings.prefs, path).and_then(Value::as_str).unwrap_or(default)
}

pub(crate) fn set_pref(settings: &mut AppSettings, path: &[&str], val: Value) {
    if !settings.prefs.is_object() {
        settings.prefs = json!({});
    }
    let mut cur = &mut settings.prefs;
    for &key in &path[..path.len().saturating_sub(1)] {
        if !cur.get(key).is_some_and(Value::is_object) {
            cur[key] = json!({});
        }
        cur = &mut cur[key];
    }
    if let Some(&last) = path.last() {
        cur[last] = val;
    }
}

fn dig<'a>(root: &'a Value, path: &[&str]) -> Option<&'a Value> {
    let mut cur = root;
    for &key in path {
        cur = cur.get(key)?;
    }
    Some(cur)
}

// user-saved, imported EqualizerAPO, or AutoEq parametric presets
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SavedEqPreset {
    pub id: String,
    pub name: String,
    pub preamp_db: f32,
    pub bands: Vec<Band>,
}

pub(crate) fn eq_bands(settings: &AppSettings) -> Vec<Band> {
    let mut out = Vec::new();
    if let Some(arr) = dig(&settings.prefs, &["audioLab", "eq", "nodes"]).and_then(Value::as_array) {
        for (i, n) in arr.iter().take(crate::audio::eq::MAX_BANDS).enumerate() {
            let default_freq = EQ_FREQS.get(i).copied().unwrap_or(1000.0);
            let default_kind = EQ_TYPES.get(i).copied().unwrap_or("PK");
            let kind = n.get("type").and_then(Value::as_str).map(BandKind::parse).unwrap_or_else(|| BandKind::parse(default_kind));
            let freq = n.get("freq").and_then(Value::as_f64).map(|v| v as f32).unwrap_or(default_freq).clamp(10.0, 24_000.0);
            let gain_db = n.get("gain").and_then(Value::as_f64).map(|v| v as f32).unwrap_or(0.0).clamp(-24.0, 24.0);
            let q = n.get("q").and_then(Value::as_f64).map(|v| v as f32).unwrap_or(if i == 0 || i == 5 { 0.71 } else { 1.41 }).clamp(0.1, 20.0);
            let enabled = n.get("enabled").and_then(Value::as_bool).unwrap_or(true);
            out.push(Band { kind, freq, gain_db, q, enabled });
        }
    }
    if out.is_empty() {
        return (0..6)
            .map(|i| Band {
                kind: BandKind::parse(EQ_TYPES[i]),
                freq: EQ_FREQS[i],
                gain_db: 0.0,
                q: if i == 0 || i == 5 { 0.71 } else { 1.41 },
                enabled: true,
            })
            .collect();
    }
    out
}

pub(crate) fn set_eq_bands(settings: &mut AppSettings, bands: &[Band], preset_id: &str, profile_name: Option<&str>) {
    let nodes: Vec<Value> = bands
        .iter()
        .take(crate::audio::eq::MAX_BANDS)
        .enumerate()
        .map(|(i, b)| {
            json!({
                "id": format!("b{i}"),
                "type": b.kind.as_str(),
                "freq": (b.freq * 10.0).round() / 10.0,
                "gain": (b.gain_db * 10.0).round() / 10.0,
                "q": (b.q * 100.0).round() / 100.0,
                "enabled": b.enabled,
            })
        })
        .collect();
    set_pref(settings, &["audioLab", "eq", "nodes"], Value::Array(nodes));
    set_pref(settings, &["audioLab", "eq", "presetId"], Value::String(preset_id.to_string()));
    if let Some(name) = profile_name {
        set_pref(settings, &["audioLab", "eq", "profileName"], Value::String(name.to_string()));
    } else if preset_id == "flat" {
        set_pref(settings, &["audioLab", "eq", "profileName"], Value::String(String::new()));
    }
}

pub(crate) fn eq_profile_name(settings: &AppSettings) -> &str {
    pref_str(settings, &["audioLab", "eq", "profileName"], "")
}

pub(crate) fn active_eq_preset_label(settings: &AppSettings) -> String {
    let pid = pref_str(settings, &["audioLab", "eq", "presetId"], "flat");
    if let Some(p) = EQ_PRESETS.iter().find(|p| p.id == pid) {
        return p.name.to_string();
    }
    if let Some(p) = saved_eq_presets(settings).into_iter().find(|p| p.id == pid) {
        return p.name;
    }
    let prof = eq_profile_name(settings).trim();
    if !prof.is_empty() {
        prof.to_string()
    } else {
        "Custom".to_string()
    }
}

// cycles built-in and saved EQ presets in order, turns EQ on, and returns the newly selected label
pub(crate) fn cycle_eq_preset(settings: &mut AppSettings) -> String {
    let saved = saved_eq_presets(settings);
    let total = EQ_PRESETS.len() + saved.len();
    let cur_id = pref_str(settings, &["audioLab", "eq", "presetId"], "flat");
    let cur_idx = EQ_PRESETS
        .iter()
        .position(|p| p.id == cur_id)
        .or_else(|| saved.iter().position(|p| p.id == cur_id).map(|i| EQ_PRESETS.len() + i))
        .unwrap_or(0);
    let next_idx = (cur_idx + 1) % total;
    set_pref(settings, &["audioLab", "eq", "enabled"], json!(true));
    if next_idx < EQ_PRESETS.len() {
        let p = EQ_PRESETS[next_idx];
        let bands: Vec<Band> = (0..6)
            .map(|i| Band {
                kind: BandKind::parse(EQ_TYPES[i]),
                freq: EQ_FREQS[i],
                gain_db: p.gains[i],
                q: if i == 0 || i == 5 { 0.71 } else { 1.41 },
                enabled: true,
            })
            .collect();
        set_eq_bands(settings, &bands, p.id, Some(""));
        p.name.to_string()
    } else {
        let p = &saved[next_idx - EQ_PRESETS.len()];
        set_pref(settings, &["audioLab", "eq", "preamp"], json!(p.preamp_db));
        set_eq_bands(settings, &p.bands, &p.id, Some(&p.name));
        p.name.clone()
    }
}

pub(crate) fn saved_eq_presets(settings: &AppSettings) -> Vec<SavedEqPreset> {
    let Some(arr) = dig(&settings.prefs, &["audioLab", "eq", "savedPresets"]).and_then(Value::as_array) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let id = item.get("id")?.as_str()?.to_string();
            let name = item.get("name")?.as_str()?.to_string();
            let preamp_db = item.get("preamp").and_then(Value::as_f64).unwrap_or(0.0) as f32;
            let bands_val = item.get("bands")?.as_array()?;
            let bands: Vec<Band> = bands_val
                .iter()
                .take(crate::audio::eq::MAX_BANDS)
                .filter_map(|b| {
                    let kind = BandKind::parse(b.get("type")?.as_str()?);
                    let freq = (b.get("freq")?.as_f64()? as f32).clamp(10.0, 24_000.0);
                    let gain_db = (b.get("gain").and_then(Value::as_f64).unwrap_or(0.0) as f32).clamp(-24.0, 24.0);
                    let q = (b.get("q").and_then(Value::as_f64).unwrap_or(1.41) as f32).clamp(0.1, 20.0);
                    let enabled = b.get("enabled").and_then(Value::as_bool).unwrap_or(true);
                    Some(Band { kind, freq, gain_db, q, enabled })
                })
                .collect();
            (!bands.is_empty()).then_some(SavedEqPreset { id, name, preamp_db, bands })
        })
        .collect()
}

pub(crate) fn save_eq_preset(settings: &mut AppSettings, preset: SavedEqPreset) {
    let mut list = saved_eq_presets(settings);
    if let Some(existing) = list.iter_mut().find(|p| p.id == preset.id || p.name.eq_ignore_ascii_case(&preset.name)) {
        *existing = preset;
    } else {
        list.push(preset);
    }
    let val: Vec<Value> = list
        .into_iter()
        .map(|p| {
            let bands: Vec<Value> = p
                .bands
                .into_iter()
                .take(crate::audio::eq::MAX_BANDS)
                .map(|b| {
                    json!({
                        "type": b.kind.as_str(),
                        "freq": (b.freq * 10.0).round() / 10.0,
                        "gain": (b.gain_db * 10.0).round() / 10.0,
                        "q": (b.q * 100.0).round() / 100.0,
                        "enabled": b.enabled,
                    })
                })
                .collect();
            json!({
                "id": p.id,
                "name": p.name,
                "preamp": (p.preamp_db * 10.0).round() / 10.0,
                "bands": bands,
            })
        })
        .collect();
    set_pref(settings, &["audioLab", "eq", "savedPresets"], Value::Array(val));
}

pub(crate) fn delete_eq_preset(settings: &mut AppSettings, id: &str) {
    let list: Vec<SavedEqPreset> = saved_eq_presets(settings).into_iter().filter(|p| p.id != id).collect();
    write_eq_presets(settings, &list);
}

pub(crate) fn next_custom_eq_id(saved: &[SavedEqPreset]) -> String {
    let mut n = saved.len() + 1;
    while saved.iter().any(|p| p.id == format!("custom-user-{n}")) {
        n += 1;
    }
    format!("custom-user-{n}")
}

pub(crate) fn rename_eq_preset(settings: &mut AppSettings, id: &str, new_name: String) -> bool {
    let trimmed = new_name.trim().to_string();
    if trimmed.is_empty() {
        return false;
    }
    let mut list = saved_eq_presets(settings);
    let Some(item) = list.iter_mut().find(|p| p.id == id) else {
        return false;
    };
    item.name = trimmed.clone();
    write_eq_presets(settings, &list);
    if pref_str(settings, &["audioLab", "eq", "presetId"], "") == id {
        set_pref(settings, &["audioLab", "eq", "profileName"], json!(trimmed));
    }
    true
}

pub(crate) fn clear_eq_presets(settings: &mut AppSettings) {
    write_eq_presets(settings, &[]);
}

fn write_eq_presets(settings: &mut AppSettings, list: &[SavedEqPreset]) {
    let val: Vec<Value> = list
        .iter()
        .map(|p| {
            let bands: Vec<Value> = p
                .bands
                .iter()
                .map(|b| {
                    json!({
                        "type": b.kind.as_str(),
                        "freq": b.freq,
                        "gain": b.gain_db,
                        "q": b.q,
                        "enabled": b.enabled,
                    })
                })
                .collect();
            json!({ "id": p.id, "name": p.name, "preamp": p.preamp_db, "bands": bands })
        })
        .collect();
    set_pref(settings, &["audioLab", "eq", "savedPresets"], Value::Array(val));
}

#[cfg(test)]
pub(crate) fn set_eq_gains(settings: &mut AppSettings, gains: [f32; 6], preset_id: &str) {
    let bands: Vec<Band> = (0..6)
        .map(|i| Band {
            kind: BandKind::parse(EQ_TYPES[i]),
            freq: EQ_FREQS[i],
            gain_db: gains[i],
            q: if i == 0 || i == 5 { 0.71 } else { 1.41 },
            enabled: true,
        })
        .collect();
    set_eq_bands(settings, &bands, preset_id, None);
}

// builds the live biquad EqSettings sent straight to the audio player, optionally overriding with a per-song preset id
pub(crate) fn build_eq_settings_for(settings: &AppSettings, override_preset_id: Option<&str>) -> EqSettings {
    let auto_preamp = pref_bool(settings, &["audioLab", "eq", "autoPreamp"], true);
    let (enabled, user_preamp, bands) = if let Some(pid) = override_preset_id.filter(|s| !s.is_empty()) {
        if let Some(builtin) = EQ_PRESETS.iter().find(|p| p.id == pid) {
            let b: Vec<Band> = (0..6)
                .map(|i| Band {
                    kind: BandKind::parse(EQ_TYPES[i]),
                    freq: EQ_FREQS[i],
                    gain_db: builtin.gains[i],
                    q: if i == 0 || i == 5 { 0.71 } else { 1.41 },
                    enabled: true,
                })
                .collect();
            (true, 0.0, b)
        } else if let Some(saved) = saved_eq_presets(settings).into_iter().find(|p| p.id == pid) {
            (true, saved.preamp_db.clamp(-18.0, 12.0), saved.bands)
        } else {
            (
                pref_bool(settings, &["audioLab", "eq", "enabled"], false),
                pref_f32(settings, &["audioLab", "eq", "preamp"], 0.0).clamp(-18.0, 12.0),
                eq_bands(settings),
            )
        }
    } else {
        (
            pref_bool(settings, &["audioLab", "eq", "enabled"], false),
            pref_f32(settings, &["audioLab", "eq", "preamp"], 0.0).clamp(-18.0, 12.0),
            eq_bands(settings),
        )
    };
    let mut eq = EqSettings { enabled, preamp_db: user_preamp, bands };
    if auto_preamp {
        // drop headroom by peak boost across audible frequencies so loud boosts never clip
        let mut max_boost = 0.0f32;
        for step in 0..48 {
            let f = 20.0 * (1000.0f32).powf(step as f32 / 47.0);
            let db = crate::audio::eq::curve_db(&EqSettings { preamp_db: 0.0, ..eq.clone() }, f, 48_000.0);
            max_boost = max_boost.max(db);
        }
        eq.preamp_db = (user_preamp - max_boost).clamp(-24.0, 12.0);
    }
    eq
}

pub(crate) fn build_eq_settings(settings: &AppSettings) -> EqSettings {
    build_eq_settings_for(settings, None)
}

pub(crate) fn spatial_params(s: &AppSettings) -> crate::audio::spatial::SpatialParams {
    crate::audio::spatial::SpatialParams {
        crossfeed_enabled: pref_bool(s, &["audioLab", "spatial", "crossfeedEnabled"], false),
        crossfeed_cutoff_hz: pref_f32(s, &["audioLab", "spatial", "crossfeedCutoff"], 700.0).clamp(300.0, 2000.0),
        crossfeed_feed_db: pref_f32(s, &["audioLab", "spatial", "crossfeedFeed"], 4.5).clamp(1.0, 15.0),
        crossfeed_mix: pref_f32(s, &["audioLab", "spatial", "crossfeedMix"], 1.0).clamp(0.0, 1.0),
        mono: pref_bool(s, &["audioLab", "spatial", "mono"], false),
        balance: pref_f32(s, &["audioLab", "spatial", "balance"], 0.0).clamp(-1.0, 1.0),
        width: pref_f32(s, &["audioLab", "spatial", "width"], 1.0).clamp(0.0, 2.0),
        mono_bass_hz: pref_f32(s, &["audioLab", "spatial", "monoBassHz"], 0.0).clamp(0.0, 300.0),
        swap_channels: pref_bool(s, &["audioLab", "spatial", "swapChannels"], false),
        invert_left: pref_bool(s, &["audioLab", "spatial", "invertLeft"], false),
        invert_right: pref_bool(s, &["audioLab", "spatial", "invertRight"], false),
    }
}

// convenience getters for settings read every frame by Shell / Lyrics / Home
pub(crate) fn blur_enabled(s: &AppSettings) -> bool {
    pref_bool(s, &["appearance", "blur"], true)
}

// this used to be two switches on two pages, and lyrics were only soft with both on
pub(crate) fn lyrics_blur_enabled(s: &AppSettings) -> bool {
    s.lyrics_blur && pref_bool(s, &["appearance", "elementBlur"], true)
}

pub(crate) fn set_lyrics_blur(s: &mut AppSettings, on: bool) {
    s.lyrics_blur = on;
    if on {
        set_pref(s, &["appearance", "elementBlur"], json!(true));
    }
}

pub(crate) fn data_saver_enabled(s: &AppSettings) -> bool {
    pref_bool(s, &["behavior", "dataSaver"], false)
}

pub(crate) fn pause_when_muted(s: &AppSettings) -> bool {
    pref_bool(s, &["playback", "pauseOnMute"], false)
}

// ultra low stays the default since it's what the intel macs can afford every frame
pub(crate) fn blur_quality(s: &AppSettings) -> BlurQuality {
    match pref_str(s, &["appearance", "blurQuality"], "ultraLow") {
        "high" => BlurQuality::High,
        "low" => BlurQuality::Low,
        _ => BlurQuality::UltraLow,
    }
}

pub(crate) fn animations_enabled(s: &AppSettings) -> bool {
    pref_bool(s, &["appearance", "animations"], true)
}

pub(crate) fn high_bloom_enabled(s: &AppSettings) -> bool {
    pref_bool(s, &["nowPlaying", "lyricsHighBloom"], s.lyrics_glow)
}

// japanese and chinese readings in hangul, off by default
pub(crate) fn hangul_readings(s: &AppSettings) -> bool {
    pref_bool(s, &["nowPlaying", "hangulReadings"], false)
}

// the saved half of i18n::CHOICES
pub(crate) fn language(s: &AppSettings) -> &str {
    pref_str(s, &["behavior", "language"], "system")
}

pub(crate) fn romanize_enabled(s: &AppSettings) -> bool {
    pref_bool(s, &["nowPlaying", "romanizeLyrics"], true)
}

// the full player's cover as a square card with softly fading lyrics, hardcoded default unless toggled off
pub(crate) fn square_player(s: &AppSettings) -> bool {
    pref_bool(s, &["nowPlaying", "squarePlayer"], true)
}

// covers move unless they're switched off or data saver is on, the way the phone keeps them still to save data
pub(crate) fn animated_covers_enabled(s: &AppSettings) -> bool {
    pref_bool(s, &["nowPlaying", "animatedCovers"], true) && !data_saver_enabled(s)
}

// sharpest animated cover quality is on by default unless turned off or data saver is active
pub(crate) fn canvas_high_quality(s: &AppSettings) -> bool {
    pref_bool(s, &["nowPlaying", "canvasBestQuality"], true) && !data_saver_enabled(s)
}

// youtube music video playback in the player cover, toggled from the player sheet or settings
pub(crate) fn yt_video_enabled(s: &AppSettings) -> bool {
    pref_bool(s, &["nowPlaying", "ytVideoBackground"], false) && !data_saver_enabled(s)
}

pub(crate) fn onboarding_completed(s: &AppSettings) -> bool {
    pref_bool(s, &["onboarding", "completed"], false)
}

pub(crate) const CURRENT_TOUR_VERSION: u32 = 10;

pub(crate) fn tour_seen_version(s: &AppSettings) -> u32 {
    s.prefs.pointer("/guide/tourSeenVersion").and_then(|v| v.as_u64()).unwrap_or(0) as u32
}

pub(crate) fn mark_tour_seen(s: &mut AppSettings) {
    set_pref(s, &["guide", "tourSeenVersion"], json!(CURRENT_TOUR_VERSION));
}

pub(crate) fn profile_name(s: &AppSettings) -> String {
    let saved = pref_str(s, &["profile", "name"], "").trim();
    if !saved.is_empty() {
        return saved.to_string();
    }
    whoami::realname()
        .ok()
        .and_then(|n| n.split_whitespace().next().map(str::to_string))
        .unwrap_or_default()
}

pub(crate) fn profile_avatar_path(s: &AppSettings) -> Option<String> {
    let p = pref_str(s, &["profile", "avatarPath"], "").trim();
    if p.is_empty() { None } else { Some(p.to_string()) }
}

pub(crate) fn profile_card_number(s: &AppSettings) -> String {
    let saved = pref_str(s, &["profile", "cardNumber"], "").trim();
    if !saved.is_empty() {
        return saved.to_string();
    }
    let seed_name = profile_name(s);
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in seed_name.as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    let num = (hash % 89_999_999_999) + 10_000_000_000;
    format!("{num:011}")
}

fn format_date_from_unix_days(days: i64) -> String {
    // Howard Hinnant's Gregorian civil-from-days conversion
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let mon = MONTHS.get((m - 1).clamp(0, 11) as usize).copied().unwrap_or("Jan");
    format!("{mon} {d}, {year}")
}

pub(crate) fn profile_joined_label(s: &AppSettings) -> String {
    let saved = pref_str(s, &["profile", "joinedLabel"], "").trim();
    if !saved.is_empty() {
        return saved.to_string();
    }
    let days = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| (d.as_secs() / 86_400) as i64)
        .unwrap_or(0);
    format_date_from_unix_days(days)
}

pub(crate) fn ensure_profile_card_meta(s: &mut AppSettings) -> bool {
    let mut changed = false;
    if pref_str(s, &["profile", "cardNumber"], "").trim().is_empty() {
        let num = profile_card_number(s);
        set_pref(s, &["profile", "cardNumber"], json!(num));
        changed = true;
    }
    if pref_str(s, &["profile", "joinedLabel"], "").trim().is_empty() {
        let joined = profile_joined_label(s);
        set_pref(s, &["profile", "joinedLabel"], json!(joined));
        changed = true;
    }
    changed
}

pub(crate) fn high_quality_stream(s: &AppSettings) -> bool {
    if pref_bool(s, &["behavior", "dataSaver"], false) {
        return false;
    }
    s.audio_quality != "low" && s.high_quality_audio
}

pub(crate) fn autoplay_enabled(s: &AppSettings) -> bool {
    pref_bool(s, &["playback", "autoplay"], true)
}

// 0 means songs join with no gap and no fade
pub(crate) fn crossfade_secs(s: &AppSettings) -> f32 {
    if pref_str(s, &["playback", "transition"], "gapless") != "crossfade" {
        return 0.0;
    }
    pref_f32(s, &["playback", "crossfadeSecs"], 6.0).clamp(1.0, 12.0)
}

// the canvas also moves behind the player as its background, not only in the cover's square
pub(crate) fn canvas_background_enabled(s: &AppSettings) -> bool {
    pref_bool(s, &["nowPlaying", "canvasBackground"], true)
}

#[cfg(any(target_os = "linux", windows))]
pub(crate) fn close_to_tray_enabled(s: &AppSettings) -> bool {
    pref_bool(s, &["behavior", "closeToTray"], true)
}

#[cfg(target_os = "linux")]
pub(crate) fn top_bar_controls_enabled(s: &AppSettings) -> bool {
    pref_bool(s, &["behavior", "topBarControls"], false)
}

pub(crate) fn auto_update_check(s: &AppSettings) -> bool {
    pref_bool(s, &["updates", "autoCheck"], true)
}

// frees gpu and memory while the window sits hidden or unfocused in the background
pub(crate) fn background_restriction_enabled(s: &AppSettings) -> bool {
    pref_bool(s, &["behavior", "backgroundRestriction"], true)
}

const LOW_POWER_GPU: [&str; 2] = ["behavior", "lowPowerGpu"];

// draws with the built-in graphics card instead of the separate one, off so nobody's lyrics get less smooth on their own
pub(crate) fn low_power_gpu_enabled(s: &AppSettings) -> bool {
    pref_bool(s, &LOW_POWER_GPU, false)
}

pub(crate) fn set_low_power_gpu(s: &mut AppSettings, on: bool) {
    set_pref(s, &LOW_POWER_GPU, json!(on));
}

// read ahead of the library, the card is picked before anything else is loaded
pub(crate) fn saved_low_power_gpu() -> bool {
    natki_core::library::saved_prefs().and_then(|p| dig(&p, &LOW_POWER_GPU)?.as_bool()).unwrap_or(false)
}

pub(crate) const MINI_DEFAULT_BAR: (f32, f32) = (304.0, 74.0);
pub(crate) const MINI_DEFAULT_SQUARE: (f32, f32) = (240.0, 240.0);
const MINI_SIZE_VERSION: i64 = 2;

pub(crate) fn mini_player_size(s: &AppSettings) -> (f32, f32) {
    let ver = pref_f32(s, &["miniPlayer", "sizeVersion"], 1.0) as i64;
    let w = pref_f32(s, &["miniPlayer", "width"], MINI_DEFAULT_BAR.0);
    let h = pref_f32(s, &["miniPlayer", "height"], MINI_DEFAULT_BAR.1);
    if ver < MINI_SIZE_VERSION {
        // migrate exact legacy defaults so existing users get the compact Spotify-sized miniplayer without losing custom resizes
        if (w - 380.0).abs() < 1.5 && (h - 92.0).abs() < 1.5 {
            return MINI_DEFAULT_BAR;
        }
        if (w - 300.0).abs() < 1.5 && ((h - 300.0).abs() < 1.5 || (h - 320.0).abs() < 1.5) {
            return MINI_DEFAULT_SQUARE;
        }
    }
    super::mini_player::clamp_size(w, h)
}

pub(crate) fn mini_player_pinned(s: &AppSettings) -> bool {
    pref_bool(s, &["miniPlayer", "pinned"], true)
}

pub(crate) fn set_mini_player_size(s: &mut AppSettings, w: f32, h: f32) {
    let (cw, ch) = super::mini_player::clamp_size(w, h);
    set_pref(s, &["miniPlayer", "width"], json!(cw.round()));
    set_pref(s, &["miniPlayer", "height"], json!(ch.round()));
    set_pref(s, &["miniPlayer", "sizeVersion"], json!(MINI_SIZE_VERSION));
}

pub(crate) fn set_mini_player_pinned(s: &mut AppSettings, pinned: bool) {
    set_pref(s, &["miniPlayer", "pinned"], json!(pinned));
}

pub(crate) fn mini_player_lyrics(s: &AppSettings) -> bool {
    pref_bool(s, &["miniPlayer", "lyrics"], false)
}

pub(crate) fn set_mini_player_lyrics(s: &mut AppSettings, on: bool) {
    set_pref(s, &["miniPlayer", "lyrics"], json!(on));
}

pub(crate) fn player_bar_position(s: &AppSettings) -> &str {
    match pref_str(s, &["appearance", "playerBarPosition"], "bottom") {
        "bottom-left" => "bottom-left",
        "bottom-right" => "bottom-right",
        "top" => "top",
        _ => "bottom",
    }
}

pub(crate) fn theme_mode(s: &AppSettings) -> &'static str {
    match pref_str(s, &["appearance", "themeMode"], "cover") {
        "native" => "native",
        "monochrome" => "monochrome",
        // "obsidian" too, the still blue look this one grew out of
        _ => "cover",
    }
}

// whether the colours follow the cover. the system's look keeps the system's accent unless someone asks for the cover's,
// and someone who had turned it off in the old blue look keeps it still until they pick cover colours themselves
pub(crate) fn follows_cover(s: &AppSettings) -> bool {
    match theme_mode(s) {
        "monochrome" => false,
        "native" => pref_bool(s, &["appearance", "coverAccent"], false),
        _ => pref_str(s, &["appearance", "themeMode"], "") == "cover" || pref_bool(s, &["appearance", "coverAccent"], true),
    }
}

// whether the accent is a choice of its own. cover colours always follow the song and monochrome never does, so it's
// left to the system's colours, and to the old blue look someone had kept still, where turning it on picks cover colours
pub(crate) fn accent_can_be_chosen(s: &AppSettings) -> bool {
    match theme_mode(s) {
        "native" => true,
        "monochrome" => false,
        _ => !follows_cover(s),
    }
}

// what someone new starts with. it's written down only for them, so nobody already listening sees their app change
pub(crate) fn set_newcomer_defaults(s: &mut AppSettings) {
    let start = [(["appearance", "themeMode"], json!("monochrome")), (["nowPlaying", "ytVideoBackground"], json!(true))];
    for (path, value) in start {
        if s.prefs.pointer(&format!("/{}/{}", path[0], path[1])).is_none() {
            set_pref(s, &path, value);
        }
    }
}

pub(crate) fn floating_island_enabled(s: &AppSettings) -> bool {
    pref_bool(s, &["appearance", "floatingIsland"], true)
}

// how many upcoming songs the open island shows before its list has to be scrolled
pub(crate) const ISLAND_ROWS: [usize; 5] = [2, 3, 4, 5, 6];

pub(crate) fn island_rows(s: &AppSettings) -> usize {
    (pref_f32(s, &["appearance", "islandRows"], 3.0).round() as usize).clamp(ISLAND_ROWS[0], ISLAND_ROWS[ISLAND_ROWS.len() - 1])
}

// lets whoever works on the link open its page before listeners can
static LINK_PREVIEW: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| std::env::var_os("NATKI_PREVIEW_LINK").is_some());

pub(crate) fn category_coming_soon(cat: Category) -> bool {
    match cat {
        Category::Devices => !*LINK_PREVIEW,
        Category::Modules | Category::Companion => true,
        _ => false,
    }
}

pub(crate) fn home_bento_enabled(s: &AppSettings) -> bool {
    pref_bool(s, &["appearance", "homeBento"], true)
}

pub(crate) fn player_visualizer_enabled(s: &AppSettings) -> bool {
    pref_bool(s, &["nowPlaying", "visualizer"], true)
}

pub(crate) const UI_ZOOM_MIN: f32 = 0.75;
pub(crate) const UI_ZOOM_MAX: f32 = 1.50;
pub(crate) const UI_ZOOM_STEP: f32 = 0.10;
pub(crate) const UI_ZOOM_DEFAULT: f32 = 1.0;

pub(crate) fn ui_zoom(s: &AppSettings) -> f32 {
    let raw = pref_f32(s, &["appearance", "uiZoom"], UI_ZOOM_DEFAULT);
    if !raw.is_finite() {
        return UI_ZOOM_DEFAULT;
    }
    ((raw.clamp(UI_ZOOM_MIN, UI_ZOOM_MAX)) * 100.0).round() / 100.0
}

pub(crate) fn set_ui_zoom(s: &mut AppSettings, zoom: f32) -> f32 {
    let clamped = if zoom.is_finite() {
        ((zoom.clamp(UI_ZOOM_MIN, UI_ZOOM_MAX)) * 100.0).round() / 100.0
    } else {
        UI_ZOOM_DEFAULT
    };
    set_pref(s, &["appearance", "uiZoom"], json!(clamped));
    clamped
}

pub(crate) fn panel_radius(s: &AppSettings) -> f32 {
    pref_f32(s, &["appearance", "panelRadius"], crate::theme::PANEL_RADIUS).clamp(0.0, 22.0)
}

pub(crate) fn native_theme_path(s: &AppSettings) -> &str {
    pref_str(s, &["appearance", "nativeThemePath"], "")
}

// some settings leave their page while they'd change nothing, and a result shouldn't lead to one that isn't there
fn on_its_page(s: &AppSettings, title: &str) -> bool {
    match title {
        COVER_ACCENT_TITLE => accent_can_be_chosen(s),
        "Up next songs shown" => floating_island_enabled(s),
        "Hangul pronunciation" => romanize_enabled(s),
        "High quality animated covers" => pref_bool(s, &["nowPlaying", "animatedCovers"], true),
        _ => true,
    }
}

pub(crate) fn search_matches(s: &AppSettings, query: &str) -> Vec<&'static SearchEntry> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    SEARCH_INDEX
        .iter()
        .filter(|e| on_its_page(s, e.title))
        .filter(|e| {
            let vi = |s: &str| crate::i18n::vi(s).is_some_and(|v| v.to_lowercase().contains(&q));
            let shown = |s: &'static str| crate::i18n::tr_str(s).to_lowercase().contains(&q);
            e.title.to_lowercase().contains(&q)
                || e.keywords.to_lowercase().contains(&q)
                || e.cat.label().to_lowercase().contains(&q)
                || vi(e.title)
                || vi(e.cat.label())
                || shown(e.title)
                || shown(e.cat.label())
        })
        .collect()
}

pub(crate) fn network_ip_version(s: &AppSettings) -> &str {
    match pref_str(s, &["network", "ipVersion"], "auto") {
        "v4" => "v4",
        "v6" => "v6",
        _ => "auto",
    }
}

pub(crate) fn network_proxy_enabled(s: &AppSettings) -> bool {
    pref_bool(s, &["network", "proxyEnabled"], false)
}

pub(crate) fn network_proxy_scheme(s: &AppSettings) -> &str {
    if pref_str(s, &["network", "proxyScheme"], "http") == "socks5" {
        "socks5"
    } else {
        "http"
    }
}

pub(crate) fn network_proxy_host_port(s: &AppSettings) -> &str {
    pref_str(s, &["network", "proxyHostPort"], "")
}

pub(crate) fn network_proxy_user(s: &AppSettings) -> &str {
    pref_str(s, &["network", "proxyUser"], "")
}

pub(crate) fn network_proxy_pass(s: &AppSettings) -> &str {
    pref_str(s, &["network", "proxyPass"], "")
}

pub(crate) fn network_potoken_url(s: &AppSettings) -> &str {
    pref_str(s, &["network", "potokenUrl"], "")
}

pub(crate) fn yt_auth_playback(s: &AppSettings) -> bool {
    pref_bool(s, &["ytmusic", "useAuthForPlayback"], false)
}

pub(crate) fn yt_auth_browse(s: &AppSettings) -> bool {
    pref_bool(s, &["ytmusic", "useAuthForBrowse"], false)
}

pub(crate) fn skip_silence_enabled(s: &AppSettings) -> bool {
    pref_bool(s, &["playback", "skipSilence"], false)
}

pub(crate) fn replay_gain_mode(s: &AppSettings) -> natki_core::replaygain::ReplayGainMode {
    natki_core::replaygain::ReplayGainMode::from_str(pref_str(s, &["playback", "replayGainMode"], "track"))
}

pub(crate) fn loudness_params(s: &AppSettings) -> crate::audio::limiter::LoudnessParams {
    crate::audio::limiter::LoudnessParams {
        enabled: pref_bool(s, &["audioLab", "loudness", "enabled"], false),
        boost_db: pref_f32(s, &["audioLab", "loudness", "boostDb"], 2.0).clamp(0.0, 6.0),
        compression: pref_f32(s, &["audioLab", "loudness", "compression"], 0.40).clamp(0.0, 1.0),
    }
}

pub(crate) fn reverb_params(s: &AppSettings) -> crate::audio::reverb::ReverbParams {
    crate::audio::reverb::ReverbParams {
        enabled: pref_bool(s, &["audioLab", "reverb", "enabled"], false),
        mix: pref_f32(s, &["audioLab", "reverb", "mix"], 0.50),
        room_size: pref_f32(s, &["audioLab", "reverb", "roomSize"], 0.55),
        damping: pref_f32(s, &["audioLab", "reverb", "damping"], 0.45),
        wet: pref_f32(s, &["audioLab", "reverb", "wet"], 0.60),
        dry: pref_f32(s, &["audioLab", "reverb", "dry"], 1.00),
        width: pref_f32(s, &["audioLab", "reverb", "width"], 1.00),
        pre_delay_ms: pref_f32(s, &["audioLab", "reverb", "preDelayMs"], 12.0),
        low_cut_hz: pref_f32(s, &["audioLab", "reverb", "lowCutHz"], 180.0),
    }
    .clamped()
}

pub(crate) fn reverb_preset_id(s: &AppSettings) -> &str {
    pref_str(s, &["audioLab", "reverb", "presetId"], "room")
}

pub(crate) fn set_reverb_preset(s: &mut AppSettings, p: &crate::audio::reverb::ReverbPreset) {
    set_pref(s, &["audioLab", "reverb", "mix"], json!(p.mix));
    set_pref(s, &["audioLab", "reverb", "roomSize"], json!(p.room_size));
    set_pref(s, &["audioLab", "reverb", "damping"], json!(p.damping));
    set_pref(s, &["audioLab", "reverb", "wet"], json!(p.wet));
    set_pref(s, &["audioLab", "reverb", "dry"], json!(1.0));
    set_pref(s, &["audioLab", "reverb", "width"], json!(p.width));
    set_pref(s, &["audioLab", "reverb", "preDelayMs"], json!(p.pre_delay_ms));
    set_pref(s, &["audioLab", "reverb", "lowCutHz"], json!(p.low_cut_hz));
    set_pref(s, &["audioLab", "reverb", "presetId"], json!(p.id));
}

pub(crate) fn eight_d_params(s: &AppSettings) -> crate::audio::reverb::EightDParams {
    crate::audio::reverb::EightDParams {
        enabled: pref_bool(s, &["audioLab", "eightD", "enabled"], false),
        speed_hz: pref_f32(s, &["audioLab", "eightD", "speedHz"], 0.15),
        depth: pref_f32(s, &["audioLab", "eightD", "depth"], 0.85),
        reverb_level: pref_f32(s, &["audioLab", "eightD", "reverbLevel"], 0.40),
    }
    .clamped()
}

pub(crate) fn transport_fade_enabled(s: &AppSettings) -> bool {
    pref_bool(s, &["audioLab", "transport", "enabled"], false)
}

pub(crate) fn transport_fade_ms(s: &AppSettings) -> f32 {
    pref_f32(s, &["audioLab", "transport", "lengthMs"], 900.0).clamp(300.0, 3000.0)
}

pub(crate) fn transport_effect(s: &AppSettings) -> crate::audio::transport_fx::TransportEffect {
    crate::audio::transport_fx::TransportEffect::parse(pref_str(s, &["audioLab", "transport", "effect"], "off"))
}

pub(crate) fn ai_filter_enabled(s: &AppSettings) -> bool {
    pref_bool(s, &["behavior", "aiFilter"], true)
}

pub(crate) fn volume_curve_params(s: &AppSettings) -> crate::audio::VolumeCurveParams {
    crate::audio::VolumeCurveParams {
        enabled: pref_bool(s, &["audioLab", "volumeCurve", "enabled"], false),
        exponent: pref_f32(s, &["audioLab", "volumeCurve", "exponent"], 2.0),
        limit: pref_f32(s, &["audioLab", "volumeCurve", "limit"], 1.0),
    }
    .clamped()
}

// levels saved while the slider was straight are moved once to where the usual curve sounds the same, so nobody's music
// changes loudness with an update. true when there's something to save
pub(crate) fn keep_loudness_on_usual_curve(s: &mut AppSettings) -> bool {
    let done = ["audioLab", "volumeCurve", "usual"];
    if pref_bool(s, &done, false) {
        return false;
    }
    if !volume_curve_params(s).enabled {
        s.player_volume = s.player_volume.clamp(0.0, 1.0).powf(1.0 / crate::audio::VolumeCurveParams::USUAL as f64);
    }
    set_pref(s, &done, json!(true));
    true
}

pub(crate) fn module_lossless_mode(s: &AppSettings) -> &str {
    let explicit = pref_str(s, &["audioLab", "moduleLosslessMode"], "");
    if !explicit.is_empty() {
        return match explicit {
            "off" | "before" | "hotswap" => explicit,
            _ => "before",
        };
    }
    if pref_bool(s, &["audioLab", "preferModuleLossless"], true) {
        "before"
    } else {
        "off"
    }
}

pub(crate) fn sync_lyrics_to_video(s: &AppSettings) -> bool {
    pref_bool(s, &["nowPlaying", "syncLyricsToVideo"], true)
}

pub(crate) fn prefer_module_lossless(s: &AppSettings) -> bool {
    module_lossless_mode(s) == "before"
}

pub(crate) fn self_hosted_flac_upgrade(s: &AppSettings) -> bool {
    pref_bool(s, &["mediaServers", "autoUpgradeFlac"], true)
}

// resets active Audio Lab DSP, transition, and quality tuning back to factory defaults while keeping saved EQ and FX presets intact
pub(crate) fn reset_audio_lab_defaults(s: &mut AppSettings) {
    let defaults = AppSettings::default();
    s.normalize_volume = defaults.normalize_volume;
    s.high_quality_audio = defaults.high_quality_audio;
    s.audio_quality = defaults.audio_quality;

    let flat_bands: Vec<Band> = (0..6)
        .map(|i| Band {
            kind: BandKind::parse(EQ_TYPES[i]),
            freq: EQ_FREQS[i],
            gain_db: 0.0,
            q: if i == 0 || i == 5 { 0.71 } else { 1.41 },
            enabled: true,
        })
        .collect();
    set_eq_bands(s, &flat_bands, "flat", Some(""));
    set_pref(s, &["audioLab", "eq", "enabled"], json!(false));
    set_pref(s, &["audioLab", "eq", "preamp"], json!(0.0));
    set_pref(s, &["audioLab", "eq", "autoPreamp"], json!(true));

    set_pref(s, &["audioLab", "spatial", "crossfeedEnabled"], json!(false));
    set_pref(s, &["audioLab", "spatial", "crossfeedCutoff"], json!(700.0));
    set_pref(s, &["audioLab", "spatial", "crossfeedFeed"], json!(4.5));
    set_pref(s, &["audioLab", "spatial", "crossfeedMix"], json!(1.0));
    set_pref(s, &["audioLab", "spatial", "mono"], json!(false));
    set_pref(s, &["audioLab", "spatial", "balance"], json!(0.0));
    set_pref(s, &["audioLab", "spatial", "width"], json!(1.0));
    set_pref(s, &["audioLab", "spatial", "monoBassHz"], json!(0.0));
    set_pref(s, &["audioLab", "spatial", "swapChannels"], json!(false));
    set_pref(s, &["audioLab", "spatial", "invertLeft"], json!(false));
    set_pref(s, &["audioLab", "spatial", "invertRight"], json!(false));

    set_pref(s, &["audioLab", "reverb", "enabled"], json!(false));
    set_pref(s, &["audioLab", "reverb", "mix"], json!(0.50));
    set_pref(s, &["audioLab", "reverb", "roomSize"], json!(0.55));
    set_pref(s, &["audioLab", "reverb", "damping"], json!(0.45));
    set_pref(s, &["audioLab", "reverb", "wet"], json!(0.60));
    set_pref(s, &["audioLab", "reverb", "dry"], json!(1.00));
    set_pref(s, &["audioLab", "reverb", "width"], json!(1.00));
    set_pref(s, &["audioLab", "reverb", "preDelayMs"], json!(12.0));
    set_pref(s, &["audioLab", "reverb", "lowCutHz"], json!(180.0));
    set_pref(s, &["audioLab", "reverb", "presetId"], json!("room"));

    set_pref(s, &["audioLab", "eightD", "enabled"], json!(false));
    set_pref(s, &["audioLab", "eightD", "speedHz"], json!(0.15));
    set_pref(s, &["audioLab", "eightD", "depth"], json!(0.85));
    set_pref(s, &["audioLab", "eightD", "reverbLevel"], json!(0.40));

    set_pref(s, &["audioLab", "loudness", "enabled"], json!(false));
    set_pref(s, &["audioLab", "loudness", "boostDb"], json!(2.0));
    set_pref(s, &["audioLab", "loudness", "compression"], json!(0.40));

    set_pref(s, &["audioLab", "transport", "enabled"], json!(false));
    set_pref(s, &["audioLab", "transport", "lengthMs"], json!(900.0));
    set_pref(s, &["audioLab", "transport", "effect"], json!("off"));

    set_pref(s, &["audioLab", "volumeCurve", "enabled"], json!(false));
    set_pref(s, &["audioLab", "volumeCurve", "exponent"], json!(2.0));
    set_pref(s, &["audioLab", "volumeCurve", "limit"], json!(1.0));

    set_pref(s, &["audioLab", "moduleLosslessMode"], json!("before"));
    set_pref(s, &["audioLab", "preferModuleLossless"], json!(true));

    set_pref(s, &["playback", "transition"], json!("gapless"));
    set_pref(s, &["playback", "crossfadeSecs"], json!(6.0));
    set_pref(s, &["playback", "skipSilence"], json!(false));
    set_pref(s, &["playback", "replayGainMode"], json!("track"));
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FxPreset {
    pub id: String,
    pub name: String,
    pub eq_enabled: bool,
    pub eq_preset_id: String,
    pub eq_bands: Option<Vec<Band>>,
    pub eq_preamp_db: Option<f32>,
    pub eq_auto_preamp: Option<bool>,
    pub eq_profile: Option<String>,
    pub spatial: crate::audio::spatial::SpatialParams,
    pub reverb: crate::audio::reverb::ReverbParams,
    pub reverb_preset_id: Option<String>,
    pub eight_d: crate::audio::reverb::EightDParams,
    pub loudness: crate::audio::limiter::LoudnessParams,
    pub transition_mode: Option<String>,
    pub crossfade_secs: Option<f32>,
    pub skip_silence: Option<bool>,
    pub transport_enabled: Option<bool>,
    pub transport_length_ms: Option<f32>,
    pub transport_effect: Option<String>,
    pub volume_curve: Option<crate::audio::VolumeCurveParams>,
    pub normalize_volume: Option<bool>,
    pub replay_gain_mode: Option<String>,
}

pub(crate) fn saved_fx_presets(s: &AppSettings) -> Vec<FxPreset> {
    let Some(arr) = dig(&s.prefs, &["audioLab", "fxPresets"]).and_then(Value::as_array) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|v| {
            let id = v.get("id")?.as_str()?.to_string();
            let name = v.get("name")?.as_str()?.to_string();
            let sp = v.get("spatial");
            let rv = v.get("reverb");
            let ed = v.get("eightD");
            let ld = v.get("loudness");
            let eq = v.get("eq");
            let tr = v.get("transition");
            let tfx = v.get("transport");
            let vc = v.get("volumeCurve");
            let b = |o: Option<&Value>, k: &str, d: bool| o.and_then(|x| x.get(k)).and_then(Value::as_bool).unwrap_or(d);
            let f = |o: Option<&Value>, k: &str, d: f32| o.and_then(|x| x.get(k)).and_then(Value::as_f64).map(|x| x as f32).unwrap_or(d);
            let ob = |o: Option<&Value>, k: &str| o.and_then(|x| x.get(k)).and_then(Value::as_bool);
            let of = |o: Option<&Value>, k: &str| o.and_then(|x| x.get(k)).and_then(Value::as_f64).map(|x| x as f32);
            let os = |o: Option<&Value>, k: &str| o.and_then(|x| x.get(k)).and_then(Value::as_str).map(str::to_string);
            let eq_bands = eq.and_then(|o| o.get("nodes")).and_then(Value::as_array).map(|nodes| {
                nodes
                    .iter()
                    .take(crate::audio::eq::MAX_BANDS)
                    .enumerate()
                    .map(|(i, n)| Band {
                        kind: n
                            .get("type")
                            .and_then(Value::as_str)
                            .map(BandKind::parse)
                            .unwrap_or_else(|| BandKind::parse(EQ_TYPES.get(i).copied().unwrap_or("PK"))),
                        freq: n
                            .get("freq")
                            .and_then(Value::as_f64)
                            .map(|x| x as f32)
                            .unwrap_or_else(|| EQ_FREQS.get(i).copied().unwrap_or(1000.0))
                            .clamp(10.0, 24_000.0),
                        gain_db: n.get("gain").and_then(Value::as_f64).map(|x| x as f32).unwrap_or(0.0).clamp(-24.0, 24.0),
                        q: n
                            .get("q")
                            .and_then(Value::as_f64)
                            .map(|x| x as f32)
                            .unwrap_or(if i == 0 || i == 5 { 0.71 } else { 1.41 })
                            .clamp(0.1, 20.0),
                        enabled: n.get("enabled").and_then(Value::as_bool).unwrap_or(true),
                    })
                    .collect()
            });
            let volume_curve = vc.map(|o| {
                crate::audio::VolumeCurveParams {
                    enabled: o.get("enabled").and_then(Value::as_bool).unwrap_or(false),
                    exponent: o.get("exponent").and_then(Value::as_f64).map(|x| x as f32).unwrap_or(2.0),
                    limit: o.get("limit").and_then(Value::as_f64).map(|x| x as f32).unwrap_or(1.0),
                }
                .clamped()
            });
            Some(FxPreset {
                id,
                name,
                eq_enabled: v.get("eqEnabled").and_then(Value::as_bool).unwrap_or(false),
                eq_preset_id: v.get("eqPresetId").and_then(Value::as_str).unwrap_or("flat").to_string(),
                eq_bands,
                eq_preamp_db: of(eq, "preamp"),
                eq_auto_preamp: ob(eq, "autoPreamp"),
                eq_profile: os(eq, "profile"),
                spatial: crate::audio::spatial::SpatialParams {
                    crossfeed_enabled: b(sp, "crossfeedEnabled", false),
                    crossfeed_cutoff_hz: f(sp, "crossfeedCutoff", 700.0),
                    crossfeed_feed_db: f(sp, "crossfeedFeed", 4.5),
                    crossfeed_mix: f(sp, "crossfeedMix", 1.0),
                    mono: b(sp, "mono", false),
                    balance: f(sp, "balance", 0.0),
                    width: f(sp, "width", 1.0),
                    mono_bass_hz: f(sp, "monoBassHz", 0.0),
                    swap_channels: b(sp, "swapChannels", false),
                    invert_left: b(sp, "invertLeft", false),
                    invert_right: b(sp, "invertRight", false),
                },
                reverb: crate::audio::reverb::ReverbParams {
                    enabled: b(rv, "enabled", false),
                    mix: f(rv, "mix", 0.5),
                    room_size: f(rv, "roomSize", 0.55),
                    damping: f(rv, "damping", 0.45),
                    wet: f(rv, "wet", 0.6),
                    dry: f(rv, "dry", 1.0),
                    width: f(rv, "width", 1.0),
                    pre_delay_ms: f(rv, "preDelayMs", 12.0),
                    low_cut_hz: f(rv, "lowCutHz", 180.0),
                },
                reverb_preset_id: os(rv, "presetId"),
                eight_d: crate::audio::reverb::EightDParams {
                    enabled: b(ed, "enabled", false),
                    speed_hz: f(ed, "speedHz", 0.15),
                    depth: f(ed, "depth", 0.85),
                    reverb_level: f(ed, "reverbLevel", 0.4),
                },
                loudness: crate::audio::limiter::LoudnessParams {
                    enabled: b(ld, "enabled", false),
                    boost_db: f(ld, "boostDb", 2.0),
                    compression: f(ld, "compression", 0.4),
                },
                transition_mode: os(tr, "mode"),
                crossfade_secs: of(tr, "crossfadeSecs"),
                skip_silence: ob(tr, "skipSilence"),
                transport_enabled: ob(tfx, "enabled"),
                transport_length_ms: of(tfx, "lengthMs"),
                transport_effect: os(tfx, "effect"),
                volume_curve,
                normalize_volume: v.get("normalizeVolume").and_then(Value::as_bool),
                replay_gain_mode: v.get("replayGainMode").and_then(Value::as_str).map(str::to_string),
            })
        })
        .collect()
}

pub(crate) fn save_fx_preset(s: &mut AppSettings, name: String) -> String {
    let mut list = saved_fx_presets(s);
    let mut n = list.len() + 1;
    while list.iter().any(|p| p.id == format!("fx-{n}")) {
        n += 1;
    }
    let pid = format!("fx-{n}");
    let preset = FxPreset {
        id: pid.clone(),
        name,
        eq_enabled: pref_bool(s, &["audioLab", "eq", "enabled"], false),
        eq_preset_id: pref_str(s, &["audioLab", "eq", "presetId"], "flat").to_string(),
        eq_bands: Some(eq_bands(s)),
        eq_preamp_db: Some(pref_f32(s, &["audioLab", "eq", "preamp"], 0.0)),
        eq_auto_preamp: Some(pref_bool(s, &["audioLab", "eq", "autoPreamp"], true)),
        eq_profile: Some(eq_profile_name(s).to_string()),
        spatial: spatial_params(s),
        reverb: reverb_params(s),
        reverb_preset_id: Some(reverb_preset_id(s).to_string()),
        eight_d: eight_d_params(s),
        loudness: loudness_params(s),
        transition_mode: Some(pref_str(s, &["playback", "transition"], "gapless").to_string()),
        crossfade_secs: Some(pref_f32(s, &["playback", "crossfadeSecs"], 6.0)),
        skip_silence: Some(pref_bool(s, &["playback", "skipSilence"], false)),
        transport_enabled: Some(transport_fade_enabled(s)),
        transport_length_ms: Some(transport_fade_ms(s)),
        transport_effect: Some(transport_effect(s).as_str().to_string()),
        volume_curve: Some(volume_curve_params(s)),
        normalize_volume: Some(s.normalize_volume),
        replay_gain_mode: Some(pref_str(s, &["playback", "replayGainMode"], "track").to_string()),
    };
    list.push(preset);
    write_fx_presets(s, &list);
    pid
}

pub(crate) fn delete_fx_preset(s: &mut AppSettings, id: &str) {
    let list: Vec<FxPreset> = saved_fx_presets(s).into_iter().filter(|p| p.id != id).collect();
    write_fx_presets(s, &list);
}

pub(crate) fn rename_fx_preset(s: &mut AppSettings, id: &str, new_name: String) -> bool {
    let trimmed = new_name.trim().to_string();
    if trimmed.is_empty() {
        return false;
    }
    let mut list = saved_fx_presets(s);
    let Some(item) = list.iter_mut().find(|p| p.id == id) else {
        return false;
    };
    item.name = trimmed;
    write_fx_presets(s, &list);
    true
}

pub(crate) fn clear_fx_presets(s: &mut AppSettings) {
    write_fx_presets(s, &[]);
}

pub(crate) fn apply_fx_preset(s: &mut AppSettings, p: &FxPreset) {
    set_pref(s, &["audioLab", "eq", "enabled"], json!(p.eq_enabled));
    if let Some(bands) = &p.eq_bands {
        set_eq_bands(s, bands, &p.eq_preset_id, p.eq_profile.as_deref());
    } else {
        set_pref(s, &["audioLab", "eq", "presetId"], json!(p.eq_preset_id));
    }
    if let Some(pre) = p.eq_preamp_db {
        set_pref(s, &["audioLab", "eq", "preamp"], json!(pre));
    }
    if let Some(auto) = p.eq_auto_preamp {
        set_pref(s, &["audioLab", "eq", "autoPreamp"], json!(auto));
    }
    set_pref(s, &["audioLab", "spatial", "crossfeedEnabled"], json!(p.spatial.crossfeed_enabled));
    set_pref(s, &["audioLab", "spatial", "crossfeedCutoff"], json!(p.spatial.crossfeed_cutoff_hz));
    set_pref(s, &["audioLab", "spatial", "crossfeedFeed"], json!(p.spatial.crossfeed_feed_db));
    set_pref(s, &["audioLab", "spatial", "crossfeedMix"], json!(p.spatial.crossfeed_mix));
    set_pref(s, &["audioLab", "spatial", "mono"], json!(p.spatial.mono));
    set_pref(s, &["audioLab", "spatial", "balance"], json!(p.spatial.balance));
    set_pref(s, &["audioLab", "spatial", "width"], json!(p.spatial.width));
    set_pref(s, &["audioLab", "spatial", "monoBassHz"], json!(p.spatial.mono_bass_hz));
    set_pref(s, &["audioLab", "spatial", "swapChannels"], json!(p.spatial.swap_channels));
    set_pref(s, &["audioLab", "spatial", "invertLeft"], json!(p.spatial.invert_left));
    set_pref(s, &["audioLab", "spatial", "invertRight"], json!(p.spatial.invert_right));
    set_pref(s, &["audioLab", "reverb", "enabled"], json!(p.reverb.enabled));
    set_pref(s, &["audioLab", "reverb", "mix"], json!(p.reverb.mix));
    set_pref(s, &["audioLab", "reverb", "roomSize"], json!(p.reverb.room_size));
    set_pref(s, &["audioLab", "reverb", "damping"], json!(p.reverb.damping));
    set_pref(s, &["audioLab", "reverb", "wet"], json!(p.reverb.wet));
    set_pref(s, &["audioLab", "reverb", "dry"], json!(p.reverb.dry));
    set_pref(s, &["audioLab", "reverb", "width"], json!(p.reverb.width));
    set_pref(s, &["audioLab", "reverb", "preDelayMs"], json!(p.reverb.pre_delay_ms));
    set_pref(s, &["audioLab", "reverb", "lowCutHz"], json!(p.reverb.low_cut_hz));
    if let Some(rv_id) = &p.reverb_preset_id {
        set_pref(s, &["audioLab", "reverb", "presetId"], json!(rv_id));
    }
    set_pref(s, &["audioLab", "eightD", "enabled"], json!(p.eight_d.enabled));
    set_pref(s, &["audioLab", "eightD", "speedHz"], json!(p.eight_d.speed_hz));
    set_pref(s, &["audioLab", "eightD", "depth"], json!(p.eight_d.depth));
    set_pref(s, &["audioLab", "eightD", "reverbLevel"], json!(p.eight_d.reverb_level));
    set_pref(s, &["audioLab", "loudness", "enabled"], json!(p.loudness.enabled));
    set_pref(s, &["audioLab", "loudness", "boostDb"], json!(p.loudness.boost_db));
    set_pref(s, &["audioLab", "loudness", "compression"], json!(p.loudness.compression));
    if let Some(mode) = &p.transition_mode {
        set_pref(s, &["playback", "transition"], json!(mode));
    }
    if let Some(secs) = p.crossfade_secs {
        set_pref(s, &["playback", "crossfadeSecs"], json!(secs));
    }
    if let Some(skip) = p.skip_silence {
        set_pref(s, &["playback", "skipSilence"], json!(skip));
    }
    if let Some(en) = p.transport_enabled {
        set_pref(s, &["audioLab", "transport", "enabled"], json!(en));
    }
    if let Some(ms) = p.transport_length_ms {
        set_pref(s, &["audioLab", "transport", "lengthMs"], json!(ms));
    }
    if let Some(eff) = &p.transport_effect {
        set_pref(s, &["audioLab", "transport", "effect"], json!(eff));
    }
    if let Some(vc) = p.volume_curve {
        let vc = vc.clamped();
        set_pref(s, &["audioLab", "volumeCurve", "enabled"], json!(vc.enabled));
        set_pref(s, &["audioLab", "volumeCurve", "exponent"], json!(vc.exponent));
        set_pref(s, &["audioLab", "volumeCurve", "limit"], json!(vc.limit));
    }
    if let Some(norm) = p.normalize_volume {
        s.normalize_volume = norm;
    }
    if let Some(rg) = &p.replay_gain_mode {
        set_pref(s, &["playback", "replayGainMode"], json!(rg));
    }
}

fn write_fx_presets(s: &mut AppSettings, list: &[FxPreset]) {
    let vals: Vec<Value> = list
        .iter()
        .map(|p| {
            let mut obj = serde_json::Map::new();
            obj.insert("id".into(), json!(p.id));
            obj.insert("name".into(), json!(p.name));
            obj.insert("eqEnabled".into(), json!(p.eq_enabled));
            obj.insert("eqPresetId".into(), json!(p.eq_preset_id));
            if p.eq_bands.is_some() || p.eq_preamp_db.is_some() || p.eq_auto_preamp.is_some() || p.eq_profile.is_some() {
                let mut eq_obj = serde_json::Map::new();
                if let Some(bands) = &p.eq_bands {
                    let nodes: Vec<Value> = bands
                        .iter()
                        .take(crate::audio::eq::MAX_BANDS)
                        .enumerate()
                        .map(|(i, b)| {
                            json!({
                                "id": format!("b{i}"),
                                "type": b.kind.as_str(),
                                "freq": (b.freq * 10.0).round() / 10.0,
                                "gain": (b.gain_db * 10.0).round() / 10.0,
                                "q": (b.q * 100.0).round() / 100.0,
                                "enabled": b.enabled,
                            })
                        })
                        .collect();
                    eq_obj.insert("nodes".into(), Value::Array(nodes));
                }
                if let Some(pre) = p.eq_preamp_db {
                    eq_obj.insert("preamp".into(), json!(pre));
                }
                if let Some(auto) = p.eq_auto_preamp {
                    eq_obj.insert("autoPreamp".into(), json!(auto));
                }
                if let Some(prof) = &p.eq_profile {
                    eq_obj.insert("profile".into(), json!(prof));
                }
                obj.insert("eq".into(), Value::Object(eq_obj));
            }
            obj.insert(
                "spatial".into(),
                json!({
                    "crossfeedEnabled": p.spatial.crossfeed_enabled,
                    "crossfeedCutoff": p.spatial.crossfeed_cutoff_hz,
                    "crossfeedFeed": p.spatial.crossfeed_feed_db,
                    "crossfeedMix": p.spatial.crossfeed_mix,
                    "mono": p.spatial.mono,
                    "balance": p.spatial.balance,
                    "width": p.spatial.width,
                    "monoBassHz": p.spatial.mono_bass_hz,
                    "swapChannels": p.spatial.swap_channels,
                    "invertLeft": p.spatial.invert_left,
                    "invertRight": p.spatial.invert_right,
                }),
            );
            let mut rv_obj = json!({
                "enabled": p.reverb.enabled,
                "mix": p.reverb.mix,
                "roomSize": p.reverb.room_size,
                "damping": p.reverb.damping,
                "wet": p.reverb.wet,
                "dry": p.reverb.dry,
                "width": p.reverb.width,
                "preDelayMs": p.reverb.pre_delay_ms,
                "lowCutHz": p.reverb.low_cut_hz,
            });
            if let Some(rv_id) = &p.reverb_preset_id {
                rv_obj["presetId"] = json!(rv_id);
            }
            obj.insert("reverb".into(), rv_obj);
            obj.insert(
                "eightD".into(),
                json!({
                    "enabled": p.eight_d.enabled,
                    "speedHz": p.eight_d.speed_hz,
                    "depth": p.eight_d.depth,
                    "reverbLevel": p.eight_d.reverb_level,
                }),
            );
            obj.insert(
                "loudness".into(),
                json!({
                    "enabled": p.loudness.enabled,
                    "boostDb": p.loudness.boost_db,
                    "compression": p.loudness.compression,
                }),
            );
            if p.transition_mode.is_some() || p.crossfade_secs.is_some() || p.skip_silence.is_some() {
                obj.insert(
                    "transition".into(),
                    json!({
                        "mode": p.transition_mode,
                        "crossfadeSecs": p.crossfade_secs,
                        "skipSilence": p.skip_silence,
                    }),
                );
            }
            if p.transport_enabled.is_some() || p.transport_length_ms.is_some() || p.transport_effect.is_some() {
                obj.insert(
                    "transport".into(),
                    json!({
                        "enabled": p.transport_enabled,
                        "lengthMs": p.transport_length_ms,
                        "effect": p.transport_effect,
                    }),
                );
            }
            if let Some(vc) = p.volume_curve {
                obj.insert(
                    "volumeCurve".into(),
                    json!({
                        "enabled": vc.enabled,
                        "exponent": vc.exponent,
                        "limit": vc.limit,
                    }),
                );
            }
            if let Some(norm) = p.normalize_volume {
                obj.insert("normalizeVolume".into(), json!(norm));
            }
            if let Some(rg) = &p.replay_gain_mode {
                obj.insert("replayGainMode".into(), json!(rg));
            }
            Value::Object(obj)
        })
        .collect();
    set_pref(s, &["audioLab", "fxPresets"], Value::Array(vals));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_finds_settings_across_categories() {
        let s = AppSettings::default();
        assert!(search_matches(&s, "equalizer").iter().any(|e| e.cat == Category::AudioLab));
        assert!(search_matches(&s, "phone").iter().any(|e| e.cat == Category::Devices));
        assert!(search_matches(&s, "bloom").iter().any(|e| e.cat == Category::NowPlaying));
        assert!(search_matches(&s, "onboarding").iter().any(|e| e.cat == Category::About));
        assert!(search_matches(&s, "descriptions").is_empty());
        assert!(search_matches(&s, "한글").iter().any(|e| e.cat == Category::NowPlaying));
        assert!(search_matches(&s, "tiếng việt").iter().any(|e| e.title == "Language"));
        assert!(search_matches(&s, "chất lượng nhạc").iter().any(|e| e.cat == Category::AudioLab));
        assert!(search_matches(&s, "version").iter().all(|e| e.cat == Category::About || e.title == "IP version"));
        assert!(search_matches(&s, "báo lỗi").iter().any(|e| e.cat == Category::About));
        assert!(search_matches(&s, "sao lưu").iter().any(|e| e.cat == Category::Storage));
    }

    #[test]
    fn eq_auto_preamp_prevents_clipping() {
        let mut s = AppSettings::default();
        set_pref(&mut s, &["audioLab", "eq", "enabled"], json!(true));
        set_pref(&mut s, &["audioLab", "eq", "autoPreamp"], json!(true));
        set_eq_gains(&mut s, [6.0, 0.0, 0.0, 0.0, 0.0, 0.0], "custom");
        let built = build_eq_settings(&s);
        assert!(built.enabled);
        assert!(built.preamp_db <= -5.5, "expected negative preamp headroom, got {}", built.preamp_db);
    }

    #[test]
    fn fx_preset_roundtrips_full_audio_lab_state_and_reads_legacy() {
        let mut s = AppSettings::default();
        s.normalize_volume = true;
        let custom_bands = vec![
            Band { kind: BandKind::LowShelf, freq: 80.0, gain_db: 3.5, q: 0.8, enabled: true },
            Band { kind: BandKind::Peak, freq: 1200.0, gain_db: -2.0, q: 1.8, enabled: true },
        ];
        set_eq_bands(&mut s, &custom_bands, "custom-1", Some("Studio"));
        set_pref(&mut s, &["audioLab", "eq", "enabled"], json!(true));
        set_pref(&mut s, &["audioLab", "eq", "preamp"], json!(-2.5));
        set_pref(&mut s, &["audioLab", "eq", "autoPreamp"], json!(false));
        set_pref(&mut s, &["audioLab", "spatial", "crossfeedEnabled"], json!(true));
        set_pref(&mut s, &["audioLab", "reverb", "enabled"], json!(true));
        set_pref(&mut s, &["audioLab", "reverb", "presetId"], json!("hall"));
        set_pref(&mut s, &["audioLab", "eightD", "enabled"], json!(true));
        set_pref(&mut s, &["audioLab", "loudness", "enabled"], json!(true));
        set_pref(&mut s, &["playback", "transition"], json!("crossfade"));
        set_pref(&mut s, &["playback", "crossfadeSecs"], json!(8.0));
        set_pref(&mut s, &["playback", "skipSilence"], json!(true));
        set_pref(&mut s, &["audioLab", "transport", "enabled"], json!(true));
        set_pref(&mut s, &["audioLab", "transport", "lengthMs"], json!(1500.0));
        set_pref(&mut s, &["audioLab", "transport", "effect"], json!("tape_stop"));
        set_pref(&mut s, &["audioLab", "volumeCurve", "enabled"], json!(true));
        set_pref(&mut s, &["audioLab", "volumeCurve", "exponent"], json!(2.8));
        set_pref(&mut s, &["audioLab", "volumeCurve", "limit"], json!(0.85));
        set_pref(&mut s, &["playback", "replayGainMode"], json!("album"));

        let pid = save_fx_preset(&mut s, "Full Lab".into());
        reset_audio_lab_defaults(&mut s);
        assert_eq!(pref_str(&s, &["playback", "transition"], "gapless"), "gapless");
        assert!(!volume_curve_params(&s).enabled);
        assert!(!transport_fade_enabled(&s));

        let loaded = saved_fx_presets(&s).into_iter().find(|p| p.id == pid).unwrap();
        apply_fx_preset(&mut s, &loaded);
        assert!(pref_bool(&s, &["audioLab", "eq", "enabled"], false));
        assert_eq!(eq_bands(&s).len(), 2);
        assert_eq!(eq_bands(&s)[0].gain_db, 3.5);
        assert_eq!(eq_profile_name(&s), "Studio");
        assert_eq!(pref_f32(&s, &["audioLab", "eq", "preamp"], 0.0), -2.5);
        assert!(!pref_bool(&s, &["audioLab", "eq", "autoPreamp"], true));
        assert_eq!(reverb_preset_id(&s), "hall");
        assert_eq!(pref_str(&s, &["playback", "transition"], "gapless"), "crossfade");
        assert_eq!(pref_f32(&s, &["playback", "crossfadeSecs"], 6.0), 8.0);
        assert!(pref_bool(&s, &["playback", "skipSilence"], false));
        assert!(transport_fade_enabled(&s));
        assert_eq!(transport_fade_ms(&s), 1500.0);
        assert_eq!(transport_effect(&s).as_str(), "tape_stop");
        let vc = volume_curve_params(&s);
        assert!(vc.enabled && (vc.exponent - 2.8).abs() < 0.01 && (vc.limit - 0.85).abs() < 0.01);
        assert!(s.normalize_volume);
        assert_eq!(pref_str(&s, &["playback", "replayGainMode"], "track"), "album");

        // legacy JSON without new fields still loads and preserves current transition/volume curve
        set_pref(
            &mut s,
            &["audioLab", "fxPresets"],
            json!([{ "id": "fx-old", "name": "Legacy", "eqEnabled": true, "eqPresetId": "warm" }]),
        );
        let legacy = saved_fx_presets(&s).into_iter().next().unwrap();
        assert!(legacy.transition_mode.is_none() && legacy.volume_curve.is_none());
        apply_fx_preset(&mut s, &legacy);
        assert_eq!(pref_str(&s, &["playback", "transition"], "gapless"), "crossfade");
        assert!(volume_curve_params(&s).enabled);
    }

    #[test]
    fn profile_card_metadata_initializes_and_formats_dates() {
        assert_eq!(format_date_from_unix_days(0), "Jan 1, 1970");
        assert_eq!(format_date_from_unix_days(20_426), "Dec 4, 2025");
        let mut s = AppSettings::default();
        set_pref(&mut s, &["profile", "name"], json!("Kuldip"));
        assert!(ensure_profile_card_meta(&mut s));
        let num = profile_card_number(&s);
        assert_eq!(num.len(), 11);
        assert!(num.chars().all(|c| c.is_ascii_digit()));
        assert!(!ensure_profile_card_meta(&mut s));
    }

    #[test]
    fn square_player_defaults_to_true_even_with_legacy_edge_pref() {
        let mut s = AppSettings::default();
        assert!(square_player(&s));
        set_pref(&mut s, &["nowPlaying", "playerStyle"], json!("edge"));
        assert!(square_player(&s));
        set_pref(&mut s, &["nowPlaying", "squarePlayer"], json!(false));
        assert!(!square_player(&s));
    }

    #[test]
    fn category_from_str_maps_spotify_to_integrations() {
        assert_eq!(Category::from_str("spotify"), Some(Category::Integrations));
    }

    #[test]
    fn tour_seen_version_defaults_zero_and_persists() {
        let mut s = AppSettings::default();
        assert_eq!(tour_seen_version(&s), 0);
        mark_tour_seen(&mut s);
        assert_eq!(tour_seen_version(&s), CURRENT_TOUR_VERSION);
    }

    #[test]
    fn fx_and_eq_presets_support_unique_ids_rename_delete_and_clear() {
        let mut s = AppSettings::default();
        let f1 = save_fx_preset(&mut s, "Night".into());
        let f2 = save_fx_preset(&mut s, "Studio".into());
        delete_fx_preset(&mut s, &f1);
        let f3 = save_fx_preset(&mut s, "Bass".into());
        assert_ne!(f2, f3);
        assert!(rename_fx_preset(&mut s, &f2, "  Late Night  ".into()));
        assert!(!rename_fx_preset(&mut s, &f2, "   ".into()));
        assert_eq!(saved_fx_presets(&s).iter().find(|p| p.id == f2).unwrap().name, "Late Night");
        clear_fx_presets(&mut s);
        assert!(saved_fx_presets(&s).is_empty());

        let sample_band = Band { kind: BandKind::Peak, freq: 1000.0, gain_db: 2.0, q: 1.4, enabled: true };
        let e1 = next_custom_eq_id(&saved_eq_presets(&s));
        save_eq_preset(&mut s, SavedEqPreset { id: e1.clone(), name: "V-Shape".into(), preamp_db: -1.0, bands: vec![sample_band] });
        let e2 = next_custom_eq_id(&saved_eq_presets(&s));
        save_eq_preset(&mut s, SavedEqPreset { id: e2.clone(), name: "Vocal".into(), preamp_db: 0.0, bands: vec![sample_band] });
        delete_eq_preset(&mut s, &e1);
        let e3 = next_custom_eq_id(&saved_eq_presets(&s));
        assert_ne!(e2, e3);
        set_pref(&mut s, &["audioLab", "eq", "presetId"], json!(e2));
        assert!(rename_eq_preset(&mut s, &e2, "Warm Vocal".into()));
        assert_eq!(eq_profile_name(&s), "Warm Vocal");
        clear_eq_presets(&mut s);
        assert!(saved_eq_presets(&s).is_empty());
    }

    #[test]
    fn reset_audio_lab_defaults_restores_dsp_and_keeps_saved_presets() {
        let mut s = AppSettings::default();
        let fx_id = save_fx_preset(&mut s, "My FX".into());
        save_eq_preset(
            &mut s,
            SavedEqPreset {
                id: "custom-1".into(),
                name: "My EQ".into(),
                preamp_db: -2.0,
                bands: vec![Band { kind: BandKind::Peak, freq: 500.0, gain_db: 4.0, q: 1.2, enabled: true }],
            },
        );
        set_pref(&mut s, &["audioLab", "eq", "enabled"], json!(true));
        set_pref(&mut s, &["audioLab", "eq", "preamp"], json!(6.0));
        set_pref(&mut s, &["audioLab", "spatial", "crossfeedEnabled"], json!(true));
        set_pref(&mut s, &["audioLab", "spatial", "balance"], json!(0.6));
        set_pref(&mut s, &["audioLab", "reverb", "enabled"], json!(true));
        set_pref(&mut s, &["audioLab", "eightD", "enabled"], json!(true));
        set_pref(&mut s, &["audioLab", "loudness", "enabled"], json!(true));
        set_pref(&mut s, &["audioLab", "transport", "enabled"], json!(true));
        set_pref(&mut s, &["audioLab", "volumeCurve", "enabled"], json!(true));
        set_pref(&mut s, &["audioLab", "moduleLosslessMode"], json!("off"));
        set_pref(&mut s, &["playback", "transition"], json!("crossfade"));
        set_pref(&mut s, &["playback", "skipSilence"], json!(true));
        set_pref(&mut s, &["playback", "replayGainMode"], json!("off"));
        s.normalize_volume = true;
        s.audio_quality = "low".into();

        reset_audio_lab_defaults(&mut s);

        let defaults = AppSettings::default();
        assert_eq!(s.normalize_volume, defaults.normalize_volume);
        assert_eq!(s.audio_quality, defaults.audio_quality);
        assert!(!build_eq_settings(&s).enabled);
        assert!(!spatial_params(&s).crossfeed_enabled);
        assert_eq!(spatial_params(&s).balance, 0.0);
        assert!(!reverb_params(&s).enabled);
        assert!(!eight_d_params(&s).enabled);
        assert!(!loudness_params(&s).enabled);
        assert!(!transport_fade_enabled(&s));
        assert!(!volume_curve_params(&s).enabled);
        assert_eq!(module_lossless_mode(&s), "before");
        assert_eq!(crossfade_secs(&s), 0.0);
        assert!(!skip_silence_enabled(&s));
        assert_eq!(saved_fx_presets(&s).len(), 1);
        assert_eq!(saved_fx_presets(&s)[0].id, fx_id);
        assert_eq!(saved_eq_presets(&s).len(), 1);
        assert_eq!(saved_eq_presets(&s)[0].id, "custom-1");
    }

    #[test]
    fn mini_player_prefs_default_clamp_and_persist() {
        let mut s = AppSettings::default();
        assert_eq!(mini_player_size(&s), MINI_DEFAULT_BAR);
        assert!(mini_player_pinned(&s));
        set_mini_player_size(&mut s, 900.0, 20.0);
        assert_eq!(mini_player_size(&s), (560.0, super::super::mini_player::MIN_H));
        set_mini_player_pinned(&mut s, false);
        assert!(!mini_player_pinned(&s));
    }

    #[test]
    fn mini_player_migrates_legacy_defaults_but_preserves_custom_and_v2_sizes() {
        let mut s = AppSettings::default();
        set_pref(&mut s, &["miniPlayer", "width"], json!(380.0));
        set_pref(&mut s, &["miniPlayer", "height"], json!(92.0));
        assert_eq!(mini_player_size(&s), MINI_DEFAULT_BAR);

        set_pref(&mut s, &["miniPlayer", "width"], json!(300.0));
        set_pref(&mut s, &["miniPlayer", "height"], json!(300.0));
        assert_eq!(mini_player_size(&s), MINI_DEFAULT_SQUARE);

        set_pref(&mut s, &["miniPlayer", "height"], json!(320.0));
        assert_eq!(mini_player_size(&s), MINI_DEFAULT_SQUARE);

        set_pref(&mut s, &["miniPlayer", "width"], json!(340.0));
        set_pref(&mut s, &["miniPlayer", "height"], json!(280.0));
        assert_eq!(mini_player_size(&s), (340.0, 280.0));

        set_mini_player_size(&mut s, 380.0, 92.0);
        assert_eq!(mini_player_size(&s), (380.0, 92.0));
    }

    #[test]
    fn newcomers_start_in_black_and_white_with_videos_and_nobody_else_changes() {
        let old = AppSettings::default();
        assert!(theme_mode(&old) == "cover" && !yt_video_enabled(&old));
        let mut new = AppSettings::default();
        set_newcomer_defaults(&mut new);
        assert!(theme_mode(&new) == "monochrome" && yt_video_enabled(&new));
        // a choice made before is never written over
        let mut chosen = AppSettings::default();
        set_pref(&mut chosen, &["appearance", "themeMode"], json!("native"));
        set_pref(&mut chosen, &["nowPlaying", "ytVideoBackground"], json!(false));
        set_newcomer_defaults(&mut chosen);
        assert!(theme_mode(&chosen) == "native" && !yt_video_enabled(&chosen));
    }

    #[test]
    fn the_old_blue_look_becomes_cover_colours_but_keeps_a_choice_to_stay_still() {
        let mut s = AppSettings::default();
        set_pref(&mut s, &["appearance", "themeMode"], json!("obsidian"));
        assert!(theme_mode(&s) == "cover" && follows_cover(&s));
        set_pref(&mut s, &["appearance", "coverAccent"], json!(false));
        assert!(!follows_cover(&s));
        set_pref(&mut s, &["appearance", "themeMode"], json!("cover"));
        assert!(follows_cover(&s));
        set_pref(&mut s, &["appearance", "themeMode"], json!("monochrome"));
        assert!(!follows_cover(&s));
    }

    #[test]
    fn the_systems_look_keeps_its_own_accent_until_asked() {
        let mut s = AppSettings::default();
        set_pref(&mut s, &["appearance", "themeMode"], json!("native"));
        assert!(!follows_cover(&s));
        // a choice made before stays as it was
        set_pref(&mut s, &["appearance", "coverAccent"], json!(true));
        assert!(follows_cover(&s));
        set_pref(&mut s, &["appearance", "coverAccent"], json!(false));
        assert!(!follows_cover(&s));
    }

    #[test]
    fn the_accent_is_offered_only_where_it_changes_something() {
        let mut s = AppSettings::default();
        let offered = |s: &AppSettings| {
            let found = search_matches(s, COVER_ACCENT_TITLE).iter().any(|e| e.title == COVER_ACCENT_TITLE);
            assert_eq!(found, accent_can_be_chosen(s));
            found
        };
        for (mode, expected) in [("cover", false), ("monochrome", false), ("native", true)] {
            set_pref(&mut s, &["appearance", "themeMode"], json!(mode));
            assert_eq!(offered(&s), expected, "{mode}");
        }
        set_pref(&mut s, &["appearance", "coverAccent"], json!(false));
        assert!(offered(&s));
        set_pref(&mut s, &["appearance", "themeMode"], json!("obsidian"));
        assert!(offered(&s));
    }

    #[test]
    fn lyrics_blur_is_one_switch_and_keeps_what_either_old_one_said() {
        let mut s = AppSettings { lyrics_blur: true, ..AppSettings::default() };
        assert!(lyrics_blur_enabled(&s));
        set_pref(&mut s, &["appearance", "elementBlur"], json!(false));
        assert!(!lyrics_blur_enabled(&s));
        set_lyrics_blur(&mut s, true);
        assert!(lyrics_blur_enabled(&s));
        set_lyrics_blur(&mut s, false);
        assert!(!lyrics_blur_enabled(&s));
    }

    #[test]
    fn search_leaves_out_settings_that_left_their_page() {
        let mut s = AppSettings::default();
        let found = |s: &AppSettings| search_matches(s, "up next songs").len();
        assert_eq!(found(&s), 1);
        set_pref(&mut s, &["appearance", "floatingIsland"], json!(false));
        assert_eq!(found(&s), 0);
    }

    #[test]
    fn a_saved_volume_sounds_the_same_on_the_usual_curve() {
        let mut s = AppSettings { player_volume: 0.15, ..AppSettings::default() };
        assert!(keep_loudness_on_usual_curve(&mut s));
        let moved = s.player_volume;
        assert!((volume_curve_params(&s).gain(moved as f32) - 0.15).abs() < 1e-4);
        // only once
        assert!(!keep_loudness_on_usual_curve(&mut s) && s.player_volume == moved);
        // a curve of one's own stays exactly as it was
        let mut own = AppSettings { player_volume: 0.15, ..AppSettings::default() };
        set_pref(&mut own, &["audioLab", "volumeCurve", "enabled"], json!(true));
        assert!(keep_loudness_on_usual_curve(&mut own) && own.player_volume == 0.15);
    }

    #[test]
    fn appearance_theme_prefs_default_and_clamp() {
        let mut s = AppSettings::default();
        assert_eq!(theme_mode(&s), "cover");
        assert!(follows_cover(&s));
        assert!(floating_island_enabled(&s));
        assert_eq!(panel_radius(&s), crate::theme::PANEL_RADIUS);
        set_pref(&mut s, &["appearance", "themeMode"], json!("native"));
        set_pref(&mut s, &["appearance", "panelRadius"], json!(99.0));
        assert_eq!(theme_mode(&s), "native");
        assert_eq!(panel_radius(&s), 22.0);
        assert!(!mini_player_lyrics(&s));
        set_mini_player_lyrics(&mut s, true);
        assert!(mini_player_lyrics(&s));
        assert_eq!(player_bar_position(&s), "bottom");
        set_pref(&mut s, &["appearance", "playerBarPosition"], json!("top"));
        assert_eq!(player_bar_position(&s), "top");
        assert!(home_bento_enabled(&s));
        assert!(player_visualizer_enabled(&s));
        set_pref(&mut s, &["appearance", "homeBento"], json!(false));
        set_pref(&mut s, &["nowPlaying", "visualizer"], json!(false));
        assert!(!home_bento_enabled(&s));
        assert!(!player_visualizer_enabled(&s));
        assert_eq!(ui_zoom(&s), 1.0);
        assert_eq!(set_ui_zoom(&mut s, 2.5), UI_ZOOM_MAX);
        assert_eq!(ui_zoom(&s), UI_ZOOM_MAX);
        assert_eq!(set_ui_zoom(&mut s, 0.2), UI_ZOOM_MIN);
        assert_eq!(ui_zoom(&s), UI_ZOOM_MIN);
        assert_eq!(set_ui_zoom(&mut s, 1.15), 1.15);
    }
}
