import { useEffect, useMemo, useRef, useState } from "react";
import "pdfjs-dist/legacy/web/pdf_viewer.css";
import { normalizeError } from "../../lib/errors";
import { ActivePageSet } from "./pageLifecycle";
import {
  computePageLayouts,
  computeVisiblePages,
  displayPageWidth,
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
} from "./pageRenderer";
import { mapDomRangeToPageSelection } from "./selectionMapping";
import { HighlightOverlay } from "./annotations/HighlightOverlay";
import {
  SELECTION_SCOPE_ERROR,
  selectionSpansMultipleColumns,
} from "./annotations/selectionScope";
import type { Highlight } from "./annotations/types";
import type { ReaderPdfSource } from "./pdfDocument";
import type { DocumentTextModel } from "./text/types";
import type {
  PageTextSelection,
  ReaderPageProgress,
  ViewMode,
} from "./types";

export { PDFJS_ASSET_BASE } from "./pdfDocument";

interface SelectionContext {
  viewport: {
    viewBox: number[];
    convertToPdfPoint(x: number, y: number): number[] | [number, number];
  };
  textDivs: HTMLElement[];
  textItems: string[];
}

export interface PdfViewerProps {
  viewMode: ViewMode;
  zoom: number;
  /** Shared imperative PDF.js document loaded by `useReaderPdfDocument`. */
  source: ReaderPdfSource | null;
  documentStatus: "loading" | "ready" | "error";
  documentError?: string | null;
  pageSizes: PageSize[];
  initialPageIndex: number;
  initialPageOffset: number;
  onProgressChange: (progress: ReaderPageProgress) => void;
  onSelectionChange?: (selection: PageTextSelection | null) => void;
  onRetry?: () => void;
  /** Text Block model used for Original-mode column-scope validation. */
  textModel?: DocumentTextModel | null;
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
 * Imperative PDF.js page renderer for Original Translation Mode. The PDF.js
 * document, worker, page, render task, and text layer objects live in the
 * shared `ReaderPdfSource` and refs — never in React state. Only primitive
 * page bookkeeping (counts, sizes, visible indices, status strings) is rendered.
 */
export function PdfViewer({
  viewMode,
  zoom,
  source,
  documentStatus,
  documentError,
  pageSizes,
  initialPageIndex,
  initialPageOffset,
  onProgressChange,
  onSelectionChange,
  onSelectionRejected,
  onRetry,
  textModel = null,
  highlights = [],
  onSelectHighlight,
  rotation = 0,
}: PdfViewerProps) {
  const scrollRef = useRef<HTMLDivElement>(null);
  const hostRef = useRef<HTMLDivElement>(null);
  const [renderError, setRenderError] = useState<string | null>(null);
  const [viewportWidth, setViewportWidth] = useState(() =>
    typeof window !== "undefined" && window.innerWidth > 0
      ? Math.max(320, window.innerWidth)
      : 800,
  );
  const [visiblePages, setVisiblePages] = useState<number[]>([]);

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
  const initialPropsRef = useRef({ initialPageIndex, initialPageOffset });
  initialPropsRef.current = { initialPageIndex, initialPageOffset };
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
  const sourceRef = useRef<ReaderPdfSource | null>(source);
  sourceRef.current = source;

  const callbacksRef = useRef({
    onProgressChange,
    onSelectionChange,
    onSelectionRejected,
  });
  callbacksRef.current = {
    onProgressChange,
    onSelectionChange,
    onSelectionRejected,
  };

  const pageCount = pageSizes.length;
  const docState: "loading" | "ready" | "error" =
    documentStatus === "ready" && source && pageCount > 0
      ? "ready"
      : documentStatus === "error"
        ? "error"
        : "loading";

  // Reset imperative page state whenever the shared PDF source changes.
  useEffect(() => {
    layoutReadyRef.current = false;
    visibleRef.current = [];
    activeSetRef.current?.clear();
    activeSetRef.current = null;
    pageElementsRef.current.clear();
    selectionContextsRef.current.clear();
    hostRef.current?.replaceChildren();
    restoredRef.current = false;
    lastSelectionKeyRef.current = "";
    setRenderError(null);
    setVisiblePages([]);
    const initial = initialPropsRef.current;
    initialProgressRef.current = {
      pageIndex: initial.initialPageIndex,
      pageOffset: initial.initialPageOffset,
    };
    lastProgressRef.current = { ...initialProgressRef.current };
    lastReportedRef.current = { ...initialProgressRef.current };
  }, [source]);

  // Ensure page sessions/render tasks are cleaned up when leaving Original mode.
  useEffect(
    () => () => {
      const set = activeSetRef.current;
      activeSetRef.current = null;
      set?.clear();
      pageElementsRef.current.clear();
      selectionContextsRef.current.clear();
      hostRef.current?.replaceChildren();
    },
    [],
  );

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
        const currentSource = sourceRef.current;
        const pageElement = pageElementsRef.current.get(index);
        if (!currentSource || !pageElement) {
          return null;
        }
        const page = await currentSource.getPage(index + 1);
        const session = startPageRender({
          page,
          pageIndex: index,
          pageElement,
          displayWidth: displayWidthRef.current,
          rotation: rotationRef.current,
          deps: {
            createTextLayer: ({ textContentSource, container, viewport }) =>
              currentSource.createTextLayer({
                textContentSource,
                container,
                viewport,
              }),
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
        setRenderError(`无法渲染第 ${index + 1} 页`);
      },
    });
    activeSetRef.current = activeSet;
    return activeSet;
  };

  // Build page placeholder elements (one per page) and restore scroll when the
  // document or layout changes.
  useEffect(() => {
    if (docState !== "ready" || pageCount === 0 || !source) {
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
    const doc = pdfDocAvailable(source);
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
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [docState, layout, pageCount, source]);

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
        callbacksRef.current.onSelectionRejected?.(null);
        emitSelection(null);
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
          <p>{documentError ?? "无法加载 PDF"}</p>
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
    </div>
  );
}

function pdfDocAvailable(source: ReaderPdfSource | null): boolean {
  // The shared source is only non-null once its underlying document is ready.
  return Boolean(source && source.numPages > 0);
}
