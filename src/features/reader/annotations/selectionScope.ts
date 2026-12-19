import type { PageTextModel } from "../text/types";
import type { PageTextSelection } from "../types";

export const SELECTION_SCOPE_ERROR = "跨栏或跨页选择不被支持，请分开选择。";

function rectsOverlap(
  left: [number, number, number, number],
  right: [number, number, number, number],
): boolean {
  const overlapWidth = Math.min(left[2], right[2]) - Math.max(left[0], right[0]);
  const overlapHeight = Math.min(left[3], right[3]) - Math.max(left[1], right[1]);
  return overlapWidth > 0 && overlapHeight > 0;
}

/**
 * Reject a Selection that touches multiple columns on one page. Multi-line
 * selections across adjacent Text Blocks in the same column remain valid.
 */
export function selectionSpansMultipleColumns(
  selection: Pick<
    PageTextSelection,
    "pageIndex" | "textStart" | "textEnd" | "quoteExact" | "rects"
  >,
  page: PageTextModel | null | undefined,
): boolean {
  if (!page || page.blocks.length === 0 || selection.rects.length === 0) {
    return false;
  }
  const columns = new Set<number>();
  for (const rect of selection.rects) {
    for (const block of page.blocks) {
      if (rectsOverlap(rect, block.bbox)) {
        columns.add(block.column ?? 0);
      }
    }
  }
  return columns.size > 1;
}
