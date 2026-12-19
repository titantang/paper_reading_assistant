//! Secret wrapper whose debug/display/serialization forms are always redacted.
//!
//! Actual OS Keychain access will live in this platform module; this type
//! ensures secrets can never leak through logs, errors, or IPC serialization.

use serde::ser::Serializer;
use serde::Serialize;
use std::fmt;

/// Wrapper for secret material (such as an API key) that cannot be printed or
/// serialized accidentally.
#[derive(Clone, PartialEq, Eq)]
pub struct SecretString(String);

impl SecretString {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// Explicitly access the plaintext secret. Call only at the trust boundary.
    pub fn expose_secret(&self) -> &str {
        &self.0
    }

    /// Masked hint such as `…abcd`; short secrets are fully masked.
    pub fn masked_hint(&self) -> String {
        let chars: Vec<char> = self.0.chars().collect();
        if chars.is_empty() {
            return "…".to_string();
        }
        if chars.len() <= 4 {
            return "…".to_string();
        }
        let tail: String = chars[chars.len() - 4..].iter().collect();
        format!("…{tail}")
    }
}

impl fmt::Debug for SecretString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretString([REDACTED])")
    }
}

impl fmt::Display for SecretString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

impl Serialize for SecretString {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str("[REDACTED]")
    }
}
