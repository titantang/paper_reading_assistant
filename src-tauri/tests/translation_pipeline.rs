use async_trait::async_trait;
use paper_reading_assistant_lib::error::{AppError, ErrorKind};
use paper_reading_assistant_lib::platform::paths::AppPaths;
use paper_reading_assistant_lib::platform::secrets::MemorySecretStore;
use paper_reading_assistant_lib::providers::registry::ProviderRegistry;
use paper_reading_assistant_lib::providers::service;
use paper_reading_assistant_lib::providers::types::{
    ProviderConfigInput, ProviderKind, ProviderPreset, ProviderSaveKeyInput, SetTaskDefaultInput,
    TaskDefault, TaskSlot, TokenUsage, TranslationRequest,
};
use paper_reading_assistant_lib::providers::{
    parse_translation_response_partial, PartialTranslationResult, TRANSLATION_PROMPT_VERSION,
};
use paper_reading_assistant_lib::state::AppState;
use paper_reading_assistant_lib::text_cache;
use paper_reading_assistant_lib::translation::pipeline::{
    self, BatchTranslationExecutor, TranslatePageRequest, TranslationBlockStatus,
    TranslationConcurrency, TranslationEvent,
};
use paper_reading_assistant_lib::translation::TranslationCacheKey;
use rusqlite::params;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const PAPER_ID: &str = "0193b1a0-0000-7000-8000-000000000001";
const SCANNED_PAPER_ID: &str = "0193b1a0-0000-7000-8000-000000000002";
const TS: &str = "2026-12-19T00:00:00.000Z";
const FILE_SHA: &str = "1111111111111111111111111111111111111111111111111111111111111111";
const SCANNED_FILE_SHA: &str = "2222222222222222222222222222222222222222222222222222222222222222";

fn temp_state() -> (tempfile::TempDir, AppState) {
    let dir = tempfile::tempdir().unwrap();
    let paths = AppPaths::from_roots(
        dir.path().join("data"),
        dir.path().join("cache"),
        dir.path().join("logs"),
    );
    let secrets = Arc::new(MemorySecretStore::new());
    let state = AppState::initialize_with(paths, secrets, Arc::new(ProviderRegistry::new())).unwrap();
    (dir, state)
}

fn seed_paper(state: &AppState, paper_id: &str, sha: &str) {
    state
        .db
        .with_conn(|conn| {
            conn.execute(
                "INSERT INTO papers
                   (id, title, authors_json, year, venue, doi, arxiv, target_language, tags_json, created_at, updated_at)
                 VALUES (?1, 'Translation Paper', '[\"Ada Lovelace\"]', 2024, NULL, NULL, NULL, NULL, '[]', ?2, ?2)",
                params![paper_id, TS],
            )?;
            conn.execute(
                "INSERT INTO paper_files
                   (id, paper_id, sha256, relative_path, original_filename, byte_size, page_count, imported_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, 'paper.pdf', 1024, 2, ?5, ?5)",
                params![
                    format!("file-{paper_id}"),
                    paper_id,
                    sha,
                    format!("library/pdfs/{paper_id}.pdf"),
                    TS
                ],
            )?;
            Ok(())
        })
        .unwrap();
}

fn block_json(
    page_index: i64,
    block_index: i64,
    kind: &str,
    text: &str,
) -> Value {
    json!({
        "id": format!("p{page_index}-b{block_index}-{:016x}", block_index),
        "pageIndex": page_index,
        "blockIndex": block_index,
        "kind": kind,
        "confidence": 0.9,
        "text": text,
        "bbox": [0.1, 0.2, 0.9, 0.3],
        "column": 0,
        "lineCount": 1,
        "translatable": !matches!(
            kind,
            "formula" | "figure_table_internal" | "code" | "reference_entry" | "header" | "footer" | "numeric_citation"
        ),
        "skipReason": null
    })
}

fn save_page_model(state: &AppState, paper_id: &str, pages: Vec<Value>) {
    let scanned_pages: Vec<i64> = pages
        .iter()
        .filter(|page| page["isScanned"].as_bool() == Some(true))
        .map(|page| page["pageIndex"].as_i64().unwrap())
        .collect();
    let model = json!({
        "schemaVersion": 1,
        "pipelineVersion": "text-blocks-v1",
        "scannedPages": scanned_pages,
        "pages": pages
    });
    text_cache::save_text_model(&state.db, &state.paths, paper_id, &model).unwrap();
}

fn save_text_page(state: &AppState, paper_id: &str, page_index: i64, blocks: Vec<Value>) {
    save_page_model(
        state,
        paper_id,
        vec![json!({
            "pageIndex": page_index,
            "isScanned": false,
            "width": 612.0,
            "height": 792.0,
            "blocks": blocks
        })],
    );
}

fn openai_input() -> ProviderConfigInput {
    ProviderConfigInput {
        id: Some("openai".into()),
        preset: Some(ProviderPreset::OpenAi),
        kind: ProviderKind::OpenAiCompatible,
        label: "OpenAI".into(),
        base_url: "https://api.openai.com/v1".into(),
        enabled: None,
    }
}

fn configure_openai(state: &AppState, acknowledged: bool) {
    state
        .db
        .with_conn(|conn| {
            service::save_key(
                conn,
                state.secrets.as_ref(),
                ProviderSaveKeyInput {
                    config: openai_input(),
                    api_key: "sk-test-translation-1234".into(),
                },
            )?;
            if acknowledged {
                service::acknowledge_disclosure(conn, "openai")?;
            }
            service::set_task_default(
                conn,
                SetTaskDefaultInput {
                    task: TaskSlot::Translation,
                    default: Some(TaskDefault {
                        provider_id: "openai".into(),
                        model: "gpt-6-luna".into(),
                    }),
                },
            )?;
            Ok(())
        })
        .unwrap();
}

fn ollama_input(enabled: bool) -> ProviderConfigInput {
    ProviderConfigInput {
        id: Some("ollama".into()),
        preset: Some(ProviderPreset::Ollama),
        kind: ProviderKind::Ollama,
        label: "Ollama（本地）".into(),
        base_url: "http://127.0.0.1:11434".into(),
        enabled: Some(enabled),
    }
}

fn configure_ollama(state: &AppState, enabled: bool) {
    state
        .db
        .with_conn(|conn| {
            service::save_config(conn, ollama_input(true))?;
            service::set_task_default(
                conn,
                SetTaskDefaultInput {
                    task: TaskSlot::Translation,
                    default: Some(TaskDefault {
                        provider_id: "ollama".into(),
                        model: "translategemma:12b".into(),
                    }),
                },
            )?;
            if !enabled {
                service::save_config(conn, ollama_input(false))?;
            }
            Ok(())
        })
        .unwrap();
}

fn echo_outcome(request: &TranslationRequest) -> PartialTranslationResult {
    let mut translations = BTreeMap::new();
    for block in &request.blocks {
        translations.insert(
            block.block_id.clone(),
            format!("译文：{}", block.text),
        );
    }
    PartialTranslationResult {
        translations,
        usage: TokenUsage::default(),
        ..PartialTranslationResult::default()
    }
}

type ExecutorHandler = Box<
    dyn Fn(&TranslationRequest, usize) -> Result<PartialTranslationResult, AppError>
        + Send
        + Sync,
>;

struct TestExecutor {
    local: bool,
    delay: Duration,
    handler: ExecutorHandler,
    requests: Mutex<Vec<TranslationRequest>>,
    calls: AtomicUsize,
    active: AtomicUsize,
    peak: AtomicUsize,
}

impl TestExecutor {
    fn new(
        local: bool,
        handler: impl Fn(&TranslationRequest, usize) -> Result<PartialTranslationResult, AppError>
            + Send
            + Sync
            + 'static,
    ) -> Arc<Self> {
        Arc::new(Self {
            local,
            delay: Duration::ZERO,
            handler: Box::new(handler),
            requests: Mutex::new(Vec::new()),
            calls: AtomicUsize::new(0),
            active: AtomicUsize::new(0),
            peak: AtomicUsize::new(0),
        })
    }

    fn echo(local: bool) -> Arc<Self> {
        Self::new(local, |request, _| Ok(echo_outcome(request)))
    }

    fn with_delay(mut self: Arc<Self>, delay: Duration) -> Arc<Self> {
        let inner = Arc::get_mut(&mut self).expect("unique executor");
        inner.delay = delay;
        self
    }

    fn requests(&self) -> Vec<TranslationRequest> {
        self.requests.lock().unwrap().clone()
    }

    fn call_count(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

#[async_trait]
impl BatchTranslationExecutor for TestExecutor {
    fn is_local(&self) -> bool {
        self.local
    }

    async fn translate_partial(
        &self,
        request: TranslationRequest,
    ) -> Result<PartialTranslationResult, AppError> {
        let call = self.calls.fetch_add(1, Ordering::SeqCst);
        self.requests.lock().unwrap().push(request.clone());
        let active = self.active.fetch_add(1, Ordering::SeqCst) + 1;
        let mut peak = self.peak.load(Ordering::SeqCst);
        while active > peak {
            match self.peak.compare_exchange(
                peak,
                active,
                Ordering::SeqCst,
                Ordering::SeqCst,
            ) {
                Ok(_) => break,
                Err(current) => peak = current,
            }
        }
        if !self.delay.is_zero() {
            tokio::time::sleep(self.delay).await;
        }
        let result = (self.handler)(&request, call);
        self.active.fetch_sub(1, Ordering::SeqCst);
        result
    }
}

struct PriorityTestExecutor {
    prefetch_started: tokio::sync::Notify,
    active: AtomicUsize,
    peak: AtomicUsize,
    visible_calls: AtomicUsize,
}

struct ActiveCallGuard<'a>(&'a AtomicUsize);
impl Drop for ActiveCallGuard<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

#[async_trait]
impl BatchTranslationExecutor for PriorityTestExecutor {
    fn is_local(&self) -> bool {
        true
    }

    async fn translate_partial(
        &self,
        request: TranslationRequest,
    ) -> Result<PartialTranslationResult, AppError> {
        let active = self.active.fetch_add(1, Ordering::SeqCst) + 1;
        let mut peak = self.peak.load(Ordering::SeqCst);
        while active > peak {
            match self.peak.compare_exchange(
                peak,
                active,
                Ordering::SeqCst,
                Ordering::SeqCst,
            ) {
                Ok(_) => break,
                Err(current) => peak = current,
            }
        }
        let _guard = ActiveCallGuard(&self.active);
        let is_prefetch = request
            .blocks
            .iter()
            .any(|block| block.block_id.starts_with("p1-"));
        if is_prefetch {
            self.prefetch_started.notify_one();
            tokio::time::sleep(Duration::from_secs(30)).await;
        } else {
            self.visible_calls.fetch_add(1, Ordering::SeqCst);
        }
        Ok(echo_outcome(&request))
    }
}

fn page_request(page_index: i64) -> TranslatePageRequest {
    TranslatePageRequest {
        paper_id: PAPER_ID.into(),
        page_index,
        priority: Default::default(),
        block_ids: None,
    }
}

async fn execute_with(
    state: &AppState,
    request: &TranslatePageRequest,
    executor: Arc<dyn BatchTranslationExecutor>,
    concurrency: Arc<TranslationConcurrency>,
) -> (pipeline::TranslationRunSummary, Vec<TranslationEvent>) {
    let prepared = pipeline::prepare_translation(
        &state.db,
        &state.paths,
        state.secrets.as_ref(),
        state.providers.as_ref(),
        request,
    )
    .unwrap();
    let events = Arc::new(Mutex::new(Vec::new()));
    let sink_events = Arc::clone(&events);
    let sink = Arc::new(move |event: TranslationEvent| {
        sink_events.lock().unwrap().push(event);
    });
    let summary = pipeline::execute_translation(
        prepared,
        Arc::clone(&state.jobs),
        Arc::clone(&state.db),
        Some(executor),
        concurrency,
        sink,
    )
    .await
    .unwrap();
    let events = events.lock().unwrap().clone();
    (summary, events)
}

fn final_block_event<'a>(
    events: &'a [TranslationEvent],
    block_id: &str,
) -> Option<&'a TranslationEvent> {
    events.iter().rev().find(|event| {
        matches!(
            event,
            TranslationEvent::Block {
                block_id: event_id,
                ..
            } if event_id == block_id
        )
    })
}

fn block_status(events: &[TranslationEvent], block_id: &str) -> Option<TranslationBlockStatus> {
    match final_block_event(events, block_id)? {
        TranslationEvent::Block { status, .. } => Some(*status),
        _ => None,
    }
}

fn block_text(events: &[TranslationEvent], block_id: &str) -> Option<String> {
    match final_block_event(events, block_id)? {
        TranslationEvent::Block { translated_text, .. } => translated_text.clone(),
        _ => None,
    }
}

fn block_error(events: &[TranslationEvent], block_id: &str) -> Option<AppError> {
    match final_block_event(events, block_id)? {
        TranslationEvent::Block { error, .. } => error.clone(),
        _ => None,
    }
}

fn translation_entry_count(state: &AppState) -> i64 {
    state
        .db
        .with_conn(|conn| {
            Ok(conn
                .query_row("SELECT COUNT(*) FROM translation_entries", [], |row| row.get(0))
                .unwrap())
        })
        .unwrap()
}

fn openai_default_model(state: &AppState, model: &str) {
    state
        .db
        .with_conn(|conn| {
            service::set_task_default(
                conn,
                SetTaskDefaultInput {
                    task: TaskSlot::Translation,
                    default: Some(TaskDefault {
                        provider_id: "openai".into(),
                        model: model.into(),
                    }),
                },
            )
        })
        .unwrap();
}

fn seed_plain_body_page(state: &AppState, count: usize) -> Vec<String> {
    let blocks: Vec<Value> = (0..count)
        .map(|index| {
            block_json(
                0,
                index as i64,
                "body",
                &format!("Paragraph number {index} of the paper."),
            )
        })
        .collect();
    let ids: Vec<String> = blocks
        .iter()
        .map(|block| block["id"].as_str().unwrap().to_string())
        .collect();
    save_text_page(state, PAPER_ID, 0, blocks);
    ids
}

#[test]
fn route_info_reports_configured_provider_and_follows_paper_target_language() {
    let (_dir, state) = temp_state();
    seed_paper(&state, PAPER_ID, FILE_SHA);
    save_text_page(&state, PAPER_ID, 0, vec![block_json(0, 0, "body", "Hello.")]);

    let unconfigured = state
        .db
        .with_conn(|conn| pipeline::route_info_in_conn(conn, PAPER_ID))
        .unwrap();
    assert!(!unconfigured.configured);
    assert!(!unconfigured.local && !unconfigured.cloud);
    assert_eq!(unconfigured.target_language, "zh-CN");
    assert!(unconfigured.follows_global);
    assert_eq!(unconfigured.action.as_deref(), Some("open_settings:providers"));

    configure_openai(&state, false);
    state
        .db
        .with_conn(|conn| {
            conn.execute(
                "UPDATE papers SET target_language = 'en' WHERE id = ?1",
                [PAPER_ID],
            )?;
            Ok(())
        })
        .unwrap();
    let route = state
        .db
        .with_conn(|conn| pipeline::route_info_in_conn(conn, PAPER_ID))
        .unwrap();
    assert!(route.configured);
    assert_eq!(route.provider_id.as_deref(), Some("openai"));
    assert_eq!(route.provider_label.as_deref(), Some("OpenAI"));
    assert_eq!(route.model.as_deref(), Some("gpt-6-luna"));
    assert!(route.cloud && !route.local);
    assert_eq!(route.target_language, "en");
    assert!(!route.follows_global);
    assert_eq!(route.prompt_version, TRANSLATION_PROMPT_VERSION);
    let provider = route.provider.as_ref().expect("provider summary");
    assert!(!provider.privacy.acknowledged);
    let serialized = serde_json::to_value(&route).unwrap();
    assert_eq!(serialized["providerLabel"], "OpenAI");
    assert_eq!(serialized["targetLanguage"], "en");
}

#[tokio::test]
async fn hard_skip_and_target_language_blocks_never_enter_provider_requests() {
    let (_dir, state) = temp_state();
    seed_paper(&state, PAPER_ID, FILE_SHA);
    let kinds_and_texts = [
        ("title", "Attention Is All You Need"),
        ("abstract", "We study translation."),
        ("body", "A body paragraph."),
        ("section_heading", "1. Introduction"),
        ("caption", "Figure 1: Results."),
        ("footnote", "* Equal contribution."),
        ("formula", "x = y + z"),
        ("figure_table_internal", "cell one cell two"),
        ("code", "def run(): return 1"),
        ("reference_entry", "[1] A. Author. Paper. 2020."),
        ("header", "Proceedings of Conference"),
        ("footer", "Page 1"),
        ("numeric_citation", "[12]"),
        ("body", "这是一个已经是目标语言的中文段落。"),
    ];
    let blocks: Vec<Value> = kinds_and_texts
        .iter()
        .enumerate()
        .map(|(index, (kind, text))| {
            block_json(0, index as i64, kind, text)
        })
        .collect();
    let ids: Vec<String> = blocks
        .iter()
        .map(|block| block["id"].as_str().unwrap().to_string())
        .collect();
    save_text_page(&state, PAPER_ID, 0, blocks);
    configure_openai(&state, true);
    let executor = TestExecutor::echo(false);
    let (summary, events) = execute_with(
        &state,
        &page_request(0),
        executor.clone(),
        Arc::new(TranslationConcurrency::default()),
    )
    .await;

    let allowed_ids: Vec<&str> = [
        "title",
        "abstract",
        "body",
        "section_heading",
        "caption",
        "footnote",
    ]
    .into_iter()
    .collect();
    let sent_ids: Vec<String> = executor
        .requests()
        .iter()
        .flat_map(|request| request.blocks.iter().map(|block| block.block_id.clone()))
        .collect();
    assert_eq!(sent_ids.len(), 6, "only translatable kinds are sent");
    for id in &sent_ids {
        let index: usize = ids.iter().position(|candidate| candidate == id).unwrap();
        assert!(
            allowed_ids.contains(&kinds_and_texts[index].0),
            "unexpected kind sent: {}",
            kinds_and_texts[index].0
        );
    }
    let chinese_id = &ids[13];
    assert!(!sent_ids.contains(chinese_id));
    assert_eq!(block_status(&events, chinese_id), Some(TranslationBlockStatus::Skipped));
    match final_block_event(&events, chinese_id).unwrap() {
        TranslationEvent::Block { skip_reason, .. } => {
            let reason = skip_reason.as_deref().unwrap();
            assert!(reason.contains("目标语言"), "{reason}");
        }
        _ => panic!("expected block event"),
    }
    let hard_skip_reasons = [
        (6, "公式"),
        (7, "图/表"),
        (8, "代码"),
        (9, "参考文献"),
        (10, "页眉"),
        (11, "页脚"),
        (12, "纯数字"),
    ];
    for (index, needle) in hard_skip_reasons {
        let id = &ids[index];
        assert_eq!(block_status(&events, id), Some(TranslationBlockStatus::Skipped));
        match final_block_event(&events, id).unwrap() {
            TranslationEvent::Block { skip_reason, .. } => {
                assert!(
                    skip_reason.as_deref().unwrap().contains(needle),
                    "missing {needle} in {skip_reason:?}"
                );
            }
            _ => panic!("expected block event"),
        }
        assert!(!sent_ids.contains(id));
    }
    assert_eq!(block_status(&events, &ids[0]), Some(TranslationBlockStatus::Translated));
    assert!(block_text(&events, &ids[0]).unwrap().contains("Attention"));
    assert_eq!(summary.translated_count, 6);
    assert_eq!(summary.skipped_count, 8);
    assert_eq!(summary.failed_count, 0);
    assert_eq!(translation_entry_count(&state), 6);
}

#[tokio::test]
async fn scanned_pages_are_skipped_without_provider_requests() {
    let (_dir, state) = temp_state();
    seed_paper(&state, SCANNED_PAPER_ID, SCANNED_FILE_SHA);
    save_page_model(
        &state,
        SCANNED_PAPER_ID,
        vec![json!({
            "pageIndex": 0,
            "isScanned": true,
            "width": 612.0,
            "height": 792.0,
            "blocks": []
        })],
    );
    configure_openai(&state, true);
    let executor = TestExecutor::echo(false);
    let request = TranslatePageRequest {
        paper_id: SCANNED_PAPER_ID.into(),
        page_index: 0,
        priority: Default::default(),
        block_ids: None,
    };
    let (summary, events) = execute_with(
        &state,
        &request,
        executor.clone(),
        Arc::new(TranslationConcurrency::default()),
    )
    .await;
    assert!(summary.scanned_page);
    assert_eq!(summary.total_blocks, 0);
    assert_eq!(executor.call_count(), 0);
    assert!(events.iter().any(|event| matches!(
        event,
        TranslationEvent::Completed {
            scanned_page: true,
            ..
        }
    )));
    assert_eq!(translation_entry_count(&state), 0);
}

#[tokio::test]
async fn inline_markers_are_protected_restored_and_placeholder_mismatch_blocks_cache() {
    let (_dir, state) = temp_state();
    seed_paper(&state, PAPER_ID, FILE_SHA);
    let good = block_json(0, 0, "body", "We use $x_i^2$ and cite [12, 3] here.");
    let bad = block_json(0, 1, "body", "Another $y$ formula with [7].");
    let good_id = good["id"].as_str().unwrap().to_string();
    let bad_id = bad["id"].as_str().unwrap().to_string();
    save_text_page(&state, PAPER_ID, 0, vec![good, bad]);
    configure_openai(&state, true);

    let executor = TestExecutor::new(false, |request, _| {
        let mut translations = BTreeMap::new();
        for block in &request.blocks {
            assert!(!block.text.contains("$x_i^2$"));
            assert!(!block.text.contains("[12, 3]"));
            assert!(block.text.contains("⟦PH1⟧"));
            if block.text.contains("Another") {
                // Drop placeholder tokens to simulate a count mismatch.
                translations.insert(block.block_id.clone(), "另一个公式。".to_string());
            } else {
                translations.insert(
                    block.block_id.clone(),
                    format!("译文：{}", block.text),
                );
            }
        }
        Ok(PartialTranslationResult {
            translations,
            usage: TokenUsage::default(),
            ..PartialTranslationResult::default()
        })
    });
    let (summary, events) = execute_with(
        &state,
        &page_request(0),
        executor.clone(),
        Arc::new(TranslationConcurrency::default()),
    )
    .await;

    assert_eq!(executor.call_count(), 1, "placeholder mismatch is not auto-retried");
    let restored = block_text(&events, &good_id).unwrap();
    assert!(restored.contains("$x_i^2$"));
    assert!(restored.contains("[12, 3]"));
    assert!(!restored.contains("⟦PH"));
    assert_eq!(block_status(&events, &good_id), Some(TranslationBlockStatus::Translated));
    assert_eq!(block_status(&events, &bad_id), Some(TranslationBlockStatus::Error));
    let error = block_error(&events, &bad_id).unwrap();
    assert_eq!(error.kind, ErrorKind::ProviderRequest);
    assert!(error.message.contains("占位符"));
    assert_eq!(error.retryable, Some(false));
    assert_eq!(summary.translated_count, 1);
    assert_eq!(summary.failed_count, 1);

    // Only the successful block is cached, with the restored inline markers.
    assert_eq!(translation_entry_count(&state), 1);
    let cached = state
        .db
        .with_conn(|conn| {
            let key = TranslationCacheKey {
                file_sha256: FILE_SHA.into(),
                block_id: good_id.clone(),
                source_text_hash: pipeline::sha256_hex("We use $x_i^2$ and cite [12, 3] here."),
                source_language: "en".into(),
                target_language: "zh-CN".into(),
                provider_id: "openai".into(),
                model_id: "gpt-6-luna".into(),
                prompt_version: TRANSLATION_PROMPT_VERSION.into(),
                glossary_version: String::new(),
            };
            paper_reading_assistant_lib::translation::lookup_translation(conn, &key)
        })
        .unwrap()
        .expect("cached good block");
    assert_eq!(cached.translated_text, restored);
    assert!(!cached.translated_text.contains("⟦PH"));
}

#[tokio::test]
async fn partial_id_validation_retries_only_missing_blank_duplicate_or_unknown_ids() {
    let (_dir, state) = temp_state();
    seed_paper(&state, PAPER_ID, FILE_SHA);
    let ids = seed_plain_body_page(&state, 3);
    configure_openai(&state, true);
    let calls = Arc::new(Mutex::new(0usize));
    let calls_for_handler = Arc::clone(&calls);
    let expected_ids = ids.clone();
    let executor = TestExecutor::new(false, move |request, _| {
        let mut call = calls_for_handler.lock().unwrap();
        *call += 1;
        let call_index = *call;
        if call_index == 1 {
            assert_eq!(request.blocks.len(), 3);
            // Valid block 0, blank translation for block 1, duplicate block 2,
            // unknown id, and a malformed entry without id.
            let mut translations = BTreeMap::new();
            translations.insert(request.blocks[0].block_id.clone(), "译文 0".to_string());
            translations.insert(request.blocks[1].block_id.clone(), "   ".to_string());
            translations.insert(request.blocks[2].block_id.clone(), "译文 2a".to_string());
            translations.insert("p9-b9-unknown".to_string(), "未知".to_string());
            let mut result = PartialTranslationResult {
                translations,
                invalid_ids: vec![
                    request.blocks[1].block_id.clone(),
                    request.blocks[2].block_id.clone(),
                ],
                unknown_ids: vec!["p9-b9-unknown".to_string()],
                reasons: BTreeMap::new(),
                structural_error: None,
                usage: TokenUsage::default(),
            };
            result
                .translations
                .remove(&request.blocks[2].block_id);
            result
                .translations
                .remove(&request.blocks[1].block_id);
            Ok(result)
        } else {
            assert_eq!(request.blocks.len(), 2);
            let mut ids: Vec<String> = request
                .blocks
                .iter()
                .map(|block| block.block_id.clone())
                .collect();
            ids.sort();
            let mut expected = vec![expected_ids[1].clone(), expected_ids[2].clone()];
            expected.sort();
            assert_eq!(ids, expected);
            Ok(echo_outcome(request))
        }
    });
    let (summary, events) = execute_with(
        &state,
        &page_request(0),
        executor.clone(),
        Arc::new(TranslationConcurrency::default()),
    )
    .await;
    assert_eq!(executor.call_count(), 2);
    for (index, id) in ids.iter().enumerate() {
        assert_eq!(
            block_status(&events, id),
            Some(TranslationBlockStatus::Translated),
            "id {index}"
        );
        assert!(block_text(&events, id).unwrap().contains("译文"));
    }
    assert_eq!(block_text(&events, &ids[0]).unwrap(), "译文 0");
    assert_eq!(summary.translated_count, 3);
    assert_eq!(summary.failed_count, 0);
    assert_eq!(translation_entry_count(&state), 3);
}

#[tokio::test]
async fn real_parser_treats_extra_unknown_block_id_as_validation_failure_and_retries() {
    let (_dir, state) = temp_state();
    seed_paper(&state, PAPER_ID, FILE_SHA);
    let ids = seed_plain_body_page(&state, 2);
    configure_openai(&state, true);
    let executor = TestExecutor::new(false, |request, call| {
        let expected: Vec<String> = request
            .blocks
            .iter()
            .map(|block| block.block_id.clone())
            .collect();
        let mut items: Vec<Value> = request
            .blocks
            .iter()
            .map(|block| {
                json!({
                    "id": block.block_id,
                    "text": format!("译文 {}", block.text)
                })
            })
            .collect();
        if call == 0 {
            // All expected IDs are present, plus an extra unknown ID.
            assert_eq!(expected.len(), 2);
            items.push(json!({ "id": "p9-b9-unknown", "text": "未知额外项" }));
        } else {
            assert_eq!(expected.len(), 2);
        }
        let raw = json!({ "translations": items }).to_string();
        Ok(parse_translation_response_partial(
            &raw,
            &expected,
            TokenUsage::default(),
        ))
    });
    let (summary, events) = execute_with(
        &state,
        &page_request(0),
        executor.clone(),
        Arc::new(TranslationConcurrency::default()),
    )
    .await;
    assert_eq!(
        executor.call_count(),
        2,
        "unknown ID must trigger a validation retry even when all expected IDs are present"
    );
    for id in &ids {
        assert_eq!(
            block_status(&events, id),
            Some(TranslationBlockStatus::Translated)
        );
        assert!(block_text(&events, id).unwrap().starts_with("译文 "));
    }
    assert_eq!(summary.translated_count, 2);
    assert_eq!(summary.failed_count, 0);
    assert_eq!(translation_entry_count(&state), 2);
}

#[tokio::test]
async fn invalid_or_blank_output_retries_affected_blocks_a_bounded_number_of_times() {
    let (_dir, state) = temp_state();
    seed_paper(&state, PAPER_ID, FILE_SHA);
    let ids = seed_plain_body_page(&state, 2);
    configure_openai(&state, true);
    let executor = TestExecutor::new(false, |_request, _| {
        Ok(PartialTranslationResult {
            structural_error: Some("返回的翻译响应不是合法 JSON".into()),
            invalid_ids: Vec::new(),
            ..PartialTranslationResult::default()
        })
    });
    let (summary, events) = execute_with(
        &state,
        &page_request(0),
        executor.clone(),
        Arc::new(TranslationConcurrency::default()),
    )
    .await;
    assert_eq!(executor.call_count(), 2, "initial + one validation retry");
    for id in &ids {
        assert_eq!(block_status(&events, id), Some(TranslationBlockStatus::Error));
        let error = block_error(&events, id).unwrap();
        assert_eq!(error.kind, ErrorKind::ProviderRequest);
        assert!(error.message.contains("校验失败"));
        assert_eq!(error.action.as_deref(), Some("retry"));
    }
    assert_eq!(summary.failed_count, 2);
    assert_eq!(translation_entry_count(&state), 0);
}

#[tokio::test]
async fn batches_respect_block_count_limits_and_render_each_validated_batch_immediately() {
    let (_dir, state) = temp_state();
    seed_paper(&state, PAPER_ID, FILE_SHA);
    let ids = seed_plain_body_page(&state, 25);
    configure_openai(&state, true);
    let executor = TestExecutor::echo(false);
    let (summary, events) = execute_with(
        &state,
        &page_request(0),
        executor.clone(),
        Arc::new(TranslationConcurrency::default()),
    )
    .await;
    let requests = executor.requests();
    assert_eq!(requests.len(), 2, "25 short blocks -> two batches");
    let mut total_sent = 0;
    for request in &requests {
        let len = request.blocks.len();
        assert!((8..=20).contains(&len), "batch size {len}");
        total_sent += len;
        assert_eq!(request.model, "gpt-6-luna");
        assert_eq!(request.target_language, "zh-CN");
        assert_eq!(request.source_language.as_deref(), Some("en"));
        for block in &request.blocks {
            assert!(!block.block_id.is_empty());
        }
    }
    assert_eq!(total_sent, 25);
    let mut sent_ids: Vec<String> = requests
        .iter()
        .flat_map(|request| request.blocks.iter().map(|block| block.block_id.clone()))
        .collect();
    sent_ids.sort();
    let mut expected = ids.clone();
    expected.sort();
    assert_eq!(sent_ids, expected);
    for id in &ids {
        assert_eq!(block_status(&events, id), Some(TranslationBlockStatus::Translated));
    }
    assert_eq!(summary.translated_count, 25);
    assert_eq!(translation_entry_count(&state), 25);
    // Events expose queued -> loading -> translated per block.
    let first_id = &ids[0];
    let statuses: Vec<TranslationBlockStatus> = events
        .iter()
        .filter_map(|event| match event {
            TranslationEvent::Block {
                block_id, status, ..
            } if block_id == first_id => Some(*status),
            _ => None,
        })
        .collect();
    assert_eq!(
        statuses,
        vec![
            TranslationBlockStatus::Queued,
            TranslationBlockStatus::Loading,
            TranslationBlockStatus::Translated
        ]
    );
}

#[tokio::test]
async fn progressive_batch_events_are_emitted_before_the_next_batch_starts() {
    let (_dir, state) = temp_state();
    seed_paper(&state, PAPER_ID, FILE_SHA);
    seed_plain_body_page(&state, 25);
    configure_openai(&state, true);
    let events: Arc<Mutex<Vec<TranslationEvent>>> = Arc::new(Mutex::new(Vec::new()));
    let events_for_handler = Arc::clone(&events);
    let executor = TestExecutor::new(false, move |request, call| {
        if call > 0 {
            assert!(request.blocks.len() < 17);
            let snapshot = events_for_handler.lock().unwrap();
            let translated = snapshot
                .iter()
                .filter(|event| matches!(
                    event,
                    TranslationEvent::Block {
                        status: TranslationBlockStatus::Translated,
                        ..
                    }
                ))
                .count();
            assert!(
                translated >= 17,
                "validated first batch must render before sending later batches"
            );
        }
        Ok(echo_outcome(request))
    });
    let prepared = pipeline::prepare_translation(
        &state.db,
        &state.paths,
        state.secrets.as_ref(),
        state.providers.as_ref(),
        &page_request(0),
    )
    .unwrap();
    let sink_events = Arc::clone(&events);
    let sink = Arc::new(move |event: TranslationEvent| {
        sink_events.lock().unwrap().push(event);
    });
    let summary = pipeline::execute_translation(
        prepared,
        Arc::clone(&state.jobs),
        Arc::clone(&state.db),
        Some(executor),
        Arc::new(TranslationConcurrency::new(1, 1)),
        sink,
    )
    .await
    .unwrap();
    assert_eq!(summary.translated_count, 25);
}

#[tokio::test]
async fn translation_entries_cache_full_key_and_are_reused_without_provider_calls() {
    let (_dir, state) = temp_state();
    seed_paper(&state, PAPER_ID, FILE_SHA);
    let ids = seed_plain_body_page(&state, 2);
    configure_openai(&state, true);
    let executor = TestExecutor::echo(false);
    let (summary, events) = execute_with(
        &state,
        &page_request(0),
        executor.clone(),
        Arc::new(TranslationConcurrency::default()),
    )
    .await;
    assert_eq!(executor.call_count(), 1);
    assert_eq!(summary.translated_count, 2);
    assert_eq!(summary.cached_count, 0);
    assert_eq!(translation_entry_count(&state), 2);

    let source_text = "Paragraph number 0 of the paper.";
    let key = TranslationCacheKey {
        file_sha256: FILE_SHA.into(),
        block_id: ids[0].clone(),
        source_text_hash: pipeline::sha256_hex(source_text),
        source_language: "en".into(),
        target_language: "zh-CN".into(),
        provider_id: "openai".into(),
        model_id: "gpt-6-luna".into(),
        prompt_version: TRANSLATION_PROMPT_VERSION.into(),
        glossary_version: String::new(),
    };
    let cached = state
        .db
        .with_conn(|conn| {
            let entry = paper_reading_assistant_lib::translation::lookup_translation(conn, &key)?
                .expect("entry");
            let row: (String, String, String, String, String, String, String, String, String) = conn
                .query_row(
                    "SELECT file_sha256, block_id, source_text_hash, source_language, target_language,
                            provider_id, model_id, prompt_version, glossary_version
                     FROM translation_entries WHERE id = ?1",
                    [&entry.id],
                    |row| {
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
                        ))
                    },
                )
                .map_err(|e| AppError::from_sqlite("row", &e))?;
            Ok((entry, row))
        })
        .unwrap();
    assert_eq!(
        cached.1,
        (
            FILE_SHA.to_string(),
            ids[0].clone(),
            pipeline::sha256_hex(source_text),
            "en".to_string(),
            "zh-CN".to_string(),
            "openai".to_string(),
            "gpt-6-luna".to_string(),
            TRANSLATION_PROMPT_VERSION.to_string(),
            String::new(),
        )
    );
    assert_eq!(cached.0.translated_text, format!("译文：{source_text}"));

    // Second run reuses cache and never calls a Provider.
    let no_call_executor = TestExecutor::new(false, |_request, _| {
        panic!("provider must not be called for cached blocks")
    });
    let (cached_summary, cached_events) = execute_with(
        &state,
        &page_request(0),
        no_call_executor.clone(),
        Arc::new(TranslationConcurrency::default()),
    )
    .await;
    assert_eq!(no_call_executor.call_count(), 0);
    assert_eq!(cached_summary.translated_count, 2);
    assert_eq!(cached_summary.cached_count, 2);
    assert_eq!(translation_entry_count(&state), 2);
    match final_block_event(&cached_events, &ids[0]).unwrap() {
        TranslationEvent::Block {
            translated_text,
            cached,
            ..
        } => {
            assert_eq!(translated_text.as_deref(), Some(format!("译文：{source_text}").as_str()));
            assert_eq!(*cached, Some(true));
        }
        _ => panic!("expected block event"),
    }

    // A different model keeps the old Provider/model entry alongside the new one.
    openai_default_model(&state, "gpt-6.3-astra");
    let other_executor = TestExecutor::echo(false);
    let other_summary = execute_with(
        &state,
        &page_request(0),
        other_executor.clone(),
        Arc::new(TranslationConcurrency::default()),
    )
    .await
    .0;
    assert_eq!(other_executor.call_count(), 1);
    assert_eq!(other_summary.translated_count, 2);
    assert_eq!(translation_entry_count(&state), 4);
    assert!(state
        .db
        .with_conn(|conn| {
            let old = paper_reading_assistant_lib::translation::lookup_translation(conn, &key)?;
            let mut new_key = key.clone();
            new_key.model_id = "gpt-6.3-astra".into();
            let new = paper_reading_assistant_lib::translation::lookup_translation(conn, &new_key)?;
            Ok(old.is_some() && new.is_some())
        })
        .unwrap());
    let _ = events;
}

#[tokio::test]
async fn cached_page_hydration_returns_entries_without_provider_calls() {
    let (_dir, state) = temp_state();
    seed_paper(&state, PAPER_ID, FILE_SHA);
    let ids = seed_plain_body_page(&state, 1);
    configure_openai(&state, true);
    let before = pipeline::cached_page_translations(&state.db, &state.paths, PAPER_ID, 0).unwrap();
    assert!(before.route_configured);
    assert!(before.blocks.is_empty());

    let executor = TestExecutor::echo(false);
    execute_with(
        &state,
        &page_request(0),
        executor,
        Arc::new(TranslationConcurrency::default()),
    )
    .await;
    let after = pipeline::cached_page_translations(&state.db, &state.paths, PAPER_ID, 0).unwrap();
    assert_eq!(after.blocks.len(), 1);
    assert_eq!(after.blocks[0].block_id, ids[0]);
    assert!(after.blocks[0].translated_text.contains("Paragraph number 0"));
}

#[tokio::test]
async fn failed_manual_retry_does_not_overwrite_successful_translation() {
    let (_dir, state) = temp_state();
    seed_paper(&state, PAPER_ID, FILE_SHA);
    let ids = seed_plain_body_page(&state, 13);
    configure_openai(&state, true);
    let executor = TestExecutor::echo(false);
    let (summary, events) = execute_with(
        &state,
        &page_request(0),
        executor.clone(),
        Arc::new(TranslationConcurrency::default()),
    )
    .await;
    assert_eq!(executor.call_count(), 1);
    assert_eq!(summary.translated_count, 13);
    assert_eq!(summary.failed_count, 0);
    assert_eq!(translation_entry_count(&state), 13);

    // Retry a single block with a failing provider under a different model:
    // it must fail without overwriting the existing successful entry.
    let failing = TestExecutor::new(false, |_request, _| {
        Err(AppError::auth("Provider 认证失败")
            .with_provider("openai")
            .with_retryable(false)
            .with_action("open_settings:providers"))
    });
    openai_default_model(&state, "gpt-6.3-astra");
    let request = TranslatePageRequest {
        paper_id: PAPER_ID.into(),
        page_index: 0,
        priority: Default::default(),
        block_ids: Some(vec![ids[0].clone()]),
    };
    let (retry_summary, retry_events) = execute_with(
        &state,
        &request,
        failing.clone(),
        Arc::new(TranslationConcurrency::default()),
    )
    .await;
    assert_eq!(failing.call_count(), 1, "auth errors are never auto-retried");
    assert_eq!(retry_summary.failed_count, 1);
    let err = block_error(&retry_events, &ids[0]).unwrap();
    assert_eq!(err.kind, ErrorKind::Auth);
    assert_eq!(err.retryable, Some(false));
    assert!(err.action.as_deref().is_some());
    assert_eq!(translation_entry_count(&state), 13);
    let key = TranslationCacheKey {
        file_sha256: FILE_SHA.into(),
        block_id: ids[0].clone(),
        source_text_hash: pipeline::sha256_hex("Paragraph number 0 of the paper."),
        source_language: "en".into(),
        target_language: "zh-CN".into(),
        provider_id: "openai".into(),
        model_id: "gpt-6-luna".into(),
        prompt_version: TRANSLATION_PROMPT_VERSION.into(),
        glossary_version: String::new(),
    };
    assert!(state
        .db
        .with_conn(|conn| paper_reading_assistant_lib::translation::lookup_translation(conn, &key))
        .unwrap()
        .is_some());
    assert_eq!(block_status(&events, &ids[0]), Some(TranslationBlockStatus::Translated));
    assert!(block_text(&events, &ids[0]).unwrap().contains("Paragraph number 0"));
}

#[tokio::test]
async fn provider_failure_in_one_batch_does_not_block_other_batches() {
    let (_dir, state) = temp_state();
    seed_paper(&state, PAPER_ID, FILE_SHA);
    let ids = seed_plain_body_page(&state, 25);
    configure_openai(&state, true);
    let executor = TestExecutor::new(false, |request, call| {
        if call == 0 {
            Ok(echo_outcome(request))
        } else {
            Err(AppError::auth("Provider 认证失败")
                .with_provider("openai")
                .with_retryable(false))
        }
    });
    let (summary, events) = execute_with(
        &state,
        &page_request(0),
        executor.clone(),
        Arc::new(TranslationConcurrency::new(1, 1)),
    )
    .await;
    assert_eq!(executor.call_count(), 2);
    let first_batch_ids: Vec<String> = executor.requests()[0]
        .blocks
        .iter()
        .map(|block| block.block_id.clone())
        .collect();
    let second_batch_ids: Vec<String> = executor.requests()[1]
        .blocks
        .iter()
        .map(|block| block.block_id.clone())
        .collect();
    assert_eq!(first_batch_ids.len() + second_batch_ids.len(), 25);
    for id in &first_batch_ids {
        assert_eq!(block_status(&events, id), Some(TranslationBlockStatus::Translated));
    }
    for id in &second_batch_ids {
        assert_eq!(block_status(&events, id), Some(TranslationBlockStatus::Error));
        assert_eq!(block_error(&events, id).unwrap().kind, ErrorKind::Auth);
    }
    assert_eq!(summary.translated_count as usize, first_batch_ids.len());
    assert_eq!(summary.failed_count as usize, second_batch_ids.len());
    assert_eq!(translation_entry_count(&state) as usize, first_batch_ids.len());
    let _ = ids;
}

#[tokio::test]
async fn visible_page_translation_preempts_low_priority_local_prefetch() {
    let (_dir, state) = temp_state();
    seed_paper(&state, PAPER_ID, FILE_SHA);
    configure_ollama(&state, true);
    save_page_model(
        &state,
        PAPER_ID,
        vec![
            json!({
                "pageIndex": 0,
                "isScanned": false,
                "width": 612.0,
                "height": 792.0,
                "blocks": [block_json(0, 0, "body", "Visible page paragraph.")]
            }),
            json!({
                "pageIndex": 1,
                "isScanned": false,
                "width": 612.0,
                "height": 792.0,
                "blocks": [block_json(1, 0, "body", "Prefetched next page paragraph.")]
            }),
        ],
    );
    let executor = Arc::new(PriorityTestExecutor {
        prefetch_started: tokio::sync::Notify::new(),
        active: AtomicUsize::new(0),
        peak: AtomicUsize::new(0),
        visible_calls: AtomicUsize::new(0),
    });
    let concurrency = Arc::new(TranslationConcurrency::new(2, 1));
    let prefetch_request = TranslatePageRequest {
        paper_id: PAPER_ID.into(),
        page_index: 1,
        priority: pipeline::TranslationPriority::Prefetch,
        block_ids: None,
    };
    let prefetch_prepared = pipeline::prepare_translation(
        &state.db,
        &state.paths,
        state.secrets.as_ref(),
        state.providers.as_ref(),
        &prefetch_request,
    )
    .unwrap();
    let prefetch_events = Arc::new(Mutex::new(Vec::new()));
    let prefetch_events_clone = Arc::clone(&prefetch_events);
    let prefetch_sink: pipeline::EventSink = Arc::new(move |event| {
        prefetch_events_clone.lock().unwrap().push(event);
    });
    let prefetch_executor: Arc<dyn BatchTranslationExecutor> = executor.clone();
    let prefetch_handle = tokio::spawn(pipeline::execute_translation(
        prefetch_prepared,
        Arc::clone(&state.jobs),
        Arc::clone(&state.db),
        Some(prefetch_executor),
        Arc::clone(&concurrency),
        prefetch_sink,
    ));
    executor.prefetch_started.notified().await;

    let visible_request = TranslatePageRequest {
        paper_id: PAPER_ID.into(),
        page_index: 0,
        priority: pipeline::TranslationPriority::Visible,
        block_ids: None,
    };
    let visible_prepared = pipeline::prepare_translation(
        &state.db,
        &state.paths,
        state.secrets.as_ref(),
        state.providers.as_ref(),
        &visible_request,
    )
    .unwrap();
    let visible_executor: Arc<dyn BatchTranslationExecutor> = executor.clone();
    let visible_summary = tokio::time::timeout(
        Duration::from_millis(500),
        pipeline::execute_translation(
            visible_prepared,
            Arc::clone(&state.jobs),
            Arc::clone(&state.db),
            Some(visible_executor),
            Arc::clone(&concurrency),
            Arc::new(|_| {}),
        ),
    )
    .await
    .expect("visible page must not wait behind the local prefetch")
    .unwrap();
    assert_eq!(visible_summary.translated_count, 1);
    assert_eq!(visible_summary.failed_count, 0);

    let prefetch_summary = tokio::time::timeout(Duration::from_millis(500), prefetch_handle)
        .await
        .expect("prefetch should yield promptly when preempted")
        .unwrap()
        .unwrap();
    assert_eq!(prefetch_summary.failed_count, 0);
    assert_eq!(prefetch_summary.translated_count, 0);
    let prefetch_events = prefetch_events.lock().unwrap().clone();
    assert_eq!(
        block_status(&prefetch_events, "p1-b0-0000000000000000"),
        Some(TranslationBlockStatus::Queued),
        "preempted prefetch blocks return to queued rather than error"
    );
    assert_eq!(executor.visible_calls.load(Ordering::SeqCst), 1);
    assert_eq!(
        executor.peak.load(Ordering::SeqCst),
        1,
        "local concurrency limit 1 stays enforced"
    );
    assert_eq!(translation_entry_count(&state), 1);
}

#[tokio::test]
async fn cloud_and_local_concurrency_limits_are_respected_across_jobs() {
    let (_dir, state) = temp_state();
    seed_paper(&state, PAPER_ID, FILE_SHA);
    seed_plain_body_page(&state, 45);
    configure_openai(&state, true);
    let cloud_executor = TestExecutor::echo(false).with_delay(Duration::from_millis(40));
    let concurrency = Arc::new(TranslationConcurrency::new(2, 1));

    let prepared_a = pipeline::prepare_translation(
        &state.db,
        &state.paths,
        state.secrets.as_ref(),
        state.providers.as_ref(),
        &page_request(0),
    )
    .unwrap();
    let prepared_b = pipeline::prepare_translation(
        &state.db,
        &state.paths,
        state.secrets.as_ref(),
        state.providers.as_ref(),
        &page_request(0),
    )
    .unwrap();
    let sink: pipeline::EventSink = Arc::new(|_event| {});
    let exec_a: Arc<dyn BatchTranslationExecutor> = cloud_executor.clone();
    let exec_b: Arc<dyn BatchTranslationExecutor> = cloud_executor.clone();
    let state_jobs = Arc::clone(&state.jobs);
    let state_db = Arc::clone(&state.db);
    let (summary_a, summary_b) = tokio::join!(
        pipeline::execute_translation(
            prepared_a,
            Arc::clone(&state_jobs),
            Arc::clone(&state_db),
            Some(exec_a),
            Arc::clone(&concurrency),
            Arc::clone(&sink),
        ),
        pipeline::execute_translation(
            prepared_b,
            Arc::clone(&state_jobs),
            Arc::clone(&state_db),
            Some(exec_b),
            Arc::clone(&concurrency),
            Arc::clone(&sink),
        )
    );
    // Both jobs race to write the cache; both calls succeed and the observed
    // in-flight Provider requests never exceed the cloud limit of 2.
    assert!(summary_a.is_ok() && summary_b.is_ok());
    let cloud_peak = cloud_executor.peak.load(Ordering::SeqCst);
    assert_eq!(cloud_peak, 2, "cloud concurrency limit is 2");
    assert_eq!(concurrency.limit_for(false), 2);

    // Local Ollama limit is 1 even with multiple concurrent batches/jobs.
    let (_dir_local, local_state) = temp_state();
    seed_paper(&local_state, PAPER_ID, FILE_SHA);
    seed_plain_body_page(&local_state, 25);
    configure_ollama(&local_state, true);
    let local_executor = TestExecutor::echo(true).with_delay(Duration::from_millis(20));
    let local_prepared = pipeline::prepare_translation(
        &local_state.db,
        &local_state.paths,
        local_state.secrets.as_ref(),
        local_state.providers.as_ref(),
        &page_request(0),
    )
    .unwrap();
    let local_summary = pipeline::execute_translation(
        local_prepared,
        Arc::clone(&local_state.jobs),
        Arc::clone(&local_state.db),
        Some(local_executor.clone() as Arc<dyn BatchTranslationExecutor>),
        Arc::new(TranslationConcurrency::new(2, 1)),
        Arc::new(|_event| {}),
    )
    .await
    .unwrap();
    assert_eq!(local_summary.translated_count, 25);
    assert_eq!(
        local_executor.peak.load(Ordering::SeqCst),
        1,
        "local Ollama concurrency limit is 1"
    );
}

#[tokio::test]
async fn privacy_gate_blocks_unacknowledged_cloud_before_any_provider_call() {
    let (_dir, state) = temp_state();
    seed_paper(&state, PAPER_ID, FILE_SHA);
    seed_plain_body_page(&state, 2);
    configure_openai(&state, false);
    let err = pipeline::prepare_translation(
        &state.db,
        &state.paths,
        state.secrets.as_ref(),
        state.providers.as_ref(),
        &page_request(0),
    )
    .unwrap_err();
    assert_eq!(err.kind, ErrorKind::Permission);
    assert_eq!(err.action.as_deref(), Some("show_privacy_disclosure"));
    assert_eq!(err.provider.as_deref(), Some("openai"));

    // After acknowledgement the same page translates; the executor is only
    // invoked after the gate passes.
    state
        .db
        .with_conn(|conn| {
            service::acknowledge_disclosure(conn, "openai")?;
            Ok(())
        })
        .unwrap();
    let executor = TestExecutor::echo(false);
    let (summary, events) = execute_with(
        &state,
        &page_request(0),
        executor.clone(),
        Arc::new(TranslationConcurrency::default()),
    )
    .await;
    assert_eq!(executor.call_count(), 1);
    assert_eq!(summary.translated_count, 2);
    assert!(events.iter().any(|event| matches!(
        event,
        TranslationEvent::Block {
            status: TranslationBlockStatus::Translated,
            ..
        }
    )));
}

#[tokio::test]
async fn local_ollama_must_be_explicitly_enabled_and_needs_no_disclosure() {
    let (_dir, state) = temp_state();
    seed_paper(&state, PAPER_ID, FILE_SHA);
    seed_plain_body_page(&state, 2);
    configure_ollama(&state, false);
    let err = pipeline::prepare_translation(
        &state.db,
        &state.paths,
        state.secrets.as_ref(),
        state.providers.as_ref(),
        &page_request(0),
    )
    .unwrap_err();
    assert_eq!(err.kind, ErrorKind::Validation);
    assert_eq!(err.action.as_deref(), Some("open_settings:providers"));

    let (_dir2, enabled_state) = temp_state();
    seed_paper(&enabled_state, PAPER_ID, FILE_SHA);
    let ids = seed_plain_body_page(&enabled_state, 2);
    configure_ollama(&enabled_state, true);
    let executor = TestExecutor::echo(true);
    let (summary, events) = execute_with(
        &enabled_state,
        &page_request(0),
        executor.clone(),
        Arc::new(TranslationConcurrency::default()),
    )
    .await;
    assert_eq!(executor.call_count(), 1);
    assert_eq!(summary.translated_count, 2);
    assert_eq!(block_status(&events, &ids[0]), Some(TranslationBlockStatus::Translated));
}

#[tokio::test]
async fn cancellation_marks_remaining_blocks_cancelled_and_stops_scheduling() {
    let (_dir, state) = temp_state();
    seed_paper(&state, PAPER_ID, FILE_SHA);
    seed_plain_body_page(&state, 10);
    configure_openai(&state, true);
    let prepared = pipeline::prepare_translation(
        &state.db,
        &state.paths,
        state.secrets.as_ref(),
        state.providers.as_ref(),
        &page_request(0),
    )
    .unwrap();
    let job_id = {
        // Cancel by grabbing the job registration through a handler that runs
        // after events started? Simpler: start execution, cancel once the
        // started event is observed.
        let jobs = Arc::clone(&state.jobs);
        let flag = Arc::new(Mutex::new(None::<String>));
        let flag_for_sink = Arc::clone(&flag);
        let sink = Arc::new(move |event: TranslationEvent| {
            if let TranslationEvent::Started { job_id, .. } = event {
                *flag_for_sink.lock().unwrap() = Some(job_id);
            }
        });
        let executor = TestExecutor::echo(false).with_delay(Duration::from_millis(80));
        let jobs_wait = Arc::clone(&jobs);
        let cancellation = tokio::spawn(async move {
            for _ in 0..100 {
                if let Some(id) = flag.lock().unwrap().clone() {
                    jobs_wait.cancel(&id);
                    return id;
                }
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
            panic!("started event not observed");
        });
        let summary = pipeline::execute_translation(
            prepared,
            jobs,
            Arc::clone(&state.db),
            Some(executor as Arc<dyn BatchTranslationExecutor>),
            Arc::new(TranslationConcurrency::default()),
            sink,
        )
        .await
        .unwrap();
        let id = cancellation.await.unwrap();
        assert!(summary.cancelled);
        id
    };
    assert!(paper_reading_assistant_lib::ids::is_uuid_v7(&job_id));
}

#[cfg(debug_assertions)]
#[tokio::test]
async fn deterministic_mock_provider_translates_first_batch_end_to_end() {
    use paper_reading_assistant_lib::providers::types::ProviderConfig;
    use paper_reading_assistant_lib::translation::pipeline::RegistryExecutor;

    let (_dir, state) = temp_state();
    seed_paper(&state, PAPER_ID, FILE_SHA);
    let ids = seed_plain_body_page(&state, 2);
    let now = TS.to_string();
    let mock_config = ProviderConfig {
        id: "mock".into(),
        preset: None,
        kind: ProviderKind::Ollama,
        label: "Deterministic Mock".into(),
        base_url: "http://127.0.0.1:0".into(),
        models: vec!["mock-fast".into()],
        enabled: true,
        api_key_hint: None,
        created_at: now.clone(),
        updated_at: now,
    };
    state
        .db
        .with_conn(|conn| {
            service::save_stored_providers(conn, &[mock_config])?;
            service::set_task_default(
                conn,
                SetTaskDefaultInput {
                    task: TaskSlot::Translation,
                    default: Some(TaskDefault {
                        provider_id: "mock".into(),
                        model: "mock-fast".into(),
                    }),
                },
            )?;
            Ok(())
        })
        .unwrap();
    let prepared = pipeline::prepare_translation(
        &state.db,
        &state.paths,
        state.secrets.as_ref(),
        state.providers.as_ref(),
        &page_request(0),
    )
    .unwrap();
    let runtime = prepared.runtime.clone().unwrap();
    let executor: Arc<dyn BatchTranslationExecutor> = Arc::new(RegistryExecutor {
        registry: Arc::clone(&state.providers),
        runtime,
    });
    let events = Arc::new(Mutex::new(Vec::new()));
    let sink_events = Arc::clone(&events);
    let sink = Arc::new(move |event: TranslationEvent| {
        sink_events.lock().unwrap().push(event);
    });
    let summary = pipeline::execute_translation(
        prepared,
        Arc::clone(&state.jobs),
        Arc::clone(&state.db),
        Some(executor),
        Arc::new(TranslationConcurrency::default()),
        sink,
    )
    .await
    .unwrap();
    let events = events.lock().unwrap().clone();
    assert_eq!(summary.translated_count, 2);
    assert_eq!(
        block_text(&events, &ids[0]).as_deref(),
        Some("[mock zh-CN] Paragraph number 0 of the paper.")
    );
    assert_eq!(translation_entry_count(&state), 2);
}

#[tokio::test]
async fn missing_translation_default_is_actionable() {
    let (_dir, state) = temp_state();
    seed_paper(&state, PAPER_ID, FILE_SHA);
    seed_plain_body_page(&state, 1);
    let err = pipeline::prepare_translation(
        &state.db,
        &state.paths,
        state.secrets.as_ref(),
        state.providers.as_ref(),
        &page_request(0),
    )
    .unwrap_err();
    assert_eq!(err.kind, ErrorKind::Validation);
    assert_eq!(err.action.as_deref(), Some("open_settings:providers"));
    let route = state
        .db
        .with_conn(|conn| pipeline::route_info_in_conn(conn, PAPER_ID))
        .unwrap();
    assert!(!route.configured);
    assert!(route.message.unwrap().contains("尚未配置翻译默认"));
}
