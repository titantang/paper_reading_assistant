import { describe, expect, it } from "vitest";
import type { Highlight } from "../annotations/types";
import type { PageTextModel } from "../text/types";
import { FLOW_CROSS_PAGE_SELECTION_ERROR, buildFlowPageTextLayout, buildHighlightSegments, mapFlowSelectionBoundaries, mapHighlightToFlowRanges, mapHighlightsToFlow } from "./flowText";

function makePage(): PageTextModel {
  return {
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
        text: "Attention Is All You Need",
        bbox: [0.1, 0.8, 0.9, 0.9],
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
        text: "The dominant sequence transduction models are based on complex recurrent or convolutional neural networks.",
        bbox: [0.1, 0.5, 0.9, 0.75],
        column: 0,
        lineCount: 3,
        translatable: true,
        skipReason: null,
      },
      {
        id: "p0-b2",
        pageIndex: 0,
        blockIndex: 2,
        kind: "body",
        confidence: 0.95,
        text: "We propose a new simple network architecture, the Transformer.",
        bbox: [0.1, 0.2, 0.9, 0.45],
        column: 1,
        lineCount: 2,
        translatable: true,
        skipReason: null,
      },
    ],
  };
}

function makeHighlight(overrides: Partial<Highlight> = {}): Highlight {
  return {
    id: "hl-1",
    paperId: "paper-1",
    pageIndex: 0,
    textStart: 0,
    textEnd: 9,
    quoteExact: "Attention",
    quotePrefix: null,
    quoteSuffix: null,
    rects: [[0.1, 0.8, 0.9, 0.9]],
    colorKey: "yellow",
    translationSnapshot: null,
    anchorStatus: "valid",
    note: null,
    createdAt: "2026-12-19T00:00:00.000Z",
    updatedAt: "2026-12-19T00:00:00.000Z",
    ...overrides,
  };
}

describe("Reading Flow page text layout and Selection mapping", () => {
  it("builds a page-level text layout joined by newlines in reading order", () => {
    const layout = buildFlowPageTextLayout(makePage());
    expect(layout.text).toBe(
      "Attention Is All You Need\nThe dominant sequence transduction models are based on complex recurrent or convolutional neural networks.\nWe propose a new simple network architecture, the Transformer.",
    );
    expect(layout.spans.map((span) => [span.block.id, span.start, span.end])).toEqual([
      ["p0-b0", 0, 25],
      ["p0-b1", 26, 132],
      ["p0-b2", 133, 195],
    ]);
  });

  it("maps a Selection inside one source block to page offsets, quote context, and normalized rects", () => {
    const page = makePage();
    const selection = mapFlowSelectionBoundaries(page, {
      startBlockId: "p0-b1",
      startOffset: 4,
      endBlockId: "p0-b1",
      endOffset: 12,
    });
    expect(selection).not.toBeNull();
    expect(selection?.pageIndex).toBe(0);
    expect(selection?.quoteExact).toBe("dominant");
    expect(selection?.textStart).toBe(30);
    expect(selection?.textEnd).toBe(38);
    const layout = buildFlowPageTextLayout(page);
    expect(selection?.quotePrefix).toBe(layout.text.slice(0, 30));
    expect(selection?.quoteSuffix).toBe(layout.text.slice(38, 70));
    expect(selection?.rects).toEqual([[0.1, 0.5, 0.9, 0.75]]);
  });

  it("allows Selection across adjacent source blocks on the same page regardless of source column", () => {
    const page = makePage();
    const layout = buildFlowPageTextLayout(page);
    const selection = mapFlowSelectionBoundaries(page, {
      startBlockId: "p0-b1",
      startOffset: layout.spans[1].end - layout.spans[1].start - "neural networks.".length,
      endBlockId: "p0-b2",
      endOffset: 17,
    });
    expect(selection).not.toBeNull();
    expect(selection?.quoteExact).toContain("\n");
    expect(selection?.quoteExact.startsWith("neural networks.")).toBe(true);
    expect(selection?.quoteExact.endsWith("We propose a new ")).toBe(true);
    // Both source columns are linearized in Reading Flow; no column rejection.
    expect(selection?.rects).toEqual([
      [0.1, 0.5, 0.9, 0.75],
      [0.1, 0.2, 0.9, 0.45],
    ]);
  });

  it("returns null for an empty/invalid boundary and exposes the cross-page rejection message", () => {
    const page = makePage();
    expect(
      mapFlowSelectionBoundaries(page, {
        startBlockId: "p0-b0",
        startOffset: 3,
        endBlockId: "p0-b0",
        endOffset: 3,
      }),
    ).toBeNull();
    expect(
      mapFlowSelectionBoundaries(page, {
        startBlockId: "missing",
        startOffset: 0,
        endBlockId: "p0-b0",
        endOffset: 3,
      }),
    ).toBeNull();
    expect(FLOW_CROSS_PAGE_SELECTION_ERROR).toContain("请分开选择");
  });
});

describe("Reading Flow highlight mapping", () => {
  it("maps via stored offset first and quote lookup as fallback, preserving block-relative ranges", () => {
    const page = makePage();
    const layout = buildFlowPageTextLayout(page);
    const exactStart = layout.text.indexOf("Transformer");
    const byOffset = makeHighlight({
      textStart: exactStart,
      textEnd: exactStart + "Transformer".length,
      quoteExact: "Transformer",
    });
    const ranges = mapHighlightToFlowRanges(byOffset, page);
    expect(ranges).toEqual([
      {
        highlight: byOffset,
        blockId: "p0-b2",
        start: "We propose a new simple network architecture, the ".length,
        end: "We propose a new simple network architecture, the Transformer".length,
      },
    ]);

    // Stored page offset is stale, but the quote still maps exactly.
    const byQuote = makeHighlight({
      textStart: 9999,
      textEnd: 10008,
      quoteExact: "Attention",
    });
    const quoteRanges = mapHighlightToFlowRanges(byQuote, page);
    expect(quoteRanges?.[0]).toMatchObject({ blockId: "p0-b0", start: 0, end: 9 });
  });

  it("maps across adjacent blocks and tolerates whitespace normalization", () => {
    const page = makePage();
    const multi = makeHighlight({
      textStart: 24,
      textEnd: 34,
      quoteExact: "Need The dominant",
      rects: [
        [0.1, 0.8, 0.9, 0.9],
        [0.1, 0.5, 0.9, 0.75],
      ],
    });
    const ranges = mapHighlightToFlowRanges(multi, page);
    expect(ranges?.map((range) => range.blockId)).toEqual(["p0-b0", "p0-b1"]);

    const spaced = makeHighlight({
      textStart: 0,
      textEnd: 0,
      quoteExact: "The   dominant\nsequence",
    });
    const spacedRanges = mapHighlightToFlowRanges(spaced, page);
    expect(spacedRanges?.[0]).toMatchObject({ blockId: "p0-b1" });
  });

  it("reports unmappable highlights without mutating them and builds topmost highlight segments", () => {
    const page = makePage();
    const unmappable = makeHighlight({
      id: "hl-missing",
      quoteExact: "not present anywhere",
      textStart: 5,
      textEnd: 10,
    });
    const pageTwo = {
      ...page,
      pageIndex: 1,
      blocks: [],
    };
    const missingPage = makeHighlight({
      id: "hl-page2",
      pageIndex: 2,
      quoteExact: "orphaned from model",
    });
    const mapping = mapHighlightsToFlow([unmappable, missingPage], new Map([
      [0, page],
      [1, pageTwo],
    ]));
    expect(mapping.unmappableCount).toBe(2);
    expect(unmappable.anchorStatus).toBe("valid");

    const first = makeHighlight({
      id: "hl-a",
      textStart: 0,
      textEnd: 12,
      quoteExact: "Attention Is",
      createdAt: "2026-12-19T00:00:00.000Z",
    });
    const second = makeHighlight({
      id: "hl-b",
      textStart: 8,
      textEnd: 16,
      quoteExact: "n Is All",
      colorKey: "blue",
      createdAt: "2026-12-19T00:00:01.000Z",
    });
    const ranges = [
      ...(mapHighlightToFlowRanges(first, page) ?? []),
      ...(mapHighlightToFlowRanges(second, page) ?? []),
    ];
    const segments = buildHighlightSegments("Attention Is All", ranges);
    expect(segments.map((segment) => [segment.text, segment.highlight?.id ?? null])).toEqual([
      ["Attentio", "hl-a"],
      ["n Is All", "hl-b"],
    ]);
  });
});
