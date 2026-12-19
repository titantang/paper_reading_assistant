import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  makeBackend,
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

const PAPER_ID = "0193b1a0-0000-7000-8000-000000000001";

function resetStores() {
  useLibraryStore.getState().reset();
  useNavigationStore.getState().reset();
  useSettingsStore.getState().reset();
  useObsidianStore.getState().reset();
}

describe("Obsidian settings section", () => {
  beforeEach(resetStores);

  it("prefills titan vault and 3.Resources/Papers, shows validation with icon, and saves valid folder/vault changes", async () => {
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
    const validationBox = screen.getByText(/Vault 与目标文件夹有效/);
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
    await waitFor(() =>
      expect(updateSettings).toHaveBeenCalledWith({
        vaultRoot:
          "/Users/titan/Library/Mobile Documents/iCloud~md~obsidian/Documents/OtherVault",
        noteFolder: "3.Resources/Notes",
      }),
    );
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

  it("shows conflict status and reason without silently overwriting", async () => {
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

describe("Obsidian settings snapshot fixtures", () => {
  it("has default titan vault and note folder", () => {
    const snapshot = makeObsidianSettingsSnapshot();
    expect(snapshot.vaultName).toBe("titan");
    expect(snapshot.noteFolder).toBe("3.Resources/Papers");
    expect(makeSnapshot()).toBeTruthy();
  });
});
