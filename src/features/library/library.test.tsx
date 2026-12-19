import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "../../App";
import type { ImportDraft, PaperSummary, ReplacementDraft } from "./types";
import type { DocumentTextModel } from "../reader/text/types";
import { useLibraryStore } from "./libraryStore";
import {
  makeBackend,
  makeObsidianSettingsSnapshot,
  makeObsidianValidation,
} from "../../test/backendFixtures";
import { useNavigationStore } from "../settings/navigationStore";
import { useSettingsStore } from "../settings/settingsStore";
import { useObsidianStore } from "../obsidian/obsidianStore";
import { useOnboardingStore } from "../onboarding/onboardingStore";

const { extractReplacementArtifacts } = vi.hoisted(() => ({
  extractReplacementArtifacts: vi.fn(),
}));

vi.mock("./replacementExtraction", () => ({
  extractReplacementArtifacts,
}));

vi.mock("../reader/pdfDocument", () => ({
  PDFJS_ASSET_BASE: "/pdfjs/",
  useReaderPdfDocument: () => ({
    status: "loading",
    error: null,
    pageCount: 0,
    pageSizes: [],
    source: null,
  }),
}));

vi.mock("../reader/PdfViewer", () => ({
  PdfViewer: () => null,
}));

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
    pageCount: 15,
    lastOpenedAt: null,
    ...overrides,
  };
}

function makeDraft(overrides: Partial<ImportDraft> = {}): ImportDraft {
  return {
    sourcePath: "/tmp/source.pdf",
    sha256: "sha-source",
    byteSize: 1024,
    pageCount: 2,
    metadata: {
      title: "Prefilled Title",
      authors: ["Ada Lovelace", "Grace Hopper"],
      year: 2017,
      venue: "NeurIPS",
      doi: "10.1000/x",
      arxiv: "1706.03762",
    },
    ...overrides,
  };
}

function defaultProgress() {
  return {
    pageIndex: 0,
    pageOffset: 0,
    viewMode: "bilingual" as const,
    zoom: null,
    lastOpenedAt: "2026-12-19T00:00:00.000Z",
    updatedAt: "2026-12-19T00:00:00.000Z",
  };
}

describe("Library startup and list", () => {
  beforeEach(() => {
    useLibraryStore.getState().reset();
  });

  it("always enters an empty Library with import button, drop zone, and onboarding checklist", async () => {
    const listLibrary = vi.fn().mockResolvedValue({ papers: [] });
    const backend = makeBackend({ listLibrary });
    render(<App backend={backend} />);

    expect(
      await screen.findByRole("heading", { name: "文库", level: 1 }),
    ).toBeInTheDocument();
    await waitFor(() => expect(listLibrary).toHaveBeenCalledOnce());
    expect(await screen.findByText("文库还是空的")).toBeInTheDocument();
    expect(screen.getByText("0 篇论文")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "导入 PDF" })).toBeInTheDocument();
    expect(
      screen.getByRole("region", { name: "PDF 拖放区" }),
    ).toBeInTheDocument();

    expect(screen.getByText("导入第一篇论文")).toBeInTheDocument();
    expect(screen.getByText("配置翻译")).toBeInTheDocument();
    expect(screen.getByText("配置 AI 解释")).toBeInTheDocument();
    expect(screen.getByText("连接 Obsidian")).toBeInTheDocument();
  });

  it("shows the onboarding checklist only for an empty Library and requires explicit Obsidian configuration", async () => {
    const resetAll = () => {
      useLibraryStore.getState().reset();
      useNavigationStore.getState().reset();
      useSettingsStore.getState().reset();
      useObsidianStore.getState().reset();
      useOnboardingStore.getState().reset();
    };
    resetAll();
    const nonEmpty = render(
      <App
        backend={makeBackend({
          listLibrary: vi.fn().mockResolvedValue({ papers: [makePaper()] }),
          obsidianSettingsGet: vi.fn().mockResolvedValue(
            makeObsidianSettingsSnapshot({ configured: false }),
          ),
        })}
      />,
    );
    await screen.findByText("1 篇论文");
    expect(
      screen.queryByRole("region", { name: "开始使用引导清单" }),
    ).not.toBeInTheDocument();
    expect(screen.queryByText("开始使用")).not.toBeInTheDocument();
    nonEmpty.unmount();

    resetAll();
    const unconfigured = render(
      <App
        backend={makeBackend({
          listLibrary: vi.fn().mockResolvedValue({ papers: [] }),
          obsidianSettingsGet: vi.fn().mockResolvedValue(
            makeObsidianSettingsSnapshot({
              configured: false,
              validation: makeObsidianValidation({ ok: true, status: "valid" }),
            }),
          ),
        })}
      />,
    );
    const checklist = await screen.findByRole("region", {
      name: "开始使用引导清单",
    });
    await waitFor(() =>
      expect(
        within(checklist).getByRole("button", { name: "连接 Obsidian" }),
      ).toHaveAttribute("data-complete", "false"),
    );
    unconfigured.unmount();

    resetAll();
    render(
      <App
        backend={makeBackend({
          listLibrary: vi.fn().mockResolvedValue({ papers: [] }),
          obsidianSettingsGet: vi.fn().mockResolvedValue(
            makeObsidianSettingsSnapshot({
              configured: true,
              validation: makeObsidianValidation({ ok: true, status: "valid" }),
            }),
          ),
        })}
      />,
    );
    const checklistConfigured = await screen.findByRole("region", {
      name: "开始使用引导清单",
    });
    await waitFor(() =>
      expect(
        within(checklistConfigured).getByRole("button", {
          name: "连接 Obsidian",
        }),
      ).toHaveAttribute("data-complete", "true"),
    );
  });

  it("renders Paper summaries returned over IPC", async () => {
    const backend = makeBackend({
      listLibrary: vi.fn().mockResolvedValue({ papers: [makePaper()] }),
    });
    render(<App backend={backend} />);

    expect(
      (await screen.findAllByText("Attention Is All You Need")).length,
    ).toBeGreaterThan(0);
    expect(screen.getByText("Vaswani · 2017")).toBeInTheDocument();
    expect(screen.getByText("1 篇论文")).toBeInTheDocument();
    expect(screen.queryByText("文库还是空的")).not.toBeInTheDocument();
  });

  it("surfaces a backend failure with an actionable message", async () => {
    const backend = makeBackend({
      listLibrary: vi
        .fn()
        .mockRejectedValue({ kind: "migration", message: "数据库迁移失败，改动已回滚" }),
    });
    render(<App backend={backend} />);

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("数据库迁移失败，改动已回滚");
    expect(screen.getByText("migration")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "重试" })).toBeInTheDocument();
  });

  it("filters Papers by title, author, and year", async () => {
    const user = userEvent.setup();
    const papers = [
      makePaper({ id: "p1", title: "Attention Is All You Need", authors: ["Vaswani"], year: 2017 }),
      makePaper({ id: "p2", title: "Deep Residual Learning", authors: ["He"], year: 2016 }),
      makePaper({ id: "p3", title: "Old Paper", authors: ["Ada Lovelace"], year: 1843 }),
    ];
    const backend = makeBackend({
      listLibrary: vi.fn().mockResolvedValue({ papers }),
    });
    render(<App backend={backend} />);
    await screen.findByText("3 篇论文");

    const list = screen.getByRole("list", { name: "论文列表" });
    const search = screen.getByLabelText("搜索论文");

    await user.type(search, "vaswani");
    expect(
      within(list).getByRole("button", { name: "打开《Attention Is All You Need》" }),
    ).toBeInTheDocument();
    expect(
      within(list).queryByRole("button", { name: "打开《Deep Residual Learning》" }),
    ).not.toBeInTheDocument();

    await user.clear(search);
    await user.type(search, "2016");
    expect(
      within(list).getByRole("button", { name: "打开《Deep Residual Learning》" }),
    ).toBeInTheDocument();
    expect(
      within(list).queryByRole("button", { name: "打开《Attention Is All You Need》" }),
    ).not.toBeInTheDocument();

    await user.clear(search);
    await user.type(search, "residual");
    expect(within(list).getByRole("button", { name: "打开《Deep Residual Learning》" })).toBeInTheDocument();

    await user.clear(search);
    await user.type(search, "no-such-paper");
    expect(within(list).queryAllByRole("button")).toHaveLength(0);
    expect(screen.getByText("没有匹配的论文")).toBeInTheDocument();
  });

  it("sorts by recent activity or imported date", async () => {
    const user = userEvent.setup();
    const papers = [
      makePaper({
        id: "p-a",
        title: "Paper A",
        importedAt: "2026-01-02T00:00:00.000Z",
        lastOpenedAt: null,
      }),
      makePaper({
        id: "p-b",
        title: "Paper B",
        importedAt: "2025-01-01T00:00:00.000Z",
        lastOpenedAt: "2026-01-01T00:00:00.000Z",
      }),
      makePaper({
        id: "p-c",
        title: "Paper C",
        importedAt: "2024-01-01T00:00:00.000Z",
        lastOpenedAt: "2026-01-03T00:00:00.000Z",
      }),
    ];
    const backend = makeBackend({
      listLibrary: vi.fn().mockResolvedValue({ papers }),
    });
    render(<App backend={backend} />);
    await screen.findByText("3 篇论文");

    const list = screen.getByRole("list", { name: "论文列表" });
    const openLabels = () =>
      within(list)
        .getAllByRole("button", { name: /^打开《/ })
        .map((button) => button.getAttribute("aria-label"));

    expect(openLabels()).toEqual([
      "打开《Paper C》",
      "打开《Paper A》",
      "打开《Paper B》",
    ]);

    await user.selectOptions(screen.getByLabelText("排序"), "imported");
    expect(openLabels()).toEqual([
      "打开《Paper A》",
      "打开《Paper B》",
      "打开《Paper C》",
    ]);
  });

  it("shows a continue/recent strip for recently opened or imported Papers", async () => {
    const papers = [
      makePaper({
        id: "p-recent",
        title: "Recently Imported",
        importedAt: "2026-01-01T00:00:00.000Z",
        lastOpenedAt: null,
      }),
    ];
    const backend = makeBackend({
      listLibrary: vi.fn().mockResolvedValue({ papers }),
    });
    const { unmount } = render(<App backend={backend} />);
    await screen.findByText("1 篇论文");
    const recentStrip = screen.getByRole("region", { name: "最近与继续阅读" });
    expect(within(recentStrip).getByRole("heading", { name: "最近导入" })).toBeInTheDocument();
    expect(
      within(recentStrip).getByRole("button", { name: "最近导入《Recently Imported》" }),
    ).toBeInTheDocument();
    unmount();

    useLibraryStore.getState().reset();
    const continued = makePaper({
      id: "p-continue",
      title: "Continue Me",
      importedAt: "2026-01-01T00:00:00.000Z",
      lastOpenedAt: "2026-01-05T00:00:00.000Z",
    });
    render(
      <App
        backend={makeBackend({
          listLibrary: vi.fn().mockResolvedValue({ papers: [continued] }),
        })}
      />,
    );
    await screen.findByText("1 篇论文");
    const continueStrip = screen.getByRole("region", { name: "最近与继续阅读" });
    expect(within(continueStrip).getByRole("heading", { name: "继续阅读" })).toBeInTheDocument();
    expect(
      within(continueStrip).getByRole("button", { name: "继续阅读《Continue Me》" }),
    ).toBeInTheDocument();
  });

  it("starts in the Library even with lastOpenedAt and opens/closes the reader", async () => {
    const user = userEvent.setup();
    const paper = makePaper({ lastOpenedAt: "2026-12-18T00:00:00.000Z" });
    const openedPaper = makePaper({ lastOpenedAt: "2026-12-19T00:00:00.000Z" });
    const openPaper = vi.fn().mockResolvedValue({
      paper: openedPaper,
      progress: defaultProgress(),
    });
    const backend = makeBackend({
      listLibrary: vi.fn().mockResolvedValue({ papers: [paper] }),
      openPaper,
    });
    render(<App backend={backend} />);

    expect(
      await screen.findByRole("heading", { name: "文库", level: 1 }),
    ).toBeInTheDocument();
    await user.click(
      within(screen.getByRole("list", { name: "论文列表" })).getByRole("button", {
        name: "打开《Attention Is All You Need》",
      }),
    );
    expect(
      await screen.findByRole("heading", {
        name: "Attention Is All You Need",
        level: 1,
      }),
    ).toBeInTheDocument();
    expect(await screen.findByRole("group", { name: "阅读模式" })).toBeInTheDocument();
    expect(openPaper).toHaveBeenCalledWith(paper.id);

    await user.click(screen.getByRole("button", { name: "文库" }));
    expect(await screen.findByRole("heading", { name: "文库", level: 1 })).toBeInTheDocument();
  });
});

describe("Library replace PDF and delete Paper", () => {
  const token = "0193b1a0-0000-7000-8000-000000000777";
  const replacementModel: DocumentTextModel = {
    schemaVersion: 1,
    pipelineVersion: "text-blocks-v1",
    scannedPages: [],
    pages: [
      {
        pageIndex: 0,
        isScanned: false,
        width: 612,
        height: 792,
        blocks: [],
      },
    ],
  };

  beforeEach(() => {
    useLibraryStore.getState().reset();
    extractReplacementArtifacts.mockReset();
  });

  it("replaces a Paper PDF through staging, extraction, and atomic commit", async () => {
    const user = userEvent.setup();
    const original = makePaper();
    const replaced = { ...original, pageCount: null };
    const draft: ReplacementDraft = {
      token,
      paperId: original.id,
      sha256: "new-sha",
      byteSize: 2048,
      pageCount: 2,
      originalFilename: "replacement.pdf",
    };
    const pickPdf = vi.fn().mockResolvedValue("/tmp/replacement.pdf");
    const stagePdfReplacement = vi.fn().mockResolvedValue(draft);
    const loadStagedPdfBytes = vi.fn().mockResolvedValue(new Uint8Array([1, 2, 3]));
    const commitPdfReplacement = vi.fn().mockResolvedValue({
      paper: replaced,
      reanchoredHighlights: 2,
      orphanedHighlights: 1,
      deletedTranslationEntries: 4,
      cancelledJobs: 1,
      message:
        "已替换 PDF；1 条高亮无法重锚，已标记为 Orphaned Highlight（孤立高亮），可在阅读器中检查或手动删除",
    });
    const saveThumbnail = vi.fn().mockResolvedValue(undefined);
    const obsidianNotifyChange = vi.fn().mockResolvedValue({
      paperId: original.id,
      status: "saving",
      vaultName: "titan",
      vaultRoot: "/tmp/vault",
      noteFolder: "3.Resources/Papers",
      noteRelativePath: null,
      lastSyncedAt: null,
      errorMessage: null,
      needsFolderCreation: false,
      canOpenInObsidian: false,
      manualMergePaused: false,
    });
    extractReplacementArtifacts.mockResolvedValue({
      model: replacementModel,
      thumbnail: new Uint8Array([9, 9]),
    });
    const backend = makeBackend({
      listLibrary: vi.fn().mockResolvedValue({ papers: [original] }),
      pickPdf,
      stagePdfReplacement,
      loadStagedPdfBytes,
      commitPdfReplacement,
      saveThumbnail,
      obsidianNotifyChange,
    });
    render(<App backend={backend} />);
    await screen.findByText("1 篇论文");

    await user.click(
      screen.getByRole("button", { name: "替换《Attention Is All You Need》的 PDF" }),
    );

    await waitFor(() =>
      expect(commitPdfReplacement).toHaveBeenCalledWith({
        paperId: original.id,
        token,
        textModel: replacementModel,
      }),
    );
    expect(pickPdf).toHaveBeenCalledOnce();
    expect(stagePdfReplacement).toHaveBeenCalledWith({
      paperId: original.id,
      sourcePath: "/tmp/replacement.pdf",
    });
    expect(loadStagedPdfBytes).toHaveBeenCalledWith(token);
    expect(extractReplacementArtifacts).toHaveBeenCalledOnce();
    expect(saveThumbnail).toHaveBeenCalledWith(original.id, new Uint8Array([9, 9]));
    expect(await screen.findByText(/Orphaned Highlight/)).toBeInTheDocument();
    expect(screen.queryByText("正在替换…")).not.toBeInTheDocument();
    await waitFor(() =>
      expect(obsidianNotifyChange).toHaveBeenCalledWith(original.id),
    );
  });

  it("cancels a staged replacement and preserves the Paper when extraction fails", async () => {
    const user = userEvent.setup();
    const original = makePaper();
    const draft: ReplacementDraft = {
      token,
      paperId: original.id,
      sha256: "new-sha",
      byteSize: 2048,
      pageCount: 2,
      originalFilename: "broken.pdf",
    };
    const cancelPdfReplacement = vi.fn().mockResolvedValue(true);
    const commitPdfReplacement = vi.fn();
    extractReplacementArtifacts.mockRejectedValue(new Error("PDF.js 提取失败"));
    const backend = makeBackend({
      listLibrary: vi.fn().mockResolvedValue({ papers: [original] }),
      pickPdf: vi.fn().mockResolvedValue("/tmp/broken.pdf"),
      stagePdfReplacement: vi.fn().mockResolvedValue(draft),
      loadStagedPdfBytes: vi.fn().mockResolvedValue(new Uint8Array([1])),
      commitPdfReplacement,
      cancelPdfReplacement,
    });
    render(<App backend={backend} />);
    await screen.findByText("1 篇论文");

    await user.click(
      screen.getByRole("button", { name: "替换《Attention Is All You Need》的 PDF" }),
    );

    expect(await screen.findByRole("alert")).toHaveTextContent("PDF.js 提取失败");
    expect(cancelPdfReplacement).toHaveBeenCalledWith(token);
    expect(commitPdfReplacement).not.toHaveBeenCalled();
    expect(screen.getByText("1 篇论文")).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "替换《Attention Is All You Need》的 PDF" }),
    ).toBeEnabled();
  });

  it("requires confirmation before deleting a Paper and reports job cancellation and Obsidian preservation", async () => {
    const user = userEvent.setup();
    const original = makePaper();
    const deletePaper = vi.fn().mockResolvedValue({
      paperId: original.id,
      cancelledJobs: 2,
      cancelledJobIds: ["job-1", "job-2"],
      deletedTranslationEntries: 3,
      message:
        "已删除论文《Attention Is All You Need》及其本地应用数据；已取消 2 个进行中的任务；Obsidian 中的 Paper Note 未被删除",
    });
    const backend = makeBackend({
      listLibrary: vi.fn().mockResolvedValue({ papers: [original] }),
      deletePaper,
    });
    render(<App backend={backend} />);
    await screen.findByText("1 篇论文");

    await user.click(
      screen.getByRole("button", { name: "删除《Attention Is All You Need》" }),
    );
    let dialog = await screen.findByRole("dialog", { name: "删除论文？" });
    expect(dialog).toHaveTextContent("Obsidian 中的 Paper Note 不会被删除");
    expect(dialog).toHaveTextContent("不会进入标注撤销栈");
    expect(deletePaper).not.toHaveBeenCalled();

    await user.click(within(dialog).getByRole("button", { name: "取消" }));
    expect(
      screen.queryByRole("dialog", { name: "删除论文？" }),
    ).not.toBeInTheDocument();
    expect(deletePaper).not.toHaveBeenCalled();

    await user.click(
      screen.getByRole("button", { name: "删除《Attention Is All You Need》" }),
    );
    dialog = await screen.findByRole("dialog", { name: "删除论文？" });
    await user.click(within(dialog).getByRole("button", { name: "确认删除" }));

    await waitFor(() => expect(deletePaper).toHaveBeenCalledWith(original.id));
    await waitFor(() =>
      expect(
        screen.queryByRole("dialog", { name: "删除论文？" }),
      ).not.toBeInTheDocument(),
    );
    expect(screen.queryByText("Attention Is All You Need")).not.toBeInTheDocument();
    expect(screen.getByText("0 篇论文")).toBeInTheDocument();
    expect(screen.getByRole("status")).toHaveTextContent("已取消 2 个进行中的任务");
    expect(screen.getByRole("status")).toHaveTextContent(
      "Obsidian 中的 Paper Note 未被删除",
    );
  });

  it("traps focus in the delete confirmation dialog and restores focus on Escape", async () => {
    const user = userEvent.setup();
    const original = makePaper();
    const backend = makeBackend({
      listLibrary: vi.fn().mockResolvedValue({ papers: [original] }),
    });
    render(<App backend={backend} />);
    await screen.findByText("1 篇论文");

    const deleteButton = screen.getByRole("button", {
      name: "删除《Attention Is All You Need》",
    });
    await user.click(deleteButton);
    const dialog = await screen.findByRole("dialog", { name: "删除论文？" });
    const cancelButton = within(dialog).getByRole("button", { name: "取消" });
    const confirmButton = within(dialog).getByRole("button", { name: "确认删除" });

    // Initial focus moves into the dialog; Tab cycles inside it.
    expect(dialog.contains(document.activeElement)).toBe(true);
    expect(cancelButton).toHaveFocus();
    await user.tab();
    expect(confirmButton).toHaveFocus();
    await user.tab();
    expect(cancelButton).toHaveFocus();
    await user.tab({ shift: true });
    expect(confirmButton).toHaveFocus();

    // Escape closes the dialog and restores focus to the trigger.
    await user.keyboard("{Escape}");
    expect(
      screen.queryByRole("dialog", { name: "删除论文？" }),
    ).not.toBeInTheDocument();
    expect(deleteButton).toHaveFocus();
  });

  it("keeps the confirmation dialog open and surfaces failure when deletion fails", async () => {
    const user = userEvent.setup();
    const original = makePaper();
    const deletePaper = vi.fn().mockRejectedValue({
      kind: "permission",
      message: "无法删除文库 PDF：Permission denied",
    });
    const backend = makeBackend({
      listLibrary: vi.fn().mockResolvedValue({ papers: [original] }),
      deletePaper,
    });
    render(<App backend={backend} />);
    await screen.findByText("1 篇论文");

    await user.click(
      screen.getByRole("button", { name: "删除《Attention Is All You Need》" }),
    );
    const dialog = await screen.findByRole("dialog", { name: "删除论文？" });
    await user.click(within(dialog).getByRole("button", { name: "确认删除" }));

    expect(await within(dialog).findByRole("alert")).toHaveTextContent(
      "无法删除文库 PDF：Permission denied（permission）",
    );
    expect(screen.getByText("1 篇论文")).toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: "确认删除" })).toBeEnabled();
  });
});

describe("Library import workflow", () => {
  beforeEach(() => {
    useLibraryStore.getState().reset();
  });

  it("imports via native picker, prefills editable metadata, and commits edited values", async () => {
    const user = userEvent.setup();
    const draft = makeDraft();
    const imported = makePaper({ id: "0193b1a0-0000-7000-8000-000000000099" });
    const pickPdf = vi.fn().mockResolvedValue("/tmp/source.pdf");
    const prepareImport = vi.fn().mockResolvedValue({ kind: "draft", draft });
    const importPaper = vi.fn().mockResolvedValue({ kind: "imported", paper: imported });
    const backend = makeBackend({ pickPdf, prepareImport, importPaper });
    render(<App backend={backend} />);
    await screen.findByText("0 篇论文");

    await user.click(screen.getByRole("button", { name: "导入 PDF" }));
    const dialog = await screen.findByRole("dialog", { name: "导入论文元数据" });
    expect(pickPdf).toHaveBeenCalledOnce();
    expect(prepareImport).toHaveBeenCalledWith("/tmp/source.pdf");

    expect(within(dialog).getByLabelText("标题")).toHaveValue("Prefilled Title");
    expect(within(dialog).getByLabelText("作者")).toHaveValue(
      "Ada Lovelace\nGrace Hopper",
    );
    expect(within(dialog).getByLabelText("年份")).toHaveValue("2017");
    expect(within(dialog).getByLabelText("Venue")).toHaveValue("NeurIPS");
    expect(within(dialog).getByLabelText("DOI")).toHaveValue("10.1000/x");
    expect(within(dialog).getByLabelText("arXiv")).toHaveValue("1706.03762");

    await user.clear(within(dialog).getByLabelText("标题"));
    await user.type(within(dialog).getByLabelText("标题"), "Edited Title");
    await user.clear(within(dialog).getByLabelText("作者"));
    await user.type(
      within(dialog).getByLabelText("作者"),
      "Ada Lovelace{enter}Grace Hopper{enter}Alan Turing",
    );
    await user.clear(within(dialog).getByLabelText("年份"));
    await user.type(within(dialog).getByLabelText("年份"), "2018");
    await user.click(within(dialog).getByRole("button", { name: "保存并导入" }));

    await waitFor(() =>
      expect(importPaper).toHaveBeenCalledWith({
        sourcePath: "/tmp/source.pdf",
        expectedSha256: "sha-source",
        metadata: {
          title: "Edited Title",
          authors: ["Ada Lovelace", "Grace Hopper", "Alan Turing"],
          year: 2018,
          venue: "NeurIPS",
          doi: "10.1000/x",
          arxiv: "1706.03762",
        },
      }),
    );
    await waitFor(() =>
      expect(screen.queryByRole("dialog", { name: "导入论文元数据" })).not.toBeInTheDocument(),
    );
    expect(
      (await screen.findAllByText("Attention Is All You Need")).length,
    ).toBeGreaterThan(0);
    expect(screen.getByText(/已导入「Attention Is All You Need」/)).toBeInTheDocument();
    expect(screen.getByText("1 篇论文")).toBeInTheDocument();
  });

  it("opens the existing Paper and prompts when SHA-256 is a duplicate", async () => {
    const user = userEvent.setup();
    const existing = makePaper({ id: "0193b1a0-0000-7000-8000-000000000010" });
    const pickPdf = vi.fn().mockResolvedValue("/tmp/duplicate.pdf");
    const prepareImport = vi
      .fn()
      .mockResolvedValue({ kind: "duplicate", paper: existing });
    const importPaper = vi.fn();
    const backend = makeBackend({
      listLibrary: vi.fn().mockResolvedValue({ papers: [existing] }),
      pickPdf,
      prepareImport,
      importPaper,
    });
    render(<App backend={backend} />);
    await screen.findByText("1 篇论文");

    await user.click(screen.getByRole("button", { name: "导入 PDF" }));

    expect(
      await screen.findByRole("heading", {
        name: "Attention Is All You Need",
        level: 1,
      }),
    ).toBeInTheDocument();
    expect(screen.getByRole("status")).toHaveTextContent("已在文库中");
    expect(screen.getByRole("status")).toHaveTextContent("Attention Is All You Need");
    expect(importPaper).not.toHaveBeenCalled();
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("imports a single PDF dropped through the native drag/drop subscription", async () => {
    let dropHandler: ((paths: string[]) => void) | null = null;
    const subscribeFileDrop = vi.fn(async (handler: (paths: string[]) => void) => {
      dropHandler = handler;
      return () => {};
    });
    const prepareImport = vi
      .fn()
      .mockResolvedValue({ kind: "draft", draft: makeDraft({ sourcePath: "/tmp/dropped.pdf" }) });
    const backend = makeBackend({ prepareImport });
    render(<App backend={backend} subscribeFileDrop={subscribeFileDrop} />);
    await screen.findByText("0 篇论文");
    await waitFor(() => expect(dropHandler).not.toBeNull());

    await act(async () => {
      dropHandler!(["/tmp/dropped.pdf"]);
    });

    await waitFor(() =>
      expect(prepareImport).toHaveBeenCalledWith("/tmp/dropped.pdf"),
    );
    expect(await screen.findByRole("dialog", { name: "导入论文元数据" })).toBeInTheDocument();

    await act(async () => {
      dropHandler!(["/tmp/one.pdf", "/tmp/two.pdf"]);
    });
    expect(
      await screen.findByText("每次只能导入一份 PDF"),
    ).toBeInTheDocument();
  });

  it("shows an import validation error and cancels the picker without side effects", async () => {
    const user = userEvent.setup();
    const prepareImport = vi
      .fn()
      .mockRejectedValueOnce({ kind: "validation", message: "PDF 文件已加密，MVP 不支持导入加密 PDF" })
      .mockResolvedValueOnce(null);
    const pickPdf = vi
      .fn()
      .mockResolvedValueOnce("/tmp/encrypted.pdf")
      .mockResolvedValueOnce(null);
    const importPaper = vi.fn();
    const backend = makeBackend({ pickPdf, prepareImport, importPaper });
    render(<App backend={backend} />);
    await screen.findByText("0 篇论文");

    await user.click(screen.getByRole("button", { name: "导入 PDF" }));
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("PDF 文件已加密，MVP 不支持导入加密 PDF");
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "导入 PDF" }));
    await waitFor(() => expect(pickPdf).toHaveBeenCalledTimes(2));
    expect(prepareImport).toHaveBeenCalledTimes(1);
    expect(importPaper).not.toHaveBeenCalled();
  });

  it("validates the metadata form and cancels without importing", async () => {
    const user = userEvent.setup();
    const pickPdf = vi.fn().mockResolvedValue("/tmp/source.pdf");
    const prepareImport = vi
      .fn()
      .mockResolvedValue({ kind: "draft", draft: makeDraft() });
    const importPaper = vi.fn();
    const backend = makeBackend({ pickPdf, prepareImport, importPaper });
    render(<App backend={backend} />);
    await screen.findByText("0 篇论文");
    await user.click(screen.getByRole("button", { name: "导入 PDF" }));
    let dialog = await screen.findByRole("dialog", { name: "导入论文元数据" });

    await user.clear(within(dialog).getByLabelText("年份"));
    await user.type(within(dialog).getByLabelText("年份"), "20x7");
    await user.click(within(dialog).getByRole("button", { name: "保存并导入" }));
    expect(await within(dialog).findByRole("alert")).toHaveTextContent("年份必须是数字");
    expect(importPaper).not.toHaveBeenCalled();

    await user.click(within(dialog).getByRole("button", { name: "取消" }));
    expect(screen.queryByRole("dialog", { name: "导入论文元数据" })).not.toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "导入 PDF" }));
    dialog = await screen.findByRole("dialog", { name: "导入论文元数据" });
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog", { name: "导入论文元数据" })).not.toBeInTheDocument();
    expect(importPaper).not.toHaveBeenCalled();
  });

  it("edits metadata for an existing Paper from the Library list", async () => {
    const user = userEvent.setup();
    const original = makePaper({ title: "Original Title" });
    const updated = { ...original, title: "Updated Title", authors: ["New Author"], year: 2024 };
    const updatePaperMetadata = vi.fn().mockResolvedValue(updated);
    const backend = makeBackend({
      listLibrary: vi.fn().mockResolvedValue({ papers: [original] }),
      updatePaperMetadata,
    });
    render(<App backend={backend} />);
    await screen.findByText("1 篇论文");

    await user.click(
      screen.getByRole("button", { name: "编辑《Original Title》的元数据" }),
    );
    const dialog = await screen.findByRole("dialog", { name: "编辑论文元数据" });
    await user.clear(within(dialog).getByLabelText("标题"));
    await user.type(within(dialog).getByLabelText("标题"), "Updated Title");
    await user.click(within(dialog).getByRole("button", { name: "保存修改" }));

    await waitFor(() =>
      expect(updatePaperMetadata).toHaveBeenCalledWith({
        paperId: original.id,
        metadata: {
          title: "Updated Title",
          authors: ["Vaswani"],
          year: 2017,
          venue: null,
          doi: null,
          arxiv: null,
        },
      }),
    );
    expect((await screen.findAllByText("Updated Title")).length).toBeGreaterThan(0);
    expect(screen.getByText(/已更新「Updated Title」/)).toBeInTheDocument();
    expect(
      screen.queryByRole("dialog", { name: "编辑论文元数据" }),
    ).not.toBeInTheDocument();
  });
});
