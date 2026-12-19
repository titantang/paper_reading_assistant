//! Page translation pipeline: policy/cache preflight, batching, Provider calls
//! with partial ID validation and bounded validation retries, concurrency
//! limits, progressive events, cancellation, and Translation Entry caching.

use crate::db::Database;
use crate::error::{AppError, ErrorKind};
use crate::jobs::JobRegistry;
use crate::platform::paths::AppPaths;
use crate::platform::secrets::SecretStore;
use crate::providers::privacy::is_ollama;
use crate::providers::registry::ProviderRegistry;
use crate::providers::service::{self, ProviderSummary};
use crate::providers::translation::{
    PartialTranslationResult, TRANSLATION_PROMPT_VERSION,
};
use crate::providers::types::{
    ProviderRuntime, SetTaskDefaultInput, TaskDefault, TaskSlot, TranslationBlock,
    TranslationRequest,
};
use crate::settings::general;
use crate::translation::batch::{estimate_tokens, plan_batches};
use crate::translation::policy::{
    detect_language, is_target_language_block, policy_for_kind, protect_inline_markers,
    restore_placeholders, target_language_skip_reason, ProtectedText,
};
use crate::translation::{
    lookup_translation, resolve_target_language_for_paper, store_translation,
    TranslationCacheKey,
};
use async_trait::async_trait;
use futures_util::stream::{self, StreamExt};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

pub const MAX_VALIDATION_ATTEMPTS: usize = 2;
pub const CLOUD_CONCURRENCY_LIMIT: usize = 2;
pub const LOCAL_CONCURRENCY_LIMIT: usize = 1;
pub const GLOSSARY_VERSION: &str = "";

#[derive(Debug, Default)]
struct GateState {
    limit: usize,
    active: usize,
    visible_waiters: usize,
    active_prefetch: Vec<(u64, CancellationToken)>,
}

struct PriorityGate {
    state: Mutex<GateState>,
    notify: Notify,
    lease_counter: AtomicU64,
}

impl PriorityGate {
    fn new(limit: usize) -> Self {
        Self {
            state: Mutex::new(GateState {
                limit,
                ..GateState::default()
            }),
            notify: Notify::new(),
            lease_counter: AtomicU64::new(1),
        }
    }

    async fn acquire(self: &Arc<Self>, priority: TranslationPriority) -> Result<PriorityPermit, AppError> {
        let preempted = CancellationToken::new();
        let mut waiter = if priority == TranslationPriority::Visible {
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            state.visible_waiters += 1;
            Some(VisibleWaiter {
                gate: Arc::clone(self),
            })
        } else {
            None
        };
        loop {
            let notified = self.notify.notified();
            tokio::pin!(notified);
            // Register before checking state so a concurrent release cannot be
            // lost between the check and the await.
            notified.as_mut().enable();
            {
                let mut state = self
                    .state
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                let can_acquire = state.active < state.limit
                    && (priority == TranslationPriority::Visible || state.visible_waiters == 0);
                if can_acquire {
                    state.active += 1;
                    let lease_id = if priority == TranslationPriority::Prefetch {
                        let id = self.lease_counter.fetch_add(1, Ordering::SeqCst);
                        state.active_prefetch.push((id, preempted.clone()));
                        id
                    } else {
                        0
                    };
                    drop(state);
                    drop(waiter.take());
                    return Ok(PriorityPermit {
                        gate: Arc::clone(self),
                        preempted,
                        is_prefetch: priority == TranslationPriority::Prefetch,
                        lease_id,
                    });
                }
                if priority == TranslationPriority::Visible && !state.active_prefetch.is_empty() {
                    // Yield any active low-priority prefetch so visible-page
                    // translation is never delayed behind it.
                    let tokens: Vec<CancellationToken> = state
                        .active_prefetch
                        .iter()
                        .map(|(_, token)| token.clone())
                        .collect();
                    drop(state);
                    for token in tokens {
                        token.cancel();
                    }
                }
            }
            notified.await;
        }
    }
}

struct VisibleWaiter {
    gate: Arc<PriorityGate>,
}

impl Drop for VisibleWaiter {
    fn drop(&mut self) {
        let mut state = self
            .gate
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.visible_waiters = state.visible_waiters.saturating_sub(1);
        drop(state);
        self.gate.notify.notify_waiters();
    }
}

struct PriorityPermit {
    gate: Arc<PriorityGate>,
    preempted: CancellationToken,
    is_prefetch: bool,
    lease_id: u64,
}

impl Drop for PriorityPermit {
    fn drop(&mut self) {
        let mut state = self
            .gate
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.active = state.active.saturating_sub(1);
        if self.is_prefetch {
            state.active_prefetch.retain(|(id, _)| *id != self.lease_id);
        }
        drop(state);
        self.gate.notify.notify_waiters();
    }
}

/// Process-wide translation concurrency limiter with visible-page priority.
/// Cloud Providers allow up to two in-flight batch requests; local Ollama
/// allows one (spec ranges: cloud 2–3, local 1–2). Visible-page requests take
/// precedence over low-priority prefetch and actively preempt an in-flight
/// prefetch when the concurrency slot is full.
pub struct TranslationConcurrency {
    cloud: Arc<PriorityGate>,
    local: Arc<PriorityGate>,
    cloud_limit: usize,
    local_limit: usize,
}

impl TranslationConcurrency {
    pub fn new(cloud_limit: usize, local_limit: usize) -> Self {
        let cloud_limit = cloud_limit.max(1);
        let local_limit = local_limit.max(1);
        Self {
            cloud: Arc::new(PriorityGate::new(cloud_limit)),
            local: Arc::new(PriorityGate::new(local_limit)),
            cloud_limit,
            local_limit,
        }
    }

    pub fn limit_for(&self, local: bool) -> usize {
        if local {
            self.local_limit
        } else {
            self.cloud_limit
        }
    }

    async fn acquire(
        &self,
        local: bool,
        priority: TranslationPriority,
    ) -> Result<PriorityPermit, AppError> {
        let gate = if local { &self.local } else { &self.cloud };
        gate.acquire(priority).await
    }
}

impl Default for TranslationConcurrency {
    fn default() -> Self {
        Self::new(CLOUD_CONCURRENCY_LIMIT, LOCAL_CONCURRENCY_LIMIT)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TranslationPriority {
    #[default]
    Visible,
    Prefetch,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranslatePageRequest {
    pub paper_id: String,
    pub page_index: i64,
    #[serde(default)]
    pub priority: TranslationPriority,
    #[serde(default)]
    pub block_ids: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalOllamaTarget {
    pub provider_id: String,
    pub provider_label: String,
    pub model: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TranslationRouteInfo {
    pub configured: bool,
    pub provider: Option<ProviderSummary>,
    pub provider_id: Option<String>,
    pub provider_label: Option<String>,
    pub model: Option<String>,
    pub local: bool,
    pub cloud: bool,
    pub deepseek_risk: bool,
    pub target_language: String,
    pub follows_global: bool,
    pub prompt_version: String,
    pub message: Option<String>,
    pub action: Option<String>,
    /// Explicit fallback target offered only when the user has saved and
    /// enabled local Ollama with a known model. Never used automatically.
    pub local_ollama: Option<LocalOllamaTarget>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CostEstimate {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub input_price_per_million: f64,
    pub output_price_per_million: f64,
    pub estimated_cost: f64,
    pub currency: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WholePaperPlan {
    pub paper_id: String,
    pub target_language: String,
    pub follows_global: bool,
    pub route_configured: bool,
    pub provider_id: Option<String>,
    pub provider_label: Option<String>,
    pub model: Option<String>,
    pub local: bool,
    pub cloud: bool,
    pub deepseek_risk: bool,
    pub total_pages: u32,
    pub scanned_pages: Vec<i64>,
    pub total_blocks: u32,
    pub translatable_blocks: u32,
    pub cached_blocks: u32,
    pub pending_blocks: u32,
    pub skipped_blocks: u32,
    pub pending_pages: u32,
    pub estimated_input_tokens: u64,
    pub estimated_output_tokens: u64,
    pub cost_estimate: Option<CostEstimate>,
    pub message: Option<String>,
    pub action: Option<String>,
    pub local_ollama: Option<LocalOllamaTarget>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TranslationBlockStatus {
    Queued,
    Loading,
    Translated,
    Error,
    Skipped,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum TranslationEvent {
    Started {
        job_id: String,
        provider_id: String,
        provider_label: String,
        model: String,
        local: bool,
        cloud: bool,
        target_language: String,
        prompt_version: String,
    },
    Block {
        block_id: String,
        page_index: i64,
        status: TranslationBlockStatus,
        #[serde(skip_serializing_if = "Option::is_none")]
        translated_text: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        skip_reason: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<AppError>,
        #[serde(skip_serializing_if = "Option::is_none")]
        cached: Option<bool>,
    },
    Completed {
        job_id: String,
        total_blocks: u32,
        translated_count: u32,
        cached_count: u32,
        skipped_count: u32,
        failed_count: u32,
        cancelled: bool,
        scanned_page: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TranslationRunSummary {
    pub job_id: String,
    pub provider_id: String,
    pub provider_label: String,
    pub model: String,
    pub target_language: String,
    pub scanned_page: bool,
    pub total_blocks: u32,
    pub translated_count: u32,
    pub cached_count: u32,
    pub skipped_count: u32,
    pub failed_count: u32,
    pub cancelled: bool,
}

#[derive(Debug, Clone)]
pub struct PreparedWholePaper {
    pub paper_id: String,
    pub target_language: String,
    pub follows_global: bool,
    pub provider_id: String,
    pub provider_label: String,
    pub model: String,
    pub local: bool,
    pub cloud: bool,
    pub prompt_version: String,
    pub runtime: Option<ProviderRuntime>,
    pub pages: Vec<PreparedTranslation>,
    pub total_pages: u32,
    pub total_blocks: u32,
    pub pending_blocks: u32,
    pub scanned_pages: Vec<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum WholePaperEvent {
    Started {
        job_id: String,
        provider_id: String,
        provider_label: String,
        model: String,
        local: bool,
        cloud: bool,
        target_language: String,
        prompt_version: String,
        total_pages: u32,
        total_blocks: u32,
        pending_blocks: u32,
    },
    PageStarted {
        job_id: String,
        page_index: i64,
    },
    Block {
        block_id: String,
        page_index: i64,
        status: TranslationBlockStatus,
        #[serde(skip_serializing_if = "Option::is_none")]
        translated_text: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        skip_reason: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<AppError>,
        #[serde(skip_serializing_if = "Option::is_none")]
        cached: Option<bool>,
    },
    PageCompleted {
        page_index: i64,
        total_blocks: u32,
        translated_count: u32,
        cached_count: u32,
        skipped_count: u32,
        failed_count: u32,
        scanned_page: bool,
        cancelled: bool,
    },
    Completed {
        job_id: String,
        total_pages: u32,
        translated_count: u32,
        cached_count: u32,
        skipped_count: u32,
        failed_count: u32,
        scanned_pages: Vec<i64>,
        paused: bool,
        cancelled: bool,
    },
}

pub type WholePaperEventSink = Arc<dyn Fn(WholePaperEvent) + Send + Sync>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WholePaperSummary {
    pub job_id: String,
    pub provider_id: String,
    pub provider_label: String,
    pub model: String,
    pub target_language: String,
    pub total_pages: u32,
    pub translated_count: u32,
    pub cached_count: u32,
    pub skipped_count: u32,
    pub failed_count: u32,
    pub scanned_pages: Vec<i64>,
    pub paused: bool,
    pub cancelled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CachedBlockTranslation {
    pub block_id: String,
    pub translated_text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CachedPageTranslations {
    pub route_configured: bool,
    pub target_language: String,
    pub blocks: Vec<CachedBlockTranslation>,
}

pub type EventSink = Arc<dyn Fn(TranslationEvent) + Send + Sync>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PreparedDecision {
    Skipped(String),
    Cached(String),
    Pending,
}

#[derive(Debug, Clone)]
pub struct PreparedBlock {
    pub id: String,
    pub page_index: i64,
    pub text: String,
    pub source_language: String,
    pub decision: PreparedDecision,
    pub cache_key: Option<TranslationCacheKey>,
}

#[derive(Debug, Clone)]
pub struct PreparedTranslation {
    pub paper_id: String,
    pub page_index: i64,
    pub file_sha256: String,
    pub target_language: String,
    pub follows_global: bool,
    pub provider_id: String,
    pub provider_label: String,
    pub model: String,
    pub local: bool,
    pub cloud: bool,
    pub prompt_version: String,
    pub runtime: Option<ProviderRuntime>,
    pub scanned_page: bool,
    pub blocks: Vec<PreparedBlock>,
    pub priority: TranslationPriority,
}

#[async_trait]
pub trait BatchTranslationExecutor: Send + Sync {
    fn is_local(&self) -> bool;

    async fn translate_partial(
        &self,
        request: TranslationRequest,
    ) -> Result<PartialTranslationResult, AppError>;
}

/// Production executor that routes through the Rust Provider registry, which
/// re-checks privacy/opt-in gates on every call and never falls back to a
/// different Provider.
pub struct RegistryExecutor {
    pub registry: Arc<ProviderRegistry>,
    pub runtime: ProviderRuntime,
}

#[async_trait]
impl BatchTranslationExecutor for RegistryExecutor {
    fn is_local(&self) -> bool {
        is_ollama(&self.runtime.config)
    }

    async fn translate_partial(
        &self,
        request: TranslationRequest,
    ) -> Result<PartialTranslationResult, AppError> {
        self.registry.translate_partial(&self.runtime, request).await
    }
}

pub fn sha256_hex(text: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(text.as_bytes());
    let digest = hasher.finalize();
    let mut output = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut output, "{byte:02x}");
    }
    output
}

struct RawBlock {
    id: String,
    kind: String,
    text: String,
}

fn load_cached_model(
    db: &Database,
    paths: &AppPaths,
    paper_id: &str,
) -> Result<serde_json::Value, AppError> {
    crate::text_cache::load_text_model(db, paths, paper_id)?.ok_or_else(|| {
        AppError::not_found("尚未提取 Text Block 模型，请等待页面加载完成")
            .with_field("textModel")
            .with_action("wait_for_text_model")
    })
}

fn parse_page_blocks(page: &serde_json::Value) -> Result<Vec<RawBlock>, AppError> {
    let block_values = page
        .get("blocks")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| AppError::validation("页面缺少 blocks").with_field("textModel"))?;
    let mut blocks = Vec::with_capacity(block_values.len());
    let mut seen_ids = BTreeSet::new();
    for value in block_values {
        let id = value
            .get("id")
            .and_then(serde_json::Value::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| AppError::validation("Text Block 缺少 id").with_field("textModel"))?;
        if !seen_ids.insert(id.to_string()) {
            return Err(
                AppError::validation("Text Block 模型包含重复 ID").with_field("textModel")
            );
        }
        let kind = value
            .get("kind")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| AppError::validation("Text Block 缺少 kind").with_field("textModel"))?;
        let text = value
            .get("text")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| AppError::validation("Text Block 缺少 text").with_field("textModel"))?;
        blocks.push(RawBlock {
            id: id.to_string(),
            kind: kind.to_string(),
            text: text.to_string(),
        });
    }
    Ok(blocks)
}

struct RawPage {
    page_index: i64,
    is_scanned: bool,
    blocks: Vec<RawBlock>,
}

fn load_all_pages(model: &serde_json::Value) -> Result<Vec<RawPage>, AppError> {
    let pages = model
        .get("pages")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| AppError::validation("文本块模型缺少 pages").with_field("textModel"))?;
    let mut parsed = Vec::with_capacity(pages.len());
    let mut seen_pages = BTreeSet::new();
    for page in pages {
        let page_index = page
            .get("pageIndex")
            .and_then(serde_json::Value::as_i64)
            .ok_or_else(|| AppError::validation("页面缺少 pageIndex").with_field("textModel"))?;
        if !seen_pages.insert(page_index) {
            return Err(
                AppError::validation("文本块模型包含重复页索引").with_field("textModel")
            );
        }
        let is_scanned = page
            .get("isScanned")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
        let blocks = if is_scanned {
            Vec::new()
        } else {
            parse_page_blocks(page)?
        };
        parsed.push(RawPage {
            page_index,
            is_scanned,
            blocks,
        });
    }
    parsed.sort_by_key(|page| page.page_index);
    Ok(parsed)
}

fn load_page_blocks(
    model: &serde_json::Value,
    page_index: i64,
) -> Result<(bool, Vec<RawBlock>), AppError> {
    let pages = model
        .get("pages")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| AppError::validation("文本块模型缺少 pages").with_field("textModel"))?;
    let page = pages
        .iter()
        .find(|page| {
            page.get("pageIndex").and_then(serde_json::Value::as_i64) == Some(page_index)
        })
        .ok_or_else(|| AppError::not_found("找不到指定页的文本块").with_field("pageIndex"))?;
    let is_scanned = page
        .get("isScanned")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false);
    if is_scanned {
        return Ok((true, Vec::new()));
    }
    Ok((false, parse_page_blocks(page)?))
}

fn build_cache_key(
    file_sha256: &str,
    block_id: &str,
    text: &str,
    target_language: &str,
    provider_id: &str,
    model_id: &str,
) -> TranslationCacheKey {
    TranslationCacheKey {
        file_sha256: file_sha256.to_string(),
        block_id: block_id.to_string(),
        source_text_hash: sha256_hex(text),
        source_language: detect_language(text).to_string(),
        target_language: target_language.to_string(),
        provider_id: provider_id.to_string(),
        model_id: model_id.to_string(),
        prompt_version: TRANSLATION_PROMPT_VERSION.to_string(),
        glossary_version: GLOSSARY_VERSION.to_string(),
    }
}

/// Read-only route metadata for the reader trigger/progress area. Never calls
/// a Provider and never inspects Keychain secrets.
pub fn route_info(db: &Database, paper_id: &str) -> Result<TranslationRouteInfo, AppError> {
    if !crate::ids::is_uuid_v7(paper_id) {
        return Err(AppError::validation("paper id 必须是 UUIDv7").with_field("paperId"));
    }
    db.with_conn(|conn| route_info_in_conn(conn, paper_id))
}

/// Connection-scoped route metadata used by the blocking command boundary.
pub fn route_info_in_conn(
    conn: &rusqlite::Connection,
    paper_id: &str,
) -> Result<TranslationRouteInfo, AppError> {
    if !crate::ids::is_uuid_v7(paper_id) {
        return Err(AppError::validation("paper id 必须是 UUIDv7").with_field("paperId"));
    }
    {
        let effective = resolve_target_language_for_paper(conn, paper_id)?;
        let defaults = service::load_task_defaults(conn)?;
        let local_ollama = local_ollama_target_in_conn(conn)?;
        let Some(default) = defaults.translation else {
            return Ok(TranslationRouteInfo {
                configured: false,
                provider: None,
                provider_id: None,
                provider_label: None,
                model: None,
                local: false,
                cloud: false,
                deepseek_risk: false,
                target_language: effective.target_language,
                follows_global: effective.follows_global,
                prompt_version: TRANSLATION_PROMPT_VERSION.to_string(),
                message: Some("尚未配置翻译默认；请在设置中选择 Provider 与模型".to_string()),
                action: Some("open_settings:providers".to_string()),
                local_ollama,
            });
        };
        let provider = service::snapshot_provider(conn, &default.provider_id);
        match provider {
            Ok(provider) => Ok(TranslationRouteInfo {
                configured: true,
                provider_id: Some(provider.id.clone()),
                provider_label: Some(provider.label.clone()),
                model: Some(default.model.clone()),
                local: provider.local,
                cloud: provider.cloud,
                deepseek_risk: provider.deepseek_risk,
                provider: Some(provider),
                target_language: effective.target_language,
                follows_global: effective.follows_global,
                prompt_version: TRANSLATION_PROMPT_VERSION.to_string(),
                message: None,
                action: None,
                local_ollama,
            }),
            Err(_) => Ok(TranslationRouteInfo {
                configured: false,
                provider: None,
                provider_id: Some(default.provider_id.clone()),
                provider_label: None,
                model: Some(default.model.clone()),
                local: false,
                cloud: false,
                deepseek_risk: false,
                target_language: effective.target_language,
                follows_global: effective.follows_global,
                prompt_version: TRANSLATION_PROMPT_VERSION.to_string(),
                message: Some("翻译默认 Provider 不存在；请在设置中重新选择".to_string()),
                action: Some("open_settings:providers".to_string()),
                local_ollama,
            }),
        }
    }
}

/// Local Ollama is offered as an explicit fallback only when the user has
/// saved and enabled it and a model name is known. Never auto-selected.
fn local_ollama_target_in_conn(
    conn: &rusqlite::Connection,
) -> Result<Option<LocalOllamaTarget>, AppError> {
    let stored = service::load_stored_providers(conn)?;
    for config in stored {
        if !is_ollama(&config) || !config.enabled {
            continue;
        }
        if let Some(model) = config
            .models
            .iter()
            .map(|model| model.trim())
            .find(|model| !model.is_empty())
        {
            return Ok(Some(LocalOllamaTarget {
                provider_id: config.id,
                provider_label: config.label,
                model: model.to_string(),
            }));
        }
    }
    Ok(None)
}

/// Explicitly switch the translation task default to the configured local
/// Ollama target. Never called automatically on cloud failure; explanation
/// defaults are untouched.
pub fn switch_to_local_ollama(
    db: &Database,
    paper_id: &str,
) -> Result<TranslationRouteInfo, AppError> {
    if !crate::ids::is_uuid_v7(paper_id) {
        return Err(AppError::validation("paper id 必须是 UUIDv7").with_field("paperId"));
    }
    db.with_conn(|conn| {
        let target = local_ollama_target_in_conn(conn)?.ok_or_else(|| {
            AppError::validation("尚未配置可用的本地 Ollama 模型；请先在设置中启用并选择模型")
                .with_field("localOllama")
                .with_action("open_settings:providers")
        })?;
        service::set_task_default(
            conn,
            SetTaskDefaultInput {
                task: TaskSlot::Translation,
                default: Some(TaskDefault {
                    provider_id: target.provider_id,
                    model: target.model,
                }),
            },
        )?;
        route_info_in_conn(conn, paper_id)
    })
}

/// Load cached Translation Entries for a page for the current translation
/// route (provider/model/target language) without any Provider request.
pub fn cached_page_translations(
    db: &Database,
    paths: &AppPaths,
    paper_id: &str,
    page_index: i64,
) -> Result<CachedPageTranslations, AppError> {
    if !crate::ids::is_uuid_v7(paper_id) {
        return Err(AppError::validation("paper id 必须是 UUIDv7").with_field("paperId"));
    }
    if page_index < 0 {
        return Err(AppError::validation("页码不能为负数").with_field("pageIndex"));
    }
    let file_sha256 = crate::text_cache::lookup_sha256(db, paper_id)?;
    let model = load_cached_model(db, paths, paper_id)?;
    let (is_scanned, raw_blocks) = load_page_blocks(&model, page_index)?;
    db.with_conn(|conn| {
        let effective = resolve_target_language_for_paper(conn, paper_id)?;
        let defaults = service::load_task_defaults(conn)?;
        let Some(default) = defaults.translation else {
            return Ok(CachedPageTranslations {
                route_configured: false,
                target_language: effective.target_language,
                blocks: Vec::new(),
            });
        };
        if service::resolve_config(conn, &default.provider_id).is_err() {
            return Ok(CachedPageTranslations {
                route_configured: false,
                target_language: effective.target_language,
                blocks: Vec::new(),
            });
        }
        if is_scanned {
            return Ok(CachedPageTranslations {
                route_configured: true,
                target_language: effective.target_language,
                blocks: Vec::new(),
            });
        }
        let mut blocks = Vec::new();
        for block in raw_blocks {
            let policy = match policy_for_kind(&block.kind) {
                Some(policy) if policy.translatable => policy,
                _ => continue,
            };
            let _ = policy;
            if block.text.trim().is_empty()
                || is_target_language_block(&block.text, &effective.target_language)
            {
                continue;
            }
            let key = TranslationCacheKey {
                file_sha256: file_sha256.clone(),
                block_id: block.id.clone(),
                source_text_hash: sha256_hex(&block.text),
                source_language: detect_language(&block.text).to_string(),
                target_language: effective.target_language.clone(),
                provider_id: default.provider_id.clone(),
                model_id: default.model.clone(),
                prompt_version: TRANSLATION_PROMPT_VERSION.to_string(),
                glossary_version: GLOSSARY_VERSION.to_string(),
            };
            if let Some(entry) = lookup_translation(conn, &key)? {
                blocks.push(CachedBlockTranslation {
                    block_id: block.id,
                    translated_text: entry.translated_text,
                });
            }
        }
        Ok(CachedPageTranslations {
            route_configured: true,
            target_language: effective.target_language,
            blocks,
        })
    })
}

/// Read-only whole-paper plan for the explicit confirmation dialog. Never
/// calls a Provider; computes page/block counts, cache reuse, and an optional
/// cost estimate when USD prices are configured.
pub fn whole_paper_plan(
    db: &Database,
    paths: &AppPaths,
    paper_id: &str,
) -> Result<WholePaperPlan, AppError> {
    if !crate::ids::is_uuid_v7(paper_id) {
        return Err(AppError::validation("paper id 必须是 UUIDv7").with_field("paperId"));
    }
    let file_sha256 = crate::text_cache::lookup_sha256(db, paper_id)?;
    let model = load_cached_model(db, paths, paper_id)?;
    let pages = load_all_pages(&model)?;
    db.with_conn(|conn| {
        let effective = resolve_target_language_for_paper(conn, paper_id)?;
        let route = route_info_in_conn(conn, paper_id)?;
        let defaults = service::load_task_defaults(conn)?;
        let prices = general::load(conn)?;

        let mut scanned_pages = Vec::new();
        let mut total_blocks = 0u32;
        let mut translatable_blocks = 0u32;
        let mut cached_blocks = 0u32;
        let mut pending_blocks = 0u32;
        let mut skipped_blocks = 0u32;
        let mut pending_pages = 0u32;
        let mut pending_texts: Vec<String> = Vec::new();

        for page in &pages {
            if page.is_scanned {
                scanned_pages.push(page.page_index);
                continue;
            }
            let mut page_pending = 0u32;
            for raw in &page.blocks {
                total_blocks += 1;
                let policy = policy_for_kind(&raw.kind).ok_or_else(|| {
                    AppError::validation("Text Block kind 不受支持").with_field("textModel")
                })?;
                let eligible = policy.translatable
                    && !raw.text.trim().is_empty()
                    && !is_target_language_block(&raw.text, &effective.target_language);
                if !eligible {
                    skipped_blocks += 1;
                    continue;
                }
                translatable_blocks += 1;
                let cached = if let Some(default) = defaults.translation.as_ref() {
                    let key = build_cache_key(
                        &file_sha256,
                        &raw.id,
                        &raw.text,
                        &effective.target_language,
                        &default.provider_id,
                        &default.model,
                    );
                    lookup_translation(conn, &key)?.is_some()
                } else {
                    false
                };
                if cached {
                    cached_blocks += 1;
                } else {
                    pending_blocks += 1;
                    page_pending += 1;
                    pending_texts.push(raw.text.clone());
                }
            }
            if page_pending > 0 {
                pending_pages += 1;
            }
        }

        let pending_refs: Vec<&str> = pending_texts.iter().map(String::as_str).collect();
        let batch_count = plan_batches(&pending_refs).len() as u64;
        let text_tokens: u64 = pending_texts
            .iter()
            .map(|text| estimate_tokens(text) as u64)
            .sum();
        let estimated_input_tokens = text_tokens + batch_count * 200;
        let estimated_output_tokens = text_tokens;
        let cost_estimate = match (
            prices.translation_input_price_per_million,
            prices.translation_output_price_per_million,
        ) {
            (Some(input_price), Some(output_price)) => {
                let estimated_cost = estimated_input_tokens as f64 / 1_000_000.0 * input_price
                    + estimated_output_tokens as f64 / 1_000_000.0 * output_price;
                Some(CostEstimate {
                    input_tokens: estimated_input_tokens,
                    output_tokens: estimated_output_tokens,
                    input_price_per_million: input_price,
                    output_price_per_million: output_price,
                    estimated_cost,
                    currency: "USD".to_string(),
                })
            }
            _ => None,
        };

        Ok(WholePaperPlan {
            paper_id: paper_id.to_string(),
            target_language: effective.target_language,
            follows_global: effective.follows_global,
            route_configured: route.configured,
            provider_id: route.provider_id,
            provider_label: route.provider_label,
            model: route.model,
            local: route.local,
            cloud: route.cloud,
            deepseek_risk: route.deepseek_risk,
            total_pages: pages.len() as u32,
            scanned_pages,
            total_blocks,
            translatable_blocks,
            cached_blocks,
            pending_blocks,
            skipped_blocks,
            pending_pages,
            estimated_input_tokens,
            estimated_output_tokens,
            cost_estimate,
            message: route.message,
            action: route.action,
            local_ollama: route.local_ollama,
        })
    })
}

struct PreparedPageBlocks {
    page_index: i64,
    scanned_page: bool,
    blocks: Vec<PreparedBlock>,
}

/// Blocking preflight for whole-paper translation: resolve cached entries for
/// every page, apply skip policy, and validate route/disclosure gates once.
pub fn prepare_whole_paper(
    db: &Database,
    paths: &AppPaths,
    secrets: &dyn SecretStore,
    registry: &ProviderRegistry,
    paper_id: &str,
) -> Result<PreparedWholePaper, AppError> {
    if !crate::ids::is_uuid_v7(paper_id) {
        return Err(AppError::validation("paper id 必须是 UUIDv7").with_field("paperId"));
    }
    let file_sha256 = crate::text_cache::lookup_sha256(db, paper_id)?;
    let model = load_cached_model(db, paths, paper_id)?;
    let raw_pages = load_all_pages(&model)?;

    db.with_conn(|conn| {
        let effective = resolve_target_language_for_paper(conn, paper_id)?;
        let defaults = service::load_task_defaults(conn)?;
        let default = defaults.translation.clone();
        let mut scanned_pages = Vec::new();
        let mut total_blocks = 0u32;
        let mut pending_blocks = 0u32;
        let mut page_models: Vec<PreparedPageBlocks> = Vec::with_capacity(raw_pages.len());

        for page in &raw_pages {
            if page.is_scanned {
                scanned_pages.push(page.page_index);
                page_models.push(PreparedPageBlocks {
                    page_index: page.page_index,
                    scanned_page: true,
                    blocks: Vec::new(),
                });
                continue;
            }
            let mut prepared_blocks = Vec::with_capacity(page.blocks.len());
            for raw in &page.blocks {
                total_blocks += 1;
                let policy = policy_for_kind(&raw.kind).ok_or_else(|| {
                    AppError::validation("Text Block kind 不受支持").with_field("textModel")
                })?;
                let source_language = detect_language(&raw.text).to_string();
                let cache_key = default.as_ref().map(|default| {
                    build_cache_key(
                        &file_sha256,
                        &raw.id,
                        &raw.text,
                        &effective.target_language,
                        &default.provider_id,
                        &default.model,
                    )
                });
                let decision = if !policy.translatable {
                    PreparedDecision::Skipped(
                        policy
                            .skip_reason
                            .unwrap_or("该类 Text Block 不翻译")
                            .to_string(),
                    )
                } else if raw.text.trim().is_empty() {
                    PreparedDecision::Skipped("空文本块".to_string())
                } else if is_target_language_block(&raw.text, &effective.target_language) {
                    PreparedDecision::Skipped(target_language_skip_reason(
                        &effective.target_language,
                    ))
                } else if let (Some(key), Some(_)) = (cache_key.as_ref(), default.as_ref()) {
                    match lookup_translation(conn, key)? {
                        Some(entry) => PreparedDecision::Cached(entry.translated_text),
                        None => PreparedDecision::Pending,
                    }
                } else {
                    PreparedDecision::Pending
                };
                if matches!(decision, PreparedDecision::Pending) {
                    pending_blocks += 1;
                }
                prepared_blocks.push(PreparedBlock {
                    id: raw.id.clone(),
                    page_index: page.page_index,
                    text: raw.text.clone(),
                    source_language,
                    decision,
                    cache_key,
                });
            }
            page_models.push(PreparedPageBlocks {
                page_index: page.page_index,
                scanned_page: false,
                blocks: prepared_blocks,
            });
        }

        let (provider_id, provider_label, model_name, local, cloud, runtime) =
            if pending_blocks > 0 {
                let Some(default) = default.as_ref() else {
                    return Err(AppError::validation(
                        "尚未配置翻译默认；请在设置中选择 Provider 与模型",
                    )
                    .with_field("taskDefaults")
                    .with_action("open_settings:providers"));
                };
                let runtime =
                    service::load_provider_runtime(conn, secrets, &default.provider_id).map_err(
                        |err| {
                            if err.kind == ErrorKind::NotFound {
                                AppError::not_found("翻译默认 Provider 不存在；请在设置中重新选择")
                                    .with_provider(default.provider_id.clone())
                                    .with_field("taskDefaults")
                                    .with_action("open_settings:providers")
                            } else {
                                err
                            }
                        },
                    )?;
                registry.preflight_translation(&runtime)?;
                let local = is_ollama(&runtime.config);
                (
                    default.provider_id.clone(),
                    runtime.config.label.clone(),
                    default.model.clone(),
                    local,
                    !local,
                    Some(runtime),
                )
            } else if let Some(default) = default.as_ref() {
                match service::resolve_config(conn, &default.provider_id) {
                    Ok(config) => {
                        let local = is_ollama(&config);
                        (
                            config.id,
                            config.label,
                            default.model.clone(),
                            local,
                            !local,
                            None,
                        )
                    }
                    Err(_) => (
                        default.provider_id.clone(),
                        default.provider_id.clone(),
                        default.model.clone(),
                        false,
                        false,
                        None,
                    ),
                }
            } else {
                (
                    String::new(),
                    String::new(),
                    String::new(),
                    false,
                    false,
                    None,
                )
            };

        let pages = page_models
            .into_iter()
            .map(|page| PreparedTranslation {
                paper_id: paper_id.to_string(),
                page_index: page.page_index,
                file_sha256: file_sha256.clone(),
                target_language: effective.target_language.clone(),
                follows_global: effective.follows_global,
                provider_id: provider_id.clone(),
                provider_label: provider_label.clone(),
                model: model_name.clone(),
                local,
                cloud,
                prompt_version: TRANSLATION_PROMPT_VERSION.to_string(),
                runtime: runtime.clone(),
                scanned_page: page.scanned_page,
                blocks: page.blocks,
                priority: TranslationPriority::Visible,
            })
            .collect::<Vec<_>>();

        Ok(PreparedWholePaper {
            paper_id: paper_id.to_string(),
            target_language: effective.target_language,
            follows_global: effective.follows_global,
            provider_id,
            provider_label,
            model: model_name,
            local,
            cloud,
            prompt_version: TRANSLATION_PROMPT_VERSION.to_string(),
            runtime,
            total_pages: raw_pages.len() as u32,
            total_blocks,
            pending_blocks,
            scanned_pages,
            pages,
        })
    })
}

/// Blocking preflight: load cached Text Blocks, apply hard-skip/target-language
/// policy, resolve cached Translation Entries, and validate the Provider
/// disclosure/opt-in/key gates before any event or provider request.
pub fn prepare_translation(
    db: &Database,
    paths: &AppPaths,
    secrets: &dyn SecretStore,
    registry: &ProviderRegistry,
    request: &TranslatePageRequest,
) -> Result<PreparedTranslation, AppError> {
    if !crate::ids::is_uuid_v7(&request.paper_id) {
        return Err(AppError::validation("paper id 必须是 UUIDv7").with_field("paperId"));
    }
    if request.page_index < 0 {
        return Err(AppError::validation("页码不能为负数").with_field("pageIndex"));
    }
    if let Some(block_ids) = request.block_ids.as_ref() {
        if block_ids.is_empty() {
            return Err(AppError::validation("blockIds 不能为空").with_field("blockIds"));
        }
        let mut seen = BTreeSet::new();
        for id in block_ids {
            if id.trim().is_empty() || !seen.insert(id.as_str()) {
                return Err(
                    AppError::validation("blockIds 包含空值或重复项").with_field("blockIds")
                );
            }
        }
    }

    let file_sha256 = crate::text_cache::lookup_sha256(db, &request.paper_id)?;
    let model = load_cached_model(db, paths, &request.paper_id)?;
    let (scanned_page, raw_blocks) = load_page_blocks(&model, request.page_index)?;

    db.with_conn(|conn| {
        let effective = resolve_target_language_for_paper(conn, &request.paper_id)?;
        let defaults = service::load_task_defaults(conn)?;

        if scanned_page {
            let (provider_id, provider_label, model, local, cloud) =
                match defaults.translation.as_ref() {
                    Some(default) => match service::resolve_config(conn, &default.provider_id) {
                        Ok(config) => (
                            config.id.clone(),
                            config.label.clone(),
                            default.model.clone(),
                            is_ollama(&config),
                            !is_ollama(&config),
                        ),
                        Err(_) => (
                            default.provider_id.clone(),
                            default.provider_id.clone(),
                            default.model.clone(),
                            false,
                            false,
                        ),
                    },
                    None => (String::new(), String::new(), String::new(), false, false),
                };
            return Ok(PreparedTranslation {
                paper_id: request.paper_id.clone(),
                page_index: request.page_index,
                file_sha256,
                target_language: effective.target_language,
                follows_global: effective.follows_global,
                provider_id,
                provider_label,
                model,
                local,
                cloud,
                prompt_version: TRANSLATION_PROMPT_VERSION.to_string(),
                runtime: None,
                scanned_page: true,
                blocks: Vec::new(),
                priority: request.priority,
            });
        }

        let Some(default) = defaults.translation.clone() else {
            return Err(AppError::validation(
                "尚未配置翻译默认；请在设置中选择 Provider 与模型",
            )
            .with_field("taskDefaults")
            .with_action("open_settings:providers"));
        };
        let runtime = service::load_provider_runtime(conn, secrets, &default.provider_id)
            .map_err(|err| {
                if err.kind == ErrorKind::NotFound {
                    AppError::not_found("翻译默认 Provider 不存在；请在设置中重新选择")
                        .with_provider(default.provider_id.clone())
                        .with_field("taskDefaults")
                        .with_action("open_settings:providers")
                } else {
                    err
                }
            })?;
        let config = &runtime.config;
        let local = is_ollama(config);
        let cloud = !local;

        let requested_set: Option<BTreeSet<&str>> = request
            .block_ids
            .as_ref()
            .map(|ids| ids.iter().map(String::as_str).collect());
        if let Some(ids) = requested_set.as_ref() {
            let known: BTreeSet<&str> = raw_blocks.iter().map(|b| b.id.as_str()).collect();
            for id in ids {
                if !known.contains(id) {
                    return Err(AppError::validation(format!(
                        "找不到指定的 Text Block：{id}"
                    ))
                    .with_field("blockIds"));
                }
            }
        }
        let selected: Vec<&RawBlock> = raw_blocks
            .iter()
            .filter(|block| {
                requested_set
                    .as_ref()
                    .map(|ids| ids.contains(block.id.as_str()))
                    .unwrap_or(true)
            })
            .collect();

        let mut prepared_blocks = Vec::with_capacity(selected.len());
        for raw in selected {
            let policy = policy_for_kind(&raw.kind).ok_or_else(|| {
                AppError::validation("Text Block kind 不受支持").with_field("textModel")
            })?;
            let source_language = detect_language(&raw.text).to_string();
            let cache_key = TranslationCacheKey {
                file_sha256: file_sha256.clone(),
                block_id: raw.id.clone(),
                source_text_hash: sha256_hex(&raw.text),
                source_language: source_language.clone(),
                target_language: effective.target_language.clone(),
                provider_id: default.provider_id.clone(),
                model_id: default.model.clone(),
                prompt_version: TRANSLATION_PROMPT_VERSION.to_string(),
                glossary_version: GLOSSARY_VERSION.to_string(),
            };
            let decision = if !policy.translatable {
                PreparedDecision::Skipped(
                    policy
                        .skip_reason
                        .unwrap_or("该类 Text Block 不翻译")
                        .to_string(),
                )
            } else if raw.text.trim().is_empty() {
                PreparedDecision::Skipped("空文本块".to_string())
            } else if is_target_language_block(&raw.text, &effective.target_language) {
                PreparedDecision::Skipped(target_language_skip_reason(
                    &effective.target_language,
                ))
            } else if let Some(entry) = lookup_translation(conn, &cache_key)? {
                PreparedDecision::Cached(entry.translated_text)
            } else {
                PreparedDecision::Pending
            };
            prepared_blocks.push(PreparedBlock {
                id: raw.id.clone(),
                page_index: request.page_index,
                text: raw.text.clone(),
                source_language,
                decision,
                cache_key: Some(cache_key),
            });
        }

        let has_pending = prepared_blocks
            .iter()
            .any(|block| matches!(block.decision, PreparedDecision::Pending));
        if has_pending {
            registry.preflight_translation(&runtime)?;
        }

        Ok(PreparedTranslation {
            paper_id: request.paper_id.clone(),
            page_index: request.page_index,
            file_sha256,
            target_language: effective.target_language,
            follows_global: effective.follows_global,
            provider_id: default.provider_id.clone(),
            provider_label: config.label.clone(),
            model: default.model.clone(),
            local,
            cloud,
            prompt_version: TRANSLATION_PROMPT_VERSION.to_string(),
            runtime: Some(runtime),
            scanned_page: false,
            blocks: prepared_blocks,
            priority: request.priority,
        })
    })
}

#[derive(Default)]
struct RunTracker {
    statuses: HashMap<String, TranslationBlockStatus>,
    cached: HashSet<String>,
}

impl RunTracker {
    fn counts(&self) -> (u32, u32, u32, u32) {
        let mut translated = 0u32;
        let mut skipped = 0u32;
        let mut failed = 0u32;
        for status in self.statuses.values() {
            match status {
                TranslationBlockStatus::Translated => translated += 1,
                TranslationBlockStatus::Skipped => skipped += 1,
                TranslationBlockStatus::Error => failed += 1,
                _ => {}
            }
        }
        let cached = self
            .cached
            .iter()
            .filter(|id| {
                self.statuses.get(*id) == Some(&TranslationBlockStatus::Translated)
            })
            .count() as u32;
        (translated, cached, skipped, failed)
    }
}

#[derive(Clone)]
struct Emitter {
    sink: EventSink,
    tracker: Arc<Mutex<RunTracker>>,
}

impl Emitter {
    fn emit(&self, event: TranslationEvent) {
        (self.sink)(event);
    }

    fn block_queued(&self, block: &PreparedBlock) {
        let status = match &block.decision {
            PreparedDecision::Skipped(_reason) => {
                self.set_status(&block.id, TranslationBlockStatus::Skipped);
                TranslationBlockStatus::Skipped
            }
            PreparedDecision::Cached(_) => {
                self.set_status(&block.id, TranslationBlockStatus::Translated);
                self.tracker
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .cached
                    .insert(block.id.clone());
                TranslationBlockStatus::Translated
            }
            PreparedDecision::Pending => {
                self.set_status(&block.id, TranslationBlockStatus::Queued);
                TranslationBlockStatus::Queued
            }
        };
        let translated_text = match &block.decision {
            PreparedDecision::Cached(text) => Some(text.clone()),
            _ => None,
        };
        let skip_reason = match &block.decision {
            PreparedDecision::Skipped(reason) => Some(reason.clone()),
            _ => None,
        };
        self.emit(TranslationEvent::Block {
            block_id: block.id.clone(),
            page_index: block.page_index,
            status,
            translated_text,
            skip_reason,
            error: None,
            cached: match &block.decision {
                PreparedDecision::Cached(_) => Some(true),
                _ => None,
            },
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn block_status(
        &self,
        block_id: &str,
        page_index: i64,
        status: TranslationBlockStatus,
        translated_text: Option<String>,
        skip_reason: Option<String>,
        error: Option<AppError>,
        cached: Option<bool>,
    ) {
        self.set_status(block_id, status);
        if cached == Some(true) {
            self.tracker
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .cached
                .insert(block_id.to_string());
        }
        self.emit(TranslationEvent::Block {
            block_id: block_id.to_string(),
            page_index,
            status,
            translated_text,
            skip_reason,
            error,
            cached,
        });
    }

    fn set_status(&self, block_id: &str, status: TranslationBlockStatus) {
        self.tracker
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .statuses
            .insert(block_id.to_string(), status);
    }
}

#[derive(Clone)]
struct RunMeta {
    paper_id: String,
    page_index: i64,
    target_language: String,
    provider_id: String,
    provider_label: String,
    model: String,
    local: bool,
    cloud: bool,
    prompt_version: String,
    priority: TranslationPriority,
}

#[derive(Clone)]
struct PendingWork {
    id: String,
    page_index: i64,
    source_language: String,
    protected: ProtectedText,
    cache_key: TranslationCacheKey,
}

fn cancelled_error() -> AppError {
    AppError::cancelled("翻译已取消").with_retryable(false)
}

fn validation_error(provider_id: &str, reason: &str) -> AppError {
    AppError::provider_request(format!(
        "Provider {provider_id} 翻译响应校验失败：{reason}"
    ))
    .with_provider(provider_id.to_string())
    .with_retryable(false)
    .with_action("retry")
}

fn placeholder_error(provider_id: &str, reason: &str) -> AppError {
    AppError::provider_request(format!(
        "Provider {provider_id} 占位符令牌校验失败：{reason}"
    ))
    .with_provider(provider_id.to_string())
    .with_retryable(false)
    .with_action("retry")
}

async fn persist_translation(
    db: Arc<Database>,
    db_generation: u64,
    paper_id: String,
    page_index: i64,
    key: TranslationCacheKey,
    text: String,
) {
    let result = tokio::task::spawn_blocking(move || {
        db.with_conn_if_generation(db_generation, |conn| {
            store_translation(conn, &paper_id, page_index, &key, &text)
        })
    })
    .await;
    match result {
        Ok(Ok(_)) => {}
        Ok(Err(err)) => {
            crate::logging::log_event(
                log::Level::Warn,
                "translation_cache_write_failed",
                &[("error_kind", err.kind.as_str())],
            );
        }
        Err(_) => {
            crate::logging::log_event(
                log::Level::Warn,
                "translation_cache_write_failed",
                &[("error_kind", "internal")],
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_batch(
    emitter: Emitter,
    concurrency: Arc<TranslationConcurrency>,
    executor: Arc<dyn BatchTranslationExecutor>,
    meta: RunMeta,
    db: Arc<Database>,
    db_generation: u64,
    cancel: CancellationToken,
    work: Vec<PendingWork>,
) {
    if work.is_empty() {
        return;
    }
    if cancel.is_cancelled() {
        let err = cancelled_error();
        for block in &work {
            emitter.block_status(
                &block.id,
                block.page_index,
                TranslationBlockStatus::Error,
                None,
                None,
                Some(err.clone()),
                None,
            );
        }
        return;
    }
    for block in &work {
        emitter.block_status(
            &block.id,
            block.page_index,
            TranslationBlockStatus::Loading,
            None,
            None,
            None,
            None,
        );
    }

    let mut remaining = work;
    let mut attempt = 1usize;
    loop {
        if remaining.is_empty() {
            break;
        }
        if cancel.is_cancelled() {
            let err = cancelled_error();
            for block in &remaining {
                emitter.block_status(
                    &block.id,
                    block.page_index,
                    TranslationBlockStatus::Error,
                    None,
                    None,
                    Some(err.clone()),
                    None,
                );
            }
            break;
        }

        let source_language = remaining
            .first()
            .map(|block| block.source_language.clone());
        let request = TranslationRequest {
            model: meta.model.clone(),
            target_language: meta.target_language.clone(),
            source_language,
            context_prefix: None,
            blocks: remaining
                .iter()
                .map(|block| TranslationBlock {
                    block_id: block.id.clone(),
                    text: block.protected.protected.clone(),
                })
                .collect(),
        };

        let permit: Result<PriorityPermit, AppError> = tokio::select! {
            _ = cancel.cancelled() => Err(cancelled_error()),
            permit = concurrency.acquire(meta.local, meta.priority) => permit,
        };
        let permit = match permit {
            Ok(permit) => permit,
            Err(err) => {
                for block in &remaining {
                    emitter.block_status(
                        &block.id,
                        block.page_index,
                        TranslationBlockStatus::Error,
                        None,
                        None,
                        Some(err.clone()),
                        None,
                    );
                }
                break;
            }
        };

        enum BatchOutcome {
            Result(Result<PartialTranslationResult, AppError>),
            Preempted,
        }
        let outcome = tokio::select! {
            _ = cancel.cancelled() => BatchOutcome::Result(Err(cancelled_error())),
            _ = permit.preempted.cancelled(), if permit.is_prefetch => BatchOutcome::Preempted,
            result = executor.translate_partial(request) => BatchOutcome::Result(result),
        };
        drop(permit);

        match outcome {
            BatchOutcome::Preempted => {
                // Yield low-priority prefetch back to queued so visible-page
                // translation can take the single local concurrency slot.
                for block in &remaining {
                    emitter.block_status(
                        &block.id,
                        block.page_index,
                        TranslationBlockStatus::Queued,
                        None,
                        None,
                        None,
                        None,
                    );
                }
                break;
            }
            BatchOutcome::Result(Err(err)) => {
                for block in &remaining {
                    emitter.block_status(
                        &block.id,
                        block.page_index,
                        TranslationBlockStatus::Error,
                        None,
                        None,
                        Some(err.clone()),
                        None,
                    );
                }
                break;
            }
            BatchOutcome::Result(Ok(partial)) => {
                if db.generation() != db_generation {
                    // A backup restore replaced the Library while this request
                    // was in flight; never emit or cache into the new DB.
                    break;
                }
                let mut retry_blocks: Vec<PendingWork> = Vec::new();
                let mut retry_reason: Option<String> = None;
                let structural_error = partial.structural_error.clone();
                let has_invalid_expected = remaining.iter().any(|block| {
                    partial.invalid_ids.iter().any(|invalid| invalid == &block.id)
                        || !partial.translations.contains_key(&block.id)
                });
                if structural_error.is_none()
                    && !partial.unknown_ids.is_empty()
                    && !has_invalid_expected
                {
                    // Unknown IDs are a validation failure even when every
                    // expected ID is present: retry the whole batch before
                    // rendering or caching anything from this response.
                    let reason = format!(
                        "响应包含未知 blockId：{}",
                        partial.unknown_ids.join(", ")
                    );
                    if attempt >= MAX_VALIDATION_ATTEMPTS {
                        let err = validation_error(&meta.provider_id, &reason);
                        for block in &remaining {
                            emitter.block_status(
                                &block.id,
                                block.page_index,
                                TranslationBlockStatus::Error,
                                None,
                                None,
                                Some(err.clone()),
                                None,
                            );
                        }
                        break;
                    }
                    attempt += 1;
                    continue;
                }
                for block in remaining {
                    let id = &block.id;
                    if structural_error.is_some()
                        || partial.invalid_ids.iter().any(|invalid| invalid == id)
                        || !partial.translations.contains_key(id)
                    {
                        if retry_reason.is_none() {
                            retry_reason = structural_error.clone().or_else(|| {
                                partial
                                    .reasons
                                    .get(id)
                                    .cloned()
                                    .or_else(|| Some("响应缺少部分 blockId".to_string()))
                            });
                        }
                        retry_blocks.push(block);
                        continue;
                    }
                    let raw_translation = &partial.translations[id];
                    match restore_placeholders(raw_translation, &block.protected) {
                        Ok(restored) if !restored.trim().is_empty() => {
                            persist_translation(
                                Arc::clone(&db),
                                db_generation,
                                meta.paper_id.clone(),
                                meta.page_index,
                                block.cache_key.clone(),
                                restored.clone(),
                            )
                            .await;
                            emitter.block_status(
                                &block.id,
                                block.page_index,
                                TranslationBlockStatus::Translated,
                                Some(restored),
                                None,
                                None,
                                Some(false),
                            );
                        }
                        Ok(_) => {
                            let err = validation_error(&meta.provider_id, "译文为空白");
                            emitter.block_status(
                                &block.id,
                                block.page_index,
                                TranslationBlockStatus::Error,
                                None,
                                None,
                                Some(err),
                                None,
                            );
                        }
                        Err(err) => {
                            let app_error =
                                placeholder_error(&meta.provider_id, &err.to_string());
                            emitter.block_status(
                                &block.id,
                                block.page_index,
                                TranslationBlockStatus::Error,
                                None,
                                None,
                                Some(app_error),
                                None,
                            );
                        }
                    }
                }

                if retry_blocks.is_empty() {
                    break;
                }
                if attempt >= MAX_VALIDATION_ATTEMPTS {
                    let reason = retry_reason.unwrap_or_else(|| "响应无效".to_string());
                    let err = validation_error(&meta.provider_id, &reason);
                    for block in &retry_blocks {
                        emitter.block_status(
                            &block.id,
                            block.page_index,
                            TranslationBlockStatus::Error,
                            None,
                            None,
                            Some(err.clone()),
                            None,
                        );
                    }
                    break;
                }
                attempt += 1;
                remaining = retry_blocks;
            }
        }
    }
}

async fn run_page_blocks(
    prepared: &PreparedTranslation,
    emitter: Emitter,
    db: Arc<Database>,
    db_generation: u64,
    executor: Option<Arc<dyn BatchTranslationExecutor>>,
    concurrency: Arc<TranslationConcurrency>,
    cancel: CancellationToken,
) -> Result<(), AppError> {
    let meta = RunMeta {
        paper_id: prepared.paper_id.clone(),
        page_index: prepared.page_index,
        target_language: prepared.target_language.clone(),
        provider_id: prepared.provider_id.clone(),
        provider_label: prepared.provider_label.clone(),
        model: prepared.model.clone(),
        local: prepared.local,
        cloud: prepared.cloud,
        prompt_version: prepared.prompt_version.clone(),
        priority: prepared.priority,
    };

    let mut pending: Vec<PendingWork> = Vec::new();
    for block in &prepared.blocks {
        emitter.block_queued(block);
        if matches!(block.decision, PreparedDecision::Pending) {
            let Some(cache_key) = block.cache_key.clone() else {
                continue;
            };
            pending.push(PendingWork {
                id: block.id.clone(),
                page_index: block.page_index,
                source_language: block.source_language.clone(),
                protected: protect_inline_markers(&block.text),
                cache_key,
            });
        }
    }

    let texts: Vec<&str> = pending
        .iter()
        .map(|block| block.protected.protected.as_str())
        .collect();
    let ranges = plan_batches(&texts);
    let batches: Vec<Vec<PendingWork>> = ranges
        .into_iter()
        .map(|(start, end)| pending[start..end].to_vec())
        .collect();

    if !batches.is_empty() {
        let executor = executor.ok_or_else(|| {
            AppError::internal("translation executor missing for pending blocks")
        })?;
        let limit = concurrency.limit_for(meta.local).max(1);
        stream::iter(batches)
            .map(|batch| {
                let emitter = Emitter {
                    sink: Arc::clone(&emitter.sink),
                    tracker: Arc::clone(&emitter.tracker),
                };
                let concurrency = Arc::clone(&concurrency);
                let executor = Arc::clone(&executor);
                let meta = meta.clone();
                let db = Arc::clone(&db);
                let cancel = cancel.clone();
                async move {
                    run_batch(
                        emitter,
                        concurrency,
                        executor,
                        meta,
                        db,
                        db_generation,
                        cancel,
                        batch,
                    )
                    .await;
                }
            })
            .buffer_unordered(limit)
            .for_each(|_| async {})
            .await;
    }
    Ok(())
}

/// Execute a prepared translation run. Emits `Completed` before returning.
pub async fn execute_translation(
    prepared: PreparedTranslation,
    jobs: Arc<JobRegistry>,
    db: Arc<Database>,
    executor: Option<Arc<dyn BatchTranslationExecutor>>,
    concurrency: Arc<TranslationConcurrency>,
    sink: EventSink,
) -> Result<TranslationRunSummary, AppError> {
    if prepared.scanned_page {
        let job_id = crate::ids::new_uuid_v7();
        let summary = TranslationRunSummary {
            job_id: job_id.clone(),
            provider_id: prepared.provider_id.clone(),
            provider_label: prepared.provider_label.clone(),
            model: prepared.model.clone(),
            target_language: prepared.target_language.clone(),
            scanned_page: true,
            total_blocks: 0,
            translated_count: 0,
            cached_count: 0,
            skipped_count: 0,
            failed_count: 0,
            cancelled: false,
        };
        (sink)(TranslationEvent::Completed {
            job_id,
            total_blocks: 0,
            translated_count: 0,
            cached_count: 0,
            skipped_count: 0,
            failed_count: 0,
            cancelled: false,
            scanned_page: true,
        });
        return Ok(summary);
    }

    let registration =
        jobs.register_for_provider_and_paper(&prepared.provider_id, &prepared.paper_id);
    let job_id = registration.job_id.clone();
    let cancel = registration.token.clone();
    let db_generation = db.generation();
    let meta = RunMeta {
        paper_id: prepared.paper_id.clone(),
        page_index: prepared.page_index,
        target_language: prepared.target_language.clone(),
        provider_id: prepared.provider_id.clone(),
        provider_label: prepared.provider_label.clone(),
        model: prepared.model.clone(),
        local: prepared.local,
        cloud: prepared.cloud,
        prompt_version: prepared.prompt_version.clone(),
        priority: prepared.priority,
    };
    let tracker = Arc::new(Mutex::new(RunTracker::default()));
    let emitter = Emitter {
        sink,
        tracker: Arc::clone(&tracker),
    };

    emitter.emit(TranslationEvent::Started {
        job_id: job_id.clone(),
        provider_id: meta.provider_id.clone(),
        provider_label: meta.provider_label.clone(),
        model: meta.model.clone(),
        local: meta.local,
        cloud: meta.cloud,
        target_language: meta.target_language.clone(),
        prompt_version: meta.prompt_version.clone(),
    });

    run_page_blocks(
        &prepared,
        emitter.clone(),
        Arc::clone(&db),
        db_generation,
        executor,
        Arc::clone(&concurrency),
        cancel.clone(),
    )
    .await?;

    jobs.finish(&job_id);
    let cancelled = cancel.is_cancelled();
    let (translated_count, cached_count, skipped_count, failed_count) = {
        let tracker = tracker
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        tracker.counts()
    };
    let summary = TranslationRunSummary {
        job_id: job_id.clone(),
        provider_id: meta.provider_id.clone(),
        provider_label: meta.provider_label.clone(),
        model: meta.model.clone(),
        target_language: meta.target_language.clone(),
        scanned_page: false,
        total_blocks: prepared.blocks.len() as u32,
        translated_count,
        cached_count,
        skipped_count,
        failed_count,
        cancelled,
    };
    emitter.emit(TranslationEvent::Completed {
        job_id,
        total_blocks: summary.total_blocks,
        translated_count,
        cached_count,
        skipped_count,
        failed_count,
        cancelled,
        scanned_page: false,
    });
    Ok(summary)
}

/// Execute a prepared whole-paper run sequentially page by page under one
/// cancellable/pausable job. Completed blocks persist as Translation Entries
/// immediately, so a later run resumes from cache without repeating requests.
pub async fn execute_whole_paper(
    prepared: PreparedWholePaper,
    jobs: Arc<JobRegistry>,
    db: Arc<Database>,
    executor: Option<Arc<dyn BatchTranslationExecutor>>,
    concurrency: Arc<TranslationConcurrency>,
    sink: WholePaperEventSink,
) -> Result<WholePaperSummary, AppError> {
    let registration = if prepared.provider_id.is_empty() {
        jobs.register_for_paper(&prepared.paper_id)
    } else {
        jobs.register_for_provider_and_paper(&prepared.provider_id, &prepared.paper_id)
    };
    let job_id = registration.job_id.clone();
    let cancel = registration.token.clone();
    let paused = Arc::clone(&registration.paused);
    let db_generation = db.generation();

    (sink)(WholePaperEvent::Started {
        job_id: job_id.clone(),
        provider_id: prepared.provider_id.clone(),
        provider_label: prepared.provider_label.clone(),
        model: prepared.model.clone(),
        local: prepared.local,
        cloud: prepared.cloud,
        target_language: prepared.target_language.clone(),
        prompt_version: prepared.prompt_version.clone(),
        total_pages: prepared.total_pages,
        total_blocks: prepared.total_blocks,
        pending_blocks: prepared.pending_blocks,
    });

    let mut translated_total = 0u32;
    let mut cached_total = 0u32;
    let mut skipped_total = 0u32;
    let mut failed_total = 0u32;

    for page in &prepared.pages {
        if cancel.is_cancelled() || db.generation() != db_generation {
            break;
        }
        (sink)(WholePaperEvent::PageStarted {
            job_id: job_id.clone(),
            page_index: page.page_index,
        });
        if page.scanned_page {
            (sink)(WholePaperEvent::PageCompleted {
                page_index: page.page_index,
                total_blocks: 0,
                translated_count: 0,
                cached_count: 0,
                skipped_count: 0,
                failed_count: 0,
                scanned_page: true,
                cancelled: false,
            });
            continue;
        }

        let tracker = Arc::new(Mutex::new(RunTracker::default()));
        let sink_for_blocks = Arc::clone(&sink);
        let block_sink: EventSink = Arc::new(move |event: TranslationEvent| {
            if let TranslationEvent::Block {
                block_id,
                page_index,
                status,
                translated_text,
                skip_reason,
                error,
                cached,
            } = event
            {
                (sink_for_blocks)(WholePaperEvent::Block {
                    block_id,
                    page_index,
                    status,
                    translated_text,
                    skip_reason,
                    error,
                    cached,
                });
            }
        });
        let emitter = Emitter {
            sink: block_sink,
            tracker: Arc::clone(&tracker),
        };
        run_page_blocks(
            page,
            emitter,
            Arc::clone(&db),
            db_generation,
            executor.clone(),
            Arc::clone(&concurrency),
            cancel.clone(),
        )
        .await?;
        let (translated_count, cached_count, skipped_count, failed_count) = {
            let tracker = tracker
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            tracker.counts()
        };
        translated_total += translated_count;
        cached_total += cached_count;
        skipped_total += skipped_count;
        failed_total += failed_count;
        let page_cancelled = cancel.is_cancelled();
        (sink)(WholePaperEvent::PageCompleted {
            page_index: page.page_index,
            total_blocks: page.blocks.len() as u32,
            translated_count,
            cached_count,
            skipped_count,
            failed_count,
            scanned_page: false,
            cancelled: page_cancelled,
        });
        if page_cancelled {
            break;
        }
    }

    let was_paused = paused.load(Ordering::SeqCst);
    let was_cancelled = cancel.is_cancelled() && !was_paused;
    jobs.finish(&job_id);
    let summary = WholePaperSummary {
        job_id: job_id.clone(),
        provider_id: prepared.provider_id.clone(),
        provider_label: prepared.provider_label.clone(),
        model: prepared.model.clone(),
        target_language: prepared.target_language.clone(),
        total_pages: prepared.total_pages,
        translated_count: translated_total,
        cached_count: cached_total,
        skipped_count: skipped_total,
        failed_count: failed_total,
        scanned_pages: prepared.scanned_pages.clone(),
        paused: was_paused,
        cancelled: was_cancelled,
    };
    (sink)(WholePaperEvent::Completed {
        job_id,
        total_pages: summary.total_pages,
        translated_count: translated_total,
        cached_count: cached_total,
        skipped_count: skipped_total,
        failed_count: failed_total,
        scanned_pages: prepared.scanned_pages.clone(),
        paused: was_paused,
        cancelled: was_cancelled,
    });
    Ok(summary)
}
