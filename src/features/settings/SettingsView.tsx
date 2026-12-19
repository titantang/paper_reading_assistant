import { useEffect } from "react";
import type { Backend } from "../../lib/backend";
import { SETTINGS_SECTIONS, useNavigationStore } from "./navigationStore";
import { useOnboardingStore } from "../onboarding/onboardingStore";
import { ObsidianSection } from "../obsidian/ObsidianSection";
import { BackupSection } from "./BackupSection";
import { CacheDataSection } from "./CacheDataSection";
import { GeneralSection } from "./GeneralSection";
import { PrivacyAboutSection } from "./PrivacyAboutSection";
import { ProvidersSection } from "./ProvidersSection";
import { useSettingsStore } from "./settingsStore";

interface SettingsViewProps {
  backend: Backend;
}

export function SettingsView({ backend }: SettingsViewProps) {
  const section = useNavigationStore((state) => state.settingsSection);
  const setSection = useNavigationStore((state) => state.setSettingsSection);
  const closeSettings = useNavigationStore((state) => state.closeSettings);
  const reopenWizard = useOnboardingStore((state) => state.reopenWizard);
  const status = useSettingsStore((state) => state.status);
  const error = useSettingsStore((state) => state.error);
  const load = useSettingsStore((state) => state.load);
  const loadGeneral = useSettingsStore((state) => state.loadGeneral);
  const snapshot = useSettingsStore((state) => state.snapshot);

  useEffect(() => {
    void load(backend);
    void loadGeneral(backend);
  }, [backend, load, loadGeneral]);

  return (
    <div className="settings-view">
      <header className="settings-header">
        <div>
          <p className="eyebrow">Paper Reading Assistant</p>
          <h1>设置</h1>
        </div>
        <div className="header-actions">
          <button type="button" onClick={reopenWizard}>
            重新运行引导
          </button>
          <button type="button" onClick={closeSettings}>
            返回
          </button>
        </div>
      </header>

      <div className="settings-layout">
        <nav className="settings-nav" aria-label="设置分区">
          {SETTINGS_SECTIONS.map((item) => (
            <button
              key={item.id}
              type="button"
              className={item.id === section ? "nav-item active" : "nav-item"}
              aria-current={item.id === section ? "page" : undefined}
              onClick={() => setSection(item.id)}
            >
              {item.label}
            </button>
          ))}
        </nav>

        <main className="settings-content" aria-live="polite">
          {status === "idle" || status === "loading" ? (
            <p role="status">正在加载设置…</p>
          ) : null}
          {status === "error" && error ? (
            <section className="library-error" role="alert">
              <h2>无法加载设置</h2>
              <p>{error.message}</p>
              <p className="error-kind">
                错误类型：<span>{error.kind}</span>
              </p>
              <button type="button" onClick={() => void load(backend)}>
                重试
              </button>
            </section>
          ) : null}
          {status === "ready" && snapshot ? (
            <>
              {section === "general" ? <GeneralSection backend={backend} /> : null}
              {section === "providers" ? (
                <ProvidersSection backend={backend} />
              ) : null}
              {section === "obsidian" ? (
                <ObsidianSection backend={backend} />
              ) : null}
              {section === "cache" ? (
                <CacheDataSection backend={backend} />
              ) : null}
              {section === "backup" ? (
                <BackupSection backend={backend} />
              ) : null}
              {section === "privacy" ? (
                <PrivacyAboutSection backend={backend} />
              ) : null}
            </>
          ) : null}
        </main>
      </div>
    </div>
  );
}
