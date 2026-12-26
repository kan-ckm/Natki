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
    Modules,
    Profiles,
    Local,
    Advanced,
    Experimental,
}

impl Category {
    pub(crate) const ALL: [Category; 13] = [
        Category::AudioLab,
        Category::Playback,
        Category::NowPlaying,
        Category::Behavior,
        Category::Appearance,
        Category::Integrations,
        Category::Modules,
        Category::Storage,
        Category::Devices,
        Category::Profiles,
        Category::Local,
        Category::Advanced,
        Category::Experimental,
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
            Self::Modules => "Modules",
            Self::Profiles => "Profiles",
            Self::Local => "Local music",
            Self::Advanced => "Advanced",
            Self::Experimental => "Experimental",
        }
    }

    pub(crate) fn icon(self) -> &'static str {
        match self {
            Self::AudioLab => "volume",
            Self::Playback => "play",
            Self::NowPlaying => "lyrics",
            Self::Behavior => "pointer",
            Self::Appearance => "sparkles",
            Self::Storage => "download",
            Self::Devices => "swap",
            Self::Integrations => "share",
            Self::Modules => "flask",
            Self::Profiles => "artist",
            Self::Local => "music",
            Self::Advanced => "settings",
            Self::Experimental => "flask",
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
            "modules" | "module" => Some(Self::Modules),
            "profiles" | "profile" => Some(Self::Profiles),
            "local" => Some(Self::Local),
            "advanced" => Some(Self::Advanced),
            "experimental" | "exp" | "labs" => Some(Self::Experimental),
            _ => None,
        }
    }
}

pub(crate) struct SearchEntry {
    pub title: &'static str,
    pub keywords: &'static str,
    pub cat: Category,
    pub sub: Option<&'static str>,
}

pub(crate) const SEARCH_INDEX: &[SearchEntry] = &[
    SearchEntry { title: "Equalizer", keywords: "eq bands presets preamp", cat: Category::AudioLab, sub: Some("eq") },
    SearchEntry { title: "Audio Quality", keywords: "bitrate auto high low stream", cat: Category::AudioLab, sub: Some("quality") },
    SearchEntry { title: "Even out songs", keywords: "normalize loudness volume", cat: Category::Playback, sub: None },
    SearchEntry { title: "Pause when muted", keywords: "mute pause", cat: Category::Playback, sub: None },
    SearchEntry { title: "Save last state", keywords: "remember queue restart", cat: Category::Playback, sub: None },
    SearchEntry { title: "Keep shuffle on", keywords: "persistent shuffle", cat: Category::Playback, sub: None },
    SearchEntry { title: "Skip silence", keywords: "trim quiet", cat: Category::Playback, sub: None },
    SearchEntry { title: "Autoplay", keywords: "endless radio infinite continue", cat: Category::Playback, sub: None },
    SearchEntry { title: "Crossfade", keywords: "transition gapless fade blend mix audio lab", cat: Category::AudioLab, sub: Some("transition") },
    SearchEntry { title: "Lyrics source", keywords: "provider auto apple musixmatch lrclib", cat: Category::NowPlaying, sub: None },
    SearchEntry { title: "Player style", keywords: "square cover edge full player look lyrics fade", cat: Category::NowPlaying, sub: None },
    SearchEntry { title: "Discord", keywords: "rich presence status rpc", cat: Category::Integrations, sub: Some("discord") },
    SearchEntry { title: "Music Sync", keywords: "sync import spotify apple youtube music playlist đồng bộ", cat: Category::Integrations, sub: Some("sync") },
    SearchEntry { title: "Spotify", keywords: "sync import playlist liked spotify đồng bộ", cat: Category::Integrations, sub: Some("spotify") },
    SearchEntry { title: "Apple Music", keywords: "sync import playlist library xml csv apple music đồng bộ", cat: Category::Integrations, sub: Some("apple_music") },
    SearchEntry { title: "YouTube Music", keywords: "sync import playlist liked youtube music ytmusic đồng bộ", cat: Category::Integrations, sub: Some("youtube_music") },
    SearchEntry { title: "Last.fm", keywords: "scrobble lastfm audioscrobbler", cat: Category::Integrations, sub: Some("lastfm") },
    SearchEntry { title: "ListenBrainz", keywords: "scrobble listenbrainz", cat: Category::Integrations, sub: Some("listenbrainz") },
    SearchEntry { title: "Modules", keywords: "addon plugin extension source lyrics", cat: Category::Modules, sub: None },
    SearchEntry { title: "Profiles", keywords: "account people passcode password lock switch", cat: Category::Profiles, sub: None },
    SearchEntry { title: "Updates", keywords: "update version github release", cat: Category::Advanced, sub: None },
    SearchEntry { title: "Lyrics text size", keywords: "scale size font", cat: Category::NowPlaying, sub: None },
    SearchEntry { title: "Romanise lyrics", keywords: "romaji korean hangul pinyin", cat: Category::NowPlaying, sub: None },
    SearchEntry { title: "Hangul pronunciation", keywords: "korean hangul pronunciation japanese chinese 한글 발음", cat: Category::NowPlaying, sub: None },
    SearchEntry { title: "Apple Music animated covers", keywords: "animated covers apple music tidal motion canvas moving background mirror", cat: Category::NowPlaying, sub: None },
    SearchEntry { title: "High quality animated covers", keywords: "sharpest best quality hd animated covers motion canvas", cat: Category::NowPlaying, sub: None },
    SearchEntry { title: "YouTube video background", keywords: "youtube video music video cover mv", cat: Category::NowPlaying, sub: None },
    SearchEntry { title: "Audio-reactive visualizer", keywords: "visualizer spectrum fft eq bars glow audio reactive", cat: Category::NowPlaying, sub: None },
    SearchEntry { title: "Distance blur", keywords: "lyrics blur", cat: Category::NowPlaying, sub: None },
    SearchEntry { title: "High quality bloom", keywords: "glow bloom lyrics", cat: Category::NowPlaying, sub: None },
    SearchEntry { title: "Data saver", keywords: "bandwidth low", cat: Category::Behavior, sub: None },
    SearchEntry { title: "Language", keywords: "language korean english vietnamese tiếng việt ngon ngu ngôn ngữ 한국어 언어", cat: Category::Behavior, sub: None },
    SearchEntry { title: "Background restriction", keywords: "background ram memory battery sleep light low power", cat: Category::Behavior, sub: None },
    SearchEntry { title: "Hide explicit songs", keywords: "explicit filter home", cat: Category::Behavior, sub: None },
    #[cfg(target_os = "linux")]
    SearchEntry { title: "Keep playing in tray when closed", keywords: "tray close background minimize indicator", cat: Category::Behavior, sub: None },
    #[cfg(target_os = "linux")]
    SearchEntry { title: "Show playback buttons in top bar", keywords: "tray panel gnome top bar pill buttons controls", cat: Category::Behavior, sub: None },
    //some olaceholder for corner sadius
    SearchEntry { title: "Cover rounding", keywords: "corner radius artwork", cat: Category::Appearance, sub: None },
    SearchEntry { title: "Theme", keywords: "obsidian native matugen monochrome colors palette", cat: Category::Appearance, sub: None },
    SearchEntry { title: "Native theme", keywords: "dotfiles quickshell hyprland matugen material you colors.json", cat: Category::Appearance, sub: None },
    SearchEntry { title: "Living cover accent", keywords: "dynamic accent album artwork color", cat: Category::Appearance, sub: None },
    SearchEntry { title: "Floating player island", keywords: "dock bottom bar glass island", cat: Category::Appearance, sub: None },
    SearchEntry { title: "Player bar position", keywords: "bottom left right top dock position", cat: Category::Appearance, sub: None },
    SearchEntry { title: "Panel rounding", keywords: "corner radius panel bento", cat: Category::Appearance, sub: None },
    SearchEntry { title: "Auto-advance Home hero", keywords: "hero carousel", cat: Category::Appearance, sub: None },
    SearchEntry { title: "Zen Home mode", keywords: "zen focus home hide recommendations minimal desk", cat: Category::Appearance, sub: None },
    SearchEntry { title: "Quick Resume Bento", keywords: "bento quick resume pinned home desk", cat: Category::Appearance, sub: None },
    SearchEntry { title: "Animated ambient backdrop", keywords: "background colors", cat: Category::Appearance, sub: None },
    SearchEntry { title: "Blur", keywords: "glass frosted", cat: Category::Appearance, sub: None },
    SearchEntry { title: "Blur quality", keywords: "blur ultra low high gpu smooth blocky", cat: Category::Appearance, sub: None },
    SearchEntry { title: "Animations", keywords: "motion springs", cat: Category::Appearance, sub: None },
    SearchEntry { title: "Storage & backups", keywords: "cache export import json", cat: Category::Storage, sub: None },
    SearchEntry { title: "Smart downloads", keywords: "offline auto cache lru liked recent limit", cat: Category::Storage, sub: None },
    SearchEntry { title: "Device integration", keywords: "phone pair remote sync", cat: Category::Devices, sub: None },
    SearchEntry { title: "Local music folders", keywords: "flac mp3 m4a local", cat: Category::Local, sub: None },
    SearchEntry { title: "Use my source order", keywords: "lyrics provider order priority custom sort override", cat: Category::Advanced, sub: None },
    SearchEntry { title: "IP version", keywords: "ipv4 ipv6 auto network stack bot check youtube", cat: Category::Advanced, sub: None },
    SearchEntry { title: "Proxy", keywords: "http socks5 proxy network bypass bot youtube", cat: Category::Advanced, sub: None },
    SearchEntry { title: "PoToken server", keywords: "potoken bgutil botguard youtube guest network", cat: Category::Advanced, sub: None },
    SearchEntry { title: "Reset YouTube session", keywords: "visitor id bot check clear youtube session", cat: Category::Advanced, sub: None },
    SearchEntry { title: "Use account for playback", keywords: "youtube music cookie login auth playback bot check", cat: Category::Integrations, sub: Some("youtube_music") },
    SearchEntry { title: "First-user onboarding", keywords: "welcome setup intro wizard", cat: Category::Experimental, sub: None },
];

#[derive(Clone, Copy)]
pub(crate) struct EqPreset {
    pub id: &'static str,
    pub name: &'static str,
    pub gains: [f32; 6],
}

// the default 6 band equalizer layout
pub(crate) const EQ_FREQS: [f32; 6] = [60.0, 230.0, 910.0, 3600.0, 7500.0, 14000.0];
pub(crate) const EQ_LABELS: [&str; 6] = ["60", "230", "910", "3.6k", "7.5k", "14k"];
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

// reads the 6-band EQ gains from settings.prefs.audioLab.eq.nodes (falling back to flat)
pub(crate) fn eq_gains(settings: &AppSettings) -> [f32; 6] {
    let mut gains = [0.0f32; 6];
    if let Some(arr) = dig(&settings.prefs, &["audioLab", "eq", "nodes"]).and_then(Value::as_array) {
        for (i, slot) in gains.iter_mut().enumerate() {
            if let Some(g) = arr.get(i).and_then(|n| n.get("gain")).and_then(Value::as_f64) {
                *slot = (g as f32).clamp(-12.0, 12.0);
            }
        }
    }
    gains
}

pub(crate) fn set_eq_gains(settings: &mut AppSettings, gains: [f32; 6], preset_id: &str) {
    let nodes: Vec<Value> = (0..6)
        .map(|i| {
            json!({
                "id": format!("b{i}"),
                "type": EQ_TYPES[i],
                "freq": EQ_FREQS[i],
                "gain": (gains[i] * 10.0).round() / 10.0,
                "q": if i == 0 || i == 5 { 0.71 } else { 1.41 },
                "enabled": true,
            })
        })
        .collect();
    set_pref(settings, &["audioLab", "eq", "nodes"], Value::Array(nodes));
    set_pref(settings, &["audioLab", "eq", "presetId"], Value::String(preset_id.to_string()));
}

// builds the live biquad EqSettings sent straight to the audio player
pub(crate) fn build_eq_settings(settings: &AppSettings) -> EqSettings {
    let enabled = pref_bool(settings, &["audioLab", "eq", "enabled"], false);
    let auto_preamp = pref_bool(settings, &["audioLab", "eq", "autoPreamp"], true);
    let user_preamp = pref_f32(settings, &["audioLab", "eq", "preamp"], 0.0).clamp(-12.0, 12.0);
    let gains = eq_gains(settings);
    let bands: Vec<Band> = (0..6)
        .map(|i| Band {
            kind: BandKind::parse(EQ_TYPES[i]),
            freq: EQ_FREQS[i],
            gain_db: gains[i],
            q: if i == 0 || i == 5 { 0.71 } else { 1.41 },
            enabled: true,
        })
        .collect();
    let mut eq = EqSettings { enabled, preamp_db: user_preamp, bands };
    if auto_preamp {
        // drop headroom by peak boost across audible frequencies so loud boosts never clip
        let mut max_boost = 0.0f32;
        for step in 0..32 {
            let f = 20.0 * (1000.0f32).powf(step as f32 / 31.0);
            let db = crate::audio::eq::curve_db(&EqSettings { preamp_db: 0.0, ..eq.clone() }, f, 48_000.0);
            max_boost = max_boost.max(db);
        }
        eq.preamp_db = (user_preamp - max_boost).clamp(-18.0, 12.0);
    }
    eq
}

// convenience getters for settings read every frame by Shell / Lyrics / Home
pub(crate) fn blur_enabled(s: &AppSettings) -> bool {
    pref_bool(s, &["appearance", "blur"], true)
}

pub(crate) fn element_blur_enabled(s: &AppSettings) -> bool {
    pref_bool(s, &["appearance", "elementBlur"], true)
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

// japanese and chinese readings in hangul, on by default when the app speaks korean, the way the phone does it
pub(crate) fn hangul_readings(s: &AppSettings) -> bool {
    pref_bool(s, &["nowPlaying", "hangulReadings"], crate::i18n::korean())
}

// "system", "en", "ko" or "vi"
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
    pref_bool(s, &["nowPlaying", "animatedCovers"], true) && !pref_bool(s, &["behavior", "dataSaver"], false)
}

// sharpest animated cover quality is on by default unless turned off or data saver is active
pub(crate) fn canvas_high_quality(s: &AppSettings) -> bool {
    pref_bool(s, &["nowPlaying", "canvasBestQuality"], true) && !pref_bool(s, &["behavior", "dataSaver"], false)
}

// youtube music video playback in the player cover, toggled from the player sheet or settings
pub(crate) fn yt_video_enabled(s: &AppSettings) -> bool {
    pref_bool(s, &["nowPlaying", "ytVideoBackground"], false) && !pref_bool(s, &["behavior", "dataSaver"], false)
}

pub(crate) fn onboarding_completed(s: &AppSettings) -> bool {
    pref_bool(s, &["onboarding", "completed"], false)
}

pub(crate) fn quick_guide_dismissed(s: &AppSettings) -> bool {
    pref_bool(s, &["guide", "dismissed"], false)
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

pub(crate) fn theme_mode(s: &AppSettings) -> &str {
    match pref_str(s, &["appearance", "themeMode"], "obsidian") {
        "native" => "native",
        "monochrome" => "monochrome",
        _ => "obsidian",
    }
}

pub(crate) fn cover_accent_enabled(s: &AppSettings) -> bool {
    pref_bool(s, &["appearance", "coverAccent"], true)
}

pub(crate) fn floating_island_enabled(s: &AppSettings) -> bool {
    pref_bool(s, &["appearance", "floatingIsland"], true)
}

pub(crate) fn home_zen_mode(s: &AppSettings) -> bool {
    pref_bool(s, &["appearance", "homeZenMode"], false)
}

pub(crate) fn home_bento_enabled(s: &AppSettings) -> bool {
    pref_bool(s, &["appearance", "homeBento"], true)
}

pub(crate) fn player_visualizer_enabled(s: &AppSettings) -> bool {
    pref_bool(s, &["nowPlaying", "visualizer"], true)
}

pub(crate) fn panel_radius(s: &AppSettings) -> f32 {
    pref_f32(s, &["appearance", "panelRadius"], crate::theme::PANEL_RADIUS).clamp(0.0, 22.0)
}

pub(crate) fn native_theme_path(s: &AppSettings) -> &str {
    pref_str(s, &["appearance", "nativeThemePath"], "")
}

pub(crate) fn search_matches(query: &str) -> Vec<&'static SearchEntry> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    SEARCH_INDEX
        .iter()
        .filter(|e| {
            let ko = |s: &str| crate::i18n::ko(s).is_some_and(|k| k.contains(&q));
            let vi = |s: &str| crate::i18n::vi(s).is_some_and(|v| v.to_lowercase().contains(&q));
            e.title.to_lowercase().contains(&q)
                || e.keywords.to_lowercase().contains(&q)
                || e.cat.label().to_lowercase().contains(&q)
                || ko(e.title)
                || ko(e.cat.label())
                || vi(e.title)
                || vi(e.cat.label())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_finds_settings_across_categories() {
        assert!(search_matches("equalizer").iter().any(|e| e.cat == Category::AudioLab));
        assert!(search_matches("phone").iter().any(|e| e.cat == Category::Devices));
        assert!(search_matches("bloom").iter().any(|e| e.cat == Category::NowPlaying));
        assert!(search_matches("onboarding").iter().any(|e| e.cat == Category::Experimental));
        assert!(search_matches("descriptions").is_empty());
        assert!(search_matches("한글").iter().any(|e| e.cat == Category::NowPlaying));
        assert!(search_matches("tiếng việt").iter().any(|e| e.title == "Language"));
        assert!(search_matches("bộ chỉnh âm").iter().any(|e| e.cat == Category::AudioLab));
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
    fn quick_guide_dismissed_defaults_false_and_persists() {
        let mut s = AppSettings::default();
        assert!(!quick_guide_dismissed(&s));
        set_pref(&mut s, &["guide", "dismissed"], json!(true));
        assert!(quick_guide_dismissed(&s));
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
    fn appearance_theme_prefs_default_and_clamp() {
        let mut s = AppSettings::default();
        assert_eq!(theme_mode(&s), "obsidian");
        assert!(cover_accent_enabled(&s));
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
        assert!(!home_zen_mode(&s));
        assert!(home_bento_enabled(&s));
        assert!(player_visualizer_enabled(&s));
        set_pref(&mut s, &["appearance", "homeZenMode"], json!(true));
        set_pref(&mut s, &["appearance", "homeBento"], json!(false));
        set_pref(&mut s, &["nowPlaying", "visualizer"], json!(false));
        assert!(home_zen_mode(&s));
        assert!(!home_bento_enabled(&s));
        assert!(!player_visualizer_enabled(&s));
    }
}
