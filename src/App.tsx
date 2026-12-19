import { useEffect } from "react";
import { LibraryPage } from "./features/library/LibraryPage";
import { MetadataDialog } from "./features/library/MetadataDialog";
import { useLibraryStore } from "./features/library/libraryStore";
import { OnboardingWizard } from "./features/onboarding/OnboardingWizard";
import { useOnboardingStore } from "./features/onboarding/onboardingStore";
import { ReaderPage } from "./features/reader/ReaderPage";
import { useNavigationStore } from "./features/settings/navigationStore";
import { SettingsView } from "./features/settings/SettingsView";
import { useSettingsStore } from "./features/settings/settingsStore";
import { DEFAULT_TARGET_LANGUAGE } from "./lib/languages";
import { tauriBackend, type Backend } from "./lib/backend";
import { subscribeTauriFileDrop, type FileDropSubscription } from "./lib/fileDrop";
import "./app.css";

interface AppProps {
  backend?: Backend;
  subscribeFileDrop?: FileDropSubscription;
}

export function App({
  backend = tauriBackend,
  subscribeFileDrop = subscribeTauriFileDrop,
}: AppProps) {
  const papers = useLibraryStore((state) => state.papers);
  const load = useLibraryStore((state) => state.load);
  const view = useNavigationStore((state) => state.view);
  const openSettings = useNavigationStore((state) => state.openSettings);
  const general = useSettingsStore((state) => state.general);
  const loadGeneral = useSettingsStore((state) => state.loadGeneral);
  const onboardingStatus = useOnboardingStore((state) => state.status);
  const wizardCompleted = useOnboardingStore((state) => state.wizardCompleted);
  const wizardOpen = useOnboardingStore((state) => state.wizardOpen);
  const loadOnboarding = useOnboardingStore((state) => state.load);

  const importPhase = useLibraryStore((state) => state.importPhase);
  const draft = useLibraryStore((state) => state.draft);
  const importError = useLibraryStore((state) => state.importError);
  const notice = useLibraryStore((state) => state.notice);
  const dismissNotice = useLibraryStore((state) => state.dismissNotice);
  const commitImport = useLibraryStore((state) => state.commitImport);
  const cancelImportDraft = useLibraryStore((state) => state.cancelImportDraft);

  const openedPaper = useLibraryStore((state) => state.openedPaper);
  const closePaper = useLibraryStore((state) => state.closePaper);
  const editingPaper = useLibraryStore((state) => state.editingPaper);
  const editError = useLibraryStore((state) => state.editError);
  const editSaving = useLibraryStore((state) => state.editSaving);
  const saveMetadata = useLibraryStore((state) => state.saveMetadata);
  const cancelEditMetadata = useLibraryStore((state) => state.cancelEditMetadata);

  useEffect(() => {
    void load(backend);
    void loadGeneral(backend);
    void loadOnboarding(backend);
  }, [backend, load, loadGeneral, loadOnboarding]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if ((event.metaKey || event.ctrlKey) && event.key === ",") {
        event.preventDefault();
        openSettings();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [openSettings]);

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | null = null;
    void subscribeFileDrop((paths) => {
      void useLibraryStore.getState().prepareDroppedPaths(paths, backend);
    })
      .then((cleanup) => {
        if (disposed) {
          cleanup();
        } else {
          unlisten = cleanup;
        }
      })
      .catch(() => {
        // Browser preview / tests have no native drag-drop listener.
      });
    return () => {
      disposed = true;
      if (unlisten) {
        unlisten();
      }
    };
  }, [backend, subscribeFileDrop]);

  const showWizard =
    onboardingStatus === "ready" && (!wizardCompleted || wizardOpen);

  if (view === "settings") {
    return (
      <>
        <SettingsView backend={backend} />
        {showWizard ? <OnboardingWizard backend={backend} /> : null}
      </>
    );
  }

  return (
    <>
    <div className={`app-shell${openedPaper ? " app-shell-reader" : ""}`}>
      {openedPaper ? null : (
        <header className="app-header">
          <div>
            <p className="eyebrow">Paper Reading Assistant</p>
            <h1>文库</h1>
          </div>
          <div className="header-actions">
            <span className="paper-count" aria-live="polite">
              {papers.length} 篇论文
            </span>
            <button type="button" onClick={() => openSettings()}>
              设置
            </button>
          </div>
        </header>
      )}

      {notice ? (
        <div className="notice" role="status" aria-live="polite">
          <span>{notice}</span>
          <button
            type="button"
            className="notice-dismiss"
            aria-label="关闭提示"
            onClick={dismissNotice}
          >
            ×
          </button>
        </div>
      ) : null}

      {openedPaper ? (
        <ReaderPage
          key={openedPaper.id}
          paper={openedPaper}
          backend={backend}
          onClose={closePaper}
          onOpenSettings={(section) => openSettings(section)}
          autoTranslateCurrentPage={
            general?.autoTranslateCurrentPage ?? false
          }
        />
      ) : (
        <LibraryPage backend={backend} />
      )}

      {draft ? (
        <MetadataDialog
          key={`import-${draft.sha256}-${draft.sourcePath}`}
          heading="导入论文元数据"
          confirmLabel="保存并导入"
          initialMetadata={draft.metadata}
          error={importError}
          submitting={importPhase === "committing"}
          onSubmit={(metadata) => void commitImport(metadata, backend)}
          onCancel={cancelImportDraft}
        />
      ) : null}

      {editingPaper ? (
        <MetadataDialog
          key={`edit-${editingPaper.id}-${editingPaper.updatedAt}`}
          heading="编辑论文元数据"
          confirmLabel="保存修改"
          initialMetadata={{
            title: editingPaper.title,
            authors: editingPaper.authors,
            year: editingPaper.year,
            venue: editingPaper.venue,
            doi: editingPaper.doi,
            arxiv: editingPaper.arxiv,
          }}
          showTargetLanguage
          initialTargetLanguage={editingPaper.targetLanguage}
          globalTargetLanguage={general?.targetLanguage ?? DEFAULT_TARGET_LANGUAGE}
          error={editError}
          submitting={editSaving}
          onSubmit={(metadata, targetLanguage) => {
            const initialTarget = editingPaper.targetLanguage ?? null;
            const nextTarget = targetLanguage ?? null;
            const patch = nextTarget === initialTarget ? undefined : nextTarget;
            void saveMetadata(editingPaper.id, metadata, backend, patch);
          }}
          onCancel={cancelEditMetadata}
        />
      ) : null}
    </div>
    {showWizard ? <OnboardingWizard backend={backend} /> : null}
    </>
  );
}
