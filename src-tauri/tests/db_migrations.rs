use paper_reading_assistant_lib::db::{self, MigrationReport};
use paper_reading_assistant_lib::error::ErrorKind;
use rusqlite::{Connection, OptionalExtension};
use rusqlite_migration::{Migrations, M};
use std::path::Path;
use tempfile::TempDir;

fn user_version(conn: &Connection) -> usize {
    let version: i64 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap();
    version as usize
}

fn snapshot_files(backups: &Path) -> Vec<String> {
    if !backups.exists() {
        return Vec::new();
    }
    let mut names: Vec<String> = std::fs::read_dir(backups)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn custom_v1() -> Migrations<'static> {
    Migrations::new(vec![M::up(
        "CREATE TABLE notes (id TEXT PRIMARY KEY); INSERT INTO notes VALUES ('kept');",
    )])
}

fn custom_v2() -> Migrations<'static> {
    Migrations::new(vec![
        M::up("CREATE TABLE notes (id TEXT PRIMARY KEY); INSERT INTO notes VALUES ('kept');"),
        M::up("CREATE TABLE extra (id TEXT PRIMARY KEY); INSERT INTO extra VALUES ('added');"),
    ])
}

fn custom_v3() -> Migrations<'static> {
    Migrations::new(vec![
        M::up("CREATE TABLE notes (id TEXT PRIMARY KEY); INSERT INTO notes VALUES ('kept');"),
        M::up("CREATE TABLE extra (id TEXT PRIMARY KEY); INSERT INTO extra VALUES ('added');"),
        M::up("CREATE TABLE more (id TEXT PRIMARY KEY);"),
    ])
}

fn custom_v4() -> Migrations<'static> {
    Migrations::new(vec![
        M::up("CREATE TABLE notes (id TEXT PRIMARY KEY); INSERT INTO notes VALUES ('kept');"),
        M::up("CREATE TABLE extra (id TEXT PRIMARY KEY); INSERT INTO extra VALUES ('added');"),
        M::up("CREATE TABLE more (id TEXT PRIMARY KEY);"),
        M::up("CREATE TABLE last_step (id TEXT PRIMARY KEY);"),
    ])
}

#[test]
fn app_migrations_are_append_only_numbered_sql_and_validate() {
    db::app_migrations().validate().unwrap();

    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("migrations");
    let mut files: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    files.sort();
    assert_eq!(
        files,
        vec![
            "001_initial_schema.sql",
            "002_reading_flow_progress.sql"
        ]
    );

    for file in &files {
        assert!(
            file.as_bytes()[0].is_ascii_digit() && file.ends_with(".sql"),
            "numbered SQL migration expected: {file}"
        );
        let sql = std::fs::read_to_string(dir.join(file)).unwrap();
        let upper = sql.to_ascii_uppercase();
        assert!(
            !upper.contains("PRAGMA USER_VERSION"),
            "migrations must not manage user_version directly"
        );
    }
    assert_eq!(db::CURRENT_SCHEMA_VERSION, files.len());
}

#[test]
fn fresh_database_migrates_to_latest_without_snapshot_and_sets_pragmas() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("library.db");
    let backups = dir.path().join("backups");

    let conn = db::open_and_migrate(&db_path, &backups).unwrap();
    assert_eq!(user_version(&conn), db::CURRENT_SCHEMA_VERSION);
    assert_eq!(db::CURRENT_SCHEMA_VERSION, 2);
    assert!(snapshot_files(&backups).is_empty());

    let foreign_keys: i64 = conn
        .query_row("PRAGMA foreign_keys", [], |row| row.get(0))
        .unwrap();
    assert_eq!(foreign_keys, 1);
    let journal_mode: String = conn
        .query_row("PRAGMA journal_mode", [], |row| row.get(0))
        .unwrap();
    assert_eq!(journal_mode.to_ascii_lowercase(), "wal");
    let synchronous: i64 = conn
        .query_row("PRAGMA synchronous", [], |row| row.get(0))
        .unwrap();
    assert_eq!(synchronous, 1, "NORMAL synchronous mode");
    let busy_timeout: i64 = conn
        .query_row("PRAGMA busy_timeout", [], |row| row.get(0))
        .unwrap();
    assert_eq!(busy_timeout, 5000);

    // Reopening an up-to-date database is idempotent and creates no snapshot.
    drop(conn);
    let conn = db::open_and_migrate(&db_path, &backups).unwrap();
    assert_eq!(user_version(&conn), 2);
    assert!(snapshot_files(&backups).is_empty());
}

#[test]
fn migration_002_preserves_original_progress_and_adds_reading_flow_columns() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("library.db");
    let backups = dir.path().join("backups");
    {
        let mut conn = Connection::open(&db_path).unwrap();
        let v1 = Migrations::new(vec![M::up(db::INITIAL_SCHEMA_SQL)]);
        let mut clock = || "20261219T000000000Z".to_string();
        db::migrate_with(&mut conn, &v1, 1, &backups, &mut clock).unwrap();
        db::configure_connection(&conn).unwrap();
        conn.execute(
            "INSERT INTO papers (id, title, authors_json, tags_json, created_at, updated_at)
             VALUES ('0193b1a0-0000-7000-8000-000000000001', 'Paper', '[]', '[]', '2026-12-19T00:00:00.000Z', '2026-12-19T00:00:00.000Z')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO reading_progress
               (paper_id, page_index, page_offset, view_mode, zoom, last_opened_at, updated_at)
             VALUES ('0193b1a0-0000-7000-8000-000000000001', 4, 0.375, 'translated', 1.5,
                     '2026-12-19T00:00:00.000Z', '2026-12-19T00:00:00.000Z')",
            [],
        )
        .unwrap();
        // A v1 database has no Reading Flow columns yet.
        let columns: Vec<String> = conn
            .prepare("PRAGMA table_info(reading_progress)")
            .unwrap()
            .query_map([], |row| row.get::<_, String>(1))
            .unwrap()
            .map(|row| row.unwrap())
            .collect();
        assert!(!columns.iter().any(|name| name == "reading_flow_block_id"));
    }

    let conn = db::open_and_migrate(&db_path, &backups).unwrap();
    assert_eq!(user_version(&conn), 2);
    let snapshots = snapshot_files(&backups);
    assert_eq!(snapshots.len(), 1);
    assert!(snapshots[0].starts_with("pre-migration-v1-"));
    assert!(snapshots[0].ends_with(".db"));

    let row = conn
        .query_row(
            "SELECT page_index, page_offset, view_mode, zoom,
                    reading_font_scale, reading_flow_block_id, reading_flow_block_offset
             FROM reading_progress WHERE paper_id = '0193b1a0-0000-7000-8000-000000000001'",
            [],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, f64>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, Option<f64>>(3)?,
                    row.get::<_, Option<f64>>(4)?,
                    row.get::<_, Option<String>>(5)?,
                    row.get::<_, Option<f64>>(6)?,
                ))
            },
        )
        .unwrap();
    assert_eq!(row.0, 4);
    assert_eq!(row.1, 0.375);
    assert_eq!(row.2, "translated");
    assert_eq!(row.3, Some(1.5));
    assert_eq!(row.4, None);
    assert_eq!(row.5, None);
    assert_eq!(row.6, None);

    // The pre-migration snapshot keeps the original v1 schema/data.
    let snapshot = Connection::open(backups.join(&snapshots[0])).unwrap();
    assert_eq!(user_version(&snapshot), 1);
    let snapshot_columns: Vec<String> = snapshot
        .prepare("PRAGMA table_info(reading_progress)")
        .unwrap()
        .query_map([], |row| row.get::<_, String>(1))
        .unwrap()
        .map(|row| row.unwrap())
        .collect();
    assert!(!snapshot_columns.iter().any(|name| name == "reading_flow_block_id"));
}

#[test]
fn database_with_higher_schema_version_is_rejected_without_changes() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("library.db");
    let backups = dir.path().join("backups");
    {
        let conn = db::open_and_migrate(&db_path, &backups).unwrap();
        conn.execute(
            "INSERT INTO settings (key, value_json, updated_at) VALUES ('k', '1', '2026')",
            [],
        )
        .unwrap();
        conn.pragma_update(None, "user_version", 999).unwrap();
    }

    for result in [
        db::open_and_migrate(&db_path, &backups).err(),
        db::Database::open_at(&db_path, &backups).err(),
    ] {
        let err = result.expect("higher schema version must be rejected");
        assert_eq!(err.kind, ErrorKind::Migration);
        assert!(err.message.contains("999"), "message: {}", err.message);
        assert!(
            err.message.to_lowercase().contains("newer"),
            "message: {}",
            err.message
        );
    }

    let conn = Connection::open(&db_path).unwrap();
    assert_eq!(user_version(&conn), 999);
    assert_eq!(
        conn.query_row("SELECT value_json FROM settings WHERE key='k'", [], |r| {
            r.get::<_, String>(0)
        })
        .unwrap(),
        "1"
    );
    assert!(snapshot_files(&backups).is_empty());
}

#[test]
fn higher_schema_version_is_rejected_before_wal_conversion_modifies_file() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("library.db");
    let backups = dir.path().join("backups");
    {
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch(
            "CREATE TABLE future_data (id TEXT PRIMARY KEY); INSERT INTO future_data VALUES ('keep');",
        )
        .unwrap();
        conn.pragma_update(None, "user_version", 42).unwrap();
    }
    let before = std::fs::read(&db_path).unwrap();

    let err = db::open_and_migrate(&db_path, &backups).unwrap_err();
    assert_eq!(err.kind, ErrorKind::Migration);
    assert!(err.message.contains("42"));
    assert_eq!(
        std::fs::read(&db_path).unwrap(),
        before,
        "database must stay byte-identical"
    );
    assert!(!dir.path().join("library.db-wal").exists());
    assert!(!dir.path().join("library.db-shm").exists());
    assert!(snapshot_files(&backups).is_empty());

    let conn = Connection::open(&db_path).unwrap();
    let kept: String = conn
        .query_row("SELECT id FROM future_data", [], |r| r.get(0))
        .unwrap();
    assert_eq!(kept, "keep");
}

#[test]
fn forward_migration_snapshots_existing_database_with_vacuum_into_and_keeps_schema() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("library.db");
    let backups = dir.path().join("backups");
    let mut conn = Connection::open(&db_path).unwrap();
    db::configure_connection(&conn).unwrap();
    let mut first_clock = || "20261219T000000000Z".to_string();
    db::migrate_with(&mut conn, &custom_v1(), 1, &backups, &mut first_clock).unwrap();
    assert_eq!(snapshot_files(&backups), Vec::<String>::new());

    let mut clock = || "20261219T010203004Z".to_string();
    let report = db::migrate_with(&mut conn, &custom_v2(), 2, &backups, &mut clock).unwrap();
    assert_eq!(
        report,
        MigrationReport {
            previous_version: 1,
            current_version: 2,
            applied: 1,
            snapshot_path: Some(backups.join("pre-migration-v1-20261219T010203004Z.db")),
        }
    );
    assert_eq!(user_version(&conn), 2);
    assert_eq!(
        snapshot_files(&backups),
        vec!["pre-migration-v1-20261219T010203004Z.db"]
    );

    let snapshot_path = report.snapshot_path.unwrap();
    let snapshot = Connection::open(snapshot_path).unwrap();
    assert_eq!(user_version(&snapshot), 1);
    let kept: Option<String> = snapshot
        .query_row("SELECT id FROM notes WHERE id='kept'", [], |r| r.get(0))
        .optional()
        .unwrap();
    assert_eq!(kept.as_deref(), Some("kept"));
    // The old schema snapshot must not contain the new table.
    assert!(snapshot
        .query_row(
            "SELECT name FROM sqlite_master WHERE type='table' AND name='extra'",
            [],
            |r| r.get::<_, String>(0)
        )
        .optional()
        .unwrap()
        .is_none());
    // New schema has the migrated data.
    let added: String = conn
        .query_row("SELECT id FROM extra", [], |r| r.get(0))
        .unwrap();
    assert_eq!(added, "added");
}

#[test]
fn pre_migration_snapshots_keep_only_latest_two_vacuum_files() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("library.db");
    let backups = dir.path().join("backups");
    let mut conn = Connection::open(&db_path).unwrap();
    db::configure_connection(&conn).unwrap();

    let mut clock = || "20261219T000000000Z".to_string();
    let report = db::migrate_with(&mut conn, &custom_v1(), 1, &backups, &mut clock).unwrap();
    assert_eq!(report.snapshot_path, None);
    assert!(snapshot_files(&backups).is_empty());

    // Unrelated file in backups dir must not be pruned.
    std::fs::create_dir_all(&backups).unwrap();
    std::fs::write(backups.join("user-backup.zip"), b"keep me").unwrap();

    let mut clock = || "20261219T000001000Z".to_string();
    db::migrate_with(&mut conn, &custom_v2(), 2, &backups, &mut clock).unwrap();
    assert_eq!(
        snapshot_files(&backups),
        vec!["pre-migration-v1-20261219T000001000Z.db", "user-backup.zip"]
    );

    let mut clock = || "20261219T000002000Z".to_string();
    db::migrate_with(&mut conn, &custom_v3(), 3, &backups, &mut clock).unwrap();
    assert_eq!(
        snapshot_files(&backups),
        vec![
            "pre-migration-v1-20261219T000001000Z.db",
            "pre-migration-v2-20261219T000002000Z.db",
            "user-backup.zip"
        ]
    );

    let mut clock = || "20261219T000003000Z".to_string();
    db::migrate_with(&mut conn, &custom_v4(), 4, &backups, &mut clock).unwrap();
    assert_eq!(
        snapshot_files(&backups),
        vec![
            "pre-migration-v2-20261219T000002000Z.db",
            "pre-migration-v3-20261219T000003000Z.db",
            "user-backup.zip"
        ]
    );
    assert_eq!(user_version(&conn), 4);
}

#[test]
fn failed_migration_rolls_back_keeps_snapshot_and_is_retryable() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("library.db");
    let backups = dir.path().join("backups");
    let mut conn = Connection::open(&db_path).unwrap();
    db::configure_connection(&conn).unwrap();

    let mut clock = || "20261219T000000000Z".to_string();
    db::migrate_with(&mut conn, &custom_v1(), 1, &backups, &mut clock).unwrap();

    let broken = Migrations::new(vec![
        M::up("CREATE TABLE notes (id TEXT PRIMARY KEY); INSERT INTO notes VALUES ('kept');"),
        M::up("CREATE TABLE half (id TEXT PRIMARY KEY); INSERT INTO half VALUES ('x'); THIS IS NOT SQL;"),
    ]);
    let mut clock = || "20261219T000010000Z".to_string();
    let err = db::migrate_with(&mut conn, &broken, 2, &backups, &mut clock).unwrap_err();
    assert_eq!(err.kind, ErrorKind::Migration);
    assert!(
        !err.message.contains("INSERT INTO half"),
        "error should not dump full SQL: {}",
        err.message
    );

    // Transaction rolled back: version and schema remain untouched, data intact.
    assert_eq!(user_version(&conn), 1);
    let half_exists: Option<String> = conn
        .query_row(
            "SELECT name FROM sqlite_master WHERE type='table' AND name='half'",
            [],
            |r| r.get(0),
        )
        .optional()
        .unwrap();
    assert!(half_exists.is_none());
    let kept: String = conn
        .query_row("SELECT id FROM notes", [], |r| r.get(0))
        .unwrap();
    assert_eq!(kept, "kept");
    assert_eq!(
        snapshot_files(&backups),
        vec!["pre-migration-v1-20261219T000010000Z.db"]
    );

    // A valid retry succeeds from the intact v1 database.
    let mut clock = || "20261219T000020000Z".to_string();
    let report = db::migrate_with(&mut conn, &custom_v2(), 2, &backups, &mut clock).unwrap();
    assert_eq!(report.previous_version, 1);
    assert_eq!(report.current_version, 2);
    assert_eq!(user_version(&conn), 2);
}

#[test]
fn corrupt_database_file_is_reported_as_database_error() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("library.db");
    let backups = dir.path().join("backups");
    std::fs::write(&db_path, b"this is not a sqlite database").unwrap();

    let err = db::open_and_migrate(&db_path, &backups).unwrap_err();
    assert_eq!(err.kind, ErrorKind::Database);
    assert!(
        !err.message.contains("this is not"),
        "message: {}",
        err.message
    );
    assert_eq!(
        std::fs::read(&db_path).unwrap(),
        b"this is not a sqlite database"
    );
    assert!(snapshot_files(&backups).is_empty());
}

#[test]
fn database_wrapper_runs_queries_and_is_usable_from_temp_dir() {
    let dir: TempDir = tempfile::tempdir().unwrap();
    let database =
        db::Database::open_at(&dir.path().join("library.db"), &dir.path().join("backups")).unwrap();
    let version = database.with_conn(|conn| Ok(user_version(conn))).unwrap();
    assert_eq!(version, 2);
}
