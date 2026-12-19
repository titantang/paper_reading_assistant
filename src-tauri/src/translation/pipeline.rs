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
    ProviderRuntime, TranslationBlock, TranslationRequest,
};
use crate::translation::batch::plan_batches;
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
use std::sync::{Arc, Mutex};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio_util::sync::CancellationToken;

pub const MAX_VALIDATION_ATTEMPTS: usize = 2;
pub const CLOUD_CONCURRENCY_LIMIT: usize = 2;
pub const LOCAL_CONCURRENCY_LIMIT: usize = 1;
pub const GLOSSARY_VERSION: &str = "";

/// Process-wide translation concurrency limiter. Cloud Providers allow up to
/// two in-flight batch requests; local Ollama allows one (spec ranges: cloud
/// 2–3, local 1–2). Permits are shared across page jobs and prefetch jobs.
pub struct TranslationConcurrency {
    cloud: Arc<Semaphore>,
    local: Arc<Semaphore>,
    cloud_limit: usize,
    local_limit: usize,
}

impl TranslationConcurrency {
    pub fn new(cloud_limit: usize, local_limit: usize) -> Self {
        let cloud_limit = cloud_limit.max(1);
        let local_limit = local_limit.max(1);
        Self {
            cloud: Arc::new(Semaphore::new(cloud_limit)),
            local: Arc::new(Semaphore::new(local_limit)),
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

    async fn acquire(&self, local: bool) -> Result<OwnedSemaphorePermit, AppError> {
        let semaphore = if local {
            &self.local
        } else {
            &self.cloud
        };
        semaphore
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| AppError::internal("translation concurrency limiter closed"))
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
    Ok((false, blocks))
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
            }),
        }
    }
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
    paper_id: String,
    page_index: i64,
    key: TranslationCacheKey,
    text: String,
) {
    let result = tokio::task::spawn_blocking(move || {
        db.with_conn(|conn| store_translation(conn, &paper_id, page_index, &key, &text))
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

async fn run_batch(
    emitter: Emitter,
    concurrency: Arc<TranslationConcurrency>,
    executor: Arc<dyn BatchTranslationExecutor>,
    meta: RunMeta,
    db: Arc<Database>,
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

        let permit: Result<OwnedSemaphorePermit, AppError> = tokio::select! {
            _ = cancel.cancelled() => Err(cancelled_error()),
            permit = concurrency.acquire(meta.local) => permit,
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

        let outcome = tokio::select! {
            _ = cancel.cancelled() => Err(cancelled_error()),
            result = executor.translate_partial(request) => result,
        };
        drop(permit);

        match outcome {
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
            Ok(partial) => {
                let mut retry_blocks: Vec<PendingWork> = Vec::new();
                let mut retry_reason: Option<String> = None;
                let structural_error = partial.structural_error.clone();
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

    let registration = jobs.register_for_provider(&prepared.provider_id);
    let job_id = registration.job_id.clone();
    let cancel = registration.token.clone();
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
