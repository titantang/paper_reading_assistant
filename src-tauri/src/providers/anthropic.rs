//! Anthropic Messages API adapter (unary + SSE streaming + structured output).

use crate::error::{AppError, ErrorKind};
use crate::logging;
use crate::platform::secrets::SecretString;
use crate::providers::error::{
    classify_reqwest_error, sanitize_provider_message, stream_error_from_event,
};
use crate::providers::http::{anthropic_endpoint, check_response, map_reqwest_error};
use crate::providers::retry::{run_with_retry, RetryPolicy};
use crate::providers::traits::{ChatProvider, TranslationProvider};
use crate::providers::translation::{
    build_translation_chat_request, parse_translation_response, parse_translation_response_partial,
    PartialTranslationResult,
};
use crate::providers::types::{
    capabilities_for, Capabilities, ChatRequest, ChatResponse, ChatRole, ProviderConfig,
    ResponseFormat, StreamOutcome, TokenUsage, TranslationRequest, TranslationResult,
};
use async_trait::async_trait;
use futures_util::StreamExt;
use serde_json::{json, Value};
use tokio_util::sync::CancellationToken;

pub const ANTHROPIC_VERSION: &str = "2023-06-01";

#[derive(Clone)]
pub struct AnthropicProvider {
    config: ProviderConfig,
    api_key: Option<SecretString>,
    client: reqwest::Client,
    retry: RetryPolicy,
}

impl AnthropicProvider {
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
        anthropic_endpoint(&self.config.base_url, "messages")
    }

    fn build_body(&self, request: &ChatRequest, stream: bool) -> Value {
        let mut system_parts: Vec<String> = Vec::new();
        let mut messages: Vec<Value> = Vec::new();
        for message in &request.messages {
            match message.role {
                ChatRole::System => system_parts.push(message.content.clone()),
                role => messages.push(json!({
                    "role": role.as_str(),
                    "content": message.content
                })),
            }
        }
        let mut body = json!({
            "model": request.model,
            "max_tokens": request.max_output_tokens.unwrap_or(1024).max(1),
            "messages": messages,
            "stream": stream
        });
        if !system_parts.is_empty() {
            body["system"] = json!(system_parts.join("\n\n"));
        }
        if let Some(temperature) = request.temperature {
            body["temperature"] = json!(temperature);
        }
        if let ResponseFormat::JsonSchema { schema, .. } = &request.response_format {
            body["output_config"] = json!({
                "format": {
                    "type": "json_schema",
                    "schema": schema
                }
            });
        }
        body
    }

    fn apply_headers(&self, builder: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        let builder = builder
            .header("anthropic-version", ANTHROPIC_VERSION)
            .header("content-type", "application/json");
        match &self.api_key {
            Some(key) => builder.header("x-api-key", key.expose_secret()),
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
        let builder = self.client.post(self.endpoint()).json(&body);
        let response = self
            .apply_headers(builder)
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
        parse_anthropic_message(&self.config.id, &value)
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
                    .json(&body)
                    .header("anthropic-version", ANTHROPIC_VERSION);
                builder = builder.header("content-type", "application/json");
                if let Some(key) = api_key.as_ref() {
                    builder = builder.header("x-api-key", key.expose_secret());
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

fn parse_anthropic_message(provider_id: &str, value: &Value) -> Result<ChatResponse, AppError> {
    let content = value
        .get("content")
        .and_then(Value::as_array)
        .ok_or_else(|| invalid_response(provider_id, "缺少 content 数组"))?;
    let mut text = String::new();
    for block in content {
        if block.get("type").and_then(Value::as_str) == Some("text") {
            if let Some(piece) = block.get("text").and_then(Value::as_str) {
                text.push_str(piece);
            }
        }
    }
    let stop_reason = value
        .get("stop_reason")
        .and_then(Value::as_str)
        .map(str::to_string);
    if text.trim().is_empty() {
        if stop_reason.as_deref() == Some("refusal") {
            return Err(AppError::new(
                ErrorKind::ContentRefused,
                format!("Provider {provider_id} 拒绝了该内容请求"),
            )
            .with_provider(provider_id.to_string())
            .with_retryable(false));
        }
        return Err(invalid_response(provider_id, "content 中没有文本"));
    }
    Ok(ChatResponse {
        text,
        usage: parse_anthropic_usage(value.get("usage")),
        finish_reason: stop_reason,
        model: value
            .get("model")
            .and_then(Value::as_str)
            .map(str::to_string),
    })
}

fn parse_anthropic_usage(usage: Option<&Value>) -> TokenUsage {
    TokenUsage {
        input_tokens: usage
            .and_then(|u| u.get("input_tokens"))
            .and_then(Value::as_u64),
        output_tokens: usage
            .and_then(|u| u.get("output_tokens"))
            .and_then(Value::as_u64),
    }
}

fn invalid_response(provider_id: &str, reason: &str) -> AppError {
    AppError::provider_request(format!("Provider {provider_id} 响应无效：{reason}"))
        .with_provider(provider_id.to_string())
        .with_retryable(false)
}

#[async_trait]
impl ChatProvider for AnthropicProvider {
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
        let mut saw_stop = false;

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
            let bytes = chunk.map_err(|_| {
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
                let Some(payload) = line.strip_prefix("data:") else {
                    continue;
                };
                let payload = payload.trim();
                if payload.is_empty() {
                    continue;
                }
                let Ok(value) = serde_json::from_str::<Value>(payload) else {
                    continue;
                };
                match value.get("type").and_then(Value::as_str).unwrap_or("") {
                    "message_start" => {
                        if let Some(message) = value.get("message") {
                            model = message
                                .get("model")
                                .and_then(Value::as_str)
                                .map(str::to_string);
                            let start_usage = parse_anthropic_usage(message.get("usage"));
                            if start_usage.input_tokens.is_some() {
                                usage.input_tokens = start_usage.input_tokens;
                            }
                            if start_usage.output_tokens.is_some() {
                                usage.output_tokens = start_usage.output_tokens;
                            }
                        }
                    }
                    "content_block_delta" => {
                        if let Some(delta) = value.get("delta") {
                            if delta.get("type").and_then(Value::as_str) == Some("text_delta") {
                                if let Some(piece) = delta.get("text").and_then(Value::as_str) {
                                    if !piece.is_empty() {
                                        on_delta(piece.to_string());
                                        text.push_str(piece);
                                    }
                                }
                            }
                        }
                    }
                    "message_delta" => {
                        if let Some(delta) = value.get("delta") {
                            if let Some(reason) = delta.get("stop_reason").and_then(Value::as_str) {
                                finish_reason = Some(reason.to_string());
                            }
                        }
                        let delta_usage = parse_anthropic_usage(value.get("usage"));
                        if delta_usage.output_tokens.is_some() {
                            usage.output_tokens = delta_usage.output_tokens;
                        }
                        if delta_usage.input_tokens.is_some() {
                            usage.input_tokens = delta_usage.input_tokens;
                        }
                    }
                    "message_stop" => {
                        saw_stop = true;
                    }
                    "error" => {
                        let error = value.get("error").unwrap_or(&value);
                        return Err(stream_error_from_event(
                            error,
                            &self.config.id,
                            self.api_key.as_ref(),
                        ));
                    }
                    _ => {}
                }
            }
        }

        if !saw_stop && finish_reason.is_none() {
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
impl TranslationProvider for AnthropicProvider {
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
