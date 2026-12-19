use paper_reading_assistant_lib::db;
use rusqlite::{params, Connection};
use std::collections::BTreeSet;
use tempfile::TempDir;

const TS: &str = "2026-12-19T00:00:00.000Z";

fn open_test_db() -> (TempDir, Connection) {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("library.db");
    let backups = dir.path().join("backups");
    let conn = db::open_and_migrate(&db_path, &backups).unwrap();
    (dir, conn)
}

fn table_columns(conn: &Connection, table: &str) -> Vec<String> {
    let mut stmt = conn
        .prepare(&format!("PRAGMA table_info({table})"))
        .unwrap();
    stmt.query_map([], |row| row.get::<_, String>(1))
        .unwrap()
        .map(|r| r.unwrap())
        .collect()
}

fn foreign_keys(conn: &Connection, table: &str) -> BTreeSet<(String, String, String, String)> {
    let mut stmt = conn
        .prepare(&format!("PRAGMA foreign_key_list({table})"))
        .unwrap();
    stmt.query_map([], |row| {
        Ok((
            row.get::<_, String>(3)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(4)?,
            row.get::<_, String>(6)?,
        ))
    })
    .unwrap()
    .map(|r| r.unwrap())
    .collect()
}

fn indexes(conn: &Connection, table: &str) -> Vec<(String, bool, bool, Vec<String>)> {
    let mut stmt = conn
        .prepare(&format!("PRAGMA index_list({table})"))
        .unwrap();
    let rows: Vec<(String, bool, bool)> = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)? != 0,
                row.get::<_, i64>(4)? != 0,
            ))
        })
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    let mut result = Vec::new();
    for (name, unique, partial) in rows {
        let mut info = conn
            .prepare(&format!("PRAGMA index_info('{name}')"))
            .unwrap();
        let cols: Vec<String> = info
            .query_map([], |row| row.get::<_, String>(2))
            .unwrap()
            .map(|r| r.unwrap())
            .collect();
        result.push((name, unique, partial, cols));
    }
    result
}

fn has_index(conn: &Connection, table: &str, unique: bool, cols: &[&str]) -> bool {
    indexes(conn, table)
        .iter()
        .any(|(_, u, _, c)| *u == unique && c.iter().map(String::as_str).eq(cols.iter().copied()))
}

fn insert_paper(conn: &Connection, id: &str) {
    conn.execute(
        "INSERT INTO papers (id, title, authors_json, tags_json, created_at, updated_at)
         VALUES (?1, 'A Paper', '[\"Ada\"]', '[]', ?2, ?2)",
        params![id, TS],
    )
    .unwrap();
}

fn insert_highlight(conn: &Connection, id: &str, paper_id: &str, start: i64, end: i64) {
    conn.execute(
        "INSERT INTO highlights
           (id, paper_id, page_index, text_start, text_end, quote_exact, rects_json, color_key, created_at, updated_at)
         VALUES (?1, ?2, 0, ?3, ?4, 'quote', '[]', 'yellow', ?5, ?5)",
        params![id, paper_id, start, end, TS],
    )
    .unwrap();
}

#[test]
fn initial_schema_has_all_tables_columns_and_spec_version() {
    let (_dir, conn) = open_test_db();

    let tables: BTreeSet<String> = conn
        .prepare("SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'")
        .unwrap()
        .query_map([], |row| row.get::<_, String>(0))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    let expected: BTreeSet<String> = [
        "ai_excerpts",
        "ai_messages",
        "ai_threads",
        "highlight_notes",
        "highlights",
        "paper_files",
        "paper_notes",
        "papers",
        "reading_progress",
        "settings",
        "translation_entries",
    ]
    .into_iter()
    .map(String::from)
    .collect();
    assert_eq!(tables, expected);

    let expected_columns: &[(&str, &[&str])] = &[
        (
            "papers",
            &[
                "id",
                "title",
                "authors_json",
                "year",
                "venue",
                "doi",
                "arxiv",
                "target_language",
                "tags_json",
                "created_at",
                "updated_at",
            ],
        ),
        (
            "paper_files",
            &[
                "id",
                "paper_id",
                "sha256",
                "relative_path",
                "original_filename",
                "byte_size",
                "page_count",
                "imported_at",
                "updated_at",
            ],
        ),
        (
            "reading_progress",
            &[
                "paper_id",
                "page_index",
                "page_offset",
                "view_mode",
                "zoom",
                "last_opened_at",
                "updated_at",
                "reading_font_scale",
                "reading_flow_block_id",
                "reading_flow_block_offset",
            ],
        ),
        (
            "highlights",
            &[
                "id",
                "paper_id",
                "page_index",
                "text_start",
                "text_end",
                "quote_exact",
                "quote_prefix",
                "quote_suffix",
                "rects_json",
                "color_key",
                "translation_snapshot",
                "anchor_status",
                "created_at",
                "updated_at",
            ],
        ),
        (
            "highlight_notes",
            &["highlight_id", "body_markdown", "created_at", "updated_at"],
        ),
        (
            "ai_threads",
            &[
                "id",
                "paper_id",
                "anchor_kind",
                "highlight_id",
                "page_index",
                "anchor_json",
                "provider_id",
                "model_id",
                "created_at",
                "updated_at",
            ],
        ),
        (
            "ai_messages",
            &[
                "id",
                "thread_id",
                "sequence_no",
                "role",
                "content_markdown",
                "status",
                "in_reply_to_id",
                "provider_id",
                "model_id",
                "prompt_version",
                "context_json",
                "token_usage_json",
                "error_json",
                "created_at",
                "updated_at",
            ],
        ),
        (
            "ai_excerpts",
            &[
                "id",
                "paper_id",
                "highlight_id",
                "anchor_kind",
                "page_index",
                "anchor_json",
                "question_markdown",
                "answer_markdown",
                "provider_id",
                "model_id",
                "prompt_version",
                "source_thread_id",
                "source_message_id",
                "created_at",
                "updated_at",
            ],
        ),
        (
            "translation_entries",
            &[
                "id",
                "paper_id",
                "file_sha256",
                "block_id",
                "page_index",
                "source_text_hash",
                "source_language",
                "target_language",
                "provider_id",
                "model_id",
                "prompt_version",
                "glossary_version",
                "translated_text",
                "created_at",
            ],
        ),
        (
            "paper_notes",
            &[
                "paper_id",
                "vault_root",
                "note_relative_path",
                "note_created_at",
                "last_written_hash",
                "last_synced_at",
                "sync_status",
                "last_error",
            ],
        ),
        ("settings", &["key", "value_json", "updated_at"]),
    ];
    for (table, columns) in expected_columns {
        assert_eq!(
            table_columns(&conn, table),
            columns.iter().map(|c| c.to_string()).collect::<Vec<_>>(),
            "columns for {table}"
        );
    }

    let version: i64 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap();
    assert_eq!(version as usize, db::CURRENT_SCHEMA_VERSION);
    assert_eq!(version, 2);
}

#[test]
fn initial_schema_foreign_keys_cascade_with_source_message_set_null_exception() {
    let (_dir, conn) = open_test_db();

    type ForeignKeyExpectation<'a> = (&'a str, &'a [(&'a str, &'a str, &'a str, &'a str)]);
    let expected: &[ForeignKeyExpectation<'_>] = &[
        ("paper_files", &[("paper_id", "papers", "id", "CASCADE")]),
        (
            "reading_progress",
            &[("paper_id", "papers", "id", "CASCADE")],
        ),
        ("highlights", &[("paper_id", "papers", "id", "CASCADE")]),
        (
            "highlight_notes",
            &[("highlight_id", "highlights", "id", "CASCADE")],
        ),
        (
            "ai_threads",
            &[
                ("paper_id", "papers", "id", "CASCADE"),
                ("highlight_id", "highlights", "id", "CASCADE"),
            ],
        ),
        (
            "ai_messages",
            &[
                ("thread_id", "ai_threads", "id", "CASCADE"),
                ("in_reply_to_id", "ai_messages", "id", "CASCADE"),
            ],
        ),
        (
            "ai_excerpts",
            &[
                ("paper_id", "papers", "id", "CASCADE"),
                ("highlight_id", "highlights", "id", "CASCADE"),
                ("source_message_id", "ai_messages", "id", "SET NULL"),
            ],
        ),
        (
            "translation_entries",
            &[("paper_id", "papers", "id", "CASCADE")],
        ),
        ("paper_notes", &[("paper_id", "papers", "id", "CASCADE")]),
    ];
    for (table, fks) in expected {
        let actual = foreign_keys(&conn, table);
        let expected_set: BTreeSet<_> = fks
            .iter()
            .map(|(from, parent, to, action)| {
                (
                    from.to_string(),
                    parent.to_string(),
                    to.to_string(),
                    action.to_string(),
                )
            })
            .collect();
        assert_eq!(actual, expected_set, "foreign keys for {table}");
    }
    assert!(foreign_keys(&conn, "papers").is_empty());
    assert!(foreign_keys(&conn, "settings").is_empty());

    let fk_enabled: i64 = conn
        .query_row("PRAGMA foreign_keys", [], |row| row.get(0))
        .unwrap();
    assert_eq!(fk_enabled, 1);
}

#[test]
fn initial_schema_has_required_unique_constraints_and_indexes() {
    let (_dir, conn) = open_test_db();

    assert!(has_index(&conn, "paper_files", true, &["paper_id"]));
    assert!(has_index(&conn, "paper_files", true, &["sha256"]));
    assert!(has_index(
        &conn,
        "reading_progress",
        false,
        &["last_opened_at"]
    ));
    assert!(has_index(
        &conn,
        "highlights",
        false,
        &["paper_id", "page_index"]
    ));
    assert!(has_index(
        &conn,
        "highlights",
        true,
        &["paper_id", "page_index", "text_start", "text_end"]
    ));
    assert!(has_index(
        &conn,
        "ai_threads",
        false,
        &["paper_id", "updated_at"]
    ));
    assert!(has_index(
        &conn,
        "ai_messages",
        true,
        &["thread_id", "sequence_no"]
    ));
    assert!(has_index(
        &conn,
        "ai_excerpts",
        false,
        &["paper_id", "page_index"]
    ));

    // Partial unique index for idempotent saved AI Excerpts.
    let partial = indexes(&conn, "ai_excerpts")
        .into_iter()
        .find(|(_, unique, partial, cols)| *unique && *partial && cols == &["source_message_id"]);
    let (name, _, _, _) = partial.expect("partial unique index on source_message_id");
    let sql: String = conn
        .query_row(
            "SELECT sql FROM sqlite_master WHERE type='index' AND name=?1",
            params![name],
            |row| row.get(0),
        )
        .unwrap();
    assert!(sql.contains("WHERE source_message_id IS NOT NULL"), "{sql}");

    let cache_cols = [
        "file_sha256",
        "block_id",
        "source_text_hash",
        "source_language",
        "target_language",
        "provider_id",
        "model_id",
        "prompt_version",
        "glossary_version",
    ];
    assert!(has_index(&conn, "translation_entries", true, &cache_cols));
}

#[test]
fn json_check_and_enum_constraints_are_enforced() {
    let (_dir, conn) = open_test_db();
    insert_paper(&conn, "paper-1");

    let bad_json_cases = [
        "INSERT INTO papers (id, title, authors_json, tags_json, created_at, updated_at) VALUES ('p2', 't', 'not-json', '[]', '2026', '2026')",
        "INSERT INTO papers (id, title, authors_json, tags_json, created_at, updated_at) VALUES ('p2', 't', '[]', 'not-json', '2026', '2026')",
        "INSERT INTO papers (id, title, authors_json, tags_json, created_at, updated_at) VALUES ('p2', 't', '[]', '[]', '2026', '2026') ON CONFLICT DO NOTHING",
    ];
    assert!(conn.execute(bad_json_cases[0], []).is_err());
    assert!(conn.execute(bad_json_cases[1], []).is_err());

    insert_highlight(&conn, "hl-invalid-color", "paper-1", 0, 5);
    assert!(conn
        .execute(
            "INSERT INTO highlights (id, paper_id, page_index, text_start, text_end, quote_exact, rects_json, color_key, anchor_status, created_at, updated_at)
             VALUES ('hl2', 'paper-1', 0, 10, 15, 'q', '[]', 'red', 'valid', '2026', '2026')",
            [],
        )
        .is_err());
    assert!(conn
        .execute(
            "INSERT INTO highlights (id, paper_id, page_index, text_start, text_end, quote_exact, rects_json, color_key, anchor_status, created_at, updated_at)
             VALUES ('hl3', 'paper-1', 0, 10, 15, 'q', 'not-json', 'yellow', 'valid', '2026', '2026')",
            [],
        )
        .is_err());

    assert!(conn
        .execute(
            "INSERT INTO reading_progress (paper_id, view_mode, updated_at) VALUES ('paper-1', 'sideways', '2026')",
            [],
        )
        .is_err());
    assert!(conn
        .execute(
            "INSERT INTO reading_progress (paper_id, view_mode, updated_at) VALUES ('paper-1', 'bilingual', '2026')",
            [],
        )
        .is_ok());

    // ai_threads anchor_kind/highlight_id consistency check
    assert!(conn
        .execute(
            "INSERT INTO ai_threads (id, paper_id, anchor_kind, highlight_id, created_at, updated_at)
             VALUES ('t1', 'paper-1', 'highlight', NULL, '2026', '2026')",
            [],
        )
        .is_err());
    assert!(conn
        .execute(
            "INSERT INTO ai_threads (id, paper_id, anchor_kind, highlight_id, anchor_json, created_at, updated_at)
             VALUES ('t1', 'paper-1', 'paper', NULL, 'not-json', '2026', '2026')",
            [],
        )
        .is_err());
    assert!(conn
        .execute(
            "INSERT INTO ai_threads (id, paper_id, anchor_kind, highlight_id, created_at, updated_at)
             VALUES ('t1', 'paper-1', 'paper', NULL, '2026', '2026')",
            [],
        )
        .is_ok());

    assert!(conn
        .execute(
            "INSERT INTO ai_messages (id, thread_id, sequence_no, role, status, created_at, updated_at)
             VALUES ('m1', 't1', 1, 'system', 'complete', '2026', '2026')",
            [],
        )
        .is_err());
    assert!(conn
        .execute(
            "INSERT INTO ai_messages (id, thread_id, sequence_no, role, status, created_at, updated_at)
             VALUES ('m1', 't1', 1, 'user', 'weird', '2026', '2026')",
            [],
        )
        .is_err());
    assert!(conn
        .execute(
            "INSERT INTO ai_messages (id, thread_id, sequence_no, role, status, context_json, created_at, updated_at)
             VALUES ('m1', 't1', 1, 'user', 'complete', 'not-json', '2026', '2026')",
            [],
        )
        .is_err());
    assert!(conn
        .execute(
            "INSERT INTO ai_messages (id, thread_id, sequence_no, role, status, created_at, updated_at)
             VALUES ('m1', 't1', 1, 'user', 'complete', '2026', '2026')",
            [],
        )
        .is_ok());
    assert!(conn
        .execute(
            "INSERT INTO ai_messages (id, thread_id, sequence_no, role, status, created_at, updated_at)
             VALUES ('m2', 't1', 1, 'assistant', 'complete', '2026', '2026')",
            [],
        )
        .is_err());

    assert!(conn
        .execute(
            "INSERT INTO ai_excerpts (id, paper_id, highlight_id, anchor_kind, question_markdown, answer_markdown, provider_id, model_id, prompt_version, created_at, updated_at)
             VALUES ('e1', 'paper-1', NULL, 'highlight', 'q', 'a', 'p', 'm', 'v1', '2026', '2026')",
            [],
        )
        .is_err());
    assert!(conn
        .execute(
            "INSERT INTO ai_excerpts (id, paper_id, highlight_id, anchor_kind, anchor_json, question_markdown, answer_markdown, provider_id, model_id, prompt_version, created_at, updated_at)
             VALUES ('e1', 'paper-1', 'hl-invalid-color', 'highlight', 'not-json', 'q', 'a', 'p', 'm', 'v1', '2026', '2026')",
            [],
        )
        .is_err());

    assert!(conn
        .execute(
            "INSERT INTO paper_notes (paper_id, vault_root, note_relative_path, note_created_at, sync_status)
             VALUES ('paper-1', 'vault', 'note.md', '2026', 'unknown')",
            [],
        )
        .is_err());
    assert!(conn
        .execute(
            "INSERT INTO settings (key, value_json, updated_at) VALUES ('k', 'not-json', '2026')",
            [],
        )
        .is_err());
}

#[test]
fn unique_constraints_and_partial_excerpt_index_work() {
    let (_dir, conn) = open_test_db();
    insert_paper(&conn, "paper-1");
    conn.execute(
        "INSERT INTO paper_files (id, paper_id, sha256, relative_path, original_filename, byte_size, imported_at, updated_at)
         VALUES ('f1', 'paper-1', 'hash-1', 'library/pdfs/paper-1.pdf', 'a.pdf', 10, ?1, ?1)",
        params![TS],
    )
    .unwrap();
    // Duplicate sha256
    insert_paper(&conn, "paper-2");
    assert!(conn
        .execute(
            "INSERT INTO paper_files (id, paper_id, sha256, relative_path, original_filename, byte_size, imported_at, updated_at)
             VALUES ('f2', 'paper-2', 'hash-1', 'library/pdfs/paper-2.pdf', 'b.pdf', 10, ?1, ?1)",
            params![TS],
        )
        .is_err());

    insert_highlight(&conn, "hl-1", "paper-1", 0, 5);
    // Same exact selection is reused, not duplicated.
    assert!(conn
        .execute(
            "INSERT INTO highlights (id, paper_id, page_index, text_start, text_end, quote_exact, rects_json, color_key, created_at, updated_at)
             VALUES ('hl-2', 'paper-1', 0, 0, 5, 'quote', '[]', 'blue', ?1, ?1)",
            params![TS],
        )
        .is_err());
    // Partial overlap is allowed.
    insert_highlight(&conn, "hl-overlap", "paper-1", 3, 8);

    conn.execute(
        "INSERT INTO ai_threads (id, paper_id, anchor_kind, highlight_id, created_at, updated_at)
         VALUES ('t1', 'paper-1', 'paper', NULL, ?1, ?1)",
        params![TS],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO ai_messages (id, thread_id, sequence_no, role, status, created_at, updated_at)
         VALUES ('m1', 't1', 1, 'user', 'complete', ?1, ?1)",
        params![TS],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO ai_messages (id, thread_id, sequence_no, role, status, created_at, updated_at)
         VALUES ('m2', 't1', 2, 'assistant', 'complete', ?1, ?1)",
        params![TS],
    )
    .unwrap();
    assert!(conn
        .execute(
            "INSERT INTO ai_messages (id, thread_id, sequence_no, role, status, created_at, updated_at)
             VALUES ('m3', 't1', 2, 'assistant', 'complete', ?1, ?1)",
            params![TS],
        )
        .is_err());

    let excerpt_sql = "INSERT INTO ai_excerpts (id, paper_id, highlight_id, anchor_kind, page_index, anchor_json, question_markdown, answer_markdown, provider_id, model_id, prompt_version, source_thread_id, source_message_id, created_at, updated_at)
         VALUES (?1, 'paper-1', 'hl-1', 'highlight', 0, '{}', 'q', 'a', 'p', 'm', 'v1', 't1', ?2, ?3, ?3)";
    conn.execute(excerpt_sql, params!["e1", "m2", TS]).unwrap();
    // Duplicate saved excerpt from the same source message is rejected.
    assert!(conn.execute(excerpt_sql, params!["e2", "m2", TS]).is_err());
    // Multiple excerpts with no source message are allowed.
    conn.execute(excerpt_sql, params!["e3", None::<String>, TS])
        .unwrap();
    conn.execute(excerpt_sql, params!["e4", None::<String>, TS])
        .unwrap();

    // Translation cache tuple uniqueness.
    let trans_sql = "INSERT INTO translation_entries
        (id, paper_id, file_sha256, block_id, page_index, source_text_hash, source_language, target_language, provider_id, model_id, prompt_version, glossary_version, translated_text, created_at)
        VALUES (?1, 'paper-1', 'hash-1', 'b1', 0, 'src', 'en', 'zh-CN', 'openai', 'm', 'p1', '', '译文', ?2)";
    conn.execute(trans_sql, params!["tr1", TS]).unwrap();
    assert!(conn.execute(trans_sql, params!["tr2", TS]).is_err());
}

#[test]
fn deleting_paper_cascades_but_deleting_source_message_preserves_excerpt() {
    let (_dir, conn) = open_test_db();
    insert_paper(&conn, "paper-1");
    insert_highlight(&conn, "hl-1", "paper-1", 0, 5);
    conn.execute(
        "INSERT INTO paper_files (id, paper_id, sha256, relative_path, original_filename, byte_size, imported_at, updated_at)
         VALUES ('f1', 'paper-1', 'hash-1', 'library/pdfs/paper-1.pdf', 'a.pdf', 10, ?1, ?1)",
        params![TS],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO reading_progress (paper_id, updated_at) VALUES ('paper-1', ?1)",
        params![TS],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO highlight_notes (highlight_id, body_markdown, created_at, updated_at)
         VALUES ('hl-1', 'note', ?1, ?1)",
        params![TS],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO ai_threads (id, paper_id, anchor_kind, highlight_id, created_at, updated_at)
         VALUES ('t1', 'paper-1', 'highlight', 'hl-1', ?1, ?1)",
        params![TS],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO ai_messages (id, thread_id, sequence_no, role, status, created_at, updated_at)
         VALUES ('m1', 't1', 1, 'user', 'complete', ?1, ?1)",
        params![TS],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO ai_messages (id, thread_id, sequence_no, role, status, in_reply_to_id, created_at, updated_at)
         VALUES ('m2', 't1', 2, 'assistant', 'complete', 'm1', ?1, ?1)",
        params![TS],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO ai_excerpts (id, paper_id, highlight_id, anchor_kind, page_index, anchor_json, question_markdown, answer_markdown, provider_id, model_id, prompt_version, source_thread_id, source_message_id, created_at, updated_at)
         VALUES ('e1', 'paper-1', 'hl-1', 'highlight', 0, '{}', 'q', 'a', 'p', 'm', 'v1', 't1', 'm2', ?1, ?1)",
        params![TS],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO translation_entries
           (id, paper_id, file_sha256, block_id, page_index, source_text_hash, source_language, target_language, provider_id, model_id, prompt_version, glossary_version, translated_text, created_at)
         VALUES ('tr1', 'paper-1', 'hash-1', 'b1', 0, 'src', 'en', 'zh-CN', 'openai', 'm', 'p1', '', 't', ?1)",
        params![TS],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO paper_notes (paper_id, vault_root, note_relative_path, note_created_at)
         VALUES ('paper-1', 'vault', 'note.md', ?1)",
        params![TS],
    )
    .unwrap();

    // Deleting the source message keeps the saved excerpt and nulls the link.
    conn.execute("DELETE FROM ai_messages WHERE id = 'm2'", [])
        .unwrap();
    let (excerpt_count, source_message): (i64, Option<String>) = conn
        .query_row(
            "SELECT COUNT(*), MAX(source_message_id) FROM ai_excerpts WHERE id = 'e1'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(excerpt_count, 1);
    assert_eq!(source_message, None);

    // Deleting the paper cascades every owned row.
    conn.execute("DELETE FROM papers WHERE id = 'paper-1'", [])
        .unwrap();
    for table in [
        "paper_files",
        "reading_progress",
        "highlights",
        "highlight_notes",
        "ai_threads",
        "ai_messages",
        "ai_excerpts",
        "translation_entries",
        "paper_notes",
    ] {
        let count: i64 = conn
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(count, 0, "{table} should cascade on paper delete");
    }

    // Foreign key violations are rejected.
    insert_paper(&conn, "paper-resurrected");
    assert!(conn
        .execute(
            "INSERT INTO reading_progress (paper_id, updated_at) VALUES ('missing-paper', ?1)",
            params![TS],
        )
        .is_err());
    insert_highlight(&conn, "hl-orphan", "paper-resurrected", 0, 1);
    assert!(conn
        .execute(
            "INSERT INTO highlight_notes (highlight_id, body_markdown, created_at, updated_at)
             VALUES ('missing-highlight', 'note', ?1, ?1)",
            params![TS],
        )
        .is_err());
}
