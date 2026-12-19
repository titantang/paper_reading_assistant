# Replace the fixed-canvas bilingual overlay with Reading Flow

Bilingual and Translated Translation Modes originally projected translation cards strictly inside each source `Text Block`'s fixed PDF-space bounding box. That overlay masked the source in Bilingual mode, forced long translations into a fixed-height inner scroll box, and required a reading-order sidebar fallback; the prototype selected as Variant A actually showed stacked source-then-translation text in normal flow. We replaced the overlay with **Reading Flow（阅读流）**: a single-column, centered, variable-height reflowed HTML surface built from each PDF page's `Text Block`s in reading order. Bilingual shows full selectable source text with translation beneath it; Translated shows translation only (with muted source + status for not-yet-translated blocks). Original mode keeps the existing PDF.js canvas + text layer. Reading Flow is the layout authority from prototype A, with a shared reading font scale persisted separately from Original PDF zoom, and a persisted `Text Block` ID + offset anchor for Reading Progress. Skipped formula/figure/table/scanned blocks render as original PDF region crops or “查看原版面” placeholders that jump to Original mode at that page.

## Considered Options

- **Keep and improve the in-bbox overlay (shrink-to-fit + inner scroll + sidebar fallback)** — preserves PDF page coordinates directly, but cannot reflow variable-length translations, masks or crowds source text, and had already produced the complexity it was meant to avoid.
- **Split workspace with a separate translation/annotation feed (prototype B)** — works beside a fixed canvas, but breaks the immersive paragraph-by-paragraph reading experience and keeps duplicated source/translation surfaces.
- **Reading Flow as the production surface for Bilingual/Translated, Original unchanged** — trades direct PDF-space geometry in flow modes for readable reflow; mitigates the loss by anchoring Selection/Highlights to `Text Block` source offsets/quotes compatible with Original mode, mapping existing highlights via `page_index + quote/offset`, and keeping Original mode as the layout-faithful fallback.

## Consequences

- New Reading Flow Highlights store page-level offsets computed from the block layout (blocks joined by newline, UTF-16 offsets) and block bounding-box rects, so Rust reanchoring and Original-mode rendering remain compatible; exact Selection reuse also matches the same source quote when mode-specific offsets differ.
- Existing and newly restored highlights that cannot be located in the reflowed blocks are reported in a banner and left unmodified (not deleted or marked Orphaned).
- Reading Progress adds append-only columns `reading_font_scale`, `reading_flow_block_id`, and `reading_flow_block_offset` while preserving Original-mode `page_index`, `page_offset`, and `zoom`.
- Reading Flow current-page detection uses a stable viewport reading reference line and tracks the nearest `Text Block` by DOM geometry; the PDF document/worker is owned once by a shared imperative source used by both Original page rendering and Reading Flow region crops.
- Skipped visual blocks require PDF region crops from that shared source; unavailable crops fall back to explicit “查看原版面” placeholder cards.
