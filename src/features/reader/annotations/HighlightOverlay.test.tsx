import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { computePageLayouts } from "../pageLayout";
import { HighlightOverlay } from "./HighlightOverlay";
import { HighlightPopover } from "./HighlightPopover";
import { projectNormalizedRect } from "./geometry";
import type { Highlight } from "./types";

function makeHighlight(overrides: Partial<Highlight> = {}): Highlight {
  return {
    id: "0193b1a0-0000-7000-8000-000000000101",
    paperId: "0193b1a0-0000-7000-8000-000000000001",
    pageIndex: 0,
    textStart: 0,
    textEnd: 10,
    quoteExact: "Attention all",
    quotePrefix: null,
    quoteSuffix: null,
    rects: [[0.1, 0.7, 0.6, 0.75]],
    colorKey: "yellow",
    translationSnapshot: null,
    anchorStatus: "valid",
    note: null,
    createdAt: "2026-12-19T00:00:00.000Z",
    updatedAt: "2026-12-19T00:00:00.000Z",
    ...overrides,
  };
}

describe("highlight geometry projection", () => {
  it("projects normalized bottom-left PDF rects into CSS boxes for any page size", () => {
    const small = projectNormalizedRect([0.1, 0.7, 0.6, 0.75], 600, 900);
    expect(small.left).toBeCloseTo(60, 6);
    expect(small.top).toBeCloseTo(225, 6);
    expect(small.width).toBeCloseTo(300, 6);
    expect(small.height).toBeCloseTo(45, 6);
    // Zoom / window resize just changes pageWidth/pageHeight; normalized rect
    // stays the same and reprojects without storing screen coordinates.
    const large = projectNormalizedRect([0.1, 0.7, 0.6, 0.75], 900, 1350);
    expect(large.left).toBeCloseTo(90, 6);
    expect(large.top).toBeCloseTo(337.5, 6);
    expect(large.width).toBeCloseTo(450, 6);
    expect(large.height).toBeCloseTo(67.5, 6);
    // Rotation maps the same normalized rect into the rotated display page.
    const rotated = projectNormalizedRect([0.1, 0.7, 0.6, 0.75], 900, 1350, 90);
    expect(rotated.left).toBeCloseTo(0.7 * 900, 6);
    expect(rotated.top).toBeCloseTo(0.1 * 1350, 6);
    expect(rotated.width).toBeCloseTo(0.05 * 900, 6);
    expect(rotated.height).toBeCloseTo(0.5 * 1350, 6);
  });
});

describe("HighlightOverlay", () => {
  it("renders source-anchored marks in all Translation Modes and reprojects on layout changes", async () => {
    const user = userEvent.setup();
    const first = makeHighlight();
    const second = makeHighlight({
      id: "0193b1a0-0000-7000-8000-000000000102",
      colorKey: "blue",
      rects: [[0.2, 0.7, 0.8, 0.78]],
      createdAt: "2026-12-19T00:00:01.000Z",
    });
    const onSelectHighlight = vi.fn();
    const layout1 = computePageLayouts([{ width: 612, height: 792 }], 600);
    const { rerender } = render(
      <HighlightOverlay
        layout={layout1}
        highlights={[first, second]}
        viewMode="bilingual"
        onSelectHighlight={onSelectHighlight}
      />,
    );
    const firstMark = screen.getAllByRole("button", { name: /高亮/ })[0];
    expect(firstMark.style.left).toBe("60px");
    expect(firstMark.style.width).toBe("300px");
    expect(Number.parseFloat(firstMark.style.top)).toBeCloseTo(
      (1 - 0.75) * layout1.pages[0].height,
      2,
    );

    const layout2 = computePageLayouts([{ width: 612, height: 792 }], 900);
    rerender(
      <HighlightOverlay
        layout={layout2}
        highlights={[first, second]}
        viewMode="translated"
        onSelectHighlight={onSelectHighlight}
      />,
    );
    const marks = screen.getAllByRole("button", { name: /高亮/ });
    expect(marks[0].style.left).toBe("90px");
    expect(marks[0].style.width).toBe("450px");

    // Later/overlapping highlight renders last (topmost) and receives clicks.
    expect(marks[marks.length - 1]).toHaveAttribute(
      "data-highlight-id",
      "0193b1a0-0000-7000-8000-000000000102",
    );
    await user.click(marks[marks.length - 1]);
    expect(onSelectHighlight).toHaveBeenCalledWith(
      "0193b1a0-0000-7000-8000-000000000102",
    );
  });

  it("marks orphaned Highlights with a visible warning and keeps them deletable", async () => {
    const user = userEvent.setup();
    const orphaned = makeHighlight({ anchorStatus: "orphaned" });
    const layout = computePageLayouts([{ width: 612, height: 792 }], 600);
    const onSelectHighlight = vi.fn();
    const { rerender } = render(
      <HighlightOverlay
        layout={layout}
        highlights={[orphaned]}
        viewMode="bilingual"
        onSelectHighlight={onSelectHighlight}
      />,
    );
    const mark = screen.getByRole("button", {
      name: /孤立高亮（Orphaned Highlight/,
    });
    expect(mark).toHaveClass("highlight-orphaned");
    expect(mark).toHaveAttribute("data-anchor-status", "orphaned");
    expect(mark).toHaveTextContent("!");

    const onDelete = vi.fn();
    rerender(
      <>
        <HighlightOverlay
          layout={layout}
          highlights={[orphaned]}
          viewMode="bilingual"
          onSelectHighlight={onSelectHighlight}
        />
        <HighlightPopover
          highlight={orphaned}
          onClose={() => {}}
          onColorChange={() => {}}
          onNoteChange={() => {}}
          onDelete={onDelete}
          onCopyPageLink={() => {}}
        />
      </>,
    );
    expect(screen.getByRole("alert")).toHaveTextContent(
      "孤立高亮（Orphaned Highlight）",
    );
    expect(screen.getByRole("alert")).toHaveTextContent("不会被自动删除");
    await user.click(screen.getByRole("button", { name: "删除" }));
    expect(onDelete).toHaveBeenCalledWith(orphaned.id);
  });
});
