//! Obsidian settings: vault root, relative note folder, registered vault
//! discovery, and realtime validation. Stored in SQLite `settings` with
//! defaults resolved from the user's home directory (never hardcoded `/Users`).

use crate::error::AppError;
use crate::obsidian::render::TemplateOptions;
use crate::obsidian::validation::{self, ObsidianValidation, ValidationStatus};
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
pub struct ObsidianSettingsSnapshot {
    pub vault_root: String,
    pub vault_name: String,
    pub note_folder: String,
    pub registered_vaults: Vec<RegisteredVault>,
    pub validation: ObsidianValidation,
    pub template_options: TemplateOptions,
    pub linked_note_count: u32,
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

pub fn snapshot_with_home(
    conn: &Connection,
    home: &Path,
) -> Result<ObsidianSettingsSnapshot, AppError> {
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
    Ok(ObsidianSettingsSnapshot {
        vault_root: effective.vault_root,
        vault_name,
        note_folder: effective.note_folder,
        registered_vaults: registered,
        validation: validation_result,
        template_options: effective.template_options,
        linked_note_count: linked_note_count.max(0) as u32,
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

pub fn is_needs_folder_creation(validation: &ObsidianValidation) -> bool {
    validation.status == ValidationStatus::NeedsFolderCreation
}
