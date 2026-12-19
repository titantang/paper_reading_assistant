import { useEffect, useMemo, useRef, useState } from "react";
import type { Backend } from "../../lib/backend";
import { useObsidianStore } from "./obsidianStore";
import type { ObsidianValidation } from "./types";

export const OBSIDIAN_FOLDER_DEBOUNCE_MS = 300;

function validationIcon(validation: ObsidianValidation): string {
  if (validation.icon === "check") return "✓";
  if (validation.icon === "warning") return "⚠";
  return "✕";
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
  const pickVault = useObsidianStore((state) => state.pickVault);

  const [vaultRoot, setVaultRoot] = useState(settings?.vaultRoot ?? "");
  const [folderInput, setFolderInput] = useState(settings?.noteFolder ?? "");
  const [picking, setPicking] = useState(false);
  const timerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  useEffect(() => {
    void loadSettings(backend);
  }, [backend, loadSettings]);

  useEffect(() => {
    if (!settings) return;
    setVaultRoot(settings.vaultRoot);
    setFolderInput(settings.noteFolder);
  }, [settings?.vaultRoot, settings?.noteFolder]);

  useEffect(
    () => () => {
      if (timerRef.current !== null) {
        clearTimeout(timerRef.current);
        timerRef.current = null;
      }
    },
    [],
  );

  const registeredVaults = useMemo(() => {
    const list = settings?.registeredVaults ?? [];
    if (vaultRoot && !list.some((vault) => vault.path === vaultRoot)) {
      const name = vaultRoot.split("/").filter(Boolean).pop() ?? "Obsidian";
      return [
        { id: "current", name, path: vaultRoot, active: true },
        ...list,
      ];
    }
    return list;
  }, [settings?.registeredVaults, vaultRoot]);

  const applyVaultRoot = async (nextPath: string) => {
    setVaultRoot(nextPath);
    const result = await validateSettings(backend, {
      vaultRoot: nextPath,
      noteFolder: folderInput.trim(),
    });
    if (result?.ok) {
      const saved = await updateSettings(backend, {
        vaultRoot: nextPath,
        noteFolder: folderInput.trim(),
      });
      if (saved) setVaultRoot(saved.vaultRoot);
    }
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
      void (async () => {
        const result = await validateSettings(backend, {
          vaultRoot,
          noteFolder: value.trim(),
        });
        if (!result?.ok) {
          return;
        }
        const saved = await updateSettings(backend, {
          vaultRoot,
          noteFolder: value.trim(),
        });
        if (saved) setFolderInput(saved.noteFolder);
      })();
    }, OBSIDIAN_FOLDER_DEBOUNCE_MS);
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
              <p className="field-hint">
                缺少目标文件夹时不会自动创建；首次写入前会在阅读器同步详情中请求确认。
                校验失败会暂停同步并禁止写入。可在阅读器工具栏的同步状态胶囊中执行「立即同步」与「在
                Obsidian 中打开」。
              </p>
            </div>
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
