import { describe, expect, it } from "vitest";
import {
  adjustZoom,
  clampZoom,
  computePageLayouts,
  computeVisiblePages,
  displayPageWidth,
  effectiveOutputScale,
  progressFromScroll,
  scrollTopForProgress,
  zoomFromProgress,
  MAX_CANVAS_PIXELS,
  PREFETCH_PAGES,
} from "./pageLayout";

const sizes = Array.from({ length: 6 }, () => ({ width: 600, height: 900 }));

describe("reader page layout", () => {
  it("lays out pages with padding and gaps and accumulates total height", () => {
    const layouts = computePageLayouts(sizes.slice(0, 3), 600, { paddingTop: 20, gap: 10 });
    expect(layouts.displayWidth).toBe(600);
    expect(layouts.pages).toEqual([
      { top: 20, height: 900 },
      { top: 930, height: 900 },
      { top: 1840, height: 900 },
    ]);
    expect(layouts.totalHeight).toBe(2760);
  });

  it("renders only visible pages plus a small prefetch window", () => {
    const layouts = computePageLayouts(sizes, 600, { paddingTop: 20, gap: 20 });
    // Page 2 spans [1860, 2760].
    const visible = computeVisiblePages(1900, 800, layouts);
    expect(visible).toEqual([1, 2, 3]);
    expect(PREFETCH_PAGES).toBe(1);

    const atTop = computeVisiblePages(0, 800, layouts);
    expect(atTop).toEqual([0, 1]);

    const atEnd = computeVisiblePages(10000, 800, layouts);
    expect(atEnd).toEqual([4, 5]);
  });

  it("maps scroll position to normalized page progress and back", () => {
    const layouts = computePageLayouts(sizes, 600, { paddingTop: 20, gap: 20 });
    const target = scrollTopForProgress(2, 0.375, layouts);
    const expectedPage = layouts.pages[2];
    expect(target).toBeCloseTo(expectedPage.top + expectedPage.height * 0.375, 5);
    const progress = progressFromScroll(target, layouts);
    expect(progress.pageIndex).toBe(2);
    expect(progress.pageOffset).toBeCloseTo(0.375, 5);
  });

  it("maps gaps and boundaries to a sensible neighboring page", () => {
    const layouts = computePageLayouts(sizes.slice(0, 2), 600, { paddingTop: 20, gap: 40 });
    const gapStart = layouts.pages[0].top + layouts.pages[0].height;
    expect(progressFromScroll(gapStart + 10, layouts)).toEqual({
      pageIndex: 1,
      pageOffset: 0,
    });
    expect(progressFromScroll(0, layouts)).toEqual({ pageIndex: 0, pageOffset: 0 });
    const beyondEnd = layouts.pages[1].top + layouts.pages[1].height + 500;
    expect(progressFromScroll(beyondEnd, layouts)).toEqual({
      pageIndex: 1,
      pageOffset: 1,
    });
    expect(scrollTopForProgress(99, 2, layouts)).toBe(
      layouts.pages[1].top + layouts.pages[1].height,
    );
  });

  it("clamps and steps zoom and derives display width from viewport", () => {
    expect(clampZoom(0.1)).toBe(0.5);
    expect(clampZoom(99)).toBe(2.5);
    expect(clampZoom(Number.NaN)).toBe(1);
    expect(zoomFromProgress(null)).toBe(1);
    expect(zoomFromProgress(1.5)).toBe(1.5);
    expect(adjustZoom(1, 1)).toBe(1.1);
    expect(adjustZoom(2.5, 1)).toBe(2.5);
    expect(adjustZoom(0.5, -1)).toBe(0.5);
    expect(displayPageWidth(1000, 1)).toBe(936);
    expect(displayPageWidth(1000, 1.5)).toBe(1404);
    expect(displayPageWidth(300, 1)).toBe(240);
  });

  it("caps canvas output scale by pixel budget", () => {
    const normal = effectiveOutputScale(600, 900, 1, MAX_CANVAS_PIXELS);
    expect(normal).toBe(1);
    const hidpi = effectiveOutputScale(600, 900, 3, MAX_CANVAS_PIXELS);
    expect(hidpi).toBe(2);
    const huge = effectiveOutputScale(2000, 3000, 2, MAX_CANVAS_PIXELS);
    expect(2000 * 3000 * huge * huge).toBeLessThanOrEqual(MAX_CANVAS_PIXELS + 1);
    expect(huge).toBeLessThan(1);
  });
});
