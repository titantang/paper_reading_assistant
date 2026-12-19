//! General settings commands.

use crate::commands::run_blocking;
use crate::error::AppError;
use crate::settings::general::{self, GeneralSettingsSnapshot, UpdateGeneralSettingsInput};
use crate::settings::onboarding::{self, OnboardingSnapshot, UpdateOnboardingInput};
use crate::state::AppState;
use tauri::State;

/// Return global language preferences, custom explanation instructions, and
/// the fixed base explanation prompt version.
#[tauri::command]
pub async fn settings_get_general(
    state: State<'_, AppState>,
) -> Result<GeneralSettingsSnapshot, AppError> {
    let db = state.db.clone();
    run_blocking("settings_get_general", move || {
        db.with_conn(|conn| general::snapshot(conn))
    })
    .await
}

/// Patch general settings. Invalid input is rejected inline and never saved.
#[tauri::command]
pub async fn settings_update_general(
    input: UpdateGeneralSettingsInput,
    state: State<'_, AppState>,
) -> Result<GeneralSettingsSnapshot, AppError> {
    let db = state.db.clone();
    run_blocking("settings_update_general", move || {
        db.with_conn(|conn| general::update(conn, input))
    })
    .await
}

/// Return first-run onboarding state (whether the wizard was completed or
/// dismissed so it is not shown automatically again).
#[tauri::command]
pub async fn settings_get_onboarding(
    state: State<'_, AppState>,
) -> Result<OnboardingSnapshot, AppError> {
    let db = state.db.clone();
    run_blocking("settings_get_onboarding", move || {
        db.with_conn(|conn| onboarding::snapshot(conn))
    })
    .await
}

/// Persist first-run onboarding state. Dismissing the wizard with Esc or
/// "稍后配置" sets `wizardCompleted` so it is not shown automatically again.
#[tauri::command]
pub async fn settings_update_onboarding(
    input: UpdateOnboardingInput,
    state: State<'_, AppState>,
) -> Result<OnboardingSnapshot, AppError> {
    let db = state.db.clone();
    run_blocking("settings_update_onboarding", move || {
        db.with_conn(|conn| onboarding::update(conn, input))
    })
    .await
}
