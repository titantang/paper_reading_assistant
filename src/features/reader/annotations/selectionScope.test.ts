import { describe, expect, it } from "vitest";
import type { PageTextModel, TextBlock } from "../text/types";
import { selectionSpansMultipleColumns } from "./selectionScope";

function block(
  id: string,
  column: number,
  bbox: [number, number, number, number],
): TextBlock {
  return {
    id,
    pageIndex: 0,
    blockIndex: 0,
    kind: "body",
    confidence: 0.9,
    text: id,
    bbox,
    column,
    lineCount: 2,
    translatable: true,
    skipReason: null,
  };
}

const page: PageTextModel = {
  pageIndex: 0,
  isScanned: false,
  width: 612,
  height: 792,
  blocks: [
    block("left-1", 0, [0.08, 0.6, 0.47, 0.72]),
    block("left-2", 0, [0.08, 0.45, 0.47, 0.58]),
    block("right-1", 1, [0.52, 0.45, 0.92, 0.58]),
  ],
};

describe("selection column scope", () => {
  it("allows multi-line selections across adjacent blocks in one column", () => {
    expect(
      selectionSpansMultipleColumns(
        {
          pageIndex: 0,
          textStart: 0,
          textEnd: 20,
          quoteExact: "line one\nline two",
          rects: [
            [0.1, 0.62, 0.44, 0.7],
            [0.1, 0.47, 0.44, 0.56],
          ],
        },
        page,
      ),
    ).toBe(false);
  });

  it("rejects selections that touch two columns", () => {
    expect(
      selectionSpansMultipleColumns(
        {
          pageIndex: 0,
          textStart: 0,
          textEnd: 40,
          quoteExact: "left column right column",
          rects: [
            [0.1, 0.47, 0.44, 0.56],
            [0.55, 0.47, 0.9, 0.56],
          ],
        },
        page,
      ),
    ).toBe(true);
    expect(
      selectionSpansMultipleColumns(
        {
          pageIndex: 0,
          textStart: 0,
          textEnd: 40,
          quoteExact: "spanning",
          rects: [[0.1, 0.47, 0.9, 0.56]],
        },
        page,
      ),
    ).toBe(true);
  });
});
