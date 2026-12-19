import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  makeBackend,
  makeObsidianGlobalSyncStatus,
  makeObsidianNoteStatus,
  makeObsidianSettingsSnapshot,
  makeObsidianValidation,
  makeSnapshot,
} from "../../test/backendFixtures";
import { useLibraryStore } from "../library/libraryStore";
import { useNavigationStore } from "../settings/navigationStore";
import { SettingsView } from "../settings/SettingsView";
import { useSettingsStore } from "../settings/settingsStore";
import { ObsidianSection } from "./ObsidianSection";
import { SyncStatusCapsule } from "./SyncStatusCapsule";
import { useObsidianStore } from "./obsidianStore";
import type { ObsidianTemplateOptionsUpdateInput } from "./types";

const PAPER_ID = "0193b1a0-0000-7000-8000-000000000001";

function resetStores() {
  useLibraryStore.getState().reset();
  useNavigationStore.getState().reset();
  useSettingsStore.getState().reset();
  useObsidianStore.getState().reset();
}

describe("Obsidian settings section", () => {
  beforeEach(resetStores);

  it("prefills titan vault and 3.Resources/Papers, shows validation with icon, and confirms vault/folder switches with explanation before saving", async () => {
    const user = userEvent.setup();
    const validateSettings = vi.fn(async (input) =>
      input.noteFolder.includes("..")
        ? makeObsidianValidation({
            status: "invalid",
            ok: false,
            message: "目标文件夹不能包含 .. 路径片段",
            icon: "error",
            sampleNotePath: null,
          })
        : makeObsidianValidation(),
    );
    const updateSettings = vi.fn(async (input) =>
      makeObsidianSettingsSnapshot({
        vaultRoot: input.vaultRoot,
        vaultName:
          input.vaultRoot.split("/").filter(Boolean).pop() ?? "Obsidian",
        noteFolder: input.noteFolder,
        validation: makeObsidianValidation(),
      }),
    );
    const pickVault = vi
      .fn()
      .mockResolvedValue("/Users/titan/Library/Mobile Documents/iCloud~md~obsidian/Documents/OtherVault");
    const backend = makeBackend({
      obsidianValidateSettings: validateSettings,
      obsidianSettingsUpdate: updateSettings,
      obsidianPickVault: pickVault,
    });
    useNavigationStore.getState().openSettings("obsidian");
    render(<SettingsView backend={backend} />);
    await screen.findByRole("heading", { name: "Obsidian", level: 2 });

    const vaultSelect = screen.getByLabelText("已注册的 Obsidian 库");
    expect(vaultSelect).toHaveValue(
      "/Users/titan/Library/Mobile Documents/iCloud~md~obsidian/Documents/titan",
    );
    expect(screen.getByLabelText("相对笔记文件夹")).toHaveValue(
      "3.Resources/Papers",
    );
    const validationBox = await screen.findByText(/Vault 与目标文件夹有效/);
    expect(validationBox).toBeInTheDocument();
    expect(validationBox.closest(".obsidian-validation")).toHaveAttribute(
      "data-status",
      "valid",
    );
    expect(screen.getByText("3.Resources/Papers/2026 - Chen - Paper Title.md")).toBeInTheDocument();

    const folderInput = screen.getByLabelText("相对笔记文件夹");
    await user.clear(folderInput);
    await user.type(folderInput, "../escape");
    await waitFor(() =>
      expect(validateSettings).toHaveBeenCalledWith(
        expect.objectContaining({ noteFolder: "../escape" }),
      ),
    );
    expect(
      await screen.findByText("目标文件夹不能包含 .. 路径片段"),
    ).toBeInTheDocument();
    expect(updateSettings).not.toHaveBeenCalled();

    await user.clear(folderInput);
    await user.type(folderInput, "3.Resources/Notes");
    const switchDialog = await screen.findByRole("alertdialog", {
      name: "确认切换 Vault 或目标文件夹",
    });
    expect(switchDialog).toHaveTextContent("paper_id");
    expect(switchDialog).toHaveTextContent("不会移动或删除");
    expect(updateSettings).not.toHaveBeenCalled();
    await user.click(
      within(switchDialog).getByRole("button", { name: "确认切换" }),
    );
    await waitFor(() =>
      expect(updateSettings).toHaveBeenCalledWith({
        vaultRoot:
          "/Users/titan/Library/Mobile Documents/iCloud~md~obsidian/Documents/titan",
        noteFolder: "3.Resources/Notes",
      }),
    );
    expect(await screen.findByText("已保存")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "选择其他文件夹…" }));
    await waitFor(() => expect(pickVault).toHaveBeenCalled());
    const vaultDialog = await screen.findByRole("alertdialog", {
      name: "确认切换 Vault 或目标文件夹",
    });
    // Cancelling leaves the saved vault untouched.
    await user.click(within(vaultDialog).getByRole("button", { name: "取消" }));
    expect(updateSettings).not.toHaveBeenCalledWith(
      expect.objectContaining({
        vaultRoot:
          "/Users/titan/Library/Mobile Documents/iCloud~md~obsidian/Documents/OtherVault",
      }),
    );
    expect(
      screen.queryByRole("alertdialog", {
        name: "确认切换 Vault 或目标文件夹",
      }),
    ).not.toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "选择其他文件夹…" }));
    const vaultDialog2 = await screen.findByRole("alertdialog", {
      name: "确认切换 Vault 或目标文件夹",
    });
    await user.click(
      within(vaultDialog2).getByRole("button", { name: "确认切换" }),
    );
    await waitFor(() =>
      expect(updateSettings).toHaveBeenCalledWith({
        vaultRoot:
          "/Users/titan/Library/Mobile Documents/iCloud~md~obsidian/Documents/OtherVault",
        noteFolder: "3.Resources/Notes",
      }),
    );
  });

  it("shows global sync status with text+icon and exposes immediate sync / open in Obsidian actions", async () => {
    const user = userEvent.setup();
    const conflictSync = makeObsidianGlobalSyncStatus({
      status: "conflict",
      linkedNoteCount: 2,
      syncedCount: 1,
      conflictCount: 1,
      errorMessage: "笔记在 Obsidian 中被外部修改",
      primaryPaperId: PAPER_ID,
      primaryNoteRelativePath: "3.Resources/Papers/Note.md",
      canOpenInObsidian: true,
      lastSyncedAt: "2026-12-19T10:30:00.000Z",
    });
    const syncedAfter = makeObsidianGlobalSyncStatus({
      status: "synced",
      linkedNoteCount: 2,
      syncedCount: 2,
      primaryPaperId: PAPER_ID,
      primaryNoteRelativePath: "3.Resources/Papers/Note.md",
      canOpenInObsidian: true,
      lastSyncedAt: "2026-12-19T10:35:00.000Z",
    });
    const obsidianSyncAll = vi.fn().mockResolvedValue(syncedAfter);
    const obsidianOpenNote = vi.fn().mockResolvedValue({
      url: "obsidian://open?vault=titan&file=3.Resources%2FPapers%2FNote.md",
      opened: true,
    });
    const backend = makeBackend({
      obsidianSettingsGet: vi.fn().mockResolvedValue(
        makeObsidianSettingsSnapshot({
          linkedNoteCount: 2,
          globalSync: conflictSync,
        }),
      ),
      obsidianSyncAll,
      obsidianOpenNote,
    });
    useNavigationStore.getState().openSettings("obsidian");
    render(<ObsidianSection backend={backend} />);
    await screen.findByRole("heading", { name: "Obsidian", level: 2 });
    const globalSync = await screen.findByTestId("obsidian-global-sync");
    expect(globalSync).toHaveTextContent("全局同步状态：冲突");
    expect(globalSync).toHaveTextContent("已链接 2 篇");
    expect(globalSync).toHaveTextContent("笔记在 Obsidian 中被外部修改");
    const icon = globalSync.querySelector(".sync-pill-icon");
    expect(icon).toHaveAttribute("aria-hidden", "true");
    expect(icon?.textContent).toBe("⚠");

    await user.click(within(globalSync).getByRole("button", { name: "立即同步" }));
    await waitFor(() => expect(obsidianSyncAll).toHaveBeenCalledWith(false));
    await within(globalSync).findByText(/已同步：已同步 2 篇/);
    await waitFor(() =>
      expect(globalSync).toHaveTextContent("全局同步状态：已同步"),
    );
    await user.click(
      within(globalSync).getByRole("button", { name: "在 Obsidian 中打开" }),
    );
    await waitFor(() => expect(obsidianOpenNote).toHaveBeenCalledWith(PAPER_ID));
    await within(globalSync).findByText(/已在 Obsidian 中打开/);
  });

  it("renders the Obsidian section inside Settings without the placeholder text", async () => {
    resetStores();
    useNavigationStore.getState().openSettings("obsidian");
    render(<ObsidianSection backend={makeBackend()} />);
    expect(
      await screen.findByRole("heading", { name: "Obsidian", level: 2 }),
    ).toBeInTheDocument();
    expect(
      screen.queryByText("Obsidian分区将在后续票中完成。"),
    ).not.toBeInTheDocument();
  });
});

describe("Obsidian reader sync status capsule", () => {
  beforeEach(resetStores);

  it("shows text+icon status, details with vault/folder/path/time, and manual sync/open actions", async () => {
    const user = userEvent.setup();
    const syncStatus = vi
      .fn()
      .mockResolvedValue(makeObsidianNoteStatus());
    const syncNow = vi
      .fn()
      .mockResolvedValue(makeObsidianNoteStatus());
    const openNote = vi.fn().mockResolvedValue({
      url: "obsidian://open?vault=titan&file=3.Resources%2FPapers%2Fnote.md",
      opened: true,
    });
    const backend = makeBackend({
      obsidianSyncStatus: syncStatus,
      obsidianSyncNow: syncNow,
      obsidianOpenNote: openNote,
    });
    render(<SyncStatusCapsule backend={backend} paperId={PAPER_ID} />);
    const pill = await screen.findByRole("button", {
      name: "Obsidian 同步状态：已同步",
    });
    expect(within(pill).getByText("已同步")).toBeInTheDocument();
    expect(pill.querySelector(".sync-pill-icon")).toHaveAttribute(
      "aria-hidden",
      "true",
    );

    await user.click(pill);
    const dialog = screen.getByRole("dialog", { name: "Obsidian 同步详情" });
    expect(within(dialog).getByText("titan")).toBeInTheDocument();
    expect(within(dialog).getByText("3.Resources/Papers")).toBeInTheDocument();
    expect(
      within(dialog).getByText("3.Resources/Papers/2026 - Chen - Paper Title.md"),
    ).toBeInTheDocument();
    expect(
      within(dialog).getByText("2026-12-19T10:30:00.000Z"),
    ).toBeInTheDocument();

    await user.click(within(dialog).getByRole("button", { name: "立即同步" }));
    await waitFor(() =>
      expect(syncNow).toHaveBeenCalledWith(PAPER_ID, false),
    );

    await user.click(
      within(dialog).getByRole("button", { name: "在 Obsidian 中打开" }),
    );
    await waitFor(() => expect(openNote).toHaveBeenCalledWith(PAPER_ID));
  });

  it("requires explicit confirmation before creating a missing target folder", async () => {
    const user = userEvent.setup();
    const syncStatus = vi.fn().mockResolvedValue(
      makeObsidianNoteStatus({
        status: "error",
        errorMessage:
          "目标文件夹尚不存在：3.Resources/Papers；首次写入前会请求确认后创建",
        needsFolderCreation: true,
        canOpenInObsidian: false,
      }),
    );
    const syncNow = vi.fn().mockResolvedValue(makeObsidianNoteStatus());
    const backend = makeBackend({
      obsidianSyncStatus: syncStatus,
      obsidianSyncNow: syncNow,
    });
    render(<SyncStatusCapsule backend={backend} paperId={PAPER_ID} />);
    const pill = await screen.findByRole("button", {
      name: "Obsidian 同步状态：失败",
    });
    await user.click(pill);
    const dialog = screen.getByRole("dialog", { name: "Obsidian 同步详情" });
    expect(
      within(dialog).getByText(/目标文件夹尚不存在/),
    ).toBeInTheDocument();
    await user.click(
      within(dialog).getByRole("button", { name: "创建文件夹…" }),
    );
    const confirm = within(dialog).getByRole("alertdialog", {
      name: "确认创建目标文件夹",
    });
    expect(syncNow).not.toHaveBeenCalled();
    await user.click(
      within(confirm).getByRole("button", { name: "确认创建并同步" }),
    );
    await waitFor(() =>
      expect(syncNow).toHaveBeenCalledWith(PAPER_ID, true),
    );
    expect(
      await screen.findByRole("button", {
        name: "Obsidian 同步状态：已同步",
      }),
    ).toBeInTheDocument();
  });

  it("pauses on deleted note with prompt and only recreates on explicit user action", async () => {
    const user = userEvent.setup();
    const syncStatus = vi.fn().mockResolvedValue(
      makeObsidianNoteStatus({
        status: "paused_deleted",
        errorMessage: "笔记已删除，已暂停同步；请在确认后显式重新创建",
        canOpenInObsidian: false,
      }),
    );
    const syncNow = vi.fn().mockResolvedValue(
      makeObsidianNoteStatus({ status: "paused_deleted" }),
    );
    const recreateNote = vi
      .fn()
      .mockResolvedValue(makeObsidianNoteStatus());
    const backend = makeBackend({
      obsidianSyncStatus: syncStatus,
      obsidianSyncNow: syncNow,
      obsidianRecreateNote: recreateNote,
    });
    render(<SyncStatusCapsule backend={backend} paperId={PAPER_ID} />);
    const pill = await screen.findByRole("button", {
      name: "Obsidian 同步状态：暂停-笔记已删除",
    });
    await user.click(pill);
    const dialog = screen.getByRole("dialog", { name: "Obsidian 同步详情" });
    expect(within(dialog).getByText("笔记已删除，重新创建？")).toBeInTheDocument();
    expect(recreateNote).not.toHaveBeenCalled();
    await user.click(within(dialog).getByRole("button", { name: "重新创建" }));
    await waitFor(() => expect(recreateNote).toHaveBeenCalledWith(PAPER_ID));
    expect(
      await screen.findByRole("button", {
        name: "Obsidian 同步状态：已同步",
      }),
    ).toBeInTheDocument();
  });

  it("shows conflict status with the three explicit resolution choices and reason without silently overwriting", async () => {
    const user = userEvent.setup();
    const syncStatus = vi.fn().mockResolvedValue(
      makeObsidianNoteStatus({
        status: "conflict",
        errorMessage: "笔记在 Obsidian 中被外部修改，已暂停同步以保护两者内容",
        canOpenInObsidian: true,
      }),
    );
    const backend = makeBackend({ obsidianSyncStatus: syncStatus });
    render(<SyncStatusCapsule backend={backend} paperId={PAPER_ID} />);
    const pill = await screen.findByRole("button", {
      name: "Obsidian 同步状态：冲突",
    });
    await user.click(pill);
    const dialog = screen.getByRole("dialog", { name: "Obsidian 同步详情" });
    expect(
      within(dialog).getAllByText(/外部修改/).length,
    ).toBeGreaterThan(0);
    expect(
      within(dialog).getByText(/不会覆盖你的修改/),
    ).toBeInTheDocument();
    expect(
      within(dialog).getByRole("button", { name: "覆盖 Obsidian 版本" }),
    ).toBeInTheDocument();
    expect(
      within(dialog).getByRole("button", {
        name: "将应用版本另存为冲突副本",
      }),
    ).toBeInTheDocument();
    expect(
      within(dialog).getByRole("button", { name: "暂停并手动合并" }),
    ).toBeInTheDocument();
  });

  it("overwrites the Obsidian version and restores synced status on explicit choice", async () => {
    const user = userEvent.setup();
    const syncStatus = vi.fn().mockResolvedValue(
      makeObsidianNoteStatus({
        status: "conflict",
        errorMessage: "外部修改冲突",
      }),
    );
    const resolveConflict = vi.fn().mockResolvedValue({
      status: makeObsidianNoteStatus({ paperId: PAPER_ID, status: "synced" }),
      resolution: "overwrite_obsidian",
      conflictCopyPath: null,
      message: "已用应用当前版本覆盖 Obsidian 笔记并更新基线，已恢复同步",
    });
    const backend = makeBackend({
      obsidianSyncStatus: syncStatus,
      obsidianConflictResolve: resolveConflict,
    });
    render(<SyncStatusCapsule backend={backend} paperId={PAPER_ID} />);
    await user.click(
      await screen.findByRole("button", {
        name: "Obsidian 同步状态：冲突",
      }),
    );
    const dialog = screen.getByRole("dialog", { name: "Obsidian 同步详情" });
    await user.click(
      within(dialog).getByRole("button", { name: "覆盖 Obsidian 版本" }),
    );
    await waitFor(() =>
      expect(resolveConflict).toHaveBeenCalledWith(
        PAPER_ID,
        "overwrite_obsidian",
      ),
    );
    expect(
      await screen.findByRole("button", {
        name: "Obsidian 同步状态：已同步",
      }),
    ).toBeInTheDocument();
    expect(
      within(dialog).getByText(/已用应用当前版本覆盖/),
    ).toBeInTheDocument();
  });

  it("saves the app version as an untracked conflict copy and shows the copy path", async () => {
    const user = userEvent.setup();
    const syncStatus = vi.fn().mockResolvedValue(
      makeObsidianNoteStatus({ status: "conflict", errorMessage: "外部修改冲突" }),
    );
    const resolveConflict = vi.fn().mockResolvedValue({
      status: makeObsidianNoteStatus({ paperId: PAPER_ID, status: "synced" }),
      resolution: "save_conflict_copy",
      conflictCopyPath:
        "3.Resources/Papers/2026 - Chen - Paper Title (conflict 2026-12-19 1030).md",
      message:
        "已将应用版本另存为冲突副本：3.Resources/Papers/2026 - Chen - Paper Title (conflict 2026-12-19 1030).md，并恢复同步",
    });
    const backend = makeBackend({
      obsidianSyncStatus: syncStatus,
      obsidianConflictResolve: resolveConflict,
    });
    render(<SyncStatusCapsule backend={backend} paperId={PAPER_ID} />);
    await user.click(
      await screen.findByRole("button", {
        name: "Obsidian 同步状态：冲突",
      }),
    );
    const dialog = screen.getByRole("dialog", { name: "Obsidian 同步详情" });
    await user.click(
      within(dialog).getByRole("button", {
        name: "将应用版本另存为冲突副本",
      }),
    );
    await waitFor(() =>
      expect(resolveConflict).toHaveBeenCalledWith(
        PAPER_ID,
        "save_conflict_copy",
      ),
    );
    expect(
      await within(dialog).findByText(/另存为冲突副本.*conflict 2026-12-19 1030/),
    ).toBeInTheDocument();
    expect(
      await screen.findByRole("button", {
        name: "Obsidian 同步状态：已同步",
      }),
    ).toBeInTheDocument();
  });

  it("pauses manual merge, offers recheck and resume, and resumes sync", async () => {
    const user = userEvent.setup();
    const syncStatus = vi.fn().mockResolvedValue(
      makeObsidianNoteStatus({ status: "conflict", errorMessage: "外部修改冲突" }),
    );
    const resolveConflict = vi.fn().mockResolvedValue({
      status: makeObsidianNoteStatus({
        paperId: PAPER_ID,
        status: "conflict",
        errorMessage: "已暂停同步以手动合并",
        manualMergePaused: true,
      }),
      resolution: "pause_manual",
      conflictCopyPath: null,
      message: "已暂停同步以手动合并",
    });
    const recheck = vi.fn().mockResolvedValue(
      makeObsidianNoteStatus({
        paperId: PAPER_ID,
        status: "conflict",
        errorMessage: "重新检查：仍检测到外部修改，已暂停同步",
        manualMergePaused: true,
      }),
    );
    const resume = vi
      .fn()
      .mockResolvedValue(
        makeObsidianNoteStatus({ paperId: PAPER_ID, status: "synced" }),
      );
    const backend = makeBackend({
      obsidianSyncStatus: syncStatus,
      obsidianConflictResolve: resolveConflict,
      obsidianConflictRecheck: recheck,
      obsidianConflictResume: resume,
    });
    render(<SyncStatusCapsule backend={backend} paperId={PAPER_ID} />);
    await user.click(
      await screen.findByRole("button", {
        name: "Obsidian 同步状态：冲突",
      }),
    );
    const dialog = screen.getByRole("dialog", { name: "Obsidian 同步详情" });
    await user.click(
      within(dialog).getByRole("button", { name: "暂停并手动合并" }),
    );
    await waitFor(() =>
      expect(resolveConflict).toHaveBeenCalledWith(PAPER_ID, "pause_manual"),
    );
    expect(
      await within(dialog).findByRole("button", { name: "重新检查" }),
    ).toBeInTheDocument();
    expect(
      within(dialog).getByRole("button", { name: "恢复同步" }),
    ).toBeInTheDocument();

    await user.click(within(dialog).getByRole("button", { name: "重新检查" }));
    await waitFor(() => expect(recheck).toHaveBeenCalledWith(PAPER_ID));
    expect(
      (await within(dialog).findAllByText(/仍检测到外部修改/)).length,
    ).toBeGreaterThan(0);

    await user.click(within(dialog).getByRole("button", { name: "恢复同步" }));
    await waitFor(() => expect(resume).toHaveBeenCalledWith(PAPER_ID));
    expect(
      await screen.findByRole("button", {
        name: "Obsidian 同步状态：已同步",
      }),
    ).toBeInTheDocument();
  });

  it("keeps the deleted note paused when the prompt is cancelled and never recreates automatically", async () => {
    const user = userEvent.setup();
    const syncStatus = vi.fn().mockResolvedValue(
      makeObsidianNoteStatus({
        status: "paused_deleted",
        errorMessage: "笔记已删除，已暂停同步；请在确认后显式重新创建",
        canOpenInObsidian: false,
      }),
    );
    const recreateNote = vi.fn();
    const backend = makeBackend({
      obsidianSyncStatus: syncStatus,
      obsidianRecreateNote: recreateNote,
    });
    render(<SyncStatusCapsule backend={backend} paperId={PAPER_ID} />);
    await user.click(
      await screen.findByRole("button", {
        name: "Obsidian 同步状态：暂停-笔记已删除",
      }),
    );
    const dialog = screen.getByRole("dialog", { name: "Obsidian 同步详情" });
    expect(within(dialog).getByText("笔记已删除，重新创建？")).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "取消" }));
    expect(recreateNote).not.toHaveBeenCalled();
    // Reopening still pauses rather than resurrecting the note.
    await user.click(
      screen.getByRole("button", {
        name: "Obsidian 同步状态：暂停-笔记已删除",
      }),
    );
    expect(
      screen.getByText("笔记已删除，重新创建？"),
    ).toBeInTheDocument();
    expect(recreateNote).not.toHaveBeenCalled();
  });

  it("shows saving status and polls until synced", async () => {
    let calls = 0;
    const syncStatus = vi.fn(async () => {
      calls += 1;
      return makeObsidianNoteStatus({
        status: calls === 1 ? "saving" : "synced",
      });
    });
    const backend = makeBackend({ obsidianSyncStatus: syncStatus });
    render(<SyncStatusCapsule backend={backend} paperId={PAPER_ID} />);
    expect(
      await screen.findByRole("button", { name: "Obsidian 同步状态：保存中" }),
    ).toBeInTheDocument();
    await waitFor(
      () =>
        expect(
          screen.getByRole("button", { name: "Obsidian 同步状态：已同步" }),
        ).toBeInTheDocument(),
      { timeout: 2000 },
    );
  });
});

describe("Obsidian template options", () => {
  beforeEach(resetStores);

  it("shows defaults, read-only preview, tag normalization/validation, restore defaults, and confirms batch re-render with affected count", async () => {
    const user = userEvent.setup();
    const initialSnapshot = makeObsidianSettingsSnapshot({
      linkedNoteCount: 2,
    });
    const updateTemplate = vi.fn(
      async (input: ObsidianTemplateOptionsUpdateInput) => {
      const snapshot = makeObsidianSettingsSnapshot({
        linkedNoteCount: 2,
        templateOptions: {
          ...input.templateOptions,
          extraTags: [
            "paper-reading",
            ...input.templateOptions.extraTags.filter(
              (tag) => tag.toLowerCase() !== "paper-reading",
            ),
          ],
        },
      });
      return {
        settings: snapshot,
        affectedNoteCount: 2,
        rerenderRequested: input.rerenderExisting,
        rerenderedCount: input.rerenderExisting ? 2 : 0,
        skippedConflictCount: 0,
        skippedDeletedCount: 0,
        failedCount: 0,
        message: input.rerenderExisting
          ? "模板选项已保存：已重渲染 2 篇，跳过冲突 0 篇，跳过已删除 0 篇，失败 0 篇"
          : "模板选项已保存，仅对新写入生效；未重渲染已链接笔记",
      };
      },
    );
    const backend = makeBackend({
      obsidianSettingsGet: async () => initialSnapshot,
      obsidianTemplateOptionsUpdate: updateTemplate,
    });
    render(<ObsidianSection backend={backend} />);
    await screen.findByRole("heading", { name: "Obsidian", level: 2 });

    const tagsInput = await screen.findByLabelText("额外标签");
    expect(tagsInput).toHaveValue("paper-reading");
    expect(screen.getByLabelText("包含译文快照")).toBeChecked();
    expect(screen.getByLabelText("标题语言")).toHaveValue("zh");

    const preview = await screen.findByLabelText("模板样例预览");
    expect(preview.tagName).toBe("PRE");
    expect(preview).toHaveTextContent("## 高亮");
    expect(preview).toHaveTextContent("### 第 1 页");
    expect(preview).toHaveTextContent("paper-reading");
    expect(preview).toHaveTextContent("**译文：**");

    // Typing #ml strips # in the request/preview, and the preview updates.
    await user.clear(tagsInput);
    await user.type(tagsInput, "#ml, reading");
    await waitFor(() =>
      expect(
        screen.getByLabelText("模板样例预览"),
      ).toHaveTextContent('"ml"'),
    );
    expect(screen.getByLabelText("模板样例预览")).toHaveTextContent(
      '"reading"',
    );

    await user.selectOptions(screen.getByLabelText("标题语言"), "en");
    await user.click(screen.getByLabelText("包含译文快照"));
    await waitFor(() =>
      expect(screen.getByLabelText("模板样例预览")).toHaveTextContent(
        "## Highlights",
      ),
    );
    const englishPreview = screen.getByLabelText("模板样例预览");
    expect(englishPreview).toHaveTextContent("### Page 1");
    expect(englishPreview).not.toHaveTextContent("**译文：**");

    // Illegal tag characters show inline validation and block saving.
    await user.clear(tagsInput);
    await user.type(tagsInput, "bad tag");
    expect(await screen.findByText(/标签无效/)).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "保存模板选项" }),
    ).toBeDisabled();

    // Restore defaults resets the form and preview.
    await user.click(screen.getByRole("button", { name: "恢复默认选项" }));
    expect(tagsInput).toHaveValue("paper-reading");
    expect(screen.getByLabelText("包含译文快照")).toBeChecked();
    expect(screen.getByLabelText("标题语言")).toHaveValue("zh");
    await waitFor(() =>
      expect(
        screen.queryByText(/标签无效/),
      ).not.toBeInTheDocument(),
    );
    await waitFor(() =>
      expect(screen.getByLabelText("模板样例预览")).toHaveTextContent(
        "## 高亮",
      ),
    );

    await user.clear(tagsInput);
    await user.type(tagsInput, "#ml");
    await waitFor(() =>
      expect(
        screen.getByLabelText("模板样例预览"),
      ).toHaveTextContent('"ml"'),
    );
    await user.click(screen.getByRole("button", { name: "保存模板选项" }));
    const confirm = screen.getByRole("alertdialog", {
      name: "确认保存模板选项",
    });
    expect(confirm).toHaveTextContent("保存模板选项将影响 2 篇已链接笔记");
    expect(updateTemplate).not.toHaveBeenCalled();
    await user.click(
      within(confirm).getByRole("button", { name: "确认并重渲染" }),
    );
    await waitFor(() =>
      expect(updateTemplate).toHaveBeenCalledWith({
        templateOptions: {
          titleLanguage: "zh",
          includeTranslationSnapshot: true,
          extraTags: ["paper-reading", "ml"],
        },
        rerenderExisting: true,
      }),
    );
    expect(
      await screen.findByText(/模板选项已保存：已重渲染 2 篇/),
    ).toBeInTheDocument();
  });

  it("saves template options for new writes only when the batch re-render confirmation is cancelled", async () => {
    const user = userEvent.setup();
    const updateTemplate = vi.fn(
      async (input: ObsidianTemplateOptionsUpdateInput) => ({
        settings: makeObsidianSettingsSnapshot({
          linkedNoteCount: 1,
          templateOptions: {
            ...input.templateOptions,
            extraTags: ["paper-reading"],
          },
        }),
        affectedNoteCount: 1,
        rerenderRequested: input.rerenderExisting,
        rerenderedCount: 0,
        skippedConflictCount: 0,
        skippedDeletedCount: 0,
        failedCount: 0,
        message: "模板选项已保存，仅对新写入生效；未重渲染已链接笔记",
      }),
    );
    const backend = makeBackend({
      obsidianSettingsGet: async () =>
        makeObsidianSettingsSnapshot({ linkedNoteCount: 1 }),
      obsidianTemplateOptionsUpdate: updateTemplate,
    });
    render(<ObsidianSection backend={backend} />);
    await screen.findByRole("heading", { name: "Obsidian", level: 2 });
    await screen.findByLabelText("模板样例预览");
    await user.selectOptions(screen.getByLabelText("标题语言"), "en");
    await waitFor(() =>
      expect(screen.getByLabelText("模板样例预览")).toHaveTextContent(
        "## Highlights",
      ),
    );
    await user.click(screen.getByRole("button", { name: "保存模板选项" }));
    const confirm = screen.getByRole("alertdialog", {
      name: "确认保存模板选项",
    });
    expect(confirm).toHaveTextContent("1 篇已链接笔记");
    await user.click(
      within(confirm).getByRole("button", {
        name: "取消（仅对新写入生效）",
      }),
    );
    await waitFor(() =>
      expect(updateTemplate).toHaveBeenCalledWith({
        templateOptions: {
          titleLanguage: "en",
          includeTranslationSnapshot: true,
          extraTags: ["paper-reading"],
        },
        rerenderExisting: false,
      }),
    );
    expect(
      await screen.findByText(/仅对新写入生效/),
    ).toBeInTheDocument();
  });
});

describe("Obsidian settings snapshot fixtures", () => {
  it("has default titan vault, note folder, and template options", () => {
    const snapshot = makeObsidianSettingsSnapshot();
    expect(snapshot.vaultName).toBe("titan");
    expect(snapshot.noteFolder).toBe("3.Resources/Papers");
    expect(snapshot.templateOptions).toEqual({
      titleLanguage: "zh",
      includeTranslationSnapshot: true,
      extraTags: ["paper-reading"],
    });
    expect(snapshot.linkedNoteCount).toBe(0);
    expect(makeSnapshot()).toBeTruthy();
  });
});
