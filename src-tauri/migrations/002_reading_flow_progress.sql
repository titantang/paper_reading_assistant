-- Migration 002: Reading Flow progress anchor and shared reading font scale.
-- Append-only: existing Original-mode progress columns (page_index,
-- page_offset, view_mode, zoom) remain intact and unchanged.
ALTER TABLE reading_progress ADD COLUMN reading_font_scale REAL NULL;
ALTER TABLE reading_progress ADD COLUMN reading_flow_block_id TEXT NULL;
ALTER TABLE reading_progress ADD COLUMN reading_flow_block_offset REAL NULL;
