import { useEffect, useRef, useState } from "react";
import type { Backend } from "../../lib/backend";
import { normalizeError } from "../../lib/errors";
import type { AppErrorEnvelope, NormalizedRect } from "./types";
import type { PageSize } from "./pageLayout";
import { MAX_CANVAS_AREA_BYTES, MAX_CANVAS_PIXELS } from "./pageLayout";
import type {
  PdfPageLike,
  PdfTextLayerLike,
  PdfViewportLike,
} from "./pageRenderer";
import { loadOrExtractTextModel } from "./text/extraction";
import type { PdfTextDocumentLike } from "./text/extraction";
import type { DocumentTextModel } from "./text/types";

export const PDFJS_ASSET_BASE = "/pdfjs/";

interface PdfLoadingTaskHandle {
  promise: Promise<PdfDocumentHandle>;
  destroy(): Promise<void>;
}

interface PdfDocumentHandle extends PdfTextDocumentLike {
  getPage(pageNumber: number): Promise<PdfPageLike>;
}

interface PdfJsApi {
  getDocument(options: Record<string, unknown>): PdfLoadingTaskHandle;
  GlobalWorkerOptions: { workerPort: Worker | null };
  TextLayer: new (params: {
    textContentSource: unknown;
    container: HTMLElement;
    viewport: PdfViewportLike;
  }) => PdfTextLayerLike;
}

interface WorkerModule {
  default: new () => Worker;
}

interface CancelableRenderTask {
  promise: Promise<void>;
  cancel(): void;
}

/**
 * Imperative PDF.js document surface shared by Original mode (`PdfViewer`) and
 * Reading Flow (Text Block extraction + skipped-region crops). PDF.js document,
 * page, render, and worker objects stay inside refs/this closure, never React
 * state.
 */
export interface ReaderPdfSource {
  readonly numPages: number;
  getPage(pageNumber: number): Promise<PdfPageLike>;
  createTextLayer(params: {
    textContentSource: unknown;
    container: HTMLElement;
    viewport: PdfViewportLike;
  }): PdfTextLayerLike;
  /** Render a normalized PDF-space region (origin bottom-left) into a canvas. */
  renderRegion(
    pageIndex: number,
    bbox: NormalizedRect,
    canvas: HTMLCanvasElement,
  ): Promise<void>;
}

export interface ReaderPdfDocumentState {
  status: "loading" | "ready" | "error";
  error: AppErrorEnvelope | null;
  pageCount: number;
  pageSizes: PageSize[];
  source: ReaderPdfSource | null;
}

export interface UseReaderPdfDocumentOptions {
  backend: Backend;
  paperId: string;
  /** Load only once the Reader has successfully opened the Paper. */
  enabled?: boolean;
  retryToken?: number;
  onDocumentLoaded?: (pageCount: number) => void;
  onTextModelLoaded?: (model: DocumentTextModel) => void;
  onError?: (error: AppErrorEnvelope) => void;
}

function clamp01(value: number): number {
  if (!Number.isFinite(value)) return 0;
  return Math.min(1, Math.max(0, value));
}

/**
 * Load PDF bytes through the Rust command, own the single PDF.js worker /
 * loading task, extract or reuse the cached Text Block model, and expose a
 * ref-backed source for Original rendering and Reading Flow crops.
 */
export function useReaderPdfDocument({
  backend,
  paperId,
  enabled = true,
  retryToken = 0,
  onDocumentLoaded,
  onTextModelLoaded,
  onError,
}: UseReaderPdfDocumentOptions): ReaderPdfDocumentState {
  const [status, setStatus] = useState<"loading" | "ready" | "error">(
    "loading",
  );
  const [error, setError] = useState<AppErrorEnvelope | null>(null);
  const [pageCount, setPageCount] = useState(0);
  const [pageSizes, setPageSizes] = useState<PageSize[]>([]);

  const pdfjsRef = useRef<PdfJsApi | null>(null);
  const pdfDocRef = useRef<PdfDocumentHandle | null>(null);
  const loadingTaskRef = useRef<PdfLoadingTaskHandle | null>(null);
  const workerPortRef = useRef<Worker | null>(null);
  const activeRenderTasksRef = useRef<Set<CancelableRenderTask>>(new Set());
  const sourceRef = useRef<ReaderPdfSource | null>(null);
  const callbacksRef = useRef({
    onDocumentLoaded,
    onTextModelLoaded,
    onError,
  });
  callbacksRef.current = { onDocumentLoaded, onTextModelLoaded, onError };

  if (!sourceRef.current) {
    sourceRef.current = {
      get numPages() {
        return pdfDocRef.current?.numPages ?? 0;
      },
      async getPage(pageNumber: number) {
        const doc = pdfDocRef.current;
        if (!doc) throw new Error("PDF document is not loaded");
        return doc.getPage(pageNumber);
      },
      createTextLayer(params) {
        const api = pdfjsRef.current;
        if (!api) throw new Error("PDF.js is not loaded");
        return new api.TextLayer(params);
      },
      async renderRegion(pageIndex, bbox, canvas) {
        const doc = pdfDocRef.current;
        const ownerDocument = canvas.ownerDocument;
        if (!doc) throw new Error("PDF document is not loaded");
        const page = await doc.getPage(pageIndex + 1);
        const base = page.getViewport({ scale: 1 });
        const x0 = clamp01(bbox[0]);
        const y0 = clamp01(bbox[1]);
        const x1 = clamp01(bbox[2]);
        const y1 = clamp01(bbox[3]);
        const cropWidth = Math.max(1, (x1 - x0) * base.width);
        const cropHeight = Math.max(1, (y1 - y0) * base.height);
        const pixelRatio =
          typeof window !== "undefined" && window.devicePixelRatio > 0
            ? window.devicePixelRatio
            : 1;
        let outputScale = Math.min(
          2.5,
          Math.max(0.75, (640 * pixelRatio) / cropWidth),
        );
        const maxScale = Math.sqrt(
          MAX_CANVAS_PIXELS / Math.max(1, base.width * base.height),
        );
        outputScale = Math.min(outputScale, maxScale);
        if (!(outputScale > 0)) outputScale = 1;
        const fullCanvas = ownerDocument.createElement("canvas");
        fullCanvas.width = Math.max(1, Math.round(base.width * outputScale));
        fullCanvas.height = Math.max(1, Math.round(base.height * outputScale));
        const task = page.render({
          canvas: fullCanvas,
          viewport: page.getViewport({ scale: outputScale }),
          intent: "display",
        });
        activeRenderTasksRef.current.add(task);
        try {
          await task.promise;
        } finally {
          activeRenderTasksRef.current.delete(task);
        }
        canvas.width = Math.max(1, Math.round(cropWidth * outputScale));
        canvas.height = Math.max(1, Math.round(cropHeight * outputScale));
        const context = canvas.getContext("2d");
        if (!context) throw new Error("无法创建原版面裁剪画布");
        context.drawImage(
          fullCanvas,
          Math.round(x0 * base.width * outputScale),
          Math.round((1 - y1) * base.height * outputScale),
          Math.round(cropWidth * outputScale),
          Math.round(cropHeight * outputScale),
          0,
          0,
          canvas.width,
          canvas.height,
        );
      },
    };
  }

  useEffect(() => {
    if (!enabled) {
      return;
    }
    let disposed = false;
    let workerPort: Worker | null = null;
    let loadingTask: PdfLoadingTaskHandle | null = null;
    let pdfjsApi: PdfJsApi | null = null;

    setStatus("loading");
    setError(null);
    setPageCount(0);
    setPageSizes([]);
    pdfjsRef.current = null;
    pdfDocRef.current = null;

    const load = async () => {
      try {
        const bytes = await backend.loadPdfBytes(paperId);
        if (disposed) return;
        const [pdfjsModule, workerModule] = await Promise.all([
          import("pdfjs-dist/legacy/build/pdf.mjs"),
          import("pdfjs-dist/legacy/build/pdf.worker.min.mjs?worker"),
        ]);
        if (disposed) return;
        pdfjsApi = pdfjsModule as unknown as PdfJsApi;
        pdfjsRef.current = pdfjsApi;
        const WorkerCtor = (workerModule as unknown as WorkerModule).default;
        workerPort = new WorkerCtor();
        workerPortRef.current = workerPort;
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
        loadingTask = task;
        loadingTaskRef.current = task;
        const doc = await task.promise;
        if (disposed) return;
        pdfDocRef.current = doc;
        const firstPage = await doc.getPage(1);
        const baseViewport = firstPage.getViewport({ scale: 1 });
        const size: PageSize = {
          width: baseViewport.width,
          height: baseViewport.height,
        };
        try {
          firstPage.cleanup();
        } catch {
          // Best-effort cleanup of the sizing probe.
        }
        if (disposed) return;
        setPageSizes(Array.from({ length: doc.numPages }, () => ({ ...size })));
        setPageCount(doc.numPages);
        setStatus("ready");
        callbacksRef.current.onDocumentLoaded?.(doc.numPages);

        void loadOrExtractTextModel(
          doc as unknown as PdfTextDocumentLike,
          backend,
          paperId,
          { cleanupPages: false },
        )
          .then((outcome) => {
            if (disposed) return;
            callbacksRef.current.onTextModelLoaded?.(outcome.model);
          })
          .catch((extractionError: unknown) => {
            if (disposed) return;
            const envelope = normalizeError(extractionError);
            callbacksRef.current.onError?.(envelope);
          });
      } catch (loadError: unknown) {
        if (disposed) return;
        const envelope = normalizeError(loadError);
        setError(envelope);
        setStatus("error");
      }
    };

    void load();

    return () => {
      disposed = true;
      for (const task of activeRenderTasksRef.current) {
        try {
          task.cancel();
        } catch {
          // Already completed.
        }
      }
      activeRenderTasksRef.current.clear();
      pdfDocRef.current = null;
      const task = loadingTask ?? loadingTaskRef.current;
      loadingTaskRef.current = null;
      const port = workerPort ?? workerPortRef.current;
      workerPortRef.current = null;
      const api = pdfjsApi ?? pdfjsRef.current;
      pdfjsRef.current = null;
      void (async () => {
        if (task) {
          try {
            await task.destroy();
          } catch {
            // Already destroyed.
          }
        }
        if (port) {
          try {
            port.terminate();
          } catch {
            // Already terminated.
          }
        }
        if (api && port && api.GlobalWorkerOptions.workerPort === port) {
          api.GlobalWorkerOptions.workerPort = null;
        }
      })();
    };
  }, [backend, paperId, enabled, retryToken]);

  return {
    status,
    error,
    pageCount,
    pageSizes,
    source: enabled && status === "ready" ? sourceRef.current : null,
  };
}
