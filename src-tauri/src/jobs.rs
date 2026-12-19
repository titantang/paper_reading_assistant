//! Long-running job identifiers, cancellation tokens, and typed progress
//! streaming over Tauri `Channel<T>`.

use crate::error::AppError;
use crate::ids::new_uuid_v7;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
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

/// Domain category of a registered job. Used to scope bulk cancellations
/// (for example clearing AI history must not cancel translation jobs).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobKind {
    Translation,
    Ai,
}

/// A registered job and its cancellation token.
#[derive(Debug, Clone)]
pub struct JobRegistration {
    pub job_id: String,
    pub token: CancellationToken,
    pub provider_id: Option<String>,
    pub paper_id: Option<String>,
    /// Set when the user explicitly pauses this job (distinguishes pause from
    /// cancel while both interrupt in-flight work through `token`).
    pub paused: Arc<AtomicBool>,
}

#[derive(Debug, Clone)]
struct ActiveJob {
    kind: JobKind,
    token: CancellationToken,
    provider_id: Option<String>,
    paper_id: Option<String>,
    paused: Arc<AtomicBool>,
}

/// In-memory registry mapping generated `job_id`s to cancellation tokens.
#[derive(Debug, Default)]
pub struct JobRegistry {
    jobs: Mutex<HashMap<String, ActiveJob>>,
}

impl JobRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a new translation job with a Rust-generated UUIDv7 identifier.
    pub fn register(&self) -> JobRegistration {
        self.register_internal(JobKind::Translation, None, None)
    }

    /// Register a translation job associated with a Provider so deleting that
    /// Provider can cancel in-flight work.
    pub fn register_for_provider(&self, provider_id: &str) -> JobRegistration {
        self.register_internal(JobKind::Translation, Some(provider_id.to_string()), None)
    }

    /// Register a translation job associated with a Paper so replacing or
    /// deleting that Paper can cancel in-flight work.
    pub fn register_for_paper(&self, paper_id: &str) -> JobRegistration {
        self.register_internal(JobKind::Translation, None, Some(paper_id.to_string()))
    }

    /// Register a translation job associated with both a Provider and a Paper.
    pub fn register_for_provider_and_paper(
        &self,
        provider_id: &str,
        paper_id: &str,
    ) -> JobRegistration {
        self.register_internal(
            JobKind::Translation,
            Some(provider_id.to_string()),
            Some(paper_id.to_string()),
        )
    }

    /// Register an AI streaming job associated with a Provider.
    pub fn register_ai_for_provider(&self, provider_id: &str) -> JobRegistration {
        self.register_internal(JobKind::Ai, Some(provider_id.to_string()), None)
    }

    /// Register an AI streaming job associated with both a Provider and a Paper.
    pub fn register_ai_for_provider_and_paper(
        &self,
        provider_id: &str,
        paper_id: &str,
    ) -> JobRegistration {
        self.register_internal(
            JobKind::Ai,
            Some(provider_id.to_string()),
            Some(paper_id.to_string()),
        )
    }

    fn register_internal(
        &self,
        kind: JobKind,
        provider_id: Option<String>,
        paper_id: Option<String>,
    ) -> JobRegistration {
        let job_id = new_uuid_v7();
        let token = CancellationToken::new();
        let paused = Arc::new(AtomicBool::new(false));
        self.jobs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(
                job_id.clone(),
                ActiveJob {
                    kind,
                    token: token.clone(),
                    provider_id: provider_id.clone(),
                    paper_id: paper_id.clone(),
                    paused: Arc::clone(&paused),
                },
            );
        JobRegistration {
            job_id,
            token,
            provider_id,
            paper_id,
            paused,
        }
    }

    /// Cancel a registered job. Returns false when the id is unknown.
    pub fn cancel(&self, job_id: &str) -> bool {
        let guard = self
            .jobs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match guard.get(job_id) {
            Some(job) => {
                job.token.cancel();
                true
            }
            None => false,
        }
    }

    /// Pause a registered job: mark it paused and interrupt in-flight work so
    /// completed entries are preserved and resumable. Returns false when the
    /// id is unknown.
    pub fn pause(&self, job_id: &str) -> bool {
        let guard = self
            .jobs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match guard.get(job_id) {
            Some(job) => {
                job.paused.store(true, Ordering::SeqCst);
                job.token.cancel();
                true
            }
            None => false,
        }
    }

    /// Cancel every job of one kind (for example all in-flight AI requests when
    /// clearing AI history) and return their ids.
    pub fn cancel_for_kind(&self, kind: JobKind) -> Vec<String> {
        let guard = self
            .jobs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut cancelled: Vec<String> = guard
            .iter()
            .filter(|(_, job)| job.kind == kind && !job.token.is_cancelled())
            .map(|(job_id, _)| job_id.clone())
            .collect();
        for job_id in &cancelled {
            if let Some(job) = guard.get(job_id) {
                job.token.cancel();
            }
        }
        cancelled.sort();
        cancelled
    }

    /// Cancel every job associated with a Provider and return their ids.
    pub fn cancel_for_provider(&self, provider_id: &str) -> Vec<String> {
        let guard = self
            .jobs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut cancelled: Vec<String> = guard
            .iter()
            .filter(|(_, job)| job.provider_id.as_deref() == Some(provider_id))
            .map(|(job_id, _)| job_id.clone())
            .collect();
        for job_id in &cancelled {
            if let Some(job) = guard.get(job_id) {
                job.token.cancel();
            }
        }
        cancelled.sort();
        cancelled
    }

    /// Cancel every in-flight job belonging to one Paper (translation, AI, or
    /// both) and return their ids.
    pub fn cancel_for_paper(&self, paper_id: &str) -> Vec<String> {
        let guard = self
            .jobs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut cancelled: Vec<String> = guard
            .iter()
            .filter(|(_, job)| {
                job.paper_id.as_deref() == Some(paper_id) && !job.token.is_cancelled()
            })
            .map(|(job_id, _)| job_id.clone())
            .collect();
        for job_id in &cancelled {
            if let Some(job) = guard.get(job_id) {
                job.token.cancel();
            }
        }
        cancelled.sort();
        cancelled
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
