//! Consolidated failure-scenario safety checks (ticket 18 / §9.3 / AC-PRIV-05).
//!
//! These tests are release-safe and use isolated temporary directories plus an
//! in-memory secret store. They cover failure modes whose primary contract is
//! exercised elsewhere at the module seam (for example corrupt/encrypted PDFs,
//! 401/429/quota, backup validation, migration failure) and fill the real
//! filesystem scenarios that need explicit verification against the final
//! acceptance requirements: disk write failure during import and Obsidian
//! vault/folder disappearance.

use lopdf::{dictionary, Document, Object};
use paper_reading_assistant_lib::db::Database;
use paper_reading_assistant_lib::error::ErrorKind;
use paper_reading_assistant_lib::library::{
    self, ImportOutcome, ImportPaperRequest, ImportPreparation, PaperMetadata,
};
use paper_reading_assistant_lib::obsidian::settings::ObsidianSettingsInput;
use paper_reading_assistant_lib::obsidian::sync::{NoteSyncState, ObsidianService};
use paper_reading_assistant_lib::platform::paths::AppPaths;
use paper_reading_assistant_lib::platform::secrets::MemorySecretStore;
use paper_reading_assistant_lib::providers::registry::ProviderRegistry;
use paper_reading_assistant_lib::state::AppState;
use rusqlite::params;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::sync::Arc;

const TS: &str = "2026-12-19T00:00:00.000Z";

fn temp_state() -> (tempfile::TempDir, AppState) {
    let dir = tempfile::tempdir().unwrap();
    let paths = AppPaths::from_roots(
        dir.path().join("data"),
        dir.path().join("cache"),
        dir.path().join("logs"),
    );
    let secrets = Arc::new(MemorySecretStore::new());
    let state =
        AppState::initialize_with(paths, secrets, Arc::new(ProviderRegistry::new())).unwrap();
    (dir, state)
}

fn write_pdf(path: &std::path::Path) {
    let mut doc = Document::with_version("1.7");
    let pages_id = doc.new_object_id();
    let page_id = doc.add_object(dictionary! {
        "Type" => "Page",
        "Parent" => pages_id,
        "MediaBox" => vec![0.into(), 0.0f64.into(), 612.into(), 792.into()],
    });
    doc.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => vec![page_id.into()],
            "Count" => 1,
        }),
    );
    let catalog_id = doc.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id,
    });
    doc.trailer.set("Root", catalog_id);
    let info_id = doc.add_object(dictionary! {
        "Title" => Object::string_literal("Disk Failure Paper"),
        "Author" => Object::string_literal("Ada Lovelace"),
    });
    doc.trailer.set("Info", info_id);
    doc.save(path).unwrap();
}

fn metadata(title: &str) -> PaperMetadata {
    PaperMetadata {
        title: title.to_string(),
        authors: vec!["Ada Lovelace".into()],
        year: Some(2026),
        venue: None,
        doi: None,
        arxiv: None,
    }
}

fn table_count(db: &Database, table: &str) -> i64 {
    db.with_conn(|conn| {
        let count = conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))?;
        Ok(count)
    })
    .unwrap()
}

fn pdf_dir_entries(state: &AppState) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(state.paths.pdfs_dir())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn disk_write_failure_during_import_leaves_no_partial_rows_or_files_and_is_retryable() {
    let (dir, state) = temp_state();
    let source = dir.path().join("disk-failure.pdf");
    write_pdf(&source);
    let source_bytes = fs::read(&source).unwrap();
    let draft = match library::prepare_import(&state.db, &state.paths, &source).unwrap() {
        ImportPreparation::Draft { draft } => draft,
        ImportPreparation::Duplicate { .. } => panic!("expected fresh draft"),
    };

    let pdf_dir = state.paths.pdfs_dir();
    fs::set_permissions(&pdf_dir, fs::Permissions::from_mode(0o555)).unwrap();
    let result = library::import_paper(
        &state.db,
        &state.paths,
        &ImportPaperRequest {
            source_path: draft.source_path.clone(),
            expected_sha256: Some(draft.sha256.clone()),
            metadata: metadata("Disk Failure Paper"),
        },
    );
    // Restore write permission before assertions so TempDir cleanup works and
    // the retry step can succeed.
    fs::set_permissions(&pdf_dir, fs::Permissions::from_mode(0o755)).unwrap();

    let err = result.unwrap_err();
    assert!(
        matches!(err.kind, ErrorKind::Permission | ErrorKind::Io),
        "unexpected error kind: {:?}",
        err.kind
    );
    assert!(!err.message.trim().is_empty());
    assert!(err.action.is_some(), "actionable retry guidance missing");
    assert_eq!(table_count(&state.db, "papers"), 0);
    assert_eq!(table_count(&state.db, "paper_files"), 0);
    assert!(
        pdf_dir_entries(&state).is_empty(),
        "no partial/temp files may remain: {:?}",
        pdf_dir_entries(&state)
    );
    assert_eq!(fs::read(&source).unwrap(), source_bytes);

    // Retry succeeds once the destination is writable again.
    let outcome = library::import_paper(
        &state.db,
        &state.paths,
        &ImportPaperRequest {
            source_path: draft.source_path,
            expected_sha256: Some(draft.sha256),
            metadata: metadata("Disk Failure Paper Retry"),
        },
    )
    .unwrap();
    assert!(matches!(outcome, ImportOutcome::Imported { .. }));
    assert_eq!(table_count(&state.db, "papers"), 1);
    assert_eq!(pdf_dir_entries(&state).len(), 1);
}

fn seed_paper_and_highlight(db: &Database, paper_id: &str) {
    db.with_conn(|conn| {
        conn.execute(
            "INSERT INTO papers
               (id, title, authors_json, year, venue, doi, arxiv, tags_json, created_at, updated_at)
             VALUES (?1, 'Disappearing Vault Paper', '[\"Ada Lovelace\"]', 2026, NULL, NULL, NULL, '[\"paper-reading\"]', ?2, ?2)",
            params![paper_id, TS],
        )?;
        conn.execute(
            "INSERT INTO paper_files
               (id, paper_id, sha256, relative_path, original_filename, byte_size, page_count, imported_at, updated_at)
             VALUES (?1, ?2, '4444444444444444444444444444444444444444444444444444444444444444', ?3, 'paper.pdf', 1024, 1, ?4, ?4)",
            params![
                format!("file-{paper_id}"),
                paper_id,
                format!("library/pdfs/{paper_id}.pdf"),
                TS
            ],
        )?;
        conn.execute(
            "INSERT INTO highlights
               (id, paper_id, page_index, text_start, text_end, quote_exact, rects_json,
                color_key, anchor_status, created_at, updated_at)
             VALUES ('0193b1a0-0000-7000-8000-000000000401', ?1, 0, 0, 20,
                     'Vault safety quote', '[[0.1,0.2,0.9,0.3]]', 'yellow', 'valid', ?2, ?2)",
            params![paper_id, TS],
        )?;
        Ok(())
    })
    .unwrap();
}

#[test]
fn disappearing_vault_or_folder_pauses_without_creating_writes_or_losing_data() {
    let dir = tempfile::tempdir().unwrap();
    let vault = dir.path().join("vault");
    fs::create_dir_all(vault.join(".obsidian")).unwrap();
    let home = dir.path().join("home");
    fs::create_dir_all(&home).unwrap();
    let data = dir.path().join("data");
    fs::create_dir_all(&data).unwrap();
    let db = Arc::new(Database::open_at(&data.join("library.db"), &data.join("backups")).unwrap());
    let service = Arc::new(ObsidianService::new_default(Arc::clone(&db), home));
    let paper_id = "0193b1a0-0000-7000-8000-000000000001";
    seed_paper_and_highlight(&db, paper_id);
    service
        .update_settings(ObsidianSettingsInput {
            vault_root: vault.to_string_lossy().into_owned(),
            note_folder: "3.Resources/Papers".into(),
        })
        .unwrap();
    let synced = service.sync_now(paper_id, true).unwrap();
    assert_eq!(synced.status, NoteSyncState::Synced);
    let note_path = vault.join(synced.note_relative_path.as_deref().unwrap());
    assert!(note_path.is_file());
    let note_before = fs::read_to_string(&note_path).unwrap();

    // Remove the target folder: sync pauses with needs-folder-creation and
    // never recreates or writes anything until the user explicitly confirms.
    fs::remove_dir_all(vault.join("3.Resources/Papers")).unwrap();
    let folder_gone = service.sync_now(paper_id, false).unwrap();
    assert_eq!(folder_gone.status, NoteSyncState::Error);
    assert!(folder_gone.needs_folder_creation);
    assert!(folder_gone
        .error_message
        .as_deref()
        .is_some_and(|message| !message.is_empty()));
    assert!(!vault.join("3.Resources/Papers").exists());
    assert_eq!(table_count(&db, "highlights"), 1);
    assert_eq!(table_count(&db, "papers"), 1);

    // Recreate the vault/folder externally and retry: the previous note was
    // deleted, so it stays paused for explicit recreation, never auto-created.
    fs::create_dir_all(vault.join("3.Resources/Papers")).unwrap();
    let after_folder_return = service.sync_now(paper_id, false).unwrap();
    assert_eq!(after_folder_return.status, NoteSyncState::PausedDeleted);
    assert!(!note_path.exists());

    // Removing the vault root entirely is reported as a classified vault
    // error without touching data or creating anything outside the vault.
    fs::remove_dir_all(vault.join(".obsidian")).unwrap();
    fs::remove_dir_all(&vault).unwrap();
    let vault_gone = service.sync_now(paper_id, false).unwrap_or_else(|err| {
        assert_eq!(err.kind, ErrorKind::VaultInvalid);
        service.status(paper_id).unwrap()
    });
    assert_eq!(vault_gone.status, NoteSyncState::Error);
    assert!(vault_gone
        .error_message
        .as_deref()
        .is_some_and(|message| !message.is_empty()));
    assert!(!vault.exists());
    assert_eq!(table_count(&db, "highlights"), 1);
    assert_eq!(table_count(&db, "papers"), 1);
    assert!(note_before.contains("Vault safety quote"));

    // Explicit recreation through the protected path works after the vault is
    // restored by the user. The next sync re-detects the missing linked note
    // and pauses it for explicit recreation instead of auto-resurrecting it.
    fs::create_dir_all(vault.join(".obsidian")).unwrap();
    fs::create_dir_all(vault.join("3.Resources/Papers")).unwrap();
    let recovered = service.sync_now(paper_id, false).unwrap();
    assert_eq!(recovered.status, NoteSyncState::PausedDeleted);
    assert!(!note_path.exists());
    let recreated = service.recreate_note(paper_id).unwrap();
    assert_eq!(recreated.status, NoteSyncState::Synced);
    let content = fs::read_to_string(&note_path).unwrap();
    assert!(content.contains("Vault safety quote"));
}
