import { useEffect, useId, useRef, useState } from "react";
import type { AppErrorEnvelope } from "../../lib/errors";
import { useFocusTrap } from "../../lib/useFocusTrap";
import type { ProviderSummary } from "./types";

interface PrivacyDisclosureModalProps {
  provider: ProviderSummary;
  /** When true, shows the explicit "我已知悉并继续" confirmation flow. */
  acknowledge: boolean;
  busy?: boolean;
  error?: AppErrorEnvelope | null;
  onCancel: () => void;
  onConfirm?: () => void | Promise<void>;
}

export function PrivacyDisclosureModal({
  provider,
  acknowledge,
  busy = false,
  error = null,
  onCancel,
  onConfirm,
}: PrivacyDisclosureModalProps) {
  const titleId = useId();
  const dialogRef = useRef<HTMLDivElement>(null);
  const [deepseekChecked, setDeepseekChecked] = useState(false);
  const disclosure = provider.privacy.disclosure;
  const isDeepseek = Boolean(provider.deepseekRisk || disclosure.deepseekWarning);
  const confirmDisabled = busy || (isDeepseek && !deepseekChecked);

  useFocusTrap(dialogRef, { active: true, onEscape: onCancel });

  useEffect(() => {
    setDeepseekChecked(false);
  }, [provider.id, provider.baseUrl]);

  return (
    <div className="modal-backdrop">
      <div
        ref={dialogRef}
        className="modal-panel privacy-modal"
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        tabIndex={-1}
      >
        <h2 id={titleId}>云端隐私披露 — {provider.label}</h2>
        <p className="disclosure-version">
          披露文案版本：<code>{disclosure.version}</code>
        </p>

        {provider.privacy.acknowledgementOutdated ? (
          <p className="notice-warning" role="status">
            披露文案已更新，需要重新确认后才能向该 Provider 发送请求。
          </p>
        ) : null}

        <dl className="disclosure-facts">
          <div>
            <dt>目标 Provider / endpoint</dt>
            <dd>
              {disclosure.providerLabel} — <code>{disclosure.endpoint}</code>
            </dd>
          </div>
          <div>
            <dt>发送内容</dt>
            <dd>{disclosure.whatIsSent}</dd>
          </div>
          <div>
            <dt>不会发送</dt>
            <dd>{disclosure.neverSent}</dd>
          </div>
          <div>
            <dt>训练与留存要点</dt>
            <dd>{disclosure.trainingRetention}</dd>
          </div>
        </dl>

        {disclosure.deepseekWarning ? (
          <section className="deepseek-warning" role="alert">
            <strong>{disclosure.deepseekWarning}</strong>
          </section>
        ) : null}

        {acknowledge && isDeepseek ? (
          <label className="checkbox-row">
            <input
              type="checkbox"
              checked={deepseekChecked}
              onChange={(event) => setDeepseekChecked(event.target.checked)}
            />
            我已阅读并理解 DeepSeek 的额外风险警示
          </label>
        ) : null}

        {error ? (
          <p className="inline-error" role="alert">
            {error.message}
          </p>
        ) : null}

        <div className="modal-actions">
          {acknowledge ? (
            <>
              <button type="button" onClick={onCancel} disabled={busy}>
                取消
              </button>
              <button
                type="button"
                className="primary-button"
                disabled={confirmDisabled}
                onClick={() => void onConfirm?.()}
              >
                {busy ? "正在确认…" : "我已知悉并继续"}
              </button>
            </>
          ) : (
            <button type="button" onClick={onCancel}>
              关闭
            </button>
          )}
        </div>
      </div>
    </div>
  );
}
