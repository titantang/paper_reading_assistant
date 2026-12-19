//! Ticket 08 backend contracts: whole-paper plan/cost estimate, pausable and
//! resumable whole-paper execution, transient Selection translation, and
//! explicit switching to local Ollama.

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
use paper_reading_assistant_lib::providers::PartialTranslationResult;
use paper_reading_assistant_lib::settings::general::{self, UpdateGeneralSettingsInput};
use paper_reading_assistant_lib::state::AppState;
use paper_reading_assistant_lib::text_cache;
use paper_reading_assistant_lib::translation::pipeline::{
    self, BatchTranslationExecutor, TranslationBlockStatus, TranslationConcurrency,
    WholePaperEvent,
};
use paper_reading_assistant_lib::translation::selection;
use paper_reading_assistant_lib::translation::selection::TranslateSelectionRequest;

#[allow(dead_code)]
mod support;
use support::{MockHttpServer, MockResponse};
use rusqlite::params;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

const PAPER_ID: &str = "0193b1a0-0000-7000-8000-000000000001";
const TS: &str = "2026-12-19T00:00:00.000Z";
const FILE_SHA: &str = "1111111111111111111111111111111111111111111111111111111111111111";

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

fn seed_paper(state: &AppState) {
    state
        .db
        .with_conn(|conn| {
            conn.execute(
                "INSERT INTO papers
                   (id, title, authors_json, year, venue, doi, arxiv, target_language, tags_json, created_at, updated_at)
                 VALUES (?1, 'Scope Paper', '[\"Ada Lovelace\"]', 2024, NULL, NULL, NULL, NULL, '[]', ?2, ?2)",
                params![PAPER_ID, TS],
            )?;
            conn.execute(
                "INSERT INTO paper_files
                   (id, paper_id, sha256, relative_path, original_filename, byte_size, page_count, imported_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, 'paper.pdf', 1024, 3, ?5, ?5)",
                params![
                    format!("file-{PAPER_ID}"),
                    PAPER_ID,
                    FILE_SHA,
                    format!("library/pdfs/{PAPER_ID}.pdf"),
                    TS
                ],
            )?;
            Ok(())
        })
        .unwrap();
}

fn block_json(page_index: i64, block_index: i64, kind: &str, text: &str) -> Value {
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

fn body_block(page_index: i64, block_index: i64) -> Value {
    block_json(
        page_index,
        block_index,
        "body",
        &format!("Page {} paragraph {}.", page_index + 1, block_index + 1),
    )
}

fn save_three_page_model(state: &AppState) {
    let pages = vec![
        json!({
            "pageIndex": 0,
            "isScanned": false,
            "width": 612.0,
            "height": 792.0,
            "blocks": vec![
                body_block(0, 0),
                body_block(0, 1),
                block_json(0, 2, "formula", "x = y + z"),
            ]
        }),
        json!({
            "pageIndex": 1,
            "isScanned": false,
            "width": 612.0,
            "height": 792.0,
            "blocks": vec![body_block(1, 0), body_block(1, 1)]
        }),
        json!({
            "pageIndex": 2,
            "isScanned": true,
            "width": 612.0,
            "height": 792.0,
            "blocks": []
        }),
    ];
    let model = json!({
        "schemaVersion": 1,
        "pipelineVersion": "text-blocks-v1",
        "scannedPages": [2],
        "pages": pages
    });
    text_cache::save_text_model(&state.db, &state.paths, PAPER_ID, &model).unwrap();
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
                    api_key: "sk-test-scope-1234".into(),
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

fn configure_ollama(state: &AppState, enabled: bool, models: Vec<String>) {
    state
        .db
        .with_conn(|conn| {
            service::save_config(conn, ollama_input(enabled))?;
            if !models.is_empty() {
                service::update_provider_models(conn, "ollama", models)?;
            }
            Ok(())
        })
        .unwrap();
}

#[cfg(debug_assertions)]
fn configure_mock(state: &AppState) {
    let now = TS.to_string();
    let mock_config = paper_reading_assistant_lib::providers::types::ProviderConfig {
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
}

fn set_openai_prices(state: &AppState, input_price: f64, output_price: f64) {
    state
        .db
        .with_conn(|conn| {
            general::update(
                conn,
                UpdateGeneralSettingsInput {
                    translation_input_price_per_million: Some(Some(input_price)),
                    translation_output_price_per_million: Some(Some(output_price)),
                    ..UpdateGeneralSettingsInput::default()
                },
            )?;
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
    handler: ExecutorHandler,
    requests: Mutex<Vec<TranslationRequest>>,
    calls: AtomicUsize,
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
            handler: Box::new(handler),
            requests: Mutex::new(Vec::new()),
            calls: AtomicUsize::new(0),
        })
    }

    fn echo(local: bool) -> Arc<Self> {
        Self::new(local, |request, _| Ok(echo_outcome(request)))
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
        (self.handler)(&request, call)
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

#[test]
fn whole_paper_plan_reports_counts_and_cost_estimate_only_when_prices_configured() {
    let (_dir, state) = temp_state();
    seed_paper(&state);
    save_three_page_model(&state);
    configure_openai(&state, true);

    let plan = pipeline::whole_paper_plan(&state.db, &state.paths, PAPER_ID).unwrap();
    assert_eq!(plan.total_pages, 3);
    assert_eq!(plan.scanned_pages, vec![2]);
    assert_eq!(plan.total_blocks, 5);
    assert_eq!(plan.translatable_blocks, 4);
    assert_eq!(plan.skipped_blocks, 1);
    assert_eq!(plan.cached_blocks, 0);
    assert_eq!(plan.pending_blocks, 4);
    assert_eq!(plan.pending_pages, 2);
    assert!(plan.route_configured);
    assert_eq!(plan.provider_id.as_deref(), Some("openai"));
    assert_eq!(plan.model.as_deref(), Some("gpt-6-luna"));
    assert!(plan.cloud && !plan.local);
    assert_eq!(plan.target_language, "zh-CN");
    assert!(plan.cost_estimate.is_none());
    assert!(plan.estimated_input_tokens > 0);
    assert!(plan.estimated_output_tokens > 0);
    assert_eq!(plan.local_ollama, None);
    let serialized = serde_json::to_value(&plan).unwrap();
    assert_eq!(serialized["totalPages"], 3);
    assert_eq!(serialized["pendingBlocks"], 4);
    assert!(serialized["costEstimate"].is_null());

    set_openai_prices(&state, 2.0, 8.0);
    let priced = pipeline::whole_paper_plan(&state.db, &state.paths, PAPER_ID).unwrap();
    let cost = priced
        .cost_estimate
        .as_ref()
        .expect("configured prices yield estimate");
    assert_eq!(cost.currency, "USD");
    assert_eq!(cost.input_price_per_million, 2.0);
    assert_eq!(cost.output_price_per_million, 8.0);
    assert!(cost.estimated_cost > 0.0);
    let expected = cost.input_tokens as f64 / 1_000_000.0 * 2.0
        + cost.output_tokens as f64 / 1_000_000.0 * 8.0;
    assert!((cost.estimated_cost - expected).abs() < 1e-9);
    let serialized_cost = serde_json::to_value(&priced).unwrap();
    assert_eq!(serialized_cost["costEstimate"]["currency"], "USD");
    assert!(serialized_cost["costEstimate"]["estimatedCost"].as_f64().unwrap() > 0.0);
}

#[test]
fn whole_paper_plan_shows_cached_and_pending_blocks_and_handles_missing_route() {
    let (_dir, state) = temp_state();
    seed_paper(&state);
    save_three_page_model(&state);
    let unconfigured = pipeline::whole_paper_plan(&state.db, &state.paths, PAPER_ID).unwrap();
    assert!(!unconfigured.route_configured);
    assert_eq!(unconfigured.pending_blocks, 4);
    assert_eq!(
        unconfigured.action.as_deref(),
        Some("open_settings:providers")
    );
    assert!(unconfigured.message.is_some());

    configure_openai(&state, true);
    let missing = pipeline::whole_paper_plan(
        &state.db,
        &state.paths,
        "0193b1a0-0000-7000-8000-000000000999",
    )
    .unwrap_err();
    assert_eq!(missing.kind, ErrorKind::NotFound);
}

async fn run_whole_paper(
    state: &AppState,
    executor: Arc<dyn BatchTranslationExecutor>,
    events: Arc<Mutex<Vec<WholePaperEvent>>>,
) -> pipeline::WholePaperSummary {
    let prepared = pipeline::prepare_whole_paper(
        &state.db,
        &state.paths,
        state.secrets.as_ref(),
        state.providers.as_ref(),
        PAPER_ID,
    )
    .unwrap();
    let sink_events = Arc::clone(&events);
    let sink = Arc::new(move |event: WholePaperEvent| {
        sink_events.lock().unwrap().push(event);
    });
    pipeline::execute_whole_paper(
        prepared,
        Arc::clone(&state.jobs),
        Arc::clone(&state.db),
        Some(executor),
        Arc::new(TranslationConcurrency::default()),
        sink,
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn whole_paper_pause_preserves_completed_entries_and_resume_reuses_cache() {
    let (_dir, state) = temp_state();
    seed_paper(&state);
    save_three_page_model(&state);
    configure_openai(&state, true);

    let jobs = Arc::clone(&state.jobs);
    let job_id_slot: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let job_id_for_sink = Arc::clone(&job_id_slot);
    let jobs_for_sink = Arc::clone(&jobs);
    let sink_events: Arc<Mutex<Vec<WholePaperEvent>>> = Arc::new(Mutex::new(Vec::new()));
    let sink_events_for_sink = Arc::clone(&sink_events);
    let sink = Arc::new(move |event: WholePaperEvent| {
        if let WholePaperEvent::Started { job_id, .. } = &event {
            *job_id_for_sink.lock().unwrap() = Some(job_id.clone());
        }
        sink_events_for_sink.lock().unwrap().push(event.clone());
        if let WholePaperEvent::PageCompleted { page_index, .. } = &event {
            if *page_index == 0 {
                if let Some(job_id) = job_id_for_sink.lock().unwrap().as_deref() {
                    assert!(jobs_for_sink.pause(job_id));
                }
            }
        }
    });
    let prepared = pipeline::prepare_whole_paper(
        &state.db,
        &state.paths,
        state.secrets.as_ref(),
        state.providers.as_ref(),
        PAPER_ID,
    )
    .unwrap();
    let first_executor = TestExecutor::echo(false);
    let first = pipeline::execute_whole_paper(
        prepared,
        Arc::clone(&state.jobs),
        Arc::clone(&state.db),
        Some(first_executor.clone()),
        Arc::new(TranslationConcurrency::new(1, 1)),
        sink,
    )
    .await
    .unwrap();
    assert!(first.paused);
    assert!(!first.cancelled);
    assert_eq!(first.total_pages, 3);
    assert_eq!(first.scanned_pages, vec![2]);
    assert_eq!(first.translated_count, 2);
    assert_eq!(first.cached_count, 0);
    assert_eq!(first.skipped_count, 1);
    assert_eq!(first_executor.call_count(), 1);
    assert_eq!(translation_entry_count(&state), 2);
    let events = sink_events.lock().unwrap().clone();
    assert!(events.iter().any(|event| matches!(
        event,
        WholePaperEvent::Started { total_pages: 3, total_blocks: 5, pending_blocks: 4, .. }
    )));
    assert!(events.iter().any(|event| matches!(
        event,
        WholePaperEvent::PageCompleted { page_index: 0, translated_count: 2, .. }
    )));
    assert!(!events.iter().any(|event| matches!(
        event,
        WholePaperEvent::PageStarted { page_index: 1, .. }
    )));

    // Second run starts from cache: page 0 blocks are not sent again.
    let second_executor = TestExecutor::echo(false);
    let second_events: Arc<Mutex<Vec<WholePaperEvent>>> = Arc::new(Mutex::new(Vec::new()));
    let second = run_whole_paper(
        &state,
        second_executor.clone() as Arc<dyn BatchTranslationExecutor>,
        Arc::clone(&second_events),
    )
    .await;
    assert!(!second.paused);
    assert!(!second.cancelled);
    assert_eq!(second.translated_count, 4);
    assert_eq!(second.cached_count, 2);
    assert_eq!(second.skipped_count, 1);
    assert_eq!(second.failed_count, 0);
    assert_eq!(second_executor.call_count(), 1);
    let sent_ids: Vec<String> = second_executor
        .requests()
        .iter()
        .flat_map(|request| request.blocks.iter().map(|block| block.block_id.clone()))
        .collect();
    assert_eq!(sent_ids.len(), 2);
    assert!(sent_ids.iter().all(|id| id.starts_with("p1-")));
    assert_eq!(translation_entry_count(&state), 4);
    let second_events = second_events.lock().unwrap().clone();
    assert!(second_events.iter().any(|event| matches!(
        event,
        WholePaperEvent::Block {
            block_id,
            status: TranslationBlockStatus::Translated,
            cached: Some(true),
            ..
        } if block_id.starts_with("p0-") && !block_id.contains("formula")
    )));
    assert!(second_events.iter().any(|event| matches!(
        event,
        WholePaperEvent::Completed { paused: false, cancelled: false, .. }
    )));
}

#[tokio::test]
async fn whole_paper_cancel_stops_scheduling_and_keeps_completed_entries() {
    let (_dir, state) = temp_state();
    seed_paper(&state);
    save_three_page_model(&state);
    configure_openai(&state, true);

    let jobs = Arc::clone(&state.jobs);
    let job_id_slot: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let job_id_for_sink = Arc::clone(&job_id_slot);
    let jobs_for_sink = Arc::clone(&jobs);
    let sink = Arc::new(move |event: WholePaperEvent| {
        if let WholePaperEvent::Started { job_id, .. } = &event {
            *job_id_for_sink.lock().unwrap() = Some(job_id.clone());
        }
        if let WholePaperEvent::PageCompleted { page_index, .. } = &event {
            if *page_index == 0 {
                if let Some(job_id) = job_id_for_sink.lock().unwrap().as_deref() {
                    assert!(jobs_for_sink.cancel(job_id));
                }
            }
        }
    });
    let prepared = pipeline::prepare_whole_paper(
        &state.db,
        &state.paths,
        state.secrets.as_ref(),
        state.providers.as_ref(),
        PAPER_ID,
    )
    .unwrap();
    let executor = TestExecutor::echo(false);
    let summary = pipeline::execute_whole_paper(
        prepared,
        Arc::clone(&state.jobs),
        Arc::clone(&state.db),
        Some(executor.clone()),
        Arc::new(TranslationConcurrency::new(1, 1)),
        sink,
    )
    .await
    .unwrap();
    assert!(summary.cancelled);
    assert!(!summary.paused);
    assert_eq!(summary.translated_count, 2);
    assert_eq!(executor.call_count(), 1);
    assert_eq!(translation_entry_count(&state), 2);
}

#[tokio::test]
async fn whole_paper_skips_scanned_pages_without_provider_requests() {
    let (_dir, state) = temp_state();
    seed_paper(&state);
    save_three_page_model(&state);
    configure_openai(&state, true);
    let executor = TestExecutor::echo(false);
    let events: Arc<Mutex<Vec<WholePaperEvent>>> = Arc::new(Mutex::new(Vec::new()));
    let summary = run_whole_paper(
        &state,
        executor.clone() as Arc<dyn BatchTranslationExecutor>,
        Arc::clone(&events),
    )
    .await;
    assert_eq!(summary.total_pages, 3);
    assert_eq!(summary.scanned_pages, vec![2]);
    assert_eq!(summary.translated_count, 4);
    assert_eq!(translation_entry_count(&state), 4);
    let events = events.lock().unwrap().clone();
    assert!(events.iter().any(|event| matches!(
        event,
        WholePaperEvent::PageCompleted { page_index: 2, scanned_page: true, .. }
    )));
    let sent_ids: Vec<String> = executor
        .requests()
        .iter()
        .flat_map(|request| request.blocks.iter().map(|block| block.block_id.clone()))
        .collect();
    assert_eq!(sent_ids.len(), 4);
    assert!(sent_ids.iter().all(|id| !id.starts_with("p2-")));
}

#[cfg(debug_assertions)]
#[tokio::test]
async fn selection_translation_is_transient_and_never_writes_cache_or_page_text() {
    use paper_reading_assistant_lib::providers::TRANSLATION_PROMPT_VERSION;
    let (_dir, state) = temp_state();
    seed_paper(&state);
    configure_mock(&state);
    let source = "We use $x_i^2$ and cite [12].";
    let result = selection::translate_selection(
        &state.db,
        state.secrets.as_ref(),
        state.providers.as_ref(),
        TranslateSelectionRequest {
            paper_id: PAPER_ID.into(),
            text: source.into(),
        },
    )
    .await
    .unwrap();
    assert_eq!(result.target_language, "zh-CN");
    assert_eq!(result.provider_id, "mock");
    assert_eq!(result.provider_label, "Deterministic Mock");
    assert_eq!(result.model, "mock-fast");
    assert!(result.local && !result.cloud);
    assert_eq!(result.prompt_version, TRANSLATION_PROMPT_VERSION);
    assert!(result.translated_text.contains("$x_i^2$"));
    assert!(result.translated_text.contains("[12]"));
    assert!(!result.translated_text.contains("⟦PH"));
    assert!(result.translated_text.contains("mock zh-CN"));
    assert_eq!(translation_entry_count(&state), 0);
    assert!(text_cache::load_text_model(&state.db, &state.paths, PAPER_ID)
        .unwrap()
        .is_none());

    // Blank selections and malformed paper ids are rejected without a request.
    let blank = selection::translate_selection(
        &state.db,
        state.secrets.as_ref(),
        state.providers.as_ref(),
        TranslateSelectionRequest {
            paper_id: PAPER_ID.into(),
            text: "   ".into(),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(blank.kind, ErrorKind::Validation);
    assert_eq!(blank.field.as_deref(), Some("text"));
    let bad_id = selection::translate_selection(
        &state.db,
        state.secrets.as_ref(),
        state.providers.as_ref(),
        TranslateSelectionRequest {
            paper_id: "not-a-uuid".into(),
            text: "Hello".into(),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(bad_id.kind, ErrorKind::Validation);
    assert_eq!(bad_id.field.as_deref(), Some("paperId"));
    assert_eq!(translation_entry_count(&state), 0);
}

#[tokio::test]
async fn selection_translation_rejects_extra_unknown_block_id_from_real_parser() {
    let (_dir, state) = temp_state();
    seed_paper(&state);
    let server = MockHttpServer::start(|req, _index| {
        assert_eq!(req.path, "/v1/chat/completions");
        let content = json!({
            "translations": [
                { "id": "selection", "text": "选区译文" },
                { "id": "extra-unknown", "text": "多余项" }
            ]
        })
        .to_string();
        MockResponse::json(
            200,
            json!({
                "choices": [{
                    "message": { "content": content },
                    "finish_reason": "stop"
                }],
                "usage": { "prompt_tokens": 12, "completion_tokens": 6 }
            }),
        )
    });
    state
        .db
        .with_conn(|conn| {
            service::save_key(
                conn,
                state.secrets.as_ref(),
                ProviderSaveKeyInput {
                    config: ProviderConfigInput {
                        id: Some("openai".into()),
                        preset: Some(ProviderPreset::OpenAi),
                        kind: ProviderKind::OpenAiCompatible,
                        label: "OpenAI".into(),
                        base_url: server.base_url(),
                        enabled: None,
                    },
                    api_key: "sk-test-cloud-1234".into(),
                },
            )?;
            service::acknowledge_disclosure(conn, "openai")?;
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

    let err = selection::translate_selection(
        &state.db,
        state.secrets.as_ref(),
        state.providers.as_ref(),
        TranslateSelectionRequest {
            paper_id: PAPER_ID.into(),
            text: "Attention is all you need.".into(),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(err.kind, ErrorKind::ProviderRequest);
    assert_eq!(err.retryable, Some(false));
    assert_eq!(err.action.as_deref(), Some("retry"));
    assert!(
        err.message.contains("未知") || err.message.contains("extra-unknown"),
        "unexpected selection error: {}",
        err.message
    );
    assert_eq!(server.request_count(), 1);
    assert_eq!(translation_entry_count(&state), 0);
}

#[tokio::test]
async fn selection_translation_respects_privacy_gate_and_never_auto_switches_on_cloud_failure() {
    let (_dir, state) = temp_state();
    seed_paper(&state);
    configure_openai(&state, false);
    let gated = selection::translate_selection(
        &state.db,
        state.secrets.as_ref(),
        state.providers.as_ref(),
        TranslateSelectionRequest {
            paper_id: PAPER_ID.into(),
            text: "Attention is all you need.".into(),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(gated.kind, ErrorKind::Permission);
    assert_eq!(gated.action.as_deref(), Some("show_privacy_disclosure"));
    assert_eq!(gated.provider.as_deref(), Some("openai"));

    let server = MockHttpServer::start(|_req, _index| {
        MockResponse::json(
            401,
            json!({ "error": { "message": "invalid api key", "type": "auth" } }),
        )
    });
    state
        .db
        .with_conn(|conn| {
            service::save_key(
                conn,
                state.secrets.as_ref(),
                ProviderSaveKeyInput {
                    config: ProviderConfigInput {
                        id: Some("openai".into()),
                        preset: Some(ProviderPreset::OpenAi),
                        kind: ProviderKind::OpenAiCompatible,
                        label: "OpenAI".into(),
                        base_url: server.base_url(),
                        enabled: None,
                    },
                    api_key: "sk-test-cloud-1234".into(),
                },
            )?;
            service::acknowledge_disclosure(conn, "openai")?;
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
            service::set_task_default(
                conn,
                SetTaskDefaultInput {
                    task: TaskSlot::Explanation,
                    default: Some(TaskDefault {
                        provider_id: "openai".into(),
                        model: "gpt-6.3-astra".into(),
                    }),
                },
            )?;
            Ok(())
        })
        .unwrap();
    configure_ollama(&state, true, vec!["translategemma:12b".into()]);

    let failure = selection::translate_selection(
        &state.db,
        state.secrets.as_ref(),
        state.providers.as_ref(),
        TranslateSelectionRequest {
            paper_id: PAPER_ID.into(),
            text: "Attention is all you need.".into(),
        },
    )
    .await
    .unwrap_err();
    assert_eq!(failure.kind, ErrorKind::Auth);
    assert_eq!(server.request_count(), 1, "cloud failure is not replayed");
    assert_eq!(translation_entry_count(&state), 0);
    // Provider is not silently switched to local Ollama.
    let defaults = state
        .db
        .with_conn(|conn| service::load_task_defaults(conn))
        .unwrap();
    assert_eq!(
        defaults.translation.as_ref().map(|d| d.provider_id.as_str()),
        Some("openai")
    );
    let route = pipeline::route_info(&state.db, PAPER_ID).unwrap();
    assert!(route.cloud && !route.local);
    let local = route.local_ollama.expect("explicit local target offered");
    assert_eq!(local.provider_id, "ollama");
    assert_eq!(local.model, "translategemma:12b");
}

#[test]
fn route_offers_explicit_local_ollama_target_and_switch_updates_only_translation_default() {
    let (_dir, state) = temp_state();
    seed_paper(&state);
    configure_openai(&state, true);
    state
        .db
        .with_conn(|conn| {
            service::set_task_default(
                conn,
                SetTaskDefaultInput {
                    task: TaskSlot::Explanation,
                    default: Some(TaskDefault {
                        provider_id: "openai".into(),
                        model: "gpt-6.3-astra".into(),
                    }),
                },
            )
        })
        .unwrap();

    // Ollama is disabled by default, so no explicit fallback target is offered.
    let no_local = pipeline::route_info(&state.db, PAPER_ID).unwrap();
    assert_eq!(no_local.local_ollama, None);

    configure_ollama(&state, false, vec!["translategemma:12b".into()]);
    let disabled = pipeline::route_info(&state.db, PAPER_ID).unwrap();
    assert_eq!(disabled.local_ollama, None);

    configure_ollama(&state, true, vec!["translategemma:12b".into()]);
    let route = pipeline::route_info(&state.db, PAPER_ID).unwrap();
    let target = route.local_ollama.as_ref().expect("local target");
    assert_eq!(target.provider_id, "ollama");
    assert_eq!(target.provider_label, "Ollama（本地）");
    assert_eq!(target.model, "translategemma:12b");

    let switched = pipeline::switch_to_local_ollama(&state.db, PAPER_ID).unwrap();
    assert!(switched.configured);
    assert!(switched.local && !switched.cloud);
    assert_eq!(switched.provider_id.as_deref(), Some("ollama"));
    assert_eq!(switched.model.as_deref(), Some("translategemma:12b"));
    let defaults = state
        .db
        .with_conn(|conn| service::load_task_defaults(conn))
        .unwrap();
    assert_eq!(
        defaults.translation.as_ref().map(|d| d.provider_id.as_str()),
        Some("ollama")
    );
    assert_eq!(
        defaults.explanation.as_ref().map(|d| d.provider_id.as_str()),
        Some("openai")
    );
    assert_eq!(
        defaults.explanation.as_ref().map(|d| d.model.as_str()),
        Some("gpt-6.3-astra")
    );

    let (_dir2, bare) = temp_state();
    seed_paper(&bare);
    configure_openai(&bare, true);
    let err = pipeline::switch_to_local_ollama(&bare.db, PAPER_ID).unwrap_err();
    assert_eq!(err.kind, ErrorKind::Validation);
    assert_eq!(err.field.as_deref(), Some("localOllama"));
    assert_eq!(err.action.as_deref(), Some("open_settings:providers"));
}

#[test]
fn general_settings_validate_optional_price_configuration() {
    let (_dir, state) = temp_state();
    let snapshot = state.db.with_conn(|conn| general::snapshot(conn)).unwrap();
    assert_eq!(snapshot.translation_input_price_per_million, None);
    assert_eq!(snapshot.translation_output_price_per_million, None);
    let json = serde_json::to_value(&snapshot).unwrap();
    assert!(json["translationInputPricePerMillion"].is_null());

    let updated = state
        .db
        .with_conn(|conn| {
            general::update(
                conn,
                UpdateGeneralSettingsInput {
                    translation_input_price_per_million: Some(Some(1.25)),
                    translation_output_price_per_million: Some(Some(5.0)),
                    ..UpdateGeneralSettingsInput::default()
                },
            )
        })
        .unwrap();
    assert_eq!(updated.translation_input_price_per_million, Some(1.25));
    assert_eq!(updated.translation_output_price_per_million, Some(5.0));

    // Explicit null clears a configured price.
    let cleared = state
        .db
        .with_conn(|conn| {
            general::update(
                conn,
                UpdateGeneralSettingsInput {
                    translation_input_price_per_million: Some(None),
                    ..UpdateGeneralSettingsInput::default()
                },
            )
        })
        .unwrap();
    assert_eq!(cleared.translation_input_price_per_million, None);
    assert_eq!(cleared.translation_output_price_per_million, Some(5.0));

    for invalid in [-1.0, f64::NAN, f64::INFINITY, 1_000_000.0] {
        let err = state
            .db
            .with_conn(|conn| {
                general::update(
                    conn,
                    UpdateGeneralSettingsInput {
                        translation_input_price_per_million: Some(Some(invalid)),
                        ..UpdateGeneralSettingsInput::default()
                    },
                )
            })
            .unwrap_err();
        assert_eq!(err.kind, ErrorKind::Validation);
        assert_eq!(
            err.field.as_deref(),
            Some("translationInputPricePerMillion")
        );
    }
}
