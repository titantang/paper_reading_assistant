use paper_reading_assistant_lib::error::{AppError, ErrorKind};
use serde_json::Value;

#[test]
fn closed_error_kind_set_matches_spec() {
    let expected = [
        "validation",
        "not_found",
        "conflict",
        "permission",
        "io",
        "database",
        "network",
        "offline",
        "auth",
        "rate_limited",
        "quota",
        "provider_request",
        "content_refused",
        "context_overflow",
        "cancelled",
        "migration",
        "backup_invalid",
        "vault_invalid",
        "internal",
    ];
    assert_eq!(ErrorKind::ALL.len(), expected.len());
    for (kind, expected_name) in ErrorKind::ALL.iter().zip(expected) {
        assert_eq!(kind.as_str(), expected_name);
        assert_eq!(
            serde_json::to_value(kind).unwrap(),
            Value::String(expected_name.into())
        );
    }
}

#[test]
fn app_error_serializes_as_camel_case_tagged_envelope() {
    let err = AppError::rate_limited("slow down")
        .with_retryable(true)
        .with_retry_after_sec(42)
        .with_provider("openai")
        .with_field("model")
        .with_action("wait");

    let value = serde_json::to_value(&err).unwrap();
    assert_eq!(
        value,
        serde_json::json!({
            "kind": "rate_limited",
            "message": "slow down",
            "retryable": true,
            "retryAfterSec": 42,
            "provider": "openai",
            "field": "model",
            "action": "wait"
        })
    );
}

#[test]
fn app_error_omits_unset_optional_fields() {
    let err = AppError::validation("title is required");
    let value = serde_json::to_value(&err).unwrap();
    assert_eq!(
        value,
        serde_json::json!({
            "kind": "validation",
            "message": "title is required"
        })
    );
    assert!(!value.as_object().unwrap().contains_key("retryable"));
    assert!(!value.as_object().unwrap().contains_key("field"));
}

#[test]
fn error_kinds_are_closed_against_unknown_values() {
    assert!(serde_json::from_str::<ErrorKind>("\"made_up\"").is_err());
    for kind in ErrorKind::ALL {
        let serialized = serde_json::to_string(&kind).unwrap();
        let round_trip: ErrorKind = serde_json::from_str(&serialized).unwrap();
        assert_eq!(round_trip, kind);
    }
}

#[test]
fn io_errors_map_permission_and_retryability() {
    let denied = std::io::Error::new(std::io::ErrorKind::PermissionDenied, "denied");
    let mapped = AppError::from_io("write snapshot", &denied);
    assert_eq!(mapped.kind, ErrorKind::Permission);
    assert_eq!(mapped.retryable, Some(false));

    let interrupted = std::io::Error::new(std::io::ErrorKind::Interrupted, "interrupted");
    let mapped = AppError::from_io("write snapshot", &interrupted);
    assert_eq!(mapped.kind, ErrorKind::Io);
    assert_eq!(mapped.retryable, Some(true));

    let full = std::io::Error::other("No space left on device");
    let mapped = AppError::from_io("write snapshot", &full);
    assert_eq!(mapped.kind, ErrorKind::Io);
    assert_eq!(mapped.retryable, Some(false));
}

#[test]
fn error_display_is_message_only() {
    let err = AppError::database("disk image malformed");
    assert_eq!(err.to_string(), "disk image malformed");
}
