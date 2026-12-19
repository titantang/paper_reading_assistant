import { invoke } from "@tauri-apps/api/core";
import type {
  ImportOutcome,
  ImportPaperRequest,
  ImportPreparation,
  LibraryState,
  PaperSummary,
  UpdatePaperMetadataRequest,
} from "../features/library/types";
import type {
  ReaderOpen,
  ReadingProgress,
  SaveReadingProgressRequest,
} from "../features/reader/types";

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
  openPaper(paperId: string): Promise<ReaderOpen>;
  saveReadingProgress(
    request: SaveReadingProgressRequest,
  ): Promise<ReadingProgress>;
  loadPdfBytes(paperId: string): Promise<Uint8Array>;
}

export const tauriBackend: Backend = {
  listLibrary: () => invoke<LibraryState>("library_list"),
  pickPdf: () => invoke<string | null>("library_pick_pdf"),
  prepareImport: (sourcePath) =>
    invoke<ImportPreparation>("library_prepare_import", { sourcePath }),
  importPaper: (request) => invoke<ImportOutcome>("import_paper", { request }),
  updatePaperMetadata: (request) =>
    invoke<PaperSummary>("library_update_metadata", { request }),
  openPaper: (paperId) => invoke<ReaderOpen>("reader_open_paper", { paperId }),
  saveReadingProgress: (request) =>
    invoke<ReadingProgress>("reader_save_progress", { request }),
  loadPdfBytes: async (paperId) => {
    // Rust returns PDF bytes as a raw `tauri::ipc::Response`, which arrives as
    // an ArrayBuffer over IPC; no asset protocol or filesystem access is used.
    const raw = await invoke<ArrayBuffer | Uint8Array>("reader_pdf_bytes", {
      paperId,
    });
    return raw instanceof Uint8Array ? raw : new Uint8Array(raw);
  },
};
