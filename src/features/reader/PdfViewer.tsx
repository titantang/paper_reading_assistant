import { useEffect, useMemo, useRef, useState } from "react";
import "pdfjs-dist/legacy/web/pdf_viewer.css";
import type { Backend } from "../../lib/backend";
import { normalizeError } from "../../lib/errors";
import { ActivePageSet } from "./pageLifecycle";
import {
  computePageLayouts,
  computeVisiblePages,
  displayPageWidth,
  MAX_CANVAS_AREA_BYTES,
  MAX_CANVAS_PIXELS,
  PREFETCH_PAGES,
  progressFromScroll,
  scrollTopForProgress,
  type PageLayouts,
  type PageSize,
} from "./pageLayout";
import {
  startPageRender,
  type PageRenderReadyInfo,
  type PdfPageLike,
  type PdfTextLayerLike,
  type PdfViewportLike,
} from "./pageRenderer";
import { mapDomRangeToPageSelection } from "./selectionMapping";
import { HighlightOverlay } from "./annotations/HighlightOverlay";
import {
  SELECTION_SCOPE_ERROR,
  selectionSpansMultipleColumns,
} from "./annotations/selectionScope";
import type { Highlight } from "./annotations/types";
import { loadOrExtractTextModel } from "./text/extraction";
import type { PdfTextDocumentLike } from "./text/extraction";
import type { DocumentTextModel, TextBlock } from "./text/types";
import { TranslationOverlay } from "./translation/TranslationOverlay";
import type { TranslationStateMap } from "./translation/types";
import type {
  AppErrorEnvelope,
  PageTextSelection,
  ReaderPageProgress,
  ViewMode,
} from "./types";

/**
 * Self-hosted PDF.js static resources copied from `pdfjs-dist` by the Vite
 * config (cmaps, standard fonts, wasm). CSP keeps everything local.
 */
export const PDFJS_ASSET_BASE = "/pdfjs/";

interface PdfLoadingTaskHandle {
  promise: Promise<PdfDocumentHandle>;
  destroy(): Promise<void>;
}

interface PdfDocumentHandle {
  numPages: number;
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

interface SelectionContext {
  viewport: PdfViewportLike;
  textDivs: HTMLElement[];
  textItems: string[];
}

export interface PdfViewerProps {
  backend: Backend;
  paperId: string;
  viewMode: ViewMode;
  zoom: number;
  initialPageIndex: number;
  initialPageOffset: number;
  onProgressChange: (progress: ReaderPageProgress) => void;
  onDocumentLoaded?: (pageCount: number) => void;
  onSelectionChange?: (selection: PageTextSelection | null) => void;
  onTextModelLoaded?: (model: DocumentTextModel) => void;
  onError?: (error: AppErrorEnvelope) => void;
  onRetry?: () => void;
  /** Text Block model used for in-page translation overlay placement. */
  textModel?: DocumentTextModel | null;
  /** Per-block translation UI states (presentational only). */
  translationStates?: TranslationStateMap;
  onRetryBlock?: (blockId: string) => void;
  onToggleBlockExpanded?: (blockId: string) => void;
  onAskAiBlock?: (block: TextBlock, pageIndex: number) => void;
  /** Highlight snapshot for source-anchored marks. */
  highlights?: readonly Highlight[];
  onSelectHighlight?: (highlightId: string) => void;
  onSelectionRejected?: (message: string | null) => void;
  /** Session-only page rotation in degrees (0/90/180/270). */
  rotation?: number;
}

function viewportHeightOf(element: HTMLElement): number {
  if (element.clientHeight > 0) {
    return element.clientHeight;
  }
  if (typeof window !== "undefined" && window.innerHeight > 0) {
    return Math.max(400, window.innerHeight);
  }
  return 800;
}

function samePageList(left: number[], right: number[]): boolean {
  return left.length === right.length && left.every((value, index) => value === right[index]);
}

function findPageElement(node: Node, host: HTMLElement): HTMLElement | null {
  let current: Node | null = node.nodeType === 3 ? node.parentNode : node;
  while (current && current !== host) {
    if (current instanceof HTMLElement && current.dataset.pageIndex !== undefined) {
      return current;
    }
    current = current.parentNode;
  }
  return null;
}

/**
 * Imperative PDF.js viewer isolated from the rest of the app. PDF document,
 * page, render task, text layer, and worker objects live only in refs and
 * closures — never in React state. Only primitive page bookkeeping (counts,
 * sizes, visible indices, status strings) is rendered by React.
 */
export function PdfViewer({
  backend,
  paperId,
  viewMode,
  zoom,
  initialPageIndex,
  initialPageOffset,
  onProgressChange,
  onDocumentLoaded,
  onSelectionChange,
  onTextModelLoaded,
  onError,
  onRetry,
  textModel = null,
  translationStates,
  onRetryBlock,
  onToggleBlockExpanded,
  onAskAiBlock,
  highlights = [],
  onSelectHighlight,
  onSelectionRejected,
  rotation = 0,
}: PdfViewerProps) {
  const scrollRef = useRef<HTMLDivElement>(null);
  const hostRef = useRef<HTMLDivElement>(null);
  const [docState, setDocState] = useState<"loading" | "ready" | "error">("loading");
  const [errorMessage, setErrorMessage] = useState<string | null>(null);
  const [renderError, setRenderError] = useState<string | null>(null);
  const [pageCount, setPageCount] = useState(0);
  const [pageSizes, setPageSizes] = useState<PageSize[]>([]);
  const [viewportWidth, setViewportWidth] = useState(() =>
    typeof window !== "undefined" && window.innerWidth > 0
      ? Math.max(320, window.innerWidth)
      : 800,
  );
  const [visiblePages, setVisiblePages] = useState<number[]>([]);
  const [textExtractionError, setTextExtractionError] = useState<string | null>(
    null,
  );

  const pdfjsRef = useRef<PdfJsApi | null>(null);
  const pdfDocRef = useRef<PdfDocumentHandle | null>(null);
  const loadingTaskRef = useRef<PdfLoadingTaskHandle | null>(null);
  const workerPortRef = useRef<Worker | null>(null);
  const activeSetRef = useRef<ActivePageSet | null>(null);
  const pageElementsRef = useRef<Map<number, HTMLDivElement>>(new Map());
  const selectionContextsRef = useRef<Map<number, SelectionContext>>(new Map());
  const displayWidthRef = useRef(0);
  const layoutReadyRef = useRef(false);
  const visibleRef = useRef<number[]>([]);
  const layoutsRef = useRef<PageLayouts>({
    pages: [],
    totalHeight: 0,
    displayWidth: 0,
  });
  const restoredRef = useRef(false);
  const initialProgressRef = useRef({
    pageIndex: initialPageIndex,
    pageOffset: initialPageOffset,
  });
  const lastProgressRef = useRef({
    pageIndex: initialPageIndex,
    pageOffset: initialPageOffset,
  });
  const lastReportedRef = useRef({
    pageIndex: initialPageIndex,
    pageOffset: initialPageOffset,
  });
  const lastSelectionKeyRef = useRef("");
  const textModelRef = useRef<DocumentTextModel | null>(textModel);
  textModelRef.current = textModel;
  const rotationRef = useRef(rotation);
  rotationRef.current = rotation;

  const callbacksRef = useRef({
    onProgressChange,
    onDocumentLoaded,
    onSelectionChange,
    onTextModelLoaded,
    onSelectionRejected,
    onError,
  });
  callbacksRef.current = {
    onProgressChange,
    onDocumentLoaded,
    onSelectionChange,
    onTextModelLoaded,
    onSelectionRejected,
    onError,
  };

  // Load PDF bytes through the Rust command and create the PDF.js document.
  useEffect(() => {
    let disposed = false;
    let workerPort: Worker | null = null;
    let loadingTask: PdfLoadingTaskHandle | null = null;
    let pdfjsApi: PdfJsApi | null = null;

    setDocState("loading");
    setErrorMessage(null);
    setRenderError(null);
    setTextExtractionError(null);
    setPageCount(0);
    setPageSizes([]);
    setVisiblePages([]);
    activeSetRef.current?.clear();
    activeSetRef.current = null;
    layoutReadyRef.current = false;
    visibleRef.current = [];
    pageElementsRef.current.clear();
    selectionContextsRef.current.clear();
    hostRef.current?.replaceChildren();
    restoredRef.current = false;
    lastSelectionKeyRef.current = "";
    initialProgressRef.current = { pageIndex: initialPageIndex, pageOffset: initialPageOffset };
    lastProgressRef.current = { ...initialProgressRef.current };
    lastReportedRef.current = { ...initialProgressRef.current };

    const load = async () => {
      try {
        const bytes = await backend.loadPdfBytes(paperId);
        if (disposed) {
          return;
        }
        const [pdfjsModule, workerModule] = await Promise.all([
          import("pdfjs-dist/legacy/build/pdf.mjs"),
          import("pdfjs-dist/legacy/build/pdf.worker.min.mjs?worker"),
        ]);
        if (disposed) {
          return;
        }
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
        if (disposed) {
          return;
        }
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
        if (disposed) {
          return;
        }
        setPageSizes(Array.from({ length: doc.numPages }, () => ({ ...size })));
        setPageCount(doc.numPages);
        setDocState("ready");
        callbacksRef.current.onDocumentLoaded?.(doc.numPages);

        // Extract or reuse the cached Text Block model in the background. This
        // is deterministic PDF.js geometry in the webview; persistence goes
        // through Rust cache commands and never touches the filesystem here.
        void loadOrExtractTextModel(
          doc as unknown as PdfTextDocumentLike,
          backend,
          paperId,
          { cleanupPages: false },
        )
          .then((outcome) => {
            if (disposed) {
              return;
            }
            callbacksRef.current.onTextModelLoaded?.(outcome.model);
          })
          .catch((error: unknown) => {
            if (disposed) {
              return;
            }
            const envelope = normalizeError(error);
            setTextExtractionError(envelope.message);
          });
      } catch (error) {
        if (disposed) {
          return;
        }
        const envelope = normalizeError(error);
        setErrorMessage(envelope.message);
        setDocState("error");
        callbacksRef.current.onError?.(envelope);
      }
    };

    void load();

    return () => {
      disposed = true;
      layoutReadyRef.current = false;
      const set = activeSetRef.current;
      activeSetRef.current = null;
      set?.clear();
      pageElementsRef.current.clear();
      selectionContextsRef.current.clear();
      hostRef.current?.replaceChildren();
      pdfDocRef.current = null;
      const task = loadingTask ?? loadingTaskRef.current;
      loadingTaskRef.current = null;
      const port = workerPort ?? workerPortRef.current;
      workerPortRef.current = null;
      const api = pdfjsApi ?? pdfjsRef.current;
      pdfjsRef.current = null;
      void (async () => {
        if (set) {
          try {
            await set.whenIdle();
          } catch {
            // Page cleanup is best-effort during teardown.
          }
        }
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
    // Only paper identity/backend changes reload; view mode is presentation-only.
  }, [backend, paperId]);

  // Track the available viewport width for page virtualization.
  useEffect(() => {
    const element = scrollRef.current;
    if (!element) {
      return;
    }
    const measure = () => {
      const width = element.clientWidth;
      if (width > 0) {
        setViewportWidth(width);
      }
    };
    measure();
    let observer: ResizeObserver | null = null;
    if (typeof ResizeObserver !== "undefined") {
      observer = new ResizeObserver(measure);
      observer.observe(element);
    } else {
      window.addEventListener("resize", measure);
    }
    return () => {
      observer?.disconnect();
      window.removeEventListener("resize", measure);
    };
  }, []);

  const pageWidth = displayPageWidth(viewportWidth, zoom);
  const displayPageSizes = useMemo(
    () =>
      Math.abs(rotation) % 180 === 90
        ? pageSizes.map((size) => ({ width: size.height, height: size.width }))
        : pageSizes,
    [pageSizes, rotation],
  );
  const layout = useMemo(
    () => computePageLayouts(displayPageSizes, pageWidth),
    [displayPageSizes, pageWidth],
  );
  layoutsRef.current = layout;

  const getOrCreateActiveSet = () => {
    if (activeSetRef.current) {
      return activeSetRef.current;
    }
    const activeSet: ActivePageSet = new ActivePageSet({
      create: async (index) => {
        const currentDoc = pdfDocRef.current;
        const pageElement = pageElementsRef.current.get(index);
        if (!currentDoc || !pageElement) {
          return null;
        }
        const page = await currentDoc.getPage(index + 1);
        const api = pdfjsRef.current;
        if (!api) {
          return null;
        }
        const session = startPageRender({
          page,
          pageIndex: index,
          pageElement,
          displayWidth: displayWidthRef.current,
          rotation: rotationRef.current,
          deps: {
            createTextLayer: ({ textContentSource, container, viewport }) =>
              new api.TextLayer({
                textContentSource,
                container,
                viewport,
              }) as unknown as PdfTextLayerLike,
            getDevicePixelRatio: () =>
              typeof window !== "undefined" ? window.devicePixelRatio || 1 : 1,
            maxCanvasPixels: MAX_CANVAS_PIXELS,
          },
          onReady: (info: PageRenderReadyInfo) => {
            if (activeSetRef.current !== activeSet) {
              return;
            }
            selectionContextsRef.current.set(index, {
              viewport: info.viewport,
              textDivs: info.textDivs,
              textItems: info.textItems,
            });
          },
        });
        void session.ready.catch((error) => {
          if (activeSetRef.current !== activeSet) {
            return;
          }
          const envelope = normalizeError(error);
          setRenderError(envelope.message);
          callbacksRef.current.onError?.(envelope);
        });
        return session;
      },
      onDispose: (index) => {
        selectionContextsRef.current.delete(index);
      },
      onError: (index) => {
        if (activeSetRef.current !== activeSet) {
          return;
        }
        const envelope: AppErrorEnvelope = {
          kind: "internal",
          message: `无法渲染第 ${index + 1} 页`,
        };
        setRenderError(envelope.message);
        callbacksRef.current.onError?.(envelope);
      },
    });
    activeSetRef.current = activeSet;
    return activeSet;
  };

  // Build page placeholder elements (one per page) and restore scroll when the
  // document or layout changes. Existing page sessions are cancelled/cleaned up
  // because their canvas resolution depends on the layout width; new sessions
  // wait for old page cleanups through the shared ActivePageSet.
  useEffect(() => {
    if (docState !== "ready" || pageCount === 0) {
      return;
    }
    if (layout.pages.length !== pageCount) {
      return;
    }
    const host = hostRef.current;
    const scrollElement = scrollRef.current;
    if (!host) {
      return;
    }
    const doc = pdfDocRef.current;
    if (!doc) {
      return;
    }

    let cancelled = false;
    layoutReadyRef.current = false;
    setRenderError(null);
    const activeSet = getOrCreateActiveSet();
    activeSet.clear();
    displayWidthRef.current = layout.displayWidth;
    selectionContextsRef.current.clear();
    lastSelectionKeyRef.current = "";
    pageElementsRef.current.clear();
    host.replaceChildren();
    host.style.width = `${layout.displayWidth}px`;
    host.style.height = `${layout.totalHeight}px`;

    for (let index = 0; index < pageCount; index += 1) {
      const pageElement = document.createElement("div");
      pageElement.className = "pdf-page";
      pageElement.dataset.pageIndex = String(index);
      pageElement.setAttribute("aria-label", `第 ${index + 1} 页`);
      pageElement.style.position = "absolute";
      pageElement.style.left = "0";
      pageElement.style.top = `${layout.pages[index].top}px`;
      pageElement.style.width = `${layout.displayWidth}px`;
      pageElement.style.height = `${layout.pages[index].height}px`;
      host.append(pageElement);
      pageElementsRef.current.set(index, pageElement);
    }

    const progress = restoredRef.current
      ? lastProgressRef.current
      : initialProgressRef.current;
    const target = scrollTopForProgress(
      progress.pageIndex,
      progress.pageOffset,
      layout,
    );
    if (scrollElement) {
      scrollElement.scrollTop = target;
    }
    lastProgressRef.current = progress;
    lastReportedRef.current = progress;
    restoredRef.current = true;
    const visible = computeVisiblePages(
      target,
      scrollElement ? viewportHeightOf(scrollElement) : 800,
      layout,
      PREFETCH_PAGES,
    );
    visibleRef.current = visible;
    setVisiblePages(visible);

    void activeSet.whenIdle().then(() => {
      if (cancelled || activeSetRef.current !== activeSet) {
        return;
      }
      if (layoutsRef.current !== layout) {
        return;
      }
      layoutReadyRef.current = true;
      activeSet.sync(visibleRef.current);
    });

    return () => {
      cancelled = true;
    };
  }, [docState, layout, pageCount]);

  // Update visible pages and Reading Progress as the user scrolls.
  useEffect(() => {
    if (docState !== "ready") {
      return;
    }
    const scrollElement = scrollRef.current;
    if (!scrollElement) {
      return;
    }
    let frame: number | null = null;
    const update = () => {
      const currentLayout = layoutsRef.current;
      if (currentLayout.pages.length === 0) {
        return;
      }
      const top = scrollElement.scrollTop;
      const progress = progressFromScroll(top, currentLayout);
      lastProgressRef.current = progress;
      if (
        progress.pageIndex !== lastReportedRef.current.pageIndex ||
        Math.abs(progress.pageOffset - lastReportedRef.current.pageOffset) > 0.001
      ) {
        lastReportedRef.current = progress;
        callbacksRef.current.onProgressChange(progress);
      }
      const visible = computeVisiblePages(
        top,
        viewportHeightOf(scrollElement),
        currentLayout,
        PREFETCH_PAGES,
      );
      visibleRef.current = visible;
      setVisiblePages((previous) =>
        samePageList(previous, visible) ? previous : visible,
      );
    };
    const handleScroll = () => {
      if (typeof window.requestAnimationFrame === "function") {
        if (frame !== null) {
          return;
        }
        frame = window.requestAnimationFrame(() => {
          frame = null;
          update();
        });
      } else {
        update();
      }
    };
    scrollElement.addEventListener("scroll", handleScroll, { passive: true });
    return () => {
      scrollElement.removeEventListener("scroll", handleScroll);
      if (
        frame !== null &&
        typeof window.cancelAnimationFrame === "function"
      ) {
        window.cancelAnimationFrame(frame);
      }
    };
  }, [docState]);

  // Sync the imperative page renderer with the visible prefetch window.
  useEffect(() => {
    if (docState !== "ready" || !layoutReadyRef.current) {
      return;
    }
    activeSetRef.current?.sync(visiblePages);
  }, [docState, visiblePages]);

  // Map DOM selections in the PDF.js text layer to page-level offsets/rects.
  useEffect(() => {
    if (docState !== "ready") {
      return;
    }
    const emitSelection = (selection: PageTextSelection | null) => {
      const key = selection
        ? `${selection.pageIndex}:${selection.textStart}:${selection.textEnd}:${selection.rects.length}`
        : "";
      if (key === lastSelectionKeyRef.current) {
        return;
      }
      lastSelectionKeyRef.current = key;
      callbacksRef.current.onSelectionChange?.(selection);
    };
    const host = hostRef.current;
    if (!host) {
      return;
    }
    const rejectSelection = (message: string) => {
      callbacksRef.current.onSelectionRejected?.(message);
      emitSelection(null);
    };

    let blockRejectedMessage: string | null = null;
    const mapTranslationBlockSelection = (
      range: Range,
    ): PageTextSelection | null => {
      const findBlockAncestor = (
        node: Node,
      ): { blockId: string; pageIndex: number } | null => {
        let current: Node | null =
          node.nodeType === 3 ? node.parentNode : node;
        while (current && current !== host) {
          if (current instanceof HTMLElement) {
            const blockId = current.dataset.blockId;
            const pageElement = current.closest(
              ".translation-page-overlay",
            ) as HTMLElement | null;
            const pageIndex = pageElement?.dataset.pageIndex;
            if (blockId && pageIndex !== undefined) {
              return { blockId, pageIndex: Number(pageIndex) };
            }
          }
          current = current.parentNode;
        }
        return null;
      };
      const startBlock = findBlockAncestor(range.startContainer);
      const endBlock = findBlockAncestor(range.endContainer);
      if (!startBlock || !endBlock) {
        return null;
      }
      if (startBlock.pageIndex !== endBlock.pageIndex) {
        blockRejectedMessage = SELECTION_SCOPE_ERROR;
        return null;
      }
      const pageIndex = startBlock.pageIndex;
      const pageModel = textModelRef.current?.pages.find(
        (page) => page.pageIndex === pageIndex,
      );
      if (!pageModel) {
        return null;
      }
      const startIndex = pageModel.blocks.findIndex(
        (block) => block.id === startBlock.blockId,
      );
      const endIndex = pageModel.blocks.findIndex(
        (block) => block.id === endBlock.blockId,
      );
      if (startIndex === -1 || endIndex === -1) {
        return null;
      }
      const first = Math.min(startIndex, endIndex);
      const last = Math.max(startIndex, endIndex);
      const blocks = pageModel.blocks.slice(first, last + 1);
      if (blocks.length === 0) {
        return null;
      }
      const columns = new Set(blocks.map((block) => block.column ?? 0));
      if (columns.size > 1) {
        blockRejectedMessage = SELECTION_SCOPE_ERROR;
        return null;
      }
      const quoteExact = blocks.map((block) => block.text).join("");
      if (quoteExact.trim().length === 0) {
        return null;
      }
      const context = selectionContextsRef.current.get(pageIndex);
      const pageText = context ? context.textItems.join("") : "";
      const foundStart = pageText.indexOf(blocks[0].text);
      let textStart = 0;
      let textEnd = quoteExact.length;
      let quotePrefix = "";
      let quoteSuffix = "";
      if (foundStart !== -1) {
        textStart = foundStart;
        textEnd = foundStart + quoteExact.length;
        quotePrefix = pageText.slice(Math.max(0, textStart - 32), textStart);
        quoteSuffix = pageText.slice(textEnd, textEnd + 32);
      }
      const rects = blocks
        .map((block) => block.bbox)
        .filter((bbox): bbox is [number, number, number, number] => Boolean(bbox));
      return {
        pageIndex,
        textStart,
        textEnd,
        quoteExact,
        quotePrefix,
        quoteSuffix,
        rects,
      };
    };

    const handleSelection = () => {
      const selection = window.getSelection();
      if (!selection || selection.rangeCount === 0 || selection.isCollapsed) {
        callbacksRef.current.onSelectionRejected?.(null);
        emitSelection(null);
        return;
      }
      const range = selection.getRangeAt(0);
      const startPage = findPageElement(range.startContainer, host);
      const endPage = findPageElement(range.endContainer, host);
      if (startPage && endPage && startPage !== endPage) {
        rejectSelection(SELECTION_SCOPE_ERROR);
        return;
      }
      const pageElement = findPageElement(range.commonAncestorContainer, host);
      if (!pageElement) {
        blockRejectedMessage = null;
        const blockSelection = mapTranslationBlockSelection(range);
        if (blockRejectedMessage) {
          rejectSelection(blockRejectedMessage);
        } else if (blockSelection) {
          callbacksRef.current.onSelectionRejected?.(null);
          emitSelection(blockSelection);
        } else {
          callbacksRef.current.onSelectionRejected?.(null);
          emitSelection(null);
        }
        return;
      }
      const pageIndex = Number(pageElement.dataset.pageIndex);
      const context = selectionContextsRef.current.get(pageIndex);
      if (!context) {
        callbacksRef.current.onSelectionRejected?.(null);
        emitSelection(null);
        return;
      }
      const viewBox = context.viewport.viewBox;
      const viewWidth = viewBox[2] - viewBox[0] || 1;
      const viewHeight = viewBox[3] - viewBox[1] || 1;
      const mapped = mapDomRangeToPageSelection({
        pageIndex,
        range,
        textDivs: context.textDivs,
        textItems: context.textItems,
        pageElement,
        convertToNormalizedPdfPoint: (x, y) => {
          const point = context.viewport.convertToPdfPoint(x, y);
          return [
            (Number(point[0]) - viewBox[0]) / viewWidth,
            (Number(point[1]) - viewBox[1]) / viewHeight,
          ];
        },
      });
      if (!mapped) {
        callbacksRef.current.onSelectionRejected?.(null);
        emitSelection(null);
        return;
      }
      const pageModel = textModelRef.current?.pages.find(
        (page) => page.pageIndex === pageIndex,
      );
      if (selectionSpansMultipleColumns(mapped, pageModel)) {
        rejectSelection(SELECTION_SCOPE_ERROR);
        return;
      }
      callbacksRef.current.onSelectionRejected?.(null);
      emitSelection(mapped);
    };
    document.addEventListener("selectionchange", handleSelection);
    return () => {
      document.removeEventListener("selectionchange", handleSelection);
    };
  }, [docState]);

  return (
    <div
      className={`pdf-viewer view-mode-${viewMode}`}
      data-view-mode={viewMode}
      data-zoom={zoom}
    >
      <div
        className="reader-viewport"
        ref={scrollRef}
        tabIndex={0}
        aria-label="PDF 页面"
      >
        <div
          className="pdf-stage"
          style={
            layout.pages.length > 0
              ? {
                  width: `${layout.displayWidth}px`,
                  height: `${layout.totalHeight}px`,
                }
              : undefined
          }
        >
          <div className="pdf-pages" ref={hostRef} />
          {docState === "ready" && textModel && translationStates ? (
            <TranslationOverlay
              layout={layout}
              pages={textModel.pages}
              states={translationStates}
              viewMode={viewMode}
              rotation={rotation}
              onRetryBlock={onRetryBlock}
              onToggleExpanded={onToggleBlockExpanded}
              onAskAiBlock={onAskAiBlock}
            />
          ) : null}
          {docState === "ready" && highlights.length > 0 ? (
            <HighlightOverlay
              layout={layout}
              highlights={highlights}
              viewMode={viewMode}
              rotation={rotation}
              onSelectHighlight={onSelectHighlight}
            />
          ) : null}
        </div>
      </div>
      {docState === "loading" ? (
        <p role="status" className="pdf-viewer-status">
          正在加载 PDF…
        </p>
      ) : null}
      {docState === "error" ? (
        <section role="alert" className="pdf-viewer-error">
          <p>{errorMessage ?? "无法加载 PDF"}</p>
          {onRetry ? (
            <button type="button" onClick={onRetry}>
              重试
            </button>
          ) : null}
        </section>
      ) : null}
      {renderError ? (
        <p role="alert" className="pdf-viewer-render-error">
          {renderError}
        </p>
      ) : null}
      {textExtractionError ? (
        <p role="alert" className="pdf-viewer-text-error">
          文本块提取失败：{textExtractionError}
        </p>
      ) : null}
    </div>
  );
}
