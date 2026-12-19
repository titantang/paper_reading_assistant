use lopdf::{dictionary, Document, Object, Permissions, Stream};
use paper_reading_assistant_lib::db::Database;
use paper_reading_assistant_lib::error::{AppError, ErrorKind};
use paper_reading_assistant_lib::library::{
    self, ImportOutcome, ImportPaperRequest, ImportPreparation, PaperMetadata,
    UpdatePaperMetadataRequest,
};
use paper_reading_assistant_lib::platform::paths::AppPaths;
use paper_reading_assistant_lib::state::AppState;
use std::fs;
use std::path::Path;

struct PdfSpec<'a> {
    pages: usize,
    info: Option<(&'a str, &'a str, &'a str)>,
    custom_info: &'a [(&'a str, &'a str)],
    xmp: Option<&'a str>,
    encrypted: bool,
}

impl Default for PdfSpec<'_> {
    fn default() -> Self {
        Self {
            pages: 1,
            info: None,
            custom_info: &[],
            xmp: None,
            encrypted: false,
        }
    }
}

fn write_pdf(path: &Path, spec: &PdfSpec<'_>) {
    let mut doc = Document::with_version("1.7");
    let pages_id = doc.new_object_id();
    let mut kids = Vec::new();
    for _ in 0..spec.pages {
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
            "Count" => spec.pages as i64,
        }),
    );

    let mut catalog = dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id,
    };
    if let Some(xmp) = spec.xmp {
        let xmp_id = doc.add_object(Stream::new(
            dictionary! {
                "Type" => "Metadata",
                "Subtype" => "XML",
            },
            xmp.as_bytes().to_vec(),
        ));
        catalog.set("Metadata", xmp_id);
    }
    let catalog_id = doc.add_object(Object::Dictionary(catalog));
    doc.trailer.set("Root", catalog_id);

    if spec.info.is_some() || !spec.custom_info.is_empty() {
        let mut info = dictionary! {};
        if let Some((title, author, creation_date)) = spec.info {
            info.set("Title", Object::string_literal(title));
            info.set("Author", Object::string_literal(author));
            info.set("CreationDate", Object::string_literal(creation_date));
        }
        for (key, value) in spec.custom_info {
            info.set(key.as_bytes().to_vec(), Object::string_literal(*value));
        }
        let info_id = doc.add_object(Object::Dictionary(info));
        doc.trailer.set("Info", info_id);
    }

    if spec.encrypted {
        let file_id = Object::string_literal("0123456789abcdef");
        doc.trailer
            .set("ID", Object::Array(vec![file_id.clone(), file_id]));
        let state = lopdf::EncryptionState::try_from(lopdf::EncryptionVersion::V1 {
            document: &doc,
            owner_password: "owner-password",
            user_password: "",
            permissions: Permissions::PRINTABLE,
        })
        .unwrap();
        doc.encrypt(&state).unwrap();
    }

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

fn paper_count(db: &Database) -> i64 {
    db.with_conn(|conn| {
        conn.query_row("SELECT COUNT(*) FROM papers", [], |row| row.get(0))
            .map_err(Into::into)
    })
    .unwrap()
}

fn pdf_dir_entries(state: &AppState) -> Vec<String> {
    let mut entries: Vec<String> = fs::read_dir(state.paths.pdfs_dir())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    entries.sort();
    entries
}

#[test]
fn prepare_import_extracts_info_metadata_and_returns_draft_without_writing() {
    let (dir, state) = temp_state();
    let source = dir.path().join("paper.pdf");
    write_pdf(
        &source,
        &PdfSpec {
            pages: 2,
            info: Some((
                "Attention Is All You Need",
                "Ashish Vaswani; Noam Shazeer",
                "D:20170612120000Z",
            )),
            custom_info: &[("DOI", "10.1000/info-doi"), ("arXiv", "1706.03762")],
            ..Default::default()
        },
    );

    let preparation = library::prepare_import(&state.db, &state.paths, &source).unwrap();
    let ImportPreparation::Draft { draft } = preparation else {
        panic!("expected a draft for a new PDF");
    };

    assert_eq!(draft.source_path, source.to_string_lossy());
    assert_eq!(draft.metadata.title, "Attention Is All You Need");
    assert_eq!(
        draft.metadata.authors,
        vec!["Ashish Vaswani", "Noam Shazeer"]
    );
    assert_eq!(draft.metadata.year, Some(2017));
    assert_eq!(draft.metadata.venue, None);
    assert_eq!(draft.metadata.doi.as_deref(), Some("10.1000/info-doi"));
    assert_eq!(draft.metadata.arxiv.as_deref(), Some("1706.03762"));
    assert_eq!(draft.page_count, 2);
    assert_eq!(draft.byte_size, fs::metadata(&source).unwrap().len());
    assert_eq!(draft.sha256.len(), 64);
    assert!(draft
        .sha256
        .chars()
        .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c)));

    assert_eq!(paper_count(&state.db), 0);
    assert!(pdf_dir_entries(&state).is_empty());
}

#[test]
fn prepare_import_sha256_matches_known_digest_and_filename_draft() {
    let (dir, state) = temp_state();
    let source = dir.path().join("Sample_Paper_2017.pdf");
    let fixed_pdf: &[u8] = b"%PDF-1.4\n1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] >>\nendobj\nxref\n0 4\n0000000000 65535 f \n0000000009 00000 n \n0000000058 00000 n \n0000000115 00000 n \ntrailer\n<< /Size 4 /Root 1 0 R >>\nstartxref\n186\n%%EOF\n";
    fs::write(&source, fixed_pdf).unwrap();

    let draft = prepare_draft(&state, &source);
    assert_eq!(
        draft.sha256,
        "7d5371d3d9d5588cdb4c7851773488380aa8e9644001ad32ba5dad8084272746"
    );
    assert_eq!(draft.byte_size, 329);
    assert_eq!(draft.page_count, 1);
    assert_eq!(draft.metadata.title, "Sample Paper");
    assert_eq!(draft.metadata.year, Some(2017));
}

#[test]
fn prepare_import_extracts_xmp_metadata() {
    let (dir, state) = temp_state();
    let source = dir.path().join("xmp-paper.pdf");
    let xmp = r#"<?xml version="1.0" encoding="UTF-8"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/" xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"
  xmlns:dc="http://purl.org/dc/elements/1.1/"
  xmlns:prism="http://prismstandard.org/namespaces/basic/2.0/"
  xmlns:arxiv="http://arxiv.org/schemas/atom">
  <rdf:RDF>
    <rdf:Description rdf:about="">
      <dc:title><rdf:Alt><rdf:li xml:lang="x-default">XMP Paper Title</rdf:li></rdf:Alt></dc:title>
      <dc:creator><rdf:Seq><rdf:li>Author One</rdf:li><rdf:li>Author Two</rdf:li></rdf:Seq></dc:creator>
      <prism:publicationName>NeurIPS</prism:publicationName>
      <prism:coverDate>2019-12-01</prism:coverDate>
      <prism:doi>10.1000/xmp-doi</prism:doi>
      <arxiv:arxiv>1901.00001</arxiv:arxiv>
    </rdf:Description>
  </rdf:RDF>
</x:xmpmeta>"#;
    write_pdf(
        &source,
        &PdfSpec {
            pages: 3,
            xmp: Some(xmp),
            ..Default::default()
        },
    );

    let preparation = library::prepare_import(&state.db, &state.paths, &source).unwrap();
    let ImportPreparation::Draft { draft } = preparation else {
        panic!("expected a draft");
    };

    assert_eq!(draft.metadata.title, "XMP Paper Title");
    assert_eq!(draft.metadata.authors, vec!["Author One", "Author Two"]);
    assert_eq!(draft.metadata.year, Some(2019));
    assert_eq!(draft.metadata.venue.as_deref(), Some("NeurIPS"));
    assert_eq!(draft.metadata.doi.as_deref(), Some("10.1000/xmp-doi"));
    assert_eq!(draft.metadata.arxiv.as_deref(), Some("1901.00001"));
    assert_eq!(draft.page_count, 3);
}

#[test]
fn prepare_import_falls_back_to_sanitized_filename_title_and_year() {
    let (dir, state) = temp_state();
    let source = dir.path().join("Attention_Is_All_You_Need__2017.pdf");
    write_pdf(&source, &PdfSpec::default());

    let preparation = library::prepare_import(&state.db, &state.paths, &source).unwrap();
    let ImportPreparation::Draft { draft } = preparation else {
        panic!("expected a draft");
    };

    assert_eq!(draft.metadata.title, "Attention Is All You Need");
    assert_eq!(draft.metadata.year, Some(2017));
    assert_eq!(draft.metadata.authors, Vec::<String>::new());
    assert_eq!(draft.metadata.venue, None);
    assert_eq!(draft.metadata.doi, None);
    assert_eq!(draft.metadata.arxiv, None);
}

fn assert_rejected(result: Result<ImportPreparation, AppError>, kind: ErrorKind, fragment: &str) {
    let err = result.expect_err("expected import preparation to be rejected");
    assert_eq!(err.kind, kind, "message: {}", err.message);
    assert!(
        err.message.contains(fragment),
        "expected message to contain {fragment:?}, got {:?}",
        err.message
    );
}

#[test]
fn prepare_import_rejects_non_pdf_and_invalid_header_files() {
    let (dir, state) = temp_state();

    let text_file = dir.path().join("notes.txt");
    fs::write(&text_file, b"%PDF-1.7\nstill not a pdf").unwrap();
    assert_rejected(
        library::prepare_import(&state.db, &state.paths, &text_file),
        ErrorKind::Validation,
        ".pdf",
    );

    let missing = dir.path().join("missing.pdf");
    assert_rejected(
        library::prepare_import(&state.db, &state.paths, &missing),
        ErrorKind::NotFound,
        "找不到",
    );

    let directory = dir.path().join("directory.pdf");
    fs::create_dir(&directory).unwrap();
    assert_rejected(
        library::prepare_import(&state.db, &state.paths, &directory),
        ErrorKind::Validation,
        "普通",
    );

    let bad_header = dir.path().join("bad-header.pdf");
    fs::write(&bad_header, b"this is not a pdf at all").unwrap();
    assert_rejected(
        library::prepare_import(&state.db, &state.paths, &bad_header),
        ErrorKind::Validation,
        "%PDF-",
    );

    let empty = dir.path().join("empty.pdf");
    fs::write(&empty, b"").unwrap();
    assert_rejected(
        library::prepare_import(&state.db, &state.paths, &empty),
        ErrorKind::Validation,
        "为空",
    );

    assert_eq!(paper_count(&state.db), 0);
    assert!(pdf_dir_entries(&state).is_empty());
}

#[test]
fn prepare_import_rejects_corrupt_and_encrypted_pdfs_with_reasons() {
    let (dir, state) = temp_state();

    let corrupt = dir.path().join("corrupt.pdf");
    fs::write(&corrupt, b"%PDF-1.7\nthis is corrupt trailer garbage").unwrap();
    assert_rejected(
        library::prepare_import(&state.db, &state.paths, &corrupt),
        ErrorKind::Validation,
        "损坏",
    );

    let encrypted = dir.path().join("encrypted.pdf");
    write_pdf(
        &encrypted,
        &PdfSpec {
            encrypted: true,
            ..Default::default()
        },
    );
    assert_rejected(
        library::prepare_import(&state.db, &state.paths, &encrypted),
        ErrorKind::Validation,
        "加密",
    );

    assert_eq!(paper_count(&state.db), 0);
    assert!(pdf_dir_entries(&state).is_empty());
}

#[test]
fn prepare_import_rejects_files_over_100_mb_before_parsing() {
    let (dir, state) = temp_state();
    let large = dir.path().join("too-large.pdf");
    {
        use std::io::Write;
        let mut file = fs::File::create(&large).unwrap();
        file.write_all(b"%PDF-1.7\n").unwrap();
        file.set_len(library::MAX_PDF_BYTES + 1).unwrap();
        file.sync_all().unwrap();
    }

    assert_rejected(
        library::prepare_import(&state.db, &state.paths, &large),
        ErrorKind::Validation,
        "100 MB",
    );
    assert_eq!(paper_count(&state.db), 0);
    assert!(pdf_dir_entries(&state).is_empty());
}

#[test]
fn prepare_import_rejects_pdfs_over_1000_pages() {
    let (dir, state) = temp_state();
    let many_pages = dir.path().join("many-pages.pdf");
    write_pdf(
        &many_pages,
        &PdfSpec {
            pages: library::MAX_PDF_PAGES + 1,
            ..Default::default()
        },
    );

    assert_rejected(
        library::prepare_import(&state.db, &state.paths, &many_pages),
        ErrorKind::Validation,
        "1000",
    );
    assert_eq!(paper_count(&state.db), 0);
    assert!(pdf_dir_entries(&state).is_empty());
}

fn sample_metadata(title: &str) -> PaperMetadata {
    PaperMetadata {
        title: title.to_string(),
        authors: vec!["Ada Lovelace".into(), "Grace Hopper".into()],
        year: Some(1843),
        venue: Some("Proceedings".into()),
        doi: Some("10.1000/edited".into()),
        arxiv: Some("2301.00001".into()),
    }
}

fn write_source_pdf(dir: &Path, name: &str) -> std::path::PathBuf {
    let source = dir.join(name);
    write_pdf(
        &source,
        &PdfSpec {
            pages: 2,
            info: Some(("Original Title", "Original Author", "D:20200101")),
            ..Default::default()
        },
    );
    source
}

fn prepare_draft(state: &AppState, source: &Path) -> library::ImportDraft {
    match library::prepare_import(&state.db, &state.paths, source).unwrap() {
        ImportPreparation::Draft { draft } => draft,
        ImportPreparation::Duplicate { .. } => panic!("expected draft"),
    }
}

#[test]
fn import_paper_commits_edited_metadata_and_stores_relative_path() {
    let (dir, state) = temp_state();
    let source = write_source_pdf(dir.path(), "source-file.pdf");
    let draft = prepare_draft(&state, &source);
    let source_bytes = fs::read(&source).unwrap();

    let metadata = sample_metadata("Edited Title");
    let outcome = library::import_paper(
        &state.db,
        &state.paths,
        &ImportPaperRequest {
            source_path: draft.source_path.clone(),
            expected_sha256: Some(draft.sha256.clone()),
            metadata: metadata.clone(),
        },
    )
    .unwrap();
    let ImportOutcome::Imported { paper } = outcome else {
        panic!("expected an imported paper");
    };

    assert!(paper_reading_assistant_lib::ids::is_uuid_v7(&paper.id));
    assert_eq!(paper.title, "Edited Title");
    assert_eq!(paper.authors, vec!["Ada Lovelace", "Grace Hopper"]);
    assert_eq!(paper.year, Some(1843));
    assert_eq!(paper.venue.as_deref(), Some("Proceedings"));
    assert_eq!(paper.doi.as_deref(), Some("10.1000/edited"));
    assert_eq!(paper.arxiv.as_deref(), Some("2301.00001"));
    assert_eq!(paper.imported_at, paper.created_at);
    assert_eq!(paper.updated_at, paper.created_at);
    assert!(paper.created_at.ends_with('Z'));
    assert_eq!(paper.page_count, None);
    assert_eq!(paper.last_opened_at, None);

    let expected_name = format!("{}.pdf", paper.id);
    assert_eq!(pdf_dir_entries(&state), vec![expected_name.clone()]);
    let copied = state.paths.pdfs_dir().join(&expected_name);
    assert_eq!(fs::read(&copied).unwrap(), source_bytes);

    state
        .db
        .with_conn(|conn| {
            let row: (String, String, String, String, i64, Option<i64>) = conn
                .query_row(
                    "SELECT paper_id, sha256, relative_path, original_filename, byte_size, page_count
                     FROM paper_files",
                    [],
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
                )
                .unwrap();
            assert_eq!(row.0, paper.id);
            assert_eq!(row.1, draft.sha256);
            assert_eq!(row.2, format!("library/pdfs/{}.pdf", paper.id));
            assert_eq!(row.3, "source-file.pdf");
            assert_eq!(row.4, draft.byte_size as i64);
            assert_eq!(row.5, None);

            let (papers, files): (i64, i64) = conn
                .query_row(
                    "SELECT (SELECT COUNT(*) FROM papers), (SELECT COUNT(*) FROM paper_files)",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .unwrap();
            assert_eq!((papers, files), (1, 1));
            Ok(())
        })
        .unwrap();

    let listed = state
        .db
        .with_conn(|conn| library::list_papers(conn))
        .unwrap();
    assert_eq!(listed, vec![paper]);
    assert_eq!(listed[0].title, metadata.title);
}

#[test]
fn duplicate_sha256_opens_existing_paper_without_creating_a_copy() {
    let (dir, state) = temp_state();
    let source = write_source_pdf(dir.path(), "first.pdf");
    let draft = prepare_draft(&state, &source);
    let ImportOutcome::Imported { paper: original } = library::import_paper(
        &state.db,
        &state.paths,
        &ImportPaperRequest {
            source_path: draft.source_path,
            expected_sha256: Some(draft.sha256),
            metadata: sample_metadata("Only Copy"),
        },
    )
    .unwrap() else {
        panic!("expected import");
    };

    let duplicate_path = dir.path().join("renamed-copy.pdf");
    fs::copy(&source, &duplicate_path).unwrap();
    let duplicate_bytes = fs::read(&duplicate_path).unwrap();
    assert_eq!(duplicate_bytes, fs::read(&source).unwrap());

    match library::prepare_import(&state.db, &state.paths, &duplicate_path).unwrap() {
        ImportPreparation::Duplicate { paper } => assert_eq!(paper, original),
        ImportPreparation::Draft { .. } => panic!("duplicate must be detected"),
    }
    match library::import_paper(
        &state.db,
        &state.paths,
        &ImportPaperRequest {
            source_path: duplicate_path.to_string_lossy().into_owned(),
            expected_sha256: None,
            metadata: sample_metadata("Would Be Second"),
        },
    )
    .unwrap()
    {
        ImportOutcome::Duplicate { paper } => assert_eq!(paper, original),
        ImportOutcome::Imported { .. } => panic!("duplicate import must not create a second paper"),
    }

    assert_eq!(paper_count(&state.db), 1);
    let file_rows: i64 = state
        .db
        .with_conn(|conn| {
            conn.query_row("SELECT COUNT(*) FROM paper_files", [], |row| row.get(0))
                .map_err(Into::into)
        })
        .unwrap();
    assert_eq!(file_rows, 1);
    assert_eq!(
        pdf_dir_entries(&state),
        vec![format!("{}.pdf", original.id)]
    );
}

#[test]
fn failed_database_commit_rolls_back_and_removes_copied_pdf() {
    let (dir, state) = temp_state();
    let source = write_source_pdf(dir.path(), "rollback.pdf");
    let draft = prepare_draft(&state, &source);

    state
        .db
        .with_conn(|conn| {
            conn.execute_batch(
                "CREATE TRIGGER reject_paper_files BEFORE INSERT ON paper_files
                 BEGIN SELECT RAISE(ABORT, 'injected import failure'); END;",
            )
            .map_err(Into::into)
        })
        .unwrap();

    let err = library::import_paper(
        &state.db,
        &state.paths,
        &ImportPaperRequest {
            source_path: draft.source_path.clone(),
            expected_sha256: Some(draft.sha256.clone()),
            metadata: sample_metadata("Rollback"),
        },
    )
    .unwrap_err();
    assert_eq!(err.kind, ErrorKind::Database);
    assert_eq!(paper_count(&state.db), 0);
    let file_rows: i64 = state
        .db
        .with_conn(|conn| {
            conn.query_row("SELECT COUNT(*) FROM paper_files", [], |row| row.get(0))
                .map_err(Into::into)
        })
        .unwrap();
    assert_eq!(file_rows, 0);
    assert!(
        pdf_dir_entries(&state).is_empty(),
        "no partial or hidden temp files may remain: {:?}",
        pdf_dir_entries(&state)
    );

    state
        .db
        .with_conn(|conn| {
            conn.execute_batch("DROP TRIGGER reject_paper_files;")
                .map_err(Into::into)
        })
        .unwrap();
    let outcome = library::import_paper(
        &state.db,
        &state.paths,
        &ImportPaperRequest {
            source_path: draft.source_path,
            expected_sha256: Some(draft.sha256),
            metadata: sample_metadata("Rollback Retry"),
        },
    )
    .unwrap();
    assert!(matches!(outcome, ImportOutcome::Imported { .. }));
    assert_eq!(paper_count(&state.db), 1);
    assert_eq!(pdf_dir_entries(&state).len(), 1);
}

#[test]
fn import_paper_rejects_changed_source_and_invalid_metadata() {
    let (dir, state) = temp_state();
    let source = write_source_pdf(dir.path(), "changed.pdf");
    let draft = prepare_draft(&state, &source);

    // Change the source bytes after preparation but keep it a valid PDF.
    write_pdf(
        &source,
        &PdfSpec {
            pages: 1,
            info: Some(("Changed Title", "Someone", "D:20210101")),
            ..Default::default()
        },
    );
    let err = library::import_paper(
        &state.db,
        &state.paths,
        &ImportPaperRequest {
            source_path: draft.source_path.clone(),
            expected_sha256: Some(draft.sha256.clone()),
            metadata: sample_metadata("Changed"),
        },
    )
    .unwrap_err();
    assert_eq!(err.kind, ErrorKind::Validation);
    assert!(
        err.message.contains("变化") || err.message.contains("更改"),
        "{}",
        err.message
    );
    assert_eq!(paper_count(&state.db), 0);
    assert!(pdf_dir_entries(&state).is_empty());

    let mut empty_title = sample_metadata("   ");
    let err = library::import_paper(
        &state.db,
        &state.paths,
        &ImportPaperRequest {
            source_path: draft.source_path.clone(),
            expected_sha256: None,
            metadata: empty_title.clone(),
        },
    )
    .unwrap_err();
    assert_eq!(err.kind, ErrorKind::Validation);
    assert_eq!(err.field.as_deref(), Some("title"));

    empty_title.title = "Valid".into();
    empty_title.year = Some(-1);
    let err = library::import_paper(
        &state.db,
        &state.paths,
        &ImportPaperRequest {
            source_path: draft.source_path,
            expected_sha256: None,
            metadata: empty_title,
        },
    )
    .unwrap_err();
    assert_eq!(err.kind, ErrorKind::Validation);
    assert_eq!(err.field.as_deref(), Some("year"));
    assert_eq!(paper_count(&state.db), 0);
    assert!(pdf_dir_entries(&state).is_empty());
}

#[test]
fn update_metadata_edits_existing_paper_fields() {
    let (dir, state) = temp_state();
    let source = write_source_pdf(dir.path(), "update.pdf");
    let draft = prepare_draft(&state, &source);
    let ImportOutcome::Imported { paper } = library::import_paper(
        &state.db,
        &state.paths,
        &ImportPaperRequest {
            source_path: draft.source_path,
            expected_sha256: Some(draft.sha256),
            metadata: sample_metadata("Before"),
        },
    )
    .unwrap() else {
        panic!("expected import");
    };

    let updated = library::update_metadata(
        &state.db,
        &UpdatePaperMetadataRequest {
            paper_id: paper.id.clone(),
            metadata: PaperMetadata {
                title: "After".into(),
                authors: vec!["New Author".into()],
                year: Some(2024),
                venue: Some("Venue".into()),
                doi: Some("10.1000/new".into()),
                arxiv: None,
            },
        },
    )
    .unwrap();
    assert_eq!(updated.id, paper.id);
    assert_eq!(updated.title, "After");
    assert_eq!(updated.authors, vec!["New Author"]);
    assert_eq!(updated.year, Some(2024));
    assert_eq!(updated.venue.as_deref(), Some("Venue"));
    assert_eq!(updated.doi.as_deref(), Some("10.1000/new"));
    assert_eq!(updated.arxiv, None);
    assert_eq!(updated.imported_at, paper.imported_at);

    let unknown = library::update_metadata(
        &state.db,
        &UpdatePaperMetadataRequest {
            paper_id: "0193b1a0-0000-7000-8000-000000000000".into(),
            metadata: sample_metadata("Missing"),
        },
    )
    .unwrap_err();
    assert_eq!(unknown.kind, ErrorKind::NotFound);

    let invalid = library::update_metadata(
        &state.db,
        &UpdatePaperMetadataRequest {
            paper_id: "not-a-uuid".into(),
            metadata: sample_metadata("Invalid"),
        },
    )
    .unwrap_err();
    assert_eq!(invalid.kind, ErrorKind::Validation);
}
