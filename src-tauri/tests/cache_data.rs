use paper_reading_assistant_lib::db::Database;
use paper_reading_assistant_lib::platform::paths::AppPaths;
use paper_reading_assistant_lib::platform::secrets::MemorySecretStore;
use paper_reading_assistant_lib::providers::registry::ProviderRegistry;
use paper_reading_assistant_lib::state::AppState;
use rusqlite::params;
use std::fs;
use std::sync::Arc;
use tempfile::TempDir;

const PAPER_ID: &str = "0193b1a0-0000-7000-8000-000000000001";
const THREAD_ID: &str = "0193b1a0-0000-7000-8000-000000000201";
const USER_MESSAGE_ID: &str = "0193b1a0-0000-7000-8000-000000000301";
const ASSISTANT_MESSAGE_ID: &str = "0193b1a0-0000-7000-8000-000000000302";
const EXCERPT_ID: &str = "0193b1a0-0000-7000-8000-000000000501";
const HIGHLIGHT_ID: &str = "0193b1a0-0000-7000-8000-000000000401";
const TS: &str = "2026-12-19T00:00:00.000Z";
const SHA: &str = "1111111111111111111111111111111111111111111111111111111111111111";

fn temp_state() -> (TempDir, AppState) {
    let dir = tempfile::tempdir().unwrap();
    let paths = AppPaths::from_roots(
        dir.path().join("data"),
        dir.path().join("cache"),
        dir.path().join("logs"),
    );
    let secrets = Arc::new(MemorySecretStore::new());
    let state =
        AppState::initialize_with(paths, secrets, Arc::new(ProviderRegistry::new())).unwrap();
    (dir, state)
}

fn seed_paper(state: &AppState) {
    state
        .db
        .with_conn(|conn| {
            conn.execute(
                "INSERT INTO papers
                   (id, title, authors_json, year, venue, doi, arxiv, target_language, tags_json, created_at, updated_at)
                 VALUES (?1, 'Cache Data Paper', '[\"Ada\"]', 2024, NULL, NULL, NULL, NULL, '[]', ?2, ?2)",
                params![PAPER_ID, TS],
            )?;
            conn.execute(
                "INSERT INTO paper_files
                   (id, paper_id, sha256, relative_path, original_filename, byte_size, page_count, imported_at, updated_at)
                 VALUES ('file-1', ?1, ?2, ?3, 'paper.pdf', 4096, 2, ?4, ?4)",
                params![PAPER_ID, SHA, format!("library/pdfs/{PAPER_ID}.pdf"), TS],
            )?;
            Ok(())
        })
        .unwrap();
}

fn seed_cache_files(state: &AppState) -> (u64, u64) {
    let text_path = state.paths.text_cache_dir().join(format!("{SHA}.json"));
    let thumb_path = state.paths.thumbs_cache_dir().join(format!("{SHA}.png"));
    let text_bytes = vec![b'{'; 120];
    let thumb_bytes = vec![b'P'; 300];
    fs::write(&text_path, &text_bytes).unwrap();
    fs::write(&thumb_path, &thumb_bytes).unwrap();
    (text_bytes.len() as u64, thumb_bytes.len() as u64)
}

fn seed_translation_entries(db: &Database) {
    db.with_conn(|conn| {
        for (id, block_id, text) in [
            ("0193b1a0-0000-7000-8000-000000000601", "p0-b0", "注意力就是一切"),
            ("0193b1a0-0000-7000-8000-000000000602", "p0-b1", "hello world"),
        ] {
            conn.execute(
                "INSERT INTO translation_entries
                   (id, paper_id, file_sha256, block_id, page_index, source_text_hash,
                    source_language, target_language, provider_id, model_id, prompt_version,
                    glossary_version, translated_text, created_at)
                 VALUES (?1, ?2, ?3, ?4, 0, 'source-hash', 'en', 'zh-CN', 'openai', 'gpt-test',
                         'translation-v1', '', ?5, ?6)",
                params![id, PAPER_ID, SHA, block_id, text, TS],
            )?;
        }
        Ok(())
    })
    .unwrap();
}

fn seed_ai_history_and_excerpt(db: &Database) {
    db.with_conn(|conn| {
        conn.execute(
            "INSERT INTO ai_threads
               (id, paper_id, anchor_kind, highlight_id, page_index, anchor_json,
                provider_id, model_id, created_at, updated_at)
             VALUES (?1, ?2, 'paper', NULL, NULL, '{}', 'openai', 'gpt-test', ?3, ?3)",
            params![THREAD_ID, PAPER_ID, TS],
        )?;
        conn.execute(
            "INSERT INTO ai_messages
               (id, thread_id, sequence_no, role, content_markdown, status,
                in_reply_to_id, provider_id, model_id, prompt_version, context_json,
                token_usage_json, error_json, created_at, updated_at)
             VALUES (?1, ?2, 1, 'user', '解释这篇论文', 'complete', NULL, NULL, NULL,
                     'explanation-v1', NULL, NULL, NULL, ?3, ?3)",
            params![USER_MESSAGE_ID, THREAD_ID, TS],
        )?;
        conn.execute(
            "INSERT INTO ai_messages
               (id, thread_id, sequence_no, role, content_markdown, status,
                in_reply_to_id, provider_id, model_id, prompt_version, context_json,
                token_usage_json, error_json, created_at, updated_at)
             VALUES (?1, ?2, 2, 'assistant', '这是完整回答', 'complete', ?3, 'openai',
                     'gpt-test', 'explanation-v1', NULL, NULL, NULL, ?4, ?4)",
            params![ASSISTANT_MESSAGE_ID, THREAD_ID, USER_MESSAGE_ID, TS],
        )?;
        conn.execute(
            "INSERT INTO ai_excerpts
               (id, paper_id, highlight_id, anchor_kind, page_index, anchor_json,
                question_markdown, answer_markdown, provider_id, model_id, prompt_version,
                source_thread_id, source_message_id, created_at, updated_at)
             VALUES (?1, ?2, NULL, 'paper', 0, '{}', '解释这篇论文', '已保存摘录', 'openai',
                     'gpt-test', 'explanation-v1', ?3, ?4, ?5, ?5)",
            params![EXCERPT_ID, PAPER_ID, THREAD_ID, ASSISTANT_MESSAGE_ID, TS],
        )?;
        Ok(())
    })
    .unwrap();
}

fn seed_non_cache_data(db: &Database) {
    db.with_conn(|conn| {
        conn.execute(
            "INSERT INTO reading_progress
               (paper_id, page_index, page_offset, view_mode, zoom, last_opened_at, updated_at)
             VALUES (?1, 1, 0.25, 'bilingual', 1.2, ?2, ?2)",
            params![PAPER_ID, TS],
        )?;
        conn.execute(
            "INSERT INTO highlights
               (id, paper_id, page_index, text_start, text_end, quote_exact, quote_prefix,
                quote_suffix, rects_json, color_key, translation_snapshot, anchor_status,
                created_at, updated_at)
             VALUES (?1, ?2, 0, 5, 18, 'Attention is all you need', NULL, NULL,
                     '[[0.1,0.2,0.9,0.3]]', 'yellow', '注意力就是你所需要的一切', 'valid', ?3, ?3)",
            params![HIGHLIGHT_ID, PAPER_ID, TS],
        )?;
        conn.execute(
            "INSERT INTO highlight_notes
               (highlight_id, body_markdown, created_at, updated_at)
             VALUES (?1, '我的笔记', ?2, ?2)",
            params![HIGHLIGHT_ID, TS],
        )?;
        conn.execute(
            "INSERT INTO settings (key, value_json, updated_at)
             VALUES ('general', '{\"targetLanguage\":\"zh-CN\"}', ?1)",
            params![TS],
        )?;
        Ok(())
    })
    .unwrap();
}

fn row_count(state: &AppState, table: &str) -> i64 {
    state
        .db
        .with_conn(|conn| {
            let count: i64 = conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
                row.get(0)
            })?;
            Ok(count)
        })
        .unwrap()
}

#[test]
fn usage_reports_extraction_translation_ai_library_and_database_sizes() {
    let (_dir, state) = temp_state();
    seed_paper(&state);
    let (text_bytes, thumb_bytes) = seed_cache_files(&state);
    seed_translation_entries(&state.db);
    seed_ai_history_and_excerpt(&state.db);
    let pdf_bytes = b"%PDF-1.7 fake paper bytes".to_vec();
    fs::write(
        state.paths.pdfs_dir().join(format!("{PAPER_ID}.pdf")),
        &pdf_bytes,
    )
    .unwrap();

    let usage = paper_reading_assistant_lib::cache_data::usage(&state.db, &state.paths).unwrap();

    assert_eq!(usage.text_cache_bytes, text_bytes);
    assert_eq!(usage.text_cache_files, 1);
    assert_eq!(usage.thumbnail_cache_bytes, thumb_bytes);
    assert_eq!(usage.thumbnail_cache_files, 1);
    assert_eq!(
        usage.extraction_cache_bytes,
        text_bytes + thumb_bytes
    );
    assert_eq!(usage.extraction_cache_files, 2);

    assert_eq!(usage.translation_entry_count, 2);
    let source_text_bytes = "注意力就是一切".len() as u64 + "hello world".len() as u64;
    assert!(
        usage.translation_estimated_bytes >= source_text_bytes,
        "estimate should cover stored translation text: {usage:?}"
    );

    assert_eq!(usage.ai_thread_count, 1);
    assert_eq!(usage.ai_message_count, 2);
    assert!(usage.ai_history_estimated_bytes >= "这是完整回答".len() as u64);

    assert_eq!(usage.library_pdf_count, 1);
    assert_eq!(usage.library_pdf_bytes, pdf_bytes.len() as u64);
    let main_db_bytes = fs::metadata(state.paths.db_path()).unwrap().len();
    assert!(usage.database_bytes >= main_db_bytes);

    // Recomputing after removing one cache file reflects the new state.
    fs::remove_file(state.paths.thumbs_cache_dir().join(format!("{SHA}.png"))).unwrap();
    let refreshed = paper_reading_assistant_lib::cache_data::usage(&state.db, &state.paths).unwrap();
    assert_eq!(refreshed.extraction_cache_bytes, text_bytes);
    assert_eq!(refreshed.extraction_cache_files, 1);
    assert_eq!(refreshed.thumbnail_cache_bytes, 0);
}

#[test]
fn clear_extraction_cache_removes_only_cache_files_and_reports_freed_space() {
    let (_dir, state) = temp_state();
    seed_paper(&state);
    let (text_bytes, thumb_bytes) = seed_cache_files(&state);
    fs::write(
        state.paths.text_cache_dir().join("extra.json"),
        b"extra cache",
    )
    .unwrap();
    seed_translation_entries(&state.db);
    seed_ai_history_and_excerpt(&state.db);
    seed_non_cache_data(&state.db);
    let pdf_path = state.paths.pdfs_dir().join(format!("{PAPER_ID}.pdf"));
    fs::write(&pdf_path, b"%PDF-1.7 data").unwrap();

    let report =
        paper_reading_assistant_lib::cache_data::clear_extraction_cache(&state.paths).unwrap();

    assert_eq!(report.removed_files, 3);
    assert_eq!(
        report.freed_bytes,
        text_bytes + thumb_bytes + "extra cache".len() as u64
    );
    assert!(report.message.contains("缓存"));
    assert!(fs::read_dir(state.paths.text_cache_dir())
        .unwrap()
        .next()
        .is_none());
    assert!(fs::read_dir(state.paths.thumbs_cache_dir())
        .unwrap()
        .next()
        .is_none());
    assert!(state.paths.text_cache_dir().is_dir());
    assert!(state.paths.thumbs_cache_dir().is_dir());

    // Non-cache data is untouched.
    assert!(pdf_path.exists());
    assert_eq!(row_count(&state, "papers"), 1);
    assert_eq!(row_count(&state, "paper_files"), 1);
    assert_eq!(row_count(&state, "highlights"), 1);
    assert_eq!(row_count(&state, "highlight_notes"), 1);
    assert_eq!(row_count(&state, "reading_progress"), 1);
    assert_eq!(row_count(&state, "settings"), 1);
    assert_eq!(row_count(&state, "translation_entries"), 2);
    assert_eq!(row_count(&state, "ai_threads"), 1);
    assert_eq!(row_count(&state, "ai_messages"), 2);
    assert_eq!(row_count(&state, "ai_excerpts"), 1);
}

#[test]
fn clear_translation_cache_deletes_only_entries_and_keeps_highlight_snapshot() {
    let (_dir, state) = temp_state();
    seed_paper(&state);
    seed_cache_files(&state);
    seed_translation_entries(&state.db);
    seed_ai_history_and_excerpt(&state.db);
    seed_non_cache_data(&state.db);

    let report = paper_reading_assistant_lib::cache_data::clear_translation_cache(&state.db).unwrap();

    assert_eq!(report.deleted_entries, 2);
    assert!(report.message.contains("翻译缓存"));
    assert_eq!(row_count(&state, "translation_entries"), 0);

    // Highlight translation snapshot is independent of the translation cache.
    let snapshot: Option<String> = state
        .db
        .with_conn(|conn| {
            let value = conn.query_row(
                "SELECT translation_snapshot FROM highlights WHERE id = ?1",
                [HIGHLIGHT_ID],
                |row| row.get(0),
            )?;
            Ok(value)
        })
        .unwrap();
    assert_eq!(snapshot.as_deref(), Some("注意力就是你所需要的一切"));

    // Everything else is untouched.
    assert_eq!(row_count(&state, "papers"), 1);
    assert_eq!(row_count(&state, "paper_files"), 1);
    assert_eq!(row_count(&state, "highlights"), 1);
    assert_eq!(row_count(&state, "highlight_notes"), 1);
    assert_eq!(row_count(&state, "reading_progress"), 1);
    assert_eq!(row_count(&state, "settings"), 1);
    assert_eq!(row_count(&state, "ai_threads"), 1);
    assert_eq!(row_count(&state, "ai_messages"), 2);
    assert_eq!(row_count(&state, "ai_excerpts"), 1);
    assert!(state
        .paths
        .text_cache_dir()
        .join(format!("{SHA}.json"))
        .exists());

    // Clearing an already-empty cache is idempotent and reports zero.
    let again = paper_reading_assistant_lib::cache_data::clear_translation_cache(&state.db).unwrap();
    assert_eq!(again.deleted_entries, 0);
}

#[test]
fn clear_ai_history_deletes_threads_and_messages_cancels_ai_jobs_and_keeps_excerpts() {
    let (_dir, state) = temp_state();
    seed_paper(&state);
    seed_cache_files(&state);
    seed_translation_entries(&state.db);
    seed_ai_history_and_excerpt(&state.db);
    seed_non_cache_data(&state.db);

    let ai_job = state.jobs.register_ai_for_provider("openai");
    let translation_job = state.jobs.register_for_provider("openai");

    let report =
        paper_reading_assistant_lib::cache_data::clear_ai_history(&state.db, &state.jobs).unwrap();

    assert_eq!(report.deleted_threads, 1);
    assert_eq!(report.deleted_messages, 2);
    assert_eq!(report.cancelled_requests, 1);
    assert_eq!(report.preserved_excerpts, 1);
    assert!(report.message.contains("AI 历史"));
    assert!(ai_job.token.is_cancelled());
    assert!(!translation_job.token.is_cancelled());

    assert_eq!(row_count(&state, "ai_threads"), 0);
    assert_eq!(row_count(&state, "ai_messages"), 0);
    assert_eq!(row_count(&state, "ai_excerpts"), 1);

    // Saved excerpt survives with its answer intact and source_message_id nulled.
    let (answer, source_message_id): (String, Option<String>) = state
        .db
        .with_conn(|conn| {
            let row = conn.query_row(
                "SELECT answer_markdown, source_message_id FROM ai_excerpts WHERE id = ?1",
                [EXCERPT_ID],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            Ok(row)
        })
        .unwrap();
    assert_eq!(answer, "已保存摘录");
    assert_eq!(source_message_id, None);

    // Non-AI data and caches remain untouched.
    assert_eq!(row_count(&state, "papers"), 1);
    assert_eq!(row_count(&state, "highlights"), 1);
    assert_eq!(row_count(&state, "highlight_notes"), 1);
    assert_eq!(row_count(&state, "reading_progress"), 1);
    assert_eq!(row_count(&state, "settings"), 1);
    assert_eq!(row_count(&state, "translation_entries"), 2);
    assert!(state
        .paths
        .text_cache_dir()
        .join(format!("{SHA}.json"))
        .exists());
    assert!(state
        .paths
        .thumbs_cache_dir()
        .join(format!("{SHA}.png"))
        .exists());

    // Clearing again is idempotent.
    let again =
        paper_reading_assistant_lib::cache_data::clear_ai_history(&state.db, &state.jobs).unwrap();
    assert_eq!(again.deleted_threads, 0);
    assert_eq!(again.deleted_messages, 0);
    assert_eq!(again.cancelled_requests, 0);
    assert_eq!(again.preserved_excerpts, 1);
}
