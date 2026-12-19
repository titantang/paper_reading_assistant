use async_trait::async_trait;
use paper_reading_assistant_lib::ai::context::{AiAnchorInput, AiAnchorKind, AiContextOptions};
use paper_reading_assistant_lib::ai::excerpts::{
    self, DeleteAiExcerptRequest, EditAiExcerptRequest, SaveAiExcerptRequest,
    UpdateAiExcerptFromMessageRequest,
};
use paper_reading_assistant_lib::ai::service::{
    self as ai_service, prepare_ask_with_options, AiAskRequest, AiPreviewRequest,
    AiRegenerateRequest, AiStreamExecutor,
};
use paper_reading_assistant_lib::annotations::{self, AnnotationHistory, CreateHighlightRequest};
use paper_reading_assistant_lib::error::{AppError, ErrorKind};
use paper_reading_assistant_lib::platform::paths::AppPaths;
use paper_reading_assistant_lib::platform::secrets::MemorySecretStore;
use paper_reading_assistant_lib::providers::registry::ProviderRegistry;
use paper_reading_assistant_lib::providers::service;
use paper_reading_assistant_lib::providers::types::{
    ChatRequest, ProviderConfigInput, ProviderKind, ProviderPreset, SetTaskDefaultInput,
    StreamOutcome, TaskDefault, TaskSlot, TokenUsage,
};
use paper_reading_assistant_lib::state::AppState;
use paper_reading_assistant_lib::text_cache;
use rusqlite::params;
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tokio_util::sync::CancellationToken;

const PAPER_ID: &str = "0193b1a0-0000-7000-8000-000000000001";
const TS: &str = "2026-12-19T00:00:00.000Z";
const SECOND_PAGE_SECRET: &str = "SECOND_PAGE_ONLY_CONTENT_DO_NOT_SEND";

fn temp_state() -> (tempfile::TempDir, AppState) {
    let dir = tempfile::tempdir().unwrap();
    let paths = AppPaths::from_roots(
        dir.path().join("data"),
        dir.path().join("cache"),
        dir.path().join("logs"),
    );
    let secrets = Arc::new(MemorySecretStore::new());
    let state =
        AppState::initialize_with(paths, secrets, Arc::new(ProviderRegistry::new())).unwrap();
    (dir, state)
}

fn seed_paper(state: &AppState) {
    state
        .db
        .with_conn(|conn| {
            conn.execute(
                "INSERT INTO papers
                   (id, title, authors_json, year, venue, doi, arxiv, target_language, tags_json, created_at, updated_at)
                 VALUES (?1, 'Attention Is All You Need', '[\"Vaswani\", \"Shazeer\"]', 2017, NULL, NULL, NULL, NULL, '[]', ?2, ?2)",
                params![PAPER_ID, TS],
            )?;
            conn.execute(
                "INSERT INTO paper_files
                   (id, paper_id, sha256, relative_path, original_filename, byte_size, page_count, imported_at, updated_at)
                 VALUES ('file-1', ?1, '1111111111111111111111111111111111111111111111111111111111111111', ?2, 'paper.pdf', 1024, 2, ?3, ?3)",
                params![PAPER_ID, format!("library/pdfs/{PAPER_ID}.pdf"), TS],
            )?;
            Ok(())
        })
        .unwrap();
}

fn block_json(page_index: i64, block_index: i64, text: &str) -> Value {
    json!({
        "id": format!("p{page_index}-b{block_index}-{block_index:016x}"),
        "pageIndex": page_index,
        "blockIndex": block_index,
        "kind": "body",
        "confidence": 0.95,
        "text": text,
        "bbox": [0.1, 0.2, 0.9, 0.3],
        "column": 0,
        "lineCount": 1,
        "translatable": true,
        "skipReason": null
    })
}

fn block_id(page_index: i64, block_index: i64) -> String {
    format!("p{page_index}-b{block_index}-{block_index:016x}")
}

fn seed_text_model(state: &AppState) {
    let pages = json!({
        "schemaVersion": 1,
        "pipelineVersion": "text-blocks-v1",
        "scannedPages": [],
        "pages": [
            {
                "pageIndex": 0,
                "isScanned": false,
                "width": 612.0,
                "height": 792.0,
                "blocks": [
                    block_json(0, 0, "Before paragraph text."),
                    block_json(0, 1, "Attention is all you need"),
                    block_json(0, 2, "After paragraph text."),
                ]
            },
            {
                "pageIndex": 1,
                "isScanned": false,
                "width": 612.0,
                "height": 792.0,
                "blocks": [block_json(1, 0, SECOND_PAGE_SECRET)]
            }
        ]
    });
    text_cache::save_text_model(&state.db, &state.paths, PAPER_ID, &pages).unwrap();
}

fn configure_local(state: &AppState) {
    state
        .db
        .with_conn(|conn| {
            service::save_config(
                conn,
                ProviderConfigInput {
                    id: Some("ollama".into()),
                    preset: Some(ProviderPreset::Ollama),
                    kind: ProviderKind::Ollama,
                    label: "Ollama（本地）".into(),
                    base_url: "http://127.0.0.1:11434".into(),
                    enabled: Some(true),
                },
            )?;
            service::set_task_default(
                conn,
                SetTaskDefaultInput {
                    task: TaskSlot::Explanation,
                    default: Some(TaskDefault {
                        provider_id: "ollama".into(),
                        model: "explain-local".into(),
                    }),
                },
            )?;
            Ok(())
        })
        .unwrap();
}

fn page_anchor(page_index: i64) -> AiAnchorInput {
    AiAnchorInput {
        kind: AiAnchorKind::Page,
        highlight_id: None,
        page_index: Some(page_index),
        block_id: None,
        quote: None,
        text_start: None,
        text_end: None,
        quote_prefix: None,
        quote_suffix: None,
        rects: None,
    }
}

fn selection_anchor() -> AiAnchorInput {
    AiAnchorInput {
        kind: AiAnchorKind::Selection,
        highlight_id: None,
        page_index: Some(0),
        block_id: None,
        quote: Some("Attention is all you need".into()),
        text_start: Some(25),
        text_end: Some(50),
        quote_prefix: Some("Before ".into()),
        quote_suffix: Some(" After".into()),
        rects: Some(vec![[0.1, 0.4, 0.8, 0.5]]),
    }
}

fn paper_anchor() -> AiAnchorInput {
    AiAnchorInput {
        kind: AiAnchorKind::Paper,
        highlight_id: None,
        page_index: None,
        block_id: None,
        quote: None,
        text_start: None,
        text_end: None,
        quote_prefix: None,
        quote_suffix: None,
        rects: None,
    }
}

#[derive(Clone)]
enum Script {
    Success {
        deltas: Vec<String>,
    },
    Truncated {
        deltas: Vec<String>,
        finish_reason: String,
    },
    FailBefore(AppError),
    MidStream {
        deltas: Vec<String>,
        error: AppError,
    },
}

struct TestExecutor {
    scripts: Mutex<VecDeque<Script>>,
    requests: Mutex<Vec<ChatRequest>>,
    calls: AtomicUsize,
}

impl TestExecutor {
    fn new(scripts: Vec<Script>) -> Arc<Self> {
        Arc::new(Self {
            scripts: Mutex::new(scripts.into()),
            requests: Mutex::new(Vec::new()),
            calls: AtomicUsize::new(0),
        })
    }

    fn requests(&self) -> Vec<ChatRequest> {
        self.requests.lock().unwrap().clone()
    }
}

fn ok(deltas: &[&str]) -> Script {
    Script::Success {
        deltas: deltas.iter().map(|s| s.to_string()).collect(),
    }
}

#[async_trait]
impl AiStreamExecutor for TestExecutor {
    async fn stream_chat(
        &self,
        request: ChatRequest,
        on_delta: &mut (dyn FnMut(String) + Send),
        _cancel: CancellationToken,
    ) -> Result<StreamOutcome, AppError> {
        self.requests.lock().unwrap().push(request.clone());
        self.calls.fetch_add(1, Ordering::SeqCst);
        let script = self
            .scripts
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(|| Script::FailBefore(AppError::internal("no script")));
        match script {
            Script::Success { deltas } => {
                let mut text = String::new();
                for delta in deltas {
                    text.push_str(&delta);
                    on_delta(delta);
                }
                Ok(StreamOutcome {
                    model: Some(request.model.clone()),
                    text,
                    usage: TokenUsage {
                        input_tokens: Some(10),
                        output_tokens: Some(5),
                    },
                    finish_reason: Some("stop".into()),
                })
            }
            Script::Truncated {
                deltas,
                finish_reason,
            } => {
                let mut text = String::new();
                for delta in deltas {
                    text.push_str(&delta);
                    on_delta(delta);
                }
                Ok(StreamOutcome {
                    model: Some(request.model.clone()),
                    text,
                    usage: TokenUsage {
                        input_tokens: Some(10),
                        output_tokens: Some(5),
                    },
                    finish_reason: Some(finish_reason),
                })
            }
            Script::FailBefore(error) => Err(error),
            Script::MidStream { deltas, error } => {
                for delta in deltas {
                    on_delta(delta);
                }
                Err(error)
            }
        }
    }
}

async fn run_ask_with_options(
    state: &AppState,
    executor: Arc<TestExecutor>,
    question: &str,
    anchor: AiAnchorInput,
    options: &AiContextOptions,
    current_page_index: Option<i64>,
) -> paper_reading_assistant_lib::ai::AiRunResult {
    let request = AiAskRequest {
        paper_id: PAPER_ID.into(),
        thread_id: None,
        anchor: Some(anchor),
        question: question.into(),
        provider_id: None,
        model: None,
    };
    let prepared = prepare_ask_with_options(
        &state.db,
        &state.paths,
        state.secrets.as_ref(),
        state.providers.as_ref(),
        &request,
        options,
        current_page_index,
    )
    .unwrap();
    let sink: ai_service::AiEventSink = Arc::new(|_| {});
    ai_service::execute_ai_run(
        prepared,
        Arc::clone(&state.jobs),
        Arc::clone(&state.db),
        executor,
        sink,
    )
    .await
    .unwrap()
}

async fn run_ask(
    state: &AppState,
    executor: Arc<TestExecutor>,
    anchor: AiAnchorInput,
    question: &str,
) -> paper_reading_assistant_lib::ai::AiRunResult {
    run_ask_with_options(
        state,
        executor,
        question,
        anchor,
        &AiContextOptions::default(),
        None,
    )
    .await
}

async fn run_regenerate(
    state: &AppState,
    executor: Arc<TestExecutor>,
    assistant_message_id: &str,
) -> paper_reading_assistant_lib::ai::AiRunResult {
    let prepared = ai_service::prepare_regenerate(
        &state.db,
        &state.paths,
        state.secrets.as_ref(),
        state.providers.as_ref(),
        &AiRegenerateRequest {
            paper_id: PAPER_ID.into(),
            assistant_message_id: assistant_message_id.into(),
        },
    )
    .unwrap();
    let sink: ai_service::AiEventSink = Arc::new(|_| {});
    ai_service::execute_ai_run(
        prepared,
        Arc::clone(&state.jobs),
        Arc::clone(&state.db),
        executor,
        sink,
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn truncated_answers_are_incomplete_and_cannot_be_saved_as_excerpts() {
    let (_dir, state) = temp_state();
    seed_paper(&state);
    seed_text_model(&state);
    configure_local(&state);

    for finish_reason in ["length", "max_tokens"] {
        let executor = TestExecutor::new(vec![Script::Truncated {
            deltas: vec!["截断".into(), "回答".into()],
            finish_reason: finish_reason.to_string(),
        }]);
        let result = run_ask(
            &state,
            executor,
            selection_anchor(),
            &format!("请解释 {finish_reason}"),
        )
        .await;
        assert_eq!(
            result.assistant_message.status, "incomplete",
            "finish_reason={finish_reason} must not be marked complete"
        );
        assert_eq!(result.assistant_message.content_markdown, "截断回答");
        let error = result
            .assistant_message
            .error
            .as_ref()
            .expect("truncation classification");
        assert_eq!(error.kind, ErrorKind::ProviderRequest);
        assert_eq!(error.retryable, Some(false));
        assert!(
            error.message.contains(finish_reason),
            "error should explain finish reason: {}",
            error.message
        );

        let save_err = excerpts::save_excerpt(
            &state.db,
            &SaveAiExcerptRequest {
                paper_id: PAPER_ID.into(),
                assistant_message_id: result.assistant_message.id.clone(),
                page_index: None,
            },
        )
        .unwrap_err();
        assert_eq!(save_err.kind, ErrorKind::Validation);
        assert_eq!(save_err.field.as_deref(), Some("assistantMessageId"));
    }
}

#[test]
fn preview_context_defaults_to_current_page_and_explicit_options_expand_payload() {
    let (_dir, state) = temp_state();
    seed_paper(&state);
    seed_text_model(&state);

    // Free input without Selection/Highlight anchor defaults to the current
    // page Text Blocks + metadata (never the whole paper).
    let default_preview = ai_service::preview_context(
        &state.db,
        &state.paths,
        &AiPreviewRequest {
            paper_id: PAPER_ID.into(),
            thread_id: None,
            anchor: Some(page_anchor(0)),
            question: "这一页讲了什么？".into(),
            context_options: AiContextOptions::default(),
            current_page_index: None,
            provider_id: None,
            model: None,
        },
    )
    .unwrap();
    let default_user = default_preview.messages.last().unwrap().content.clone();
    assert!(default_user.contains("Before paragraph text."));
    assert!(default_user.contains("Attention is all you need"));
    assert!(default_user.contains("After paragraph text."));
    assert!(default_user.contains("Title: Attention Is All You Need"));
    assert!(!default_user.contains(SECOND_PAGE_SECRET));
    assert_eq!(default_preview.metadata.scope, "current_page");
    assert_eq!(
        default_preview.metadata.included_block_ids,
        vec![block_id(0, 0), block_id(0, 1), block_id(0, 2)]
    );
    assert!(!default_preview.metadata.context_options.include_full_paper);

    // A Paper anchor with a current page supplied still defaults to that page,
    // not the whole paper.
    let paper_preview = ai_service::preview_context(
        &state.db,
        &state.paths,
        &AiPreviewRequest {
            paper_id: PAPER_ID.into(),
            thread_id: None,
            anchor: Some(paper_anchor()),
            question: "当前页有什么？".into(),
            context_options: AiContextOptions::default(),
            current_page_index: Some(1),
            provider_id: None,
            model: None,
        },
    )
    .unwrap();
    let paper_user = paper_preview.messages.last().unwrap().content.clone();
    assert!(paper_user.contains(SECOND_PAGE_SECRET));
    assert!(!paper_user.contains("Before paragraph text."));
    assert_eq!(paper_preview.metadata.scope, "current_page");
    assert_eq!(paper_preview.metadata.page_index, Some(1));

    // Adding adjacent blocks expands beyond the current page in reading order.
    let adjacent = ai_service::preview_context(
        &state.db,
        &state.paths,
        &AiPreviewRequest {
            paper_id: PAPER_ID.into(),
            thread_id: None,
            anchor: Some(page_anchor(0)),
            question: "加上相邻块".into(),
            context_options: AiContextOptions {
                include_adjacent_blocks: true,
                ..AiContextOptions::default()
            },
            current_page_index: None,
            provider_id: None,
            model: None,
        },
    )
    .unwrap();
    assert!(adjacent
        .messages
        .last()
        .unwrap()
        .content
        .contains(SECOND_PAGE_SECRET));
    assert!(adjacent
        .metadata
        .included_block_ids
        .contains(&block_id(1, 0)));
    assert!(adjacent.metadata.context_options.include_adjacent_blocks);

    // Current-page option adds the whole page for an anchored selection.
    let current_page = ai_service::preview_context(
        &state.db,
        &state.paths,
        &AiPreviewRequest {
            paper_id: PAPER_ID.into(),
            thread_id: None,
            anchor: Some(selection_anchor()),
            question: "当前页".into(),
            context_options: AiContextOptions {
                include_current_page: true,
                ..AiContextOptions::default()
            },
            current_page_index: None,
            provider_id: None,
            model: None,
        },
    )
    .unwrap();
    assert!(current_page.metadata.context_options.include_current_page);
    assert!(current_page
        .messages
        .last()
        .unwrap()
        .content
        .contains("Before paragraph text."));

    // Whole-paper requires explicit opt-in and reports its size/token growth.
    let full = ai_service::preview_context(
        &state.db,
        &state.paths,
        &AiPreviewRequest {
            paper_id: PAPER_ID.into(),
            thread_id: None,
            anchor: Some(page_anchor(0)),
            question: "整篇总结".into(),
            context_options: AiContextOptions {
                include_full_paper: true,
                ..AiContextOptions::default()
            },
            current_page_index: None,
            provider_id: None,
            model: None,
        },
    )
    .unwrap();
    let full_user = full.messages.last().unwrap().content.clone();
    assert!(full_user.contains(SECOND_PAGE_SECRET));
    assert!(full_user.contains("Before paragraph text."));
    assert_eq!(full.metadata.scope, "whole_paper");
    assert!(full.metadata.source_chars > default_preview.metadata.source_chars);
    assert!(full.metadata.estimated_input_tokens > default_preview.metadata.estimated_input_tokens);
    assert!(full.metadata.context_options.include_full_paper);

    // Preview is read-only and never creates threads/messages or calls providers.
    let counts: (i64, i64) = state
        .db
        .with_conn(|conn| {
            Ok((
                conn.query_row("SELECT COUNT(*) FROM ai_threads", [], |r| r.get(0))?,
                conn.query_row("SELECT COUNT(*) FROM ai_messages", [], |r| r.get(0))?,
            ))
        })
        .unwrap();
    assert_eq!(counts, (0, 0));
}

#[tokio::test]
async fn ask_with_whole_paper_option_sends_payload_and_regenerate_reuses_context_options() {
    let (_dir, state) = temp_state();
    seed_paper(&state);
    seed_text_model(&state);
    configure_local(&state);
    let executor = TestExecutor::new(vec![ok(&["整篇回答"]), ok(&["重答"])]);

    let options = AiContextOptions {
        include_full_paper: true,
        ..AiContextOptions::default()
    };
    let first = run_ask_with_options(
        &state,
        Arc::clone(&executor),
        "总结整篇",
        page_anchor(0),
        &options,
        Some(0),
    )
    .await;
    let first_request = &executor.requests()[0];
    let first_user = first_request.messages.last().unwrap().content.clone();
    assert!(first_user.contains(SECOND_PAGE_SECRET));
    assert_eq!(
        first.preview.messages.last().unwrap().content,
        first_user,
        "preview reflects the actual turn payload"
    );
    let metadata = first.assistant_message.context_metadata.as_ref().unwrap();
    assert_eq!(metadata.scope, "whole_paper");
    assert!(metadata.context_options.include_full_paper);

    // Stored context_json carries options metadata only, never paper text.
    let raw: String = state
        .db
        .with_conn(|conn| {
            conn.query_row(
                "SELECT context_json FROM ai_messages WHERE id = ?1",
                [&first.thread.messages[0].id],
                |row| row.get(0),
            )
            .map_err(AppError::from)
        })
        .unwrap();
    assert!(raw.contains("\"includeFullPaper\":true"));
    assert!(!raw.contains(SECOND_PAGE_SECRET));
    assert!(!raw.contains("Before paragraph text."));

    // Regenerate reuses the same (unchanged) context options.
    let regen = run_regenerate(&state, Arc::clone(&executor), &first.assistant_message.id).await;
    let regen_user = executor.requests()[1]
        .messages
        .last()
        .unwrap()
        .content
        .clone();
    assert!(regen_user.contains(SECOND_PAGE_SECRET));
    assert_eq!(regen.assistant_message.status, "complete");
    assert!(
        regen
            .assistant_message
            .context_metadata
            .as_ref()
            .unwrap()
            .context_options
            .include_full_paper
    );
}

#[tokio::test]
async fn excerpt_save_is_idempotent_anchored_and_does_not_change_highlight_or_thread() {
    let (_dir, state) = temp_state();
    seed_paper(&state);
    seed_text_model(&state);
    configure_local(&state);
    let history = AnnotationHistory::new();
    let created = annotations::create_highlight(
        &state.db,
        &history,
        &CreateHighlightRequest {
            paper_id: PAPER_ID.into(),
            page_index: 0,
            text_start: 25,
            text_end: 50,
            quote_exact: "Attention is all you need".into(),
            quote_prefix: Some("Before ".into()),
            quote_suffix: Some(" After".into()),
            rects: vec![[0.1, 0.4, 0.8, 0.5]],
            color_key: "yellow".into(),
            translation_snapshot: None,
        },
    )
    .unwrap();
    let highlight_id = created.highlights[0].id.clone();
    let before_snapshot = annotations::load_snapshot(&state.db, &history, PAPER_ID).unwrap();

    let executor = TestExecutor::new(vec![ok(&["**解释**\n\n这是完整回答"])]);
    let run = run_ask(
        &state,
        Arc::clone(&executor),
        AiAnchorInput {
            kind: AiAnchorKind::Highlight,
            highlight_id: Some(highlight_id.clone()),
            page_index: Some(0),
            block_id: None,
            quote: None,
            text_start: None,
            text_end: None,
            quote_prefix: None,
            quote_suffix: None,
            rects: None,
        },
        "请解释这个高亮",
    )
    .await;
    let thread_before = ai_service::thread_detail(&state.db, &run.thread.id).unwrap();

    // Incomplete/failed answers cannot be saved.
    let incomplete_executor = TestExecutor::new(vec![Script::MidStream {
        deltas: vec!["部分".into()],
        error: AppError::network("流中断"),
    }]);
    let incomplete = run_ask(&state, incomplete_executor, page_anchor(0), "不完整回答").await;
    assert_eq!(incomplete.assistant_message.status, "incomplete");
    let err = excerpts::save_excerpt(
        &state.db,
        &SaveAiExcerptRequest {
            paper_id: PAPER_ID.into(),
            assistant_message_id: incomplete.assistant_message.id.clone(),
            page_index: None,
        },
    )
    .unwrap_err();
    assert_eq!(err.kind, ErrorKind::Validation);

    let failed_executor = TestExecutor::new(vec![Script::FailBefore(AppError::network("失败"))]);
    let failed = run_ask(&state, failed_executor, page_anchor(0), "失败回答").await;
    assert_eq!(failed.assistant_message.status, "failed");
    let err = excerpts::save_excerpt(
        &state.db,
        &SaveAiExcerptRequest {
            paper_id: PAPER_ID.into(),
            assistant_message_id: failed.assistant_message.id.clone(),
            page_index: None,
        },
    )
    .unwrap_err();
    assert_eq!(err.kind, ErrorKind::Validation);

    // Complete answer saves as an anchored AI Excerpt.
    let saved = excerpts::save_excerpt(
        &state.db,
        &SaveAiExcerptRequest {
            paper_id: PAPER_ID.into(),
            assistant_message_id: run.assistant_message.id.clone(),
            page_index: None,
        },
    )
    .unwrap();
    assert!(saved.created);
    let excerpt = saved.excerpt;
    assert_eq!(excerpt.anchor_kind, AiAnchorKind::Highlight);
    assert_eq!(excerpt.highlight_id.as_deref(), Some(highlight_id.as_str()));
    assert_eq!(excerpt.page_index, Some(0));
    assert_eq!(excerpt.anchor.kind, AiAnchorKind::Highlight);
    assert_eq!(
        excerpt.anchor.quote.as_deref(),
        Some("Attention is all you need")
    );
    assert_eq!(excerpt.question_markdown, "请解释这个高亮");
    assert_eq!(excerpt.answer_markdown, "**解释**\n\n这是完整回答");
    assert_eq!(excerpt.provider_id, "ollama");
    assert_eq!(excerpt.model_id, "explain-local");
    assert_eq!(excerpt.prompt_version, "explanation-v1");
    assert_eq!(
        excerpt.source_thread_id.as_deref(),
        Some(run.thread.id.as_str())
    );
    assert_eq!(
        excerpt.source_message_id.as_deref(),
        Some(run.assistant_message.id.as_str())
    );
    assert_eq!(
        excerpt.source_question_message_id.as_deref(),
        Some(run.thread.messages[0].id.as_str())
    );
    assert!(excerpt.created_at.ends_with('Z'));
    assert_eq!(excerpt.created_at, excerpt.updated_at);

    // Saving the same source message again is idempotent.
    let duplicate = excerpts::save_excerpt(
        &state.db,
        &SaveAiExcerptRequest {
            paper_id: PAPER_ID.into(),
            assistant_message_id: run.assistant_message.id.clone(),
            page_index: None,
        },
    )
    .unwrap();
    assert!(!duplicate.created);
    assert_eq!(duplicate.excerpt.id, excerpt.id);
    assert_eq!(
        excerpts::list_excerpts(&state.db, PAPER_ID).unwrap().len(),
        1
    );

    // AI answers are never saved as Highlights and never mutate the original.
    let after_snapshot = annotations::load_snapshot(&state.db, &history, PAPER_ID).unwrap();
    assert_eq!(before_snapshot, after_snapshot);
    assert_eq!(after_snapshot.highlights.len(), 1);
    let thread_after = ai_service::thread_detail(&state.db, &run.thread.id).unwrap();
    assert_eq!(thread_before.messages.len(), thread_after.messages.len());
    assert_eq!(thread_before.messages[0].content_markdown, "请解释这个高亮");
}

#[tokio::test]
async fn excerpt_can_be_edited_and_deleted_independently() {
    let (_dir, state) = temp_state();
    seed_paper(&state);
    seed_text_model(&state);
    configure_local(&state);
    let history = AnnotationHistory::new();
    let created = annotations::create_highlight(
        &state.db,
        &history,
        &CreateHighlightRequest {
            paper_id: PAPER_ID.into(),
            page_index: 0,
            text_start: 25,
            text_end: 50,
            quote_exact: "Attention is all you need".into(),
            quote_prefix: None,
            quote_suffix: None,
            rects: vec![[0.1, 0.4, 0.8, 0.5]],
            color_key: "green".into(),
            translation_snapshot: None,
        },
    )
    .unwrap();
    let highlight_id = created.highlights[0].id.clone();
    let executor = TestExecutor::new(vec![ok(&["原始回答"])]);
    let run = run_ask(
        &state,
        executor,
        AiAnchorInput {
            kind: AiAnchorKind::Highlight,
            highlight_id: Some(highlight_id.clone()),
            page_index: Some(0),
            block_id: None,
            quote: None,
            text_start: None,
            text_end: None,
            quote_prefix: None,
            quote_suffix: None,
            rects: None,
        },
        "原问题",
    )
    .await;
    let saved = excerpts::save_excerpt(
        &state.db,
        &SaveAiExcerptRequest {
            paper_id: PAPER_ID.into(),
            assistant_message_id: run.assistant_message.id.clone(),
            page_index: None,
        },
    )
    .unwrap()
    .excerpt;

    std::thread::sleep(std::time::Duration::from_millis(2));
    let edited = excerpts::edit_excerpt(
        &state.db,
        &EditAiExcerptRequest {
            paper_id: PAPER_ID.into(),
            excerpt_id: saved.id.clone(),
            question_markdown: Some("编辑后的问题".into()),
            answer_markdown: Some("编辑后的回答".into()),
        },
    )
    .unwrap();
    assert_eq!(edited.id, saved.id);
    assert_eq!(edited.created_at, saved.created_at);
    assert!(edited.updated_at > saved.updated_at);
    assert_eq!(edited.question_markdown, "编辑后的问题");
    assert_eq!(edited.answer_markdown, "编辑后的回答");

    // Editing the excerpt does not affect the Highlight or the AI Thread.
    let snapshot = annotations::load_snapshot(&state.db, &history, PAPER_ID).unwrap();
    assert_eq!(snapshot.highlights.len(), 1);
    assert_eq!(snapshot.highlights[0].id, highlight_id);
    assert_eq!(snapshot.highlights[0].color_key, "green");
    let thread = ai_service::thread_detail(&state.db, &run.thread.id).unwrap();
    assert_eq!(thread.messages.len(), 2);
    assert_eq!(thread.messages[1].content_markdown, "原始回答");

    // Deleting the excerpt leaves the Highlight and Thread untouched.
    assert!(excerpts::delete_excerpt(
        &state.db,
        &DeleteAiExcerptRequest {
            paper_id: PAPER_ID.into(),
            excerpt_id: saved.id.clone(),
        },
    )
    .unwrap());
    assert!(excerpts::list_excerpts(&state.db, PAPER_ID)
        .unwrap()
        .is_empty());
    let snapshot = annotations::load_snapshot(&state.db, &history, PAPER_ID).unwrap();
    assert_eq!(snapshot.highlights.len(), 1);
    let thread = ai_service::thread_detail(&state.db, &run.thread.id).unwrap();
    assert_eq!(thread.messages.len(), 2);

    // Editing/deleting invalid or foreign ids returns not_found/validation.
    let err = excerpts::delete_excerpt(
        &state.db,
        &DeleteAiExcerptRequest {
            paper_id: PAPER_ID.into(),
            excerpt_id: saved.id,
        },
    )
    .unwrap_err();
    assert_eq!(err.kind, ErrorKind::NotFound);
}

#[tokio::test]
async fn regenerated_answer_requires_explicit_update_instead_of_silent_overwrite_or_duplicate() {
    let (_dir, state) = temp_state();
    seed_paper(&state);
    seed_text_model(&state);
    configure_local(&state);
    let executor = TestExecutor::new(vec![ok(&["旧回答"]), ok(&["新回答"])]);
    let first = run_ask(&state, Arc::clone(&executor), selection_anchor(), "请解释").await;
    let saved = excerpts::save_excerpt(
        &state.db,
        &SaveAiExcerptRequest {
            paper_id: PAPER_ID.into(),
            assistant_message_id: first.assistant_message.id.clone(),
            page_index: None,
        },
    )
    .unwrap()
    .excerpt;
    let old_answer = saved.answer_markdown.clone();
    let old_created_at = saved.created_at.clone();

    // Regenerate: old answer is superseded, the saved excerpt is NOT silently
    // overwritten.
    let regen = run_regenerate(&state, Arc::clone(&executor), &first.assistant_message.id).await;
    assert_eq!(regen.assistant_message.status, "complete");
    assert_ne!(regen.assistant_message.id, first.assistant_message.id);
    let still = excerpts::list_excerpts(&state.db, PAPER_ID).unwrap();
    assert_eq!(still.len(), 1);
    assert_eq!(still[0].answer_markdown, old_answer);
    assert_eq!(
        still[0].source_message_id.as_deref(),
        Some(first.assistant_message.id.as_str())
    );

    // Another explicit save from the regenerated message must not create a
    // duplicate excerpt for the same question turn.
    let err = excerpts::save_excerpt(
        &state.db,
        &SaveAiExcerptRequest {
            paper_id: PAPER_ID.into(),
            assistant_message_id: regen.assistant_message.id.clone(),
            page_index: None,
        },
    )
    .unwrap_err();
    assert_eq!(err.kind, ErrorKind::Conflict);

    // Updating from an incomplete answer is rejected.
    let incomplete_executor = TestExecutor::new(vec![Script::MidStream {
        deltas: vec!["部分".into()],
        error: AppError::network("中断"),
    }]);
    let incomplete_thread = run_ask(
        &state,
        incomplete_executor,
        selection_anchor(),
        "另一个问题",
    )
    .await;
    let err = excerpts::update_excerpt_from_message(
        &state.db,
        &UpdateAiExcerptFromMessageRequest {
            paper_id: PAPER_ID.into(),
            excerpt_id: saved.id.clone(),
            assistant_message_id: incomplete_thread.assistant_message.id,
        },
    )
    .unwrap_err();
    assert_eq!(err.kind, ErrorKind::Validation);

    // Explicit update replaces answer/provider/model/prompt/source message while
    // keeping excerpt identity and created time.
    std::thread::sleep(std::time::Duration::from_millis(2));
    let updated = excerpts::update_excerpt_from_message(
        &state.db,
        &UpdateAiExcerptFromMessageRequest {
            paper_id: PAPER_ID.into(),
            excerpt_id: saved.id.clone(),
            assistant_message_id: regen.assistant_message.id.clone(),
        },
    )
    .unwrap();
    assert_eq!(updated.id, saved.id);
    assert_eq!(updated.created_at, old_created_at);
    assert!(updated.updated_at > saved.updated_at);
    assert_eq!(updated.answer_markdown, "新回答");
    assert_eq!(
        updated.source_message_id.as_deref(),
        Some(regen.assistant_message.id.as_str())
    );
    assert_eq!(
        updated.source_thread_id.as_deref(),
        Some(regen.thread.id.as_str())
    );
    let list = excerpts::list_excerpts(&state.db, PAPER_ID).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].answer_markdown, "新回答");
}

#[tokio::test]
async fn paper_and_page_excerpts_keep_page_info_and_survive_history_clear() {
    let (_dir, state) = temp_state();
    seed_paper(&state);
    seed_text_model(&state);
    configure_local(&state);
    let executor = TestExecutor::new(vec![ok(&["整篇回答"])]);
    let run = run_ask(
        &state,
        Arc::clone(&executor),
        paper_anchor(),
        "整篇论文讲了什么？",
    )
    .await;
    assert_eq!(run.thread.anchor.kind, AiAnchorKind::Paper);

    // Paper-level excerpt without a Highlight keeps the page information so the
    // future Paper Note can group `## AI 解释` by page.
    let saved = excerpts::save_excerpt(
        &state.db,
        &SaveAiExcerptRequest {
            paper_id: PAPER_ID.into(),
            assistant_message_id: run.assistant_message.id.clone(),
            page_index: Some(1),
        },
    )
    .unwrap()
    .excerpt;
    assert_eq!(saved.anchor_kind, AiAnchorKind::Paper);
    assert_eq!(saved.highlight_id, None);
    assert_eq!(saved.page_index, Some(1));
    assert_eq!(saved.anchor.page_index, Some(1));
    let raw_anchor: String = state
        .db
        .with_conn(|conn| {
            conn.query_row(
                "SELECT anchor_json FROM ai_excerpts WHERE id = ?1",
                [&saved.id],
                |row| row.get(0),
            )
            .map_err(AppError::from)
        })
        .unwrap();
    assert!(raw_anchor.contains("\"pageIndex\":1"));

    // Data foundation for "清除 AI 历史保留 AI Excerpts": deleting the thread
    // and its messages leaves the saved excerpt intact with a NULL source link.
    state
        .db
        .with_conn(|conn| {
            conn.execute("DELETE FROM ai_threads WHERE id = ?1", [&run.thread.id])
                .map_err(AppError::from)?;
            Ok(())
        })
        .unwrap();
    let list = excerpts::list_excerpts(&state.db, PAPER_ID).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].id, saved.id);
    assert_eq!(list[0].page_index, Some(1));
    assert_eq!(list[0].question_markdown, "整篇论文讲了什么？");
    assert_eq!(list[0].answer_markdown, "整篇回答");
    assert_eq!(list[0].source_message_id, None);
}
