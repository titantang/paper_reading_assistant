//! Job cancellation command.

use crate::error::AppError;
use crate::ids::is_uuid_v7;
use crate::state::AppState;
use tauri::State;

/// Request cancellation of a Rust-owned long-running job.
#[tauri::command]
pub async fn job_cancel(job_id: String, state: State<'_, AppState>) -> Result<bool, AppError> {
    if !is_uuid_v7(&job_id) {
        return Err(AppError::validation("job id must be a UUIDv7").with_field("jobId"));
    }
    Ok(state.jobs.cancel(&job_id))
}
