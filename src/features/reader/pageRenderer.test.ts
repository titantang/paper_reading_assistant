import { describe, expect, it, vi } from "vitest";
import {
  startPageRender,
  type PdfPageLike,
  type PdfRenderTaskLike,
  type PdfTextLayerLike,
  type PdfViewportLike,
} from "./pageRenderer";

function makeViewport(scale: number, extra: Partial<PdfViewportLike> = {}): PdfViewportLike {
  const width = 600 * scale;
  const height = 900 * scale;
  return {
    width,
    height,
    scale,
    rotation: 0,
    userUnit: 1,
    viewBox: [0, 0, 600, 900],
    convertToPdfPoint: (x, y) => [x / scale, 900 - y / scale],
    ...extra,
  };
}

function makePage() {
  let resolveRender!: () => void;
  let rejectRender!: (error: unknown) => void;
  const renderPromise = new Promise<void>((resolve, reject) => {
    resolveRender = resolve;
    rejectRender = reject;
  });
  const renderCancel = vi.fn(() => rejectRender(new Error("cancelled")));
  const renderTask: PdfRenderTaskLike = {
    promise: renderPromise,
    cancel: renderCancel,
  };
  const render = vi.fn(() => renderTask);
  const streamTextContent = vi.fn(() => "stream");
  const cleanup = vi.fn(() => true);
  const page: PdfPageLike = {
    getViewport: vi.fn(({ scale }) => makeViewport(scale)),
    render,
    streamTextContent,
    cleanup,
  };
  return {
    page,
    render,
    renderTask,
    renderCancel,
    streamTextContent,
    cleanup,
    resolveRender,
    rejectRender,
  };
}

function makeTextLayer() {
  const cancel = vi.fn();
  let resolveRender!: () => void;
  let rejectRender!: (error: unknown) => void;
  const renderPromise = new Promise<void>((resolve, reject) => {
    resolveRender = resolve;
    rejectRender = reject;
  });
  const textLayer: PdfTextLayerLike = {
    render: () => renderPromise,
    cancel,
    textDivs: [],
    textContentItemsStr: [],
  };
  return { textLayer, cancel, resolveRender, rejectRender };
}

describe("startPageRender page session", () => {
  it("creates a capped canvas and PDF.js text layer, then cleans up on unrender", async () => {
    const pageElement = document.createElement("div");
    document.body.append(pageElement);
    const fakePage = makePage();
    const fakeText = makeTextLayer();
    const createTextLayer = vi.fn(() => fakeText.textLayer);
    const onReady = vi.fn();

    const session = startPageRender({
      page: fakePage.page,
      pageIndex: 2,
      pageElement,
      displayWidth: 1200,
      deps: { createTextLayer, getDevicePixelRatio: () => 2, maxCanvasPixels: 500_000 },
      onReady,
    });

    expect(fakePage.page.getViewport).toHaveBeenCalledWith({ scale: 1 });
    expect(fakePage.page.getViewport).toHaveBeenCalledWith({ scale: 2 });
    const canvas = pageElement.querySelector("canvas") as HTMLCanvasElement;
    const textLayerDiv = pageElement.querySelector(".textLayer") as HTMLDivElement;
    expect(canvas).not.toBeNull();
    expect(textLayerDiv).not.toBeNull();
    expect(canvas.width * canvas.height).toBeLessThanOrEqual(500_000 + 10);
    expect(fakePage.render).toHaveBeenCalledWith(
      expect.objectContaining({
        canvas,
        intent: "display",
        transform: [expect.any(Number), 0, 0, expect.any(Number), 0, 0],
      }),
    );
    expect(fakePage.streamTextContent).toHaveBeenCalledWith({
      includeMarkedContent: true,
      disableNormalization: true,
    });
    expect(createTextLayer).toHaveBeenCalledWith(
      expect.objectContaining({ container: textLayerDiv, textContentSource: "stream" }),
    );
    expect(pageElement.style.getPropertyValue("--scale-factor")).toBe("2");
    expect(pageElement.style.getPropertyValue("--total-scale-factor")).toBe(
      "calc(var(--scale-factor) * var(--user-unit))",
    );

    fakePage.resolveRender();
    fakeText.resolveRender();
    await session.ready;
    expect(onReady).toHaveBeenCalledOnce();
    expect(textLayerDiv.querySelector(".endOfContent")).not.toBeNull();

    session.cancel();
    expect(fakePage.renderCancel).toHaveBeenCalledOnce();
    expect(fakeText.cancel).toHaveBeenCalledOnce();
    await session.cleanup();
    expect(fakePage.cleanup).toHaveBeenCalledOnce();
    expect(pageElement.querySelector("canvas")).toBeNull();
    expect(pageElement.querySelector(".textLayer")).toBeNull();
    pageElement.remove();
  });

  it("swallows cancellation errors and releases the page even while render is pending", async () => {
    const pageElement = document.createElement("div");
    const fakePage = makePage();
    const fakeText = makeTextLayer();
    const onReady = vi.fn();
    const session = startPageRender({
      page: fakePage.page,
      pageIndex: 0,
      pageElement,
      displayWidth: 600,
      deps: {
        createTextLayer: () => fakeText.textLayer,
        getDevicePixelRatio: () => 1,
      },
      onReady,
    });

    session.cancel();
    fakePage.rejectRender(new Error("aborted"));
    fakeText.rejectRender(new Error("aborted"));
    await session.cleanup();
    await expect(session.ready).resolves.toBeUndefined();
    expect(onReady).not.toHaveBeenCalled();
    expect(fakePage.cleanup).toHaveBeenCalledOnce();
    expect(pageElement.childElementCount).toBe(0);
  });

  it("rejects ready on a real render failure and still cleans up", async () => {
    const pageElement = document.createElement("div");
    const fakePage = makePage();
    const fakeText = makeTextLayer();
    const session = startPageRender({
      page: fakePage.page,
      pageIndex: 0,
      pageElement,
      displayWidth: 600,
      deps: {
        createTextLayer: () => fakeText.textLayer,
        getDevicePixelRatio: () => 1,
      },
    });
    fakePage.rejectRender(new Error("broken page"));
    fakeText.resolveRender();
    await expect(session.ready).rejects.toThrow("broken page");
    await session.cleanup();
    expect(fakePage.cleanup).toHaveBeenCalledOnce();
  });
});
