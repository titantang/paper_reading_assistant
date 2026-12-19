import { useEffect, useMemo, useRef, useState } from "react";
import type { Backend } from "../../lib/backend";
import { FocusTrap } from "../../lib/FocusTrap";
import { normalizeBackendError } from "../../lib/errors";
import { useObsidianStore } from "./obsidianStore";
import {
  OBSIDIAN_STATUS_META,
  type ObsidianTitleLanguage,
  type ObsidianTemplatePreview,
  type ObsidianValidation,
} from "./types";

export const OBSIDIAN_FOLDER_DEBOUNCE_MS = 300;

interface PendingSwitch {
  vaultRoot: string;
  noteFolder: string;
}

function validationIcon(validation: ObsidianValidation): string {
  if (validation.icon === "check") return "✓";
  if (validation.icon === "warning") return "⚠";
  return "✕";
}

function vaultNameFromPath(path: string): string {
  return path.split("/").filter(Boolean).pop() ?? "Obsidian";
}

function normalizeFolderForCompare(raw: string): string {
  return raw
    .trim()
    .replace(/\\/g, "/")
    .split("/")
    .filter((segment) => segment.length > 0 && segment !== ".")
    .join("/");
}

/** Parse the comma/newline separated extra-tags text field, stripping leading #. */
export function parseTemplateTagsInput(raw: string): string[] {
  return raw
    .split(/[,，\n]/)
    .map((part) => part.trim().replace(/^#+/, "").trim())
    .filter((part) => part.length > 0);
}

export function ObsidianSection({ backend }: { backend: Backend }) {
  const settings = useObsidianStore((state) => state.settings);
  const settingsStatus = useObsidianStore((state) => state.settingsStatus);
  const settingsError = useObsidianStore((state) => state.settingsError);
  const validation = useObsidianStore((state) => state.validation);
  const feedback = useObsidianStore((state) => state.feedback);
  const loadSettings = useObsidianStore((state) => state.loadSettings);
  const validateSettings = useObsidianStore((state) => state.validateSettings);
  const updateSettings = useObsidianStore((state) => state.updateSettings);
  const updateTemplateOptions = useObsidianStore(
    (state) => state.updateTemplateOptions,
  );
  const pickVault = useObsidianStore((state) => state.pickVault);
  const syncAll = useObsidianStore((state) => state.syncAll);
  const openNote = useObsidianStore((state) => state.openNote);

  const [syncBusy, setSyncBusy] = useState(false);
  const [syncMessage, setSyncMessage] = useState<string | null>(null);
  const [syncError, setSyncError] = useState<string | null>(null);
  const [confirmSyncCreate, setConfirmSyncCreate] = useState(false);
  const [vaultRoot, setVaultRoot] = useState(settings?.vaultRoot ?? "");
  const [folderInput, setFolderInput] = useState(settings?.noteFolder ?? "");
  const [pendingSwitch, setPendingSwitch] = useState<PendingSwitch | null>(
    null,
  );
  const [switchSaving, setSwitchSaving] = useState(false);
  const [picking, setPicking] = useState(false);
  const timerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  const [tagInput, setTagInput] = useState(
    settings?.templateOptions.extraTags.join(", ") ?? "paper-reading",
  );
  const [includeTranslationSnapshot, setIncludeTranslationSnapshot] =
    useState(settings?.templateOptions.includeTranslationSnapshot ?? true);
  const [titleLanguage, setTitleLanguage] = useState<ObsidianTitleLanguage>(
    settings?.templateOptions.titleLanguage ?? "zh",
  );
  const [templatePreview, setTemplatePreview] =
    useState<ObsidianTemplatePreview | null>(null);
  const [previewError, setPreviewError] = useState<string | null>(null);
  const [previewLoading, setPreviewLoading] = useState(false);
  const [templateConfirmOpen, setTemplateConfirmOpen] = useState(false);
  const [templateBusy, setTemplateBusy] = useState(false);

  useEffect(() => {
    void loadSettings(backend);
  }, [backend, loadSettings]);

  useEffect(() => {
    if (!settings) return;
    setVaultRoot(settings.vaultRoot);
    setFolderInput(settings.noteFolder);
  }, [settings?.vaultRoot, settings?.noteFolder]);

  useEffect(() => {
    if (!settings) return;
    setTagInput(settings.templateOptions.extraTags.join(", "));
    setIncludeTranslationSnapshot(
      settings.templateOptions.includeTranslationSnapshot,
    );
    setTitleLanguage(settings.templateOptions.titleLanguage);
  }, [settings?.templateOptions]);

  useEffect(
    () => () => {
      if (timerRef.current !== null) {
        clearTimeout(timerRef.current);
        timerRef.current = null;
      }
    },
    [],
  );

  // Keep the read-only sample preview in sync with draft options, validating
  // tags through Rust before allowing a save.
  useEffect(() => {
    if (!settings) return;
    let cancelled = false;
    setPreviewLoading(true);
    void (async () => {
      try {
        const preview = await backend.obsidianTemplatePreview({
          titleLanguage,
          includeTranslationSnapshot,
          extraTags: parseTemplateTagsInput(tagInput),
        });
        if (!cancelled) {
          setTemplatePreview(preview);
          setPreviewError(null);
        }
      } catch (error: unknown) {
        if (!cancelled) {
          setTemplatePreview(null);
          setPreviewError(normalizeBackendError(error).message);
        }
      } finally {
        if (!cancelled) setPreviewLoading(false);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [backend, settings !== null, titleLanguage, includeTranslationSnapshot, tagInput]);

  const registeredVaults = useMemo(() => {
    const list = settings?.registeredVaults ?? [];
    if (vaultRoot && !list.some((vault) => vault.path === vaultRoot)) {
      const name = vaultNameFromPath(vaultRoot);
      return [{ id: "current", name, path: vaultRoot, active: true }, ...list];
    }
    return list;
  }, [settings?.registeredVaults, vaultRoot]);

  const maybeRequestSwitch = async (nextVault: string, nextFolder: string) => {
    if (!settings) return;
    const result = await validateSettings(backend, {
      vaultRoot: nextVault,
      noteFolder: nextFolder.trim(),
    });
    if (!result?.ok) {
      setPendingSwitch(null);
      return;
    }
    const sameVault = nextVault === settings.vaultRoot;
    const sameFolder =
      normalizeFolderForCompare(nextFolder) ===
      normalizeFolderForCompare(settings.noteFolder);
    if (sameVault && sameFolder) {
      setPendingSwitch(null);
      return;
    }
    // Switching vault/folder always requires an explanatory confirmation
    // before persisting; old vault files are never moved or deleted.
    setPendingSwitch({
      vaultRoot: nextVault,
      noteFolder: nextFolder.trim(),
    });
  };

  const applyVaultRoot = async (nextPath: string) => {
    setVaultRoot(nextPath);
    await maybeRequestSwitch(nextPath, folderInput);
  };

  const handleVaultSelect = (value: string) => {
    if (!value || value === vaultRoot) return;
    void applyVaultRoot(value);
  };

  const handlePickVault = async () => {
    setPicking(true);
    try {
      const path = await pickVault(backend);
      if (path) {
        await applyVaultRoot(path);
      }
    } finally {
      setPicking(false);
    }
  };

  const handleFolderChange = (value: string) => {
    setFolderInput(value);
    if (timerRef.current !== null) {
      clearTimeout(timerRef.current);
      timerRef.current = null;
    }
    timerRef.current = setTimeout(() => {
      timerRef.current = null;
      void maybeRequestSwitch(vaultRoot, value);
    }, OBSIDIAN_FOLDER_DEBOUNCE_MS);
  };

  const handleConfirmSwitch = async () => {
    if (!pendingSwitch || switchSaving) return;
    setSwitchSaving(true);
    try {
      const saved = await updateSettings(backend, pendingSwitch);
      if (saved) {
        setPendingSwitch(null);
        setVaultRoot(saved.vaultRoot);
        setFolderInput(saved.noteFolder);
      }
    } finally {
      setSwitchSaving(false);
    }
  };

  const handleCancelSwitch = () => {
    if (!settings) return;
    setPendingSwitch(null);
    setVaultRoot(settings.vaultRoot);
    setFolderInput(settings.noteFolder);
    void validateSettings(backend, {
      vaultRoot: settings.vaultRoot,
      noteFolder: settings.noteFolder,
    });
  };

  const handleRestoreTemplateDefaults = () => {
    setTitleLanguage("zh");
    setIncludeTranslationSnapshot(true);
    setTagInput("paper-reading");
    setTemplateConfirmOpen(false);
  };

  const saveTemplateOptions = async (rerenderExisting: boolean) => {
    setTemplateBusy(true);
    try {
      const options = templatePreview?.options ?? {
        titleLanguage,
        includeTranslationSnapshot,
        extraTags: parseTemplateTagsInput(tagInput),
      };
      const result = await updateTemplateOptions(backend, {
        templateOptions: options,
        rerenderExisting,
      });
      if (result) {
        setTemplateConfirmOpen(false);
      }
    } finally {
      setTemplateBusy(false);
    }
  };

  const pendingVaultName = pendingSwitch
    ? vaultNameFromPath(pendingSwitch.vaultRoot)
    : "";

  const globalSync = settings?.globalSync ?? null;
  const globalStatus = globalSync?.status ?? "pending";
  const globalMeta =
    globalSync && globalSync.linkedNoteCount === 0 && globalStatus === "pending"
      ? { label: "尚未链接笔记", icon: "○" }
      : OBSIDIAN_STATUS_META[globalStatus];

  const handleSyncAll = async () => {
    if (!globalSync || syncBusy || globalSync.linkedNoteCount === 0) return;
    if (globalSync.needsFolderCreation) {
      setConfirmSyncCreate(true);
      return;
    }
    setSyncBusy(true);
    setSyncError(null);
    setSyncMessage(null);
    try {
      const result = await syncAll(backend, false);
      if (result) {
        setSyncMessage(
          `已同步：已同步 ${result.syncedCount} 篇，冲突 ${result.conflictCount} 篇，暂停-已删除 ${result.pausedDeletedCount} 篇，失败 ${result.errorCount} 篇`,
        );
      } else {
        setSyncError("立即同步失败，请重试");
      }
    } finally {
      setSyncBusy(false);
    }
  };

  const handleConfirmSyncAllCreate = async () => {
    if (syncBusy) return;
    setSyncBusy(true);
    setSyncError(null);
    setSyncMessage(null);
    try {
      const result = await syncAll(backend, true);
      if (result && !result.needsFolderCreation) {
        setConfirmSyncCreate(false);
      }
      if (result) {
        setSyncMessage(
          `已同步：已同步 ${result.syncedCount} 篇，冲突 ${result.conflictCount} 篇，暂停-已删除 ${result.pausedDeletedCount} 篇，失败 ${result.errorCount} 篇`,
        );
      }
    } finally {
      setSyncBusy(false);
    }
  };

  const handleOpenGlobalNote = async () => {
    if (!globalSync?.primaryPaperId || syncBusy) return;
    setSyncBusy(true);
    setSyncError(null);
    setSyncMessage(null);
    try {
      const result = await openNote(backend, globalSync.primaryPaperId);
      setSyncMessage(
        result.opened
          ? "已在 Obsidian 中打开最近同步的 Paper Note"
          : "已准备 Obsidian 打开链接，但未能唤起 Obsidian",
      );
    } catch (error) {
      setSyncError(normalizeBackendError(error).message);
    } finally {
      setSyncBusy(false);
    }
  };

  return (
    <div className="obsidian-section">
      <section aria-labelledby="obsidian-heading">
        <h2 id="obsidian-heading">Obsidian</h2>
        <p className="section-intro">
          配置 Paper Note 写入的 Obsidian Vault 与相对目标文件夹。PDF
          保留在应用文库中，不会复制进 Vault；应用只更新托管区与固定属性，永不删除 Vault
          中的笔记。
        </p>

        {settingsStatus === "idle" || settingsStatus === "loading" ? (
          <p role="status">正在加载 Obsidian 设置…</p>
        ) : null}

        {settingsStatus === "error" && settingsError ? (
          <div className="library-error" role="alert">
            <p>无法加载 Obsidian 设置：{settingsError.message}</p>
            <button type="button" onClick={() => void loadSettings(backend)}>
              重试
            </button>
          </div>
        ) : null}

        {settings && settingsStatus === "ready" ? (
          <div className="general-form">
            <div className="form-field">
              <label htmlFor="obsidian-vault-select">已注册的 Obsidian 库</label>
              <select
                id="obsidian-vault-select"
                value={vaultRoot}
                onChange={(event) => handleVaultSelect(event.target.value)}
              >
                {registeredVaults.map((vault) => (
                  <option key={vault.id} value={vault.path}>
                    {vault.name}
                    {vault.active ? "（活跃）" : ""} — {vault.path}
                  </option>
                ))}
              </select>
              <p className="field-hint">
                默认活跃 iCloud 库 <code>titan</code>；已注册列表读取自本机 Obsidian
                配置。
              </p>
            </div>

            <div className="form-field">
              <label htmlFor="obsidian-vault-root">Vault 路径</label>
              <input
                id="obsidian-vault-root"
                type="text"
                value={vaultRoot}
                readOnly
                aria-describedby="obsidian-vault-root-hint"
              />
              <div className="provider-actions">
                <button
                  type="button"
                  onClick={() => void handlePickVault()}
                  disabled={picking}
                >
                  {picking ? "正在选择…" : "选择其他文件夹…"}
                </button>
              </div>
              <p id="obsidian-vault-root-hint" className="field-hint">
                Vault 必须存在、可规范化、包含 <code>.obsidian/</code> 且可写。
              </p>
            </div>

            <div className="form-field">
              <label htmlFor="obsidian-note-folder">相对笔记文件夹</label>
              <input
                id="obsidian-note-folder"
                type="text"
                value={folderInput}
                onChange={(event) => handleFolderChange(event.target.value)}
                aria-describedby="obsidian-note-folder-hint"
                aria-invalid={validation && !validation.ok ? true : undefined}
              />
              <p id="obsidian-note-folder-hint" className="field-hint">
                默认 <code>3.Resources/Papers</code>。必须是 Vault
                内的相对路径，不能是 Vault 根、<code>.obsidian</code>、<code>.trash</code>、
                <code>.git</code> 或生成/同步目录，也不能包含 <code>..</code>{" "}
                或通过符号链接逃逸。
              </p>
            </div>

            {validation ? (
              <div
                className={
                  validation.ok
                    ? "obsidian-validation obsidian-validation-ok"
                    : "obsidian-validation obsidian-validation-error"
                }
                role={validation.ok ? "status" : "alert"}
                data-status={validation.status}
              >
                <span
                  className="validation-icon"
                  aria-hidden="true"
                  data-icon={validation.icon}
                >
                  {validationIcon(validation)}
                </span>
                <span>{validation.message}</span>
              </div>
            ) : null}

            {pendingSwitch ? (
              <FocusTrap
                className="sync-confirm obsidian-switch-confirm"
                role="alertdialog"
                aria-label="确认切换 Vault 或目标文件夹"
                onEscape={() => {
                  if (!switchSaving) handleCancelSwitch();
                }}
              >
                <h3>确认切换位置</h3>
                <p>
                  将从 <code>{settings.vaultName} / {settings.noteFolder}</code>{" "}
                  切换到{" "}
                  <code>{pendingVaultName} / {pendingSwitch.noteFolder}</code>。
                </p>
                <p>
                  切换后将按 <code>paper_id</code>{" "}
                  在新位置重新匹配已链接的 Paper Note；未匹配的论文会作为新 Paper Note
                  创建。不会复用旧路径，也不会移动或删除原 Vault 中的旧笔记文件。
                </p>
                <div className="sync-actions">
                  <button
                    type="button"
                    className="primary-button"
                    disabled={switchSaving}
                    onClick={() => void handleConfirmSwitch()}
                  >
                    确认切换
                  </button>
                  <button
                    type="button"
                    disabled={switchSaving}
                    onClick={handleCancelSwitch}
                  >
                    取消
                  </button>
                </div>
              </FocusTrap>
            ) : null}

            <div className="obsidian-summary" aria-label="Obsidian 配置摘要">
              <h3>摘要</h3>
              <dl className="sync-details">
                <dt>库</dt>
                <dd>{validation?.vaultName ?? settings.vaultName}</dd>
                <dt>文件夹</dt>
                <dd>{settings.noteFolder}</dd>
                <dt>笔记路径样例</dt>
                <dd>
                  {validation?.sampleNotePath ??
                    settings.validation.sampleNotePath ??
                    "—"}
                </dd>
              </dl>
              <div
                className="obsidian-global-sync"
                data-testid="obsidian-global-sync"
                role="status"
                aria-live="polite"
              >
                <p className="obsidian-global-status">
                  <span className="sync-pill-icon" aria-hidden="true">
                    {globalMeta.icon}
                  </span>{" "}
                  全局同步状态：<strong>{globalMeta.label}</strong>
                </p>
                {globalSync ? (
                  <p className="field-hint">
                    已链接 {globalSync.linkedNoteCount} 篇 · 已同步{" "}
                    {globalSync.syncedCount} · 保存中 {globalSync.pendingCount} ·
                    冲突 {globalSync.conflictCount} · 暂停-已删除{" "}
                    {globalSync.pausedDeletedCount} · 失败{" "}
                    {globalSync.errorCount}
                    {globalSync.lastSyncedAt
                      ? ` · 最后同步 ${globalSync.lastSyncedAt}`
                      : ""}
                  </p>
                ) : null}
                {globalSync?.errorMessage ? (
                  <p className="inline-error" role="alert">
                    原因：{globalSync.errorMessage}
                  </p>
                ) : null}
                <div className="provider-actions">
                  <button
                    type="button"
                    disabled={
                      syncBusy || !globalSync || globalSync.linkedNoteCount === 0
                    }
                    onClick={() => void handleSyncAll()}
                  >
                    {syncBusy ? "正在同步…" : "立即同步"}
                  </button>
                  <button
                    type="button"
                    disabled={
                      syncBusy ||
                      !globalSync?.canOpenInObsidian ||
                      !globalSync.primaryPaperId
                    }
                    onClick={() => void handleOpenGlobalNote()}
                  >
                    在 Obsidian 中打开
                  </button>
                </div>
                {syncMessage ? (
                  <p className="success-text" role="status">
                    {syncMessage}
                  </p>
                ) : null}
                {syncError ? (
                  <p className="inline-error" role="alert">
                    {syncError}
                  </p>
                ) : null}
                {confirmSyncCreate ? (
                  <FocusTrap
                    className="sync-confirm"
                    role="alertdialog"
                    aria-label="确认创建目标文件夹并同步"
                    onEscape={() => {
                      if (!syncBusy) setConfirmSyncCreate(false);
                    }}
                  >
                    <p>
                      目标文件夹 <code>{settings.noteFolder}</code>{" "}
                      尚不存在。是否在 Vault 中确认创建并同步全部已链接笔记？
                    </p>
                    <div className="sync-actions">
                      <button
                        type="button"
                        className="primary-button"
                        disabled={syncBusy}
                        onClick={() => void handleConfirmSyncAllCreate()}
                      >
                        确认创建并同步
                      </button>
                      <button
                        type="button"
                        disabled={syncBusy}
                        onClick={() => setConfirmSyncCreate(false)}
                      >
                        取消
                      </button>
                    </div>
                  </FocusTrap>
                ) : null}
              </div>
              <p className="field-hint">
                缺少目标文件夹时不会自动创建；首次写入前会在阅读器同步详情或此处请求确认。
                校验失败会暂停同步并禁止写入。阅读器工具栏与 Settings
                均提供「立即同步」与「在 Obsidian 中打开」；打开动作使用最近同步且当前存在的
                Paper Note。
              </p>
            </div>

            <section
              className="obsidian-template-section"
              aria-labelledby="obsidian-template-heading"
            >
              <h3 id="obsidian-template-heading">模板选项</h3>
              <p className="field-hint">
                仅提供安全选项；应用使用内置校验模板，不读取或执行任意用户模板文件。
                默认包含 <code>paper-reading</code> 标签、包含译文快照、标题语言为中文。
              </p>

              <div className="form-field">
                <label htmlFor="obsidian-extra-tags">额外标签</label>
                <input
                  id="obsidian-extra-tags"
                  type="text"
                  value={tagInput}
                  onChange={(event) => setTagInput(event.target.value)}
                  aria-describedby="obsidian-extra-tags-hint"
                  aria-invalid={previewError ? true : undefined}
                />
                <p id="obsidian-extra-tags-hint" className="field-hint">
                  多个标签用逗号分隔；自动去除 <code>#</code>
                  。仅允许字母、数字、<code>_</code>、<code>-</code>、
                  <code>/</code>（嵌套标签），不能含空格或其他符号；默认包含{" "}
                  <code>paper-reading</code>。
                </p>
              </div>

              <div className="form-field">
                <label htmlFor="obsidian-include-translation">
                  <input
                    id="obsidian-include-translation"
                    type="checkbox"
                    checked={includeTranslationSnapshot}
                    onChange={(event) =>
                      setIncludeTranslationSnapshot(event.target.checked)
                    }
                  />{" "}
                  包含译文快照
                </label>
                <p className="field-hint">
                  关闭后高亮中的 <code>**译文：**</code> 快照不会写入模板托管区。
                </p>
              </div>

              <div className="form-field">
                <label htmlFor="obsidian-title-language">标题语言</label>
                <select
                  id="obsidian-title-language"
                  value={titleLanguage}
                  onChange={(event) =>
                    setTitleLanguage(
                      event.target.value === "en" ? "en" : "zh",
                    )
                  }
                >
                  <option value="zh">中文（默认）</option>
                  <option value="en">English</option>
                </select>
              </div>

              {previewError ? (
                <p className="inline-error" role="alert">
                  {previewError}
                </p>
              ) : null}

              <div className="template-preview-block">
                <h4>样例预览（只读）</h4>
                {previewLoading && !templatePreview ? (
                  <p role="status">正在生成样例预览…</p>
                ) : null}
                {templatePreview ? (
                  <pre
                    className="template-preview"
                    aria-label="模板样例预览"
                    tabIndex={0}
                  >
                    {templatePreview.sampleMarkdown}
                  </pre>
                ) : null}
              </div>

              <div className="provider-actions">
                <button
                  type="button"
                  className="primary-button"
                  disabled={
                    !templatePreview ||
                    previewLoading ||
                    Boolean(previewError) ||
                    templateBusy
                  }
                  onClick={() => setTemplateConfirmOpen(true)}
                >
                  保存模板选项
                </button>
                <button
                  type="button"
                  disabled={templateBusy}
                  onClick={handleRestoreTemplateDefaults}
                >
                  恢复默认选项
                </button>
              </div>

              {templateConfirmOpen ? (
                <FocusTrap
                  className="sync-confirm"
                  role="alertdialog"
                  aria-label="确认保存模板选项"
                  onEscape={() => {
                    if (!templateBusy) setTemplateConfirmOpen(false);
                  }}
                >
                  <p>
                    保存模板选项将影响{" "}
                    <strong>{settings.linkedNoteCount}</strong>{" "}
                    篇已链接笔记。
                  </p>
                  <p>
                    确认后会立即对每篇已链接笔记在冲突/已删保护下重渲染托管区；取消则仅对新写入生效。
                  </p>
                  <div className="sync-actions">
                    <button
                      type="button"
                      className="primary-button"
                      disabled={templateBusy}
                      onClick={() => void saveTemplateOptions(true)}
                    >
                      确认并重渲染
                    </button>
                    <button
                      type="button"
                      disabled={templateBusy}
                      onClick={() => void saveTemplateOptions(false)}
                    >
                      取消（仅对新写入生效）
                    </button>
                  </div>
                </FocusTrap>
              ) : null}
            </section>
          </div>
        ) : null}

        <div className="card-feedback" aria-live="polite">
          {feedback.state === "saving" ? <p>正在保存…</p> : null}
          {feedback.state === "saved" ? (
            <p className="success-text" role="status">
              {feedback.message ?? "已保存"}
            </p>
          ) : null}
          {feedback.state === "error" && feedback.error ? (
            <p className="inline-error" role="alert">
              保存失败：{feedback.error.message}
              <span className="error-kind-inline">
                （{feedback.error.kind}）
              </span>
            </p>
          ) : null}
        </div>
      </section>
    </div>
  );
}
