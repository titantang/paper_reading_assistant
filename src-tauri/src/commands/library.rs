//! Library domain commands.

use crate::db::Database;
use crate::error::AppError;
use crate::library::{self, LibraryState};
use crate::state::AppState;
use std::sync::Arc;
use tauri::State;

/// Return the Library state read from SQLite. Startup always lands here.
#[tauri::command]
pub async fn library_list(state: State<'_, AppState>) -> Result<LibraryState, AppError> {
    load_library(Arc::clone(&state.db)).await
}

/// Blocking-boundary seam used by [`library_list`] and tests.
pub async fn load_library(db: Arc<Database>) -> Result<LibraryState, AppError> {
    let papers = super::run_blocking("library_list", move || {
        db.with_conn(|conn| library::list_papers(conn))
    })
    .await?;
    Ok(LibraryState { papers })
}
