//! Explicit, independently editable AI Excerpts saved from complete AI answers.
//!
//! An AI Excerpt is never created automatically and never changes its source
//! Highlight or AI Thread. Saving from the same source message is idempotent;
//! regenerated answers require an explicit update rather than silently
//! overwriting or duplicating a saved excerpt.

use crate::ai::context::{AiAnchorKind, AiAnchorSnapshot};
use crate::db::Database;
use crate::error::AppError;
use crate::ids::is_uuid_v7;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

const MAX_QUESTION_CHARS: usize = 20_000;
const MAX_ANSWER_CHARS: usize = 200_000;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiExcerptView {
    pub id: String,
    pub paper_id: String,
    pub highlight_id: Option<String>,
    pub anchor_kind: AiAnchorKind,
    pub page_index: Option<i64>,
    pub anchor: AiAnchorSnapshot,
    pub question_markdown: String,
    pub answer_markdown: String,
    pub provider_id: String,
    pub model_id: String,
    pub prompt_version: String,
    pub source_thread_id: Option<String>,
    pub source_message_id: Option<String>,
    pub source_question_message_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveAiExcerptRequest {
    pub paper_id: String,
    pub assistant_message_id: String,
    #[serde(default)]
    pub page_index: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveAiExcerptResult {
    pub excerpt: AiExcerptView,
    pub created: bool,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateAiExcerptFromMessageRequest {
    pub paper_id: String,
    pub excerpt_id: String,
    pub assistant_message_id: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditAiExcerptRequest {
    pub paper_id: String,
    pub excerpt_id: String,
    #[serde(default)]
    pub question_markdown: Option<String>,
    #[serde(default)]
    pub answer_markdown: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteAiExcerptRequest {
    pub paper_id: String,
    pub excerpt_id: String,
}

fn validate_paper_id(paper_id: &str) -> Result<(), AppError> {
    if !is_uuid_v7(paper_id) {
        return Err(AppError::validation("paper id 必须是 UUIDv7").with_field("paperId"));
    }
    Ok(())
}

fn validate_excerpt_id(excerpt_id: &str) -> Result<(), AppError> {
    if !is_uuid_v7(excerpt_id) {
        return Err(AppError::validation("excerpt id 必须是 UUIDv7").with_field("excerptId"));
    }
    Ok(())
}

fn validate_message_id(message_id: &str) -> Result<(), AppError> {
    if !is_uuid_v7(message_id) {
        return Err(
            AppError::validation("message id 必须是 UUIDv7").with_field("assistantMessageId")
        );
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

fn parse_anchor_kind(value: &str) -> Result<AiAnchorKind, AppError> {
    match value {
        "highlight" => Ok(AiAnchorKind::Highlight),
        "selection" => Ok(AiAnchorKind::Selection),
        "text_block" => Ok(AiAnchorKind::TextBlock),
        "page" => Ok(AiAnchorKind::Page),
        "paper" => Ok(AiAnchorKind::Paper),
        _ => Err(AppError::database(
            "stored AI excerpt anchor kind is invalid",
        )),
    }
}

fn parse_anchor_snapshot(raw: &str) -> Result<AiAnchorSnapshot, AppError> {
    serde_json::from_str(raw).map_err(|_| AppError::database("stored AI excerpt anchor is invalid"))
}

struct ExcerptRow {
    id: String,
    paper_id: String,
    highlight_id: Option<String>,
    anchor_kind: String,
    page_index: Option<i64>,
    anchor_json: String,
    question_markdown: String,
    answer_markdown: String,
    provider_id: String,
    model_id: String,
    prompt_version: String,
    source_thread_id: Option<String>,
    source_message_id: Option<String>,
    source_question_message_id: Option<String>,
    created_at: String,
    updated_at: String,
}

const EXCERPT_SELECT: &str =
    "SELECT e.id, e.paper_id, e.highlight_id, e.anchor_kind, e.page_index, e.anchor_json,
            e.question_markdown, e.answer_markdown, e.provider_id, e.model_id,
            e.prompt_version, e.source_thread_id, e.source_message_id,
            (SELECT m.in_reply_to_id FROM ai_messages m WHERE m.id = e.source_message_id)
              AS source_question_message_id,
            e.created_at, e.updated_at
     FROM ai_excerpts e";

fn row_to_excerpt(row: &rusqlite::Row<'_>) -> rusqlite::Result<ExcerptRow> {
    Ok(ExcerptRow {
        id: row.get(0)?,
        paper_id: row.get(1)?,
        highlight_id: row.get(2)?,
        anchor_kind: row.get(3)?,
        page_index: row.get(4)?,
        anchor_json: row.get(5)?,
        question_markdown: row.get(6)?,
        answer_markdown: row.get(7)?,
        provider_id: row.get(8)?,
        model_id: row.get(9)?,
        prompt_version: row.get(10)?,
        source_thread_id: row.get(11)?,
        source_message_id: row.get(12)?,
        source_question_message_id: row.get(13)?,
        created_at: row.get(14)?,
        updated_at: row.get(15)?,
    })
}

fn excerpt_view_from_row(row: ExcerptRow) -> Result<AiExcerptView, AppError> {
    Ok(AiExcerptView {
        id: row.id,
        paper_id: row.paper_id,
        highlight_id: row.highlight_id,
        anchor_kind: parse_anchor_kind(&row.anchor_kind)?,
        page_index: row.page_index,
        anchor: parse_anchor_snapshot(&row.anchor_json)?,
        question_markdown: row.question_markdown,
        answer_markdown: row.answer_markdown,
        provider_id: row.provider_id,
        model_id: row.model_id,
        prompt_version: row.prompt_version,
        source_thread_id: row.source_thread_id,
        source_message_id: row.source_message_id,
        source_question_message_id: row.source_question_message_id,
        created_at: row.created_at,
        updated_at: row.updated_at,
    })
}

fn load_excerpt_in_conn(
    conn: &Connection,
    paper_id: &str,
    excerpt_id: &str,
) -> Result<AiExcerptView, AppError> {
    let row = conn
        .query_row(
            &format!("{EXCERPT_SELECT} WHERE e.id = ?1 AND e.paper_id = ?2"),
            params![excerpt_id, paper_id],
            row_to_excerpt,
        )
        .optional()
        .map_err(|e| AppError::from_sqlite("failed to load AI excerpt", &e))?;
    let Some(row) = row else {
        return Err(AppError::not_found("找不到指定的 AI 摘录").with_field("excerptId"));
    };
    excerpt_view_from_row(row)
}

fn load_excerpt_by_source_message(
    conn: &Connection,
    message_id: &str,
) -> Result<Option<AiExcerptView>, AppError> {
    let row = conn
        .query_row(
            &format!("{EXCERPT_SELECT} WHERE e.source_message_id = ?1"),
            [message_id],
            row_to_excerpt,
        )
        .optional()
        .map_err(|e| AppError::from_sqlite("failed to load AI excerpt", &e))?;
    row.map(excerpt_view_from_row).transpose()
}

struct AssistantContext {
    thread_id: String,
    paper_id: String,
    anchor_kind: String,
    anchor_json: String,
    content_markdown: String,
    in_reply_to_id: Option<String>,
    provider_id: Option<String>,
    model_id: Option<String>,
    prompt_version: Option<String>,
}

fn load_assistant_context(
    conn: &Connection,
    message_id: &str,
) -> Result<AssistantContext, AppError> {
    let row = conn
        .query_row(
            "SELECT m.thread_id, t.paper_id, t.anchor_kind, t.anchor_json,
                    m.role, m.status, m.content_markdown, m.in_reply_to_id,
                    m.provider_id, m.model_id, m.prompt_version
             FROM ai_messages m
             JOIN ai_threads t ON t.id = m.thread_id
             WHERE m.id = ?1",
            [message_id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, String>(5)?,
                    row.get::<_, String>(6)?,
                    row.get::<_, Option<String>>(7)?,
                    row.get::<_, Option<String>>(8)?,
                    row.get::<_, Option<String>>(9)?,
                    row.get::<_, Option<String>>(10)?,
                ))
            },
        )
        .optional()
        .map_err(|e| AppError::from_sqlite("failed to load AI message", &e))?;
    let Some((
        thread_id,
        paper_id,
        anchor_kind,
        anchor_json,
        role,
        status,
        content_markdown,
        in_reply_to_id,
        provider_id,
        model_id,
        prompt_version,
    )) = row
    else {
        return Err(AppError::not_found("找不到要保存的 AI 回答").with_field("assistantMessageId"));
    };
    if role != "assistant" {
        return Err(AppError::validation("只能保存 assistant 回答为 AI Excerpt")
            .with_field("assistantMessageId"));
    }
    if status != "complete" {
        return Err(
            AppError::validation("只有完整完成的回答才能保存为 AI Excerpt，请先重新生成")
                .with_field("assistantMessageId"),
        );
    }
    if content_markdown.trim().is_empty() {
        return Err(AppError::validation("回答内容为空，无法保存为 AI Excerpt")
            .with_field("assistantMessageId"));
    }
    Ok(AssistantContext {
        thread_id,
        paper_id,
        anchor_kind,
        anchor_json,
        content_markdown,
        in_reply_to_id,
        provider_id,
        model_id,
        prompt_version,
    })
}

fn load_question_markdown(
    conn: &Connection,
    question_message_id: Option<&str>,
) -> Result<Option<String>, AppError> {
    let Some(message_id) = question_message_id else {
        return Ok(None);
    };
    let content: Option<String> = conn
        .query_row(
            "SELECT content_markdown FROM ai_messages
             WHERE id = ?1 AND role = 'user'",
            [message_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| AppError::from_sqlite("failed to load AI question", &e))?;
    Ok(content)
}

fn require_non_empty_field(
    value: Option<&str>,
    label: &str,
    field: &str,
) -> Result<String, AppError> {
    match value.map(str::trim).filter(|value| !value.is_empty()) {
        Some(value) => Ok(value.to_string()),
        None => Err(
            AppError::validation(format!("该回答缺少{label}，无法保存为 AI Excerpt"))
                .with_field(field),
        ),
    }
}

/// Save a complete assistant answer as an AI Excerpt. Idempotent per source
/// message; does not alter the source Highlight or AI Thread.
pub fn save_excerpt(
    db: &Database,
    request: &SaveAiExcerptRequest,
) -> Result<SaveAiExcerptResult, AppError> {
    validate_paper_id(&request.paper_id)?;
    validate_message_id(&request.assistant_message_id)?;
    if let Some(page_index) = request.page_index {
        if page_index < 0 {
            return Err(AppError::validation("页码不能为负数").with_field("pageIndex"));
        }
    }
    db.with_conn(|conn| {
        ensure_paper_exists(conn, &request.paper_id)?;
        let assistant = load_assistant_context(conn, &request.assistant_message_id)?;
        if assistant.paper_id != request.paper_id {
            return Err(
                AppError::validation("该回答不属于指定论文").with_field("assistantMessageId")
            );
        }
        require_non_empty_field(assistant.provider_id.as_deref(), " Provider", "providerId")?;
        require_non_empty_field(assistant.model_id.as_deref(), "模型", "modelId")?;
        require_non_empty_field(
            assistant.prompt_version.as_deref(),
            " prompt version",
            "promptVersion",
        )?;

        // Same source message: idempotent, return the existing excerpt as-is.
        if let Some(existing) = load_excerpt_by_source_message(conn, &request.assistant_message_id)?
        {
            return Ok(SaveAiExcerptResult {
                excerpt: existing,
                created: false,
            });
        }

        // A regenerated answer for the same question turn must use the
        // explicit update path, never silently create a second excerpt.
        if let Some(question_message_id) = assistant.in_reply_to_id.as_deref() {
            let duplicate_turn: Option<String> = conn
                .query_row(
                    "SELECT e.id FROM ai_excerpts e
                     JOIN ai_messages m ON m.id = e.source_message_id
                     WHERE e.source_thread_id = ?1
                       AND m.in_reply_to_id = ?2
                       AND e.source_message_id IS NOT NULL
                     LIMIT 1",
                    params![assistant.thread_id, question_message_id],
                    |row| row.get(0),
                )
                .optional()
                .map_err(|e| AppError::from_sqlite("failed to check saved AI excerpts", &e))?;
            if duplicate_turn.is_some() {
                return Err(AppError::conflict(
                    "该问题已有保存的 AI 摘录；请使用“更新已保存摘录”显式更新",
                )
                .with_field("assistantMessageId"));
            }
        }

        let mut snapshot = parse_anchor_snapshot(&assistant.anchor_json)?;
        if let Some(page_index) = request.page_index {
            if snapshot.page_index.is_none() {
                snapshot.page_index = Some(page_index);
            }
        }
        let anchor_kind = parse_anchor_kind(&assistant.anchor_kind)?;
        if snapshot.kind != anchor_kind {
            return Err(AppError::database(
                "stored AI thread anchor kind is inconsistent",
            ));
        }
        let page_index = snapshot.page_index;
        let anchor_json = serde_json::to_string(&snapshot)
            .map_err(|_| AppError::validation("无法序列化 AI 摘录锚点").with_field("anchor"))?;
        let question_markdown =
            load_question_markdown(conn, assistant.in_reply_to_id.as_deref())?.unwrap_or_default();
        let now = crate::clock::now_utc_millis();
        let id = crate::ids::new_uuid_v7();
        let provider_id = assistant.provider_id.clone().unwrap_or_default();
        let model_id = assistant.model_id.clone().unwrap_or_default();
        let prompt_version = assistant.prompt_version.clone().unwrap_or_default();
        conn.execute(
            "INSERT INTO ai_excerpts
               (id, paper_id, highlight_id, anchor_kind, page_index, anchor_json,
                question_markdown, answer_markdown, provider_id, model_id, prompt_version,
                source_thread_id, source_message_id, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?14)",
            params![
                id,
                request.paper_id,
                snapshot.highlight_id,
                anchor_kind.as_str(),
                page_index,
                anchor_json,
                question_markdown,
                assistant.content_markdown,
                provider_id,
                model_id,
                prompt_version,
                assistant.thread_id,
                request.assistant_message_id,
                now
            ],
        )
        .map_err(|e| AppError::from_sqlite("failed to save AI excerpt", &e))?;
        let excerpt = load_excerpt_in_conn(conn, &request.paper_id, &id)?;
        Ok(SaveAiExcerptResult {
            excerpt,
            created: true,
        })
    })
}

/// Explicitly update a saved excerpt from a regenerated complete answer of the
/// same question turn. Keeps the excerpt id/created_at; never auto-called.
pub fn update_excerpt_from_message(
    db: &Database,
    request: &UpdateAiExcerptFromMessageRequest,
) -> Result<AiExcerptView, AppError> {
    validate_paper_id(&request.paper_id)?;
    validate_excerpt_id(&request.excerpt_id)?;
    validate_message_id(&request.assistant_message_id)?;
    db.with_conn(|conn| {
        ensure_paper_exists(conn, &request.paper_id)?;
        let existing = load_excerpt_in_conn(conn, &request.paper_id, &request.excerpt_id)?;
        let assistant = load_assistant_context(conn, &request.assistant_message_id)?;
        if assistant.paper_id != request.paper_id {
            return Err(
                AppError::validation("该回答不属于指定论文").with_field("assistantMessageId")
            );
        }
        if let Some(source_thread_id) = existing.source_thread_id.as_deref() {
            if source_thread_id != assistant.thread_id {
                return Err(AppError::validation("只能更新同一 AI 线程的已保存摘录")
                    .with_field("excerptId"));
            }
        }
        if let Some(old_source_message) = existing.source_message_id.as_deref() {
            if old_source_message != request.assistant_message_id {
                let old_reply: Option<Option<String>> = conn
                    .query_row(
                        "SELECT in_reply_to_id FROM ai_messages WHERE id = ?1",
                        [old_source_message],
                        |row| row.get(0),
                    )
                    .optional()
                    .map_err(|e| {
                        AppError::from_sqlite("failed to load saved excerpt source", &e)
                    })?;
                if let Some(Some(old_question)) = old_reply {
                    if Some(old_question) != assistant.in_reply_to_id {
                        return Err(AppError::validation(
                            "只能从同一问题的重新生成回答更新已保存摘录",
                        )
                        .with_field("assistantMessageId"));
                    }
                }
            }
        }
        let other: Option<String> = conn
            .query_row(
                "SELECT id FROM ai_excerpts
                 WHERE source_message_id = ?1 AND id <> ?2",
                params![request.assistant_message_id, request.excerpt_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| AppError::from_sqlite("failed to check duplicate AI excerpt", &e))?;
        if other.is_some() {
            return Err(
                AppError::conflict("该回答已有对应的 AI 摘录").with_field("assistantMessageId")
            );
        }
        let provider_id =
            require_non_empty_field(assistant.provider_id.as_deref(), " Provider", "providerId")?;
        let model_id = require_non_empty_field(assistant.model_id.as_deref(), "模型", "modelId")?;
        let prompt_version = require_non_empty_field(
            assistant.prompt_version.as_deref(),
            " prompt version",
            "promptVersion",
        )?;
        let question_markdown = load_question_markdown(conn, assistant.in_reply_to_id.as_deref())?
            .filter(|value| !value.trim().is_empty())
            .unwrap_or(existing.question_markdown);
        let now = crate::clock::now_utc_millis();
        conn.execute(
            "UPDATE ai_excerpts
             SET question_markdown = ?1, answer_markdown = ?2, provider_id = ?3,
                 model_id = ?4, prompt_version = ?5, source_thread_id = ?6,
                 source_message_id = ?7, updated_at = ?8
             WHERE id = ?9 AND paper_id = ?10",
            params![
                question_markdown,
                assistant.content_markdown,
                provider_id,
                model_id,
                prompt_version,
                assistant.thread_id,
                request.assistant_message_id,
                now,
                request.excerpt_id,
                request.paper_id
            ],
        )
        .map_err(|e| AppError::from_sqlite("failed to update AI excerpt from answer", &e))?;
        load_excerpt_in_conn(conn, &request.paper_id, &request.excerpt_id)
    })
}

/// Independently edit an AI Excerpt's question/answer. Never touches the
/// source Highlight, AI Thread, or messages.
pub fn edit_excerpt(
    db: &Database,
    request: &EditAiExcerptRequest,
) -> Result<AiExcerptView, AppError> {
    validate_paper_id(&request.paper_id)?;
    validate_excerpt_id(&request.excerpt_id)?;
    if let Some(question) = &request.question_markdown {
        if question.trim().is_empty() {
            return Err(AppError::validation("摘录问题不能为空").with_field("questionMarkdown"));
        }
        if question.chars().count() > MAX_QUESTION_CHARS {
            return Err(AppError::validation("摘录问题过长").with_field("questionMarkdown"));
        }
    }
    if let Some(answer) = &request.answer_markdown {
        if answer.trim().is_empty() {
            return Err(AppError::validation("摘录回答不能为空").with_field("answerMarkdown"));
        }
        if answer.chars().count() > MAX_ANSWER_CHARS {
            return Err(AppError::validation("摘录回答过长").with_field("answerMarkdown"));
        }
    }
    db.with_conn(|conn| {
        ensure_paper_exists(conn, &request.paper_id)?;
        let existing = load_excerpt_in_conn(conn, &request.paper_id, &request.excerpt_id)?;
        let question = request
            .question_markdown
            .clone()
            .unwrap_or(existing.question_markdown);
        let answer = request
            .answer_markdown
            .clone()
            .unwrap_or(existing.answer_markdown);
        let now = crate::clock::now_utc_millis();
        conn.execute(
            "UPDATE ai_excerpts
             SET question_markdown = ?1, answer_markdown = ?2, updated_at = ?3
             WHERE id = ?4 AND paper_id = ?5",
            params![question, answer, now, request.excerpt_id, request.paper_id],
        )
        .map_err(|e| AppError::from_sqlite("failed to edit AI excerpt", &e))?;
        load_excerpt_in_conn(conn, &request.paper_id, &request.excerpt_id)
    })
}

/// Delete one AI Excerpt without affecting its Highlight or AI Thread.
pub fn delete_excerpt(db: &Database, request: &DeleteAiExcerptRequest) -> Result<bool, AppError> {
    validate_paper_id(&request.paper_id)?;
    validate_excerpt_id(&request.excerpt_id)?;
    db.with_conn(|conn| {
        ensure_paper_exists(conn, &request.paper_id)?;
        let changed = conn
            .execute(
                "DELETE FROM ai_excerpts WHERE id = ?1 AND paper_id = ?2",
                params![request.excerpt_id, request.paper_id],
            )
            .map_err(|e| AppError::from_sqlite("failed to delete AI excerpt", &e))?;
        if changed == 0 {
            return Err(AppError::not_found("找不到指定的 AI 摘录").with_field("excerptId"));
        }
        Ok(true)
    })
}

/// List saved AI Excerpts for one Paper ordered for page-grouped rendering.
pub fn list_excerpts(db: &Database, paper_id: &str) -> Result<Vec<AiExcerptView>, AppError> {
    validate_paper_id(paper_id)?;
    db.with_conn(|conn| {
        ensure_paper_exists(conn, paper_id)?;
        let mut stmt = conn
            .prepare(&format!(
                "{EXCERPT_SELECT}
                 WHERE e.paper_id = ?1
                 ORDER BY (e.page_index IS NULL) ASC, e.page_index ASC, e.created_at ASC, e.id ASC"
            ))
            .map_err(|e| AppError::from_sqlite("failed to prepare AI excerpt query", &e))?;
        let rows = stmt
            .query_map([paper_id], row_to_excerpt)
            .map_err(|e| AppError::from_sqlite("failed to query AI excerpts", &e))?;
        let mut excerpts = Vec::new();
        for row in rows {
            let row = row.map_err(|e| AppError::from_sqlite("failed to read AI excerpt", &e))?;
            excerpts.push(excerpt_view_from_row(row)?);
        }
        Ok(excerpts)
    })
}
