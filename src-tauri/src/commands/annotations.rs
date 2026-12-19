//! Highlights, Highlight Notes, and annotation undo/redo commands.

use crate::annotations::{
    self, AnnotationSnapshot, CreateHighlightRequest, DeleteHighlightRequest,
    SetHighlightNoteRequest, UpdateHighlightColorRequest,
};
use crate::state::AppState;
use std::sync::Arc;
use tauri::State;

/// Load the latest Highlight/Highlight Note snapshot for a Paper.
#[tauri::command]
pub async fn annotations_snapshot(
    paper_id: String,
    state: State<'_, AppState>,
) -> Result<AnnotationSnapshot, crate::error::AppError> {
    let db = Arc::clone(&state.db);
    let history = Arc::clone(&state.annotations);
    super::run_blocking("annotations_snapshot", move || {
        annotations::load_snapshot(&db, &history, &paper_id)
    })
    .await
}

/// Create a Highlight anchored to source PDF text (identical selections reuse
/// the existing Highlight).
#[tauri::command]
pub async fn highlight_create(
    request: CreateHighlightRequest,
    state: State<'_, AppState>,
) -> Result<AnnotationSnapshot, crate::error::AppError> {
    let db = Arc::clone(&state.db);
    let history = Arc::clone(&state.annotations);
    super::run_blocking("highlight_create", move || {
        annotations::create_highlight(&db, &history, &request)
    })
    .await
}

/// Recolor a Highlight by stable color key only.
#[tauri::command]
pub async fn highlight_update_color(
    request: UpdateHighlightColorRequest,
    state: State<'_, AppState>,
) -> Result<AnnotationSnapshot, crate::error::AppError> {
    let db = Arc::clone(&state.db);
    let history = Arc::clone(&state.annotations);
    super::run_blocking("highlight_update_color", move || {
        annotations::update_highlight_color(&db, &history, &request)
    })
    .await
}

/// Create/update/delete the single Highlight Note (empty deletes the row).
#[tauri::command]
pub async fn highlight_set_note(
    request: SetHighlightNoteRequest,
    state: State<'_, AppState>,
) -> Result<AnnotationSnapshot, crate::error::AppError> {
    let db = Arc::clone(&state.db);
    let history = Arc::clone(&state.annotations);
    super::run_blocking("highlight_set_note", move || {
        annotations::set_highlight_note(&db, &history, &request)
    })
    .await
}

/// Delete a Highlight and its complete dependent closure as one undoable step.
#[tauri::command]
pub async fn highlight_delete(
    request: DeleteHighlightRequest,
    state: State<'_, AppState>,
) -> Result<AnnotationSnapshot, crate::error::AppError> {
    let db = Arc::clone(&state.db);
    let history = Arc::clone(&state.annotations);
    super::run_blocking("highlight_delete", move || {
        annotations::delete_highlight(&db, &history, &request)
    })
    .await
}

/// Undo the most recent annotation mutation for a Paper.
#[tauri::command]
pub async fn annotations_undo(
    paper_id: String,
    state: State<'_, AppState>,
) -> Result<AnnotationSnapshot, crate::error::AppError> {
    let db = Arc::clone(&state.db);
    let history = Arc::clone(&state.annotations);
    super::run_blocking("annotations_undo", move || {
        annotations::undo(&db, &history, &paper_id)
    })
    .await
}

/// Redo the most recently undone annotation mutation for a Paper.
#[tauri::command]
pub async fn annotations_redo(
    paper_id: String,
    state: State<'_, AppState>,
) -> Result<AnnotationSnapshot, crate::error::AppError> {
    let db = Arc::clone(&state.db);
    let history = Arc::clone(&state.annotations);
    super::run_blocking("annotations_redo", move || {
        annotations::redo(&db, &history, &paper_id)
    })
    .await
}
