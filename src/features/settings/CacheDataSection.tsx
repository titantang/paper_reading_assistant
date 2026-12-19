import { useEffect, useState } from "react";
import type { Backend } from "../../lib/backend";
import { FocusTrap } from "../../lib/FocusTrap";
import { formatBytes } from "./cacheFormat";
import { useSettingsStore } from "./settingsStore";

type ConfirmOperation = "extraction" | "translation" | "ai" | null;

export function CacheDataSection({ backend }: { backend: Backend }) {
  const usage = useSettingsStore((state) => state.cacheUsage);
  const status = useSettingsStore((state) => state.cacheStatus);
  const error = useSettingsStore((state) => state.cacheError);
  const feedback = useSettingsStore((state) => state.cacheFeedback);
  const loadCacheUsage = useSettingsStore((state) => state.loadCacheUsage);
  const recomputeCacheUsage = useSettingsStore(
    (state) => state.recomputeCacheUsage,
  );
  const clearExtractionCache = useSettingsStore(
    (state) => state.clearExtractionCache,
  );
  const clearTranslationCache = useSettingsStore(
    (state) => state.clearTranslationCache,
  );
  const clearAiHistory = useSettingsStore((state) => state.clearAiHistory);
  const [confirming, setConfirming] = useState<ConfirmOperation>(null);
  const [translationConfirmed, setTranslationConfirmed] = useState(false);

  useEffect(() => {
    void loadCacheUsage(backend);
  }, [backend, loadCacheUsage]);

  const working = feedback.state === "working";

  const handleConfirmExtraction = async () => {
    const ok = await clearExtractionCache(backend);
    if (ok) setConfirming(null);
  };

  const handleConfirmTranslation = async () => {
    if (!translationConfirmed) return;
    const ok = await clearTranslationCache(backend);
    if (ok) {
      setConfirming(null);
      setTranslationConfirmed(false);
    }
  };

  const handleConfirmAiHistory = async () => {
    const ok = await clearAiHistory(backend);
    if (ok) setConfirming(null);
  };

  const openConfirm = (operation: ConfirmOperation) => {
    setTranslationConfirmed(false);
    setConfirming(operation);
  };

  return (
    <div className="cache-data-section">
      <section aria-labelledby="cache-data-heading">
        <h2 id="cache-data-heading">缓存与数据</h2>
        <p className="section-intro">
          查看并清理缓存和历史数据。清理只影响所选缓存或 AI 对话历史，不会触碰论文、标注、Highlight Note、AI 摘录、阅读进度与设置。
        </p>

        {status === "idle" || status === "loading" ? (
          <p role="status">正在计算缓存与数据占用…</p>
        ) : null}

        {status === "error" && error ? (
          <div className="library-error" role="alert">
            <p>无法计算缓存与数据占用：{error.message}</p>
            <p className="error-kind">
              错误类型：<span>{error.kind}</span>
            </p>
            <button
              type="button"
              onClick={() => void useSettingsStore.getState().loadCacheUsage(backend)}
            >
              重试
            </button>
          </div>
        ) : null}

        {usage ? (
          <dl className="cache-usage-list">
            <div data-testid="cache-usage-extraction">
              <dt>提取/缩略图缓存</dt>
              <dd>
                {formatBytes(usage.extractionCacheBytes)}（共{" "}
                {usage.extractionCacheFiles} 个文件；文本{" "}
                {formatBytes(usage.textCacheBytes)}
                ，{usage.textCacheFiles} 个文件；缩略图{" "}
                {formatBytes(usage.thumbnailCacheBytes)}
                ，{usage.thumbnailCacheFiles} 个文件）
              </dd>
            </div>
            <div data-testid="cache-usage-translation">
              <dt>翻译缓存（Translation Entries）</dt>
              <dd>
                {usage.translationEntryCount} 条 Translation Entries，估算{" "}
                {formatBytes(usage.translationEstimatedBytes)}
              </dd>
            </div>
            <div data-testid="cache-usage-ai">
              <dt>AI 历史</dt>
              <dd>
                {usage.aiThreadCount} 个 AI Threads，{usage.aiMessageCount} 条
                Messages，估算 {formatBytes(usage.aiHistoryEstimatedBytes)}
              </dd>
            </div>
            <div data-testid="cache-usage-library">
              <dt>文库 PDF 与数据库</dt>
              <dd>
                文库 PDF：{usage.libraryPdfCount} 份 PDF（
                {formatBytes(usage.libraryPdfBytes)}）；数据库总占用：
                {formatBytes(usage.databaseBytes)}
              </dd>
            </div>
          </dl>
        ) : null}

        <div className="provider-actions">
          <button
            type="button"
            disabled={working || status === "loading"}
            onClick={() => void recomputeCacheUsage(backend)}
          >
            重新计算
          </button>
          <button
            type="button"
            disabled={working}
            onClick={() => openConfirm("extraction")}
          >
            清理提取/缩略图缓存
          </button>
          <button
            type="button"
            disabled={working}
            onClick={() => openConfirm("translation")}
          >
            清除翻译缓存
          </button>
          <button
            type="button"
            className="danger-button"
            disabled={working}
            onClick={() => openConfirm("ai")}
          >
            清除 AI 历史
          </button>
        </div>

        {confirming === "extraction" ? (
          <FocusTrap
            className="confirm-panel"
            role="alertdialog"
            aria-label="确认清理提取/缩略图缓存"
            onEscape={() => {
              if (!working) setConfirming(null);
            }}
          >
            <p>
              将删除应用缓存目录中的提取文本（text/）与缩略图（thumbs/）文件
              {usage
                ? `，当前占用 ${formatBytes(usage.extractionCacheBytes)}`
                : ""}
              。不会触碰论文、标注、Highlight Note、AI 摘录、阅读进度或设置。
            </p>
            <div className="modal-actions">
              <button
                type="button"
                disabled={working}
                onClick={() => setConfirming(null)}
              >
                取消
              </button>
              <button
                type="button"
                className="danger-button"
                disabled={working}
                onClick={() => void handleConfirmExtraction()}
              >
                确认清理提取/缩略图缓存
              </button>
            </div>
          </FocusTrap>
        ) : null}

        {confirming === "translation" ? (
          <FocusTrap
            className="confirm-panel"
            role="alertdialog"
            aria-label="确认清除翻译缓存"
            onEscape={() => {
              if (!working) {
                setConfirming(null);
                setTranslationConfirmed(false);
              }
            }}
          >
            <p>
              将删除全部{" "}
              {usage ? `${usage.translationEntryCount} 条 ` : ""}Translation
              Entries，之后的页面需要重新请求翻译。Highlight 译文快照不受影响；不会触碰论文、标注、Highlight Note、AI 摘录、阅读进度与设置。
            </p>
            <label className="checkbox-row">
              <input
                type="checkbox"
                checked={translationConfirmed}
                onChange={(event) =>
                  setTranslationConfirmed(event.target.checked)
                }
              />
              我确认清除全部翻译缓存
              {usage ? `（${usage.translationEntryCount} 条）` : ""}
              ，并了解 Highlight 译文快照不受影响
            </label>
            <div className="modal-actions">
              <button
                type="button"
                disabled={working}
                onClick={() => {
                  setConfirming(null);
                  setTranslationConfirmed(false);
                }}
              >
                取消
              </button>
              <button
                type="button"
                className="danger-button"
                disabled={working || !translationConfirmed}
                onClick={() => void handleConfirmTranslation()}
              >
                确认清除翻译缓存
              </button>
            </div>
          </FocusTrap>
        ) : null}

        {confirming === "ai" ? (
          <FocusTrap
            className="confirm-panel"
            role="alertdialog"
            aria-label="确认清除 AI 历史"
            onEscape={() => {
              if (!working) setConfirming(null);
            }}
          >
            <p>
              将删除全部{" "}
              {usage
                ? `${usage.aiThreadCount} 个 AI Threads、${usage.aiMessageCount} 条 `
                : ""}
              Messages，并取消进行中的 AI 请求（取消结果会在完成后提示）。将保留已保存的
              AI Excerpts；不会触碰论文、标注、Highlight Note、阅读进度与设置。
            </p>
            <div className="modal-actions">
              <button
                type="button"
                disabled={working}
                onClick={() => setConfirming(null)}
              >
                取消
              </button>
              <button
                type="button"
                className="danger-button"
                disabled={working}
                onClick={() => void handleConfirmAiHistory()}
              >
                确认清除 AI 历史
              </button>
            </div>
          </FocusTrap>
        ) : null}

        <div className="card-feedback" aria-live="polite">
          {feedback.message ? (
            feedback.state === "error" && feedback.error ? (
              <p className="inline-error" role="alert">
                {feedback.message}
                <span className="error-kind-inline">
                  （错误类型：{feedback.error.kind}）
                </span>
              </p>
            ) : (
              <p
                className={feedback.state === "done" ? "success-text" : undefined}
                role="status"
              >
                {feedback.message}
              </p>
            )
          ) : null}
        </div>
      </section>
    </div>
  );
}
