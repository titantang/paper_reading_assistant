//! AC-OBS-14: after restoring a backup, Obsidian sync re-matches linked notes
//! by `paper_id` while preserving external-modification/deleted protections;
//! restore itself never touches the vault.

use paper_reading_assistant_lib::backup;
use paper_reading_assistant_lib::error::AppError;
use paper_reading_assistant_lib::obsidian::settings::ObsidianSettingsInput;
use paper_reading_assistant_lib::obsidian::sync::{NoteSyncState, ObsidianService};
use paper_reading_assistant_lib::platform::obsidian::ObsidianPlatform;
use paper_reading_assistant_lib::platform::paths::AppPaths;
use paper_reading_assistant_lib::platform::secrets::MemorySecretStore;
use paper_reading_assistant_lib::providers::registry::ProviderRegistry;
use paper_reading_assistant_lib::state::AppState;
use rusqlite::params;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tempfile::TempDir;

const PAPER_ID: &str = "0193b1a0-0000-7000-8000-000000000001";
const HL1: &str = "0193b1a0-0000-7000-8000-000000000101";
const TS: &str = "2026-12-19T00:00:00.000Z";
const PDF_BYTES: &[u8] = b"%PDF-1.7 obsidian restore backup bytes";

#[derive(Default)]
struct NoopPlatform;

impl ObsidianPlatform for NoopPlatform {
    fn coordinate_write(
        &self,
        _path: &Path,
        _replacing: bool,
        write: &mut dyn FnMut() -> Result<(), AppError>,
    ) -> Result<(), AppError> {
        write()
    }
    fn coordinate_read(
        &self,
        _path: &Path,
        read: &mut dyn FnMut() -> Result<Vec<u8>, AppError>,
    ) -> Result<Vec<u8>, AppError> {
        read()
    }
    fn unresolved_conflicts(&self, _path: &Path) -> Result<u32, AppError> {
        Ok(0)
    }
    fn resolve_unresolved_conflicts(&self, _path: &Path) -> Result<(), AppError> {
        Ok(())
    }
    fn open_url(&self, _url: &str) -> Result<(), AppError> {
        Ok(())
    }
}

struct Fixture {
    _root: TempDir,
    state: AppState,
    service: Arc<ObsidianService>,
    home: PathBuf,
    vault: PathBuf,
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        write!(&mut out, "{byte:02x}").unwrap();
    }
    out
}

fn make_fixture() -> Fixture {
    let root = tempfile::tempdir().unwrap();
    let root_path = fs::canonicalize(root.path()).unwrap();
    let paths = AppPaths::from_roots(
        root_path.join("data"),
        root_path.join("cache"),
        root_path.join("logs"),
    );
    let home = root_path.join("home");
    fs::create_dir_all(&home).unwrap();
    let vault = root_path.join("vault");
    fs::create_dir_all(vault.join(".obsidian")).unwrap();
    fs::create_dir_all(vault.join("3.Resources/Papers")).unwrap();
    let state = AppState::initialize_with(
        paths,
        Arc::new(MemorySecretStore::new()),
        Arc::new(ProviderRegistry::new()),
    )
    .unwrap();
    let service = Arc::new(ObsidianService::new(
        Arc::clone(&state.db),
        home.clone(),
        Arc::new(NoopPlatform),
        Duration::from_millis(50),
    ));
    service
        .update_settings(ObsidianSettingsInput {
            vault_root: vault.to_string_lossy().into_owned(),
            note_folder: "3.Resources/Papers".to_string(),
        })
        .unwrap();
    let pdf_sha = sha256_hex(PDF_BYTES);
    state
        .db
        .with_conn(|conn| {
            conn.execute(
                "INSERT INTO papers
                   (id, title, authors_json, year, venue, doi, arxiv, tags_json, created_at, updated_at)
                 VALUES (?1, 'Restore Sync Paper', '[\"Chen\"]', 2026, NULL, NULL, NULL, '[]', ?2, ?2)",
                params![PAPER_ID, TS],
            )?;
            conn.execute(
                "INSERT INTO paper_files
                   (id, paper_id, sha256, relative_path, original_filename, byte_size, page_count, imported_at, updated_at)
                 VALUES ('0193b1a0-0000-7000-8000-000000000201', ?1, ?2, ?3, 'paper.pdf', ?4, 1, ?5, ?5)",
                params![
                    PAPER_ID,
                    pdf_sha,
                    format!("library/pdfs/{PAPER_ID}.pdf"),
                    PDF_BYTES.len() as i64,
                    TS
                ],
            )?;
            conn.execute(
                "INSERT INTO highlights
                   (id, paper_id, page_index, text_start, text_end, quote_exact, rects_json,
                    color_key, created_at, updated_at)
                 VALUES (?1, ?2, 0, 0, 10, 'Restored quote', '[]', 'yellow', ?3, ?3)",
                params![HL1, PAPER_ID, TS],
            )?;
            Ok(())
        })
        .unwrap();
    fs::write(state.paths.pdfs_dir().join(format!("{PAPER_ID}.pdf")), PDF_BYTES).unwrap();
    Fixture {
        _root: root,
        state,
        service,
        home,
        vault,
    }
}

fn snapshot_dir(root: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut map = BTreeMap::new();
    fn walk(dir: &Path, base: &Path, map: &mut BTreeMap<String, Vec<u8>>) {
        if let Ok(entries) = fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk(&path, base, map);
                } else if path.is_file() {
                    let rel = path.strip_prefix(base).unwrap().to_string_lossy().into_owned();
                    map.insert(rel, fs::read(&path).unwrap());
                }
            }
        }
    }
    walk(root, root, &mut map);
    map
}

fn export_backup(fixture: &Fixture, name: &str) -> PathBuf {
    let export = fixture._root.path().join(name);
    backup::export_backup(&fixture.state.db, &fixture.state.paths, &export).unwrap();
    export
}

fn restore_backup(fixture: &Fixture, zip: &Path) {
    let preview = backup::prepare_restore(&fixture.state.paths, zip).unwrap();
    fixture
        .state
        .apply_backup_restore(&preview.staging_id, true)
        .unwrap();
    // The fixture uses an isolated Home/Platform service; the production
    // AppState method marks its own service for rematching at this point.
    fixture.service.rematch_after_restore().unwrap();
}

#[test]
fn restore_never_writes_vault_and_preserves_external_modification_conflict() {
    let fixture = make_fixture();
    let first = fixture.service.sync_now(PAPER_ID, false).unwrap();
    assert_eq!(first.status, NoteSyncState::Synced);
    let note_rel = first.note_relative_path.clone().unwrap();
    let note_path = fixture.vault.join(&note_rel);

    let backup_zip = export_backup(&fixture, "modified.zip");

    // User edits the note externally after the backup.
    let original = fs::read_to_string(&note_path).unwrap();
    let externally_modified = format!("{original}\nExternal user edit after backup.\n");
    fs::write(&note_path, &externally_modified).unwrap();
    let vault_before_restore = snapshot_dir(&fixture.vault);

    restore_backup(&fixture, &backup_zip);

    // Restore itself must not touch the vault at all.
    assert_eq!(snapshot_dir(&fixture.vault), vault_before_restore);
    assert_eq!(fs::read_to_string(&note_path).unwrap(), externally_modified);

    // Next sync detects the external modification and pauses with conflict
    // instead of overwriting the user's edit.
    let status = fixture.service.sync_now(PAPER_ID, false).unwrap();
    assert_eq!(status.status, NoteSyncState::Conflict);
    assert_eq!(fs::read_to_string(&note_path).unwrap(), externally_modified);

    // The conflict can still be resolved explicitly through normal flow.
    let resolved = fixture
        .service
        .resolve_conflict(
            PAPER_ID,
            paper_reading_assistant_lib::obsidian::sync::ConflictResolution::SaveConflictCopy,
        )
        .unwrap();
    assert_eq!(resolved.status.status, NoteSyncState::Synced);
    assert!(resolved.conflict_copy_path.is_some());
    assert!(!fs::read_to_string(&note_path).unwrap().is_empty());
}

#[test]
fn restore_preserves_deleted_note_protection_and_never_recreates_automatically() {
    let fixture = make_fixture();
    let first = fixture.service.sync_now(PAPER_ID, false).unwrap();
    assert_eq!(first.status, NoteSyncState::Synced);
    let note_path = fixture.vault.join(first.note_relative_path.unwrap());

    let backup_zip = export_backup(&fixture, "deleted.zip");
    fs::remove_file(&note_path).unwrap();
    let vault_before_restore = snapshot_dir(&fixture.vault);

    restore_backup(&fixture, &backup_zip);
    assert_eq!(snapshot_dir(&fixture.vault), vault_before_restore);
    assert!(!note_path.exists());

    let status = fixture.service.sync_now(PAPER_ID, false).unwrap();
    assert_eq!(status.status, NoteSyncState::PausedDeleted);
    assert!(!note_path.exists(), "deleted note must not be auto-recreated");

    // Explicit user-confirmed recreate still works after restore.
    let recreated = fixture.service.recreate_note(PAPER_ID).unwrap();
    assert_eq!(recreated.status, NoteSyncState::Synced);
    assert!(note_path.is_file());
}

#[test]
fn restart_after_restore_keeps_persisted_rematch_deleted_protection_and_mismatched_vault() {
    // Same-vault restart: rematch state is persisted, so a missing linked
    // note still enters paused_deleted after the process restarts.
    let fixture = make_fixture();
    let first = fixture.service.sync_now(PAPER_ID, false).unwrap();
    assert_eq!(first.status, NoteSyncState::Synced);
    let note_path = fixture.vault.join(first.note_relative_path.unwrap());
    let backup_zip = export_backup(&fixture, "restart-deleted.zip");
    fs::remove_file(&note_path).unwrap();
    restore_backup(&fixture, &backup_zip);

    let restarted = Arc::new(ObsidianService::new(
        Arc::clone(&fixture.state.db),
        fixture.home.clone(),
        Arc::new(NoopPlatform),
        Duration::from_millis(50),
    ));
    let status = restarted.sync_now(PAPER_ID, false).unwrap();
    assert_eq!(status.status, NoteSyncState::PausedDeleted);
    assert!(!note_path.exists(), "deleted note must not auto-revive after restart");
    let recreated = restarted.recreate_note(PAPER_ID).unwrap();
    assert_eq!(recreated.status, NoteSyncState::Synced);
    assert!(note_path.is_file());

    // Mismatched vault after restart: the restored note must not be treated as
    // an unrelated new note and silently recreated in the new vault.
    let fixture2 = make_fixture();
    let first2 = fixture2.service.sync_now(PAPER_ID, false).unwrap();
    assert_eq!(first2.status, NoteSyncState::Synced);
    let old_note_path = fixture2.vault.join(first2.note_relative_path.unwrap());
    let backup_zip2 = export_backup(&fixture2, "restart-mismatch.zip");
    fs::remove_file(&old_note_path).unwrap();
    restore_backup(&fixture2, &backup_zip2);

    let other_vault = fs::canonicalize(fixture2._root.path())
        .unwrap()
        .join("other-vault");
    fs::create_dir_all(other_vault.join(".obsidian")).unwrap();
    fs::create_dir_all(other_vault.join("3.Resources/Papers")).unwrap();
    fixture2
        .service
        .update_settings(ObsidianSettingsInput {
            vault_root: other_vault.to_string_lossy().into_owned(),
            note_folder: "3.Resources/Papers".to_string(),
        })
        .unwrap();

    let restarted2 = Arc::new(ObsidianService::new(
        Arc::clone(&fixture2.state.db),
        fixture2.home.clone(),
        Arc::new(NoopPlatform),
        Duration::from_millis(50),
    ));
    let status2 = restarted2.sync_now(PAPER_ID, false).unwrap();
    assert_eq!(status2.status, NoteSyncState::PausedDeleted);
    let created_in_other: Vec<String> = fs::read_dir(other_vault.join("3.Resources/Papers"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert!(
        created_in_other.is_empty(),
        "mismatched-vault sync must not auto-create note: {created_in_other:?}"
    );
}

#[test]
fn restore_rematches_renamed_note_by_paper_id_without_creating_duplicate() {
    let fixture = make_fixture();
    let first = fixture.service.sync_now(PAPER_ID, false).unwrap();
    assert_eq!(first.status, NoteSyncState::Synced);
    let old_path = fixture.vault.join(first.note_relative_path.unwrap());

    let backup_zip = export_backup(&fixture, "renamed.zip");

    // Externally rename the note (same frontmatter paper_id, same content).
    let renamed_rel = "3.Resources/Papers/User Renamed Note.md";
    let renamed_path = fixture.vault.join(renamed_rel);
    fs::rename(&old_path, &renamed_path).unwrap();
    let vault_before_restore = snapshot_dir(&fixture.vault);

    restore_backup(&fixture, &backup_zip);
    assert_eq!(snapshot_dir(&fixture.vault), vault_before_restore);

    let status = fixture.service.sync_now(PAPER_ID, false).unwrap();
    assert_eq!(status.status, NoteSyncState::Synced);
    assert_eq!(status.note_relative_path.as_deref(), Some(renamed_rel));
    assert!(!old_path.exists());
    assert!(renamed_path.is_file());
    let entries: Vec<String> = fs::read_dir(fixture.vault.join("3.Resources/Papers"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(entries, vec!["User Renamed Note.md".to_string()]);
}
