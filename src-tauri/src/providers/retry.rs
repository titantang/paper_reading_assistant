//! Bounded retry policy for transient Provider failures.
//!
//! Only connection/timeout, 408/409, retryable 429 (`Retry-After` honored), and
//! 5xx/529 are retried. Auth, validation, quota/billing, content refusal, and
//! context overflow are never retried. Retry-After is respected without
//! jitter; exponential backoff uses a small bounded jitter.

use crate::error::{AppError, ErrorKind};
use crate::logging;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio_util::sync::CancellationToken;

pub type SleepFuture = Pin<Box<dyn Future<Output = ()> + Send>>;

pub trait Sleeper: Send + Sync {
    fn sleep(&self, duration: Duration) -> SleepFuture;
}

pub struct TokioSleeper;

impl Sleeper for TokioSleeper {
    fn sleep(&self, duration: Duration) -> SleepFuture {
        Box::pin(tokio::time::sleep(duration))
    }
}

/// Test seam that records requested delays without actually waiting.
#[derive(Default)]
pub struct RecordingSleeper {
    delays: Mutex<Vec<Duration>>,
}

impl RecordingSleeper {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn delays(&self) -> Vec<Duration> {
        self.delays
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }
}

impl Sleeper for RecordingSleeper {
    fn sleep(&self, duration: Duration) -> SleepFuture {
        self.delays
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(duration);
        Box::pin(std::future::ready(()))
    }
}

#[derive(Clone)]
pub struct RetryPolicy {
    pub max_attempts: u32,
    pub base_delay: Duration,
    pub max_delay: Duration,
    pub max_elapsed: Duration,
    /// Longest Retry-After we are willing to wait in-process. Larger values
    /// surface a rate_limited error immediately with `retryAfterSec`.
    pub max_retry_after: Duration,
    pub sleeper: Arc<dyn Sleeper>,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            max_attempts: 3,
            base_delay: Duration::from_millis(500),
            max_delay: Duration::from_secs(10),
            max_elapsed: Duration::from_secs(30),
            max_retry_after: Duration::from_secs(60),
            sleeper: Arc::new(TokioSleeper),
        }
    }
}

impl RetryPolicy {
    pub fn with_sleeper(mut self, sleeper: Arc<dyn Sleeper>) -> Self {
        self.sleeper = sleeper;
        self
    }

    pub fn fast_for_tests(sleeper: Arc<dyn Sleeper>) -> Self {
        Self {
            max_attempts: 3,
            base_delay: Duration::from_millis(10),
            max_delay: Duration::from_millis(100),
            max_elapsed: Duration::from_secs(5),
            max_retry_after: Duration::from_secs(5),
            sleeper,
        }
    }
}

/// Whether an error is classified as transient and eligible for automatic
/// retry. This intentionally whitelists kinds so auth/quota/validation/content
/// errors can never be retried even if their `retryable` flag is unset.
pub fn is_transient(err: &AppError) -> bool {
    match err.kind {
        ErrorKind::Network | ErrorKind::Offline => true,
        ErrorKind::RateLimited => err.retryable != Some(false),
        ErrorKind::ProviderRequest => err.retryable == Some(true),
        _ => false,
    }
}

static JITTER_COUNTER: AtomicU64 = AtomicU64::new(1);

fn jitter_factor(attempt: u32) -> f64 {
    let counter = JITTER_COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as u64)
        .unwrap_or(0);
    let mixed = nanos
        .wrapping_mul(6364136223846793005)
        .wrapping_add(counter.wrapping_mul(1442695040888963407))
        .wrapping_add((attempt as u64).wrapping_mul(0x9e3779b97f4a7c15));
    // Factor in [0.75, 1.25)
    let unit = ((mixed >> 11) as f64) / ((1u64 << 53) as f64);
    0.75 + 0.5 * unit
}

pub fn exponential_delay(policy: &RetryPolicy, attempt: u32) -> Duration {
    let exponent = attempt.saturating_sub(1).min(10);
    let raw_ms = policy.base_delay.as_millis() as u64 * (1u64 << exponent);
    let cap_ms = policy.max_delay.as_millis() as u64;
    let capped_ms = raw_ms.min(cap_ms);
    let jittered = (capped_ms as f64 * jitter_factor(attempt)).round() as u64;
    let final_ms = jittered.min(cap_ms).max(1);
    Duration::from_millis(final_ms)
}

fn canceled_error(provider_id: &str) -> AppError {
    AppError::cancelled("Provider 请求已取消")
        .with_provider(provider_id.to_string())
        .with_retryable(false)
}

/// Execute a fallible async operation with bounded retries.
pub async fn run_with_retry<'a, T, F, Fut>(
    policy: &RetryPolicy,
    provider_id: &'a str,
    cancel: Option<&'a CancellationToken>,
    mut op: F,
) -> Result<T, AppError>
where
    F: FnMut(u32) -> Fut,
    Fut: Future<Output = Result<T, AppError>> + 'a,
{
    if let Some(token) = cancel {
        if token.is_cancelled() {
            return Err(canceled_error(provider_id));
        }
    }
    let max_attempts = policy.max_attempts.max(1);
    let started = Instant::now();
    let mut attempt = 1;
    loop {
        match op(attempt).await {
            Ok(value) => {
                if attempt > 1 {
                    logging::log_event(
                        log::Level::Info,
                        "provider_request_retry_succeeded",
                        &[
                            ("provider_id", provider_id),
                            ("attempt", &attempt.to_string()),
                        ],
                    );
                }
                return Ok(value);
            }
            Err(err) => {
                let transient = is_transient(&err);
                let attempts_left = attempt < max_attempts;
                if !transient || !attempts_left || started.elapsed() >= policy.max_elapsed {
                    log_provider_failure(provider_id, attempt, &err);
                    return Err(err);
                }

                // Honor Retry-After strictly for rate-limited responses.
                let delay = if err.kind == ErrorKind::RateLimited {
                    if let Some(seconds) = err.retry_after_sec {
                        let wait = Duration::from_secs(seconds);
                        if wait > policy.max_retry_after {
                            log_provider_failure(provider_id, attempt, &err);
                            return Err(err);
                        }
                        wait
                    } else {
                        exponential_delay(policy, attempt)
                    }
                } else {
                    exponential_delay(policy, attempt)
                };

                if started.elapsed().saturating_add(delay) > policy.max_elapsed {
                    log_provider_failure(provider_id, attempt, &err);
                    return Err(err);
                }

                logging::log_event(
                    log::Level::Warn,
                    "provider_request_retry",
                    &[
                        ("provider_id", provider_id),
                        ("attempt", &attempt.to_string()),
                        ("error_kind", err.kind.as_str()),
                        ("delay_ms", &delay.as_millis().to_string()),
                    ],
                );

                if let Some(token) = cancel {
                    tokio::select! {
                        _ = token.cancelled() => return Err(canceled_error(provider_id)),
                        _ = policy.sleeper.sleep(delay) => {}
                    }
                } else {
                    policy.sleeper.sleep(delay).await;
                }
                attempt += 1;
            }
        }
    }
}

fn log_provider_failure(provider_id: &str, attempt: u32, err: &AppError) {
    logging::log_event(
        log::Level::Warn,
        "provider_request_failed",
        &[
            ("provider_id", provider_id),
            ("attempt", &attempt.to_string()),
            ("error_kind", err.kind.as_str()),
        ],
    );
}
