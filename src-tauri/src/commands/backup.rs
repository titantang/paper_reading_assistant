//! Backup export/restore commands.
//!
//! The webview only picks paths through native dialogs and receives typed
//! progress/preview/result DTOs; archive creation, validation, staging, atomic
//! swap, rollback, and DB reopen all happen in Rust.

use crate::backup::{
    self, BackupExportResult, BackupProgress, BackupRestorePreview, BackupRestoreResult,
};
use crate::commands::run_blocking;
use crate::error::AppError;
use crate::state::{apply_backup_restore_with, AppState};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use tauri::ipc::Channel;
use tauri::State;

fn ensure_zip_extension(path: PathBuf) -> PathBuf {
    if path.extension().is_some() {
        path
    } else {
        let mut name = path.into_os_string();
        name.push(".zip");
        PathBuf::from(name)
    }
}

/// Constrain dialog-provided backup paths at the IPC boundary: absolute path,
/// `.zip` extension, no `..` components, and the expected file/directory type.
/// (Full Rust-issued capability tokens for dialog paths remain a future
/// hardening step; these checks reject traversal/arbitrary-path misuse now.)
fn validate_backup_path(
    raw: &str,
    must_exist: bool,
    field: &'static str,
) -> Result<PathBuf, AppError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AppError::validation("备份路径不能为空").with_field(field));
    }
    let path = Path::new(trimmed);
    if !path.is_absolute() {
        return Err(AppError::validation("备份路径必须是绝对路径").with_field(field));
    }
    if path
        .components()
        .any(|component| matches!(component, Component::ParentDir))
    {
        return Err(AppError::validation("备份路径不能包含 .. 路径片段").with_field(field));
    }
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.trim().is_empty())
        .ok_or_else(|| AppError::validation("备份路径缺少文件名").with_field(field))?;
    if !file_name.to_ascii_lowercase().ends_with(".zip") {
        return Err(AppError::validation("备份路径必须是 .zip 文件").with_field(field));
    }
    if must_exist {
        let meta = std::fs::metadata(path).map_err(|err| {
            if err.kind() == std::io::ErrorKind::NotFound {
                AppError::not_found("找不到指定的备份文件").with_field(field)
            } else {
                AppError::from_io("无法读取备份文件", &err).with_field(field)
            }
        })?;
        if !meta.is_file() {
            return Err(AppError::validation("备份路径不是普通文件").with_field(field));
        }
    } else if path.exists() && !path.is_file() {
        return Err(AppError::validation("备份保存目标不是普通文件").with_field(field));
    }
    Ok(path.to_path_buf())
}

/// Open the native save dialog with the timestamped default backup filename.
#[tauri::command]
pub async fn backup_pick_export_path(
    app: tauri::AppHandle,
) -> Result<Option<String>, AppError> {
    let default_name = backup::current_default_backup_filename();
    run_blocking("backup_pick_export_path", move || {
        use tauri_plugin_dialog::DialogExt;
        let picked = app
            .dialog()
            .file()
            .set_title("导出备份")
            .set_file_name(default_name)
            .add_filter("ZIP 备份", &["zip"])
            .blocking_save_file();
        match picked {
            None => Ok(None),
            Some(file_path) => {
                let path: PathBuf = file_path
                    .into_path()
                    .map_err(|err| AppError::internal(format!("无法读取所选保存路径：{err}")))?;
                Ok(Some(
                    ensure_zip_extension(path)
                        .to_string_lossy()
                        .into_owned(),
                ))
            }
        }
    })
    .await
}

/// Export a backup zip to the selected destination path, streaming progress.
#[tauri::command]
pub async fn backup_export(
    destination_path: String,
    on_progress: Channel<BackupProgress>,
    state: State<'_, AppState>,
) -> Result<BackupExportResult, AppError> {
    let destination = validate_backup_path(&destination_path, false, "destinationPath")?;
    let db = Arc::clone(&state.db);
    let paths = state.paths.clone();
    run_blocking("backup_export", move || {
        backup::export_backup_with_progress(
            &db,
            &paths,
            &destination,
            &mut |progress| {
                let _ = on_progress.send(progress);
            },
        )
    })
    .await
}

/// Reveal the finished backup file in Finder (`open -R`).
#[tauri::command]
pub async fn backup_reveal_in_finder(path: String) -> Result<(), AppError> {
    let target = validate_backup_path(&path, true, "path")?;
    run_blocking("backup_reveal_in_finder", move || {
        if !target.is_file() {
            return Err(AppError::not_found("找不到要显示的备份文件"));
        }
        #[cfg(target_os = "macos")]
        {
            let status = std::process::Command::new("open")
                .arg("-R")
                .arg(&target)
                .status()
                .map_err(|e| AppError::from_io("无法在访达中显示备份文件", &e))?;
            if !status.success() {
                return Err(AppError::io("在访达中显示备份文件失败"));
            }
            Ok(())
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = target;
            Err(AppError::internal("当前平台不支持在访达中显示"))
        }
    })
    .await
}

/// Open the native open dialog to choose a backup zip.
#[tauri::command]
pub async fn backup_pick_restore_zip(
    app: tauri::AppHandle,
) -> Result<Option<String>, AppError> {
    run_blocking("backup_pick_restore_zip", move || {
        use tauri_plugin_dialog::DialogExt;
        let picked = app
            .dialog()
            .file()
            .set_title("选择备份文件")
            .add_filter("ZIP 备份", &["zip"])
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

/// Validate a selected backup zip and stage it in a private temp directory.
/// Never modifies the current Library on success or failure.
#[tauri::command]
pub async fn backup_prepare_restore(
    zip_path: String,
    state: State<'_, AppState>,
) -> Result<BackupRestorePreview, AppError> {
    let zip_path = validate_backup_path(&zip_path, true, "zipPath")?;
    let paths = state.paths.clone();
    run_blocking("backup_prepare_restore", move || {
        backup::prepare_restore(&paths, &zip_path)
    })
    .await
}

/// Atomically apply a previously validated/staged restore after explicit user
/// confirmation, then reopen/migrate the restored database.
#[tauri::command]
pub async fn backup_apply_restore(
    staging_id: String,
    confirmed: bool,
    state: State<'_, AppState>,
) -> Result<BackupRestoreResult, AppError> {
    let db = Arc::clone(&state.db);
    let paths = state.paths.clone();
    let jobs = Arc::clone(&state.jobs);
    let annotations = Arc::clone(&state.annotations);
    let obsidian = Arc::clone(&state.obsidian);
    run_blocking("backup_apply_restore", move || {
        apply_backup_restore_with(
            &db,
            &paths,
            &jobs,
            &annotations,
            &obsidian,
            &staging_id,
            confirmed,
        )
    })
    .await
}

/// Discard a staged restore (user cancel or superseded preview).
#[tauri::command]
pub async fn backup_cancel_restore(
    staging_id: String,
    state: State<'_, AppState>,
) -> Result<(), AppError> {
    let paths = state.paths.clone();
    run_blocking("backup_cancel_restore", move || {
        backup::cancel_restore(&paths, &staging_id)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backup_path_validation_rejects_relative_traversal_non_zip_and_missing_files() {
        let dir = tempfile::tempdir().unwrap();
        let zip = dir.path().join("backup.zip");
        std::fs::write(&zip, b"zip").unwrap();

        let relative = validate_backup_path("backup.zip", false, "destinationPath").unwrap_err();
        assert_eq!(relative.kind, crate::error::ErrorKind::Validation);
        let traversal = validate_backup_path(
            &format!("{}/../escape.zip", dir.path().display()),
            false,
            "destinationPath",
        )
        .unwrap_err();
        assert_eq!(traversal.kind, crate::error::ErrorKind::Validation);
        let non_zip = validate_backup_path(
            &dir.path().join("backup.txt").to_string_lossy(),
            false,
            "destinationPath",
        )
        .unwrap_err();
        assert_eq!(non_zip.kind, crate::error::ErrorKind::Validation);
        let directory = validate_backup_path(
            &format!("{}/folder.zip", dir.path().display()),
            false,
            "destinationPath",
        );
        assert!(directory.is_ok(), "non-existing destination file is allowed");
        let missing = validate_backup_path(
            &dir.path().join("missing.zip").to_string_lossy(),
            true,
            "zipPath",
        )
        .unwrap_err();
        assert_eq!(missing.kind, crate::error::ErrorKind::NotFound);

        assert!(validate_backup_path(&zip.to_string_lossy(), true, "zipPath").is_ok());
    }
}
