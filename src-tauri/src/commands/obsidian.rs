//! Obsidian Paper Note sync commands.
//!
//! The webview never assembles or sends note Markdown: it only configures the
//! vault/folder, triggers sync/flush/recreate/open, and displays Rust-owned
//! status and validation DTOs.

use crate::commands::run_blocking;
use crate::error::AppError;
use crate::obsidian::settings::{ObsidianSettingsInput, ObsidianSettingsSnapshot};
use crate::obsidian::sync::{ObsidianNoteStatus, ObsidianOpenResult};
use crate::obsidian::validation::ObsidianValidation;
use crate::state::AppState;
use std::path::PathBuf;
use tauri::State;

/// Return Obsidian vault/folder settings, registered vaults, and validation.
#[tauri::command]
pub async fn obsidian_settings_get(
    state: State<'_, AppState>,
) -> Result<ObsidianSettingsSnapshot, AppError> {
    let service = state.obsidian.clone();
    run_blocking("obsidian_settings_get", move || service.settings_snapshot()).await
}

/// Validate a proposed vault/folder configuration in realtime without saving.
#[tauri::command]
pub async fn obsidian_validate_settings(
    input: ObsidianSettingsInput,
    state: State<'_, AppState>,
) -> Result<ObsidianValidation, AppError> {
    let service = state.obsidian.clone();
    run_blocking("obsidian_validate_settings", move || {
        Ok(service.validate_settings(&input))
    })
    .await
}

/// Persist a validated Obsidian vault/folder configuration.
#[tauri::command]
pub async fn obsidian_settings_update(
    input: ObsidianSettingsInput,
    state: State<'_, AppState>,
) -> Result<ObsidianSettingsSnapshot, AppError> {
    let service = state.obsidian.clone();
    run_blocking("obsidian_settings_update", move || {
        service.update_settings(input)
    })
    .await
}

/// Open the native folder picker to choose a different Obsidian vault folder.
#[tauri::command]
pub async fn obsidian_pick_vault(app: tauri::AppHandle) -> Result<Option<String>, AppError> {
    run_blocking("obsidian_pick_vault", move || {
        use tauri_plugin_dialog::DialogExt;
        let picked = app
            .dialog()
            .file()
            .set_title("选择 Obsidian Vault 文件夹")
            .blocking_pick_folder();
        match picked {
            None => Ok(None),
            Some(folder) => {
                let path: PathBuf = folder
                    .into_path()
                    .map_err(|err| AppError::internal(format!("无法读取所选文件夹路径：{err}")))?;
                Ok(Some(path.to_string_lossy().into_owned()))
            }
        }
    })
    .await
}

/// Current sync status for one Paper Note (vault, folder, note path, last
/// sync time, error reason, status capsule state).
#[tauri::command]
pub async fn obsidian_sync_status(
    paper_id: String,
    state: State<'_, AppState>,
) -> Result<ObsidianNoteStatus, AppError> {
    let service = state.obsidian.clone();
    run_blocking("obsidian_sync_status", move || service.status(&paper_id)).await
}

/// Notify Rust of an annotation/note/AI Excerpt change; sync is debounced by
/// 1.2 s in Rust and coalesced per paper.
#[tauri::command]
pub async fn obsidian_notify_change(
    paper_id: String,
    state: State<'_, AppState>,
) -> Result<ObsidianNoteStatus, AppError> {
    let service = state.obsidian.clone();
    run_blocking("obsidian_notify_change", move || {
        service.notify_change(&paper_id)
    })
    .await
}

/// Force any pending debounce to flush immediately (paper switch, blur, quit).
#[tauri::command]
pub async fn obsidian_flush(
    paper_id: String,
    confirm_create_folder: Option<bool>,
    state: State<'_, AppState>,
) -> Result<ObsidianNoteStatus, AppError> {
    let service = state.obsidian.clone();
    let confirm = confirm_create_folder.unwrap_or(false);
    run_blocking("obsidian_flush", move || service.flush(&paper_id, confirm)).await
}

/// Manual `立即同步`: render and write immediately under protection rules.
#[tauri::command]
pub async fn obsidian_sync_now(
    paper_id: String,
    confirm_create_folder: Option<bool>,
    state: State<'_, AppState>,
) -> Result<ObsidianNoteStatus, AppError> {
    let service = state.obsidian.clone();
    let confirm = confirm_create_folder.unwrap_or(false);
    run_blocking("obsidian_sync_now", move || {
        service.sync_now(&paper_id, confirm)
    })
    .await
}

/// Explicit user-confirmed recreation of a note deleted in Obsidian. Never
/// invoked automatically.
#[tauri::command]
pub async fn obsidian_recreate_note(
    paper_id: String,
    state: State<'_, AppState>,
) -> Result<ObsidianNoteStatus, AppError> {
    let service = state.obsidian.clone();
    run_blocking("obsidian_recreate_note", move || {
        service.recreate_note(&paper_id)
    })
    .await
}

/// Open the linked Paper Note in Obsidian via `obsidian://open`.
#[tauri::command]
pub async fn obsidian_open_note(
    paper_id: String,
    state: State<'_, AppState>,
) -> Result<ObsidianOpenResult, AppError> {
    let service = state.obsidian.clone();
    run_blocking("obsidian_open_note", move || service.open_note(&paper_id)).await
}
