//! Obsidian settings: vault root, relative note folder, registered vault
//! discovery, and realtime validation. Stored in SQLite `settings` with
//! defaults resolved from the user's home directory (never hardcoded `/Users`).

use crate::error::AppError;
use crate::obsidian::render::TemplateOptions;
use crate::obsidian::validation::{self, ObsidianValidation};
use crate::settings;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::Path;

pub const KEY_OBSIDIAN: &str = "obsidian";
pub const DEFAULT_NOTE_FOLDER: &str = "3.Resources/Papers";
pub const DEFAULT_TEMPLATE_TAG: &str = "paper-reading";
const MAX_TEMPLATE_TAGS: usize = 50;
const MAX_TAG_CHARS: usize = 100;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct StoredObsidianSettings {
    vault_root: Option<String>,
    note_folder: Option<String>,
    template_options: TemplateOptions,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectiveObsidianSettings {
    pub vault_root: String,
    pub note_folder: String,
    pub template_options: TemplateOptions,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RegisteredVault {
    pub id: String,
    pub name: String,
    pub path: String,
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ObsidianGlobalSyncStatus {
    /// Same status vocabulary as the reader sync capsule:
    /// `pending|synced|error|conflict|paused_deleted`.
    pub status: String,
    pub linked_note_count: u32,
    pub synced_count: u32,
    pub pending_count: u32,
    pub error_count: u32,
    pub conflict_count: u32,
    pub paused_deleted_count: u32,
    pub last_synced_at: Option<String>,
    pub error_message: Option<String>,
    pub primary_paper_id: Option<String>,
    pub primary_note_relative_path: Option<String>,
    pub can_open_in_obsidian: bool,
    pub needs_folder_creation: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ObsidianSettingsSnapshot {
    pub vault_root: String,
    pub vault_name: String,
    pub note_folder: String,
    pub registered_vaults: Vec<RegisteredVault>,
    pub validation: ObsidianValidation,
    pub template_options: TemplateOptions,
    pub linked_note_count: u32,
    pub global_sync: ObsidianGlobalSyncStatus,
    /// True only when the user explicitly saved Obsidian vault/folder
    /// settings; the valid default titan path alone does not count.
    pub configured: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ObsidianSettingsInput {
    pub vault_root: String,
    pub note_folder: String,
}

fn load_stored(conn: &Connection) -> Result<StoredObsidianSettings, AppError> {
    Ok(settings::get_json::<StoredObsidianSettings>(conn, KEY_OBSIDIAN)?.unwrap_or_default())
}

/// Effective settings with defaults resolved from `home`.
pub fn load_effective(
    conn: &Connection,
    home: &Path,
) -> Result<EffectiveObsidianSettings, AppError> {
    let stored = load_stored(conn)?;
    let vault_root = stored.vault_root.unwrap_or_else(|| {
        validation::default_vault_root_for_home(home)
            .to_string_lossy()
            .into_owned()
    });
    let note_folder = stored
        .note_folder
        .unwrap_or_else(|| DEFAULT_NOTE_FOLDER.to_string());
    let template_options =
        normalize_template_options(stored.template_options).unwrap_or_default();
    Ok(EffectiveObsidianSettings {
        vault_root,
        note_folder,
        template_options,
    })
}

fn validate_template_tag(tag: &str) -> Result<(), AppError> {
    let invalid = || {
        AppError::validation(format!(
            "标签无效：{tag}（仅允许字母、数字、_、-、/，不能含空格或其他符号，且需至少包含一个字母）"
        ))
        .with_field("extraTags")
    };
    if tag.is_empty() || tag.chars().count() > MAX_TAG_CHARS {
        return Err(invalid());
    }
    if tag.starts_with('/') || tag.ends_with('/') || tag.contains("//") {
        return Err(invalid());
    }
    let mut has_alpha = false;
    for ch in tag.chars() {
        if ch.is_alphabetic() {
            has_alpha = true;
        } else if !(ch.is_numeric() || matches!(ch, '_' | '-' | '/')) {
            return Err(invalid());
        }
    }
    if !has_alpha {
        return Err(invalid());
    }
    Ok(())
}

/// Normalize user-provided extra tags: strip leading `#`/whitespace, validate
/// Obsidian tag characters, deduplicate case-insensitively, and always include
/// the default `paper-reading` tag first.
pub fn normalize_extra_tags(raw: Vec<String>) -> Result<Vec<String>, AppError> {
    let mut cleaned: Vec<String> = Vec::new();
    for item in raw {
        let trimmed = item.trim();
        let without_hash = trimmed.trim_start_matches('#').trim();
        if without_hash.is_empty() {
            continue;
        }
        validate_template_tag(without_hash)?;
        cleaned.push(without_hash.to_string());
    }
    if cleaned.len() > MAX_TEMPLATE_TAGS {
        return Err(AppError::validation(format!(
            "额外标签最多 {MAX_TEMPLATE_TAGS} 个"
        ))
        .with_field("extraTags"));
    }
    let mut out: Vec<String> = vec![DEFAULT_TEMPLATE_TAG.to_string()];
    let mut seen: HashSet<String> = HashSet::new();
    seen.insert(DEFAULT_TEMPLATE_TAG.to_string());
    for tag in cleaned {
        let key = tag.to_lowercase();
        if seen.insert(key) {
            out.push(tag);
        }
    }
    Ok(out)
}

/// Validate and normalize persisted template options before use or storage.
pub fn normalize_template_options(options: TemplateOptions) -> Result<TemplateOptions, AppError> {
    let extra_tags = normalize_extra_tags(options.extra_tags)?;
    Ok(TemplateOptions {
        title_language: options.title_language,
        include_translation_snapshot: options.include_translation_snapshot,
        extra_tags,
    })
}

fn vault_name_from_path(path: &str) -> String {
    Path::new(path)
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("Obsidian")
        .to_string()
}

/// Read registered vaults from Obsidian's global config
/// (`~/Library/Application Support/obsidian/obsidian.json`). Read-only; parse
/// failures simply yield an empty list because this is a convenience list.
pub fn registered_vaults_from_home(home: &Path) -> Vec<RegisteredVault> {
    let config_path = home
        .join("Library")
        .join("Application Support")
        .join("obsidian")
        .join("obsidian.json");
    let Ok(raw) = std::fs::read_to_string(config_path) else {
        return Vec::new();
    };
    registered_vaults_from_json(&raw)
}

pub fn registered_vaults_from_json(raw: &str) -> Vec<RegisteredVault> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(raw) else {
        return Vec::new();
    };
    let Some(vaults) = value.get("vaults").and_then(|v| v.as_object()) else {
        return Vec::new();
    };
    let mut list = Vec::new();
    for (id, entry) in vaults {
        let Some(path) = entry.get("path").and_then(|value| value.as_str()) else {
            continue;
        };
        if path.trim().is_empty() {
            continue;
        }
        let active = entry
            .get("open")
            .and_then(|value| value.as_bool())
            .unwrap_or(false);
        list.push(RegisteredVault {
            id: id.clone(),
            name: vault_name_from_path(path),
            path: path.to_string(),
            active,
        });
    }
    list.sort_by(|a, b| {
        b.active
            .cmp(&a.active)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    list
}

fn same_vault_path(a: &str, b: &str) -> bool {
    let normalize = |raw: &str| {
        std::fs::canonicalize(raw)
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_else(|_| raw.trim_end_matches('/').to_string())
    };
    normalize(a) == normalize(b)
}

fn stored_note_in_folder(relative: &str, folder_relative: &str) -> bool {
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
    Path::new(relative)
        .parent()
        .map(|parent| parent.to_string_lossy().replace('\\', "/"))
        .unwrap_or_default()
        .trim_matches('/')
        == folder_relative
}

/// Aggregate sync status across all linked Paper Notes for Settings. Uses the
/// same status vocabulary as the reader sync capsule.
pub fn build_global_sync_status(
    conn: &Connection,
    effective: &EffectiveObsidianSettings,
    validation_result: &ObsidianValidation,
) -> Result<ObsidianGlobalSyncStatus, AppError> {
    struct Row {
        paper_id: String,
        note_relative_path: String,
        last_synced_at: Option<String>,
        sync_status: String,
        last_error: Option<String>,
        vault_root: String,
    }
    let mut stmt = conn
        .prepare(
            "SELECT paper_id, note_relative_path, last_synced_at, sync_status, last_error, vault_root
             FROM paper_notes
             ORDER BY COALESCE(last_synced_at, '') DESC, paper_id ASC",
        )
        .map_err(|e| AppError::from_sqlite("failed to prepare global sync status query", &e))?;
    let rows = stmt
        .query_map([], |row| {
            Ok(Row {
                paper_id: row.get(0)?,
                note_relative_path: row.get(1)?,
                last_synced_at: row.get(2)?,
                sync_status: row.get(3)?,
                last_error: row.get(4)?,
                vault_root: row.get(5)?,
            })
        })
        .map_err(|e| AppError::from_sqlite("failed to query global sync status", &e))?;
    let mut rows_vec = Vec::new();
    for row in rows {
        rows_vec.push(row.map_err(|e| AppError::from_sqlite("failed to read global sync row", &e))?);
    }

    let mut synced_count = 0u32;
    let mut pending_count = 0u32;
    let mut error_count = 0u32;
    let mut conflict_count = 0u32;
    let mut paused_deleted_count = 0u32;
    let mut last_synced_at: Option<String> = None;
    let mut conflict_error: Option<String> = None;
    let mut deleted_error: Option<String> = None;
    let mut row_error: Option<String> = None;
    let folder_relative = validation::normalize_relative_folder(&effective.note_folder).ok();
    let canonical_vault = validation_result.canonical_vault_root.as_deref();
    let mut primary: Option<(String, String)> = None;

    for row in &rows_vec {
        match row.sync_status.as_str() {
            "synced" => synced_count += 1,
            "error" => {
                error_count += 1;
                if row_error.is_none() {
                    row_error = row.last_error.clone();
                }
            }
            "conflict" => {
                conflict_count += 1;
                if conflict_error.is_none() {
                    conflict_error = row.last_error.clone();
                }
            }
            "paused_deleted" => {
                paused_deleted_count += 1;
                if deleted_error.is_none() {
                    deleted_error = row.last_error.clone();
                }
            }
            _ => pending_count += 1,
        }
        if let Some(ts) = row.last_synced_at.as_deref() {
            if last_synced_at
                .as_deref()
                .is_none_or(|current| ts > current)
            {
                last_synced_at = Some(ts.to_string());
            }
        }
        if primary.is_none()
            && validation_result.ok
            && canonical_vault == Some(row.vault_root.as_str())
            && folder_relative.as_deref().is_some_and(|folder| {
                stored_note_in_folder(&row.note_relative_path, folder)
            })
            && Path::new(&row.vault_root)
                .join(&row.note_relative_path)
                .is_file()
        {
            primary = Some((row.paper_id.clone(), row.note_relative_path.clone()));
        }
    }

    let linked_note_count = rows_vec.len() as u32;
    let needs_folder_creation =
        validation_result.status == validation::ValidationStatus::NeedsFolderCreation;
    let (status, error_message) = if matches!(
        validation_result.status,
        validation::ValidationStatus::Invalid | validation::ValidationStatus::NeedsFolderCreation
    ) {
        ("error".to_string(), Some(validation_result.message.clone()))
    } else if conflict_count > 0 {
        (
            "conflict".to_string(),
            conflict_error.or_else(|| Some("存在与 Obsidian 冲突的笔记".to_string())),
        )
    } else if paused_deleted_count > 0 {
        (
            "paused_deleted".to_string(),
            deleted_error.or_else(|| Some("存在已暂停同步的已删除笔记".to_string())),
        )
    } else if error_count > 0 {
        (
            "error".to_string(),
            row_error.or_else(|| Some("部分笔记同步失败".to_string())),
        )
    } else if linked_note_count == 0 || pending_count > 0 {
        ("pending".to_string(), None)
    } else {
        ("synced".to_string(), None)
    };
    Ok(ObsidianGlobalSyncStatus {
        status,
        linked_note_count,
        synced_count,
        pending_count,
        error_count,
        conflict_count,
        paused_deleted_count,
        last_synced_at,
        error_message,
        can_open_in_obsidian: primary.is_some() && validation_result.ok,
        primary_paper_id: primary.as_ref().map(|(paper_id, _)| paper_id.clone()),
        primary_note_relative_path: primary.map(|(_, path)| path),
        needs_folder_creation,
    })
}

pub fn snapshot_with_home(
    conn: &Connection,
    home: &Path,
) -> Result<ObsidianSettingsSnapshot, AppError> {
    let stored = load_stored(conn)?;
    let configured = stored.vault_root.is_some() && stored.note_folder.is_some();
    let effective = load_effective(conn, home)?;
    let validation_result =
        validation::evaluate_config(&effective.vault_root, &effective.note_folder, None);
    let vault_name = validation_result
        .vault_name
        .clone()
        .unwrap_or_else(|| vault_name_from_path(&effective.vault_root));
    let mut registered = registered_vaults_from_home(home);
    if !registered
        .iter()
        .any(|vault| same_vault_path(&vault.path, &effective.vault_root))
    {
        registered.insert(
            0,
            RegisteredVault {
                id: "current".to_string(),
                name: vault_name.clone(),
                path: effective.vault_root.clone(),
                active: true,
            },
        );
    }
    let linked_note_count: i64 = conn
        .query_row("SELECT COUNT(*) FROM paper_notes", [], |row| row.get(0))
        .map_err(|e| AppError::from_sqlite("failed to count linked notes", &e))?;
    let global_sync = build_global_sync_status(conn, &effective, &validation_result)?;
    Ok(ObsidianSettingsSnapshot {
        vault_root: effective.vault_root,
        vault_name,
        note_folder: effective.note_folder,
        registered_vaults: registered,
        validation: validation_result,
        template_options: effective.template_options,
        linked_note_count: linked_note_count.max(0) as u32,
        global_sync,
        configured,
    })
}

/// Validate a proposed configuration without persisting it (realtime UI).
pub fn validate_input(input: &ObsidianSettingsInput) -> ObsidianValidation {
    validation::evaluate_config(&input.vault_root, &input.note_folder, None)
}

/// Validate and persist settings. Missing target folders are allowed (they are
/// only created after explicit confirmation on first write). Invalid vaults or
/// blocked/escaping folder paths are rejected without changing stored values.
pub fn update_with_home(
    conn: &Connection,
    home: &Path,
    input: ObsidianSettingsInput,
) -> Result<ObsidianSettingsSnapshot, AppError> {
    let vault_root = input.vault_root.trim().to_string();
    let vault = validation::validate_vault_root(&vault_root)?;
    let folder = validation::validate_note_folder(&vault, &input.note_folder)?;
    let mut stored = load_stored(conn)?;
    stored.vault_root = Some(vault.root.to_string_lossy().into_owned());
    stored.note_folder = Some(folder.relative);
    settings::set_json(conn, KEY_OBSIDIAN, &stored)?;
    snapshot_with_home(conn, home)
}

/// Validate, normalize, and persist template options without changing the
/// vault/folder settings.
pub fn update_template_options_with_home(
    conn: &Connection,
    home: &Path,
    options: TemplateOptions,
) -> Result<ObsidianSettingsSnapshot, AppError> {
    let normalized = normalize_template_options(options)?;
    let mut stored = load_stored(conn)?;
    stored.template_options = normalized;
    settings::set_json(conn, KEY_OBSIDIAN, &stored)?;
    snapshot_with_home(conn, home)
}
