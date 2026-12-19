//! Provider settings use-cases: non-secret config + Keychain key lifecycle,
//! model discovery persistence, task defaults, privacy acknowledgements, and
//! safe deletion semantics.

use crate::clock::now_utc_millis;
use crate::error::AppError;
use crate::ids::{is_uuid_v7, new_uuid_v7};
use crate::jobs::JobRegistry;
use crate::platform::secrets::{provider_account, SecretStore, SecretString};
use crate::providers::privacy::{
    acknowledgement_outdated, acknowledgement_version, build_disclosure, is_acknowledged,
    is_deepseek, is_ollama, requires_disclosure, DisclosureCopy, PrivacyAcknowledgement,
    DEEPSEEK_WARNING, DISCLOSURE_VERSION,
};
use crate::providers::registry::{normalize_base_url, unsupported_kind_error, validate_label};
use crate::providers::types::{
    capabilities_for, Capabilities, ProviderConfig, ProviderConfigInput, ProviderDeleteInput,
    ProviderKind, ProviderPreset, ProviderRuntime, ProviderSaveKeyInput, ProviderTestInput,
    SetTaskDefaultInput, TaskDefault, TaskDefaults, TaskSlot,
};
use crate::settings;
use rusqlite::Connection;
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderPrivacyStatus {
    pub requires_disclosure: bool,
    pub acknowledged: bool,
    pub acknowledgement_outdated: bool,
    pub acknowledged_version: Option<String>,
    pub disclosure: DisclosureCopy,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderSummary {
    pub id: String,
    pub preset: Option<ProviderPreset>,
    pub kind: ProviderKind,
    pub label: String,
    pub base_url: String,
    pub saved: bool,
    pub has_key: bool,
    pub key_hint: Option<String>,
    pub models: Vec<String>,
    pub enabled: bool,
    pub local: bool,
    pub cloud: bool,
    pub deepseek_risk: bool,
    pub risk_notice: Option<String>,
    pub capabilities: Capabilities,
    pub privacy: ProviderPrivacyStatus,
    pub is_preset: bool,
    pub can_delete: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProvidersSnapshot {
    pub providers: Vec<ProviderSummary>,
    pub task_defaults: TaskDefaults,
    pub privacy_acknowledgements: Vec<PrivacyAcknowledgement>,
    pub disclosure_version: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteProviderResult {
    pub provider_id: String,
    pub cleared_defaults: Vec<String>,
    pub cancelled_jobs: Vec<String>,
    pub message: String,
}

pub fn load_stored_providers(conn: &Connection) -> Result<Vec<ProviderConfig>, AppError> {
    Ok(
        settings::get_json::<Vec<ProviderConfig>>(conn, settings::KEY_PROVIDERS)?
            .unwrap_or_default(),
    )
}

pub fn save_stored_providers(
    conn: &Connection,
    providers: &[ProviderConfig],
) -> Result<(), AppError> {
    settings::set_json(conn, settings::KEY_PROVIDERS, &providers)
}

pub fn load_task_defaults(conn: &Connection) -> Result<TaskDefaults, AppError> {
    Ok(settings::get_json::<TaskDefaults>(conn, settings::KEY_TASK_DEFAULTS)?.unwrap_or_default())
}

pub fn save_task_defaults(conn: &Connection, defaults: &TaskDefaults) -> Result<(), AppError> {
    settings::set_json(conn, settings::KEY_TASK_DEFAULTS, defaults)
}

pub fn load_privacy_acknowledgements(
    conn: &Connection,
) -> Result<Vec<PrivacyAcknowledgement>, AppError> {
    Ok(settings::get_json::<Vec<PrivacyAcknowledgement>>(
        conn,
        settings::KEY_PRIVACY_ACKNOWLEDGEMENTS,
    )?
    .unwrap_or_default())
}

pub fn save_privacy_acknowledgements(
    conn: &Connection,
    acks: &[PrivacyAcknowledgement],
) -> Result<(), AppError> {
    settings::set_json(conn, settings::KEY_PRIVACY_ACKNOWLEDGEMENTS, &acks)
}

fn summary_for(
    config: &ProviderConfig,
    saved: bool,
    acks: &[PrivacyAcknowledgement],
) -> ProviderSummary {
    let ollama = is_ollama(config);
    let deepseek = is_deepseek(config);
    let requires = requires_disclosure(config);
    ProviderSummary {
        id: config.id.clone(),
        preset: config.preset,
        kind: config.kind,
        label: config.label.clone(),
        base_url: config.base_url.clone(),
        saved,
        has_key: config.api_key_hint.is_some(),
        key_hint: config.api_key_hint.clone(),
        models: config.models.clone(),
        enabled: if ollama { config.enabled } else { true },
        local: ollama,
        cloud: !ollama,
        deepseek_risk: deepseek && !ollama,
        risk_notice: if deepseek && !ollama {
            Some(DEEPSEEK_WARNING.to_string())
        } else {
            None
        },
        capabilities: capabilities_for(config),
        privacy: ProviderPrivacyStatus {
            requires_disclosure: requires,
            acknowledged: is_acknowledged(config, acks),
            acknowledgement_outdated: acknowledgement_outdated(config, acks),
            acknowledged_version: acknowledgement_version(config, acks),
            disclosure: build_disclosure(config),
        },
        is_preset: config.preset.is_some(),
        can_delete: saved || config.preset.is_none(),
    }
}

/// Read the complete Provider/Privacy settings snapshot. Never reads Keychain
/// secrets; only masked hints stored in SQLite are exposed.
pub fn snapshot(conn: &Connection) -> Result<ProvidersSnapshot, AppError> {
    let stored = load_stored_providers(conn)?;
    let defaults = load_task_defaults(conn)?;
    let acks = load_privacy_acknowledgements(conn)?;

    let mut providers = Vec::new();
    for preset in ProviderPreset::ALL {
        let stored_config = stored.iter().find(|config| config.id == preset.id());
        match stored_config {
            Some(config) => {
                providers.push(summary_for(config, true, &acks));
            }
            None => {
                let config = ProviderConfig::preset_default(preset);
                providers.push(summary_for(&config, false, &acks));
            }
        }
    }
    let mut custom: Vec<&ProviderConfig> = stored
        .iter()
        .filter(|config| config.preset.is_none())
        .collect();
    custom.sort_by(|a, b| {
        a.created_at
            .cmp(&b.created_at)
            .then_with(|| a.id.cmp(&b.id))
    });
    for config in custom {
        providers.push(summary_for(config, true, &acks));
    }

    Ok(ProvidersSnapshot {
        providers,
        task_defaults: defaults,
        privacy_acknowledgements: acks,
        disclosure_version: DISCLOSURE_VERSION.to_string(),
    })
}

pub fn snapshot_provider(
    conn: &Connection,
    provider_id: &str,
) -> Result<ProviderSummary, AppError> {
    snapshot(conn)?
        .providers
        .into_iter()
        .find(|provider| provider.id == provider_id)
        .ok_or_else(|| {
            AppError::not_found("未找到指定 Provider").with_provider(provider_id.to_string())
        })
}

/// Resolve a stored Provider or a preset's default configuration.
pub fn resolve_config(conn: &Connection, provider_id: &str) -> Result<ProviderConfig, AppError> {
    let stored = load_stored_providers(conn)?;
    if let Some(config) = stored.into_iter().find(|config| config.id == provider_id) {
        return Ok(config);
    }
    ProviderPreset::from_id(provider_id)
        .map(ProviderConfig::preset_default)
        .ok_or_else(|| {
            AppError::not_found("未找到指定 Provider").with_provider(provider_id.to_string())
        })
}

fn upsert_provider(stored: &mut Vec<ProviderConfig>, config: ProviderConfig) {
    if let Some(existing) = stored.iter_mut().find(|item| item.id == config.id) {
        *existing = config;
    } else {
        stored.push(config);
    }
}

fn prepare_config_from_stored(
    stored: &[ProviderConfig],
    input: &ProviderConfigInput,
) -> Result<ProviderConfig, AppError> {
    let inferred_preset = input
        .preset
        .or_else(|| input.id.as_deref().and_then(ProviderPreset::from_id));
    let existing_index = input
        .id
        .as_deref()
        .and_then(|id| stored.iter().position(|config| config.id == id))
        .or_else(|| {
            inferred_preset
                .and_then(|preset| stored.iter().position(|config| config.id == preset.id()))
        });
    let existing = existing_index.map(|idx| &stored[idx]);

    if let Some(preset) = inferred_preset {
        if input.kind != preset.kind() {
            return Err(AppError::validation("Provider 类型与预置模板不匹配").with_field("kind"));
        }
        if let Some(id) = input.id.as_deref() {
            if id != preset.id() {
                return Err(AppError::validation("预置 Provider 的 id 不可更改").with_field("id"));
            }
        }
        if let Some(existing) = existing {
            if let Some(existing_preset) = existing.preset {
                if existing_preset != preset {
                    return Err(
                        AppError::validation("预置 Provider 类型不可更改").with_field("preset")
                    );
                }
            }
        }
    } else {
        if input.kind != ProviderKind::OpenAiCompatible {
            return Err(unsupported_kind_error());
        }
        if let Some(existing) = existing {
            if existing.preset.is_some() {
                return Err(
                    AppError::validation("自定义 Provider 不可覆盖预置 Provider").with_field("id"),
                );
            }
        }
    }

    let id = if let Some(existing) = existing {
        existing.id.clone()
    } else if let Some(preset) = inferred_preset {
        preset.id().to_string()
    } else if let Some(id) = input
        .id
        .as_deref()
        .map(str::trim)
        .filter(|id| !id.is_empty())
    {
        if !is_uuid_v7(id) {
            return Err(AppError::validation("自定义 Provider id 必须是 UUIDv7").with_field("id"));
        }
        id.to_string()
    } else {
        new_uuid_v7()
    };

    let label = validate_label(&input.label)?;
    let base_url = normalize_base_url(input.kind, &input.base_url)?;
    let now = now_utc_millis();
    let base_changed = existing
        .map(|config| config.base_url != base_url)
        .unwrap_or(false);
    let enabled = if input.kind == ProviderKind::Ollama {
        input
            .enabled
            .unwrap_or_else(|| existing.map(|config| config.enabled).unwrap_or(false))
    } else {
        true
    };
    let config = ProviderConfig {
        id,
        preset: inferred_preset,
        kind: input.kind,
        label,
        base_url,
        models: if base_changed {
            Vec::new()
        } else {
            existing
                .map(|config| config.models.clone())
                .unwrap_or_default()
        },
        enabled,
        api_key_hint: existing.and_then(|config| config.api_key_hint.clone()),
        created_at: existing
            .map(|config| config.created_at.clone())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| now.clone()),
        updated_at: now,
    };
    Ok(config)
}

/// Save non-secret Provider configuration (explicit Save). Never touches the
/// Keychain secret or task defaults, and never substitutes Provider/model.
pub fn save_config(
    conn: &mut Connection,
    input: ProviderConfigInput,
) -> Result<ProviderSummary, AppError> {
    let id = {
        let tx = conn
            .transaction()
            .map_err(|e| AppError::from_sqlite("failed to start provider save", &e))?;
        let mut stored = load_stored_providers(&tx)?;
        let config = prepare_config_from_stored(&stored, &input)?;
        let id = config.id.clone();
        let mut acks = load_privacy_acknowledgements(&tx)?;
        let new_base = config.base_url.clone();
        acks.retain(|ack| !(ack.provider_id == id && ack.base_url != new_base));
        save_privacy_acknowledgements(&tx, &acks)?;
        upsert_provider(&mut stored, config);
        save_stored_providers(&tx, &stored)?;
        tx.commit()
            .map_err(|e| AppError::from_sqlite("failed to commit provider save", &e))?;
        id
    };
    snapshot_provider(conn, &id)
}

fn restore_secret(secrets: &dyn SecretStore, account: &str, previous: Option<&SecretString>) {
    let result = match previous {
        Some(secret) => secrets.set_secret(account, secret),
        None => secrets.delete_secret(account),
    };
    if result.is_err() {
        crate::logging::log_event(
            log::Level::Warn,
            "provider_secret_rollback_failed",
            &[("error_kind", "internal")],
        );
    }
}

/// Save a Provider key once, write-only. The plaintext is stored only in the
/// OS Keychain; SQLite receives only the masked hint. On any config write
/// failure the Keychain entry is rolled back so no partial record remains.
pub fn save_key(
    conn: &mut Connection,
    secrets: &dyn SecretStore,
    input: ProviderSaveKeyInput,
) -> Result<ProviderSummary, AppError> {
    let raw_key = input.api_key.trim();
    if raw_key.is_empty() {
        return Err(AppError::validation("API Key 不能为空").with_field("apiKey"));
    }
    if raw_key.chars().count() > 8192 {
        return Err(AppError::validation("API Key 过长").with_field("apiKey"));
    }

    let tx = conn
        .transaction()
        .map_err(|e| AppError::from_sqlite("failed to start provider key save", &e))?;
    let mut stored = load_stored_providers(&tx)?;
    let mut config = prepare_config_from_stored(&stored, &input.config)?;
    let secret = SecretString::new(raw_key.to_string());
    let account = provider_account(&config.id);
    let previous_secret = secrets.get_secret(&account)?;
    secrets.set_secret(&account, &secret)?;
    config.api_key_hint = Some(secret.masked_hint());
    config.updated_at = now_utc_millis();
    let id = config.id.clone();
    let persist_result = (|| -> Result<(), AppError> {
        let new_base = config.base_url.clone();
        let mut acks = load_privacy_acknowledgements(&tx)?;
        acks.retain(|ack| !(ack.provider_id == id && ack.base_url != new_base));
        save_privacy_acknowledgements(&tx, &acks)?;
        upsert_provider(&mut stored, config);
        save_stored_providers(&tx, &stored)?;
        tx.commit()
            .map_err(|e| AppError::from_sqlite("failed to commit provider key save", &e))
    })();
    if let Err(err) = persist_result {
        restore_secret(secrets, &account, previous_secret.as_ref());
        return Err(err);
    }
    snapshot_provider(conn, &id)
}

/// Delete a Provider's Keychain key and clear the stored masked hint.
pub fn delete_key(
    conn: &mut Connection,
    secrets: &dyn SecretStore,
    provider_id: &str,
) -> Result<ProviderSummary, AppError> {
    let config = resolve_config(conn, provider_id)?;
    let account = provider_account(&config.id);
    let previous_secret = secrets.get_secret(&account)?;
    secrets.delete_secret(&account)?;

    let tx = conn
        .transaction()
        .map_err(|e| AppError::from_sqlite("failed to start key deletion", &e))?;
    let mut stored = load_stored_providers(&tx)?;
    let mut changed = false;
    if let Some(existing) = stored.iter_mut().find(|item| item.id == config.id) {
        if existing.api_key_hint.is_some() {
            existing.api_key_hint = None;
            existing.updated_at = now_utc_millis();
            changed = true;
        }
    }
    if changed {
        if let Err(err) = save_stored_providers(&tx, &stored) {
            restore_secret(secrets, &account, previous_secret.as_ref());
            return Err(err);
        }
    }
    if let Err(err) = tx
        .commit()
        .map_err(|e| AppError::from_sqlite("failed to commit key deletion", &e))
    {
        restore_secret(secrets, &account, previous_secret.as_ref());
        return Err(err);
    }
    snapshot_provider(conn, &config.id)
}

/// Delete a Provider. If it is referenced by task defaults, deletion is
/// refused unless `clear_defaults` is set; defaults are cleared (never
/// auto-substituted). Keys are removed from Keychain, and in-flight jobs for
/// this Provider are cancelled.
pub fn delete_provider(
    conn: &mut Connection,
    secrets: &dyn SecretStore,
    jobs: &JobRegistry,
    input: ProviderDeleteInput,
) -> Result<DeleteProviderResult, AppError> {
    let provider_id = input.provider_id.trim();
    if provider_id.is_empty() {
        return Err(AppError::validation("Provider id 不能为空").with_field("providerId"));
    }
    let config = resolve_config(conn, provider_id)?;
    let mut defaults = load_task_defaults(conn)?;
    let mut affected_slots = Vec::new();
    if defaults
        .translation
        .as_ref()
        .map(|d| d.provider_id == config.id)
        .unwrap_or(false)
    {
        affected_slots.push(TaskSlot::Translation);
    }
    if defaults
        .explanation
        .as_ref()
        .map(|d| d.provider_id == config.id)
        .unwrap_or(false)
    {
        affected_slots.push(TaskSlot::Explanation);
    }
    if !affected_slots.is_empty() && !input.clear_defaults {
        let names: Vec<&str> = affected_slots
            .iter()
            .map(|slot| match slot {
                TaskSlot::Translation => "翻译默认",
                TaskSlot::Explanation => "AI 解释默认",
            })
            .collect();
        return Err(AppError::conflict(format!(
            "该 Provider 正被{}使用；请先修改默认，或确认清空默认后再删除（不会自动改投其他 Provider）",
            names.join("、")
        ))
        .with_provider(config.id.clone())
        .with_field("clearDefaults")
        .with_action("open_settings:providers"));
    }

    let account = provider_account(&config.id);
    let previous_secret = secrets.get_secret(&account)?;
    secrets.delete_secret(&account)?;

    let tx = conn
        .transaction()
        .map_err(|e| AppError::from_sqlite("failed to start provider deletion", &e))?;
    let mut stored = load_stored_providers(&tx)?;
    stored.retain(|item| item.id != config.id);
    let mut cleared_defaults = Vec::new();
    if !affected_slots.is_empty() {
        for slot in &affected_slots {
            match slot {
                TaskSlot::Translation => defaults.translation = None,
                TaskSlot::Explanation => defaults.explanation = None,
            }
            cleared_defaults.push(slot.as_str().to_string());
        }
    }
    let persist = save_stored_providers(&tx, &stored).and_then(|_| {
        if !cleared_defaults.is_empty() {
            save_task_defaults(&tx, &defaults)?;
        }
        tx.commit()
            .map_err(|e| AppError::from_sqlite("failed to commit provider deletion", &e))
    });
    if let Err(err) = persist {
        restore_secret(secrets, &account, previous_secret.as_ref());
        return Err(err);
    }

    let cancelled_jobs = jobs.cancel_for_provider(&config.id);
    let message = if cancelled_jobs.is_empty() {
        "已删除 Provider 与 Keychain 密钥".to_string()
    } else {
        format!(
            "已删除 Provider 与 Keychain 密钥，并取消了 {} 个进行中任务",
            cancelled_jobs.len()
        )
    };
    Ok(DeleteProviderResult {
        provider_id: config.id,
        cleared_defaults,
        cancelled_jobs,
        message,
    })
}

/// Set or clear one task default independently. Never mutates the other slot
/// and never substitutes another Provider/model.
pub fn set_task_default(
    conn: &mut Connection,
    input: SetTaskDefaultInput,
) -> Result<TaskDefaults, AppError> {
    let mut defaults = load_task_defaults(conn)?;
    match input.default {
        Some(task_default) => {
            let provider_id = task_default.provider_id.trim();
            let model = task_default.model.trim();
            if provider_id.is_empty() {
                return Err(AppError::validation("请选择 Provider").with_field("providerId"));
            }
            if model.is_empty() {
                return Err(AppError::validation("请输入或选择模型名").with_field("model"));
            }
            let config = resolve_config(conn, provider_id)?;
            if is_ollama(&config) && !config.enabled {
                return Err(AppError::validation(
                    "本地 Ollama 尚未启用；请先在“供应商与模型”中显式开启",
                )
                .with_field("providerId")
                .with_provider(config.id.clone())
                .with_action("open_settings:providers"));
            }
            crate::providers::ollama::ensure_local_ollama_model(&config, model)?;
            let normalized = TaskDefault {
                provider_id: config.id,
                model: model.to_string(),
            };
            match input.task {
                TaskSlot::Translation => defaults.translation = Some(normalized),
                TaskSlot::Explanation => defaults.explanation = Some(normalized),
            }
        }
        None => match input.task {
            TaskSlot::Translation => defaults.translation = None,
            TaskSlot::Explanation => defaults.explanation = None,
        },
    }
    let tx = conn
        .transaction()
        .map_err(|e| AppError::from_sqlite("failed to start default update", &e))?;
    save_task_defaults(&tx, &defaults)?;
    tx.commit()
        .map_err(|e| AppError::from_sqlite("failed to commit default update", &e))?;
    Ok(defaults)
}

/// Fetch a configured default for a translate/AI trigger; missing defaults
/// produce an actionable error that deep-links to Settings.
pub fn require_task_default(conn: &Connection, slot: TaskSlot) -> Result<TaskDefault, AppError> {
    let defaults = load_task_defaults(conn)?;
    let Some(default) = defaults.slot(slot) else {
        return Err(AppError::validation(format!(
            "尚未配置{}默认；请在“供应商与模型”中选择 Provider 与模型",
            match slot {
                TaskSlot::Translation => "翻译",
                TaskSlot::Explanation => "AI 解释",
            }
        ))
        .with_field(slot.as_str())
        .with_action("open_settings:providers"));
    };
    let config = resolve_config(conn, &default.provider_id)?;
    if is_ollama(&config) && !config.enabled {
        return Err(
            AppError::validation("本地 Ollama 尚未启用；请在设置中显式开启")
                .with_field(slot.as_str())
                .with_provider(config.id)
                .with_action("open_settings:providers"),
        );
    }
    Ok(default.clone())
}

/// Record a cloud privacy disclosure acknowledgement for the Provider's
/// current id + Base URL with the current disclosure copy version.
pub fn acknowledge_disclosure(
    conn: &mut Connection,
    provider_id: &str,
) -> Result<ProvidersSnapshot, AppError> {
    let config = resolve_config(conn, provider_id)?;
    if !requires_disclosure(&config) {
        return Err(AppError::validation("本地 Ollama 无需云端隐私披露")
            .with_provider(config.id)
            .with_field("providerId"));
    }
    let mut acks = load_privacy_acknowledgements(conn)?;
    acks.retain(|ack| !(ack.provider_id == config.id && ack.base_url == config.base_url));
    acks.push(PrivacyAcknowledgement {
        provider_id: config.id.clone(),
        base_url: config.base_url.clone(),
        disclosure_version: DISCLOSURE_VERSION.to_string(),
        acknowledged_at: now_utc_millis(),
    });
    let tx = conn
        .transaction()
        .map_err(|e| AppError::from_sqlite("failed to start acknowledgement save", &e))?;
    save_privacy_acknowledgements(&tx, &acks)?;
    tx.commit()
        .map_err(|e| AppError::from_sqlite("failed to commit acknowledgement", &e))?;
    snapshot(conn)
}

/// Revoke a privacy acknowledgement (matching Provider id; optionally scoped
/// to one Base URL).
pub fn revoke_disclosure(
    conn: &mut Connection,
    provider_id: &str,
    base_url: Option<&str>,
) -> Result<ProvidersSnapshot, AppError> {
    let mut acks = load_privacy_acknowledgements(conn)?;
    acks.retain(|ack| {
        if ack.provider_id != provider_id {
            return true;
        }
        match base_url {
            Some(url) => ack.base_url != url,
            None => false,
        }
    });
    let tx = conn
        .transaction()
        .map_err(|e| AppError::from_sqlite("failed to start acknowledgement revoke", &e))?;
    save_privacy_acknowledgements(&tx, &acks)?;
    tx.commit()
        .map_err(|e| AppError::from_sqlite("failed to commit acknowledgement revoke", &e))?;
    snapshot(conn)
}

/// Resolve runtime Provider config + Keychain key + current disclosure state
/// for a Provider request.
pub fn load_provider_runtime(
    conn: &Connection,
    secrets: &dyn SecretStore,
    provider_id: &str,
) -> Result<ProviderRuntime, AppError> {
    let config = resolve_config(conn, provider_id)?;
    let api_key = if is_ollama(&config) {
        None
    } else {
        secrets.get_secret(&provider_account(&config.id))?
    };
    let acks = load_privacy_acknowledgements(conn)?;
    let disclosure_acknowledged = is_acknowledged(&config, &acks);
    Ok(ProviderRuntime {
        config,
        api_key,
        disclosure_acknowledged,
    })
}

/// Prepare a draft/saved Provider for a minimal connection test without
/// persisting any changes.
pub fn prepare_connection_test(
    conn: &Connection,
    secrets: &dyn SecretStore,
    input: ProviderTestInput,
) -> Result<(ProviderConfig, Option<SecretString>), AppError> {
    let saved = match input.provider_id.as_deref() {
        Some(id) => Some(resolve_config(conn, id)?),
        None => None,
    };
    let preset = input
        .preset
        .or_else(|| saved.as_ref().and_then(|c| c.preset));
    let kind = input.kind;
    let base_url_raw = if input.base_url.trim().is_empty() {
        saved
            .as_ref()
            .map(|c| c.base_url.clone())
            .unwrap_or_default()
    } else {
        input.base_url.clone()
    };
    let label = saved
        .as_ref()
        .map(|c| c.label.clone())
        .or_else(|| preset.map(|p| p.default_label().to_string()))
        .unwrap_or_else(|| "Draft Provider".to_string());
    let input_id = input
        .provider_id
        .clone()
        .or_else(|| preset.map(|p| p.id().to_string()))
        .unwrap_or_else(|| "draft".to_string());
    let base_url = normalize_base_url(kind, &base_url_raw)?;
    let config = ProviderConfig {
        id: input_id,
        preset,
        kind,
        label,
        base_url: base_url.clone(),
        models: Vec::new(),
        enabled: true,
        api_key_hint: None,
        created_at: String::new(),
        updated_at: String::new(),
    };
    let api_key = match input
        .api_key
        .as_deref()
        .map(str::trim)
        .filter(|k| !k.is_empty())
    {
        Some(raw) => Some(SecretString::new(raw.to_string())),
        None => match saved.as_ref() {
            Some(saved_config)
                if !is_ollama(saved_config) && !is_ollama(&config) =>
            {
                // Only reuse the stored Keychain secret when this draft targets
                // the exact saved endpoint, kind, and preset. Otherwise a
                // webview-supplied Base URL could exfiltrate the saved secret.
                let same_endpoint = saved_config.base_url == base_url
                    && saved_config.kind == kind
                    && saved_config.preset == preset;
                if !same_endpoint {
                    return Err(AppError::validation(
                        "Base URL 或 Provider 配置已更改；请输入新的 API Key 或先保存配置后再测试连接",
                    )
                    .with_field("apiKey")
                    .with_action("save_provider_config"));
                }
                secrets.get_secret(&provider_account(&saved_config.id))?
            }
            _ => None,
        },
    };
    Ok((config, api_key))
}

/// Persist successfully discovered models for a Provider, preserving previous
/// models on failure (caller only calls this on success).
pub fn update_provider_models(
    conn: &mut Connection,
    provider_id: &str,
    models: Vec<String>,
) -> Result<ProviderSummary, AppError> {
    let config = resolve_config(conn, provider_id)?;
    let tx = conn
        .transaction()
        .map_err(|e| AppError::from_sqlite("failed to start model update", &e))?;
    let mut stored = load_stored_providers(&tx)?;
    let now = now_utc_millis();
    let updated = ProviderConfig {
        models,
        updated_at: now.clone(),
        created_at: if config.created_at.is_empty() {
            now
        } else {
            config.created_at.clone()
        },
        ..config
    };
    upsert_provider(&mut stored, updated);
    save_stored_providers(&tx, &stored)?;
    tx.commit()
        .map_err(|e| AppError::from_sqlite("failed to commit model update", &e))?;
    snapshot_provider(conn, provider_id)
}

/// Resolve the Ollama Base URL for a probe (draft override or saved/default).
pub fn resolve_ollama_base_url(
    conn: &Connection,
    base_url: Option<&str>,
) -> Result<String, AppError> {
    let raw = match base_url.map(str::trim).filter(|url| !url.is_empty()) {
        Some(url) => url.to_string(),
        None => resolve_config(conn, "ollama")?.base_url,
    };
    normalize_base_url(ProviderKind::Ollama, &raw)
}

/// Check a Provider's disclosure state with a typed error for gating callers.
pub fn ensure_disclosure_for_provider(
    conn: &Connection,
    secrets: &dyn SecretStore,
    provider_id: &str,
) -> Result<ProviderRuntime, AppError> {
    let runtime = load_provider_runtime(conn, secrets, provider_id)?;
    crate::providers::privacy::ensure_provider_allowed(&runtime)?;
    Ok(runtime)
}
