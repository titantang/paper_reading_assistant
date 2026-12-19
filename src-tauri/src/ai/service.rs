//! AI Thread/message persistence, anchored request preparation, streaming
//! execution, stop/regenerate, and thread model switching.

use crate::ai::context::{
    assemble_context_with_options, compute_anchor_key, find_block, load_cached_pages,
    validate_question, AiAnchorInput, AiAnchorKind, AiAnchorSnapshot, AiContextMetadata,
    AiContextOptions, AiPayloadPreview, HistoryTurn, PaperMetadata, MAX_ANCHOR_QUOTE_CHARS,
};
use crate::db::Database;
use crate::error::{AppError, ErrorKind};
use crate::ids::{is_uuid_v7, validate_paper_id};
use crate::jobs::JobRegistry;
use crate::platform::paths::AppPaths;
use crate::platform::secrets::SecretStore;
use crate::providers::explanation::build_explanation_prompt;
use crate::providers::privacy::is_ollama;
use crate::providers::registry::ProviderRegistry;
use crate::providers::service::{self, ProviderSummary};
use crate::providers::types::{
    finish_reason_is_complete, ChatRequest, ProviderConfig, ProviderRuntime, StreamOutcome,
    TokenUsage,
};
use crate::settings::general;
use crate::translation::batch::estimate_tokens;
use async_trait::async_trait;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};
use tokio_util::sync::CancellationToken;

pub const DEFAULT_QUESTION: &str = "请解释这段内容。";
const MAX_THREAD_QUESTION_PREVIEW_CHARS: usize = 160;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiTokenUsage {
    #[serde(default)]
    pub input_tokens: Option<u64>,
    #[serde(default)]
    pub output_tokens: Option<u64>,
    #[serde(default)]
    pub estimated: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiMessageView {
    pub id: String,
    pub thread_id: String,
    pub sequence_no: i64,
    pub role: String,
    pub content_markdown: String,
    pub status: String,
    pub in_reply_to_id: Option<String>,
    pub provider_id: Option<String>,
    pub model_id: Option<String>,
    pub prompt_version: Option<String>,
    pub context_metadata: Option<AiContextMetadata>,
    pub token_usage: Option<AiTokenUsage>,
    pub error: Option<AppError>,
    pub created_at: String,
    pub updated_at: String,
}

/// Route/model summary for one thread (or the explanation default).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiThreadRoute {
    pub configured: bool,
    pub provider_id: Option<String>,
    pub provider_label: Option<String>,
    pub model: Option<String>,
    pub local: bool,
    pub cloud: bool,
    pub deepseek_risk: bool,
    pub prompt_version: String,
    pub message: Option<String>,
    pub action: Option<String>,
    pub provider: Option<ProviderSummary>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiThreadDetail {
    pub id: String,
    pub paper_id: String,
    pub anchor: AiAnchorSnapshot,
    pub route: AiThreadRoute,
    pub provider_id: Option<String>,
    pub model_id: Option<String>,
    pub messages: Vec<AiMessageView>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiThreadSummary {
    pub id: String,
    pub paper_id: String,
    pub anchor: AiAnchorSnapshot,
    pub provider_id: Option<String>,
    pub model_id: Option<String>,
    pub message_count: usize,
    pub last_question_preview: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiAnchorThreads {
    pub paper_id: String,
    pub anchor: AiAnchorSnapshot,
    pub threads: Vec<AiThreadSummary>,
    pub latest: Option<AiThreadDetail>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiRouteInfo {
    pub configured: bool,
    pub provider_id: Option<String>,
    pub provider_label: Option<String>,
    pub model: Option<String>,
    pub local: bool,
    pub cloud: bool,
    pub deepseek_risk: bool,
    pub prompt_version: String,
    pub message: Option<String>,
    pub action: Option<String>,
    pub provider: Option<ProviderSummary>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiAskRequest {
    pub paper_id: String,
    #[serde(default)]
    pub thread_id: Option<String>,
    #[serde(default)]
    pub anchor: Option<AiAnchorInput>,
    #[serde(default)]
    pub question: String,
    /// Optional model override used only when creating a brand new thread.
    #[serde(default)]
    pub provider_id: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
}

/// IPC request envelope for `ai_ask`, adding explicit optional context
/// options without changing the persisted `AiAskRequest` shape.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiAskCommandRequest {
    pub paper_id: String,
    #[serde(default)]
    pub thread_id: Option<String>,
    #[serde(default)]
    pub anchor: Option<AiAnchorInput>,
    #[serde(default)]
    pub question: String,
    #[serde(default)]
    pub provider_id: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub context_options: AiContextOptions,
    #[serde(default)]
    pub current_page_index: Option<i64>,
}

impl AiAskCommandRequest {
    pub fn into_request_and_options(self) -> (AiAskRequest, AiContextOptions, Option<i64>) {
        (
            AiAskRequest {
                paper_id: self.paper_id,
                thread_id: self.thread_id,
                anchor: self.anchor,
                question: self.question,
                provider_id: self.provider_id,
                model: self.model,
            },
            self.context_options,
            self.current_page_index,
        )
    }
}

/// Read-only preview request for the drawer's pre-send "发送的内容" panel.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiPreviewRequest {
    pub paper_id: String,
    #[serde(default)]
    pub thread_id: Option<String>,
    #[serde(default)]
    pub anchor: Option<AiAnchorInput>,
    #[serde(default)]
    pub question: String,
    #[serde(default)]
    pub context_options: AiContextOptions,
    #[serde(default)]
    pub current_page_index: Option<i64>,
    #[serde(default)]
    pub provider_id: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiCreateThreadRequest {
    pub paper_id: String,
    pub anchor: AiAnchorInput,
    #[serde(default)]
    pub provider_id: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiRegenerateRequest {
    pub paper_id: String,
    pub assistant_message_id: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiSetThreadModelRequest {
    pub thread_id: String,
    pub provider_id: String,
    pub model: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum AiEvent {
    Started {
        job_id: String,
        thread: Box<AiThreadDetail>,
        user_message_id: String,
        assistant_message_id: String,
        preview: Box<AiPayloadPreview>,
    },
    Delta {
        assistant_message_id: String,
        delta: String,
    },
    Finished {
        thread: Box<AiThreadDetail>,
        assistant_message: Box<AiMessageView>,
        cancelled: bool,
        error: Option<AppError>,
    },
}

pub type AiEventSink = Arc<dyn Fn(AiEvent) + Send + Sync>;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiRunResult {
    pub thread: AiThreadDetail,
    pub assistant_message: AiMessageView,
    pub cancelled: bool,
    pub error: Option<AppError>,
    pub preview: AiPayloadPreview,
}

/// Streaming execution seam. Production uses [`RegistryAiExecutor`]; tests
/// inject deterministic executors so retry/cancel/error behavior can be
/// verified at the AI workflow boundary without network.
#[async_trait]
pub trait AiStreamExecutor: Send + Sync {
    async fn stream_chat(
        &self,
        request: ChatRequest,
        on_delta: &mut (dyn FnMut(String) + Send),
        cancel: CancellationToken,
    ) -> Result<StreamOutcome, AppError>;
}

pub struct RegistryAiExecutor {
    pub registry: Arc<ProviderRegistry>,
    pub runtime: ProviderRuntime,
}

#[async_trait]
impl AiStreamExecutor for RegistryAiExecutor {
    async fn stream_chat(
        &self,
        request: ChatRequest,
        on_delta: &mut (dyn FnMut(String) + Send),
        cancel: CancellationToken,
    ) -> Result<StreamOutcome, AppError> {
        self.registry
            .stream_chat(&self.runtime, request, on_delta, cancel)
            .await
    }
}

#[derive(Debug, Clone)]
pub struct PreparedAiRun {
    pub thread_id: String,
    pub paper_id: String,
    pub user_message_id: String,
    pub assistant_message_id: String,
    pub provider_id: String,
    pub provider_label: String,
    pub model: String,
    pub prompt_version: String,
    pub estimated_input_tokens: u64,
    pub runtime: ProviderRuntime,
    pub chat_request: ChatRequest,
    pub preview: AiPayloadPreview,
    /// Database storage generation captured before preparing the run; stale
    /// runs from before a backup restore must not finalize into the new DB.
    pub db_generation: u64,
}

fn validate_thread_id(thread_id: &str) -> Result<(), AppError> {
    if !is_uuid_v7(thread_id) {
        return Err(AppError::validation("thread id 必须是 UUIDv7").with_field("threadId"));
    }
    Ok(())
}

fn validate_message_id(message_id: &str) -> Result<(), AppError> {
    if !is_uuid_v7(message_id) {
        return Err(
            AppError::validation("message id 必须是 UUIDv7").with_field("assistantMessageId")
        );
    }
    Ok(())
}

fn ensure_paper_exists(conn: &Connection, paper_id: &str) -> Result<(), AppError> {
    let exists: Option<i64> = conn
        .query_row("SELECT 1 FROM papers WHERE id = ?1", [paper_id], |row| {
            row.get(0)
        })
        .optional()
        .map_err(|e| AppError::from_sqlite("failed to look up paper", &e))?;
    if exists.is_none() {
        return Err(AppError::not_found("找不到对应的论文").with_field("paperId"));
    }
    Ok(())
}

fn load_paper_metadata(conn: &Connection, paper_id: &str) -> Result<PaperMetadata, AppError> {
    let row = conn
        .query_row(
            "SELECT title, authors_json, year FROM papers WHERE id = ?1",
            [paper_id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<i64>>(2)?,
                ))
            },
        )
        .optional()
        .map_err(|e| AppError::from_sqlite("failed to load paper metadata", &e))?;
    let Some((title, authors_json, year)) = row else {
        return Err(AppError::not_found("找不到对应的论文").with_field("paperId"));
    };
    let authors = serde_json::from_str::<Vec<String>>(&authors_json).unwrap_or_default();
    Ok(PaperMetadata {
        title,
        authors,
        year,
    })
}

fn validate_anchor_quote(quote: &str) -> Result<(), AppError> {
    if quote.trim().is_empty() {
        return Err(AppError::validation("锚定引用文本不能为空").with_field("anchor"));
    }
    if quote.chars().count() > MAX_ANCHOR_QUOTE_CHARS {
        return Err(AppError::validation(format!(
            "锚定引用文本不能超过 {MAX_ANCHOR_QUOTE_CHARS} 个字符"
        ))
        .with_field("anchor"));
    }
    Ok(())
}

fn validate_rects(rects: &[[f64; 4]]) -> Result<(), AppError> {
    for rect in rects {
        if !rect
            .iter()
            .all(|value| value.is_finite() && (0.0..=1.0).contains(value))
        {
            return Err(
                AppError::validation("选区 rect 必须是 0..1 的归一化坐标").with_field("anchor")
            );
        }
        if rect[2] <= rect[0] || rect[3] <= rect[1] {
            return Err(
                AppError::validation("选区 rect 必须满足 x0<x1 且 y0<y1").with_field("anchor")
            );
        }
    }
    Ok(())
}

/// Resolve and snapshot an anchor input into the persisted form.
fn resolve_anchor(
    conn: &Connection,
    pages: &crate::ai::context::CachedTextPages,
    paper_id: &str,
    input: &AiAnchorInput,
) -> Result<AiAnchorSnapshot, AppError> {
    match input.kind {
        AiAnchorKind::Highlight => {
            let highlight_id = input
                .highlight_id
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .ok_or_else(|| {
                    AppError::validation("Highlight 锚点缺少 highlightId").with_field("anchor")
                })?;
            if !is_uuid_v7(highlight_id) {
                return Err(
                    AppError::validation("highlight id 必须是 UUIDv7").with_field("highlightId")
                );
            }
            let row: Option<(i64, String)> = conn
                .query_row(
                    "SELECT page_index, quote_exact FROM highlights
                     WHERE id = ?1 AND paper_id = ?2",
                    params![highlight_id, paper_id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()
                .map_err(|e| AppError::from_sqlite("failed to load highlight anchor", &e))?;
            let Some((page_index, quote_exact)) = row else {
                return Err(AppError::not_found("找不到指定高亮").with_field("highlightId"));
            };
            Ok(AiAnchorSnapshot {
                kind: AiAnchorKind::Highlight,
                anchor_key: format!("highlight:{highlight_id}"),
                highlight_id: Some(highlight_id.to_string()),
                page_index: Some(page_index),
                block_id: None,
                quote: Some(quote_exact),
                text_start: None,
                text_end: None,
                quote_prefix: None,
                quote_suffix: None,
                rects: None,
            })
        }
        AiAnchorKind::Selection => {
            let page_index = input.page_index.ok_or_else(|| {
                AppError::validation("Selection 锚点缺少 pageIndex").with_field("pageIndex")
            })?;
            if page_index < 0 {
                return Err(AppError::validation("页码不能为负数").with_field("pageIndex"));
            }
            let quote = input
                .quote
                .as_deref()
                .ok_or_else(|| {
                    AppError::validation("Selection 锚点缺少 quote").with_field("anchor")
                })?
                .to_string();
            validate_anchor_quote(&quote)?;
            if let Some(start) = input.text_start {
                if start < 0 {
                    return Err(AppError::validation("textStart 不能为负数").with_field("anchor"));
                }
            }
            if let (Some(start), Some(end)) = (input.text_start, input.text_end) {
                if end <= start {
                    return Err(
                        AppError::validation("textEnd 必须大于 textStart").with_field("anchor")
                    );
                }
            }
            if let Some(rects) = input.rects.as_deref() {
                validate_rects(rects)?;
            }
            let anchor_key = compute_anchor_key(
                AiAnchorKind::Selection,
                Some(page_index),
                None,
                input.text_start,
                input.text_end,
                Some(&quote),
            );
            Ok(AiAnchorSnapshot {
                kind: AiAnchorKind::Selection,
                anchor_key,
                highlight_id: None,
                page_index: Some(page_index),
                block_id: None,
                quote: Some(quote),
                text_start: input.text_start,
                text_end: input.text_end,
                quote_prefix: input.quote_prefix.clone(),
                quote_suffix: input.quote_suffix.clone(),
                rects: input.rects.clone(),
            })
        }
        AiAnchorKind::TextBlock => {
            let block_id = input
                .block_id
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .ok_or_else(|| {
                    AppError::validation("Text Block 锚点缺少 blockId").with_field("anchor")
                })?
                .to_string();
            if block_id.len() > 256 {
                return Err(AppError::validation("blockId 过长").with_field("anchor"));
            }
            let found = find_block(pages, &block_id);
            let page_index = found
                .map(|(block, _)| block.page_index)
                .or(input.page_index)
                .ok_or_else(|| {
                    AppError::validation("Text Block 锚点缺少 pageIndex").with_field("pageIndex")
                })?;
            if page_index < 0 {
                return Err(AppError::validation("页码不能为负数").with_field("pageIndex"));
            }
            let quote = input
                .quote
                .clone()
                .or_else(|| found.map(|(block, _)| block.text.clone()))
                .filter(|value| !value.trim().is_empty())
                .ok_or_else(|| {
                    AppError::not_found("找不到指定 Text Block").with_field("blockId")
                })?;
            validate_anchor_quote(&quote)?;
            Ok(AiAnchorSnapshot {
                kind: AiAnchorKind::TextBlock,
                anchor_key: compute_anchor_key(
                    AiAnchorKind::TextBlock,
                    Some(page_index),
                    Some(&block_id),
                    None,
                    None,
                    None,
                ),
                highlight_id: None,
                page_index: Some(page_index),
                block_id: Some(block_id),
                quote: Some(quote),
                text_start: None,
                text_end: None,
                quote_prefix: None,
                quote_suffix: None,
                rects: None,
            })
        }
        AiAnchorKind::Page => {
            let page_index = input.page_index.ok_or_else(|| {
                AppError::validation("Page 锚点缺少 pageIndex").with_field("pageIndex")
            })?;
            if page_index < 0 {
                return Err(AppError::validation("页码不能为负数").with_field("pageIndex"));
            }
            Ok(AiAnchorSnapshot {
                kind: AiAnchorKind::Page,
                anchor_key: compute_anchor_key(
                    AiAnchorKind::Page,
                    Some(page_index),
                    None,
                    None,
                    None,
                    None,
                ),
                highlight_id: None,
                page_index: Some(page_index),
                block_id: None,
                quote: None,
                text_start: None,
                text_end: None,
                quote_prefix: None,
                quote_suffix: None,
                rects: None,
            })
        }
        AiAnchorKind::Paper => Ok(AiAnchorSnapshot {
            kind: AiAnchorKind::Paper,
            anchor_key: "paper".to_string(),
            highlight_id: None,
            page_index: None,
            block_id: None,
            quote: None,
            text_start: None,
            text_end: None,
            quote_prefix: None,
            quote_suffix: None,
            rects: None,
        }),
    }
}

fn parse_anchor_snapshot(raw: &str) -> Result<AiAnchorSnapshot, AppError> {
    serde_json::from_str(raw)
        .map_err(|_| AppError::database("stored AI anchor snapshot is invalid"))
}

fn validate_provider_for_choice(
    conn: &Connection,
    provider_id: &str,
    model: &str,
) -> Result<(ProviderConfig, String), AppError> {
    let provider_id = provider_id.trim();
    let model = model.trim();
    if provider_id.is_empty() {
        return Err(AppError::validation("请选择 Provider").with_field("providerId"));
    }
    if model.is_empty() {
        return Err(AppError::validation("请输入或选择模型名").with_field("model"));
    }
    let config = service::resolve_config(conn, provider_id).map_err(|err| {
        if err.kind == ErrorKind::NotFound {
            AppError::not_found("指定的 Provider 不存在；请在设置中重新选择")
                .with_provider(provider_id.to_string())
                .with_field("providerId")
                .with_action("open_settings:providers")
        } else {
            err
        }
    })?;
    if is_ollama(&config) && !config.enabled {
        return Err(
            AppError::validation("本地 Ollama 尚未启用；请先在“供应商与模型”中显式开启")
                .with_field("providerId")
                .with_provider(config.id.clone())
                .with_action("open_settings:providers"),
        );
    }
    crate::providers::ollama::ensure_local_ollama_model(&config, model)?;
    Ok((config, model.to_string()))
}

fn resolve_explanation_choice(
    conn: &Connection,
    provider_override: Option<&str>,
    model_override: Option<&str>,
) -> Result<(ProviderConfig, String), AppError> {
    match (provider_override, model_override) {
        (Some(provider_id), Some(model)) => validate_provider_for_choice(conn, provider_id, model),
        (None, None) => {
            let defaults = service::load_task_defaults(conn)?;
            let Some(default) = defaults.explanation else {
                return Err(AppError::validation(
                    "尚未配置 AI 解释默认；请在“供应商与模型”中选择 Provider 与模型",
                )
                .with_field("taskDefaults")
                .with_action("open_settings:providers"));
            };
            let config = service::resolve_config(conn, &default.provider_id).map_err(|err| {
                if err.kind == ErrorKind::NotFound {
                    AppError::not_found("AI 解释默认 Provider 不存在；请在设置中重新选择")
                        .with_provider(default.provider_id.clone())
                        .with_field("taskDefaults")
                        .with_action("open_settings:providers")
                } else {
                    err
                }
            })?;
            validate_provider_for_choice(conn, &config.id, &default.model)
        }
        _ => Err(AppError::validation("providerId 与 model 必须同时提供").with_field("model")),
    }
}

fn resolve_thread_execution_choice(
    conn: &Connection,
    thread_provider: Option<&str>,
    thread_model: Option<&str>,
) -> Result<(ProviderConfig, String), AppError> {
    match (thread_provider, thread_model) {
        (Some(provider_id), Some(model))
            if !provider_id.trim().is_empty() && !model.trim().is_empty() =>
        {
            validate_provider_for_choice(conn, provider_id, model).map_err(|err| {
                if err.kind == ErrorKind::NotFound {
                    AppError::not_found("当前线程的 Provider 不存在；请在设置中重新选择或切换模型")
                        .with_provider(provider_id.to_string())
                        .with_field("providerId")
                        .with_action("open_settings:providers")
                } else {
                    err
                }
            })
        }
        (None, None) => {
            let defaults = service::load_task_defaults(conn)?;
            let Some(default) = defaults.explanation else {
                return Err(AppError::validation(
                    "尚未配置 AI 解释默认；请在“供应商与模型”中选择 Provider 与模型",
                )
                .with_field("taskDefaults")
                .with_action("open_settings:providers"));
            };
            validate_provider_for_choice(conn, &default.provider_id, &default.model)
        }
        _ => Err(
            AppError::validation("当前线程模型信息不完整；请切换当前线程模型后再试")
                .with_field("model")
                .with_action("open_settings:providers"),
        ),
    }
}

fn load_runtime(
    conn: &Connection,
    secrets: &dyn SecretStore,
    provider_id: &str,
) -> Result<ProviderRuntime, AppError> {
    service::load_provider_runtime(conn, secrets, provider_id).map_err(|err| {
        if err.kind == ErrorKind::NotFound {
            AppError::not_found("指定的 Provider 不存在；请在设置中重新选择")
                .with_provider(provider_id.to_string())
                .with_field("providerId")
                .with_action("open_settings:providers")
        } else {
            err
        }
    })
}

fn next_sequence(conn: &Connection, thread_id: &str) -> Result<i64, AppError> {
    let max_seq: i64 = conn
        .query_row(
            "SELECT COALESCE(MAX(sequence_no), 0) FROM ai_messages WHERE thread_id = ?1",
            [thread_id],
            |row| row.get(0),
        )
        .map_err(|e| AppError::from_sqlite("failed to read message sequence", &e))?;
    Ok(max_seq + 1)
}

fn load_history(
    conn: &Connection,
    thread_id: &str,
    before_sequence_exclusive: Option<i64>,
) -> Result<Vec<HistoryTurn>, AppError> {
    let mut stmt = conn
        .prepare(
            "SELECT role, content_markdown, status FROM ai_messages
             WHERE thread_id = ?1
               AND (?2 IS NULL OR sequence_no < ?2)
             ORDER BY sequence_no ASC",
        )
        .map_err(|e| AppError::from_sqlite("failed to prepare AI history query", &e))?;
    let rows = stmt
        .query_map(params![thread_id, before_sequence_exclusive], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })
        .map_err(|e| AppError::from_sqlite("failed to query AI history", &e))?;
    let mut history = Vec::new();
    for row in rows {
        let (role, content, status) =
            row.map_err(|e| AppError::from_sqlite("failed to read AI history row", &e))?;
        if content.trim().is_empty() {
            continue;
        }
        if role == "assistant" && (status == "superseded" || status == "failed") {
            continue;
        }
        if role != "user" && role != "assistant" {
            continue;
        }
        history.push(HistoryTurn { role, content });
    }
    Ok(history)
}

#[allow(clippy::too_many_arguments)]
fn insert_message(
    conn: &Connection,
    id: &str,
    thread_id: &str,
    sequence_no: i64,
    role: &str,
    content_markdown: &str,
    status: &str,
    in_reply_to_id: Option<&str>,
    provider_id: Option<&str>,
    model_id: Option<&str>,
    prompt_version: Option<&str>,
    context_json: Option<&str>,
    token_usage_json: Option<&str>,
    error_json: Option<&str>,
    now: &str,
) -> Result<(), AppError> {
    conn.execute(
        "INSERT INTO ai_messages
           (id, thread_id, sequence_no, role, content_markdown, status, in_reply_to_id,
            provider_id, model_id, prompt_version, context_json, token_usage_json,
            error_json, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?14)",
        params![
            id,
            thread_id,
            sequence_no,
            role,
            content_markdown,
            status,
            in_reply_to_id,
            provider_id,
            model_id,
            prompt_version,
            context_json,
            token_usage_json,
            error_json,
            now
        ],
    )
    .map_err(|e| AppError::from_sqlite("failed to insert AI message", &e))?;
    Ok(())
}

struct ThreadRow {
    id: String,
    paper_id: String,
    anchor_kind: String,
    highlight_id: Option<String>,
    anchor_json: String,
    provider_id: Option<String>,
    model_id: Option<String>,
    created_at: String,
    updated_at: String,
}

fn load_thread_row(conn: &Connection, thread_id: &str) -> Result<ThreadRow, AppError> {
    conn.query_row(
        "SELECT id, paper_id, anchor_kind, highlight_id, anchor_json,
                provider_id, model_id, created_at, updated_at
         FROM ai_threads WHERE id = ?1",
        [thread_id],
        |row| {
            Ok(ThreadRow {
                id: row.get(0)?,
                paper_id: row.get(1)?,
                anchor_kind: row.get(2)?,
                highlight_id: row.get(3)?,
                anchor_json: row.get(4)?,
                provider_id: row.get(5)?,
                model_id: row.get(6)?,
                created_at: row.get(7)?,
                updated_at: row.get(8)?,
            })
        },
    )
    .optional()
    .map_err(|e| AppError::from_sqlite("failed to load AI thread", &e))?
    .ok_or_else(|| AppError::not_found("找不到对应的 AI 线程").with_field("threadId"))
}

fn route_for_thread(
    conn: &Connection,
    provider_id: Option<&str>,
    model_id: Option<&str>,
) -> Result<AiThreadRoute, AppError> {
    let prompt_version = build_explanation_prompt(&general::load(conn)?).version;
    let (Some(provider_id), Some(model_id)) = (provider_id, model_id) else {
        return Ok(AiThreadRoute {
            configured: false,
            provider_id: provider_id.map(str::to_string),
            provider_label: None,
            model: model_id.map(str::to_string),
            local: false,
            cloud: false,
            deepseek_risk: false,
            prompt_version,
            message: Some("尚未配置解释模型；请在设置中选择 Provider 与模型".to_string()),
            action: Some("open_settings:providers".to_string()),
            provider: None,
        });
    };
    match service::snapshot_provider(conn, provider_id) {
        Ok(provider) => {
            let local = provider.local;
            let cloud = provider.cloud;
            let mut configured = true;
            let mut message = None;
            let mut action = None;
            if local && !provider.enabled {
                configured = false;
                message = Some("本地 Ollama 尚未启用；请在设置中显式开启后再使用".to_string());
                action = Some("open_settings:providers".to_string());
            }
            Ok(AiThreadRoute {
                configured,
                provider_id: Some(provider.id.clone()),
                provider_label: Some(provider.label.clone()),
                model: Some(model_id.to_string()),
                local,
                cloud,
                deepseek_risk: provider.deepseek_risk,
                prompt_version,
                message,
                action,
                provider: Some(provider),
            })
        }
        Err(_) => Ok(AiThreadRoute {
            configured: false,
            provider_id: Some(provider_id.to_string()),
            provider_label: None,
            model: Some(model_id.to_string()),
            local: false,
            cloud: false,
            deepseek_risk: false,
            prompt_version,
            message: Some("当前线程的 Provider 不存在；请在设置中重新选择或切换模型".to_string()),
            action: Some("open_settings:providers".to_string()),
            provider: None,
        }),
    }
}

type RawMessageRow = (
    String,
    String,
    i64,
    String,
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    String,
    String,
);

fn parse_message_row(row: RawMessageRow) -> AiMessageView {
    let (
        id,
        thread_id,
        sequence_no,
        role,
        content_markdown,
        status,
        in_reply_to_id,
        provider_id,
        model_id,
        prompt_version,
        context_json,
        token_usage_json,
        error_json,
        created_at,
        updated_at,
    ) = row;
    let context_metadata = context_json
        .as_deref()
        .and_then(|raw| serde_json::from_str::<AiContextMetadata>(raw).ok());
    let token_usage = token_usage_json
        .as_deref()
        .and_then(|raw| serde_json::from_str::<AiTokenUsage>(raw).ok());
    let error = error_json
        .as_deref()
        .and_then(|raw| serde_json::from_str::<AppError>(raw).ok());
    AiMessageView {
        id,
        thread_id,
        sequence_no,
        role,
        content_markdown,
        status,
        in_reply_to_id,
        provider_id,
        model_id,
        prompt_version,
        context_metadata,
        token_usage,
        error,
        created_at,
        updated_at,
    }
}

fn load_messages(conn: &Connection, thread_id: &str) -> Result<Vec<AiMessageView>, AppError> {
    let mut stmt = conn
        .prepare(
            "SELECT id, thread_id, sequence_no, role, content_markdown, status,
                    in_reply_to_id, provider_id, model_id, prompt_version, context_json,
                    token_usage_json, error_json, created_at, updated_at
             FROM ai_messages WHERE thread_id = ?1 ORDER BY sequence_no ASC",
        )
        .map_err(|e| AppError::from_sqlite("failed to prepare AI messages query", &e))?;
    let rows = stmt
        .query_map([thread_id], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
                row.get(6)?,
                row.get(7)?,
                row.get(8)?,
                row.get(9)?,
                row.get(10)?,
                row.get(11)?,
                row.get(12)?,
                row.get(13)?,
                row.get(14)?,
            ))
        })
        .map_err(|e| AppError::from_sqlite("failed to query AI messages", &e))?;
    let mut messages = Vec::new();
    for row in rows {
        let row = row.map_err(|e| AppError::from_sqlite("failed to read AI message", &e))?;
        messages.push(parse_message_row(row));
    }
    Ok(messages)
}

fn thread_detail_in_conn(
    conn: &Connection,
    thread: &ThreadRow,
) -> Result<AiThreadDetail, AppError> {
    let anchor = parse_anchor_snapshot(&thread.anchor_json)?;
    let route = route_for_thread(
        conn,
        thread.provider_id.as_deref(),
        thread.model_id.as_deref(),
    )?;
    let messages = load_messages(conn, &thread.id)?;
    Ok(AiThreadDetail {
        id: thread.id.clone(),
        paper_id: thread.paper_id.clone(),
        anchor,
        route,
        provider_id: thread.provider_id.clone(),
        model_id: thread.model_id.clone(),
        messages,
        created_at: thread.created_at.clone(),
        updated_at: thread.updated_at.clone(),
    })
}

fn thread_summary_in_conn(
    conn: &Connection,
    thread: &ThreadRow,
) -> Result<AiThreadSummary, AppError> {
    let anchor = parse_anchor_snapshot(&thread.anchor_json)?;
    let message_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM ai_messages WHERE thread_id = ?1",
            [&thread.id],
            |row| row.get(0),
        )
        .map_err(|e| AppError::from_sqlite("failed to count AI messages", &e))?;
    let last_question: Option<String> = conn
        .query_row(
            "SELECT content_markdown FROM ai_messages
             WHERE thread_id = ?1 AND role = 'user'
             ORDER BY sequence_no DESC LIMIT 1",
            [&thread.id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| AppError::from_sqlite("failed to load thread question preview", &e))?;
    let last_question_preview = last_question
        .unwrap_or_default()
        .chars()
        .take(MAX_THREAD_QUESTION_PREVIEW_CHARS)
        .collect::<String>();
    Ok(AiThreadSummary {
        id: thread.id.clone(),
        paper_id: thread.paper_id.clone(),
        anchor,
        provider_id: thread.provider_id.clone(),
        model_id: thread.model_id.clone(),
        message_count: message_count.max(0) as usize,
        last_question_preview,
        created_at: thread.created_at.clone(),
        updated_at: thread.updated_at.clone(),
    })
}

fn load_thread_detail(db: &Database, thread_id: &str) -> Result<AiThreadDetail, AppError> {
    db.with_conn(|conn| {
        let thread = load_thread_row(conn, thread_id)?;
        thread_detail_in_conn(conn, &thread)
    })
}

/// Default explanation route info for the reader drawer. Never calls a Provider
/// and never reads Keychain secrets.
pub fn route_info(db: &Database, paper_id: &str) -> Result<AiRouteInfo, AppError> {
    validate_paper_id(paper_id)?;
    db.with_conn(|conn| {
        ensure_paper_exists(conn, paper_id)?;
        route_info_in_conn(conn)
    })
}

fn route_info_in_conn(conn: &Connection) -> Result<AiRouteInfo, AppError> {
    let prompt_version = build_explanation_prompt(&general::load(conn)?).version;
    let defaults = service::load_task_defaults(conn)?;
    let Some(default) = defaults.explanation else {
        return Ok(AiRouteInfo {
            configured: false,
            provider_id: None,
            provider_label: None,
            model: None,
            local: false,
            cloud: false,
            deepseek_risk: false,
            prompt_version,
            message: Some("尚未配置 AI 解释默认；请在设置中选择 Provider 与模型".to_string()),
            action: Some("open_settings:providers".to_string()),
            provider: None,
        });
    };
    match service::snapshot_provider(conn, &default.provider_id) {
        Ok(provider) => {
            let local = provider.local;
            let cloud = provider.cloud;
            let mut configured = true;
            let mut message = None;
            let mut action = None;
            if local && !provider.enabled {
                configured = false;
                message = Some("本地 Ollama 尚未启用；请在设置中显式开启后再使用".to_string());
                action = Some("open_settings:providers".to_string());
            }
            Ok(AiRouteInfo {
                configured,
                provider_id: Some(provider.id.clone()),
                provider_label: Some(provider.label.clone()),
                model: Some(default.model.clone()),
                local,
                cloud,
                deepseek_risk: provider.deepseek_risk,
                prompt_version,
                message,
                action,
                provider: Some(provider),
            })
        }
        Err(_) => Ok(AiRouteInfo {
            configured: false,
            provider_id: Some(default.provider_id.clone()),
            provider_label: None,
            model: Some(default.model.clone()),
            local: false,
            cloud: false,
            deepseek_risk: false,
            prompt_version,
            message: Some("AI 解释默认 Provider 不存在；请在设置中重新选择".to_string()),
            action: Some("open_settings:providers".to_string()),
            provider: None,
        }),
    }
}

pub fn thread_detail(db: &Database, thread_id: &str) -> Result<AiThreadDetail, AppError> {
    validate_thread_id(thread_id)?;
    load_thread_detail(db, thread_id)
}

/// Build the exact payload preview for the next turn without calling any
/// Provider, reading Keychain secrets, or writing to SQLite. Used by the
/// drawer's pre-send "发送的内容" panel.
pub fn preview_context(
    db: &Database,
    paths: &AppPaths,
    request: &AiPreviewRequest,
) -> Result<AiPayloadPreview, AppError> {
    validate_paper_id(&request.paper_id)?;
    if let Some(page_index) = request.current_page_index {
        if page_index < 0 {
            return Err(AppError::validation("页码不能为负数").with_field("pageIndex"));
        }
    }
    let pages = load_cached_pages(db, paths, &request.paper_id)?;
    let question = if request.question.trim().is_empty() {
        DEFAULT_QUESTION.to_string()
    } else {
        validate_question(&request.question)?
    };
    db.with_conn(|conn| {
        ensure_paper_exists(conn, &request.paper_id)?;
        let paper = load_paper_metadata(conn, &request.paper_id)?;
        let settings = general::load(conn)?;
        let prompt = build_explanation_prompt(&settings);
        let (anchor, history, model) = if let Some(thread_id) = request.thread_id.as_deref() {
            validate_thread_id(thread_id)?;
            let thread = load_thread_row(conn, thread_id)?;
            if thread.paper_id != request.paper_id {
                return Err(AppError::validation("AI 线程不属于指定论文").with_field("threadId"));
            }
            let anchor = parse_anchor_snapshot(&thread.anchor_json)?;
            let history = load_history(conn, thread_id, None)?;
            let model = thread
                .model_id
                .clone()
                .or_else(|| request.model.clone())
                .unwrap_or_default();
            (anchor, history, model)
        } else {
            let anchor_input = request.anchor.as_ref().ok_or_else(|| {
                AppError::validation("预览上下文需要线程或锚点").with_field("anchor")
            })?;
            let anchor = resolve_anchor(conn, &pages, &request.paper_id, anchor_input)?;
            let model = request.model.clone().unwrap_or_else(|| {
                service::load_task_defaults(conn)
                    .ok()
                    .and_then(|defaults| defaults.explanation)
                    .map(|default| default.model)
                    .unwrap_or_default()
            });
            (anchor, Vec::new(), model)
        };
        let assembled = assemble_context_with_options(
            &anchor,
            &paper,
            &pages,
            &history,
            &question,
            &model,
            &prompt,
            &settings,
            &request.context_options,
            request.current_page_index,
        );
        Ok(assembled.preview)
    })
}

pub fn anchor_threads(
    db: &Database,
    paths: &AppPaths,
    paper_id: &str,
    anchor: &AiAnchorInput,
) -> Result<AiAnchorThreads, AppError> {
    validate_paper_id(paper_id)?;
    let pages = load_cached_pages(db, paths, paper_id)?;
    db.with_conn(|conn| {
        ensure_paper_exists(conn, paper_id)?;
        let snapshot = resolve_anchor(conn, &pages, paper_id, anchor)?;
        let mut stmt = conn
            .prepare(
                "SELECT id, paper_id, anchor_kind, highlight_id, anchor_json,
                        provider_id, model_id, created_at, updated_at
                 FROM ai_threads WHERE paper_id = ?1
                 ORDER BY updated_at DESC, created_at DESC, id DESC",
            )
            .map_err(|e| AppError::from_sqlite("failed to prepare thread lookup", &e))?;
        let rows = stmt
            .query_map([paper_id], |row| {
                Ok(ThreadRow {
                    id: row.get(0)?,
                    paper_id: row.get(1)?,
                    anchor_kind: row.get(2)?,
                    highlight_id: row.get(3)?,
                    anchor_json: row.get(4)?,
                    provider_id: row.get(5)?,
                    model_id: row.get(6)?,
                    created_at: row.get(7)?,
                    updated_at: row.get(8)?,
                })
            })
            .map_err(|e| AppError::from_sqlite("failed to query threads", &e))?;
        let mut matching: Vec<ThreadRow> = Vec::new();
        for row in rows {
            let thread = row.map_err(|e| AppError::from_sqlite("failed to read thread", &e))?;
            if thread.anchor_kind != snapshot.kind.as_str() {
                continue;
            }
            let matches = if snapshot.kind == AiAnchorKind::Highlight {
                thread.highlight_id == snapshot.highlight_id
            } else {
                parse_anchor_snapshot(&thread.anchor_json)
                    .map(|stored| stored.anchor_key == snapshot.anchor_key)
                    .unwrap_or(false)
            };
            if matches {
                matching.push(thread);
            }
        }
        matching.sort_by(|a, b| {
            b.updated_at
                .cmp(&a.updated_at)
                .then_with(|| b.created_at.cmp(&a.created_at))
                .then_with(|| b.id.cmp(&a.id))
        });
        let mut threads = Vec::with_capacity(matching.len());
        for thread in &matching {
            threads.push(thread_summary_in_conn(conn, thread)?);
        }
        let latest = match matching.first() {
            Some(thread) => Some(thread_detail_in_conn(conn, thread)?),
            None => None,
        };
        Ok(AiAnchorThreads {
            paper_id: paper_id.to_string(),
            anchor: snapshot,
            threads,
            latest,
        })
    })
}

/// Create a new empty AI Thread anchored to the requested anchor. Never calls a
/// Provider; the thread model comes from an explicit override or the current
/// explanation default (never auto-substituted).
pub fn create_thread(
    db: &Database,
    paths: &AppPaths,
    request: &AiCreateThreadRequest,
) -> Result<AiThreadDetail, AppError> {
    validate_paper_id(&request.paper_id)?;
    let pages = load_cached_pages(db, paths, &request.paper_id)?;
    db.with_conn(|conn| {
        ensure_paper_exists(conn, &request.paper_id)?;
        let snapshot = resolve_anchor(conn, &pages, &request.paper_id, &request.anchor)?;
        let (config, model) = resolve_explanation_choice(
            conn,
            request.provider_id.as_deref(),
            request.model.as_deref(),
        )?;
        let id = crate::ids::new_uuid_v7();
        let now = crate::clock::now_utc_millis();
        let anchor_json = serde_json::to_string(&snapshot)
            .map_err(|_| AppError::validation("无法序列化锚点").with_field("anchor"))?;
        conn.execute(
            "INSERT INTO ai_threads
               (id, paper_id, anchor_kind, highlight_id, page_index, anchor_json,
                provider_id, model_id, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)",
            params![
                id,
                request.paper_id,
                snapshot.kind.as_str(),
                snapshot.highlight_id,
                snapshot.page_index,
                anchor_json,
                config.id,
                model,
                now
            ],
        )
        .map_err(|e| AppError::from_sqlite("failed to create AI thread", &e))?;
        let thread = load_thread_row(conn, &id)?;
        thread_detail_in_conn(conn, &thread)
    })
}

fn resolve_thread_anchor_for_input(
    conn: &Connection,
    paper_id: &str,
    thread_id: &str,
) -> Result<ThreadRow, AppError> {
    let thread = load_thread_row(conn, thread_id)?;
    if thread.paper_id != paper_id {
        return Err(AppError::validation("AI 线程不属于指定论文").with_field("threadId"));
    }
    Ok(thread)
}

/// Blocking preflight + persistence for a new question on an existing thread
/// or a brand new thread. Creates the user message and an incomplete assistant
/// message before any streaming begins; provider preflight errors (missing
/// config, disclosure, key) leave no partial rows.
pub fn prepare_ask(
    db: &Database,
    paths: &AppPaths,
    secrets: &dyn SecretStore,
    registry: &ProviderRegistry,
    request: &AiAskRequest,
) -> Result<PreparedAiRun, AppError> {
    prepare_ask_with_options(
        db,
        paths,
        secrets,
        registry,
        request,
        &AiContextOptions::default(),
        None,
    )
}

/// Same as [`prepare_ask`], with explicit additive context options for the
/// current turn (adjacent blocks / current page / whole paper) and an optional
/// current page for free input anchored to the Paper.
#[allow(clippy::too_many_arguments)]
pub fn prepare_ask_with_options(
    db: &Database,
    paths: &AppPaths,
    secrets: &dyn SecretStore,
    registry: &ProviderRegistry,
    request: &AiAskRequest,
    context_options: &AiContextOptions,
    current_page_index: Option<i64>,
) -> Result<PreparedAiRun, AppError> {
    validate_paper_id(&request.paper_id)?;
    if let Some(page_index) = current_page_index {
        if page_index < 0 {
            return Err(AppError::validation("页码不能为负数").with_field("pageIndex"));
        }
    }
    let question = validate_question(&request.question)?;
    if request.thread_id.is_some() && (request.provider_id.is_some() || request.model.is_some()) {
        return Err(
            AppError::validation("已有线程时请通过 ai_set_thread_model 切换模型")
                .with_field("threadId"),
        );
    }
    let pages = load_cached_pages(db, paths, &request.paper_id)?;
    let db_generation = db.generation();
    db.with_conn(|conn| {
        ensure_paper_exists(conn, &request.paper_id)?;
        let paper = load_paper_metadata(conn, &request.paper_id)?;
        let settings = general::load(conn)?;
        let prompt = build_explanation_prompt(&settings);
        let now = crate::clock::now_utc_millis();

        let (thread_id, user_message_id, assistant_message_id, existing_thread) =
            if let Some(thread_id) = request.thread_id.as_deref() {
                validate_thread_id(thread_id)?;
                let thread = resolve_thread_anchor_for_input(conn, &request.paper_id, thread_id)?;
                let user_id = crate::ids::new_uuid_v7();
                let assistant_id = crate::ids::new_uuid_v7();
                (thread.id.clone(), user_id, assistant_id, Some(thread))
            } else {
                let anchor_input = request.anchor.as_ref().ok_or_else(|| {
                    AppError::validation("新建 AI 线程需要锚点").with_field("anchor")
                })?;
                let snapshot = resolve_anchor(conn, &pages, &request.paper_id, anchor_input)?;
                let thread_id = crate::ids::new_uuid_v7();
                let anchor_json = serde_json::to_string(&snapshot)
                    .map_err(|_| AppError::validation("无法序列化锚点").with_field("anchor"))?;
                let existing = ThreadRow {
                    id: thread_id.clone(),
                    paper_id: request.paper_id.clone(),
                    anchor_kind: snapshot.kind.as_str().to_string(),
                    highlight_id: snapshot.highlight_id.clone(),
                    anchor_json,
                    provider_id: request.provider_id.clone(),
                    model_id: request.model.clone(),
                    created_at: now.clone(),
                    updated_at: now.clone(),
                };
                let user_id = crate::ids::new_uuid_v7();
                let assistant_id = crate::ids::new_uuid_v7();
                (thread_id, user_id, assistant_id, Some(existing))
            };

        let thread = existing_thread.expect("thread metadata always present");
        let anchor = parse_anchor_snapshot(&thread.anchor_json)?;
        let is_new_thread = request.thread_id.is_none();
        let (config, model) = if is_new_thread {
            resolve_explanation_choice(
                conn,
                request.provider_id.as_deref(),
                request.model.as_deref(),
            )?
        } else {
            resolve_thread_execution_choice(
                conn,
                thread.provider_id.as_deref(),
                thread.model_id.as_deref(),
            )?
        };
        let runtime = load_runtime(conn, secrets, &config.id)?;
        registry.preflight_chat(&runtime)?;

        let history = if is_new_thread {
            Vec::new()
        } else {
            load_history(conn, &thread_id, None)?
        };
        let assembled = assemble_context_with_options(
            &anchor,
            &paper,
            &pages,
            &history,
            &question,
            &model,
            &prompt,
            &settings,
            context_options,
            current_page_index,
        );
        let metadata_json = serde_json::to_string(&assembled.metadata)
            .map_err(|_| AppError::validation("无法序列化上下文元数据").with_field("context"))?;
        let anchor_json = serde_json::to_string(&anchor)
            .map_err(|_| AppError::validation("无法序列化锚点").with_field("anchor"))?;

        let tx = conn
            .transaction()
            .map_err(|e| AppError::from_sqlite("failed to start AI ask transaction", &e))?;
        if is_new_thread {
            tx.execute(
                "INSERT INTO ai_threads
                   (id, paper_id, anchor_kind, highlight_id, page_index, anchor_json,
                    provider_id, model_id, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)",
                params![
                    thread_id,
                    request.paper_id,
                    anchor.kind.as_str(),
                    anchor.highlight_id,
                    anchor.page_index,
                    anchor_json,
                    config.id,
                    model,
                    now
                ],
            )
            .map_err(|e| AppError::from_sqlite("failed to create AI thread", &e))?;
        } else {
            tx.execute(
                "UPDATE ai_threads
                 SET provider_id = ?1, model_id = ?2, updated_at = ?3
                 WHERE id = ?4",
                params![config.id, model, now, thread_id],
            )
            .map_err(|e| AppError::from_sqlite("failed to update AI thread", &e))?;
        }
        let user_seq = next_sequence(&tx, &thread_id)?;
        insert_message(
            &tx,
            &user_message_id,
            &thread_id,
            user_seq,
            "user",
            &question,
            "complete",
            None,
            None,
            None,
            Some(&prompt.version),
            Some(&metadata_json),
            None,
            None,
            &now,
        )?;
        insert_message(
            &tx,
            &assistant_message_id,
            &thread_id,
            user_seq + 1,
            "assistant",
            "",
            "incomplete",
            Some(&user_message_id),
            Some(&config.id),
            Some(&model),
            Some(&prompt.version),
            Some(&metadata_json),
            None,
            None,
            &now,
        )?;
        tx.commit()
            .map_err(|e| AppError::from_sqlite("failed to commit AI ask transaction", &e))?;

        Ok(PreparedAiRun {
            thread_id,
            paper_id: request.paper_id.clone(),
            user_message_id,
            assistant_message_id,
            provider_id: config.id.clone(),
            provider_label: config.label.clone(),
            model,
            prompt_version: prompt.version,
            estimated_input_tokens: assembled.metadata.estimated_input_tokens,
            runtime,
            chat_request: assembled.chat_request,
            preview: assembled.preview,
            db_generation,
        })
    })
}

/// Blocking preflight for regenerating an assistant answer: creates a new
/// assistant turn replying to the same user message (no duplicate user
/// message), marks the old answer superseded, and uses the currently saved
/// explanation prompt/model. Provider preflight errors leave the old answer
/// untouched.
pub fn prepare_regenerate(
    db: &Database,
    paths: &AppPaths,
    secrets: &dyn SecretStore,
    registry: &ProviderRegistry,
    request: &AiRegenerateRequest,
) -> Result<PreparedAiRun, AppError> {
    validate_paper_id(&request.paper_id)?;
    validate_message_id(&request.assistant_message_id)?;
    let pages = load_cached_pages(db, paths, &request.paper_id)?;
    let db_generation = db.generation();
    db.with_conn(|conn| {
        ensure_paper_exists(conn, &request.paper_id)?;
        let paper = load_paper_metadata(conn, &request.paper_id)?;
        let settings = general::load(conn)?;
        let prompt = build_explanation_prompt(&settings);
        let now = crate::clock::now_utc_millis();

        let message_row: Option<(String, String, String, i64, Option<String>, String)> = conn
            .query_row(
                "SELECT thread_id, role, status, sequence_no, in_reply_to_id, created_at
                 FROM ai_messages WHERE id = ?1",
                [&request.assistant_message_id],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                    ))
                },
            )
            .optional()
            .map_err(|e| AppError::from_sqlite("failed to load AI message", &e))?;
        let Some((thread_id, role, status, _sequence, in_reply_to, _created)) = message_row else {
            return Err(
                AppError::not_found("找不到要重新生成的回答").with_field("assistantMessageId")
            );
        };
        if role != "assistant" {
            return Err(AppError::validation("只能重新生成 assistant 回答")
                .with_field("assistantMessageId"));
        }
        if status == "superseded" {
            return Err(AppError::validation("该回答已被取代，请重新生成当前回答")
                .with_field("assistantMessageId"));
        }
        let thread = resolve_thread_anchor_for_input(conn, &request.paper_id, &thread_id)?;
        let anchor = parse_anchor_snapshot(&thread.anchor_json)?;
        let user_message_id = in_reply_to.ok_or_else(|| {
            AppError::validation("该回答没有对应的 user 消息").with_field("assistantMessageId")
        })?;
        let user_message: Option<(String, i64, String, Option<String>)> = conn
            .query_row(
                "SELECT role, sequence_no, content_markdown, context_json FROM ai_messages
                 WHERE id = ?1 AND thread_id = ?2",
                params![user_message_id, thread_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()
            .map_err(|e| AppError::from_sqlite("failed to load user message", &e))?;
        let Some((user_role, user_sequence, question, user_context_json)) = user_message else {
            return Err(
                AppError::validation("找不到对应的 user 消息").with_field("assistantMessageId")
            );
        };
        if user_role != "user" {
            return Err(AppError::validation("in_reply_to_id 必须指向 user 消息")
                .with_field("assistantMessageId"));
        }

        let (config, model) = resolve_thread_execution_choice(
            conn,
            thread.provider_id.as_deref(),
            thread.model_id.as_deref(),
        )?;
        let runtime = load_runtime(conn, secrets, &config.id)?;
        registry.preflight_chat(&runtime)?;

        let history = load_history(conn, &thread_id, Some(user_sequence))?;
        let original_metadata = user_context_json
            .as_deref()
            .and_then(|raw| serde_json::from_str::<AiContextMetadata>(raw).ok());
        let context_options = original_metadata
            .as_ref()
            .map(|metadata| metadata.context_options.clone())
            .unwrap_or_default();
        let original_page_index = original_metadata
            .as_ref()
            .and_then(|metadata| metadata.page_index);
        let assembled = assemble_context_with_options(
            &anchor,
            &paper,
            &pages,
            &history,
            &question,
            &model,
            &prompt,
            &settings,
            &context_options,
            original_page_index,
        );
        let metadata_json = serde_json::to_string(&assembled.metadata)
            .map_err(|_| AppError::validation("无法序列化上下文元数据").with_field("context"))?;
        let assistant_message_id = crate::ids::new_uuid_v7();

        let tx = conn
            .transaction()
            .map_err(|e| AppError::from_sqlite("failed to start AI regenerate transaction", &e))?;
        tx.execute(
            "UPDATE ai_messages SET status = 'superseded', updated_at = ?1 WHERE id = ?2",
            params![now, request.assistant_message_id],
        )
        .map_err(|e| AppError::from_sqlite("failed to supersede old AI answer", &e))?;
        tx.execute(
            "UPDATE ai_threads SET provider_id = ?1, model_id = ?2, updated_at = ?3 WHERE id = ?4",
            params![config.id, model, now, thread_id],
        )
        .map_err(|e| AppError::from_sqlite("failed to update AI thread", &e))?;
        let assistant_seq = next_sequence(&tx, &thread_id)?;
        insert_message(
            &tx,
            &assistant_message_id,
            &thread_id,
            assistant_seq,
            "assistant",
            "",
            "incomplete",
            Some(&user_message_id),
            Some(&config.id),
            Some(&model),
            Some(&prompt.version),
            Some(&metadata_json),
            None,
            None,
            &now,
        )?;
        tx.commit()
            .map_err(|e| AppError::from_sqlite("failed to commit AI regenerate", &e))?;

        Ok(PreparedAiRun {
            thread_id,
            paper_id: request.paper_id.clone(),
            user_message_id,
            assistant_message_id,
            provider_id: config.id.clone(),
            provider_label: config.label.clone(),
            model,
            prompt_version: prompt.version,
            estimated_input_tokens: assembled.metadata.estimated_input_tokens,
            runtime,
            chat_request: assembled.chat_request,
            preview: assembled.preview,
            db_generation,
        })
    })
}

fn estimated_usage(estimated_input_tokens: u64, partial_text: &str) -> AiTokenUsage {
    AiTokenUsage {
        input_tokens: Some(estimated_input_tokens),
        output_tokens: Some(estimate_tokens(partial_text) as u64),
        estimated: true,
    }
}

fn success_usage(usage: &TokenUsage, estimated_input_tokens: u64, text: &str) -> AiTokenUsage {
    let estimated = usage.input_tokens.is_none() || usage.output_tokens.is_none();
    AiTokenUsage {
        input_tokens: usage.input_tokens.or(Some(estimated_input_tokens)),
        output_tokens: usage.output_tokens.or(Some(estimate_tokens(text) as u64)),
        estimated,
    }
}

fn finalize_assistant_message(
    db: &Database,
    prepared: &PreparedAiRun,
    content_markdown: &str,
    status: &str,
    usage: &AiTokenUsage,
    error: Option<&AppError>,
) -> Result<(), AppError> {
    let now = crate::clock::now_utc_millis();
    let usage_json = serde_json::to_string(usage)
        .map_err(|_| AppError::internal("failed to serialize token usage"))?;
    let error_json = match error {
        Some(err) => Some(
            serde_json::to_string(err)
                .map_err(|_| AppError::internal("failed to serialize AI error"))?,
        ),
        None => None,
    };
    db.with_conn_if_generation(prepared.db_generation, |conn| {
        let tx = conn
            .transaction()
            .map_err(|e| AppError::from_sqlite("failed to start AI finalize transaction", &e))?;
        tx.execute(
            "UPDATE ai_messages
             SET content_markdown = ?1, status = ?2, token_usage_json = ?3,
                 error_json = ?4, updated_at = ?5
             WHERE id = ?6",
            params![
                content_markdown,
                status,
                usage_json,
                error_json,
                now,
                prepared.assistant_message_id
            ],
        )
        .map_err(|e| AppError::from_sqlite("failed to finalize AI message", &e))?;
        tx.execute(
            "UPDATE ai_threads SET updated_at = ?1 WHERE id = ?2",
            params![now, prepared.thread_id],
        )
        .map_err(|e| AppError::from_sqlite("failed to update AI thread timestamp", &e))?;
        tx.commit()
            .map_err(|e| AppError::from_sqlite("failed to commit AI finalize", &e))?;
        Ok(())
    })
}

/// Stream one prepared AI turn, persisting partial answers on stop or
/// interruption, recording token usage, and returning the updated thread.
pub async fn execute_ai_run(
    prepared: PreparedAiRun,
    jobs: Arc<JobRegistry>,
    db: Arc<Database>,
    executor: Arc<dyn AiStreamExecutor>,
    sink: AiEventSink,
) -> Result<AiRunResult, AppError> {
    if db.generation() != prepared.db_generation {
        return Err(AppError::cancelled("AI 请求因备份恢复已失效").with_retryable(false));
    }
    let registration =
        jobs.register_ai_for_provider_and_paper(&prepared.provider_id, &prepared.paper_id);
    let job_id = registration.job_id.clone();
    let cancel = registration.token.clone();

    let started_thread = {
        let thread_id = prepared.thread_id.clone();
        db.with_conn_if_generation(prepared.db_generation, move |conn| {
            let thread = load_thread_row(conn, &thread_id)?;
            thread_detail_in_conn(conn, &thread)
        })?
    };
    sink(AiEvent::Started {
        job_id: job_id.clone(),
        thread: Box::new(started_thread),
        user_message_id: prepared.user_message_id.clone(),
        assistant_message_id: prepared.assistant_message_id.clone(),
        preview: Box::new(prepared.preview.clone()),
    });

    let streamed = Arc::new(Mutex::new(String::new()));
    let streamed_cb = Arc::clone(&streamed);
    let assistant_id = prepared.assistant_message_id.clone();
    let sink_cb = Arc::clone(&sink);
    let cancel_for_delta = cancel.clone();
    let mut on_delta = move |delta: String| {
        if cancel_for_delta.is_cancelled() {
            return;
        }
        if let Ok(mut guard) = streamed_cb.lock() {
            guard.push_str(&delta);
        }
        sink_cb(AiEvent::Delta {
            assistant_message_id: assistant_id.clone(),
            delta,
        });
    };

    let stream_result = executor
        .stream_chat(prepared.chat_request.clone(), &mut on_delta, cancel.clone())
        .await;
    drop(on_delta);

    let partial = streamed
        .lock()
        .map(|guard| guard.clone())
        .unwrap_or_default();
    let (final_text, status, usage, error, cancelled) = match stream_result {
        Ok(outcome) => {
            let text = if outcome.text.is_empty() {
                partial
            } else {
                outcome.text
            };
            let usage = success_usage(&outcome.usage, prepared.estimated_input_tokens, &text);
            if finish_reason_is_complete(outcome.finish_reason.as_deref()) {
                (text, "complete".to_string(), usage, None, false)
            } else {
                let reason = outcome
                    .finish_reason
                    .as_deref()
                    .unwrap_or("unknown")
                    .to_string();
                let err = AppError::provider_request(format!(
                    "Provider {} 回答因输出限制未完整完成（finish_reason: {reason}），已保留部分内容为不完整",
                    prepared.provider_id
                ))
                .with_provider(prepared.provider_id.clone())
                .with_retryable(false)
                .with_action("retry");
                (text, "incomplete".to_string(), usage, Some(err), false)
            }
        }
        Err(err) if err.kind == ErrorKind::Cancelled => {
            let usage = estimated_usage(prepared.estimated_input_tokens, &partial);
            (partial, "incomplete".to_string(), usage, Some(err), true)
        }
        Err(err) => {
            let status = if partial.is_empty() {
                "failed"
            } else {
                "incomplete"
            };
            let usage = estimated_usage(prepared.estimated_input_tokens, &partial);
            (partial, status.to_string(), usage, Some(err), false)
        }
    };

    if db.generation() != prepared.db_generation {
        jobs.finish(&job_id);
        return Err(AppError::cancelled("AI 请求因备份恢复已失效").with_retryable(false));
    }
    let finalize_result =
        finalize_assistant_message(&db, &prepared, &final_text, &status, &usage, error.as_ref());
    let thread = match finalize_result {
        Ok(()) => {
            let thread_id = prepared.thread_id.clone();
            db.with_conn_if_generation(prepared.db_generation, move |conn| {
                let thread = load_thread_row(conn, &thread_id)?;
                thread_detail_in_conn(conn, &thread)
            })?
        }
        Err(err) => {
            jobs.finish(&job_id);
            return Err(err);
        }
    };
    jobs.finish(&job_id);
    let assistant_message = thread
        .messages
        .iter()
        .find(|message| message.id == prepared.assistant_message_id)
        .cloned()
        .ok_or_else(|| AppError::internal("finalized AI message was not found"))?;
    sink(AiEvent::Finished {
        thread: Box::new(thread.clone()),
        assistant_message: Box::new(assistant_message.clone()),
        cancelled,
        error: error.clone(),
    });
    Ok(AiRunResult {
        thread,
        assistant_message,
        cancelled,
        error,
        preview: prepared.preview,
    })
}

/// Switch the current thread model for subsequent turns. Never calls a
/// Provider, never mutates task defaults, and never substitutes a Provider.
pub fn set_thread_model(
    db: &Database,
    request: &AiSetThreadModelRequest,
) -> Result<AiThreadDetail, AppError> {
    validate_thread_id(&request.thread_id)?;
    db.with_conn(|conn| {
        let thread = load_thread_row(conn, &request.thread_id)?;
        let (config, model) =
            validate_provider_for_choice(conn, &request.provider_id, &request.model)?;
        let now = crate::clock::now_utc_millis();
        conn.execute(
            "UPDATE ai_threads SET provider_id = ?1, model_id = ?2, updated_at = ?3 WHERE id = ?4",
            params![config.id, model, now, request.thread_id],
        )
        .map_err(|e| AppError::from_sqlite("failed to switch AI thread model", &e))?;
        let updated = load_thread_row(conn, &thread.id)?;
        thread_detail_in_conn(conn, &updated)
    })
}
