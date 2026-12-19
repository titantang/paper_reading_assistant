//! Long-running job identifiers, cancellation tokens, and typed progress
//! streaming over Tauri `Channel<T>`.

use crate::error::AppError;
use crate::ids::new_uuid_v7;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::Mutex;
use tokio_util::sync::CancellationToken;

/// Typed progress DTO streamed through a per-request `Channel`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JobProgress {
    pub job_id: String,
    pub stage: String,
    pub completed: u32,
    pub total: u32,
}

/// Channel type used by long-running commands to stream progress to the UI.
pub type JobProgressChannel = tauri::ipc::Channel<JobProgress>;

/// Send one progress update over an IPC channel.
pub fn emit_progress(channel: &JobProgressChannel, progress: JobProgress) -> Result<(), AppError> {
    channel
        .send(progress)
        .map_err(|_| AppError::internal("failed to send job progress to webview"))
}

/// A registered job and its cancellation token.
#[derive(Debug, Clone)]
pub struct JobRegistration {
    pub job_id: String,
    pub token: CancellationToken,
}

/// In-memory registry mapping generated `job_id`s to cancellation tokens.
#[derive(Debug, Default)]
pub struct JobRegistry {
    jobs: Mutex<HashMap<String, CancellationToken>>,
}

impl JobRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a new job with a Rust-generated UUIDv7 identifier.
    pub fn register(&self) -> JobRegistration {
        let job_id = new_uuid_v7();
        let token = CancellationToken::new();
        self.jobs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(job_id.clone(), token.clone());
        JobRegistration { job_id, token }
    }

    /// Cancel a registered job. Returns false when the id is unknown.
    pub fn cancel(&self, job_id: &str) -> bool {
        let guard = self
            .jobs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match guard.get(job_id) {
            Some(token) => {
                token.cancel();
                true
            }
            None => false,
        }
    }

    /// Remove a finished job from the registry.
    pub fn finish(&self, job_id: &str) -> bool {
        self.jobs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(job_id)
            .is_some()
    }

    /// Number of jobs currently registered.
    pub fn active_count(&self) -> usize {
        self.jobs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .len()
    }
}
