//! Replace PDF and delete Paper contract tests (ticket 15, AC-LIB-06/07).
//!
//! All filesystem and Obsidian tests use fresh temporary directories; the
//! user's real Obsidian vault is never read or written.

use lopdf::{dictionary, Document, Object};
use paper_reading_assistant_lib::annotations::{
    self, CreateHighlightRequest, SetHighlightNoteRequest,
};
use paper_reading_assistant_lib::error::ErrorKind;
use paper_reading_assistant_lib::library::{
    self, CommitReplacementRequest, DeletePaperOutcome, ImportOutcome, ImportPaperRequest,
    ImportPreparation, PaperMetadata, PaperSummary, ReplacementOutcome, StageReplacementRequest,
};
use paper_reading_assistant_lib::obsidian::settings::ObsidianSettingsInput;
use paper_reading_assistant_lib::obsidian::sync::{NoteSyncState, ObsidianService};
use paper_reading_assistant_lib::platform::obsidian::PortableObsidianPlatform;
use paper_reading_assistant_lib::platform::paths::AppPaths;
use paper_reading_assistant_lib::state::AppState;
use paper_reading_assistant_lib::text_cache;
use paper_reading_assistant_lib::translation::{store_translation, TranslationCacheKey};
use rusqlite::params;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

const PNG_MAGIC: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];

fn write_pdf(path: &Path, pages: usize, title: &str) {
    let mut doc = Document::with_version("1.7");
    let pages_id = doc.new_object_id();
    let mut kids = Vec::new();
    for _ in 0..pages {
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
        });
        kids.push(page_id.into());
    }
    doc.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => kids,
            "Count" => pages as i64,
        }),
    );
    let catalog_id = doc.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id,
    });
    doc.trailer.set("Root", catalog_id);
    let info_id = doc.add_object(dictionary! {
        "Title" => Object::string_literal(title),
        "Author" => Object::string_literal("Ada Lovelace"),
    });
    doc.trailer.set("Info", info_id);
    doc.save(path).unwrap();
}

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

fn metadata(title: &str) -> PaperMetadata {
    PaperMetadata {
        title: title.to_string(),
        authors: vec!["Ada Lovelace".into()],
        year: Some(2024),
        venue: Some("Proceedings".into()),
        doi: None,
        arxiv: None,
    }
}

fn import_paper(state: &AppState, source: &Path, title: &str) -> PaperSummary {
    let draft = match library::prepare_import(&state.db, &state.paths, source).unwrap() {
        ImportPreparation::Draft { draft } => draft,
        ImportPreparation::Duplicate { .. } => panic!("expected draft"),
    };
    match library::import_paper(
        &state.db,
        &state.paths,
        &ImportPaperRequest {
            source_path: draft.source_path,
            expected_sha256: Some(draft.sha256),
            metadata: metadata(title),
        },
    )
    .unwrap()
    {
        ImportOutcome::Imported { paper } => paper,
        ImportOutcome::Duplicate { .. } => panic!("expected import"),
    }
}

fn paper_file(state: &AppState, paper_id: &str) -> (String, String, String, i64, Option<i64>, String) {
    state
        .db
        .with_conn(|conn| {
            let row = conn.query_row(
                "SELECT sha256, relative_path, original_filename, byte_size, page_count, imported_at
                 FROM paper_files WHERE paper_id = ?1",
                [paper_id],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                    ))
                },
            )?;
            Ok(row)
        })
        .unwrap()
}

fn row_count(state: &AppState, table: &str, paper_id: &str) -> i64 {
    let sql = if table == "papers" {
        "SELECT COUNT(*) FROM papers WHERE id = ?1".to_string()
    } else {
        format!("SELECT COUNT(*) FROM {table} WHERE paper_id = ?1")
    };
    state
        .db
        .with_conn(|conn| {
            let count: i64 = conn.query_row(&sql, [paper_id], |row| row.get(0))?;
            Ok(count)
        })
        .unwrap()
}

fn highlight_count(state: &AppState, paper_id: &str) -> i64 {
    state
        .db
        .with_conn(|conn| {
            let count: i64 = conn.query_row(
                "SELECT COUNT(*) FROM highlights WHERE paper_id = ?1",
                [paper_id],
                |row| row.get(0),
            )?;
            Ok(count)
        })
        .unwrap()
}

fn old_model() -> Value {
    json!({
        "schemaVersion": 1,
        "pipelineVersion": "text-blocks-v1",
        "scannedPages": [],
        "pages": [{
            "pageIndex": 0,
            "isScanned": false,
            "width": 612.0,
            "height": 792.0,
            "blocks": [{
                "id": "p0-b0-aaaaaaaaaaaaaaaa",
                "pageIndex": 0,
                "blockIndex": 0,
                "kind": "body",
                "confidence": 0.9,
                "text": "Old text Attention is all you need and Missing old phrase.",
                "bbox": [0.1, 0.6, 0.9, 0.7],
                "column": 0,
                "lineCount": 1,
                "translatable": true,
                "skipReason": null
            }]
        }]
    })
}

fn new_model() -> Value {
    json!({
        "schemaVersion": 1,
        "pipelineVersion": "text-blocks-v1",
        "scannedPages": [1],
        "pages": [{
            "pageIndex": 0,
            "isScanned": false,
            "width": 612.0,
            "height": 792.0,
            "blocks": [
                {
                    "id": "p0-b0-bbbbbbbbbbbbbbbb",
                    "pageIndex": 0,
                    "blockIndex": 0,
                    "kind": "body",
                    "confidence": 0.9,
                    "text": "Intro paragraph.",
                    "bbox": [0.1, 0.8, 0.9, 0.85],
                    "column": 0,
                    "lineCount": 1,
                    "translatable": true,
                    "skipReason": null
                },
                {
                    "id": "p0-b1-cccccccccccccccc",
                    "pageIndex": 0,
                    "blockIndex": 1,
                    "kind": "body",
                    "confidence": 0.9,
                    "text": "Attention is all you need in the new paper.",
                    "bbox": [0.1, 0.7, 0.9, 0.75],
                    "column": 0,
                    "lineCount": 1,
                    "translatable": true,
                    "skipReason": null
                }
            ]
        }, {
            "pageIndex": 1,
            "isScanned": true,
            "width": 612.0,
            "height": 792.0,
            "blocks": []
        }]
    })
}

fn seed_translation(state: &AppState, paper_id: &str, sha: &str, block_id: &str) {
    state
        .db
        .with_conn(|conn| {
            store_translation(
                conn,
                paper_id,
                0,
                &TranslationCacheKey {
                    file_sha256: sha.to_string(),
                    block_id: block_id.to_string(),
                    source_text_hash: "source-hash".to_string(),
                    source_language: "en".to_string(),
                    target_language: "zh-CN".to_string(),
                    provider_id: "mock".to_string(),
                    model_id: "mock-fast".to_string(),
                    prompt_version: "translation-v1".to_string(),
                    glossary_version: String::new(),
                },
                "旧译文",
            )?;
            Ok(())
        })
        .unwrap();
}

fn create_highlight(
    state: &AppState,
    paper_id: &str,
    start: i64,
    end: i64,
    quote: &str,
    color: &str,
) -> String {
    let snapshot = annotations::create_highlight(
        &state.db,
        &state.annotations,
        &CreateHighlightRequest {
            paper_id: paper_id.to_string(),
            page_index: 0,
            text_start: start,
            text_end: end,
            quote_exact: quote.to_string(),
            quote_prefix: Some("old prefix ".to_string()),
            quote_suffix: Some(" old suffix".to_string()),
            rects: vec![[0.1, 0.55, 0.5, 0.6]],
            color_key: color.to_string(),
            translation_snapshot: Some("旧译文快照".to_string()),
        },
    )
    .unwrap();
    snapshot
        .highlights
        .iter()
        .find(|item| item.text_start == start && item.text_end == end)
        .unwrap()
        .id
        .clone()
}

fn seed_replacement_setup(
    state: &AppState,
    dir: &Path,
) -> (PaperSummary, String, PathBuf, Vec<u8>, String, String) {
    let old_source = dir.join("old-paper.pdf");
    write_pdf(&old_source, 1, "Old Paper");
    let paper = import_paper(state, &old_source, "Keep This Title");
    let (old_sha, _relative, _filename, _size, _page_count, _imported) =
        paper_file(state, &paper.id);
    let old_pdf_path = state.paths.pdfs_dir().join(format!("{}.pdf", paper.id));
    let old_bytes = fs::read(&old_pdf_path).unwrap();

    text_cache::save_text_model(&state.db, &state.paths, &paper.id, &old_model()).unwrap();
    text_cache::save_thumbnail(
        &state.db,
        &state.paths,
        &paper.id,
        &[PNG_MAGIC.as_slice(), b"old-thumb"].concat(),
    )
    .unwrap();
    seed_translation(state, &paper.id, &old_sha, "p0-b0-aaaaaaaaaaaaaaaa");

    let high = create_highlight(
        state,
        &paper.id,
        5,
        28,
        "Attention is all you need",
        "yellow",
    );
    annotations::set_highlight_note(
        &state.db,
        &state.annotations,
        &SetHighlightNoteRequest {
            paper_id: paper.id.clone(),
            highlight_id: high.clone(),
            body_markdown: "保留的笔记".to_string(),
        },
    )
    .unwrap();
    let missing = create_highlight(
        state,
        &paper.id,
        35,
        51,
        "Missing old phrase",
        "blue",
    );
    annotations::set_highlight_note(
        &state.db,
        &state.annotations,
        &SetHighlightNoteRequest {
            paper_id: paper.id.clone(),
            highlight_id: missing.clone(),
            body_markdown: "孤立也应保留的笔记".to_string(),
        },
    )
    .unwrap();
    (paper, old_sha, old_pdf_path, old_bytes, high, missing)
}

#[test]
fn replace_reanchors_valid_orphans_missing_and_clears_old_cache_and_translation_entries() {
    let (dir, state) = temp_state();
    let (paper, old_sha, old_pdf_path, old_bytes, high_id, missing_id) =
        seed_replacement_setup(&state, dir.path());
    let (_old_file_sha, relative_path, _filename, _size, _page_count, imported_at) =
        paper_file(&state, &paper.id);

    let new_source = dir.path().join("replacement-file.pdf");
    write_pdf(&new_source, 2, "New Paper");
    let new_bytes = fs::read(&new_source).unwrap();
    let new_sha = match library::prepare_import(&state.db, &state.paths, &new_source).unwrap() {
        ImportPreparation::Draft { draft } => draft.sha256,
        ImportPreparation::Duplicate { .. } => panic!("new source must be unique"),
    };

    let draft = library::stage_replacement(
        &state.db,
        &state.paths,
        &StageReplacementRequest {
            paper_id: paper.id.clone(),
            source_path: new_source.to_string_lossy().into_owned(),
            expected_sha256: Some(new_sha.clone()),
        },
    )
    .unwrap();
    assert_eq!(draft.paper_id, paper.id);
    assert_eq!(draft.sha256, new_sha);
    assert_eq!(draft.byte_size, new_bytes.len() as u64);
    assert_eq!(draft.page_count, 2);
    assert_eq!(draft.original_filename, "replacement-file.pdf");
    assert_eq!(
        library::read_staged_pdf(&state.paths, &draft.token).unwrap(),
        new_bytes
    );
    // Staging never touches the active PDF.
    assert_eq!(fs::read(&old_pdf_path).unwrap(), old_bytes);

    let job = state.jobs.register_for_paper(&paper.id);
    let outcome: ReplacementOutcome = library::commit_replacement(
        &state.db,
        &state.paths,
        Some(&state.jobs),
        Some(&state.annotations),
        &CommitReplacementRequest {
            paper_id: paper.id.clone(),
            token: draft.token.clone(),
            text_model: new_model(),
        },
    )
    .unwrap();

    assert_eq!(outcome.paper.id, paper.id);
    assert_eq!(outcome.paper.title, "Keep This Title");
    assert_eq!(outcome.reanchored_highlights, 1);
    assert_eq!(outcome.orphaned_highlights, 1);
    assert_eq!(outcome.deleted_translation_entries, 1);
    assert!(outcome.message.contains("Orphaned Highlight"));
    assert!(job.token.is_cancelled());
    assert!(outcome.cancelled_jobs >= 1);
    assert!(state.jobs.finish(&job.job_id));

    let (sha, relative, original_filename, byte_size, page_count, imported_after) =
        paper_file(&state, &paper.id);
    assert_eq!(sha, new_sha);
    assert_eq!(relative, relative_path);
    assert_eq!(original_filename, "replacement-file.pdf");
    assert_eq!(byte_size, new_bytes.len() as i64);
    assert_eq!(page_count, None);
    assert_eq!(imported_after, imported_at);
    assert_eq!(fs::read(&old_pdf_path).unwrap(), new_bytes);
    let pdf_entries: Vec<String> = fs::read_dir(state.paths.pdfs_dir())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(pdf_entries, vec![format!("{}.pdf", paper.id)]);

    // Old extraction/thumbnail cache is gone; the newly extracted model is cached.
    assert!(!state
        .paths
        .text_cache_dir()
        .join(format!("{old_sha}.json"))
        .exists());
    assert!(!state
        .paths
        .thumbs_cache_dir()
        .join(format!("{old_sha}.png"))
        .exists());
    let new_cached = state
        .paths
        .text_cache_dir()
        .join(format!("{new_sha}.json"));
    assert!(new_cached.exists());
    assert_eq!(
        serde_json::from_str::<Value>(&fs::read_to_string(&new_cached).unwrap()).unwrap(),
        new_model()
    );

    // Only the old file hash Translation Entries are removed.
    assert_eq!(row_count(&state, "translation_entries", &paper.id), 0);
    assert!(fs::read_dir(state.paths.replacements_dir())
        .unwrap()
        .next()
        .is_none());

    let snapshot =
        annotations::load_snapshot(&state.db, &state.annotations, &paper.id).unwrap();
    assert_eq!(snapshot.highlights.len(), 2);
    assert!(!snapshot.can_undo);
    let high = snapshot
        .highlights
        .iter()
        .find(|item| item.id == high_id)
        .unwrap();
    assert_eq!(high.anchor_status, "valid");
    assert_eq!(high.text_start, 17);
    assert_eq!(high.text_end, 42);
    assert_eq!(high.quote_exact, "Attention is all you need");
    assert_eq!(high.rects, vec![[0.1, 0.7, 0.9, 0.75]]);
    assert_eq!(
        high.note.as_ref().map(|note| note.body_markdown.as_str()),
        Some("保留的笔记")
    );
    assert_eq!(
        high.translation_snapshot.as_deref(),
        Some("旧译文快照")
    );

    let missing = snapshot
        .highlights
        .iter()
        .find(|item| item.id == missing_id)
        .unwrap();
    assert_eq!(missing.anchor_status, "orphaned");
    assert_eq!(missing.quote_exact, "Missing old phrase");
    assert_eq!(
        missing.note.as_ref().map(|note| note.body_markdown.as_str()),
        Some("孤立也应保留的笔记")
    );
    assert_eq!(highlight_count(&state, &paper.id), 2);
}

#[test]
fn replace_rejects_other_paper_hash_invalid_pdf_and_bad_model_atomically() {
    let (dir, state) = temp_state();
    let (paper, old_sha, old_pdf_path, old_bytes, _high, _missing) =
        seed_replacement_setup(&state, dir.path());
    let old_model_path = state.paths.text_cache_dir().join(format!("{old_sha}.json"));
    let old_model_bytes = fs::read(&old_model_path).unwrap();
    let old_thumb_path = state.paths.thumbs_cache_dir().join(format!("{old_sha}.png"));
    let old_thumb_bytes = fs::read(&old_thumb_path).unwrap();

    // Another Paper already owns this hash.
    let other_source = dir.path().join("other-paper.pdf");
    write_pdf(&other_source, 1, "Other Paper");
    let other = import_paper(&state, &other_source, "Other Paper");
    let err = library::stage_replacement(
        &state.db,
        &state.paths,
        &StageReplacementRequest {
            paper_id: paper.id.clone(),
            source_path: other_source.to_string_lossy().into_owned(),
            expected_sha256: None,
        },
    )
    .unwrap_err();
    assert_eq!(err.kind, ErrorKind::Conflict);
    assert!(err.message.contains("另一篇论文"), "{}", err.message);
    assert_eq!(row_count(&state, "paper_files", &other.id), 1);
    assert!(fs::read_dir(state.paths.replacements_dir())
        .unwrap()
        .next()
        .is_none());

    // Corrupt PDF is rejected.
    let corrupt = dir.path().join("corrupt.pdf");
    fs::write(&corrupt, b"%PDF-1.7\nnot actually a pdf").unwrap();
    let err = library::stage_replacement(
        &state.db,
        &state.paths,
        &StageReplacementRequest {
            paper_id: paper.id.clone(),
            source_path: corrupt.to_string_lossy().into_owned(),
            expected_sha256: None,
        },
    )
    .unwrap_err();
    assert_eq!(err.kind, ErrorKind::Validation);
    assert!(err.message.contains("损坏"), "{}", err.message);

    // Changed source hash is rejected.
    let new_source = dir.path().join("good-new.pdf");
    write_pdf(&new_source, 2, "Good New");
    let err = library::stage_replacement(
        &state.db,
        &state.paths,
        &StageReplacementRequest {
            paper_id: paper.id.clone(),
            source_path: new_source.to_string_lossy().into_owned(),
            expected_sha256: Some("0".repeat(64)),
        },
    )
    .unwrap_err();
    assert_eq!(err.kind, ErrorKind::Validation);
    assert!(fs::read_dir(state.paths.replacements_dir())
        .unwrap()
        .next()
        .is_none());

    // The rejected attempts left everything untouched.
    assert_eq!(fs::read(&old_pdf_path).unwrap(), old_bytes);
    assert_eq!(paper_file(&state, &paper.id).0, old_sha);
    assert_eq!(fs::read(&old_model_path).unwrap(), old_model_bytes);
    assert_eq!(fs::read(&old_thumb_path).unwrap(), old_thumb_bytes);
    assert_eq!(row_count(&state, "translation_entries", &paper.id), 1);
    let snapshot =
        annotations::load_snapshot(&state.db, &state.annotations, &paper.id).unwrap();
    assert_eq!(snapshot.highlights.len(), 2);
    assert!(snapshot
        .highlights
        .iter()
        .all(|item| item.anchor_status == "valid"));

    // Invalid extracted model fails commit without touching existing state.
    let draft = library::stage_replacement(
        &state.db,
        &state.paths,
        &StageReplacementRequest {
            paper_id: paper.id.clone(),
            source_path: new_source.to_string_lossy().into_owned(),
            expected_sha256: None,
        },
    )
    .unwrap();
    let err = library::commit_replacement(
        &state.db,
        &state.paths,
        Some(&state.jobs),
        Some(&state.annotations),
        &CommitReplacementRequest {
            paper_id: paper.id.clone(),
            token: draft.token.clone(),
            text_model: json!({ "schemaVersion": 99 }),
        },
    )
    .unwrap_err();
    assert_eq!(err.kind, ErrorKind::Validation);
    assert_eq!(fs::read(&old_pdf_path).unwrap(), old_bytes);
    assert_eq!(paper_file(&state, &paper.id).0, old_sha);
    assert_eq!(fs::read(&old_model_path).unwrap(), old_model_bytes);
    assert_eq!(fs::read(&old_thumb_path).unwrap(), old_thumb_bytes);
    assert_eq!(row_count(&state, "translation_entries", &paper.id), 1);
    assert!(fs::read_dir(state.paths.replacements_dir())
        .unwrap()
        .next()
        .is_none());
}

#[test]
fn failed_replacement_database_commit_rolls_back_pdf_caches_translations_and_highlights() {
    let (dir, state) = temp_state();
    let (paper, old_sha, old_pdf_path, old_bytes, high_id, missing_id) =
        seed_replacement_setup(&state, dir.path());
    let old_model_path = state.paths.text_cache_dir().join(format!("{old_sha}.json"));
    let old_model_bytes = fs::read(&old_model_path).unwrap();
    let old_thumb_path = state.paths.thumbs_cache_dir().join(format!("{old_sha}.png"));
    let old_thumb_bytes = fs::read(&old_thumb_path).unwrap();
    state
        .db
        .with_conn(|conn| {
            conn.execute(
                "UPDATE paper_files SET page_count = 5 WHERE paper_id = ?1",
                [&paper.id],
            )
            .map_err(Into::into)
        })
        .unwrap();

    let new_source = dir.path().join("failure-new.pdf");
    write_pdf(&new_source, 2, "Failure New");
    let draft = library::stage_replacement(
        &state.db,
        &state.paths,
        &StageReplacementRequest {
            paper_id: paper.id.clone(),
            source_path: new_source.to_string_lossy().into_owned(),
            expected_sha256: None,
        },
    )
    .unwrap();
    state
        .db
        .with_conn(|conn| {
            conn.execute_batch(
                "CREATE TRIGGER reject_paper_file_update BEFORE UPDATE ON paper_files
                 BEGIN SELECT RAISE(ABORT, 'injected replace failure'); END;",
            )
            .map_err(Into::into)
        })
        .unwrap();

    let err = library::commit_replacement(
        &state.db,
        &state.paths,
        Some(&state.jobs),
        Some(&state.annotations),
        &CommitReplacementRequest {
            paper_id: paper.id.clone(),
            token: draft.token.clone(),
            text_model: new_model(),
        },
    )
    .unwrap_err();
    assert_eq!(err.kind, ErrorKind::Database);

    assert_eq!(fs::read(&old_pdf_path).unwrap(), old_bytes);
    let (sha, _relative, original_filename, _size, page_count, _imported) =
        paper_file(&state, &paper.id);
    assert_eq!(sha, old_sha);
    assert_eq!(original_filename, "old-paper.pdf");
    assert_eq!(page_count, Some(5));
    assert_eq!(fs::read(&old_model_path).unwrap(), old_model_bytes);
    assert_eq!(fs::read(&old_thumb_path).unwrap(), old_thumb_bytes);
    assert_eq!(row_count(&state, "translation_entries", &paper.id), 1);
    let snapshot =
        annotations::load_snapshot(&state.db, &state.annotations, &paper.id).unwrap();
    let high = snapshot
        .highlights
        .iter()
        .find(|item| item.id == high_id)
        .unwrap();
    assert_eq!(high.anchor_status, "valid");
    assert_eq!(high.text_start, 5);
    assert_eq!(high.rects, vec![[0.1, 0.55, 0.5, 0.6]]);
    let missing = snapshot
        .highlights
        .iter()
        .find(|item| item.id == missing_id)
        .unwrap();
    assert_eq!(missing.anchor_status, "valid");

    // No hidden temp/backup or staged artifacts remain.
    for directory in [
        state.paths.pdfs_dir(),
        state.paths.text_cache_dir(),
        state.paths.thumbs_cache_dir(),
        state.paths.replacements_dir(),
    ] {
        let leftovers: Vec<String> = fs::read_dir(&directory)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| name.starts_with('.'))
            .collect();
        assert!(leftovers.is_empty(), "leftovers in {directory:?}: {leftovers:?}");
    }
    assert!(fs::read_dir(state.paths.replacements_dir())
        .unwrap()
        .next()
        .is_none());

    // Cleanup restores enough state for a retry to succeed.
    state
        .db
        .with_conn(|conn| {
            conn.execute_batch("DROP TRIGGER reject_paper_file_update;")
                .map_err(Into::into)
        })
        .unwrap();
    let retry_draft = library::stage_replacement(
        &state.db,
        &state.paths,
        &StageReplacementRequest {
            paper_id: paper.id.clone(),
            source_path: new_source.to_string_lossy().into_owned(),
            expected_sha256: None,
        },
    )
    .unwrap();
    let outcome = library::commit_replacement(
        &state.db,
        &state.paths,
        Some(&state.jobs),
        Some(&state.annotations),
        &CommitReplacementRequest {
            paper_id: paper.id,
            token: retry_draft.token,
            text_model: new_model(),
        },
    )
    .unwrap();
    assert_eq!(outcome.reanchored_highlights, 1);
    assert_eq!(outcome.orphaned_highlights, 1);
}

#[test]
fn delete_paper_hard_deletes_app_data_cancels_jobs_and_never_deletes_obsidian_note() {
    let (dir, state) = temp_state();
    let source = dir.path().join("delete-me.pdf");
    write_pdf(&source, 1, "Delete Me");
    let paper = import_paper(&state, &source, "Delete Me");
    let other_source = dir.path().join("keep-me.pdf");
    write_pdf(&other_source, 1, "Keep Me");
    let other = import_paper(&state, &other_source, "Keep Me");
    let (sha, _relative, _filename, _size, _page_count, _imported) =
        paper_file(&state, &paper.id);

    text_cache::save_text_model(&state.db, &state.paths, &paper.id, &old_model()).unwrap();
    text_cache::save_thumbnail(
        &state.db,
        &state.paths,
        &paper.id,
        &[PNG_MAGIC.as_slice(), b"thumb"].concat(),
    )
    .unwrap();
    seed_translation(&state, &paper.id, &sha, "p0-b0-aaaaaaaaaaaaaaaa");
    let high_id = create_highlight(&state, &paper.id, 5, 28, "Attention is all you need", "yellow");
    annotations::set_highlight_note(
        &state.db,
        &state.annotations,
        &SetHighlightNoteRequest {
            paper_id: paper.id.clone(),
            highlight_id: high_id.clone(),
            body_markdown: "将被级联删除".to_string(),
        },
    )
    .unwrap();

    // Seed reading progress, AI thread/messages/excerpt, and paper_notes sync state.
    state
        .db
        .with_conn(|conn| {
            conn.execute(
                "INSERT INTO reading_progress (paper_id, page_index, page_offset, view_mode, updated_at)
                 VALUES (?1, 2, 0.5, 'translated', '2026-12-19T00:00:00.000Z')",
                [&paper.id],
            )?;
            conn.execute(
                "INSERT INTO ai_threads (id, paper_id, anchor_kind, highlight_id, page_index, anchor_json, created_at, updated_at)
                 VALUES ('0193b1a0-0000-7000-8000-000000000901', ?1, 'highlight', ?2, 0, '{}', '2026-12-19T00:00:00.000Z', '2026-12-19T00:00:00.000Z')",
                params![paper.id, high_id],
            )?;
            conn.execute(
                "INSERT INTO ai_messages (id, thread_id, sequence_no, role, content_markdown, status, created_at, updated_at)
                 VALUES ('0193b1a0-0000-7000-8000-000000000902', '0193b1a0-0000-7000-8000-000000000901', 1, 'user', 'q', 'complete', '2026-12-19T00:00:00.000Z', '2026-12-19T00:00:00.000Z')",
                [],
            )?;
            conn.execute(
                "INSERT INTO ai_excerpts (id, paper_id, highlight_id, anchor_kind, page_index, anchor_json, question_markdown, answer_markdown, provider_id, model_id, prompt_version, created_at, updated_at)
                 VALUES ('0193b1a0-0000-7000-8000-000000000903', ?1, ?2, 'highlight', 0, '{}', 'q', 'a', 'mock', 'mock-explain', 'v1', '2026-12-19T00:00:00.000Z', '2026-12-19T00:00:00.000Z')",
                params![paper.id, high_id],
            )?;
            Ok(())
        })
        .unwrap();

    // Real Paper Note in an isolated temporary vault via the sync service.
    let vault_root = dir.path().join("vault");
    fs::create_dir_all(vault_root.join(".obsidian")).unwrap();
    let service = Arc::new(ObsidianService::new(
        Arc::clone(&state.db),
        dir.path().join("home"),
        Arc::new(PortableObsidianPlatform),
        Duration::from_millis(50),
    ));
    service
        .update_settings(ObsidianSettingsInput {
            vault_root: vault_root.to_string_lossy().into_owned(),
            note_folder: "3.Resources/Papers".to_string(),
        })
        .unwrap();
    let synced = service.sync_now(&paper.id, true).unwrap();
    assert_eq!(synced.status, NoteSyncState::Synced);
    let note_path = vault_root.join(synced.note_relative_path.clone().unwrap());
    assert!(note_path.is_file());
    let note_bytes = fs::read(&note_path).unwrap();
    assert_eq!(row_count(&state, "paper_notes", &paper.id), 1);

    let translation_job = state.jobs.register_for_paper(&paper.id);
    let ai_job = state.jobs.register_ai_for_provider_and_paper("mock", &paper.id);
    let other_job = state.jobs.register_for_paper(&other.id);

    let outcome: DeletePaperOutcome = library::delete_paper(
        &state.db,
        &state.paths,
        &state.jobs,
        &state.annotations,
        Some(&service),
        &paper.id,
    )
    .unwrap();
    assert_eq!(outcome.paper_id, paper.id);
    assert_eq!(outcome.cancelled_jobs, 2);
    assert!(outcome.cancelled_job_ids.contains(&translation_job.job_id));
    assert!(outcome.cancelled_job_ids.contains(&ai_job.job_id));
    assert_eq!(outcome.deleted_translation_entries, 1);
    assert!(outcome.message.contains("取消"));
    assert!(outcome.message.contains("Obsidian"));
    assert!(translation_job.token.is_cancelled());
    assert!(ai_job.token.is_cancelled());
    assert!(!other_job.token.is_cancelled());

    for table in [
        "papers",
        "paper_files",
        "reading_progress",
        "highlights",
        "ai_threads",
        "ai_excerpts",
        "translation_entries",
        "paper_notes",
    ] {
        let sql = if table == "papers" {
            "SELECT COUNT(*) FROM papers WHERE id = ?1".to_string()
        } else if table == "highlights" {
            "SELECT COUNT(*) FROM highlights WHERE paper_id = ?1".to_string()
        } else {
            format!("SELECT COUNT(*) FROM {table} WHERE paper_id = ?1")
        };
        let count: i64 = state
            .db
            .with_conn(|conn| {
                let value: i64 = conn.query_row(&sql, [&paper.id], |row| row.get(0))?;
                Ok(value)
            })
            .unwrap();
        assert_eq!(count, 0, "row left in {table}");
    }
    let notes_left: i64 = state
        .db
        .with_conn(|conn| {
            let value: i64 = conn.query_row(
                "SELECT COUNT(*) FROM highlight_notes WHERE highlight_id = ?1",
                [&high_id],
                |row| row.get(0),
            )?;
            Ok(value)
        })
        .unwrap();
    assert_eq!(notes_left, 0);

    // App-owned files are gone.
    assert!(!state.paths.pdfs_dir().join(format!("{}.pdf", paper.id)).exists());
    assert!(!state
        .paths
        .text_cache_dir()
        .join(format!("{sha}.json"))
        .exists());
    assert!(!state
        .paths
        .thumbs_cache_dir()
        .join(format!("{sha}.png"))
        .exists());
    for directory in [state.paths.pdfs_dir(), state.paths.text_cache_dir(), state.paths.thumbs_cache_dir()] {
        let hidden: Vec<String> = fs::read_dir(&directory)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| name.starts_with('.'))
            .collect();
        assert!(hidden.is_empty(), "hidden leftovers in {directory:?}: {hidden:?}");
    }

    // Never deletes the Obsidian Paper Note.
    assert!(note_path.is_file());
    assert_eq!(fs::read(&note_path).unwrap(), note_bytes);

    // Other Paper is untouched.
    assert_eq!(row_count(&state, "papers", &other.id), 1);
    assert!(state.paths.pdfs_dir().join(format!("{}.pdf", other.id)).exists());
    assert!(!other_job.token.is_cancelled());

    // Delete is not an undoable annotation step and cleared history cannot revive it.
    let err = annotations::load_snapshot(&state.db, &state.annotations, &paper.id).unwrap_err();
    assert_eq!(err.kind, ErrorKind::NotFound);
    let err = library::delete_paper(
        &state.db,
        &state.paths,
        &state.jobs,
        &state.annotations,
        Some(&service),
        &paper.id,
    )
    .unwrap_err();
    assert_eq!(err.kind, ErrorKind::NotFound);
    let err = library::delete_paper(
        &state.db,
        &state.paths,
        &state.jobs,
        &state.annotations,
        Some(&service),
        "not-a-uuid",
    )
    .unwrap_err();
    assert_eq!(err.kind, ErrorKind::Validation);
}
