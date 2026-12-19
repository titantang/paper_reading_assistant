//! OpenAI-compatible Chat Completions adapter (OpenAI, DeepSeek, Ollama `/v1`,
//! and custom compatible endpoints).

use crate::error::AppError;
use crate::logging;
use crate::platform::secrets::SecretString;
use crate::providers::error::{
    classify_reqwest_error, sanitize_provider_message, stream_error_from_event,
};
use crate::providers::http::{check_response, map_reqwest_error, openai_endpoint};
use crate::providers::retry::{run_with_retry, RetryPolicy};
use crate::providers::traits::{ChatProvider, TranslationProvider};
use crate::providers::translation::{
    build_translation_chat_request, parse_translation_response, parse_translation_response_partial,
    PartialTranslationResult,
};
use crate::providers::types::{
    capabilities_for, Capabilities, ChatRequest, ChatResponse, ProviderConfig, ProviderPreset,
    ResponseFormat, StreamOutcome, TokenUsage, TranslationRequest, TranslationResult,
};
use async_trait::async_trait;
use futures_util::StreamExt;
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

#[derive(Clone)]
pub struct OpenAiCompatibleProvider {
    config: ProviderConfig,
    api_key: Option<SecretString>,
    client: reqwest::Client,
    retry: RetryPolicy,
}

impl OpenAiCompatibleProvider {
    pub fn new(
        config: ProviderConfig,
        api_key: Option<SecretString>,
        client: reqwest::Client,
        retry: RetryPolicy,
    ) -> Self {
        Self {
            config,
            api_key,
            client,
            retry,
        }
    }

    fn endpoint(&self) -> String {
        openai_endpoint(&self.config.base_url, "chat/completions")
    }

    fn build_body(&self, request: &ChatRequest, stream: bool) -> Value {
        let messages: Vec<Value> = request
            .messages
            .iter()
            .map(|m| json!({ "role": m.role.as_str(), "content": m.content }))
            .collect();
        let mut body = json!({
            "model": request.model,
            "messages": messages,
            "stream": stream
        });
        if let Some(temperature) = request.temperature {
            body["temperature"] = json!(temperature);
        }
        if let Some(max_tokens) = request.max_output_tokens {
            body["max_tokens"] = json!(max_tokens);
        }
        match &request.response_format {
            ResponseFormat::Text => {}
            ResponseFormat::JsonObject => {
                body["response_format"] = json!({ "type": "json_object" });
            }
            ResponseFormat::JsonSchema { name, schema } => {
                body["response_format"] = json!({
                    "type": "json_schema",
                    "json_schema": {
                        "name": name,
                        "strict": true,
                        "schema": schema
                    }
                });
            }
        }
        // DeepSeek supports an explicit thinking toggle; translation disables it.
        if self.config.preset == Some(ProviderPreset::DeepSeek) {
            if let Some(enabled) = request.reasoning_enabled {
                body["thinking"] = json!({ "type": if enabled { "enabled" } else { "disabled" } });
            }
        }
        if stream && self.config.kind != crate::providers::types::ProviderKind::Ollama {
            body["stream_options"] = json!({ "include_usage": true });
        }
        if self.config.kind == crate::providers::types::ProviderKind::Ollama {
            // Ollama's OpenAI-compatible endpoint accepts num_ctx at the top
            // level (forwarded to options.num_ctx on new servers; ignored by
            // older ones). Always send an explicit context size.
            body["num_ctx"] = json!(crate::providers::ollama::DEFAULT_OLLAMA_NUM_CTX);
        }
        body
    }

    fn apply_auth(&self, builder: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        match &self.api_key {
            Some(key) => builder.bearer_auth(key.expose_secret()),
            None => builder,
        }
    }

    fn log_request(&self, request: &ChatRequest, stream: bool) {
        logging::log_event(
            log::Level::Info,
            "provider_request_started",
            &[
                ("provider_id", &self.config.id),
                ("provider_kind", self.config.kind.as_str()),
                ("model", &request.model),
                ("stream", if stream { "true" } else { "false" }),
            ],
        );
    }

    async fn chat_once(&self, request: &ChatRequest) -> Result<ChatResponse, AppError> {
        self.log_request(request, false);
        let body = self.build_body(request, false);
        let builder = self
            .client
            .post(self.endpoint())
            .header("content-type", "application/json")
            .json(&body);
        let response = self
            .apply_auth(builder)
            .send()
            .await
            .map_err(|e| map_reqwest_error(e, &self.config, self.api_key.as_ref()))?;
        let response = check_response(response, &self.config, self.api_key.as_ref()).await?;
        let value: Value = response.json().await.map_err(|e| {
            let detail = sanitize_provider_message(&e.to_string(), self.api_key.as_ref());
            AppError::provider_request(format!(
                "Provider {} 返回了无法解析的响应：{detail}",
                self.config.id
            ))
            .with_provider(self.config.id.clone())
            .with_retryable(false)
        })?;

        let message = value
            .pointer("/choices/0/message")
            .ok_or_else(|| invalid_response(&self.config.id, "缺少 choices[0].message"))?;
        let text = extract_content_text(message.get("content"));
        let text = text.ok_or_else(|| invalid_response(&self.config.id, "message.content 为空"))?;
        let finish_reason = value
            .pointer("/choices/0/finish_reason")
            .and_then(Value::as_str)
            .map(str::to_string);
        let usage = parse_usage(&value);
        let model = value
            .get("model")
            .and_then(Value::as_str)
            .map(str::to_string);
        Ok(ChatResponse {
            text,
            usage,
            finish_reason,
            model,
        })
    }

    async fn stream_initial_response(
        &self,
        request: &ChatRequest,
        cancel: &CancellationToken,
    ) -> Result<reqwest::Response, AppError> {
        let body = self.build_body(request, true);
        let url = self.endpoint();
        let client = self.client.clone();
        let config = self.config.clone();
        let api_key = self.api_key.clone();
        run_with_retry(&self.retry, &self.config.id, Some(cancel), |_attempt| {
            let client = client.clone();
            let config = config.clone();
            let api_key = api_key.clone();
            let url = url.clone();
            let body = body.clone();
            async move {
                let mut builder = client
                    .post(url)
                    .header("content-type", "application/json")
                    .json(&body);
                if let Some(key) = api_key.as_ref() {
                    builder = builder.bearer_auth(key.expose_secret());
                }
                let response = builder
                    .send()
                    .await
                    .map_err(|e| classify_reqwest_error(&e, &config.id, api_key.as_ref()))?;
                check_response(response, &config, api_key.as_ref()).await
            }
        })
        .await
    }
}

fn extract_content_text(content: Option<&Value>) -> Option<String> {
    match content? {
        Value::String(text) => Some(text.clone()),
        Value::Array(parts) => {
            let mut combined = String::new();
            for part in parts {
                if let Some(text) = part.get("text").and_then(Value::as_str) {
                    combined.push_str(text);
                }
            }
            if combined.is_empty() {
                None
            } else {
                Some(combined)
            }
        }
        _ => None,
    }
}

fn parse_usage(value: &Value) -> TokenUsage {
    let usage = value.get("usage");
    TokenUsage {
        input_tokens: usage
            .and_then(|u| u.get("prompt_tokens"))
            .and_then(Value::as_u64),
        output_tokens: usage
            .and_then(|u| u.get("completion_tokens"))
            .and_then(Value::as_u64),
    }
}

fn invalid_response(provider_id: &str, reason: &str) -> AppError {
    AppError::provider_request(format!("Provider {provider_id} 响应无效：{reason}"))
        .with_provider(provider_id.to_string())
        .with_retryable(false)
}

#[async_trait]
impl ChatProvider for OpenAiCompatibleProvider {
    fn capabilities(&self) -> Capabilities {
        capabilities_for(&self.config)
    }

    async fn chat(&self, request: ChatRequest) -> Result<ChatResponse, AppError> {
        let this = self;
        run_with_retry(&self.retry, &self.config.id, None, |_attempt| {
            let request = request.clone();
            async move { this.chat_once(&request).await }
        })
        .await
    }

    async fn stream_chat(
        &self,
        request: ChatRequest,
        on_delta: &mut (dyn FnMut(String) + Send),
        cancel: CancellationToken,
    ) -> Result<StreamOutcome, AppError> {
        self.log_request(&request, true);
        let response = self
            .stream_initial_response(&request, &cancel)
            .await
            .inspect_err(|err| {
                logging::log_event(
                    log::Level::Warn,
                    "provider_stream_failed",
                    &[
                        ("provider_id", &self.config.id),
                        ("model", &request.model),
                        ("error_kind", err.kind.as_str()),
                    ],
                );
            })?;

        let mut stream = response.bytes_stream();
        let mut pending: Vec<u8> = Vec::new();
        let mut text = String::new();
        let mut usage = TokenUsage::default();
        let mut finish_reason: Option<String> = None;
        let mut model: Option<String> = None;
        let mut saw_done = false;

        loop {
            let chunk = tokio::select! {
                _ = cancel.cancelled() => {
                    return Err(AppError::cancelled("Provider 流式请求已取消")
                        .with_provider(self.config.id.clone())
                        .with_retryable(false));
                }
                next = stream.next() => next,
            };
            let Some(chunk) = chunk else { break };
            let bytes = chunk.map_err(|e| {
                let _ = &e;
                AppError::network(format!("Provider {} 流式响应中断", self.config.id))
                    .with_provider(self.config.id.clone())
                    .with_retryable(false)
                    .with_action("retry")
            })?;
            pending.extend_from_slice(&bytes);
            while let Some(pos) = pending.iter().position(|b| *b == b'\n') {
                let line_bytes: Vec<u8> = pending.drain(..=pos).collect();
                let line = String::from_utf8_lossy(&line_bytes);
                let line = line.trim_end_matches(['\r', '\n']);
                if line.is_empty() || line.starts_with(':') || line.starts_with("event:") {
                    continue;
                }
                let Some(payload) = line.strip_prefix("data:") else {
                    continue;
                };
                let payload = payload.trim();
                if payload == "[DONE]" {
                    saw_done = true;
                    continue;
                }
                let value: Value = match serde_json::from_str(payload) {
                    Ok(value) => value,
                    Err(_) => continue,
                };
                if let Some(error) = value.get("error") {
                    return Err(stream_error_from_event(
                        error,
                        &self.config.id,
                        self.api_key.as_ref(),
                    ));
                }
                if let Some(chunk_model) = value.get("model").and_then(Value::as_str) {
                    model = Some(chunk_model.to_string());
                }
                let chunk_usage = parse_usage(&value);
                if chunk_usage.input_tokens.is_some() {
                    usage.input_tokens = chunk_usage.input_tokens;
                }
                if chunk_usage.output_tokens.is_some() {
                    usage.output_tokens = chunk_usage.output_tokens;
                }
                if let Some(reason) = value
                    .pointer("/choices/0/finish_reason")
                    .and_then(Value::as_str)
                {
                    finish_reason = Some(reason.to_string());
                }
                if let Some(delta) = value.pointer("/choices/0/delta/content") {
                    if let Some(piece) = extract_content_text(Some(delta)) {
                        if !piece.is_empty() {
                            on_delta(piece.clone());
                            text.push_str(&piece);
                        }
                    }
                }
            }
        }

        if !saw_done && finish_reason.is_none() {
            return Err(AppError::network(format!(
                "Provider {} 流式响应在完成前中断",
                self.config.id
            ))
            .with_provider(self.config.id.clone())
            .with_retryable(false)
            .with_action("retry"));
        }

        Ok(StreamOutcome {
            text,
            usage,
            finish_reason,
            model,
        })
    }
}

#[async_trait]
impl TranslationProvider for OpenAiCompatibleProvider {
    fn capabilities(&self) -> Capabilities {
        capabilities_for(&self.config)
    }

    async fn translate_blocks(
        &self,
        request: TranslationRequest,
    ) -> Result<TranslationResult, AppError> {
        let capabilities = capabilities_for(&self.config);
        let expected_ids: Vec<String> = request
            .blocks
            .iter()
            .map(|block| block.block_id.clone())
            .collect();
        let chat_request = build_translation_chat_request(&request, &capabilities);
        let response = self.chat(chat_request).await?;
        parse_translation_response(
            &response.text,
            &expected_ids,
            &self.config.id,
            response.usage,
        )
    }

    async fn translate_blocks_partial(
        &self,
        request: TranslationRequest,
    ) -> Result<PartialTranslationResult, AppError> {
        let capabilities = capabilities_for(&self.config);
        let expected_ids: Vec<String> = request
            .blocks
            .iter()
            .map(|block| block.block_id.clone())
            .collect();
        let chat_request = build_translation_chat_request(&request, &capabilities);
        let response = self.chat(chat_request).await?;
        Ok(parse_translation_response_partial(
            &response.text,
            &expected_ids,
            response.usage,
        ))
    }
}
