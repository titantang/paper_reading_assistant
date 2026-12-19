use paper_reading_assistant_lib::db::Database;
use paper_reading_assistant_lib::error::ErrorKind;
use paper_reading_assistant_lib::jobs::JobRegistry;
use paper_reading_assistant_lib::platform::secrets::{MemorySecretStore, SecretStore};
use paper_reading_assistant_lib::providers::service;
use paper_reading_assistant_lib::providers::types::{
    ProviderConfigInput, ProviderDeleteInput, ProviderKind, ProviderPreset, ProviderSaveKeyInput,
    ProviderTestInput, SetTaskDefaultInput, TaskSlot,
};
use std::sync::Arc;

fn temp_db() -> (tempfile::TempDir, Arc<Database>) {
    let dir = tempfile::tempdir().unwrap();
    let db =
        Database::open_at(&dir.path().join("library.db"), &dir.path().join("backups")).unwrap();
    (dir, Arc::new(db))
}

fn openai_input() -> ProviderConfigInput {
    ProviderConfigInput {
        id: Some("openai".into()),
        preset: Some(ProviderPreset::OpenAi),
        kind: ProviderKind::OpenAiCompatible,
        label: "OpenAI".into(),
        base_url: "https://api.openai.com/v1/".into(),
        enabled: None,
    }
}

#[test]
fn snapshot_lists_preset_cards_without_secrets_and_ollama_disabled_by_default() {
    let (_dir, db) = temp_db();
    let snapshot = db.with_conn(|conn| service::snapshot(conn)).unwrap();
    let ids: Vec<&str> = snapshot.providers.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, vec!["openai", "anthropic", "deepseek", "ollama"]);
    assert_eq!(snapshot.disclosure_version, "2026-12-19.1");

    let ollama = snapshot
        .providers
        .iter()
        .find(|p| p.id == "ollama")
        .unwrap();
    assert!(!ollama.enabled, "Ollama must be disabled by default");
    assert!(ollama.local);
    assert!(!ollama.privacy.requires_disclosure);

    let deepseek = snapshot
        .providers
        .iter()
        .find(|p| p.id == "deepseek")
        .unwrap();
    assert!(deepseek.deepseek_risk);
    assert!(deepseek.risk_notice.is_some());
    assert!(deepseek.cloud);
}

#[test]
fn saving_key_stores_only_in_secret_store_and_masked_hint_in_sqlite() {
    let (_dir, db) = temp_db();
    let secrets = MemorySecretStore::new();
    let key = "sk-proj-super-secret-value-1234";

    db.with_conn(|conn| {
        service::save_key(
            conn,
            &secrets,
            ProviderSaveKeyInput {
                config: openai_input(),
                api_key: key.to_string(),
            },
        )
    })
    .unwrap();

    assert_eq!(
        secrets
            .get_secret("provider:openai")
            .unwrap()
            .unwrap()
            .expose_secret(),
        key
    );
    let raw_settings: String = db
        .with_conn(|conn| {
            let mut stmt = conn.prepare("SELECT value_json FROM settings").unwrap();
            let rows = stmt
                .query_map([], |r| r.get::<_, String>(0))
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap();
            Ok(rows.join("\n"))
        })
        .unwrap();
    assert!(
        !raw_settings.contains(key),
        "plaintext key leaked into SQLite"
    );
    assert!(
        raw_settings.contains("…1234"),
        "masked hint missing: {raw_settings}"
    );

    let snapshot = db.with_conn(|conn| service::snapshot(conn)).unwrap();
    let openai = snapshot
        .providers
        .iter()
        .find(|p| p.id == "openai")
        .unwrap();
    assert!(openai.has_key);
    assert_eq!(openai.key_hint.as_deref(), Some("…1234"));
    assert!(openai.saved);
    assert_eq!(openai.base_url, "https://api.openai.com/v1");
    let serialized = serde_json::to_string(&snapshot).unwrap();
    assert!(!serialized.contains(key));
}

#[test]
fn saving_key_rolls_back_secret_when_database_write_fails() {
    struct FailingSecrets {
        inner: MemorySecretStore,
    }
    impl SecretStore for FailingSecrets {
        fn set_secret(
            &self,
            account: &str,
            secret: &paper_reading_assistant_lib::platform::secrets::SecretString,
        ) -> Result<(), paper_reading_assistant_lib::error::AppError> {
            self.inner.set_secret(account, secret)
        }
        fn get_secret(
            &self,
            account: &str,
        ) -> Result<
            Option<paper_reading_assistant_lib::platform::secrets::SecretString>,
            paper_reading_assistant_lib::error::AppError,
        > {
            self.inner.get_secret(account)
        }
        fn delete_secret(
            &self,
            account: &str,
        ) -> Result<(), paper_reading_assistant_lib::error::AppError> {
            self.inner.delete_secret(account)
        }
    }
    let secrets = FailingSecrets {
        inner: MemorySecretStore::new(),
    };
    let (_dir, db) = temp_db();
    // Make the settings table unwritable for this connection once.
    db.with_conn(|conn| {
        conn.execute_batch(
            "CREATE TRIGGER block_settings BEFORE INSERT ON settings BEGIN SELECT RAISE(ABORT, 'blocked'); END;",
        )?;
        Ok(())
    })
    .unwrap();
    let err = db
        .with_conn(|conn| {
            service::save_key(
                conn,
                &secrets,
                ProviderSaveKeyInput {
                    config: openai_input(),
                    api_key: "sk-rollback-me-5678".into(),
                },
            )
        })
        .unwrap_err();
    assert_eq!(err.kind, ErrorKind::Database);
    assert!(
        secrets
            .inner
            .get_secret("provider:openai")
            .unwrap()
            .is_none(),
        "new secret must be removed when the config write fails"
    );
    let count: i64 = db
        .with_conn(|conn| {
            Ok(conn
                .query_row("SELECT COUNT(*) FROM settings", [], |r| r.get(0))
                .unwrap())
        })
        .unwrap();
    assert_eq!(count, 0);
}

#[test]
fn delete_key_clears_keychain_and_hint_and_is_idempotent() {
    let (_dir, db) = temp_db();
    let secrets = MemorySecretStore::new();
    db.with_conn(|conn| {
        service::save_key(
            conn,
            &secrets,
            ProviderSaveKeyInput {
                config: openai_input(),
                api_key: "sk-proj-delete-me-9999".into(),
            },
        )?;
        service::delete_key(conn, &secrets, "openai")
    })
    .unwrap();
    assert!(secrets.get_secret("provider:openai").unwrap().is_none());
    let snapshot = db.with_conn(|conn| service::snapshot(conn)).unwrap();
    let openai = snapshot
        .providers
        .iter()
        .find(|p| p.id == "openai")
        .unwrap();
    assert!(!openai.has_key);
    assert!(openai.key_hint.is_none());
    // Second delete is a safe no-op.
    db.with_conn(|conn| service::delete_key(conn, &secrets, "openai"))
        .unwrap();
}

#[test]
fn save_config_validates_input_and_cancel_does_not_create_partial_record() {
    let (_dir, db) = temp_db();
    let err = db
        .with_conn(|conn| {
            service::save_config(
                conn,
                ProviderConfigInput {
                    id: None,
                    preset: None,
                    kind: ProviderKind::OpenAiCompatible,
                    label: "Custom".into(),
                    base_url: "not-a-url".into(),
                    enabled: None,
                },
            )
        })
        .unwrap_err();
    assert_eq!(err.kind, ErrorKind::Validation);
    assert_eq!(err.field.as_deref(), Some("baseUrl"));
    let snapshot = db.with_conn(|conn| service::snapshot(conn)).unwrap();
    assert_eq!(snapshot.providers.len(), 4);

    // Ollama base URL must point at localhost (network boundary).
    let err = db
        .with_conn(|conn| {
            service::save_config(
                conn,
                ProviderConfigInput {
                    id: Some("ollama".into()),
                    preset: Some(ProviderPreset::Ollama),
                    kind: ProviderKind::Ollama,
                    label: "Ollama".into(),
                    base_url: "http://example.com:11434".into(),
                    enabled: Some(true),
                },
            )
        })
        .unwrap_err();
    assert_eq!(err.kind, ErrorKind::Validation);
    assert_eq!(err.field.as_deref(), Some("baseUrl"));
}

#[test]
fn task_defaults_are_independent_and_deleting_used_provider_requires_confirmation() {
    let (_dir, db) = temp_db();
    let secrets = MemorySecretStore::new();
    let jobs = JobRegistry::new();

    db.with_conn(|conn| {
        service::save_key(
            conn,
            &secrets,
            ProviderSaveKeyInput {
                config: openai_input(),
                api_key: "sk-openai-123456".into(),
            },
        )?;
        service::set_task_default(
            conn,
            SetTaskDefaultInput {
                task: TaskSlot::Translation,
                default: Some(paper_reading_assistant_lib::providers::types::TaskDefault {
                    provider_id: "openai".into(),
                    model: "gpt-6-luna".into(),
                }),
            },
        )
    })
    .unwrap();

    let snapshot = db.with_conn(|conn| service::snapshot(conn)).unwrap();
    assert_eq!(
        snapshot.task_defaults.translation.as_ref().unwrap().model,
        "gpt-6-luna"
    );
    assert!(snapshot.task_defaults.explanation.is_none());

    // Deleting without clearing is refused and leaves everything intact.
    let err = db
        .with_conn(|conn| {
            service::delete_provider(
                conn,
                &secrets,
                &jobs,
                ProviderDeleteInput {
                    provider_id: "openai".into(),
                    clear_defaults: false,
                },
            )
        })
        .unwrap_err();
    assert_eq!(err.kind, ErrorKind::Conflict);
    assert!(secrets.get_secret("provider:openai").unwrap().is_some());

    // Confirming clears only affected defaults, removes key, cancels jobs, no auto-substitute.
    let job = jobs.register_for_provider("openai");
    let result = db
        .with_conn(|conn| {
            service::delete_provider(
                conn,
                &secrets,
                &jobs,
                ProviderDeleteInput {
                    provider_id: "openai".into(),
                    clear_defaults: true,
                },
            )
        })
        .unwrap();
    assert_eq!(result.cleared_defaults, vec!["translation".to_string()]);
    assert_eq!(result.cancelled_jobs, vec![job.job_id.clone()]);
    assert!(job.token.is_cancelled());
    assert!(secrets.get_secret("provider:openai").unwrap().is_none());
    let snapshot = db.with_conn(|conn| service::snapshot(conn)).unwrap();
    assert!(snapshot.task_defaults.translation.is_none());
    let openai = snapshot
        .providers
        .iter()
        .find(|p| p.id == "openai")
        .unwrap();
    assert!(!openai.saved);
    assert!(!openai.has_key);
}

#[test]
fn missing_default_is_actionable_and_ollama_requires_opt_in() {
    let (_dir, db) = temp_db();
    let err = db
        .with_conn(|conn| service::require_task_default(conn, TaskSlot::Translation))
        .unwrap_err();
    assert_eq!(err.kind, ErrorKind::Validation);
    assert_eq!(err.action.as_deref(), Some("open_settings:providers"));

    let err = db
        .with_conn(|conn| {
            service::set_task_default(
                conn,
                SetTaskDefaultInput {
                    task: TaskSlot::Translation,
                    default: Some(paper_reading_assistant_lib::providers::types::TaskDefault {
                        provider_id: "ollama".into(),
                        model: "translategemma:12b".into(),
                    }),
                },
            )
        })
        .unwrap_err();
    assert_eq!(err.kind, ErrorKind::Validation);
    assert_eq!(err.action.as_deref(), Some("open_settings:providers"));

    // Local Ollama defaults reject cloud-tagged model names outright.
    db.with_conn(|conn| {
        service::save_config(
            conn,
            ProviderConfigInput {
                id: Some("ollama".into()),
                preset: Some(ProviderPreset::Ollama),
                kind: ProviderKind::Ollama,
                label: "Ollama（本地）".into(),
                base_url: "http://127.0.0.1:11434".into(),
                enabled: Some(true),
            },
        )
    })
    .unwrap();
    let err = db
        .with_conn(|conn| {
            service::set_task_default(
                conn,
                SetTaskDefaultInput {
                    task: TaskSlot::Translation,
                    default: Some(paper_reading_assistant_lib::providers::types::TaskDefault {
                        provider_id: "ollama".into(),
                        model: "gpt-oss:120b-cloud".into(),
                    }),
                },
            )
        })
        .unwrap_err();
    assert_eq!(err.kind, ErrorKind::Validation);
    assert_eq!(err.field.as_deref(), Some("model"));
}

#[test]
fn privacy_acknowledgement_is_versioned_and_keyed_by_provider_and_base_url() {
    let (_dir, db) = temp_db();
    let snapshot = db
        .with_conn(|conn| service::acknowledge_disclosure(conn, "deepseek"))
        .unwrap();
    let deepseek = snapshot
        .providers
        .iter()
        .find(|p| p.id == "deepseek")
        .unwrap();
    assert!(deepseek.privacy.acknowledged);
    assert!(deepseek.privacy.disclosure.deepseek_warning.is_some());
    assert_eq!(
        deepseek.privacy.disclosure.version,
        snapshot.disclosure_version
    );

    // Changing the endpoint invalidates the acknowledgement.
    db.with_conn(|conn| {
        service::save_config(
            conn,
            ProviderConfigInput {
                id: Some("deepseek".into()),
                preset: Some(ProviderPreset::DeepSeek),
                kind: ProviderKind::OpenAiCompatible,
                label: "DeepSeek".into(),
                base_url: "https://deepseek.example.com/v1".into(),
                enabled: None,
            },
        )
    })
    .unwrap();
    let snapshot = db.with_conn(|conn| service::snapshot(conn)).unwrap();
    let deepseek = snapshot
        .providers
        .iter()
        .find(|p| p.id == "deepseek")
        .unwrap();
    assert!(!deepseek.privacy.acknowledged);
    assert!(deepseek.privacy.requires_disclosure);

    // Revoke removes the acknowledgement.
    db.with_conn(|conn| {
        service::acknowledge_disclosure(conn, "deepseek")?;
        service::revoke_disclosure(conn, "deepseek", Some("https://deepseek.example.com/v1"))
    })
    .unwrap();
    let snapshot = db.with_conn(|conn| service::snapshot(conn)).unwrap();
    let deepseek = snapshot
        .providers
        .iter()
        .find(|p| p.id == "deepseek")
        .unwrap();
    assert!(!deepseek.privacy.acknowledged);
    assert!(snapshot.privacy_acknowledgements.is_empty());

    // Ollama is exempt from disclosure.
    let err = db
        .with_conn(|conn| service::acknowledge_disclosure(conn, "ollama"))
        .unwrap_err();
    assert_eq!(err.kind, ErrorKind::Validation);
}

#[test]
fn test_connection_input_deserializes_without_debugging_secrets() {
    // The DTO shape is part of the IPC contract (camelCase).
    let input: ProviderTestInput = serde_json::from_str(
        r#"{"providerId":"openai","preset":"openai","kind":"openai_compatible","baseUrl":"https://api.openai.com/v1","apiKey":"sk-test-12345678"}"#,
    )
    .unwrap();
    assert_eq!(input.provider_id.as_deref(), Some("openai"));
    assert_eq!(input.base_url, "https://api.openai.com/v1");
}
