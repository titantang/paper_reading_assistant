//! General settings: global target language, explanation language, and custom
//! explanation instructions appended after the fixed base prompt.
//!
//! Values are validated in Rust before persistence; invalid updates are
//! rejected without partially writing other fields.

use crate::error::AppError;
use crate::providers::explanation::EXPLANATION_PROMPT_VERSION;
use crate::settings;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

pub const KEY_GENERAL: &str = "general";
pub const DEFAULT_TARGET_LANGUAGE: &str = "zh-CN";
pub const DEFAULT_EXPLANATION_LANGUAGE: &str = "zh-CN";
pub const MAX_CUSTOM_INSTRUCTIONS_CHARS: usize = 4000;
const MAX_LANGUAGE_TAG_BYTES: usize = 35;

/// Persisted general settings. Missing fields in stored JSON fall back to the
/// defaults so older/partial settings remain readable.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GeneralSettings {
    pub target_language: String,
    pub explanation_language: String,
    pub custom_instructions: String,
    /// Optional explicit opt-in; default off so opening a Paper never spends
    /// tokens (AC-TRN-02).
    pub auto_translate_current_page: bool,
}

impl Default for GeneralSettings {
    fn default() -> Self {
        Self {
            target_language: DEFAULT_TARGET_LANGUAGE.to_string(),
            explanation_language: DEFAULT_EXPLANATION_LANGUAGE.to_string(),
            custom_instructions: String::new(),
            auto_translate_current_page: false,
        }
    }
}

/// General settings returned to the webview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GeneralSettingsSnapshot {
    pub target_language: String,
    pub explanation_language: String,
    pub custom_instructions: String,
    pub auto_translate_current_page: bool,
    pub base_prompt_version: String,
}

/// Partial update input (patch semantics). Omitted fields stay unchanged.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateGeneralSettingsInput {
    #[serde(default)]
    pub target_language: Option<String>,
    #[serde(default)]
    pub explanation_language: Option<String>,
    #[serde(default)]
    pub custom_instructions: Option<String>,
    #[serde(default)]
    pub auto_translate_current_page: Option<bool>,
}

/// Load general settings, applying defaults when none have been saved.
pub fn load(conn: &Connection) -> Result<GeneralSettings, AppError> {
    Ok(settings::get_json::<GeneralSettings>(conn, KEY_GENERAL)?.unwrap_or_default())
}

/// Return the webview-facing general settings snapshot.
pub fn snapshot(conn: &Connection) -> Result<GeneralSettingsSnapshot, AppError> {
    let settings = load(conn)?;
    Ok(GeneralSettingsSnapshot {
        target_language: settings.target_language,
        explanation_language: settings.explanation_language,
        custom_instructions: settings.custom_instructions,
        auto_translate_current_page: settings.auto_translate_current_page,
        base_prompt_version: EXPLANATION_PROMPT_VERSION.to_string(),
    })
}

/// Validate and apply a partial update atomically. All present fields are
/// validated before anything is written.
pub fn update(
    conn: &Connection,
    input: UpdateGeneralSettingsInput,
) -> Result<GeneralSettingsSnapshot, AppError> {
    let mut next = load(conn)?;
    if let Some(target) = input.target_language {
        next.target_language = validate_language_tag(&target, "targetLanguage")?;
    }
    if let Some(explanation) = input.explanation_language {
        next.explanation_language = validate_language_tag(&explanation, "explanationLanguage")?;
    }
    if let Some(custom) = input.custom_instructions {
        next.custom_instructions = validate_custom_instructions(&custom)?;
    }
    if let Some(auto) = input.auto_translate_current_page {
        next.auto_translate_current_page = auto;
    }
    settings::set_json(conn, KEY_GENERAL, &next)?;
    snapshot(conn)
}

/// Validate a BCP-47-like language tag. The UI offers a curated list; Rust
/// rejects malformed or empty tags so future language additions remain safe.
pub fn validate_language_tag(raw: &str, field: &'static str) -> Result<String, AppError> {
    let trimmed = raw.trim();
    let valid_chars = trimmed
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_');
    let starts_alphanumeric = trimmed
        .chars()
        .next()
        .is_some_and(|ch| ch.is_ascii_alphanumeric());
    let ends_alphanumeric = trimmed
        .chars()
        .last()
        .is_some_and(|ch| ch.is_ascii_alphanumeric());
    if trimmed.is_empty()
        || trimmed.len() > MAX_LANGUAGE_TAG_BYTES
        || !valid_chars
        || !starts_alphanumeric
        || !ends_alphanumeric
    {
        return Err(AppError::validation("语言代码无效，请选择受支持的语言").with_field(field));
    }
    Ok(trimmed.to_string())
}

/// Validate custom explanation instructions: bounded length, no control
/// characters other than newline/tab, and empty is allowed (default).
pub fn validate_custom_instructions(raw: &str) -> Result<String, AppError> {
    if raw.chars().count() > MAX_CUSTOM_INSTRUCTIONS_CHARS {
        return Err(AppError::validation(format!(
            "自定义解释指令不能超过 {MAX_CUSTOM_INSTRUCTIONS_CHARS} 个字符"
        ))
        .with_field("customInstructions"));
    }
    if raw
        .chars()
        .any(|ch| ch.is_control() && !matches!(ch, '\n' | '\r' | '\t'))
    {
        return Err(AppError::validation("自定义解释指令包含不支持的控制字符")
            .with_field("customInstructions"));
    }
    Ok(raw.to_string())
}
