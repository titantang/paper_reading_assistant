# 05 — Prior-art UX for immersive translation, highlighting & Obsidian notes

Research findings for ticket 05. Accessed 2026-12-19. All findings are summarized patterns; no proprietary assets, code, templates, or screenshots were copied. Sources are listed at the end with titles, URLs, and access date; inline `[N]` numbers refer to that list.

**Method.** Product documentation, official help centers, first-party source repositories, and an AAAI-24 paper by the SciSpace team were used as primary sources. Two vendor pages (ReadPaper docs/features and the AAAI proceedings PDF) are JavaScript-rendered or bot-protected, so their content was taken from the search-index text of those same URLs; community forum/plugin examples are explicitly labeled as community practice.

---

## 1. In-place bilingual PDF translation

### 1.1 Immersive Translate (browser/document translator)

**Presentation and modes**
- Default presentation is bilingual (original + translation together); users can switch between bilingual comparison and translation-only with a button next to the translate button in the panel or via "Switch to Translation Only Mode". `Alt+A` translates and toggles back to the original. [1][4]
- Mouse-hover translation is off by default; once enabled, holding `Shift` while hovering a paragraph shows the bilingual translation. [1]
- For PDFs: online PDFs are translated from the extension panel; local PDFs go through **More → Translate Local PDF File** (upload). The free PDF translator overlays translated text boxes onto the original PDF page. [1][3]
- PDF Pro adds scanned-PDF/OCR support, formula recognition, paragraph-by-paragraph bilingual comparison, and automatically reflows multi-column content into a single column. [3][6]
- BabelDOC (newer layout-preserving mode) advertises layout analysis, formula recognition, and style/font/color mapping as a separate, quota-limited upload workflow. [6]

**Operation and correction controls**
- Every translated text box is editable; "Show original text" reveals the recognized source text inside the box so the user can correct OCR/segmentation and re-translate. Boxes can be moved, resized, or deleted. [2]
- Overflow: by default a translated text box has the same height/width as the source paragraph, and overflow is viewed by **inner scrolling**; the user can drag the lower-right corner to enlarge the box. [2]
- Style settings compensate for layout failures: **Overlap Limit** caps translation height to the source paragraph height so adjacent paragraphs don't collide; **Tightly Spaced** removes line spacing; paragraph indentation, a line-spacing threshold for re-detecting paragraphs, horizontal-offset slider, and font-scale slider are exposed. [2]
- Manual correction of bad segmentation: show recognized source text, edit/copy/line-break it against the original, then re-translate the page. [2]

**Loading, error and performance states**
- Per-paragraph status is visible in the PDF: a `🔄❓` marker at the end of a paragraph means recognition happened but translation did not; clicking under `❓` shows the error message. [2]
- In the extension UI, an exclamation mark indicates a translation-service error and hovering reveals the message; common causes documented are 429 rate limits (many segments sent at once), quota limits, and network errors, with the activity indicator sometimes spinning indefinitely. [5]
- Performance guidance: browser-based PDF translation is recommended for documents under ~300 pages, and splitting files to fewer than 100 pages speeds translation up. Duplicate/overlapping translations are acknowledged as an ongoing accuracy issue. [2][5]

**Pitfalls**
- Free PDF translation uses plain-text recognition and cannot correctly handle formulas, tables, and similar special content; those need PDF Pro or are left broken. [2][3]
- The overlay approach trades fidelity for immediacy: it needs several style workarounds and manual box edits, and white-background patches cover canvas-drawn original text. [2]
- Saving a bilingual PDF is WYSIWYG only as images because of technical limits; a 300-page export takes ~5–6 minutes. [2]
- Local PDFs are uploaded to a web viewer in the free flow rather than processed purely locally. [3]

### 1.2 Zotero PDF Translate plugin ("Translate for Zotero")

**Selection translation UX**
- Selecting text shows the translation in a pop-up near the selection **and** in the right-hand item pane; the pop-up can be disabled to show results only in the pane, and its size can be remembered or auto-sized. [7]
- "Automatically Translate Selection" defaults to on; turning it off switches to explicit translation via a **Translate** button in the pop-up or pane. [7]
- Multiple selections can be concatenated into one request by holding `Ctrl/⌘` (or checking Concat Mode); single words route to a dictionary engine by default; `Ctrl+T` translates a selection (and, in the library view, toggles title translations—one shortcut does two different jobs depending on context). [7]
- A standalone window can show and compare translations from multiple services; raw/result panes are resizable by dragging the separator and reset by double-clicking it; raw/result order can be reversed; font size and line height are configurable. [7]
- Quality-of-life controls for LLM providers: strip empty lines and "thinking" labels from results, regex cleanup, automatic item-language detection, and disable automatic translation for specified languages (default `zh,zh-CN,中文`). [7]
- Sentence-by-sentence translation exists but is explicitly limited to `en2zh` and `en2en`. [7]

**Highlight/annotation integration**
- Translating a highlight/underline appends the translation to the annotation comment; automatic annotation translation defaults to off in the current release. The user can edit and retranslate annotation text in the pane and click **Update Annotation**. [7]
- A configurable delimiter wraps the translation inside the comment so re-translating is safe; setting the delimiter to empty makes re-translation overwrite the whole comment/body. [7]

**Adding translation to notes**
- "Add Translation to Note" adds the selected text **with** its translation to an active note editor; the menu item is hidden when no note editor is open, and an option can replace the raw text with the translation. [7]
- The plugin's README disclaimer states the code is AGPL—patterns only; do not reuse code given the map's permissive-license posture. [7]

---

## 2. Highlight-to-Obsidian note pipelines

### 2.1 Capture and note-building in the source reader

- Zotero's PDF reader has two highlight modes: default **unlocked** mode (select text → pop-up palette → click a color) and **locked** mode (choose tool + color, then every selection is highlighted automatically in that color). [8]
- Zotero ships 8 named annotation colors with fixed hex values (`yellow #ffd400`, `red #ff6666`, `green #5fb236`, `blue #2ea8e5`, `purple #a28ae5`, `magenta #e56eee`, `orange #f19837`, `gray #aaaaaa`). Note templates can branch on `color` (the docs' example turns red highlights into headings, blue into blockquotes, and others into simple paragraphs). [9]
- Annotations added to notes automatically include a **link back to the PDF page** and a citation; "Show on Page" jumps back to the source page in the built-in reader or most external readers. [8]
- Annotations are stored in the Zotero database, not inside the PDF; they are invisible to external PDF readers unless exported, and external edits that change pages can misalign annotations. [8]
- Native Zotero note templates are HTML snippets with variables `highlight`, `citation`, `comment`, `color`, `tags` and `{{if}}` conditionals; the default is `<p>{{highlight}} {{citation}} {{comment}}</p>`. [9]

### 2.2 Zotero Integration (Obsidian plugin)

- Requires the Better BibTeX Zotero plugin; imports citations, bibliographies, notes, and PDF annotations into Obsidian. [15]
- Templates are Nunjucks, which the docs call robust but with "a learning curve"; a **Data Explorer** command exposes available data; a single template file replaces the old header/annotation/footer files. [16]
- Annotation data accessible in templates includes `annotatedText`, `comment`, `color`, `colorCategory`, `page`, `date`, tags, etc.; community examples map annotation colors to colored callouts/headings and grouped sections. [16][32]
- **Re-import semantics:** each import from the same Zotero item overwrites the existing Markdown file. Content is protected only inside `{% persist "id" %}...{% endpersist %}` blocks, rendered as `%% begin id %%` / `%% end id %%`; `isFirstImport` handles first-run content. [16]
- Common incremental pattern: `annotations | filterby("date", "dateafter", lastImportDate)` inside a persist block, which lets users add block IDs, edit annotation comments, and attach notes without losing them on later imports. [16]
- Export settings include templated output path, templated image output path/base name, and a Zotero bibliography style that must be installed in Zotero. [18][19]
- Page links in community Zotero→Obsidian templates typically point back into Zotero via `desktopURI`/`zotero://open-pdf/library/items/<key>?page=<N>&annotation=<id>` rather than into a vault PDF; these open the Zotero app, not an Obsidian file. [31]
- **Documented pitfalls:** import failures from missing bibliography styles, template typos, or missing annotations (tracked as plugin/BibTeX bugs); using "Insert notes into current document" loses annotation color, images, and blocks; exporting annotations into a Zotero note first loses images, location links, and color. [18]

### 2.3 Citations / Citations Revived plugins (bibliographic metadata only)

- Citations reads a BibTeX/CSL-JSON export (typically Better BibTeX "Keep updated") and provides: open/create a literature note per reference, insert a literature-note link, insert note content, and insert a Pandoc-style citation. [20][21]
- Handlebars template variables include `citekey`, `title`, `authorString`, `year`, `abstract`, `DOI`, `URL`, `containerTitle`, `page`, `zoteroSelectURI`, etc.; the docs' example uses title `@{{citekey}}` and a content template with YAML frontmatter (`title`, `authors`, `year`) followed by the abstract. [20]
- It does **not** import highlights/annotations; it is the metadata/frontmatter layer of the workflow. [20]
- **Maintenance pitfall:** the original Citations plugin has been unmaintained since 2021 and broke against current Obsidian versions because it relied on removed CodeMirror 5 internals; the maintained fork moved to the official Editor API, a worker-based BibLaTeX parser, debounced file watching/reload, and no default hotkeys. [21]

### 2.4 Better Notes (Zotero plugin with two-way Markdown sync)

- Features include note templates, bi-directional note links, Quick Note (annotation → note in one click), auto-insert of new annotations (disabled by default), export to Markdown/Docx/PDF/FreeMind, and two-way auto-sync with an external Markdown file via "Set Auto-Sync". [22]
- Sync is not instant: it runs after the editor is closed and after the configured auto-sync period. [22]
- GPT integration via the Zotero-GPT plugin can wake a chat pane in the note editor and insert/modify content in the note. [22]
- **Round-trip fidelity pitfalls (documented in detail):** Zotero stores notes as HTML; export to Markdown goes through a spec-compliant converter (`remark`), which escapes Obsidian-only syntax typed as plain text into Markdown (e.g. `[[Page]]` → `\[\[Page]]`, callout markers `> [!note]` → `> \[!note]`). Own highlights export as `<span style="background-color:…">` rather than `==text==`; embeds `![[image.png]]` become standard images on import and cannot round-trip back; task-list checkboxes collapse to plain bullets; the `[ExportMDFileContent]` template hook runs only on export (no import-side template). [23]
- Takeaway: writing through an HTML/rich-text intermediate model causes escaping and lossy round-trips with Obsidian Markdown. [23]

### 2.5 Obsidian's note, metadata, callout and PDF-link conventions

**Properties (YAML frontmatter)**
- Properties are YAML at the top of the file between `---` fences; supported types are Text, List, Number, Checkbox, Date (`YYYY-MM-DD`), Date & time (`YYYY-MM-DDTHH:MM:SS`), and Tags. [13]
- Once a property name gets a type, **all notes with that property name use the same type across the vault**. [13]
- Default properties: `tags`, `aliases`, `cssclasses`; singular `tag`/`alias`/`cssclass` are deprecated. [13]
- Limitations: no nested-properties UI (source mode only), no Markdown rendering in text properties, and properties are meant for small, atomic, human- and machine-readable values. [13]
- Internal links inside properties must be wrapped in quotes (`link: "[[Episode IV]]"`). [13]

**Internal links**
- Wikilinks: `[[Note]]`, alias with `|`, heading anchor with `#`, block anchor with `#^id`; link to files other than Markdown must include the extension. [11]
- Block IDs may only contain letters, digits, and dashes; block references are Obsidian-specific and do not work in standard Markdown tools. [11]
- Characters that may break a link string: `# | ^ : %% [[ ]]`. [11]
- Markdown-style internal links must URL-encode the destination; Wikilinks are the default and can be disabled for interoperability. [11]

**PDF viewing, quoting, and linking**
- Obsidian's built-in PDF viewer **does not support adding annotations or highlights**; users are told to mark up PDFs in another app. [10]
- "Copy as quote" in the PDF viewer copies the quoted text followed by a selection link, e.g. `[[Gemmy.pdf#page=1&selection=32,0,32,14|Gemmy, page 1]]`. "Copy link to selection" copies only that link. [10]
- Page links are copied by right-clicking a thumbnail ("Copy link to page N"); section links come from the table of contents. [10]
- Quote/link-to-selection from PDF is desktop-only; mobile cannot search PDFs, copy quotes, or copy selection links. [10]
- Embedding: `![[Document.pdf]]`, a specific page via `![[Document.pdf#page=3]]`, height via `#height=400`, and combined options with `&` (`#page=3&height=400`). [12]

**Callouts**
- Callout syntax is a blockquote starting with `[!type]`; built-in types include `note`, `abstract`/`summary`, `info`, `todo`, `tip`, `success`, `question`, `warning`, `failure`, `danger`, `bug`, `example`, `quote`/`cite`. [14]
- Callouts can have custom titles, be foldable (`+`/`-`), and be nested. Unsupported callout types fall back to the `note` style unless customized via CSS. [14]

---

## 3. AI explanation panels and answer saving

### 3.1 SciSpace Copilot / Chat with PDF

- On selecting text in a paper, SciSpace Copilot offers **Explain text, Summarize, Related papers, and Highlight**; a snip tool lets users select an area for equations/tables/figures, and highlights can be colored with accompanying notes. [26]
- Question answering returns answers with **citations to locations in the paper** so users can jump to the source; follow-up questions are supported; useful answers can be stored as **Notes**. The system parses PDFs (Grobid/PyMuPDF/Science-Parse) and uses vector search to retrieve relevant text. [26]
- The browser extension flow: open a PDF, enable AI reading, highlight text to get summaries/explanations, or use **Chat with PDF**; saved PDFs/summaries go to the SciSpace Library and Notebook, and saved highlights/citations are available across devices. [24]
- **Answer saving:** a **Save to Notebook** button appears on Chat with PDF responses (also Literature Review and Find Topics); saved notes live in "My Notebook" where they can be viewed, edited, and organized, and the notebook can be exported as a document. [25]
- UX pattern: selection-first actions with preset intents (explain/summarize), follow-up conversation, explicit per-answer save, and a separate saved-notes destination. [24][25][26]

### 3.2 Explainpaper

- Highlight-first interaction: upload a paper, select/highlight confusing text, and receive a plain-language AI explanation; follow-up questions are supported. [27]
- **Free plan:** unlimited highlight explanations, follow-up questions, and Zotero library import, using basic AI models. [28]
- **Pro plan ($16/mo):** click graphs/figures/equations to explain them, advanced models, automatic paper outlines with clickable page references, **saving highlights and explanations**, and asking questions about the whole paper. [28]
- Pattern/pitfall: the core interaction is selection → explanation, but persistence of explanations is a paid capability; saved outputs are vendor-hosted rather than written into the user's own notes. [27][28] A secondary review also notes explanations can seem convincing before they are checked against the paper, so source anchors matter. [33]

### 3.3 ReadPaper (documented peer)

- Official docs describe an AI reader with AI-assisted reading, **word-selection translation**, **full-text translation**, intelligent chart/citation analysis, highlighted notes, dark mode, and Markdown support; available on iPad as well as desktop/web. [29]
- Its features page advertises side-by-side full-text translation (Chinese–English), OCR translation, LLM translation, instant word-selection translation, AI summaries, an "AI ten questions" guided Q&A for skimming, chart extraction, and cross-device sync. [30]
- Pattern: selection translation and full-text bilingual reading coexist as separate modes; AI explanation is offered both as freeform Q&A and as preset questions for triage. [29][30]

### 3.4 Cross-cutting AI-saving patterns from note tools

- Zotero PDF Translate lets a translation be added to a highlight's comment or to an active note, always with the user invoking the action; it does not auto-dump translations into notes. [7]
- Better Notes + Zotero-GPT inserts LLM content into the note editor under user control (via a chat pane), and notes are the single place the user curates. [22]
- SciSpace and Explainpaper both make "save" an explicit per-answer action rather than saving the whole chat transcript. [25][28]

---

## 4. Cross-cutting pitfalls to avoid

1. **In-place overlay translation is approximate.** Paragraph/column detection fails on some layouts; formulas/tables break in text-only approaches; adjacent translations can overlap or duplicate. Budget for per-block status, error disclosure, overflow fallbacks, and graceful skipping. [2][3][5]
2. **Long-document translation is slow and rate-limited.** Whole-document translation risks 429s and long waits; split/prefetch per page or visible region, show progress, and allow retry/cancel. [5]
3. **Do not destructively overwrite user notes or source text.** Whole-file re-import in Zotero Integration overwrites unless `persist` blocks are used; Zotero PDF Translate's comment rewriting is only safe with a delimiter. Prefer separate storage for source vs. derived text and explicit managed regions in Obsidian notes. [7][16]
4. **Avoid HTML round-trips for Obsidian Markdown.** Escaped wikilinks/callouts, lost task lists, and non-round-tripping embeds are documented in Better Notes. Write Obsidian-flavored Markdown directly and escape user text. [23]
5. **PDF annotations outside Obsidian.** Obsidian cannot annotate PDFs; Zotero annotations live in its DB and can misalign if the PDF pages change. Notes must carry the quote + link back. [8][10]
6. **Frontmatter validity.** YAML types are vault-wide; internal links must be quoted; no Markdown in properties; deprecated singular keys; avoid characters that break links in filenames. [11][13]
7. **Page links depend on the PDF living in the vault and on physical page indexes.** Obsidian wikilinks resolve vault files; `#page=N` is the viewer's page number, not necessarily the printed label; phone apps can't create PDF quote/selection links. [10][11]
8. **Vendor lock-in / ephemeral AI answers.** SciSpace saves to its Notebook; Explainpaper saves only on Pro; without an explicit save-to-note path, useful answers disappear or stay outside the user's knowledge base. [25][28]
9. **Template complexity.** Nunjucks/Handlebars make malformed YAML and import errors easy (missing bibliography style, typos, quoting). Prefer a fixed, validated default template and minimal customization for MVP. [16][18][20]
10. **Do not copy AGPL code.** Zotero PDF Translate and Better Notes are AGPL; community plugins have other licenses. Use documented UX patterns only. [7][22]

---

## 5. Concrete design implications for tickets 06–10

### Ticket 06 — Reader, translation & AI panel UX prototype

- **Mode control:** one persistent toolbar control with `Original | Bilingual | Translated` (default **Bilingual**), plus a documented shortcut to toggle original/translation; show scope (current page vs. whole document) next to the control. Keep selection translation and highlighting available in every mode. [1][4][7]
- **In-place presentation:** in Bilingual mode, render the translation with the source block (aligned below/inline within the block); in Translated mode, replace the block's text in place while keeping page geometry. By default never let a translation paint over neighboring blocks; let the user expand an overflowing block on demand. [2]
- **Per-block state machine in the UI:** `untranslated → queued → translating (subtle inline shimmer/spinner) → translated | skipped | error`. Errors show a compact marker with a click/hover detail (reason + Retry), mirroring Immersive's `❓` behavior; a failed block never blocks the rest of the page or hides the original. [2][5]
- **Overflow fallback ladder:** (1) fit inside block with an "expand" affordance → (2) expanded overlay/inner scroll anchored to the block → (3) side-panel translation view for that block. Add a global translation font-scale control. Defer Immersive-style per-box drag/resize/edit; instead allow "skip block"/"split/merge block" only if ticket 01 findings show segmentation errors are frequent. [2]
- **Non-text blocks:** leave formulas, tables, and figures untranslated with a muted "skipped" state rather than garbling them; captions can be translated if segmentation identifies them cleanly. [2][3]
- **Selection toolbar:** compact floating bar on text selection with `Translate`, highlight color swatches (+ note), and `Ask AI`. Persistent results (translation detail, notes, AI thread) live in one right-hand sidebar with tabs/stacking, avoiding two competing right panes; popover stays ephemeral. [7][24][26]
- **Highlight interaction:** color swatches on selection opens an inline note input; clicking a highlight re-opens its note + actions (change color, delete, Ask AI, copy page link). Include undo/redo for annotation changes. [8]
- **Translation vs. selection:** define that highlights always anchor to the source PDF coordinates/text; in Translated mode selection resolves back to the underlying source block (store the source quote, optionally show translation). [8][10]
- **Obsidian status:** a small sync indicator in the reader/header (`Not linked`, `Saving…`, `Saved · time`, `Sync error — Retry`) plus `Open in Obsidian`-style link if available; never write silently without feedback. [16][22]

### Ticket 07 — Translation pipeline & behavior contract

- **Unit of work:** a reading-order paragraph/text block with a stable identity (page index + block index + text hash + bbox); translation unit matches the block IDs used for overlays and annotations. [2][26]
- **Translation timing:** translate visible page first, prefetch the next page at low priority, and on-demand for selection translation. Avoid whole-document blocking; expose pause/cancel. Rationale: browser translators slow down badly on large PDFs and recommend splitting under ~100 pages. [2][5]
- **Progressive rendering:** render each block as soon as its response arrives (queued → streaming/loading → translated); do not wait for the page/whole document. Support streaming for LLM providers and a non-stream fallback. [5][26]
- **Cache key:** `PDF content hash + block ID + source text hash + source lang + target lang + provider + model + prompt/glossary version`. Cache only successful translations; a manual source edit changes the key and only retranslates that block. [2][7]
- **Skip rules:** do not send pure math/equation blocks, tables, figure interiors, code, numeric/citation-only strings, or blocks already in the target language; record a skip reason for UI. Keep inline citation markers intact where possible (prompt-level instruction, test against paper samples). [2][3][7]
- **Error taxonomy and retry:** classify auth, quota/credit, 429 rate limit (respect Retry-After/backoff), network/offline, timeout, context/length, content refusal. Retry is per block; a failed request never overwrites a prior successful translation; error details are retrievable from the block badge. [2][5]
- **Separate source and derived text:** store original text and translation(s) as separate fields/records, never concatenated destructively; support multiple provider/model outputs for a block without losing the previous result. [7]
- **Modes are views:** toggling Original/Bilingual/Translated only switches rendering; it never re-triggers translation. Translation scope defaults to the current page with a "Translate all" action and clear cost warning. [1][4]
- **Target language and auto-detect:** default pair likely English → Simplified Chinese (confirm with user); auto-detect and skip target-language blocks/papers, analogous to Zotero's language-based auto-disable; allow per-paper override. [7]
- **Out of scope for MVP:** whole-document translated PDF export and layout-preserving reflow (image export slow; server-side layout analysis is out of local scope). [2][3][6]

### Ticket 08 — Annotation model & interaction decision

- **Source of truth:** annotations live in the app's SQLite (and optionally mirror into Obsidian notes); the imported PDF is treated read-only. Do not plan on PDF-native annotations—Obsidian doesn't support them and Zotero's are DB-stored and fragile to page edits. [8][10]
- **Anchor record:** stable UUID, paper ID, physical page index (0-based internal) + page label for display, block ID, character range within block/text, normalized rects (multi-line), quoted text snapshot, color, optional translated snapshot, note, tags, timestamps. Text snapshot enables re-anchoring; reject or explicitly split cross-page/cross-column selections in MVP. [8][10]
- **Color model:** store a stable color **key** (not raw hex) and render a fixed palette aligned with familiar Zotero names/hexes (yellow, red, green, blue, purple, magenta, orange, gray) or a trimmed 5–6 set. Do not enforce color semantics in code; allow optional user-defined meaning later (Zotero templates show color can be a conditional in note formatting). [9][32]
- **Highlight fields:** quote (original), optional translation, user note (separate from quote/AI text), tags, timestamps, page link. Support edit/delete/change-color and undo/redo. Allow overlapping highlights with deterministic hit-testing, or explicitly disallow exact duplicates—decide in the ticket. [8][9]
- **Behavior in translated view:** highlights created while viewing translated text still anchor to the source block/rects; store the original quote (from the source layer) and optionally the translated text the user saw. [2][10]
- **AI answers as note/highlight items:** yes—model saved answers as a distinct `ai_excerpt` type linked to a selection/highlight/page, with question, answer, model/provider, timestamp, and prompt version. Saving is user-initiated, idempotent, and independent of regeneration; users can delete or edit the excerpt without affecting the highlight. [22][25][28]
- **Note attachment:** notes attach to a highlight (with optional standalone page notes if ticket wants them); note edits are debounced and persisted locally; note text is plain Markdown text escaped on export. [8][23]
- **Obsidian relationship:** app DB remains authoritative for MVP; Obsidian receives a deterministic rendering (quotes, notes, AI excerpts, page links). If bidirectional sync is deferred, state clearly that Obsidian edits do not flow back.

### Ticket 09 — Obsidian vault note contract

- **Location & filename:** configurable vault + folder (chosen in the ticket). One note per paper. Recommend `@<citekey>` when a citation key exists, else sanitized `<year> - <short-title>`; avoid `# | ^ : %% [[ ]]` and OS-forbidden characters; deterministic collision suffix; keep filename stable once created. [11][20]
- **Frontmatter (YAML properties, fixed types):** `title` (text), `authors` (list), `year` (number), `venue`/`doi`/`arxiv` (optional text), `tags` (list, e.g. `literature-note`), `paper_id` (text), `pdf` (quoted wikilink like `"[[attachments/foo.pdf]]"`), `created` (date), `updated` (date or datetime), optional `status`. Keep names/types consistent vault-wide; quote YAML-special values; no nested properties; do not use deprecated `tag`/`alias`/`cssclass`. [13][20]
- **PDF location decision:** Obsidian internal links only resolve files inside the vault, so `[[file.pdf#page=N]]` requires a vault-resident PDF (copy or symlink into an attachments folder) versus a non-portable external `file://` link; put this explicitly to the user. Use the viewer's physical page number for `#page=N`, not the printed page label; optionally emit `#page=N&selection=l1,c1,l2,c2` for a highlight where coordinates can be mapped. [10][11][12]
- **Body structure (fixed default template):**
  - `# <title>`; citation/metadata block; optional abstract callout (`> [!abstract]`).
  - `## Highlights` grouped by page (e.g. `### Page N` or page subsections), each entry as a `> [!quote]` callout containing the quote, a page link `[[foo.pdf#page=N|p. N]]`, color marker/name, the user's note, and any saved AI excerpt as a clearly labeled nested quote/callout (e.g. `> [!note] AI explanation — <model>, <date>`—use a built-in callout type, since unknown types fall back to `note`). [10][14]
  - Give each highlight block a stable block ID (`^hl-<shortid>`) so other notes can link/embed it; remember block references are Obsidian-only. [11]
- **Managed regions instead of regeneration:** never rewrite the whole file. Wrap app-generated content in comment markers (`%% app:highlights:start %%` … `%% app:highlights:end %%`) and preserve everything outside; within the managed section, reconcile by stable annotation IDs so user edits/comments attached to an entry are preserved or explicitly documented as overwritten. This avoids the Zotero Integration overwrite/persist footgun. [16]
- **Write native Obsidian Markdown directly:** wikilinks, callouts, block IDs, `==highlight==` if used; escape user text for Markdown constructs (`[[`, `]]`, leading `#`/`> [!`, `%%`, `==`) so quotes never accidentally create links, tags, comments, or callouts; validate YAML before writing. Do not round-trip through HTML. [23]
- **Write timing & safety:** debounce writes after edits (e.g. ~1–2s) and flush on blur/quit; atomic temp-file + rename for iCloud safety; store last-written hash/mtime and re-check before writing; if the file changed/deleted outside the app, do not silently clobber—surface conflict and merge/recreate choice. Better Notes also delays sync until editor close + interval, confirming that instant whole-file rewrites are risky. [22]
- **Customization:** MVP ships one validated fixed template; defer Nunjucks/Handlebars-style user templates (documented learning curve and error-proneness in Zotero Integration/Citations). If needed later, expose only limited safe options (extra tags, inclusions). [16][18][20]

### Ticket 10 — AI explanation workflow & context contract

- **Triggers:** primary `Ask AI` action in the selection toolbar opens the side panel with the selected text quoted; provide 2–3 preset prompt chips (e.g. Explain / Simplify / Ask a custom question) echoing SciSpace's Explain/Summarize actions; also allow `Ask AI` from an existing highlight and freeform follow-up in the side panel. Do not fire paid calls implicitly on selection (contrast Zotero Translate's auto-translate default). [7][24][26]
- **Default context:** selected text + containing paragraph + paper metadata (title/authors) + page number; show a collapsible "Context sent" preview. Offer explicit "Add more context" (adjacent blocks/section) rather than silently shipping the whole paper; note that SciSpace uses full-paper parsing + vector RAG for better answers—if deferred, make the limitation clear. [26]
- **Threads & persistence:** threads anchored to a selection/highlight (one thread per anchor or per paper with anchors); follow-ups include prior messages within a token budget; threads saved in SQLite and reopenable from the highlight/annotation list; support "New question" to reset. [26]
- **Streaming and controls:** token streaming with Stop, Regenerate, Copy; show provider/model badge and local-vs-cloud indicator; handle auth/rate-limit/offline errors with clear messages and a retry; suggest local Ollama fallback when cloud fails or offline. [5][7][28]
- **Saving answers:** explicit `Save to note` per answer (SciSpace's Save to Notebook pattern) creates an `ai_excerpt` linked to the source selection/highlight and page; store question/prompt, answer, model/provider, date, prompt version. Show it under the corresponding highlight/AI section in the Obsidian note with a page link; saving is idempotent (offer "Update saved excerpt" after regeneration) and never auto-saves the whole chat transcript. [22][25][28]
- **Source anchoring / verification:** every answer and saved excerpt shows a clickable `p. N`/selection anchor back to the paper (SciSpace cites source locations; Explainpaper Pro outlines have clickable page references) so users can verify claims. [26][28]
- **Default prompt & settings:** fixed explanation prompt (plain-language explanation grounded in the provided selection+paragraph, preserve technical terms, respond in configured explanation language); allow complexity/language controls later (reported as valued in Explainpaper reviews); record prompt version for reproducibility. [28][33]
- **Privacy & guardrails:** clearly disclose what text is sent to cloud providers before sending; cap context length and per-thread size; no automatic retry of paid requests; keep local/offline behavior explicit. [5][26]

---

## 6. Sources

1. **Immersive Translate — "How to use?" (official docs).** https://immersivetranslate.com/en/docs/usage/ — accessed 2026-12-19.
2. **Immersive Translate — "PDF Help" (official docs).** https://immersivetranslate.com/en/docs/pdf-helper/ — accessed 2026-12-19.
3. **Immersive Translate — "PDF File Translation" (official features docs).** https://immersivetranslate.com/en/docs/features/pdf/ — accessed 2026-12-19.
4. **Immersive Translate — "Webpage Translation" (official features docs; translation-only/bilingual button).** https://immersivetranslate.com/en/docs/features/webpage/ — accessed 2026-12-19.
5. **Immersive Translate — "FAQ" (official docs).** https://immersivetranslate.com/en/docs/faq/ — accessed 2026-12-19.
6. **Immersive Translate — "快速开始 / Quick Start" (official docs; PDF Pro & BabelDOC details).** https://immersivetranslate.com/docs/usage/ — accessed 2026-12-19.
7. **Translate for Zotero / Zotero PDF Translate — README (windingwind/zotero-pdf-translate, main).** https://github.com/windingwind/zotero-pdf-translate/blob/main/README.md — accessed 2026-12-19.
8. **Zotero — "PDF Reader and Note Editor" (official support docs).** https://www.zotero.org/support/pdf_reader — accessed 2026-12-19.
9. **Zotero — "Note Templates" (official support docs).** https://www.zotero.org/support/note_templates — accessed 2026-12-19.
10. **Obsidian Help — "PDFs".** https://help.obsidian.md/pdfs (source: https://github.com/obsidianmd/obsidian-help/blob/master/en/Linking%20notes%20and%20files/PDFs.md) — accessed 2026-12-19.
11. **Obsidian Help — "Internal links".** https://help.obsidian.md/links (source: https://github.com/obsidianmd/obsidian-help/blob/master/en/Linking%20notes%20and%20files/Internal%20links.md) — accessed 2026-12-19.
12. **Obsidian Help — "Embed files".** https://help.obsidian.md/embeds (source: https://github.com/obsidianmd/obsidian-help/blob/master/en/Linking%20notes%20and%20files/Embed%20files.md) — accessed 2026-12-19.
13. **Obsidian Help — "Properties".** https://help.obsidian.md/properties (source: https://github.com/obsidianmd/obsidian-help/blob/master/en/Editing%20and%20formatting/Properties.md) — accessed 2026-12-19.
14. **Obsidian Help — "Callouts".** https://help.obsidian.md/callouts (source: https://github.com/obsidianmd/obsidian-help/blob/master/en/Editing%20and%20formatting/Callouts.md) — accessed 2026-12-19.
15. **Obsidian Zotero Integration — README (obsidian-community/obsidian-zotero-integration).** https://github.com/obsidian-community/obsidian-zotero-integration — accessed 2026-12-19.
16. **Obsidian Zotero Integration — "Templating" docs.** https://github.com/obsidian-community/obsidian-zotero-integration/blob/main/docs/Templating.md — accessed 2026-12-19.
17. **Obsidian Zotero Integration — "PDF Annotations" docs.** https://github.com/obsidian-community/obsidian-zotero-integration/blob/main/docs/PDF%20Annotations.md — accessed 2026-12-19.
18. **Obsidian Zotero Integration — "FAQ" docs.** https://github.com/obsidian-community/obsidian-zotero-integration/blob/main/docs/FAQ.md — accessed 2026-12-19.
19. **Obsidian Zotero Integration — "Export Settings" docs.** https://github.com/obsidian-community/obsidian-zotero-integration/blob/main/docs/Export%20Settings.md — accessed 2026-12-19.
20. **Obsidian Citation Plugin (`hans/obsidian-citation-plugin`) — README.** https://github.com/hans/obsidian-citation-plugin — accessed 2026-12-19.
21. **Citations Revived (`kreeedit/obsidian-citation-plugin`) — README.** https://github.com/kreeedit/obsidian-citation-plugin — accessed 2026-12-19.
22. **Better Notes for Zotero (`windingwind/zotero-better-notes`) — README.** https://github.com/windingwind/zotero-better-notes — accessed 2026-12-19.
23. **Better Notes — "Markdown Flavor Compatibility (Obsidian & friends)" docs.** https://github.com/windingwind/zotero-better-notes/blob/master/docs/markdown-flavor-compatibility.md — accessed 2026-12-19.
24. **SciSpace Help Center — "SciSpace Extension: How to Install and Use It".** https://scispace.com/help/en/articles/10775065-scispace-extension-how-to-install-and-use-it — accessed 2026-12-19.
25. **SciSpace Help Center — "How to Save Text Directly to Your Notebook in SciSpace".** https://scispace.com/help/en/articles/10741339-how-to-save-text-directly-to-your-notebook-in-scispace — accessed 2026-12-19.
26. **Roy, T., Kumar, A., Raghuvanshi, D., Jain, S., Vignesh, G., Shinde, K., & Tondulkar, R. (SciSpace) — "SciSpace Copilot: Empowering Researchers through Intelligent Reading Assistance", AAAI-24.** https://ojs.aaai.org/index.php/AAAI/article/view/30578 (PDF: https://ojs.aaai.org/index.php/AAAI/article/download/30578/32740) — accessed 2026-12-19 (bot-protected direct fetch; text read from indexed copy of the same paper).
27. **Explainpaper — homepage.** https://explainpaper.com/ — accessed 2026-12-19.
28. **Explainpaper — pricing.** https://explainpaper.com/pricing — accessed 2026-12-19.
29. **ReadPaper — "About" docs (English).** https://readpaper.com/doc/en/ — accessed 2026-12-19 (JS-rendered page; text from indexed copy).
30. **ReadPaper — features page.** https://readpaper.com/features — accessed 2026-12-19 (JS-rendered page; text from indexed copy).
31. **Obsidian Forum — "Zotero link to pdf annotation does not work" (community thread documenting `desktopURI` and Zotero deep-link pattern).** https://forum.obsidian.md/t/zotero-link-to-pdf-annotation-does-not-work/97341 — accessed 2026-12-19.
32. **Color-coded Zotero to Obsidian template (`citingfairy/color-coded-zotero-to-obsidian`) — README (community example of color→callout/heading mapping and persist blocks).** https://github.com/citingfairy/color-coded-zotero-to-obsidian — accessed 2026-12-19.
33. **Educatorstechnology — "Explainpaper Review: AI Help for Reading Research Papers" (secondary review; complexity/language controls and verification caution).** https://www.educatorstechnology.com/2026/10/explainpaper-review.html — accessed 2026-12-19.
