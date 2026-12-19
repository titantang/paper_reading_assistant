import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  makeBackend,
  makeGeneralSettings,
  makeOnboardingState,
  makeSnapshot,
} from "../../test/backendFixtures";
import { useLibraryStore } from "../library/libraryStore";
import { useObsidianStore } from "../obsidian/obsidianStore";
import { useOnboardingStore } from "../onboarding/onboardingStore";
import { useNavigationStore } from "./navigationStore";
import { SettingsView } from "./SettingsView";
import { useSettingsStore } from "./settingsStore";
import type {
  BackupExportResult,
  BackupRestorePreview,
  BackupRestoreResult,
  BackupSummaryCounts,
} from "./types";

function resetStores() {
  useLibraryStore.getState().reset();
  useNavigationStore.getState().reset();
  useSettingsStore.getState().reset();
  useObsidianStore.getState().reset();
  useOnboardingStore.getState().reset();
}

const counts: BackupSummaryCounts = {
  papers: 3,
  paperFiles: 3,
  readingProgress: 2,
  highlights: 12,
  highlightNotes: 4,
  aiThreads: 2,
  aiMessages: 5,
  aiExcerpts: 6,
  translationEntries: 9,
  paperNotes: 3,
  settings: 4,
};

function makeExportResult(
  overrides: Partial<BackupExportResult> = {},
): BackupExportResult {
  return {
    path: "/Users/test/Downloads/paper-reading-assistant-backup-20261219-120000.zip",
    fileName: "paper-reading-assistant-backup-20261219-120000.zip",
    byteSize: 2048,
    createdAt: "2026-12-19T12:00:00.000Z",
    appVersion: "0.1.0",
    schemaVersion: 1,
    counts,
    message: "备份已导出",
    ...overrides,
  };
}

function makePreview(
  overrides: Partial<BackupRestorePreview> = {},
): BackupRestorePreview {
  return {
    stagingId: "0193b1a0-0000-7000-8000-00000000a001",
    sourcePath: "/Users/test/backup.zip",
    archiveBytes: 2048,
    formatVersion: 1,
    appVersion: "0.1.0",
    schemaVersion: 1,
    createdAt: "2026-12-18T08:30:00.000Z",
    counts,
    ...overrides,
  };
}

function makeRestoreResult(
  overrides: Partial<BackupRestoreResult> = {},
): BackupRestoreResult {
  return {
    stagingId: "0193b1a0-0000-7000-8000-00000000a001",
    appVersion: "0.1.0",
    schemaVersion: 1,
    createdAt: "2026-12-18T08:30:00.000Z",
    restoredAt: "2026-12-19T12:05:00.000Z",
    counts,
    message: "已从备份恢复本地文库与设置",
    ...overrides,
  };
}

async function openBackupSection(backend = makeBackend()) {
  const user = userEvent.setup();
  useNavigationStore.getState().openSettings("providers");
  render(<SettingsView backend={backend} />);
  await screen.findByRole("heading", { name: "供应商与模型", level: 2 });
  await user.click(screen.getByRole("button", { name: "备份与恢复" }));
  await screen.findByRole("heading", { name: "备份与恢复", level: 2 });
  return user;
}

describe("Backup & restore settings", () => {
  beforeEach(resetStores);

  it("exports via native save dialog with progress and shows full path plus reveal in Finder", async () => {
    const backupPickExportPath = vi
      .fn()
      .mockResolvedValue(
        "/Users/test/Downloads/paper-reading-assistant-backup-20261219-120000.zip",
      );
    const deferredExport: { resolve?: (result: BackupExportResult) => void } = {};
    const backupExport = vi.fn(
      (_destination: string, onProgress: (event: { stage: string; message: string }) => void) => {
        onProgress({ stage: "archiving", message: "正在打包文库 PDF（1/1）" });
        return new Promise<BackupExportResult>((resolve) => {
          deferredExport.resolve = resolve;
        });
      },
    );
    const backupRevealInFinder = vi.fn().mockResolvedValue(undefined);
    const user = await openBackupSection(
      makeBackend({ backupPickExportPath, backupExport, backupRevealInFinder }),
    );

    await user.click(screen.getByRole("button", { name: "导出备份" }));
    await waitFor(() => expect(backupExport).toHaveBeenCalledTimes(1));
    expect(backupPickExportPath).toHaveBeenCalledTimes(1);
    expect(backupExport.mock.calls[0][0]).toBe(
      "/Users/test/Downloads/paper-reading-assistant-backup-20261219-120000.zip",
    );
    expect(await screen.findByText("正在打包文库 PDF（1/1）")).toBeInTheDocument();

    deferredExport.resolve?.(makeExportResult());
    expect(
      await screen.findByText(
        "/Users/test/Downloads/paper-reading-assistant-backup-20261219-120000.zip",
      ),
    ).toBeInTheDocument();
    expect(screen.getByText(/2\.0 KB/)).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "在访达中显示" }));
    await waitFor(() =>
      expect(backupRevealInFinder).toHaveBeenCalledWith(
        "/Users/test/Downloads/paper-reading-assistant-backup-20261219-120000.zip",
      ),
    );
  });

  it("shows classified export failure and retries the same destination without reopening the dialog", async () => {
    const backupPickExportPath = vi.fn().mockResolvedValue("/tmp/retry.zip");
    const backupExport = vi
      .fn()
      .mockRejectedValueOnce({ kind: "io", message: "磁盘已满" })
      .mockResolvedValueOnce(makeExportResult({ path: "/tmp/retry.zip", fileName: "retry.zip" }));
    const user = await openBackupSection(
      makeBackend({ backupPickExportPath, backupExport }),
    );

    await user.click(screen.getByRole("button", { name: "导出备份" }));
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("磁盘已满");
    expect(alert).toHaveTextContent(/io/);

    await user.click(screen.getByRole("button", { name: "重试" }));
    await waitFor(() => expect(backupExport).toHaveBeenCalledTimes(2));
    expect(backupExport.mock.calls[1][0]).toBe("/tmp/retry.zip");
    expect(backupPickExportPath).toHaveBeenCalledTimes(1);
    expect(await screen.findByText("/tmp/retry.zip")).toBeInTheDocument();
  });

  it("prepares restore, shows summary, requires destructive checkbox, supports cancel cleanup, and returns to Library on success", async () => {
    const backupPickRestoreZip = vi.fn().mockResolvedValue("/Users/test/backup.zip");
    const backupPrepareRestore = vi.fn().mockResolvedValue(makePreview());
    const backupCancelRestore = vi.fn().mockResolvedValue(undefined);
    const backupApplyRestore = vi.fn().mockResolvedValue(makeRestoreResult());
    const listLibrary = vi.fn().mockResolvedValue({ papers: [] });
    const user = await openBackupSection(
      makeBackend({
        backupPickRestoreZip,
        backupPrepareRestore,
        backupCancelRestore,
        backupApplyRestore,
        listLibrary,
      }),
    );

    // Copy explicitly documents replacement scope, vault safety, Keychain, and sync rematch.
    const copy = screen.getByTestId("backup-privacy-copy");
    expect(copy).toHaveTextContent(/替换本地文库与全部设置/);
    expect(copy).toHaveTextContent(/Obsidian 路径、Provider 配置、隐私确认/);
    expect(copy).toHaveTextContent(/Obsidian vault 不会被触碰/);
    expect(copy).toHaveTextContent(/Keychain API 密钥/);
    expect(copy).toHaveTextContent(/paper_id/);

    await user.click(screen.getByRole("button", { name: "从备份恢复" }));
    const dialog = await screen.findByRole("alertdialog", {
      name: "确认从备份恢复",
    });
    expect(backupPrepareRestore).toHaveBeenCalledWith("/Users/test/backup.zip");
    const summary = within(dialog).getByTestId("restore-summary");
    expect(summary).toHaveTextContent("2026-12-18T08:30:00.000Z");
    expect(summary).toHaveTextContent("0.1.0");
    expect(summary).toHaveTextContent("schema 版本");
    expect(summary).toHaveTextContent("1");
    expect(summary).toHaveTextContent("论文");
    expect(summary).toHaveTextContent("3");
    expect(summary).toHaveTextContent("高亮");
    expect(summary).toHaveTextContent("12");
    expect(summary).toHaveTextContent("笔记");
    expect(summary).toHaveTextContent("4");
    expect(summary).toHaveTextContent("AI 摘录");
    expect(summary).toHaveTextContent("6");
    expect(summary).toHaveTextContent("2.0 KB");
    expect(dialog).toHaveTextContent(/我了解将替换当前本地文库与设置/);

    const replace = within(dialog).getByRole("button", { name: "替换当前文库" });
    expect(replace).toBeDisabled();
    expect(backupApplyRestore).not.toHaveBeenCalled();

    const checkbox = within(dialog).getByRole("checkbox", {
      name: "我了解将替换当前本地文库与设置",
    });
    await user.click(checkbox);
    expect(replace).toBeEnabled();

    await user.click(within(dialog).getByRole("button", { name: "取消" }));
    await waitFor(() =>
      expect(backupCancelRestore).toHaveBeenCalledWith(
        "0193b1a0-0000-7000-8000-00000000a001",
      ),
    );
    expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();

    // Re-open and confirm the restore.
    await user.click(screen.getByRole("button", { name: "从备份恢复" }));
    const dialog2 = await screen.findByRole("alertdialog", {
      name: "确认从备份恢复",
    });
    await user.click(
      within(dialog2).getByRole("checkbox", {
        name: "我了解将替换当前本地文库与设置",
      }),
    );
    await user.click(
      within(dialog2).getByRole("button", { name: "替换当前文库" }),
    );
    await waitFor(() =>
      expect(backupApplyRestore).toHaveBeenCalledWith(
        "0193b1a0-0000-7000-8000-00000000a001",
        true,
      ),
    );
    await waitFor(() => {
      expect(useNavigationStore.getState().view).toBe("library");
    });
    expect(useLibraryStore.getState().notice).toContain("已从备份恢复");
    expect(useLibraryStore.getState().notice).toContain("3 篇论文");
    await waitFor(() => expect(listLibrary).toHaveBeenCalled());
  });

  it("reloads restored general, onboarding, provider, and Obsidian state before returning to Library", async () => {
    const user = userEvent.setup();
    const restoredGeneral = makeGeneralSettings({
      targetLanguage: "ja",
      explanationLanguage: "en",
      customInstructions: "恢复后的指令",
      autoTranslateCurrentPage: true,
    });
    const restoredSnapshot = makeSnapshot();
    restoredSnapshot.providers[0] = {
      ...restoredSnapshot.providers[0],
      label: "Restored OpenAI",
    };
    const settingsGetGeneral = vi.fn().mockResolvedValue(restoredGeneral);
    const settingsGetOnboarding = vi
      .fn()
      .mockResolvedValue(makeOnboardingState({ wizardCompleted: true }));
    const providersSnapshot = vi.fn().mockResolvedValue(restoredSnapshot);
    const obsidianSettingsGet = vi.fn().mockResolvedValue({
      vaultRoot: "/tmp/restored-vault",
      vaultName: "restored-vault",
      noteFolder: "Papers",
      registeredVaults: [],
      validation: {
        status: "valid",
        ok: true,
        message: "Vault 与目标文件夹有效",
        icon: "check",
        canonicalVaultRoot: "/tmp/restored-vault",
        vaultName: "restored-vault",
        folderExists: true,
        sampleNotePath: "Papers/sample.md",
      },
      templateOptions: {
        titleLanguage: "zh",
        includeTranslationSnapshot: true,
        extraTags: ["paper-reading"],
      },
      linkedNoteCount: 0,
      globalSync: {
        status: "pending",
        linkedNoteCount: 0,
        syncedCount: 0,
        pendingCount: 0,
        errorCount: 0,
        conflictCount: 0,
        pausedDeletedCount: 0,
        lastSyncedAt: null,
        errorMessage: null,
        primaryPaperId: null,
        primaryNoteRelativePath: null,
        canOpenInObsidian: false,
        needsFolderCreation: false,
      },
      configured: true,
    });
    const backend = makeBackend({
      backupPickRestoreZip: vi.fn().mockResolvedValue("/Users/test/backup.zip"),
      backupPrepareRestore: vi.fn().mockResolvedValue(makePreview()),
      backupApplyRestore: vi.fn().mockResolvedValue(makeRestoreResult()),
      listLibrary: vi.fn().mockResolvedValue({ papers: [] }),
      settingsGetGeneral,
      settingsGetOnboarding,
      providersSnapshot,
      obsidianSettingsGet,
    });
    await openBackupSection(backend);

    await user.click(screen.getByRole("button", { name: "从备份恢复" }));
    const dialog = await screen.findByRole("alertdialog", {
      name: "确认从备份恢复",
    });
    await user.click(
      within(dialog).getByRole("checkbox", {
        name: "我了解将替换当前本地文库与设置",
      }),
    );
    await user.click(
      within(dialog).getByRole("button", { name: "替换当前文库" }),
    );
    await waitFor(() => {
      expect(useNavigationStore.getState().view).toBe("library");
    });
    expect(settingsGetGeneral.mock.calls.length).toBeGreaterThanOrEqual(2);
    expect(settingsGetOnboarding.mock.calls.length).toBeGreaterThanOrEqual(1);
    expect(providersSnapshot.mock.calls.length).toBeGreaterThanOrEqual(2);
    expect(obsidianSettingsGet).toHaveBeenCalledWith();
    const settings = useSettingsStore.getState();
    expect(settings.general?.targetLanguage).toBe("ja");
    expect(settings.general?.explanationLanguage).toBe("en");
    expect(settings.general?.customInstructions).toBe("恢复后的指令");
    expect(settings.general?.autoTranslateCurrentPage).toBe(true);
    expect(settings.snapshot?.providers[0].label).toBe("Restored OpenAI");
    expect(useOnboardingStore.getState().wizardCompleted).toBe(true);
    expect(useObsidianStore.getState().settings?.vaultName).toBe(
      "restored-vault",
    );
  });

  it("rejects an invalid backup with a classified reason, leaves dialog closed, and allows retry", async () => {
    const backupPickRestoreZip = vi.fn().mockResolvedValue("/Users/test/bad.zip");
    const backupPrepareRestore = vi
      .fn()
      .mockRejectedValueOnce({
        kind: "backup_invalid",
        message: "备份清单 manifest.json 损坏或无法解析",
      })
      .mockResolvedValueOnce(makePreview());
    const user = await openBackupSection(
      makeBackend({ backupPickRestoreZip, backupPrepareRestore }),
    );

    await user.click(screen.getByRole("button", { name: "从备份恢复" }));
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("备份清单 manifest.json 损坏或无法解析");
    expect(alert).toHaveTextContent(/backup_invalid/);
    expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "重试" }));
    await waitFor(() => expect(backupPrepareRestore).toHaveBeenCalledTimes(2));
    expect(backupPrepareRestore.mock.calls[1][0]).toBe("/Users/test/bad.zip");
    expect(
      await screen.findByRole("alertdialog", { name: "确认从备份恢复" }),
    ).toBeInTheDocument();
  });

  it("keeps the current library untouched message visible when restore application fails", async () => {
    const backupApplyRestore = vi.fn().mockRejectedValue({
      kind: "io",
      message: "injected fault: restore replacement failed during atomic swap",
    });
    const user = await openBackupSection(
      makeBackend({
        backupPickRestoreZip: vi.fn().mockResolvedValue("/Users/test/backup.zip"),
        backupPrepareRestore: vi.fn().mockResolvedValue(makePreview()),
        backupApplyRestore,
      }),
    );

    await user.click(screen.getByRole("button", { name: "从备份恢复" }));
    const dialog = await screen.findByRole("alertdialog", {
      name: "确认从备份恢复",
    });
    await user.click(
      within(dialog).getByRole("checkbox", {
        name: "我了解将替换当前本地文库与设置",
      }),
    );
    await user.click(
      within(dialog).getByRole("button", { name: "替换当前文库" }),
    );
    const alert = await within(dialog).findByRole("alert");
    expect(alert).toHaveTextContent(/restore replacement failed/);
    expect(alert).toHaveTextContent(/io/);
    expect(alert).toHaveTextContent(/当前文库/);
    expect(screen.getByRole("alertdialog", { name: "确认从备份恢复" })).toBeInTheDocument();
    expect(useNavigationStore.getState().view).toBe("settings");
  });
});
