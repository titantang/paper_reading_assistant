//! Library domain models and read-side queries.
//!
//! SQLite is the source of truth for imported Papers. The Library view is
//! populated from these queries via Rust commands; the webview never receives
//! raw SQL access.

use crate::error::AppError;
use rusqlite::Connection;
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

/// List every Paper ordered by most recent activity
/// (`COALESCE(last_opened_at, imported_at) DESC`).
pub fn list_papers(conn: &Connection) -> Result<Vec<PaperSummary>, AppError> {
    let mut stmt = conn
        .prepare(
            "SELECT p.id, p.title, p.authors_json, p.year, p.venue, p.doi, p.arxiv,
                    p.target_language, p.tags_json, p.created_at, p.updated_at,
                    f.imported_at, f.page_count, r.last_opened_at
             FROM papers p
             JOIN paper_files f ON f.paper_id = p.id
             LEFT JOIN reading_progress r ON r.paper_id = p.id
             ORDER BY COALESCE(r.last_opened_at, f.imported_at) DESC, p.id DESC",
        )
        .map_err(|e| AppError::from_sqlite("failed to prepare library query", &e))?;

    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<i64>>(3)?,
                row.get::<_, Option<String>>(4)?,
                row.get::<_, Option<String>>(5)?,
                row.get::<_, Option<String>>(6)?,
                row.get::<_, Option<String>>(7)?,
                row.get::<_, String>(8)?,
                row.get::<_, String>(9)?,
                row.get::<_, String>(10)?,
                row.get::<_, String>(11)?,
                row.get::<_, Option<i64>>(12)?,
                row.get::<_, Option<String>>(13)?,
            ))
        })
        .map_err(|e| AppError::from_sqlite("failed to query library", &e))?;

    let mut papers = Vec::new();
    for row in rows {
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
        ) = row.map_err(|e| AppError::from_sqlite("failed to read library row", &e))?;

        papers.push(PaperSummary {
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
        });
    }
    Ok(papers)
}

fn parse_json_string_array(raw: &str, field: &str) -> Result<Vec<String>, AppError> {
    serde_json::from_str(raw)
        .map_err(|_| AppError::database(format!("invalid JSON array in papers.{field}")))
}
