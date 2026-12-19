import { act, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { Highlight } from "../annotations/types";
import type { DocumentTextModel } from "../text/types";
import type { PageTextSelection } from "../types";
import { ReadingFlow, type ReadingFlowProps } from "./ReadingFlow";

const longText =
  "这是一段很长的译文，用来验证在重排阅读流中可以折叠预览，并在展开时增加页面高度，而不是在固定框内滚动。".repeat(
    3,
  );

const model: DocumentTextModel = {
  schemaVersion: 1,
  pipelineVersion: "text-blocks-v1",
  scannedPages: [2],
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
          text: "The dominant sequence transduction models are based on complex recurrent or convolutional neural networks.",
          bbox: [0.1, 0.3, 0.9, 0.75],
          column: 0,
          lineCount: 4,
          translatable: true,
          skipReason: null,
        },
        {
          id: "p0-b2-formula",
          pageIndex: 0,
          blockIndex: 2,
          kind: "formula",
          confidence: 0.9,
          text: "x = y + z",
          bbox: [0.2, 0.1, 0.8, 0.25],
          column: 0,
          lineCount: 1,
          translatable: false,
          skipReason: "公式不翻译",
        },
        {
          id: "p0-b3-next",
          pageIndex: 0,
          blockIndex: 3,
          kind: "body",
          confidence: 0.9,
          text: "We propose a new simple network architecture, the Transformer.",
          bbox: [0.1, 0.02, 0.9, 0.08],
          column: 1,
          lineCount: 2,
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
          id: "p1-b0-body",
          pageIndex: 1,
          blockIndex: 0,
          kind: "body",
          confidence: 0.9,
          text: "Second page paragraph.",
          bbox: [0.1, 0.6, 0.9, 0.8],
          column: 0,
          lineCount: 1,
          translatable: true,
          skipReason: null,
        },
      ],
    },
    {
      pageIndex: 2,
      isScanned: true,
      width: 612,
      height: 792,
      blocks: [],
    },
  ],
};

function makeHighlight(overrides: Partial<Highlight> = {}): Highlight {
  return {
    id: "hl-1",
    paperId: "paper-1",
    pageIndex: 0,
    textStart: 26 + 4,
    textEnd: 26 + 12,
    quoteExact: "dominant",
    quotePrefix: null,
    quoteSuffix: null,
    rects: [[0.1, 0.3, 0.9, 0.75]],
    colorKey: "yellow",
    translationSnapshot: null,
    anchorStatus: "valid",
    note: null,
    createdAt: "2026-12-19T00:00:00.000Z",
    updatedAt: "2026-12-19T00:00:00.000Z",
    ...overrides,
  };
}

function baseProps(overrides: Partial<ReadingFlowProps> = {}): ReadingFlowProps {
  return {
    pages: model.pages,
    pageCount: 3,
    viewMode: "bilingual",
    fontScale: 1,
    states: {},
    highlights: [],
    pdfSource: null,
    initialPageIndex: 0,
    initialPageOffset: 0,
    initialBlockId: null,
    initialBlockOffset: null,
    onProgressChange: vi.fn(),
    onSelectionChange: vi.fn(),
    onSelectionRejected: vi.fn(),
    onRetryBlock: vi.fn(),
    onToggleExpanded: vi.fn(),
    onAskAiBlock: vi.fn(),
    onSelectHighlight: vi.fn(),
    onSwitchToOriginalAtPage: vi.fn(),
    ...overrides,
  };
}

function findTextNode(element: Element): Text {
  const walker = document.createTreeWalker(element, NodeFilter.SHOW_TEXT);
  const node = walker.nextNode();
  if (!node) throw new Error("no text node");
  return node as Text;
}

function selectRange(
  startElement: Element,
  startOffset: number,
  endElement: Element,
  endOffset: number,
) {
  const range = document.createRange();
  range.setStart(findTextNode(startElement), startOffset);
  range.setEnd(findTextNode(endElement), endOffset);
  const selection = window.getSelection();
  selection?.removeAllRanges();
  selection?.addRange(range);
  document.dispatchEvent(new Event("selectionchange"));
}

function domRect(left: number, top: number, width: number, height: number): DOMRect {
  return {
    x: left,
    y: top,
    left,
    top,
    right: left + width,
    bottom: top + height,
    width,
    height,
    toJSON: () => ({}),
  } as DOMRect;
}

afterEach(() => {
  window.getSelection()?.removeAllRanges();
});

describe("ReadingFlow", () => {
  it("renders single-column source-above-translation flow with inline statuses, skip cards, and expandable long translations", async () => {
    const user = userEvent.setup();
    const props = baseProps({
      fontScale: 1.2,
      states: {
        "p0-b0-title": {
          status: "translated",
          translatedText: "注意力就是你所需要的一切",
        },
        "p0-b1-body": { status: "loading" },
        "p0-b2-formula": { status: "skipped", skipReason: "公式不翻译" },
      },
    });
    const { rerender } = render(<ReadingFlow {...props} />);

    const flow = screen.getByTestId("reading-flow");
    expect(flow).toHaveAttribute("data-view-mode", "bilingual");
    expect(flow.style.getPropertyValue("--reading-font-scale")).toBe("1.2");
    // No absolute overlay; flow is a single centered column.
    expect(screen.queryByTestId("translation-overlay")).not.toBeInTheDocument();

    const titleBlock = screen.getByTestId("flow-block-p0-b0-title");
    const source = within(titleBlock).getByTestId("flow-source-p0-b0-title");
    const translation = within(titleBlock).getByTestId(
      "flow-translation-p0-b0-title",
    );
    expect(source.textContent).toBe("Attention Is All You Need");
    expect(translation.textContent).toContain("注意力就是你所需要的一切");
    expect(
      source.compareDocumentPosition(translation) &
        Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();

    const bodyBlock = screen.getByTestId("flow-block-p0-b1-body");
    expect(bodyBlock).toHaveAttribute("data-status", "loading");
    expect(bodyBlock).toHaveTextContent("翻译中");
    expect(
      within(bodyBlock).getByTestId("flow-source-p0-b1-body"),
    ).toBeInTheDocument();

    // Formula is a visual skip: placeholder/crop card with click-to-Original
    // and no retry button.
    const formulaBlock = screen.getByTestId("flow-block-p0-b2-formula");
    const skippedRegion = within(formulaBlock).getByTestId(
      "flow-skipped-p0-b2-formula",
    );
    expect(skippedRegion).toHaveTextContent("已跳过");
    expect(skippedRegion).toHaveTextContent("公式不翻译");
    expect(skippedRegion).toHaveTextContent("查看原版面");
    expect(
      within(formulaBlock).queryByRole("button", { name: "重试" }),
    ).toBeNull();
    await user.click(skippedRegion);
    expect(props.onSwitchToOriginalAtPage).toHaveBeenCalledWith(0);

    // Untranslated block shows inline status and source text.
    const nextBlock = screen.getByTestId("flow-block-p0-b3-next");
    expect(nextBlock).toHaveAttribute("data-status", "untranslated");
    expect(nextBlock).toHaveTextContent("未翻译");

    // Error state has inline reason + retry.
    rerender(
      <ReadingFlow
        {...props}
        states={{
          ...props.states,
          "p0-b1-body": {
            status: "error",
            error: { kind: "provider_request", message: "429 请求过于频繁" },
          },
          "p0-b3-next": {
            status: "translated",
            translatedText: longText,
            expanded: false,
          },
        }}
      />,
    );
    const errorBlock = screen.getByTestId("flow-block-p0-b1-body");
    expect(errorBlock).toHaveAttribute("data-status", "error");
    expect(errorBlock).toHaveTextContent("失败：429 请求过于频繁");
    await user.click(within(errorBlock).getByRole("button", { name: "重试" }));
    expect(props.onRetryBlock).toHaveBeenCalledWith("p0-b1-body");

    const longBlock = screen.getByTestId("flow-block-p0-b3-next");
    expect(longBlock).toHaveAttribute("data-expanded", "false");
    const clippedText = within(longBlock).getByTestId(
      "translation-text-p0-b3-next",
    );
    expect(clippedText).toHaveClass("clipped");
    expect(clippedText.textContent).toBe(longText);
    const expand = within(longBlock).getByRole("button", {
      name: "展开译文",
    });
    expect(expand).toHaveAttribute("aria-expanded", "false");
    await user.click(expand);
    expect(props.onToggleExpanded).toHaveBeenCalledWith("p0-b3-next");

    rerender(
      <ReadingFlow
        {...props}
        states={{
          ...props.states,
          "p0-b3-next": {
            status: "translated",
            translatedText: longText,
            expanded: true,
          },
        }}
      />,
    );
    const expandedBlock = screen.getByTestId("flow-block-p0-b3-next");
    expect(expandedBlock).toHaveAttribute("data-expanded", "true");
    expect(
      within(expandedBlock).getByTestId("translation-text-p0-b3-next"),
    ).toHaveClass("expanded");
    expect(
      within(expandedBlock).getByRole("button", { name: "收起译文" }),
    ).toHaveAttribute("aria-expanded", "true");
  });

  it("in Translated mode shows only translations, muted source + status/retry for pending/failed, and scanned-page treatment", async () => {
    const user = userEvent.setup();
    const props = baseProps({
      viewMode: "translated",
      states: {
        "p0-b0-title": {
          status: "translated",
          translatedText: "注意力就是你所需要的一切",
        },
        "p0-b1-body": { status: "queued" },
        "p0-b2-formula": { status: "skipped", skipReason: "公式不翻译" },
        "p0-b3-next": {
          status: "error",
          error: { kind: "network", message: "连接失败" },
        },
      },
    });
    render(<ReadingFlow {...props} />);

    const translatedBlock = screen.getByTestId("flow-block-p0-b0-title");
    expect(
      within(translatedBlock).queryByTestId("flow-source-p0-b0-title"),
    ).toBeNull();
    expect(translatedBlock).toHaveTextContent("注意力就是你所需要的一切");

    const queuedBlock = screen.getByTestId("flow-block-p0-b1-body");
    expect(queuedBlock).toHaveAttribute("data-status", "queued");
    const queuedSource = within(queuedBlock).getByTestId(
      "flow-source-p0-b1-body",
    );
    expect(queuedSource).toHaveClass("flow-source-muted");
    expect(queuedBlock).toHaveTextContent("排队中");

    const failedBlock = screen.getByTestId("flow-block-p0-b3-next");
    expect(failedBlock).toHaveAttribute("data-status", "error");
    expect(failedBlock).toHaveTextContent("连接失败");
    await user.click(
      within(failedBlock).getByRole("button", { name: "重试" }),
    );
    expect(props.onRetryBlock).toHaveBeenCalledWith("p0-b3-next");

    // Scanned page explicit treatment + click-to-Original placeholder.
    const scannedPage = screen.getByTestId("flow-page-2");
    expect(scannedPage).toHaveTextContent("扫描页（无文本层）已跳过翻译");
    const scannedRegion = within(scannedPage).getByTestId(
      "flow-skipped-page-2",
    );
    expect(scannedRegion).toHaveTextContent("查看原版面");
    await user.click(scannedRegion);
    expect(props.onSwitchToOriginalAtPage).toHaveBeenCalledWith(2);
  });

  it("maps same-page Selection across adjacent source blocks and rejects cross-page Selection", async () => {
    const props = baseProps();
    render(<ReadingFlow {...props} />);

    const firstSource = screen.getByTestId("flow-source-p0-b1-body");
    const secondSource = screen.getByTestId("flow-source-p0-b3-next");
    act(() => {
      selectRange(firstSource, 4, firstSource, 12);
    });
    expect(props.onSelectionChange).toHaveBeenLastCalledWith(
      expect.objectContaining({
        pageIndex: 0,
        quoteExact: "dominant",
        rects: [[0.1, 0.3, 0.9, 0.75]],
      }),
    );

    act(() => {
      selectRange(firstSource, 95, secondSource, 17);
    });
    const lastSelection = (props.onSelectionChange as ReturnType<typeof vi.fn>)
      .mock.calls.at(-1)?.[0] as PageTextSelection | null;
    expect(lastSelection).not.toBeNull();
    expect(lastSelection?.pageIndex).toBe(0);
    expect(lastSelection?.quoteExact).toContain("\n");
    expect(lastSelection?.quoteExact).toContain("We propose a new ");

    const pageTwoSource = screen.getByTestId("flow-source-p1-b0-body");
    act(() => {
      selectRange(firstSource, 4, pageTwoSource, 6);
    });
    expect(props.onSelectionRejected).toHaveBeenLastCalledWith(
      expect.stringContaining("请分开选择"),
    );
    expect(props.onSelectionChange).toHaveBeenLastCalledWith(null);
  });

  it("maps Translated-mode translation Selection back to source Text Blocks", () => {
    const props = baseProps({
      viewMode: "translated",
      states: {
        "p0-b0-title": { status: "translated", translatedText: "标题译文" },
        "p0-b1-body": { status: "translated", translatedText: "正文译文内容" },
      },
    });
    render(<ReadingFlow {...props} />);
    const translation = screen.getByTestId("flow-translation-p0-b1-body");
    act(() => {
      selectRange(translation, 0, translation, 2);
    });
    expect(props.onSelectionChange).toHaveBeenLastCalledWith(
      expect.objectContaining({
        pageIndex: 0,
        quoteExact: model.pages[0].blocks[1].text,
      }),
    );
  });

  it("maps existing highlights via page+quote/offset, renders them on source blocks, and shows an unmappable banner without marking them orphaned", async () => {
    const user = userEvent.setup();
    const mapped = makeHighlight();
    const unmappable = makeHighlight({
      id: "hl-unmappable",
      quoteExact: "not present in model",
      textStart: 100,
      textEnd: 120,
    });
    const props = baseProps({ highlights: [mapped, unmappable] });
    const { rerender } = render(<ReadingFlow {...props} />);

    expect(
      screen.getByText("有 1 条高亮无法在重排模式定位，切换到原文查看"),
    ).toBeInTheDocument();
    expect(unmappable.anchorStatus).toBe("valid");
    const mark = screen.getByTestId(`highlight-${mapped.id}`);
    expect(mark).toHaveTextContent("dominant");
    expect(mark).toHaveAttribute("data-highlight-id", mapped.id);
    await user.click(mark);
    expect(props.onSelectHighlight).toHaveBeenCalledWith(mapped.id);

    // In Translated mode mapped highlights stay visible/clickable on the
    // translated block while source selection still anchors to the source.
    rerender(
      <ReadingFlow
        {...props}
        viewMode="translated"
        states={{
          ...props.states,
          "p0-b1-body": { status: "translated", translatedText: "正文译文" },
        }}
      />,
    );
    const chip = within(screen.getByTestId("flow-block-p0-b1-body"))
      .getAllByRole("button")
      .find((button) => button.getAttribute("data-highlight-id") === mapped.id);
    expect(chip).toBeDefined();
    await user.click(chip!);
    expect(props.onSelectHighlight).toHaveBeenCalledWith(mapped.id);
  });

  it("restores the saved Text Block anchor and re-anchors when translations change page height", async () => {
    const pageTops: Record<string, { top: number; bottom: number }> = {
      "0": { top: 0, bottom: 300 },
      "1": { top: 600, bottom: 1000 },
      "2": { top: 1100, bottom: 1400 },
    };
    const blockRects: Record<string, { top: number; bottom: number }> = {
      "p0-b0-title": { top: 20, bottom: 100 },
      "p0-b1-body": { top: 120, bottom: 260 },
      "p1-b0-body": { top: 600, bottom: 800 },
    };
    let translatedHeightAdded = 0;
    const originalRect = HTMLElement.prototype.getBoundingClientRect;
    const originalClientHeight = Object.getOwnPropertyDescriptor(
      HTMLElement.prototype,
      "clientHeight",
    );
    const originalScrollHeight = Object.getOwnPropertyDescriptor(
      HTMLElement.prototype,
      "scrollHeight",
    );
    const rectSpy = vi
      .spyOn(HTMLElement.prototype, "getBoundingClientRect")
      .mockImplementation(function (this: HTMLElement) {
        if (this.dataset.testid === "reading-flow-viewport" || this.classList.contains("reading-flow-view")) {
          return domRect(0, 0, 800, 600);
        }
        const viewport = this.closest(".reading-flow-view") as HTMLElement | null;
        const scrollTop = viewport?.scrollTop ?? 0;
        if (this.dataset.flowPage !== undefined) {
          const base = pageTops[this.dataset.flowPage] ?? { top: 0, bottom: 100 };
          return domRect(0, base.top - scrollTop, 800, base.bottom - base.top);
        }
        if (this.dataset.flowBlock) {
          const base = blockRects[this.dataset.flowBlock] ?? { top: 0, bottom: 0 };
          const top =
            base.top +
            (this.dataset.flowBlock === "p1-b0-body" ? translatedHeightAdded : 0);
          return domRect(100, top - scrollTop, 600, base.bottom - base.top);
        }
        return domRect(0, 0, 0, 0);
      });
    Object.defineProperty(HTMLElement.prototype, "clientHeight", {
      configurable: true,
      get(this: HTMLElement) {
        return this.dataset.testid === "reading-flow-viewport" || this.classList.contains("reading-flow-view") ? 600 : 0;
      },
    });
    Object.defineProperty(HTMLElement.prototype, "scrollHeight", {
      configurable: true,
      get(this: HTMLElement) {
        return this.dataset.testid === "reading-flow-viewport" || this.classList.contains("reading-flow-view") ? 2000 : 0;
      },
    });
    try {
      const props = baseProps({
        fontScale: 1,
        initialPageIndex: 1,
        initialPageOffset: 0,
        initialBlockId: "p1-b0-body",
        initialBlockOffset: 0.5,
      });
      const { rerender } = render(<ReadingFlow {...props} />);
      const viewport = screen.getByTestId("reading-flow-viewport");
      const expectedInitial = 600 + 0.5 * 200 - 600 * 0.35;
      expect(viewport.scrollTop).toBeCloseTo(expectedInitial, 0);
      expect(props.onProgressChange).toHaveBeenLastCalledWith(
        expect.objectContaining({
          pageIndex: 1,
          flowBlockId: "p1-b0-body",
          flowBlockOffset: 0.5,
        }),
      );

      // Simulate cached translations arriving/expanding above the anchor,
      // increasing the dynamic page height. Restore happens before the user
      // has interacted, so the same Text Block anchor stays in place.
      translatedHeightAdded = 200;
      rerender(
        <ReadingFlow
          {...props}
          states={{
            "p1-b0-body": {
              status: "translated",
              translatedText: longText,
              expanded: false,
            },
          }}
        />,
      );
      const expectedAfterHydration = 600 + 200 + 0.5 * 200 - 600 * 0.35;
      expect(viewport.scrollTop).toBeCloseTo(expectedAfterHydration, 0);
    } finally {
      rectSpy.mockRestore();
      if (originalRect) {
        HTMLElement.prototype.getBoundingClientRect = originalRect;
      }
      if (originalClientHeight) {
        Object.defineProperty(
          HTMLElement.prototype,
          "clientHeight",
          originalClientHeight,
        );
      }
      if (originalScrollHeight) {
        Object.defineProperty(
          HTMLElement.prototype,
          "scrollHeight",
          originalScrollHeight,
        );
      }
    }
  });

  it("reports current page and anchor from a stable reading reference line instead of visible-page thresholds", async () => {
    const pageRects: Record<string, { top: number; bottom: number }> = {
      "0": { top: -150, bottom: 150 },
      "1": { top: 150, bottom: 650 },
      "2": { top: 700, bottom: 1000 },
    };
    const blockRects: Record<string, { top: number; bottom: number }> = {
      "p0-b0-title": { top: -120, bottom: -30 },
      "p0-b1-body": { top: 0, bottom: 80 },
      "p1-b0-body": { top: 180, bottom: 480 },
    };
    const rectSpy = vi
      .spyOn(HTMLElement.prototype, "getBoundingClientRect")
      .mockImplementation(function (this: HTMLElement) {
        if (this.dataset.testid === "reading-flow-viewport" || this.classList.contains("reading-flow-view")) {
          return domRect(0, 0, 800, 600);
        }
        const viewport = this.closest(".reading-flow-view") as HTMLElement | null;
        const scrollTop = viewport?.scrollTop ?? 0;
        if (this.dataset.flowPage !== undefined) {
          const base = pageRects[this.dataset.flowPage] ?? { top: 0, bottom: 0 };
          return domRect(0, base.top - scrollTop, 800, base.bottom - base.top);
        }
        if (this.dataset.flowBlock) {
          const base = blockRects[this.dataset.flowBlock] ?? { top: 0, bottom: 0 };
          return domRect(100, base.top - scrollTop, 600, base.bottom - base.top);
        }
        return domRect(0, 0, 0, 0);
      });
    const originalClientHeight = Object.getOwnPropertyDescriptor(
      HTMLElement.prototype,
      "clientHeight",
    );
    Object.defineProperty(HTMLElement.prototype, "clientHeight", {
      configurable: true,
      get(this: HTMLElement) {
        return this.dataset.testid === "reading-flow-viewport" || this.classList.contains("reading-flow-view") ? 600 : 0;
      },
    });
    try {
      const props = baseProps({ initialPageIndex: 0, initialPageOffset: 0 });
      render(<ReadingFlow {...props} />);
      const viewport = screen.getByTestId("reading-flow-viewport");
      const handler = props.onProgressChange as ReturnType<typeof vi.fn>;
      // Both page 0 and page 1 are visible in the viewport, but the stable
      // reading reference line (0 + 600 * 0.35 = 210) is inside page 1.
      expect(handler).toHaveBeenLastCalledWith(
        expect.objectContaining({
          pageIndex: 1,
          flowBlockId: "p1-b0-body",
        }),
      );
      const lastCall = handler.mock.calls.at(-1)?.[0];
      expect(lastCall?.flowBlockOffset).toBeCloseTo((210 - 180) / 300, 5);
      expect(lastCall?.pageOffset).toBeCloseTo(0.2 + 0.1 * 0.2, 5);

      // Moving the reading line within the same page does not flip pages.
      handler.mockClear();
      pageRects["1"] = { top: 150, bottom: 650 };
      viewport.scrollTop = 0;
      viewport.dispatchEvent(new Event("scroll"));
      await act(async () => {
        await Promise.resolve();
      });
      expect(handler.mock.calls.length).toBeLessThanOrEqual(1);
      for (const call of handler.mock.calls) {
        expect(call[0].pageIndex).toBe(1);
      }
    } finally {
      rectSpy.mockRestore();
      if (originalClientHeight) {
        Object.defineProperty(
          HTMLElement.prototype,
          "clientHeight",
          originalClientHeight,
        );
      }
    }
  });

  it("asks AI from a block and keeps the shared reading font scale on source+translation", async () => {
    const user = userEvent.setup();
    const props = baseProps({ fontScale: 1.5 });
    render(<ReadingFlow {...props} />);
    const flow = screen.getByTestId("reading-flow");
    expect(flow.style.getPropertyValue("--reading-font-scale")).toBe("1.5");
    const block = screen.getByTestId("flow-block-p0-b1-body");
    await user.click(within(block).getByRole("button", { name: "问 AI" }));
    expect(props.onAskAiBlock).toHaveBeenCalledWith(
      model.pages[0].blocks[1],
      0,
    );
  });
});
