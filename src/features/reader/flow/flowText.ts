import type { Highlight } from "../annotations/types";
import { QUOTE_CONTEXT_CHARS } from "../selectionMapping";
import type { PageTextModel, TextBlock } from "../text/types";
import type { NormalizedRect, PageTextSelection } from "../types";

export const FLOW_CROSS_PAGE_SELECTION_ERROR =
  "跨页选择不被支持，请分开选择。";

export interface FlowPageSpan {
  block: TextBlock;
  start: number;
  end: number;
}

export interface FlowPageTextLayout {
  pageIndex: number;
  text: string;
  spans: FlowPageSpan[];
}

/**
 * Build the page-level character layout used for Reading Flow Selection and
 * Highlight mapping. Mirrors Rust `build_page_layout`: non-empty Text Blocks in
 * reading order joined by a single newline, using UTF-16 offsets (JS string
 * indices) so offsets stay compatible with Original-mode reanchoring.
 */
export function buildFlowPageTextLayout(page: PageTextModel): FlowPageTextLayout {
  let text = "";
  const spans: FlowPageSpan[] = [];
  for (const block of page.blocks) {
    if (!block.text) continue;
    if (text.length > 0) {
      text += "\n";
    }
    const start = text.length;
    text += block.text;
    spans.push({ block, start, end: text.length });
  }
  return { pageIndex: page.pageIndex, text, spans };
}

export interface FlowSelectionBoundary {
  startBlockId: string;
  startOffset: number;
  endBlockId: string;
  endOffset: number;
}

function clampOffset(offset: number, length: number): number {
  if (!Number.isFinite(offset)) return 0;
  return Math.min(length, Math.max(0, Math.trunc(offset)));
}

/**
 * Map block-relative Selection boundaries in Reading Flow to a page-level
 * `PageTextSelection` compatible with Highlight storage and Original mode.
 * Adjacent blocks on one page are allowed; source columns are intentionally
 * ignored because Reading Flow linearizes them.
 */
export function mapFlowSelectionBoundaries(
  page: PageTextModel,
  boundary: FlowSelectionBoundary,
): PageTextSelection | null {
  const layout = buildFlowPageTextLayout(page);
  if (!layout.text) return null;
  const startSpan = layout.spans.find(
    (span) => span.block.id === boundary.startBlockId,
  );
  const endSpan = layout.spans.find(
    (span) => span.block.id === boundary.endBlockId,
  );
  if (!startSpan || !endSpan) return null;

  let start =
    startSpan.start +
    clampOffset(boundary.startOffset, startSpan.block.text.length);
  let end =
    endSpan.start + clampOffset(boundary.endOffset, endSpan.block.text.length);
  if (start > end) {
    [start, end] = [end, start];
  }
  if (end <= start) return null;
  const quoteExact = layout.text.slice(start, end);
  if (quoteExact.trim().length === 0) return null;

  const rects: NormalizedRect[] = [];
  const seen = new Set<string>();
  for (const span of layout.spans) {
    if (span.start < end && span.end > start) {
      const key = span.block.bbox.join(",");
      if (!seen.has(key)) {
        seen.add(key);
        rects.push(span.block.bbox);
      }
    }
  }
  if (rects.length === 0) return null;

  return {
    pageIndex: page.pageIndex,
    textStart: start,
    textEnd: end,
    quoteExact,
    quotePrefix: layout.text.slice(
      Math.max(0, start - QUOTE_CONTEXT_CHARS),
      start,
    ),
    quoteSuffix: layout.text.slice(end, end + QUOTE_CONTEXT_CHARS),
    rects,
  };
}

interface FlowBoundaryElement {
  kind: "source" | "translation";
  pageIndex: number;
  blockId: string;
  element: HTMLElement;
}

function findBoundaryElement(
  node: Node,
  root: HTMLElement,
): FlowBoundaryElement | null {
  let current: Node | null = node.nodeType === 3 ? node.parentNode : node;
  while (current && current !== root) {
    if (current instanceof HTMLElement) {
      const sourceBlockId = current.dataset.flowSourceBlock;
      const translationBlockId = current.dataset.flowTranslationBlock;
      if (sourceBlockId || translationBlockId) {
        const pageIndex = Number(current.dataset.pageIndex);
        if (!Number.isFinite(pageIndex)) return null;
        return {
          kind: sourceBlockId ? "source" : "translation",
          pageIndex,
          blockId: sourceBlockId ?? translationBlockId ?? "",
          element: current,
        };
      }
    }
    current = current.parentNode;
  }
  return null;
}

function domTextOffsetWithin(
  element: HTMLElement,
  node: Node,
  offset: number,
): number {
  try {
    const range = element.ownerDocument.createRange();
    range.selectNodeContents(element);
    range.setEnd(node, offset);
    return range.toString().length;
  } catch {
    if (node.nodeType === 3 /* Node.TEXT_NODE */) {
      return Math.min(offset, node.textContent?.length ?? 0);
    }
    return 0;
  }
}

export type FlowDomSelectionMapping =
  | { kind: "selection"; selection: PageTextSelection }
  | { kind: "reject"; message: string }
  | null;

/**
 * Map a DOM Selection inside the Reading Flow to source Text Block anchors.
 * Source blocks are selectable HTML text. Translation text in Translated mode
 * also maps back to its source Text Block(s) so highlighting remains anchored
 * to source text in every Translation Mode.
 */
export function mapDomRangeToFlowSelection(params: {
  range: Range;
  root: HTMLElement;
  pages: readonly PageTextModel[];
}): FlowDomSelectionMapping {
  const { range, root, pages } = params;
  if (range.collapsed) return null;
  const startElement = findBoundaryElement(range.startContainer, root);
  const endElement = findBoundaryElement(range.endContainer, root);
  if (!startElement || !endElement) return null;
  if (startElement.pageIndex !== endElement.pageIndex) {
    return { kind: "reject", message: FLOW_CROSS_PAGE_SELECTION_ERROR };
  }
  const page = pages.find((item) => item.pageIndex === startElement.pageIndex);
  if (!page) return null;
  const startSpan = page.blocks.find(
    (block) => block.id === startElement.blockId,
  );
  const endSpan = page.blocks.find(
    (block) => block.id === endElement.blockId,
  );
  if (!startSpan || !endSpan) return null;

  const startOffset =
    startElement.kind === "source"
      ? domTextOffsetWithin(
          startElement.element,
          range.startContainer,
          range.startOffset,
        )
      : 0;
  const endOffset =
    endElement.kind === "source"
      ? domTextOffsetWithin(
          endElement.element,
          range.endContainer,
          range.endOffset,
        )
      : endSpan.text.length;

  const selection = mapFlowSelectionBoundaries(page, {
    startBlockId: startElement.blockId,
    startOffset,
    endBlockId: endElement.blockId,
    endOffset,
  });
  return selection ? { kind: "selection", selection } : null;
}

export function zOrderHighlights<T extends Pick<Highlight, "id" | "createdAt">>(
  highlights: readonly T[],
): T[] {
  return [...highlights].sort((left, right) => {
    if (left.createdAt !== right.createdAt) {
      return left.createdAt < right.createdAt ? -1 : 1;
    }
    if (left.id === right.id) return 0;
    return left.id < right.id ? -1 : 1;
  });
}

export interface FlowHighlightRange {
  highlight: Highlight;
  blockId: string;
  /** Block-relative UTF-16 offsets in the source Text Block. */
  start: number;
  end: number;
}

function utf16Slice(text: string, start: number, end: number): string {
  return text.slice(start, end);
}

function scoreCandidate(params: {
  pageText: string;
  start: number;
  end: number;
  storedStart: number;
  prefix: string | null;
  suffix: string | null;
}): number {
  let score = 0;
  if (params.storedStart >= 0 && params.start === params.storedStart) {
    score += 1000;
  }
  if (params.prefix) {
    if (utf16Slice(params.pageText, 0, params.start).endsWith(params.prefix)) {
      score += 200;
    }
  }
  if (params.suffix) {
    if (utf16Slice(params.pageText, params.end, params.pageText.length).startsWith(params.suffix)) {
      score += 200;
    }
  }
  return score;
}

interface NormalizedText {
  text: string;
  starts: number[];
  ends: number[];
}

/** Collapse whitespace runs while preserving a UTF-16 map to the original. */
function normalizeWithMap(source: string): NormalizedText {
  let text = "";
  const starts: number[] = [];
  const ends: number[] = [];
  let position = 0;
  let previousSpace = true;
  for (const ch of source) {
    const start = position;
    const end = start + ch.length;
    position = end;
    if (/\s/.test(ch)) {
      if (!previousSpace && text.length > 0) {
        text += " ";
        starts.push(start);
        ends.push(end);
        previousSpace = true;
      } else if (previousSpace && ends.length > 0) {
        ends[ends.length - 1] = end;
      }
    } else {
      text += ch;
      for (let index = 0; index < ch.length; index += 1) {
        starts.push(start);
        ends.push(end);
      }
      previousSpace = false;
    }
  }
  return { text, starts, ends };
}

function normalizeQuote(quote: string): string {
  return normalizeWithMap(quote).text;
}

interface TextMatch {
  start: number;
  end: number;
  score: number;
}

function bestCandidate(
  candidates: TextMatch[],
  pageText: string,
  storedStart: number,
  prefix: string | null,
  suffix: string | null,
): TextMatch | null {
  let best: TextMatch | null = null;
  for (const candidate of candidates) {
    const score = scoreCandidate({
      pageText,
      start: candidate.start,
      end: candidate.end,
      storedStart,
      prefix,
      suffix,
    });
    if (
      !best ||
      score > best.score ||
      (score === best.score && candidate.start >= best.start)
    ) {
      best = { ...candidate, score };
    }
  }
  return best;
}

/**
 * Map an existing source-anchored Highlight into Reading Flow via page layout
 * + stored offset/quote selector. Never mutates the Highlight; returns null
 * when it cannot be located in the reflowed Text Blocks.
 */
export function mapHighlightToFlowRanges(
  highlight: Highlight,
  page: PageTextModel,
): FlowHighlightRange[] | null {
  const layout = buildFlowPageTextLayout(page);
  if (!layout.text || !highlight.quoteExact) return null;

  let match: TextMatch | null = null;
  if (
    highlight.textStart >= 0 &&
    highlight.textEnd > highlight.textStart &&
    highlight.textEnd <= layout.text.length &&
    layout.text.slice(highlight.textStart, highlight.textEnd) ===
      highlight.quoteExact
  ) {
    match = {
      start: highlight.textStart,
      end: highlight.textEnd,
      score: scoreCandidate({
        pageText: layout.text,
        start: highlight.textStart,
        end: highlight.textEnd,
        storedStart: highlight.textStart,
        prefix: highlight.quotePrefix,
        suffix: highlight.quoteSuffix,
      }),
    };
  }
  if (!match) {
    const exactCandidates: TextMatch[] = [];
    let searchFrom = 0;
    while (searchFrom <= layout.text.length) {
      const index = layout.text.indexOf(highlight.quoteExact, searchFrom);
      if (index === -1) break;
      exactCandidates.push({
        start: index,
        end: index + highlight.quoteExact.length,
        score: 0,
      });
      searchFrom = index + Math.max(1, highlight.quoteExact.length);
    }
    match = bestCandidate(
      exactCandidates,
      layout.text,
      highlight.textStart,
      highlight.quotePrefix,
      highlight.quoteSuffix,
    );
  }
  if (!match) {
    const normalizedText = normalizeWithMap(layout.text);
    const normalizedQuote = normalizeQuote(highlight.quoteExact);
    if (normalizedQuote) {
      const normalizedCandidates: TextMatch[] = [];
      let searchFrom = 0;
      while (searchFrom <= normalizedText.text.length) {
        const index = normalizedText.text.indexOf(normalizedQuote, searchFrom);
        if (index === -1) break;
        const endIndex = index + normalizedQuote.length - 1;
        if (index < normalizedText.starts.length && endIndex < normalizedText.ends.length) {
          normalizedCandidates.push({
            start: normalizedText.starts[index],
            end: normalizedText.ends[endIndex],
            score: 0,
          });
        }
        searchFrom = index + Math.max(1, normalizedQuote.length);
      }
      match = bestCandidate(
        normalizedCandidates,
        layout.text,
        highlight.textStart,
        highlight.quotePrefix,
        highlight.quoteSuffix,
      );
    }
  }
  if (!match || match.end <= match.start) return null;

  const ranges: FlowHighlightRange[] = [];
  for (const span of layout.spans) {
    const overlapStart = Math.max(match.start, span.start);
    const overlapEnd = Math.min(match.end, span.end);
    if (overlapEnd > overlapStart) {
      ranges.push({
        highlight,
        blockId: span.block.id,
        start: overlapStart - span.start,
        end: overlapEnd - span.start,
      });
    }
  }
  return ranges.length > 0 ? ranges : null;
}

export interface FlowHighlightMapping {
  rangesByBlock: Map<string, FlowHighlightRange[]>;
  unmappableCount: number;
}

export function mapHighlightsToFlow(
  highlights: readonly Highlight[],
  pagesByIndex: ReadonlyMap<number, PageTextModel>,
): FlowHighlightMapping {
  const rangesByBlock = new Map<string, FlowHighlightRange[]>();
  let unmappableCount = 0;
  for (const highlight of zOrderHighlights(highlights)) {
    const page = pagesByIndex.get(highlight.pageIndex);
    const ranges = page ? mapHighlightToFlowRanges(highlight, page) : null;
    if (!ranges) {
      unmappableCount += 1;
      continue;
    }
    for (const range of ranges) {
      const existing = rangesByBlock.get(range.blockId) ?? [];
      existing.push(range);
      rangesByBlock.set(range.blockId, existing);
    }
  }
  return { rangesByBlock, unmappableCount };
}

export interface FlowHighlightSegment {
  text: string;
  highlight: Highlight | null;
  start: number;
  end: number;
}

/**
 * Split a source block's text into segments for rendering Highlight marks.
 * Overlaps resolve deterministically to the topmost (latest-created) Highlight.
 */
export function buildHighlightSegments(
  text: string,
  ranges: readonly FlowHighlightRange[],
): FlowHighlightSegment[] {
  if (!text) return [];
  const sorted = zOrderHighlights(ranges.map((range) => range.highlight));
  const order = new Map(sorted.map((highlight, index) => [highlight.id, index]));
  const orderedRanges = [...ranges].sort(
    (left, right) =>
      (order.get(left.highlight.id) ?? 0) - (order.get(right.highlight.id) ?? 0),
  );
  const boundaries = new Set<number>([0, text.length]);
  for (const range of orderedRanges) {
    boundaries.add(Math.min(text.length, Math.max(0, range.start)));
    boundaries.add(Math.min(text.length, Math.max(0, range.end)));
  }
  const positions = [...boundaries].sort((left, right) => left - right);
  const segments: FlowHighlightSegment[] = [];
  for (let index = 0; index < positions.length - 1; index += 1) {
    const start = positions[index];
    const end = positions[index + 1];
    if (end <= start) continue;
    let topmost: Highlight | null = null;
    for (const range of orderedRanges) {
      if (range.start <= start && range.end >= end) {
        topmost = range.highlight;
      }
    }
    const textSlice = text.slice(start, end);
    const previous = segments[segments.length - 1];
    if (
      previous &&
      (previous.highlight?.id ?? null) === (topmost?.id ?? null) &&
      previous.end === start
    ) {
      previous.text += textSlice;
      previous.end = end;
    } else {
      segments.push({ text: textSlice, highlight: topmost, start, end });
    }
  }
  return segments;
}
