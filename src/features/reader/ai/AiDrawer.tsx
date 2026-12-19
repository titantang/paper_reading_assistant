import { useEffect, useMemo, useRef, useState } from "react";
import {
  isSettingsAction,
  parseSettingsAction,
  type AppErrorEnvelope,
  type SettingsSection,
} from "../../../lib/errors";
import type { ProviderSummary } from "../../settings/types";
import { AiMarkdown } from "./AiMarkdown";
import type {
  AiAnchorSnapshot,
  AiContextOptions,
  AiExcerptView,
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

const DEFAULT_CONTEXT_OPTIONS: AiContextOptions = {
  includeAdjacentBlocks: false,
  includeCurrentPage: false,
  includeFullPaper: false,
};

const SUGGESTION_PROMPTS: Array<{ label: string; prompt: string }> = [
  { label: "用三句话解释方法", prompt: "用三句话解释这篇论文的方法" },
  { label: "论文局限性", prompt: "这篇论文的局限性是什么？" },
  { label: "解释当前内容", prompt: "请解释这段内容。" },
];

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
  excerpts: AiExcerptView[];
  excerptBusy: boolean;
  excerptError: AppErrorEnvelope | null;
  onPreviewContext: (
    question: string,
    options: AiContextOptions,
  ) => Promise<AiPayloadPreview | null>;
  onClose: () => void;
  onNewQuestion: () => void;
  onSelectThread: (threadId: string) => void;
  onAsk: (question: string, options?: AiContextOptions) => void;
  onStop: () => void;
  onRegenerate: (assistantMessageId: string) => void;
  onSaveExcerpt: (assistantMessageId: string) => Promise<void> | void;
  onUpdateExcerpt: (
    excerptId: string,
    assistantMessageId: string,
  ) => Promise<void> | void;
  onEditExcerpt: (
    excerptId: string,
    input: { questionMarkdown?: string; answerMarkdown?: string },
  ) => Promise<void> | void;
  onDeleteExcerpt: (excerptId: string) => Promise<void> | void;
  onSwitchModel: (providerId: string, model: string) => Promise<void> | void;
  onOpenSettings?: (section?: SettingsSection) => void;
  onOpenModelSwitcher?: () => void;
}

interface AiExcerptCardProps {
  excerpt: AiExcerptView;
  editing: boolean;
  editQuestion: string;
  editAnswer: string;
  busy: boolean;
  onStartEdit: (excerpt: AiExcerptView) => void;
  onEditQuestionChange: (value: string) => void;
  onEditAnswerChange: (value: string) => void;
  onSaveEdit: (excerpt: AiExcerptView) => void;
  onCancelEdit: () => void;
  onDelete: (excerpt: AiExcerptView) => void;
}

function AiExcerptCard({
  excerpt,
  editing,
  editQuestion,
  editAnswer,
  busy,
  onStartEdit,
  onEditQuestionChange,
  onEditAnswerChange,
  onSaveEdit,
  onCancelEdit,
  onDelete,
}: AiExcerptCardProps) {
  return (
    <div
      className="ai-excerpt-card"
      data-testid={`ai-excerpt-${excerpt.id}`}
    >
      <div className="ai-excerpt-header">
        <strong>AI Excerpt</strong>
        <span className="ai-excerpt-model">
          {excerpt.modelId} · prompt {excerpt.promptVersion}
        </span>
      </div>
      {editing ? (
        <div className="ai-excerpt-editor">
          <label className="ai-excerpt-field">
            <span>编辑摘录问题</span>
            <textarea
              aria-label="编辑摘录问题"
              value={editQuestion}
              rows={2}
              onChange={(event) => onEditQuestionChange(event.target.value)}
            />
          </label>
          <label className="ai-excerpt-field">
            <span>编辑摘录回答</span>
            <textarea
              aria-label="编辑摘录回答"
              value={editAnswer}
              rows={5}
              onChange={(event) => onEditAnswerChange(event.target.value)}
            />
          </label>
          <div className="ai-excerpt-actions">
            <button
              type="button"
              className="primary-button"
              disabled={busy || !editAnswer.trim()}
              onClick={() => onSaveEdit(excerpt)}
            >
              保存编辑
            </button>
            <button type="button" disabled={busy} onClick={onCancelEdit}>
              取消编辑
            </button>
          </div>
        </div>
      ) : (
        <>
          <p className="ai-excerpt-question">问：{excerpt.questionMarkdown}</p>
          <AiMarkdown content={excerpt.answerMarkdown} />
          <div className="ai-excerpt-actions">
            <button
              type="button"
              disabled={busy}
              onClick={() => onStartEdit(excerpt)}
            >
              编辑摘录
            </button>
            <button
              type="button"
              className="danger-button"
              disabled={busy}
              onClick={() => onDelete(excerpt)}
            >
              删除摘录
            </button>
          </div>
        </>
      )}
    </div>
  );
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
  onOpenSettings?: (section?: SettingsSection) => void;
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
      {error.kind === "offline" ? (
        <p className="ai-offline-status" role="status">
          <span aria-hidden="true">⚠</span> 当前离线：回答未完成，失败轮已保留在聊天历史中；请检查网络后手动重试，不会在后台自动重试或排队。
        </p>
      ) : null}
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
        <button
          type="button"
          onClick={() =>
            onOpenSettings(parseSettingsAction(error.action) ?? "providers")
          }
        >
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
  excerpts,
  excerptBusy,
  excerptError,
  onPreviewContext,
  onClose,
  onNewQuestion,
  onSelectThread,
  onAsk,
  onStop,
  onRegenerate,
  onSaveExcerpt,
  onUpdateExcerpt,
  onEditExcerpt,
  onDeleteExcerpt,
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
  const [contextOptions, setContextOptions] = useState<AiContextOptions>(
    DEFAULT_CONTEXT_OPTIONS,
  );
  const [draftPreview, setDraftPreview] = useState<AiPayloadPreview | null>(
    null,
  );
  const [previewLoading, setPreviewLoading] = useState(false);
  const [editingExcerptId, setEditingExcerptId] = useState<string | null>(null);
  const [editQuestion, setEditQuestion] = useState("");
  const [editAnswer, setEditAnswer] = useState("");
  const suppressPreviewRef = useRef(false);
  const previewSeqRef = useRef(0);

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
  const anchorKey = threadAnchor?.anchorKey ?? "";

  useEffect(() => {
    setDraft("");
    setContextOptions(DEFAULT_CONTEXT_OPTIONS);
    setDraftPreview(null);
    setEditingExcerptId(null);
  }, [thread?.id, anchorKey]);

  useEffect(() => {
    if (!threadAnchor) {
      setDraftPreview(null);
      setPreviewLoading(false);
      return;
    }
    if (busy || streaming) return;
    if (suppressPreviewRef.current) {
      suppressPreviewRef.current = false;
      return;
    }
    const seq = ++previewSeqRef.current;
    const timer = setTimeout(() => {
      setPreviewLoading(true);
      Promise.resolve(onPreviewContext(draft.trim(), contextOptions))
        .then((result) => {
          if (seq !== previewSeqRef.current) return;
          setDraftPreview(result);
          setPreviewLoading(false);
        })
        .catch(() => {
          if (seq !== previewSeqRef.current) return;
          setDraftPreview(null);
          setPreviewLoading(false);
        });
    }, 80);
    return () => clearTimeout(timer);
    // Recompute the pre-send preview when the draft/options/thread change.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [anchorKey, contextOptions, draft, onPreviewContext, thread?.id, threadAnchor]);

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

  const optionsSnapshot = (): AiContextOptions => ({
    includeAdjacentBlocks: Boolean(contextOptions.includeAdjacentBlocks),
    includeCurrentPage: Boolean(contextOptions.includeCurrentPage),
    includeFullPaper: Boolean(contextOptions.includeFullPaper),
  });

  const resetAfterAsk = () => {
    suppressPreviewRef.current = true;
    setDraft("");
    setContextOptions(DEFAULT_CONTEXT_OPTIONS);
    setDraftPreview(null);
    setPreviewLoading(false);
  };

  const handleSubmit = (event: React.FormEvent) => {
    event.preventDefault();
    const question = draft.trim();
    if (!question || !header.configured || busy || streaming) return;
    const options = optionsSnapshot();
    resetAfterAsk();
    onAsk(question, options);
  };

  const handleSuggestion = (prompt: string) => {
    if (!header.configured || busy || streaming) return;
    const options = optionsSnapshot();
    resetAfterAsk();
    onAsk(prompt, options);
  };

  const handleToggleContextOption = (
    key: keyof AiContextOptions,
    checked: boolean,
  ) => {
    setDraftPreview(null);
    setContextOptions((previous) => ({
      ...previous,
      [key]: checked,
    }));
  };

  const startEditExcerpt = (excerpt: AiExcerptView) => {
    setEditingExcerptId(excerpt.id);
    setEditQuestion(excerpt.questionMarkdown);
    setEditAnswer(excerpt.answerMarkdown);
  };

  const saveEditExcerpt = (excerpt: AiExcerptView) => {
    void Promise.resolve(
      onEditExcerpt(excerpt.id, {
        questionMarkdown: editQuestion,
        answerMarkdown: editAnswer,
      }),
    )
      .then(() => {
        setEditingExcerptId((current) =>
          current === excerpt.id ? null : current,
        );
      })
      .catch(() => {});
  };

  const hasMessages = Boolean(thread && thread.messages.length > 0);
  const routeMessage = header.configured ? null : header.message;
  const shownPreview = draftPreview ?? preview;
  const previewMetadata = shownPreview?.metadata;
  const fullPaperSelected = Boolean(contextOptions.includeFullPaper);
  const contextBonusSelected = Boolean(
    contextOptions.includeAdjacentBlocks || contextOptions.includeCurrentPage,
  );
  const inlineExcerptIds = new Set(
    (thread?.messages ?? [])
      .filter((message) => message.role === "assistant")
      .map((message) =>
        excerpts.find((excerpt) => excerpt.sourceMessageId === message.id),
      )
      .filter((excerpt): excerpt is AiExcerptView => Boolean(excerpt))
      .map((excerpt) => excerpt.id),
  );
  const otherExcerpts = excerpts.filter(
    (excerpt) => !inlineExcerptIds.has(excerpt.id),
  );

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
                <button
                  type="button"
                  onClick={() => onOpenSettings("providers")}
                >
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
            <button
              type="button"
              onClick={() =>
                onOpenSettings(
                  parseSettingsAction(header.action ?? undefined) ??
                    "providers",
                )
              }
            >
              打开设置
            </button>
          ) : null}
        </div>
      ) : null}

      {error ? (
        <div className="ai-error-banner" role="alert">
          {error.kind === "offline" ? (
            <p className="ai-offline-status" role="status">
              <span aria-hidden="true">⚠</span> 当前离线：无法连接 Provider；已保留失败轮，请检查网络后手动重试（无后台队列）。
            </p>
          ) : null}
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
            <button
              type="button"
              onClick={() =>
                onOpenSettings(
                  parseSettingsAction(error.action) ?? "providers",
                )
              }
            >
              打开设置
            </button>
          ) : null}
        </div>
      ) : null}

      {excerptError ? (
        <div className="ai-error-banner" role="alert">
          <span>
            AI 摘录操作失败：{excerptError.message}
            <span className="error-kind-inline">（{excerptError.kind}）</span>
          </span>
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
          const directExcerpt = excerpts.find(
            (excerpt) => excerpt.sourceMessageId === message.id,
          );
          const turnExcerpt =
            directExcerpt || !message.inReplyToId || !thread
              ? undefined
              : excerpts.find(
                  (excerpt) =>
                    excerpt.sourceThreadId === thread.id &&
                    excerpt.sourceQuestionMessageId === message.inReplyToId,
                );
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
                  {message.status === "complete" ? (
                    directExcerpt ? (
                      <button type="button" disabled>
                        已保存到 Obsidian
                      </button>
                    ) : turnExcerpt ? (
                      <button
                        type="button"
                        onClick={() =>
                          void onUpdateExcerpt(turnExcerpt.id, message.id)
                        }
                        disabled={busy || streaming || excerptBusy}
                      >
                        更新已保存摘录
                      </button>
                    ) : (
                      <button
                        type="button"
                        onClick={() => void onSaveExcerpt(message.id)}
                        disabled={busy || streaming || excerptBusy}
                      >
                        保存到 Obsidian
                      </button>
                    )
                  ) : null}
                </div>
              ) : null}
              {directExcerpt ? (
                <AiExcerptCard
                  excerpt={directExcerpt}
                  editing={editingExcerptId === directExcerpt.id}
                  editQuestion={editQuestion}
                  editAnswer={editAnswer}
                  busy={excerptBusy}
                  onStartEdit={startEditExcerpt}
                  onEditQuestionChange={setEditQuestion}
                  onEditAnswerChange={setEditAnswer}
                  onSaveEdit={saveEditExcerpt}
                  onCancelEdit={() => setEditingExcerptId(null)}
                  onDelete={(excerpt) => {
                    if (editingExcerptId === excerpt.id) {
                      setEditingExcerptId(null);
                    }
                    void onDeleteExcerpt(excerpt.id);
                  }}
                />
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

      {otherExcerpts.length > 0 ? (
        <section className="ai-excerpts-section" aria-label="已保存 AI 摘录">
          <h3>已保存 AI 摘录</h3>
          {otherExcerpts.map((excerpt) => (
            <AiExcerptCard
              key={excerpt.id}
              excerpt={excerpt}
              editing={editingExcerptId === excerpt.id}
              editQuestion={editQuestion}
              editAnswer={editAnswer}
              busy={excerptBusy}
              onStartEdit={startEditExcerpt}
              onEditQuestionChange={setEditQuestion}
              onEditAnswerChange={setEditAnswer}
              onSaveEdit={saveEditExcerpt}
              onCancelEdit={() => setEditingExcerptId(null)}
              onDelete={(item) => {
                if (editingExcerptId === item.id) {
                  setEditingExcerptId(null);
                }
                void onDeleteExcerpt(item.id);
              }}
            />
          ))}
        </section>
      ) : null}

      <div className="ai-suggestions" role="group" aria-label="建议词">
        {SUGGESTION_PROMPTS.map((suggestion) => (
          <button
            key={suggestion.label}
            type="button"
            onClick={() => handleSuggestion(suggestion.prompt)}
            disabled={!header.configured || busy || streaming}
          >
            {suggestion.label}
          </button>
        ))}
      </div>

      <section className="ai-context-options" aria-label="添加更多上下文">
        <h3>添加更多上下文</h3>
        <div className="ai-context-option-row">
          <label>
            <input
              type="checkbox"
              checked={Boolean(contextOptions.includeAdjacentBlocks)}
              disabled={busy || streaming}
              onChange={(event) =>
                handleToggleContextOption(
                  "includeAdjacentBlocks",
                  event.target.checked,
                )
              }
            />
            相邻块
          </label>
          <label>
            <input
              type="checkbox"
              checked={Boolean(contextOptions.includeCurrentPage)}
              disabled={busy || streaming}
              onChange={(event) =>
                handleToggleContextOption(
                  "includeCurrentPage",
                  event.target.checked,
                )
              }
            />
            当前页
          </label>
          <label>
            <input
              type="checkbox"
              checked={fullPaperSelected}
              disabled={busy || streaming}
              onChange={(event) =>
                handleToggleContextOption(
                  "includeFullPaper",
                  event.target.checked,
                )
              }
            />
            整篇文本
          </label>
        </div>
        {contextBonusSelected ? (
          <p className="ai-context-warning" role="status">
            已选更多上下文：将发送约{" "}
            {previewMetadata?.sourceChars ?? "若干"} 字符 / 约{" "}
            {shownPreview?.estimatedInputTokens ?? "?"} tokens。
          </p>
        ) : null}
        {fullPaperSelected ? (
          <p className="ai-context-warning ai-context-warning-strong" role="alert">
            {previewMetadata
              ? `整篇文本约 ${previewMetadata.sourceChars} 字符 / 约 ${shownPreview?.estimatedInputTokens ?? previewMetadata.estimatedInputTokens} tokens，将发送整篇论文内容，请确认模型上下文窗口足够。`
              : "将发送整篇论文文本，可能较大；请确认模型上下文窗口足够。"}
          </p>
        ) : null}
      </section>

      <details className="ai-context-preview">
        <summary>发送的内容</summary>
        {shownPreview ? (
          <div className="ai-context-preview-body">
            <p className="ai-context-meta">
              锚点：{shownPreview.metadata.anchorKind}
              {typeof shownPreview.metadata.pageIndex === "number"
                ? ` · 第 ${shownPreview.metadata.pageIndex + 1} 页`
                : ""}{" "}
              · 范围：{shownPreview.metadata.scope} · 包含 Text Block{" "}
              {shownPreview.metadata.includedBlockCount} · 历史{" "}
              {shownPreview.metadata.historyMessageCount} 条 · 约{" "}
              {shownPreview.estimatedInputTokens} tokens · prompt{" "}
              {shownPreview.metadata.promptVersion}
            </p>
            <div className="ai-preview-block">
              <strong>System prompt</strong>
              <pre>{shownPreview.systemPrompt}</pre>
            </div>
            {shownPreview.messages.map((message, index) => (
              <div key={`${message.role}-${index}`} className="ai-preview-block">
                <strong>{message.role === "user" ? "User" : "Assistant"}</strong>
                <pre>{message.content}</pre>
              </div>
            ))}
          </div>
        ) : previewLoading ? (
          <p className="field-hint">正在准备发送内容预览…</p>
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
