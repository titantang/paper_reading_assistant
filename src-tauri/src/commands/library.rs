//! Library domain commands.

use crate::db::Database;
use crate::error::AppError;
use crate::library::{
    self, CommitReplacementRequest, DeletePaperOutcome, ImportOutcome, ImportPaperRequest,
    ImportPreparation, LibraryState, ReplacementDraft, ReplacementOutcome, StageReplacementRequest,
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

async fn notify_obsidian_metadata_change(
    obsidian: Arc<crate::obsidian::sync::ObsidianService>,
    paper_id: String,
) {
    let result = super::run_blocking("library_notify_obsidian_change", move || {
        if let Err(err) = obsidian.notify_change(&paper_id) {
            crate::logging::log_event(
                log::Level::Warn,
                "library_obsidian_notify_failed",
                &[
                    ("paper_id", &paper_id),
                    ("error_kind", err.kind.as_str()),
                ],
            );
        }
        Ok(())
    })
    .await;
    let _ = result;
}

/// Update editable metadata for an existing Paper.
#[tauri::command]
pub async fn library_update_metadata(
    request: UpdatePaperMetadataRequest,
    state: State<'_, AppState>,
) -> Result<library::PaperSummary, AppError> {
    let db = Arc::clone(&state.db);
    let paper_id = request.paper_id.clone();
    let summary = super::run_blocking("library_update_metadata", move || {
        library::update_metadata(&db, &request)
    })
    .await?;
    notify_obsidian_metadata_change(state.obsidian.clone(), paper_id).await;
    Ok(summary)
}

/// Update Paper metadata and target language override atomically. A null
/// `targetLanguage` means follow the global default.
#[tauri::command]
pub async fn library_update_paper_info(
    request: UpdatePaperInfoRequest,
    state: State<'_, AppState>,
) -> Result<library::PaperSummary, AppError> {
    let db = Arc::clone(&state.db);
    let paper_id = request.paper_id.clone();
    let summary = super::run_blocking("library_update_paper_info", move || {
        library::update_paper_info(&db, &request)
    })
    .await?;
    notify_obsidian_metadata_change(state.obsidian.clone(), paper_id).await;
    Ok(summary)
}

/// Validate and stage a replacement PDF without changing the active Paper.
#[tauri::command]
pub async fn library_stage_pdf_replacement(
    request: StageReplacementRequest,
    state: State<'_, AppState>,
) -> Result<ReplacementDraft, AppError> {
    let db = Arc::clone(&state.db);
    let paths = state.paths.clone();
    super::run_blocking("library_stage_pdf_replacement", move || {
        library::stage_replacement(&db, &paths, &request)
    })
    .await
}

/// Return staged replacement PDF bytes for PDF.js Text Block extraction.
#[tauri::command]
pub async fn library_staged_pdf_bytes(
    token: String,
    state: State<'_, AppState>,
) -> Result<tauri::ipc::Response, AppError> {
    let paths = state.paths.clone();
    let bytes = super::run_blocking("library_staged_pdf_bytes", move || {
        library::read_staged_pdf(&paths, &token)
    })
    .await?;
    Ok(tauri::ipc::Response::new(bytes))
}

/// Atomically commit a staged replacement plus re-anchoring using the newly
/// extracted Text Block model.
#[tauri::command]
pub async fn library_commit_pdf_replacement(
    request: CommitReplacementRequest,
    state: State<'_, AppState>,
) -> Result<ReplacementOutcome, AppError> {
    let db = Arc::clone(&state.db);
    let paths = state.paths.clone();
    let jobs = Arc::clone(&state.jobs);
    let history = Arc::clone(&state.annotations);
    let outcome = super::run_blocking("library_commit_pdf_replacement", move || {
        library::commit_replacement(
            &db,
            &paths,
            Some(jobs.as_ref()),
            Some(history.as_ref()),
            &request,
        )
    })
    .await?;
    notify_obsidian_metadata_change(state.obsidian.clone(), outcome.paper.id.clone()).await;
    Ok(outcome)
}

/// Discard a staged replacement after a failed extraction or cancellation.
#[tauri::command]
pub async fn library_cancel_pdf_replacement(
    token: String,
    state: State<'_, AppState>,
) -> Result<bool, AppError> {
    let paths = state.paths.clone();
    super::run_blocking("library_cancel_pdf_replacement", move || {
        library::cancel_replacement(&paths, &token)
    })
    .await
}

/// Hard-delete a Paper's app-owned data while never deleting the Obsidian
/// Paper Note. In-flight jobs for the Paper are cancelled.
#[tauri::command]
pub async fn library_delete_paper(
    paper_id: String,
    state: State<'_, AppState>,
) -> Result<DeletePaperOutcome, AppError> {
    let db = Arc::clone(&state.db);
    let paths = state.paths.clone();
    let jobs = Arc::clone(&state.jobs);
    let history = Arc::clone(&state.annotations);
    let obsidian = Arc::clone(&state.obsidian);
    super::run_blocking("library_delete_paper", move || {
        library::delete_paper(
            &db,
            &paths,
            &jobs,
            &history,
            Some(obsidian.as_ref()),
            &paper_id,
        )
    })
    .await
}
