import { describe, expect, it } from "vitest";
import type { PageTextModel } from "../text/types";
import {
  adjustReadingFontScale,
  anchorAtReference,
  findNearestBlockForPageOffset,
  pageIndexAtReference,
  pageOffsetForBlock,
  readingFontScaleFromProgress,
  resolveReadingFlowRestoreTarget,
} from "./readingFlowProgress";

function makePages(): PageTextModel[] {
  return [
    {
      pageIndex: 0,
      isScanned: false,
      width: 612,
      height: 792,
      blocks: [
        {
          id: "p0-b0",
          pageIndex: 0,
          blockIndex: 0,
          kind: "title",
          confidence: 0.95,
          text: "Title",
          bbox: [0.1, 0.85, 0.9, 0.95],
          column: 0,
          lineCount: 1,
          translatable: true,
          skipReason: null,
        },
        {
          id: "p0-b1",
          pageIndex: 0,
          blockIndex: 1,
          kind: "body",
          confidence: 0.95,
          text: "Body paragraph",
          bbox: [0.1, 0.45, 0.9, 0.75],
          column: 0,
          lineCount: 3,
          translatable: true,
          skipReason: null,
        },
      ],
    },
    {
      pageIndex: 1,
      isScanned: false,
      width: 612,
      height: 792,
      blocks: [
        {
          id: "p1-b0",
          pageIndex: 1,
          blockIndex: 0,
          kind: "body",
          confidence: 0.95,
          text: "Second page body",
          bbox: [0.1, 0.2, 0.9, 0.8],
          column: 0,
          lineCount: 5,
          translatable: true,
          skipReason: null,
        },
      ],
    },
  ];
}

describe("Reading Flow font scale and restore anchors", () => {
  it("clamps and steps the shared reading font scale independently", () => {
    expect(readingFontScaleFromProgress(null)).toBe(1);
    expect(readingFontScaleFromProgress(1.4)).toBe(1.4);
    expect(adjustReadingFontScale(1, 1)).toBe(1.1);
    expect(adjustReadingFontScale(1, -1)).toBe(0.9);
    expect(adjustReadingFontScale(2, 1)).toBe(2);
    expect(adjustReadingFontScale(0.7, -1)).toBe(0.7);
    expect(adjustReadingFontScale(Number.NaN, 1)).toBe(1.1);
  });

  it("finds the nearest Text Block to an Original page offset", () => {
    const [page0] = makePages();
    // Top of page -> title block; span 0.25..0.45 -> body; below body -> body.
    expect(findNearestBlockForPageOffset(page0, 0)?.id).toBe("p0-b0");
    expect(findNearestBlockForPageOffset(page0, 0.3)?.id).toBe("p0-b1");
    expect(findNearestBlockForPageOffset(page0, 0.9)?.id).toBe("p0-b1");
    expect(pageOffsetForBlock(page0.blocks[1], 0.5)).toBeCloseTo(0.4, 5);
  });

  it("restores a saved Text Block anchor first and falls back to page nearest block", () => {
    const pages = makePages();
    expect(
      resolveReadingFlowRestoreTarget(pages, {
        pageIndex: 0,
        pageOffset: 0,
        flowBlockId: "p1-b0",
        flowBlockOffset: 0.4,
        preferSavedFlowAnchor: true,
      }),
    ).toEqual({ pageIndex: 1, blockId: "p1-b0", blockOffset: 0.4 });

    // Missing/stale saved block falls back to nearest block of current page.
    expect(
      resolveReadingFlowRestoreTarget(pages, {
        pageIndex: 0,
        pageOffset: 0.4,
        flowBlockId: "gone",
        flowBlockOffset: 0.2,
        preferSavedFlowAnchor: true,
      }),
    ).toEqual({ pageIndex: 0, blockId: "p0-b1", blockOffset: 0.5 });

    // Mode switch from Original ignores a stale saved flow anchor.
    expect(
      resolveReadingFlowRestoreTarget(pages, {
        pageIndex: 1,
        pageOffset: 0.5,
        flowBlockId: "p0-b0",
        flowBlockOffset: 0,
        preferSavedFlowAnchor: false,
      }),
    ).toEqual({ pageIndex: 1, blockId: "p1-b0", blockOffset: 0.5 });

    // Scanned/empty page has no blocks: restore to the page itself.
    const scanned = [...pages, { ...pages[1], pageIndex: 2, blocks: [], isScanned: true }];
    expect(
      resolveReadingFlowRestoreTarget(scanned, {
        pageIndex: 2,
        pageOffset: 0.4,
        flowBlockId: null,
        flowBlockOffset: null,
        preferSavedFlowAnchor: true,
      }),
    ).toEqual({ pageIndex: 2, blockId: null, blockOffset: null });
  });
});

describe("Reading Flow current page and anchor from a reading reference line", () => {
  const pageRects = [
    { pageIndex: 0, top: 0, bottom: 300 },
    { pageIndex: 1, top: 300, bottom: 900 },
    { pageIndex: 2, top: 900, bottom: 1100 },
  ];

  it("determines current page from a single stable reference line, even when several pages are visible", () => {
    expect(pageIndexAtReference(10, pageRects)).toBe(0);
    expect(pageIndexAtReference(299.9, pageRects)).toBe(0);
    expect(pageIndexAtReference(300, pageRects)).toBe(1);
    expect(pageIndexAtReference(600, pageRects)).toBe(1);
    expect(pageIndexAtReference(1000, pageRects)).toBe(2);
    expect(pageIndexAtReference(-50, pageRects)).toBe(0);
    expect(pageIndexAtReference(5000, pageRects)).toBe(2);
    expect(pageIndexAtReference(100, [])).toBeNull();
  });

  it("anchors to the nearest Text Block and a block-relative offset", () => {
    const blockRects = [
      { blockId: "b0", top: 20, bottom: 120 },
      { blockId: "b1", top: 150, bottom: 350 },
    ];
    expect(anchorAtReference(70, blockRects)).toEqual({
      blockId: "b0",
      blockOffset: 0.5,
    });
    expect(anchorAtReference(250, blockRects)).toEqual({
      blockId: "b1",
      blockOffset: 0.5,
    });
    // In the gap, pick the nearest block (top of b1) rather than flipping on
    // other visible pages.
    expect(anchorAtReference(140, blockRects)).toEqual({
      blockId: "b1",
      blockOffset: 0,
    });
    expect(anchorAtReference(10, blockRects)).toEqual({
      blockId: "b0",
      blockOffset: 0,
    });
    expect(anchorAtReference(500, blockRects)).toEqual({
      blockId: "b1",
      blockOffset: 1,
    });
    expect(anchorAtReference(100, [])).toBeNull();
  });
});
