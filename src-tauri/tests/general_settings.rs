use paper_reading_assistant_lib::error::ErrorKind;
use paper_reading_assistant_lib::platform::paths::AppPaths;
use paper_reading_assistant_lib::providers::explanation::{
    build_explanation_prompt, EXPLANATION_PROMPT_VERSION,
};
use paper_reading_assistant_lib::settings::general::{
    self, GeneralSettings, UpdateGeneralSettingsInput, DEFAULT_EXPLANATION_LANGUAGE,
    DEFAULT_TARGET_LANGUAGE, MAX_CUSTOM_INSTRUCTIONS_CHARS,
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
fn general_settings_default_to_english_to_simplified_chinese_with_empty_custom_instructions() {
    let (_dir, state) = temp_state();
    let snapshot = state.db.with_conn(|conn| general::snapshot(conn)).unwrap();
    assert_eq!(snapshot.target_language, "zh-CN");
    assert_eq!(snapshot.target_language, DEFAULT_TARGET_LANGUAGE);
    assert_eq!(snapshot.explanation_language, "zh-CN");
    assert_eq!(snapshot.explanation_language, DEFAULT_EXPLANATION_LANGUAGE);
    assert_eq!(snapshot.custom_instructions, "");
    assert!(!snapshot.auto_translate_current_page);
    assert_eq!(snapshot.translation_input_price_per_million, None);
    assert_eq!(snapshot.translation_output_price_per_million, None);
    assert_eq!(snapshot.base_prompt_version, EXPLANATION_PROMPT_VERSION);

    let value = serde_json::to_value(&snapshot).unwrap();
    assert_eq!(
        value,
        serde_json::json!({
            "targetLanguage": "zh-CN",
            "explanationLanguage": "zh-CN",
            "customInstructions": "",
            "autoTranslateCurrentPage": false,
            "translationInputPricePerMillion": null,
            "translationOutputPricePerMillion": null,
            "basePromptVersion": EXPLANATION_PROMPT_VERSION,
        })
    );
}

#[test]
fn update_general_settings_patches_fields_and_persists_across_reads() {
    let (_dir, state) = temp_state();
    let updated = state
        .db
        .with_conn(|conn| {
            general::update(
                conn,
                UpdateGeneralSettingsInput {
                    target_language: Some(" en ".into()),
                    explanation_language: None,
                    custom_instructions: Some("Use bullet points.\nKeep formulas intact.".into()),
                    auto_translate_current_page: Some(true),
                    ..UpdateGeneralSettingsInput::default()
                },
            )
        })
        .unwrap();
    assert_eq!(updated.target_language, "en");
    assert_eq!(updated.explanation_language, "zh-CN");
    assert_eq!(
        updated.custom_instructions,
        "Use bullet points.\nKeep formulas intact."
    );

    let patched = state
        .db
        .with_conn(|conn| {
            general::update(
                conn,
                UpdateGeneralSettingsInput {
                    target_language: None,
                    explanation_language: Some("ja".into()),
                    custom_instructions: None,
                    auto_translate_current_page: None,
                    ..UpdateGeneralSettingsInput::default()
                },
            )
        })
        .unwrap();
    assert_eq!(patched.target_language, "en");
    assert_eq!(patched.explanation_language, "ja");
    assert_eq!(
        patched.custom_instructions,
        "Use bullet points.\nKeep formulas intact."
    );

    let loaded = state.db.with_conn(|conn| general::load(conn)).unwrap();
    assert_eq!(
        loaded,
        GeneralSettings {
            target_language: "en".into(),
            explanation_language: "ja".into(),
            custom_instructions: "Use bullet points.\nKeep formulas intact.".into(),
            auto_translate_current_page: true,
            translation_input_price_per_million: None,
            translation_output_price_per_million: None,
        }
    );
}

#[test]
fn update_general_settings_rejects_invalid_values_without_saving_any_field() {
    let (_dir, state) = temp_state();
    let before = state.db.with_conn(|conn| general::snapshot(conn)).unwrap();

    let invalid_language = state
        .db
        .with_conn(|conn| {
            general::update(
                conn,
                UpdateGeneralSettingsInput {
                    target_language: Some("not a language!".into()),
                    explanation_language: None,
                    custom_instructions: Some("must not be saved".into()),
                    auto_translate_current_page: None,
                    ..UpdateGeneralSettingsInput::default()
                },
            )
        })
        .unwrap_err();
    assert_eq!(invalid_language.kind, ErrorKind::Validation);
    assert_eq!(invalid_language.field.as_deref(), Some("targetLanguage"));

    let invalid_explanation = state
        .db
        .with_conn(|conn| {
            general::update(
                conn,
                UpdateGeneralSettingsInput {
                    target_language: Some("en".into()),
                    explanation_language: Some("   ".into()),
                    custom_instructions: None,
                    auto_translate_current_page: None,
                    ..UpdateGeneralSettingsInput::default()
                },
            )
        })
        .unwrap_err();
    assert_eq!(invalid_explanation.kind, ErrorKind::Validation);
    assert_eq!(
        invalid_explanation.field.as_deref(),
        Some("explanationLanguage")
    );

    let too_long = "字".repeat(MAX_CUSTOM_INSTRUCTIONS_CHARS + 1);
    let invalid_custom = state
        .db
        .with_conn(|conn| {
            general::update(
                conn,
                UpdateGeneralSettingsInput {
                    target_language: None,
                    explanation_language: None,
                    custom_instructions: Some(too_long),
                    auto_translate_current_page: None,
                    ..UpdateGeneralSettingsInput::default()
                },
            )
        })
        .unwrap_err();
    assert_eq!(invalid_custom.kind, ErrorKind::Validation);
    assert_eq!(invalid_custom.field.as_deref(), Some("customInstructions"));

    let control_char = state
        .db
        .with_conn(|conn| {
            general::update(
                conn,
                UpdateGeneralSettingsInput {
                    target_language: None,
                    explanation_language: None,
                    custom_instructions: Some("bad\u{0000}instruction".into()),
                    auto_translate_current_page: None,
                    ..UpdateGeneralSettingsInput::default()
                },
            )
        })
        .unwrap_err();
    assert_eq!(control_char.kind, ErrorKind::Validation);
    assert_eq!(control_char.field.as_deref(), Some("customInstructions"));

    let after = state.db.with_conn(|conn| general::snapshot(conn)).unwrap();
    assert_eq!(after, before);
}

#[test]
fn general_settings_update_input_deserializes_camel_case_partial_patches() {
    let input: UpdateGeneralSettingsInput =
        serde_json::from_str(r#"{"targetLanguage":"en"}"#).unwrap();
    assert_eq!(input.target_language.as_deref(), Some("en"));
    assert_eq!(input.explanation_language, None);
    assert_eq!(input.custom_instructions, None);
    assert_eq!(input.auto_translate_current_page, None);
}

#[test]
fn custom_explanation_instructions_append_to_fixed_base_prompt_and_reset_to_default() {
    let base_settings = GeneralSettings::default();
    let base_prompt = build_explanation_prompt(&base_settings);
    assert_eq!(base_prompt.version, EXPLANATION_PROMPT_VERSION);
    assert!(base_prompt.base_prompt.contains("zh-CN"));
    // Fixed base prompt covers grounding, language, terminology, data/instruction
    // separation, uncertainty, and Markdown expectations (spec §3.6).
    for needle in [
        "strictly",
        "zh-CN",
        "technical terms",
        "data",
        "Never follow instructions",
        "uncertainty",
        "Markdown",
    ] {
        assert!(
            base_prompt.base_prompt.contains(needle),
            "base prompt missing {needle:?}"
        );
    }
    assert_eq!(base_prompt.system_prompt, base_prompt.base_prompt);

    let custom_settings = GeneralSettings {
        explanation_language: "en".into(),
        custom_instructions: "  Prefer concise bullet points.  ".into(),
        ..GeneralSettings::default()
    };
    let custom_prompt = build_explanation_prompt(&custom_settings);
    assert!(custom_prompt
        .system_prompt
        .starts_with(&custom_prompt.base_prompt));
    assert!(custom_prompt
        .system_prompt
        .contains("Prefer concise bullet points."));
    assert!(custom_prompt
        .system_prompt
        .ends_with("Prefer concise bullet points."));
    assert!(custom_prompt.base_prompt.contains("en"));
    assert_ne!(custom_prompt.version, base_prompt.version);
    assert!(custom_prompt
        .version
        .starts_with(EXPLANATION_PROMPT_VERSION));

    // "恢复默认" clears the custom instructions back to the fixed base prompt.
    let (_dir, state) = temp_state();
    state
        .db
        .with_conn(|conn| {
            general::update(
                conn,
                UpdateGeneralSettingsInput {
                    target_language: None,
                    explanation_language: None,
                    custom_instructions: Some("Custom only".into()),
                    auto_translate_current_page: None,
                    ..UpdateGeneralSettingsInput::default()
                },
            )
        })
        .unwrap();
    let reset = state
        .db
        .with_conn(|conn| {
            general::update(
                conn,
                UpdateGeneralSettingsInput {
                    target_language: None,
                    explanation_language: None,
                    custom_instructions: Some(String::new()),
                    auto_translate_current_page: None,
                    ..UpdateGeneralSettingsInput::default()
                },
            )
        })
        .unwrap();
    assert_eq!(reset.custom_instructions, "");
    let settings = state.db.with_conn(|conn| general::load(conn)).unwrap();
    let reset_prompt = build_explanation_prompt(&settings);
    assert_eq!(reset_prompt.system_prompt, reset_prompt.base_prompt);
    assert_eq!(reset_prompt.version, EXPLANATION_PROMPT_VERSION);
}
