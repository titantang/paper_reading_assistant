import { useEffect, useId, useMemo, useRef, useState } from "react";
import type { Backend } from "../../lib/backend";
import {
  DEFAULT_EXPLANATION_LANGUAGE,
  DEFAULT_TARGET_LANGUAGE,
  SUPPORTED_LANGUAGES,
} from "../../lib/languages";
import { useFocusTrap } from "../../lib/useFocusTrap";
import { useObsidianStore } from "../obsidian/obsidianStore";
import {
  MAX_CUSTOM_INSTRUCTIONS_CHARS,
  validateCustomInstructions,
} from "../settings/GeneralSection";
import { useSettingsStore } from "../settings/settingsStore";
import type { ObsidianValidation } from "../obsidian/types";
import type { ProviderSummary } from "../settings/types";
import { useOnboardingStore } from "./onboardingStore";

const STEP_TITLES = [
  "欢迎使用 Paper Reading Assistant",
  "配置一个 Provider",
  "语言与解释偏好",
  "Obsidian 目标",
] as const;

function languageOptions(current: string) {
  if (SUPPORTED_LANGUAGES.some((option) => option.code === current)) {
    return SUPPORTED_LANGUAGES;
  }
  return [...SUPPORTED_LANGUAGES, { code: current, label: current }];
}

function validationIcon(validation: ObsidianValidation): string {
  if (validation.icon === "check") return "✓";
  if (validation.icon === "warning") return "⚠";
  return "✕";
}

function ProviderStep({ backend }: { backend: Backend }) {
  const snapshot = useSettingsStore((state) => state.snapshot);
  const feedback = useSettingsStore((state) => state.feedback);
  const load = useSettingsStore((state) => state.load);
  const saveProviderConfig = useSettingsStore((state) => state.saveProviderConfig);
  const saveProviderKey = useSettingsStore((state) => state.saveProviderKey);
  const testConnection = useSettingsStore((state) => state.testConnection);
  const refreshModels = useSettingsStore((state) => state.refreshModels);
  const [selectedId, setSelectedId] = useState("openai");
  const [keyInput, setKeyInput] = useState("");
  const [enabled, setEnabled] = useState(false);
  const [localError, setLocalError] = useState<string | null>(null);
  const [savedMessage, setSavedMessage] = useState<string | null>(null);

  useEffect(() => {
    void load(backend);
  }, [backend, load]);

  const providers = snapshot?.providers ?? [];
  const provider: ProviderSummary | null =
    providers.find((item) => item.id === selectedId) ??
    providers[0] ??
    null;

  useEffect(() => {
    setSelectedId((current) =>
      providers.some((item) => item.id === current)
        ? current
        : (providers[0]?.id ?? current),
    );
  }, [providers]);

  useEffect(() => {
    setKeyInput("");
    setEnabled(provider?.enabled ?? false);
    setLocalError(null);
    setSavedMessage(null);
    // Only reset when switching provider cards.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [provider?.id]);

  if (!snapshot || !provider) {
    return <p role="status">正在加载 Provider 配置…</p>;
  }

  const isOllama = provider.kind === "ollama";
  const providerFeedback = feedback[provider.id];

  const buildConfig = () => ({
    id: provider.id,
    preset: provider.preset ?? null,
    kind: provider.kind,
    label: provider.label,
    baseUrl: provider.baseUrl,
    enabled: isOllama ? enabled : undefined,
  });

  const handleSave = async () => {
    setLocalError(null);
    setSavedMessage(null);
    const key = keyInput.trim();
    let saved: ProviderSummary | null = null;
    if (!isOllama && key) {
      saved = await saveProviderKey(backend, {
        config: buildConfig(),
        apiKey: key,
      });
      if (saved) setKeyInput("");
    } else if (!isOllama && !(provider.saved && provider.hasKey)) {
      setLocalError("请输入 API Key，或稍后配置");
      return;
    } else {
      saved = await saveProviderConfig(backend, buildConfig());
    }
    if (saved) {
      setSavedMessage("已保存 Provider");
      if (saved.hasKey || (saved.kind === "ollama" && saved.enabled)) {
        await refreshModels(backend, saved.id);
      }
    }
  };

  const handleTest = async () => {
    setLocalError(null);
    await testConnection(backend, provider.id, {
      providerId: provider.id,
      preset: provider.preset ?? null,
      kind: provider.kind,
      baseUrl: provider.baseUrl,
      apiKey: isOllama ? null : keyInput.trim() || null,
    });
  };

  return (
    <div className="onboarding-step">
      <p className="section-intro">
        配置一个云端 API Key 或本地 Ollama（均可稍后配置）。未配置 Provider
        不会阻止导入与阅读；首次触发翻译或问 AI 时才会在阅读器内引导去设置。
      </p>
      <div className="form-field">
        <label htmlFor="onboarding-provider-select">Provider</label>
        <select
          id="onboarding-provider-select"
          value={provider.id}
          onChange={(event) => setSelectedId(event.target.value)}
        >
          {providers.map((item) => (
            <option key={item.id} value={item.id}>
              {item.label}（{item.local ? "本地" : "云端"}）
            </option>
          ))}
        </select>
      </div>

      {provider.deepseekRisk ? (
        <p className="deepseek-risk" role="note">
          <span aria-hidden="true">⚠</span>{" "}
          {provider.riskNotice ??
            "风险提示：DeepSeek 的训练/ZDR 姿态不清晰，数据存储于中国，请谨慎使用。"}
        </p>
      ) : null}

      {isOllama ? (
        <>
          <div className="form-field">
            <label className="checkbox-row" htmlFor="onboarding-ollama-enabled">
              <input
                id="onboarding-ollama-enabled"
                type="checkbox"
                checked={enabled}
                onChange={(event) => setEnabled(event.target.checked)}
              />
              启用本地 Ollama（显式 opt-in，默认禁用）
            </label>
            <p className="field-hint">
              应用不会自动启动 Ollama 或拉取模型，也不会静默回退到本地模型。
            </p>
          </div>
        </>
      ) : (
        <div className="form-field">
          <label htmlFor="onboarding-provider-key">API Key（只写）</label>
          <input
            id="onboarding-provider-key"
            type="password"
            autoComplete="new-password"
            value={keyInput}
            placeholder={
              provider.keyHint
                ? `已保存：${provider.keyHint}（输入新密钥以替换）`
                : "输入 API Key"
            }
            onChange={(event) => setKeyInput(event.target.value)}
          />
          {provider.hasKey ? (
            <p className="field-hint">
              已保存密钥：<code>{provider.keyHint ?? "…"}</code>{" "}
              （明文仅存于 macOS Keychain）
            </p>
          ) : (
            <p className="field-hint">
              密钥仅写入 macOS Keychain，不落 SQLite、日志或前端存储。
            </p>
          )}
        </div>
      )}

      {localError ? (
        <p className="inline-error" role="alert">
          {localError}
        </p>
      ) : null}

      <div className="provider-actions">
        <button
          type="button"
          className="primary-button"
          onClick={() => void handleSave()}
        >
          保存 Provider
        </button>
        <button type="button" onClick={() => void handleTest()}>
          测试连接
        </button>
      </div>

      <div className="card-feedback" aria-live="polite">
        {savedMessage ? (
          <p className="success-text" role="status">
            {savedMessage}
          </p>
        ) : null}
        {providerFeedback?.testState === "loading" ? (
          <p>正在测试连接…</p>
        ) : null}
        {providerFeedback?.testState === "success" &&
        providerFeedback.testResult ? (
          <p className="success-text" role="status">
            {providerFeedback.testResult.message}
          </p>
        ) : null}
        {providerFeedback?.testError ? (
          <p className="inline-error" role="alert">
            测试连接失败：{providerFeedback.testError.message}
          </p>
        ) : null}
        {providerFeedback?.saveError ? (
          <p className="inline-error" role="alert">
            保存 Provider 失败：{providerFeedback.saveError.message}
          </p>
        ) : null}
        {providerFeedback?.refreshState === "error" &&
        providerFeedback.refreshError ? (
          <p className="inline-error" role="alert">
            刷新模型失败：{providerFeedback.refreshError.message}
          </p>
        ) : null}
      </div>
    </div>
  );
}

function ObsidianStep({ backend }: { backend: Backend }) {
  const settings = useObsidianStore((state) => state.settings);
  const status = useObsidianStore((state) => state.settingsStatus);
  const loadError = useObsidianStore((state) => state.settingsError);
  const validation = useObsidianStore((state) => state.validation);
  const loadSettings = useObsidianStore((state) => state.loadSettings);
  const validateSettings = useObsidianStore((state) => state.validateSettings);
  const updateSettings = useObsidianStore((state) => state.updateSettings);
  const pickVault = useObsidianStore((state) => state.pickVault);
  const [vaultRoot, setVaultRoot] = useState("");
  const [folderInput, setFolderInput] = useState("");
  const [picking, setPicking] = useState(false);
  const [savedMessage, setSavedMessage] = useState<string | null>(null);

  useEffect(() => {
    void loadSettings(backend);
  }, [backend, loadSettings]);

  useEffect(() => {
    if (!settings) return;
    setVaultRoot(settings.vaultRoot);
    setFolderInput(settings.noteFolder);
  }, [settings?.vaultRoot, settings?.noteFolder]);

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

  const handlePickVault = async () => {
    setPicking(true);
    setSavedMessage(null);
    try {
      const path = await pickVault(backend);
      if (path) setVaultRoot(path);
    } finally {
      setPicking(false);
    }
  };

  const handleValidateSave = async () => {
    setSavedMessage(null);
    const result = await validateSettings(backend, {
      vaultRoot,
      noteFolder: folderInput.trim(),
    });
    if (!result?.ok) return;
    const saved = await updateSettings(backend, {
      vaultRoot,
      noteFolder: folderInput.trim(),
    });
    if (saved) {
      setVaultRoot(saved.vaultRoot);
      setFolderInput(saved.noteFolder);
      setSavedMessage("已保存 Obsidian 目标");
    }
  };

  if (status === "idle" || status === "loading") {
    return <p role="status">正在加载 Obsidian 设置…</p>;
  }

  if (status === "error" && loadError) {
    return (
      <div className="library-error" role="alert">
        <p>无法加载 Obsidian 设置：{loadError.message}</p>
        <button type="button" onClick={() => void loadSettings(backend)}>
          重试
        </button>
      </div>
    );
  }

  if (!settings) {
    return null;
  }

  return (
    <div className="onboarding-step">
      <p className="section-intro">
        默认预填活跃 iCloud 库 <code>titan</code> 与{" "}
        <code>3.Resources/Papers</code>。可当场验证并保存，也可稍后在设置中配置；
        应用只写入托管区，绝不删除 Vault 中的笔记。
      </p>
      <div className="form-field">
        <label htmlFor="onboarding-obsidian-vault">Obsidian 库</label>
        <select
          id="onboarding-obsidian-vault"
          value={vaultRoot}
          onChange={(event) => {
            setVaultRoot(event.target.value);
            setSavedMessage(null);
          }}
        >
          {registeredVaults.map((vault) => (
            <option key={vault.id} value={vault.path}>
              {vault.name}
              {vault.active ? "（活跃）" : ""} — {vault.path}
            </option>
          ))}
        </select>
        <div className="provider-actions">
          <button
            type="button"
            onClick={() => void handlePickVault()}
            disabled={picking}
          >
            {picking ? "正在选择…" : "选择其他文件夹…"}
          </button>
        </div>
      </div>

      <div className="form-field">
        <label htmlFor="onboarding-obsidian-folder">相对笔记文件夹</label>
        <input
          id="onboarding-obsidian-folder"
          type="text"
          value={folderInput}
          onChange={(event) => {
            setFolderInput(event.target.value);
            setSavedMessage(null);
          }}
          aria-invalid={validation && !validation.ok ? true : undefined}
        />
        <p className="field-hint">
          必须是 Vault 内的相对路径，不能是 Vault 根、<code>.obsidian</code>、
          <code>.trash</code>、<code>.git</code> 或包含 <code>..</code>。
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

      <div className="provider-actions">
        <button
          type="button"
          className="primary-button"
          onClick={() => void handleValidateSave()}
        >
          验证并保存
        </button>
      </div>

      <div className="card-feedback" aria-live="polite">
        {savedMessage ? (
          <p className="success-text" role="status">
            {savedMessage}
          </p>
        ) : null}
      </div>
    </div>
  );
}

export function OnboardingWizard({ backend }: { backend: Backend }) {
  const titleId = useId();
  const dialogRef = useRef<HTMLDivElement>(null);
  const [step, setStep] = useState(0);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const completeWizard = useOnboardingStore((state) => state.completeWizard);
  const storeError = useOnboardingStore((state) => state.error);

  const general = useSettingsStore((state) => state.general);
  const generalStatus = useSettingsStore((state) => state.generalStatus);
  const generalFeedback = useSettingsStore((state) => state.generalFeedback);
  const loadGeneral = useSettingsStore((state) => state.loadGeneral);
  const updateGeneral = useSettingsStore((state) => state.updateGeneral);
  const [customText, setCustomText] = useState("");
  const [customSynced, setCustomSynced] = useState(false);
  const [customError, setCustomError] = useState<string | null>(null);

  useEffect(() => {
    void loadGeneral(backend);
  }, [backend, loadGeneral]);

  useEffect(() => {
    if (general && !customSynced) {
      setCustomText(general.customInstructions);
      setCustomSynced(true);
    }
  }, [general, customSynced]);

  const finish = async () => {
    if (busy) return;
    setBusy(true);
    setError(null);
    const ok = await completeWizard(backend);
    setBusy(false);
    if (!ok) {
      setError("无法保存引导状态，请重试");
    }
  };

  useFocusTrap(dialogRef, {
    active: true,
    onEscape: () => {
      void finish();
    },
  });

  const commitCustom = async (): Promise<boolean> => {
    const validation = validateCustomInstructions(customText);
    if (validation) {
      setCustomError(validation);
      return false;
    }
    setCustomError(null);
    if (general && customText !== general.customInstructions) {
      const updated = await updateGeneral(backend, {
        customInstructions: customText,
      });
      if (!updated) return false;
    }
    return true;
  };

  const handleNext = async () => {
    setError(null);
    if (step === 2) {
      const ok = await commitCustom();
      if (!ok) return;
    }
    setStep((current) => Math.min(current + 1, STEP_TITLES.length - 1));
  };

  const handleFinish = async () => {
    setError(null);
    const ok = await commitCustom();
    if (!ok) return;
    await finish();
  };

  const targetLanguage = general?.targetLanguage ?? DEFAULT_TARGET_LANGUAGE;
  const explanationLanguage =
    general?.explanationLanguage ?? DEFAULT_EXPLANATION_LANGUAGE;

  return (
    <div className="modal-backdrop">
      <div
        ref={dialogRef}
        className="modal-panel onboarding-wizard"
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        tabIndex={-1}
      >
        <p className="onboarding-progress" aria-live="polite">
          步骤 {step + 1} / {STEP_TITLES.length}
        </p>
        <h2 id={titleId}>{STEP_TITLES[step]}</h2>

        {step === 0 ? (
          <div className="onboarding-step">
            <p>
              这是一个本地优先的论文阅读助手：导入 PDF 后阅读、按需翻译、高亮标注、显式问
              AI，并把高亮与笔记写入你的 Obsidian Vault。
            </p>
            <ul className="onboarding-privacy-list">
              <li>本机数据：PDF、标注、翻译缓存、AI 会话与设置默认保存在本机。</li>
              <li>
                隐私：只有你显式触发的云端 Provider 请求会联网；默认绝不发送整份 PDF。
              </li>
              <li>
                密钥：API Key 仅保存在 macOS Keychain，界面只显示掩码提示，绝不回显明文。
              </li>
              <li>零遥测、零崩溃上报、无更新检查；本地 Ollama 完全离线可用。</li>
            </ul>
            <p className="field-hint">
              整个引导可随时跳过或稍后配置，不会强制配置云端密钥。
            </p>
          </div>
        ) : null}

        {step === 1 ? <ProviderStep backend={backend} /> : null}

        {step === 2 ? (
          <div className="onboarding-step">
            {generalStatus === "idle" || generalStatus === "loading" ? (
              <p role="status">正在加载语言偏好…</p>
            ) : null}
            <p className="section-intro">
              源语言：英文（自动检测）→ 默认目标语言简体中文；AI
              解释语言默认简体中文，自定义解释指令可留空。
            </p>
            <div className="form-field">
              <label htmlFor="onboarding-target-language">全局目标语言</label>
              <select
                id="onboarding-target-language"
                value={targetLanguage}
                onChange={(event) =>
                  void updateGeneral(backend, {
                    targetLanguage: event.target.value,
                  })
                }
              >
                {languageOptions(targetLanguage).map((option) => (
                  <option key={option.code} value={option.code}>
                    {option.label}
                  </option>
                ))}
              </select>
            </div>
            <div className="form-field">
              <label htmlFor="onboarding-explanation-language">解释语言</label>
              <select
                id="onboarding-explanation-language"
                value={explanationLanguage}
                onChange={(event) =>
                  void updateGeneral(backend, {
                    explanationLanguage: event.target.value,
                  })
                }
              >
                {languageOptions(explanationLanguage).map((option) => (
                  <option key={option.code} value={option.code}>
                    {option.label}
                  </option>
                ))}
              </select>
            </div>
            <div className="form-field">
              <label htmlFor="onboarding-custom-instructions">
                自定义解释指令
              </label>
              <textarea
                id="onboarding-custom-instructions"
                rows={4}
                value={customText}
                onChange={(event) => {
                  const value = event.target.value;
                  setCustomText(value);
                  setCustomError(validateCustomInstructions(value));
                }}
                onBlur={() => {
                  if (!validateCustomInstructions(customText)) {
                    void commitCustom();
                  }
                }}
                aria-describedby="onboarding-custom-hint"
                aria-invalid={customError ? true : undefined}
              />
              <p id="onboarding-custom-hint" className="field-hint">
                可选：追加在固定基础解释 prompt
                之后（最多 {MAX_CUSTOM_INSTRUCTIONS_CHARS} 字符），留空即默认。
              </p>
              {customError ? (
                <p className="inline-error" role="alert">
                  {customError}
                </p>
              ) : null}
            </div>
            <div className="card-feedback" aria-live="polite">
              {generalFeedback.saveState === "saved" ? (
                <p className="success-text" role="status">
                  已保存语言偏好
                </p>
              ) : null}
              {generalFeedback.saveState === "error" &&
              generalFeedback.saveError ? (
                <p className="inline-error" role="alert">
                  保存失败：{generalFeedback.saveError.message}
                </p>
              ) : null}
            </div>
          </div>
        ) : null}

        {step === 3 ? <ObsidianStep backend={backend} /> : null}

        {error || storeError ? (
          <p className="inline-error" role="alert">
            {error ?? storeError?.message}
          </p>
        ) : null}

        <div className="dialog-actions onboarding-actions">
          {step > 0 ? (
            <button
              type="button"
              onClick={() => {
                setError(null);
                setStep((current) => Math.max(current - 1, 0));
              }}
              disabled={busy}
            >
              上一步
            </button>
          ) : null}
          <button
            type="button"
            onClick={() => void finish()}
            disabled={busy}
          >
            稍后配置
          </button>
          {step < STEP_TITLES.length - 1 ? (
            <button
              type="button"
              className="primary-button"
              onClick={() => void handleNext()}
              disabled={busy}
            >
              下一步
            </button>
          ) : (
            <button
              type="button"
              className="primary-button"
              onClick={() => void handleFinish()}
              disabled={busy}
            >
              完成
            </button>
          )}
        </div>
      </div>
    </div>
  );
}
