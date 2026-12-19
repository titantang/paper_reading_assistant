//! Library domain models, read-side queries, and PDF import/update workflows.
//!
//! SQLite is the source of truth for imported Papers. The Library view is
//! populated from these queries via Rust commands; the webview never receives
//! raw SQL access.

pub mod import;
mod manage;
mod metadata;

pub use import::{
    import_paper, prepare_import, update_metadata, update_paper_info, ImportDraft, ImportOutcome,
    ImportPaperRequest, ImportPreparation, PaperMetadata, UpdatePaperInfoRequest,
    UpdatePaperMetadataRequest, MAX_PDF_BYTES, MAX_PDF_PAGES,
};
pub use manage::{
    cancel_replacement, commit_replacement, delete_paper, read_staged_pdf, stage_replacement,
    CommitReplacementRequest, DeletePaperOutcome, ReplacementDraft, ReplacementOutcome,
    StageReplacementRequest,
};

use crate::error::AppError;
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::Serialize;

/// Summary of one Paper in the Library, shaped for the webview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaperSummary {
    pub id: String,
    pub title: String,
    pub authors: Vec<String>,
    pub year: Option<i64>,
    pub venue: Option<String>,
    pub doi: Option<String>,
    pub arxiv: Option<String>,
    pub target_language: Option<String>,
    pub tags: Vec<String>,
    pub created_at: String,
    pub updated_at: String,
    pub imported_at: String,
    pub page_count: Option<i64>,
    pub last_opened_at: Option<String>,
}

/// Complete Library state returned by `library_list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryState {
    pub papers: Vec<PaperSummary>,
}

const PAPER_SUMMARY_SELECT: &str =
    "SELECT p.id, p.title, p.authors_json, p.year, p.venue, p.doi, p.arxiv,
            p.target_language, p.tags_json, p.created_at, p.updated_at,
            f.imported_at, f.page_count, r.last_opened_at
     FROM papers p
     JOIN paper_files f ON f.paper_id = p.id
     LEFT JOIN reading_progress r ON r.paper_id = p.id";

type RawPaperRow = (
    String,
    String,
    String,
    Option<i64>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    String,
    String,
    String,
    String,
    Option<i64>,
    Option<String>,
);

fn read_raw_paper_row(row: &Row<'_>) -> rusqlite::Result<RawPaperRow> {
    Ok((
        row.get(0)?,
        row.get(1)?,
        row.get(2)?,
        row.get(3)?,
        row.get(4)?,
        row.get(5)?,
        row.get(6)?,
        row.get(7)?,
        row.get(8)?,
        row.get(9)?,
        row.get(10)?,
        row.get(11)?,
        row.get(12)?,
        row.get(13)?,
    ))
}

fn hydrate_paper_row(raw: RawPaperRow) -> Result<PaperSummary, AppError> {
    let (
        id,
        title,
        authors_json,
        year,
        venue,
        doi,
        arxiv,
        target_language,
        tags_json,
        created_at,
        updated_at,
        imported_at,
        page_count,
        last_opened_at,
    ) = raw;
    Ok(PaperSummary {
        id,
        title,
        authors: parse_json_string_array(&authors_json, "authors_json")?,
        year,
        venue,
        doi,
        arxiv,
        target_language,
        tags: parse_json_string_array(&tags_json, "tags_json")?,
        created_at,
        updated_at,
        imported_at,
        page_count,
        last_opened_at,
    })
}

/// List every Paper ordered by most recent activity
/// (`COALESCE(last_opened_at, imported_at) DESC`).
pub fn list_papers(conn: &Connection) -> Result<Vec<PaperSummary>, AppError> {
    let sql = format!(
        "{PAPER_SUMMARY_SELECT} ORDER BY COALESCE(r.last_opened_at, f.imported_at) DESC, p.id DESC"
    );
    let mut stmt = conn
        .prepare(&sql)
        .map_err(|e| AppError::from_sqlite("failed to prepare library query", &e))?;

    let rows = stmt
        .query_map([], read_raw_paper_row)
        .map_err(|e| AppError::from_sqlite("failed to query library", &e))?;

    let mut papers = Vec::new();
    for row in rows {
        let raw = row.map_err(|e| AppError::from_sqlite("failed to read library row", &e))?;
        papers.push(hydrate_paper_row(raw)?);
    }
    Ok(papers)
}

pub(crate) fn find_paper_by_sha256(
    conn: &Connection,
    sha256: &str,
) -> Result<Option<PaperSummary>, AppError> {
    let sql = format!("{PAPER_SUMMARY_SELECT} WHERE f.sha256 = ?1 LIMIT 1");
    let raw = conn
        .query_row(&sql, params![sha256], read_raw_paper_row)
        .optional()
        .map_err(|e| AppError::from_sqlite("failed to look up duplicate paper", &e))?;
    raw.map(hydrate_paper_row).transpose()
}

pub(crate) fn find_paper_by_id(
    conn: &Connection,
    paper_id: &str,
) -> Result<Option<PaperSummary>, AppError> {
    let sql = format!("{PAPER_SUMMARY_SELECT} WHERE p.id = ?1 LIMIT 1");
    let raw = conn
        .query_row(&sql, params![paper_id], read_raw_paper_row)
        .optional()
        .map_err(|e| AppError::from_sqlite("failed to look up paper", &e))?;
    raw.map(hydrate_paper_row).transpose()
}

fn parse_json_string_array(raw: &str, field: &str) -> Result<Vec<String>, AppError> {
    serde_json::from_str(raw)
        .map_err(|_| AppError::database(format!("invalid JSON array in papers.{field}")))
}
