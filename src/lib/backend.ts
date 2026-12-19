import { invoke } from "@tauri-apps/api/core";
import type {
  ImportOutcome,
  ImportPaperRequest,
  ImportPreparation,
  LibraryState,
  PaperSummary,
  UpdatePaperMetadataRequest,
} from "../features/library/types";

/**
 * Typed seam for Rust-owned commands. The webview only calls allowlisted
 * commands and never touches SQLite, the filesystem, network, or secrets.
 */
export interface Backend {
  listLibrary(): Promise<LibraryState>;
  pickPdf(): Promise<string | null>;
  prepareImport(sourcePath: string): Promise<ImportPreparation>;
  importPaper(request: ImportPaperRequest): Promise<ImportOutcome>;
  updatePaperMetadata(request: UpdatePaperMetadataRequest): Promise<PaperSummary>;
}

export const tauriBackend: Backend = {
  listLibrary: () => invoke<LibraryState>("library_list"),
  pickPdf: () => invoke<string | null>("library_pick_pdf"),
  prepareImport: (sourcePath) =>
    invoke<ImportPreparation>("library_prepare_import", { sourcePath }),
  importPaper: (request) => invoke<ImportOutcome>("import_paper", { request }),
  updatePaperMetadata: (request) =>
    invoke<PaperSummary>("library_update_metadata", { request }),
};
