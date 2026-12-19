//! On-demand Selection translation.
//!
//! Selection translation reuses the configured Translation Provider route and
//! privacy/opt-in gates, but is strictly transient: it never loads or mutates
//! page Text Blocks, never triggers page translation jobs, and never reads or
//! writes Translation Entries.

use crate::db::Database;
use crate::error::AppError;
use crate::platform::secrets::SecretStore;
use crate::providers::privacy::is_ollama;
use crate::providers::registry::ProviderRegistry;
use crate::providers::service;
use crate::providers::translation::TRANSLATION_PROMPT_VERSION;
use crate::providers::types::{
    ProviderRuntime, TranslationBlock, TranslationRequest,
};
use crate::translation::policy::{
    detect_language, protect_inline_markers, restore_placeholders, ProtectedText,
};
use crate::translation::resolve_target_language_for_paper;
use serde::{Deserialize, Serialize};

const MAX_SELECTION_CHARS: usize = 20_000;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranslateSelectionRequest {
    pub paper_id: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectionTranslationResult {
    pub translated_text: String,
    pub target_language: String,
    pub provider_id: String,
    pub provider_label: String,
    pub model: String,
    pub local: bool,
    pub cloud: bool,
    pub prompt_version: String,
}

/// Blocking preflight: validate the request, resolve the Paper's target
/// language and translation route, and enforce disclosure/opt-in/key gates
/// before any Provider call.
pub struct PreparedSelection {
    target_language: String,
    source_language: String,
    provider_id: String,
    provider_label: String,
    model: String,
    local: bool,
    cloud: bool,
    prompt_version: String,
    runtime: ProviderRuntime,
    protected: ProtectedText,
}

pub fn prepare_selection(
    db: &Database,
    secrets: &dyn SecretStore,
    registry: &ProviderRegistry,
    request: &TranslateSelectionRequest,
) -> Result<PreparedSelection, AppError> {
    if !crate::ids::is_uuid_v7(&request.paper_id) {
        return Err(AppError::validation("paper id 必须是 UUIDv7").with_field("paperId"));
    }
    if request.text.trim().is_empty() {
        return Err(AppError::validation("选区文本不能为空").with_field("text"));
    }
    if request.text.chars().count() > MAX_SELECTION_CHARS {
        return Err(AppError::validation(format!(
            "选区文本不能超过 {MAX_SELECTION_CHARS} 个字符"
        ))
        .with_field("text"));
    }

    db.with_conn(|conn| {
        let effective = resolve_target_language_for_paper(conn, &request.paper_id)?;
        let defaults = service::load_task_defaults(conn)?;
        let Some(default) = defaults.translation else {
            return Err(AppError::validation(
                "尚未配置翻译默认；请在设置中选择 Provider 与模型",
            )
            .with_field("taskDefaults")
            .with_action("open_settings:providers"));
        };
        let runtime =
            service::load_provider_runtime(conn, secrets, &default.provider_id).map_err(|err| {
                if err.kind == crate::error::ErrorKind::NotFound {
                    AppError::not_found("翻译默认 Provider 不存在；请在设置中重新选择")
                        .with_provider(default.provider_id.clone())
                        .with_field("taskDefaults")
                        .with_action("open_settings:providers")
                } else {
                    err
                }
            })?;
        registry.preflight_translation(&runtime)?;
        let local = is_ollama(&runtime.config);
        Ok(PreparedSelection {
            target_language: effective.target_language,
            source_language: detect_language(&request.text).to_string(),
            provider_id: default.provider_id,
            provider_label: runtime.config.label.clone(),
            model: default.model,
            local,
            cloud: !local,
            prompt_version: TRANSLATION_PROMPT_VERSION.to_string(),
            runtime,
            protected: protect_inline_markers(&request.text),
        })
    })
}

fn selection_response_error(
    provider_id: &str,
    reason: &str,
) -> AppError {
    AppError::provider_request(format!(
        "Provider {provider_id} 选区翻译响应校验失败：{reason}"
    ))
    .with_provider(provider_id.to_string())
    .with_retryable(false)
    .with_action("retry")
}

/// Execute a prepared Selection translation once. No cache lookup/write and no
/// automatic Provider switch or replay occurs.
pub async fn execute_selection(
    prepared: PreparedSelection,
    registry: &ProviderRegistry,
) -> Result<SelectionTranslationResult, AppError> {
    let request = TranslationRequest {
        model: prepared.model.clone(),
        target_language: prepared.target_language.clone(),
        source_language: Some(prepared.source_language.clone()),
        context_prefix: None,
        blocks: vec![TranslationBlock {
            block_id: "selection".to_string(),
            text: prepared.protected.protected.clone(),
        }],
    };
    let partial = registry.translate_partial(&prepared.runtime, request).await?;
    if let Some(reason) = partial.structural_error.as_deref() {
        return Err(selection_response_error(&prepared.provider_id, reason));
    }
    if let Some(unknown) = partial.unknown_ids.first() {
        return Err(selection_response_error(
            &prepared.provider_id,
            &format!("响应包含未知 blockId：{unknown}"),
        ));
    }
    if partial.invalid_ids.iter().any(|id| id == "selection") {
        let reason = partial
            .reasons
            .get("selection")
            .map(String::as_str)
            .unwrap_or("选区译文无效");
        return Err(selection_response_error(&prepared.provider_id, reason));
    }
    let Some(raw) = partial.translations.get("selection") else {
        return Err(selection_response_error(
            &prepared.provider_id,
            "响应缺少选区译文",
        ));
    };
    let restored = restore_placeholders(raw, &prepared.protected).map_err(|error| {
        AppError::provider_request(format!(
            "Provider {} 选区翻译占位符令牌校验失败：{error}",
            prepared.provider_id
        ))
        .with_provider(prepared.provider_id.clone())
        .with_retryable(false)
        .with_action("retry")
    })?;
    if restored.trim().is_empty() {
        return Err(selection_response_error(
            &prepared.provider_id,
            "译文为空白",
        ));
    }
    Ok(SelectionTranslationResult {
        translated_text: restored,
        target_language: prepared.target_language,
        provider_id: prepared.provider_id,
        provider_label: prepared.provider_label,
        model: prepared.model,
        local: prepared.local,
        cloud: prepared.cloud,
        prompt_version: prepared.prompt_version,
    })
}

/// Convenience seam used by tests and simple callers.
pub async fn translate_selection(
    db: &Database,
    secrets: &dyn SecretStore,
    registry: &ProviderRegistry,
    request: TranslateSelectionRequest,
) -> Result<SelectionTranslationResult, AppError> {
    let prepared = prepare_selection(db, secrets, registry, &request)?;
    execute_selection(prepared, registry).await
}
