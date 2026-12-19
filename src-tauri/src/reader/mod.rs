//! Reader state and Reading Progress persistence.
//!
//! SQLite is the source of truth for each Paper's Reading Progress (page,
//! normalized in-page offset, Translation Mode, zoom, and last opened time).
//! PDF bytes are read from the app-owned Library and returned to the webview
//! only through a Rust command (`tauri::ipc::Response`).

use crate::db::Database;
use crate::error::AppError;
use crate::library::{self, PaperSummary};
use crate::platform::paths::AppPaths;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::path::{Component, Path, PathBuf};

/// Translation Mode: a presentation-only view of a Paper.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ViewMode {
    Original,
    #[default]
    Bilingual,
    Translated,
}

impl ViewMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            ViewMode::Original => "original",
            ViewMode::Bilingual => "bilingual",
            ViewMode::Translated => "translated",
        }
    }

    fn from_db(raw: &str) -> Result<Self, AppError> {
        match raw {
            "original" => Ok(ViewMode::Original),
            "bilingual" => Ok(ViewMode::Bilingual),
            "translated" => Ok(ViewMode::Translated),
            _ => Err(AppError::database("invalid view_mode stored in reading_progress")),
        }
    }
}

/// Reading Flow shared reading font scale bounds (source + translation).
pub const MIN_READING_FONT_SCALE: f64 = 0.7;
pub const MAX_READING_FONT_SCALE: f64 = 2.0;
pub const MAX_READING_FLOW_BLOCK_ID_CHARS: usize = 256;

/// Persisted Reading Progress for one Paper.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadingProgress {
    pub page_index: i64,
    pub page_offset: f64,
    pub view_mode: ViewMode,
    /// Original-mode PDF zoom (kept independent from the Reading Flow font scale).
    pub zoom: Option<f64>,
    /// Shared Bilingual/Translated Reading Flow font scale.
    pub reading_font_scale: Option<f64>,
    /// Stable Reading Flow anchor: recent Text Block ID + block-relative offset.
    pub reading_flow_block_id: Option<String>,
    pub reading_flow_block_offset: Option<f64>,
    pub last_opened_at: Option<String>,
    pub updated_at: String,
}

/// Reader opening payload: refreshed Paper summary plus restored progress.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReaderOpen {
    pub paper: PaperSummary,
    pub progress: ReadingProgress,
}

/// Request to persist Reading Progress as the user reads.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveReadingProgressRequest {
    pub paper_id: String,
    pub page_index: i64,
    pub page_offset: f64,
    pub view_mode: ViewMode,
    pub zoom: Option<f64>,
    #[serde(default)]
    pub reading_font_scale: Option<f64>,
    #[serde(default)]
    pub reading_flow_block_id: Option<String>,
    #[serde(default)]
    pub reading_flow_block_offset: Option<f64>,
}

pub use crate::ids::validate_paper_id;

/// Open a Paper: ensure a `reading_progress` row exists, stamp
/// `last_opened_at`, and return the restored progress plus refreshed summary.
pub fn open_paper(db: &Database, paper_id: &str) -> Result<ReaderOpen, AppError> {
    validate_paper_id(paper_id)?;
    db.with_conn(|conn| {
        let tx = conn
            .transaction()
            .map_err(|e| AppError::from_sqlite("failed to start open paper transaction", &e))?;

        if library::find_paper_by_id(&tx, paper_id)?.is_none() {
            return Err(AppError::not_found("找不到要打开的论文").with_field("paperId"));
        }

        let now = crate::clock::now_utc_millis();
        tx.execute(
            "INSERT INTO reading_progress
               (paper_id, page_index, page_offset, view_mode, zoom, last_opened_at, updated_at)
             VALUES (?1, 0, 0.0, 'bilingual', NULL, ?2, ?2)
             ON CONFLICT(paper_id) DO UPDATE SET
               last_opened_at = excluded.last_opened_at,
               updated_at = excluded.updated_at",
            params![paper_id, now],
        )
        .map_err(|e| AppError::from_sqlite("failed to update last opened time", &e))?;

        let progress = load_progress(&tx, paper_id)?
            .ok_or_else(|| AppError::internal("reading progress was not created"))?;
        let paper = library::find_paper_by_id(&tx, paper_id)?
            .ok_or_else(|| AppError::not_found("找不到要打开的论文").with_field("paperId"))?;

        tx.commit()
            .map_err(|e| AppError::from_sqlite("failed to commit open paper transaction", &e))?;
        Ok(ReaderOpen { paper, progress })
    })
}

fn validate_progress_request(request: &SaveReadingProgressRequest) -> Result<(), AppError> {
    validate_paper_id(&request.paper_id)?;
    if request.page_index < 0 {
        return Err(AppError::validation("页码不能为负数").with_field("pageIndex"));
    }
    if !request.page_offset.is_finite() || !(0.0..=1.0).contains(&request.page_offset) {
        return Err(
            AppError::validation("页内偏移必须在 0 到 1 之间").with_field("pageOffset")
        );
    }
    if let Some(zoom) = request.zoom {
        if !zoom.is_finite() || zoom <= 0.0 || zoom > 10.0 {
            return Err(AppError::validation("缩放必须在 0 到 10 之间").with_field("zoom"));
        }
    }
    if let Some(scale) = request.reading_font_scale {
        if !scale.is_finite()
            || !(MIN_READING_FONT_SCALE..=MAX_READING_FONT_SCALE).contains(&scale)
        {
            return Err(AppError::validation(format!(
                "阅读字号缩放必须在 {MIN_READING_FONT_SCALE} 到 {MAX_READING_FONT_SCALE} 之间"
            ))
            .with_field("readingFontScale"));
        }
    }
    if let Some(offset) = request.reading_flow_block_offset {
        if !offset.is_finite() || !(0.0..=1.0).contains(&offset) {
            return Err(AppError::validation("块内偏移必须在 0 到 1 之间")
                .with_field("readingFlowBlockOffset"));
        }
    }
    if let Some(block_id) = &request.reading_flow_block_id {
        if block_id.trim().is_empty()
            || block_id.chars().count() > MAX_READING_FLOW_BLOCK_ID_CHARS
            || block_id.chars().any(char::is_control)
        {
            return Err(AppError::validation("阅读流 Text Block ID 无效")
                .with_field("readingFlowBlockId"));
        }
    }
    Ok(())
}

/// Upsert Reading Progress for a Paper, preserving the original
/// `last_opened_at` when the row already exists.
pub fn save_progress(
    db: &Database,
    request: &SaveReadingProgressRequest,
) -> Result<ReadingProgress, AppError> {
    validate_progress_request(request)?;
    db.with_conn(|conn| {
        let tx = conn
            .transaction()
            .map_err(|e| AppError::from_sqlite("failed to start save progress transaction", &e))?;

        let exists: Option<i64> = tx
            .query_row(
                "SELECT 1 FROM papers WHERE id = ?1",
                [&request.paper_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| AppError::from_sqlite("failed to look up paper", &e))?;
        if exists.is_none() {
            return Err(AppError::not_found("找不到要保存进度的论文").with_field("paperId"));
        }

        let now = crate::clock::now_utc_millis();
        tx.execute(
            "INSERT INTO reading_progress
               (paper_id, page_index, page_offset, view_mode, zoom,
                reading_font_scale, reading_flow_block_id, reading_flow_block_offset,
                last_opened_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)
             ON CONFLICT(paper_id) DO UPDATE SET
               page_index = excluded.page_index,
               page_offset = excluded.page_offset,
               view_mode = excluded.view_mode,
               zoom = excluded.zoom,
               reading_font_scale = excluded.reading_font_scale,
               reading_flow_block_id = excluded.reading_flow_block_id,
               reading_flow_block_offset = excluded.reading_flow_block_offset,
               last_opened_at = COALESCE(reading_progress.last_opened_at, excluded.last_opened_at),
               updated_at = excluded.updated_at",
            params![
                request.paper_id,
                request.page_index,
                request.page_offset,
                request.view_mode.as_str(),
                request.zoom,
                request.reading_font_scale,
                request.reading_flow_block_id,
                request.reading_flow_block_offset,
                now,
            ],
        )
        .map_err(|e| AppError::from_sqlite("failed to save reading progress", &e))?;

        let progress = load_progress(&tx, &request.paper_id)?
            .ok_or_else(|| AppError::internal("reading progress was not saved"))?;
        tx.commit()
            .map_err(|e| AppError::from_sqlite("failed to commit save progress transaction", &e))?;
        Ok(progress)
    })
}

fn load_progress(conn: &Connection, paper_id: &str) -> Result<Option<ReadingProgress>, AppError> {
    let raw = conn
        .query_row(
            "SELECT page_index, page_offset, view_mode, zoom,
                    reading_font_scale, reading_flow_block_id, reading_flow_block_offset,
                    last_opened_at, updated_at
             FROM reading_progress WHERE paper_id = ?1",
            [paper_id],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, f64>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, Option<f64>>(3)?,
                    row.get::<_, Option<f64>>(4)?,
                    row.get::<_, Option<String>>(5)?,
                    row.get::<_, Option<f64>>(6)?,
                    row.get::<_, Option<String>>(7)?,
                    row.get::<_, String>(8)?,
                ))
            },
        )
        .optional()
        .map_err(|e| AppError::from_sqlite("failed to load reading progress", &e))?;
    raw.map(
        |(
            page_index,
            page_offset,
            view_mode,
            zoom,
            reading_font_scale,
            reading_flow_block_id,
            reading_flow_block_offset,
            last_opened_at,
            updated_at,
        )| {
            Ok(ReadingProgress {
                page_index,
                page_offset,
                view_mode: ViewMode::from_db(&view_mode)?,
                zoom,
                reading_font_scale,
                reading_flow_block_id,
                reading_flow_block_offset,
                last_opened_at,
                updated_at,
            })
        },
    )
    .transpose()
}

/// Read the imported PDF bytes for a Paper from the app-owned Library.
pub fn read_pdf_bytes(
    db: &Database,
    paths: &AppPaths,
    paper_id: &str,
) -> Result<Vec<u8>, AppError> {
    validate_paper_id(paper_id)?;
    let relative_path = db.with_conn(|conn| {
        conn.query_row(
            "SELECT relative_path FROM paper_files WHERE paper_id = ?1",
            [paper_id],
            |row| row.get::<_, String>(0),
        )
        .optional()
        .map_err(|e| AppError::from_sqlite("failed to look up paper file", &e))
    })?;
    let relative_path = relative_path
        .ok_or_else(|| AppError::not_found("找不到论文的 PDF 文件").with_field("paperId"))?;

    let pdf_path = resolve_stored_pdf_path(paths, &relative_path)?;
    std::fs::read(&pdf_path).map_err(|err| {
        if err.kind() == std::io::ErrorKind::NotFound {
            AppError::not_found("找不到论文的 PDF 文件").with_field("paperId")
        } else {
            AppError::from_io("无法读取论文 PDF 文件", &err).with_field("paperId")
        }
    })
}

pub(crate) fn resolve_stored_pdf_path(paths: &AppPaths, relative_path: &str) -> Result<PathBuf, AppError> {
    let relative = Path::new(relative_path);
    if relative_path.is_empty()
        || relative.is_absolute()
        || relative
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err(AppError::validation("存储的 PDF 相对路径无效").with_field("paperId"));
    }

    let candidate = paths.data_dir.join(relative);
    let canonical_root = std::fs::canonicalize(&paths.data_dir)
        .map_err(|e| AppError::from_io("无法解析文库目录", &e))?;
    let canonical_candidate = std::fs::canonicalize(&candidate).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            AppError::not_found("找不到论文的 PDF 文件").with_field("paperId")
        } else {
            AppError::from_io("无法访问论文 PDF 文件", &e).with_field("paperId")
        }
    })?;
    if !canonical_candidate.starts_with(&canonical_root) {
        return Err(AppError::validation("存储的 PDF 路径越出文库目录").with_field("paperId"));
    }
    Ok(canonical_candidate)
}

/// Resolve a stored library-relative PDF path for deletion/replacement even
/// when the target file is currently missing. Still rejects absolute paths,
/// parent traversal, and symlink escape outside the app data directory.
pub(crate) fn resolve_stored_pdf_path_allow_missing(
    paths: &AppPaths,
    relative_path: &str,
) -> Result<PathBuf, AppError> {
    let relative = Path::new(relative_path);
    if relative_path.is_empty()
        || relative.is_absolute()
        || relative
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err(AppError::validation("存储的 PDF 相对路径无效").with_field("paperId"));
    }
    let canonical_root = std::fs::canonicalize(&paths.data_dir)
        .map_err(|e| AppError::from_io("无法解析文库目录", &e))?;
    let candidate = paths.data_dir.join(relative);
    match std::fs::canonicalize(&candidate) {
        Ok(canonical) => {
            if !canonical.starts_with(&canonical_root) {
                return Err(AppError::validation("存储的 PDF 路径越出文库目录").with_field("paperId"));
            }
            Ok(canonical)
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            let parent = candidate
                .parent()
                .ok_or_else(|| AppError::validation("存储的 PDF 相对路径无效").with_field("paperId"))?;
            let canonical_parent = std::fs::canonicalize(parent)
                .map_err(|e| AppError::from_io("无法访问论文 PDF 目录", &e))?;
            if !canonical_parent.starts_with(&canonical_root) {
                return Err(AppError::validation("存储的 PDF 路径越出文库目录").with_field("paperId"));
            }
            let file_name = candidate
                .file_name()
                .ok_or_else(|| AppError::validation("存储的 PDF 相对路径无效").with_field("paperId"))?;
            Ok(canonical_parent.join(file_name))
        }
        Err(err) => Err(AppError::from_io("无法访问论文 PDF 文件", &err)),
    }
}
