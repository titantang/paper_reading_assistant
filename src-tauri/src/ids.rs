//! Domain identifier helpers.

use uuid::Uuid;

/// Generate a lowercase hyphenated UUIDv7 identifier.
pub fn new_uuid_v7() -> String {
    Uuid::now_v7().hyphenated().to_string()
}

/// Returns true when `value` parses as a lowercase hyphenated UUIDv7.
pub fn is_uuid_v7(value: &str) -> bool {
    if value.len() != 36 || value != value.to_lowercase() {
        return false;
    }
    Uuid::parse_str(value)
        .map(|id| id.get_version_num() == 7 && id.hyphenated().to_string() == value)
        .unwrap_or(false)
}
