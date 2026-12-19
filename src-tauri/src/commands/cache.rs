//! Cache and data usage inspection and scoped cleanup commands.

use crate::cache_data::{
    self, AiHistoryCleanup, CacheDataUsage, ExtractionCacheCleanup, TranslationCacheCleanup,
};
use crate::commands::run_blocking;
use crate::error::AppError;
use crate::state::AppState;
use std::sync::Arc;
use tauri::State;

/// Compute current cache/data usage (extraction/thumbnail cache bytes,
/// translation entry count and estimated size, AI history counts, optional
/// library PDF and database occupancy). Read-only; never touches content.
#[tauri::command]
pub async fn cache_usage(state: State<'_, AppState>) -> Result<CacheDataUsage, AppError> {
    let db = Arc::clone(&state.db);
    let paths = state.paths.clone();
    run_blocking("cache_usage", move || cache_data::usage(&db, &paths)).await
}

/// Delete only extraction/thumbnail cache files and report freed space.
#[tauri::command]
pub async fn cache_clear_extraction(
    state: State<'_, AppState>,
) -> Result<ExtractionCacheCleanup, AppError> {
    let paths = state.paths.clone();
    run_blocking("cache_clear_extraction", move || {
        cache_data::clear_extraction_cache(&paths)
    })
    .await
}

/// Delete only Translation Entries; Highlight translation snapshots and all
/// other data remain untouched.
#[tauri::command]
pub async fn cache_clear_translation(
    state: State<'_, AppState>,
) -> Result<TranslationCacheCleanup, AppError> {
    let db = Arc::clone(&state.db);
    run_blocking("cache_clear_translation", move || {
        cache_data::clear_translation_cache(&db)
    })
    .await
}

/// Cancel in-flight AI requests and delete AI Threads/Messages; saved AI
/// Excerpts are preserved and all other data remains untouched.
#[tauri::command]
pub async fn cache_clear_ai_history(
    state: State<'_, AppState>,
) -> Result<AiHistoryCleanup, AppError> {
    let db = Arc::clone(&state.db);
    let jobs = Arc::clone(&state.jobs);
    run_blocking("cache_clear_ai_history", move || {
        cache_data::clear_ai_history(&db, &jobs)
    })
    .await
}
