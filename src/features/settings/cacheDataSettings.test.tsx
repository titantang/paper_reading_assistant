import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { makeBackend } from "../../test/backendFixtures";
import { useLibraryStore } from "../library/libraryStore";
import { useNavigationStore } from "./navigationStore";
import { SettingsView } from "./SettingsView";
import { useSettingsStore } from "./settingsStore";

function resetStores() {
  useLibraryStore.getState().reset();
  useNavigationStore.getState().reset();
  useSettingsStore.getState().reset();
}

const initialUsage = {
  textCacheBytes: 120,
  textCacheFiles: 1,
  thumbnailCacheBytes: 300,
  thumbnailCacheFiles: 1,
  extractionCacheBytes: 420,
  extractionCacheFiles: 2,
  translationEntryCount: 2,
  translationEstimatedBytes: 2048,
  aiThreadCount: 1,
  aiMessageCount: 2,
  aiHistoryEstimatedBytes: 4096,
  libraryPdfCount: 1,
  libraryPdfBytes: 10240,
  databaseBytes: 204800,
};

async function openCacheSection(backend = makeBackend()) {
  const user = userEvent.setup();
  render(<SettingsView backend={backend} />);
  await screen.findByRole("heading", { name: "供应商与模型", level: 2 });
  await user.click(screen.getByRole("button", { name: "缓存与数据" }));
  await screen.findByRole("heading", { name: "缓存与数据", level: 2 });
  return user;
}

describe("Cache & data settings", () => {
  beforeEach(resetStores);

  it("shows extraction/thumbnail, translation, AI, library PDF and database usage and recomputes", async () => {
    const refreshedUsage = {
      ...initialUsage,
      extractionCacheBytes: 0,
      textCacheBytes: 0,
      thumbnailCacheBytes: 0,
      textCacheFiles: 0,
      thumbnailCacheFiles: 0,
      extractionCacheFiles: 0,
    };
    const cacheUsage = vi
      .fn()
      .mockResolvedValueOnce(initialUsage)
      .mockResolvedValueOnce(refreshedUsage);
    const user = await openCacheSection(makeBackend({ cacheUsage }));

    const extraction = await screen.findByTestId("cache-usage-extraction");
    expect(extraction).toHaveTextContent("420 B");
    expect(extraction).toHaveTextContent("文本");
    expect(extraction).toHaveTextContent("120 B");
    expect(extraction).toHaveTextContent("缩略图");
    expect(extraction).toHaveTextContent("300 B");

    expect(screen.getByTestId("cache-usage-translation")).toHaveTextContent(
      "2 条 Translation Entries",
    );
    expect(screen.getByTestId("cache-usage-translation")).toHaveTextContent(
      "2.0 KB",
    );
    expect(screen.getByTestId("cache-usage-ai")).toHaveTextContent(
      "1 个 AI Threads",
    );
    expect(screen.getByTestId("cache-usage-ai")).toHaveTextContent(
      "2 条 Messages",
    );
    expect(screen.getByTestId("cache-usage-ai")).toHaveTextContent("4.0 KB");
    expect(screen.getByTestId("cache-usage-library")).toHaveTextContent(
      "1 份 PDF",
    );
    expect(screen.getByTestId("cache-usage-library")).toHaveTextContent(
      "10.0 KB",
    );
    expect(screen.getByTestId("cache-usage-library")).toHaveTextContent(
      "200 KB",
    );

    await user.click(screen.getByRole("button", { name: "重新计算" }));
    await waitFor(() => expect(cacheUsage).toHaveBeenCalledTimes(2));
    await waitFor(() =>
      expect(screen.getByTestId("cache-usage-extraction")).toHaveTextContent(
        "0 B",
      ),
    );
    expect(await screen.findByText(/已重新计算/)).toBeInTheDocument();
  });

  it("cleans extraction/thumbnail cache only after confirmation and reports freed space", async () => {
    const refreshed = {
      ...initialUsage,
      extractionCacheBytes: 0,
      extractionCacheFiles: 0,
      textCacheBytes: 0,
      textCacheFiles: 0,
      thumbnailCacheBytes: 0,
      thumbnailCacheFiles: 0,
    };
    const cacheUsage = vi
      .fn()
      .mockResolvedValueOnce(initialUsage)
      .mockResolvedValueOnce(refreshed);
    const cacheClearExtraction = vi.fn().mockResolvedValue({
      removedFiles: 2,
      freedBytes: 420,
      message: "已清理提取/缩略图缓存",
    });
    const user = await openCacheSection(
      makeBackend({ cacheUsage, cacheClearExtraction }),
    );
    await screen.findByTestId("cache-usage-extraction");

    await user.click(
      screen.getByRole("button", { name: "清理提取/缩略图缓存" }),
    );
    let dialog = screen.getByRole("alertdialog", {
      name: "确认清理提取/缩略图缓存",
    });
    expect(dialog).toHaveTextContent(/不会触碰论文、标注/);
    expect(cacheClearExtraction).not.toHaveBeenCalled();

    await user.click(within(dialog).getByRole("button", { name: "取消" }));
    expect(cacheClearExtraction).not.toHaveBeenCalled();

    await user.click(
      screen.getByRole("button", { name: "清理提取/缩略图缓存" }),
    );
    dialog = screen.getByRole("alertdialog", {
      name: "确认清理提取/缩略图缓存",
    });
    await user.click(
      within(dialog).getByRole("button", {
        name: "确认清理提取/缩略图缓存",
      }),
    );
    await waitFor(() =>
      expect(cacheClearExtraction).toHaveBeenCalledTimes(1),
    );
    expect(
      await screen.findByText(
        /已清理提取\/缩略图缓存：2 个文件，释放 420 B/,
      ),
    ).toBeInTheDocument();
    await waitFor(() => expect(cacheUsage).toHaveBeenCalledTimes(2));
    expect(screen.getByTestId("cache-usage-extraction")).toHaveTextContent(
      "0 B",
    );
  });

  it("requires secondary confirmation before clearing translation cache and keeps snapshot messaging explicit", async () => {
    const refreshed = {
      ...initialUsage,
      translationEntryCount: 0,
      translationEstimatedBytes: 0,
    };
    const cacheUsage = vi
      .fn()
      .mockResolvedValueOnce(initialUsage)
      .mockResolvedValueOnce(refreshed);
    const cacheClearTranslation = vi.fn().mockResolvedValue({
      deletedEntries: 2,
      message: "已清除翻译缓存",
    });
    const user = await openCacheSection(
      makeBackend({ cacheUsage, cacheClearTranslation }),
    );
    await screen.findByTestId("cache-usage-translation");

    await user.click(screen.getByRole("button", { name: "清除翻译缓存" }));
    const dialog = screen.getByRole("alertdialog", {
      name: "确认清除翻译缓存",
    });
    expect(dialog).toHaveTextContent(/Translation Entries/);
    expect(dialog).toHaveTextContent(/译文快照不受影响/);
    expect(dialog).toHaveTextContent(
      /不会触碰论文、标注、Highlight Note、AI 摘录、阅读进度与设置/,
    );

    const confirm = within(dialog).getByRole("button", {
      name: "确认清除翻译缓存",
    });
    expect(confirm).toBeDisabled();
    expect(cacheClearTranslation).not.toHaveBeenCalled();

    await user.click(
      within(dialog).getByRole("checkbox", {
        name: /我确认清除全部翻译缓存/,
      }),
    );
    expect(confirm).toBeEnabled();
    await user.click(confirm);

    await waitFor(() =>
      expect(cacheClearTranslation).toHaveBeenCalledTimes(1),
    );
    expect(
      await screen.findByText(
        /已清除翻译缓存：2 条 Translation Entries；Highlight 译文快照不受影响/,
      ),
    ).toBeInTheDocument();
    await waitFor(() => expect(cacheUsage).toHaveBeenCalledTimes(2));
    expect(screen.getByTestId("cache-usage-translation")).toHaveTextContent(
      "0 条 Translation Entries",
    );
  });

  it("clears AI history after confirmation, cancels in-progress requests, and keeps saved AI excerpts", async () => {
    const refreshed = {
      ...initialUsage,
      aiThreadCount: 0,
      aiMessageCount: 0,
      aiHistoryEstimatedBytes: 0,
    };
    const cacheUsage = vi
      .fn()
      .mockResolvedValueOnce(initialUsage)
      .mockResolvedValueOnce(refreshed);
    const cacheClearAiHistory = vi.fn().mockResolvedValue({
      deletedThreads: 1,
      deletedMessages: 2,
      cancelledRequests: 2,
      preservedExcerpts: 1,
      message: "已清除 AI 历史",
    });
    const user = await openCacheSection(
      makeBackend({ cacheUsage, cacheClearAiHistory }),
    );
    await screen.findByTestId("cache-usage-ai");

    await user.click(screen.getByRole("button", { name: "清除 AI 历史" }));
    const dialog = screen.getByRole("alertdialog", {
      name: "确认清除 AI 历史",
    });
    expect(dialog).toHaveTextContent(/AI Threads/);
    expect(dialog).toHaveTextContent(/Messages/);
    expect(dialog).toHaveTextContent(/取消.*进行中的 AI 请求/);
    expect(dialog).toHaveTextContent(/保留.*AI Excerpts/);

    await user.click(
      within(dialog).getByRole("button", { name: "确认清除 AI 历史" }),
    );
    await waitFor(() => expect(cacheClearAiHistory).toHaveBeenCalledTimes(1));
    expect(
      await screen.findByText(
        /已清除 AI 历史：1 个 AI Threads、2 条 Messages/,
      ),
    ).toBeInTheDocument();
    expect(screen.getByText(/已取消 2 个进行中的 AI 请求/)).toBeInTheDocument();
    expect(screen.getByText(/保留 1 条 AI Excerpts/)).toBeInTheDocument();
    await waitFor(() => expect(cacheUsage).toHaveBeenCalledTimes(2));
    expect(screen.getByTestId("cache-usage-ai")).toHaveTextContent(
      "0 个 AI Threads",
    );
  });

  it("shows in-progress status and categorized failure feedback for cache cleanup", async () => {
    let rejectCleanup: (error: unknown) => void = () => {};
    const cacheClearTranslation = vi.fn(
      () =>
        new Promise<never>((_resolve, reject) => {
          rejectCleanup = reject;
        }),
    );
    const cacheUsage = vi.fn().mockResolvedValue(initialUsage);
    const user = await openCacheSection(
      makeBackend({ cacheUsage, cacheClearTranslation }),
    );
    await screen.findByTestId("cache-usage-translation");

    await user.click(screen.getByRole("button", { name: "清除翻译缓存" }));
    const dialog = screen.getByRole("alertdialog", {
      name: "确认清除翻译缓存",
    });
    await user.click(
      within(dialog).getByRole("checkbox", {
        name: /我确认清除全部翻译缓存/,
      }),
    );
    await user.click(
      within(dialog).getByRole("button", { name: "确认清除翻译缓存" }),
    );
    expect(
      await screen.findByText("正在清除翻译缓存…"),
    ).toHaveAttribute("role", "status");

    rejectCleanup({
      kind: "io",
      message: "无法清除翻译缓存: Permission denied",
    });
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent(
      /清除翻译缓存失败：无法清除翻译缓存: Permission denied/,
    );
    expect(alert).toHaveTextContent(/错误类型：io/);
  });
});
