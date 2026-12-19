//! Explicit AI explanation workflow: anchored context assembly, AI Thread and
//! message persistence, streaming answers, stop, regenerate, and thread model
//! switching.
//!
//! All model calls and context/payload construction live in Rust. SQLite is
//! the source of truth for threads/messages; `ai_messages.context_json` only
//! stores request metadata (never full paper text or secrets).

pub mod context;
pub mod excerpts;
pub mod service;

pub use context::{
    AiAnchorInput, AiAnchorKind, AiAnchorSnapshot, AiContextMetadata, AiContextOptions,
    AiPayloadPreview, AiPreviewMessage,
};
pub use excerpts::{
    AiExcerptView, DeleteAiExcerptRequest, EditAiExcerptRequest, SaveAiExcerptRequest,
    SaveAiExcerptResult, UpdateAiExcerptFromMessageRequest,
};
pub use service::{
    execute_ai_run, prepare_ask, prepare_ask_with_options, prepare_regenerate, preview_context,
    AiAnchorThreads, AiAskCommandRequest, AiAskRequest, AiCreateThreadRequest, AiEvent,
    AiMessageView, AiPreviewRequest, AiRegenerateRequest, AiRouteInfo, AiRunResult,
    AiSetThreadModelRequest, AiStreamExecutor, AiThreadDetail, AiThreadRoute, AiThreadSummary,
    AiTokenUsage, PreparedAiRun, RegistryAiExecutor,
};
