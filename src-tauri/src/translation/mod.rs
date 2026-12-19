//! Translation target resolution and Translation Entry cache persistence.
//!
//! Translation Entries are keyed by content hash, languages, provider/model,
//! and prompt/glossary versions. Changing a Paper's target language or the
//! global default only affects subsequent requests; existing rows stay intact
//! and can be looked up per target language.

pub mod batch;
pub mod pipeline;
pub mod policy;
pub mod selection;

use crate::clock::now_utc_millis;
use crate::error::AppError;
use crate::ids::new_uuid_v7;
use crate::settings::general;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

/// Effective target language for a Paper after applying the per-Paper override
/// or falling back to the global default.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EffectiveTargetLanguage {
    pub target_language: String,
    pub follows_global: bool,
}

/// Required key fields for one cached Translation Entry. `glossary_version`
/// may be empty when no glossary is active.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranslationCacheKey {
    pub file_sha256: String,
    pub block_id: String,
    pub source_text_hash: String,
    pub source_language: String,
    pub target_language: String,
    pub provider_id: String,
    pub model_id: String,
    pub prompt_version: String,
    pub glossary_version: String,
}

impl TranslationCacheKey {
    pub fn validate(&self) -> Result<(), AppError> {
        let required = [
            ("fileSha256", &self.file_sha256),
            ("blockId", &self.block_id),
            ("sourceTextHash", &self.source_text_hash),
            ("sourceLanguage", &self.source_language),
            ("targetLanguage", &self.target_language),
            ("providerId", &self.provider_id),
            ("modelId", &self.model_id),
            ("promptVersion", &self.prompt_version),
        ];
        for (field, value) in required {
            if value.trim().is_empty() {
                return Err(
                    AppError::validation("翻译缓存键字段不能为空").with_field(field.to_string())
                );
            }
        }
        general::validate_language_tag(&self.target_language, "targetLanguage")?;
        Ok(())
    }
}

/// Persisted Translation Entry returned by cache lookups.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CachedTranslation {
    pub id: String,
    pub paper_id: String,
    pub file_sha256: String,
    pub block_id: String,
    pub page_index: i64,
    pub source_text_hash: String,
    pub source_language: String,
    pub target_language: String,
    pub provider_id: String,
    pub model_id: String,
    pub prompt_version: String,
    pub glossary_version: String,
    pub translated_text: String,
    pub created_at: String,
}

/// Resolve a non-paper-bound target language preference against global
/// settings.
pub fn resolve_target_language(
    conn: &Connection,
    paper_override: Option<&str>,
) -> Result<EffectiveTargetLanguage, AppError> {
    if let Some(override_language) = paper_override.map(str::trim).filter(|v| !v.is_empty()) {
        return Ok(EffectiveTargetLanguage {
            target_language: override_language.to_string(),
            follows_global: false,
        });
    }
    let settings = general::load(conn)?;
    Ok(EffectiveTargetLanguage {
        target_language: settings.target_language,
        follows_global: true,
    })
}

/// Resolve the effective target language for one Paper from SQLite.
pub fn resolve_target_language_for_paper(
    conn: &Connection,
    paper_id: &str,
) -> Result<EffectiveTargetLanguage, AppError> {
    let stored: Option<Option<String>> = conn
        .query_row(
            "SELECT target_language FROM papers WHERE id = ?1",
            params![paper_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| AppError::from_sqlite("failed to look up paper target language", &e))?;
    match stored {
        None => Err(AppError::not_found("找不到论文").with_field("paperId")),
        Some(override_language) => resolve_target_language(conn, override_language.as_deref()),
    }
}

/// Look up a cached Translation Entry by its complete key (including target
/// language) without touching other language variants.
pub fn lookup_translation(
    conn: &Connection,
    key: &TranslationCacheKey,
) -> Result<Option<CachedTranslation>, AppError> {
    key.validate()?;
    conn.query_row(
        "SELECT id, paper_id, file_sha256, block_id, page_index, source_text_hash,
                source_language, target_language, provider_id, model_id,
                prompt_version, glossary_version, translated_text, created_at
         FROM translation_entries
         WHERE file_sha256 = ?1 AND block_id = ?2 AND source_text_hash = ?3
           AND source_language = ?4 AND target_language = ?5
           AND provider_id = ?6 AND model_id = ?7 AND prompt_version = ?8
           AND glossary_version = ?9
         LIMIT 1",
        params![
            key.file_sha256,
            key.block_id,
            key.source_text_hash,
            key.source_language,
            key.target_language,
            key.provider_id,
            key.model_id,
            key.prompt_version,
            key.glossary_version,
        ],
        |row| {
            Ok(CachedTranslation {
                id: row.get(0)?,
                paper_id: row.get(1)?,
                file_sha256: row.get(2)?,
                block_id: row.get(3)?,
                page_index: row.get(4)?,
                source_text_hash: row.get(5)?,
                source_language: row.get(6)?,
                target_language: row.get(7)?,
                provider_id: row.get(8)?,
                model_id: row.get(9)?,
                prompt_version: row.get(10)?,
                glossary_version: row.get(11)?,
                translated_text: row.get(12)?,
                created_at: row.get(13)?,
            })
        },
    )
    .optional()
    .map_err(|e| AppError::from_sqlite("failed to look up translation cache", &e))
}

/// Store a successful Translation Entry. An identical key updates the cached
/// text in place; different target languages keep separate rows.
pub fn store_translation(
    conn: &Connection,
    paper_id: &str,
    page_index: i64,
    key: &TranslationCacheKey,
    translated_text: &str,
) -> Result<CachedTranslation, AppError> {
    key.validate()?;
    if translated_text.is_empty() {
        return Err(AppError::validation("不能缓存空译文").with_field("translatedText"));
    }
    if page_index < 0 {
        return Err(AppError::validation("页码不能为负数").with_field("pageIndex"));
    }
    let id = new_uuid_v7();
    let now = now_utc_millis();
    conn.execute(
        "INSERT INTO translation_entries
           (id, paper_id, file_sha256, block_id, page_index, source_text_hash,
            source_language, target_language, provider_id, model_id,
            prompt_version, glossary_version, translated_text, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)
         ON CONFLICT(file_sha256, block_id, source_text_hash, source_language, target_language,
                     provider_id, model_id, prompt_version, glossary_version)
         DO UPDATE SET translated_text = excluded.translated_text, created_at = excluded.created_at",
        params![
            id,
            paper_id,
            key.file_sha256,
            key.block_id,
            page_index,
            key.source_text_hash,
            key.source_language,
            key.target_language,
            key.provider_id,
            key.model_id,
            key.prompt_version,
            key.glossary_version,
            translated_text,
            now,
        ],
    )
    .map_err(|e| AppError::from_sqlite("failed to store translation cache entry", &e))?;
    lookup_translation(conn, key)?
        .ok_or_else(|| AppError::internal("translation cache entry was not stored"))
}
