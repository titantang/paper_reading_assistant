//! Translation route, cached page hydration, page pipeline, and cancellation.

use crate::commands::run_blocking;
use crate::error::AppError;
use crate::ids::is_uuid_v7;
use crate::state::AppState;
use crate::translation::pipeline::{
    self, BatchTranslationExecutor, CachedPageTranslations, EventSink, RegistryExecutor,
    TranslatePageRequest, TranslationEvent, TranslationRouteInfo, TranslationRunSummary,
    WholePaperEvent, WholePaperEventSink, WholePaperPlan, WholePaperSummary,
};
use crate::translation::selection::{
    self, SelectionTranslationResult, TranslateSelectionRequest,
};
use std::sync::Arc;
use tauri::ipc::Channel;
use tauri::State;

/// Provider/model/target-language route metadata for the reader trigger area.
/// Never performs a Provider request or reads Keychain secrets.
#[tauri::command]
pub async fn translation_route(
    paper_id: String,
    state: State<'_, AppState>,
) -> Result<TranslationRouteInfo, AppError> {
    let db = Arc::clone(&state.db);
    run_blocking("translation_route", move || {
        db.with_conn(|conn| pipeline::route_info_in_conn(conn, &paper_id))
    })
    .await
}

/// Load already-cached Translation Entries for the visible page without any
/// Provider request.
#[tauri::command]
pub async fn translation_cached_page(
    paper_id: String,
    page_index: i64,
    state: State<'_, AppState>,
) -> Result<CachedPageTranslations, AppError> {
    let db = Arc::clone(&state.db);
    let paths = state.paths.clone();
    run_blocking("translation_cached_page", move || {
        pipeline::cached_page_translations(&db, &paths, &paper_id, page_index)
    })
    .await
}

/// Translate one visible page (or a requested subset of its blocks for manual
/// retry). Progress is streamed as per-block status events on `on_event`.
#[tauri::command]
pub async fn translation_translate_page(
    request: TranslatePageRequest,
    on_event: Channel<TranslationEvent>,
    state: State<'_, AppState>,
) -> Result<TranslationRunSummary, AppError> {
    let db = Arc::clone(&state.db);
    let paths = state.paths.clone();
    let secrets = Arc::clone(&state.secrets);
    let registry = Arc::clone(&state.providers);
    let prepared = run_blocking("translation_prepare", move || {
        pipeline::prepare_translation(
            &db,
            &paths,
            secrets.as_ref(),
            registry.as_ref(),
            &request,
        )
    })
    .await?;

    let executor: Option<Arc<dyn BatchTranslationExecutor>> =
        prepared.runtime.clone().map(|runtime| {
            Arc::new(RegistryExecutor {
                registry: Arc::clone(&state.providers),
                runtime,
            }) as Arc<dyn BatchTranslationExecutor>
        });
    let sink: EventSink = Arc::new(move |event| {
        let _ = on_event.send(event);
    });
    pipeline::execute_translation(
        prepared,
        Arc::clone(&state.jobs),
        Arc::clone(&state.db),
        executor,
        Arc::clone(&state.translation_concurrency),
        sink,
    )
    .await
}

/// Cancel an in-flight translation job (registered with the shared job
/// registry). Returns false for unknown/completed job ids.
#[tauri::command]
pub async fn translation_cancel(
    job_id: String,
    state: State<'_, AppState>,
) -> Result<bool, AppError> {
    if !is_uuid_v7(&job_id) {
        return Err(AppError::validation("job id must be a UUIDv7").with_field("jobId"));
    }
    Ok(state.jobs.cancel(&job_id))
}

/// Pause an in-flight whole-paper translation job. In-flight work is
/// interrupted, completed Translation Entries stay cached, and a later run
/// resumes from cache.
#[tauri::command]
pub async fn translation_pause(
    job_id: String,
    state: State<'_, AppState>,
) -> Result<bool, AppError> {
    if !is_uuid_v7(&job_id) {
        return Err(AppError::validation("job id must be a UUIDv7").with_field("jobId"));
    }
    Ok(state.jobs.pause(&job_id))
}

/// Read-only whole-paper plan for explicit confirmation (page/block counts and
/// optional configured-price cost estimate). Never calls a Provider.
#[tauri::command]
pub async fn translation_whole_paper_plan(
    paper_id: String,
    state: State<'_, AppState>,
) -> Result<WholePaperPlan, AppError> {
    let db = Arc::clone(&state.db);
    let paths = state.paths.clone();
    run_blocking("translation_whole_paper_plan", move || {
        pipeline::whole_paper_plan(&db, &paths, &paper_id)
    })
    .await
}

/// Translate every translatable page of a Paper under one pausable/cancellable
/// job. Must only be called after the user confirms the whole-paper dialog.
#[tauri::command]
pub async fn translation_translate_whole_paper(
    paper_id: String,
    on_event: Channel<WholePaperEvent>,
    state: State<'_, AppState>,
) -> Result<WholePaperSummary, AppError> {
    let db = Arc::clone(&state.db);
    let paths = state.paths.clone();
    let secrets = Arc::clone(&state.secrets);
    let registry = Arc::clone(&state.providers);
    let prepared = run_blocking("translation_prepare_whole_paper", move || {
        pipeline::prepare_whole_paper(
            &db,
            &paths,
            secrets.as_ref(),
            registry.as_ref(),
            &paper_id,
        )
    })
    .await?;

    let executor: Option<Arc<dyn BatchTranslationExecutor>> =
        prepared.runtime.clone().map(|runtime| {
            Arc::new(RegistryExecutor {
                registry: Arc::clone(&state.providers),
                runtime,
            }) as Arc<dyn BatchTranslationExecutor>
        });
    let sink: WholePaperEventSink = Arc::new(move |event| {
        let _ = on_event.send(event);
    });
    pipeline::execute_whole_paper(
        prepared,
        Arc::clone(&state.jobs),
        Arc::clone(&state.db),
        executor,
        Arc::clone(&state.translation_concurrency),
        sink,
    )
    .await
}

/// Translate an arbitrary Selection on demand. Result is transient: never
/// triggers page requests, never writes Text Block translations, and never
/// persists a Translation Entry.
#[tauri::command]
pub async fn translation_translate_selection(
    request: TranslateSelectionRequest,
    state: State<'_, AppState>,
) -> Result<SelectionTranslationResult, AppError> {
    let db = Arc::clone(&state.db);
    let secrets = Arc::clone(&state.secrets);
    let registry = Arc::clone(&state.providers);
    let prepared = run_blocking("translation_prepare_selection", move || {
        selection::prepare_selection(&db, secrets.as_ref(), registry.as_ref(), &request)
    })
    .await?;
    let registry = Arc::clone(&state.providers);
    selection::execute_selection(prepared, registry.as_ref()).await
}

/// Explicitly switch the translation default to configured local Ollama. Only
/// offered/called after a cloud failure; never automatic.
#[tauri::command]
pub async fn translation_switch_to_local_ollama(
    paper_id: String,
    state: State<'_, AppState>,
) -> Result<TranslationRouteInfo, AppError> {
    let db = Arc::clone(&state.db);
    run_blocking("translation_switch_to_local_ollama", move || {
        pipeline::switch_to_local_ollama(&db, &paper_id)
    })
    .await
}
