//! Highlights, Highlight Notes, and the in-memory annotation undo/redo stack.
//!
//! SQLite is the sole source of truth for annotations; the PDF file is never
//! modified. Each mutation runs in one transaction and returns the latest
//! paper annotation snapshot. The undo/redo stack lives in Rust memory per
//! paper session and keeps at least 50 steps (100 here). Translation and AI
//! mutations never enter this stack.

use crate::db::Database;
use crate::error::AppError;
use crate::ids::{is_uuid_v7, validate_paper_id};
use rusqlite::types::Value;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Mutex;

pub const COLOR_KEYS: [&str; 5] = ["yellow", "green", "blue", "pink", "purple"];
pub const MAX_HISTORY_STEPS: usize = 100;
const MAX_QUOTE_CONTEXT_CHARS: usize = 256;

/// A normalized PDF-space rect `[x0, y0, x1, y1]`, origin bottom-left, 0..1,
/// unrotated PDF coordinates.
pub type NormalizedRect = [f64; 4];

/// Request to create a Highlight anchored to source PDF text.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateHighlightRequest {
    pub paper_id: String,
    pub page_index: i64,
    pub text_start: i64,
    pub text_end: i64,
    pub quote_exact: String,
    pub quote_prefix: Option<String>,
    pub quote_suffix: Option<String>,
    pub rects: Vec<NormalizedRect>,
    pub color_key: String,
    pub translation_snapshot: Option<String>,
}

/// Request to recolor an existing Highlight. Only the stable color key changes.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateHighlightColorRequest {
    pub paper_id: String,
    pub highlight_id: String,
    pub color_key: String,
}

/// Request to create/update/delete the single Highlight Note for a Highlight.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SetHighlightNoteRequest {
    pub paper_id: String,
    pub highlight_id: String,
    pub body_markdown: String,
}

/// Request to delete a Highlight and its complete dependent closure as one
/// undoable action.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteHighlightRequest {
    pub paper_id: String,
    pub highlight_id: String,
}

/// Single Highlight Note attached to a Highlight.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HighlightNoteView {
    pub body_markdown: String,
    pub created_at: String,
    pub updated_at: String,
}

/// Highlight as persisted in SQLite and returned to the reader.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HighlightView {
    pub id: String,
    pub paper_id: String,
    pub page_index: i64,
    pub text_start: i64,
    pub text_end: i64,
    pub quote_exact: String,
    pub quote_prefix: Option<String>,
    pub quote_suffix: Option<String>,
    pub rects: Vec<NormalizedRect>,
    pub color_key: String,
    pub translation_snapshot: Option<String>,
    pub anchor_status: String,
    pub note: Option<HighlightNoteView>,
    pub created_at: String,
    pub updated_at: String,
}

/// Latest annotation snapshot for one Paper.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnotationSnapshot {
    pub paper_id: String,
    pub highlights: Vec<HighlightView>,
    pub can_undo: bool,
    pub can_redo: bool,
}

/// Dynamic row snapshot used to restore deleted dependency rows verbatim.
#[derive(Debug, Clone)]
struct RowSnapshot {
    table: &'static str,
    columns: Vec<String>,
    values: Vec<Value>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct NoteSnapshot {
    body_markdown: String,
    created_at: String,
    updated_at: String,
}

/// Complete dependency closure captured when deleting a Highlight.
#[derive(Debug, Clone)]
struct DependencyClosure {
    highlight: RowSnapshot,
    notes: Vec<RowSnapshot>,
    threads: Vec<RowSnapshot>,
    messages: Vec<RowSnapshot>,
    excerpts: Vec<RowSnapshot>,
}

#[derive(Debug, Clone)]
enum HistoryOp {
    CreateHighlight {
        highlight: RowSnapshot,
        /// Dependency closure captured before undoing the creation, so redo
        /// restores Highlight Note / AI Excerpts / AI Threads & Messages too.
        closure: Option<DependencyClosure>,
    },
    DeleteHighlight {
        closure: DependencyClosure,
    },
    RecolorHighlight {
        highlight_id: String,
        before_color: String,
        before_updated_at: String,
        after_color: String,
        after_updated_at: String,
    },
    SetNote {
        highlight_id: String,
        before: Option<NoteSnapshot>,
        after: Option<NoteSnapshot>,
    },
}

#[derive(Debug, Default)]
struct PaperHistory {
    undo: Vec<HistoryOp>,
    redo: Vec<HistoryOp>,
}

impl PaperHistory {
    fn push(&mut self, op: HistoryOp) {
        self.redo.clear();
        self.undo.push(op);
        if self.undo.len() > MAX_HISTORY_STEPS {
            let overflow = self.undo.len() - MAX_HISTORY_STEPS;
            self.undo.drain(0..overflow);
        }
    }
}

/// Rust-side, per-paper annotation undo/redo stacks (session memory only).
#[derive(Debug, Default)]
pub struct AnnotationHistory {
    inner: Mutex<HashMap<String, PaperHistory>>,
}

impl AnnotationHistory {
    pub fn new() -> Self {
        Self::default()
    }

    /// Drop all in-memory undo/redo stacks (used after a backup restore).
    pub fn clear(&self) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.clear();
        }
    }

    /// Drop all in-memory undo/redo history for a Paper (used when the PDF is
    /// replaced or the Paper is hard-deleted). Not itself an undoable step.
    pub fn clear_paper(&self, paper_id: &str) {
        let mut guard = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.remove(paper_id);
    }

    fn with_paper<T>(
        &self,
        paper_id: &str,
        f: impl FnOnce(&mut PaperHistory) -> Result<T, AppError>,
    ) -> Result<T, AppError> {
        let mut guard = self
            .inner
            .lock()
            .map_err(|_| AppError::internal("annotation history lock poisoned"))?;
        let session = guard.entry(paper_id.to_string()).or_default();
        f(session)
    }
}

fn validate_highlight_id(highlight_id: &str) -> Result<(), AppError> {
    if !is_uuid_v7(highlight_id) {
        return Err(AppError::validation("highlight id 必须是 UUIDv7").with_field("highlightId"));
    }
    Ok(())
}

fn validate_color_key(color_key: &str) -> Result<(), AppError> {
    if !COLOR_KEYS.contains(&color_key) {
        return Err(
            AppError::validation("高亮颜色必须是 yellow/green/blue/pink/purple 之一")
                .with_field("colorKey"),
        );
    }
    Ok(())
}

fn validate_rects(rects: &[NormalizedRect]) -> Result<(), AppError> {
    for rect in rects {
        if !rect
            .iter()
            .all(|value| value.is_finite() && (0.0..=1.0).contains(value))
        {
            return Err(
                AppError::validation("高亮 rect 必须是 0..1 的归一化 PDF 空间坐标")
                    .with_field("rects"),
            );
        }
        if rect[2] <= rect[0] || rect[3] <= rect[1] {
            return Err(
                AppError::validation("高亮 rect 必须满足 x0<x1 且 y0<y1").with_field("rects")
            );
        }
    }
    Ok(())
}

fn validate_create_request(request: &CreateHighlightRequest) -> Result<(), AppError> {
    validate_paper_id(&request.paper_id)?;
    if request.page_index < 0 {
        return Err(AppError::validation("页码不能为负数").with_field("pageIndex"));
    }
    if request.text_start < 0 {
        return Err(AppError::validation("text_start 不能为负数").with_field("textStart"));
    }
    if request.text_end <= request.text_start {
        return Err(AppError::validation("text_end 必须大于 text_start").with_field("textEnd"));
    }
    if request.quote_exact.trim().is_empty() {
        return Err(AppError::validation("原文引文不能为空").with_field("quoteExact"));
    }
    if let Some(prefix) = &request.quote_prefix {
        if prefix.chars().count() > MAX_QUOTE_CONTEXT_CHARS {
            return Err(AppError::validation("quote_prefix 过长").with_field("quotePrefix"));
        }
    }
    if let Some(suffix) = &request.quote_suffix {
        if suffix.chars().count() > MAX_QUOTE_CONTEXT_CHARS {
            return Err(AppError::validation("quote_suffix 过长").with_field("quoteSuffix"));
        }
    }
    validate_rects(&request.rects)?;
    validate_color_key(&request.color_key)?;
    if let Some(snapshot) = &request.translation_snapshot {
        if snapshot.chars().count() > 100_000 {
            return Err(AppError::validation("译文快照过长").with_field("translationSnapshot"));
        }
    }
    Ok(())
}

fn ensure_paper_exists(conn: &Connection, paper_id: &str) -> Result<(), AppError> {
    let exists: Option<i64> = conn
        .query_row("SELECT 1 FROM papers WHERE id = ?1", [paper_id], |row| {
            row.get(0)
        })
        .optional()
        .map_err(|e| AppError::from_sqlite("failed to look up paper", &e))?;
    if exists.is_none() {
        return Err(AppError::not_found("找不到对应的论文").with_field("paperId"));
    }
    Ok(())
}

fn parse_rects(raw: &str) -> Result<Vec<NormalizedRect>, AppError> {
    serde_json::from_str(raw)
        .map_err(|_| AppError::database("stored highlight rects are invalid JSON"))
}

fn load_snapshot_in_conn(
    conn: &Connection,
    paper_id: &str,
    history: &PaperHistory,
) -> Result<AnnotationSnapshot, AppError> {
    let mut stmt = conn
        .prepare(
            "SELECT h.id, h.paper_id, h.page_index, h.text_start, h.text_end,
                    h.quote_exact, h.quote_prefix, h.quote_suffix, h.rects_json,
                    h.color_key, h.translation_snapshot, h.anchor_status,
                    h.created_at, h.updated_at,
                    n.body_markdown, n.created_at, n.updated_at
             FROM highlights h
             LEFT JOIN highlight_notes n ON n.highlight_id = h.id
             WHERE h.paper_id = ?1
             ORDER BY h.page_index ASC, h.created_at ASC, h.id ASC",
        )
        .map_err(|e| AppError::from_sqlite("failed to prepare highlight query", &e))?;
    let rows = stmt
        .query_map([paper_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, i64>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, Option<String>>(6)?,
                row.get::<_, Option<String>>(7)?,
                row.get::<_, String>(8)?,
                row.get::<_, String>(9)?,
                row.get::<_, Option<String>>(10)?,
                row.get::<_, String>(11)?,
                row.get::<_, String>(12)?,
                row.get::<_, String>(13)?,
                row.get::<_, Option<String>>(14)?,
                row.get::<_, Option<String>>(15)?,
                row.get::<_, Option<String>>(16)?,
            ))
        })
        .map_err(|e| AppError::from_sqlite("failed to query highlights", &e))?;

    let mut highlights = Vec::new();
    for row in rows {
        let (
            id,
            paper_id_value,
            page_index,
            text_start,
            text_end,
            quote_exact,
            quote_prefix,
            quote_suffix,
            rects_json,
            color_key,
            translation_snapshot,
            anchor_status,
            created_at,
            updated_at,
            note_body,
            note_created_at,
            note_updated_at,
        ) = row.map_err(|e| AppError::from_sqlite("failed to read highlight row", &e))?;
        let note = match (note_body, note_created_at, note_updated_at) {
            (Some(body_markdown), Some(created_at), Some(updated_at)) => Some(HighlightNoteView {
                body_markdown,
                created_at,
                updated_at,
            }),
            _ => None,
        };
        highlights.push(HighlightView {
            id,
            paper_id: paper_id_value,
            page_index,
            text_start,
            text_end,
            quote_exact,
            quote_prefix,
            quote_suffix,
            rects: parse_rects(&rects_json)?,
            color_key,
            translation_snapshot,
            anchor_status,
            note,
            created_at,
            updated_at,
        });
    }
    Ok(AnnotationSnapshot {
        paper_id: paper_id.to_string(),
        highlights,
        can_undo: !history.undo.is_empty(),
        can_redo: !history.redo.is_empty(),
    })
}

/// Load the latest annotation snapshot for a Paper.
pub fn load_snapshot(
    db: &Database,
    history: &AnnotationHistory,
    paper_id: &str,
) -> Result<AnnotationSnapshot, AppError> {
    validate_paper_id(paper_id)?;
    history.with_paper(paper_id, |session| {
        db.with_conn(|conn| {
            ensure_paper_exists(conn, paper_id)?;
            load_snapshot_in_conn(conn, paper_id, session)
        })
    })
}

fn fetch_rows(
    conn: &Connection,
    table: &'static str,
    sql: &str,
    id: &str,
) -> Result<Vec<RowSnapshot>, AppError> {
    let mut stmt = conn
        .prepare(sql)
        .map_err(|e| AppError::from_sqlite("failed to prepare dependency query", &e))?;
    let columns: Vec<String> = stmt.column_names().map(|name| name.to_string()).collect();
    let mapped = stmt
        .query_map([id], |row| {
            let mut values = Vec::with_capacity(columns.len());
            for index in 0..columns.len() {
                values.push(row.get::<_, Value>(index)?);
            }
            Ok(RowSnapshot {
                table,
                columns: columns.clone(),
                values,
            })
        })
        .map_err(|e| AppError::from_sqlite("failed to query dependency rows", &e))?;
    let mut rows = Vec::new();
    for row in mapped {
        rows.push(row.map_err(|e| AppError::from_sqlite("failed to read dependency row", &e))?);
    }
    Ok(rows)
}

fn insert_row(conn: &Connection, row: &RowSnapshot) -> Result<(), AppError> {
    let placeholders = vec!["?"; row.columns.len()].join(", ");
    let sql = format!(
        "INSERT INTO {} ({}) VALUES ({})",
        row.table,
        row.columns.join(", "),
        placeholders
    );
    conn.execute(&sql, rusqlite::params_from_iter(row.values.iter()))
        .map_err(|e| AppError::from_sqlite("failed to restore annotation row", &e))?;
    Ok(())
}

fn capture_and_delete_highlight_closure(
    conn: &Connection,
    highlight_id: &str,
) -> Result<DependencyClosure, AppError> {
    let highlight = fetch_rows(
        conn,
        "highlights",
        "SELECT * FROM highlights WHERE id = ?1",
        highlight_id,
    )?
    .into_iter()
    .next()
    .ok_or_else(|| AppError::not_found("找不到要高亮删除的标注").with_field("highlightId"))?;
    let notes = fetch_rows(
        conn,
        "highlight_notes",
        "SELECT * FROM highlight_notes WHERE highlight_id = ?1",
        highlight_id,
    )?;
    let threads = fetch_rows(
        conn,
        "ai_threads",
        "SELECT * FROM ai_threads WHERE highlight_id = ?1",
        highlight_id,
    )?;
    let messages = fetch_rows(
        conn,
        "ai_messages",
        "SELECT m.* FROM ai_messages m
         JOIN ai_threads t ON t.id = m.thread_id
         WHERE t.highlight_id = ?1
         ORDER BY m.thread_id, m.sequence_no",
        highlight_id,
    )?;
    let excerpts = fetch_rows(
        conn,
        "ai_excerpts",
        "SELECT * FROM ai_excerpts
         WHERE highlight_id = ?1
            OR source_thread_id IN (SELECT id FROM ai_threads WHERE highlight_id = ?1)
            OR source_message_id IN (
              SELECT m.id FROM ai_messages m
              JOIN ai_threads t ON t.id = m.thread_id
              WHERE t.highlight_id = ?1
            )
         ORDER BY created_at, id",
        highlight_id,
    )?;

    // Delete dependents explicitly (deepest first) so every affected row is
    // captured in the closure, including excerpts whose source message lives
    // on a thread anchored to this Highlight.
    conn.execute(
        "DELETE FROM ai_excerpts
         WHERE highlight_id = ?1
            OR source_thread_id IN (SELECT id FROM ai_threads WHERE highlight_id = ?1)
            OR source_message_id IN (
              SELECT m.id FROM ai_messages m
              JOIN ai_threads t ON t.id = m.thread_id
              WHERE t.highlight_id = ?1
            )",
        [highlight_id],
    )
    .map_err(|e| AppError::from_sqlite("failed to delete dependent AI excerpts", &e))?;
    conn.execute(
        "DELETE FROM ai_messages
         WHERE thread_id IN (SELECT id FROM ai_threads WHERE highlight_id = ?1)",
        [highlight_id],
    )
    .map_err(|e| AppError::from_sqlite("failed to delete dependent AI messages", &e))?;
    conn.execute(
        "DELETE FROM ai_threads WHERE highlight_id = ?1",
        [highlight_id],
    )
    .map_err(|e| AppError::from_sqlite("failed to delete dependent AI threads", &e))?;
    conn.execute(
        "DELETE FROM highlight_notes WHERE highlight_id = ?1",
        [highlight_id],
    )
    .map_err(|e| AppError::from_sqlite("failed to delete highlight note", &e))?;
    conn.execute("DELETE FROM highlights WHERE id = ?1", [highlight_id])
        .map_err(|e| AppError::from_sqlite("failed to delete highlight", &e))?;

    Ok(DependencyClosure {
        highlight,
        notes,
        threads,
        messages,
        excerpts,
    })
}

fn insert_rows_with_deferred_order(
    conn: &Connection,
    table: &'static str,
    rows: &[RowSnapshot],
) -> Result<(), AppError> {
    let mut remaining: Vec<&RowSnapshot> = rows.iter().collect();
    while !remaining.is_empty() {
        let mut next_remaining = Vec::new();
        let mut last_error: Option<AppError> = None;
        let mut progress = false;
        for row in remaining {
            match insert_row(conn, row) {
                Ok(()) => progress = true,
                Err(err) => {
                    last_error = Some(err);
                    next_remaining.push(row);
                }
            }
        }
        if !progress {
            return Err(last_error
                .unwrap_or_else(|| AppError::database(format!("failed to restore {table} rows"))));
        }
        remaining = next_remaining;
    }
    Ok(())
}

fn restore_closure(conn: &Connection, closure: &DependencyClosure) -> Result<(), AppError> {
    insert_row(conn, &closure.highlight)?;
    for note in &closure.notes {
        insert_row(conn, note)?;
    }
    for thread in &closure.threads {
        insert_row(conn, thread)?;
    }
    insert_rows_with_deferred_order(conn, "ai_messages", &closure.messages)?;
    for excerpt in &closure.excerpts {
        insert_row(conn, excerpt)?;
    }
    Ok(())
}

fn fetch_note_snapshot(
    conn: &Connection,
    highlight_id: &str,
) -> Result<Option<NoteSnapshot>, AppError> {
    conn.query_row(
        "SELECT body_markdown, created_at, updated_at
         FROM highlight_notes WHERE highlight_id = ?1",
        [highlight_id],
        |row| {
            Ok(NoteSnapshot {
                body_markdown: row.get(0)?,
                created_at: row.get(1)?,
                updated_at: row.get(2)?,
            })
        },
    )
    .optional()
    .map_err(|e| AppError::from_sqlite("failed to load highlight note", &e))
}

fn apply_note_state(
    conn: &Connection,
    highlight_id: &str,
    note: &Option<NoteSnapshot>,
) -> Result<(), AppError> {
    match note {
        Some(note) => {
            conn.execute(
                "INSERT INTO highlight_notes
                   (highlight_id, body_markdown, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(highlight_id) DO UPDATE SET
                   body_markdown = excluded.body_markdown,
                   created_at = excluded.created_at,
                   updated_at = excluded.updated_at",
                params![
                    highlight_id,
                    note.body_markdown,
                    note.created_at,
                    note.updated_at
                ],
            )
            .map_err(|e| AppError::from_sqlite("failed to restore highlight note", &e))?;
        }
        None => {
            conn.execute(
                "DELETE FROM highlight_notes WHERE highlight_id = ?1",
                [highlight_id],
            )
            .map_err(|e| AppError::from_sqlite("failed to remove highlight note", &e))?;
        }
    }
    Ok(())
}

fn apply_undo(conn: &Connection, op: &mut HistoryOp) -> Result<(), AppError> {
    match op {
        HistoryOp::CreateHighlight { highlight, closure } => {
            if let Some(id) = row_text(highlight, "id") {
                let captured = capture_and_delete_highlight_closure(conn, id)?;
                *closure = Some(captured);
            }
        }
        HistoryOp::DeleteHighlight { closure } => restore_closure(conn, closure)?,
        HistoryOp::RecolorHighlight {
            highlight_id,
            before_color,
            before_updated_at,
            ..
        } => {
            conn.execute(
                "UPDATE highlights SET color_key = ?1, updated_at = ?2 WHERE id = ?3",
                params![before_color.as_str(), before_updated_at.as_str(), highlight_id.as_str()],
            )
            .map_err(|e| AppError::from_sqlite("failed to undo highlight color", &e))?;
        }
        HistoryOp::SetNote {
            highlight_id,
            before,
            ..
        } => apply_note_state(conn, highlight_id, &*before)?,
    }
    Ok(())
}

fn apply_redo(conn: &Connection, op: &mut HistoryOp) -> Result<(), AppError> {
    match op {
        HistoryOp::CreateHighlight { highlight, closure } => {
            if let Some(closure) = closure.as_ref() {
                restore_closure(conn, closure)?;
            } else {
                insert_row(conn, highlight)?;
            }
        }
        HistoryOp::DeleteHighlight { closure } => {
            // Re-capture the closure performed by this redo so a later undo
            // also restores any dependencies added since the original delete.
            let id = row_text(&closure.highlight, "id").unwrap_or_default();
            if !id.is_empty() {
                *closure = capture_and_delete_highlight_closure(conn, id)?;
            }
        }
        HistoryOp::RecolorHighlight {
            highlight_id,
            after_color,
            after_updated_at,
            ..
        } => {
            conn.execute(
                "UPDATE highlights SET color_key = ?1, updated_at = ?2 WHERE id = ?3",
                params![after_color.as_str(), after_updated_at.as_str(), highlight_id.as_str()],
            )
            .map_err(|e| AppError::from_sqlite("failed to redo highlight color", &e))?;
        }
        HistoryOp::SetNote {
            highlight_id,
            after,
            ..
        } => apply_note_state(conn, highlight_id, &*after)?,
    }
    Ok(())
}

fn row_text<'a>(row: &'a RowSnapshot, column: &str) -> Option<&'a str> {
    let index = row.columns.iter().position(|name| name == column)?;
    match row.values.get(index)? {
        Value::Text(text) => Some(text.as_str()),
        _ => None,
    }
}

fn highlight_row_is_owned_by(
    conn: &Connection,
    paper_id: &str,
    highlight_id: &str,
) -> Result<bool, AppError> {
    let exists: Option<i64> = conn
        .query_row(
            "SELECT 1 FROM highlights WHERE id = ?1 AND paper_id = ?2",
            params![highlight_id, paper_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| AppError::from_sqlite("failed to look up highlight", &e))?;
    Ok(exists.is_some())
}

/// Create a Highlight for a source-text Selection. Identical selections reuse
/// the existing Highlight (unique index) and do not add an undo step.
pub fn create_highlight(
    db: &Database,
    history: &AnnotationHistory,
    request: &CreateHighlightRequest,
) -> Result<AnnotationSnapshot, AppError> {
    validate_create_request(request)?;
    let paper_id = request.paper_id.clone();
    history.with_paper(&paper_id, |session| {
        db.with_conn(|conn| {
            ensure_paper_exists(conn, &paper_id)?;
            let tx = conn.transaction().map_err(|e| {
                AppError::from_sqlite("failed to start create highlight transaction", &e)
            })?;

            let existing: Option<String> = tx
                .query_row(
                    "SELECT id FROM highlights
                     WHERE paper_id = ?1 AND page_index = ?2
                       AND text_start = ?3 AND text_end = ?4",
                    params![
                        request.paper_id,
                        request.page_index,
                        request.text_start,
                        request.text_end
                    ],
                    |row| row.get(0),
                )
                .optional()
                .map_err(|e| AppError::from_sqlite("failed to check duplicate highlight", &e))?;
            if existing.is_some() {
                let snapshot = load_snapshot_in_conn(&tx, &paper_id, session)?;
                tx.commit()
                    .map_err(|e| AppError::from_sqlite("failed to finish transaction", &e))?;
                return Ok(snapshot);
            }

            let id = crate::ids::new_uuid_v7();
            let now = crate::clock::now_utc_millis();
            let rects_json = serde_json::to_string(&request.rects)
                .map_err(|_| AppError::validation("无法序列化高亮 rect").with_field("rects"))?;
            let translation_snapshot = request
                .translation_snapshot
                .as_deref()
                .filter(|value| !value.trim().is_empty());
            tx.execute(
                "INSERT INTO highlights
                   (id, paper_id, page_index, text_start, text_end, quote_exact,
                    quote_prefix, quote_suffix, rects_json, color_key,
                    translation_snapshot, anchor_status, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 'valid', ?12, ?12)",
                params![
                    id,
                    request.paper_id,
                    request.page_index,
                    request.text_start,
                    request.text_end,
                    request.quote_exact,
                    request.quote_prefix,
                    request.quote_suffix,
                    rects_json,
                    request.color_key,
                    translation_snapshot,
                    now
                ],
            )
            .map_err(|e| AppError::from_sqlite("failed to insert highlight", &e))?;

            let highlight_row = fetch_rows(
                &tx,
                "highlights",
                "SELECT * FROM highlights WHERE id = ?1",
                &id,
            )?
            .into_iter()
            .next()
            .ok_or_else(|| AppError::internal("inserted highlight was not found"))?;

            tx.commit()
                .map_err(|e| AppError::from_sqlite("failed to commit highlight creation", &e))?;
            session.push(HistoryOp::CreateHighlight {
                highlight: highlight_row,
                closure: None,
            });
            load_snapshot_in_conn(conn, &paper_id, session)
        })
    })
}

/// Change only a Highlight's stable color key.
pub fn update_highlight_color(
    db: &Database,
    history: &AnnotationHistory,
    request: &UpdateHighlightColorRequest,
) -> Result<AnnotationSnapshot, AppError> {
    validate_paper_id(&request.paper_id)?;
    validate_highlight_id(&request.highlight_id)?;
    validate_color_key(&request.color_key)?;
    let paper_id = request.paper_id.clone();
    history.with_paper(&paper_id, |session| {
        db.with_conn(|conn| {
            ensure_paper_exists(conn, &paper_id)?;
            if !highlight_row_is_owned_by(conn, &paper_id, &request.highlight_id)? {
                return Err(AppError::not_found("找不到要改色的高亮").with_field("highlightId"));
            }
            let tx = conn
                .transaction()
                .map_err(|e| AppError::from_sqlite("failed to start recolor transaction", &e))?;
            let (before_color, before_updated_at): (String, String) = tx
                .query_row(
                    "SELECT color_key, updated_at FROM highlights WHERE id = ?1",
                    [&request.highlight_id],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .map_err(|e| AppError::from_sqlite("failed to load highlight color", &e))?;
            if before_color == request.color_key {
                let snapshot = load_snapshot_in_conn(&tx, &paper_id, session)?;
                tx.commit()
                    .map_err(|e| AppError::from_sqlite("failed to finish transaction", &e))?;
                return Ok(snapshot);
            }
            let after_updated_at = crate::clock::now_utc_millis();
            tx.execute(
                "UPDATE highlights SET color_key = ?1, updated_at = ?2 WHERE id = ?3",
                params![request.color_key, after_updated_at, request.highlight_id],
            )
            .map_err(|e| AppError::from_sqlite("failed to update highlight color", &e))?;
            tx.commit()
                .map_err(|e| AppError::from_sqlite("failed to commit highlight recolor", &e))?;
            session.push(HistoryOp::RecolorHighlight {
                highlight_id: request.highlight_id.clone(),
                before_color,
                before_updated_at,
                after_color: request.color_key.clone(),
                after_updated_at,
            });
            load_snapshot_in_conn(conn, &paper_id, session)
        })
    })
}

/// Create, update, or delete the single Highlight Note (empty body deletes the
/// row). Every effective edit is one undo step preserving original timestamps.
pub fn set_highlight_note(
    db: &Database,
    history: &AnnotationHistory,
    request: &SetHighlightNoteRequest,
) -> Result<AnnotationSnapshot, AppError> {
    validate_paper_id(&request.paper_id)?;
    validate_highlight_id(&request.highlight_id)?;
    if request.body_markdown.chars().count() > 200_000 {
        return Err(AppError::validation("Highlight Note 过长").with_field("bodyMarkdown"));
    }
    let paper_id = request.paper_id.clone();
    history.with_paper(&paper_id, |session| {
        db.with_conn(|conn| {
            ensure_paper_exists(conn, &paper_id)?;
            if !highlight_row_is_owned_by(conn, &paper_id, &request.highlight_id)? {
                return Err(AppError::not_found("找不到要写笔记的高亮").with_field("highlightId"));
            }
            let tx = conn.transaction().map_err(|e| {
                AppError::from_sqlite("failed to start highlight note transaction", &e)
            })?;
            let before = fetch_note_snapshot(&tx, &request.highlight_id)?;
            let empty = request.body_markdown.trim().is_empty();
            let after: Option<NoteSnapshot> = if empty {
                None
            } else if let Some(existing) = &before {
                if existing.body_markdown == request.body_markdown {
                    let snapshot = load_snapshot_in_conn(&tx, &paper_id, session)?;
                    tx.commit()
                        .map_err(|e| AppError::from_sqlite("failed to finish transaction", &e))?;
                    return Ok(snapshot);
                }
                let now = crate::clock::now_utc_millis();
                Some(NoteSnapshot {
                    body_markdown: request.body_markdown.clone(),
                    created_at: existing.created_at.clone(),
                    updated_at: now,
                })
            } else {
                let now = crate::clock::now_utc_millis();
                Some(NoteSnapshot {
                    body_markdown: request.body_markdown.clone(),
                    created_at: now.clone(),
                    updated_at: now,
                })
            };
            if before == after {
                let snapshot = load_snapshot_in_conn(&tx, &paper_id, session)?;
                tx.commit()
                    .map_err(|e| AppError::from_sqlite("failed to finish transaction", &e))?;
                return Ok(snapshot);
            }
            apply_note_state(&tx, &request.highlight_id, &after)?;
            tx.commit()
                .map_err(|e| AppError::from_sqlite("failed to commit highlight note", &e))?;
            session.push(HistoryOp::SetNote {
                highlight_id: request.highlight_id.clone(),
                before,
                after,
            });
            load_snapshot_in_conn(conn, &paper_id, session)
        })
    })
}

/// Delete a Highlight plus its Highlight Note, linked AI Excerpts, and AI
/// Threads/Messages anchored to it as one undoable action.
pub fn delete_highlight(
    db: &Database,
    history: &AnnotationHistory,
    request: &DeleteHighlightRequest,
) -> Result<AnnotationSnapshot, AppError> {
    validate_paper_id(&request.paper_id)?;
    validate_highlight_id(&request.highlight_id)?;
    let paper_id = request.paper_id.clone();
    history.with_paper(&paper_id, |session| {
        db.with_conn(|conn| {
            ensure_paper_exists(conn, &paper_id)?;
            if !highlight_row_is_owned_by(conn, &paper_id, &request.highlight_id)? {
                return Err(AppError::not_found("找不到要删除的高亮").with_field("highlightId"));
            }
            let tx = conn.transaction().map_err(|e| {
                AppError::from_sqlite("failed to start highlight delete transaction", &e)
            })?;
            let closure = capture_and_delete_highlight_closure(&tx, &request.highlight_id)?;
            tx.commit()
                .map_err(|e| AppError::from_sqlite("failed to commit highlight deletion", &e))?;
            session.push(HistoryOp::DeleteHighlight { closure });
            load_snapshot_in_conn(conn, &paper_id, session)
        })
    })
}

/// Undo the most recent annotation mutation for a Paper.
pub fn undo(
    db: &Database,
    history: &AnnotationHistory,
    paper_id: &str,
) -> Result<AnnotationSnapshot, AppError> {
    validate_paper_id(paper_id)?;
    history.with_paper(paper_id, |session| {
        db.with_conn(|conn| {
            ensure_paper_exists(conn, paper_id)?;
            let Some(mut op) = session.undo.pop() else {
                return load_snapshot_in_conn(conn, paper_id, session);
            };
            let tx = conn
                .transaction()
                .map_err(|e| AppError::from_sqlite("failed to start undo transaction", &e))?;
            if let Err(err) = apply_undo(&tx, &mut op) {
                session.undo.push(op);
                return Err(err);
            }
            tx.commit()
                .map_err(|e| AppError::from_sqlite("failed to commit undo transaction", &e))?;
            session.redo.push(op);
            load_snapshot_in_conn(conn, paper_id, session)
        })
    })
}

/// Redo the most recently undone annotation mutation for a Paper.
pub fn redo(
    db: &Database,
    history: &AnnotationHistory,
    paper_id: &str,
) -> Result<AnnotationSnapshot, AppError> {
    validate_paper_id(paper_id)?;
    history.with_paper(paper_id, |session| {
        db.with_conn(|conn| {
            ensure_paper_exists(conn, paper_id)?;
            let Some(mut op) = session.redo.pop() else {
                return load_snapshot_in_conn(conn, paper_id, session);
            };
            let tx = conn
                .transaction()
                .map_err(|e| AppError::from_sqlite("failed to start redo transaction", &e))?;
            if let Err(err) = apply_redo(&tx, &mut op) {
                session.redo.push(op);
                return Err(err);
            }
            tx.commit()
                .map_err(|e| AppError::from_sqlite("failed to commit redo transaction", &e))?;
            session.undo.push(op);
            load_snapshot_in_conn(conn, paper_id, session)
        })
    })
}
