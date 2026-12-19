//! SQLite ownership, connection setup, and append-only transactional migrations.
//!
//! The database lives at `<appDataDir>/library.db`; all access is Rust-side.
//! Settings per connection: foreign keys ON, WAL journaling, NORMAL
//! synchronous mode, 5 s busy timeout.

use crate::error::{AppError, ErrorKind};
use rusqlite::Connection;
use rusqlite_migration::{Migrations, M};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};

pub const CURRENT_SCHEMA_VERSION: usize = 2;
pub const INITIAL_SCHEMA_SQL: &str = include_str!("../../migrations/001_initial_schema.sql");
pub const READING_FLOW_PROGRESS_SQL: &str =
    include_str!("../../migrations/002_reading_flow_progress.sql");
pub const PRE_MIGRATION_SNAPSHOTS_KEPT: usize = 2;
const SNAPSHOT_PREFIX: &str = "pre-migration-v";
const SNAPSHOT_SUFFIX: &str = ".db";

/// The single append-only migration sequence for the application.
pub fn app_migrations() -> Migrations<'static> {
    Migrations::new(vec![
        M::up(INITIAL_SCHEMA_SQL),
        M::up(READING_FLOW_PROGRESS_SQL),
    ])
}

/// Report returned by [`migrate_with`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrationReport {
    pub previous_version: usize,
    pub current_version: usize,
    pub applied: usize,
    pub snapshot_path: Option<PathBuf>,
}

/// Rust-owned SQLite handle shared behind a mutex and used inside blocking tasks.
///
/// The connection is temporarily `None` only while an atomic restore has
/// closed it to replace the underlying database files.
pub struct Database {
    conn: Mutex<Option<Connection>>,
    /// Monotonic storage generation, bumped whenever `replace_storage` swaps
    /// the database files. In-flight jobs capture it and their writes are
    /// rejected after a backup restore so stale rows can never land in the
    /// restored Library.
    generation: AtomicU64,
}

impl Database {
    /// Open and migrate the database at `db_path`.
    pub fn open_at(db_path: &Path, backups_dir: &Path) -> Result<Self, AppError> {
        Ok(Self {
            conn: Mutex::new(Some(open_and_migrate(db_path, backups_dir)?)),
            generation: AtomicU64::new(0),
        })
    }

    /// Current storage generation.
    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::SeqCst)
    }

    /// Like [`Database::with_conn`], but rejects the write when the database
    /// storage was replaced since `generation` was captured. The generation is
    /// re-checked while holding the connection lock so a swap cannot interleave.
    pub fn with_conn_if_generation<T>(
        &self,
        generation: u64,
        f: impl FnOnce(&mut Connection) -> Result<T, AppError>,
    ) -> Result<T, AppError> {
        let mut guard: MutexGuard<'_, Option<Connection>> = self
            .conn
            .lock()
            .map_err(|_| AppError::internal("database lock poisoned"))?;
        if self.generation.load(Ordering::SeqCst) != generation {
            return Err(AppError::cancelled("操作因备份恢复已失效")
                .with_retryable(false)
                .with_action("retry"));
        }
        let conn = guard
            .as_mut()
            .ok_or_else(|| AppError::internal("database is temporarily closed for restore"))?;
        f(conn)
    }

    /// Run `f` with exclusive access to the connection.
    pub fn with_conn<T>(
        &self,
        f: impl FnOnce(&mut Connection) -> Result<T, AppError>,
    ) -> Result<T, AppError> {
        let mut guard: MutexGuard<'_, Option<Connection>> = self
            .conn
            .lock()
            .map_err(|_| AppError::internal("database lock poisoned"))?;
        let conn = guard
            .as_mut()
            .ok_or_else(|| AppError::internal("database is temporarily closed for restore"))?;
        f(conn)
    }

    /// Close the live connection, run `swap` to replace the on-disk files,
    /// then reopen and migrate the replacement database.
    ///
    /// If `swap` fails, `rollback` is invoked to restore the previous files
    /// and the old connection is reopened. If reopening/migrating the
    /// replacement fails, `rollback` is invoked, the old database is reopened,
    /// and the reopen error is returned so the current Library stays usable.
    pub fn replace_storage<T>(
        &self,
        db_path: &Path,
        backups_dir: &Path,
        swap: impl FnOnce() -> Result<T, AppError>,
        rollback: impl FnOnce() -> Result<(), AppError>,
    ) -> Result<T, AppError> {
        let mut guard: MutexGuard<'_, Option<Connection>> = self
            .conn
            .lock()
            .map_err(|_| AppError::internal("database lock poisoned"))?;
        self.generation.fetch_add(1, Ordering::SeqCst);
        let old = guard
            .take()
            .ok_or_else(|| AppError::internal("database is already closed for restore"))?;
        drop(old);

        let value = match swap() {
            Ok(value) => value,
            Err(swap_err) => {
                if let Err(rollback_err) = rollback() {
                    crate::logging::log_event(
                        log::Level::Error,
                        "database_replace_rollback_failed",
                        &[("error_kind", rollback_err.kind.as_str())],
                    );
                }
                match open_and_migrate(db_path, backups_dir) {
                    Ok(conn) => {
                        *guard = Some(conn);
                        return Err(swap_err);
                    }
                    Err(reopen_err) => {
                        crate::logging::log_event(
                            log::Level::Error,
                            "database_reopen_after_swap_failed",
                            &[("error_kind", reopen_err.kind.as_str())],
                        );
                        return Err(AppError::internal(
                            "restore replacement failed and the current database could not be reopened",
                        )
                        .with_action("restart the application"));
                    }
                }
            }
        };

        match open_and_migrate(db_path, backups_dir) {
            Ok(conn) => {
                *guard = Some(conn);
                Ok(value)
            }
            Err(reopen_err) => {
                if let Err(rollback_err) = rollback() {
                    crate::logging::log_event(
                        log::Level::Error,
                        "database_replace_rollback_failed",
                        &[("error_kind", rollback_err.kind.as_str())],
                    );
                }
                match open_and_migrate(db_path, backups_dir) {
                    Ok(conn) => {
                        *guard = Some(conn);
                        Err(reopen_err.with_action(
                            "current library was restored unchanged; verify the backup is compatible and retry",
                        ))
                    }
                    Err(old_err) => {
                        crate::logging::log_event(
                            log::Level::Error,
                            "database_old_reopen_after_rollback_failed",
                            &[("error_kind", old_err.kind.as_str())],
                        );
                        Err(AppError::internal(
                            "restore failed and the previous database could not be reopened",
                        )
                        .with_action("restart the application"))
                    }
                }
            }
        }
    }
}

/// Read the `user_version` schema version without mutating it.
pub fn read_user_version(conn: &Connection) -> Result<usize, AppError> {
    let version: i64 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .map_err(|e| AppError::from_sqlite("failed to read schema version", &e))?;
    if version < 0 {
        return Err(AppError::database("database schema version is negative"));
    }
    Ok(version as usize)
}

/// Apply required per-connection PRAGMAs.
pub fn configure_connection(conn: &Connection) -> Result<(), AppError> {
    conn.pragma_update(None, "foreign_keys", "ON")
        .map_err(|e| AppError::from_sqlite("failed to enable foreign keys", &e))?;
    conn.pragma_update(None, "journal_mode", "WAL")
        .map_err(|e| AppError::from_sqlite("failed to enable WAL journal mode", &e))?;
    conn.pragma_update(None, "synchronous", "NORMAL")
        .map_err(|e| AppError::from_sqlite("failed to set synchronous mode", &e))?;
    conn.pragma_update(None, "busy_timeout", 5_000)
        .map_err(|e| AppError::from_sqlite("failed to set busy timeout", &e))?;
    Ok(())
}

/// Open the library database, configure it, and run startup migrations.
///
/// - A fresh database is created and migrated without a snapshot.
/// - An existing older database is snapshotted with `VACUUM INTO` before
///   advancing the schema (latest two snapshots retained).
/// - A database newer than [`CURRENT_SCHEMA_VERSION`] is rejected untouched.
/// - Migration failures roll back atomically and leave the database recoverable.
pub fn open_and_migrate(db_path: &Path, backups_dir: &Path) -> Result<Connection, AppError> {
    #[cfg(debug_assertions)]
    crate::fault_injection::before_database_open(db_path)?;

    let mut conn = Connection::open(db_path)
        .map_err(|e| AppError::from_sqlite("failed to open library database", &e))?;

    // Reject a newer schema before any PRAGMA that could mutate the file.
    let found_version = read_user_version(&conn)?;
    if found_version > CURRENT_SCHEMA_VERSION {
        crate::logging::log_event(
            log::Level::Error,
            "database_too_new",
            &[
                ("database_version", &found_version.to_string()),
                ("supported_version", &CURRENT_SCHEMA_VERSION.to_string()),
            ],
        );
        return Err(AppError::migration(format!(
            "database schema version {found_version} is newer than supported version {CURRENT_SCHEMA_VERSION}; refusing to open"
        ))
        .with_action("upgrade the application"));
    }

    configure_connection(&conn)?;

    let migrations = app_migrations();
    let mut snapshot_clock =
        || crate::clock::format_snapshot_timestamp(time::OffsetDateTime::now_utc());
    migrate_with(
        &mut conn,
        &migrations,
        CURRENT_SCHEMA_VERSION,
        backups_dir,
        &mut snapshot_clock,
    )?;
    Ok(conn)
}

/// Run an arbitrary migration sequence with an injectable clock.
///
/// This is the seam used by app startup and migration-safety tests. It is not
/// exposed to the webview.
pub fn migrate_with(
    conn: &mut Connection,
    migrations: &Migrations<'_>,
    latest_version: usize,
    backups_dir: &Path,
    snapshot_clock: &mut dyn FnMut() -> String,
) -> Result<MigrationReport, AppError> {
    let current_version = read_user_version(conn)?;

    if current_version > latest_version {
        crate::logging::log_event(
            log::Level::Error,
            "database_too_new",
            &[
                ("database_version", &current_version.to_string()),
                ("supported_version", &latest_version.to_string()),
            ],
        );
        return Err(AppError::migration(format!(
            "database schema version {current_version} is newer than supported version {latest_version}; refusing to open"
        ))
        .with_action("upgrade the application"));
    }

    if current_version == latest_version {
        return Ok(MigrationReport {
            previous_version: current_version,
            current_version,
            applied: 0,
            snapshot_path: None,
        });
    }

    let snapshot_path = if current_version > 0 {
        let timestamp = snapshot_clock();
        let path = write_pre_migration_snapshot(conn, backups_dir, current_version, &timestamp)?;
        crate::logging::log_event(
            log::Level::Info,
            "pre_migration_snapshot_created",
            &[
                ("database_version", &current_version.to_string()),
                ("target_version", &latest_version.to_string()),
            ],
        );
        Some(path)
    } else {
        None
    };

    migrations.to_latest(conn).map_err(map_migration_error)?;

    let after = read_user_version(conn)?;
    if after != latest_version {
        return Err(AppError::migration(format!(
            "database migration ended at schema version {after}, expected {latest_version}"
        )));
    }

    crate::logging::log_event(
        log::Level::Info,
        "database_migrated",
        &[
            ("from_version", &current_version.to_string()),
            ("to_version", &after.to_string()),
        ],
    );

    Ok(MigrationReport {
        previous_version: current_version,
        current_version: after,
        applied: after - current_version,
        snapshot_path,
    })
}

fn map_migration_error(err: rusqlite_migration::Error) -> AppError {
    let detail = match err {
        rusqlite_migration::Error::RusqliteError { err, .. } => match err {
            rusqlite::Error::SqliteFailure(code, _) => {
                format!("SQLite error code {}", code.code as i32)
            }
            other => AppError::from_sqlite("migration statement failed", &other).message,
        },
        rusqlite_migration::Error::MigrationDefinition(def) => def.to_string(),
        rusqlite_migration::Error::InvalidUserVersion => "invalid user_version value".to_string(),
        other => other.to_string(),
    };
    AppError::migration(format!(
        "database migration failed; changes were rolled back: {detail}"
    ))
    .with_action("retry or restore the pre-migration snapshot")
}

fn write_pre_migration_snapshot(
    conn: &Connection,
    backups_dir: &Path,
    from_version: usize,
    timestamp: &str,
) -> Result<PathBuf, AppError> {
    if timestamp.is_empty()
        || timestamp
            .chars()
            .any(|c| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | 'T' | 'Z')))
    {
        return Err(AppError::internal("invalid snapshot timestamp"));
    }

    std::fs::create_dir_all(backups_dir)
        .map_err(|e| AppError::from_io("failed to create backups directory", &e))?;

    let file_name = format!("{SNAPSHOT_PREFIX}{from_version}-{timestamp}{SNAPSHOT_SUFFIX}");
    let final_path = backups_dir.join(file_name);
    let temp_path = backups_dir.join(format!(
        ".{SNAPSHOT_PREFIX}{from_version}-{timestamp}.tmp-{}.db",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&temp_path);

    let result = (|| -> Result<(), AppError> {
        #[cfg(debug_assertions)]
        crate::fault_injection::before_snapshot_write(&temp_path)?;

        let escaped = temp_path.to_string_lossy().replace('\'', "''");
        conn.execute_batch(&format!("VACUUM INTO '{escaped}'"))
            .map_err(|e| snapshot_write_error(&e))?;

        std::fs::rename(&temp_path, &final_path)
            .map_err(|e| AppError::from_io("failed to finalize pre-migration snapshot", &e))?;
        Ok(())
    })();

    if let Err(err) = result {
        let _ = std::fs::remove_file(&temp_path);
        return Err(err);
    }

    prune_pre_migration_snapshots(backups_dir);
    Ok(final_path)
}

fn snapshot_write_error(err: &rusqlite::Error) -> AppError {
    let detail = match err {
        rusqlite::Error::SqliteFailure(code, _) => {
            format!("SQLite error code {}", code.code as i32)
        }
        _ => "snapshot write failed".to_string(),
    };
    AppError::new(
        ErrorKind::Io,
        format!("failed to write pre-migration snapshot: {detail}"),
    )
    .with_retryable(false)
    .with_action("check disk space and folder permissions, then retry")
}

fn prune_pre_migration_snapshots(backups_dir: &Path) {
    let Ok(entries) = std::fs::read_dir(backups_dir) else {
        return;
    };
    let mut snapshots: Vec<(String, PathBuf)> = entries
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| path.is_file())
        .filter_map(|path| {
            let name = path.file_name()?.to_string_lossy().into_owned();
            let rest = name.strip_prefix(SNAPSHOT_PREFIX)?;
            if !rest.ends_with(SNAPSHOT_SUFFIX) {
                return None;
            }
            let digits_len = rest
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(rest.len());
            if digits_len == 0 {
                return None;
            }
            let timestamp = rest[digits_len..]
                .trim_start_matches('-')
                .trim_end_matches(SNAPSHOT_SUFFIX)
                .to_string();
            Some((timestamp, path))
        })
        .collect();

    snapshots.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    if snapshots.len() <= PRE_MIGRATION_SNAPSHOTS_KEPT {
        return;
    }
    let remove_count = snapshots.len() - PRE_MIGRATION_SNAPSHOTS_KEPT;
    for (_, path) in snapshots.into_iter().take(remove_count) {
        if std::fs::remove_file(&path).is_err() {
            log::warn!(target: "prpa", "failed to prune old pre-migration snapshot");
        }
    }
}
