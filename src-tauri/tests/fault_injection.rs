#![cfg(debug_assertions)]

use paper_reading_assistant_lib::db;
use paper_reading_assistant_lib::error::ErrorKind;
use paper_reading_assistant_lib::fault_injection::{self, FaultKind};
use rusqlite::Connection;
use rusqlite_migration::{Migrations, M};
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

static TEST_LOCK: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    let guard = TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    fault_injection::clear();
    guard
}

fn v1() -> Migrations<'static> {
    Migrations::new(vec![M::up(
        "CREATE TABLE notes (id TEXT PRIMARY KEY); INSERT INTO notes VALUES ('kept');",
    )])
}

fn v2() -> Migrations<'static> {
    Migrations::new(vec![
        M::up("CREATE TABLE notes (id TEXT PRIMARY KEY); INSERT INTO notes VALUES ('kept');"),
        M::up("CREATE TABLE extra (id TEXT PRIMARY KEY);"),
    ])
}

fn user_version(conn: &Connection) -> usize {
    let version: i64 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap();
    version as usize
}

fn entries(dir: &Path) -> Vec<String> {
    if !dir.exists() {
        return Vec::new();
    }
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn setup_v1(temp: &tempfile::TempDir) -> (Connection, std::path::PathBuf) {
    let db_path = temp.path().join("library.db");
    let backups = temp.path().join("backups");
    let mut conn = Connection::open(&db_path).unwrap();
    db::configure_connection(&conn).unwrap();
    let mut clock = || "20261219T000000000Z".to_string();
    db::migrate_with(&mut conn, &v1(), 1, &backups, &mut clock).unwrap();
    (conn, backups)
}

#[test]
fn dev_snapshot_faults_block_migration_and_clean_up_partial_writes() {
    let _guard = lock();

    let cases = [
        (FaultKind::DiskFull, ErrorKind::Io, Some(false), "disk full"),
        (
            FaultKind::PermissionDenied,
            ErrorKind::Permission,
            Some(false),
            "permission denied",
        ),
        (
            FaultKind::WriteInterrupted,
            ErrorKind::Io,
            Some(true),
            "write interrupted",
        ),
    ];

    for (fault, expected_kind, expected_retryable, message_fragment) in cases {
        let temp = tempfile::tempdir().unwrap();
        let (mut conn, backups) = setup_v1(&temp);

        fault_injection::arm(fault);
        assert_eq!(fault_injection::armed(), Some(fault));
        let mut clock = || "20261219T000010000Z".to_string();
        let err = db::migrate_with(&mut conn, &v2(), 2, &backups, &mut clock).unwrap_err();
        assert_eq!(err.kind, expected_kind);
        assert_eq!(err.retryable, expected_retryable);
        assert!(err.message.contains(message_fragment), "{}", err.message);
        assert_eq!(fault_injection::armed(), None, "fault hook is one-shot");

        // No half migration, no snapshot, no partial temp file left behind.
        assert_eq!(user_version(&conn), 1);
        assert!(
            entries(&backups).is_empty(),
            "backups: {:?}",
            entries(&backups)
        );

        // The consumed fault allows a clean retry.
        let mut clock = || "20261219T000020000Z".to_string();
        let report = db::migrate_with(&mut conn, &v2(), 2, &backups, &mut clock).unwrap();
        assert_eq!(report.previous_version, 1);
        assert_eq!(report.current_version, 2);
        assert_eq!(user_version(&conn), 2);
        assert!(report.snapshot_path.is_some());
    }
}

#[test]
fn dev_corrupt_database_fault_is_rejected_without_overwriting() {
    let _guard = lock();
    let temp = tempfile::tempdir().unwrap();
    let db_path = temp.path().join("library.db");
    let backups = temp.path().join("backups");

    fault_injection::arm(FaultKind::CorruptDatabase);
    let err = db::open_and_migrate(&db_path, &backups).unwrap_err();
    assert_eq!(err.kind, ErrorKind::Database);
    assert_eq!(fault_injection::armed(), None);
    let bytes = std::fs::read(&db_path).unwrap();
    assert!(!bytes.is_empty());
    assert!(entries(&backups).is_empty());
    // The corrupt file is left untouched on failure.
    assert_eq!(std::fs::read(&db_path).unwrap(), bytes);

    // Explicit clear + fresh path recovers.
    fault_injection::clear();
    let fresh = temp.path().join("fresh.db");
    let conn = db::open_and_migrate(&fresh, &backups).unwrap();
    assert_eq!(user_version(&conn), 1);
}
