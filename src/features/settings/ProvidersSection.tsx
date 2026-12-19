import { useEffect, useMemo, useState } from "react";
import type { Backend } from "../../lib/backend";
import { FocusTrap } from "../../lib/FocusTrap";
import type { AppErrorEnvelope } from "../../lib/errors";
import { useSettingsStore, type ProviderFeedback } from "./settingsStore";
import type {
  OllamaProbeResult,
  ProviderConfigInput,
  ProviderSummary,
  TaskDefaults,
  TaskSlot,
} from "./types";

const OLLAMA_STATUS_LABEL: Record<string, string> = {
  running: "运行中",
  not_detected: "未检测到",
  unavailable: "不可用",
};

function privacyBadge(provider: ProviderSummary): string {
  if (!provider.privacy.requiresDisclosure) return "本地免披露";
  if (provider.privacy.acknowledged) return "已确认披露";
  if (provider.privacy.acknowledgementOutdated) return "披露需重新确认";
  return "未确认云端披露";
}

function ErrorLine({
  error,
  prefix,
}: {
  error?: AppErrorEnvelope | null;
  prefix?: string;
}) {
  if (!error) return null;
  return (
    <p className="inline-error" role="alert">
      {prefix ? `${prefix}：` : ""}
      {error.message}
      <span className="error-kind-inline">（{error.kind}）</span>
    </p>
  );
}

interface ProviderCardProps {
  provider: ProviderSummary;
  taskDefaults: TaskDefaults;
  backend: Backend;
  ollamaProbe: OllamaProbeResult | null;
  feedback: ProviderFeedback | undefined;
}

function ProviderCard({
  provider,
  taskDefaults,
  backend,
  ollamaProbe,
  feedback,
}: ProviderCardProps) {
  const saveProviderConfig = useSettingsStore((state) => state.saveProviderConfig);
  const saveProviderKey = useSettingsStore((state) => state.saveProviderKey);
  const deleteProviderKey = useSettingsStore((state) => state.deleteProviderKey);
  const deleteProvider = useSettingsStore((state) => state.deleteProvider);
  const testConnection = useSettingsStore((state) => state.testConnection);
  const refreshModels = useSettingsStore((state) => state.refreshModels);
  const probeOllama = useSettingsStore((state) => state.probeOllama);

  const [label, setLabel] = useState(provider.label);
  const [baseUrl, setBaseUrl] = useState(provider.baseUrl);
  const [keyInput, setKeyInput] = useState("");
  const [advancedOpen, setAdvancedOpen] = useState(false);
  const [enabled, setEnabled] = useState(provider.enabled);
  const [confirmDeleteKey, setConfirmDeleteKey] = useState(false);
  const [confirmDeleteProvider, setConfirmDeleteProvider] = useState(false);
  const isOllama = provider.kind === "ollama";

  useEffect(() => {
    setLabel(provider.label);
    setBaseUrl(provider.baseUrl);
    setEnabled(provider.enabled);
  }, [provider.id, provider.label, provider.baseUrl, provider.enabled]);

  const affectedDefaults = useMemo(() => {
    const affected: string[] = [];
    if (taskDefaults.translation?.providerId === provider.id) affected.push("翻译默认");
    if (taskDefaults.explanation?.providerId === provider.id) affected.push("AI 解释默认");
    return affected;
  }, [provider.id, taskDefaults]);

  const buildConfig = (): ProviderConfigInput => ({
    id: provider.id,
    preset: provider.preset ?? null,
    kind: provider.kind,
    label: label.trim(),
    baseUrl: baseUrl.trim(),
    enabled: isOllama ? enabled : undefined,
  });

  const handleSave = async () => {
    const key = keyInput.trim();
    let saved: ProviderSummary | null = null;
    if (!isOllama && key) {
      saved = await saveProviderKey(backend, { config: buildConfig(), apiKey: key });
      if (saved) setKeyInput("");
    } else {
      saved = await saveProviderConfig(backend, buildConfig());
    }
    if (saved && (saved.hasKey || (saved.kind === "ollama" && saved.enabled))) {
      await refreshModels(backend, saved.id);
    }
  };

  const handleTest = async () => {
    await testConnection(backend, provider.id, {
      providerId: provider.id,
      preset: provider.preset ?? null,
      kind: provider.kind,
      baseUrl: baseUrl.trim(),
      apiKey: isOllama ? null : keyInput.trim() || null,
    });
  };

  const handleDeleteProvider = async () => {
    const result = await deleteProvider(backend, {
      providerId: provider.id,
      clearDefaults: affectedDefaults.length > 0,
    });
    if (result) {
      setConfirmDeleteProvider(false);
      setConfirmDeleteKey(false);
    }
  };

  const handleDeleteKey = async () => {
    const result = await deleteProviderKey(backend, provider.id);
    if (result) setConfirmDeleteKey(false);
  };

  const badgeLabel = privacyBadge(provider);
  const probeStatus = ollamaProbe?.status ?? null;

  return (
    <article
      className="provider-card"
      aria-label={`${provider.label} Provider`}
      data-testid={`provider-card-${provider.id}`}
    >
      <header className="provider-card-header">
        <div>
          <h3>{provider.label}</h3>
          <p className="provider-subtitle">
            <span className="badge">{provider.local ? "本地" : "云端"}</span>{" "}
            <span className="badge">{provider.kind}</span>{" "}
            <span
              className={
                provider.privacy.requiresDisclosure && !provider.privacy.acknowledged
                  ? "badge badge-warning"
                  : "badge"
              }
            >
              {badgeLabel}
            </span>
          </p>
        </div>
        {isOllama ? (
          <p className="ollama-status" role="status" aria-live="polite">
            <span aria-hidden="true">{probeStatus === "running" ? "●" : "○"}</span>{" "}
            Ollama 状态：
            {probeStatus ? OLLAMA_STATUS_LABEL[probeStatus] : "未探测"}
          </p>
        ) : null}
      </header>

      {provider.deepseekRisk ? (
        <p className="deepseek-risk" role="note">
          <span aria-hidden="true">⚠</span>{" "}
          {provider.riskNotice ??
            "风险提示：DeepSeek 的训练/ZDR 姿态不清晰，数据存储于中国，请谨慎使用。"}
        </p>
      ) : null}

      <div className="provider-form">
        <label>
          显示名
          <input
            type="text"
            aria-label={`${provider.label} 显示名`}
            value={label}
            onChange={(event) => setLabel(event.target.value)}
          />
        </label>

        <button
          type="button"
          className="link-button"
          aria-expanded={advancedOpen}
          onClick={() => setAdvancedOpen((open) => !open)}
        >
          高级
        </button>
        {advancedOpen ? (
          <label>
            Base URL
            <input
              type="text"
              aria-label={`${provider.label} Base URL`}
              value={baseUrl}
              onChange={(event) => setBaseUrl(event.target.value)}
            />
            <span className="field-hint">
              修改 endpoint 后需要重新确认云端隐私披露。
            </span>
          </label>
        ) : null}

        {isOllama ? (
          <>
            <label className="checkbox-row">
              <input
                type="checkbox"
                checked={enabled}
                onChange={(event) => setEnabled(event.target.checked)}
              />
              启用本地 Ollama（显式 opt-in，默认禁用）
            </label>
            <div className="ollama-guidance">
              <p>
                <strong>启动：</strong>
                在终端运行 <code>ollama serve</code>（或打开 Ollama 应用）；请在启动前显式设置{" "}
                <code>OLLAMA_NO_CLOUD=1</code> 以禁用云端功能。
              </p>
              <p>
                <strong>本地模型守卫：</strong>
                应用会拒绝带云端标记的模型名（如 <code>:cloud</code> /{" "}
                <code>-cloud</code>），只向本机 <code>127.0.0.1</code> 发送请求。
                <code>OLLAMA_NO_CLOUD=1</code> 是 Ollama 服务端环境变量，应用无法读取或强制设置，
                也无法验证服务端是否已配置；请自行在启动 Ollama 的环境中设置并确认仅使用本地模型。
              </p>
              <p>
                <strong>拉取模型：</strong>
                <code>ollama pull translategemma:12b</code>（约 8.1 GB；4b 约 3.3 GB，27b 约 17 GB）。
              </p>
              <p>
                <strong>上下文与内存：</strong>
                应用会在每次 Ollama 请求体中显式发送 <code>num_ctx=8192</code>（建议同时在服务端设置
                <code>OLLAMA_CONTEXT_LENGTH</code> 为 8192–16384）。16–32 GB 内存建议 8–14B 模型，48 GB
                以上可考虑 27B+。应用不会自动启动 Ollama 或拉取模型，也不会静默回退到本地模型。
              </p>
            </div>
          </>
        ) : (
          <label>
            API Key（只写）
            <input
              type="password"
              aria-label={`${provider.label} API Key`}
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
              <span className="field-hint">
                已保存密钥：<code>{provider.keyHint ?? "…"}</code>{" "}
                （明文仅存于 macOS Keychain）
              </span>
            ) : (
              <span className="field-hint">密钥仅写入 macOS Keychain，不落 SQLite。</span>
            )}
          </label>
        )}

        <div className="provider-actions">
          <button type="button" className="primary-button" onClick={() => void handleSave()}>
            保存
          </button>
          <button
            type="button"
            onClick={() => {
              setLabel(provider.label);
              setBaseUrl(provider.baseUrl);
              setEnabled(provider.enabled);
              setKeyInput("");
            }}
          >
            取消
          </button>
          <button type="button" onClick={() => void handleTest()}>
            测试连接
          </button>
          {isOllama ? (
            <button
              type="button"
              onClick={() => void probeOllama(backend, baseUrl.trim())}
            >
              重新探测
            </button>
          ) : null}
          <button
            type="button"
            disabled={!provider.saved && !provider.hasKey}
            onClick={() => void refreshModels(backend, provider.id)}
          >
            刷新模型
          </button>
          {provider.hasKey ? (
            <button type="button" onClick={() => setConfirmDeleteKey(true)}>
              删除密钥
            </button>
          ) : null}
          {provider.canDelete ? (
            <button
              type="button"
              className="danger-button"
              onClick={() => setConfirmDeleteProvider(true)}
            >
              删除 Provider
            </button>
          ) : null}
        </div>
      </div>

      {confirmDeleteKey ? (
        <FocusTrap
          className="confirm-panel"
          role="alertdialog"
          aria-label={`确认删除 ${provider.label} 密钥`}
          onEscape={() => setConfirmDeleteKey(false)}
        >
          <p>
            删除密钥将从 macOS Keychain 清除该 Provider 的 API Key，且不可恢复。
          </p>
          <div className="modal-actions">
            <button type="button" onClick={() => setConfirmDeleteKey(false)}>
              取消
            </button>
            <button
              type="button"
              className="danger-button"
              onClick={() => void handleDeleteKey()}
            >
              确认删除密钥
            </button>
          </div>
        </FocusTrap>
      ) : null}

      {confirmDeleteProvider ? (
        <FocusTrap
          className="confirm-panel"
          role="alertdialog"
          aria-label={`确认删除 ${provider.label} Provider`}
          onEscape={() => setConfirmDeleteProvider(false)}
        >
          {affectedDefaults.length > 0 ? (
            <p>
              {affectedDefaults.join("、")}正在使用此 Provider。确认删除将清空这些默认，
              且不会自动改投其他 Provider。进行中的任务将被取消。
            </p>
          ) : (
            <p>
              删除此 Provider 将清除其配置与 Keychain 密钥；如该 Provider
              正被默认任务使用，请先修改默认。不会自动改投其他 Provider。
            </p>
          )}
          <div className="modal-actions">
            <button type="button" onClick={() => setConfirmDeleteProvider(false)}>
              取消（先改默认）
            </button>
            <button
              type="button"
              className="danger-button"
              onClick={() => void handleDeleteProvider()}
            >
              {affectedDefaults.length > 0 ? "确认清空默认并删除" : "确认删除"}
            </button>
          </div>
        </FocusTrap>
      ) : null}

      <div className="card-feedback" aria-live="polite">
        {feedback?.saveState === "saved" ? <p>{feedback.saveMessage}</p> : null}
        <ErrorLine error={feedback?.saveError} />
        {feedback?.refreshState === "loading" ? <p>正在刷新模型…</p> : null}
        {feedback?.refreshState === "error" && feedback.refreshError ? (
          <div className="inline-error" role="alert">
            <p>刷新模型失败：{feedback.refreshError.message}</p>
            <button
              type="button"
              onClick={() => void refreshModels(backend, provider.id)}
            >
              重试
            </button>
          </div>
        ) : null}
        {feedback?.testState === "loading" ? <p>正在测试连接…</p> : null}
        {feedback?.testState === "success" && feedback.testResult ? (
          <p className="success-text" role="status">
            {feedback.testResult.message}
          </p>
        ) : null}
        <ErrorLine error={feedback?.testError} prefix="测试连接失败" />
        {feedback?.deleteState === "saved" && feedback.deleteMessage ? (
          <p className="success-text" role="status">
            {feedback.deleteMessage}
          </p>
        ) : null}
        <ErrorLine error={feedback?.deleteError} />
      </div>

      <div className="models-box">
        <strong>已发现模型</strong>
        {provider.models.length > 0 ? (
          <ul className="model-list" aria-label={`${provider.label} 已发现模型`}>
            {provider.models.map((model) => (
              <li key={model}>{model}</li>
            ))}
          </ul>
        ) : (
          <p className="field-hint">尚无模型列表；保存密钥或点击“刷新模型”获取，也可手动输入模型名。</p>
        )}
      </div>
    </article>
  );
}

interface CustomProviderFormProps {
  backend: Backend;
}

function CustomProviderForm({ backend }: CustomProviderFormProps) {
  const saveProviderConfig = useSettingsStore((state) => state.saveProviderConfig);
  const saveProviderKey = useSettingsStore((state) => state.saveProviderKey);
  const [open, setOpen] = useState(false);
  const [label, setLabel] = useState("");
  const [baseUrl, setBaseUrl] = useState("");
  const [keyInput, setKeyInput] = useState("");
  const [advancedOpen, setAdvancedOpen] = useState(true);
  const feedback = useSettingsStore((state) => state.feedback["new"]);
  const [localError, setLocalError] = useState<string | null>(null);

  if (!open) {
    return (
      <button type="button" onClick={() => setOpen(true)}>
        添加自定义 Provider（OpenAI-compatible）
      </button>
    );
  }

  const handleSave = async () => {
    if (!label.trim()) {
      setLocalError("显示名不能为空");
      return;
    }
    if (!baseUrl.trim()) {
      setLocalError("Base URL 不能为空");
      return;
    }
    setLocalError(null);
    const config: ProviderConfigInput = {
      id: null,
      preset: null,
      kind: "openai_compatible",
      label: label.trim(),
      baseUrl: baseUrl.trim(),
      enabled: undefined,
    };
    const key = keyInput.trim();
    let saved: ProviderSummary | null = null;
    if (key) {
      saved = await saveProviderKey(backend, { config, apiKey: key });
    } else {
      saved = await saveProviderConfig(backend, config);
    }
    if (saved) {
      setLabel("");
      setBaseUrl("");
      setKeyInput("");
      setOpen(false);
      if (saved.hasKey) {
        const refreshModels = useSettingsStore.getState().refreshModels;
        await refreshModels(backend, saved.id);
      }
    }
  };

  return (
    <article className="provider-card" aria-label="自定义 Provider 表单">
      <h3>自定义 OpenAI-compatible Provider</h3>
      <div className="provider-form">
        <label>
          显示名
          <input
            type="text"
            aria-label="自定义 Provider 显示名"
            value={label}
            onChange={(event) => setLabel(event.target.value)}
          />
        </label>
        <button
          type="button"
          className="link-button"
          aria-expanded={advancedOpen}
          onClick={() => setAdvancedOpen((current) => !current)}
        >
          高级
        </button>
        {advancedOpen ? (
          <label>
            Base URL
            <input
              type="text"
              aria-label="自定义 Provider Base URL"
              value={baseUrl}
              onChange={(event) => setBaseUrl(event.target.value)}
            />
          </label>
        ) : null}
        <label>
          API Key（只写）
          <input
            type="password"
            aria-label="自定义 Provider API Key"
            autoComplete="new-password"
            value={keyInput}
            onChange={(event) => setKeyInput(event.target.value)}
          />
        </label>
        {localError ? (
          <p className="inline-error" role="alert">
            {localError}
          </p>
        ) : null}
        <ErrorLine error={feedback?.saveError} />
        <div className="provider-actions">
          <button type="button" className="primary-button" onClick={() => void handleSave()}>
            保存
          </button>
          <button
            type="button"
            onClick={() => {
              setLabel("");
              setBaseUrl("");
              setKeyInput("");
              setLocalError(null);
              setOpen(false);
            }}
          >
            取消
          </button>
        </div>
      </div>
    </article>
  );
}

interface DefaultRowProps {
  task: TaskSlot;
  label: string;
  defaultProviderId: string;
  defaultModel: string;
  providers: ProviderSummary[];
  backend: Backend;
}

function DefaultRow({
  task,
  label,
  defaultProviderId,
  defaultModel,
  providers,
  backend,
}: DefaultRowProps) {
  const setTaskDefault = useSettingsStore((state) => state.setTaskDefault);
  const feedback = useSettingsStore((state) => state.feedback[`default:${task}`]);
  const [providerId, setProviderId] = useState(defaultProviderId);
  const [model, setModel] = useState(defaultModel);
  const [localError, setLocalError] = useState<string | null>(null);

  useEffect(() => {
    setProviderId(defaultProviderId);
    setModel(defaultModel);
  }, [defaultProviderId, defaultModel]);

  const selected = providers.find((provider) => provider.id === providerId);
  const datalistId = `models-${task}`;

  const handleSave = async () => {
    if (!providerId) {
      setLocalError("请选择 Provider");
      return;
    }
    if (!model.trim()) {
      setLocalError("请输入或选择模型名");
      return;
    }
    setLocalError(null);
    await setTaskDefault(backend, {
      task,
      default: { providerId, model: model.trim() },
    });
  };

  const handleClear = async () => {
    setLocalError(null);
    const ok = await setTaskDefault(backend, { task, default: null });
    if (ok) {
      setProviderId("");
      setModel("");
    }
  };

  return (
    <section className="default-row" aria-label={`${label}设置`}>
      <h3>{label}</h3>
      <div className="default-controls">
        <label>
          Provider
          <select
            aria-label={`${label} Provider`}
            value={providerId}
            onChange={(event) => {
              setProviderId(event.target.value);
              // Never auto-substitute a model when switching Provider.
              setModel("");
            }}
          >
            <option value="">未选择</option>
            {providers.map((provider) => (
              <option
                key={provider.id}
                value={provider.id}
                disabled={provider.kind === "ollama" && !provider.enabled}
              >
                {provider.label}（{provider.local ? "本地" : "云端"}）
                {provider.kind === "ollama" && !provider.enabled
                  ? " · 需先在卡片启用"
                  : ""}
              </option>
            ))}
          </select>
        </label>
        {selected ? (
          <p className="provider-summary">
            <span className="badge">{selected.local ? "本地" : "云端"}</span>{" "}
            <span className="badge">{privacyBadge(selected)}</span>
          </p>
        ) : null}
        <label>
          模型
          <select
            aria-label={`${label} 已发现模型`}
            value=""
            disabled={!selected || selected.models.length === 0}
            onChange={(event) => {
              if (event.target.value) setModel(event.target.value);
            }}
          >
            <option value="">
              {selected && selected.models.length > 0
                ? "从已发现模型选择"
                : "暂无已发现模型，可手动输入"}
            </option>
            {(selected?.models ?? []).map((modelName) => (
              <option key={modelName} value={modelName}>
                {modelName}
              </option>
            ))}
          </select>
        </label>
        <label>
          模型名（可手动输入）
          <input
            type="text"
            aria-label={`${label} 模型`}
            list={datalistId}
            value={model}
            placeholder="选择或手动输入模型名"
            onChange={(event) => setModel(event.target.value)}
          />
          <datalist id={datalistId}>
            {(selected?.models ?? []).map((modelName) => (
              <option key={modelName} value={modelName} />
            ))}
          </datalist>
        </label>
      </div>
      <div className="provider-actions">
        <button
          type="button"
          aria-label={`保存${label}`}
          className="primary-button"
          onClick={() => void handleSave()}
        >
          保存
        </button>
        <button
          type="button"
          aria-label={`清除${label}`}
          onClick={() => void handleClear()}
        >
          清除默认
        </button>
      </div>
      <div className="card-feedback" aria-live="polite">
        {localError ? (
          <p className="inline-error" role="alert">
            {localError}
          </p>
        ) : null}
        {feedback?.saveState === "saved" && feedback.saveMessage ? (
          <p className="success-text">{label}{feedback.saveMessage}</p>
        ) : null}
        <ErrorLine error={feedback?.saveError} />
      </div>
    </section>
  );
}

interface ProvidersSectionProps {
  backend: Backend;
}

export function ProvidersSection({ backend }: ProvidersSectionProps) {
  const snapshot = useSettingsStore((state) => state.snapshot);
  const feedback = useSettingsStore((state) => state.feedback);
  const ollamaProbe = useSettingsStore((state) => state.ollamaProbe);
  const probeOllama = useSettingsStore((state) => state.probeOllama);

  const ollamaBaseUrl = snapshot?.providers.find((p) => p.id === "ollama")?.baseUrl;

  useEffect(() => {
    void probeOllama(backend, ollamaBaseUrl ?? null);
  }, [backend, probeOllama, ollamaBaseUrl]);

  if (!snapshot) return null;

  return (
    <div className="providers-section">
      <section aria-labelledby="providers-heading">
        <h2 id="providers-heading">供应商与模型</h2>
        <p className="section-intro">
          密钥仅保存到 macOS Keychain，界面只显示掩码提示；翻译默认与 AI
          解释默认独立，修改只影响新请求，绝不自动替换 Provider 或模型。
        </p>
        <div className="provider-grid">
          {snapshot.providers.map((provider) => (
            <ProviderCard
              key={`${provider.id}:${provider.saved ? "saved" : "default"}`}
              provider={provider}
              taskDefaults={snapshot.taskDefaults}
              backend={backend}
              ollamaProbe={ollamaProbe}
              feedback={feedback[provider.id]}
            />
          ))}
        </div>
        <div className="custom-provider-box">
          <CustomProviderForm backend={backend} />
        </div>
      </section>

      <section aria-labelledby="defaults-heading" className="defaults-section">
        <h2 id="defaults-heading">任务默认路由</h2>
        <p className="section-intro">
          翻译默认（低成本、快速、低温度并关闭 thinking）与 AI
          解释默认（更强模型）分别配置。
        </p>
        <DefaultRow
          task="translation"
          label="翻译默认"
          defaultProviderId={snapshot.taskDefaults.translation?.providerId ?? ""}
          defaultModel={snapshot.taskDefaults.translation?.model ?? ""}
          providers={snapshot.providers}
          backend={backend}
        />
        <DefaultRow
          task="explanation"
          label="AI 解释默认"
          defaultProviderId={snapshot.taskDefaults.explanation?.providerId ?? ""}
          defaultModel={snapshot.taskDefaults.explanation?.model ?? ""}
          providers={snapshot.providers}
          backend={backend}
        />
      </section>
    </div>
  );
}
