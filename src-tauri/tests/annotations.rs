use paper_reading_assistant_lib::annotations::{
    self, AnnotationHistory, CreateHighlightRequest, DeleteHighlightRequest,
    SetHighlightNoteRequest, UpdateHighlightColorRequest,
};
use paper_reading_assistant_lib::db::Database;
use paper_reading_assistant_lib::error::{AppError, ErrorKind};
use rusqlite::params;
use tempfile::TempDir;

const PAPER_ID: &str = "0193b1a0-0000-7000-8000-000000000001";
const OTHER_PAPER_ID: &str = "0193b1a0-0000-7000-8000-000000000002";
const TS: &str = "2026-12-19T00:00:00.000Z";

fn open_db() -> (TempDir, Database) {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("library.db");
    let backups = dir.path().join("backups");
    let db = Database::open_at(&db_path, &backups).unwrap();
    db.with_conn(|conn| {
        for id in [PAPER_ID, OTHER_PAPER_ID] {
            conn.execute(
                "INSERT INTO papers (id, title, authors_json, tags_json, created_at, updated_at)
                 VALUES (?1, 'A Paper', '[\"Ada\"]', '[]', ?2, ?2)",
                params![id, TS],
            )
            .map_err(AppError::from)?;
        }
        Ok(())
    })
    .unwrap();
    (dir, db)
}

fn create_request(start: i64, end: i64) -> CreateHighlightRequest {
    CreateHighlightRequest {
        paper_id: PAPER_ID.to_string(),
        page_index: 0,
        text_start: start,
        text_end: end,
        quote_exact: "Attention is all you need".to_string(),
        quote_prefix: Some("Intro ".to_string()),
        quote_suffix: Some(" end".to_string()),
        rects: vec![[0.1, 0.7, 0.6, 0.75], [0.1, 0.74, 0.4, 0.79]],
        color_key: "yellow".to_string(),
        translation_snapshot: Some("注意力就是你所需要的一切".to_string()),
    }
}

#[test]
fn creates_highlight_with_source_anchor_and_reuses_exact_selection() {
    let (_dir, db) = open_db();
    let history = AnnotationHistory::new();

    let snapshot = annotations::create_highlight(&db, &history, &create_request(5, 18)).unwrap();
    assert_eq!(snapshot.highlights.len(), 1);
    assert!(snapshot.can_undo);
    assert!(!snapshot.can_redo);
    let first = &snapshot.highlights[0];
    assert_eq!(first.page_index, 0);
    assert_eq!(first.text_start, 5);
    assert_eq!(first.text_end, 18);
    assert_eq!(first.quote_exact, "Attention is all you need");
    assert_eq!(first.quote_prefix.as_deref(), Some("Intro "));
    assert_eq!(first.quote_suffix.as_deref(), Some(" end"));
    assert_eq!(
        first.rects,
        vec![[0.1, 0.7, 0.6, 0.75], [0.1, 0.74, 0.4, 0.79]]
    );
    assert_eq!(first.color_key, "yellow");
    assert_eq!(
        first.translation_snapshot.as_deref(),
        Some("注意力就是你所需要的一切")
    );
    assert_eq!(first.anchor_status, "valid");
    assert!(paper_reading_assistant_lib::ids::is_uuid_v7(&first.id));
    assert!(first.note.is_none());

    // Identical selection reuses the existing highlight instead of duplicating.
    let mut duplicate = create_request(5, 18);
    duplicate.color_key = "green".to_string();
    let reused = annotations::create_highlight(&db, &history, &duplicate).unwrap();
    assert_eq!(reused.highlights.len(), 1);
    assert_eq!(reused.highlights[0].id, first.id);
    assert_eq!(reused.highlights[0].color_key, "yellow");

    // Partial overlap is allowed.
    let overlap = create_request(10, 22);
    let both = annotations::create_highlight(&db, &history, &overlap).unwrap();
    assert_eq!(both.highlights.len(), 2);

    // Duplicate create did not add an undo step: undo removes the partial
    // overlap first, then the original highlight.
    let after_undo_1 = annotations::undo(&db, &history, PAPER_ID).unwrap();
    assert_eq!(after_undo_1.highlights.len(), 1);
    assert_eq!(after_undo_1.highlights[0].id, first.id);
    let after_undo_2 = annotations::undo(&db, &history, PAPER_ID).unwrap();
    assert!(after_undo_2.highlights.is_empty());
    assert!(!after_undo_2.can_undo);
}

#[test]
fn validates_inputs_colors_and_rects_and_paper_identity() {
    let (_dir, db) = open_db();
    let history = AnnotationHistory::new();

    let mut bad_color = create_request(0, 5);
    bad_color.color_key = "red".to_string();
    let err = annotations::create_highlight(&db, &history, &bad_color).unwrap_err();
    assert_eq!(err.kind, ErrorKind::Validation);

    let mut bad_rect = create_request(0, 5);
    bad_rect.rects = vec![[0.1, 0.2, 1.4, 0.5]];
    let err = annotations::create_highlight(&db, &history, &bad_rect).unwrap_err();
    assert_eq!(err.kind, ErrorKind::Validation);

    let mut bad_order = create_request(0, 5);
    bad_order.rects = vec![[0.5, 0.2, 0.4, 0.5]];
    let err = annotations::create_highlight(&db, &history, &bad_order).unwrap_err();
    assert_eq!(err.kind, ErrorKind::Validation);

    let mut empty_quote = create_request(0, 5);
    empty_quote.quote_exact = "   ".to_string();
    let err = annotations::create_highlight(&db, &history, &empty_quote).unwrap_err();
    assert_eq!(err.kind, ErrorKind::Validation);

    let mut empty_range = create_request(5, 5);
    empty_range.quote_exact = "x".to_string();
    let err = annotations::create_highlight(&db, &history, &empty_range).unwrap_err();
    assert_eq!(err.kind, ErrorKind::Validation);

    let mut missing_paper = create_request(0, 5);
    missing_paper.paper_id = "0193b1a0-0000-7000-8000-000000000099".to_string();
    let err = annotations::create_highlight(&db, &history, &missing_paper).unwrap_err();
    assert_eq!(err.kind, ErrorKind::NotFound);

    // Every supported color key is accepted and persisted verbatim (no hex).
    for (index, color) in ["yellow", "green", "blue", "pink", "purple"]
        .into_iter()
        .enumerate()
    {
        let mut req = create_request(index as i64 * 10, index as i64 * 10 + 5);
        req.color_key = color.to_string();
        let snapshot = annotations::create_highlight(&db, &history, &req).unwrap();
        let saved = snapshot
            .highlights
            .iter()
            .find(|h| h.color_key == color)
            .expect("color key persisted");
        assert_eq!(saved.color_key, color);
    }

    let bad_update = annotations::update_highlight_color(
        &db,
        &history,
        &UpdateHighlightColorRequest {
            paper_id: PAPER_ID.to_string(),
            highlight_id: "0193b1a0-0000-7000-8000-00000000abcd".to_string(),
            color_key: "blue".to_string(),
        },
    )
    .unwrap_err();
    assert_eq!(bad_update.kind, ErrorKind::NotFound);
}

#[test]
fn recolors_and_debounced_note_edits_are_undoable_and_empty_deletes_note_row() {
    let (_dir, db) = open_db();
    let history = AnnotationHistory::new();
    let created = annotations::create_highlight(&db, &history, &create_request(0, 10)).unwrap();
    let highlight_id = created.highlights[0].id.clone();
    let created_at = created.highlights[0].created_at.clone();

    // Recolor only changes color_key (and updated_at); identity/timestamps kept.
    let recolored = annotations::update_highlight_color(
        &db,
        &history,
        &UpdateHighlightColorRequest {
            paper_id: PAPER_ID.to_string(),
            highlight_id: highlight_id.clone(),
            color_key: "purple".to_string(),
        },
    )
    .unwrap();
    assert_eq!(recolored.highlights[0].color_key, "purple");
    assert_eq!(recolored.highlights[0].id, highlight_id);
    assert_eq!(recolored.highlights[0].created_at, created_at);
    assert!(recolored.can_undo && !recolored.can_redo);

    // Note create -> update -> delete-empty -> undo restores exact timestamps.
    let note_saved = annotations::set_highlight_note(
        &db,
        &history,
        &SetHighlightNoteRequest {
            paper_id: PAPER_ID.to_string(),
            highlight_id: highlight_id.clone(),
            body_markdown: "第一条笔记".to_string(),
        },
    )
    .unwrap();
    let note = note_saved.highlights[0].note.as_ref().unwrap();
    assert_eq!(note.body_markdown, "第一条笔记");
    let note_created_at = note.created_at.clone();

    let note_edited = annotations::set_highlight_note(
        &db,
        &history,
        &SetHighlightNoteRequest {
            paper_id: PAPER_ID.to_string(),
            highlight_id: highlight_id.clone(),
            body_markdown: "修改后的笔记".to_string(),
        },
    )
    .unwrap();
    let edited_note = note_edited.highlights[0].note.as_ref().unwrap();
    assert_eq!(edited_note.body_markdown, "修改后的笔记");
    assert_eq!(edited_note.created_at, note_created_at);

    let note_empty = annotations::set_highlight_note(
        &db,
        &history,
        &SetHighlightNoteRequest {
            paper_id: PAPER_ID.to_string(),
            highlight_id: highlight_id.clone(),
            body_markdown: "   ".to_string(),
        },
    )
    .unwrap();
    assert!(note_empty.highlights[0].note.is_none());
    let note_rows: i64 = db
        .with_conn(|conn| {
            conn.query_row(
                "SELECT COUNT(*) FROM highlight_notes WHERE highlight_id = ?1",
                params![highlight_id],
                |row| row.get(0),
            )
            .map_err(AppError::from)
        })
        .unwrap();
    assert_eq!(note_rows, 0);

    // Empty -> empty is a no-op (no new undo step).
    let no_op = annotations::set_highlight_note(
        &db,
        &history,
        &SetHighlightNoteRequest {
            paper_id: PAPER_ID.to_string(),
            highlight_id: highlight_id.clone(),
            body_markdown: String::new(),
        },
    )
    .unwrap();
    assert!(no_op.highlights[0].note.is_none());

    // Undo empty-delete -> restores edited note with original timestamps.
    let restored = annotations::undo(&db, &history, PAPER_ID).unwrap();
    let restored_note = restored.highlights[0].note.as_ref().unwrap();
    assert_eq!(restored_note.body_markdown, "修改后的笔记");
    assert_eq!(restored_note.created_at, note_created_at);
    assert_eq!(restored_note.updated_at, edited_note.updated_at);

    // Undo note edit -> first note; undo recolor -> yellow.
    let first_note = annotations::undo(&db, &history, PAPER_ID).unwrap();
    assert_eq!(
        first_note.highlights[0]
            .note
            .as_ref()
            .unwrap()
            .body_markdown,
        "第一条笔记"
    );
    let note_creation_undone = annotations::undo(&db, &history, PAPER_ID).unwrap();
    assert!(note_creation_undone.highlights[0].note.is_none());
    let recolored_undone = annotations::undo(&db, &history, PAPER_ID).unwrap();
    assert_eq!(recolored_undone.highlights[0].color_key, "yellow");
    assert!(recolored_undone.highlights[0].note.is_none());
    assert!(recolored_undone.can_redo);
}

#[test]
fn deleting_highlight_cascades_ai_dependencies_and_undo_restores_ids_and_timestamps() {
    let (_dir, db) = open_db();
    let history = AnnotationHistory::new();
    let created = annotations::create_highlight(&db, &history, &create_request(0, 10)).unwrap();
    let highlight_id = created.highlights[0].id.clone();
    annotations::set_highlight_note(
        &db,
        &history,
        &SetHighlightNoteRequest {
            paper_id: PAPER_ID.to_string(),
            highlight_id: highlight_id.clone(),
            body_markdown: "笔记".to_string(),
        },
    )
    .unwrap();

    // Seed AI fixtures anchored to the Highlight (thread, two messages, excerpt).
    let thread_id = "0193b1a0-0000-7000-8000-00000000a001";
    let user_msg_id = "0193b1a0-0000-7000-8000-00000000a002";
    let assistant_msg_id = "0193b1a0-0000-7000-8000-00000000a003";
    let excerpt_id = "0193b1a0-0000-7000-8000-00000000a004";
    let other_highlight_id = "0193b1a0-0000-7000-8000-00000000b001";
    db.with_conn(|conn| {
        conn.execute(
            "INSERT INTO highlights (id, paper_id, page_index, text_start, text_end, quote_exact, rects_json, color_key, created_at, updated_at)
             VALUES (?1, ?2, 0, 50, 60, 'other', '[]', 'blue', ?3, ?4)",
            params![other_highlight_id, PAPER_ID, TS, "2026-12-19T00:00:01.000Z"],
        )?;
        conn.execute(
            "INSERT INTO ai_threads (id, paper_id, anchor_kind, highlight_id, page_index, provider_id, model_id, created_at, updated_at)
             VALUES (?1, ?2, 'highlight', ?3, 0, 'openai', 'gpt', ?4, ?5)",
            params![thread_id, PAPER_ID, highlight_id, TS, "2026-12-19T00:00:02.000Z"],
        )?;
        conn.execute(
            "INSERT INTO ai_messages (id, thread_id, sequence_no, role, content_markdown, status, provider_id, model_id, prompt_version, created_at, updated_at)
             VALUES (?1, ?2, 1, 'user', '解释这段', 'complete', 'openai', 'gpt', 'v1', ?3, ?4)",
            params![user_msg_id, thread_id, TS, "2026-12-19T00:00:03.000Z"],
        )?;
        conn.execute(
            "INSERT INTO ai_messages (id, thread_id, sequence_no, role, content_markdown, status, in_reply_to_id, provider_id, model_id, prompt_version, token_usage_json, created_at, updated_at)
             VALUES (?1, ?2, 2, 'assistant', '解释答案', 'complete', ?3, 'openai', 'gpt', 'v1', '{\"totalTokens\":12}', ?4, ?5)",
            params![assistant_msg_id, thread_id, user_msg_id, "2026-12-19T00:00:04.000Z", "2026-12-19T00:00:05.000Z"],
        )?;
        conn.execute(
            "INSERT INTO ai_excerpts (id, paper_id, highlight_id, anchor_kind, page_index, anchor_json, question_markdown, answer_markdown, provider_id, model_id, prompt_version, source_thread_id, source_message_id, created_at, updated_at)
             VALUES (?1, ?2, ?3, 'highlight', 0, '{}', '解释这段', '解释答案', 'openai', 'gpt', 'v1', ?4, ?5, ?6, ?7)",
            params![excerpt_id, PAPER_ID, highlight_id, thread_id, assistant_msg_id, TS, "2026-12-19T00:00:06.000Z"],
        )?;
        Ok(())
    })
    .unwrap();

    let deleted = annotations::delete_highlight(
        &db,
        &history,
        &DeleteHighlightRequest {
            paper_id: PAPER_ID.to_string(),
            highlight_id: highlight_id.clone(),
        },
    )
    .unwrap();
    assert_eq!(deleted.highlights.len(), 1);
    assert_eq!(deleted.highlights[0].id, other_highlight_id);
    assert!(deleted.can_undo);

    let counts_after_delete = db
        .with_conn(|conn| {
            let count = |sql: &str| -> Result<i64, paper_reading_assistant_lib::error::AppError> {
                conn.query_row(sql, params![highlight_id], |row| row.get(0))
                    .map_err(AppError::from)
            };
            Ok((
                count("SELECT COUNT(*) FROM highlights WHERE id = ?1")?,
                count("SELECT COUNT(*) FROM highlight_notes WHERE highlight_id = ?1")?,
                count("SELECT COUNT(*) FROM ai_threads WHERE highlight_id = ?1")?,
                conn.query_row(
                    "SELECT COUNT(*) FROM ai_messages WHERE thread_id = ?1",
                    params![thread_id],
                    |row| row.get::<_, i64>(0),
                )?,
                count("SELECT COUNT(*) FROM ai_excerpts WHERE highlight_id = ?1")?,
                conn.query_row(
                    "SELECT COUNT(*) FROM highlights WHERE id = ?1",
                    params![other_highlight_id],
                    |row| row.get::<_, i64>(0),
                )?,
            ))
        })
        .unwrap();
    assert_eq!(counts_after_delete, (0, 0, 0, 0, 0, 1));

    let undone = annotations::undo(&db, &history, PAPER_ID).unwrap();
    assert_eq!(undone.highlights.len(), 2);
    let restored = undone
        .highlights
        .iter()
        .find(|h| h.id == highlight_id)
        .expect("highlight restored");
    assert_eq!(restored.note.as_ref().unwrap().body_markdown, "笔记");
    assert_eq!(restored.created_at, created.highlights[0].created_at);
    assert_eq!(restored.updated_at, created.highlights[0].updated_at);

    let (thread_updated_at, content, in_reply_to, excerpt_created_at, source_message): (
        String,
        String,
        Option<String>,
        String,
        Option<String>,
    ) = db
        .with_conn(|conn| {
            let thread_updated_at: String = conn.query_row(
                "SELECT updated_at FROM ai_threads WHERE id = ?1",
                params![thread_id],
                |row| row.get(0),
            )?;
            let (content, in_reply_to): (String, Option<String>) = conn.query_row(
                "SELECT content_markdown, in_reply_to_id FROM ai_messages WHERE id = ?1",
                params![assistant_msg_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            let (excerpt_created_at, source_message): (String, Option<String>) = conn.query_row(
                "SELECT created_at, source_message_id FROM ai_excerpts WHERE id = ?1",
                params![excerpt_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            Ok((
                thread_updated_at,
                content,
                in_reply_to,
                excerpt_created_at,
                source_message,
            ))
        })
        .unwrap();
    assert_eq!(thread_updated_at, "2026-12-19T00:00:02.000Z");
    assert_eq!(content, "解释答案");
    assert_eq!(in_reply_to.as_deref(), Some(user_msg_id));
    assert_eq!(excerpt_created_at, TS);
    assert_eq!(source_message.as_deref(), Some(assistant_msg_id));

    // Redo deletes the whole cascade again as one step.
    let redone = annotations::redo(&db, &history, PAPER_ID).unwrap();
    assert_eq!(redone.highlights.len(), 1);
    let ai_rows_left: i64 = db
        .with_conn(|conn| {
            let a: i64 = conn.query_row("SELECT COUNT(*) FROM ai_threads", [], |r| r.get(0))?;
            let b: i64 = conn.query_row("SELECT COUNT(*) FROM ai_messages", [], |r| r.get(0))?;
            let c: i64 = conn.query_row("SELECT COUNT(*) FROM ai_excerpts", [], |r| r.get(0))?;
            Ok(a + b + c)
        })
        .unwrap();
    assert_eq!(ai_rows_left, 0);
}

#[test]
fn undoing_highlight_creation_captures_and_redoes_ai_dependency_closure() {
    let (_dir, db) = open_db();
    let history = AnnotationHistory::new();
    let created = annotations::create_highlight(&db, &history, &create_request(0, 10)).unwrap();
    let highlight_id = created.highlights[0].id.clone();

    let thread_id = "0193b1a0-0000-7000-8000-00000000c001";
    let user_msg_id = "0193b1a0-0000-7000-8000-00000000c002";
    let assistant_msg_id = "0193b1a0-0000-7000-8000-00000000c003";
    let excerpt_id = "0193b1a0-0000-7000-8000-00000000c004";
    db.with_conn(|conn| {
        conn.execute(
            "INSERT INTO highlight_notes (highlight_id, body_markdown, created_at, updated_at)
             VALUES (?1, '高亮笔记', ?2, ?3)",
            params![
                highlight_id,
                "2026-12-19T00:00:01.000Z",
                "2026-12-19T00:00:02.000Z"
            ],
        )?;
        conn.execute(
            "INSERT INTO ai_threads (id, paper_id, anchor_kind, highlight_id, page_index, provider_id, model_id, created_at, updated_at)
             VALUES (?1, ?2, 'highlight', ?3, 0, 'openai', 'gpt', ?4, ?5)",
            params![
                thread_id,
                PAPER_ID,
                highlight_id,
                TS,
                "2026-12-19T00:00:03.000Z"
            ],
        )?;
        conn.execute(
            "INSERT INTO ai_messages (id, thread_id, sequence_no, role, content_markdown, status, provider_id, model_id, prompt_version, created_at, updated_at)
             VALUES (?1, ?2, 1, 'user', '解释这段', 'complete', 'openai', 'gpt', 'v1', ?3, ?4)",
            params![user_msg_id, thread_id, TS, "2026-12-19T00:00:04.000Z"],
        )?;
        conn.execute(
            "INSERT INTO ai_messages (id, thread_id, sequence_no, role, content_markdown, status, in_reply_to_id, provider_id, model_id, prompt_version, created_at, updated_at)
             VALUES (?1, ?2, 2, 'assistant', '解释答案', 'complete', ?3, 'openai', 'gpt', 'v1', ?4, ?5)",
            params![
                assistant_msg_id,
                thread_id,
                user_msg_id,
                "2026-12-19T00:00:05.000Z",
                "2026-12-19T00:00:06.000Z"
            ],
        )?;
        conn.execute(
            "INSERT INTO ai_excerpts (id, paper_id, highlight_id, anchor_kind, page_index, anchor_json, question_markdown, answer_markdown, provider_id, model_id, prompt_version, source_thread_id, source_message_id, created_at, updated_at)
             VALUES (?1, ?2, ?3, 'highlight', 0, '{}', '解释这段', '解释答案', 'openai', 'gpt', 'v1', ?4, ?5, ?6, ?7)",
            params![
                excerpt_id,
                PAPER_ID,
                highlight_id,
                thread_id,
                assistant_msg_id,
                TS,
                "2026-12-19T00:00:06.000Z"
            ],
        )?;
        Ok(())
    })
    .unwrap();

    let undone = annotations::undo(&db, &history, PAPER_ID).unwrap();
    assert!(undone.highlights.is_empty());
    assert!(undone.can_redo);
    let remaining: (i64, i64, i64, i64, i64) = db
        .with_conn(|conn| {
            Ok((
                conn.query_row("SELECT COUNT(*) FROM highlights", [], |r| r.get(0))?,
                conn.query_row("SELECT COUNT(*) FROM highlight_notes", [], |r| r.get(0))?,
                conn.query_row("SELECT COUNT(*) FROM ai_threads", [], |r| r.get(0))?,
                conn.query_row("SELECT COUNT(*) FROM ai_messages", [], |r| r.get(0))?,
                conn.query_row("SELECT COUNT(*) FROM ai_excerpts", [], |r| r.get(0))?,
            ))
        })
        .unwrap();
    assert_eq!(remaining, (0, 0, 0, 0, 0));

    let redone = annotations::redo(&db, &history, PAPER_ID).unwrap();
    assert_eq!(redone.highlights.len(), 1);
    assert_eq!(redone.highlights[0].id, highlight_id);
    assert_eq!(
        redone.highlights[0].note.as_ref().unwrap().body_markdown,
        "高亮笔记"
    );
    let restored: (String, String, String, String, Option<String>, String) = db
        .with_conn(|conn| {
            let thread_updated_at: String = conn.query_row(
                "SELECT updated_at FROM ai_threads WHERE id = ?1",
                params![thread_id],
                |row| row.get(0),
            )?;
            let (user_content, user_created): (String, String) = conn.query_row(
                "SELECT content_markdown, created_at FROM ai_messages WHERE id = ?1",
                params![user_msg_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            let (assistant_content, in_reply_to): (String, Option<String>) = conn.query_row(
                "SELECT content_markdown, in_reply_to_id FROM ai_messages WHERE id = ?1",
                params![assistant_msg_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            let (excerpt_created, _source_message): (String, Option<String>) = conn.query_row(
                "SELECT created_at, source_message_id FROM ai_excerpts WHERE id = ?1",
                params![excerpt_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            Ok((
                thread_updated_at,
                user_content,
                user_created,
                assistant_content,
                in_reply_to,
                excerpt_created,
            ))
        })
        .unwrap();
    assert_eq!(restored.0, "2026-12-19T00:00:03.000Z");
    assert_eq!(restored.1, "解释这段");
    assert_eq!(restored.2, TS);
    assert_eq!(restored.3, "解释答案");
    assert_eq!(restored.4.as_deref(), Some(user_msg_id));
    assert_eq!(restored.5, TS);
    let source_message: Option<String> = db
        .with_conn(|conn| {
            Ok(conn.query_row(
                "SELECT source_message_id FROM ai_excerpts WHERE id = ?1",
                params![excerpt_id],
                |row| row.get(0),
            )?)
        })
        .unwrap();
    assert_eq!(source_message.as_deref(), Some(assistant_msg_id));

    // A second undo/redo cycle keeps the same closure safe.
    assert!(annotations::undo(&db, &history, PAPER_ID).unwrap().highlights.is_empty());
    assert_eq!(
        annotations::redo(&db, &history, PAPER_ID)
            .unwrap()
            .highlights
            .len(),
        1
    );
}

#[test]
fn undo_stack_keeps_at_least_fifty_steps_per_paper_and_redo_clears_on_new_edit() {
    let (_dir, db) = open_db();
    let history = AnnotationHistory::new();

    for index in 0..60 {
        let mut request = create_request(index * 10, index * 10 + 5);
        request.text_start = index * 10;
        request.text_end = index * 10 + 5;
        annotations::create_highlight(&db, &history, &request).unwrap();
    }
    let snapshot = annotations::load_snapshot(&db, &history, PAPER_ID).unwrap();
    assert_eq!(snapshot.highlights.len(), 60);

    // The other paper has an independent history.
    assert!(
        !annotations::load_snapshot(&db, &history, OTHER_PAPER_ID)
            .unwrap()
            .can_undo
    );

    // Undo all 60 steps (> 50 required).
    for remaining in (0..60).rev() {
        let snapshot = annotations::undo(&db, &history, PAPER_ID).unwrap();
        assert_eq!(snapshot.highlights.len(), remaining);
    }
    let snapshot = annotations::load_snapshot(&db, &history, PAPER_ID).unwrap();
    assert!(!snapshot.can_undo);
    assert!(snapshot.can_redo);

    // Redo 3 steps, then a new edit clears the redo branch.
    for _ in 0..3 {
        annotations::redo(&db, &history, PAPER_ID).unwrap();
    }
    let after_redo = annotations::load_snapshot(&db, &history, PAPER_ID).unwrap();
    assert_eq!(after_redo.highlights.len(), 3);

    annotations::update_highlight_color(
        &db,
        &history,
        &UpdateHighlightColorRequest {
            paper_id: PAPER_ID.to_string(),
            highlight_id: after_redo.highlights[0].id.clone(),
            color_key: "green".to_string(),
        },
    )
    .unwrap();
    let branched = annotations::load_snapshot(&db, &history, PAPER_ID).unwrap();
    assert!(!branched.can_redo);
    assert!(branched.can_undo);
}

#[test]
fn no_op_undo_redo_returns_unchanged_snapshot_and_foreign_highlight_is_not_found() {
    let (_dir, db) = open_db();
    let history = AnnotationHistory::new();
    let empty = annotations::undo(&db, &history, PAPER_ID).unwrap();
    assert!(empty.highlights.is_empty());
    let empty_redo = annotations::redo(&db, &history, PAPER_ID).unwrap();
    assert!(empty_redo.highlights.is_empty());

    let created = annotations::create_highlight(&db, &history, &create_request(0, 10)).unwrap();
    let id = created.highlights[0].id.clone();
    let err = annotations::delete_highlight(
        &db,
        &history,
        &DeleteHighlightRequest {
            paper_id: OTHER_PAPER_ID.to_string(),
            highlight_id: id,
        },
    )
    .unwrap_err();
    assert_eq!(err.kind, ErrorKind::NotFound);
}
