import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { computePageLayouts } from "../pageLayout";
import type { DocumentTextModel } from "../text/types";
import { TranslationOverlay } from "./TranslationOverlay";
import type { TranslationStateMap } from "./types";

const longText =
  "这是一段很长的译文，用来验证在源 Text Block 范围内可以缩排、展开并在其中滚动阅读，而不会溢出到其他块。".repeat(
    3,
  );

const model: DocumentTextModel = {
  schemaVersion: 1,
  pipelineVersion: "text-blocks-v1",
  scannedPages: [],
  pages: [
    {
      pageIndex: 0,
      isScanned: false,
      width: 612,
      height: 792,
      blocks: [
        {
          id: "p0-b0-title",
          pageIndex: 0,
          blockIndex: 0,
          kind: "title",
          confidence: 0.9,
          text: "Attention Is All You Need",
          bbox: [0.1, 0.8, 0.9, 0.9],
          column: 0,
          lineCount: 1,
          translatable: true,
          skipReason: null,
        },
        {
          id: "p0-b1-body",
          pageIndex: 0,
          blockIndex: 1,
          kind: "body",
          confidence: 0.9,
          text: "A long body paragraph.",
          bbox: [0.1, 0.3, 0.9, 0.75],
          column: 0,
          lineCount: 10,
          translatable: true,
          skipReason: null,
        },
        {
          id: "p0-b2-formula",
          pageIndex: 0,
          blockIndex: 2,
          kind: "formula",
          confidence: 0.9,
          text: "x = y",
          bbox: [0.2, 0.1, 0.8, 0.25],
          column: 0,
          lineCount: 1,
          translatable: false,
          skipReason: "公式不翻译",
        },
      ],
    },
  ],
};

const layout = computePageLayouts([{ width: 612, height: 792 }], 600);

describe("TranslationOverlay", () => {
  it("renders per-block statuses, skip reasons, errors with retry, and hides in original mode", async () => {
    const user = userEvent.setup();
    const onRetryBlock = vi.fn();
    const states: TranslationStateMap = {
      "p0-b0-title": {
        status: "translated",
        translatedText: "注意力就是你所需要的一切",
      },
      "p0-b1-body": {
        status: "error",
        error: { kind: "provider_request", message: "429 请求过于频繁" },
      },
      "p0-b2-formula": { status: "skipped", skipReason: "公式不翻译" },
    };
    const { rerender } = render(
      <TranslationOverlay
        layout={layout}
        pages={model.pages}
        states={states}
        viewMode="bilingual"
        onRetryBlock={onRetryBlock}
      />,
    );
    const overlay = screen.getByTestId("translation-overlay");
    expect(overlay).toBeInTheDocument();
    const title = within(overlay).getByTestId("translation-block-p0-b0-title");
    expect(title).toHaveAttribute("data-status", "translated");
    expect(title).toHaveTextContent("注意力就是你所需要的一切");
    // Placement is inside the source Text Block bbox (normalized bottom-left).
    expect(title.style.left).toBe("60px");
    expect(title.style.width).toBe("480px");
    expect(Number.parseFloat(title.style.top)).toBeCloseTo(
      (1 - 0.9) * layout.pages[0].height,
      2,
    );

    const body = within(overlay).getByTestId("translation-block-p0-b1-body");
    expect(body).toHaveAttribute("data-status", "error");
    expect(body).toHaveTextContent("失败：429 请求过于频繁");
    await user.click(within(body).getByRole("button", { name: "重试" }));
    expect(onRetryBlock).toHaveBeenCalledWith("p0-b1-body");

    const formula = within(overlay).getByTestId("translation-block-p0-b2-formula");
    expect(formula).toHaveAttribute("data-status", "skipped");
    expect(formula).toHaveTextContent("已跳过 · 公式不翻译");

    rerender(
      <TranslationOverlay
        layout={layout}
        pages={model.pages}
        states={states}
        viewMode="original"
      />,
    );
    expect(screen.queryByTestId("translation-overlay")).not.toBeInTheDocument();
  });

  it("shows queued/loading states and supports expand/collapse for long translations", async () => {
    const user = userEvent.setup();
    const states: TranslationStateMap = {
      "p0-b0-title": { status: "queued" },
      "p0-b1-body": { status: "loading" },
      "p0-b2-formula": { status: "skipped", skipReason: "公式不翻译" },
    };
    const onToggleExpanded = vi.fn();
    const { rerender } = render(
      <TranslationOverlay
        layout={layout}
        pages={model.pages}
        states={states}
        viewMode="translated"
        onToggleExpanded={onToggleExpanded}
      />,
    );
    expect(screen.getByTestId("translation-block-p0-b0-title")).toHaveTextContent(
      "排队中",
    );
    expect(screen.getByTestId("translation-block-p0-b1-body")).toHaveTextContent(
      "翻译中",
    );

    rerender(
      <TranslationOverlay
        layout={layout}
        pages={model.pages}
        states={{
          ...states,
          "p0-b1-body": {
            status: "translated",
            translatedText: longText,
            expanded: false,
          },
        }}
        viewMode="bilingual"
        onToggleExpanded={onToggleExpanded}
      />,
    );
    const body = screen.getByTestId("translation-block-p0-b1-body");
    expect(body).toHaveAttribute("data-expanded", "false");
    expect(
      within(body).getByTestId("translation-text-p0-b1-body"),
    ).toHaveTextContent(longText);
    const expand = within(body).getByRole("button", { name: "展开译文" });
    expect(expand).toHaveAttribute("aria-expanded", "false");
    await user.click(expand);
    expect(onToggleExpanded).toHaveBeenCalledWith("p0-b1-body");

    rerender(
      <TranslationOverlay
        layout={layout}
        pages={model.pages}
        states={{
          ...states,
          "p0-b1-body": {
            status: "translated",
            translatedText: longText,
            expanded: true,
          },
        }}
        viewMode="bilingual"
        onToggleExpanded={onToggleExpanded}
      />,
    );
    const expandedBody = screen.getByTestId("translation-block-p0-b1-body");
    expect(expandedBody).toHaveAttribute("data-expanded", "true");
    expect(
      within(expandedBody).getByTestId("translation-text-p0-b1-body"),
    ).toHaveClass("expanded");
    expect(
      within(expandedBody).getByRole("button", { name: "收起译文" }),
    ).toHaveAttribute("aria-expanded", "true");
  });
});
