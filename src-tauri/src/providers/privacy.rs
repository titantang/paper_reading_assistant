//! Versioned cloud privacy disclosure copy, acknowledgement records, and the
//! pre-request consent gate shared by all translation/AI Provider calls.

use crate::error::AppError;
use crate::providers::types::{ProviderConfig, ProviderKind, ProviderPreset, ProviderRuntime};
use serde::{Deserialize, Serialize};

/// Bump when the disclosure copy changes materially so existing
/// acknowledgements require re-confirmation.
pub const DISCLOSURE_VERSION: &str = "2026-12-19.1";

pub const WHAT_IS_SENT: &str = "发送内容：触发翻译时发送当前页面所选 Text Block 的文本；触发 AI 解释时发送所选文本/区块、必要的相邻上下文、论文元数据（标题、作者、年份）与页码。默认绝不发送整份 PDF。";
pub const WHAT_IS_NEVER_SENT: &str = "不会发送：整份 PDF（除非你在 AI 抽屉中显式选择加入整篇上下文）、API Key、本地文件路径或笔记内容。";
pub const CUSTOM_ENDPOINT_NOTE: &str =
    "自定义 endpoint 的训练与留存政策由该服务运营方决定，请自行确认其条款。";
pub const OPENAI_NOTE: &str =
    "OpenAI：API 数据默认不用于训练模型（除非显式选择加入）；滥用监控日志默认最多保留 30 天，零数据留存（ZDR）/Modified Abuse Monitoring 需申请批准。";
pub const ANTHROPIC_NOTE: &str =
    "Anthropic：未经许可不会用数据训练模型；默认不保留对话内容（Covered Models 按约定保留 30 天）；ZDR 需申请；被标记内容可能保留至多 2 年。";
pub const DEEPSEEK_NOTE: &str =
    "DeepSeek：API 数据的训练/零数据留存（ZDR）姿态不清晰，数据可能用于改进服务，且存储于中国。";
pub const DEEPSEEK_WARNING: &str =
    "高风险警示：DeepSeek 的数据训练与零留存（ZDR）承诺不明确，且数据存储于中国。除非你确认可接受该风险，否则请勿发送敏感或受限制的论文内容。";
pub const OLLAMA_LOCAL_NOTE: &str =
    "本地 Ollama 在本机 127.0.0.1 运行，请求不会离开此设备，因此无需云端隐私披露。建议设置 OLLAMA_NO_CLOUD=1 以禁用其云端功能。";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DisclosureCopy {
    pub version: String,
    pub provider_label: String,
    pub endpoint: String,
    pub what_is_sent: String,
    pub never_sent: String,
    pub training_retention: String,
    pub deepseek_warning: Option<String>,
}

/// A recorded cloud disclosure acknowledgement, keyed by Provider id + Base URL
/// and stamped with the disclosure copy version in force at confirmation time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrivacyAcknowledgement {
    pub provider_id: String,
    pub base_url: String,
    pub disclosure_version: String,
    pub acknowledged_at: String,
}

pub fn is_ollama(config: &ProviderConfig) -> bool {
    config.kind == ProviderKind::Ollama || config.preset == Some(ProviderPreset::Ollama)
}

/// Local Ollama is exempt; every cloud Provider requires disclosure.
pub fn requires_disclosure(config: &ProviderConfig) -> bool {
    !is_ollama(config)
}

pub fn is_deepseek(config: &ProviderConfig) -> bool {
    if config.preset == Some(ProviderPreset::DeepSeek) || config.id.eq_ignore_ascii_case("deepseek")
    {
        return true;
    }
    reqwest::Url::parse(&config.base_url)
        .ok()
        .and_then(|url| url.host_str().map(|h| h.to_ascii_lowercase()))
        .map(|host| host == "deepseek.com" || host.ends_with(".deepseek.com"))
        .unwrap_or(false)
}

pub fn training_retention_note(config: &ProviderConfig) -> &'static str {
    if is_ollama(config) {
        return OLLAMA_LOCAL_NOTE;
    }
    if is_deepseek(config) {
        return DEEPSEEK_NOTE;
    }
    match config.preset {
        Some(ProviderPreset::OpenAi) => OPENAI_NOTE,
        Some(ProviderPreset::Anthropic) => ANTHROPIC_NOTE,
        _ => CUSTOM_ENDPOINT_NOTE,
    }
}

pub fn build_disclosure(config: &ProviderConfig) -> DisclosureCopy {
    DisclosureCopy {
        version: DISCLOSURE_VERSION.to_string(),
        provider_label: config.label.clone(),
        endpoint: config.base_url.clone(),
        what_is_sent: WHAT_IS_SENT.to_string(),
        never_sent: WHAT_IS_NEVER_SENT.to_string(),
        training_retention: training_retention_note(config).to_string(),
        deepseek_warning: if is_deepseek(config) {
            Some(DEEPSEEK_WARNING.to_string())
        } else {
            None
        },
    }
}

fn ack_matches_endpoint(ack: &PrivacyAcknowledgement, config: &ProviderConfig) -> bool {
    ack.provider_id == config.id && ack.base_url == config.base_url
}

pub fn current_acknowledgement<'a>(
    config: &ProviderConfig,
    acks: &'a [PrivacyAcknowledgement],
) -> Option<&'a PrivacyAcknowledgement> {
    acks.iter().find(|ack| {
        ack_matches_endpoint(ack, config) && ack.disclosure_version == DISCLOSURE_VERSION
    })
}

pub fn is_acknowledged(config: &ProviderConfig, acks: &[PrivacyAcknowledgement]) -> bool {
    !requires_disclosure(config) || current_acknowledgement(config, acks).is_some()
}

pub fn acknowledgement_outdated(config: &ProviderConfig, acks: &[PrivacyAcknowledgement]) -> bool {
    requires_disclosure(config)
        && current_acknowledgement(config, acks).is_none()
        && acks.iter().any(|ack| {
            ack_matches_endpoint(ack, config) && ack.disclosure_version != DISCLOSURE_VERSION
        })
}

pub fn acknowledgement_version(
    config: &ProviderConfig,
    acks: &[PrivacyAcknowledgement],
) -> Option<String> {
    current_acknowledgement(config, acks).map(|ack| ack.disclosure_version.clone())
}

/// Gate invoked before any translation/AI request leaves Rust.
///
/// - Ollama must be explicitly opted in, and never needs disclosure.
/// - Cloud Providers require a current disclosure acknowledgement for the exact
///   Provider id + Base URL pair.
pub fn ensure_provider_allowed(runtime: &ProviderRuntime) -> Result<(), AppError> {
    let config = &runtime.config;
    if is_ollama(config) {
        if !config.enabled {
            return Err(
                AppError::validation("本地 Ollama 尚未启用；请在设置中显式开启后再使用")
                    .with_field("enabled")
                    .with_provider(config.id.clone())
                    .with_action("open_settings:providers"),
            );
        }
        return Ok(());
    }
    if !runtime.disclosure_acknowledged {
        return Err(
            AppError::permission("向云端 Provider 发送内容前需要确认隐私披露")
                .with_provider(config.id.clone())
                .with_action("show_privacy_disclosure"),
        );
    }
    Ok(())
}
