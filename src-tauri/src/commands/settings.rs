//! General settings commands.

use crate::commands::run_blocking;
use crate::error::AppError;
use crate::settings::general::{self, GeneralSettingsSnapshot, UpdateGeneralSettingsInput};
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
