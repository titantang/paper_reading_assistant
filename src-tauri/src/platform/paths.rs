//! Application directory resolution through the Tauri path API.

use crate::error::AppError;
use std::path::PathBuf;
use tauri::{AppHandle, Manager, Runtime};

/// Resolve the user's home directory without hardcoding system paths.
pub fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Resolved per-application directories.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppPaths {
    pub data_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub log_dir: PathBuf,
}

impl AppPaths {
    /// Construct paths from explicit roots (used by tests and platform adapters).
    pub fn from_roots(data_dir: PathBuf, cache_dir: PathBuf, log_dir: PathBuf) -> Self {
        Self {
            data_dir,
            cache_dir,
            log_dir,
        }
    }

    /// Resolve app data/cache/log directories from Tauri's platform path API.
    pub fn from_app<R: Runtime>(app: &AppHandle<R>) -> Result<Self, AppError> {
        let resolver = app.path();
        let data_dir = resolver
            .app_data_dir()
            .map_err(|e| AppError::internal(format!("failed to resolve app data dir: {e}")))?;
        let cache_dir = resolver
            .app_cache_dir()
            .map_err(|e| AppError::internal(format!("failed to resolve app cache dir: {e}")))?;
        let log_dir = resolver
            .app_log_dir()
            .map_err(|e| AppError::internal(format!("failed to resolve app log dir: {e}")))?;
        Ok(Self::from_roots(data_dir, cache_dir, log_dir))
    }

    /// `<appDataDir>/library.db`
    pub fn db_path(&self) -> PathBuf {
        self.data_dir.join("library.db")
    }

    /// `<appDataDir>/backups/`
    pub fn backups_dir(&self) -> PathBuf {
        self.data_dir.join("backups")
    }

    /// `<appDataDir>/library/pdfs/`
    pub fn pdfs_dir(&self) -> PathBuf {
        self.data_dir.join("library").join("pdfs")
    }

    /// `<appDataDir>/library/replacements/` — staged replacement PDFs and
    /// metadata awaiting webview extraction and atomic commit.
    pub fn replacements_dir(&self) -> PathBuf {
        self.data_dir.join("library").join("replacements")
    }

    /// `<appCacheDir>/text/`
    pub fn text_cache_dir(&self) -> PathBuf {
        self.cache_dir.join("text")
    }

    /// `<appCacheDir>/thumbs/`
    pub fn thumbs_cache_dir(&self) -> PathBuf {
        self.cache_dir.join("thumbs")
    }

    /// Create the application-owned directories required at startup.
    pub fn ensure_dirs(&self) -> Result<(), AppError> {
        for dir in [
            &self.data_dir,
            &self.cache_dir,
            &self.log_dir,
            &self.backups_dir(),
            &self.pdfs_dir(),
            &self.replacements_dir(),
            &self.text_cache_dir(),
            &self.thumbs_cache_dir(),
        ] {
            std::fs::create_dir_all(dir)
                .map_err(|e| AppError::from_io("failed to create application directory", &e))?;
        }
        Ok(())
    }
}
