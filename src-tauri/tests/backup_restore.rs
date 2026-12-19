//! Ticket 17 contract tests: backup export, validation/staging, atomic restore,
//! rollback, Obsidian rematch protection, and privacy boundaries.
//!
//! Every filesystem test uses fresh temporary directories and an in-memory
//! secret store; the user's real vault, Keychain, and library are never touched.

use paper_reading_assistant_lib::backup;
use std::sync::Mutex;
static TEST_LOCK: Mutex<()> = Mutex::new(());

fn lock_tests() -> std::sync::MutexGuard<'static, ()> {
    TEST_LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}
use paper_reading_assistant_lib::platform::paths::AppPaths;
use paper_reading_assistant_lib::platform::secrets::{MemorySecretStore, SecretString};
use paper_reading_assistant_lib::providers::registry::ProviderRegistry;
use paper_reading_assistant_lib::state::AppState;
use rusqlite::params;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::sync::Arc;
use tempfile::TempDir;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

const PAPER_ID: &str = "0193b1a0-0000-7000-8000-000000000001";
const THREAD_ID: &str = "0193b1a0-0000-7000-8000-000000000201";
const USER_MESSAGE_ID: &str = "0193b1a0-0000-7000-8000-000000000301";
const ASSISTANT_MESSAGE_ID: &str = "0193b1a0-0000-7000-8000-000000000302";
const EXCERPT_ID: &str = "0193b1a0-0000-7000-8000-000000000501";
const HIGHLIGHT_ID: &str = "0193b1a0-0000-7000-8000-000000000401";
const TS: &str = "2026-12-19T00:00:00.000Z";
const PDF_BYTES: &[u8] = b"%PDF-1.7 backup test paper bytes";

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

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        write!(&mut out, "{byte:02x}").unwrap();
    }
    out
}

fn seed_library(state: &AppState) {
    let pdf_sha = sha256_hex(PDF_BYTES);
    state
        .db
        .with_conn(|conn| {
            conn.execute(
                "INSERT INTO papers
                   (id, title, authors_json, year, venue, doi, arxiv, target_language, tags_json, created_at, updated_at)
                 VALUES (?1, 'Backup Paper', '[\"Ada\"]', 2024, NULL, NULL, NULL, NULL, '[\"ml\"]', ?2, ?2)",
                params![PAPER_ID, TS],
            )?;
            conn.execute(
                "INSERT INTO paper_files
                   (id, paper_id, sha256, relative_path, original_filename, byte_size, page_count, imported_at, updated_at)
                 VALUES ('0193b1a0-0000-7000-8000-000000000101', ?1, ?2, ?3, 'paper.pdf', ?4, 2, ?5, ?5)",
                params![
                    PAPER_ID,
                    pdf_sha,
                    format!("library/pdfs/{PAPER_ID}.pdf"),
                    PDF_BYTES.len() as i64,
                    TS
                ],
            )?;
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
            conn.execute(
                "INSERT INTO translation_entries
                   (id, paper_id, file_sha256, block_id, page_index, source_text_hash,
                    source_language, target_language, provider_id, model_id, prompt_version,
                    glossary_version, translated_text, created_at)
                 VALUES ('0193b1a0-0000-7000-8000-000000000601', ?1, ?2, 'p0-b0', 0,
                         'source-hash', 'en', 'zh-CN', 'openai', 'gpt-test',
                         'translation-v1', '', '注意力就是一切', ?3)",
                params![PAPER_ID, pdf_sha, TS],
            )?;
            conn.execute(
                "INSERT INTO settings (key, value_json, updated_at)
                 VALUES ('general', '{\"targetLanguage\":\"zh-CN\",\"explanationLanguage\":\"zh-CN\"}', ?1)",
                params![TS],
            )?;
            Ok(())
        })
        .unwrap();
    fs::write(state.paths.pdfs_dir().join(format!("{PAPER_ID}.pdf")), PDF_BYTES).unwrap();
    state.paths.ensure_dirs().unwrap();
    fs::write(state.paths.pdfs_dir().join(format!("{PAPER_ID}.pdf")), PDF_BYTES).unwrap();
    state
        .secrets
        .set_secret(
            &paper_reading_assistant_lib::platform::secrets::provider_account("openai"),
            &SecretString::new("sk-backup-secret-1234567890"),
        )
        .unwrap();
}

fn read_zip_entries(zip_path: &std::path::Path) -> BTreeMap<String, Vec<u8>> {
    let file = fs::File::open(zip_path).unwrap();
    let mut archive = ZipArchive::new(file).unwrap();
    let mut entries = BTreeMap::new();
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).unwrap();
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        entries.insert(entry.name().to_string(), bytes);
    }
    entries
}

/// Rewrite a zip with modified entries (for corruption tests).
fn rewrite_zip(
    source: &std::path::Path,
    target: &std::path::Path,
    mutate: impl FnOnce(BTreeMap<String, Vec<u8>>) -> BTreeMap<String, Vec<u8>>,
) {
    let entries = mutate(read_zip_entries(source));
    let file = fs::File::create(target).unwrap();
    let mut writer = ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for (name, bytes) in entries {
        writer.start_file(name, options).unwrap();
        writer.write_all(&bytes).unwrap();
    }
    writer.finish().unwrap();
}

#[test]
fn export_writes_manifest_vacuum_snapshot_and_pdfs_atomically_without_secrets() {
    let _guard = lock_tests();
    let (dir, state) = temp_state();
    seed_library(&state);
    let destination = dir.path().join("exports").join("paper-reading-assistant-backup-20261219-120000.zip");
    fs::create_dir_all(destination.parent().unwrap()).unwrap();

    let mut stages = Vec::new();
    let result = backup::export_backup_with_progress(
        &state.db,
        &state.paths,
        &destination,
        &mut |progress| stages.push(progress.stage.clone()),
    )
    .unwrap();

    assert_eq!(result.path, destination.to_string_lossy());
    assert_eq!(
        result.file_name,
        "paper-reading-assistant-backup-20261219-120000.zip"
    );
    assert!(result.byte_size > 0);
    assert_eq!(fs::metadata(&destination).unwrap().len(), result.byte_size);
    assert!(!stages.is_empty());

    let entries = read_zip_entries(&destination);
    assert_eq!(
        entries.keys().cloned().collect::<Vec<_>>(),
        vec![
            "library.db".to_string(),
            format!("library/pdfs/{PAPER_ID}.pdf"),
            "manifest.json".to_string(),
        ]
    );
    assert!(!entries.keys().any(|name| name.contains("-wal") || name.contains("-shm")));
    assert_eq!(
        entries.get(&format!("library/pdfs/{PAPER_ID}.pdf")).unwrap(),
        PDF_BYTES
    );

    // No Keychain secret material appears anywhere in the archive.
    let raw_zip = fs::read(&destination).unwrap();
    assert!(
        !raw_zip
            .windows(b"sk-backup-secret-1234567890".len())
            .any(|window| window == b"sk-backup-secret-1234567890")
    );

    let manifest: serde_json::Value =
        serde_json::from_slice(entries.get("manifest.json").unwrap()).unwrap();
    assert_eq!(manifest["formatVersion"], 1);
    assert_eq!(manifest["appVersion"], env!("CARGO_PKG_VERSION"));
    assert_eq!(manifest["schemaVersion"], 1);
    assert!(manifest["createdAt"].as_str().unwrap().ends_with('Z'));
    assert_eq!(manifest["counts"]["papers"], 1);
    assert_eq!(manifest["counts"]["paper_files"], 1);
    assert_eq!(manifest["counts"]["highlights"], 1);
    assert_eq!(manifest["counts"]["highlight_notes"], 1);
    assert_eq!(manifest["counts"]["ai_excerpts"], 1);
    assert_eq!(manifest["counts"]["translation_entries"], 1);
    assert_eq!(manifest["counts"]["settings"], 1);
    assert_eq!(manifest["database"]["path"], "library.db");
    assert_eq!(
        manifest["database"]["sha256"],
        sha256_hex(entries.get("library.db").unwrap())
    );
    assert_eq!(
        manifest["database"]["byteSize"],
        entries.get("library.db").unwrap().len() as u64
    );
    assert_eq!(manifest["pdfs"][0]["path"], format!("library/pdfs/{PAPER_ID}.pdf"));
    assert_eq!(manifest["pdfs"][0]["paperId"], PAPER_ID);
    assert_eq!(manifest["pdfs"][0]["sha256"], sha256_hex(PDF_BYTES));
    assert_eq!(manifest["pdfs"][0]["byteSize"], PDF_BYTES.len() as u64);

    // The VACUUM INTO snapshot is a standalone, integrity-checked SQLite DB
    // containing committed data and no live WAL dependency.
    let snapshot_path = dir.path().join("snapshot.db");
    fs::write(&snapshot_path, entries.get("library.db").unwrap()).unwrap();
    let conn = rusqlite::Connection::open(&snapshot_path).unwrap();
    let integrity: String = conn
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .unwrap();
    assert_eq!(integrity, "ok");
    let version: i64 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap();
    assert_eq!(version, 1);
    let title: String = conn
        .query_row("SELECT title FROM papers WHERE id = ?1", [PAPER_ID], |row| row.get(0))
        .unwrap();
    assert_eq!(title, "Backup Paper");

    // Atomic finalization leaves no temp file beside the destination.
    let names: Vec<String> = fs::read_dir(destination.parent().unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, vec!["paper-reading-assistant-backup-20261219-120000.zip"]);
}

#[test]
fn prepare_restore_validates_archive_and_returns_summary_without_touching_library() {
    let _guard = lock_tests();
    let (dir, state) = temp_state();
    seed_library(&state);
    let export_path = dir.path().join("backup.zip");
    backup::export_backup(&state.db, &state.paths, &export_path).unwrap();

    let live_db_before = fs::read(state.paths.db_path()).unwrap();
    let live_pdf_before = fs::read(state.paths.pdfs_dir().join(format!("{PAPER_ID}.pdf"))).unwrap();

    let preview = backup::prepare_restore(&state.paths, &export_path).unwrap();
    assert_eq!(preview.source_path, export_path.to_string_lossy());
    assert_eq!(preview.schema_version, 1);
    assert_eq!(preview.app_version, env!("CARGO_PKG_VERSION"));
    assert_eq!(preview.format_version, 1);
    assert_eq!(preview.counts.papers, 1);
    assert_eq!(preview.counts.highlights, 1);
    assert_eq!(preview.counts.highlight_notes, 1);
    assert_eq!(preview.counts.ai_excerpts, 1);
    assert_eq!(preview.archive_bytes, fs::metadata(&export_path).unwrap().len());
    assert!(preview.created_at.ends_with('Z'));
    assert!(paper_reading_assistant_lib::ids::is_uuid_v7(&preview.staging_id));

    // Staging is complete and the live library was not modified.
    assert_eq!(fs::read(state.paths.db_path()).unwrap(), live_db_before);
    assert_eq!(
        fs::read(state.paths.pdfs_dir().join(format!("{PAPER_ID}.pdf"))).unwrap(),
        live_pdf_before
    );
    let staging_dir = state
        .paths
        .data_dir
        .join(backup::RESTORE_STAGING_DIR)
        .join(&preview.staging_id);
    assert!(staging_dir.join("manifest.json").is_file());
    assert!(staging_dir.join("library.db").is_file());
    assert!(staging_dir
        .join(format!("library/pdfs/{PAPER_ID}.pdf"))
        .is_file());

    backup::cancel_restore(&state.paths, &preview.staging_id).unwrap();
    assert!(!staging_dir.exists());
}

#[test]
fn apply_restore_requires_confirmation_replaces_library_and_settings_atomically() {
    let _guard = lock_tests();
    let (dir, state) = temp_state();
    seed_library(&state);
    let export_path = dir.path().join("backup.zip");
    backup::export_backup(&state.db, &state.paths, &export_path).unwrap();

    // Mutate the live Library after the backup: change content and paper count.
    state
        .db
        .with_conn(|conn| {
            conn.execute("UPDATE papers SET title = 'Mutated Paper' WHERE id = ?1", [PAPER_ID])?;
            conn.execute("DELETE FROM translation_entries", [])?;
            conn.execute(
                "UPDATE settings SET value_json = '{\"targetLanguage\":\"ja\"}' WHERE key = 'general'",
                [],
            )?;
            conn.execute(
                "INSERT INTO papers (id, title, authors_json, year, tags_json, created_at, updated_at)
                 VALUES ('0193b1a0-0000-7000-8000-000000000099', 'Extra Live Paper', '[]', 2025, '[]', ?1, ?1)",
                [TS],
            )?;
            Ok(())
        })
        .unwrap();
    fs::write(
        state.paths.pdfs_dir().join(format!("{PAPER_ID}.pdf")),
        b"%PDF-1.7 mutated bytes",
    )
    .unwrap();
    fs::write(
        state.paths.pdfs_dir().join("0193b1a0-0000-7000-8000-000000000099.pdf"),
        b"%PDF-1.7 extra live pdf",
    )
    .unwrap();

    let live_db_before = fs::read(state.paths.db_path()).unwrap();
    let preview = backup::prepare_restore(&state.paths, &export_path).unwrap();
    let staging_dir = state
        .paths
        .data_dir
        .join(backup::RESTORE_STAGING_DIR)
        .join(&preview.staging_id);
    assert!(staging_dir.is_dir());

    // Unconfirmed apply is refused and leaves everything untouched.
    let err = backup::apply_restore(&state.db, &state.paths, &preview.staging_id, false).unwrap_err();
    assert_eq!(err.kind, paper_reading_assistant_lib::error::ErrorKind::Validation);
    assert_eq!(fs::read(state.paths.db_path()).unwrap(), live_db_before);
    assert!(staging_dir.is_dir());

    let result = backup::apply_restore(&state.db, &state.paths, &preview.staging_id, true).unwrap();
    assert_eq!(result.counts.papers, 1);
    assert_eq!(result.counts.highlights, 1);
    assert_eq!(result.counts.highlight_notes, 1);
    assert_eq!(result.counts.ai_excerpts, 1);
    assert_eq!(result.schema_version, 1);
    assert!(result.message.contains("恢复"));
    assert!(!staging_dir.exists());

    // Library DB contents and PDFs match the backup exactly.
    state
        .db
        .with_conn(|conn| {
            let papers: i64 = conn.query_row("SELECT COUNT(*) FROM papers", [], |r| r.get(0))?;
            assert_eq!(papers, 1);
            let title: String =
                conn.query_row("SELECT title FROM papers WHERE id = ?1", [PAPER_ID], |r| r.get(0))?;
            assert_eq!(title, "Backup Paper");
            let notes: String = conn.query_row(
                "SELECT body_markdown FROM highlight_notes WHERE highlight_id = ?1",
                [HIGHLIGHT_ID],
                |r| r.get(0),
            )?;
            assert_eq!(notes, "我的笔记");
            let excerpt: String = conn.query_row(
                "SELECT answer_markdown FROM ai_excerpts WHERE id = ?1",
                [EXCERPT_ID],
                |r| r.get(0),
            )?;
            assert_eq!(excerpt, "已保存摘录");
            let translation: String = conn.query_row(
                "SELECT translated_text FROM translation_entries WHERE paper_id = ?1",
                [PAPER_ID],
                |r| r.get(0),
            )?;
            assert_eq!(translation, "注意力就是一切");
            let settings: String = conn.query_row(
                "SELECT value_json FROM settings WHERE key = 'general'",
                [],
                |r| r.get(0),
            )?;
            assert!(settings.contains("zh-CN"));
            assert!(!settings.contains("ja"));
            Ok(())
        })
        .unwrap();
    assert_eq!(
        fs::read(state.paths.pdfs_dir().join(format!("{PAPER_ID}.pdf"))).unwrap(),
        PDF_BYTES
    );
    assert!(!state
        .paths
        .pdfs_dir()
        .join("0193b1a0-0000-7000-8000-000000000099.pdf")
        .exists());
    let staging_root = state.paths.data_dir.join(backup::RESTORE_STAGING_DIR);
    assert!(!staging_root.exists() || fs::read_dir(&staging_root).unwrap().next().is_none());

    // Restored database remains writable/normal.
    state
        .db
        .with_conn(|conn| {
            conn.execute("UPDATE papers SET title = 'After Restore' WHERE id = ?1", [PAPER_ID])?;
            Ok(())
        })
        .unwrap();
}

#[test]
fn stale_generation_translation_writes_are_rejected_after_restore() {
    use paper_reading_assistant_lib::error::ErrorKind;
    use paper_reading_assistant_lib::translation::{store_translation, TranslationCacheKey};
    let _guard = lock_tests();
    let (dir, state) = temp_state();
    seed_library(&state);
    let export_path = dir.path().join("backup.zip");
    backup::export_backup(&state.db, &state.paths, &export_path).unwrap();
    let preview = backup::prepare_restore(&state.paths, &export_path).unwrap();
    let old_generation = state.db.generation();

    backup::apply_restore(&state.db, &state.paths, &preview.staging_id, true).unwrap();
    assert!(state.db.generation() > old_generation);

    let stale_key = TranslationCacheKey {
        file_sha256: sha256_hex(PDF_BYTES),
        block_id: "stale-block".into(),
        source_text_hash: "stale-source".into(),
        source_language: "en".into(),
        target_language: "zh-CN".into(),
        provider_id: "openai".into(),
        model_id: "gpt-test".into(),
        prompt_version: "translation-v1".into(),
        glossary_version: String::new(),
    };
    let err = state
        .db
        .with_conn_if_generation(old_generation, |conn| {
            store_translation(conn, PAPER_ID, 0, &stale_key, "过期的译文")
        })
        .unwrap_err();
    assert_eq!(err.kind, ErrorKind::Cancelled);
    let count: i64 = state
        .db
        .with_conn(|conn| {
            Ok(conn.query_row(
                "SELECT COUNT(*) FROM translation_entries",
                [],
                |row| row.get(0),
            )?)
        })
        .unwrap();
    assert_eq!(count, 1, "stale translation row must not be persisted");
}

#[test]
fn prepare_rejects_corrupt_manifest_pdf_db_counts_schema_and_zip_slip_without_touching_library() {
    let _guard = lock_tests();
    let (dir, state) = temp_state();
    seed_library(&state);
    let good_zip = dir.path().join("good.zip");
    backup::export_backup(&state.db, &state.paths, &good_zip).unwrap();
    let live_db_before = fs::read(state.paths.db_path()).unwrap();
    let live_pdf_before = fs::read(state.paths.pdfs_dir().join(format!("{PAPER_ID}.pdf"))).unwrap();

    let assert_unchanged = || {
        assert_eq!(fs::read(state.paths.db_path()).unwrap(), live_db_before);
        assert_eq!(
            fs::read(state.paths.pdfs_dir().join(format!("{PAPER_ID}.pdf"))).unwrap(),
            live_pdf_before
        );
        let staging_root = state.paths.data_dir.join(backup::RESTORE_STAGING_DIR);
        assert!(!staging_root.exists() || fs::read_dir(&staging_root).unwrap().next().is_none());
    };

    // 1) Corrupt manifest JSON.
    let corrupt_manifest = dir.path().join("corrupt-manifest.zip");
    rewrite_zip(&good_zip, &corrupt_manifest, |mut entries| {
        entries.insert("manifest.json".into(), b"{not valid json".to_vec());
        entries
    });
    let err = backup::prepare_restore(&state.paths, &corrupt_manifest).unwrap_err();
    assert_eq!(err.kind, paper_reading_assistant_lib::error::ErrorKind::BackupInvalid);
    assert!(err.message.contains("manifest") || err.message.contains("清单"), "{}", err.message);
    assert_unchanged();

    // 2) Corrupt PDF bytes (SHA-256 mismatch).
    let corrupt_pdf = dir.path().join("corrupt-pdf.zip");
    rewrite_zip(&good_zip, &corrupt_pdf, |mut entries| {
        let key = format!("library/pdfs/{PAPER_ID}.pdf");
        let mut tampered = PDF_BYTES.to_vec();
        tampered[0] = b'X';
        entries.insert(key, tampered);
        entries
    });
    let err = backup::prepare_restore(&state.paths, &corrupt_pdf).unwrap_err();
    assert_eq!(err.kind, paper_reading_assistant_lib::error::ErrorKind::BackupInvalid);
    assert!(err.message.contains("PDF SHA-256"), "{}", err.message);
    assert_unchanged();

    // 2b) Manifest and staged PDF agree with each other but disagree with the
    // DB paper_files.sha256 row.
    let db_mismatch = dir.path().join("db-pdf-sha-mismatch.zip");
    let staged_manifest: serde_json::Value =
        serde_json::from_slice(read_zip_entries(&good_zip).get("manifest.json").unwrap()).unwrap();
    rewrite_zip(&good_zip, &db_mismatch, |mut entries| {
        let replacement = b"%PDF-1.7 different backup bytes".to_vec();
        let replacement_sha = sha256_hex(&replacement);
        entries.insert(
            format!("library/pdfs/{PAPER_ID}.pdf"),
            replacement.clone(),
        );
        let mut manifest = staged_manifest.clone();
        manifest["pdfs"][0]["sha256"] = serde_json::Value::String(replacement_sha);
        manifest["pdfs"][0]["byteSize"] = serde_json::Value::from(replacement.len() as u64);
        entries.insert(
            "manifest.json".into(),
            serde_json::to_vec(&manifest).unwrap(),
        );
        entries
    });
    let err = backup::prepare_restore(&state.paths, &db_mismatch).unwrap_err();
    assert_eq!(err.kind, paper_reading_assistant_lib::error::ErrorKind::BackupInvalid);
    assert!(
        err.message.contains("paper_files") || err.message.contains("数据库"),
        "{}",
        err.message
    );
    assert_unchanged();

    // 3) Corrupt DB even when manifest checksum/size are updated to match so
    // PRAGMA integrity_check must reject it.
    let corrupt_db = dir.path().join("corrupt-db.zip");
    let good_entries = read_zip_entries(&good_zip);
    let good_manifest: serde_json::Value =
        serde_json::from_slice(good_entries.get("manifest.json").unwrap()).unwrap();
    rewrite_zip(&good_zip, &corrupt_db, |mut entries| {
        let garbage = vec![0x42u8; 4096];
        entries.insert("library.db".into(), garbage.clone());
        let mut manifest = good_manifest.clone();
        manifest["database"]["sha256"] = serde_json::Value::String(sha256_hex(&garbage));
        manifest["database"]["byteSize"] = serde_json::Value::from(garbage.len() as u64);
        entries.insert(
            "manifest.json".into(),
            serde_json::to_vec(&manifest).unwrap(),
        );
        entries
    });
    let err = backup::prepare_restore(&state.paths, &corrupt_db).unwrap_err();
    assert_eq!(err.kind, paper_reading_assistant_lib::error::ErrorKind::BackupInvalid);
    assert!(
        err.message.contains("完整性") || err.message.contains("损坏") || err.message.contains("无法读取"),
        "{}",
        err.message
    );
    assert_unchanged();

    // 4) Table count mismatch.
    let bad_counts = dir.path().join("bad-counts.zip");
    rewrite_zip(&good_zip, &bad_counts, |mut entries| {
        let mut manifest = good_manifest.clone();
        manifest["counts"]["papers"] = serde_json::Value::from(2);
        entries.insert(
            "manifest.json".into(),
            serde_json::to_vec(&manifest).unwrap(),
        );
        entries
    });
    let err = backup::prepare_restore(&state.paths, &bad_counts).unwrap_err();
    assert_eq!(err.kind, paper_reading_assistant_lib::error::ErrorKind::BackupInvalid);
    assert!(err.message.contains("表计数不一致"), "{}", err.message);
    assert_unchanged();

    // 5) Schema newer than the application.
    let too_new = dir.path().join("too-new.zip");
    rewrite_zip(&good_zip, &too_new, |mut entries| {
        let mut manifest = good_manifest.clone();
        manifest["schemaVersion"] = serde_json::Value::from(999);
        entries.insert(
            "manifest.json".into(),
            serde_json::to_vec(&manifest).unwrap(),
        );
        entries
    });
    let err = backup::prepare_restore(&state.paths, &too_new).unwrap_err();
    assert_eq!(err.kind, paper_reading_assistant_lib::error::ErrorKind::BackupInvalid);
    assert!(err.message.contains("高于当前应用支持"), "{}", err.message);
    assert_unchanged();

    // 6) Manifest PDF list missing a PDF entry -> archive mismatch/missing.
    let missing_pdf = dir.path().join("missing-pdf.zip");
    rewrite_zip(&good_zip, &missing_pdf, |mut entries| {
        entries.remove(&format!("library/pdfs/{PAPER_ID}.pdf"));
        let mut manifest = good_manifest.clone();
        manifest["pdfs"] = serde_json::Value::Array(vec![]);
        manifest["counts"]["paper_files"] = serde_json::Value::from(0);
        // Also adjust DB count? The archive check rejects PDF mismatch first.
        entries.insert(
            "manifest.json".into(),
            serde_json::to_vec(&manifest).unwrap(),
        );
        entries
    });
    let err = backup::prepare_restore(&state.paths, &missing_pdf).unwrap_err();
    assert_eq!(err.kind, paper_reading_assistant_lib::error::ErrorKind::BackupInvalid);
    assert_unchanged();

    // 7) Zip slip / path traversal entry is rejected and nothing escapes.
    let zip_slip = dir.path().join("zip-slip.zip");
    rewrite_zip(&good_zip, &zip_slip, |mut entries| {
        entries.insert("../escaped.txt".into(), b"escape".to_vec());
        entries
    });
    let err = backup::prepare_restore(&state.paths, &zip_slip).unwrap_err();
    assert_eq!(err.kind, paper_reading_assistant_lib::error::ErrorKind::BackupInvalid);
    assert!(err.message.contains("不安全") || err.message.contains("不支持"), "{}", err.message);
    assert!(!dir.path().join("escaped.txt").exists());
    assert!(!state.paths.data_dir.join("escaped.txt").exists());
    assert_unchanged();

    // 8) Not a zip at all.
    let not_zip = dir.path().join("not-zip.zip");
    fs::write(&not_zip, b"hello").unwrap();
    let err = backup::prepare_restore(&state.paths, &not_zip).unwrap_err();
    assert_eq!(err.kind, paper_reading_assistant_lib::error::ErrorKind::BackupInvalid);
    assert_unchanged();
}

#[cfg(debug_assertions)]
#[test]
fn restore_swap_failure_rolls_back_and_keeps_staging_retryable() {
    use paper_reading_assistant_lib::error::ErrorKind;
    use paper_reading_assistant_lib::fault_injection::{self, FaultKind};
    let _guard = lock_tests();
    fault_injection::clear();

    let (dir, state) = temp_state();
    seed_library(&state);
    let export_path = dir.path().join("backup.zip");
    backup::export_backup(&state.db, &state.paths, &export_path).unwrap();
    let live_db_before = fs::read(state.paths.db_path()).unwrap();
    let live_pdf_before = fs::read(state.paths.pdfs_dir().join(format!("{PAPER_ID}.pdf"))).unwrap();

    let preview = backup::prepare_restore(&state.paths, &export_path).unwrap();
    let staging_dir = state
        .paths
        .data_dir
        .join(backup::RESTORE_STAGING_DIR)
        .join(&preview.staging_id);

    fault_injection::arm(FaultKind::RestoreSwapFailed);
    let err = backup::apply_restore(&state.db, &state.paths, &preview.staging_id, true).unwrap_err();
    assert_eq!(err.kind, ErrorKind::Io);
    assert!(err.message.contains("restore replacement failed"), "{}", err.message);
    assert_eq!(fault_injection::armed(), None);

    // Rollback restored the live DB + PDFs and reopened the DB connection.
    // (Raw DB bytes may differ after WAL checkpoint/close, so verify logical
    // content and the restored PDF bytes.)
    assert_eq!(
        fs::read(state.paths.pdfs_dir().join(format!("{PAPER_ID}.pdf"))).unwrap(),
        live_pdf_before
    );
    let (papers, title): (i64, String) = state
        .db
        .with_conn(|conn| {
            Ok((
                conn.query_row("SELECT COUNT(*) FROM papers", [], |r| r.get(0))?,
                conn.query_row("SELECT title FROM papers WHERE id = ?1", [PAPER_ID], |r| r.get(0))?,
            ))
        })
        .unwrap();
    assert_eq!(papers, 1);
    assert_eq!(title, "Backup Paper");
    let _ = live_db_before;
    assert!(staging_dir.join("library.db").is_file());
    assert!(staging_dir
        .join(format!("library/pdfs/{PAPER_ID}.pdf"))
        .is_file());

    // Retry after the one-shot fault succeeds with the same staging.
    let result = backup::apply_restore(&state.db, &state.paths, &preview.staging_id, true).unwrap();
    assert_eq!(result.counts.papers, 1);
    assert!(!staging_dir.exists());
}

#[cfg(debug_assertions)]
#[test]
fn backup_fault_injection_reports_categorized_errors_and_leaves_no_partial_files() {
    use paper_reading_assistant_lib::error::ErrorKind;
    use paper_reading_assistant_lib::fault_injection::{self, FaultKind};
    let _guard = lock_tests();
    fault_injection::clear();

    let (dir, state) = temp_state();
    seed_library(&state);
    let cases = [
        (FaultKind::DiskFull, ErrorKind::Io, "disk full"),
        (FaultKind::PermissionDenied, ErrorKind::Permission, "permission denied"),
        (FaultKind::WriteInterrupted, ErrorKind::Io, "interrupted"),
    ];
    for (fault, expected_kind, fragment) in cases {
        fault_injection::clear();
        let destination = dir.path().join(format!("fault-{fault:?}.zip"));
        fault_injection::arm(fault);
        let err =
            backup::export_backup(&state.db, &state.paths, &destination).unwrap_err();
        assert_eq!(err.kind, expected_kind, "{err:?}");
        assert!(err.message.contains(fragment), "{}", err.message);
        assert_eq!(fault_injection::armed(), None);
        assert!(!destination.exists());
        let leftovers: Vec<String> = fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| name.contains("fault-"))
            .collect();
        assert!(leftovers.is_empty(), "leftovers: {leftovers:?}");
        let backups_left: Vec<_> = fs::read_dir(state.paths.backups_dir())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert!(backups_left.is_empty(), "build leftovers: {backups_left:?}");
    }

    // Atomic finalization keeps an existing destination untouched on failure.
    let existing = dir.path().join("existing.zip");
    fs::write(&existing, b"previous-good-backup").unwrap();
    fault_injection::arm(FaultKind::WriteInterrupted);
    let err = backup::export_backup(&state.db, &state.paths, &existing).unwrap_err();
    assert_eq!(err.kind, ErrorKind::Io);
    assert_eq!(fs::read(&existing).unwrap(), b"previous-good-backup");
    let temp_leftovers: Vec<String> = fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with(".existing.zip."))
        .collect();
    assert!(temp_leftovers.is_empty(), "temp leftovers: {temp_leftovers:?}");

    // Corrupt-manifest injection produces a backup that restore validation rejects.
    fault_injection::clear();
    let corrupt_dest = dir.path().join("corrupt-injected.zip");
    fault_injection::arm(FaultKind::CorruptBackupManifest);
    backup::export_backup(&state.db, &state.paths, &corrupt_dest).unwrap();
    let err = backup::prepare_restore(&state.paths, &corrupt_dest).unwrap_err();
    assert_eq!(err.kind, ErrorKind::BackupInvalid);
    assert!(err.message.contains("manifest") || err.message.contains("清单"), "{}", err.message);

    // Corrupt staged DB injection is rejected during validation and cleaned up.
    fault_injection::clear();
    let good_dest = dir.path().join("good-for-db-fault.zip");
    backup::export_backup(&state.db, &state.paths, &good_dest).unwrap();
    fault_injection::arm(FaultKind::CorruptDatabase);
    let err = backup::prepare_restore(&state.paths, &good_dest).unwrap_err();
    assert_eq!(err.kind, ErrorKind::BackupInvalid);
    assert!(
        err.message.contains("SHA-256")
            || err.message.contains("完整性")
            || err.message.contains("不一致"),
        "{}",
        err.message
    );
    assert_eq!(fault_injection::armed(), None);
    fault_injection::clear();
}
