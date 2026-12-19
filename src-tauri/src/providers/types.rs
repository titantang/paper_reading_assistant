//! Provider domain types, capability descriptors, and request/response models.

use crate::platform::secrets::SecretString;
use serde::{Deserialize, Serialize};

/// Wire adapter kind persisted in settings (`openai_compatible|anthropic|ollama`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProviderKind {
    #[serde(rename = "openai_compatible")]
    OpenAiCompatible,
    Anthropic,
    Ollama,
}

impl ProviderKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            ProviderKind::OpenAiCompatible => "openai_compatible",
            ProviderKind::Anthropic => "anthropic",
            ProviderKind::Ollama => "ollama",
        }
    }

    pub fn is_local(self) -> bool {
        matches!(self, ProviderKind::Ollama)
    }
}

/// Preset cards shipped with the app. Custom OpenAI-compatible providers use
/// `preset: None`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProviderPreset {
    #[serde(rename = "openai")]
    OpenAi,
    #[serde(rename = "anthropic")]
    Anthropic,
    #[serde(rename = "deepseek")]
    DeepSeek,
    #[serde(rename = "ollama")]
    Ollama,
}

impl ProviderPreset {
    pub const ALL: [ProviderPreset; 4] = [
        ProviderPreset::OpenAi,
        ProviderPreset::Anthropic,
        ProviderPreset::DeepSeek,
        ProviderPreset::Ollama,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            ProviderPreset::OpenAi => "openai",
            ProviderPreset::Anthropic => "anthropic",
            ProviderPreset::DeepSeek => "deepseek",
            ProviderPreset::Ollama => "ollama",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|preset| preset.id() == id)
    }

    pub const fn default_label(self) -> &'static str {
        match self {
            ProviderPreset::OpenAi => "OpenAI",
            ProviderPreset::Anthropic => "Anthropic",
            ProviderPreset::DeepSeek => "DeepSeek",
            ProviderPreset::Ollama => "Ollama（本地）",
        }
    }

    pub const fn kind(self) -> ProviderKind {
        match self {
            ProviderPreset::OpenAi | ProviderPreset::DeepSeek => ProviderKind::OpenAiCompatible,
            ProviderPreset::Anthropic => ProviderKind::Anthropic,
            ProviderPreset::Ollama => ProviderKind::Ollama,
        }
    }

    pub const fn default_base_url(self) -> &'static str {
        match self {
            ProviderPreset::OpenAi => "https://api.openai.com/v1",
            ProviderPreset::Anthropic => "https://api.anthropic.com",
            ProviderPreset::DeepSeek => "https://api.deepseek.com/v1",
            ProviderPreset::Ollama => "http://127.0.0.1:11434",
        }
    }

    pub const fn requires_api_key(self) -> bool {
        !matches!(self, ProviderPreset::Ollama)
    }

    pub const fn is_cloud(self) -> bool {
        !matches!(self, ProviderPreset::Ollama)
    }
}

/// Non-secret Provider configuration persisted in SQLite `settings`.
///
/// The API key hint is display-only (e.g. `…abcd`); the secret itself lives in
/// the OS Keychain under [`crate::platform::secrets::provider_account`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderConfig {
    pub id: String,
    #[serde(default)]
    pub preset: Option<ProviderPreset>,
    pub kind: ProviderKind,
    pub label: String,
    pub base_url: String,
    #[serde(default)]
    pub models: Vec<String>,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub api_key_hint: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

impl ProviderConfig {
    /// Default card configuration for a preset (not persisted until saved).
    pub fn preset_default(preset: ProviderPreset) -> Self {
        Self {
            id: preset.id().to_string(),
            preset: Some(preset),
            kind: preset.kind(),
            label: preset.default_label().to_string(),
            base_url: preset.default_base_url().to_string(),
            models: Vec::new(),
            enabled: preset.is_cloud(),
            api_key_hint: None,
            created_at: String::new(),
            updated_at: String::new(),
        }
    }

    pub fn is_preset(&self) -> bool {
        self.preset.is_some()
    }
}

/// Input DTO for saving non-secret Provider configuration.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderConfigInput {
    pub id: Option<String>,
    pub preset: Option<ProviderPreset>,
    pub kind: ProviderKind,
    pub label: String,
    pub base_url: String,
    pub enabled: Option<bool>,
}

/// Input DTO for the write-only key save command. Deliberately does not
/// implement `Debug`.
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderSaveKeyInput {
    pub config: ProviderConfigInput,
    pub api_key: String,
}

/// Input DTO for connection testing a saved or unsaved draft Provider.
/// Deliberately does not implement `Debug`.
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderTestInput {
    pub provider_id: Option<String>,
    pub preset: Option<ProviderPreset>,
    pub kind: ProviderKind,
    pub base_url: String,
    pub api_key: Option<String>,
}

/// Input DTO for deleting a Provider.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderDeleteInput {
    pub provider_id: String,
    pub clear_defaults: bool,
}

/// Task slots that can each have an independent Provider/model default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskSlot {
    Translation,
    Explanation,
}

impl TaskSlot {
    pub const fn as_str(self) -> &'static str {
        match self {
            TaskSlot::Translation => "translation",
            TaskSlot::Explanation => "explanation",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskDefault {
    pub provider_id: String,
    pub model: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskDefaults {
    #[serde(default)]
    pub translation: Option<TaskDefault>,
    #[serde(default)]
    pub explanation: Option<TaskDefault>,
}

impl TaskDefaults {
    pub fn slot(&self, slot: TaskSlot) -> Option<&TaskDefault> {
        match slot {
            TaskSlot::Translation => self.translation.as_ref(),
            TaskSlot::Explanation => self.explanation.as_ref(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetTaskDefaultInput {
    pub task: TaskSlot,
    pub default: Option<TaskDefault>,
}

/// Capability descriptor controlling structured output, limits, and privacy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Capabilities {
    pub local: bool,
    pub cloud: bool,
    pub streaming: bool,
    pub json_schema: bool,
    pub json_object: bool,
    pub prompt_cache: bool,
    pub reasoning_toggle: bool,
    pub context_window: u32,
    pub max_output_tokens: u32,
}

/// Derive a capability descriptor from Provider kind/preset.
pub fn capabilities_for(config: &ProviderConfig) -> Capabilities {
    match (config.kind, config.preset) {
        (ProviderKind::Ollama, _) => Capabilities {
            local: true,
            cloud: false,
            streaming: true,
            json_schema: true,
            json_object: true,
            prompt_cache: true,
            reasoning_toggle: true,
            context_window: 8_192,
            max_output_tokens: 4_096,
        },
        (ProviderKind::Anthropic, _) => Capabilities {
            local: false,
            cloud: true,
            streaming: true,
            json_schema: true,
            json_object: false,
            prompt_cache: true,
            reasoning_toggle: true,
            context_window: 1_000_000,
            max_output_tokens: 128_000,
        },
        (ProviderKind::OpenAiCompatible, Some(ProviderPreset::DeepSeek)) => Capabilities {
            local: false,
            cloud: true,
            streaming: true,
            json_schema: false,
            json_object: true,
            prompt_cache: true,
            reasoning_toggle: true,
            context_window: 1_000_000,
            max_output_tokens: 384_000,
        },
        (ProviderKind::OpenAiCompatible, Some(ProviderPreset::OpenAi)) => Capabilities {
            local: false,
            cloud: true,
            streaming: true,
            json_schema: true,
            json_object: true,
            prompt_cache: true,
            reasoning_toggle: true,
            context_window: 1_050_000,
            max_output_tokens: 128_000,
        },
        (ProviderKind::OpenAiCompatible, _) => Capabilities {
            local: false,
            cloud: true,
            streaming: true,
            json_schema: true,
            json_object: true,
            prompt_cache: true,
            reasoning_toggle: true,
            context_window: 128_000,
            max_output_tokens: 8_192,
        },
    }
}

/// Runtime Provider context: non-secret config + resolved secret + privacy ack.
#[derive(Clone)]
pub struct ProviderRuntime {
    pub config: ProviderConfig,
    pub api_key: Option<SecretString>,
    pub disclosure_acknowledged: bool,
}

impl std::fmt::Debug for ProviderRuntime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProviderRuntime")
            .field("config", &self.config)
            .field("api_key", &self.api_key)
            .field("disclosure_acknowledged", &self.disclosure_acknowledged)
            .finish()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChatRole {
    System,
    User,
    Assistant,
}

impl ChatRole {
    pub const fn as_str(self) -> &'static str {
        match self {
            ChatRole::System => "system",
            ChatRole::User => "user",
            ChatRole::Assistant => "assistant",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatMessage {
    pub role: ChatRole,
    pub content: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ResponseFormat {
    Text,
    JsonObject,
    JsonSchema {
        name: String,
        schema: serde_json::Value,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChatRequest {
    pub model: String,
    pub messages: Vec<ChatMessage>,
    pub temperature: Option<f64>,
    pub max_output_tokens: Option<u32>,
    pub response_format: ResponseFormat,
    /// `Some(false)` explicitly disables provider thinking (used for translation).
    pub reasoning_enabled: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TokenUsage {
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatResponse {
    pub text: String,
    pub usage: TokenUsage,
    pub finish_reason: Option<String>,
    pub model: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamOutcome {
    pub text: String,
    pub usage: TokenUsage,
    pub finish_reason: Option<String>,
    pub model: Option<String>,
}

/// Finish reasons that indicate a fully completed answer. Anything else
/// (`length`, `max_tokens`, `content_filter`, `refusal`, ...) must be treated
/// as truncated/incomplete and cannot be saved as an AI Excerpt.
pub fn finish_reason_is_complete(finish_reason: Option<&str>) -> bool {
    match finish_reason {
        None => true,
        Some(reason) => matches!(
            reason.trim().to_ascii_lowercase().as_str(),
            "stop" | "end_turn" | "stop_sequence"
        ),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranslationBlock {
    pub block_id: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranslationRequest {
    pub model: String,
    pub target_language: String,
    pub source_language: Option<String>,
    pub context_prefix: Option<String>,
    pub blocks: Vec<TranslationBlock>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranslationResult {
    pub translations: std::collections::BTreeMap<String, String>,
    pub usage: TokenUsage,
}

/// Result of a minimal, paper-free connection test.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TestConnectionResult {
    pub ok: bool,
    pub models: Vec<String>,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OllamaStatus {
    Running,
    NotDetected,
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OllamaProbeResult {
    pub status: OllamaStatus,
    pub models: Vec<String>,
}
