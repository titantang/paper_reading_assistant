import { effectiveOutputScale, MAX_CANVAS_PIXELS } from "./pageLayout";

export interface PdfViewportLike {
  width: number;
  height: number;
  scale: number;
  rotation?: number;
  userUnit?: number;
  viewBox: number[];
  convertToPdfPoint(x: number, y: number): number[] | [number, number];
}

export interface PdfRenderTaskLike {
  promise: Promise<void>;
  cancel(): void;
}

export interface PdfPageLike {
  getViewport(params: { scale: number; rotation?: number }): PdfViewportLike;
  render(params: {
    canvas: HTMLCanvasElement;
    viewport: PdfViewportLike;
    transform?: number[];
    intent?: string;
  }): PdfRenderTaskLike;
  streamTextContent(params?: {
    includeMarkedContent?: boolean;
    disableNormalization?: boolean;
  }): unknown;
  cleanup(resetStats?: boolean): boolean;
}

export interface PdfTextLayerLike {
  render(): Promise<void>;
  cancel(): void;
  readonly textDivs: HTMLElement[];
  readonly textContentItemsStr: string[];
}

export interface PageRenderDeps {
  createTextLayer(params: {
    textContentSource: unknown;
    container: HTMLElement;
    viewport: PdfViewportLike;
  }): PdfTextLayerLike;
  getDevicePixelRatio(): number;
  maxCanvasPixels?: number;
}

export interface PageRenderReadyInfo {
  pageIndex: number;
  viewport: PdfViewportLike;
  textDivs: HTMLElement[];
  textItems: string[];
}

export interface PageRenderSession {
  readonly pageIndex: number;
  readonly ready: Promise<void>;
  cancel(): void;
  cleanup(): Promise<void>;
}

export interface StartPageRenderOptions {
  page: PdfPageLike;
  pageIndex: number;
  pageElement: HTMLElement;
  displayWidth: number;
  rotation?: number;
  deps: PageRenderDeps;
  onReady?: (info: PageRenderReadyInfo) => void;
}

/**
 * Render one PDF page into its virtualized wrapper: a capped-resolution canvas
 * plus the PDF.js text layer. The returned session owns cancellation and
 * `page.cleanup()`; callers cancel + clean up when the page leaves the
 * visible prefetch window or when the viewer closes.
 */
export function startPageRender(options: StartPageRenderOptions): PageRenderSession {
  const { page, pageIndex, pageElement, displayWidth, deps, onReady } = options;
  const doc = pageElement.ownerDocument;
  const userRotation = ((options.rotation ?? 0) % 360 + 360) % 360;
  const rawBaseViewport = page.getViewport({ scale: 1 });
  const baseViewport =
    userRotation === 0
      ? rawBaseViewport
      : page.getViewport({
          scale: 1,
          rotation:
            (((rawBaseViewport.rotation ?? 0) + userRotation) % 360 + 360) % 360,
        });
  const scale = baseViewport.width > 0 ? displayWidth / baseViewport.width : 1;
  const viewport =
    userRotation === 0
      ? page.getViewport({ scale })
      : page.getViewport({ scale, rotation: baseViewport.rotation });
  const outputScale = effectiveOutputScale(
    viewport.width,
    viewport.height,
    deps.getDevicePixelRatio(),
    deps.maxCanvasPixels ?? MAX_CANVAS_PIXELS,
  );

  // CSS variables required by PDF.js `setLayerDimensions` / official text-layer CSS.
  const userUnit = viewport.userUnit ?? 1;
  pageElement.style.setProperty("--scale-factor", String(viewport.scale));
  pageElement.style.setProperty("--user-unit", String(userUnit));
  pageElement.style.setProperty("--total-scale-factor", "calc(var(--scale-factor) * var(--user-unit))");
  pageElement.style.setProperty("--scale-round-x", "1px");
  pageElement.style.setProperty("--scale-round-y", "1px");
  pageElement.dataset.mainRotation = String(viewport.rotation ?? 0);

  const canvas = doc.createElement("canvas");
  canvas.className = "pdf-canvas";
  canvas.width = Math.max(1, Math.floor(viewport.width * outputScale));
  canvas.height = Math.max(1, Math.floor(viewport.height * outputScale));
  canvas.style.width = `${viewport.width}px`;
  canvas.style.height = `${viewport.height}px`;

  const textLayerDiv = doc.createElement("div");
  textLayerDiv.className = "textLayer";
  const selectStart = () => textLayerDiv.classList.add("selecting");
  const selectEnd = () => textLayerDiv.classList.remove("selecting");
  textLayerDiv.addEventListener("mousedown", selectStart);
  const view = doc.defaultView;
  view?.addEventListener("mouseup", selectEnd);
  pageElement.replaceChildren(canvas, textLayerDiv);

  let cancelled = false;
  let endOfContent: HTMLDivElement | null = null;

  const renderTask = page.render({
    canvas,
    viewport,
    transform: [outputScale, 0, 0, outputScale, 0, 0],
    intent: "display",
  });
  const textLayer = deps.createTextLayer({
    textContentSource: page.streamTextContent({
      includeMarkedContent: true,
      disableNormalization: true,
    }),
    container: textLayerDiv,
    viewport,
  });

  const ready = (async () => {
    try {
      await Promise.all([renderTask.promise, textLayer.render()]);
    } catch (error) {
      if (cancelled) {
        return;
      }
      throw error;
    }
    if (cancelled) {
      return;
    }
    endOfContent = doc.createElement("div");
    endOfContent.className = "endOfContent";
    textLayerDiv.append(endOfContent);
    onReady?.({
      pageIndex,
      viewport,
      textDivs: [...(textLayer.textDivs ?? [])],
      textItems: [...(textLayer.textContentItemsStr ?? [])],
    });
  })();
  // Cancellation/teardown paths await `ready`; prevent unhandled rejections.
  ready.catch(() => {});

  const cancel = () => {
    if (cancelled) {
      return;
    }
    cancelled = true;
    try {
      renderTask.cancel();
    } catch {
      // Already completed/cancelled.
    }
    try {
      textLayer.cancel();
    } catch {
      // Already completed/cancelled.
    }
  };

  let cleanupPromise: Promise<void> | null = null;
  const cleanup = () => {
    if (cleanupPromise) {
      return cleanupPromise;
    }
    cancel();
    cleanupPromise = (async () => {
      await ready.catch(() => {});
      try {
        page.cleanup();
      } catch {
        // Page cleanup is best-effort during teardown.
      }
      textLayerDiv.removeEventListener("mousedown", selectStart);
      view?.removeEventListener("mouseup", selectEnd);
      canvas.remove();
      textLayerDiv.remove();
      endOfContent?.remove();
    })();
    return cleanupPromise;
  };

  return { pageIndex, ready, cancel, cleanup };
}
