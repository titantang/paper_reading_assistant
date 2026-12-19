//! Replace-PDF staging/commit and hard-delete Paper workflows (spec §2.9,
//! §3.1, §3.5, §5.3, AC-LIB-06/07).
//!
//! Replacement is a two-phase flow because PDF.js in the webview is the sole
//! Text Block extractor: Rust validates and stages the new file, the webview
//! extracts the new Text Block model, and Rust atomically swaps the PDF,
//! updates `paper_files`, removes old cache/translation rows, caches the new
//! model, and re-anchors Highlights by their stored page/quote/offset
//! selectors. Any failure leaves the original PDF, annotations, cache, and
//! database untouched.
//!
//! Deletion hard-deletes only app-owned rows/files (SQLite cascades, library
//! PDF, extraction/thumbnail cache, `paper_notes` sync state). It never deletes
//! or modifies the Paper Note in the Obsidian vault, cancels in-flight jobs for
//! the Paper, and does not enter the annotation undo stack.

use super::import::{inspect_pdf, sha256_file};
use super::{find_paper_by_id, find_paper_by_sha256, PaperSummary};
use crate::annotations::AnnotationHistory;
use crate::db::Database;
use crate::error::AppError;
use crate::jobs::JobRegistry;
use crate::obsidian::sync::ObsidianService;
use crate::platform::fs::{copy_atomic, write_atomic};
use crate::platform::paths::AppPaths;
use crate::reader::resolve_stored_pdf_path_allow_missing;
use crate::text_cache;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

const QUOTE_CONTEXT_CHARS: usize = 32;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplacementDraft {
    pub token: String,
    pub paper_id: String,
    pub sha256: String,
    pub byte_size: u64,
    pub page_count: u32,
    pub original_filename: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StageReplacementRequest {
    pub paper_id: String,
    pub source_path: String,
    #[serde(default)]
    pub expected_sha256: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitReplacementRequest {
    pub paper_id: String,
    pub token: String,
    pub text_model: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplacementOutcome {
    pub paper: PaperSummary,
    pub reanchored_highlights: u64,
    pub orphaned_highlights: u64,
    pub deleted_translation_entries: u64,
    pub cancelled_jobs: u64,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeletePaperOutcome {
    pub paper_id: String,
    pub cancelled_jobs: u64,
    pub cancelled_job_ids: Vec<String>,
    pub deleted_translation_entries: u64,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReplacementStagingMeta {
    token: String,
    paper_id: String,
    sha256: String,
    byte_size: u64,
    page_count: u32,
    original_filename: String,
}

struct PaperFileRow {
    sha256: String,
    relative_path: String,
}

fn validate_paper_id(paper_id: &str) -> Result<(), AppError> {
    if !crate::ids::is_uuid_v7(paper_id) {
        return Err(AppError::validation("paper id 必须是 UUIDv7").with_field("paperId"));
    }
    Ok(())
}

fn validate_token(token: &str) -> Result<(), AppError> {
    if !crate::ids::is_uuid_v7(token) {
        return Err(AppError::validation("替换任务 token 必须是 UUIDv7").with_field("token"));
    }
    Ok(())
}

fn load_paper_file(conn: &Connection, paper_id: &str) -> Result<PaperFileRow, AppError> {
    let row = conn
        .query_row(
            "SELECT sha256, relative_path FROM paper_files WHERE paper_id = ?1",
            [paper_id],
            |row| {
                Ok(PaperFileRow {
                    sha256: row.get(0)?,
                    relative_path: row.get(1)?,
                })
            },
        )
        .map_err(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => {
                AppError::not_found("找不到论文的 PDF 文件").with_field("paperId")
            }
            other => AppError::from_sqlite("failed to load paper file", &other),
        })?;
    if !text_cache::is_sha256_hex(&row.sha256) {
        return Err(AppError::database("paper_files.sha256 不是有效的 SHA-256 十六进制值"));
    }
    Ok(row)
}

fn staged_pdf_path(paths: &AppPaths, token: &str) -> PathBuf {
    paths.replacements_dir().join(format!("{token}.pdf"))
}

fn staged_meta_path(paths: &AppPaths, token: &str) -> PathBuf {
    paths.replacements_dir().join(format!("{token}.json"))
}

fn read_staging_meta(paths: &AppPaths, token: &str) -> Result<ReplacementStagingMeta, AppError> {
    validate_token(token)?;
    let path = staged_meta_path(paths, token);
    let raw = match fs::read_to_string(&path) {
        Ok(raw) => raw,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Err(AppError::not_found("找不到待提交的 PDF 替换任务").with_field("token"));
        }
        Err(err) => return Err(AppError::from_io("无法读取 PDF 替换任务", &err)),
    };
    let meta: ReplacementStagingMeta = serde_json::from_str(&raw)
        .map_err(|_| AppError::internal("PDF 替换任务状态已损坏").with_field("token"))?;
    if meta.token != token {
        return Err(AppError::internal("PDF 替换任务状态与 token 不匹配"));
    }
    Ok(meta)
}

/// Validate a candidate replacement PDF, check that its hash does not belong
/// to another Paper, and stage an atomic app-owned copy for extraction.
pub fn stage_replacement(
    db: &Database,
    paths: &AppPaths,
    request: &StageReplacementRequest,
) -> Result<ReplacementDraft, AppError> {
    validate_paper_id(&request.paper_id)?;
    db.with_conn(|conn| {
        if find_paper_by_id(conn, &request.paper_id)?.is_none() {
            return Err(AppError::not_found("找不到要替换 PDF 的论文").with_field("paperId"));
        }
        // Ensure paper_files exists before staging.
        load_paper_file(conn, &request.paper_id)?;
        Ok(())
    })?;

    let source = Path::new(&request.source_path);
    let inspected = inspect_pdf(source)?;
    if let Some(expected) = request.expected_sha256.as_deref() {
        if !expected.eq_ignore_ascii_case(&inspected.sha256) {
            return Err(
                AppError::validation("PDF 文件在替换过程中发生了变化，请重新选择文件")
                    .with_field("sourcePath"),
            );
        }
    }
    if let Some(existing) =
        db.with_conn(|conn| find_paper_by_sha256(conn, &inspected.sha256))?
    {
        if existing.id != request.paper_id {
            return Err(
                AppError::conflict("该 PDF 已属于文库中的另一篇论文，无法用于替换")
                    .with_field("sourcePath"),
            );
        }
    }

    let token = crate::ids::new_uuid_v7();
    let staging_dir = paths.replacements_dir();
    fs::create_dir_all(&staging_dir).map_err(|err| {
        AppError::from_io("无法创建 PDF 替换暂存目录", &err).with_field("sourcePath")
    })?;
    let staged_pdf = staged_pdf_path(paths, &token);
    let meta_path = staged_meta_path(paths, &token);

    let result = (|| -> Result<(), AppError> {
        let copied = copy_atomic(source, &staged_pdf)?;
        if copied != inspected.byte_size {
            return Err(
                AppError::validation("PDF 文件在替换过程中发生了变化，请重新选择文件")
                    .with_field("sourcePath"),
            );
        }
        let copied_sha = sha256_file(&staged_pdf)?;
        if !copied_sha.eq_ignore_ascii_case(&inspected.sha256) {
            return Err(
                AppError::validation("PDF 文件在替换过程中发生了变化，请重新选择文件")
                    .with_field("sourcePath"),
            );
        }
        let meta = ReplacementStagingMeta {
            token: token.clone(),
            paper_id: request.paper_id.clone(),
            sha256: inspected.sha256.clone(),
            byte_size: inspected.byte_size,
            page_count: inspected.page_count,
            original_filename: inspected.original_filename.clone(),
        };
        let bytes = serde_json::to_vec(&meta)
            .map_err(|_| AppError::internal("无法序列化 PDF 替换任务"))?;
        write_atomic(&meta_path, &bytes)?;
        Ok(())
    })();

    if let Err(err) = result {
        let _ = fs::remove_file(&staged_pdf);
        let _ = fs::remove_file(&meta_path);
        return Err(err);
    }

    Ok(ReplacementDraft {
        token,
        paper_id: request.paper_id.clone(),
        sha256: inspected.sha256,
        byte_size: inspected.byte_size,
        page_count: inspected.page_count,
        original_filename: inspected.original_filename,
    })
}

/// Read the staged replacement PDF bytes for WebView PDF.js extraction. The
/// token is an unguessable UUIDv7 issued by [`stage_replacement`].
pub fn read_staged_pdf(paths: &AppPaths, token: &str) -> Result<Vec<u8>, AppError> {
    read_staging_meta(paths, token)?;
    let path = staged_pdf_path(paths, token);
    match fs::read(&path) {
        Ok(bytes) => Ok(bytes),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            Err(AppError::not_found("找不到待替换的 PDF 文件").with_field("token"))
        }
        Err(err) => Err(AppError::from_io("无法读取待替换的 PDF 文件", &err)),
    }
}

/// Cancel a staged replacement and remove its temporary files. Never touches
/// the active Paper's PDF or database rows.
pub fn cancel_replacement(paths: &AppPaths, token: &str) -> Result<bool, AppError> {
    validate_token(token)?;
    let staged_pdf = staged_pdf_path(paths, token);
    let meta_path = staged_meta_path(paths, token);
    let existed = staged_pdf.exists() || meta_path.exists();
    for path in [staged_pdf, meta_path] {
        match fs::remove_file(&path) {
            Ok(()) => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Err(AppError::from_io("无法清理 PDF 替换暂存文件", &err)),
        }
    }
    Ok(existed)
}

struct RenamedFile {
    original: PathBuf,
    quarantined: PathBuf,
}

fn quarantine_files(files: Vec<PathBuf>, token: &str) -> Result<Vec<RenamedFile>, AppError> {
    let mut moved: Vec<RenamedFile> = Vec::new();
    for original in files {
        if !original.exists() {
            continue;
        }
        let parent = original.parent().ok_or_else(|| {
            AppError::internal("无法解析待清理缓存文件的父目录")
        })?;
        let name = original
            .file_name()
            .ok_or_else(|| AppError::internal("无法解析待清理缓存文件名"))?;
        let mut hidden = std::ffi::OsString::from(".");
        hidden.push(name);
        hidden.push(format!(".replace-old-{token}"));
        let quarantined = parent.join(hidden);
        if let Err(err) = fs::rename(&original, &quarantined) {
            for prev in moved.iter().rev() {
                let _ = fs::rename(&prev.quarantined, &prev.original);
            }
            return Err(AppError::from_io("无法暂存旧缓存文件以完成替换", &err));
        }
        moved.push(RenamedFile {
            original,
            quarantined,
        });
    }
    Ok(moved)
}

fn restore_quarantined(files: &[RenamedFile]) {
    for file in files.iter().rev() {
        let _ = fs::rename(&file.quarantined, &file.original);
    }
}

fn remove_quarantined(files: &[RenamedFile]) {
    for file in files {
        if let Err(err) = fs::remove_file(&file.quarantined) {
            if err.kind() != std::io::ErrorKind::NotFound {
                crate::logging::log_event(
                    log::Level::Warn,
                    "replacement_old_cache_cleanup_failed",
                    &[("error_kind", "io")],
                );
            }
        }
    }
}

fn collect_cache_files_for_sha(paths: &AppPaths, sha: &str) -> Result<Vec<PathBuf>, AppError> {
    let mut files = Vec::new();
    let text_path = text_cache::text_model_path(paths, sha);
    if text_path.is_file() {
        files.push(text_path);
    }
    let prefix = format!("{sha}.");
    match fs::read_dir(paths.thumbs_cache_dir()) {
        Ok(entries) => {
            for entry in entries {
                let entry = entry.map_err(|err| {
                    AppError::from_io("无法读取缩略图缓存目录", &err)
                })?;
                let path = entry.path();
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.starts_with(&prefix) && path.is_file() {
                    files.push(path);
                }
            }
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(err) => return Err(AppError::from_io("无法读取缩略图缓存目录", &err)),
    }
    files.sort();
    files.dedup();
    Ok(files)
}

#[derive(Debug, Clone)]
struct HighlightAnchorRow {
    id: String,
    page_index: i64,
    text_start: i64,
    text_end: i64,
    quote_exact: String,
    quote_prefix: Option<String>,
    quote_suffix: Option<String>,
}

fn load_highlight_rows(
    conn: &Connection,
    paper_id: &str,
) -> Result<Vec<HighlightAnchorRow>, AppError> {
    let mut stmt = conn
        .prepare(
            "SELECT id, page_index, text_start, text_end, quote_exact,
                    quote_prefix, quote_suffix
             FROM highlights
             WHERE paper_id = ?1
             ORDER BY id ASC",
        )
        .map_err(|e| AppError::from_sqlite("failed to prepare highlight re-anchor query", &e))?;
    let rows = stmt
        .query_map([paper_id], |row| {
            Ok(HighlightAnchorRow {
                id: row.get(0)?,
                page_index: row.get(1)?,
                text_start: row.get(2)?,
                text_end: row.get(3)?,
                quote_exact: row.get(4)?,
                quote_prefix: row.get(5)?,
                quote_suffix: row.get(6)?,
            })
        })
        .map_err(|e| AppError::from_sqlite("failed to query highlights for re-anchor", &e))?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(|e| AppError::from_sqlite("failed to read highlight row", &e))?);
    }
    Ok(out)
}

#[derive(Debug, Clone)]
struct ModelBlock {
    text: String,
    bbox: [f64; 4],
}

#[derive(Debug, Clone)]
struct ModelPage {
    page_index: i64,
    blocks: Vec<ModelBlock>,
}

fn parse_model_pages(model: &Value) -> Result<Vec<ModelPage>, AppError> {
    let pages = model
        .get("pages")
        .and_then(Value::as_array)
        .ok_or_else(|| AppError::validation("文本块模型 pages 必须是数组").with_field("textModel"))?;
    let mut out = Vec::with_capacity(pages.len());
    for page in pages {
        let page_index = page
            .get("pageIndex")
            .and_then(Value::as_i64)
            .ok_or_else(|| AppError::validation("page 缺少 pageIndex").with_field("textModel"))?;
        let mut blocks = Vec::new();
        if let Some(raw_blocks) = page.get("blocks").and_then(Value::as_array) {
            for block in raw_blocks {
                let text = block
                    .get("text")
                    .and_then(Value::as_str)
                    .ok_or_else(|| {
                        AppError::validation("block.text 必须是字符串").with_field("textModel")
                    })?
                    .to_string();
                let bbox_arr = block
                    .get("bbox")
                    .and_then(Value::as_array)
                    .ok_or_else(|| {
                        AppError::validation("block 缺少 bbox").with_field("textModel")
                    })?;
                if bbox_arr.len() != 4 {
                    return Err(
                        AppError::validation("block.bbox 必须是 4 个数字的数组")
                            .with_field("textModel"),
                    );
                }
                let mut bbox = [0.0f64; 4];
                for (index, value) in bbox_arr.iter().enumerate() {
                    bbox[index] = value.as_f64().ok_or_else(|| {
                        AppError::validation("block.bbox 必须只包含数字")
                            .with_field("textModel")
                    })?;
                }
                blocks.push(ModelBlock { text, bbox });
            }
        }
        out.push(ModelPage { page_index, blocks });
    }
    Ok(out)
}

#[derive(Debug, Clone)]
struct BlockSpan {
    start: usize,
    end: usize,
    bbox: [f64; 4],
}

struct PageLayout {
    text: String,
    spans: Vec<BlockSpan>,
}

fn utf16_len(value: &str) -> usize {
    value.encode_utf16().count()
}

fn build_page_layout(blocks: &[ModelBlock]) -> PageLayout {
    let mut text = String::new();
    let mut spans = Vec::new();
    let mut position = 0usize;
    for block in blocks {
        if block.text.is_empty() {
            continue;
        }
        if !text.is_empty() {
            text.push('\n');
            position += 1;
        }
        let start = position;
        text.push_str(&block.text);
        position += utf16_len(&block.text);
        spans.push(BlockSpan {
            start,
            end: position,
            bbox: block.bbox,
        });
    }
    PageLayout { text, spans }
}

fn utf16_slice(units: &[u16], start: usize, end: usize) -> String {
    let len = units.len();
    let safe_start = start.min(len);
    let safe_end = end.min(len).max(safe_start);
    String::from_utf16_lossy(&units[safe_start..safe_end])
}

fn score_candidate(
    units: &[u16],
    start: usize,
    end: usize,
    stored_start: i64,
    prefix: Option<&str>,
    suffix: Option<&str>,
) -> i64 {
    let mut score = 0i64;
    if stored_start >= 0 && start as i64 == stored_start {
        score += 1000;
    }
    if let Some(prefix) = prefix.filter(|value| !value.is_empty()) {
        let before = utf16_slice(units, 0, start);
        if before.ends_with(prefix) {
            score += 200;
        }
    }
    if let Some(suffix) = suffix.filter(|value| !value.is_empty()) {
        let after = utf16_slice(units, end, units.len());
        if after.starts_with(suffix) {
            score += 200;
        }
    }
    score
}

struct NormalizedChar {
    orig_start: usize,
    orig_end: usize,
}

fn normalize_with_map(text: &str) -> (String, Vec<NormalizedChar>) {
    let mut output = String::new();
    let mut map: Vec<NormalizedChar> = Vec::new();
    let mut position = 0usize;
    let mut previous_space = true;
    for ch in text.chars() {
        let start = position;
        let end = start + ch.len_utf16();
        position = end;
        if ch.is_whitespace() {
            if !previous_space && !output.is_empty() {
                output.push(' ');
                map.push(NormalizedChar {
                    orig_start: start,
                    orig_end: end,
                });
                previous_space = true;
            } else if previous_space {
                if let Some(last) = map.last_mut() {
                    last.orig_end = end;
                }
            }
        } else {
            output.push(ch);
            map.push(NormalizedChar {
                orig_start: start,
                orig_end: end,
            });
            previous_space = false;
        }
    }
    if output.ends_with(' ') {
        output.pop();
        map.pop();
    }
    (output, map)
}

fn normalize_quote(quote: &str) -> String {
    quote.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn find_best_selector_match(
    page_text: &str,
    quote: &str,
    stored_start: i64,
    prefix: Option<&str>,
    suffix: Option<&str>,
) -> Option<(usize, usize)> {
    if quote.is_empty() || page_text.is_empty() {
        return None;
    }
    let units: Vec<u16> = page_text.encode_utf16().collect();
    let quote_utf16 = utf16_len(quote);
    let mut best: Option<(i64, usize, usize)> = None;
    let consider = |best: &mut Option<(i64, usize, usize)>, start: usize, end: usize| {
        let score = score_candidate(&units, start, end, stored_start, prefix, suffix);
        match *best {
            Some((best_score, best_start, _))
                if score < best_score || (score == best_score && start >= best_start) => {}
            _ => *best = Some((score, start, end)),
        }
    };

    for (byte_index, _) in page_text.match_indices(quote) {
        let start = utf16_len(&page_text[..byte_index]);
        consider(&mut best, start, start + quote_utf16);
    }
    if best.is_some() {
        return best.map(|(_, start, end)| (start, end));
    }

    let (normalized_text, map) = normalize_with_map(page_text);
    let normalized_quote = normalize_quote(quote);
    if normalized_quote.is_empty() {
        return None;
    }
    let match_chars = normalized_quote.chars().count();
    for (byte_index, _) in normalized_text.match_indices(&normalized_quote) {
        let char_index = normalized_text[..byte_index].chars().count();
        if char_index + match_chars > map.len() || match_chars == 0 {
            continue;
        }
        let start = map[char_index].orig_start;
        let end = map[char_index + match_chars - 1].orig_end;
        consider(&mut best, start, end);
    }
    best.map(|(_, start, end)| (start, end))
}

#[derive(Debug, Clone)]
struct ValidTarget {
    page_index: i64,
    text_start: i64,
    text_end: i64,
    quote_exact: String,
    quote_prefix: Option<String>,
    quote_suffix: Option<String>,
    rects_json: String,
}

#[derive(Debug, Clone)]
enum ReanchorPlan {
    Valid(ValidTarget),
    Orphaned,
}

#[derive(Debug, Clone)]
struct HighlightPlan {
    row: HighlightAnchorRow,
    plan: ReanchorPlan,
}

fn build_highlight_plans(
    pages: &[ModelPage],
    highlights: &[HighlightAnchorRow],
) -> Result<Vec<HighlightPlan>, AppError> {
    let mut layouts: HashMap<i64, PageLayout> = HashMap::new();
    for page in pages {
        layouts.insert(page.page_index, build_page_layout(&page.blocks));
    }
    let mut plans = Vec::with_capacity(highlights.len());
    for row in highlights {
        let candidate = (|| -> Option<ValidTarget> {
            let layout = layouts.get(&row.page_index)?;
            let (start, end) = find_best_selector_match(
                &layout.text,
                &row.quote_exact,
                row.text_start,
                row.quote_prefix.as_deref(),
                row.quote_suffix.as_deref(),
            )?;
            if end <= start {
                return None;
            }
            let mut rects: Vec<[f64; 4]> = Vec::new();
            for span in &layout.spans {
                if span.start < end && span.end > start && !rects.contains(&span.bbox) {
                    rects.push(span.bbox);
                }
            }
            if rects.is_empty() {
                return None;
            }
            let units: Vec<u16> = layout.text.encode_utf16().collect();
            let quote_exact = utf16_slice(&units, start, end);
            if quote_exact.is_empty() {
                return None;
            }
            let prefix_start = start.saturating_sub(QUOTE_CONTEXT_CHARS);
            let prefix = utf16_slice(&units, prefix_start, start);
            let suffix = utf16_slice(&units, end, end.saturating_add(QUOTE_CONTEXT_CHARS));
            let rects_json = serde_json::to_string(&rects).ok()?;
            Some(ValidTarget {
                page_index: row.page_index,
                text_start: start as i64,
                text_end: end as i64,
                quote_exact,
                quote_prefix: if prefix.is_empty() { None } else { Some(prefix) },
                quote_suffix: if suffix.is_empty() { None } else { Some(suffix) },
                rects_json,
            })
        })();
        plans.push(HighlightPlan {
            row: row.clone(),
            plan: candidate
                .map(ReanchorPlan::Valid)
                .unwrap_or(ReanchorPlan::Orphaned),
        });
    }
    resolve_plan_collisions(&mut plans);
    Ok(plans)
}

fn plan_range(plan: &HighlightPlan) -> (i64, i64, i64) {
    match &plan.plan {
        ReanchorPlan::Valid(target) => {
            (target.page_index, target.text_start, target.text_end)
        }
        ReanchorPlan::Orphaned => (
            plan.row.page_index,
            plan.row.text_start,
            plan.row.text_end,
        ),
    }
}

fn resolve_plan_collisions(plans: &mut [HighlightPlan]) {
    loop {
        let mut seen: HashMap<(i64, i64, i64), usize> = HashMap::new();
        let mut changed = false;
        for index in 0..plans.len() {
            let range = plan_range(&plans[index]);
            if let Some(&previous) = seen.get(&range) {
                let previous_valid = matches!(plans[previous].plan, ReanchorPlan::Valid(_));
                let current_valid = matches!(plans[index].plan, ReanchorPlan::Valid(_));
                if previous_valid && !current_valid {
                    plans[previous].plan = ReanchorPlan::Orphaned;
                    changed = true;
                    break;
                }
                if current_valid {
                    plans[index].plan = ReanchorPlan::Orphaned;
                    changed = true;
                    break;
                }
            } else {
                seen.insert(range, index);
            }
        }
        if !changed {
            break;
        }
    }
}

fn apply_reanchor_plans(
    conn: &Connection,
    paper_id: &str,
    plans: &[HighlightPlan],
    now: &str,
) -> Result<(u64, u64), AppError> {
    // Move every highlight to a unique temporary range first so swaps or
    // offset shifts can never trip the (paper_id, page_index, start, end)
    // unique index mid-update.
    for (index, plan) in plans.iter().enumerate() {
        let temp_start = -((index as i64) + 1);
        conn.execute(
            "UPDATE highlights SET page_index = -1, text_start = ?1, text_end = 0
             WHERE id = ?2 AND paper_id = ?3",
            params![temp_start, plan.row.id, paper_id],
        )
        .map_err(|e| AppError::from_sqlite("failed to prepare highlight re-anchor", &e))?;
    }

    let mut reanchored = 0u64;
    let mut orphaned = 0u64;
    for plan in plans {
        match &plan.plan {
            ReanchorPlan::Valid(target) => {
                conn.execute(
                    "UPDATE highlights
                     SET page_index = ?1, text_start = ?2, text_end = ?3,
                         quote_exact = ?4, quote_prefix = ?5, quote_suffix = ?6,
                         rects_json = ?7, anchor_status = 'valid', updated_at = ?8
                     WHERE id = ?9 AND paper_id = ?10",
                    params![
                        target.page_index,
                        target.text_start,
                        target.text_end,
                        target.quote_exact,
                        target.quote_prefix,
                        target.quote_suffix,
                        target.rects_json,
                        now,
                        plan.row.id,
                        paper_id,
                    ],
                )
                .map_err(|e| AppError::from_sqlite("failed to re-anchor highlight", &e))?;
                reanchored += 1;
            }
            ReanchorPlan::Orphaned => {
                conn.execute(
                    "UPDATE highlights
                     SET page_index = ?1, text_start = ?2, text_end = ?3,
                         anchor_status = 'orphaned', updated_at = ?4
                     WHERE id = ?5 AND paper_id = ?6",
                    params![
                        plan.row.page_index,
                        plan.row.text_start,
                        plan.row.text_end,
                        now,
                        plan.row.id,
                        paper_id,
                    ],
                )
                .map_err(|e| AppError::from_sqlite("failed to mark highlight orphaned", &e))?;
                orphaned += 1;
            }
        }
    }
    Ok((reanchored, orphaned))
}

fn cleanup_staging_files(paths: &AppPaths, token: &str) {
    let _ = fs::remove_file(staged_pdf_path(paths, token));
    let _ = fs::remove_file(staged_meta_path(paths, token));
}

/// Atomically commit a staged replacement using the Text Block model extracted
/// from the new PDF by the webview. Any validation, filesystem, or database
/// failure rolls back to the original PDF, annotations, cache, and rows.
pub fn commit_replacement(
    db: &Database,
    paths: &AppPaths,
    jobs: Option<&JobRegistry>,
    history: Option<&AnnotationHistory>,
    request: &CommitReplacementRequest,
) -> Result<ReplacementOutcome, AppError> {
    validate_paper_id(&request.paper_id)?;
    validate_token(&request.token)?;
    let meta = read_staging_meta(paths, &request.token)?;
    if meta.paper_id != request.paper_id {
        return Err(
            AppError::validation("PDF 替换任务与目标论文不匹配").with_field("token")
        );
    }
    let result = commit_replacement_inner(db, paths, jobs, history, request, &meta);
    cleanup_staging_files(paths, &request.token);
    result
}

fn commit_replacement_inner(
    db: &Database,
    paths: &AppPaths,
    jobs: Option<&JobRegistry>,
    history: Option<&AnnotationHistory>,
    request: &CommitReplacementRequest,
    meta: &ReplacementStagingMeta,
) -> Result<ReplacementOutcome, AppError> {
    text_cache::validate_text_model(&request.text_model)?;
    let model_bytes = serde_json::to_vec(&request.text_model)
        .map_err(|_| AppError::validation("文本块模型无法序列化").with_field("textModel"))?;
    if model_bytes.len() > text_cache::MAX_TEXT_MODEL_BYTES {
        return Err(AppError::validation("文本块模型过大").with_field("textModel"));
    }

    db.with_conn(|conn| {
        if find_paper_by_id(conn, &request.paper_id)?.is_none() {
            return Err(AppError::not_found("找不到要替换 PDF 的论文").with_field("paperId"));
        }
        if let Some(existing) = find_paper_by_sha256(conn, &meta.sha256)? {
            if existing.id != request.paper_id {
                return Err(
                    AppError::conflict("该 PDF 已属于文库中的另一篇论文，无法用于替换")
                        .with_field("sourcePath"),
                );
            }
        }
        Ok(())
    })?;

    let file_row = db.with_conn(|conn| load_paper_file(conn, &request.paper_id))?;

    let staged_pdf = staged_pdf_path(paths, &request.token);
    let staged_meta = match fs::metadata(&staged_pdf) {
        Ok(meta) => meta,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return Err(AppError::not_found("找不到待替换的 PDF 文件").with_field("token"));
        }
        Err(err) => return Err(AppError::from_io("无法读取待替换的 PDF 文件", &err)),
    };
    if staged_meta.len() != meta.byte_size {
        return Err(AppError::validation("待替换的 PDF 文件大小与暂存记录不一致").with_field("token"));
    }
    let staged_sha = sha256_file(&staged_pdf)?;
    if !staged_sha.eq_ignore_ascii_case(&meta.sha256) {
        return Err(AppError::validation("待替换的 PDF 文件哈希与暂存记录不一致").with_field("token"));
    }

    let pages = parse_model_pages(&request.text_model)?;
    let highlights = db.with_conn(|conn| load_highlight_rows(conn, &request.paper_id))?;
    let plans = build_highlight_plans(&pages, &highlights)?;

    let old_target = resolve_stored_pdf_path_allow_missing(paths, &file_row.relative_path)?;
    let backup_parent = old_target
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| paths.pdfs_dir());
    let backup_path = backup_parent.join(format!(
        ".{}.pdf.replace-backup-{}",
        request.paper_id, request.token
    ));
    let mut backup: Option<PathBuf> = None;
    if old_target.exists() {
        if let Err(err) = fs::rename(&old_target, &backup_path) {
            return Err(AppError::from_io("无法备份原 PDF 文件", &err));
        }
        backup = Some(backup_path);
    }

    let copied = match copy_atomic(&staged_pdf, &old_target) {
        Ok(bytes) => bytes,
        Err(err) => {
            if let Some(backup_path) = &backup {
                let _ = fs::rename(backup_path, &old_target);
            }
            return Err(err);
        }
    };
    if copied != meta.byte_size {
        let _ = fs::remove_file(&old_target);
        if let Some(backup_path) = &backup {
            let _ = fs::rename(backup_path, &old_target);
        }
        return Err(AppError::validation("待替换的 PDF 文件在写入过程中发生了变化").with_field("token"));
    }
    match sha256_file(&old_target) {
        Ok(copied_sha) if copied_sha.eq_ignore_ascii_case(&meta.sha256) => {}
        Ok(_) => {
            let _ = fs::remove_file(&old_target);
            if let Some(backup_path) = &backup {
                let _ = fs::rename(backup_path, &old_target);
            }
            return Err(AppError::validation("写入的 PDF 哈希与暂存记录不一致").with_field("token"));
        }
        Err(err) => {
            let _ = fs::remove_file(&old_target);
            if let Some(backup_path) = &backup {
                let _ = fs::rename(backup_path, &old_target);
            }
            return Err(err);
        }
    }

    let mut cache_files = collect_cache_files_for_sha(paths, &file_row.sha256)?;
    let new_cache_path = text_cache::text_model_path(paths, &meta.sha256);
    if new_cache_path.exists() && !cache_files.contains(&new_cache_path) {
        cache_files.push(new_cache_path.clone());
    }
    let quarantined = match quarantine_files(cache_files, &request.token) {
        Ok(files) => files,
        Err(err) => {
            let _ = fs::remove_file(&old_target);
            if let Some(backup_path) = &backup {
                let _ = fs::rename(backup_path, &old_target);
            }
            return Err(err);
        }
    };

    if let Err(err) = write_atomic(&new_cache_path, &model_bytes) {
        restore_quarantined(&quarantined);
        let _ = fs::remove_file(&old_target);
        if let Some(backup_path) = &backup {
            let _ = fs::rename(backup_path, &old_target);
        }
        return Err(err);
    }

    let cancelled_jobs = jobs
        .map(|jobs| jobs.cancel_for_paper(&request.paper_id).len() as u64)
        .unwrap_or(0);

    let tx_result: Result<(u64, u64, u64), AppError> = db.with_conn(|conn| {
        let tx = conn
            .transaction()
            .map_err(|e| AppError::from_sqlite("failed to start PDF replacement transaction", &e))?;
        let now = crate::clock::now_utc_millis();
        let updated = tx
            .execute(
                "UPDATE paper_files
                 SET sha256 = ?1, original_filename = ?2, byte_size = ?3,
                     page_count = NULL, updated_at = ?4
                 WHERE paper_id = ?5",
                params![
                    meta.sha256,
                    meta.original_filename,
                    meta.byte_size as i64,
                    now,
                    request.paper_id,
                ],
            )
            .map_err(|e| AppError::from_sqlite("failed to update paper file for replacement", &e))?;
        if updated != 1 {
            return Err(
                AppError::not_found("找不到要替换 PDF 的论文文件").with_field("paperId")
            );
        }
        let deleted_translations = tx
            .execute(
                "DELETE FROM translation_entries WHERE file_sha256 = ?1",
                [&file_row.sha256],
            )
            .map_err(|e| AppError::from_sqlite("failed to clear old translation entries", &e))?;
        let (reanchored, orphaned) =
            apply_reanchor_plans(&tx, &request.paper_id, &plans, &now)?;
        tx.commit()
            .map_err(|e| AppError::from_sqlite("failed to commit PDF replacement", &e))?;
        Ok((
            reanchored,
            orphaned,
            deleted_translations as u64,
        ))
    });

    let (reanchored_highlights, orphaned_highlights, deleted_translation_entries) =
        match tx_result {
            Ok(counts) => counts,
            Err(err) => {
                let _ = fs::remove_file(&new_cache_path);
                restore_quarantined(&quarantined);
                let _ = fs::remove_file(&old_target);
                if let Some(backup_path) = &backup {
                    let _ = fs::rename(backup_path, &old_target);
                }
                return Err(err);
            }
        };

    if let Some(history) = history {
        history.clear_paper(&request.paper_id);
    }
    remove_quarantined(&quarantined);
    if let Some(backup_path) = &backup {
        if let Err(err) = fs::remove_file(backup_path) {
            if err.kind() != std::io::ErrorKind::NotFound {
                crate::logging::log_event(
                    log::Level::Warn,
                    "replacement_backup_cleanup_failed",
                    &[("error_kind", "io")],
                );
            }
        }
    }

    let updated_paper = db
        .with_conn(|conn| find_paper_by_id(conn, &request.paper_id))?
        .ok_or_else(|| AppError::internal("replaced Paper disappeared from library"))?;

    let mut message_parts = vec!["已替换 PDF".to_string()];
    if orphaned_highlights > 0 {
        message_parts.push(format!(
            "{orphaned_highlights} 条高亮无法重锚，已标记为 Orphaned Highlight（孤立高亮），可在阅读器中检查或手动删除"
        ));
    }
    if cancelled_jobs > 0 {
        message_parts.push(format!("已取消 {cancelled_jobs} 个进行中的任务"));
    }

    Ok(ReplacementOutcome {
        paper: updated_paper,
        reanchored_highlights,
        orphaned_highlights,
        deleted_translation_entries,
        cancelled_jobs,
        message: message_parts.join("；"),
    })
}

/// Hard-delete one Paper's app-owned data: DB row cascade (paper_files,
/// reading_progress, highlights/notes, AI threads/messages/excerpts,
/// translation_entries, paper_notes), library PDF, and extraction/thumbnail
/// cache files. In-flight jobs for the Paper are cancelled and reported. The
/// Obsidian Paper Note is never touched. Not an annotation undo step.
pub fn delete_paper(
    db: &Database,
    paths: &AppPaths,
    jobs: &JobRegistry,
    history: &AnnotationHistory,
    obsidian: Option<&ObsidianService>,
    paper_id: &str,
) -> Result<DeletePaperOutcome, AppError> {
    validate_paper_id(paper_id)?;
    let paper = db
        .with_conn(|conn| find_paper_by_id(conn, paper_id))?
        .ok_or_else(|| AppError::not_found("找不到要删除的论文").with_field("paperId"))?;
    let file_row = db.with_conn(|conn| load_paper_file(conn, paper_id))?;

    let cancelled_job_ids = jobs.cancel_for_paper(paper_id);
    if let Some(obsidian) = obsidian {
        obsidian.forget_paper(paper_id);
    }

    let deleted_translation_entries: u64 = db.with_conn(|conn| {
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM translation_entries WHERE paper_id = ?1",
                [paper_id],
                |row| row.get(0),
            )
            .map_err(|e| AppError::from_sqlite("failed to count translation entries", &e))?;
        Ok(count.max(0) as u64)
    })?;

    let mut files_to_delete = Vec::new();
    let pdf_path = resolve_stored_pdf_path_allow_missing(paths, &file_row.relative_path)?;
    if pdf_path.is_file() {
        files_to_delete.push(pdf_path);
    }
    files_to_delete.extend(collect_cache_files_for_sha(paths, &file_row.sha256)?);

    let token = crate::ids::new_uuid_v7();
    let quarantined = quarantine_files(files_to_delete, &token)?;

    let tx_result = db.with_conn(|conn| {
        let tx = conn
            .transaction()
            .map_err(|e| AppError::from_sqlite("failed to start delete paper transaction", &e))?;
        let deleted = tx
            .execute("DELETE FROM papers WHERE id = ?1", [paper_id])
            .map_err(|e| AppError::from_sqlite("failed to delete paper", &e))?;
        if deleted == 0 {
            return Err(AppError::not_found("找不到要删除的论文").with_field("paperId"));
        }
        tx.commit()
            .map_err(|e| AppError::from_sqlite("failed to commit paper deletion", &e))?;
        Ok(())
    });
    if let Err(err) = tx_result {
        restore_quarantined(&quarantined);
        return Err(err);
    }

    remove_quarantined(&quarantined);
    history.clear_paper(paper_id);

    let cancelled_jobs = cancelled_job_ids.len() as u64;
    let mut message = format!("已删除论文《{}》及其本地应用数据", paper.title);
    if cancelled_jobs > 0 {
        message.push_str(&format!("；已取消 {cancelled_jobs} 个进行中的任务"));
    }
    message.push_str("；Obsidian 中的 Paper Note 未被删除");

    Ok(DeletePaperOutcome {
        paper_id: paper_id.to_string(),
        cancelled_jobs,
        cancelled_job_ids,
        deleted_translation_entries,
        message,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selector_match_prefers_stored_offset_then_context() {
        let page = "prefix Attention is all you need middle Attention is all you need suffix";
        let quote = "Attention is all you need";
        let first = page.find(quote).unwrap();
        let second = page.rfind(quote).unwrap();
        let first_u16 = utf16_len(&page[..first]);
        let second_u16 = utf16_len(&page[..second]);

        assert_eq!(
            find_best_selector_match(page, quote, second_u16 as i64, None, None),
            Some((second_u16, second_u16 + utf16_len(quote)))
        );
        assert_eq!(
            find_best_selector_match(
                page,
                quote,
                -1,
                None,
                Some(" middle Attention is all you need suffix"),
            ),
            Some((first_u16, first_u16 + utf16_len(quote)))
        );
        assert_eq!(
            find_best_selector_match(page, quote, -1, Some("...prefix "), None),
            Some((first_u16, first_u16 + utf16_len(quote)))
        );

        // Whitespace-normalized fallback maps offsets back into the original text.
        let spaced = "Intro  Attention\n is all you need  tail";
        let (start, end) =
            find_best_selector_match(spaced, "Attention is all you need", -1, None, None).unwrap();
        assert_eq!(utf16_slice(&spaced.encode_utf16().collect::<Vec<_>>(), start, end), "Attention\n is all you need");
    }

    #[test]
    fn duplicate_reanchor_targets_downgrade_later_valid_highlights() {
        let row = |id: &str, page: i64, start: i64, end: i64, quote: &str| HighlightAnchorRow {
            id: id.to_string(),
            page_index: page,
            text_start: start,
            text_end: end,
            quote_exact: quote.to_string(),
            quote_prefix: None,
            quote_suffix: None,
        };
        let pages = vec![ModelPage {
            page_index: 0,
            blocks: vec![ModelBlock {
                text: "Repeated phrase here Repeated phrase".to_string(),
                bbox: [0.1, 0.2, 0.9, 0.3],
            }],
        }];
        let rows = vec![
            row("a", 0, 0, 15, "Repeated phrase"),
            row("b", 0, 21, 36, "Repeated phrase"),
        ];
        // Both old offsets point at their own occurrences, so both re-anchor differently.
        let plans = build_highlight_plans(&pages, &rows).unwrap();
        assert!(plans.iter().all(|plan| matches!(plan.plan, ReanchorPlan::Valid(_))));
        let mut duplicate_rows = rows.clone();
        // Old ranges stay distinct (as required by the schema) while both
        // selectors resolve to the first "Repeated" occurrence.
        duplicate_rows[0].text_start = 0;
        duplicate_rows[0].text_end = 15;
        duplicate_rows[1].text_start = 50;
        duplicate_rows[1].text_end = 65;
        duplicate_rows[0].quote_exact = "Repeated".to_string();
        duplicate_rows[1].quote_exact = "Repeated".to_string();
        let resolved = build_highlight_plans(&pages, &duplicate_rows).unwrap();
        let valid = resolved
            .iter()
            .filter(|plan| matches!(plan.plan, ReanchorPlan::Valid(_)))
            .count();
        let orphaned = resolved
            .iter()
            .filter(|plan| matches!(plan.plan, ReanchorPlan::Orphaned))
            .count();
        assert_eq!(valid, 1);
        assert_eq!(orphaned, 1);
    }
}
