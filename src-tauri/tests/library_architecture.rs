use paper_reading_assistant_lib::commands::library::load_library;
use paper_reading_assistant_lib::db::{self, Database};
use paper_reading_assistant_lib::jobs::{
    emit_progress, JobProgress, JobProgressChannel, JobRegistry,
};
use paper_reading_assistant_lib::library::{self, LibraryState};
use paper_reading_assistant_lib::platform::paths::AppPaths;
use paper_reading_assistant_lib::state::AppState;
use rusqlite::params;
use std::sync::Arc;
use tauri::ipc::{Channel, InvokeResponseBody};

const TS: &str = "2026-12-19T00:00:00.000Z";

fn temp_state() -> (tempfile::TempDir, AppState) {
    let dir = tempfile::tempdir().unwrap();
    let paths = AppPaths::from_roots(
        dir.path().join("data"),
        dir.path().join("cache"),
        dir.path().join("logs"),
    );
    let state = AppState::initialize(paths).unwrap();
    (dir, state)
}

#[test]
fn app_state_initializes_directories_database_and_empty_library() {
    let (_dir, state) = temp_state();
    assert!(state.paths.data_dir.exists());
    assert!(state.paths.backups_dir().exists());
    assert!(state.paths.pdfs_dir().exists());
    assert!(state.paths.text_cache_dir().exists());
    assert!(state.paths.thumbs_cache_dir().exists());
    assert!(state.paths.db_path().exists());
    let papers = state
        .db
        .with_conn(|conn| library::list_papers(conn))
        .unwrap();
    assert!(papers.is_empty());
}

#[test]
fn empty_library_state_serializes_camel_case() {
    let state_dto = LibraryState { papers: vec![] };
    assert_eq!(
        serde_json::to_value(&state_dto).unwrap(),
        serde_json::json!({ "papers": [] })
    );
}

#[tokio::test]
async fn load_library_reads_empty_state_through_blocking_boundary() {
    let (_dir, state) = temp_state();
    let result = load_library(Arc::clone(&state.db)).await.unwrap();
    assert_eq!(
        serde_json::to_value(&result).unwrap(),
        serde_json::json!({ "papers": [] })
    );
}

#[test]
fn library_query_returns_summaries_sorted_by_recent_activity() {
    let (_dir, state) = temp_state();
    state
        .db
        .with_conn(|conn| {
            conn.execute(
                "INSERT INTO papers (id, title, authors_json, year, venue, doi, arxiv, target_language, tags_json, created_at, updated_at)
                 VALUES ('p-old', 'Old Paper', '[\"Ada Lovelace\"]', 1843, 'Journal', '10.1/x', 'arXiv:1', 'zh-CN', '[\"ml\"]', ?1, ?1)",
                params![TS],
            )?;
            conn.execute(
                "INSERT INTO paper_files (id, paper_id, sha256, relative_path, original_filename, byte_size, page_count, imported_at, updated_at)
                 VALUES ('f-old', 'p-old', 'hash-old', 'library/pdfs/p-old.pdf', 'old.pdf', 100, 12, '2026-12-18T00:00:00.000Z', ?1)",
                params![TS],
            )?;
            conn.execute(
                "INSERT INTO papers (id, title, authors_json, year, tags_json, created_at, updated_at)
                 VALUES ('p-new', 'New Paper', '[]', 2026, '[]', ?1, ?1)",
                params![TS],
            )?;
            conn.execute(
                "INSERT INTO paper_files (id, paper_id, sha256, relative_path, original_filename, byte_size, page_count, imported_at, updated_at)
                 VALUES ('f-new', 'p-new', 'hash-new', 'library/pdfs/p-new.pdf', 'new.pdf', 200, NULL, '2026-12-19T00:00:00.000Z', ?1)",
                params![TS],
            )?;
            conn.execute(
                "INSERT INTO reading_progress (paper_id, page_index, page_offset, view_mode, zoom, last_opened_at, updated_at)
                 VALUES ('p-old', 3, 0.25, 'translated', 1.5, '2026-12-19T01:00:00.000Z', ?1)",
                params![TS],
            )?;
            Ok(())
        })
        .unwrap();

    let papers = state
        .db
        .with_conn(|conn| library::list_papers(conn))
        .unwrap();
    assert_eq!(papers.len(), 2);
    assert_eq!(papers[0].id, "p-old", "recently opened paper sorts first");
    assert_eq!(papers[1].id, "p-new");
    assert_eq!(papers[0].authors, vec!["Ada Lovelace"]);
    assert_eq!(papers[0].year, Some(1843));
    assert_eq!(papers[0].target_language.as_deref(), Some("zh-CN"));
    assert_eq!(papers[0].tags, vec!["ml"]);
    assert_eq!(papers[0].page_count, Some(12));
    assert_eq!(
        papers[0].last_opened_at.as_deref(),
        Some("2026-12-19T01:00:00.000Z")
    );

    let serialized = serde_json::to_value(&papers[0]).unwrap();
    let object = serialized.as_object().unwrap();
    for key in [
        "id",
        "title",
        "authors",
        "year",
        "venue",
        "doi",
        "arxiv",
        "targetLanguage",
        "tags",
        "createdAt",
        "updatedAt",
        "importedAt",
        "pageCount",
        "lastOpenedAt",
    ] {
        assert!(object.contains_key(key), "missing camelCase field {key}");
    }
}

#[test]
fn job_registry_generates_uuid_v7_and_cancels_tokens() {
    let registry = JobRegistry::new();
    assert_eq!(registry.active_count(), 0);
    let job = registry.register();
    assert!(paper_reading_assistant_lib::ids::is_uuid_v7(&job.job_id));
    assert!(!job.token.is_cancelled());
    assert_eq!(registry.active_count(), 1);

    let other = registry.register();
    assert_ne!(job.job_id, other.job_id);
    assert_eq!(registry.active_count(), 2);

    assert!(registry.cancel(&job.job_id));
    assert!(job.token.is_cancelled());
    assert!(!other.token.is_cancelled());
    assert!(!registry.cancel("0193b1a0-0000-7000-8000-000000000000"));
    assert!(registry.finish(&job.job_id));
    assert!(registry.finish(&other.job_id));
    assert_eq!(registry.active_count(), 0);
    assert!(!registry.finish(&job.job_id));
}

#[test]
fn progress_channel_streams_camel_case_dtos() {
    let received = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let sink = Arc::clone(&received);
    let channel: JobProgressChannel = Channel::new(move |body: InvokeResponseBody| {
        if let InvokeResponseBody::Json(json) = body {
            sink.lock().unwrap().push(json);
        }
        Ok(())
    });
    emit_progress(
        &channel,
        JobProgress {
            job_id: "job-1".into(),
            stage: "translating".into(),
            completed: 2,
            total: 10,
        },
    )
    .unwrap();
    let payloads = received.lock().unwrap().clone();
    assert_eq!(payloads.len(), 1);
    let parsed: serde_json::Value = serde_json::from_str(&payloads[0]).unwrap();
    assert_eq!(
        parsed,
        serde_json::json!({
            "jobId": "job-1",
            "stage": "translating",
            "completed": 2,
            "total": 10
        })
    );
}

#[test]
fn database_and_state_are_send_sync_for_tauri() {
    fn assert_send_sync<T: Send + Sync + 'static>() {}
    assert_send_sync::<Database>();
    assert_send_sync::<AppState>();
    assert_send_sync::<JobRegistry>();
    let _ = db::CURRENT_SCHEMA_VERSION;
}
