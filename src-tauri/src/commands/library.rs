//! Library domain commands.

use crate::db::Database;
use crate::error::AppError;
use crate::library::{
    self, ImportOutcome, ImportPaperRequest, ImportPreparation, LibraryState,
    UpdatePaperInfoRequest, UpdatePaperMetadataRequest,
};
use crate::state::AppState;
use std::path::PathBuf;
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

/// Open the native PDF file picker from Rust (the webview never gets fs access).
#[tauri::command]
pub async fn library_pick_pdf(app: tauri::AppHandle) -> Result<Option<String>, AppError> {
    super::run_blocking("library_pick_pdf", move || {
        use tauri_plugin_dialog::DialogExt;
        let picked = app
            .dialog()
            .file()
            .set_title("选择要导入的 PDF")
            .add_filter("PDF", &["pdf"])
            .blocking_pick_file();
        match picked {
            None => Ok(None),
            Some(file_path) => {
                let path: PathBuf = file_path
                    .into_path()
                    .map_err(|err| AppError::internal(format!("无法读取所选文件路径：{err}")))?;
                Ok(Some(path.to_string_lossy().into_owned()))
            }
        }
    })
    .await
}

/// Validate a selected/dropped PDF, hash it, check duplicates, and prefill
/// editable metadata without writing anything.
#[tauri::command]
pub async fn library_prepare_import(
    source_path: String,
    state: State<'_, AppState>,
) -> Result<ImportPreparation, AppError> {
    let db = Arc::clone(&state.db);
    let paths = state.paths.clone();
    super::run_blocking("library_prepare_import", move || {
        library::prepare_import(&db, &paths, &PathBuf::from(source_path))
    })
    .await
}

/// Commit the reviewed import atomically (copy + single DB transaction).
#[tauri::command]
pub async fn import_paper(
    request: ImportPaperRequest,
    state: State<'_, AppState>,
) -> Result<ImportOutcome, AppError> {
    let db = Arc::clone(&state.db);
    let paths = state.paths.clone();
    super::run_blocking("import_paper", move || {
        library::import_paper(&db, &paths, &request)
    })
    .await
}

/// Update editable metadata for an existing Paper.
#[tauri::command]
pub async fn library_update_metadata(
    request: UpdatePaperMetadataRequest,
    state: State<'_, AppState>,
) -> Result<library::PaperSummary, AppError> {
    let db = Arc::clone(&state.db);
    super::run_blocking("library_update_metadata", move || {
        library::update_metadata(&db, &request)
    })
    .await
}

/// Update Paper metadata and target language override atomically. A null
/// `targetLanguage` means follow the global default.
#[tauri::command]
pub async fn library_update_paper_info(
    request: UpdatePaperInfoRequest,
    state: State<'_, AppState>,
) -> Result<library::PaperSummary, AppError> {
    let db = Arc::clone(&state.db);
    super::run_blocking("library_update_paper_info", move || {
        library::update_paper_info(&db, &request)
    })
    .await
}
