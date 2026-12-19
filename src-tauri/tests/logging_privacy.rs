use log::LevelFilter;
use paper_reading_assistant_lib::logging::{
    clamp_level_filter, format_log_event, parse_level_filter, redact_sensitive,
    LOG_MAX_FILE_SIZE_BYTES, LOG_ROTATION_KEEP_ARCHIVED, LOG_TOTAL_FILES_KEPT,
};

#[test]
fn log_rotation_baseline_is_5mb_by_5_files() {
    assert_eq!(LOG_MAX_FILE_SIZE_BYTES, 5 * 1024 * 1024);
    assert_eq!(LOG_TOTAL_FILES_KEPT, 5);
    // tauri-plugin-log counts archived files separately from the active file.
    assert_eq!(LOG_TOTAL_FILES_KEPT, LOG_ROTATION_KEEP_ARCHIVED + 1);
}

#[test]
fn log_level_defaults_to_info_and_clamps_verbose_levels_in_release() {
    assert_eq!(parse_level_filter(None), LevelFilter::Info);
    assert_eq!(parse_level_filter(Some("")), LevelFilter::Info);
    assert_eq!(parse_level_filter(Some("warn")), LevelFilter::Warn);
    assert_eq!(parse_level_filter(Some("nonsense")), LevelFilter::Info);
    if cfg!(debug_assertions) {
        assert_eq!(parse_level_filter(Some("debug")), LevelFilter::Debug);
        assert_eq!(parse_level_filter(Some("TRACE")), LevelFilter::Trace);
    } else {
        assert_eq!(parse_level_filter(Some("debug")), LevelFilter::Info);
        assert_eq!(parse_level_filter(Some("TRACE")), LevelFilter::Info);
    }
    // Explicit gating seam works in both debug and release test builds.
    assert_eq!(clamp_level_filter(LevelFilter::Debug, false), LevelFilter::Info);
    assert_eq!(clamp_level_filter(LevelFilter::Trace, false), LevelFilter::Info);
    assert_eq!(clamp_level_filter(LevelFilter::Warn, false), LevelFilter::Warn);
    assert_eq!(clamp_level_filter(LevelFilter::Debug, true), LevelFilter::Debug);
    assert_eq!(clamp_level_filter(LevelFilter::Trace, true), LevelFilter::Trace);
}

#[test]
fn redacts_bearer_tokens_headers_and_api_keys() {
    let samples = [
        (
            "Authorization: Bearer sk-proj-abc1234567890",
            "abc1234567890",
        ),
        ("authorization: Basic dXNlcjpwYXNz", "dXNlcjpwYXNz"),
        ("x-api-key: sk-ant-api03-supersecret", "supersecret"),
        (
            "request failed with sk-proj-abcdef1234567890",
            "abcdef1234567890",
        ),
        (
            "anthropic key sk-ant-api03-abcdef1234567890",
            "abcdef1234567890",
        ),
        (
            "token ghp_abcdef1234567890abcdef1234567890",
            "abcdef1234567890",
        ),
    ];
    for (input, secret_fragment) in samples {
        let redacted = redact_sensitive(input);
        assert!(
            !redacted.contains(secret_fragment),
            "secret leaked from {input:?}: {redacted:?}"
        );
        assert!(
            redacted.contains("[REDACTED]"),
            "expected redaction marker in {redacted:?}"
        );
    }
}

#[test]
fn redacts_url_credentials_and_sensitive_query_params() {
    let url = "https://user:password@api.example.com/v1/responses?api_key=sk-query-secret&model=gpt%2D5&token=abc123";
    let redacted = redact_sensitive(url);
    assert!(!redacted.contains("password"));
    assert!(!redacted.contains("sk-query-secret"));
    assert!(!redacted.contains("abc123"));
    assert!(redacted.contains("[REDACTED]"));
    assert!(redacted.contains("api.example.com/v1/responses"));
    assert!(
        redacted.contains("model=gpt%2D5"),
        "non-sensitive params stay visible: {redacted}"
    );
}

#[test]
fn structured_log_event_drops_content_and_secret_fields() {
    let fields = [
        ("paper_id", "0193b1a0-0000-7000-8000-000000000001"),
        ("provider_id", "openai"),
        ("job_id", "job-1"),
        ("error_kind", "rate_limited"),
        ("api_key", "sk-proj-verysecret123456"),
        ("prompt", "Explain this paper in detail"),
        ("paper_text", "full paper body"),
        ("note_content", "my private note"),
        ("body", "user note text"),
        ("authorization", "Bearer abc123"),
    ];
    let line = format_log_event("provider_request_failed", &fields);
    assert!(line.contains("event=provider_request_failed"));
    assert!(line.contains("paper_id=0193b1a0-0000-7000-8000-000000000001"));
    assert!(line.contains("provider_id=openai"));
    assert!(line.contains("job_id=job-1"));
    assert!(line.contains("error_kind=rate_limited"));
    for leaked in [
        "verysecret123456",
        "Explain this paper in detail",
        "full paper body",
        "my private note",
        "user note text",
        "Bearer abc123",
    ] {
        assert!(!line.contains(leaked), "leaked {leaked:?} in {line:?}");
    }
    assert!(line.contains("api_key=[REDACTED]"));
    assert!(line.contains("prompt=[REDACTED]"));
    assert!(line.contains("paper_text=[REDACTED]"));
}

#[test]
fn structured_log_event_redacts_values_that_look_like_secrets() {
    let line = format_log_event(
        "request_failed",
        &[("url", "https://api.example.com/v1?key=SECRET123&model=x")],
    );
    assert!(!line.contains("SECRET123"));
    assert!(line.contains("https://api.example.com/v1?key=[REDACTED]&model=x"));
}
