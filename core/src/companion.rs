// AI Companion 3D configuration, custom OpenAI-compatible LLM profiles, trigger engine,
// localized offline line bank, and tool-calling client reusing `crate::mcp::tools`.

use crate::mcp::tools::tool_definitions;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

pub const DEFAULT_LLM_TEMPERATURE: f32 = 0.7;
pub const DEFAULT_PET_SCALE: f32 = 1.0;
pub const DEFAULT_FPS_CAP: u32 = 30;
pub const DEFAULT_PERCH_X_RATIO: f32 = 0.86;
const INTERACTIVE_COOLDOWN_SECS: u64 = 4;
const BALANCED_COOLDOWN_SECS: u64 = 25 * 60;
const TALKATIVE_COOLDOWN_SECS: u64 = 15 * 60;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LlmPreset {
    #[default]
    Ollama,
    LmStudio,
    LlamaCpp,
    OpenRouter,
    Gemini,
    OpenAi,
    Groq,
    DeepSeek,
    Custom,
}

impl LlmPreset {
    pub const ALL: [LlmPreset; 9] = [
        Self::Ollama,
        Self::LmStudio,
        Self::LlamaCpp,
        Self::OpenRouter,
        Self::Gemini,
        Self::OpenAi,
        Self::Groq,
        Self::DeepSeek,
        Self::Custom,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Ollama => "Ollama",
            Self::LmStudio => "LM Studio",
            Self::LlamaCpp => "llama.cpp",
            Self::OpenRouter => "OpenRouter",
            Self::Gemini => "Gemini",
            Self::OpenAi => "OpenAI",
            Self::Groq => "Groq",
            Self::DeepSeek => "DeepSeek",
            Self::Custom => "Custom",
        }
    }

    pub fn default_base_url(self) -> &'static str {
        match self {
            Self::Ollama => "http://127.0.0.1:11434/v1",
            Self::LmStudio => "http://127.0.0.1:1234/v1",
            Self::LlamaCpp => "http://127.0.0.1:8080/v1",
            Self::OpenRouter => "https://openrouter.ai/api/v1",
            Self::Gemini => "https://generativelanguage.googleapis.com/v1beta/openai",
            Self::OpenAi => "https://api.openai.com/v1",
            Self::Groq => "https://api.groq.com/openai/v1",
            Self::DeepSeek => "https://api.deepseek.com/v1",
            Self::Custom => "",
        }
    }

    pub fn default_model(self) -> &'static str {
        match self {
            Self::Ollama => "llama3.2",
            Self::LmStudio => "local-model",
            Self::LlamaCpp => "local-model",
            Self::OpenRouter => "google/gemini-2.5-flash",
            Self::Gemini => "gemini-2.5-flash",
            Self::OpenAi => "gpt-4o-mini",
            Self::Groq => "llama-3.3-70b-versatile",
            Self::DeepSeek => "deepseek-chat",
            Self::Custom => "",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LlmProfile {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub preset: LlmPreset,
    #[serde(default)]
    pub base_url: String,
    #[serde(default)]
    pub api_key: String,
    #[serde(default)]
    pub model: String,
    #[serde(default = "default_temp")]
    pub temperature: f32,
}

fn default_temp() -> f32 {
    DEFAULT_LLM_TEMPERATURE
}

impl LlmProfile {
    pub fn from_preset(id: String, preset: LlmPreset) -> Self {
        Self {
            id,
            name: preset.label().to_string(),
            preset,
            base_url: preset.default_base_url().to_string(),
            api_key: String::new(),
            model: preset.default_model().to_string(),
            temperature: DEFAULT_LLM_TEMPERATURE,
        }
    }

    pub fn normalized_base_url(&self) -> String {
        self.base_url.trim().trim_end_matches('/').to_string()
    }

    pub fn is_configured(&self) -> bool {
        !self.normalized_base_url().is_empty() && !self.model.trim().is_empty()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompanionPersona {
    Playful,
    #[default]
    Warm,
    DryWit,
    Custom,
}

impl CompanionPersona {
    pub const ALL: [CompanionPersona; 4] = [Self::Playful, Self::Warm, Self::DryWit, Self::Custom];

    pub fn label(self) -> &'static str {
        match self {
            Self::Playful => "Playful",
            Self::Warm => "Warm",
            Self::DryWit => "Dry wit",
            Self::Custom => "Custom",
        }
    }

    pub fn system_prompt<'a>(self, custom: &'a str) -> &'a str {
        match self {
            Self::Playful => "You are a lighthearted, lightly teasing music companion sitting inside Natki. Keep replies concise (1-2 short sentences), friendly, calm, and without emoticons.",
            Self::Warm => "You are a warm, calm, attentive music companion inside Natki. Keep replies concise (1-2 short sentences), supportive, and without emoticons.",
            Self::DryWit => "You are a calm music companion with subtle dry wit inside Natki. Keep replies concise (1-2 short sentences), clever yet kind, and without emoticons.",
            Self::Custom => {
                let trimmed = custom.trim();
                if trimmed.is_empty() {
                    "You are a concise, helpful music companion inside Natki. Keep replies short and calm."
                } else {
                    trimmed
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Chattiness {
    ChatOnly,
    #[default]
    Balanced,
    Talkative,
}

impl Chattiness {
    pub const ALL: [Chattiness; 3] = [Self::ChatOnly, Self::Balanced, Self::Talkative];

    pub fn label(self) -> &'static str {
        match self {
            Self::ChatOnly => "Chat only",
            Self::Balanced => "Balanced",
            Self::Talkative => "Talkative",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PetPose {
    #[default]
    Sitting,
    Standing,
    Dancing,
    Sleepy,
}

impl PetPose {
    pub const ALL: [PetPose; 4] = [Self::Sitting, Self::Standing, Self::Dancing, Self::Sleepy];

    pub fn label(self) -> &'static str {
        match self {
            Self::Sitting => "Sitting",
            Self::Standing => "Standing",
            Self::Dancing => "Dancing",
            Self::Sleepy => "Sleepy",
        }
    }
}

fn default_scale() -> f32 {
    DEFAULT_PET_SCALE
}

fn default_fps() -> u32 {
    DEFAULT_FPS_CAP
}

fn default_true() -> bool {
    true
}

fn default_perch_x() -> f32 {
    DEFAULT_PERCH_X_RATIO
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CompanionConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub profiles: Vec<LlmProfile>,
    #[serde(default)]
    pub chat_profile_id: Option<String>,
    #[serde(default)]
    pub reaction_profile_id: Option<String>,
    #[serde(default)]
    pub persona: CompanionPersona,
    #[serde(default)]
    pub custom_prompt: String,
    #[serde(default)]
    pub chattiness: Chattiness,
    #[serde(default)]
    pub model_path: Option<String>,
    #[serde(default = "default_scale")]
    pub pet_scale: f32,
    #[serde(default = "default_fps")]
    pub fps_cap: u32,
    #[serde(default = "default_true")]
    pub audio_reactive: bool,
    #[serde(default = "default_perch_x")]
    pub perch_x_ratio: f32,
    #[serde(default)]
    pub pose: PetPose,
    #[serde(default)]
    pub muted: bool,
}

impl Default for CompanionConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            profiles: Vec::new(),
            chat_profile_id: None,
            reaction_profile_id: None,
            persona: CompanionPersona::Warm,
            custom_prompt: String::new(),
            chattiness: Chattiness::Balanced,
            model_path: None,
            pet_scale: DEFAULT_PET_SCALE,
            fps_cap: DEFAULT_FPS_CAP,
            audio_reactive: true,
            perch_x_ratio: DEFAULT_PERCH_X_RATIO,
            pose: PetPose::Sitting,
            muted: false,
        }
    }
}

impl CompanionConfig {
    pub fn from_prefs(prefs: &Value) -> Self {
        prefs
            .get("companion")
            .and_then(|v| serde_json::from_value::<CompanionConfig>(v.clone()).ok())
            .map(Self::sanitized)
            .unwrap_or_default()
    }

    pub fn to_prefs_value(&self) -> Value {
        serde_json::to_value(self.clone().sanitized()).unwrap_or_else(|_| json!({}))
    }

    pub fn sanitized(mut self) -> Self {
        self.pet_scale = self.pet_scale.clamp(0.6, 1.8);
        self.fps_cap = match self.fps_cap {
            0..=20 => 15,
            21..=45 => 30,
            _ => 60,
        };
        self.perch_x_ratio = self.perch_x_ratio.clamp(0.06, 0.94);
        for p in &mut self.profiles {
            p.temperature = p.temperature.clamp(0.0, 2.0);
        }
        self
    }

    pub fn active_chat_profile(&self) -> Option<&LlmProfile> {
        if let Some(id) = self.chat_profile_id.as_deref() {
            if let Some(p) = self.profiles.iter().find(|p| p.id == id && p.is_configured()) {
                return Some(p);
            }
        }
        self.profiles.iter().find(|p| p.is_configured())
    }

    pub fn active_reaction_profile(&self) -> Option<&LlmProfile> {
        if let Some(id) = self.reaction_profile_id.as_deref() {
            if let Some(p) = self.profiles.iter().find(|p| p.id == id && p.is_configured()) {
                return Some(p);
            }
        }
        self.active_chat_profile()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TriggerEvent {
    AppOpened { hour: u8 },
    TrackStarted { title: String, artist: String, repeat_count: u32, hour: u8 },
    SkipStreak { count: u32 },
    ListeningDuration { minutes: u32 },
    TrackLiked { title: String },
    SleepTimerSet { minutes: u32 },
    HeadPat,
    Poke,
    ManualTest,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TriggerDecision {
    pub offline_line: String,
    pub llm_context: String,
    pub interactive: bool,
}

#[derive(Debug, Default)]
pub struct TriggerEngine {
    last_proactive: Option<Instant>,
    last_interactive: Option<Instant>,
    cursor: usize,
}

impl TriggerEngine {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn reset(&mut self) {
        self.last_proactive = None;
        self.last_interactive = None;
    }

    pub fn evaluate(
        &mut self,
        cfg: &CompanionConfig,
        event: &TriggerEvent,
        lang: &str,
        window_focused: bool,
        now: Instant,
    ) -> Option<TriggerDecision> {
        if !cfg.enabled {
            return None;
        }
        let interactive = matches!(
            event,
            TriggerEvent::HeadPat | TriggerEvent::Poke | TriggerEvent::ManualTest
        );

        if interactive {
            if !matches!(event, TriggerEvent::ManualTest) {
                if let Some(prev) = self.last_interactive {
                    if now.duration_since(prev) < Duration::from_secs(INTERACTIVE_COOLDOWN_SECS) {
                        return None;
                    }
                }
            }
            self.last_interactive = Some(now);
            let line = self.pick_offline_line(cfg.persona, event, lang);
            let ctx = event_context(event);
            return Some(TriggerDecision {
                offline_line: line,
                llm_context: ctx,
                interactive: true,
            });
        }

        if cfg.muted || !window_focused {
            return None;
        }
        let cooldown = match cfg.chattiness {
            Chattiness::ChatOnly => return None,
            Chattiness::Balanced => Duration::from_secs(BALANCED_COOLDOWN_SECS),
            Chattiness::Talkative => Duration::from_secs(TALKATIVE_COOLDOWN_SECS),
        };
        if !event_meets_threshold(event) {
            return None;
        }
        if let Some(prev) = self.last_proactive {
            if now.duration_since(prev) < cooldown {
                return None;
            }
        }
        self.last_proactive = Some(now);
        let line = self.pick_offline_line(cfg.persona, event, lang);
        let ctx = event_context(event);
        Some(TriggerDecision {
            offline_line: line,
            llm_context: ctx,
            interactive: false,
        })
    }

    fn pick_offline_line(&mut self, persona: CompanionPersona, event: &TriggerEvent, lang: &str) -> String {
        let code = lang_code(lang);
        let idx = self.cursor;
        self.cursor = self.cursor.wrapping_add(1);
        let raw = offline_lines(code, persona, event);
        let choice = raw[idx % raw.len()];
        match event {
            TriggerEvent::TrackStarted { title, repeat_count, .. } => choice
                .replace("{title}", title)
                .replace("{count}", &repeat_count.to_string()),
            TriggerEvent::SkipStreak { count } => choice.replace("{count}", &count.to_string()),
            TriggerEvent::ListeningDuration { minutes } => {
                choice.replace("{minutes}", &minutes.to_string())
            }
            TriggerEvent::TrackLiked { title } => choice.replace("{title}", title),
            TriggerEvent::SleepTimerSet { minutes } => {
                choice.replace("{minutes}", &minutes.to_string())
            }
            _ => choice.to_string(),
        }
    }
}

fn event_meets_threshold(event: &TriggerEvent) -> bool {
    match event {
        TriggerEvent::TrackStarted { repeat_count, hour, .. } => *repeat_count >= 3 || *hour < 5,
        TriggerEvent::SkipStreak { count } => *count >= 4,
        TriggerEvent::ListeningDuration { minutes } => *minutes >= 90,
        TriggerEvent::AppOpened { .. }
        | TriggerEvent::TrackLiked { .. }
        | TriggerEvent::SleepTimerSet { .. } => true,
        TriggerEvent::HeadPat | TriggerEvent::Poke | TriggerEvent::ManualTest => true,
    }
}

fn event_context(event: &TriggerEvent) -> String {
    match event {
        TriggerEvent::AppOpened { hour } => format!("The user just opened Natki at hour {hour}:00."),
        TriggerEvent::TrackStarted { title, artist, repeat_count, hour } => format!(
            "Track started: '{title}' by '{artist}'. Played {repeat_count} time(s) this session. Hour {hour}:00."
        ),
        TriggerEvent::SkipStreak { count } => {
            format!("The user skipped {count} tracks in a row.")
        }
        TriggerEvent::ListeningDuration { minutes } => {
            format!("The user has been listening continuously for {minutes} minutes.")
        }
        TriggerEvent::TrackLiked { title } => format!("The user just liked '{title}'."),
        TriggerEvent::SleepTimerSet { minutes } => {
            format!("The user set a sleep timer for {minutes} minutes.")
        }
        TriggerEvent::HeadPat => "The user gently patted the companion's head.".to_string(),
        TriggerEvent::Poke => "The user clicked the companion to say hello.".to_string(),
        TriggerEvent::ManualTest => {
            "The user pressed Test reaction in Companion settings. Greet them briefly.".to_string()
        }
    }
}

fn lang_code(lang: &str) -> &'static str {
    let lower = lang.trim().to_ascii_lowercase();
    if lower.starts_with("vi") {
        "vi"
    } else if lower.starts_with("ko") {
        "ko"
    } else {
        "en"
    }
}

fn offline_lines(code: &str, persona: CompanionPersona, event: &TriggerEvent) -> &'static [&'static str] {
    match (code, event) {
        ("vi", TriggerEvent::HeadPat) => match persona {
            CompanionPersona::Playful => &["Được xoa đầu rồi, nhạc nghe êm hơn hẳn.", "Xoa nhẹ thôi kẻo rối tóc."],
            CompanionPersona::DryWit => &["Đánh giá tích cực. Có thể tiếp tục.", "Không tệ đâu."],
            _ => &["Cảm ơn bạn, dễ chịu thật.", "Đang ngồi nghe cùng bạn đây."],
        },
        ("vi", TriggerEvent::Poke) => match persona {
            CompanionPersona::Playful => &["Sao thế, đổi bài à?", "Mình vẫn đang nghe cùng bạn nè."],
            CompanionPersona::DryWit => &["Có mặt. Cần xếp nhạc thì nhấp đúp mở chat nhé.", "Vẫn ổn, vẫn đang giữ nhịp."],
            _ => &["Mình ở đây. Nhấp đúp để mở khung trò chuyện nhé.", "Cần tìm nhạc gì không?"],
        },
        ("vi", TriggerEvent::ManualTest) => &["Kết nối ổn định. Sẵn sàng nghe nhạc cùng bạn."],
        ("vi", TriggerEvent::AppOpened { hour }) if *hour < 5 => &["Khuya rồi đấy, nghe vài bản nhẹ rồi nghỉ nhé."],
        ("vi", TriggerEvent::AppOpened { hour }) if *hour < 11 => &["Chào buổi sáng. Hôm nay muốn mở mood gì?"],
        ("vi", TriggerEvent::AppOpened { .. }) => &["Chào mừng quay lại với bàn nghe nhạc."],
        ("vi", TriggerEvent::TrackStarted { repeat_count, .. }) if *repeat_count >= 3 => {
            &["Bài {title} lặp lần thứ {count} rồi đấy, đúng gu lắm phải không?"]
        }
        ("vi", TriggerEvent::TrackStarted { .. }) => &["Giờ khuya mà bật {title} là dễ khó ngủ lắm."],
        ("vi", TriggerEvent::SkipStreak { .. }) => &["Bỏ qua {count} bài liên tiếp rồi. Để mình gợi ý lại nhé?"],
        ("vi", TriggerEvent::ListeningDuration { .. }) => &["Nghe liền {minutes} phút rồi, nhớ uống chút nước nhé."],
        ("vi", TriggerEvent::TrackLiked { .. }) => &["Đã ghi nhớ bạn thích {title}."],
        ("vi", TriggerEvent::SleepTimerSet { .. }) => &["Đã hẹn tắt nhạc sau {minutes} phút. Chúc nghỉ ngơi ngon."],

        ("ko", TriggerEvent::HeadPat) => &["편안해졌어요. 계속 같이 들을게요.", "기분 좋네요."],
        ("ko", TriggerEvent::Poke) => &["여기 있어요. 두 번 클릭하면 대화를 열 수 있어요."],
        ("ko", TriggerEvent::ManualTest) => &["잘 작동하고 있어요. 함께 음악 들을 준비됐어요."],
        ("ko", TriggerEvent::AppOpened { hour }) if *hour < 5 => &["늦은 밤이에요. 잔잔한 곡으로 쉬어가세요."],
        ("ko", TriggerEvent::AppOpened { .. }) => &["다시 오셨네요. 오늘은 어떤 음악을 들을까요?"],
        ("ko", TriggerEvent::TrackStarted { repeat_count, .. }) if *repeat_count >= 3 => {
            &["{title} 곡을 {count}번째 반복 중이네요."]
        }
        ("ko", TriggerEvent::TrackStarted { .. }) => &["이 시간에 {title}, 분위기 있네요."],
        ("ko", TriggerEvent::SkipStreak { .. }) => &["{count}곡 연속 건너뛰셨네요. 다른 분위기로 바꿔볼까요?"],
        ("ko", TriggerEvent::ListeningDuration { .. }) => &["{minutes}분째 감상 중이에요. 잠깐 물 한 잔 드세요."],
        ("ko", TriggerEvent::TrackLiked { .. }) => &["{title} 좋아요를 기억했어요."],
        ("ko", TriggerEvent::SleepTimerSet { .. }) => &["{minutes}분 뒤에 음악을 끌게요. 편안히 쉬세요."],

        (_, TriggerEvent::HeadPat) => match persona {
            CompanionPersona::Playful => &["Head pat accepted. The mix sounds better already.", "Careful, you'll mess up my hair."],
            CompanionPersona::DryWit => &["Morale improved slightly. Carry on.", "Acknowledged. Acceptable technique."],
            _ => &["That's nice. I'm right here listening with you.", "Thanks. Settling in for this track."],
        },
        (_, TriggerEvent::Poke) => match persona {
            CompanionPersona::Playful => &["Hey there. Ready for the next track?", "Still vibing right here."],
            CompanionPersona::DryWit => &["Present. Double-click me if you want to chat.", "Standing by."],
            _ => &["I'm here. Double-click to open chat.", "Need help queueing something?"],
        },
        (_, TriggerEvent::ManualTest) => &["Companion is active and ready to listen with you."],
        (_, TriggerEvent::AppOpened { hour }) if *hour < 5 => &["It's late. Keep it mellow and get some rest soon."],
        (_, TriggerEvent::AppOpened { hour }) if *hour < 11 => &["Good morning. What mood are we starting with today?"],
        (_, TriggerEvent::AppOpened { .. }) => &["Welcome back to your music desk."],
        (_, TriggerEvent::TrackStarted { repeat_count, .. }) if *repeat_count >= 3 => {
            &["{title} is on repeat #{count}. Definitely a favorite today."]
        }
        (_, TriggerEvent::TrackStarted { .. }) => &["Late-night spin of {title}. Good choice."],
        (_, TriggerEvent::SkipStreak { .. }) => &["{count} skips in a row. Want me to search a different mood?"],
        (_, TriggerEvent::ListeningDuration { .. }) => &["You've been listening for {minutes} minutes. Remember to grab some water."],
        (_, TriggerEvent::TrackLiked { .. }) => &["Noted that you liked {title}."],
        (_, TriggerEvent::SleepTimerSet { .. }) => &["Sleep timer set for {minutes} minutes. Rest well."],
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChatRole {
    System,
    User,
    Assistant,
    Tool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolCallRequest {
    pub id: String,
    pub name: String,
    pub arguments: Value,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: ChatRole,
    pub content: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tool_chips: Vec<String>,
}

impl ChatMessage {
    pub fn user(content: impl Into<String>) -> Self {
        Self { role: ChatRole::User, content: content.into(), tool_chips: Vec::new() }
    }

    pub fn assistant(content: impl Into<String>) -> Self {
        Self { role: ChatRole::Assistant, content: content.into(), tool_chips: Vec::new() }
    }

    pub fn assistant_with_chips(content: impl Into<String>, tool_chips: Vec<String>) -> Self {
        Self { role: ChatRole::Assistant, content: content.into(), tool_chips }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChatReply {
    pub text: Option<String>,
    pub tool_calls: Vec<ToolCallRequest>,
}

/// Converts Natki's MCP tool definitions into OpenAI function-calling JSON schemas.
pub fn openai_tool_schemas() -> Vec<Value> {
    tool_definitions()
        .into_iter()
        .map(|def| {
            json!({
                "type": "function",
                "function": {
                    "name": def.name,
                    "description": def.description,
                    "parameters": def.input,
                }
            })
        })
        .collect()
}

/// Destructive tools always require explicit user confirmation before executing.
pub fn is_destructive_tool(name: &str) -> bool {
    if matches!(name, "queue_clear" | "queue_remove") {
        return true;
    }
    tool_definitions()
        .into_iter()
        .find(|def| def.name == name)
        .is_some_and(|def| def.annotations.destructive)
}

fn auth_request(builder: reqwest::RequestBuilder, profile: &LlmProfile) -> reqwest::RequestBuilder {
    let key = profile.api_key.trim();
    if key.is_empty() {
        builder
    } else {
        builder.bearer_auth(key)
    }
}

pub fn build_llm_client() -> Result<Client, String> {
    Client::builder()
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(35))
        .build()
        .map_err(|e| format!("Failed to build HTTP client: {e}"))
}

pub async fn fetch_models(client: &Client, profile: &LlmProfile) -> Result<Vec<String>, String> {
    let base = profile.normalized_base_url();
    if base.is_empty() {
        return Err("Enter a Base URL first.".to_string());
    }
    let url = format!("{base}/models");
    let resp = auth_request(client.get(&url), profile)
        .send()
        .await
        .map_err(|e| format!("Could not reach endpoint: {e}"))?;
    let status = resp.status();
    if !status.is_success() {
        return Err(format!("Endpoint returned HTTP {}.", status.as_u16()));
    }
    let body: Value = resp
        .json()
        .await
        .map_err(|e| format!("Invalid model list JSON: {e}"))?;
    let mut models: Vec<String> = body
        .get("data")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| item.get("id").and_then(Value::as_str))
        .map(str::to_string)
        .collect();
    models.sort();
    models.dedup();
    if models.is_empty() {
        return Err("No models returned by this endpoint.".to_string());
    }
    Ok(models)
}

pub async fn test_profile(client: &Client, profile: &LlmProfile) -> Result<String, String> {
    let base = profile.normalized_base_url();
    if base.is_empty() {
        return Err("Enter a Base URL first.".to_string());
    }
    let model = profile.model.trim();
    if model.is_empty() {
        return Err("Enter a model name first.".to_string());
    }
    let url = format!("{base}/chat/completions");
    let payload = json!({
        "model": model,
        "messages": [{"role": "user", "content": "Reply with one short word: ready."}],
        "max_tokens": 16,
        "temperature": 0.0,
    });
    let resp = auth_request(client.post(&url), profile)
        .json(&payload)
        .send()
        .await
        .map_err(|e| format!("Connection failed: {e}"))?;
    let status = resp.status();
    if !status.is_success() {
        let text = resp.text().await.unwrap_or_default();
        let snippet: String = text.chars().take(120).collect();
        return Err(if snippet.is_empty() {
            format!("HTTP {}.", status.as_u16())
        } else {
            format!("HTTP {}: {snippet}", status.as_u16())
        });
    }
    let body: Value = resp
        .json()
        .await
        .map_err(|e| format!("Invalid completion JSON: {e}"))?;
    let reply = extract_reply_text(&body).unwrap_or_else(|| "Connected".to_string());
    Ok(reply)
}

pub async fn generate_reaction(
    client: &Client,
    profile: &LlmProfile,
    cfg: &CompanionConfig,
    lang: &str,
    context: &str,
) -> Result<String, String> {
    let base = profile.normalized_base_url();
    let model = profile.model.trim();
    if base.is_empty() || model.is_empty() {
        return Err("Model profile is incomplete.".to_string());
    }
    let lang_hint = match lang_code(lang) {
        "vi" => "Reply in Vietnamese.",
        "ko" => "Reply in Korean.",
        _ => "Reply in English.",
    };
    let system = format!(
        "{} {lang_hint} Return only one concise spoken line (max 140 characters). No emoticons, no quotes.",
        cfg.persona.system_prompt(&cfg.custom_prompt)
    );
    let url = format!("{base}/chat/completions");
    let payload = json!({
        "model": model,
        "messages": [
            {"role": "system", "content": system},
            {"role": "user", "content": context},
        ],
        "temperature": cfg.active_reaction_profile().map_or(profile.temperature, |p| p.temperature),
        "max_tokens": 96,
    });
    let resp = auth_request(client.post(&url), profile)
        .json(&payload)
        .send()
        .await
        .map_err(|e| format!("Reaction request failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Reaction HTTP {}.", resp.status().as_u16()));
    }
    let body: Value = resp
        .json()
        .await
        .map_err(|e| format!("Invalid reaction JSON: {e}"))?;
    let line = extract_reply_text(&body)
        .ok_or_else(|| "Empty reaction response.".to_string())?;
    Ok(line.trim_matches('"').to_string())
}

pub async fn chat_completion(
    client: &Client,
    profile: &LlmProfile,
    cfg: &CompanionConfig,
    lang: &str,
    history: &[ChatMessage],
    now_playing_context: &str,
) -> Result<ChatReply, String> {
    let base = profile.normalized_base_url();
    let model = profile.model.trim();
    if base.is_empty() || model.is_empty() {
        return Err("Configure a model profile in Settings -> Companion first.".to_string());
    }
    let lang_hint = match lang_code(lang) {
        "vi" => "Reply in Vietnamese.",
        "ko" => "Reply in Korean.",
        _ => "Reply in English.",
    };
    let system = format!(
        "{} {lang_hint} You can control Natki music playback using the provided tools when asked. Keep replies concise and calm. Current playback context: {now_playing_context}",
        cfg.persona.system_prompt(&cfg.custom_prompt)
    );
    let mut messages = Vec::with_capacity(history.len() + 1);
    messages.push(json!({"role": "system", "content": system}));
    for msg in history.iter().rev().take(16).collect::<Vec<_>>().into_iter().rev() {
        let role = match msg.role {
            ChatRole::System => "system",
            ChatRole::User => "user",
            ChatRole::Assistant => "assistant",
            ChatRole::Tool => "tool",
        };
        if !msg.content.trim().is_empty() {
            messages.push(json!({"role": role, "content": msg.content}));
        }
    }
    let url = format!("{base}/chat/completions");
    let payload = json!({
        "model": model,
        "messages": messages,
        "tools": openai_tool_schemas(),
        "tool_choice": "auto",
        "temperature": profile.temperature,
        "max_tokens": 384,
    });
    let resp = auth_request(client.post(&url), profile)
        .json(&payload)
        .send()
        .await
        .map_err(|e| format!("Chat request failed: {e}"))?;
    let status = resp.status();
    if !status.is_success() {
        let body_text = resp.text().await.unwrap_or_default();
        let snippet: String = body_text.chars().take(140).collect();
        return Err(if snippet.is_empty() {
            format!("Chat HTTP {}.", status.as_u16())
        } else {
            format!("Chat HTTP {}: {snippet}", status.as_u16())
        });
    }
    let body: Value = resp
        .json()
        .await
        .map_err(|e| format!("Invalid chat JSON: {e}"))?;
    Ok(parse_chat_reply(&body))
}

fn extract_reply_text(body: &Value) -> Option<String> {
    body.pointer("/choices/0/message/content")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn parse_chat_reply(body: &Value) -> ChatReply {
    let text = extract_reply_text(body);
    let mut tool_calls = Vec::new();
    if let Some(arr) = body.pointer("/choices/0/message/tool_calls").and_then(Value::as_array) {
        for (idx, item) in arr.iter().enumerate() {
            let Some(name) = item.pointer("/function/name").and_then(Value::as_str) else {
                continue;
            };
            let id = item
                .get("id")
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| format!("call_{idx}"));
            let arguments = match item.pointer("/function/arguments") {
                Some(Value::String(raw)) => serde_json::from_str::<Value>(raw).unwrap_or_else(|_| json!({})),
                Some(val) => val.clone(),
                None => json!({}),
            };
            tool_calls.push(ToolCallRequest {
                id,
                name: name.to_string(),
                arguments,
            });
        }
    }
    ChatReply { text, tool_calls }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_is_disabled_and_roundtrips_prefs() {
        let def = CompanionConfig::default();
        assert!(!def.enabled);
        let mut cfg = def.clone();
        cfg.enabled = true;
        cfg.fps_cap = 45;
        cfg.pet_scale = 2.5;
        cfg.perch_x_ratio = -1.0;
        cfg.profiles.push(LlmProfile::from_preset("p1".into(), LlmPreset::Ollama));
        cfg.chat_profile_id = Some("p1".into());
        let prefs = json!({ "companion": cfg.to_prefs_value() });
        let loaded = CompanionConfig::from_prefs(&prefs);
        assert!(loaded.enabled);
        assert_eq!(loaded.fps_cap, 30);
        assert!((loaded.pet_scale - 1.8).abs() < 1e-4);
        assert!((loaded.perch_x_ratio - 0.06).abs() < 1e-4);
        assert_eq!(loaded.active_chat_profile().map(|p| p.id.as_str()), Some("p1"));
    }

    #[test]
    fn trigger_engine_enforces_disabled_chat_only_thresholds_and_cooldowns() {
        let mut engine = TriggerEngine::new();
        let t0 = Instant::now();
        let mut cfg = CompanionConfig::default();
        let repeat_ev = TriggerEvent::TrackStarted {
            title: "Night Song".into(),
            artist: "Artist".into(),
            repeat_count: 3,
            hour: 14,
        };

        assert!(engine.evaluate(&cfg, &repeat_ev, "en", true, t0).is_none());

        cfg.enabled = true;
        cfg.chattiness = Chattiness::ChatOnly;
        assert!(engine.evaluate(&cfg, &repeat_ev, "en", true, t0).is_none());

        cfg.chattiness = Chattiness::Balanced;
        let low_repeat = TriggerEvent::TrackStarted {
            title: "Night Song".into(),
            artist: "Artist".into(),
            repeat_count: 1,
            hour: 14,
        };
        assert!(engine.evaluate(&cfg, &low_repeat, "en", true, t0).is_none());

        let first = engine.evaluate(&cfg, &repeat_ev, "vi", true, t0);
        assert!(first.is_some());
        assert!(first.unwrap().offline_line.contains("Night Song"));

        // blocked inside balanced cooldown
        assert!(engine
            .evaluate(&cfg, &TriggerEvent::SkipStreak { count: 4 }, "vi", true, t0 + Duration::from_secs(60))
            .is_none());
        // allowed after cooldown
        assert!(engine
            .evaluate(
                &cfg,
                &TriggerEvent::SkipStreak { count: 4 },
                "vi",
                true,
                t0 + Duration::from_secs(BALANCED_COOLDOWN_SECS + 1)
            )
            .is_some());

        // interactive head-pat ignores proactive cooldown and has short 4s cooldown
        assert!(engine.evaluate(&cfg, &TriggerEvent::HeadPat, "en", true, t0).is_some());
        assert!(engine
            .evaluate(&cfg, &TriggerEvent::HeadPat, "en", true, t0 + Duration::from_secs(1))
            .is_none());
        assert!(engine
            .evaluate(&cfg, &TriggerEvent::HeadPat, "en", true, t0 + Duration::from_secs(5))
            .is_some());
    }

    #[test]
    fn tool_schemas_and_destructive_guard_work() {
        let schemas = openai_tool_schemas();
        assert!(!schemas.is_empty());
        assert!(is_destructive_tool("queue_clear"));
        assert!(is_destructive_tool("queue_remove"));
        assert!(!is_destructive_tool("now_playing"));
        assert!(!is_destructive_tool("playback"));
    }

    #[test]
    fn parses_chat_reply_with_tool_calls() {
        let raw = json!({
            "choices": [{
                "message": {
                    "content": "Checking playback.",
                    "tool_calls": [{
                        "id": "tc_1",
                        "function": {
                            "name": "set_volume",
                            "arguments": "{\"volume\": 40}"
                        }
                    }]
                }
            }]
        });
        let reply = parse_chat_reply(&raw);
        assert_eq!(reply.text.as_deref(), Some("Checking playback."));
        assert_eq!(reply.tool_calls.len(), 1);
        assert_eq!(reply.tool_calls[0].name, "set_volume");
        assert_eq!(reply.tool_calls[0].arguments["volume"], 40);
    }
}
