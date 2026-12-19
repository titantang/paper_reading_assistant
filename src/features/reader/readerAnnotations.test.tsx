import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "../../App";
import type { Backend } from "../../lib/backend";
import {
  makeBackend as makeFixtureBackend,
  makeObsidianNoteStatus,
} from "../../test/backendFixtures";
import type { PaperSummary } from "../library/types";
import { useLibraryStore } from "../library/libraryStore";
import { useNavigationStore } from "../settings/navigationStore";
import { useSettingsStore } from "../settings/settingsStore";
import { useObsidianStore } from "../obsidian/obsidianStore";
import type { PdfViewerProps } from "./PdfViewer";
import type { PageTextSelection } from "./types";
import type {
  AnnotationSnapshot,
  CreateHighlightRequest,
  Highlight,
  UpdateHighlightColorRequest,
} from "./annotations/types";

const PAPER_ID = "0193b1a0-0000-7000-8000-000000000001";
const HIGHLIGHT_ID = "0193b1a0-0000-7000-8000-000000000101";

const harness = vi.hoisted(() => ({
  selection: null as PageTextSelection | null,
  rejection: null as string | null,
}));

const flowHarness = vi.hoisted(() => ({
  model: null as unknown,
}));

vi.mock("./pdfDocument", async () => {
  const React = await import("react");
  return {
    PDFJS_ASSET_BASE: "/pdfjs/",
    useReaderPdfDocument: (options: {
      enabled?: boolean;
      onDocumentLoaded?: (count: number) => void;
      onTextModelLoaded?: (model: unknown) => void;
    }) => {
      const callbacks = React.useRef(options);
      callbacks.current = options;
      React.useEffect(() => {
        if (options.enabled === false) return;
        let cancelled = false;
        Promise.resolve().then(() => {
          if (cancelled) return;
          callbacks.current.onDocumentLoaded?.(3);
          if (flowHarness.model) {
            callbacks.current.onTextModelLoaded?.(flowHarness.model);
          }
        });
        return () => {
          cancelled = true;
        };
      }, [options.enabled]);
      return {
        status: "ready" as const,
        error: null,
        pageCount: 3,
        pageSizes: Array.from({ length: 3 }, () => ({ width: 612, height: 792 })),
        source: null,
      };
    },
  };
});

vi.mock("./PdfViewer", async () => {
  const React = await import("react");
  return {
    PdfViewer: (props: PdfViewerProps) =>
      React.createElement(
        "div",
        {
          "data-testid": "pdf-viewer",
          "data-view-mode": props.viewMode,
          "data-highlight-count": String(props.highlights?.length ?? 0),
        },
        React.createElement(
          "button",
          {
            type: "button",
            onClick: () =>
              props.onSelectionChange?.(harness.selection),
          },
          "模拟选区",
        ),
        React.createElement(
          "button",
          {
            type: "button",
            onClick: () => props.onSelectionRejected?.(harness.rejection),
          },
          "模拟选区拒绝",
        ),
        React.createElement(
          "button",
          {
            type: "button",
            onClick: () => {
              const first = props.highlights?.[0];
              if (first) props.onSelectHighlight?.(first.id);
            },
          },
          "模拟点击首个高亮",
        ),
        ...(props.highlights ?? []).map((highlight) =>
          React.createElement(
            "button",
            {
              key: highlight.id,
              type: "button",
              onClick: () => props.onSelectHighlight?.(highlight.id),
            },
            `高亮-${highlight.id}`,
          ),
        ),
      ),
  };
});

function makePaper(): PaperSummary {
  return {
    id: PAPER_ID,
    title: "Attention Is All You Need",
    authors: ["Vaswani"],
    year: 2017,
    venue: null,
    doi: null,
    arxiv: null,
    targetLanguage: null,
    tags: [],
    createdAt: "2026-12-19T00:00:00.000Z",
    updatedAt: "2026-12-19T00:00:00.000Z",
    importedAt: "2026-12-19T00:00:00.000Z",
    pageCount: 3,
    lastOpenedAt: null,
  };
}

function makeFlowModel() {
  return {
    schemaVersion: 1,
    pipelineVersion: "text-blocks-v1",
    scannedPages: [],
    pages: [0, 1, 2].map((pageIndex) => ({
      pageIndex,
      isScanned: false,
      width: 612,
      height: 792,
      blocks: [
        {
          id: `p${pageIndex}-b1-body`,
          pageIndex,
          blockIndex: 0,
          kind: "body" as const,
          confidence: 0.95,
          text:
            pageIndex === 0
              ? "Attention is all you need. source quote"
              : `Page ${pageIndex + 1} source quote`,
          bbox: [0.1, 0.4, 0.9, 0.6] as [number, number, number, number],
          column: 0,
          lineCount: 2,
          translatable: true,
          skipReason: null,
        },
      ],
    })),
  };
}

function viewModeButton(name: string) {
  return within(screen.getByRole("group", { name: "阅读模式" })).getByRole(
    "button",
    { name },
  );
}

function selectSourceSubstring(element: Element, text: string) {
  const walker = document.createTreeWalker(element, NodeFilter.SHOW_TEXT);
  let node = walker.nextNode() as Text | null;
  while (node && !(node.textContent ?? "").includes(text)) {
    node = walker.nextNode() as Text | null;
  }
  if (!node || !node.textContent) throw new Error("substring not found");
  const start = node.textContent.indexOf(text);
  const range = document.createRange();
  range.setStart(node, start);
  range.setEnd(node, start + text.length);
  const selection = window.getSelection();
  selection?.removeAllRanges();
  selection?.addRange(range);
  document.dispatchEvent(new Event("selectionchange"));
}

function baseBackend(overrides: Partial<Backend> = {}): Backend {
  return makeFixtureBackend({
    listLibrary: vi.fn().mockResolvedValue({ papers: [makePaper()] }),
    openPaper: vi.fn(async () => ({
      paper: makePaper(),
      progress: {
        pageIndex: 0,
        pageOffset: 0,
        viewMode: "original" as const,
        zoom: null,
        readingFontScale: null,
        readingFlowBlockId: null,
        readingFlowBlockOffset: null,
        lastOpenedAt: "2026-12-19T00:00:00.000Z",
        updatedAt: "2026-12-19T00:00:00.000Z",
      },
    })),
    ...overrides,
  });
}

async function openReader(backend: Backend) {
  const user = userEvent.setup();
  render(<App backend={backend} />);
  await screen.findByText("1 篇论文");
  await user.click(
    screen.getByRole("button", { name: "打开《Attention Is All You Need》" }),
  );
  await screen.findByTestId("pdf-viewer");
  return user;
}

function makeHighlight(overrides: Partial<Highlight> = {}): Highlight {
  return {
    id: HIGHLIGHT_ID,
    paperId: PAPER_ID,
    pageIndex: 0,
    textStart: 3,
    textEnd: 16,
    quoteExact: "ention is all",
    quotePrefix: "Att",
    quoteSuffix: " you need.",
    rects: [[0.1, 0.7, 0.6, 0.75]] as Array<[number, number, number, number]>,
    colorKey: "yellow",
    translationSnapshot: "注意力就是全部",
    anchorStatus: "valid",
    note: {
      bodyMarkdown: "已有笔记",
      createdAt: "2026-12-19T00:00:01.000Z",
      updatedAt: "2026-12-19T00:00:02.000Z",
    },
    createdAt: "2026-12-19T00:00:00.000Z",
    updatedAt: "2026-12-19T00:00:01.000Z",
    ...overrides,
  };
}

function makeSnapshot(highlights: Highlight[] = []): AnnotationSnapshot {
  return {
    paperId: PAPER_ID,
    highlights,
    canUndo: highlights.length > 0,
    canRedo: false,
  };
}

describe("Reader annotations: highlights, notes, anchoring, undo", () => {
  beforeEach(() => {
    harness.selection = null;
    harness.rejection = null;
    flowHarness.model = makeFlowModel();
    window.getSelection()?.removeAllRanges();
    useLibraryStore.getState().reset();
    useNavigationStore.getState().reset();
    useSettingsStore.getState().reset();
  });

  it("offers 5 highlight colors and attach-note on the Selection toolbar, anchors to source text, and rejects cross-column selections", async () => {
    const createHighlight = vi.fn(async (request: CreateHighlightRequest) => ({
      ...makeSnapshot([
        makeHighlight({
          id: "0193b1a0-0000-7000-8000-000000000102",
          textStart: request.textStart,
          textEnd: request.textEnd,
          quoteExact: request.quoteExact,
          quotePrefix: request.quotePrefix,
          quoteSuffix: request.quoteSuffix,
          colorKey: request.colorKey,
        }),
      ]),
    }));
    const backend = baseBackend({
      annotationsSnapshot: vi.fn(async () => makeSnapshot()),
      createHighlight,
    });
    const user = await openReader(backend);
    expect(screen.getByTestId("pdf-viewer")).toHaveAttribute(
      "data-highlight-count",
      "0",
    );

    harness.selection = {
      pageIndex: 0,
      textStart: 3,
      textEnd: 16,
      quoteExact: "ention is all",
      quotePrefix: "Att",
      quoteSuffix: " you need.",
      rects: [[0.1, 0.7, 0.6, 0.75]],
    };
    await user.click(screen.getByRole("button", { name: "模拟选区" }));
    const toolbar = await screen.findByRole("toolbar", { name: "选区工具" });
    for (const name of ["黄色高亮", "绿色高亮", "蓝色高亮", "粉色高亮", "紫色高亮"]) {
      expect(within(toolbar).getByRole("button", { name })).toBeInTheDocument();
    }
    expect(
      within(toolbar).getByRole("button", { name: "翻译选区" }),
    ).toBeInTheDocument();
    expect(
      within(toolbar).getByRole("button", { name: "附加笔记" }),
    ).toBeInTheDocument();

    await user.click(within(toolbar).getByRole("button", { name: "蓝色高亮" }));
    await waitFor(() => expect(createHighlight).toHaveBeenCalledTimes(1));
    expect(createHighlight).toHaveBeenCalledWith({
      paperId: PAPER_ID,
      pageIndex: 0,
      textStart: 3,
      textEnd: 16,
      quoteExact: "ention is all",
      quotePrefix: "Att",
      quoteSuffix: " you need.",
      rects: [[0.1, 0.7, 0.6, 0.75]],
      colorKey: "blue",
      translationSnapshot: null,
    });
    const dialog = await screen.findByRole("dialog", { name: "高亮" });
    expect(dialog).toHaveTextContent("ention is all");
    expect(screen.queryByRole("toolbar", { name: "选区工具" })).not.toBeInTheDocument();

    // Cross-column / cross-page Selection rejection is surfaced with guidance.
    harness.rejection = "跨栏或跨页选择不被支持，请分开选择。";
    await user.click(screen.getByRole("button", { name: "模拟选区拒绝" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("请分开选择");

    // Creating in Translated mode still anchors to the Reading Flow source
    // Text Block and saves the source quote.
    await user.click(viewModeButton("译文"));
    await screen.findByTestId("reading-flow");
    const flowSource = screen.getByTestId("flow-source-p0-b1-body");
    selectSourceSubstring(flowSource, "source quote");
    await user.click(
      within(await screen.findByRole("toolbar", { name: "选区工具" })).getByRole(
        "button",
        { name: "绿色高亮" },
      ),
    );
    await waitFor(() => expect(createHighlight).toHaveBeenCalledTimes(2));
    expect(createHighlight).toHaveBeenLastCalledWith(
      expect.objectContaining({
        pageIndex: 0,
        quoteExact: "source quote",
        colorKey: "green",
        rects: [[0.1, 0.4, 0.9, 0.6]],
      }),
    );
  });

  it("shows quote, translation snapshot and note; debounces note saves, recolors, copies page link, and deletes", async () => {
    const highlight = makeHighlight();
    const updateHighlightColor = vi.fn(
      async (request: UpdateHighlightColorRequest) =>
        makeSnapshot([
          makeHighlight({
            colorKey: request.colorKey,
            note: highlight.note,
          }),
        ]),
    );
    const setHighlightNote = vi.fn(
      async (request: { bodyMarkdown: string }) =>
        makeSnapshot([
          makeHighlight({
            note: request.bodyMarkdown.trim()
              ? {
                  bodyMarkdown: request.bodyMarkdown,
                  createdAt: "2026-12-19T00:00:01.000Z",
                  updatedAt: "2026-12-19T00:00:03.000Z",
                }
              : null,
          }),
        ]),
    );
    const deleteHighlight = vi.fn(async () => makeSnapshot());
    const writeText = vi.fn().mockResolvedValue(undefined);
    const backend = baseBackend({
      annotationsSnapshot: vi.fn(async () => makeSnapshot([highlight])),
      updateHighlightColor,
      setHighlightNote,
      deleteHighlight,
    });
    const user = await openReader(backend);
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: { writeText },
    });
    expect(await screen.findByText(`高亮-${HIGHLIGHT_ID}`)).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "模拟点击首个高亮" }));
    const dialog = await screen.findByRole("dialog", { name: "高亮" });
    expect(dialog).toHaveTextContent("ention is all");
    expect(dialog).toHaveTextContent("注意力就是全部");
    const textarea = within(dialog).getByRole("textbox", {
      name: "Highlight Note",
    });
    expect(textarea).toHaveValue("已有笔记");

    await user.click(within(dialog).getByRole("button", { name: "蓝色高亮" }));
    await waitFor(() =>
      expect(updateHighlightColor).toHaveBeenCalledWith({
        paperId: PAPER_ID,
        highlightId: HIGHLIGHT_ID,
        colorKey: "blue",
      }),
    );

    await user.clear(textarea);
    await user.type(textarea, "新的笔记");
    // Debounced: not saved on every keystroke.
    expect(setHighlightNote).not.toHaveBeenCalled();
    await waitFor(
      () =>
        expect(setHighlightNote).toHaveBeenLastCalledWith({
          paperId: PAPER_ID,
          highlightId: HIGHLIGHT_ID,
          bodyMarkdown: "新的笔记",
        }),
      { timeout: 1500 },
    );

    await user.click(
      within(dialog).getByRole("button", { name: "复制页链接" }),
    );
    await waitFor(() => expect(writeText).toHaveBeenCalledTimes(1));
    expect(writeText.mock.calls[0][0]).toBe(
      "Attention Is All You Need — p. 1",
    );
    expect(writeText.mock.calls[0][0]).not.toContain("paper-assistant://");
    expect(within(dialog).getByRole("status")).toHaveTextContent("已复制页引用");

    await user.click(within(dialog).getByRole("button", { name: "删除" }));
    await waitFor(() =>
      expect(deleteHighlight).toHaveBeenCalledWith({
        paperId: PAPER_ID,
        highlightId: HIGHLIGHT_ID,
      }),
    );
    await waitFor(() =>
      expect(screen.queryByRole("dialog", { name: "高亮" })).not.toBeInTheDocument(),
    );
  });

  it("supports ⌘Z / ⇧⌘Z for annotation undo/redo while leaving focused inputs to native undo", async () => {
    const highlight = makeHighlight();
    const annotationsUndo = vi.fn(async () =>
      makeSnapshot([makeHighlight({ colorKey: "green" })]),
    );
    const annotationsRedo = vi.fn(async () =>
      makeSnapshot([makeHighlight({ colorKey: "blue" })]),
    );
    const backend = baseBackend({
      annotationsSnapshot: vi.fn(async () => makeSnapshot([highlight])),
      annotationsUndo,
      annotationsRedo,
    });
    const user = await openReader(backend);
    await screen.findByText(`高亮-${HIGHLIGHT_ID}`);

    fireEvent.keyDown(window, { key: "z", metaKey: true });
    await waitFor(() => expect(annotationsUndo).toHaveBeenCalledWith(PAPER_ID));
    fireEvent.keyDown(window, { key: "z", metaKey: true, shiftKey: true });
    await waitFor(() => expect(annotationsRedo).toHaveBeenCalledWith(PAPER_ID));

    await user.click(screen.getByRole("button", { name: "模拟点击首个高亮" }));
    const dialog = await screen.findByRole("dialog", { name: "高亮" });
    const textarea = within(dialog).getByRole("textbox", {
      name: "Highlight Note",
    });
    textarea.focus();
    annotationsUndo.mockClear();
    fireEvent.keyDown(textarea, { key: "z", metaKey: true, bubbles: true });
    expect(annotationsUndo).not.toHaveBeenCalled();
  });

  it("opens the note field for 附加笔记 and reuses an existing identical selection", async () => {
    const highlight = makeHighlight({ note: null });
    const createHighlight = vi.fn(async () => makeSnapshot([highlight]));
    const updateHighlightColor = vi.fn(async () => makeSnapshot([highlight]));
    const backend = baseBackend({
      annotationsSnapshot: vi.fn(async () => makeSnapshot([highlight])),
      createHighlight,
      updateHighlightColor,
    });
    const user = await openReader(backend);
    harness.selection = {
      pageIndex: 0,
      textStart: 3,
      textEnd: 16,
      quoteExact: "ention is all",
      quotePrefix: "Att",
      quoteSuffix: " you need.",
      rects: [[0.1, 0.7, 0.6, 0.75]],
    };
    await user.click(screen.getByRole("button", { name: "模拟选区" }));
    await user.click(
      within(screen.getByRole("toolbar", { name: "选区工具" })).getByRole(
        "button",
        { name: "附加笔记" },
      ),
    );
    const dialog = await screen.findByRole("dialog", { name: "高亮" });
    const textarea = within(dialog).getByRole("textbox", {
      name: "Highlight Note",
    });
    await waitFor(() => expect(textarea).toHaveFocus());
    // Identical selection reuses existing highlight rather than creating a duplicate.
    expect(createHighlight).not.toHaveBeenCalled();
  });
});


describe("Reader Obsidian sync triggers", () => {
  beforeEach(() => {
    harness.selection = null;
    harness.rejection = null;
    useLibraryStore.getState().reset();
    useNavigationStore.getState().reset();
    useSettingsStore.getState().reset();
    useObsidianStore.getState().reset();
  });

  it("notifies and flushes Obsidian only after the final debounced note save on reader unmount", async () => {
    const events: string[] = [];
    const highlight = makeHighlight();
    const setHighlightNote = vi.fn(async () => {
      events.push("set-note");
      return makeSnapshot([
        makeHighlight({
          note: {
            bodyMarkdown: "未提交的笔记",
            createdAt: "2026-12-19T00:00:01.000Z",
            updatedAt: "2026-12-19T00:00:03.000Z",
          },
        }),
      ]);
    });
    const notify = vi.fn(async (paperId: string) => {
      events.push(`notify:${paperId}`);
      return makeObsidianNoteStatus({ paperId });
    });
    const flush = vi.fn(async (paperId: string) => {
      events.push(`flush:${paperId}`);
      return makeObsidianNoteStatus({ paperId });
    });
    const backend = baseBackend({
      annotationsSnapshot: vi.fn(async () => makeSnapshot([highlight])),
      setHighlightNote,
      obsidianNotifyChange: notify,
      obsidianFlush: flush,
    });
    const user = userEvent.setup();
    const view = render(<App backend={backend} />);
    await screen.findByText("1 篇论文");
    await user.click(
      screen.getByRole("button", { name: "打开《Attention Is All You Need》" }),
    );
    await screen.findByTestId("pdf-viewer");
    await user.click(screen.getByRole("button", { name: "模拟点击首个高亮" }));
    const dialog = await screen.findByRole("dialog", { name: "高亮" });
    const textarea = within(dialog).getByRole("textbox", {
      name: "Highlight Note",
    });
    await user.clear(textarea);
    await user.type(textarea, "未提交的笔记");
    // Unmount before the 400ms note debounce fires; the popover cleanup must
    // flush the note, notify Obsidian, and only then flush the pending sync.
    view.unmount();
    await waitFor(() =>
      expect(setHighlightNote).toHaveBeenCalledWith({
        paperId: PAPER_ID,
        highlightId: HIGHLIGHT_ID,
        bodyMarkdown: "未提交的笔记",
      }),
    );
    await waitFor(() => expect(notify).toHaveBeenCalledWith(PAPER_ID));
    await waitFor(() => expect(flush).toHaveBeenCalledWith(PAPER_ID, false));
    const setIndex = events.indexOf("set-note");
    const notifyIndex = events.indexOf(`notify:${PAPER_ID}`);
    const flushIndex = events.indexOf(`flush:${PAPER_ID}`);
    expect(setIndex).toBeGreaterThanOrEqual(0);
    expect(notifyIndex).toBeGreaterThan(setIndex);
    expect(flushIndex).toBeGreaterThan(notifyIndex);
  });

  it("notifies Rust after annotation changes and flushes on blur/leaving without sending Markdown", async () => {
    const notify = vi
      .fn()
      .mockResolvedValue(makeObsidianNoteStatus());
    const flush = vi
      .fn()
      .mockResolvedValue(makeObsidianNoteStatus());
    const createHighlight = vi.fn(async () =>
      makeSnapshot([
        makeHighlight({
          id: "0193b1a0-0000-7000-8000-000000000102",
        }),
      ]),
    );
    const backend = baseBackend({
      annotationsSnapshot: vi.fn(async () => makeSnapshot()),
      createHighlight,
      obsidianNotifyChange: notify,
      obsidianFlush: flush,
    });
    const user = await openReader(backend);
    harness.selection = {
      pageIndex: 0,
      textStart: 3,
      textEnd: 16,
      quoteExact: "ention is all",
      quotePrefix: "Att",
      quoteSuffix: " you need.",
      rects: [[0.1, 0.7, 0.6, 0.75]],
    };
    await user.click(screen.getByRole("button", { name: "模拟选区" }));
    await user.click(
      within(screen.getByRole("toolbar", { name: "选区工具" })).getByRole(
        "button",
        { name: "黄色高亮" },
      ),
    );
    await waitFor(() => expect(notify).toHaveBeenCalledWith(PAPER_ID));
    // The webview only sends the paper id; it never sends note Markdown.
    expect(notify.mock.calls[0]).toEqual([PAPER_ID]);

    fireEvent.blur(window);
    await waitFor(() => expect(flush).toHaveBeenCalledWith(PAPER_ID, false));

    flush.mockClear();
    await user.click(screen.getByRole("button", { name: "文库" }));
    await waitFor(() => expect(flush).toHaveBeenCalledWith(PAPER_ID, false));
  });
});
