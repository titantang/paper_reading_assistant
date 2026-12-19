//! Cache and data usage inspection plus scoped cleanup operations for the
//! Settings "缓存与数据" section.
//!
//! Cleanup is intentionally narrow:
//! - extraction/thumbnail cleanup deletes only files inside the app cache
//!   `text/` and `thumbs/` directories;
//! - translation cache cleanup deletes only `translation_entries` rows (the
//!   `highlights.translation_snapshot` column is never touched);
//! - AI history cleanup cancels in-flight AI jobs and deletes `ai_threads`
//!   (cascading `ai_messages`); saved `ai_excerpts` are preserved via
//!   `ON DELETE SET NULL` on `source_message_id`.
//!
//! Papers, highlights, highlight notes, AI excerpts, reading progress, and
//! settings are never modified by any cleanup.

use crate::db::Database;
use crate::error::AppError;
use crate::jobs::{JobKind, JobRegistry};
use crate::platform::paths::AppPaths;
use serde::Serialize;
use std::ffi::OsString;
use std::fs;
use std::io::ErrorKind as IoErrorKind;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheDataUsage {
    pub text_cache_bytes: u64,
    pub text_cache_files: u64,
    pub thumbnail_cache_bytes: u64,
    pub thumbnail_cache_files: u64,
    pub extraction_cache_bytes: u64,
    pub extraction_cache_files: u64,
    pub translation_entry_count: u64,
    pub translation_estimated_bytes: u64,
    pub ai_thread_count: u64,
    pub ai_message_count: u64,
    pub ai_history_estimated_bytes: u64,
    pub library_pdf_count: u64,
    pub library_pdf_bytes: u64,
    pub database_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtractionCacheCleanup {
    pub removed_files: u64,
    pub freed_bytes: u64,
    pub message: String,
}

fn clear_cache_dir(dir: &Path, context: &str) -> Result<(u64, u64), AppError> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == IoErrorKind::NotFound => return Ok((0, 0)),
        Err(err) => return Err(AppError::from_io(context, &err)),
    };
    let mut removed = 0u64;
    let mut freed = 0u64;
    for entry in entries {
        let entry = entry.map_err(|err| AppError::from_io(context, &err))?;
        let metadata = fs::symlink_metadata(entry.path())
            .map_err(|err| AppError::from_io(context, &err))?;
        if !(metadata.is_file() || metadata.file_type().is_symlink()) {
            continue;
        }
        fs::remove_file(entry.path()).map_err(|err| AppError::from_io(context, &err))?;
        removed += 1;
        if metadata.is_file() {
            freed = freed.saturating_add(metadata.len());
        }
    }
    Ok((removed, freed))
}

/// Delete only the files inside the extraction (`text/`) and thumbnail
/// (`thumbs/`) cache directories. Directories themselves and every other app
/// file/database row are left intact.
pub fn clear_extraction_cache(paths: &AppPaths) -> Result<ExtractionCacheCleanup, AppError> {
    let (text_removed, text_freed) =
        clear_cache_dir(&paths.text_cache_dir(), "无法清理提取文本缓存")?;
    let (thumb_removed, thumb_freed) =
        clear_cache_dir(&paths.thumbs_cache_dir(), "无法清理缩略图缓存")?;
    Ok(ExtractionCacheCleanup {
        removed_files: text_removed.saturating_add(thumb_removed),
        freed_bytes: text_freed.saturating_add(thumb_freed),
        message: "已清理提取/缩略图缓存".to_string(),
    })
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TranslationCacheCleanup {
    pub deleted_entries: u64,
    pub message: String,
}

/// Delete all `translation_entries` rows in one statement. Highlight
/// translation snapshots, papers, annotations, AI data, progress, and settings
/// are not touched.
pub fn clear_translation_cache(db: &Database) -> Result<TranslationCacheCleanup, AppError> {
    let deleted_entries = db.with_conn(|conn| {
        conn.execute("DELETE FROM translation_entries", [])
            .map_err(|e| AppError::from_sqlite("无法清除翻译缓存", &e))
    })?;
    Ok(TranslationCacheCleanup {
        deleted_entries: deleted_entries as u64,
        message: "已清除翻译缓存".to_string(),
    })
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiHistoryCleanup {
    pub deleted_threads: u64,
    pub deleted_messages: u64,
    pub cancelled_requests: u64,
    pub preserved_excerpts: u64,
    pub message: String,
}

/// Cancel in-flight AI requests, then delete all `ai_messages` and
/// `ai_threads` in one transaction. Saved `ai_excerpts` are preserved; their
/// nullable `source_message_id` is set to NULL by the schema's foreign key.
pub fn clear_ai_history(db: &Database, jobs: &JobRegistry) -> Result<AiHistoryCleanup, AppError> {
    let cancelled = jobs.cancel_for_kind(JobKind::Ai);
    let (deleted_threads, deleted_messages, preserved_excerpts) = db.with_conn(|conn| {
        let tx = conn
            .transaction()
            .map_err(|e| AppError::from_sqlite("无法开始清除 AI 历史事务", &e))?;
        let deleted_messages: i64 = tx
            .query_row("SELECT COUNT(*) FROM ai_messages", [], |row| row.get(0))
            .map_err(|e| AppError::from_sqlite("无法统计 AI 消息", &e))?;
        let deleted_threads: i64 = tx
            .query_row("SELECT COUNT(*) FROM ai_threads", [], |row| row.get(0))
            .map_err(|e| AppError::from_sqlite("无法统计 AI 线程", &e))?;
        tx.execute("DELETE FROM ai_messages", [])
            .map_err(|e| AppError::from_sqlite("无法清除 AI 消息", &e))?;
        tx.execute("DELETE FROM ai_threads", [])
            .map_err(|e| AppError::from_sqlite("无法清除 AI 线程", &e))?;
        let preserved_excerpts: i64 = tx
            .query_row("SELECT COUNT(*) FROM ai_excerpts", [], |row| row.get(0))
            .map_err(|e| AppError::from_sqlite("无法统计已保存 AI 摘录", &e))?;
        tx.commit()
            .map_err(|e| AppError::from_sqlite("无法提交清除 AI 历史事务", &e))?;
        Ok((
            deleted_threads as u64,
            deleted_messages as u64,
            preserved_excerpts.max(0) as u64,
        ))
    })?;
    Ok(AiHistoryCleanup {
        deleted_threads,
        deleted_messages,
        cancelled_requests: cancelled.len() as u64,
        preserved_excerpts,
        message: "已清除 AI 历史".to_string(),
    })
}

fn directory_file_stats(dir: &Path, context: &str) -> Result<(u64, u64), AppError> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == IoErrorKind::NotFound => return Ok((0, 0)),
        Err(err) => return Err(AppError::from_io(context, &err)),
    };
    let mut bytes = 0u64;
    let mut files = 0u64;
    for entry in entries {
        let entry = entry.map_err(|err| AppError::from_io(context, &err))?;
        let metadata = fs::symlink_metadata(entry.path())
            .map_err(|err| AppError::from_io(context, &err))?;
        // Ignore subdirectories and symlinks so cleanup/usage can never walk
        // outside the app-owned cache directory.
        if metadata.is_file() {
            bytes = bytes.saturating_add(metadata.len());
            files += 1;
        }
    }
    Ok((bytes, files))
}

fn sidecar_path(db_path: &Path, suffix: &str) -> PathBuf {
    let mut name = OsString::from(db_path.as_os_str());
    name.push(suffix);
    PathBuf::from(name)
}

fn file_size_if_exists(path: &Path, context: &str) -> Result<u64, AppError> {
    match fs::metadata(path) {
        Ok(meta) if meta.is_file() => Ok(meta.len()),
        Ok(_) => Ok(0),
        Err(err) if err.kind() == IoErrorKind::NotFound => Ok(0),
        Err(err) => Err(AppError::from_io(context, &err)),
    }
}

fn database_total_bytes(paths: &AppPaths) -> Result<u64, AppError> {
    let db_path = paths.db_path();
    let mut total = 0u64;
    for path in [
        db_path.clone(),
        sidecar_path(&db_path, "-wal"),
        sidecar_path(&db_path, "-shm"),
    ] {
        total = total.saturating_add(file_size_if_exists(&path, "无法读取数据库占用")?);
    }
    Ok(total)
}

fn sql_count(conn: &rusqlite::Connection, sql: &str, context: &str) -> Result<u64, AppError> {
    let value: i64 = conn
        .query_row(sql, [], |row| row.get(0))
        .map_err(|e| AppError::from_sqlite(context, &e))?;
    Ok(value.max(0) as u64)
}

/// Compute current cache/data usage. Always reads fresh filesystem metadata
/// and database aggregates (used by initial load and "重新计算").
pub fn usage(db: &Database, paths: &AppPaths) -> Result<CacheDataUsage, AppError> {
    let (text_cache_bytes, text_cache_files) =
        directory_file_stats(&paths.text_cache_dir(), "无法统计提取文本缓存")?;
    let (thumbnail_cache_bytes, thumbnail_cache_files) =
        directory_file_stats(&paths.thumbs_cache_dir(), "无法统计缩略图缓存")?;
    let (library_pdf_bytes, library_pdf_count) = {
        let mut bytes = 0u64;
        let mut count = 0u64;
        let entries = match fs::read_dir(paths.pdfs_dir()) {
            Ok(entries) => Some(entries),
            Err(err) if err.kind() == IoErrorKind::NotFound => None,
            Err(err) => return Err(AppError::from_io("无法统计文库 PDF 占用", &err)),
        };
        if let Some(entries) = entries {
            for entry in entries {
                let entry = entry.map_err(|err| AppError::from_io("无法统计文库 PDF 占用", &err))?;
                let metadata = fs::symlink_metadata(entry.path())
                    .map_err(|err| AppError::from_io("无法统计文库 PDF 占用", &err))?;
                if metadata.is_file() {
                    bytes = bytes.saturating_add(metadata.len());
                    count += 1;
                }
            }
        }
        (bytes, count)
    };
    let database_bytes = database_total_bytes(paths)?;

    let (translation_entry_count, translation_estimated_bytes) = db.with_conn(|conn| {
        let count = sql_count(
            conn,
            "SELECT COUNT(*) FROM translation_entries",
            "无法统计翻译缓存条数",
        )?;
        let bytes = sql_count(
            conn,
            "SELECT COALESCE(SUM(
                LENGTH(CAST(id AS BLOB)) + LENGTH(CAST(paper_id AS BLOB)) +
                LENGTH(CAST(file_sha256 AS BLOB)) + LENGTH(CAST(block_id AS BLOB)) +
                LENGTH(CAST(source_text_hash AS BLOB)) +
                LENGTH(CAST(source_language AS BLOB)) +
                LENGTH(CAST(target_language AS BLOB)) +
                LENGTH(CAST(provider_id AS BLOB)) + LENGTH(CAST(model_id AS BLOB)) +
                LENGTH(CAST(prompt_version AS BLOB)) +
                LENGTH(CAST(glossary_version AS BLOB)) +
                LENGTH(CAST(translated_text AS BLOB)) +
                LENGTH(CAST(created_at AS BLOB))
             ), 0) FROM translation_entries",
            "无法估算翻译缓存体积",
        )?;
        Ok((count, bytes))
    })?;

    let (ai_thread_count, ai_message_count, ai_history_estimated_bytes) = db.with_conn(|conn| {
        let threads = sql_count(conn, "SELECT COUNT(*) FROM ai_threads", "无法统计 AI 线程数")?;
        let messages = sql_count(conn, "SELECT COUNT(*) FROM ai_messages", "无法统计 AI 消息数")?;
        let message_bytes = sql_count(
            conn,
            "SELECT COALESCE(SUM(
                LENGTH(CAST(id AS BLOB)) + LENGTH(CAST(thread_id AS BLOB)) +
                LENGTH(CAST(role AS BLOB)) + LENGTH(CAST(content_markdown AS BLOB)) +
                LENGTH(CAST(status AS BLOB)) +
                COALESCE(LENGTH(CAST(context_json AS BLOB)), 0) +
                COALESCE(LENGTH(CAST(token_usage_json AS BLOB)), 0) +
                COALESCE(LENGTH(CAST(error_json AS BLOB)), 0)
             ), 0) FROM ai_messages",
            "无法估算 AI 历史体积",
        )?;
        let thread_bytes = sql_count(
            conn,
            "SELECT COALESCE(SUM(
                LENGTH(CAST(id AS BLOB)) + LENGTH(CAST(paper_id AS BLOB)) +
                LENGTH(CAST(anchor_kind AS BLOB)) + LENGTH(CAST(anchor_json AS BLOB)) +
                COALESCE(LENGTH(CAST(provider_id AS BLOB)), 0) +
                COALESCE(LENGTH(CAST(model_id AS BLOB)), 0)
             ), 0) FROM ai_threads",
            "无法估算 AI 历史体积",
        )?;
        Ok((
            threads,
            messages,
            message_bytes.saturating_add(thread_bytes),
        ))
    })?;

    Ok(CacheDataUsage {
        text_cache_bytes,
        text_cache_files,
        thumbnail_cache_bytes,
        thumbnail_cache_files,
        extraction_cache_bytes: text_cache_bytes.saturating_add(thumbnail_cache_bytes),
        extraction_cache_files: text_cache_files.saturating_add(thumbnail_cache_files),
        translation_entry_count,
        translation_estimated_bytes,
        ai_thread_count,
        ai_message_count,
        ai_history_estimated_bytes,
        library_pdf_count,
        library_pdf_bytes,
        database_bytes,
    })
}
