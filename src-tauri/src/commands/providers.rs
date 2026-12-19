//! Provider, model discovery, task-default, and privacy disclosure commands.

use crate::commands::run_blocking;
use crate::error::AppError;
use crate::platform::secrets::provider_account;
use crate::providers::service;
use crate::providers::types::{
    OllamaProbeResult, ProviderConfigInput, ProviderDeleteInput, ProviderSaveKeyInput,
    ProviderTestInput, SetTaskDefaultInput, TaskDefaults, TestConnectionResult,
};
use crate::providers::{DeleteProviderResult, ProviderSummary, ProvidersSnapshot};
use crate::state::AppState;
use tauri::State;

/// Return Provider cards, task defaults, and privacy acknowledgement state.
#[tauri::command]
pub async fn providers_snapshot(state: State<'_, AppState>) -> Result<ProvidersSnapshot, AppError> {
    let db = state.db.clone();
    run_blocking("providers_snapshot", move || {
        db.with_conn(|conn| service::snapshot(conn))
    })
    .await
}

/// Save non-secret Provider config (display name, Base URL, Ollama opt-in).
#[tauri::command]
pub async fn provider_save_config(
    input: ProviderConfigInput,
    state: State<'_, AppState>,
) -> Result<ProviderSummary, AppError> {
    let db = state.db.clone();
    run_blocking("provider_save_config", move || {
        db.with_conn(|conn| service::save_config(conn, input))
    })
    .await
}

/// Write-only key save: stores the API key in Keychain and only a masked hint
/// in SQLite. The command never returns or logs plaintext.
#[tauri::command]
pub async fn provider_save_key(
    input: ProviderSaveKeyInput,
    state: State<'_, AppState>,
) -> Result<ProviderSummary, AppError> {
    let db = state.db.clone();
    let secrets = state.secrets.clone();
    run_blocking("provider_save_key", move || {
        db.with_conn(|conn| service::save_key(conn, secrets.as_ref(), input))
    })
    .await
}

/// Delete the Keychain key for a Provider and clear its masked hint.
#[tauri::command]
pub async fn provider_delete_key(
    provider_id: String,
    state: State<'_, AppState>,
) -> Result<ProviderSummary, AppError> {
    let db = state.db.clone();
    let secrets = state.secrets.clone();
    run_blocking("provider_delete_key", move || {
        db.with_conn(|conn| service::delete_key(conn, secrets.as_ref(), &provider_id))
    })
    .await
}

/// Delete a Provider, clearing its Keychain key and (when confirmed) any task
/// defaults referencing it. Cancels in-flight jobs for that Provider.
#[tauri::command]
pub async fn provider_delete(
    input: ProviderDeleteInput,
    state: State<'_, AppState>,
) -> Result<DeleteProviderResult, AppError> {
    let db = state.db.clone();
    let secrets = state.secrets.clone();
    let jobs = state.jobs.clone();
    run_blocking("provider_delete", move || {
        db.with_conn(|conn| service::delete_provider(conn, secrets.as_ref(), jobs.as_ref(), input))
    })
    .await
}

/// Minimal connection test (model discovery only; never sends paper content).
#[tauri::command]
pub async fn provider_test_connection(
    input: ProviderTestInput,
    state: State<'_, AppState>,
) -> Result<TestConnectionResult, AppError> {
    let db = state.db.clone();
    let secrets = state.secrets.clone();
    let (config, api_key) = run_blocking("provider_test_connection_prepare", move || {
        db.with_conn(|conn| service::prepare_connection_test(conn, secrets.as_ref(), input))
    })
    .await?;
    let registry = state.providers.clone();
    registry.test_connection(&config, api_key.as_ref()).await
}

/// Refresh model discovery (`/models` or Ollama `/api/tags`). On failure the
/// previously stored model list is left untouched.
#[tauri::command]
pub async fn provider_refresh_models(
    provider_id: String,
    state: State<'_, AppState>,
) -> Result<ProviderSummary, AppError> {
    let db = state.db.clone();
    let secrets = state.secrets.clone();
    let provider_id_for_load = provider_id.clone();
    let (config, api_key) = run_blocking("provider_refresh_models_prepare", move || {
        db.with_conn(|conn| {
            let config = service::resolve_config(conn, &provider_id_for_load)?;
            let api_key = if crate::providers::privacy::is_ollama(&config) {
                None
            } else {
                secrets.get_secret(&provider_account(&config.id))?
            };
            Ok((config, api_key))
        })
    })
    .await?;
    let registry = state.providers.clone();
    let models = registry.list_models(&config, api_key.as_ref()).await?;
    let db_update = state.db.clone();
    run_blocking("provider_refresh_models_save", move || {
        db_update.with_conn(|conn| service::update_provider_models(conn, &provider_id, models))
    })
    .await
}

/// Probe local Ollama (`127.0.0.1:11434` by default) without starting it or
/// pulling any model.
#[tauri::command]
pub async fn provider_ollama_probe(
    base_url: Option<String>,
    state: State<'_, AppState>,
) -> Result<OllamaProbeResult, AppError> {
    let db = state.db.clone();
    let resolved = run_blocking("provider_ollama_probe_resolve", move || {
        db.with_conn(|conn| service::resolve_ollama_base_url(conn, base_url.as_deref()))
    })
    .await?;
    let registry = state.providers.clone();
    Ok(registry.probe_ollama(&resolved).await)
}

/// Set or clear one task default (translation vs explanation independently).
#[tauri::command]
pub async fn settings_set_task_default(
    input: SetTaskDefaultInput,
    state: State<'_, AppState>,
) -> Result<TaskDefaults, AppError> {
    let db = state.db.clone();
    run_blocking("settings_set_task_default", move || {
        db.with_conn(|conn| service::set_task_default(conn, input))
    })
    .await
}

/// Record a versioned cloud privacy acknowledgement for the Provider's current
/// id + Base URL.
#[tauri::command]
pub async fn settings_privacy_acknowledge(
    provider_id: String,
    state: State<'_, AppState>,
) -> Result<ProvidersSnapshot, AppError> {
    let db = state.db.clone();
    run_blocking("settings_privacy_acknowledge", move || {
        db.with_conn(|conn| service::acknowledge_disclosure(conn, &provider_id))
    })
    .await
}

/// Revoke a cloud privacy acknowledgement (optionally scoped to one Base URL).
#[tauri::command]
pub async fn settings_privacy_revoke(
    provider_id: String,
    base_url: Option<String>,
    state: State<'_, AppState>,
) -> Result<ProvidersSnapshot, AppError> {
    let db = state.db.clone();
    run_blocking("settings_privacy_revoke", move || {
        db.with_conn(|conn| service::revoke_disclosure(conn, &provider_id, base_url.as_deref()))
    })
    .await
}
