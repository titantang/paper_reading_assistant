import { describe, expect, it } from "vitest";
import {
  buildPageTextIndex,
  domRectToNormalizedPdfRect,
  mapDomRangeToPageSelection,
  type DomRectLike,
} from "./selectionMapping";

const pageRect: DomRectLike = { left: 0, top: 0, right: 600, bottom: 900 };

// Test converter maps CSS coordinates in a 600x900 page to normalized
// PDF-space with origin bottom-left.
const convert = (x: number, y: number): [number, number] => [x / 600, 1 - y / 900];

describe("page text index", () => {
  it("joins text layer items with contiguous character ranges", () => {
    const index = buildPageTextIndex(["Hello ", "world", "!"]);
    expect(index.text).toBe("Hello world!");
    expect(index.itemRanges).toEqual([
      { start: 0, end: 6 },
      { start: 6, end: 11 },
      { start: 11, end: 12 },
    ]);
  });
});

describe("normalized PDF-space rectangle mapping", () => {
  it("converts DOM coordinates to bottom-left normalized rectangles and skips empty rects", () => {
    const rect = { left: 60, top: 90, right: 300, bottom: 180 };
    const normalized = domRectToNormalizedPdfRect(rect, pageRect, convert)!;
    expect(normalized[0]).toBeCloseTo(0.1, 6);
    expect(normalized[1]).toBeCloseTo(0.8, 6);
    expect(normalized[2]).toBeCloseTo(0.5, 6);
    expect(normalized[3]).toBeCloseTo(0.9, 6);

    expect(
      domRectToNormalizedPdfRect({ left: 10, top: 10, right: 10, bottom: 20 }, pageRect, convert),
    ).toBeNull();
    expect(
      domRectToNormalizedPdfRect({ left: 10, top: 10, right: 20, bottom: 10 }, pageRect, convert),
    ).toBeNull();
  });

  it("clamps rectangles crossing the page bounds", () => {
    const normalized = domRectToNormalizedPdfRect(
      { left: -20, top: -10, right: 700, bottom: 1000 },
      pageRect,
      convert,
    )!;
    expect(normalized).toEqual([0, 0, 1, 1]);
  });
});

describe("DOM selection to page-level selection mapping", () => {
  function buildPage() {
    const pageElement = document.createElement("div");
    const firstDiv = document.createElement("span");
    const firstText = document.createTextNode("Attention ");
    firstDiv.append(firstText);
    const secondDiv = document.createElement("span");
    const secondText = document.createTextNode("is all you need.");
    secondDiv.append(secondText);
    pageElement.append(firstDiv, secondDiv);
    document.body.append(pageElement);
    return { pageElement, firstDiv, firstText, secondDiv, secondText };
  }

  it("maps a cross-line/cross-block selection to offsets, quote, and rects", () => {
    const { pageElement, firstText, secondText } = buildPage();
    const textDivs = Array.from(pageElement.querySelectorAll("span"));
    const textItems = ["Attention ", "is all you need."];
    const range = document.createRange();
    range.setStart(firstText, 3);
    range.setEnd(secondText, 6);

    const selection = mapDomRangeToPageSelection({
      pageIndex: 1,
      range,
      textDivs,
      textItems,
      pageElement,
      convertToNormalizedPdfPoint: convert,
      pageRect,
      getClientRects: () => [
        { left: 60, top: 90, right: 300, bottom: 120 },
        { left: 60, top: 130, right: 220, bottom: 160 },
        { left: 0, top: 0, right: 0, bottom: 0 },
      ],
    });

    expect(selection).not.toBeNull();
    expect(selection!.pageIndex).toBe(1);
    expect(selection!.textStart).toBe(3);
    expect(selection!.textEnd).toBe(16);
    expect(selection!.quoteExact).toBe("ention is all");
    expect(selection!.quotePrefix).toBe("Att");
    expect(selection!.quoteSuffix).toBe(" you need.");
    expect(selection!.rects).toHaveLength(2);
    expect(selection!.rects[0][0]).toBeCloseTo(0.1, 6);
    expect(selection!.rects[0][1]).toBeCloseTo(1 - 120 / 900, 6);
    expect(selection!.rects[0][3]).toBeCloseTo(1 - 90 / 900, 6);
    expect(selection!.rects[1][2]).toBeCloseTo(220 / 600, 6);
    pageElement.remove();
  });

  it("returns null for collapsed, out-of-page, or empty selections", () => {
    const { pageElement, firstDiv, firstText } = buildPage();
    const textDivs = [firstDiv];
    const textItems = ["Attention "];
    const collapsed = document.createRange();
    collapsed.setStart(firstText, 2);
    collapsed.collapse(true);
    expect(
      mapDomRangeToPageSelection({
        pageIndex: 0,
        range: collapsed,
        textDivs,
        textItems,
        pageElement,
        convertToNormalizedPdfPoint: convert,
        pageRect,
      }),
    ).toBeNull();

    const outside = document.createElement("p");
    outside.textContent = "outside";
    document.body.append(outside);
    const outsideRange = document.createRange();
    outsideRange.selectNodeContents(outside);
    expect(
      mapDomRangeToPageSelection({
        pageIndex: 0,
        range: outsideRange,
        textDivs,
        textItems,
        pageElement,
        convertToNormalizedPdfPoint: convert,
        pageRect,
      }),
    ).toBeNull();

    const mismatched = document.createRange();
    mismatched.setStart(firstText, 0);
    mismatched.setEnd(firstText, 5);
    expect(
      mapDomRangeToPageSelection({
        pageIndex: 0,
        range: mismatched,
        textDivs,
        textItems: ["Attention ", "extra"],
        pageElement,
        convertToNormalizedPdfPoint: convert,
        pageRect,
      }),
    ).toBeNull();
    outside.remove();
    pageElement.remove();
  });

  it("handles a selection within a single item and empty rect lists", () => {
    const { pageElement, firstText } = buildPage();
    const textDivs = Array.from(pageElement.querySelectorAll("span"));
    const textItems = ["Attention ", "is all you need."];
    const range = document.createRange();
    range.setStart(firstText, 0);
    range.setEnd(firstText, 9);
    const selection = mapDomRangeToPageSelection({
      pageIndex: 0,
      range,
      textDivs,
      textItems,
      pageElement,
      convertToNormalizedPdfPoint: convert,
      pageRect,
      getClientRects: () => [],
    })!;
    expect(selection.textStart).toBe(0);
    expect(selection.textEnd).toBe(9);
    expect(selection.quoteExact).toBe("Attention");
    expect(selection.rects).toEqual([]);
    pageElement.remove();
  });
});
