//! First-run onboarding persistence contract (ticket 14).
//!
//! Uses temporary application roots only; never touches real settings or the
//! user's Obsidian vault.

use paper_reading_assistant_lib::platform::paths::AppPaths;
use paper_reading_assistant_lib::settings::onboarding::{
    self, OnboardingSnapshot, UpdateOnboardingInput,
};
use paper_reading_assistant_lib::state::AppState;

fn temp_state() -> (tempfile::TempDir, AppState) {
    let dir = tempfile::tempdir().unwrap();
    let paths = AppPaths::from_roots(
        dir.path().join("data"),
        dir.path().join("cache"),
        dir.path().join("logs"),
    );
    let state = AppState::initialize(paths).unwrap();
    (dir, state)
}

#[test]
fn onboarding_wizard_defaults_to_pending_until_completed_or_skipped() {
    let (_dir, state) = temp_state();
    let snapshot = state
        .db
        .with_conn(|conn| onboarding::snapshot(conn))
        .unwrap();
    assert!(!snapshot.wizard_completed);
    assert_eq!(
        serde_json::to_value(&snapshot).unwrap(),
        serde_json::json!({ "wizardCompleted": false })
    );

    let completed = state
        .db
        .with_conn(|conn| {
            onboarding::update(
                conn,
                UpdateOnboardingInput {
                    wizard_completed: Some(true),
                },
            )
        })
        .unwrap();
    assert!(completed.wizard_completed);

    let reloaded = state
        .db
        .with_conn(|conn| onboarding::snapshot(conn))
        .unwrap();
    assert_eq!(
        reloaded,
        OnboardingSnapshot {
            wizard_completed: true,
        }
    );

    // A partial update with no fields keeps the persisted completion state.
    let unchanged = state
        .db
        .with_conn(|conn| onboarding::update(conn, UpdateOnboardingInput::default()))
        .unwrap();
    assert!(unchanged.wizard_completed);
}

#[test]
fn onboarding_update_deserializes_camel_case_patch_and_rerun_resets_completion() {
    let input: UpdateOnboardingInput = serde_json::from_str(r#"{"wizardCompleted":true}"#).unwrap();
    assert_eq!(input.wizard_completed, Some(true));

    let (_dir, state) = temp_state();
    state
        .db
        .with_conn(|conn| onboarding::update(conn, input))
        .unwrap();
    let reset = state
        .db
        .with_conn(|conn| {
            onboarding::update(
                conn,
                UpdateOnboardingInput {
                    wizard_completed: Some(false),
                },
            )
        })
        .unwrap();
    assert!(!reset.wizard_completed);
}

#[test]
fn onboarding_state_uses_settings_table_without_store_plugin_or_secrets() {
    let (_dir, state) = temp_state();
    state
        .db
        .with_conn(|conn| {
            onboarding::update(
                conn,
                UpdateOnboardingInput {
                    wizard_completed: Some(true),
                },
            )
        })
        .unwrap();
    let stored = state
        .db
        .with_conn(|conn| {
            let raw: String = conn
                .query_row(
                    "SELECT value_json FROM settings WHERE key = 'onboarding'",
                    [],
                    |row| row.get(0),
                )
                .unwrap();
            Ok(raw)
        })
        .unwrap();
    assert_eq!(stored, r#"{"wizardCompleted":true}"#);
}
