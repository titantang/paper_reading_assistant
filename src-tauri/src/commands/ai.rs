//! AI Thread, message, and streaming explanation commands.

use crate::ai::context::{AiAnchorInput, AiPayloadPreview};
use crate::ai::excerpts::{
    self, AiExcerptView, DeleteAiExcerptRequest, EditAiExcerptRequest, SaveAiExcerptRequest,
    SaveAiExcerptResult, UpdateAiExcerptFromMessageRequest,
};
use crate::ai::service::{
    self, AiAnchorThreads, AiAskCommandRequest, AiCreateThreadRequest, AiEvent, AiPreviewRequest,
    AiRegenerateRequest, AiRouteInfo, AiRunResult, AiSetThreadModelRequest, AiThreadDetail,
    RegistryAiExecutor,
};
use crate::commands::run_blocking;
use crate::error::AppError;
use crate::ids::is_uuid_v7;
use crate::state::AppState;
use std::sync::Arc;
use tauri::ipc::Channel;
use tauri::State;

/// Read-only explanation route metadata for the AI drawer header. Never calls
/// a Provider and never reads Keychain secrets.
#[tauri::command]
pub async fn ai_route_info(
    paper_id: String,
    state: State<'_, AppState>,
) -> Result<AiRouteInfo, AppError> {
    let db = Arc::clone(&state.db);
    run_blocking("ai_route_info", move || service::route_info(&db, &paper_id)).await
}

/// Find persisted AI Threads for one anchor (most recent first) and return the
/// most recent thread detail. Never calls a Provider.
#[tauri::command]
pub async fn ai_anchor_threads(
    paper_id: String,
    anchor: AiAnchorInput,
    state: State<'_, AppState>,
) -> Result<AiAnchorThreads, AppError> {
    let db = Arc::clone(&state.db);
    let paths = state.paths.clone();
    run_blocking("ai_anchor_threads", move || {
        service::anchor_threads(&db, &paths, &paper_id, &anchor)
    })
    .await
}

/// Load a complete AI Thread with its persisted messages.
#[tauri::command]
pub async fn ai_thread_detail(
    thread_id: String,
    state: State<'_, AppState>,
) -> Result<AiThreadDetail, AppError> {
    let db = Arc::clone(&state.db);
    run_blocking("ai_thread_detail", move || {
        service::thread_detail(&db, &thread_id)
    })
    .await
}

/// Create a new empty thread on the same anchor. Never calls a Provider.
#[tauri::command]
pub async fn ai_create_thread(
    request: AiCreateThreadRequest,
    state: State<'_, AppState>,
) -> Result<AiThreadDetail, AppError> {
    let db = Arc::clone(&state.db);
    let paths = state.paths.clone();
    run_blocking("ai_create_thread", move || {
        service::create_thread(&db, &paths, &request)
    })
    .await
}

/// Ask a question (new thread when `thread_id` is absent) and stream the
/// Markdown answer over `on_event`. Explicit user action only.
#[tauri::command]
pub async fn ai_ask(
    request: AiAskCommandRequest,
    on_event: Channel<AiEvent>,
    state: State<'_, AppState>,
) -> Result<AiRunResult, AppError> {
    let db = Arc::clone(&state.db);
    let paths = state.paths.clone();
    let secrets = Arc::clone(&state.secrets);
    let registry = Arc::clone(&state.providers);
    let (ask_request, context_options, current_page_index) = request.into_request_and_options();
    let prepared = run_blocking("ai_prepare_ask", move || {
        service::prepare_ask_with_options(
            &db,
            &paths,
            secrets.as_ref(),
            registry.as_ref(),
            &ask_request,
            &context_options,
            current_page_index,
        )
    })
    .await?;
    let executor: Arc<dyn service::AiStreamExecutor> = Arc::new(RegistryAiExecutor {
        registry: Arc::clone(&state.providers),
        runtime: prepared.runtime.clone(),
    });
    let sink: service::AiEventSink = Arc::new(move |event| {
        let _ = on_event.send(event);
    });
    service::execute_ai_run(
        prepared,
        Arc::clone(&state.jobs),
        Arc::clone(&state.db),
        executor,
        sink,
    )
    .await
}

/// Regenerate an assistant answer as a new turn replying to the same user
/// message; the old answer is marked superseded and the user message is not
/// duplicated.
#[tauri::command]
pub async fn ai_regenerate(
    request: AiRegenerateRequest,
    on_event: Channel<AiEvent>,
    state: State<'_, AppState>,
) -> Result<AiRunResult, AppError> {
    let db = Arc::clone(&state.db);
    let paths = state.paths.clone();
    let secrets = Arc::clone(&state.secrets);
    let registry = Arc::clone(&state.providers);
    let prepared = run_blocking("ai_prepare_regenerate", move || {
        service::prepare_regenerate(&db, &paths, secrets.as_ref(), registry.as_ref(), &request)
    })
    .await?;
    let executor: Arc<dyn service::AiStreamExecutor> = Arc::new(RegistryAiExecutor {
        registry: Arc::clone(&state.providers),
        runtime: prepared.runtime.clone(),
    });
    let sink: service::AiEventSink = Arc::new(move |event| {
        let _ = on_event.send(event);
    });
    service::execute_ai_run(
        prepared,
        Arc::clone(&state.jobs),
        Arc::clone(&state.db),
        executor,
        sink,
    )
    .await
}

/// Cancel an in-flight AI streaming job (stop); the partial answer is kept as
/// incomplete and is never automatically replayed.
#[tauri::command]
pub async fn ai_cancel(job_id: String, state: State<'_, AppState>) -> Result<bool, AppError> {
    if !is_uuid_v7(&job_id) {
        return Err(AppError::validation("job id must be a UUIDv7").with_field("jobId"));
    }
    Ok(state.jobs.cancel(&job_id))
}

/// Switch the current thread's model for the next turn. Applies to the next
/// answer and is recorded on it; never mutates task defaults or calls a
/// Provider.
#[tauri::command]
pub async fn ai_set_thread_model(
    request: AiSetThreadModelRequest,
    state: State<'_, AppState>,
) -> Result<AiThreadDetail, AppError> {
    let db = Arc::clone(&state.db);
    run_blocking("ai_set_thread_model", move || {
        service::set_thread_model(&db, &request)
    })
    .await
}

/// Read-only preview of the exact context payload the next turn would send.
/// Never calls a Provider, reads secrets, or persists rows.
#[tauri::command]
pub async fn ai_preview_context(
    request: AiPreviewRequest,
    state: State<'_, AppState>,
) -> Result<AiPayloadPreview, AppError> {
    let db = Arc::clone(&state.db);
    let paths = state.paths.clone();
    run_blocking("ai_preview_context", move || {
        service::preview_context(&db, &paths, &request)
    })
    .await
}

/// List saved AI Excerpts for one Paper, ordered for page-grouped Paper Note
/// rendering.
#[tauri::command]
pub async fn ai_excerpts_list(
    paper_id: String,
    state: State<'_, AppState>,
) -> Result<Vec<AiExcerptView>, AppError> {
    let db = Arc::clone(&state.db);
    run_blocking("ai_excerpts_list", move || {
        excerpts::list_excerpts(&db, &paper_id)
    })
    .await
}

/// Explicitly save one complete assistant answer as an AI Excerpt. Idempotent
/// per source message; never modifies the Highlight or AI Thread.
#[tauri::command]
pub async fn ai_excerpt_save(
    request: SaveAiExcerptRequest,
    state: State<'_, AppState>,
) -> Result<SaveAiExcerptResult, AppError> {
    let db = Arc::clone(&state.db);
    run_blocking("ai_excerpt_save", move || {
        excerpts::save_excerpt(&db, &request)
    })
    .await
}

/// Explicitly update an existing saved excerpt from a regenerated complete
/// answer of the same question turn. Never automatic.
#[tauri::command]
pub async fn ai_excerpt_update(
    request: UpdateAiExcerptFromMessageRequest,
    state: State<'_, AppState>,
) -> Result<AiExcerptView, AppError> {
    let db = Arc::clone(&state.db);
    run_blocking("ai_excerpt_update", move || {
        excerpts::update_excerpt_from_message(&db, &request)
    })
    .await
}

/// Independently edit a saved AI Excerpt without touching Highlight or Thread.
#[tauri::command]
pub async fn ai_excerpt_edit(
    request: EditAiExcerptRequest,
    state: State<'_, AppState>,
) -> Result<AiExcerptView, AppError> {
    let db = Arc::clone(&state.db);
    run_blocking("ai_excerpt_edit", move || {
        excerpts::edit_excerpt(&db, &request)
    })
    .await
}

/// Independently delete a saved AI Excerpt without touching Highlight or
/// Thread.
#[tauri::command]
pub async fn ai_excerpt_delete(
    request: DeleteAiExcerptRequest,
    state: State<'_, AppState>,
) -> Result<bool, AppError> {
    let db = Arc::clone(&state.db);
    run_blocking("ai_excerpt_delete", move || {
        excerpts::delete_excerpt(&db, &request)
    })
    .await
}
