import { MAX_CANVAS_AREA_BYTES } from "../reader/pageLayout";
import {
  defaultRenderThumbnail,
  extractDocumentTextModel,
  type PdfTextDocumentLike,
} from "../reader/text/extraction";
import type { DocumentTextModel } from "../reader/text/types";

const PDFJS_ASSET_BASE = "/pdfjs/";

interface PdfLoadingTaskHandle {
  promise: Promise<PdfTextDocumentLike>;
  destroy(): Promise<void>;
}

interface PdfJsApi {
  getDocument(options: Record<string, unknown>): PdfLoadingTaskHandle;
  GlobalWorkerOptions: { workerPort: Worker | null };
}

interface WorkerModule {
  default: new () => Worker;
}

export interface LoadedReplacementDocument {
  doc: PdfTextDocumentLike;
  dispose: () => Promise<void>;
}

export interface ReplacementExtractionDeps {
  loadDocument?: (bytes: Uint8Array) => Promise<LoadedReplacementDocument>;
  renderThumbnail?: (doc: PdfTextDocumentLike) => Promise<Uint8Array | null>;
}

export interface ReplacementExtractionResult {
  model: DocumentTextModel;
  thumbnail: Uint8Array | null;
}

async function loadDocumentWithPdfJs(
  bytes: Uint8Array,
): Promise<LoadedReplacementDocument> {
  const [pdfjsModule, workerModule] = await Promise.all([
    import("pdfjs-dist/legacy/build/pdf.mjs"),
    import("pdfjs-dist/legacy/build/pdf.worker.min.mjs?worker"),
  ]);
  const pdfjsApi = pdfjsModule as unknown as PdfJsApi;
  const WorkerCtor = (workerModule as unknown as WorkerModule).default;
  const workerPort = new WorkerCtor();
  pdfjsApi.GlobalWorkerOptions.workerPort = workerPort;
  const task = pdfjsApi.getDocument({
    data: bytes,
    cMapUrl: `${PDFJS_ASSET_BASE}cmaps/`,
    cMapPacked: true,
    standardFontDataUrl: `${PDFJS_ASSET_BASE}standard_fonts/`,
    wasmUrl: `${PDFJS_ASSET_BASE}wasm/`,
    canvasMaxAreaInBytes: MAX_CANVAS_AREA_BYTES,
    disableRange: true,
    disableStream: true,
    disableAutoFetch: true,
  });
  try {
    const doc = await task.promise;
    return {
      doc,
      dispose: async () => {
        try {
          await task.destroy();
        } catch {
          // Already destroyed.
        }
        try {
          workerPort.terminate();
        } catch {
          // Already terminated.
        }
        if (pdfjsApi.GlobalWorkerOptions.workerPort === workerPort) {
          pdfjsApi.GlobalWorkerOptions.workerPort = null;
        }
      },
    };
  } catch (error) {
    try {
      await task.destroy();
    } catch {
      // Best-effort cleanup of a failed loading task.
    }
    try {
      workerPort.terminate();
    } catch {
      // Already terminated.
    }
    if (pdfjsApi.GlobalWorkerOptions.workerPort === workerPort) {
      pdfjsApi.GlobalWorkerOptions.workerPort = null;
    }
    throw error;
  }
}

/**
 * Extract a fresh Text Block model (and best-effort page thumbnail) from a
 * staged replacement PDF using the same PDF.js pipeline as the reader. Runs
 * entirely before Rust commits the replacement, so extraction failure leaves
 * the original PDF and annotations untouched.
 */
export async function extractReplacementArtifacts(
  bytes: Uint8Array,
  deps: ReplacementExtractionDeps = {},
): Promise<ReplacementExtractionResult> {
  const loadDocument = deps.loadDocument ?? loadDocumentWithPdfJs;
  const loaded = await loadDocument(bytes);
  try {
    const model = await extractDocumentTextModel(loaded.doc, {
      cleanupPages: false,
    });
    let thumbnail: Uint8Array | null = null;
    try {
      thumbnail = await (deps.renderThumbnail ?? defaultRenderThumbnail)(
        loaded.doc,
      );
    } catch {
      thumbnail = null;
    }
    return {
      model,
      thumbnail: thumbnail && thumbnail.length > 0 ? thumbnail : null,
    };
  } finally {
    await loaded.dispose();
  }
}
