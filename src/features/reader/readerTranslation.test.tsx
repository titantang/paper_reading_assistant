import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "../../App";
import type { Backend } from "../../lib/backend";
import {
  makeBackend as makeFixtureBackend,
  makeGeneralSettings,
  makeProvider,
  makeTranslationRoute,
  makeTranslationSummary,
} from "../../test/backendFixtures";
import type { PaperSummary } from "../library/types";
import { useLibraryStore } from "../library/libraryStore";
import { useNavigationStore } from "../settings/navigationStore";
import { useSettingsStore } from "../settings/settingsStore";
import type { PdfViewerProps } from "./PdfViewer";
import type { DocumentTextModel } from "./text/types";
import type {
  TranslationEvent,
  TranslationRunSummary,
} from "./translation/types";

const harness = vi.hoisted(() => ({
  model: null as unknown,
  scrollTarget: { pageIndex: 0, pageOffset: 0 },
}));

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
              props.onTextModelLoaded?.(harness.model as DocumentTextModel),
          },
          "模拟文本模型",
        ),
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

async function loadModel(user: ReturnType<typeof userEvent.setup>) {
  await user.click(screen.getByRole("button", { name: "模拟文本模型" }));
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

    await user.click(
      within(screen.getByRole("group", { name: "阅读模式" })).getByRole(
        "button",
        { name: "原文" },
      ),
    );
    await user.click(
      within(screen.getByRole("group", { name: "阅读模式" })).getByRole(
        "button",
        { name: "译文" },
      ),
    );
    await user.click(screen.getByRole("button", { name: "模拟滚动进度" }));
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
    await user.click(screen.getByRole("button", { name: "阅读顺序侧栏" }));

    const sidebar = screen.getByLabelText("翻译阅读顺序侧栏");
    expect(
      within(sidebar).getByTestId("sidebar-block-p0-b0-title"),
    ).toHaveAttribute("data-status", "untranslated");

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
    // Hard-skip block is skipped immediately with a readable reason.
    expect(
      within(sidebar).getByTestId("sidebar-block-p0-b2-formula"),
    ).toHaveAttribute("data-status", "skipped");
    expect(
      within(sidebar).getByTestId("sidebar-block-p0-b2-formula"),
    ).toHaveTextContent("已跳过 · 公式不翻译");
    expect(
      within(sidebar).getByTestId("sidebar-block-p0-b0-title"),
    ).toHaveAttribute("data-status", "queued");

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
    expect(
      within(sidebar).getByTestId("sidebar-block-p0-b0-title"),
    ).toHaveTextContent("翻译中");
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
    const titleItem = within(sidebar).getByTestId("sidebar-block-p0-b0-title");
    expect(titleItem).toHaveTextContent("已翻译");
    expect(titleItem).toHaveTextContent("注意力就是你所需要的一切");
    const bodyItem = within(sidebar).getByTestId("sidebar-block-p0-b1-body");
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
      expect(
        within(sidebar).getByTestId("sidebar-block-p0-b1-body"),
      ).toHaveTextContent("重试后的正文译文"),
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
    expect(
      screen.getAllByRole("button", { name: "打开设置" }).length,
    ).toBeGreaterThan(0);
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
    await user.click(screen.getByRole("button", { name: "阅读顺序侧栏" }));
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
});
