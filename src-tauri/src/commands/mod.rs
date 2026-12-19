//! Tauri command modules grouped by domain.
//!
//! Every command returns `Result<T, AppError>` with typed `camelCase` DTOs.
//! Blocking SQLite/file work runs in async commands via [`run_blocking`]
//! (`spawn_blocking`); long-running work registers a `job_id` in
//! [`crate::jobs::JobRegistry`] and streams progress via `Channel<T>`.

use crate::error::AppError;

pub mod ai;
pub mod annotations;
pub mod backup;
pub mod cache;
pub mod jobs;
pub mod library;
pub mod obsidian;
pub mod providers;
pub mod reader;
pub mod settings;
pub mod translation;

/// Run blocking work off the async runtime thread.
pub async fn run_blocking<T, F>(task_name: &'static str, task: F) -> Result<T, AppError>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, AppError> + Send + 'static,
{
    match tokio::task::spawn_blocking(task).await {
        Ok(result) => result,
        Err(_) => {
            crate::logging::log_event(
                log::Level::Error,
                "blocking_task_failed",
                &[("task", task_name), ("error_kind", "internal")],
            );
            Err(AppError::internal(format!(
                "background task failed: {task_name}"
            )))
        }
    }
}
