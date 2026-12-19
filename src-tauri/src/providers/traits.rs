//! Unified Rust Provider traits. The same configured Provider can serve both
//! chat/explanation (`ChatProvider`) and batch translation
//! (`TranslationProvider`), while the two traits stay independent so a future
//! dedicated translation adapter (e.g. DeepL) can implement only
//! `TranslationProvider`.

use crate::error::AppError;
use crate::providers::translation::PartialTranslationResult;
use crate::providers::types::{
    Capabilities, ChatRequest, ChatResponse, StreamOutcome, TranslationRequest, TranslationResult,
};
use async_trait::async_trait;
use tokio_util::sync::CancellationToken;

#[async_trait]
pub trait ChatProvider: Send + Sync {
    fn capabilities(&self) -> Capabilities;

    async fn chat(&self, request: ChatRequest) -> Result<ChatResponse, AppError>;

    async fn stream_chat(
        &self,
        request: ChatRequest,
        on_delta: &mut (dyn FnMut(String) + Send),
        cancel: CancellationToken,
    ) -> Result<StreamOutcome, AppError>;
}

#[async_trait]
pub trait TranslationProvider: Send + Sync {
    fn capabilities(&self) -> Capabilities;

    async fn translate_blocks(
        &self,
        request: TranslationRequest,
    ) -> Result<TranslationResult, AppError>;

    /// Lenient batch translation used by the page pipeline: valid entries are
    /// returned even when some IDs are missing/blank/duplicated so only the
    /// affected blocks are retried. Implementations without partial recovery
    /// fall back to the strict method.
    async fn translate_blocks_partial(
        &self,
        request: TranslationRequest,
    ) -> Result<PartialTranslationResult, AppError> {
        let result = self.translate_blocks(request).await?;
        Ok(PartialTranslationResult {
            translations: result.translations,
            usage: result.usage,
            ..PartialTranslationResult::default()
        })
    }
}

// Future extension point: a dedicated DeepL adapter would implement only
// `TranslationProvider` without changing pipeline, UI, or cache contracts.
