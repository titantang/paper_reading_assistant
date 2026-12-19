import type { PageTextModel, TextBlock } from "../text/types";

export const MIN_READING_FONT_SCALE = 0.7;
export const MAX_READING_FONT_SCALE = 2.0;
export const READING_FONT_SCALE_STEP = 0.1;
export const DEFAULT_READING_FONT_SCALE = 1;
/** Stable viewport reading line used instead of visible-area thresholds. */
export const READING_REFERENCE_RATIO = 0.35;

export function clampReadingFontScale(scale: number): number {
  if (!Number.isFinite(scale)) return DEFAULT_READING_FONT_SCALE;
  return Math.min(MAX_READING_FONT_SCALE, Math.max(MIN_READING_FONT_SCALE, scale));
}

export function readingFontScaleFromProgress(
  scale: number | null | undefined,
): number {
  return scale === null || scale === undefined
    ? DEFAULT_READING_FONT_SCALE
    : clampReadingFontScale(scale);
}

export function adjustReadingFontScale(
  scale: number,
  direction: 1 | -1,
): number {
  const next =
    Math.round(
      (clampReadingFontScale(scale) +
        direction * READING_FONT_SCALE_STEP) *
        100,
    ) / 100;
  return clampReadingFontScale(next);
}

function blockVerticalRange(block: TextBlock): {
  top: number;
  bottom: number;
  height: number;
} {
  const top = Math.min(1, Math.max(0, 1 - block.bbox[3]));
  const bottom = Math.min(1, Math.max(top, 1 - block.bbox[1]));
  return { top, bottom, height: bottom - top };
}

/**
 * Locate the nearest Text Block to a normalized page offset (0 = page top,
 * 1 = page bottom) so mode switches and legacy progress restore by block, not
 * just at page top. Uses the PDF-space block geometry already in the model.
 */
export function findNearestBlockForPageOffset(
  page: PageTextModel | null | undefined,
  pageOffset: number,
): TextBlock | null {
  if (!page || page.blocks.length === 0) return null;
  const offset = Number.isFinite(pageOffset)
    ? Math.min(1, Math.max(0, pageOffset))
    : 0;
  let best: TextBlock | null = null;
  let bestDistance = Number.POSITIVE_INFINITY;
  for (const block of page.blocks) {
    if (!block.text) continue;
    const { top, bottom } = blockVerticalRange(block);
    const distance =
      offset < top ? top - offset : offset > bottom ? offset - bottom : 0;
    if (distance < bestDistance) {
      best = block;
      bestDistance = distance;
    }
  }
  return best;
}

/**
 * Normalized page offset corresponding to a block-relative offset, compatible
 * with Original mode's `page_index + normalized page_offset` progress.
 */
export function pageOffsetForBlock(
  block: TextBlock,
  blockOffset: number | null | undefined,
): number {
  const { top, height } = blockVerticalRange(block);
  const offset = Number.isFinite(blockOffset ?? 0)
    ? Math.min(1, Math.max(0, blockOffset ?? 0))
    : 0;
  return Math.min(1, Math.max(0, top + height * offset));
}

export interface FlowRestoreTarget {
  pageIndex: number;
  blockId: string | null;
  blockOffset: number | null;
}

export function findFlowBlockById(
  pages: readonly PageTextModel[],
  blockId: string | null | undefined,
): { pageIndex: number; block: TextBlock } | null {
  if (!blockId) return null;
  for (const page of pages) {
    const block = page.blocks.find((item) => item.id === blockId);
    if (block) return { pageIndex: page.pageIndex, block };
  }
  return null;
}

/**
 * Resolve where Reading Flow should scroll on open/mode switch:
 * - a saved Reading Flow anchor (Text Block ID + offset) wins when requested
 *   and still present in the model;
 * - otherwise fall back to the current page + nearest Text Block.
 */
export function resolveReadingFlowRestoreTarget(
  pages: readonly PageTextModel[],
  input: {
    pageIndex: number;
    pageOffset: number;
    flowBlockId: string | null;
    flowBlockOffset: number | null;
    preferSavedFlowAnchor: boolean;
  },
): FlowRestoreTarget {
  if (input.preferSavedFlowAnchor) {
    const saved = findFlowBlockById(pages, input.flowBlockId);
    if (saved) {
      return {
        pageIndex: saved.pageIndex,
        blockId: saved.block.id,
        blockOffset: Number.isFinite(input.flowBlockOffset ?? 0)
          ? Math.min(1, Math.max(0, input.flowBlockOffset ?? 0))
          : 0,
      };
    }
  }
  const pageIndex = Math.max(0, Math.trunc(input.pageIndex));
  const page = pages.find((item) => item.pageIndex === pageIndex);
  const nearest = findNearestBlockForPageOffset(page, input.pageOffset);
  if (nearest) {
    const { top, bottom } = blockVerticalRange(nearest);
    const offset = Math.min(1, Math.max(0, input.pageOffset));
    const blockOffset =
      offset >= top && offset <= bottom && bottom > top
        ? (offset - top) / (bottom - top)
        : 0;
    return {
      pageIndex: nearest.pageIndex,
      blockId: nearest.id,
      blockOffset,
    };
  }
  return { pageIndex, blockId: null, blockOffset: null };
}

export interface FlowPageReferenceRect {
  pageIndex: number;
  top: number;
  bottom: number;
}

export interface FlowBlockReferenceRect {
  blockId: string;
  top: number;
  bottom: number;
}

function distanceToRange(value: number, top: number, bottom: number): number {
  if (value < top) return top - value;
  if (value > bottom) return value - bottom;
  return 0;
}

/**
 * Determine the current PDF page from a single viewport reading reference
 * line. One line crosses one page at a time, so variable-height pages do not
 * flicker between pages based on visible-area thresholds.
 */
export function pageIndexAtReference(
  referenceY: number,
  rects: readonly FlowPageReferenceRect[],
): number | null {
  if (rects.length === 0) return null;
  for (const rect of rects) {
    if (referenceY >= rect.top && referenceY < rect.bottom) {
      return rect.pageIndex;
    }
  }
  let best = rects[0];
  let bestDistance = distanceToRange(referenceY, best.top, best.bottom);
  for (const rect of rects.slice(1)) {
    const distance = distanceToRange(referenceY, rect.top, rect.bottom);
    if (distance < bestDistance) {
      best = rect;
      bestDistance = distance;
    }
  }
  return best.pageIndex;
}

export function anchorAtReference(
  referenceY: number,
  rects: readonly FlowBlockReferenceRect[],
): { blockId: string; blockOffset: number } | null {
  if (rects.length === 0) return null;
  let best = rects[0];
  let bestDistance = distanceToRange(referenceY, best.top, best.bottom);
  for (const rect of rects.slice(1)) {
    const distance = distanceToRange(referenceY, rect.top, rect.bottom);
    if (distance < bestDistance) {
      best = rect;
      bestDistance = distance;
    }
  }
  const height = best.bottom - best.top;
  const offset =
    height > 0
      ? Math.min(1, Math.max(0, (referenceY - best.top) / height))
      : referenceY < best.top
        ? 0
        : 1;
  return { blockId: best.blockId, blockOffset: offset };
}
