//! Rust-owned Provider registry: adapters, capability descriptors, model
//! discovery, connection tests, and the pre-request privacy gate.

use crate::error::{AppError, ErrorKind};
use crate::platform::secrets::SecretString;
use crate::providers::anthropic::{AnthropicProvider, ANTHROPIC_VERSION};
use crate::providers::error::classify_reqwest_error;
use crate::providers::http::{anthropic_endpoint, check_response, openai_endpoint};
use crate::providers::ollama::{fetch_ollama_models, probe_ollama, OllamaProvider};
use crate::providers::openai::OpenAiCompatibleProvider;
use crate::providers::privacy::ensure_provider_allowed;
use crate::providers::retry::{run_with_retry, RetryPolicy};
use crate::providers::traits::{ChatProvider, TranslationProvider};
use crate::providers::translation::PartialTranslationResult;
use crate::providers::types::{
    capabilities_for, Capabilities, ChatRequest, ChatResponse, OllamaProbeResult, ProviderConfig,
    ProviderKind, ProviderRuntime, StreamOutcome, TestConnectionResult, TranslationRequest,
    TranslationResult,
};
use serde_json::Value;
use std::sync::Arc;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

const DEFAULT_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(120);

pub struct ProviderRegistry {
    client: reqwest::Client,
    retry: RetryPolicy,
}

impl Default for ProviderRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl ProviderRegistry {
    pub fn new() -> Self {
        let client = reqwest::Client::builder()
            .connect_timeout(DEFAULT_CONNECT_TIMEOUT)
            .timeout(DEFAULT_REQUEST_TIMEOUT)
            .user_agent("PaperReadingAssistant/0.1.0")
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            client,
            retry: RetryPolicy::default(),
        }
    }

    pub fn with_client_and_policy(client: reqwest::Client, retry: RetryPolicy) -> Self {
        Self { client, retry }
    }

    pub fn client(&self) -> &reqwest::Client {
        &self.client
    }

    pub fn retry_policy(&self) -> &RetryPolicy {
        &self.retry
    }

    pub fn capabilities(&self, config: &ProviderConfig) -> Capabilities {
        capabilities_for(config)
    }

    pub fn chat_provider(&self, runtime: &ProviderRuntime) -> Arc<dyn ChatProvider> {
        let config = runtime.config.clone();
        #[cfg(debug_assertions)]
        if config.id == "mock" {
            return Arc::new(crate::providers::mock::MockProvider::new());
        }
        let key = if config.kind == ProviderKind::Ollama {
            None
        } else {
            runtime.api_key.clone()
        };
        match config.kind {
            ProviderKind::OpenAiCompatible => Arc::new(OpenAiCompatibleProvider::new(
                config,
                key,
                self.client.clone(),
                self.retry.clone(),
            )),
            ProviderKind::Anthropic => Arc::new(AnthropicProvider::new(
                config,
                key,
                self.client.clone(),
                self.retry.clone(),
            )),
            ProviderKind::Ollama => Arc::new(OllamaProvider::new(
                config,
                self.client.clone(),
                self.retry.clone(),
            )),
        }
    }

    pub fn translation_provider(&self, runtime: &ProviderRuntime) -> Arc<dyn TranslationProvider> {
        let config = runtime.config.clone();
        #[cfg(debug_assertions)]
        if config.id == "mock" {
            return Arc::new(crate::providers::mock::MockProvider::new());
        }
        let key = if config.kind == ProviderKind::Ollama {
            None
        } else {
            runtime.api_key.clone()
        };
        match config.kind {
            ProviderKind::OpenAiCompatible => Arc::new(OpenAiCompatibleProvider::new(
                config,
                key,
                self.client.clone(),
                self.retry.clone(),
            )),
            ProviderKind::Anthropic => Arc::new(AnthropicProvider::new(
                config,
                key,
                self.client.clone(),
                self.retry.clone(),
            )),
            ProviderKind::Ollama => Arc::new(OllamaProvider::new(
                config,
                self.client.clone(),
                self.retry.clone(),
            )),
        }
    }

    /// Send an AI/explanation chat request. Enforces opt-in / disclosure and
    /// never falls back to a different Provider.
    pub async fn chat(
        &self,
        runtime: &ProviderRuntime,
        request: ChatRequest,
    ) -> Result<ChatResponse, AppError> {
        ensure_provider_allowed(runtime)?;
        ensure_api_key_present(&runtime.config, runtime.api_key.as_ref())?;
        crate::providers::ollama::ensure_local_ollama_model(&runtime.config, &request.model)?;
        self.chat_provider(runtime).chat(request).await
    }

    pub async fn stream_chat(
        &self,
        runtime: &ProviderRuntime,
        request: ChatRequest,
        on_delta: &mut (dyn FnMut(String) + Send),
        cancel: CancellationToken,
    ) -> Result<StreamOutcome, AppError> {
        ensure_provider_allowed(runtime)?;
        ensure_api_key_present(&runtime.config, runtime.api_key.as_ref())?;
        crate::providers::ollama::ensure_local_ollama_model(&runtime.config, &request.model)?;
        self.chat_provider(runtime)
            .stream_chat(request, on_delta, cancel)
            .await
    }

    /// Send a translation request. Enforces opt-in / disclosure and never
    /// silently substitutes another Provider.
    pub async fn translate(
        &self,
        runtime: &ProviderRuntime,
        request: TranslationRequest,
    ) -> Result<TranslationResult, AppError> {
        ensure_provider_allowed(runtime)?;
        ensure_api_key_present(&runtime.config, runtime.api_key.as_ref())?;
        crate::providers::ollama::ensure_local_ollama_model(&runtime.config, &request.model)?;
        self.translation_provider(runtime)
            .translate_blocks(request)
            .await
    }

    /// Lenient translation call used by the page pipeline; still enforces the
    /// same privacy gate and never falls back to another Provider.
    pub async fn translate_partial(
        &self,
        runtime: &ProviderRuntime,
        request: TranslationRequest,
    ) -> Result<PartialTranslationResult, AppError> {
        ensure_provider_allowed(runtime)?;
        ensure_api_key_present(&runtime.config, runtime.api_key.as_ref())?;
        crate::providers::ollama::ensure_local_ollama_model(&runtime.config, &request.model)?;
        self.translation_provider(runtime)
            .translate_blocks_partial(request)
            .await
    }

    /// Preflight gate for a translation job: validate disclosure/opt-in and
    /// API key presence before starting or emitting progress.
    pub fn preflight_translation(&self, runtime: &ProviderRuntime) -> Result<(), AppError> {
        ensure_provider_allowed(runtime)?;
        ensure_api_key_present(&runtime.config, runtime.api_key.as_ref())
    }

    /// Preflight gate for an AI explanation request: validate disclosure /
    /// Ollama opt-in and API key presence before creating any thread/message
    /// rows or streaming events.
    pub fn preflight_chat(&self, runtime: &ProviderRuntime) -> Result<(), AppError> {
        ensure_provider_allowed(runtime)?;
        ensure_api_key_present(&runtime.config, runtime.api_key.as_ref())
    }

    /// Model discovery: `/models` for OpenAI-compatible and Anthropic,
    /// `/api/tags` for Ollama. Sends no paper content.
    pub async fn list_models(
        &self,
        config: &ProviderConfig,
        api_key: Option<&SecretString>,
    ) -> Result<Vec<String>, AppError> {
        ensure_api_key_present(config, api_key)?;
        match config.kind {
            ProviderKind::Ollama => {
                fetch_ollama_models(&self.client, config, Duration::from_secs(10)).await
            }
            ProviderKind::OpenAiCompatible => self.fetch_openai_models(config, api_key).await,
            ProviderKind::Anthropic => self.fetch_anthropic_models(config, api_key).await,
        }
    }

    async fn fetch_openai_models(
        &self,
        config: &ProviderConfig,
        api_key: Option<&SecretString>,
    ) -> Result<Vec<String>, AppError> {
        let url = openai_endpoint(&config.base_url, "models");
        let client = self.client.clone();
        let config_owned = config.clone();
        let key = api_key.cloned();
        let value = run_with_retry(&self.retry, &config.id, None, |_attempt| {
            let client = client.clone();
            let config_owned = config_owned.clone();
            let key = key.clone();
            let url = url.clone();
            async move {
                let mut builder = client.get(url).header("content-type", "application/json");
                if let Some(key) = key.as_ref() {
                    builder = builder.bearer_auth(key.expose_secret());
                }
                let response = builder
                    .send()
                    .await
                    .map_err(|e| classify_reqwest_error(&e, &config_owned.id, key.as_ref()))?;
                let response = check_response(response, &config_owned, key.as_ref()).await?;
                response.json::<Value>().await.map_err(|e| {
                    let _ = e;
                    AppError::provider_request(format!(
                        "Provider {} 的 /models 返回了无法解析的响应",
                        config_owned.id
                    ))
                    .with_provider(config_owned.id.clone())
                    .with_retryable(false)
                })
            }
        })
        .await?;
        Ok(extract_model_ids(&value))
    }

    async fn fetch_anthropic_models(
        &self,
        config: &ProviderConfig,
        api_key: Option<&SecretString>,
    ) -> Result<Vec<String>, AppError> {
        let url = anthropic_endpoint(&config.base_url, "models");
        let client = self.client.clone();
        let config_owned = config.clone();
        let key = api_key.cloned();
        let value = run_with_retry(&self.retry, &config.id, None, |_attempt| {
            let client = client.clone();
            let config_owned = config_owned.clone();
            let key = key.clone();
            let url = url.clone();
            async move {
                let mut builder = client
                    .get(url)
                    .header("anthropic-version", ANTHROPIC_VERSION);
                if let Some(key) = key.as_ref() {
                    builder = builder.header("x-api-key", key.expose_secret());
                }
                let response = builder
                    .send()
                    .await
                    .map_err(|e| classify_reqwest_error(&e, &config_owned.id, key.as_ref()))?;
                let response = check_response(response, &config_owned, key.as_ref()).await?;
                response.json::<Value>().await.map_err(|_| {
                    AppError::provider_request(format!(
                        "Provider {} 的 /models 返回了无法解析的响应",
                        config_owned.id
                    ))
                    .with_provider(config_owned.id.clone())
                    .with_retryable(false)
                })
            }
        })
        .await?;
        Ok(extract_model_ids(&value))
    }

    /// Minimal connection test using only model discovery; never sends paper
    /// content.
    pub async fn test_connection(
        &self,
        config: &ProviderConfig,
        api_key: Option<&SecretString>,
    ) -> Result<TestConnectionResult, AppError> {
        let models = self.list_models(config, api_key).await?;
        let message = if models.is_empty() {
            "连接成功，但未发现可用模型；可手动输入模型名".to_string()
        } else {
            format!("连接成功，发现 {} 个模型", models.len())
        };
        Ok(TestConnectionResult {
            ok: true,
            models,
            message,
        })
    }

    pub async fn probe_ollama(&self, base_url: &str) -> OllamaProbeResult {
        probe_ollama(&self.client, base_url).await
    }
}

fn extract_model_ids(value: &Value) -> Vec<String> {
    let mut ids = Vec::new();
    let array = value
        .get("data")
        .and_then(Value::as_array)
        .or_else(|| value.get("models").and_then(Value::as_array));
    if let Some(items) = array {
        for item in items {
            let id = item
                .get("id")
                .or_else(|| item.get("name"))
                .or_else(|| item.get("model"))
                .and_then(Value::as_str);
            if let Some(id) = id {
                if !id.trim().is_empty() && !ids.contains(&id.to_string()) {
                    ids.push(id.to_string());
                }
            }
        }
    }
    ids
}

fn ensure_api_key_present(
    config: &ProviderConfig,
    api_key: Option<&SecretString>,
) -> Result<(), AppError> {
    if config.kind == ProviderKind::Ollama {
        return Ok(());
    }
    let required = match config.preset {
        Some(preset) => preset.requires_api_key(),
        None => false,
    };
    if required && api_key.is_none() {
        return Err(AppError::auth("尚未配置 API Key，请先在设置中保存密钥")
            .with_provider(config.id.clone())
            .with_field("apiKey")
            .with_action("open_settings:providers"));
    }
    Ok(())
}

/// Validate a Provider base URL and normalize trailing slashes. Ollama must be
/// localhost to preserve the local-only network boundary.
pub fn normalize_base_url(kind: ProviderKind, raw: &str) -> Result<String, AppError> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err(AppError::validation("Base URL 不能为空").with_field("baseUrl"));
    }
    let url = reqwest::Url::parse(trimmed).map_err(|_| {
        AppError::validation("Base URL 必须是合法的 http(s) 地址").with_field("baseUrl")
    })?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(AppError::validation("Base URL 仅支持 http 或 https").with_field("baseUrl"));
    }
    if url.host_str().is_none() {
        return Err(AppError::validation("Base URL 缺少主机名").with_field("baseUrl"));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(AppError::validation("Base URL 不应包含用户名或密码").with_field("baseUrl"));
    }
    if url.query().is_some() || url.fragment().is_some() {
        return Err(AppError::validation("Base URL 不应包含查询参数或片段").with_field("baseUrl"));
    }
    if kind == ProviderKind::Ollama {
        let host = url.host_str().unwrap_or("").to_ascii_lowercase();
        let is_local = matches!(host.as_str(), "127.0.0.1" | "localhost" | "::1" | "[::1]");
        if !is_local {
            return Err(AppError::validation(
                "Ollama Base URL 必须指向本机（127.0.0.1 或 localhost）",
            )
            .with_field("baseUrl")
            .with_action("open_settings:providers"));
        }
    }
    Ok(trimmed.to_string())
}

/// Copy input validation helper used by service layer.
pub fn validate_label(raw: &str) -> Result<String, AppError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AppError::validation("显示名不能为空").with_field("label"));
    }
    if trimmed.chars().count() > 80 {
        return Err(AppError::validation("显示名不能超过 80 个字符").with_field("label"));
    }
    Ok(trimmed.to_string())
}

pub fn unsupported_kind_error() -> AppError {
    AppError::new(
        ErrorKind::Validation,
        "自定义 Provider 仅支持 OpenAI-compatible 类型",
    )
    .with_field("kind")
}
