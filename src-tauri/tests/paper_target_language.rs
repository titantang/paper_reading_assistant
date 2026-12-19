use paper_reading_assistant_lib::error::ErrorKind;
use paper_reading_assistant_lib::library::{
    self, PaperMetadata, UpdatePaperInfoRequest, UpdatePaperMetadataRequest,
};
use paper_reading_assistant_lib::platform::paths::AppPaths;
use paper_reading_assistant_lib::settings::general::{self, UpdateGeneralSettingsInput};
use paper_reading_assistant_lib::state::AppState;
use paper_reading_assistant_lib::translation::{self, TranslationCacheKey};
use rusqlite::params;

const PAPER_ID: &str = "0193b1a0-0000-7000-8000-000000000001";
const TS: &str = "2026-12-19T00:00:00.000Z";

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

fn seed_paper(state: &AppState, target_language: Option<&str>) {
    state
        .db
        .with_conn(|conn| {
            conn.execute(
                "INSERT INTO papers
                   (id, title, authors_json, year, venue, doi, arxiv, target_language, tags_json, created_at, updated_at)
                 VALUES (?1, 'Original Title', '[\"Ada Lovelace\"]', 1843, NULL, NULL, NULL, ?2, '[]', ?3, ?3)",
                params![PAPER_ID, target_language, TS],
            )?;
            conn.execute(
                "INSERT INTO paper_files
                   (id, paper_id, sha256, relative_path, original_filename, byte_size, page_count, imported_at, updated_at)
                 VALUES ('file-1', ?1, 'file-hash-1', ?2, 'paper.pdf', 100, 1, ?3, ?3)",
                params![PAPER_ID, format!("library/pdfs/{PAPER_ID}.pdf"), TS],
            )?;
            Ok(())
        })
        .unwrap();
}

fn sample_metadata(title: &str) -> PaperMetadata {
    PaperMetadata {
        title: title.to_string(),
        authors: vec!["Ada Lovelace".into()],
        year: Some(1843),
        venue: Some("Journal".into()),
        doi: Some("10.1000/x".into()),
        arxiv: None,
    }
}

fn count_translation_entries(state: &AppState) -> i64 {
    state
        .db
        .with_conn(|conn| {
            conn.query_row("SELECT COUNT(*) FROM translation_entries", [], |row| {
                row.get(0)
            })
            .map_err(Into::into)
        })
        .unwrap()
}

fn cache_key(target_language: &str) -> TranslationCacheKey {
    TranslationCacheKey {
        file_sha256: "file-hash-1".into(),
        block_id: "p0_b0".into(),
        source_text_hash: "source-hash".into(),
        source_language: "en".into(),
        target_language: target_language.into(),
        provider_id: "openai".into(),
        model_id: "gpt-6-luna".into(),
        prompt_version: "translation-v1".into(),
        glossary_version: String::new(),
    }
}

#[test]
fn update_paper_info_sets_override_and_resets_to_follow_global() {
    let (_dir, state) = temp_state();
    seed_paper(&state, None);

    let updated = library::update_paper_info(
        &state.db,
        &UpdatePaperInfoRequest {
            paper_id: PAPER_ID.into(),
            metadata: PaperMetadata {
                title: "Edited Title".into(),
                ..sample_metadata("ignored")
            },
            target_language: Some("en".into()),
        },
    )
    .unwrap();
    assert_eq!(updated.title, "Edited Title");
    assert_eq!(updated.target_language.as_deref(), Some("en"));

    let stored: Option<String> = state
        .db
        .with_conn(|conn| {
            conn.query_row(
                "SELECT target_language FROM papers WHERE id = ?1",
                [PAPER_ID],
                |row| row.get(0),
            )
            .map_err(Into::into)
        })
        .unwrap();
    assert_eq!(stored.as_deref(), Some("en"));

    // Legacy metadata update leaves the per-Paper override untouched.
    let metadata_only = library::update_metadata(
        &state.db,
        &UpdatePaperMetadataRequest {
            paper_id: PAPER_ID.into(),
            metadata: sample_metadata("Metadata Only"),
        },
    )
    .unwrap();
    assert_eq!(metadata_only.target_language.as_deref(), Some("en"));

    // null/None in the combined info update means follow global (SQLite NULL).
    let reset = library::update_paper_info(
        &state.db,
        &UpdatePaperInfoRequest {
            paper_id: PAPER_ID.into(),
            metadata: sample_metadata("Reset"),
            target_language: None,
        },
    )
    .unwrap();
    assert_eq!(reset.target_language, None);
    let stored_after_reset: Option<String> = state
        .db
        .with_conn(|conn| {
            conn.query_row(
                "SELECT target_language FROM papers WHERE id = ?1",
                [PAPER_ID],
                |row| row.get(0),
            )
            .map_err(Into::into)
        })
        .unwrap();
    assert_eq!(stored_after_reset, None);
}

#[test]
fn update_paper_info_rejects_invalid_target_language_without_partial_update() {
    let (_dir, state) = temp_state();
    seed_paper(&state, Some("zh-CN"));

    let err = library::update_paper_info(
        &state.db,
        &UpdatePaperInfoRequest {
            paper_id: PAPER_ID.into(),
            metadata: sample_metadata("Must Not Save"),
            target_language: Some("not a language!".into()),
        },
    )
    .unwrap_err();
    assert_eq!(err.kind, ErrorKind::Validation);
    assert_eq!(err.field.as_deref(), Some("targetLanguage"));

    let summary = state
        .db
        .with_conn(|conn| library::list_papers(conn))
        .unwrap()
        .into_iter()
        .next()
        .unwrap();
    assert_eq!(summary.title, "Original Title");
    assert_eq!(summary.target_language.as_deref(), Some("zh-CN"));
}

#[test]
fn update_paper_info_request_deserializes_null_target_language_as_follow_global() {
    let request: UpdatePaperInfoRequest = serde_json::from_value(serde_json::json!({
        "paperId": PAPER_ID,
        "metadata": {
            "title": "JSON",
            "authors": [],
            "year": null,
            "venue": null,
            "doi": null,
            "arxiv": null
        },
        "targetLanguage": null
    }))
    .unwrap();
    assert_eq!(request.target_language, None);

    let with_override: UpdatePaperInfoRequest = serde_json::from_value(serde_json::json!({
        "paperId": PAPER_ID,
        "metadata": {
            "title": "JSON",
            "authors": [],
            "year": null,
            "venue": null,
            "doi": null,
            "arxiv": null
        },
        "targetLanguage": "ja"
    }))
    .unwrap();
    assert_eq!(with_override.target_language.as_deref(), Some("ja"));
}

#[test]
fn effective_target_language_uses_paper_override_or_global_default() {
    let (_dir, state) = temp_state();
    seed_paper(&state, None);

    let default_effective = state
        .db
        .with_conn(|conn| translation::resolve_target_language_for_paper(conn, PAPER_ID))
        .unwrap();
    assert_eq!(default_effective.target_language, "zh-CN");
    assert!(default_effective.follows_global);

    library::update_paper_info(
        &state.db,
        &UpdatePaperInfoRequest {
            paper_id: PAPER_ID.into(),
            metadata: sample_metadata("Override"),
            target_language: Some("en".into()),
        },
    )
    .unwrap();
    let overridden = state
        .db
        .with_conn(|conn| translation::resolve_target_language_for_paper(conn, PAPER_ID))
        .unwrap();
    assert_eq!(overridden.target_language, "en");
    assert!(!overridden.follows_global);

    // Changing the global language moves only papers that follow global.
    state
        .db
        .with_conn(|conn| {
            general::update(
                conn,
                UpdateGeneralSettingsInput {
                    target_language: Some("ja".into()),
                    explanation_language: None,
                    custom_instructions: None,
                    auto_translate_current_page: None,
                    ..UpdateGeneralSettingsInput::default()
                },
            )
        })
        .unwrap();
    let still_overridden = state
        .db
        .with_conn(|conn| translation::resolve_target_language_for_paper(conn, PAPER_ID))
        .unwrap();
    assert_eq!(still_overridden.target_language, "en");

    library::update_paper_info(
        &state.db,
        &UpdatePaperInfoRequest {
            paper_id: PAPER_ID.into(),
            metadata: sample_metadata("Follow Global"),
            target_language: None,
        },
    )
    .unwrap();
    let follows = state
        .db
        .with_conn(|conn| translation::resolve_target_language_for_paper(conn, PAPER_ID))
        .unwrap();
    assert_eq!(follows.target_language, "ja");
    assert!(follows.follows_global);
}

#[test]
fn translation_cache_is_keyed_by_target_language_and_language_changes_keep_entries() {
    let (_dir, state) = temp_state();
    seed_paper(&state, Some("zh-CN"));

    let zh_key = cache_key("zh-CN");
    let en_key = cache_key("en");
    let zh_entry = state
        .db
        .with_conn(|conn| translation::store_translation(conn, PAPER_ID, 0, &zh_key, "译文"))
        .unwrap();
    let en_entry = state
        .db
        .with_conn(|conn| translation::store_translation(conn, PAPER_ID, 0, &en_key, "English"))
        .unwrap();
    assert_eq!(zh_entry.translated_text, "译文");
    assert_eq!(zh_entry.target_language, "zh-CN");
    assert_eq!(en_entry.translated_text, "English");
    assert_eq!(en_entry.target_language, "en");
    assert_ne!(zh_entry.id, en_entry.id);
    assert_eq!(count_translation_entries(&state), 2);

    // Both language variants are retrievable independently.
    state
        .db
        .with_conn(|conn| {
            assert_eq!(
                translation::lookup_translation(conn, &zh_key)?
                    .unwrap()
                    .translated_text,
                "译文"
            );
            assert_eq!(
                translation::lookup_translation(conn, &en_key)?
                    .unwrap()
                    .translated_text,
                "English"
            );
            assert!(translation::lookup_translation(conn, &cache_key("fr"))?.is_none());
            Ok(())
        })
        .unwrap();

    // Same key updates the cached result instead of duplicating the row.
    state
        .db
        .with_conn(|conn| translation::store_translation(conn, PAPER_ID, 0, &zh_key, "新译文"))
        .unwrap();
    assert_eq!(count_translation_entries(&state), 2);
    let refreshed = state
        .db
        .with_conn(|conn| translation::lookup_translation(conn, &zh_key))
        .unwrap()
        .unwrap();
    assert_eq!(refreshed.translated_text, "新译文");
    assert_eq!(refreshed.id, zh_entry.id);

    // Changing the per-Paper target language and global language only affects
    // future requests; neither clears existing Translation Entries.
    library::update_paper_info(
        &state.db,
        &UpdatePaperInfoRequest {
            paper_id: PAPER_ID.into(),
            metadata: sample_metadata("Changed Language"),
            target_language: Some("en".into()),
        },
    )
    .unwrap();
    state
        .db
        .with_conn(|conn| {
            general::update(
                conn,
                UpdateGeneralSettingsInput {
                    target_language: Some("fr".into()),
                    explanation_language: None,
                    custom_instructions: None,
                    auto_translate_current_page: None,
                    ..UpdateGeneralSettingsInput::default()
                },
            )
        })
        .unwrap();
    assert_eq!(count_translation_entries(&state), 2);
    let effective = state
        .db
        .with_conn(|conn| translation::resolve_target_language_for_paper(conn, PAPER_ID))
        .unwrap();
    assert_eq!(effective.target_language, "en");
    state
        .db
        .with_conn(|conn| {
            assert!(translation::lookup_translation(conn, &zh_key)?.is_some());
            assert!(translation::lookup_translation(conn, &en_key)?.is_some());
            Ok(())
        })
        .unwrap();
}
