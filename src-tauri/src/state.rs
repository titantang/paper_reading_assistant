//! Process-wide Tauri state owned by Rust.

use crate::db::Database;
use crate::error::AppError;
use crate::jobs::JobRegistry;
use crate::platform::paths::AppPaths;
use std::sync::Arc;

/// State managed by Tauri and passed to commands.
pub struct AppState {
    pub paths: AppPaths,
    pub db: Arc<Database>,
    pub jobs: Arc<JobRegistry>,
}

impl AppState {
    /// Prepare directories, open/migrate the database, and build app state.
    pub fn initialize(paths: AppPaths) -> Result<Self, AppError> {
        paths.ensure_dirs()?;
        let db = Database::open_at(&paths.db_path(), &paths.backups_dir())?;
        Ok(Self {
            paths,
            db: Arc::new(db),
            jobs: Arc::new(JobRegistry::new()),
        })
    }
}
