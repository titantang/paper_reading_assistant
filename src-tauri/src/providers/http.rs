//! Shared Provider HTTP endpoint construction and response checking.

use crate::error::AppError;
use crate::platform::secrets::SecretString;
use crate::providers::error::{classify_reqwest_error, classify_status};
use crate::providers::types::ProviderConfig;

pub fn openai_endpoint(base_url: &str, resource: &str) -> String {
    let base = base_url.trim().trim_end_matches('/');
    if base.ends_with("/v1") {
        format!("{base}/{resource}")
    } else {
        format!("{base}/v1/{resource}")
    }
}

pub fn anthropic_endpoint(base_url: &str, resource: &str) -> String {
    let base = base_url.trim().trim_end_matches('/');
    if base.ends_with("/v1") {
        format!("{base}/{resource}")
    } else {
        format!("{base}/v1/{resource}")
    }
}

pub fn ollama_chat_endpoint(base_url: &str) -> String {
    openai_endpoint(base_url, "chat/completions")
}

pub fn ollama_tags_endpoint(base_url: &str) -> String {
    let base = base_url.trim().trim_end_matches('/');
    let root = base.strip_suffix("/v1").unwrap_or(base);
    format!("{root}/api/tags")
}

/// Read a bounded body string from an HTTP response for error classification.
const MAX_ERROR_BODY_BYTES: usize = 64 * 1024;

pub async fn response_body_bounded(mut resp: reqwest::Response) -> String {
    let mut collected = Vec::new();
    while let Ok(Some(chunk)) = resp.chunk().await {
        collected.extend_from_slice(&chunk);
        if collected.len() >= MAX_ERROR_BODY_BYTES {
            collected.truncate(MAX_ERROR_BODY_BYTES);
            break;
        }
    }
    String::from_utf8_lossy(&collected).into_owned()
}

/// Convert a non-success response into a classified error; return the response
/// untouched on success.
pub async fn check_response(
    response: reqwest::Response,
    config: &ProviderConfig,
    secret: Option<&SecretString>,
) -> Result<reqwest::Response, AppError> {
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    let retry_after = response
        .headers()
        .get("retry-after")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let body = response_body_bounded(response).await;
    Err(classify_status(
        status.as_u16(),
        &body,
        retry_after.as_deref(),
        &config.id,
        secret,
    ))
}

pub fn map_reqwest_error(
    err: reqwest::Error,
    config: &ProviderConfig,
    secret: Option<&SecretString>,
) -> AppError {
    classify_reqwest_error(&err, &config.id, secret)
}
