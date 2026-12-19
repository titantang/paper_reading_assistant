//! Persistent cache for the webview-extracted Text Block model and page
//! thumbnails.
//!
//! PDF.js extraction lives in the webview (the one deliberate exception to the
//! Rust trust boundary), but all file I/O stays in Rust: the webview sends the
//! paper id and the extracted model/thumbnail bytes, and Rust resolves the
//! paper's `file_sha256` to write:
//!
//! - `<appCacheDir>/text/<sha256>.json`
//! - `<appCacheDir>/thumbs/<sha256>.png`
//!
//! Both writes use the hidden-temp-file + atomic-rename helper so a failed or
//! interrupted write never leaves a half-written cache entry.

use crate::db::Database;
use crate::error::AppError;
use crate::ids::validate_paper_id;
use crate::platform::fs::write_atomic;
use crate::platform::paths::AppPaths;
use serde_json::Value;
use std::path::PathBuf;

/// Maximum accepted serialized Text Block model size (guards against runaway
/// IPC payloads and corrupt cache writes).
pub const MAX_TEXT_MODEL_BYTES: usize = 64 * 1024 * 1024;
/// Maximum accepted PNG thumbnail size.
pub const MAX_THUMBNAIL_BYTES: usize = 5 * 1024 * 1024;

const REQUIRED_BLOCK_KINDS: [&str; 13] = [
    "title",
    "abstract",
    "body",
    "section_heading",
    "caption",
    "footnote",
    "formula",
    "figure_table_internal",
    "code",
    "reference_entry",
    "header",
    "footer",
    "numeric_citation",
];

const PNG_MAGIC: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];

pub(crate) fn is_sha256_hex(raw: &str) -> bool {
    raw.len() == 64 && raw.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Resolve the Paper's current PDF SHA-256 from `paper_files`.
pub(crate) fn lookup_sha256(db: &Database, paper_id: &str) -> Result<String, AppError> {
    validate_paper_id(paper_id)?;
    let sha = db.with_conn(|conn| {
        use rusqlite::OptionalExtension;
        conn.query_row(
            "SELECT sha256 FROM paper_files WHERE paper_id = ?1",
            [paper_id],
            |row| row.get::<_, String>(0),
        )
        .optional()
        .map_err(|e| AppError::from_sqlite("failed to look up paper file hash", &e))
    })?;
    let sha = sha.ok_or_else(|| AppError::not_found("找不到论文的 PDF 文件").with_field("paperId"))?;
    if !is_sha256_hex(&sha) {
        return Err(AppError::database("paper_files.sha256 不是有效的 SHA-256 十六进制值"));
    }
    Ok(sha)
}

/// `<appCacheDir>/text/<sha256>.json`
pub fn text_model_path(paths: &AppPaths, sha256: &str) -> PathBuf {
    paths.text_cache_dir().join(format!("{sha256}.json"))
}

/// `<appCacheDir>/thumbs/<sha256>.png`
pub fn thumbnail_path(paths: &AppPaths, sha256: &str) -> PathBuf {
    paths.thumbs_cache_dir().join(format!("{sha256}.png"))
}

fn validate_rect(value: &Value, field: &str) -> Result<(), AppError> {
    let array = value
        .as_array()
        .ok_or_else(|| AppError::validation(format!("{field} 必须是 4 个数字的数组")).with_field(field))?;
    if array.len() != 4 {
        return Err(AppError::validation(format!("{field} 必须是 4 个数字的数组")).with_field(field));
    }
    for component in array {
        let number = component
            .as_f64()
            .ok_or_else(|| AppError::validation(format!("{field} 必须只包含数字")).with_field(field))?;
        if !number.is_finite() {
            return Err(AppError::validation(format!("{field} 不能包含非有限数字")).with_field(field));
        }
    }
    Ok(())
}

pub(crate) fn validate_text_model(model: &Value) -> Result<(), AppError> {
    let object = model
        .as_object()
        .ok_or_else(|| AppError::validation("文本块模型必须是 JSON 对象").with_field("model"))?;

    if object.get("schemaVersion").and_then(Value::as_u64) != Some(1) {
        return Err(AppError::validation("文本块模型 schemaVersion 必须为 1")
            .with_field("schemaVersion"));
    }
    let pipeline_version = object
        .get("pipelineVersion")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            AppError::validation("文本块模型缺少 pipelineVersion").with_field("pipelineVersion")
        })?;
    if pipeline_version.len() > 128 {
        return Err(AppError::validation("pipelineVersion 过长").with_field("pipelineVersion"));
    }

    let pages = object
        .get("pages")
        .and_then(Value::as_array)
        .ok_or_else(|| AppError::validation("文本块模型 pages 必须是数组").with_field("pages"))?;
    if pages.len() > 10_000 {
        return Err(AppError::validation("文本块模型页数过多").with_field("pages"));
    }

    let scanned_pages = object
        .get("scannedPages")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            AppError::validation("文本块模型 scannedPages 必须是数组").with_field("scannedPages")
        })?;
    for page_index in scanned_pages {
        if !page_index.is_u64() {
            return Err(AppError::validation("scannedPages 必须只包含非负整数")
                .with_field("scannedPages"));
        }
    }

    for page in pages {
        let page = page
            .as_object()
            .ok_or_else(|| AppError::validation("pages 元素必须是对象").with_field("pages"))?;
        if page.get("pageIndex").and_then(Value::as_u64).is_none() {
            return Err(AppError::validation("page 缺少 pageIndex").with_field("pageIndex"));
        }
        let is_scanned = page
            .get("isScanned")
            .and_then(Value::as_bool)
            .ok_or_else(|| AppError::validation("page 缺少 isScanned").with_field("isScanned"))?;
        let blocks = page
            .get("blocks")
            .and_then(Value::as_array)
            .ok_or_else(|| AppError::validation("page.blocks 必须是数组").with_field("blocks"))?;
        if is_scanned && !blocks.is_empty() {
            return Err(AppError::validation("扫描页不应包含 Text Block").with_field("blocks"));
        }
        if blocks.len() > 50_000 {
            return Err(AppError::validation("page.blocks 数量过多").with_field("blocks"));
        }
        for block in blocks {
            let block = block
                .as_object()
                .ok_or_else(|| AppError::validation("block 必须是对象").with_field("blocks"))?;
            let id = block
                .get("id")
                .and_then(Value::as_str)
                .filter(|value| !value.is_empty())
                .ok_or_else(|| AppError::validation("block 缺少稳定 id").with_field("id"))?;
            if id.len() > 256 {
                return Err(AppError::validation("block.id 过长").with_field("id"));
            }
            let kind = block
                .get("kind")
                .and_then(Value::as_str)
                .filter(|value| REQUIRED_BLOCK_KINDS.contains(value))
                .ok_or_else(|| AppError::validation("block.kind 不受支持").with_field("kind"))?;
            let _ = kind;
            if !block
                .get("text")
                .map(Value::is_string)
                .unwrap_or(false)
            {
                return Err(AppError::validation("block.text 必须是字符串").with_field("text"));
            }
            let confidence = block
                .get("confidence")
                .and_then(Value::as_f64)
                .ok_or_else(|| {
                    AppError::validation("block.confidence 必须是数字").with_field("confidence")
                })?;
            if !confidence.is_finite() || !(0.0..=1.0).contains(&confidence) {
                return Err(AppError::validation("block.confidence 必须在 0 到 1 之间")
                    .with_field("confidence"));
            }
            let bbox = block
                .get("bbox")
                .ok_or_else(|| AppError::validation("block 缺少 bbox").with_field("bbox"))?;
            validate_rect(bbox, "bbox")?;
            if !block
                .get("translatable")
                .map(Value::is_boolean)
                .unwrap_or(false)
            {
                return Err(AppError::validation("block.translatable 必须是布尔值")
                    .with_field("translatable"));
            }
            match block.get("skipReason") {
                None | Some(Value::Null) => {}
                Some(Value::String(_)) => {}
                Some(_) => {
                    return Err(AppError::validation("block.skipReason 必须是字符串或 null")
                        .with_field("skipReason"))
                }
            }
        }
    }
    Ok(())
}

/// Load the cached Text Block model for a Paper, if present.
///
/// A missing cache file returns `Ok(None)`; a corrupt or invalid cache file
/// returns an error so the webview can fall back to re-extraction and overwrite
/// it. The cache file itself is never modified by a read.
pub fn load_text_model(
    db: &Database,
    paths: &AppPaths,
    paper_id: &str,
) -> Result<Option<Value>, AppError> {
    let sha = lookup_sha256(db, paper_id)?;
    let path = text_model_path(paths, &sha);
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => {
            return Err(AppError::from_io("无法读取文本块缓存", &err).with_field("paperId"));
        }
    };
    if bytes.len() > MAX_TEXT_MODEL_BYTES {
        return Err(AppError::internal("文本块缓存文件过大").with_field("paperId"));
    }
    let model: Value = serde_json::from_slice(&bytes)
        .map_err(|_| AppError::internal("文本块缓存文件已损坏").with_field("paperId"))?;
    validate_text_model(&model)
        .map_err(|_| AppError::internal("文本块缓存内容无效").with_field("paperId"))?;
    Ok(Some(model))
}

/// Validate and atomically persist the extracted Text Block model to
/// `<appCacheDir>/text/<sha256>.json`.
pub fn save_text_model(
    db: &Database,
    paths: &AppPaths,
    paper_id: &str,
    model: &Value,
) -> Result<(), AppError> {
    let sha = lookup_sha256(db, paper_id)?;
    validate_text_model(model)?;
    let bytes = serde_json::to_vec(model).map_err(|e| {
        AppError::validation(format!("文本块模型无法序列化: {e}")).with_field("model")
    })?;
    if bytes.len() > MAX_TEXT_MODEL_BYTES {
        return Err(AppError::validation("文本块模型过大").with_field("model"));
    }
    let page_count = model
        .get("pages")
        .and_then(Value::as_array)
        .map(|pages| pages.len() as i64)
        .unwrap_or(0);
    write_atomic(&text_model_path(paths, &sha), &bytes)
        .map_err(|err| err.with_field("paperId"))?;
    // Backfill page_count after the first successful extraction.
    db.with_conn(|conn| {
        conn.execute(
            "UPDATE paper_files SET page_count = ?1, updated_at = ?2 WHERE paper_id = ?3",
            rusqlite::params![page_count, crate::clock::now_utc_millis(), paper_id],
        )
        .map_err(|e| AppError::from_sqlite("failed to backfill paper page_count", &e))?;
        Ok(())
    })
}

/// Validate and atomically persist a PNG thumbnail to
/// `<appCacheDir>/thumbs/<sha256>.png`.
pub fn save_thumbnail(
    db: &Database,
    paths: &AppPaths,
    paper_id: &str,
    png_bytes: &[u8],
) -> Result<(), AppError> {
    validate_paper_id(paper_id)?;
    if png_bytes.is_empty() || png_bytes.len() > MAX_THUMBNAIL_BYTES {
        return Err(AppError::validation("缩略图大小无效").with_field("pngBytes"));
    }
    if !png_bytes.starts_with(&PNG_MAGIC) {
        return Err(AppError::validation("缩略图必须是 PNG 数据").with_field("pngBytes"));
    }
    let sha = lookup_sha256(db, paper_id)?;
    write_atomic(&thumbnail_path(paths, &sha), png_bytes).map_err(|err| err.with_field("paperId"))
}
