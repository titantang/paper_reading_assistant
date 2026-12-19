//! Backup export and restore (spec §3.10, §9.3, AC-DAT-06/07/08/09).
//!
//! Export writes a zip containing:
//! - `manifest.json` (format/app/schema versions, created_at, table counts,
//!   checksums for the DB snapshot and every PDF);
//! - a consistent `library.db` snapshot produced with `VACUUM INTO`;
//! - `library/pdfs/` copied from the app-managed Library.
//!
//! Restore validates the full archive into a private staging directory before
//! touching anything. Applying a restore closes the live SQLite connection,
//! swaps the Library and PDFs atomically with a rollback copy, reopens and
//! migrates the restored DB, and preserves the current Library on any failure.
//! The Obsidian vault and Keychain are never written to by backup/restore.

use crate::clock;
use crate::db::{self, Database};
use crate::error::{AppError, ErrorKind};
use crate::platform::paths::AppPaths;
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use time::macros::format_description;
use time::OffsetDateTime;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

pub const BACKUP_FORMAT_VERSION: u32 = 1;
pub const MANIFEST_FILE: &str = "manifest.json";
pub const DATABASE_FILE: &str = "library.db";
pub const PDFS_RELATIVE_DIR: &str = "library/pdfs";
pub const RESTORE_STAGING_DIR: &str = "restore-staging";

/// Every SQLite table included in manifest table counts.
pub const TRACKED_TABLES: [&str; 11] = [
    "papers",
    "paper_files",
    "reading_progress",
    "highlights",
    "highlight_notes",
    "ai_threads",
    "ai_messages",
    "ai_excerpts",
    "translation_entries",
    "paper_notes",
    "settings",
];

const MAX_MANIFEST_BYTES: u64 = 4 * 1024 * 1024;
const MAX_RESTORED_DB_BYTES: u64 = 4 * 1024 * 1024 * 1024;
const MAX_RESTORED_PDF_BYTES: u64 = 1024 * 1024 * 1024;
const HASH_BUFFER_BYTES: usize = 64 * 1024;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Progress event streamed to the Settings UI during backup export.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupProgress {
    pub stage: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total: Option<u64>,
}

/// Manifest stored at `manifest.json` inside a backup archive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupManifest {
    #[serde(alias = "format_version")]
    pub format_version: u32,
    #[serde(alias = "app_version")]
    pub app_version: String,
    #[serde(
        alias = "schema_version",
        alias = "user_version",
        alias = "userVersion"
    )]
    pub schema_version: usize,
    #[serde(alias = "created_at")]
    pub created_at: String,
    #[serde(rename = "counts", alias = "table_counts", alias = "tableCounts", alias = "tables")]
    pub table_counts: BTreeMap<String, u64>,
    #[serde(alias = "database")]
    pub database: BackupDatabaseEntry,
    pub pdfs: Vec<BackupPdfEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupDatabaseEntry {
    pub path: String,
    pub sha256: String,
    #[serde(alias = "byte_size")]
    pub byte_size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupPdfEntry {
    pub path: String,
    #[serde(alias = "paper_id")]
    pub paper_id: String,
    pub sha256: String,
    #[serde(alias = "byte_size")]
    pub byte_size: u64,
}

/// Explicit counts shown in the restore summary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupSummaryCounts {
    pub papers: u64,
    pub paper_files: u64,
    pub reading_progress: u64,
    pub highlights: u64,
    pub highlight_notes: u64,
    pub ai_threads: u64,
    pub ai_messages: u64,
    pub ai_excerpts: u64,
    pub translation_entries: u64,
    pub paper_notes: u64,
    pub settings: u64,
}

impl BackupSummaryCounts {
    fn from_manifest(manifest: &BackupManifest) -> Self {
        let get = |name: &str| manifest.table_counts.get(name).copied().unwrap_or(0);
        Self {
            papers: get("papers"),
            paper_files: get("paper_files"),
            reading_progress: get("reading_progress"),
            highlights: get("highlights"),
            highlight_notes: get("highlight_notes"),
            ai_threads: get("ai_threads"),
            ai_messages: get("ai_messages"),
            ai_excerpts: get("ai_excerpts"),
            translation_entries: get("translation_entries"),
            paper_notes: get("paper_notes"),
            settings: get("settings"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupExportResult {
    pub path: String,
    pub file_name: String,
    pub byte_size: u64,
    pub created_at: String,
    pub app_version: String,
    pub schema_version: usize,
    pub counts: BackupSummaryCounts,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupRestorePreview {
    pub staging_id: String,
    pub source_path: String,
    pub archive_bytes: u64,
    pub format_version: u32,
    pub app_version: String,
    pub schema_version: usize,
    pub created_at: String,
    pub counts: BackupSummaryCounts,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupRestoreResult {
    pub staging_id: String,
    pub app_version: String,
    pub schema_version: usize,
    pub created_at: String,
    pub restored_at: String,
    pub counts: BackupSummaryCounts,
    pub message: String,
}

/// Default native-save-dialog filename using local time:
/// `paper-reading-assistant-backup-YYYYMMDD-HHmmss.zip`.
pub fn default_backup_filename(now_local: OffsetDateTime) -> String {
    const FORMAT: &[time::format_description::FormatItem<'static>] =
        format_description!("[year][month][day]-[hour][minute][second]");
    let stamp = now_local
        .format(FORMAT)
        .unwrap_or_else(|_| "00000000-000000".to_string());
    format!("paper-reading-assistant-backup-{stamp}.zip")
}

pub fn current_default_backup_filename() -> String {
    let offset = crate::platform::obsidian::current_utc_offset();
    default_backup_filename(OffsetDateTime::now_utc().to_offset(offset))
}

fn sha256_file(path: &Path, context: &str) -> Result<String, AppError> {
    let mut file = File::open(path).map_err(|e| AppError::from_io(context, &e))?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; HASH_BUFFER_BYTES];
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|e| AppError::from_io(context, &e))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
    }
    Ok(out)
}

fn snapshot_write_error(err: &rusqlite::Error) -> AppError {
    let detail = match err {
        rusqlite::Error::SqliteFailure(code, _) => {
            format!("SQLite error code {}", code.code as i32)
        }
        _ => "snapshot write failed".to_string(),
    };
    AppError::new(
        ErrorKind::Io,
        format!("failed to create database snapshot: {detail}"),
    )
    .with_retryable(false)
    .with_action("check disk space and folder permissions, then retry")
}

fn zip_io_error(context: &str, err: impl std::fmt::Display) -> AppError {
    AppError::new(ErrorKind::Io, format!("{context}: {err}").as_str())
        .with_retryable(true)
        .with_action("retry")
}

fn temp_sibling_path(path: &Path, tag: &str) -> Result<PathBuf, AppError> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or_else(|| AppError::validation("备份路径缺少父目录"))?;
    let file_name = path
        .file_name()
        .ok_or_else(|| AppError::validation("备份路径缺少文件名"))?;
    let mut name = OsString::from(".");
    name.push(file_name);
    name.push(format!(
        ".{tag}-{}-{}",
        std::process::id(),
        TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    Ok(parent.join(name))
}

fn collect_table_counts(conn: &Connection) -> Result<BTreeMap<String, u64>, AppError> {
    let mut counts = BTreeMap::new();
    for table in TRACKED_TABLES {
        let count: i64 = conn
            .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| row.get(0))
            .map_err(|e| AppError::from_sqlite("failed to count table rows for backup", &e))?;
        if count < 0 {
            return Err(AppError::database("table count is negative"));
        }
        counts.insert(table.to_string(), count as u64);
    }
    Ok(counts)
}

struct PdfRow {
    paper_id: String,
    relative_path: String,
}

fn collect_pdf_rows(conn: &Connection) -> Result<Vec<PdfRow>, AppError> {
    let mut stmt = conn
        .prepare(
            "SELECT paper_id, relative_path
             FROM paper_files
             ORDER BY relative_path ASC, paper_id ASC",
        )
        .map_err(|e| AppError::from_sqlite("failed to prepare PDF list for backup", &e))?;
    let rows = stmt
        .query_map([], |row| {
            Ok(PdfRow {
                paper_id: row.get(0)?,
                relative_path: row.get(1)?,
            })
        })
        .map_err(|e| AppError::from_sqlite("failed to query PDF list for backup", &e))?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(|e| AppError::from_sqlite("failed to read PDF row for backup", &e))?);
    }
    Ok(out)
}

/// Validate a Library-relative PDF path (`library/pdfs/<single-file>.pdf`).
pub fn is_safe_pdf_relative_path(relative: &str) -> bool {
    let Some(file) = relative.strip_prefix("library/pdfs/") else {
        return false;
    };
    !(file.is_empty()
        || !file.ends_with(".pdf")
        || file.contains('/')
        || file.contains('\\')
        || file.contains('\0')
        || file == "."
        || file == ".."
        || file.starts_with('.'))
}

fn emit_progress(
    progress: &mut dyn FnMut(BackupProgress),
    stage: &str,
    message: &str,
    current: Option<u64>,
    total: Option<u64>,
) {
    progress(BackupProgress {
        stage: stage.to_string(),
        message: message.to_string(),
        current,
        total,
    });
}

/// Export a complete backup zip to `destination`.
pub fn export_backup(
    db: &Database,
    paths: &AppPaths,
    destination: &Path,
) -> Result<BackupExportResult, AppError> {
    export_backup_with_progress(db, paths, destination, &mut |_| {})
}

/// Export a complete backup zip to `destination`, emitting progress stages.
pub fn export_backup_with_progress(
    db: &Database,
    paths: &AppPaths,
    destination: &Path,
    progress: &mut dyn FnMut(BackupProgress),
) -> Result<BackupExportResult, AppError> {
    if destination.as_os_str().is_empty() {
        return Err(AppError::validation("备份保存路径不能为空").with_field("destinationPath"));
    }
    let file_name = destination
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .ok_or_else(|| AppError::validation("备份保存路径缺少文件名").with_field("destinationPath"))?
        .to_string();
    let parent = destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .ok_or_else(|| AppError::validation("备份保存路径缺少父目录").with_field("destinationPath"))?;
    paths.ensure_dirs()?;
    fs::create_dir_all(parent)
        .map_err(|e| AppError::from_io("无法创建备份目标目录", &e))?;

    let created_at = clock::now_utc_millis();
    let build_id = crate::ids::new_uuid_v7();
    let build_dir = paths
        .backups_dir()
        .join(format!(".backup-build-{build_id}"));
    fs::create_dir_all(&build_dir)
        .map_err(|e| AppError::from_io("无法创建备份临时目录", &e))?;

    let result = (|| -> Result<BackupExportResult, AppError> {
        emit_progress(progress, "preparing", "正在准备备份…", None, None);

        let snapshot_path = build_dir.join(DATABASE_FILE);
        #[cfg(debug_assertions)]
        crate::fault_injection::before_backup_snapshot(&snapshot_path)?;
        db.with_conn(|conn| {
            let escaped = snapshot_path.to_string_lossy().replace('\'', "''");
            conn.execute_batch(&format!("VACUUM INTO '{escaped}'"))
                .map_err(|e| snapshot_write_error(&e))
        })?;
        emit_progress(progress, "snapshotting", "已生成一致的数据库快照", None, None);

        let snapshot_conn = Connection::open_with_flags(
            &snapshot_path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(|e| AppError::from_sqlite("无法打开备份数据库快照", &e))?;
        let schema_version = db::read_user_version(&snapshot_conn)?;
        let table_counts = collect_table_counts(&snapshot_conn)?;
        let pdf_rows = collect_pdf_rows(&snapshot_conn)?;
        drop(snapshot_conn);

        let db_byte_size = fs::metadata(&snapshot_path)
            .map_err(|e| AppError::from_io("无法读取备份数据库快照大小", &e))?
            .len();
        let db_sha256 = sha256_file(&snapshot_path, "无法计算备份数据库快照 SHA-256")?;

        let mut pdf_entries = Vec::with_capacity(pdf_rows.len());
        let total_pdfs = pdf_rows.len() as u64;
        for (index, row) in pdf_rows.into_iter().enumerate() {
            if !is_safe_pdf_relative_path(&row.relative_path) {
                return Err(AppError::database(
                    "文库 PDF 相对路径无效，无法创建备份",
                ));
            }
            let source_pdf = paths.data_dir.join(&row.relative_path);
            let meta = fs::metadata(&source_pdf).map_err(|_| {
                AppError::new(
                    ErrorKind::NotFound,
                    format!("找不到文库 PDF 文件，无法创建备份：{}", row.relative_path),
                )
                .with_retryable(false)
                .with_action("check library files and retry")
            })?;
            if !meta.is_file() {
                return Err(AppError::not_found(format!(
                    "文库 PDF 路径不是文件：{}",
                    row.relative_path
                )));
            }
            let actual_size = meta.len();
            let actual_sha = sha256_file(&source_pdf, "无法计算文库 PDF 的 SHA-256")?;
            pdf_entries.push(BackupPdfEntry {
                path: row.relative_path,
                paper_id: row.paper_id,
                sha256: actual_sha,
                byte_size: actual_size,
            });
            emit_progress(
                progress,
                "hashing",
                &format!("正在校验文库 PDF（{}/{total_pdfs}）", index + 1),
                Some(index as u64 + 1),
                Some(total_pdfs),
            );
        }
        pdf_entries.sort_by(|a, b| a.path.cmp(&b.path));

        let manifest = BackupManifest {
            format_version: BACKUP_FORMAT_VERSION,
            app_version: env!("CARGO_PKG_VERSION").to_string(),
            schema_version,
            created_at: created_at.clone(),
            table_counts: table_counts.clone(),
            database: BackupDatabaseEntry {
                path: DATABASE_FILE.to_string(),
                sha256: db_sha256,
                byte_size: db_byte_size,
            },
            pdfs: pdf_entries,
        };
        let manifest_bytes = serde_json::to_vec_pretty(&manifest)
            .map_err(|_| AppError::internal("无法序列化备份清单"))?;
        #[cfg(debug_assertions)]
        let manifest_bytes = if crate::fault_injection::take_corrupt_backup_manifest() {
            b"{corrupted manifest".to_vec()
        } else {
            manifest_bytes
        };

        let temp_zip = temp_sibling_path(destination, "backup")?;
        let _ = fs::remove_file(&temp_zip);

        let write_result = (|| -> Result<(), AppError> {
            #[cfg(debug_assertions)]
            crate::fault_injection::before_backup_write(&temp_zip)?;
            let file = OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(&temp_zip)
                .map_err(|e| AppError::from_io("无法创建备份临时文件", &e))?;
            let options = SimpleFileOptions::default()
                .compression_method(CompressionMethod::Deflated);
            let mut writer = ZipWriter::new(file);
            writer
                .start_file(MANIFEST_FILE, options)
                .map_err(|e| zip_io_error("无法写入备份清单", e))?;
            writer
                .write_all(&manifest_bytes)
                .map_err(|e| zip_io_error("无法写入备份清单", e))?;
            writer
                .start_file(DATABASE_FILE, options)
                .map_err(|e| zip_io_error("无法写入数据库快照", e))?;
            copy_into_zip(&snapshot_path, &mut writer)?;
            for (index, pdf) in manifest.pdfs.iter().enumerate() {
                emit_progress(
                    progress,
                    "archiving",
                    &format!("正在打包文库 PDF（{}/{}）", index + 1, manifest.pdfs.len()),
                    Some(index as u64 + 1),
                    Some(manifest.pdfs.len() as u64),
                );
                writer
                    .start_file(pdf.path.as_str(), options)
                    .map_err(|e| zip_io_error("无法写入文库 PDF", e))?;
                copy_into_zip(&paths.data_dir.join(&pdf.path), &mut writer)?;
            }
            let file = writer
                .finish()
                .map_err(|e| zip_io_error("无法完成备份压缩包", e))?;
            file.sync_all()
                .map_err(|e| AppError::from_io("无法刷新备份压缩包", &e))?;
            drop(file);
            fs::rename(&temp_zip, destination)
                .map_err(|e| AppError::from_io("无法原子定稿备份文件", &e))?;
            Ok(())
        })();

        if let Err(err) = write_result {
            let _ = fs::remove_file(&temp_zip);
            return Err(err);
        }
        emit_progress(progress, "finalizing", "备份已保存", None, None);
        let byte_size = fs::metadata(destination)
            .map_err(|e| AppError::from_io("无法读取备份文件大小", &e))?
            .len();
        Ok(BackupExportResult {
            path: destination.to_string_lossy().into_owned(),
            file_name,
            byte_size,
            created_at,
            app_version: env!("CARGO_PKG_VERSION").to_string(),
            schema_version,
            counts: BackupSummaryCounts::from_manifest(&manifest),
            message: "备份已导出".to_string(),
        })
    })();

    let _ = fs::remove_dir_all(&build_dir);
    result
}

fn copy_into_zip<W: Write + io::Seek>(
    source: &Path,
    writer: &mut ZipWriter<W>,
) -> Result<(), AppError> {
    let mut source_file =
        File::open(source).map_err(|e| AppError::from_io("无法读取要备份的文件", &e))?;
    let mut buffer = [0u8; HASH_BUFFER_BYTES];
    loop {
        let read = source_file
            .read(&mut buffer)
            .map_err(|e| AppError::from_io("无法读取要备份的文件", &e))?;
        if read == 0 {
            break;
        }
        writer
            .write_all(&buffer[..read])
            .map_err(|e| zip_io_error("无法写入备份压缩包", e))?;
    }
    Ok(())
}

fn backup_invalid(message: impl Into<String>) -> AppError {
    AppError::backup_invalid(message).with_action("choose a valid backup exported by Paper Reading Assistant")
}

fn read_limited<R: Read>(reader: &mut R, limit: u64) -> Result<Vec<u8>, io::Error> {
    let mut out = Vec::new();
    reader.take(limit + 1).read_to_end(&mut out)?;
    if out.len() as u64 > limit {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "archive entry exceeds allowed size",
        ));
    }
    Ok(out)
}

fn validate_manifest_basics(manifest: &BackupManifest) -> Result<(), AppError> {
    if manifest.format_version != BACKUP_FORMAT_VERSION {
        if manifest.format_version > BACKUP_FORMAT_VERSION {
            return Err(backup_invalid(format!(
                "备份格式版本 {} 高于当前应用支持的版本 {}，请升级应用后再恢复",
                manifest.format_version, BACKUP_FORMAT_VERSION
            )));
        }
        return Err(backup_invalid(format!(
            "不支持的备份格式版本 {}",
            manifest.format_version
        )));
    }
    if manifest.app_version.trim().is_empty() {
        return Err(backup_invalid("备份清单缺少应用版本信息"));
    }
    if manifest.created_at.trim().is_empty() {
        return Err(backup_invalid("备份清单缺少创建时间"));
    }
    if manifest.schema_version == 0 {
        return Err(backup_invalid("备份数据库 schema 版本无效"));
    }
    if manifest.schema_version > db::CURRENT_SCHEMA_VERSION {
        return Err(backup_invalid(format!(
            "备份的数据库 schema 版本 {} 高于当前应用支持的版本 {}，无法恢复；请升级应用后再试",
            manifest.schema_version,
            db::CURRENT_SCHEMA_VERSION
        )));
    }
    if manifest.database.path != DATABASE_FILE {
        return Err(backup_invalid("备份清单中的数据库路径无效"));
    }
    if !is_sha256_hex(&manifest.database.sha256) {
        return Err(backup_invalid("备份清单中的数据库 SHA-256 无效"));
    }
    if manifest.database.byte_size == 0 {
        return Err(backup_invalid("备份清单中的数据库快照为空"));
    }
    let mut seen_paths = BTreeSet::new();
    for pdf in &manifest.pdfs {
        if !is_safe_pdf_relative_path(&pdf.path) {
            return Err(backup_invalid(format!(
                "备份清单包含不安全的 PDF 路径：{}",
                pdf.path
            )));
        }
        if !seen_paths.insert(pdf.path.clone()) {
            return Err(backup_invalid(format!(
                "备份清单包含重复的 PDF 路径：{}",
                pdf.path
            )));
        }
        if pdf.paper_id.trim().is_empty() {
            return Err(backup_invalid("备份清单中的 PDF 缺少 paper_id"));
        }
        if !is_sha256_hex(&pdf.sha256) {
            return Err(backup_invalid(format!(
                "备份清单中的 PDF SHA-256 无效：{}",
                pdf.path
            )));
        }
    }
    for table in TRACKED_TABLES {
        if !manifest.table_counts.contains_key(table) {
            return Err(backup_invalid(format!("备份清单缺少表计数：{table}")));
        }
    }
    if let Some(extra) = manifest
        .table_counts
        .keys()
        .find(|table| !TRACKED_TABLES.contains(&table.as_str()))
    {
        return Err(backup_invalid(format!(
            "备份清单包含未知表计数：{extra}"
        )));
    }
    Ok(())
}

fn is_sha256_hex(value: &str) -> bool {
    value.len() == 64 && value.chars().all(|ch| ch.is_ascii_hexdigit())
}

fn map_restore_sqlite(error: rusqlite::Error) -> AppError {
    let _ = error;
    backup_invalid("备份数据库无法读取、已损坏或缺少必要的表").with_action(
        "choose a valid backup exported by Paper Reading Assistant",
    )
}

fn validate_staged_restore(staging_dir: &Path) -> Result<BackupManifest, AppError> {
    #[cfg(debug_assertions)]
    crate::fault_injection::before_restore_validate(staging_dir);

    let manifest_path = staging_dir.join(MANIFEST_FILE);
    let manifest_bytes = fs::read(&manifest_path)
        .map_err(|_| backup_invalid("暂存的备份清单缺失，请重新选择备份文件"))?;
    if manifest_bytes.len() as u64 > MAX_MANIFEST_BYTES {
        return Err(backup_invalid("备份清单文件过大"));
    }
    let manifest: BackupManifest = serde_json::from_slice(&manifest_bytes)
        .map_err(|_| backup_invalid("备份清单 manifest.json 损坏或无法解析"))?;
    validate_manifest_basics(&manifest)?;

    let db_path = staging_dir.join(DATABASE_FILE);
    let db_meta = fs::metadata(&db_path)
        .map_err(|_| backup_invalid("备份中缺少 database 快照文件"))?;
    if !db_meta.is_file() {
        return Err(backup_invalid("备份中的数据库快照不是文件"));
    }
    if db_meta.len() != manifest.database.byte_size {
        return Err(backup_invalid(format!(
            "数据库快照大小与清单不一致（清单 {}，实际 {}）",
            manifest.database.byte_size,
            db_meta.len()
        )));
    }
    if db_meta.len() > MAX_RESTORED_DB_BYTES {
        return Err(backup_invalid("备份中的数据库快照过大"));
    }
    let actual_db_sha = sha256_file(&db_path, "无法计算暂存数据库 SHA-256")?;
    if !actual_db_sha.eq_ignore_ascii_case(&manifest.database.sha256) {
        return Err(backup_invalid("数据库快照 SHA-256 校验失败，备份可能已损坏或被篡改"));
    }

    // Validate each manifest PDF against staged bytes before opening SQLite.
    for pdf in &manifest.pdfs {
        let pdf_path = staging_dir.join(&pdf.path);
        let meta = fs::metadata(&pdf_path)
            .map_err(|_| backup_invalid(format!("备份中缺少 PDF 文件：{}", pdf.path)))?;
        if !meta.is_file() {
            return Err(backup_invalid(format!("备份中的 PDF 不是文件：{}", pdf.path)));
        }
        if meta.len() != pdf.byte_size {
            return Err(backup_invalid(format!(
                "PDF 大小与清单不一致：{}（清单 {}，实际 {}）",
                pdf.path,
                pdf.byte_size,
                meta.len()
            )));
        }
        let actual_sha = sha256_file(&pdf_path, "无法计算暂存 PDF SHA-256")?;
        if !actual_sha.eq_ignore_ascii_case(&pdf.sha256) {
            return Err(backup_invalid(format!(
                "PDF SHA-256 校验失败：{}，备份可能已损坏或被篡改",
                pdf.path
            )));
        }
    }

    let conn = Connection::open_with_flags(
        &db_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|_| backup_invalid("备份数据库无法打开或已损坏"))?;

    let mut integrity_stmt = conn
        .prepare("PRAGMA integrity_check")
        .map_err(map_restore_sqlite)?;
    let integrity_rows: Vec<String> = integrity_stmt
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(map_restore_sqlite)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(map_restore_sqlite)?;
    if integrity_rows.len() != 1 || !integrity_rows[0].eq_ignore_ascii_case("ok") {
        return Err(backup_invalid("备份数据库完整性检查失败（PRAGMA integrity_check）"));
    }
    drop(integrity_stmt);

    let mut fk_stmt = conn
        .prepare("PRAGMA foreign_key_check")
        .map_err(map_restore_sqlite)?;
    let fk_violations = fk_stmt
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(map_restore_sqlite)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(map_restore_sqlite)?;
    if !fk_violations.is_empty() {
        return Err(backup_invalid("备份数据库外键一致性检查失败"));
    }
    drop(fk_stmt);

    let db_version =
        db::read_user_version(&conn).map_err(|_| backup_invalid("无法读取备份数据库 schema 版本"))?;
    if db_version > db::CURRENT_SCHEMA_VERSION {
        return Err(backup_invalid(format!(
            "备份的数据库 schema 版本 {db_version} 高于当前应用支持的版本 {}，无法恢复；请升级应用后再试",
            db::CURRENT_SCHEMA_VERSION
        )));
    }
    if db_version != manifest.schema_version {
        return Err(backup_invalid(format!(
            "备份数据库 schema 版本与清单不一致（清单 {}，数据库 {db_version}）",
            manifest.schema_version
        )));
    }

    let actual_counts = collect_table_counts(&conn)
        .map_err(|_| backup_invalid("备份数据库缺少必要的表或无法统计表计数"))?;
    for table in TRACKED_TABLES {
        let expected = manifest.table_counts[table];
        let actual = actual_counts[table];
        if expected != actual {
            return Err(backup_invalid(format!(
                "备份表计数不一致：{table}（清单 {expected}，数据库 {actual}）"
            )));
        }
    }

    // Cross-check DB paper_files rows with manifest PDFs and staged PDFs.
    let mut stmt = conn
        .prepare("SELECT paper_id, relative_path, sha256 FROM paper_files")
        .map_err(|_| backup_invalid("备份数据库缺少 paper_files 表"))?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })
        .map_err(map_restore_sqlite)?;
    let mut db_pdfs = BTreeMap::new();
    for row in rows {
        let (paper_id, relative_path, sha256) = row.map_err(map_restore_sqlite)?;
        if !is_safe_pdf_relative_path(&relative_path) {
            return Err(backup_invalid(format!(
                "备份数据库包含不安全的 PDF 路径：{relative_path}"
            )));
        }
        if !is_sha256_hex(&sha256) {
            return Err(backup_invalid(format!(
                "备份数据库中 PDF SHA-256 无效：{relative_path}"
            )));
        }
        if db_pdfs
            .insert(relative_path.clone(), (paper_id, sha256))
            .is_some()
        {
            return Err(backup_invalid(format!(
                "备份数据库包含重复的 PDF 路径：{relative_path}"
            )));
        }
    }
    if db_pdfs.len() != manifest.pdfs.len() {
        return Err(backup_invalid(format!(
            "备份 PDF 数量与数据库不一致（清单 {}，数据库 {}）",
            manifest.pdfs.len(),
            db_pdfs.len()
        )));
    }
    for pdf in &manifest.pdfs {
        let Some((paper_id, db_sha256)) = db_pdfs.get(&pdf.path) else {
            return Err(backup_invalid(format!(
                "备份清单中的 PDF 未在数据库 paper_files 中引用：{}",
                pdf.path
            )));
        };
        if paper_id != &pdf.paper_id {
            return Err(backup_invalid(format!(
                "备份清单中的 PDF paper_id 与数据库不一致：{}",
                pdf.path
            )));
        }
        if !db_sha256.eq_ignore_ascii_case(&pdf.sha256) {
            return Err(backup_invalid(format!(
                "备份清单中的 PDF SHA-256 与数据库 paper_files 不一致：{}",
                pdf.path
            )));
        }
    }

    Ok(manifest)
}

fn validate_archive_entries(archive: &mut ZipArchive<File>) -> Result<(), AppError> {
    let mut seen = BTreeSet::new();
    for index in 0..archive.len() {
        let entry = archive
            .by_index_raw(index)
            .map_err(|_| backup_invalid("备份压缩包已损坏，无法读取目录"))?;
        let name = entry.name().to_string();
        if name.is_empty() || name.starts_with('/') || name.contains('\\') || name.contains('\0') {
            return Err(backup_invalid(format!("备份包包含不安全的文件路径：{name}")));
        }
        if name.ends_with('/') {
            if name != "library/" && name != "library/pdfs/" {
                return Err(backup_invalid(format!(
                    "备份包包含意外的目录条目：{name}"
                )));
            }
            continue;
        }
        let allowed = name == MANIFEST_FILE
            || name == DATABASE_FILE
            || is_safe_pdf_relative_path(&name);
        if !allowed {
            return Err(backup_invalid(format!(
                "备份包包含不支持的文件条目：{name}"
            )));
        }
        if !seen.insert(name.clone()) {
            return Err(backup_invalid(format!("备份包包含重复条目：{name}")));
        }
    }
    Ok(())
}

fn extract_archive(
    archive: &mut ZipArchive<File>,
    staging_dir: &Path,
) -> Result<Vec<u8>, AppError> {
    #[cfg(debug_assertions)]
    crate::fault_injection::before_restore_extract(staging_dir)?;

    let mut manifest_bytes = None;
    let mut extracted_pdfs = BTreeSet::new();
    let mut extracted_db = false;
    fs::create_dir_all(staging_dir.join(PDFS_RELATIVE_DIR))
        .map_err(|e| AppError::from_io("无法创建恢复暂存目录", &e))?;

    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|_| backup_invalid("备份压缩包已损坏，无法读取文件"))?;
        let name = entry.name().to_string();
        if name.ends_with('/') {
            continue;
        }
        if name == MANIFEST_FILE {
            if entry.size() > MAX_MANIFEST_BYTES {
                return Err(backup_invalid("备份清单文件过大"));
            }
            let bytes = read_limited(&mut entry, MAX_MANIFEST_BYTES)
                .map_err(|_| backup_invalid("无法读取备份清单"))?;
            let target = staging_dir.join(MANIFEST_FILE);
            fs::write(&target, &bytes)
                .map_err(|e| AppError::from_io("无法写入暂存备份清单", &e))?;
            manifest_bytes = Some(bytes);
        } else if name == DATABASE_FILE {
            if entry.size() > MAX_RESTORED_DB_BYTES {
                return Err(backup_invalid("备份中的数据库快照过大"));
            }
            let bytes = read_limited(&mut entry, MAX_RESTORED_DB_BYTES)
                .map_err(|_| backup_invalid("无法读取备份数据库快照"))?;
            let target = staging_dir.join(DATABASE_FILE);
            fs::write(&target, &bytes)
                .map_err(|e| AppError::from_io("无法写入暂存数据库快照", &e))?;
            extracted_db = true;
        } else if is_safe_pdf_relative_path(&name) {
            if entry.size() > MAX_RESTORED_PDF_BYTES {
                return Err(backup_invalid(format!("备份中的 PDF 过大：{name}")));
            }
            let target = staging_dir.join(&name);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)
                    .map_err(|e| AppError::from_io("无法创建暂存 PDF 目录", &e))?;
            }
            let file = OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(&target)
                .map_err(|e| AppError::from_io("无法创建暂存 PDF 文件", &e))?;
            let mut writer = io::BufWriter::new(file);
            let copied = io::copy(&mut (&mut entry).take(MAX_RESTORED_PDF_BYTES + 1), &mut writer)
                .map_err(|e| AppError::from_io("无法写入暂存 PDF 文件", &e))?;
            if copied > MAX_RESTORED_PDF_BYTES {
                return Err(backup_invalid(format!("备份中的 PDF 过大：{name}")));
            }
            writer
                .flush()
                .map_err(|e| AppError::from_io("无法刷新暂存 PDF 文件", &e))?;
            extracted_pdfs.insert(name);
        } else {
            return Err(backup_invalid(format!(
                "备份包包含不支持的文件条目：{name}"
            )));
        }
    }

    if !extracted_db {
        return Err(backup_invalid("备份中缺少 database 快照文件"));
    }
    let manifest_bytes = manifest_bytes.ok_or_else(|| backup_invalid("备份缺少 manifest.json"))?;
    let manifest: BackupManifest = serde_json::from_slice(&manifest_bytes)
        .map_err(|_| backup_invalid("备份清单 manifest.json 损坏或无法解析"))?;
    validate_manifest_basics(&manifest)?;
    let manifest_paths: BTreeSet<String> = manifest.pdfs.iter().map(|p| p.path.clone()).collect();
    if manifest_paths != extracted_pdfs {
        return Err(backup_invalid("备份包中的 PDF 文件与清单不一致"));
    }
    Ok(manifest_bytes)
}

fn staging_directory(paths: &AppPaths, staging_id: &str) -> Result<PathBuf, AppError> {
    if !crate::ids::is_uuid_v7(staging_id) {
        return Err(AppError::validation("恢复暂存标识无效").with_field("stagingId"));
    }
    Ok(paths.data_dir.join(RESTORE_STAGING_DIR).join(staging_id))
}

/// Validate and stage a backup zip without modifying the current Library.
pub fn prepare_restore(paths: &AppPaths, zip_path: &Path) -> Result<BackupRestorePreview, AppError> {
    if zip_path.as_os_str().is_empty() {
        return Err(AppError::validation("备份文件路径不能为空").with_field("zipPath"));
    }
    let archive_bytes = fs::metadata(zip_path)
        .map_err(|_| backup_invalid("找不到所选备份文件，或无法访问"))?
        .len();
    if archive_bytes == 0 {
        return Err(backup_invalid("所选备份文件为空"));
    }
    let file = File::open(zip_path).map_err(|e| {
        if e.kind() == io::ErrorKind::NotFound {
            backup_invalid("找不到所选备份文件")
        } else if e.kind() == io::ErrorKind::PermissionDenied {
            AppError::permission("没有权限读取所选备份文件")
                .with_retryable(false)
                .with_action("check file permissions")
        } else {
            AppError::from_io("无法读取所选备份文件", &e)
        }
    })?;
    let mut archive = ZipArchive::new(file)
        .map_err(|_| backup_invalid("所选文件不是有效的备份压缩包（zip 损坏或格式不支持）"))?;
    validate_archive_entries(&mut archive)?;

    let staging_id = crate::ids::new_uuid_v7();
    let staging_root = paths.data_dir.join(RESTORE_STAGING_DIR);
    fs::create_dir_all(&staging_root)
        .map_err(|e| AppError::from_io("无法创建恢复暂存目录", &e))?;
    let staging_dir = staging_root.join(&staging_id);
    fs::create_dir_all(&staging_dir)
        .map_err(|e| AppError::from_io("无法创建恢复暂存目录", &e))?;

    let result = (|| -> Result<BackupRestorePreview, AppError> {
        extract_archive(&mut archive, &staging_dir)?;
        let manifest = validate_staged_restore(&staging_dir)?;
        let created_at = manifest.created_at.clone();
        let app_version = manifest.app_version.clone();
        let schema_version = manifest.schema_version;
        let format_version = manifest.format_version;
        let counts = BackupSummaryCounts::from_manifest(&manifest);
        Ok(BackupRestorePreview {
            staging_id: staging_id.clone(),
            source_path: zip_path.to_string_lossy().into_owned(),
            archive_bytes,
            format_version,
            app_version,
            schema_version,
            created_at,
            counts,
        })
    })();

    match result {
        Ok(preview) => {
            crate::logging::log_event(
                log::Level::Info,
                "backup_restore_prepared",
                &[
                    ("schema_version", &preview.schema_version.to_string()),
                    ("paper_count", &preview.counts.papers.to_string()),
                ],
            );
            Ok(preview)
        }
        Err(err) => {
            let _ = fs::remove_dir_all(&staging_dir);
            Err(err)
        }
    }
}

/// Remove a staged restore (user cancel or superseded selection).
pub fn cancel_restore(paths: &AppPaths, staging_id: &str) -> Result<(), AppError> {
    let staging_dir = staging_directory(paths, staging_id)?;
    if staging_dir.exists() {
        fs::remove_dir_all(&staging_dir)
            .map_err(|e| AppError::from_io("无法清理恢复暂存目录", &e))?;
    }
    let rollback_dir = paths
        .data_dir
        .join(RESTORE_STAGING_DIR)
        .join(format!("{staging_id}.rollback"));
    if rollback_dir.exists() {
        let _ = fs::remove_dir_all(&rollback_dir);
    }
    Ok(())
}

#[derive(Debug, Default)]
struct RestoreSwapState {
    old_db_moved: bool,
    old_sidecars: Vec<String>,
    old_pdfs_moved: bool,
    new_db_installed: bool,
    new_pdfs_installed: bool,
}

fn db_sidecar_path(db_path: &Path, suffix: &str) -> PathBuf {
    let mut name = OsString::from(db_path.as_os_str());
    name.push(suffix);
    PathBuf::from(name)
}

/// Apply a previously validated/staged restore atomically.
///
/// Requires `confirmed = true`; closing the DB connection, swapping the DB +
/// PDFs with a rollback copy, reopening and migrating are handled as one unit.
/// Any failure leaves the current Library untouched/reopened.
pub fn apply_restore(
    db: &Database,
    paths: &AppPaths,
    staging_id: &str,
    confirmed: bool,
) -> Result<BackupRestoreResult, AppError> {
    let staging_dir = staging_directory(paths, staging_id)?;
    if !confirmed {
        return Err(AppError::validation(
            "需要勾选确认「我了解将替换当前本地文库与设置」后才能恢复",
        )
        .with_field("confirmed"));
    }
    if !staging_dir.is_dir() {
        return Err(AppError::not_found(
            "恢复暂存已失效，请重新选择备份文件",
        )
        .with_field("stagingId"));
    }
    let manifest = validate_staged_restore(&staging_dir)?;
    paths.ensure_dirs()?;

    let rollback_dir = paths
        .data_dir
        .join(RESTORE_STAGING_DIR)
        .join(format!("{staging_id}.rollback"));
    if rollback_dir.exists() {
        fs::remove_dir_all(&rollback_dir)
            .map_err(|e| AppError::from_io("无法清理旧的恢复回滚目录", &e))?;
    }
    fs::create_dir_all(&rollback_dir)
        .map_err(|e| AppError::from_io("无法创建恢复回滚目录", &e))?;

    let live_db = paths.db_path();
    let live_library_dir = paths.data_dir.join("library");
    let live_pdfs = paths.pdfs_dir();
    let rollback_db = rollback_dir.join(DATABASE_FILE);
    let rollback_pdfs = rollback_dir.join("pdfs");
    let staged_db = staging_dir.join(DATABASE_FILE);
    let staged_pdfs = staging_dir.join(PDFS_RELATIVE_DIR);

    let state = std::cell::RefCell::new(RestoreSwapState::default());

    let swap = || -> Result<(), AppError> {
        // Move current DB + WAL/SHM sidecars into the rollback directory.
        if live_db.exists() {
            fs::rename(&live_db, &rollback_db)
                .map_err(|e| AppError::from_io("无法暂存当前数据库以进行恢复", &e))?;
            state.borrow_mut().old_db_moved = true;
        }
        for suffix in ["-wal", "-shm"] {
            let live_sidecar = db_sidecar_path(&live_db, suffix);
            if live_sidecar.exists() {
                let rollback_sidecar = rollback_dir.join(format!("library.db{suffix}"));
                fs::rename(&live_sidecar, &rollback_sidecar)
                    .map_err(|e| AppError::from_io("无法暂存当前数据库日志以进行恢复", &e))?;
                state.borrow_mut().old_sidecars.push(suffix.to_string());
            }
        }
        // Move current PDFs directory into rollback.
        if live_pdfs.exists() {
            fs::rename(&live_pdfs, &rollback_pdfs)
                .map_err(|e| AppError::from_io("无法暂存当前文库 PDF 以进行恢复", &e))?;
            state.borrow_mut().old_pdfs_moved = true;
        }

        #[cfg(debug_assertions)]
        crate::fault_injection::before_restore_commit()?;

        fs::create_dir_all(&live_library_dir)
            .map_err(|e| AppError::from_io("无法准备文库目录以进行恢复", &e))?;
        fs::rename(&staged_db, &live_db)
            .map_err(|e| AppError::from_io("无法换入恢复的数据库", &e))?;
        state.borrow_mut().new_db_installed = true;
        fs::rename(&staged_pdfs, &live_pdfs)
            .map_err(|e| AppError::from_io("无法换入恢复的文库 PDF", &e))?;
        state.borrow_mut().new_pdfs_installed = true;
        Ok(())
    };

    let rollback = || -> Result<(), AppError> {
        let state = state.borrow();
        // Move the replacement files back to staging so the staged restore can
        // be retried, then restore the original Library files.
        if state.new_pdfs_installed && live_pdfs.exists() {
            fs::create_dir_all(staging_dir.join("library"))
                .map_err(|e| AppError::from_io("无法还原恢复暂存目录", &e))?;
            let staged_parent = staging_dir.join(PDFS_RELATIVE_DIR);
            if staged_parent.exists() {
                let _ = fs::remove_dir_all(&staged_parent);
            }
            fs::rename(&live_pdfs, &staged_parent)
                .map_err(|e| AppError::from_io("无法回滚文库 PDF", &e))?;
        }
        if state.old_pdfs_moved && rollback_pdfs.exists() {
            fs::rename(&rollback_pdfs, &live_pdfs)
                .map_err(|e| AppError::from_io("无法恢复原文库 PDF", &e))?;
        }
        if state.new_db_installed {
            for suffix in ["-wal", "-shm"] {
                let sidecar = db_sidecar_path(&live_db, suffix);
                if sidecar.exists() {
                    let _ = fs::remove_file(sidecar);
                }
            }
            if live_db.exists() {
                fs::rename(&live_db, &staged_db)
                    .map_err(|e| AppError::from_io("无法回滚恢复数据库", &e))?;
            }
        }
        if state.old_db_moved && rollback_db.exists() {
            fs::rename(&rollback_db, &live_db)
                .map_err(|e| AppError::from_io("无法恢复原数据库", &e))?;
        }
        for suffix in &state.old_sidecars {
            let rollback_sidecar = rollback_dir.join(format!("library.db{suffix}"));
            if rollback_sidecar.exists() {
                let live_sidecar = db_sidecar_path(&live_db, suffix);
                fs::rename(&rollback_sidecar, &live_sidecar)
                    .map_err(|e| AppError::from_io("无法恢复原数据库日志", &e))?;
            }
        }
        Ok(())
    };

    let replace_result = db.replace_storage(&live_db, &paths.backups_dir(), swap, rollback);
    let _ = fs::remove_dir_all(&rollback_dir);

    let () = replace_result?;
    let _ = fs::remove_dir_all(&staging_dir);
    // Remove the staging container if it is now empty.
    let _ = fs::remove_dir(paths.data_dir.join(RESTORE_STAGING_DIR));

    let restored_at = clock::now_utc_millis();
    let counts = BackupSummaryCounts::from_manifest(&manifest);
    crate::logging::log_event(
        log::Level::Info,
        "backup_restored",
        &[
            ("schema_version", &manifest.schema_version.to_string()),
            ("paper_count", &counts.papers.to_string()),
        ],
    );
    Ok(BackupRestoreResult {
        staging_id: staging_id.to_string(),
        app_version: manifest.app_version,
        schema_version: manifest.schema_version,
        created_at: manifest.created_at,
        restored_at,
        counts,
        message: "已从备份恢复本地文库与设置".to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::datetime;

    #[test]
    fn default_backup_filename_uses_local_compact_timestamp() {
        let name = default_backup_filename(datetime!(2026-12-19 08:05:09 UTC));
        assert_eq!(name, "paper-reading-assistant-backup-20261219-080509.zip");
    }
}
