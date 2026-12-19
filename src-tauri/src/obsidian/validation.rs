//! Vault and target-folder validation (spec §3.7, §7.1).
//!
//! Validation never mutates the vault. Missing target folders are reported as
//! `exists = false`; creation only happens after explicit user confirmation in
//! the sync path.

use crate::error::AppError;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const BLOCKED_FOLDER_COMPONENTS: &[&str] = &[
    ".obsidian",
    ".trash",
    ".git",
    ".smart-env",
    ".claude",
    "cubox",
    "obsidian_wecom",
    "obsidian-weread-plugin",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatedVault {
    pub root: PathBuf,
    pub name: String,
    pub icloud: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatedFolder {
    pub relative: String,
    pub path: PathBuf,
    pub exists: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ValidationStatus {
    Valid,
    NeedsFolderCreation,
    Invalid,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ObsidianValidation {
    pub status: ValidationStatus,
    pub ok: bool,
    pub message: String,
    pub icon: String,
    pub canonical_vault_root: Option<String>,
    pub vault_name: Option<String>,
    pub folder_exists: bool,
    pub sample_note_path: Option<String>,
}

impl ObsidianValidation {
    fn invalid(message: impl Into<String>) -> Self {
        Self {
            status: ValidationStatus::Invalid,
            ok: false,
            message: message.into(),
            icon: "error".to_string(),
            canonical_vault_root: None,
            vault_name: None,
            folder_exists: false,
            sample_note_path: None,
        }
    }
}

fn vault_invalid(message: impl Into<String>, field: &'static str) -> AppError {
    AppError::vault_invalid(message).with_field(field)
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

pub fn default_vault_root_for_home(home: &Path) -> PathBuf {
    home.join("Library")
        .join("Mobile Documents")
        .join("iCloud~md~obsidian")
        .join("Documents")
        .join("titan")
}

pub fn default_vault_root() -> PathBuf {
    home_dir()
        .map(|home| default_vault_root_for_home(&home))
        .unwrap_or_else(|| PathBuf::from("titan"))
}

pub fn is_icloud_path(path: &Path) -> bool {
    let raw = path.to_string_lossy();
    raw.contains("Library/Mobile Documents/iCloud~md~obsidian")
        || raw.contains("Library/Mobile Documents/com~apple~CloudDocs")
}

fn dir_is_writable(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_dir() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o222 == 0 {
            return false;
        }
    }
    !meta.permissions().readonly()
}

/// Validate an Obsidian vault root. Returns the canonical root on success.
pub fn validate_vault_root(raw: impl AsRef<Path>) -> Result<ValidatedVault, AppError> {
    let path = raw.as_ref();
    if path.as_os_str().is_empty() {
        return Err(vault_invalid("Vault 路径不能为空", "vaultRoot"));
    }
    let meta = std::fs::metadata(path)
        .map_err(|_| vault_invalid("Vault 文件夹不存在或无法访问", "vaultRoot"))?;
    if !meta.is_dir() {
        return Err(vault_invalid("Vault 路径不是文件夹", "vaultRoot"));
    }
    let root = std::fs::canonicalize(path)
        .map_err(|_| vault_invalid("无法规范化 Vault 路径", "vaultRoot"))?;
    if !root.join(".obsidian").is_dir() {
        return Err(vault_invalid(
            "所选文件夹不包含 .obsidian/，不是已初始化的 Obsidian Vault",
            "vaultRoot",
        ));
    }
    if !dir_is_writable(&root) {
        return Err(vault_invalid("Vault 文件夹不可写，请检查权限", "vaultRoot"));
    }
    let name = root
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("vault")
        .to_string();
    Ok(ValidatedVault {
        icloud: is_icloud_path(&root),
        root,
        name,
    })
}

pub(crate) fn normalize_relative_folder(raw: &str) -> Result<String, AppError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(vault_invalid("目标文件夹不能为空", "noteFolder"));
    }
    let normalized_sep = trimmed.replace('\\', "/");
    if normalized_sep.starts_with('/') {
        return Err(vault_invalid(
            "目标文件夹必须是 Vault 内的相对路径，不能是绝对路径",
            "noteFolder",
        ));
    }
    // Windows drive-letter style absolute paths are rejected too.
    let bytes = normalized_sep.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err(vault_invalid(
            "目标文件夹必须是相对路径，不能包含盘符",
            "noteFolder",
        ));
    }

    let mut segments: Vec<String> = Vec::new();
    for segment in normalized_sep.split('/') {
        if segment.is_empty() || segment == "." {
            continue;
        }
        if segment == ".." {
            return Err(vault_invalid(
                "目标文件夹不能包含 .. 路径片段",
                "noteFolder",
            ));
        }
        if segment.contains('\u{0}') {
            return Err(vault_invalid("目标文件夹包含非法字符", "noteFolder"));
        }
        let lower = segment.to_lowercase();
        if BLOCKED_FOLDER_COMPONENTS
            .iter()
            .any(|blocked| *blocked == lower)
        {
            return Err(vault_invalid(
                format!("目标文件夹不能位于受保护或同步目录中：{segment}"),
                "noteFolder",
            ));
        }
        segments.push(segment.to_string());
    }
    if segments.is_empty() {
        return Err(vault_invalid(
            "目标文件夹不能是 Vault 根目录本身，请选择子文件夹",
            "noteFolder",
        ));
    }
    Ok(segments.join("/"))
}

/// Validate a vault-relative note folder, rejecting blocked folders, absolute
/// paths, `..`, and symlink escapes. A missing folder is valid (`exists=false`).
pub fn validate_note_folder(
    vault: &ValidatedVault,
    raw_relative: &str,
) -> Result<ValidatedFolder, AppError> {
    let relative = normalize_relative_folder(raw_relative)?;
    let candidate = vault.root.join(&relative);

    let existing: Option<PathBuf>;
    let mut probe = candidate.clone();
    loop {
        if probe.exists() {
            existing = Some(probe);
            break;
        }
        match probe.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => {
                probe = parent.to_path_buf();
            }
            _ => {
                existing = None;
                break;
            }
        }
    }

    let exists = candidate.exists();
    if let Some(existing_path) = existing {
        let canonical_existing = std::fs::canonicalize(&existing_path).map_err(|_| {
            vault_invalid(
                "无法规范化目标文件夹路径，可能存在符号链接逃逸",
                "noteFolder",
            )
        })?;
        if !canonical_existing.starts_with(&vault.root) {
            return Err(vault_invalid(
                "目标文件夹通过符号链接逃逸出 Vault，已拒绝",
                "noteFolder",
            ));
        }
        if canonical_existing == vault.root && exists {
            return Err(vault_invalid(
                "目标文件夹不能是 Vault 根目录本身",
                "noteFolder",
            ));
        }
        let meta = std::fs::metadata(&existing_path)
            .map_err(|_| vault_invalid("无法读取目标文件夹状态", "noteFolder"))?;
        if !meta.is_dir() {
            return Err(vault_invalid("目标路径不是文件夹", "noteFolder"));
        }
    } else {
        return Err(vault_invalid("目标文件夹不在 Vault 内", "noteFolder"));
    }

    if exists {
        let meta = std::fs::metadata(&candidate)
            .map_err(|_| vault_invalid("无法读取目标文件夹状态", "noteFolder"))?;
        if !meta.is_dir() {
            return Err(vault_invalid("目标路径不是文件夹", "noteFolder"));
        }
        let canonical_candidate = std::fs::canonicalize(&candidate)
            .map_err(|_| vault_invalid("无法规范化目标文件夹路径", "noteFolder"))?;
        if canonical_candidate == vault.root || !canonical_candidate.starts_with(&vault.root) {
            return Err(vault_invalid(
                "目标文件夹必须位于 Vault 内且不能是根目录",
                "noteFolder",
            ));
        }
    }

    Ok(ValidatedFolder {
        relative,
        path: candidate,
        exists,
    })
}

/// Evaluate a proposed vault/folder pair for settings summary and realtime
/// validation. Never mutates the filesystem.
pub fn evaluate_config(
    vault_root: &str,
    note_folder: &str,
    sample_filename: Option<&str>,
) -> ObsidianValidation {
    let vault = match validate_vault_root(vault_root) {
        Ok(vault) => vault,
        Err(err) => return ObsidianValidation::invalid(err.message),
    };
    let folder = match validate_note_folder(&vault, note_folder) {
        Ok(folder) => folder,
        Err(err) => return ObsidianValidation::invalid(err.message),
    };
    let sample_name = sample_filename.unwrap_or("2026 - Author - Paper Title.md");
    let sample = format!("{}/{}", folder.relative, sample_name);
    let canonical = vault.root.to_string_lossy().into_owned();
    if folder.exists {
        ObsidianValidation {
            status: ValidationStatus::Valid,
            ok: true,
            message: format!(
                "Vault 与目标文件夹有效：{} / {}",
                vault.name, folder.relative
            ),
            icon: "check".to_string(),
            canonical_vault_root: Some(canonical),
            vault_name: Some(vault.name),
            folder_exists: true,
            sample_note_path: Some(sample),
        }
    } else {
        ObsidianValidation {
            status: ValidationStatus::NeedsFolderCreation,
            ok: true,
            message: format!(
                "目标文件夹尚不存在：{}/{}；首次写入前会请求确认后创建",
                vault.name, folder.relative
            ),
            icon: "warning".to_string(),
            canonical_vault_root: Some(canonical),
            vault_name: Some(vault.name),
            folder_exists: false,
            sample_note_path: Some(sample),
        }
    }
}

/// Convert an `evaluate_config` validation to an `AppError` when invalid.
pub fn require_valid_or_create(
    folder: &ValidatedFolder,
    confirm_create: bool,
) -> Result<(), AppError> {
    if !folder.exists && !confirm_create {
        return Err(vault_invalid(
            format!(
                "目标文件夹不存在：{}；首次写入前需要确认创建",
                folder.relative
            ),
            "noteFolder",
        )
        .with_action("confirm_create_folder"));
    }
    Ok(())
}
