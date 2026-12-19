//! Process-wide Tauri state owned by Rust.

use crate::annotations::AnnotationHistory;
use crate::db::Database;
use crate::error::AppError;
use crate::jobs::JobRegistry;
use crate::obsidian::sync::ObsidianService;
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
    pub annotations: Arc<AnnotationHistory>,
    pub obsidian: Arc<ObsidianService>,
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
        let db = Arc::new(Database::open_at(&paths.db_path(), &paths.backups_dir())?);
        let home = crate::platform::paths::home_dir();
        let obsidian = Arc::new(ObsidianService::new_default(Arc::clone(&db), home));
        Ok(Self {
            paths,
            db,
            jobs: Arc::new(JobRegistry::new()),
            secrets,
            providers,
            translation_concurrency: Arc::new(TranslationConcurrency::default()),
            annotations: Arc::new(AnnotationHistory::new()),
            obsidian,
        })
    }

    /// Apply a validated/staged backup restore while serializing Obsidian
    /// syncs, clearing stale undo state, and marking restored Paper Notes for
    /// `paper_id` rematching. The vault itself is never written by this call.
    pub fn apply_backup_restore(
        &self,
        staging_id: &str,
        confirmed: bool,
    ) -> Result<crate::backup::BackupRestoreResult, AppError> {
        apply_backup_restore_with(
            &self.db,
            &self.paths,
            &self.jobs,
            &self.annotations,
            &self.obsidian,
            staging_id,
            confirmed,
        )
    }
}

/// Shared restore orchestration used by `AppState` and the IPC command.
pub fn apply_backup_restore_with(
    db: &Arc<Database>,
    paths: &AppPaths,
    jobs: &Arc<JobRegistry>,
    annotations: &Arc<AnnotationHistory>,
    obsidian: &Arc<ObsidianService>,
    staging_id: &str,
    confirmed: bool,
) -> Result<crate::backup::BackupRestoreResult, AppError> {
    jobs.cancel_for_kind(crate::jobs::JobKind::Translation);
    jobs.cancel_for_kind(crate::jobs::JobKind::Ai);
    obsidian.with_restore_guard(|| {
        let result = crate::backup::apply_restore(db, paths, staging_id, confirmed)?;
        annotations.clear();
        obsidian.rematch_after_restore()?;
        Ok(result)
    })
}
