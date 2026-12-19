import type { Backend } from "../../../lib/backend";
import { extractPageTextBlocks } from "./pipeline";
import {
  fragmentsFromPdfTextContent,
  type PdfJsStructNode,
  type PdfJsTextContent,
} from "./pdfjsAdapter";
import {
  PIPELINE_VERSION,
  TEXT_MODEL_SCHEMA_VERSION,
  type DocumentTextModel,
  type ExtractPageState,
  type PageTextModel,
} from "./types";

export interface PdfRenderViewportLike {
  width: number;
  height: number;
  rotation?: number;
}

export interface PdfTextPageLike {
  getTextContent?(params?: {
    includeMarkedContent?: boolean;
    disableNormalization?: boolean;
  }): Promise<unknown>;
  getStructTree?(): Promise<unknown>;
  getViewport(params: { scale: number }): {
    viewBox?: number[];
    width?: number;
    height?: number;
  };
  render?(params: {
    canvas: HTMLCanvasElement;
    viewport: unknown;
  }): { promise: Promise<void>; cancel?(): void };
  cleanup?(resetStats?: boolean): unknown;
}

export interface PdfTextDocumentLike {
  numPages: number;
  getPage(pageNumber: number): Promise<PdfTextPageLike>;
}

export interface TextExtractionOptions {
  /** Test seam; defaults to rendering page 1 to a small PNG canvas. */
  renderThumbnail?: (doc: PdfTextDocumentLike) => Promise<Uint8Array | null>;
  /**
   * Call page.cleanup() after each page's text content is read. Disabled by
   * the live viewer so extraction never races an active page render.
   */
  cleanupPages?: boolean;
}

export interface TextExtractionOutcome {
  model: DocumentTextModel;
  source: "cache" | "extracted";
}

export const THUMBNAIL_MAX_WIDTH = 240;

/** Shape/version check for cached models; stale or malformed caches re-extract. */
export function isCurrentTextModel(
  model: unknown,
  expectedPageCount?: number,
): model is DocumentTextModel {
  if (!model || typeof model !== "object") {
    return false;
  }
  const candidate = model as Partial<DocumentTextModel>;
  if (candidate.schemaVersion !== TEXT_MODEL_SCHEMA_VERSION) {
    return false;
  }
  if (candidate.pipelineVersion !== PIPELINE_VERSION) {
    return false;
  }
  if (!Array.isArray(candidate.pages) || !Array.isArray(candidate.scannedPages)) {
    return false;
  }
  if (
    expectedPageCount !== undefined &&
    candidate.pages.length !== expectedPageCount
  ) {
    return false;
  }
  return candidate.pages.every((page, index) => {
    if (!page || typeof page !== "object") {
      return false;
    }
    const pageModel = page as Partial<PageTextModel>;
    return (
      pageModel.pageIndex === index &&
      typeof pageModel.isScanned === "boolean" &&
      Array.isArray(pageModel.blocks) &&
      (pageModel.isScanned ? pageModel.blocks.length === 0 : true) &&
      pageModel.blocks.every(
        (block) =>
          block &&
          typeof block === "object" &&
          typeof block.id === "string" &&
          typeof block.kind === "string" &&
          typeof block.text === "string" &&
          typeof block.confidence === "number" &&
          Array.isArray(block.bbox),
      )
    );
  });
}

/**
 * Extract every page of a PDF document into a deterministic Text Block model.
 * Pages are processed in order so reference sections can span page boundaries.
 */
export async function extractDocumentTextModel(
  doc: PdfTextDocumentLike,
  options: { cleanupPages?: boolean } = {},
): Promise<DocumentTextModel> {
  const pages: PageTextModel[] = [];
  let state: ExtractPageState = { inReferences: false };

  for (let pageNumber = 1; pageNumber <= doc.numPages; pageNumber += 1) {
    const page = await doc.getPage(pageNumber);
    const viewport = page.getViewport({ scale: 1 });
    const viewBox =
      viewport.viewBox && viewport.viewBox.length === 4
        ? viewport.viewBox
        : [0, 0, viewport.width ?? 612, viewport.height ?? 792];
    const pageWidth = Math.max(viewBox[2] - viewBox[0], 1);
    const pageHeight = Math.max(viewBox[3] - viewBox[1], 1);

    let textContent: PdfJsTextContent = { items: [], styles: {} };
    if (page.getTextContent) {
      const raw = await page.getTextContent({
        includeMarkedContent: true,
        disableNormalization: true,
      });
      if (raw && typeof raw === "object") {
        textContent = raw as PdfJsTextContent;
      }
    }
    let structTree: PdfJsStructNode | null = null;
    if (page.getStructTree) {
      try {
        structTree = (await page.getStructTree()) as PdfJsStructNode | null;
      } catch {
        structTree = null;
      }
    }
    const fragments = fragmentsFromPdfTextContent(
      textContent,
      viewBox,
      structTree,
    );
    const extracted = extractPageTextBlocks(fragments, {
      pageIndex: pageNumber - 1,
      pageWidth,
      pageHeight,
      isDocumentStart: pageNumber === 1,
      initialState: state,
    });
    pages.push(extracted.page);
    state = extracted.state;
    if (options.cleanupPages !== false) {
      try {
        page.cleanup?.();
      } catch {
        // Page cleanup is best-effort; rendering owns its own cleanup path.
      }
    }
  }

  return {
    schemaVersion: TEXT_MODEL_SCHEMA_VERSION,
    pipelineVersion: PIPELINE_VERSION,
    scannedPages: pages
      .filter((page) => page.isScanned)
      .map((page) => page.pageIndex),
    pages,
  };
}

export async function defaultRenderThumbnail(
  doc: PdfTextDocumentLike,
): Promise<Uint8Array | null> {
  if (doc.numPages < 1 || typeof document === "undefined") {
    return null;
  }
  const page = await doc.getPage(1);
  if (!page.render) {
    return null;
  }
  const baseViewport = page.getViewport({ scale: 1 });
  const baseWidth = baseViewport.width ?? 612;
  const baseHeight = baseViewport.height ?? 792;
  const scale = Math.min(1, THUMBNAIL_MAX_WIDTH / Math.max(baseWidth, 1));
  const viewport = page.getViewport({ scale });
  const width = Math.max(1, Math.round(viewport.width ?? baseWidth * scale));
  const height = Math.max(1, Math.round(viewport.height ?? baseHeight * scale));
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  await page.render({ canvas, viewport }).promise;
  const blob = await new Promise<Blob | null>((resolve) => {
    canvas.toBlob((result) => resolve(result), "image/png");
  });
  if (!blob) {
    return null;
  }
  return new Uint8Array(await blob.arrayBuffer());
}

/**
 * Load the cached Text Block model for a Paper or extract it with PDF.js, then
 * persist both the model and a page thumbnail through Rust cache commands.
 */
export async function loadOrExtractTextModel(
  doc: PdfTextDocumentLike,
  backend: Backend,
  paperId: string,
  options: TextExtractionOptions = {},
): Promise<TextExtractionOutcome> {
  let cached: DocumentTextModel | null = null;
  try {
    cached = await backend.loadTextModel(paperId);
  } catch {
    // A corrupt/stale cache must never block reading; fall back to extraction.
    cached = null;
  }
  if (cached && isCurrentTextModel(cached, doc.numPages)) {
    return { model: cached, source: "cache" };
  }

  const model = await extractDocumentTextModel(doc, {
    cleanupPages: options.cleanupPages,
  });
  await backend.saveTextModel(paperId, model);

  const renderThumbnail = options.renderThumbnail ?? defaultRenderThumbnail;
  const thumbnail = await renderThumbnail(doc);
  if (thumbnail && thumbnail.length > 0) {
    await backend.saveThumbnail(paperId, thumbnail);
  }
  return { model, source: "extracted" };
}
