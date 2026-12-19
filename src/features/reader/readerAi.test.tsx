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
        React.createElement(
          "button",
          {
            type: "button",
            onClick: () =>
              props.onTextModelLoaded?.({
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
              }),
          },
          "模拟文本模型",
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

describe("Reader AI Thread workflow", () => {
  beforeEach(() => {
    harness.selection = null;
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
    await user.click(screen.getByRole("button", { name: "模拟文本模型" }));

    // Opening a paper, switching reading modes, and making a Selection never
    // trigger any AI Provider call.
    await user.click(
      within(screen.getByRole("group", { name: "阅读模式" })).getByRole(
        "button",
        { name: "译文" },
      ),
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
    // Deliberately do not load a Text Block model? The sidebar needs one; load
    // it via the mocked viewer button.
    await user.click(screen.getByRole("button", { name: "模拟文本模型" }));
    await user.click(screen.getByRole("button", { name: "阅读顺序侧栏" }));
    const sidebar = await screen.findByRole("complementary", {
      name: "翻译阅读顺序侧栏",
    });
    const blockItem = within(sidebar).getByTestId(
      "sidebar-block-p0-b1-0000000000000001",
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
    const openSettings = within(drawer).getByRole("button", {
      name: "打开设置",
    });
    await user.click(openSettings);
    expect(
      await screen.findByRole("heading", { name: "设置" }),
    ).toBeInTheDocument();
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
