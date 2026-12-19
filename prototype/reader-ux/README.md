# Reader UX Prototype (ticket 06)

**Throwaway prototype** — not production code. It answers: *How should the MVP's reader experience look and behave end-to-end on macOS?*

## Run

```bash
python3 -m http.server 4173 --directory prototype/reader-ux
open "http://localhost:4173/?variant=A"
```

Or just open `prototype/reader-ux/index.html` directly in a browser and append `?variant=A|B|C` (or use the floating switcher / `←` `→` keys).

## Variants

- **A — Overlay Desk · 页内覆盖**（名称保留自早期探索；实际布局为源文在上、译文在下的上下堆叠流，已成为生产 **Reading Flow（阅读流）** 的布局权威，见 `docs/adr/0002-reading-flow.md`）: PDF page mock with stacked bilingual blocks, right AI drawer, top toolbar with mode toggle, sync status, font scale, translate page.
- **B — Split Workspace · 双栏工作台**: Icon rail + PDF pane (left) + reading-order translation/annotation feed (right) + AI overlay column. Clicking blocks syncs active state across panes.
- **C — Focus Column · 沉浸阅读栏**: Reflowed single-column bilingual reading sheet with margin notes and AI slide-over sheet.

## What to exercise

- `原文 | 双语 | 译文` toggle (view-only; states shown: queued, loading, error, skipped, translated).
- Overflow block: expand translation (A/B); C reflows instead.
- `翻译本页` resolves queued/loading/error blocks; `重试` retries one error block.
- Click any paragraph → selection popup: highlight colors, selection translation, ask AI, attach note.
- AI panel: streaming answer, `保存到 Obsidian` (triggers sync saving → synced), suggestions, free-text input.
- Sync pill → popover with vault/folder/note path (mock `titan` vault).
- `文库` / `← 文库` → import PDF modal with drop zone and recent list.
- `A−` / `A＋` → global translation font scale.

All state is in-memory and resets on reload.
