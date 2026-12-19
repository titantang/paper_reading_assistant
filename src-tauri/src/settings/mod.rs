//! Typed access to the SQLite `settings` key/value table.
//!
//! Values are validated JSON stored as TEXT; non-secret provider config,
//! task defaults, and privacy acknowledgements live here. Plaintext API keys
//! must never be written to this table.

pub mod general;
pub mod onboarding;

use crate::clock::now_utc_millis;
use crate::error::AppError;
use rusqlite::{params, Connection, OptionalExtension};
use serde::de::DeserializeOwned;
use serde::Serialize;

pub const KEY_PROVIDERS: &str = "providers";
pub const KEY_TASK_DEFAULTS: &str = "taskDefaults";
pub const KEY_PRIVACY_ACKNOWLEDGEMENTS: &str = "privacyAcknowledgements";
pub const KEY_OBSIDIAN_RESTORED_REMATCH: &str = "obsidianRestoredRematch";

/// Read and parse a settings value. Malformed stored JSON is classified as a
/// database error without echoing the stored content.
pub fn get_json<T: DeserializeOwned>(conn: &Connection, key: &str) -> Result<Option<T>, AppError> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT value_json FROM settings WHERE key = ?1",
            params![key],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| AppError::from_sqlite("failed to read settings", &e))?;
    match raw {
        None => Ok(None),
        Some(raw) => serde_json::from_str(&raw)
            .map(Some)
            .map_err(|_| AppError::database(format!("invalid JSON stored for setting {key}"))),
    }
}

/// Serialize and upsert a settings value.
pub fn set_json<T: Serialize>(conn: &Connection, key: &str, value: &T) -> Result<(), AppError> {
    let encoded = serde_json::to_string(value)
        .map_err(|_| AppError::internal(format!("failed to serialize setting {key}")))?;
    conn.execute(
        "INSERT INTO settings (key, value_json, updated_at) VALUES (?1, ?2, ?3)
         ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json, updated_at = excluded.updated_at",
        params![key, encoded, now_utc_millis()],
    )
    .map_err(|e| AppError::from_sqlite("failed to write settings", &e))?;
    Ok(())
}

/// Delete a settings key if present.
pub fn delete_key(conn: &Connection, key: &str) -> Result<(), AppError> {
    conn.execute("DELETE FROM settings WHERE key = ?1", params![key])
        .map_err(|e| AppError::from_sqlite("failed to delete setting", &e))?;
    Ok(())
}
