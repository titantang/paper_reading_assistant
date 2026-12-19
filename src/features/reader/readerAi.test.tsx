import {
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "../../App";
import type { Backend } from "../../lib/backend";
import {
  makeAiAnchorSnapshot,
  makeAiExcerpt,
  makeAiMessage,
  makeAiRoute,
  makeAiRouteForThread,
  makeAiThread,
  makeAiThreadSummary,
  makeBackend as makeFixtureBackend,
  makeProvider,
  makeSnapshot,
} from "../../test/backendFixtures";
import type { PaperSummary } from "../library/types";
import { useLibraryStore } from "../library/libraryStore";
import { useNavigationStore } from "../settings/navigationStore";
import { useSettingsStore } from "../settings/settingsStore";
import type { PdfViewerProps } from "./PdfViewer";
import type { PageTextSelection } from "./types";
import type { AnnotationSnapshot, Highlight } from "./annotations/types";
import type {
  AiAnchorInput,
  AiAnchorThreads,
  AiAskRequest,
  AiEvent,
  AiPayloadPreview,
  AiRunResult,
  AiThreadDetail,
  AiThreadSummary,
} from "./ai/types";

const PAPER_ID = "0193b1a0-0000-7000-8000-000000000001";
const HIGHLIGHT_ID = "0193b1a0-0000-7000-8000-000000000101";
const THREAD_ID = "0193b1a0-0000-7000-8000-000000000201";
const EARLIER_THREAD_ID = "0193b1a0-0000-7000-8000-000000000202";
const NEW_THREAD_ID = "0193b1a0-0000-7000-8000-000000000203";

const harness = vi.hoisted(() => ({
  selection: null as PageTextSelection | null,
}));

const aiPdfHarness = vi.hoisted(() => ({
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
          callbacks.current.onDocumentLoaded?.(1);
          if (aiPdfHarness.model) {
            callbacks.current.onTextModelLoaded?.(aiPdfHarness.model);
          }
        });
        return () => {
          cancelled = true;
        };
      }, [options.enabled]);
      return {
        status: "ready" as const,
        error: null,
        pageCount: 1,
        pageSizes: [{ width: 612, height: 792 }],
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
            onClick: () => props.onSelectionChange?.(harness.selection),
          },
          "模拟选区",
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

function makeSnapshotWith(highlights: Highlight[] = []): AnnotationSnapshot {
  return {
    paperId: PAPER_ID,
    highlights,
    canUndo: false,
    canRedo: false,
  };
}

function makePreview(
  anchor: AiAnchorInput,
  question: string,
): AiPayloadPreview {
  const snapshot = makeAiAnchorSnapshot(anchor);
  return {
    systemPrompt: "mock system prompt with grounding rules",
    messages: [
      {
        role: "user",
        content: `<source_text>${anchor.quote ?? ""}</source_text>\nQuestion: ${question}`,
      },
    ],
    metadata: {
      anchorKind: snapshot.kind,
      anchorKey: snapshot.anchorKey,
      highlightId: snapshot.highlightId ?? null,
      pageIndex: snapshot.pageIndex ?? null,
      blockId: snapshot.blockId ?? null,
      includedBlockIds: [],
      includedBlockCount: 0,
      quoteChars: anchor.quote?.length ?? 0,
      sourceChars: 0,
      historyMessageCount: 0,
      language: "zh-CN",
      paperTitle: "Attention Is All You Need",
      paperAuthors: ["Vaswani"],
      paperYear: 2017,
      estimatedInputTokens: 12,
      promptVersion: "explanation-v1",
      scope: "anchored",
    },
    estimatedInputTokens: 12,
  };
}

function makeStreamThread(
  anchor: AiAnchorInput,
  options: {
    threadId?: string;
    userId?: string;
    assistantId?: string;
    question?: string;
    assistantContent?: string;
    assistantStatus?: "complete" | "incomplete" | "failed";
    error?: AiThreadDetail["messages"][number]["error"];
  } = {},
): {
  thread: AiThreadDetail;
  userMessage: AiThreadDetail["messages"][number];
  assistantMessage: AiThreadDetail["messages"][number];
} {
  const threadId = options.threadId ?? THREAD_ID;
  const userId = options.userId ?? "0193b1a0-0000-7000-8000-000000000301";
  const assistantId =
    options.assistantId ?? "0193b1a0-0000-7000-8000-000000000302";
  const question = options.question ?? "请解释这段内容。";
  const userMessage = makeAiMessage({
    id: userId,
    threadId,
    sequenceNo: 1,
    role: "user",
    contentMarkdown: question,
  });
  const assistantMessage = makeAiMessage({
    id: assistantId,
    threadId,
    sequenceNo: 2,
    role: "assistant",
    contentMarkdown: options.assistantContent ?? "",
    status: options.assistantStatus ?? "incomplete",
    inReplyToId: userId,
    providerId: "mock",
    modelId: "mock-explain",
    tokenUsage: { inputTokens: 12, outputTokens: 4, estimated: false },
    error: options.error ?? null,
  });
  const thread = makeAiThread({
    id: threadId,
    anchor: makeAiAnchorSnapshot(anchor),
    messages: [userMessage, assistantMessage],
  });
  return { thread, userMessage, assistantMessage };
}

function makeAnchorThreads(
  paperId: string,
  anchor: AiAnchorInput,
  overrides: Partial<AiAnchorThreads> = {},
): AiAnchorThreads {
  return {
    paperId,
    anchor: makeAiAnchorSnapshot(anchor),
    threads: [],
    latest: null,
    ...overrides,
  };
}

function selectionAnchorInput(): AiAnchorInput {
  return {
    kind: "selection",
    pageIndex: 0,
    quote: "ention is all",
    textStart: 3,
    textEnd: 16,
    quotePrefix: "Att",
    quoteSuffix: " you need.",
    rects: [[0.1, 0.7, 0.6, 0.75]],
  };
}

function makeAiModel() {
  return {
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
            id: "p0-b0-0000000000000000",
            pageIndex: 0,
            blockIndex: 0,
            kind: "body",
            confidence: 0.95,
            text: "Before paragraph text.",
            bbox: [0.1, 0.2, 0.9, 0.3],
            column: 0,
            lineCount: 1,
            translatable: true,
            skipReason: null,
          },
          {
            id: "p0-b1-0000000000000001",
            pageIndex: 0,
            blockIndex: 1,
            kind: "body",
            confidence: 0.95,
            text: "Attention is all you need",
            bbox: [0.1, 0.4, 0.9, 0.5],
            column: 0,
            lineCount: 1,
            translatable: true,
            skipReason: null,
          },
        ],
      },
    ],
  };
}

function modeButton(name: string) {
  return within(screen.getByRole("group", { name: "阅读模式" })).getByRole(
    "button",
    { name },
  );
}

describe("Reader AI Thread workflow", () => {
  beforeEach(() => {
    harness.selection = null;
    aiPdfHarness.model = makeAiModel();
    useLibraryStore.getState().reset();
    useNavigationStore.getState().reset();
    useSettingsStore.getState().reset();
  });

  it("never calls AI on open/selection/mode switch; Selection 问 AI streams Markdown and shows context preview", async () => {
    const aiAsk = vi.fn(
      async (request: AiAskRequest, onEvent: (event: AiEvent) => void) => {
        const anchor = request.anchor as AiAnchorInput;
        const preview = makePreview(anchor, request.question);
        const { thread, userMessage, assistantMessage } = makeStreamThread(
          anchor,
          {
            assistantContent: "",
            assistantStatus: "incomplete",
          },
        );
        onEvent({
          type: "started",
          jobId: "0193b1a0-0000-7000-8000-000000000401",
          thread,
          userMessageId: userMessage.id,
          assistantMessageId: assistantMessage.id,
          preview,
        });
        onEvent({
          type: "delta",
          assistantMessageId: assistantMessage.id,
          delta: "**核心**",
        });
        onEvent({
          type: "delta",
          assistantMessageId: assistantMessage.id,
          delta: " 解释",
        });
        const finalAssistant = {
          ...assistantMessage,
          contentMarkdown: "**核心** 解释",
          status: "complete" as const,
        };
        const finalThread = {
          ...thread,
          messages: [userMessage, finalAssistant],
        };
        onEvent({
          type: "finished",
          thread: finalThread,
          assistantMessage: finalAssistant,
          cancelled: false,
          error: null,
        });
        return {
          thread: finalThread,
          assistantMessage: finalAssistant,
          cancelled: false,
          error: null,
          preview,
        };
      },
    );
    const aiAnchorThreads = vi.fn(async (paperId: string, anchor: AiAnchorInput) =>
      makeAnchorThreads(paperId, anchor),
    );
    const aiRegenerate = vi.fn();
    const aiCreateThread = vi.fn();
    const backend = baseBackend({
      aiAsk,
      aiAnchorThreads,
      aiRegenerate,
      aiCreateThread,
      annotationsSnapshot: vi.fn(async () => makeSnapshotWith()),
    });
    const user = await openReader(backend);
    await screen.findByRole("button", { name: "AI 解释" });

    // Opening a paper, switching reading modes, and making a Selection never
    // trigger any AI Provider call.
    await user.click(modeButton("译文"));
    await screen.findByTestId("reading-flow");
    expect(aiAsk).not.toHaveBeenCalled();
    await user.click(modeButton("原文"));
    await screen.findByTestId("pdf-viewer");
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
    expect(aiAsk).not.toHaveBeenCalled();
    expect(aiAnchorThreads).not.toHaveBeenCalled();

    await user.click(within(toolbar).getByRole("button", { name: "问 AI" }));
    await waitFor(() => expect(aiAsk).toHaveBeenCalledTimes(1));
    expect(aiAnchorThreads).toHaveBeenCalledWith(
      PAPER_ID,
      selectionAnchorInput(),
    );
    expect(aiAsk).toHaveBeenCalledWith(
      {
        paperId: PAPER_ID,
        threadId: null,
        anchor: selectionAnchorInput(),
        question: "请解释这段内容。",
        providerId: null,
        model: null,
      },
      expect.any(Function),
    );

    const drawer = await screen.findByRole("complementary", {
      name: "AI 解释",
    });
    await within(drawer).findByText("核心");
    expect(within(drawer).getByText("核心").closest("strong")).not.toBeNull();
    expect(
      within(drawer).getByText("核心").closest(".ai-markdown")?.textContent,
    ).toContain("解释");
    expect(
      within(drawer).getByText("Deterministic Mock · mock-explain"),
    ).toBeInTheDocument();
    expect(within(drawer).getByText("本地")).toBeInTheDocument();
    expect(within(drawer).getByText("发送的内容")).toBeInTheDocument();
    // Collapsible payload preview contains the actual prompt/source payload.
    expect(
      within(drawer).getByText(/mock system prompt with grounding rules/),
    ).toBeInTheDocument();
    expect(
      within(drawer).getByText(/Question: 请解释这段内容。/),
    ).toBeInTheDocument();
    // Selection toolbar is cleared after opening the AI drawer.
    expect(
      screen.queryByRole("toolbar", { name: "选区工具" }),
    ).not.toBeInTheDocument();
  });

  it("Highlight 问 AI opens the most recent thread with earlier-thread selector and 新问题 creates a new thread on the same anchor", async () => {
    const highlight = makeHighlight();
    const highlightAnchor: AiAnchorInput = {
      kind: "highlight",
      highlightId: HIGHLIGHT_ID,
      pageIndex: 0,
    };
    const latestThread = makeAiThread({
      id: THREAD_ID,
      anchor: makeAiAnchorSnapshot(highlightAnchor),
      messages: [
        makeAiMessage({
          id: "0193b1a0-0000-7000-8000-000000000311",
          threadId: THREAD_ID,
          sequenceNo: 1,
          role: "user",
          contentMarkdown: "高亮的问题",
        }),
        makeAiMessage({
          id: "0193b1a0-0000-7000-8000-000000000312",
          threadId: THREAD_ID,
          sequenceNo: 2,
          role: "assistant",
          contentMarkdown: "最近线程的回答",
          status: "complete",
          inReplyToId: "0193b1a0-0000-7000-8000-000000000311",
        }),
      ],
    });
    const earlierThread = makeAiThread({
      id: EARLIER_THREAD_ID,
      anchor: makeAiAnchorSnapshot(highlightAnchor),
      messages: [
        makeAiMessage({
          id: "0193b1a0-0000-7000-8000-000000000321",
          threadId: EARLIER_THREAD_ID,
          sequenceNo: 1,
          role: "user",
          contentMarkdown: "更早的问题",
        }),
        makeAiMessage({
          id: "0193b1a0-0000-7000-8000-000000000322",
          threadId: EARLIER_THREAD_ID,
          sequenceNo: 2,
          role: "assistant",
          contentMarkdown: "更早线程的回答",
          status: "complete",
          inReplyToId: "0193b1a0-0000-7000-8000-000000000321",
        }),
      ],
    });
    const summaries: AiThreadSummary[] = [
      makeAiThreadSummary({
        id: THREAD_ID,
        lastQuestionPreview: "高亮的问题",
        updatedAt: "2026-12-19T00:10:00.000Z",
      }),
      makeAiThreadSummary({
        id: EARLIER_THREAD_ID,
        lastQuestionPreview: "更早的问题",
        updatedAt: "2026-12-19T00:05:00.000Z",
      }),
    ];
    const newThread = makeAiThread({
      id: NEW_THREAD_ID,
      anchor: makeAiAnchorSnapshot(highlightAnchor),
      messages: [],
    });
    const aiAnchorThreads = vi.fn(async (paperId: string, anchor: AiAnchorInput) =>
      makeAnchorThreads(paperId, anchor, {
        threads: summaries,
        latest: latestThread,
      }),
    );
    const aiThreadDetail = vi.fn(async (threadId: string) =>
      threadId === EARLIER_THREAD_ID ? earlierThread : latestThread,
    );
    const aiCreateThread = vi.fn(async () => newThread);
    const aiAsk = vi.fn();
    const backend = baseBackend({
      annotationsSnapshot: vi.fn(async () => makeSnapshotWith([highlight])),
      aiAnchorThreads,
      aiThreadDetail,
      aiCreateThread,
      aiAsk,
    });
    const user = await openReader(backend);
    await user.click(
      await screen.findByRole("button", { name: `高亮-${HIGHLIGHT_ID}` }),
    );
    const popover = await screen.findByRole("dialog", { name: "高亮" });
    await user.click(within(popover).getByRole("button", { name: "问 AI" }));
    const drawer = await screen.findByRole("complementary", {
      name: "AI 解释",
    });
    await within(drawer).findByText("最近线程的回答");
    expect(aiAsk).not.toHaveBeenCalled();
    expect(aiAnchorThreads).toHaveBeenCalledWith(PAPER_ID, highlightAnchor);

    const selector = within(drawer).getByRole("combobox", {
      name: "选择 AI 线程",
    });
    expect(selector).toHaveValue(THREAD_ID);
    expect(within(selector).getAllByRole("option")).toHaveLength(2);
    await user.selectOptions(selector, EARLIER_THREAD_ID);
    await waitFor(() =>
      expect(aiThreadDetail).toHaveBeenCalledWith(EARLIER_THREAD_ID),
    );
    await within(drawer).findByText("更早线程的回答");

    await user.click(within(drawer).getByRole("button", { name: "新问题" }));
    await waitFor(() => expect(aiCreateThread).toHaveBeenCalledTimes(1));
    expect(aiCreateThread).toHaveBeenCalledWith({
      paperId: PAPER_ID,
      anchor: highlightAnchor,
      providerId: null,
      model: null,
    });
    expect(aiAsk).not.toHaveBeenCalled();
    await waitFor(() =>
      expect(within(drawer).queryByText("更早线程的回答")).toBeNull(),
    );

    const input = within(drawer).getByRole("textbox", { name: "AI 追问" });
    await user.type(input, "继续追问");
    await user.click(within(drawer).getByRole("button", { name: "发送" }));
    await waitFor(() => expect(aiAsk).toHaveBeenCalledTimes(1));
    expect(aiAsk).toHaveBeenCalledWith(
      expect.objectContaining({
        paperId: PAPER_ID,
        threadId: NEW_THREAD_ID,
        anchor: null,
        question: "继续追问",
      }),
      expect.any(Function),
    );
  });

  it("Text Block 问 AI anchors to the block, supports stop -> incomplete, and regenerate marks old answer superseded", async () => {
    const blockAnchor: AiAnchorInput = {
      kind: "text_block",
      blockId: "p0-b1-0000000000000001",
      pageIndex: 0,
      quote: "Attention is all you need",
    };
    const resolveBox: { current: ((value: AiRunResult) => void) | null } = {
      current: null,
    };
    const aiAsk = vi.fn(
      (request: AiAskRequest, onEvent: (event: AiEvent) => void) => {
        const anchor = request.anchor as AiAnchorInput;
        const preview = makePreview(anchor, request.question);
        const { thread, userMessage, assistantMessage } = makeStreamThread(
          anchor,
          {
            assistantContent: "",
            assistantStatus: "incomplete",
          },
        );
        onEvent({
          type: "started",
          jobId: "0193b1a0-0000-7000-8000-000000000402",
          thread,
          userMessageId: userMessage.id,
          assistantMessageId: assistantMessage.id,
          preview,
        });
        onEvent({
          type: "delta",
          assistantMessageId: assistantMessage.id,
          delta: "部分回答",
        });
        return new Promise<AiRunResult>((resolve) => {
          resolveBox.current = resolve;
        });
      },
    );
    const aiCancel = vi.fn(async () => true);
    const aiAnchorThreads = vi.fn(async (paperId: string, anchor: AiAnchorInput) =>
      makeAnchorThreads(paperId, anchor),
    );
    const aiRegenerate = vi.fn(
      async (
        request: { paperId: string; assistantMessageId: string },
        onEvent: (event: AiEvent) => void,
      ) => {
        const oldThread = makeAiThread({
          id: THREAD_ID,
          anchor: makeAiAnchorSnapshot(blockAnchor),
          messages: [
            makeAiMessage({
              id: "0193b1a0-0000-7000-8000-000000000301",
              threadId: THREAD_ID,
              sequenceNo: 1,
              role: "user",
              contentMarkdown: "请解释这段内容。",
            }),
            makeAiMessage({
              id: request.assistantMessageId,
              threadId: THREAD_ID,
              sequenceNo: 2,
              role: "assistant",
              contentMarkdown: "部分回答",
              status: "superseded",
              inReplyToId: "0193b1a0-0000-7000-8000-000000000301",
            }),
            makeAiMessage({
              id: "0193b1a0-0000-7000-8000-000000000305",
              threadId: THREAD_ID,
              sequenceNo: 3,
              role: "assistant",
              contentMarkdown: "",
              status: "incomplete",
              inReplyToId: "0193b1a0-0000-7000-8000-000000000301",
            }),
          ],
        });
        const preview = makePreview(blockAnchor, "请解释这段内容。");
        onEvent({
          type: "started",
          jobId: "0193b1a0-0000-7000-8000-000000000403",
          thread: oldThread,
          userMessageId: oldThread.messages[0].id,
          assistantMessageId: "0193b1a0-0000-7000-8000-000000000305",
          preview,
        });
        onEvent({
          type: "delta",
          assistantMessageId: "0193b1a0-0000-7000-8000-000000000305",
          delta: "完整回答",
        });
        const finalMessage = {
          ...oldThread.messages[2],
          contentMarkdown: "完整回答",
          status: "complete" as const,
          tokenUsage: { inputTokens: 12, outputTokens: 5, estimated: false },
        };
        const finalThread = {
          ...oldThread,
          messages: [oldThread.messages[0], oldThread.messages[1], finalMessage],
        };
        onEvent({
          type: "finished",
          thread: finalThread,
          assistantMessage: finalMessage,
          cancelled: false,
          error: null,
        });
        return {
          thread: finalThread,
          assistantMessage: finalMessage,
          cancelled: false,
          error: null,
          preview,
        };
      },
    );
    const backend = baseBackend({
      annotationsSnapshot: vi.fn(async () => makeSnapshotWith()),
      aiAnchorThreads,
      aiAsk,
      aiCancel,
      aiRegenerate,
    });
    const user = await openReader(backend);
    await user.click(modeButton("双语"));
    await screen.findByTestId("reading-flow");
    const blockItem = await screen.findByTestId(
      "flow-block-p0-b1-0000000000000001",
    );
    await user.click(within(blockItem).getByRole("button", { name: "问 AI" }));
    await waitFor(() => expect(aiAsk).toHaveBeenCalledTimes(1));
    expect(aiAnchorThreads).toHaveBeenCalledWith(PAPER_ID, blockAnchor);
    expect(aiAsk).toHaveBeenCalledWith(
      {
        paperId: PAPER_ID,
        threadId: null,
        anchor: blockAnchor,
        question: "请解释这段内容。",
        providerId: null,
        model: null,
      },
      expect.any(Function),
    );
    const drawer = await screen.findByRole("complementary", {
      name: "AI 解释",
    });
    await within(drawer).findByText("部分回答");
    expect(within(drawer).getByText("正在生成回答…")).toBeInTheDocument();
    await user.click(within(drawer).getByRole("button", { name: "停止" }));
    expect(aiCancel).toHaveBeenCalledWith(
      "0193b1a0-0000-7000-8000-000000000402",
    );
    // Resolve the original stream as stopped/incomplete.
    const stoppedThread = makeStreamThread(blockAnchor, {
      assistantContent: "部分回答",
      assistantStatus: "incomplete",
      error: { kind: "cancelled", message: "已取消" },
    }).thread;
    resolveBox.current?.({
      thread: stoppedThread,
      assistantMessage: stoppedThread.messages[1],
      cancelled: true,
      error: { kind: "cancelled", message: "已取消" },
      preview: makePreview(blockAnchor, "请解释这段内容。"),
    });
    await within(drawer).findByText(/已停止，回答不完整/);
    expect(within(drawer).getByText("不完整")).toBeInTheDocument();
    expect(
      within(drawer).getByRole("button", { name: "重新生成" }),
    ).toBeInTheDocument();
    expect(within(drawer).getByRole("button", { name: "重试" })).toBeInTheDocument();

    await user.click(within(drawer).getByRole("button", { name: "重新生成" }));
    await waitFor(() => expect(aiRegenerate).toHaveBeenCalledTimes(1));
    expect(aiRegenerate).toHaveBeenCalledWith(
      {
        paperId: PAPER_ID,
        assistantMessageId: "0193b1a0-0000-7000-8000-000000000302",
      },
      expect.any(Function),
    );
    await within(drawer).findByText("完整回答");
    expect(within(drawer).getByText("已被取代")).toBeInTheDocument();
    expect(within(drawer).getByText("部分回答")).toBeInTheDocument();
  });

  it("requires cloud privacy disclosure before the first AI request and then sends", async () => {
    const provider = makeProvider({
      id: "openai",
      preset: "openai",
      kind: "openai_compatible",
      label: "OpenAI",
      baseUrl: "https://api.openai.com/v1",
      saved: true,
      hasKey: true,
      keyHint: "…1234",
      models: ["gpt-strong"],
    });
    let acknowledged = false;
    const route = () => {
      const currentProvider = {
        ...provider,
        privacy: {
          ...provider.privacy,
          acknowledged,
          acknowledgedVersion: acknowledged ? "2026-12-19.1" : null,
        },
      };
      return makeAiRoute({
        provider: currentProvider,
        providerId: "openai",
        providerLabel: "OpenAI",
        model: "gpt-strong",
        local: false,
        cloud: true,
      });
    };
    const aiAsk = vi.fn(
      async (request: AiAskRequest, onEvent: (event: AiEvent) => void) => {
        const anchor = request.anchor as AiAnchorInput;
        const preview = makePreview(anchor, request.question);
        const { thread, userMessage, assistantMessage } = makeStreamThread(
          anchor,
          { assistantContent: "", assistantStatus: "incomplete" },
        );
        thread.providerId = "openai";
        thread.modelId = "gpt-strong";
        thread.route = makeAiRouteForThread(
          route().provider as NonNullable<ReturnType<typeof route>["provider"]>,
          "gpt-strong",
        );
        onEvent({
          type: "started",
          jobId: "0193b1a0-0000-7000-8000-000000000405",
          thread,
          userMessageId: userMessage.id,
          assistantMessageId: assistantMessage.id,
          preview,
        });
        const finalMessage = {
          ...assistantMessage,
          contentMarkdown: "云端回答",
          status: "complete" as const,
        };
        const finalThread = {
          ...thread,
          messages: [userMessage, finalMessage],
        };
        onEvent({
          type: "finished",
          thread: finalThread,
          assistantMessage: finalMessage,
          cancelled: false,
          error: null,
        });
        return {
          thread: finalThread,
          assistantMessage: finalMessage,
          cancelled: false,
          error: null,
          preview,
        };
      },
    );
    const settingsAcknowledgeDisclosure = vi.fn(async () => {
      acknowledged = true;
      return makeSnapshot();
    });
    const backend = baseBackend({
      aiRouteInfo: vi.fn(async () => route()),
      aiAnchorThreads: vi.fn(async (paperId: string, anchor: AiAnchorInput) =>
        makeAnchorThreads(paperId, anchor),
      ),
      aiAsk,
      settingsAcknowledgeDisclosure,
      annotationsSnapshot: vi.fn(async () => makeSnapshotWith()),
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
      within(await screen.findByRole("toolbar", { name: "选区工具" })).getByRole(
        "button",
        { name: "问 AI" },
      ),
    );
    const modal = await screen.findByRole("dialog", {
      name: /云端隐私披露 — OpenAI/,
    });
    expect(aiAsk).not.toHaveBeenCalled();
    await user.click(
      within(modal).getByRole("button", { name: "我已知悉并继续" }),
    );
    await waitFor(() =>
      expect(settingsAcknowledgeDisclosure).toHaveBeenCalledWith("openai"),
    );
    await waitFor(() => expect(aiAsk).toHaveBeenCalledTimes(1));
    const drawer = await screen.findByRole("complementary", {
      name: "AI 解释",
    });
    await within(drawer).findByText("云端回答");
    expect(within(drawer).getByText("云端")).toBeInTheDocument();
  });

  it("shows classified errors with Retry-After and missing-model settings prompt", async () => {
    const highlight = makeHighlight();
    const failedThread = makeAiThread({
      id: THREAD_ID,
      anchor: makeAiAnchorSnapshot({
        kind: "highlight",
        highlightId: HIGHLIGHT_ID,
        pageIndex: 0,
      }),
      messages: [
        makeAiMessage({
          id: "0193b1a0-0000-7000-8000-000000000331",
          threadId: THREAD_ID,
          sequenceNo: 1,
          role: "user",
          contentMarkdown: "请解释",
        }),
        makeAiMessage({
          id: "0193b1a0-0000-7000-8000-000000000332",
          threadId: THREAD_ID,
          sequenceNo: 2,
          role: "assistant",
          contentMarkdown: "",
          status: "failed",
          inReplyToId: "0193b1a0-0000-7000-8000-000000000331",
          error: {
            kind: "rate_limited",
            message: "请求过于频繁，已被限流",
            retryable: true,
            retryAfterSec: 17,
            provider: "openai",
            action: "wait and retry",
          },
        }),
      ],
    });
    const backend = baseBackend({
      aiAnchorThreads: vi.fn(async (paperId: string, anchor: AiAnchorInput) =>
        makeAnchorThreads(paperId, anchor, {
          threads: [makeAiThreadSummary({ id: THREAD_ID })],
          latest: failedThread,
        }),
      ),
      annotationsSnapshot: vi.fn(async () => makeSnapshotWith([highlight])),
    });
    const user = await openReader(backend);
    await user.click(
      await screen.findByRole("button", { name: `高亮-${HIGHLIGHT_ID}` }),
    );
    const popover = await screen.findByRole("dialog", { name: "高亮" });
    await user.click(within(popover).getByRole("button", { name: "问 AI" }));
    const drawer = await screen.findByRole("complementary", {
      name: "AI 解释",
    });
    await within(drawer).findByText("请求过于频繁，已被限流");
    expect(within(drawer).getByText("请等待 17 秒后重试")).toBeInTheDocument();
    expect(within(drawer).getByText(/rate_limited/)).toBeInTheDocument();
    expect(within(drawer).getByRole("button", { name: "重试" })).toBeInTheDocument();
  });

  it("shows clear offline status and keeps the failed turn for manual retry without a background queue", async () => {
    const highlight = makeHighlight();
    const assistantId = "0193b1a0-0000-7000-8000-000000000332";
    const offlineError = {
      kind: "offline",
      message: "Provider openai 当前离线或网络不可达（请检查网络连接后手动重试）",
      retryable: true,
      provider: "openai",
      action: "retry",
    };
    const failedThread = makeAiThread({
      id: THREAD_ID,
      anchor: makeAiAnchorSnapshot({
        kind: "highlight",
        highlightId: HIGHLIGHT_ID,
        pageIndex: 0,
      }),
      messages: [
        makeAiMessage({
          id: "0193b1a0-0000-7000-8000-000000000331",
          threadId: THREAD_ID,
          sequenceNo: 1,
          role: "user",
          contentMarkdown: "请解释",
        }),
        makeAiMessage({
          id: assistantId,
          threadId: THREAD_ID,
          sequenceNo: 2,
          role: "assistant",
          contentMarkdown: "",
          status: "failed",
          inReplyToId: "0193b1a0-0000-7000-8000-000000000331",
          error: offlineError,
        }),
      ],
    });
    const aiRegenerate = vi.fn(async () => ({
      thread: failedThread,
      assistantMessage: failedThread.messages[1],
      cancelled: false,
      error: offlineError,
      preview: makePreview(
        { kind: "highlight", highlightId: HIGHLIGHT_ID, pageIndex: 0 },
        "请解释",
      ),
    }));
    const aiAsk = vi.fn();
    const backend = baseBackend({
      aiAnchorThreads: vi.fn(async (paperId: string, anchor: AiAnchorInput) =>
        makeAnchorThreads(paperId, anchor, {
          threads: [makeAiThreadSummary({ id: THREAD_ID })],
          latest: failedThread,
        }),
      ),
      aiRegenerate,
      aiAsk,
      annotationsSnapshot: vi.fn(async () => makeSnapshotWith([highlight])),
    });
    const user = await openReader(backend);
    await user.click(
      await screen.findByRole("button", { name: `高亮-${HIGHLIGHT_ID}` }),
    );
    const popover = await screen.findByRole("dialog", { name: "高亮" });
    await user.click(within(popover).getByRole("button", { name: "问 AI" }));
    const drawer = await screen.findByRole("complementary", {
      name: "AI 解释",
    });
    const offlineLabels = await within(drawer).findAllByText(/当前离线/);
    expect(offlineLabels.length).toBeGreaterThanOrEqual(1);
    expect(within(drawer).getByText("请解释")).toBeInTheDocument();
    const failedMessage = within(drawer).getByTestId(
      `ai-message-${assistantId}`,
    );
    expect(failedMessage).toHaveAttribute("data-status", "failed");
    expect(within(failedMessage).getByText("未收到回答。")).toBeInTheDocument();
    expect(within(failedMessage).getByText(/offline/)).toBeInTheDocument();
    expect(
      within(failedMessage).getByText(/失败轮已保留/),
    ).toBeInTheDocument();
    // No automatic background retry/queue; the failed turn waits for a manual click.
    expect(aiAsk).not.toHaveBeenCalled();
    expect(aiRegenerate).not.toHaveBeenCalled();
    await user.click(within(failedMessage).getByRole("button", { name: "重试" }));
    await waitFor(() =>
      expect(aiRegenerate).toHaveBeenCalledWith(
        { paperId: PAPER_ID, assistantMessageId: assistantId },
        expect.any(Function),
      ),
    );
  });

  it("prompts to open settings when no explanation model is configured", async () => {
    const aiRouteInfo = vi.fn(async () =>
      makeAiRoute({
        configured: false,
        provider: null,
        providerId: null,
        providerLabel: null,
        model: null,
        local: false,
        cloud: false,
        message: "尚未配置 AI 解释默认；请在设置中选择 Provider 与模型",
        action: "open_settings:providers",
      }),
    );
    const backend = baseBackend({
      aiRouteInfo,
      aiAnchorThreads: vi.fn(async (paperId: string, anchor: AiAnchorInput) =>
        makeAnchorThreads(paperId, anchor),
      ),
      annotationsSnapshot: vi.fn(async () => makeSnapshotWith()),
    });
    const user = await openReader(backend);
    await user.click(screen.getByRole("button", { name: "AI 解释" }));
    const drawer = await screen.findByRole("complementary", {
      name: "AI 解释",
    });
    expect(
      within(drawer).getByText(
        "尚未配置 AI 解释默认；请在设置中选择 Provider 与模型",
      ),
    ).toBeInTheDocument();
    useNavigationStore.getState().setSettingsSection("general");
    const openSettings = within(drawer).getByRole("button", {
      name: "打开设置",
    });
    await user.click(openSettings);
    expect(
      await screen.findByRole("heading", { name: "设置" }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "供应商与模型" }),
    ).toHaveAttribute("aria-current", "page");
  });

  it("switches the current thread model for the next turn without calling a Provider", async () => {
    const anchor = selectionAnchorInput();
    const provider = makeLocalTranslationProviderForTest();
    const initialState = makeAiThread({
      id: THREAD_ID,
      anchor: makeAiAnchorSnapshot(anchor),
      route: makeAiRouteForThread(provider, "mock-explain"),
      messages: [
        makeAiMessage({
          id: "0193b1a0-0000-7000-8000-000000000341",
          threadId: THREAD_ID,
          sequenceNo: 1,
          role: "user",
          contentMarkdown: "已有问题",
        }),
        makeAiMessage({
          id: "0193b1a0-0000-7000-8000-000000000342",
          threadId: THREAD_ID,
          sequenceNo: 2,
          role: "assistant",
          contentMarkdown: "已有回答",
          status: "complete",
          inReplyToId: "0193b1a0-0000-7000-8000-000000000341",
        }),
      ],
    });
    const openaiProvider = makeProvider({
      id: "openai",
      preset: "openai",
      kind: "openai_compatible",
      label: "OpenAI",
      baseUrl: "https://api.openai.com/v1",
      saved: true,
      hasKey: true,
      keyHint: "…1234",
      models: ["gpt-strong"],
    });
    openaiProvider.privacy = {
      ...openaiProvider.privacy,
      acknowledged: true,
      acknowledgedVersion: "2026-12-19.1",
    };
    const updatedThread = {
      ...initialState,
      providerId: "openai",
      modelId: "gpt-strong",
      route: makeAiRouteForThread(openaiProvider, "gpt-strong"),
    };
    const aiSetThreadModel = vi.fn(async () => updatedThread);
    const aiAsk = vi.fn();
    const snapshot = makeSnapshot({
      providers: [
        provider,
        openaiProvider,
      ],
      taskDefaults: {
        translation: null,
        explanation: { providerId: provider.id, model: "mock-explain" },
      },
    });
    const backend = baseBackend({
      aiAnchorThreads: vi.fn(async (paperId: string, anchorInput: AiAnchorInput) =>
        makeAnchorThreads(paperId, anchorInput, {
          threads: [makeAiThreadSummary({ id: THREAD_ID })],
          latest: initialState,
        }),
      ),
      providersSnapshot: vi.fn(async () => snapshot),
      aiSetThreadModel,
      aiAsk,
      annotationsSnapshot: vi.fn(async () => makeSnapshotWith()),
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
      within(await screen.findByRole("toolbar", { name: "选区工具" })).getByRole(
        "button",
        { name: "问 AI" },
      ),
    );
    const drawer = await screen.findByRole("complementary", {
      name: "AI 解释",
    });
    await within(drawer).findByText("已有回答");
    const chip = within(drawer).getByRole("button", {
      name: /切换模型：Deterministic Mock · mock-explain/,
    });
    await user.click(chip);
    const providerSelect = within(drawer).getByRole("combobox", {
      name: "选择 Provider",
    });
    await user.selectOptions(providerSelect, "openai");
    const modelInput = within(drawer).getByLabelText("模型名");
    await user.clear(modelInput);
    await user.type(modelInput, "gpt-strong");
    await user.click(within(drawer).getByRole("button", { name: "应用模型" }));
    await waitFor(() => expect(aiSetThreadModel).toHaveBeenCalledTimes(1));
    expect(aiSetThreadModel).toHaveBeenCalledWith({
      threadId: THREAD_ID,
      providerId: "openai",
      model: "gpt-strong",
    });
    expect(aiAsk).not.toHaveBeenCalled();
    await within(drawer).findByText("OpenAI · gpt-strong");
    expect(within(drawer).getByText("云端")).toBeInTheDocument();
  });

  it("offers suggestion prompts, previews and sends explicit extra context with token warning", async () => {
    const pageAnchor: AiAnchorInput = { kind: "page", pageIndex: 0 };
    const aiPreviewContext = vi.fn(
      async (request: {
        question?: string;
        contextOptions?: {
          includeAdjacentBlocks?: boolean;
          includeCurrentPage?: boolean;
          includeFullPaper?: boolean;
        } | null;
      }): Promise<AiPayloadPreview> => {
        const options = request.contextOptions ?? {};
        const full = Boolean(options.includeFullPaper);
        const snapshot = makeAiAnchorSnapshot(pageAnchor);
        return {
          systemPrompt: "mock system prompt",
          messages: [
            {
              role: "user",
              content: full
                ? "送出的内容：整篇全文 SECOND_PAGE"
                : "送出的内容：当前页 CURRENT_PAGE",
            },
          ],
          metadata: {
            anchorKind: snapshot.kind,
            anchorKey: snapshot.anchorKey,
            highlightId: null,
            pageIndex: 0,
            blockId: null,
            includedBlockIds: full ? ["p0-b0", "p1-b0"] : ["p0-b0"],
            includedBlockCount: full ? 2 : 1,
            quoteChars: 0,
            sourceChars: full ? 12000 : 320,
            historyMessageCount: 0,
            language: "zh-CN",
            paperTitle: "Attention Is All You Need",
            paperAuthors: ["Vaswani"],
            paperYear: 2017,
            estimatedInputTokens: full ? 3000 : 120,
            promptVersion: "explanation-v1",
            scope: full ? "whole_paper" : "current_page",
            contextOptions: options,
          },
          estimatedInputTokens: full ? 3000 : 120,
        };
      },
    );
    const aiAsk = vi.fn(
      async (request: AiAskRequest, onEvent: (event: AiEvent) => void) => {
        const anchor = request.anchor as AiAnchorInput;
        const preview = await aiPreviewContext({
          question: request.question,
          contextOptions: request.contextOptions,
        });
        const { thread, userMessage, assistantMessage } = makeStreamThread(
          anchor,
          {
            question: request.question,
            assistantContent: "回答",
            assistantStatus: "complete",
          },
        );
        onEvent({
          type: "started",
          jobId: "0193b1a0-0000-7000-8000-000000000411",
          thread,
          userMessageId: userMessage.id,
          assistantMessageId: assistantMessage.id,
          preview,
        });
        const finalThread = {
          ...thread,
          messages: [userMessage, assistantMessage],
        };
        onEvent({
          type: "finished",
          thread: finalThread,
          assistantMessage,
          cancelled: false,
          error: null,
        });
        return {
          thread: finalThread,
          assistantMessage,
          cancelled: false,
          error: null,
          preview,
        };
      },
    );
    const backend = baseBackend({
      aiAnchorThreads: vi.fn(async (paperId: string, anchor: AiAnchorInput) =>
        makeAnchorThreads(paperId, anchor),
      ),
      aiPreviewContext,
      aiAsk,
      annotationsSnapshot: vi.fn(async () => makeSnapshotWith()),
    });
    const user = await openReader(backend);
    await user.click(screen.getByRole("button", { name: "AI 解释" }));
    const drawer = await screen.findByRole("complementary", {
      name: "AI 解释",
    });
    expect(
      within(drawer).getByRole("button", { name: "用三句话解释方法" }),
    ).toBeInTheDocument();
    expect(
      within(drawer).getByRole("button", { name: "论文局限性" }),
    ).toBeInTheDocument();

    // Suggestion click is an explicit ask on the current-page anchor.
    await user.click(
      within(drawer).getByRole("button", { name: "用三句话解释方法" }),
    );
    await waitFor(() => expect(aiAsk).toHaveBeenCalledTimes(1));
    expect(aiAsk).toHaveBeenCalledWith(
      {
        paperId: PAPER_ID,
        threadId: null,
        anchor: pageAnchor,
        question: "用三句话解释这篇论文的方法",
        providerId: null,
        model: null,
      },
      expect.any(Function),
    );

    await within(drawer).findByText("回答");
    const input = within(drawer).getByRole("textbox", { name: "AI 追问" });
    await user.type(input, "这一页讲了什么？");
    await waitFor(() =>
      expect(within(drawer).getByText(/送出的内容：当前页 CURRENT_PAGE/)).toBeInTheDocument(),
    );
    // Pre-send preview reflects the current payload, not the whole paper.
    expect(
      within(drawer).queryByText(/整篇文本约/),
    ).not.toBeInTheDocument();
    const fullPaper = within(drawer).getByRole("checkbox", {
      name: /整篇文本/,
    });
    await user.click(fullPaper);
    await waitFor(() =>
      expect(aiPreviewContext).toHaveBeenLastCalledWith(
        expect.objectContaining({
          contextOptions: expect.objectContaining({
            includeFullPaper: true,
          }),
        }),
      ),
    );
    await waitFor(() =>
      expect(
        within(drawer).getByText(/整篇文本约 12000 字符/),
      ).toBeInTheDocument(),
    );
    expect(
      within(drawer).getAllByText(/约 3000 tokens/).length,
    ).toBeGreaterThan(0);
    await waitFor(() =>
      expect(
        within(drawer).getByText(/送出的内容：整篇全文 SECOND_PAGE/),
      ).toBeInTheDocument(),
    );
    await user.click(within(drawer).getByRole("button", { name: "发送" }));
    await waitFor(() => expect(aiAsk).toHaveBeenCalledTimes(2));
    expect(aiAsk).toHaveBeenLastCalledWith(
      expect.objectContaining({
        paperId: PAPER_ID,
        question: "这一页讲了什么？",
        contextOptions: {
          includeAdjacentBlocks: false,
          includeCurrentPage: false,
          includeFullPaper: true,
        },
      }),
      expect.any(Function),
    );
  });

  it("only complete answers can be saved to Obsidian, and saved excerpts can be edited/deleted independently", async () => {
    const anchor: AiAnchorInput = {
      kind: "selection",
      pageIndex: 0,
      quote: "ention is all",
      textStart: 3,
      textEnd: 16,
    };
    const thread = makeAiThread({
      id: THREAD_ID,
      anchor: makeAiAnchorSnapshot(anchor),
      messages: [
        makeAiMessage({
          id: "0193b1a0-0000-7000-8000-000000000301",
          threadId: THREAD_ID,
          sequenceNo: 1,
          role: "user",
          contentMarkdown: "请解释这段内容。",
        }),
        makeAiMessage({
          id: "0193b1a0-0000-7000-8000-000000000303",
          threadId: THREAD_ID,
          sequenceNo: 2,
          role: "assistant",
          contentMarkdown: "不完整回答",
          status: "incomplete",
          inReplyToId: "0193b1a0-0000-7000-8000-000000000301",
        }),
        makeAiMessage({
          id: "0193b1a0-0000-7000-8000-000000000302",
          threadId: THREAD_ID,
          sequenceNo: 3,
          role: "assistant",
          contentMarkdown: "完整回答",
          status: "complete",
          inReplyToId: "0193b1a0-0000-7000-8000-000000000301",
          providerId: "mock",
          modelId: "mock-explain",
        }),
      ],
    });
    let excerpts = [] as ReturnType<typeof makeAiExcerpt>[];
    const aiExcerptSave = vi.fn(async (request: { assistantMessageId: string; pageIndex?: number | null }) => {
      const excerpt = makeAiExcerpt({
        id: "0193b1a0-0000-7000-8000-000000000501",
        sourceMessageId: request.assistantMessageId,
        sourceThreadId: THREAD_ID,
        sourceQuestionMessageId: "0193b1a0-0000-7000-8000-000000000301",
        answerMarkdown: "已保存的 AI 回答",
        pageIndex: request.pageIndex ?? 0,
      });
      excerpts = [excerpt];
      return { excerpt, created: true };
    });
    const aiExcerptEdit = vi.fn(async (request: { excerptId: string; answerMarkdown?: string | null }) => {
      const updated = {
        ...excerpts[0],
        answerMarkdown: request.answerMarkdown ?? excerpts[0].answerMarkdown,
      };
      excerpts = [updated];
      return updated;
    });
    const aiExcerptDelete = vi.fn(async () => {
      excerpts = [];
      return true;
    });
    const createHighlight = vi.fn();
    const backend = baseBackend({
      aiAnchorThreads: vi.fn(async (paperId: string, anchorInput: AiAnchorInput) =>
        makeAnchorThreads(paperId, anchorInput, {
          threads: [makeAiThreadSummary({ id: THREAD_ID })],
          latest: thread,
        }),
      ),
      aiExcerptsList: vi.fn(async () => excerpts),
      aiExcerptSave,
      aiExcerptEdit,
      aiExcerptDelete,
      createHighlight,
      annotationsSnapshot: vi.fn(async () => makeSnapshotWith()),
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
      within(await screen.findByRole("toolbar", { name: "选区工具" })).getByRole(
        "button",
        { name: "问 AI" },
      ),
    );
    const drawer = await screen.findByRole("complementary", {
      name: "AI 解释",
    });
    await within(drawer).findByText("完整回答");
    const incompleteMessage = within(drawer).getByTestId(
      "ai-message-0193b1a0-0000-7000-8000-000000000303",
    );
    const completeMessage = within(drawer).getByTestId(
      "ai-message-0193b1a0-0000-7000-8000-000000000302",
    );
    expect(
      within(incompleteMessage).queryByRole("button", {
        name: "保存到 Obsidian",
      }),
    ).not.toBeInTheDocument();
    await user.click(
      within(completeMessage).getByRole("button", {
        name: "保存到 Obsidian",
      }),
    );
    await waitFor(() => expect(aiExcerptSave).toHaveBeenCalledTimes(1));
    expect(aiExcerptSave).toHaveBeenCalledWith({
      paperId: PAPER_ID,
      assistantMessageId: "0193b1a0-0000-7000-8000-000000000302",
      pageIndex: 0,
    });
    expect(createHighlight).not.toHaveBeenCalled();
    await within(drawer).findByText("已保存的 AI 回答");
    expect(within(drawer).getByText("已保存到 Obsidian")).toBeInTheDocument();

    // Edit the saved excerpt independently.
    await user.click(within(drawer).getByRole("button", { name: "编辑摘录" }));
    const answerField = within(drawer).getByLabelText("编辑摘录回答");
    await user.clear(answerField);
    await user.type(answerField, "编辑后的摘录回答");
    await user.click(within(drawer).getByRole("button", { name: "保存编辑" }));
    await waitFor(() => expect(aiExcerptEdit).toHaveBeenCalledTimes(1));
    expect(aiExcerptEdit).toHaveBeenCalledWith(
      expect.objectContaining({
        paperId: PAPER_ID,
        excerptId: "0193b1a0-0000-7000-8000-000000000501",
        answerMarkdown: "编辑后的摘录回答",
      }),
    );
    await within(drawer).findByText("编辑后的摘录回答");

    // Delete the excerpt without touching the thread message.
    await user.click(within(drawer).getByRole("button", { name: "删除摘录" }));
    await waitFor(() => expect(aiExcerptDelete).toHaveBeenCalledTimes(1));
    await waitFor(() =>
      expect(within(drawer).queryByText("编辑后的摘录回答")).toBeNull(),
    );
    expect(within(drawer).getByText("完整回答")).toBeInTheDocument();
    expect(
      within(completeMessage).getByRole("button", { name: "保存到 Obsidian" }),
    ).toBeInTheDocument();
  });

  it("regenerated answers offer explicit 更新已保存摘录 instead of silently overwriting saved excerpts", async () => {
    const anchor = selectionAnchorInput();
    const thread = makeAiThread({
      id: THREAD_ID,
      anchor: makeAiAnchorSnapshot(anchor),
      messages: [
        makeAiMessage({
          id: "0193b1a0-0000-7000-8000-000000000301",
          threadId: THREAD_ID,
          sequenceNo: 1,
          role: "user",
          contentMarkdown: "请解释这段内容。",
        }),
        makeAiMessage({
          id: "0193b1a0-0000-7000-8000-000000000302",
          threadId: THREAD_ID,
          sequenceNo: 2,
          role: "assistant",
          contentMarkdown: "旧回答",
          status: "superseded",
          inReplyToId: "0193b1a0-0000-7000-8000-000000000301",
          providerId: "mock",
          modelId: "mock-explain",
        }),
        makeAiMessage({
          id: "0193b1a0-0000-7000-8000-000000000305",
          threadId: THREAD_ID,
          sequenceNo: 3,
          role: "assistant",
          contentMarkdown: "新回答",
          status: "complete",
          inReplyToId: "0193b1a0-0000-7000-8000-000000000301",
          providerId: "mock",
          modelId: "mock-explain",
        }),
      ],
    });
    let excerpts = [
      makeAiExcerpt({
        id: "0193b1a0-0000-7000-8000-000000000501",
        sourceThreadId: THREAD_ID,
        sourceMessageId: "0193b1a0-0000-7000-8000-000000000302",
        sourceQuestionMessageId: "0193b1a0-0000-7000-8000-000000000301",
        answerMarkdown: "旧回答",
      }),
    ];
    const aiExcerptUpdate = vi.fn(async (request: { excerptId: string; assistantMessageId: string }) => {
      const updated = {
        ...excerpts[0],
        sourceMessageId: request.assistantMessageId,
        answerMarkdown: "新回答（已更新摘录）",
      };
      excerpts = [updated];
      return updated;
    });
    const aiExcerptSave = vi.fn();
    const backend = baseBackend({
      aiAnchorThreads: vi.fn(async (paperId: string, anchorInput: AiAnchorInput) =>
        makeAnchorThreads(paperId, anchorInput, {
          threads: [makeAiThreadSummary({ id: THREAD_ID })],
          latest: thread,
        }),
      ),
      aiExcerptsList: vi.fn(async () => excerpts),
      aiExcerptUpdate,
      aiExcerptSave,
      annotationsSnapshot: vi.fn(async () => makeSnapshotWith()),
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
      within(await screen.findByRole("toolbar", { name: "选区工具" })).getByRole(
        "button",
        { name: "问 AI" },
      ),
    );
    const drawer = await screen.findByRole("complementary", {
      name: "AI 解释",
    });
    await within(drawer).findByText("新回答");
    const newMessage = within(drawer).getByTestId(
      "ai-message-0193b1a0-0000-7000-8000-000000000305",
    );
    expect(aiExcerptUpdate).not.toHaveBeenCalled();
    expect(
      within(newMessage).queryByRole("button", { name: "保存到 Obsidian" }),
    ).not.toBeInTheDocument();
    expect(
      within(newMessage).getByRole("button", { name: "更新已保存摘录" }),
    ).toBeInTheDocument();
    await user.click(
      within(newMessage).getByRole("button", { name: "更新已保存摘录" }),
    );
    await waitFor(() => expect(aiExcerptUpdate).toHaveBeenCalledTimes(1));
    expect(aiExcerptUpdate).toHaveBeenCalledWith({
      paperId: PAPER_ID,
      excerptId: "0193b1a0-0000-7000-8000-000000000501",
      assistantMessageId: "0193b1a0-0000-7000-8000-000000000305",
    });
    expect(aiExcerptSave).not.toHaveBeenCalled();
    await within(drawer).findByText("新回答（已更新摘录）");
  });
});

function makeLocalTranslationProviderForTest() {
  return makeProvider({
    id: "mock",
    preset: null,
    kind: "ollama",
    label: "Deterministic Mock",
    baseUrl: "http://127.0.0.1:0",
    saved: true,
    hasKey: false,
    keyHint: null,
    models: ["mock-explain"],
    enabled: true,
    local: true,
    cloud: false,
    deepseekRisk: false,
    riskNotice: null,
    privacy: {
      requiresDisclosure: false,
      acknowledged: true,
      acknowledgementOutdated: false,
      acknowledgedVersion: null,
      disclosure: makeAiRoute().provider!.privacy.disclosure,
    },
    isPreset: false,
    canDelete: true,
  });
}
