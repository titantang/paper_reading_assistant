import { useEffect, useMemo, useState } from "react";
import type { AppErrorEnvelope } from "../../../lib/errors";
import { isSettingsAction } from "../../../lib/errors";
import type { ProviderSummary } from "../../settings/types";
import { AiMarkdown } from "./AiMarkdown";
import type {
  AiAnchorSnapshot,
  AiMessageView,
  AiPayloadPreview,
  AiRouteInfo,
  AiThreadDetail,
  AiThreadSummary,
} from "./types";

const ANCHOR_LABELS: Record<AiAnchorSnapshot["kind"], string> = {
  highlight: "高亮",
  selection: "选区",
  text_block: "Text Block",
  page: "页面",
  paper: "整篇论文",
};

export interface AiPendingModel {
  providerId: string;
  model: string;
}

export interface AiDrawerProps {
  anchor: AiAnchorSnapshot | null;
  thread: AiThreadDetail | null;
  threads: AiThreadSummary[];
  routeInfo: AiRouteInfo | null;
  pendingModel: AiPendingModel | null;
  providers: ProviderSummary[];
  busy: boolean;
  streaming: boolean;
  streamingAssistantId: string | null;
  streamingJobId: string | null;
  error: AppErrorEnvelope | null;
  preview: AiPayloadPreview | null;
  onClose: () => void;
  onNewQuestion: () => void;
  onSelectThread: (threadId: string) => void;
  onAsk: (question: string) => void;
  onStop: () => void;
  onRegenerate: (assistantMessageId: string) => void;
  onSwitchModel: (providerId: string, model: string) => Promise<void> | void;
  onOpenSettings?: () => void;
  onOpenModelSwitcher?: () => void;
}

function formatTimestamp(raw: string): string {
  if (!raw) return "";
  return raw.replace("T", " ").replace(/\.\d+Z$/, "Z").slice(0, 16);
}

function providerNeedsKey(provider: ProviderSummary): boolean {
  return !provider.local && !provider.hasKey;
}

function isUsableProvider(provider: ProviderSummary): boolean {
  if (!provider.saved) return false;
  if (provider.local) return provider.enabled;
  return !providerNeedsKey(provider);
}

interface ActiveHeaderModel {
  providerId: string | null;
  providerLabel: string | null;
  model: string | null;
  local: boolean;
  cloud: boolean;
  deepseekRisk: boolean;
  configured: boolean;
  message: string | null;
  action: string | null;
  provider: ProviderSummary | null;
}

function resolveHeaderModel(
  thread: AiThreadDetail | null,
  routeInfo: AiRouteInfo | null,
  pendingModel: AiPendingModel | null,
  providers: ProviderSummary[],
): ActiveHeaderModel {
  if (pendingModel && !thread) {
    const provider =
      providers.find((item) => item.id === pendingModel.providerId) ?? null;
    return {
      providerId: pendingModel.providerId,
      providerLabel: provider?.label ?? pendingModel.providerId,
      model: pendingModel.model,
      local: provider?.local ?? false,
      cloud: provider?.cloud ?? !(provider?.local ?? false),
      deepseekRisk: provider?.deepseekRisk ?? false,
      configured: Boolean(provider) && Boolean(pendingModel.model.trim()),
      message: null,
      action: null,
      provider,
    };
  }
  if (thread) {
    const route = thread.route;
    return {
      providerId: route.providerId,
      providerLabel: route.providerLabel ?? route.providerId,
      model: route.model,
      local: route.local,
      cloud: route.cloud,
      deepseekRisk: route.deepseekRisk,
      configured: route.configured,
      message: route.message,
      action: route.action,
      provider: route.provider,
    };
  }
  if (routeInfo) {
    return {
      providerId: routeInfo.providerId,
      providerLabel: routeInfo.providerLabel ?? routeInfo.providerId,
      model: routeInfo.model,
      local: routeInfo.local,
      cloud: routeInfo.cloud,
      deepseekRisk: routeInfo.deepseekRisk,
      configured: routeInfo.configured,
      message: routeInfo.message,
      action: routeInfo.action,
      provider: routeInfo.provider,
    };
  }
  return {
    providerId: null,
    providerLabel: null,
    model: null,
    local: false,
    cloud: false,
    deepseekRisk: false,
    configured: false,
    message: "正在读取 AI 解释配置…",
    action: null,
    provider: null,
  };
}

function MessageError({
  message,
  onOpenSettings,
}: {
  message: AiMessageView;
  onOpenSettings?: () => void;
}) {
  const error = message.error;
  if (!error || message.status === "superseded") return null;
  if (error.kind === "cancelled") {
    return (
      <p className="ai-cancelled-note" role="status">
        已停止，回答不完整。
      </p>
    );
  }
  return (
    <div className="ai-message-error" role="alert">
      <span>
        {error.message}
        <span className="error-kind-inline">（{error.kind}）</span>
      </span>
      {typeof error.retryAfterSec === "number" ? (
        <span className="ai-retry-after">
          请等待 {error.retryAfterSec} 秒后重试
        </span>
      ) : null}
      {onOpenSettings && isSettingsAction(error.action) ? (
        <button type="button" onClick={onOpenSettings}>
          打开设置
        </button>
      ) : null}
    </div>
  );
}

export function AiDrawer({
  anchor,
  thread,
  threads,
  routeInfo,
  pendingModel,
  providers,
  busy,
  streaming,
  streamingAssistantId,
  streamingJobId,
  error,
  preview,
  onClose,
  onNewQuestion,
  onSelectThread,
  onAsk,
  onStop,
  onRegenerate,
  onSwitchModel,
  onOpenSettings,
  onOpenModelSwitcher,
}: AiDrawerProps) {
  const [draft, setDraft] = useState("");
  const [modelSwitcherOpen, setModelSwitcherOpen] = useState(false);
  const [selectedProviderId, setSelectedProviderId] = useState("");
  const [modelDraft, setModelDraft] = useState("");
  const [modelSaving, setModelSaving] = useState(false);
  const [modelError, setModelError] = useState<string | null>(null);

  const header = useMemo(
    () => resolveHeaderModel(thread, routeInfo, pendingModel, providers),
    [pendingModel, providers, routeInfo, thread],
  );
  const usableProviders = useMemo(
    () => providers.filter(isUsableProvider),
    [providers],
  );
  const chipText = `${header.providerLabel ?? "未配置解释模型"} · ${header.model ?? "未选择模型"}`;
  const threadAnchor = thread?.anchor ?? anchor;

  useEffect(() => {
    if (!modelSwitcherOpen) return;
    const currentId =
      header.providerId && usableProviders.some((p) => p.id === header.providerId)
        ? header.providerId
        : (usableProviders[0]?.id ?? "");
    setSelectedProviderId(currentId);
    const selected = usableProviders.find((p) => p.id === currentId);
    setModelDraft(
      currentId === header.providerId && header.model
        ? header.model
        : (selected?.models[0] ?? ""),
    );
    setModelError(null);
    // Reinitialize only when the switcher opens or the current model changes.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [modelSwitcherOpen, header.providerId, header.model]);

  const selectedProvider =
    usableProviders.find((provider) => provider.id === selectedProviderId) ??
    null;

  const handleToggleModelSwitcher = () => {
    if (!modelSwitcherOpen) {
      onOpenModelSwitcher?.();
    }
    setModelSwitcherOpen((open) => !open);
  };

  const handleProviderChange = (providerId: string) => {
    setSelectedProviderId(providerId);
    const provider = usableProviders.find((item) => item.id === providerId);
    setModelDraft(
      provider?.models[0] ??
        (providerId === header.providerId ? (header.model ?? "") : ""),
    );
  };

  const handleApplyModel = async () => {
    if (!selectedProvider || !modelDraft.trim()) return;
    setModelSaving(true);
    setModelError(null);
    try {
      await onSwitchModel(selectedProvider.id, modelDraft.trim());
      setModelSwitcherOpen(false);
    } catch (caught: unknown) {
      const envelope = caught as AppErrorEnvelope;
      setModelError(
        typeof envelope?.message === "string"
          ? envelope.message
          : "切换模型失败",
      );
    } finally {
      setModelSaving(false);
    }
  };

  const handleSubmit = (event: React.FormEvent) => {
    event.preventDefault();
    const question = draft.trim();
    if (!question || !header.configured || busy || streaming) return;
    setDraft("");
    onAsk(question);
  };

  const hasMessages = Boolean(thread && thread.messages.length > 0);
  const routeMessage = header.configured ? null : header.message;

  return (
    <aside className="ai-drawer" aria-label="AI 解释">
      <header className="ai-drawer-header">
        <h2>✦ AI 解释</h2>
        <button
          type="button"
          className="ai-model-chip"
          aria-label={`切换模型：${chipText}`}
          aria-expanded={modelSwitcherOpen}
          onClick={handleToggleModelSwitcher}
        >
          <span>{chipText}</span>
          {header.providerId ? (
            <span
              className={
                header.local ? "badge badge-local" : "badge badge-cloud"
              }
            >
              {header.local ? "本地" : "云端"}
            </span>
          ) : null}
        </button>
        {header.deepseekRisk ? (
          <span className="badge badge-danger">DeepSeek 风险提示</span>
        ) : null}
        <span className="ai-drawer-header-spacer" />
        <button
          type="button"
          onClick={onNewQuestion}
          disabled={busy || streaming || !threadAnchor}
        >
          新问题
        </button>
        <button
          type="button"
          aria-label="关闭 AI 抽屉"
          onClick={onClose}
        >
          关闭
        </button>
      </header>

      {modelSwitcherOpen ? (
        <section
          className="ai-model-switcher"
          aria-label="切换当前线程模型"
        >
          <h3>切换当前线程模型</h3>
          <p className="field-hint">
            仅作用于当前线程的下一轮回答，并记录在该回答上；不会修改默认路由或自动替换模型。
          </p>
          {usableProviders.length === 0 ? (
            <div className="ai-route-missing" role="alert">
              <span>尚未配置可用的 Provider；请先在设置中配置 Provider 与密钥。</span>
              {onOpenSettings ? (
                <button type="button" onClick={onOpenSettings}>
                  打开设置
                </button>
              ) : null}
            </div>
          ) : (
            <>
              <label className="ai-switcher-field">
                <span>Provider</span>
                <select
                  aria-label="选择 Provider"
                  value={selectedProviderId}
                  onChange={(event) => handleProviderChange(event.target.value)}
                >
                  {usableProviders.map((provider) => (
                    <option key={provider.id} value={provider.id}>
                      {provider.label}
                      {provider.local ? "（本地）" : "（云端）"}
                    </option>
                  ))}
                </select>
              </label>
              <label className="ai-switcher-field">
                <span>模型名</span>
                <input
                  aria-label="模型名"
                  list="ai-model-options"
                  value={modelDraft}
                  placeholder="可输入或选择模型名"
                  onChange={(event) => setModelDraft(event.target.value)}
                />
                <datalist id="ai-model-options">
                  {(selectedProvider?.models ?? []).map((model) => (
                    <option key={model} value={model} />
                  ))}
                </datalist>
              </label>
              {selectedProvider?.cloud &&
              !selectedProvider.privacy.acknowledged ? (
                <p className="notice-warning">
                  该云端 Provider 尚未确认隐私披露；发送前会先显示披露确认。
                </p>
              ) : null}
              {modelError ? (
                <p className="inline-error" role="alert">
                  {modelError}
                </p>
              ) : null}
              <div className="ai-switcher-actions">
                <button
                  type="button"
                  onClick={() => setModelSwitcherOpen(false)}
                  disabled={modelSaving}
                >
                  取消
                </button>
                <button
                  type="button"
                  className="primary-button"
                  onClick={() => void handleApplyModel()}
                  disabled={modelSaving || !selectedProvider || !modelDraft.trim()}
                >
                  {modelSaving ? "正在切换…" : "应用模型"}
                </button>
              </div>
            </>
          )}
        </section>
      ) : null}

      {threadAnchor ? (
        <div className="ai-anchor-summary" aria-label="AI 锚点">
          <span className="ai-anchor-kind">
            锚点：{ANCHOR_LABELS[threadAnchor.kind]}
            {typeof threadAnchor.pageIndex === "number"
              ? ` · 第 ${threadAnchor.pageIndex + 1} 页`
              : ""}
          </span>
          {threadAnchor.quote ? (
            <span className="ai-anchor-quote">
              “{threadAnchor.quote.slice(0, 120)}
              {threadAnchor.quote.length > 120 ? "…" : ""}”
            </span>
          ) : null}
        </div>
      ) : null}

      {threads.length > 1 ? (
        <label className="ai-thread-selector">
          <span>历史线程</span>
          <select
            aria-label="选择 AI 线程"
            value={thread?.id ?? ""}
            onChange={(event) => onSelectThread(event.target.value)}
            disabled={busy || streaming}
          >
            {threads.map((item) => (
              <option key={item.id} value={item.id}>
                {(item.lastQuestionPreview || "新问题").slice(0, 48)} ·{" "}
                {formatTimestamp(item.updatedAt)}
              </option>
            ))}
          </select>
        </label>
      ) : null}

      {routeMessage && !error ? (
        <div className="ai-route-missing" role="alert">
          <span>{routeMessage}</span>
          {onOpenSettings ? (
            <button type="button" onClick={onOpenSettings}>
              打开设置
            </button>
          ) : null}
        </div>
      ) : null}

      {error ? (
        <div className="ai-error-banner" role="alert">
          <span>
            {error.message}
            <span className="error-kind-inline">（{error.kind}）</span>
          </span>
          {typeof error.retryAfterSec === "number" ? (
            <span className="ai-retry-after">
              请等待 {error.retryAfterSec} 秒后重试
            </span>
          ) : null}
          {onOpenSettings && isSettingsAction(error.action) ? (
            <button type="button" onClick={onOpenSettings}>
              打开设置
            </button>
          ) : null}
        </div>
      ) : null}

      <div className="ai-messages" aria-live="polite">
        {!hasMessages ? (
          <div className="ai-empty">
            <p>
              选中正文里的任意段落或高亮后点击「问 AI」，或直接在这里就当前页提问。
              上下文只会发送锚定文字、所在/相邻段落、论文元数据与页码；默认绝不发送整份
              PDF。
            </p>
          </div>
        ) : null}
        {thread?.messages.map((message) => {
          if (message.role === "user") {
            return (
              <div
                key={message.id}
                className="ai-message ai-message-user"
                data-testid={`ai-message-${message.id}`}
              >
                <div className="ai-user-bubble">{message.contentMarkdown}</div>
              </div>
            );
          }
          const isStreamingHere =
            streaming &&
            streamingAssistantId === message.id &&
            message.status !== "superseded";
          return (
            <div
              key={message.id}
              className={`ai-message ai-message-assistant ai-status-${message.status}`}
              data-testid={`ai-message-${message.id}`}
              data-status={message.status}
            >
              <div className="ai-assistant-bubble">
                <div className="ai-message-meta">
                  <span className="ai-message-role">AI</span>
                  {message.modelId ? (
                    <span className="ai-message-model">{message.modelId}</span>
                  ) : null}
                  {message.status === "superseded" ? (
                    <span className="ai-message-tag">已被取代</span>
                  ) : null}
                  {message.status === "incomplete" && !isStreamingHere ? (
                    <span className="ai-message-tag">不完整</span>
                  ) : null}
                  {message.status === "failed" ? (
                    <span className="ai-message-tag">失败</span>
                  ) : null}
                  {message.promptVersion ? (
                    <span className="ai-message-prompt">
                      prompt: {message.promptVersion}
                    </span>
                  ) : null}
                </div>
                {message.contentMarkdown ? (
                  <AiMarkdown content={message.contentMarkdown} />
                ) : message.status === "failed" ? (
                  <p className="ai-empty-answer">未收到回答。</p>
                ) : null}
                {isStreamingHere ? (
                  <span className="ai-stream-cursor" aria-hidden="true">
                    ▍
                  </span>
                ) : null}
                {message.tokenUsage ? (
                  <span className="ai-token-usage">
                    tokens: 输入 {message.tokenUsage.inputTokens ?? "?"} / 输出{" "}
                    {message.tokenUsage.outputTokens ?? "?"}
                    {message.tokenUsage.estimated ? "（估算）" : ""}
                  </span>
                ) : null}
              </div>
              <MessageError message={message} onOpenSettings={onOpenSettings} />
              {message.status !== "superseded" ? (
                <div className="ai-message-actions">
                  {message.status === "incomplete" ||
                  message.status === "failed" ? (
                    <button
                      type="button"
                      onClick={() => onRegenerate(message.id)}
                      disabled={busy || streaming}
                    >
                      重试
                    </button>
                  ) : null}
                  <button
                    type="button"
                    onClick={() => onRegenerate(message.id)}
                    disabled={busy || streaming}
                  >
                    重新生成
                  </button>
                </div>
              ) : null}
            </div>
          );
        })}
        {streaming ? (
          <p className="ai-streaming-status" role="status">
            正在生成回答…
          </p>
        ) : null}
      </div>

      <details className="ai-context-preview">
        <summary>发送的内容</summary>
        {preview ? (
          <div className="ai-context-preview-body">
            <p className="ai-context-meta">
              锚点：{preview.metadata.anchorKind}
              {typeof preview.metadata.pageIndex === "number"
                ? ` · 第 ${preview.metadata.pageIndex + 1} 页`
                : ""}{" "}
              · 包含 Text Block {preview.metadata.includedBlockCount} · 历史{" "}
              {preview.metadata.historyMessageCount} 条 · 约{" "}
              {preview.estimatedInputTokens} tokens · prompt{" "}
              {preview.metadata.promptVersion}
            </p>
            <div className="ai-preview-block">
              <strong>System prompt</strong>
              <pre>{preview.systemPrompt}</pre>
            </div>
            {preview.messages.map((message, index) => (
              <div key={`${message.role}-${index}`} className="ai-preview-block">
                <strong>{message.role === "user" ? "User" : "Assistant"}</strong>
                <pre>{message.content}</pre>
              </div>
            ))}
          </div>
        ) : (
          <p className="field-hint">发送问题后可查看当轮实际发送内容。</p>
        )}
      </details>

      <form className="ai-composer" onSubmit={handleSubmit}>
        <input
          aria-label="AI 追问"
          placeholder="就当前锚点继续追问…"
          value={draft}
          onChange={(event) => setDraft(event.target.value)}
          disabled={!header.configured || busy || streaming}
        />
        {streaming ? (
          <button
            type="button"
            onClick={onStop}
            disabled={!streamingJobId}
          >
            停止
          </button>
        ) : null}
        <button
          type="submit"
          className="primary-button"
          disabled={
            !header.configured || busy || streaming || !draft.trim()
          }
        >
          发送
        </button>
      </form>
    </aside>
  );
}
