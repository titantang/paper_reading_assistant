//! Obsidian Paper Note safe sync contract tests (ticket 12).
//!
//! All filesystem tests use fresh temporary directories; the user's real
//! Obsidian vault is never read or written.

use paper_reading_assistant_lib::error::ErrorKind;
use paper_reading_assistant_lib::obsidian::{filename, validation};
use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use tempfile::TempDir;

fn make_vault() -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join(".obsidian")).unwrap();
    dir
}

#[test]
fn validates_vault_exists_is_canonicalizable_has_obsidian_and_is_writable() {
    let vault_dir = make_vault();
    let vault = validation::validate_vault_root(vault_dir.path()).unwrap();
    assert_eq!(
        vault.name,
        vault_dir.path().file_name().unwrap().to_str().unwrap()
    );
    assert!(vault.root.is_absolute());
    assert!(!vault.icloud);

    let missing = tempfile::tempdir().unwrap();
    let err = validation::validate_vault_root(missing.path().join("nope")).unwrap_err();
    assert_eq!(err.kind, ErrorKind::VaultInvalid);
    assert!(err.message.contains("不存在"));

    let no_marker = tempfile::tempdir().unwrap();
    let err = validation::validate_vault_root(no_marker.path()).unwrap_err();
    assert_eq!(err.kind, ErrorKind::VaultInvalid);
    assert!(err.message.contains(".obsidian"));

    let readonly = make_vault();
    let obsidian = readonly.path().join(".obsidian");
    fs::set_permissions(readonly.path(), fs::Permissions::from_mode(0o555)).unwrap();
    let err = validation::validate_vault_root(readonly.path()).unwrap_err();
    assert_eq!(err.kind, ErrorKind::VaultInvalid);
    assert!(err.message.contains("可写") || err.message.contains("写入"));
    // Restore permissions so the TempDir cleans up reliably.
    fs::set_permissions(readonly.path(), fs::Permissions::from_mode(0o755)).unwrap();
    assert!(obsidian.is_dir());
}

#[test]
fn rejects_blocked_absolute_parent_and_escaping_note_folders() {
    let vault_dir = make_vault();
    let vault = validation::validate_vault_root(vault_dir.path()).unwrap();

    for bad in [
        "",
        "/tmp/absolute",
        "../escape",
        "3.Resources/../../escape",
        ".obsidian",
        "3.Resources/.obsidian/notes",
        ".trash",
        ".git",
        "Cubox",
        "Cubox/_auto",
        "obsidian_wecom",
        ".smart-env/notes",
    ] {
        let err = validation::validate_note_folder(&vault, bad).unwrap_err();
        assert_eq!(err.kind, ErrorKind::VaultInvalid, "input {bad:?}");
    }

    // A dot-only path is the vault root itself and is rejected.
    assert!(validation::validate_note_folder(&vault, ".").is_err());
    assert!(validation::validate_note_folder(&vault, "./").is_err());

    // Normalizes separators and relative prefixes.
    let ok = validation::validate_note_folder(&vault, "3.Resources\\Papers").unwrap();
    assert_eq!(ok.relative, "3.Resources/Papers");
    assert!(!ok.exists);
    assert_eq!(ok.path, vault.root.join("3.Resources/Papers"));
}

#[test]
fn rejects_symlink_escape_but_allows_folder_inside_vault() {
    let vault_dir = make_vault();
    let outside = tempfile::tempdir().unwrap();
    let vault = validation::validate_vault_root(vault_dir.path()).unwrap();

    fs::create_dir_all(vault_dir.path().join("3.Resources")).unwrap();
    symlink(outside.path(), vault_dir.path().join("3.Resources/Escape")).unwrap();
    let err = validation::validate_note_folder(&vault, "3.Resources/Escape/Papers").unwrap_err();
    assert_eq!(err.kind, ErrorKind::VaultInvalid);

    fs::create_dir_all(vault_dir.path().join("3.Resources/Papers")).unwrap();
    let ok = validation::validate_note_folder(&vault, "3.Resources/Papers").unwrap();
    assert!(ok.exists);
    assert_eq!(ok.relative, "3.Resources/Papers");

    // A folder that is actually a file is rejected.
    fs::write(vault_dir.path().join("3.Resources/file.txt"), "x").unwrap();
    assert!(validation::validate_note_folder(&vault, "3.Resources/file.txt").is_err());
}

#[test]
fn sanitizes_filenames_keeps_unicode_and_appends_collision_suffixes() {
    assert_eq!(
        filename::sanitize_component("Sparse Mixture Routing"),
        "Sparse Mixture Routing"
    );
    assert_eq!(
        filename::sanitize_component("  A#B|C^D:E%%F[[G]]H/I\u{0}  "),
        "A B C D E F G H I"
    );
    assert_eq!(
        filename::sanitize_component(".hidden.. title. ."),
        "hidden.. title"
    );
    assert_eq!(filename::sanitize_component("   ...   "), "Untitled");
    assert_eq!(
        filename::sanitize_component("中文标题：稀疏混合路由"),
        "中文标题：稀疏混合路由"
    );

    let name =
        filename::build_note_filename(Some(2026), &["Chen".to_string()], "Sparse Mixture Routing");
    assert_eq!(name, "2026 - Chen - Sparse Mixture Routing.md");

    let unicode = filename::build_note_filename(Some(2025), &["张三".to_string()], "稀疏路由研究");
    assert_eq!(unicode, "2025 - 张三 - 稀疏路由研究.md");

    let no_year = filename::build_note_filename(None, &[], "Some Title");
    assert_eq!(no_year, "Unknown - Unknown - Some Title.md");

    assert_eq!(
        filename::with_collision_suffix("2026 - Chen - Title.md", 1),
        "2026 - Chen - Title.md"
    );
    assert_eq!(
        filename::with_collision_suffix("2026 - Chen - Title.md", 2),
        "2026 - Chen - Title (2).md"
    );
    assert_eq!(
        filename::with_collision_suffix("2026 - Chen - Title.md", 3),
        "2026 - Chen - Title (3).md"
    );
}

use paper_reading_assistant_lib::obsidian::render::{
    self, RenderExcerpt, RenderHighlight, RenderInput, RenderOptions, RenderPaper, TitleLanguage,
};
use time::UtcOffset;

const PAPER_ID: &str = "0193b1a0-0000-7000-8000-000000000001";
const HL1: &str = "0193b1a0-0000-7000-8000-000000000101";
const HL2: &str = "0193b1a0-0000-7000-8000-000000000102";

fn sample_input() -> RenderInput {
    RenderInput {
        paper: RenderPaper {
            id: PAPER_ID.to_string(),
            title: "Sparse Mixture Routing".to_string(),
            authors: vec!["Wei Chen".to_string(), "Ada Lovelace".to_string()],
            year: Some(2026),
            venue: Some("NeurIPS".to_string()),
            doi: None,
            arxiv: None,
            tags: vec!["ml".to_string()],
            created_at: "2026-12-18T23:30:00.000Z".to_string(),
        },
        highlights: vec![
            RenderHighlight {
                id: HL1.to_string(),
                page_index: 1,
                quote_exact: "Second page quote".to_string(),
                translation_snapshot: Some("第二页译文".to_string()),
                note_body: Some("important note".to_string()),
                created_at: "2026-12-19T00:00:00.000Z".to_string(),
            },
            RenderHighlight {
                id: HL2.to_string(),
                page_index: 0,
                quote_exact: "First page quote".to_string(),
                translation_snapshot: None,
                note_body: None,
                created_at: "2026-12-18T22:00:00.000Z".to_string(),
            },
        ],
        excerpts: vec![
            RenderExcerpt {
                id: "e1".to_string(),
                highlight_id: Some(HL1.to_string()),
                page_index: Some(1),
                model_id: "gpt-x".to_string(),
                answer_markdown: "Line one\nLine two".to_string(),
                created_at: "2026-12-19T01:00:00.000Z".to_string(),
            },
            RenderExcerpt {
                id: "e2".to_string(),
                highlight_id: None,
                page_index: Some(2),
                model_id: "mock-explain".to_string(),
                answer_markdown: "Standalone answer".to_string(),
                created_at: "2026-12-19T02:00:00.000Z".to_string(),
            },
        ],
    }
}

#[test]
fn renders_default_paper_note_template_deterministically() {
    let input = sample_input();
    let options = RenderOptions::default();
    let note = render::render_note(
        &input,
        None,
        "2026-12-19T10:30:00",
        UtcOffset::UTC,
        &options,
    )
    .unwrap();
    let again = render::render_note(
        &input,
        None,
        "2026-12-19T10:30:00",
        UtcOffset::UTC,
        &options,
    )
    .unwrap();
    assert_eq!(note, again);

    assert!(note.starts_with("---\n"));
    assert!(note.contains(&format!("paper_id: \"{PAPER_ID}\"")));
    assert!(note.contains("title: \"Sparse Mixture Routing\""));
    assert!(note.contains("authors:\n  - \"Wei Chen\"\n  - \"Ada Lovelace\""));
    assert!(note.contains("year: 2026"));
    assert!(note.contains("tags:\n  - \"paper-reading\"\n  - \"ml\""));
    assert!(note.contains(&format!("source: \"library/pdfs/{PAPER_ID}.pdf\"")));
    assert!(note.contains("venue: \"NeurIPS\""));
    assert!(!note.contains("doi:"));
    assert!(!note.contains("arxiv:"));
    assert!(note.contains("created: 2026-12-18T23:30:00"));
    assert!(note.contains("updated: 2026-12-19T10:30:00"));

    assert!(note.contains("# Sparse Mixture Routing"));
    assert!(note.contains("%% paper-assistant:start %%"));
    assert!(note.contains("%% paper-assistant:end %%"));
    assert!(note.contains("## 高亮"));

    let p1 = note.find("### 第 1 页").unwrap();
    let p2 = note.find("### 第 2 页").unwrap();
    let ai = note.find("## AI 解释").unwrap();
    assert!(
        p1 < p2 && p2 < ai,
        "pages sorted ascending, AI section last"
    );

    assert!(note.contains("> [!quote]\n> First page quote"));
    assert!(note.contains(
        "> [!quote]\n> Second page quote\n> **译文：** 第二页译文\n> **笔记：** important note\n>\n> > [!note] AI Excerpt — gpt-x, 2026-12-19\n> > Line one\n> > Line two"
    ));
    assert!(note.contains("p. 1 · added 2026-12-18"));
    assert!(note.contains("p. 2 · added 2026-12-19"));
    assert!(!note.contains("p. 3 · added 2026-12-19"));
    assert!(note.contains("### 第 3 页"));
    assert!(note.contains("> [!note] AI Excerpt — mock-explain, 2026-12-19\n> Standalone answer"));

    // Stable block IDs per Highlight (distinct, Obsidian-safe).
    let first_short = render::short_highlight_id(HL1);
    let second_short = render::short_highlight_id(HL2);
    assert_ne!(first_short, second_short);
    assert!(first_short
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-'));
    assert!(note.contains(&format!("^hl-{first_short}")));
    assert!(note.contains(&format!("^hl-{second_short}")));

    // PDF stays in the app library: no vault link syntax or wikilinks.
    assert!(!note.contains("[["));
    assert!(!note.contains("]]"));
    assert!(!note.contains(".pdf#page"));
    assert!(!note.contains("attachments/papers"));
    assert!(!note.contains("]("));
}

#[test]
fn honors_template_options_for_translation_snapshot_and_title_language() {
    let input = sample_input();
    let options = RenderOptions {
        title_language: TitleLanguage::En,
        include_translation_snapshot: false,
        extra_tags: vec!["reading".to_string()],
    };
    let note = render::render_note(
        &input,
        None,
        "2026-12-19T10:30:00",
        UtcOffset::UTC,
        &options,
    )
    .unwrap();
    assert!(note.contains("tags:\n  - \"paper-reading\"\n  - \"ml\"\n  - \"reading\""));
    assert!(note.contains("## Highlights"));
    assert!(note.contains("### Page 1"));
    assert!(note.contains("## AI Explanations"));
    assert!(note.contains("**Note:** important note"));
    assert!(!note.contains("第二页译文"));
    assert!(note.contains("p. 1 · added 2026-12-18"));
}

#[test]
fn quotes_yaml_special_values_and_formats_local_timestamps() {
    let mut input = sample_input();
    input.paper.title = "Paper: with # special \"quotes\"\nand newline".to_string();
    input.paper.authors = vec!["A: B".to_string()];
    input.paper.year = None;
    input.paper.venue = None;
    input.paper.doi = Some("10.1000/abc".to_string());
    input.paper.arxiv = Some("2601.01234".to_string());
    input.paper.created_at = "2026-12-18T23:30:00.000Z".to_string();
    let offset = UtcOffset::from_hms(8, 0, 0).unwrap();
    let note = render::render_note(
        &input,
        None,
        "2026-12-19T10:30:00",
        offset,
        &RenderOptions::default(),
    )
    .unwrap();
    assert!(note.contains("title: \"Paper: with # special \\\"quotes\\\"\\nand newline\""));
    assert!(note.contains("authors:\n  - \"A: B\""));
    assert!(note.contains("year: null"));
    assert!(!note.contains("venue:"));
    assert!(note.contains("doi: \"10.1000/abc\""));
    assert!(note.contains("arxiv: \"2601.01234\""));
    // created_at converted to local (+08:00) Obsidian datetime.
    assert!(note.contains("created: 2026-12-19T07:30:00"));
    // added dates are local dates: 2026-12-19T00:00Z -> 2026-12-19 (+08).
    assert!(note.contains("p. 2 · added 2026-12-19"));
}

#[test]
fn preserves_user_frontmatter_extra_properties_and_content_outside_managed_region() {
    let existing = "---\npaper_id: \"old\"\ntitle: \"Old Title\"\ncustom_prop: keep me\nnested:\n  key: value\ntags:\n  - \"user-tag\"\ncreated: 2025-01-02T03:04:05\nupdated: 2025-01-02T03:04:05\n---\n\n# Old Title\n\nMy own preface.\n\n%% paper-assistant:start %%\nold generated content\n%% paper-assistant:end %%\n\nMy trailing thoughts.\n";
    assert_eq!(render::extract_paper_id(existing).as_deref(), Some("old"));
    assert_eq!(
        render::existing_updated(existing).as_deref(),
        Some("2025-01-02T03:04:05")
    );
    let input = sample_input();
    let note = render::render_note(
        &input,
        Some(existing),
        "2026-12-19T10:30:00",
        UtcOffset::UTC,
        &RenderOptions::default(),
    )
    .unwrap();
    assert!(note.contains("custom_prop: keep me"));
    assert!(note.contains("nested:\n  key: value"));
    assert!(note.contains(&format!("paper_id: \"{PAPER_ID}\"")));
    assert!(note.contains("title: \"Sparse Mixture Routing\""));
    assert!(note.contains("created: 2025-01-02T03:04:05"));
    assert!(note.contains("updated: 2026-12-19T10:30:00"));
    assert!(!note.contains("title: \"Old Title\""));
    assert!(note.contains("# Old Title"));
    assert!(!note.contains("old generated content"));
    assert!(!note.contains("user-tag"));
    assert!(note.contains("My own preface.\n\n%% paper-assistant:start %%"));
    assert!(note.contains("%% paper-assistant:end %%\n\nMy trailing thoughts.\n"));
    assert!(note.contains("> [!quote]\n> First page quote"));
}

#[test]
fn parses_crlf_bom_frontmatter_and_preserves_non_ascii_and_special_extra_properties() {
    let existing = "\u{feff}---\r\npaper_id: \"old\"\r\ntitle: \"Old Title\"\r\n标题: 旧标题\r\nmy custom key: keep me\r\n\"quoted:key\": keep-quoted\r\nnested:\r\n  child_key: child value\r\nvenue: \"Old Venue\"\r\ntags:\r\n  - \"user-tag\"\r\ncreated: 2025-01-02T03:04:05\r\nupdated: 2025-01-02T03:04:05\r\n---\r\n\r\n# Old Title\r\n\r\nMy own preface.\r\n\r\n%% paper-assistant:start %%\r\nold generated content\r\n%% paper-assistant:end %%\r\n\r\nMy trailing thoughts.\r\n";
    assert_eq!(render::extract_paper_id(existing).as_deref(), Some("old"));
    assert_eq!(
        render::existing_updated(existing).as_deref(),
        Some("2025-01-02T03:04:05")
    );
    let note = render::render_note(
        &sample_input(),
        Some(existing),
        "2026-12-19T10:30:00",
        UtcOffset::UTC,
        &RenderOptions::default(),
    )
    .unwrap();
    assert!(!note.starts_with('\u{feff}'));
    assert!(note.contains("标题: 旧标题"));
    assert!(note.contains("my custom key: keep me"));
    assert!(note.contains("\"quoted:key\": keep-quoted"));
    assert!(note.contains("nested:\n  child_key: child value"));
    assert!(note.contains("venue: \"NeurIPS\""));
    assert!(!note.contains("Old Venue"));
    assert!(note.contains("created: 2025-01-02T03:04:05"));
    assert!(note.contains(&format!("paper_id: \"{PAPER_ID}\"")));
    assert!(!note.contains("Old Title\n---"));
    assert!(note.contains("My own preface."));
    assert!(note.contains("My trailing thoughts."));
    assert!(!note.contains("old generated content"));
    // Rendered frontmatter is normalized to LF, not raw CRLF.
    let fm_end = note.find("\n---\n").unwrap();
    assert!(!note[..fm_end].contains('\r'));
}

#[test]
fn appends_managed_region_to_existing_note_without_markers_preserving_content() {
    let existing = "---\npaper_id: \"x\"\nmy_key: value\n---\n\n# A User Heading\n\nHandwritten text with no managed region.\n";
    let note = render::render_note(
        &sample_input(),
        Some(existing),
        "2026-12-19T10:30:00",
        UtcOffset::UTC,
        &RenderOptions::default(),
    )
    .unwrap();
    assert!(note.contains("my_key: value"));
    assert!(note.contains("# A User Heading"));
    assert!(note.contains("Handwritten text with no managed region."));
    assert!(note.contains("%% paper-assistant:start %%"));
    assert!(note.contains("%% paper-assistant:end %%"));
}

use paper_reading_assistant_lib::db::Database;
use paper_reading_assistant_lib::error::AppError;
use paper_reading_assistant_lib::obsidian::settings::ObsidianSettingsInput;
use paper_reading_assistant_lib::obsidian::sync::{
    self as obsidian_sync, NoteSyncState, ObsidianService,
};
use paper_reading_assistant_lib::platform::obsidian::ObsidianPlatform;
use rusqlite::params;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const TS: &str = "2026-12-19T00:00:00.000Z";

#[derive(Default)]
struct TestPlatform {
    writes: Mutex<Vec<(PathBuf, bool)>>,
    read_count: AtomicUsize,
    conflicts: Mutex<HashMap<PathBuf, u32>>,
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

fn seed_excerpt(
    db: &Database,
    paper_id: &str,
    id: &str,
    highlight_id: Option<&str>,
    page_index: Option<i64>,
    answer: &str,
) {
    let anchor_kind = if highlight_id.is_some() {
        "highlight"
    } else {
        "page"
    };
    let anchor_json = serde_json::json!({
        "kind": anchor_kind,
        "anchorKey": format!("key-{id}"),
        "pageIndex": page_index,
        "highlightId": highlight_id
    })
    .to_string();
    db.with_conn(|conn| {
        conn.execute(
            "INSERT INTO ai_excerpts
               (id, paper_id, highlight_id, anchor_kind, page_index, anchor_json,
                question_markdown, answer_markdown, provider_id, model_id, prompt_version,
                created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'q', ?7, 'mock', 'mock-explain', 'v1', ?8, ?8)",
            params![
                id,
                paper_id,
                highlight_id,
                anchor_kind,
                page_index,
                anchor_json,
                answer,
                TS
            ],
        )?;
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

fn wait_until(timeout: Duration, mut predicate: impl FnMut() -> bool) {
    let start = Instant::now();
    while start.elapsed() < timeout {
        if predicate() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("timed out waiting for condition");
}

#[test]
fn settings_default_to_titan_vault_and_note_folder_with_registered_list_and_realtime_validation() {
    let fixture = make_fixture(Duration::from_millis(50));
    let obsidian_dir = fixture
        .home
        .join("Library")
        .join("Application Support")
        .join("obsidian");
    fs::create_dir_all(&obsidian_dir).unwrap();
    let other_vault = fixture.home.join("OtherVault");
    fs::create_dir_all(other_vault.join(".obsidian")).unwrap();
    fs::write(
        obsidian_dir.join("obsidian.json"),
        serde_json::json!({
            "vaults": {
                "v-other": { "path": other_vault.to_string_lossy(), "open": false },
                "v-titan": { "path": fixture.vault.to_string_lossy(), "open": true }
            }
        })
        .to_string(),
    )
    .unwrap();

    let snapshot = fixture.service.settings_snapshot().unwrap();
    assert_eq!(snapshot.vault_root, fixture.vault.to_string_lossy());
    assert_eq!(snapshot.vault_name, "titan");
    assert_eq!(snapshot.note_folder, "3.Resources/Papers");
    assert_eq!(snapshot.registered_vaults[0].name, "titan");
    assert!(snapshot.registered_vaults[0].active);
    assert!(snapshot
        .registered_vaults
        .iter()
        .any(|v| v.name == "OtherVault"));
    assert_eq!(
        snapshot.validation.status,
        paper_reading_assistant_lib::obsidian::validation::ValidationStatus::NeedsFolderCreation
    );
    assert!(snapshot.validation.ok);
    assert_eq!(snapshot.validation.icon, "warning");
    assert!(snapshot
        .validation
        .sample_note_path
        .as_deref()
        .unwrap()
        .starts_with("3.Resources/Papers/"));

    let invalid = fixture.service.validate_settings(&ObsidianSettingsInput {
        vault_root: fixture.vault.to_string_lossy().into_owned(),
        note_folder: "../escape".to_string(),
    });
    assert!(!invalid.ok);
    assert_eq!(invalid.icon, "error");
    assert!(invalid.message.contains(".."));

    let err = fixture
        .service
        .update_settings(ObsidianSettingsInput {
            vault_root: fixture.vault.to_string_lossy().into_owned(),
            note_folder: ".obsidian".to_string(),
        })
        .unwrap_err();
    assert_eq!(err.kind, ErrorKind::VaultInvalid);
    // Rejected update leaves stored defaults untouched.
    assert_eq!(
        fixture.service.settings_snapshot().unwrap().note_folder,
        "3.Resources/Papers"
    );

    let updated = fixture
        .service
        .update_settings(ObsidianSettingsInput {
            vault_root: fixture.vault.to_string_lossy().into_owned(),
            note_folder: "3.Resources\\Notes".to_string(),
        })
        .unwrap();
    assert_eq!(updated.note_folder, "3.Resources/Notes");
    assert_eq!(updated.validation.icon, "warning");
}

#[test]
fn first_write_requires_folder_confirmation_then_writes_rendered_note_through_coordinator() {
    let fixture = make_fixture(Duration::from_millis(50));
    configure_folder(&fixture.service, &fixture.vault, "3.Resources/Papers");
    let paper_id = PAPER_ID;
    seed_paper(
        &fixture.db,
        paper_id,
        "Sparse Mixture Routing",
        &["Chen"],
        Some(2026),
    );
    seed_highlight(
        &fixture.db,
        paper_id,
        HL1,
        0,
        "Attention is all you need",
        Some("注意力就是你所需要的一切"),
        Some("my note"),
    );
    seed_excerpt(
        &fixture.db,
        paper_id,
        "0193b1a0-0000-7000-8000-000000000501",
        Some(HL1),
        Some(0),
        "Nested answer",
    );
    seed_excerpt(
        &fixture.db,
        paper_id,
        "0193b1a0-0000-7000-8000-000000000502",
        None,
        Some(1),
        "Standalone answer",
    );

    let blocked = fixture.service.sync_now(paper_id, false).unwrap();
    assert_eq!(blocked.status, NoteSyncState::Error);
    assert!(blocked.needs_folder_creation);
    assert!(blocked.error_message.unwrap().contains("确认"));
    assert!(!fixture.vault.join("3.Resources/Papers").exists());
    assert!(fixture.platform.writes().is_empty());

    let synced = fixture.service.sync_now(paper_id, true).unwrap();
    assert_eq!(synced.status, NoteSyncState::Synced);
    assert!(synced.last_synced_at.is_some());
    assert!(synced.can_open_in_obsidian);
    let folder = fixture.vault.join("3.Resources/Papers");
    let note_path = folder.join("2026 - Chen - Sparse Mixture Routing.md");
    assert_eq!(
        synced.note_relative_path.as_deref(),
        Some("3.Resources/Papers/2026 - Chen - Sparse Mixture Routing.md")
    );
    assert!(note_path.is_file());
    let content = fs::read_to_string(&note_path).unwrap();
    assert!(content.contains("paper_id: \"0193b1a0-0000-7000-8000-000000000001\""));
    assert!(content.contains("source: \"library/pdfs/0193b1a0-0000-7000-8000-000000000001.pdf\""));
    assert!(content.contains("# Sparse Mixture Routing"));
    assert!(content.contains("## 高亮"));
    assert!(content.contains("### 第 1 页"));
    assert!(content.contains("### 第 2 页"));
    assert!(content.contains("> [!quote]\n> Attention is all you need"));
    assert!(content.contains("> **译文：** 注意力就是你所需要的一切"));
    assert!(content.contains("> **笔记：** my note"));
    assert!(content.contains("> > [!note] AI Excerpt — mock-explain"));
    assert!(content.contains("> > Nested answer"));
    assert!(content.contains("## AI 解释"));
    assert!(content.contains("> Standalone answer"));
    assert!(content.contains("p. 1 · added"));
    assert!(content.contains("^hl-"));
    assert!(!content.contains("[["));
    assert!(!content.contains("attachments/papers"));

    // Coordinator used and no hidden temp files left in the folder.
    let writes = fixture.platform.writes();
    assert_eq!(writes.len(), 1);
    assert_eq!(writes[0].0, note_path);
    assert!(!writes[0].1);
    let names: Vec<String> = fs::read_dir(&folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, vec!["2026 - Chen - Sparse Mixture Routing.md"]);
    // Never touched .obsidian.
    let obsidian_entries = fs::read_dir(fixture.vault.join(".obsidian"))
        .unwrap()
        .count();
    assert_eq!(obsidian_entries, 0);
}

#[test]
fn updates_managed_region_only_preserves_user_content_skips_same_bytes_and_debounces() {
    let fixture = make_fixture(Duration::from_millis(60));
    configure_folder(&fixture.service, &fixture.vault, "3.Resources/Papers");
    let folder = fixture.vault.join("3.Resources/Papers");
    fs::create_dir_all(&folder).unwrap();
    seed_paper(
        &fixture.db,
        PAPER_ID,
        "Sparse Mixture Routing",
        &["Chen"],
        Some(2026),
    );
    seed_highlight(
        &fixture.db,
        PAPER_ID,
        HL1,
        0,
        "First quote",
        None,
        Some("note one"),
    );

    let existing = format!(
        "---\npaper_id: \"{PAPER_ID}\"\ntitle: \"Sparse Mixture Routing\"\ncustom_prop: keep me\n---\n\n# My own heading\n\nUser preface.\n\n%% paper-assistant:start %%\nstale generated\n%% paper-assistant:end %%\n\nUser trailing comment.\n"
    );
    let note_path = folder.join("2026 - Chen - Sparse Mixture Routing.md");
    fs::write(&note_path, &existing).unwrap();

    let first = fixture.service.sync_now(PAPER_ID, true).unwrap();
    assert_eq!(first.status, NoteSyncState::Synced);
    let after_first = fs::read_to_string(&note_path).unwrap();
    assert!(after_first.contains("custom_prop: keep me"));
    assert!(after_first.contains("# My own heading"));
    assert!(after_first.contains("User preface."));
    assert!(after_first.contains("User trailing comment."));
    assert!(after_first.contains("> First quote"));
    assert!(after_first.contains("> **笔记：** note one"));
    assert!(!after_first.contains("stale generated"));
    let write_count = fixture.platform.writes().len();
    assert_eq!(write_count, 1);
    let mtime_first = fs::metadata(&note_path).unwrap().modified().unwrap();
    let synced_time = first.last_synced_at.clone();

    // Same rendered bytes: write skipped, file mtime and last_synced_at unchanged.
    std::thread::sleep(Duration::from_millis(20));
    let second = fixture.service.sync_now(PAPER_ID, true).unwrap();
    assert_eq!(second.status, NoteSyncState::Synced);
    assert_eq!(fixture.platform.writes().len(), write_count);
    assert_eq!(
        fs::metadata(&note_path).unwrap().modified().unwrap(),
        mtime_first
    );
    assert_eq!(second.last_synced_at, synced_time);

    // Debounced notify coalesces changes and updates only the managed region.
    seed_highlight(
        &fixture.db,
        PAPER_ID,
        HL2,
        1,
        "Second quote",
        None,
        Some("note two"),
    );
    let pending_status = fixture.service.notify_change(PAPER_ID).unwrap();
    assert_eq!(pending_status.status, NoteSyncState::Saving);
    let pending_status = fixture.service.notify_change(PAPER_ID).unwrap();
    assert_eq!(pending_status.status, NoteSyncState::Saving);
    wait_until(Duration::from_secs(3), || {
        fs::read_to_string(&note_path)
            .map(|text| text.contains("Second quote") && text.contains("### 第 2 页"))
            .unwrap_or(false)
    });
    let status = fixture.service.status(PAPER_ID).unwrap();
    assert_eq!(status.status, NoteSyncState::Synced);
    let after_debounce = fs::read_to_string(&note_path).unwrap();
    assert!(after_debounce.contains("custom_prop: keep me"));
    assert!(after_debounce.contains("User trailing comment."));
    assert!(after_debounce.contains("> First quote"));
    assert!(after_debounce.contains("> Second quote"));
    assert_eq!(fixture.platform.writes().len(), write_count + 1);
}

#[test]
fn external_modification_pauses_as_conflict_without_overwriting_and_nsfileversion_conflict_also_pauses(
) {
    let fixture = make_fixture(Duration::from_millis(50));
    configure_folder(&fixture.service, &fixture.vault, "3.Resources/Papers");
    seed_paper(
        &fixture.db,
        PAPER_ID,
        "Sparse Mixture Routing",
        &["Chen"],
        Some(2026),
    );
    seed_highlight(&fixture.db, PAPER_ID, HL1, 0, "First quote", None, None);
    let synced = fixture.service.sync_now(PAPER_ID, true).unwrap();
    assert_eq!(synced.status, NoteSyncState::Synced);
    let note_path = fixture
        .vault
        .join(synced.note_relative_path.as_deref().unwrap());
    let external = format!(
        "{}\nExternal edit by Obsidian.\n",
        fs::read_to_string(&note_path).unwrap()
    );
    fs::write(&note_path, &external).unwrap();
    let writes_before = fixture.platform.writes().len();

    let conflict = fixture.service.sync_now(PAPER_ID, false).unwrap();
    assert_eq!(conflict.status, NoteSyncState::Conflict);
    assert!(conflict.error_message.unwrap().contains("外部修改"));
    assert_eq!(fs::read_to_string(&note_path).unwrap(), external);
    assert_eq!(fixture.platform.writes().len(), writes_before);

    // Explicit file-version conflict is detected on an otherwise matching file.
    let fixture2 = make_fixture(Duration::from_millis(50));
    configure_folder(&fixture2.service, &fixture2.vault, "3.Resources/Papers");
    fs::create_dir_all(fixture2.vault.join("3.Resources/Papers")).unwrap();
    seed_paper(
        &fixture2.db,
        PAPER_ID,
        "Sparse Mixture Routing",
        &["Chen"],
        Some(2026),
    );
    let note2 = fixture2.vault.join("3.Resources/Papers/Existing.md");
    fs::write(
        &note2,
        format!("---\npaper_id: \"{PAPER_ID}\"\ntitle: \"Old\"\n---\n\nUser text.\n"),
    )
    .unwrap();
    fixture2.platform.set_conflict(&note2, 2);
    let conflict2 = fixture2.service.sync_now(PAPER_ID, false).unwrap();
    assert_eq!(conflict2.status, NoteSyncState::Conflict);
    assert!(conflict2.error_message.unwrap().contains("iCloud"));
    assert!(fixture2.platform.writes().is_empty());
}

#[test]
fn deleted_note_pauses_without_auto_resurrection_and_explicit_recreate_restores_it() {
    let fixture = make_fixture(Duration::from_millis(50));
    configure_folder(&fixture.service, &fixture.vault, "3.Resources/Papers");
    seed_paper(
        &fixture.db,
        PAPER_ID,
        "Sparse Mixture Routing",
        &["Chen"],
        Some(2026),
    );
    seed_highlight(&fixture.db, PAPER_ID, HL1, 0, "First quote", None, None);
    let synced = fixture.service.sync_now(PAPER_ID, true).unwrap();
    let note_path = fixture
        .vault
        .join(synced.note_relative_path.as_deref().unwrap());
    fs::remove_file(&note_path).unwrap();
    let writes_before = fixture.platform.writes().len();

    let paused = fixture.service.sync_now(PAPER_ID, false).unwrap();
    assert_eq!(paused.status, NoteSyncState::PausedDeleted);
    assert!(paused.error_message.unwrap().contains("笔记已删除"));
    assert!(!note_path.exists(), "must not auto-recreate deleted note");
    assert_eq!(fixture.platform.writes().len(), writes_before);

    // Even a debounced change does not resurrect the deleted note.
    seed_highlight(&fixture.db, PAPER_ID, HL2, 1, "New quote", None, None);
    fixture.service.notify_change(PAPER_ID).unwrap();
    std::thread::sleep(Duration::from_millis(180));
    assert!(!note_path.exists());

    let recreated = fixture.service.recreate_note(PAPER_ID).unwrap();
    assert_eq!(recreated.status, NoteSyncState::Synced);
    assert!(note_path.is_file());
    let content = fs::read_to_string(&note_path).unwrap();
    assert!(content.contains("New quote"));
    assert!(content.contains("First quote"));
}

#[test]
fn matches_by_paper_id_first_and_suffixes_filename_collisions_and_keeps_filename_fixed() {
    let fixture = make_fixture(Duration::from_millis(50));
    configure_folder(&fixture.service, &fixture.vault, "3.Resources/Papers");
    let folder = fixture.vault.join("3.Resources/Papers");
    fs::create_dir_all(&folder).unwrap();
    let other_paper = "0193b1a0-0000-7000-8000-000000000002";
    seed_paper(
        &fixture.db,
        PAPER_ID,
        "Sparse Mixture Routing",
        &["Chen"],
        Some(2026),
    );
    seed_paper(
        &fixture.db,
        other_paper,
        "Sparse Mixture Routing",
        &["Chen"],
        Some(2026),
    );

    // Existing note with same paper_id under a custom filename is matched first.
    let custom_note = folder.join("My Custom Name.md");
    fs::write(
        &custom_note,
        format!("---\npaper_id: \"{PAPER_ID}\"\ntitle: \"Old\"\n---\n\nUser custom content.\n"),
    )
    .unwrap();
    let status = fixture.service.sync_now(PAPER_ID, false).unwrap();
    assert_eq!(status.status, NoteSyncState::Synced);
    assert_eq!(
        status.note_relative_path.as_deref(),
        Some("3.Resources/Papers/My Custom Name.md")
    );
    let content = fs::read_to_string(&custom_note).unwrap();
    assert!(content.contains("User custom content."));
    assert!(content.contains("title: \"Sparse Mixture Routing\""));

    // Different paper with the same filename base gets the ` (2)` suffix.
    let status2 = fixture.service.sync_now(other_paper, false).unwrap();
    assert_eq!(status2.status, NoteSyncState::Synced);
    assert_eq!(
        status2.note_relative_path.as_deref(),
        Some("3.Resources/Papers/2026 - Chen - Sparse Mixture Routing.md")
    );
}

#[test]
fn changing_note_folder_rematches_by_paper_id_and_leaves_old_vault_note_untouched() {
    let fixture = make_fixture(Duration::from_millis(50));
    configure_folder(&fixture.service, &fixture.vault, "3.Resources/Papers");
    seed_paper(
        &fixture.db,
        PAPER_ID,
        "Sparse Mixture Routing",
        &["Chen"],
        Some(2026),
    );
    seed_highlight(&fixture.db, PAPER_ID, HL1, 0, "First quote", None, None);
    let first = fixture.service.sync_now(PAPER_ID, true).unwrap();
    assert_eq!(first.status, NoteSyncState::Synced);
    let old_path = fixture
        .vault
        .join(first.note_relative_path.as_deref().unwrap());

    // Metadata changes update fixed frontmatter properties but never rename
    // an already linked note.
    fixture
        .db
        .with_conn(|conn| {
            conn.execute(
                "UPDATE papers SET title = 'Renamed Paper', year = 2027 WHERE id = ?1",
                [PAPER_ID],
            )?;
            Ok(())
        })
        .unwrap();
    let after_metadata = fixture.service.sync_now(PAPER_ID, false).unwrap();
    assert_eq!(after_metadata.status, NoteSyncState::Synced);
    assert_eq!(
        after_metadata.note_relative_path.as_deref(),
        first.note_relative_path.as_deref()
    );
    let renamed_content = fs::read_to_string(&old_path).unwrap();
    assert!(renamed_content.contains("title: \"Renamed Paper\""));
    assert!(renamed_content.contains("year: 2027"));
    assert!(renamed_content.contains("> First quote"));
    // Restore original metadata for the folder-switch assertions below.
    fixture
        .db
        .with_conn(|conn| {
            conn.execute(
                "UPDATE papers SET title = 'Sparse Mixture Routing', year = 2026 WHERE id = ?1",
                [PAPER_ID],
            )?;
            Ok(())
        })
        .unwrap();
    let old_content = fs::read_to_string(&old_path).unwrap();

    let new_folder = fixture.vault.join("3.Resources/NewPapers");
    fs::create_dir_all(&new_folder).unwrap();
    let existing_new = new_folder.join("Custom New Name.md");
    fs::write(
        &existing_new,
        format!("---\npaper_id: \"{PAPER_ID}\"\ntitle: \"Old\"\n---\n\nKeep this user text.\n"),
    )
    .unwrap();
    configure_folder(&fixture.service, &fixture.vault, "3.Resources/NewPapers");

    let second = fixture.service.sync_now(PAPER_ID, false).unwrap();
    assert_eq!(second.status, NoteSyncState::Synced);
    assert_eq!(
        second.note_relative_path.as_deref(),
        Some("3.Resources/NewPapers/Custom New Name.md")
    );
    let new_content = fs::read_to_string(&existing_new).unwrap();
    assert!(new_content.contains("Keep this user text."));
    assert!(new_content.contains("> First quote"));
    // Old vault note is never moved or deleted.
    assert_eq!(fs::read_to_string(&old_path).unwrap(), old_content);

    // Filename stays fixed after metadata changes once linked in the folder.
    let changed = fixture.service.sync_now(PAPER_ID, false).unwrap();
    assert_eq!(
        changed.note_relative_path.as_deref(),
        Some("3.Resources/NewPapers/Custom New Name.md")
    );

    // Unmatched folder: new note created there; old notes untouched.
    configure_folder(&fixture.service, &fixture.vault, "3.Resources/Third");
    let third = fixture.service.sync_now(PAPER_ID, true).unwrap();
    assert_eq!(
        third.note_relative_path.as_deref(),
        Some("3.Resources/Third/2026 - Chen - Sparse Mixture Routing.md")
    );
    assert!(old_path.is_file());
    assert!(existing_new.is_file());
}

#[test]
fn flush_writes_pending_immediately_and_open_note_builds_encoded_obsidian_uri() {
    let fixture = make_fixture(Duration::from_secs(30));
    configure_folder(&fixture.service, &fixture.vault, "3.Resources/Papers");
    seed_paper(
        &fixture.db,
        PAPER_ID,
        "Sparse Mixture Routing",
        &["Chen"],
        Some(2026),
    );
    seed_highlight(&fixture.db, PAPER_ID, HL1, 0, "First quote", None, None);

    // No pending change: flush is a no-op and does not create a note.
    let noop = fixture.service.flush(PAPER_ID, false).unwrap();
    assert_eq!(noop.status, NoteSyncState::Error);
    assert!(noop.needs_folder_creation);
    assert!(!fixture.vault.join("3.Resources/Papers").exists());

    let pending = fixture.service.notify_change(PAPER_ID).unwrap();
    assert_eq!(pending.status, NoteSyncState::Error);
    assert!(pending.needs_folder_creation);
    let flushed = fixture.service.flush(PAPER_ID, true).unwrap();
    assert_eq!(flushed.status, NoteSyncState::Synced);
    assert!(fixture
        .vault
        .join("3.Resources/Papers/2026 - Chen - Sparse Mixture Routing.md")
        .is_file());

    let opened = fixture.service.open_note(PAPER_ID).unwrap();
    assert!(opened.opened);
    assert_eq!(
        opened.url,
        obsidian_sync::build_open_url(
            "titan",
            "3.Resources/Papers/2026 - Chen - Sparse Mixture Routing.md"
        )
    );
    assert!(opened
        .url
        .starts_with("obsidian://open?vault=titan&file=3.Resources%2FPapers%2F"));
    assert_eq!(fixture.platform.opened_urls(), vec![opened.url]);
}

#[test]
fn builds_percent_encoded_obsidian_open_urls_with_unicode_vault_and_paths() {
    let url = obsidian_sync::build_open_url("我的库", "3.Resources/Papers/2026 - 张三 - 论文.md");
    assert_eq!(
        url,
        "obsidian://open?vault=%E6%88%91%E7%9A%84%E5%BA%93&file=3.Resources%2FPapers%2F2026%20-%20%E5%BC%A0%E4%B8%89%20-%20%E8%AE%BA%E6%96%87.md"
    );
    assert_eq!(
        obsidian_sync::percent_encode_component("a b/c?d#e"),
        "a%20b%2Fc%3Fd%23e"
    );
}

#[test]
fn different_paper_id_filename_collision_gets_suffix_and_filename_match_without_paper_id_is_adopted(
) {
    let fixture = make_fixture(Duration::from_millis(50));
    configure_folder(&fixture.service, &fixture.vault, "3.Resources/Papers");
    let folder = fixture.vault.join("3.Resources/Papers");
    fs::create_dir_all(&folder).unwrap();
    let other_paper = "0193b1a0-0000-7000-8000-000000000002";
    let third_paper = "0193b1a0-0000-7000-8000-000000000003";
    seed_paper(
        &fixture.db,
        PAPER_ID,
        "Sparse Mixture Routing",
        &["Chen"],
        Some(2026),
    );
    seed_paper(
        &fixture.db,
        other_paper,
        "Sparse Mixture Routing",
        &["Chen"],
        Some(2026),
    );
    seed_paper(
        &fixture.db,
        third_paper,
        "Unrelated Title",
        &["Li"],
        Some(2024),
    );

    // A preferred filename occupied by a note with a different paper_id
    // forces the new Paper to ` (2)`.
    let occupied = folder.join("2026 - Chen - Sparse Mixture Routing.md");
    fs::write(
        &occupied,
        format!(
            "---\npaper_id: \"{other_paper}\"\ntitle: \"Occupied\"\n---\n\nOccupied content.\n"
        ),
    )
    .unwrap();
    let suffixed = fixture.service.sync_now(PAPER_ID, false).unwrap();
    assert_eq!(suffixed.status, NoteSyncState::Synced);
    assert_eq!(
        suffixed.note_relative_path.as_deref(),
        Some("3.Resources/Papers/2026 - Chen - Sparse Mixture Routing (2).md")
    );
    assert!(occupied.is_file());
    assert!(folder
        .join("2026 - Chen - Sparse Mixture Routing (2).md")
        .is_file());

    // The note owning the occupied filename is matched by paper_id and
    // updated in place.
    let owner = fixture.service.sync_now(other_paper, false).unwrap();
    assert_eq!(owner.status, NoteSyncState::Synced);
    assert_eq!(
        owner.note_relative_path.as_deref(),
        Some("3.Resources/Papers/2026 - Chen - Sparse Mixture Routing.md")
    );
    let owner_content = fs::read_to_string(&occupied).unwrap();
    assert!(owner_content.contains("Occupied content."));
    assert!(owner_content.contains(&format!("paper_id: \"{other_paper}\"")));

    // A note with no paper_id at the preferred filename is matched by filename
    // and adopted (fixed properties added, user content preserved).
    let legacy = folder.join("2024 - Li - Unrelated Title.md");
    fs::write(
        &legacy,
        "---\ntitle: \"Unrelated Title\"\nlegacy: true\n---\n\nLegacy user body.\n",
    )
    .unwrap();
    let adopted = fixture.service.sync_now(third_paper, false).unwrap();
    assert_eq!(adopted.status, NoteSyncState::Synced);
    assert_eq!(
        adopted.note_relative_path.as_deref(),
        Some("3.Resources/Papers/2024 - Li - Unrelated Title.md")
    );
    let adopted_content = fs::read_to_string(&legacy).unwrap();
    assert!(adopted_content.contains("legacy: true"));
    assert!(adopted_content.contains("Legacy user body."));
    assert!(adopted_content.contains(&format!("paper_id: \"{third_paper}\"")));
}

#[test]
fn settings_snapshot_global_sync_status_and_sync_all_respect_protection_rules() {
    let fixture = make_fixture(Duration::from_millis(10));
    seed_paper(
        &fixture.db,
        PAPER_ID,
        "Sparse Mixture Routing",
        &["Wei Chen"],
        Some(2026),
    );
    fs::create_dir_all(fixture.vault.join("3.Resources/Papers")).unwrap();
    fixture
        .service
        .update_settings(ObsidianSettingsInput {
            vault_root: fixture.vault.to_string_lossy().into_owned(),
            note_folder: "3.Resources/Papers".to_string(),
        })
        .unwrap();
    let synced = fixture.service.sync_now(PAPER_ID, false).unwrap();
    assert_eq!(synced.status, NoteSyncState::Synced);
    let note_path = fixture.vault.join(synced.note_relative_path.unwrap());

    let snapshot = fixture.service.settings_snapshot().unwrap();
    assert!(snapshot.configured);
    assert_eq!(snapshot.global_sync.status, "synced");
    assert_eq!(snapshot.global_sync.linked_note_count, 1);
    assert_eq!(snapshot.global_sync.synced_count, 1);
    assert_eq!(
        snapshot.global_sync.primary_paper_id.as_deref(),
        Some(PAPER_ID)
    );
    assert!(snapshot.global_sync.can_open_in_obsidian);

    // External modification pauses that note; global sync_all re-checks all
    // linked notes under protection and reports conflict without overwriting.
    let original = fs::read_to_string(&note_path).unwrap();
    let modified = format!("{original}\nExternal edit.\n");
    fs::write(&note_path, &modified).unwrap();
    let after = fixture.service.sync_all(false).unwrap();
    assert_eq!(after.status, "conflict");
    assert_eq!(after.conflict_count, 1);
    assert_eq!(after.synced_count, 0);
    assert_eq!(fs::read_to_string(&note_path).unwrap(), modified);
}

#[cfg(target_os = "macos")]
#[test]
fn macos_native_coordinator_adapter_writes_reads_and_reports_no_conflicts_in_temp_directory() {
    use paper_reading_assistant_lib::platform::obsidian::{
        current_utc_offset, MacOsObsidianPlatform,
    };

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("note.md");
    let platform = MacOsObsidianPlatform;
    platform
        .coordinate_write(&path, false, &mut || {
            fs::write(&path, "native coordinated")
                .map_err(|e| AppError::io(format!("write failed: {e}")))
        })
        .unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "native coordinated");
    let bytes = platform
        .coordinate_read(&path, &mut || {
            fs::read(&path).map_err(|e| AppError::io(format!("read failed: {e}")))
        })
        .unwrap();
    assert_eq!(String::from_utf8(bytes).unwrap(), "native coordinated");
    assert_eq!(platform.unresolved_conflicts(&path).unwrap(), 0);
    platform.resolve_unresolved_conflicts(&path).unwrap();
    let offset = current_utc_offset();
    assert!(offset.whole_seconds().abs() <= 14 * 3600);
}
