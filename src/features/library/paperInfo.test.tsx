import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { App } from "../../App";
import type { PaperSummary } from "./types";
import { useLibraryStore } from "./libraryStore";
import { useNavigationStore } from "../settings/navigationStore";
import { useSettingsStore } from "../settings/settingsStore";
import { makeBackend } from "../../test/backendFixtures";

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
    title: "Original Title",
    authors: ["Ada Lovelace"],
    year: 1843,
    venue: "Journal",
    doi: "10.1000/x",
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

function makeProgress() {
  return {
    pageIndex: 0,
    pageOffset: 0,
    viewMode: "bilingual" as const,
    zoom: null,
    lastOpenedAt: "2026-12-19T00:00:00.000Z",
    updatedAt: "2026-12-19T00:00:00.000Z",
  };
}

function resetStores() {
  useLibraryStore.getState().reset();
  useNavigationStore.getState().reset();
  useSettingsStore.getState().reset();
}

describe("Paper info metadata and per-Paper target language override", () => {
  beforeEach(resetStores);

  it("edits metadata and target language override from the Library item and defaults to follow global", async () => {
    const user = userEvent.setup();
    const paper = makePaper();
    const updated = { ...paper, title: "Updated Title", targetLanguage: "en" };
    const updatePaperMetadata = vi.fn().mockResolvedValue(updated);
    const obsidianNotifyChange = vi.fn().mockResolvedValue({
      paperId: paper.id,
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
    const backend = makeBackend({
      listLibrary: vi.fn().mockResolvedValue({ papers: [paper] }),
      updatePaperMetadata,
      obsidianNotifyChange,
    });
    render(<App backend={backend} />);
    await screen.findByText("1 篇论文");

    await user.click(
      screen.getByRole("button", { name: "编辑《Original Title》的元数据" }),
    );
    const dialog = await screen.findByRole("dialog", { name: "编辑论文元数据" });
    const targetSelect = within(dialog).getByLabelText("目标语言");
    expect(targetSelect).toHaveValue("");
    expect(
      within(dialog).getByRole("option", { name: /跟随全局.*简体中文/ }),
    ).toBeInTheDocument();
    expect(
      within(dialog).getByText(/只影响后续请求.*不清除已有译文/),
    ).toBeInTheDocument();

    await user.clear(within(dialog).getByLabelText("标题"));
    await user.type(within(dialog).getByLabelText("标题"), "Updated Title");
    await user.selectOptions(targetSelect, "en");
    await user.click(within(dialog).getByRole("button", { name: "保存修改" }));

    await waitFor(() =>
      expect(updatePaperMetadata).toHaveBeenCalledWith({
        paperId: paper.id,
        metadata: {
          title: "Updated Title",
          authors: ["Ada Lovelace"],
          year: 1843,
          venue: "Journal",
          doi: "10.1000/x",
          arxiv: null,
        },
        targetLanguage: "en",
      }),
    );
    expect((await screen.findAllByText("Updated Title")).length).toBeGreaterThan(0);
    await waitFor(() => expect(obsidianNotifyChange).toHaveBeenCalledWith(paper.id));
  });

  it("resets an existing override to follow global (null)", async () => {
    const user = userEvent.setup();
    const paper = makePaper({ targetLanguage: "en" });
    const updated = { ...paper, targetLanguage: null };
    const updatePaperMetadata = vi.fn().mockResolvedValue(updated);
    const backend = makeBackend({
      listLibrary: vi.fn().mockResolvedValue({ papers: [paper] }),
      updatePaperMetadata,
    });
    render(<App backend={backend} />);
    await screen.findByText("1 篇论文");

    await user.click(
      screen.getByRole("button", { name: "编辑《Original Title》的元数据" }),
    );
    const dialog = await screen.findByRole("dialog", { name: "编辑论文元数据" });
    const targetSelect = within(dialog).getByLabelText("目标语言");
    expect(targetSelect).toHaveValue("en");
    await user.selectOptions(targetSelect, "");
    await user.click(within(dialog).getByRole("button", { name: "保存修改" }));

    await waitFor(() =>
      expect(updatePaperMetadata).toHaveBeenCalledWith(
        expect.objectContaining({
          paperId: paper.id,
          targetLanguage: null,
        }),
      ),
    );
  });

  it("reaches Paper info editing from the reader toolbar", async () => {
    const user = userEvent.setup();
    const paper = makePaper();
    const updated = {
      ...paper,
      title: "Edited From Reader",
      targetLanguage: "en",
      lastOpenedAt: "2026-12-19T01:00:00.000Z",
    };
    const openPaper = vi.fn().mockResolvedValue({
      paper: { ...paper, lastOpenedAt: "2026-12-19T01:00:00.000Z" },
      progress: makeProgress(),
    });
    const updatePaperMetadata = vi.fn().mockResolvedValue(updated);
    const backend = makeBackend({
      listLibrary: vi.fn().mockResolvedValue({ papers: [paper] }),
      openPaper,
      updatePaperMetadata,
    });
    render(<App backend={backend} />);
    await screen.findByText("1 篇论文");

    await user.click(
      screen.getByRole("button", { name: "打开《Original Title》" }),
    );
    await screen.findByRole("heading", { name: "Original Title", level: 1 });

    const infoButton = screen.getByRole("button", {
      name: /论文信息.*编辑元数据/,
    });
    await user.click(infoButton);
    const dialog = await screen.findByRole("dialog", { name: "编辑论文元数据" });
    await user.clear(within(dialog).getByLabelText("标题"));
    await user.type(within(dialog).getByLabelText("标题"), "Edited From Reader");
    await user.selectOptions(within(dialog).getByLabelText("目标语言"), "en");
    await user.click(within(dialog).getByRole("button", { name: "保存修改" }));

    await waitFor(() =>
      expect(updatePaperMetadata).toHaveBeenCalledWith(
        expect.objectContaining({
          paperId: paper.id,
          targetLanguage: "en",
          metadata: expect.objectContaining({ title: "Edited From Reader" }),
        }),
      ),
    );
    expect(
      await screen.findByRole("heading", { name: "Edited From Reader", level: 1 }),
    ).toBeInTheDocument();
  });
});
