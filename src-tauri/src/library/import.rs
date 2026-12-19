//! PDF validation, streaming hashing, duplicate detection, atomic import, and
//! editable metadata updates.

use super::{find_paper_by_id, find_paper_by_sha256, metadata, PaperSummary};
use crate::db::Database;
use crate::error::AppError;
use crate::platform::paths::AppPaths;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

pub const MAX_PDF_BYTES: u64 = 100 * 1024 * 1024;
pub const MAX_PDF_PAGES: usize = 1000;
const HEADER_SCAN_BYTES: usize = 1024;
const HASH_BUFFER_BYTES: usize = 64 * 1024;

/// Editable Paper metadata shared by the import form and later edits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaperMetadata {
    pub title: String,
    pub authors: Vec<String>,
    pub year: Option<i64>,
    pub venue: Option<String>,
    pub doi: Option<String>,
    pub arxiv: Option<String>,
}

/// Draft returned after validating a new PDF and extracting editable metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportDraft {
    pub source_path: String,
    pub sha256: String,
    pub byte_size: u64,
    pub page_count: u32,
    pub metadata: PaperMetadata,
}

/// Result of inspecting a selected/dropped PDF before committing the import.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ImportPreparation {
    Draft { draft: ImportDraft },
    Duplicate { paper: PaperSummary },
}

/// Request to commit an import after the user reviewed/edited metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportPaperRequest {
    pub source_path: String,
    #[serde(default)]
    pub expected_sha256: Option<String>,
    pub metadata: PaperMetadata,
}

/// Result of committing an import.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ImportOutcome {
    Imported { paper: PaperSummary },
    Duplicate { paper: PaperSummary },
}

/// Request to edit metadata of an already imported Paper.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdatePaperMetadataRequest {
    pub paper_id: String,
    pub metadata: PaperMetadata,
}

/// Request to edit Paper metadata and the per-Paper target language override
/// atomically. `target_language: None` (JSON `null`) means follow the global
/// default and stores SQLite NULL.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdatePaperInfoRequest {
    pub paper_id: String,
    pub metadata: PaperMetadata,
    #[serde(default)]
    pub target_language: Option<String>,
}

pub(crate) struct InspectedPdf {
    pub(crate) source_path: PathBuf,
    pub(crate) original_filename: String,
    pub(crate) sha256: String,
    pub(crate) byte_size: u64,
    pub(crate) page_count: u32,
    pub(crate) metadata: PaperMetadata,
}

/// Validate a PDF and return either a prefilled draft or an existing duplicate.
pub fn prepare_import(
    db: &Database,
    _paths: &AppPaths,
    source_path: &Path,
) -> Result<ImportPreparation, AppError> {
    let inspected = inspect_pdf(source_path)?;
    let existing = db.with_conn(|conn| find_paper_by_sha256(conn, &inspected.sha256))?;
    if let Some(paper) = existing {
        return Ok(ImportPreparation::Duplicate { paper });
    }
    Ok(ImportPreparation::Draft {
        draft: ImportDraft {
            source_path: inspected.source_path.to_string_lossy().into_owned(),
            sha256: inspected.sha256,
            byte_size: inspected.byte_size,
            page_count: inspected.page_count,
            metadata: inspected.metadata,
        },
    })
}

/// Commit a validated import: atomically copy the PDF, then insert `papers` and
/// `paper_files` in a single SQLite transaction. Any failure leaves no DB rows
/// or partial PDF behind.
pub fn import_paper(
    db: &Database,
    paths: &AppPaths,
    request: &ImportPaperRequest,
) -> Result<ImportOutcome, AppError> {
    let metadata = validate_metadata(&request.metadata)?;
    let source_path = Path::new(&request.source_path);
    let inspected = inspect_pdf(source_path)?;

    if let Some(expected) = request.expected_sha256.as_deref() {
        if !expected.eq_ignore_ascii_case(&inspected.sha256) {
            return Err(
                AppError::validation("PDF 文件在导入过程中发生了变化，请重新选择文件")
                    .with_field("sourcePath"),
            );
        }
    }

    let existing = db.with_conn(|conn| find_paper_by_sha256(conn, &inspected.sha256))?;
    if let Some(paper) = existing {
        return Ok(ImportOutcome::Duplicate { paper });
    }

    let now = crate::clock::now_utc_millis();
    let paper_id = crate::ids::new_uuid_v7();
    let file_id = crate::ids::new_uuid_v7();
    let relative_path = format!("library/pdfs/{paper_id}.pdf");
    let target_path = paths.pdfs_dir().join(format!("{paper_id}.pdf"));

    let copied_bytes = crate::platform::fs::copy_atomic(source_path, &target_path)?;
    if copied_bytes != inspected.byte_size {
        let _ = std::fs::remove_file(&target_path);
        return Err(
            AppError::validation("PDF 文件在导入过程中发生了变化，请重新选择文件")
                .with_field("sourcePath"),
        );
    }
    // Re-hash the copied file itself: protects against a source file swapped
    // between inspection and copy (TOCTOU) before any DB row is written.
    if let Err(err) = verify_copied_pdf(&target_path, &inspected.sha256, inspected.byte_size) {
        let _ = std::fs::remove_file(&target_path);
        return Err(err);
    }

    let paper = PaperSummary {
        id: paper_id.clone(),
        title: metadata.title.clone(),
        authors: metadata.authors.clone(),
        year: metadata.year,
        venue: metadata.venue.clone(),
        doi: metadata.doi.clone(),
        arxiv: metadata.arxiv.clone(),
        target_language: None,
        tags: Vec::new(),
        created_at: now.clone(),
        updated_at: now.clone(),
        imported_at: now,
        page_count: None,
        last_opened_at: None,
    };

    let inserted = db.with_conn(|conn| {
        insert_imported_paper(
            conn,
            &paper,
            &file_id,
            &inspected.original_filename,
            &relative_path,
            &inspected.sha256,
            inspected.byte_size,
        )
    });

    match inserted {
        Ok(()) => Ok(ImportOutcome::Imported { paper }),
        Err(err) => {
            if std::fs::remove_file(&target_path).is_err() {
                crate::logging::log_event(
                    log::Level::Warn,
                    "import_file_cleanup_failed",
                    &[("error_kind", err.kind.as_str())],
                );
            }
            Err(err)
        }
    }
}

/// Re-verify the atomically copied PDF before it is linked from SQLite.
pub(crate) fn verify_copied_pdf(
    path: &Path,
    expected_sha256: &str,
    expected_byte_size: u64,
) -> Result<(), AppError> {
    let metadata = std::fs::metadata(path)
        .map_err(|err| AppError::from_io("无法读取已复制的 PDF 文件", &err))?;
    if !metadata.is_file() || metadata.len() != expected_byte_size {
        return Err(
            AppError::validation("PDF 文件在导入过程中发生了变化，请重新选择文件")
                .with_field("sourcePath"),
        );
    }
    let actual_sha = sha256_file(path)?;
    if !actual_sha.eq_ignore_ascii_case(expected_sha256) {
        return Err(
            AppError::validation("PDF 文件在导入过程中发生了变化，请重新选择文件")
                .with_field("sourcePath"),
        );
    }
    Ok(())
}

fn insert_imported_paper(
    conn: &mut rusqlite::Connection,
    paper: &PaperSummary,
    file_id: &str,
    original_filename: &str,
    relative_path: &str,
    sha256: &str,
    byte_size: u64,
) -> Result<(), AppError> {
    let authors_json = serde_json::to_string(&paper.authors)
        .map_err(|_| AppError::internal("failed to serialize paper authors"))?;
    let tags_json = serde_json::to_string(&paper.tags)
        .map_err(|_| AppError::internal("failed to serialize paper tags"))?;

    let tx = conn
        .transaction()
        .map_err(|e| AppError::from_sqlite("failed to start import transaction", &e))?;

    tx.execute(
        "INSERT INTO papers
           (id, title, authors_json, year, venue, doi, arxiv, target_language, tags_json, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        params![
            paper.id,
            paper.title,
            authors_json,
            paper.year,
            paper.venue,
            paper.doi,
            paper.arxiv,
            paper.target_language,
            tags_json,
            paper.created_at,
            paper.updated_at,
        ],
    )
    .map_err(|e| AppError::from_sqlite("failed to insert imported paper", &e))?;

    tx.execute(
        "INSERT INTO paper_files
           (id, paper_id, sha256, relative_path, original_filename, byte_size, page_count, imported_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            file_id,
            paper.id,
            sha256,
            relative_path,
            original_filename,
            byte_size as i64,
            paper.page_count,
            paper.imported_at,
            paper.updated_at,
        ],
    )
    .map_err(|e| AppError::from_sqlite("failed to insert imported paper file", &e))?;

    tx.commit()
        .map_err(|e| AppError::from_sqlite("failed to commit import transaction", &e))
}

/// Update editable metadata for an already imported Paper.
pub fn update_metadata(
    db: &Database,
    request: &UpdatePaperMetadataRequest,
) -> Result<PaperSummary, AppError> {
    update_metadata_with_target(
        db,
        &request.paper_id,
        &request.metadata,
        /* target_language_patch */ None,
    )
}

/// Update editable metadata and the per-Paper target language override in one
/// statement. `target_language: None` resets to follow the global default.
pub fn update_paper_info(
    db: &Database,
    request: &UpdatePaperInfoRequest,
) -> Result<PaperSummary, AppError> {
    let target_language = match request.target_language.as_deref() {
        Some(raw) => Some(crate::settings::general::validate_language_tag(
            raw,
            "targetLanguage",
        )?),
        None => None,
    };
    update_metadata_with_target(
        db,
        &request.paper_id,
        &request.metadata,
        Some(target_language),
    )
}

fn update_metadata_with_target(
    db: &Database,
    paper_id: &str,
    raw_metadata: &PaperMetadata,
    target_language_patch: Option<Option<String>>,
) -> Result<PaperSummary, AppError> {
    if !crate::ids::is_uuid_v7(paper_id) {
        return Err(AppError::validation("paper id 必须是 UUIDv7").with_field("paperId"));
    }
    let metadata = validate_metadata(raw_metadata)?;
    let authors_json = serde_json::to_string(&metadata.authors)
        .map_err(|_| AppError::internal("failed to serialize paper authors"))?;
    let now = crate::clock::now_utc_millis();

    db.with_conn(|conn| {
        let updated = match target_language_patch {
            Some(target_language) => conn.execute(
                "UPDATE papers
                 SET title = ?1, authors_json = ?2, year = ?3, venue = ?4,
                     doi = ?5, arxiv = ?6, target_language = ?7, updated_at = ?8
                 WHERE id = ?9",
                params![
                    metadata.title,
                    authors_json,
                    metadata.year,
                    metadata.venue,
                    metadata.doi,
                    metadata.arxiv,
                    target_language,
                    now,
                    paper_id,
                ],
            ),
            None => conn.execute(
                "UPDATE papers
                 SET title = ?1, authors_json = ?2, year = ?3, venue = ?4,
                     doi = ?5, arxiv = ?6, updated_at = ?7
                 WHERE id = ?8",
                params![
                    metadata.title,
                    authors_json,
                    metadata.year,
                    metadata.venue,
                    metadata.doi,
                    metadata.arxiv,
                    now,
                    paper_id,
                ],
            ),
        }
        .map_err(|e| AppError::from_sqlite("failed to update paper metadata", &e))?;
        if updated == 0 {
            return Err(AppError::not_found("找不到要更新的论文").with_field("paperId"));
        }
        find_paper_by_id(conn, paper_id)?
            .ok_or_else(|| AppError::not_found("找不到要更新的论文").with_field("paperId"))
    })
}

fn validate_metadata(raw: &PaperMetadata) -> Result<PaperMetadata, AppError> {
    let title = raw.title.trim().to_string();
    if title.is_empty() {
        return Err(AppError::validation("标题不能为空").with_field("title"));
    }
    if let Some(year) = raw.year {
        if !(1..=9999).contains(&year) {
            return Err(AppError::validation("年份必须在 1 到 9999 之间").with_field("year"));
        }
    }
    let authors = raw
        .authors
        .iter()
        .map(|author| author.trim().to_string())
        .filter(|author| !author.is_empty())
        .collect();
    let clean_optional = |value: &Option<String>| {
        value
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    };
    Ok(PaperMetadata {
        title,
        authors,
        year: raw.year,
        venue: clean_optional(&raw.venue),
        doi: clean_optional(&raw.doi),
        arxiv: clean_optional(&raw.arxiv),
    })
}

pub(crate) fn inspect_pdf(source_path: &Path) -> Result<InspectedPdf, AppError> {
    let fs_metadata = std::fs::symlink_metadata(source_path).map_err(|err| {
        if err.kind() == std::io::ErrorKind::NotFound {
            AppError::not_found("找不到要导入的 PDF 文件").with_field("sourcePath")
        } else {
            AppError::from_io("无法读取要导入的 PDF 文件", &err).with_field("sourcePath")
        }
    })?;
    if !fs_metadata.file_type().is_file() {
        return Err(AppError::validation("导入来源必须是普通的 PDF 文件").with_field("sourcePath"));
    }

    let original_filename = source_path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .ok_or_else(|| AppError::validation("导入来源缺少文件名").with_field("sourcePath"))?;
    if !original_filename.to_ascii_lowercase().ends_with(".pdf") {
        return Err(AppError::validation("仅支持导入 .pdf 文件").with_field("sourcePath"));
    }

    let byte_size = fs_metadata.len();
    if byte_size == 0 {
        return Err(AppError::validation("PDF 文件为空或已损坏").with_field("sourcePath"));
    }
    if byte_size > MAX_PDF_BYTES {
        return Err(AppError::validation(format!(
            "PDF 文件超过 100 MB 上限（当前 {byte_size} 字节）"
        ))
        .with_field("sourcePath"));
    }

    verify_pdf_header(source_path, byte_size)?;
    let sha256 = sha256_file(source_path)?;

    let doc = lopdf::Document::load(source_path).map_err(|err| match err {
        lopdf::Error::Decryption(_)
        | lopdf::Error::InvalidPassword
        | lopdf::Error::UnsupportedSecurityHandler(_) => {
            AppError::validation("PDF 文件已加密，MVP 不支持导入加密 PDF").with_field("sourcePath")
        }
        other => AppError::validation(format!("PDF 文件损坏或无法解析：{other}"))
            .with_field("sourcePath"),
    })?;
    if doc.is_encrypted() || doc.was_encrypted() {
        return Err(
            AppError::validation("PDF 文件已加密，MVP 不支持导入加密 PDF").with_field("sourcePath"),
        );
    }

    let page_count = doc.get_pages().len();
    if page_count == 0 {
        return Err(AppError::validation("PDF 文件损坏：未找到任何页面").with_field("sourcePath"));
    }
    if page_count > MAX_PDF_PAGES {
        return Err(
            AppError::validation(format!("PDF 超过 1000 页上限（当前 {page_count} 页）"))
                .with_field("sourcePath"),
        );
    }

    let metadata = metadata::extract_document_metadata(&doc, source_path);

    Ok(InspectedPdf {
        source_path: source_path.to_path_buf(),
        original_filename,
        sha256,
        byte_size,
        page_count: page_count as u32,
        metadata,
    })
}

fn verify_pdf_header(source_path: &Path, byte_size: u64) -> Result<(), AppError> {
    let mut file = File::open(source_path)
        .map_err(|err| AppError::from_io("无法打开 PDF 文件", &err).with_field("sourcePath"))?;
    let scan_len = HEADER_SCAN_BYTES.min(byte_size.min(HEADER_SCAN_BYTES as u64) as usize);
    let mut prefix = vec![0u8; scan_len];
    let mut total = 0;
    while total < prefix.len() {
        let read = file
            .read(&mut prefix[total..])
            .map_err(|err| AppError::from_io("无法读取 PDF 文件头", &err))?;
        if read == 0 {
            break;
        }
        total += read;
    }
    prefix.truncate(total);
    if !prefix.windows(5).any(|window| window == b"%PDF-") {
        return Err(
            AppError::validation("不是有效的 PDF 文件（缺少 %PDF- 文件头）")
                .with_field("sourcePath"),
        );
    }
    Ok(())
}

pub(crate) fn sha256_file(source_path: &Path) -> Result<String, AppError> {
    let mut file = File::open(source_path)
        .map_err(|err| AppError::from_io("无法打开 PDF 文件", &err).with_field("sourcePath"))?;
    file.seek(SeekFrom::Start(0))
        .map_err(|err| AppError::from_io("无法读取 PDF 文件", &err))?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; HASH_BUFFER_BYTES];
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|err| AppError::from_io("无法读取 PDF 文件", &err))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    Ok(hex)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verify_copied_pdf_rejects_tampered_copy_and_size_mismatch() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("copied.pdf");
        let bytes = b"%PDF-1.7 original bytes";
        std::fs::write(&target, bytes).unwrap();
        let expected_sha = sha256_file(&target).unwrap();

        verify_copied_pdf(&target, &expected_sha, bytes.len() as u64).unwrap();

        // Same size, different content (the realistic TOCTOU swap).
        let mut tampered = bytes.to_vec();
        tampered[0] = b'X';
        std::fs::write(&target, &tampered).unwrap();
        let err = verify_copied_pdf(&target, &expected_sha, bytes.len() as u64).unwrap_err();
        assert_eq!(err.kind, crate::error::ErrorKind::Validation);
        assert_eq!(err.field.as_deref(), Some("sourcePath"));

        // Different size is also rejected.
        std::fs::write(&target, b"%PDF-1.7 short").unwrap();
        let err = verify_copied_pdf(&target, &expected_sha, bytes.len() as u64).unwrap_err();
        assert_eq!(err.kind, crate::error::ErrorKind::Validation);
        assert_eq!(err.field.as_deref(), Some("sourcePath"));
    }
}
