//! Ignored real-Provider smoke tests (ticket 18 / §10.3).
//!
//! These are never run by default and never read Keychain or app settings.
//! They only use explicit environment variables supplied by the operator:
//!
//!   PRPA_OLLAMA_SMOKE_MODEL=qwen3.8:27b-mlx cargo test --release \
//!     --test real_provider_smoke real_ollama -- --ignored --nocapture
//!   PRPA_OPENAI_SMOKE_MODEL=gpt-4o-mini OPENAI_API_KEY=... cargo test --release \
//!     --test real_provider_smoke real_openai -- --ignored --nocapture
//!   PRPA_ANTHROPIC_SMOKE_MODEL=claude-... ANTHROPIC_API_KEY=... cargo test --release \
//!     --test real_provider_smoke real_anthropic -- --ignored --nocapture
//!
//! The request sends only a fixed short greeting; it never sends paper text.

use paper_reading_assistant_lib::platform::secrets::SecretString;
use paper_reading_assistant_lib::providers::registry::ProviderRegistry;
use paper_reading_assistant_lib::providers::types::{
    ChatMessage, ChatRequest, ChatRole, ProviderConfig, ProviderKind, ProviderPreset,
    ProviderRuntime, ResponseFormat,
};
use std::time::{Duration, Instant};

fn smoke_request(model: &str) -> ChatRequest {
    ChatRequest {
        model: model.to_string(),
        messages: vec![ChatMessage {
            role: ChatRole::User,
            content: "Reply with the single word OK.".into(),
        }],
        temperature: Some(0.0),
        max_output_tokens: Some(128),
        response_format: ResponseFormat::Text,
        reasoning_enabled: Some(false),
    }
}

fn env_model(key: &str) -> String {
    std::env::var(key).unwrap_or_else(|_| panic!("set {key} to run this ignored smoke test"))
}

fn env_key(key: &str) -> SecretString {
    SecretString::new(
        std::env::var(key).unwrap_or_else(|_| panic!("set {key} to run this ignored smoke test")),
    )
}

async fn assert_chat_smoke(runtime: ProviderRuntime, label: &str) {
    let registry = ProviderRegistry::new();
    let start = Instant::now();
    let response = registry
        .chat(&runtime, smoke_request(&runtime.config.models[0]))
        .await
        .unwrap_or_else(|err| panic!("{label} smoke failed: {err}"));
    let elapsed = start.elapsed();
    assert!(
        elapsed <= Duration::from_secs(120),
        "{label} smoke took {elapsed:?}"
    );
    assert!(
        !response.text.trim().is_empty(),
        "{label} returned an empty response"
    );
    println!(
        "REAL_SMOKE {label}: model={} elapsed_ms={:.1} text={:?}",
        runtime.config.models[0],
        elapsed.as_secs_f64() * 1000.0,
        response.text.chars().take(80).collect::<String>()
    );
}

#[tokio::test]
#[ignore = "manual real Provider smoke; set PRPA_OLLAMA_SMOKE_MODEL"]
async fn real_ollama_chat_smoke() {
    let model = env_model("PRPA_OLLAMA_SMOKE_MODEL");
    let config = ProviderConfig {
        id: "ollama".into(),
        preset: Some(ProviderPreset::Ollama),
        kind: ProviderKind::Ollama,
        label: "Ollama（本地）".into(),
        base_url: std::env::var("PRPA_OLLAMA_BASE_URL")
            .unwrap_or_else(|_| "http://127.0.0.1:11434".into()),
        models: vec![model],
        enabled: true,
        api_key_hint: None,
        created_at: String::new(),
        updated_at: String::new(),
    };
    assert_chat_smoke(
        ProviderRuntime {
            config,
            api_key: None,
            disclosure_acknowledged: true,
        },
        "ollama",
    )
    .await;
}

#[tokio::test]
#[ignore = "manual real Provider smoke; set OPENAI_API_KEY and PRPA_OPENAI_SMOKE_MODEL"]
async fn real_openai_chat_smoke() {
    let model = env_model("PRPA_OPENAI_SMOKE_MODEL");
    let config = ProviderConfig {
        id: "openai".into(),
        preset: Some(ProviderPreset::OpenAi),
        kind: ProviderKind::OpenAiCompatible,
        label: "OpenAI".into(),
        base_url: std::env::var("PRPA_OPENAI_BASE_URL")
            .unwrap_or_else(|_| "https://api.openai.com/v1".into()),
        models: vec![model],
        enabled: true,
        api_key_hint: None,
        created_at: String::new(),
        updated_at: String::new(),
    };
    assert_chat_smoke(
        ProviderRuntime {
            config,
            api_key: Some(env_key("OPENAI_API_KEY")),
            disclosure_acknowledged: true,
        },
        "openai",
    )
    .await;
}

#[tokio::test]
#[ignore = "manual real Provider smoke; set ANTHROPIC_API_KEY and PRPA_ANTHROPIC_SMOKE_MODEL"]
async fn real_anthropic_chat_smoke() {
    let model = env_model("PRPA_ANTHROPIC_SMOKE_MODEL");
    let config = ProviderConfig {
        id: "anthropic".into(),
        preset: Some(ProviderPreset::Anthropic),
        kind: ProviderKind::Anthropic,
        label: "Anthropic".into(),
        base_url: std::env::var("PRPA_ANTHROPIC_BASE_URL")
            .unwrap_or_else(|_| "https://api.anthropic.com".into()),
        models: vec![model],
        enabled: true,
        api_key_hint: None,
        created_at: String::new(),
        updated_at: String::new(),
    };
    assert_chat_smoke(
        ProviderRuntime {
            config,
            api_key: Some(env_key("ANTHROPIC_API_KEY")),
            disclosure_acknowledged: true,
        },
        "anthropic",
    )
    .await;
}
