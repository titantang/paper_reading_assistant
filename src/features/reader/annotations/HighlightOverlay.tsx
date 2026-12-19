import type { PageLayouts } from "../pageLayout";
import type { ViewMode } from "../types";
import { projectNormalizedRect } from "./geometry";
import type { Highlight } from "./types";

interface HighlightOverlayProps {
  layout: PageLayouts;
  highlights: readonly Highlight[];
  viewMode: ViewMode;
  rotation?: number;
  onSelectHighlight?: (highlightId: string) => void;
}

function zOrderCompare(left: Highlight, right: Highlight): number {
  if (left.createdAt !== right.createdAt) {
    return left.createdAt < right.createdAt ? -1 : 1;
  }
  if (left.id === right.id) return 0;
  return left.id < right.id ? -1 : 1;
}

/**
 * Source-anchored Highlight marks projected strictly from normalized PDF rects
 * into the current page layout. Rendered above both the PDF text layer and the
 * Translation Overlay so Highlights remain visible/clickable on translated
 * blocks in Translated mode. Later (topmost) Highlights render last and
 * receive pointer hits on partial overlap.
 */
export function HighlightOverlay({
  layout,
  highlights,
  viewMode,
  rotation = 0,
  onSelectHighlight,
}: HighlightOverlayProps) {
  if (layout.pages.length === 0 || highlights.length === 0) {
    return null;
  }
  const pageWidth = layout.displayWidth;
  const byPage = new Map<number, Highlight[]>();
  for (const highlight of highlights) {
    const list = byPage.get(highlight.pageIndex) ?? [];
    list.push(highlight);
    byPage.set(highlight.pageIndex, list);
  }
  for (const list of byPage.values()) {
    list.sort(zOrderCompare);
  }
  return (
    <div
      className={`highlight-overlay view-mode-${viewMode}`}
      data-testid="highlight-overlay"
      data-view-mode={viewMode}
      style={{
        width: `${pageWidth}px`,
        height: `${layout.totalHeight}px`,
      }}
    >
      {[...byPage.entries()].map(([pageIndex, pageHighlights]) => {
        const metrics = layout.pages[pageIndex];
        if (!metrics) {
          return null;
        }
        return (
          <div
            key={pageIndex}
            className="highlight-page-overlay"
            data-page-index={pageIndex}
            style={{
              top: `${metrics.top}px`,
              width: `${pageWidth}px`,
              height: `${metrics.height}px`,
            }}
          >
            {pageHighlights.flatMap((highlight) =>
              highlight.rects.map((rect, rectIndex) => {
                const box = projectNormalizedRect(
                  rect,
                  pageWidth,
                  metrics.height,
                  rotation,
                );
                const isLastRect = rectIndex === highlight.rects.length - 1;
                const orphaned = highlight.anchorStatus === "orphaned";
                return (
                  <button
                    key={`${highlight.id}-${rectIndex}`}
                    type="button"
                    className={`highlight-mark highlight-${highlight.colorKey}${orphaned ? " highlight-orphaned" : ""}`}
                    data-highlight-id={highlight.id}
                    data-color-key={highlight.colorKey}
                    data-rect-index={rectIndex}
                    data-anchor-status={highlight.anchorStatus}
                    aria-label={
                      orphaned
                        ? `孤立高亮（Orphaned Highlight，无法重锚，请检查）：${highlight.quoteExact.slice(0, 48)}`
                        : `高亮：${highlight.quoteExact.slice(0, 48)}`
                    }
                    title={
                      orphaned
                        ? `孤立高亮（Orphaned Highlight）：${highlight.quoteExact}`
                        : highlight.quoteExact
                    }
                    style={{
                      left: `${box.left}px`,
                      top: `${box.top}px`,
                      width: `${box.width}px`,
                      height: `${box.height}px`,
                    }}
                    onClick={() => onSelectHighlight?.(highlight.id)}
                    data-testid={
                      rectIndex === 0
                        ? `highlight-${highlight.id}`
                        : `highlight-${highlight.id}-${rectIndex}`
                    }
                    data-topmost={isLastRect ? "true" : undefined}
                  >
                    {orphaned ? (
                      <span
                        className="highlight-orphan-badge"
                        aria-hidden="true"
                      >
                        !
                      </span>
                    ) : null}
                  </button>
                );
              }),
            )}
          </div>
        );
      })}
    </div>
  );
}
