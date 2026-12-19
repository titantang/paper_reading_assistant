//! Explicit AI explanation workflow: anchored context assembly, AI Thread and
//! message persistence, streaming answers, stop, regenerate, and thread model
//! switching.
//!
//! All model calls and context/payload construction live in Rust. SQLite is
//! the source of truth for threads/messages; `ai_messages.context_json` only
//! stores request metadata (never full paper text or secrets).

pub mod context;
pub mod service;

pub use context::{
    AiAnchorInput, AiAnchorKind, AiAnchorSnapshot, AiContextMetadata, AiPayloadPreview,
    AiPreviewMessage,
};
pub use service::{
    AiAnchorThreads, AiAskRequest, AiCreateThreadRequest, AiEvent, AiMessageView, AiRegenerateRequest,
    AiRouteInfo, AiRunResult, AiSetThreadModelRequest, AiStreamExecutor, AiThreadDetail,
    AiThreadRoute, AiThreadSummary, AiTokenUsage, PreparedAiRun, RegistryAiExecutor,
    execute_ai_run, prepare_ask, prepare_regenerate,
};
