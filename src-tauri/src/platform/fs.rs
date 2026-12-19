//! Atomic filesystem helpers: hidden temp file in the same directory + rename.

use crate::error::AppError;
use std::ffi::OsString;
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Write `bytes` to `path` atomically.
///
/// The temporary file is hidden, lives in the destination directory, is
/// flushed before rename, and is always removed on failure so no half-written
/// file or stray temp file is left behind.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), AppError> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or_else(|| AppError::validation("target path has no parent directory"))?;
    let file_name = path
        .file_name()
        .ok_or_else(|| AppError::validation("target path has no file name"))?;

    std::fs::create_dir_all(parent)
        .map_err(|e| AppError::from_io("failed to create target directory", &e))?;

    let mut temp_name = OsString::from(".");
    temp_name.push(file_name);
    temp_name.push(format!(
        ".tmp-{}-{}",
        std::process::id(),
        TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let temp_path = parent.join(temp_name);

    let result = (|| -> Result<(), AppError> {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp_path)
            .map_err(|e| AppError::from_io("failed to create temporary file", &e))?;
        file.write_all(bytes)
            .map_err(|e| AppError::from_io("failed to write temporary file", &e))?;
        file.sync_all()
            .map_err(|e| AppError::from_io("failed to flush temporary file", &e))?;
        drop(file);
        std::fs::rename(&temp_path, path)
            .map_err(|e| AppError::from_io("failed to atomically replace target file", &e))?;
        Ok(())
    })();

    if result.is_err() {
        let _ = std::fs::remove_file(&temp_path);
    }
    result
}
