use paper_reading_assistant_lib::db::Database;
use paper_reading_assistant_lib::error::ErrorKind;
use paper_reading_assistant_lib::library::{
    self, ImportOutcome, ImportPaperRequest, ImportPreparation, PaperMetadata, PaperSummary,
};
use paper_reading_assistant_lib::platform::paths::AppPaths;
use paper_reading_assistant_lib::state::AppState;
use paper_reading_assistant_lib::text_cache;
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

const PNG_MAGIC: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];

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

fn write_pdf(path: &Path) {
    use lopdf::{dictionary, Document, Object};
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

fn import_test_paper(state: &AppState, dir: &Path) -> PaperSummary {
    let source = dir.join("paper.pdf");
    write_pdf(&source);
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
            metadata: PaperMetadata {
                title: "Text Cache Paper".into(),
                authors: vec!["Ada Lovelace".into()],
                year: Some(2024),
                venue: None,
                doi: None,
                arxiv: None,
            },
        },
    )
    .unwrap();
    let ImportOutcome::Imported { paper } = outcome else {
        panic!("expected imported paper");
    };
    paper
}

fn paper_sha256(db: &Database, paper_id: &str) -> String {
    db.with_conn(|conn| {
        conn.query_row(
            "SELECT sha256 FROM paper_files WHERE paper_id = ?1",
            [paper_id],
            |row| row.get(0),
        )
        .map_err(Into::into)
    })
    .unwrap()
}

fn valid_model() -> Value {
    json!({
        "schemaVersion": 1,
        "pipelineVersion": "text-blocks-v1",
        "scannedPages": [1],
        "pages": [
            {
                "pageIndex": 0,
                "isScanned": false,
                "width": 612.0,
                "height": 792.0,
                "blocks": [
                    {
                        "id": "p0-b0-0123456789abcdef",
                        "pageIndex": 0,
                        "blockIndex": 0,
                        "kind": "body",
                        "confidence": 0.82,
                        "text": "Hello world.",
                        "bbox": [0.1, 0.2, 0.9, 0.3],
                        "column": 0,
                        "lineCount": 1,
                        "translatable": true,
                        "skipReason": null
                    }
                ]
            },
            {
                "pageIndex": 1,
                "isScanned": true,
                "width": 612.0,
                "height": 792.0,
                "blocks": []
            }
        ]
    })
}

#[test]
fn save_and_load_text_model_uses_sha256_text_cache_path() {
    let (dir, state) = temp_state();
    let paper = import_test_paper(&state, dir.path());
    let sha = paper_sha256(&state.db, &paper.id);
    let model = valid_model();

    assert_eq!(
        text_cache::load_text_model(&state.db, &state.paths, &paper.id).unwrap(),
        None
    );

    text_cache::save_text_model(&state.db, &state.paths, &paper.id, &model).unwrap();
    let expected_path = state.paths.text_cache_dir().join(format!("{sha}.json"));
    assert!(expected_path.exists());
    let on_disk: Value =
        serde_json::from_str(&fs::read_to_string(&expected_path).unwrap()).unwrap();
    assert_eq!(on_disk, model);

    let loaded = text_cache::load_text_model(&state.db, &state.paths, &paper.id)
        .unwrap()
        .expect("cached model");
    assert_eq!(loaded, model);

    // First successful extraction backfills paper_files.page_count.
    let page_count: Option<i64> = state
        .db
        .with_conn(|conn| {
            conn.query_row(
                "SELECT page_count FROM paper_files WHERE paper_id = ?1",
                [&paper.id],
                |row| row.get(0),
            )
            .map_err(Into::into)
        })
        .unwrap();
    assert_eq!(page_count, Some(2));

    // Atomic write leaves no hidden temp files next to the cache entry.
    let leftovers: Vec<_> = fs::read_dir(state.paths.text_cache_dir())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with('.'))
        .collect();
    assert!(leftovers.is_empty(), "leftover temp files: {leftovers:?}");
}

#[test]
fn save_text_model_replaces_existing_cache_atomically() {
    let (dir, state) = temp_state();
    let paper = import_test_paper(&state, dir.path());
    let first = valid_model();
    text_cache::save_text_model(&state.db, &state.paths, &paper.id, &first).unwrap();

    let mut second = valid_model();
    second["pages"][0]["blocks"][0]["text"] = json!("Updated text.");
    text_cache::save_text_model(&state.db, &state.paths, &paper.id, &second).unwrap();

    let loaded = text_cache::load_text_model(&state.db, &state.paths, &paper.id)
        .unwrap()
        .unwrap();
    assert_eq!(loaded, second);
}

#[test]
fn text_cache_validates_paper_id_and_model_shape_without_writing() {
    let (dir, state) = temp_state();
    let paper = import_test_paper(&state, dir.path());
    let sha = paper_sha256(&state.db, &paper.id);

    let bad_id = text_cache::save_text_model(
        &state.db,
        &state.paths,
        "not-a-uuid",
        &valid_model(),
    )
    .unwrap_err();
    assert_eq!(bad_id.kind, ErrorKind::Validation);
    assert_eq!(bad_id.field.as_deref(), Some("paperId"));

    let missing = text_cache::save_text_model(
        &state.db,
        &state.paths,
        "0193b1a0-0000-7000-8000-000000000000",
        &valid_model(),
    )
    .unwrap_err();
    assert_eq!(missing.kind, ErrorKind::NotFound);

    let invalid_models = [
        json!(null),
        json!({ "schemaVersion": 1 }),
        json!({ "schemaVersion": 1, "pipelineVersion": "text-blocks-v1", "pages": "nope", "scannedPages": [] }),
        json!({
            "schemaVersion": 1,
            "pipelineVersion": "text-blocks-v1",
            "scannedPages": [],
            "pages": [{
                "pageIndex": 0,
                "isScanned": false,
                "blocks": [{
                    "id": "",
                    "kind": "body",
                    "confidence": 0.8,
                    "text": "bad",
                    "bbox": [0.0, 0.0, 1.0, 1.0],
                    "translatable": true
                }]
            }]
        }),
        json!({
            "schemaVersion": 1,
            "pipelineVersion": "text-blocks-v1",
            "scannedPages": [],
            "pages": [{
                "pageIndex": 0,
                "isScanned": false,
                "blocks": [{
                    "id": "p0-b0-abc",
                    "kind": "body",
                    "confidence": 1.5,
                    "text": "bad confidence",
                    "bbox": [0.0, 0.0, 1.0, 1.0],
                    "translatable": true
                }]
            }]
        }),
        json!({
            "schemaVersion": 1,
            "pipelineVersion": "text-blocks-v1",
            "scannedPages": [],
            "pages": [{
                "pageIndex": 0,
                "isScanned": false,
                "blocks": [{
                    "id": "p0-b0-abc",
                    "kind": "body",
                    "confidence": 0.5,
                    "text": "bad bbox",
                    "bbox": [0.0, 0.0, 1.0],
                    "translatable": true
                }]
            }]
        }),
    ];
    for invalid in invalid_models {
        let err = text_cache::save_text_model(&state.db, &state.paths, &paper.id, &invalid)
            .unwrap_err();
        assert_eq!(err.kind, ErrorKind::Validation, "model: {invalid}");
    }
    assert!(!state
        .paths
        .text_cache_dir()
        .join(format!("{sha}.json"))
        .exists());
}

#[test]
fn corrupt_cached_text_model_returns_error_without_touching_file() {
    let (dir, state) = temp_state();
    let paper = import_test_paper(&state, dir.path());
    let sha = paper_sha256(&state.db, &paper.id);
    let path = state.paths.text_cache_dir().join(format!("{sha}.json"));
    fs::write(&path, b"{not json").unwrap();

    let err = text_cache::load_text_model(&state.db, &state.paths, &paper.id).unwrap_err();
    assert_eq!(err.kind, ErrorKind::Internal);
    assert_eq!(fs::read(&path).unwrap(), b"{not json");
}

#[test]
fn save_thumbnail_writes_png_under_thumbs_keyed_by_sha256() {
    let (dir, state) = temp_state();
    let paper = import_test_paper(&state, dir.path());
    let sha = paper_sha256(&state.db, &paper.id);
    let mut png = PNG_MAGIC.to_vec();
    png.extend_from_slice(b"fake-png-payload");

    text_cache::save_thumbnail(&state.db, &state.paths, &paper.id, &png).unwrap();
    let expected = state
        .paths
        .thumbs_cache_dir()
        .join(format!("{sha}.png"));
    assert!(expected.exists());
    assert_eq!(fs::read(&expected).unwrap(), png);

    // Replacing the thumbnail overwrites atomically.
    let mut updated = PNG_MAGIC.to_vec();
    updated.extend_from_slice(b"updated");
    text_cache::save_thumbnail(&state.db, &state.paths, &paper.id, &updated).unwrap();
    assert_eq!(fs::read(&expected).unwrap(), updated);

    let leftovers: Vec<_> = fs::read_dir(state.paths.thumbs_cache_dir())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with('.'))
        .collect();
    assert!(leftovers.is_empty(), "leftover temp files: {leftovers:?}");
}

#[test]
fn save_thumbnail_rejects_invalid_input_without_writing() {
    let (dir, state) = temp_state();
    let paper = import_test_paper(&state, dir.path());
    let sha = paper_sha256(&state.db, &paper.id);
    let target = state
        .paths
        .thumbs_cache_dir()
        .join(format!("{sha}.png"));

    let empty = text_cache::save_thumbnail(&state.db, &state.paths, &paper.id, &[]).unwrap_err();
    assert_eq!(empty.kind, ErrorKind::Validation);
    assert_eq!(empty.field.as_deref(), Some("pngBytes"));

    let not_png =
        text_cache::save_thumbnail(&state.db, &state.paths, &paper.id, b"not a png").unwrap_err();
    assert_eq!(not_png.kind, ErrorKind::Validation);
    assert_eq!(not_png.field.as_deref(), Some("pngBytes"));

    let too_large = vec![0u8; text_cache::MAX_THUMBNAIL_BYTES + 1];
    let oversized =
        text_cache::save_thumbnail(&state.db, &state.paths, &paper.id, &too_large).unwrap_err();
    assert_eq!(oversized.kind, ErrorKind::Validation);

    let bad_id =
        text_cache::save_thumbnail(&state.db, &state.paths, "bogus", &PNG_MAGIC).unwrap_err();
    assert_eq!(bad_id.kind, ErrorKind::Validation);
    assert_eq!(bad_id.field.as_deref(), Some("paperId"));

    let missing = text_cache::save_thumbnail(
        &state.db,
        &state.paths,
        "0193b1a0-0000-7000-8000-000000000000",
        &PNG_MAGIC,
    )
    .unwrap_err();
    assert_eq!(missing.kind, ErrorKind::NotFound);

    assert!(!target.exists());
}
