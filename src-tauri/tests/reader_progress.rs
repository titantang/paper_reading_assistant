use lopdf::{dictionary, Document, Object};
use paper_reading_assistant_lib::db::Database;
use paper_reading_assistant_lib::error::{AppError, ErrorKind};
use paper_reading_assistant_lib::library::{
    self, ImportOutcome, ImportPaperRequest, ImportPreparation, PaperMetadata, PaperSummary,
};
use paper_reading_assistant_lib::platform::paths::AppPaths;
use paper_reading_assistant_lib::reader::{
    self, ReadingProgress, SaveReadingProgressRequest, ViewMode,
};
use paper_reading_assistant_lib::state::AppState;
use std::fs;
use std::path::Path;

fn write_pdf(path: &Path) {
    let mut doc = Document::with_version("1.7");
    let pages_id = doc.new_object_id();
    let page_id = doc.add_object(dictionary! {
        "Type" => "Page",
        "Parent" => pages_id,
        "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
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

fn sample_metadata(title: &str) -> PaperMetadata {
    PaperMetadata {
        title: title.to_string(),
        authors: vec!["Ada Lovelace".into()],
        year: Some(2024),
        venue: None,
        doi: None,
        arxiv: None,
    }
}

fn import_test_paper(state: &AppState, dir: &Path) -> (PaperSummary, Vec<u8>) {
    let source = dir.join("paper.pdf");
    write_pdf(&source);
    let bytes = fs::read(&source).unwrap();
    let draft = match library::prepare_import(&state.db, &state.paths, &source).unwrap() {
        ImportPreparation::Draft { draft } => draft,
        ImportPreparation::Duplicate { .. } => panic!("expected draft"),
    };
    let outcome = library::import_paper(
        &state.db,
        &state.paths,
        &ImportPaperRequest {
            source_path: draft.source_path,
            expected_sha256: Some(draft.sha256),
            metadata: sample_metadata("Reader Paper"),
        },
    )
    .unwrap();
    let ImportOutcome::Imported { paper } = outcome else {
        panic!("expected imported paper");
    };
    (paper, bytes)
}

#[derive(Debug, PartialEq)]
struct StoredProgress {
    page_index: i64,
    page_offset: f64,
    view_mode: String,
    zoom: Option<f64>,
    last_opened_at: Option<String>,
}

fn read_progress_row(db: &Database, paper_id: &str) -> Option<StoredProgress> {
    db.with_conn(|conn| {
        use rusqlite::OptionalExtension;
        conn.query_row(
            "SELECT page_index, page_offset, view_mode, zoom, last_opened_at
             FROM reading_progress WHERE paper_id = ?1",
            [paper_id],
            |row| {
                Ok(StoredProgress {
                    page_index: row.get(0)?,
                    page_offset: row.get(1)?,
                    view_mode: row.get(2)?,
                    zoom: row.get(3)?,
                    last_opened_at: row.get(4)?,
                })
            },
        )
        .optional()
        .map_err(Into::into)
    })
    .unwrap()
}

#[test]
fn open_paper_creates_default_bilingual_progress_and_updates_last_opened_at() {
    let (dir, state) = temp_state();
    let (paper, _) = import_test_paper(&state, dir.path());
    assert_eq!(read_progress_row(&state.db, &paper.id), None);

    let opened = reader::open_paper(&state.db, &paper.id).unwrap();
    assert_eq!(opened.paper.id, paper.id);
    assert_eq!(opened.progress.page_index, 0);
    assert_eq!(opened.progress.page_offset, 0.0);
    assert_eq!(opened.progress.view_mode, ViewMode::Bilingual);
    assert_eq!(opened.progress.zoom, None);
    let last_opened = opened.progress.last_opened_at.clone().expect("last_opened_at");
    assert!(last_opened.ends_with('Z'));
    assert_eq!(opened.paper.last_opened_at.as_deref(), Some(last_opened.as_str()));
    assert_eq!(opened.progress.updated_at, last_opened);

    let row = read_progress_row(&state.db, &paper.id).unwrap();
    assert_eq!(row.page_index, 0);
    assert_eq!(row.page_offset, 0.0);
    assert_eq!(row.view_mode, "bilingual");
    assert_eq!(row.zoom, None);
    assert_eq!(row.last_opened_at.as_deref(), Some(last_opened.as_str()));

    // The Library derives recent ordering from reading_progress.last_opened_at.
    let listed = state
        .db
        .with_conn(|conn| library::list_papers(conn))
        .unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].last_opened_at, Some(last_opened));
}

#[test]
fn open_paper_restores_saved_progress_and_refreshes_last_opened_at() {
    let (dir, state) = temp_state();
    let (paper, _) = import_test_paper(&state, dir.path());
    reader::open_paper(&state.db, &paper.id).unwrap();

    let saved = reader::save_progress(
        &state.db,
        &SaveReadingProgressRequest {
            paper_id: paper.id.clone(),
            page_index: 4,
            page_offset: 0.375,
            view_mode: ViewMode::Translated,
            zoom: Some(1.5),

            reading_font_scale: None,

            reading_flow_block_id: None,

            reading_flow_block_offset: None,
        },
    )
    .unwrap();
    assert_eq!(saved.page_index, 4);
    assert_eq!(saved.page_offset, 0.375);
    assert_eq!(saved.view_mode, ViewMode::Translated);
    assert_eq!(saved.zoom, Some(1.5));

    // Simulate an older open so the next open can be observed moving it forward.
    state
        .db
        .with_conn(|conn| {
            conn.execute(
                "UPDATE reading_progress SET last_opened_at = '2020-01-01T00:00:00.000Z'
                 WHERE paper_id = ?1",
                [&paper.id],
            )?;
            Ok(())
        })
        .unwrap();

    let reopened = reader::open_paper(&state.db, &paper.id).unwrap();
    assert_eq!(reopened.progress.page_index, 4);
    assert_eq!(reopened.progress.page_offset, 0.375);
    assert_eq!(reopened.progress.view_mode, ViewMode::Translated);
    assert_eq!(reopened.progress.zoom, Some(1.5));
    assert_ne!(
        reopened.progress.last_opened_at.as_deref(),
        Some("2020-01-01T00:00:00.000Z")
    );
    assert_eq!(
        reopened.progress.last_opened_at,
        reopened.paper.last_opened_at
    );
}

#[test]
fn save_progress_upserts_and_preserves_last_opened_at() {
    let (dir, state) = temp_state();
    let (paper, _) = import_test_paper(&state, dir.path());
    let opened = reader::open_paper(&state.db, &paper.id).unwrap();
    let last_opened = opened.progress.last_opened_at.clone();

    let saved = reader::save_progress(
        &state.db,
        &SaveReadingProgressRequest {
            paper_id: paper.id.clone(),
            page_index: 2,
            page_offset: 0.5,
            view_mode: ViewMode::Original,
            zoom: Some(1.25),

            reading_font_scale: None,

            reading_flow_block_id: None,

            reading_flow_block_offset: None,
        },
    )
    .unwrap();
    assert_eq!(saved.last_opened_at, last_opened);

    // Saving again replaces persisted values rather than appending.
    let saved_again = reader::save_progress(
        &state.db,
        &SaveReadingProgressRequest {
            paper_id: paper.id.clone(),
            page_index: 1,
            page_offset: 0.125,
            view_mode: ViewMode::Bilingual,
            zoom: Some(0.875),

            reading_font_scale: None,

            reading_flow_block_id: None,

            reading_flow_block_offset: None,
        },
    )
    .unwrap();
    assert_eq!(saved_again.page_index, 1);
    assert_eq!(saved_again.page_offset, 0.125);
    assert_eq!(saved_again.view_mode, ViewMode::Bilingual);
    assert_eq!(saved_again.zoom, Some(0.875));
    assert_eq!(saved_again.last_opened_at, last_opened);

    let count: i64 = state
        .db
        .with_conn(|conn| {
            conn.query_row(
                "SELECT COUNT(*) FROM reading_progress WHERE paper_id = ?1",
                [&paper.id],
                |row| row.get(0),
            )
            .map_err(Into::into)
        })
        .unwrap();
    assert_eq!(count, 1);
}

#[test]
fn save_progress_rejects_invalid_input_without_writing() {
    let (dir, state) = temp_state();
    let (paper, _) = import_test_paper(&state, dir.path());

    let invalid_page = reader::save_progress(
        &state.db,
        &SaveReadingProgressRequest {
            paper_id: paper.id.clone(),
            page_index: -1,
            page_offset: 0.5,
            view_mode: ViewMode::Bilingual,
            zoom: None,

            reading_font_scale: None,

            reading_flow_block_id: None,

            reading_flow_block_offset: None,
        },
    )
    .unwrap_err();
    assert_eq!(invalid_page.kind, ErrorKind::Validation);
    assert_eq!(invalid_page.field.as_deref(), Some("pageIndex"));

    for bad_offset in [-0.01, 1.01, f64::NAN, f64::INFINITY] {
        let err = reader::save_progress(
            &state.db,
            &SaveReadingProgressRequest {
                paper_id: paper.id.clone(),
                page_index: 0,
                page_offset: bad_offset,
                view_mode: ViewMode::Bilingual,
                zoom: None,

                reading_font_scale: None,

                reading_flow_block_id: None,

                reading_flow_block_offset: None,
            },
        )
        .unwrap_err();
        assert_eq!(err.kind, ErrorKind::Validation);
        assert_eq!(err.field.as_deref(), Some("pageOffset"));
    }

    for bad_zoom in [0.0, -1.0, f64::NAN, f64::INFINITY, 100.0] {
        let err = reader::save_progress(
            &state.db,
            &SaveReadingProgressRequest {
                paper_id: paper.id.clone(),
                page_index: 0,
                page_offset: 0.5,
                view_mode: ViewMode::Bilingual,
                zoom: Some(bad_zoom),

                reading_font_scale: None,

                reading_flow_block_id: None,

                reading_flow_block_offset: None,
            },
        )
        .unwrap_err();
        assert_eq!(err.kind, ErrorKind::Validation);
        assert_eq!(err.field.as_deref(), Some("zoom"));
    }

    let bad_id = reader::save_progress(
        &state.db,
        &SaveReadingProgressRequest {
            paper_id: "not-a-uuid".into(),
            page_index: 0,
            page_offset: 0.0,
            view_mode: ViewMode::Bilingual,
            zoom: None,

            reading_font_scale: None,

            reading_flow_block_id: None,

            reading_flow_block_offset: None,
        },
    )
    .unwrap_err();
    assert_eq!(bad_id.kind, ErrorKind::Validation);
    assert_eq!(bad_id.field.as_deref(), Some("paperId"));

    let missing = reader::save_progress(
        &state.db,
        &SaveReadingProgressRequest {
            paper_id: "0193b1a0-0000-7000-8000-000000000000".into(),
            page_index: 0,
            page_offset: 0.0,
            view_mode: ViewMode::Bilingual,
            zoom: None,

            reading_font_scale: None,

            reading_flow_block_id: None,

            reading_flow_block_offset: None,
        },
    )
    .unwrap_err();
    assert_eq!(missing.kind, ErrorKind::NotFound);
    assert_eq!(read_progress_row(&state.db, &paper.id), None);

    let missing_open = reader::open_paper(&state.db, "0193b1a0-0000-7000-8000-000000000000")
        .unwrap_err();
    assert_eq!(missing_open.kind, ErrorKind::NotFound);
    let bad_open = reader::open_paper(&state.db, "bogus").unwrap_err();
    assert_eq!(bad_open.kind, ErrorKind::Validation);
}

#[test]
fn reading_progress_dto_serializes_camel_case_with_lowercase_view_mode() {
    let progress = ReadingProgress {
        page_index: 2,
        page_offset: 0.25,
        view_mode: ViewMode::Bilingual,
        zoom: Some(1.25),
        reading_font_scale: Some(1.3),
        reading_flow_block_id: Some("p2-b4-0000000000000004".into()),
        reading_flow_block_offset: Some(0.5),
        last_opened_at: Some("2026-12-19T00:00:00.000Z".into()),
        updated_at: "2026-12-19T00:00:00.000Z".into(),
    };
    assert_eq!(
        serde_json::to_value(&progress).unwrap(),
        serde_json::json!({
            "pageIndex": 2,
            "pageOffset": 0.25,
            "viewMode": "bilingual",
            "zoom": 1.25,
            "readingFontScale": 1.3,
            "readingFlowBlockId": "p2-b4-0000000000000004",
            "readingFlowBlockOffset": 0.5,
            "lastOpenedAt": "2026-12-19T00:00:00.000Z",
            "updatedAt": "2026-12-19T00:00:00.000Z"
        })
    );
    assert_eq!(ViewMode::default(), ViewMode::Bilingual);
}

#[test]
fn save_progress_persists_reading_flow_anchor_and_font_scale_without_touching_original_zoom() {
    let (dir, state) = temp_state();
    let (paper, _) = import_test_paper(&state, dir.path());
    reader::open_paper(&state.db, &paper.id).unwrap();

    let saved = reader::save_progress(
        &state.db,
        &SaveReadingProgressRequest {
            paper_id: paper.id.clone(),
            page_index: 2,
            page_offset: 0.5,
            view_mode: ViewMode::Bilingual,
            zoom: Some(1.4),
            reading_font_scale: Some(1.2),
            reading_flow_block_id: Some("p2-b4-deadbeef".into()),
            reading_flow_block_offset: Some(0.35),
        },
    )
    .unwrap();
    assert_eq!(saved.zoom, Some(1.4));
    assert_eq!(saved.reading_font_scale, Some(1.2));
    assert_eq!(saved.reading_flow_block_id.as_deref(), Some("p2-b4-deadbeef"));
    assert_eq!(saved.reading_flow_block_offset, Some(0.35));

    let reopened = reader::open_paper(&state.db, &paper.id).unwrap();
    assert_eq!(reopened.progress.page_index, 2);
    assert_eq!(reopened.progress.page_offset, 0.5);
    assert_eq!(reopened.progress.zoom, Some(1.4));
    assert_eq!(reopened.progress.reading_font_scale, Some(1.2));
    assert_eq!(
        reopened.progress.reading_flow_block_id.as_deref(),
        Some("p2-b4-deadbeef")
    );
    assert_eq!(reopened.progress.reading_flow_block_offset, Some(0.35));

    // Saving only the shared font scale keeps the original PDF zoom untouched.
    let updated = reader::save_progress(
        &state.db,
        &SaveReadingProgressRequest {
            paper_id: paper.id.clone(),
            page_index: 2,
            page_offset: 0.5,
            view_mode: ViewMode::Bilingual,
            zoom: Some(1.4),
            reading_font_scale: Some(1.5),
            reading_flow_block_id: Some("p2-b4-deadbeef".into()),
            reading_flow_block_offset: Some(0.35),
        },
    )
    .unwrap();
    assert_eq!(updated.zoom, Some(1.4));
    assert_eq!(updated.reading_font_scale, Some(1.5));
}

#[test]
fn save_progress_rejects_invalid_reading_flow_anchor_and_font_scale() {
    let (dir, state) = temp_state();
    let (paper, _) = import_test_paper(&state, dir.path());

    for bad_scale in [0.0, 0.69, 2.01, f64::NAN, f64::INFINITY] {
        let err = reader::save_progress(
            &state.db,
            &SaveReadingProgressRequest {
                paper_id: paper.id.clone(),
                page_index: 0,
                page_offset: 0.0,
                view_mode: ViewMode::Bilingual,
                zoom: None,
                reading_font_scale: Some(bad_scale),
                reading_flow_block_id: None,
                reading_flow_block_offset: None,
            },
        )
        .unwrap_err();
        assert_eq!(err.kind, ErrorKind::Validation);
        assert_eq!(err.field.as_deref(), Some("readingFontScale"));
    }

    for bad_offset in [-0.01, 1.01, f64::NAN] {
        let err = reader::save_progress(
            &state.db,
            &SaveReadingProgressRequest {
                paper_id: paper.id.clone(),
                page_index: 0,
                page_offset: 0.0,
                view_mode: ViewMode::Bilingual,
                zoom: None,
                reading_font_scale: None,
                reading_flow_block_id: Some("p0-b0-abc".into()),
                reading_flow_block_offset: Some(bad_offset),
            },
        )
        .unwrap_err();
        assert_eq!(err.kind, ErrorKind::Validation);
        assert_eq!(err.field.as_deref(), Some("readingFlowBlockOffset"));
    }

    for bad_block in ["", "   ", &"x".repeat(257)] {
        let err = reader::save_progress(
            &state.db,
            &SaveReadingProgressRequest {
                paper_id: paper.id.clone(),
                page_index: 0,
                page_offset: 0.0,
                view_mode: ViewMode::Bilingual,
                zoom: None,
                reading_font_scale: None,
                reading_flow_block_id: Some(bad_block.into()),
                reading_flow_block_offset: Some(0.1),
            },
        )
        .unwrap_err();
        assert_eq!(err.kind, ErrorKind::Validation);
        assert_eq!(err.field.as_deref(), Some("readingFlowBlockId"));
    }
    assert_eq!(read_progress_row(&state.db, &paper.id), None);
}

#[test]
fn read_pdf_bytes_returns_the_imported_file_and_rejects_bad_paths_or_missing_paper() {
    let (dir, state) = temp_state();
    let (paper, bytes) = import_test_paper(&state, dir.path());

    let loaded = reader::read_pdf_bytes(&state.db, &state.paths, &paper.id).unwrap();
    assert_eq!(loaded, bytes);

    let missing = reader::read_pdf_bytes(
        &state.db,
        &state.paths,
        "0193b1a0-0000-7000-8000-000000000000",
    )
    .unwrap_err();
    assert_eq!(missing.kind, ErrorKind::NotFound);

    let bad_id = reader::read_pdf_bytes(&state.db, &state.paths, "bogus").unwrap_err();
    assert_eq!(bad_id.kind, ErrorKind::Validation);

    // A tampered relative path escaping the app library must not be read.
    let outside = dir.path().join("outside.pdf");
    fs::write(&outside, b"%PDF-1.7 secret").unwrap();
    state
        .db
        .with_conn(|conn| {
            conn.execute(
                "UPDATE paper_files SET relative_path = ?1 WHERE paper_id = ?2",
                rusqlite::params!["../outside.pdf", &paper.id],
            )?;
            Ok(())
        })
        .unwrap();
    let escaped = reader::read_pdf_bytes(&state.db, &state.paths, &paper.id).unwrap_err();
    assert_eq!(escaped.kind, ErrorKind::Validation);

    // Missing file on disk maps to a not-found/io error rather than a panic.
    state
        .db
        .with_conn(|conn| {
            conn.execute(
                "UPDATE paper_files SET relative_path = ?1 WHERE paper_id = ?2",
                rusqlite::params![format!("library/pdfs/{}.pdf", paper.id), &paper.id],
            )?;
            Ok(())
        })
        .unwrap();
    fs::remove_file(state.paths.pdfs_dir().join(format!("{}.pdf", paper.id))).unwrap();
    let vanished = reader::read_pdf_bytes(&state.db, &state.paths, &paper.id).unwrap_err();
    assert_eq!(vanished.kind, ErrorKind::NotFound);
}

#[allow(dead_code)]
fn assert_error_has_kind(result: Result<impl std::fmt::Debug, AppError>, kind: ErrorKind) {
    let err = result.expect_err("expected an error");
    assert_eq!(err.kind, kind);
}
