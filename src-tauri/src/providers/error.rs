//! Provider error classification into the closed `AppError.kind` set.
//!
//! Messages are user-actionable but sanitized: API keys are scrubbed, error
//! bodies are redacted/truncated, and prompts/paper text are never included.

use crate::error::{AppError, ErrorKind};
use crate::logging;
use crate::platform::secrets::SecretString;
use serde_json::Value;

const MAX_MESSAGE_CHARS: usize = 320;

/// Remove the exact API key (if known), redact credential patterns, collapse
/// whitespace, and bound length so provider error bodies cannot leak secrets
/// or large content into errors/logs.
pub fn sanitize_provider_message(message: &str, secret: Option<&SecretString>) -> String {
    let mut cleaned = message.to_string();
    if let Some(secret) = secret {
        let exposed = secret.expose_secret();
        if !exposed.is_empty() {
            cleaned = cleaned.replace(exposed, "[REDACTED]");
        }
    }
    let cleaned = logging::redact_sensitive(&cleaned);
    let collapsed = cleaned
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim()
        .to_string();
    if collapsed.chars().count() > MAX_MESSAGE_CHARS {
        let mut truncated: String = collapsed.chars().take(MAX_MESSAGE_CHARS).collect();
        truncated.push('…');
        truncated
    } else {
        collapsed
    }
}

fn parse_error_json(body: &str) -> (Option<String>, Option<String>, Option<String>) {
    let Ok(value) = serde_json::from_str::<Value>(body) else {
        return (None, None, None);
    };
    let error = value.get("error").unwrap_or(&value);
    let message = error
        .get("message")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| {
            value
                .get("message")
                .and_then(Value::as_str)
                .map(str::to_string)
        });
    let error_type = error
        .get("type")
        .and_then(Value::as_str)
        .map(str::to_string);
    let code = match error.get("code") {
        Some(Value::String(code)) => Some(code.clone()),
        Some(Value::Number(code)) => Some(code.to_string()),
        _ => None,
    };
    (code, error_type, message)
}

fn parse_retry_after_header(value: &str) -> Option<u64> {
    let trimmed = value.trim();
    if let Ok(seconds) = trimmed.parse::<u64>() {
        return Some(seconds);
    }
    if let Ok(datetime) =
        time::OffsetDateTime::parse(trimmed, &time::format_description::well_known::Rfc2822)
    {
        let now = time::OffsetDateTime::now_utc();
        let delta = datetime - now;
        if delta.is_negative() {
            return Some(0);
        }
        return Some(delta.whole_seconds().max(0) as u64);
    }
    None
}

pub fn parse_retry_after(value: &str) -> Option<u64> {
    parse_retry_after_header(value)
}

fn quota_code(code: Option<&str>, error_type: Option<&str>, message_lower: &str) -> bool {
    let code = code.unwrap_or("").to_ascii_lowercase();
    let error_type = error_type.unwrap_or("").to_ascii_lowercase();
    const QUOTA_CODES: &[&str] = &[
        "insufficient_quota",
        "credit_balance_exhausted",
        "project_spend_limit_exceeded",
        "organization_spend_limit_exceeded",
        "enforced_spend_limit_reached",
        "billing_hard_limit_reached",
        "insufficient_balance",
        "quota_exceeded",
    ];
    if QUOTA_CODES.contains(&code.as_str()) || QUOTA_CODES.contains(&error_type.as_str()) {
        return true;
    }
    if error_type.contains("billing") || error_type.contains("quota") {
        return true;
    }
    message_lower.contains("insufficient_quota")
        || message_lower.contains("spend limit")
        || message_lower.contains("billing")
        || message_lower.contains("credit balance")
        || message_lower.contains("credit_balance")
        || message_lower.contains("insufficient balance")
        || message_lower.contains("payment required")
        || message_lower.contains("quota")
        || message_lower.contains("余额不足")
}

fn context_overflow_message(message_lower: &str) -> bool {
    [
        "context length",
        "context_length",
        "context window",
        "maximum context",
        "too many tokens",
        "prompt is too long",
        "input is too long",
        "input length",
        "exceeds the context",
        "request too large",
        "context overflow",
    ]
    .iter()
    .any(|needle| message_lower.contains(needle))
}

fn content_refused_message(message_lower: &str, error_type: Option<&str>) -> bool {
    let error_type = error_type.unwrap_or("").to_ascii_lowercase();
    error_type.contains("content_filter")
        || error_type.contains("content_policy")
        || error_type.contains("safety")
        || message_lower.contains("content policy")
        || message_lower.contains("content_filter")
        || message_lower.contains("safety")
        || message_lower.contains("moderation")
        || message_lower.contains("refused")
        || message_lower.contains("refusal")
        || message_lower.contains("content refused")
}

/// Classify a non-2xx Provider HTTP response into a closed `AppError`.
pub fn classify_status(
    status: u16,
    body: &str,
    retry_after_header: Option<&str>,
    provider_id: &str,
    secret: Option<&SecretString>,
) -> AppError {
    let (code, error_type, raw_message) = parse_error_json(body);
    let message_lower = raw_message
        .clone()
        .unwrap_or_else(|| body.to_string())
        .to_ascii_lowercase();
    let sanitized = sanitize_provider_message(
        raw_message
            .as_deref()
            .filter(|m| !m.trim().is_empty())
            .unwrap_or(body),
        secret,
    );
    let detail = if sanitized.is_empty() {
        String::new()
    } else {
        format!("：{sanitized}")
    };
    let retry_after_sec = retry_after_header.and_then(parse_retry_after_header);

    let build = |kind: ErrorKind, message: String| {
        AppError::new(kind, format!("Provider {provider_id} {message}{detail}"))
            .with_provider(provider_id.to_string())
    };

    let quota_error = || {
        build(
            ErrorKind::Quota,
            "请求被拒绝：配额、余额或花费上限已用尽".to_string(),
        )
        .with_retryable(false)
        .with_action("check provider quota")
    };

    match status {
        401 => build(
            ErrorKind::Auth,
            "认证失败（请检查 API Key 或权限）".to_string(),
        )
        .with_retryable(false)
        .with_action("open_settings:providers"),
        403 => {
            if quota_code(code.as_deref(), error_type.as_deref(), &message_lower) {
                quota_error()
            } else {
                build(
                    ErrorKind::Auth,
                    "认证失败（请检查 API Key 或权限）".to_string(),
                )
                .with_retryable(false)
                .with_action("open_settings:providers")
            }
        }
        402 => build(
            ErrorKind::Quota,
            "账户余额或配额不足（请检查计费/配额设置）".to_string(),
        )
        .with_retryable(false)
        .with_action("check provider quota"),
        429 => {
            if quota_code(code.as_deref(), error_type.as_deref(), &message_lower) {
                build(
                    ErrorKind::Quota,
                    "请求被拒绝：配额或花费上限已用尽".to_string(),
                )
                .with_retryable(false)
                .with_action("check provider quota")
            } else {
                let mut err = build(ErrorKind::RateLimited, "请求过于频繁，已被限流".to_string())
                    .with_retryable(true)
                    .with_action("wait and retry");
                if let Some(seconds) = retry_after_sec {
                    err = err.with_retry_after_sec(seconds);
                }
                err
            }
        }
        400 | 413 => {
            if quota_code(code.as_deref(), error_type.as_deref(), &message_lower) {
                quota_error()
            } else if status == 413 || context_overflow_message(&message_lower) {
                build(
                    ErrorKind::ContextOverflow,
                    "输入超出上下文窗口限制（请缩小上下文或切换模型）".to_string(),
                )
                .with_retryable(false)
                .with_action("reduce context or switch model")
            } else if content_refused_message(&message_lower, error_type.as_deref()) {
                build(
                    ErrorKind::ContentRefused,
                    "请求内容被 Provider 内容策略拒绝".to_string(),
                )
                .with_retryable(false)
            } else {
                build(
                    ErrorKind::ProviderRequest,
                    "请求无效（请检查模型名与请求参数）".to_string(),
                )
                .with_retryable(false)
                .with_action("check model and request")
            }
        }
        422 => {
            if quota_code(code.as_deref(), error_type.as_deref(), &message_lower) {
                quota_error()
            } else if content_refused_message(&message_lower, error_type.as_deref()) {
                build(
                    ErrorKind::ContentRefused,
                    "请求内容被 Provider 内容策略拒绝".to_string(),
                )
                .with_retryable(false)
            } else {
                build(
                    ErrorKind::ProviderRequest,
                    "请求参数无效（请检查模型名与请求参数）".to_string(),
                )
                .with_retryable(false)
                .with_action("check model and request")
            }
        }
        404 => build(
            ErrorKind::ProviderRequest,
            "未找到指定资源或模型（请检查 Base URL 与模型名）".to_string(),
        )
        .with_retryable(false)
        .with_action("open_settings:providers"),
        408 => build(ErrorKind::Network, "请求超时".to_string())
            .with_retryable(true)
            .with_action("retry"),
        409 => build(ErrorKind::ProviderRequest, "请求冲突".to_string())
            .with_retryable(true)
            .with_action("retry"),
        500..=599 => {
            let label = if status == 529 {
                "Provider 过载"
            } else {
                "Provider 服务暂时不可用"
            };
            build(ErrorKind::ProviderRequest, label.to_string())
                .with_retryable(true)
                .with_action("retry")
        }
        _ => build(
            ErrorKind::ProviderRequest,
            format!("请求失败（HTTP {status}）"),
        )
        .with_retryable(false),
    }
}

fn is_offline_transport_detail(detail: &str) -> bool {
    let lower = detail.to_ascii_lowercase();
    [
        "dns error",
        "failed to lookup address",
        "nodename nor servname",
        "name or service not known",
        "network is unreachable",
        "network unreachable",
        "network is down",
        "no route to host",
        "host is unreachable",
        "internet connection appears to be offline",
        "offline",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

/// Classify a transport-level failure into `offline` or `network` while
/// keeping the two kinds distinct. Pure seam used by `classify_reqwest_error`.
pub fn classify_transport_failure(
    provider_id: &str,
    timed_out: bool,
    connect: bool,
    detail: &str,
) -> AppError {
    let full_message = |message: String| {
        if detail.is_empty() || detail.contains("[REDACTED]") {
            message
        } else {
            format!("{message}：{detail}")
        }
    };
    if timed_out {
        return AppError::network(full_message(format!("Provider {provider_id} 请求超时")))
            .with_provider(provider_id.to_string())
            .with_retryable(true)
            .with_action("retry");
    }
    if connect && is_offline_transport_detail(detail) {
        return AppError::offline(full_message(format!(
            "Provider {provider_id} 当前离线或网络不可达（请检查网络连接后手动重试）"
        )))
        .with_provider(provider_id.to_string())
        .with_retryable(true)
        .with_action("retry");
    }
    let message = if connect {
        format!("Provider {provider_id} 无法连接（请检查网络与 Base URL）")
    } else {
        format!("Provider {provider_id} 网络请求失败")
    };
    AppError::network(full_message(message))
        .with_provider(provider_id.to_string())
        .with_retryable(true)
        .with_action("retry")
}

pub fn classify_reqwest_error(
    err: &reqwest::Error,
    provider_id: &str,
    secret: Option<&SecretString>,
) -> AppError {
    let mut parts = vec![err.to_string()];
    let mut source = std::error::Error::source(err);
    while let Some(cause) = source {
        parts.push(cause.to_string());
        source = cause.source();
    }
    let detail = sanitize_provider_message(&parts.join(": "), secret);
    classify_transport_failure(provider_id, err.is_timeout(), err.is_connect(), &detail)
}

/// Extract a message from a mid-stream provider error event (SSE `error`
/// payload) and classify it without ever including request content.
pub fn stream_error_from_event(
    error_value: &Value,
    provider_id: &str,
    secret: Option<&SecretString>,
) -> AppError {
    let error_type = error_value
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("stream_error");
    let raw_message = error_value
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("stream interrupted");
    let sanitized = sanitize_provider_message(raw_message, secret);
    let mut err = AppError::provider_request(format!(
        "Provider {provider_id} 流式响应出错（{error_type}）：{sanitized}"
    ))
    .with_provider(provider_id.to_string())
    .with_retryable(false);
    match error_type {
        "overloaded_error" | "server_error" => {
            err = err.with_retryable(false).with_action("retry");
        }
        _ => {}
    }
    err
}
