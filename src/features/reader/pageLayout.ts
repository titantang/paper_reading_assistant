import type { ReaderPageProgress } from "./types";

/** Pages rendered around the visible viewport (small prefetch window). */
export const PREFETCH_PAGES = 1;
export const MIN_ZOOM = 0.5;
export const MAX_ZOOM = 2.5;
export const ZOOM_STEP = 0.1;
export const DEFAULT_ZOOM = 1;
/** Hard cap to keep PDF.js canvases within a bounded memory footprint. */
export const MAX_CANVAS_PIXELS = 4_000_000;
/** Passed to PDF.js `canvasMaxAreaInBytes` so image resizing uses the same cap. */
export const MAX_CANVAS_AREA_BYTES = 16 * 1024 * 1024;
export const PAGE_GAP = 24;
export const PAGE_PADDING_TOP = 24;

export interface PageSize {
  width: number;
  height: number;
}

export interface PageMetrics {
  top: number;
  height: number;
}

export interface PageLayouts {
  pages: PageMetrics[];
  totalHeight: number;
  displayWidth: number;
}

export function clampZoom(zoom: number): number {
  if (!Number.isFinite(zoom)) {
    return DEFAULT_ZOOM;
  }
  return Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, zoom));
}

export function zoomFromProgress(zoom: number | null): number {
  return zoom === null ? DEFAULT_ZOOM : clampZoom(zoom);
}

export function adjustZoom(zoom: number, direction: 1 | -1): number {
  const next = Math.round((clampZoom(zoom) + direction * ZOOM_STEP) * 100) / 100;
  return clampZoom(next);
}

export function displayPageWidth(viewportWidth: number, zoom: number): number {
  const safeViewport = Number.isFinite(viewportWidth) && viewportWidth > 0 ? viewportWidth : 800;
  const fit = Math.min(960, Math.max(240, safeViewport - 64));
  return Math.round(Math.min(4000, Math.max(200, fit * clampZoom(zoom))) * 100) / 100;
}

export function computePageLayouts(
  pageSizes: PageSize[],
  displayWidth: number,
  options: { paddingTop?: number; gap?: number } = {},
): PageLayouts {
  const paddingTop = options.paddingTop ?? PAGE_PADDING_TOP;
  const gap = options.gap ?? PAGE_GAP;
  const pages: PageMetrics[] = [];
  let cursor = paddingTop;
  for (const size of pageSizes) {
    const aspect =
      size.width > 0 && size.height > 0 && Number.isFinite(size.width) && Number.isFinite(size.height)
        ? size.height / size.width
        : 1.414;
    const height = Math.round(displayWidth * aspect * 100) / 100;
    pages.push({ top: cursor, height });
    cursor += height + gap;
  }
  const totalHeight =
    pages.length === 0
      ? 0
      : Math.round((pages[pages.length - 1].top + pages[pages.length - 1].height + paddingTop) * 100) / 100;
  return { pages, totalHeight, displayWidth };
}

export function computeVisiblePages(
  scrollTop: number,
  viewportHeight: number,
  layouts: PageLayouts,
  prefetch: number = PREFETCH_PAGES,
): number[] {
  const pages = layouts.pages;
  if (pages.length === 0) {
    return [];
  }
  const top = Math.max(0, scrollTop);
  const bottom = top + Math.max(0, viewportHeight);
  let firstVisible = -1;
  let lastVisible = -1;
  for (let index = 0; index < pages.length; index += 1) {
    const page = pages[index];
    const pageTop = page.top;
    const pageBottom = page.top + page.height;
    const intersects =
      viewportHeight > 0
        ? pageTop < bottom && pageBottom > top
        : top >= pageTop && top < pageBottom;
    if (intersects) {
      if (firstVisible === -1) {
        firstVisible = index;
      }
      lastVisible = index;
    }
  }
  if (firstVisible === -1) {
    firstVisible = pages.findIndex((page) => top < page.top + page.height);
    if (firstVisible === -1) {
      firstVisible = pages.length - 1;
    }
    lastVisible = firstVisible;
  }
  const start = Math.max(0, firstVisible - prefetch);
  const end = Math.min(pages.length - 1, lastVisible + prefetch);
  const indices: number[] = [];
  for (let index = start; index <= end; index += 1) {
    indices.push(index);
  }
  return indices;
}

export function progressFromScroll(
  scrollTop: number,
  layouts: PageLayouts,
): ReaderPageProgress {
  const pages = layouts.pages;
  if (pages.length === 0) {
    return { pageIndex: 0, pageOffset: 0 };
  }
  const top = Math.max(0, scrollTop);
  for (let index = 0; index < pages.length; index += 1) {
    const page = pages[index];
    if (top < page.top + page.height) {
      if (top <= page.top) {
        return { pageIndex: index, pageOffset: 0 };
      }
      const offset = Math.min(1, Math.max(0, (top - page.top) / page.height));
      return { pageIndex: index, pageOffset: offset };
    }
  }
  return { pageIndex: pages.length - 1, pageOffset: 1 };
}

export function scrollTopForProgress(
  pageIndex: number,
  pageOffset: number,
  layouts: PageLayouts,
): number {
  const pages = layouts.pages;
  if (pages.length === 0) {
    return 0;
  }
  const index = Math.min(pages.length - 1, Math.max(0, Math.trunc(pageIndex)));
  const page = pages[index];
  const offset = Number.isFinite(pageOffset)
    ? Math.min(1, Math.max(0, pageOffset))
    : 0;
  return page.top + page.height * offset;
}

export function effectiveOutputScale(
  viewportWidth: number,
  viewportHeight: number,
  devicePixelRatio: number,
  maxPixels: number = MAX_CANVAS_PIXELS,
): number {
  const dpr = Number.isFinite(devicePixelRatio) && devicePixelRatio > 0 ? devicePixelRatio : 1;
  let scale = Math.min(dpr, 2);
  const area = Math.max(1, viewportWidth) * Math.max(1, viewportHeight);
  const maxScale = Math.sqrt(Math.max(1, maxPixels) / area);
  if (scale > maxScale) {
    scale = maxScale;
  }
  return Math.max(0.1, scale);
}
