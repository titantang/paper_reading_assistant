//! Reader and Reading Progress commands.
//!
//! PDF bytes are returned as raw IPC data through [`tauri::ipc::Response`];
//! the webview never receives filesystem paths or an asset URL.

use crate::error::AppError;
use crate::reader::{
    self, ReadingProgress, ReaderOpen, SaveReadingProgressRequest,
};
use crate::state::AppState;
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
