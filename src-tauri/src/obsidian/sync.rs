//! Paper Note synchronization service (spec §3.7, §7.5).
//!
//! All rendering, validation, debounce scheduling, external-edit/deletion
//! detection, coordinated atomic writes, and sync status persistence live in
//! Rust. The webview only calls typed `obsidian_*` commands.

use crate::clock;
use crate::db::Database;
use crate::error::{AppError, ErrorKind};
use crate::ids::validate_paper_id;
use crate::obsidian::filename;
use crate::obsidian::render::{
    self, RenderExcerpt, RenderHighlight, RenderInput, RenderOptions, RenderPaper, TemplateOptions,
};
use crate::obsidian::settings::{
    self, EffectiveObsidianSettings, ObsidianSettingsInput, ObsidianSettingsSnapshot,
};
use crate::obsidian::validation::{self, ValidationStatus};
use crate::platform::fs as platform_fs;
use crate::platform::obsidian::{current_utc_offset, ObsidianPlatform};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;
use time::OffsetDateTime;

pub const DEFAULT_DEBOUNCE: Duration = Duration::from_millis(1200);
pub const MANUAL_MERGE_PREFIX: &str = "已暂停同步以手动合并";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoteSyncState {
    Pending,
    Saving,
    Synced,
    Error,
    Conflict,
    PausedDeleted,
}

impl NoteSyncState {
    pub fn label(self) -> &'static str {
        match self {
            NoteSyncState::Pending => "保存中",
            NoteSyncState::Saving => "保存中",
            NoteSyncState::Synced => "已同步",
            NoteSyncState::Error => "失败",
            NoteSyncState::Conflict => "冲突",
            NoteSyncState::PausedDeleted => "暂停-笔记已删除",
        }
    }

    fn from_db(status: &str) -> Self {
        match status {
            "synced" => NoteSyncState::Synced,
            "error" => NoteSyncState::Error,
            "conflict" => NoteSyncState::Conflict,
            "paused_deleted" => NoteSyncState::PausedDeleted,
            _ => NoteSyncState::Pending,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ObsidianNoteStatus {
    pub paper_id: String,
    pub status: NoteSyncState,
    pub vault_name: String,
    pub vault_root: String,
    pub note_folder: String,
    pub note_relative_path: Option<String>,
    pub last_synced_at: Option<String>,
    pub error_message: Option<String>,
    pub needs_folder_creation: bool,
    pub can_open_in_obsidian: bool,
    pub manual_merge_paused: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ObsidianOpenResult {
    pub url: String,
    pub opened: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictResolution {
    OverwriteObsidian,
    SaveConflictCopy,
    PauseManual,
}

impl ConflictResolution {
    pub fn as_str(self) -> &'static str {
        match self {
            ConflictResolution::OverwriteObsidian => "overwrite_obsidian",
            ConflictResolution::SaveConflictCopy => "save_conflict_copy",
            ConflictResolution::PauseManual => "pause_manual",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ObsidianConflictResolutionResult {
    pub status: ObsidianNoteStatus,
    pub resolution: ConflictResolution,
    pub conflict_copy_path: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ObsidianTemplatePreview {
    pub options: TemplateOptions,
    pub sample_markdown: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplateOptionsUpdateInput {
    pub template_options: TemplateOptions,
    #[serde(default)]
    pub rerender_existing: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplateOptionsUpdateResult {
    pub settings: ObsidianSettingsSnapshot,
    pub affected_note_count: usize,
    pub rerender_requested: bool,
    pub rerendered_count: usize,
    pub skipped_conflict_count: usize,
    pub skipped_deleted_count: usize,
    pub failed_count: usize,
    pub message: String,
}

#[derive(Debug, Clone)]
struct PaperNoteRow {
    vault_root: String,
    note_relative_path: String,
    note_created_at: String,
    last_written_hash: Option<String>,
    last_synced_at: Option<String>,
    sync_status: String,
    last_error: Option<String>,
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

fn parse_string_array(raw: &str, field: &str) -> Result<Vec<String>, AppError> {
    serde_json::from_str(raw)
        .map_err(|_| AppError::database(format!("invalid JSON array in papers.{field}")))
}

fn load_render_input(conn: &Connection, paper_id: &str) -> Result<RenderInput, AppError> {
    let paper_row = conn
        .query_row(
            "SELECT id, title, authors_json, year, venue, doi, arxiv, tags_json, created_at
             FROM papers WHERE id = ?1",
            [paper_id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, Option<i64>>(3)?,
                    row.get::<_, Option<String>>(4)?,
                    row.get::<_, Option<String>>(5)?,
                    row.get::<_, Option<String>>(6)?,
                    row.get::<_, String>(7)?,
                    row.get::<_, String>(8)?,
                ))
            },
        )
        .optional()
        .map_err(|e| AppError::from_sqlite("failed to load paper for Obsidian sync", &e))?;
    let Some((id, title, authors_json, year, venue, doi, arxiv, tags_json, created_at)) = paper_row
    else {
        return Err(AppError::not_found("找不到对应的论文").with_field("paperId"));
    };

    let mut highlight_stmt = conn
        .prepare(
            "SELECT h.id, h.page_index, h.quote_exact, h.translation_snapshot,
                    n.body_markdown, h.created_at
             FROM highlights h
             LEFT JOIN highlight_notes n ON n.highlight_id = h.id
             WHERE h.paper_id = ?1
             ORDER BY h.page_index ASC, h.created_at ASC, h.id ASC",
        )
        .map_err(|e| AppError::from_sqlite("failed to prepare highlight query", &e))?;
    let highlight_rows = highlight_stmt
        .query_map([paper_id], |row| {
            Ok(RenderHighlight {
                id: row.get(0)?,
                page_index: row.get(1)?,
                quote_exact: row.get(2)?,
                translation_snapshot: row.get(3)?,
                note_body: row
                    .get::<_, Option<String>>(4)?
                    .filter(|value| !value.trim().is_empty()),
                created_at: row.get(5)?,
            })
        })
        .map_err(|e| AppError::from_sqlite("failed to query highlights", &e))?;
    let mut highlights = Vec::new();
    for row in highlight_rows {
        highlights.push(row.map_err(|e| AppError::from_sqlite("failed to read highlight", &e))?);
    }

    let mut excerpt_stmt = conn
        .prepare(
            "SELECT id, highlight_id, page_index, model_id, answer_markdown, created_at
             FROM ai_excerpts
             WHERE paper_id = ?1
             ORDER BY created_at ASC, id ASC",
        )
        .map_err(|e| AppError::from_sqlite("failed to prepare AI excerpt query", &e))?;
    let excerpt_rows = excerpt_stmt
        .query_map([paper_id], |row| {
            Ok(RenderExcerpt {
                id: row.get(0)?,
                highlight_id: row.get(1)?,
                page_index: row.get(2)?,
                model_id: row.get(3)?,
                answer_markdown: row.get(4)?,
                created_at: row.get(5)?,
            })
        })
        .map_err(|e| AppError::from_sqlite("failed to query AI excerpts", &e))?;
    let mut excerpts = Vec::new();
    for row in excerpt_rows {
        excerpts.push(row.map_err(|e| AppError::from_sqlite("failed to read AI excerpt", &e))?);
    }

    Ok(RenderInput {
        paper: RenderPaper {
            id,
            title,
            authors: parse_string_array(&authors_json, "authors_json")?,
            year,
            venue,
            doi,
            arxiv,
            tags: parse_string_array(&tags_json, "tags_json")?,
            created_at,
        },
        highlights,
        excerpts,
    })
}

fn load_row(conn: &Connection, paper_id: &str) -> Result<Option<PaperNoteRow>, AppError> {
    conn.query_row(
        "SELECT vault_root, note_relative_path, note_created_at, last_written_hash,
                last_synced_at, sync_status, last_error
         FROM paper_notes WHERE paper_id = ?1",
        [paper_id],
        |row| {
            Ok(PaperNoteRow {
                vault_root: row.get(0)?,
                note_relative_path: row.get(1)?,
                note_created_at: row.get(2)?,
                last_written_hash: row.get(3)?,
                last_synced_at: row.get(4)?,
                sync_status: row.get(5)?,
                last_error: row.get(6)?,
            })
        },
    )
    .optional()
    .map_err(|e| AppError::from_sqlite("failed to load paper note sync state", &e))
}

struct NoteRowWrite<'a> {
    vault_root: &'a str,
    note_relative_path: &'a str,
    note_created_at: &'a str,
    last_written_hash: Option<&'a str>,
    last_synced_at: Option<&'a str>,
    sync_status: &'a str,
    last_error: Option<&'a str>,
}

fn upsert_row(conn: &Connection, paper_id: &str, row: NoteRowWrite<'_>) -> Result<(), AppError> {
    conn.execute(
        "INSERT INTO paper_notes
           (paper_id, vault_root, note_relative_path, note_created_at,
            last_written_hash, last_synced_at, sync_status, last_error)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT(paper_id) DO UPDATE SET
           vault_root = excluded.vault_root,
           note_relative_path = excluded.note_relative_path,
           note_created_at = excluded.note_created_at,
           last_written_hash = excluded.last_written_hash,
           last_synced_at = excluded.last_synced_at,
           sync_status = excluded.sync_status,
           last_error = excluded.last_error",
        params![
            paper_id,
            row.vault_root,
            row.note_relative_path,
            row.note_created_at,
            row.last_written_hash,
            row.last_synced_at,
            row.sync_status,
            row.last_error
        ],
    )
    .map_err(|e| AppError::from_sqlite("failed to persist paper note sync state", &e))?;
    Ok(())
}

fn update_row_status(
    conn: &Connection,
    paper_id: &str,
    sync_status: &str,
    last_error: Option<&str>,
) -> Result<(), AppError> {
    conn.execute(
        "UPDATE paper_notes SET sync_status = ?2, last_error = ?3 WHERE paper_id = ?1",
        params![paper_id, sync_status, last_error],
    )
    .map_err(|e| AppError::from_sqlite("failed to update paper note sync state", &e))?;
    Ok(())
}

fn planned_relative_path(folder_relative: &str, data: &RenderInput) -> String {
    let name =
        filename::build_note_filename(data.paper.year, &data.paper.authors, &data.paper.title);
    format!("{folder_relative}/{name}")
}

fn parent_relative(relative: &str) -> String {
    Path::new(relative)
        .parent()
        .map(|parent| parent.to_string_lossy().replace('\\', "/"))
        .unwrap_or_default()
        .trim_matches('/')
        .to_string()
}

fn is_safe_stored_relative(relative: &str, folder_relative: &str) -> bool {
    if relative.starts_with('/') || relative.contains('\u{0}') || relative.contains('\\') {
        return false;
    }
    let segments: Vec<&str> = relative.split('/').collect();
    if segments
        .iter()
        .any(|segment| segment.is_empty() || *segment == "." || *segment == "..")
    {
        return false;
    }
    parent_relative(relative) == folder_relative
}

fn read_coordinated(platform: &dyn ObsidianPlatform, path: &Path) -> Result<Vec<u8>, AppError> {
    platform.coordinate_read(path, &mut || {
        std::fs::read(path).map_err(|e| AppError::from_io("failed to read note", &e))
    })
}

fn resolve_existing_note(
    platform: &dyn ObsidianPlatform,
    folder_path: &Path,
    folder_relative: &str,
    paper_id: &str,
    data: &RenderInput,
) -> Result<(String, PathBuf, Option<Vec<u8>>), AppError> {
    let mut entries: Vec<PathBuf> = Vec::new();
    if let Ok(read_dir) = std::fs::read_dir(folder_path) {
        for entry in read_dir.flatten() {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|value| value.to_str()) else {
                continue;
            };
            if name.starts_with('.')
                || !name.ends_with(".md")
                || filename::is_conflict_copy_filename(name)
            {
                continue;
            }
            if path.is_file() {
                entries.push(path);
            }
        }
    }
    entries.sort();

    // 1) Match by frontmatter paper_id first.
    for path in &entries {
        let Ok(bytes) = read_coordinated(platform, path) else {
            continue;
        };
        let Ok(content) = String::from_utf8(bytes) else {
            continue;
        };
        if render::extract_paper_id(&content).as_deref() == Some(paper_id) {
            let name = path
                .file_name()
                .and_then(|value| value.to_str())
                .ok_or_else(|| AppError::internal("invalid note filename"))?;
            return Ok((
                format!("{folder_relative}/{name}"),
                path.clone(),
                Some(content.into_bytes()),
            ));
        }
    }

    // 2) Otherwise generate the preferred filename and resolve collisions.
    let base_name =
        filename::build_note_filename(data.paper.year, &data.paper.authors, &data.paper.title);
    for index in 1..=10_000u32 {
        let candidate_name = filename::with_collision_suffix(&base_name, index);
        let candidate_path = folder_path.join(&candidate_name);
        let candidate_relative = format!("{folder_relative}/{candidate_name}");
        if !candidate_path.exists() {
            return Ok((candidate_relative, candidate_path, None));
        }
        if !candidate_path.is_file() {
            continue;
        }
        let Ok(bytes) = read_coordinated(platform, &candidate_path) else {
            continue;
        };
        let Ok(content) = String::from_utf8(bytes) else {
            continue;
        };
        match render::extract_paper_id(&content) {
            Some(existing_id) if existing_id == paper_id => {
                return Ok((
                    candidate_relative,
                    candidate_path,
                    Some(content.into_bytes()),
                ));
            }
            Some(_) => continue,
            None => {
                if index == 1 {
                    // Filename match on the preferred name for a note that does
                    // not yet carry paper_id: adopt it without overwriting user
                    // content.
                    return Ok((
                        candidate_relative,
                        candidate_path,
                        Some(content.into_bytes()),
                    ));
                }
                continue;
            }
        }
    }
    Err(AppError::conflict(
        "同名笔记冲突过多，无法生成唯一文件名，已暂停同步",
    ))
}

fn find_note_by_paper_id(
    platform: &dyn ObsidianPlatform,
    folder_path: &Path,
    folder_relative: &str,
    paper_id: &str,
) -> Option<(String, Vec<u8>)> {
    let mut entries: Vec<PathBuf> = Vec::new();
    if let Ok(read_dir) = std::fs::read_dir(folder_path) {
        for entry in read_dir.flatten() {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|value| value.to_str()) else {
                continue;
            };
            if name.starts_with('.')
                || !name.ends_with(".md")
                || filename::is_conflict_copy_filename(name)
            {
                continue;
            }
            if path.is_file() {
                entries.push(path);
            }
        }
    }
    entries.sort();
    for path in entries {
        let Ok(bytes) = read_coordinated(platform, &path) else {
            continue;
        };
        let Ok(content) = std::str::from_utf8(&bytes) else {
            continue;
        };
        if render::extract_paper_id(content).as_deref() == Some(paper_id) {
            let name = path.file_name().and_then(|value| value.to_str())?;
            return Some((format!("{folder_relative}/{name}"), bytes));
        }
    }
    None
}

/// Percent-encode a URI component (RFC 3986 unreserved characters preserved).
pub fn percent_encode_component(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.as_bytes() {
        let ch = *byte as char;
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '.' | '_' | '~') {
            out.push(ch);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Build `obsidian://open?vault=<vault>&file=<vault-relative path>`.
pub fn build_open_url(vault_name: &str, note_relative_path: &str) -> String {
    format!(
        "obsidian://open?vault={}&file={}",
        percent_encode_component(vault_name),
        percent_encode_component(note_relative_path)
    )
}

/// Rust-owned Obsidian sync service shared through `AppState`.
pub struct ObsidianService {
    db: Arc<Database>,
    home: PathBuf,
    platform: Arc<dyn ObsidianPlatform>,
    debounce: Duration,
    pending: Mutex<HashMap<String, u64>>,
    saving: Mutex<HashSet<String>>,
    counter: AtomicU64,
    locks: Mutex<HashMap<String, Arc<Mutex<()>>>>,
    restoring: AtomicBool,
    restore_gate: RwLock<()>,
}

impl ObsidianService {
    pub fn new(
        db: Arc<Database>,
        home: PathBuf,
        platform: Arc<dyn ObsidianPlatform>,
        debounce: Duration,
    ) -> Self {
        Self {
            db,
            home,
            platform,
            debounce,
            pending: Mutex::new(HashMap::new()),
            saving: Mutex::new(HashSet::new()),
            counter: AtomicU64::new(1),
            locks: Mutex::new(HashMap::new()),
            restoring: AtomicBool::new(false),
            restore_gate: RwLock::new(()),
        }
    }

    pub fn new_default(db: Arc<Database>, home: PathBuf) -> Self {
        Self::new(
            db,
            home,
            crate::platform::obsidian::default_obsidian_platform(),
            DEFAULT_DEBOUNCE,
        )
    }

    /// Pause/serialize Obsidian syncs while a backup restore replaces the
    /// database and PDFs. Pending debounced writes are dropped so restore
    /// never triggers a vault write.
    pub fn with_restore_guard<T>(
        &self,
        f: impl FnOnce() -> Result<T, AppError>,
    ) -> Result<T, AppError> {
        self.restoring.store(true, Ordering::SeqCst);
        self.pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clear();
        let _guard = self
            .restore_gate
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let result = f();
        self.restoring.store(false, Ordering::SeqCst);
        result
    }

    /// Mark every restored Paper Note row for paper_id rematching on its next
    /// sync. The pending set is persisted in SQLite `settings` so a restart
    /// before the first sync cannot bypass deleted-note/rematch protection.
    /// The vault is never touched.
    pub fn rematch_after_restore(&self) -> Result<(), AppError> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare("SELECT paper_id FROM paper_notes ORDER BY paper_id ASC")
                .map_err(|e| AppError::from_sqlite("failed to list restored notes", &e))?;
            let rows = stmt
                .query_map([], |row| row.get::<_, String>(0))
                .map_err(|e| AppError::from_sqlite("failed to query restored notes", &e))?;
            let mut ids = Vec::new();
            for row in rows {
                ids.push(row.map_err(|e| AppError::from_sqlite("failed to read restored note", &e))?);
            }
            if ids.is_empty() {
                crate::settings::delete_key(conn, crate::settings::KEY_OBSIDIAN_RESTORED_REMATCH)?;
            } else {
                crate::settings::set_json(
                    conn,
                    crate::settings::KEY_OBSIDIAN_RESTORED_REMATCH,
                    &ids,
                )?;
            }
            Ok(())
        })
    }

    fn take_restored_rematch(&self, paper_id: &str) -> Result<bool, AppError> {
        self.db.with_conn(|conn| {
            let mut ids: Vec<String> = crate::settings::get_json(
                conn,
                crate::settings::KEY_OBSIDIAN_RESTORED_REMATCH,
            )?
            .unwrap_or_default();
            let Some(position) = ids.iter().position(|id| id == paper_id) else {
                return Ok(false);
            };
            ids.remove(position);
            if ids.is_empty() {
                crate::settings::delete_key(conn, crate::settings::KEY_OBSIDIAN_RESTORED_REMATCH)?;
            } else {
                crate::settings::set_json(
                    conn,
                    crate::settings::KEY_OBSIDIAN_RESTORED_REMATCH,
                    &ids,
                )?;
            }
            Ok(true)
        })
    }

    fn lock_for(&self, key: String) -> Arc<Mutex<()>> {
        let mut locks = self
            .locks
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        locks
            .entry(key)
            .or_insert_with(|| Arc::new(Mutex::new(())))
            .clone()
    }

    fn with_lock<T>(&self, key: String, f: impl FnOnce() -> T) -> T {
        let lock = self.lock_for(key);
        let _guard = lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        f()
    }

    fn is_saving(&self, paper_id: &str) -> bool {
        self.saving
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .contains(paper_id)
    }

    fn begin_saving(&self, paper_id: &str) {
        self.saving
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(paper_id.to_string());
    }

    fn end_saving(&self, paper_id: &str) {
        self.saving
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(paper_id);
    }

    fn is_pending(&self, paper_id: &str) -> bool {
        self.pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .contains_key(paper_id)
    }

    pub fn settings_snapshot(&self) -> Result<ObsidianSettingsSnapshot, AppError> {
        self.db
            .with_conn(|conn| settings::snapshot_with_home(conn, &self.home))
    }

    /// Aggregate global sync status across all linked Paper Notes.
    pub fn global_status(&self) -> Result<settings::ObsidianGlobalSyncStatus, AppError> {
        let effective = self.effective_settings()?;
        let validation_result =
            validation::evaluate_config(&effective.vault_root, &effective.note_folder, None);
        self.db.with_conn(|conn| {
            settings::build_global_sync_status(conn, &effective, &validation_result)
        })
    }

    /// Manual Settings `立即同步`: sync every linked Paper Note in order under
    /// normal conflict/deleted/folder-creation protection, then return the
    /// refreshed aggregate status.
    pub fn sync_all(
        &self,
        confirm_create_folder: bool,
    ) -> Result<settings::ObsidianGlobalSyncStatus, AppError> {
        let ids: Vec<String> = self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare("SELECT paper_id FROM paper_notes ORDER BY paper_id ASC")
                .map_err(|e| AppError::from_sqlite("failed to list linked notes", &e))?;
            let rows = stmt
                .query_map([], |row| row.get::<_, String>(0))
                .map_err(|e| AppError::from_sqlite("failed to query linked notes", &e))?;
            let mut ids = Vec::new();
            for row in rows {
                ids.push(row.map_err(|e| AppError::from_sqlite("failed to read linked note", &e))?);
            }
            Ok(ids)
        })?;
        for id in ids {
            self.sync_now(&id, confirm_create_folder)?;
        }
        self.global_status()
    }

    pub fn validate_settings(
        &self,
        input: &ObsidianSettingsInput,
    ) -> validation::ObsidianValidation {
        settings::validate_input(input)
    }

    pub fn update_settings(
        &self,
        input: ObsidianSettingsInput,
    ) -> Result<ObsidianSettingsSnapshot, AppError> {
        self.db
            .with_conn(|conn| settings::update_with_home(conn, &self.home, input))
    }

    /// Validate template options and render the read-only sample preview.
    pub fn template_preview(
        &self,
        options: TemplateOptions,
    ) -> Result<ObsidianTemplatePreview, AppError> {
        let normalized = settings::normalize_template_options(options)?;
        let sample_markdown = render::render_sample_preview(&normalized.render_options())?;
        Ok(ObsidianTemplatePreview {
            options: normalized,
            sample_markdown,
        })
    }

    /// Save template options. With `rerender_existing = true`, every linked
    /// Paper Note is re-rendered through the normal sync path, so conflict and
    /// deleted-note protection stay in force. With false (UI cancel), only
    /// future writes use the new options.
    pub fn update_template_options(
        &self,
        input: TemplateOptionsUpdateInput,
    ) -> Result<TemplateOptionsUpdateResult, AppError> {
        let snapshot = self.db.with_conn(|conn| {
            settings::update_template_options_with_home(
                conn,
                &self.home,
                input.template_options.clone(),
            )
        })?;
        let affected_note_count = snapshot.linked_note_count as usize;
        let mut rerendered_count = 0usize;
        let mut skipped_conflict_count = 0usize;
        let mut skipped_deleted_count = 0usize;
        let mut failed_count = 0usize;

        if input.rerender_existing {
            let paper_ids: Vec<String> = self.db.with_conn(|conn| {
                let mut stmt = conn
                    .prepare("SELECT paper_id FROM paper_notes ORDER BY paper_id ASC")
                    .map_err(|e| AppError::from_sqlite("failed to list linked notes", &e))?;
                let rows = stmt
                    .query_map([], |row| row.get::<_, String>(0))
                    .map_err(|e| AppError::from_sqlite("failed to query linked notes", &e))?;
                let mut ids = Vec::new();
                for row in rows {
                    ids.push(row.map_err(|e| AppError::from_sqlite("failed to read linked note", &e))?);
                }
                Ok(ids)
            })?;
            for paper_id in paper_ids {
                if let Err(err) = self.perform_sync(&paper_id, false) {
                    failed_count += 1;
                    crate::logging::log_event(
                        log::Level::Warn,
                        "obsidian_template_rerender_failed",
                        &[("paper_id", &paper_id), ("error_kind", err.kind.as_str())],
                    );
                    continue;
                }
                match self.status(&paper_id) {
                    Ok(status) => match status.status {
                        NoteSyncState::Synced => rerendered_count += 1,
                        NoteSyncState::Conflict => skipped_conflict_count += 1,
                        NoteSyncState::PausedDeleted => skipped_deleted_count += 1,
                        _ => failed_count += 1,
                    },
                    Err(_) => failed_count += 1,
                }
            }
        }

        let message = if input.rerender_existing {
            format!(
                "模板选项已保存：已重渲染 {rerendered_count} 篇，跳过冲突 {skipped_conflict_count} 篇，跳过已删除 {skipped_deleted_count} 篇，失败 {failed_count} 篇"
            )
        } else {
            "模板选项已保存，仅对新写入生效；未重渲染已链接笔记".to_string()
        };
        let latest_snapshot = self.settings_snapshot()?;
        Ok(TemplateOptionsUpdateResult {
            settings: latest_snapshot,
            affected_note_count,
            rerender_requested: input.rerender_existing,
            rerendered_count,
            skipped_conflict_count,
            skipped_deleted_count,
            failed_count,
            message,
        })
    }

    fn effective_settings(&self) -> Result<EffectiveObsidianSettings, AppError> {
        self.db
            .with_conn(|conn| settings::load_effective(conn, &self.home))
    }

    fn record_error(
        &self,
        paper_id: &str,
        vault_root: &str,
        folder_relative: Option<&str>,
        data: Option<&RenderInput>,
        error: &AppError,
    ) -> Result<(), AppError> {
        let now = clock::now_utc_millis();
        self.db.with_conn(|conn| {
            if load_row(conn, paper_id)?.is_some() {
                update_row_status(conn, paper_id, "error", Some(&error.message))?;
                return Ok(());
            }
            let Some(folder) = folder_relative else {
                return Ok(());
            };
            let Some(data) = data else {
                return Ok(());
            };
            let relative = planned_relative_path(folder, data);
            upsert_row(
                conn,
                paper_id,
                NoteRowWrite {
                    vault_root,
                    note_relative_path: &relative,
                    note_created_at: &now,
                    last_written_hash: None,
                    last_synced_at: None,
                    sync_status: "error",
                    last_error: Some(&error.message),
                },
            )
        })
    }

    fn set_status_for_existing(
        &self,
        paper_id: &str,
        status: &str,
        message: &str,
    ) -> Result<(), AppError> {
        self.db
            .with_conn(|conn| update_row_status(conn, paper_id, status, Some(message)))
    }

    fn set_new_location_status(
        &self,
        paper_id: &str,
        vault_root: &str,
        relative: &str,
        status: &str,
        message: &str,
        existing_hash: Option<&str>,
    ) -> Result<(), AppError> {
        let now = clock::now_utc_millis();
        self.db.with_conn(|conn| {
            let created = load_row(conn, paper_id)?
                .map(|row| row.note_created_at)
                .unwrap_or_else(|| now.clone());
            upsert_row(
                conn,
                paper_id,
                NoteRowWrite {
                    vault_root,
                    note_relative_path: relative,
                    note_created_at: &created,
                    last_written_hash: existing_hash,
                    last_synced_at: None,
                    sync_status: status,
                    last_error: Some(message),
                },
            )
        })
    }

    /// After a restore, re-match a previously linked note by frontmatter
    /// `paper_id` in the current vault/folder while keeping external-edit and
    /// deleted-note protection. Returns true when the case was fully handled.
    fn apply_restored_rematch(
        &self,
        paper_id: &str,
        row: &PaperNoteRow,
        vault_root_str: &str,
        folder: &validation::ValidatedFolder,
        data: &RenderInput,
        render_options: &RenderOptions,
    ) -> Result<bool, AppError> {
        let same_location = row.vault_root == vault_root_str
            && is_safe_stored_relative(&row.note_relative_path, &folder.relative);
        if same_location {
            let stored = Path::new(vault_root_str).join(&row.note_relative_path);
            if stored.is_file() {
                // Same location and present: normal sync path already applies
                // hash/deletion protection.
                return Ok(false);
            }
        }

        let found = find_note_by_paper_id(
            self.platform.as_ref(),
            &folder.path,
            &folder.relative,
            paper_id,
        );
        if let Some((relative, bytes)) = found {
            let current_hash = sha256_hex(&bytes);
            if let Some(last_hash) = row.last_written_hash.as_deref() {
                if current_hash != last_hash {
                    let message = "笔记在 Obsidian 中被外部修改，已暂停同步以保护两者内容";
                    self.db.with_conn(|conn| {
                        upsert_row(
                            conn,
                            paper_id,
                            NoteRowWrite {
                                vault_root: vault_root_str,
                                note_relative_path: &relative,
                                note_created_at: &row.note_created_at,
                                last_written_hash: Some(last_hash),
                                last_synced_at: row.last_synced_at.as_deref(),
                                sync_status: "conflict",
                                last_error: Some(message),
                            },
                        )
                    })?;
                    crate::logging::log_event(
                        log::Level::Warn,
                        "obsidian_note_conflict_detected",
                        &[("paper_id", paper_id)],
                    );
                    return Ok(true);
                }
            }
            self.db.with_conn(|conn| {
                upsert_row(
                    conn,
                    paper_id,
                    NoteRowWrite {
                        vault_root: vault_root_str,
                        note_relative_path: &relative,
                        note_created_at: &row.note_created_at,
                        last_written_hash: Some(&current_hash),
                        last_synced_at: row.last_synced_at.as_deref(),
                        sync_status: "pending",
                        last_error: None,
                    },
                )
            })?;
            self.sync_locked(
                paper_id,
                Path::new(vault_root_str),
                folder,
                data,
                render_options,
            )?;
            return Ok(true);
        }

        if row.last_written_hash.is_some() {
            let planned = planned_relative_path(&folder.relative, data);
            let message =
                "恢复后按 paper_id 未在当前 Vault 找到已链接笔记，已暂停同步；请在确认后显式重新创建";
            self.db.with_conn(|conn| {
                upsert_row(
                    conn,
                    paper_id,
                    NoteRowWrite {
                        vault_root: vault_root_str,
                        note_relative_path: &planned,
                        note_created_at: &row.note_created_at,
                        last_written_hash: row.last_written_hash.as_deref(),
                        last_synced_at: row.last_synced_at.as_deref(),
                        sync_status: "paused_deleted",
                        last_error: Some(message),
                    },
                )
            })?;
            crate::logging::log_event(
                log::Level::Warn,
                "obsidian_note_paused_deleted",
                &[("paper_id", paper_id)],
            );
            return Ok(true);
        }
        Ok(false)
    }

    pub fn status(&self, paper_id: &str) -> Result<ObsidianNoteStatus, AppError> {
        validate_paper_id(paper_id)?;
        let effective = self.effective_settings()?;
        let validation_result =
            validation::evaluate_config(&effective.vault_root, &effective.note_folder, None);
        let row = self.db.with_conn(|conn| load_row(conn, paper_id))?;
        let data = self
            .db
            .with_conn(|conn| load_render_input(conn, paper_id))
            .ok();
        let normalized_folder = validation::normalize_relative_folder(&effective.note_folder).ok();
        let planned_rel = match (&normalized_folder, &data) {
            (Some(folder), Some(data)) => Some(planned_relative_path(folder, data)),
            _ => None,
        };
        let same_location = row.as_ref().is_some_and(|row| {
            validation_result.canonical_vault_root.as_deref() == Some(row.vault_root.as_str())
                && normalized_folder
                    .as_deref()
                    .is_some_and(|folder| is_safe_stored_relative(&row.note_relative_path, folder))
        });
        let note_relative_path = if same_location {
            row.as_ref().map(|value| value.note_relative_path.clone())
        } else {
            planned_rel.or_else(|| row.as_ref().map(|value| value.note_relative_path.clone()))
        };
        let vault_name = validation_result
            .vault_name
            .clone()
            .or_else(|| {
                row.as_ref().map(|value| {
                    Path::new(&value.vault_root)
                        .file_name()
                        .and_then(|name| name.to_str())
                        .unwrap_or("Obsidian")
                        .to_string()
                })
            })
            .unwrap_or_else(|| "Obsidian".to_string());
        let vault_root = validation_result
            .canonical_vault_root
            .clone()
            .unwrap_or_else(|| {
                row.as_ref()
                    .map(|value| value.vault_root.clone())
                    .unwrap_or_else(|| effective.vault_root.clone())
            });

        let pending_or_saving = self.is_saving(paper_id) || self.is_pending(paper_id);
        let mut status = match validation_result.status {
            ValidationStatus::Invalid => NoteSyncState::Error,
            ValidationStatus::NeedsFolderCreation => NoteSyncState::Error,
            ValidationStatus::Valid => {
                if !same_location {
                    // After switching vault/folder the old row is not the
                    // current link: unmatched papers behave as new Paper Notes.
                    if pending_or_saving {
                        NoteSyncState::Saving
                    } else {
                        NoteSyncState::Pending
                    }
                } else if let Some(row) = &row {
                    match NoteSyncState::from_db(&row.sync_status) {
                        NoteSyncState::Conflict => NoteSyncState::Conflict,
                        NoteSyncState::PausedDeleted => NoteSyncState::PausedDeleted,
                        NoteSyncState::Error => NoteSyncState::Error,
                        NoteSyncState::Synced => {
                            if pending_or_saving {
                                NoteSyncState::Saving
                            } else {
                                NoteSyncState::Synced
                            }
                        }
                        _ => {
                            if pending_or_saving {
                                NoteSyncState::Saving
                            } else {
                                NoteSyncState::Pending
                            }
                        }
                    }
                } else if pending_or_saving {
                    NoteSyncState::Saving
                } else {
                    NoteSyncState::Pending
                }
            }
        };

        let mut error_message = match status {
            NoteSyncState::Error => {
                if validation_result.status == ValidationStatus::Invalid
                    || validation_result.status == ValidationStatus::NeedsFolderCreation
                {
                    Some(validation_result.message.clone())
                } else {
                    row.as_ref().and_then(|value| value.last_error.clone())
                }
            }
            NoteSyncState::Conflict | NoteSyncState::PausedDeleted if same_location => {
                row.as_ref().and_then(|value| value.last_error.clone())
            }
            _ => None,
        };
        if status == NoteSyncState::Error && error_message.is_none() {
            error_message = row.as_ref().and_then(|value| value.last_error.clone());
        }

        let needs_folder_creation =
            validation_result.status == ValidationStatus::NeedsFolderCreation;
        let can_open_in_obsidian = {
            let file_exists = row.as_ref().is_some_and(|row| {
                validation_result
                    .canonical_vault_root
                    .as_deref()
                    .map(|root| Path::new(root).join(&row.note_relative_path).is_file())
                    .unwrap_or(false)
            });
            same_location && file_exists && validation_result.ok
        };
        if matches!(status, NoteSyncState::Pending)
            && validation_result.status == ValidationStatus::NeedsFolderCreation
        {
            status = NoteSyncState::Error;
            if error_message.is_none() {
                error_message = Some(validation_result.message.clone());
            }
        }
        if status == NoteSyncState::Error
            && validation_result.status == ValidationStatus::NeedsFolderCreation
        {
            error_message = Some(validation_result.message.clone());
        }
        let manual_merge_paused = status == NoteSyncState::Conflict
            && same_location
            && row
                .as_ref()
                .and_then(|value| value.last_error.as_deref())
                .is_some_and(|message| message.starts_with(MANUAL_MERGE_PREFIX));

        Ok(ObsidianNoteStatus {
            paper_id: paper_id.to_string(),
            status,
            vault_name,
            vault_root,
            note_folder: effective.note_folder,
            note_relative_path,
            last_synced_at: if same_location {
                row.as_ref().and_then(|value| value.last_synced_at.clone())
            } else {
                None
            },
            error_message,
            needs_folder_creation,
            can_open_in_obsidian,
            manual_merge_paused,
        })
    }

    fn perform_sync(&self, paper_id: &str, confirm_create_folder: bool) -> Result<(), AppError> {
        validate_paper_id(paper_id)?;
        let _restore_gate = self
            .restore_gate
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if self.restoring.load(Ordering::SeqCst) {
            return Ok(());
        }
        let data = self
            .db
            .with_conn(|conn| load_render_input(conn, paper_id))?;
        let effective = self.effective_settings()?;
        let render_options = effective.template_options.render_options();
        let normalized_folder = validation::normalize_relative_folder(&effective.note_folder).ok();

        let vault = match validation::validate_vault_root(&effective.vault_root) {
            Ok(vault) => vault,
            Err(err) => {
                self.record_error(
                    paper_id,
                    &effective.vault_root,
                    normalized_folder.as_deref(),
                    Some(&data),
                    &err,
                )?;
                return Ok(());
            }
        };
        let vault_root_str = vault.root.to_string_lossy().into_owned();
        let folder = match validation::validate_note_folder(&vault, &effective.note_folder) {
            Ok(folder) => folder,
            Err(err) => {
                self.record_error(paper_id, &vault_root_str, None, Some(&data), &err)?;
                return Ok(());
            }
        };
        if !folder.exists && !confirm_create_folder {
            let err = validation::require_valid_or_create(&folder, false).unwrap_err();
            self.record_error(
                paper_id,
                &vault_root_str,
                Some(&folder.relative),
                Some(&data),
                &err,
            )?;
            return Ok(());
        }

        let lock_key = format!("folder:{}:{}", vault_root_str, folder.relative);
        let result: Result<(), AppError> = self.with_lock(lock_key, || {
            let vault = match validation::validate_vault_root(&effective.vault_root) {
                Ok(vault) => vault,
                Err(err) => {
                    self.record_error(
                        paper_id,
                        &vault_root_str,
                        Some(&folder.relative),
                        Some(&data),
                        &err,
                    )?;
                    return Ok(());
                }
            };
            let folder = match validation::validate_note_folder(&vault, &effective.note_folder) {
                Ok(folder) => folder,
                Err(err) => {
                    self.record_error(
                        paper_id,
                        &vault_root_str,
                        normalized_folder.as_deref(),
                        Some(&data),
                        &err,
                    )?;
                    return Ok(());
                }
            };
            let folder = if folder.exists {
                folder
            } else {
                if !confirm_create_folder {
                    let err = validation::require_valid_or_create(&folder, false).unwrap_err();
                    self.record_error(
                        paper_id,
                        &vault_root_str,
                        Some(&folder.relative),
                        Some(&data),
                        &err,
                    )?;
                    return Ok(());
                }
                if let Err(io_err) = std::fs::create_dir_all(&folder.path) {
                    let err = AppError::from_io("failed to create note folder", &io_err);
                    self.record_error(
                        paper_id,
                        &vault_root_str,
                        Some(&folder.relative),
                        Some(&data),
                        &err,
                    )?;
                    return Ok(());
                }
                match validation::validate_note_folder(&vault, &effective.note_folder) {
                    Ok(created) if created.exists => created,
                    Ok(_) => {
                        let err = AppError::vault_invalid("目标文件夹创建失败");
                        self.record_error(
                            paper_id,
                            &vault_root_str,
                            Some(&folder.relative),
                            Some(&data),
                            &err,
                        )?;
                        return Ok(());
                    }
                    Err(err) => {
                        self.record_error(
                            paper_id,
                            &vault_root_str,
                            Some(&folder.relative),
                            Some(&data),
                            &err,
                        )?;
                        return Ok(());
                    }
                }
            };
            self.sync_locked(paper_id, &vault.root, &folder, &data, &render_options)
        });
        result
    }

    fn sync_locked(
        &self,
        paper_id: &str,
        vault_root: &Path,
        folder: &validation::ValidatedFolder,
        data: &RenderInput,
        render_options: &RenderOptions,
    ) -> Result<(), AppError> {
        let vault_root_str = vault_root.to_string_lossy().into_owned();
        let existing_row = self.db.with_conn(|conn| load_row(conn, paper_id))?;
        if self.take_restored_rematch(paper_id)? {
            if let Some(row) = existing_row.as_ref() {
                if self.apply_restored_rematch(
                    paper_id,
                    row,
                    &vault_root_str,
                    folder,
                    data,
                    render_options,
                )? {
                    return Ok(());
                }
            }
        }
        let same_location = existing_row.as_ref().is_some_and(|row| {
            row.vault_root == vault_root_str
                && is_safe_stored_relative(&row.note_relative_path, &folder.relative)
        });

        let (
            target_relative,
            target_abs,
            existing_bytes,
            preserved_created,
            preserved_synced,
            old_hash,
        ) = if same_location {
            let row = existing_row.as_ref().unwrap();
            let relative = row.note_relative_path.clone();
            let target = vault_root.join(&relative);
            let exists = target.is_file();
            if !exists && target.exists() {
                let err = AppError::vault_invalid("笔记目标路径不是文件");
                self.record_error(
                    paper_id,
                    &vault_root_str,
                    Some(&folder.relative),
                    Some(data),
                    &err,
                )?;
                return Ok(());
            }
            if row.last_written_hash.is_some() && !exists {
                let message = "笔记已删除，已暂停同步；请在确认后显式重新创建";
                self.set_status_for_existing(paper_id, "paused_deleted", message)?;
                crate::logging::log_event(
                    log::Level::Warn,
                    "obsidian_note_paused_deleted",
                    &[("paper_id", paper_id)],
                );
                return Ok(());
            }
            let existing_bytes = if exists {
                match read_coordinated(self.platform.as_ref(), &target) {
                    Ok(bytes) => Some(bytes),
                    Err(err) => {
                        self.record_error(
                            paper_id,
                            &vault_root_str,
                            Some(&folder.relative),
                            Some(data),
                            &err,
                        )?;
                        return Ok(());
                    }
                }
            } else {
                None
            };
            if let (Some(bytes), Some(last_hash)) =
                (&existing_bytes, row.last_written_hash.as_deref())
            {
                let current_hash = sha256_hex(bytes);
                if current_hash != last_hash {
                    let message = "笔记在 Obsidian 中被外部修改，已暂停同步以保护两者内容";
                    self.set_status_for_existing(paper_id, "conflict", message)?;
                    crate::logging::log_event(
                        log::Level::Warn,
                        "obsidian_note_conflict_detected",
                        &[("paper_id", paper_id)],
                    );
                    return Ok(());
                }
            }
            if exists {
                match self.platform.unresolved_conflicts(&target) {
                    Ok(count) if count > 0 => {
                        let message = "检测到 iCloud 未解决冲突版本，已暂停同步";
                        self.set_status_for_existing(paper_id, "conflict", message)?;
                        return Ok(());
                    }
                    Ok(_) => {}
                    Err(err) => {
                        self.record_error(
                            paper_id,
                            &vault_root_str,
                            Some(&folder.relative),
                            Some(data),
                            &err,
                        )?;
                        return Ok(());
                    }
                }
            }
            (
                relative,
                target,
                existing_bytes,
                row.note_created_at.clone(),
                row.last_synced_at.clone(),
                row.last_written_hash.clone(),
            )
        } else {
            let (relative, target, existing_bytes) = match resolve_existing_note(
                self.platform.as_ref(),
                &folder.path,
                &folder.relative,
                paper_id,
                data,
            ) {
                Ok(found) => found,
                Err(err) => {
                    self.record_error(
                        paper_id,
                        &vault_root_str,
                        Some(&folder.relative),
                        Some(data),
                        &err,
                    )?;
                    return Ok(());
                }
            };
            if target.exists() {
                match self.platform.unresolved_conflicts(&target) {
                    Ok(count) if count > 0 => {
                        let message = "检测到 iCloud 未解决冲突版本，已暂停同步";
                        let hash = existing_bytes.as_deref().map(sha256_hex);
                        self.set_new_location_status(
                            paper_id,
                            &vault_root_str,
                            &relative,
                            "conflict",
                            message,
                            hash.as_deref(),
                        )?;
                        return Ok(());
                    }
                    Ok(_) => {}
                    Err(err) => {
                        self.record_error(
                            paper_id,
                            &vault_root_str,
                            Some(&folder.relative),
                            Some(data),
                            &err,
                        )?;
                        return Ok(());
                    }
                }
            }
            let created = existing_row
                .as_ref()
                .map(|row| row.note_created_at.clone())
                .unwrap_or_else(clock::now_utc_millis);
            (relative, target, existing_bytes, created, None, None)
        };

        let existing_string = match existing_bytes {
            Some(bytes) => match String::from_utf8(bytes.clone()) {
                Ok(text) => Some(text),
                Err(_) => {
                    let message = "现有笔记不是有效的 UTF-8 文本，已暂停同步";
                    if same_location {
                        self.set_status_for_existing(paper_id, "conflict", message)?;
                    } else {
                        self.set_new_location_status(
                            paper_id,
                            &vault_root_str,
                            &target_relative,
                            "conflict",
                            message,
                            old_hash.as_deref(),
                        )?;
                    }
                    return Ok(());
                }
            },
            None => None,
        };

        let now_utc = OffsetDateTime::now_utc();
        let offset = current_utc_offset();
        let now_local = render::format_local_datetime(now_utc, offset);
        let now_utc_str = clock::format_utc_millis(now_utc);
        let options = render_options.clone();

        let existing_updated = existing_string
            .as_deref()
            .and_then(render::existing_updated);
        let candidate_updated = existing_updated
            .clone()
            .unwrap_or_else(|| now_local.clone());
        let candidate = match render::render_note(
            data,
            existing_string.as_deref(),
            &candidate_updated,
            offset,
            &options,
        ) {
            Ok(content) => content,
            Err(err) => {
                let status = if err.kind == ErrorKind::Conflict {
                    "conflict"
                } else {
                    "error"
                };
                if same_location {
                    self.set_status_for_existing(paper_id, status, &err.message)?;
                } else {
                    let hash = existing_string
                        .as_deref()
                        .map(|text| sha256_hex(text.as_bytes()));
                    self.set_new_location_status(
                        paper_id,
                        &vault_root_str,
                        &target_relative,
                        status,
                        &err.message,
                        hash.as_deref(),
                    )?;
                }
                return Ok(());
            }
        };

        if let Some(existing) = existing_string.as_deref() {
            if candidate.as_bytes() == existing.as_bytes() {
                let hash = sha256_hex(candidate.as_bytes());
                let created_at = if same_location {
                    preserved_created.clone()
                } else {
                    now_utc_str.clone()
                };
                let last_synced = if same_location {
                    preserved_synced
                        .clone()
                        .or_else(|| Some(now_utc_str.clone()))
                } else {
                    Some(now_utc_str.clone())
                };
                self.db.with_conn(|conn| {
                    upsert_row(
                        conn,
                        paper_id,
                        NoteRowWrite {
                            vault_root: &vault_root_str,
                            note_relative_path: &target_relative,
                            note_created_at: &created_at,
                            last_written_hash: Some(&hash),
                            last_synced_at: last_synced.as_deref(),
                            sync_status: "synced",
                            last_error: None,
                        },
                    )
                })?;
                return Ok(());
            }
        }

        let final_content = if candidate_updated == now_local {
            candidate
        } else {
            match render::render_note(
                data,
                existing_string.as_deref(),
                &now_local,
                offset,
                &options,
            ) {
                Ok(content) => content,
                Err(err) => {
                    let status = if err.kind == ErrorKind::Conflict {
                        "conflict"
                    } else {
                        "error"
                    };
                    if same_location {
                        self.set_status_for_existing(paper_id, status, &err.message)?;
                    } else {
                        self.set_new_location_status(
                            paper_id,
                            &vault_root_str,
                            &target_relative,
                            status,
                            &err.message,
                            None,
                        )?;
                    }
                    return Ok(());
                }
            }
        };

        let replacing = target_abs.exists();
        let written = self
            .platform
            .coordinate_write(&target_abs, replacing, &mut || {
                platform_fs::write_atomic(&target_abs, final_content.as_bytes())
            });
        if let Err(err) = written {
            if same_location {
                self.record_error(
                    paper_id,
                    &vault_root_str,
                    Some(&folder.relative),
                    Some(data),
                    &err,
                )?;
            } else {
                let hash = existing_string
                    .as_deref()
                    .map(|text| sha256_hex(text.as_bytes()));
                self.set_new_location_status(
                    paper_id,
                    &vault_root_str,
                    &target_relative,
                    "error",
                    &err.message,
                    hash.as_deref(),
                )?;
            }
            return Ok(());
        }

        let hash = sha256_hex(final_content.as_bytes());
        let created_at = if same_location {
            preserved_created
        } else {
            now_utc_str.clone()
        };
        self.db.with_conn(|conn| {
            upsert_row(
                conn,
                paper_id,
                NoteRowWrite {
                    vault_root: &vault_root_str,
                    note_relative_path: &target_relative,
                    note_created_at: &created_at,
                    last_written_hash: Some(&hash),
                    last_synced_at: Some(&now_utc_str),
                    sync_status: "synced",
                    last_error: None,
                },
            )
        })?;
        crate::logging::log_event(
            log::Level::Info,
            "obsidian_note_synced",
            &[("paper_id", paper_id)],
        );
        Ok(())
    }

    /// Schedule a debounced sync (1–2 s) after an annotation/note/excerpt
    /// change. Coalesces bursts per paper; returns status immediately.
    pub fn notify_change(self: &Arc<Self>, paper_id: &str) -> Result<ObsidianNoteStatus, AppError> {
        validate_paper_id(paper_id)?;
        self.db
            .with_conn(|conn| load_render_input(conn, paper_id))?;
        let token = self.counter.fetch_add(1, Ordering::SeqCst);
        self.pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(paper_id.to_string(), token);
        let service = Arc::clone(self);
        let id = paper_id.to_string();
        let delay = self.debounce;
        std::thread::spawn(move || {
            std::thread::sleep(delay);
            let should_run = {
                let mut pending = service
                    .pending
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                if pending.get(&id).copied() == Some(token) {
                    pending.remove(&id);
                    true
                } else {
                    false
                }
            };
            if !should_run {
                return;
            }
            service.begin_saving(&id);
            let result = service.perform_sync(&id, false);
            service.end_saving(&id);
            if let Err(err) = result {
                crate::logging::log_event(
                    log::Level::Error,
                    "obsidian_debounced_sync_failed",
                    &[("paper_id", &id), ("error_kind", err.kind.as_str())],
                );
            }
        });
        self.status(paper_id)
    }

    /// Force the pending debounce to flush now (paper switch/blur/exit). If
    /// nothing is pending this is a no-op and returns the current status.
    pub fn flush(
        &self,
        paper_id: &str,
        confirm_create_folder: bool,
    ) -> Result<ObsidianNoteStatus, AppError> {
        validate_paper_id(paper_id)?;
        let had_pending = self
            .pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(paper_id)
            .is_some();
        let was_saving = self.is_saving(paper_id);
        if had_pending || was_saving {
            self.begin_saving(paper_id);
            let result = self.perform_sync(paper_id, confirm_create_folder);
            self.end_saving(paper_id);
            result?;
        }
        self.status(paper_id)
    }

    /// Manual immediate sync, regardless of pending debounce.
    pub fn sync_now(
        &self,
        paper_id: &str,
        confirm_create_folder: bool,
    ) -> Result<ObsidianNoteStatus, AppError> {
        validate_paper_id(paper_id)?;
        self.pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(paper_id);
        self.begin_saving(paper_id);
        let result = self.perform_sync(paper_id, confirm_create_folder);
        self.end_saving(paper_id);
        result?;
        self.status(paper_id)
    }

    /// Explicit user action to recreate a note that was deleted in Obsidian.
    /// Never called automatically from sync paths.
    pub fn recreate_note(&self, paper_id: &str) -> Result<ObsidianNoteStatus, AppError> {
        validate_paper_id(paper_id)?;
        let effective = self.effective_settings()?;
        let vault = validation::validate_vault_root(&effective.vault_root)?;
        let folder = validation::validate_note_folder(&vault, &effective.note_folder)?;
        let row = self
            .db
            .with_conn(|conn| load_row(conn, paper_id))?
            .ok_or_else(|| AppError::not_found("尚未创建 Paper Note").with_field("paperId"))?;
        if row.sync_status != "paused_deleted" {
            return Err(AppError::conflict("只有已删除的笔记需要显式重新创建"));
        }
        if !is_safe_stored_relative(&row.note_relative_path, &folder.relative) {
            return Err(AppError::vault_invalid("存储的笔记路径无效"));
        }
        let target = vault.root.join(&row.note_relative_path);
        if target.exists() {
            return Err(AppError::conflict(
                "笔记文件已存在，已取消重新创建以避免覆盖",
            ));
        }
        self.db.with_conn(|conn| {
            conn.execute(
                "UPDATE paper_notes
                 SET last_written_hash = NULL, sync_status = 'pending', last_error = NULL
                 WHERE paper_id = ?1",
                [paper_id],
            )
            .map_err(|e| AppError::from_sqlite("failed to reset deleted note state", &e))?;
            Ok(())
        })?;
        self.sync_now(paper_id, false)
    }

    fn conflict_context(
        &self,
        paper_id: &str,
    ) -> Result<
        (
            EffectiveObsidianSettings,
            validation::ValidatedVault,
            validation::ValidatedFolder,
            PaperNoteRow,
            PathBuf,
            RenderInput,
        ),
        AppError,
    > {
        validate_paper_id(paper_id)?;
        let effective = self.effective_settings()?;
        let vault = validation::validate_vault_root(&effective.vault_root)?;
        let folder = validation::validate_note_folder(&vault, &effective.note_folder)?;
        if !folder.exists {
            return Err(
                AppError::vault_invalid("目标文件夹不存在，无法处理冲突").with_field("noteFolder")
            );
        }
        let row = self
            .db
            .with_conn(|conn| load_row(conn, paper_id))?
            .ok_or_else(|| AppError::not_found("尚未创建 Paper Note").with_field("paperId"))?;
        let vault_root_str = vault.root.to_string_lossy().into_owned();
        if row.vault_root != vault_root_str
            || !is_safe_stored_relative(&row.note_relative_path, &folder.relative)
        {
            return Err(
                AppError::conflict("笔记尚未在当前 Vault 或文件夹中同步，请先立即同步")
                    .with_action("sync_now"),
            );
        }
        if row.sync_status != "conflict" {
            return Err(AppError::conflict("当前没有待处理的笔记冲突"));
        }
        let target = vault.root.join(&row.note_relative_path);
        let data = self.db.with_conn(|conn| load_render_input(conn, paper_id))?;
        Ok((effective, vault, folder, row, target, data))
    }

    fn set_conflict_row(
        &self,
        paper_id: &str,
        last_written_hash: Option<&str>,
        sync_status: &str,
        last_error: Option<&str>,
        last_synced_at: Option<&str>,
    ) -> Result<(), AppError> {
        self.db.with_conn(|conn| {
            if last_synced_at.is_some() {
                conn.execute(
                    "UPDATE paper_notes
                     SET last_written_hash = ?2, sync_status = ?3, last_error = ?4, last_synced_at = ?5
                     WHERE paper_id = ?1",
                    params![paper_id, last_written_hash, sync_status, last_error, last_synced_at],
                )
                .map_err(|e| AppError::from_sqlite("failed to update conflict state", &e))?;
            } else {
                conn.execute(
                    "UPDATE paper_notes
                     SET last_written_hash = ?2, sync_status = ?3, last_error = ?4
                     WHERE paper_id = ?1",
                    params![paper_id, last_written_hash, sync_status, last_error],
                )
                .map_err(|e| AppError::from_sqlite("failed to update conflict state", &e))?;
            }
            Ok(())
        })
    }

    /// Resolve an externally-modified/iCloud-conflicted Paper Note with one of
    /// the three explicit user choices. Never called from automatic sync paths.
    pub fn resolve_conflict(
        &self,
        paper_id: &str,
        resolution: ConflictResolution,
    ) -> Result<ObsidianConflictResolutionResult, AppError> {
        match resolution {
            ConflictResolution::PauseManual => {
                self.conflict_context(paper_id)?;
                let message = format!(
                    "{MANUAL_MERGE_PREFIX}。请在 Obsidian 中手动合并，完成后重新检查或恢复同步"
                );
                self.db.with_conn(|conn| {
                    update_row_status(conn, paper_id, "conflict", Some(&message))
                })?;
                let status = self.status(paper_id)?;
                Ok(ObsidianConflictResolutionResult {
                    status,
                    resolution,
                    conflict_copy_path: None,
                    message: message.to_string(),
                })
            }
            ConflictResolution::OverwriteObsidian => {
                let (effective, vault, folder, _row, target, data) =
                    self.conflict_context(paper_id)?;
                let vault_root_str = vault.root.to_string_lossy().into_owned();
                let lock_key = format!("folder:{}:{}", vault_root_str, folder.relative);
                self.with_lock(lock_key, || -> Result<(), AppError> {
                    if !target.is_file() {
                        return Err(AppError::conflict(
                            "笔记文件已不存在，无法覆盖；请重新检查同步状态",
                        ));
                    }
                    let existing_bytes = read_coordinated(self.platform.as_ref(), &target)?;
                    let existing_string = String::from_utf8(existing_bytes).map_err(|_| {
                        AppError::conflict("现有笔记不是有效的 UTF-8 文本，已暂停同步")
                    })?;
                    let now_utc = OffsetDateTime::now_utc();
                    let offset = current_utc_offset();
                    let now_local = render::format_local_datetime(now_utc, offset);
                    let options = effective.template_options.render_options();
                    let final_content = render::render_note(
                        &data,
                        Some(&existing_string),
                        &now_local,
                        offset,
                        &options,
                    )?;
                    self.platform.coordinate_write(&target, true, &mut || {
                        platform_fs::write_atomic(&target, final_content.as_bytes())
                    })?;
                    self.platform.resolve_unresolved_conflicts(&target)?;
                    let hash = sha256_hex(final_content.as_bytes());
                    let now_utc_str = clock::format_utc_millis(now_utc);
                    self.set_conflict_row(
                        paper_id,
                        Some(&hash),
                        "synced",
                        None,
                        Some(&now_utc_str),
                    )?;
                    crate::logging::log_event(
                        log::Level::Info,
                        "obsidian_conflict_resolved",
                        &[
                            ("paper_id", paper_id),
                            ("resolution", resolution.as_str()),
                        ],
                    );
                    Ok(())
                })?;
                let status = self.status(paper_id)?;
                Ok(ObsidianConflictResolutionResult {
                    status,
                    resolution,
                    conflict_copy_path: None,
                    message: "已用应用当前版本覆盖 Obsidian 笔记并更新基线，已恢复同步".to_string(),
                })
            }
            ConflictResolution::SaveConflictCopy => {
                let (effective, vault, folder, _row, target, data) =
                    self.conflict_context(paper_id)?;
                let vault_root_str = vault.root.to_string_lossy().into_owned();
                let lock_key = format!("folder:{}:{}", vault_root_str, folder.relative);
                let copy_relative = self.with_lock(lock_key, || -> Result<String, AppError> {
                    if !target.is_file() {
                        return Err(AppError::conflict(
                            "笔记文件已不存在，无法另存冲突副本；请重新检查同步状态",
                        ));
                    }
                    let existing_bytes = read_coordinated(self.platform.as_ref(), &target)?;
                    let existing_string = String::from_utf8(existing_bytes.clone()).map_err(
                        |_| AppError::conflict("现有笔记不是有效的 UTF-8 文本，已暂停同步"),
                    )?;
                    let now_utc = OffsetDateTime::now_utc();
                    let offset = current_utc_offset();
                    let now_local = render::format_local_datetime(now_utc, offset);
                    let options = effective.template_options.render_options();
                    let app_version = render::render_note(
                        &data,
                        Some(&existing_string),
                        &now_local,
                        offset,
                        &options,
                    )?;
                    let note_name = target
                        .file_name()
                        .and_then(|value| value.to_str())
                        .ok_or_else(|| AppError::internal("invalid note filename"))?;
                    let timestamp = render::format_conflict_timestamp(now_utc, offset);
                    let mut chosen: Option<(String, PathBuf)> = None;
                    for index in 1..=10_000u32 {
                        let candidate_name =
                            filename::conflict_copy_filename(note_name, &timestamp, index);
                        let candidate_path = folder.path.join(&candidate_name);
                        if !candidate_path.exists() {
                            chosen = Some((candidate_name, candidate_path));
                            break;
                        }
                    }
                    let (copy_name, copy_path) = chosen.ok_or_else(|| {
                        AppError::conflict("冲突副本过多，无法生成唯一文件名，请手动处理")
                    })?;
                    self.platform.coordinate_write(&copy_path, false, &mut || {
                        platform_fs::write_atomic(&copy_path, app_version.as_bytes())
                    })?;
                    // Adopt the current Obsidian note as the baseline so the
                    // following sync only updates the managed region while
                    // preserving external content.
                    let current_hash = sha256_hex(&existing_bytes);
                    self.set_conflict_row(paper_id, Some(&current_hash), "pending", None, None)?;
                    self.platform.resolve_unresolved_conflicts(&target)?;
                    crate::logging::log_event(
                        log::Level::Info,
                        "obsidian_conflict_resolved",
                        &[
                            ("paper_id", paper_id),
                            ("resolution", resolution.as_str()),
                        ],
                    );
                    Ok(format!("{}/{}", folder.relative, copy_name))
                })?;
                let status = self.sync_now(paper_id, false)?;
                let message = if status.status == NoteSyncState::Synced {
                    format!("已将应用版本另存为冲突副本：{copy_relative}，并恢复同步")
                } else {
                    format!(
                        "已将应用版本另存为冲突副本：{copy_relative}；恢复同步结果：{}",
                        status
                            .error_message
                            .clone()
                            .unwrap_or_else(|| status.status.label().to_string())
                    )
                };
                Ok(ObsidianConflictResolutionResult {
                    status,
                    resolution,
                    conflict_copy_path: Some(copy_relative),
                    message,
                })
            }
        }
    }

    /// Re-read the note and NSFileVersion state without overwriting anything.
    pub fn conflict_recheck(&self, paper_id: &str) -> Result<ObsidianNoteStatus, AppError> {
        validate_paper_id(paper_id)?;
        let effective = self.effective_settings()?;
        let row = self
            .db
            .with_conn(|conn| load_row(conn, paper_id))?
            .ok_or_else(|| AppError::not_found("尚未创建 Paper Note").with_field("paperId"))?;
        if row.sync_status != "conflict" {
            return self.status(paper_id);
        }
        let vault = validation::validate_vault_root(&effective.vault_root)?;
        let folder = validation::validate_note_folder(&vault, &effective.note_folder)?;
        let vault_root_str = vault.root.to_string_lossy().into_owned();
        if row.vault_root != vault_root_str
            || !is_safe_stored_relative(&row.note_relative_path, &folder.relative)
        {
            return self.status(paper_id);
        }
        let target = vault.root.join(&row.note_relative_path);
        if !target.is_file() {
            let message = "笔记已删除，已暂停同步；请在确认后显式重新创建";
            self.set_status_for_existing(paper_id, "paused_deleted", message)?;
            return self.status(paper_id);
        }
        let bytes = read_coordinated(self.platform.as_ref(), &target)?;
        let unresolved = self.platform.unresolved_conflicts(&target)?;
        let current_hash = sha256_hex(&bytes);
        let baseline = row.last_written_hash.as_deref();
        let was_manual = row
            .last_error
            .as_deref()
            .is_some_and(|message| message.starts_with(MANUAL_MERGE_PREFIX));
        if unresolved > 0 || baseline != Some(current_hash.as_str()) {
            let message = if was_manual {
                format!(
                    "{MANUAL_MERGE_PREFIX}：仍检测到外部修改或未解决 iCloud 冲突版本，请继续手动合并后点击恢复同步"
                )
            } else if unresolved > 0 {
                "重新检查：仍检测到 iCloud 未解决冲突版本，已暂停同步".to_string()
            } else {
                "重新检查：仍检测到外部修改，已暂停同步".to_string()
            };
            self.set_status_for_existing(paper_id, "conflict", &message)?;
            return self.status(paper_id);
        }
        self.set_conflict_row(paper_id, Some(&current_hash), "pending", None, None)?;
        self.sync_now(paper_id, false)
    }

    /// Resume sync after manual merge: accept the current Obsidian note as the
    /// new baseline, clear unresolved iCloud versions, then sync the managed
    /// region while preserving external content.
    pub fn conflict_resume(&self, paper_id: &str) -> Result<ObsidianNoteStatus, AppError> {
        let (_effective, vault, folder, _row, target, _data) = self.conflict_context(paper_id)?;
        let vault_root_str = vault.root.to_string_lossy().into_owned();
        let lock_key = format!("folder:{}:{}", vault_root_str, folder.relative);
        self.with_lock(lock_key, || -> Result<(), AppError> {
            if !target.is_file() {
                return Err(AppError::conflict(
                    "笔记文件已不存在，无法恢复同步；请重新检查同步状态",
                ));
            }
            let bytes = read_coordinated(self.platform.as_ref(), &target)?;
            self.platform.resolve_unresolved_conflicts(&target)?;
            let current_hash = sha256_hex(&bytes);
            self.set_conflict_row(paper_id, Some(&current_hash), "pending", None, None)?;
            Ok(())
        })?;
        self.sync_now(paper_id, false)
    }

    /// Open the linked Paper Note in Obsidian via `obsidian://open` URI.
    pub fn open_note(&self, paper_id: &str) -> Result<ObsidianOpenResult, AppError> {
        validate_paper_id(paper_id)?;
        let effective = self.effective_settings()?;
        let validation_result =
            validation::evaluate_config(&effective.vault_root, &effective.note_folder, None);
        let canonical_root = validation_result
            .canonical_vault_root
            .clone()
            .ok_or_else(|| AppError::vault_invalid(validation_result.message.clone()))?;
        let vault_name = validation_result
            .vault_name
            .clone()
            .unwrap_or_else(|| "Obsidian".to_string());
        let row = self
            .db
            .with_conn(|conn| load_row(conn, paper_id))?
            .ok_or_else(|| AppError::not_found("尚未同步 Paper Note"))?;
        let normalized_folder = validation::normalize_relative_folder(&effective.note_folder).ok();
        let same_location = row.vault_root == canonical_root
            && normalized_folder
                .as_deref()
                .is_some_and(|folder| is_safe_stored_relative(&row.note_relative_path, folder));
        if !same_location {
            return Err(AppError::not_found(
                "笔记尚未在当前 Vault 或文件夹中同步，请先立即同步",
            ));
        }
        let target = Path::new(&canonical_root).join(&row.note_relative_path);
        if !target.is_file() {
            return Err(AppError::not_found("Paper Note 文件不存在，请先同步"));
        }
        let url = build_open_url(&vault_name, &row.note_relative_path);
        self.platform.open_url(&url)?;
        Ok(ObsidianOpenResult { url, opened: true })
    }

    /// Forget in-memory debounce/status bookkeeping for a Paper that is being
    /// deleted. Never touches any file in the Obsidian vault.
    pub fn forget_paper(&self, paper_id: &str) {
        self.pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(paper_id);
    }

    /// Flush all pending/saving papers. Used on application exit.
    pub fn flush_all(&self) {
        let mut ids: HashSet<String> = self
            .pending
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .keys()
            .cloned()
            .collect();
        ids.extend(
            self.saving
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .iter()
                .cloned(),
        );
        for paper_id in ids {
            if let Err(err) = self.flush(&paper_id, false) {
                crate::logging::log_event(
                    log::Level::Error,
                    "obsidian_exit_flush_failed",
                    &[("paper_id", &paper_id), ("error_kind", err.kind.as_str())],
                );
            }
        }
    }
}

/// Adjust `note_folder` in snapshot after update? Kept for future callers.
pub fn snapshot_for_home(
    conn: &Connection,
    home: &Path,
) -> Result<ObsidianSettingsSnapshot, AppError> {
    settings::snapshot_with_home(conn, home)
}
