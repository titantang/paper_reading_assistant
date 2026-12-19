import type { NormalizedRect, PageTextSelection } from "./types";

export interface PageTextIndex {
  text: string;
  itemRanges: Array<{ start: number; end: number }>;
}

export interface DomRectLike {
  left: number;
  top: number;
  right: number;
  bottom: number;
  width?: number;
  height?: number;
}

export type NormalizedPdfPoint = [number, number];

/** Maximum characters of page text captured as quote selector context. */
export const QUOTE_CONTEXT_CHARS = 32;

export interface MapDomRangeParams {
  pageIndex: number;
  range: Range;
  textDivs: HTMLElement[];
  textItems: string[];
  pageElement: HTMLElement;
  convertToNormalizedPdfPoint: (x: number, y: number) => NormalizedPdfPoint;
  pageRect?: DomRectLike;
  getClientRects?: (range: Range) => DomRectLike[];
}

/** Concatenated page-level text and each text layer item's [start, end) range. */
export function buildPageTextIndex(items: readonly string[]): PageTextIndex {
  let text = "";
  const itemRanges: PageTextIndex["itemRanges"] = [];
  for (const item of items) {
    const start = text.length;
    text += item;
    itemRanges.push({ start, end: text.length });
  }
  return { text, itemRanges };
}

function clamp01(value: number): number {
  if (!Number.isFinite(value)) {
    return 0;
  }
  return Math.min(1, Math.max(0, value));
}

/** Convert a DOM rectangle into normalized PDF-space [x0,y0,x1,y1] (origin bottom-left). */
export function domRectToNormalizedPdfRect(
  rect: DomRectLike,
  pageRect: DomRectLike,
  convertToNormalizedPdfPoint: (x: number, y: number) => NormalizedPdfPoint,
): NormalizedRect | null {
  const width = rect.right - rect.left;
  const height = rect.bottom - rect.top;
  if (!(width > 0) || !(height > 0)) {
    return null;
  }
  const bottomLeft = convertToNormalizedPdfPoint(
    rect.left - pageRect.left,
    rect.bottom - pageRect.top,
  );
  const topRight = convertToNormalizedPdfPoint(
    rect.right - pageRect.left,
    rect.top - pageRect.top,
  );
  const x0 = clamp01(Math.min(bottomLeft[0], topRight[0]));
  const x1 = clamp01(Math.max(bottomLeft[0], topRight[0]));
  const y0 = clamp01(Math.min(bottomLeft[1], topRight[1]));
  const y1 = clamp01(Math.max(bottomLeft[1], topRight[1]));
  if (!(x1 > x0) || !(y1 > y0)) {
    return null;
  }
  return [x0, y0, x1, y1];
}

function findDivIndex(textDivs: HTMLElement[], node: Node): number {
  for (let index = 0; index < textDivs.length; index += 1) {
    if (textDivs[index].contains(node)) {
      return index;
    }
  }
  return -1;
}

function offsetWithinDiv(div: HTMLElement, node: Node, offset: number): number {
  try {
    const range = div.ownerDocument.createRange();
    range.selectNodeContents(div);
    range.setEnd(node, offset);
    return range.toString().length;
  } catch {
    if (node.nodeType === 3 /* Node.TEXT_NODE */) {
      return Math.min(offset, node.textContent?.length ?? 0);
    }
    return 0;
  }
}

function resolveBoundary(
  textDivs: HTMLElement[],
  textItems: readonly string[],
  node: Node,
  offset: number,
): { itemIndex: number; offset: number } | null {
  const itemIndex = findDivIndex(textDivs, node);
  if (itemIndex === -1) {
    return null;
  }
  const maxOffset = textItems[itemIndex]?.length ?? 0;
  const within = Math.min(maxOffset, Math.max(0, offsetWithinDiv(textDivs[itemIndex], node, offset)));
  return { itemIndex, offset: within };
}

/**
 * Map a DOM Selection range inside one page's PDF.js text layer to page-level
 * character offsets, quote, and normalized PDF-space rectangles. Supports
 * selections spanning multiple text layer items/lines/blocks on the page.
 */
export function mapDomRangeToPageSelection(
  params: MapDomRangeParams,
): PageTextSelection | null {
  const {
    pageIndex,
    range,
    textDivs,
    textItems,
    pageElement,
    convertToNormalizedPdfPoint,
    getClientRects,
  } = params;
  if (range.collapsed || textDivs.length === 0 || textItems.length === 0) {
    return null;
  }
  if (textDivs.length !== textItems.length) {
    // TextLayer keeps these aligned; refuse to guess if they ever diverge.
    return null;
  }
  if (!pageElement.contains(range.commonAncestorContainer)) {
    return null;
  }
  const start = resolveBoundary(
    textDivs,
    textItems,
    range.startContainer,
    range.startOffset,
  );
  const end = resolveBoundary(
    textDivs,
    textItems,
    range.endContainer,
    range.endOffset,
  );
  if (!start || !end) {
    return null;
  }
  const index = buildPageTextIndex(textItems);
  let startItem = start.itemIndex;
  let startOffset = start.offset;
  let endItem = end.itemIndex;
  let endOffset = end.offset;
  if (startItem > endItem || (startItem === endItem && startOffset > endOffset)) {
    [startItem, endItem] = [endItem, startItem];
    [startOffset, endOffset] = [endOffset, startOffset];
  }
  const textStart = index.itemRanges[startItem].start + startOffset;
  const textEnd = index.itemRanges[endItem].start + endOffset;
  if (textEnd <= textStart) {
    return null;
  }
  const quoteExact = index.text.slice(textStart, textEnd);
  if (quoteExact.length === 0) {
    return null;
  }

  const pageRect = params.pageRect ?? pageElement.getBoundingClientRect();
  const rectProvider = getClientRects ?? ((value: Range) => Array.from(value.getClientRects()));
  const domRects = rectProvider(range);
  const rects: NormalizedRect[] = [];
  for (const rect of domRects) {
    const normalized = domRectToNormalizedPdfRect(rect, pageRect, convertToNormalizedPdfPoint);
    if (normalized) {
      rects.push(normalized);
    }
  }
  const quotePrefix = index.text.slice(
    Math.max(0, textStart - QUOTE_CONTEXT_CHARS),
    textStart,
  );
  const quoteSuffix = index.text.slice(
    textEnd,
    textEnd + QUOTE_CONTEXT_CHARS,
  );
  return {
    pageIndex,
    textStart,
    textEnd,
    quoteExact,
    quotePrefix,
    quoteSuffix,
    rects,
  };
}
