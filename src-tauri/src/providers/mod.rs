//! Rust-owned Provider registry and adapters.
//!
//! All Provider HTTP, streaming, retries, rate-limit handling, capabilities,
//! privacy gating, and Keychain access live in Rust. The webview only sees
//! typed settings DTOs with masked key hints.

pub mod anthropic;
pub mod error;
pub mod explanation;
pub mod http;
#[cfg(debug_assertions)]
pub mod mock;
pub mod ollama;
pub mod openai;
pub mod privacy;
pub mod registry;
pub mod retry;
pub mod service;
pub mod traits;
pub mod translation;
pub mod types;

pub use privacy::{DisclosureCopy, PrivacyAcknowledgement, DEEPSEEK_WARNING, DISCLOSURE_VERSION};
pub use registry::ProviderRegistry;
pub use service::{
    DeleteProviderResult, ProviderPrivacyStatus, ProviderSummary, ProvidersSnapshot,
};
pub use traits::{ChatProvider, TranslationProvider};
pub use translation::{
    parse_translation_response, parse_translation_response_partial, PartialTranslationResult,
    TRANSLATION_PROMPT_VERSION,
};
pub use types::{
    Capabilities, ChatMessage, ChatRequest, ChatResponse, ChatRole, ModelInfo, OllamaProbeResult,
    OllamaStatus, ProviderConfig, ProviderConfigInput, ProviderDeleteInput, ProviderKind,
    ProviderPreset, ProviderRuntime, ProviderSaveKeyInput, ProviderTestInput, ResponseFormat,
    SetTaskDefaultInput, StreamOutcome, TaskDefault, TaskDefaults, TaskSlot, TestConnectionResult,
    TokenUsage, TranslationBlock, TranslationRequest, TranslationResult,
};

#[cfg(debug_assertions)]
pub use mock::{marker as mock_marker, MockProvider};
