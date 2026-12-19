//! Reader and Reading Progress commands.
//!
//! PDF bytes are returned as raw IPC data through [`tauri::ipc::Response`];
//! the webview never receives filesystem paths or an asset URL.

use crate::error::AppError;
use crate::reader::{
    self, ReadingProgress, ReaderOpen, SaveReadingProgressRequest,
};
use crate::state::AppState;
use crate::text_cache;
use serde_json::Value;
use std::sync::Arc;
use tauri::State;

/// Open a Paper, stamp `last_opened_at`, and restore its Reading Progress.
#[tauri::command]
pub async fn reader_open_paper(
    paper_id: String,
    state: State<'_, AppState>,
) -> Result<ReaderOpen, AppError> {
    let db = Arc::clone(&state.db);
    super::run_blocking("reader_open_paper", move || {
        reader::open_paper(&db, &paper_id)
    })
    .await
}

/// Persist Reading Progress (page, normalized offset, Translation Mode, zoom).
#[tauri::command]
pub async fn reader_save_progress(
    request: SaveReadingProgressRequest,
    state: State<'_, AppState>,
) -> Result<ReadingProgress, AppError> {
    let db = Arc::clone(&state.db);
    super::run_blocking("reader_save_progress", move || {
        reader::save_progress(&db, &request)
    })
    .await
}

/// Return the Paper's PDF bytes through `tauri::ipc::Response` (no asset
/// protocol and no range requests).
#[tauri::command]
pub async fn reader_pdf_bytes(
    paper_id: String,
    state: State<'_, AppState>,
) -> Result<tauri::ipc::Response, AppError> {
    let db = Arc::clone(&state.db);
    let paths = state.paths.clone();
    let bytes = super::run_blocking("reader_pdf_bytes", move || {
        reader::read_pdf_bytes(&db, &paths, &paper_id)
    })
    .await?;
    Ok(tauri::ipc::Response::new(bytes))
}

/// Load the cached Text Block model for a Paper, if one exists.
#[tauri::command]
pub async fn reader_text_model_load(
    paper_id: String,
    state: State<'_, AppState>,
) -> Result<Option<Value>, AppError> {
    let db = Arc::clone(&state.db);
    let paths = state.paths.clone();
    super::run_blocking("reader_text_model_load", move || {
        text_cache::load_text_model(&db, &paths, &paper_id)
    })
    .await
}

/// Persist the webview-extracted Text Block model to the app cache directory.
#[tauri::command]
pub async fn reader_text_model_save(
    paper_id: String,
    model: Value,
    state: State<'_, AppState>,
) -> Result<(), AppError> {
    let db = Arc::clone(&state.db);
    let paths = state.paths.clone();
    super::run_blocking("reader_text_model_save", move || {
        text_cache::save_text_model(&db, &paths, &paper_id, &model)
    })
    .await
}

/// Persist a PNG page thumbnail to the app cache directory.
#[tauri::command]
pub async fn reader_thumbnail_save(
    paper_id: String,
    png_bytes: Vec<u8>,
    state: State<'_, AppState>,
) -> Result<(), AppError> {
    let db = Arc::clone(&state.db);
    let paths = state.paths.clone();
    super::run_blocking("reader_thumbnail_save", move || {
        text_cache::save_thumbnail(&db, &paths, &paper_id, &png_bytes)
    })
    .await
}
