import { invoke } from "@tauri-apps/api/core";
import type { LibraryState } from "../features/library/types";

/**
 * Typed seam for Rust-owned commands. The webview only calls allowlisted
 * commands and never touches SQLite, the filesystem, network, or secrets.
 */
export interface Backend {
  listLibrary(): Promise<LibraryState>;
}

export const tauriBackend: Backend = {
  listLibrary: () => invoke<LibraryState>("library_list"),
};
