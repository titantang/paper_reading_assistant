//! Unified IPC error envelope.
//!
//! Every Tauri command returns `Result<T, AppError>`. `AppError` serializes
//! into the tagged envelope described in spec §4.6 with a closed `kind` set so
//! the frontend can present actionable UI and fall back to `message`.

use serde::{Deserialize, Serialize};

/// Closed set of error kinds shared by every Rust command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    Validation,
    NotFound,
    Conflict,
    Permission,
    Io,
    Database,
    Network,
    Offline,
    Auth,
    RateLimited,
    Quota,
    ProviderRequest,
    ContentRefused,
    ContextOverflow,
    Cancelled,
    Migration,
    BackupInvalid,
    VaultInvalid,
    Internal,
}

impl ErrorKind {
    /// Every kind in the closed set, in specification order.
    pub const ALL: [ErrorKind; 19] = [
        ErrorKind::Validation,
        ErrorKind::NotFound,
        ErrorKind::Conflict,
        ErrorKind::Permission,
        ErrorKind::Io,
        ErrorKind::Database,
        ErrorKind::Network,
        ErrorKind::Offline,
        ErrorKind::Auth,
        ErrorKind::RateLimited,
        ErrorKind::Quota,
        ErrorKind::ProviderRequest,
        ErrorKind::ContentRefused,
        ErrorKind::ContextOverflow,
        ErrorKind::Cancelled,
        ErrorKind::Migration,
        ErrorKind::BackupInvalid,
        ErrorKind::VaultInvalid,
        ErrorKind::Internal,
    ];

    /// Stable snake_case wire name.
    pub const fn as_str(self) -> &'static str {
        match self {
            ErrorKind::Validation => "validation",
            ErrorKind::NotFound => "not_found",
            ErrorKind::Conflict => "conflict",
            ErrorKind::Permission => "permission",
            ErrorKind::Io => "io",
            ErrorKind::Database => "database",
            ErrorKind::Network => "network",
            ErrorKind::Offline => "offline",
            ErrorKind::Auth => "auth",
            ErrorKind::RateLimited => "rate_limited",
            ErrorKind::Quota => "quota",
            ErrorKind::ProviderRequest => "provider_request",
            ErrorKind::ContentRefused => "content_refused",
            ErrorKind::ContextOverflow => "context_overflow",
            ErrorKind::Cancelled => "cancelled",
            ErrorKind::Migration => "migration",
            ErrorKind::BackupInvalid => "backup_invalid",
            ErrorKind::VaultInvalid => "vault_invalid",
            ErrorKind::Internal => "internal",
        }
    }
}

/// Error returned from every domain command.
///
/// Serialized shape: `{ kind, message, retryable?, retryAfterSec?, provider?,
/// field?, action? }`. Never include API keys, prompts, paper text, note
/// content, or raw request headers in `message`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[error("{message}")]
#[serde(rename_all = "camelCase")]
pub struct AppError {
    pub kind: ErrorKind,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retryable: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retry_after_sec: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action: Option<String>,
}

impl AppError {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            retryable: None,
            retry_after_sec: None,
            provider: None,
            field: None,
            action: None,
        }
    }

    pub fn validation(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Validation, message)
    }
    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::NotFound, message)
    }
    pub fn conflict(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Conflict, message)
    }
    pub fn permission(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Permission, message)
    }
    pub fn io(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Io, message)
    }
    pub fn database(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Database, message)
    }
    pub fn network(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Network, message)
    }
    pub fn offline(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Offline, message)
    }
    pub fn auth(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Auth, message)
    }
    pub fn rate_limited(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::RateLimited, message)
    }
    pub fn quota(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Quota, message)
    }
    pub fn provider_request(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::ProviderRequest, message)
    }
    pub fn content_refused(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::ContentRefused, message)
    }
    pub fn context_overflow(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::ContextOverflow, message)
    }
    pub fn cancelled(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Cancelled, message)
    }
    pub fn migration(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Migration, message)
    }
    pub fn backup_invalid(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::BackupInvalid, message)
    }
    pub fn vault_invalid(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::VaultInvalid, message)
    }
    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Internal, message)
    }

    pub fn with_retryable(mut self, retryable: bool) -> Self {
        self.retryable = Some(retryable);
        self
    }

    pub fn with_retry_after_sec(mut self, seconds: u64) -> Self {
        self.retry_after_sec = Some(seconds);
        self
    }

    pub fn with_provider(mut self, provider: impl Into<String>) -> Self {
        self.provider = Some(provider.into());
        self
    }

    pub fn with_field(mut self, field: impl Into<String>) -> Self {
        self.field = Some(field.into());
        self
    }

    pub fn with_action(mut self, action: impl Into<String>) -> Self {
        self.action = Some(action.into());
        self
    }

    /// Classify an OS I/O failure into a stable envelope.
    pub fn from_io(context: &str, err: &std::io::Error) -> Self {
        use std::io::ErrorKind as IoKind;
        let kind = match err.kind() {
            IoKind::PermissionDenied => ErrorKind::Permission,
            _ => ErrorKind::Io,
        };
        let retryable = matches!(
            err.kind(),
            IoKind::Interrupted | IoKind::WouldBlock | IoKind::TimedOut
        );
        Self::new(kind, format!("{context}: {err}"))
            .with_retryable(retryable)
            .with_action("retry")
    }

    /// Map a SQLite error without leaking SQL text or bound values.
    pub fn from_sqlite(context: &str, err: &rusqlite::Error) -> Self {
        let message = match err {
            rusqlite::Error::SqliteFailure(code, _) => {
                format!("{context}: SQLite error code {}", code.code as i32)
            }
            _ => format!("{context}: database operation failed"),
        };
        Self::database(message)
    }
}

impl From<rusqlite::Error> for AppError {
    fn from(err: rusqlite::Error) -> Self {
        Self::from_sqlite("database operation failed", &err)
    }
}

impl From<rusqlite_migration::Error> for AppError {
    fn from(err: rusqlite_migration::Error) -> Self {
        let detail = match err {
            rusqlite_migration::Error::RusqliteError { err, .. } => match err {
                rusqlite::Error::SqliteFailure(code, _) => {
                    format!("SQLite error code {}", code.code as i32)
                }
                other => AppError::from_sqlite("migration statement failed", &other).message,
            },
            other => other.to_string(),
        };
        Self::migration(format!("database migration failed: {detail}"))
            .with_action("restore from backup")
    }
}
