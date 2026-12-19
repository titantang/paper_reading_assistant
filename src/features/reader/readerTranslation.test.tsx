import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "../../App";
import type { Backend } from "../../lib/backend";
import {
  makeBackend as makeFixtureBackend,
  makeGeneralSettings,
  makeProvider,
  makeSelectionTranslationResult,
  makeTranslationRoute,
  makeTranslationSummary,
  makeWholePaperPlan,
  makeWholePaperSummary,
} from "../../test/backendFixtures";
import type { PaperSummary } from "../library/types";
import { useLibraryStore } from "../library/libraryStore";
import { useNavigationStore } from "../settings/navigationStore";
import { useSettingsStore } from "../settings/settingsStore";
import type { PdfViewerProps } from "./PdfViewer";
import type { DocumentTextModel } from "./text/types";
import type { PageTextSelection } from "./types";
import type {
  TranslationEvent,
  TranslationRunSummary,
  WholePaperEvent,
  WholePaperSummary,
} from "./translation/types";

const harness = vi.hoisted(() => ({
  model: null as unknown,
  scrollTarget: { pageIndex: 0, pageOffset: 0 },
  selection: null as unknown,
}));

vi.mock("./pdfDocument", async () => {
  const React = await import("react");
  return {
    PDFJS_ASSET_BASE: "/pdfjs/",
    useReaderPdfDocument: (options: {
      enabled?: boolean;
      onDocumentLoaded?: (count: number) => void;
      onTextModelLoaded?: (model: DocumentTextModel) => void;
    }) => {
      const callbacks = React.useRef(options);
      callbacks.current = options;
      React.useEffect(() => {
        if (options.enabled === false) return;
        let cancelled = false;
        Promise.resolve().then(() => {
          if (cancelled) return;
          callbacks.current.onDocumentLoaded?.(3);
          if (harness.model) {
            callbacks.current.onTextModelLoaded?.(
              harness.model as DocumentTextModel,
            );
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
        },
        React.createElement(
          "button",
          {
            type: "button",
            onClick: () =>
              props.onProgressChange?.({
                pageIndex: harness.scrollTarget.pageIndex,
                pageOffset: harness.scrollTarget.pageOffset,
              }),
          },
          "模拟滚动进度",
        ),
        React.createElement(
          "button",
          {
            type: "button",
            onClick: () =>
              props.onSelectionChange?.(
                harness.selection as PageTextSelection | null,
              ),
          },
          "模拟文本选区",
        ),
      ),
  };
});

const PAPER_ID = "0193b1a0-0000-7000-8000-000000000001";

function makePaper(overrides: Partial<PaperSummary> = {}): PaperSummary {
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
    ...overrides,
  };
}

function block(
  pageIndex: number,
  blockIndex: number,
  id: string,
  kind: DocumentTextModel["pages"][number]["blocks"][number]["kind"],
  text: string,
) {
  const translatable = ![
    "formula",
    "figure_table_internal",
    "code",
    "reference_entry",
    "header",
    "footer",
    "numeric_citation",
  ].includes(kind);
  return {
    id,
    pageIndex,
    blockIndex,
    kind,
    confidence: 0.9,
    text,
    bbox: [0.1, 0.2 + blockIndex * 0.05, 0.9, 0.26 + blockIndex * 0.05] as [
      number,
      number,
      number,
      number,
    ],
    column: 0,
    lineCount: 2,
    translatable,
    skipReason: translatable ? null : "硬跳过",
  };
}

function makeModel(blockCountPerPage = 3): DocumentTextModel {
  const longText =
    "这是一个较长的正文段落，用于验证长译文在源 Text Block 范围内缩排并可以展开或收起。".repeat(
      2,
    );
  const pages = [0, 1, 2].map((pageIndex) => {
    const blocks = [];
    if (pageIndex === 0) {
      blocks.push(
        block(0, 0, "p0-b0-title", "title", "Attention Is All You Need"),
        block(0, 1, "p0-b1-body", "body", "A body paragraph."),
        block(0, 2, "p0-b2-formula", "formula", "x = y + z"),
      );
      if (blockCountPerPage > 3) {
        blocks.push(block(0, 3, "p0-b3-long", "body", longText));
      }
    } else {
      for (let index = 0; index < blockCountPerPage; index += 1) {
        blocks.push(
          block(
            pageIndex,
            index,
            `p${pageIndex}-b${index}-body`,
            "body",
            `Page ${pageIndex + 1} block ${index}.`,
          ),
        );
      }
    }
    return {
      pageIndex,
      isScanned: false,
      width: 612,
      height: 792,
      blocks,
    };
  });
  return {
    schemaVersion: 1,
    pipelineVersion: "text-blocks-v1",
    scannedPages: [],
    pages,
  };
}

function baseBackend(overrides: Partial<Backend> = {}): Backend {
  return makeFixtureBackend({
    listLibrary: vi.fn().mockResolvedValue({ papers: [makePaper()] }),
    openPaper: vi.fn(async () => ({
      paper: makePaper(),
      progress: {
        pageIndex: 0,
        pageOffset: 0,
        viewMode: "bilingual" as const,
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
  await screen.findByTestId("reading-flow");
  await screen.findByTestId("flow-block-p0-b0-title");
  return user;
}

async function loadModel(_user?: ReturnType<typeof userEvent.setup>) {
  // The mocked PDF document supplies the Text Block model on open.
  await screen.findByTestId("flow-block-p0-b0-title");
}

function viewModeButton(name: string) {
  return within(screen.getByRole("group", { name: "阅读模式" })).getByRole(
    "button",
    { name },
  );
}

function resetStores() {
  useLibraryStore.getState().reset();
  useNavigationStore.getState().reset();
  useSettingsStore.getState().reset();
}

describe("Reader immersive translation", () => {
  beforeEach(() => {
    resetStores();
    harness.model = makeModel();
    harness.scrollTarget = { pageIndex: 0, pageOffset: 0 };
    harness.selection = null;
  });

  it("shows the provider and local/cloud badge and never translates on open or mode switching", async () => {
    const translatePage = vi.fn();
    const translationCachedPage = vi.fn().mockResolvedValue({
      routeConfigured: true,
      targetLanguage: "zh-CN",
      blocks: [],
    });
    const backend = baseBackend({ translatePage, translationCachedPage });
    const user = await openReader(backend);
    await loadModel(user);

    const bar = await screen.findByLabelText("翻译状态与 Provider");
    await within(bar).findByText(/翻译：Deterministic Mock · mock-fast/);
    expect(within(bar).getByText("本地")).toBeInTheDocument();
    expect(within(bar).getByText(/目标语言：zh-CN/)).toBeInTheDocument();

    await user.click(viewModeButton("原文"));
    await screen.findByTestId("pdf-viewer");
    await user.click(screen.getByRole("button", { name: "模拟滚动进度" }));
    await user.click(viewModeButton("译文"));
    await screen.findByTestId("reading-flow");
    await new Promise((resolve) => setTimeout(resolve, 450));

    expect(translatePage).not.toHaveBeenCalled();
    expect(translationCachedPage).toHaveBeenCalledWith(PAPER_ID, 0);
  });

  it("translates the visible page with progressive block statuses, retry, and reading-order sidebar", async () => {
    const events: Array<(event: TranslationEvent) => void> = [];
    let resolveFirst: (summary: TranslationRunSummary) => void = () => {};
    const translatePage = vi.fn(
      (
        _request: unknown,
        onEvent: (event: TranslationEvent) => void,
      ): Promise<TranslationRunSummary> => {
        events.push(onEvent);
        if (events.length === 1) {
          return new Promise<TranslationRunSummary>((resolve) => {
            resolveFirst = resolve;
          });
        }
        onEvent({
          type: "block",
          blockId: "p0-b1-body",
          pageIndex: 0,
          status: "translated",
          translatedText: "重试后的正文译文",
        });
        return Promise.resolve(
          makeTranslationSummary({ jobId: "job-2", translatedCount: 1 }),
        );
      },
    );
    const backend = baseBackend({ translatePage });
    const user = await openReader(backend);
    await loadModel(user);
    const titleBlock = screen.getByTestId("flow-block-p0-b0-title");
    expect(titleBlock).toHaveAttribute("data-status", "untranslated");

    await user.click(screen.getByRole("button", { name: "翻译本页" }));
    await waitFor(() => expect(translatePage).toHaveBeenCalledTimes(1));
    expect(translatePage).toHaveBeenCalledWith(
      {
        paperId: PAPER_ID,
        pageIndex: 0,
        priority: "visible",
        blockIds: null,
      },
      expect.any(Function),
    );
    // Hard-skip formula becomes a visual skip placeholder with a readable reason.
    const formulaBlock = screen.getByTestId("flow-block-p0-b2-formula");
    expect(formulaBlock).toHaveAttribute("data-status", "skipped");
    expect(formulaBlock).toHaveTextContent("已跳过");
    expect(formulaBlock).toHaveTextContent("公式不翻译");
    expect(screen.getByTestId("flow-block-p0-b0-title")).toHaveAttribute(
      "data-status",
      "queued",
    );

    await act(async () => {
      events[0]({
        type: "started",
        jobId: "0193b1a0-0000-7000-8000-000000000077",
        providerId: "mock",
        providerLabel: "Deterministic Mock",
        model: "mock-fast",
        local: true,
        cloud: false,
        targetLanguage: "zh-CN",
        promptVersion: "translation-v1",
      });
      events[0]({
        type: "block",
        blockId: "p0-b0-title",
        pageIndex: 0,
        status: "loading",
      });
    });
    expect(screen.getByTestId("flow-block-p0-b0-title")).toHaveTextContent(
      "翻译中",
    );
    expect(
      screen.getByRole("button", { name: "取消翻译" }),
    ).toBeEnabled();

    await act(async () => {
      events[0]({
        type: "block",
        blockId: "p0-b0-title",
        pageIndex: 0,
        status: "translated",
        translatedText: "注意力就是你所需要的一切",
        cached: false,
      });
      events[0]({
        type: "block",
        blockId: "p0-b1-body",
        pageIndex: 0,
        status: "error",
        error: {
          kind: "provider_request",
          message: "Provider openai 请求无效",
          retryable: false,
        },
      });
      events[0]({
        type: "completed",
        jobId: "0193b1a0-0000-7000-8000-000000000077",
        totalBlocks: 3,
        translatedCount: 1,
        cachedCount: 0,
        skippedCount: 1,
        failedCount: 1,
        cancelled: false,
        scannedPage: false,
      });
    });
    const titleItem = screen.getByTestId("flow-block-p0-b0-title");
    expect(titleItem).toHaveTextContent("已翻译");
    expect(titleItem).toHaveTextContent("注意力就是你所需要的一切");
    const bodyItem = screen.getByTestId("flow-block-p0-b1-body");
    expect(bodyItem).toHaveAttribute("data-status", "error");
    expect(bodyItem).toHaveTextContent("失败：Provider openai 请求无效");

    await act(async () => {
      resolveFirst(makeTranslationSummary({ translatedCount: 1, failedCount: 1 }));
    });

    await user.click(within(bodyItem).getByRole("button", { name: "重试" }));
    await waitFor(() => expect(translatePage).toHaveBeenCalledTimes(2));
    expect(translatePage).toHaveBeenLastCalledWith(
      {
        paperId: PAPER_ID,
        pageIndex: 0,
        priority: "visible",
        blockIds: ["p0-b1-body"],
      },
      expect.any(Function),
    );
    await waitFor(() =>
      expect(screen.getByTestId("flow-block-p0-b1-body")).toHaveTextContent(
        "重试后的正文译文",
      ),
    );
  });

  it("queues the next page as low-priority prefetch on scroll, deferring while a visible run is active", async () => {
    let resolveFirst: (summary: TranslationRunSummary) => void = () => {};
    const translatePage = vi.fn(
      (
        _request: unknown,
        onEvent: (event: TranslationEvent) => void,
      ): Promise<TranslationRunSummary> => {
        if (translatePage.mock.calls.length === 1) {
          onEvent({
            type: "started",
            jobId: "0193b1a0-0000-7000-8000-000000000078",
            providerId: "mock",
            providerLabel: "Deterministic Mock",
            model: "mock-fast",
            local: true,
            cloud: false,
            targetLanguage: "zh-CN",
            promptVersion: "translation-v1",
          });
          return new Promise<TranslationRunSummary>((resolve) => {
            resolveFirst = resolve;
          });
        }
        return Promise.resolve(
          makeTranslationSummary({ jobId: "job-prefetch" }),
        );
      },
    );
    const backend = baseBackend({ translatePage });
    const user = await openReader(backend);
    await loadModel(user);
    await user.click(screen.getByRole("button", { name: "翻译本页" }));
    await waitFor(() => expect(translatePage).toHaveBeenCalledTimes(1));

    // Use Original mode's mocked PDF scroll to report a progress change.
    await user.click(viewModeButton("原文"));
    await screen.findByTestId("pdf-viewer");
    harness.scrollTarget = { pageIndex: 0, pageOffset: 0.5 };
    await user.click(screen.getByRole("button", { name: "模拟滚动进度" }));
    // Wait past the prefetch debounce; visible run is still in flight, so the
    // low-priority prefetch waits instead of competing for requests.
    await new Promise((resolve) => setTimeout(resolve, 420));
    expect(translatePage).toHaveBeenCalledTimes(1);

    await act(async () => {
      resolveFirst(makeTranslationSummary({ translatedCount: 3 }));
    });
    await waitFor(() => expect(translatePage).toHaveBeenCalledTimes(2), {
      timeout: 1500,
    });
    expect(translatePage).toHaveBeenLastCalledWith(
      {
        paperId: PAPER_ID,
        pageIndex: 1,
        priority: "prefetch",
        blockIds: null,
      },
      expect.any(Function),
    );
  });

  it("gates first cloud send behind the disclosure modal before calling translatePage", async () => {
    const cloudProvider = makeProvider({
      id: "openai",
      label: "OpenAI",
      cloud: true,
      local: false,
      saved: true,
      hasKey: true,
      keyHint: "…abcd",
      privacy: {
        requiresDisclosure: true,
        acknowledged: false,
        acknowledgementOutdated: false,
        acknowledgedVersion: null,
        disclosure: {
          version: "2026-12-19.1",
          providerLabel: "OpenAI",
          endpoint: "https://api.openai.com/v1",
          whatIsSent: "发送当前页 Text Block",
          neverSent: "绝不发送整份 PDF",
          trainingRetention: "OpenAI 留存说明",
          deepseekWarning: null,
        },
      },
    });
    const unacknowledgedRoute = makeTranslationRoute({
      provider: cloudProvider,
      providerId: "openai",
      providerLabel: "OpenAI",
      model: "gpt-6-luna",
      local: false,
      cloud: true,
    });
    const acknowledgedProvider = {
      ...cloudProvider,
      privacy: {
        ...cloudProvider.privacy,
        acknowledged: true,
        acknowledgedVersion: "2026-12-19.1",
      },
    };
    const acknowledgedRoute = makeTranslationRoute({
      ...unacknowledgedRoute,
      provider: acknowledgedProvider,
    });
    const translationRoute = vi
      .fn()
      .mockResolvedValueOnce(unacknowledgedRoute)
      .mockResolvedValue(acknowledgedRoute);
    const settingsAcknowledgeDisclosure = vi
      .fn()
      .mockResolvedValue({ providers: [], taskDefaults: {}, privacyAcknowledgements: [] });
    const translatePage = vi
      .fn()
      .mockResolvedValue(makeTranslationSummary({ jobId: "job-cloud" }));
    const backend = baseBackend({
      translationRoute,
      settingsAcknowledgeDisclosure,
      translatePage,
    });
    const user = await openReader(backend);
    await loadModel(user);
    const bar = await screen.findByLabelText("翻译状态与 Provider");
    expect(await within(bar).findByText("云端")).toBeInTheDocument();
    expect(within(bar).getByText("未确认云端披露")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "翻译本页" }));
    const dialog = await screen.findByRole("dialog", {
      name: /云端隐私披露 — OpenAI/,
    });
    expect(dialog).toHaveTextContent("https://api.openai.com/v1");
    expect(translatePage).not.toHaveBeenCalled();

    await user.click(
      within(dialog).getByRole("button", { name: "我已知悉并继续" }),
    );
    await waitFor(() =>
      expect(settingsAcknowledgeDisclosure).toHaveBeenCalledWith("openai"),
    );
    await waitFor(() => expect(translatePage).toHaveBeenCalledTimes(1));
    expect(translatePage).toHaveBeenCalledWith(
      expect.objectContaining({
        paperId: PAPER_ID,
        pageIndex: 0,
        priority: "visible",
      }),
      expect.any(Function),
    );
  });

  it("guides to Settings when translation default is missing and never calls the provider", async () => {
    const translatePage = vi.fn();
    const backend = baseBackend({
      translationRoute: vi.fn().mockResolvedValue(
        makeTranslationRoute({
          configured: false,
          provider: null,
          providerId: null,
          providerLabel: null,
          model: null,
          local: false,
          cloud: false,
          message: "尚未配置翻译默认；请在设置中选择 Provider 与模型",
          action: "open_settings:providers",
        }),
      ),
      translatePage,
    });
    const user = await openReader(backend);
    await loadModel(user);
    expect(
      await screen.findByText(/尚未配置翻译默认；请在设置中选择 Provider 与模型/),
    ).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "翻译本页" }));
    const openSettingsButtons = screen.getAllByRole("button", {
      name: "打开设置",
    });
    expect(openSettingsButtons.length).toBeGreaterThan(0);
    useNavigationStore.getState().setSettingsSection("general");
    await user.click(openSettingsButtons[0]);
    expect(
      await screen.findByRole("heading", { name: "设置" }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "供应商与模型" }),
    ).toHaveAttribute("aria-current", "page");
    expect(translatePage).not.toHaveBeenCalled();
  });

  it("hydrates cached translations from SQLite without any Provider call", async () => {
    const translatePage = vi.fn();
    const translationCachedPage = vi.fn().mockResolvedValue({
      routeConfigured: true,
      targetLanguage: "zh-CN",
      blocks: [
        { blockId: "p0-b0-title", translatedText: "预缓存标题译文" },
      ],
    });
    const backend = baseBackend({ translatePage, translationCachedPage });
    const user = await openReader(backend);
    await loadModel(user);
    expect(await screen.findByText("预缓存标题译文")).toBeInTheDocument();
    expect(translatePage).not.toHaveBeenCalled();
  });

  it("cancels an in-flight visible job via translationCancel", async () => {
    let onEventRef: ((event: TranslationEvent) => void) | null = null;
    const translatePage = vi.fn(
      (
        _request: unknown,
        onEvent: (event: TranslationEvent) => void,
      ): Promise<TranslationRunSummary> => {
        onEventRef = onEvent;
        return new Promise<TranslationRunSummary>(() => {});
      },
    );
    const translationCancel = vi.fn().mockResolvedValue(true);
    const backend = baseBackend({ translatePage, translationCancel });
    const user = await openReader(backend);
    await loadModel(user);
    await user.click(screen.getByRole("button", { name: "翻译本页" }));
    await waitFor(() => expect(translatePage).toHaveBeenCalledTimes(1));
    await act(async () => {
      onEventRef?.({
        type: "started",
        jobId: "0193b1a0-0000-7000-8000-000000000099",
        providerId: "mock",
        providerLabel: "Deterministic Mock",
        model: "mock-fast",
        local: true,
        cloud: false,
        targetLanguage: "zh-CN",
        promptVersion: "translation-v1",
      });
    });
    await user.click(screen.getByRole("button", { name: "取消翻译" }));
    expect(translationCancel).toHaveBeenCalledWith(
      "0193b1a0-0000-7000-8000-000000000099",
    );
  });

  it("auto-translates the current page only when the explicit setting is enabled", async () => {
    const translatePage = vi
      .fn()
      .mockResolvedValue(makeTranslationSummary({ translatedCount: 3 }));
    const backend = baseBackend({
      settingsGetGeneral: vi
        .fn()
        .mockResolvedValue(
          makeGeneralSettings({ autoTranslateCurrentPage: true }),
        ),
      translatePage,
    });
    const user = await openReader(backend);
    await loadModel(user);
    await waitFor(() => expect(translatePage).toHaveBeenCalledTimes(1));
    expect(translatePage).toHaveBeenCalledWith(
      expect.objectContaining({
        pageIndex: 0,
        priority: "visible",
      }),
      expect.any(Function),
    );
  });

  it("confirms whole-paper translation with page/block counts and configured cost estimate", async () => {
    const translationWholePaperPlan = vi.fn().mockResolvedValue(
      makeWholePaperPlan({
        costEstimate: {
          inputTokens: 1000,
          outputTokens: 1200,
          inputPricePerMillion: 2,
          outputPricePerMillion: 8,
          estimatedCost: 0.0116,
          currency: "USD",
        },
      }),
    );
    const translateWholePaper = vi.fn(
      async (
        _paperId: string,
        onEvent: (event: WholePaperEvent) => void,
      ): Promise<WholePaperSummary> => {
        const jobId = "0193b1a0-0000-7000-8000-000000000098";
        onEvent({
          type: "started",
          jobId,
          providerId: "mock",
          providerLabel: "Deterministic Mock",
          model: "mock-fast",
          local: true,
          cloud: false,
          targetLanguage: "zh-CN",
          promptVersion: "translation-v1",
          totalPages: 3,
          totalBlocks: 8,
          pendingBlocks: 6,
        });
        onEvent({
          type: "completed",
          jobId,
          totalPages: 3,
          translatedCount: 0,
          cachedCount: 0,
          skippedCount: 0,
          failedCount: 0,
          scannedPages: [],
          paused: false,
          cancelled: false,
        });
        return makeWholePaperSummary({ jobId });
      },
    );
    const backend = baseBackend({
      translationWholePaperPlan,
      translateWholePaper,
    });
    const user = await openReader(backend);
    await loadModel(user);

    await user.click(screen.getByRole("button", { name: "翻译整篇" }));
    const dialog = await screen.findByRole("dialog", {
      name: "整篇翻译确认",
    });
    expect(await within(dialog).findByText(/共 3 页/)).toHaveTextContent(
      "8 个 Text Block",
    );
    expect(within(dialog).getByText(/已有缓存 1/)).toBeInTheDocument();
    expect(within(dialog).getByText(/待翻译 6/)).toBeInTheDocument();
    expect(within(dialog).getByText(/预计费用：\$0\.0116/)).toBeInTheDocument();
    expect(translationWholePaperPlan).toHaveBeenCalledWith(PAPER_ID);
    expect(translateWholePaper).not.toHaveBeenCalled();

    await user.click(within(dialog).getByRole("button", { name: "开始翻译" }));
    await waitFor(() =>
      expect(translateWholePaper).toHaveBeenCalledWith(
        PAPER_ID,
        expect.any(Function),
      ),
    );
  });

  it("omits the cost estimate when prices are not configured", async () => {
    const backend = baseBackend({
      translationWholePaperPlan: vi
        .fn()
        .mockResolvedValue(makeWholePaperPlan({ costEstimate: null })),
    });
    const user = await openReader(backend);
    await loadModel(user);
    await user.click(screen.getByRole("button", { name: "翻译整篇" }));
    const dialog = await screen.findByRole("dialog", {
      name: "整篇翻译确认",
    });
    expect(await within(dialog).findByText(/共 3 页/)).toBeInTheDocument();
    expect(within(dialog).queryByText(/预计费用/)).toBeNull();
  });

  it("pauses whole-paper translation, resumes from cache, and cancels explicitly", async () => {
    const events: Array<(event: WholePaperEvent) => void> = [];
    let resolveFirst: (summary: WholePaperSummary) => void = () => {};
    const translateWholePaper = vi.fn(
      (
        _paperId: string,
        onEvent: (event: WholePaperEvent) => void,
      ): Promise<WholePaperSummary> => {
        events.push(onEvent);
        if (events.length === 1) {
          return new Promise<WholePaperSummary>((resolve) => {
            resolveFirst = resolve;
          });
        }
        if (events.length === 2) {
          onEvent({
            type: "block",
            blockId: "p1-b0-body",
            pageIndex: 1,
            status: "translated",
            translatedText: "恢复后的第二页译文",
          });
          return Promise.resolve(
            makeWholePaperSummary({
              jobId: "0193b1a0-0000-7000-8000-000000000097",
              translatedCount: 4,
              cachedCount: 2,
            }),
          );
        }
        return new Promise<WholePaperSummary>(() => {});
      },
    );
    const translationPause = vi.fn().mockResolvedValue(true);
    const translationCancel = vi.fn().mockResolvedValue(true);
    const backend = baseBackend({
      translateWholePaper,
      translationPause,
      translationCancel,
      translationWholePaperPlan: vi
        .fn()
        .mockResolvedValue(makeWholePaperPlan({ costEstimate: null })),
    });
    const user = await openReader(backend);
    await loadModel(user);

    await user.click(screen.getByRole("button", { name: "翻译整篇" }));
    const dialog = await screen.findByRole("dialog", {
      name: "整篇翻译确认",
    });
    await within(dialog).findByText(/共 3 页/);
    await user.click(within(dialog).getByRole("button", { name: "开始翻译" }));
    await waitFor(() => expect(translateWholePaper).toHaveBeenCalledTimes(1));
    await act(async () => {
      events[0]({
        type: "started",
        jobId: "0193b1a0-0000-7000-8000-000000000096",
        providerId: "mock",
        providerLabel: "Deterministic Mock",
        model: "mock-fast",
        local: true,
        cloud: false,
        targetLanguage: "zh-CN",
        promptVersion: "translation-v1",
        totalPages: 3,
        totalBlocks: 8,
        pendingBlocks: 6,
      });
      events[0]({
        type: "block",
        blockId: "p0-b0-title",
        pageIndex: 0,
        status: "translated",
        translatedText: "已完成的标题译文",
      });
    });
    const controls = await screen.findByRole("group", {
      name: "整篇翻译控制",
    });
    await user.click(within(controls).getByRole("button", { name: "暂停" }));
    expect(translationPause).toHaveBeenCalledWith(
      "0193b1a0-0000-7000-8000-000000000096",
    );
    await act(async () => {
      events[0]({
        type: "completed",
        jobId: "0193b1a0-0000-7000-8000-000000000096",
        totalPages: 3,
        translatedCount: 1,
        cachedCount: 0,
        skippedCount: 0,
        failedCount: 0,
        scannedPages: [],
        paused: true,
        cancelled: false,
      });
      resolveFirst(makeWholePaperSummary({ paused: true, translatedCount: 1 }));
    });

    const resume = await screen.findByRole("button", { name: "继续翻译" });
    await user.click(resume);
    await waitFor(() => expect(translateWholePaper).toHaveBeenCalledTimes(2));
    expect(
      await screen.findByText(/整篇翻译完成：已译 4（缓存 2）/),
    ).toBeInTheDocument();

    // Start a fresh confirmed run to verify explicit cancellation.
    await user.click(screen.getByRole("button", { name: "翻译整篇" }));
    const dialogAgain = await screen.findByRole("dialog", {
      name: "整篇翻译确认",
    });
    await within(dialogAgain).findByText(/共 3 页/);
    await user.click(
      within(dialogAgain).getByRole("button", { name: "开始翻译" }),
    );
    await waitFor(() => expect(translateWholePaper).toHaveBeenCalledTimes(3));
    await act(async () => {
      events[2]({
        type: "started",
        jobId: "0193b1a0-0000-7000-8000-000000000095",
        providerId: "mock",
        providerLabel: "Deterministic Mock",
        model: "mock-fast",
        local: true,
        cloud: false,
        targetLanguage: "zh-CN",
        promptVersion: "translation-v1",
        totalPages: 3,
        totalBlocks: 8,
        pendingBlocks: 6,
      });
    });
    const cancelControls = await screen.findByRole("group", {
      name: "整篇翻译控制",
    });
    await user.click(within(cancelControls).getByRole("button", { name: "取消" }));
    expect(translationCancel).toHaveBeenCalledWith(
      "0193b1a0-0000-7000-8000-000000000095",
    );
  });

  it("offers explicit retry and switch to local Ollama after cloud failure without auto switching", async () => {
    const cloudProvider = makeProvider({
      id: "openai",
      label: "OpenAI",
      cloud: true,
      local: false,
      saved: true,
      hasKey: true,
      keyHint: "…abcd",
      privacy: {
        requiresDisclosure: true,
        acknowledged: true,
        acknowledgedVersion: "2026-12-19.1",
        acknowledgementOutdated: false,
        disclosure: {
          version: "2026-12-19.1",
          providerLabel: "OpenAI",
          endpoint: "https://api.openai.com/v1",
          whatIsSent: "发送当前页 Text Block",
          neverSent: "绝不发送整份 PDF",
          trainingRetention: "OpenAI 留存说明",
          deepseekWarning: null,
        },
      },
    });
    const cloudRoute = makeTranslationRoute({
      provider: cloudProvider,
      providerId: "openai",
      providerLabel: "OpenAI",
      model: "gpt-6-luna",
      local: false,
      cloud: true,
      localOllama: {
        providerId: "ollama",
        providerLabel: "Ollama（本地）",
        model: "translategemma:12b",
      },
    });
    const localRoute = makeTranslationRoute();
    const translatePage = vi
      .fn()
      .mockRejectedValueOnce({ kind: "network", message: "云端连接失败" })
      .mockResolvedValue(makeTranslationSummary({ jobId: "job-local" }));
    const translationSwitchToLocalOllama = vi
      .fn()
      .mockResolvedValue(localRoute);
    const backend = baseBackend({
      translationRoute: vi.fn().mockResolvedValue(cloudRoute),
      translatePage,
      translationSwitchToLocalOllama,
    });
    const user = await openReader(backend);
    await loadModel(user);
    const bar = await screen.findByLabelText("翻译状态与 Provider");
    expect(await within(bar).findByText("云端")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "翻译本页" }));
    const alert = (
      await screen.findAllByRole("alert")
    ).find((element) => element.textContent?.includes("云端连接失败"));
    expect(alert).toBeDefined();
    expect(alert).toHaveTextContent("云端连接失败");
    expect(
      within(alert!).getByRole("button", { name: "重试" }),
    ).toBeInTheDocument();
    const switchButton = within(alert!).getByRole("button", {
      name: "切换到本地 Ollama",
    });
    expect(translationSwitchToLocalOllama).not.toHaveBeenCalled();

    await user.click(switchButton);
    await waitFor(() =>
      expect(translationSwitchToLocalOllama).toHaveBeenCalledWith(PAPER_ID),
    );
    await waitFor(() => expect(translatePage).toHaveBeenCalledTimes(2));
    expect(await within(bar).findByText("本地")).toBeInTheDocument();
  });

  it("hides the local Ollama switch when local Ollama is not configured", async () => {
    const cloudProvider = makeProvider({
      id: "openai",
      label: "OpenAI",
      cloud: true,
      local: false,
      saved: true,
      hasKey: true,
      keyHint: "…abcd",
      privacy: {
        requiresDisclosure: true,
        acknowledged: true,
        acknowledgementOutdated: false,
        acknowledgedVersion: "2026-12-19.1",
        disclosure: {
          version: "2026-12-19.1",
          providerLabel: "OpenAI",
          endpoint: "https://api.openai.com/v1",
          whatIsSent: "发送当前页 Text Block",
          neverSent: "绝不发送整份 PDF",
          trainingRetention: "OpenAI 留存说明",
          deepseekWarning: null,
        },
      },
    });
    const cloudRoute = makeTranslationRoute({
      provider: cloudProvider,
      providerId: "openai",
      providerLabel: "OpenAI",
      model: "gpt-6-luna",
      local: false,
      cloud: true,
      localOllama: null,
    });
    const backend = baseBackend({
      translationRoute: vi.fn().mockResolvedValue(cloudRoute),
      translatePage: vi
        .fn()
        .mockRejectedValue({ kind: "network", message: "云端连接失败" }),
    });
    const user = await openReader(backend);
    await loadModel(user);
    await user.click(screen.getByRole("button", { name: "翻译本页" }));
    const alert = (
      await screen.findAllByRole("alert")
    ).find((element) => element.textContent?.includes("云端连接失败"));
    expect(alert).toBeDefined();
    expect(within(alert!).getByRole("button", { name: "重试" })).toBeInTheDocument();
    expect(
      within(alert!).queryByRole("button", { name: "切换到本地 Ollama" }),
    ).toBeNull();
  });

  it("translates a Selection on demand as a transient result without page requests or writeback", async () => {
    harness.selection = {
      pageIndex: 0,
      textStart: 0,
      textEnd: 16,
      quoteExact: "A body paragraph.",
      rects: [[0.1, 0.2, 0.5, 0.3]],
    };
    const translateSelection = vi
      .fn()
      .mockResolvedValue(
        makeSelectionTranslationResult({ translatedText: "选区即时译文" }),
      );
    const translatePage = vi.fn();
    const translationCachedPage = vi.fn().mockResolvedValue({
      routeConfigured: true,
      targetLanguage: "zh-CN",
      blocks: [],
    });
    const backend = baseBackend({
      translateSelection,
      translatePage,
      translationCachedPage,
    });
    const user = await openReader(backend);
    await loadModel(user);
    await user.click(viewModeButton("原文"));
    await screen.findByTestId("pdf-viewer");
    const cachedCallsBefore = translationCachedPage.mock.calls.length;

    await user.click(screen.getByRole("button", { name: "模拟文本选区" }));
    const toolbar = await screen.findByRole("toolbar", { name: "选区工具" });
    await user.click(within(toolbar).getByRole("button", { name: "翻译选区" }));
    await waitFor(() =>
      expect(translateSelection).toHaveBeenCalledWith({
        paperId: PAPER_ID,
        text: "A body paragraph.",
      }),
    );
    expect(await screen.findByText("选区即时译文")).toBeInTheDocument();
    expect(translatePage).not.toHaveBeenCalled();
    expect(translationCachedPage.mock.calls.length).toBe(cachedCallsBefore);

    await user.click(viewModeButton("双语"));
    await screen.findByTestId("reading-flow");
    expect(screen.getByTestId("flow-block-p0-b1-body")).toHaveAttribute(
      "data-status",
      "untranslated",
    );
  });

  it("shows retry and optional local Ollama switch for a failed Selection translation", async () => {
    harness.selection = {
      pageIndex: 0,
      textStart: 0,
      textEnd: 16,
      quoteExact: "A body paragraph.",
      rects: [[0.1, 0.2, 0.5, 0.3]],
    };
    const cloudProvider = makeProvider({
      id: "openai",
      label: "OpenAI",
      cloud: true,
      local: false,
      saved: true,
      hasKey: true,
      keyHint: "…abcd",
      privacy: {
        requiresDisclosure: true,
        acknowledged: true,
        acknowledgementOutdated: false,
        acknowledgedVersion: "2026-12-19.1",
        disclosure: {
          version: "2026-12-19.1",
          providerLabel: "OpenAI",
          endpoint: "https://api.openai.com/v1",
          whatIsSent: "发送选区文本",
          neverSent: "绝不发送整份 PDF",
          trainingRetention: "OpenAI 留存说明",
          deepseekWarning: null,
        },
      },
    });
    const cloudRoute = makeTranslationRoute({
      provider: cloudProvider,
      providerId: "openai",
      providerLabel: "OpenAI",
      model: "gpt-6-luna",
      local: false,
      cloud: true,
      localOllama: {
        providerId: "ollama",
        providerLabel: "Ollama（本地）",
        model: "translategemma:12b",
      },
    });
    const translateSelection = vi
      .fn()
      .mockRejectedValueOnce({ kind: "auth", message: "云端认证失败" })
      .mockResolvedValue(
        makeSelectionTranslationResult({ translatedText: "重试后的选区译文" }),
      );
    const translationSwitchToLocalOllama = vi.fn();
    const backend = baseBackend({
      translationRoute: vi.fn().mockResolvedValue(cloudRoute),
      translateSelection,
      translationSwitchToLocalOllama,
    });
    const user = await openReader(backend);
    await loadModel(user);
    await user.click(viewModeButton("原文"));
    await screen.findByTestId("pdf-viewer");
    await user.click(screen.getByRole("button", { name: "模拟文本选区" }));
    const toolbar = await screen.findByRole("toolbar", { name: "选区工具" });
    await user.click(within(toolbar).getByRole("button", { name: "翻译选区" }));
    const region = await screen.findByRole("region", { name: "选区翻译结果" });
    expect(await within(region).findByText(/云端认证失败/)).toBeInTheDocument();
    expect(
      within(region).getByRole("button", { name: "重试" }),
    ).toBeInTheDocument();
    expect(
      within(region).getByRole("button", { name: "切换到本地 Ollama" }),
    ).toBeInTheDocument();
    expect(translationSwitchToLocalOllama).not.toHaveBeenCalled();

    await user.click(within(region).getByRole("button", { name: "重试" }));
    await waitFor(() => expect(translateSelection).toHaveBeenCalledTimes(2));
    expect(
      await within(region).findByText("重试后的选区译文"),
    ).toBeInTheDocument();
  });

  it("gates first cloud Selection translation behind the disclosure modal", async () => {
    harness.selection = {
      pageIndex: 0,
      textStart: 0,
      textEnd: 16,
      quoteExact: "A body paragraph.",
      rects: [[0.1, 0.2, 0.5, 0.3]],
    };
    const cloudProvider = makeProvider({
      id: "openai",
      label: "OpenAI",
      cloud: true,
      local: false,
      saved: true,
      hasKey: true,
      keyHint: "…abcd",
      privacy: {
        requiresDisclosure: true,
        acknowledged: false,
        acknowledgementOutdated: false,
        acknowledgedVersion: null,
        disclosure: {
          version: "2026-12-19.1",
          providerLabel: "OpenAI",
          endpoint: "https://api.openai.com/v1",
          whatIsSent: "发送选区文本",
          neverSent: "绝不发送整份 PDF",
          trainingRetention: "OpenAI 留存说明",
          deepseekWarning: null,
        },
      },
    });
    const unacknowledgedRoute = makeTranslationRoute({
      provider: cloudProvider,
      providerId: "openai",
      providerLabel: "OpenAI",
      model: "gpt-6-luna",
      local: false,
      cloud: true,
    });
    const acknowledgedRoute = makeTranslationRoute({
      ...unacknowledgedRoute,
      provider: {
        ...cloudProvider,
        privacy: {
          ...cloudProvider.privacy,
          acknowledged: true,
          acknowledgedVersion: "2026-12-19.1",
        },
      },
    });
    const translationRoute = vi
      .fn()
      .mockResolvedValueOnce(unacknowledgedRoute)
      .mockResolvedValue(acknowledgedRoute);
    const settingsAcknowledgeDisclosure = vi
      .fn()
      .mockResolvedValue({ providers: [], taskDefaults: {}, privacyAcknowledgements: [] });
    const translateSelection = vi
      .fn()
      .mockResolvedValue(
        makeSelectionTranslationResult({ translatedText: "披露后的选区译文" }),
      );
    const backend = baseBackend({
      translationRoute,
      settingsAcknowledgeDisclosure,
      translateSelection,
    });
    const user = await openReader(backend);
    await loadModel(user);
    await user.click(viewModeButton("原文"));
    await screen.findByTestId("pdf-viewer");
    await user.click(screen.getByRole("button", { name: "模拟文本选区" }));
    const toolbar = await screen.findByRole("toolbar", { name: "选区工具" });
    await user.click(within(toolbar).getByRole("button", { name: "翻译选区" }));
    const dialog = await screen.findByRole("dialog", {
      name: /云端隐私披露 — OpenAI/,
    });
    expect(translateSelection).not.toHaveBeenCalled();
    await user.click(
      within(dialog).getByRole("button", { name: "我已知悉并继续" }),
    );
    await waitFor(() =>
      expect(settingsAcknowledgeDisclosure).toHaveBeenCalledWith("openai"),
    );
    await waitFor(() =>
      expect(translateSelection).toHaveBeenCalledWith({
        paperId: PAPER_ID,
        text: "A body paragraph.",
      }),
    );
    expect(await screen.findByText("披露后的选区译文")).toBeInTheDocument();
  });
});
