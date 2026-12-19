# Tauri 2 with a thin webview and a Rust-owned trust boundary

The MVP is a local macOS desktop app handling PDFs, API keys, provider HTTP, SQLite, and Obsidian vault writes. We chose Tauri 2 + React 19/TypeScript/Vite 8 for a native, cross-platform-capable shell, but kept every privileged capability (SQLite, library files, provider calls, Keychain, Obsidian writes, backup/restore) in Rust behind typed commands; the webview owns only rendering and PDF.js extraction and never gets filesystem, network, SQL, or secret access.

## Considered Options

- **Svelte 5** — lighter runtime, but smaller ecosystem and less agent familiarity for the PDF.js-heavy UI.
- **`tauri-plugin-sql` / frontend `fs` or `http` plugins** — faster to wire, but expose raw SQL, broad file/network scopes, and API keys to the webview.
- **UI-orchestrated workflows with stateless Rust services** — spreads retry/cache/persistence logic across IPC and duplicates the SQLite source of truth.
- **Electron** — heavier bundle and wider attack surface for a local-first utility, with no Rust-backed security boundary.
- **GPL/AGPL PDF or translation stacks (e.g. MuPDF)** — incompatible with the dual `MIT OR Apache-2.0` permissive posture.

## Consequences

- API keys, prompts, and paper text never cross the webview boundary except the minimum inputs the UI needs; logging and error envelopes must redact them.
- The plugin/capability surface is deliberately tiny (only `dialog` + `log`), so new features should extend Rust commands rather than grant frontend capabilities.
- PDF.js text extraction lives in the webview as the one deliberate exception and persists its Text Block model through a Rust command.
- Platform-specific behavior (Keychain, `NSFileCoordinator`/`NSFileVersion`, URL opening, paths) stays behind Rust adapters so Windows/Linux remain feasible post-MVP.
