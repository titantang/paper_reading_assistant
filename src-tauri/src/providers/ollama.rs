//! Local Ollama adapter: OpenAI-compatible `/v1` chat/translation plus native
//! `/api/tags` model discovery and health probing on `127.0.0.1:11434`.

use crate::error::{AppError, ErrorKind};
use crate::providers::http::ollama_tags_endpoint;
use crate::providers::privacy::is_ollama;
use crate::providers::openai::OpenAiCompatibleProvider;
use crate::providers::retry::RetryPolicy;
use crate::providers::traits::{ChatProvider, TranslationProvider};
use crate::providers::types::{
    capabilities_for, Capabilities, ChatRequest, ChatResponse, OllamaProbeResult, OllamaStatus,
    ProviderConfig, StreamOutcome, TranslationRequest, TranslationResult,
};
use async_trait::async_trait;
use serde_json::Value;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

/// Explicit context window requested for local Ollama requests (spec §6.5).
pub const DEFAULT_OLLAMA_NUM_CTX: u32 = 8192;

/// Detect Ollama cloud model tags/names (e.g. `gpt-oss:120b-cloud`,
/// `model:cloud`). Local-only MVP requests reject these before any network call.
pub fn is_ollama_cloud_model(model: &str) -> bool {
    let lower = model.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return false;
    }
    let tag = lower.rsplit(':').next().unwrap_or(&lower);
    tag == "cloud" || tag.ends_with("-cloud") || lower.ends_with("-cloud")
}

/// Guard the local-only boundary at request/default selection time. The app
/// cannot read or force the Ollama server's `OLLAMA_NO_CLOUD` environment, so
/// it additionally refuses cloud-backed model names client-side.
pub fn ensure_local_ollama_model(config: &ProviderConfig, model: &str) -> Result<(), AppError> {
    if is_ollama(config) && is_ollama_cloud_model(model) {
        return Err(AppError::validation(
            "本地 Ollama 仅允许本地模型；检测到云端模型名。请使用本地已 pull 的模型，并在启动 Ollama 前设置 OLLAMA_NO_CLOUD=1 禁用云端功能",
        )
        .with_provider(config.id.clone())
        .with_field("model")
        .with_action("open_settings:providers"));
    }
    Ok(())
}

#[derive(Clone)]
pub struct OllamaProvider {
    inner: OpenAiCompatibleProvider,
    config: ProviderConfig,
    client: reqwest::Client,
}

impl OllamaProvider {
    pub fn new(config: ProviderConfig, client: reqwest::Client, retry: RetryPolicy) -> Self {
        let inner = OpenAiCompatibleProvider::new(config.clone(), None, client.clone(), retry);
        Self {
            inner,
            config,
            client,
        }
    }

    pub async fn list_models(&self) -> Result<Vec<String>, AppError> {
        fetch_ollama_models(&self.client, &self.config, Duration::from_secs(10)).await
    }
}

/// Fetch `/api/tags` and return the pulled model names.
pub async fn fetch_ollama_models(
    client: &reqwest::Client,
    config: &ProviderConfig,
    timeout: Duration,
) -> Result<Vec<String>, AppError> {
    let url = ollama_tags_endpoint(&config.base_url);
    let response = client
        .get(url)
        .timeout(timeout)
        .send()
        .await
        .map_err(|err| {
            if err.is_connect() || err.is_timeout() {
                AppError::network(
                    "未检测到本地 Ollama 服务（127.0.0.1:11434）；请先启动 `ollama serve`",
                )
                .with_provider(config.id.clone())
                .with_retryable(true)
                .with_action("start Ollama")
            } else {
                crate::providers::error::classify_reqwest_error(&err, &config.id, None)
            }
        })?;

    let status = response.status();
    if !status.is_success() {
        let body = crate::providers::http::response_body_bounded(response).await;
        let retry_after = None;
        return Err(crate::providers::error::classify_status(
            status.as_u16(),
            &body,
            retry_after,
            &config.id,
            None,
        ));
    }

    let value: Value = response.json().await.map_err(|_| {
        AppError::provider_request("Ollama /api/tags 返回了无法解析的响应")
            .with_provider(config.id.clone())
            .with_retryable(false)
    })?;
    Ok(extract_ollama_models(&value))
}

fn extract_ollama_models(value: &Value) -> Vec<String> {
    let mut models = Vec::new();
    if let Some(items) = value.get("models").and_then(Value::as_array) {
        for item in items {
            let name = item
                .get("name")
                .or_else(|| item.get("model"))
                .and_then(Value::as_str);
            if let Some(name) = name {
                if !name.trim().is_empty() && !models.contains(&name.to_string()) {
                    models.push(name.to_string());
                }
            }
        }
    }
    models
}

/// Probe local Ollama with a short timeout without starting it or pulling any
/// model.
///
/// - `running`: HTTP 200 and a JSON `/api/tags` payload
/// - `not_detected`: connection refused / timeout (daemon not reachable)
/// - `unavailable`: reachable but returned an error/invalid payload
pub async fn probe_ollama(client: &reqwest::Client, base_url: &str) -> OllamaProbeResult {
    let root = base_url.trim().trim_end_matches('/');
    let root = root.strip_suffix("/v1").unwrap_or(root);
    let url = format!("{root}/api/tags");
    let response = match client
        .get(url)
        .timeout(Duration::from_millis(1500))
        .send()
        .await
    {
        Ok(response) => response,
        Err(_) => {
            return OllamaProbeResult {
                status: OllamaStatus::NotDetected,
                models: Vec::new(),
            }
        }
    };
    if !response.status().is_success() {
        return OllamaProbeResult {
            status: OllamaStatus::Unavailable,
            models: Vec::new(),
        };
    }
    match response.json::<Value>().await {
        Ok(value) if value.get("models").and_then(Value::as_array).is_some() => OllamaProbeResult {
            status: OllamaStatus::Running,
            models: extract_ollama_models(&value),
        },
        _ => OllamaProbeResult {
            status: OllamaStatus::Unavailable,
            models: Vec::new(),
        },
    }
}

#[async_trait]
impl ChatProvider for OllamaProvider {
    fn capabilities(&self) -> Capabilities {
        capabilities_for(&self.config)
    }

    async fn chat(&self, request: ChatRequest) -> Result<ChatResponse, AppError> {
        ensure_local_ollama_model(&self.config, &request.model)?;
        self.inner.chat(request).await
    }

    async fn stream_chat(
        &self,
        request: ChatRequest,
        on_delta: &mut (dyn FnMut(String) + Send),
        cancel: CancellationToken,
    ) -> Result<StreamOutcome, AppError> {
        ensure_local_ollama_model(&self.config, &request.model)?;
        self.inner.stream_chat(request, on_delta, cancel).await
    }
}

#[async_trait]
impl TranslationProvider for OllamaProvider {
    fn capabilities(&self) -> Capabilities {
        capabilities_for(&self.config)
    }

    async fn translate_blocks(
        &self,
        request: TranslationRequest,
    ) -> Result<TranslationResult, AppError> {
        ensure_local_ollama_model(&self.config, &request.model)?;
        self.inner.translate_blocks(request).await
    }
}

/// Error helper for callers that need to convert a non-running probe into a
/// classified actionable error (connection test / refresh models).
pub fn ollama_unavailable_error(probe: &OllamaProbeResult) -> AppError {
    match probe.status {
        OllamaStatus::NotDetected => AppError::network(
            "未检测到本地 Ollama 服务（127.0.0.1:11434）；请先启动 `ollama serve`",
        )
        .with_retryable(true)
        .with_action("start Ollama"),
        OllamaStatus::Unavailable => AppError::new(
            ErrorKind::ProviderRequest,
            "本地 Ollama 服务不可用（端口已响应但 /api/tags 请求失败）",
        )
        .with_retryable(false)
        .with_action("check Ollama health"),
        OllamaStatus::Running => AppError::internal("unexpected running probe error"),
    }
}
