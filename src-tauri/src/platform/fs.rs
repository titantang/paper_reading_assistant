//! Atomic filesystem helpers: hidden temp file in the same directory + rename.

use crate::error::AppError;
use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

fn temp_sibling_path(parent: &Path, file_name: &std::ffi::OsStr) -> PathBuf {
    let mut temp_name = OsString::from(".");
    temp_name.push(file_name);
    temp_name.push(format!(
        ".tmp-{}-{}",
        std::process::id(),
        TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    parent.join(temp_name)
}

fn target_parent_and_name(path: &Path) -> Result<(&Path, &std::ffi::OsStr), AppError> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or_else(|| AppError::validation("target path has no parent directory"))?;
    let file_name = path
        .file_name()
        .ok_or_else(|| AppError::validation("target path has no file name"))?;
    Ok((parent, file_name))
}

/// Write `bytes` to `path` atomically.
///
/// The temporary file is hidden, lives in the destination directory, is
/// flushed before rename, and is always removed on failure so no half-written
/// file or stray temp file is left behind.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), AppError> {
    let (parent, file_name) = target_parent_and_name(path)?;

    std::fs::create_dir_all(parent)
        .map_err(|e| AppError::from_io("failed to create target directory", &e))?;

    let temp_path = temp_sibling_path(parent, file_name);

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

/// Copy `source` to `target` atomically by streaming into a hidden sibling
/// temporary file, flushing it, and renaming it into place.
///
/// On any failure the temporary file is removed and the destination is left
/// untouched.
pub fn copy_atomic(source: &Path, target: &Path) -> Result<u64, AppError> {
    let (parent, file_name) = target_parent_and_name(target)?;

    std::fs::create_dir_all(parent)
        .map_err(|e| AppError::from_io("failed to create target directory", &e))?;

    let temp_path = temp_sibling_path(parent, file_name);

    let result = (|| -> Result<u64, AppError> {
        let mut source_file = std::fs::File::open(source)
            .map_err(|e| AppError::from_io("failed to open source file", &e))?;
        let mut temp_file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp_path)
            .map_err(|e| AppError::from_io("failed to create temporary file", &e))?;

        let mut buffer = [0u8; 64 * 1024];
        let mut total: u64 = 0;
        loop {
            let read = source_file
                .read(&mut buffer)
                .map_err(|e| AppError::from_io("failed to read source file", &e))?;
            if read == 0 {
                break;
            }
            temp_file
                .write_all(&buffer[..read])
                .map_err(|e| AppError::from_io("failed to write temporary file", &e))?;
            total += read as u64;
        }
        temp_file
            .sync_all()
            .map_err(|e| AppError::from_io("failed to flush temporary file", &e))?;
        drop(temp_file);
        std::fs::rename(&temp_path, target)
            .map_err(|e| AppError::from_io("failed to finalize copied file", &e))?;
        Ok(total)
    })();

    if result.is_err() {
        let _ = std::fs::remove_file(&temp_path);
    }
    result
}
