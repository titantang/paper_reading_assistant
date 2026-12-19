//! Deterministic development/test mock Provider.
//!
//! Compiled only under `debug_assertions`; release builds omit this module and
//! its marker entirely.

use crate::error::AppError;
use crate::providers::traits::{ChatProvider, TranslationProvider};
use crate::providers::types::{
    capabilities_for, Capabilities, ChatRequest, ChatResponse, ProviderConfig, ProviderKind,
    ProviderPreset, StreamOutcome, TokenUsage, TranslationRequest, TranslationResult,
};
use async_trait::async_trait;
use std::collections::BTreeMap;
use tokio_util::sync::CancellationToken;

/// Marker string used by the release-compile-out test.
pub const MARKER: &str = "PRPA_MOCK_PROVIDER_DEV_ONLY_MARKER";

pub fn marker() -> &'static str {
    MARKER
}

/// Deterministic mock configuration (local, no network, no secrets).
pub fn mock_config() -> ProviderConfig {
    ProviderConfig {
        id: "mock".to_string(),
        preset: Some(ProviderPreset::Ollama),
        kind: ProviderKind::Ollama,
        label: "Deterministic Mock".to_string(),
        base_url: "http://127.0.0.1:0".to_string(),
        models: vec!["mock-fast".to_string()],
        enabled: true,
        api_key_hint: None,
        created_at: String::new(),
        updated_at: String::new(),
    }
}

#[derive(Debug, Clone, Default)]
pub struct MockProvider;

impl MockProvider {
    pub fn new() -> Self {
        Self
    }
}

#[async_trait]
impl ChatProvider for MockProvider {
    fn capabilities(&self) -> Capabilities {
        capabilities_for(&mock_config())
    }

    async fn chat(&self, request: ChatRequest) -> Result<ChatResponse, AppError> {
        let last_user = request
            .messages
            .iter()
            .rev()
            .find(|m| m.role == crate::providers::types::ChatRole::User)
            .map(|m| m.content.as_str())
            .unwrap_or("");
        Ok(ChatResponse {
            text: format!("[mock answer] {last_user}"),
            usage: TokenUsage {
                input_tokens: Some(last_user.chars().count() as u64),
                output_tokens: Some(12),
            },
            finish_reason: Some("stop".to_string()),
            model: Some(request.model),
        })
    }

    async fn stream_chat(
        &self,
        request: ChatRequest,
        on_delta: &mut (dyn FnMut(String) + Send),
        cancel: CancellationToken,
    ) -> Result<StreamOutcome, AppError> {
        if cancel.is_cancelled() {
            return Err(AppError::cancelled("mock stream cancelled"));
        }
        let response = self.chat(request).await?;
        let chunks: Vec<char> = response.text.chars().collect();
        let mut emitted = String::new();
        for chunk in chunks.chunks(4) {
            if cancel.is_cancelled() {
                return Err(AppError::cancelled("mock stream cancelled"));
            }
            let piece: String = chunk.iter().collect();
            on_delta(piece.clone());
            emitted.push_str(&piece);
            tokio::task::yield_now().await;
        }
        Ok(StreamOutcome {
            text: emitted,
            usage: response.usage,
            finish_reason: response.finish_reason,
            model: response.model,
        })
    }
}

#[async_trait]
impl TranslationProvider for MockProvider {
    fn capabilities(&self) -> Capabilities {
        capabilities_for(&mock_config())
    }

    async fn translate_blocks(
        &self,
        request: TranslationRequest,
    ) -> Result<TranslationResult, AppError> {
        let mut translations = BTreeMap::new();
        for block in &request.blocks {
            translations.insert(
                block.block_id.clone(),
                format!("[mock {}] {}", request.target_language, block.text),
            );
        }
        Ok(TranslationResult {
            translations,
            usage: TokenUsage {
                input_tokens: Some(request.blocks.iter().map(|b| b.text.len() as u64).sum()),
                output_tokens: Some(16),
            },
        })
    }
}
