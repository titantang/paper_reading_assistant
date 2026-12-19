//! First-run onboarding state persisted in the SQLite `settings` table.
//!
//! The wizard is shown until the user completes it or dismisses it (Esc equals
//! "稍后配置"); `wizard_completed` remembers that choice so it is not shown
//! automatically again. Settings can reset/reopen the wizard locally without
//! requiring a new command.

use crate::error::AppError;
use crate::settings;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

pub const KEY_ONBOARDING: &str = "onboarding";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct StoredOnboarding {
    wizard_completed: bool,
}

/// Onboarding state returned to the webview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OnboardingSnapshot {
    pub wizard_completed: bool,
}

/// Partial update input for onboarding state.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateOnboardingInput {
    #[serde(default)]
    pub wizard_completed: Option<bool>,
}

fn load_stored(conn: &Connection) -> Result<StoredOnboarding, AppError> {
    Ok(settings::get_json::<StoredOnboarding>(conn, KEY_ONBOARDING)?.unwrap_or_default())
}

/// Load onboarding state; a fresh install reports the wizard as not completed.
pub fn snapshot(conn: &Connection) -> Result<OnboardingSnapshot, AppError> {
    let stored = load_stored(conn)?;
    Ok(OnboardingSnapshot {
        wizard_completed: stored.wizard_completed,
    })
}

/// Persist onboarding state updates (omitted fields stay unchanged).
pub fn update(
    conn: &Connection,
    input: UpdateOnboardingInput,
) -> Result<OnboardingSnapshot, AppError> {
    let mut next = load_stored(conn)?;
    if let Some(completed) = input.wizard_completed {
        next.wizard_completed = completed;
    }
    settings::set_json(conn, KEY_ONBOARDING, &next)?;
    snapshot(conn)
}
