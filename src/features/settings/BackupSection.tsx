import { useState } from "react";
import type { Backend } from "../../lib/backend";
import { normalizeBackendError, type AppErrorEnvelope } from "../../lib/errors";
import { FocusTrap } from "../../lib/FocusTrap";
import { useLibraryStore } from "../library/libraryStore";
import { useObsidianStore } from "../obsidian/obsidianStore";
import { useOnboardingStore } from "../onboarding/onboardingStore";
import { useNavigationStore } from "./navigationStore";
import { formatBytes } from "./cacheFormat";
import { useSettingsStore } from "./settingsStore";
import type {
  BackupExportResult,
  BackupRestorePreview,
  BackupSummaryCounts,
} from "./types";

type ExportPhase = "idle" | "picking" | "working" | "success" | "error";
type RestorePhase = "idle" | "picking" | "preparing" | "preview" | "applying";

function ErrorBlock({
  error,
  onRetry,
  retryLabel = "重试",
}: {
  error: AppErrorEnvelope;
  onRetry?: () => void;
  retryLabel?: string;
}) {
  return (
    <div className="inline-error" role="alert">
      <p>{error.message}</p>
      <p className="error-kind">
        错误类型：<span>{error.kind}</span>
      </p>
      {onRetry ? (
        <button type="button" onClick={onRetry}>
          {retryLabel}
        </button>
      ) : null}
    </div>
  );
}

function RestoreSummary({
  preview,
  counts,
}: {
  preview: BackupRestorePreview;
  counts: BackupSummaryCounts;
}) {
  return (
    <dl className="backup-summary" data-testid="restore-summary">
      <div>
        <dt>创建时间</dt>
        <dd>{preview.createdAt}</dd>
      </div>
      <div>
        <dt>应用版本</dt>
        <dd>{preview.appVersion}</dd>
      </div>
      <div>
        <dt>schema 版本</dt>
        <dd>{preview.schemaVersion}</dd>
      </div>
      <div>
        <dt>论文</dt>
        <dd>{counts.papers} 篇</dd>
      </div>
      <div>
        <dt>高亮</dt>
        <dd>{counts.highlights} 条</dd>
      </div>
      <div>
        <dt>笔记</dt>
        <dd>{counts.highlightNotes} 条</dd>
      </div>
      <div>
        <dt>AI 摘录</dt>
        <dd>{counts.aiExcerpts} 条</dd>
      </div>
      <div>
        <dt>源包大小</dt>
        <dd>{formatBytes(preview.archiveBytes)}</dd>
      </div>
    </dl>
  );
}

export function BackupSection({ backend }: { backend: Backend }) {
  // Export state
  const [exportPhase, setExportPhase] = useState<ExportPhase>("idle");
  const [exportProgress, setExportProgress] = useState<string | null>(null);
  const [exportResult, setExportResult] = useState<BackupExportResult | null>(
    null,
  );
  const [exportError, setExportError] = useState<AppErrorEnvelope | null>(
    null,
  );
  const [exportDestination, setExportDestination] = useState<string | null>(
    null,
  );
  const [revealError, setRevealError] = useState<AppErrorEnvelope | null>(null);

  // Restore state
  const [restorePhase, setRestorePhase] = useState<RestorePhase>("idle");
  const [restorePreview, setRestorePreview] =
    useState<BackupRestorePreview | null>(null);
  const [restoreProgress, setRestoreProgress] = useState<string | null>(null);
  const [restoreError, setRestoreError] = useState<AppErrorEnvelope | null>(
    null,
  );
  const [restoreConfirmed, setRestoreConfirmed] = useState(false);
  const [lastRestoreZip, setLastRestoreZip] = useState<string | null>(null);

  const exportWorking = exportPhase === "picking" || exportPhase === "working";
  const restoreWorking =
    restorePhase === "picking" ||
    restorePhase === "preparing" ||
    restorePhase === "applying";

  const runExport = async (destination: string) => {
    setExportDestination(destination);
    setExportPhase("working");
    setExportError(null);
    setRevealError(null);
    setExportResult(null);
    setExportProgress("正在准备备份…");
    try {
      const result = await backend.backupExport(destination, (progress) => {
        setExportProgress(progress.message);
      });
      setExportResult(result);
      setExportPhase("success");
      setExportProgress(null);
    } catch (error) {
      setExportError(normalizeBackendError(error));
      setExportPhase("error");
    }
  };

  const handleExport = async () => {
    if (exportWorking) return;
    setExportPhase("picking");
    setExportError(null);
    setRevealError(null);
    setExportResult(null);
    try {
      const destination = await backend.backupPickExportPath();
      if (!destination) {
        setExportPhase("idle");
        return;
      }
      await runExport(destination);
    } catch (error) {
      setExportError(normalizeBackendError(error));
      setExportPhase("error");
    }
  };

  const handleRetryExport = () => {
    if (exportDestination) {
      void runExport(exportDestination);
    } else {
      void handleExport();
    }
  };

  const handleReveal = async () => {
    if (!exportResult) return;
    setRevealError(null);
    try {
      await backend.backupRevealInFinder(exportResult.path);
    } catch (error) {
      setRevealError(normalizeBackendError(error));
    }
  };

  const prepareRestore = async (zipPath: string) => {
    setLastRestoreZip(zipPath);
    setRestorePhase("preparing");
    setRestoreError(null);
    setRestorePreview(null);
    setRestoreConfirmed(false);
    setRestoreProgress("正在完整校验并暂存备份…");
    try {
      const preview = await backend.backupPrepareRestore(zipPath);
      setRestorePreview(preview);
      setRestoreConfirmed(false);
      setRestorePhase("preview");
      setRestoreProgress(null);
    } catch (error) {
      setRestoreError(normalizeBackendError(error));
      setRestorePhase("idle");
      setRestoreProgress(null);
    }
  };

  const handlePickRestore = async () => {
    if (restoreWorking) return;
    setRestorePhase("picking");
    setRestoreError(null);
    try {
      const zipPath = await backend.backupPickRestoreZip();
      if (!zipPath) {
        setRestorePhase("idle");
        return;
      }
      await prepareRestore(zipPath);
    } catch (error) {
      setRestoreError(normalizeBackendError(error));
      setRestorePhase("idle");
    }
  };

  const handleRetryRestore = () => {
    if (lastRestoreZip) {
      void prepareRestore(lastRestoreZip);
    } else {
      void handlePickRestore();
    }
  };

  const handleCancelRestore = async () => {
    if (restoreWorking) return;
    const preview = restorePreview;
    setRestorePreview(null);
    setRestoreConfirmed(false);
    setRestoreError(null);
    setRestorePhase("idle");
    if (preview) {
      try {
        await backend.backupCancelRestore(preview.stagingId);
      } catch {
        // Staging cleanup is best-effort; the current library is untouched.
      }
    }
  };

  const handleApplyRestore = async () => {
    if (!restorePreview || !restoreConfirmed || restoreWorking) return;
    setRestorePhase("applying");
    setRestoreError(null);
    setRestoreProgress("正在替换本地文库与设置…");
    try {
      const result = await backend.backupApplyRestore(
        restorePreview.stagingId,
        true,
      );
      const message = `${result.message}：${result.counts.papers} 篇论文、${result.counts.highlights} 条高亮、${result.counts.highlightNotes} 条笔记、${result.counts.aiExcerpts} 条 AI 摘录`;
      setRestorePreview(null);
      setRestoreConfirmed(false);
      setRestoreProgress(null);
      setRestorePhase("idle");
      useObsidianStore.getState().reset();
      useSettingsStore.getState().reset();
      useOnboardingStore.getState().reset();
      // Reload restored settings/onboarding/obsidian/provider state before
      // returning to Library so the restored Library works without a restart.
      await Promise.all([
        useSettingsStore.getState().load(backend),
        useSettingsStore.getState().loadGeneral(backend),
        useOnboardingStore.getState().load(backend),
        useObsidianStore.getState().loadSettings(backend),
      ]);
      await useLibraryStore.getState().reloadAfterRestore(message, backend);
      useNavigationStore.getState().returnToLibraryAfterRestore();
    } catch (error) {
      setRestoreError(normalizeBackendError(error));
      setRestoreProgress(null);
      setRestorePhase("preview");
    }
  };

  return (
    <div className="backup-section">
      <section aria-labelledby="backup-heading">
        <h2 id="backup-heading">备份与恢复</h2>
        <p className="section-intro">
          导出包含完整本地文库与设置的 zip 备份；恢复前会完整校验并暂存备份，确认后原子替换并重新打开。
        </p>
        <div className="section-intro" data-testid="backup-privacy-copy">
          <p>
            恢复会替换本地文库与全部设置（含 Obsidian 路径、Provider
            配置、隐私确认）。<strong>Obsidian vault 不会被触碰</strong>
            ；备份不含 Keychain API 密钥（同机恢复仍可用，换机需重录）。
          </p>
          <p>
            恢复后同步会按 <code>paper_id</code>{" "}
            重新匹配，并沿用外部修改/已删保护。无效或版本过新的备份会说明原因，且当前文库完全不动。
          </p>
        </div>
      </section>

      <section aria-labelledby="backup-export-heading">
        <h3 id="backup-export-heading">导出备份</h3>
        <p className="section-intro">
          生成包含 manifest.json、用 VACUUM INTO
          创建的一致数据库快照与文库 PDF 的压缩包；不复制运行中的 WAL，不包含 Keychain
          密钥。
        </p>
        <div className="provider-actions">
          <button
            type="button"
            className="primary-button"
            disabled={exportWorking || restoreWorking}
            onClick={() => void handleExport()}
          >
            导出备份
          </button>
        </div>

        {exportPhase === "picking" ? (
          <p role="status">正在选择备份保存位置…</p>
        ) : null}
        {exportPhase === "working" ? (
          <p role="status" aria-live="polite">
            {exportProgress ?? "正在导出备份…"}
          </p>
        ) : null}

        {exportPhase === "success" && exportResult ? (
          <div className="backup-result" role="status" aria-live="polite">
            <p className="success-text">
              {exportResult.message}：{exportResult.fileName}（
              {formatBytes(exportResult.byteSize)}）
            </p>
            <p className="backup-path">{exportResult.path}</p>
            <div className="provider-actions">
              <button type="button" onClick={() => void handleReveal()}>
                在访达中显示
              </button>
            </div>
            {revealError ? (
              <ErrorBlock error={revealError} onRetry={() => void handleReveal()} />
            ) : null}
          </div>
        ) : null}

        {exportError ? (
          <ErrorBlock error={exportError} onRetry={handleRetryExport} />
        ) : null}
      </section>

      <section aria-labelledby="backup-restore-heading">
        <h3 id="backup-restore-heading">从备份恢复</h3>
        <p className="section-intro">
          先校验 manifest、每个 PDF 的 SHA-256、数据库 integrity_check、表计数与 schema
          版本；校验通过后展示摘要，并要求显式勾选确认后才替换当前文库。
        </p>
        <div className="provider-actions">
          <button
            type="button"
            className="danger-button"
            disabled={restoreWorking || exportWorking}
            onClick={() => void handlePickRestore()}
          >
            从备份恢复
          </button>
        </div>

        {restorePhase === "picking" ? (
          <p role="status">正在选择备份文件…</p>
        ) : null}
        {restorePhase === "preparing" || restorePhase === "applying" ? (
          <p role="status" aria-live="polite">
            {restoreProgress ?? "正在处理备份…"}
          </p>
        ) : null}

        {restoreError && restorePreview ? (
          <div className="inline-error" role="alert">
            <p>{restoreError.message}</p>
            <p className="error-kind">
              错误类型：<span>{restoreError.kind}</span>
            </p>
            <p>当前文库保持不变，可重试或取消。</p>
          </div>
        ) : null}

        {restoreError && !restorePreview ? (
          <ErrorBlock error={restoreError} onRetry={handleRetryRestore} />
        ) : null}

        {restorePreview ? (
          <FocusTrap
            className="confirm-panel"
            role="alertdialog"
            aria-label="确认从备份恢复"
            onEscape={() => {
              if (restorePhase !== "applying") void handleCancelRestore();
            }}
          >
            <h4>确认从备份恢复</h4>
            <RestoreSummary
              preview={restorePreview}
              counts={restorePreview.counts}
            />
            <p>
              恢复会替换本地文库与全部设置（含 Obsidian 路径、Provider
              配置、隐私确认）。Obsidian vault 不会被触碰；备份不含 Keychain API
              密钥（同机恢复仍可用，换机需重录）。恢复后同步按 paper_id
              重新匹配并沿用外部修改/已删保护。
            </p>
            <label className="checkbox-row">
              <input
                type="checkbox"
                checked={restoreConfirmed}
                disabled={restorePhase === "applying"}
                onChange={(event) =>
                  setRestoreConfirmed(event.target.checked)
                }
              />
              我了解将替换当前本地文库与设置
            </label>
            {restorePhase === "applying" ? (
              <p role="status" aria-live="polite">
                {restoreProgress ?? "正在替换本地文库与设置…"}
              </p>
            ) : null}
            {restoreError ? (
              <div className="inline-error" role="alert">
                <p>{restoreError.message}</p>
                <p className="error-kind">
                  错误类型：<span>{restoreError.kind}</span>
                </p>
                <p>当前文库保持不变，可重试或取消。</p>
              </div>
            ) : null}
            <div className="modal-actions">
              <button
                type="button"
                disabled={restoreWorking}
                onClick={() => void handleCancelRestore()}
              >
                取消
              </button>
              <button
                type="button"
                className="danger-button"
                disabled={!restoreConfirmed || restoreWorking}
                onClick={() => void handleApplyRestore()}
              >
                替换当前文库
              </button>
            </div>
          </FocusTrap>
        ) : null}

      </section>
    </div>
  );
}
