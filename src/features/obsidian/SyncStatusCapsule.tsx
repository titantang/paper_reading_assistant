import { useEffect, useState } from "react";
import type { Backend } from "../../lib/backend";
import { FocusTrap } from "../../lib/FocusTrap";
import { normalizeBackendError } from "../../lib/errors";
import { useObsidianStore } from "./obsidianStore";
import type { ConflictResolution, NoteSyncStatus } from "./types";

const STATUS_META: Record<NoteSyncStatus, { label: string; icon: string }> = {
  pending: { label: "保存中", icon: "◔" },
  saving: { label: "保存中", icon: "◔" },
  synced: { label: "已同步", icon: "✓" },
  error: { label: "失败", icon: "!" },
  conflict: { label: "冲突", icon: "⚠" },
  paused_deleted: { label: "暂停-笔记已删除", icon: "⌫" },
};

export const OBSIDIAN_STATUS_POLL_MS = 400;

interface SyncStatusCapsuleProps {
  backend: Backend;
  paperId: string;
}

export function SyncStatusCapsule({ backend, paperId }: SyncStatusCapsuleProps) {
  const status = useObsidianStore((state) => state.statuses[paperId] ?? null);
  const loadStatus = useObsidianStore((state) => state.loadStatus);
  const syncNow = useObsidianStore((state) => state.syncNow);
  const recreateNote = useObsidianStore((state) => state.recreateNote);
  const resolveConflict = useObsidianStore((state) => state.resolveConflict);
  const recheckConflict = useObsidianStore((state) => state.recheckConflict);
  const resumeConflict = useObsidianStore((state) => state.resumeConflict);
  const openNote = useObsidianStore((state) => state.openNote);
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [actionError, setActionError] = useState<string | null>(null);
  const [actionMessage, setActionMessage] = useState<string | null>(null);
  const [confirmCreate, setConfirmCreate] = useState(false);

  useEffect(() => {
    void loadStatus(backend, paperId);
  }, [backend, paperId, loadStatus]);

  const statusValue: NoteSyncStatus = status?.status ?? "pending";

  useEffect(() => {
    if (statusValue !== "saving") return;
    const timer = setInterval(() => {
      void useObsidianStore.getState().loadStatus(backend, paperId);
    }, OBSIDIAN_STATUS_POLL_MS);
    return () => clearInterval(timer);
  }, [backend, paperId, statusValue]);

  useEffect(() => {
    if (!open) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        setOpen(false);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [open]);

  const meta = STATUS_META[statusValue];

  const handleSyncNow = async () => {
    setBusy(true);
    setActionError(null);
    try {
      await syncNow(backend, paperId, false);
    } finally {
      setBusy(false);
    }
  };

  const handleConfirmCreate = async () => {
    setBusy(true);
    setActionError(null);
    try {
      const next = await syncNow(backend, paperId, true);
      if (next && next.status !== "error") {
        setConfirmCreate(false);
      }
    } finally {
      setBusy(false);
    }
  };

  const handleRecreate = async () => {
    setBusy(true);
    setActionError(null);
    try {
      await recreateNote(backend, paperId);
    } finally {
      setBusy(false);
    }
  };

  const handleResolve = async (resolution: ConflictResolution) => {
    setBusy(true);
    setActionError(null);
    setActionMessage(null);
    try {
      const result = await resolveConflict(backend, paperId, resolution);
      if (result) {
        setActionMessage(result.message);
      } else {
        setActionError("处理冲突失败，请重试");
      }
    } finally {
      setBusy(false);
    }
  };

  const handleRecheck = async () => {
    setBusy(true);
    setActionError(null);
    setActionMessage(null);
    try {
      const next = await recheckConflict(backend, paperId);
      if (next) {
        if (next.status === "conflict") {
          setActionMessage(
            next.errorMessage ?? "重新检查完成：仍存在冲突，已保持暂停",
          );
        } else if (next.status === "paused_deleted") {
          setActionMessage(
            next.errorMessage ?? "笔记已删除，已暂停同步；请确认是否重新创建",
          );
        } else {
          setActionMessage("重新检查完成，已恢复同步");
        }
      } else {
        setActionError("重新检查冲突失败，请重试");
      }
    } finally {
      setBusy(false);
    }
  };

  const handleResume = async () => {
    setBusy(true);
    setActionError(null);
    setActionMessage(null);
    try {
      const next = await resumeConflict(backend, paperId);
      if (next) {
        if (next.status === "synced") {
          setActionMessage("已恢复同步");
        } else if (next.errorMessage) {
          setActionMessage(next.errorMessage);
        }
      } else {
        setActionError("恢复同步失败，请重试");
      }
    } finally {
      setBusy(false);
    }
  };

  const handleOpen = async () => {
    setBusy(true);
    setActionError(null);
    setActionMessage(null);
    try {
      await openNote(backend, paperId);
    } catch (error: unknown) {
      setActionError(normalizeBackendError(error).message);
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="sync-capsule-wrap">
      <button
        type="button"
        className={`sync-pill sync-pill-${statusValue}`}
        aria-label={`Obsidian 同步状态：${meta.label}`}
        aria-expanded={open}
        onClick={() => {
          setOpen((value) => !value);
          setActionError(null);
          setActionMessage(null);
          setConfirmCreate(false);
          void loadStatus(backend, paperId);
        }}
      >
        <span className="sync-pill-icon" aria-hidden="true">
          {meta.icon}
        </span>
        <span>{meta.label}</span>
      </button>
      {open ? (
        <div
          className="sync-popover"
          role="dialog"
          aria-label="Obsidian 同步详情"
        >
          <h2>Obsidian 同步</h2>
          <dl className="sync-details">
            <dt>状态</dt>
            <dd>
              <span aria-hidden="true">{meta.icon}</span> {meta.label}
            </dd>
            <dt>库</dt>
            <dd>{status?.vaultName || "—"}</dd>
            <dt>文件夹</dt>
            <dd>{status?.noteFolder || "—"}</dd>
            <dt>笔记路径</dt>
            <dd>{status?.noteRelativePath ?? "尚未创建"}</dd>
            <dt>最后同步</dt>
            <dd>{status?.lastSyncedAt ?? "—"}</dd>
            {status?.errorMessage ? (
              <>
                <dt>原因</dt>
                <dd role="alert" className="sync-error-reason">
                  {status.errorMessage}
                </dd>
              </>
            ) : null}
          </dl>

          {status?.needsFolderCreation ? (
            confirmCreate ? (
              <FocusTrap
                className="sync-confirm"
                role="alertdialog"
                aria-label="确认创建目标文件夹"
                onEscape={() => {
                  if (!busy) setConfirmCreate(false);
                }}
              >
                <p>
                  目标文件夹 <code>{status.noteFolder}</code> 尚不存在。是否在 Vault 中创建并于首次写入？
                </p>
                <div className="sync-actions">
                  <button
                    type="button"
                    className="primary-button"
                    disabled={busy}
                    onClick={() => void handleConfirmCreate()}
                  >
                    确认创建并同步
                  </button>
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => setConfirmCreate(false)}
                  >
                    取消
                  </button>
                </div>
              </FocusTrap>
            ) : (
              <div className="sync-actions">
                <button
                  type="button"
                  className="primary-button"
                  disabled={busy}
                  onClick={() => setConfirmCreate(true)}
                >
                  创建文件夹…
                </button>
              </div>
            )
          ) : null}

          {statusValue === "paused_deleted" ? (
            <div className="sync-deleted" role="alert">
              <p>笔记已删除，重新创建？</p>
              <div className="sync-actions">
                <button
                  type="button"
                  className="primary-button"
                  disabled={busy}
                  onClick={() => void handleRecreate()}
                >
                  重新创建
                </button>
                <button type="button" onClick={() => setOpen(false)}>
                  取消
                </button>
              </div>
            </div>
          ) : null}

          {statusValue === "conflict" ? (
            <div className="sync-conflict" role="alert">
              <p className="field-hint">
                笔记在 Obsidian
                中被外部修改或存在 iCloud 未解决冲突版本；已暂停同步且不会覆盖你的修改。请选择处理方式：
              </p>
              <div className="conflict-options">
                <button
                  type="button"
                  className="primary-button"
                  disabled={busy}
                  onClick={() => void handleResolve("overwrite_obsidian")}
                >
                  覆盖 Obsidian 版本
                </button>
                <p className="field-hint">
                  用应用当前版本覆盖主笔记并更新基线哈希，恢复同步。
                </p>
                <button
                  type="button"
                  disabled={busy}
                  onClick={() => void handleResolve("save_conflict_copy")}
                >
                  将应用版本另存为冲突副本
                </button>
                <p className="field-hint">
                  另存为 <code>{"{笔记名} (conflict YYYY-MM-DD HHmm).md"}</code>
                  （不纳入同步），并将当前 Obsidian 内容设为基线；之后只更新托管区、保留外部内容。
                </p>
                <button
                  type="button"
                  disabled={busy}
                  onClick={() => void handleResolve("pause_manual")}
                >
                  暂停并手动合并
                </button>
                <p className="field-hint">
                  保持暂停；请在 Obsidian 中手动合并后重新检查或恢复同步。
                </p>
              </div>
              {status?.manualMergePaused ? (
                <div className="sync-manual-merge">
                  <p>
                    已暂停同步以手动合并。请在 Obsidian
                    中合并内容后点击重新检查；确认无误可恢复同步（采用当前 Obsidian
                    内容为基线，只更新托管区）。
                  </p>
                  <div className="sync-actions">
                    <button
                      type="button"
                      disabled={busy}
                      onClick={() => void handleRecheck()}
                    >
                      重新检查
                    </button>
                    <button
                      type="button"
                      className="primary-button"
                      disabled={busy}
                      onClick={() => void handleResume()}
                    >
                      恢复同步
                    </button>
                  </div>
                </div>
              ) : null}
            </div>
          ) : null}

          <div className="sync-actions">
            <button
              type="button"
              disabled={busy || statusValue === "saving"}
              onClick={() => void handleSyncNow()}
            >
              立即同步
            </button>
            <button
              type="button"
              disabled={busy || !status?.canOpenInObsidian}
              onClick={() => void handleOpen()}
            >
              在 Obsidian 中打开
            </button>
          </div>
          {actionMessage ? (
            <p className="success-text" role="status">
              {actionMessage}
            </p>
          ) : null}
          {actionError ? (
            <p className="inline-error" role="alert">
              {actionError}
            </p>
          ) : null}
        </div>
      ) : null}
    </div>
  );
}
