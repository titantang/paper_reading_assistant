//! Secret storage adapter and redacted secret wrapper.
//!
//! API keys live only in the OS Keychain (macOS Keychain Services via the
//! `keyring` crate) with a fixed service name. [`SecretString`] ensures values
//! can never leak through logs, errors, debug output, or IPC serialization.
//! Tests and development use [`MemorySecretStore`] as an in-process seam.

use crate::error::{AppError, ErrorKind};
use serde::ser::Serializer;
use serde::Serialize;
use std::collections::HashMap;
use std::fmt;
use std::sync::Mutex;

/// Fixed Keychain service name for all provider API keys.
pub const KEYCHAIN_SERVICE: &str = "com.paperreading.assistant.providers";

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

/// OS secret store abstraction. Callers only ever pass the Keychain account
/// reference (derived from the Provider id); the plaintext secret is written
/// once and never returned to the webview.
pub trait SecretStore: Send + Sync {
    fn set_secret(&self, account: &str, secret: &SecretString) -> Result<(), AppError>;
    fn get_secret(&self, account: &str) -> Result<Option<SecretString>, AppError>;
    fn delete_secret(&self, account: &str) -> Result<(), AppError>;
}

/// Keychain account name for a Provider id.
pub fn provider_account(provider_id: &str) -> String {
    format!("provider:{provider_id}")
}

/// macOS Keychain-backed secret store with a fixed service name.
pub struct KeychainSecretStore {
    service: String,
}

impl KeychainSecretStore {
    pub fn new(service: impl Into<String>) -> Self {
        Self {
            service: service.into(),
        }
    }

    pub fn with_default_service() -> Self {
        Self::new(KEYCHAIN_SERVICE)
    }
}

impl Default for KeychainSecretStore {
    fn default() -> Self {
        Self::with_default_service()
    }
}

fn keyring_error(context: &str, err: keyring::Error) -> AppError {
    match err {
        keyring::Error::NoEntry => AppError::not_found("未找到对应的 Keychain 密钥"),
        keyring::Error::NoStorageAccess(_) | keyring::Error::PlatformFailure(_) => AppError::new(
            ErrorKind::Permission,
            format!("{context}：无法访问 macOS Keychain，请检查访问权限"),
        )
        .with_retryable(false)
        .with_action("check Keychain access"),
        _ => AppError::internal(format!("{context}：Keychain 操作失败")),
    }
}

impl SecretStore for KeychainSecretStore {
    fn set_secret(&self, account: &str, secret: &SecretString) -> Result<(), AppError> {
        let entry = keyring::Entry::new(&self.service, account)
            .map_err(|e| keyring_error("创建 Keychain 条目失败", e))?;
        entry
            .set_password(secret.expose_secret())
            .map_err(|e| keyring_error("写入 Keychain 失败", e))
    }

    fn get_secret(&self, account: &str) -> Result<Option<SecretString>, AppError> {
        let entry = keyring::Entry::new(&self.service, account)
            .map_err(|e| keyring_error("创建 Keychain 条目失败", e))?;
        match entry.get_password() {
            Ok(value) => Ok(Some(SecretString::new(value))),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(err) => Err(keyring_error("读取 Keychain 失败", err)),
        }
    }

    fn delete_secret(&self, account: &str) -> Result<(), AppError> {
        let entry = keyring::Entry::new(&self.service, account)
            .map_err(|e| keyring_error("创建 Keychain 条目失败", e))?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(err) => Err(keyring_error("删除 Keychain 密钥失败", err)),
        }
    }
}

/// In-process secret store used by tests and non-Keychain test seams.
#[derive(Default)]
pub struct MemorySecretStore {
    entries: Mutex<HashMap<String, SecretString>>,
}

impl MemorySecretStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.lock().len()
    }

    pub fn is_empty(&self) -> bool {
        self.lock().is_empty()
    }

    pub fn contains(&self, account: &str) -> bool {
        self.lock().contains_key(account)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, SecretString>> {
        self.entries
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl SecretStore for MemorySecretStore {
    fn set_secret(&self, account: &str, secret: &SecretString) -> Result<(), AppError> {
        self.lock().insert(account.to_string(), secret.clone());
        Ok(())
    }

    fn get_secret(&self, account: &str) -> Result<Option<SecretString>, AppError> {
        Ok(self.lock().get(account).cloned())
    }

    fn delete_secret(&self, account: &str) -> Result<(), AppError> {
        self.lock().remove(account);
        Ok(())
    }
}
