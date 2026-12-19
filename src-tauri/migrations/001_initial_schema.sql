-- Migration 001: initial schema (MVP spec §5.2).
-- Append-only: never edit this file after release; add a new numbered migration instead.
-- user_version is managed exclusively by rusqlite_migration.

CREATE TABLE papers (
  id TEXT PRIMARY KEY,
  title TEXT NOT NULL,
  authors_json TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(authors_json)),
  year INTEGER NULL,
  venue TEXT NULL,
  doi TEXT NULL,
  arxiv TEXT NULL,
  target_language TEXT NULL,            -- NULL = follow global default
  tags_json TEXT NOT NULL DEFAULT '[]' CHECK (json_valid(tags_json)),
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);

CREATE TABLE paper_files (
  id TEXT PRIMARY KEY,
  paper_id TEXT NOT NULL UNIQUE REFERENCES papers(id) ON DELETE CASCADE,
  sha256 TEXT NOT NULL UNIQUE,
  relative_path TEXT NOT NULL,          -- library/pdfs/<paper-id>.pdf
  original_filename TEXT NOT NULL,
  byte_size INTEGER NOT NULL,
  page_count INTEGER NULL,              -- filled after first extraction
  imported_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);

CREATE TABLE reading_progress (
  paper_id TEXT PRIMARY KEY REFERENCES papers(id) ON DELETE CASCADE,
  page_index INTEGER NOT NULL DEFAULT 0,
  page_offset REAL NOT NULL DEFAULT 0,  -- normalized 0..1 within page
  view_mode TEXT NOT NULL DEFAULT 'bilingual' CHECK (view_mode IN ('original','bilingual','translated')),
  zoom REAL NULL,
  last_opened_at TEXT NULL,
  updated_at TEXT NOT NULL
);

CREATE TABLE highlights (
  id TEXT PRIMARY KEY,
  paper_id TEXT NOT NULL REFERENCES papers(id) ON DELETE CASCADE,
  page_index INTEGER NOT NULL,           -- 0-based
  text_start INTEGER NOT NULL,           -- page-level offsets
  text_end INTEGER NOT NULL,
  quote_exact TEXT NOT NULL,
  quote_prefix TEXT NULL,
  quote_suffix TEXT NULL,
  rects_json TEXT NOT NULL CHECK (json_valid(rects_json)), -- normalized PDF-space [x0,y0,x1,y1], origin bottom-left, unrotated
  color_key TEXT NOT NULL CHECK (color_key IN ('yellow','green','blue','pink','purple')),
  translation_snapshot TEXT NULL,        -- captured from successful Translation Entry; unaffected by cache clear
  anchor_status TEXT NOT NULL DEFAULT 'valid' CHECK (anchor_status IN ('valid','orphaned')),
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);

CREATE TABLE highlight_notes (
  highlight_id TEXT PRIMARY KEY REFERENCES highlights(id) ON DELETE CASCADE,
  body_markdown TEXT NOT NULL,           -- non-empty; row deleted when note becomes empty
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL
);

CREATE TABLE ai_threads (
  id TEXT PRIMARY KEY,
  paper_id TEXT NOT NULL REFERENCES papers(id) ON DELETE CASCADE,
  anchor_kind TEXT NOT NULL CHECK (anchor_kind IN ('highlight','selection','text_block','page','paper')),
  highlight_id TEXT NULL REFERENCES highlights(id) ON DELETE CASCADE,
  page_index INTEGER NULL,
  anchor_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(anchor_json)), -- snapshot for non-highlight anchors
  provider_id TEXT NULL,
  model_id TEXT NULL,                    -- current thread model for next turn
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  CHECK ((anchor_kind = 'highlight') = (highlight_id IS NOT NULL))
);

CREATE TABLE ai_messages (
  id TEXT PRIMARY KEY,
  thread_id TEXT NOT NULL REFERENCES ai_threads(id) ON DELETE CASCADE,
  sequence_no INTEGER NOT NULL,
  role TEXT NOT NULL CHECK (role IN ('user','assistant')),
  content_markdown TEXT NOT NULL DEFAULT '',
  status TEXT NOT NULL CHECK (status IN ('complete','incomplete','superseded','failed')),
  in_reply_to_id TEXT NULL REFERENCES ai_messages(id) ON DELETE CASCADE,
  provider_id TEXT NULL,
  model_id TEXT NULL,
  prompt_version TEXT NULL,
  context_json TEXT NULL CHECK (context_json IS NULL OR json_valid(context_json)), -- metadata-only; never full text/secrets
  token_usage_json TEXT NULL CHECK (token_usage_json IS NULL OR json_valid(token_usage_json)),
  error_json TEXT NULL CHECK (error_json IS NULL OR json_valid(error_json)), -- classified error/retryAfterSec
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  UNIQUE (thread_id, sequence_no)
);

CREATE TABLE ai_excerpts (
  id TEXT PRIMARY KEY,
  paper_id TEXT NOT NULL REFERENCES papers(id) ON DELETE CASCADE,
  highlight_id TEXT NULL REFERENCES highlights(id) ON DELETE CASCADE,
  anchor_kind TEXT NOT NULL CHECK (anchor_kind IN ('highlight','selection','text_block','page','paper')),
  page_index INTEGER NULL,
  anchor_json TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(anchor_json)), -- quote/block/offsets/rects snapshot
  question_markdown TEXT NOT NULL,
  answer_markdown TEXT NOT NULL,
  provider_id TEXT NOT NULL,
  model_id TEXT NOT NULL,
  prompt_version TEXT NOT NULL,
  source_thread_id TEXT NULL,
  source_message_id TEXT NULL REFERENCES ai_messages(id) ON DELETE SET NULL,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  CHECK ((anchor_kind = 'highlight') = (highlight_id IS NOT NULL))
);

CREATE TABLE translation_entries (
  id TEXT PRIMARY KEY,
  paper_id TEXT NOT NULL REFERENCES papers(id) ON DELETE CASCADE,
  file_sha256 TEXT NOT NULL,
  block_id TEXT NOT NULL,
  page_index INTEGER NOT NULL,
  source_text_hash TEXT NOT NULL,
  source_language TEXT NOT NULL,
  target_language TEXT NOT NULL,
  provider_id TEXT NOT NULL,
  model_id TEXT NOT NULL,
  prompt_version TEXT NOT NULL,
  glossary_version TEXT NOT NULL DEFAULT '',
  translated_text TEXT NOT NULL,
  created_at TEXT NOT NULL,
  UNIQUE (file_sha256, block_id, source_text_hash, source_language, target_language,
          provider_id, model_id, prompt_version, glossary_version)
);

CREATE TABLE paper_notes (
  paper_id TEXT PRIMARY KEY REFERENCES papers(id) ON DELETE CASCADE,
  vault_root TEXT NOT NULL,
  note_relative_path TEXT NOT NULL,
  note_created_at TEXT NOT NULL,
  last_written_hash TEXT NULL,
  last_synced_at TEXT NULL,
  sync_status TEXT NOT NULL DEFAULT 'pending'
    CHECK (sync_status IN ('pending','synced','error','conflict','paused_deleted')),
  last_error TEXT NULL
);

CREATE TABLE settings (
  key TEXT PRIMARY KEY,
  value_json TEXT NOT NULL CHECK (json_valid(value_json)),
  updated_at TEXT NOT NULL
);

-- Saved AI Excerpts are idempotent per source message while allowing unlinked excerpts.
CREATE UNIQUE INDEX idx_ai_excerpts_source_message_unique
  ON ai_excerpts(source_message_id)
  WHERE source_message_id IS NOT NULL;

CREATE INDEX idx_reading_progress_last_opened_at
  ON reading_progress(last_opened_at);

CREATE INDEX idx_highlights_paper_page
  ON highlights(paper_id, page_index);

CREATE UNIQUE INDEX idx_highlights_unique_selection
  ON highlights(paper_id, page_index, text_start, text_end);

CREATE INDEX idx_ai_threads_paper_updated
  ON ai_threads(paper_id, updated_at);

CREATE INDEX idx_ai_excerpts_paper_page
  ON ai_excerpts(paper_id, page_index);
