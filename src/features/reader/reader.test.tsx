import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "../../App";
import type { Backend } from "../../lib/backend";
import type { PaperSummary } from "../library/types";
import { useLibraryStore } from "../library/libraryStore";
import { makeBackend as makeFixtureBackend } from "../../test/backendFixtures";
import type { PdfViewerProps } from "./PdfViewer";
import type { ReadingProgress, ViewMode } from "./types";

vi.mock("./PdfViewer", async () => {
  const React = await import("react");
  return {
    PdfViewer: (props: PdfViewerProps) =>
      React.createElement(
        "div",
        {
          "data-testid": "pdf-viewer",
          "data-view-mode": props.viewMode,
          "data-zoom": String(props.zoom),
          "data-initial-page": String(props.initialPageIndex),
          "data-initial-offset": String(props.initialPageOffset),
          "data-paper-id": props.paperId,
        },
        React.createElement(
          "button",
          {
            type: "button",
            onClick: () => props.onDocumentLoaded?.(9),
          },
          "模拟加载页数",
        ),
        React.createElement(
          "button",
          {
            type: "button",
            onClick: () =>
              props.onProgressChange({ pageIndex: 4, pageOffset: 0.5 }),
          },
          "模拟滚动",
        ),
        React.createElement(
          "button",
          {
            type: "button",
            onClick: () =>
              props.onSelectionChange?.({
                pageIndex: 1,
                textStart: 2,
                textEnd: 8,
                quoteExact: "hello!",
                rects: [[0, 0, 0.1, 0.1]],
              }),
          },
          "模拟选区",
        ),
        React.createElement(
          "button",
          {
            type: "button",
            onClick: () =>
              props.onTextModelLoaded?.({
                schemaVersion: 1,
                pipelineVersion: "text-blocks-v1",
                scannedPages: [1],
                pages: [
                  {
                    pageIndex: 0,
                    isScanned: false,
                    width: 612,
                    height: 792,
                    blocks: [],
                  },
                  {
                    pageIndex: 1,
                    isScanned: true,
                    width: 612,
                    height: 792,
                    blocks: [],
                  },
                ],
              }),
          },
          "模拟扫描页模型",
        ),
      ),
  };
});

function makePaper(overrides: Partial<PaperSummary> = {}): PaperSummary {
  return {
    id: "0193b1a0-0000-7000-8000-000000000001",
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
    pageCount: 5,
    lastOpenedAt: null,
    ...overrides,
  };
}

function makeProgress(overrides: Partial<ReadingProgress> = {}): ReadingProgress {
  return {
    pageIndex: 0,
    pageOffset: 0,
    viewMode: "bilingual",
    zoom: null,
    lastOpenedAt: "2026-12-19T00:00:00.000Z",
    updatedAt: "2026-12-19T00:00:00.000Z",
    ...overrides,
  };
}

function makeBackend(overrides: Partial<Backend> = {}): Backend {
  return makeFixtureBackend({
    listLibrary: vi.fn().mockResolvedValue({ papers: [] }),
    openPaper: vi.fn(async (paperId: string) => ({
      paper: makePaper({
        id: paperId,
        lastOpenedAt: "2026-12-19T00:00:00.000Z",
      }),
      progress: makeProgress(),
    })),
    saveReadingProgress: vi.fn(async (request) => ({
      ...makeProgress(),
      pageIndex: request.pageIndex,
      pageOffset: request.pageOffset,
      viewMode: request.viewMode,
      zoom: request.zoom,
    })),
    loadPdfBytes: vi.fn(async () => new Uint8Array([0x25, 0x50, 0x44, 0x46])),
    ...overrides,
  });
}

function viewModeButton(name: string) {
  return within(screen.getByRole("group", { name: "阅读模式" })).getByRole(
    "button",
    { name },
  );
}

describe("Reader, Translation Mode, and Reading Progress", () => {
  beforeEach(() => {
    useLibraryStore.getState().reset();
  });

  it("opens a Paper from the Library, defaults to bilingual mode, and returns to the Library", async () => {
    const user = userEvent.setup();
    const paper = makePaper();
    const openedPaper = makePaper({
      lastOpenedAt: "2026-12-19T00:00:00.000Z",
    });
    const openPaper = vi.fn().mockResolvedValue({
      paper: openedPaper,
      progress: makeProgress(),
    });
    const backend = makeBackend({
      listLibrary: vi.fn().mockResolvedValue({ papers: [paper] }),
      openPaper,
    });
    render(<App backend={backend} />);
    await screen.findByText("1 篇论文");

    await user.click(
      screen.getByRole("button", { name: "打开《Attention Is All You Need》" }),
    );

    expect(
      await screen.findByRole("heading", {
        name: "Attention Is All You Need",
        level: 1,
      }),
    ).toBeInTheDocument();
    expect(await screen.findByRole("group", { name: "阅读模式" })).toBeInTheDocument();
    expect(openPaper).toHaveBeenCalledWith(paper.id);
    expect(viewModeButton("双语")).toHaveAttribute("aria-pressed", "true");
    expect(viewModeButton("原文")).toHaveAttribute("aria-pressed", "false");
    expect(viewModeButton("译文")).toHaveAttribute("aria-pressed", "false");
    expect(screen.getByText("100%")).toBeInTheDocument();
    expect(screen.getByText("第 1 / 5 页")).toBeInTheDocument();
    expect(screen.getByText(/当前视图：双语/)).toBeInTheDocument();

    const viewer = screen.getByTestId("pdf-viewer");
    expect(viewer).toHaveAttribute("data-view-mode", "bilingual");
    expect(viewer).toHaveAttribute("data-zoom", "1");
    expect(viewer).toHaveAttribute("data-paper-id", paper.id);

    await user.click(screen.getByRole("button", { name: "文库" }));
    expect(
      await screen.findByRole("heading", { name: "文库", level: 1 }),
    ).toBeInTheDocument();
    expect(useLibraryStore.getState().papers[0].lastOpenedAt).toBe(
      openedPaper.lastOpenedAt,
    );
  });

  it("restores saved page, normalized offset, Translation Mode, and zoom on reopen", async () => {
    const user = userEvent.setup();
    const paper = makePaper({ lastOpenedAt: "2026-12-18T00:00:00.000Z" });
    const openPaper = vi.fn().mockResolvedValue({
      paper,
      progress: makeProgress({
        pageIndex: 3,
        pageOffset: 0.4,
        viewMode: "translated",
        zoom: 1.4,
      }),
    });
    const backend = makeBackend({
      listLibrary: vi.fn().mockResolvedValue({ papers: [paper] }),
      openPaper,
    });
    render(<App backend={backend} />);
    await screen.findByText("1 篇论文");
    await user.click(
      screen.getByRole("button", { name: "打开《Attention Is All You Need》" }),
    );

    expect(await screen.findByTestId("pdf-viewer")).toHaveAttribute(
      "data-view-mode",
      "translated",
    );
    expect(viewModeButton("译文")).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByText("140%")).toBeInTheDocument();
    expect(screen.getByText("第 4 / 5 页")).toBeInTheDocument();
    const viewer = screen.getByTestId("pdf-viewer");
    expect(viewer).toHaveAttribute("data-initial-page", "3");
    expect(viewer).toHaveAttribute("data-initial-offset", "0.4");
    expect(viewer).toHaveAttribute("data-zoom", "1.4");

    await user.click(screen.getByRole("button", { name: "模拟加载页数" }));
    expect(screen.getByText("第 4 / 9 页")).toBeInTheDocument();
  });

  it("switches Translation Mode only for presentation and persists it without triggering translation", async () => {
    const user = userEvent.setup();
    const paper = makePaper();
    const openPaper = vi.fn(async () => ({
      paper,
      progress: makeProgress(),
    }));
    const saveReadingProgress = vi.fn(async (request) => ({
      ...makeProgress(),
      pageIndex: request.pageIndex,
      pageOffset: request.pageOffset,
      viewMode: request.viewMode,
      zoom: request.zoom,
    }));
    const loadPdfBytes = vi.fn(async () => new Uint8Array());
    const backend = makeBackend({
      listLibrary: vi.fn().mockResolvedValue({ papers: [paper] }),
      openPaper,
      saveReadingProgress,
      loadPdfBytes,
    });
    render(<App backend={backend} />);
    await screen.findByText("1 篇论文");
    await user.click(
      screen.getByRole("button", { name: "打开《Attention Is All You Need》" }),
    );
    await screen.findByTestId("pdf-viewer");

    await user.click(viewModeButton("原文"));
    expect(viewModeButton("原文")).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByTestId("pdf-viewer")).toHaveAttribute(
      "data-view-mode",
      "original",
    );
    expect(screen.getByText(/当前视图：原文/)).toBeInTheDocument();

    await waitFor(
      () =>
        expect(saveReadingProgress).toHaveBeenCalledWith(
          expect.objectContaining({
            paperId: paper.id,
            viewMode: "original",
          }),
        ),
      { timeout: 1500 },
    );

    await user.click(viewModeButton("译文"));
    expect(viewModeButton("译文")).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByTestId("pdf-viewer")).toHaveAttribute(
      "data-view-mode",
      "translated",
    );
    expect(openPaper).toHaveBeenCalledTimes(1);
    expect(loadPdfBytes).not.toHaveBeenCalled();
    // Only Reading Progress persistence calls occur; there is no translation API.
    for (const call of saveReadingProgress.mock.calls) {
      expect(call[0]).toEqual(
        expect.objectContaining({ paperId: paper.id, pageIndex: 0 }),
      );
    }
  });

  it("persists scroll progress with debounce and flushes pending progress on back", async () => {
    const user = userEvent.setup();
    const paper = makePaper();
    const saveReadingProgress = vi.fn(async (request) => ({
      ...makeProgress(),
      pageIndex: request.pageIndex,
      pageOffset: request.pageOffset,
      viewMode: request.viewMode,
      zoom: request.zoom,
    }));
    const backend = makeBackend({
      listLibrary: vi.fn().mockResolvedValue({ papers: [paper] }),
      saveReadingProgress,
    });
    render(<App backend={backend} />);
    await screen.findByText("1 篇论文");
    await user.click(
      screen.getByRole("button", { name: "打开《Attention Is All You Need》" }),
    );
    await screen.findByTestId("pdf-viewer");

    await user.click(screen.getByRole("button", { name: "模拟选区" }));
    expect(
      await screen.findByText(/选区：第 2 页，字符 2–8（6 字符）/),
    ).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "模拟滚动" }));
    expect(screen.getByText("第 5 / 5 页")).toBeInTheDocument();

    // Immediately leave the reader before the debounce fires; close must flush.
    await user.click(screen.getByRole("button", { name: "文库" }));
    await screen.findByRole("heading", { name: "文库", level: 1 });
    await waitFor(() =>
      expect(saveReadingProgress).toHaveBeenCalledWith({
        paperId: paper.id,
        pageIndex: 4,
        pageOffset: 0.5,
        viewMode: "bilingual",
        zoom: null,
      }),
    );
  });

  it("adjusts and clamps zoom and persists the zoom value", async () => {
    const user = userEvent.setup();
    const paper = makePaper();
    const saveReadingProgress = vi.fn(async (request) => ({
      ...makeProgress(),
      pageIndex: request.pageIndex,
      pageOffset: request.pageOffset,
      viewMode: request.viewMode,
      zoom: request.zoom,
    }));
    const backend = makeBackend({
      listLibrary: vi.fn().mockResolvedValue({ papers: [paper] }),
      saveReadingProgress,
    });
    render(<App backend={backend} />);
    await screen.findByText("1 篇论文");
    await user.click(
      screen.getByRole("button", { name: "打开《Attention Is All You Need》" }),
    );
    await screen.findByTestId("pdf-viewer");

    await user.click(screen.getByRole("button", { name: "放大" }));
    expect(screen.getByText("110%")).toBeInTheDocument();
    expect(screen.getByTestId("pdf-viewer")).toHaveAttribute("data-zoom", "1.1");
    await waitFor(
      () =>
        expect(saveReadingProgress).toHaveBeenCalledWith(
          expect.objectContaining({ zoom: 1.1 }),
        ),
      { timeout: 1500 },
    );

    await user.click(screen.getByRole("button", { name: "文库" }));
    await screen.findByRole("heading", { name: "文库", level: 1 });
  });

  it("explicitly reports scanned pages detected by Text Block extraction", async () => {
    const user = userEvent.setup();
    const paper = makePaper();
    const backend = makeBackend({
      listLibrary: vi.fn().mockResolvedValue({ papers: [paper] }),
    });
    render(<App backend={backend} />);
    await screen.findByText("1 篇论文");
    await user.click(
      screen.getByRole("button", { name: "打开《Attention Is All You Need》" }),
    );
    await screen.findByTestId("pdf-viewer");

    await user.click(screen.getByRole("button", { name: "模拟扫描页模型" }));
    expect(
      await screen.findByText(/检测到扫描页（无文本层），已跳过翻译：第 2 页/),
    ).toBeInTheDocument();
  });

  it("shows an open error with retry", async () => {
    const user = userEvent.setup();
    const paper = makePaper();
    const openPaper = vi
      .fn()
      .mockRejectedValueOnce({ kind: "not_found", message: "找不到论文的 PDF 文件" })
      .mockResolvedValueOnce({
        paper,
        progress: makeProgress({ viewMode: "original" as ViewMode }),
      });
    const backend = makeBackend({
      listLibrary: vi.fn().mockResolvedValue({ papers: [paper] }),
      openPaper,
    });
    render(<App backend={backend} />);
    await screen.findByText("1 篇论文");
    await user.click(
      screen.getByRole("button", { name: "打开《Attention Is All You Need》" }),
    );

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("找不到论文的 PDF 文件");
    expect(alert).toHaveTextContent("not_found");
    await user.click(within(alert).getByRole("button", { name: "重试" }));
    expect(await screen.findByTestId("pdf-viewer")).toHaveAttribute(
      "data-view-mode",
      "original",
    );
    expect(openPaper).toHaveBeenCalledTimes(2);
  });
});
