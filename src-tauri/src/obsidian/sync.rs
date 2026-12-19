//! Paper Note synchronization service (spec §3.7, §7.5).
//!
//! All rendering, validation, debounce scheduling, external-edit/deletion
//! detection, coordinated atomic writes, and sync status persistence live in
//! Rust. The webview only calls typed `obsidian_*` commands.

use crate::clock;
use crate::db::Database;
use crate::error::{AppError, ErrorKind};
use crate::ids::is_uuid_v7;
use crate::obsidian::filename;
use crate::obsidian::render::{
    self, RenderExcerpt, RenderHighlight, RenderInput, RenderOptions, RenderPaper,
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
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use time::OffsetDateTime;

pub const DEFAULT_DEBOUNCE: Duration = Duration::from_millis(1200);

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
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ObsidianOpenResult {
    pub url: String,
    pub opened: bool,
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

fn validate_paper_id(paper_id: &str) -> Result<(), AppError> {
    if !is_uuid_v7(paper_id) {
        return Err(AppError::validation("paper id 必须是 UUIDv7").with_field("paperId"));
    }
    Ok(())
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
            if name.starts_with('.') || !name.ends_with(".md") {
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
        let note_relative_path = row
            .as_ref()
            .map(|value| value.note_relative_path.clone())
            .or(planned_rel);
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
                if let Some(row) = &row {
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
            NoteSyncState::Conflict | NoteSyncState::PausedDeleted => {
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
            let matches_location = row.as_ref().is_some_and(|row| {
                validation_result.canonical_vault_root.as_deref() == Some(row.vault_root.as_str())
            });
            let file_exists = row.as_ref().is_some_and(|row| {
                validation_result
                    .canonical_vault_root
                    .as_deref()
                    .map(|root| Path::new(root).join(&row.note_relative_path).is_file())
                    .unwrap_or(false)
            });
            matches_location && file_exists && validation_result.ok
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

        Ok(ObsidianNoteStatus {
            paper_id: paper_id.to_string(),
            status,
            vault_name,
            vault_root,
            note_folder: effective.note_folder,
            note_relative_path,
            last_synced_at: row.and_then(|value| value.last_synced_at),
            error_message,
            needs_folder_creation,
            can_open_in_obsidian,
        })
    }

    fn perform_sync(&self, paper_id: &str, confirm_create_folder: bool) -> Result<(), AppError> {
        validate_paper_id(paper_id)?;
        let data = self
            .db
            .with_conn(|conn| load_render_input(conn, paper_id))?;
        let effective = self.effective_settings()?;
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
            self.sync_locked(paper_id, &vault.root, &folder, &data)
        });
        result
    }

    fn sync_locked(
        &self,
        paper_id: &str,
        vault_root: &Path,
        folder: &validation::ValidatedFolder,
        data: &RenderInput,
    ) -> Result<(), AppError> {
        let vault_root_str = vault_root.to_string_lossy().into_owned();
        let existing_row = self.db.with_conn(|conn| load_row(conn, paper_id))?;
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
        let options = RenderOptions::default();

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
        if row.vault_root != canonical_root {
            return Err(AppError::not_found(
                "笔记尚未在当前 Vault 中同步，请先立即同步",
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
