import { useState } from "react";
import type { Backend } from "../../lib/backend";
import type { AppErrorEnvelope } from "../../lib/errors";
import { PrivacyDisclosureModal } from "./PrivacyDisclosureModal";
import { useSettingsStore } from "./settingsStore";

interface PrivacyAboutSectionProps {
  backend: Backend;
}

export function PrivacyAboutSection({ backend }: PrivacyAboutSectionProps) {
  const snapshot = useSettingsStore((state) => state.snapshot);
  const feedback = useSettingsStore((state) => state.feedback["privacy"]);
  const acknowledgeDisclosure = useSettingsStore((state) => state.acknowledgeDisclosure);
  const revokeDisclosure = useSettingsStore((state) => state.revokeDisclosure);
  const [modalProviderId, setModalProviderId] = useState<string | null>(null);
  const [modalAcknowledge, setModalAcknowledge] = useState(false);
  const [modalBusy, setModalBusy] = useState(false);
  const [modalError, setModalError] = useState<AppErrorEnvelope | null>(null);

  if (!snapshot) return null;

  const cloudProviders = snapshot.providers.filter(
    (provider) => provider.privacy.requiresDisclosure,
  );
  const modalProvider = snapshot.providers.find(
    (provider) => provider.id === modalProviderId,
  );

  const currentAck = (providerId: string, baseUrl: string) =>
    snapshot.privacyAcknowledgements.find(
      (ack) => ack.providerId === providerId && ack.baseUrl === baseUrl,
    );

  const openModal = (providerId: string, acknowledge: boolean) => {
    setModalProviderId(providerId);
    setModalAcknowledge(acknowledge);
    setModalError(null);
  };

  const closeModal = () => {
    if (modalBusy) return;
    setModalProviderId(null);
    setModalError(null);
  };

  const handleConfirm = async () => {
    if (!modalProvider) return;
    setModalBusy(true);
    setModalError(null);
    const ok = await acknowledgeDisclosure(backend, modalProvider.id);
    setModalBusy(false);
    if (ok) {
      setModalProviderId(null);
    } else {
      setModalError(
        useSettingsStore.getState().feedback["privacy"]?.saveError ?? {
          kind: "internal",
          message: "确认披露失败",
        },
      );
    }
  };

  const handleRevoke = async (providerId: string, baseUrl: string) => {
    await revokeDisclosure(backend, providerId, baseUrl);
  };

  return (
    <div className="privacy-section">
      <section aria-labelledby="privacy-heading">
        <h2 id="privacy-heading">隐私与关于</h2>
        <p className="section-intro">
          本地优先：除非你显式配置并触发云端 Provider 请求，论文、标注、笔记与设置只保存在本机。
          联网仅限你配置的 Provider endpoint 与本机 Ollama（127.0.0.1）；零遥测、零崩溃上报、无更新检查。
        </p>
        <p className="privacy-meta">
          日志目录：<code>~/Library/Logs/com.paperreading.assistant/</code>
          （5 MB × 5 轮转，默认 info；不记录密钥、prompt、完整论文文本或笔记内容）。
        </p>
        <p className="privacy-meta">
          云端披露文案版本：<code>{snapshot.disclosureVersion}</code>
          （文案实质变更时需重新确认）。本地 Ollama 免披露。
        </p>
      </section>

      <section aria-labelledby="disclosure-status-heading">
        <h3 id="disclosure-status-heading">云端 Provider 披露确认</h3>
        <ul className="privacy-list">
          {cloudProviders.map((provider) => {
            const ack = currentAck(provider.id, provider.baseUrl);
            const statusText = provider.privacy.acknowledged
              ? `已确认（版本 ${provider.privacy.acknowledgedVersion ?? snapshot.disclosureVersion}）`
              : provider.privacy.acknowledgementOutdated
                ? "披露文案已更新，需重新确认"
                : "未确认";
            return (
              <li key={provider.id} className="privacy-row">
                <div>
                  <strong>{provider.label}</strong>{" "}
                  <span className="badge">{provider.cloud ? "云端" : "本地"}</span>{" "}
                  <span
                    className={
                      provider.privacy.acknowledged
                        ? "badge"
                        : "badge badge-warning"
                    }
                  >
                    {statusText}
                  </span>
                  {provider.deepseekRisk ? (
                    <span className="badge badge-danger">DeepSeek 高风险警示</span>
                  ) : null}
                  <p className="privacy-endpoint">
                    Endpoint：<code>{provider.baseUrl}</code>
                  </p>
                  {ack ? (
                    <p className="field-hint">
                      确认记录：{ack.disclosureVersion} · {ack.acknowledgedAt}
                    </p>
                  ) : null}
                </div>
                <div className="provider-actions">
                  <button
                    type="button"
                    onClick={() => openModal(provider.id, false)}
                  >
                    查看披露
                  </button>
                  {!provider.privacy.acknowledged ? (
                    <button
                      type="button"
                      className="primary-button"
                      onClick={() => openModal(provider.id, true)}
                    >
                      查看并确认披露
                    </button>
                  ) : (
                    <button
                      type="button"
                      onClick={() =>
                        void handleRevoke(provider.id, provider.baseUrl)
                      }
                    >
                      撤销确认
                    </button>
                  )}
                </div>
              </li>
            );
          })}
        </ul>
        <div className="card-feedback" aria-live="polite">
          {feedback?.saveState === "saved" && feedback.saveMessage ? (
            <p className="success-text">{feedback.saveMessage}</p>
          ) : null}
          {feedback?.saveError ? (
            <p className="inline-error" role="alert">
              {feedback.saveError.message}
            </p>
          ) : null}
        </div>
      </section>

      <section aria-labelledby="ack-records-heading">
        <h3 id="ack-records-heading">已记录的披露确认</h3>
        {snapshot.privacyAcknowledgements.length === 0 ? (
          <p className="field-hint">尚无可查看的云端披露确认记录。</p>
        ) : (
          <ul className="privacy-list">
            {snapshot.privacyAcknowledgements.map((ack) => {
              const provider = snapshot.providers.find(
                (item) => item.id === ack.providerId,
              );
              return (
                <li
                  key={`${ack.providerId}:${ack.baseUrl}:${ack.disclosureVersion}`}
                  className="privacy-row"
                >
                  <div>
                    <strong>{provider?.label ?? ack.providerId}</strong>
                    <p className="privacy-endpoint">
                      Endpoint：<code>{ack.baseUrl}</code>
                    </p>
                    <p className="field-hint">
                      版本 <code>{ack.disclosureVersion}</code> · 确认时间{" "}
                      {ack.acknowledgedAt}
                    </p>
                  </div>
                  <div className="provider-actions">
                    <button
                      type="button"
                      onClick={() =>
                        void handleRevoke(ack.providerId, ack.baseUrl)
                      }
                    >
                      撤销此确认
                    </button>
                  </div>
                </li>
              );
            })}
          </ul>
        )}
      </section>

      {modalProvider ? (
        <PrivacyDisclosureModal
          provider={modalProvider}
          acknowledge={modalAcknowledge}
          busy={modalBusy}
          error={modalError}
          onCancel={closeModal}
          onConfirm={handleConfirm}
        />
      ) : null}
    </div>
  );
}
