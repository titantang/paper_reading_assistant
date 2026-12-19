# 02 — Obsidian integration mechanics (research findings)

Researched: 2026-12-19. Scope: how a Tauri 2 desktop app should read/write an Obsidian vault on macOS, one-note-per-paper conventions, PDF page links, iCloud Drive write/conflict behavior, vault validation, templates, and folder-level inspection of the two registered local vaults. Local vault inspection was read-only and limited to folder/file names and `.obsidian` config files; no personal note contents were opened or copied.

## Recommendation (short version)

1. **Use direct filesystem access from the Rust backend, not the Local REST API plugin.** Obsidian explicitly treats a vault as plain Markdown files that other editors/file managers can change, and says Obsidian refreshes itself to pick up external changes ([S1]). A Tauri Rust command using `std::fs`/`tokio::fs` with a configured vault root is the lowest-dependency option ([S11]). The Local REST API is a third-party community plugin that requires Restricted Mode off, plugin install/enable, an API key, Obsidian running, and either trusting its local CA or enabling insecure HTTP; it is not installed in either local vault today. It is useful later if live Obsidian events/commands are needed, not required for the MVP.
2. **Target the active iCloud vault (`/Users/titan/Library/Mobile Documents/iCloud~md~obsidian/Documents/titan`) and a dedicated user-chosen notes folder inside it**, with PDFs copied into a vault attachment subfolder so page links resolve. The Documents vault is effectively empty (0 Markdown files).
3. **Treat iCloud as a coordinated, conflict-capable filesystem.** Write only inside the dedicated folder, debounce writes, use temp-file-then-rename in the same folder, coordinate writes with `NSFileCoordinator` (Apple's requirement for iCloud documents, [S14][S15]), and detect/handle `NSFileVersion` conflicts and external edits instead of blind overwrites ([S13]).
4. **Use Obsidian-native Markdown conventions:** YAML frontmatter with typed properties, quoted wikilinks in properties, `tags` as a YAML list, Obsidian callouts (`[!quote]`, `[!note]`, etc.), and PDF links of the form `[[attachments/papers/<slug>.pdf#page=N|p. N]]`.
5. **Ship an app-side template renderer** with a default template and optional user template file. Do not depend on Obsidian's core Templates plugin or Templater: the Templates plugin only inserts inside Obsidian, and Obsidian's own template vocabulary is just `{{title}}`, `{{date}}`, `{{time}}` with Moment format tokens ([S8]).
6. **Reveal-in-Obsidian is optional sugar:** `obsidian://open?vault=<id-or-name>&file=<vault-relative path>` works without a plugin ([S22]). The official Obsidian CLI requires Obsidian 1.12.7+ with CLI enabled and the app running ([S9]); the locally installed Obsidian is 1.8.9, so the CLI is not currently available.

---

## 1. Direct filesystem read/write vs Local REST API (and the official CLI)

### 1.1 Direct filesystem (recommended for MVP)

What the primary docs establish:

- A vault is just a folder on the local filesystem, including subfolders, and notes are plain-text Markdown files. "Because notes are plain text files, you can use other text editors and file managers to edit and manage notes. Obsidian automatically refreshes your vault to keep up with any external changes." ([S1])
- Obsidian creates a `.obsidian` configuration folder at the vault root holding vault-specific settings, themes, and plugins ([S1]). It also warns not to create vaults inside vaults because internal links are vault-local ([S1]).
- Tauri's official file-system plugin docs say: "If you want to manipulate files/directories through Rust, use traditional Rust's libs (`std::fs`, `tokio::fs`, etc)." Frontend fs calls are blocked by default and require capability permissions plus path scopes ([S11]). Using the JS fs plugin with a runtime-selected vault path would therefore need scoped permissions or a custom Rust command; a Rust-owned vault module avoids exposing broad fs permissions to the webview.
- The Obsidian plugin API has helpful write primitives — `Vault.create`, `Vault.modify`, `Vault.process` ("Atomically read, modify, and save the contents of a note"), `Vault.createFolder`, `FileManager.processFrontMatter` ("Atomically read, modify, and save the frontmatter"), and `FileManager.getAvailablePathForAttachment` — but these are APIs for plugins running *inside* Obsidian, not for an external process ([S10]). The Tauri app must reproduce the safety properties itself (atomic replace, serialization per file, frontmatter preservation).

Tradeoffs/risks of direct writes:

- Works when Obsidian is closed; no plugin, API key, port, certificate, or Restricted-Mode change.
- The app owns atomicity, serialization, validation, conflict detection, and iCloud coordination.
- If the note is currently open in Obsidian, Obsidian's editor may hold an in-memory copy; Obsidian says it refreshes on external changes, but simultaneous edits are still a race. Use atomic writes, a short debounce, and external-change detection before overwriting.
- Obsidian keeps a metadata cache and notes it "is possible for the data to get out of sync with the underlying files"; Obsidian can rebuild it from settings ([S1]). The app should not touch `.obsidian` or rely on the cache.

### 1.2 Obsidian Local REST API plugin (community plugin, not recommended as MVP dependency)

Primary source: plugin README ([S12]) and Obsidian community-plugin docs ([S4]).

- Install/enable burden: it is a community plugin; using community plugins requires turning off Restricted Mode, installing, and enabling the plugin ([S4]). Neither local vault has it installed (the iCloud vault enables only `obsidian-weread-plugin` and `cubox-sync`; see §7).
- Runtime: plugin runs inside Obsidian and serves HTTPS on `127.0.0.1:27124` (insecure HTTP on `27123` if enabled), authenticated with a bearer API key found under Settings → Local REST API. TLS uses a locally generated CA that the client must trust or bypass; a "trust self-signed certificate" step is documented ([S12]).
- Multi-vault port collision: ports are per-vault and every vault defaults to 27124/27123, so enabling the plugin in a second open vault fails to bind unless the port is changed ([S12]).
- Capabilities: CRUD `/vault/{path}`, targeted `PATCH` to heading/block/frontmatter, search, tags, commands, open-file, and Server-Sent Events for vault/metadata events ([S12]).
- Conditional writes: `If-Match` with an `ETag` on every write, `If-None-Match: *` for create-only, and `412` on stale writes; writes through the API are queued per file ([S12]). This is the main advantage over raw filesystem writes if concurrency becomes important.
- Config dir `.obsidian` is blocked by default (403), and the config directory holds plugin code/API key ([S12]).
- License: MIT ([S23]). Compatible with the project's permissive-license posture, but still an optional external plugin the user must install and maintain.

### 1.3 Official Obsidian CLI (situational)

Obsidian Help documents an official CLI (Obsidian 1.12 installer; upgrade to 1.12.7+; enable Settings → General → Command line interface). It communicates with a running Obsidian app via IPC; "Obsidian CLI requires the Obsidian app to be running" (the first command launches Obsidian if needed). It supports vault targeting, `read`, `create`, `open`, properties, search, etc. ([S9]). Local inspection: installed Obsidian is **1.8.9**, and no `obsidian` binary is on `PATH`, so CLI is unavailable unless Obsidian is upgraded. Not a dependency to take for MVP; Obsidian URI is enough for "open in Obsidian".

### 1.4 Comparison summary

| Aspect | Direct filesystem (Rust) | Local REST API plugin | Official CLI |
|---|---|---|---|
| Works with Obsidian closed | Yes | No (plugin runs in Obsidian) | No (starts/needs Obsidian) |
| Setup burden | Folder picker + config | Restricted Mode off, install/enable plugin, API key, TLS CA or HTTP | Obsidian 1.12.7+, enable CLI, app running |
| Dependency/license | None | Third-party MIT plugin | First-party, version-gated |
| Writes | App-owned atomic/coordinated writes | HTTP PUT/PATCH; ETag/If-Match built in | CLI commands via IPC |
| Live Obsidian state/events | No | Yes (SSE events, active file, commands) | Yes (commands/active file) |
| Multi-vault | Trivial (path per vault) | Port collision by default; per-vault settings | `vault=<name>` parameter |
| Fit for MVP | **Best** | Overkill; optional future adapter | Not available on installed 1.8.9 |

---

## 2. One-note-per-paper conventions

### 2.1 Frontmatter / properties

Obsidian properties are YAML at the very top of the note, delimited by `---`; property names must be unique per note. Supported types: text, list, number, checkbox, date (`YYYY-MM-DD`), date & time (`YYYY-MM-DDTHH:mm:ss`), and the special `tags` list. Default properties are `tags`, `aliases`, `cssclasses`. Markdown formatting is not rendered in text properties; internal links in properties must be quoted, e.g. `link: "[[Episode IV]]"`. JSON frontmatter is read but saved back as YAML. ([S2])

Obsidian's template docs also warn that in Live Preview the Properties panel can overwrite unquoted template variables ([S8]). Recommended sample for a paper note (fields/values are choices for ticket 09):

```yaml
---
paper_id: "arxiv-2401.01234"
title: "Paper Title"
authors:
  - "Author One"
  - "Author Two"
year: 2024
tags:
  - paper
  - paper-reading
source: "[[attachments/papers/author2024-short-title.pdf]]"
doi: ""
arxiv: "2401.01234"
created: 2026-12-19T10:30:00
updated: 2026-12-19T10:30:00
---
```

YAML hygiene: quote strings containing `:`, `#`, leading special characters, or wikilinks; keep `year` a literal number; keep `tags` a list with one tag per line or flow list, no `#` prefix in frontmatter ([S2], [S3]). Tags allow letters (including Unicode), numbers, `_`, `-`, `/` for nesting; must contain a non-numeric character; case-insensitive; no spaces ([S3]). A tag like `paper/reading` nests under `paper` ([S3]).

Timestamps: Obsidian's documented date & time property format is `2020-08-21T10:30:00` (no timezone shown) ([S2]). Using that format for `created`/`updated` keeps Obsidian's property type detection natural; if a timezone is needed, store it as a quoted text property or in a separate field.

### 2.2 Body structure: headings, quotes, callouts, block IDs

- Obsidian docs use standard Markdown headings; internal links can target headings (`[[Note#Heading]]`) and subheadings with repeated `#` ([S5]).
- Callouts are blockquotes whose first line is `> [!type] Optional title`; body lines are prefixed with `>`. Supported built-in types include `note`, `abstract` (aliases `summary`, `tldr`), `info`, `todo`, `tip`, `success`, `question`, `warning`, `failure`, `danger`, `bug`, `example`, `quote` (alias `cite`); unsupported type identifiers fall back to `note`. Foldable variants use `[!type]-`/`[!type]+`; titles can be custom text ([S6]).
- Plain `>` blockquotes are standard Markdown (more portable); callouts are Obsidian-flavored and degrade in other renderers to text beginning with `[!type]`. The target vault is Obsidian, so callouts are appropriate.
- Block IDs (`^id`) can anchor paragraphs, list items, quotes, callouts, and tables for block links; IDs may only contain letters A-Z/a-z, digits 0-9, and dashes. Obsidian explicitly says block references are Obsidian-specific and won't work outside Obsidian ([S5]). For structured blocks (quotes/callouts), the block ID goes on its own line after a blank line ([S5]). Block IDs are optional unless other notes need to link to one highlight.
- PDF "Copy as quote" in Obsidian produces a plain blockquote followed by a page/selection link ([S7]); using a callout differs from Obsidian's own copy-as-quote output but renders well.

Suggested body shape (concrete choice for 09):

```markdown
# Paper Title

## Highlights

### Page 3

> [!quote] Highlight
> Verbatim quote text.
>
> **Note:** Optional user note attached to the highlight.

[[attachments/papers/author2024-short-title.pdf#page=3|p. 3]] · added 2026-12-19

## AI Explanations

> [!abstract] Explain selection (p. 3)
> Model explanation text.

[[attachments/papers/author2024-short-title.pdf#page=3|p. 3]]
```

### 2.3 Filenames

- Obsidian internal-link docs warn that a string containing `# | ^ : %% [[ ]]` may not work as a link and recommend avoiding those characters; for Markdown-style links the destination must be URL-encoded; paths in links start at vault root with `/`; non-Markdown links must include the file extension ([S5]).
- Additionally avoid `/`, NUL, leading `.`, trailing spaces/dots, and respect macOS's 255-byte filename limit.
- Observed vault naming (folder/file names only): the active vault mixes Chinese and English filenames with spaces, hyphens, commas, parentheses, and em dashes; `daily/` uses `YYYY-MM-DD*.md`; PARA folders are numbered (`1.Projects`, `2.Areas`, `3.Resources`, `4.Archives`). Unicode filenames are fine in practice in this vault; punctuation like `:`/`#`/`[[`/`]]` should still be sanitized for link safety.
- Suggested convention: `{year} - {FirstAuthor} - {ShortTitle}.md` with sanitization and a numeric suffix on collision; or a citation-key style `{firstAuthor}{year}-{shortTitle}.md`. Store a stable `paper_id` in frontmatter so app-to-note mapping does not depend on the human-readable filename.

---

## 3. Linking from a note back to a PDF at a specific page

Documented syntax ([S7], [S16]):

- Link to a page: `[[Document.pdf#page=3]]` (normal internal link; opens the PDF viewer at that page).
- Embed a page: `![[Document.pdf#page=3]]`; optional viewer height `#height=400`; combine with `&`: `![[Document.pdf#page=3&height=400]]`.
- Display text: `[[Document.pdf#page=3|Read page 3]]`.
- PDF page link from Obsidian's own UI: right-click a thumbnail → **Copy link to page N**. **Copy as quote** produces:

  ```md
  > Obsidian is awesome

  [[Gemmy.pdf#page=1&selection=32,0,32,14|Gemmy, page 1]]
  ```

  and **Copy link to selection** produces the same link alone ([S7]).
- Table-of-contents entries also have "Copy link to 'Title'" ([S7]), but Help does not document the resulting fragment syntax; don't synthesize it.

Caveats:

- Help says to link to a page via the thumbnail's "Copy link to page N", i.e. the page number shown by the viewer; printed page labels may differ. Use the viewer/physical PDF page index (1-based) consistently with pdf.js/app storage.
- The `&selection=...` coordinates are generated by the viewer's text selection; treat them as opaque and not a stable contract. For notes written by the app, prefer `#page=N` only.
- Links to non-Markdown files need the extension (`[[Document.pdf#page=3]]`) ([S5]); the PDF must exist somewhere inside the vault for a resolved internal link.
- Obsidian does not support adding annotations/highlights to PDFs in Obsidian; the app must store annotations itself ([S7]).
- If the user disables Wikilinks, Obsidian uses Markdown links with URL-encoded destinations ([S5]); the local vault's `.obsidian/app.json` does not disable Wikilinks, so wikilink syntax is the natural default.
- `obsidian://open?vault=<vault>&file=<path>` can open a note (URI-encoded; optionally `#Heading`/`#^Block` via `%23`), and `paneType=tab|split|window` controls placement ([S22]). There is no documented URI action for "open PDF at page N" directly; link clicks inside the note handle page targets.

Recommendation: copy the PDF into the vault (e.g. `attachments/papers/<slug>.pdf`) and write page links as `[[attachments/papers/<slug>.pdf#page=N|p. N]]`. Group highlights under `### Page N` headings so each page link appears once per group and per entry where useful. Do not embed PDFs by default (embeds add heavy inline viewers); offer embedding as an option.

---

## 4. iCloud Drive: writes, atomicity, debounce, conflicts

Local facts: the active vault is at `/Users/titan/Library/Mobile Documents/iCloud~md~obsidian/Documents/titan`; Obsidian's global config shows it as `open: true` (Obsidian 1.8.9). A scan for `*.icloud` placeholder files found none, but that does not guarantee the folder is pinned or fully materialized later.

Primary-source considerations:

- **Offloading:** Obsidian Help recommends for iCloud on macOS 15 (Sequoia) and later: right-click the Obsidian folder in iCloud Drive → **Keep Downloaded**; for macOS 14 and earlier: disable **Optimize Mac Storage**. If files are offloaded, Obsidian cannot access them and sync issues result ([S17]). Apple's Mac User Guide documents **Keep Downloaded** and Download Now/Remove Download for iCloud Drive items ([S18]).
- **Multiple sync services:** Obsidian warns not to use Obsidian Sync alongside third-party cloud sync (iCloud, Dropbox, OneDrive, Google Drive) because it can cause conflicts, and for macOS recommends a non-synced location such as `/users/username/vaults` ([S19]). iCloud itself is listed as a supported sync method for macOS/iOS (with a Windows duplication/corruption warning) ([S17]). Confirming the user's preference to keep the active vault in iCloud is a ticket-09 decision; if they choose the empty Documents vault instead, conflict exposure drops.
- **File coordination:** Apple's iCloud docs state that apps must use file coordination (`NSFileCoordinator`) when reading and writing iCloud documents; the coordinator serializes access with the iCloud sync daemon and other processes, preventing simultaneous modification; "all file-related operations must be performed through a file coordinator object" ([S14], [S15]). Apple's `NSFileCoordinator` docs describe it as coordinating reads/writes among processes and file presenters ([S13]).
- **Conflicts:** `NSFileVersion` docs: for cloud files "additional file versions may be created in cases where two different computers attempt to save the file to the cloud at the same time. In that case, one file is chosen as the current version and any other versions are tagged as being in conflict ... Conflict versions ... should be resolved as soon as possible" ([S13]). `NSFileVersion.unresolvedConflictVersionsOfItem(at:)` returns versions currently in conflict ([S13]).
- **Atomic writes:** The classic safe pattern is write a temp file in the same directory, flush/fsync, then `rename()` over the target so readers never see partial content. On iCloud, perform the replace inside a coordinated write (`coordinate(writingItemAt:options:.forReplacing)`) so the sync daemon is not racing the rename. In a Rust/Tauri app this means either calling Foundation through `objc2`/a tiny Swift/ObjC helper, or accepting a documented risk when writing directly to the iCloud folder. Use a hidden temp filename with a non-`.md` extension (e.g. `.paper-assistant-<uuid>.tmp`) so Obsidian does not index it, and clean it up on failure.
- **Debounce / serialization:** Debounce writes per note (e.g. 1–2 s after the last edit, plus flush on blur, note switch, and app quit), and serialize writes per file so two atomic replaces never overlap. Writing on every keystroke increases iCloud version churn and race windows. Skip the write when rendered content is byte-identical to the last written content.
- **External/conflict detection:** Record a content hash (and optionally mtime/size) of the last version the app wrote. Before writing, read the existing note; if its hash differs from the last-written hash, someone (Obsidian, another device, iCloud) changed it — do not blindly overwrite. Also check `NSFileVersion.unresolvedConflictVersionsOfItem` when the vault is in iCloud and surface a conflict state. Default policy for MVP: save the app's version to a sibling conflict copy or show "Overwrite / Save copy / Reload" and let the user choose; never silently drop either side.
- **Offloaded files:** If a file is a dataless iCloud placeholder, a plain filesystem read may fail or trigger download; treat "vault missing/unreadable" as a recoverable error state, pause writes, and prompt the user. Do not recreate or delete vault folders.

---

## 5. Vault validation and missing-folder handling

What defines a vault: a folder on the local filesystem containing notes, attachments, and `.obsidian` with vault-specific settings ([S20], [S1]). Obsidian creates `.obsidian` when the folder is opened as a vault ([S1]); "Open folder as vault" lets the user pick any existing folder ([S20]). Obsidian's global config on macOS at `~/Library/Application Support/obsidian/obsidian.json` stores registered vault entries with `path` (observed locally: two vault IDs, the iCloud vault has `"open": true`). Treat that file as a convenience for listing known vaults, not as the source of truth for the chosen path.

Suggested validation sequence for the app:

1. **Folder exists and is a directory** (canonicalize symlinks). Show a "vault not found / moved" state if not; keep local data and pause writes.
2. **Vault marker:** check for `.obsidian/` directory. If absent, warn that the folder does not look like an initialized Obsidian vault (or offer to let Obsidian open it first / allow with confirmation, since Obsidian initializes `.obsidian` on open). Also warn if the chosen folder is inside another vault (a parent directory contains `.obsidian`), per Obsidian's "vaults within vaults" warning ([S1]).
3. **Writable check:** folder permissions allow writing. Surface a clear error rather than failing on first export.
4. **Target note folder (vault-relative):** reject empty, absolute paths, `..` segments, `.obsidian`, `.trash`, `.git`, and generated folders. Normalize separators to `/` and verify the canonical joined path is still inside the canonical vault root (blocks symlink escapes). If the folder does not exist, offer to create it (and parents) on first write — never silently create the vault root itself.
5. **iCloud detection:** detect paths under `~/Library/Mobile Documents/iCloud~md~obsidian/` (or via Foundation ubiquitous/File Provider resource keys). For iCloud vaults: enable coordinated writes, show a hint to use **Keep Downloaded** ([S17], [S18]), and handle conflict versions.
6. **Note filename:** sanitize/validate against `# | ^ : %% [[ ]]`, `/`, NUL, leading `.`, trailing space/dot, and length; ensure `.md` suffix; handle collisions deterministically.
7. **Per-note states:** missing note → create; existing note → read and compare hash for external edits; deleted in Obsidian → do not auto-resurrect without user action; conflict copy detected → surface.

Tauri implementation note: the dialog plugin's `open({ directory: true })` gives a native folder picker and returns a filesystem path on macOS ([S21]). If using `tauri-plugin-fs` from JS, capabilities must explicitly allow scopes; scopes are glob-based and default denied ([S11]). Keeping vault I/O behind Rust commands avoids broad fs capabilities and makes coordinated/atomic writes easier.

---

## 6. Templates

- The iCloud vault has the core Templates plugin enabled (`templates: true` in `.obsidian/core-plugins.json`), but no `templates.json` config file and no template directory found in shallow scan; Templater is not in the enabled community plugins list.
- Obsidian core Templates: template folder is configured under Settings → Core plugins → Templates; variables are `{{title}}` (active note title), `{{date}}` (default `YYYY-MM-DD`), `{{time}}` (default `HH:mm`), with Moment.js format strings like `{{date:YYYY-MM-DD}}`. Templates are inserted manually via command; template properties merge with existing note properties; variables without quotes can be overwritten by the Properties panel in Live Preview, so quote date variables and edit in Source mode ([S8]).
- Templates only act when invoked inside Obsidian; an external app writing a new note gets no template processing from Obsidian. Templater-style scripting is a separate community plugin and is not installed.

Recommendation for the app: implement template rendering in Rust/TypeScript with a built-in default template plus an optional user-editable template file (in app data, or a vault note if the user prefers). Define a small placeholder set, e.g. `{{title}}`, `{{authors}}`, `{{year}}`, `{{date}}`, `{{time}}`, `{{tags}}`, `{{pdf_link}}`, `{{highlights}}`, `{{notes}}`, `{{ai_explanations}}`, `{{paper_id}}`; quote date/time values in YAML; treat unknown placeholders as errors or leave visible (ticket 09 decision). Do not execute Obsidian/Templater templates or require the Templates plugin.

---

## 7. Local vault inspection (folder/file names and config only)

Read-only inspection on 2026-12-19; no personal note contents were read.

### Vault A — `/Users/titan/Documents/Obsidian Vault` (registered, not open)

- Contains `.obsidian/`, `Images/` (empty), `.DS_Store`; **0 Markdown files**.
- `.obsidian`: `app.json` is `{}`; `core-plugins.json` is an older array-format list (includes `templates`); no community plugins.
- Assessment: effectively empty, not the active vault; not a useful default target.

### Vault B — `/Users/titan/Library/Mobile Documents/iCloud~md~obsidian/Documents/titan` (open in Obsidian, iCloud Drive)

Top-level layout (directories and notable naming conventions, not contents):

- `1.Projects/`, `2.Areas/`, `3.Resources/`, `4.Archives/` — numbered PARA structure.
- `3.Resources/` has many topic subfolders, including `LLM/`, `读书笔记/`, `技术架构/`, `知识收件箱/` (weekly subfolders `2026-W44`…`2026-W50`), `flomo/`, `attachments/`, `认知提升/`, etc.; many Chinese-named Markdown files and some `Author-Title`-style names.
- `attachments/` at vault root with event/date-prefixed subfolders and image/attachment files; one PDF in the whole vault (`3.Resources/讲座/…pdf`).
- `daily/` — date-prefixed daily notes (`YYYY-MM-DD*.md`).
- `wiki/` — `entities/`, `raw/`, `scratch/`, `topics/`, `index.md`, `log.md`, `WIKI.md`.
- `Cubox/` (`_auto/`, `_fetched/`) and `obsidian_wecom/` + backup folder — generated/synced areas (avoid writing into).
- `.obsidian/`, `.claude/`, `.smart-env/`, `.trash/`, root config/notes (`AGENTS.md`, several root `.md` files).
- File counts: ~2,675 `.md` files, 652 `.ajson`, 60 JPG/50 png/etc., 1 PDF, 1 mov; one `.obsidian/plugins/` folder per installed plugin: `cubox-sync`, `obsidian-weread-plugin`, `obsidian-zotero-desktop-connector`, `tasks-to-omnifocus`.
- `.obsidian/app.json`: `attachmentFolderPath: "./attachments"` (root `attachments/` is where Obsidian puts attachments); no `useMarkdownLinks` override.
- `.obsidian/core-plugins.json` (object form): enabled include `properties`, `templates`, `daily-notes`, `bases`, `file-recovery`, etc.; `sync: false`.
- `.obsidian/community-plugins.json` (enabled): `["obsidian-weread-plugin", "cubox-sync"]`. **Local REST API is not installed/enabled.** Zotero connector folder exists but is not in the enabled list.
- No template folder/file discovered (`templates.json` absent); no `*.icloud` placeholders found; no existing dedicated paper-reading folder observed.
- Obsidian app installed: 1.8.9; CLI binary not on `PATH`.

### Grounding implications

- Use the iCloud vault as the default candidate; propose a **new dedicated folder** rather than writing into `3.Resources/LLM` or root. Candidate: `3.Resources/Papers` (fits numbered PARA + English top-level convention) or a Chinese name matching the user's preference; let ticket 09 confirm.
- Store copied PDFs in a dedicated attachments subfolder; root `attachments/` is the vault's configured attachment folder, but a dedicated `attachments/papers/` (or `<notesFolder>/_pdfs/`) avoids mixing with Daily/CleanShot images. Decide explicitly in 09 whether PDFs are copied into the vault (needed for working Obsidian page links) or linked only when already in the vault.
- Avoid generated/synced folders (`Cubox`, `obsidian_wecom`, `.smart-env`, `.obsidian`, `.trash`) and respect existing Chinese/Unicode filenames.

---

## 8. Concrete choices to put to the user in ticket 09

| # | Decision | Recommended default | Alternatives / notes |
|---|---|---|---|
| 1 | Target vault | iCloud vault `titan` (active, populated), configurable via folder picker | Documents vault is empty; non-iCloud folder possible if user wants to avoid iCloud conflicts (Obsidian recommends non-synced local folders, [S19]) |
| 2 | Note folder | Dedicated new folder, e.g. `3.Resources/Papers`, user-selectable; never `.obsidian`/`.trash`/generated folders | Keep app-managed notes separate from human notes |
| 3 | PDF storage & link target | Copy imported PDF into vault `attachments/papers/<slug>.pdf`; link `[[attachments/papers/<slug>.pdf#page=N|p. N]]`; app keeps its own library copy | Alternative: only link existing in-vault PDFs; app-library-only PDFs cannot be opened by Obsidian links |
| 4 | Filename convention | `{year} - {FirstAuthor} - {ShortTitle}.md` sanitized, collisions get ` (2)`; store `paper_id` in frontmatter | Or citekey `{firstAuthor}{year}-{shortTitle}.md`; allow Unicode |
| 5 | Frontmatter fields/types | `paper_id`, `title`, `authors` (list), `year` (number), `tags` (list), `source` (quoted wikilink), `doi`, `arxiv`, `created`, `updated` (`YYYY-MM-DDTHH:mm:ss`) | Optional `venue`, `url`, `status`; preserve unknown user-added properties when updating if feasible |
| 6 | Body structure | `# Title` → `## Highlights` → `### Page N` → quote callout/blockquote + attached note + page link; `## AI Explanations` with callout + page link | Use built-in callout types: `quote`, `note`, `abstract`/`example`; plain `>` blockquote option for portability |
| 7 | Highlight/quote representation | `> [!quote]` callout with quote lines; user note as `**Note:**` inside or directly below; page link line with `p. N` | Plain blockquote `>` if maximum Markdown portability is preferred; optional block ID `^h-...` |
| 8 | Timestamps | Frontmatter `created`/`updated` as Obsidian datetime format; per-highlight optional `added YYYY-MM-DD` | Avoid timezone suffixes in typed datetime properties |
| 9 | Write timing | Debounced autosave (~1–2 s idle, flush on blur/switch/quit) + explicit "Sync now" / "Open in Obsidian" action | Alternative: explicit Export button only |
| 10 | Edits made in Obsidian | MVP one-way app→vault; detect external edits by last-written hash/mtime; never silently overwrite; prompt (overwrite/save conflict copy/reload) | Bidirectional sync deferred; block-ID/section parsing later |
| 11 | Existing/deleted notes | Existing note: match by `paper_id` or filename, reconcile/merge with conflict check; deleted note: do not auto-resurrect silently — offer recreate | Never delete vault notes from the app in MVP |
| 12 | Template customization | App-side built-in default template + optional user template file with documented placeholders; quote YAML dates; no dependency on Obsidian Templates/Templater | Optionally read a template from a chosen vault path |
| 13 | iCloud conflict handling | Coordinate writes (`NSFileCoordinator`), atomic temp+rename, check `NSFileVersion` unresolved conflicts, recommend Keep Downloaded; on conflict keep both / ask user | If user chooses non-iCloud vault, coordination can be simpler |
| 14 | "Open in Obsidian" | Optional `obsidian://open?vault=<vaultId>&file=<urlencoded vault-relative path>` button | CLI later only if Obsidian upgraded to 1.12.7+ |
| 15 | Transport boundary | Rust `VaultWriter` trait with direct-filesystem implementation; REST API adapter explicitly out of MVP | Keeps door open if live Obsidian events become a requirement |

---

## Sources (all accessed 2026-12-19)

- [S1] **How Obsidian stores data** — Obsidian Help. https://obsidian.md/help/data-storage
- [S2] **Properties** — Obsidian Help. https://obsidian.md/help/properties
- [S3] **Tags** — Obsidian Help. https://obsidian.md/help/tags
- [S4] **Community plugins** — Obsidian Help. https://obsidian.md/help/community-plugins
- [S5] **Internal links** — Obsidian Help. https://obsidian.md/help/links
- [S6] **Callouts** — Obsidian Help. https://obsidian.md/help/callouts
- [S7] **PDFs** — Obsidian Help. https://obsidian.md/help/pdfs
- [S8] **Templates** — Obsidian Help. https://obsidian.md/help/plugins/templates
- [S9] **Obsidian CLI** — Obsidian Help. https://obsidian.md/help/cli
- [S10] **Obsidian API TypeScript definitions (`obsidian.d.ts`: Vault, FileManager)** — obsidianmd/obsidian-api. https://raw.githubusercontent.com/obsidianmd/obsidian-api/master/obsidian.d.ts
- [S11] **File System plugin** — Tauri v2 docs. https://v2.tauri.app/plugin/file-system/
- [S12] **Local REST API with MCP — README** — coddingtonbear/obsidian-local-rest-api. https://github.com/coddingtonbear/obsidian-local-rest-api
- [S13] **Apple Developer Documentation: NSFileVersion; NSFileVersion.unresolvedConflictVersionsOfItem(at:); NSFileCoordinator** — Apple. https://developer.apple.com/documentation/foundation/nsfileversion , https://developer.apple.com/documentation/foundation/nsfileversion/unresolvedconflictversionsofitem(at:) , https://developer.apple.com/documentation/foundation/nsfilecoordinator
- [S14] **iCloud Design Guide — Designing for Documents in iCloud** — Apple (archived). https://developer.apple.com/library/archive/documentation/General/Conceptual/iCloudDesignGuide/Chapters/DesigningForDocumentsIniCloud.html
- [S15] **File System Programming Guide — iCloud File Management** — Apple (archived). https://developer.apple.com/library/archive/documentation/FileManagement/Conceptual/FileSystemProgrammingGuide/iCloud/iCloud.html
- [S16] **Embed files** — Obsidian Help. https://obsidian.md/help/embeds
- [S17] **Sync your notes across devices** — Obsidian Help. https://obsidian.md/help/sync-notes
- [S18] **Work with folders and files in iCloud Drive** — Apple Mac User Guide. https://support.apple.com/guide/mac-help/mchl1a02d711/mac
- [S19] **Switch to Obsidian Sync** — Obsidian Help. https://obsidian.md/help/sync/switch
- [S20] **Manage vaults** — Obsidian Help. https://obsidian.md/help/manage-vaults
- [S21] **Dialog plugin** — Tauri v2 docs. https://v2.tauri.app/plugin/dialog/
- [S22] **Obsidian URI** — Obsidian Help. https://obsidian.md/help/uri
- [S23] **Local REST API with MCP — LICENSE (MIT)** — coddingtonbear/obsidian-local-rest-api. https://github.com/coddingtonbear/obsidian-local-rest-api/blob/master/LICENSE
- Local inspection: `/Users/titan/Documents/Obsidian Vault` and `/Users/titan/Library/Mobile Documents/iCloud~md~obsidian/Documents/titan` (folder/file names and `.obsidian/*.json` only); `~/Library/Application Support/obsidian/obsidian.json`; `/Applications/Obsidian.app` version info. Accessed 2026-12-19.

Note: the source URLs above are the canonical Obsidian Help permalinks (the docs also exist in the obsidianmd/obsidian-help GitHub repository at `raw.githubusercontent.com/obsidianmd/obsidian-help/master/en/...`; the content quoted matched those raw Markdown files on 2026-12-19).
