//! Process-wide Tauri state owned by Rust.

use crate::db::Database;
use crate::error::AppError;
use crate::jobs::JobRegistry;
use crate::platform::paths::AppPaths;
use crate::platform::secrets::{KeychainSecretStore, SecretStore};
use crate::providers::ProviderRegistry;
use crate::translation::pipeline::TranslationConcurrency;
use std::sync::Arc;

/// State managed by Tauri and passed to commands.
pub struct AppState {
    pub paths: AppPaths,
    pub db: Arc<Database>,
    pub jobs: Arc<JobRegistry>,
    pub secrets: Arc<dyn SecretStore>,
    pub providers: Arc<ProviderRegistry>,
    pub translation_concurrency: Arc<TranslationConcurrency>,
}

impl AppState {
    /// Prepare directories, open/migrate the database, and build app state.
    pub fn initialize(paths: AppPaths) -> Result<Self, AppError> {
        Self::initialize_with(
            paths,
            Arc::new(KeychainSecretStore::with_default_service()),
            Arc::new(ProviderRegistry::new()),
        )
    }

    /// Initialize with injected secret store / Provider registry (tests and
    /// future development seams).
    pub fn initialize_with(
        paths: AppPaths,
        secrets: Arc<dyn SecretStore>,
        providers: Arc<ProviderRegistry>,
    ) -> Result<Self, AppError> {
        paths.ensure_dirs()?;
        let db = Database::open_at(&paths.db_path(), &paths.backups_dir())?;
        Ok(Self {
            paths,
            db: Arc::new(db),
            jobs: Arc::new(JobRegistry::new()),
            secrets,
            providers,
            translation_concurrency: Arc::new(TranslationConcurrency::default()),
        })
    }
}
