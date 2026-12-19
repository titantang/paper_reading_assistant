//! Development/test-only fault injection hooks.
//!
//! This entire module is compiled only when `debug_assertions` is enabled.
//! Release builds do not contain the hooks, state, or marker symbol.

use crate::error::AppError;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Mutex;

/// Marker string used by the release-compile-out test.
pub const MARKER: &str = "PRPA_FAULT_INJECTION_DEV_ONLY_MARKER";

/// Returns the marker proving this module is compiled into the current build.
pub fn marker() -> &'static str {
    MARKER
}

/// Deterministic faults that development/test builds can arm.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FaultKind {
    DiskFull,
    PermissionDenied,
    WriteInterrupted,
    CorruptDatabase,
    CorruptBackupManifest,
    RestoreSwapFailed,
}

static ARMED: Mutex<Option<FaultKind>> = Mutex::new(None);

fn lock_armed() -> std::sync::MutexGuard<'static, Option<FaultKind>> {
    ARMED
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Arm a one-shot fault for the next matching operation.
pub fn arm(kind: FaultKind) {
    *lock_armed() = Some(kind);
}

/// Disarm any pending fault.
pub fn clear() {
    *lock_armed() = None;
}

/// Return the currently armed fault, if any.
pub fn armed() -> Option<FaultKind> {
    *lock_armed()
}

fn take_if(predicate: impl FnOnce(FaultKind) -> bool) -> Option<FaultKind> {
    let mut guard = lock_armed();
    match *guard {
        Some(kind) if predicate(kind) => {
            *guard = None;
            Some(kind)
        }
        _ => None,
    }
}

/// Corrupt the database file just before opening it when `CorruptDatabase` is armed.
pub fn before_database_open(db_path: &Path) -> Result<(), AppError> {
    if take_if(|kind| kind == FaultKind::CorruptDatabase).is_none() {
        return Ok(());
    }
    if let Some(parent) = db_path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| AppError::from_io("failed to prepare corrupt database fault", &e))?;
    }
    for suffix in ["-wal", "-shm"] {
        let mut sidecar = db_path.as_os_str().to_os_string();
        sidecar.push(suffix);
        let _ = std::fs::remove_file(std::path::PathBuf::from(sidecar));
    }
    std::fs::write(
        db_path,
        b"corrupted by PRPA_FAULT_INJECTION_DEV_ONLY_MARKER",
    )
    .map_err(|e| AppError::from_io("failed to inject corrupt database", &e))?;
    Ok(())
}

/// Fail or interrupt the next pre-migration snapshot write.
pub fn before_snapshot_write(temp_path: &Path) -> Result<(), AppError> {
    let Some(kind) = take_if(|kind| {
        matches!(
            kind,
            FaultKind::DiskFull | FaultKind::PermissionDenied | FaultKind::WriteInterrupted
        )
    }) else {
        return Ok(());
    };

    match kind {
        FaultKind::DiskFull => Err(AppError::io(
            "injected fault: disk full while writing pre-migration snapshot",
        )
        .with_retryable(false)
        .with_action("free disk space and retry")),
        FaultKind::PermissionDenied => Err(AppError::permission(
            "injected fault: permission denied while writing pre-migration snapshot",
        )
        .with_retryable(false)
        .with_action("check folder permissions and retry")),
        FaultKind::WriteInterrupted => {
            // Leave a partial temp file; the migration code must clean it up.
            let _ = std::fs::write(temp_path, b"partial snapshot bytes");
            Err(AppError::io(
                "injected fault: write interrupted while creating pre-migration snapshot",
            )
            .with_retryable(true)
            .with_action("retry"))
        }
        FaultKind::CorruptDatabase
        | FaultKind::CorruptBackupManifest
        | FaultKind::RestoreSwapFailed => unreachable!("filtered above"),
    }
}

/// Fail or interrupt the next backup database snapshot / archive write.
pub fn before_backup_snapshot(temp_path: &Path) -> Result<(), AppError> {
    let Some(kind) = take_if(|kind| {
        matches!(
            kind,
            FaultKind::DiskFull | FaultKind::PermissionDenied | FaultKind::WriteInterrupted
        )
    }) else {
        return Ok(());
    };
    match kind {
        FaultKind::DiskFull => Err(AppError::io(
            "injected fault: disk full while creating backup snapshot",
        )
        .with_retryable(false)
        .with_action("free disk space and retry")),
        FaultKind::PermissionDenied => Err(AppError::permission(
            "injected fault: permission denied while creating backup snapshot",
        )
        .with_retryable(false)
        .with_action("check folder permissions and retry")),
        FaultKind::WriteInterrupted => {
            let _ = std::fs::write(temp_path, b"partial backup snapshot bytes");
            Err(AppError::io(
                "injected fault: write interrupted while creating backup snapshot",
            )
            .with_retryable(true)
            .with_action("retry"))
        }
        _ => unreachable!("filtered above"),
    }
}

/// Fail or interrupt the next backup archive write.
pub fn before_backup_write(temp_path: &Path) -> Result<(), AppError> {
    let Some(kind) = take_if(|kind| {
        matches!(
            kind,
            FaultKind::DiskFull | FaultKind::PermissionDenied | FaultKind::WriteInterrupted
        )
    }) else {
        return Ok(());
    };
    match kind {
        FaultKind::DiskFull => Err(AppError::io(
            "injected fault: disk full while writing backup archive",
        )
        .with_retryable(false)
        .with_action("free disk space and retry")),
        FaultKind::PermissionDenied => Err(AppError::permission(
            "injected fault: permission denied while writing backup archive",
        )
        .with_retryable(false)
        .with_action("check folder permissions and retry")),
        FaultKind::WriteInterrupted => {
            let _ = std::fs::write(temp_path, b"partial backup archive bytes");
            Err(AppError::io(
                "injected fault: write interrupted while writing backup archive",
            )
            .with_retryable(true)
            .with_action("retry"))
        }
        _ => unreachable!("filtered above"),
    }
}

/// When armed, the next exported backup contains an intentionally corrupt
/// manifest so restore validation can be exercised.
pub fn take_corrupt_backup_manifest() -> bool {
    take_if(|kind| kind == FaultKind::CorruptBackupManifest).is_some()
}

/// Fail or interrupt extraction of a restore into staging.
pub fn before_restore_extract(staging_dir: &Path) -> Result<(), AppError> {
    let Some(kind) = take_if(|kind| {
        matches!(
            kind,
            FaultKind::DiskFull | FaultKind::PermissionDenied | FaultKind::WriteInterrupted
        )
    }) else {
        return Ok(());
    };
    match kind {
        FaultKind::DiskFull => Err(AppError::io(
            "injected fault: disk full while staging backup restore",
        )
        .with_retryable(false)
        .with_action("free disk space and retry")),
        FaultKind::PermissionDenied => Err(AppError::permission(
            "injected fault: permission denied while staging backup restore",
        )
        .with_retryable(false)
        .with_action("check folder permissions and retry")),
        FaultKind::WriteInterrupted => {
            let _ = std::fs::write(staging_dir.join("partial-restore.tmp"), b"partial");
            Err(AppError::io(
                "injected fault: write interrupted while staging backup restore",
            )
            .with_retryable(true)
            .with_action("retry"))
        }
        _ => unreachable!("filtered above"),
    }
}

/// Corrupt staged restore files before validation when armed.
pub fn before_restore_validate(staging_dir: &Path) {
    let Some(kind) = take_if(|kind| {
        matches!(
            kind,
            FaultKind::CorruptDatabase | FaultKind::CorruptBackupManifest
        )
    }) else {
        return;
    };
    match kind {
        FaultKind::CorruptDatabase => {
            let _ = std::fs::write(
                staging_dir.join("library.db"),
                b"corrupted staged database bytes",
            );
        }
        FaultKind::CorruptBackupManifest => {
            let _ = std::fs::write(staging_dir.join("manifest.json"), b"{corrupted manifest");
        }
        _ => unreachable!("filtered above"),
    }
}

/// Fail the restore swap after the old Library has been moved aside, forcing
/// the rollback path to restore it.
pub fn before_restore_commit() -> Result<(), AppError> {
    if take_if(|kind| kind == FaultKind::RestoreSwapFailed).is_none() {
        return Ok(());
    }
    Err(AppError::io(
        "injected fault: restore replacement failed during atomic swap",
    )
    .with_retryable(true)
    .with_action("retry"))
}
