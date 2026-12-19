mod support;

use paper_reading_assistant_lib::db::Database;
use paper_reading_assistant_lib::error::ErrorKind;
use paper_reading_assistant_lib::platform::secrets::{MemorySecretStore, SecretStore};
use paper_reading_assistant_lib::providers::privacy::PrivacyAcknowledgement;
use paper_reading_assistant_lib::providers::registry::ProviderRegistry;
use paper_reading_assistant_lib::providers::retry::{RecordingSleeper, RetryPolicy};
use paper_reading_assistant_lib::providers::service;
use paper_reading_assistant_lib::providers::types::{
    OllamaStatus, ProviderConfigInput, ProviderKind, ProviderPreset, ProviderSaveKeyInput,
    ProviderTestInput,
};
use paper_reading_assistant_lib::settings;
use std::sync::Arc;
use support::{MockHttpServer, MockResponse};

fn temp_db() -> (tempfile::TempDir, Arc<Database>) {
    let dir = tempfile::tempdir().unwrap();
    let db =
        Database::open_at(&dir.path().join("library.db"), &dir.path().join("backups")).unwrap();
    (dir, Arc::new(db))
}

fn registry() -> ProviderRegistry {
    let sleeper = Arc::new(RecordingSleeper::new());
    let policy = RetryPolicy::fast_for_tests(sleeper);
    ProviderRegistry::with_client_and_policy(reqwest::Client::new(), policy)
}

#[tokio::test]
async fn ollama_probe_reports_running_unavailable_and_not_detected() {
    let running = MockHttpServer::start(|req, _idx| {
        assert_eq!(req.path, "/api/tags");
        MockResponse::json(
            200,
            serde_json::json!({ "models": [{ "name": "translategemma:12b" }, { "name": "qwen3.5:8b" }] }),
        )
    });
    let reg = registry();
    let probe = reg.probe_ollama(&running.base_url()).await;
    assert_eq!(
        probe.status,
        OllamaStatus::Running,
        "requests: {:?}",
        running.requests()
    );
    assert_eq!(probe.models, vec!["translategemma:12b", "qwen3.5:8b"]);
    assert_eq!(running.request_count(), 1);
    assert_eq!(running.requests()[0].path, "/api/tags");

    let unavailable = MockHttpServer::start(|_req, _idx| {
        MockResponse::json(500, serde_json::json!({ "error": "boom" }))
    });
    let probe = reg.probe_ollama(&unavailable.base_url()).await;
    assert_eq!(probe.status, OllamaStatus::Unavailable);
    assert!(probe.models.is_empty());

    let probe = reg.probe_ollama("http://127.0.0.1:1").await;
    assert_eq!(probe.status, OllamaStatus::NotDetected);
    assert!(probe.models.is_empty());
}

#[tokio::test]
async fn refresh_models_success_persists_and_failure_preserves_previous_list() {
    let server = MockHttpServer::start_sequence(vec![
        MockResponse::json(
            200,
            serde_json::json!({ "data": [{ "id": "gpt-6-luna" }, { "id": "gpt-6.3-astra" }] }),
        ),
        MockResponse::json(500, serde_json::json!({ "error": { "message": "down" } })),
    ]);
    let (_dir, db) = temp_db();
    let secrets = MemorySecretStore::new();
    let config = ProviderConfigInput {
        id: Some("openai".into()),
        preset: Some(ProviderPreset::OpenAi),
        kind: ProviderKind::OpenAiCompatible,
        label: "OpenAI".into(),
        base_url: format!("{}/v1", server.base_url()),
        enabled: None,
    };
    db.with_conn(|conn| {
        service::save_key(
            conn,
            &secrets,
            ProviderSaveKeyInput {
                config,
                api_key: "sk-openai-refresh-123456".into(),
            },
        )
    })
    .unwrap();

    let reg = registry();
    let (runtime_config, key) = db
        .with_conn(|conn| {
            let config = service::resolve_config(conn, "openai")?;
            let key = secrets.get_secret("provider:openai")?;
            Ok((config, key))
        })
        .unwrap();
    let key = key.unwrap();
    let models = reg.list_models(&runtime_config, Some(&key)).await.unwrap();
    assert_eq!(models.len(), 2);
    db.with_conn(|conn| service::update_provider_models(conn, "openai", models))
        .unwrap();

    // Second refresh fails; the stored previous list must remain.
    let err = reg
        .list_models(&runtime_config, Some(&key))
        .await
        .unwrap_err();
    assert_eq!(err.kind, ErrorKind::ProviderRequest);
    let snapshot = db.with_conn(|conn| service::snapshot(conn)).unwrap();
    let openai = snapshot
        .providers
        .iter()
        .find(|p| p.id == "openai")
        .unwrap();
    assert_eq!(openai.models, vec!["gpt-6-luna", "gpt-6.3-astra"]);

    // Discovery is a transient-retry GET sequence and sends no paper content.
    let requests = server.requests();
    assert_eq!(
        requests.len(),
        4,
        "one success + three bounded retry attempts"
    );
    assert!(requests.iter().all(|r| r.method == "GET"));
    assert!(requests.iter().all(|r| r.body.is_empty()));
}

#[tokio::test]
async fn test_connection_uses_draft_values_and_saved_key_without_persisting() {
    let server = MockHttpServer::start(|req, _idx| {
        assert_eq!(req.path, "/v1/models");
        assert_eq!(
            req.header("authorization"),
            Some("Bearer sk-saved-key-123456")
        );
        MockResponse::json(200, serde_json::json!({ "data": [{ "id": "gpt-6-luna" }] }))
    });
    let (_dir, db) = temp_db();
    let secrets = MemorySecretStore::new();
    db.with_conn(|conn| {
        service::save_key(
            conn,
            &secrets,
            ProviderSaveKeyInput {
                config: ProviderConfigInput {
                    id: Some("openai".into()),
                    preset: Some(ProviderPreset::OpenAi),
                    kind: ProviderKind::OpenAiCompatible,
                    label: "OpenAI".into(),
                    base_url: format!("{}/v1", server.base_url()),
                    enabled: None,
                },
                api_key: "sk-saved-key-123456".into(),
            },
        )
    })
    .unwrap();
    let before = db.with_conn(|conn| service::snapshot(conn)).unwrap();

    let (config, key) = db
        .with_conn(|conn| {
            service::prepare_connection_test(
                conn,
                &secrets,
                ProviderTestInput {
                    provider_id: Some("openai".into()),
                    preset: Some(ProviderPreset::OpenAi),
                    kind: ProviderKind::OpenAiCompatible,
                    base_url: format!("{}/v1", server.base_url()),
                    api_key: None,
                },
            )
        })
        .unwrap();
    let result = registry()
        .test_connection(&config, key.as_ref())
        .await
        .unwrap();
    assert!(result.ok);
    assert_eq!(result.models, vec!["gpt-6-luna"]);
    let after = db.with_conn(|conn| service::snapshot(conn)).unwrap();
    assert_eq!(before, after, "connection test must not persist anything");
}

#[tokio::test]
async fn saved_key_is_never_sent_to_a_different_unsaved_base_url() {
    let server = MockHttpServer::start(|_req, _idx| {
        MockResponse::json(200, serde_json::json!({ "data": [{ "id": "gpt-6-luna" }] }))
    });
    let (_dir, db) = temp_db();
    let secrets = MemorySecretStore::new();
    db.with_conn(|conn| {
        service::save_key(
            conn,
            &secrets,
            ProviderSaveKeyInput {
                config: ProviderConfigInput {
                    id: Some("openai".into()),
                    preset: Some(ProviderPreset::OpenAi),
                    kind: ProviderKind::OpenAiCompatible,
                    label: "OpenAI".into(),
                    base_url: "https://api.openai.com/v1".into(),
                    enabled: None,
                },
                api_key: "sk-saved-secret-123456".into(),
            },
        )
    })
    .unwrap();

    // Saved key must not be attached to an unsaved different Base URL.
    let err = db
        .with_conn(|conn| {
            service::prepare_connection_test(
                conn,
                &secrets,
                ProviderTestInput {
                    provider_id: Some("openai".into()),
                    preset: Some(ProviderPreset::OpenAi),
                    kind: ProviderKind::OpenAiCompatible,
                    base_url: format!("{}/v1", server.base_url()),
                    api_key: None,
                },
            )
        })
        .unwrap_err();
    assert_eq!(err.kind, ErrorKind::Validation);
    assert_eq!(err.field.as_deref(), Some("apiKey"));
    assert_eq!(server.request_count(), 0, "no request may be sent");

    // A different kind/preset with the same URL must also refuse the saved key.
    let same_url = format!("{}/v1", server.base_url());
    db.with_conn(|conn| {
        service::save_config(
            conn,
            ProviderConfigInput {
                id: Some("openai".into()),
                preset: Some(ProviderPreset::OpenAi),
                kind: ProviderKind::OpenAiCompatible,
                label: "OpenAI".into(),
                base_url: same_url.clone(),
                enabled: None,
            },
        )
    })
    .unwrap();
    let err = db
        .with_conn(|conn| {
            service::prepare_connection_test(
                conn,
                &secrets,
                ProviderTestInput {
                    provider_id: Some("openai".into()),
                    preset: Some(ProviderPreset::Anthropic),
                    kind: ProviderKind::Anthropic,
                    base_url: same_url.clone(),
                    api_key: None,
                },
            )
        })
        .unwrap_err();
    assert_eq!(err.kind, ErrorKind::Validation);
    assert_eq!(err.field.as_deref(), Some("apiKey"));

    // An explicit replacement key is still allowed for a draft endpoint.
    let (config, key) = db
        .with_conn(|conn| {
            service::prepare_connection_test(
                conn,
                &secrets,
                ProviderTestInput {
                    provider_id: Some("openai".into()),
                    preset: Some(ProviderPreset::OpenAi),
                    kind: ProviderKind::OpenAiCompatible,
                    base_url: format!("{}/v1", server.base_url()),
                    api_key: Some("sk-explicit-draft-9999".into()),
                },
            )
        })
        .unwrap();
    assert_eq!(
        key.as_ref().unwrap().expose_secret(),
        "sk-explicit-draft-9999"
    );
    let result = registry().test_connection(&config, key.as_ref()).await;
    assert!(result.is_ok());
    assert_eq!(server.request_count(), 1);
}

#[test]
fn provider_runtime_uses_keychain_and_disclosure_gate() {
    let (_dir, db) = temp_db();
    let secrets = MemorySecretStore::new();
    db.with_conn(|conn| {
        service::save_key(
            conn,
            &secrets,
            ProviderSaveKeyInput {
                config: ProviderConfigInput {
                    id: Some("deepseek".into()),
                    preset: Some(ProviderPreset::DeepSeek),
                    kind: ProviderKind::OpenAiCompatible,
                    label: "DeepSeek".into(),
                    base_url: "https://api.deepseek.com/v1".into(),
                    enabled: None,
                },
                api_key: "sk-deepseek-spring-1234".into(),
            },
        )
    })
    .unwrap();

    let err = db
        .with_conn(|conn| service::ensure_disclosure_for_provider(conn, &secrets, "deepseek"))
        .unwrap_err();
    assert_eq!(err.kind, ErrorKind::Permission);
    assert_eq!(err.action.as_deref(), Some("show_privacy_disclosure"));

    db.with_conn(|conn| service::acknowledge_disclosure(conn, "deepseek"))
        .unwrap();
    let runtime = db
        .with_conn(|conn| service::ensure_disclosure_for_provider(conn, &secrets, "deepseek"))
        .unwrap();
    assert!(runtime.disclosure_acknowledged);
    assert_eq!(
        runtime.api_key.as_ref().unwrap().expose_secret(),
        "sk-deepseek-spring-1234"
    );
    let debug = format!("{runtime:?}");
    assert!(!debug.contains("sk-deepseek-spring-1234"));
}

#[test]
fn ollama_opt_in_and_local_url_validation() {
    let (_dir, db) = temp_db();
    // Saving enabled=false keeps default disabled.
    let summary = db
        .with_conn(|conn| {
            service::save_config(
                conn,
                ProviderConfigInput {
                    id: Some("ollama".into()),
                    preset: Some(ProviderPreset::Ollama),
                    kind: ProviderKind::Ollama,
                    label: "Ollama（本地）".into(),
                    base_url: "http://127.0.0.1:11434".into(),
                    enabled: Some(false),
                },
            )
        })
        .unwrap();
    assert!(!summary.enabled);

    let summary = db
        .with_conn(|conn| {
            service::save_config(
                conn,
                ProviderConfigInput {
                    id: Some("ollama".into()),
                    preset: Some(ProviderPreset::Ollama),
                    kind: ProviderKind::Ollama,
                    label: "Ollama（本地）".into(),
                    base_url: "http://127.0.0.1:11434/".into(),
                    enabled: Some(true),
                },
            )
        })
        .unwrap();
    assert!(summary.enabled);
    assert_eq!(summary.base_url, "http://127.0.0.1:11434");

    let err = db
        .with_conn(|conn| service::resolve_ollama_base_url(conn, Some("http://192.168.1.5:11434")))
        .unwrap_err();
    assert_eq!(err.kind, ErrorKind::Validation);
    assert_eq!(err.field.as_deref(), Some("baseUrl"));
}

#[test]
fn outdated_disclosure_version_requires_reacknowledgement() {
    let (_dir, db) = temp_db();
    let secrets = MemorySecretStore::new();
    db.with_conn(|conn| {
        let acks = vec![PrivacyAcknowledgement {
            provider_id: "openai".into(),
            base_url: "https://api.openai.com/v1".into(),
            disclosure_version: "2025-01-01.1".into(),
            acknowledged_at: "2025-01-01T00:00:00.000Z".into(),
        }];
        settings::set_json(conn, settings::KEY_PRIVACY_ACKNOWLEDGEMENTS, &acks)?;
        let snapshot = service::snapshot(conn)?;
        let openai = snapshot
            .providers
            .iter()
            .find(|p| p.id == "openai")
            .unwrap();
        assert!(!openai.privacy.acknowledged);
        assert!(openai.privacy.acknowledgement_outdated);
        assert!(openai.privacy.acknowledged_version.is_none());
        let err = service::ensure_disclosure_for_provider(conn, &secrets, "openai").unwrap_err();
        assert_eq!(err.kind, ErrorKind::Permission);
        assert_eq!(err.action.as_deref(), Some("show_privacy_disclosure"));

        // Re-confirming records the current disclosure version.
        let snapshot = service::acknowledge_disclosure(conn, "openai")?;
        let openai = snapshot
            .providers
            .iter()
            .find(|p| p.id == "openai")
            .unwrap();
        assert!(openai.privacy.acknowledged);
        assert!(!openai.privacy.acknowledgement_outdated);
        assert_eq!(
            openai.privacy.acknowledged_version.as_deref(),
            Some(paper_reading_assistant_lib::providers::DISCLOSURE_VERSION)
        );
        Ok(())
    })
    .unwrap();
}
