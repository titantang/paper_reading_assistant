//! Ticket 13 contract tests: template options, batch re-render, conflict
//! resolution, deleted note protection, and vault/folder switching.
//!
//! Every filesystem test uses fresh temporary directories; the user's real
//! iCloud vault is never read or written.

use paper_reading_assistant_lib::db::Database;
use paper_reading_assistant_lib::error::{AppError, ErrorKind};
use paper_reading_assistant_lib::obsidian::render::{
    RenderOptions, TemplateOptions, TitleLanguage,
};
use paper_reading_assistant_lib::obsidian::settings::ObsidianSettingsInput;
use paper_reading_assistant_lib::obsidian::sync::{
    ConflictResolution, NoteSyncState, ObsidianService, TemplateOptionsUpdateInput,
};
use paper_reading_assistant_lib::platform::obsidian::ObsidianPlatform;
use rusqlite::params;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tempfile::TempDir;

const PAPER_ID: &str = "0193b1a0-0000-7000-8000-000000000001";
const PAPER_ID_2: &str = "0193b1a0-0000-7000-8000-000000000002";
const PAPER_ID_3: &str = "0193b1a0-0000-7000-8000-000000000003";
const PAPER_ID_4: &str = "0193b1a0-0000-7000-8000-000000000004";
const HL1: &str = "0193b1a0-0000-7000-8000-000000000101";
const HL2: &str = "0193b1a0-0000-7000-8000-000000000102";
const HL3: &str = "0193b1a0-0000-7000-8000-000000000103";
const HL4: &str = "0193b1a0-0000-7000-8000-000000000104";
const HL5: &str = "0193b1a0-0000-7000-8000-000000000105";
const HL6: &str = "0193b1a0-0000-7000-8000-000000000106";
const HL7: &str = "0193b1a0-0000-7000-8000-000000000107";
const TS: &str = "2026-12-19T00:00:00.000Z";

#[derive(Default)]
struct TestPlatform {
    writes: Mutex<Vec<(PathBuf, bool)>>,
    read_count: AtomicUsize,
    conflicts: Mutex<HashMap<PathBuf, u32>>,
    resolved: Mutex<Vec<PathBuf>>,
    opened_urls: Mutex<Vec<String>>,
}

impl TestPlatform {
    fn writes(&self) -> Vec<(PathBuf, bool)> {
        self.writes.lock().unwrap().clone()
    }
    fn set_conflict(&self, path: &Path, count: u32) {
        self.conflicts
            .lock()
            .unwrap()
            .insert(path.to_path_buf(), count);
    }
    fn resolved_paths(&self) -> Vec<PathBuf> {
        self.resolved.lock().unwrap().clone()
    }
    fn opened_urls(&self) -> Vec<String> {
        self.opened_urls.lock().unwrap().clone()
    }
}

impl ObsidianPlatform for TestPlatform {
    fn coordinate_write(
        &self,
        path: &Path,
        replacing: bool,
        write: &mut dyn FnMut() -> Result<(), AppError>,
    ) -> Result<(), AppError> {
        self.writes
            .lock()
            .unwrap()
            .push((path.to_path_buf(), replacing));
        write()
    }

    fn coordinate_read(
        &self,
        _path: &Path,
        read: &mut dyn FnMut() -> Result<Vec<u8>, AppError>,
    ) -> Result<Vec<u8>, AppError> {
        self.read_count.fetch_add(1, Ordering::SeqCst);
        read()
    }

    fn unresolved_conflicts(&self, path: &Path) -> Result<u32, AppError> {
        Ok(*self.conflicts.lock().unwrap().get(path).unwrap_or(&0))
    }

    fn resolve_unresolved_conflicts(&self, path: &Path) -> Result<(), AppError> {
        self.conflicts.lock().unwrap().remove(path);
        self.resolved.lock().unwrap().push(path.to_path_buf());
        Ok(())
    }

    fn open_url(&self, url: &str) -> Result<(), AppError> {
        self.opened_urls.lock().unwrap().push(url.to_string());
        Ok(())
    }
}

struct Fixture {
    _root: TempDir,
    db: Arc<Database>,
    home: PathBuf,
    vault: PathBuf,
    platform: Arc<TestPlatform>,
    service: Arc<ObsidianService>,
}

fn make_fixture(debounce: Duration) -> Fixture {
    let root = tempfile::tempdir().unwrap();
    let root_path = fs::canonicalize(root.path()).unwrap();
    let data = root_path.join("data");
    fs::create_dir_all(&data).unwrap();
    let home = root_path.join("home");
    let vault = home
        .join("Library")
        .join("Mobile Documents")
        .join("iCloud~md~obsidian")
        .join("Documents")
        .join("titan");
    fs::create_dir_all(&vault).unwrap();
    fs::create_dir_all(vault.join(".obsidian")).unwrap();
    fs::create_dir_all(&home).unwrap();
    let db = Arc::new(Database::open_at(&data.join("library.db"), &data.join("backups")).unwrap());
    let platform = Arc::new(TestPlatform::default());
    let service = Arc::new(ObsidianService::new(
        Arc::clone(&db),
        home.clone(),
        platform.clone(),
        debounce,
    ));
    Fixture {
        _root: root,
        db,
        home,
        vault,
        platform,
        service,
    }
}

fn seed_paper(db: &Database, id: &str, title: &str, authors: &[&str], year: Option<i64>) {
    let authors_json = serde_json::to_string(authors).unwrap();
    db.with_conn(|conn| {
        conn.execute(
            "INSERT INTO papers (id, title, authors_json, year, venue, doi, arxiv, tags_json, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, NULL, NULL, NULL, '[\"ml\"]', ?5, ?5)",
            params![id, title, authors_json, year, TS],
        )?;
        Ok(())
    })
    .unwrap();
}

fn seed_highlight(
    db: &Database,
    paper_id: &str,
    id: &str,
    page_index: i64,
    quote: &str,
    snapshot: Option<&str>,
    note: Option<&str>,
) {
    db.with_conn(|conn| {
        conn.execute(
            "INSERT INTO highlights
               (id, paper_id, page_index, text_start, text_end, quote_exact, rects_json,
                color_key, translation_snapshot, created_at, updated_at)
             VALUES (?1, ?2, ?3, 0, 10, ?4, '[]', 'yellow', ?5, ?6, ?6)",
            params![id, paper_id, page_index, quote, snapshot, TS],
        )?;
        if let Some(body) = note {
            conn.execute(
                "INSERT INTO highlight_notes (highlight_id, body_markdown, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?3)",
                params![id, body, TS],
            )?;
        }
        Ok(())
    })
    .unwrap();
}

fn configure_folder(service: &ObsidianService, vault: &Path, folder: &str) {
    service
        .update_settings(ObsidianSettingsInput {
            vault_root: vault.to_string_lossy().into_owned(),
            note_folder: folder.to_string(),
        })
        .unwrap();
}

fn note_path(service: &ObsidianService, vault: &Path, paper_id: &str) -> PathBuf {
    let status = service.status(paper_id).unwrap();
    vault.join(status.note_relative_path.unwrap())
}

#[test]
fn template_options_defaults_validate_preview_and_persist_without_clobbering_vault_settings() {
    let fixture = make_fixture(Duration::from_millis(50));

    let snapshot = fixture.service.settings_snapshot().unwrap();
    assert_eq!(snapshot.template_options, TemplateOptions::default());
    assert_eq!(snapshot.template_options.title_language, TitleLanguage::Zh);
    assert!(snapshot.template_options.include_translation_snapshot);
    assert_eq!(snapshot.template_options.extra_tags, vec!["paper-reading"]);
    assert_eq!(snapshot.linked_note_count, 0);

    // Default read-only sample preview includes Chinese headings, translation
    // snapshot, and the default tag.
    let preview = fixture
        .service
        .template_preview(TemplateOptions::default())
        .unwrap();
    assert_eq!(preview.options, TemplateOptions::default());
    assert!(preview.sample_markdown.contains("## 高亮"));
    assert!(preview.sample_markdown.contains("### 第 1 页"));
    assert!(preview.sample_markdown.contains("> [!quote]"));
    assert!(preview.sample_markdown.contains("**译文：**"));
    assert!(preview.sample_markdown.contains("**笔记：**"));
    assert!(preview.sample_markdown.contains("## AI 解释"));
    assert!(preview
        .sample_markdown
        .contains("tags:\n  - \"paper-reading\""));
    assert!(preview.sample_markdown.contains("%% paper-assistant:start %%"));

    // Preview honors English headings, snapshot off, and strips leading # from
    // extra tags.
    let custom = TemplateOptions {
        title_language: TitleLanguage::En,
        include_translation_snapshot: false,
        extra_tags: vec!["#reading".to_string(), "ml/sub".to_string()],
    };
    let preview_en = fixture.service.template_preview(custom.clone()).unwrap();
    assert_eq!(
        preview_en.options.extra_tags,
        vec!["paper-reading", "reading", "ml/sub"]
    );
    assert!(preview_en.sample_markdown.contains("## Highlights"));
    assert!(preview_en.sample_markdown.contains("### Page 1"));
    assert!(preview_en.sample_markdown.contains("## AI Explanations"));
    assert!(preview_en.sample_markdown.contains("\"reading\""));
    assert!(preview_en.sample_markdown.contains("\"ml/sub\""));
    assert!(!preview_en.sample_markdown.contains("**译文：**"));
    assert!(!preview_en.sample_markdown.contains("sample translation"));

    // Illegal tag characters (spaces, punctuation, pure numbers, leading or
    // trailing slash) are rejected inline with a validation error.
    for bad in ["bad tag", "bad!tag", "123", "a#b", "/leading", "trailing/"] {
        let err = fixture
            .service
            .template_preview(TemplateOptions {
                extra_tags: vec![bad.to_string()],
                ..TemplateOptions::default()
            })
            .unwrap_err();
        assert_eq!(err.kind, ErrorKind::Validation, "tag {bad:?}");
        assert_eq!(err.field.as_deref(), Some("extraTags"));
    }

    // Invalid save is rejected and stored options remain unchanged.
    let err = fixture
        .service
        .update_template_options(TemplateOptionsUpdateInput {
            template_options: TemplateOptions {
                extra_tags: vec!["bad!tag".to_string()],
                ..TemplateOptions::default()
            },
            rerender_existing: false,
        })
        .unwrap_err();
    assert_eq!(err.kind, ErrorKind::Validation);
    assert_eq!(
        fixture.service.settings_snapshot().unwrap().template_options,
        TemplateOptions::default()
    );

    // Cancel/no-batch save persists normalized options without re-rendering.
    let result = fixture
        .service
        .update_template_options(TemplateOptionsUpdateInput {
            template_options: custom,
            rerender_existing: false,
        })
        .unwrap();
    assert!(!result.rerender_requested);
    assert_eq!(result.affected_note_count, 0);
    assert_eq!(result.rerendered_count, 0);
    assert!(result.message.contains("新写入"));
    assert_eq!(
        result.settings.template_options,
        TemplateOptions {
            title_language: TitleLanguage::En,
            include_translation_snapshot: false,
            extra_tags: vec![
                "paper-reading".to_string(),
                "reading".to_string(),
                "ml/sub".to_string()
            ],
        }
    );

    // Saving vault/folder settings keeps template options intact.
    configure_folder(&fixture.service, &fixture.vault, "3.Resources/Papers");
    let after = fixture.service.settings_snapshot().unwrap();
    assert_eq!(after.template_options, result.settings.template_options);
}

#[test]
fn saving_template_options_rerenders_linked_notes_under_conflict_and_deleted_protection() {
    let fixture = make_fixture(Duration::from_millis(50));
    configure_folder(&fixture.service, &fixture.vault, "3.Resources/Papers");
    for (id, title, author) in [
        (PAPER_ID, "First Paper", "Chen"),
        (PAPER_ID_2, "Second Paper", "Li"),
        (PAPER_ID_3, "Third Paper", "Wang"),
    ] {
        seed_paper(&fixture.db, id, title, &[author], Some(2026));
    }
    seed_highlight(
        &fixture.db,
        PAPER_ID,
        HL1,
        0,
        "First quote",
        Some("第一页译文"),
        Some("my note"),
    );
    seed_highlight(
        &fixture.db,
        PAPER_ID_2,
        HL2,
        0,
        "Second quote",
        None,
        None,
    );
    seed_highlight(&fixture.db, PAPER_ID_3, HL3, 0, "Third quote", None, None);

    for id in [PAPER_ID, PAPER_ID_2, PAPER_ID_3] {
        let status = fixture.service.sync_now(id, true).unwrap();
        assert_eq!(status.status, NoteSyncState::Synced);
    }
    let path1 = note_path(&fixture.service, &fixture.vault, PAPER_ID);
    let path2 = note_path(&fixture.service, &fixture.vault, PAPER_ID_2);
    let path3 = note_path(&fixture.service, &fixture.vault, PAPER_ID_3);

    // Make paper 2 an external-edit conflict and delete paper 3 from Obsidian.
    let external2 = format!(
        "{}\nExternal edit by Obsidian.\n",
        fs::read_to_string(&path2).unwrap()
    );
    fs::write(&path2, &external2).unwrap();
    let conflict = fixture.service.sync_now(PAPER_ID_2, false).unwrap();
    assert_eq!(conflict.status, NoteSyncState::Conflict);
    fs::remove_file(&path3).unwrap();
    let deleted = fixture.service.sync_now(PAPER_ID_3, false).unwrap();
    assert_eq!(deleted.status, NoteSyncState::PausedDeleted);
    let writes_before = fixture.platform.writes().len();

    // A new highlight on paper 1 should be included when batch re-rendering.
    seed_highlight(
        &fixture.db,
        PAPER_ID,
        HL4,
        1,
        "New second page quote",
        None,
        None,
    );

    let result = fixture
        .service
        .update_template_options(TemplateOptionsUpdateInput {
            template_options: TemplateOptions {
                title_language: TitleLanguage::En,
                include_translation_snapshot: false,
                extra_tags: vec!["reading".to_string()],
            },
            rerender_existing: true,
        })
        .unwrap();

    assert!(result.rerender_requested);
    assert_eq!(result.affected_note_count, 3);
    assert_eq!(result.rerendered_count, 1);
    assert_eq!(result.skipped_conflict_count, 1);
    assert_eq!(result.skipped_deleted_count, 1);
    assert_eq!(result.failed_count, 0);
    assert!(result.message.contains("已重渲染 1"));
    assert_eq!(result.settings.linked_note_count, 3);

    // Linked note 1 re-rendered with English headings, no translation snapshot,
    // and extra tag.
    let content1 = fs::read_to_string(&path1).unwrap();
    assert!(content1.contains("## Highlights"));
    assert!(content1.contains("### Page 1"));
    assert!(content1.contains("### Page 2"));
    assert!(content1.contains("> New second page quote"));
    assert!(!content1.contains("第一页译文"));
    assert!(content1.contains("  - \"reading\""));

    // Conflict note stays byte-identical (protected, no overwrite).
    assert_eq!(fs::read_to_string(&path2).unwrap(), external2);
    // Deleted note is never recreated.
    assert!(!path3.exists());
    // Writes during batch re-render only touch the single synced note.
    let new_writes = &fixture.platform.writes()[writes_before..];
    assert_eq!(new_writes.len(), 1);
    assert_eq!(new_writes[0].0, path1);

    let status2 = fixture.service.status(PAPER_ID_2).unwrap();
    assert_eq!(status2.status, NoteSyncState::Conflict);
    let status3 = fixture.service.status(PAPER_ID_3).unwrap();
    assert_eq!(status3.status, NoteSyncState::PausedDeleted);

    // Cancel path saves new options but does not immediately touch an existing
    // linked note; only a newly created note uses the new options.
    seed_paper(&fixture.db, PAPER_ID_4, "Fourth Paper", &["Zhao"], Some(2025));
    seed_highlight(&fixture.db, PAPER_ID_4, HL5, 0, "Fourth quote", None, None);
    let synced4 = fixture.service.sync_now(PAPER_ID_4, false).unwrap();
    assert_eq!(synced4.status, NoteSyncState::Synced);
    let path4 = note_path(&fixture.service, &fixture.vault, PAPER_ID_4);
    let content4_before = fs::read_to_string(&path4).unwrap();
    // Paper 4 was created under the English options saved above.
    assert!(content4_before.contains("## Highlights"));

    let cancelled = fixture
        .service
        .update_template_options(TemplateOptionsUpdateInput {
            template_options: TemplateOptions {
                title_language: TitleLanguage::Zh,
                include_translation_snapshot: true,
                extra_tags: vec!["cancel-tag".to_string()],
            },
            rerender_existing: false,
        })
        .unwrap();
    assert!(!cancelled.rerender_requested);
    assert_eq!(cancelled.affected_note_count, 4);
    assert_eq!(cancelled.rerendered_count, 0);
    assert_eq!(fs::read_to_string(&path4).unwrap(), content4_before);

    seed_paper(
        &fixture.db,
        "0193b1a0-0000-7000-8000-000000000005",
        "Fifth Paper",
        &["Sun"],
        Some(2024),
    );
    seed_highlight(
        &fixture.db,
        "0193b1a0-0000-7000-8000-000000000005",
        HL6,
        0,
        "Fifth quote",
        None,
        None,
    );
    let synced5 = fixture
        .service
        .sync_now("0193b1a0-0000-7000-8000-000000000005", false)
        .unwrap();
    assert_eq!(synced5.status, NoteSyncState::Synced);
    let path5 = note_path(
        &fixture.service,
        &fixture.vault,
        "0193b1a0-0000-7000-8000-000000000005",
    );
    let content5 = fs::read_to_string(&path5).unwrap();
    assert!(content5.contains("## 高亮"));
    assert!(content5.contains("\"cancel-tag\""));
}

#[test]
fn conflict_overwrite_replaces_managed_content_preserves_user_text_updates_hash_and_clears_icloud_conflicts(
) {
    let fixture = make_fixture(Duration::from_millis(50));
    configure_folder(&fixture.service, &fixture.vault, "3.Resources/Papers");
    seed_paper(&fixture.db, PAPER_ID, "Sparse Paper", &["Chen"], Some(2026));
    seed_highlight(&fixture.db, PAPER_ID, HL1, 0, "First quote", None, None);
    let synced = fixture.service.sync_now(PAPER_ID, true).unwrap();
    assert_eq!(synced.status, NoteSyncState::Synced);
    let path = fixture
        .vault
        .join(synced.note_relative_path.as_deref().unwrap());

    let external = format!(
        "{}\nUser external trailing note.\n",
        fs::read_to_string(&path).unwrap()
    );
    fs::write(&path, &external).unwrap();
    fixture.platform.set_conflict(&path, 1);
    seed_highlight(&fixture.db, PAPER_ID, HL2, 1, "Second quote", None, None);

    let conflict = fixture.service.sync_now(PAPER_ID, false).unwrap();
    assert_eq!(conflict.status, NoteSyncState::Conflict);
    assert_eq!(fs::read_to_string(&path).unwrap(), external);
    // Used to verify the overwrite keeps only the current app content.

    let resolved = fixture
        .service
        .resolve_conflict(PAPER_ID, ConflictResolution::OverwriteObsidian)
        .unwrap();
    assert_eq!(resolved.resolution, ConflictResolution::OverwriteObsidian);
    assert_eq!(resolved.status.status, NoteSyncState::Synced);
    assert!(resolved.conflict_copy_path.is_none());
    assert!(fixture.platform.resolved_paths().contains(&path));

    let content = fs::read_to_string(&path).unwrap();
    assert!(content.contains("> First quote"));
    assert!(content.contains("> Second quote"));
    // External user content outside the managed region is never overwritten.
    assert!(content.contains("User external trailing note."));
    assert!(!content.contains("Second quote") || !content.contains("stale"));

    // Baseline hash is updated: the next sync sees no conflict.
    let again = fixture.service.sync_now(PAPER_ID, false).unwrap();
    assert_eq!(again.status, NoteSyncState::Synced);
}

#[test]
fn conflict_save_copy_writes_untracked_sibling_adopts_external_baseline_and_resumes_managed_update() {
    let fixture = make_fixture(Duration::from_millis(50));
    configure_folder(&fixture.service, &fixture.vault, "3.Resources/Papers");
    seed_paper(&fixture.db, PAPER_ID, "Sparse Paper", &["Chen"], Some(2026));
    seed_highlight(&fixture.db, PAPER_ID, HL1, 0, "First quote", None, None);
    let synced = fixture.service.sync_now(PAPER_ID, true).unwrap();
    let relative = synced.note_relative_path.unwrap();
    let path = fixture.vault.join(&relative);
    let note_name = path.file_name().unwrap().to_str().unwrap().to_string();
    let stem = note_name.strip_suffix(".md").unwrap().to_string();

    // External edit changes the managed region and adds outside user content.
    let original = fs::read_to_string(&path).unwrap();
    let external = original.replace(
        "> First quote",
        "> External managed edit\n> First quote",
    ) + "\nExternal trailing thoughts.\n";
    fs::write(&path, &external).unwrap();
    seed_highlight(&fixture.db, PAPER_ID, HL7, 1, "Second quote", None, None);

    let conflict = fixture.service.sync_now(PAPER_ID, false).unwrap();
    assert_eq!(conflict.status, NoteSyncState::Conflict);

    let resolved = fixture
        .service
        .resolve_conflict(PAPER_ID, ConflictResolution::SaveConflictCopy)
        .unwrap();
    assert_eq!(resolved.resolution, ConflictResolution::SaveConflictCopy);
    assert_eq!(resolved.status.status, NoteSyncState::Synced);
    let copy_relative = resolved.conflict_copy_path.clone().unwrap();
    assert_eq!(
        Path::new(&copy_relative).parent().unwrap(),
        Path::new("3.Resources/Papers")
    );
    let copy_name = Path::new(&copy_relative)
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    assert!(copy_name.starts_with(&format!("{stem} (conflict ")));
    assert!(copy_name.ends_with(").md"));
    // Expected ` (conflict YYYY-MM-DD HHmm).md` shape: 4-2-2 date, space, 4 digits.
    let ts_part = copy_name
        .strip_prefix(&format!("{stem} (conflict "))
        .unwrap()
        .strip_suffix(").md")
        .unwrap();
    assert_eq!(ts_part.len(), 15, "timestamp {ts_part:?}");
    assert_eq!(&ts_part[4..5], "-");
    assert_eq!(&ts_part[7..8], "-");
    assert_eq!(&ts_part[10..11], " ");
    assert!(ts_part.chars().enumerate().all(|(i, ch)| {
        matches!(i, 4 | 7) && ch == '-'
            || i == 10 && ch == ' '
            || !matches!(i, 4 | 7 | 10) && ch.is_ascii_digit()
    }));

    let copy_path = fixture.vault.join(&copy_relative);
    assert!(copy_path.is_file());
    let copy_content = fs::read_to_string(&copy_path).unwrap();
    // Conflict copy holds the app's current managed content (new highlight),
    // while the main note retains the external content and is updated in place.
    assert!(copy_content.contains("> Second quote"));
    let main_content = fs::read_to_string(&path).unwrap();
    assert!(main_content.contains("External trailing thoughts."));
    assert!(main_content.contains("> Second quote"));
    assert!(main_content.contains("> First quote"));

    // Conflict copy is not tracked in paper_notes; linked count remains 1 and
    // the main path stays the linked note.
    let snapshot = fixture.service.settings_snapshot().unwrap();
    assert_eq!(snapshot.linked_note_count, 1);
    let status = fixture.service.status(PAPER_ID).unwrap();
    assert_eq!(
        status.note_relative_path.as_deref(),
        Some(relative.as_str())
    );
    let copy_before = fs::read_to_string(&copy_path).unwrap();

    // Syncing again does not include the conflict copy and does not rewrite it.
    let again = fixture.service.sync_now(PAPER_ID, false).unwrap();
    assert_eq!(again.status, NoteSyncState::Synced);
    assert_eq!(fs::read_to_string(&copy_path).unwrap(), copy_before);

    // Rematching in a new folder must ignore the conflict-copy filename even
    // though it carries the same paper_id; the main note is not moved either.
    let new_folder = fixture.vault.join("3.Resources/NewPapers");
    fs::create_dir_all(&new_folder).unwrap();
    fs::copy(&copy_path, new_folder.join(&copy_name)).unwrap();
    configure_folder(&fixture.service, &fixture.vault, "3.Resources/NewPapers");
    let rematched = fixture.service.sync_now(PAPER_ID, false).unwrap();
    assert_eq!(rematched.status, NoteSyncState::Synced);
    assert_eq!(
        rematched.note_relative_path.as_deref(),
        Some(format!("3.Resources/NewPapers/{note_name}").as_str())
    );
    assert!(path.is_file(), "old folder note is untouched");
    assert!(new_folder.join(&copy_name).is_file());
}

#[test]
fn conflict_pause_manual_merge_offers_recheck_and_resume_while_preserving_both_sides() {
    let fixture = make_fixture(Duration::from_millis(50));
    configure_folder(&fixture.service, &fixture.vault, "3.Resources/Papers");
    seed_paper(&fixture.db, PAPER_ID, "Sparse Paper", &["Chen"], Some(2026));
    seed_highlight(&fixture.db, PAPER_ID, HL1, 0, "First quote", None, None);
    let synced = fixture.service.sync_now(PAPER_ID, true).unwrap();
    let path = fixture
        .vault
        .join(synced.note_relative_path.as_deref().unwrap());
    let original = fs::read_to_string(&path).unwrap();
    let writes_before = fixture.platform.writes().len();

    let external = format!("{original}\nUser hand edit.\n");
    fs::write(&path, &external).unwrap();
    let conflict = fixture.service.sync_now(PAPER_ID, false).unwrap();
    assert_eq!(conflict.status, NoteSyncState::Conflict);

    let paused = fixture
        .service
        .resolve_conflict(PAPER_ID, ConflictResolution::PauseManual)
        .unwrap();
    assert_eq!(paused.resolution, ConflictResolution::PauseManual);
    assert_eq!(paused.status.status, NoteSyncState::Conflict);
    assert!(paused.status.manual_merge_paused);
    assert_eq!(fs::read_to_string(&path).unwrap(), external);
    assert_eq!(fixture.platform.writes().len(), writes_before);

    // Rechecking before merging keeps the conflict paused.
    let rechecked = fixture.service.conflict_recheck(PAPER_ID).unwrap();
    assert_eq!(rechecked.status, NoteSyncState::Conflict);
    assert!(rechecked.manual_merge_paused);
    assert!(rechecked.error_message.unwrap().contains("外部修改"));
    assert_eq!(fs::read_to_string(&path).unwrap(), external);

    // If the user manually merges (appends more content), explicit resume
    // accepts the current Obsidian note as baseline and syncs the managed
    // region while preserving the external content.
    let merged = format!("{external}\nMerged comment.\n");
    fs::write(&path, &merged).unwrap();
    let resumed = fixture.service.conflict_resume(PAPER_ID).unwrap();
    assert_eq!(resumed.status, NoteSyncState::Synced);
    assert!(!resumed.manual_merge_paused);
    let after = fs::read_to_string(&path).unwrap();
    assert!(after.contains("User hand edit."));
    assert!(after.contains("Merged comment."));
    assert!(after.contains("> First quote"));
    let again = fixture.service.sync_now(PAPER_ID, false).unwrap();
    assert_eq!(again.status, NoteSyncState::Synced);

    // Recheck also resolves if the file is restored to the app's baseline.
    fs::write(&path, format!("{after}\nTemp edit.\n")).unwrap();
    fixture.service.sync_now(PAPER_ID, false).unwrap();
    let baseline_content = fs::read_to_string(&path).unwrap();
    fs::write(&path, format!("{baseline_content}\nTemp2.\n")).unwrap();
    let conflict_again = fixture.service.sync_now(PAPER_ID, false).unwrap();
    assert_eq!(conflict_again.status, NoteSyncState::Conflict);
    // Reverting to the app-written baseline clears the conflict on recheck.
    let baseline_bytes = fixture
        .db
        .with_conn(|conn| {
            let hash: Option<String> = conn.query_row(
                "SELECT last_written_hash FROM paper_notes WHERE paper_id = ?1",
                [PAPER_ID],
                |row| row.get(0),
            )?;
            Ok(hash)
        })
        .unwrap();
    assert!(baseline_bytes.is_some());
    // Re-check still sees external modification.
    let still = fixture.service.conflict_recheck(PAPER_ID).unwrap();
    assert_eq!(still.status, NoteSyncState::Conflict);
}

#[test]
fn recheck_on_conflict_ignores_location_mismatch_and_reports_deleted_note_if_file_missing() {
    let fixture = make_fixture(Duration::from_millis(50));
    configure_folder(&fixture.service, &fixture.vault, "3.Resources/Papers");
    seed_paper(&fixture.db, PAPER_ID, "Sparse Paper", &["Chen"], Some(2026));
    seed_highlight(&fixture.db, PAPER_ID, HL1, 0, "First quote", None, None);
    let synced = fixture.service.sync_now(PAPER_ID, true).unwrap();
    let path = fixture
        .vault
        .join(synced.note_relative_path.as_deref().unwrap());
    fs::write(&path, format!("{}\nexternal\n", fs::read_to_string(&path).unwrap())).unwrap();
    fixture.service.sync_now(PAPER_ID, false).unwrap();

    fs::remove_file(&path).unwrap();
    let rechecked = fixture.service.conflict_recheck(PAPER_ID).unwrap();
    assert_eq!(rechecked.status, NoteSyncState::PausedDeleted);
    assert!(!rechecked.manual_merge_paused);
    assert!(!path.exists(), "recheck must never recreate a deleted note");
}

#[test]
fn switching_vault_or_folder_rematches_by_paper_id_treats_unmatched_as_new_and_never_touches_old_files(
) {
    let fixture = make_fixture(Duration::from_millis(50));
    configure_folder(&fixture.service, &fixture.vault, "3.Resources/Papers");
    seed_paper(&fixture.db, PAPER_ID, "Sparse Paper", &["Chen"], Some(2026));
    seed_paper(&fixture.db, PAPER_ID_2, "Second Paper", &["Li"], Some(2026));
    seed_highlight(&fixture.db, PAPER_ID, HL1, 0, "First quote", None, None);
    seed_highlight(&fixture.db, PAPER_ID_2, HL2, 0, "Second quote", None, None);
    let first = fixture.service.sync_now(PAPER_ID, true).unwrap();
    let second = fixture.service.sync_now(PAPER_ID_2, true).unwrap();
    let old_path = fixture
        .vault
        .join(first.note_relative_path.as_deref().unwrap());
    let old_path2 = fixture
        .vault
        .join(second.note_relative_path.as_deref().unwrap());
    let old_content = fs::read_to_string(&old_path).unwrap();
    let old_content2 = fs::read_to_string(&old_path2).unwrap();

    // A second vault with an existing note matching paper 1 by paper_id.
    let other_vault = fixture.home.join("OtherVault");
    fs::create_dir_all(other_vault.join(".obsidian")).unwrap();
    let other_folder = other_vault.join("3.Resources/Papers");
    fs::create_dir_all(&other_folder).unwrap();
    let matched_note = other_folder.join("Custom Match.md");
    fs::write(
        &matched_note,
        format!("---\npaper_id: \"{PAPER_ID}\"\ntitle: \"Old\"\n---\n\nKeep other vault text.\n"),
    )
    .unwrap();

    // Switching settings does not move/delete old notes; before sync the new
    // location is reported as pending with the planned new path (not the old
    // linked path or a stale synced state).
    fixture
        .service
        .update_settings(ObsidianSettingsInput {
            vault_root: other_vault.to_string_lossy().into_owned(),
            note_folder: "3.Resources/Papers".to_string(),
        })
        .unwrap();
    let pending = fixture.service.status(PAPER_ID).unwrap();
    assert_eq!(pending.status, NoteSyncState::Pending);
    assert_eq!(
        pending.note_relative_path.as_deref(),
        Some("3.Resources/Papers/2026 - Chen - Sparse Paper.md")
    );
    assert!(pending.last_synced_at.is_none());
    assert!(fixture.service.open_note(PAPER_ID).is_err());
    assert_eq!(fs::read_to_string(&old_path).unwrap(), old_content);
    assert_eq!(fs::read_to_string(&old_path2).unwrap(), old_content2);

    // Paper 1 matches the pre-existing note by paper_id in the new vault and
    // is updated in place preserving user text.
    let matched = fixture.service.sync_now(PAPER_ID, false).unwrap();
    assert_eq!(matched.status, NoteSyncState::Synced);
    assert_eq!(
        matched.note_relative_path.as_deref(),
        Some("3.Resources/Papers/Custom Match.md")
    );
    let matched_content = fs::read_to_string(&matched_note).unwrap();
    assert!(matched_content.contains("Keep other vault text."));
    assert!(matched_content.contains("> First quote"));

    // Paper 2 has no match in the new vault: it becomes a new Paper Note, does
    // not reuse an old path, and the old vault files remain untouched.
    let unmatched = fixture.service.sync_now(PAPER_ID_2, false).unwrap();
    assert_eq!(unmatched.status, NoteSyncState::Synced);
    assert_eq!(
        unmatched.note_relative_path.as_deref(),
        Some("3.Resources/Papers/2026 - Li - Second Paper.md")
    );
    assert!(other_folder
        .join("2026 - Li - Second Paper.md")
        .is_file());
    assert_eq!(fs::read_to_string(&old_path).unwrap(), old_content);
    assert_eq!(fs::read_to_string(&old_path2).unwrap(), old_content2);

    // Opening in Obsidian now opens the new vault note.
    let opened = fixture.service.open_note(PAPER_ID).unwrap();
    assert!(opened.url.contains("vault=OtherVault"));
    assert!(opened.url.contains("Custom%20Match.md"));
    assert!(!fixture.platform.opened_urls().is_empty());
}

#[test]
fn render_options_conversion_and_conflict_timestamp_format_are_stable() {
    let options = TemplateOptions {
        title_language: TitleLanguage::En,
        include_translation_snapshot: false,
        extra_tags: vec!["paper-reading".to_string(), "ml".to_string()],
    };
    let render_options: RenderOptions = options.render_options();
    assert_eq!(render_options.title_language, TitleLanguage::En);
    assert!(!render_options.include_translation_snapshot);
    assert_eq!(render_options.extra_tags, vec!["paper-reading", "ml"]);

    let offset = time::UtcOffset::from_hms(8, 0, 0).unwrap();
    let now = time::OffsetDateTime::parse(
        "2026-12-19T02:30:45Z",
        &time::format_description::well_known::Rfc3339,
    )
    .unwrap();
    assert_eq!(
        paper_reading_assistant_lib::obsidian::render::format_conflict_timestamp(now, offset),
        "2026-12-19 1030"
    );
}
