mod support;

use paper_reading_assistant_lib::error::ErrorKind;
use paper_reading_assistant_lib::platform::secrets::SecretString;
use paper_reading_assistant_lib::providers::registry::ProviderRegistry;
use paper_reading_assistant_lib::providers::retry::{RecordingSleeper, RetryPolicy};
use paper_reading_assistant_lib::providers::types::{
    ChatMessage, ChatRequest, ChatRole, ProviderConfig, ProviderKind, ProviderPreset,
    ProviderRuntime, ResponseFormat, TranslationBlock, TranslationRequest,
};
use paper_reading_assistant_lib::providers::{ChatProvider, TranslationProvider};
use serde_json::json;
use std::sync::Arc;
use std::time::Duration;
use support::{MockHttpServer, MockResponse};

fn config_for(
    id: &str,
    preset: Option<ProviderPreset>,
    kind: ProviderKind,
    base_url: &str,
    enabled: bool,
) -> ProviderConfig {
    ProviderConfig {
        id: id.to_string(),
        preset,
        kind,
        label: id.to_string(),
        base_url: base_url.to_string(),
        models: Vec::new(),
        enabled,
        api_key_hint: None,
        created_at: "2026-12-19T00:00:00.000Z".into(),
        updated_at: "2026-12-19T00:00:00.000Z".into(),
    }
}

fn openai_config(base_url: &str) -> ProviderConfig {
    config_for(
        "openai",
        Some(ProviderPreset::OpenAi),
        ProviderKind::OpenAiCompatible,
        base_url,
        true,
    )
}

fn deepseek_config(base_url: &str) -> ProviderConfig {
    config_for(
        "deepseek",
        Some(ProviderPreset::DeepSeek),
        ProviderKind::OpenAiCompatible,
        base_url,
        true,
    )
}

fn anthropic_config(base_url: &str) -> ProviderConfig {
    config_for(
        "anthropic",
        Some(ProviderPreset::Anthropic),
        ProviderKind::Anthropic,
        base_url,
        true,
    )
}

fn ollama_config(base_url: &str, enabled: bool) -> ProviderConfig {
    config_for(
        "ollama",
        Some(ProviderPreset::Ollama),
        ProviderKind::Ollama,
        base_url,
        enabled,
    )
}

fn make_runtime(
    config: ProviderConfig,
    api_key: Option<&str>,
    acknowledged: bool,
) -> ProviderRuntime {
    ProviderRuntime {
        config,
        api_key: api_key.map(SecretString::new),
        disclosure_acknowledged: acknowledged,
    }
}

fn registry_with_recording_sleeper() -> (ProviderRegistry, Arc<RecordingSleeper>) {
    let sleeper = Arc::new(RecordingSleeper::new());
    let policy = RetryPolicy::fast_for_tests(sleeper.clone());
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(2))
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap();
    (
        ProviderRegistry::with_client_and_policy(client, policy),
        sleeper,
    )
}

fn simple_chat_request(model: &str, text: &str) -> ChatRequest {
    ChatRequest {
        model: model.to_string(),
        messages: vec![
            ChatMessage {
                role: ChatRole::System,
                content: "system prompt".into(),
            },
            ChatMessage {
                role: ChatRole::User,
                content: text.to_string(),
            },
        ],
        temperature: Some(0.2),
        max_output_tokens: Some(256),
        response_format: ResponseFormat::Text,
        reasoning_enabled: None,
    }
}

fn translation_request(model: &str) -> TranslationRequest {
    TranslationRequest {
        model: model.to_string(),
        target_language: "zh-CN".into(),
        source_language: Some("en".into()),
        context_prefix: Some("Paper: Attention".into()),
        blocks: vec![
            TranslationBlock {
                block_id: "p0_b0".into(),
                text: "Hello world".into(),
            },
            TranslationBlock {
                block_id: "p0_b1".into(),
                text: "Second block".into(),
            },
        ],
    }
}

#[test]
fn capability_descriptors_differ_by_adapter_and_preset() {
    let registry = ProviderRegistry::new();
    let openai = registry.capabilities(&openai_config("https://api.openai.com/v1"));
    assert!(openai.cloud && !openai.local && openai.json_schema && openai.json_object);
    assert!(openai.streaming && openai.prompt_cache && openai.reasoning_toggle);
    assert!(openai.context_window >= 1_000_000);

    let deepseek = registry.capabilities(&deepseek_config("https://api.deepseek.com/v1"));
    assert!(deepseek.cloud && !deepseek.json_schema && deepseek.json_object);
    assert!(deepseek.context_window >= 1_000_000);

    let anthropic = registry.capabilities(&anthropic_config("https://api.anthropic.com"));
    assert!(anthropic.cloud && anthropic.json_schema && !anthropic.json_object);
    assert_eq!(anthropic.max_output_tokens, 128_000);

    let ollama = registry.capabilities(&ollama_config("http://127.0.0.1:11434", false));
    assert!(ollama.local && !ollama.cloud && ollama.json_schema && ollama.streaming);
    assert_eq!(ollama.context_window, 8_192);
}

#[tokio::test]
async fn openai_compatible_chat_sends_expected_request_and_parses_response() {
    let server = MockHttpServer::start(|_req, _idx| {
        MockResponse::json(
            200,
            json!({
                "model": "gpt-6-luna",
                "choices": [{
                    "message": { "role": "assistant", "content": "Hello back" },
                    "finish_reason": "stop"
                }],
                "usage": { "prompt_tokens": 12, "completion_tokens": 4 }
            }),
        )
    });
    let (registry, _) = registry_with_recording_sleeper();
    let runtime = make_runtime(
        openai_config(&format!("{}/v1", server.base_url())),
        Some("sk-openai-secret-123456"),
        true,
    );
    let response = registry
        .chat(&runtime, simple_chat_request("gpt-6-luna", "Hi"))
        .await
        .unwrap();
    assert_eq!(response.text, "Hello back");
    assert_eq!(response.usage.input_tokens, Some(12));
    assert_eq!(response.usage.output_tokens, Some(4));
    assert_eq!(response.finish_reason.as_deref(), Some("stop"));

    let requests = server.requests();
    assert_eq!(requests.len(), 1);
    let req = &requests[0];
    assert_eq!(req.method, "POST");
    assert_eq!(req.path, "/v1/chat/completions");
    assert_eq!(
        req.header("authorization"),
        Some("Bearer sk-openai-secret-123456")
    );
    let body: serde_json::Value = serde_json::from_str(&req.body).unwrap();
    assert_eq!(body["model"], "gpt-6-luna");
    assert_eq!(body["messages"][1]["content"], "Hi");
    assert_eq!(body["temperature"], 0.2);
    assert_eq!(body["max_tokens"], 256);
    assert_eq!(body["stream"], false);
}

#[tokio::test]
async fn anthropic_chat_uses_messages_headers_and_parses_content_blocks() {
    let server = MockHttpServer::start(|_req, _idx| {
        MockResponse::json(
            200,
            json!({
                "model": "claude-sonnet-5-5",
                "content": [{ "type": "text", "text": "Claude says hi" }],
                "stop_reason": "end_turn",
                "usage": { "input_tokens": 9, "output_tokens": 5 }
            }),
        )
    });
    let (registry, _) = registry_with_recording_sleeper();
    let runtime = make_runtime(
        anthropic_config(&server.base_url()),
        Some("sk-ant-secret-123456"),
        true,
    );
    let response = registry
        .chat(&runtime, simple_chat_request("claude-sonnet-5-5", "Hello"))
        .await
        .unwrap();
    assert_eq!(response.text, "Claude says hi");
    assert_eq!(response.usage.input_tokens, Some(9));
    assert_eq!(response.finish_reason.as_deref(), Some("end_turn"));

    let requests = server.requests();
    assert_eq!(requests.len(), 1);
    let req = &requests[0];
    assert_eq!(req.path, "/v1/messages");
    assert_eq!(req.header("x-api-key"), Some("sk-ant-secret-123456"));
    assert_eq!(req.header("anthropic-version"), Some("2023-06-01"));
    let body: serde_json::Value = serde_json::from_str(&req.body).unwrap();
    assert_eq!(body["model"], "claude-sonnet-5-5");
    assert_eq!(body["system"], "system prompt");
    assert_eq!(body["messages"][0]["role"], "user");
    assert_eq!(body["max_tokens"], 256);
}

#[tokio::test]
async fn ollama_chat_uses_v1_endpoint_without_auth_and_requires_opt_in() {
    let server = MockHttpServer::start(|_req, _idx| {
        MockResponse::json(
            200,
            json!({
                "model": "translategemma:12b",
                "choices": [{ "message": { "content": "local ok" }, "finish_reason": "stop" }],
                "usage": { "prompt_tokens": 3, "completion_tokens": 2 }
            }),
        )
    });
    let (registry, _) = registry_with_recording_sleeper();
    let disabled = make_runtime(ollama_config(&server.base_url(), false), None, false);
    let err = registry
        .chat(&disabled, simple_chat_request("translategemma:12b", "Hi"))
        .await
        .unwrap_err();
    assert_eq!(err.kind, ErrorKind::Validation);
    assert_eq!(err.action.as_deref(), Some("open_settings:providers"));
    assert_eq!(server.request_count(), 0);

    let enabled = make_runtime(ollama_config(&server.base_url(), true), None, false);
    let response = registry
        .chat(&enabled, simple_chat_request("translategemma:12b", "Hi"))
        .await
        .unwrap();
    assert_eq!(response.text, "local ok");
    let requests = server.requests();
    assert_eq!(requests[0].path, "/v1/chat/completions");
    assert!(requests[0].header("authorization").is_none());
    assert!(requests[0].header("x-api-key").is_none());
}

#[tokio::test]
async fn model_discovery_and_connection_test_use_minimal_paper_free_requests() {
    let openai_server = MockHttpServer::start(|_req, _idx| {
        MockResponse::json(
            200,
            json!({ "data": [{ "id": "gpt-6-luna" }, { "id": "gpt-6.3-astra" }] }),
        )
    });
    let (registry, _) = registry_with_recording_sleeper();
    let openai = openai_config(&format!("{}/v1", openai_server.base_url()));
    let key = SecretString::new("sk-openai-models-1234");
    let models = registry.list_models(&openai, Some(&key)).await.unwrap();
    assert_eq!(models, vec!["gpt-6-luna", "gpt-6.3-astra"]);
    let request = &openai_server.requests()[0];
    assert_eq!(request.method, "GET");
    assert_eq!(request.path, "/v1/models");
    assert_eq!(
        request.header("authorization"),
        Some("Bearer sk-openai-models-1234")
    );
    assert!(
        request.body.is_empty(),
        "connection test must not send a body"
    );
    assert_eq!(openai_server.request_count(), 1);

    let result = registry.test_connection(&openai, Some(&key)).await.unwrap();
    assert!(result.ok);
    assert_eq!(result.models.len(), 2);
    assert!(result.message.contains("2"));

    let anthropic_server = MockHttpServer::start(|_req, _idx| {
        MockResponse::json(200, json!({ "data": [{ "id": "claude-sonnet-5-5" }] }))
    });
    let anthropic = anthropic_config(&anthropic_server.base_url());
    let anth_key = SecretString::new("sk-ant-models-1234");
    let models = registry
        .list_models(&anthropic, Some(&anth_key))
        .await
        .unwrap();
    assert_eq!(models, vec!["claude-sonnet-5-5"]);
    let request = &anthropic_server.requests()[0];
    assert_eq!(request.path, "/v1/models");
    assert_eq!(request.header("x-api-key"), Some("sk-ant-models-1234"));
    assert_eq!(request.method, "GET");

    let ollama_server = MockHttpServer::start(|_req, _idx| {
        MockResponse::json(
            200,
            json!({ "models": [{ "name": "translategemma:12b" }, { "name": "qwen3.5:8b" }] }),
        )
    });
    let ollama = ollama_config(&ollama_server.base_url(), true);
    let models = registry.list_models(&ollama, None).await.unwrap();
    assert_eq!(models, vec!["translategemma:12b", "qwen3.5:8b"]);
    let request = &ollama_server.requests()[0];
    assert_eq!(request.method, "GET");
    assert_eq!(request.path, "/api/tags");

    // Saved cloud Provider without a key fails auth before any network call.
    let err = registry.list_models(&openai, None).await.unwrap_err();
    assert_eq!(err.kind, ErrorKind::Auth);
    assert_eq!(err.action.as_deref(), Some("open_settings:providers"));
}

#[tokio::test]
async fn deepseek_translation_uses_json_object_and_disables_thinking() {
    let server = MockHttpServer::start(|_req, _idx| {
        let content = json!({
            "translations": [
                { "id": "p0_b1", "text": "第二块" },
                { "id": "p0_b0", "text": "你好世界" }
            ]
        })
        .to_string();
        MockResponse::json(
            200,
            json!({
                "choices": [{ "message": { "content": content }, "finish_reason": "stop" }],
                "usage": { "prompt_tokens": 30, "completion_tokens": 10 }
            }),
        )
    });
    let (registry, _) = registry_with_recording_sleeper();
    let runtime = make_runtime(
        deepseek_config(&format!("{}/v1", server.base_url())),
        Some("sk-deepseek-12345678"),
        true,
    );
    let result = registry
        .translate(&runtime, translation_request("deepseek-flash"))
        .await
        .unwrap();
    assert_eq!(
        result.translations.get("p0_b0").map(String::as_str),
        Some("你好世界")
    );
    assert_eq!(
        result.translations.get("p0_b1").map(String::as_str),
        Some("第二块")
    );
    assert_eq!(result.usage.input_tokens, Some(30));

    let request = &server.requests()[0];
    let body: serde_json::Value = serde_json::from_str(&request.body).unwrap();
    assert_eq!(body["response_format"]["type"], "json_object");
    assert_eq!(body["thinking"]["type"], "disabled");
    assert_eq!(body["temperature"], 0.0);
    assert!(body["messages"][0]["content"]
        .as_str()
        .unwrap()
        .contains("JSON"));
}

#[tokio::test]
async fn openai_and_anthropic_translation_use_strict_json_schema() {
    let translation_json = json!({
        "translations": [
            { "id": "p0_b0", "text": "你好世界" },
            { "id": "p0_b1", "text": "第二块" }
        ]
    })
    .to_string();
    let openai_server = MockHttpServer::start({
        let translation_json = translation_json.clone();
        move |_req, _idx| {
            MockResponse::json(
                200,
                json!({
                    "choices": [{ "message": { "content": translation_json }, "finish_reason": "stop" }],
                    "usage": { "prompt_tokens": 20, "completion_tokens": 8 }
                }),
            )
        }
    });
    let (registry, _) = registry_with_recording_sleeper();
    let runtime = make_runtime(
        openai_config(&format!("{}/v1", openai_server.base_url())),
        Some("sk-openai-12345678"),
        true,
    );
    let result = registry
        .translate(&runtime, translation_request("gpt-6-luna"))
        .await
        .unwrap();
    assert_eq!(result.translations.len(), 2);
    let body: serde_json::Value = serde_json::from_str(&openai_server.requests()[0].body).unwrap();
    assert_eq!(body["response_format"]["type"], "json_schema");
    assert_eq!(body["response_format"]["json_schema"]["strict"], true);
    assert_eq!(
        body["response_format"]["json_schema"]["schema"]["required"][0],
        "translations"
    );

    let anthropic_server = MockHttpServer::start(move |_req, _idx| {
        MockResponse::json(
            200,
            json!({
                "content": [{ "type": "text", "text": translation_json }],
                "stop_reason": "end_turn",
                "usage": { "input_tokens": 20, "output_tokens": 8 }
            }),
        )
    });
    let runtime = make_runtime(
        anthropic_config(&anthropic_server.base_url()),
        Some("sk-ant-12345678"),
        true,
    );
    let result = registry
        .translate(&runtime, translation_request("claude-sonnet-5-5"))
        .await
        .unwrap();
    assert_eq!(result.translations.len(), 2);
    let body: serde_json::Value =
        serde_json::from_str(&anthropic_server.requests()[0].body).unwrap();
    assert_eq!(body["output_config"]["format"]["type"], "json_schema");
    assert_eq!(
        body["output_config"]["format"]["schema"]["required"][0],
        "translations"
    );
}

#[tokio::test]
async fn translation_response_validation_rejects_bad_ids() {
    // Missing block id.
    let missing_server = MockHttpServer::start(|_req, _idx| {
        let content = json!({"translations": [{"id": "p0_b0", "text": "only one"}]}).to_string();
        MockResponse::json(
            200,
            json!({"choices": [{"message": {"content": content}, "finish_reason": "stop"}]}),
        )
    });
    let (registry, _) = registry_with_recording_sleeper();
    let runtime = make_runtime(
        openai_config(&format!("{}/v1", missing_server.base_url())),
        Some("sk-openai-12345678"),
        true,
    );
    let err = registry
        .translate(&runtime, translation_request("gpt-6-luna"))
        .await
        .unwrap_err();
    assert_eq!(err.kind, ErrorKind::ProviderRequest);
    assert_eq!(err.retryable, Some(false));
    assert!(err.message.contains("校验失败"));

    // Unknown id.
    let unknown_server = MockHttpServer::start(|_req, _idx| {
        let content = json!({"translations": [
            {"id": "p0_b0", "text": "a"}, {"id": "p0_b1", "text": "b"}, {"id": "p9_b9", "text": "c"}
        ]})
        .to_string();
        MockResponse::json(
            200,
            json!({"choices": [{"message": {"content": content}, "finish_reason": "stop"}]}),
        )
    });
    let runtime = make_runtime(
        openai_config(&format!("{}/v1", unknown_server.base_url())),
        Some("sk-openai-12345678"),
        true,
    );
    let err = registry
        .translate(&runtime, translation_request("gpt-6-luna"))
        .await
        .unwrap_err();
    assert_eq!(err.kind, ErrorKind::ProviderRequest);
}

#[tokio::test]
async fn partial_translation_keeps_valid_ids_and_reports_affected_blocks() {
    let content = json!({
        "translations": [
            { "id": "p0_b0", "text": "第一块" },
            { "id": "p0_b1", "text": "   " },
            { "id": "p9_b9", "text": "未知" }
        ]
    })
    .to_string();
    let server = MockHttpServer::start(move |_req, _idx| {
        MockResponse::json(
            200,
            json!({
                "choices": [{ "message": { "content": content }, "finish_reason": "stop" }],
                "usage": { "prompt_tokens": 20, "completion_tokens": 8 }
            }),
        )
    });
    let (registry, _) = registry_with_recording_sleeper();
    let runtime = make_runtime(
        openai_config(&format!("{}/v1", server.base_url())),
        Some("sk-openai-12345678"),
        true,
    );
    let partial = registry
        .translate_partial(&runtime, translation_request("gpt-6-luna"))
        .await
        .unwrap();
    assert_eq!(
        partial.translations.get("p0_b0").map(String::as_str),
        Some("第一块")
    );
    assert!(!partial.translations.contains_key("p0_b1"));
    assert_eq!(partial.invalid_ids, vec!["p0_b1".to_string()]);
    assert_eq!(partial.unknown_ids, vec!["p9_b9".to_string()]);
    assert!(partial
        .reasons
        .get("p0_b1")
        .unwrap()
        .contains("空白"));
    assert!(partial.structural_error.is_none());

    // Duplicate IDs invalidate that ID rather than trusting ambiguous output.
    let duplicate_content = json!({
        "translations": [
            { "id": "p0_b0", "text": "一" },
            { "id": "p0_b0", "text": "二" },
            { "id": "p0_b1", "text": "三" }
        ]
    })
    .to_string();
    let duplicate_server = MockHttpServer::start(move |_req, _idx| {
        MockResponse::json(
            200,
            json!({
                "choices": [{ "message": { "content": duplicate_content }, "finish_reason": "stop" }]
            }),
        )
    });
    let runtime = make_runtime(
        openai_config(&format!("{}/v1", duplicate_server.base_url())),
        Some("sk-openai-12345678"),
        true,
    );
    let partial = registry
        .translate_partial(&runtime, translation_request("gpt-6-luna"))
        .await
        .unwrap();
    assert!(!partial.translations.contains_key("p0_b0"));
    assert_eq!(
        partial.translations.get("p0_b1").map(String::as_str),
        Some("三")
    );
    assert_eq!(partial.invalid_ids, vec!["p0_b0".to_string()]);

    // Blank/invalid whole output is reported as a structural validation issue
    // (retried by the pipeline), not an HTTP transport error.
    let invalid_server = MockHttpServer::start(|_req, _idx| {
        MockResponse::json(
            200,
            json!({
                "choices": [{ "message": { "content": "not-json" }, "finish_reason": "stop" }]
            }),
        )
    });
    let runtime = make_runtime(
        openai_config(&format!("{}/v1", invalid_server.base_url())),
        Some("sk-openai-12345678"),
        true,
    );
    let partial = registry
        .translate_partial(&runtime, translation_request("gpt-6-luna"))
        .await
        .unwrap();
    assert!(partial.translations.is_empty());
    assert_eq!(
        partial.invalid_ids,
        vec!["p0_b0".to_string(), "p0_b1".to_string()]
    );
    assert!(partial.structural_error.unwrap().contains("不是合法 JSON"));
}

#[tokio::test]
async fn transient_errors_retry_and_honor_retry_after() {
    let server = MockHttpServer::start_sequence(vec![
        MockResponse {
            status: 429,
            headers: vec![
                ("content-type".into(), "application/json".into()),
                ("retry-after".into(), "1".into()),
            ],
            body: json!({"error": {"type": "rate_limit_error", "message": "slow down"}})
                .to_string(),
        },
        MockResponse::json(
            200,
            json!({
                "choices": [{"message": {"content": "ok after retry"}, "finish_reason": "stop"}],
                "usage": {"prompt_tokens": 1, "completion_tokens": 1}
            }),
        ),
    ]);
    let (registry, sleeper) = registry_with_recording_sleeper();
    let runtime = make_runtime(
        openai_config(&format!("{}/v1", server.base_url())),
        Some("sk-openai-12345678"),
        true,
    );
    let response = registry
        .chat(&runtime, simple_chat_request("gpt-6-luna", "hi"))
        .await
        .unwrap();
    assert_eq!(response.text, "ok after retry");
    assert_eq!(server.request_count(), 2);
    assert_eq!(sleeper.delays(), vec![Duration::from_secs(1)]);
}

#[tokio::test]
async fn server_errors_retry_with_bounded_attempts_and_jittered_backoff() {
    let server = MockHttpServer::start_sequence(vec![MockResponse::json(
        503,
        json!({"error": {"message": "overloaded"}}),
    )]);
    let (registry, sleeper) = registry_with_recording_sleeper();
    let runtime = make_runtime(
        openai_config(&format!("{}/v1", server.base_url())),
        Some("sk-openai-12345678"),
        true,
    );
    let err = registry
        .chat(&runtime, simple_chat_request("gpt-6-luna", "hi"))
        .await
        .unwrap_err();
    assert_eq!(err.kind, ErrorKind::ProviderRequest);
    assert_eq!(err.retryable, Some(true));
    assert_eq!(server.request_count(), 3, "bounded to max_attempts");
    let delays = sleeper.delays();
    assert_eq!(delays.len(), 2);
    assert!(delays.iter().all(|d| *d <= Duration::from_millis(100)));
    assert!(delays.iter().all(|d| *d >= Duration::from_millis(1)));
}

#[tokio::test]
async fn non_transient_errors_are_classified_and_never_retried() {
    let cases: Vec<(u16, serde_json::Value, ErrorKind, Option<&str>)> = vec![
        (
            401,
            json!({"error": {"type": "authentication_error", "message": "bad key"}}),
            ErrorKind::Auth,
            None,
        ),
        (
            402,
            json!({"error": {"message": "Insufficient Balance"}}),
            ErrorKind::Quota,
            None,
        ),
        (
            403,
            json!({"error": {"type": "enforced_spend_limit_reached", "message": "spend limit reached"}}),
            ErrorKind::Quota,
            None,
        ),
        (
            403,
            json!({"error": {"type": "billing_error", "message": "billing account disabled"}}),
            ErrorKind::Quota,
            None,
        ),
        (
            400,
            json!({"error": {"type": "invalid_request_error", "message": "Your credit balance is too low to access the Anthropic API."}}),
            ErrorKind::Quota,
            None,
        ),
        (
            400,
            json!({"error": {"code": "insufficient_quota", "message": "quota exceeded"}}),
            ErrorKind::Quota,
            None,
        ),
        (
            403,
            json!({"error": {"type": "permission_error", "message": "forbidden"}}),
            ErrorKind::Auth,
            None,
        ),
        (
            429,
            json!({"error": {"code": "credit_balance_exhausted", "message": "no credit"}}),
            ErrorKind::Quota,
            None,
        ),
        (
            429,
            json!({"error": {"type": "enforced_spend_limit_reached", "message": "spend limit"}}),
            ErrorKind::Quota,
            None,
        ),
        (
            400,
            json!({"error": {"message": "This model's maximum context length is 4096 tokens"}}),
            ErrorKind::ContextOverflow,
            None,
        ),
        (
            413,
            json!({"error": {"message": "request too large"}}),
            ErrorKind::ContextOverflow,
            None,
        ),
        (
            400,
            json!({"error": {"type": "content_filter", "message": "blocked by safety"}}),
            ErrorKind::ContentRefused,
            None,
        ),
        (
            422,
            json!({"error": {"message": "invalid parameters"}}),
            ErrorKind::ProviderRequest,
            None,
        ),
    ];
    for (status, body, expected_kind, expected_action) in cases {
        let server = MockHttpServer::start_sequence(vec![MockResponse::json(status, body)]);
        let (registry, sleeper) = registry_with_recording_sleeper();
        let runtime = make_runtime(
            openai_config(&format!("{}/v1", server.base_url())),
            Some("sk-openai-12345678"),
            true,
        );
        let err = registry
            .chat(&runtime, simple_chat_request("gpt-6-luna", "hi"))
            .await
            .unwrap_err();
        assert_eq!(err.kind, expected_kind, "status {status}");
        assert_eq!(err.retryable, Some(false), "status {status}");
        assert_eq!(server.request_count(), 1, "status {status} must not retry");
        assert!(sleeper.delays().is_empty());
        if let Some(action) = expected_action {
            assert_eq!(err.action.as_deref(), Some(action));
        }
        assert_eq!(err.provider.as_deref(), Some("openai"));
    }
}

#[tokio::test]
async fn errors_redact_api_keys_and_never_include_prompt_or_paper_text() {
    let secret = "sk-proj-super-secret-key-9876543210";
    let server = MockHttpServer::start(move |_req, _idx| {
        MockResponse::json(
            401,
            json!({
                "error": {
                    "message": format!("Incorrect API key provided: {secret}; prompt was confidential paper text")
                }
            }),
        )
    });
    let (registry, _) = registry_with_recording_sleeper();
    let runtime = make_runtime(
        openai_config(&format!("{}/v1", server.base_url())),
        Some(secret),
        true,
    );
    let err = registry
        .chat(
            &runtime,
            simple_chat_request("gpt-6-luna", "SECRET_PAPER_CONTENT"),
        )
        .await
        .unwrap_err();
    assert_eq!(err.kind, ErrorKind::Auth);
    assert!(!err.message.contains(secret), "key leaked: {}", err.message);
    assert!(!err.message.contains("SECRET_PAPER_CONTENT"));
    assert!(err.message.contains("[REDACTED]") || err.message.contains("认证失败"));
}

#[tokio::test]
async fn privacy_disclosure_gate_blocks_unacknowledged_cloud_and_ollama_passes() {
    let server = MockHttpServer::start(|_req, _idx| {
        MockResponse::json(
            200,
            json!({
                "choices": [{"message": {"content": "ok"}, "finish_reason": "stop"}],
                "usage": {"prompt_tokens": 1, "completion_tokens": 1}
            }),
        )
    });
    let (registry, _) = registry_with_recording_sleeper();
    let unacknowledged = make_runtime(
        openai_config(&format!("{}/v1", server.base_url())),
        Some("sk-openai-12345678"),
        false,
    );
    let err = registry
        .chat(&unacknowledged, simple_chat_request("gpt-6-luna", "hi"))
        .await
        .unwrap_err();
    assert_eq!(err.kind, ErrorKind::Permission);
    assert_eq!(err.action.as_deref(), Some("show_privacy_disclosure"));
    assert_eq!(
        server.request_count(),
        0,
        "must not send before acknowledgement"
    );

    let acknowledged = make_runtime(
        openai_config(&format!("{}/v1", server.base_url())),
        Some("sk-openai-12345678"),
        true,
    );
    let response = registry
        .chat(&acknowledged, simple_chat_request("gpt-6-luna", "hi"))
        .await
        .unwrap();
    assert_eq!(response.text, "ok");
    assert_eq!(server.request_count(), 1);

    // Local Ollama is exempt from disclosure.
    let ollama_server = MockHttpServer::start(|_req, _idx| {
        MockResponse::json(
            200,
            json!({
                "choices": [{"message": {"content": "local"}, "finish_reason": "stop"}],
                "usage": {"prompt_tokens": 1, "completion_tokens": 1}
            }),
        )
    });
    let ollama = make_runtime(ollama_config(&ollama_server.base_url(), true), None, false);
    let response = registry
        .chat(&ollama, simple_chat_request("translategemma:12b", "hi"))
        .await
        .unwrap();
    assert_eq!(response.text, "local");
}

#[tokio::test]
async fn cloud_failure_never_silently_falls_back_to_ollama() {
    let cloud = MockHttpServer::start_sequence(vec![MockResponse::json(
        401,
        json!({"error": {"message": "invalid key"}}),
    )]);
    let ollama = MockHttpServer::start(|_req, _idx| {
        MockResponse::json(
            200,
            json!({
                "choices": [{"message": {"content": "fallback"}, "finish_reason": "stop"}]
            }),
        )
    });
    let (registry, _) = registry_with_recording_sleeper();
    let cloud_runtime = make_runtime(
        openai_config(&format!("{}/v1", cloud.base_url())),
        Some("sk-openai-12345678"),
        true,
    );
    let err = registry
        .translate(&cloud_runtime, translation_request("gpt-6-luna"))
        .await
        .unwrap_err();
    assert_eq!(err.kind, ErrorKind::Auth);
    assert_eq!(err.provider.as_deref(), Some("openai"));
    assert_eq!(cloud.request_count(), 1);
    assert_eq!(ollama.request_count(), 0, "no silent fallback");
}

#[tokio::test]
async fn openai_streaming_emits_deltas_and_usage() {
    let sse = concat!(
        "data: {\"model\":\"gpt-6-luna\",\"choices\":[{\"delta\":{\"content\":\"Hello \"}}]}\n\n",
        "data: {\"choices\":[{\"delta\":{\"content\":\"world\"},\"finish_reason\":\"stop\"}]}\n\n",
        "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":7,\"completion_tokens\":2}}\n\n",
        "data: [DONE]\n\n"
    );
    let server =
        MockHttpServer::start(move |_req, _idx| MockResponse::text(200, "text/event-stream", sse));
    let (registry, _) = registry_with_recording_sleeper();
    let runtime = make_runtime(
        openai_config(&format!("{}/v1", server.base_url())),
        Some("sk-openai-12345678"),
        true,
    );
    let mut deltas = Vec::new();
    let mut on_delta = |piece: String| deltas.push(piece);
    let outcome = registry
        .stream_chat(
            &runtime,
            simple_chat_request("gpt-6-luna", "hi"),
            &mut on_delta,
            tokio_util::sync::CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(deltas, vec!["Hello ".to_string(), "world".to_string()]);
    assert_eq!(outcome.text, "Hello world");
    assert_eq!(outcome.usage.input_tokens, Some(7));
    assert_eq!(outcome.usage.output_tokens, Some(2));
    let body: serde_json::Value = serde_json::from_str(&server.requests()[0].body).unwrap();
    assert_eq!(body["stream"], true);
    assert_eq!(body["stream_options"]["include_usage"], true);
}

#[tokio::test]
async fn streaming_adapters_preserve_truncation_finish_reasons() {
    let openai_sse = concat!(
        "data: {\"choices\":[{\"delta\":{\"content\":\"cut\"}}]}\n\n",
        "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"length\"}]}\n\n",
        "data: [DONE]\n\n"
    );
    let openai_server = MockHttpServer::start(move |_req, _idx| {
        MockResponse::text(200, "text/event-stream", openai_sse)
    });
    let (registry, _) = registry_with_recording_sleeper();
    let runtime = make_runtime(
        openai_config(&format!("{}/v1", openai_server.base_url())),
        Some("sk-openai-12345678"),
        true,
    );
    let mut deltas = Vec::new();
    let mut on_delta = |piece: String| deltas.push(piece);
    let outcome = registry
        .stream_chat(
            &runtime,
            simple_chat_request("gpt-6-luna", "hi"),
            &mut on_delta,
            tokio_util::sync::CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(outcome.finish_reason.as_deref(), Some("length"));
    assert_eq!(outcome.text, "cut");

    let anthropic_sse = concat!(
        "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"model\":\"claude-sonnet-5-5\"}}\n\n",
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"cut\"}}\n\n",
        "event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"max_tokens\"}}\n\n",
        "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n"
    );
    let anthropic_server = MockHttpServer::start(move |_req, _idx| {
        MockResponse::text(200, "text/event-stream", anthropic_sse)
    });
    let runtime = make_runtime(
        anthropic_config(&anthropic_server.base_url()),
        Some("sk-ant-12345678"),
        true,
    );
    let mut deltas = Vec::new();
    let mut on_delta = |piece: String| deltas.push(piece);
    let outcome = registry
        .stream_chat(
            &runtime,
            simple_chat_request("claude-sonnet-5-5", "hi"),
            &mut on_delta,
            tokio_util::sync::CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(outcome.finish_reason.as_deref(), Some("max_tokens"));
    assert_eq!(outcome.text, "cut");
}

#[tokio::test]
async fn anthropic_streaming_emits_deltas_usage_and_handles_mid_stream_error() {
    let sse = concat!(
        "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"model\":\"claude-sonnet-5-5\",\"usage\":{\"input_tokens\":5}}}\n\n",
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"Hi \"}}\n\n",
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"there\"}}\n\n",
        "event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":3}}\n\n",
        "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n"
    );
    let server =
        MockHttpServer::start(move |_req, _idx| MockResponse::text(200, "text/event-stream", sse));
    let (registry, _) = registry_with_recording_sleeper();
    let runtime = make_runtime(
        anthropic_config(&server.base_url()),
        Some("sk-ant-12345678"),
        true,
    );
    let mut deltas = Vec::new();
    let mut on_delta = |piece: String| deltas.push(piece);
    let outcome = registry
        .stream_chat(
            &runtime,
            simple_chat_request("claude-sonnet-5-5", "hi"),
            &mut on_delta,
            tokio_util::sync::CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(deltas, vec!["Hi ".to_string(), "there".to_string()]);
    assert_eq!(outcome.text, "Hi there");
    assert_eq!(outcome.usage.input_tokens, Some(5));
    assert_eq!(outcome.usage.output_tokens, Some(3));

    // Mid-stream error: partial deltas preserved, no automatic replay.
    let error_sse = concat!(
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"partial\"}}\n\n",
        "event: error\ndata: {\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\",\"message\":\"overloaded\"}}\n\n"
    );
    let error_server = MockHttpServer::start(move |_req, _idx| {
        MockResponse::text(200, "text/event-stream", error_sse)
    });
    let runtime = make_runtime(
        anthropic_config(&error_server.base_url()),
        Some("sk-ant-12345678"),
        true,
    );
    let mut partial = Vec::new();
    let mut on_delta = |piece: String| partial.push(piece);
    let err = registry
        .stream_chat(
            &runtime,
            simple_chat_request("claude-sonnet-5-5", "hi"),
            &mut on_delta,
            tokio_util::sync::CancellationToken::new(),
        )
        .await
        .unwrap_err();
    assert_eq!(err.kind, ErrorKind::ProviderRequest);
    assert_eq!(err.retryable, Some(false));
    assert_eq!(partial, vec!["partial".to_string()]);
    assert_eq!(
        error_server.request_count(),
        1,
        "no automatic replay after deltas"
    );
}

#[tokio::test]
async fn stream_ending_without_completion_is_an_error_without_replay() {
    let sse = "data: {\"choices\":[{\"delta\":{\"content\":\"partial\"}}]}\n\n";
    let server =
        MockHttpServer::start(move |_req, _idx| MockResponse::text(200, "text/event-stream", sse));
    let (registry, _) = registry_with_recording_sleeper();
    let runtime = make_runtime(
        openai_config(&format!("{}/v1", server.base_url())),
        Some("sk-openai-12345678"),
        true,
    );
    let mut deltas = Vec::new();
    let mut on_delta = |piece: String| deltas.push(piece);
    let err = registry
        .stream_chat(
            &runtime,
            simple_chat_request("gpt-6-luna", "hi"),
            &mut on_delta,
            tokio_util::sync::CancellationToken::new(),
        )
        .await
        .unwrap_err();
    assert_eq!(err.kind, ErrorKind::Network);
    assert_eq!(err.retryable, Some(false));
    assert_eq!(deltas, vec!["partial".to_string()]);
    assert_eq!(server.request_count(), 1);
}

#[tokio::test]
async fn network_connection_failure_is_classified_as_retryable_network() {
    let (registry, sleeper) = registry_with_recording_sleeper();
    let runtime = make_runtime(
        openai_config("http://127.0.0.1:1/v1"),
        Some("sk-openai-12345678"),
        true,
    );
    let err = registry
        .chat(&runtime, simple_chat_request("gpt-6-luna", "hi"))
        .await
        .unwrap_err();
    assert_eq!(err.kind, ErrorKind::Network);
    assert_eq!(err.retryable, Some(true));
    assert_eq!(sleeper.delays().len(), 2);
}

#[test]
fn offline_and_network_transport_failures_stay_distinct() {
    use paper_reading_assistant_lib::providers::error::classify_transport_failure;

    let offline = classify_transport_failure(
        "openai",
        false,
        true,
        "error sending request: client error (Connect): dns error: failed to lookup address information: nodename nor servname provided",
    );
    assert_eq!(offline.kind, ErrorKind::Offline);
    assert_eq!(offline.retryable, Some(true));
    assert_eq!(offline.action.as_deref(), Some("retry"));
    assert_eq!(offline.provider.as_deref(), Some("openai"));
    assert!(offline.message.contains("离线"), "{}", offline.message);

    let refused = classify_transport_failure(
        "openai",
        false,
        true,
        "error sending request: client error (Connect): tcp connect error: Connection refused",
    );
    assert_eq!(refused.kind, ErrorKind::Network);
    assert_ne!(refused.kind, offline.kind);
    assert_eq!(refused.retryable, Some(true));

    let timeout = classify_transport_failure("openai", true, false, "operation timed out");
    assert_eq!(timeout.kind, ErrorKind::Network);
    assert_eq!(timeout.retryable, Some(true));
}

#[tokio::test]
async fn adapters_implement_traits_directly_without_registry_gate() {
    let server = MockHttpServer::start(|_req, _idx| {
        MockResponse::json(
            200,
            json!({
                "choices": [{"message": {"content": "direct"}, "finish_reason": "stop"}]
            }),
        )
    });
    let config = openai_config(&format!("{}/v1", server.base_url()));
    let retry = RetryPolicy::fast_for_tests(Arc::new(RecordingSleeper::new()));
    let adapter = paper_reading_assistant_lib::providers::openai::OpenAiCompatibleProvider::new(
        config,
        Some(SecretString::new("sk-direct-12345678")),
        reqwest::Client::new(),
        retry,
    );
    assert!(ChatProvider::capabilities(&adapter).cloud);
    let response = adapter
        .chat(simple_chat_request("gpt-6-luna", "direct"))
        .await
        .unwrap();
    assert_eq!(response.text, "direct");
    let _ = TranslationProvider::capabilities(&adapter);
}

#[tokio::test]
async fn ollama_translation_uses_v1_chat_completions_without_auth_or_disclosure() {
    let server = MockHttpServer::start(|_req, _idx| {
        let content = json!({
            "translations": [
                { "id": "p0_b0", "text": "你好世界" },
                { "id": "p0_b1", "text": "第二块" }
            ]
        })
        .to_string();
        MockResponse::json(
            200,
            json!({
                "choices": [{ "message": { "content": content }, "finish_reason": "stop" }],
                "usage": { "prompt_tokens": 12, "completion_tokens": 6 }
            }),
        )
    });
    let (registry, _) = registry_with_recording_sleeper();
    let runtime = make_runtime(ollama_config(&server.base_url(), true), None, false);
    let result = registry
        .translate(&runtime, translation_request("translategemma:12b"))
        .await
        .unwrap();
    assert_eq!(
        result.translations.get("p0_b0").map(String::as_str),
        Some("你好世界")
    );
    let request = &server.requests()[0];
    assert_eq!(request.path, "/v1/chat/completions");
    assert!(request.header("authorization").is_none());
    let body: serde_json::Value = serde_json::from_str(&request.body).unwrap();
    assert_eq!(body["temperature"], 0.0);
    assert_eq!(body["response_format"]["type"], "json_schema");
    assert_eq!(body["num_ctx"], 8192);
}

#[tokio::test]
async fn ollama_cloud_model_names_are_rejected_before_any_request() {
    let server = MockHttpServer::start(|_req, _idx| {
        MockResponse::json(
            200,
            json!({"choices": [{"message": {"content": "should not run"}, "finish_reason": "stop"}]}),
        )
    });
    let (registry, _) = registry_with_recording_sleeper();
    let runtime = make_runtime(ollama_config(&server.base_url(), true), None, false);
    for model in ["gpt-oss:120b-cloud", "llama3:cloud"] {
        let err = registry
            .chat(&runtime, simple_chat_request(model, "hi"))
            .await
            .unwrap_err();
        assert_eq!(err.kind, ErrorKind::Validation, "model {model}");
        assert_eq!(err.field.as_deref(), Some("model"));
        assert_eq!(err.action.as_deref(), Some("open_settings:providers"));
        let translation = TranslationRequest {
            model: model.to_string(),
            target_language: "zh-CN".into(),
            source_language: Some("en".into()),
            context_prefix: None,
            blocks: vec![TranslationBlock {
                block_id: "b0".into(),
                text: "Hello".into(),
            }],
        };
        let err = registry.translate(&runtime, translation).await.unwrap_err();
        assert_eq!(err.kind, ErrorKind::Validation, "model {model}");
    }
    assert_eq!(
        server.request_count(),
        0,
        "cloud-tagged Ollama models must not send any request"
    );
}
