# 04 — Tauri 2 stack, persistence & packaging: research findings

Researched: 2026-12-19. All web sources accessed 2026-12-19; version metadata checked against the npm registry and crates.io on the same date. Citations are numbered and listed at the end.

Scope: the concrete stack for this app — Tauri 2 plugins and capabilities, the Rust/TypeScript boundary, SQLite persistence and PDF storage, frontend framework choice for a PDF.js heavy UI, macOS WKWebView constraints, packaging/signing/notarization, cross-platform readiness, permissive licensing, and local toolchain compatibility. Recommendations for tickets 06, 11, and 12 are at the end.

---

## 1. Executive summary

- **Shell/runtime:** Tauri 2 (current stable `tauri` 2.13.1, `@tauri-apps/cli` 2.13.1, `@tauri-apps/api` 2.13.0). Keep the Rust core as the privileged backend and the webview as an untrusted UI: Tauri's security model treats everything in Rust/plugins as fully privileged and webview code as only able to reach system resources through the IPC layer, gated by capabilities [23][1].
- **Frontend:** React 19 + TypeScript + Vite 8 is the recommended default; Svelte 5 is a credible lighter alternative; Solid 2.0 is not recommended for the MVP because it is a new major release with a smaller ecosystem and migration surface [37][38][39][40][44]. PDF.js itself is imperative canvas/DOM code and is framework-agnostic [32][33].
- **Database:** a Rust-owned SQLite database is strongly preferred over exposing `tauri-plugin-sql` to the frontend. Recommended: `rusqlite` 0.44 with the `bundled` feature (bundles SQLite 3.55.0) + `rusqlite_migration` 2.9, behind Tauri commands. `sqlx` 0.9.1 (SQLite + Tokio) is the alternative if an async pool or compile-time checked queries are wanted. `tauri-plugin-sql` works but exposes raw SQL execution to the webview (`sql:allow-execute`) and only ships `load`/`execute`/`select`/`close` — no JS transaction API [12][25][26][27][28].
- **Storage layout:** managed library under Tauri's `app_data_dir()` (`~/Library/Application Support/<bundle identifier>/` on macOS): `library.db` + `library/pdfs/<paper-id>.pdf`; store relative paths in SQLite; keep regenerable cache in `appCacheDir`; Obsidian vault remains an external user-configured path [24]. Backup with SQLite's online backup / `VACUUM INTO` plus the PDF directory, never by copying a live WAL database file alone [29][30][31].
- **Plugins/capabilities:** register only what the app uses. Recommended: `dialog` (native file/folder pickers) and `log` (Rust file logging); `updater` only if post-MVP distribution needs it. Do **not** grant frontend `fs`, `http`, `sql`, or `stronghold` capabilities for the MVP; Rust uses `std::fs`/`tokio::fs`, `reqwest` (direct or via `tauri-plugin-http`'s re-export), and the chosen secret store from ticket 03. `store` is fine only for non-secret settings; it is a plain JSON-style key-value store [13][14][15][16][17][18][19].
- **PDF delivery to PDF.js:** read the managed PDF in Rust and return bytes via `tauri::ipc::Response` (or pass to `getDocument({ data })`); this avoids asset-protocol/CSP/range-header complications [10][11][33]. PDF.js transfers the `TypedArray` to its worker thread (taking ownership), which reduces main-thread memory [33].
- **macOS packaging:** direct distribution uses Developer ID Application signing + notarization (paid Apple Developer account); ad-hoc signing works for local Apple Silicon runs but users must whitelist the app. App Store distribution requires App Sandbox entitlements and a provisioning profile — the macOS-first MVP should target direct distribution, which also keeps direct Obsidian vault writes simple [20][21][22].
- **Toolchain blockers to fix before implementation:**
  1. Local `cargo` is broken: `/opt/homebrew/bin/cargo` links `libgit2` 1.9.7_2 which requires `/opt/homebrew/opt/llhttp/lib/libllhttp.9.4.dylib`, while Homebrew has `llhttp` 9.5.0 installed. `cargo --version` dies in dyld. `rustup` is not installed (Homebrew rustc 1.100.1 works). Recommend repairing Homebrew `libgit2`/`llhttp` and/or adopting rustup per Tauri prerequisites [8].
  2. Local Node v25.9.0 is **EOL (ended 2026-03-31)** and does not satisfy the latest Vitest 5 engines (`^22.12.0 || ^24.0.0 || >=26.0.0`); Node's own guidance is to use Active/Maintenance LTS (Node 26 "Lithium" or 24 "Krypton") [41][44]. Vite 8 and pdfjs-dist 6.5 accept Node 25, but the toolchain should be pinned to Node 26 LTS (or 24 LTS).
  3. `@tauri-apps/cli` is not installed yet; add it as a devDependency (`pnpm tauri ...`).

---

## 2. Tauri 2 core model, plugins, and capabilities

### 2.1 Commands, events, channels, and state

- Commands are Rust functions annotated with `#[tauri::command]`, registered once via a single `tauri::generate_handler![...]` call, invoked from the frontend with `invoke('name', { camelCaseArgs })` from `@tauri-apps/api/core`. Arguments must implement `serde::Deserialize`; return values (including errors) must implement `serde::Serialize` [3].
- Return raw binary data with `tauri::ipc::Response::new(bytes)` instead of a `Serialize` type to avoid JSON serialization overhead for large payloads such as files [3].
- **Async commands:** async commands run on a separate async task; commands without `async` run on the main thread unless declared `#[tauri::command(async)]`. Borrowed arguments such as `&str` and `State<'_, T>` require owned types or returning `Result<T, E>` [3]. Any command that does blocking SQLite/file work must be `async` + `spawn_blocking` (or `#[tauri::command(async)]`) so it never blocks the UI thread [3].
- **Events vs channels:** events are simple, async, untyped JSON and explicitly not designed for low latency/high throughput; channels (`tauri::ipc::Channel<T>`) are the recommended mechanism for streaming data such as streamed HTTP responses, and webview-specific `emit_to`/`listen` are available for small targeted notifications [3][4].
- **Errors:** use a `thiserror` error type with a custom `Serialize` producing a tagged, camelCase discriminated union so the TypeScript side can switch on `kind` [3]. `thiserror` 2.0.21 is MIT OR Apache-2.0 [44].
- **State:** `app.manage(...)` + `tauri::State<T>` (or `Manager::state()`); `State<'_, Mutex<T>>` for interior mutability; Tauri already wraps state in `Arc`. A mismatched state type is a runtime error, not a compile error — use type aliases [5].

### 2.2 Capabilities and permissions

- Capabilities live in `src-tauri/capabilities/*.json|toml`; they define which permissions are granted to which windows/webviews. All files in the directory are enabled by default unless `app.security.capabilities` explicitly selects identifiers. Capabilities can specify `platforms` (`linux`, `macOS`, `windows`, `iOS`, `android`) and `remote.urls` for remote content [1].
- Permissions are `<plugin>:default` or `<plugin>:<command>` identifiers; scopes can restrict paths/URLs and `deny` beats `allow`. A permission without a scope allows no paths for scoped commands (e.g. `fs:allow-exists` alone fails with `forbidden path`; you need `{ "identifier": "fs:allow-exists", "allow": [{ "path": "$APPDATA/*" }] }`) [2][13].
- **Custom commands registered with `invoke_handler` are allowed for all windows/webviews by default.** Restricting them requires `tauri_build::AppManifest::new().commands(&[...])` in `build.rs` [1]. The practical implication: app-specific commands are the attack surface, so validate arguments, keep them typed, and don't expose a generic "run SQL" or "read arbitrary path" command.
- Capability examples and plugin defaults:
  - `dialog:default` grants all dialog types (`allow-message`, `allow-save`, `allow-open`) [14].
  - `fs:default` grants read access to app-specific directories (`AppConfig`, `AppData`, `AppLocalData`, `AppCache`, `AppLog`) and allows creating those dirs; broader paths need explicit scopes [13].
  - `sql:default` grants `allow-load`, `allow-select`, `allow-close`; writes need `sql:allow-execute` [12].
  - `http:default` enables fetch commands but allows **no origins** until scopes are added [16].
  - `store:default` enables all store operations by default [15].
  - `stronghold:default` enables non-destructive operations by default [17].
  - `updater:default` enables check/download/install from the frontend [18].
  - `log:default` enables the log command [19].

### 2.3 Plugin-by-plugin assessment for this app

| Plugin | Current version (2026-12-19) | What it does | Recommendation for MVP |
|---|---|---|---|
| `dialog` | 2.9.0 (Rust MSRV 1.94) [44] | Native open/save/folder pickers and message dialogs from JS or Rust; returns filesystem paths on desktop [14] | **Use.** Import PDF picker, Obsidian vault folder picker, confirm/message dialogs. Either call from frontend (`open`) then invoke an import command, or drive from Rust. |
| `log` | 2.10.2 (MSRV 1.90) [44] | Logging facade with stdout + log-directory file target (macOS `~/Library/Logs/<identifier>`) [19] | **Use** in Rust for app/provider/Obsidian errors. Frontend can optionally forward console logs via `log:default`. |
| `store` | 2.5.1 (MSRV 1.90) [44] | Persistent JSON key-value file, `LazyStore`, debounced autosave [15] | **Optional.** Acceptable for window/UI preferences, but settings can live in SQLite's `settings` table. Never store API keys in plaintext here. |
| `sql` | 2.7.0 (MSRV 1.94) [44] | Frontend SQL access via sqlx; migrations defined in Rust; path relative to `BaseDirectory::AppConfig` [12][25] | **Do not expose to frontend.** SQLite still used, but owned by Rust (see §3). |
| `fs` | 2.8.0 (MSRV 1.94) [44] | JS file/dir APIs with scope enforcement; Rust side only adjusts permissions — use `std::fs`/`tokio::fs` in Rust [13] | **Skip** for frontend; Rust does all managed-library/PDF/Obsidian I/O. (The crate may be a transitive dependency of `dialog`/`persisted-scope`, but grant no `fs:` capability.) |
| `http` | 2.10.0 (MSRV 1.94) [44] | JS `fetch` through reqwest, or Rust re-export of `reqwest` [16] | **Skip** as a capability; use `reqwest` directly in Rust (or its re-export) for OpenAI/Anthropic/Ollama calls, keeping API keys and provider logic out of the webview. |
| `stronghold` | 2.4.0 (MSRV 1.90) [44] | IOTA Stronghold encrypted secret vault; requires a password hash function and vault password UX; docs recommend a `scrypt` opt-level override due to an upstream bug [17] | **Defer to ticket 03.** If 03 chooses Keychain via `keyring` crate (4.2.0, MIT OR Apache-2.0 [44]), no stronghold plugin is needed. Do not grant stronghold if unused. |
| `updater` | 2.14.1 (MSRV 1.90) [44] | Signed auto-updates from static JSON or dynamic server; update signatures cannot be disabled; requires HTTPS endpoints in production [18] | **Post-MVP** (map lists distribution/CI out of scope for MVP). If added, expose `updater:default` and `process` for relaunch. |
| `persisted-scope` | 2.5.0 [44] | Persists runtime-selected fs/asset scopes across restarts [10] | Not needed if Rust owns all file I/O (Rust bypasses fs scopes). Only relevant if frontend fs/asset protocol is used. |

Other core/plugin notes:
- Tauri's `core:default` bundles default permissions of the core modules (path, event, window, app, etc.); configure `core:path:default`, `core:event:default`, `core:window:default`, `core:app:default` explicitly in the main capability [1].
- `tauri-plugin-http` requires the frontend `unsafe-headers` feature for forbidden request headers (e.g. some auth headers) and has proxy options; another reason to call providers from Rust [16].
- Tauri's dialog API returns plain paths on Linux/Windows/macOS and URIs on mobile; desktop code can treat the result as a path [14].

### 2.4 Recommended Rust/TypeScript boundary

Tauri's security documentation separates the privileged Rust core/plugins from the unprivileged webview; all cross-boundary data should be explicit and validated [23].

**Rust owns:**
- SQLite connection, migrations, all queries/transactions, backup/restore.
- Managed library filesystem operations: copy imported PDF into app data, compute content hash, delete/replace files, read PDF bytes.
- Obsidian vault writer: Markdown rendering, frontmatter, atomic writes (write temp file + rename), conflict/status reporting.
- Provider abstraction: HTTP clients, streaming, retries/rate limiting, prompt construction, API key retrieval.
- Translation cache writes, AI thread/message persistence, PDF metadata extraction.
- Logging and structured error mapping.

**TypeScript/webview owns:**
- PDF.js loading/rendering, canvas/text layer, selection→block anchoring, overlay layout modes (original/translated/bilingual), highlight overlays, zoom/scroll.
- UI shell (library, reader, settings, AI panel), ephemeral UI state, keyboard shortcuts, i18n.
- Calling typed commands and consuming `Channel` streams; no direct network or filesystem access.

**IPC pattern:**
- Typed command modules grouped by domain (library, reader/annotations, translation, AI, obsidian, settings), each with explicit `Result<T, AppError>`.
- Streaming translation/AI output over `Channel<TranslationEvent>` / `Channel<AiEvent>` (ordered, high-throughput) rather than events [3][4].
- Small status broadcasts (e.g. sync state) via `emit_to("main", ...)` [4].
- Return PDF bytes using `tauri::ipc::Response` [3]; avoid base64-in-JSON.
- Keep an `api.ts` wrapper on the TS side; share DTO types by hand or via a codegen step (not required for MVP).

---

## 3. SQLite persistence, migrations, and PDF storage

### 3.1 Options compared

| Approach | How it works | Pros | Cons / risks |
|---|---|---|---|
| **Rust `rusqlite` 0.44 + `rusqlite_migration` 2.9** (recommended) | Sync SQLite bindings in Rust; `bundled` compiles SQLite 3.55.0 from source; `backup` feature exposes online backup API; `rusqlite_migration` tracks schema via `user_version` and applies migrations atomically [26][27][44] | Simple, mature, MIT/Apache-2.0, no async/runtime coupling, bundled modern SQLite (includes post-3.51.3 WAL-reset bug fix [31]), typed transactions, online backup [29]; DB never exposed to webview | Blocking API — wrap in `Mutex<Connection>` or `spawn_blocking` and never call from the main thread [3]; single writer (fine for single-user desktop, WAL gives concurrent readers [31]) |
| **Rust `sqlx` 0.9.1 (sqlite + runtime-tokio)** | Async SQL toolkit with pooling, transactions/savepoints, `sqlx::migrate!` embedded migrations, optional compile-time checked `query!` macros [28][44] | Fits Tauri's Tokio-based async runtime and parallel streaming tasks; `SqlitePool`; embedded migration macros [28] | Async command ergonomics; `query!` macros need `DATABASE_URL` at build time (or offline `.sqlx` cache) — runtime `sqlx::query`/`query_as` avoids this [28]; larger compile dependency; MSRV 1.94 [44] |
| **`tauri-plugin-sql` 2.7.0 from frontend** | sqlx-backed plugin; JS `Database.load('sqlite:test.db')`, `execute`, `select`; path relative to `AppConfig`; migrations in Rust builder [12][25] | Fastest to wire for a simple UI-owned DB; official plugin; supports preload/migrations [12] | Exposes arbitrary SQL to the webview; writes require `sql:allow-execute` [12]; no JS transaction API (only `load`/`execute`/`select`/`close` commands in plugin source [25]); schema owned in Rust anyway; backend tasks (translation/AI/Obsidian) need DB access in Rust too; `AppConfig` path is not necessarily where you want the library DB [12][25] |

**Recommendation:** Rust-owned SQLite with `rusqlite` (`bundled`, `backup`) + `rusqlite_migration`. If the implementation wants a connection pool and async queries sharing the Tokio runtime, `sqlx` is equally acceptable — the important architectural rule is that **the frontend never holds SQL or a DB handle**; only Tauri commands touch persistence.

Why not `tauri-plugin-sql` for the MVP: the plugin's default SQLite permissions allow `load`/`select`/`close`, and writes require `sql:allow-execute` which grants the webview the ability to run arbitrary SQL statements [12][25]. The plugin's Rust API does expose `DbInstances` state so Rust code can reach the pools [25], but the only reason to use it would be frontend queries; a Rust-owned connection is simpler and keeps a single trust boundary. If a quick prototype needs JS SQL, the plugin is the fastest path, but it should not survive into ticket 12's locked architecture.

### 3.2 Connection and concurrency settings

Recommended pragmas on open (mirroring SQLite guidance):
- `PRAGMA journal_mode = WAL;` — persistent, allows readers concurrent with a writer, one writer at a time; sidecar `-wal` and `-shm` files exist while open [31].
- `PRAGMA foreign_keys = ON;` — enforce FK integrity.
- `PRAGMA synchronous = NORMAL;` — good balance in WAL mode; `FULL` if maximum durability is desired (SQLite notes NORMAL omits sync on commit but checkpoints sync) [31].
- `PRAGMA busy_timeout = 5000;` — handle transient `SQLITE_BUSY` [31].
- Use **bundled SQLite ≥ 3.51.3** because of the WAL-reset corruption bug fixed 2026-03-13; `rusqlite` 0.44's `bundled` feature ships SQLite 3.55.0 [26][31]. Do not link the system SQLite.
- Multi-statement writes (importing a paper + row; creating highlight + note; saving AI thread + messages; schema migration) must run in explicit transactions.
- With `rusqlite`, hold `Mutex<Connection>` in managed state, or better use `tauri::async_runtime::spawn_blocking` with a dedicated connection/thread; declare commands async or `#[tauri::command(async)]` [3][5]. With `sqlx`, use `SqlitePool` with a small max-connections count (SQLite still has one writer) [28].

### 3.3 Migrations

- With `rusqlite_migration`: define `const MIGRATIONS: &[M<'_>] = &[M::up("CREATE TABLE ..."), ...]`, embed SQL via `include_str!`, run `Migrations::to_latest(&mut conn)` on startup, keep `Migrations::validate()` in tests, and optionally snapshot migrations with `insta` [27]. `user_version` is the version counter — do not let other code mutate it [27].
- With `sqlx`: `sqlx::migrate!("./migrations").run(&pool)` embeds ordered migration files into the binary and tracks applied versions in a `_sqlx_migrations` table [28].
- `tauri-plugin-sql` similarly uses sqlx migrations and requires unique ascending versions and idempotent SQL; migrations run in a transaction and roll back on failure [12].
- Rules for ticket 11: append-only migration list; never edit shipped migrations; each migration is transactional; back up `library.db` before running migrations on startup if the schema version advances (or rely on SQLite transaction rollback, but a file backup is cheap insurance); keep `PRAGMA user_version`/migration bookkeeping exclusively to the migration library [12][27][31].

### 3.4 App data directory and PDF storage layout

- `appDataDir()` resolves to `${dataDir}/${bundleIdentifier}` where `bundleIdentifier` is `tauri.conf.json > identifier` [24]. `dataDir()` resolves to `$HOME/Library/Application Support` on macOS, `{FOLDERID_RoamingAppData}` on Windows, and `$XDG_DATA_HOME` or `$HOME/.local/share` on Linux [24]. So on this Mac the managed library root is `~/Library/Application Support/<identifier>/`.
- `appCacheDir()` resolves to `${cacheDir}/${bundleIdentifier}` (macOS `~/Library/Caches/<identifier>`) and is the right place for regenerable derivations [24].
- `appConfigDir()` on macOS also resolves to `$HOME/Library/Application Support` (same base as data); Windows differs (`FOUNDID_RoamingAppData` for both config/data; local data is `FOLDERID_LocalAppData`) [24]. Use `app_data_dir()` explicitly for the library, and do not rely on config/local-data being the same across platforms.
- Rust resolves this via `app.path().app_data_dir()` (`tauri::Manager`/`PathResolver`), creating it with `std::fs::create_dir_all` before opening SQLite [3][5].

**Suggested concrete layout (for ticket 11 to finalize):**

```text
<appDataDir>/                         # macOS: ~/Library/Application Support/<identifier>/
  library.db                          # SQLite (papers, files, progress, highlights, notes,
                                      # translation_cache, ai_threads, ai_messages, settings)
  library/
    pdfs/
      <paper-id>.pdf                  # copied on import, immutable once stored
  backups/                            # optional user-triggered exports (db snapshot + pdfs)
<appCacheDir>/                        # macOS: ~/Library/Caches/<identifier>/
  text/                               # extracted page text blocks (regenerable, keyed by file hash)
  thumbs/                             # cover thumbnails (regenerable)
```

- Store **relative** paths in SQLite (`library/pdfs/<paper-id>.pdf`) and resolve them against `app_data_dir()` at runtime so the data directory can be moved/backed up and the app is cross-platform [24].
- Identify PDFs by content hash (SHA-256 of file bytes) for dedup/re-import detection; use a stable UUID/ULID as the paper ID or the content hash itself. Ticket 11 decides exact schema.
- Import flow: native dialog returns a source path [14] → Rust command validates `.pdf`, computes hash, copies bytes into `library/pdfs/`, inserts row in a transaction, and reports duplicate if hash exists. Never let the frontend pass arbitrary destination paths to Rust commands.
- Deletion: remove DB rows (cascade highlights/notes/threads) and delete the PDF; settings can offer cache cleanup for `appCacheDir` and `translation_cache`.

### 3.5 Backup and restore implications

- SQLite's Online Backup API copies a live database to a destination as a consistent snapshot and allows concurrent readers/writers; `VACUUM INTO 'file'` creates a minimal, fully checkpointed copy of a live database (target file must not exist), and is explicitly documented as an alternative backup technique [29][30].
- WAL mode adds `-wal` and `-shm` sidecar files; the WAL file is part of persistent state and must be kept with the database if copied/moved manually, otherwise committed transactions can be lost or the DB corrupted [31]. Never copy only `library.db` while the app is running.
- Recommended backup design: `export_backup(dest)` Rust command runs `VACUUM INTO` (or `rusqlite::backup::Backup` if incremental progress is wanted [26][29]) into a temp file, then zips/copies that snapshot together with `library/pdfs/`. Restore imports the snapshot + PDFs into app data while the app is closed or into a staging dir, validates integrity (`PRAGMA integrity_check`) and reopens. Include schema/migration version checks on restore.
- `rusqlite`'s `backup` Cargo feature exposes the online backup module [26]; no encrypted DB is planned, so the encrypted-DB limitation does not apply (SQLite backup API works normally for plain DBs).

---

## 4. Frontend framework tradeoff (heavy PDF.js canvas/text-layer overlay UI)

### 4.1 What the UI actually demands

- Tauri is frontend-agnostic; it acts as a static web host (SPA/SSG/MPA, no SSR) and officially recommends Vite for SPA frameworks such as React, Vue, Svelte, and Solid [6][7].
- PDF.js rendering is inherently imperative: create a canvas, `page.getViewport()`, draw at `devicePixelRatio` scaling, and build an invisible text layer over the canvas for selection [32]. `getPage().getTextContent()` exposes `TextItem`s with `transform`, `width`, `height`, `fontName`, `str` for paragraph/block reconstruction and highlight anchoring [33].
- The reader therefore needs: a stable canvas mount point, imperative page render/cancel lifecycle, zoom/rotation transforms, an absolutely positioned text layer, an overlay layer for translated text and highlights, and high-frequency scroll/resize updates. Framework renders must not recreate canvases or PDF document objects.

### 4.2 Framework comparison

| Framework | Current version (2026-12-19) | Rendering model | Fit for this app | Risks |
|---|---|---|---|---|
| **React 19** (recommended) | 19.3.1 / react-dom 19.3.1, MIT [44] | Renders components on state updates, commits minimal DOM changes; refs (`useRef`) hold mutable values and DOM nodes without triggering re-renders; StrictMode dev runs components twice [35][36] | Largest ecosystem (UI libraries, testing, accessibility patterns, AI-agent familiarity); JSX/TS; `useRef`/`useEffect` map directly to mounting PDF.js and cleanup | Re-render model: keep PDF.js document/page/render tasks in refs/external store, not state; overlay must not cause parent re-renders; React 19 StrictMode effect double-mount requires idempotent loading/destroy [35][36] |
| **Svelte 5** | 5.61.1, MIT; Node >=18 [44] | Compiler turns declarative components into JS; `$state` runes give deeply reactive state proxies with granular updates; `$state.raw` for large non-proxied objects [37][38] | Lean runtime and small bundle; runes make fine-grained overlay/state updates ergonomic; good fit for a performance-sensitive reader UI | Smaller ecosystem than React; Svelte 5 runes migration/idioms; PDF.js integration is equally imperative; fewer ready-made complex UI kits |
| **Solid 2.0** | 2.0.5, MIT; Node >=22.12 [44] | Signals and stores; components run once, no virtual DOM; updates only reactive expressions that read changed signals; writes batched into a microtask [39][40] | Excellent raw update granularity; JSX/TS familiar to React devs; Vite plugin [39] | 2.0 is a new major with migration guide from 1.x and smaller ecosystem/library pool [39]; team familiarity risk; not worth it for MVP |

**Recommendation for ticket 12:** **React 19 + TypeScript + Vite 8**. It maximizes ecosystem leverage for library/reader/AI panels, testing, and agent familiarity, and the heavy PDF.js part is imperative anyway — isolate it in a `PdfViewer` component that owns the PDF.js loading task, page render tasks, and overlay DOM outside React's render loop. If the team strongly prefers a smaller runtime, Svelte 5 is the fallback; do not choose Solid 2.0 for the MVP.

### 4.3 Code splitting, assets, and state management

- Vite 8 is current (8.4.4, MIT, engines `^20.19.0 || >=22.12.0`); Tauri's Vite guide is written for Vite 8 and configures `clearScreen: false`, fixed dev port/strictPort, ignores `src-tauri`, `envPrefix: ['VITE_', 'TAURI_ENV_']`, and build target `chrome105` on Windows / `safari13` elsewhere [7][44].
- **Code splitting:** dynamic `import()` splits chunks automatically and Vite preloads shared chunks; `import.meta.glob` lazy-loads by default [34]. Lazy-load the reader route (PDF.js, overlay, AI panel) so library/settings startup stays light; lazy-load heavy markdown/editor deps only when needed.
- **Workers:** Vite recommends `new Worker(new URL('./worker.js', import.meta.url))` (supports `{ type: 'module' }`), or `?worker` imports emitted as separate chunks; worker detection requires `new URL()` directly inside `new Worker(...)` [34]. Use a project-owned PDF.js worker entry with `pdfjs-dist` (currently 6.5.438, Apache-2.0, Node engines `>=22.13.0 || >=24` [44]) rather than a raw URL asset so Vite processes it and CSP/asset paths work [34].
- **PDF.js resources:** pass `cMapUrl`/`cMapPacked`, `standardFontDataUrl`, `wasmUrl` (and optionally `iccUrl`) to `getDocument`; these directories ship with `pdfjs-dist` and must be copied/served as static assets since Vite only emits assets visible at build time [7][33]. `useWasm` defaults to true; if PDF.js WebAssembly decoding is used, CSP needs `'wasm-unsafe-eval'` in `script-src` [11][33].
- **State management:** keep ephemeral reader state (zoom, scroll position, current page, selection draft, mode toggle) local and imperative where it drives canvas/DOM; put shared cross-panel state in a small store — Zustand 5.1.0 (MIT [44]) is a good fit for React and works outside React components (imperative PDF.js callbacks can call `store.getState()`/`setState` without forcing React renders). Persisted domain state (library, annotations, caches, threads) goes through Rust commands into SQLite; do not mirror the whole DB in frontend state. Use TanStack Query only if async cache/invalidation helps (not required for MVP).
- **Overlay architecture (ticket 06 input):** one page container per visible page; canvas canvas scaled by `devicePixelRatio`; text layer and translation/highlight layers share the viewport coordinate system and are updated via CSS transform on zoom/scroll; React renders only semantic overlays/controls keyed by stable block/highlight IDs. Reconstruct blocks from `getTextContent()` (`transform`, `width`, `height`) and store anchor rects normalized to page coordinates [33].
- **TypeScript:** Vite transpiles TS without type-checking; run `tsc --noEmit` in build/CI [34]. Current TypeScript 7.1.2 is Apache-2.0 [44].

---

## 5. macOS WKWebView constraints, CSP, and cross-platform readiness

### 5.1 WKWebView

- Tauri uses the system WebKit webview on macOS (`WKWebView`) and Linux (`webkit2gtk`); Windows uses WebView2 (Chromium). On macOS the webview comes with the OS and updates only with OS updates, so supporting older macOS versions also freezes the WebKit feature surface unless you require a newer `minimumSystemVersion` [9][21].
- WKWebView does not expose many engine settings; a long-standing Tauri issue reports `requestAnimationFrame` capped around 60 fps on macOS (even on ProMotion displays), with WebKit maintainers unable to expose a setting; scrolling/CSS transitions may still run at native refresh rates [43]. Design reader interactions to be smooth at 60 fps and verify on macOS 27 rather than assuming 120 Hz.
- Safari experimental features cannot be enabled in WKWebView [43]. Avoid Chromium-only APIs; test overlays, selection, and canvas behavior in the actual Tauri app, not just a browser.
- Tauri's CSP is disabled unless configured; when set, Tauri hashes bundled local scripts and uses nonces, so configure CSP for what the app actually uses (e.g. `asset:` and `http://asset.localhost` for asset protocol, `ipc: http://ipc.localhost` for connect-src, `blob:`/`data:` for PDF.js/worker/images as needed, plus `'wasm-unsafe-eval'` for PDF.js wasm) [11].
- **Asset protocol caveat:** `convertFileSrc`/asset protocol requires `app.security.assetProtocol.enable = true` and matching `scope` (`$APPDATA/...`); runtime-picked paths may need `persisted-scope` [10]. A Tauri issue reported missing `Content-Range` headers on `fetch`/XHR for asset and HTTP protocols, which broke PDF.js range requests; it was fixed by exposing `content-range` via CORS headers (PR #11374, Oct 2024), though a later comment reports local media range headers still missing in some setups [42]. To avoid depending on range-request behavior, read the PDF in Rust and pass bytes to `getDocument({ data })` [3][33]. Note that PDF.js transfers TypedArrays to the worker thread and takes ownership — keep a copy or re-fetch if the buffer is needed again [33].
- Native file/folder selection should go through the `dialog` plugin rather than web `<input type=file>` or File System Access APIs; desktop dialogs return plain paths [14].
- App Sandbox: if distributed through the Mac App Store, the app must include `com.apple.security.app-sandbox` entitlements and provisioning profile [22]. Direct-distribution (notarized `.app`/DMG) apps are not sandboxed, so Rust-side direct writes to a user-selected Obsidian vault folder work with normal filesystem permissions. Sandboxing would require security-scoped bookmarks/user-selected file entitlements for vault access; that is an App Store concern, not MVP.

### 5.2 Cross-platform readiness

- Tauri prerequisites: macOS 10.15+ with Xcode, Windows with MSVC Build Tools + WebView2 (preinstalled on Win 11/10 1803+), Linux with `libwebkit2gtk-4.1-dev` and related packages [8].
- Webview engine differences: macOS/Linux WebKit vs Windows Chromium [9]; keep canvas/overlay code standard-compliant and test WebKit-first (macOS target), then Chromium/WebKitGTK. Linux WebKitGTK versions track the distro and may lag [9].
- Data paths differ per OS; resolve with Tauri path APIs at runtime, never hardcode `~/Library/...` [24]. App identifier forms the app data folder name on every platform [24].
- Obsidian vault path is user-configured; don't assume a macOS Documents path. Use dialog folder picker [14].
- Capabilities support `platforms: ["macOS", "windows", "linux"]` if any platform-specific permission is added later [1].
- Keep platform-specific code (e.g. macOS menu/dock behaviors, Keychain vs Windows Credential Manager, file-open events) behind small Rust modules; share the provider, DB, Obsidian writer, and command contracts.
- Packaging: Tauri builds `.app`/`.dmg` on macOS, MSI/NSIS on Windows, AppImage/deb/rpm on Linux; updater artifacts are per-platform [18][21].

---

## 6. macOS packaging, signing, and notarization basics

- **Bundle:** `pnpm tauri build --bundles app` (or default DMG) produces `<productName>.app` containing `Contents/Info.plist`, `MacOS/<binary>`, `Resources/`, `_CodeSignature/`, `Frameworks/`, etc. [21]. Tauri auto-generates identifier, version, minimum system version; custom `src-tauri/Info.plist` keys merge over defaults; default `minimumSystemVersion` is macOS 10.13 — raise it if you rely on newer APIs [21].
- **Developer account:** code signing requires an Apple Developer account (paid $99/year), or a free account for local testing only; free accounts cannot notarize and Gatekeeper still warns on other machines [20].
- **Certificate:** `Developer ID Application` to ship outside the App Store; `Apple Distribution` for App Store. Create a CSR, upload in Certificates/IDs/Profiles, download `.cer` into the login keychain; find identity with `security find-identity -v -p codesigning` [20].
- **Signing config:** set `bundle.macOS.signingIdentity` in `tauri.conf.json` or `APPLE_SIGNING_IDENTITY` env var; CI exports `.p12` to `APPLE_CERTIFICATE` + `APPLE_CERTIFICATE_PASSWORD` [20].
- **Notarization:** required with Developer ID Application. Tauri authenticates via App Store Connect API key (`APPLE_API_ISSUER`, `APPLE_API_KEY`, `APPLE_API_KEY_PATH`) or Apple ID credentials; rerun `tauri build --bundles dmg` (optionally `--skip-stapling` for an initial pass) [20].
- **Ad-hoc signing:** `"signingIdentity": "-"` produces an ad-hoc signature suitable for local Apple Silicon use; macOS will still require the user to allow the app in Privacy & Security (not suitable for broad distribution) [20].
- **Local MVP build:** running from `target/release/bundle/macos/<app>.app` or `tauri dev` on the user's own machine needs no Developer ID; for sharing later, budget for Developer ID + notarization.
- **App Store (later):** requires enrollment, App Sandbox entitlement, provisioning profile (`embedded.provisionprofile`), `.pkg` signed with Mac Installer Distribution certificate, `altool` upload, and category/`ITSAppUsesNonExemptEncryption` declarations [22]. This adds sandbox constraints for Obsidian vault writes — keep the MVP direct-distribution.
- **Updater (later):** generate signing keys via `tauri signer generate`, set `bundle.createUpdaterArtifacts: true`, configure `plugins.updater.pubkey` + HTTPS `endpoints`, set `TAURI_SIGNING_PRIVATE_KEY` (and optional password) at build time; update signatures cannot be disabled [18]. Not needed for MVP.

---

## 7. Licensing

All recommended dependencies are permissive (MIT and/or Apache-2.0), compatible with a dual `MIT OR Apache-2.0` repository license posture. Avoid AGPL (e.g., MuPDF, covered in ticket 01) and GPL build/runtime dependencies.

| Dependency | Version (2026-12-19) | License | Source |
|---|---|---|---|
| Tauri (`tauri`, `tauri-build`, `@tauri-apps/api`, CLI) | 2.13.1 / 2.8.1 / 2.13.0 / 2.13.1 | Apache-2.0 OR MIT | crates.io/npm metadata [44]; plugins workspace SPDX |
| Tauri official plugins (dialog, log, store, sql, fs, http, stronghold, updater, process, persisted-scope) | see §2.3 | Apache-2.0 OR MIT | crates.io/npm [44]; plugin SQL SPDX declares both [45] |
| `rusqlite` (and bundled SQLite) | 0.44.0 / SQLite 3.55.0 | MIT / SQLite public domain | rusqlite README [26][44] |
| `rusqlite_migration` | 2.9.0 | Apache-2.0 | crates.io metadata [44] |
| `sqlx` (alternative) | 0.9.1 | MIT OR Apache-2.0 | sqlx README [28][44] |
| `reqwest` | 0.13.5 | MIT OR Apache-2.0 | crates.io [44] |
| `tokio` | 1.54.2 | MIT | crates.io [44] |
| `thiserror` / `serde` | 2.0.21 / 1.0.230 | MIT OR Apache-2.0 | crates.io [44] |
| `keyring` (only if chosen by ticket 03) | 4.2.0 | MIT OR Apache-2.0 | crates.io [44] |
| PDF.js (`pdfjs-dist`) | 6.5.438 | Apache-2.0 | npm metadata/PDF.js docs [32][44] |
| React / react-dom | 19.3.1 | MIT | npm [44] |
| Svelte / Solid | 5.61.1 / 2.0.5 | MIT | npm/docs [37][39][44] |
| Vite | 8.4.4 | MIT | npm/docs [34][44] |
| Zustand | 5.1.0 | MIT | npm [44] |
| TypeScript / Playwright | 7.1.2 / 1.66.1 | Apache-2.0 | npm [44] |
| Vitest | 5.1.2 | MIT | npm [44] |

Vite can emit a license file for bundled frontend dependencies via `build.license: true` (writes `.vite/license.md`) [34]. Use `cargo-about`/license checks for Rust dependencies in CI later; keep the dependency allowlist to MIT/Apache-2.0/BSD/ISC/public-domain.

---

## 8. Local toolchain compatibility (checked 2026-12-19)

| Tool / component | Local state | Requirement / latest | Compatibility |
|---|---|---|---|
| macOS | 27.0.1 (build 26A434), arm64 | Tauri requires macOS 10.15+ and Xcode [8] | OK |
| Xcode | 27.3 (27C47) | Required by Tauri macOS builds [8] | OK |
| Node.js | **v25.9.0** | Node release page: v25 is **EOL** (last update 2026-03-31); v26 "Lithium" is Active LTS, v24 "Krypton" is Maintenance LTS; production apps should use Active/Maintenance LTS [41] | Vite 8 accepts `^20.19.0 || >=22.12.0`; pdfjs-dist 6.5 requires `>=22.13.0 || >=24`; Solid 2 requires `>=22.12.0`; **Vitest 5.1.2 requires `^22.12.0 || ^24.0.0 || >=26.0.0` — Node 25 does not satisfy it** [44]. Pin/use Node 26 LTS (or 24 LTS) via `.nvmrc`/version manager. |
| pnpm | 11.25.0 | Tauri docs show pnpm/bun/npm/yarn tabs; use `pnpm tauri ...` | OK — recommended package manager (single lockfile) |
| bun | 1.3.6 | Tauri docs list bun as alternative [12][14] | OK if desired, but don't mix package managers |
| Rust | rustc 1.100.1 (Homebrew, 2026-11-25) | Tauri 2.13.1 MSRV 1.92; plugins MSRV 1.90–1.94 (sql/dialog/fs/http/persisted-scope require 1.94); sqlx 0.9.1 MSRV 1.94; rusqlite 0.44 MSRV 1.89; rusqlite_migration 2.9 MSRV 1.89 [44] | rustc version OK |
| Cargo | **Broken at runtime**: `/opt/homebrew/bin/cargo` links `libgit2.1.9.7.dylib` (from `libgit2` 1.9.7_2) which requires `/opt/homebrew/opt/llhttp/lib/libllhttp.9.4.dylib`, but installed `llhttp` is 9.5.0; `cargo --version` aborts with dyld error. No `rustup`; cargo installed via Homebrew. | Tauri prerequisites recommend rustup (`rustup` manages toolchain + targets) [8] | **Fix before implementation**: `brew reinstall libgit2` (or reinstall matching llhttp) and/or migrate to rustup stable; verify `cargo --version` and `rustc --version`. |
| Tauri CLI | Not installed globally (`tauri`/`cargo-tauri` absent) | `@tauri-apps/cli` 2.13.1 as devDependency [44] | Install via `pnpm add -D @tauri-apps/cli` |
| Python | 3.10.18 | Not needed for MVP (Node/Rust only) | OK |

Additional build notes:
- Tauri 2 plugin docs all state "requires Rust 1.94"; local rustc 1.100.1 exceeds it [44].
- For universal macOS binaries later, rustup targets `x86_64-apple-darwin` + `aarch64-apple-darwin` are needed; local machine is arm64 so default build is `aarch64-apple-darwin` [22].
- `pnpm install` will fetch `@tauri-apps/cli` prebuilt binary; no global install needed.

---

## 9. Recommended stack for tickets 06, 11, and 12

### Ticket 06 — Reader UX prototype constraints

- Build the prototype as a **React 19 + TypeScript + Vite 8** SPA (or Svelte 5 if the team chooses it), with PDF.js in a single imperative `PdfViewer` component; never put PDF.js page/document/render objects into React state [33][35].
- Render pages on `<canvas>` at `devicePixelRatio` scale and layer an invisible PDF.js text layer for selection on top; use an overlay layer in page coordinates for translation blocks and highlight rectangles; update zoom/scroll with CSS transforms rather than re-rendering React trees [32][33].
- Design 60 fps-safe interactions (page virtualization, cancel in-flight render tasks on scroll/zoom, lazy render visible pages); do not depend on 120 Hz `requestAnimationFrame` on WKWebView [43].
- Use native `dialog` picker for import/Obsidian folder; show translation states (queued/streaming/translated/error) driven by `Channel` events from Rust and cached translations from SQLite [3][14].
- Keep the AI panel and Obsidian sync status as ordinary React UI; translation/highlight overlays are positioned DOM/canvas layers driven by an external store (Zustand or equivalent) so high-frequency updates don't re-render the shell.
- Feature/behavior states for original/translated/bilingual toggle and overflow fallbacks stay in the UI layer; providers/network remain Rust-side.

### Ticket 11 — Library & data model

- App-managed library root: `app.path().app_data_dir()` (`~/Library/Application Support/<identifier>/` on macOS) [24].
- SQLite file `library.db` opened by Rust with `rusqlite` (`bundled`, `backup`) + `rusqlite_migration`; pragmas `journal_mode=WAL`, `foreign_keys=ON`, `synchronous=NORMAL`, `busy_timeout=5000` [26][27][31].
- Store PDFs under `library/pdfs/<paper-id>.pdf` as immutable copies; relative paths in DB; content hash for dedup/re-import; cache derivations (text blocks, thumbnails) in `appCacheDir` [24].
- Tables for papers, files, reading progress, highlights, highlight notes, translation cache (keyed by PDF content hash + block + provider/model + target lang), AI threads/messages, settings; all multi-row writes transactional; schema migrations embedded and append-only [12][27].
- Settings table (or `store` plugin only for non-secret UI prefs); API keys per ticket 03's recommendation (likely macOS Keychain/`keyring` or Stronghold, not plaintext `store`) [15][17][44].
- Backup/export: `VACUUM INTO` snapshot or `rusqlite::backup` + copy `library/pdfs/`; restore validates schema version/integrity; never copy live DB without WAL sidecars [29][30][31].
- Cache cleanup command removes regenerable `appCacheDir` files and optionally evicts translation cache rows.

### Ticket 12 — Architecture & boundaries

- **Stack:** Tauri 2.13.x + Rust backend + React 19/TypeScript/Vite 8 frontend (Svelte 5 acceptable alternative); `rusqlite` bundled + `rusqlite_migration` (or `sqlx` 0.9.1 alternative); PDF.js 6.x (`pdfjs-dist`) in webview; native `dialog` + `log` plugins; no frontend fs/http/sql/stronghold capabilities; updater deferred post-MVP.
- **Capabilities:** single `default` capability for `main`: `core:default`, `dialog:default` (or narrower `dialog:allow-open`/`allow-save`/`allow-message`), `log:default` only if frontend logs; custom commands registered in `invoke_handler` and optionally allowlisted via `AppManifest::commands` [1][14][19].
- **IPC contracts:** domain-grouped Rust commands with serde DTOs and tagged `AppError`; `Channel` for streaming translation/AI; `tauri::ipc::Response` for PDF bytes; events only for small notifications; async/spawn_blocking commands for DB/file work [3][4][5].
- **Provider/Obsidian boundaries:** provider trait + implementations and Obsidian writer live in Rust modules; frontend calls commands only; API keys never cross IPC back to webview (except user input saved to secret store); Obsidian path comes from dialog/settings and all writes are atomic (temp + rename) with status results.
- **Errors/logging:** `thiserror` error enum serialized as `{ kind, message }`, `tauri-plugin-log` file target at `~/Library/Logs/<identifier>` on macOS; avoid logging secrets/PII [3][19].
- **Cross-platform:** path APIs for all directories, relative DB paths, capability `platforms` if needed, WebKit-first testing, no hardcoded macOS paths or modifier keys; macOS-first direct distribution, Linux/Windows builds later [1][8][9][24].
- **License:** repo `MIT OR Apache-2.0`; dependency allowlist MIT/Apache-2.0/BSD/ISC/public domain; avoid AGPL/GPL; generate third-party notices with Vite `build.license` and `cargo-about` later [34].

---

## 10. Risks and things to verify during implementation

1. **Cargo dyld breakage** on this machine blocks any Rust/Tauri build until Homebrew `libgit2`/`llhttp` is repaired or rustup is installed; verify `cargo --version` succeeds before starting implementation.
2. **Node 25 EOL / Vitest engine mismatch** — pin Node 26 LTS (or 24 LTS) for installs, scripts, and CI; verify `pnpm install` and `pnpm tauri build` under the chosen Node version.
3. **PDF.js 6.5 + WKWebView compatibility**: verify the selected `pdfjs-dist` build (modern vs legacy entries, worker, wasm, cMaps, standard fonts) runs in WKWebView on the minimum supported macOS; ticket 01 covers deeper PDF.js feasibility.
4. **Large PDF IPC memory**: returning whole PDF bytes via `tauri::ipc::Response` duplicates memory between Rust and WebView; PDF.js transfers ownership to its worker [33]. Test with large papers (e.g. 50–150 MB); if needed, switch to asset protocol with narrow `$APPDATA/library/pdfs/**` scope and verify range headers/CSP [10][11][42].
5. **60 fps cap on macOS WKWebView** for rAF-driven animations; design scroll/zoom around CSS transforms and measure on macOS 27 [43].
6. **Obsidian vault access**: non-sandboxed direct build can write to a user-selected folder, but macOS may still show file-access consent prompts for protected folders; test with the actual vault paths from map notes. App Sandbox/App Store would require extra entitlements/security-scoped bookmarks [22].
7. **Backup safety**: copying only `library.db` while running can lose WAL commits or corrupt the copy; use `VACUUM INTO`/backup API and include PDFs [29][30][31].
8. **Toolchain repair**: Homebrew Rust has no rustup; Tauri docs recommend rustup [8]. Decide whether to `brew reinstall libgit2` immediately or install rustup stable (1.100.1+) and clean PATH ordering.

---

## 11. Sources

All accessed 2026-12-19.

1. Tauri — Capabilities. https://v2.tauri.app/security/capabilities/
2. Tauri — Permissions. https://v2.tauri.app/security/permissions/
3. Tauri — Calling Rust from the Frontend. https://v2.tauri.app/develop/calling-rust/
4. Tauri — Calling the Frontend from Rust. https://v2.tauri.app/develop/calling-frontend/
5. Tauri — State Management. https://v2.tauri.app/develop/state-management/
6. Tauri — Frontend Configuration. https://v2.tauri.app/start/frontend/
7. Tauri — Vite (Frontend Configuration). https://v2.tauri.app/start/frontend/vite/
8. Tauri — Prerequisites. https://v2.tauri.app/start/prerequisites/
9. Tauri — Webview Versions. https://v2.tauri.app/reference/webview-versions/
10. Tauri — Asset protocol scope. https://v2.tauri.app/security/asset-protocol/
11. Tauri — Content Security Policy (CSP). https://v2.tauri.app/security/csp/
12. Tauri — SQL plugin. https://v2.tauri.app/plugin/sql/
13. Tauri — File System plugin. https://v2.tauri.app/plugin/file-system/
14. Tauri — Dialog plugin. https://v2.tauri.app/plugin/dialog/
15. Tauri — Store plugin. https://v2.tauri.app/plugin/store/
16. Tauri — HTTP Client plugin. https://v2.tauri.app/plugin/http-client/
17. Tauri — Stronghold plugin. https://v2.tauri.app/plugin/stronghold/
18. Tauri — Updater plugin. https://v2.tauri.app/plugin/updater/
19. Tauri — Logging plugin. https://v2.tauri.app/plugin/logging/
20. Tauri — macOS Code Signing. https://v2.tauri.app/distribute/sign/macos/
21. Tauri — macOS Application Bundle. https://v2.tauri.app/distribute/macos-application-bundle/
22. Tauri — App Store distribution. https://v2.tauri.app/distribute/app-store/
23. Tauri — Security overview. https://v2.tauri.app/security/
24. Tauri — JavaScript API: `path` namespace (`appDataDir`, `dataDir`, `appCacheDir`, `configDir`). https://v2.tauri.app/reference/javascript/api/namespacepath/
25. Tauri plugins-workspace — `plugins/sql/src/lib.rs` (plugin commands, migrations, `DbInstances`). https://raw.githubusercontent.com/tauri-apps/plugins-workspace/v2/plugins/sql/src/lib.rs and `plugins/sql/README.md`
26. rusqlite — crate docs and README (bundled SQLite 3.55.0, backup feature, MIT/public domain). https://docs.rs/rusqlite/latest/rusqlite/ and https://raw.githubusercontent.com/rusqlite/rusqlite/master/README.md
27. rusqlite_migration — crate docs (user_version migrations, `Migrations::to_latest`, Apache-2.0 metadata on crates.io). https://docs.rs/rusqlite_migration/latest/rusqlite_migration/
28. SQLx — crate docs and README (async, SQLite driver, `sqlx::migrate!`, MIT OR Apache-2.0). https://docs.rs/sqlx/latest/sqlx/ and https://github.com/transact-rs/sqlx/blob/main/README.md
29. SQLite — Backup API. https://sqlite.org/backup.html
30. SQLite — VACUUM (`VACUUM INTO`). https://sqlite.org/lang_vacuum.html
31. SQLite — Write-Ahead Logging. https://sqlite.org/wal.html
32. PDF.js — Examples (canvas rendering, HiDPI, text layer context). https://mozilla.github.io/pdf.js/examples/
33. PDF.js — API reference `pdfjsLib` (`getDocument` data/worker/cMapUrl/wasmUrl, TextItem, RenderParameters). https://mozilla.github.io/pdf.js/api/draft/module-pdfjsLib.html
34. Vite — Features (TypeScript no typecheck, dynamic import, glob import, web workers, CSP, license output). https://vite.dev/guide/features (and https://vite.dev/guide/performance)
35. React — `useRef` reference. https://react.dev/reference/react/useRef
36. React — Render and Commit. https://react.dev/learn/render-and-commit
37. Svelte — Overview. https://svelte.dev/docs/svelte/overview
38. Svelte — `$state` rune. https://svelte.dev/docs/svelte/$state
39. Solid — Documentation overview (Solid 2.0). https://docs.solidjs.com/
40. Solid — Reactivity (signals, run-once components, effects). https://docs.solidjs.com/concepts/reactivity
41. Node.js — Releases (release status table: v25 EOL 2026-03-31, v26 LTS, v24 LTS; LTS guidance). https://nodejs.org/en/about/previous-releases
42. tauri-apps/tauri issue #11371 — `fetch` and `XHR` response has no `content-range` header (PDF.js range requests; fixed via PR #11374; later comment Dec 2025). https://github.com/tauri-apps/tauri/issues/11371
43. tauri-apps/tauri issue #13978 — Runs at only 60fps on macOS (WKWebView rAF cap/settings). https://github.com/tauri-apps/tauri/issues/13978
44. Package registry metadata (versions, licenses, MSRV/engines) from crates.io API (`https://crates.io/api/v1/crates/<crate>`) and npm registry (`https://registry.npmjs.org/<package>/latest`), checked 2026-12-19 for: `tauri`, `tauri-build`, `tauri-plugin-sql`, `tauri-plugin-dialog`, `tauri-plugin-fs`, `tauri-plugin-store`, `tauri-plugin-http`, `tauri-plugin-stronghold`, `tauri-plugin-updater`, `tauri-plugin-log`, `tauri-plugin-process`, `tauri-plugin-persisted-scope`, `sqlx`, `rusqlite`, `rusqlite_migration`, `refinery`, `pdf-extract`, `lopdf`, `reqwest`, `tokio`, `thiserror`, `serde`, `keyring`; `@tauri-apps/api`, `@tauri-apps/cli`, `@tauri-apps/plugin-sql`, `@tauri-apps/plugin-dialog`, `@tauri-apps/plugin-fs`, `@tauri-apps/plugin-store`, `@tauri-apps/plugin-http`, `@tauri-apps/plugin-stronghold`, `@tauri-apps/plugin-updater`, `@tauri-apps/plugin-log`, `@tauri-apps/plugin-process`; `vite`, `react`, `react-dom`, `svelte`, `solid-js`, `pdfjs-dist`, `zustand`, `@tanstack/react-query`, `typescript`, `playwright`, `vitest`.
45. Tauri plugins-workspace — SPDX license file (`Apache-2.0` and `MIT`). https://raw.githubusercontent.com/tauri-apps/plugins-workspace/v2/plugins/sql/LICENSE.spdx
46. Local read-only toolchain checks, 2026-12-19: `sw_vers`, `node -v`, `pnpm -v`, `bun -v`, `rustc --version`, `cargo --version` (fails with dyld error), `xcodebuild -version`, `uname -m`, `which tauri` (not found), `rustup` (not found).
